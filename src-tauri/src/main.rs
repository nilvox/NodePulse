#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod converter;
mod country;
mod dispatch;
mod exporter;
mod gateway;
mod kernel;
mod lan;
mod modules;
mod parser;
mod router;
mod tester;

use dispatch::{execute, AppState};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn np_command(app: tauri::AppHandle, state: State<'_, AppState>, cmd: String, args: Option<Value>) -> Result<Value, String> {
    let a = args.unwrap_or_else(|| json!({}));
    Ok(execute(&app, &state.0, &cmd, &a))
}
#[tauri::command]
fn np_save_file(name: String, content: String) -> Value {
    let name = if name.trim().is_empty() { "nodepulse-export.txt".to_string() } else { name.trim().to_string() };
    let mut dlg = rfd::FileDialog::new().set_file_name(&name);
    let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("txt").to_string();
    dlg = dlg.add_filter(ext.to_uppercase(), &[ext.as_str()]);
    match dlg.save_file() {
        Some(path) => match fs::write(&path, content) { Ok(_) => json!({"path": path.to_string_lossy(), "canceled": false}), Err(e) => json!({"error": e.to_string(), "canceled": false}) },
        None => json!({"canceled": true}),
    }
}
#[tauri::command]
fn np_open_file() -> Value {
    let picked = rfd::FileDialog::new().add_filter("订阅 / 节点文件", &["txt","yaml","yml","json","conf","list"]).add_filter("所有文件", &["*"]).pick_files();
    match picked {
        Some(files) if !files.is_empty() => {
            let list: Vec<Value> = files.iter().map(|p| json!({"path": p.to_string_lossy(), "name": p.file_name().and_then(|x| x.to_str()).unwrap_or("file")})).collect();
            json!({"canceled": false, "files": list})
        }
        _ => json!({"canceled": true}),
    }
}
#[tauri::command]
fn np_read_files(paths: Vec<String>) -> Value {
    let mut out = Vec::new();
    for p in paths {
        let name = Path::new(&p).file_name().and_then(|x| x.to_str()).unwrap_or("file").to_string();
        match fs::read_to_string(&p) { Ok(c) => out.push(json!({"name": name, "content": c})), Err(e) => out.push(json!({"name": name, "error": format!("读取失败：{e}")})) }
    }
    Value::Array(out)
}
#[tauri::command]
fn np_open_external(url: String) -> Value {
    if !(url.starts_with("http://") || url.starts_with("https://")) { return json!({"ok": false, "error": "unsupported url"}); }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", &url]).creation_flags(0x08000000).spawn();
    }
    json!({"ok": true})
}
#[tauri::command]
fn np_read_clipboard() -> String {
    clipboard_win::get_clipboard_string().unwrap_or_default()
}
#[tauri::command]
fn np_write_clipboard(text: String) -> Value {
    match clipboard_win::set_clipboard_string(&text) { Ok(_) => json!({"ok": true}), Err(e) => json!({"ok": false, "error": e.to_string()}) }
}

#[tauri::command]
fn np_http_get(url: String) -> Value {
    if !(url.starts_with("http://") || url.starts_with("https://")) { return json!({"ok": false, "error": "unsupported url"}); }
    let agent = core::http_builder(std::time::Duration::from_secs(75)).build();
    match agent.get(&url).call() {
        Ok(resp) => { let status = resp.status(); let text = resp.into_string().unwrap_or_default(); json!({"ok": status >= 200 && status < 300, "status": status, "body": text}) }
        Err(ureq::Error::Status(code, resp)) => { let text = resp.into_string().unwrap_or_default(); json!({"ok": false, "status": code, "body": text}) }
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    }
}
fn main() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![np_command, np_save_file, np_open_file, np_read_files, np_open_external, np_read_clipboard, np_write_clipboard, np_http_get])
        .setup(|app| {
            let handle = app.handle().clone();
            let core = core::Core::new(handle);
            let state = Arc::new(Mutex::new(core));
            if std::env::var("NODEPULSE_TEST_DATA").is_ok() {
                // Test/diagnostic commands are exposed through the same np_command dispatcher.
            }
            app.manage(AppState(state.clone()));
            { let st = state.clone(); std::thread::spawn(move || { crate::dispatch::autostart(&st); }); }
            let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(format!("NodePulse 节点测速 {}", core::APP_VERSION)).inner_size(1440.0, 900.0).min_inner_size(1020.0, 680.0).resizable(true);
            if let Ok(port) = std::env::var("NODEPULSE_CDP_PORT") {
                builder = builder.additional_browser_args(&format!("--remote-debugging-port={port}"));
            }
            let _ = builder.build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building NodePulse");
    app.run(|_, event| { if let tauri::RunEvent::Exit = event { converter::stop(); } });
}
