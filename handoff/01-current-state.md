# 当前状态

核对时间：2026-12-27 13:30（Asia/Shanghai）。生产已部署 **Qiankun（PR #80 功能批次 + PR #81 性能优化）**，以 `--silent` 运行。本轮完整性能数据、回归结果与部署核对见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)；功能批次见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)；上一轮 GPUI 物理验收见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。

> 本文记录当前生产部署与代码状态。生产实例仍以 `--silent` 运行，没有逐项打开生产窗口做人工操作；动态交互证据来自与生产 exe 同 tree 构建的隔离 staging。

## 正在跑的程序

| 项 | 值 |
| --- | --- |
| 可执行文件 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` |
| 参数 | `--silent` |
| PID | **30256** |
| 启动时间 | 2026-12-27 13:29:40（UTC+8） |
| 启动方式 | 部署后手动 `Start-Process --silent`；计划任务 `\Tools3000\Autorun for Admin` 保持 `Ready`，指向同一路径与参数 |
| GPUI 模式 | 日志 `GPUI host runtime starting: mode=auto, generation=1` |
| GPUI 就绪 | 日志 `GPUI ready: capabilities=0x7` |
| 默认热键 | `Toggle Search = Double+Ctrl`、`Toggle Spotlight = Double+Alt`、`Toggle Clipboard = Win+V` |
| `Tools3000.exe` | SHA-256 `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8`，与构建一致；`ProductName='Qiankun'` |
| `Tools3000Core.dll` | SHA-256 `5306CB6BDA9FAFD8D9F7BCCA7C813734E718566A693D8B1B6EB05799BFF130D2`，与构建一致 |
| `Tools3000_Service.exe` | SHA-256 `FC88299837E07A20619025420853A5F78744CDFFB37834C790976950945F5246`，与构建一致 |
| 部署包 | `deploy_dist` 共 **52 个文件** |
| 插件 | 仅 `capture` / `search` / `dialogenhancer` 3 个插件；无 Keycast / WindowKit / Gesture 残留 |
| 任务栏 pill | `Tools3000_TaskbarSearchBox` 可见，`rect=1825,1392 212×40`，`exStyle=0x8080088`（不抢焦点、不占 Alt+Tab） |
| 真实配置 SHA-256 | `8EF426B3EF7738811D2874BE1E188A915D1D0EDF65EDB97201B2A90AD45F1AA6`（部署前 `CAD6E649…F9D3`；仅新增 5 个预期 Qiankun 热键迁移键） |
| 本次部署前备份 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-132909\deploy_dist`（52 个文件）及 `config.before.json` |

旧生产 PID 9876 已通过 `WM_CLOSE` 优雅停止，日志为 `GPUI stop completed in 30ms` / `GPUI runtime stopped`。部署后仅 `Tools3000.exe` 一个生产进程；未触发搜索服务（`Tools3000_Service` 进程数 0，尚未生成 `Tools3000.db`）。空闲采样 WS 3.1–8.0 MB、Private ~72 MB、累计 CPU 0.25s。

## `--silent`

- `src\main.cpp` 带 `--silent` 或 `--autostart` 启动时，`quietBoot` 为真，启动阶段不弹设置。
- 程序已经在跑时，第二个实例带 `--silent` / `--autostart` 会直接退出，不再广播“把设置叫到前台”。
- 不带 `--silent` 的第二实例会向已有实例请求显示设置；不要为了验收对生产实例执行这一步。
- GPUI `mode=auto` 下，生产启动日志确认进入 GPUI runtime 并 `GPUI ready: capabilities=0x7`。

## 日常窗口（Qiankun / GPUI v2）

- 三窗 capability 为 `0x7` / `0b111`：启动器 bit 0、剪贴板 bit 1、设置 bit 2。
- **启动器 / 搜索**：640 dip 基础布局，文件/内容搜索与预览扩展为 920/960 dip；支持内置 NTFS 索引（不依赖 Everything）、中文/全拼/首字母/同音字容错、通配符、`ext:`、正则、`content:` 全文与命中行；搜索面板支持类型/时间/大小/位置筛选、排序、列表/大图切换与预览窗格（PDF/Markdown/Office/压缩包/媒体等）。
- **任务栏搜索 pill**：任务栏内不抢焦点入口，点击呼出启动器；默认 `Double+Ctrl` 也可呼出。任务栏 pill 不是任务栏内联文本输入框。
- **剪贴板**：440×560；外侧预览 292 dip 宽（图片高 328、其它 180）；`Alt+1..9` 快捷粘贴、收藏与来源筛选、OCR、历史导出/导入、图片钉桌面/双击解除/失焦销毁。
- **设置**：7 页（常规 / 剪贴板 / 搜索 / 截图 / 外观 / 快捷键 / 关于）+ 退出；关于页含检查更新、打开配置/日志目录、立即备份与恢复。
- **外观**：深色/浅色/跟随系统 × 5 强调色 × 舒适/紧凑；`appearance.changed` 刷新已打开的启动器/剪贴板/设置与原生标题栏。
- 原生 Win32 窗口仍保留为回退路径，但不再是生产日常入口。

完整功能与模块见 [04-ui.md](04-ui.md)、[33-qiankun-feature-batch.md](33-qiankun-feature-batch.md) 与 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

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
- 本次启动按设计写入 5 个 Qiankun 一次性热键迁移键（`hotkeys/qiankunDoubleCtrlMigration`、`hotkeys/Toggle Search`、`hotkeys/Toggle Spotlight`、`spotlight/triggerDoubleCtrl`、`spotlight/triggerHotkey`），其余配置逐键比对未变；迁移前副本为备份目录内 `config.before.json`。
- 生产启动日志确认：`Qiankun v1.6.27 启动`、热键迁移、`任务栏搜索框已初始化 (enabled=true)`、`GPUI ready: capabilities=0x7`；新增日志无 error / warn / fail。

## 当前验证边界

本机已验证：CMake Release（GPUI ON）构建；`Tools3000Tests_Search` 144/144、`Tools3000Tests_Core` 预览 23/23、Core 定向 12/12、`Tools3000Tests_Capture` ClipboardUtils 6/6；Rust `ui_gpui` 220 passed / 1 ignored、host_smoke 36、clipboard_model 18、launcher_model 25、settings_model 19、theme 23；CLI 13、Viewer 58；隔离实机验收（搜索/预览/Double+Ctrl/任务栏 pill/品牌/设置）通过；隔离性能脚本通过；生产部署已核对哈希、52 文件、3 插件、启动日志、窗口样式、配置差异与进程状态。

仍未验证（NOT RUN）：

- 生产实例（PID 30256，`--silent`）未逐项人工打开窗口操作；生产任务栏 pill 仅核对样式/位置/前台未变化，未在生产桌面点击。
- 长截图多帧拼接端到端、截图工具栏“贴图/另存为”按钮；`launcher.action` 的 UAC 提权与 `?query` 网页搜索；托盘右键“检查更新”点击。
- 新 960px 预览布局未重新做多显示器/混合 DPI 逐屏走查；历史 GPUI 三窗混合 DPI 证据见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。
- 旧版 `.doc/.xls/.ppt/.wps/.et/.dps` 真实 IFilter 样本、加密压缩包、音视频真实播放、24 小时长稳、安装器/签名/ARM64/干净 CI。
- GitHub 仓库 Actions 未产生 checks（`statusCheckRollup=[]`），以本地构建/测试/实机隔离验收为证据。

详见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md) 与 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

## 源码与部署是否一致

部署的 `Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe` 与 3 个插件 DLL 均与最终构建逐一比对一致；最终构建对应 `integration/gpui@e7da6d036818846ddda0ee53711999feb257e640`（PR #81 合并后，tree `3ba7b2ca0eef1843fc5b16ba700085e35d7906a7`），部署的 `Tools3000.exe` SHA-256 为 `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8`。后续若改源码但未重新构建/部署，以部署文件哈希与实际日志为准。
