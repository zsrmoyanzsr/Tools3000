# Qiankun 性能优化、回归与生产部署

写于 2026-12-27（Asia/Shanghai）。分支 `perf/qiankun-optimization`，基线 `41e8c76010145ca629b1d125cb5724d8bf14b484`（PR #80 合并后），PR [#81](https://github.com/zsrmoyanzsr/Tools3000/pull/81)，合并提交 `e7da6d036818846ddda0ee53711999feb257e640`。本地提交 `1dd895d668c980eed4a2c5870718a264b7bdae76`，tree `3ba7b2ca0eef1843fc5b16ba700085e35d7906a7` 与合并后 `integration/gpui` tree 一致。

## 结论

- 用户授权“测完，性能优化完毕就可以部署了”后，完成性能修复、完整回归与隔离实机验收，并将 Qiankun（PR #80 + #81）部署到生产 `deploy_dist`。
- 新生产实例：**PID 30256**，`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`，2026-12-27 13:29:40 启动。
- 旧生产 PID 9876 通过 `WM_CLOSE` 优雅停止，未强杀；`deploy_dist` 保持 **52 个文件**，仅 Capture / Search / DialogEnhancer 三个插件。
- 部署前完整备份位于 `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-132909\deploy_dist`（52 个文件）与同目录 `config.before.json`。
- 真实配置因 Qiankun 一次性热键迁移产生 5 个预期新增键，其余内容逐键比对未变；迁移前副本已保留。

## 性能问题与根因

### 1. 冷扫描后搜索服务持续占用约一个 CPU 核心

诊断脚本 `qiankun-perf-diag.ps1` 在隔离沙箱运行冷扫描后，线程快照显示两个线程持续消耗 CPU：

| 采样点 | 服务 CPU 增量 / 3s |
| --- | --- |
| 冷索引就绪后 3s | 2609.4 ms |
| catchup 后 3s | 2203.1 ms |
| 中文文件名查询后 3s | 1421.9 ms |
| 全文查询后 3s | 1968.8 ms |

根因：全量 MFT 扫描没有 mmap 基线，`MftParser::StartListening()` 仍启动 `BackgroundHydrateLoop`，对全盘目录执行随机枚举并把约 359 万条记录回写私有索引；两个卷各有一个后台水合线程，持续与查询争用 `m_MapMutex`。此前性能脚本的 `service_idle_cpu_delta_3s=2218.8ms` 即由此引起，并非空闲泄漏。

修复：

- `ServiceStoragePolicy::shouldRunBackgroundHydration()` 仅允许“非机械盘 + mmap 基线生效”时启动后台水合，即只处理 mmap 基线之上的少量 Delta 记录。
- 全量 MFT 扫描后的未映射索引不再做全盘后台目录水合；搜索视口按需水合（SSD 100 条 / 80ms 预算），`size:` / `dm:` 过滤候选在锁外并行 stat。
- 新增策略单测覆盖四种组合（SSD/HDD × mapped/unmapped）。

### 2. 任务栏搜索 pill 周期性读取注册表

- `TaskbarSearchBox` 原每 1s 重新定位，并每秒读取 `SystemUsesLightTheme` 与 `TaskbarAl`。
- 现改为 2s 几何轮询；主题与居中任务栏设置缓存，仅在 `WM_SETTINGCHANGE` / `WM_THEMECHANGED` / `WM_DISPLAYCHANGE` / `WM_DPICHANGED` / `TaskbarCreated` 时刷新，并保留 30s 低频兜底。
- `WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` 与 `WM_MOUSEACTIVATE -> MA_NOACTIVATE` 契约未改。

### 3. GPUI 隐藏后工作集回收

- `main.cpp` 通过 `window.visibility` 跟踪 GPUI 可见表面位图；任一 GPUI 窗口可见时跳过静默工作集修剪，全部隐藏后延迟 1.2s 触发既有 `scheduleQuietIdleTrim`（仍遵守 HDD 不驱逐 pagefile 的既有保护）。
- `app.stopped` 时清零可见位图，避免异常退出路径残留“活跃”状态。

## 性能前后对比

隔离性能脚本：`qiankun-perf.ps1`；最终日志：`qiankun-perf-opt2-run.log`；汇总：`qiankun-perf\perf-summary.txt`。

| 指标 | 优化前 | 优化后（opt2） |
| --- | --- | --- |
| 冷索引 359 万条记录 | 26.6s（首次 perf）/ 18.2s（diag） | **13.4s**（另一次 20.6s，随系统负载波动） |
| 服务就绪后空闲 CPU / 3s | 2609.4 ms | **0 ms** |
| 查询后空闲 CPU / 3s | 2218.8 ms | **0 ms** |
| 冷索引就绪后内存 | WS 269.5 MB / Private 311.5 MB（修剪前采样） | 34.5–108.2 MB WS / **6.9 MB Private**（快照后修剪完成） |
| `size:>1kb` 过滤 | 未单独测量（依赖全盘后台水合） | **16 ms**，6 命中 |
| `dm:today` 过滤 | 未单独测量 | **15 ms**，15 命中 |
| 服务热启动（含输入触发、防抖、拉起与快照挂载） | 旧脚本未正确触发查询，无法比较 | **1327 ms**，ready=true |
| 应用隐藏后工作集 | 99.6 MB | **4.4 MB** |
| 应用隐藏后 5s CPU | 15.6–31.2 ms | **0–31.2 ms** |
| 进程数 | app=1、service=1 | app=1、service=1（生产空闲时仅 app=1） |

说明：`service_ready` 的 WS 差异主要来自采样时点——快照保存后 `PerformGentlePostWorkTrim` 会把工作集压到很低；Private 从 311.5 MB 降到 6.9 MB 才是内存占用实质下降。预览后应用 Private 仍约 164–166 MB，隐藏后通过静默修剪把 WS 降至 4.4 MB；Private 提交不会立刻归还系统，这是 Windows 工作集机制的正常行为。

## 回归验证

- **CMake Release（VS2022 x64，`TOOLS3000_ENABLE_GPUI=ON`）**：`Tools3000`、`Tools3000_Service`、三个插件、`Tools3000Tests_Search`、`Tools3000Tests_Core` 全部构建成功（最终日志 `C:\Users\Admin\AppData\Local\Temp\qiankun-build\build-final-opt.log`）。
- **C++ 单测**：
  - `Tools3000Tests_Search`：**144 / 144 passed**（含新增水合策略断言）。
  - `Tools3000Tests_Core` 预览定向：**23 / 23 passed**。
  - `Tools3000Tests_Core` 定向（TaskbarSearchBox / QiankunPreview / PluginManifest）：**12 / 12 passed**。
  - `Tools3000Tests_Capture`（ClipboardUtils）：**6 / 6 passed**。
- **Rust 单测**（本次未改 Rust，重新运行确认）：
  - `src/ui_gpui`：lib **220 passed / 1 ignored**；host_smoke **36**；clipboard_model **18**；launcher_model **25**；settings_model **19**；theme **23**。
  - `src/cli`：**13 passed**；`src/viewer`：**58 passed**。
- **隔离实机验收**：`qiankun-acceptance.ps1` 退出码 0（日志 `qiankun-acceptance-opt1-run.log`）。中文/拼音/同音字/通配符/正则/全文搜索、920×650 搜索面板、960×620 预览窗格、PDF/Markdown/XLSX/图片预览、Double+Ctrl 注入、任务栏 pill 门控激活、`Qiankun` 元数据与 `Qiankun 设置` 标题全部通过。
- **隔离性能测试**：`qiankun-perf.ps1` 退出码 0；新增 `size_filter` / `date_filter` 最小命中数断言通过。
- `git diff --check`：通过。

## 生产部署记录

### 部署前

- 生产 PID **9876**，路径 `D:\project\grok\tools3000\deploy_dist\Tools3000.exe`，启动于 2026-12-26 02:12:54。
- `deploy_dist` 共 **52** 个文件；`Tools3000.exe` SHA-256 `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`。
- 真实配置 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` SHA-256 `CAD6E64982E279103A03EA4A87F701720BE2965751C4E019DB8302DCFF17F9D3`。
- 备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-132909\deploy_dist`（52 文件，exe 哈希与源一致）与 `config.before.json`。
- 部署前本机无 `Tools3000.db`（生产未启动搜索服务）。

### 停止与复制

- 通过 `Tools3000_MessageWindow` 的 `WM_CLOSE` 优雅停止 PID 9876；日志记录 `GPUI stop completed in 30ms` / `GPUI runtime stopped`。
- 复制以下文件（显式文件列表，未使用 DLL 通配符；未复制 PDB 或已舍去插件）：
  - `Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe`
  - `plugins\Plugin_Capture.dll`、`Plugin_Search.dll`、`Plugin_DialogEnhancer.dll`
  - `resources\locales\native\{es-ES,ja-JP,ko-KR,pt-BR,ru-RU,zh-TW}.json`
- 3 个 `.plugin.json` 与旧部署逐字节一致，未改写。
- 部署后 `deploy_dist` 仍为 **52** 个文件；插件 DLL / JSON 各 **3** 个。

### 新部署哈希

| 文件 | SHA-256 |
| --- | --- |
| `Tools3000.exe` | `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8` |
| `Tools3000Core.dll` | `5306CB6BDA9FAFD8D9F7BCCA7C813734E718566A693D8B1B6EB05799BFF130D2` |
| `Tools3000_Service.exe` | `FC88299837E07A20619025420853A5F78744CDFFB37834C790976950945F5246` |
| `plugins\Plugin_Capture.dll` | `3F6B8544961742993189FCE3E46AA68D78548946205A89E2B16809940D4C9538` |
| `plugins\Plugin_Search.dll` | `0B7A091603717F3FB54FD90C7153D802B7C22AC6F7769E235CD0B781B40CA077` |
| `plugins\Plugin_DialogEnhancer.dll` | `CE9233EE7C6ABC1EF8634DA6D5EEE0280C720D807CF73A577B2507C42E128C12` |

以上均与构建输出逐一比对一致。`Tools3000.exe` 元数据：`ProductName='Qiankun'`、`FileDescription='Qiankun Desktop Search & Productivity Toolkit'`。

### 启动与部署后核对

- 2026-12-27 13:29:40 以 `--silent` 启动，新 PID **30256**，命令行 `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`。
- 生产日志（`C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log`）新增段确认：
  - `Qiankun v1.6.27 启动`
  - `[Hotkey] 已将默认热键迁移为 Toggle Search=Double+Ctrl、Toggle Spotlight=Double+Alt`
  - `任务栏搜索框已初始化 (enabled=true)`
  - `GPUI ready: capabilities=0x7`
  - 本次启动新增日志未出现 error / warn / fail。
- 窗口核对：`Tools3000_TaskbarSearchBox` 可见，`rect=1825,1392 212×40`，`exStyle=0x8080088`（`WS_EX_NOACTIVATE | LAYERED | TOOLWINDOW | TOPMOST`）；消息窗、GPUI `Zed::PlatformWindow`、设置/启动器窗口均隐藏；前台窗口未变化。
- 进程核对：仅 `Tools3000.exe` PID 30256；未触发搜索服务（`Tools3000_Service` 进程数 0）。空闲采样 WS **3.1–8.0 MB**、Private **~72 MB**、累计 CPU **0.25s**（启动约 1 分钟后）。
- 真实配置部署后 SHA-256 `8EF426B3EF7738811D2874BE1E188A915D1D0EDF65EDB97201B2A90AD45F1AA6`；与 `config.before.json` 逐键比对仅新增以下 5 项，其余用户设置全部保持不变：
  - `hotkeys/qiankunDoubleCtrlMigration = true`
  - `hotkeys/Toggle Search = "Double+Ctrl"`
  - `hotkeys/Toggle Spotlight = "Double+Alt"`
  - `spotlight/triggerDoubleCtrl = true`
  - `spotlight/triggerHotkey = "Double+Alt"`
- 部署后仍未生成 `Tools3000.db`，生产未启动搜索服务。

## 回退方式

1. 通过 `WM_CLOSE` 停止 PID 30256（或届时实际生产 PID），确认退出。
2. 将 `deploy-backups\qiankun-20261227-132909\deploy_dist` 的 52 个文件覆盖回 `deploy_dist`。
3. 若需恢复旧默认热键，可将同目录 `config.before.json` 覆盖回真实配置；仅回退程序则保留迁移后的配置也可运行。
4. 以 `deploy_dist\Tools3000.exe --silent` 启动，核对旧 exe 哈希 `E62D8C01…1CAEF` 与日志。

## 未验证项 / 边界

- 生产实例仍以 `--silent` 运行，未人工逐项打开生产窗口；所有交互验收来自与生产 exe 同 tree 构建的隔离 staging。
- 生产任务栏 pill 仅核对窗口样式、位置与前台未变化，未在生产桌面点击；点击/隐藏/显示在隔离实例门控验收中通过。
- 未做 24 小时长稳与多显示器混合 DPI 新布局逐屏走查；历史 GPUI 三窗混合 DPI 证据见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。
- 跳过全量后台水合后，未映射冷扫描会话中的 `size:` / `dm:` 依赖按需 stat；已验证常见过滤 15–16ms，极大候选池的首次 `size:` 过滤可能比全量预水合慢，但不会持续空转 CPU。
- 旧版 Office IFilter、加密压缩包、音视频真实播放、安装器/签名/ARM64/干净 CI 仍未验证，详见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。
