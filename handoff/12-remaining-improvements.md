# 剩余可完善项

更新于 2026-12-23（UTC+8）。动手前仍先读 [02-requirements.md](02-requirements.md)、[11-do-not.md](11-do-not.md) 和 [13-gpui-migration.md](13-gpui-migration.md)。

## 最新状态（2026-12-23）

- 生产进程 PID **26952**，命令行 `D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`；经计划任务 `\Tools3000\Autorun for Admin` 于 2026-12-23 21:51:07 启动。
- 当前为 **GPUI v2** 部署，日志 `mode=auto, generation=1`、`capabilities=0x7`，`Alt+Space` / `Win+V` 注册成功。
- `deploy_dist` 共 **52 个文件**，仅保留 Capture / Search / DialogEnhancer 3 个插件，无 Keycast / WindowKit 残留。
- 真实配置 SHA-256 保持 `9360DA4C87E662DD85C2092BEE354894A278ADF1AFEBF11631A9BD1318A079A6`；旧部署备份在 `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-20261223-215037\deploy_dist`。
- PR #59–#65 已全部合并到 `integration/gpui`；本机测试、GPUI ON Release 构建、Search 过滤测试与隔离 staging 已执行，细节见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。
- 生产目前是 `--silent`，真实窗口交互尚未人工逐项验收。以下把“代码已完成、动态未验证”和“确实待做”分开。

用户说过的长期边界（不要回退）：不接回 WebView；不整包合并上游 v1.6.28–v1.7.13；不加宽剪贴板、不把预览画进列表；不打开鼠标手势/舍去功能；不把托盘图标提升到任务栏外；`--silent` 不弹设置；更新通道保持 `local`。

---

## 已完成（截至 2026-12-23）

### 剪贴板 v2（#59 / #61 / #65）

- `Alt+1..9` 快捷粘贴与前 9 行徽标。
- 收藏筛选（host `kind=pinned` + 客户端 `pinned` 兜底）与 `sourceApp` 来源筛选。
- 图片 OCR（加载/失败/重试、丢弃过期响应、复制文字）。
- 历史导出/导入（原生对话框、取消不算失败、导入后刷新、JSON 校验与 PNG base64）。
- `clipboard.query` / `getItem` 恒含 `sourceApp`；`clipboard.updateSettings` 全字段热更新。
- 剪贴板与预览窗改用 `theme::palette()`，密度作用于行高、内边距、菜单、预览与 OCR 面板；固定 440×560、外侧预览 292 dip（图片 328/其它 180）。

### 启动器 v2（#60 / #61 / #65 / #64）

- 分类 chips（全部/应用/文件/书签）与 `Ctrl+Tab` / `Ctrl+Shift+Tab`。
- 固定置顶（`launcher.pin`、行 `pinned`、Ctrl+P/右键、`/search/launcherPins` 持久化）。
- 上下文菜单（打开、管理员运行仅 exe/lnk/msi/bat/cmd、打开位置、复制路径/名称、固定/取消固定、属性）。
- 内联计算（`+ - * / ^ % ( )`、一元负号、`sqrt/abs/round`）与单位换算（长度/重量/温度/数据/时间）。
- `?query` 网页搜索行、`launcher.action webSearch`、选中行详情条。
- 保持 640 dip 宽、最多 8 行、滚动与 Everything `Ctrl+Enter` 语义；`InstalledAppIndex` 与 `LauncherBackend` 已收敛为共享单实例。
- 卸载查询改为只读快照 + 后台 worker（5 分钟 TTL），查询不等待注册表扫描。

### 设置、主题与宿主（#61–#63 / #65）

- 7 页设置：常规、剪贴板、搜索、截图、外观、快捷键、关于 + 退出。
- 外观：深色/浅色/跟随系统 × 5 种强调色 × 舒适/紧凑；`appearance.changed` 刷新启动器/剪贴板/预览；原生标题栏跟随主题。
- 快捷键总表：读取、冲突检测、重绑、恢复默认、清空禁用。
- 关于页：版本/通道/路径、检查更新、打开配置/日志目录、立即备份、备份列表恢复。
- Spotlight 开关、对话框增强 8 项、插件开关（仅允许 id）；Clipboard 页补齐粘贴队列、排除应用、纯文本优先、窗口位置模式、`maxImageMb`、`keepOpenAfterDrag`。
- 新宿主方法：`hotkey.*`、`plugins.*`、`dialog.updateConfig`、`appearance.update`、`app.*`、`config.*`、`launcher.pin/action`、`clipboard.ocr/exportHistory/importHistory`；`GpuiHostAdapter` 支持延迟应答。

### 性能（#64）

- `InstalledAppIndex` 移入 `Tools3000Core`，`Tools3000.exe` 与 `Plugin_Search.dll` 共享同一实例；`SearchPlugin` shutdown 不关闭共享索引；`search_objects` 移除该源。
- 截图剪贴板复制改为 FIFO 异步 worker，epoch 校验 continuation，顺序保持保存 → 复制 → toast → 历史 → OCR，shutdown 排空并 join。

---

## 1. 尽快做（动态验收，优先于新增功能）

### 1.1 隔离 staging 逐项实窗验收

用 `TOOLS3000_DATA_ROOT` 沙箱，不碰生产 PID 26952、真实配置和 `deploy_dist`。优先补齐：

- 启动器：分类切换、固定/取消固定、右键菜单、详情条、计算/换算、`?query`、Everything 前缀与 `Ctrl+Enter`。
- 剪贴板：快捷粘贴、收藏/来源筛选、OCR、导出/导入原生对话框、预览窗与粘贴目标恢复。
- 设置：7 页全量走查、快捷键冲突/重绑、保存失败重读、关闭只隐藏与退出。
- 外观：浅色/深色/跟随系统、5 种强调色、舒适/紧凑，实时刷新已打开的启动器/剪贴板/预览。

### 1.2 真实环境验证

- 真实 IME：中文/emoji 组合输入、caret/选区/marked text。
- 多显示器与 96/150/200% 混合 DPI、窄工作区、睡眠唤醒。
- 托盘“检查更新”点击、当前热键显示与托盘菜单；不要为了验收弹生产设置。
- `launcher.action`：`runAsAdmin`（UAC）、属性、网页搜索、`openUrl` 的真实环境点击。
- `app.checkUpdate` 本地更新检查流程；`config.restoreBackup` 恢复后重启生效。
- 交互式截图、长截图、异步复制顺序与捕获插件在部署实例中的实际行为。
- 外部进程修改配置时（设置窗未打开）是否触发 appearance 刷新。
- 真实生产窗口交互逐项验收，以及多 DPI / ARM64 / 签名 / 安装包 / 干净 CI。

---

## 2. 值得做（质量和性能）

- `BrowserBookmarkIndex` / `SystemCommandCatalog` / `GhostDownloadBridge` / `LinkOpenRules` / `PinyinEngine` 仍有 `search_objects` 副本；继续评估哪些可安全收敛为单实例或共享核心实现。
- 卸载命令缓存 5 分钟 TTL：评估过期后的刷新体验，避免刚过期时显示旧快照。
- 检查剪贴板 400ms 合并窗口内强杀仍可能丢掉最后一次写入的窗口；不要为此破坏现有合并/退出刷盘。
- 核对 `Settings` 页所有字段的热更新与重启语义，减少“仍需重启”的隐性项（除已明确的备份恢复重启）。
- 无 checks 报告的 GitHub Actions 状态需要保持透明；后续若恢复 CI，再补真实 checks 与跨机验证。

---

## 3. 可选 / 以后

- 启动器全拼搜索的进一步覆盖、书签默认入口表现。
- OCR 更多语言/版面识别质量与错误恢复细化。
- 导入的历史格式兼容性与大文件进度反馈。
- `deploy.ps1` 仍是历史工具，不能当日常入口；vcpkg 不完整时不要依赖它修复。
- `src\ui` 中仍留有 WebView 测试空壳和策略纯函数；若清理，先确认测试是否仍编译这些符号。
- `src\ui_gpui\target` 与 `vendor` 是本地 ignored 构建缓存，不是部署内容，不要提交。

---

## 4. 不要做

- 把设置、剪贴板、托盘右键、Alt+Space 改回 WebView2。
- 重新打开旧 SearchWindow、QuickLook、TrayWindow 的 WebView2 创建。
- 整包合并上游 v1.6.28–v1.7.13，或整包搬上游 v1.7 的 GPUI 树。
- 把剪贴板加宽，或把预览画进列表；固定尺寸和外侧预览不要改坏。
- 打开鼠标手势、加载 `Plugin_Gesture`，或添加会把它打开的入口。
- 把托盘图标提升到任务栏外面（`IsPromoted = 1`）。
- 开机或 `--silent` 启动时弹出设置；把注册表 Run 自启加回去。
- 自己做全盘文件搜索替代 Everything，或让 `file:` 重新叫醒 `Tools3000_Service`；为文件排序改 MFT / 索引内核。
- 把默认更新检查指回 GitHub 或 `api.tools3000.org`；恢复「问题反馈」。
- 把界面压回近黑，或退回 ClearType / GDI+D2D 叠字。
- 用 `ConvertTo-Json` 重写整个 `config.json`；为了“补全默认键”改用户配置。
- 未经用户明确授权，删除录屏、贴图、OCR、对话框增强、Spotlight 或新增功能。
- 在未备份、未获授权时停止 PID 26952 或改写 `deploy_dist`。
- 安装、配置、建议代理或 VPN。

---

## 建议动手顺序

1. 先按 1.1 在隔离 staging 做交互式走查，补齐 29 号记录中 NOT RUN 的窗口项。
2. 再按 1.2 验证 IME、多 DPI、托盘/更新检查、UAC/属性/网页搜索、截图与捕获插件。
3. 修完实际发现的问题后再评估第 2 节的单实例清理与缓存体验。
4. 任何影响部署的改动仍按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 走分支、PR、审查、备份和 `--silent` 启动。
