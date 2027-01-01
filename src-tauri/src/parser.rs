use base64::{engine::general_purpose::STANDARD as B64, Engine};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParsedNode {
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub sni: Option<String>,
    pub raw_uri: Option<String>,
    pub raw_clash: Option<Value>,
    pub raw_outbound: Option<Value>,
    pub params: Value,
}

pub struct ParseResult {
    pub format: String,
    pub nodes: Vec<ParsedNode>,
    pub skipped: usize,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

fn dec(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().to_string()
}
fn arg(parts: &[&str], i: usize) -> String {
    parts.get(i).map(|s| s.to_string()).unwrap_or_default()
}
fn qget(u: &Url, k: &str) -> String {
    u.query_pairs().find(|(a, _)| a == k).map(|(_, b)| b.to_string()).unwrap_or_default()
}
fn params_from_query(u: &Url) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in u.query_pairs() {
        m.insert(k.to_string(), Value::String(v.to_string()));
    }
    m
}
fn host_port(u: &Url, default_port: u16) -> Option<(String, u16)> {
    let h = u.host_str()?.trim_matches(|c| c == '[' || c == ']').to_string();
    Some((h, u.port().unwrap_or(default_port)))
}
fn proto_label(p: &str) -> &'static str {
    match p {
        "ss" => "Shadowsocks",
        "ssr" => "ShadowsocksR",
        "vmess" => "VMess",
        "vless" => "VLESS",
        "trojan" => "Trojan",
        "hysteria" => "Hysteria",
        "hysteria2" => "Hysteria2",
        "tuic" => "TUIC",
        "anytls" => "AnyTLS",
        "socks5" => "SOCKS5",
        "http" => "HTTP",
        "wireguard" => "WireGuard",
        _ => "未知",
    }
}
pub fn protocol_label(p: &str) -> String {
    let low = p.to_lowercase();
    let label = proto_label(&low);
    if label == "未知" { p.to_uppercase() } else { label.to_string() }
}

fn parse_vmess(raw: &str) -> Option<ParsedNode> {
    let body = raw.trim().strip_prefix("vmess://")?;
    let decoded = B64.decode(body.split('#').next().unwrap_or(body)).ok()?;
    let v: Value = serde_json::from_slice(&decoded).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let host = s("add");
    let port: u16 = s("port").parse().ok()?;
    if host.is_empty() || port == 0 { return None; }
    let mut p = Map::new();
    // Canonical internal parameter names (the vmess:// JSON uses id/net/scy; exporters expect uuid/network/scy).
    let uuid = s("id"); if !uuid.is_empty() { p.insert("uuid".into(), json!(uuid)); }
    let aid = s("aid"); if !aid.is_empty() { p.insert("aid".into(), json!(aid)); }
    let scy = s("scy");
    let scy_norm = match scy.trim().to_lowercase().as_str() {
        "" | "auto" => "auto".to_string(),
        "aes-128-gcm" => "aes-128-gcm".to_string(),
        "chacha20-poly1305" | "chacha20-ietf-poly1305" | "chacha20" => "chacha20-poly1305".to_string(),
        "none" => "none".to_string(), "zero" => "zero".to_string(), _ => "auto".to_string(),
    };
    p.insert("scy".into(), json!(scy_norm));
    let net = s("net"); if !net.is_empty() { p.insert("network".into(), json!(net)); }
    let hdr = s("type"); if !hdr.is_empty() && hdr != "none" { p.insert("headerType".into(), json!(hdr)); }
    let hosth = s("host"); if !hosth.is_empty() { p.insert("host".into(), json!(hosth)); }
    let path = s("path"); if !path.is_empty() { p.insert("path".into(), json!(path)); }
    let sni_p = s("sni"); if !sni_p.is_empty() { p.insert("sni".into(), json!(sni_p)); }
    let alpn = s("alpn"); if !alpn.is_empty() { p.insert("alpn".into(), json!(alpn)); }
    let fp = s("fp"); if !fp.is_empty() { p.insert("fp".into(), json!(fp)); }
    let enc = s("encryption"); if !enc.is_empty() { p.insert("encryption".into(), json!(enc)); }
    let tls_s = s("tls");
    if tls_s == "tls" || tls_s == "reality" || tls_s == "true" { p.insert("security".into(), json!(if tls_s == "reality" { "reality" } else { "tls" })); }
    let tls = matches!(tls_s.as_str(), "tls" | "reality" | "true");
    Some(ParsedNode {
        name: { let n = s("ps"); if n.is_empty() { format!("{}:{}", host, port) } else { n } },
        protocol: "vmess".into(), host, port, tls,
        sni: { let x = s("sni"); if x.is_empty() { None } else { Some(x) } },
        raw_uri: Some(raw.to_string()), raw_clash: None, raw_outbound: None,
        params: Value::Object(p),
    })
}

fn parse_ss(raw: &str) -> Option<ParsedNode> {
    let body = raw.trim().strip_prefix("ss://")?;
    let (main, frag) = body.split_once('#').map(|(a,b)|(a,Some(dec(b)))).unwrap_or((body,None));
    let main = main.split('?').next().unwrap_or(main).trim_end_matches('/');
    let (userinfo, hp) = main.rsplit_once('@')?;
    let hostport = hp.trim_end_matches('/');
    let (host, port_s) = if hostport.starts_with('[') {
        let end = hostport.find(']')?;
        (hostport[1..end].to_string(), hostport[end+2..].to_string())
    } else {
        hostport.rsplit_once(':').map(|(h,p)|(h.to_string(),p.to_string()))?
    };
    let port: u16 = port_s.parse().ok()?;
    let ui = dec(userinfo);
    let ui = if ui.contains(':') { ui } else { String::from_utf8(B64.decode(userinfo.trim_end_matches('/')).ok()?).ok()? };
    let (method, password) = ui.split_once(':')?;
    let mut p = Map::new();
    p.insert("method".into(), json!(method)); p.insert("password".into(), json!(password));
    Some(ParsedNode {
        name: frag.filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}:{}", host, port)),
        protocol: "ss".into(), host, port, tls: false, sni: None,
        raw_uri: Some(raw.to_string()), raw_clash: None, raw_outbound: None, params: Value::Object(p),
    })
}

fn parse_url_node(raw: &str, scheme: &str) -> Option<ParsedNode> {
    let u = Url::parse(raw).ok()?;
    let (host, port) = host_port(&u, match scheme { "vless"|"trojan"|"anytls" => 443, "hysteria2"|"hysteria" => 443, _ => 0 })?;
    if host.is_empty() || port == 0 { return None; }
    let mut p = params_from_query(&u);
    let username = dec(u.username());
    let password = dec(u.password().unwrap_or(""));
    match scheme {
        "vless" => { if !username.is_empty() { p.insert("uuid".into(), json!(username)); } }
        "trojan" | "anytls" => { p.insert("password".into(), json!(if password.is_empty() { username } else { password })); }
        "hysteria2" | "hysteria" => {
            let auth = if password.is_empty() { username } else { format!("{}:{}", username, password) };
            p.insert("password".into(), json!(auth));
            p.insert("sni".into(), json!(qget(&u,"sni")));
        }
        "tuic" => {
            p.insert("uuid".into(), json!(username)); p.insert("password".into(), json!(password));
        }
        _ => {}
    }
    let sec = qget(&u, "security");
    let tls = matches!(sec.as_str(), "tls" | "reality") || matches!(scheme, "trojan"|"hysteria"|"hysteria2"|"tuic"|"anytls");
    let network = qget(&u, "type");
    if !network.trim().is_empty() && network.to_lowercase() != "none" && !p.contains_key("network") { p.insert("network".into(), json!(network.to_lowercase())); }
    if matches!(sec.as_str(), "tls"|"reality") && !p.contains_key("security") { p.insert("security".into(), json!(sec)); }
    // VLESS REALITY: URI shares use pbk/sid; mirror them to canonical publicKey/shortId keys used by exporters.
    if sec.eq_ignore_ascii_case("reality") {
        let pbk = qget(&u, "pbk"); if !pbk.is_empty() { p.insert("publicKey".into(), json!(pbk)); }
        let sid = qget(&u, "sid"); if !sid.is_empty() { p.insert("shortId".into(), json!(sid)); }
        let fpv = qget(&u, "fp"); if !fpv.is_empty() { p.insert("fp".into(), json!(fpv)); }
    }
    let sni = { let s = qget(&u,"sni"); if s.is_empty() { qget(&u,"peer") } else { s } };
    let name = dec(u.fragment().unwrap_or(""));
    let name = if name.is_empty() { format!("{}:{}", host, port) } else { name };
    Some(ParsedNode {
        name, protocol: scheme.into(), host, port, tls,
        sni: if sni.is_empty() { None } else { Some(sni) },
        raw_uri: Some(raw.to_string()), raw_clash: None, raw_outbound: None, params: Value::Object(p),
    })
}

fn clash_proxy_to_node(v: &Value, idx: usize) -> Option<ParsedNode> {
    let o = v.as_object()?;
    let get = |k: &str| o.get(k).map(|x| match x { Value::String(s)=>s.clone(), _=>x.to_string() }).unwrap_or_default();
    let typ = get("type").to_lowercase();
    let protocol = match typ.as_str() {
        "shadowsocks" => "ss", "hysteria2" => "hysteria2", "socks5" => "socks5",
        "http" => "http", x => x,
    }.to_string();
    let host = get("server");
    let port: u16 = get("port").parse().ok()?;
    if host.is_empty() || port == 0 { return None; }
    let tls = matches!(typ.as_str(), "trojan"|"hysteria2"|"hysteria"|"tuic"|"anytls")
        || o.get("tls").and_then(|x| x.as_bool()).unwrap_or(false);
    let sni = { let s = get("sni"); if s.is_empty() { get("servername") } else { s } };
    let mut p = Map::new();
    for k in ["uuid","password","cipher","auth","username","network","ws-opts","grpc-opts","reality-opts","client-fingerprint","flow","up","down","alpn"] {
        if let Some(x) = o.get(k) { p.insert(k.to_string(), x.clone()); }
    }
    if !o.contains_key("network") { let n = get("network"); if !n.is_empty() { p.insert("network".into(), json!(n)); } }
    Some(ParsedNode {
        name: { let n = get("name"); if n.is_empty() { format!("节点 {}", idx+1) } else { n } },
        protocol, host, port, tls, sni: if sni.is_empty() { None } else { Some(sni) },
        raw_uri: None, raw_clash: Some(v.clone()), raw_outbound: None, params: Value::Object(p),
    })
}

fn parse_singbox(v: &Value) -> Vec<ParsedNode> {
    let mut out = Vec::new();
    let list = v.get("outbounds").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    for (i, o) in list.iter().enumerate() {
        let typ = o.get("type").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
        if !["vless","vmess","trojan","shadowsocks","hysteria2","tuic","anytls"].contains(&typ.as_str()) { continue; }
        let host = o.get("server").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let port = o.get("server_port").and_then(|x| x.as_u64()).unwrap_or(0) as u16;
        if host.is_empty() || port == 0 { continue; }
        let protocol = if typ == "shadowsocks" { "ss" } else { &typ }.to_string();
        let mut p = Map::new();
        for k in ["uuid","password","method","flow","packet_encoding"] {
            if let Some(x) = o.get(k) { p.insert(k.to_string(), x.clone()); }
        }
        let tls_on = o.get("tls").and_then(|t| t.get("enabled")).and_then(|x| x.as_bool()).unwrap_or(false);
        let sni = o.get("tls").and_then(|t| t.get("server_name")).and_then(|x| x.as_str()).map(|s| s.to_string());
        if let Some(t) = o.get("transport") { p.insert("network".into(), t.get("type").cloned().unwrap_or(json!("tcp"))); if let Some(path) = t.get("path") { p.insert("path".into(), path.clone()); } }
        out.push(ParsedNode {
            name: o.get("tag").and_then(|x| x.as_str()).unwrap_or(&format!("节点 {}", i+1)).to_string(),
            protocol, host, port, tls: tls_on || typ == "trojan" || typ == "hysteria2" || typ == "tuic", sni,
            raw_uri: None, raw_clash: None, raw_outbound: Some(o.clone()), params: Value::Object(p),
        });
    }
    out
}

pub fn decode_subscription_bytes(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) { return s.trim_start_matches('\u{feff}').to_string(); }
    String::from_utf8_lossy(bytes).to_string()
}

fn qx_kv(rest: &str) -> Vec<(String, String)> {
    rest.split(',').map(|p| p.trim()).filter_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        Some((k.trim().to_lowercase(), v.trim().to_string()))
    }).collect()
}

/// Parse Quantumult X `[server_local]` lines (as produced by `target=quanx`), e.g.
/// `vless=host:port, method=none, password=<uuid>, obfs=over-tls, tls-host=..., public-key=..., short-id=..., flow=..., tag=name`
fn parse_quantumultx(text: &str) -> Vec<ParsedNode> {
    let mut nodes = Vec::new();
    let has_header = text.lines().any(|l| l.trim().eq_ignore_ascii_case("[server_local]"));
    let mut in_local = !has_header;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') { continue; }
        if line.starts_with('[') { in_local = line.eq_ignore_ascii_case("[server_local]"); continue; }
        if !in_local { continue; }
        let Some((typ, rest)) = line.split_once('=') else { continue };
        let typ = typ.trim().to_lowercase();
        let (addr, kvs) = match rest.split_once(',') { Some((a, b)) => (a.trim(), qx_kv(b)), None => (rest.trim(), Vec::new()) };
        let (host, port) = match addr.rsplit_once(':') {
            Some((h, p)) => (h.trim().trim_matches(|c| c == '[' || c == ']').to_string(), p.trim().parse::<u16>().unwrap_or(0)),
            None => continue,
        };
        if host.is_empty() || port == 0 { continue; }
        let get = |k: &str| -> String { kvs.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default() };
        let tag = get("tag");
        let name = if tag.is_empty() { format!("{}:{}", host, port) } else { tag };
        let tls_host = { let t = get("tls-host"); if t.is_empty() { get("obfs-host") } else { t } };
        let obfs = get("obfs").to_lowercase();
        let mut params = Map::new();
        let mut tls = false;
        let mut sni: Option<String> = None;
        let mut network = String::new();
        let proto = match typ.as_str() {
            "vless" => {
                params.insert("uuid".into(), json!(get("password")));
                let flow = get("flow"); if !flow.is_empty() { params.insert("flow".into(), json!(flow)); }
                if obfs == "over-tls" || obfs == "wss" || !tls_host.is_empty() { tls = true; }
                if obfs == "ws" || obfs == "wss" { network = "ws".into(); }
                if obfs == "http" { network = "http".into(); }
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                let pk = { let a = get("public-key"); if a.is_empty() { get("publickey") } else { a } };
                if !pk.is_empty() {
                    let sid = { let s = get("short-id"); if s.is_empty() { get("shortid") } else { s } };
                    params.insert("publicKey".into(), json!(pk));
                    params.insert("shortId".into(), json!(sid));
                    params.insert("security".into(), json!("reality"));
                }
                "vless"
            }
            "vmess" => {
                params.insert("uuid".into(), json!(get("password")));
                let m = get("method");
                let scy = match m.trim().to_lowercase().as_str() {
                    "" | "auto" => "auto".to_string(),
                    "aes-128-gcm" => "aes-128-gcm".to_string(),
                    "chacha20-poly1305" | "chacha20-ietf-poly1305" | "chacha20" => "chacha20-poly1305".to_string(),
                    "none" => "none".to_string(),
                    _ => "auto".to_string(),
                };
                params.insert("scy".into(), json!(scy));
                if obfs == "ws" || obfs == "wss" { network = "ws".into(); tls = tls || obfs == "wss"; }
                if get("tls-verification") == "true" || !get("tls-host").is_empty() { tls = true; }
                if !get("tls-host").is_empty() { sni = Some(get("tls-host")); }
                "vmess"
            }
            "trojan" => {
                params.insert("password".into(), json!(get("password")));
                tls = true;
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                if obfs == "ws" || obfs == "wss" { network = "ws".into(); }
                "trojan"
            }
            "shadowsocks" | "ss" => {
                params.insert("method".into(), json!(get("method")));
                params.insert("password".into(), json!(get("password")));
                "ss"
            }
            "hysteria2" | "hy2" | "hysteria" => {
                let pw = { let a = get("auth"); if a.is_empty() { get("password") } else { a } };
                params.insert("password".into(), json!(pw));
                tls = true;
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                if typ == "hysteria" { "hysteria" } else { "hysteria2" }
            }
            "tuic" => {
                let pw = get("password");
                let uuid = { let u = get("uuid"); if u.is_empty() { pw.clone() } else { u } };
                params.insert("uuid".into(), json!(uuid));
                params.insert("password".into(), json!(pw));
                tls = true;
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                "tuic"
            }
            "anytls" => {
                params.insert("password".into(), json!(get("password")));
                tls = true;
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                "anytls"
            }
            "http" | "socks5" | "socks" => {
                let u = get("username"); let pw = get("password");
                if !u.is_empty() { params.insert("username".into(), json!(u)); }
                if !pw.is_empty() { params.insert("password".into(), json!(pw)); }
                if obfs == "over-tls" { tls = true; }
                if !tls_host.is_empty() { sni = Some(tls_host.clone()); }
                if typ == "http" { "http" } else { "socks5" }
            }
            _ => continue,
        };
        if !network.is_empty() { params.insert("network".into(), json!(network.clone())); }
        if network == "ws" {
            let path = { let a = get("obfs-uri"); if a.is_empty() { get("obfs-path") } else { a } };
            if !path.is_empty() { params.insert("path".into(), json!(path)); }
            let hosth = get("obfs-host"); if !hosth.is_empty() { params.insert("host".into(), json!(hosth)); }
        }
        nodes.push(ParsedNode { name, protocol: proto.to_string(), host, port, tls, sni, raw_uri: None, raw_clash: None, raw_outbound: None, params: Value::Object(params) });
    }
    nodes
}

pub fn parse(text: &str) -> ParseResult {
    let mut text = text.trim_start_matches('\u{feff}').trim().to_string();
    if text.is_empty() {
        return ParseResult { format: "unknown".into(), nodes: vec![], skipped: 0, warnings: vec![], error: Some("内容为空".into()) };
    }
    let mut format = "uri".to_string();
    // A base64 subscription is one long token without a scheme or YAML.
    if !text.contains("://") && !text.contains("proxies:") && !text.contains("[server_local]") && !text.trim_start().starts_with("vless=") && !text.trim_start().starts_with("vmess=") && !text.trim_start().starts_with("trojan=") && !text.trim_start().starts_with("shadowsocks=") {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() > 16 {
            if let Ok(decoded) = B64.decode(&compact).or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&compact)) {
                if let Ok(s) = String::from_utf8(decoded) { if s.contains("://") { text = s; format = "base64".to_string(); } }
            }
        }
    }
    let mut nodes = Vec::new();
    let mut skipped = 0usize;
    if text.contains("[server_local]") || text.lines().take(40).any(|l| { let t = l.trim(); t.starts_with("vless=") || t.starts_with("vmess=") || t.starts_with("trojan=") || t.starts_with("shadowsocks=") }) {
        format = "quantumultx".to_string();
        nodes = parse_quantumultx(&text);
    } else if text.contains("proxies:") {
        format = "clash".to_string();
        match serde_yaml::from_str::<serde_yaml::Value>(&text) {
            Ok(y) => {
                let j = serde_json::to_value(y).unwrap_or(Value::Null);
                if let Some(list) = j.get("proxies").and_then(|x| x.as_array()) {
                    for (i, v) in list.iter().enumerate() { if let Some(n) = clash_proxy_to_node(v, i) { nodes.push(n); } else { skipped += 1; } }
                }
            }
            Err(e) => return ParseResult { format: format.clone(), nodes, skipped, warnings: vec![], error: Some(format!("YAML 解析失败：{e}")) },
        }
    } else if text.trim_start().starts_with('{') {
        format = "singbox".to_string();
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => nodes = parse_singbox(&v),
            Err(e) => return ParseResult { format: format.clone(), nodes, skipped, warnings: vec![], error: Some(format!("JSON 解析失败：{e}")) },
        }
    } else {
        let lines: Vec<String> = if text.contains("://") {
            text.lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
        } else {
            // single base64 payload after re-check
            let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            B64.decode(&compact).ok().and_then(|b| String::from_utf8(b).ok()).map(|s| s.lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default()
        };
        for raw in lines {
            let scheme = raw.split("://").next().unwrap_or("").to_lowercase();
            let parsed = match scheme.as_str() {
                "vmess" => parse_vmess(&raw),
                "ss" => parse_ss(&raw),
                "vless"|"trojan"|"hysteria"|"hysteria2"|"hy2"|"tuic"|"anytls" => parse_url_node(&raw, if scheme == "hy2" { "hysteria2" } else { &scheme }),
                _ => parse_url_node(&raw, &scheme),
            };
            if let Some(n) = parsed { nodes.push(n); } else { skipped += 1; }
        }
    }
    let error = if nodes.is_empty() { Some("没有解析到支持的节点".to_string()) } else { None };
    ParseResult { format, nodes, skipped, warnings: vec![], error }
}
