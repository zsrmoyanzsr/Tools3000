# 已做优化和剩余风险

以当前源码和 2026-12-21 20:22 的已部署二进制为准。GPUI 迁移另见 [13-gpui-migration.md](13-gpui-migration.md)。

## 启动器 / 搜索

已做：

- 原生 `NativeCommandWindow`，Alt+Space 不走旧 WebView 搜索窗
- 文件前缀交给 Everything，不叫醒索引服务
- 输入法重入锁，避免 Alt+Space 栈溢出闪退
- 抢不到前台时不把超时当成点击外部
- 拿到前台后停掉 50ms 焦点轮询
- 空查询显示最近打开；frecency 异步落盘
- `notepad--` / `notepad++` 标点签名
- 卸载行允许 DisplayName 带版本号；多条命中则不显示
- 应用索引缓存 `stemCompact` / `aliasesCompact`
- 书签 sqlite/JSON 刷新移到锁外
- 卸载注册表后台预扫
- Everything 路径缓存
- `Plugin_Search` 启动不再预热自己的应用索引
- 开始菜单同 exe 不同名快捷方式不再被错误归并；微信输入法 / Cursor / LibreOffice / VS 开发人员命令提示可按本名搜到
- 桌面快捷方式进入应用索引
- 卸载后缀名（`WeGame卸载`）默认隐藏；帮助类过滤改为词边界
- 默认应用搜索隐藏卸载快捷方式和合成卸载行；只有查询以 `卸载` / `uninstall` 开头才露出。帮助、手册、文档、网站、发行说明、故障排查模式等启动噪音一并默认隐藏
- 启动器呼出或查询刷新后，静止光标不再抢走第一项选中；光标真正移动后悬停才改行。剪贴板打开时同样先忽略静止悬停
- 启动器读取 `/search/defaultCategory`、`/search/pinyinEnabled`、`/search/hideOnBlur`
- 启动器 / 剪贴板显示输入法组合串
- UNC 路径回车交给 Everything
- 启动器无结果时显示说明
- `--show-search` 与旧 SearchWindow 入口改走原生启动器

仍待：

- `Tools3000.exe` 与 `Plugin_Search.dll` 仍各有一份 `InstalledAppIndex` 单例
- 卸载行要等后台扫完才出现
- 旧搜索服务的 MFT 全表扫描还在；Alt+Space 的 `file:` 不走这条。不要为日常启动器去改它，除非用户重新要求文件搜索走自家服务

## 剪贴板

已做：

- 原生窄窗 440×560，外侧预览
- 打开时只加载可见行缩略图
- Rust 快照 400ms 内合并重写，Drop / 正常退出再补一次
- 400ms 合并窗口结束后由定时器补写 dirty 快照
- 右键菜单：粘贴、纯文本、复制、钉住、打开位置、删除
- `OpenClipboard` 最多 8 次，前几次失败 `Sleep(1)`，之后 `Sleep(8)`

仍待：

- 若在 400ms 合并窗口内、补写定时器触发前被强杀，最后一次写入仍可能丢掉
- 截图复制仍在调用线程做整帧处理；透明/不透明有快路径，但不是后台线程

## 设置 / 托盘 / 启动

已做：

- 原生设置四页，关闭只隐藏
- 隐藏托盘开关 `/general/hideTrayIcon`
- 启动不调用弹设置；`--silent` 第二实例不喊窗口
- 托盘 `IsPromoted = 0`
- 托盘右键固定原生菜单
- 托盘「文件搜索」改为「搜索」，去掉「暂停手势」
- 默认日志级别改回 info
- 设置常规页可改托盘左键
- 手势插件强制不加载
- 设置再次打开时语言不变就不重建 Combo
- 功能次数只写本机 `feature-use.json`

仍待（原生设置页还没有这些项）：

- 主题 / 强调色 / 字体
- 关闭按钮收到托盘、管理员运行、按键显示
- 检查更新、自动下载更新、更新日志
- 闲置释放设置内存、全屏策略、日志保留天数
- 托盘图标主题
- 快捷键总表
- 剪贴板粘贴队列、排除应用、窗口位置
- 搜索索引和磁盘选项
- 截图美化 / 录屏 / 贴图细项
- 鼠标手势（保持关闭，不要做开关把它打开）
- 文字识别与划词翻译
- 文本扩展、键盘重映射
- 窗口管理、插件开关、关于页

这些多数原来只存在于旧 WebView 设置页。旧设置窗已经拆掉。用户现在要求日常界面改 Rust + GPUI；要补就补进即将接上的设置窗，不要把 WebView 加回来。GPUI 接上之前，现有原生四页继续用。

## 热路径 / 空闲

已做：

- 进程优先级 `ABOVE_NORMAL`，不再把整个进程抬到 HIGH
- 鼠标钩子线程 `THREAD_PRIORITY_ABOVE_NORMAL`，不再 `TIME_CRITICAL`
- 无 `MouseActivityEvent` 订阅时，鼠标钩子不再为 EventBus 分配
- 有订阅时，点击经 `postDeferred` 再发事件
- 按键显示在无修饰键的普通字符上跳过一部分 `GetAsyncKeyState` 解析（按键显示当前配置是关的）
- 截图混合走整数和透明快路径
- 演播室预览复用 scratch Mat
- 热角开启且光标不在角落时，轮询 160ms；停在角落仍 50ms。用户配置目前没有打开热角
- 文本扩展对 A–Z / 未按 Shift 的 0–9 不再走 `ToUnicodeEx`
- `UiGlass` 复用画刷，`UiTextDraw` 缓存 TextFormat

仍待：

- 有 `MouseActivityEvent` 订阅时，点击仍会投递到 UI 线程
- 文本扩展在非拉丁布局和带 Shift 的符号上仍走 `ToUnicodeEx`（文本扩展当前关闭）
- 热角若被打开，停在角落仍是 50ms 一轮
- 截图复制仍占调用线程
- 对话框增强开着，日志噪音大；用户没要求关它，不要擅自关

## 功能计数（截至 2026-12-21 21:06:16）

文件：`C:\Users\Admin\AppData\Local\Tools3000\stats\feature-use.json`  
统计起点：2026-12-18 02:58:34

| 键 | count | last |
| --- | --- | --- |
| search.box | 126 | 2026-12-21 21:06:07 |
| search.open | 74 | 2026-12-21 21:06:10 |
| search.everything | 1 | 2026-12-20 21:38:03 |
| search.uninstall | 0 | |
| clipboard.open | 45 | 2026-12-21 20:13:59 |
| clipboard.paste | 17 | 2026-12-21 11:27:45 |
| settings.open | 15 | 2026-12-21 20:14:47 |
| screenshot.run | 1 | 2026-12-20 02:29:37 |
| recording.toggle | 0 | |
| gesture.run | 0 | |
| hotkey.Toggle Search | 135 | 2026-12-21 21:06:07 |
| hotkey.Toggle Clipboard | 46 | 2026-12-21 20:13:59 |

count 为 0 且 last 为空，表示这段时间没碰过。用户要过“看看哪些功能用不到可以考虑砍”，但没有授权直接删功能。先看这份计数，再问或等用户明确说砍。

## 界面剩余

- 原生设置仍是精简四页，不是上游完整设置
- 设置里部分控件仍是 Win32 子控件，只是做了深色自绘
- 21:40 没有重新打开窗口做像素验收。最近实拍是 20:13–20:14 的 `ui-review\native-*.png`
- 用户要求日常界面改 Rust + GPUI。冒烟窗还没编出来，日常入口仍是 Win32
- 图像描述模型会把搜索框说成重影或字体变了，必须以像素为准

## 构建剩余风险

- vcpkg 工具树不完整，`deploy.ps1` 不能当日常入口
- 新增 `.cpp` 可能触发 CMake 重新配置
- `quick_dev.ps1` 默认会无 `--silent` 启动
- 测试 exe 需要把 `vcpkg_installed\x64-windows\bin` 加进 PATH，否则缺 `gtest.dll`
