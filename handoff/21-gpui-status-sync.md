# GPUI 状态快照（2026-12-23）

> 集成分支：`integration/gpui`
>
> GitHub 集成头：`7186f15c2f2c35c77a150494502e07a0ae90b6b9`（PR #59–#65 合并后）
>
> 本地构建基线：`90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc`（`feat/gpui-v2-final`，tree `2d9555ab86934462241a3a1fca93fd9f936c52ba`，与 GitHub 集成头 tree 一致）
>
> 生产进程：PID **26952**，`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`，2026-12-23 21:51:07 经计划任务 `\Tools3000\Autorun for Admin` 启动。

## 合并状态

- 本批 **PR #59–#65 已全部合并**到 `integration/gpui`。
- 历史 PR #1–#46 的合并范围保留在前述文档与 [13-gpui-migration.md](13-gpui-migration.md)；历史文档 PR #22 的远端状态本次未重新核对，不属于 v2 功能批次。
- 本次 `docs/gpui-v2-sync` 只同步 `handoff/**`，不合并自己的 PR。

## v2 已合并能力（#59–#65）

| 范围 | PR | 当前能力 | 验证 / 边界 |
| --- | --- | --- | --- |
| 剪贴板 v2 | #59 | `Alt+1..9` 快捷粘贴与前 9 行徽标；收藏筛选（host `kind=pinned` + 客户端兜底）；`sourceApp` 筛选；`clipboard.ocr` 加载/失败/重试、丢弃过期响应、复制文字；历史导出/导入原生对话框、取消不算失败、导入后刷新 | 模型测试通过；隔离 staging 检查窗口与 chips；真实 OCR/对话框/筛选交互 NOT RUN |
| 启动器 v2 | #60 | 分类 chips（全部/应用/文件/书签）与 `Ctrl+Tab` / `Ctrl+Shift+Tab`；固定置顶（`launcher.pin` / `pinned` / Ctrl+P / 右键）；上下文菜单（管理员运行仅 exe/lnk/msi/bat/cmd、打开位置、复制路径/名称、属性）；内联计算与单位换算；`?query` 网页搜索；详情条；640 dip/8 行/滚动保持 | 模型测试通过；隔离 staging `edge` 命中与 `=2+3*4` 正常；UAC/属性/网页搜索与多数交互 NOT RUN |
| 宿主/后端 v2 | #61 | `settings.get` 全量扩展；`hotkey.*`、`plugins.*`、`dialog.updateConfig`、`appearance.update`、`app.*`、`config.*`、`launcher.pin/action`、`clipboard.ocr`、`clipboard.exportHistory/importHistory`、`clipboard.updateSettings`；`__deferred` 延迟应答；pins 持久化；`sourceApp`；托盘热键显示与检查更新入口 | host_smoke 26、构建与 staging 通过；真实托盘/更新/UAC/OCR 未验证 |
| 设置 v2 / 主题 | #62 | 7 页（常规/剪贴板/搜索/截图/外观/快捷键/关于）+ 退出；外观模式×强调色×密度；快捷键总表冲突/重绑/恢复/清空；关于页路径/更新/备份；剪贴板页新字段；Spotlight/对话框增强/插件开关；`theme.rs` 新外观与密度 API，保留原深色常量 | lib/设置/主题测试通过；7 页与浅色 staging 正常；真实逐页点击与失败路径 NOT RUN |
| Spotlight 路由修复 | #63 | GPUI host 补 `spotlight.updateSettings`，仅接受 `{enabled:bool}` | 路由/模型验证；真实开关影响 NOT RUN |
| 性能 / 共享核心 | #64 | `InstalledAppIndex` 移入 `Tools3000Core` 共享实例；`SearchPlugin` 不关闭共享索引；`search_objects` 移除该源；卸载查询只读快照 + 后台 worker（5 分钟 TTL）；截图剪贴板 FIFO 异步 worker + epoch 校验 + shutdown 排空 join | Search 全量 135/135、筛选 16/16、Capture delivery 1/1、`dumpbin` 通过；交互式截图/长截图 NOT RUN |
| 外观与密度应用 | #65 | 启动器/剪贴板/预览全部 `theme::palette()`；密度应用到行高/内边距/间距/搜索栏/页脚/分组头/菜单/预览/OCR 面板；固定尺寸不变；`appearance.changed` 实时刷新；`appearance_revision()`；原生标题栏跟随主题 | staging 实窗切浅色实时生效并持久化；多 DPI/外部配置刷新 NOT RUN |

## 既有基线能力（#1–#46，摘要）

- #10：版本化 C ABI、独立 GPUI UI 线程、异步命令/响应队列与停止协议；#44 修复无窗口 shutdown 唤醒（`PostThreadMessageW(WM_QUIT)`，stop 0 ms）。
- #18/#20/#21：启动器/剪贴板/设置三窗，capability bit 0/1/2，汇总 `0b111`；#23 宿主路由 `win32|auto|gpui`、fallback 与停止等待。
- #19/#28：可选 `TOOLS3000_ENABLE_GPUI` CMake target、链接 fixture/重复符号守卫；#43/#44 与 v2 构建已验证 ON Release。
- #26/#27/#29/#30/#31/#37/#38/#42/#43：视觉/交互/字体/几何修正；#42 字体链 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI；#36/#43 安全 `imagePath`。
- #45：strict `--show-search` 在 runtime ready 前排队，`onReady` 后显示可见 `Zed::Window`。
- #46：启动器本地图片 `icon_path`，无效/EXE/LNK 回退字形占位；真实图标渲染与多 DPI 仍为动态项。

## 当前实现与能力边界

| 项目 | 当前状态 |
| --- | --- |
| 三窗 capability | launcher bit 0、clipboard bit 1、settings bit 2，汇总 `0b111` / `0x7` |
| 宿主路由 | GPUI v2 已部署；支持 Win32/auto/strict GPUI、fallback、ready/fatal/stopped、延迟应答与 generation 校验 |
| 设置与外观 | 7 页已实现；外观模式/强调色/密度可持久化；`appearance.changed` 刷新启动器、剪贴板及预览 |
| 启动器 | 640 dip 宽、最多 8 行、可滚动；Everything `Ctrl+Enter` 与文件查询语义保持 |
| 剪贴板 | 440×560；外侧预览 292 dip 宽（图片 328/其它 180）；不遮挡列表 |
| 性能 | 应用索引/启动器后端/Frecency/fuse 已单实例；卸载查询与截图复制异步化；仍有部分 `search_objects` 副本 |
| 生产部署 | PID 26952，GPUI v2 `--silent`，3 插件，52 文件，无 Keycast/WindowKit 残留 |
| 动态验收 | 隔离 staging 实窗与构建/测试通过；真实生产逐项交互、IME、多 DPI、Everything、OCR、原生对话框与多环境仍未完成 |

## 已验证证据

- 最终合并树 `cargo +nightly test --locked --offline`：lib 185 passed（1 ignored）、host_smoke 26、smoke 0、clipboard_model 18、launcher_model 15、settings_model 19、theme 23；命令全部通过。
- GPUI ON CMake Release 构建 `Tools3000`，并带出 3 个插件。
- `Tools3000Tests_Search.exe --gtest_filter='Launcher*:InstalledAppIndex*'`：16/16。
- #64：`Tools3000Tests_Search.exe` 全量 135/135；`CaptureDeliveryPolicyTest.*` 1/1；`dumpbin` 确认共享导入。
- 隔离 staging `v2-final-staging`：
  - `verify-v2-final-staging` silent/auto-silent 无窗口正常退出 `exit 0`；`gpui-show-search` 出现 1 个可见 `Zed::Window`，`exit 0`。
  - 设置 7 页截图正常；外观切浅色实时生效并持久化 `/ui/appearance/theme=light`。
  - 浅色 + 紫强调 + 紧凑：启动器 `edge` 命中 Microsoft Edge，640×133（舒适 640×162）；剪贴板外框 456×568，含收藏/全部来源/`Alt+1-9 快捷`。
  - 启动器打开时切浅色，配置持久化且已开窗口实时由深色变浅色。
  - 启动器 `=2+3*4` 显示“计算结果 14”。

## 生产与数据基线

- 旧 PID 26544 经 `WM_CLOSE` 优雅停止，日志 `GPUI stop completed in 16ms`。
- 部署备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-20261223-215037\deploy_dist`，52 文件。
- 当前 `deploy_dist`：52 文件；仅 Capture / Search / DialogEnhancer 3 个插件；`Tools3000.exe` SHA-256 前缀 `EAD83B75A924`，`Tools3000Core.dll` 前缀 `01F1EC520D63`，3 个插件 DLL 与最终构建一致。
- PID 26952 启动日志：`GPUI host runtime starting: mode=auto, generation=1`、`GPUI ready: capabilities=0x7`、`Toggle Search = Alt+Space`、`Toggle Clipboard = Win+V`。
- 真实配置 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` SHA-256 保持 `9360DA4C87E662DD85C2092BEE354894A278ADF1AFEBF11631A9BD1318A079A6`，部署期间未改写。

## 仍 NOT RUN

- 真实生产实例窗口逐项交互（当前 `--silent`）。
- 真实 IME、多显示器/多 DPI、Everything 路由。
- 托盘“检查更新”实际点击；OCR 真实识别结果；历史导出/导入原生对话框。
- 配置备份恢复及恢复后重启流程。
- 交互式截图/长截图端到端、捕获插件在部署实例中的实际行为。
- `launcher.action` 的 `runAsAdmin`（UAC）/属性/网页搜索。
- `app.checkUpdate` 本地更新检查完整流程；外部进程改配置触发 appearance 刷新。
- 多 DPI、ARM64、签名、安装包与干净 CI。
- GitHub Actions PR checks：仓库已禁用/不触发，无 checks 报告；验证依赖本地构建与隔离实窗。

## 质量债

- `BrowserBookmarkIndex` / `SystemCommandCatalog` / `GhostDownloadBridge` / `LinkOpenRules` / `PinyinEngine` 仍保留 `search_objects` 副本；仅 `InstalledAppIndex` / `LauncherBackend` / Frecency / fuse 已单实例。
- 卸载命令缓存保留 5 分钟 TTL，过期刷新需要后台 worker。

## 风险

| 风险 | 当前事实 | 处理边界 |
| --- | --- | --- |
| 生产实例不宜作验收环境 | PID 26952 正以 `--silent` 运行；真实交互未逐项验收 | 不停止/不弹设置；交互验收用隔离 staging |
| 动态验收缺口 | 隔离 staging 不能替代真实 IME、多 DPI、托盘/Everything/OCR | 保持 NOT RUN，直到有真实证据 |
| 无 CI checks | GitHub Actions 禁用/不触发 | 不伪造 CI；附本地构建/测试证据 |
| 配置恢复需重启 | `config.restoreBackup` 恢复后需重启生效 | 不要在未授权时操作生产配置；验证用隔离数据根 |
| 剩余单实例债 | 部分搜索源仍有 `search_objects` 副本 | 不在本批文档任务中重构；后续按独立 PR 评估 |
| 回退 | 旧部署备份位于 52 文件目录 | 回退需授权、优雅停止、恢复备份并验证；本次未执行 |

详见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)、[13-gpui-migration.md](13-gpui-migration.md)、[18-gpui-host-integration.md](18-gpui-host-integration.md)、[23-gpui-visual-audit.md](23-gpui-visual-audit.md) 与 [PR_WORKFLOW.md](PR_WORKFLOW.md)。
