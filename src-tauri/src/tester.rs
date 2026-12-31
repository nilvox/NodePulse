use crate::core::vstr;
use serde_json::{json, Value};
use std::io::Read;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

pub fn resolve(host: &str, timeout_ms: u64) -> Option<String> {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if h.parse::<std::net::IpAddr>().is_ok() { return Some(h.to_string()); }
    let addrs: Vec<SocketAddr> = (h, 0u16).to_socket_addrs().ok()?.collect();
    let _ = timeout_ms;
    addrs.first().map(|a| a.ip().to_string())
}
fn tcp_probe(ip: &str, port: u16, timeout: Duration) -> Result<u64, String> {
    let addr: SocketAddr = format!("{}:{}", ip, port).parse().map_err(|_| "地址无效".to_string())?;
    let started = Instant::now();
    TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("TCP 连接失败：{}", e))?;
    Ok(started.elapsed().as_millis().max(1) as u64)
}
fn tls_probe(host: &str, ip: &str, port: u16, timeout: Duration) -> Result<u64, String> {
    let addr: SocketAddr = format!("{}:{}", ip, port).parse().map_err(|_| "地址无效".to_string())?;
    let started = Instant::now();
    let stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("TCP 连接失败：{}", e))?;
    let _ = stream.set_read_timeout(Some(timeout)); let _ = stream.set_write_timeout(Some(timeout));
    let connector = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true).build().map_err(|e| e.to_string())?;
    connector.connect(host, stream).map_err(|e| format!("TLS 握手失败：{}", e))?;
    Ok(started.elapsed().as_millis().max(1) as u64)
}
fn udp_probe(ip: &str, port: u16, timeout: Duration) -> Result<u64, String> {
    let bind = if ip.contains(':') { "[::]:0" } else { "0.0.0.0:0" };
    let sock = UdpSocket::bind(bind).map_err(|e| e.to_string())?;
    let _ = sock.set_read_timeout(Some(timeout));
    let started = Instant::now();
    let mut packet = [0u8; 1200]; packet[0] = 0xc0; packet[1] = 0x0a; packet[5] = 8; packet[14] = 8;
    sock.send_to(&packet, format!("{}:{}", ip, port)).map_err(|e| format!("UDP 发送失败：{}", e))?;
    let mut buf = [0u8; 2048];
    match sock.recv_from(&mut buf) {
        Ok(_) => Ok(started.elapsed().as_millis().max(1) as u64),
        Err(_) => Err("QUIC/UDP 探测无响应".into()),
    }
}
pub fn run_node_test(node: &Value, mode: &str, timeout_ms: u64) -> Value {
    let host = vstr(node, "host");
    let port = crate::core::vnum(node, "port", 0.0) as u16;
    if port == 0 { return json!({"status":"failed","latencyMs":null,"error":"端口无效","ip":null}); }
    let timeout = Duration::from_millis(timeout_ms.clamp(500, 15000));
    let ip = match resolve(&host, timeout_ms) { Some(x) => x, None => return json!({"status":"failed","latencyMs":null,"error":"域名解析失败","ip":null}) };
    let started = Instant::now();
    let res = match mode {
        "tls" => tls_probe(&host, &ip, port, timeout),
        "quic" | "udp" => udp_probe(&ip, port, timeout),
        _ => tcp_probe(&ip, port, timeout),
    };
    match res {
        Ok(ms) => json!({"status":"alive","latencyMs":ms,"error":null,"ip":ip,"lastTestedAt":crate::core::now_ms()}),
        Err(e) => json!({"status":"failed","latencyMs":null,"error":e,"ip":ip,"lastTestedAt":crate::core::now_ms()}),
    }
}

pub fn download_speed(proxy_port: u16, url: &str, timeout_ms: u64, cancel: &std::sync::atomic::AtomicBool) -> Result<(u64, f64), String> {
    let proxy = ureq::Proxy::new(&format!("http://127.0.0.1:{}", proxy_port)).map_err(|e| e.to_string())?;
    let timeout = Duration::from_millis(timeout_ms.clamp(3000, 60000));
    let agent = crate::core::http_builder(timeout).proxy(proxy).timeout_connect(Duration::from_secs(5)).timeout_read(timeout).timeout_write(timeout).build();
    let started = Instant::now();
    let resp = match agent.get(url).call() { Ok(r) => r, Err(e) => return Err(format!("下载请求失败：{}", e)) };
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 32768];
    let mut bytes = 0u64;
    loop {
        if cancel.load(std::sync::atomic::Ordering::SeqCst) { break; }
        if started.elapsed() > timeout { break; }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => bytes += n as u64,
            Err(_) => { if bytes == 0 { return Err("读取测速数据超时".into()); } break; }
        }
        if bytes >= 64 * 1024 * 1024 { break; }
    }
    let secs = started.elapsed().as_secs_f64().max(0.001);
    if bytes == 0 { return Err("没有收到测速数据".into()); }
    Ok((bytes, (bytes as f64 / 1_000_000.0) / secs))
}

pub fn run_singbox_test(node: &Value, exe: &std::path::Path, url: &str, timeout_ms: u64) -> Value {
    use std::process::{Command, Stdio};
    let started = Instant::now();
    let cfg = crate::exporter::render_singbox(&[node.clone()], true);
    let mut v: Value = match serde_json::from_str(&cfg) { Ok(x) => x, Err(e) => return json!({"status":"failed","latencyMs":null,"error":format!("sing-box 配置生成失败：{e}"),"ip":null}) };
    let port = std::net::TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()).unwrap_or(2080);
    if let Some(arr) = v.get_mut("inbounds").and_then(|x| x.as_array_mut()) { if let Some(ib) = arr.first_mut() { ib["listen"] = json!("127.0.0.1"); ib["listen_port"] = json!(port); } }
    let dir = std::env::temp_dir().join(format!("np-sb-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&dir); let cfg_path = dir.join("config.json");
    if std::fs::write(&cfg_path, serde_json::to_vec(&v).unwrap_or_default()).is_err() { return json!({"status":"failed","latencyMs":null,"error":"写入 sing-box 配置失败","ip":null}); }


    let mut cmd = Command::new(exe); cmd.arg("run").arg("-c").arg(&cfg_path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    let mut child = match cmd.spawn() { Ok(c) => c, Err(e) => return json!({"status":"failed","latencyMs":null,"error":format!("启动 sing-box 失败：{e}"),"ip":null}) };
    let mut up = false; let wait = Instant::now();
    while wait.elapsed() < Duration::from_secs(5) { if TcpStream::connect_timeout(&format!("127.0.0.1:{}",port).parse().unwrap(), Duration::from_millis(120)).is_ok() { up = true; break; } if let Ok(Some(_)) = child.try_wait() { break; } std::thread::sleep(Duration::from_millis(120)); }
    let result = if !up { Err("sing-box 启动失败或配置不合法".to_string()) } else {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        download_speed(port, url, timeout_ms.clamp(3000, 10000), &cancel).map(|(_, _)| started.elapsed().as_millis().max(1) as u64)
    };
    let _ = child.kill(); let _ = child.wait(); let _ = std::fs::remove_dir_all(&dir);
    match result { Ok(ms) => json!({"status":"alive","latencyMs":ms,"error":null,"ip":null,"lastTestedAt":crate::core::now_ms()}), Err(e) => json!({"status":"failed","latencyMs":null,"error":e,"ip":null,"lastTestedAt":crate::core::now_ms()}) }
}

pub fn run_xray_test(node: &Value, exe: &std::path::Path, url: &str, timeout_ms: u64) -> Value {
    use std::process::{Command, Stdio};
    let p = node.get("params").cloned().unwrap_or(json!({}));
    let g = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let host = vstr(node, "host"); let port = crate::core::vnum(node, "port", 0.0) as u16;
    let proto = vstr(node, "protocol").to_lowercase();
    let port_in = std::net::TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()).unwrap_or(10809);
    let net = crate::core::Core::node_transport(node);
    let mut stream = serde_json::Map::new();
    stream.insert("network".into(), json!(if net.is_empty() { "tcp".to_string() } else { net.clone() }));
    let sec_q = g("security").to_lowercase();
    let is_reality = sec_q == "reality";
    stream.insert("security".into(), json!(if is_reality { "reality" } else if crate::core::vbool(node,"tls",false) { "tls" } else { "none" }));
    let sni = vstr(node,"sni");
    let fp = { let x = g("fp"); if x.is_empty() { "chrome".to_string() } else { x } };
    if is_reality {
        let pbk = { let x = g("pbk"); if x.is_empty() { g("publicKey") } else { x } };
        let sid = { let x = g("sid"); if x.is_empty() { g("shortId") } else { x } };
        if !sni.is_empty() { stream.insert("tlsSettings".into(), json!({"serverName": sni, "fingerprint": fp})); }
        stream.insert("realitySettings".into(), json!({"serverName": sni, "fingerprint": fp, "publicKey": pbk, "shortId": sid, "spiderX": "/"}));
    } else if !sni.is_empty() { stream.insert("tlsSettings".into(), json!({"serverName": sni, "allowInsecure": true})); }
    if net == "ws" { stream.insert("wsSettings".into(), json!({"path": g("path"), "headers": if g("host").is_empty() { json!({}) } else { json!({"Host": g("host")}) }})); }
    let out = match proto.as_str() {
        "vless" => { let mut u = serde_json::Map::new(); u.insert("address".into(), json!(host)); u.insert("port".into(), json!(port)); u.insert("id".into(), json!(g("uuid"))); u.insert("encryption".into(), json!("none")); let fl = g("flow"); if !fl.is_empty() { u.insert("flow".into(), json!(fl)); } json!({"tag":"proxy","protocol":"vless","settings":Value::Object(u),"streamSettings":stream}) }
        "vmess" => json!({"tag":"proxy","protocol":"vmess","settings":{"vnext":[{"address":host,"port":port,"users":[{"id":g("uuid"),"alterId":g("aid").parse::<i64>().unwrap_or(0),"security":"auto"}]}]},"streamSettings":stream}),
        "trojan" => json!({"tag":"proxy","protocol":"trojan","settings":{"servers":[{"address":host,"port":port,"password":g("password")}]},"streamSettings":stream}),
        "ss" => json!({"tag":"proxy","protocol":"shadowsocks","settings":{"servers":[{"address":host,"port":port,"method":g("method"),"password":g("password")}]},"streamSettings":stream}),
        _ => return json!({"status":"failed","latencyMs":null,"error":"Xray 执行器暂不支持该协议","ip":null}),
    };
    let cfg = json!({"log":{"loglevel":"warning"},"inbounds":[{"listen":"127.0.0.1","port":port_in,"protocol":"http","settings":{"timeout":0}}],"outbounds":[out,{"tag":"direct","protocol":"freedom","settings":{}}]});
    let dir = std::env::temp_dir().join(format!("np-xr-{}", uuid::Uuid::new_v4())); let _ = std::fs::create_dir_all(&dir); let cfg_path = dir.join("config.json");
    if std::fs::write(&cfg_path, serde_json::to_vec(&cfg).unwrap_or_default()).is_err() { return json!({"status":"failed","latencyMs":null,"error":"写入 Xray 配置失败","ip":null}); }
    let err_path = dir.join("xray.err"); let err_file = std::fs::File::create(&err_path).ok();
    let mut cmd = Command::new(exe); cmd.arg("run").arg("-c").arg(&cfg_path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(err_file.map(Stdio::from).unwrap_or_else(Stdio::null));
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    let mut child = match cmd.spawn() { Ok(c) => c, Err(e) => return json!({"status":"failed","latencyMs":null,"error":format!("启动 Xray 失败：{e}"),"ip":null}) };
    let mut up = false; let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) { if TcpStream::connect_timeout(&format!("127.0.0.1:{}",port_in).parse().unwrap(), Duration::from_millis(120)).is_ok() { up = true; break; } if let Ok(Some(_)) = child.try_wait() { break; } std::thread::sleep(Duration::from_millis(120)); }
    let result = if !up { let detail = std::fs::read_to_string(&err_path).unwrap_or_default().trim().chars().take(260).collect::<String>(); Err(if detail.is_empty() { "Xray 启动失败或配置不合法".into() } else { format!("Xray 启动失败：{}", detail) }) } else { let cancel = std::sync::atomic::AtomicBool::new(false); download_speed(port_in, url, timeout_ms.clamp(3000,10000), &cancel).map(|_| started.elapsed().as_millis().max(1) as u64) };
    let _ = child.kill(); let _ = child.wait(); let _ = std::fs::remove_dir_all(&dir);
    match result { Ok(ms) => json!({"status":"alive","latencyMs":ms,"error":null,"ip":null,"lastTestedAt":crate::core::now_ms()}), Err(e) => json!({"status":"failed","latencyMs":null,"error":e,"ip":null,"lastTestedAt":crate::core::now_ms()}) }
}
