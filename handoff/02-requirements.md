# 用户要求和硬约束

这些是用户反复确认过的约束。和上游 README、旧 WebView 设置页冲突时，以这里为准。后说的要求覆盖先说的。

## 产品方向

- 要低内存、快。不要 WebView。
- 用户明确不要 WebView。设置、剪贴板、托盘右键、Alt+Space 启动器都不要再走 WebView2。旧搜索窗、QuickLook、托盘 WebView 菜单的入口已切断，日常进程不加载 WebView2。不要把这些窗改回 WebView2。
- 2026-12-21 晚上用户进一步要求：WebView 全面去掉，日常界面改成 **Rust + GPUI**。2026-12-23 已合并 PR #59–#65 并部署 GPUI v2 到生产（PID 26952），见 [13-gpui-migration.md](13-gpui-migration.md) 与 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。
- 日常入口现为 GPUI 启动器、窄剪贴板和七页设置；原生 Win32 保留为回退路径。不要未经单独验证拆掉回退或把 WebView 接回来。
- 界面要好看、清楚。用户提过可以参考苹果设计和液态玻璃。
- 剪贴板要窄：默认 **440×560**。不要再做回很宽的双栏。
- 悬停或选中时，预览小窗出现在剪贴板**外侧**，不要挡住列表。
- 字体要清楚。Win32 回退窗走 HarmonyOS Sans SC + DirectWrite 灰阶；GPUI 窗保持 HarmonyOS Sans SC 字体链与清楚渲染。不要退回 ClearType 叠字，也不要 GDI 和 D2D 各画一遍造成重影。

## 搜索

- Alt+Space 默认只搜应用（`/search/defaultCategory` = `app`）。
- 文件搜索交给 Everything。不要自己做全盘文件搜索，也不要为了排序去改索引服务内核。
- 前缀：`file:` `f:` `folder:` `content:` `文件:` `文件夹:` `内容:`，以及 `D:\` 这种路径，回车交给 Everything。
- Ctrl+Enter 同样打开 Everything。找不到 Everything 时，搜索框不要先关掉。
- 应用排序要能分开 `notepad--` 和 `notepad++`。紧凑字母数字相同之后，还要比标点签名。
- Alt+Space 默认只列出可启动应用。卸载项、帮助/手册、文档、网站、发行说明、修复/故障排查模式默认隐藏。只有查询以 `卸载` / `uninstall` 开头时才露出卸载项。不要把微信、微信输入法、Cursor、Grok Build、LibreOffice、Everything、Notepad--、pwsh 这类真正常用的应用藏掉。
- 不要用 WPS 自带的 Everything。本机用 `C:\Program Files (x86)\Everything\Everything.exe`。

## 启动与托盘

- 开机和直接启动都不要弹出设置。启动参数用 `--silent`。
- 开机只留计划任务 `\Tools3000\Autorun for Admin`。不要把注册表 Run 再加回去。
- 托盘图标待在通知区 `^` 溢出里（`IsPromoted = 0`）。不要固定到任务栏外面。
- 托盘默认显示。隐藏是可选设置 `/general/hideTrayIcon`。
- 点设置窗口关闭：只隐藏，进程还在。

## 功能开关

- 鼠标手势保持关闭。配置 `/gesture/enabled` = false，`/plugins/gesture/enabled` = false。即使配置被改 true，也不加载 `Plugin_Gesture`。不要做手势设置页，也不要用热角当后门。
- 不要恢复「问题反馈」入口。
- 更新检查保持本地通道。不要把默认检查指回 GitHub 或 `api.tools3000.org`。只有 `/update/channel` 显式写成 `upstream` 才走原来的网关。

## 工程约束

- 不要整包合并上游 v1.6.28–v1.7.13。v1.7.0 起设置、搜索、剪贴板换成另一套界面引擎，会盖掉现有启动器和剪贴板。
- 日常界面按用户最新要求改成本仓库自己的 Rust + GPUI，不要整包搬上游 1.7 的 GPUI 树。
- 本地基线停在 v1.6.27 / `baa2704`。可以挑上游单点修补，但不要整包升级。
- 不要安装、配置、建议代理、VPN、科学上网。不要改系统/Git/npm/pip 的代理环境变量。
- GitHub 下不动时，用本机已有的下载工具或镜像线路把文件拉到项目内，仍然不要设代理。旧交接写过 `C:\Users\Admin\Downloads\StepCode-Audit\release-downloader`。用户规则还要求 GitHub 下载优先走自建 `ghdl`。无论用哪个，都禁止代理。GPUI crate 目前走项目内 rsproxy sparse index，同样禁止代理。
- 用户没说提交就不要 `git commit`。不要改 git config。不要 force push。
- 产物放在 `D:\project\grok\tools3000` 里面，按任务分子目录。不要写到桌面、用户主目录、Downloads。
- 不要用 `ConvertTo-Json` 重写用户的整个 `config.json`。
- 链接前先关掉 `Tools3000.exe`。
- 部署目标是 `deploy_dist`。编过之后复制过去，再用 `--silent` 启动。
- 链接命令带 `/p:TrackFileAccess=false`。
- 新增 `.cpp` 会触发 CMake `file(GLOB_RECURSE ... CONFIGURE_DEPENDS)` 重新配置，可能把依赖重编一遍。能放进已有 cpp 或头文件就不要新建 cpp。`UiGlass.h`、`UiTextDraw.h` 就是按这个原因做成头文件的。

## 日常用法（用户要的）

| 动作 | 行为 |
| --- | --- |
| Alt+Space | GPUI 启动器，默认搜应用；支持分类 chips、固定、上下文菜单、计算/换算与 `?query` 网页搜索 |
| `file:` / `f:` / `folder:` / `content:` / 中文前缀 / `D:\` | 回车交给 Everything |
| Ctrl+Enter | 打开 Everything |
| Win+V | GPUI 剪贴板，440×560，外侧预览，单击粘贴；v2 支持快捷粘贴、筛选、OCR 与历史导出/导入 |
| 截图拉完区域后按空格 | 复制到剪贴板并结束（`CaptureShortcutPolicy.h`：框选完成后空格直接复制） |
| 设置窗口点关闭 | 收到托盘，进程还在；设置共七页（常规/剪贴板/搜索/截图/外观/快捷键/关于） |
| 退出 | 托盘菜单「退出 Tools3000」，或设置页「退出 Tools3000」 |
| 开机 | 计划任务 `--silent`，不弹设置 |
