"use strict";
/* Tauri IPC compatibility bridge: exposes the same window.nodepulse API used by the UI. */
(function () {
  const tauri = window.__TAURI__;
  if (!tauri) return;
  const invoke = (cmd, args) => tauri.core.invoke("np_command", { cmd, args: args || {} });
  const listen = (name, cb) => {
    let unlisten = null; let dead = false;
    tauri.event.listen(name, (event) => cb(event.payload)).then((fn) => { if (dead) fn(); else unlisten = fn; });
    return () => { dead = true; if (unlisten) unlisten(); };
  };
  window.nodepulse = {
    invoke,
    onChanged: (cb) => listen("np:changed", cb),
    onProgress: (cb) => listen("np:progress", cb),
    onCountry: (cb) => listen("np:country", cb),
    onSpeed: (cb) => listen("np:speed", cb),
    saveFile: (name, content) => tauri.core.invoke("np_save_file", { name, content }),
    openFile: () => tauri.core.invoke("np_open_file"),
    readFiles: (paths) => tauri.core.invoke("np_read_files", { paths }),
    openExternal: (url) => tauri.core.invoke("np_open_external", { url }),
    readClipboard: () => tauri.core.invoke("np_read_clipboard"),
    writeClipboard: (text) => tauri.core.invoke("np_write_clipboard", { text }),
    httpGet: (url) => tauri.core.invoke("np_http_get", { url }),
    platform: "win32",
    versions: { electron: null, node: null, chrome: "WebView2" },
  };
})();
