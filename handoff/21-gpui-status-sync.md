# GPUI 状态快照（2026-12-22）

> 集成分支：`integration/gpui`
>
> 远端基线：`a16463fbfa23c09836f61665ecfe68c95f8bb4b8`（PR #46）
>
> 生产进程：PID **25528**，`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`，仍是 2026-12-21 20:22:46 启动的 Win32 部署实例。

## 合并状态

PR #1–#46 中除 #22 外均已合并。当前 OPEN 的只有：

| PR | 分支 | 范围 | 状态 / 边界 |
| --- | --- | --- | --- |
| #22 | `docs/gpui-status-sync` | 状态与 PR 流程文档 | OPEN / 文档自身 / 未合并 |

## 已合并能力（#21–#46）

| 范围 | PR | 当前能力 |
| --- | --- | --- |
| 剪贴板窗口 | #21 | 440×560、外侧预览、列表/筛选/粘贴/菜单与 capability bit 1 |
| 宿主适配 | #23 | `--gpui=win32\|auto\|gpui`、三窗路由、strict/fallback、生命周期与停止等待 |
| 基线/部署准备 | #24 | GPUI 基线核对、部署策略与准备脚本；不代表生产部署已执行 |
| 隔离验收脚本 | #25 | 隔离数据根、staging、进程/窗口/模块/日志断言 |
| 视觉/交互审计 | #26 | 三窗静态审计与后续实窗清单，原始动态项仍为 NOT RUN |
| 设置保存正确性 | #27 | 检查宿主响应状态、失败重读/重同步，不把失败保存显示为成功 |
| CMake 链接 CI | #28 | staticlib 链接 fixture、mixed-toolchain 反例与重复符号守卫 |
| 启动器修正 | #29、#37 | 查询/输入状态 polish，输入绘制移到 paint phase |
| 剪贴板 polish | #30 | 输入与窗口视觉修正 |
| 设置交互/几何 | #31、#38 | 设置交互 polish、DPI-aware 几何恢复/持久化与 work area 夹紧 |
| Host smoke | #32、#33 | 假宿主三窗真实 GPUI 冒烟与隔离验收记录 |
| 测试基线 | #34、#40 | Core 单测对齐原生 GPUI 基线，修复 WebView 移除后的原生 UI 测试 |
| Win32 滚动 | #35 | 保留回退路径的启动器结果滚动 |
| 图片预览 | #36、#43 | 安全 `imagePath` 注入与图片预览/打开所在位置；#38 曾误回退，#43 恢复 |
| 隔离验收补跑 | #39 | 53 文件 staging，5/5 退出码 0，无浏览器模块；可见窗口仍 NOT RUN |
| 验收脚本硬化 | #41 | host-smoke 单窗口参数、严重日志断言、`-ShowLauncher` |
| 字体回退 | #42 | 三窗实际应用 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI，Consolas 也有 CJK 回退 |
| Shutdown 修复 | #44 | 无窗口 runtime 通过 `PostThreadMessageW(WM_QUIT)` 唤醒，stop 0 ms |
| Strict 启动竞态 | #45 | `--show-search` 在 runtime ready 前排队，`onReady` 后显示启动器 |
| 启动器图标 | #46 | 优先加载本地图片 `icon_path`；EXE/LNK/无效路径仍回退字形占位；123 lib 测试通过 |

更早的 #1–#20 已提供 launcher backend、runtime/C ABI、shared shell、主题/模型、启动器/设置窗口和 CMake target，本文不再重复展开。

## 当前实现与能力边界

| 项目 | 当前状态 |
| --- | --- |
| 三窗 capability | launcher bit 0、clipboard bit 1、settings bit 2 均已启用，汇总为 `0b111` |
| 宿主路由 | #23 已接入 `main.cpp` 与 `GpuiHostAdapter`；支持 Win32/auto/strict GPUI、fallback、ready/fatal/stopped 与停止等待 |
| CMake | #19/#28 已提供可选 `TOOLS3000_ENABLE_GPUI` target 和链接 CI；#43/#44 已执行 ON Release 构建 |
| 隔离宿主 | #32/#33/#39/#41 已提供 host-smoke 与隔离验收；#44 后无窗口停止耗时为 0 ms |
| 生产部署 | PID 25528 仍是旧 Win32 二进制，未切换为当前 GPUI 集成构建 |
| 动态验收 | 真实可见设置/剪贴板交互、IME、多 DPI、粘贴/托盘/热键端到端仍未完成 |

## 已验证证据

- **#39 隔离验收补跑**：staging 53 个文件（32 个 vcpkg DLL + 5 个可再分发 DLL），5/5 命令退出码 0；无 WebView2/msedge/EmbeddedBrowser。当时 5/5 无可见窗口，且 `01-gpui-silent` 出现 `GPUI did not stop within 3000ms: -9`，因此可见 UI 仍记 NOT RUN。
- **#41 脚本硬化**：修复 host-smoke 单窗口参数；严重日志断言加入 `GPUI did not stop within`；新增 `-ShowLauncher`，追加 `--show-search` 且禁止与 `-Silent` 组合。
- **#42 字体**：`FontFallbacks` 已实际应用，顺序为 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI；Consolas 同样挂 CJK 回退；119 个 lib 测试。
- **#43 恢复与夹紧**：恢复被 #38 误回退的剪贴板 `imagePath` 安全注入；修复设置窗窄工作区 clamp panic；118 个 lib 测试 + CMake ON Release 构建。
- **#44 shutdown**：修复无窗口 runtime shutdown 唤醒；119 个 lib 测试 + 17 个 host smoke + ON 构建 + 隔离验收通过，stop 0 ms。
- **#45 strict 启动竞态**：strict GPUI 下 `--show-search` 在 runtime ready 前不再丢弃，而是排队；`onReady` 后显示可见 `Zed::Window`。本地隔离验收 `--gpui=gpui --show-search` 为 `EXIT=0`，`--gpui=gpui --silent` 无可见日常窗口且 `EXIT=0`，无 strict-mode launcher 错误。
- **#46 启动器图标**：优先使用 `row.icon_path` 的本地图片；仅接受绝对磁盘路径、支持的图片扩展名和已存在的常规文件，拒绝相对路径、UNC、目录、缺失文件及 EXE/LNK。加载中/解码失败仍显示字形占位；123 个 lib 测试通过，真实渲染与多 DPI 仍待实窗验收。

## 生产与数据基线

- PID 25528 仍运行 `D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`，是 Win32 部署实例。
- `deploy_dist` 当前共 **50 个文件**；仍有 3 个舍去残留：`Plugin_Keycast.dll`、`Plugin_Keycast.plugin.json`、`Tools3000_WindowKit.exe`。部署前清理，当前禁止修改 `deploy_dist`。
- 真实配置 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` 与 `.bak` 于 **2026-12-22 01:34:46** 由生产 PID 25528 更新检查自行写入；两者 SHA-256 均为 `3494DC60AC3020CAFC5ED78641730DE75924675B86FB9F0887617D9904E012D8`。测试实例未修改真实配置，不要回滚。

## 仍 NOT RUN

- 真实可见设置窗与剪贴板窗的完整交互、保存失败路径和关闭/退出行为。
- 三窗 IME、中文/emoji 组合输入、caret/选区/marked text 的真实输入验收。
- 96/150/200% 与混合 DPI、多显示器、窄工作区和睡眠唤醒。
- 真实粘贴、纯文本粘贴、钉住/删除、右键菜单、托盘与全局热键端到端。
- 完整生产部署、签名、SBOM/第三方声明与部署包残留清理。

## 风险

| 风险 | 当前事实 | 处理边界 |
| --- | --- | --- |
| 生产实例未切换 | PID 25528 仍是旧 Win32 部署 | 不停止、不复用生产实例做 GPUI 动态验收 |
| 部署残留 | `deploy_dist` 仍有 Keycast/WindowKit 三个文件 | 部署前按 allowlist 清理并复扫；当前禁止修改 |
| 真实配置 | 生产进程自行写入，哈希已变化 | 不回滚、不重写；测试继续使用隔离数据根 |
| 动态验收缺口 | 可见设置/剪贴板、IME、多 DPI、粘贴/托盘/热键未跑 | 保持 NOT RUN，不用脚本 PASS 替代真实交互 |
| Accent 对比度 | `#0A84FF` 对 `#242428` 约 4.24，低于普通文本 AA 4.5 | 不擅自改色；如需 AA 单独决策 |
| vendor / offline | vendor 与 `.cargo/config.toml` 不提交，CI 联网拉锁定依赖 | 固定 nightly、lock 与两个 rustflags |

详见 [13-gpui-migration.md](13-gpui-migration.md)、[18-gpui-host-integration.md](18-gpui-host-integration.md)、[23-gpui-visual-audit.md](23-gpui-visual-audit.md) 与 [PR_WORKFLOW.md](PR_WORKFLOW.md)。
