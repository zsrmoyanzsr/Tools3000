# GPUI 真实宿主可见启动器隔离验收

执行日期：2026-12-22（Asia/Shanghai）。

## 1. 结论

**最新集成基线 `a16463fbfa23c09836f61665ecfe68c95f8bb4b8` 的 GPUI ON Release `Tools3000` 已通过四条真实宿主隔离验收，退出码均为 0。** 第四条命令明确观察到真实顶层窗口：

```text
HWND=0x88003E2 visible=True minimized=False class='Zed::Window' title=''
```

这补足了此前隔离验收只有隐藏 `Zed::PlatformWindow`、不能证明可见启动器呈现的证据。四条命令均满足：

- `EXIT=0`；
- 输出中没有 `GPUI did not stop within`；
- 脚本的运行时模块断言通过，没有 WebView2 / msedge / EmbeddedBrowser 模块；
- 自有进程均报告 `Owned process closed gracefully`，随后确认 PID 已不存在；
- 生产 PID 25528、`deploy_dist` 和真实配置未被测试修改；
- Temp 下 `tools3000_gpui_sandbox_*` 残留为 0。

本次只新增本文档，不修改产品 CMake、C++ 或 Rust 源码。

## 2. 基线、分支与工作区

- 主仓库：`D:\project\grok\tools3000`。
- 分支：`docs/gpui-visible-acceptance`。
- worktree：`D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance`。
- 最终构建与验收基线：`a16463fbfa23c09836f61665ecfe68c95f8bb4b8`（PR #46 合并后的 integration/gpui HEAD）。
- 最初按任务快照从 `387cae9f12b68ffe0cf668db68b71c250750d563` 创建 worktree 并完成首次构建；收到 #46 更新后、最终构建与验收前已同步到 `a16463f`。最终 staging 和四条验收均使用 `a16463f` 的增量重建产物。

ignored 本地构建配置位于 `src/ui_gpui/.cargo/config.toml`，内容为：

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "D:/project/grok/tools3000/src/ui_gpui/vendor"

[build]
rustflags = ["-Zcrate-attr=feature(drop_guard)", "-Zcrate-attr=feature(trim_prefix_suffix)"]

[http]
timeout = 180
```

`git check-ignore -v src/ui_gpui/.cargo/config.toml` 命中 `.gitignore:197`；`build/` 同样为 ignored。二者均未提交。

## 3. Release 构建

### 3.1 配置

实际命令：

```powershell
cmake -S . -B build -G "Visual Studio 17 2022" -A x64 `
  -DTOOLS3000_ENABLE_GPUI=ON `
  -DVCPKG_INSTALLED_DIR=D:/project/grok/tools3000/vcpkg_installed `
  -DCMAKE_PREFIX_PATH=D:/project/grok/tools3000/vcpkg_installed/x64-windows `
  -DCMAKE_MODULE_PATH=D:/project/grok/tools3000/.tools3000-test-cache/cmake-shims `
  -DTOOLS3000_GPUI_TARGET_DIR=D:/project/grok/tools3000/.tools3000-test-cache/wt-gpui-visible-acceptance/build/ui_gpui-target
```

结果：`EXIT=0`。关键配置核对：

```text
TOOLS3000_ENABLE_GPUI:BOOL=ON
TOOLS3000_GPUI_TARGET_DIR:PATH=.../wt-gpui-visible-acceptance/build/ui_gpui-target
CMAKE_PREFIX_PATH:UNINITIALIZED=D:/project/grok/tools3000/vcpkg_installed/x64-windows
CMAKE_MODULE_PATH:UNINITIALIZED=D:/project/grok/tools3000/.tools3000-test-cache/cmake-shims
LUA_INCLUDE_DIR:PATH=D:/project/grok/tools3000/vcpkg_installed/x64-windows/include
LUA_LIBRARY:FILEPATH=D:/project/grok/tools3000/vcpkg_installed/x64-windows/lib/lua.lib
Direct Rust staticlib compiler: rustc 1.98.0-nightly (cced03bfd 2026-05-28)
GPUI Cargo toolchain: cargo 1.98.0-nightly (fbb61be30 2026-05-26)
```

CMake 提示 `VCPKG_INSTALLED_DIR` 未被项目直接消费；实际依赖解析由显式 `CMAKE_PREFIX_PATH` 完成，配置与构建均成功。

### 3.2 构建

实际命令：

```powershell
cmake --build build --config Release --target Tools3000 --parallel 4
```

- `387cae9` 首次完整构建：`EXIT=0`。
- 同步到 `a16463f` 后的最终增量构建：`EXIT=0`。
- 最终日志关键行：

```text
Compiling tools3000_ui_gpui v0.1.0 (.../wt-gpui-visible-acceptance/src/ui_gpui)
Finished `release` profile [optimized] target(s) in 10.41s
Tools3000.vcxproj -> .../build/bin/Release/Tools3000.exe
Deploying validated plugin bundle and delayed DLL dependencies beside Tools3000...
[OK] sync-delayed-dlls: 所有常规与 /DELAYLOAD 依赖运行库已 100% 齐全。
EXIT=0
```

构建仍有 5 条 Rust warning：`launcher.rs` 未使用导入、`launcher.rs` / `settings.rs` 的 `recognizes_command` 未使用，以及两个 crate attribute 在当前 crate 中未直接使用。没有构建错误，本任务未修改源码处理这些警告。

## 4. 隔离 staging

staging：

```text
D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance\build\gpui-test-visible
```

来源与方法：

1. 以 `D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-early-show\build\gpui-test-visible` 的 53 个运行时文件为基底；该基底来自 vcpkg / System32 和已有构建，**没有从 `deploy_dist` 复制**。
2. 用本 worktree `build\bin\Release` 的新构建产物覆盖 `Tools3000.exe`、`Tools3000Core.dll`、对应 PDB，以及 Capture / DialogEnhancer / Search 三个插件的 DLL 和 manifest。
3. 覆盖后逐文件比较来源与 staging SHA-256；10 个覆盖文件全部一致。

最终核对：**53 个文件，169,651,461 字节，reparse point 为 0**。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| `Tools3000.exe` | 13572608 | `D182F21C2B6C9C1331640942DCF5496D6AEF434CFC2DB819878DAB0CC16720E6` |
| `Tools3000Core.dll` | 4171264 | `3FBA23AE62501E05DF6D08F82D54F3FB0DD9C4A946E80B765C2870844FA8B3A5` |
| `plugins\Plugin_Capture.dll` | 5966848 | `43DAB34A904C35B4CABB120801AFF218C654B712537963CE11AD2B848879876F` |
| `plugins\Plugin_DialogEnhancer.dll` | 623104 | `C76354E3BF6231A3BF529C6F6B094BD38415EB08BD0614282FEAB22A18EEB527` |
| `plugins\Plugin_Search.dll` | 1011712 | `BFEC2853A64CC86C2CFB03442E59B6969AD1C4DB7096E237D65112446A605348` |

完整 53 文件清单与哈希保存在 ignored 证据目录的 `staging-files.tsv`。

## 5. 脚本 fixture 与辅助验收

### 5.1 隔离验收 fixture

```powershell
pwsh -NoProfile -File scripts\test-gpui-isolated-acceptance.ps1
```

结果：`EXIT=0`，44 个断言、0 失败。fixture 未启动 `Tools3000.exe`。

### 5.2 GPUI host-smoke 构建与验证

使用与产品 staticlib 相同的 ignored vendor 配置和 Cargo target：

```powershell
$env:CARGO_TARGET_DIR = "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance\build\ui_gpui-target"
$env:CARGO_PROFILE_RELEASE_PANIC = "abort"
cargo +nightly build --release --locked --offline --bin tools3000_gpui_host_smoke --target x86_64-pc-windows-msvc
```

构建：`EXIT=0`。

```powershell
pwsh -NoProfile -File scripts\verify-gpui-host-smoke.ps1 `
  -ExePath D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance\build\ui_gpui-target\x86_64-pc-windows-msvc\release\tools3000_gpui_host_smoke.exe
```

结果：`EXIT=0`，自有 PID 7516，96 DPI：

| 窗口 | 类 | 客户区 px / DIP | 外框 px | 标题 |
| --- | --- | --- | --- | --- |
| settings | `Zed::Window` | 860×640 / 860×640 | 876×679 | `Tools3000 设置` |
| launcher | `Zed::Window` | 624×470 / 624×470 | 640×478 | 空 |
| clipboard | `Zed::Window` | 440×560 / 440×560 | 456×568 | 空 |

关键事件：

```text
[HOST_SMOKE] {"event":"ready","fields":{"capabilities":7}}
[HOST_SMOKE] {"event":"summary","fields":{"windows":["settings","launcher","clipboard"],"stopped":0,"stopElapsedMs":0,"quitRequested":false,...,"responseFailures":[]}}
[HOST_SMOKE] {"event":"stopped","fields":{"exitCode":0}}
[HOST_SMOKE] PASS
[PASS] GPUI host-smoke verification passed; only the owned PID was cleaned up.
EXIT=0
```

`scripts\test-gpui-host-smoke.ps1` 也通过（`EXIT=0`）。该 harness 使用 fake host，不读取真实配置、剪贴板或索引；其三窗结果只作为窗口创建、几何和 ABI 事件证据，不等同于真实 C++ host 的可见交互验收。

## 6. 四条真实宿主隔离验收

统一使用：

```powershell
$runner = "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance\scripts\run-gpui-isolated-acceptance.ps1"
$exe = "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-visible-acceptance\build\gpui-test-visible\Tools3000.exe"
```

| # | 实际参数 | 自有 PID | 顶层窗口数 | 可见 `Zed::Window` | 停止超时 | 浏览器模块 | EXIT |
| --- | --- | ---: | ---: | --- | --- | --- | ---: |
| 1 | `-Mode gpui -Silent -Execute` | 6740 | 14 | 0 | 无 | 无 | 0 |
| 2 | `-Mode auto -Silent -Execute` | 26644 | 14 | 0 | 无 | 无 | 0 |
| 3 | `-Mode win32 -Silent -Execute` | 22328 | 12 | 0 | 无 | 无 | 0 |
| 4 | `-Mode gpui -ShowLauncher -ExpectWindowClass Zed::Window -Execute` | 28524 | 16 | 1 | 无 | 无 | 0 |

### 6.1 GPUI silent

```powershell
pwsh -NoProfile -File $runner -ExePath $exe -Mode gpui -Silent -Execute
```

```text
[INFO] Arguments: --lifecycle-test-instance --no-elevate --gpui=gpui --silent
[INFO] Owned PID: 6740
[INFO] Owned top-level windows:
  HWND=0x90403F6 visible=False minimized=False class='Tools3000_PasteQueueOverlay' title=''
  HWND=0x5440306 visible=False minimized=False class='Tools3000_ToastOverlay' title=''
  HWND=0x2B02E2 visible=False minimized=False class='Tools3000_SpotlightOverlay' title=''
  HWND=0x330478 visible=False minimized=False class='Zed::PlatformWindow' title=''
  HWND=0x1F03E8 visible=False minimized=False class='Static' title='Tools3000_PasteQueueHelperOwner'
  HWND=0x5B02E0 visible=False minimized=False class='Static' title='Tools3000_ToastHelperOwner'
  HWND=0x3B044C visible=False minimized=False class='tooltips_class32' title=''
  HWND=0x13C0496 visible=False minimized=False class='Tools3000_DialogRibbonOverlay' title='Tools3000 Dialog Ribbon'
  HWND=0x2E032C visible=False minimized=False class='GDI+ Hook Window Class' title='GDI+ Window (Tools3000.exe)'
  HWND=0x2501DC visible=False minimized=False class='Static' title='Tools3000_SpotlightHelperOwner'
  HWND=0x88503F8 visible=False minimized=False class='Tools3000_MessageWindow' title='Tools3000MessageWindow'
  HWND=0x9A60482 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x2003DC visible=False minimized=False class='IME' title='Default IME'
  HWND=0xA202DA visible=False minimized=False class='IME' title='Default IME'
  HWND=0x170288 visible=False minimized=False class='IME' title='Default IME'
[PASS] Process, logs, modules, and window acceptance checks passed.
[PASS] Owned process closed gracefully.
EXIT=0
```

### 6.2 Auto silent

```powershell
pwsh -NoProfile -File $runner -ExePath $exe -Mode auto -Silent -Execute
```

```text
[INFO] Arguments: --lifecycle-test-instance --no-elevate --gpui=auto --silent
[INFO] Owned PID: 26644
[INFO] Owned top-level windows:
  HWND=0x9A70482 visible=False minimized=False class='Tools3000_PasteQueueOverlay' title=''
  HWND=0x5450306 visible=False minimized=False class='Tools3000_ToastOverlay' title=''
  HWND=0x3C044C visible=False minimized=False class='Tools3000_SpotlightOverlay' title=''
  HWND=0x90503F6 visible=False minimized=False class='Zed::PlatformWindow' title=''
  HWND=0x2103DC visible=False minimized=False class='Static' title='Tools3000_PasteQueueHelperOwner'
  HWND=0x340478 visible=False minimized=False class='Static' title='Tools3000_ToastHelperOwner'
  HWND=0x2F032C visible=False minimized=False class='tooltips_class32' title=''
  HWND=0xA302DA visible=False minimized=False class='Tools3000_DialogRibbonOverlay' title='Tools3000 Dialog Ribbon'
  HWND=0x2601DC visible=False minimized=False class='GDI+ Hook Window Class' title='GDI+ Window (Tools3000.exe)'
  HWND=0x180288 visible=False minimized=False class='Static' title='Tools3000_SpotlightHelperOwner'
  HWND=0x88603F8 visible=False minimized=False class='Tools3000_MessageWindow' title='Tools3000MessageWindow'
  HWND=0x2C02E2 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x2003E8 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x13D0496 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x85A0328 visible=False minimized=False class='IME' title='Default IME'
[PASS] Process, logs, modules, and window acceptance checks passed.
[PASS] Owned process closed gracefully.
EXIT=0
```

### 6.3 Win32 silent

```powershell
pwsh -NoProfile -File $runner -ExePath $exe -Mode win32 -Silent -Execute
```

```text
[INFO] Arguments: --lifecycle-test-instance --no-elevate --gpui=win32 --silent
[INFO] Owned PID: 22328
[INFO] Owned top-level windows:
  HWND=0x2D02E2 visible=False minimized=False class='Tools3000_PasteQueueOverlay' title=''
  HWND=0x5460306 visible=False minimized=False class='Tools3000_ToastOverlay' title=''
  HWND=0x30032C visible=False minimized=False class='Tools3000_SpotlightOverlay' title=''
  HWND=0x2103E8 visible=False minimized=False class='Static' title='Tools3000_PasteQueueHelperOwner'
  HWND=0x90603F6 visible=False minimized=False class='Static' title='Tools3000_ToastHelperOwner'
  HWND=0x2701DC visible=False minimized=False class='tooltips_class32' title=''
  HWND=0x13E0496 visible=False minimized=False class='Tools3000_DialogRibbonOverlay' title='Tools3000 Dialog Ribbon'
  HWND=0x2203DC visible=False minimized=False class='GDI+ Hook Window Class' title='GDI+ Window (Tools3000.exe)'
  HWND=0x85B0328 visible=False minimized=False class='Static' title='Tools3000_SpotlightHelperOwner'
  HWND=0x88703F8 visible=False minimized=False class='Tools3000_MessageWindow' title='Tools3000MessageWindow'
  HWND=0x190288 visible=False minimized=False class='IME' title='Default IME'
  HWND=0xA402DA visible=False minimized=False class='IME' title='Default IME'
  HWND=0x5D02E0 visible=False minimized=False class='IME' title='Default IME'
[PASS] Process, logs, modules, and window acceptance checks passed.
[PASS] Owned process closed gracefully.
EXIT=0
```

### 6.4 可见 GPUI 启动器

```powershell
pwsh -NoProfile -File $runner -ExePath $exe -Mode gpui -ShowLauncher -ExpectWindowClass Zed::Window -Execute
```

```text
[INFO] Arguments: --lifecycle-test-instance --no-elevate --gpui=gpui --show-search
[INFO] Owned PID: 28524
[INFO] Owned top-level windows:
  HWND=0x88003E2 visible=True minimized=False class='Zed::Window' title=''
  HWND=0x2E02E2 visible=False minimized=False class='Tools3000_PasteQueueOverlay' title=''
  HWND=0x1A0288 visible=False minimized=False class='Tools3000_ToastOverlay' title=''
  HWND=0x2801DC visible=False minimized=False class='Tools3000_SpotlightOverlay' title=''
  HWND=0x9A80482 visible=False minimized=False class='Zed::PlatformWindow' title=''
  HWND=0x31032C visible=False minimized=False class='Static' title='Tools3000_PasteQueueHelperOwner'
  HWND=0x5470306 visible=False minimized=False class='Static' title='Tools3000_ToastHelperOwner'
  HWND=0x2303DC visible=False minimized=False class='tooltips_class32' title=''
  HWND=0xA502DA visible=False minimized=False class='Tools3000_DialogRibbonOverlay' title='Tools3000 Dialog Ribbon'
  HWND=0x85C0328 visible=False minimized=False class='GDI+ Hook Window Class' title='GDI+ Window (Tools3000.exe)'
  HWND=0x5E02E0 visible=False minimized=False class='Static' title='Tools3000_SpotlightHelperOwner'
  HWND=0x88803F8 visible=False minimized=False class='Tools3000_MessageWindow' title='Tools3000MessageWindow'
  HWND=0x250242 visible=False minimized=False class='MSCTFIME UI' title='MSCTFIME UI'
  HWND=0x3D044C visible=False minimized=False class='IME' title='Default IME'
  HWND=0x2203E8 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x13F0496 visible=False minimized=False class='IME' title='Default IME'
  HWND=0x360478 visible=False minimized=False class='IME' title='Default IME'
[PASS] Process, logs, modules, and window acceptance checks passed.
[PASS] Owned process closed gracefully.
EXIT=0
```

脚本在 warmup 后和窗口创建后各执行一次运行时模块/严重日志断言；四条均通过。这里没有把“窗口存在”扩展解释为键盘、鼠标或粘贴交互已经验证。

## 7. 生产实例与数据完整性

运行前后只读快照位于 ignored 证据目录的 `before.json` / `after.json`。

| 项目 | 运行前 | 运行后 | 结论 |
| --- | --- | --- | --- |
| PID | 25528 | 25528 | PASS，未操作 |
| 路径 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` | 同左 | PASS |
| 命令行 | `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent` | 同左 | PASS |
| `deploy_dist` | 50 文件 | 50 文件；路径/长度/SHA-256 差异 0 | PASS |
| 真实配置 SHA-256 | `3494DC60AC3020CAFC5ED78641730DE75924675B86FB9F0887617D9904E012D8` | 同左 | PASS，测试期间未变化 |
| 真实配置 mtime | `2026-12-22T01:34:46.4002790+08:00` | 同左 | PASS |
| 自有 PID | — | 6740、26644、22328、28524、7516 均不存在 | PASS |
| Temp sandbox | 0 | 0 | PASS |

真实配置路径为 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json`。本次没有出现需要归因于生产自行写入的哈希变化。

## 8. 证据与未验证项

原始输出、构建日志、staging 清单和前后快照保存在：

```text
D:\project\grok\tools3000\.tools3000-test-cache\gpui-visible-acceptance
```

该目录、staging、build、vendor、`.cargo/config.toml` 和日志均不提交；未生成或提交截图。

明确限制：

- 本次验证的是**真实宿主中的可见启动器窗口创建**。设置窗与剪贴板窗的真实可见交互仍没有 CLI 直接触发；已有 fake-host 三窗 smoke 仅作为窗口创建、几何与 ABI 事件证据。
- IME、多 DPI、粘贴、托盘、全局热键端到端均为 **NOT RUN**。
- host-smoke 的 96 DPI 几何结果不代表多显示器或混合缩放已验证。
- 四条验收没有执行搜索激活、设置保存、剪贴板读取/粘贴或插件业务动作。
- 未修改生产部署、真实配置或 PID 25528；未运行部署脚本，未停止或启动生产实例。
