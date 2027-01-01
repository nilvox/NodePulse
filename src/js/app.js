"use strict";
/* global window, document, location, requestAnimationFrame, ResizeObserver */
const NP = window.nodepulse;
const ic = window.npIcon;
const { esc, bytesLabel, timeLabel, toast } = window.NPUI;

const pageEl = document.getElementById("page");
const sidebarEl = document.getElementById("sidebar");
const overlayRoot = document.getElementById("overlay-root");

const MODE_LABEL = {
  tcp: "TCP 连接",
  tls: "TCP + TLS",
  quic: "QUIC 协商",
  udp: "UDP 探测",
  http: "经节点 HTTP",
};
const SORT_OPTIONS = [
  ["default", "默认顺序"],
  ["latency", "延迟最低"],
  ["speed", "下载最快"],
  ["name", "按名称"],
  ["type", "按协议"],
  ["host", "按服务器"],
  ["subscription", "按订阅"],
];
const STATUS_OPTIONS = [
  ["all", "全部状态"],
  ["alive", "可用"],
  ["slow", "偏慢"],
  ["failed", "失败"],
  ["untested", "未测试"],
  ["favorite", "收藏"],
];
const FORMAT_OPTIONS = [
  ["clash", "Clash", "推荐，含分流规则，可导入 Mihomo / Clash Verge"],
  ["base64", "Base64", "通用订阅格式，适合 v2rayN 等客户端"],
  ["txt", "URI 列表", "一行一个节点链接"],
  ["singbox", "sing-box TUN", "sing-box 配置，TUN 入站"],
  ["singbox-mixed", "sing-box Mixed", "sing-box 配置，混合代理端口"],
];
const EXPORT_SCOPES = [
  ["all", "全部节点"],
  ["alive", "仅可用"],
  ["selected", "仅已选"],
];
const RENAME_SCOPES = [
  ["visible", "当前筛选列表"],
  ["selected", "已选节点"],
  ["all", "全部节点"],
];

const ST = {
  S: null,
  nodes: [],
  nodesTotal: 0,
  loadingSeq: 0,
  homeData: null,
  homeSeq: 0,
  modal: null,
  menuEl: null,
  currentTab: "",
  lastBannerId: 0,
  searchTimer: null,
  refreshTimer: null,
  refreshing: false,
  refreshAgain: false,
  refreshForce: false,
  busyRefresh: new Set(),
  uiBusy: {},
  modules: null, moduleCheck: {},
  update: { status: "尚未检查更新", checked: false, hasUpdate: false, downloadUrl: "", pageUrl: "", notes: "" },
  virtual: { rowH: 78, cardH: 68, gap: 10, cols: 3, raf: 0 },
};

function $(selector, root = document) {
  return root.querySelector(selector);
}
function $$(selector, root = document) {
  return Array.from(root.querySelectorAll(selector));
}
function fmt(n) {
  return Number(n || 0).toLocaleString("zh-CN");
}
function isSlowNode(n) {
  return n.status === "alive" && (Number(n.latencyMs) || 0) >= 800;
}
function statusInfo(n) {
  if (n.status === "testing") return { label: "测试中", tone: "testing" };
  if (n.status === "unsupported") return { label: "不支持", tone: "warn" };
  if (n.status === "failed") return { label: "失败", tone: "bad" };
  if (n.status === "alive") {
    if (isSlowNode(n)) return { label: "偏慢", tone: "warn" };
    return { label: "可用", tone: "good" };
  }
  return { label: "未测", tone: "idle" };
}
function latencyText(n) {
  if (n.status === "alive") return n.latencyMs != null ? `${n.latencyMs} ms` : "可用";
  if (n.status === "unsupported") return "无内核";
  if (n.status === "failed") return "失败";
  if (n.status === "testing") return "…";
  return "未测";
}
function latencyTone(n) {
  if (n.status === "failed") return "bad";
  if (n.status === "alive") return isSlowNode(n) ? "warn" : "good";
  return "idle";
}
function speedText(n) {
  if (n.speedMBps != null) return `${Number(n.speedMBps).toFixed(2)} MB/s`;
  if (n.speedError) return "测速失败";
  return "";
}
function protocolText(n) {
  return n.protocolLabel || String(n.protocol || "").toUpperCase();
}
function flagText(n) {
  return n.countryFlag || "🌐";
}
function subName(id) {
  return (ST.S?.subscriptions || []).find((s) => s.id === id)?.name || "未知订阅";
}

async function call(cmd, args = {}, opts = {}) {
  const response = await NP.invoke(cmd, args);
  if (!response || !response.ok) {
    const message = response?.error || "操作失败";
    if (!opts.silent) toast(message, "error");
    throw new Error(message);
  }
  return response.data;
}

async function writeClipboard(text) {
  try {
    if (NP.writeClipboard) await NP.writeClipboard(String(text ?? ""));
    else await navigator.clipboard.writeText(String(text ?? ""));
    return true;
  } catch (_) {
    return false;
  }
}
async function copyText(text, message = "已复制到剪贴板") {
  const ok = await writeClipboard(text);
  if (ok) toast(message, "success");
  else toast("复制失败，请检查剪贴板权限", "error");
}

function consumeBanner() {
  const banner = ST.S?.banner;
  if (!banner || banner.id === ST.lastBannerId) return;
  ST.lastBannerId = banner.id;
  toast(banner.text, banner.tone || "info");
}

function resolvedTheme() {
  const mode = ST.S?.settings?.themeMode || "system";
  if (mode === "system") {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return mode;
}
function applyTheme() {
  const theme = resolvedTheme();
  document.documentElement.dataset.theme = theme;
  document.documentElement.style.colorScheme = theme;
}

/* ------------------------------------------------------------------ sidebar */
function renderSidebar() {
  if (!ST.S) return;
  const S = ST.S;
  const stats = S.stats || {};
  const tab = S.activeTab || "home";
  const testing = S.isTesting;
  const engineTitle = testing
    ? `${S.testProgress?.done || 0}/${S.testProgress?.total || 0} 测试中`
    : S.speedTesting
      ? "下载测速中"
      : "测试引擎就绪";
  sidebarEl.innerHTML = `
    <div class="brand">
      <div class="brand-mark">${ic("pulse")}</div>
      <div class="brand-copy"><b>NodePulse</b><span>节点测速 · 桌面版</span></div>
    </div>
    <div class="nav-heading">工作区</div>
    <nav class="nav">
      <button class="nav-btn ${tab === "home" ? "active" : ""}" data-action="nav" data-tab="home">
        ${ic("home")}<span class="nav-label">总览</span>
      </button>
      <button class="nav-btn ${tab === "nodes" ? "active" : ""}" data-action="nav" data-tab="nodes" title="已存储 ${fmt(stats.total)} 个节点，当前范围 ${fmt(stats.activeTotal)} 个">
        ${ic("list")}<span class="nav-label">节点</span><span class="nav-count">${fmt(stats.activeTotal)}</span>
      </button>
      <button class="nav-btn ${tab === "subscriptions" ? "active" : ""}" data-action="nav" data-tab="subscriptions">
        ${ic("layers")}<span class="nav-label">订阅管理</span><span class="nav-count">${fmt(stats.subs)}</span>
      </button>
      <button class="nav-btn ${tab === "settings" ? "active" : ""}" data-action="nav" data-tab="settings">
        ${ic("settings")}<span class="nav-label">设置</span>
      </button>
    </nav>
    <div class="nav-spacer"></div>
    <div class="engine-card ${testing || S.speedTesting ? "busy" : ""}">
      <div class="engine-title"><span class="engine-dot"></span>${esc(engineTitle)}</div>
      <div class="engine-meta">${esc(MODE_LABEL[S.settings.testMode] || S.settings.testMode)} · 并发 ${fmt(S.settings.concurrency)}</div>
    </div>
    <div class="side-foot">
      <span>v${esc(S.appVersion || "0.3.0")}</span>
      <button class="icon-btn side" data-action="theme-toggle" title="切换主题">${ic(resolvedTheme() === "dark" ? "sun" : "moon")}</button>
    </div>`;
}

/* ------------------------------------------------------------------ shared page bits */
function pageHead(eyebrow, title, subtitle, actions = "") {
  return `<header class="page-head">
    <div><div class="eyebrow">${esc(eyebrow)}</div><h1>${esc(title)}</h1>${subtitle ? `<p class="subtitle">${esc(subtitle)}</p>` : ""}</div>
    ${actions ? `<div class="page-actions">${actions}</div>` : ""}
  </header>`;
}
function optionsHtml(options, current) {
  return options
    .map(([value, label]) => `<option value="${esc(value)}" ${value === current ? "selected" : ""}>${esc(label)}</option>`)
    .join("");
}
function progressHtml() {
  const S = ST.S;
  if (!S) return "";
  let html = "";
  if (S.isTesting) {
    const p = S.testProgress || {};
    const pct = p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
    html += `<div class="progress-card">
      <div class="progress-top">
        <span class="progress-title">${ic("pulse")}${esc(MODE_LABEL[p.mode] || p.mode || "测试")} 测试中 · ${fmt(p.done)}/${fmt(p.total)}</span>
        <span class="progress-counts">可用 <b class="tone-good">${fmt(p.alive)}</b> · 失败 <b class="tone-bad">${fmt(p.failed)}</b></span>
        <button class="btn tiny danger-ghost" data-action="cancel-tests">${ic("stop")}停止</button>
      </div>
      <div class="progress-track"><i style="width:${pct}%"></i></div>
    </div>`;
  }
  if (S.countryProgress) {
    const p = S.countryProgress;
    const pct = p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
    html += `<div class="progress-card">
      <div class="progress-top">
        <span class="progress-title">${ic("globe")}正在识别国家/地区 · ${fmt(p.done)}/${fmt(p.total)}</span>
        <span class="progress-counts">已识别 <b>${fmt(p.resolved)}</b></span>
        <button class="btn tiny danger-ghost" data-action="cancel-country">${ic("stop")}停止</button>
      </div>
      <div class="progress-track soft"><i style="width:${pct}%"></i></div>
    </div>`;
  }
  if (S.speedTesting && S.speedProgress) {
    const p = S.speedProgress;
    const pct = p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
    html += `<div class="progress-card">
      <div class="progress-top">
        <span class="progress-title">${ic("download")}下载测速中 · ${fmt(p.done)}/${fmt(p.total)}</span>
        <span class="progress-counts">成功 <b class="tone-good">${fmt(p.ok)}</b> · 失败 <b class="tone-bad">${fmt(p.failed)}</b></span>
        <button class="btn tiny danger-ghost" data-action="cancel-speed">${ic("stop")}停止</button>
      </div>
      <div class="progress-track"><i style="width:${pct}%"></i></div>
    </div>`;
  }
  return html;
}
function updateProgressBars() {
  $$("[data-progress-slot]").forEach((slot) => {
    slot.innerHTML = progressHtml();
  });
}

/* ------------------------------------------------------------------ home */
function renderHome() {
  if (!ST.S) return;
  const S = ST.S;
  const st = S.stats;
  const pct = st.activeTotal ? Math.round((st.alive / st.activeTotal) * 100) : 0;
  const fastestNode = ST.homeData?.nodes?.[0] || null;
  const errorSubs = S.subscriptions.filter((s) => s.lastError).length;
  const heroTitle = st.alive
    ? `${fmt(st.alive)} 个节点可用，状态一眼看清。`
    : st.total
      ? "还没有可用节点，先跑一轮测速。"
      : "从添加订阅开始。";
  const heroCopy = st.total
    ? `共整理 ${fmt(st.total)} 个节点，当前范围 ${fmt(st.activeTotal)} 个，${fmt(st.enabledSubs)}/${fmt(st.subs)} 个订阅启用${errorSubs ? `，${errorSubs} 个订阅上次刷新失败` : ""}。`
    : "在订阅管理里添加订阅地址，或把节点文本、YAML、JSON 直接拖进窗口。";
  pageEl.innerHTML = `
    <div class="page-inner">
      ${pageHead(
        "工作台",
        "总览",
        "节点、延迟和订阅，集中在一个地方管理。",
        `<button class="btn" data-action="open-export">${ic("download")}导出订阅</button>
         <button class="btn primary" data-action="open-import" data-tab="url">${ic("plus")}添加订阅</button>`,
      )}
      <section class="home-hero">
        <div class="hero-copy">
          <div class="hero-kicker">实时概览</div>
          <h2>${esc(heroTitle)}</h2>
          <p>${esc(heroCopy)}</p>
          <div class="hero-actions">
            ${
              S.isTesting
                ? `<button class="btn light" data-action="cancel-tests">${ic("stop")}停止测试</button>`
                : `<button class="btn light" data-action="test-all">${ic("play")}测试全部节点</button>`
            }
            <button class="btn ghost-light" data-action="nav" data-tab="nodes">${ic("list")}节点管理</button>
          </div>
        </div>
        <div class="hero-art" aria-hidden="true">
          <div class="hero-ring r1"></div><div class="hero-ring r2"></div><div class="hero-ring r3"></div>
          <div class="hero-pulse">${ic("pulse")}</div>
        </div>
      </section>
      <div data-progress-slot>${progressHtml()}</div>
      <section class="stat-grid">
        <div class="stat-card green">
          <div class="stat-label">可用节点</div>
          <div class="stat-value">${fmt(st.alive)}</div>
          <div class="stat-sub">占当前范围 ${pct}%</div>
        </div>
        <div class="stat-card blue">
          <div class="stat-label">平均延迟</div>
          <div class="stat-value">${st.avgLatency != null ? `${fmt(st.avgLatency)} <small>ms</small>` : "—"}</div>
          <div class="stat-sub">仅统计可用节点</div>
        </div>
        <div class="stat-card violet">
          <div class="stat-label">最快节点</div>
          <div class="stat-value" id="home-fastest-value">${fastestNode ? `${fmt(fastestNode.latencyMs)} <small>ms</small>` : "—"}</div>
          <div class="stat-sub" id="home-fastest-sub">${fastestNode ? esc(fastestNode.name) : "完成测速后显示"}</div>
        </div>
        <div class="stat-card amber">
          <div class="stat-label">待测试</div>
          <div class="stat-value">${fmt(st.untested)}</div>
          <div class="stat-sub">${fmt(st.failed)} 个失败 · ${fmt(st.slow)} 个偏慢</div>
        </div>
      </section>
      <div class="home-grid">
        <section class="card fastest-card">
          <div class="section-head">
            <div class="section-title">${ic("zap")}最快节点</div>
            <button class="link-btn" data-action="nav" data-tab="nodes">查看全部 →</button>
          </div>
          <div id="home-fastest">${renderFastest()}</div>
        </section>
        <div class="home-side">
          <section class="card">
            <div class="section-head">
              <div class="section-title">${ic("layers")}订阅来源</div>
              <button class="link-btn" data-action="nav" data-tab="subscriptions">管理 →</button>
            </div>
            <div class="mini-subs">
              ${
                S.subscriptions.length
                  ? S.subscriptions
                      .slice(0, 5)
                      .map(
                        (s) => `<div class="mini-sub">
                          <span class="mini-dot ${s.enabled ? "ok" : "off"}"></span>
                          <div class="mini-sub-main"><b>${esc(s.name)}</b><small>${fmt(s.count)} 个节点 · ${fmt(s.alive)} 可用${s.lastError ? " · 刷新失败" : ""}</small></div>
                          <button class="link-btn" data-action="open-sub" data-id="${esc(s.id)}">查看</button>
                        </div>`,
                      )
                      .join("")
                  : `<div class="empty-inline">还没有订阅来源，点右上角「添加订阅」开始。</div>`
              }
            </div>
          </section>
          <section class="card">
            <div class="section-head"><div class="section-title">${ic("zap")}快捷操作</div></div>
            <div class="quick-grid">
              <button class="quick-btn" data-action="refresh-all">${ic("refresh")}<span><b>刷新订阅</b><small>拉取全部启用来源</small></span></button>
              <button class="quick-btn" data-action="open-lan">${ic("wifi")}<span><b>局域网分享</b><small>给手机或其他设备</small></span></button>
              <button class="quick-btn" data-action="open-convert-lan">${ic("layers")}<span><b>局域网转换</b><small>订阅链接转 Clash / sing-box</small></span></button>
              <button class="quick-btn" data-action="open-export">${ic("download")}<span><b>导出订阅</b><small>Clash / sing-box / Base64</small></span></button>
              <button class="quick-btn" data-action="open-rename" data-scope="visible">${ic("tag")}<span><b>批量重命名</b><small>按国家、序号、协议</small></span></button>
            </div>
          </section>
        </div>
      </div>
    </div>`;
}
function renderFastest() {
  if (!ST.homeData) {
    return `<div class="skeleton-list">${Array.from({ length: 5 }, () => '<div class="skeleton-row"></div>').join("")}</div>`;
  }
  if (!ST.homeData.nodes.length) {
    return `<div class="empty-inline">还没有可用节点，点「测试全部节点」或到节点页运行测速。</div>`;
  }
  return `<div class="fast-list">${ST.homeData.nodes
    .map(
      (n) => `<button class="fast-row" data-action="node-detail" data-id="${esc(n.id)}">
        <span class="fast-flag">${esc(flagText(n))}</span>
        <span class="fast-main"><b title="${esc(n.name)}">${esc(n.name)}</b><small>${esc(n.endpoint)} · ${esc(n.subscriptionName || subName(n.subscriptionId))}</small></span>
        <span class="fast-proto">${esc(protocolText(n))}</span>
        <span class="fast-lat ${latencyTone(n)}">${esc(latencyText(n))}</span>
      </button>`,
    )
    .join("")}</div>`;
}
async function loadHome() {
  const seq = ++ST.homeSeq;
  try {
    const view = await call("list_nodes", { status: "alive", sort: "latency", order: "asc", pageSize: 6, page: 1 }, { silent: true });
    if (seq !== ST.homeSeq) return;
    ST.homeData = { nodes: view.nodes || [] };
    if (ST.currentTab === "home" && !ST.modal) {
      const box = document.getElementById("home-fastest");
      if (box) box.innerHTML = renderFastest();
      const first = ST.homeData.nodes[0];
      const val = document.getElementById("home-fastest-value");
      const sub = document.getElementById("home-fastest-sub");
      if (val) val.innerHTML = first ? `${fmt(first.latencyMs)} <small>ms</small>` : "—";
      if (sub) sub.textContent = first ? first.name : "完成测速后显示";
    }
  } catch (_) {
    if (seq === ST.homeSeq) ST.homeData = { nodes: [] };
  }
}

/* ------------------------------------------------------------------ subscriptions */
function renderSubscriptions() {
  if (!ST.S) return;
  const S = ST.S;
  const subs = S.subscriptions;
  const errors = subs.filter((s) => s.lastError).length;
  const host = S.lan?.hosts?.[0];
  pageEl.innerHTML = `
    <div class="page-inner">
      ${pageHead(
        "订阅",
        "订阅管理",
        "订阅地址只在这里填写。刷新失败会保留已有节点，并显示原因。",
        `<button class="btn" data-action="refresh-all" ${S.isTesting ? "disabled" : ""}>${ic("refresh")}刷新全部</button>
         <button class="btn primary" data-action="open-import" data-tab="url">${ic("plus")}添加订阅</button>`,
      )}
      <div class="sub-summary">
        <span>${ic("layers")}${fmt(subs.length)} 个来源</span>
        <span>${ic("check")}${fmt(S.stats.enabledSubs)} 个启用</span>
        <span class="${errors ? "tone-bad" : ""}">${ic("alert")}${fmt(errors)} 个上次刷新失败</span>
        <span class="sub-summary-spacer"></span>
        <button class="link-btn" data-action="open-import" data-tab="text">粘贴节点文本导入</button>
      </div>
      ${
        subs.length
          ? `<div class="sub-grid">${subs.map(subCard).join("")}</div>`
          : `<section class="card empty-card">
              <div class="empty-icon">${ic("layers")}</div>
              <h3>还没有订阅来源</h3>
              <p>添加一个 Clash / V2Ray 订阅地址，或者粘贴节点文本、导入本地文件。</p>
              <div class="empty-actions">
                <button class="btn primary" data-action="open-import" data-tab="url">${ic("plus")}添加第一个订阅</button>
                <button class="btn" data-action="open-import" data-tab="text">${ic("clipboard")}粘贴节点文本</button>
              </div>
            </section>`
      }
      <section class="lan-banner card">
        <div class="lan-banner-main">
          <div class="section-title">${ic("wifi")}局域网分享</div>
          <p>${
            S.lan?.enabled
              ? host
                ? `已开启，同一 Wi-Fi 下可访问：<code>${esc(host.baseUrl)}/clash</code>`
                : "已开启，未获取到可用局域网地址。"
              : "开启后可在同一 Wi-Fi 下把可用节点直接导入手机、电脑或路由器。"
          }</p>
        </div>
        <button class="btn ${S.lan?.enabled ? "danger-ghost" : ""}" data-action="open-lan">${S.lan?.enabled ? "管理分享" : "开启分享"}</button>
      </section>
    </div>`;
}
function subCard(s) {
  const url = s.url || "";
  return `<article class="sub-card card ${s.enabled ? "" : "is-disabled"}">
    <div class="sub-top">
      <div class="sub-icon">${ic(url ? "link" : "clipboard")}</div>
      <div class="sub-title">
        <h3>${esc(s.name)}</h3>
        <p class="mono" title="${esc(url || "本地节点")}">${esc(url || "本地节点 · 粘贴或文件导入")}</p>
      </div>
      <button class="icon-btn" data-action="sub-menu" data-id="${esc(s.id)}" title="更多操作">${ic("more")}</button>
    </div>
    ${s.lastError ? `<div class="sub-error">${ic("alert")}<span>上次刷新失败：${esc(s.lastError)}。已保留上次节点。</span></div>` : ""}
    <div class="sub-stats">
      <span>节点 <b>${fmt(s.count)}</b></span>
      <span class="tone-good">可用 <b>${fmt(s.alive)}</b></span>
      <span class="${s.failed ? "tone-bad" : ""}">失败 <b>${fmt(s.failed)}</b></span>
      <span>重复 <b>${fmt(s.duplicateCount || 0)}</b></span>
    </div>
    <div class="sub-foot">
      <button class="switch-row" data-action="toggle-sub" data-id="${esc(s.id)}" role="switch" aria-checked="${s.enabled}" title="${s.enabled ? "点击停用" : "点击启用"}">
        <span class="switch ${s.enabled ? "on" : ""}"><i></i></span>
        <span>${s.enabled ? "已启用" : "已停用"}</span>
      </button>
      <div class="sub-actions">
        ${url ? `<button class="btn small" data-action="refresh-sub" data-id="${esc(s.id)}" ${ST.S.isTesting ? "disabled" : ""}>${ic("refresh")}刷新</button>` : ""}
        <button class="btn small" data-action="test-sub" data-id="${esc(s.id)}" ${ST.S.isTesting ? "disabled" : ""}>${ic("play")}测试</button>
        <button class="btn small" data-action="open-sub" data-id="${esc(s.id)}">${ic("eye")}查看</button>
      </div>
    </div>
  </article>`;
}

/* ------------------------------------------------------------------ settings */
function settingRow(title, desc, control) {
  return `<div class="setting-row"><div class="setting-copy"><b>${esc(title)}</b><small>${esc(desc)}</small></div><div class="setting-control">${control}</div></div>`;
}
function switchButton(on, action, key, label) {
  return `<button class="switch ${on ? "on" : ""}" data-action="${action}" data-key="${key}" role="switch" aria-checked="${on}" aria-label="${esc(label)}"><i></i></button>`;
}
function moduleRowHtml(m) {
  const c = ST.moduleCheck[m.id];
  const msg = c ? (c.message || c.error || "") : "";
  const canUpdate = m.id !== "shell";
  return `<div class="module-row" data-module-id="${esc(m.id)}">
    <div class="module-main"><b>${esc(m.name)}</b><small>${m.installed ? "v" + esc(m.version || "?") + (m.source === "updated" ? " · 已更新" : m.source === "bundled" ? " · 内置" : "") : "未安装"}${m.repo ? " · " + esc(m.repo) : ""}</small><em>${esc(m.description || "")}</em><span>${esc(m.protocols || "")}</span></div>
    <div class="module-actions">${canUpdate ? `<button class="btn tiny" data-action="check-module" data-id="${esc(m.id)}">检查更新</button><button class="btn tiny primary" data-action="update-module" data-id="${esc(m.id)}">${m.installed ? "更新模块" : "安装模块"}</button>` : ""}</div>
    ${msg ? `<div class="module-msg">${esc(msg)}</div>` : ""}
  </div>`;
}
function modulesHtml() { return ST.modules ? ST.modules.map(moduleRowHtml).join("") : "正在读取模块…"; }
async function loadModulesUI() {
  try { const r = await call("get_modules", {}, { silent: true }); ST.modules = r.modules || []; const box = document.getElementById("modules-list"); if (box) box.innerHTML = modulesHtml(); } catch (_) {}
}
function renderSettings() {
  if (!ST.S) return;
  const S = ST.S;
  const s = S.settings;
  const cli = "NodePulse.exe --cli ";
  pageEl.innerHTML = `
    <div class="page-inner">
      ${pageHead(
        "设置",
        "测试与分享",
        "调整测试行为、自动化与导出方式；修改后自动保存。",
        `<button class="btn" data-action="open-export">${ic("download")}导出订阅</button>`,
      )}
      <div class="settings-grid">
        <div class="settings-main">
          <section class="card setting-card">
            <div class="setting-head"><div class="setting-icon">${ic("pulse")}</div><div><h3>测试行为</h3><p>决定节点是否可用，以及批量测试的速度。测速与探测一律直连（经本地回环内核连接被测节点），不走系统代理；只有订阅拉取在直连失败时才按规则走代理/镜像。</p></div></div>
            ${settingRow("测试模式", "TCP / TLS 检测服务器握手；QUIC / UDP 适合 Hysteria、TUIC；HTTP 模式当前使用 TCP 连通性兜底。", `<select data-setting="mode">${[
              ["tcp", "TCP 连接"],
              ["tls", "TCP + TLS"],
              ["quic", "QUIC 协商"],
              ["udp", "UDP 探测"],
              ["http", "HTTP（TCP 兜底）"],
            ]
              .map(([v, l]) => `<option value="${v}" ${s.testMode === v ? "selected" : ""}>${l}</option>`)
              .join("")}</select>`)}
            ${settingRow("并发数", "电脑端默认 64，范围 1–256；HTTP 模式最高 256。", `<input class="num" type="number" min="1" max="256" step="1" data-setting="concurrency" value="${s.concurrency}"><span class="unit">个</span>`)}
            ${settingRow("单节点超时", "范围 800–15000 毫秒；HTTP 模式最少 6000 毫秒。", `<input class="num" type="number" min="800" max="15000" step="100" data-setting="timeout" value="${s.timeoutMs}"><span class="unit">ms</span>`)}
            ${settingRow("测试速率上限", "每秒最多发起的测试请求数，范围 1–1000。", `<input class="num" type="number" min="1" max="1000" step="1" data-setting="rate" value="${s.ratePerSec}"><span class="unit">次/秒</span>`)}
            ${settingRow("单批测试上限", "一次最多测试多少个节点，0 表示不限制。", `<input class="num" type="number" min="0" max="200000" step="1" data-setting="limit" value="${s.testLimit}"><span class="unit">个</span>`)}
          </section>
          <section class="card setting-card">
            <div class="setting-head"><div class="setting-icon">${ic("shield")}</div><div><h3>自动化与显示</h3><p>让列表和测试结果更符合你的使用习惯。</p></div></div>
            ${settingRow("导入/刷新自动去重节点", "默认开启：按协议、地址、端口、凭据与路径签名去重，避免重复节点进入列表。", switchButton(s.dedupeOnImport !== false, "toggle-setting", "dedupeOnImport", "导入/刷新自动去重节点"))}
            ${settingRow("只显示启用订阅的节点", "关闭后，停用订阅的节点也会出现在列表和「测试全部」中。", switchButton(s.onlyEnabledSubs, "toggle-setting", "onlyEnabledSubs", "只显示启用订阅的节点"))}
            ${settingRow("测完自动删除不可用节点", "批量测速结束后移除失败节点和峰值速度低于低速阈值的节点；单个节点测试和手动取消的测试不会删除。", switchButton(s.autoRemoveFailed, "toggle-setting", "autoRemoveFailed", "测完自动删除不可用节点"))}
            ${settingRow("自动解析国家/地区", "测试完成后识别 IP 归属地，用于国旗和按国家重命名。", switchButton(s.resolveCountries, "toggle-setting", "resolveCountries", "自动解析国家/地区"))}
            ${settingRow("外观", "跟随系统，或固定浅色 / 深色主题。", `<select data-setting="theme">${[
              ["system", "跟随系统"],
              ["light", "浅色"],
              ["dark", "深色"],
            ]
              .map(([v, l]) => `<option value="${v}" ${s.themeMode === v ? "selected" : ""}>${l}</option>`)
              .join("")}</select>`)}
          </section>
          <section class="card setting-card">
            <div class="setting-head"><div class="setting-icon">${ic("download")}</div><div><h3>测速与下载地址</h3><p>下载测速按设定并发数同时进行，结果写回卡片「峰值速度」。</p></div></div>
            ${settingRow("HTTP 延迟测试地址", `当前：${s.effectiveTestUrl || s.testUrl || "内置 Cloudflare generate_204"}`, `<button class="btn small" data-action="open-url-modal" data-kind="test">${ic("edit")}修改地址</button>`)}
            ${settingRow("下载测速地址", `当前：${s.speedTestUrl}`, `<button class="btn small" data-action="open-url-modal" data-kind="speed">${ic("edit")}修改地址</button>`)}
            ${settingRow("下载测速超时", "范围 3000–60000 毫秒，默认 15000。", `<input class="num" type="number" min="3000" max="60000" step="1000" data-setting="speedTimeout" value="${s.speedTestTimeoutMs}"><span class="unit">ms</span>`)}
            ${settingRow("下载测速并发", "同时测速的节点数量，范围 1–20，默认 5；每个并发使用独立内核端口（20 并发约多占 1GB 内存）。", `<input class="num" type="number" min="1" max="20" step="1" data-setting="speedConcurrency" value="${s.speedConcurrency || 5}"><span class="unit">个</span>`)}
            ${settingRow("低速阈值", "低于该峰值速度的节点会在批量下载测速结束后自动清理（需开启「测完自动删除不可用节点」），也可通过「更多 → 移除低速/测速失败节点」手动清理。", `<input class="num" type="number" min="0" max="1000" step="0.1" data-setting="lowSpeed" value="${s.lowSpeedMBps}"><span class="unit">MB/s</span>`)}
          </section>
        </div>
        <aside class="settings-side">
          <section class="card setting-card">
            <div class="section-head"><div class="section-title">${ic("zap")}分享与工具</div></div>
            <div class="side-action-list">
              <button class="side-action" data-action="open-lan"><span>${ic("wifi")}局域网分享</span>${ic("chevron")}</button>
              <button class="side-action" data-action="open-convert-lan"><span>${ic("layers")}局域网转换订阅</span>${ic("chevron")}</button>
              <button class="side-action" data-action="open-downloader"><span>${ic("download")}订阅下载器</span>${ic("chevron")}</button>
              <button class="side-action" data-action="open-export"><span>${ic("download")}导出订阅</span>${ic("chevron")}</button>
              <button class="side-action" data-action="open-rename" data-scope="visible"><span>${ic("tag")}批量重命名</span>${ic("chevron")}</button>
              <button class="side-action danger" data-action="ask-clear-results"><span>${ic("refresh")}清空测试结果</span>${ic("chevron")}</button>
            </div>
          </section>
          <section class="card setting-card command-card">
            <div class="section-head"><div class="section-title">${ic("clipboard")}命令行控制</div></div>
            <p class="setting-desc">每个界面动作都有对应命令，可用于脚本化测试和自动化。</p>
            ${[
              ["查看状态", `${cli}status`],
              ["测试全部", `${cli}test_all`],
              ["导出 Clash", `${cli}export --format clash`],
            ]
              .map(
                ([label, cmd]) => `<div class="command-row">
                  <div><small>${esc(label)}</small><code>${esc(cmd)}</code></div>
                  <button class="icon-btn bordered" data-action="copy" data-copy="${esc(cmd)}" title="复制命令">${ic("copy")}</button>
                </div>`,
              )
              .join("")}
            <p class="setting-desc">控制口：<code>127.0.0.1:18080</code>，令牌保存在数据目录的 <code>control-token</code>。</p>
          </section>
          <section class="card setting-card update-card">
            <div class="setting-head"><div class="setting-icon">${ic("download")}</div><div><h3>软件更新</h3><p>当前版本 v${esc(S.appVersion || "0.4.2")} · 从 GitHub Releases 检查最新版本</p></div></div>
            <div class="update-repo-row"><span>发布仓库</span><button type="button" class="btn tiny" data-action="open-update-repo">${esc(s.updateRepo || "nilvox/NodePulse")} ${ic("chevron")}</button></div>
            <p class="setting-desc">点“检查更新”会直接读取该仓库最新 Release 的版本号和更新说明；发现新版后，“下载新版”会打开对应安装包。发布新版只需在 GitHub 仓库创建 Release，并附上 NodePulse x64 安装包。</p>
            <div class="update-actions"><button class="btn primary" data-action="check-update">${ic("refresh")}检查更新</button><button class="btn ${ST.update.hasUpdate ? "primary" : ""}" data-action="download-update" ${ST.update.hasUpdate && (ST.update.downloadUrl || ST.update.pageUrl) ? "" : "disabled"}>${ic("download")}下载新版</button><span id="update-status" class="update-status ${ST.update.hasUpdate ? "is-new" : ""}">${esc(ST.update.status || "尚未检查更新")}</span></div>
            ${ST.update.notes ? `<pre class="update-notes">${esc(ST.update.notes)}</pre>` : ""}
          </section>
          <section class="card setting-card convert-card">
            <div class="setting-head"><div class="setting-icon">${ic("layers")}</div><div><h3>局域网转换订阅</h3><p>subconverter-ng 独立模块：把订阅转换成 Clash / sing-box 等格式给同一 Wi-Fi 设备使用。</p></div></div>
            <div class="update-actions"><button class="btn ${S.convertLan?.enabled ? "danger" : "primary"}" data-action="toggle-convert-lan">${S.convertLan?.enabled ? "关闭转换服务" : "开启转换服务"}</button><input id="convert-port" class="num" type="number" min="1024" max="65535" value="${Number(S.convertLan?.port || s.convertLanPort || 25500)}"><button class="btn small" data-action="apply-convert-port">改端口</button></div>
            ${S.convertLan?.enabled && S.convertLan.hosts?.[0] ? (()=>{const h=S.convertLan.hosts[0]; const web = h.web || (h.baseUrl + "/?token=" + encodeURIComponent(S.convertLan.token || ""));return `<div class="convert-urls"><div>浏览器转换页：<code>${esc(web)}</code></div><div>访问令牌：<code>${esc(S.convertLan.token)}</code></div><div>转换接口：<code>${esc(h.baseUrl)}/sub</code></div><button class="btn tiny primary" data-action="open-convert-web">浏览器打开转换页</button><button class="btn tiny" data-action="open-convert-panel">打开转换面板</button>${S.convertLan?.extended?.running ? `<button class="btn tiny" data-action="open-extended-panel">打开 Extended 规则面板</button>` : ""}</div>`;})() : `<p class="setting-desc">开启后会在局域网监听端口并提供浏览器转换页和带令牌的 /sub 转换接口；转换模块和协议内核都在“模块管理”中单独更新。</p>`}
          </section>
          <section class="card setting-card modules-card">
            <div class="setting-head"><div class="setting-icon">${ic("shield")}</div><div><h3>模块管理</h3><p>壳、协议内核、转换模块各自独立升级；新协议先更新对应内核，不需要重装 NodePulse。</p></div></div>
            <div id="modules-list" class="modules-list">${modulesHtml()}</div>
          </section>
          <section class="card setting-card about-card">
            <div class="setting-head"><div class="setting-icon">${ic("info")}</div><div><h3>关于 NodePulse</h3><p>v${esc(S.appVersion || "0.3.0")} · 轻量重写版</p></div></div>
            <p class="setting-desc">保留节点测试、订阅管理、导出与局域网分享；节点列表改为虚拟滚动，万级节点也能流畅浏览。测试引擎：内置 Mihomo 1.19.35 与 Rust 原生 TCP / TLS / UDP 探测；下载测速经 Mihomo 代理。</p>
          </section>
        </aside>
      </div>
    </div>`;
  setTimeout(loadModulesUI, 0);
}

/* ------------------------------------------------------------------ nodes */
function renderNodesPage() {
  if (!ST.S) return;
  const S = ST.S;
  const f = S.filters || {};
  const protocols = (S.protocols || []).map((p) => [p, p.toUpperCase()]);
  const statusOpts = STATUS_OPTIONS;
  const sub = f.subId ? S.subscriptions.find((x) => x.id === f.subId) : null;
  pageEl.innerHTML = `
    <div class="page-inner nodes-page-inner">
      <header class="page-head compact">
        <div><div class="eyebrow">节点</div><h1>节点管理</h1><p class="subtitle">搜索、筛选和测试节点；点击卡片查看完整详情。</p></div>
        <div class="page-actions">
          <button class="btn" data-action="refresh-all" ${S.isTesting ? "disabled" : ""}>${ic("refresh")}刷新订阅</button>
          <button class="btn" data-action="open-more-menu">${ic("more")}更多</button>
          <button class="btn ${S.isTesting ? "danger-ghost" : "primary"}" id="btn-start-test" data-action="start-test">${S.isTesting ? `${ic("stop")}停止测速` : `${ic("play")}开始测速`}</button>
        </div>
      </header>
      <section class="nodes-panel card">
        <div class="nodes-toolbar">
          <label class="searchbox">${ic("search")}<input id="node-search" type="search" placeholder="搜索名称、地址、协议、订阅…" value="${esc(f.query || "")}" autocomplete="off" spellcheck="false"></label>
          <select id="filter-status" data-filter="status" aria-label="筛选状态">${optionsHtml(statusOpts, f.status || "all")}</select>
          <select id="filter-protocol" data-filter="protocol" aria-label="筛选协议">${optionsHtml([["all", "全部协议"], ...protocols], f.protocol || "all")}</select>
          <select id="sort-mode" data-filter="sort" aria-label="排序方式">${optionsHtml(SORT_OPTIONS, f.sort || "default")}</select>
          <button class="icon-btn bordered" id="btn-sort-order" data-action="toggle-sort-order" title="${f.order === "desc" ? "当前降序，点击切换升序" : "当前升序，点击切换降序"}">${ic(f.order === "desc" ? "arrowDown" : "arrowUp")}</button>
          <span class="toolbar-spacer"></span>
          ${
            sub
              ? `<button class="filter-chip" data-action="clear-sub-filter" title="清除订阅筛选">${ic("layers")}${esc(sub.name)}${ic("x")}</button>`
              : ""
          }
          <button class="btn small" id="btn-toggle-all" data-action="toggle-select-all">${ic("check")}全选</button>
        </div>
        <div class="nodes-actionbar">
          <button class="btn small" data-action="test-selected" data-needs-selection ${S.isTesting ? "disabled" : ""}>${ic("play")}测延迟</button>
          <button class="btn small" data-action="speed-selected" data-needs-selection ${S.isTesting || S.speedTesting ? "disabled" : ""}>${ic("download")}测下载</button>
          <button class="btn small" data-action="copy-selected" data-needs-selection>${ic("copy")}复制链接</button>
          <button class="btn small" data-action="open-export-selected" data-needs-selection>${ic("download")}导出</button>
          <button class="btn small" data-action="open-rename-selected" data-needs-selection>${ic("tag")}重命名</button>
          <button class="btn small danger-ghost" data-action="ask-delete-selected" data-needs-selection ${S.isTesting ? "disabled" : ""}>${ic("trash")}删除</button>
          <span class="toolbar-spacer"></span>
          <span class="selection-info" id="selection-count">未选择</span>
          <span class="node-total" id="node-count-label">加载中…</span>
        </div>
        <div data-progress-slot>${progressHtml()}</div>
        <div class="nodes-empty" id="nodes-empty" hidden>
          <div class="empty-icon">${ic("list")}</div>
          <h3 id="nodes-empty-title">没有符合条件的节点</h3>
          <p id="nodes-empty-copy">换一个筛选条件，或点击「重置筛选」。</p>
          <div class="empty-actions">
            <button class="btn" data-action="reset-filters">重置筛选</button>
            <button class="btn primary" data-action="open-import" data-tab="url">${ic("plus")}添加订阅</button>
          </div>
        </div>
        <div class="node-scroll" id="node-scroll" tabindex="-1">
          <div class="node-spacer" id="node-spacer"><div class="node-layer" id="node-layer"></div></div>
        </div>
      </section>
    </div>`;
  const scroll = document.getElementById("node-scroll");
  if (scroll) {
    scroll.addEventListener("scroll", () => {
      if (ST.virtual.raf) return;
      ST.virtual.raf = requestAnimationFrame(() => {
        ST.virtual.raf = 0;
        renderVirtualNodes();
      });
    });
  }
}
function nodeCard(n) {
  const info = statusInfo(n);
  const selected = !!n.selected;
  const lat = latencyText(n);
  const lc = latencyTone(n);
  const spd = speedText(n);
  return `<article class="node-card ${selected ? "is-selected" : ""}" data-node-id="${esc(n.id)}">
    <button class="check ${selected ? "on" : ""}" data-action="toggle-select" data-id="${esc(n.id)}" aria-label="${selected ? "取消选择" : "选择节点"}" aria-pressed="${selected}">${selected ? ic("check") : ""}</button>
    <div class="node-body" data-action="node-detail" data-id="${esc(n.id)}" role="button" tabindex="0" title="点击查看详情">
      <div class="node-line1">
        <span class="node-flag">${esc(flagText(n))}</span>
        <span class="node-name" title="${esc(n.name)}">${esc(n.name)}</span>
        <span class="proto-badge">${esc(protocolText(n))}</span>
        <span class="status-pill ${info.tone}">${esc(info.label)}</span>
      </div>
      <div class="node-line2"><span class="endpoint mono" title="${esc(n.endpoint)}">${esc(n.endpoint)}</span><span class="dot">·</span><span class="subname" title="${esc(n.subscriptionName || subName(n.subscriptionId))}">${esc(n.subscriptionName || subName(n.subscriptionId))}</span></div>
    </div>
    <div class="node-side">
      <div class="side-line"><button class="star-btn ${n.favorite ? "on" : ""}" data-action="toggle-favorite" data-id="${esc(n.id)}" title="${n.favorite ? "取消收藏" : "收藏"}">${ic("star")}</button><span class="latency ${lc}">${esc(lat)}</span></div>
      <div class="speed-line">${spd ? esc(spd) : "—"}</div>
    </div>
  </article>`;
}
function calcColumns() {
  const scroll = document.getElementById("node-scroll");
  if (!scroll) return 3;
  const style = getComputedStyle(scroll);
  const inner = scroll.clientWidth - parseFloat(style.paddingLeft || 0) - parseFloat(style.paddingRight || 0);
  const minCard = 324;
  return Math.max(1, Math.min(4, Math.floor((inner + ST.virtual.gap) / (minCard + ST.virtual.gap))));
}
function renderVirtualNodes() {
  if (ST.currentTab !== "nodes") return;
  const scroll = document.getElementById("node-scroll");
  const spacer = document.getElementById("node-spacer");
  const layer = document.getElementById("node-layer");
  if (!scroll || !spacer || !layer) return;
  const V = ST.virtual;
  const cols = calcColumns();
  V.cols = cols;
  const nodes = ST.nodes;
  const rows = Math.ceil(nodes.length / cols);
  const totalHeight = rows ? rows * V.rowH - V.gap : 0;
  spacer.style.height = `${totalHeight}px`;
  if (!nodes.length) {
    layer.innerHTML = "";
    return;
  }
  const top = scroll.scrollTop;
  const viewH = scroll.clientHeight || 500;
  const overscan = 2;
  const startRow = Math.max(0, Math.floor(top / V.rowH) - overscan);
  const endRow = Math.min(rows, Math.ceil((top + viewH) / V.rowH) + overscan);
  let html = "";
  for (let row = startRow; row < endRow; row++) {
    const start = row * cols;
    const slice = nodes.slice(start, start + cols);
    html += `<div class="node-row" style="transform:translateY(${row * V.rowH}px);grid-template-columns:repeat(${cols},minmax(0,1fr))">${slice.map(nodeCard).join("")}</div>`;
  }
  layer.innerHTML = html;
}
function isFormFocused() {
  const active = document.activeElement;
  return !!(active && pageEl.contains(active) && ["INPUT", "SELECT", "TEXTAREA"].includes(active.tagName));
}
function updateNodesChrome() {
  if (ST.currentTab !== "nodes" || !ST.S) return;
  const S = ST.S;
  const f = S.filters || {};
  const search = document.getElementById("node-search");
  if (search && document.activeElement !== search) search.value = f.query || "";
  const sync = (id, value) => {
    const el = document.getElementById(id);
    if (el && document.activeElement !== el) el.value = value;
  };
  sync("filter-status", f.status || "all");
  sync("filter-protocol", f.protocol || "all");
  sync("sort-mode", f.sort || "default");
  const sortBtn = document.getElementById("btn-sort-order");
  if (sortBtn) {
    sortBtn.innerHTML = ic(f.order === "desc" ? "arrowDown" : "arrowUp");
    sortBtn.title = f.order === "desc" ? "当前降序，点击切换升序" : "当前升序，点击切换降序";
  }
  const selected = Number(S.selectedCount) || 0;
  const busy = S.isTesting || S.speedTesting;
  const allSelected = ST.nodes.length > 0 && ST.nodes.every((n) => n.selected);
  const allBtn = document.getElementById("btn-toggle-all");
  if (allBtn) allBtn.innerHTML = `${allSelected ? ic("x") : ic("check")}${allSelected ? "取消全选" : "全选"}`;
  $$("[data-needs-selection]").forEach((btn) => {
    const isSpeed = btn.dataset.action === "speed-selected";
    btn.disabled = selected === 0 || (isSpeed ? S.isTesting || S.speedTesting : S.isTesting);
  });
  const selLabel = document.getElementById("selection-count");
  if (selLabel) selLabel.textContent = selected ? `已选 ${fmt(selected)} 个` : "未选择";
  const totalLabel = document.getElementById("node-count-label");
  if (totalLabel) totalLabel.textContent = `显示 ${fmt(ST.nodesTotal)} 个节点${S.stats.total !== ST.nodesTotal ? ` / 共 ${fmt(S.stats.total)} 个` : ""}`;
  const startBtn = document.getElementById("btn-start-test");
  if (startBtn) {
    startBtn.className = `btn ${S.isTesting ? "danger-ghost" : "primary"}`;
    startBtn.innerHTML = S.isTesting ? `${ic("stop")}停止测速` : `${ic("play")}开始测速`;
  }
  const empty = document.getElementById("nodes-empty");
  const scroll = document.getElementById("node-scroll");
  if (empty && scroll) {
    const noNodes = ST.nodes.length === 0;
    empty.hidden = !noNodes;
    scroll.style.display = noNodes ? "none" : "";
    if (noNodes) {
      const title = document.getElementById("nodes-empty-title");
      const copy = document.getElementById("nodes-empty-copy");
      const hasAny = (S.stats.total || 0) > 0;
      if (title) title.textContent = hasAny ? "没有符合条件的节点" : "还没有节点";
      if (copy)
        copy.textContent = hasAny
          ? "换一个筛选条件，或点击「重置筛选」回到全部节点。"
          : "在订阅管理添加订阅并刷新，或直接把节点文本、文件拖进窗口。";
    }
  }
  $$("[data-progress-slot]").forEach((slot) => {
    slot.innerHTML = progressHtml();
  });
}
async function loadNodes(opts = {}) {
  if (ST.currentTab !== "nodes") return;
  const seq = ++ST.loadingSeq;
  try {
    const view = await call("list_nodes", { pageSize: 0 }, { silent: true });
    if (seq !== ST.loadingSeq) return;
    ST.nodes = view.nodes || [];
    ST.nodesTotal = Number(view.total) || ST.nodes.length;
    if (ST.S) {
      ST.S.filters = view.filters || ST.S.filters;
      ST.S.selectedCount = view.selectionCount || 0;
    }
    updateNodesChrome();
    if (opts.resetScroll) {
      const scroll = document.getElementById("node-scroll");
      if (scroll) scroll.scrollTop = 0;
    }
    renderVirtualNodes();
  } catch (error) {
    if (seq === ST.loadingSeq) toast(error.message, "error");
  }
}
function applySelection(ids) {
  const list = Array.isArray(ids) ? ids : [];
  const set = new Set(list);
  if (ST.S) ST.S.selectedCount = list.length;
  for (const n of ST.nodes) n.selected = set.has(n.id);
  if (ST.currentTab === "nodes") {
    renderVirtualNodes();
    updateNodesChrome();
  }
}

/* ------------------------------------------------------------------ modal framework */
function closeModal() {
  const dirty = ST.modalDirty;
  ST.modal = null;
  ST.modalDirty = false;
  overlayRoot.innerHTML = "";
  overlayRoot.classList.remove("open");
  if (dirty) scheduleRefresh(false, 20);
}
function showModal(cfg) {
  ST.modal = cfg;
  overlayRoot.innerHTML = `<div class="modal-overlay ${cfg.drawer ? "drawer-overlay" : ""}">
    <section class="modal ${cfg.cls || ""}" role="dialog" aria-modal="true" aria-label="${esc(cfg.title || "")}">
      <header class="modal-head">
        <div><h2>${esc(cfg.title || "")}</h2>${cfg.subtitle ? `<p>${esc(cfg.subtitle)}</p>` : ""}</div>
        <button class="icon-btn" data-action="close-modal" title="关闭 (Esc)">${ic("x")}</button>
      </header>
      <div class="modal-body">${cfg.body || ""}</div>
      ${cfg.footer ? `<footer class="modal-foot">${cfg.footer}</footer>` : ""}
    </section>
  </div>`;
  overlayRoot.classList.add("open");
  const overlay = overlayRoot.firstElementChild;
  overlay.addEventListener("mousedown", (event) => {
    if (event.target === overlay) closeModal();
  });
  const focusTarget = overlay.querySelector("textarea:not([readonly]), input:not([readonly]):not([type=checkbox]), select, .modal-foot .primary");
  if (focusTarget) setTimeout(() => focusTarget.focus(), 40);
}
function openConfirm({ title, message, confirmLabel = "确认", danger = false, onConfirm }) {
  showModal({
    type: "confirm",
    title,
    cls: "modal-small",
    body: `<div class="confirm-copy">${ic(danger ? "alert" : "info")}<p>${esc(message)}</p></div><div id="modal-error" class="form-error" hidden></div>`,
    footer: `<button class="btn" data-action="close-modal">取消</button><button class="btn ${danger ? "danger" : "primary"}" data-action="confirm-ok">${esc(confirmLabel)}</button>`,
    onConfirm,
  });
}

/* ------------------------------------------------------------------ import modal */
function importFileListHtml(files) {
  if (!files || !files.length) return "";
  return files
    .map(
      (f, index) => `<div class="file-row"><span class="file-icon">${ic("folder")}</span><span class="file-name">${esc(f.name)}</span><span class="file-size">${fmt(Math.round((f.content || "").length / 1024))} KB</span><button class="icon-btn" data-action="remove-import-file" data-index="${index}" title="移除">${ic("x")}</button></div>`,
    )
    .join("");
}
function openImport(tab = "url", data = null) {
  const d = Object.assign({ tab: tab || "url", url: "", name: "", text: "", files: [] }, data || {});
  d.tab = tab || d.tab || "url";
  const tabBtn = (key, label, icon) => `<button class="tab-btn ${d.tab === key ? "active" : ""}" data-action="import-tab" data-tab="${key}">${ic(icon)}${label}</button>`;
  let body = "";
  if (d.tab === "url") {
    body = `<div class="tab-row">${tabBtn("url", "订阅地址", "link")}${tabBtn("text", "粘贴文本", "clipboard")}${tabBtn("file", "本地文件 / 拖放", "folder")}</div>
      <label class="field"><span>订阅地址（每行一个，可一次添加多个）</span><textarea id="import-url" rows="4" placeholder="https://example.com/subscription.txt" spellcheck="false">${esc(d.url || "")}</textarea></label>
      <label class="field"><span>名称（可选，仅单个地址时生效）</span><input id="import-name" type="text" placeholder="例如：机场 A" value="${esc(d.name || "")}"></label>
      <p class="hint">${ic("info")}已存在的订阅地址会直接复用并刷新；拉取改走系统网络栈，超时 45 秒。</p>`;
  } else if (d.tab === "text") {
    body = `<div class="tab-row">${tabBtn("url", "订阅地址", "link")}${tabBtn("text", "粘贴文本", "clipboard")}${tabBtn("file", "本地文件 / 拖放", "folder")}</div>
      <label class="field"><span>订阅内容 / 节点链接</span><textarea id="import-text" rows="9" placeholder="粘贴 Clash YAML、Base64 订阅或一行一个节点链接" spellcheck="false">${esc(d.text || "")}</textarea></label>
      <label class="field"><span>来源名称（可选）</span><input id="import-name" type="text" placeholder="粘贴的订阅" value="${esc(d.name || "")}"></label>
      <p class="hint">${ic("info")}逐行解析，单行无法识别会跳过，不会导致整批失败。</p>`;
  } else {
    body = `<div class="tab-row">${tabBtn("url", "订阅地址", "link")}${tabBtn("text", "粘贴文本", "clipboard")}${tabBtn("file", "本地文件 / 拖放", "folder")}</div>
      <div class="dropzone" id="import-drop">${ic("folder")}<b>选择或拖入订阅文件</b><span>支持 .yaml / .yml / .json / .txt / .conf，可一次导入多个</span><button class="btn small" data-action="pick-import-file">${ic("folder")}选择文件</button></div>
      <div id="import-file-list" class="file-list">${importFileListHtml(d.files)}</div>
      <p class="hint">${ic("info")}每个文件会作为独立来源保存，跳过无法识别的行。</p>`;
  }
  showModal({
    type: "import",
    data: d,
    title: "添加订阅 / 导入节点",
    subtitle: "地址只在这里填写并保存为来源，节点页不再要求订阅地址。",
    cls: "modal-wide",
    body: `<div id="import-body">${body}</div><div id="modal-error" class="form-error" hidden></div>`,
    footer: `<button class="btn" data-action="close-modal">取消</button><button class="btn primary" data-action="do-import">${d.tab === "url" ? `${ic("upload")}保存并拉取` : d.tab === "text" ? `${ic("plus")}解析并导入` : `${ic("plus")}导入所选文件`}</button>`,
  });
}
function storeImportFields() {
  if (!ST.modal || ST.modal.type !== "import") return;
  const d = ST.modal.data;
  const url = document.getElementById("import-url");
  const text = document.getElementById("import-text");
  const name = document.getElementById("import-name");
  if (url) d.url = url.value;
  if (text) d.text = text.value;
  if (name) d.name = name.value;
}
async function submitImport(button) {
  const m = ST.modal;
  if (!m || m.type !== "import" || m.busy) return;
  const d = m.data;
  storeImportFields();
  m.busy = true;
  const oldHtml = button?.innerHTML;
  if (button) {
    button.disabled = true;
    button.innerHTML = `${ic("refresh", "spin")}处理中…`;
  }
  let importedAny = false;
  try {
    if (d.tab === "url") {
      const urls = Array.from(new Set(String(d.url || "").split(/\r?\n/).map((x) => x.trim()).filter(Boolean)));
      if (!urls.length) throw new Error("请输入订阅地址");
      let ok = 0;
      let total = 0;
      let reused = 0;
      const errors = [];
      for (const url of urls) {
        try {
          const r = await call("import_url", { url, name: urls.length === 1 ? d.name || null : null }, { silent: true });
          ok++;
          total += r.count || 0;
          if (r.reused) reused++;
          importedAny = true;
        } catch (error) {
          errors.push(`${url.slice(0, 60)}：${error.message}`);
        }
      }
      if (!ok) throw new Error(errors[0] || "订阅拉取失败");
      closeModal();
      await refreshState({ forcePage: false });
      toast(
        `已处理 ${ok} 个订阅${reused ? `（${reused} 个已存在并刷新）` : ""}，共 ${fmt(total)} 个节点${errors.length ? `；${errors.length} 个失败：${errors[0]}` : ""}`,
        errors.length ? "warning" : "success",
      );
    } else if (d.tab === "text") {
      if (!String(d.text || "").trim()) throw new Error("请先粘贴订阅内容或节点链接");
      const r = await call("import_text", { text: d.text, name: d.name || "粘贴的订阅" }, { silent: true });
      importedAny = true;
      closeModal();
      await refreshState({ forcePage: false });
      toast(`已导入 ${fmt(r.count)} 个节点${r.skipped ? `，跳过 ${fmt(r.skipped)} 行无法识别` : ""}`, "success");
    } else {
      const files = d.files || [];
      if (!files.length) throw new Error("请先选择或拖入订阅文件");
      let ok = 0;
      let total = 0;
      let skipped = 0;
      const errors = [];
      for (const file of files) {
        try {
          const r = await call("import_text", { text: file.content, name: file.name.replace(/\.[^.]+$/, "") || "导入文件" }, { silent: true });
          ok++;
          total += r.count || 0;
          skipped += Number(r.skipped || 0);
          importedAny = true;
        } catch (error) {
          errors.push(`${file.name}：${error.message}`);
        }
      }
      if (!ok) throw new Error(errors[0] || "文件导入失败");
      closeModal();
      await refreshState({ forcePage: false });
      toast(
        `已导入 ${ok} 个文件，共 ${fmt(total)} 个节点${skipped ? `，跳过 ${fmt(skipped)} 行` : ""}${errors.length ? `；${errors.length} 个失败` : ""}`,
        errors.length ? "warning" : "success",
      );
    }
  } catch (error) {
    toast(error.message, "error");
    if (!importedAny && button && button.isConnected) {
      button.disabled = false;
      button.innerHTML = oldHtml;
    }
  } finally {
    m.busy = false;
  }
}

/* ------------------------------------------------------------------ export modal */
function openExport(scope = "all", data = null) {
  const d = Object.assign({ format: "clash", preset: "compact", scope }, data || {});
  const formats = FORMAT_OPTIONS.map(
    ([value, label, desc]) => `<button class="choice ${d.format === value ? "active" : ""}" data-action="export-format" data-format="${value}">
      <b>${label}</b><small>${desc}</small>
    </button>`,
  ).join("");
  const scopes = EXPORT_SCOPES.map(
    ([value, label]) => `<button class="seg-btn ${d.scope === value ? "active" : ""}" data-action="export-scope" data-scope="${value}">${label}</button>`,
  ).join("");
  const presets =
    d.format === "clash"
      ? `<div class="field-row"><span class="field-label">Clash 规则</span><div class="seg">${[
          ["compact", "精简规则"],
          ["full", "完整 ACL4SSR"],
        ]
          .map(([v, l]) => `<button class="seg-btn ${d.preset === v ? "active" : ""}" data-action="export-preset" data-preset="${v}">${l}</button>`)
          .join("")}</div></div>`
      : "";
  showModal({
    type: "export",
    data: d,
    title: "导出订阅",
    subtitle: "选择格式和范围，保存到文件或复制到剪贴板。",
    cls: "modal-wide",
    body: `<div class="field"><span>导出格式</span><div class="choice-grid">${formats}</div></div>
      <div class="field-row"><span class="field-label">导出范围</span><div class="seg">${scopes}</div></div>
      ${presets}
      <p class="hint">${ic("info")}导出 txt / base64 时会自动跳过无法生成 URI 的节点。</p>`,
    footer: `<button class="btn" data-action="close-modal">取消</button><button class="btn" data-action="do-export-copy">${ic("copy")}复制到剪贴板</button><button class="btn primary" data-action="do-export-file">${ic("download")}保存文件</button>`,
  });
}
async function doExport(button, copyOnly) {
  const d = ST.modal?.data;
  if (!d) return;
  const old = button?.innerHTML;
  if (button) {
    button.disabled = true;
    button.innerHTML = `${ic("refresh", "spin")}导出中…`;
  }
  try {
    const r = await call("export", { format: d.format, scope: d.scope, preset: d.format === "clash" ? d.preset : "compact" });
    if (copyOnly) {
      const ok = await writeClipboard(r.content);
      if (!ok) throw new Error("写入剪贴板失败");
      closeModal();
      toast(`已复制 ${fmt(r.count)} 个节点的 ${d.format} 内容（${bytesLabel(r.bytes)}）`, "success");
    } else {
      const saved = await NP.saveFile(r.fileName, r.content);
      if (saved?.canceled) return;
      if (saved?.error) throw new Error("保存失败：" + saved.error);
      closeModal();
      toast(`已导出 ${fmt(r.count)} 个节点（${bytesLabel(r.bytes)}）`, "success");
    }
  } catch (error) {
    toast(error.message, "error");
  } finally {
    if (button && button.isConnected) {
      button.disabled = false;
      button.innerHTML = old;
    }
  }
}

/* ------------------------------------------------------------------ node detail drawer */
function detailField(label, value) {
  return `<div class="detail-field"><span>${esc(label)}</span><b>${value}</b></div>`;
}
function openDetailModal(raw) {
  const info = statusInfo(raw);
  const uri = raw.generatedUri || "";
  const body = `<div class="detail-summary">
      <div class="detail-flag">${esc(raw.countryFlag || "🌐")}</div>
      <div><b>${esc(raw.name)}</b><span>${esc(protocolText(raw))} · ${esc(raw.subscriptionName || subName(raw.subscriptionId))}</span></div>
      <span class="status-pill ${info.tone}">${esc(info.label)}</span>
    </div>
    <div class="detail-grid">
      ${detailField("类型", esc(protocolText(raw)))}
      ${detailField("服务器地址", esc(raw.host))}
      ${detailField("端口", esc(raw.port))}
      ${detailField("加密方式", esc(raw.cipher || "—"))}
      ${detailField("传输协议", esc(raw.transport || "—"))}
      ${detailField("订阅", esc(raw.subscriptionName || subName(raw.subscriptionId)))}
      ${detailField("测试结果", esc(`${info.label}${raw.latencyMs != null ? ` · ${raw.latencyMs} ms` : ""}`))}
      ${detailField("峰值速度", esc(speedText(raw) || "—"))}
      ${detailField("TLS", raw.tls ? "是" : "否")}
      ${detailField("解析 IP", esc(raw.resolvedIp || "—"))}
      ${detailField("国家 / 地区", esc(raw.countryName ? `${raw.countryFlag || ""} ${raw.countryName}` : "—"))}
      ${detailField("最近测试", esc(timeLabel(raw.lastTestedAt)))}
    </div>
    ${raw.error || raw.speedError ? `<div class="sub-error">${ic("alert")}<span>${esc(raw.error || raw.speedError)}</span></div>` : ""}
    <label class="field"><span>别名</span><div class="inline-field"><input id="detail-alias" type="text" value="${esc(raw.name)}" maxlength="120"><button class="btn small primary" data-action="save-alias" data-id="${esc(raw.id)}">保存别名</button></div></label>
    <label class="field"><span>节点 URI（可选中复制）</span><textarea id="detail-uri" rows="3" readonly spellcheck="false">${esc(uri)}</textarea></label>
    <div class="detail-actions">
      <button class="btn small" data-action="copy-uri" data-id="${esc(raw.id)}" data-uri="${esc(uri)}">${ic("copy")}复制 URI</button>
      <button class="btn small" data-action="copy-node-info" data-id="${esc(raw.id)}">${ic("clipboard")}复制节点信息</button>
      <button class="btn small" data-action="detail-favorite" data-id="${esc(raw.id)}">${ic("star")}${raw.favorite ? "取消收藏" : "收藏"}</button>
    </div>`;
  showModal({
    type: "detail",
    data: { raw },
    title: raw.name,
    subtitle: `${protocolText(raw)} · ${raw.subscriptionName || subName(raw.subscriptionId)}`,
    drawer: true,
    cls: "drawer",
    body,
    footer: `<button class="btn" data-action="close-modal">关闭</button><button class="btn" data-action="detail-speed" data-id="${esc(raw.id)}">${ic("download")}下载测速</button><button class="btn primary" data-action="detail-test" data-id="${esc(raw.id)}">${ic("play")}测试延迟</button>`,
  });
}
async function openNodeDetail(id) {
  try {
    const raw = await call("node_raw", { id });
    openDetailModal(raw);
  } catch (error) {
    toast(error.message, "error");
  }
}

/* ------------------------------------------------------------------ LAN / rename / URL / subscription edit */
function openLan() {
  const lan = ST.S.lan || { enabled: false, port: 18090, hosts: [] };
  const host = lan.hosts?.[0];
  const items = host
    ? [
        ["通用订阅 / Clash", host.clash],
        ["完整 Clash（ACL4SSR）", host.full],
        ["sing-box TUN", host.singbox],
        ["sing-box Mixed", host.singboxMixed],
        ["V2Ray / Base64", host.v2ray],
        ["URI 列表", host.uri],
      ]
    : [];
  const body = `<div class="lan-status ${lan.enabled ? "on" : ""}">
      <span class="engine-dot"></span>
      <div><b>${lan.enabled ? "局域网分享已开启" : "局域网分享未开启"}</b><small>${lan.enabled ? "同一 Wi-Fi 下的设备可访问下列地址" : "开启后会把当前可用节点提供给同一网络内的设备"}</small></div>
    </div>
    <div class="form-row"><label for="lan-port">监听端口</label><input id="lan-port" class="num" type="number" min="1024" max="65535" value="${esc(lan.port)}"><button class="btn small" data-action="apply-lan-port">应用</button></div>
    ${
      lan.enabled && host
        ? `<div class="lan-url-list">${items
            .map(
              ([label, url]) => `<div class="lan-url-row"><div><small>${label}</small><code>${esc(url)}</code></div><button class="icon-btn bordered" data-action="copy" data-copy="${esc(url)}" title="复制">${ic("copy")}</button></div>`,
            )
            .join("")}</div>`
        : `<div class="empty-inline">${lan.enabled ? "没有检测到可用的局域网 IPv4 地址。" : "开启后这里会显示可复制的订阅地址。"}</div>`
    }`;
  showModal({
    type: "lan",
    title: "局域网分享",
    subtitle: "把可用节点提供给同一 Wi-Fi 下的其他设备。",
    cls: "modal-wide",
    body,
    footer: `<button class="btn" data-action="close-modal">关闭</button><button class="btn ${lan.enabled ? "danger" : "primary"}" data-action="toggle-lan">${lan.enabled ? "关闭分享" : "开启分享"}</button>`,
  });
}
const CONVERT_TARGETS = [["clash", "Clash"], ["singbox", "Sing-box"], ["v2ray", "V2Ray"], ["shadowrocket", "Shadowrocket"], ["surge", "Surge"], ["quanx", "Quantumult X"], ["surfboard", "Surfboard"]];
const CONVERT_CONFIGS = [["default", "默认规则（ACL4SSR 在线版）"], ["list", "仅节点列表（不套规则）"], ["mini", "ACL4SSR 精简"], ["full", "ACL4SSR 完整"], ["ad", "ACL4SSR 去广告"]];
function buildConvertUrl(c, host, target, src, config, prefix) {
  const urls = String(src || "").split(/\n+/).map((x) => x.trim()).filter(Boolean);
  let q = `target=${encodeURIComponent(target)}&url=${encodeURIComponent(urls.join("|"))}&token=${encodeURIComponent(c.token)}`;
  const cfg = config || "default";
  if (cfg === "list") q += "&list=true"; else q += `&config=${encodeURIComponent(cfg)}`;
  const pfx = String(prefix || "").trim();
  if (pfx) q += `&prefix=${encodeURIComponent(pfx)}`;
  return `${host.baseUrl}/sub?${q}`;
}
function openConvertLan() {
  const c = ST.S?.convertLan || { enabled: false, port: ST.S?.settings?.convertLanPort || 25500, token: "", hosts: [] };
  const host = c.hosts?.[0];
  const port = Number(c.port || ST.S?.settings?.convertLanPort || 25500);
  const saved = (ST.S?.subscriptions || []).map((x) => x.url || "").filter((u) => /^https?:\/\//i.test(u));
  const draft = ST.convertSrcDraft !== undefined ? ST.convertSrcDraft : saved.join("\n");
  const target = ST.convertTarget || "clash";
  const tabs = CONVERT_TARGETS.map(([v, label]) => `<button type="button" class="tab-btn ${v === target ? "active" : ""}" data-action="convert-target" data-target="${v}">${label}</button>`).join("");
  const label = (CONVERT_TARGETS.find((x) => x[0] === target) || ["", target])[1];
  const body = `<div class="lan-status ${c.enabled ? "on" : ""}">
      <span class="engine-dot"></span>
      <div><b>${c.enabled ? "局域网转换订阅已开启" : "局域网转换订阅未开启"}</b><small>${c.enabled && host ? `转换网关 ${esc(host.baseUrl)} 已就绪，浏览器或客户端都可以调用` : "开启后在本机开放转换端口，浏览器或客户端都可以调用"}</small></div>
    </div>
    <div class="form-row"><label for="convert-modal-port">转换模块端口</label><input id="convert-modal-port" class="num" type="number" min="1024" max="65535" value="${esc(String(port))}"><button class="btn small" data-action="apply-convert-modal-port">应用</button><span class="unit">网关端口 = 端口 + 3</span></div>
    ${c.enabled && host ? `<div class="lan-url-row" style="margin-top:10px"><div><small>浏览器转换页（局域网内任何设备打开，页面里直接填订阅链接转换，和在线订阅转换站一样）</small><code>${esc(host.web || (host.baseUrl + "/?token=" + encodeURIComponent(c.token)))}</code></div><button class="icon-btn bordered" data-action="copy" data-copy="${esc(host.web || (host.baseUrl + "/?token=" + encodeURIComponent(c.token)))}" title="复制">${ic("copy")}</button><button class="btn tiny primary" data-action="open-convert-web">浏览器打开转换页</button></div>` : ""}
    ${c.enabled && host ? `<div class="tab-row convert-tabs">${tabs}</div>
    <label class="field"><span>订阅链接（可粘贴多行，一行一个；已自动填入你保存的订阅）</span><textarea id="convert-src-url" rows="2" spellcheck="false" placeholder="粘贴以 http(s):// 开头的订阅链接">${esc(draft)}</textarea></label>
    <div id="convert-src-err" class="form-error" hidden></div>
    <div class="form-row"><label for="convert-config">远程配置（可选）</label><select id="convert-config">${CONVERT_CONFIGS.map(([v, l]) => `<option value="${v}" ${v === (ST.convertConfig || "default") ? "selected" : ""}>${esc(l)}</option>`).join("")}</select><span class="unit">规则模板来自 ACL4SSR（经 jsDelivr）</span></div>
    <div class="form-row"><label for="convert-prefix">节点前缀（可选）</label><input id="convert-prefix" type="text" placeholder="例如：HK- 或 我的节点" value="${esc(ST.convertPrefix || "")}" spellcheck="false"></div>
    <div class="update-actions"><button class="btn primary" data-action="run-convert" id="btn-run-convert">${ic("refresh")}开始转换</button><span class="unit">当前输出：<b id="convert-target-label">${esc(label)}</b></span><span class="spacer" style="flex:1"></span><span class="unit">令牌 <code>${esc(c.token)}</code></span><button class="btn tiny" data-action="copy" data-copy="${esc(c.token)}">复制令牌</button></div>
    <div id="convert-result"><div class="empty-inline">点「开始转换」后会显示转换结果，可复制配置、保存为文件，或把生成的转换地址填进 Clash / sing-box 客户端的订阅。</div></div>
    <p class="hint">${ic("info")}转换由内置 subconverter-ng 完成；订阅由 NodePulse 拉取（自动走系统代理 / 本地内核 / GitHub Pages 镜像），不需要浏览器能直连订阅地址。</p>` : `<div class="empty-inline">开启后这里会显示转换面板：订阅链接、输出格式选择、开始转换与结果下载。</div>`}`;
  showModal({
    type: "convert",
    title: "局域网转换订阅",
    subtitle: "粘贴订阅链接，选择输出格式，点开始转换；也可把生成的地址填进 Clash / sing-box 客户端。",
    cls: "modal-wide",
    body,
    footer: `<button class="btn" data-action="close-modal">关闭</button><button class="btn ${c.enabled ? "danger" : "primary"}" data-action="toggle-convert-lan">${c.enabled ? "关闭转换服务" : "开启转换服务"}</button>`,
  });
}
function openDownloader() {
  const saved = (ST.S?.subscriptions || []).map((x) => x.url || "").filter((u) => /^https?:\/\//i.test(u));
  const first = saved[0] || "";
  showModal({
    type: "downloader",
    title: "订阅下载器 / 解析探测",
    subtitle: "用 NodePulse 自己的下载器拉取订阅并解析，明确告诉你卡在下载还是解析。",
    cls: "modal-wide",
    body: `<label class="field"><span>订阅地址</span><input id="dl-url" type="text" value="${esc(first)}" placeholder="https://example.com/subscription.txt" spellcheck="false"></label>
      <div class="update-actions"><button class="btn primary" data-action="run-download-probe">${ic("download")}开始下载并解析</button><span class="unit">下载链路：系统代理 → 本地内核端口 → GitHub Pages jsDelivr 镜像 → 直连</span></div>
      <div id="dl-result"><div class="empty-inline">点击按钮后显示：下载是否成功（耗时 / 字节数 / 使用的链路）以及解析结果（格式 / 节点数 / 跳过行 / 警告）；下载成功的内容会保存到数据目录 downloads 文件夹。</div></div>`,
    footer: `<button class="btn" data-action="close-modal">关闭</button>`,
  });
}
function openRename(scope = "visible") {
  if (scope === "selected" && !ST.S.selectedCount) {
    toast("先选择要重命名的节点", "warning");
    return;
  }
  showModal({
    type: "rename",
    data: { scope },
    title: "批量重命名",
    subtitle: "按模板生成别名；下方「模板变量说明」可以直接点击插入变量。",
    cls: "modal-wide",
    body: `<div class="form-grid">
      <label class="field"><span>作用范围</span><select id="rename-scope">${optionsHtml(RENAME_SCOPES, scope)}</select></label>
      <label class="field"><span>模板</span><input id="rename-template" type="text" value="{flag} {code}-{seq}" spellcheck="false"></label>
      <label class="field"><span>起始序号</span><input id="rename-start" class="num" type="number" min="0" value="1"></label>
      <label class="field"><span>补零位数</span><input id="rename-padding" class="num" type="number" min="1" max="4" value="2"></label>
    </div>
    <label class="check-row"><input id="rename-per-country" type="checkbox"><span>每个国家/地区分别从起始序号重新计数</span></label>
    <div class="rename-help">
      <div class="rename-help-title">模板变量说明 <small>点击变量插入到模板，也可以直接输入</small></div>
      <div class="rename-var-list">
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{alias}"><code>{alias}</code><span>节点别名（原来的节点名）</span><em>例：US - zhuhai.uk 02</em></button>
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{country}"><code>{country}</code><span>国家/地区中文名</span><em>例：美国 / 中国香港</em></button>
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{code}"><code>{code}</code><span>两位国家/地区代码</span><em>例：US / HK / CN</em></button>
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{flag}"><code>{flag}</code><span>国旗表情</span><em>例：🇺🇸 / 🇭🇰</em></button>
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{seq}"><code>{seq}</code><span>序号（按补零位数补齐）</span><em>例：01 / 02</em></button>
        <button type="button" class="rename-var" data-action="insert-rename-var" data-var="{protocol}"><code>{protocol}</code><span>协议名称</span><em>例：VLESS / Hysteria2</em></button>
      </div>
      <div class="rename-examples"><b>常用组合</b>
        <button type="button" data-action="set-rename-template" data-template="{alias}-{country}-{seq}"><code>{alias}-{country}-{seq}</code><span>节点别名 + 国家 + 序号 → 例如：US - zhuhai.uk 02-美国-01</span></button>
        <button type="button" data-action="set-rename-template" data-template="{country}-{code}-{seq}"><code>{country}-{code}-{seq}</code><span>国家 + 国家代码 + 序号 → 例如：美国-US-01</span></button>
        <button type="button" data-action="set-rename-template" data-template="{flag} {code}-{seq}"><code>{flag} {code}-{seq}</code><span>国旗 + 国家代码 + 序号 → 例如：🇺🇸 US-01（默认）</span></button>
      </div>
    </div>
    <div class="rename-preview" id="rename-preview">点击「预览」查看前几个结果，再应用。</div>`,
    footer: `<button class="btn" data-action="close-modal">取消</button><button class="btn" data-action="rename-preview">${ic("eye")}预览</button><button class="btn primary" data-action="apply-rename">${ic("tag")}应用重命名</button>`,
  });
}
function readRenameOptions() {
  return {
    scope: document.getElementById("rename-scope")?.value || "visible",
    template: document.getElementById("rename-template")?.value || "{flag} {code}-{seq}",
    start: Number(document.getElementById("rename-start")?.value) || 0,
    padding: Number(document.getElementById("rename-padding")?.value) || 2,
    resetPerCountry: !!document.getElementById("rename-per-country")?.checked,
  };
}
function openUrlModal(kind) {
  const isTest = kind === "test";
  const s = ST.S.settings;
  const value = isTest ? s.testUrl || "" : s.speedTestUrl || "";
  showModal({
    type: "url",
    data: { kind },
    title: isTest ? "HTTP 延迟测试地址" : "下载测速地址",
    subtitle: isTest ? "留空可恢复内置的 generate_204 测试地址。" : "建议使用可稳定访问的 10MB 左右测试文件。",
    cls: "modal-small",
    body: `<label class="field"><span>地址</span><input id="url-input" type="url" value="${esc(value)}" placeholder="${isTest ? "留空使用内置地址" : "https://example.com/10mb.test"}"></label>
      ${isTest ? `<div class="form-row"><button class="btn small" data-action="probe-test-url">${ic("zap")}直连探测</button><span id="probe-result" class="hint"></span></div>` : ""}
      <div id="modal-error" class="form-error" hidden></div>`,
    footer: `<button class="btn" data-action="close-modal">取消</button>${isTest ? `<button class="btn" data-action="reset-test-url">恢复默认</button>` : ""}<button class="btn primary" data-action="save-url">保存地址</button>`,
  });
}
function openSubEdit(id) {
  const sub = ST.S.subscriptions.find((s) => s.id === id);
  if (!sub) return;
  showModal({
    type: "sub-edit",
    data: { id },
    title: "编辑订阅",
    subtitle: "本地导入的来源可以留空地址；在线来源需要 http:// 或 https://。",
    body: `<label class="field"><span>名称</span><input id="sub-name" type="text" value="${esc(sub.name)}"></label>
      <label class="field"><span>订阅地址</span><input id="sub-url" type="url" value="${esc(sub.url || "")}" placeholder="留空表示本地来源"></label>`,
    footer: `<button class="btn" data-action="close-modal">取消</button><button class="btn primary" data-action="save-sub-edit">保存</button>`,
  });
}

/* ------------------------------------------------------------------ context menus */
function closeMenu() {
  if (!ST.menuEl) return;
  ST.menuEl.remove();
  ST.menuEl = null;
}
function openMenuAt(x, y, items) {
  closeMenu();
  const el = document.createElement("div");
  el.className = "context-menu";
  el.innerHTML = items
    .map((item) => {
      if (item.divider) return `<div class="menu-divider"></div>`;
      const attrs = Object.entries(item.data || {})
        .map(([k, v]) => `data-${esc(k)}="${esc(v)}"`)
        .join(" ");
      return `<button class="menu-item ${item.danger ? "danger" : ""}" data-action="${esc(item.action)}" ${attrs}>${item.icon ? ic(item.icon) : ""}<span>${esc(item.label)}</span></button>`;
    })
    .join("");
  document.body.appendChild(el);
  const rect = el.getBoundingClientRect();
  const left = Math.max(8, Math.min(x, window.innerWidth - rect.width - 10));
  const top = Math.max(8, Math.min(y, window.innerHeight - rect.height - 10));
  el.style.left = `${left}px`;
  el.style.top = `${top}px`;
  ST.menuEl = el;
}
function openMoreMenu(el) {
  const r = el.getBoundingClientRect();
  openMenuAt(r.right - 220, r.bottom + 6, [
    { label: "导出订阅", icon: "download", action: "open-export" },
    { label: "批量重命名", icon: "tag", action: "open-rename", data: { scope: "visible" } },
    { divider: true },
    { label: "移除重复节点", icon: "copy", action: "ask-dedupe-all" },
    { label: "移除当前列表失败节点", icon: "trash", action: "ask-delete-failed" },
    { label: "移除低速/测速失败节点", icon: "zap", action: "ask-remove-low-speed" },
    { label: "解析国家/地区", icon: "globe", action: "resolve-countries" },
    { divider: true },
    { label: "推送选中 / 当前列表到内核", icon: "shield", action: "push-kernel" },
    { label: "清空测试结果", icon: "refresh", action: "ask-clear-results" },
    { label: "重置筛选", icon: "x", action: "reset-filters" },
  ]);
}
function openSubMenu(el, id) {
  const r = el.getBoundingClientRect();
  openMenuAt(r.right - 190, r.bottom + 6, [
    { label: "重命名 / 编辑地址", icon: "edit", action: "open-sub-edit", data: { id } },
    { label: "移除重复节点", icon: "copy", action: "ask-dedupe-sub", data: { id } },
    { divider: true },
    { label: "删除订阅", icon: "trash", action: "ask-delete-sub", data: { id }, danger: true },
  ]);
}
function openNodeMenu(x, y, id) {
  const n = ST.nodes.find((x0) => x0.id === id);
  if (!n) return;
  openMenuAt(x, y, [
    { label: "查看详情", icon: "eye", action: "node-detail", data: { id } },
    { label: "测试延迟", icon: "play", action: "test-node", data: { id } },
    { label: "下载测速", icon: "download", action: "speed-node", data: { id } },
    { label: "复制 URI", icon: "copy", action: "copy-uri", data: { id, uri: n.rawUri || "" } },
    { label: n.favorite ? "取消收藏" : "收藏", icon: "star", action: "toggle-favorite", data: { id } },
    { divider: true },
    { label: `删除选中节点${ST.S.selectedCount > 1 ? `（${ST.S.selectedCount}）` : ""}`, icon: "trash", action: "ask-delete-selected", danger: true },
  ]);
}

/* ------------------------------------------------------------------ refresh state */
function scheduleRefresh(force = false, delay = 50) {
  ST.refreshForce = ST.refreshForce || !!force;
  if (ST.refreshTimer) return;
  ST.refreshTimer = setTimeout(async () => {
    ST.refreshTimer = null;
    if (ST.refreshing) {
      ST.refreshAgain = true;
      return;
    }
    ST.refreshing = true;
    const forcePage = ST.refreshForce;
    ST.refreshForce = false;
    try {
      await refreshState({ forcePage });
    } catch (_) {
    } finally {
      ST.refreshing = false;
      if (ST.refreshAgain) {
        ST.refreshAgain = false;
        scheduleRefresh(false, 20);
      }
    }
  }, delay);
}
async function refreshState(opts = {}) {
  const forcePage = !!opts.forcePage;
  const st = await call("get_state", {}, { silent: true });
  ST.S = st;
  ST.homeData = null;
  ST.homeSeq++;
  applyTheme();
  consumeBanner();
  renderSidebar();
  const tab = st.activeTab || "home";
  if (ST.modal) {
    ST.modalDirty = true;
    return;
  }
  if (forcePage || tab !== ST.currentTab) {
    renderPage();
    return;
  }
  if (tab === "home") {
    renderHome();
    loadHome();
  } else if (tab === "subscriptions") {
    renderSubscriptions();
  } else if (tab === "settings") {
    if (!isFormFocused()) renderSettings();
  } else if (tab === "nodes") {
    updateNodesChrome();
    await loadNodes();
  }
}
function renderPage() {
  if (!ST.S) return;
  const tab = ST.S.activeTab || "home";
  ST.currentTab = tab;
  pageEl.className = `page tab-${tab}`;
  pageEl.scrollTop = 0;
  if (tab === "home") {
    renderHome();
    if (!ST.homeData) loadHome();
  } else if (tab === "subscriptions") {
    renderSubscriptions();
  } else if (tab === "settings") {
    renderSettings();
  } else {
    renderNodesPage();
    loadNodes({ resetScroll: true });
  }
}

/* ------------------------------------------------------------------ actions */
async function navigate(tab) {
  await call("open_tab", { tab });
  if (ST.S) ST.S.activeTab = tab;
  renderPage();
  scheduleRefresh(false, 80);
}
function resetSearchTimer() {
  if (ST.searchTimer) {
    clearTimeout(ST.searchTimer);
    ST.searchTimer = null;
  }
}
async function applyListFilter(cmd, value) {
  try {
    const r = await call(cmd, { value });
    if (ST.S && r) ST.S.filters = { ...ST.S.filters, ...r };
    updateNodesChrome();
    await loadNodes({ resetScroll: true });
  } catch (_) {}
}
async function applySelectionCommand(cmd, args = {}) {
  try {
    const r = await call(cmd, args);
    applySelection(r?.selected || []);
  } catch (_) {}
}
async function startTest(cmd, args = {}) {
  if (ST.S?.isTesting) {
    toast("正在测试中，先停止当前批次", "info");
    return;
  }
  try {
    const r = await call(cmd, args);
    if (r && r.started) {
      ST.S.isTesting = true;
      ST.S.testProgress = { total: r.total, done: 0, alive: 0, failed: 0, mode: r.mode, cancelled: false };
      renderSidebar();
      updateProgressBars();
      updateNodesChrome();
    }
    scheduleRefresh(false, 80);
  } catch (_) {}
}
function startSpeed(cmd, args = {}) {
  if (ST.S?.isTesting || ST.S?.speedTesting) {
    toast("正在测试中，先等待当前任务结束", "info");
    return;
  }
  const promise = call(cmd, args);
  if (promise && promise.catch) promise.catch(() => {});
  scheduleRefresh(false, 80);
}
async function copySelectedUrls() {
  if (!ST.S?.selectedCount) {
    toast("先选择节点；按 Ctrl+A 可全选当前筛选列表", "warning");
    return;
  }
  try {
    const r = await call("export", { format: "txt", scope: "selected" });
    const ok = await writeClipboard(r.content);
    toast(ok ? `已复制 ${fmt(r.count)} 个节点的分享链接` : "复制失败", ok ? "success" : "error");
  } catch (_) {}
}
async function importClipboard() {
  try {
    const text = await NP.readClipboard();
    if (!text || !String(text).trim()) {
      toast("剪贴板是空的", "warning");
      return;
    }
    const r = await call("import_text", { text, name: "剪贴板导入" }, { silent: true });
    await refreshState({ forcePage: false });
    toast(`已从剪贴板导入 ${fmt(r.count)} 个节点${r.skipped ? `，跳过 ${fmt(r.skipped)} 行` : ""}`, "success");
  } catch (error) {
    toast(error.message, "error");
  }
}
function askDeleteSelected() {
  const count = ST.S?.selectedCount || 0;
  if (!count) {
    toast("先选择要删除的节点", "warning");
    return;
  }
  openConfirm({
    title: "删除选中节点",
    message: `将永久删除已选的 ${fmt(count)} 个节点，订阅来源和其他节点不会受影响。此操作不可恢复。`,
    confirmLabel: "删除节点",
    danger: true,
    onConfirm: async () => {
      await call("delete_selected");
      await refreshState({ forcePage: false });
    },
  });
}
async function refreshAll(button) {
  if (!ST.S) return;
  const subs = ST.S.subscriptions.filter((s) => s.enabled && s.url);
  if (!subs.length) {
    toast("没有启用的在线订阅可刷新", "info");
    return;
  }
  if (ST.uiBusy.refreshAll) return;
  ST.uiBusy.refreshAll = true;
  const old = button?.innerHTML;
  if (button) {
    button.disabled = true;
    button.innerHTML = `${ic("refresh", "spin")}刷新中…`;
  }
  try {
    await call("refresh_all_subs");
  } catch (_) {
  } finally {
    ST.uiBusy.refreshAll = false;
    if (button && button.isConnected) {
      button.disabled = false;
      button.innerHTML = old;
    }
    await refreshState({ forcePage: false });
  }
}

async function handleAction(action, el, event) {
  const d = el?.dataset || {};
  const id = d.id || "";
  const inMenu = !!(el && el.closest(".context-menu"));
  if (ST.menuEl && !inMenu) closeMenu();
  if (inMenu) closeMenu();
  try {
    switch (action) {
      case "noop":
        break;
      case "nav":
        await navigate(d.tab || "home");
        break;
      case "theme-toggle": {
        const next = resolvedTheme() === "dark" ? "light" : "dark";
        await call("set_theme", { value: next });
        if (ST.S) ST.S.settings.themeMode = next;
        applyTheme();
        renderSidebar();
        if (ST.currentTab === "settings") renderSettings();
        break;
      }
      case "close-modal":
        closeModal();
        break;
      case "confirm-ok": {
        const fn = ST.modal?.onConfirm;
        if (!fn) break;
        const button = el;
        button.disabled = true;
        const old = button.innerHTML;
        button.innerHTML = `${ic("refresh", "spin")}处理中…`;
        closeModal();
        try {
          await fn();
        } catch (error) {
          toast(error.message, "error");
        }
        void old;
        break;
      }
      case "refresh-all":
        await refreshAll(el);
        break;
      case "open-import":
        openImport(d.tab || "url");
        break;
      case "import-tab":
        storeImportFields();
        if (ST.modal?.type === "import") openImport(d.tab, ST.modal.data);
        break;
      case "pick-import-file": {
        if (!ST.modal || ST.modal.type !== "import") break;
        const res = await NP.openFile();
        if (!res || res.canceled) break;
        let files = [];
        if (res.files) {
          const read = await NP.readFiles(res.files.map((f) => f.path));
          const errors = [];
          for (const f of read) {
            if (f.error) errors.push(`${f.name}：${f.error}`);
            else files.push({ name: f.name, content: f.content });
          }
          if (errors.length) toast(errors[0], "warning");
        } else if (typeof res.content === "string") {
          files.push({ name: res.name, content: res.content });
        } else if (res.error) {
          throw new Error(res.error);
        }
        ST.modal.data.files = files;
        const list = document.getElementById("import-file-list");
        if (list) list.innerHTML = importFileListHtml(files);
        break;
      }
      case "remove-import-file": {
        const index = Number(d.index);
        if (ST.modal?.type === "import" && ST.modal.data.files) {
          ST.modal.data.files.splice(index, 1);
          const list = document.getElementById("import-file-list");
          if (list) list.innerHTML = importFileListHtml(ST.modal.data.files);
        }
        break;
      }
      case "do-import":
        await submitImport(el);
        break;
      case "open-export":
        openExport("all");
        break;
      case "open-export-selected":
        if (!ST.S?.selectedCount) {
          toast("先选择要导出的节点", "warning");
          break;
        }
        openExport("selected");
        break;
      case "export-format":
        if (ST.modal?.type === "export") openExport(ST.modal.data.scope, { ...ST.modal.data, format: d.format });
        break;
      case "export-scope":
        if (ST.modal?.type === "export") openExport(d.scope, { ...ST.modal.data, scope: d.scope });
        break;
      case "export-preset":
        if (ST.modal?.type === "export") openExport(ST.modal.data.scope, { ...ST.modal.data, preset: d.preset });
        break;
      case "do-export-file":
        await doExport(el, false);
        break;
      case "do-export-copy":
        await doExport(el, true);
        break;
      case "open-lan":
        openLan();
        break;
      case "toggle-lan": {
        const value = !(ST.S?.lan?.enabled);
        await call("set_lan_enabled", { value });
        await refreshState({ forcePage: false });
        if (ST.modal?.type === "lan") openLan();
        break;
      }
      case "insert-rename-var": {
        const input = document.getElementById("rename-template");
        if (!input) break;
        const token = d.var || "";
        const start = typeof input.selectionStart === "number" ? input.selectionStart : input.value.length;
        const end = typeof input.selectionEnd === "number" ? input.selectionEnd : input.value.length;
        input.value = input.value.slice(0, start) + token + input.value.slice(end);
        input.focus();
        input.setSelectionRange(start + token.length, start + token.length);
        break;
      }
      case "set-rename-template": {
        const input = document.getElementById("rename-template");
        if (!input) break;
        input.value = d.template || "";
        input.focus();
        break;
      }
      case "apply-lan-port": {
        const port = Number(document.getElementById("lan-port")?.value);
        await call("set_lan_port", { value: port });
        await refreshState({ forcePage: false });
        if (ST.modal?.type === "lan") openLan();
        toast("端口已更新", "success");
        break;
      }
      case "copy":
        await copyText(d.copy || "");
        break;
      case "open-downloader":
        openDownloader();
        break;
      case "run-download-probe": {
        const inp = document.getElementById("dl-url");
        const url = inp?.value?.trim() || "";
        const box = document.getElementById("dl-result");
        const btn = el;
        const oldHtml = btn?.innerHTML;
        if (!/^https?:\/\//i.test(url)) { if (box) box.innerHTML = `<div class="form-error">请输入 http(s):// 开头的订阅地址</div>`; break; }
        if (btn) { btn.disabled = true; btn.innerHTML = `${ic("refresh", "spin")}下载并解析中…`; }
        if (box) box.innerHTML = `<div class="empty-inline">正在下载并解析…（最多 45 秒）</div>`;
        try {
          const r = await call("probe_subscription", { url }, { silent: true });
          if (!r || !r.ok) {
            if (box) box.innerHTML = `<div class="form-error"><b>${r && r.stage === "download" ? "① 下载失败" : "② 解析失败"}</b>（${fmt(r?.elapsedMs || 0)} ms）<br>${esc(r?.error || "未知错误")}${r?.bytes ? `<br>已下载 ${bytesLabel(r.bytes)}，但未能解析出节点` : ""}</div>`;
          } else if (box) {
            box.innerHTML = `<div class="lan-status on"><span class="engine-dot"></span><div><b>下载 + 解析成功</b><small>下载 ${bytesLabel(r.bytes)} · 用时 ${fmt(r.elapsedMs)} ms${r.via ? ` · 链路 ${esc(r.via)}` : ""} · 格式 ${esc(r.format || "未知")} · 解析 ${fmt(r.nodes)} 个节点${r.skipped ? ` · 跳过 ${fmt(r.skipped)} 行` : ""}</small></div></div>
              ${r.warnings && r.warnings.length ? `<div class="hint">警告：${esc(String(r.warnings.join("；")).slice(0, 300))}</div>` : ""}
              ${r.sample && r.sample.length ? `<div class="lan-url-row"><div><small>样例节点</small><code>${esc(r.sample.join(" | ").slice(0, 300))}</code></div></div>` : ""}
              ${r.savedPath ? `<div class="lan-url-row"><div><small>已保存到</small><code>${esc(r.savedPath)}</code></div><button class="icon-btn bordered" data-action="copy" data-copy="${esc(r.savedPath)}" title="复制路径">${ic("copy")}</button></div>` : ""}`;
          }
        } catch (e) {
          if (box) box.innerHTML = `<div class="form-error">探测失败：${esc(e.message || String(e))}</div>`;
        } finally {
          if (btn && btn.isConnected) { btn.disabled = false; btn.innerHTML = oldHtml; }
        }
        break;
      }
      case "open-rename":
        openRename(d.scope || "visible");
        break;
      case "open-rename-selected":
        openRename("selected");
        break;
      case "rename-preview": {
        const opt = readRenameOptions();
        const list = await call("preview_rename", { scope: opt.scope, options: opt }, { silent: true });
        const box = document.getElementById("rename-preview");
        if (box) {
          box.innerHTML = `<div class="preview-head">共 ${fmt(list.length)} 个节点，预览前 ${Math.min(6, list.length)} 个：</div>${list
            .slice(0, 6)
            .map((x) => `<div class="preview-row"><span>${esc(x.oldName)}</span>${ic("chevron")}<b>${esc(x.name)}</b></div>`)
            .join("")}`;
        }
        break;
      }
      case "apply-rename": {
        const opt = readRenameOptions();
        const r = await call("rename_nodes", opt);
        closeModal();
        await refreshState({ forcePage: false });
        toast(`已重命名 ${fmt(r.changed || 0)} 个节点`, "success");
        break;
      }
      case "open-convert-lan":
        openConvertLan();
        break;
      case "toggle-convert-lan": {
        const value = !(ST.S?.convertLan?.enabled);
        await call("set_convert_lan_enabled", { value });
        await refreshState({ forcePage: false });
        if (ST.modal?.type === "convert") openConvertLan();
        toast(value ? "局域网转换订阅已开启" : "已关闭局域网转换订阅", "success");
        break;
      }
      case "apply-convert-modal-port": {
        const port = Number(document.getElementById("convert-modal-port")?.value);
        await call("set_convert_lan_port", { value: port });
        await refreshState({ forcePage: false });
        if (ST.modal?.type === "convert") openConvertLan();
        toast("转换服务端口已更新", "success");
        break;
      }
      case "convert-target": {
        const ta = document.getElementById("convert-src-url");
        if (ta) ST.convertSrcDraft = ta.value;
        ST.convertTarget = d.target || "clash";
        openConvertLan();
        break;
      }
      case "run-convert": {
        const c = ST.S?.convertLan;
        const h = c?.hosts?.[0];
        const ta = document.getElementById("convert-src-url");
        const errBox = document.getElementById("convert-src-err");
        const resultBox = document.getElementById("convert-result");
        if (!c?.enabled || !h) { toast("请先开启转换服务", "warning"); break; }
        if (errBox) { errBox.hidden = true; errBox.textContent = ""; }
        const src = ta?.value?.trim() || "";
        ST.convertSrcDraft = src;
        const lines = src.split(/\n+/).map((x) => x.trim()).filter(Boolean);
        const bad = lines.find((u) => !/^https?:\/\//i.test(u));
        if (!lines.length || bad) {
          if (errBox) { errBox.hidden = false; errBox.textContent = lines.length ? `这行不是 http(s) 订阅链接：${bad}` : "请先在「订阅链接」里粘贴 http(s):// 开头的订阅地址"; }
          ta?.focus();
          break;
        }
        const target = ST.convertTarget || "clash";
        const cfgSel = document.getElementById("convert-config");
        const pfxInput = document.getElementById("convert-prefix");
        const cfg = cfgSel?.value || "default";
        const pfx = pfxInput?.value || "";
        ST.convertConfig = cfg;
        ST.convertPrefix = pfx;
        const url = buildConvertUrl(c, h, target, lines.join("\n"), cfg, pfx);
        const btn = el;
        const oldHtml = btn?.innerHTML;
        if (btn) { btn.disabled = true; btn.innerHTML = `${ic("refresh", "spin")}转换中…`; }
        if (resultBox) resultBox.innerHTML = `<div class="empty-inline">正在转换…（首次需要拉取订阅，约 10–20 秒）</div>`;
        try {
          const got = await NP.httpGet(url);
          const text = String(got?.body || "");
          if (!got || !got.ok) {
            const msg = (text ? text.split("\n").slice(0, 4).join(" ") : (got?.error || "请求失败")).slice(0, 300) || `HTTP ${got?.status || "?"}`;
            throw new Error(msg.replace(/^#\s*/, ""));
          }
          let nodes = 0;
          if (target === "clash") {
            const pm = text.match(/(?:^|\n)proxies:\n([\s\S]*?)(?:\n[a-z][a-z0-9-]*:|$)/);
            nodes = pm ? (pm[1].match(/^\s+- name:/gm) || []).length : (text.match(/^\s+- name:/gm) || []).length;
          } else if (target === "singbox") { try { const j = JSON.parse(text); nodes = (j.outbounds || []).filter((o) => !["selector", "urltest", "direct", "block", "dns"].includes(o.type)).length; } catch (_) {} }
          else nodes = (text.match(/^(vless|vmess|trojan|ss|ssr|hysteria|hysteria2|tuic|anytls):\/\//gm) || []).length || 0;
          ST.convertResult = { text, target, url, nodes };
          const size = bytesLabel(new Blob([text]).size);
          const preview = text.slice(0, 900);
          const label = (CONVERT_TARGETS.find((x) => x[0] === target) || ["", target])[1];
          const cfgLabel = cfg === "list" ? "仅节点列表" : ((CONVERT_CONFIGS.find((x) => x[0] === cfg) || ["", cfg])[1]);
          if (resultBox) resultBox.innerHTML = `<div class="lan-status on"><span class="engine-dot"></span><div><b>转换成功 · ${esc(label)} · ${esc(cfgLabel)}${nodes ? ` · ${fmt(nodes)} 个节点` : ""} · ${size}</b><small>配置已就绪：复制、保存为文件，或把下面的转换地址填进客户端</small></div></div>
            <div class="lan-url-row"><div><small>转换地址（可直接填进 Clash / sing-box 客户端的订阅）</small><code>${esc(url)}</code></div><button class="icon-btn bordered" data-action="copy" data-copy="${esc(url)}" title="复制地址">${ic("copy")}</button><button class="btn tiny" data-action="open-convert-result" data-url="${esc(url)}">浏览器打开</button></div>
            <div class="update-actions"><button class="btn small primary" data-action="copy-convert-result">${ic("copy")}复制配置</button><button class="btn small" data-action="save-convert-result">${ic("download")}保存为文件</button></div>
            <pre class="convert-preview">${esc(preview)}${text.length > preview.length ? "\n…" : ""}</pre>`;
          resultBox?.scrollIntoView({ block: "nearest" });
        } catch (error) {
          if (resultBox) resultBox.innerHTML = `<div class="form-error">转换失败：${esc(error.message || String(error))}</div>`;
        } finally {
          if (btn && btn.isConnected) { btn.disabled = false; btn.innerHTML = oldHtml; }
        }
        break;
      }
      case "copy-convert-result": {
        const r = ST.convertResult;
        if (!r?.text) { toast("还没有转换结果", "warning"); break; }
        await copyText(r.text, `已复制转换后的配置（${bytesLabel(new Blob([r.text]).size)}）`);
        break;
      }
      case "save-convert-result": {
        const r = ST.convertResult;
        if (!r?.text) { toast("还没有转换结果", "warning"); break; }
        const ext = { clash: "yaml", singbox: "json", v2ray: "txt", shadowrocket: "conf", surge: "conf", quanx: "conf", surfboard: "conf" }[r.target] || "txt";
        const saved = await NP.saveFile(`nodepulse-${r.target}-${Date.now()}.${ext}`, r.text);
        if (saved?.canceled) break;
        if (saved?.error) { toast("保存失败：" + saved.error, "error"); break; }
        toast(`已保存到 ${saved?.path || "文件"}`, "success");
        break;
      }
      case "open-convert-result": {
        if (!/^https?:\/\//i.test(d.url || "")) break;
        await NP.openExternal(d.url);
        break;
      }
      case "apply-convert-port": {
        const port = Number(document.getElementById("convert-port")?.value);
        await call("set_convert_lan_port", { value: port });
        await refreshState({ forcePage: true });
        toast("转换服务端口已更新", "success");
        break;
      }
      case "open-convert-web": {
        const h = ST.S?.convertLan?.hosts?.[0];
        if (!h) { toast("请先开启局域网转换服务", "warning"); break; }
        const web = h.web || (h.baseUrl + "/?token=" + encodeURIComponent(ST.S.convertLan.token || ""));
        await NP.openExternal(web);
        break;
      }
      case "open-convert-panel": {
        const h = ST.S?.convertLan?.hosts?.[0];
        if (!h) { toast("请先开启局域网转换服务", "warning"); break; }
        await NP.openExternal(h.panel);
        break;
      }
      case "open-extended-panel": {
        const u = ST.S?.convertLan?.extended?.panel;
        if (!u) { toast("Extended 模块当前未运行", "warning"); break; }
        await NP.openExternal(u);
        break;
      }
      case "check-module": {
        const id = d.id;
        try { const r = await call("check_module_update", { id }, { silent: true }); ST.moduleCheck[id] = r; if (ST.modules) { const i = ST.modules.findIndex(x=>x.id===id); if (i>=0) ST.modules[i] = Object.assign({}, ST.modules[i], r); } const box = document.getElementById("modules-list"); if (box) box.innerHTML = modulesHtml(); toast(r.message || "检查完成", "info"); }
        catch (e) { ST.moduleCheck[id] = { error: e.message }; const box = document.getElementById("modules-list"); if (box) box.innerHTML = modulesHtml(); toast(e.message, "error"); }
        break;
      }
      case "update-module": {
        const id = d.id;
        ST.moduleCheck[id] = { message: "正在下载并安装模块…" };
        const box = document.getElementById("modules-list"); if (box) box.innerHTML = modulesHtml();
        try { const r = await call("update_module", { id }, { silent: true }); ST.moduleCheck[id] = { message: r.message }; await loadModulesUI(); toast(r.message, "success"); }
        catch (e) { ST.moduleCheck[id] = { error: e.message }; const box = document.getElementById("modules-list"); if (box) box.innerHTML = modulesHtml(); toast(e.message, "error"); }
        break;
      }
      case "open-update-repo": {
        const repo = (ST.S?.settings?.updateRepo || "nilvox/NodePulse").replace(/^https?:\/\/github\.com\//i, "").replace(/^https?:\/\/api\.github\.com\/repos\//i, "").replace(/\/+$/, "");
        if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo)) { toast("仓库地址无效", "error"); break; }
        await NP.openExternal("https://github.com/" + repo);
        toast("已在浏览器打开仓库", "success");
        break;
      }
      case "check-update": {
        ST.update.status = "正在检查更新…"; ST.update.checked = false;
        renderSettings();
        try {
          const r = await call("check_update", {}, { silent: true });
          ST.update = { status: r.message || "检查完成", checked: true, hasUpdate: !!r.hasUpdate, downloadUrl: r.downloadUrl || "", pageUrl: r.pageUrl || "", notes: r.notes || "" };
          renderSettings();
          if (r.hasUpdate) toast(`发现新版本 v${r.latest}`, "success"); else toast(r.message || "已是最新版本", "info");
        } catch (error) {
          ST.update.status = "检查失败：" + error.message; ST.update.hasUpdate = false; ST.update.downloadUrl = ""; ST.update.pageUrl = ""; ST.update.notes = "";
          renderSettings();
          toast(error.message, "error");
        }
        break;
      }
      case "download-update": {
        const url = ST.update.downloadUrl || ST.update.pageUrl;
        if (!url) { toast("未找到下载地址，请先检查更新或配置更新源", "warning"); break; }
        if (!/^https?:\/\//i.test(url)) { toast("下载地址无效", "error"); break; }
        await NP.openExternal(url);
        toast("已在新窗口打开下载链接", "success");
        break;
      }
      case "open-url-modal":
        openUrlModal(d.kind || "test");
        break;
      case "probe-test-url": {
        const url = document.getElementById("url-input")?.value?.trim();
        const box = document.getElementById("probe-result");
        if (box) box.textContent = "直连探测中…";
        const r = await call("probe_test_url", { url }, { silent: true });
        if (box) {
          box.textContent = r.ok ? `可访问 · HTTP ${r.status} · ${r.latencyMs} ms` : `失败 · ${r.detail} · ${r.latencyMs} ms`;
          box.className = `hint ${r.ok ? "tone-good" : "tone-bad"}`;
        }
        break;
      }
      case "save-url": {
        const url = document.getElementById("url-input")?.value?.trim() || "";
        const kind = ST.modal?.data?.kind || d.kind || "test";
        if (kind === "speed") await call("set_speed_url", { value: url });
        else await call("set_test_url", { value: url || null });
        closeModal();
        await refreshState({ forcePage: false });
        toast("地址已保存", "success");
        break;
      }
      case "reset-test-url":
        await call("reset_test_url");
        closeModal();
        await refreshState({ forcePage: false });
        toast("已恢复默认测试地址", "info");
        break;
      case "open-sub-edit":
        openSubEdit(id);
        break;
      case "save-sub-edit": {
        const name = document.getElementById("sub-name")?.value?.trim();
        const url = document.getElementById("sub-url")?.value?.trim() || "";
        const subId = ST.modal?.data?.id || d.id;
        if (!name) throw new Error("订阅名称不能为空");
        if (url && !/^https?:\/\//i.test(url)) throw new Error("订阅地址需以 http:// 或 https:// 开头");
        await call("edit_sub", { id: subId, name, url });
        closeModal();
        await refreshState({ forcePage: false });
        break;
      }
      case "toggle-setting": {
        const key = d.key;
        const next = !ST.S.settings[key];
        if (key === "onlyEnabledSubs") await call("set_only_enabled", { value: next });
        else if (key === "autoRemoveFailed") await call("set_auto_remove_failed", { value: next });
        else if (key === "resolveCountries") {
          await call("set_countries", { value: next });
          if (next) call("resolve_countries").catch(() => {});
        }
        else if (key === "dedupeOnImport") await call("set_dedupe_on_import", { value: next });
        scheduleRefresh(false, 20);
        break;
      }
      case "start-test":
        if (ST.S.isTesting) await handleAction("cancel-tests", el, event);
        else await startTest("test_visible");
        break;
      case "test-all":
        await startTest("test_all");
        break;
      case "test-visible":
        await startTest("test_visible");
        break;
      case "test-selected":
        if (!ST.S.selectedCount) {
          toast("先选择要测试的节点", "warning");
          break;
        }
        await startTest("test_selected");
        break;
      case "test-node":
        await startTest("test_node", { id });
        break;
      case "test-sub":
        await startTest("test_sub", { id });
        break;
      case "cancel-tests":
        await call("cancel_tests");
        break;
      case "speed-selected": {
        const count = ST.S.selectedCount || 0;
        if (!count) {
          toast("先选择要测速的节点", "warning");
          break;
        }
        if (count > 30) {
          openConfirm({
            title: "批量下载测速",
            message: `将对已选的 ${fmt(count)} 个节点逐个下载测速，节点较多时可能耗时较长。继续吗？`,
            confirmLabel: "开始测速",
            onConfirm: async () => startSpeed("speed_test_selected"),
          });
        } else {
          startSpeed("speed_test_selected");
        }
        break;
      }
      case "speed-node":
        startSpeed("speed_test_node", { id });
        break;
      case "cancel-speed":
        await call("cancel_speed");
        break;
      case "toggle-select":
        await applySelectionCommand("toggle_selection", { id });
        break;
      case "toggle-select-all":
        if (ST.nodes.length && ST.nodes.every((n) => n.selected)) {
          await applySelectionCommand("clear_selection");
        } else {
          await applySelectionCommand("select_all_visible");
        }
        break;
      case "copy-selected":
        await copySelectedUrls();
        break;
      case "ask-delete-selected":
        askDeleteSelected();
        break;
      case "open-more-menu":
        openMoreMenu(el);
        break;
      case "sub-menu":
        openSubMenu(el, id);
        break;
      case "open-sub":
        await call("open_sub", { id });
        await refreshState({ forcePage: true });
        break;
      case "clear-sub-filter":
        await call("set_sub_filter", { value: null });
        await refreshState({ forcePage: false });
        break;
      case "toggle-sort-order": {
        const order = ST.S.filters.order === "asc" ? "desc" : "asc";
        await applyListFilter("set_sort_order", order);
        break;
      }
      case "reset-filters":
        await call("clear_filters");
        await call("set_search", { value: "" });
        await refreshState({ forcePage: true });
        break;
      case "toggle-sub": {
        const sub = ST.S.subscriptions.find((s) => s.id === id);
        if (!sub) break;
        await call("set_enabled", { id, value: !sub.enabled });
        await refreshState({ forcePage: false });
        break;
      }
      case "refresh-sub": {
        if (ST.busyRefresh.has(id)) break;
        ST.busyRefresh.add(id);
        const old = el.innerHTML;
        el.disabled = true;
        el.innerHTML = `${ic("refresh", "spin")}刷新中`;
        try {
          await call("refresh_sub", { id });
        } catch (_) {
        } finally {
          ST.busyRefresh.delete(id);
          if (el.isConnected) {
            el.disabled = false;
            el.innerHTML = old;
          }
          await refreshState({ forcePage: false });
        }
        break;
      }
      case "node-detail":
        await openNodeDetail(id);
        break;
      case "toggle-favorite":
        await call("favorite", { id });
        scheduleRefresh(false, 20);
        break;
      case "save-alias": {
        const name = document.getElementById("detail-alias")?.value?.trim();
        if (!name) throw new Error("别名不能为空");
        await call("rename_node", { id, name });
        const raw = await call("node_raw", { id });
        openDetailModal(raw);
        toast("别名已保存", "success");
        scheduleRefresh(false, 20);
        break;
      }
      case "copy-uri": {
        let uri = d.uri || "";
        if (!uri) {
          const raw = await call("node_raw", { id });
          uri = raw.generatedUri || "";
        }
        await copyText(uri, "已复制节点 URI");
        break;
      }
      case "copy-node-info": {
        const raw = await call("node_raw", { id });
        const text = [
          `名称：${raw.name}`,
          `类型：${protocolText(raw)}`,
          `地址：${raw.host}:${raw.port}`,
          `加密：${raw.cipher || "—"}`,
          `传输：${raw.transport || "—"}`,
          `订阅：${raw.subscriptionName || subName(raw.subscriptionId)}`,
          `状态：${statusInfo(raw).label}${raw.latencyMs != null ? ` / ${raw.latencyMs} ms` : ""}`,
          `峰值速度：${speedText(raw) || "—"}`,
        ].join("\n");
        await copyText(text, "已复制节点信息");
        break;
      }
      case "detail-favorite":
        await call("favorite", { id });
        openDetailModal(await call("node_raw", { id }));
        scheduleRefresh(false, 20);
        break;
      case "detail-test":
        closeModal();
        await startTest("test_node", { id });
        break;
      case "detail-speed":
        closeModal();
        startSpeed("speed_test_node", { id });
        break;
      case "ask-delete-sub": {
        const sub = ST.S.subscriptions.find((s) => s.id === id);
        if (!sub) break;
        openConfirm({
          title: "删除订阅",
          message: `将删除订阅「${sub.name}」及其 ${fmt(sub.count)} 个节点。此操作不可恢复，订阅来源和节点都会被移除。`,
          confirmLabel: "删除订阅",
          danger: true,
          onConfirm: async () => {
            await call("delete_sub", { id });
            await refreshState({ forcePage: false });
          },
        });
        break;
      }
      case "ask-dedupe-sub":
        openConfirm({
          title: "移除重复节点",
          message: "将在这个订阅内移除重复节点（相同协议、地址、端口和凭据），此操作不可恢复。",
          confirmLabel: "移除重复",
          onConfirm: async () => {
            await call("dedupe_sub", { id });
            await refreshState({ forcePage: false });
          },
        });
        break;
      case "ask-dedupe-all":
        openConfirm({
          title: "移除重复节点",
          message: "将在全部节点中移除重复项，此操作不可恢复。",
          confirmLabel: "移除重复",
          onConfirm: async () => {
            await call("dedupe_all");
            await refreshState({ forcePage: false });
          },
        });
        break;
      case "ask-delete-failed":
        openConfirm({
          title: "移除失败节点",
          message: "将移除当前筛选范围内的失败节点。未测试节点会保留，此操作不可恢复。",
          confirmLabel: "移除失败节点",
          danger: true,
          onConfirm: async () => {
            await call("delete_failed", { visibleOnly: true });
            await refreshState({ forcePage: false });
          },
        });
        break;
      case "ask-remove-low-speed":
        openConfirm({
          title: "移除低速节点",
          message: `将移除峰值速度低于 ${ST.S.settings.lowSpeedMBps} MB/s 或测速失败的已测速节点，未测速节点会保留。此操作不可恢复。`,
          confirmLabel: "移除低速节点",
          danger: true,
          onConfirm: async () => {
            await call("remove_low_speed", { threshold: ST.S.settings.lowSpeedMBps });
            await refreshState({ forcePage: false });
          },
        });
        break;
      case "resolve-countries": {
        await call("resolve_countries");
        scheduleRefresh(false, 80);
        break;
      }
      case "cancel-country":
        await call("cancel_country");
        break;
      case "ask-clear-results":
        openConfirm({
          title: "清空测试结果",
          message: "将清空全部节点的延迟、速度、状态和失败原因；订阅、别名和收藏保留。此操作不可恢复。",
          confirmLabel: "清空测试结果",
          danger: true,
          onConfirm: async () => {
            await call("clear_results");
            await refreshState({ forcePage: false });
          },
        });
        break;
      case "push-kernel": {
        if (ST.uiBusy.kernel) break;
        ST.uiBusy.kernel = true;
        try {
          await call("push_to_kernel");
          await refreshState({ forcePage: false });
        } finally {
          ST.uiBusy.kernel = false;
        }
        break;
      }
      default:
        if (action) toast("未知操作：" + action, "error");
    }
  } catch (error) {
    toast(error.message || String(error), "error");
  }
}

/* ------------------------------------------------------------------ events */
async function onSettingChange(el) {
  const key = el.dataset.setting;
  if (!key || !ST.S) return;
  const value = el.type === "checkbox" ? el.checked : el.value;
  try {
    if (key === "mode") await call("set_mode", { value });
    else if (key === "concurrency") await call("set_concurrency", { value: Number(value) });
    else if (key === "timeout") await call("set_timeout", { value: Number(value) });
    else if (key === "rate") await call("set_rate", { value: Number(value) });
    else if (key === "limit") await call("set_limit", { value: Number(value) });
    else if (key === "speedTimeout") await call("set_speed_timeout", { value: Number(value) });
    else if (key === "speedConcurrency") await call("set_speed_concurrency", { value: Number(value) });
    else if (key === "lowSpeed") await call("set_low_speed", { value: Number(value) });
    else if (key === "theme") await call("set_theme", { value });
    scheduleRefresh(false, 30);
  } catch (_) {
    scheduleRefresh(false, 30);
  }
}
async function onListFilterChange(el) {
  const kind = el.dataset.filter;
  const value = el.value;
  if (kind === "status") await applyListFilter("set_filter", value || "all");
  else if (kind === "protocol") await applyListFilter("set_protocol", value || "all");
  else if (kind === "sort") await applyListFilter("set_sort", value || "default");
}

function isEditableTarget(target) {
  if (!target) return false;
  if (target.isContentEditable) return true;
  return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}
function isFileDrag(event) {
  return Array.from(event.dataTransfer?.types || []).includes("Files");
}
let dropOverlayEl = null;
function showDropOverlay(show) {
  if (show) {
    if (!dropOverlayEl) {
      dropOverlayEl = document.createElement("div");
      dropOverlayEl.id = "drop-overlay";
      dropOverlayEl.innerHTML = `<div class="drop-overlay-card">${ic("folder")}<b>松开鼠标导入订阅 / 节点文件</b><span>支持 YAML、JSON、TXT、CONF，可一次拖入多个</span></div>`;
      document.body.appendChild(dropOverlayEl);
    }
    requestAnimationFrame(() => dropOverlayEl?.classList.add("show"));
  } else if (dropOverlayEl) {
    dropOverlayEl.remove();
    dropOverlayEl = null;
  }
}
async function importDroppedFiles(fileList) {
  const files = Array.from(fileList || []);
  if (!files.length) return;
  let ok = 0;
  let total = 0;
  let skipped = 0;
  const errors = [];
  for (const file of files) {
    try {
      if (file.size > 50 * 1024 * 1024) throw new Error("文件超过 50MB");
      const text = await file.text();
      if (!text.trim()) throw new Error("文件为空");
      const r = await call("import_text", { text, name: file.name.replace(/\.[^.]+$/, "") || "拖入文件" }, { silent: true });
      ok++;
      total += r.count || 0;
      skipped += Number(r.skipped || 0);
    } catch (error) {
      errors.push(`${file.name}：${error.message}`);
    }
  }
  if (ST.modal) closeModal();
  await refreshState({ forcePage: false });
  if (ok) {
    toast(`已导入 ${ok} 个文件，共 ${fmt(total)} 个节点${skipped ? `，跳过 ${fmt(skipped)} 行` : ""}${errors.length ? `；${errors.length} 个失败` : ""}`, errors.length ? "warning" : "success");
  } else {
    toast(errors[0] || "没有可导入的文件", "error");
  }
}

function bindEvents() {
  document.addEventListener("click", async (event) => {
    const actionEl = event.target.closest("[data-action]");
    if (!actionEl) {
      if (ST.menuEl && !event.target.closest(".context-menu")) closeMenu();
      return;
    }
    const action = actionEl.dataset.action;
    if (actionEl.disabled) return;
    if (actionEl.tagName === "A") event.preventDefault();
    await handleAction(action, actionEl, event);
  });

  document.addEventListener("change", async (event) => {
    const el = event.target;
    if (el.matches("[data-setting]")) {
      await onSettingChange(el);
    } else if (el.matches("[data-filter]")) {
      await onListFilterChange(el);
    }
  });

  document.addEventListener("input", (event) => {
    const el = event.target;
    if (el.id !== "node-search") return;
    const value = el.value;
    resetSearchTimer();
    ST.searchTimer = setTimeout(async () => {
      ST.searchTimer = null;
      try {
        const r = await call("set_search", { value });
        if (ST.S) ST.S.filters = { ...ST.S.filters, ...r };
        await loadNodes({ resetScroll: true });
        updateNodesChrome();
      } catch (_) {}
    }, 180);
  });

  document.addEventListener("contextmenu", async (event) => {
    const card = event.target.closest(".node-card");
    if (!card) return;
    event.preventDefault();
    const id = card.dataset.nodeId;
    if (!id) return;
    const n = ST.nodes.find((x) => x.id === id);
    if (n && !n.selected) {
      await applySelectionCommand("select", { ids: [id], mode: "set" });
    }
    openNodeMenu(event.clientX, event.clientY, id);
  });

  document.addEventListener("keydown", async (event) => {
    const key = String(event.key || "").toLowerCase();
    const mod = event.ctrlKey || event.metaKey;
    if (key === "escape") {
      if (ST.menuEl) closeMenu();
      else if (ST.modal) closeModal();
      return;
    }
    if (isEditableTarget(event.target)) return;
    if (!ST.S) return;
    if (event.target.classList?.contains("node-body") && (key === "enter" || key === " ")) {
      event.preventDefault();
      await openNodeDetail(event.target.dataset.id || "");
      return;
    }
    if (mod && key === "f") {
      event.preventDefault();
      if (ST.currentTab !== "nodes") await navigate("nodes");
      setTimeout(() => document.getElementById("node-search")?.focus(), 60);
      return;
    }
    if (ST.currentTab !== "nodes") return;
    if (mod && key === "a") {
      event.preventDefault();
      await applySelectionCommand("select_all_visible");
    } else if (mod && key === "c") {
      if (String(window.getSelection?.() || "")) return;
      event.preventDefault();
      await copySelectedUrls();
    } else if (mod && key === "v") {
      event.preventDefault();
      await importClipboard();
    } else if (mod && key === "r") {
      event.preventDefault();
      if (ST.S.selectedCount) await startTest("test_selected");
      else await startTest("test_visible");
    } else if (mod && key === "t") {
      event.preventDefault();
      await handleAction("speed-selected", document.body, event);
    } else if (mod && key === "s") {
      event.preventDefault();
      await call("save_config");
      toast("配置已保存", "success");
    } else if (key === "delete") {
      event.preventDefault();
      askDeleteSelected();
    }
  });

  let dragDepth = 0;
  let dragLeaveTimer = null;
  window.addEventListener("dragenter", (event) => {
    if (!isFileDrag(event)) return;
    event.preventDefault();
    dragDepth++;
    showDropOverlay(true);
  });
  window.addEventListener("dragover", (event) => {
    if (!isFileDrag(event)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
  });
  window.addEventListener("dragleave", (event) => {
    if (!isFileDrag(event)) return;
    dragDepth = Math.max(0, dragDepth - 1);
    clearTimeout(dragLeaveTimer);
    dragLeaveTimer = setTimeout(() => {
      const inside = event.clientX > 0 && event.clientY > 0 && event.clientX < window.innerWidth && event.clientY < window.innerHeight;
      if (dragDepth <= 0 || !inside) {
        dragDepth = 0;
        showDropOverlay(false);
      }
    }, 60);
  });
  window.addEventListener("drop", async (event) => {
    if (!isFileDrag(event)) return;
    event.preventDefault();
    dragDepth = 0;
    showDropOverlay(false);
    await importDroppedFiles(event.dataTransfer.files);
  });

  window.addEventListener("resize", () => {
    if (ST.currentTab === "nodes") renderVirtualNodes();
  });
  window.addEventListener("scroll", () => closeMenu(), true);
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => {
    if ((ST.S?.settings?.themeMode || "system") === "system") {
      applyTheme();
      renderSidebar();
    }
  });

  NP.onChanged(() => scheduleRefresh(false, 55));
  NP.onProgress((p) => {
    if (!ST.S) return;
    const was = ST.S.isTesting;
    ST.S.isTesting = p.isTesting;
    ST.S.testProgress = p;
    updateProgressBars();
    if (was !== p.isTesting) {
      renderSidebar();
      updateNodesChrome();
    }
    if (!p.isTesting) scheduleRefresh(false, 80);
  });
  NP.onCountry((p) => {
    if (!ST.S) return;
    ST.S.countryProgress = p;
    updateProgressBars();
    if (!p) scheduleRefresh(false, 80);
  });
  NP.onSpeed((p) => {
    if (!ST.S) return;
    const was = ST.S.speedTesting;
    ST.S.speedTesting = !!p.isSpeedTesting;
    ST.S.speedProgress = p.isSpeedTesting ? p : null;
    updateProgressBars();
    if (was !== ST.S.speedTesting) {
      renderSidebar();
      updateNodesChrome();
    }
    if (!p.isSpeedTesting) scheduleRefresh(false, 80);
  });
}

function handleOpenParam(param) {
  if (!param) return;
  const value = String(param);
  if (value === "import") openImport("url");
  else if (value === "import-text") openImport("text");
  else if (value === "export") openExport("all");
  else if (value === "lan") openLan();
  else if (["home", "nodes", "subscriptions", "settings"].includes(value)) navigate(value);
}

async function init() {
  bindEvents();
  try {
    ST.S = await call("get_state");
    applyTheme();
    consumeBanner();
    renderSidebar();
    renderPage();
    const open = new URLSearchParams(location.search).get("open");
    if (open) setTimeout(() => handleOpenParam(open), 250);
  } catch (error) {
    pageEl.innerHTML = `<div class="page-inner"><div class="empty-card card"><div class="empty-icon">${ic("alert")}</div><h3>启动失败</h3><p>${esc(error.message || error)}</p></div></div>`;
  }
}

init();
