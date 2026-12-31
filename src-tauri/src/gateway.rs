use crate::core::http_builder;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

static STOP: OnceLock<Mutex<Option<std::sync::Arc<AtomicBool>>>> = OnceLock::new();
static CFG: OnceLock<Mutex<(u16, u16, String)>> = OnceLock::new();
fn cfg() -> &'static Mutex<(u16, u16, String)> { CFG.get_or_init(|| Mutex::new((25503, 25500, String::new()))) }

pub fn gateway_port(port: u16) -> u16 { if port + 3 == 25502 { port + 4 } else { port + 3 } }
pub fn stop() {
    if let Some(m) = STOP.get() { if let Some(s) = m.lock().unwrap().take() { s.store(true, Ordering::SeqCst); } }
}
pub fn start(public_port: u16, ng_port: u16, token: &str) -> Result<u16, String> {
    stop();
    let gw = gateway_port(public_port);
    *cfg().lock().unwrap() = (gw, ng_port, token.to_string());
    let listener = TcpListener::bind(("0.0.0.0", gw)).map_err(|e| format!("双引擎网关端口 {gw} 不可用：{e}"))?;
    listener.set_nonblocking(true).ok();
    let stop_flag = std::sync::Arc::new(AtomicBool::new(false));
    let sf = stop_flag.clone();
    thread::spawn(move || {
        while !sf.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => { let _ = handle(stream); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
    });
    *STOP.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(stop_flag);
    Ok(gw)
}
fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n", status, ctype, body.len());
    let _ = stream.write_all(head.as_bytes()); let _ = stream.write_all(body); let _ = stream.flush();
}
fn decode(s: &str) -> String {
    s.replace("%3D", "=").replace("%3d", "=").replace("%26", "&").replace("%3F", "?").replace("%2F", "/")
}
fn get_token_end(q: &str) -> String {
    for kv in q.split('&') {
        if let Some(v) = kv.strip_prefix("token=") { return decode(v); }
    }
    String::new()
}
fn strip_token(q: &str) -> String { q.split('&').filter(|kv| !kv.starts_with("token=")).collect::<Vec<_>>().join("&") }
fn fetch(port: u16, path: &str) -> Result<(u16, String, Vec<u8>), String> {
    let url = format!("http://127.0.0.1:{}{}", port, path);
    let agent = http_builder(Duration::from_secs(25)).build();
    match agent.get(&url).call() {
        Ok(resp) => {
            let status = resp.status(); let ctype = resp.header("content-type").unwrap_or("application/octet-stream").to_string();
            let mut buf = Vec::new(); resp.into_reader().take(40 * 1024 * 1024).read_to_end(&mut buf).map_err(|e| e.to_string())?;
            Ok((status, ctype, buf))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let ctype = resp.header("content-type").unwrap_or("text/plain; charset=utf-8").to_string();
            let mut buf = Vec::new(); let _ = resp.into_reader().take(1024 * 1024).read_to_end(&mut buf);
            Ok((code, ctype, buf))
        }
        Err(e) => Err(e.to_string()),
    }
}
fn choose_ex(q: &str) -> bool {
    let low = decode(q).to_lowercase();
    low.contains("engine=extended") || low.contains("provider=true") || low.contains("expand=false") || low.contains("enhanced=1")
}
fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3))); let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut buf = [0u8; 16384]; let n = stream.read(&mut buf)?; let req = String::from_utf8_lossy(&buf[..n]);
    let line = req.lines().next().unwrap_or(""); let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or(""); let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" { respond(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed"); return Ok(()); }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (gw, ng, token) = { let c = cfg().lock().unwrap().clone(); c };
    if path == "/healthz" { respond(&mut stream, "200 OK", "application/json", br#"{"ok":true,"gateway":"nodepulse-dual"}"#); return Ok(()); }
    if path != "/sub" {
        // Root dashboard stays on ng LAN port; gateway only serves conversion API.
        respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "NodePulse 双引擎网关：请使用 /sub，或访问 ng 面板端口。".as_bytes()); return Ok(());
    }
    if get_token_end(query) != token { respond(&mut stream, "401 Unauthorized", "application/json; charset=utf-8", br#"{"error":"invalid or missing token"}"#); return Ok(()); }
    let q_ng = format!("{}&token={}", strip_token(query), token);
    let q_ext = strip_token(query);
    let prefer_ext = choose_ex(query);
    let mut used = "ng"; let mut result = if prefer_ext {
        match fetch(25502, &format!("/sub?{}", q_ext)) { Ok((st, ct, body)) if st == 200 && body.len() > 32 => Ok((st, ct, body)), _ => { used = "ng"; fetch(ng, &format!("/sub?{}", q_ng)) } }
    } else {
        match fetch(ng, &format!("/sub?{}", q_ng)) { Ok((st, ct, body)) if st == 200 && body.len() > 32 => Ok((st, ct, body)), _ => { used = "extended"; fetch(25502, &format!("/sub?{}", q_ext)) } }
    };
    match result.as_mut() {
        Ok((st, ct, body)) => {
            // small status header helps client debugging; payload itself remains standard Clash/sing-box.
            let _ = gw;
            respond(&mut stream, &format!("{} {}", st, if *st == 200 { "OK" } else { "Error" }), ct, body);
        }
        Err(e) => { respond(&mut stream, "502 Bad Gateway", "text/plain; charset=utf-8", format!("双引擎转换失败（已尝试 ng 与 Extended）：{e}").as_bytes()); }
    }
    Ok(())
}
