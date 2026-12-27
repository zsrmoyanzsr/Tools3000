# Qiankun 功能批次：内置 NTFS 搜索、预览、任务栏搜索框与完整改名

写于 2026-12-27（Asia/Shanghai）。分支 `feat/qiankun-rename`，基线 `f07a7e23b20a16ff016f7ce92bdcc19f9f247507`，PR [#80](https://github.com/zsrmoyanzsr/Tools3000/pull/80)（已合并）。后续性能优化 PR [#81](https://github.com/zsrmoyanzsr/Tools3000/pull/81) 与生产部署见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

## 结论

- 产品可见名称统一为 **Qiankun（袖里乾坤）**；内部二进制名、配置目录、命名管道、互斥体、注册表兼容键、计划任务、插件 DLL 名、CLI 名、仓库名保持不变。
- GPUI 启动器已接入**内置 NTFS 索引搜索**（不依赖 Everything），支持文件/内容内联结果、中文与拼音/同音字容错、通配符/`ext:`/正则/全文查询、搜索面板筛选排序与大图视图、内置预览窗格。
- 新增**任务栏搜索 pill**与 **Double+Ctrl 默认呼出**（Toggle Search=`Double+Ctrl`，Toggle Spotlight=`Double+Alt`，一次性迁移）。
- 已完成隔离构建、单测、真实隔离桌面验收；本批次编写时生产 `deploy_dist` 未重新部署。随后按用户授权完成性能优化（PR #81）并部署到生产 PID **30256**，部署核对见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

## 功能实现

### 1. 内置 NTFS 索引与启动器内联搜索

- `src/search/LauncherFileSearch.h`、`src/search/SearchPlugin.cpp`、`src/search/InstalledAppIndex.cpp`、`src/search/LauncherBackend.h`、`src/service/PinyinEngine.*`、`src/service/UnicodePinyinData.h`、`src/service/SearchExpression.*`、`src/service/db/DatabaseManager.cpp`、`src/main.cpp`、`src/ui_gpui/PROTOCOL.md`。
- 使用自带 `Tools3000_Service` NTFS 索引（Everything 不是运行依赖）；新增 `launcher.searchFiles` 延迟应答协议，启动器内联显示文件/内容结果。
- 支持：
  - 中文文件名与全拼（`xingyunkeji caigoujietijia`）
  - 拼音首字母（`xykj cgjtj`）
  - 同音字容错（中文 `薇信` → `微信.txt`、混合 `wei信` → `微信.txt`）
  - 通配符（`*.docx`）、扩展名过滤（`ext:py`）、正则（`regex:^report\.txt$`）
  - 文档全文检索（`content:` 查询，返回命中行与片段）
- 索引数据库路径支持隔离覆盖：`TOOLS3000_SERVICE_DB_PATH`（测试/隔离环境使用）。

### 2. 文档全文搜索与统一预览

- 新增 `src/core/utils/QiankunPreview.h/.cpp` 与 `tests/unit/test_qiankun_preview.inc`，宿主经延迟应答桥接 `preview.get`（`src/core/gpui/GpuiHostAdapter.h`、`src/main.cpp`）。
- 覆盖格式：Word/Excel/PPT（OOXML 与旧格式经 IFilter 路径）、PDF、WPS 兼容格式、RTF、EPUB、Markdown、纯文本、CSV/TSV、压缩包目录、图片、音频/视频元数据/安全返回。
- 预览内容：PDF 逐页渲染、Markdown 目录与高亮、XLSX/CSV 表格预览、图片尺寸与内容、压缩包条目、文本/命中行片段。
- 修复：预览后端原先把 `"markdown"` 返回为布尔值，而 Rust 端 `PreviewResponse.markdown` 为字符串，导致真实预览窗显示“预览服务返回了无法识别的数据”。现统一返回 Markdown 文本（空字符串表示非 Markdown），并同步 C++ 单测。

### 3. 搜索面板与预览窗格

- 主要改动：`src/ui_gpui/src/launcher.rs`、`src/ui_gpui/src/launcher_model.rs`、`src/ui_gpui/src/launcher_preview.rs`。
- 搜索面板扩展为宽布局（验收 920×650），预览/内容搜索窗格 960×620。
- 支持类型/时间/大小/位置筛选、快捷筛选、列排序、列表/大图视图切换；大图视图保留卡片标题与大小。
- 修复：大图视图顶部 6px padding 未计入视口高度与滚动条几何，导致底部卡片标题/大小被 footer 裁切；已纳入 `list_viewport_height_for`、`grid_scrollbar_for`、`list_geometry` 及对应单测。
- 预览窗格与列表并排，保持原有启动器宽度/行数/滚动契约；搜索输入 caret/IME 坐标同步适配。

### 4. 任务栏搜索框与双击 Ctrl

- `src/core/gpui/TaskbarSearchBox.h/.cpp`、`src/main.cpp`：
  - 任务栏 pill 使用 `WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`，点击呼出启动器，不抢前台焦点；支持居中/经典/顶部/竖向任务栏定位、DPI 缩放与自动隐藏时隐藏。
  - 新增测试门控消息 `WM_APP + 191`（仅在 `TOOLS3000_ALLOW_INJECTED_KEYBOARD=1` 时触发激活回调），用于隔离验收验证回调链路，不改变生产行为。
- 热键迁移（`src/main.cpp`）：
  - 旧默认 `Toggle Search=Alt+Space`、`Toggle Spotlight=Double+Ctrl` 一次性迁移为 `Double+Ctrl` 与 `Double+Alt`；写入 `qiankunDoubleCtrlMigration=true`。
  - 已自定义热键的用户跳过迁移。
- 兼容边界：任务栏 pill 是点击呼出启动器，不是任务栏内联文本输入框；Windows 11 第三方程序无法隐藏系统自带搜索按钮，只能在系统设置关闭。

### 5. Qiankun 可见品牌清理

本批次补齐了上轮品牌改名的剩余可见表面（内部标识/兼容路径保持）：

- 多语言原生词典：`resources/locales/native/{es-ES,ja-JP,ko-KR,pt-BR,ru-RU,zh-TW}.json` 中产品名、配置导入导出、文件锁、Studio、手势描述、WebView2 提示等键/值统一为 Qiankun。
- 原生窗口/提示：`src/ui/SettingsWindow.cpp`、`ClipboardWindow.cpp`、`FileLocksmithWindow.cpp`、`QuickTranslatePopupWindow.cpp`、`ToastOverlay.cpp`、`PasteQueueOverlay.cpp`、`src/capture/StudioPreviewWindow*.cpp`、`src/dialog/DialogRibbonOverlay.cpp`、`src/keycast/KeycastOverlay.cpp`、`src/capture/ShortcutHintOverlay.cpp`（UIA 描述）。
- 手势与日志：`src/gesture/GestureProfile.cpp`、`GestureEngine.cpp`、`src/core/logger/I18nLogCatalog.cpp`、`src/core/crash/CrashHandler.h`。
- 文件/导出默认名：截图、长截图、贴图、录屏、演播室导出、剪贴板临时 PNG 改为 `Qiankun_` 前缀（清理函数兼容旧 `Tools3000_` 前缀）。
- 配置/系统集成：`src/core/ipc/MessageBridge.cpp`（配置导入导出、文件锁菜单、Picasa 默认应用 URI）、`src/core/update/UpdateChecker.cpp`、`src/core/lua/LuaEngine.cpp`、`src/core/plugin/PluginManifest.cpp`、`src/core/ipc/WindowKitController.cpp`、`src/search/SearchPlugin.cpp`、`src/core/utils/FileLocksmithEngine.cpp`、`src/core/diagnostics/FeedbackDiagnosticService.cpp`。
- Viewer / CLI / 资源：`src/viewer/src/*`、`src/viewer/viewer.rc`、`src/viewer/viewer.manifest`、`src/cli/src/*`、`src/window_kit/*` 可见字符串与版本资源；主程序版本资源此前已为 Qiankun。
- GPUI：`src/ui_gpui/src/smoke.rs`、`src/ui_gpui/src/launcher.rs`、`settings` 已统一 Qiankun 标题/文案。

## 构建与测试证据

构建目录：`C:\Users\Admin\AppData\Local\Temp\qiankun-build`

构建脚本：`D:\project\grok\tools3000\.tools3000-test-cache\build-qiankun.ps1`

执行命令：

```powershell
$env:CARGO_BUILD_JOBS='4'
pwsh -NoProfile -File D:\project\grok\tools3000\.tools3000-test-cache\build-qiankun.ps1
```

结果（日志 `build-final.log`）：

- CMake VS2022 x64 Release，`TOOLS3000_ENABLE_GPUI=ON`：`Tools3000`、`Tools3000_Service`、`Plugin_Search`、`Plugin_Capture`、`Plugin_DialogEnhancer`、`Tools3000Tests_Search`、`Tools3000Tests_Core` 构建成功。
- `Tools3000Tests_Search`：**144/144 passed**。
- `Tools3000Tests_Core --gtest_filter='QiankunPreview*:*Preview*'`：**23/23 passed**。
- `Tools3000Tests_Core --gtest_filter='TaskbarSearchBoxTest.*:QiankunPreviewTest.*:PluginManifestTest.*'`：**12/12 passed**（含新增 `TaskbarSearchBoxTest.ActivationCallbackFiresThroughGatedTestMessage`）。
- `Tools3000Tests_Capture --gtest_filter='ClipboardUtilsTest.*'`：**6/6 passed**。
- GPUI cargo 全量测试（`src/ui_gpui`，`--locked --offline`）：
  - lib **220 passed / 1 ignored**
  - host_smoke **36 passed**
  - clipboard_model **18 passed**
  - launcher_model **25 passed**
  - settings_model **19 passed**
  - theme **23 passed**
- CLI cargo 测试：**13 passed**。
- Viewer cargo 测试：**58 passed**。
- `cargo +nightly fmt --check`、`git diff --check`：通过。

说明：`src/window_kit` 属于已舍去的 WindowKit 组件，本轮只更新其可见字符串/资源描述，未纳入当前 GPUI 生产构建；`src/viewer/viewer.rc` 与 `viewer.manifest` 为资源/清单文本更新，未重新打包 Viewer 安装包。

## 隔离实机验收

脚本：`D:\project\grok\tools3000\.tools3000-test-cache\qiankun-acceptance.ps1`

日志：`D:\project\grok\tools3000\.tools3000-test-cache\qiankun-acceptance-run.log`

截图/证据：`D:\project\grok\tools3000\.tools3000-test-cache\qiankun-acceptance\`（`01`–`16` 截图与 `summary.txt`）

安全边界：

- 使用独立 `%TEMP%\qiankun-accept-*` 沙箱、隔离 `TOOLS3000_DATA_ROOT` / `APPDATA` / `LOCALAPPDATA` / `TOOLS3000_SERVICE_DB_PATH`。
- GPUI 主验收在 `CreateDesktopW` 私有桌面运行，不切真实前台、不移动真实鼠标。
- 任务栏 pill 验收在真实桌面创建 `--silent` 隔离实例，只检查窗口样式与前台未变化，不点击真实桌面。
- 验收结束清理自有隔离进程与沙箱，当时未触碰生产 PID 9876、`deploy_dist`、真实配置或真实数据库。

通过项（`ACCEPTANCE_EXIT=0`）：

1. 隔离 GPUI 启动器在私有桌面启动，`Tools3000_MessageWindow` 与可见 `Zed::Window` 存在。
2. 隔离 `Tools3000_Service` 索引 C 盘 **3,573,820** 条记录（本次 15s 就绪；历史运行 40–54s）。
3. 搜索服务管道实测通过：
   - 中文文件名 `星云科技 采购阶梯价`
   - 拼音首字母 `xykj cgjtj`
   - 同音字 `薇信` → `微信.txt`
   - 混合同音字 `wei信` → `微信.txt`
   - 全拼 `xingyunkeji caigoujietijia`
   - 通配符 `path:"..." *.docx`
   - `ext:py`
   - 正则 `regex:^report\.txt$`
   - 全文 txt/md/docx/pdf/xlsx，返回命中行/片段
4. GPUI 窗口尺寸：搜索面板 **920×650**、预览窗格 **960×620**、内容搜索 **960×620**；大图视图卡片标题/大小不再被 footer 裁切。
5. 预览实测：PDF 逐页渲染、Markdown 目录+高亮、XLSX 表格、图片、文本命中行均正常（截图 `04`/`05`/`05b`/`05c`/`06`）。
6. 热键迁移：`Toggle Search='Double+Ctrl'`、`Toggle Spotlight='Double+Alt'`、迁移标记持久化。
7. **Double+Ctrl 端到端**：通过进程内受控测试注入（不注入全局键盘、不抢前台）触发真实 `KeyboardHook` 双击状态机与热键回调，启动器隐藏并再次显示（`14-double-ctrl-show.png`）。
8. **任务栏 pill 激活回调**：通过门控测试消息调用同一激活回调，启动器隐藏并再次显示（`15-taskbar-activate-show.png`）；真实桌面 pill 实测 `rect=1834,1392 212×40`、`exStyle=0x8080088`（`WS_EX_NOACTIVATE|LAYERED|TOOLWINDOW`），前台窗口未变化（`13-taskbar-pill.png`）。
9. **品牌证据**：可执行文件元数据 `ProductName='Qiankun'`、`FileDescription='Qiankun Desktop Search & Productivity Toolkit'`；私有桌面打开设置窗口标题 `Qiankun 设置`，截图 `16-settings-qiankun.png`。

## 生产部署状态（后续记录）

- 本批次验收阶段未触碰当时生产 PID 9876；随后用户授权“测完，性能优化完毕就可以部署了”，在完成 PR #81 性能修复、回归与隔离验收后已部署。
- 当前生产为 PID **30256**（2026-12-27 13:29:40 启动，`--silent`），`deploy_dist` 52 个文件，`Tools3000.exe` SHA-256 `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8`；完整哈希、配置迁移与备份见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。
- 旧生产 PID 9876 已通过 `WM_CLOSE` 优雅停止；部署前备份位于 `.tools3000-test-cache\deploy-backups\qiankun-20261227-132909`。

## 未验证项 / 限制（NOT RUN）

- 真实桌面上的**物理鼠标点击**任务栏 pill：为避免移动真实鼠标/抢焦点，本轮用门控回调消息 + 真实 pill 样式/定位/前台不变验收。
- 真实物理键盘双击 Ctrl：使用进程内受控钩子注入验证完整状态机与热键回调；未向真实桌面注入全局键盘。
- 旧版 `.doc/.xls/.ppt/.wps/.et/.dps` 依赖本机 IFilter；Core 单测覆盖 Office/旧格式解析路径，但未逐个用真实旧格式样本实机验证。
- 新 960px 预览布局未重新做多显示器/混合 DPI 逐屏走查（历史 GPUI 三窗混合 DPI 验收见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)）。
- 视频缩略图/音频元数据依赖 Windows Shell/Media 组件；Core 测试覆盖安全返回，未做真实音视频播放走查。
- 安装器打包、签名、ARM64、干净 CI 未在本轮执行；GitHub 仓库 Actions 未产生 checks（`statusCheckRollup=[]`），以本地构建/测试/隔离验收为证据。
- `docs/i18n` 在本 worktree 的 sparse checkout 中跳过；本轮同步了 README 与 handoff，未修改 sparse-skipped 的 `docs/i18n/README.*.md`。

## 回退

- 本批次已随 PR #80 合并并经 PR #81 性能收尾后部署；回退代码可 revert PR #81 与 PR #80 的合并提交，生产回退按 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md) 使用 `qiankun-20261227-132909` 备份覆盖 `deploy_dist`（必要时同时恢复 `config.before.json`）。
- 隔离验收产物全部位于 `.tools3000-test-cache\qiankun-acceptance`、构建日志位于 `C:\Users\Admin\AppData\Local\Temp\qiankun-build`，未提交到仓库。
