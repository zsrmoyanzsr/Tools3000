# GPUI 物理验收与混合 DPI 收尾（2026-12-25 17:00–17:50）

> 性质：本轮门禁收尾记录。所有 PASS/FAIL 计数来自本机实际运行输出；未执行项目单独标为 **NOT RUN**，不写成通过。
> 生产环境：Windows 11 25H2 Build 26200.8037；物理主屏 Q27G4KD 2560×1440 @100%；系统应用模式为深色。
> 原始证据目录：`D:\project\grok\tools3000\.tools3000-test-cache\gpui-physical-acceptance\`（未提交）。

## 1. 本轮代码改动（PR #77，已合并）

| 项 | 值 |
| --- | --- |
| PR | #77 `fix(gpui): keep clipboard client size when crossing mixed-DPI monitors`（已合并） |
| 合并提交（`integration/gpui` 当前头） | `04be897196437f7ee675097ad98f85af068c9d12` |
| 分支 | `fix/gpui-clipboard-mixed-dpi`（本地 `5066393`，API 推送 `0eff3310`） |
| 改动文件 | 仅 `src/ui_gpui/src/clipboard.rs` |

**问题**：真实双屏混合 DPI（主屏 100% + 副屏 125%/150%）下，剪贴板主窗从副屏切回主屏时，`SetWindowPos` 跨 DPI 触发 `WM_DPICHANGED`，GPUI 平台层用系统建议矩形再次缩放，客户端尺寸被二次缩放：期望 440×560，实测 350×447（dpi=96）。

**修复**：`set_client_rect_topmost` 在首次 `SetWindowPos` 后校验 `GetClientRect` 与 `ClientToScreen`；若被平台改写，则重算边框并再应用一次。剪贴板主窗与预览窗共用该 helper。

**验证**：
- `cargo +nightly test --locked --offline --lib`：195 passed, 0 failed, 1 ignored
- `cargo +nightly fmt -- --check src/clipboard.rs`、`git diff --check`：通过
- CMake GPUI ON Release `Tools3000` 构建：通过（新 exe SHA-256 `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`）

同日前序 PR #75（物理输入修复）与 #76（设置重开几何）已合并；本机最终树即 `integration/gpui@04be897`。

## 2. 最终生产部署与部署后验证（17:30:59，已获授权）

脚本：`deploy-final.ps1`；日志：`gpui-physical-acceptance\deploy-final-2.log`。

| 项 | 证据 |
| --- | --- |
| 旧部署备份 | `deploy-backups\v2-final-20261225-173059\deploy_dist`（52 文件，逐文件 SHA-256 差异 0） |
| 停止旧实例 | 旧 PID 20548 收到 `WM_CLOSE`，日志 `GPUI stop completed in 0ms` / `GPUI runtime stopped` |
| 更新文件 | 6 个二进制；`Tools3000.exe` = `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`；其余 5 个与构建一致（`Tools3000Core.dll` `00462B42…8D99`、`Tools3000_Service.exe` `F8C4E7D6…BE94`、`Plugin_Capture.dll` `FF3E2BE3…E741`、`Plugin_Search.dll` `267D822D…39B8`、`Plugin_DialogEnhancer.dll` `ED76070A…F108`） |
| 部署包 | `deploy_dist` 仍为 **52 个文件** |
| 新实例 | **PID 17288**，命令行 `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`，存活 |
| 启动日志 | `Tools3000 process identity: pid=17288`；3 个插件加载；`GPUI ready: capabilities=0x7` |
| 计划任务 | `\Tools3000\Autorun for Admin`：Running |
| 真实配置 | SHA-256 部署前后均 `DF6195907E6899A2A0A91B11D640B98AE5536E4D9E26F7092394DBCEF16DEF4A`（未变化） |
| 部署后生命周期冒烟 | `verify-deploy-post2.log`：`gpui-silent` / `auto-silent` / `gpui-show-search`（可见 `Zed::Window`）全部 PASS，exit=0 |

当前生产快照：`gpui-physical-acceptance\prod-final-state.txt`。

回退：优雅停止 PID 17288 后，将 `deploy-backups\v2-final-20261225-173059\deploy_dist` 覆盖回 `deploy_dist`，再由计划任务以 `--silent` 启动。

## 3. 真实可见桌面物理走查（隔离 sandbox，物理 SendInput/点击）

| 阶段 | PASS | FAIL | 证据 |
| --- | --- | --- | --- |
| 启动器 | 14 | 0 | `launcher\`（20 张截图，`physical-evidence.txt`） |
| 剪贴板 | 22 | 0 | `clipboard\`（37 张截图） |
| 设置（托盘物理点击、改键、主题/强调色/密度、最小尺寸、标题栏关闭重开） | 18 | 0 | `settings\`（24 张截图） |
| 截图/捕获（staging） | 12 | 0 | `capture\`（4 张截图） |
| 剪贴板图片钉桌面（右键/预览按钮、双击解除、失焦销毁、工具栏复制） | 4 | 0 | `clipboard-phase.log`、`clipboard\33..37-*` |
| OCR 真实语言包识别（en-US） | 1 | 0 | `clipboard-phase.log`：`OCR_CLIPBOARD='CIipboard Pin Test'`，`PASS OCR result copied to clipboard via physical click` |
| Notepad 自动粘贴 | — | 0 | `notepad-fix-ab.log`（`HAS_XYZ=True`，`sent=4/4`，修饰键已释放） |
| 单屏 DPI 125% | 23 | 0 | `dpi-125\`（8 张截图） |
| 单屏 DPI 150% | 23 | 0 | `dpi-150\`（8 张截图） |

以上测试使用与生产 exe 哈希一致的 staging 副本（`staging-mmdpi-1`，exe `E62D8C01…`）。

## 4. 多显示器与混合 DPI 实测（本轮解除阻塞）

本机只有一块物理屏；本轮使用已安装的 ToDesk 虚拟显示适配器临时创建第二块屏（1920×1080，非零原点 `2560,0`）：

1. `Start-Service ToDesk_Service` + `Enable-PnpDevice ROOT\DISPLAY\0001`；
2. 向 `\\?\ROOT#DISPLAY#0001#{1024e4c9-47c9-48d3-b4a8-f9df78523b53}` 发送 ToDesk 驱动 `0x30C11C` 创建虚拟显示器（`0x30C118` 查询数量=1）；出现 `\\.\DISPLAY18 2560,0 1920×1080`；
3. `DisplayDpiHelper.ps1 -Action Set -Device \\.\DISPLAY18 -Percent 125` / `150` 设置副屏混合 DPI；
4. 运行 `multimonitor-acceptance-phys.ps1`（PMv2 感知；真实物理热键 `Win+Shift+F10/F11`、真实鼠标/窗口激活；`-ExpectedSecondaryDpi 120/144`）。

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 副屏 125%（120 DPI） | **29 PASS / 0 FAIL**，`FAILURE_COUNT=0` | `multimonitor-125c\`、`multimonitor-125c.log`（10 张截图） |
| 副屏 150%（144 DPI） | **29 PASS / 0 FAIL**，`FAILURE_COUNT=0` | `multimonitor-150b\`、`multimonitor-150b.log`（10 张截图） |

覆盖并通过的断言（两个 DPI 场景均相同）：
- 启动器在副屏：DPI 匹配（120/144）、外宽按 DPI 缩放（800/960）、居中于副屏工作区、完整位于副屏边界内；
- 剪贴板主窗与预览在副屏：DPI 匹配、client 按 DPI 缩放（550×700 / 660×840；预览 365 / 438）、预览不遮挡主窗；
- 设置窗在副屏：保存的非零原点几何按目标 DPI 换算（x=2710 / 2740），高度超出工作区时按工作区夹紧（150% 时 1314×996 @ y=0），完整位于工作区；
- 光标移回主屏后重新呼出：剪贴板主窗 440×560 @96、预览 292×328 @96（**修复前为 350×447**）、启动器 640×162 @96 且完整位于主屏；
- 隐藏/重开切换、优雅退出（`GPUI stop completed`，无 stop timeout）。

**测试后已恢复**：发送 `0x30C114` 移除虚拟显示器；`Disable-PnpDevice ROOT\DISPLAY\0001`；`Stop-Service ToDesk_Service`；关闭被服务拉起的 `ToDesk.exe`；`DisplayDpiHelper -Action Set -Device \\.\DISPLAY18 -Percent 100`；复核仅剩 `\\.\DISPLAY1 2560×1440 @100%`，`ROOT\DISPLAY\0001` 为 Disabled、服务 Stopped。

## 5. 真实中文 IME 走查（物理按键）

脚本：`ime-acceptance.ps1`；证据：`ime\`（6 张截图）、`ime.log`、`ime\tools3000-isolated.log`。**9 PASS / 0 FAIL**。

- 启动器聚焦后系统键盘布局为中文 `0x0804`（Microsoft Pinyin）；
- 物理键入 `nihao`：启动器输入框显示组合串 `ni'hao`，微软拼音候选窗（`1 你好 2 尼豪 …`）紧贴输入框下方出现（截图 `01-ime-composition-full.png`）；
- Space 选择首候选：提交为 `你好`，启动器查询该词并显示“没有匹配的结果”（`02b-ime-committed-launcher.png`）；
- 提交后 Esc 隐藏启动器；再次呼出键入 `shijie`（候选 `1 世界 …`，`03-ime-composition2.png`），第一次 Esc 仅取消组合（启动器保留，`04-ime-cancel-esc.png`），第二次 Esc 才隐藏启动器；
- 隔离实例优雅退出，无 stop timeout。

## 6. 浅色主题标题栏走查

脚本：`light-titlebar-acceptance.ps1`；证据：`light-titlebar\light-settings.png`、`light-titlebar.log`。**3 PASS / 0 FAIL**。

- 沙箱配置 `ui.appearance.theme=light`，系统 `AppsUseLightTheme=0`；
- 设置窗 `Zed::Window`（876×679 @96）：DWM 属性 20 读回 `0`；
- 标题栏像素（窗口相对 300,14）= `255,255,255`（浅色），内容区像素 = `242,244,248`（浅色）；
- 说明：设置窗标题栏为 GPUI 自绘浅色标题栏，随主题切换；30 号文档记录的“DWM 原生标题栏在系统深色下保持深色”属系统行为，不影响自绘标题栏。

## 7. 补充动态功能验收（17:35–17:50，物理点击/按键）

三项均在 `staging-mmdpi-1`（exe SHA `E62D8C01…`，与生产一致）的隔离 sandbox 执行，使用物理 SendInput 点击/按键；均 `FAILURE_COUNT=0`，隔离实例优雅退出。

### 7.1 设置“关于”页（检查更新、立即备份、恢复）

证据：`extras-about\`（8 张截图）、`about-evidence.txt`、`tools3000-about.log`。

- 物理点击“关于”页 → “检查更新”：日志 `更新检查完成: upToDate`，页面底部显示绿色“已是最新版本”（`03-about-after-checkupdate.png`、`04-about-bottom.png`）；
- 物理点击“立即备份配置”：生成 `config-20261225-173752.json`（1590 字节），日志 `PASS config.createBackup created a backup file`（`05/06-about-*.png`）；
- 物理点击“恢复” → 红色确认条 → “确认恢复”：生成 `pre-restore-config-20261225-173756.json` 安全备份，日志 `PASS config.restoreBackup wrote a pre-restore safety backup`，备份列表保留两个条目（`07-about-restore-confirm.png`、`08-about-after-restore.png`）；
- 结果：`FAILURE_COUNT=0`，隔离实例优雅退出。

### 7.2 剪贴板历史导出、导入与删除

证据：`extras-history\`（12 张截图、`history-evidence.txt`、`export-history.json`、`roundtrip-history.json`、两个实例日志）。

- **导出**：物理点击底栏“…” → “导出历史…” → 原生保存框（物理点击“保存”）；写出 `export-history.json`，`format=tools3000-clipboard-history`、`version=1`、`items=24`；
- **导入**：启动全新空 profile（`history.t3k` 不存在，界面 0 项），物理点击“…” → “导入历史…” → 原生打开框（物理点击“打开”）；`history.t3k` 由 0 增至 4373 字节，界面显示 22 项、状态“已导入 24 条”。说明：导出 24 条含 5 张图片、其中 2 组内容相同，剪贴板存储按内容去重后为 22 个唯一行（`08-after-import.png`）；
- **删除**：物理点击首行 + `Delete` 键；`history.t3k` 由 4373 变为 4206 字节，界面 21 项（`09-after-row-select.png`、`10-after-delete.png`）；
- **回环导出**：再次物理导出得到 `roundtrip-history.json`，`items=21`，与“唯一项 22 − 删除 1”一致（`12-after-roundtrip-export.png`）；
- 结果：两隔离实例均 `APP_EXITED=True`，`FAILURE_COUNT=0`。

### 7.3 启动器动作与 Everything 路由

证据：`extras-launcher\`（7 张截图、`launcher-actions-evidence.txt`、`tools3000-launcher-actions.log`）。

- `openLocation`：物理 `Shift+F10` → Down×2 → Enter；打开新 Explorer 窗口 `CabinetWClass`，标题 `Notepad - 文件资源管理器`，验证后关闭；
- `properties`：物理 `Shift+F10` → End → Enter；打开新 `#32770` 对话框，标题 `Notepad.exe 属性`，验证后关闭；
- **Everything 路由**：输入 `file: Tools3000`，物理 `Ctrl+Enter`；打开新 Everything 窗口 `EVERYTHING`，标题 `file: Tools3000 - Everything`；验证后关闭并清理测试拉起的 Everything 进程（既有 Everything PID 3116 未动）；
- 结果：`FAILURE_COUNT=0`，隔离实例优雅退出。

## 8. 证据目录索引

`D:\project\grok\tools3000\.tools3000-test-cache\gpui-physical-acceptance\`：
- 部署：`deploy-final-2.log`、`deploy-final-2-console.log`、`prod-final-state.txt`、`verify-deploy-post.log`、`verify-deploy-post2.log`
- 物理走查：`launcher\`、`clipboard\`、`settings\`、`capture\`、`notepad-fix-ab.log`、`dpi-125\`、`dpi-150\`、`clipboard-phase.log`
- 混合 DPI：`multimonitor-125c\` / `.log`、`multimonitor-150b\` / `.log`、`staging-mmdpi-1\`
- IME：`ime\`、`ime.log`、`ime-acceptance.ps1`
- 浅色标题栏：`light-titlebar\`、`light-titlebar.log`、`light-titlebar-acceptance.ps1`
- 补充验收：`extras-about\`、`extras-history\`、`extras-launcher\`（截图、证据日志、导出 JSON）
- 构建/测试：`build-mmdpi.log`、`cargo-test-mmdpi.log`、`api-push-mmdpi.log`、`pr-body-mmdpi.md`

## 9. 仍未验证（NOT RUN）

- 长截图多帧拼接端到端、截图工具栏“贴图/另存为”按钮（基础交互式截图选区/确认/复制/自动保存/热键取消，以及剪贴板图片钉桌面/双击解除/失焦销毁/工具栏复制均已实测通过）；
- `launcher.action` 的 `runAsAdmin` UAC 提权（会进入安全桌面，不能自动确认）与 `?query` 网页搜索（会打开默认浏览器）；`openLocation` / `properties` 已实测通过；
- 托盘右键菜单“检查更新”项（设置关于页“检查更新”已实测通过并显示“已是最新版本”；托盘菜单项未单独点击，避免触发额外更新网络/下载）；
- 生产实例（PID 17288，`--silent`）未人工逐项操作其窗口；所有交互证据来自与生产 exe 哈希一致的隔离 staging；
- ARM64、代码签名、安装包、干净 CI 环境（仓库当前未触发 checks）。

## 10. 清理状态

- 生产：PID 17288 存活，`deploy_dist` 52 文件，计划任务 Running；真实配置 SHA-256 已恢复为 `DF6195907E6899A2A0A91B11D640B98AE5536E4D9E26F7092394DBCEF16DEF4A`（测试期间生产 DialogEnhancer 曾记录测试目录，已清除并热加载；污染快照保存在 `gpui-physical-acceptance\config-polluted-20261225-174555.json`）；
- 显示：仅 `\\.\DISPLAY1` 2560×1440 @100%；ToDesk 虚拟屏已移除，适配器 Disabled、服务 Stopped、`ToDesk.exe` 已关闭；
- 进程/临时目录：仅生产 Tools3000 PID 17288、既有 Everything PID 3116、Explorer PID 8496；测试拉起的 Explorer/Everything 进程与窗口已清理；Temp 下 `t3k-*` 目录为 0；测试脚本与截图均位于 ignored 缓存目录，未提交。
