# GPUI 最终门禁验收：生产部署、真实可见走查、DPI 实测（2026-12-25）

> 性质：本轮门禁执行记录。所有数字来自本机实际运行；未执行或环境不可达的项目单独标为 **NOT RUN**，不写成通过。
> 生产环境：Windows 11 25H2 Build 26200.8037，单物理显示器 Q27G4KD 2560×1440，系统应用模式为深色。

## 1. 本轮代码改动（本地提交，待 PR 合并）

分支：`feat/gpui-empty-state-width`（本地 HEAD `1d872e5e65f08b405da130c64a533ee5c86d82a9`）
基线：本地 `fc22b85`（与远端 `integration/gpui` 合并 #73 后的 head `d8d334621637b0e7664aed55711d2a06090dde80` tree 一致）

| 提交 | 内容 |
| --- | --- |
| `1623b18` | `src/ui_gpui/src/clipboard.rs`：新增 `set_client_rect_topmost`，按 `GetWindowRect`/`GetClientRect`/`ClientToScreen` 计算不可见 resize frame，再设置外层窗口位置与尺寸。修复剪贴板隐藏后重开、切换密度后 client 从 440×560 漂移为 424×552 的问题；主窗与预览窗统一使用该 helper。 |
| `1d872e5` | ① `clipboard.rs`：`WindowOptions.window_bounds` 是 GPUI 逻辑 DIP 坐标（平台层会再乘显示器 scale），原 `physical_bounds` 把物理像素当逻辑坐标传入，125%/150% 下剪贴板被二次放大（实测 client 859×1094 @125%）。改为 `logical_bounds`（物理 ÷ scale）与 `dip_bounds`（预览 rect 已是 DIP 直接使用），并新增 `window_creation_bounds_are_logical_not_double_scaled` 单测。② `settings.rs` / `settings/window.rs`：GPUI 首次 `activate()` 会用创建时初始 placement 覆盖 `apply_hwnd_geometry` 写入的保存几何；新增 `saved_geometry()`，在 `show_loaded_window` 里于 `show_window` 之后按同一前台执行器顺序重新应用已保存几何（仅当存在保存几何；无保存几何时保留 GPUI 居中默认 860×640 client）。 |

未修改：`src/main.cpp`、C++、`Cargo.toml`/`Cargo.lock`、脚本、配置、已舍去功能。曾尝试在 `window_shell.rs` 用 `DWMWA_CAPTION_COLOR`/`DWMWA_TEXT_COLOR` 修正浅色主题原生标题栏，实测在本机无效（见 §7），已回退，该文件与基线一致。

## 2. 构建与自动化验证

| 检查 | 结果 |
| --- | --- |
| `cargo +nightly test --locked --offline`（全部 targets） | **通过**：lib 194 passed / 1 ignored；host_smoke 26；clipboard_model 18；launcher_model 15；settings_model 19；theme 23；0 failed |
| `cargo +nightly build --locked --offline --lib` | 通过 |
| `rustfmt +nightly --edition 2021 --check`（改动文件） | 通过 |
| `git diff --check` | 通过 |
| CMake Release（VS2022 x64，`TOOLS3000_ENABLE_GPUI=ON`，target `Tools3000`、`Tools3000_Service`） | 成功，`EXIT=0`；staging 52 文件，6 个二进制与构建输出 SHA-256 全部一致，reparse point 0 |

最终构建产物 SHA-256（`build-on\bin\Release` = `staging-final` = `deploy_dist`）：

| 文件 | SHA-256 |
| --- | --- |
| `Tools3000.exe` | `051A215E850152E30F01FACAF12F7D15FCDDE9D9936FFEED8521E86497CA2E37` |
| `Tools3000Core.dll` | `00462B427E71F92E2C860D73BFCB7F65500E21784ED69D41A18FE29D83698D99` |
| `Tools3000_Service.exe` | `F8C4E7D608343F559AB22BE8F10DCA91F8FE822B84B5CA82E57E2D58EF42BE94` |
| `plugins\Plugin_Capture.dll` | `FF3E2BE31D3C8C8377B9A838E4B26B967D20F25976C3DDE4DB0AA1670386E741` |
| `plugins\Plugin_Search.dll` | `267D822DB3C9998904295CB5A5F0ADC0A822B6921437F1E3E86FB44DFA5139B8` |
| `plugins\Plugin_DialogEnhancer.dll` | `ED76070ADB4F71A6E99A9BFB9E3A390F28134F01428FB9EDA0D7E03F76C3F108` |

## 3. 真实可见桌面走查（100% DPI，最终构建）

脚本：`D:\project\grok\tools3000\.tools3000-test-cache\visible-acceptance.ps1`（Windows PowerShell 5.1，隔离 sandbox，`--lifecycle-test-instance --no-elevate --gpui=gpui --show-search`，使用 `staging-final`）。
证据目录：`D:\project\grok\tools3000\.tools3000-test-cache\gpui-final-acceptance\visible\`（`visible-evidence.txt`、77 张 PNG、`tools3000-isolated.log`、`config-final.json`）。

**最终运行（03:02–03:04）：`FAILURE_COUNT=0`，`EXIT=0`，21 条 PASS，77 张截图 5,869,085 字节，隔离进程 `EXIT_CODE=0`，sandbox 已清理。**

覆盖项（全部 PASS）：

- 启动器：真实桌面可见、非 DWM cloaked、DPI 96、outer 640×162；`edge` 图标/路径；中文“计算器”；拼音 `jsq` 命中计算器；`1+1` 内联计算；`?rust` 网页搜索行；多行结果滚动；右键菜单；固定/取消固定；分类 chips（应用/文件/书签/全部）。
- 剪贴板：主窗 client 440×560；文本预览 292×180；图片预览 292×328；图片 OCR 预览显示 `Clipboard Pin Test`；长文本预览滚动；文件/图片/来源/底栏菜单；筛选（图片/文本/收藏）；空结果；中文搜索；滚动条拖动。
- 钉在桌面（瞬态贴图）：首次 pin 可见 360×220；单击出现工具栏；双击销毁；第二次 pin 后由**独立进程**见证窗口取得前台（`fg=True`），`PIN_AFTER_BLUR=0` 自动销毁。见证窗口脚本已改为自身定时器 + `keybd_event(ALT)` 强制前台，消除此前的偶发抢焦点失败。
- 设置：可见、非 cloaked、outer 876×679 / client 860×640（默认尺寸未被保存几何逻辑缩小）；7 页全部截图；热键编辑；关于页底部；实时切换浅色/紫色/紧凑密度；紧凑密度下剪贴板 client 仍 440×560、预览 292×328、启动器宽 640；最小 outer 736×579 / client 720×540 页面可用。
- 剪贴板 Esc 隐藏后重新打开成功，client 仍 440×560（验证 `set_client_rect_topmost` 修复）。
- 优雅退出：`WM_CLOSE` 后 6 秒内退出，`EXIT_CODE=0`，日志含 `GPUI stop completed`，无 `GPUI did not stop within`。

> 说明：此前一次运行（03:00）因见证窗口抢前台失败出现 2 条 FAIL，属于验收脚本自身时序问题；已用 `VisForceFg`（ALT 模拟输入 + `SetForegroundWindow`）与见证窗口自强制修复，并在最终运行中 `fg=True` 通过。

## 4. 混合 DPI 实测（真实显示，125% 与 150%）

方法：用 `DisplayConfigSetDeviceInfo`（`DISPLAYCONFIG_SOURCE_DPI_SCALE_SET`，见 `DisplayDpiHelper.ps1`）把 `\\.\DISPLAY1`（2560×1440）临时切到 125%（DPI 120）和 150%（DPI 144），用 per-monitor-v2 aware 的 `dpi-acceptance.ps1` 启动 `staging-final` 隔离实例，测量所有窗口，再恢复 100%。

| 项 | 125%（DPI 120） | 150%（DPI 144） |
| --- | --- | --- |
| 显示器 | 2560×1440，work 2560×1370 | 2560×1440，work 2560×1370（物理） |
| 启动器 | outer 800×203，left 880（居中），DPI 120 | outer 960×243，left 800（居中），DPI 144 |
| 剪贴板主窗 client | **550×700**（440×560 × 1.25），DPI 120 | **660×840**（440×560 × 1.5），DPI 144 |
| 预览 client | **365×225**（292×180 × 1.25），与主窗 client 不重叠 | **438×270**（292×180 × 1.5），与主窗 client 不重叠 |
| 设置保存几何（配置 `ui.settingsWindow` = 120,60 876×679 @dpi 96） | **150,75 1095×849**，DPI 120，完全在工作区内 | **180,90 1314×1019**，DPI 144，完全在工作区内 |
| 设置最小尺寸（拖到 400×300） | client 夹紧到 **900×675**（720×540 × 1.25） | client 夹紧到 **1080×810**（720×540 × 1.5） |
| 退出 | `EXIT_CODE=0`，`GPUI stop completed`，无超时 | 同左 |

证据：`gpui-final-acceptance\dpi-125\dpi-evidence.txt`（`FAILURE_COUNT=0`，6 张截图）与 `gpui-final-acceptance\dpi-150\dpi-evidence.txt`（`FAILURE_COUNT=0`，6 张截图）。

恢复状态：`DisplayDpiHelper.ps1 -Action Set -Device \\.\DISPLAY1 -Percent 100` → `curRel=0 current=100%`；PMv2 进程读取 `DPI_AT_CENTER=96`，`Screen` 2560×1440 work 2560×1384。

## 5. 多显示器拓扑（NOT RUN）与已做的替代验证

**未在真实双显示器拓扑上实测**：本机只有一块物理显示器（2560×1440）。

- GameViewer 虚拟显示适配器（`ROOT\DISPLAY\0000`，接口 `{c5710012-f569-4079-8414-564ab6328347}`）存在，但直接 `DeviceIoControl` `PLUG_IN (0x0030C004)` 对 `ConnectorIndex 0..9`、`MonitorEDID 0..1`、零/随机/设备 GUID 的 24 字节 `CtlPlugIn` 均返回 `ERROR_INVALID_PARAMETER (0x57)`；输入缓冲 <24 字节返回 `0x7A`，说明结构长度正确但驱动侧拒绝创建（`UPDATE_MONITOR_MODE`/`PLUG_OUT` 返回 `0x02`，无已插显示器）。未改动 PnP/服务状态。
- ToDesk 虚拟显示适配器（`ROOT\DISPLAY\0001`）在测试开始时为启用状态、`ToDesk_Service` 为 Stopped/Manual；未启动该服务，也未读取 `D:\app\ToDesk\config.ini`。测试结束已将其禁用恢复原状（`Disable-PnpDevice`）。
- 因此“第二显示器（非零原点）上的真实窗口坐标/预览侧向选择”记为 **NOT RUN**。

替代覆盖：

- 单显示器 125%/150% 实测已覆盖所有 DPI 换算路径（启动器几何、剪贴板/预览 client 尺寸、设置保存几何缩放与夹紧），见 §4。
- 非零原点定位公式由单测覆盖：`window_shell::tests::placement_scales_offsets_from_nonzero_secondary_monitor_origins`（右副屏 `left=1920` 与左副屏 `left=-1920`，保存 DPI 96 → 当前 DPI 144）、`placement_restores_dpi_scaled_bounds`、`placement_clamps_size_and_position_to_work_area`；预览放置由 `clipboard_model` 的 `preview_placement` 单测覆盖。

## 6. 生产部署（2026-12-25 03:05，已获用户明确授权）

脚本：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-final.ps1`；日志：`gpui-final-acceptance\deploy-final.log`。

| 项 | 证据 |
| --- | --- |
| 旧部署备份 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-final-20261225-030506\deploy_dist`，52 文件，逐文件 SHA-256 差异 0 |
| 停止旧实例 | 旧 PID 18444 收到 `WM_CLOSE`，3 秒内退出；日志 `GPUI stop completed in 0ms`、`GPUI runtime stopped` |
| 更新文件 | 仅 6 个二进制：`Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe`、`plugins\Plugin_Capture.dll`、`plugins\Plugin_Search.dll`、`plugins\Plugin_DialogEnhancer.dll`；部署后 SHA-256 与最终构建逐项一致（见 §2） |
| 部署包 | `deploy_dist` 仍为 **52 个文件**（部署前后计数一致） |
| 启动方式 | 计划任务 `\Tools3000\Autorun for Admin`（`Tools3000.exe --silent`），任务状态 Running |
| 新实例 | **PID 6824**，命令行 `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`，存活 |
| 启动日志 | `Tools3000 process identity: pid=6824`；3 个插件加载成功；`GPUI ready: capabilities=0x7` |
| 真实配置 | `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` 部署前后 SHA-256 均为 `CA237B9044D7FDF8248E05DF7F35A2E95AB472EB95C93BA8D16F6411F6AB105E`（未变化） |
| 打包冒烟 | `pwsh scripts\verify-packaged-smoke.ps1 -BinDirectory deploy_dist` → `[SMOKE] [OK] 最终打包成品实机冒烟 100% 通过 (冷启动存活 + DEMAND_START 守护 + 干净回收, 耗时 6.74s)`，`EXIT=0`；日志 `gpui-final-acceptance\verify-packaged-smoke-final.log` |

回退：如需回退，优雅停止 PID 6824 后把 `deploy-backups\v2-final-20261225-030506\deploy_dist` 覆盖回 `deploy_dist`，再用计划任务以 `--silent` 启动。

## 7. 已知限制与未验证项

- **浅色主题原生标题栏**：本机系统应用模式为深色时，`DWMWA_USE_IMMERSIVE_DARK_MODE` 能正确从 1 切到 0（`DwmGetWindowAttribute` 可读到），但 DWM 仍把标题栏画成深色（22,22,23）。用普通 WinForms 窗体做对照实验（设置属性 20=1、35=0x00FAF6F4、36=0x00201814）同样保持深色，属于本机 Windows 11 25H2 Build 26200 的 DWM 行为而非 GPUI 特有；无效的 caption-color 实验代码已回退。浅色内容区、卡片、强调色、紧凑密度与 DWM 暗色标志切换本身已实测。
- **真实双显示器（非零原点）**：NOT RUN（见 §5）。
- **生产实例（PID 6824，`--silent`）**：未人工逐项操作其窗口；窗口交互证据来自隔离 sandbox 的 `staging-final`（与部署二进制 SHA-256 相同）。
- **端到端未验证**：真实 IME 组合输入、全局热键/托盘端到端点击、真实 OCR 语言包、导出/导入原生对话框、真实截图/长截图/贴图保存、多显示器预览侧向选择。
- **未运行**：GitHub Actions（仓库未触发 checks；本地测试、构建、可见走查、DPI 实测与打包冒烟为证据）。
