# 构建、部署、测试

下面这些命令在 2026-12-20 这台机器上核对过。路径按本机实际安装写。

## 环境

| 项 | 值 |
| --- | --- |
| 工程 | `D:\project\grok\tools3000` |
| 已配置的构建树 | `D:\project\grok\tools3000\build` |
| 生成器 | Visual Studio 17 2022 |
| 配置 | Release，x64 |
| MSVC | 14.44.35207，`link.exe` 在 VS 2022 Community |
| cmake | `C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe`（PATH 里也能找到） |
| pwsh | `C:\Program Files\PowerShell\7\pwsh.exe` 7.6.4 |
| 已安装依赖 | `D:\project\grok\tools3000\vcpkg_installed\x64-windows` |
| vcpkg 工具树 | `C:\Users\Admin\AppData\Local\Tools3000-BuildTools\vcpkg` **不完整**，只有 `.git`，没有 `scripts\buildsystems\vcpkg.cmake` |

增量编译现有 `build` 树不需要先修好 vcpkg 工具树。一旦 CMake 重新配置并发现工具树缺失，就可能失败。新增 `.cpp` 会触发重新配置。

## 编译前检查

```powershell
Get-Process cmake,MSBuild,cl,link,cargo,rustc -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name='Tools3000.exe'" | Select-Object ProcessId,CommandLine
```

- 已有编译在跑：等它结束。不要开第二个，两个会抢同一棵 `build`。
- 要链接：先停 `Tools3000.exe`，否则 LNK1104。
- 写本文时没有编译在跑；`--silent` 进程可以继续留着，直到你真的要链接。

## 推荐增量编译

只编主程序：

```powershell
cmake --build D:\project\grok\tools3000\build --config Release --target Tools3000 -- /m:2 /p:TrackFileAccess=false
```

`/p:TrackFileAccess=false` 必须带。否则 MSBuild 文件跟踪会报 TRK0002，把真正的编译错误藏掉。

若改了搜索插件或截图插件，还要编对应 target，或编默认目标让插件一起更新。插件输出在 `build\bin\plugins\Release\`。

编测试：

```powershell
cmake --build D:\project\grok\tools3000\build --config Release --target Tools3000Tests_Search -- /m:2 /p:TrackFileAccess=false
```

其它测试 target：`Tools3000Tests_Core`、`Tools3000Tests_Ui`、`Tools3000Tests_Capture`、`Tools3000Tests_Gesture`、`Tools3000Tests_Ocr`、`Tools3000Tests_Dialog`。

## 部署到 deploy_dist

主程序至少复制：

```powershell
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000.exe D:\project\grok\tools3000\deploy_dist\Tools3000.exe -Force
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000Core.dll D:\project\grok\tools3000\deploy_dist\Tools3000Core.dll -Force
Copy-Item D:\project\grok\tools3000\build\bin\Release\Tools3000_Service.exe D:\project\grok\tools3000\deploy_dist\Tools3000_Service.exe -Force
```

插件：

```powershell
Copy-Item D:\project\grok\tools3000\build\bin\plugins\Release\Plugin_*.dll D:\project\grok\tools3000\deploy_dist\plugins\ -Force
```

当前 `deploy_dist` 里插件 DLL 时间戳是 2026-12-21 20:12–20:22，和当晚那次构建一致。

`scripts\sign-artifacts.ps1` 若因编码解析失败，旧交接的做法是忽略签名错误，只要二进制已经复制。本机日常自用可以先保证 exe/dll 已覆盖。

## 静默启动

```powershell
Start-Process -FilePath D:\project\grok\tools3000\deploy_dist\Tools3000.exe -ArgumentList '--silent' -WorkingDirectory D:\project\grok\tools3000\deploy_dist
```

启动后确认：

```powershell
Get-CimInstance Win32_Process -Filter "Name='Tools3000.exe'" | Select-Object ProcessId,CommandLine
```

命令行必须带 `--silent`。不要用不带参数的启动来“看看好了没有”，那会弹设置。

## 不要当默认的脚本

**`scripts\quick_dev.ps1`**

- 会强制结束 Tools3000
- `cmake --build build --config Release --parallel 16`，没有 `--target Tools3000`，也没有 `TrackFileAccess=false`
- 默认启动 `deploy_dist\Tools3000.exe` 且**不带** `--silent`
- 若使用，至少加 `-NoRun`，然后自己按上面的方式 `--silent` 启动

**`deploy.ps1 -Quick`**

- 会找完整 vcpkg 工具树。当前 `Tools3000-BuildTools\vcpkg` 不完整，会在检测处失败
- `-Quick` 还会跑 `npm run logger-check`。新增 `LOG_*` 字符串必须登记到 `src\core\logger\I18nLogCatalog.cpp`。当前已登记：`全局鼠标钩子已安装 (THREAD_PRIORITY_ABOVE_NORMAL)`、`原生设置窗口已显示`

**`scripts\build.ps1` / `scripts\test.ps1`**

- 面向完整门禁，不是今晚这条日常增量路径
- `test.ps1` 默认 `-Mode smart`，会做 TIA 分析，比直接跑单个测试 exe 重

## 本机已跑通的测试命令

`Tools3000Tests_Search.exe` 依赖 `gtest.dll`。`gtest.dll` 在 `vcpkg_installed\x64-windows\bin`，不在 `build\bin\Release`。直接运行会得到 `0xC0000135`（STATUS_DLL_NOT_FOUND）。

2026-12-21 14:02 实测通过：

```powershell
$env:Path = 'D:\project\grok\tools3000\vcpkg_installed\x64-windows\bin;D:\project\grok\tools3000\build\bin\Release;' + $env:Path
Set-Location D:\project\grok\tools3000\build\bin\Release
.\Tools3000Tests_Search.exe --gtest_brief=1
```

结果：`123 tests from 67 test suites`，`PASSED 123 tests`，退出码 0。

跑测试不需要关掉正在运行的 `deploy_dist\Tools3000.exe`。测试加载的是 `build\bin\Release` 下的 DLL。

## 链接成功之后

1. 确认新 exe 时间戳已更新。
2. 复制到 `deploy_dist`。
3. `--silent` 启动。
4. 不要弹设置。
5. 需要功能核对时：Alt+Space 空框、应用名、`file:test`、Ctrl+Enter、Win+V。文件查询应打开 Everything。
6. 更新本交接文档里的 PID、时间戳、是否仍 `--silent`。

## GPUI 草稿怎么编

`src\ui_gpui` 不走上面的 cmake。默认 `rustc` 是 stable 1.96，编不过 `gpui 0.3.0` 的 `DropGuard`。要用已安装的 nightly：

```powershell
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --bin tools3000_gpui_smoke
```

写本文时这条还编不出 exe：`gpui_platform` 没 vendor 齐，冒烟源码也还没成功编过。细节见 [13-gpui-migration.md](13-gpui-migration.md)。不要为了编 GPUI 去停正在跑的 `--silent` 进程。

## GitHub / 依赖下载

禁止代理、VPN。  
`vcpkg_installed` 目前是齐的。若以后重新配置导致要重新拉包，把 tarball 放到项目内下载缓存，不要改系统代理。旧交接记录过：GitHub 直连可能 curl 56，当时用过 release-downloader 的线路把包预拉进下载目录。用户规则同时要求 GitHub 下载先看 `ghdl`。先读对应 skill，仍然禁止代理。
