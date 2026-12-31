use crate::core::{b64encode, now_ms, vnum, vstr};
use crate::exporter::{render_clash, render_singbox, to_uri};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

struct LanState { running: bool, port: u16, token: String, nodes: Vec<Value>, test_url: String }
static STATE: OnceLock<Mutex<LanState>> = OnceLock::new();
static STOP: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
fn state() -> &'static Mutex<LanState> { STATE.get_or_init(|| Mutex::new(LanState { running: false, port: 18090, token: String::new(), nodes: vec![], test_url: crate::core::DEFAULT_TEST_URL.into() })) }

pub fn local_ip() -> String {
    UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| { s.connect("8.8.8.8:80").ok()?; s.local_addr().ok() }).map(|a| a.ip().to_string()).unwrap_or_else(|| "127.0.0.1".into())
}
pub fn token() -> String {
    let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut t = String::new();
    if let Ok(mut s) = state().lock() {
        if s.token.is_empty() {
            let mut seed = now_ms() as u64 ^ (std::process::id() as u64) << 16;
            for _ in 0..20 { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1); t.push(alphabet[((seed >> 33) as usize) % alphabet.len()] as char); }
            s.token = t.clone();
        } else { t = s.token.clone(); }
    }
    t
}
pub fn update(nodes: Vec<Value>, test_url: &str) {
    if let Ok(mut s) = state().lock() { s.nodes = nodes; s.test_url = test_url.to_string(); }
}
pub fn hosts(enabled: bool, port: u16, token: &str) -> Vec<Value> {
    if !enabled && token.is_empty() { return vec![]; }
    let ip = local_ip(); let base = format!("http://{}:{}", ip, port);
    let url = |ep: &str| format!("{}/{}/{}?scope=alive", base, token, ep);
    vec![json!({"host": ip, "baseUrl": base, "clash": url("clash"), "full": url("clash-full"), "singbox": url("singbox"), "singboxMixed": url("singbox-mixed"), "v2ray": url("v2ray"), "uri": url("uri")})]
}
pub fn start(port: u16) -> Result<(), String> {
    stop();
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("端口不可用：{}", e))?;
    listener.set_nonblocking(true).ok();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    thread::spawn(move || {
        while !stop2.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => { let _ = handle(stream); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(60)),
                Err(_) => break,
            }
        }
    });
    *STOP.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(stop);
    if let Ok(mut s) = state().lock() { s.running = true; s.port = port; }
    Ok(())
}
pub fn stop() {
    if let Some(m) = STOP.get() { if let Some(s) = m.lock().unwrap().take() { s.store(true, Ordering::SeqCst); } }
    if let Ok(mut s) = state().lock() { s.running = false; }
}
fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &str) {
    let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", status, ctype, body.as_bytes().len());
    let _ = stream.write_all(head.as_bytes()); let _ = stream.write_all(body.as_bytes()); let _ = stream.flush();
}
fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3))); let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf = [0u8; 8192]; let n = stream.read(&mut buf)?; let req = String::from_utf8_lossy(&buf[..n]);
    let line = req.lines().next().unwrap_or(""); let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or(""); let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" { respond(&mut stream, "405 Method Not Allowed", "text/plain; charset=utf-8", "Method Not Allowed"); return Ok(()); }
    let url = url::Url::parse(&format!("http://localhost{}", target)).ok();
    let path = url.as_ref().map(|u| u.path().to_string()).unwrap_or_else(|| "/".into());
    let segs: Vec<String> = path.split('/').filter(|x| !x.is_empty()).map(|x| url::form_urlencoded::parse(x.as_bytes()).next().map(|(k,_)| k.into_owned()).unwrap_or_else(|| x.to_string())).collect();
    let s = state().lock().unwrap();
    let token_ok = s.token.is_empty() || segs.first().map(|x| x == &s.token).unwrap_or(false);
    if !token_ok { respond(&mut stream, "403 Forbidden", "application/json; charset=utf-8", &json!({"error":"需要访问令牌"}).to_string()); return Ok(()); }
    let endpoint = if segs.first().map(|x| x == &s.token).unwrap_or(false) { segs.get(1).cloned().unwrap_or_default() } else { segs.first().cloned().unwrap_or_default() };
    let endpoint = if endpoint.is_empty() { "status".to_string() } else { endpoint.to_lowercase() };
    let scope = url.as_ref().and_then(|u| u.query_pairs().find(|(k,_)| k=="scope").map(|(_,v)| v.to_string())).unwrap_or_else(|| "alive".into());
    if ["status","info","help"].contains(&endpoint.as_str()) {
        let alive = s.nodes.iter().filter(|n| vstr(n,"status") == "alive").count();
        let body = json!({"app":"NodePulse","version":crate::core::APP_VERSION,"scope":scope,"nodes":s.nodes.len(),"alive":alive,"endpoints":["clash","clash-full","singbox","singbox-mixed","v2ray","uri"]}).to_string();
        respond(&mut stream, "200 OK", "application/json; charset=utf-8", &body); return Ok(());
    }
    let fmt = match endpoint.as_str() {
        "clash"|"clash.yaml"|"mihomo"|"mihomo.yaml" => "clash", "clash-full"|"clash-full.yaml" => "clash-full",
        "singbox"|"sing-box"|"singbox.json"|"sing-box.json" => "singbox",
        "singbox-mixed"|"sing-box-mixed"|"singbox-mixed.json"|"sing-box-mixed.json" => "singbox-mixed",
        "v2ray"|"v2ray.txt"|"sub"|"base64" => "v2ray", "uri"|"uri.txt"|"list" => "uri",
        _ => { respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "未知订阅路径"); return Ok(()); }
    };
    let nodes: Vec<Value> = if scope == "all" { s.nodes.clone() } else if scope == "selected" { s.nodes.iter().filter(|n| n.get("selected").and_then(|x| x.as_bool()).unwrap_or(false)).cloned().collect() } else { s.nodes.iter().filter(|n| vstr(n,"status") == "alive").cloned().collect() };
    if nodes.is_empty() { respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "没有可导出的节点"); return Ok(()); }
    let (body, ctype) = match fmt {
        "clash" => (render_clash(&nodes, "compact"), "text/yaml; charset=utf-8"),
        "clash-full" => (render_clash(&nodes, "full"), "text/yaml; charset=utf-8"),
        "singbox" => (render_singbox(&nodes, false), "application/json; charset=utf-8"),
        "singbox-mixed" => (render_singbox(&nodes, true), "application/json; charset=utf-8"),
        "v2ray" => { let list: Vec<String> = nodes.iter().map(to_uri).filter(|x| !x.is_empty()).collect(); (b64encode(&format!("{}\n", list.join("\n"))), "text/plain; charset=utf-8") }
        _ => { let list: Vec<String> = nodes.iter().map(to_uri).filter(|x| !x.is_empty()).collect(); (format!("{}\n", list.join("\n")), "text/plain; charset=utf-8") }
    };
    if body.trim().is_empty() { respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "这些节点缺少导出所需字段"); return Ok(()); }
    respond(&mut stream, "200 OK", ctype, &body); Ok(())
}
