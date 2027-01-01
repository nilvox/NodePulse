use crate::core::*;
use crate::exporter;
use crate::kernel::KernelSession;
use crate::lan;
use crate::modules;
use crate::parser;
use crate::router;
use crate::tester;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::AppHandle;

pub struct AppState(pub Arc<Mutex<Core>>);
type R<T> = Result<T, String>;
fn ok(v: Value) -> Value { json!({"ok": true, "data": v}) }
fn err(e: String) -> Value { json!({"ok": false, "error": e}) }
fn id_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().flat_map(|x| x.as_str().unwrap_or("").split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()).filter(|s| !s.is_empty()).collect(),
        Value::String(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}
fn truthy(v: &Value) -> bool { matches!(v, Value::Bool(true)) || v.as_str() == Some("true") || v.as_str() == Some("1") || v.as_i64() == Some(1) }

fn emit_state(core: &Core) {
    let snap = json!({"nodes": core.nodes().iter().map(|n| { let mut p = core.public_node(n); p["host"]=json!(vstr(n,"host")); p["port"]=json!(vnum(n,"port",0.0) as i64); p["rawUri"]=json!(vstr(n,"rawUri")); p["rawClash"]=n.get("rawClash").cloned().unwrap_or(Value::Null); p["params"]=n.get("params").cloned().unwrap_or(json!({})); p }).collect::<Vec<_>>(), "testUrl": core.effective_test_url()});
    // LAN reads the core snapshot lazily through a static copy updated only when sharing is enabled.
    if core.lan_running { crate::lan::update(snap["nodes"].as_array().cloned().unwrap_or_default(), &core.effective_test_url()); }
    core.emit_change();
}

fn set_setting_num(core: &mut Core, key: &str, value: f64, lo: f64, hi: f64, default: f64, min_default: bool) {
    let n = if value == 0.0 && !min_default { default } else if value == 0.0 { default } else { value };
    core.settings_mut()[key] = json!(clamp(n, lo, hi));
    core.save(); core.emit_change();
}

/// 启动时自动恢复上次已开启的转换服务与局域网分享（设置里已为开启状态时）。
pub fn autostart(state: &Arc<Mutex<Core>>) {
    let (conv_on, dir, port, token, sub_proxy, kport) = { let c = state.lock().unwrap(); (vbool(c.settings(), "convertLanEnabled", false), c.data_dir.clone(), vnum(c.settings(), "convertLanPort", 25500.0) as u16, vstr(c.settings(), "convertToken"), vstr(c.settings(), "subProxy"), vnum(c.settings(), "kernelPort", 7890.0) as u16) };
    if conv_on && !token.is_empty() {
        if crate::converter::start(&dir, port, &token, &sub_proxy, kport).is_ok() {
            let _ = crate::converter::start_extended(&dir);
            let c = state.lock().unwrap(); c.emit_change();
        }
    }
    let (lan_on, lan_port) = { let c = state.lock().unwrap(); (vbool(c.settings(), "lanEnabled", false), vnum(c.settings(), "lanPort", 18090.0) as u16) };
    if lan_on {
        let token = crate::lan::token();
        let (snap, base_url) = {
            let c = state.lock().unwrap();
            let snap: Vec<Value> = c.nodes().iter().map(|n| { let mut p = c.public_node(n); p["rawUri"]=json!(vstr(n,"rawUri")); p["rawClash"]=n.get("rawClash").cloned().unwrap_or(Value::Null); p["params"]=n.get("params").cloned().unwrap_or(json!({})); p["host"]=json!(vstr(n,"host")); p["port"]=json!(vnum(n,"port",0.0) as i64); p }).collect();
            let u = c.effective_test_url();
            (snap, u)
        };
        crate::lan::update(snap, &base_url);
        if crate::lan::start(lan_port).is_ok() {
            let mut c = state.lock().unwrap(); c.lan_token = token.clone(); c.lan_running = true; c.settings_mut()["lanToken"] = json!(token); c.save(); c.emit_change();
        }
    }
}

pub fn execute(app: &AppHandle, state: &Arc<Mutex<Core>>, cmd: &str, args: &Value) -> Value {
    match dispatch(app, state, cmd, args) { Ok(v) => ok(v), Err(e) => err(e) }
}

fn dispatch(app: &AppHandle, state: &Arc<Mutex<Core>>, cmd: &str, a: &Value) -> R<Value> {
    let c = cmd.trim();
    // Commands that need network / background work without holding the core lock for the whole operation.
    match c {
        "import_url" => {
            let url = vstr(a,"url").trim().to_string();
            if !(url.starts_with("http://") || url.starts_with("https://")) { return Err("订阅地址需以 http:// 或 https:// 开头".into()); }
            let normalized = normalize_url(&url).ok_or_else(|| "订阅地址格式不正确".to_string())?;
            let (existing_id, existing_name) = {
                let core = state.lock().unwrap();
                let found = core.subs().iter().find(|s| normalize_url(&vstr(s,"url")).as_deref() == Some(normalized.as_str())).map(|s| (vstr(s,"id"), vstr(s,"name")));
                match found { Some(x) => (Some(x.0), Some(x.1)), None => (None, None) }
            };
            if let Some(id) = existing_id {
                let r = refresh_one(state, &id)?;
                let mut core = state.lock().unwrap();
                let mut map = r.as_object().cloned().unwrap_or_default(); map.insert("reused".into(), json!(true));
                core.notify(&format!("这个订阅地址已存在，已刷新「{}」", existing_name.unwrap_or_default()), "info");
                return Ok(Value::Object(map));
            }
            let (sub_proxy, kernel_port) = { let core = state.lock().unwrap(); (vstr(core.settings(),"subProxy"), vnum(core.settings(),"kernelPort",7890.0) as u16) };
            let text = fetch_text(&url, 45000, &sub_proxy, kernel_port)?;
            assert_subscription_text(&text)?;
            let name = { let n = vstr(a,"name"); if n.trim().is_empty() { name_from_url(&url) } else { n } };
            let mut core = state.lock().unwrap();
            let r = core.import_text(&text, &name, &url)?;
            emit_state(&core);
            return Ok(r)
        }
        "refresh_sub" => {
            let id = { let x = vstr(a,"id"); if x.is_empty() { vstr(a,"subId") } else { x } };
            return refresh_one(state, &id)
        }
        "refresh_all_subs" => return refresh_all(state),
        "check_update" => {
            let (repo, sub_proxy, kport) = {
                let core = state.lock().unwrap();
                let repo = std::env::var("NODEPULSE_UPDATE_REPO").ok().filter(|x| !x.trim().is_empty())
                    .unwrap_or_else(|| { let v = vstr(core.settings(), "updateRepo"); if v.trim().is_empty() { DEFAULT_UPDATE_REPO.to_string() } else { v } });
                (repo, vstr(core.settings(), "subProxy"), vnum(core.settings(), "kernelPort", 7890.0) as u16)
            };
            return check_update(&repo, &sub_proxy, kport);
        }
        "get_modules" => { let core = state.lock().unwrap(); return Ok(modules::list_modules(&core.data_dir)); }
        "check_module_update" => {
            let (dir, sub_proxy, kport) = { let core = state.lock().unwrap(); (core.data_dir.clone(), vstr(core.settings(), "subProxy"), vnum(core.settings(), "kernelPort", 7890.0) as u16) };
            let id = vstr(a, "id");
            return modules::check_module(&dir, &id, &sub_proxy, kport);
        }
        "update_module" => {
            let (dir, id, sub_proxy, kport) = { let core = state.lock().unwrap(); (core.data_dir.clone(), vstr(a, "id"), vstr(core.settings(), "subProxy"), vnum(core.settings(), "kernelPort", 7890.0) as u16) };
            if id == "mihomo" { let mut core = state.lock().unwrap(); if let Some(mut s) = core.kernel.take() { s.stop(); } core.kernel_info = Value::Null; }
            if id == "converter" { crate::converter::stop(); }
            let r = modules::update_module(&dir, &id, &sub_proxy, kport)?;
            let mut core = state.lock().unwrap();
            core.notify(&vstr(&r, "message"), "success"); core.emit_change();
            return Ok(r);
        }
        "get_convert_lan" => { let core = state.lock().unwrap(); return Ok(crate::converter::lan_info(core.settings(), &core.data_dir)); }
        "set_convert_lan_enabled" => {
            let on = truthy(a.get("value").unwrap_or(&Value::Bool(false)));
            if on {
                let (dir, port, token, sub_proxy, kport) = {
                    let mut core = state.lock().unwrap();
                    let port = vnum(core.settings(), "convertLanPort", 25500.0) as u16;
                    let mut token = vstr(core.settings(), "convertToken");
                    if token.is_empty() { token = uuid::Uuid::new_v4().simple().to_string().chars().take(20).collect(); core.settings_mut()["convertToken"] = json!(token); core.save(); }
                    (core.data_dir.clone(), port, token, vstr(core.settings(), "subProxy"), vnum(core.settings(), "kernelPort", 7890.0) as u16)
                };
                if let Err(e) = crate::converter::start(&dir, port, &token, &sub_proxy, kport) {
                    let mut core = state.lock().unwrap(); core.settings_mut()["convertLanEnabled"] = json!(false); core.save(); core.notify(&format!("转换模块启动失败：{e}"), "error"); return Err(e);
                }
                let _ = crate::converter::start_extended(&dir);
                let mut core = state.lock().unwrap(); core.settings_mut()["convertLanEnabled"] = json!(true); core.save();
                let info = crate::converter::lan_info(core.settings(), &core.data_dir); core.notify("局域网转换订阅已开启", "success"); core.emit_change(); return Ok(info);
            } else {
                crate::converter::stop();
                let mut core = state.lock().unwrap(); core.settings_mut()["convertLanEnabled"] = json!(false); core.save();
                let info = crate::converter::lan_info(core.settings(), &core.data_dir); core.notify("局域网转换订阅已关闭", "info"); core.emit_change(); return Ok(info);
            }
        }
        "set_convert_lan_port" => {
            let port = clamp(vnum(a, "value", 25500.0), 1024.0, 65535.0) as u16;
            let (dir, token, was, old, sub_proxy, kport) = { let core = state.lock().unwrap(); (core.data_dir.clone(), vstr(core.settings(), "convertToken"), crate::converter::is_running(), vnum(core.settings(), "convertLanPort", 25500.0) as u16, vstr(core.settings(), "subProxy"), vnum(core.settings(), "kernelPort", 7890.0) as u16) };
            if was {
                if let Err(e) = crate::converter::start(&dir, port, &token, &sub_proxy, kport) { if old != port { let _ = crate::converter::start(&dir, old, &token, &sub_proxy, kport); } return Err(format!("转换模块端口不可用：{e}")); }
            }
            let mut core = state.lock().unwrap(); core.settings_mut()["convertLanPort"] = json!(port); core.save(); let info = crate::converter::lan_info(core.settings(), &core.data_dir); core.emit_change(); return Ok(info);
        }
        "probe_test_url" => {
            let url = { let raw = vstr(a,"url").trim().to_string(); if raw.is_empty() { let core = state.lock().unwrap(); core.effective_test_url() } else { normalize_test_url(&raw).ok_or_else(|| "测试地址需为合法的 http:// 或 https:// 地址".to_string())? } };
            let started = Instant::now();
            let agent = http_builder(Duration::from_secs(8)).build();
            let out = match agent.get(&url).call() {
                Ok(resp) => { let status = resp.status(); let _ = resp.into_reader(); json!({"ok": (200..400).contains(&status), "status": status, "latencyMs": started.elapsed().as_millis().max(1) as u64, "detail": format!("HTTP {}", status), "url": url}) }
                Err(e) => { let d = match e { ureq::Error::Status(code, _) => format!("HTTP {}", code), ureq::Error::Transport(t) => { let s = t.to_string(); if s.to_lowercase().contains("timed out") || s.to_lowercase().contains("timeout") { "请求超时".into() } else { format!("请求失败：{}", s) } } }; json!({"ok": false, "status": 0, "latencyMs": started.elapsed().as_millis().max(1) as u64, "detail": d, "url": url}) }
            };
            return Ok(out)
        }
        "probe_subscription" => {
            let url = vstr(a, "url").trim().to_string();
            if !(url.starts_with("http://") || url.starts_with("https://")) { return Err("订阅地址需以 http:// 或 https:// 开头".into()); }
            let (sub_proxy, kport, data_dir) = { let c = state.lock().unwrap(); (vstr(c.settings(), "subProxy"), vnum(c.settings(), "kernelPort", 7890.0) as u16, c.data_dir.clone()) };
            let started = Instant::now();
            return match crate::core::fetch_text_via(&url, 45000, &sub_proxy, kport) {
                Err(e) => Ok(json!({"ok": false, "stage": "download", "error": e, "via": "自动规则（直连优先→失败按规则走代理/镜像）", "elapsedMs": started.elapsed().as_millis() as i64})),
                Ok((text, via)) => {
                    let bytes = text.len();
                    let mut parsed = parser::parse(&text);
                    if parsed.nodes.is_empty() { if let Some(clash) = crate::converter::convert_config_text(&data_dir, &text) { let p2 = parser::parse(&clash); if !p2.nodes.is_empty() { parsed = parser::ParseResult { format: "universal".into(), nodes: p2.nodes, skipped: p2.skipped + parsed.skipped, warnings: parsed.warnings, error: None }; } } }
                    let err = parsed.error.clone();
                    let ok = err.is_none() && !parsed.nodes.is_empty();
                    let sample: Vec<String> = parsed.nodes.iter().take(3).map(|n| n.name.clone()).collect();
                    let dir = data_dir.join("downloads");
                    let _ = fs::create_dir_all(&dir);
                    let path = dir.join(format!("sub-{}.txt", now_ms()));
                    let saved = fs::write(&path, text.as_bytes()).ok().map(|_| path.to_string_lossy().to_string());
                    Ok(json!({"ok": ok, "stage": "parse", "bytes": bytes, "via": via, "elapsedMs": started.elapsed().as_millis() as i64, "format": parsed.format, "nodes": parsed.nodes.len(), "skipped": parsed.skipped, "warnings": parsed.warnings, "error": if ok { Value::Null } else { json!(err.unwrap_or_else(|| "没有解析到支持的节点".into())) }, "sample": sample, "savedPath": saved}))
                }
            }
        }
        "test_all" | "test_visible" | "test_selected" | "test_sub" | "test_node" => {
            let kind = match c { "test_all"=>"all","test_visible"=>"visible","test_selected"=>"selected","test_sub"=>"sub",_=>"node" };
            let value = { let x = vstr(a,"id"); if x.is_empty() { vstr(a,"subId") } else { x } };
            let started = start_tests(state, kind, if value.is_empty() { None } else { Some(value) });
            let _ = app;
            return started
        }
        "cancel" | "cancel_tests" => {
            let core = state.lock().unwrap();
            return if core.is_testing.load(Ordering::SeqCst) { core.test_cancel.store(true, Ordering::SeqCst); Ok(json!({"cancelled": true})) } else { Ok(json!({"cancelled": false})) }
        }
        "resolve_countries" => return start_country_resolve(state),
        "cancel_country" => {
            let core = state.lock().unwrap();
            return if core.country_running.load(Ordering::SeqCst) { core.country_cancel.store(true, Ordering::SeqCst); Ok(json!({"cancelled": true})) } else { Ok(json!({"cancelled": false})) };
        }
        "set_lan_enabled" => {
            let enabled = truthy(a.get("value").unwrap_or(&Value::Bool(false)));
            if enabled {
                let (port, token) = { let core = state.lock().unwrap(); (vnum(core.settings(),"lanPort",18090.0) as u16, lan::token()) };
                {
                    let core = state.lock().unwrap();
                    let snap: Vec<Value> = core.nodes().iter().map(|n| { let mut p = core.public_node(n); p["rawUri"]=json!(vstr(n,"rawUri")); p["rawClash"]=n.get("rawClash").cloned().unwrap_or(Value::Null); p["params"]=n.get("params").cloned().unwrap_or(json!({})); p["host"]=json!(vstr(n,"host")); p["port"]=json!(vnum(n,"port",0.0) as i64); p }).collect();
                    lan::update(snap, &core.effective_test_url());
                }
                lan::start(port)?;
                let mut core = state.lock().unwrap();
                core.settings_mut()["lanEnabled"] = json!(true); core.settings_mut()["lanToken"] = json!(token);
                core.lan_running = true; core.lan_token = token; core.save();
                let info = core.lan_info(); core.notify("局域网分享已开启", "success"); emit_state(&core);
                return Ok(info)
            } else {
                lan::stop();
                let mut core = state.lock().unwrap(); core.settings_mut()["lanEnabled"] = json!(false);
                core.lan_running = false; core.save(); let info = core.lan_info(); let _ = core.lan_info(); core.notify("局域网分享已关闭", "info"); let _ = info; return Ok(core.lan_info())
            }
        }
        "set_lan_port" => {
            let port = clamp(vnum(a,"value",18090.0), 1024.0, 65535.0) as u16;
            let was = { let core = state.lock().unwrap(); core.lan_running };
            if was { let _ = lan::stop(); if let Err(e) = lan::start(port) { let old = { let core = state.lock().unwrap(); vnum(core.settings(),"lanPort",18090.0) as u16 }; let _ = lan::start(old); return Err(format!("端口不可用：{e}")); } }
            let mut core = state.lock().unwrap(); core.settings_mut()["lanPort"] = json!(port); core.save(); emit_state(&core); let info = core.lan_info(); return Ok(info)
        }
        "get_lan" => { let core = state.lock().unwrap(); return Ok(core.lan_info()) }
        "push_to_kernel" => {
            let ids = id_list(a.get("ids").unwrap_or(&Value::Null));
            let (targets, port, sb_on, xr_on, data_dir) = {
                let mut core = state.lock().unwrap();
                if core.is_testing.load(Ordering::SeqCst) || core.speed_running.load(Ordering::SeqCst) { return Err("正在测试中，请先等待当前任务结束".into()); }
                let ts: Vec<Value> = if !ids.is_empty() { core.nodes().iter().filter(|n| ids.contains(&vstr(n,"id"))).cloned().collect() }
                    else if !core.selected.is_empty() { core.nodes().iter().filter(|n| core.selected.contains(&vstr(n,"id"))).cloned().collect() }
                    else { core.visible_nodes().into_iter().filter(|n| vstr(n,"status") == "alive").cloned().collect() };
                let ts = if ts.is_empty() { core.nodes().iter().take(200).cloned().collect() } else { ts };
                if let Some(mut s) = core.kernel.take() { s.stop(); }
                core.aux_kernels.clear();
                core.kernel_info = Value::Null;
                let dd = core.data_dir.clone();
                let sb = modules::active_exe(&dd, "sing-box").is_some(); let xr = modules::active_exe(&dd, "xray").is_some();
                let p = vnum(core.settings(), "kernelPort", 7890.0) as u16;
                (ts, p, sb, xr, dd)
            };
            let mut mih: Vec<Value> = Vec::new(); let mut sb: Vec<Value> = Vec::new(); let mut xr: Vec<Value> = Vec::new();
            for n in &targets { match router::preferred_kernel(n, sb_on, xr_on).0.as_str() { "mihomo" => mih.push(n.clone()), "sing-box" => sb.push(n.clone()), "xray" => xr.push(n.clone()), _ => {} } }
            if mih.is_empty() && sb.is_empty() && xr.is_empty() { return Err("所选节点没有可用内核支持".into()); }
            let mut kernels: Vec<Value> = Vec::new(); let mut aux: Vec<crate::kernel::AuxSession> = Vec::new(); let mut mih_session: Option<KernelSession> = None; let mut errors: Vec<String> = Vec::new();
            if !mih.is_empty() {
                match KernelSession::start(&mih, Some(port), true, 8000) { Ok(s) => { kernels.push(json!({"kernel":"mihomo","port":port,"nodes":mih.len(),"pid":s.child.id()})); mih_session = Some(s); }, Err(e) => errors.push(format!("mihomo：{e}")) }
            }
            if !sb.is_empty() {
                match crate::kernel::AuxSession::start_singbox(&sb, port + 1) { Ok(s) => { kernels.push(json!({"kernel":"sing-box","port":port+1,"nodes":sb.len(),"pid":s.child.id()})); aux.push(s); }, Err(e) => errors.push(format!("sing-box：{e}")) }
            }
            if !xr.is_empty() {
                match crate::kernel::AuxSession::start_xray(&xr, port + 2) { Ok(s) => { kernels.push(json!({"kernel":"xray","port":port+2,"nodes":xr.len(),"pid":s.child.id()})); aux.push(s); }, Err(e) => errors.push(format!("xray：{e}")) }
            }
            if kernels.is_empty() { return Err(format!("内核启动全部失败：{}", errors.join("；"))); }
            let info = json!({"running": true, "port": port, "pid": mih_session.as_ref().map(|s| s.child.id()), "nodes": targets.len(), "kernels": kernels, "errors": errors, "dataDir": data_dir.to_string_lossy()});
            let mut core = state.lock().unwrap(); core.kernel = mih_session; core.aux_kernels = aux; core.kernel_info = info.clone(); core.save();
            core.notify(&format!("已启动 {} 个内核会话：{}", vnum(&info,"kernels",0.0), errors.join("；")), if errors.is_empty() { "success" } else { "warning" }); core.emit_change();
            return Ok(info);
        }
        "stop_kernel" => { let mut core = state.lock().unwrap(); if let Some(mut s) = core.kernel.take() { s.stop(); } core.aux_kernels.clear(); core.kernel_info = Value::Null; core.emit_change(); return Ok(json!({"running": false})) }
        "get_kernel" => { let core = state.lock().unwrap(); return Ok(if core.kernel_info.is_null() { json!({"running": false, "port": vnum(core.settings(),"kernelPort",7890.0) as i64}) } else { core.kernel_info.clone() }) }
        "speed_test_node" | "speed_test_selected" => {
            let kind = if c == "speed_test_node" { "node" } else { "selected" };
            let id = vstr(a,"id");
            return start_speed(state, kind, if id.is_empty() { None } else { Some(id) })
        }
        "cancel_speed" => { let core = state.lock().unwrap(); let run = core.speed_running.load(Ordering::SeqCst); if run { core.speed_cancel.store(true, Ordering::SeqCst); } return Ok(json!({"cancelled": run})) }
        "status" => { let core = state.lock().unwrap(); let mut v = core.ui_state(); v["app"] = json!("NodePulse"); v["version"] = json!(APP_VERSION); return Ok(v) }
        "help" => return Ok(json!({"commands": ["status","get_state","open_tab","get_selection","list_nodes","import_url","import_text","refresh_sub","refresh_all_subs","test_all","test_visible","test_selected","test_node","cancel_tests","clear_results","preview_rename","rename_nodes","export","speed_test_selected","speed_test_node","cancel_speed","push_to_kernel","stop_kernel"]})),
        _ => {}
    }    // Local state mutations. Cloning filters/targets first avoids borrow conflicts.
    let mut core = state.lock().unwrap();
    let result: R<Value> = match c {
        "get_state" => Ok(core.ui_state()),
        "open_tab" => { let tab = vstr(a,"tab"); if ["home","nodes","subscriptions","settings"].contains(&tab.as_str()) { core.active_tab = tab; } core.emit_change(); Ok(core.ui_state()) }
        "home" => { core.active_tab = "home".into(); core.emit_change(); Ok(core.ui_state()) }
        "nodes" => { core.active_tab = "nodes".into(); core.emit_change(); Ok(core.ui_state()) }
        "subs" | "subscriptions" => { core.active_tab = "subscriptions".into(); core.emit_change(); Ok(core.ui_state()) }
        "settings" => { core.active_tab = "settings".into(); core.emit_change(); Ok(core.ui_state()) }
        "list_subs" => Ok(Value::Array(core.subs().iter().map(|s| core.subscription_view(s)).collect())),
        "list_nodes" => Ok(core.list_nodes(a)),
        "protocols" => Ok(json!(core.protocol_list())),
        "import_text" => { let name = { let n = vstr(a,"name"); if n.is_empty() { "粘贴的订阅".into() } else { n } }; let r = core.import_text(&vstr(a,"text"), &name, "")?; emit_state(&core); Ok(r) }
        "dismiss_banner" => { if !core.banner.is_null() { let bid = core.banner.get("id").and_then(|x| x.as_u64()); if a.get("id").is_none() || a.get("id").and_then(|x| x.as_u64()) == bid { core.banner = Value::Null; } } Ok(json!({"ok": true})) }
        "set_concurrency" => { set_setting_num(&mut core, "concurrency", vnum(a,"value",64.0), 1.0, 256.0, 64.0, false); Ok(core.settings().clone()) }
        "set_timeout" => { let mut v = vnum(a,"value",2500.0); if v == 0.0 { v = 2500.0; } v = clamp(v, 800.0, 15000.0); if vstr(core.settings(),"testMode") == "http" { v = v.max(6000.0); } core.settings_mut()["timeoutMs"] = json!(v); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_mode" | "tcp" | "tls" | "quic" | "udp" | "http" => {
            let m = if c == "set_mode" { vstr(a,"value").to_lowercase() } else { c.to_string() };
            if !["tcp","tls","quic","udp","http"].contains(&m.as_str()) { return Err("未知测试模式".into()); }
            core.settings_mut()["testMode"] = json!(m);
            if m == "http" { let t = vnum(core.settings(),"timeoutMs",2500.0).max(6000.0); core.settings_mut()["timeoutMs"] = json!(t); }
            let label = match m.as_str() { "tcp"=>"TCP 连接","tls"=>"TCP + TLS 握手","quic"=>"QUIC 版本协商","udp"=>"UDP 探测",_=>"经节点 HTTP 延迟" };
            core.save(); core.notify(&format!("测试模式：{label}"), "info"); Ok(core.settings().clone())
        }
        "set_test_url" => { let v = vstr(a,"value"); let v = if v.is_empty() { vstr(a,"url") } else { v }; let v = v.trim().trim_matches('"').to_string(); if v.is_empty() { core.settings_mut()["testUrl"] = Value::Null; core.save(); core.notify("已使用内置测试地址", "success"); } else { let n = normalize_test_url(&v).ok_or_else(|| "测试地址需为合法的 http:// 或 https:// 地址".to_string())?; core.settings_mut()["testUrl"] = if n == DEFAULT_TEST_URL { Value::Null } else { json!(n) }; core.save(); core.notify("测试地址已保存", "success"); } Ok(core.settings().clone()) }
        "reset_test_url" => { core.settings_mut()["testUrl"] = Value::Null; core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "get_test_url" => { let tu = core.settings().get("testUrl").cloned().unwrap_or(Value::Null); let eff = core.effective_test_url(); let isdef = tu.is_null() || vstr(core.settings(),"testUrl").is_empty(); Ok(json!({"testUrl": tu, "effectiveTestUrl": eff, "isDefault": isdef})) }
        "set_rate" => { set_setting_num(&mut core, "ratePerSec", vnum(a,"value",100.0), 1.0, 1000.0, 100.0, false); Ok(core.settings().clone()) }
        "set_limit" => { set_setting_num(&mut core, "testLimit", vnum(a,"value",0.0), 0.0, 200000.0, 0.0, true); Ok(core.settings().clone()) }
        "set_countries" => { let on = a.get("value").map(|v| !(v == &Value::Bool(false) || v.as_str() == Some("false"))).unwrap_or(true); core.settings_mut()["resolveCountries"] = json!(on); core.country_progress = None; core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_theme" | "light" | "dark" => { let m = if c == "set_theme" { let v = vstr(a,"value"); if v == "light" || v == "dark" { v } else { "system".into() } } else { c.to_string() }; core.settings_mut()["themeMode"] = json!(m); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_only_enabled" => { let on = truthy(a.get("value").unwrap_or(&Value::Bool(false))); core.settings_mut()["onlyEnabledSubs"] = json!(on); core.selected.clear(); core.filters.page = 1; core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_dedupe_on_import" => { let on = truthy(a.get("value").unwrap_or(&Value::Bool(true))); core.settings_mut()["dedupeOnImport"] = json!(on); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_auto_remove_failed" => { let on = truthy(a.get("value").unwrap_or(&Value::Bool(false))); core.settings_mut()["autoRemoveFailed"] = json!(on); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_low_speed" => { let v = clamp(vnum(a,"value",0.5), 0.0, 1000.0); core.settings_mut()["lowSpeedMBps"] = json!(v); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_speed_timeout" => { let v = clamp(vnum(a,"value",15000.0), 3000.0, 60000.0); core.settings_mut()["speedTestTimeoutMs"] = json!(v); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_speed_concurrency" => { let v = clamp(vnum(a,"value",5.0), 1.0, 20.0) as i64; core.settings_mut()["speedConcurrency"] = json!(v); core.save(); core.emit_change(); Ok(core.settings().clone()) }
        "set_speed_url" => { let v = vstr(a,"value").trim().to_string(); let next = if v.is_empty() { DEFAULT_SPEED_URL.to_string() } else { normalize_test_url(&v).ok_or_else(|| "下载测速地址需为合法的 http:// 或 https:// 地址".to_string())? }; core.settings_mut()["speedTestUrl"] = json!(next); core.save(); core.notify("下载测速地址已保存", "success"); Ok(json!({"speedTestUrl": next, "speedTestTimeoutMs": vnum(core.settings(),"speedTestTimeoutMs",15000.0) as i64})) }
        "get_speed_url" => Ok(json!({"speedTestUrl": vstr(core.settings(),"speedTestUrl"), "speedTestTimeoutMs": vnum(core.settings(),"speedTestTimeoutMs",15000.0) as i64})),
        "set_sub_proxy" => { let v = vstr(a,"value").trim().to_string(); let low = v.to_lowercase(); if !v.is_empty() && low != "auto" && low != "direct" && low != "off" && low != "直连" && crate::core::normalize_proxy(&v).is_none() { return Err("代理地址格式不正确，请填写如 http://127.0.0.1:7890，或留空使用自动模式".into()); } core.settings_mut()["subProxy"] = json!(v); core.save(); core.notify("订阅拉取代理已保存", "success"); core.emit_change(); Ok(core.settings().clone()) }
        "set_sort" => { let v = vstr(a,"value"); core.filters.sort = if ["default","latency","name","alias","status","result","type","host","port","cipher","transport","subscription","speed"].contains(&v.as_str()) { v } else { "default".into() }; core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_sort_order" => { core.filters.order = if vstr(a,"value") == "desc" { "desc".into() } else { "asc".into() }; core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_alias" => { core.filters.alias = vstr(a,"value"); core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_host" => { core.filters.host = vstr(a,"value"); core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_port" => { core.filters.port = vstr(a,"value"); core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_cipher" => { let v = vstr(a,"value").to_lowercase(); core.filters.cipher = if v.is_empty() { "all".into() } else { v }; core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_transport" => { let v = vstr(a,"value").to_lowercase(); core.filters.transport = if v.is_empty() { "all".into() } else { v }; core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_filter" => { let v = vstr(a,"value").to_lowercase(); if !["all","alive","slow","failed","untested","favorite"].contains(&v.as_str()) { return Err("未知筛选状态".into()); } core.filters.status = v; core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_protocol" => { let v = vstr(a,"value"); core.filters.protocol = if v.is_empty() { "all".into() } else { v.to_lowercase() }; core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_group" => { core.emit_change(); Ok(core.filters.to_value()) }
        "set_search" => { core.filters.query = vstr(a,"value"); core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "set_sub_filter" => { let id = vstr(a,"value"); if !id.is_empty() && !core.subs().iter().any(|s| vstr(s,"id") == id) { return Err("订阅不存在".into()); } core.filters.sub_id = if id.is_empty() { None } else { Some(id) }; core.selected.clear(); core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "clear_filters" => { core.filters = Filters::default(); core.selected.clear(); core.emit_change(); Ok(core.filters.to_value()) }
        "set_page" => { core.filters.page = (vnum(a,"value",1.0) as i64).max(1); core.emit_change(); Ok(core.filters.to_value()) }
        "set_page_size" => { let n = vnum(a,"value",0.0) as i64; core.filters.page_size = if n == 0 { 0 } else { clamp(n as f64, 12.0, 500.0) as i64 }; core.filters.page = 1; core.emit_change(); Ok(core.filters.to_value()) }
        "open_sub" => { let id = vstr(a,"id"); if !core.subs().iter().any(|s| vstr(s,"id") == id) { return Err("订阅不存在".into()); } if core.filters.sub_id.as_deref() == Some(id.as_str()) { core.filters.sub_id = None; } else { core.filters.sub_id = Some(id); } core.filters.page = 1; core.selected.clear(); core.active_tab = "nodes".into(); let sid = core.filters.sub_id.clone(); core.emit_change(); Ok(json!({"subId": sid})) }
        "set_enabled" => { let id = vstr(a,"id"); let on = truthy(a.get("value").unwrap_or(&Value::Bool(false))); let s = core.subs_mut().iter_mut().find(|s| vstr(s,"id") == id).ok_or_else(|| "订阅不存在".to_string())?; s["enabled"] = json!(on); core.save(); core.emit_change(); let s = core.subs().iter().find(|s| vstr(s,"id") == id).unwrap().clone(); Ok(core.subscription_view(&s)) }
        "rename_sub" => { let id = vstr(a,"id"); let mut n = vstr(a,"name"); if n.is_empty() { n = vstr(a,"value"); } let n = n.trim().to_string(); if n.is_empty() { return Err("订阅名称不能为空".into()); } let s = core.subs_mut().iter_mut().find(|s| vstr(s,"id") == id).ok_or_else(|| "订阅不存在".to_string())?; s["name"] = json!(n); core.save(); let s = core.subs().iter().find(|s| vstr(s,"id") == id).unwrap().clone(); Ok(core.subscription_view(&s)) }
        "edit_sub" => { let id = vstr(a,"id"); let n = vstr(a,"name").trim().to_string(); if n.is_empty() { return Err("订阅名称不能为空".into()); } let old_url = core.subs().iter().find(|s| vstr(s,"id") == id).map(|s| vstr(s,"url")).ok_or_else(|| "订阅不存在".to_string())?; let u = if a.get("url").is_some() { vstr(a,"url").trim().to_string() } else { old_url }; if !u.is_empty() && !(u.starts_with("http://") || u.starts_with("https://")) { return Err("订阅地址需以 http:// 或 https:// 开头".into()); } let s = core.subs_mut().iter_mut().find(|s| vstr(s,"id") == id).unwrap(); s["name"] = json!(n); s["url"] = json!(u); core.save(); let s = core.subs().iter().find(|s| vstr(s,"id") == id).unwrap().clone(); Ok(core.subscription_view(&s)) }
        "delete_sub" => { let id = vstr(a,"id"); let sub_name = core.subs().iter().find(|s| vstr(s,"id") == id).map(|s| vstr(s,"name")).ok_or_else(|| "订阅不存在".to_string())?; let before = core.nodes().len(); let removed_ids: HashSet<String> = core.nodes().iter().filter(|n| vstr(n,"subscriptionId") == id).map(|n| vstr(n,"id")).collect(); core.subs_mut().retain(|s| vstr(s,"id") != id); core.nodes_mut().retain(|n| vstr(n,"subscriptionId") != id); let removed = before - core.nodes().len(); for rid in &removed_ids { core.selected.remove(rid); } if core.filters.sub_id.as_deref() == Some(id.as_str()) { core.filters.sub_id = None; } core.save(); core.notify(&format!("已删除订阅「{}」及 {} 个节点", sub_name, removed), "info"); Ok(json!({"removedNodes": removed})) }
        "dedupe_sub" => { let id = vstr(a,"id"); let mut seen = HashSet::new(); let mut remove = HashSet::new(); for n in core.nodes().iter().filter(|n| vstr(n,"subscriptionId") == id) { if !seen.insert(Core::signature(n)) { remove.insert(vstr(n,"id")); } } let cnt = remove.len(); core.nodes_mut().retain(|n| !remove.contains(&vstr(n,"id"))); core.selected.retain(|x| !remove.contains(x)); core.save(); core.notify(&format!("已移除 {} 个重复节点", cnt), "success"); Ok(json!({"removed": cnt})) }
        "dedupe_all" => { let mut seen = HashSet::new(); let mut remove = HashSet::new(); for n in core.nodes() { if !seen.insert(Core::signature(n)) { remove.insert(vstr(n,"id")); } } let cnt = remove.len(); core.nodes_mut().retain(|n| !remove.contains(&vstr(n,"id"))); core.selected.retain(|x| !remove.contains(x)); core.save(); core.notify(&format!("已移除 {} 个重复节点", cnt), if cnt>0{"success"}else{"info"}); Ok(json!({"removed": cnt})) }
        "remove_low_speed" => { let threshold = { let mut th = vnum(a,"threshold", -1.0); if th < 0.0 { th = vnum(core.settings(),"lowSpeedMBps",0.5); } th }; let remove: HashSet<String> = core.nodes().iter().filter(|n| (!vstr(n,"speedError").is_empty() && !is_infra_speed_error(&vstr(n,"speedError"))) || n.get("speedMBps").and_then(|x| x.as_f64()).map(|s| s < threshold).unwrap_or(false)).map(|n| vstr(n,"id")).collect(); let cnt = remove.len(); core.nodes_mut().retain(|n| !remove.contains(&vstr(n,"id"))); core.selected.retain(|x| !remove.contains(x)); core.save(); core.notify(&format!("已移除 {} 个低速/测速失败节点", cnt), if cnt>0{"success"}else{"info"}); Ok(json!({"removed": cnt})) }
        "save_config" => { core.save(); Ok(json!(true)) }
        "set_update_repo" => { let v = vstr(a,"value").trim().trim_matches('"').to_string(); if v.is_empty() { return Err("仓库地址不能为空".into()); } core.settings_mut()["updateRepo"] = json!(v); core.save(); core.emit_change(); Ok(json!({"updateRepo": v})) }
        "set_kernel_port" => { let p = clamp(vnum(a,"value",7890.0), 1024.0, 65535.0) as i64; core.settings_mut()["kernelPort"] = json!(p); core.save(); core.emit_change(); Ok(json!({"kernelPort": p})) }
        "delete_failed" => { let visible_only = a.get("visibleOnly").map(|v| !(v == &Value::Bool(false) || v.as_str() == Some("false"))).unwrap_or(true); let sub_id = vstr(a,"subId"); let vis: HashSet<String> = if visible_only { core.visible_nodes().iter().map(|n| vstr(n,"id")).collect() } else { HashSet::new() }; let remove: HashSet<String> = core.nodes().iter().filter(|n| (vstr(n,"status") == "failed" || !vstr(n,"speedError").is_empty()) && (!visible_only || vis.contains(&vstr(n,"id"))) && (sub_id.is_empty() || vstr(n,"subscriptionId") == sub_id)).map(|n| vstr(n,"id")).collect(); let cnt = remove.len(); core.nodes_mut().retain(|n| !remove.contains(&vstr(n,"id"))); core.selected.retain(|x| !remove.contains(x)); core.save(); core.notify(&format!("已删除 {} 个失败节点", cnt), "info"); Ok(json!({"removed": cnt})) }
        "delete_nodes" => { let ids: HashSet<String> = { let raw = a.get("ids").cloned().unwrap_or_else(|| a.get("id").cloned().unwrap_or(Value::Null)); id_list(&raw).into_iter().collect() }; let cnt = core.nodes().iter().filter(|n| ids.contains(&vstr(n,"id"))).count(); core.nodes_mut().retain(|n| !ids.contains(&vstr(n,"id"))); core.selected.retain(|x| !ids.contains(x)); core.save(); core.notify(&format!("已删除 {} 个节点", cnt), "info"); Ok(json!({"removed": cnt})) }
        "delete_selected" => { let ids: HashSet<String> = core.selected.iter().cloned().collect(); let cnt = core.nodes().iter().filter(|n| ids.contains(&vstr(n,"id"))).count(); core.nodes_mut().retain(|n| !ids.contains(&vstr(n,"id"))); core.selected.clear(); core.save(); core.notify(&format!("已删除 {} 个节点", cnt), "info"); Ok(json!({"removed": cnt})) }
        "get_selection" => Ok(json!({"ids": core.selected.iter().cloned().collect::<Vec<_>>(), "count": core.selected.len()})),
        "select" => { let ids = id_list(a.get("ids").unwrap_or_else(|| a.get("id").unwrap_or(&Value::Null))); let mode = { let m = vstr(a,"mode"); if m.is_empty() { "set".into() } else { m } }; if mode == "set" || mode == "clear" { core.selected.clear(); } if mode == "remove" { for id in &ids { core.selected.remove(id); } } else { for id in &ids { if core.node_index(id).is_some() { core.selected.insert(id.clone()); } } } let sel: Vec<String> = core.selected.iter().cloned().collect(); core.emit_change(); Ok(json!({"selected": sel})) }
        "clear_selection" => { core.selected.clear(); core.emit_change(); Ok(json!({"selected": []})) }
        "toggle_selection" => { let id = vstr(a,"id"); if core.selected.contains(&id) { core.selected.remove(&id); } else if core.node_index(&id).is_some() { core.selected.insert(id); } let sel: Vec<String> = core.selected.iter().cloned().collect(); core.emit_change(); Ok(json!({"selected": sel})) }
        "select_all_visible" | "select_visible" => { let ids: Vec<String> = core.visible_nodes().iter().map(|n| vstr(n,"id")).collect(); for id in ids { core.selected.insert(id); } let sel: Vec<String> = core.selected.iter().cloned().collect(); core.emit_change(); Ok(json!({"selected": sel})) }
        "invert_selection_visible" => { let ids: Vec<String> = core.visible_nodes().iter().map(|n| vstr(n,"id")).collect(); for id in ids { if core.selected.contains(&id) { core.selected.remove(&id); } else { core.selected.insert(id); } } let sel: Vec<String> = core.selected.iter().cloned().collect(); core.emit_change(); Ok(json!({"selected": sel})) }
        "favorite" => { let id = vstr(a,"id"); let idx = core.node_index(&id).ok_or_else(|| "节点不存在".to_string())?; let cur = core.nodes()[idx].get("favorite").and_then(|x| x.as_bool()).unwrap_or(false); core.nodes_mut()[idx]["favorite"] = json!(!cur); core.save(); core.emit_change(); Ok(json!({"favorite": !cur})) }
        "node_raw" => { let id = vstr(a,"id"); let idx = core.node_index(&id).ok_or_else(|| "节点不存在".to_string())?; let n = core.nodes()[idx].clone(); let mut out = core.public_node(&n); out["rawUri"] = n.get("rawUri").cloned().unwrap_or(Value::Null); out["rawClash"] = n.get("rawClash").cloned().unwrap_or(Value::Null); out["rawOutbound"] = n.get("rawOutbound").cloned().unwrap_or(Value::Null); out["params"] = n.get("params").cloned().unwrap_or(json!({})); out["generatedUri"] = json!(exporter::to_uri(&n)); out["clashProxy"] = exporter::proxy_object(&n, &vstr(&n,"name")); Ok(out) }
        "rename_node" => { let id = vstr(a,"id"); let name = vstr(a,"name").trim().to_string(); if name.is_empty() { return Err("别名不能为空".into()); } if name.chars().count() > 200 { return Err("别名过长".into()); } let idx = core.node_index(&id).ok_or_else(|| "节点不存在".to_string())?; core.nodes_mut()[idx]["name"] = json!(name); core.save(); let n = core.nodes()[idx].clone(); core.emit_change(); Ok(core.public_node(&n)) }
        "preview_rename" => { let scope = { let s = vstr(a,"scope"); if s.is_empty() { "visible".into() } else { s } }; let options = a.get("options").filter(|x| x.is_object()).cloned().unwrap_or_else(|| a.clone()); let targets = core.rename_targets(&scope); Ok(Value::Array(core.rename_entries(targets, &options))) }
        "rename_nodes" => { let scope = { let s = vstr(a,"scope"); if s.is_empty() { "visible".into() } else { s } }; let options = a.get("options").filter(|x| x.is_object()).cloned().unwrap_or_else(|| a.clone()); let targets: Vec<Value> = core.rename_targets(&scope).into_iter().cloned().collect(); if targets.is_empty() { core.notify("没有可重命名的节点", "error"); return Ok(json!({"changed": 0})); } let entries = core.rename_entries(targets.iter().collect(), &options); let byid: HashMap<String,String> = entries.iter().map(|e| (vstr(e,"id"), vstr(e,"name"))).collect(); let mut changed = 0; for n in core.nodes_mut() { let id = vstr(n,"id"); if let Some(next) = byid.get(&id) { if vstr(n,"name") != *next { n["name"] = json!(next); changed += 1; } } } core.save(); core.notify(&format!("已重命名 {} 个节点", changed), "success"); core.emit_change(); Ok(json!({"changed": changed})) }
        "export" | "export_to_file" => { let fmt = { let f = vstr(a,"format"); if f.is_empty() { "txt".into() } else { f } }; let scope = { let s = vstr(a,"scope"); if s.is_empty() { "all".into() } else { s } }; let preset = if vstr(a,"preset") == "full" { "full" } else { "compact" }; let mut r = exporter::export_nodes(&core, &fmt, &scope, preset)?; let skipped_n = vnum(&r, "skippedUnsupported", 0.0) as i64; if skipped_n > 0 { core.notify(&format!("已跳过 {} 个该格式不支持的节点", skipped_n), "warning"); } let path = vstr(a,"path"); if !path.is_empty() { let p = Path::new(&path); if let Some(parent) = p.parent() { let _ = fs::create_dir_all(parent); } fs::write(p, vstr(&r,"content")).map_err(|e| format!("写入导出文件失败：{e}"))?; r["path"] = json!(path); core.notify(&format!("已导出 {} 个节点到 {}", vnum(&r,"count",0.0) as i64, path), "success"); } Ok(r) }
        "clear_results" => { let mode = vstr(core.settings(),"testMode"); core.test_cancel.store(true, Ordering::SeqCst); core.country_cancel.store(true, Ordering::SeqCst); core.country_progress = None; for n in core.nodes_mut() { n["status"] = json!("untested"); for k in ["latencyMs","error","lastTestedAt","resolvedIp","countryCode","speedMBps","speedError"] { n[k] = Value::Null; } } core.selected.clear(); core.test_progress = json!({"total":0,"done":0,"alive":0,"failed":0,"mode":mode}); core.save(); core.notify("已清空所有测试结果", "info"); core.emit_change(); Ok(json!({"cleared": true})) }
        "stats" => Ok(core.stats()),
        "get_node_text" => { let lines: Vec<String> = core.nodes().iter().map(exporter::to_uri).filter(|x| !x.is_empty()).collect(); Ok(json!(lines.join("\n"))) }
        "apply_node_text" => { let name = { let n = vstr(a,"name"); if n.is_empty() { "节点列表".into() } else { n } }; Ok(core.import_text(&vstr(a,"text"), &name, "")?) }
        _ => Err(format!("未知命令：{}", c)),
    };
    if c != "get_state" && c != "list_nodes" && c != "get_node_raw" { let _ = &mut core; }
    result
}

fn refresh_one(state: &Arc<Mutex<Core>>, id: &str) -> R<Value> {
    let (url, sub_name, sub_proxy, kernel_port, data_dir) = {
        let mut core = state.lock().unwrap();
        if core.is_testing.load(Ordering::SeqCst) { return Err("正在测试中，先停止当前批次".into()); }
        let sub = core.subs().iter().find(|s| vstr(s,"id") == id).cloned().ok_or_else(|| "订阅不存在".to_string())?;
        let url = vstr(&sub,"url");
        if url.is_empty() { return Err("这个订阅没有可刷新的地址".into()); }
        if core.refreshing.contains(id) { return Err("这个订阅正在刷新，请稍候".into()); }
        core.refreshing.insert(id.to_string());
        let (sub_proxy, kernel_port) = (vstr(core.settings(),"subProxy"), vnum(core.settings(),"kernelPort",7890.0) as u16);
        (url, vstr(&sub,"name"), sub_proxy, kernel_port, core.data_dir.clone())
    };
    let fetched = fetch_text(&url, 45000, &sub_proxy, kernel_port).and_then(|text| { assert_subscription_text(&text)?; let mut parsed = parser::parse(&text); if parsed.nodes.is_empty() { if let Some(clash) = crate::converter::convert_config_text(&data_dir, &text) { let p2 = parser::parse(&clash); if !p2.nodes.is_empty() { parsed = parser::ParseResult { format: "universal".into(), nodes: p2.nodes, skipped: p2.skipped + parsed.skipped, warnings: parsed.warnings, error: None }; } } } if parsed.nodes.is_empty() { Err(parsed.error.unwrap_or_else(|| "没有解析到支持的节点".into())) } else { Ok(parsed) } });
    let mut core = state.lock().unwrap();
    core.refreshing.remove(id);
    match fetched {
        Ok(parsed) => {
            let idx = core.subs().iter().position(|s| vstr(s,"id") == id).ok_or_else(|| "订阅不存在".to_string())?;
            let r = core.replace_sub_nodes(idx, &parsed);
            emit_state(&core);
            Ok(r)
        }
        Err(e) => {
            if let Some(s) = core.subs_mut().iter_mut().find(|s| vstr(s,"id") == id) { s["lastError"] = json!(e); s["updatedAt"] = json!(now_ms()); }
            core.save(); core.notify(&format!("刷新失败：{e}"), "error"); Err(e)
        }
    }
}
fn refresh_all(state: &Arc<Mutex<Core>>) -> R<Value> {
    let subs: Vec<(String,String)> = {
        let core = state.lock().unwrap();
        core.subs().iter().filter(|s| vbool(s,"enabled",true) && !vstr(s,"url").is_empty()).map(|s| (vstr(s,"id"), vstr(s,"name"))).collect()
    };
    if subs.is_empty() { state.lock().unwrap().notify("没有可刷新的启用订阅", "info"); return Ok(json!({"refreshed":0,"failed":0,"nodes":0,"errors":[]})); }
    let mut refreshed = 0; let mut failed = 0; let mut nodes = 0; let mut errors = Vec::new();
    for (id, name) in subs {
        match refresh_one(state, &id) { Ok(r) => { refreshed += 1; nodes += vnum(&r,"count",0.0) as i64; }, Err(e) => { failed += 1; errors.push(json!({"id": id, "name": name, "error": e})); } }
    }
    let mut core = state.lock().unwrap();
    core.notify(&format!("刷新完成：{} 个成功，{} 个失败", refreshed, failed), if failed > 0 { "warning" } else { "success" });
    Ok(json!({"refreshed": refreshed, "failed": failed, "nodes": nodes, "errors": errors}))
}

fn start_tests(state: &Arc<Mutex<Core>>, kind: &str, value: Option<String>) -> R<Value> {
    let (targets, mode, timeout_ms, concurrency, rate, limit, auto_remove, batch, previous) = {
        let mut core = state.lock().unwrap();
        if core.is_testing.load(Ordering::SeqCst) { return Ok(json!({"started": false, "reason": "busy"})); }
        let enabled: HashSet<String> = core.subs().iter().filter(|s| vbool(s,"enabled",true)).map(|s| vstr(s,"id")).collect();
        let only = vbool(core.settings(),"onlyEnabledSubs",false);
        let in_scope = |n: &&Value| !only || enabled.contains(&vstr(n,"subscriptionId"));
        let mut targets: Vec<Value> = match kind {
            "selected" => core.nodes().iter().filter(|n| core.selected.contains(&vstr(n,"id"))).cloned().collect(),
            "sub" => core.nodes().iter().filter(|n| Some(&vstr(n,"subscriptionId")) == value.as_ref() && in_scope(&n)).cloned().collect(),
            "node" => { let id = value.unwrap_or_default(); core.nodes().iter().filter(|n| vstr(n,"id") == id).cloned().collect() }
            "visible" => core.visible_nodes().into_iter().cloned().collect(),
            _ => core.nodes().iter().filter(in_scope).cloned().collect(),
        };
        let limit = vnum(core.settings(),"testLimit",0.0) as usize;
        if limit > 0 && targets.len() > limit { targets.truncate(limit); }
        let mode = vstr(core.settings(),"testMode"); let timeout_ms = vnum(core.settings(),"timeoutMs",2500.0) as u64;
        let concurrency = clamp(vnum(core.settings(),"concurrency",64.0), 1.0, 256.0) as usize;
        let rate = clamp(vnum(core.settings(),"ratePerSec",100.0), 1.0, 1000.0);
        let auto_remove = vbool(core.settings(),"autoRemoveFailed",true);
        let has_singbox = modules::active_exe(&core.data_dir, "sing-box").is_some();
        let has_xray = modules::active_exe(&core.data_dir, "xray").is_some();
        let mut blocked: HashMap<String, String> = HashMap::new();
        for n in &targets { let (_, ok, why) = router::route_for_test(n, has_singbox, has_xray); if !ok { blocked.insert(vstr(n, "id"), why); } }
        if !blocked.is_empty() {
            let skipped_n = blocked.len();
            for n in core.nodes_mut() { let id = vstr(n, "id"); if let Some(why) = blocked.get(&id) { n["status"] = json!("unsupported"); n["latencyMs"] = Value::Null; n["error"] = json!(why); n["lastTestedAt"] = json!(now_ms()); } }
            targets.retain(|n| !blocked.contains_key(&vstr(n, "id")));
            core.save(); core.emit_change();
            core.notify(&format!("{} 个节点没有可用内核支持，已标记为不支持并跳过", skipped_n), "warning");
            if targets.is_empty() { return Ok(json!({"started": false, "skipped": skipped_n, "reason": "unsupported"})); }
        }
        if targets.is_empty() { return Err(if kind == "selected" { "请先选择要测试的节点".into() } else { "没有可测试的节点".into() }); }
        core.is_testing.store(true, Ordering::SeqCst); core.test_cancel.store(false, Ordering::SeqCst);
        core.test_progress = json!({"total": targets.len(), "done": 0, "alive": 0, "failed": 0, "mode": mode});
        let ids: HashSet<String> = targets.iter().map(|n| vstr(n,"id")).collect();
        let previous: HashMap<String, Value> = core.nodes().iter().filter(|n| ids.contains(&vstr(n,"id"))).map(|n| (vstr(n,"id"), n.clone())).collect();
        let batch = kind != "node";
        for n in core.nodes_mut() { if ids.contains(&vstr(n,"id")) { n["status"] = json!("testing"); } }
        core.save(); core.emit_progress(); core.emit_change();
        (targets, mode, timeout_ms, concurrency, rate, limit, auto_remove, batch, previous)
    };
    let _ = limit;
    let state2 = state.clone();
    thread::spawn(move || {
        let old = previous;
        let queue = Arc::new(Mutex::new(VecDeque::from(targets)));
        let gate = Arc::new(Mutex::new(Instant::now()));
        let interval = Duration::from_secs_f64(1.0 / rate.max(1.0));
        let mut handles = Vec::new();
        for _ in 0..concurrency.min(queue.lock().unwrap().len().max(1)) {
            let q = queue.clone(); let st = state2.clone(); let gate = gate.clone(); let mode = mode.clone();
            handles.push(thread::spawn(move || {
                let (sb_exe, xr_exe) = { let c = st.lock().unwrap(); (modules::active_exe(&c.data_dir, "sing-box"), modules::active_exe(&c.data_dir, "xray")) };
                let k_test_url = { let c = st.lock().unwrap(); c.effective_test_url() };
                loop {
                    let n = { let mut qq = q.lock().unwrap(); qq.pop_front() };
                    let Some(n) = n else { break; };
                    { let stc = st.lock().unwrap(); if stc.test_cancel.load(Ordering::SeqCst) { break; } }
                    // Rate gate
                    { let mut next = gate.lock().unwrap(); let now = Instant::now(); if *next > now { thread::sleep(*next - now); } *next = Instant::now() + interval; }
                    let (kernel, _, _) = router::preferred_kernel(&n, sb_exe.is_some(), xr_exe.is_some());
                    let outcome = if kernel == "xray" {
                        match &xr_exe { Some(exe) => tester::run_xray_test(&n, exe, &k_test_url, timeout_ms), None => tester::run_node_test(&n, &mode, timeout_ms) }
                    } else if kernel == "sing-box" {
                        match &sb_exe { Some(exe) => tester::run_singbox_test(&n, exe, &k_test_url, timeout_ms), None => tester::run_node_test(&n, &mode, timeout_ms) }
                    } else { tester::run_node_test(&n, &mode, timeout_ms) };
                    let mut core = st.lock().unwrap();
                    if core.test_cancel.load(Ordering::SeqCst) { break; }
                    let id = vstr(&n,"id");
                    if let Some(idx) = core.node_index(&id) {
                        let node = &mut core.nodes_mut()[idx];
                        node["status"] = outcome.get("status").cloned().unwrap_or(json!("failed"));
                        node["latencyMs"] = outcome.get("latencyMs").cloned().unwrap_or(Value::Null);
                        node["error"] = outcome.get("error").cloned().unwrap_or(Value::Null);
                        node["resolvedIp"] = outcome.get("ip").cloned().unwrap_or(Value::Null);
                        node["lastTestedAt"] = json!(now_ms());
                    }
                    let alive = outcome.get("status").and_then(|x| x.as_str()) == Some("alive");
                    let mut p = core.test_progress.clone();
                    p["done"] = json!(vnum(&p,"done",0.0) as i64 + 1);
                    if alive { p["alive"] = json!(vnum(&p,"alive",0.0) as i64 + 1); } else { p["failed"] = json!(vnum(&p,"failed",0.0) as i64 + 1); }
                    core.test_progress = p; core.save(); core.emit_progress();
                }
            }));
        }
        for h in handles { let _ = h.join(); }
        let mut core = state2.lock().unwrap();
        let cancelled = core.test_cancel.load(Ordering::SeqCst);
        let mut removed_count = 0i64;
        if cancelled { for n in core.nodes_mut() { if vstr(n,"status") == "testing" { let id = vstr(n,"id"); if let Some(prev) = old.get(&id) { *n = prev.clone(); } else { n["status"] = json!("untested"); } } } }
        else if auto_remove && batch {
            // Remove only failed nodes from this batch; single-node tests and cancelled batches never delete.
            let failed: HashSet<String> = core.nodes().iter().filter(|n| vstr(n,"status") == "failed" && old.contains_key(&vstr(n,"id"))).map(|n| vstr(n,"id")).collect();
            removed_count = failed.len() as i64;
            if !failed.is_empty() {
                core.nodes_mut().retain(|n| !failed.contains(&vstr(n,"id")));
                core.selected.retain(|x| !failed.contains(x));
            }
        }
        core.is_testing.store(false, Ordering::SeqCst); core.test_cancel.store(false, Ordering::SeqCst);
        let p = core.test_progress.clone();
        let msg = if cancelled { "已停止测试，未完成节点保持原状态".to_string() } else if removed_count > 0 { format!("测试完成：{} 可用，{} 失败；已自动移除 {} 个失败节点", vnum(&p,"alive",0.0) as i64, vnum(&p,"failed",0.0) as i64, removed_count) } else { format!("测试完成：{} 可用，{} 失败", vnum(&p,"alive",0.0) as i64, vnum(&p,"failed",0.0) as i64) };
        core.save(); core.emit_progress(); core.notify(&msg, if cancelled {"info"} else if vnum(&p,"alive",0.0) > 0.0 {"success"} else {"warning"});
        let auto_country = !cancelled && vbool(core.settings(), "resolveCountries", true);
        drop(core);
        if auto_country { let _ = start_country_resolve(&state2); }
    });
    Ok(json!({"started": true, "total": vnum(&state.lock().unwrap().test_progress,"total",0.0) as i64, "mode": state.lock().unwrap().test_progress.get("mode").cloned().unwrap_or(json!("tcp"))}))
}

fn start_country_resolve(state: &Arc<Mutex<Core>>) -> R<Value> {
    let (targets, total) = {
        let mut core = state.lock().unwrap();
        if core.country_running.load(Ordering::SeqCst) {
            core.notify("正在解析国家/地区", "info");
            return Ok(json!({"started": false, "reason": "busy"}));
        }
        if !vbool(core.settings(), "resolveCountries", true) {
            core.notify("已关闭国家/地区解析", "info");
            return Ok(json!({"started": false, "reason": "disabled"}));
        }
        let mut list: Vec<(String, String)> = Vec::new();
        for n in core.nodes().iter() {
            if !country_code(&vstr(n, "countryCode")).is_empty() { continue; }
            let rip = vstr(n, "resolvedIp");
            let host = vstr(n, "host");
            let cand = if !rip.trim().is_empty() { crate::country::clean_ip(&rip) }
                else if crate::country::is_ip(&host) { crate::country::clean_ip(&host) }
                else { host.trim().to_string() };
            if cand.is_empty() { continue; }
            list.push((vstr(n, "id"), cand));
        }
        if list.is_empty() {
            core.notify("没有待解析的 IP", "info");
            return Ok(json!({"started": false, "resolved": 0, "total": 0}));
        }
        let total = list.len();
        core.country_running.store(true, Ordering::SeqCst);
        core.country_cancel.store(false, Ordering::SeqCst);
        core.country_progress = Some(json!({"total": total, "done": 0, "resolved": 0}));
        core.emit_change();
        core.emit_country();
        (list, total)
    };
    let queue = Arc::new(Mutex::new(VecDeque::from(targets)));
    let st = state.clone();
    thread::spawn(move || {
        let workers = 16usize.min(total).max(1);
        let mut handles = Vec::new();
        for _ in 0..workers {
            let q = queue.clone();
            let stc = st.clone();
            handles.push(thread::spawn(move || loop {
                let next = { q.lock().unwrap().pop_front() };
                let Some((id, cand)) = next else { break; };
                { let c = stc.lock().unwrap(); if c.country_cancel.load(Ordering::SeqCst) { break; } }
                let ip = if crate::country::is_ip(&cand) { cand.clone() } else { crate::tester::resolve(&cand, 2500).unwrap_or_default() };
                let code = if ip.is_empty() { None } else { crate::country::lookup(&ip) };
                let found = code.is_some();
                let mut core = stc.lock().unwrap();
                if core.country_cancel.load(Ordering::SeqCst) { break; }
                if let Some(code) = code {
                    if let Some(idx) = core.node_index(&id) { core.nodes_mut()[idx]["countryCode"] = json!(code); }
                }
                if let Some(pr) = core.country_progress.as_mut() {
                    pr["done"] = json!(vnum(pr, "done", 0.0) as i64 + 1);
                    if found { pr["resolved"] = json!(vnum(pr, "resolved", 0.0) as i64 + 1); }
                }
                core.emit_country();
            }));
        }
        for h in handles { let _ = h.join(); }
        let mut core = st.lock().unwrap();
        let aborted = core.country_cancel.load(Ordering::SeqCst);
        let resolved = core.country_progress.as_ref().map(|pr| vnum(pr, "resolved", 0.0) as i64).unwrap_or(0);
        core.country_running.store(false, Ordering::SeqCst);
        core.country_cancel.store(false, Ordering::SeqCst);
        core.country_progress = None;
        core.save();
        let msg = if aborted { "已取消国家/地区解析".to_string() } else { format!("国家/地区解析完成：{}/{}", resolved, total) };
        core.notify(&msg, if aborted { "info" } else { "success" });
        core.emit_country();
        core.emit_change();
    });
    Ok(json!({"started": true, "total": total}))
}

/// Infrastructure errors (kernel session could not start) must never be treated as "node is bad"
/// and must not trigger automatic node removal.
fn is_infra_speed_error(e: &str) -> bool {
    ["内核会话启动失败", "mihomo 启动失败", "mihomo 内核启动超时", "缺少 mihomo", "创建临时目录失败", "写入内核配置失败", "生成 mihomo 配置失败", "启动 mihomo 失败", "无法分配本地端口"].iter().any(|k| e.contains(k))
}

fn start_speed(state: &Arc<Mutex<Core>>, kind: &str, id: Option<String>) -> R<Value> {
    let (targets, url, timeout_ms, concurrency) = {
        let mut core = state.lock().unwrap();
        if core.is_testing.load(Ordering::SeqCst) || core.speed_running.load(Ordering::SeqCst) { core.notify("正在测试中，先等待当前任务结束", "info"); return Ok(json!({"started": false, "reason": "busy"})); }
        let mut targets: Vec<Value> = if kind == "selected" { core.nodes().iter().filter(|n| core.selected.contains(&vstr(n,"id"))).cloned().collect() }
            else { let id = id.unwrap_or_default(); core.nodes().iter().filter(|n| vstr(n,"id") == id).cloned().collect() };
        if targets.is_empty() { return Err(if kind == "selected" { "请先选择要测速的节点".into() } else { "节点不存在".into() }); }
        let mut blocked_speed: HashMap<String, String> = HashMap::new();
        for n in &targets { if let Err(why) = router::mihomo_reason(n) { blocked_speed.insert(vstr(n, "id"), format!("下载测速需要 mihomo 支持：{why}")); } }
        if !blocked_speed.is_empty() {
            let skipped_n = blocked_speed.len();
            for n in core.nodes_mut() { let id = vstr(n, "id"); if let Some(why) = blocked_speed.get(&id) { n["speedMBps"] = Value::Null; n["speedError"] = json!(why); } }
            targets.retain(|n| !blocked_speed.contains_key(&vstr(n, "id")));
            core.save(); core.emit_change();
            core.notify(&format!("{} 个节点不被 mihomo 支持，已跳过下载测速", skipped_n), "warning");
            if targets.is_empty() { return Ok(json!({"started": false, "skipped": skipped_n, "reason": "unsupported"})); }
        }
        if crate::kernel::mihomo_path().is_none() { return Err("缺少 mihomo 内核，下载测速不可用".into()); }
        core.speed_running.store(true, Ordering::SeqCst); core.speed_cancel.store(false, Ordering::SeqCst);
        core.speed_progress = Some(json!({"total": targets.len(), "done": 0, "ok": 0, "failed": 0}));
        let ids: HashSet<String> = targets.iter().map(|n| vstr(n,"id")).collect();
        for n in core.nodes_mut() { if ids.contains(&vstr(n,"id")) { n["speedMBps"] = Value::Null; n["speedError"] = Value::Null; } }
        core.emit_speed(); core.emit_change();
        let url = { let u = vstr(core.settings(),"speedTestUrl"); if u.is_empty() { DEFAULT_SPEED_URL.to_string() } else { u } };
        let timeout_ms = vnum(core.settings(),"speedTestTimeoutMs",15000.0) as u64;
        let concurrency = clamp(vnum(core.settings(),"speedConcurrency",5.0), 1.0, 20.0) as usize;
        (targets, url, timeout_ms, concurrency)
    };
    let total = targets.len();
    let auto_remove = { let core = state.lock().unwrap(); vbool(core.settings(),"autoRemoveFailed",true) };
    let batch = kind == "selected";
    let target_ids: HashSet<String> = targets.iter().map(|n| vstr(n,"id")).collect();
    let workers = concurrency.max(1).min(total);
    let st = state.clone();
    thread::spawn(move || {
        let cancel = { st.lock().unwrap().speed_cancel.clone() };
        // Round-robin partition: every worker gets its own mihomo instance, mixed-port and controller.
        let chunks: Vec<Vec<Value>> = (0..workers).map(|w| targets.iter().skip(w).step_by(workers).cloned().collect()).collect();
        let mut handles = Vec::new();
        let infra_prefix = "内核会话启动失败：";
        for chunk in chunks {
            if chunk.is_empty() { continue; }
            let stw = st.clone(); let urlw = url.clone(); let cancelw = cancel.clone();
            handles.push(thread::spawn(move || {
                let apply = |n: &Value, res: Result<(u64, f64), String>| {
                    let mut core = stw.lock().unwrap();
                    if cancelw.load(Ordering::SeqCst) { return; }
                    if let Some(idx) = core.node_index(&vstr(n, "id")) {
                        match res {
                            Ok((_bytes, mbps)) => {
                                let node = &mut core.nodes_mut()[idx];
                                node["speedMBps"] = json!((mbps * 100.0).round() / 100.0); node["speedError"] = Value::Null;
                                if vstr(node, "status") == "untested" { node["status"] = json!("alive"); node["latencyMs"] = Value::Null; }
                                if let Some(p) = core.speed_progress.as_mut() { p["done"] = json!(vnum(p, "done", 0.0) as i64 + 1); p["ok"] = json!(vnum(p, "ok", 0.0) as i64 + 1); }
                            }
                            Err(e) => {
                                let node = &mut core.nodes_mut()[idx]; node["speedMBps"] = Value::Null; node["speedError"] = json!(e);
                                if let Some(p) = core.speed_progress.as_mut() { p["done"] = json!(vnum(p, "done", 0.0) as i64 + 1); p["failed"] = json!(vnum(p, "failed", 0.0) as i64 + 1); }
                            }
                        }
                    }
                    let done = core.speed_progress.as_ref().map(|p| vnum(p, "done", 0.0) as i64).unwrap_or(0);
                    core.save();
                    if done % 3 == 0 || done as usize >= total { core.emit_change(); }
                    core.emit_speed();
                };
                let mut session = match KernelSession::start(&chunk, None, true, 8000) {
                    Ok(s) => s,
                    Err(e) => {
                        // One bad node config must not poison the whole chunk: retry node-by-node.
                        if chunk.len() > 1 {
                            for n in &chunk {
                                if cancelw.load(Ordering::SeqCst) { break; }
                                let res = match KernelSession::start(std::slice::from_ref(n), None, true, 8000) {
                                    Ok(mut s) => { let r = s.select("np-0").and_then(|_| tester::download_speed(s.port, &urlw, timeout_ms, &cancelw)); s.stop(); r }
                                    Err(se) => Err(format!("{}{}", infra_prefix, se)),
                                };
                                apply(n, res);
                            }
                        } else {
                            for n in &chunk { apply(n, Err(format!("{}{}", infra_prefix, e))); }
                        }
                        return;
                    }
                };
                for (i, n) in chunk.iter().enumerate() {
                    if cancelw.load(Ordering::SeqCst) { break; }
                    let res = session.select(&format!("np-{}", i)).and_then(|_| tester::download_speed(session.port, &urlw, timeout_ms, &cancelw));
                    apply(n, res);
                }
                session.stop();
            }));
        }
        for h in handles { let _ = h.join(); }
        let cancelled = cancel.load(Ordering::SeqCst);
        let mut core = st.lock().unwrap();
        let mut removed_count = 0i64;
        if !cancelled && auto_remove && batch {
            // 批量下载测速结束后：移除本批次中测速失败或峰值速度低于低速阈值的节点；单节点测速和取消的批次不删除。
            let threshold = vnum(core.settings(), "lowSpeedMBps", 0.5);
            let failed: HashSet<String> = core.nodes().iter().filter(|n| target_ids.contains(&vstr(n,"id")) && ((!vstr(n,"speedError").is_empty() && !is_infra_speed_error(&vstr(n,"speedError"))) || n.get("speedMBps").and_then(|x| x.as_f64()).map(|s| s < threshold).unwrap_or(false))).map(|n| vstr(n,"id")).collect();
            removed_count = failed.len() as i64;
            if removed_count > 0 { core.nodes_mut().retain(|n| !failed.contains(&vstr(n,"id"))); core.selected.retain(|x| !failed.contains(x)); }
        }
        let (ok_cnt, fail_cnt) = core.speed_progress.as_ref().map(|p| (vnum(p,"ok",0.0) as i64, vnum(p,"failed",0.0) as i64)).unwrap_or((0,0));
        core.speed_running.store(false, Ordering::SeqCst); core.speed_cancel.store(false, Ordering::SeqCst); core.speed_progress = None; core.save();
        let removed_msg = if removed_count > 0 { format!("，自动移除 {} 个低速/测速失败节点", removed_count) } else { String::new() };
        let msg = if cancelled { "已取消下载测速".to_string() } else { format!("下载测速完成：{} 成功{}（并发 {}）{}", ok_cnt, if fail_cnt > 0 { format!("，{} 失败", fail_cnt) } else { String::new() }, workers, removed_msg) };
        core.notify(&msg, if ok_cnt > 0 { "success" } else { "warning" }); core.emit_speed(); core.emit_change();
    });
    Ok(json!({"started": true, "count": total, "concurrency": workers}))
}

fn semver_tuple(v: &str) -> Vec<i64> {
    let s = v.trim().trim_start_matches(['v', 'V']);
    let core = s.split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap_or("");
    core.split('.').filter_map(|x| x.parse::<i64>().ok()).collect()
}
fn normalize_update_repo(raw: &str) -> R<String> {
    let s = raw.trim().trim_end_matches('/').trim_end_matches(".git");
    let cleaned = s.replace("https://", "").replace("http://", "");
    let cleaned = cleaned.strip_prefix("api.github.com/repos/").or_else(|| cleaned.strip_prefix("github.com/")).unwrap_or(&cleaned);
    let parts: Vec<&str> = cleaned.split('/').filter(|x| !x.is_empty()).collect();
    if parts.len() < 2 { return Err(format!("无法识别发布仓库：{}（需要 owner/repo）", raw)); }
    Ok(format!("{}/{}", parts[0], parts[1]))
}
fn check_update(raw_repo: &str, proxy_setting: &str, kernel_port: u16) -> R<Value> {
    use std::io::Read;
    let repo = normalize_update_repo(raw_repo)?;
    let api = format!("https://api.github.com/repos/{}/releases/latest", repo);
    // 版本检查属于拉取类：直连优先，失败按规则走系统代理/内核端口/镜像
    let (raw, _via) = crate::core::fetch_bytes_via(&api, 15000, proxy_setting, kernel_port, 2 * 1024 * 1024).map_err(|e| {
        let es = e.to_string();
        if es.contains("HTTP 404") { format!("发布仓库 github.com/{} 还没有发布 Release，或仓库不存在。请先建仓库并发布 Release（附带 NodePulse x64 setup.exe）", repo) }
        else if es.contains("HTTP 4") { format!("GitHub Releases 查询失败：{}（若为 403 可能是 API 限流，请稍后重试）", es) }
        else { format!("无法连接 GitHub：{}", es) }
    })?;
    let body = String::from_utf8_lossy(&raw).to_string();
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("Release 数据不是有效 JSON：{e}"))?;
    let tag = vstr(&v, "tag_name");
    if tag.trim().is_empty() { return Err("GitHub Release 缺少 tag_name".into()); }
    let latest = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let cur_t = semver_tuple(APP_VERSION); let lat_t = semver_tuple(&latest);
    if cur_t.is_empty() || lat_t.is_empty() { return Err(format!("无法识别 Release 版本号：{}", tag)); }
    let mut n = cur_t.len().max(lat_t.len());
    let mut a = cur_t.clone(); let mut b = lat_t.clone(); a.resize(n, 0); b.resize(n, 0); let _ = &mut n;
    let has_update = b > a;
    let mut download_url = String::new();
    let mut asset_name = String::new();
    if let Some(arr) = v.get("assets").and_then(|x| x.as_array()) {
        let mut best_score = -1i32;
        for asset in arr {
            let u = vstr(asset, "browser_download_url"); let lower = u.to_lowercase();
            if !lower.ends_with(".exe") && !lower.ends_with(".msi") && !lower.ends_with(".zip") { continue; }
            let score = (if lower.contains("setup") { 4 } else { 0 }) + (if lower.contains("x64") { 2 } else { 0 }) + (if lower.contains("nodepulse") { 2 } else { 0 }) + (if lower.ends_with(".exe") { 1 } else { 0 });
            if score > best_score { best_score = score; download_url = u; asset_name = vstr(asset, "name"); }
        }
    }
    let page_url = { let h = vstr(&v, "html_url"); if h.is_empty() { format!("https://github.com/{}/releases", repo) } else { h } };
    let notes = { let n = vstr(&v, "body"); if !n.is_empty() { n } else { vstr(&v, "name") } };
    let msg = if has_update { format!("发现新版本 v{}（当前 v{}）", latest, APP_VERSION) }
        else if latest == APP_VERSION { format!("已是最新版本 v{}", APP_VERSION) }
        else { format!("当前版本 v{} 高于最新 Release v{}", APP_VERSION, latest) };
    Ok(json!({"configured": true, "repo": repo, "current": APP_VERSION, "latest": latest, "hasUpdate": has_update,
        "notes": notes, "downloadUrl": download_url, "downloadName": asset_name, "pageUrl": page_url,
        "releaseUrl": page_url, "publishedAt": vstr(&v, "published_at"), "message": msg}))
}
