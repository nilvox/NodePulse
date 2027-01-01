# NodePulse

> 轻量、现代的 Windows 桌面代理节点管理工具：订阅导入与测速、多协议内核推送、局域网订阅分享、双引擎订阅转换。基于 Tauri 2 + Rust 构建，界面为原生前端。

当前版本：**v0.7.19**　平台：Windows 10/11 x64（WebView2）

[![Release](https://img.shields.io/badge/release-v0.7.19-blue)](https://github.com/nilvox/NodePulse/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4)](https://github.com/nilvox/NodePulse/releases/latest)
[![Built with Tauri](https://img.shields.io/badge/Tauri-2-24C8DB)](https://tauri.app/)

## ⚠️ 重要说明：NodePulse 只是一个壳

**NodePulse 本身不实现任何代理协议，也不包含协议内核实现。**它只是一个桌面外壳（壳），负责界面展示、订阅拉取与解析、节点整理与测速调度、导出、局域网分享、转换网关调度，以及内核进程的启动/停止与路由选择。

所有真正的功能与协议实现都由独立的内核与转换模块完成：

- 节点连接、协议握手、延迟测试、测速与流量转发 → **mihomo / sing-box / Xray** 内核
- 订阅格式转换与规则增强 → **subconverter-ng / SubConverter-Extended**

**如果遇到节点协议不支持、协议组合被拒绝、推送/测速失败等情况，请升级对应的内核模块**：打开「设置 → 模块管理」，检查并更新 `mihomo`、`sing-box`、`xray` 或转换模块到最新版本，再重新推送/测速。NodePulse 壳本身不会自行补齐协议实现；协议支持范围取决于你正在使用的内核版本。

---

## 下载安装

所有版本均发布在 [GitHub Releases](https://github.com/nilvox/NodePulse/releases/latest)：

| 包 | 说明 |
| --- | --- |
| `NodePulse_0.7.19_x64-setup.exe` | NSIS 安装包，按当前用户安装，内置 WebView2 引导程序 |
| `NodePulse-0.7.19-x64-portable.zip` | 免安装便携包，解压后直接运行 `NodePulse.exe` |

> 便携包已包含运行所需的协议内核、转换引擎、文档与自检清单，不包含任何用户数据、订阅或节点。

---

## 界面预览

以下截图均来自带有**合成演示数据**的独立测试数据目录（保留地址段 `203.0.113.0/24`、演示域名 `demo.example.com` 与随机演示令牌），不包含任何真实订阅、节点或用户凭据。

| 总览 | 节点管理 | 节点详情 |
| :---: | :---: | :---: |
| <img src="docs/screenshots/01-home.png" width="100%" alt="总览"> | <img src="docs/screenshots/02-nodes.png" width="100%" alt="节点管理"> | <img src="docs/screenshots/03-node-detail.png" width="100%" alt="节点详情"> |
| **订阅管理** | **添加订阅 / 导入节点** | **导出订阅** |
| <img src="docs/screenshots/04-subscriptions.png" width="100%" alt="订阅管理"> | <img src="docs/screenshots/05-import.png" width="100%" alt="添加订阅"> | <img src="docs/screenshots/06-export.png" width="100%" alt="导出订阅"> |
| **局域网分享（局域网订阅）** | **HTTP 延迟 / 下载测速地址** | **局域网转换订阅（双引擎网关）** |
| <img src="docs/screenshots/07-lan-share.png" width="100%" alt="局域网分享"> | <img src="docs/screenshots/08-settings-urls.png" width="100%" alt="测速与下载地址"> | <img src="docs/screenshots/09-settings-convert.png" width="100%" alt="局域网转换订阅"> |
| **模块管理** | **设置总览** | |
| <img src="docs/screenshots/10-settings-modules.png" width="100%" alt="模块管理"> | <img src="docs/screenshots/11-settings-general.png" width="100%" alt="设置总览"> | |

## 功能特性

- **订阅拉取遵循系统代理**：拉取订阅时自动读取 Windows 系统代理（HKCU Internet Settings 的 ProxyEnable/ProxyServer）与环境变量 HTTPS_PROXY / ALL_PROXY；系统代理开启时走代理，未开启时直连，表现与浏览器一致，无需手动填写代理。针对 GitHub Pages 订阅源，在无可用系统代理时会自动回退 jsDelivr CDN 镜像加速。
- **订阅导入与解析**：支持 URI 列表、Base64 订阅、Clash YAML、sing-box JSON；支持 URL 导入、文本粘贴、本地文件/拖放导入，自动去重、识别协议与国家/地区。
- **节点管理与测速**：延迟测试（TCP / TLS / HTTP / QUIC / UDP）、下载测速（经代理）、收藏、搜索/筛选/排序、批量重命名、批量清理失败或低速节点；节点列表采用虚拟滚动，可流畅处理万级节点。
- **测速失败自动清理**：批量下载测速结束后，若开启「测完自动删除不可用节点」，会自动移除本批次中测速失败的节点；手动「移除低速/测速失败节点」「移除当前列表失败节点」也会清理测速失败节点。单节点测速与手动取消的批次不会删除。
- **多格式导出**：URI 列表、Base64、Clash（精简规则 / 完整 ACL4SSR）、sing-box TUN、sing-box Mixed。
- **多内核推送**：按协议把节点分配给本机独立内核，同时启动多个代理会话：
  - **mihomo**：混合入站端口 `kernelPort`（默认 `7890`）
  - **sing-box**：混合入站端口 `kernelPort + 1`（默认 `7891`）
  - **Xray**：HTTP 入站端口 `kernelPort + 2`（默认 `7892`）
  - 返回 `kernels` 列表，可随时通过 `get_kernel` 查看状态、`stop_kernel` 一次停止全部会话。
- **按协议内核路由**：
  1. `VLESS + REALITY / XTLS-Vision / XHTTP` → **Xray**
  2. `Hysteria2 / TUIC / AnyTLS` → **sing-box**
  3. 其余受支持协议 → **mihomo**
  4. 回退顺序：mihomo → sing-box → Xray → 不支持；`anytls+reality`、`hysteria2 gecko` 等无内核支持的组合会明确拒绝。
- **局域网分享（局域网订阅）**：在局域网监听端口，把可用节点以 Clash / Clash 完整版 / sing-box TUN / sing-box Mixed / V2Ray Base64 / URI 列表形式提供给手机或其他设备，带随机访问令牌。
- **局域网转换订阅（双引擎网关）**：同时接入 `subconverter-ng` 与 `SubConverter-Extended` 两套转换引擎，通过带 Token 的 `/sub` 接口转换订阅；某个引擎失败时自动回退到另一个引擎；提供 `/healthz` 健康检查；Token 缺失/错误返回 401。
- **模块管理**：壳、协议内核、转换模块各自独立检查更新与升级，无需重装应用。
- **命令行 / IPC 控制**：每个界面动作都有对应命令入口（`NodePulse.exe --cli <命令>` 或前端 `window.nodepulse.invoke(cmd, args)`），便于脚本化测试与自动化。

---

## 内置模块

| 模块 | 版本 | 上游项目 | 说明 |
| --- | --- | --- | --- |
| mihomo | 1.19.35 | MetaCubeX/mihomo | 主协议内核，Clash 系订阅与主流节点运行/测速 |
| sing-box | 1.14.12 | SagerNet/sing-box | 协议内核，Hysteria2 / TUIC / AnyTLS 等原生优势协议 |
| xray | 26.12.22 | XTLS/Xray-core | 协议内核，VLESS REALITY / Vision / XHTTP 特化 |
| converter | 0.20.0 | Jungley8/subconverter-ng | 基础订阅格式转换引擎与 `/sub` 服务 |
| converter-extended | 1.16.5 | Aethersailor/SubConverter-Extended | 规则增强 / 模板扩展转换引擎 |

模块默认随 Release 便携包/安装包提供，也可在应用「设置 → 模块管理」中独立升级。

---

## 默认测试地址

新安装的默认测速链接（可在设置中修改）：

- **HTTP 延迟测试地址**：`https://cp.cloudflare.com/generate_204`
- **下载测速地址**：`https://speed.cloudflare.com/__down?bytes=10485760`

NodePulse 不会内置任何默认订阅链接；所有订阅均由用户自行添加。

---

## 快速上手

1. 运行安装包或解压便携包后启动 `NodePulse.exe`。
2. 在「订阅管理」点击「添加订阅」，粘贴订阅地址、订阅文本，或导入本地 Clash / sing-box / URI 文件。
3. 在「节点」页测试节点延迟与下载速度，筛选出可用节点。
4. 在右上角「开始测速」旁点击「更多 → 推送到内核」启动本地代理会话；或在首页/设置中使用局域网分享、局域网转换、导出等工具。

### 局域网订阅

在「设置 → 分享与工具 → 局域网分享」或「订阅管理」中开启。开启后会把可用节点通过局域网 HTTP 地址提供给同一 Wi-Fi 下的设备：

```
http://<本机局域网 IP>:<端口>/<token>/clash?scope=alive
http://<本机局域网 IP>:<端口>/<token>/singbox?scope=alive
http://<本机局域网 IP>:<端口>/<token>/uri?scope=alive
```

端口默认 `18090`，可在界面中修改；访问令牌随机生成并保存在本地数据目录。

### 局域网转换订阅

在「设置 → 局域网转换订阅」中开启转换服务后，会同时启动两套转换引擎并暴露带 Token 的网关：

```
转换面板：      http://<本机局域网 IP>:25500/
双引擎 /sub：   http://<本机局域网 IP>:25503/sub?target=clash&list=true&url=<订阅地址URL编码>&token=<访问令牌>
健康检查：      http://<本机局域网 IP>:<网关端口>/healthz
```

- 请求必须携带正确的 `token` 参数，否则返回 `401 Unauthorized`。
- 后端会先尝试 `subconverter-ng`，失败时自动回退到 `SubConverter-Extended`（或相反顺序，取决于节点来源），两者都失败才返回错误。
- 转换服务默认端口 `25500`，Extended 面板端口 `25502`，网关端口 `25503`。

---

## 系统架构

```
nodepulse-tauri/
├─ package.json                     # Tauri CLI 依赖（前端无打包步骤）
├─ src/                             # 原生前端（HTML / CSS / JS）
│  ├─ index.html
│  ├─ styles.css
│  └─ js/ (app.js, bridge.js, icons.js, ui.js)
├─ docs/screenshots/                # README 截图（合成演示数据）
└─ src-tauri/
   ├─ Cargo.toml / tauri.conf.json  # Tauri 配置与 NSIS 打包
   ├─ capabilities/                 # 窗口权限
   ├─ icons/                        # 应用图标
   └─ src/
      ├─ main.rs                    # 启动、窗口、Tauri 命令桥
      ├─ core.rs                    # 数据模型、状态持久化、通知、历史
      ├─ parser.rs                  # URI / Base64 / Clash / sing-box 解析
      ├─ tester.rs                  # 延迟与下载测速执行器
      ├─ exporter.rs                # 多格式导出与协议对象生成
      ├─ router.rs                  # 按协议选择 mihomo / sing-box / Xray
      ├─ kernel.rs                  # 各内核推送会话（KernelSession / AuxSession）
      ├─ modules.rs                 # 模块定义、检查更新与下载
      ├─ converter.rs               # 双转换引擎管理
      ├─ gateway.rs                 # 局域网 /sub 令牌网关
      ├─ lan.rs                     # 局域网分享服务
      └─ dispatch.rs                # 前端与 CLI 共用的命令分发
```

### 数据存储

- 默认数据目录：`%APPDATA%\NodePulse\data`（可通过环境变量 `NODEPULSE_DATA_DIR` 覆盖）。
- `state.json` 保存节点、订阅来源与设置；**不随安装包或便携包分发**。
- 调试环境变量：`NODEPULSE_CDP_PORT`（开启 WebView2 远程调试端口）、`NODEPULSE_MIHOMO`（指定 mihomo 路径）、`NODEPULSE_FORCE_KERNEL`（测试时强制单内核路由）。

---

## 从源码构建

环境要求：Windows x64、Rust stable（GNU 工具链可用）、Node.js 18+、WebView2 Runtime。

```bash
cd nodepulse-tauri
npm install
# 将对应版本的 mihomo.exe / sing-box.exe / xray.exe / subconverter-ng.exe /
# converter-extended 资源放入 src-tauri/resources/（或直接使用 Release 中的 portable 包）
npm run build
```

构建产物位于：

- `src-tauri/target/release/nodepulse.exe`
- `src-tauri/target/release/bundle/nsis/NodePulse_0.7.19_x64-setup.exe`

> 仓库中不包含体积较大的第三方内核二进制，构建前请从 Release 便携包中提取 `resources/` 目录，或从各上游项目获取对应版本。模块版本以 `src-tauri/src/modules.rs` 为准。

---

## 安全与隐私

- **不内置订阅链接**：源码与发行包均不包含任何订阅地址、机场信息或示例节点。
- **用户数据仅保存在本机**：订阅、节点、测速结果、Token 均写入用户本机数据目录，应用不上传任何数据到第三方服务器（除用户主动配置的订阅拉取、模块更新、软件更新请求，以及「自动解析国家/地区」开启时向 ipwho.is / ipapi.co / ip-api.com 查询节点 IP 归属地外）。归属地解析可在设置中关闭。
- **Token 保护**：局域网分享与局域网转换接口均需随机令牌校验；转换网关对缺失或错误令牌返回 401。
- **README 截图脱敏**：所有预览截图均使用合成演示数据生成（文档保留 IP `203.0.113.x`、`demo.example.com`、随机演示令牌），不来自任何真实用户环境。

---

## v0.7.19 更新（测速直连 / 拉取按规则走代理）

- **测速与探测绝不经系统代理**：节点 TCP/TLS/UDP 延迟探测为原始 socket 直连；Xray / sing-box / mihomo 测速内核只监听 127.0.0.1，启动子进程时清除 `HTTP_PROXY/HTTPS_PROXY/ALL_PROXY` 并设置 `NO_PROXY=*`；测速地址探测保持直连。
- **拉取类统一规则链路**：直连优先（短超时 6 秒）→ 失败才依次尝试系统代理（环境变量/Windows 系统代理）→ 本地内核端口 → 127.0.0.1:7890 → GitHub Pages jsDelivr 镜像 → 直连长超时；覆盖订阅拉取/导入/刷新、转换网关与内置下载器、模块更新检查与下载、软件版本检查。
- 内置「订阅下载器」结果新增「链路」显示（直连 / 代理 http://… / 镜像 …），一眼确认这次拉取是否走了代理。
- 模块更新 / 版本检查此前直连被墙就失败，现在同样具备规则回退。

## v0.7.18 更新（节点解析 / 转换 / 测速 深度审计修复，参考 v2rayN 真连接检测思路）

1. **VMess 订阅解析丢 uuid/transport**：`vmess://` 解析直接把 `id/net` 写入 params，导出/测速读 `uuid/network` 得到空值 → vmess 全部不可用。现规范化 `uuid/aid/scy/network/headerType/security`。
2. **VLESS REALITY 丢 reality-opts**：URI 解析写入 `pbk/sid`，mihomo 导出只认 `publicKey/shortId` → 2051 个 reality 节点推送内核/下载测速配置缺 REALITY。现解析时双写 `publicKey/shortId` 并在导出端兼容 `pbk/sid` 别名。
3. **节点转换缺传输层**：VLESS/VMess/Trojan 的 URI `type=httpupgrade/xhttp/http/raw` 之前被丢弃；现 `network` 保留任意传输值，mihomo 补 `xhttp-opts`、`http-opts`，sing-box 渲染重写（ws Host 头 / grpc service_name / http / httpupgrade / REALITY / flow / vmess security / alpn / tuic 字段），HTTPUpgrade 节点路由到 sing-box 测试。
4. **Xray 26 真连接延迟测试**：vless 出站结构修正为 Xray 26 flat settings；vmess/trojan/shadowsocks 同步 flat settings（旧 vnext/servers 结构在 Xray 26 已被移除）；捕获 stdout+stderr 让错误带出 Xray 原文。
5. **测延迟探测修复**：TLS 探测 SNI 改用节点 `sni`（之前用服务器地址，CDN 节点握手必败）；域名解析尝试全部 A/AAAA 地址而非只用第一个；IPv6 节点用 `SocketAddr::new` 构造（之前 `ip:port` 字符串对 IPv6 全部「地址无效」）。
6. **sing-box 测试错误可见**：stdout+stderr 落盘并在启动失败时显示内核原文。

实测（fixture 251 个多协议样本）：测延迟 alive 从 29 → 59；Xray 实测不再报配置错误（剩余错误是节点连不上的真实 timeout）；下载测速成功节点中出现 VMess（修复前 vmess 因缺 uuid 全部失败）；v2rayN 截图里“操作超时/延迟”对应的节点本身连接超时，NodePulse 现同样给出真实结果。

## v0.7.17 更新（专业工具全量审计）

- 用 **cargo-clippy / rustfmt / ESLint 9 + security + no-unsanitized / OSV.dev（RustSec+GHSA）** 全量审计 Rust + JS + HTML（详见 `AUDIT-0.7.17.md`）
- 依赖漏洞修复：`zip` 2.6.1 → **9.10.1**（修复 CRITICAL GHSA-m665-v7pm-7grj 等 8 条，`modules.rs` 适配 zip 9 API）；`serde_yaml` 0.9 → **serde_yaml_ng 0.10**
- 结果：clippy 44 条（全部风格/死代码类，0 correctness/suspicious）、ESLint 77 条（46 条 esc() 误报 + 20 unused + 11 内部对象访问）、0 unsafe 块、0 no-undef；zbus 系列通告仅 Linux 依赖不进入 Windows 构建

## v0.7.16 更新（代码审计修复）

1. **vmess 加密名不兼容导致内核启动失败**：QuanX 输出 `method=chacha20-ietf-poly1305` 被原样写进 mihomo vmess `cipher`，mihomo 报 `unsupported security type` 直接退出。现在 `exporter.rs::normalize_vmess_cipher` 与 QuanX 解析统一归一化（chacha20-ietf-poly1305 → chacha20-poly1305；aes-128-gcm / none / zero 保留，其余 → auto）。
2. **一个坏节点拖垮整批 worker**：KernelSession 启动失败时整个 chunk 全标失败；现在启动失败自动降级为逐节点单会话重试（`内核会话启动失败` 前缀），不再连坐。
3. **基础设施错误不再触发自动删节点**：自动移除/手动「移除低速/测速失败节点」都会跳过 `内核会话启动失败 / mihomo 启动失败 / 缺少 mihomo / 端口` 等基础设施错误，只清理真实节点错误与低速节点。此前并发会话失败 + 自动删除会把整批节点删光。
4. **mihomo 启动错误诊断**：stdout 与 stderr 都写入 `mihomo.err`（mihomo fatal 日志走 stdout），错误信息带内核原文（例如 `Parse config error: vmess: unsupported security type`）。
5. 审计结论：其他模块（订阅拉取、解析器、转换网关、局域网分享/转换、国家解析、下载器探测、导出）已逐项检查，未发现新的必现错误。

## v0.7.15 更新

- **导入解析与转换格式对齐（全部客户端配置文件）**：
  - 原生新增 Quantumult X `[server_local]` 解析（`vless=` / `vmess=` / `trojan=` / `shadowsocks=` / `http` / `socks5` / `hysteria2` / `tuic` / `anytls` 行，含 REALITY public-key/short-id、obfs ws/tls、tls-host、flow、tag），`target=quanx` 的输出可直接粘回 NodePulse 导入；
  - **万能导入回退**：原生解析器（URI 列表 / Base64 / Clash YAML / sing-box JSON / Quantumult X）解析不出节点时，自动把原文交给内置 `subconverter-ng convert --target clash --list` 做格式识别与转换，再解析其 Clash 输出 —— Surge、Shadowrocket、Loon、Surfboard 等客户端配置均可导入/探测/刷新；Clash 输出保留 `rawClash` 原样字段，mihomo / sing-box 支持的节点协议（vless / vmess / trojan / ss / ssr / hysteria2 / tuic / anytls / snell / wireguard 等出现在 Clash 配置里的类型）都会被接收并推送。
  - `probe_subscription`（订阅下载器）与 `refresh`（刷新订阅）同样走该回退；结果 format 显示为 `universal`。
- 实测：QuanX 8.3MB 输出原生解析 8,954 节点 / 0 跳过；Surge 示例 3 节点、Shadowrocket 示例 2 节点、Loon 示例 1 节点、QuanX 文件经 subconverter-ng 回退 3,806 节点。

## v0.7.14 更新

- **修复批量下载测速并发 >1 时全部报「mihomo 内核启动超时」**：`kernel.rs::free_port()` 在多线程并发下会重复分配同一对端口（mixed-port / 外部控制端口互换），导致各 mihomo 进程互相抢端口启动失败。现改为全局端口预约表 + 两端口互斥分配 + 最多 3 次重试，并把 mihomo stderr 写入 `mihomo.err`，失败时错误信息直接带内核原文。
- **新增内置「订阅下载器 / 解析探测」**（设置 → 分享与工具 → 订阅下载器，或命令行 `probe_subscription`）：用 NodePulse 自己的下载链路（系统代理 → 本地内核端口 → GitHub Pages jsDelivr 镜像 → 直连）拉取订阅并解析，明确显示是「① 下载失败」还是「② 解析失败」，以及耗时、字节数、格式、节点数、跳过行、警告、样例节点，并把下载内容保存到数据目录 `downloads/`。
- **转换网关磁盘缓存**：订阅与 ACL4SSR 规则模板内容缓存到 `data/cache/convert/`（6 小时），重启后转换不再重新走镜像拉取。
- 全面审查其余模块（见自检清单 §16）。

## v0.7.13 更新

- **浏览器订阅转换页全新 UI（与 NodePulse 桌面端同视觉语言）**：
  - 浅色/深色自适应（跟随系统），#eef4fd 冷调背景 + 蓝/紫/青氛围光晕与动态漂浮光斑、点阵网格；
  - NodePulse 品牌标识（渐变脉冲 logo）+ 标题渐变字 + 「局域网转换服务运行中」呼吸状态点；
  - 玻璃拟态主卡片：渐变描边光（hover 点亮）、柔和蓝色投影、悬停抬升；
  - 格式标签分段控件：hover 发光描边 + 抬升，选中态蓝紫渐变胶囊 + 内高光；
  - 输入框 / 下拉 / 文本域：hover 提亮、focus 蓝色光晕环；
  - 「开始转换」主按钮：渐变 + 投影光晕 + hover 上浮 + 流光扫过 + 按下回弹；搬运中带旋转 spinner 与流光进度条；
  - 结果区：绿色成功徽章光晕、玻璃卡片、大写意地址栏；按钮（复制链接/复制配置/下载/新标签打开）hover 发光；
  - 底部三张玻璃功能卡（hover 浮起发光）与品牌页脚；全部动效在 `prefers-reduced-motion` 下自动关闭；移动端自适应。

## v0.7.12 更新

- **浏览器里的订阅转换页（和在线订阅转换网站一样）**：转换网关 `http://<本机IP>:<转换端口+3>/` 现在直接返回一个完整的订阅转换页面（内置在网关里，局域网内任何设备的浏览器都能打开），包含：
  - 输出格式标签：Clash / Sing-box / V2Ray / Shadowrocket / Surge / Quantumult X / Surfboard
  - 订阅链接输入（可粘贴多行）、来源格式（自动检测）、目标格式下拉
  - 远程配置（可选）：默认规则（ACL4SSR 在线版）/ 仅节点列表 / ACL4SSR 精简 / ACL4SSR 完整 / ACL4SSR 去广告
  - 节点前缀（可选）、访问令牌（从 `?token=` 自动带入）
  - **开始转换** → 页面显示「✅ 转换成功！订阅地址：…」+ 节点数/大小，可 **📋 复制链接**、复制配置内容、下载配置文件、在新标签打开
- 软件里「局域网转换订阅」弹窗与设置卡片新增「浏览器转换页」地址和「浏览器打开转换页」按钮，打开即带令牌：`http://<本机IP>:25503/?token=<访问令牌>`。
- **重启后自动恢复已开启的服务**：启动时若 `convertLanEnabled` 为开启会自动拉起 subconverter-ng、Extended 与转换网关；`lanEnabled` 为开启时同时恢复局域网分享监听。
- 其余同 0.7.11（软件弹窗内的订阅转换面板、ACL4SSR 模板、节点前缀、复制/保存）。

## v0.7.11 更新

- **订阅转换面板补齐参考页的三项能力**（[在线订阅转换工具](https://tools.huanghaiwan.com/tools/sub-converter.html)）：
  - **远程配置（可选）**：默认规则（ACL4SSR 在线版）/ 仅节点列表 / ACL4SSR 精简 / ACL4SSR 完整 / ACL4SSR 去广告。选择规则模板后输出完整 Clash 配置（mixed-port / dns / proxies / proxy-groups / rules，实测 4–10 MB），不再只是 proxies 节点列表；
  - **节点前缀（可选）**：如 `HK-`、`我的节点`，转换时通过 `/sub?prefix=` 注入 `rename` 规则批量加在节点名前面（带国旗 emoji 的节点形如 `🇿🇦 PFX-南非 …`）；
  - 目标格式已含 Clash / Sing-box / V2Ray / Shadowrocket / Surge / Quantumult X / Surfboard。
- **网关提前拉取规则模板并改写规则源**：`/sub?config=default|mini|full|ad` 时由 NodePulse 经 jsDelivr 拉取 ACL4SSR INI，把其中的 `raw.githubusercontent.com` 规则集地址改写为 `cdn.jsdelivr.net/gh/...`（本机直连 raw.githubusercontent 会超时），存到回环内容地址再交给 subconverter-ng 生成配置；也支持直接传外部 `config=<http INI URL>`。
- 转换结果继续支持：复制配置、保存为文件、复制转换地址、浏览器打开。

## v0.7.10 更新

- **局域网转换订阅改为「订阅转换」面板**（参考常见订阅转换工具）：
  - 输出格式标签页：Clash / Sing-box / V2Ray / Shadowrocket / Surge / Quantumult X / Surfboard（对齐常见在线订阅转换工具）；
  - 「订阅链接」自动预填已保存的订阅地址（可粘贴多行，一行一个）；
  - 点 **开始转换** 直接在弹窗内转换并显示结果：节点数 / 大小 / 前 900 字符预览，可 **复制配置**、**保存为文件**（Clash `.yaml`、sing-box `.json` 等）、**复制转换地址** 或 **浏览器打开**；
  - 转换失败的报错（如令牌、超时、解析失败）直接显示在结果区，不再只弹 toast。
- **空输入给出明确行内错误**：未填链接或某行不是 `http(s)://` 时，在输入框下方显示红色提示并聚焦输入框。
- 转换仍走 `http://<本机IP>:25503/sub` 网关（订阅由 NodePulse 拉取，自动走系统代理 / 本地内核 / GitHub Pages 镜像），生成的转换地址可直接填入 Clash / sing-box 客户端订阅。

## v0.7.9 更新

- **局域网转换订阅更好找、更好用**：
  - 设置页「分享与工具」新增 **局域网转换订阅** 入口（首页「快捷操作」也有入口），点开即可开启服务、查看转换网关与访问令牌；
  - 弹窗内置转换地址生成器：粘贴订阅链接、选择 Clash / sing-box / V2Ray / Surge / Loon，一键生成带令牌的转换地址并复制或在浏览器打开。
- **转换接口不再受订阅拉取网络限制**：转换网关（端口 = 转换端口 + 3，默认 25503）的 `/sub` 在转发给 subconverter-ng 之前，先用 NodePulse 自己的拉取器（系统代理 → 本地内核端口 → GitHub Pages jsDelivr 镜像 → 直连，5 分钟内容缓存）抓取 `url=` 订阅内容，再以本机回环临时地址交给转换内核（subconverter-ng 配置启用 `fetch.allow_private_ips`）。此前 subconverter-ng 直接拉取 `https://nilvox.github.io/...` 会 504 超时，现在同一地址 200 返回 Clash 配置（~9250 个节点，约 2.7 MB）。
- 网关改为每连接独立线程处理，转换期间不阻塞 `/healthz` 与其他请求；支持 `OPTIONS` 预检与 `Access-Control-Allow-Origin: *`。
- 说明：浏览器 / 客户端应使用转换网关地址 `http://<本机IP>:25503/sub?target=clash&list=true&url=<URL编码订阅>&token=<令牌>`；25500 是 subconverter-ng 面板端口，25502 是 Extended 规则面板端口。

## v0.7.8 更新

- **修复下载测速 / 内核推送不走节点**：mihomo 会话原先以 `mode: global` 启动，默认出站是 GLOBAL→DIRECT，导致下载测速测的是直连速度、推送内核后也直连。现改为 `mode: rule` + `rules: [MATCH,NODEPULSE]`，逐节点 `PUT /proxies/NODEPULSE` 切换真正生效。
- **修复低速阈值不生效**：批量下载测速结束后，若开启「测完自动删除不可用节点」，会随失败节点一起移除峰值速度低于「低速阈值」的节点；「更多 → 移除低速/测速失败节点」的手动清理不再限定节点必须处于「可用」状态（任何有测速值且低于阈值、或有测速失败原因的节点都会被清理）。
- **恢复国家/地区识别**：实现 `resolve_countries` / `cancel_country`。对缺少 `countryCode` 且有解析 IP（或域名为 IP 字面量）的节点，按 `ipwho.is → ipapi.co → ip-api.com` 顺序查询归属地（内网/保留 IP 跳过；直连失败时回退到系统代理），解析完成后自动填充国旗与国家/地区名。批量延迟测试完成后若开启「自动解析国家/地区」会自动启动；也可在「更多 → 解析国家/地区」手动触发，进度条带「停止」按钮。国家中文名映射扩充至 124 个国家和地区。

## 已知边界


- 仅支持 Windows x64。
- sing-box 渲染器当前覆盖 VLESS / VMess / Trojan / Shadowsocks / Hysteria2 / TUIC / AnyTLS 的基础字段；naive / ShadowTLS 尚未在 URI 解析器中提供。
- Xray REALITY 本地回环验证覆盖了经代理访问公网的能力；服务端 freedom 出站默认拦截私有地址属于上游内核行为。
- sing-box / Xray 推送端口基于 `kernelPort` 顺序偏移，若多个会话同时运行请确保 `7890–7892` 区间未被占用。

---

## 许可证与致谢

本项目基于 Tauri 2、Rust、Mihomo、sing-box、Xray-core、subconverter-ng、SubConverter-Extended 等开源项目构建。各内核与转换引擎遵循其各自上游许可证；使用与分发时请遵守当地法律法规及第三方许可证要求。
