use crate::core::{vnum, vstr};
use crate::modules;
use serde_json::{json, Value};
use std::fs;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static EXT_CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static ACTIVE_PORT: OnceLock<Mutex<u16>> = OnceLock::new();
fn child_mutex() -> &'static Mutex<Option<Child>> { CHILD.get_or_init(|| Mutex::new(None)) }
fn port_mutex() -> &'static Mutex<u16> { ACTIVE_PORT.get_or_init(|| Mutex::new(0)) }
fn ext_child_mutex() -> &'static Mutex<Option<Child>> { EXT_CHILD.get_or_init(|| Mutex::new(None)) }

/// Universal config-text import fallback: feed any client config text (Surge / Shadowrocket /
/// Loon / Surfboard / Quantumult X / Clash / sing-box / V2Ray ...) to the bundled
/// `subconverter-ng convert` CLI and return a Clash `proxies:` YAML list.
pub fn convert_config_text(data_dir: &Path, text: &str) -> Option<String> {
    let exe = modules::active_exe(data_dir, "converter")?;
    let dir = std::env::temp_dir().join(format!("np-import-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).ok()?;
    let fp = dir.join("input.txt");
    std::fs::write(&fp, text.as_bytes()).ok()?;
    let mut cmd = Command::new(&exe);
    cmd.arg("convert").arg("-url").arg(&fp).arg("-target").arg("clash").arg("-list").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)] { cmd.creation_flags(0x08000000); }
    let out = cmd.output().ok();
    let _ = std::fs::remove_dir_all(&dir);
    let out = out?;
    if !out.status.success() { return None; }
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    if s.trim().is_empty() { None } else { Some(s) }
}

pub fn is_running() -> bool {
    let mut guard = child_mutex().lock().unwrap();
    if let Some(ch) = guard.as_mut() {
        match ch.try_wait() {
            Ok(None) => return true,
            _ => { *guard = None; }
        }
    }
    false
}
pub fn stop() {
    let mut guard = child_mutex().lock().unwrap();
    if let Some(mut ch) = guard.take() { let _ = ch.kill(); let _ = ch.wait(); }
    *port_mutex().lock().unwrap() = 0;
    let mut eg = ext_child_mutex().lock().unwrap();
    if let Some(mut ch) = eg.take() { let _ = ch.kill(); let _ = ch.wait(); }
    crate::gateway::stop();
}
pub fn ext_running() -> bool {
    let mut g = ext_child_mutex().lock().unwrap();
    if let Some(ch) = g.as_mut() { match ch.try_wait() { Ok(None) => return true, _ => { *g = None; } } }
    false
}
pub fn start_extended(data_dir: &Path) -> Result<u16, String> {
    let mut g = ext_child_mutex().lock().unwrap();
    if let Some(mut ch) = g.take() { let _ = ch.kill(); let _ = ch.wait(); }
    let exe = modules::active_exe(data_dir, "converter-extended").ok_or_else(|| "Extended 模块未安装".to_string())?;
    let root = exe.parent().ok_or_else(|| "Extended 路径无效".to_string())?.to_path_buf();
    let pref = root.join("base").join("pref.ini");
    if !pref.exists() { return Err("Extended 缺少 base/pref.ini".into()); }
    let mut cmd = Command::new(&exe);
    cmd.current_dir(&root).arg("-f").arg("base/pref.ini").env("SUBCONVERTER_SKIP_AUTO_UPDATE", "1")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { cmd.creation_flags(0x08000000); }
    let mut child = cmd.spawn().map_err(|e| format!("启动 Extended 失败：{e}"))?;
    let port: u16 = 25502;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(8) {
        if TcpStream::connect_timeout(&format!("127.0.0.1:{}", port).parse().unwrap(), Duration::from_millis(150)).is_ok() { *g = Some(child); return Ok(port); }
        if let Ok(Some(_)) = child.try_wait() { break; }
        thread::sleep(Duration::from_millis(150));
    }
    let _ = child.kill(); let _ = child.wait(); Err("Extended 启动超时".into())
}
pub fn lan_info(settings: &Value, _data_dir: &Path) -> Value {
    let port = vnum(settings, "convertLanPort", 25500.0) as u16;
    let token = vstr(settings, "convertToken");
    let running = is_running();
    let ip = crate::lan::local_ip();
    let gw = crate::gateway::gateway_port(port);
    let base = if running { format!("http://{}:{}", ip, gw) } else { String::new() };
    let panel = if running { format!("http://{}:{}/", ip, port) } else { String::new() };
    let hosts = if running && !base.is_empty() {
        vec![json!({"host": ip, "baseUrl": base, "panel": panel,
            "web": format!("{}/?token={}", base, token),
            "subBase": format!("{}/sub?target=clash&list=true&url=", base), "token": token,
            "example": format!("{}/sub?target=clash&list=true&url=<订阅地址URL编码>&token={}", base, token)})]
    } else { vec![] };
    let ext_on = ext_running();
    json!({"enabled": running, "port": port, "token": token, "hosts": hosts,
        "extended": {"running": ext_on, "port": 25502, "panel": if ext_on { "http://127.0.0.1:25502/" } else { "" }}})
}
pub fn start(data_dir: &Path, port: u16, token: &str, sub_proxy: &str, kernel_port: u16) -> Result<(), String> {
    stop();
    let exe = modules::active_exe(data_dir, "converter").ok_or_else(|| "缺少 subconverter-ng 转换模块，请在模块管理中更新/安装".to_string())?;
    let rt = data_dir.join("modules").join("converter").join("runtime");
    fs::create_dir_all(&rt).map_err(|e| format!("创建转换模块运行目录失败：{e}"))?;
    let cfg = rt.join("config.yaml");
    fs::write(&cfg, format!("listen: \"0.0.0.0:{}\"\napi_access_token: \"{}\"\nfetch:\n  allow_private_ips: true\nratelimit:\n  enabled: true\n  requests_per_minute: 120\n  burst: 30\n", port, token)).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&exe);
    cmd.arg("serve").arg("--config").arg(&cfg).arg("--listen").arg(format!("0.0.0.0:{}", port))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { cmd.creation_flags(0x08000000); }
    let mut child = cmd.spawn().map_err(|e| format!("启动转换模块失败：{e}"))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if TcpStream::connect_timeout(&format!("127.0.0.1:{}", port).parse().unwrap(), Duration::from_millis(150)).is_ok() {
            *child_mutex().lock().unwrap() = Some(child); *port_mutex().lock().unwrap() = port;
            crate::gateway::set_cache_dir(data_dir.join("cache").join("convert"));
            let _ = crate::gateway::start(port, port, token, sub_proxy, kernel_port);
            return Ok(());
        }
        if let Ok(Some(_)) = child.try_wait() { break; }
        thread::sleep(Duration::from_millis(120));
    }
    let _ = child.kill(); let _ = child.wait();
    Err(format!("转换模块启动失败或端口 {} 被占用", port))
}
