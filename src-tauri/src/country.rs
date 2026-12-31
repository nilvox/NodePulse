use crate::core::{auto_proxy_urls, http_builder, APP_VERSION};
use serde_json::Value;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn normalize_code(c: &str) -> String {
    let s = c.trim().to_uppercase();
    if s.len() == 2 && s != "XX" && s.chars().all(|x| x.is_ascii_alphabetic()) { s } else { String::new() }
}

pub fn clean_ip(raw: &str) -> String {
    raw.trim().split('%').next().unwrap_or("").trim().trim_matches(|c| c == '[' || c == ']').to_string()
}

pub fn is_ip(raw: &str) -> bool {
    clean_ip(raw).parse::<IpAddr>().is_ok()
}

pub fn is_private(raw: &str) -> bool {
    let s = clean_ip(raw);
    match s.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let o = v4.octets();
            let (a, b) = (o[0], o[1]);
            a == 0 || a == 10 || a == 127
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168)
                || (a == 192 && b == 0 && o[2] == 0)
                || (a == 198 && (b == 18 || b == 19))
                || a >= 224
        }
        Ok(IpAddr::V6(v6)) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() { return true; }
            let seg = v6.segments();
            (seg[0] & 0xffc0) == 0xfe80 || (seg[0] & 0xfe00) == 0xfc00
        }
        Err(_) => false,
    }
}

fn get_json(url: &str, timeout_ms: u64, proxy: Option<&str>) -> Option<Value> {
    let mut b = http_builder(Duration::from_millis(timeout_ms)).user_agent(&format!("NodePulse/{}", APP_VERSION));
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).ok()?;
        b = b.proxy(pr);
    }
    let resp = b.build().get(url).set("Accept", "application/json").call().ok()?;
    let text = resp.into_string().ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

/// Try direct first, then the system proxy candidates (env + Windows registry).
fn fetch_json(url: &str) -> Option<Value> {
    let timeout = 3000;
    if let Some(v) = get_json(url, timeout, None) { return Some(v); }
    for p in auto_proxy_urls() {
        if let Some(v) = get_json(url, timeout, Some(&p)) { return Some(v); }
    }
    None
}

fn lookup_uncached(ip: &str) -> Option<String> {
    // 1) ipwho.is
    if let Some(j) = fetch_json(&format!("https://ipwho.is/{}?fields=success,country_code", ip)) {
        if j.get("success").and_then(|x| x.as_bool()).unwrap_or(true) {
            let c = normalize_code(j.get("country_code").and_then(|x| x.as_str()).unwrap_or(""));
            if !c.is_empty() { return Some(c); }
        }
    }
    // 2) ipapi.co
    if let Some(j) = fetch_json(&format!("https://ipapi.co/{}/json/", ip)) {
        let err = j.get("error").map(|x| match x { Value::Bool(b) => *b, Value::Null => false, _ => true }).unwrap_or(false);
        if !err {
            let c = normalize_code(j.get("country_code").and_then(|x| x.as_str()).unwrap_or(""));
            if !c.is_empty() { return Some(c); }
        }
    }
    // 3) ip-api.com
    if let Some(j) = fetch_json(&format!("http://ip-api.com/json/{}?fields=status,countryCode", ip)) {
        if j.get("status").and_then(|x| x.as_str()).unwrap_or("").eq_ignore_ascii_case("success") {
            let c = normalize_code(j.get("countryCode").and_then(|x| x.as_str()).unwrap_or(""));
            if !c.is_empty() { return Some(c); }
        }
    }
    None
}

pub fn lookup(raw: &str) -> Option<String> {
    let ip = clean_ip(raw);
    if ip.is_empty() || ip.parse::<IpAddr>().is_err() || is_private(&ip) { return None; }
    if let Some(hit) = cache().lock().unwrap().get(&ip) { return hit.clone(); }
    let code = lookup_uncached(&ip);
    cache().lock().unwrap().insert(ip, code.clone());
    code
}
