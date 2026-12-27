# 当前状态

核对时间：2026-12-27 23:56（Asia/Shanghai）。生产已部署 **乾坤（对照 Win顺打磨批次 PR #87–#91）**，以 `--silent` 运行。改动、全量测试与部署核对见 [36-qiankun-vs-winshun.md](36-qiankun-vs-winshun.md)；上一轮性能优化与部署见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)；功能批次见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

> 本文记录当前生产部署与代码状态。生产实例仍以 `--silent` 运行，没有逐项打开生产窗口做人工操作；动态交互证据来自与生产 exe 同 tree 构建的隔离 staging。

## 正在跑的程序

| 项 | 值 |
| --- | --- |
| 可执行文件 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` |
| 参数 | `--silent` |
| PID | **23096** |
| 启动时间 | 2026-12-27 23:55:21（UTC+8） |
| 启动方式 | 执行计划任务 `\Tools3000\Autorun for Admin`（动作 `deploy_dist\Tools3000.exe --silent`，工作目录 `deploy_dist`） |
| GPUI 模式 | 日志 `GPUI host runtime starting: mode=auto, generation=1` |
| GPUI 就绪 | 日志 `GPUI ready: capabilities=0x7` |
| 默认热键 | `Toggle Search = Alt+Space`、`Toggle Search Double Ctrl = Double+Ctrl`（独立别名）、`Toggle Spotlight = Double+Alt`、`Toggle Clipboard = Win+V` |
| `Tools3000.exe` | SHA-256 `AF5672DFC73AD33A5D2346C4B7D67AB77CB0C3DD344D5BBCDB183AA0BD20E79A`，与构建一致；`ProductName='乾坤'` |
| `Tools3000Core.dll` | SHA-256 `1E57060A1891D800D2D4DBE9D46ED8D6563C3A8A4EEDDA5F0C41CA4DC15E78F0`，与构建一致 |
| `Tools3000_Service.exe` | SHA-256 `6A08B663FA9D6A61F77E9B66E52BD0A4301EA0D0EAA6C6321952216D70F02FEE`，与构建一致 |
| 部署包 | `deploy_dist` 共 **52 个文件** |
| 插件 | 仅 `capture` / `search` / `dialogenhancer` 3 个插件；无 Keycast / WindowKit / Gesture 残留 |
| 任务栏 pill | 默认禁用；`Tools3000_TaskbarSearchBox` 窗口数量 0（仅显式设置 `/search/taskbarSearchBox=true` 才创建） |
| 真实配置 SHA-256 | `27B6D8F9098F37A21C313EE3261229A64940A888C4D46D1E630DB56EB2A9FD85`（部署前后与 `config.before.json` 一致；`Toggle Search=Alt+Space`、`Toggle Spotlight=Double+Alt` 保持生效） |
| 本次部署前备份 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-232322\deploy_dist`（52 个文件）及 `config.before.json` |

部署前原生产 PID 33944 已优雅关闭，新版本 23:55:21 启动后仅 `Tools3000.exe` 一个生产进程；未触发搜索服务（`Tools3000_Service` 进程数 0）。空闲采样 WS 3.0 MB、Private 71.3 MB、45 线程、477 句柄；所有窗口隐藏，无 `Tools3000_TaskbarSearchBox`；启动日志 0 error / 0 warning。


## `--silent`

- `src\main.cpp` 带 `--silent` 或 `--autostart` 启动时，`quietBoot` 为真，启动阶段不弹设置。
- 程序已经在跑时，第二个实例带 `--silent` / `--autostart` 会直接退出，不再广播“把设置叫到前台”。
- 不带 `--silent` 的第二实例会向已有实例请求显示设置；不要为了验收对生产实例执行这一步。
- GPUI `mode=auto` 下，生产启动日志确认进入 GPUI runtime 并 `GPUI ready: capabilities=0x7`。


## 日常窗口（乾坤 / GPUI v2）

- 三窗 capability 为 `0x7` / `0b111`：启动器 bit 0、剪贴板 bit 1、设置 bit 2。
- **启动器 / 搜索**：640 dip 基础布局，文件/内容搜索与预览扩展为 920/960 dip；支持内置 NTFS 索引（不依赖 Everything）、中文/全拼/首字母/同音字容错、通配符、`ext:`、正则、`content:` 全文与命中行；搜索面板支持类型/时间/大小/位置筛选、排序、列表/大图切换与预览窗格（PDF/Markdown/Office/压缩包/媒体等）。Office 预览优先复用本机 LibreOffice / GenOffice 无窗口转 PDF 后分页渲染，失败回退直接解析 / IFilter。
- **呼出热键**：`Toggle Search` 默认 `Alt+Space`，`Toggle Search Double Ctrl`（默认 `Double+Ctrl`）作为独立条目同时注册、可分别自定义；显式呼出热键不受全屏免打扰逻辑抑制。
- **任务栏搜索 pill**：默认关闭，不创建悬浮窗；仅显式设置 `/search/taskbarSearchBox=true` 时才启用。
- **剪贴板**：440×560；外侧预览 292 dip 宽（图片高 328、其它 180）；`Alt+1..9` 快捷粘贴、收藏与来源筛选、OCR、历史导出/导入、图片钉桌面/双击解除/失焦销毁；主窗隐藏后迟到预览更新不会再显示浮窗。
- **设置**：7 页（常规 / 剪贴板 / 搜索 / 截图 / 外观 / 快捷键 / 关于）+ 退出；关于页含检查更新、打开配置/日志目录、立即备份与恢复。
- **外观**：深色/浅色/跟随系统 × 5 强调色 × 舒适/紧凑；`appearance.changed` 刷新已打开的启动器/剪贴板/设置与原生标题栏。
- 原生 Win32 窗口仍保留为回退路径，但不再是生产日常入口。

完整功能与模块见 [04-ui.md](04-ui.md)、[33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)、[34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)、[35-qiankun-usability-office.md](35-qiankun-usability-office.md) 与 [36-qiankun-vs-winshun.md](36-qiankun-vs-winshun.md)。

## 性能基线（2026-12-27）

- 冷索引 359 万条记录：13.4s（另一次 20.6s，随系统负载波动）。
- 搜索服务冷索引就绪后空闲 CPU：**0 ms / 3s**（优化前 2609.4 ms / 3s）；查询后空闲 CPU：**0 ms / 3s**（优化前 2218.8 ms / 3s）。
- 冷索引后服务 Private：**6.9 MB**（优化前 311.5 MB）；热启动就绪约 1.33s。
- `size:>1kb` / `dm:today` 过滤：16 ms / 15 ms，证明跳过后台全量水合后按需 stat 正常。
- GPUI 应用隐藏后工作集：**4.4 MB**（优化前 99.6 MB）；隐藏后 5s CPU 0–31.2 ms。
- 生产空闲：仅 1 个 `Tools3000.exe` 进程；无搜索服务进程。

根因与前后数据见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

## 设置与关于

- 快捷键页支持总表过滤、冲突检测、重绑、恢复默认与清空禁用。
- 关于页显示版本/通道/路径，提供检查更新、打开配置/日志目录、立即备份和备份列表恢复；配置恢复后需重启生效。
- 隔离 staging 已用物理点击验证检查更新、立即备份与恢复（生成 `pre-restore-*` 安全备份）；生产实例为 `--silent`，未人工操作。
- 设置页 Spotlight 开关走 `spotlight.updateSettings`（#63），仅接受 `{enabled:bool}`。

## 托盘

- 托盘显示当前热键，并保留“检查更新”入口。
- 保留托盘左键动作配置、`IsPromoted = 0` 溢出区策略与关闭设置只隐藏的既有约束；托盘右键菜单“检查更新”项未单独点击。

## 插件加载与舍去功能

- 部署目录仅保留 Capture、DialogEnhancer、Search 三个插件；无 Keycast / WindowKit / Gesture 残留。
- 手势 / 热角、QuickLook、Text Expander、Keyboard Remapper、Window Manager、File Locksmith、Picasa、Remote 等仍不暴露、不默认启用。
- 旧 WebView 窗口、`ui/` 前端与 `WebView2Loader` 未恢复。


## 配置与日志

- 真实配置：`C:\Users\Admin\AppData\Local\Tools3000\config\config.json`。
- 日志目录：`C:\Users\Admin\AppData\Local\Tools3000\logs\`（文件 `tools3000.log`）。
- 本次重启未修改配置（部署前后 SHA-256 均为 `1C1BCA974E5A6BE886A5C929044AAD87C13FC3D8653F996459EE690FC8B7A267`）；`hotkeys/Toggle Search=Alt+Space`、`qiankunAltSpaceRestoreMigration=true` 保持生效。
- 生产启动日志确认：`乾坤 v1.6.27 启动`、`[Hotkey] 已恢复默认呼出键 Toggle Search=Alt+Space；双击 Ctrl 由 Toggle Search Double Ctrl 独立提供`、`注册快捷键成功: name=Toggle Search, def=Alt+Space, id=1`、`快捷键由底层键盘钩子引擎接管注册成功: name=Toggle Search Double Ctrl, def=Double+Ctrl`、`任务栏搜索框已禁用（默认不创建任务栏悬浮窗）`、`GPUI ready: capabilities=0x7`；新增日志无 error / warning。

## 当前验证边界

本机已验证：CMake Release（GPUI ON）全量重建；`Tools3000Tests_Search` 144/144、`Tools3000Tests_Core` 211 passed / 4 skipped / 0 failed、`Tools3000Tests_Capture` 334 passed / 3 skipped / 0 failed、`Tools3000Tests_Dialog` 31/31、`Tools3000Tests_Ui` 108 passed / 6 skipped / 0 failed；`Tools3000Tests_Gesture` 254/260（6 个为已舍去手势功能的环境类既有失败）；Rust `ui_gpui` 221 passed / 1 ignored、host_smoke 36、clipboard_model 18、launcher_model 25、settings_model 19、theme 23；CLI 13、Viewer 58；viewer/cli release 构建成功；隔离实机验收通过；生产部署已核对哈希、52 文件、3 插件、启动日志、窗口列表、配置与进程状态。

仍未验证（NOT RUN）：

- 生产实例（PID 2388，`--silent`）未在生产桌面合成按键或弹出窗口；生产热键证据为 `RegisterHotKey` 成功日志与隔离私有桌面端到端测试。
- Microsoft Office / WPS 未安装，因此未实现 MS Office COM 路径；GenOffice 默认选择路径通过环境变量强制单测覆盖，默认实际走 LibreOffice。
- 长截图多帧拼接端到端、截图工具栏“贴图/另存为”按钮；`launcher.action` 的 UAC 提权与 `?query` 网页搜索；托盘右键“检查更新”点击。
- 新 960px 预览布局未重新做多显示器/混合 DPI 逐屏走查；历史 GPUI 三窗混合 DPI 证据见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。
- 旧版 `.doc/.xls/.ppt/.wps/.et/.dps` 真实 IFilter 样本、加密压缩包、音视频真实播放、24 小时长稳、安装器/签名/ARM64/干净 CI。
- GitHub 仓库 Actions 未产生 checks（`statusCheckRollup=[]`），以本地构建/测试/实机隔离验收为证据。

详见 [35-qiankun-usability-office.md](35-qiankun-usability-office.md)、[34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md) 与 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

## 源码与部署是否一致

部署的 `Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe` 与 3 个插件 DLL 均与最终构建逐一比对一致；最终构建对应 `integration/gpui@1b9349c1e8909859fa341ef65b84dacc8bb23059`（PR #85 合并后）。相对 PR #83 仅 `plugins\Plugin_Capture.dll` 变化为 `0EA103FDA6AFF90C7552B8E2FCCBCC8F91EE987E37F6D5BC4F1EA1D933EF2CDD`；`Tools3000.exe` 仍为 `72995ABE8D7E5C9887452241C1490E4381B2BAE552C39D6A0F2C3EE9B38EF9F4`。后续若改源码但未重新构建/部署，以部署文件哈希与实际日志为准。
