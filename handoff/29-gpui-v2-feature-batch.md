# GPUI v2 功能批次、验证与生产部署记录（PR #59–#65）

日期：2026-12-23（Asia/Shanghai）。

> 性质：本批功能、验证与生产部署记录。PR 列表与源码改动来自已合并到 `integration/gpui` 的 #59–#65；带具体数字的结果来自本机实际执行，未执行的交互与环境矩阵标为 **NOT RUN**。
>
> GitHub 集成头：`integration/gpui` = `7186f15c2f2c35c77a150494502e07a0ae90b6b9`。
>
> 本地构建基线：`feat/gpui-v2-final` = `90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc`；其 tree 为 `2d9555ab86934462241a3a1fca93fd9f936c52ba`，与 GitHub `7186f15` 的 tree 校验一致。

## 1. 范围与工作区

| 项目 | 值 |
| --- | --- |
| 集成远端 | `zsrmoyanzsr/Tools3000` / `integration/gpui` |
| 集成头 | `7186f15c2f2c35c77a150494502e07a0ae90b6b9` |
| 本地对象库基线 | `90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc`（`feat/gpui-v2-final`） |
| 本地 tree | `2d9555ab86934462241a3a1fca93fd9f936c52ba` |
| 文档 worktree | `D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-v2-docs` |
| 文档分支 | `docs/gpui-v2-sync`，从 `90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc` 切出 |
| 本次文档改动范围 | 仅 `handoff/**` |

本次同步不依赖 `git fetch`，不改源码、脚本、配置、`deploy_dist` 或生产进程。GitHub 集成头以本任务给定的 `7186f15` 为基线；本地验收和构建使用树等价的 `90ee82c`。

## 2. 本批 PR（全部已合并到 integration/gpui）

| PR | 主题 | 主要模块 |
| --- | --- | --- |
| #59 | `feat(gpui): clipboard v2 quick paste, filters, OCR and history transfer` | `clipboard.rs`、`clipboard_model.rs` |
| #60 | `feat(gpui): launcher v2 pins, quick actions, calculator and category chips` | `launcher.rs`、`launcher_model.rs` |
| #61 | `feat(host): GPUI v2 settings, launcher and clipboard backend` | `main.cpp`、`GpuiHostAdapter.h`、`InstalledAppIndex.cpp`、`LauncherBackend.h`、`ClipboardManager.*`、`TrayIcon.*`、`PROTOCOL.md`、`test_search.inc` |
| #62 | `feat(gpui): settings v2 pages, hotkeys, about and theme system` | `settings_model.rs`、`settings.rs`、`settings/window.rs`、`settings/input.rs`、`theme.rs`、`ui_kit.rs`、`tests/settings_model.rs` |
| #63 | `fix(gpui): route spotlight.updateSettings from GPUI settings` | GPUI host 路由与 `PROTOCOL.md` |
| #64 | `perf(core): shared app index, non-blocking uninstall lookup and async screenshot copy` | `InstalledAppIndex.cpp/.h`、`UninstallCommandCache`、`ScreenCapture.cpp` |
| #65 | `feat(gpui): apply appearance themes and density to launcher and clipboard` | 多窗 `theme::palette()`、密度与 `appearance.changed` 刷新、原生标题栏 |

### 2.1 #59 剪贴板 v2

- `Alt+1..9` 数字快捷粘贴，前 9 行显示对应徽标。
- “收藏”筛选：使用 host 返回的 `kind=pinned`，并以客户端 `pinned` 状态兜底。
- 来源应用筛选，使用 `sourceApp`。
- 图片 OCR：新增 `clipboard.ocr`，包含加载/失败/重试状态；过期响应丢弃，识别后可复制文字。
- 历史导出/导入：新增 `clipboard.exportHistory` / `clipboard.importHistory`，使用原生对话框；取消不算失败，导入完成后刷新列表。

### 2.2 #60 启动器 v2

- 分类 chips：全部 / 应用 / 文件 / 书签；支持点击与 `Ctrl+Tab` / `Ctrl+Shift+Tab`。
- 固定置顶：`launcher.pin`，行 JSON 增加 `pinned`，支持 `Ctrl+P` 与右键。
- 上下文菜单：右键 / `Menu` / `Shift+F10`，包含打开、以管理员身份运行（仅 `exe` / `lnk` / `msi` / `bat` / `cmd`）、打开位置、复制路径/名称（GPUI clipboard）、固定/取消固定、属性。
- 内联计算与单位换算：以 `=` 或明显算式触发，支持 `+ - * / ^ % ( )`、一元负号和 `sqrt` / `abs` / `round`；单位换算覆盖长度、重量、温度、数据、时间。
- `?query` 网页搜索行，调用 `launcher.action webSearch`。
- 选中行详情条。
- 保持 640 dip 宽、最多 8 行、滚动以及 Everything `Ctrl+Enter` 语义。

### 2.3 #61 宿主与后端 v2

- `settings.get` 全量扩展：包含剪贴板全部新字段、`hotkeys`、`spotlight`、`dialogEnhancer`、`pluginList`（仅 `capture` / `search` / `clipboard` / `dialogenhancer` / `spotlight`，不含 dropped 功能）、`appearance` 与 `about`。
- 新宿主方法：
  - `hotkey.getAll` / `hotkey.check` / `hotkey.rebind`
  - `plugins.getAll` / `plugins.setEnabled`
  - `dialog.updateConfig`
  - `appearance.update`：持久化 `/ui/appearance/*`，广播 `appearance.changed`，并在 ready 时推送当前外观
  - `app.about` / `app.openConfigDir` / `app.openLogDir` / `app.checkUpdate`
  - `config.listBackups` / `config.createBackup` / `config.restoreBackup`
  - `launcher.pin` / `launcher.action`（`runAsAdmin` / `openLocation` / `properties` / `webSearch` / `openUrl`，后台线程执行）
  - `clipboard.ocr`（`Windows.Media.Ocr` 后台线程执行并异步应答）
  - `clipboard.exportHistory` / `clipboard.importHistory`（默认原生对话框、JSON 校验、图片以 PNG base64 保存）
- `GpuiHostAdapter` 支持 `{"__deferred":true}` 延迟应答，并按 generation、started、exiting 校验，避免过期响应落到新会话。
- 启动器 `/search/launcherPins` 持久化；行 JSON 增加 `pinned`；应用查询置顶去重；空查询返回 pinned + 最近；file/bookmark 查询不受影响。
- `clipboard.query` / `clipboard.getItem` 恒含 `sourceApp`。
- `clipboard.updateSettings` 全字段热更新。
- 托盘显示当前热键，并新增“检查更新”入口。

### 2.4 #62 设置、快捷键、关于与主题系统

- 设置扩展为 7 页：常规、剪贴板、搜索、截图、外观、快捷键、关于，并保留退出入口。
- 外观页：深色/浅色/跟随系统 × 蓝/紫/翠绿/琥珀/玫红 × 舒适/紧凑。
- 快捷键总表：`hotkey.getAll` 过滤、`hotkey.check` 冲突检测、`hotkey.rebind`、恢复默认、清空禁用。
- 关于页：版本/通道/路径、检查更新、打开配置/日志目录、立即备份、备份列表与恢复。
- 剪贴板页补齐粘贴队列、排除应用、纯文本优先、窗口位置模式、`maxImageMb`、`keepOpenAfterDrag` 等。
- 补齐 Spotlight 开关、对话框增强 8 项、插件开关（仅允许允许列表内的 id）。
- `theme.rs` 新增 `Appearance`、`ThemeMode`、`Accent`、`Density`、`Palette`、`palette()`、`palette_for()`、`set_appearance()`、`density_scale()`：
  - 深色与浅色配色按 AA 对比度处理；
  - 紧凑密度缩放为 `0.82`；
  - `system` 模式读取 `AppsUseLightTheme`；
  - 保留原有 `Theme::*` 深色常量。

### 2.5 #63 Spotlight 设置修复

- 补上 GPUI host 对 `spotlight.updateSettings` 的路由，修复设置页 Spotlight 开关报 unknown method。
- 该路由仅接受 `{enabled:bool}`；`PROTOCOL.md` 补充对应方法说明。

### 2.6 #64 性能与核心共享

- `InstalledAppIndex.cpp/.h` 移入 `Tools3000Core`，使用 `TOOLS3000CORE_API` 导出；`Tools3000.exe` 与 `Plugin_Search.dll` 共享同一实例。
- `SearchPlugin` shutdown 不再关闭共享索引；`search_objects` 移除该索引源。
- `UninstallCommandCache` 改为只读快照 + 后台 worker，TTL 为 5 分钟；查询不等待注册表扫描。
- `ScreenCapture.cpp` 增加 FIFO 异步剪贴板复制 worker：
  - continuation 通过 epoch 校验；
  - 保持保存 → 复制 → toast → 历史 → OCR 顺序；
  - `copyToClipboard=false` 不入队；
  - shutdown 排空队列并 join。
- 新增相关测试；`Tools3000Tests_Search.exe` 全量 135/135，通过。
- `Tools3000Tests_Capture.exe --gtest_filter='CaptureDeliveryPolicyTest.*'` 为 1/1。
- `dumpbin` 确认 `Plugin_Search` 从 `Tools3000Core` 导入 `InstalledAppIndex`，`Tools3000.exe` 从 Core 导入 `LauncherBackend`。

### 2.7 #65 外观与密度应用到启动器和剪贴板

- 多窗 palette 化：启动器、剪贴板的颜色改为从 `theme::palette()` 获取。
- 密度应用到行高、内边距、间距、搜索栏、页脚、分组头、菜单、预览与 OCR 面板；固定尺寸保持不变：
  - 启动器 640 dip 宽、最多 8 行；
  - 剪贴板 440×560；
  - 外侧预览 292 dip 宽（图片高 328，其他 180）。
- 设置宿主处理 `appearance.changed` 后刷新启动器、剪贴板及预览窗。
- 新增 `theme::appearance_revision()`。
- 原生标题栏跟随主题：浅色主题关闭 DWM dark titlebar，属性 20 不可用时回退属性 19。

## 3. 本机验证证据

### 3.1 最终合并树（本地 `feat/gpui-v2-final` = `90ee82c`）

- `cargo +nightly test --locked --offline`：
  - lib：185 passed（1 ignored）
  - host_smoke：26
  - smoke：0
  - clipboard_model：18
  - launcher_model：15
  - settings_model：19
  - theme：23
  - 命令全部通过。
- GPUI ON 的 CMake Release 构建 `Tools3000` 成功，并带出 3 个插件。
- `Tools3000Tests_Search.exe --gtest_filter='Launcher*:InstalledAppIndex*'`：16/16 通过。

### 3.2 #64 子任务验证

- `Tools3000Tests_Search.exe` 全量：135/135 通过。
- `Tools3000Tests_Capture.exe --gtest_filter='CaptureDeliveryPolicyTest.*'`：1/1 通过。
- `dumpbin` 导入校验：`Plugin_Search` 从 `Tools3000Core` 导入 `InstalledAppIndex`，`Tools3000.exe` 从 Core 导入 `LauncherBackend`。

### 3.3 隔离 staging 实窗验证（`v2-final-staging`）

使用 `TOOLS3000_DATA_ROOT` 隔离数据根，不接触生产实例和真实配置。

- `verify-v2-final-staging`：
  - `gpui-silent` / `auto-silent` 无可见窗口，正常退出，`exit 0`。
  - `gpui-show-search` 出现 1 个可见 `Zed::Window`，正常退出，`exit 0`。
- 设置窗 7 页实窗截图正常。
- 外观页切到“浅色”后实时生效，并持久化 `/ui/appearance/theme=light`；浅色主题下设置窗渲染正常。
- 沙箱配置为浅色 + 紫色强调 + 紧凑密度：
  - 启动器查询 `edge` 命中 Microsoft Edge，可见真实图标、路径、`Alt+1` 与详情条；窗口为 640×133（紧凑），舒适密度为 640×162。
  - `Win+V` 打开剪贴板实测 456×568（外框），chips 含“收藏”与“全部来源”，并显示 `Alt+1-9 快捷`。
- 启动器可见时，通过设置页切到浅色：配置持久化，已打开的启动器实时从深色切为浅色，验证 `appearance.changed` 生效。
- 启动器输入 `=2+3*4` 显示“计算结果 14”。

上述截图与 staging 数据仅是本机隔离验收证据，不属于本批源码提交内容。

## 4. 生产部署（2026-12-23 21:50–21:51 +08:00）

| 步骤 | 实际结果 |
| --- | --- |
| 停止旧实例 | 对旧 PID 26544 发送 `WM_CLOSE` 优雅停止；日志 `GPUI stop completed in 16ms` |
| 备份旧部署 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-20261223-215037\deploy_dist`，共 52 文件 |
| 更新部署目录 | `Tools3000.exe` SHA-256 前缀 `EAD83B75A924`，`Tools3000Core.dll` 前缀 `01F1EC520D63`；3 个插件 DLL 均与最终构建一致 |
| 部署包内容 | 仍为 52 个文件；仅 `capture` / `search` / `dialogenhancer` 3 个插件，无 Keycast / WindowKit 残留 |
| 启动方式 | 计划任务 `\Tools3000\Autorun for Admin` 启动 |
| 新实例 | PID **26952**，命令 `deploy_dist\Tools3000.exe --silent`，启动时间 `2026-12-23T21:51:07+08:00` |
| GPUI 启动日志 | `GPUI host runtime starting: mode=auto, generation=1`；`GPUI ready: capabilities=0x7` |
| 热键注册 | `Toggle Search = Alt+Space`、`Toggle Clipboard = Win+V` 均注册成功 |
| 真实配置完整性 | `config.json` SHA-256 保持 `9360DA4C87E662DD85C2092BEE354894A278ADF1AFEBF11631A9BD1318A079A6` |

部署完成时生产实例以 `--silent` 运行；真实配置未被本次部署改写。

## 5. 仍未验证 / 已知限制

以下项目均为 **NOT RUN**，不得把模型测试、路由测试或隔离 staging 结果当作真实生产交互验收：

- 真实生产实例（PID 26952，当前 `--silent`）的窗口交互未人工逐项验收。
- 真实 IME、多显示器/多 DPI、Everything 路由未验证。
- 托盘“检查更新”未实际点击；OCR 真实识别结果未验证。
- 历史导出/导入的原生对话框未验证。
- 配置备份恢复未验证；`config.restoreBackup` 恢复后需要重启才能确认完整生效。
- 截图异步复制的交互式截图、长截图端到端未验证；捕获插件在部署实例中的实际行为未验证。
- `launcher.action` 的 `runAsAdmin`（UAC）、属性、网页搜索未在真实环境逐项点击。
- 设置页 `app.checkUpdate` 的本地更新检查流程仅有模型/路由验证，未完成真实更新流程验收。
- 未打开设置窗时，由其它进程修改配置触发 `appearance.changed` 实时刷新，未验证。
- 多 DPI、ARM64、代码签名、安装包与干净 CI 未验证。
- GitHub Actions PR 无 checks 报告（仓库已禁用/不触发）；本批验证依赖本地构建与隔离实窗。

剩余质量债：

- `BrowserBookmarkIndex` / `SystemCommandCatalog` / `GhostDownloadBridge` / `LinkOpenRules` / `PinyinEngine` 仍保留 `search_objects` 副本；本批只把 `InstalledAppIndex` / `LauncherBackend` / Frecency / fuse 收敛为单实例。
- 卸载命令缓存保留 5 分钟 TTL；缓存刚过期时仍需要等待后台刷新。

## 6. 回退备份与边界

- 旧部署备份：

```text
D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-20261223-215037\deploy_dist
```

- 备份包含部署前 `deploy_dist` 的 52 个文件。
- 若需回退，应由已授权操作者优雅停止当前实例，再恢复该备份到 `deploy_dist`，通过计划任务以 `--silent` 启动；本次文档同步未执行回退，也未验证回退后的交互。
- 不要删除或重写真实配置和用户剪贴板数据；本次部署记录显示真实配置哈希保持不变。
- 本次文档同步只修改 `handoff/**`；没有触碰源码、脚本、配置、`deploy_dist` 或 PID 26952。

相关分册：

- [04-ui.md](04-ui.md)：GPUI v2 界面、主题与密度。
- [07-optimizations-todos.md](07-optimizations-todos.md)：已完成优化与剩余风险。
- [12-remaining-improvements.md](12-remaining-improvements.md)：后续可完善项。
- [13-gpui-migration.md](13-gpui-migration.md)：迁移总状态。
- [18-gpui-host-integration.md](18-gpui-host-integration.md)：宿主新方法与延迟应答。
- [21-gpui-status-sync.md](21-gpui-status-sync.md)：PR 合并状态快照。
- [23-gpui-visual-audit.md](23-gpui-visual-audit.md)：视觉审计后续状态。
