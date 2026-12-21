# Rust + GPUI 迁移

> 范围更新（2026-12-21 晚）：当前没开的功能不再改造，已从 GPUI 迁移范围舍去；保留与舍去清单、Swarm 分工见 [14-gpui-scope.md](14-gpui-scope.md)。

写于 2026-12-21 21:40（UTC+8）。这是当前未完成任务的交接。日常进程还没有切到 GPUI。

## 用户最新要求

2026-12-21 晚上用户说：

> WebView 我们要全面替换掉去掉，都变成 rust+GPUI

随后又说：

> 你先写好交接文档吧

所以下一任先读完这套交接，再继续 GPUI。不要把 WebView 加回来。也不要整包合并上游 v1.7 的界面树。本仓库要自己接 crates.io 上的 `gpui 0.3.0` / `gpui_platform 0.3.0` 这一路，做成 Tools3000 自己的日常窗。

旧交接写过“不要整包合并 GPUI”。那条针对的是上游另一套界面引擎，避免盖掉当时还能用的原生启动器和窄剪贴板。用户现在明确要求日常界面改成 Rust + GPUI。切换完成前，现有 Win32 窗继续承担 Alt+Space / Win+V / 设置。

切换时仍要守住这些产品约束：

- 剪贴板默认 440×560，预览在外侧，不要加宽，不要把预览画进列表。
- 文件搜索继续交给 Everything。
- 开机和 `--silent` 不弹设置。
- 手势保持关闭。
- 字体继续清楚。现在 Win32 窗走 HarmonyOS Sans SC + DirectWrite 灰阶。GPUI 窗接上后也不要退回发糊的默认字。
- 界面保持现在的深灰玻璃，不要压回近黑。

## 现在实际跑着什么

| 项 | 值 |
| --- | --- |
| 日常进程 | PID **25528**，`deploy_dist\Tools3000.exe --silent`，2026-12-21 20:22:46 起 |
| 日常界面 | 原生 Win32：`NativeCommandWindow` / `ClipboardWindow` / `SettingsWindow` / 托盘原生菜单 |
| GPUI 是否进日常进程 | 没有。`Tools3000.exe` 没有链 `tools3000_ui_gpui` |
| GPUI 冒烟窗口 | 没有编出来。`tools3000_gpui_smoke.exe` 不存在 |

写本文时没有 cargo / rustc / cmake 在跑。不要为了看 GPUI 去停 PID 25528，除非已经准备好替换并重新链接。

## 仓库里已经有的 GPUI 草稿

目录：`D:\project\grok\tools3000\src\ui_gpui\`

| 路径 | 现状 |
| --- | --- |
| `Cargo.toml` | crate `tools3000_ui_gpui`，edition 2021。依赖 `gpui 0.3.0`（`windows-manifest` + `font-kit`）和 `gpui_platform 0.3.0`。同时产出 staticlib/rlib 和冒烟 bin `tools3000_gpui_smoke` |
| `Cargo.lock` | 580 个 `[[package]]`。已写入 `gpui_platform`、`gpui_platform_windows` 等 0.3.0 包。lock 时间 2026-12-21 21:35:07 |
| `src\lib.rs` | C ABI 空壳：`t3k_gpui_start` 只把标记设上并返回 1；toggle/show 都是空函数。没有真正启动 GPUI |
| `src\smoke.rs` | 当前源码走 `gpui_platform::application()`，开一扇 440×240 深灰窗，文字 `Tools3000 GPUI`。这份源码还没有成功编过 |
| `.cargo\config.toml` | 现在指向 `sparse+https://rsproxy.cn/index/`，超时 180 秒。**没有**切到 vendored-sources |
| `vendor\` | 311 个目录，约 288 MB。有 `gpui`，**没有** `gpui_platform` / `gpui_platform_windows` |
| `target\` | 约 1.79 GB。里面有已编过的 `libgpui-....rlib`（44.8 MB，21:20:42），没有冒烟 exe |
| `rust-toolchain.toml` | 没有 |

`src\ui_gpui\` 和 `handoff\` 目前都是未跟踪目录。用户没说提交就不要提交。

CMake 还没有 `ui_gpui` target。现有 Rust 内核仍是 CMake 直接调 `rustc --edition 2021` 编单文件静态库，和 GPUI 这条 cargo 工程是分开的。

## 已经核对过的编译事实

本机工具链：

- 默认 `stable-x86_64-pc-windows-msvc`：`rustc 1.96.0 (ac68faa20 2026-05-25)`
- 已安装 `nightly-x86_64-pc-windows-msvc`：`rustc 1.98.0-nightly (cced03bfd 2026-05-28)`
- rustup 在 `D:\app\rust\rustup`，cargo/rustc 在 `D:\app\rust\cargo\bin`

`gpui 0.3.0` 的 crate edition 是 **2024**。它在 `vendor\gpui\src\app.rs` 里用了 `std::mem::DropGuard`。

1. 用默认 stable 编 `gpui` 失败：`error[E0658]: use of unstable library feature 'drop_guard'`。记录在 `src\ui_gpui\target\release\.fingerprint\gpui-30ba717d465fc522\output-lib-gpui`。
2. 随后改了 vendored 源码：`vendor\gpui\src\gpui.rs` 第 2 行加上 `#![feature(drop_guard)]`。`.cargo-checksum.json` 里 `src/gpui.rs` 的 sha256 已改成 `3a96bf55c7c410a2b458d0bfc8c17a296abcf085161c8edaf13091d3be8f4450`，和当前文件一致。
3. 改完后 `libgpui-e880ec8ddefada3a.rlib` 编出来了，时间 21:20:42。`tools3000_ui_gpui` 的 staticlib 也在同一时刻产出。这说明 **nightly + 这条 feature 补丁** 能把 `gpui` 本身编过。
4. 当时的冒烟程序还在用旧 API。fingerprint `tools3000_ui_gpui-3183022c75f00856\output-bin-tools3000_gpui_smoke` 里记着：
   - `Application::new` 不存在。`gpui 0.3` 要自己提供 platform，可用的是 `Application::with_platform` / `new_inaccessible`。
   - `cx.open_window(...)` 返回的是 `Task<...>`，没有 `.expect()`。
5. 之后把 `smoke.rs` 改成 `gpui_platform::application()`，`Cargo.toml` 加上 `gpui_platform = "0.3.0"`。这一版还没有编成功，因为 `gpui_platform` 没进 vendor，本机 cargo registry 里也没有 `gpui_platform-0.3.0`。

结论：GPUI 窗口还没在这台机器上打开过。不要把 `libgpui.rlib` 当成迁移完成。

## vendor 做到哪一步

crates.io 直连多次超时。后来 `.cargo\config.toml` 改走 rsproxy sparse index。禁止改系统代理，也禁止为了下载去开 VPN。

| 时间（UTC+8） | 结果 |
| --- | --- |
| 20:36 | `cargo vendor` 失败，crates.io 拉 `heck` 超时 |
| 20:42–21:08 | 再次失败，拉 `waker-fn` 超时 |
| 21:08–21:17 | `cargo vendor vendor` 成功，`vendor_exit=0`。当时依赖还只有 `gpui`，vendor 出 311 个 crate |
| 21:20 | `Cargo.toml` / `smoke.rs` 改成依赖 `gpui_platform` |
| 21:20–21:32 | 为补 `gpui_platform` 再跑 vendor，索引更新阶段失败 |
| 21:32–21:37 | 再试 vendor。日志开始 `Locking 268 packages`，并出现 `Adding gpui_platform v0.3.0`。任务中途停掉，vendor 目录里仍然没有 `gpui_platform*` |
| 21:35 | `Cargo.lock` 被更新，已经写上 `gpui_platform*` |

所以现在是：**lock 文件已经知道 gpui_platform，vendor 目录和本机 registry 缓存都还没有这些 crate。** `.cargo\config.toml` 也还没改回 vendored-sources。下一任如果直接 `cargo build --offline`，会缺包。

补 vendor 时继续用项目内的 rsproxy 配置，不要设 `HTTP_PROXY` / `HTTPS_PROXY`。vendor 成功后再把 config 改成：

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
```

改 vendored `gpui` 之后，必须同步 `.cargo-checksum.json`，否则 cargo 会认为 crate 损坏。

## 建议的下一步

按这个顺序做，不要先拆现在能用的 Win32 窗：

1. 确认没有第二个 cargo 在跑。
2. 把 `gpui_platform 0.3.0` 及其 Windows 依赖 vendor 进 `src\ui_gpui\vendor`。
3. 用 nightly 编冒烟程序，先证明这台机器能开出 GPUI 窗：

```powershell
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --bin tools3000_gpui_smoke
```

4. 冒烟窗能开之后，再做启动器、剪贴板、设置。剪贴板保持 440 宽和外侧预览。
5. C ABI 不要继续留空壳。宿主热键现在进的是 `NativeCommandWindow` / `ClipboardWindow` / `SettingsWindow`。
6. 日常入口切过去之前，继续部署现在的 Win32 二进制。切过去之后再编 `Tools3000.exe`，复制到 `deploy_dist`，`--silent` 拉起，并确认进程里仍然没有 WebView2。
7. 每做完能验证的一步，更新本文件和 [01-current-state.md](01-current-state.md) 里的 PID、时间戳、是否已切 GPUI。

CMake 若要接 GPUI，不要沿用现在的 `rustc --edition 2021` 单文件命令。GPUI 需要 `cargo +nightly`。现有剪贴板/内容搜索静态库可以继续走原来的 rustc 路径。

默认 PATH 上的 `rustc` 是 stable 1.96。编 GPUI 必须显式 `+nightly`，或在 `src\ui_gpui` 放 toolchain 文件。不要把整台机器的默认工具链改成 nightly，否则可能影响现有 `tools3000_clipboard_rs` 构建。

## 不要做的事

- 不要把 WebView2、`ui/` React 前端、`WebView2Loader` 加回来。
- 不要整包合并上游 v1.6.28–v1.7.1。
- 不要在冒烟窗都还没编出来时，就把 Alt+Space / Win+V / 设置改去调空的 `t3k_gpui_*`。
- 不要为了 GPUI 去改用户 `config.json`。
- 不要弹设置来“看看现在的界面”。
- 不要提交 git。
- 不要安装或配置代理 / VPN。

