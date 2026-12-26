# Qiankun 交接索引

> **Qiankun 是 Tools3000 的新显示名**（中文语境可用「Qiankun（袖里乾坤）」/「袖里乾坤」作副标题）。内部文件名、兼容路径、配置键、命名管道、互斥体、AUMID、计划任务、插件 DLL 名、CLI 名与仓库名保持不变；见 [32-qiankun-brand.md](32-qiankun-brand.md)。

写于 2026-12-21 21:40（UTC+8），2026-12-27 更新到 Qiankun 功能批次 PR #80 之后。下一任先读本文件，再按任务打开对应分册。旧的单文件 `HANDOFF.md` 只保留入口，内容以本套文档为准。

项目目录：`D:\project\grok\tools3000`  
本地基线：上游 **v1.6.27**，提交 `baa2704`。Qiankun 功能批次 PR #80 的基线为 `f07a7e23b20a16ff016f7ce92bdcc19f9f247507`；合并后集成分支头以 GitHub 与 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md) 为准。按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 在 fork `zsrmoyanzsr/Tools3000` 走分支/PR/审查/合并；`vendor/`、`target/`、`.cargo/config.toml` 本地忽略不提交。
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
| [01-current-state.md](01-current-state.md) | 当前生产 PID 9876、GPUI v2 部署、`--silent`、热键、配置哈希与验证边界 |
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
| [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md) | 2026-12-27 Qiankun 功能批次：内置 NTFS 索引/拼音与同音字、全文搜索、搜索面板与预览、任务栏搜索框、双击 Ctrl、完整可见品牌清理、构建测试与隔离实机验收；生产未部署 |
| [PR_WORKFLOW.md](PR_WORKFLOW.md) | 集成 fork/分支拓扑、API 推送脚本、PR 审查合并流程 |
| [HANDOFF.md](HANDOFF.md) | 指向本索引的旧入口 |

## 当前正在跑什么

核对时间：2026-12-27（Asia/Shanghai）。生产已切换到 GPUI v2（PR #59–#65、#77、#78 等均已合并），当前以 `--silent` 运行。本轮 Qiankun 改名与内置搜索/预览批次已在隔离 staging 完成构建、测试与实机验收，但**尚未重新部署到生产 `deploy_dist`**；重新部署需用户明确授权，详见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

- 进程：PID **9876**
- 命令行：`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`
- 启动时间：2026-12-26 **02:12:54**（UTC+8）
- 启动方式：计划任务 `\Tools3000\Autorun for Admin`
- GPUI 日志：`GPUI host runtime starting: mode=auto, generation=1`；`GPUI ready: capabilities=0x7`
- 热键：`Toggle Search = Alt+Space`、`Toggle Clipboard = Win+V` 均注册成功
- 部署包：`deploy_dist` 共 **52 个文件**；仅保留 `capture` / `search` / `dialogenhancer` 3 个插件，无 Keycast / WindowKit 残留
- 部署二进制：`Tools3000.exe` SHA-256 `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`；`Tools3000Core.dll` 前缀 `00462B42…8D99`
- 部署备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-final-20261225-173059\deploy_dist`（52 个文件）
- 真实配置：SHA-256 `DF6195907E6899A2A0A91B11D640B98AE5536E4D9E26F7092394DBCEF16DEF4A`（测试期间 DialogEnhancer 曾记录测试目录，已清除并热加载恢复）
- 本批 PR **#59–#65**、**#77**（混合 DPI 剪贴板修复）、**#78**（物理验收记录）均已合并到 `integration/gpui`；功能细节见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)，验收细节见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。
- 本机验证：最终树 Rust 测试 195 passed / 1 ignored；GPUI ON CMake Release 构建成功；真实可见桌面物理走查（启动器 14、剪贴板 22、设置 18、截图 12 PASS）；单屏 DPI 125%/150%；双屏混合 DPI 各 29 PASS；真实中文 IME 9 PASS；浅色自绘标题栏 3 PASS；补充验收通过 OCR 真实识别、剪贴板图片钉桌面/双击解除/失焦销毁、设置关于页检查更新/备份/恢复、历史导出/导入/删除/回环导出、启动器 `openLocation`/`properties` 与 Everything 路由。
- 仍未验证：长截图多帧拼接端到端与截图工具栏“贴图/另存为”按钮；`launcher.action` 的 UAC 提权与 `?query` 网页搜索；托盘右键“检查更新”项；生产实例逐项人工操作（当前 `--silent`）；ARM64/签名/安装包/干净 CI。详见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md) 第 9 节。

除非已获授权并要求重新部署，**不要关掉生产 PID 9876，也不要弹出生产设置**。交互式动态验证使用隔离数据根（如 `TOOLS3000_DATA_ROOT` staging），不要拿生产实例当验收环境。

## 构建 / 部署 / 启动（最短路径）

先确认没有第二个编译在跑：

```powershell
Get-Process cmake,MSBuild,cl,link,cargo,rustc -ErrorAction SilentlyContinue
```

链接前先结束 `Tools3000.exe`，否则 LNK1104。当前生产实例是 PID **17288**，未经明确授权不要停止；下面的命令只作为通用增量构建/部署路径，重新部署前必须核对备份与回退。链接命令必须带 `/p:TrackFileAccess=false`。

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

GPUI crate 在 `src\ui_gpui`，要用 `cargo +nightly` 并传两个 rustflags。PR #19/#28 的可选 `TOOLS3000_ENABLE_GPUI` CMake target、#23 宿主适配与 v2 宿主扩展均已合入；GPUI ON 构建已在 2026-12-23 部署到生产。上面保留的是通用构建/部署步骤，不等于回退或重新部署已获授权。见 [13-gpui-migration.md](13-gpui-migration.md)、[20-gpui-build-integration.md](20-gpui-build-integration.md)、[24-gpui-cmake-link-ci.md](24-gpui-cmake-link-ci.md)、[29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

## 接手后第一件事

1. 看有没有还在跑的 `cmake --build` 或 `cargo`。有就等它结束，不要再开第二个。
2. 确认生产 `Tools3000.exe --silent`（PID **9876**）是否还在。在跑且任务不是重新部署，就让它继续跑。
3. 读 [02-requirements.md](02-requirements.md)、[11-do-not.md](11-do-not.md)、[13-gpui-migration.md](13-gpui-migration.md)。
4. 不要为了“看看界面”去弹设置。用户要验证时再用托盘或热键。
5. 按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 走分支、提交、PR、审查、合并；用户已授权正常开发流程。
6. 日常界面已经是 Rust + GPUI v2，生产 PID 9876 运行 GPUI。不要停止生产实例或把它当作动态验收环境；需要交互验证时使用隔离 staging。


