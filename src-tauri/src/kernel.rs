use crate::core::vstr;
use crate::exporter::proxy_object;
use serde_json::{json, Map, Value};
use std::fs;
use std::collections::HashSet;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub fn mihomo_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NODEPULSE_MIHOMO") { let p = PathBuf::from(p); if p.exists() { return Some(p); } }
    if let Ok(base) = std::env::var("NODEPULSE_DATA_DIR") {
        let p = PathBuf::from(base).join("modules").join("mihomo").join("mihomo.exe");
        if p.exists() { return Some(p); }
    } else if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("NodePulse").join("data").join("modules").join("mihomo").join("mihomo.exe");
        if p.exists() { return Some(p); }
    }
    if let Some(p) = resource_path("mihomo.exe") { if p.exists() { return Some(p); } }
    None
}
pub(crate) fn resource_path(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join(name));
            candidates.push(dir.join(name));
            candidates.push(dir.join("_up_").join("resources").join(name));
            if let Some(parent) = dir.parent() { candidates.push(parent.join("resources").join(name)); }
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(name));
    candidates.into_iter().find(|p| p.exists())
}
fn reserved_ports() -> &'static Mutex<HashSet<u16>> {
    static P: OnceLock<Mutex<HashSet<u16>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashSet::new()))
}
/// Allocate a free loopback port and keep it reserved until the session is dropped,
/// so concurrent KernelSessions never pick the same mixed-port / controller-port pair.
fn alloc_port(exclude: u16) -> Option<u16> {
    let mut guard = reserved_ports().lock().unwrap();
    for _ in 0..300 {
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        drop(listener);
        if port != exclude && !guard.contains(&port) { guard.insert(port); return Some(port); }
    }
    None
}
fn release_port(port: u16) {
    if port == 0 { return; }
    if let Ok(mut g) = reserved_ports().lock() { g.remove(&port); }
}
fn wait_port(port: u16, ms: u64) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        if TcpStream::connect_timeout(&format!("127.0.0.1:{}", port).parse().unwrap(), Duration::from_millis(150)).is_ok() { return true; }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

pub struct KernelSession {
    pub child: Child,
    pub dir: PathBuf,
    pub port: u16,
    pub ctrl_port: u16,
    pub names: Vec<String>,
    pub switchable: bool,
}
impl KernelSession {
    pub fn start(nodes: &[Value], fixed_port: Option<u16>, selectable: bool, timeout_ms: u64) -> Result<Self, String> {
        let bin = mihomo_path().ok_or_else(|| "缺少 mihomo 内核".to_string())?;
        let proxies: Vec<Value> = nodes.iter().enumerate().map(|(i, n)| proxy_object(n, &format!("np-{}", i))).collect();
        let names: Vec<String> = (0..nodes.len()).map(|i| format!("np-{}", i)).collect();
        let mut last_err = String::from("mihomo 内核启动超时，请检查节点配置");
        for _attempt in 0..3 {
            let dir = std::env::temp_dir().join(format!("nodepulse-kernel-{}", uuid::Uuid::new_v4()));
            if let Err(e) = fs::create_dir_all(&dir) { last_err = format!("创建临时目录失败：{e}"); continue; }
            let port = match fixed_port { Some(p) => p, None => match alloc_port(0) { Some(p) => p, None => { let _ = fs::remove_dir_all(&dir); return Err("无法分配本地端口".into()); } } };
            let ctrl_port = match alloc_port(port) { Some(p) => p, None => { if fixed_port.is_none() { release_port(port); } let _ = fs::remove_dir_all(&dir); return Err("无法分配本地端口".into()); } };
            let mut root = Map::new();
            root.insert("mixed-port".into(), json!(port));
            root.insert("allow-lan".into(), json!(false));
            root.insert("bind-address".into(), json!("127.0.0.1"));
            root.insert("mode".into(), json!("rule"));
            root.insert("log-level".into(), json!("warning"));
            root.insert("external-controller".into(), json!(format!("127.0.0.1:{}", ctrl_port)));
            root.insert("proxies".into(), Value::Array(proxies.clone()));
            root.insert("proxy-groups".into(), json!([{"name":"NODEPULSE","type":"select","proxies":names}]));
            root.insert("rules".into(), json!(["MATCH,NODEPULSE"]));
            let yaml = match serde_yaml::to_string(&Value::Object(root)) { Ok(y) => y, Err(e) => { last_err = format!("生成 mihomo 配置失败：{e}"); if fixed_port.is_none() { release_port(port); } release_port(ctrl_port); let _ = fs::remove_dir_all(&dir); continue; } };
            if let Err(e) = fs::write(dir.join("config.yaml"), yaml) { last_err = format!("写入内核配置失败：{e}"); if fixed_port.is_none() { release_port(port); } release_port(ctrl_port); let _ = fs::remove_dir_all(&dir); continue; }
            let err_path = dir.join("mihomo.err");
            let err_file = fs::File::create(&err_path).ok();
            let out_file = err_file.as_ref().and_then(|f| f.try_clone().ok());
            let mut cmd = Command::new(&bin);
            cmd.arg("-d").arg(&dir).arg("-f").arg(dir.join("config.yaml")).stdin(Stdio::null()).stdout(out_file.map(Stdio::from).unwrap_or_else(Stdio::null)).stderr(err_file.map(Stdio::from).unwrap_or_else(Stdio::null));
            crate::core::clear_proxy_env(&mut cmd);
        #[cfg(windows)] { cmd.creation_flags(0x08000000); }
            let mut child = match cmd.spawn() { Ok(c) => c, Err(e) => { last_err = format!("启动 mihomo 失败：{e}"); if fixed_port.is_none() { release_port(port); } release_port(ctrl_port); let _ = fs::remove_dir_all(&dir); continue; } };
            let ok = wait_port(port, timeout_ms.max(3000)) && wait_port(ctrl_port, 1500);
            let alive = matches!(child.try_wait(), Ok(None));
            if ok && alive {
                return Ok(Self { child, dir, port, ctrl_port, names, switchable: selectable });
            }
            let _ = child.kill(); let _ = child.wait();
            let detail = fs::read_to_string(&err_path).unwrap_or_default();
            let tail: Vec<&str> = detail.lines().rev().filter(|l| !l.trim().is_empty()).take(2).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            last_err = if tail.is_empty() { "mihomo 内核启动超时，请检查节点配置".to_string() } else { format!("mihomo 启动失败：{}", tail.join(" | ").chars().take(220).collect::<String>()) };
            if fixed_port.is_none() { release_port(port); }
            release_port(ctrl_port);
            let _ = fs::remove_dir_all(&dir);
        }
        Err(last_err)
    }
    pub fn select(&self, name: &str) -> Result<(), String> {
        if !self.switchable { return Ok(()); }
        let u = format!("http://127.0.0.1:{}/proxies/NODEPULSE", self.ctrl_port);
        crate::core::http_builder(Duration::from_secs(3)).build().put(&u)
            .set("Content-Type", "application/json").send_string(&json!({"name": name}).to_string())
            .map(|_| ()).map_err(|e| format!("切换内核节点失败：{e}"))
    }
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
        release_port(self.port); release_port(self.ctrl_port);
    }
}
impl Drop for KernelSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
        release_port(self.port); release_port(self.ctrl_port);
    }
}

pub struct AuxSession {
    pub child: Child,
    pub dir: PathBuf,
    pub port: u16,
    pub kind: String,
    pub count: usize,
}
impl AuxSession {
    pub fn stop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); let _ = fs::remove_dir_all(&self.dir); }
    pub fn start_singbox(nodes: &[Value], port: u16) -> Result<Self, String> {
        let exe = crate::modules::active_exe(&PathBuf::from(std::env::var("NODEPULSE_DATA_DIR").unwrap_or_default()), "sing-box")
            .or_else(|| crate::kernel::resource_path("sing-box.exe")).ok_or_else(|| "缺少 sing-box 内核".to_string())?;
        let yaml = crate::exporter::render_singbox(nodes, true);
        let mut v: Value = serde_json::from_str(&yaml).map_err(|e| e.to_string())?;
        if let Some(arr) = v.get_mut("inbounds").and_then(|x| x.as_array_mut()) { if let Some(ib) = arr.first_mut() { ib["listen"] = json!("127.0.0.1"); ib["listen_port"] = json!(port); } }
        let dir = std::env::temp_dir().join(format!("np-sb-push-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let cfg = dir.join("config.json"); fs::write(&cfg, serde_json::to_vec(&v).unwrap_or_default()).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&exe); cmd.arg("run").arg("-c").arg(&cfg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::core::clear_proxy_env(&mut cmd);
        #[cfg(windows)] { cmd.creation_flags(0x08000000); }
        let mut child = cmd.spawn().map_err(|e| format!("启动 sing-box 失败：{e}"))?;
        if !wait_port(port, 6000) { let _ = child.kill(); return Err("sing-box 推送启动超时".into()); }
        Ok(Self { child, dir, port, kind: "sing-box".into(), count: nodes.len() })
    }
    pub fn start_xray(nodes: &[Value], port: u16) -> Result<Self, String> {
        let data = std::env::var("NODEPULSE_DATA_DIR").unwrap_or_default();
        let exe = crate::modules::active_exe(&PathBuf::from(data), "xray").or_else(|| crate::kernel::resource_path("xray.exe")).ok_or_else(|| "缺少 Xray 内核".to_string())?;
        let mut outs: Vec<Value> = Vec::new(); let mut tags: Vec<String> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let p = n.get("params").cloned().unwrap_or(json!({})); let g = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let proto = crate::core::vstr(n, "protocol").to_lowercase(); let host = crate::core::vstr(n, "host"); let pt = crate::core::vnum(n, "port", 0.0) as u16;
            let tag = format!("np-{i}"); let mut stream = serde_json::Map::new();
            let net = crate::core::Core::node_transport(n); stream.insert("network".into(), json!(if net.is_empty() { "tcp".to_string() } else { net.clone() }));
            let sec = g("security").to_lowercase(); let is_real = sec == "reality"; let sni = crate::core::vstr(n, "sni");
            stream.insert("security".into(), json!(if is_real { "reality" } else if crate::core::vbool(n, "tls", false) { "tls" } else { "none" }));
            if is_real { let fp = { let x = g("fp"); if x.is_empty() { "chrome".into() } else { x } }; stream.insert("tlsSettings".into(), json!({"serverName": sni, "fingerprint": fp})); stream.insert("realitySettings".into(), json!({"serverName": sni, "fingerprint": fp, "publicKey": g("pbk"), "shortId": g("sid"), "spiderX": "/"})); }
            let ob = match proto.as_str() {
                "vless" => { let mut st = serde_json::Map::new(); st.insert("address".into(), json!(host)); st.insert("port".into(), json!(pt)); st.insert("id".into(), json!(g("uuid"))); st.insert("encryption".into(), json!("none")); if !g("flow").is_empty() { st.insert("flow".into(), json!(g("flow"))); } json!({"tag":tag,"protocol":"vless","settings":Value::Object(st),"streamSettings":stream}) }
                "vmess" => json!({"tag":tag,"protocol":"vmess","settings":{"vnext":[{"address":host,"port":pt,"users":[{"id":g("uuid"),"alterId":0,"security":"auto"}]}]},"streamSettings":stream}),
                "trojan" => json!({"tag":tag,"protocol":"trojan","settings":{"servers":[{"address":host,"port":pt,"password":g("password")}]},"streamSettings":stream}),
                _ => continue,
            };
            tags.push(tag); outs.push(ob);
        }
        if outs.is_empty() { return Err("没有 Xray 可处理的节点".into()); }
        let mut all = outs; all.push(json!({"tag":"direct","protocol":"freedom","settings":{}}));
        let _ = tags;
        let cfg = json!({"inbounds":[{"listen":"127.0.0.1","port":port,"protocol":"http","settings":{"timeout":0}}],"outbounds":all});
        let dir = std::env::temp_dir().join(format!("np-xr-push-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let cfgp = dir.join("config.json"); fs::write(&cfgp, serde_json::to_vec(&cfg).unwrap_or_default()).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&exe); cmd.arg("run").arg("-c").arg(&cfgp).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::core::clear_proxy_env(&mut cmd);
        #[cfg(windows)] { cmd.creation_flags(0x08000000); }
        let mut child = cmd.spawn().map_err(|e| format!("启动 Xray 失败：{e}"))?;
        if !wait_port(port, 6000) { let _ = child.kill(); return Err("Xray 推送启动超时".into()); }
        Ok(Self { child, dir, port, kind: "xray".into(), count: nodes.len() })
    }
}
impl Drop for AuxSession { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); let _ = fs::remove_dir_all(&self.dir); } }
