# Tools3000 交接索引

写于 2026-12-21 21:40（UTC+8）。下一任先读本文件，再按任务打开对应分册。旧的单文件 `HANDOFF.md` 只保留入口，内容以本套文档为准。

项目目录：`D:\project\grok\tools3000`  
本地基线：上游 **v1.6.27**，提交 `baa2704`。当前按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 在 fork `zsrmoyanzsr/Tools3000` 的 `integration/gpui` 走分支/PR/审查/合并；`vendor/`、`target/`、`.cargo/config.toml` 本地忽略不提交。  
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
| [01-current-state.md](01-current-state.md) | 正在跑的二进制、`--silent`、托盘溢出、剪贴板 440×560、外侧预览、原生 Win32、DirectWrite、UiGlass |
| [02-requirements.md](02-requirements.md) | 用户要求和硬约束 |
| [03-architecture.md](03-architecture.md) | 原生窗口、搜索/启动器、剪贴板、设置、托盘、插件、Rust 内核、GPUI 草稿 |
| [04-ui.md](04-ui.md) | 剪贴板、预览、启动器、设置四页、玻璃/发丝线、字体 |
| [05-search-everything.md](05-search-everything.md) | 前缀、Ctrl+Enter、排序签名、卸载行 |
| [06-build-deploy-test.md](06-build-deploy-test.md) | 本机实际能用的构建、部署、测试命令 |
| [07-optimizations-todos.md](07-optimizations-todos.md) | 已做优化和剩余风险 |
| [08-pitfalls.md](08-pitfalls.md) | 已知坑 |
| [09-settings-tray-quit.md](09-settings-tray-quit.md) | 打开设置、隐藏托盘、退出 |
| [10-config.md](10-config.md) | 配置路径和重要键 |
| [11-do-not.md](11-do-not.md) | 不要做的事 |
| [12-remaining-improvements.md](12-remaining-improvements.md) | 全软件剩余可完善项：尽快做 / 值得做 / 以后 / 不要做 |
| [13-gpui-migration.md](13-gpui-migration.md) | 用户最新要求：日常界面改 Rust + GPUI。当前做到哪、卡在哪、下一步 |
| [14-gpui-scope.md](14-gpui-scope.md) | 2026-12-21 晚范围决定：保留哪些、舍去哪些、Swarm 分工 |
| [15-gpui-contracts.md](15-gpui-contracts.md) | 启动器/剪贴板/设置/托盘接口契约与 C ABI 建议 |
| [16-dropped-features.md](16-dropped-features.md) | 舍去功能守卫盘点与防误开启清单 |
| [17-gpui-acceptance.md](17-gpui-acceptance.md) | 64 条 GPUI 验收矩阵 |
| [18-gpui-host-integration.md](18-gpui-host-integration.md) | CMake/C ABI/线程/回退/部署方案 |
| [19-gpui-build-result.md](19-gpui-build-result.md) | GPUI 冒烟构建、rustflags、实测窗口证据 |
| [PR_WORKFLOW.md](PR_WORKFLOW.md) | 集成 fork/分支拓扑、API 推送脚本、PR 审查合并流程 |
| [HANDOFF.md](HANDOFF.md) | 指向本索引的旧入口 |

## 当前正在跑什么

核对时间：2026-12-21 21:40。进程是 PID 25528，`--silent`。日常界面仍是原生 Win32。GPUI 还没接进这个进程。

- 进程：PID **25528**
- 命令行：`"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`
- 启动时间：2026-12-21 **20:22:46**
- 提升：日志写明 `elevated=true`
- `deploy_dist\Tools3000.exe` 时间戳 **2026-12-21 20:22:40**，大小 2928128
- `Tools3000Core.dll` 时间戳 **2026-12-21 20:21:53**，大小 4298752
- 当前进程已加载：`Tools3000Core.dll`、`Plugin_Capture.dll`、`Plugin_DialogEnhancer.dll`、`Plugin_Search.dll`。没有 WebView2 / msedge / EmbeddedBrowser。`deploy_dist\plugins` 已去掉 `Plugin_Gesture.dll`。
- 旧 WebView 搜索窗 / QuickLook / 托盘菜单实现已换成空壳。`ui/` 前端、`deploy_dist\ui`、`webview2_data`、WebView2 SDK 包已删。产品不再链接 WebView2Loader。
- GPUI 地基在 `src\ui_gpui\`，冒烟 exe 已编出并实际开窗验证（440×240、`Tools3000 GPUI`）。日常宿主尚未接入。详见 [13-gpui-migration.md](13-gpui-migration.md)、[19-gpui-build-result.md](19-gpui-build-result.md)。

除非要重新链接，**不要关掉这个 `--silent` 进程，也不要弹出设置**。

## 构建 / 部署 / 启动（最短路径）

先确认没有第二个编译在跑：

```powershell
Get-Process cmake,MSBuild,cl,link,cargo,rustc -ErrorAction SilentlyContinue
```

链接前先结束 `Tools3000.exe`，否则 LNK1104。链接命令必须带 `/p:TrackFileAccess=false`。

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

GPUI 草稿不要走上面的 cmake 路径。它在 `src\ui_gpui`，要用 `cargo +nightly`。见 [13-gpui-migration.md](13-gpui-migration.md)。

## 接手后第一件事

1. 看有没有还在跑的 `cmake --build` 或 `cargo`。有就等它结束，不要再开第二个。
2. 确认 `Tools3000.exe --silent` 是否还在。在跑且任务不是重新链接，就让它继续跑。
3. 读 [02-requirements.md](02-requirements.md)、[11-do-not.md](11-do-not.md)、[13-gpui-migration.md](13-gpui-migration.md)。
4. 不要为了“看看界面”去弹设置。用户要验证时再用托盘或热键。
5. 按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 走分支、提交、PR、审查、合并；用户已授权正常开发流程。
6. 用户最新要求是 Rust + GPUI，但当前日常入口仍是 Win32。宿主接入完成前，不要把热键改去调空的 GPUI C ABI。


