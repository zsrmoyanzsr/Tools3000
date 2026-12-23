# 已做优化和剩余风险

以当前源码和 2026-12-23 部署的 GPUI v2（PID 26952）为准。GPUI 迁移总状态见 [13-gpui-migration.md](13-gpui-migration.md)，本批功能/验证/部署见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。下文中较早的 Win32 优化仍属于核心或回退路径，除非标注已被 v2 取代。

## 启动器 / 搜索

已做：

- GPUI v2 启动器（#60）：分类 chips、固定置顶、上下文菜单、内联计算/单位换算、`?query` 网页搜索、选中行详情条；保留 640 dip、最多 8 行与滚动。
- GPUI v2 启动器后端（#61）：`launcher.pin` / `launcher.action`（后台线程）、`/search/launcherPins` 持久化、行 JSON `pinned`、应用查询置顶去重、空查询 pinned + 最近、file/bookmark 不受影响。
- 启动器 / 搜索共享优化（#64）：`InstalledAppIndex` 移入 `Tools3000Core`，`Tools3000.exe` 与 `Plugin_Search.dll` 共享单实例；`SearchPlugin` shutdown 不再关闭共享索引；`search_objects` 移除该源。
- 卸载查询非阻塞（#64）：`UninstallCommandCache` 采用只读快照 + 后台 worker，5 分钟 TTL，查询不等待注册表扫描。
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

- `BrowserBookmarkIndex` / `SystemCommandCatalog` / `GhostDownloadBridge` / `LinkOpenRules` / `PinyinEngine` 仍保留 `search_objects` 副本；仅应用索引、启动器后端、Frecency、fuse 已收敛为单实例。
- 卸载缓存 5 分钟 TTL 过期后仍需后台刷新，不保证刚过期即命中新数据。
- 启动器的 Everything 路由、`runAsAdmin`（UAC）/属性/网页搜索、真实 IME 与多 DPI 尚未在真实生产环境逐项验证。
- 旧搜索服务的 MFT 全表扫描还在；Alt+Space 的 `file:` 不走这条。不要为日常启动器去改它，除非用户重新要求文件搜索走自家服务

## 剪贴板

已做：

- GPUI v2 剪贴板（#59）：`Alt+1..9` 快捷粘贴与前 9 行徽标、收藏筛选（host `kind=pinned` + 客户端 `pinned` 兜底）、`sourceApp` 来源筛选、图片 OCR（`clipboard.ocr`，加载/失败/重试、丢弃过期响应、复制文字）、历史导出/导入（原生对话框、取消不算失败、导入后刷新）。
- 宿主（#61）：`clipboard.query` / `getItem` 恒含 `sourceApp`；`clipboard.updateSettings` 全字段热更新；`clipboard.ocr` 使用 `Windows.Media.Ocr` 后台线程；`exportHistory` / `importHistory` 默认原生对话框、JSON 校验、图片 PNG base64。
- 外观（#65）：剪贴板与预览窗改用 `theme::palette()`，密度作用于行高/内边距/菜单/预览/OCR 面板；固定尺寸保持 440×560、外侧预览 292 dip（图片 328/其它 180）。
- 原生窄窗 440×560，外侧预览
- 打开时只加载可见行缩略图
- Rust 快照 400ms 内合并重写，Drop / 正常退出再补一次
- 400ms 合并窗口结束后由定时器补写 dirty 快照
- 右键菜单：粘贴、纯文本、复制、钉住、打开位置、删除
- `OpenClipboard` 最多 8 次，前几次失败 `Sleep(1)`，之后 `Sleep(8)`

仍待：

- 若在 400ms 合并窗口内、补写定时器触发前被强杀，最后一次写入仍可能丢掉
- OCR 真实识别结果、导出/导入原生对话框、收藏/来源筛选与快捷粘贴的真实生产交互均未验证（隔离 staging 只验证窗口尺寸与 chips 呈现）。

## 设置 / 托盘 / 启动

已做：

- GPUI v2 设置 7 页（#62）：常规、剪贴板、搜索、截图、外观、快捷键、关于 + 退出；关闭只隐藏。
- 外观页（#62/#65）：深色/浅色/跟随系统 × 蓝/紫/翠绿/琥珀/玫红 × 舒适/紧凑；`appearance.update` 持久化 `/ui/appearance/*` 并广播 `appearance.changed`，启动器/剪贴板/预览实时刷新；原生标题栏跟随主题。
- 快捷键总表（#62）：`hotkey.getAll` 过滤、`hotkey.check` 冲突检测、`hotkey.rebind`、恢复默认、清空禁用；`hotkey.getAll/check/rebind` 由宿主提供（#61）。
- 关于页（#62）：版本/通道/路径、检查更新、打开配置/日志目录、立即备份、备份列表恢复；对应 `app.*` 与 `config.*` 宿主方法（#61）。
- 剪贴板页补齐粘贴队列、排除应用、纯文本优先、窗口位置模式、`maxImageMb`、`keepOpenAfterDrag` 等；补齐 Spotlight 开关、对话框增强 8 项、插件开关（仅允许 id）。
- Spotlight 设置路由修复（#63）：GPUI `spotlight.updateSettings` 仅接受 `{enabled:bool}`。
- 托盘显示当前热键，并新增“检查更新”入口（#61）。
- `GpuiHostAdapter` 支持 `{"__deferred":true}` 延迟应答（generation/started/exiting 校验）。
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

仍待：

- 真实生产上的逐页点击、真实保存失败/重读、快捷键冲突注册与恢复默认、关于页检查更新/备份恢复交互均未验收；`config.restoreBackup` 恢复后需重启生效。
- 实时外部（未打开设置窗时由其它进程改配置）触发 appearance 刷新未验证。
- 未打开设置窗时，外观刷新是否覆盖所有已存在窗口（含预览）仅有代码与部分 staging 证据，完整多屏/多 DPI 场景仍 NOT RUN。
- 鼠标手势继续强制关闭，不添加会打开它的设置入口；文本扩展、键盘重映射、窗口管理和域外功能保持关闭或不暴露。

旧 WebView 设置页已经拆掉；上述设置能力已做进 GPUI 七页，不要为补项接回 WebView。

## 热路径 / 空闲

已做：

- 进程优先级 `ABOVE_NORMAL`，不再把整个进程抬到 HIGH
- 鼠标钩子线程 `THREAD_PRIORITY_ABOVE_NORMAL`，不再 `TIME_CRITICAL`
- 无 `MouseActivityEvent` 订阅时，鼠标钩子不再为 EventBus 分配
- 有订阅时，点击经 `postDeferred` 再发事件
- 按键显示在无修饰键的普通字符上跳过一部分 `GetAsyncKeyState` 解析（按键显示当前配置是关的）
- 截图混合走整数和透明快路径
- 截图剪贴板复制改为 FIFO 异步 worker（#64），带 epoch 校验并保持保存 → 复制 → toast → 历史 → OCR 顺序；`copyToClipboard=false` 不入队，shutdown 排空并 join
- 演播室预览复用 scratch Mat
- 热角开启且光标不在角落时，轮询 160ms；停在角落仍 50ms。用户配置目前没有打开热角
- 文本扩展对 A–Z / 未按 Shift 的 0–9 不再走 `ToUnicodeEx`
- `UiGlass` 复用画刷，`UiTextDraw` 缓存 TextFormat

仍待：

- 有 `MouseActivityEvent` 订阅时，点击仍会投递到 UI 线程
- 文本扩展在非拉丁布局和带 Shift 的符号上仍走 `ToUnicodeEx`（文本扩展当前关闭）
- 热角若被打开，停在角落仍是 50ms 一轮
- 交互式截图 / 长截图与部署实例中捕获插件的端到端验收仍未运行。
- 对话框增强开着，日志噪音大；用户没要求关它，不要擅自关

## 功能计数（历史快照：截至 2026-12-21 21:06:16，2026-12-23 未重读）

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

- GPUI v2 已部署，设置 7 页与三窗主题/密度已实现；历史 Win32 四页仅作为回退路径说明，不再代表生产界面。
- 隔离 staging 已做设置七页截图与浅色/紧凑实窗检查，但真实生产逐页走查、真实 IME、多 DPI、底色/阴影/长文本等像素验收仍 NOT RUN。
- 仍需关注：多 DPI/混合缩放、Everything 真实路由、托盘检查更新、OCR 真实结果、导出/导入原生对话框、备份恢复重启路径。
- 图像描述模型会把搜索框说成重影或字体变了，必须以实际像素与窗口几何为准。

## 构建剩余风险

- vcpkg 工具树不完整，`deploy.ps1` 不能当日常入口
- 新增 `.cpp` 可能触发 CMake 重新配置
- `quick_dev.ps1` 默认会无 `--silent` 启动
- 测试 exe 需要把 `vcpkg_installed\x64-windows\bin` 加进 PATH，否则缺 `gtest.dll`
