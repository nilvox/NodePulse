"use strict";
(function () {
  const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
  function esc(value) {
    return String(value ?? "").replace(/[&<>"']/g, (ch) => ESC[ch]);
  }
  function bytesLabel(n) {
    const value = Number(n) || 0;
    if (value < 1024) return value + " B";
    if (value < 1024 * 1024) return (value / 1024).toFixed(1) + " KB";
    return (value / 1024 / 1024).toFixed(2) + " MB";
  }
  function timeLabel(ts) {
    if (!ts) return "—";
    const d = new Date(ts);
    if (Number.isNaN(d.getTime())) return "—";
    const pad = (x) => String(x).padStart(2, "0");
    return `${d.getMonth() + 1}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  function toast(text, tone = "info", ms = 3600) {
    const root = document.getElementById("toast-root");
    if (!root) return;
    while (root.children.length >= 4) root.firstElementChild.remove();
    const node = document.createElement("div");
    node.className = `toast ${tone}`;
    node.setAttribute("role", tone === "error" ? "alert" : "status");
    node.innerHTML = `<span class="toast-dot"></span><span class="toast-text">${esc(text)}</span>`;
    root.appendChild(node);
    requestAnimationFrame(() => node.classList.add("show"));
    setTimeout(() => {
      node.classList.remove("show");
      setTimeout(() => node.remove(), 240);
    }, ms);
  }
  window.NPUI = { esc, bytesLabel, timeLabel, toast };
})();
