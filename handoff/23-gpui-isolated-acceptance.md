# GPUI 隔离端到端验收脚本

写于 2026-12-22。对应分支 `feat/gpui-isolated-acceptance`，基线
`integration/gpui@5be08d8e84111b2afe119d7d6b9d94e9616cca0a`。

## 1. 交付与用途

- `scripts/run-gpui-isolated-acceptance.ps1`：GPUI 宿主的隔离启动门禁，默认 dry-run。
- `scripts/test-gpui-isolated-acceptance.ps1`：只使用临时 fixture/模拟对象的自清理测试，不启动真实 Tools3000。
- 本文：用法、安全边界、场景、退出码和验证状态。

脚本复用 `verify-packaged-smoke.ps1` / `verify_lifecycle.ps1` 的
`TOOLS3000_DATA_ROOT`、`--lifecycle-test-instance`、`--no-elevate`、正常
`WM_CLOSE` 关闭模式，但**不复用它们指向 `deploy_dist` 的默认行为**。

当前日常宿主尚未接入 GPUI；脚本本身不证明宿主能力已实现。实际执行验收前，
应先把明确构建的 GPUI 宿主及运行依赖复制到白名单测试目录
`build/gpui-test/Tools3000.exe`。不要把真实安装目录或 `deploy_dist` 复制后改个名字冒充测试构建。

## 2. 安全边界

1. `-ExePath` 必须解析为 `build/gpui-test/Tools3000.exe` 或
   `build/gpui-test-<suffix>/Tools3000.exe`。路径中的 `deploy_dist*`、任意安装目录、
   其他 exe 名、配置文件，以及 junction/symlink 解析到这些位置的路径均拒绝。
2. dry-run 不创建沙箱、不写配置、不启动进程。只有显式 `-Execute` 才创建独立临时目录。
3. 沙箱位于系统 Temp 的 `tools3000_gpui_sandbox_<pid>_<guid>` 下；启动进程使用独立的
   `TOOLS3000_DATA_ROOT`、`LOCALAPPDATA`、`APPDATA` 和 `TOOLS3000_TEST_MODE=1`。
4. 只生成最小 `config.json`：`general.runAsAdmin=false`、`general.autoStart=false`、
   `general.checkUpdates=false`、`general.autoDownloadUpdates=false`（键名与当前
   `UpdateChecker.cpp` 一致）。不读取、不复制、不改写真实用户配置。
5. 命令固定包含 `--lifecycle-test-instance --no-elevate --gpui=<mode>`；`-Silent` 才附加 `--silent`。
6. 只持有 `Process.Start` 返回的进程对象。发关闭消息或强制清理前重新核对 PID 与
   `MainModule.FileName`；PID 25528 明确拒绝。绝不按进程名调用 `Stop-Process`。
7. 正常关闭先 `CloseMainWindow()`，超时后仅向该 PID 自己的顶层窗口投递 `WM_CLOSE`；
   再超时才用 `taskkill /PID <自有PID> /T /F` 收割自己的进程树。
8. 沙箱删除前验证它仍是 Temp 下带专用前缀的路径。不操作计划任务、不修改 deploy_dist、不启动服务。

## 3. 用法

```powershell
# 默认 dry-run：验证参数与路径策略，不落盘、不启动
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build/gpui-test/Tools3000.exe -Mode gpui -Silent

# 严格 GPUI 静默启动：没有可见日常窗口才通过
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build/gpui-test/Tools3000.exe -Mode gpui -Silent `
  -WarmupMs 3000 -TimeoutSec 30 -Execute

# auto 模式 + 明确窗口类/标题断言（需要宿主已提供对应入口）
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build/gpui-test/Tools3000.exe -Mode auto `
  -ExpectWindowClass 'Zed::Window' -ExpectWindowTitle 'Tools3000*' -Execute

# Win32 回退启动（脚本不负责打开日常窗口）
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build/gpui-test/Tools3000.exe -Mode win32 -Silent -Execute

# fixture 测试：无需真实 exe，不启动 Tools3000
pwsh -NoProfile -File scripts/test-gpui-isolated-acceptance.ps1
```

| 参数 | 默认值 | 说明 |
| --- | --- | --- |
| `-ExePath` | 当前 worktree 的 `build/gpui-test/Tools3000.exe` | 必须通过显式测试构建白名单 |
| `-Mode` | `gpui` | `gpui` 严格、`auto` 自动回退、`win32` 纯 Win32 |
| `-Silent` | 关闭 | 附加 `--silent`，并自动断言无可见日常窗口 |
| `-ExpectWindowClass` | 空 | 可见窗口类名数组，大小写不敏感；任一匹配即可 |
| `-ExpectWindowTitle` | 空 | 可选通配符标题；与类名条件作用于同一窗口 |
| `-ExpectNoVisibleDailyWindow` | 关闭 | 即使非 Silent 也断言无可见日常窗口 |
| `-WarmupMs` | `3000` | 启动存活预热窗口，期间退出即失败 |
| `-TimeoutSec` | `30` | 等待期望窗口的最长时间 |
| `-Execute` | 关闭 | 唯一允许启动进程的开关 |

## 4. 场景与判定

- **存活**：预热结束后进程仍存活，窗口检查期间不提前退出。
- **日志**：读取沙箱 `logs/**/*.log`，发现独立的 `CRITICAL`、`FATAL` 或 Rust
  `panicked at` 即失败；无日志文件不伪造“日志通过”，仅表示无日志可检查。
- **模块**：按自有 PID 枚举已加载模块，拒绝名称包含 `WebView`、`msedge`、
  `EmbeddedBrowser` 的模块。
- **窗口**：按自有 PID 枚举顶层窗口，输出类名、标题、可见性、最小化状态。
  期望窗口必须可见且未最小化。
- **Silent**：没有可见、未最小化且类名/标题包含 `GPUI`、`Zed::Window` 或
  `Tools3000` 的日常窗口。不可见消息窗不算日常窗。
- **关闭**：正常关闭成功才进入通过路径；失败后 finally 只清理自有进程树和自有沙箱。

脚本只做“启动 + 可选窗口存在/静默”的验收。热键、设置页交互、剪贴板行为、托盘、
真实 GPU/DPI/IME 等场景仍需按 `17-gpui-acceptance.md` 的操作矩阵单独执行。

## 5. 退出码

| 退出码 | 含义 |
| --- | --- |
| `0` | dry-run 完成，或全部已执行检查及优雅关闭通过 |
| `1` | 运行时验收失败、进程异常退出、日志/模块/窗口断言失败、优雅关闭或清理失败 |
| `2` | 参数/路径策略拒绝、测试 exe 不存在、非 64 位 Windows 等前置环境失败 |

## 6. 已验证与未验证项

本轮仅执行不启动真实 Tools3000 的检查：

- PowerShell AST 解析。
- fixture 测试：路径拒绝（含 junction）、dry-run 不落盘、参数构造、沙箱环境与最小配置、
  窗口/模块/日志过滤、清理前 PID/路径校验及保护 PID。
- 默认 dry-run 和显式测试路径 dry-run。
- `git diff --check`。

未执行、不能据本轮结果声称通过：

- 未启动真实 Tools3000.exe，未运行 `-Execute` 实机验收。
- 未验证 GPUI 宿主实际命令参数兼容性、窗口类名/标题、GPUI runtime 就绪时序。
- 未验证真实交互桌面中的托盘、热键、设置、剪贴板、多 DPI/IME/GPU 行为。
- 未读取或修改真实配置，未操作 PID 25528、deploy_dist、计划任务。
