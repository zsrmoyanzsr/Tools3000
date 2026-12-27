# 乾坤可用性修复、本机 Office 预览与生产部署（PR #83）

写于 2026-12-27（Asia/Shanghai）。分支 `fix/qiankun-usability-office`，基线 `ad3a91ac9b2196bfc874665d1472f554da91359c`，PR [#83](https://github.com/zsrmoyanzsr/Tools3000/pull/83)，合并提交 `5d8ea18daac4706ec15b98c6a6a04808208ccc72`。本地提交 `d670c17f952f627e892ed06da179bc580f0a54c8`，远端提交 `58c368a9e32c5fb3fe1c9f8e9a64f709002d5797`，tree `f2d3488e6f058c9ea89787d086e3b41b81998df7` 与合并提交 tree 一致。

## 结论

- 修复用户 2026-12-27 反馈的四类问题：呼出键失效、任务栏出现不需要的“搜索 Qiankun”悬浮 pill、显示品牌仍为 `Qiankun`、Office 预览未复用本机 Office。
- 新版本已部署到生产 `deploy_dist` 并以 `--silent` 运行：**PID 31000**，2026-12-27 14:22:16 启动。
- 生产 `Toggle Search` 已恢复为 `Alt+Space`（`RegisterHotKey` 成功，id=1），`Toggle Search Double Ctrl`（`Double+Ctrl`）作为独立热键通过底层键盘钩子注册成功；任务栏 pill 默认禁用、未创建窗口。
- `deploy_dist` 仍为 **52 个文件**，仅 Capture / Search / DialogEnhancer 三个插件；部署前完整备份位于 `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-142208\deploy_dist` 与同目录 `config.before.json`。

## 背景与根因

1. **无法呼出**：上一版（PR #80）把 `Toggle Search` 自动迁移为 `Double+Ctrl`，并把 `Alt+Space` 从默认值中移除；全屏免打扰判断还会在检测到全屏窗口时静默吞掉显式呼出热键。
2. **任务栏“搜索 Qiankun” pill**：PR #80 默认开启 `/search/taskbarSearchBox`，每次启动都会创建 `Tools3000_TaskbarSearchBox` 悬浮窗；用户只需要把软件改名为“乾坤”，不需要这个悬浮入口。
3. **品牌仍显示 Qiankun**：PR #80 仅把可见品牌改为英文 `Qiankun`；用户明确要求显示名为 **乾坤**。
4. **Office 预览**：此前 DOCX/XLSX/PPTX 仅靠直接解析文本/表格，未使用本机已安装的 Office 套件排版渲染。
5. **剪贴板浮窗残留**：主窗隐藏后，迟到的异步预览更新可能再次把预览浮窗显示到桌面（用户截图中的第二屏残留）。

## 改动摘要

### 1. 呼出热键恢复与独立双击 Ctrl 别名

`src/main.cpp`：

- 新增一次性恢复迁移 `/hotkeys/qiankunAltSpaceRestoreMigration`：仅当旧迁移标记 `qiankunDoubleCtrlMigration=true` 且 `Toggle Search` 仍为 `Double+Ctrl` 时恢复为 `Alt+Space`；用户自定义过的热键不覆盖；未配置时落盘 `Alt+Space` 与运行时 fallback 一致。
- `Toggle Search` 默认值与 fallback 改回 `Alt+Space`。
- 新增独立热键条目 `Toggle Search Double Ctrl`，默认 `Double+Ctrl`，与 `Toggle Search` 同时注册；若两者被配置为同一键则跳过重复别名并记日志。
- 搜索功能开关联动同时控制 `Toggle Search`、`Toggle Search Double Ctrl` 与 `Search In Current Folder`。
- `openSearchWithScope` 不再因前台全屏/全屏视频/全屏应用而跳过显式呼出热键。
- `gpuiHotkeysSettingsJson` 的 `toggleSearch` 默认值改为 `Alt+Space`。

`src/ui_gpui/src/settings_model.rs` / `tests/settings_model.rs`：

- `SUPPORTED_HOTKEYS` 10 → 11 项，新增“双击 Ctrl 呼出搜索”（`Toggle Search Double Ctrl`，默认 `Double+Ctrl`）。
- `HotkeySettings::default().toggle_search` 改为 `Alt+Space`；相关契约测试同步。

### 2. 任务栏搜索 pill 默认关闭

- `src/main.cpp` 读取 `/search/taskbarSearchBox` 的默认值由 `true` 改为 `false`。
- 禁用时只记录 `任务栏搜索框已禁用（默认不创建任务栏悬浮窗）`，不调用 `TaskbarSearchBox::start()`；仅显式启用时才创建。
- `TaskbarSearchBox` 代码与设置项保留（可选功能），不恢复任何已舍去功能。

### 3. 显示品牌改为“乾坤”

- 可见文案：`ProductName` / `FileDescription` / `LegalTrademarks` / `LegalCopyright`、托盘 tooltip 与菜单、设置窗口标题（`乾坤设置`）与侧栏/按钮、CLI/MCP 文案、查看器窗口标题与文件关联显示名、截图/剪贴板历史/诊断日志默认文件名、语言包与安装器提示、README。
- 截图/剪贴板清理兼容旧前缀 `乾坤_`、`Qiankun_`、`Tools3000_`。
- 内部兼容标识保持不变：`Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe`、`%LOCALAPPDATA%\Tools3000`、配置键、管道/互斥体、插件 DLL 名、`QiankunPreview` API、迁移键、仓库名。
- 查看器非 CJK locale 使用 `Qiankun ...` 罗马字（避免汉字泄露测试失败）；繁体中文使用“乾坤圖片檢視器”。

### 4. Office 预览复用本机 LibreOffice / GenOffice

`src/core/utils/QiankunPreview.cpp`：

- 新增本机 Office 无窗口转 PDF 管线：
  - **LibreOffice**：从 App Paths、`LibreOffice\UNO\InstallPath`、常见安装目录或 `PATH` 发现 `soffice.com`（优先）/`soffice.exe`；参数 `--headless --nologo --norestore --nodefault --nofirststartwizard`，每次转换使用独立 `-env:UserInstallation=file:///...` 临时 profile，`CREATE_NO_WINDOW`，Job Object + 20 秒超时。
  - **GenOffice**：发现 `%LOCALAPPDATA%\Programs\GenOffice\GenOffice.exe` 与 `resources\cli\genoffice.cjs`，以 `ELECTRON_RUN_AS_NODE=1` 调用 `convert <file> --to pdf --out ... --force --json`。
- 转换结果缓存到 `%LOCALAPPDATA%\Tools3000\preview-cache`（`office_lo_<hash>.pdf`、`office_gen_<hash>.pdf`、`office_<hash>.png`）；缓存清理同时处理 `.pdf`/`.png` 与超时残留 `office_tmp_*` 目录。
- 转换成功后复用既有 `Windows.Data.Pdf` 逐页渲染管线；`kind:"office"` 响应保留直接解析的 `text`/`table`，同时增加 `pdf` 对象与 `office.renderer`（`LibreOffice`/`GenOffice`）、`office.rendered:true`。
- 触发策略：DOCX/PPTX/RTF 直接解析后尝试本机 Office 渲染；XLSX 优先保留表格解析视图，解析失败才尝试渲染；旧格式 `doc/xls/ppt/wps/et/dps` 优先本机 Office 转 PDF，失败回退 IFilter；仅对结构完整的 OOXML/RTF/OLE/ODF 尝试转换。
- 新增 `odt/ods/odp` 扩展名与 MIME 支持；`TOOLS3000_PREVIEW_OFFICE_ENGINE=libreoffice|genoffice|none` 仅用于测试覆盖。

`src/ui_gpui/src/launcher.rs`、`launcher_preview.rs`：

- `PreviewKind::Office` 响应含 `pdf` 时直接复用 PDF 预览渲染；Office 预览支持 `PageUp/PageDown` 翻页；新增 `office_response_with_rendered_pdf_supports_page_navigation` 单测。

`src/ui_gpui/PROTOCOL.md`：补充 `preview.get` 契约、本机 Office 渲染顺序与缓存、热键默认值与任务栏 pill 默认关闭说明。

### 5. 剪贴板预览迟到更新守卫

`src/ui_gpui/src/clipboard.rs`：`update_preview_window_now` 开头检查 `WANTED_VISIBLE`，主窗隐藏/关闭后任何迟到的预览更新都会隐藏浮窗并直接返回，避免桌面残留。

## 验证结果

- **CMake Release**（VS2022 x64，`TOOLS3000_ENABLE_GPUI=ON`）：`Tools3000`、`Tools3000Core`、`Tools3000_Service`、三个插件、`Tools3000Tests_Search`、`Tools3000Tests_Core` 全部构建成功（`BUILD_AND_TESTS_OK`）。
- **C++ 单测**：
  - `Tools3000Tests_Search`：**144 / 144 passed**。
  - `Tools3000Tests_Core` 预览定向：**24 / 24 passed**，含 `QiankunPreviewTest.*` 9/9；其中 `OfficeRendererReusesInstalledSuiteWhenAvailable` 覆盖 LibreOffice 主路径与强制 GenOffice 路径（约 7 秒）。
- **Rust 单测**：
  - `src/ui_gpui`：lib **221 passed / 1 ignored**；`host_smoke` 36；`clipboard_model` 18；`launcher_model` 25；`settings_model` 19；`theme` 23；`cargo +nightly fmt --check` 通过。
  - `src/viewer`：**58 passed**（修复非 CJK locale 汉字泄露后）。
  - `src/cli`：**13 passed**。
- **隔离实机验收**：`qiankun-acceptance.ps1` 退出码 0（私有桌面，真实窗口与消息注入）：
  - 中文/拼音首字母/同音字（中文与混合）/全拼/通配符/`ext:`/正则/全文（txt/md/docx/pdf/xlsx）全部命中。
  - 搜索面板 920×650、预览窗格 960×620；DOCX 本机 Office 渲染缓存生成（PDF 3 个、PNG 5 个），截图见 `qiankun-acceptance/05a-preview-docx.png`。
  - `Toggle Search='Alt+Space'`、`qiankunAltSpaceRestoreMigration=True`；Double+Ctrl 注入隐藏/显示通过；`WM_HOTKEY` id=1 隐藏/显示通过。
  - 默认不创建 `Tools3000_TaskbarSearchBox`（数量 0）。
  - exe `ProductName='乾坤'`、`FileDescription='乾坤 Desktop Search & Productivity Toolkit'`；设置窗口标题 `乾坤设置`。
- **`git diff --check`**：通过。

## 生产部署记录

### 部署前

- 旧生产 PID 30256 在本批次部署前已不在运行（日志最后一条为 13:56:50 的截图记录，无优雅退出记录）；未强杀任何进程。
- 部署前 `deploy_dist` 52 个文件，`Tools3000.exe` SHA-256 `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8`（`ProductName='Qiankun'`）。
- 真实配置 `config.json` SHA-256 `2D89C65D570475FA766F9F94457EB1B4731440ED2DA51A01FD2DE5E07AC815CE`，其中 `hotkeys/Toggle Search='Double+Ctrl'`、`hotkeys/qiankunDoubleCtrlMigration=true`。
- 备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-142208\deploy_dist`（52 文件）与 `config.before.json`。

### 复制文件

显式文件列表（未使用 DLL 通配符，未复制 PDB 或已舍去插件）：

- `Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe`
- `plugins\Plugin_Capture.dll`、`Plugin_Search.dll`、`Plugin_DialogEnhancer.dll`
- `resources\locales\native\{es-ES,ja-JP,ko-KR,pt-BR,ru-RU,zh-TW}.json`

3 个 `.plugin.json` 与旧部署一致未改写；`deploy_dist` 仍为 **52** 个文件。

### 新部署哈希

| 文件 | SHA-256 |
| --- | --- |
| `Tools3000.exe` | `72995ABE8D7E5C9887452241C1490E4381B2BAE552C39D6A0F2C3EE9B38EF9F4` |
| `Tools3000Core.dll` | `18D45B099BBC0FAEB0BFA4730C146182C8FE698509390BCDD511AB553D5BA940` |
| `Tools3000_Service.exe` | `842440795DC2037DF65AB3E4CC5E4DEB179DF2873B16AC1A83CEEA9791F38F0A` |
| `plugins\Plugin_Capture.dll` | `F50ED7200A8DA2CFD7AC5F8048B0420CBE6CED6000259629D0A8923379421FEE` |
| `plugins\Plugin_Search.dll` | `1769AAD7B5031C15C6521B146B50B5F09047EDAE95E1EA6CC45BD54B91FE5FDF` |
| `plugins\Plugin_DialogEnhancer.dll` | `98841C1DF7B8D97D1BC4618FCFAD1E985D0862D1A5CA3C899CE7AED1718E11A7` |

以上均与构建输出逐一比对一致。`Tools3000.exe` 元数据：`ProductName='乾坤'`、`FileDescription='乾坤 Desktop Search & Productivity Toolkit'`。

### 启动与部署后核对

- 2026-12-27 14:22:16 以 `--silent` 启动，新 PID **31000**，命令行 `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`。
- 生产日志（`C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log`）新增段确认：
  - `乾坤 v1.6.27 启动`
  - `[Hotkey] 已恢复默认呼出键 Toggle Search=Alt+Space；双击 Ctrl 由 Toggle Search Double Ctrl 独立提供`
  - `注册快捷键成功: name=Toggle Search, def=Alt+Space, id=1`
  - `快捷键由底层键盘钩子引擎接管注册成功: name=Toggle Search Double Ctrl, def=Double+Ctrl`
  - `任务栏搜索框已禁用（默认不创建任务栏悬浮窗）`
  - `GPUI ready: capabilities=0x7`
  - 本次启动新增日志无 error / warning。
- 窗口核对：`Tools3000_TaskbarSearchBox` 数量 0；`Zed::PlatformWindow` 均隐藏；`Tools3000_MessageWindow` 隐藏；前台窗口未变化；`Tools3000_DialogRibbonOverlay` 标题已为 `乾坤 Dialog Ribbon`。
- 进程核对：仅 `Tools3000.exe` PID 31000；未触发搜索服务（`Tools3000_Service` 进程数 0）；空闲采样 WS 2.8 MB、Private 70.8 MB、累计 CPU 0.25s。
- 真实配置部署后 SHA-256 `7BEF9DFB34D73606F4682809B29546718080620CBBBD1CAA2B7E80F411EE78AF`；与 `config.before.json` 逐键比对仅两项变化：
  - `hotkeys/Toggle Search`：`Double+Ctrl` → `Alt+Space`
  - `hotkeys/qiankunAltSpaceRestoreMigration = true`（新增）
  - 其余用户设置（`Toggle Spotlight=Double+Alt`、排除应用等）全部保持不变。

## 回退方式

1. 如需回退，先通过 `Tools3000_MessageWindow` 的 `WM_CLOSE` 优雅停止当前生产 PID 31000。
2. 将 `deploy-backups\qiankun-20261227-142208\deploy_dist` 的 52 个文件覆盖回 `deploy_dist`。
3. 如需恢复旧热键，将同目录 `config.before.json` 覆盖回真实配置。
4. 以 `deploy_dist\Tools3000.exe --silent` 启动，核对旧 exe 哈希 `33D939A0…1057A8`。

## 未验证项 / 边界

- 本机只安装了 LibreOffice 26.8.3.1 与 GenOffice 0.15.549，未安装 Microsoft Office / WPS；因此未实现 MS Office COM 路径。默认路径实际使用 LibreOffice；GenOffice 路径通过 `TOOLS3000_PREVIEW_OFFICE_ENGINE=genoffice` 单测验证。
- 未在生产桌面合成按键（避免抢占用户前台）；生产热键证据为 `RegisterHotKey` 成功日志 + 隔离私有桌面真实窗口 `WM_HOTKEY` / 双击 Ctrl 端到端测试。
- 未做 24 小时长稳、多显示器混合 DPI 新预览布局逐屏走查、安装器/签名/ARM64/干净 CI；历史证据见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md) 与 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。
- 旧版 `.doc/.xls/.ppt/.wps/.et/.dps` 的真实 IFilter 样本、加密压缩包、音视频真实播放仍未做专项样本验证。
## 后续修复（PR #85）：截图/录屏中文文件名编码与过期测试断言

写于 2026-12-27 16:40（Asia/Shanghai）。PR [#85](https://github.com/zsrmoyanzsr/Tools3000/pull/85)，合并提交 `1b9349c1e8909859fa341ef65b84dacc8bb23059`，本地提交 `9b2bb1ef3bbc7b248e0d7b8066e4288fba753c80`，远端提交 `6bdf1d395d5a0e4cb91f7a8697ddf962b15aa417`。

### 问题

生产实测发现截图实际落盘文件名为 `涔惧潳_20261227_142551_460.png` 等乱码：

- 根因：`ScreenCapture::generateSavePath`、`ScreenRecorder::generateOutputPath` 与 `PluginEntry.cpp::timestampedPath` 把含“乾坤_”的 **UTF-8 窄字符串**直接传给 `std::filesystem::path` 拼接；Windows 下 `path` 的窄字符构造按系统 ANSI 代码页（GBK）解释，UTF-8 字节 `E4 B9 BE E5 9D A4` 被误解成“涔惧潳”。
- 上一版品牌改名只更新了可见文案，`Tools3000Tests_Capture` 未重建导致未及时发现；`ClipboardUtilsTest` 与 `TrayIconTest` 也仍保留旧品牌断言。

### 修复

- `src/capture/CaptureInteractionPolicy.h` 新增 `joinUtf8FileName(directory, utf8FileName)`：统一先 `utf8ToWstring` 再拼接，避免窄字符路径编码歧义。
- `ScreenCapture.cpp`、`ScreenRecorder.cpp`、`PluginEntry.cpp::timestampedPath` 全部改用该 helper。
- `tests/unit/test_capture.inc`：`ClipboardUtilsTest` 前缀断言 `Qiankun_` → `乾坤_`；新增 `joinUtf8FileName` 中文文件名断言。
- `tests/unit/test_core.inc`：`TrayIconTest` 托盘 tooltip 断言 `Tools3000` → `乾坤`。
- 已将 `C:\Users\Admin\AppData\Local\Tools3000\Screenshots` 下 3 个乱码文件重命名为正确的 `乾坤_20261227_*.png`（未删除用户截图）。

### 全量回归结果

- CMake Release（GPUI ON）构建：`Tools3000`、`Tools3000Core`、`Tools3000_Service`、3 插件与 Core / Search / Capture / Dialog / Ui / Gesture 测试目标全部构建成功。
- `Tools3000Tests_Search`：**144 / 144 passed**。
- `Tools3000Tests_Core`（将 deploy_dist 运行库复制到构建输出目录后）：**211 passed / 4 skipped / 0 failed**。
- `Tools3000Tests_Capture`：**334 passed / 3 skipped / 0 failed**（`ClipboardUtilsTest.*` 6/6、`CaptureQuickSaveRegressionTest.*` 3/3）。
- `Tools3000Tests_Dialog`：**31 / 31 passed**；`Tools3000Tests_Ui`：**108 passed / 6 skipped / 0 failed**。
- `Tools3000Tests_Gesture`：254/260 passed，6 个失败为已舍去手势功能的环境/配置类既有失败，与本次改动无关；Gesture 不部署、不启用。
- `Tools3000Tests_Ocr` 重型 OCR 模型套件未单独运行（Capture 套件内已运行 `Win10OpenCvDnnOcr` 路径）。
- Rust：`ui_gpui` lib **221 passed / 1 ignored**、host_smoke 36、clipboard_model 18、launcher_model 25、settings_model 19、theme 23；`viewer` **58 / 58**；`cli` **13 / 13**。
- `cargo +nightly build --release --offline`：`tools3000-cli.exe`（361,472 字节）与 `Tools3000_Picasa_Viewer.exe`（2,205,184 字节，`ProductName='乾坤图片查看器'`）构建成功；二者为独立组件，不进入 `deploy_dist`（Viewer 属已舍去功能，未部署）。

### 重新部署（PID 2388）

- 部署前生产 PID 31000 已不在运行（未强杀），`deploy_dist` 备份至 `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-164042`（52 文件 + `config.before.json`）。
- 仅 `plugins\Plugin_Capture.dll` 哈希变化并已复制：`0EA103FDA6AFF90C7552B8E2FCCBCC8F91EE987E37F6D5BC4F1EA1D933EF2CDD`；其余 5 个生产二进制哈希与 PR #83 部署一致。
- 2026-12-27 16:40:50 以 `--silent` 启动，新 PID **2388**；日志确认 `乾坤 v1.6.27 启动`、`Toggle Search=Alt+Space`（id=1）、`Toggle Search Double Ctrl=Double+Ctrl`（钩子）、`任务栏搜索框已禁用`、`GPUI ready: capabilities=0x7`，新增日志无 error / warning；窗口仅隐藏的 `Zed::PlatformWindow`，无任务栏 pill；空闲 WS 2.4 MB / Private 70.8 MB / CPU 0.27s。
- 配置未因重启改变（`config.before.json` 与部署后 SHA-256 均为 `1C1BCA974E5A6BE886A5C929044AAD87C13FC3D8653F996459EE690FC8B7A267`；14:30 的差异仅为用户截图产生的 `capture/regionHistoryItems` 正常更新）。