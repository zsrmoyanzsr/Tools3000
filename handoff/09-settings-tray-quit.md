# 打开设置、隐藏托盘、退出

写本文时设置窗口没有打开。下面是代码路径，不是让你现在去点。

## 打开设置

常用入口：

1. 通知区 `^` 里找到 Tools3000 图标，**右键**，点「设置」。
2. 程序已经在跑时，再启动一次 **不带** `--silent` 的  
   `D:\project\grok\tools3000\deploy_dist\Tools3000.exe`  
   第二个实例会通知已有实例弹出设置，然后自己退出。
3. 托盘图标被隐藏后，也用第 2 条。

其它入口：

- 托盘左键默认动作是截图。打开设置用右键菜单。
- 若把 `/general/trayLeftClickAction` 设为 `open_settings`，左键单击会打开设置。
- 若设为 `double_click`，双击打开设置。
- 当前配置没有这个键，所以左键单击走截图。

设置窗口标题：`Tools3000 设置`。进程若已提升，标题带「(管理员)」。2026-12-21 20:22:46 启动日志写明 PID 25528 `elevated=true`。写本文时设置窗没有创建。

设置页四栏：常规 / 剪贴板 / 搜索 / 截图。

## 关闭设置

点窗口关闭：`WM_CLOSE` 只 `hide()`，进程继续跑。  
若托盘未被隐藏，会弹出通知：「已收到系统托盘，程序仍在运行。右键托盘图标可以退出。」

## 隐藏托盘

设置 → 常规 → 「隐藏托盘图标」。  
配置键：`/general/hideTrayIcon`，默认 `false`。当前配置文件里没有这个键，所以图标显示。

隐藏后：

- 不登记通知区图标
- 进程仍在
- 热键 Alt+Space、Win+V 仍可用
- 打开设置：不带 `--silent` 再启动一次
- 设置页仍可关掉隐藏；关掉后图标重新出现，并继续收进溢出区

显示托盘时，图标应留在 `^` 溢出里（`IsPromoted = 0`）。

## 退出

任选一条：

1. 右键托盘图标 → 「退出 Tools3000」
2. 设置 → 常规 → 「退出 Tools3000」（`quitApp` 向 `Tools3000_MessageWindow` 发 `WM_CLOSE`）

不要用结束进程来代替正常退出，除非正在为链接做准备。正常退出会刷功能计数，并让剪贴板 Rust 存储做最后一次落盘。

为链接而停进程时：

```powershell
Stop-Process -Name Tools3000 -Force -ErrorAction SilentlyContinue
```

停完确认没有残留，再编译。编完必须复制到 `deploy_dist`，再用 `--silent` 拉起。

## 开机

计划任务 `\Tools3000\Autorun for Admin` 使用 `--silent`。  
设置里的「开机自动启动」对应当前配置 `autoStart: true`。  
不要再往 `HKCU\...\Run` 写 Tools3000。
