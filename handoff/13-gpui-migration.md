# Rust + GPUI 迁移

> 状态更新（2026-12-23，PR #65 后）：PR #59–#65 已全部合入 `integration/gpui`，GitHub 集成头为 `7186f15c2f2c35c77a150494502e07a0ae90b6b9`；本地构建基线 `feat/gpui-v2-final` 为 `90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc`（tree `2d9555ab86934462241a3a1fca93fd9f936c52ba`，与集成头一致）。GPUI v2 已部署到生产 PID **26952**。完整批次记录见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)，状态快照见 [21-gpui-status-sync.md](21-gpui-status-sync.md)，PR 流程见 [PR_WORKFLOW.md](PR_WORKFLOW.md)。

写于 2026-12-21 21:40（UTC+8），2026-12-23 更新到 PR #65 与生产部署之后。生产日常进程已经切到 GPUI v2；真实窗口交互与多环境验收仍有 NOT RUN 项。

## 用户最新要求

2026-12-21 晚上用户说：

> WebView 我们要全面替换掉去掉，都变成 rust+GPUI

随后又说：

> 你先写好交接文档吧

之后用户明确要求正常开发流程：多开子任务、分支、提交、提 PR、审查、合并，持续“gogogo”推进。不要把 WebView 加回来，也不要整包合并上游 v1.7 的界面树。本仓库走 crates.io 上的 `gpui 0.3.0` / `gpui_platform 0.3.0`，做成 Tools3000 自己的日常窗。

旧交接写过“不要整包合并 GPUI”。那条针对的是上游另一套界面引擎，避免盖掉当时还能用的原生启动器和窄剪贴板。用户现在明确要求日常界面改成 Rust + GPUI；2026-12-23 已完成 v2 生产切换，Win32 仅保留为回退路径。

切换时仍要守住这些产品约束：

- 剪贴板默认 440×560，预览在外侧，不要加宽，不要把预览画进列表。
- 文件搜索继续交给 Everything。
- 开机和 `--silent` 不弹设置。
- 手势/热角、Keycast、QuickLook、Text Expander、Keyboard Remapper、WindowKit、File Locksmith、Picasa、Remote、Feedback、在线更新等舍去功能不暴露、不加载。
- 字体继续清楚。Win32 回退窗走 HarmonyOS Sans SC + DirectWrite 灰阶；GPUI 窗保持清楚字体链，不要退回发糊的默认字。
- 界面保持现在的深灰玻璃，不要压回近黑。

## 现在实际跑着什么

| 项 | 值 |
| --- | --- |
| 日常进程 | PID **26952**，`deploy_dist\Tools3000.exe --silent`，2026-12-23 21:51:07 经计划任务启动 |
| 日常界面 | GPUI v2：640 dip 启动器、440×560 剪贴板与外侧预览、7 页设置；Win32 保留回退 |
| GPUI 是否进生产进程 | 是。日志 `mode=auto, generation=1`、`GPUI ready: capabilities=0x7`；`Alt+Space` / `Win+V` 注册成功 |
| 部署内容 | `deploy_dist` 52 文件；3 个插件（Capture / Search / DialogEnhancer）；无 Keycast / WindowKit 残留 |
| 回退备份 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-20261223-215037\deploy_dist` |

本次文档同步没有运行 cargo / rustc / cmake，也没有停止 PID 26952。不要为了看 GPUI 去停 PID 26952；动态验收使用 `TOOLS3000_DATA_ROOT` 隔离 staging。

2026-12-23 当前状态：三窗 capability `0b111` 已部署；#59–#65 完成剪贴板/启动器 v2、宿主方法与延迟应答、7 页设置、主题/密度系统、Spotlight 路由、共享应用索引/非阻塞卸载/异步截图复制、多窗外观与密度刷新。详见下文 v2 小节与 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

## 历史基线进展（PR #1–#46，截至 2026-12-22）

PR #1–#46 中除 #22 外均已合入 `integration/gpui`，可按范围归纳为：

| 范围 | 已合入 PR | 当前结果 |
| --- | --- | --- |
| 启动器后端 | #1、#9 | 抽出可复用的 `LauncherBackend`，修复编译与盘符路径测试 |
| 冒烟与验证 | #2、#5、#6、#7 | GPUI foundation、冒烟 exe、截图/前台窗口捕获与验证脚本 |
| GPUI CI | #3、#13 | nightly 构建/测试与迁移守卫；显式传入两个 rustflags |
| 舍去功能守卫 | #4、#11 | 关闭模块 fail-closed，构建/部署 allowlist 收敛 |
| 模型与主题 | #8、#12、#14、#15 | 剪贴板几何/状态、主题令牌、启动器滚动/查询状态、设置模型与 patch builder |
| Runtime / C ABI | #10 | 独立 GPUI UI 线程、版本化 C ABI、异步命令/响应队列与停止协议 |
| 窗口公共层 | #16、#17 | 向窗口模块传递 GPUI context，提供 shared shell、模型与主题导出 |
| 启动器窗口 | #18 | GPUI 启动器窗口已实现并启用 capability bit 0；动态行为仍待验收 |
| CMake 接入 | #19 | 新增可选 `tools3000_ui_gpui` Cargo target、nightly/rustflags 与 `Tools3000` 链接路径；最终宿主链接待验收 |
| 设置窗口 | #20 | GPUI 设置窗口已实现并启用 capability bit 2；动态行为仍待验收 |
| 剪贴板窗口 | #21 | GPUI 剪贴板窗口与 capability bit 1，包含 440×560、外侧预览、粘贴/菜单与图片路径 |
| 宿主适配 | #23 | `--gpui=win32\|auto\|gpui`、三窗路由、fallback、ready/fatal/stopped 与停止等待 |
| 基线/隔离验收 | #24、#25、#32、#33、#39、#41 | 部署准备、隔离脚本、host-smoke 与验收补跑；#41 硬化单窗口参数、日志断言和 `-ShowLauncher` |
| 视觉审计与修正 | #26、#27、#29、#30、#31、#37 | 设置保存失败处理、三窗输入/视觉/交互 polish、启动器 paint phase 修正 |
| CMake 链接 CI | #28 | staticlib 链接 fixture、mixed-toolchain 反例与重复符号守卫 |
| 测试与回退 | #34、#35、#40 | Core/原生 UI 测试对齐 GPUI 基线，Win32 启动器滚动回退路径修复 |
| 图片与几何 | #36、#38、#43 | 安全 `imagePath`、DPI-aware 设置几何、窄工作区 clamp；#38 曾误回退 #36，#43 恢复 |
| 字体回退 | #42 | 三窗实际应用 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI，Consolas 也有 CJK 回退；119 lib 测试 |
| Shutdown | #44 | 无窗口 runtime 通过 `PostThreadMessageW(WM_QUIT)` 唤醒；119 lib + 17 host smoke + ON 构建 + 隔离验收，stop 0 ms |
| Strict 启动竞态 | #45 | `--show-search` 在 runtime ready 前排队，`onReady` 后显示可见启动器；strict show-search/silent 隔离验收均 `EXIT=0` |
| 启动器图标 | #46 | 优先加载本地图片 `icon_path`；EXE/LNK/无效路径仍回退字形占位；123 lib 测试通过，真实渲染待验收 |

历史文档 PR #22 的远端状态本次未重新核对；它不属于 v2 功能批次。

当前代码的能力边界：

- `tools3000_ui_gpui` 已真实实现 C ABI 与 runtime，不再是空壳。
- runtime 启动时不创建日常窗口；启动器、剪贴板、设置模块的 `CAPABILITY` 分别为 bit 0/bit 1/bit 2，汇总为 `0b111`。
- shared shell、主题、模型和三窗实体均已进入仓库；宿主适配已接入并完成 v2 生产部署。
- 真实生产逐项交互、IME、多 DPI、Everything 路由、OCR、原生对话框等仍未完成，见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md) 第 5 节 NOT RUN。

## GPUI v2 批次（2026-12-23，已合并并部署）

| PR | 已合入能力 |
| --- | --- |
| #59 | 剪贴板 v2：`Alt+1..9` 快捷粘贴、收藏（host `pinned` + 客户端兜底）与 `sourceApp` 筛选、图片 OCR、历史导出/导入 |
| #60 | 启动器 v2：分类 chips、固定置顶、上下文菜单、内联计算/单位换算、`?query` 网页搜索、详情条；640 dip/8 行/滚动保持 |
| #61 | 宿主与后端 v2：`settings.get` 全量扩展、`hotkey.*` / `plugins.*` / `dialog.updateConfig` / `appearance.update` / `app.*` / `config.*` / `launcher.*` / `clipboard.*`；`__deferred` 延迟应答；pins 持久化；`pinned`/`sourceApp`；热更新与托盘更新入口 |
| #62 | 设置 v2：7 页 + 退出、外观（模式/强调色/密度）、快捷键总表、关于页、剪贴板新字段、Spotlight、对话框增强与插件开关；`theme.rs` 新外观/密度/调色板 API |
| #63 | 修复 GPUI `spotlight.updateSettings` 路由，仅接受 `{enabled:bool}` |
| #64 | `InstalledAppIndex` 移入 `Tools3000Core` 共享实例；卸载查询只读快照 + 后台 worker（5 分钟 TTL）；截图剪贴板 FIFO 异步 worker + epoch 校验 |
| #65 | 启动器/剪贴板/预览多窗 palette 化与密度应用；`appearance.changed` 实时刷新；原生标题栏跟随主题 |

已验证证据（本机）：

- 最终树 `cargo +nightly test --locked --offline`：lib 185 passed（1 ignored）、host_smoke 26、smoke 0、clipboard_model 18、launcher_model 15、settings_model 19、theme 23，全部测试命令通过。
- GPUI ON CMake Release 构建 `Tools3000`（带出 3 个插件）成功。
- `Tools3000Tests_Search.exe --gtest_filter='Launcher*:InstalledAppIndex*'` 16/16；#64 子任务 Search 全量 135/135、Capture delivery 1/1、`dumpbin` 导入核验通过。
- 隔离 staging `v2-final-staging`：silent/auto-silent `exit 0`；show-search 出现可见 `Zed::Window`；设置 7 页与浅色主题正常；浅色+紫强调+紧凑下启动器 `edge` 命中 Edge（640×133）、剪贴板 456×568 含收藏/全部来源/`Alt+1-9 快捷`；打开启动器时切浅色可实时刷新；`=2+3*4` 显示 14。

生产部署：2026-12-23 21:50–21:51 优雅停止旧 PID 26544（`GPUI stop completed in 16ms`），备份旧 `deploy_dist` 到上述 52 文件目录，更新 exe/Core/3 插件并经计划任务启动 PID 26952；真实配置 SHA-256 保持 `9360DA4C87E662DD85C2092BEE354894A278ADF1AFEBF11631A9BD1318A079A6`。

## 仓库里已经有的 GPUI 地基

目录：`D:\project\grok\tools3000\src\ui_gpui\`

| 路径 | 现状 |
| --- | --- |
| `Cargo.toml` | crate `tools3000_ui_gpui`，edition 2021。依赖 `gpui 0.3.0`（`windows-manifest` + `font-kit`）和 `gpui_platform 0.3.0`。同时产出 staticlib/rlib 和冒烟 bin `tools3000_gpui_smoke` |
| `Cargo.lock` | 580 个 `[[package]]`，含 `gpui_platform`、`gpui_platform_windows` 等 0.3.0 包，已提交 |
| `src\lib.rs` | 已实现版本化 C ABI：`t3k_gpui_start`、toggle/show/hide、`post_event`、`host_response`、request stop / wait stopped；函数只做参数校验与异步入队 |
| `src\runtime.rs` | 已实现独立 `tools3000-gpui-ui` 线程、生命周期状态机、MPSC 命令/响应队列、GPUI application 启停；#44 增加 `PostThreadMessageW(WM_QUIT)` 无窗口 shutdown 唤醒 |
| `src\bridge.rs` | 已实现 `T3kGpuiHostV1` 回调表、UTF-8 JSON 复制、request id、乱序响应与 capability 汇总 |
| `src\window_shell.rs` | 已实现 Win32 HWND 提取、hide/show/visibility、DPI-aware 设置几何恢复/持久化与窄工作区夹紧 |
| `src\launcher.rs` | GPUI 启动器窗口、查询/滚动/激活/隐藏；v2 增加分类 chips、固定、上下文菜单、计算/换算、`?query`、详情条；`CAPABILITY = 1 << 0` |
| `src\clipboard.rs` | GPUI 剪贴板窗口、列表/预览/粘贴/菜单与安全 `imagePath`；v2 增加快捷粘贴、收藏/来源筛选、OCR、导出/导入；`CAPABILITY = 1 << 1` |
| `src\settings.rs`、`src\settings\input.rs`、`src\settings\window.rs` | GPUI 设置窗口与输入处理；v2 扩展为 7 页（常规/剪贴板/搜索/截图/外观/快捷键/关于）；`CAPABILITY = 1 << 2` |
| `src\launcher_model.rs`、`src\clipboard_model.rs`、`src\settings_model.rs` | 查询/滚动、剪贴板列表/筛选/OCR 状态、7 页设置校验与 patch builder；v2 测试覆盖扩展 |
| `src\theme.rs`、`src\ui_kit.rs` | 深灰玻璃、字体、布局与对比度令牌；v2 新增深/浅色、5 种强调色、舒适/紧凑密度、`palette_for()`、`appearance_revision()` |
| `src\smoke.rs` | 走 `gpui_platform::application()`，开一扇 440×240 深灰窗；原生标题和正文均为 `Tools3000 GPUI`。已成功编译并实际开窗 |
| `.cargo\config.toml` | **本地 ignored，不提交**。本机指向 `vendor` 并带 `[build] rustflags = ["-Zcrate-attr=feature(drop_guard)", "-Zcrate-attr=feature(trim_prefix_suffix)"]` |
| `vendor\` | **本地 ignored，不提交**。用于本机离线复验；`gpui` 保持上游未修改。CI 不依赖提交的 vendor，而是联网从 crates.io 拉取锁定依赖 |
| `target\` | ignored。已有 `release\tools3000_gpui_smoke.exe`（10,684,416 字节，SHA-256 `819C330652A9E60EE502F1CECCF6903944311B1959C267F21E836D97132007B7`） |
| `rust-toolchain.toml` | 没有；构建命令显式使用 `cargo +nightly`，不改机器默认 stable 工具链 |

`src\ui_gpui\` 和 handoff 文档已通过 PR 流程提交到 fork 的 `integration/gpui`。`vendor/`、`target/`、`.cargo/config.toml` 是本机产物，不进入 Git/PR。

PR #19/#28 已合入可选 `TOOLS3000_ENABLE_GPUI` CMake target、链接 CI 与重复符号守卫，显式使用 `cargo +nightly`、两个 rustflags 和 `--locked`；#43/#44 与 2026-12-23 最终批次均已执行 ON Release 构建。现有 Rust 内核仍走原来的直接 `rustc` 路径。#23 宿主适配已合入，v2 批次已部署到生产 PID 26952。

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

干净克隆/CI 没有 vendor 时，设置 `RUSTFLAGS=-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`，由 crates.io 联网拉依赖并使用 `--locked`。当前 `.github/workflows/gpui-ci.yml` 已按此方式安装 nightly 并构建/测试。

2026-12-21 23:04–23:15 已完成第一波验证：GPUI 冒烟窗真正打开，标题和正文均为 `Tools3000 GPUI`，客户区 440×240，窗口类 `Zed::Window`；手动截图和进程证据见 [19-gpui-build-result.md](19-gpui-build-result.md)。当时日常宿主尚未接入；当前集成状态见本文顶部与 [21-gpui-status-sync.md](21-gpui-status-sync.md)。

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

## 下一步

生产已切换到 GPUI v2，不再处于“切换前”阶段。后续按 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md) 第 5 节和 [12-remaining-improvements.md](12-remaining-improvements.md) 推进：

1. 在隔离 staging 逐项验收 7 页设置、外观/密度实时刷新、启动器 v2 交互、剪贴板筛选/OCR/导出导入、托盘与热键。
2. 验证真实 IME、多显示器/混合 DPI、Everything 路由、`launcher.action` 的 UAC/属性/网页搜索、托盘检查更新、OCR 实际结果与导入导出原生对话框。
3. 验证 `config.restoreBackup` 恢复后重启生效、外部进程修改配置触发 appearance 刷新、交互式截图/长截图与捕获插件实际行为。
4. 保持 PID 26952 与真实配置不动；若后续需重新部署或回退，先获授权并使用 `deploy-backups\v2-20261223-215037\deploy_dist` 备份，再走备份/启动验证。
5. 评估剩余 `search_objects` 副本（BrowserBookmarkIndex / SystemCommandCatalog / GhostDownloadBridge / LinkOpenRules / PinyinEngine）与卸载缓存 5 分钟 TTL。

## 不要做的事

- 不要把 WebView2、`ui/` React 前端、`WebView2Loader` 加回来。
- 不要整包合并上游 v1.6.28–v1.7.13。
- 不要把生产 PID 26952 当作动态验收实例；需要交互验证时使用隔离 staging。
- 不要为了 GPUI 去改用户真实 `config.json`。
- 不要弹设置来“看看现在的界面”；不要停 PID 26952，除非获授权进入重新部署或回退。
- 不要安装或配置代理 / VPN。
- 不要把 `vendor/`、`target/`、`.cargo/config.toml`、截图提交进仓库。
