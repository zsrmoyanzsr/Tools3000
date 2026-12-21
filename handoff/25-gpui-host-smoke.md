# GPUI 假宿主窗口冒烟验收

日期：2026-12-22。分支：`feat/gpui-host-smoke`。基线：`integration/gpui` /
`f9de3c98285315f616597107d1c672cfbc6e28be`。

## 用法

在仓库根目录执行（PowerShell）：

```powershell
Push-Location src/ui_gpui
cargo +nightly test --locked --offline --lib
cargo +nightly build --release --locked --offline --bin tools3000_gpui_host_smoke
Pop-Location

pwsh -NoProfile -File scripts/verify-gpui-host-smoke.ps1
```

只打开一个窗口或延长观察时间：

```powershell
.\src\ui_gpui\target\release\tools3000_gpui_host_smoke.exe --windows launcher --hold-ms 3000
pwsh -NoProfile -File scripts/verify-gpui-host-smoke.ps1 -Windows settings -HoldMs 2000
```

`--windows` 支持 `all` 或逗号分隔的 `settings,launcher,clipboard`；脚本始终按
settings → launcher → clipboard 顺序验收。`--hold-ms` 范围 500–60000，默认
1500。`--everything-failure` 让 mock `launcher.activate` 的 Everything 分支返回
失败；它只影响 mock 响应，不调用真实 Everything。

可选截图（不写入仓库）：

```powershell
pwsh -NoProfile -File scripts/verify-gpui-host-smoke.ps1 -ScreenshotDirectory "$env:TEMP\t3000-gpui-host-smoke"
```

验证脚本退出码：0=PASS，1=断言/清理失败，2=环境或前置条件错误。`-DryRun` 只检查
路径和参数，不开窗。

## 实现与覆盖

- 新增独立 Rust bin，链接本 crate 的真实 GPUI runtime，通过版本化 C ABI 启动，
  不加载 `Tools3000.exe`、不读写 `config.json`、不访问真实剪贴板或索引。
- `on_ready` 校验 ABI 1 与 capabilities `0b111`；`on_fatal`、`on_visibility`、
  `on_stopped`、`on_quit_requested` 均接入。退出请求只记录，不直接结束进程。
- `invoke_host` 在回调内复制 method/params，使用 `Weak<Shared>` 异步处理后通过
  `t3k_gpui_host_response` 回复。`request_id == 0` 的事件不回复。
- mock `launcher.query` 返回 12 条完整 `LauncherRow`（超过 8 条可见行）；
  `launcher.activate` 支持普通成功和可配置 Everything 失败。
- mock `settings.get` 返回完整五段 `SettingsState`；`settings.update` 校验
  协议允许的 method 后返回成功，不持久化。
- mock clipboard 覆盖 `getSettings`、`query`、`getItem`、`pasteItem`、
  `togglePin`、`deleteItem`、`openLocation`；列表使用完整 `ClipboardItem` 字段。
- 另实现 launcher 实际依赖的 `search.getSettings`，返回默认分类和 blur 策略。
- 每个窗口等待真实可见事件后保持指定时间，再 post hide 并等待隐藏事件；最后
  `request_stop` / `wait_stopped`，要求 `app.stopped exitCode=0`。
- 脚本仅枚举 `Process.Start` 返回 PID 的顶层窗口，要求 `Zed::Window` 类，按
  `GetDpiForWindow` 将客户区换算为 DIP。settings 验证 860×640、clipboard
  440×560、launcher 宽 640（八行结果高度 478）；容差为 3 DIP 或 1%。
- launcher 的 640 DIP 是 GPUI/外框宽度；96 DPI 下实测外框 640×478、客户区
  624×470。settings/clipboard 按客户区验收。
- 脚本同时检查该 PID 的窗口/子窗口类与已加载模块，拒绝 WebView2、msedge、
  EmbeddedBrowser、Chromium/Firefox 浏览器宿主痕迹；不按进程名枚举或杀进程。
- 清理只针对启动时记录的 PID；显式拒绝 PID 25528。先尝试主窗口/WM_CLOSE，
  超时也只 `Kill()` 这个自有进程对象。

## 实测

2026-12-22，在交互式 Windows 桌面、96 DPI 下运行 release bin 与验证脚本：

| 窗口 | 类 | 客户区（px / DIP） | 外框（px） | 结果 |
| --- | --- | --- | --- | --- |
| settings | `Zed::Window` | 860×640 / 860×640 | 876×679 | PASS，标题 `Tools3000 设置` |
| launcher | `Zed::Window` | 624×470 / 624×470 | 640×478 | PASS，外框宽 640 DIP |
| clipboard | `Zed::Window` | 440×560 / 440×560 | 456×568 | PASS |

- 自有 smoke PID 16460；harness 与 verifier 退出码均为 0。启动/隐藏事件按
  settings → launcher → clipboard 顺序出现，最后 `app.stopped exitCode=0`。
- 实际 host 调用：`app.ready`、`settings.get`、`window.visibility`、
  `search.getSettings`、`launcher.query`、`clipboard.getSettings`、
  `clipboard.query`、`app.stopped`；所有 request 的异步 ABI response 均成功。
- 该 PID 未发现 WebView2/msedge/EmbeddedBrowser/Chromium/Firefox 模块或窗口类。
- 生产 PID 25528 在运行前后均存在且未被操作；未读写真实配置或 deploy_dist。
- 已用 `PrintWindow(..., PW_RENDERFULLCONTENT)` 生成三张临时 PNG，但返回的
  图像为空白，因此这些截图**不作为渲染成功证据**，也未提交。临时目录示例：
  `%TEMP%\t3000-gpui-host-smoke-168e65d890e247b7ae97f42605129f35`。

验证结果：

- `cargo +nightly test --locked --offline --lib`：92 passed，0 failed，1 ignored。
- `cargo +nightly test --locked --offline --bin tools3000_gpui_host_smoke`：
  14 passed，0 failed（含复用 Rust DTO 模型的契约测试）。
- `cargo +nightly build --release --locked --offline --bin tools3000_gpui_host_smoke`：PASS。
- `scripts/verify-gpui-host-smoke.ps1` AST 解析与 `-DryRun`：PASS。
- `pwsh -NoProfile -File scripts/verify-gpui-host-smoke.ps1 -ScreenshotDirectory <temp>`：PASS。
- 最终不带截图的 `pwsh -NoProfile -File scripts/verify-gpui-host-smoke.ps1`：PASS，
  自有 PID 19916，窗口尺寸与事件流同上。

## 未验证项

- 本 harness 不验证真实 C++ host adapter、Everything 服务、文件打开、剪贴板
  系统权限或真实设置持久化；这些仍属于宿主集成验收。
- 自动开窗路径实际触发 settings.get、launcher.query/search.getSettings、
  clipboard.getSettings/query。其余 mock 方法由 bin 单测验证 DTO/返回结构，
  未通过鼠标或键盘逐项触发真实 UI 动作。
- 未测试非 96 DPI、多显示器不同缩放、远程桌面/无交互会话，以及设置页所有
  子页和视觉细节。脚本的 DPI 换算与尺寸容差为这些环境预留，但不等同于实测。
- 未运行完整 `Tools3000.exe`、C++/CMake 构建或生产部署；未合并 PR。
- 额外用 debug bin 打开 launcher 时，现有 `launcher.rs` 在 prepaint 阶段调用
  `Window::paint_quad`，触发 GPUI 的“only during paint”断言并终止。release
  构建未触发该断言且上述窗口验收通过；本任务遵守范围未修改 launcher。
