# 已知坑

## 构建

- 两个 `cmake --build` 同时打同一棵 `build` 会互相踩。先查进程。
- 链接前不关 `Tools3000.exe` 会 LNK1104。`Tools3000Core.dll` 被占用时同样会失败。
- 不带 `/p:TrackFileAccess=false` 时，MSBuild 可能报 TRK0002，真正的编译错误被淹没。
- 新增 `.cpp` 会让 `CMakeLists.txt` 的 `file(GLOB_RECURSE ... CONFIGURE_DEPENDS)` 重新配置。配置阶段若发现 vcpkg 工具树不完整，会失败。`UiGlass.h` / `UiTextDraw.h` 保持头文件。
- `C:\Users\Admin\AppData\Local\Tools3000-BuildTools\vcpkg` 目前只有 `.git`。`deploy.ps1` 会报目录已存在但不完整，拒绝覆盖。
- `scripts\quick_dev.ps1` 默认启动不带 `--silent`。
- 测试 exe 缺 PATH 时退出码是 `-1073741515`，不是测试失败。先加 `vcpkg_installed\x64-windows\bin`。
- `sign-artifacts.ps1` 可能因编码解析失败。二进制复制成功就可以先继续，不要卡在签名上耽误 `--silent` 拉起。

## 启动与窗口

- 开机曾经同时有计划任务和注册表 Run。后启动的那个会把界面叫出来。注册表项已删。不要加回去。
- 程序已在跑时，再启动一次且不带 `--silent`，会弹出设置。这是打开设置的入口，不是开机路径。
- 设置点关闭只是隐藏。用户以为退出了，其实进程还在。退出走托盘或设置页按钮。
- 托盘被隐藏后，右键图标这条路没了。用不带 `--silent` 再启动一次打开设置。
- 托盘左键默认是截图（`trayLeftClickAction` 默认 `screenshot`），不是打开设置。
- 资源管理器可能把 `IsPromoted` 写回 1。要靠 `tuckIntoOverflow` 再收回溢出区。

## 搜索

- `MixedText` 测量若漏推进，非空文本可能出问题。
- 搜索框绘制不要 GDI 和 D2D 各画一遍。深色底上会像重影。
- 图像描述会误报字体或重影。用像素或窗口几何核对。
- `c:` 是内容前缀，`c:\` 是盘符。必须先认路径。
- 全角冒号 `：` 也要认。
- `f:` 表示文件和文件夹一起搜；`file:` 才带 Everything 的 `file:` 前缀。
- Ctrl+Enter 找不到 Everything 时不要先关搜索框。
- 日常搜应用名不会出现卸载行。要看卸载项，查询需以 `卸载` / `uninstall` 开头。
- 启动器刚呼出时，窗口会出现在当前光标下面。Windows 会立刻送 `WM_MOUSEMOVE`，即使鼠标没动。必须等光标相对呼出位置真正移动后，才让悬停改选中；否则回车会打开光标底下那一行，而不是第一项。
- DisplayName 带版本号时，旧的全等匹配会找不到卸载。现在允许“应用名 + 空格或括号 + 版本”。
- 隐藏规则按词边界匹配英文噪音词。不要改回裸子串，否则 `helpndoc` 会被 `help` 误伤。也不要把裸词 `docs` 加进去。
- `exe` 和 `Plugin_Search` 各有一份应用索引单例。改索引行为时两边都要想一下，但 Alt+Space 走的是主程序那份。
- 多个开始菜单快捷方式可以共用同一个 exe（微信输入法 / AI 录音笔、Cursor / Grok Build）。不能只按目标路径归并，否则本名会消失，只剩先扫到的那一项。
- 微信输入法的开始菜单目标是 `wetype_update.exe`，这是包装器，不能把它提取成应用别名或归并键。

## 剪贴板

- 用户要 440 宽。配置里的宽度会被夹到 360–480。不要改默认值改回大窗。
- 预览必须在外侧。右侧不够就翻到左侧，不要盖住列表。
- 400ms 合并落盘期间强杀进程，最后一次复制可能还没写入 `history.t3k`。
- 当前配置 `singleClickPaste: true`。改交互时先看这个键。

## 配置

- 不要 `ConvertTo-Json` 重写整个 `config.json`。会丢掉未建模的键，也可能改编码/键序。用程序自己的 merge，或只改明确的键。
- 当前配置没有 `hideTrayIcon`、`language`、`logLevel`、`trayLeftClickAction`。缺键时走代码默认值，不要为了“补全”把整个文件重写一遍。
- `/search/pipeToken` 在配置里。不要把 token 写进交接以外的公开地方，也不要随便重置。

## 日志与核对

- 当前日志级别是 info。对话框增强仍可能留下“不是文件对话框”一类记录。不要据此判断主路径坏了。
- 日志：`C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log`
- 功能计数大约每 10 秒刷一次，退出再刷一次。刚操作完立刻读文件可能还是旧值。

## 界面

- 用户嫌过近黑。现在是深灰渐变。不要再压回近黑。
- 用户嫌过锯齿。保持 DirectWrite 灰阶。
- 用户嫌过预览挡住列表。保持外侧预览。
- 用户嫌过窗口太宽。保持窄单列。

## 进程

- 写本文时不要动正在跑的生产 PID 26952（GPUI v2，`--silent`），除非获授权重新部署或回退。
- Everything 当前有两个进程。不要为了“清理”去杀用户的 Everything。
- 不要启动第二个 Tools3000 实例来做健康检查。

## GPUI

- `gpui 0.3.0` 用了 `std::mem::DropGuard`。默认 stable 1.96 会报 `E0658`。要 `cargo +nightly`，并且 vendored `gpui.rs` 里已有 `#![feature(drop_guard)]`。
- 改了 `vendor\gpui\src\gpui.rs` 之后必须同步 `.cargo-checksum.json`。
- `gpui 0.3` 没有 `Application::new()`。要么自己 `with_platform`，要么走 `gpui_platform::application()`。
- `cx.open_window` 返回 `Task`，不要对它 `.expect()`。当前 `smoke.rs` 已改成 `.detach_and_log_err(cx)`。
- `Cargo.lock` 已有 `gpui_platform*`，但 `vendor\` 和本机 cargo registry 都还没有这些 crate。不要假设 `--offline` 能编过。
- 不要把机器默认工具链改成 nightly。现有剪贴板 Rust 静态库仍走 CMake 调默认 `rustc`。
- GPUI 构建缓存 `target\` 可能较大，不要误删正在用的 `build\` 树来“腾地方”，除非用户要求清理。
