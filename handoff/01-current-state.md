# 当前状态

核对时间：2026-12-21 21:40（UTC+8）。日常进程仍是今晚 20:22 部署的原生 Win32 版本。WebView 已从产品和部署目录拿掉。Rust + GPUI 只做到草稿，还没进这个进程。

## 正在跑的程序

| 项 | 值 |
| --- | --- |
| 可执行文件 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` |
| 参数 | `--silent` |
| PID | 25528 |
| 启动时间 | 2026-12-21 20:22:46 |
| 提升 | 启动日志 `elevated=true` |
| exe 时间戳 | 2026-12-21 20:22:40 |
| exe 大小 | 2928128 字节 |
| Core DLL | `deploy_dist\Tools3000Core.dll`，2026-12-21 20:21:53，4298752 字节 |
| Search 插件 | `deploy_dist\plugins\Plugin_Search.dll`，2026-12-21 20:22:25，1012224 字节 |
| Capture 插件 | `deploy_dist\plugins\Plugin_Capture.dll`，2026-12-21 20:22:31，5966848 字节 |
| DialogEnhancer 插件 | `deploy_dist\plugins\Plugin_DialogEnhancer.dll`，2026-12-21 20:22:25，623104 字节 |
| Keycast 插件 | `deploy_dist\plugins\Plugin_Keycast.dll`，2026-12-21 20:12:58，208384 字节。配置关闭，当前进程未加载 |
| Service | `deploy_dist\Tools3000_Service.exe`，仍是 2026-12-20 21:45:12。本轮没重编 Service |
| WindowKit | `deploy_dist\Tools3000_WindowKit.exe`，仍是 2026-12-06 20:25:53，本轮没重编 |
| 同次构建目录 | `D:\project\grok\tools3000\build\bin\Release\` |
| 工作集 / 私有字节 | 21:40 闲置约 16 MB / 104 MB。工作集会被修剪，不能当成打开窗口后的占用 |

同目录还有 `build\bin\Release\Tools3000.exe`，时间戳和大小与 `deploy_dist` 一致。

`dumpbin /DEPENDENTS` 看过当前 `Tools3000.exe`：依赖 `Tools3000Core.dll`、D2D、DirectWrite 和系统 DLL，没有 `WebView2Loader.dll`。

开机计划任务：`\Tools3000\Autorun for Admin`，状态 Ready，命令：

`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 里没有 Tools3000。

## `--silent`

`src\main.cpp`：

- 带 `--silent` 或 `--autostart` 启动时，`quietBoot` 为真，启动阶段不弹设置。
- 程序已经在跑时，第二个实例如果带 `--silent` 或 `--autostart`，直接退出，不再广播“把设置叫到前台”。
- 程序已经在跑时，第二个实例**不带** `--silent`，会给已有实例发 `WM_TOOLS3000_SHOW_SETTINGS`，把设置叫出来。这是故意留下的入口。

写本文时设置窗口没有创建。启动器窗已创建但隐藏。剪贴板窗在这次 20:22 启动后还没有创建。不要为了核对去启动第二个不带 `--silent` 的实例。

## 托盘与溢出

- 配置里没有 `/general/hideTrayIcon`，代码默认 `false`，托盘图标显示。
- `HKCU\Control Panel\NotifyIconSettings` 里，`deploy_dist\Tools3000.exe` 对应项的 `IsPromoted = 0`。用户要图标待在通知区 `^` 溢出里。
- `src\tray\TrayIcon.cpp` 的 `tuckIntoOverflow()` 会把 `IsPromoted` 写回 0。资源管理器有时会先写成 1，稍后定时器再收回。
- 托盘右键：`TrayWindow::canUseWebViewMenu()` 固定返回 `false`，所以走 `showNativeContextMenu`。按住 Shift 也会走原生菜单。
- 托盘左键默认动作来自 `/general/trayLeftClickAction`，代码默认值是 `"screenshot"`。当前配置没有这个键，所以左键单击会走截图。打开设置用右键菜单「设置」，或双击（仅当左键动作是 `double_click` 时）。
- 托盘菜单里是「搜索」，没有「暂停手势」。

## 剪贴板 440×560 与外侧预览

源码默认：

- `ClipboardWindow` / `ClipboardManager`：宽 440 dip，高 560 dip。宽被夹在 360–480。
- 当前 `config.json` 的 `clipboard` 只有 `enabled` 和 `singleClickPaste`，没有自定义宽高，所以用默认 440×560。
- 预览窗类名 `Tools3000_ClipboardPreview`。宽 292 dip；图片高 328 dip，其它 180 dip。
- 预览出现在剪贴板窗口**右侧外侧**，间距 8 dip。右侧放不下时改到左侧。悬停优先，否则跟选中行。预览不压列表。
- 窗口类名：`Tools3000_ClipboardWindow`。

本轮实拍是 `ui-review\native-launcher.png`、`native-clipboard.png`、`native-preview.png`、`native-settings.png`（2026-12-21 20:13–20:14）。剪贴板实测 440×560，预览在列表外侧。21:40 没有重新打开这些窗去量像素。

## 原生 Win32 界面

日常窗口都是原生 Win32，不创建 WebView2：

| 窗口 | 类名 | 源文件 |
| --- | --- | --- |
| 启动器 | `Tools3000_NativeCommand` | `src\ui\NativeCommandWindow.cpp` |
| 剪贴板 | `Tools3000_ClipboardWindow` | `src\ui\ClipboardWindow.cpp` |
| 剪贴板预览 | `Tools3000_ClipboardPreview` | 同上 |
| 设置 | `Tools3000_SettingsWindow` | `src\ui\SettingsWindow.cpp` |
| 托盘菜单 | 原生 `TrackPopupMenuEx` | `src\tray\TrayIcon.cpp` |

`SettingsWindow.cpp` 开头写明不创建 WebView2。`navigateTo` 会按路径跳到常规 / 剪贴板 / 搜索 / 截图四页之一。

旧 WebView 窗口实现已换成空壳，产品不再链接 WebView2Loader：

- `SearchWindow::show` 改开原生启动器。
- `QuickLookWindow` 全部空操作。
- `TrayWindow` 不再创建菜单窗，右键继续走原生菜单。
- `ui/` 前端、`deploy_dist\ui`、`webview2_data`、`packages\Microsoft.Web.WebView2.*` 已删除。
- `src\ui` 里还留着测试用的 `WebViewEnvironmentManager` / `WebViewSuspend` / `WebViewOriginPolicy.h` 等文件，产品路径不再创建 WebView。

当前进程模块列表里没有 WebView2 / msedge / EmbeddedBrowser。

用户最新要求是把日常界面改成 Rust + GPUI。这件事还没做完，见 [13-gpui-migration.md](13-gpui-migration.md)。在 GPUI 窗真正接上之前，Alt+Space / Win+V / 设置继续走上面这些 Win32 窗。

## DirectWrite 与字体

- 文字绘制：`src\ui\UiTextDraw.h`。DirectWrite + D2D，`D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE`，不用 ClearType。
- 字体名：`HarmonyOS Sans SC`。本机 `C:\Windows\Fonts\` 有 `HarmonyOS_Sans_SC_Regular.ttf`、`Medium`、`Bold`。
- 设置页 GDI 字体若实际 face 不是 HarmonyOS Sans SC，会退到 `Microsoft YaHei UI`。
- 启动器 `MixedText` 仍用 GDI 字体对象做分段，但真正画字走 `uiText().draw`（DirectWrite）。测量走 `uiText().caretEdges`。
- `UiTextDraw` 会缓存 `IDWriteTextFormat`。

## UiGlass

- 文件：`src\ui\UiGlass.h`（头文件，不要再拆 `.cpp`）。
- 剪贴板、启动器、设置、预览都走它：纵向渐变、圆角玻璃、搜索胶囊、选中行、两端淡出的 `hairlineH` / `hairlineV`。
- D2D 失败时 GDI 兜底。发丝线不要改回满宽实心 `MoveToEx` / `LineTo` 灰线。
- 窗口圆角和深色标题栏：`applyLiquidGlassChrome`。

当前色板（`UiGlassTokens`）：

| 名字 | RGB | 约 hex |
| --- | --- | --- |
| BgTop | 44,44,48 | `#2C2C30` |
| BgBottom | 32,32,36 | `#202024` |
| Bg | 36,36,40 | `#242428` |
| Sidebar | 28,28,32 | `#1C1C20` |
| Card | 52,52,58 | `#34343A` |
| Tile（设置卡片实际用这个） | 50,50,56 | `#323238` |
| Field | 58,58,64 | `#3A3A40` |
| Selected | 64,64,72 | `#404048` |
| ChipOn | 72,72,80 | `#484850` |
| Text | 245,245,247 | `#F5F5F7` |
| Muted | 174,174,180 | `#AEAEB4` |
| Accent | 10,132,255 | `#0A84FF` |
| Danger | 255,69,58 | `#FF453A` |

旧交接写过设置背景 `#26262A`、搜索条 `#3A3A40`。以当前 `UiGlassTokens` 和各窗口实际调用为准。

## 插件加载（当前进程）

已加载：Capture、DialogEnhancer、Search。  
磁盘上有但未加载：Keycast。Gesture 插件已从 `deploy_dist\plugins` 拿掉。

`/gesture/enabled` 与 `/plugins/gesture/enabled` 都是 false。即使配置被改 true，`PluginManager` 也不加载手势插件。

## Everything

- 使用中的安装：`C:\Program Files (x86)\Everything\Everything.exe`（存在）。
- `C:\Program Files\Everything\Everything.exe` 不存在。
- 2026-12-21 21:40 仍是两个 Everything 进程：PID 3120（`Everything.exe -svc`，8:45:41 起）和 PID 11248（10:59:55 起）。没有动它们。

## 日志

本次启动日志级别是 **info**。日志文件：`C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log`。

## 源码与部署是否一致

写本文时，20:22 那次清理已经编进 `deploy_dist\Tools3000.exe`。之后只做了 GPUI 草稿和交接文档，没有重新链接日常 exe。

若之后有人改了源码但没重新链接，以文件时间戳为准，不要假设 exe 已包含新改动。
