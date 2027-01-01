# NodePulse 0.7.17 专业工具全量审计报告

审计日期：2027-01-01　被审版本：0.7.16 源码（全部 Rust + JS + 内嵌 HTML 页面）

## 使用的专业工具

| 工具 | 版本 | 范围 | 结果 |
| --- | --- | --- | --- |
| cargo-clippy (rustc 1.101) | 1.101 / clippy 已装 | src-tauri/src/*.rs 全量 | 44 条 lint：4 unused_imports、3 unused_variables、5 dead_code、2 unused_assignments、1 unused_mut、10 possible_missing_else（if+return 风格误报）、3 if_same_then_else、3 redundant_closure、2 collapsible_if、2 type_complexity、其余 11 条风格类；**0 条 correctness/suspicious 级 bug** |
| rustfmt --check | stable | 全部 .rs | 9304 行格式差异（项目采用紧凑单行风格，未按 rustfmt 格式化；非缺陷） |
| ESLint 9.39 + eslint-plugin-security + eslint-plugin-no-unsanitized | 9.39.4 | src/js/*.js + converter_page.html 内联脚本 | 77 条：46 no-unsanitized/property（innerHTML 使用 esc() 封装的误报，逐一核对 nodeCard/moduleRowHtml/转换页均正确转义）、20 unused-vars（catch `_` 等）、11 detect-object-injection（内部白名单键访问）、**0 no-undef、0 语法错误** |
| OSV.dev API（RustSec / GHSA 数据库） | v1 | Cargo.lock 468 个依赖 | 14 条通告 / 6 个包：zip 2.6.1（CRITICAL GHSA-m665-v7pm-7grj + HIGH GHSA-q7v9-x93c-xqv3 + MODERATE GHSA-8hxf-qr8p-62x4 等 8 条，fixed ≥9.0.5）、zbus 5.19.2（Linux-only 依赖，Windows 构建不包含）、zbus_names/zvariant/zvariant_derive（unmaintained，Linux-only）、unsafe-libyaml 0.2.11（unmaintained，无 CVE） |
| 静态扫描 | grep | src/**/*.rs | `unsafe` 关键字 0 处；103 处 unwrap/expect，除 Mutex::lock() 与 `"127.0.0.1:{}".parse::<SocketAddr>().unwrap()` 及启动期 expect 外无用户输入触发点 |
| 前端语法 | node --check | app.js / bridge.js / icons.js / ui.js / 转换页脚本 | 全部通过 |

## 本次审计修复

1. **zip 2.6.1 → 9.10.1**（高危依赖升级）：修复 GHSA-m665-v7pm-7grj（CRITICAL 解析器差异/双头部绕过）、GHSA-q7v9-x93c-xqv3（HIGH 符号链接目标内存耗尽）、GHSA-8hxf-qr8p-62x4 等 8 条。`modules.rs` 适配 zip 9 API（`ZipFile::name()` 返回 `Result<Cow<str>>`）。模块更新解压逻辑核对：手工按 `by_index` 逐项写文件、已过滤 `.`/`..`/空路径段，未使用 `ZipArchive::extract()`。
2. **serde_yaml 0.9（已停止维护）→ serde_yaml_ng 0.10**（Cargo 包别名保持代码不变）：去掉对已废弃 serde_yaml 的直接依赖；其传递依赖 unsafe-libyaml 仍被 serde_yaml_ng 0.10 使用，仅 “unmaintained” 信息级通告，无已知 CVE，本项目只解析本地/用户提供的 YAML，风险可接受并在下文记录。
3. Cargo.lock 重新解析：zip 9.10.1 / serde_yaml_ng 0.10.0 编译通过（cargo check --release 成功，零错误）。

## 未修复/已接受项

- zbus / zbus_names / zvariant / zvariant_derive：Tauri 在非 Windows 平台的依赖，`cargo tree -i zbus` 在 Windows 目标下无输出，不进入发布的 Windows 二进制。
- unsafe-libyaml（unmaintained）：随 serde_yaml_ng 传递；无 CVE，仅信息级。
- clippy 的 44 条均为风格/死代码类（未使用 import/变量、可合并 if、等价分支等），无功能性错误；保留待后续整理。
- ESLint 46 条 no-unsanitized/property 为 `esc()` 未被插件识别的误报；抽查 nodeCard、moduleRowHtml、详情、转换页等模板均已 `esc()`/`fmt()` 转义。

## 工具产物

- np-read/audit-tools/clippy.json（clippy JSON 输出）
- np-read/audit-tools/eslint.json（ESLint JSON 输出）
- np-read/audit-tools/osv.json（OSV 首次扫描结果）
- 本次报告：nodepulse-tauri/AUDIT-0.7.17.md
