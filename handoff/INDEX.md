# Qiankun 交接索引

> **Qiankun 是 Tools3000 的新显示名**（中文语境可用「Qiankun（袖里乾坤）」/「袖里乾坤」作副标题）。内部文件名、兼容路径、配置键、命名管道、互斥体、AUMID、计划任务、插件 DLL 名、CLI 名与仓库名保持不变；见 [32-qiankun-brand.md](32-qiankun-brand.md)。

写于 2026-12-21 21:40（UTC+8），2026-12-27 更新到 Qiankun 性能优化 PR #81 合并并部署生产之后。下一任先读本文件，再按任务打开对应分册。旧的单文件 `HANDOFF.md` 只保留入口，内容以本套文档为准。

项目目录：`D:\project\grok\tools3000`  
本地基线：上游 **v1.6.27**，提交 `baa2704`。Qiankun 功能批次 PR #80 的基线为 `f07a7e23b20a16ff016f7ce92bdcc19f9f247507`；性能优化 PR #81 合并后 `integration/gpui` 为 `e7da6d036818846ddda0ee53711999feb257e640`（tree `3ba7b2ca0eef1843fc5b16ba700085e35d7906a7`）。按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 在 fork `zsrmoyanzsr/Tools3000` 走分支/PR/审查/合并；`vendor/`、`target/`、`.cargo/config.toml` 本地忽略不提交。
用户用中文沟通，直接改，不要反复问。产物放在本项目目录内。

## 先读什么

1. 本文件：当前在跑什么、怎么编、怎么部署、怎么静默启动。
2. [01-current-state.md](01-current-state.md)：正在跑的进程、路径、窗口、托盘。
3. [02-requirements.md](02-requirements.md)：用户硬约束。动手前必读。
4. [11-do-not.md](11-do-not.md)：明确不要做的事。
5. 用户最新要求是日常界面改成 Rust + GPUI。先读 [13-gpui-migration.md](13-gpui-migration.md)。
   范围决定先读 [14-gpui-scope.md](14-gpui-scope.md)：当前没开的功能不再改造，直接从 GPUI 迁移范围舍去。
6. 改界面看 [04-ui.md](04-ui.md)；改搜索看 [05-search-everything.md](05-search-everything.md)；改构建看 [06-build-deploy-test.md](06-build-deploy-test.md)。
7. 问还有什么可完善，看 [12-remaining-improvements.md](12-remaining-improvements.md)。

## 分册

| 文件 | 内容 |
| --- | --- |
| [01-current-state.md](01-current-state.md) | 当前生产 PID 30256、Qiankun（PR #80/#81）部署、`--silent`、热键、配置哈希、性能基线与验证边界 |
| [02-requirements.md](02-requirements.md) | 用户要求和硬约束 |
| [03-architecture.md](03-architecture.md) | 原生窗口、搜索/启动器、剪贴板、设置、托盘、插件、Rust 内核、GPUI crate/runtime |
| [04-ui.md](04-ui.md) | 剪贴板 v2、外侧预览、启动器 v2、设置七页、主题/密度、字体 |
| [05-search-everything.md](05-search-everything.md) | 前缀、Ctrl+Enter、排序签名、卸载行 |
| [06-build-deploy-test.md](06-build-deploy-test.md) | 本机实际能用的构建、部署、测试命令 |
| [07-optimizations-todos.md](07-optimizations-todos.md) | 已做优化和剩余风险 |
| [08-pitfalls.md](08-pitfalls.md) | 已知坑 |
| [09-settings-tray-quit.md](09-settings-tray-quit.md) | 打开设置、隐藏托盘、退出 |
| [10-config.md](10-config.md) | 配置路径和重要键 |
| [11-do-not.md](11-do-not.md) | 不要做的事 |
| [12-remaining-improvements.md](12-remaining-improvements.md) | 全软件剩余可完善项：尽快做 / 值得做 / 以后 / 不要做 |
| [13-gpui-migration.md](13-gpui-migration.md) | 日常界面改 Rust + GPUI：v2 完成状态、生产部署与剩余验收 |
| [14-gpui-scope.md](14-gpui-scope.md) | 2026-12-21 晚范围决定：保留哪些、舍去哪些、Swarm 分工 |
| [15-gpui-contracts.md](15-gpui-contracts.md) | 启动器/剪贴板/设置/托盘接口契约与 C ABI 设计依据 |
| [16-dropped-features.md](16-dropped-features.md) | 舍去功能守卫盘点与防误开启清单 |
| [17-gpui-acceptance.md](17-gpui-acceptance.md) | 64 条 GPUI 验收矩阵 |
| [18-gpui-host-integration.md](18-gpui-host-integration.md) | 宿主集成方案、v2 新方法与延迟应答、实施状态与回退边界 |
| [19-gpui-build-result.md](19-gpui-build-result.md) | GPUI 冒烟构建、rustflags、实测窗口证据 |
| [20-gpui-build-integration.md](20-gpui-build-integration.md) | PR #19 合入的 GPUI CMake target、nightly/rustflags 与链接验收说明 |
| [21-gpui-status-sync.md](21-gpui-status-sync.md) | 截至 2026-12-23 的 PR、代码边界、验证证据、验收缺口与风险快照 |
| [22-gpui-baseline-deploy-prep.md](22-gpui-baseline-deploy-prep.md) | GPUI 基线与部署准备脚本 |
| [23-gpui-isolated-acceptance.md](23-gpui-isolated-acceptance.md) | 隔离验收脚本与安全边界 |
| [23-gpui-visual-audit.md](23-gpui-visual-audit.md) | 三窗视觉/交互静态审计与后续处理状态 |
| [24-gpui-cmake-link-ci.md](24-gpui-cmake-link-ci.md) | CMake staticlib 链接 CI 与重复符号守卫 |
| [25-gpui-host-smoke.md](25-gpui-host-smoke.md) | 假宿主三窗真实 GPUI 冒烟 |
| [26-gpui-isolated-acceptance-run.md](26-gpui-isolated-acceptance-run.md) | 首次隔离宿主验收记录 |
| [27-gpui-isolated-acceptance-rerun.md](27-gpui-isolated-acceptance-rerun.md) | 运行时 DLL 补齐后的 5/5 验收补跑与限制 |
| [28-gpui-visible-acceptance.md](28-gpui-visible-acceptance.md) | GPUI 真实宿主可见启动器隔离验收 |
| [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md) | PR #59–#65 功能批次、验证、生产部署、回退与未验证项 |
| [30-gpui-final-acceptance.md](30-gpui-final-acceptance.md) | 2026-12-25 最终门禁：剪贴板/设置 DPI 修复、真实可见走查、125%/150% DPI 实测、生产部署 PID 6824 与回退备份 |
| [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md) | 2026-12-25 物理验收收尾：混合 DPI 双屏实测（PR #77）、真实中文 IME、浅色标题栏、OCR/钉桌面、设置关于页、历史导出/导入、启动器动作与 Everything 路由、生产部署 PID 17288 与部署后冒烟 |
| [32-qiankun-brand.md](32-qiankun-brand.md) | 2026-12-27 用户可见品牌改名 Qiankun 与文档同步；内部标识/兼容路径不变；后续批次实现见 33 |
| [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md) | 2026-12-27 Qiankun 功能批次：内置 NTFS 索引/拼音与同音字、全文搜索、搜索面板与预览、任务栏搜索框、双击 Ctrl、完整可见品牌清理、构建测试与隔离实机验收；已随 PR #80 合并并部署 |
| [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md) | 2026-12-27 Qiankun 性能优化（冷扫描水合、任务栏 pill 缓存、隐藏工作集修剪）、回归测试、性能前后数据、生产部署 PID 30256、配置迁移与回退 |
| [35-qiankun-usability-office.md](35-qiankun-usability-office.md) | 2026-12-27 乾坤可用性修复：恢复 Alt+Space 呼出与独立双击 Ctrl 别名、默认禁用任务栏 pill、显示品牌改为乾坤、本机 LibreOffice/GenOffice 渲染 Office 预览、剪贴板浮窗守卫、生产部署 PID 31000 与回退 |
| [PR_WORKFLOW.md](PR_WORKFLOW.md) | 集成 fork/分支拓扑、API 推送脚本、PR 审查合并流程 |
| [HANDOFF.md](HANDOFF.md) | 指向本索引的旧入口 |

## 当前正在跑什么

核对时间：2026-12-27 16:41（Asia/Shanghai）。生产已部署 **乾坤（PR #83 可用性修复 + 本机 Office 预览 + PR #85 截图文件名编码修复）**，以 `--silent` 运行。完整修复与部署核对见 [35-qiankun-usability-office.md](35-qiankun-usability-office.md)。

- 进程：PID **2388**
- 命令行：`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`
- 启动时间：2026-12-27 **16:40:50**（UTC+8）
- 启动方式：部署后手动 `Start-Process --silent`；计划任务 `\Tools3000\Autorun for Admin` 保持 `Ready`，指向同一路径与参数
- GPUI 日志：`GPUI host runtime starting: mode=auto, generation=1`；`GPUI ready: capabilities=0x7`
- 热键：`Toggle Search = Alt+Space`（`RegisterHotKey` id=1）、`Toggle Search Double Ctrl = Double+Ctrl`（独立别名）、`Toggle Spotlight = Double+Alt`、`Toggle Clipboard = Win+V`
- 任务栏 pill：默认禁用，`Tools3000_TaskbarSearchBox` 窗口数量 0（仅显式设置 `/search/taskbarSearchBox=true` 才创建）
- 部署包：`deploy_dist` 共 **52 个文件**；仅保留 `capture` / `search` / `dialogenhancer` 3 个插件，无 Keycast / WindowKit 残留
- 部署二进制：`Tools3000.exe` SHA-256 `72995ABE8D7E5C9887452241C1490E4381B2BAE552C39D6A0F2C3EE9B38EF9F4`（`ProductName='乾坤'`）；`Tools3000Core.dll` `18D45B099BBC0FAEB0BFA4730C146182C8FE698509390BCDD511AB553D5BA940`；`Tools3000_Service.exe` `842440795DC2037DF65AB3E4CC5E4DEB179DF2873B16AC1A83CEEA9791F38F0A`；`plugins\Plugin_Capture.dll` `0EA103FDA6AFF90C7552B8E2FCCBCC8F91EE987E37F6D5BC4F1EA1D933EF2CDD`
- 部署备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-164042\deploy_dist`（52 个文件）及 `config.before.json`
- 真实配置：SHA-256 `1C1BCA974E5A6BE886A5C929044AAD87C13FC3D8653F996459EE690FC8B7A267`（本次重启未改配置；`Toggle Search=Alt+Space` 与 `qiankunAltSpaceRestoreMigration=true` 保持生效）
- 已合并 PR：**#59–#65、#77、#78、#80、#81、#83、#85**；当前 `integration/gpui@1b9349c1e8909859fa341ef65b84dacc8bb23059`；可用性修复、截图文件名修复与部署见 [35-qiankun-usability-office.md](35-qiankun-usability-office.md)。
- 本机验证：CMake Release（GPUI ON）全量重建；`Tools3000Tests_Search` 144/144；Core 211 passed / 4 skipped；Capture 334 passed / 3 skipped；Dialog 31/31；Ui 108 passed / 6 skipped；Gesture 254/260（6 个已舍去手势功能的既有环境失败）；Rust `ui_gpui` 221 passed / 1 ignored、host_smoke 36、clipboard_model 18、launcher_model 25、settings_model 19、theme 23；CLI 13、Viewer 58；viewer/cli release 构建成功；隔离实机验收通过（含 DOCX 本机 Office 渲染、Alt+Space 与 Double+Ctrl 呼出、默认无 pill、乾坤品牌）。
- 仍未验证：生产实例（PID 2388，`--silent`）未在生产桌面合成按键/弹出窗口；MS Office COM 路径（本机仅装 LibreOffice 与 GenOffice）；长截图/截图工具栏“贴图/另存为”、`launcher.action` UAC 与 `?query` 网页搜索、托盘右键“检查更新”、新 960px 预览布局多显示器混合 DPI、旧版 Office 真实 IFilter 样本、加密压缩包、音视频真实播放、24h 长稳、安装器/签名/ARM64/干净 CI。

除非已获授权并要求重新部署，**不要关掉生产 PID 2388，也不要弹出生产设置**。交互式动态验证使用隔离数据根（如 `TOOLS3000_DATA_ROOT` staging），不要拿生产实例当验收环境。

## 构建 / 部署 / 启动（最短路径）

先确认没有第二个编译在跑：

```powershell
Get-Process cmake,MSBuild,cl,link,cargo,rustc -ErrorAction SilentlyContinue
```

链接前先结束 `Tools3000.exe`，否则 LNK1104。当前生产实例是 PID **30256**，未经明确授权不要停止；下面的命令只作为通用增量构建/部署路径，重新部署前必须核对备份与回退。链接命令必须带 `/p:TrackFileAccess=false`。

```powershell
Stop-Process -Name Tools3000 -Force -ErrorAction SilentlyContinue
cmake --build D:\project\grok\tools3000\build --config Release --target Tools3000 -- /m:2 /p:TrackFileAccess=false
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000.exe D:\project\grok\tools3000\deploy_dist\Tools3000.exe -Force
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000Core.dll D:\project\grok\tools3000\deploy_dist\Tools3000Core.dll -Force
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000_Service.exe D:\project\grok\tools3000\deploy_dist\Tools3000_Service.exe -Force
Start-Process -FilePath D:\project\grok\tools3000\deploy_dist\Tools3000.exe -ArgumentList '--silent' -WorkingDirectory D:\project\grok\tools3000\deploy_dist
```

如果改了插件，还要把 `build\bin\plugins\Release\Plugin_*.dll` 复制到 `deploy_dist\plugins\`。

`cmake` 在本机 PATH 里可用，实际路径是：

`C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe`

PowerShell 用 `C:\Program Files\PowerShell\7\pwsh.exe`（7.6.4）。VS 2022 Community，生成器 `Visual Studio 17 2022`。

不要用 `scripts\quick_dev.ps1` 当默认部署：它会杀进程、全量 `--parallel 16` 编译，并且默认**不带** `--silent` 启动，可能弹出界面。若必须用，加 `-NoRun`，启动仍要自己带 `--silent`。它也不传 `TrackFileAccess=false`。

`deploy.ps1 -Quick` 会检查 `C:\Users\Admin\AppData\Local\Tools3000-BuildTools\vcpkg\scripts\buildsystems\vcpkg.cmake`。写本文时该目录只剩 `.git`，这份检查会失败。日常增量编译走上面的 `cmake --build`，不要先跑 `deploy.ps1`。

GPUI crate 在 `src\ui_gpui`，要用 `cargo +nightly` 并传两个 rustflags。PR #19/#28 的可选 `TOOLS3000_ENABLE_GPUI` CMake target、#23 宿主适配与 v2 宿主扩展均已合入；GPUI ON 构建已部署到生产（当前为 Qiankun PR #80/#81，见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)）。上面保留的是通用构建/部署步骤，不等于回退或重新部署已获授权。见 [13-gpui-migration.md](13-gpui-migration.md)、[20-gpui-build-integration.md](20-gpui-build-integration.md)、[24-gpui-cmake-link-ci.md](24-gpui-cmake-link-ci.md)、[29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

## 接手后第一件事

1. 看有没有还在跑的 `cmake --build` 或 `cargo`。有就等它结束，不要再开第二个。
2. 确认生产 `Tools3000.exe --silent`（PID **30256**）是否还在。在跑且任务不是重新部署，就让它继续跑。
3. 读 [02-requirements.md](02-requirements.md)、[11-do-not.md](11-do-not.md)、[13-gpui-migration.md](13-gpui-migration.md)。
4. 不要为了“看看界面”去弹设置。用户要验证时再用托盘或热键。
5. 按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 走分支、提交、PR、审查、合并；用户已授权正常开发流程。
6. 日常界面已经是 Rust + GPUI v2（Qiankun），生产 PID 30256 运行 GPUI。不要停止生产实例或把它当作动态验收环境；需要交互验证时使用隔离 staging。


