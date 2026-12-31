use crate::core::{http_builder, now_ms, vstr, APP_VERSION};
use crate::kernel::resource_path;
use serde_json::{json, Value};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct ModuleDef {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub asset_key: &'static str,
    pub exe: &'static str,
    pub bundled_version: &'static str,
    pub desc: &'static str,
    pub protocols: &'static str,
}
pub const DEFS: &[ModuleDef] = &[
    ModuleDef { id: "mihomo", name: "Mihomo 协议内核", repo: "MetaCubeX/mihomo", asset_key: "windows-amd64-compatible", exe: "mihomo.exe", bundled_version: "1.19.35",
        desc: "主协议内核：Clash 系订阅与主流节点运行/测速。", protocols: "VLESS/REALITY/Vision/XHTTP、VMess、Trojan、SS/SSR、Hysteria/Hysteria2、TUIC、AnyTLS、Snell、Mieru、WireGuard、SSH" },
    ModuleDef { id: "sing-box", name: "sing-box 协议内核", repo: "SagerNet/sing-box", asset_key: "windows-amd64", exe: "sing-box.exe", bundled_version: "1.14.12",
        desc: "备用协议内核：mihomo 不支持的协议/组合作为回退。", protocols: "AnyTLS、ShadowTLS、Snell、Hysteria2、TUIC、VLESS/REALITY、WireGuard、SSH、Naive" },
    ModuleDef { id: "converter", name: "subconverter-ng 转换模块", repo: "Jungley8/subconverter-ng", asset_key: "windows_amd64.zip", exe: "subconverter-ng.exe", bundled_version: "0.20.0",
        desc: "订阅导入/导出格式转换与局域网 /sub 转换服务。", protocols: "URI/Base64、Clash、sing-box、Surge、Quantumult X 等订阅格式互转" },
    ModuleDef { id: "xray", name: "Xray-core 协议内核", repo: "XTLS/Xray-core", asset_key: "windows-64", exe: "xray.exe", bundled_version: "26.12.22",
        desc: "第三协议内核：VLESS/REALITY/Vision/XHTTP 等 Xray 系协议特化与回退（模块可独立安装/更新）。", protocols: "VLESS（REALITY / XTLS-Vision / XHTTP / XUDP）、VMess、Trojan、Shadowsocks、WireGuard、SOCKS5、HTTP" },
    ModuleDef { id: "converter-extended", name: "SubConverter-Extended 规则增强模块", repo: "Aethersailor/SubConverter-Extended", asset_key: "windows-amd64", exe: "subconverter.exe", bundled_version: "1.16.5",
        desc: "规则/Proxy Provider/模板增强转换引擎（可选安装，独立更新）。", protocols: "Mihomo Proxy Provider、Surge/QX/Loon/Surfboard/Stash 远程资源、ACL4SSR 规则、规则前插/后插" },
];
pub fn def(id: &str) -> Option<&'static ModuleDef> { DEFS.iter().find(|d| d.id == id) }
pub fn module_dir(data_dir: &Path, id: &str) -> PathBuf { data_dir.join("modules").join(id) }

pub fn semver(v: &str) -> Vec<i64> {
    let s = v.trim().trim_start_matches(['v', 'V']);
    s.split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap_or("").split('.').filter_map(|x| x.parse::<i64>().ok()).collect()
}
pub fn cmp_ver(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (semver(a), semver(b));
    if x.is_empty() || y.is_empty() { return a.cmp(b); }
    let n = x.len().max(y.len()); x.resize(n, 0); y.resize(n, 0); x.cmp(&y)
}
fn read_meta(data_dir: &Path, id: &str) -> Option<Value> {
    fs::read(module_dir(data_dir, id).join("module.json")).ok().and_then(|b| serde_json::from_slice(&b).ok())
}
pub fn active_exe(data_dir: &Path, id: &str) -> Option<PathBuf> {
    let d = def(id)?;
    let updated = module_dir(data_dir, id).join(d.exe);
    if updated.exists() { return Some(updated); }
    if id == "converter-extended" {
        if let Some(p) = resource_path("converter-extended/subconverter.exe") { if p.exists() { return Some(p); } }
    }
    if let Some(bundled) = resource_path(d.exe) { if bundled.exists() { return Some(bundled); } }
    None
}
pub fn module_info(data_dir: &Path, id: &str) -> Value {
    let Some(d) = def(id) else { return json!({"id": id, "installed": false, "error": "未知模块"}); };
    let exe = active_exe(data_dir, id);
    let meta = read_meta(data_dir, id);
    let updated_exists = module_dir(data_dir, id).join(d.exe).exists();
    let version = meta.as_ref().map(|m| vstr(m, "version")).filter(|x| !x.is_empty())
        .unwrap_or_else(|| if updated_exists { d.bundled_version.to_string() } else if exe.is_some() { d.bundled_version.to_string() } else { String::new() });
    let installed = exe.is_some();
    let path = exe.map(|p| p.to_string_lossy().to_string());
    json!({
        "id": d.id, "name": d.name, "repo": d.repo, "description": d.desc, "protocols": d.protocols,
        "installed": installed, "version": if version.is_empty() { Value::Null } else { json!(version) },
        "path": path, "source": if updated_exists { "updated" } else if installed { "bundled" } else { "missing" },
        "bundledVersion": if d.bundled_version.is_empty() { Value::Null } else { json!(d.bundled_version) }
    })
}
pub fn list_modules(data_dir: &Path) -> Value {
    let mut list: Vec<Value> = DEFS.iter().map(|d| module_info(data_dir, d.id)).collect();
    list.insert(0, json!({"id":"shell","name":"NodePulse 壳与界面","repo":"nilvox/NodePulse","version":APP_VERSION,"installed":true,"source":"bundled","description":"界面、列表、任务调度与协议路由。","protocols":"不直接实现节点协议；协议由独立内核模块负责。"}));
    json!({"modules": list, "dataDir": data_dir.join("modules").to_string_lossy()})
}
pub fn check_module(data_dir: &Path, id: &str) -> Result<Value, String> {
    let d = def(id).ok_or_else(|| format!("未知模块：{id}"))?;
    let api = format!("https://api.github.com/repos/{}/releases/latest", d.repo);
    let agent = http_builder(Duration::from_secs(20)).user_agent(&format!("NodePulse/{}", APP_VERSION)).build();
    let resp = agent.get(&api).set("Accept", "application/vnd.github+json").call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("{} 更新检查失败：HTTP {code}", d.name),
        ureq::Error::Transport(t) => format!("{} 更新检查失败：{}", d.name, t),
    })?;
    let mut body = String::new(); resp.into_reader().take(2 * 1024 * 1024).read_to_string(&mut body).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = vstr(&v, "tag_name"); let latest = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let mut info = module_info(data_dir, id);
    let cur = info.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut picked: Option<(String, String, u64)> = None;
    if let Some(arr) = v.get("assets").and_then(|x| x.as_array()) {
        for a in arr {
            let name = vstr(a, "name"); let lname = name.to_lowercase();
            if !lname.contains(d.asset_key) { continue; }
            if d.id == "mihomo" && (lname.contains("go1") || lname.contains("-v1-") || lname.contains("-v2-") || lname.contains("-v3-")) { continue; }
            if d.id == "converter" && (lname.ends_with(".sbom.json") || lname.ends_with(".sha256")) { continue; }
            picked = Some((vstr(a, "browser_download_url"), name, a.get("size").and_then(|x| x.as_u64()).unwrap_or(0)));
            break;
        }
    }
    let has_update = if cur.is_empty() { true } else { cmp_ver(&latest, &cur) == std::cmp::Ordering::Greater };
    info["latest"] = json!(latest); info["hasUpdate"] = json!(has_update);
    info["notes"] = json!(vstr(&v, "body")); info["releaseUrl"] = json!(vstr(&v, "html_url"));
    info["downloadUrl"] = json!(picked.as_ref().map(|x| x.0.clone()).unwrap_or_default());
    info["assetName"] = json!(picked.as_ref().map(|x| x.1.clone()).unwrap_or_default());
    info["assetSize"] = json!(picked.as_ref().map(|x| x.2).unwrap_or(0));
    info["message"] = json!(if has_update { format!("{}：最新 v{}（当前 {}）", d.name, latest, if cur.is_empty(){"未安装"}else{&cur}) } else { format!("{} 已是最新 v{}", d.name, latest) });
    if picked.is_none() { info["message"] = json!(format!("{}：最新 Release v{} 未找到匹配 Windows 资产", d.name, latest)); }
    Ok(info)
}
pub fn update_module(data_dir: &Path, id: &str) -> Result<Value, String> {
    let d = def(id).ok_or_else(|| format!("未知模块：{id}"))?;
    let checked = check_module(data_dir, id)?;
    let url = vstr(&checked, "downloadUrl"); let version = vstr(&checked, "latest");
    if url.is_empty() { return Err(format!("{} 的最新 Release 没有 Windows 资产", d.name)); }
    let agent = http_builder(Duration::from_secs(240)).user_agent(&format!("NodePulse/{}", APP_VERSION)).build();
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(custom) = std::env::var("NODEPULSE_GH_MIRROR") {
        let m = custom.trim().trim_end_matches('/');
        if !m.is_empty() { candidates.push(format!("{}/{}", m, url)); }
    }
    for m in ["https://gh-proxy.com/", "https://ghproxy.net/"] { candidates.push(format!("{}{}", m, url)); }
    candidates.push(url.clone());
    let mut bytes = Vec::new();
    let mut last_err = String::new();
    for cand in &candidates {
        match agent.get(cand).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                match resp.into_reader().take(160 * 1024 * 1024).read_to_end(&mut buf) {
                    Ok(n) if n > 1024 && buf.starts_with(b"PK") => { bytes = buf; last_err.clear(); break; }
                    Ok(_) => { last_err = "下载内容不是有效 ZIP（可能被镜像限流）".into(); }
                    Err(e) => { last_err = format!("读取下载数据失败：{e}"); }
                }
            }
            Err(e) => { last_err = format!("{}", e); }
        }
    }
    if bytes.is_empty() { return Err(format!("下载 {} 失败（已尝试镜像与直连）：{}", d.name, last_err)); }
    if bytes.len() < 1024 { return Err("下载的模块包为空或不完整".into()); }
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|e| format!("模块包不是有效 ZIP：{e}"))?;
    if id == "converter-extended" {
        let dir = module_dir(data_dir, id); fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = f.name().replace('\\', "/");
            let rel: Vec<&str> = name.split('/').filter(|x| !x.is_empty() && *x != "." && *x != "..").collect();
            if rel.is_empty() { continue; }
            let mut out = dir.clone();
            if rel.len() > 1 && (rel[0].eq_ignore_ascii_case("SubConverter-Extended") || rel[0] == "subconverter-extended") {
                for part in &rel[1..] { out.push(part); }
            } else { for part in &rel { out.push(part); } }
            if f.is_dir() { let _ = fs::create_dir_all(&out); continue; }
            if let Some(parent) = out.parent() { let _ = fs::create_dir_all(parent); }
            let mut buf = Vec::new(); let _ = f.read_to_end(&mut buf); let _ = fs::write(&out, buf);
        }
        let meta = json!({"version": version, "asset": vstr(&checked,"assetName"), "installedAt": now_ms(), "source": d.repo});
        fs::write(dir.join("module.json"), serde_json::to_vec_pretty(&meta).unwrap_or_default()).map_err(|e| e.to_string())?;
        let mut info = module_info(data_dir, id); info["message"] = json!(format!("{} 已更新到 v{}，新任务自动使用新模块", d.name, version));
        return Ok(info);
    }
    let mut picked: Option<(String, Vec<u8>)> = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().to_string();
        let base = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
        if base == d.exe.to_lowercase() || base.ends_with(".exe") {
            let mut buf = Vec::new(); f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            let better = base == d.exe.to_lowercase();
            if picked.is_none() || better { picked = Some((name, buf)); }
            if better { break; }
        }
    }
    let (_, buf) = picked.ok_or_else(|| format!("模块包里没有找到 {}", d.exe))?;
    let dir = module_dir(data_dir, id); fs::create_dir_all(&dir).map_err(|e| format!("创建模块目录失败：{e}"))?;
    let target = dir.join(d.exe); let tmp = dir.join(format!("{}.new", d.exe));
    fs::write(&tmp, buf).map_err(|e| format!("写入新模块失败（可能正被占用）：{e}"))?;
    if target.exists() { let old = dir.join(format!("{}.old", d.exe)); let _ = fs::remove_file(&old); let _ = fs::rename(&target, &old); }
    fs::rename(&tmp, &target).map_err(|e| format!("替换模块失败：{e}"))?;
    let meta = json!({"version": version, "asset": vstr(&checked,"assetName"), "installedAt": now_ms(), "source": d.repo});
    fs::write(dir.join("module.json"), serde_json::to_vec_pretty(&meta).unwrap_or_default()).map_err(|e| e.to_string())?;
    let mut info = module_info(data_dir, id); info["message"] = json!(format!("{} 已更新到 v{}，新任务自动使用新模块", d.name, version));
    Ok(info)
}
#[allow(dead_code)]
pub fn run_version(exe: &Path, arg: &str) -> String {
    Command::new(exe).arg(arg).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}
