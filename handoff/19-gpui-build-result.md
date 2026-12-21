# GPUI 第一波构建与冒烟结果

核对时间：2026-12-21 23:15（UTC+8）。工作目录：`D:\project\grok\tools3000\src\ui_gpui`。

## 结论

- `gpui_platform 0.3.0`、`gpui_platform_windows 0.3.0` 及其锁定依赖已完整 vendor 到本地（`vendor/` 被 `.gitignore` 忽略，不提交）。
- 采用**未修改的上游 gpui 0.3.0 + nightly rustflags**：`-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`。不再修改 vendor 里的 `gpui` 源码，也不把 vendor 提交进仓库。
- `cargo +nightly build --release --bin tools3000_gpui_smoke --offline --locked` 成功，产物存在。
- 冒烟窗已在本机真正显示：标题和正文均为 `Tools3000 GPUI`，客户区 **440×240**，深灰背景；`scripts/verify-gpui-smoke.ps1` 的窗口标题/几何/关闭检查通过（exit 0）。
- 原有 `Tools3000.exe` PID **25528** 全程保持运行，未打开设置窗。
- 日常宿主尚未接入 GPUI；本结果只证明 GPUI 地基和冒烟窗可用。

## 环境与进程

- 默认工具链保持 `stable-x86_64-pc-windows-msvc`，未修改机器默认工具链。
- 构建显式使用 `nightly-x86_64-pc-windows-msvc`：
  - `cargo 1.98.0-nightly (fbb61be30 2026-05-26)`
  - `rustc 1.98.0-nightly (cced03bfd 2026-05-28)`
- 开始前只有 `Tools3000.exe` PID 25528，没有 cargo/rustc。
- 未设置 `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` / `NO_PROXY`，未使用 VPN 或代理。

## 为什么用 rustflags 而不是改 vendor

上游 `gpui 0.3.0` 在 `src/app.rs` 使用 `std::mem::DropGuard`，但 crate 根没有 `#![feature(drop_guard)]`；stable 编译失败，nightly 也需要该 feature gate。`gpui-macros` 还在 `derive_inspector_reflection.rs` 使用 `str::trim_prefix`（`trim_prefix_suffix`），dev/test 构建也会触发。

- 早期曾直接修改本地 `vendor/gpui/src/gpui.rs` 并同步 `.cargo-checksum.json`，但 vendor 不提交，干净克隆/CI 会丢失补丁。
- 最终改为在 nightly 下传 `-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`，让 rustc 给每个 crate 注入这两个 feature gate。已在干净临时目录用未修改的上游 gpui 验证：`cargo build --release --locked --offline` 成功，冒烟 exe 也能开窗。
- 注意：rustflags 与 crate 内已有的同名 `#![feature(...)]` 会报 `duplicate_features`，所以 vendor 中的 gpui/gpui-macros 必须保持上游未修改。

## 本地 vendor 与配置（不提交）

`vendor/`、`target/`、`src/ui_gpui/.cargo/config.toml` 都在 `.gitignore` 中，只用于本机离线构建，不进入 Git/PR。

本机 `.cargo/config.toml` 当前为：

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"

[build]
rustflags = ["-Zcrate-attr=feature(drop_guard)", "-Zcrate-attr=feature(trim_prefix_suffix)"]

[http]
timeout = 180
```

`vendor/`：579 个 crate 目录，对应 `Cargo.lock` 的 580 个 package（含根 crate）；`gpui`、`gpui_platform`、`gpui_platform_windows` 均已存在，且 `gpui` 保持上游未修改。

干净克隆/CI 没有 vendor 时，使用 crates.io（或本机 rsproxy 缓存）并显式设置 rustflags：

```powershell
$env:RUSTFLAGS = "-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)"
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --locked --bin tools3000_gpui_smoke
cargo +nightly test --locked --manifest-path Cargo.toml
```

CI 工作流（PR #3）采用同一 rustflags，不依赖提交的 vendor。

## 编译实际执行

```powershell
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --bin tools3000_gpui_smoke --offline --locked
```

结果：退出码 0，`Finished release profile [optimized]`，耗时 1m 46s。日志：`target/build-gpui-unpatched.log`。

产物：

- 路径：`target/release/tools3000_gpui_smoke.exe`
- 大小：10,684,416 字节
- 时间：2026-12-21 23:14:55
- SHA-256：`819C330652A9E60EE502F1CECCF6903944311B1959C267F21E836D97132007B7`

## 冒烟实际验证

### 手动窗口证据（Foundation 子任务）

使用 Win32 `GetWindowRect` / `GetClientRect` / `GetClassName` / `IsWindowVisible` 核对并截图：

- `target/smoke-window-evidence.json`
- `target/smoke-window.png`

实测值：

| 项 | 值 |
| --- | --- |
| 窗口类名 | `Zed::Window` |
| 标题 | `Tools3000 GPUI` |
| 客户区 | 440×240 |
| 外框 | 456×279（含标题栏和边框） |
| 背景 | 深灰 `#242428` |
| 正文 | `Tools3000 GPUI` |

截图已人工查看：标题栏和窗口正文均为 `Tools3000 GPUI`，深灰背景。

### 脚本复验

```powershell
pwsh -NoProfile -File D:\project\grok\tools3000\scripts\verify-gpui-smoke.ps1 `
  -ScreenshotPath D:\project\grok\tools3000\test-output\gpui-smoke-verify.png
```

结果：exit 0，标题 `Tools3000 GPUI`、类 `Zed::Window`、客户区 440×240 DIP（DPI 96）、外框 456×279、进程优雅关闭。

已知限制：该脚本当前的可选截图用 `CopyFromScreen`，若冒烟窗被其他窗口遮挡会截到前台其他窗口；截图前的前台校验/置前修复正在单独 PR 跟进。窗口标题、几何和关闭验证不受此限制影响。

## 剩余问题

- `src/lib.rs` 的 `t3k_gpui_*` C ABI 仍是空壳，没有真正启动 GPUI runtime。
- CMake 尚无 `ui_gpui` target，日常 `Tools3000.exe` 没有链接或调用 GPUI；后续 CMake 接入必须给 cargo 传 `RUSTFLAGS=-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`（或等效 `--config build.rustflags`）。
- Alt+Space、剪贴板、设置仍由当前 Win32 原生窗承担；本次没有切换宿主，也没有部署到 `deploy_dist`。
- 本次只验证了一扇手工打开的冒烟窗，尚未验证 GPUI 字体清晰度、多窗、托盘、热键、C++/Rust 消息桥和长期运行。
