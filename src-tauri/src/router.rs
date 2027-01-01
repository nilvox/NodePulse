use crate::core::{vstr, Core};
use serde_json::Value;

const MIHOMO: &[&str] = &["ss","ssr","vmess","vless","trojan","hysteria","hysteria2","tuic","anytls","snell","mieru","wireguard","ssh","socks5","socks","http"];
const SINGBOX: &[&str] = &["ss","vmess","vless","trojan","hysteria","hysteria2","tuic","anytls","shadowtls","snell","wireguard","ssh","socks5","socks","http","naive"];
const XRAY: &[&str] = &["vless","vmess","trojan","ss","socks","socks5","http","wireguard"];
fn pget(n: &Value, k: &str) -> String {
    n.get("params").and_then(|p| p.get(k)).map(|v| match v { Value::String(s)=>s.clone(), Value::Null=>String::new(), x=>x.to_string() }).unwrap_or_default()
}
fn proto(n: &Value) -> String { vstr(n, "protocol").to_lowercase() }
fn combo_unsupported(n: &Value) -> Option<String> {
    let p = proto(n);
    let sec = pget(n, "security").to_lowercase();
    if p == "anytls" && (sec == "reality" || !pget(n,"publicKey").is_empty() || !pget(n,"pbk").is_empty()) {
        return Some("AnyTLS + REALITY 组合没有可用内核支持（mihomo 明确不支持），请更换协议组合或等待内核更新".into());
    }
    if p == "hysteria2" && (pget(n,"obfs").to_lowercase() == "gecko") {
        return Some("Hysteria2 gecko 混淆需要较新的内核，请先更新协议内核模块".into());
    }
    None
}
pub fn mihomo_reason(n: &Value) -> Result<(), String> {
    if let Some(r) = combo_unsupported(n) { return Err(r); }
    let p = proto(n);
    if MIHOMO.contains(&p.as_str()) { Ok(()) } else { Err(format!("mihomo 不支持协议 {}", p.to_uppercase())) }
}
pub fn singbox_reason(n: &Value) -> Result<(), String> {
    if let Some(r) = combo_unsupported(n) { return Err(r); }
    let p = proto(n);
    if SINGBOX.contains(&p.as_str()) { Ok(()) } else { Err(format!("sing-box 不支持协议 {}", p.to_uppercase())) }
}
pub fn xray_reason(n: &Value) -> Result<(), String> {
    let p = proto(n);
    if XRAY.contains(&p.as_str()) { Ok(()) } else { Err(format!("Xray 不支持协议 {}", p.to_uppercase())) }
}
pub fn mihomo_supports(n: &Value) -> bool { mihomo_reason(n).is_ok() }
pub fn singbox_supports(n: &Value) -> bool { singbox_reason(n).is_ok() }
/// Decide which kernel should own a node. Runtime availability is checked by the caller.
pub fn preferred_kernel(n: &Value, has_singbox: bool, has_xray: bool) -> (String, bool, String) {
    if let Ok(force) = std::env::var("NODEPULSE_FORCE_KERNEL") {
        let f = force.trim().to_lowercase();
        if f == "xray" && has_xray { return ("xray".into(), true, "测试强制路由到 Xray".into()); }
        if f == "sing-box" && has_singbox { return ("sing-box".into(), true, "测试强制路由到 sing-box".into()); }
        if f == "mihomo" { return ("mihomo".into(), true, "测试强制路由到 mihomo".into()); }
    }
    let proto = proto(n);
    if has_xray && proto == "vless" {
        let sec = pget(n, "security").to_lowercase();
        let flow = pget(n, "flow").to_lowercase();
        let net = pget(n, "network").to_lowercase();
        if sec == "reality" || flow.contains("vision") || net == "xhttp" {
            return ("xray".into(), true, "VLESS/REALITY/Vision/XHTTP 特化路由到 Xray".into());
        }
    }
    if has_singbox && matches!(proto.as_str(), "vless" | "vmess" | "trojan") {
        let net = n.get("params").and_then(|p| p.get("network").or_else(|| p.get("net"))).and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
        if net == "httpupgrade" { return ("sing-box".into(), true, "HTTPUpgrade 传输由 sing-box 执行".into()); }
    }
    // sing-box 原生优势协议优先交给 sing-box（mihomo / Xray 不支持或兼容性较差）。
    if has_singbox && matches!(proto.as_str(), "hysteria2" | "tuic" | "anytls") {
        if let Some(r) = combo_unsupported(n) { return ("none".into(), false, r); }
        return ("sing-box".into(), true, format!("{} 特化路由到 sing-box", proto.to_uppercase()));
    }
    if let Ok(()) = mihomo_reason(n) { return ("mihomo".into(), true, "mihomo 支持该协议".into()); }
    let m_err = mihomo_reason(n).err().unwrap_or_default();
    if let Some(r) = combo_unsupported(n) { return ("none".into(), false, r); }
    if has_singbox && singbox_reason(n).is_ok() { return ("sing-box".into(), true, format!("{}；路由到 sing-box", m_err)); }
    if !has_singbox && singbox_reason(n).is_ok() { return ("sing-box".into(), false, format!("{}；需要安装 sing-box 协议内核模块", m_err)); }
    if has_xray && xray_reason(n).is_ok() { return ("xray".into(), true, format!("{}；路由到 Xray", m_err)); }
    ("none".into(), false, format!("没有内核支持该协议组合：{}", m_err))
}
pub fn route_for_test(n: &Value, has_singbox: bool, has_xray: bool) -> (String, bool, String) {
    preferred_kernel(n, has_singbox, has_xray)
}
pub fn uri_representable(n: &Value) -> bool { !vstr(n, "rawUri").is_empty() || !crate::exporter::to_uri(n).is_empty() }
#[allow(dead_code)]
pub fn route_node(core: &Core, n: &Value) -> (String, bool, String) {
    route_for_test(n, crate::modules::active_exe(&core.data_dir, "sing-box").is_some(), false)
}
