use crate::core::{vbool, vnum, vstr, b64encode};
use serde_json::{json, Map, Value};

fn q(n: &Value, k: &str) -> String {
    n.get("params").and_then(|p| p.get(k)).map(|v| match v { Value::String(s)=>s.clone(), Value::Null=>String::new(), x=>x.to_string() }).unwrap_or_default()
}
fn qa(n: &Value, keys: &[&str]) -> String {
    for k in keys { let v = q(n, k); if !v.is_empty() && v != "none" { return v; } }
    String::new()
}
fn host_port(n: &Value) -> (String, u16) {
    (vstr(n,"host"), vnum(n,"port",0.0) as u16)
}

pub fn normalize_vmess_cipher(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "" | "auto" => "auto".to_string(),
        "aes-128-gcm" => "aes-128-gcm".to_string(),
        "chacha20-poly1305" | "chacha20-ietf-poly1305" | "chacha20" => "chacha20-poly1305".to_string(),
        "none" => "none".to_string(),
        "zero" => "zero".to_string(),
        _ => "auto".to_string(),
    }
}

pub fn proxy_object(n: &Value, name: &str) -> Value {
    if let Some(raw) = n.get("rawClash") {
        if raw.is_object() {
            let mut o = raw.as_object().cloned().unwrap_or_default();
            o.insert("name".into(), json!(name));
            return Value::Object(o);
        }
    }
    let p = vstr(n,"protocol").to_lowercase();
    let (server, port) = host_port(n);
    let net = crate::core::Core::node_transport(n);
    let path = q(n,"path"); let host = q(n,"host"); let sni = vstr(n,"sni");
    let mut o = Map::new();
    o.insert("name".into(), json!(name));
    o.insert("type".into(), json!(match p.as_str() { "ss" => "ss", x => x }));
    o.insert("server".into(), json!(server)); o.insert("port".into(), json!(port));
    match p.as_str() {
        "vless" => {
            o.insert("uuid".into(), json!(qa(n, &["uuid","id"]))); o.insert("udp".into(), json!(true));
            let flow = q(n,"flow"); if !flow.is_empty() { o.insert("flow".into(), json!(flow)); }
            if vbool(n,"tls",false) { o.insert("tls".into(), json!(true)); if !sni.is_empty() { o.insert("servername".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true)); }
            let pk = qa(n, &["publicKey","pbk"]);
            if !pk.is_empty() {
                o.insert("reality-opts".into(), json!({"public-key": pk, "short-id": qa(n, &["shortId","sid"])}));
                let fpv = { let f = q(n,"fp"); if f.is_empty() { "chrome".to_string() } else { f } };
                o.insert("client-fingerprint".into(), json!(fpv));
            }
        }
        "vmess" => {
            o.insert("uuid".into(), json!(qa(n, &["uuid","id"]))); o.insert("alterId".into(), json!(qa(n, &["aid","alterId"]).parse::<i64>().unwrap_or(0)));
            o.insert("cipher".into(), json!(normalize_vmess_cipher(&q(n, "scy"))));
            if vbool(n,"tls",false) { o.insert("tls".into(), json!(true)); if !sni.is_empty() { o.insert("servername".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true)); }
        }
        "ss" => {
            o.insert("cipher".into(), json!(qa(n, &["method","cipher"]))); o.insert("password".into(), json!(q(n,"password"))); o.insert("udp".into(), json!(true));
        }
        "trojan" => {
            o.insert("password".into(), json!(q(n,"password"))); if !sni.is_empty() { o.insert("sni".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true)); o.insert("udp".into(), json!(true));
        }
        "hysteria2" | "hysteria" => {
            o.insert("password".into(), json!(q(n,"password"))); if !sni.is_empty() { o.insert("sni".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true));
        }
        "tuic" => {
            o.insert("uuid".into(), json!(q(n,"uuid"))); o.insert("password".into(), json!(q(n,"password"))); if !sni.is_empty() { o.insert("sni".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true));
        }
        "anytls" => {
            o.insert("password".into(), json!(q(n,"password"))); if !sni.is_empty() { o.insert("sni".into(), json!(sni)); } o.insert("skip-cert-verify".into(), json!(true));
        }
        "socks5" | "http" => {
            let u = q(n,"username"); let pw = q(n,"password"); if !u.is_empty() { o.insert("username".into(), json!(u)); } if !pw.is_empty() { o.insert("password".into(), json!(pw)); }
        }
        _ => {}
    }
    if net == "ws" {
        o.insert("network".into(), json!("ws"));
        let mut ws = Map::new();
        if !path.is_empty() { ws.insert("path".into(), json!(path)); }
        if !host.is_empty() { ws.insert("headers".into(), json!({"Host": host})); }
        o.insert("ws-opts".into(), Value::Object(ws));
    } else if net == "grpc" {
        o.insert("network".into(), json!("grpc"));
        let mut g = Map::new();
        let sn = q(n,"serviceName"); g.insert("grpc-service-name".into(), json!(if sn.is_empty() { path } else { sn }));
        o.insert("grpc-opts".into(), Value::Object(g));
    } else if net == "h2" {
        o.insert("network".into(), json!("h2"));
        o.insert("h2-opts".into(), json!({"host": if host.is_empty() { vec![] } else { vec![host] }, "path": path}));
    } else if net == "http" {
        o.insert("network".into(), json!("http"));
        let mut hp = Map::new();
        hp.insert("method".into(), json!("GET"));
        hp.insert("path".into(), json!([if path.is_empty() { "/".to_string() } else { path.clone() }]));
        if !host.is_empty() { hp.insert("headers".into(), json!({"Host": [host.clone()]})); }
        o.insert("http-opts".into(), Value::Object(hp));
    } else if net == "xhttp" {
        o.insert("network".into(), json!("xhttp"));
        let mut xo = Map::new();
        if !path.is_empty() { xo.insert("path".into(), json!(path)); }
        if !host.is_empty() { xo.insert("host".into(), json!(host)); }
        let md = q(n, "mode"); xo.insert("mode".into(), json!(if md.is_empty() { "auto".to_string() } else { md }));
        o.insert("xhttp-opts".into(), Value::Object(xo));
    }
    Value::Object(o)
}

pub fn to_uri(n: &Value) -> String {
    let raw = vstr(n,"rawUri");
    if !raw.is_empty() { return raw; }
    let p = vstr(n,"protocol").to_lowercase();
    let (host, port) = host_port(n);
    let name = vstr(n,"name");
    let enc_name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    let net = crate::core::Core::node_transport(n);
    let path = q(n,"path"); let sni = vstr(n,"sni"); let hosth = q(n,"host");
    let tls = vbool(n,"tls",false);
    match p.as_str() {
        "vless" => {
            let mut u = format!("vless://{}@{}:{}?", q(n,"uuid"), host, port);
            u.push_str(&format!("encryption=none&security={}", if tls { "tls" } else { "none" }));
            u.push_str(&format!("&type={}", net)); if !path.is_empty() { u.push_str(&format!("&path={}", urlencode(&path))); } if !hosth.is_empty() { u.push_str(&format!("&host={}", urlencode(&hosth))); } if !sni.is_empty() { u.push_str(&format!("&sni={}", urlencode(&sni))); }
            format!("{}#{}", u, enc_name)
        }
        "vmess" => {
            let obj = json!({"v":"2","ps":name,"add":host,"port":port.to_string(),"id":q(n,"uuid"),"aid":q(n,"aid"),"scy":if q(n,"scy").is_empty(){"auto".to_string()}else{q(n,"scy")},"net":net,"type":"none","host":hosth,"path":path,"tls":if tls{"tls"}else{""},"sni":sni});
            format!("vmess://{}", b64encode(&obj.to_string()))
        }
        "ss" => {
            let user = b64encode(&format!("{}:{}", q(n,"method"), q(n,"password")));
            format!("ss://{}@{}:{}#{}", user, host, port, enc_name)
        }
        "trojan" => format!("trojan://{}@{}:{}?sni={}&type={}#{}", q(n,"password"), host, port, urlencode(&sni), net, enc_name),
        "hysteria2" => format!("hysteria2://{}@{}:{}?sni={}#{}", q(n,"password"), host, port, urlencode(&sni), enc_name),
        "anytls" => format!("anytls://{}@{}:{}?sni={}#{}", q(n,"password"), host, port, urlencode(&sni), enc_name),
        "tuic" => format!("tuic://{}:{}@{}:{}?sni={}#{}", q(n,"uuid"), q(n,"password"), host, port, urlencode(&sni), enc_name),
        _ => String::new(),
    }
}
fn urlencode(s: &str) -> String { url::form_urlencoded::byte_serialize(s.as_bytes()).collect() }

pub fn render_clash(nodes: &[Value], preset: &str) -> String {
    let proxies: Vec<Value> = nodes.iter().enumerate().map(|(i,n)| proxy_object(n, &format!("np-{}", i))).collect();
    let names: Vec<String> = proxies.iter().enumerate().map(|(i,_)| format!("np-{}", i)).collect();
    let mut root = Map::new();
    root.insert("mixed-port".into(), json!(7890)); root.insert("allow-lan".into(), json!(false));
    root.insert("mode".into(), json!("rule")); root.insert("log-level".into(), json!("info"));
    root.insert("proxies".into(), Value::Array(proxies));
    root.insert("proxy-groups".into(), json!([{"name":"NODEPULSE","type":"select","proxies":names}]));
    let mut rules = vec![
        "DOMAIN-SUFFIX,local,DIRECT","IP-CIDR,127.0.0.0/8,DIRECT","IP-CIDR,10.0.0.0/8,DIRECT","IP-CIDR,172.16.0.0/12,DIRECT","IP-CIDR,192.168.0.0/16,DIRECT","IP-CIDR,100.64.0.0/10,DIRECT"
    ];
    if preset == "full" {
        rules.insert(0, "DOMAIN-SUFFIX,cn,DIRECT");
    }
    rules.push("MATCH,NODEPULSE");
    root.insert("rules".into(), json!(rules));
    serde_yaml::to_string(&Value::Object(root)).unwrap_or_default()
}
pub fn render_singbox(nodes: &[Value], mixed: bool) -> String {
    let mut outbounds = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let p = vstr(n, "protocol").to_lowercase();
        let (server, port) = host_port(n);
        let typ = match p.as_str() { "ss" => "shadowsocks", "socks5" | "socks" => "socks", x => x };
        let mut o = Map::new();
        o.insert("type".into(), json!(typ)); o.insert("tag".into(), json!(format!("np-{}", i)));
        o.insert("server".into(), json!(server)); o.insert("server_port".into(), json!(port));
        match p.as_str() {
            "ss" => { o.insert("method".into(), json!(qa(n, &["method","cipher"]))); o.insert("password".into(), json!(q(n, "password"))); }
            "vless" => {
                o.insert("uuid".into(), json!(qa(n, &["uuid","id"])));
                let flow = q(n, "flow"); if !flow.is_empty() { o.insert("flow".into(), json!(flow)); }
            }
            "vmess" => {
                o.insert("uuid".into(), json!(qa(n, &["uuid","id"])));
                o.insert("security".into(), json!(normalize_vmess_cipher(&q(n, "scy"))));
                let aid = qa(n, &["aid","alterId"]); if !aid.is_empty() { o.insert("alter_id".into(), json!(aid.parse::<i64>().unwrap_or(0))); }
            }
            "trojan" | "hysteria2" | "anytls" => { o.insert("password".into(), json!(q(n, "password"))); }
            "hysteria" => { o.insert("password".into(), json!(q(n, "password"))); }
            "tuic" => {
                o.insert("uuid".into(), json!(qa(n, &["uuid","id"])));
                o.insert("password".into(), json!(q(n, "password")));
                let cc = q(n, "congestion_control"); if !cc.is_empty() { o.insert("congestion_control".into(), json!(cc)); }
                let urm = q(n, "udp_relay_mode"); if !urm.is_empty() { o.insert("udp_relay_mode".into(), json!(urm)); }
            }
            "socks5" | "socks" | "http" => {
                let u = q(n, "username"); let pw = q(n, "password");
                if p.starts_with("socks") { o.insert("version".into(), json!("5")); }
                if !u.is_empty() { o.insert("username".into(), json!(u)); }
                if !pw.is_empty() { o.insert("password".into(), json!(pw)); }
            }
            _ => {}
        }
        let sec = q(n, "security").to_lowercase();
        let pk = qa(n, &["publicKey", "pbk"]);
        let is_reality = sec == "reality" || !pk.is_empty();
        if vbool(n, "tls", false) || is_reality || matches!(p.as_str(), "hysteria2" | "tuic" | "anytls") {
            let sni = vstr(n, "sni");
            let mut tls = Map::new();
            tls.insert("enabled".into(), json!(true));
            if !sni.is_empty() { tls.insert("server_name".into(), json!(sni)); }
            tls.insert("insecure".into(), json!(true));
            let alpn = q(n, "alpn");
            if !alpn.is_empty() { let list: Vec<String> = alpn.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(); if !list.is_empty() { tls.insert("alpn".into(), json!(list)); } }
            if is_reality && !pk.is_empty() {
                tls.insert("reality".into(), json!({"enabled": true, "public_key": pk, "short_id": qa(n, &["shortId","sid"])}));
            }
            o.insert("tls".into(), Value::Object(tls));
        }
        let net = crate::core::Core::node_transport(n);
        let mut tr = Map::new();
        match net.as_str() {
            "ws" => {
                tr.insert("type".into(), json!("ws"));
                let path = q(n, "path"); if !path.is_empty() { tr.insert("path".into(), json!(path)); }
                let hosth = q(n, "host"); if !hosth.is_empty() { tr.insert("headers".into(), json!({"Host": hosth})); }
            }
            "grpc" => {
                tr.insert("type".into(), json!("grpc"));
                let sn = q(n, "serviceName"); let pth = q(n, "path");
                let name = if !sn.is_empty() { sn } else { pth };
                if !name.is_empty() { tr.insert("service_name".into(), json!(name)); }
            }
            "http" | "h2" => {
                tr.insert("type".into(), json!("http"));
                let path = q(n, "path"); if !path.is_empty() { tr.insert("path".into(), json!(path)); }
                let hosth = q(n, "host"); if !hosth.is_empty() { tr.insert("host".into(), json!([hosth])); }
            }
            "httpupgrade" => {
                tr.insert("type".into(), json!("httpupgrade"));
                let path = q(n, "path"); if !path.is_empty() { tr.insert("path".into(), json!(path)); }
                let hosth = q(n, "host"); if !hosth.is_empty() { tr.insert("host".into(), json!(hosth)); }
            }
            _ => {}
        }
        if !tr.is_empty() { o.insert("transport".into(), Value::Object(tr)); }
        outbounds.push(Value::Object(o));
    }
    let mut tags: Vec<String> = (0..nodes.len()).map(|i| format!("np-{}", i)).collect();
    tags.push("direct".into());
    let mut root = Map::new();
    root.insert("log".into(), json!({"level":"info"}));
    if mixed { root.insert("inbounds".into(), json!([{"type":"mixed","tag":"mixed-in","listen":"127.0.0.1","listen_port":2080}])); }
    else { root.insert("inbounds".into(), json!([{"type":"tun","tag":"tun-in","auto_route":true,"strict_route":true,"stack":"system"}])); }
    outbounds.push(json!({"type":"selector","tag":"proxy","outbounds":tags,"default":"np-0"}));
    outbounds.push(json!({"type":"direct","tag":"direct"}));
    root.insert("outbounds".into(), Value::Array(outbounds));
    root.insert("route".into(), json!({"auto_detect_interface":true,"final":"proxy"}));
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
}

pub fn export_nodes(core: &crate::core::Core, format: &str, scope: &str, preset: &str) -> Result<Value, String> {
    let f = match format.to_lowercase().as_str() { "yaml"=>"clash","v2ray"=>"base64","uri"=>"txt","sing-box"=>"singbox","sing-box-mixed"=>"singbox-mixed",x=>x }.to_string();
    if !["txt","base64","clash","singbox","singbox-mixed"].contains(&f.as_str()) { return Err("未知导出格式".into()); }
    let mut nodes: Vec<Value> = match scope {
        "selected" => core.nodes().iter().filter(|n| core.selected.contains(&vstr(n,"id"))).cloned().collect(),
        "alive" => core.nodes().iter().filter(|n| vstr(n,"status") == "alive").cloned().collect(),
        _ => core.nodes().clone(),
    };
    let before = nodes.len();
    if f == "txt" || f == "base64" { nodes.retain(|n| !to_uri(n).is_empty()); }
    else if f == "clash" { nodes.retain(|n| crate::router::mihomo_supports(n)); }
    else if f == "singbox" || f == "singbox-mixed" { nodes.retain(|n| crate::router::singbox_supports(n)); }
    let skipped_unsupported = before - nodes.len();
    if nodes.is_empty() {
        return Err(if skipped_unsupported > 0 { format!("没有符合 {} 导出格式的节点：{} 个节点协议不被该内核/格式支持", f, skipped_unsupported) }
            else { match scope { "alive"=>"暂无可用节点，请先完成测试", "selected"=>"没有已选节点", _=>"没有可导出的节点" }.into() });
    }
    let (content, mime) = match f.as_str() {
        "txt" => { let list: Vec<String> = nodes.iter().map(to_uri).filter(|x| !x.is_empty()).collect(); (format!("{}\n", list.join("\n")), "text/plain") }
        "base64" => { let list: Vec<String> = nodes.iter().map(to_uri).filter(|x| !x.is_empty()).collect(); (b64encode(&format!("{}\n", list.join("\n"))), "text/plain") }
        "clash" => (render_clash(&nodes, preset), "text/yaml"),
        _ => (render_singbox(&nodes, f == "singbox-mixed"), "application/json"),
    };
    let count = nodes.len();
    let ext = match f.as_str() { "clash"=>"yaml", "singbox"|"singbox-mixed"=>"json", _=>"txt" };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let tag = if f == "clash" && preset == "full" { "-ACL4SSR-full" } else { "" };
    Ok(json!({"format": f, "preset": if f=="clash" { json!(if preset=="full"{"full"}else{"compact"}) } else { Value::Null },
        "scope": scope, "fileName": format!("NodePulse-{}-{}{}.{}", now, scope, tag, ext), "content": content,
        "count": count, "skippedUnsupported": skipped_unsupported, "bytes": content.as_bytes().len(), "mime": mime, "testUrl": core.effective_test_url()}))
}
