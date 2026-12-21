# 剩余可完善项

写于 2026-12-21 21:40（UTC+8）。这是对照交接、源码、配置和正在跑的进程做的审计。动手前仍先读 [02-requirements.md](02-requirements.md)、[11-do-not.md](11-do-not.md) 和 [13-gpui-migration.md](13-gpui-migration.md)。

## 本轮核对到的现状

- 进程 PID **25528**，命令行 `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent`，启动于 20:22:46，提升运行。
- `deploy_dist\Tools3000.exe` 时间戳 20:22:40，大小 2928128。
- 已加载：`Tools3000Core.dll`、`Plugin_Capture.dll`、`Plugin_DialogEnhancer.dll`、`Plugin_Search.dll`。没有 WebView2 / msedge / EmbeddedBrowser。`deploy_dist` 已去掉 Gesture 插件。
- 设置窗没有创建。启动器已创建但隐藏。这次启动后剪贴板窗还没创建。
- 托盘 `IsPromoted = 0`。Everything 仍是 PID 3120 和 11248，没有动。
- 日志级别本轮启动为 **info**。
- `/gesture/enabled` 与 `/plugins/gesture/enabled` 都是 false。
- 用户最新要求日常界面改 Rust + GPUI。`src\ui_gpui` 还在草稿阶段，冒烟 exe 不存在。

用户说过不要的：WebView、整包合并上游 1.7 界面、打开手势、托盘提升到任务栏外、剪贴板加宽。下面只把它们放进「不要做」。

---

## 本轮已做

- 旧搜索窗、QuickLook、托盘 WebView 菜单实现已换成空壳。`--show-search` 走原生启动器。
- 产品不再链接 WebView2Loader。`ui/` 前端、`deploy_dist\ui`、`webview2_data`、WebView2 SDK 包已删除。
- 手势插件强制不加载；托盘去掉「暂停手势」；不做手势设置页，热角随后端插件一起不跑。
- 启动器读取默认分类、拼音、失焦关闭。
- 启动器 / 剪贴板显示输入法组合串。
- UNC 路径交给 Everything。
- 启动器无结果提示。
- 剪贴板右键菜单、钉住、纯文本粘贴、复制、打开所在位置。
- 剪贴板 400ms 合并后由 450ms 定时器补写。
- 托盘「文件搜索」改为「搜索」。
- 默认日志改回 info。
- 设置常规页补了托盘左键。
- 截图热键路径开始记 `screenshot.run`。
- 建了 `src\ui_gpui` 草稿，vendor 了 `gpui 0.3.0`，nightly 下编出了 `libgpui`。日常入口还没切。

---

## 1. 尽快做（用户最新要求，或日常路径不完整）

### 1.1 把日常界面改成 Rust + GPUI

这是用户今晚最后明确的产品要求。当前卡在：

- `gpui_platform 0.3.0` 还没 vendor 进 `src\ui_gpui\vendor`
- 冒烟窗 `tools3000_gpui_smoke` 还没编出来
- `t3k_gpui_*` 仍是空壳
- CMake / `Tools3000.exe` 还没接这个 crate

先按 [13-gpui-migration.md](13-gpui-migration.md) 把 vendor 补齐，用 `cargo +nightly` 证明 Windows 上能开出 GPUI 窗，再做启动器、剪贴板、设置。剪贴板仍要 440 宽、预览在外侧。切换完成前，Alt+Space / Win+V 继续走现在的 Win32 窗。

### 1.2 启动器最多 8 条，后面的应用看不到

`kMaxVisibleRows = 8`。结果多于 8 条时还不能滚动。若启动器改 GPUI，滚动应一起做进去。

### 1.3 设置仍缺日常会碰到的页

当前原生四页：常规 / 剪贴板 / 搜索 / 截图。常规页已能改托盘左键。仍缺：

- 快捷键总表
- 剪贴板排除应用、纯文本默认
- 粘贴队列开关和热键
- 对话框增强细项
- Spotlight 开关
- 插件开关（手势保持关，不要做能把它打开的入口）

Alt+X 打开设置现在会落到常规页。OCR / 翻译细页还没有。若设置改 GPUI，这些页应做进新设置窗，不要把 WebView 加回来。

---

## 2. 值得做（质量和性能）

- 截图复制仍占调用线程。
- Spotlight 关闭或未演示时仍可能订着鼠标点击。
- 设置页 Combo / Edit 仍是系统子控件，只做了深色处理。
- `Tools3000.exe` 和 `Plugin_Search.dll` 仍各有一份 `InstalledAppIndex`。
- `deploy.ps1` 仍不能当日常入口。
- `src\ui` 里还留着 WebView 测试空壳和策略头文件。产品路径已经不用它们。要清的话先确认测试还编不编这些符号。

---

## 3. 可选 / 以后

- 启动器全拼、书签默认入口、卸载行后台扫描。
- 剪贴板窗口位置模式。
- 关于页、检查更新。更新通道保持 `local`。
- 文本扩展、键盘重映射、窗口管理、QuickLook、Picasa、远程、文件占用：配置关闭。保持关。
- 测试仍保留少量 WebView 策略纯函数（URI 信任、挂起结果分类），产品路径不再调用它们。
- 手势源码还在 `src/gesture`，测试还要编 `Plugin_Gesture`。部署目录已去掉这份 DLL。
- `src\ui_gpui\target` 约 1.8 GB，`vendor` 约 288 MB。这是草稿构建缓存，不是日常部署产物。

---

## 4. 不要做

- 把设置、剪贴板、托盘右键、Alt+Space 改回 WebView2。
- 重新打开旧 SearchWindow、QuickLook、TrayWindow 的 WebView2 创建。
- 整包合并上游 v1.6.28–v1.7.1，或整包搬上游 1.7 的 GPUI 树。
- 在 GPUI 冒烟窗都没编出来时，把热键改去调空接口。
- 把剪贴板重新做宽，或把预览画进列表里。
- 打开鼠标手势，加载 `Plugin_Gesture`，或在设置里做开会把它打开的开关。
- 把托盘图标提升到任务栏外面（`IsPromoted = 1`）。
- 开机或 `--silent` 启动时弹出设置。
- 把注册表 Run 自启加回去。
- 自己做全盘文件搜索替代 Everything，或让 `file:` 重新叫醒 `Tools3000_Service`。
- 为文件排序去改 MFT / 索引内核。
- 把默认更新检查指回 GitHub 或 `api.tools3000.org`。
- 恢复「问题反馈」。
- 把界面压回近黑，或退回 ClearType / GDI+D2D 叠字。
- 用 `ConvertTo-Json` 重写整个 `config.json`。
- 为了「补全默认键」改用户配置。
- 未经用户明确说砍，就删除录屏、贴图、OCR、对话框增强、Spotlight。
- 安装、配置、建议代理或 VPN。

---

## 建议动手顺序

1. 按 [13-gpui-migration.md](13-gpui-migration.md) 补齐 `gpui_platform` vendor，用 nightly 编出并打开冒烟窗。
2. 再做 GPUI 启动器、440 宽剪贴板和外侧预览、设置。接上之前不要拆 Win32 日常入口。
3. 启动器超过 8 条后的滚动，设置里的快捷键总表、粘贴队列、Spotlight 开关，跟新界面一起做。
4. 然后才是截图后台复制、两份应用索引、设置下拉自绘。

每一项改完日常二进制后，仍按 [06-build-deploy-test.md](06-build-deploy-test.md) 链接、复制到 `deploy_dist`、`--silent` 拉起。不要为了验收去弹设置。
