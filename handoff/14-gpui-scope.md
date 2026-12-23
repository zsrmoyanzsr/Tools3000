# GPUI 迁移范围决定（2026-12-21 晚）

> 用户最新决定：完全改成 Rust + GPUI；现在没开的几个功能不再改造，先记下，然后从 GPUI 迁移范围舍去。
> 现状基线仍以 `01-current-state.md`、`02-requirements.md`、`11-do-not.md`、`13-gpui-migration.md` 为准。

## 1. 目标

- 日常界面最终全部使用 Rust + GPUI（`gpui 0.3.0` / `gpui_platform 0.3.0`，本仓库自己的实现，不搬上游 v1.7 的 GPUI 树）。
- 产品路径不恢复 WebView2、React `ui/`、`WebView2Loader`。
- 历史上在 GPUI 接上前保留 Win32；2026-12-23 GPUI v2 已部署，Win32 回退路径仍不要未经单独验证拆除。
- 当前生产 `D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent` 是 PID **26952**（GPUI v2）；不要为了看界面或核对而关闭，只有获授权的重新部署/回退才停。

## 2. 保留并迁移到 GPUI 的日常界面

1. **Alt+Space 启动器 / 搜索**
   - 应用搜索、frecency、书签（`bm:` / `b:`）、系统命令（`cmd:`）、拼音搜索、默认分类与失焦关闭。
   - 文件类查询（`file:` / `f:` / `folder:` / `content:` / 中文前缀 / `D:\` 路径）继续交给 Everything，不接回旧搜索服务。
   - Ctrl+Enter 打开 Everything；找不到 Everything 时不要先关闭搜索框。
   - 应用排序保留 `notepad--` / `notepad++` 的标点签名规则；默认隐藏卸载/帮助噪音，仅查询以 `卸载` / `uninstall` 开头时露出卸载项。
   - 新 GPUI 启动器要补上超过 8 条结果后的滚动（当前 Win32 版本最多 8 行）。
2. **Win+V 剪贴板**
   - 默认 440×560，窄单列，不再做宽双栏。
   - 预览窗必须位于剪贴板外侧（右缘 +8 dip，右侧放不下翻到左侧），不得遮挡列表；宽 292 dip，图片高 328 dip，其它 180 dip。
   - 保留单击粘贴（当前 `singleClickPaste: true`）、搜索、钉住、删除、右键菜单、纯文本粘贴、打开所在位置等现有行为。
3. **设置**
   - 核心四页：常规 / 剪贴板 / 搜索 / 截图；通过 `ConfigManager` / `MessageBridge` 读写配置，禁止用 PowerShell `ConvertTo-Json` 重写整份 `config.json`。
   - 关闭设置只隐藏，进程继续运行；托盘或设置页「退出 Tools3000」才正常退出。
   - 新 GPUI 设置窗可按现有约束补齐快捷键总表、粘贴队列等与保留功能直接相关的项目；不要为已舍去模块添加页面或开关。
4. **托盘、启动、退出**
   - 开机与 `--silent` 不弹设置；托盘图标显示在通知区溢出区（`IsPromoted = 0`）。
   - 托盘菜单可继续使用原生菜单；菜单项仅保留当前保留能力（设置、截图、录屏、贴图分组、搜索、历史剪贴板、以管理员身份重启、退出等，按现有实现裁剪）。
   - 设置关闭只隐藏；退出走托盘菜单或设置页。
5. **现有 C++ 原生能力（不做 GPUI 重写）**
   - 截图选区/标注/长截图/录屏/贴图、OCR 与翻译、DialogEnhancer、Spotlight 等继续使用现有 C++/Direct2D 实现；它们不是本次 GPUI 窗口迁移对象，也不要为了 GPUI 去重写或删除。
   - 文件搜索仍由 Everything 承担；旧 `Tools3000_Service` / MFT 索引不接入 Alt+Space 的日常文件搜索。
   - 更新检查保持本地通道；只有 `/update/channel` 显式为 `upstream` 才走原网关。

## 3. 本次舍去、不改造、不迁移的功能

依据 2026-12-21 21:40 当前用户配置（`10-config.md`）中关闭的模块，以下功能从 GPUI 迁移范围舍去：

- 鼠标手势与热角（gesture / hotcorner）；`Plugin_Gesture` 不加载、不部署、不做设置入口。
- Keycast（按键显示）。
- QuickLook 预览。
- Text Expander（文本扩展）。
- Keyboard Remapper（键盘重映射）。
- Window Manager / WindowKit（窗口管理、SnapZones、Workspaces、Quick Switch 等）。
- File Locksmith（文件占用解锁）。
- Picasa Viewer（独立图片查看器）。
- Remote Boost / 远程协助增强（remote / remote_boost）。
- 问题反馈入口（feedback；保持不恢复）。
- 在线更新网关 / GitHub 默认更新检查（保持 `/update/channel = local`）。

处理原则：

- 不为上述功能新建 GPUI 窗口、页面、托盘入口或可重新开启的插件开关。
- 不把它们纳入本次 GPUI 的 C ABI、配置桥、验收清单或发布范围。
- 当前阶段**不删除**这些模块的现有 C++/Rust 源码与测试，以免破坏正在使用的 Win32 构建和现有测试；只保证它们在产品入口保持关闭/不加载。GPUI 切换完成并得到用户明确确认后，再单独做源码与构建清理。
- 若用户后续明确要求恢复某个功能，再单独评估，不要顺手加回。

## 4. 硬约束（继续有效）

- 不把 WebView2 / React `ui/` / `WebView2Loader` 加回来；不整包合并上游 `v1.6.28`–`v1.7.13`。
- 不安装、配置、建议代理/VPN/科学上网；不改系统/Git/npm/pip 代理环境变量；GPUI crate 走项目内 rsproxy 配置。
- 用户未明确要求不 `git commit`；不改 git config；不 force push。
- 产物放在 `D:\project\grok\tools3000` 内；部署目标是 `deploy_dist`。
- 链接前先停 `Tools3000.exe`，链接命令带 `/p:TrackFileAccess=false`；新增 `.cpp` 会触发 CMake 重新配置，能放头文件/已有 cpp 就不要新建 cpp。
- GPUI 必须显式 `cargo +nightly`，不要改机器默认 stable 工具链；现有剪贴板/内容搜索 Rust 静态库仍走原 CMake `rustc` 路径。
- 界面保持深灰玻璃（不压回近黑）、HarmonyOS Sans SC / 清晰灰阶文字，不用 ClearType 或 GDI+D2D 叠字。

## 5. 本次 Swarm 分工（第一波）

| 任务 | 负责范围 | 写入范围 | 交付 |
| --- | --- | --- | --- |
| GPUI 地基 | 补齐 `gpui_platform 0.3.0` vendor，nightly 编出并验证 `tools3000_gpui_smoke` 能开窗 | `src/ui_gpui/{Cargo.toml,Cargo.lock,.cargo,src/smoke.rs,src/lib.rs,vendor}` | 可复现构建命令、冒烟窗口验证结果 |
| 接口契约清单 | 盘点启动器/剪贴板/设置/托盘所需的 C++ 数据与消息桥接口 | `handoff/15-gpui-contracts.md` | 供 GPUI 调用的契约表与缺口 |
| 舍去功能守卫 | 核对关闭模块、部署/加载守卫与后续清理边界 | `handoff/16-dropped-features.md` | 舍去功能清单与防误开启检查 |
| 验收与基线 | 定义 GPUI 替换后的验收矩阵与当前基线 | `handoff/17-gpui-acceptance.md` | 可执行验收清单 |
| 宿主集成方案 | 规划 CMake/C ABI/启动切换/回退与部署步骤 | `handoff/18-gpui-host-integration.md` | 宿主接入设计，不先改运行中的 Win32 入口 |

第一波完成并确认冒烟窗后，再并行派发 GPUI 启动器、剪贴板、设置窗实现；实现阶段各自使用独立文件，避免写冲突。

## 6. 第一波守卫盘点补充（2026-12-21 晚）

`handoff/16-dropped-features.md` 的只读盘点确认：当前配置虽全部关闭，但 Keycast 的 DLL 仍在 `deploy_dist\plugins`，可通过 `plugins.setEnabled` 热加载；WindowKit 仍在 `deploy_dist`，部分工作区动作会把总开关写回 true；Text Expander 两个 enabled 键都缺失时默认开启；feedback 相关 IPC 仍注册；更新通道缺省为 local。后续 GPUI 实现与构建/部署必须按 16 文档的 denylist / fail-closed 检查清单处理；在 GPUI 切换前不要改动正在使用的配置和 `deploy_dist`。

