# Rust + GPUI 迁移

> 范围更新（2026-12-21 晚）：当前没开的功能不再改造，已从 GPUI 迁移范围舍去；保留与舍去清单、Swarm 分工见 [14-gpui-scope.md](14-gpui-scope.md)。PR 流程见 [PR_WORKFLOW.md](PR_WORKFLOW.md)。

写于 2026-12-21 21:40（UTC+8），23:15 更新第一波结果。日常进程还没有切到 GPUI。

## 用户最新要求

2026-12-21 晚上用户说：

> WebView 我们要全面替换掉去掉，都变成 rust+GPUI

随后又说：

> 你先写好交接文档吧

之后用户明确要求正常开发流程：多开子任务、分支、提交、提 PR、审查、合并，持续“gogogo”推进。不要把 WebView 加回来，也不要整包合并上游 v1.7 的界面树。本仓库走 crates.io 上的 `gpui 0.3.0` / `gpui_platform 0.3.0`，做成 Tools3000 自己的日常窗。

旧交接写过“不要整包合并 GPUI”。那条针对的是上游另一套界面引擎，避免盖掉当时还能用的原生启动器和窄剪贴板。用户现在明确要求日常界面改成 Rust + GPUI。切换完成前，现有 Win32 窗继续承担 Alt+Space / Win+V / 设置。

切换时仍要守住这些产品约束：

- 剪贴板默认 440×560，预览在外侧，不要加宽，不要把预览画进列表。
- 文件搜索继续交给 Everything。
- 开机和 `--silent` 不弹设置。
- 手势/热角、Keycast、QuickLook、Text Expander、Keyboard Remapper、WindowKit、File Locksmith、Picasa、Remote、Feedback、在线更新等舍去功能不暴露、不加载。
- 字体继续清楚。现在 Win32 窗走 HarmonyOS Sans SC + DirectWrite 灰阶。GPUI 窗接上后也不要退回发糊的默认字。
- 界面保持现在的深灰玻璃，不要压回近黑。

## 现在实际跑着什么

| 项 | 值 |
| --- | --- |
| 日常进程 | PID **25528**，`deploy_dist\Tools3000.exe --silent`，2026-12-21 20:22:46 起 |
| 日常界面 | 原生 Win32：`NativeCommandWindow` / `ClipboardWindow` / `SettingsWindow` / 托盘原生菜单 |
| GPUI 是否进日常进程 | 没有。`Tools3000.exe` 没有链 `tools3000_ui_gpui` |
| GPUI 冒烟窗口 | 已编出并实际打开。`src\ui_gpui\target\release\tools3000_gpui_smoke.exe` 存在；标题/正文 `Tools3000 GPUI`、客户区 440×240、深灰背景，证据见 [19-gpui-build-result.md](19-gpui-build-result.md) |

写本文时没有 cargo / rustc / cmake 在跑。不要为了看 GPUI 去停 PID 25528，除非已经准备好替换并重新链接。

## 仓库里已经有的 GPUI 地基

目录：`D:\project\grok\tools3000\src\ui_gpui\`

| 路径 | 现状 |
| --- | --- |
| `Cargo.toml` | crate `tools3000_ui_gpui`，edition 2021。依赖 `gpui 0.3.0`（`windows-manifest` + `font-kit`）和 `gpui_platform 0.3.0`。同时产出 staticlib/rlib 和冒烟 bin `tools3000_gpui_smoke` |
| `Cargo.lock` | 580 个 `[[package]]`，含 `gpui_platform`、`gpui_platform_windows` 等 0.3.0 包，已提交 |
| `src\lib.rs` | C ABI 空壳：`t3k_gpui_start` 只把标记设上并返回 1；toggle/show 都是空函数。没有真正启动 GPUI，下一波要替换 |
| `src\smoke.rs` | 走 `gpui_platform::application()`，开一扇 440×240 深灰窗；原生标题和正文均为 `Tools3000 GPUI`。已成功编译并实际开窗 |
| `.cargo\config.toml` | **本地 ignored，不提交**。本机指向 `vendor` 并带 `[build] rustflags = ["-Zcrate-attr=feature(drop_guard)", "-Zcrate-attr=feature(trim_prefix_suffix)"]` |
| `vendor\` | **本地 ignored，不提交**。579 个 crate 目录，对应 lock 的 580 个 package；`gpui` 保持上游未修改 |
| `target\` | ignored。已有 `release\tools3000_gpui_smoke.exe`（10,684,416 字节，SHA-256 `819C330652A9E60EE502F1CECCF6903944311B1959C267F21E836D97132007B7`） |
| `rust-toolchain.toml` | 没有 |

`src\ui_gpui\` 和 handoff 文档已通过 PR 流程提交到 fork 的 `integration/gpui`。`vendor/`、`target/`、`.cargo/config.toml` 是本机产物，不进入 Git/PR。

CMake 还没有 `ui_gpui` target。现有 Rust 内核仍是 CMake 直接调 `rustc --edition 2021` 编单文件静态库，和 GPUI 这条 cargo 工程是分开的。

## 已经核对过的编译事实

本机工具链：

- 默认 `stable-x86_64-pc-windows-msvc`：`rustc 1.96.0 (ac68faa20 2026-05-25)`
- 已安装 `nightly-x86_64-pc-windows-msvc`：`rustc 1.98.0-nightly (cced03bfd 2026-05-28)`
- rustup 在 `D:\app\rust\rustup`，cargo/rustc 在 `D:\app\rust\cargo\bin`

`gpui 0.3.0` 的 crate edition 是 **2024**，在 `src/app.rs` 里用了 `std::mem::DropGuard`，但 crate 根没有 `#![feature(drop_guard)]`；`gpui-macros` 也需要 `trim_prefix_suffix`。

- stable 编 `gpui` 会报 `E0658: use of unstable library feature 'drop_guard'`。
- 早期改过本地 vendor 的 `gpui` 源码补 feature，但 vendor 不提交，干净克隆/CI 会丢失补丁。
- 最终方案：**保持上游 gpui 未修改**，在 nightly 下用 rustflags `-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`。已用干净临时目录和本机 vendor 分别验证：`cargo +nightly build --release --locked --offline` 成功，冒烟 exe 正常开窗。
- 不要在 vendor 里同时保留同名 `#![feature(...)]`，否则会报 `duplicate_features`。

复验命令（本机有 vendor 配置时）：

```powershell
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --bin tools3000_gpui_smoke --offline --locked
pwsh -NoProfile -File D:\project\grok\tools3000\scripts\verify-gpui-smoke.ps1
```

干净克隆/CI 没有 vendor 时，设置 `RUSTFLAGS=-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`，由 crates.io 拉依赖并使用 `--locked`。

2026-12-21 23:04–23:15 已完成第一波验证：GPUI 冒烟窗真正打开，标题和正文均为 `Tools3000 GPUI`，客户区 440×240，窗口类 `Zed::Window`；手动截图和进程证据见 [19-gpui-build-result.md](19-gpui-build-result.md)。日常宿主仍未接入 GPUI。

## vendor 历史与当前状态

crates.io 直连多次超时。后来 `.cargo\config.toml` 临时改走 rsproxy sparse index。禁止改系统代理，也禁止为了下载去开 VPN。

| 时间（UTC+8） | 结果 |
| --- | --- |
| 20:36–21:08 | crates.io 直连多次超时；改 rsproxy 后 vendor 出 311 个 crate（仅 gpui 依赖） |
| 21:20–21:37 | 加 `gpui_platform` 后 vendor 缺包，lock 先更新 |
| 22:59–23:01 | `cargo fetch --locked` 补齐缓存，再 `cargo vendor --locked --offline --respect-source-config vendor` 成功，579 个 crate |
| 23:14 | 恢复上游未修改 gpui，改用 rustflags 编译成功 |

当前本地配置（ignored）：

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"

[build]
rustflags = ["-Zcrate-attr=feature(drop_guard)", "-Zcrate-attr=feature(trim_prefix_suffix)"]
```

## 建议的下一步

按 PR 流程并行推进，不要先拆现在能用的 Win32 窗：

1. 替换 `src/lib.rs` 空壳：GPUI runtime + 版本化 C ABI + 独立 UI 线程 + command/event 队列（按 [15-gpui-contracts.md](15-gpui-contracts.md)、[18-gpui-host-integration.md](18-gpui-host-integration.md)）。
2. CMake 接入 `tools3000_ui_gpui` staticlib；cargo 必须传 `RUSTFLAGS=-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`（或等效 `--config build.rustflags`），`--locked`，输出到独立 build 目录。
3. 宿主路由与回退：`--gpui=win32|auto|gpui`，先接剪贴板，再接启动器、设置；`--silent` 不弹设置；失败回退 Win32。
4. GPUI 剪贴板：440×560、外侧预览 292 宽（图片 328/其它 180）、单击粘贴、钉住/删除/右键菜单/纯文本粘贴。
5. GPUI 启动器：复用 LauncherBackend，超过 8 条可滚动，Everything/Ctrl+Enter/IME/悬停门控保持语义。
6. GPUI 设置四页：只走 ConfigManager/MessageBridge，关闭只隐藏，退出走托盘/设置页。
7. 日常入口切过去之前继续用 Win32 二进制。最终部署前先清理 `deploy_dist` 中遗留的舍去产物（Keycast DLL、WindowKit exe 等），再编 `Tools3000.exe`、`--silent` 拉起并确认无 WebView2。

## 不要做的事

- 不要把 WebView2、`ui/` React 前端、`WebView2Loader` 加回来。
- 不要整包合并上游 v1.6.28–v1.7.13。
- 不要在宿主接入前把 Alt+Space / Win+V / 设置改去调空的 `t3k_gpui_*`。
- 不要为了 GPUI 去改用户真实 `config.json`。
- 不要弹设置来“看看现在的界面”；不要停 PID 25528，除非进入真正部署。
- 不要安装或配置代理 / VPN。
- 不要把 `vendor/`、`target/`、`.cargo/config.toml`、截图提交进仓库。
