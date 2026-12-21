# GPUI 日常窗替换验收矩阵与当前基线

写于 2026-12-21 22:31（UTC+8）。适用范围：本仓库自己的 Rust + GPUI 启动器、剪贴板、设置窗，以及它们与现有 C++ 宿主、托盘、计划任务、Everything、Rust 剪贴板内核的集成。

本文只定义验收与基线，不代表 GPUI 已接入。本次只做只读核对并新增本文；没有改源码、配置、`deploy_dist`，没有启动第二个 Tools3000，没有弹设置，没有停止 PID 25528，没有运行构建/UI 测试，也没有提交 Git。

依据：[INDEX.md](INDEX.md)、[01-current-state.md](01-current-state.md)、[02-requirements.md](02-requirements.md)、[04-ui.md](04-ui.md)、[05-search-everything.md](05-search-everything.md)、[06-build-deploy-test.md](06-build-deploy-test.md)、[09-settings-tray-quit.md](09-settings-tray-quit.md)、[10-config.md](10-config.md)、[11-do-not.md](11-do-not.md)、[13-gpui-migration.md](13-gpui-migration.md)、[14-gpui-scope.md](14-gpui-scope.md)。

## 1. 判定口径

### 1.1 阶段标记

| 标记 | 含义 | 本次是否执行 |
| --- | --- | --- |
| `R` | 当前可做的只读基线核对 | 已执行；结果见第 2 节 |
| `W` | 当前 Win32 版本可在明确授权的交互验收窗口内测试 | 未执行；不能为了本文弹设置或干扰 PID 25528 |
| `G` | 必须等 GPUI 冒烟程序编出并能开窗后测试 | 未执行 |
| `H` | 必须等 GPUI 接入 C++ 宿主并部署后测试 | 未执行 |
| `X` | 切换前的回退演练，只在批准的重链接/部署窗口执行 | 未执行 |

`W→H` 表示同一行为先在 Win32 基线核对，再在 GPUI 宿主复测；GPUI 通过不能反推 Win32 已通过。`R/H` 表示现在可查静态/部署基线，接入后还必须复测运行时状态。

### 1.2 结果状态

- **PASS**：操作、期望、证据、通过标准全部满足。
- **FAIL**：已执行且与期望不符。
- **BLOCKED**：前置条件不存在，例如冒烟 exe 未编出、宿主尚未切换。
- **NOT RUN**：可测但本次未执行。
- **GAP**：现有实现/证据链存在明确缺口，不能算通过。
- **N/A**：经范围文件确认不适用；不得用 N/A 掩盖保留功能未测。

### 1.3 证据规则

1. 每条保留证据：命令与退出码、UTC+8 时间、被测 exe/DLL 的 SHA-256、PID/命令行、相关窗口类名与几何、截图或短录屏、日志片段。
2. 后续验收材料建议放 `handoff/evidence/17-gpui-acceptance/<run-id>/`；本次没有创建该目录。配置证据只保存键路径、值类别和哈希，不输出 `pipeToken` 等秘密。
3. 行为类检查不能只凭源码或单元测试判定通过；至少有一条真实宿主操作证据。几何类检查必须记录 DPI，并按 `物理像素 = dip × DPI / 96` 换算。
4. 所有会改配置、剪贴板、托盘或进程的测试，先在隔离数据根/测试实例执行。生产配置的验收只做只读核对，除非用户另行批准可逆修改。
5. 不得用 `Stop-Process -Name Tools3000` 做健康检查。当前 PID 25528 的核对方式见 3.1。

## 2. 当前基线（2026-12-21 22:31 只读快照）

### 2.1 进程、文件与部署

| 项目 | 当前观测 | 证据/结论 |
| --- | --- | --- |
| 日常进程 | PID **25528**；`"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`；启动于 20:22:46 | `R`，与交接一致；本次未干预 |
| 主 exe | 2,928,128 字节；20:22:40；SHA-256 `1F9AEF1DBE9208D1220A887DD580D6E4AB3A2100EC8F3DC82AA252654E82FE10` | 与 01-current-state 基线一致 |
| Core DLL | 4,298,752 字节；20:21:53；SHA-256 `DDE1FABEB3B2BE2DF570A252A714F178D21522AD30BBFAEF8AEC5E47AF6B5C14` | 与交接一致 |
| 已加载产品模块 | `Tools3000.exe`、`Tools3000Core.dll`、`Plugin_Capture.dll`、`Plugin_DialogEnhancer.dll`、`Plugin_Search.dll` | 共 168 个模块；未发现 WebView2/msedge/EmbeddedBrowser |
| 闲置内存 | 工作集 26,353,664 字节（约 25.1 MiB）；私有字节 145,055,744（约 138.3 MiB） | 仅快照，不是性能门禁；交接中的 16/104 MiB 是另一时点且工作集会被修剪 |
| exe 直接依赖 | `Tools3000Core.dll`、`d2d1.dll`、`DWrite.dll` 及系统 DLL | `dumpbin /DEPENDENTS` 未见 WebView2Loader/msedge/EmbeddedBrowser |
| 部署插件 | Capture、DialogEnhancer、Keycast、Search；**没有** `Plugin_Gesture.dll` | Keycast 文件存在但当前进程未加载 |
| WebView 部署残留 | `deploy_dist\ui`、`deploy_dist\webview2_data` 不存在；按文件名扫描未见 WebView2/msedge/EmbeddedBrowser 文件 | 当前部署目录 PASS |
| GPUI 冒烟 | `src\ui_gpui\target\release\tools3000_gpui_smoke.exe` 不存在 | `G/H` 全部 BLOCKED |
| GPUI C ABI | `t3k_gpui_start()` 只置原子标记；toggle/show 仍是空函数 | 不能接入日常入口 |
| GPUI 构建配置 | `.cargo\config.toml` 仍指向 rsproxy sparse，未切 vendored-sources | 当前不能声称离线可复现构建通过 |
| 搜索单测 | 交接记录 2026-12-21 14:02：123/123 通过 | 历史证据；本次未复跑，不写成当前 PASS |

插件哈希（回退对照）：

| 文件 | SHA-256 |
| --- | --- |
| `Plugin_Capture.dll` | `4961853F16B07C45EFEF7B7858391FB6DE8E0388AB5754E703897AFE7427FD37` |
| `Plugin_DialogEnhancer.dll` | `5BA313C62A4BED8F87868BAFD7CF1DD5EFFB1D88D0D59C29718E2FE7A78C5680` |
| `Plugin_Search.dll` | `56D31FE9C267996E0614D94D8494A2DF04C5D0B5122228938D24F2EB5AE10705` |
| `Plugin_Keycast.dll` | `70A9DC00EA6F7C87BA10B368B95BFD855F1485F2F77ACDDA6D2070D9A2AC98B4` |

### 2.2 配置、Everything、计划任务与托盘

| 项目 | 当前观测 | 结论 |
| --- | --- | --- |
| 配置文件 | `C:\Users\Admin\AppData\Local\Tools3000\config\config.json`；11,478 字节；最后写入 22:11:35 | 比 21:40 交接更新；无前置快照，不能推断具体改了什么 |
| 搜索配置 | `defaultCategory=app`、`hideOnBlur=true`；未写 `pinyinEnabled`，按默认 true | 与交接语义一致 |
| 剪贴板配置 | `enabled=true`、`singleClickPaste=true`；未写宽高，按默认 440×560 | 与交接一致 |
| 舍去模块 | gesture=false、quicklook=false；plugins 中 file_locksmith、gesture、keyboard_remapper、keycast、picasa_viewer、quick_look、remote、remote_boost、text_expander、window_manager 均 false | 当前配置保持关闭 |
| 更新通道 | 未写 `/update/channel`，代码默认 `local` | 默认本地通道 |
| Everything | `C:\Program Files (x86)\Everything\Everything.exe` 存在；PID 3120（`-svc`）、11248 | 与交接一致；验收不得结束这两个 PID |
| 计划任务 | `\Tools3000\Autorun for Admin`，Ready；目标为 deploy_dist exe；参数 `--silent`；工作目录 deploy_dist | PASS |
| 注册表 Run | HKCU/HKLM 的 Run 均无 Tools3000 | PASS |
| 通知区 | `ExecutablePath=D:\project\grok\tools3000\deploy_dist\Tools3000.exe` 的项 `IsPromoted=0` | PASS；build 目录对应项也为 0 |

### 2.3 当前明确缺口

1. **超过 8 条滚动**：`NativeCommandWindow.cpp` 的 `kMaxVisibleRows = 8`，当前只绘制前 8 条。Win32 基线不满足该新增要求，必须由 GPUI 补齐。
2. **GPUI 冒烟与宿主接入**：冒烟 exe 不存在，CMake 尚无 `ui_gpui` target，C ABI 为空壳。
3. **配置“物理上不整份重写”**：`ConfigManager::setJsonValue/mergePatch` 是内存补丁，但 `writeSnapshotLocked` 仍执行 `snapshot.dump(2)` 后原子覆盖主文件和备份（`src/core/config/ConfigManager.cpp:306-335`）。因此：
   - 若要求是“设置页不得绕过 ConfigManager 用 PowerShell/前端序列化整份配置”，现有设计方向正确；
   - 若要求是“连 ConfigManager 也不得整份序列化覆盖”，当前实现 **GAP**，GPUI 接入前必须明确并处理，不能判 PASS。
4. **Everything 找不到时的真实故障注入**：交接只有代码分支，没有隔离环境下的失败注入证据。
5. **UNC 与全角路径前缀**：源码有分支，但交接明确 UNC 尚未专门实测；GPUI 必须补证据。

## 3. 安全核对与通用命令

以下命令是验收操作定义，除第 2 节已跑的只读命令外，本次没有执行会写文件、启动 GUI 或改配置的命令。

### 3.1 PID 25528 只读核对（现在可用）

```powershell
$expectedExe = 'D:\project\grok\tools3000\deploy_dist\Tools3000.exe'
$p = Get-CimInstance Win32_Process -Filter 'ProcessId=25528'
$p | Select-Object ProcessId,Name,CommandLine,CreationDate,ExecutablePath

if (-not $p -or $p.ExecutablePath -ine $expectedExe -or $p.CommandLine -notmatch '--silent') {
    throw 'PID 25528 已不是预期的 deploy_dist --silent 实例；停止后续核对。'
}

$mods = @((Get-Process -Id 25528).Modules | ForEach-Object ModuleName)
$bad = @($mods | Where-Object { $_ -match '(?i)webview|msedge|embeddedbrowser' })
"module_count=$($mods.Count)"
"forbidden_modules=$($bad -join ',')"
```

通过标准：PID、路径、`--silent`、启动时间与记录一致；`forbidden_modules` 为空。禁止在此命令后追加 `Stop-Process`、`Start-Process`、打开设置或运行会按名称结束进程的脚本。

### 3.2 部署与依赖守卫

```powershell
$dumpbin = Get-ChildItem 'C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC' -Directory |
    Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'bin\Hostx64\x64\dumpbin.exe' } |
    Where-Object { Test-Path -LiteralPath $_ } |
    Select-Object -First 1

& $dumpbin /DEPENDENTS .\deploy_dist\Tools3000.exe

Get-ChildItem .\deploy_dist -Recurse -File |
    Where-Object { $_.Name -match '(?i)webview|msedge|embeddedbrowser|Plugin_Gesture\.dll$' }

Test-Path .\deploy_dist\plugins\Plugin_Gesture.dll
Test-Path .\deploy_dist\ui
Test-Path .\deploy_dist\webview2_data
```

通过标准：依赖中无 WebView2Loader/msedge/EmbeddedBrowser；三个 `Test-Path` 均为 False；扫描无输出。源文件/测试名里出现 WebView 不等于产品加载 WebView，运行时模块检查必须另外通过。

### 3.3 现有单测（只在授权的构建窗口运行）

```powershell
cmake --build D:\project\grok\tools3000\build --config Release --target Tools3000Tests_Search -- /m:2 /p:TrackFileAccess=false

$env:Path = 'D:\project\grok\tools3000\vcpkg_installed\x64-windows\bin;D:\project\grok\tools3000\build\bin\Release;' + $env:Path
Set-Location D:\project\grok\tools3000\build\bin\Release
.\Tools3000Tests_Search.exe --gtest_brief=1
```

配置/剪贴板相关还需要构建并运行 `Tools3000Tests_Core`、`Tools3000Tests_Ui`，至少覆盖：

```text
InstalledAppIndexTest.*
BrowserBookmarkIndexTest.*
PinyinEngineTest.*
RunHistoryTest.*
ClipboardWindowAutoHideContractTest.*
ClipboardWindowPlacementTest.*
ClipboardManagerTest.*
ConfigManagerTest.*
ConfigManagerBatch2RegressionTest.*
AutoStartPolicyTest.*
TrayLifecycleRegressionTest.*
```

通过标准：目标测试全部通过且退出码为 0。历史 123/123 只能作为 Win32 基线证据，不能替代 GPUI 接入后的运行验收。

### 3.4 GPUI 冒烟（G 阶段）

vendor 未齐时先按项目内 rsproxy 配置补齐依赖，禁止代理/VPN，不改机器默认 stable 工具链。vendor 齐备后验证离线复现：

```powershell
Set-Location D:\project\grok\tools3000\src\ui_gpui
cargo +nightly build --release --bin tools3000_gpui_smoke --locked --offline
if (-not (Test-Path .\target\release\tools3000_gpui_smoke.exe)) { throw '冒烟 exe 未产出' }
Get-FileHash .\target\release\tools3000_gpui_smoke.exe -Algorithm SHA256
```

经用户允许显示 GUI 后，单独运行冒烟 exe，不经过 Tools3000 宿主：

```powershell
$p = Start-Process .\target\release\tools3000_gpui_smoke.exe -PassThru -WindowStyle Normal
$p | Select-Object Id,ProcessName,StartTime
# 人工确认窗口后正常关闭；记录 $p.HasExited 与退出码。
```

通过标准：nightly 构建退出码 0；产出 exe；窗口为约 440×240、深灰底、标题/文字 `Tools3000 GPUI`；无闪退、白屏、黑屏、字体叠印；正常关闭后进程退出。只有构建成功不算通过。

### 3.5 窗口几何与前台状态探针（只读）

```powershell
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class T3kWindowProbe {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    public static string Dump(uint wantedPid, string wantedClass) {
        var sb = new StringBuilder();
        EnumWindows((h,l) => {
            uint pid; GetWindowThreadProcessId(h, out pid);
            if (pid != wantedPid) return true;
            var cls = new StringBuilder(256); GetClassNameW(h, cls, 256);
            if (wantedClass.Length != 0 && !string.Equals(cls.ToString(), wantedClass, StringComparison.OrdinalIgnoreCase)) return true;
            if (!IsWindowVisible(h)) return true;
            var title = new StringBuilder(512); GetWindowTextW(h, title, 512);
            RECT r; GetWindowRect(h, out r); uint dpi = GetDpiForWindow(h); if (dpi == 0) dpi = 96;
            sb.AppendLine($"hwnd=0x{h:X} pid={pid} class={cls} title={title} dpi={dpi} px=({r.Left},{r.Top},{r.Right-r.Left},{r.Bottom-r.Top}) dip=({(r.Left*96.0/dpi):0.##},{(r.Top*96.0/dpi):0.##},{((r.Right-r.Left)*96.0/dpi):0.##},{((r.Bottom-r.Top)*96.0/dpi):0.##})");
            return true;
        }, IntPtr.Zero);
        return sb.ToString();
    }
}
'@

[T3kWindowProbe]::Dump(25528, '')  # 只读；class 传空枚举该 PID 可见顶层窗
```

Win32 基线类名：启动器 `Tools3000_NativeCommand`、剪贴板 `Tools3000_ClipboardWindow`、预览 `Tools3000_ClipboardPreview`、设置 `Tools3000_SettingsWindow`。GPUI 类名尚未定义；H 阶段必须先记录实际类名/测试标记，不能假定与 Win32 相同。

### 3.6 配置补丁保留检查（隔离配置根）

在隔离测试配置中预先放入未知顶层键 `acceptanceSentinel` 和未知嵌套键 `search/acceptanceNestedSentinel`。通过 GPUI 设置页修改一个允许修改的键，再正常关闭/退出使配置 flush。只比较键路径，不输出秘密值：

```powershell
function Get-FlatJson($o, [string]$path = '') {
    $result = @{}
    if ($null -eq $o) { return $result }
    if ($o -is [System.Collections.IEnumerable] -and $o -isnot [string] -and $o -isnot [pscustomobject]) {
        $a = @($o)
        for ($i=0; $i -lt $a.Count; $i++) {
            $child = Get-FlatJson $a[$i] "$path/$i"
            foreach ($k in $child.Keys) { $result[$k] = $child[$k] }
        }
        return $result
    }
    if ($o -is [pscustomobject]) {
        foreach ($p in $o.PSObject.Properties) {
            $k = if ($path) { "$path/$($p.Name)" } else { "/$($p.Name)" }
            if ($p.Value -is [pscustomobject] -or ($p.Value -is [System.Collections.IEnumerable] -and $p.Value -isnot [string])) {
                Get-FlatJson $p.Value $k
            } else { $result[$k] = $p.Value }
        }
    }
    return $result
}

$before = Get-FlatJson (Get-Content .\config.json -Raw | ConvertFrom-Json)
# 此处执行一次设置页操作，等待落盘后：
$after = Get-FlatJson (Get-Content .\config.json -Raw | ConvertFrom-Json)
$keys = @($before.Keys)
$keys += @($after.Keys)
$keys = @($keys | Sort-Object -Unique)
$changed = @($keys | Where-Object {
    (-not $before.ContainsKey($_)) -or (-not $after.ContainsKey($_)) -or
    (-not [string]::Equals([string]$before[$_], [string]$after[$_]))
})
$changed  # 只输出键路径
Get-FileHash .\config.json -Algorithm SHA256
```

语义通过标准：差异只包含被验收的目标键，以及设置窗几何等明确允许变化的键；两个 sentinel、`/search/pipeToken` 及其它未知键均存在且值未变；JSON 可解析；无 0 字节中间态；备份可解析。

源码审计：

```powershell
rg -n "ConvertTo-Json|ofstream|writeSnapshotLocked|atomicWriteFileWithFlush|config\\.json" src/ui_gpui src/ui/SettingsWindow.cpp src/core/ipc/MessageBridge.cpp src/core/config/ConfigManager.cpp
```

通过标准：GPUI 设置页不得直接写 `config.json`，不得调用 PowerShell/整份序列化器；只能走 ConfigManager/MessageBridge。若按字面要求 ConfigManager 也不得整份快照覆盖，当前实现为 GAP，见 SET-06。

### 3.7 计划任务、Run 与托盘（只读）

```powershell
$exe = (Resolve-Path .\deploy_dist\Tools3000.exe).Path
Get-ScheduledTask -TaskPath '\Tools3000\' -TaskName 'Autorun for Admin' |
    Select-Object TaskPath,TaskName,State
Get-ScheduledTask -TaskPath '\Tools3000\' -TaskName 'Autorun for Admin' |
    ForEach-Object Actions | Select-Object Execute,Arguments,WorkingDirectory

Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' |
    Get-Member -MemberType NoteProperty | Where-Object Name -match '(?i)Tools3000'
Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' |
    Get-Member -MemberType NoteProperty | Where-Object Name -match '(?i)Tools3000'

Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' | ForEach-Object {
    $v = Get-ItemProperty -LiteralPath $_.PSPath
    if ($v.ExecutablePath -ieq $exe) {
        [pscustomobject]@{ Key=$_.PSChildName; ExecutablePath=$v.ExecutablePath; IsPromoted=$v.IsPromoted }
    }
}
```

通过标准：任务 Ready、Execute 为 deploy_dist exe、Arguments 为 `--silent`；两个 Run 查询无输出；匹配 deploy_dist 路径的项存在且 `IsPromoted=0`。启动后第 1、5、10 秒各查一次，防止资源管理器短暂写成 1。

## 4. 启动器验收矩阵

统一前置：使用已批准的测试实例；Everything 使用 `C:\Program Files (x86)\Everything\Everything.exe`；不要结束用户已有的 Everything PID 3120/11248。每条 GPUI 结果都要记录实际窗口类名，证明热键进入 GPUI，而不是仍打开 Win32 类。

| ID | 阶段/当前基线 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| L-01 | `W→H`；Win32 类已知，GPUI BLOCKED | 在测试实例按 `Alt+Space`；再次按关闭；用 3.5 枚举窗口 | 启动器切换显示/隐藏；宽约 640 dip；输入框获焦；不创建设置窗；热键重复不产生第二个实例 | 窗口探针、前后台截图、PID 列表、GPUI surface 标记/类名 | 每次仅一个启动器 surface；焦点正确；GPUI 阶段不得仍为 `Tools3000_NativeCommand` |
| L-02 | `W→H` | 清空输入；默认分类 app；分别输入 `pwsh`、`微信`；打开一个应用后重开看最近项 | 应用可搜索；空查询显示 frecency 最近打开及“最近打开”；名称完全匹配不被单纯高频项挤到后面 | 三次结果截图、`launcher_frecency.json` 的键级前后对比、激活日志 | 真正常用应用出现；frecency 更新；排序确定且无重复 |
| L-03 | `W→H` | 输入 `bm:知乎`、`b:哔哩哔哩`、`b:\foo`；使用已有浏览器书签 | `bm:`/`b:` 搜书签；`b:\` 不当书签前缀；无 `.url` 网页文档噪音 | 输入/结果截图、书签来源日志 | 命中正确书签；路径输入不误入书签；Enter 打开正确 URL |
| L-04 | `W→H` | 输入 `cmd:env`、`cmd：环境变量` 等系统命令 | 显示系统命令而非应用/Everything；Enter 执行正确命令 | 结果截图、命令日志；危险命令只验证显示不执行 | 分类正确；全角冒号兼容；无误执行 |
| L-05 | `W→H` | 输入 `wx`、`weixin`、`nihaoshijie` 等；再关闭拼音后复测 | 拼音开启时中文应用可按全拼/首字母命中；关闭后不靠拼音误命中 | 设置值、结果截图、单测输出 | 与 `/search/pinyinEnabled` 和语言默认一致；无跨语言串扰 |
| L-06 | `W→H` | 输入 `file:readme`、`文件:readme`，各按 Enter | 显示“在 Everything 中搜索 …”；交给 Everything 的文本为 `file:readme` / `文件:readme` | Everything 查询栏截图或进程跟踪、启动器提示截图 | 不调用 `Tools3000_Service`；Everything 查询文本正确；成功后才隐藏启动器 |
| L-07 | `W→H` | 输入 `f:readme` | 转为 `readme`，文件与文件夹一起搜 | Everything 查询栏/跟踪证据 | 不残留 `f:`；不启动旧索引服务 |
| L-08 | `W→H` | 输入 `folder:Tools3000`、`文件夹:Tools3000`、`dir:Tools3000` | 规范为 `folder:...` | Everything 查询证据 | 三种别名均只做文件夹搜索 |
| L-09 | `W→H` | 输入 `content:acceptance-token`、`内容:acceptance-token`、`文档内容:acceptance-token` | 规范为 `content:...`；使用预先准备的含 token 文本文件验证内容命中 | 测试文件哈希、Everything 查询与命中截图 | 前缀正确；Everything 内容搜索命中测试文件 |
| L-10 | `W→H` | 输入 `c:acceptance-token`，再输入 `c:\Windows`、`c：\Windows` | 前者转 `content:acceptance-token`；后两者是盘符路径，不得变成内容前缀 | 两条查询的 Everything 文本证据 | 盘符路径优先级高于短前缀 `c:` |
| L-11 | `W→H` | 输入 `D:\project\grok\tools3000`、`D：\project\grok\tools3000`，各按 Enter | 原路径交给 Everything；不搜应用 | Everything 查询证据、启动器提示 | ASCII/全角盘符均识别为路径；不误触发内容搜索 |
| L-12 | `W→H`；UNC 历史未测 | 输入 `\\server\share\acceptance`（测试环境可达时） | 原 UNC 路径交给 Everything；不可达时仍应显示 Everything 提示而非应用结果 | 查询文本、提示截图 | 不错误降级为应用搜索；若环境不可测，标 BLOCKED 而非 PASS |
| L-13 | `W→H` | 输入任意文本后按 `Ctrl+Enter`；再测一次 Everything 解析失败 | 成功时用输入原文打开 Everything 后隐藏；失败时显示“未找到 Everything”，动作 `noop`，窗口保持打开 | 成功查询证据；隔离故障注入截图、PID 存活证据 | 两条分支都不得启动 `Tools3000_Service`；失败不隐藏、不崩溃 |
| L-14 | `W→H` | 输入不可能命中的唯一字符串，如 `zzzz-no-such-app-9f31` | 显示“没有匹配的结果”；无空白异常、无旧结果残留 | 截图、结果条数日志 | 空态正确；Enter 不执行陈旧选中项 |
| L-15 | `H`；Win32 当前 GAP | 用 `a` 等前缀得到超过 8 条结果；滚轮、PageDown、End、上下键；滚动后 Enter | 列表可滚动看到第 9 条及以后；选中项随键盘移动；滚动后当前项正确激活；无重复/漏项；窗口仍最多显示 8 行 | 12 条以上结果的长录屏、选中项日志、激活结果 | 能到达末项；滚动与选择同步；不是仅把 8 条截断 |
| L-16 | `W→H` | 键盘选第 3 条，保持鼠标不动 2 秒；读取 `SystemInformation.DragSize`；移动小于 `max(4, SM_CXDRAG/SM_CYDRAG)`；再超过阈值移到另一行 | 未过门控时悬停不抢选；过门控后悬停才改选；查询刷新/再次呼出重置为第一项并重新布防 | 光标坐标、门限值、三帧截图或录屏、选中索引 | 三个时间点均符合门控；无鼠标跳动导致误选 |
| L-17 | `W→H` | 切微软拼音，输入 `pinyin`，查看候选窗，选择“拼音”；重复 20 次呼出/关闭 | 组合串画在搜索框；候选窗跟输入框；提交只插入一次；无递归、栈溢出、闪退 | 候选窗截图、20 次操作记录、PID 启动时间不变 | 20/20 正常；PID 不变；组合串/结果无重复字符 |
| L-18 | `W→H` | 搜索 `微信`、`微信输入法`、`Cursor`、`Grok Build`、`LibreOffice`、`Everything`、`Notepad--`、`pwsh` | 真正常用应用保留；同 exe 不同显示名不误合并 | 每组结果截图、搜索单测 | 常用应用无缺失；微信输入法不被“AI 录音笔”吞并 |
| L-19 | `W→H` | 搜 `LibreOffice`、`python`、`node`、`微信`；再搜 `卸载微信`、`uninstall node`、`故障排查`、`help` | 默认隐藏卸载、帮助、手册、文档、网站、发行说明、故障排查噪音；查询点名后才露出；卸载行只在 `卸载`/`uninstall` 等前缀且唯一匹配时出现 | 两组截图、注册表匹配日志、`InstalledAppIndexTest.HidesLauncherJunkUnlessQueryAsks` 输出 | 噪音默认不出现；真应用不被误伤；不产生歧义卸载命令 |
| L-20 | `W→H` | 分别搜索 `notepad--`、`notepad++`、`notepad` | 第一条分别为 Notepad--、Notepad++、Notepad；标点签名不同的条目不能冒充精确命中 | 三组截图、单测 `InstalledAppIndexTest.MatchesWordBoundaryShortcutsTargetDirsAndCuratedAliasesLikeWindowsSearch` | 精确项居首；别名 `7zip`、`npp` 仍有效 |
| L-21 | `W→H` | 按 Esc；点击外部；将 `/search/hideOnBlur` 分别设 true/false 后复测 | Esc 总是关闭；true 时失焦关闭，false 时保持；抢不到前台时不得短时间后误判为外部点击 | 设置值、录屏、窗口可见状态 | 四种组合均符合配置；无“闪现即关闭” |

## 5. 剪贴板验收矩阵

测试数据使用唯一 token，例如 `T3K-GPUI-ACCEPT-<时间戳>`；粘贴目标使用隔离记事本/富文本编辑器，不写用户文档。每条 GPUI 结果同样要证明是 GPUI surface。

| ID | 阶段/当前基线 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| C-01 | `W→H`；Win32 实测历史 440×560 | 按 `Win+V`；用 3.5 量窗口；在 96 与 150% DPI 各测一次 | 默认 440×560 dip，窄单列；逻辑尺寸不随 DPI 变成物理像素；跟随鼠标且在工作区内 | 两种 DPI 的探针输出、标尺截图 | dip 尺寸误差不超过 1；不出现旧宽双栏 |
| C-02 | `W→H` | 准备文本、图片、文件各一条；分别悬停/选中 | 预览优先跟悬停，否则跟选中；列表保持可见 | 三类预览截图、目标行/预览内容对照 | 预览内容与目标行一致；不盖列表 |
| C-03 | `W→H` | 量图片预览和其它类型预览 | 宽 292 dip；图片高 328 dip；其它高 180 dip | 3.5 输出、标尺截图 | DPI 换算后尺寸符合 ±1 dip |
| C-04 | `W→H` | 将剪贴板放在工作区右侧；再移到左侧 | 默认右缘 +8 dip；右侧放不下翻到左缘外侧 -8 dip；边界留 4 dip；不抢焦点 | 左右两组几何、前台窗口记录 | 预览与列表矩形不相交；间距正确；焦点不被预览夺走 |
| C-05 | `W→H`；当前 `singleClickPaste=true` | 复制 token；打开隔离记事本；`Win+V` 后单击该条 | 恰好粘贴一次；按配置粘贴后关闭；双击也粘贴 | 记事本内容截图/文本哈希、录屏 | token 出现一次；无重复粘贴；关闭行为符合设置 |
| C-06 | `W→H` | 在剪贴板搜索 token；再搜不存在的词；清空搜索 | 只显示匹配项；无结果空态明确；清空恢复列表 | 三帧截图、结果条数 | 筛选无残留；搜索不清空历史 |
| C-07 | `W→H` | 对测试条按 `Ctrl+P` 或右键“钉住”；关闭重开；必要时重启测试实例 | 钉住状态持久化；钉住项按现有分组展示；取消钉住生效 | 前后列表截图、隔离历史库键级查询 | 重开/重启后仍钉住；取消后不再钉住 |
| C-08 | `W→H` | 右键测试条，检查菜单；分别执行复制、打开所在位置、删除；搜索为空时按 Delete | 菜单含粘贴、纯文本粘贴、复制、钉住/取消、打开所在位置、删除；Delete 删当前项 | 菜单截图、文件管理器路径、删除后历史查询 | 六类动作可达；删除目标正确；无残留行 |
| C-09 | `W→H` | 从网页/Word 复制带格式文本；右键“粘贴为纯文本”或 `Shift+Enter` 到富文本编辑器 | 只粘贴文本，不继承源格式；目标原有格式不被改变 | 源格式与目标格式前后截图、粘贴文本 | 文本完整；字体/颜色/段落格式未被源内容覆盖 |
| C-10 | `W→H` | Enter 粘贴、Esc 关闭、上下键移动、滚轮滚动；测试失焦关闭设置 | 键盘路径与菜单一致；列表可滚动；设置控制生效 | 操作录屏、配置值、窗口可见状态 | 无焦点卡死；滚动后选中/粘贴目标正确 |
| C-11 | `R→H` | 检查 `src/clipboard`、Rust FFI、历史库接口是否被 GPUI 复用；运行 ClipboardManager 单测 | GPUI 只做展示/交互，不另写一套历史存储；原有 Rust 持久化、pin、隐私过滤不回归 | 接口调用图/日志、单测输出、历史库哈希对比 | 无重复存储实现；单测通过；重启后数据一致 |

## 6. 设置验收矩阵

设置页测试在隔离数据根执行。生产 PID 25528 当前不得打开设置。关闭/退出测试必须使用批准的测试实例，不能结束 PID 25528。

| ID | 阶段/当前基线 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| S-01 | `W→H` | 从托盘打开设置，逐页点击常规/剪贴板/搜索/截图 | 四页均存在且标题/内容正确；GPUI 无第五个舍去模块页面 | 四页截图、导航日志 | 四页全部可达；无手势、Keycast、QuickLook、Window Manager 等入口 |
| S-02 | `W→H` | 常规页检查语言、开机自动启动、隐藏托盘、托盘左键、日志级别、退出；剪贴板页检查历史/图片/文件/粘贴/关闭/数量/天数/热键；搜索页检查分类/热键/拼音/失焦；截图页检查热键/复制/保存/鼠标/识别窗口 | 交接规定的控件完整、可编辑、值与 ConfigManager 一致 | 每页控件清单截图、`settings.get` 返回值（遮蔽秘密） | 无缺项/错键；改值后重新打开仍保留 |
| S-03 | `W→H` | 记录测试实例 PID；打开设置后点窗口关闭 | 只隐藏设置；PID、启动时间、托盘、热键不变；提示“已收到系统托盘” | PID 前后对比、托盘截图、窗口枚举 | 进程仍存活；Alt+Space/Win+V 仍可用 |
| S-04 | `W→H` | 通过托盘“退出 Tools3000”正常退出测试实例 | 主进程与 GPUI surface 退出；剪贴板 Rust 存储最后落盘；功能计数刷新 | 退出前后 PID、日志、历史库可解析性 | 无残留主进程；无 0 字节/损坏历史；正常退出码 |
| S-05 | `W→H` | 另起测试实例，从设置→常规→“退出 Tools3000”退出 | 设置发出正常退出请求；宿主清理同 S-04 | PID/日志/存储证据 | 与托盘退出结果等价；不是只关设置 |
| S-06 | `W→H` | 在隔离配置执行 3.6；GPUI 设置页改一个键；等待 flush；正常退出 | 只改变目标语义键；未知键、嵌套 sentinel、`pipeToken` 保留；主配置和备份可解析；无直接整份序列化 | 差异键路径、SHA-256、源码审计、备份解析结果 | 差异仅在允许集合；无秘密输出；GPUI 无直接文件写入口 |
| S-07 | `H`；当前 GAP | 审计 GPUI 设置写入调用链，并核对 ConfigManager 落盘实现 | 若按字面“不整份重写 config.json”，不得由设置路径序列化整个快照覆盖文件 | 调用链、`ConfigManager.cpp` 证据、文件写入跟踪 | **当前不能 PASS**：ConfigManager 仍 `snapshot.dump(2)` 整份原子覆盖。接入前需明确采用真正的补丁写，或由用户确认该要求仅指“不得绕过 ConfigManager 整份覆盖” |
| S-08 | `W→H` | 隐藏托盘后验证热键；用不带 `--silent` 的第二次启动叫出设置；重新显示托盘 | 隐藏托盘不退出；Alt+Space/Win+V 可用；第二次非静默实例通知已有实例后退出；恢复托盘后仍进溢出区 | 配置、PID 列表、窗口/托盘截图 | 不产生第二个主实例；恢复后 `IsPromoted=0` |

## 7. 托盘、启动与退出验收矩阵

| ID | 阶段/当前基线 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| T-01 | `R/H`；当前任务 PASS | 执行 3.7 | 计划任务 Ready，deploy_dist exe + `--silent`；Run 无项 | 命令输出 | 路径、参数、工作目录完全一致 |
| T-02 | `W→H` | 在批准窗口正常退出测试实例后，用 `--silent` 启动；等 10 秒，仅用 3.5/3.1 观察 | 不弹设置、不弹启动器/剪贴板；托盘出现；主进程唯一 | 启动参数、PID、可见窗口列表、托盘截图 | 无设置窗；只有一个主实例；无闪退 |
| T-03 | `W→H` | 已有实例运行时，在隔离/批准环境再执行一次 `--silent` | 第二个实例直接退出，不广播叫设置 | 两个 PID 的短生命周期记录、窗口列表 | 原 PID 不变；无设置窗；无第二主实例 |
| T-04 | `R→H`；当前 deploy_dist 项为 0 | 启动后第 1/5/10 秒执行 3.7；必要时在测试机重启资源管理器后复测 | 匹配 deploy_dist 路径的项 `IsPromoted=0`，图标留在 `^` 溢出 | 三次注册表输出、溢出区截图 | 三次均为 0；不被提升到任务栏外 |
| T-05 | `W→H` | 托盘右键；再按住 Shift 右键 | 都走原生菜单；含设置、截图、录屏、贴图分组、搜索、历史剪贴板、退出；提升实例不显示“以管理员身份重启” | 两次菜单截图、菜单日志 | 两次菜单一致；无“暂停手势”及舍去功能入口 |
| T-06 | `W→H` | 托盘左键按当前默认单击；再在隔离配置改 `open_settings`、`double_click`、`open_menu` | 默认走截图；其它值与动作一致；不误退出 | 配置、目标窗口/菜单截图 | 四种动作可区分；截图测试使用隔离图像，不碰用户文件 |
| T-07 | `W→H` | 从托盘退出后，用计划任务动作再次 `--silent` 启动 | 启动路径与手动一致；无设置；GPUI 初始化失败时有明确日志且不静默假装成功 | 任务执行日志、启动日志、PID/窗口 | 正常拉起；失败退出码非 0 或日志明确，不出现空 GPUI 壳 |

## 8. 进程、构建、宿主切换与回退

### 8.1 验收矩阵

| ID | 阶段/当前基线 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| B-01 | `R/H` | 对最终 exe、Core、全部部署插件执行 SHA-256；与构建输出逐一比对 | deploy_dist 与本次构建同源；没有“编了但没部署” | 哈希清单、文件时间戳 | 所有目标文件哈希一致；版本/时间戳可追溯 |
| B-02 | `R/H` | 3.2 + 对运行中测试实例枚举模块；依次打开启动器、剪贴板、设置、托盘菜单 | 构建期和运行期均无 WebView2/msedge/EmbeddedBrowser；不链接 WebView2Loader | `dumpbin`、模块清单、surface 操作记录 | 静态与运行时都为空；打开全部日常窗后仍为空 |
| B-03 | `R→H` | `rg` 检查产品调用路径与部署文件；检查 `deploy_dist/plugins/Plugin_Gesture.dll` | 不部署、不加载手势插件；没有手势设置/托盘入口 | 扫描输出、模块清单、菜单/设置截图 | 文件不存在、模块不存在、入口不存在 |
| B-04 | `G`；当前 BLOCKED | 执行 3.4 | nightly 编出冒烟 exe 且能开深灰 440×240 窗口 | 构建日志、哈希、窗口截图、退出码 | 构建 + 真实开窗 + 正常关闭三项均满足 |
| B-05 | `H` | 检查 CMake 使用 `cargo +nightly` 接 staticlib；检查 C ABI 非空；热键后观察实际 surface/日志 | 宿主确实调用 GPUI；toggle/show 不再空操作；不把默认 stable 当 nightly | CMake/调用链、导出符号、GPUI surface 日志、窗口类名 | Alt+Space/Win+V/设置均进入 GPUI；无 Win32 日常窗回退冒充 |
| B-06 | `H` | 连续 50 次启动器/剪贴板 toggle，20 次设置显示/隐藏；记录 PID、工作集、私有字节、日志 | 无窗口倍增、句柄持续增长、重复 GPUI runtime、崩溃；闲置内存不异常膨胀 | 前后 PID/句柄/内存、错误日志 | PID 不变；surface 数量回到基线；无持续增长趋势；无崩溃 |
| B-07 | `H` | 使用 96/150%（若有 200% 也补）DPI；中英文、长文本、图片/文件/颜色；重复打开 | dip 几何稳定；HarmonyOS Sans SC 或明确清晰替代字体；无 ClearType 彩边/重影；深灰玻璃不压回近黑 | 各 DPI 截图、字体记录 | 文字清晰；无裁切/叠印；440/292 等逻辑尺寸不漂移 |
| B-08 | `H` | 确认 Everything 前缀、Ctrl+Enter 均不启动 `Tools3000_Service`；观察 Everything PID | 文件搜索只走 Everything；用户已有 Everything 不被结束 | 前后 Everything PID、Service 进程/日志 | Everything PID 不变；Service 不被日常文件查询叫醒 |
| B-09 | `H` | 现有 C++ 能力冒烟：截图、录屏、贴图、OCR/翻译、DialogEnhancer、Spotlight 各一次（隔离数据） | 保留能力不被 GPUI 迁移删除或改写坏 | 操作结果、日志、插件模块 | 全部仍可用；GPUI 只替换日常四窗 |
| B-10 | `H` | 在批准的重链接窗口检查无第二个 cmake/MSBuild/cl/link/cargo/rustc；构建带 `/p:TrackFileAccess=false` | 不并发抢同一 build；真实编译错误不被 TRK0002 遮蔽 | 进程列表、构建日志、退出码 | 单次构建退出码 0；无 LNK1104/TRK0002 伪装成功 |

### 8.2 回退 Win32 步骤（X，仅批准窗口）

前置：用户明确批准停止当前测试/生产实例以重链接或回退；已记录当前 PID、exe 路径、配置哈希和插件哈希。**当前 PID 25528 不执行以下步骤。**

1. 优先从托盘正常退出，让剪贴板 Rust 存储落盘；若为解除文件锁必须强制停止，只对已核验路径的精确 PID 操作，不按名称通杀。
2. 回退前把待部署 exe、Core、插件和 GPUI 新增部署文件清单保存到项目内回退目录；保留 Win32 exe/Core/插件原件及其 SHA-256。
3. 还原 Win32 `Tools3000.exe`、`Tools3000Core.dll`、Capture/Search/DialogEnhancer 等原插件；移除本次 GPUI 新增且不被 Win32 使用的部署文件。不要恢复/覆盖用户配置，除非确认配置损坏。
4. 校验哈希与第 2 节基线一致；确认 `Plugin_Gesture.dll`、`deploy_dist\ui`、`webview2_data` 不存在。
5. 用计划任务的同一动作启动：deploy_dist exe + `--silent` + 工作目录 deploy_dist。
6. 复测 L-01、C-01、S-03、T-02、T-04、B-02；确认日常窗回到 Win32 类，进程仍无 WebView2/msedge 模块。
7. 记录回退原因、还原文件哈希、新 PID、未解决项；不要用回退成功掩盖 GPUI 失败原因。

通过标准：Win32 日常功能恢复；配置/历史未损坏；启动不弹设置；托盘仍在溢出区；无 WebView2/Plugin_Gesture；回退证据完整。

### 8.3 对 PID 25528 的核对禁区

- 允许：`Get-CimInstance`、`Get-Process -Id 25528`、模块枚举、文件哈希、只读注册表/任务查询、只读窗口枚举。
- 禁止：`Stop-Process -Name Tools3000`、`taskkill /IM Tools3000.exe`、强制结束 PID 25528、启动第二个不带 `--silent` 的实例、运行 `ui-review\capture-glass.ps1` 或会叫设置的脚本。
- `scripts\verify_lifecycle.ps1` 会启动隔离实例并结束进程，且包含旧 WebView 相关断言；**不得把它当作当前 PID 25528 的无干扰核对命令**。只有未来改造为 GPUI 兼容并在批准窗口运行时才考虑。

## 9. 舍去功能保持关闭的守卫

这些是“不得重新出现”的负向验收，不是要恢复或补做功能。源码/旧测试当前阶段不要求删除；只要求产品入口、部署和运行时保持关闭。

| ID | 阶段 | 检查命令或操作 | 期望 | 证据 | 通过标准 |
| --- | --- | --- | --- | --- | --- |
| D-01 | `R→H` | 读 `/gesture/enabled`、`/plugins/gesture/enabled`；检查 deploy_dist 与进程模块；查看设置/托盘 | 两项 false；无 `Plugin_Gesture.dll`；不加载；无手势/热角/暂停手势入口 | 配置键、文件/模块扫描、菜单与四页截图 | 四项全部满足；隔离测试即便误设 true 也不加载 |
| D-02 | `R→H` | 查 `/plugins/keycast/enabled`、进程模块、设置/托盘 | Keycast 关闭且不加载；GPUI 无 Keycast 页/开关 | 配置、模块、UI 截图 | 不因 GPUI 重构自动启用 |
| D-03 | `R→H` | 查 `/quicklook/enabled`、`/plugins/quick_look/enabled`；触发旧 QuickLook 入口/快捷键（若存在） | QuickLook 保持关闭/空壳；不作为日常主入口；GPUI 无页面 | 配置、调用日志、UI | 不弹 QuickLook，不新增 GPUI QuickLook |
| D-04 | `R→H` | 查 text_expander、keyboard_remapper、window_manager、file_locksmith、picasa_viewer、remote、remote_boost 的 plugin enabled | 全部 false；无 GPUI 页面、托盘入口、C ABI 或可重新开启的插件开关 | 配置清单、ABI 符号扫描、菜单/设置截图 | 所有模块保持关闭；无迁移范围外入口 |
| D-05 | `R→H` | 搜索设置、托盘、启动器与 GPUI crate 中 feedback/问题反馈入口 | 不恢复问题反馈 | `rg` 输出、UI 截图 | 产品入口为零；旧源码/测试存在不判失败 |
| D-06 | `R→H` | 读 `/update/channel`；静默启动观察日志/网络目标 | 缺省 `local`；不默认访问 GitHub 或 `api.tools3000.org`；只有显式 `upstream` 才走原网关 | 配置、日志、允许的网络观察 | 默认本地；无意外外网更新检查 |
| D-07 | `R→H` | 检查 GPUI Cargo/CMake/部署包与产品模块 | 不引入 WebView2、React `ui/`、WebView2Loader；不整包合并上游 GPUI 树 | 依赖清单、CMake、部署扫描 | 无 WebView 依赖/产物；GPUI 为本仓库实现 |

## 10. 执行顺序与发布门禁

### 10.1 推荐顺序

1. **现在**：只跑 `R` 基线命令，确认 PID 25528、文件哈希、配置、任务、托盘、Everything 未变。
2. **G 阶段**：完成 vendor，跑 3.4；B-04 未过前不得改日常热键。
3. **W 基线**：在用户明确允许交互时，对当前 Win32 跑 `W` 行并保存证据；超过 8 条滚动记 GAP，不记 PASS。
4. **H 阶段**：按宿主集成方案切换测试实例，先 B-01/B-02/B-05，再启动器、剪贴板、设置、托盘，最后负向守卫与压力测试。
5. **X 阶段**：在真实切换前做一次回退演练；不能回退就不部署。
6. 更新 `01-current-state.md`、`13-gpui-migration.md` 的 PID/时间戳/GPUI 状态；本文只保留验收结果索引，不复制秘密配置。

### 10.2 放行条件

以下任一条未满足，不得宣称“GPUI 替换 Win32 日常窗完成”：

- B-02、B-03、B-04、B-05 任一未 PASS。
- L-01～L-21 中存在 BLOCKED/FAIL；尤其 L-15 滚动、L-16 悬停门控、L-17 IME、L-19 隐藏规则、L-20 标点排序。
- C-01～C-11 中存在 BLOCKED/FAIL；尤其 440×560、292/328/180、外侧翻左、单击/纯文本粘贴。
- S-03/S-04/S-05/S-06 任一未 PASS；S-07 的字面口径未确认或未解决。
- T-01/T-02/T-04/T-05 任一未 PASS。
- D-01～D-07 任一发现入口恢复、模块加载或默认启用。
- 回退步骤未演练，或回退后 Win32 基线不能恢复。

### 10.3 本次结论

- 当前 Win32/无 WebView/无 Plugin_Gesture/计划任务/托盘溢出/Everything 基线可核对，关键只读项与交接一致。
- GPUI 冒烟、宿主切换及所有 GPUI 行为验收均 **BLOCKED/NOT RUN**。
- Win32 超过 8 条滚动为 **GAP**。
- 配置物理不整份重写为 **GAP/口径待确认**。
- 本文没有把历史 123/123 单测或旧截图冒充本次 GPUI 通过证据。
