# 不要做的事

下一任按这份清单停手。和“先试试看”冲突时，以这里为准。

## 产品和界面

- 不要把设置、剪贴板、托盘右键、Alt+Space 启动器改回 WebView2。
- 不要重新打开旧 `SearchWindow`、QuickLook、`TrayWindow` 的 WebView2 创建路径。
- 不要整包合并上游 v1.6.28–v1.7.13。
- 不要整包合并上游 v1.7 的 GPUI 界面树。用户最新要求是本仓库自己接 Rust + GPUI；GPUI v2 已部署，但不要未经单独验证拆掉 Win32 回退路径。
- 不要把日常热键改回空的 `t3k_gpui_*` 或绕过已接入的 GPUI/fallback 路由。
- 不要把剪贴板重新做宽。
- 不要让预览盖住剪贴板列表。
- 不要把界面压回近黑。
- 不要用 ClearType 或 GDI+D2D 叠字。
- 不要恢复「问题反馈」。
- 不要重新打开鼠标手势，不要加载 `Plugin_Gesture`，不要恢复「暂停手势」，不要用热角当后门。
- 不要把 QuickLook 重新当成日常主入口。当前配置是关的。

## 搜索

- 不要自己做全盘文件搜索来替代 Everything。
- 不要为了文件排序去改索引服务内核。
- 不要让 `file:` 重新叫醒 `Tools3000_Service`。
- 不要把 `c:\` 当成内容搜索 `c:`。
- 不要改用 WPS 自带的 Everything。
- 不要在找不到 Everything 时先关掉搜索框。

## 启动、托盘、设置

- 不要在开机或 `--silent` 启动时弹出设置。
- 不要把注册表 Run 自启加回去。
- 不要把托盘图标提升到任务栏外面。保持 `IsPromoted = 0`。
- 不要把设置关闭改成退出进程。
- 不要为了验收去弹设置。用户要看时再用托盘或热键。
- 写交接或做后台核对时，不要动正在跑的 `--silent` 进程。当前是 PID 26952（2026-12-23 部署的 GPUI v2）。

## 更新与网络

- 不要把默认更新检查指回 GitHub 或 `api.tools3000.org`。保持 `/update/channel` 默认 `local`。
- 不要安装、配置、启用或建议代理、VPN、翻墙、科学上网。
- 不要改系统、Git、npm、pip、Docker、终端的代理环境变量。
- 网络不通时用本机已有的本地下载方式；做不到就停下来说明原因。

## Git 与文件位置

- 用户没明确要求就不要 `git commit`。
- 不要改 git config。
- 不要 force push，不要 hard reset，不要跳过 hook。
- 不要把产物写到桌面、用户主目录、Downloads 或其它项目。
- 不要把交接文档散落到仓库根目录。交接只放 `D:\project\grok\tools3000\handoff\`。

## 构建与部署

- 已有 `cmake --build` 在跑时，不要再开第二个。
- 链接前不关 `Tools3000.exe`。
- 链接命令不漏 `/p:TrackFileAccess=false`。
- 编过之后不复制到 `deploy_dist` 就宣称已部署。
- 部署后不用 `--silent` 启动。
- 不要把 `quick_dev.ps1` 的默认启动当成静默启动。
- 不要在 vcpkg 工具树不完整时反复跑 `deploy.ps1` 指望它自己修好。
- 不要为了一个小改动新建 `.cpp`，除非接受 CMake 重新配置。

## 配置

- 不要 `ConvertTo-Json` 重写整个 `config.json`。
- 不要无故改 `pipeToken`。
- 不要为了“补全默认键”重写用户配置。

## 进程

- 不要杀用户正在用的 Everything。
- 不要启动第二个 Tools3000 来做健康检查。
- 不要在 400ms 剪贴板合并窗口里随手强杀进程，除非正在为链接做准备；强杀可能丢掉最后一次剪贴板写入。
