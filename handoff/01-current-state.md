# 当前状态

核对时间：2026-12-27（Asia/Shanghai）。生产已从旧 Win32 部署切换到 **GPUI v2**（PR #59–#65），当前仍运行 2026-12-25 17:30 最终门禁构建（含 PR #77 混合 DPI 剪贴板修复），以 `--silent` 运行。**本轮 Qiankun 改名 + 内置 NTFS 搜索/预览/任务栏搜索框批次只在隔离 staging 构建与验收，尚未重新部署到 `deploy_dist`；重新部署需用户明确授权。** 本轮证据见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)；上一轮部署与验收见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md)。

> 本文记录生产部署与代码状态。生产实例当前仍是 `--silent`，没有逐项打开窗口做交互验收；所有动态未验证项见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。旧版 2026-12-21/22 的 Win32 生产快照已不再代表当前部署。

## 正在跑的程序

| 项 | 值 |
| --- | --- |
| 可执行文件 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` |
| 参数 | `--silent` |
| PID | **9876** |
| 启动时间 | 2026-12-26 02:12:54（UTC+8） |
| 启动方式 | 计划任务 `\Tools3000\Autorun for Admin` |
| GPUI 模式 | 日志 `GPUI host runtime starting: mode=auto, generation=1` |
| GPUI 就绪 | 日志 `GPUI ready: capabilities=0x7` |
| 已注册热键 | `Toggle Search = Alt+Space`、`Toggle Clipboard = Win+V` |
| `Tools3000.exe` | SHA-256 `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`，与最终构建一致 |
| `Tools3000Core.dll` | SHA-256 `00462B427E71F92E2C860D73BFCB7F65500E21784ED69D41A18FE29D83698D99`，与最终构建一致 |
| 部署包 | `deploy_dist` 共 **52 个文件** |
| 插件 | 仅 `capture` / `search` / `dialogenhancer` 3 个插件；无 Keycast / WindowKit 残留 |
| 真实配置 SHA-256 | `DF6195907E6899A2A0A91B11D640B98AE5536E4D9E26F7092394DBCEF16DEF4A`（部署期间保持不变） |
| 旧部署备份 | `D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\v2-final-20261225-173059\deploy_dist`（52 个文件） |

旧 PID 20548 已通过 `WM_CLOSE` 优雅停止，日志为 `GPUI stop completed in 0ms` / `GPUI runtime stopped`。重新部署前先确认授权与回退备份。

## `--silent`

- `src\main.cpp` 带 `--silent` 或 `--autostart` 启动时，`quietBoot` 为真，启动阶段不弹设置。
- 程序已经在跑时，第二个实例带 `--silent` / `--autostart` 会直接退出，不再广播“把设置叫到前台”。
- 不带 `--silent` 的第二实例会向已有实例请求显示设置；不要为了验收对生产实例执行这一步。
- GPUI `mode=auto` 下，本次生产启动日志确认已进入 GPUI runtime 并注册热键。

## 日常窗口（GPUI v2）

- 三窗 capability 为 `0x7` / `0b111`：启动器 bit 0、剪贴板 bit 1、设置 bit 2。
- 启动器：640 dip 宽、最多 8 行、可滚动；分类 chips（全部/应用/文件/书签）、固定置顶、上下文菜单、内联计算与单位换算、`?query` 网页搜索、选中行详情条。文件查询与 `Ctrl+Enter` 的 Everything 语义不变。
- 剪贴板：440×560；外侧预览 292 dip 宽（图片高 328、其它 180）；`Alt+1..9` 快捷粘贴、收藏与来源筛选、OCR、历史导出/导入。
- 设置：7 页（常规 / 剪贴板 / 搜索 / 截图 / 外观 / 快捷键 / 关于）+ 退出。
- 外观：深色/浅色/跟随系统 × 蓝/紫/翠绿/琥珀/玫红 × 舒适/紧凑；外观变更广播 `appearance.changed` 并刷新已打开的启动器/剪贴板及预览窗；原生标题栏跟随主题。
- 原生 Win32 窗口仍保留为回退路径，但不再是当前生产日常入口。

完整功能与模块见 [04-ui.md](04-ui.md) 与 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

## 设置与关于

- 快捷键页支持总表过滤、冲突检测、重绑、恢复默认与清空禁用。
- 关于页显示版本/通道/路径，提供检查更新、打开配置/日志目录、立即备份和备份列表恢复。
- 配置恢复后需重启生效；隔离 staging 已用物理点击验证检查更新（显示“已是最新版本”）、立即备份与恢复（生成 `pre-restore-*` 安全备份）。生产实例仍为 `--silent`，未人工操作。
- 设置页 Spotlight 开关走 `spotlight.updateSettings`（#63），仅接受 `{enabled:bool}`。

## 托盘

- 托盘显示当前热键，并新增“检查更新”入口。
- 保留托盘左键动作配置、`IsPromoted = 0` 溢出区策略与关闭设置只隐藏的既有约束；设置关于页“检查更新”已通过隔离 staging 物理点击验收；托盘右键菜单“检查更新”项未单独点击（避免触发额外更新网络/下载）。

## 插件加载与舍去功能

- 部署目录仅保留 Capture、DialogEnhancer、Search 三个插件；已无 Keycast / WindowKit 残留。
- 手势 / 热角、QuickLook、Text Expander、Keyboard Remapper、Window Manager、File Locksmith、Picasa、Remote 等仍不暴露、不默认启用。
- 旧 WebView 窗口、`ui/` 前端与 `WebView2Loader` 未恢复。

## 配置与日志

- 真实配置：`C:\Users\Admin\AppData\Local\Tools3000\config\config.json`。
- 日志目录：`C:\Users\Admin\AppData\Local\Tools3000\logs\`（文件 `tools3000.log`）。
- 本次部署未改写真实配置；生产日志确认 GPUI 启动、ready 与两条热键注册。

## 当前验证边界

本机已验证最终树 Rust 测试（195 passed / 1 ignored）、GPUI ON CMake Release 构建、真实可见桌面物理走查（启动器 14、剪贴板 22、设置 18、截图 12 PASS）、单屏 DPI 125%/150%、双屏混合 DPI（副屏 125%/150% 各 29 PASS，发现并修复跨屏二次缩放 PR #77）、真实中文 IME 组合/提交/取消（9 PASS）、浅色自绘标题栏（3 PASS）；补充验收已物理点击验证 OCR 真实识别（en-US 语言包）、剪贴板图片钉桌面/双击解除/失焦销毁/工具栏复制、设置关于页检查更新/备份/恢复、剪贴板历史导出/导入/删除/回环导出、启动器 `openLocation`/`properties` 与 Everything 路由；生产部署已核对二进制哈希、插件清单、启动日志、配置哈希与部署后生命周期冒烟。

仍未验证（NOT RUN）：长截图多帧拼接端到端、截图工具栏“贴图/另存为”按钮；`launcher.action` 的 UAC 提权与 `?query` 网页搜索；托盘右键菜单“检查更新”点击；生产实例（PID 17288，`--silent`）窗口逐项人工操作；ARM64/签名/安装包/干净 CI。详见 [31-gpui-physical-acceptance.md](31-gpui-physical-acceptance.md) 第 9 节。

## 源码与部署是否一致

部署的 `Tools3000.exe`、`Tools3000Core.dll` 与 3 个插件 DLL 已按最终构建校验一致；最终构建对应 `integration/gpui@04be897196437f7ee675097ad98f85af068c9d12`（PR #77 合并后），部署的 `Tools3000.exe` SHA-256 为 `E62D8C0154310D9B87E3351AA6D1642563D61BF053E84BDB16DF7C2B6311CAEF`。后续若改源码但未重新构建/部署，以部署文件哈希与实际日志为准。
