# 架构

本地树是上游 Tools3000 v1.6.27 的自研分支：C++20 宿主 + 插件 DLL + 若干 Rust 静态库。日常热窗口目前仍是原生 Win32。上游 WebView2 前端 `ui/` 已删除。用户最新要求是把日常界面改成 Rust + GPUI，草稿在 `src\ui_gpui\`，还没接进宿主。

## 进程与产物

| 产物 | 作用 |
| --- | --- |
| `Tools3000.exe` | 主进程。托盘、热键、原生启动器/剪贴板/设置 |
| `Tools3000Core.dll` | 核心逻辑，主程序和测试都链它 |
| `Tools3000_Service.exe` | 旧文件索引/内容搜索服务。Alt+Space 的 `file:` **不**走它 |
| `Plugin_*.dll` | 按配置加载的插件 |
| `Tools3000_WindowKit.exe` | 窗口管理辅助进程。用户配置里窗口管理是关的 |
| `ui/` | 已删除。原生设置/剪贴板/启动器不依赖前端资源 |

当前 `deploy_dist\plugins`：

- `Plugin_Capture.dll`
- `Plugin_DialogEnhancer.dll`
- `Plugin_Keycast.dll`（配置关闭，当前进程未加载）
- `Plugin_Search.dll`

`Plugin_Gesture.dll` 已从部署目录拿掉。

插件是否加载看 `/plugins/<id>/enabled`。手势默认 false。搜索、截图、对话框增强当前为 true。

## 原生窗口

主消息窗类名：`Tools3000_MessageWindow`。

| 类名 | 文件 | 说明 |
| --- | --- | --- |
| `Tools3000_NativeCommand` | `src\ui\NativeCommandWindow.*` | Alt+Space 启动器。自绘输入，不用系统 EDIT |
| `Tools3000_NativeCommandEditView` | 同上 | 启动器输入子窗 |
| `Tools3000_ClipboardWindow` | `src\ui\ClipboardWindow.*` | Win+V 历史面板 |
| `Tools3000_ClipboardPreview` | 同上 | 外侧预览 |
| `Tools3000_SettingsWindow` | `src\ui\SettingsWindow.*` | 原生设置，四页 |
| 托盘 | `src\tray\TrayIcon.*` | 图标、溢出、原生右键菜单 |

绘制公共件：

- `src\ui\UiGlass.h`：玻璃、渐变、发丝线
- `src\ui\UiTextDraw.h`：DirectWrite 灰阶字

## 搜索 / 启动器

Alt+Space 在 `main.cpp` 里注册为 `Toggle Search`，默认热键 `Alt+Space`。处理函数在未开“当前文件夹范围”时直接 `NativeCommandWindow::toggleSearch()`。

启动器自己查：

- `InstalledAppIndex`：开始菜单 / AppsFolder / App Paths
- `LauncherFrecencyStore`：`C:\Users\Admin\AppData\Local\Tools3000\launcher_frecency.json`
- `BrowserBookmarkIndex`：`bm:` / `b:`
- `SystemCommandCatalog`：`cmd:`
- 剪贴板：启动器也可切到剪贴板模式（`show(true)`）
- 链接规则：`LinkOpenRules`、`GhostDownloadBridge`

文件类查询不调用 `SearchPipeClient`，只组 Everything 命令行。

`Plugin_Search` 里还有一份 `InstalledAppIndex` 静态单例。启动时插件不再预热自己的应用索引，旧搜索窗真正打开才 warmup。主程序和插件仍是两份，没有合成一份。

配置 `/search/lastKnownTotalRecords` = 2050958，这是旧索引服务留下的计数。日常文件搜索不依赖它。

## 剪贴板

- UI：`ClipboardWindow`
- 逻辑：`src\clipboard\ClipboardManager.*`
- Rust 内核：`src\clipboard\rust_clipboard\`（`store.rs` / `storage.rs` / `model.rs` / `ffi.rs`）
- 数据目录：`C:\Users\Admin\AppData\Local\Tools3000\clipboard\`
  - `history.t3k`
  - `app_meta.json`
  - `blobs\`

Win+V 对应热键名 `Toggle Clipboard`，默认 `Win+V`。当前配置 `singleClickPaste: true`。

Rust 快照：连续写入 400ms 内合并；`Drop` / 正常退出再 `flush_durable`。

## 设置

`SettingsWindow` 左侧分栏，四页：常规 / 剪贴板 / 搜索 / 截图。  
默认尺寸配置结构是 860×640；`config.json` 里上次保存的是 1100×750，位置 730,317。关闭只 `SW_HIDE`。  
`showSettingsWindow()` 仍会 `setConfig`，其中还留着无用的 `devServerUrl = http://localhost:5173`，原生窗不会去加载它。

设置页通过 `ConfigManager` 和 `MessageBridge` 写配置。不要手工用 PowerShell 重写整个 JSON。

## 托盘

`TrayIcon` 创建通知区图标，定时 `tuckIntoOverflow`。  
右键固定原生菜单。菜单项包括：设置、截图、录屏、贴图分组、搜索、历史剪贴板、以管理员身份重启、退出。不再出现「暂停手势」。

## 插件与仍开启的后台能力

当前配置仍开启：

- capture / clipboard / search
- dialog / dialog_enhancer / dialogenhancer
- spotlight

当前关闭：gesture、keycast、quicklook、text expander、keyboard remapper、window manager、file locksmith、picasa、remote。

对话框增强开着，所以日志里会看到大量 `DialogEngine: 候选窗口不是文件对话框`。这是现状，不是今晚新引入的故障。

## Rust 内核

| 路径 | 用途 |
| --- | --- |
| `src\clipboard\rust_clipboard` | 剪贴板存储、去重、快照 |
| `src\service\rust_content` | 内容搜索匹配（旧服务路径） |
| `src\keyboard_remapper\rust_engine` | 键盘重映射（当前关闭） |
| `src\window_kit` | 窗口管理（当前关闭） |
| `src\viewer` | Picasa 风格看图（当前关闭） |
| `src\cli` | CLI / MCP |
| `src\ui_gpui` | 日常界面改 GPUI 的草稿 crate。还没被 CMake 或 `Tools3000.exe` 引用 |

日常启动器、剪贴板与设置已切到 GPUI v2（见 [04-ui.md](04-ui.md) 与 [13-gpui-migration.md](13-gpui-migration.md)）；Win32 窗仅保留回退。改剪贴板落盘策略时才动 `store.rs`。

## 配置与数据根

`WinUtils::getAppDataDirectory()`：

1. 环境变量 `TOOLS3000_DATA_ROOT`（绝对路径）
2. exe 旁的 `.tools3000` / `data` / `portable_data` / `portable.flag`
3. 否则 `%LOCALAPPDATA%\Tools3000`

当前 `deploy_dist` 没有 `portable.flag`，也没有旁路 `data` 目录，所以数据根是：

`C:\Users\Admin\AppData\Local\Tools3000`

配置文件：`...\config\config.json`  
日志：`...\logs\tools3000.log`  
功能计数：`...\stats\feature-use.json`

## 更新

`UpdateChecker` 默认 `/update/channel` = `local`。只看 exe 旁 `update.json` 或数据目录 `updates\manifest.json`。写本文时这两处都不存在，本地通道会报已是当前版本。不要把默认通道改回 upstream。

## 旧 WebView 入口

旧实现已拆除：

- `--show-search` 和性能基线 `search-first-open` 改开原生启动器
- `SearchWindow` / `QuickLookWindow` / `TrayWindow` 只保留空壳和测试用静态函数
- 产品不再链接 WebView2Loader，也不再同步 `ui/dist`

日常接手不要把 WebView2 加回来。用户现在要求日常界面改 Rust + GPUI，不要把空的 `t3k_gpui_*` 先接到热键上。
