use crate::core::http_builder;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

static STOP: OnceLock<Mutex<Option<std::sync::Arc<AtomicBool>>>> = OnceLock::new();
struct GwCfg { gw: u16, ng: u16, token: String, sub_proxy: String, kernel_port: u16 }
static CFG: OnceLock<Mutex<GwCfg>> = OnceLock::new();
fn cfg() -> &'static Mutex<GwCfg> {
    CFG.get_or_init(|| Mutex::new(GwCfg { gw: 25503, ng: 25500, token: String::new(), sub_proxy: String::new(), kernel_port: 7890 }))
}
static CONTENT: OnceLock<Mutex<HashMap<String, (Instant, Vec<u8>)>>> = OnceLock::new();
static FETCH_CACHE: OnceLock<Mutex<HashMap<String, (Instant, Vec<u8>)>>> = OnceLock::new();
static CONTENT_PORT: OnceLock<u16> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Persistent conversion cache directory (subscriptions + INI templates), survives restarts.
pub fn set_cache_dir(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = CACHE_DIR.set(dir);
}
fn disk_cache_path(url: &str) -> Option<PathBuf> {
    let dir = CACHE_DIR.get()?;
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    Some(dir.join(format!("{:016x}.cache", h.finish())))
}

const CONVERTER_PAGE: &str = include_str!("converter_page.html");
pub fn gateway_port(port: u16) -> u16 { if port + 3 == 25502 { port + 4 } else { port + 3 } }
pub fn stop() {
    if let Some(m) = STOP.get() { if let Some(s) = m.lock().unwrap().take() { s.store(true, Ordering::SeqCst); } }
}

fn content_port() -> u16 {
    *CONTENT_PORT.get_or_init(|| {
        let listener = match TcpListener::bind(("127.0.0.1", 0)) { Ok(l) => l, Err(_) => return 0 };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        thread::spawn(move || {
            for stream in listener.incoming() {
                if let Ok(stream) = stream { thread::spawn(move || { let _ = serve_content(stream); }); }
            }
        });
        port
    })
}

fn serve_content(mut stream: TcpStream) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf)?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let target = req.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");
    let id = path.strip_prefix("/c/").unwrap_or("");
    let body = CONTENT.get().and_then(|m| m.lock().ok()).and_then(|m| m.get(id).cloned()).map(|(_, b)| b);
    match body {
        Some(b) => respond(&mut stream, "200 OK", "text/plain; charset=utf-8", &b),
        None => respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"not found"),
    }
    Ok(())
}

fn store_content(bytes: Vec<u8>) -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let m = CONTENT.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = m.lock().unwrap();
    if g.len() > 48 { g.clear(); }
    g.insert(id.clone(), (Instant::now(), bytes));
    id
}

/// Fetch the subscription with NodePulse's own fetcher (system proxy + local kernel port +
/// GitHub Pages jsDelivr mirror + direct), so the converter does not depend on its own network.
fn fetch_subscription(url: &str, proxy: &str, kernel_port: u16) -> Option<Vec<u8>> {
    let m = FETCH_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let g = m.lock().unwrap();
        if let Some((t, b)) = g.get(url) { if t.elapsed() < Duration::from_secs(300) { return Some(b.clone()); } }
    }
    // Disk cache: reused across restarts for up to 6 hours.
    if let Some(path) = disk_cache_path(url) {
        if let Ok(meta) = std::fs::metadata(&path) {
            if let Ok(age) = meta.modified().and_then(|t| t.elapsed().map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))) {
                if age < Duration::from_secs(6 * 3600) {
                    if let Ok(b) = std::fs::read(&path) {
                        if !b.is_empty() {
                            let mut g = m.lock().unwrap(); if g.len() > 16 { g.clear(); }
                            g.insert(url.to_string(), (Instant::now(), b.clone()));
                            return Some(b);
                        }
                    }
                }
            }
        }
    }
    match crate::core::fetch_text(url, 30000, proxy, kernel_port) {
        Ok(text) if !text.trim().is_empty() => {
            let b = text.into_bytes();
            if let Some(path) = disk_cache_path(url) { let _ = std::fs::write(&path, &b); }
            let mut g = m.lock().unwrap();
            if g.len() > 16 { g.clear(); }
            g.insert(url.to_string(), (Instant::now(), b.clone()));
            Some(b)
        }
        _ => None,
    }
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) { Ok(v) => { out.push(v); i += 3; } Err(_) => { out.push(b'%'); i += 1; } }
            }
            b'+' => { out.push(b' '); i += 1; }
            c => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}
fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
fn get_param(q: &str, key: &str) -> String {
    let prefix = format!("{}=", key);
    for kv in q.split('&') {
        if let Some(v) = kv.strip_prefix(&prefix) { return pct_decode(v); }
    }
    String::new()
}

/// Replace external `url=` subscription links with short-lived loopback content URLs served by
/// this gateway, so subconverter-ng (with fetch.allow_private_ips) converts content we fetched.
fn rewrite_url_query(raw_query: &str, proxy: &str, kernel_port: u16) -> String {
    let url_val = get_param(raw_query, "url");
    if url_val.trim().is_empty() { return raw_query.to_string(); }
    let cp = content_port();
    if cp == 0 { return raw_query.to_string(); }
    let mut changed = false;
    let mut parts: Vec<String> = Vec::new();
    for raw in url_val.split('|') {
        let t = raw.trim();
        if t.is_empty() { continue; }
        let local_prefix = format!("http://127.0.0.1:{}/c/", cp);
        if (t.starts_with("http://") || t.starts_with("https://")) && !t.starts_with(&local_prefix) {
            if let Some(bytes) = fetch_subscription(t, proxy, kernel_port) {
                let id = store_content(bytes);
                parts.push(format!("{}{}", local_prefix, id));
                changed = true;
                continue;
            }
        }
        parts.push(t.to_string());
    }
    if !changed { return raw_query.to_string(); }
    let others: Vec<&str> = raw_query.split('&').filter(|kv| !kv.is_empty() && !kv.starts_with("url=")).collect();
    let mut out = others.join("&");
    if !out.is_empty() { out.push('&'); }
    out.push_str("url=");
    out.push_str(&pct_encode(&parts.join("|")));
    out
}

fn rewrite_github_raw(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let key = "https://raw.githubusercontent.com/";
    while let Some(pos) = rest.find(key) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + key.len()..];
        let end = after.find(|c: char| c.is_whitespace() || c == ',' || c == '"' || c == '\'' || c == ')').unwrap_or(after.len());
        let path = &after[..end];
        let parts: Vec<&str> = path.splitn(4, '/').collect();
        if parts.len() == 4 && !parts[0].is_empty() && !parts[1].is_empty() && !parts[2].is_empty() {
            out.push_str(&format!("https://cdn.jsdelivr.net/gh/{}/{}@{}/{}", parts[0], parts[1], parts[2], parts[3]));
        } else {
            out.push_str(key);
            out.push_str(path);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn config_preset_url(val: &str) -> Option<&'static str> {
    match val {
        "default" => Some("https://cdn.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/config/ACL4SSR_Online.ini"),
        "mini" => Some("https://cdn.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/config/ACL4SSR_Online_Mini.ini"),
        "full" => Some("https://cdn.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/config/ACL4SSR_Online_Full.ini"),
        "ad" => Some("https://cdn.jsdelivr.net/gh/ACL4SSR/ACL4SSR@master/Clash/config/ACL4SSR_Online_AdblockPlus.ini"),
        _ => None,
    }
}

/// Resolve `config=` presets (ACL4SSR rule templates) and optional `prefix=` node renaming.
/// The INI is fetched by the gateway, raw.githubusercontent links are rewritten to the
/// jsDelivr CDN (reachable here), a rename rule is appended for the node prefix, and the
/// resulting INI is served to subconverter-ng from the loopback content store.
fn rewrite_config_query(raw_query: &str, proxy: &str, kernel_port: u16) -> String {
    let cfg_val = get_param(raw_query, "config");
    let prefix = get_param(raw_query, "prefix").trim().to_string();
    if cfg_val.trim().is_empty() && prefix.is_empty() { return raw_query.to_string(); }
    let cp = content_port();
    if cp == 0 { return raw_query.to_string(); }
    let mut ini_url = if let Some(u) = config_preset_url(cfg_val.trim()) { u.to_string() }
        else if cfg_val.starts_with("http://") || cfg_val.starts_with("https://") { cfg_val.trim().to_string() }
        else { String::new() };
    if ini_url.is_empty() && !prefix.is_empty() { ini_url = "builtin://minimal".to_string(); }
    let mut new_config: Option<String> = None;
    if !ini_url.is_empty() {
        let cache_key = format!("ini|{}|{}", ini_url, prefix);
        let cached = FETCH_CACHE.get().and_then(|m| m.lock().ok()).and_then(|g| g.get(&cache_key).cloned()).filter(|(t, _)| t.elapsed() < Duration::from_secs(300)).map(|(_, b)| b);
        let ini_bytes = match cached {
            Some(b) => Some(b),
            None => {
                let raw = if ini_url == "builtin://minimal" { Some(b"[custom]\n".to_vec()) } else { fetch_subscription(&ini_url, proxy, kernel_port) };
                match raw {
                    Some(raw) => {
                        let mut text = rewrite_github_raw(&String::from_utf8_lossy(&raw));
                        if !prefix.is_empty() {
                            let safe: String = prefix.chars().filter(|c| !c.is_control() && *c != '\n' && *c != '\r').collect();
                            let safe = safe.replace('@', "＠");
                            text.push_str(&format!("\nrename=^(.*)$@{}\\1\n", safe));
                        }
                        let b = text.into_bytes();
                        let m = FETCH_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
                        let mut g = m.lock().unwrap();
                        if g.len() > 24 { g.clear(); }
                        g.insert(cache_key.clone(), (Instant::now(), b.clone()));
                        Some(b)
                    }
                    None => None,
                }
            }
        };
        if let Some(b) = ini_bytes {
            let id = store_content(b);
            new_config = Some(format!("http://127.0.0.1:{}/c/{}", cp, id));
        }
    }
    let strip_keys = ["config=", "prefix="];
    let others: Vec<&str> = raw_query.split('&').filter(|kv| !kv.is_empty() && !strip_keys.iter().any(|k| kv.starts_with(k))).collect();
    let mut out = others.join("&");
    if let Some(nc) = new_config {
        if !out.is_empty() { out.push('&'); }
        out.push_str("config=");
        out.push_str(&pct_encode(&nc));
    }
    out
}

pub fn start(public_port: u16, ng_port: u16, token: &str, sub_proxy: &str, kernel_port: u16) -> Result<u16, String> {
    stop();
    let gw = gateway_port(public_port);
    *cfg().lock().unwrap() = GwCfg { gw, ng: ng_port, token: token.to_string(), sub_proxy: sub_proxy.to_string(), kernel_port };
    let mut last_err = String::new();
    let mut bound: Option<TcpListener> = None;
    for _ in 0..20 {
        match TcpListener::bind(("0.0.0.0", gw)) { Ok(l) => { bound = Some(l); break; }, Err(e) => { last_err = e.to_string(); thread::sleep(Duration::from_millis(50)); } }
    }
    let listener = bound.ok_or_else(|| format!("双引擎网关端口 {gw} 不可用：{last_err}"))?;
    listener.set_nonblocking(true).ok();
    let stop_flag = std::sync::Arc::new(AtomicBool::new(false));
    let sf = stop_flag.clone();
    thread::spawn(move || {
        while !sf.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => { thread::spawn(move || { let _ = handle(stream); }); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
    });
    *STOP.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(stop_flag);
    let _ = content_port();
    Ok(gw)
}
fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n", status, ctype, body.len());
    let _ = stream.write_all(head.as_bytes()); let _ = stream.write_all(body); let _ = stream.flush();
}
fn get_token_end(q: &str) -> String {
    for kv in q.split('&') {
        if let Some(v) = kv.strip_prefix("token=") { return pct_decode(v); }
    }
    String::new()
}
fn strip_token(q: &str) -> String { q.split('&').filter(|kv| !kv.starts_with("token=") && !kv.is_empty()).collect::<Vec<_>>().join("&") }
fn fetch(port: u16, path: &str) -> Result<(u16, String, Vec<u8>), String> {
    let url = format!("http://127.0.0.1:{}{}", port, path);
    let agent = http_builder(Duration::from_secs(25)).build();
    match agent.get(&url).call() {
        Ok(resp) => {
            let status = resp.status(); let ctype = resp.header("content-type").unwrap_or("application/octet-stream").to_string();
            let mut buf = Vec::new(); resp.into_reader().take(64 * 1024 * 1024).read_to_end(&mut buf).map_err(|e| e.to_string())?;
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
    let low = q.to_lowercase();
    low.contains("engine=extended") || low.contains("provider=true") || low.contains("expand=false") || low.contains("enhanced=1")
}
fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3))); let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut buf = [0u8; 16384]; let n = stream.read(&mut buf)?; let req = String::from_utf8_lossy(&buf[..n]);
    let line = req.lines().next().unwrap_or(""); let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or(""); let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        if method == "OPTIONS" {
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return Ok(());
        }
        respond(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed"); return Ok(());
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (gw, ng, token, proxy, kport) = { let c = cfg().lock().unwrap(); (c.gw, c.ng, c.token.clone(), c.sub_proxy.clone(), c.kernel_port) };
    if path == "/healthz" { respond(&mut stream, "200 OK", "application/json", br#"{"ok":true,"gateway":"nodepulse-dual"}"#); return Ok(()); }
    if path == "/" || path == "/index.html" { respond(&mut stream, "200 OK", "text/html; charset=utf-8", CONVERTER_PAGE.as_bytes()); return Ok(()); }
    if path != "/sub" {
        // Root dashboard stays on ng LAN port; gateway only serves conversion API.
        respond(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "NodePulse 双引擎网关：请使用 /sub，或访问 ng 面板端口。".as_bytes()); return Ok(());
    }
    if get_token_end(query) != token { respond(&mut stream, "401 Unauthorized", "application/json; charset=utf-8", br#"{"error":"invalid or missing token"}"#); return Ok(()); }
    let base_query = rewrite_config_query(&rewrite_url_query(&strip_token(query), &proxy, kport), &proxy, kport);
    let q_ng = format!("{}&token={}", base_query, token);
    let q_ext = base_query;
    let prefer_ext = choose_ex(&strip_token(query));
    let mut used = "ng"; let mut result = if prefer_ext {
        match fetch(25502, &format!("/sub?{}", q_ext)) { Ok((st, ct, body)) if st == 200 && body.len() > 32 => Ok((st, ct, body)), _ => { used = "ng"; fetch(ng, &format!("/sub?{}", q_ng)) } }
    } else {
        match fetch(ng, &format!("/sub?{}", q_ng)) { Ok((st, ct, body)) if st == 200 && body.len() > 32 => Ok((st, ct, body)), _ => { used = "extended"; fetch(25502, &format!("/sub?{}", q_ext)) } }
    };
    match result.as_mut() {
        Ok((st, ct, body)) => {
            // small status header helps client debugging; payload itself remains standard Clash/sing-box.
            let _ = (gw, used);
            respond(&mut stream, &format!("{} {}", st, if *st == 200 { "OK" } else { "Error" }), ct, body);
        }
        Err(e) => { respond(&mut stream, "502 Bad Gateway", "text/plain; charset=utf-8", format!("双引擎转换失败（已尝试 ng 与 Extended）：{e}").as_bytes()); }
    }
    Ok(())
}
