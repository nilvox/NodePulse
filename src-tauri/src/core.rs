use crate::parser::{self, ParsedNode};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub const APP_VERSION: &str = "0.7.19";
pub const DEFAULT_UPDATE_REPO: &str = "nilvox/NodePulse";
pub const DEFAULT_CONVERT_PORT: u16 = 25500;
pub const DEFAULT_TEST_URL: &str = "https://cp.cloudflare.com/generate_204";
pub const DEFAULT_SPEED_URL: &str = "https://speed.cloudflare.com/__down?bytes=10485760";

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
pub fn vstr(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(x) => x.to_string(),
    }
}
pub fn vbool(v: &Value, k: &str, default: bool) -> bool {
    match v.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true" || s == "1",
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => default,
    }
}
pub fn vnum(v: &Value, k: &str, default: f64) -> f64 {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.parse().unwrap_or(default),
        _ => default,
    }
}
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 { v.max(lo).min(hi) }
pub fn short_hash(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex::encode(&h.finalize()[..6])
}
pub fn normalize_test_url(u: &str) -> Option<String> {
    let s = u.trim();
    if s.is_empty() { return None; }
    let p = url::Url::parse(s).ok()?;
    if !matches!(p.scheme(), "http" | "https") { return None; }
    if p.host_str().unwrap_or("").is_empty() { return None; }
    Some(s.to_string())
}
pub fn country_code(c: &str) -> String {
    let s = c.trim().to_uppercase();
    if s.len() == 2 && s != "XX" && s.chars().all(|x| x.is_ascii_alphabetic()) { s } else { String::new() }
}
pub fn country_flag(code: &str) -> String {
    let c = country_code(code);
    if c.len() != 2 { return "🌐".into(); }
    c.chars().filter_map(|ch| char::from_u32(0x1F1E6 + (ch as u32 - 'A' as u32))).collect()
}
pub fn country_name(code: &str) -> String {
    let c = country_code(code);
    let name = match c.as_str() {
        "HK" => "中国香港", "MO" => "中国澳门", "TW" => "中国台湾", "CN" => "中国", "JP" => "日本", "KR" => "韩国", "SG" => "新加坡", "US" => "美国",
        "CA" => "加拿大", "GB" => "英国", "DE" => "德国", "FR" => "法国", "NL" => "荷兰", "RU" => "俄罗斯", "AU" => "澳大利亚", "NZ" => "新西兰",
        "IN" => "印度", "ID" => "印度尼西亚", "MY" => "马来西亚", "TH" => "泰国", "VN" => "越南", "PH" => "菲律宾", "TR" => "土耳其", "BR" => "巴西",
        "AR" => "阿根廷", "MX" => "墨西哥", "CL" => "智利", "ZA" => "南非", "AE" => "阿联酋", "SA" => "沙特", "IL" => "以色列", "IT" => "意大利",
        "ES" => "西班牙", "PT" => "葡萄牙", "SE" => "瑞典", "NO" => "挪威", "FI" => "芬兰", "DK" => "丹麦", "CH" => "瑞士", "AT" => "奥地利",
        "BE" => "比利时", "PL" => "波兰", "CZ" => "捷克", "IE" => "爱尔兰", "RO" => "罗马尼亚", "UA" => "乌克兰", "KZ" => "哈萨克斯坦", "PK" => "巴基斯坦",
        "BD" => "孟加拉国", "LK" => "斯里兰卡", "NP" => "尼泊尔", "KH" => "柬埔寨", "LA" => "老挝", "MM" => "缅甸", "MN" => "蒙古", "QA" => "卡塔尔",
        "KW" => "科威特", "BH" => "巴林", "OM" => "阿曼", "JO" => "约旦", "LB" => "黎巴嫩", "CY" => "塞浦路斯", "GR" => "希腊", "HU" => "匈牙利",
        "BG" => "保加利亚", "RS" => "塞尔维亚", "HR" => "克罗地亚", "SK" => "斯洛伐克", "SI" => "斯洛文尼亚", "LT" => "立陶宛", "LV" => "拉脱维亚", "EE" => "爱沙尼亚",
        "IS" => "冰岛", "LU" => "卢森堡", "MT" => "马耳他", "MD" => "摩尔多瓦", "GE" => "格鲁吉亚", "AM" => "亚美尼亚", "AZ" => "阿塞拜疆", "UZ" => "乌兹别克斯坦",
        "KY" => "开曼群岛", "VG" => "英属维尔京群岛", "SC" => "塞舌尔", "MU" => "毛里求斯", "NG" => "尼日利亚", "KE" => "肯尼亚", "EG" => "埃及", "MA" => "摩洛哥",
        "TN" => "突尼斯", "DZ" => "阿尔及利亚", "GH" => "加纳", "ET" => "埃塞俄比亚", "TZ" => "坦桑尼亚", "UG" => "乌干达", "CM" => "喀麦隆", "CI" => "科特迪瓦",
        "SN" => "塞内加尔", "CO" => "哥伦比亚", "PE" => "秘鲁", "VE" => "委内瑞拉", "EC" => "厄瓜多尔", "UY" => "乌拉圭", "PY" => "巴拉圭", "BO" => "玻利维亚",
        "CR" => "哥斯达黎加", "PA" => "巴拿马", "GT" => "危地马拉", "DO" => "多米尼加", "PR" => "波多黎各", "CU" => "古巴", "JM" => "牙买加", "TT" => "特立尼达和多巴哥",
        "BS" => "巴哈马", "BB" => "巴巴多斯", "BZ" => "伯利兹", "HN" => "洪都拉斯", "SV" => "萨尔瓦多", "NI" => "尼加拉瓜", "FJ" => "斐济", "PG" => "巴布亚新几内亚",
        "GU" => "关岛", "MP" => "北马里亚纳群岛", "BN" => "文莱", "TL" => "东帝汶",
        _ => "",
    };
    if name.is_empty() { c } else { name.to_string() }
}

#[derive(Clone, Debug)]
pub struct Filters {
    pub query: String, pub alias: String, pub host: String, pub port: String,
    pub cipher: String, pub transport: String, pub status: String, pub protocol: String,
    pub sub_id: Option<String>, pub sort: String, pub order: String, pub page: i64, pub page_size: i64,
}
impl Default for Filters {
    fn default() -> Self {
        Self { query: String::new(), alias: String::new(), host: String::new(), port: String::new(),
            cipher: "all".into(), transport: "all".into(), status: "all".into(), protocol: "all".into(),
            sub_id: None, sort: "default".into(), order: "asc".into(), page: 1, page_size: 0 }
    }
}
impl Filters {
    pub fn to_value(&self) -> Value {
        json!({"query": self.query, "alias": self.alias, "host": self.host, "port": self.port,
            "cipher": self.cipher, "transport": self.transport, "status": self.status, "protocol": self.protocol,
            "subId": self.sub_id, "sort": self.sort, "order": self.order, "page": self.page, "pageSize": self.page_size})
    }
}

pub struct Core {
    pub app: AppHandle,
    pub data_dir: PathBuf,
    pub state: Value,
    pub selected: HashSet<String>,
    pub filters: Filters,
    pub active_tab: String,
    pub is_testing: Arc<AtomicBool>,
    pub test_cancel: Arc<AtomicBool>,
    pub test_progress: Value,
    pub country_running: Arc<AtomicBool>,
    pub country_cancel: Arc<AtomicBool>,
    pub country_progress: Option<Value>,
    pub speed_running: Arc<AtomicBool>,
    pub speed_cancel: Arc<AtomicBool>,
    pub speed_progress: Option<Value>,
    pub refreshing: HashSet<String>,
    pub banner: Value,
    pub banner_seq: u64,
    pub lan_running: bool,
    pub lan_token: String,
    pub kernel: Option<crate::kernel::KernelSession>,
    pub aux_kernels: Vec<crate::kernel::AuxSession>,
    pub kernel_info: Value,
}

impl Core {
    pub fn new(app: AppHandle) -> Self {
        let data_dir = if let Ok(p) = std::env::var("NODEPULSE_DATA_DIR") {
            PathBuf::from(p)
        } else if let Ok(p) = std::env::var("APPDATA") {
            PathBuf::from(p).join("NodePulse").join("data")
        } else { PathBuf::from("data") };
        let _ = fs::create_dir_all(&data_dir);
        let path = data_dir.join("state.json");
        let mut state: Value = fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({
            "version": APP_VERSION, "settings": {}, "subscriptions": [], "nodes": []
        }));
        if !state.is_object() { state = json!({"version": APP_VERSION, "settings": {}, "subscriptions": [], "nodes": []}); }
        {
            let o = state.as_object_mut().unwrap();
            o.entry("settings").or_insert_with(|| json!({}));
            o.entry("subscriptions").or_insert_with(|| json!([]));
            o.entry("nodes").or_insert_with(|| json!([]));
        }
        let mut c = Self {
            app, data_dir, state, selected: HashSet::new(), filters: Filters::default(),
            active_tab: "nodes".into(),
            is_testing: Arc::new(AtomicBool::new(false)), test_cancel: Arc::new(AtomicBool::new(false)),
            test_progress: json!({"total":0,"done":0,"alive":0,"failed":0,"mode":"tcp"}),
            country_running: Arc::new(AtomicBool::new(false)), country_cancel: Arc::new(AtomicBool::new(false)),
            country_progress: None,
            speed_running: Arc::new(AtomicBool::new(false)), speed_cancel: Arc::new(AtomicBool::new(false)),
            speed_progress: None,
            refreshing: HashSet::new(), banner: Value::Null, banner_seq: 0,
            lan_running: false, lan_token: String::new(), kernel: None, aux_kernels: Vec::new(), kernel_info: Value::Null,
        };
        c.normalize_stored();
        c
    }
    pub fn settings(&self) -> &Value { self.state.get("settings").unwrap_or(&Value::Null) }
    pub fn settings_mut(&mut self) -> &mut Value { self.state.get_mut("settings").unwrap() }
    pub fn nodes(&self) -> &Vec<Value> { self.state.get("nodes").and_then(|x| x.as_array()).unwrap() }
    pub fn nodes_mut(&mut self) -> &mut Vec<Value> { self.state.get_mut("nodes").and_then(|x| x.as_array_mut()).unwrap() }
    pub fn subs(&self) -> &Vec<Value> { self.state.get("subscriptions").and_then(|x| x.as_array()).unwrap() }
    pub fn subs_mut(&mut self) -> &mut Vec<Value> { self.state.get_mut("subscriptions").and_then(|x| x.as_array_mut()).unwrap() }

    fn normalize_stored(&mut self) {
        let s = self.settings_mut();
        let defaults = [
            ("concurrency", json!(64)), ("timeoutMs", json!(2500)), ("testMode", json!("tcp")),
            ("ratePerSec", json!(100)), ("testLimit", json!(0)), ("lanPort", json!(18090)),
            ("speedTestTimeoutMs", json!(15000)), ("speedTestUrl", json!(DEFAULT_SPEED_URL)), ("speedConcurrency", json!(5)),
            ("lowSpeedMBps", json!(0.5)), ("kernelPort", json!(7890)), ("autoRemoveFailed", json!(true)),
            ("themeMode", json!("system")), ("resolveCountries", json!(true)),
            ("onlyEnabledSubs", json!(false)), ("testUrl", Value::Null), ("lanEnabled", json!(false)), ("updateRepo", json!(DEFAULT_UPDATE_REPO)), ("dedupeOnImport", json!(true)),
            ("convertLanEnabled", json!(false)), ("convertLanPort", json!(DEFAULT_CONVERT_PORT)), ("convertToken", json!("")), ("subProxy", json!("")),
        ];
        for (k, v) in defaults { if s.get(k).is_none() { s[k] = v; } }
        if !["tcp","tls","quic","udp","http"].contains(&vstr(s, "testMode").as_str()) { s["testMode"] = json!("tcp"); }
        if !["system","light","dark"].contains(&vstr(s, "themeMode").as_str()) { s["themeMode"] = json!("system"); }
        s["speedConcurrency"] = json!(clamp(vnum(s, "speedConcurrency", 5.0), 1.0, 20.0) as i64);
        let subscriptions: HashSet<String> = self.subs().iter().map(|x| vstr(x, "id")).collect();
        for n in self.nodes_mut() {
            if vstr(n, "id").is_empty() {
                let sub = vstr(n, "subscriptionId");
                let sig = format!("{}|{}|{}|{}", vstr(n,"protocol"), vstr(n,"host"), vstr(n,"port"), now_ms());
                n["id"] = json!(format!("{}-{}", sub, short_hash(&sig)));
            }
            if vstr(n, "status").is_empty() { n["status"] = json!("untested"); }
            if !n.get("favorite").map(|x| x.as_bool().unwrap_or(false)).unwrap_or(false) { n["favorite"] = json!(false); }
            if n.get("params").map(|x| !x.is_object()).unwrap_or(true) { n["params"] = json!({}); }
            let _ = &subscriptions;
        }
        self.state["version"] = json!(APP_VERSION);
    }
    pub fn save(&self) {
        let path = self.data_dir.join("state.json");
        let tmp = self.data_dir.join("state.json.tmp");
        if let Ok(bytes) = serde_json::to_vec(&self.state) {
            if fs::write(&tmp, bytes).is_ok() { let _ = fs::rename(&tmp, &path); }
        }
    }
    pub fn notify(&mut self, text: &str, tone: &str) {
        self.banner_seq += 1;
        self.banner = json!({"id": self.banner_seq, "text": text, "tone": tone});
        self.emit_change();
    }
    pub fn emit_change(&self) { let _ = self.app.emit("np:changed", self.ui_state()); }
    pub fn emit_progress(&self) {
        let p = self.test_progress.clone();
        let _ = self.app.emit("np:progress", json!({"total":p["total"],"done":p["done"],"alive":p["alive"],"failed":p["failed"],"mode":p["mode"],"isTesting": self.is_testing.load(Ordering::SeqCst)}));
    }
    pub fn emit_speed(&self) {
        let p = self.speed_progress.clone().unwrap_or(json!({"total":0,"done":0,"ok":0,"failed":0}));
        let _ = self.app.emit("np:speed", json!({"total":p["total"],"done":p["done"],"ok":p["ok"],"failed":p["failed"],"isSpeedTesting": self.speed_running.load(Ordering::SeqCst)}));
    }
    pub fn emit_country(&self) {
        let p = self.country_progress.clone().unwrap_or(Value::Null);
        let _ = self.app.emit("np:country", p);
    }
    pub fn sub_name(&self, id: &str) -> String {
        self.subs().iter().find(|s| vstr(s, "id") == id).map(|s| vstr(s, "name")).filter(|x| !x.is_empty()).unwrap_or_else(|| "未知订阅".into())
    }
    pub fn node_index(&self, id: &str) -> Option<usize> { self.nodes().iter().position(|n| vstr(n, "id") == id) }
    pub fn effective_test_url(&self) -> String {
        normalize_test_url(&vstr(self.settings(), "testUrl")).unwrap_or_else(|| DEFAULT_TEST_URL.into())
    }
    pub fn node_cipher(n: &Value) -> String {
        let p = n.get("params").cloned().unwrap_or(json!({}));
        let mut c = [vstr(&p,"method"), vstr(&p,"cipher"), n.get("rawClash").map(|x| vstr(x,"cipher")).unwrap_or_default(), vstr(&p,"encryption")]
            .into_iter().find(|x| !x.is_empty()).unwrap_or_default();
        if c.is_empty() {
            if vstr(n,"protocol") == "vmess" { c = "auto".into(); }
            else if vstr(n,"protocol") == "vless" { c = "none".into(); }
        }
        if c.is_empty() { "—".into() } else { c }
    }
    pub fn node_transport(n: &Value) -> String {
        let p = n.get("params").cloned().unwrap_or(json!({}));
        let mut t = [vstr(&p,"network"), vstr(&p,"net"), n.get("rawClash").map(|x| vstr(x,"network")).unwrap_or_default(),
            n.get("rawOutbound").and_then(|x| x.get("transport")).map(|x| vstr(x,"type")).unwrap_or_default()]
            .into_iter().find(|x| !x.is_empty() && x.to_lowercase() != "none").unwrap_or_default();
        if t.is_empty() {
            t = if ["hysteria","hysteria2","tuic"].contains(&vstr(n,"protocol").to_lowercase().as_str()) { "quic".into() } else { "tcp".into() };
        }
        t.to_lowercase()
    }
    pub fn public_node(&self, n: &Value) -> Value {
        let code = country_code(&vstr(n, "countryCode"));
        let id = vstr(n, "id");
        let host = vstr(n, "host");
        let port = vnum(n, "port", 0.0) as i64;
        let endpoint = if host.contains(':') { format!("{}:{}", host, port) } else { format!("{}:{}", host, port) };
        let sub_id = vstr(n, "subscriptionId");
        let p = vstr(n, "protocol");
        json!({
            "id": id, "name": vstr(n,"name"), "protocol": p, "protocolLabel": parser::protocol_label(&p),
            "host": host, "port": port, "tls": n.get("tls").and_then(|x| x.as_bool()).unwrap_or(false),
            "sni": n.get("sni").cloned().unwrap_or(Value::Null), "subscriptionId": sub_id,
            "subscriptionName": self.sub_name(&sub_id), "status": vstr(n,"status"),
            "latencyMs": n.get("latencyMs").cloned().unwrap_or(Value::Null),
            "error": n.get("error").cloned().unwrap_or(Value::Null),
            "favorite": n.get("favorite").and_then(|x| x.as_bool()).unwrap_or(false),
            "countryCode": code, "countryFlag": country_flag(&code), "countryName": country_name(&code),
            "resolvedIp": n.get("resolvedIp").cloned().unwrap_or(Value::Null),
            "lastTestedAt": n.get("lastTestedAt").cloned().unwrap_or(Value::Null),
            "speedMBps": n.get("speedMBps").cloned().unwrap_or(Value::Null),
            "speedError": n.get("speedError").cloned().unwrap_or(Value::Null),
            "cipher": Self::node_cipher(n), "transport": Self::node_transport(n),
            "selected": self.selected.contains(&id), "rawUri": vstr(n,"rawUri"), "endpoint": endpoint
        })
    }
    pub fn subscription_view(&self, s: &Value) -> Value {
        let id = vstr(s, "id");
        let nodes: Vec<&Value> = self.nodes().iter().filter(|n| vstr(n,"subscriptionId") == id).collect();
        let mut map = s.as_object().cloned().unwrap_or_default();
        map.insert("count".into(), json!(nodes.len()));
        map.insert("alive".into(), json!(nodes.iter().filter(|n| vstr(n,"status") == "alive").count()));
        map.insert("failed".into(), json!(nodes.iter().filter(|n| vstr(n,"status") == "failed").count()));
        map.insert("duplicateCount".into(), json!(self.duplicate_count(&id)));
        Value::Object(map)
    }
    pub fn stats(&self) -> Value {
        let enabled: HashSet<String> = self.subs().iter().filter(|s| vbool(s,"enabled",true)).map(|s| vstr(s,"id")).collect();
        let only = vbool(self.settings(), "onlyEnabledSubs", false);
        let (mut active, mut alive, mut failed, mut slow, mut untested, mut testing, mut favorite, mut sum, mut cnt) = (0i64,0i64,0i64,0i64,0i64,0i64,0i64,0i64,0i64);
        for n in self.nodes() {
            if only && !enabled.contains(&vstr(n,"subscriptionId")) { continue; }
            active += 1;
            if vbool(n,"favorite",false) { favorite += 1; }
            match vstr(n,"status").as_str() {
                "alive" => { alive += 1; let l = vnum(n,"latencyMs",0.0); if l >= 800.0 { slow += 1; } if l > 0.0 { sum += l as i64; cnt += 1; } }
                "failed" => failed += 1, "testing" => testing += 1, _ => untested += 1,
            }
        }
        json!({"total": self.nodes().len(), "activeTotal": active, "alive": alive, "failed": failed, "slow": slow,
            "untested": untested, "testing": testing, "favorite": favorite, "subs": self.subs().len(),
            "enabledSubs": self.subs().iter().filter(|s| vbool(s,"enabled",true)).count(),
            "avgLatency": if cnt > 0 { json!((sum as f64 / cnt as f64).round() as i64) } else { Value::Null }})
    }
    pub fn protocol_list(&self) -> Vec<String> {
        let mut s: Vec<String> = self.nodes().iter().map(|n| vstr(n,"protocol").to_lowercase()).collect::<HashSet<_>>().into_iter().collect(); s.sort(); s
    }
    pub fn cipher_list(&self) -> Vec<String> {
        let mut s: Vec<String> = self.nodes().iter().map(|n| Self::node_cipher(n).to_lowercase()).filter(|x| !x.is_empty() && x != "—").collect::<HashSet<_>>().into_iter().collect(); s.sort(); s
    }
    pub fn transport_list(&self) -> Vec<String> {
        let mut s: Vec<String> = self.nodes().iter().map(|n| Self::node_transport(n)).filter(|x| !x.is_empty()).collect::<HashSet<_>>().into_iter().collect(); s.sort(); s
    }
    pub fn lan_info(&self) -> Value {
        json!({"enabled": self.lan_running, "port": vnum(self.settings(),"lanPort",18090.0) as i64, "token": self.lan_token, "hosts": crate::lan::hosts(self.lan_running, vnum(self.settings(),"lanPort",18090.0) as u16, &self.lan_token)})
    }
    pub fn ui_state(&self) -> Value {
        let mut settings = self.settings().clone();
        if let Some(o) = settings.as_object_mut() { o.insert("effectiveTestUrl".into(), json!(self.effective_test_url())); }
        json!({
            "activeTab": self.active_tab, "isTesting": self.is_testing.load(Ordering::SeqCst), "testProgress": self.test_progress,
            "stats": self.stats(), "settings": settings,
            "subscriptions": self.subs().iter().map(|s| self.subscription_view(s)).collect::<Vec<_>>(),
            "filters": self.filters.to_value(), "selectedCount": self.selected.len(), "banner": self.banner,
            "countryProgress": self.country_progress, "lan": self.lan_info(), "kernel": self.kernel_info,
            "appVersion": APP_VERSION, "protocols": self.protocol_list(), "ciphers": self.cipher_list(),
            "transports": self.transport_list(), "speedTesting": self.speed_running.load(Ordering::SeqCst), "speedProgress": self.speed_progress,
            "convertLan": crate::converter::lan_info(self.settings(), &self.data_dir)
        })
    }
    pub fn visible_nodes(&self) -> Vec<&Value> {
        let f = &self.filters;
        let q = f.query.trim().to_lowercase();
        let alias = f.alias.trim().to_lowercase();
        let host_f = f.host.trim().to_lowercase();
        let enabled: HashSet<String> = self.subs().iter().filter(|s| vbool(s,"enabled",true)).map(|s| vstr(s,"id")).collect();
        let only = vbool(self.settings(),"onlyEnabledSubs",false);
        let sub_names: HashMap<String,String> = self.subs().iter().map(|s| (vstr(s,"id"), vstr(s,"name"))).collect();
        let mut base: Vec<&Value> = self.nodes().iter().filter(|n| {
            let sub = vstr(n,"subscriptionId");
            if only && !enabled.contains(&sub) { return false; }
            if let Some(sid) = &f.sub_id { if !sid.is_empty() && &sub != sid { return false; } }
            let p = vstr(n,"protocol").to_lowercase();
            if f.protocol != "all" && p != f.protocol { return false; }
            let st = vstr(n,"status");
            if f.status == "alive" && st != "alive" { return false; }
            if f.status == "failed" && st != "failed" { return false; }
            if f.status == "untested" && st != "untested" { return false; }
            if f.status == "slow" && !(st == "alive" && vnum(n,"latencyMs",0.0) >= 800.0) { return false; }
            if f.status == "favorite" && !vbool(n,"favorite",false) { return false; }
            if !alias.is_empty() && !vstr(n,"name").to_lowercase().contains(&alias) { return false; }
            if !host_f.is_empty() && !vstr(n,"host").to_lowercase().contains(&host_f) { return false; }
            if !f.port.is_empty() && vstr(n,"port") != f.port { return false; }
            if f.cipher != "all" && Self::node_cipher(n).to_lowercase() != f.cipher { return false; }
            if f.transport != "all" && Self::node_transport(n) != f.transport { return false; }
            if !q.is_empty() {
                let hay = format!("{} {} {} {} {} {} {} {}", vstr(n,"name"), vstr(n,"host"), vstr(n,"port"), vstr(n,"protocol"),
                    Self::node_cipher(n), Self::node_transport(n), vstr(n,"countryCode"), sub_names.get(&sub).cloned().unwrap_or_default()).to_lowercase();
                if !hay.contains(&q) { return false; }
            }
            true
        }).collect();
        let desc = f.order == "desc";
        let get_num = |n: &Value, k: &str| n.get(k).and_then(|x| x.as_f64());
        match f.sort.as_str() {
            "default" => if desc { base.reverse(); },
            "latency" => base.sort_by(|a,b| {
                let av = if vstr(a,"status") == "alive" { get_num(a,"latencyMs") } else { None };
                let bv = if vstr(b,"status") == "alive" { get_num(b,"latencyMs") } else { None };
                let r = cmp_opt_num(av,bv,desc); if r == std::cmp::Ordering::Equal { natural_cmp(&vstr(a,"name"), &vstr(b,"name"), desc) } else { r }
            }),
            "speed" => base.sort_by(|a,b| { let r = cmp_opt_num(get_num(a,"speedMBps"),get_num(b,"speedMBps"),desc); if r == std::cmp::Ordering::Equal { natural_cmp(&vstr(a,"name"), &vstr(b,"name"), desc) } else { r } }),
            "name" | "alias" => base.sort_by(|a,b| natural_cmp(&vstr(a,"name"), &vstr(b,"name"), desc)),
            "type" => base.sort_by(|a,b| natural_cmp(&vstr(a,"protocol"), &vstr(b,"protocol"), desc)),
            "host" => base.sort_by(|a,b| natural_cmp(&vstr(a,"host"), &vstr(b,"host"), desc)),
            "port" => base.sort_by(|a,b| { let r = (vnum(a,"port",0.0) - vnum(b,"port",0.0)).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal); if desc { r.reverse() } else { r } }),
            "cipher" => base.sort_by(|a,b| natural_cmp(&Self::node_cipher(a), &Self::node_cipher(b), desc)),
            "transport" => base.sort_by(|a,b| natural_cmp(&Self::node_transport(a), &Self::node_transport(b), desc)),
            "subscription" => base.sort_by(|a,b| natural_cmp(&sub_names.get(&vstr(a,"subscriptionId")).cloned().unwrap_or_default(), &sub_names.get(&vstr(b,"subscriptionId")).cloned().unwrap_or_default(), desc)),
            "result" | "status" => base.sort_by(|a,b| {
                let rank = |s: &str| match s { "alive"=>0, "testing"=>1, "untested"=>2, "failed"=>3, _=>4 };
                let r = rank(&vstr(a,"status")).cmp(&rank(&vstr(b,"status"))).then_with(|| vnum(a,"latencyMs",1e9).partial_cmp(&vnum(b,"latencyMs",1e9)).unwrap_or(std::cmp::Ordering::Equal));
                if desc { r.reverse() } else { r }
            }),
            _ => {}
        }
        base
    }
    pub fn list_nodes(&mut self, args: &Value) -> Value {
        let ephemeral = vbool(args, "ephemeral", false);
        let mut f = self.filters.clone();
        let mut filter_changed = false;
        macro_rules! strf { ($key:expr, $field:ident) => { if args.get($key).is_some() { f.$field = vstr(args,$key); filter_changed = true; } } }
        strf!("query", query); strf!("alias", alias); strf!("host", host); strf!("port", port);
        if args.get("cipher").is_some() { let v = vstr(args,"cipher").to_lowercase(); f.cipher = if v.is_empty() { "all".into() } else { v }; filter_changed = true; }
        if args.get("transport").is_some() { let v = vstr(args,"transport").to_lowercase(); f.transport = if v.is_empty() { "all".into() } else { v }; filter_changed = true; }
        if args.get("status").is_some() { let v = vstr(args,"status").to_lowercase(); if ["all","alive","slow","failed","untested","favorite"].contains(&v.as_str()) { f.status = v; } filter_changed = true; }
        if args.get("protocol").is_some() { let v = vstr(args,"protocol"); f.protocol = if v.is_empty() { "all".into() } else { v }; filter_changed = true; }
        if args.get("subId").is_some() { let v = vstr(args,"subId"); f.sub_id = if v.is_empty() { None } else { Some(v) }; filter_changed = true; }
        if args.get("sort").is_some() { let v = vstr(args,"sort"); if ["default","latency","name","alias","status","result","type","host","port","cipher","transport","subscription","speed"].contains(&v.as_str()) { f.sort = v; } else { f.sort = "default".into(); } }
        if args.get("order").is_some() { f.order = if vstr(args,"order") == "desc" { "desc".into() } else { "asc".into() }; }
        if args.get("page").is_some() { f.page = (vnum(args,"page",1.0) as i64).max(1); }
        if args.get("pageSize").is_some() { let ps = vnum(args,"pageSize",0.0) as i64; f.page_size = if ps == 0 { 0 } else { clamp(ps as f64, 1.0, 500.0) as i64 }; }
        if filter_changed && args.get("page").is_none() { f.page = 1; }
        if !ephemeral { if filter_changed { self.selected.clear(); } self.filters = f.clone(); }
        let _ = self.filters.clone();
        let saved = self.filters.clone();
        self.filters = f.clone();
        let all = self.visible_nodes();
        let total = all.len();
        let (nodes, page, pages): (Vec<Value>, i64, i64) = if f.page_size == 0 {
            (all.iter().map(|n| self.public_node(n)).collect(), 1, 1)
        } else {
            let pages = ((total as i64 + f.page_size - 1) / f.page_size).max(1);
            let page = f.page.min(pages).max(1);
            let start = ((page - 1) * f.page_size) as usize;
            let end = (start + f.page_size as usize).min(total);
            (all[start..end].iter().map(|n| self.public_node(n)).collect(), page, pages)
        };
        let selected_visible = all.iter().filter(|n| self.selected.contains(&vstr(n,"id"))).count();
        let result = json!({"nodes": nodes, "total": total, "page": page, "pageSize": f.page_size, "pages": pages,
            "filters": f.to_value(), "selectionCount": selected_visible,
            "allVisibleSelected": total > 0 && selected_visible == total});
        self.filters = saved;
        result
    }
    pub fn duplicate_count(&self, sub_id: &str) -> usize {
        let mut seen = HashSet::new(); let mut dup = 0;
        for n in self.nodes().iter().filter(|n| vstr(n,"subscriptionId") == sub_id) {
            if !seen.insert(Self::signature(n)) { dup += 1; }
        }
        dup
    }
    pub fn signature(n: &Value) -> String {
        let p = n.get("params").cloned().unwrap_or(json!({}));
        format!("{}|{}|{}|{}|{}", vstr(n,"protocol"), vstr(n,"host"), vstr(n,"port"),
            [vstr(&p,"uuid"), vstr(&p,"password"), vstr(&p,"method")].into_iter().find(|x| !x.is_empty()).unwrap_or_default(), vstr(&p,"path"))
    }
    pub fn new_node(&self, p: &ParsedNode, sub_id: &str, index: usize, seq: &mut u64) -> Value {
        let raw_sig = p.raw_uri.clone().or_else(|| p.raw_clash.as_ref().map(|x| x.to_string())).unwrap_or_else(|| format!("{}|{}|{}", p.protocol, p.host, p.port));
        let sig = format!("{}|{}|{}|{}|{}", p.protocol, p.host, p.port, raw_sig, index);
        let name = if p.name.is_empty() { "未命名节点".to_string() } else { p.name.clone() };
        let _ = seq;
        json!({"id": format!("{}-{}", sub_id, short_hash(&sig)), "name": name, "protocol": p.protocol,
            "host": p.host, "port": p.port, "tls": p.tls, "sni": p.sni, "subscriptionId": sub_id,
            "rawUri": p.raw_uri, "rawClash": p.raw_clash, "rawOutbound": p.raw_outbound, "params": p.params,
            "favorite": false, "status": "untested", "latencyMs": Value::Null, "error": Value::Null,
            "lastTestedAt": Value::Null, "resolvedIp": Value::Null, "countryCode": Value::Null,
            "speedMBps": Value::Null, "speedError": Value::Null, "addedAt": now_ms()})
    }
    /// Parse any supported subscription / client config text. Native parsers first
    /// (URI / base64 / Clash / sing-box / Quantumult X); if nothing matches, let the bundled
    /// subconverter-ng CLI try every input format it understands and re-parse the Clash list.
    pub fn parse_subscription_text(&self, text: &str) -> parser::ParseResult {
        let parsed = parser::parse(text);
        if !parsed.nodes.is_empty() { return parsed; }
        if let Some(clash) = crate::converter::convert_config_text(&self.data_dir, text) {
            let p2 = parser::parse(&clash);
            if !p2.nodes.is_empty() {
                return parser::ParseResult { format: "universal".into(), nodes: p2.nodes, skipped: p2.skipped + parsed.skipped, warnings: parsed.warnings, error: None };
            }
        }
        parsed
    }
    pub fn import_text(&mut self, text: &str, name: &str, url: &str) -> Result<Value, String> {
        assert_subscription_text(text)?;
        let parsed = self.parse_subscription_text(text);
        if parsed.nodes.is_empty() { return Err(parsed.error.unwrap_or_else(|| "没有解析到支持的节点".into())); }
        let sub_id = uuid::Uuid::new_v4().to_string();
        let sub_name = if name.trim().is_empty() { if parsed.format.is_empty() { "订阅".into() } else { parsed.format.clone() } } else { name.trim().to_string() };
        let sub = json!({"id": sub_id, "name": sub_name, "url": url, "enabled": true, "createdAt": now_ms(), "updatedAt": now_ms(), "format": parsed.format, "lastError": Value::Null});
        let mut seq = 0u64;
        let raw_nodes: Vec<Value> = parsed.nodes.iter().enumerate().map(|(i,p)| self.new_node(p, &sub_id, i, &mut seq)).collect();
        let raw_len = raw_nodes.len();
        let new_nodes: Vec<Value> = if vbool(self.settings(), "dedupeOnImport", true) {
            let mut seen: HashSet<String> = self.nodes().iter().map(Self::signature).collect();
            raw_nodes.into_iter().filter(|n| seen.insert(Self::signature(n))).collect()
        } else { raw_nodes };
        let dup_removed = raw_len - new_nodes.len();
        self.subs_mut().push(sub.clone());
        self.nodes_mut().extend(new_nodes.clone());
        self.save();
        let skipped = parsed.skipped + dup_removed;
        let msg = if skipped > 0 { format!("已导入 {} 个节点，跳过 {} 行无法识别", new_nodes.len(), skipped) } else { format!("已导入 {} 个节点", new_nodes.len()) };
        self.notify(&msg, "success");
        Ok(json!({"subscription": self.subscription_view(&sub), "count": new_nodes.len(), "format": parsed.format, "skipped": skipped, "warnings": parsed.warnings}))
    }
    pub fn replace_sub_nodes(&mut self, sub_idx: usize, parsed: &parser::ParseResult) -> Value {
        let sub_id = vstr(&self.subs()[sub_idx], "id");
        let old: Vec<Value> = self.nodes().iter().filter(|n| vstr(n,"subscriptionId") == sub_id).cloned().collect();
        let mut old_by_sig: HashMap<String, Vec<Value>> = HashMap::new();
        for n in &old { old_by_sig.entry(Self::signature(n)).or_default().push(n.clone()); }
        let mut seq = 0u64;
        let mut new_nodes = Vec::new();
        for (i, p) in parsed.nodes.iter().enumerate() {
            let mut n = self.new_node(p, &sub_id, i, &mut seq);
            let sig = Self::signature(&n);
            if let Some(list) = old_by_sig.get_mut(&sig) {
                if !list.is_empty() {
                    let prev = list.remove(0);
                    for k in ["status","latencyMs","error","lastTestedAt","resolvedIp","countryCode","favorite","speedMBps","speedError"] {
                        if let Some(v) = prev.get(k) { n[k] = v.clone(); }
                    }
                }
            }
            new_nodes.push(n);
        }
        if vbool(self.settings(), "dedupeOnImport", true) {
            let mut seen_new = HashSet::new();
            new_nodes.retain(|n| seen_new.insert(Self::signature(n)));
        }
        let old_ids: HashSet<String> = old.iter().map(|n| vstr(n,"id")).collect();
        let new_ids: HashSet<String> = new_nodes.iter().map(|n| vstr(n,"id")).collect();
        for id in old_ids.difference(&new_ids) { self.selected.remove(id); }
        let kept: Vec<Value> = self.nodes().iter().filter(|n| vstr(n,"subscriptionId") != sub_id).cloned().collect();
        *self.nodes_mut() = kept.into_iter().chain(new_nodes.clone()).collect();
        let now = now_ms();
        let sub_name = { let s = &mut self.subs_mut()[sub_idx]; s["updatedAt"] = json!(now); s["lastError"] = Value::Null; s["format"] = json!(parsed.format); vstr(s,"name") };
        self.save();
        self.notify(&format!("已刷新 {}：{} 个节点", sub_name, new_nodes.len()), "success");
        let sub = self.subs()[sub_idx].clone();
        json!({"subscription": self.subscription_view(&sub), "count": new_nodes.len(), "format": parsed.format})
    }
    pub fn rename_entries(&self, nodes: Vec<&Value>, options: &Value) -> Vec<Value> {
        let mut template = vstr(options, "template");
        if template.is_empty() { template = "{flag} {code}-{seq}".into(); }
        let padding = clamp(vnum(options,"padding",2.0), 1.0, 4.0) as usize;
        let start = vnum(options,"start",0.0).max(0.0) as i64;
        let per_country = vbool(options,"resetPerCountry",false);
        let mut counters: HashMap<String,i64> = HashMap::new();
        let mut global = start;
        nodes.iter().map(|n| {
            let code = country_code(&vstr(n,"countryCode"));
            let group = if code.is_empty() { "XX".to_string() } else { code.clone() };
            let seq = if per_country { let c = counters.entry(group.clone()).or_insert(start); let v = *c; *c += 1; v } else { let v = global; global += 1; v };
            let seq_text = format!("{:0width$}", seq, width = padding);
            let mut generated = template.clone()
                .replace("{flag}", &country_flag(&code)).replace("{code}", &group)
                .replace("{country}", &country_name(&code)).replace("{seq}", &seq_text)
                .replace("{protocol}", &parser::protocol_label(&vstr(n,"protocol")))
                .replace("{alias}", &vstr(n,"name"));
            generated = generated.split_whitespace().collect::<Vec<_>>().join(" ");
            if generated.is_empty() { generated = format!("{}-{}", group, seq_text); }
            json!({"id": vstr(n,"id"), "oldName": vstr(n,"name"), "name": generated, "countryCode": code})
        }).collect()
    }
    pub fn rename_targets(&self, scope: &str) -> Vec<&Value> {
        if scope == "selected" { self.nodes().iter().filter(|n| self.selected.contains(&vstr(n,"id"))).collect() }
        else if scope == "all" { self.nodes().iter().collect() }
        else { self.visible_nodes() }
    }
}

fn cmp_opt_num(a: Option<f64>, b: Option<f64>, desc: bool) -> std::cmp::Ordering {
    let r = match (a,b) { (None,None) => std::cmp::Ordering::Equal, (None,_) => std::cmp::Ordering::Greater, (_,None) => std::cmp::Ordering::Less, (Some(x),Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal) };
    if desc { r.reverse() } else { r }
}
fn natural_cmp(a: &str, b: &str, desc: bool) -> std::cmp::Ordering {
    let r = a.to_lowercase().cmp(&b.to_lowercase());
    if desc { r.reverse() } else { r }
}
pub fn assert_subscription_text(text: &str) -> Result<(), String> {
    let t = text.trim_start().to_lowercase();
    if t.starts_with("<!doctype html") || t.starts_with("<html") || (t.starts_with('<') && (t[..t.len().min(800)].contains("<head") || t[..t.len().min(800)].contains("<body"))) {
        return Err("这个地址返回的是网页 HTML，不是订阅内容。请在订阅站复制 Clash / 订阅链接，或直接粘贴节点内容".into());
    }
    Ok(())
}
pub fn b64encode(s: &str) -> String { B64.encode(s.as_bytes()) }
pub fn normalize_url(u: &str) -> Option<String> {
    let mut p = url::Url::parse(u.trim()).ok()?;
    p.set_fragment(None);
    Some(p.to_string())
}
pub fn name_from_url(u: &str) -> String {
    if let Ok(p) = url::Url::parse(u) {
        let host = p.host_str().unwrap_or("").to_string();
        let last = p.path_segments().and_then(|mut s| s.next_back()).unwrap_or("").to_string();
        let n = if last.is_empty() { host } else { format!("{} {}", host, last) };
        n.chars().take(40).collect()
    } else { "订阅".into() }
}
pub fn normalize_proxy(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() { return None; }
    let with_scheme = if s.contains("://") { s.to_string() } else { format!("http://{}", s) };
    if !(with_scheme.starts_with("http://") || with_scheme.starts_with("https://")) { return None; }
    if with_scheme.split("://").nth(1).unwrap_or("").is_empty() { return None; }
    Some(with_scheme)
}
pub fn auto_proxy_urls() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in [system_proxy_from_env(), system_proxy_from_registry()].into_iter().flatten() {
        if !v.contains(&p) { v.push(p); }
    }
    v
}
fn system_proxy_from_env() -> Option<String> {
    for k in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(v) = std::env::var(k) { if let Some(p) = normalize_proxy(&v) { return Some(p); } }
    }
    None
}
#[cfg(windows)]
fn system_proxy_from_registry() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let mut c1 = std::process::Command::new("reg");
    c1.args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyEnable"]);
    c1.creation_flags(0x08000000);
    let o1 = c1.output().ok()?;
    if !String::from_utf8_lossy(&o1.stdout).contains("0x1") { return None; }
    let mut c2 = std::process::Command::new("reg");
    c2.args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyServer"]);
    c2.creation_flags(0x08000000);
    let o2 = c2.output().ok()?;
    let text = String::from_utf8_lossy(&o2.stdout).to_string();
    let val = text.split("REG_SZ").nth(1)?.trim().trim_matches('"').to_string();
    if val.is_empty() { return None; }
    // ProxyServer 可能是 "host:port" 或 "http=host:port;https=host:port"
    let chosen = if val.contains('=') {
        val.split(';').filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("https"))
            .or_else(|| val.split(';').filter_map(|kv| kv.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case("http")))
            .map(|(_, v)| v.to_string()).unwrap_or_default()
    } else { val };
    normalize_proxy(&chosen)
}
#[cfg(not(windows))]
fn system_proxy_from_registry() -> Option<String> { None }

fn fetch_bytes_once(url: &str, timeout_ms: u64, proxy: Option<&str>, max_bytes: usize) -> Result<Vec<u8>, String> {
    let timeout = Duration::from_millis(timeout_ms.clamp(3000, 240000));
    let ua = format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 NodePulse/{}", APP_VERSION);
    let mut b = http_builder(timeout).user_agent(&ua);
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{p}）：{e}"))?;
        b = b.proxy(pr);
    }
    let resp = b.build().get(url)
        .set("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .set("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.7").set("Cache-Control", "no-cache")
        .call().map_err(|e| match e {
            ureq::Error::Status(code, _) => { let hint = match code { 401|403=>"（订阅站拒绝访问，请检查订阅 Token 或地址）",404=>"（订阅地址不存在）",c if c>=500=>"（订阅站服务器错误，请稍后重试）",_=>""}; format!("订阅站返回 HTTP {code}{hint}") }
            ureq::Error::Transport(t) => format!("订阅网络连接失败：{}", t),
        })?;
    let mut bytes = Vec::new();
    resp.into_reader().take((max_bytes + 1) as u64).read_to_end(&mut bytes).map_err(|e| format!("下载失败：{e}"))?;
    if bytes.len() > max_bytes { return Err(format!("内容超过 {}MB 上限", max_bytes / (1024 * 1024))); }
    Ok(bytes)
}

fn github_pages_mirrors(url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(u) = url::Url::parse(url) else { return out; };
    let host = u.host_str().unwrap_or("").to_lowercase();
    let Some(user) = host.strip_suffix(".github.io") else { return out; };
    if user.is_empty() { return out; }
    let segs: Vec<String> = u.path_segments().map(|s| s.filter(|x| !x.is_empty()).map(|x| x.to_string()).collect()).unwrap_or_default();
    if segs.len() < 2 { return out; }
    let repo = &segs[0];
    let rest = segs[1..].join("/");
    let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
    for branch in ["main", "master"] {
        out.push(format!("https://cdn.jsdelivr.net/gh/{user}/{repo}@{branch}/{rest}{query}"));
        out.push(format!("https://cdn.jsdelivr.net/gh/{user}/{repo}@{branch}/dist/{rest}{query}"));
    }
    out
}

const SUB_MAX_BYTES: usize = 25 * 1024 * 1024;

fn rule_fetch_bytes(url: &str, timeout_ms: u64, proxy_setting: &str, kernel_port: u16, max_bytes: usize) -> Result<(Vec<u8>, String), String> {
    let setting = proxy_setting.trim();
    let low = setting.to_lowercase();
    if low == "direct" || low == "off" || low == "直连" {
        let b = fetch_bytes_once(url, timeout_ms, None, max_bytes)?;
        return Ok((b, "直连".into()));
    }
    if !setting.is_empty() && low != "auto" {
        let p = normalize_proxy(setting).ok_or_else(|| "订阅拉取代理格式不正确，请填写如 http://127.0.0.1:7890，或留空使用自动模式".to_string())?;
        let b = fetch_bytes_once(url, timeout_ms, Some(&p), max_bytes)
            .map_err(|e| format!("{} [{}]；可在「设置 → 测速与下载地址 → 订阅拉取代理」中检查代理地址或改为留空自动", e, p))?;
        return Ok((b, format!("手动代理 {}", p)));
    }
    // 自动规则：先直连（短超时）；只有在直连失败（被墙/超时）时才按规则走代理与镜像。
    let short_to = timeout_ms.min(6000);
    let mut last_err: String;
    match fetch_bytes_once(url, short_to, None, max_bytes) {
        Ok(b) => return Ok((b, "直连".into())),
        Err(e) => last_err = format!("{} [直连 {}ms]", e, short_to),
    }
    let mut proxies: Vec<String> = Vec::new();
    let mut pushp = |p: Option<String>, v: &mut Vec<String>| { if let Some(x) = p { if !v.contains(&x) { v.push(x); } } };
    pushp(system_proxy_from_env(), &mut proxies);
    pushp(system_proxy_from_registry(), &mut proxies);
    pushp(Some(format!("http://127.0.0.1:{}", kernel_port)), &mut proxies);
    pushp(Some("http://127.0.0.1:7890".to_string()), &mut proxies);
    for p in &proxies {
        match fetch_bytes_once(url, timeout_ms.min(20000), Some(p), max_bytes) {
            Ok(b) => return Ok((b, format!("代理 {}", p))),
            Err(e) => last_err = format!("{} [{}]", e, p),
        }
    }
    for m in github_pages_mirrors(url) {
        match fetch_bytes_once(&m, timeout_ms, None, max_bytes) {
            Ok(b) => return Ok((b, format!("镜像 {}", m))),
            Err(e) => last_err = format!("{} [{}]", e, m),
        }
    }
    match fetch_bytes_once(url, timeout_ms, None, max_bytes) {
        Ok(b) => Ok((b, "直连（长超时）".into())),
        Err(e) => Err(format!("{} [直连长超时]；{} | 已尝试直连优先、{} 条代理路径与 CDN 镜像。可在「设置 → 测速与下载地址 → 订阅拉取代理」中填写本地代理地址（例如 http://127.0.0.1:7890）", last_err, e, proxies.len())),
    }
}

/// 拉取订阅文本（规则：直连优先 → 失败再按规则走系统代理/内核端口/镜像/直连长超时）
pub fn fetch_text(url: &str, timeout_ms: u64, proxy_setting: &str, kernel_port: u16) -> Result<String, String> {
    fetch_text_via(url, timeout_ms, proxy_setting, kernel_port).map(|(text, _via)| text)
}

/// 拉取文本并返回实际使用的链路（用于内置下载器/诊断显示）。
pub fn fetch_text_via(url: &str, timeout_ms: u64, proxy_setting: &str, kernel_port: u16) -> Result<(String, String), String> {
    let (bytes, via) = rule_fetch_bytes(url, timeout_ms, proxy_setting, kernel_port, SUB_MAX_BYTES)?;
    Ok((parser::decode_subscription_bytes(&bytes), via))
}

/// 拉取二进制内容（模块更新 / 版本检查），与订阅拉取使用同一套规则链路。
pub fn fetch_bytes_via(url: &str, timeout_ms: u64, proxy_setting: &str, kernel_port: u16, max_bytes: usize) -> Result<(Vec<u8>, String), String> {
    rule_fetch_bytes(url, timeout_ms, proxy_setting, kernel_port, max_bytes)
}

/// 清除子进程可能继承的代理环境变量，确保测速内核只按自己的配置直连目标节点。
pub fn clear_proxy_env(cmd: &mut std::process::Command) {
    for k in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] { cmd.env_remove(k); }
    cmd.env("NO_PROXY", "*").env("no_proxy", "*");
}
pub fn http_builder(timeout: Duration) -> ureq::AgentBuilder {
    let b = ureq::AgentBuilder::new().timeout(timeout);
    match native_tls::TlsConnector::new() {
        Ok(c) => b.tls_connector(std::sync::Arc::new(c)),
        Err(_) => b,
    }
}
use std::io::Read;
