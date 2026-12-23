# GPUI 迁移第一波：舍去功能守卫与清理边界

写于 2026-12-21（UTC+8）。本文件是只读盘点结果；本轮没有修改源码、用户配置或 `deploy_dist`，没有启动/停止 Tools3000，没有执行构建、部署或提交。

> 2026-12-23 部署更新：当前生产为 GPUI v2 PID **26952**，`deploy_dist` 共 52 文件，仅 Capture / Search / DialogEnhancer 3 个插件，已无 `Plugin_Keycast.dll` / `Plugin_Keycast.plugin.json` / `Tools3000_WindowKit.exe` 残留。下面的 2026-12-21 清单保留为当时只读快照与守卫依据；插件页/开关只允许保留列表，不得重新暴露舍去项。

## 1. 结论与证据口径

1. **当前阶段是“从 GPUI 迁移范围舍去”，不是“从产品源码删除”。** 舍去模块不新增 GPUI 窗口、设置页、托盘项、插件开关或 C ABI；现有 C++/Rust 源码与测试继续保留，Win32 构建继续可编。依据：`handoff/14-gpui-scope.md:38-59`。
2. **当前配置确实全部关闭，但“配置为 false”不等于“不会被重新开启”。** 除手势外，本文件列出的大多数模块没有迁移级硬拒绝；Keycast 的部署 DLL 仍在，且通用插件 IPC 可以热加载。WindowKit 的特定动作甚至会主动把总开关改回 `true`。
3. **手势/热角是目前唯一在加载与运行期都有硬守卫的舍去项。** 其他模块主要依赖配置默认值、二进制是否存在、旧窗口空壳或调用方自律。
4. **GPUI 自有源码目前没有舍去功能入口。** 对 `src/ui_gpui/src` 与 `src/ui_gpui/Cargo.toml` 搜索 `gesture|hotcorner|keycast|quicklook|quick_look|text_expander|keyboard_remapper|window_manager|windowkit|file_locksmith|picasa|remote_boost|feedback|update/channel|api.tools3000|github`，结果为 `NO_MATCH_IN_GPUI_OWN_SOURCE`；当前 C ABI 只有启动/切换空函数（`src/ui_gpui/src/lib.rs:7-23`）。这并不保证后续实现不会误加入口，因此仍需下述检查清单。

### 1.1 本次只读快照

- 用户配置：`C:\Users\Admin\AppData\Local\Tools3000\config\config.json`，读取时大小 11478 字节，修改时间 2026-12-21 22:11:35。
- 配置 SHA256：`D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9`。本文不摘录配置中的令牌值。
- 下文 `config.json:Lx-Ly` 均指上述用户配置文件；它不是仓库内文件。
- `deploy_dist/plugins` 只有 Capture、DialogEnhancer、Keycast、Search 四组 DLL + manifest；没有 Gesture DLL。
- `deploy_dist` 根目录仍有 `Tools3000_WindowKit.exe`（10540544 字节，2026-12-06 20:25:53，SHA256 `2C41277DA478C81372E50335514044E2A03923481F8668D9825943A1CDFE1C54`）。**“舍去 WindowKit”不能推导为“部署目录已移除 WindowKit”。**
- `deploy_dist/plugins/Plugin_Keycast.dll` 仍在（208384 字节，2026-12-21 20:12:58，SHA256 `70A9DC00EA6F7C87BA10B368B95BFD855F1485F2F77ACDDA6D2070D9A2AC98B4`）。
- PID 25528 仍存在，路径为 `deploy_dist\Tools3000.exe`，启动时间 2026-12-21 20:22:46；未执行停止操作。提升进程的模块枚举未取得可用于本文的完整模块清单，因此“当前进程实际加载了哪些模块”沿用交接基线，不把本次枚举空结果解释成“没有加载”。

### 1.2 可复现的只读核对命令

```powershell
# 配置值（输出仅限非敏感开关）
$j = Get-Content -LiteralPath 'C:\Users\Admin\AppData\Local\Tools3000\config\config.json' -Raw | ConvertFrom-Json
$j.plugins.PSObject.Properties | Sort-Object Name | ForEach-Object {
    '/plugins/{0}/enabled = {1}' -f $_.Name, $_.Value.enabled
}
Get-FileHash -LiteralPath 'C:\Users\Admin\AppData\Local\Tools3000\config\config.json' -Algorithm SHA256

# 部署产物与 GPUI 自有源码（排除 vendor/target）
Get-ChildItem deploy_dist/plugins -File | Select-Object Name,Length,LastWriteTime
rg -n -i 'gesture|hotcorner|keycast|quicklook|quick_look|text_expander|keyboard_remapper|window_manager|windowkit|file_locksmith|picasa|remote_boost|feedback|update/channel|api\.tools3000|github' src/ui_gpui/src src/ui_gpui/Cargo.toml

# 外部入口现状，只查询，不写入注册表
Test-Path -LiteralPath 'Registry::HKEY_CURRENT_USER\Software\Classes\*\shell\Tools3000.FileLocksmith'
Test-Path -LiteralPath 'Registry::HKEY_CURRENT_USER\Software\Classes\Directory\shell\Tools3000.FileLocksmith'
Test-Path -LiteralPath 'Registry::HKEY_CURRENT_USER\Software\Tools3000\PicasaViewer\Capabilities\FileAssociations'
```

本次结果：三个注册表路径均为 `False`。这只能证明本次快照，不应被 GPUI 设置页或同步逻辑重新创建。

## 2. 舍去功能逐项清单

风险等级用于排序后续守卫工作：**高** = 可直接开启实际功能或外部提交；**中** = 可改变配置/系统入口，但当前还受二进制缺失或旧窗口空壳限制。等级不是当前已发生的故障。

| 功能 | 当前配置状态 | 加载/部署守卫与真实效果 | 可能被误开启的入口 | 风险 |
| --- | --- | --- | --- | --- |
| 鼠标手势 / 热角 gesture / hotcorner | `/gesture/enabled=false`、`/gesture/paused=false`、`/plugins/gesture/enabled=false`（`config.json:315-323,383-385`） | `PluginManager` 对该 ID 无条件返回 false，即使配置改成 true（`src/core/plugin/PluginManager.cpp:89-93`）；启动归一化强制写回三个 false（同文件 `187-193`）；`setPluginEnabled(..., true)` 明确拒绝（`657-662`）；当前 `deploy_dist/plugins` 无 Gesture DLL | 旧热角 IPC 只由 Gesture 插件注册（`src/gesture/PluginEntry.cpp:823-861`），插件不加载就没有这些 handler；托盘仍有暂停事件订阅/回调残留（`src/tray/TrayIcon.cpp:267-271`，`src/main.cpp:1287`），但当前原生菜单没有“暂停手势”项；**重新构建可能把 Gesture 复制回来**（`CMakeLists.txt:600-607,1037`） | 当前低；部署回退风险高 |
| Keycast 按键显示 | `/general/keycastEnabled=false`、`/keycast/enabled=false`、`/plugins/keycast/enabled=false`（`config.json:309,339-345,389-391`） | 仅配置守卫，默认值还是 true（`PluginManager.cpp:67-71`）；`deploy_dist/plugins` **仍有** `Plugin_Keycast.dll`，manifest id 为 `keycast`、权限含 global-input-hook/overlay-window（`deploy_dist/plugins/Plugin_Keycast.plugin.json:4-11`）；插件初始化会创建 Overlay 并注册键盘回调（`src/keycast/PluginEntry.cpp:65-77`） | `plugins.setEnabled(id=keycast, enabled=true)` 同步三处配置后调用通用热加载（`src/core/ipc/MessageBridge.cpp:2674-2696`）；`PluginManager::setPluginEnabled` 会加载并初始化 DLL（`PluginManager.cpp:693-729`）；插件内 `keycast.updateSettings` 也可改 enabled（`src/keycast/PluginEntry.cpp:169-178`） | **高** |
| QuickLook 预览 | `/quicklook/enabled=false`、`/plugins/quick_look/enabled=false`（`config.json:395-397,417-419`） | 无 QuickLook DLL；旧 `QuickLookWindow` 已为空壳，`show/previewFile` 为空、`isVisible` 恒 false（`src/ui/QuickLookWindow.cpp:10-23`）；旧 `SearchWindow::triggerQuickLookForSelection` 也是空函数（`src/ui/SearchWindow.cpp:35-37`） | `plugins.setEnabled` 的 quick_look/quicklook 分支会把配置改成 true 并发状态事件（`MessageBridge.cpp:2539-2546`）；当前没有实际窗口复活，但会污染“已舍去”的配置事实，并为未来恢复留后门 | 中 |
| Text Expander 文本扩展 | `/plugins/text_expander/enabled=false`、`/textExpander/enabled=false`（`config.json:410-412,448-453`） | 不是 DLL 插件，而是宿主内管理器和 Rust 能力；启动时无条件 `initialize()`（`src/main.cpp:3490-3493`）；关闭时不启动工作线程（`src/text_expander/TextExpanderManager.cpp:324-346`）。**两个 enabled 键都缺失时默认 true**（同文件 `710-718`），所以“缺键”在这里代表开启而非关闭 | `plugins.setEnabled` 可同步配置并调用 `textExpander.updateSettings`（`MessageBridge.cpp:2549-2559`）；宿主还直接注册 get/update、规则增删、导入导出等 handler（`src/main.cpp:3496-3521`） | **高** |
| Keyboard Remapper 键盘重映射 | `/plugins/keyboard_remapper/enabled=false`、`/keyboardRemapper/enabled=false`（`config.json:336-338,386-388`） | 宿主内 Rust 能力，启动时无条件初始化（`src/main.cpp:3524-3527`）；关闭且无引擎时短路，不建规则引擎（`src/keyboard_remapper/KeyboardRemapper.cpp:741-749`） | `plugins.setEnabled` 可直接开启（`MessageBridge.cpp:2575-2585`）；`keyboardRemapper.updateSettings/applyPreset` 等直接 handler 仍注册（`src/main.cpp:3528-3545`） | 中 |
| Window Manager / WindowKit（SnapZones、Workspaces、Quick Switch 等） | `/plugins/window_manager/enabled=false`、`/windowManager/enabled=false`（`config.json:413-415,474-476`） | 独立 EXE，**仍部署在 `deploy_dist/Tools3000_WindowKit.exe`**；控制器启动时读配置并协调进程（`src/core/ipc/WindowKitController.cpp:1656-1672`），当前总开关 false；`setMasterEnabled(true)` 只校验 EXE 是否存在（同文件 `1744-1754`） | **`execAction(open_workspace_hub / launch_workspace_item)` 会在总开关或 workspaces 关闭时自动写回 true 并启动进程**（`WindowKitController.cpp:1817-1828`）；`windowManager.updateSettings/execAction` IPC 可直接调用（`src/main.cpp:3553-3574`）；`--launch-workspace` 及注册窗口消息路径也存在（`src/main.cpp:927-933,1091-1101`） | **高** |
| File Locksmith 文件占用解锁 | `/plugins/file_locksmith/enabled=false`、`/general/shellMenuLocksmithEnabled=false`（`config.json:310,380-382`） | 无独立 DLL/EXE，当前两个 Explorer 右键注册表键均不存在；宿主仍有 `system.openFileLocksmith` 直接拉起解锁窗口的 handler（`src/main.cpp:1812-1819`） | `plugins.setEnabled` 或 `system.updateShellMenuConfig` 可写配置并注册 HKCU 右键菜单（`MessageBridge.cpp:2600-2624`；`src/main.cpp:1830-1852`）；注册表路径见 `src/core/utils/FileLocksmithEngine.cpp:443-444` | 中 |
| Picasa Viewer 独立图片查看器 | `/plugins/picasa_viewer/enabled=false`、顶层 `/picasa_viewer/enabled=false`（`config.json:363-365,392-394`） | `deploy_dist` 无 `Tools3000_Picasa_Viewer.exe`，Picasa 文件关联注册表键不存在；启动代码还会检查安装器初始 patch，若其中 enabled 为 true 就尝试关联图片格式并启动 viewer（`src/main.cpp:834-877`） | `plugins.setEnabled(picasa_viewer/picasaviewer)` 调用启用状态应用（`MessageBridge.cpp:2627-2639`）；安装器初始配置是另一个可能重新打开的入口。二进制安全检查只能挡住“不存在”，不是范围守卫（`src/core/ipc/MessageBridge.cpp:1743-1747`） | 中 |
| Remote Boost / remote 远程协助增强 | `/plugins/remote/enabled=false`、`/plugins/remote_boost/enabled=false`、`/remote_boost/enabled=false`（`config.json:398-403,429-431`） | 宿主内引擎，启动时无条件初始化并安装前台事件 hook（`src/main.cpp:2638-2645`；`src/core/remote/RemoteMasterEngine.cpp:152-171`）；关闭时键盘处理短路（`RemoteMasterEngine.cpp:1076-1077`）。引擎本身不是“零初始化” | `plugins.setEnabled(remote/remote_boost)` 可直接打开（`MessageBridge.cpp:2588-2597`）；`remote.updateSettings` 可直接设置 enabled（`src/main.cpp:2668-2691`）；配置读取还会兼容旧 `/remote/targetClasses`（`RemoteMasterEngine.cpp:371-387`） | 中 |
| 问题反馈 feedback | **没有** feedback enabled 配置键；当前设置/托盘没有反馈入口 | 宿主无条件注册 `feedback.preview`、读取剪贴板图片、`feedback.submit`、打开 bundle 等 handler（`src/main.cpp:1870-1944`）；没有“功能关闭”短路。`MessageBridge` 还为 feedback.submit/preview 单独放大消息上限（`src/core/ipc/MessageBridge.cpp:70-73`） | 任意能访问宿主 IPC 的旧页面/桥接调用仍可提交或生成带环境、日志的 GitHub issue 数据（`src/main.cpp:1882-1895,1909-1934`）。**没有 UI 入口不等于 handler 不存在** | **高** |
| 在线更新网关 / GitHub 默认更新检查 | `/update/channel` **缺省**（`config.json:463-473`），代码默认 `local` | `UpdateChecker` 在非 upstream 时只读 exe 旁 `update.json` 或数据目录 `updates/manifest.json`，不访问网关/GitHub（`src/core/update/UpdateChecker.cpp:2537-2565`）；本次两个本地 manifest 均不存在。启动与周期定时器仍会调用检查（`src/main.cpp:3998-4004,4276-4286`） | 若后续设置页增加 channel 下拉框、默认值写成 upstream，或 GPUI 配置桥补写 `/update/channel=upstream`，会恢复 `api.tools3000.org` 网关及 GitHub 路径（`UpdateChecker.cpp:2539-2542`）。托盘仍有更新徽标/tooltip 机制（`src/tray/TrayIcon.cpp:281-285,367-387`） | 中 |

## 3. 当前守卫的缺口（实现前必须知道）

### 3.1 只有手势是真正的“拒绝开启”

`PluginManager::configuredEnabled` 对手势无条件 false，`setPluginEnabled` 也对手势 enabled=true 返回错误（`src/core/plugin/PluginManager.cpp:89-93,657-662`）。这套组合同时覆盖“配置被手改”和“IPC 想热加载”。

其余舍去插件没有同样的 denylist：

- Keycast 缺配置时默认 true（`PluginManager.cpp:67-71`）。
- Text Expander 缺配置时默认 true（`src/text_expander/TextExpanderManager.cpp:710-718`）。
- QuickLook、WindowKit、Keyboard Remapper、Remote、File Locksmith、Picasa 多数默认 false，但 IPC 能显式开启。
- `plugins.getAll` 会把 QuickLook、WindowKit、Keyboard Remapper 等内置模块描述成可配置插件返回（`src/core/ipc/MessageBridge.cpp:2440-2485`）。GPUI 插件页若直接消费这份列表，就会把已舍去模块变成可见开关。

### 3.2 通用 `plugins.setEnabled` 不是安全边界

该 handler 只校验 id/enabled 参数类型（`src/core/ipc/MessageBridge.cpp:2511-2517`），随后按 id 执行不同分支；最终还有通用 `PluginManager::setPluginEnabled` 路径（`2769-2778`）。因此不能只在 GPUI 页面隐藏按钮，还必须阻止桥接层和加载层重新开启。

### 3.3 部署层当前并未完整执行范围决定

- 当前 `deploy_dist/plugins` 无 Gesture，但 CMake 仍把 `Plugin_Gesture` 列为 `Tools3000` 依赖并复制 DLL/manifest（`CMakeLists.txt:600-607`），安装规则也包含它（`1037`）。只重新构建就可能让“已移除”的手势 DLL 回来；加载层硬守卫仍能挡住它，但部署事实会再次漂移。
- CMake 同样复制 Keycast（`CMakeLists.txt:613-615`），而当前部署目录已经有它。
- `deploy.ps1` 明确构建并复制 `Tools3000_WindowKit.exe`（`deploy.ps1:460-468,678-684,880-883`）。所以部署脚本目前不是“舍去功能 allowlist”。

这些是后续部署/构建整改项，**本轮不修改 CMake、脚本或 deploy_dist**。

### 3.4 现有 Win32 设置页与托盘没有可见的舍去入口，但不能据此信任旧桥

- 原生设置只有常规/剪贴板/搜索/截图四页（`src/ui/SettingsWindow.cpp:600-604`）；提示文字明确说窗口管理、插件开关尚未放到本页，手势不会加载（`729-731`）。
- 当前原生托盘菜单只列设置、截图、录屏、贴图、搜索、历史剪贴板、管理员重启、退出（`src/tray/TrayIcon.cpp:1013-1113`），没有手势、Keycast、QuickLook、反馈等入口。
- 旧 `TrayWindow` 已不是实际 WebView 菜单，但 `show()` 仍会设置 visible 状态（`src/ui/TrayWindow.cpp:12-16`）。GPUI 不应重新创建这条菜单窗口路径。

## 4. GPUI 实现与设置页/托盘/插件页的防误开启检查清单

以下均为后续实现约束；本轮没有执行这些代码改动。

### 4.1 单一事实源与 fail-closed

- [ ] 在宿主/GPUI 桥接边界建立同一份规范化 denylist，至少包含：`gesture`、`hotcorner`、`keycast`、`quicklook`/`quick_look`、`textexpander`/`text_expander`、`keyboardremapper`/`keyboard_remapper`、`windowmanager`/`window_manager`/`windowkit`、`filelocksmith`/`file_locksmith`、`picasaviewer`/`picasa_viewer`、`remote`/`remote_boost`、`feedback`。
- [ ] 所有开启类入口先规范化 id，再查 denylist；拒绝时返回明确错误，**不得只返回成功但不加载**，也不得顺带写配置。
- [ ] 对舍去项统一执行“配置值不构成授权”：即使旧配置被改成 true 或键缺失，也不加载、不启动进程、不注册 hook、不创建窗口。
- [ ] GPUI 不导出上述模块的启动、toggle、show、enable、execAction、submit 类 C ABI；新增 ABI 必须与接口契约清单逐项对照。
- [ ] 不允许通过通用 `plugins.setEnabled`、通用 action dispatcher 或“未知 id 默认允许”绕过 denylist。

### 4.2 启动与运行时

- [ ] GPUI 宿主启动时不得调用 TextExpander、KeyboardRemapper、RemoteMasterEngine、WindowKitController、QuickLook、FileLocksmith、Picasa 的初始化/启动路径；也不得加载 Keycast/Gesture DLL。
- [ ] 对 WindowKit 的所有动作做入口拒绝，尤其是 `open_workspace_hub`、`launch_workspace_item`、`--launch-workspace` 和旧注册窗口消息；不能只检查总开关，因为现有动作会自行打开总开关（`src/core/ipc/WindowKitController.cpp:1817-1828`）。
- [ ] feedback 的 preview/submit/readClipboardImage/revealBundle/copyBundleFiles 等 IPC 全部不可从 GPUI 调用；不能只隐藏页面。
- [ ] 更新检查保持 `local`；GPUI 不提供 channel 选择器，不补写 `/update/channel`，不默认访问 GitHub/`api.tools3000.org`。只有用户显式设置 `upstream` 时才保留原宿主既有行为（`handoff/14-gpui-scope.md:36`）。
- [ ] 启动日志应能明确显示“舍去模块未初始化/未加载”；不得把“配置 false”写成“模块已硬禁用”。

### 4.3 设置页

- [ ] 只保留常规、剪贴板、搜索、截图核心页，以及范围决定允许的快捷键总表、粘贴队列、OCR/翻译、DialogEnhancer、Spotlight 等保留能力入口（`handoff/14-gpui-scope.md:25-36`）。
- [ ] 不增加手势/热角、Keycast、QuickLook、Text Expander、Keyboard Remapper、Window Manager、File Locksmith、Picasa、Remote、feedback 页面或开关。
- [ ] 设置页读取配置失败、键缺失或旧版本配置含 true 时，不显示可开启开关，也不自动“修复”用户配置。
- [ ] 写配置只走 `ConfigManager`/`MessageBridge` 的目标键；不得用 PowerShell `ConvertTo-Json` 重写整份 `config.json`（`handoff/14-gpui-scope.md:26`）。

### 4.4 托盘

- [ ] 托盘菜单采用保留能力 allowlist：设置、截图、录屏、贴图分组、搜索、历史剪贴板、管理员重启、退出（`handoff/14-gpui-scope.md:29-32`）。
- [ ] 不增加“暂停手势”、热角、Keycast、QuickLook、窗口管理、远程、反馈、在线更新入口。
- [ ] 不通过托盘更新徽标/tooltip 引导用户恢复网关更新；如保留徽标渲染代码，必须确认 local 检查不会产生外网入口。
- [ ] 托盘动作只能调用保留能力的精确命令，不得把菜单 id 直接透传给通用 action dispatcher。

### 4.5 插件页

- [ ] 本次 GPUI **不新增插件页**；若宿主已有插件页数据，也不得把 `plugins.getAll` 原样映射成开关列表（`handoff/14-gpui-scope.md:56-57`）。
- [ ] 如后续确需展示插件信息，先按 denylist 过滤，且舍去项只能只读标注“不随 GPUI 迁移”，不能显示启用按钮。
- [ ] Capture、DialogEnhancer、Search、Spotlight 等保留模块必须与舍去 denylist 分开表达，不能因为都叫“插件”而统一禁用。

### 4.6 构建、部署与验收

- [ ] 在重新构建/部署前先修正产物 allowlist，防止 CMake 自动复制 Gesture/Keycast 或 `deploy.ps1` 复制 WindowKit；不要等部署后再删文件。
- [ ] 部署目录检查：无 Gesture/Keycast 等舍去插件 DLL；不部署 Picasa/Remote/FileLocksmith 等独立程序；WindowKit 是否保留旧文件由单独的部署决策处理，但 GPUI 宿主不得启动它。
- [ ] 使用临时测试数据目录做负向测试，不修改真实用户配置；至少覆盖：旧配置 true、键缺失、IPC 直接 enable、WindowKit 工作区动作、feedback.submit、update channel 默认值。
- [ ] 验证运行中的当前生产 PID 26952 不被这些测试启动/停止；不为验收弹设置或启动第二个 Tools3000（`handoff/11-do-not.md:31-36,70-74`）。

## 5. 当前阶段的清理边界

### 5.1 明确不做

- 不删除 `src/gesture`、`src/keycast`、`src/text_expander`、`src/keyboard_remapper`、`src/window_kit`、`src/core/remote`、QuickLook、FileLocksmith、Picasa、feedback、UpdateChecker 等现有源码。
- 不删除对应单元测试、集成测试、视觉测试或 benchmark；现有测试明确引用手势、远程、Keycast、文本扩展、OCR、Spotlight 等（`CMakeLists.txt:833-843,892-907,943-956`）。
- 不改 CMake target、依赖、POST_BUILD 复制规则、安装规则或 `deploy.ps1` 来“提前清理”；这些文件仍决定 Win32 可运行产物（`CMakeLists.txt:593-615,1035-1038`）。
- 不删除/改名 `Tools3000_WindowKit.exe` 或其它现有部署文件，不清理 Explorer 注册表，不改用户配置。
- 不把 GPUI 尚未接入的热键改去调空 `t3k_gpui_*`；不先拆掉当前可用的 Win32 启动器、剪贴板和设置窗（`handoff/13-gpui-migration.md:130-137`）。

### 5.2 后续单独清理的前置条件

源码/测试/构建清理必须等 GPUI 切换完成并获得用户明确确认后另开任务（`handoff/14-gpui-scope.md:58-59`）。届时按“先确认引用与测试 → 保留回滚 → 改构建/部署 allowlist → 编译测试 → 再考虑删除源码”的顺序进行，不在本次守卫盘点中顺手执行。

## 6. 必须保留的 C++ 原生能力及与舍去功能的边界

“不迁移为 GPUI”不等于“删除”。以下能力继续使用现有 C++/Win32/Direct2D 实现和现有配置/热键，GPUI 只通过受控契约调用，不重写其窗口或内部引擎（`handoff/14-gpui-scope.md:33-36`）。

| 保留能力 | 当前状态与证据 | 边界说明 |
| --- | --- | --- |
| 截图、标注、长截图、录屏、贴图 | `/plugins/capture/enabled=true`（`config.json:367-369`）；部署 `Plugin_Capture.dll`；manifest capabilities 含 screenshot/annotation/scroll-capture/recording/recording-audio/pin（`deploy_dist/plugins/Plugin_Capture.plugin.json:10-11`）；卸载插件时会关闭 OCR/录制等资源（`src/capture/PluginEntry.cpp:3319-3374`） | 不因迁移删除 Capture 插件、OpenCV/FFmpeg 依赖、贴图窗口或录屏 UI；这些不是 GPUI 日常窗口重写对象 |
| OCR | Capture manifest 明确包含 ocr（`Plugin_Capture.plugin.json:10`）；OCR 初始化/识别代码在 `src/capture/PluginEntry.cpp:979,1041-1046,2478`；测试目标包含 live OCR（`CMakeLists.txt:943-956`） | OCR 模型、引擎、识别结果窗口和测试保留；不要把它误归入已删除的 QuickLook/图片查看器 |
| 翻译 | Alt+X 划词/剪贴板翻译继续注册（`src/main.cpp:1645-1681`）；Capture 内包含 `TranslationService`（`src/capture/PluginEntry.cpp:14,2151-2296`）；翻译热键属于 Capture 保留热键集合（`src/core/ipc/MessageBridge.cpp:2750-2766`） | 翻译服务、QuickTranslatePopupWindow、密钥配置与测试保留；不因“去掉旧 WebView”而删除翻译 |
| DialogEnhancer 文件对话框增强 | `/plugins/dialogenhancer/enabled=true`、`/plugins/dialog_enhancer/enabled=true`（`config.json:374-379`）；部署 `Plugin_DialogEnhancer.dll`；manifest capabilities 为 dialog-enhancer/path-memory/explorer-sync（`deploy_dist/plugins/Plugin_DialogEnhancer.plugin.json:13-14`） | 文件对话框增强、路径记忆、Explorer 同步保留；**File Locksmith 是另一条舍去分支**，不要按“文件对话框”关键词误删 |
| Spotlight | `/plugins/spotlight/enabled=true`、`/spotlight/enabled=true`（`config.json:407-409,444-447`）；宿主初始化、热键和配置路径在 `src/main.cpp:2347-2395`；现有测试见 `tests/unit/test_ui_lifecycle.inc:419-525` | Spotlight 的鼠标高亮/演示能力保留；不要把它和手势/热角混为一类 |
| 搜索与 Everything | `/plugins/search/enabled=true`、`/search/enabled=true`（`config.json:404-406,432-442`）；部署 `Plugin_Search.dll`；manifest 含 file-search/content-search/service-ipc（`deploy_dist/plugins/Plugin_Search.plugin.json:10-11`） | 文件/内容搜索仍由 Everything 承担；旧 `Tools3000_Service`/MFT 索引不接回 Alt+Space 日常搜索（`handoff/14-gpui-scope.md:17-19,35`） |
| 剪贴板 | `/plugins/clipboard/enabled=true`、`/clipboard/enabled=true`（`config.json:191-192,370-373`）；GPUI 迁移范围明确保留 440×560、外侧预览、单击粘贴等（`handoff/14-gpui-scope.md:21-24`） | 历史剪贴板与 Rust 存储内核保留；**剪贴板项的外侧小预览不是 QuickLook 复活** |

### 6.1 最容易误删的边界

- **Capture/OCR/翻译/贴图 ≠ Picasa Viewer。** 前者是当前启用且明确保留的原生能力，后者是舍去的独立图片查看器。
- **DialogEnhancer ≠ File Locksmith。** 前者保留，后者舍去。
- **Spotlight ≠ 鼠标手势/热角。** 前者保留，后者舍去。
- **剪贴板外侧预览 ≠ QuickLook。** 前者是保留功能的组成，后者已空壳且不迁移。
- **Everything 文件搜索 ≠ WindowKit。** 文件搜索保留，窗口管理套件舍去。
- **本地更新检查 ≠ 在线更新网关。** 本地清单路径可以保留，默认外网网关/GitHub 检查不得恢复。

## 7. 本轮未验证项

- 没有编译、运行测试或启动 GPUI；本文是源码/配置/部署的静态只读盘点。
- 没有验证提升进程的完整已加载模块列表；部署目录存在不等于当前进程已加载，部署目录缺失也不替代运行时检查。
- 没有修改配置、注册表、部署产物或进程，因此没有做“修改后是否仍安全”的动态回归。
- 没有检查未来 GPUI 实现；本文件检查清单必须在接口契约、宿主集成与最终验收阶段重新核对。
