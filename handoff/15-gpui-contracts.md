# GPUI 第一波接口契约盘点

写于 2026-12-21（UTC+8）。范围：只读核对现有 C++/Rust 实现，产出供 GPUI 迁移使用的接口契约；本文不代表 GPUI 已接入宿主。

当前日常进程仍是 Win32 原生入口：`NativeCommandWindow`、`ClipboardWindow`、`SettingsWindow` 和原生托盘；GPUI 仅有无窗口 C ABI 空壳，尚未被 CMake 或 `Tools3000.exe` 引用（`src/main.cpp:83-88`、`CMakeLists.txt:573-589`、`src/ui_gpui/src/lib.rs:5-23`、`handoff/13-gpui-migration.md:30-58`）。

## 0. 结论摘要

1. **启动器不能直接靠旧 `search.query` 迁移。** 普通字符串路径会调用 `querySearchService(..., autoStart=true)`，与“文件搜索只交给 Everything、不唤醒旧服务”冲突；只有显式 `app:` / `bm:` / `cmd:` 分支是纯离线路径（`src/search/SearchPlugin.cpp:1377-1432`、`src/search/SearchPlugin.cpp:1575-1596`）。现有 `NativeCommandWindow::refresh()` 才是日常启动器的真实契约（`src/ui/NativeCommandWindow.cpp:903-1098`）。
2. **剪贴板已有最完整的宿主接口。** `ClipboardManager` 负责 Win32 监听、Rust 持久化和系统剪贴板回写；`clipboard.*` MessageBridge 已覆盖查询、详情、粘贴、钉住、删除、分组、队列和窗口控制（`src/clipboard/ClipboardManager.h:81-160`、`src/main.cpp:2846-3412`）。
3. **设置写配置可复用，但窗口与事件层仍是 Win32。** 四页通过 `general.updateSettings`、`clipboard.updateSettings`、`search.saveSettings`、`capture.updateSettings`、`hotkey.rebind` 写配置；`window.*` 仍直接操作 `SettingsWindow`，`SettingsWindow::pushEventToFrontend()` 是空函数（`src/ui/SettingsWindow.cpp:854-990`、`src/main.cpp:2226-2260`、`src/ui/SettingsWindow.cpp:1008`）。
4. **托盘可以继续保留原生实现。** 菜单、溢出区、左键动作和退出链路都已存在；GPUI 只需要接收“显示启动器/剪贴板/设置”命令，不需要重写托盘（`src/tray/TrayIcon.cpp:776-923`、`src/tray/TrayIcon.cpp:1005-1161`、`src/main.cpp:1272-1296`）。
5. **当前 `t3k_gpui_*` 不能接热键。** `t3k_gpui_start()` 只设置原子标记，三个 toggle/show 函数为空；没有运行时、窗口、停止、事件或线程契约（`src/ui_gpui/src/lib.rs:5-23`）。

## 1. 启动器 / 搜索

### 1.1 数据来源

| 数据源 | 现有实现与输出 | GPUI 复用边界 |
| --- | --- | --- |
| 已安装应用 | `InstalledAppIndex` 扫描开始菜单、桌面、`shell:AppsFolder`、App Paths 和便携目录；索引上限 2048，TTL 10 分钟，过期后 SWR 后台刷新（`src/search/InstalledAppIndex.cpp:27-30`、`src/search/InstalledAppIndex.cpp:1322-1342`、`src/search/InstalledAppIndex.cpp:1370-1406`、`src/search/InstalledAppIndex.cpp:1414-1462`、`src/search/InstalledAppIndex.cpp:1626-1663`）。 | 可直接复用 C++ 单例；GPUI 不应另写一套应用扫描。 |
| 应用结果 DTO | 字段包括 `name/path/isDirectory/size/lastWriteTime/resultType/appSource/exactAliasMatch/launcherScore/matchRank/dedupStem/runCount/frecencyScore`（`src/search/InstalledAppIndex.cpp:1754-1769`）。 | 作为 `launcher.query` 结果行的基础结构。 |
| Frecency | `LauncherFrecencyStore` 持久化到数据根 `launcher_frecency.json`；分数为 `min(runCount,500)*100 + recencyBonus`，近期分档 500/350/180/40（`src/search/InstalledAppIndex.cpp:1846-1872`、`src/search/InstalledAppIndex.cpp:2032-2045`、`src/search/InstalledAppIndex.cpp:2063-2107`）。 | 空查询取 `topKeys()` 再映射应用；普通查询 `applyToResults()` 后按精确别名和 `launcherScore + min(frecency/200,40)` 排序（`src/ui/NativeCommandWindow.cpp:981-988`、`src/ui/NativeCommandWindow.cpp:1046-1058`）。 |
| 浏览器书签 | `BrowserBookmarkIndex` 支持 Edge/Chrome/Brave/Vivaldi/Chromium/Arc/360/QQ/Opera/Firefox；10 秒 stat 节流，单文件 8 MiB、Firefox 128 MiB、总计 8000 条（`src/search/BrowserBookmarkIndex.cpp:23-26`、`src/search/BrowserBookmarkIndex.cpp:473-538`、`src/search/BrowserBookmarkIndex.cpp:541-610`）。 | `bm:` / `b:` 显式书签搜索可复用；`b:\` / `b:/` 不抢占为书签（`src/search/BrowserBookmarkIndex.h:56-60`）。 |
| 系统命令 | `SystemCommandCatalog` 是静态白名单，只按 `commandId` 解析固定 executable/args，禁止把任意字符串交给 ShellExecute（`src/search/SystemCommandCatalog.h:3-9`、`src/search/SystemCommandCatalog.h:53-85`）。 | `cmd:` 查询复用 `searchCommandsToJson()`；执行复用 `executeWhitelistedCommand()`（`src/search/SystemCommandCatalog.cpp:768-822`）。 |
| 链接 / 下载规则 | `LinkOpenRules` 处理整段链接、显式搜索前缀、算式和网盘规则；`GhostDownloadBridge` 处理 `download:` / `ghd:` / `dl:` 与直接下载 URL（`src/search/LinkOpenRules.h:24-35`、`src/search/GhostDownloadBridge.h:68-85`）。 | 当前启动器在应用搜索前先尝试 `tryBuildShortcutResults()`；激活时按 `resultType/action/ruleId` 分流（`src/ui/NativeCommandWindow.cpp:1026-1030`、`src/ui/NativeCommandWindow.cpp:1156-1166`）。 |
| Everything | 解析顺序为 HKCU/HKLM App Paths、`C:\Program Files\Everything\Everything.exe`、`C:\Program Files (x86)\Everything\Everything.exe`；结果会缓存，包括空结果（`src/ui/NativeCommandWindow.cpp:184-224`）。 | 只复用 Everything，不接旧 `Tools3000_Service`。 |

应用噪音过滤和卸载行也属于启动器契约：默认隐藏卸载、帮助、文档、修复等噪音，只有查询点名对应词才露出；卸载项只在查询以 `卸载` / `uninstall` / `uninst` 开头、首行标题与输入完全相同且注册表命令唯一时插入（`src/search/InstalledAppIndex.cpp:1220-1251`、`src/ui/NativeCommandWindow.cpp:1069-1087`）。`notepad--` / `notepad++` 的精确匹配还要求标点签名一致，不能只比较去标点后的紧凑串（`src/search/SearchTextMatcher.h:86-115`、`src/search/InstalledAppIndex.cpp:1724-1747`）。

### 1.2 查询路由与 Everything

`diskServiceQuery()` 先认盘符路径和 UNC，再认前缀，避免把 `c:\` 当成 `c:` 内容搜索（`src/ui/NativeCommandWindow.cpp:91-143`、`src/search/SearchTextMatcher.h:145-176`）。

| 输入 | 现有行为 |
| --- | --- |
| `file:xxx` / `文件:xxx` | 生成 `file:xxx`，只显示 Everything 提示行（`src/ui/NativeCommandWindow.cpp:107-124`）。 |
| `f:xxx` | 去掉 `f:`，Everything 同时搜文件和文件夹；`f:\` / `f:/` 不当前缀（`src/ui/NativeCommandWindow.cpp:136-141`、`src/ui/NativeCommandWindow.cpp:227-239`）。 |
| `folder:xxx` / `文件夹:xxx` / `dir:xxx` | 规范为 `folder:xxx`（`src/ui/NativeCommandWindow.cpp:107-113`、`src/ui/NativeCommandWindow.cpp:131-134`）。 |
| `content:xxx` / `内容:xxx` / `文档内容:xxx` | 规范为 `content:xxx`（`src/ui/NativeCommandWindow.cpp:126-129`）。 |
| `c:xxx` | 启动器短前缀译为 `content:xxx`；`c:\` / `c：\` 仍是路径（`src/ui/NativeCommandWindow.cpp:94-100`、`src/ui/NativeCommandWindow.cpp:236-238`）。 |
| `D:\...` / UNC `\\...` | 原路径交给 Everything（`src/ui/NativeCommandWindow.cpp:94-105`、`src/ui/NativeCommandWindow.cpp:230-234`）。 |
| `ext:` `path:` `parent:` `size:` `date:` `regex:` `code:` `doc:` `pic:` `dm:` | 规范成对应 `前缀:剩余`（`src/ui/NativeCommandWindow.cpp:107-119`）。 |
| Ctrl+Enter | 非剪贴板模式时用输入框**原文**调用 `openEverything()`；失败直接返回，不隐藏窗口；成功才隐藏（`src/ui/NativeCommandWindow.cpp:1119-1123`、`src/ui/NativeCommandWindow.cpp:1539-1542`）。 |
| 普通 Enter / 点击 Everything 提示行 | 激活当前行；Everything 行动行调用 `openEverything(row.path)`（`src/ui/NativeCommandWindow.cpp:1137-1140`、`src/ui/NativeCommandWindow.cpp:1821-1827`）。 |

Everything 调用形式是 `Everything.exe -search "..."`，查询中的双引号、CR、LF 会被替换为空格（`src/ui/NativeCommandWindow.cpp:241-258`）。找不到 Everything 时，文件查询行动作为 `noop`，窗口保持打开（`src/ui/NativeCommandWindow.cpp:1001-1018`）。

### 1.3 刷新、激活、关闭、焦点、IME、悬停

| 契约 | 现有实现 |
| --- | --- |
| 呼出 / 切换 | Alt+Space 入口最终调用 `NativeCommandWindow::toggleSearch()`；已可见且在前台时隐藏，否则 `show(false)`（`src/ui/NativeCommandWindow.cpp:752-759`）。`show()` 捕获前台窗口、异步 warmup 应用索引和卸载命令、置顶显示、强制前台、聚焦自绘输入窗并刷新（`src/ui/NativeCommandWindow.cpp:826-901`）。 |
| 刷新 | 每次 `commitInputText()` 后 `refresh()`；刷新把 `m_selected` 置 0，并在结束后重置悬停门控（`src/ui/NativeCommandWindow.cpp:1288-1307`、`src/ui/NativeCommandWindow.cpp:903-907`、`src/ui/NativeCommandWindow.cpp:1093-1097`）。 |
| 空查询 | 默认分类 `app` 取 frecency 最近应用并显示“最近打开”；`file` 显示 Everything 提示；`bookmark` 列书签（`src/ui/NativeCommandWindow.cpp:968-989`）。 |
| 选择 | 上下键、滚轮移动；`Alt+1..9` 直接激活；点击行先选中再激活；Enter 激活当前选择（`src/ui/NativeCommandWindow.cpp:1525-1542`、`src/ui/NativeCommandWindow.cpp:1821-1859`）。 |
| 激活动作 | 非 Everything/paste/uninstall 行先 `recordRun()`；支持 Everything、剪贴板粘贴、卸载命令、Ghost Download、链接规则和普通 `ShellExecuteExW`（`src/ui/NativeCommandWindow.cpp:1125-1166`）。 |
| 关闭 | Esc、`WM_CLOSE`、再次热键切换都走 `hide()`；隐藏时停止动画/焦点/文件重试定时器并清掉 IME composition（`src/ui/NativeCommandWindow.cpp:769-787`、`src/ui/NativeCommandWindow.cpp:1538`、`src/ui/NativeCommandWindow.cpp:1937-1939`）。 |
| 失焦关闭 | `/search/hideOnBlur` 默认 true；显示后 250ms 内不因失焦关闭，IME/文本输入宿主不算外部窗口；抢不到前台时最多重试 8 次，期间检测到外部点击才隐藏（`src/ui/NativeCommandWindow.cpp:70-72`、`src/ui/NativeCommandWindow.cpp:1860-1879`、`src/ui/NativeCommandWindow.cpp:1909-1931`）。 |
| 悬停门控 | 呼出和刷新后记录光标原点；只有移动超过 `max(4, SM_CXDRAG/SM_CYDRAG)` 才允许悬停改选中，避免静止光标抢走键盘选择（`src/ui/NativeCommandWindow.cpp:732-750`、`src/ui/NativeCommandWindow.cpp:1815-1819`）。 |
| IME | 自绘输入窗处理 `WM_IME_*`，组合串画在输入框，结果串提交查询；候选窗跟光标，`m_placingIme` 防 `ImmSet*Window` 同步重入（`src/ui/NativeCommandWindow.cpp:1347-1387`、`src/ui/NativeCommandWindow.cpp:1670-1713`）。 |
| 几何 | 宽 640 dip，行高 52 dip，查询区高 56 dip，最多显示 8 行，高度随结果数变化（`src/ui/NativeCommandWindow.cpp:47`、`src/ui/NativeCommandWindow.cpp:716-723`、`src/ui/NativeCommandWindow.cpp:805-823`）。 |

**GPUI 必须补的差异：** 当前 `kMaxVisibleRows = 8`，且 `appendJsonRows()` 到 8 行就停止；新 GPUI 启动器要求超过 8 条后可滚动，因此查询层不能继续把结果硬截到 8 条（`src/ui/NativeCommandWindow.cpp:47`、`src/ui/NativeCommandWindow.cpp:910-914`、`handoff/14-gpui-scope.md:15-20`）。

### 1.4 可复用 C++ 面与缺口

| 能力 | 当前可复用项 | 缺口 / 建议 |
| --- | --- | --- |
| 显示 / 隐藏 | 公有 `toggleSearch()/hide()/isVisible()`（`src/ui/NativeCommandWindow.h:19-24`）。 | 没有公有 query/activate 面；`refresh()/activateIndex()/openLegacySearch()` 都是私有（`src/ui/NativeCommandWindow.h:39-45`）。 |
| 应用 / frecency | `warmupAsync()/searchLocalApps()/appsForNormalizedKeys()`，`topKeys()/applyToResults()/recordRun()`（`src/search/InstalledAppIndex.h:105-122`、`src/search/InstalledAppIndex.h:170-196`）。 | 需要 host façade 或 `launcher.query` 消息把这些组合成与 `NativeCommandWindow::refresh()` 一致的 DTO。 |
| 书签 / 命令 | `searchLocalBookmarks()`、`searchCommandsToJson()`、`executeWhitelistedCommand()`（`src/search/BrowserBookmarkIndex.h:82-86`、`src/search/SystemCommandCatalog.h:68-85`）。 | 可直接调用；不要走普通 `search.query` 的服务路径。 |
| Everything | `diskServiceQuery()/everythingSearchText()/everythingExe()/openEverything()` 已实现（`src/ui/NativeCommandWindow.cpp:91-143`、`src/ui/NativeCommandWindow.cpp:184-258`）。 | 这些位于匿名命名空间，Rust/其他模块不可直接调用；需要暴露 `launcher.openEverything` 或把启动器查询整体搬到 host façade。 |
| 现有消息 | `search.toggle` 可切启动器；`search.toggleInFolder` 当前也调用同一路径（`src/main.cpp:1495-1510`）。 | `search.hide` 仍调用旧 `SearchWindow::hide()`，而该函数是空实现，无法隐藏原生启动器（`src/main.cpp:1511-1516`、`src/ui/SearchWindow.cpp:14-24`）。 |
| 旧搜索消息 | `search.query` 的显式 `app:` / `bm:` / `cmd:` 分支可离线复用（`src/search/SearchPlugin.cpp:1377-1432`）。 | 普通查询会 `querySearchService(..., true)`，不能用于 GPUI 日常启动器（`src/search/SearchPlugin.cpp:1575-1596`）。 |

## 2. 剪贴板与外侧预览

### 2.1 调用链与 Rust 内核

当前链路是：`ClipboardWindow` → `ClipboardManager` → `tools3000_clipboard_rs` 静态库 → `history.t3k` / `blobs/`。`ClipboardManager::initialize()` 在 UI 线程创建 `HWND_MESSAGE` 监听窗、读取配置、启动后台编码线程并调用 `t3k_clip_init()`（`src/clipboard/ClipboardManager.h:85-89`、`src/clipboard/ClipboardManager.cpp:957-1100`）。主进程初始化后把变更通知接到 `ClipboardWindow::pushEventJson()`（`src/main.cpp:2700-2705`）。

| Rust FFI | 用途 |
| --- | --- |
| `t3k_clip_init/shutdown/flush_pending` | 存储生命周期与刷盘（`src/clipboard/ClipboardRustFfi.h:13-15`）。 |
| `t3k_clip_add_item` | 写入文本、图片、HTML/RTF、来源应用、大小和保留策略（`src/clipboard/ClipboardRustFfi.h:17-29`）。 |
| `t3k_clip_query_json_v2` | 当前实际查询接口；C++ 在 `.cpp` 内单独声明，公共头文件尚未声明 v2（`src/clipboard/ClipboardManager.cpp:8-14`、`src/clipboard/ClipboardManager.cpp:2140-2156`、`src/clipboard/rust_clipboard/src/ffi.rs:121-149`）。 |
| `t3k_clip_get_item_json` | 取完整文本、`htmlFile`、`rtfFile`（`src/clipboard/ClipboardRustFfi.h:38`、`src/clipboard/rust_clipboard/src/model.rs:114-170`）。 |
| `t3k_clip_toggle_pin/delete_item/delete_items_batch/update_item_text` | 钉住、删除、编辑（`src/clipboard/ClipboardRustFfi.h:39-42`）。 |
| 分组 / 清空 / 统计 | `list/create/rename/delete_group`、`set_items_group`、`clear_history`、`prune`、`stats`（`src/clipboard/ClipboardRustFfi.h:44-53`）。 |

Rust 返回的 `char*` 由 `consumeRustJsonString()` 复制后立即 `t3k_clip_free_string()`；GPUI 不应直接持有 Rust 字符串指针（`src/clipboard/ClipboardManager.cpp:379-383`）。

### 2.2 列表 DTO

`ClipboardManager::queryItems()` 返回页对象；未初始化或失败时返回空页（`src/clipboard/ClipboardManager.cpp:2140-2156`）。Rust 页结构为：

- 页级：`total`、`matched`、`pinnedCount`、`hiddenPinnedCount`、`items`（`src/clipboard/rust_clipboard/src/store.rs:246-263`）。
- C++ 额外附加 `appMeta`（`src/clipboard/ClipboardManager.cpp:2149-2153`）。
- 条目：`id`、`kind`、`preview`、`hasRichText`、`groupId`、`charCount`、`lineCount`、`imageFile`、`imageWidth`、`imageHeight`、`sourceApp`、`colorHex`、`byteSize`、`createdAt`、`updatedAt`、`pinned`、`copyCount`；完整详情才包含 `text`、`htmlFile`、`rtfFile`（`src/clipboard/rust_clipboard/src/model.rs:114-170`）。
- `kind` 为 `text/image/files/color`（`src/clipboard/rust_clipboard/src/model.rs:12-38`）。

UI 当前一次查询 120 条，搜索词按空白拆分后所有词都必须命中；来源应用和颜色也参与搜索索引（`src/ui/ClipboardWindow.cpp:924-1008`、`src/clipboard/rust_clipboard/src/store.rs:204-243`、`src/clipboard/rust_clipboard/src/model.rs:101-111`）。

### 2.3 列表、缩略图、预览和动作

| 契约 | 现有实现 |
| --- | --- |
| 筛选 / 分组 | 全部 / 文本 / 图片 / 文件 / 颜色；列表按今天 / 昨天 / 日期分组（`src/ui/ClipboardWindow.cpp:1209-1220`、`src/ui/ClipboardWindow.cpp:904-921`）。 |
| 行内容 | 图片显示尺寸标题和缩略图；文件显示首个文件名与数量；颜色显示色值；文本预览会去 ANSI、展平并截到 96 个宽字符；元信息含类型、相对时间、来源应用、钉住状态（`src/ui/ClipboardWindow.cpp:933-1001`）。 |
| 缩略图 | 只在绘制可见图片行时加载，列表用 160 dip，外侧预览用 640 dip；按 id 缓存，查询后裁掉不再使用的项（`src/ui/ClipboardWindow.cpp:871-901`、`src/ui/ClipboardWindow.cpp:1304-1333`、`src/ui/ClipboardWindow.cpp:1516-1526`）。 |
| 单击 / 双击 | 单击在 `singleClickPaste=true` 时粘贴；双击始终粘贴（`src/ui/ClipboardWindow.cpp:1628-1656`）。 |
| 粘贴语义 | `pasteIndex()` 先解析目标前台窗口，按 `hideOnPaste` 隐藏，再按 `plainTextByDefault` / `autoPaste` 调 `activateItem()`（`src/ui/ClipboardWindow.cpp:1109-1120`）。`activateItem()` 对图片写 PNG、文件写 CF_HDROP、文本可带 HTML/RTF，最后异步发送 Ctrl+V（`src/clipboard/ClipboardManager.cpp:2691-2745`）。 |
| 键盘 | Enter 粘贴，Shift+Enter 纯文本；Esc 关闭；上下选择；Ctrl+P 钉住；查询为空时 Delete 删除，否则删除查询字符（`src/ui/ClipboardWindow.cpp:1697-1728`）。 |
| 右键菜单 | 粘贴、纯文本粘贴、复制、钉住/取消钉住、文件或图片的“打开所在位置”、删除（`src/ui/ClipboardWindow.cpp:1155-1180`）。 |
| 搜索 / IME | 自绘搜索框，输入后立即 `reloadItems()`；IME 组合串显示在搜索框，候选窗定位在搜索框下方，并有 `m_placingIme` 重入锁（`src/ui/ClipboardWindow.cpp:836-869`、`src/ui/ClipboardWindow.cpp:1765-1813`）。 |
| 悬停门控 | 与启动器相同：显示、查询变化、筛选变化后重置光标原点，超过系统拖拽阈值才允许悬停（`src/ui/ClipboardWindow.cpp:1037-1061`、`src/ui/ClipboardWindow.cpp:1616-1627`）。 |
| 失焦隐藏 | `hideOnBlur` 默认 true；显示后 200ms 内不隐藏，钉住、拖动、尺寸调整、刚结束拖拽和粘贴后 1200ms 宽限期都不隐藏（`src/ui/ClipboardWindow.h:185-213`、`src/ui/ClipboardWindow.cpp:1814-1831`）。 |

### 2.4 440×560 与外侧预览几何

- 默认尺寸 `440×560 dip`；配置读取会夹到宽 `360..480`、高 `420..1600`（`src/clipboard/ClipboardManager.h:44-68`、`src/clipboard/ClipboardManager.cpp:987-995`、`src/clipboard/ClipboardManager.cpp:1185-1188`）。
- `follow_mouse` 模式在光标所在显示器工作区水平居中，纵向约为工作区的 38% 处（`src/ui/ClipboardWindow.h:126-148`、`src/ui/ClipboardWindow.cpp:709-735`）。
- 预览目标行优先悬停行，否则选中行（`src/ui/ClipboardWindow.cpp:1413-1416`）。
- 预览宽 `292 dip`；图片高 `328 dip`，其他高 `180 dip`（`src/ui/ClipboardWindow.cpp:1470-1473`）。
- 默认放在剪贴板右缘外 `8 dip`；右侧放不下则翻到左缘外 `8 dip`，再按工作区 4 dip 边距夹紧（`src/ui/ClipboardWindow.cpp:1475-1492`）。
- 预览窗使用 `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT`，放置时 `SWP_NOACTIVATE`，不抢焦点（`src/ui/ClipboardWindow.cpp:1430-1447`、`src/ui/ClipboardWindow.cpp:1494-1496`）。
- 图片预览显示适配图片和标题；其他类型显示元信息与完整文本（控制序列仍隐藏），正文自动换行（`src/ui/ClipboardWindow.cpp:1500-1548`）。

### 2.5 现有 MessageBridge 接口

| 方法 | 契约 |
| --- | --- |
| `clipboard.getSettings` | 返回完整 `ClipboardSettings`（`src/main.cpp:2846-2879`）。 |
| `clipboard.updateSettings` | 部分字段更新；写回配置、热更新监听/热键/几何，禁用时清队列并隐藏窗口（`src/main.cpp:2882-3003`）。 |
| `clipboard.query` | `query/kind/groupId/limit/offset/excludePinned` → 页 DTO（`src/main.cpp:3006-3016`）。 |
| `clipboard.getItem` | `id` → `{success,item}`（`src/main.cpp:3018-3022`）。 |
| `clipboard.pasteItem` | `id/plainTextOnly/autoPaste/hideAfter/oneShot`；host 负责解析粘贴目标、隐藏和删除（`src/main.cpp:3024-3056`）。 |
| `clipboard.togglePin/deleteItem/deleteItems/updateItemText` | 对应 Rust 操作（`src/main.cpp:3270-3295`）。 |
| `clipboard.showWindow/hideWindow` | 当前仍硬编码调用 `ClipboardWindow::toggle()/hide()`；`showWindow` 实际是 toggle，不是无条件 show（`src/main.cpp:3400-3412`）。 |
| `clipboard.captureFixedPlacement/resetPlacement` | 当前仍硬编码 Win32 几何（`src/main.cpp:3414-3475`）。 |
| `clipboard.setActivePreviewTarget` | 当前把目标 id 写入 Win32 `ClipboardWindow`，供上下文贴图使用（`src/main.cpp:3344-3377`）。 |

**粘贴目标必须由 host 保留。** 当前 `ClipboardWindow::show()` 在显示前捕获前台窗口，之后优先用当前有效前台，再回退到之前前台；GPUI 窗口不应把自己的 HWND 当粘贴目标（`src/ui/ClipboardWindow.cpp:451-463`、`src/ui/ClipboardWindow.cpp:505-514`）。

## 3. 设置

### 3.1 配置写入机制

- `ConfigManager::set()` 使用 JSON Pointer，失败或类型不匹配时由调用方兜底；`mergePatch()` 用 RFC 7396 合并并保护 `/search/pipeToken`（`src/core/config/ConfigManager.h:53-80`、`src/core/config/ConfigManager.cpp:494-555`）。
- 写配置先更新内存并递增版本，再标记脏；后台刷盘窗口为 200ms，机械盘为 800ms（`src/core/config/ConfigManager.cpp:346-361`、`src/core/config/ConfigManager.cpp:407-423`）。
- `MessageBridge::handleMessage()` 接受 `{"id":..,"method":..,"params":..}`，同步 handler 在调用线程执行；异步 handler 的 responder 可能在工作线程返回（`src/core/ipc/MessageBridge.h:79-98`、`src/core/ipc/MessageBridge.cpp:1063-1135`、`src/core/ipc/MessageBridge.cpp:1516-1549`）。
- `pushEvent()` 在当前调用线程同步调用所有 event pusher；GPUI 注册的 pusher 必须只复制事件并切回 GPUI UI 线程，不能直接操作窗口（`src/core/ipc/MessageBridge.cpp:1690-1705`）。

### 3.2 常规页

| UI 项 | 配置键 | 代码默认值 | 写法 | 语义 |
| --- | --- | --- | --- | --- |
| 语言 | `/general/language` | 设置页 `auto`；启动器 `preferChinese()` 缺省按 `zh-CN` | `general.updateSettings {language}`（`src/ui/SettingsWindow.cpp:791-798`、`src/ui/SettingsWindow.cpp:854-866`、`src/ui/NativeCommandWindow.cpp:64-67`）。 | 即时：`UiI18n::setConfiguredLanguage()`、`Logger::setLanguage()`（`src/core/ipc/MessageBridge.cpp:3502-3505`）。 |
| 开机自动启动 | `/general/autoStart` | false | 设置页先读 `autoStart.get`，写入 `general.updateSettings {autoStart}`（`src/ui/SettingsWindow.cpp:800-805`、`src/ui/SettingsWindow.cpp:869-873`）。 | 即时更新计划任务；效果在下次登录（`src/core/ipc/MessageBridge.cpp:3395-3404`、`src/core/ipc/MessageBridge.cpp:3485-3495`）。 |
| 隐藏托盘图标 | `/general/hideTrayIcon` | false | `general.updateSettings {hideTrayIcon}`（`src/ui/SettingsWindow.cpp:806`、`src/ui/SettingsWindow.cpp:876-880`）。 | 即时：配置观察者切到 UI 线程后增删通知区图标（`src/tray/TrayIcon.cpp:290-329`）。 |
| 托盘左键 | `/general/trayLeftClickAction` | `screenshot` | `general.updateSettings {trayLeftClickAction}`（`src/ui/SettingsWindow.cpp:807-812`、`src/ui/SettingsWindow.cpp:883-891`）。 | 即时：每次托盘点击读取，支持 `screenshot/open_settings/open_menu/double_click`（`src/tray/TrayIcon.cpp:830-902`）。 |
| 日志级别 | `/general/logLevel` | `info` | `general.updateSettings {logLevel}`（`src/ui/SettingsWindow.cpp:814-820`、`src/ui/SettingsWindow.cpp:894-903`）。 | 即时调用 `applyLogLevel()`（`src/core/ipc/MessageBridge.cpp:3507`）。 |
| 退出 Tools3000 | 无配置键 | — | `quitApp()` 找 `Tools3000_MessageWindow` 并投递 `WM_CLOSE`（`src/ui/SettingsWindow.cpp:993-996`）。 | 立即进入宿主退出链路。 |

### 3.3 剪贴板页

读取统一来自 `ClipboardManager::getSettings()`，不是逐项读 JSON（`src/ui/SettingsWindow.cpp:822-832`）。

| UI 项 | 配置键 | 代码默认值 | 写法 | 语义 |
| --- | --- | --- | --- | --- |
| 启用历史 | `/clipboard/enabled`，并镜像 `/plugins/clipboard/enabled` | true | `clipboard.updateSettings {enabled}`（`src/ui/SettingsWindow.cpp:906-934`、`src/main.cpp:2885-2886`）。 | 即时：更新内存、监听注册、热键；禁用时清队列并隐藏（`src/clipboard/ClipboardManager.cpp:1191-1236`、`src/main.cpp:2986-3001`）。 |
| 记录图片 | `/clipboard/captureImages` | true | 同上（`src/clipboard/ClipboardManager.cpp:974`、`src/main.cpp:2892`）。 | 后续采集即时生效。 |
| 记录文件 | `/clipboard/captureFiles` | true | 同上（`src/clipboard/ClipboardManager.cpp:975`、`src/main.cpp:2893`）。 | 后续采集即时生效。 |
| 选中后自动粘贴 | `/clipboard/autoPaste` | true | 同上（`src/clipboard/ClipboardManager.cpp:972`、`src/main.cpp:2890`）。 | 下次粘贴即时读取。 |
| 单击即粘贴 | `/clipboard/singleClickPaste` | true | 同上（`src/clipboard/ClipboardManager.cpp:980`、`src/main.cpp:2906-2908`）。 | 下次点击即时读取。 |
| 粘贴后关闭 | `/clipboard/hideOnPaste` | true | 同上（`src/clipboard/ClipboardManager.cpp:978`、`src/main.cpp:2900-2902`）。 | 下次粘贴即时读取。 |
| 失焦后关闭 | `/clipboard/hideOnBlur` | true | 同上（`src/clipboard/ClipboardManager.cpp:977`、`src/main.cpp:2897-2899`）。 | 下次失焦即时读取。 |
| 最多条数 | `/clipboard/maxItems` | 100，夹到 20..5000 | 同上（`src/clipboard/ClipboardManager.cpp:969`、`src/clipboard/ClipboardManager.cpp:1177`）。 | 即时 `t3k_clip_prune()`（`src/clipboard/ClipboardManager.cpp:1238-1240`）。 |
| 最多天数 | `/clipboard/maxDays` | 30，夹到 0..3650 | 同上（`src/clipboard/ClipboardManager.cpp:970`、`src/clipboard/ClipboardManager.cpp:1178`）。 | 即时 prune。 |
| 打开热键 | `/hotkeys/Toggle Clipboard` | `Win+V` | 设置页用 `hotkey.rebind {name:"Toggle Clipboard",hotkey}`（`src/ui/SettingsWindow.cpp:832`、`src/ui/SettingsWindow.cpp:986-990`）。 | 即时卸载/重注册并持久化；失败回滚运行时热键（`src/core/ipc/MessageBridge.cpp:3096-3205`）。 |

`ClipboardManager::updateSettings()` 会把剪贴板配置与插件开关一次 `mergePatch` 落盘，并推送 `clipboard:settingsChanged`（`src/clipboard/ClipboardManager.cpp:1198-1266`）。

### 3.4 搜索页

| UI 项 | 配置键 | 代码默认值 | 写法 | 语义 |
| --- | --- | --- | --- | --- |
| 默认分类 | `/search/defaultCategory` | `app` | `search.saveSettings {defaultCategory}`，fallback 为 `ConfigManager::mergePatch({search...},"/search")`（`src/ui/SettingsWindow.cpp:834-843`、`src/ui/SettingsWindow.cpp:937-960`、`src/search/SearchPlugin.cpp:2147-2151`）。 | 即时：启动器每次刷新读取（`src/ui/NativeCommandWindow.cpp:74-76`、`src/ui/NativeCommandWindow.cpp:968-970`）。 |
| 启动器热键 | `/hotkeys/Toggle Search` | `Alt+Space` | `hotkey.rebind`（`src/ui/SettingsWindow.cpp:840-841`、`src/ui/SettingsWindow.cpp:986-990`）。 | 即时重注册并持久化（`src/core/ipc/MessageBridge.cpp:3096-3205`）。 |
| 拼音搜索 | `/search/pinyinEnabled` | 设置页显示默认 true；启动器实际缺省按有效语言：中文 true、非中文 false | `search.saveSettings {pinyinEnabled}`（`src/ui/SettingsWindow.cpp:842`、`src/search/SearchPlugin.cpp:2165-2167`、`src/search/SearchQueryConfigUtils.h:18-31`）。 | 即时：下次应用查询读取（`src/ui/NativeCommandWindow.cpp:78-81`、`src/ui/NativeCommandWindow.cpp:1046-1048`）。 |
| 失焦后关闭启动器 | `/search/hideOnBlur` | true | `search.saveSettings {hideOnBlur}`（`src/ui/SettingsWindow.cpp:843`、`src/search/SearchPlugin.cpp:2204-2206`）。 | 即时：焦点消息读取（`src/ui/NativeCommandWindow.cpp:70-72`、`src/ui/NativeCommandWindow.cpp:1860-1877`）。 |

### 3.5 截图页

| UI 项 | 配置键 | 代码默认值 | 写法 | 语义 |
| --- | --- | --- | --- | --- |
| 截图热键 | `/hotkeys/Screenshot` | `Shift+Win+S` | `hotkey.rebind`（`src/ui/SettingsWindow.cpp:845-846`、`src/ui/SettingsWindow.cpp:986-990`）。 | 即时重注册并持久化。 |
| 复制到剪贴板 | `/capture/copyToClipboard` | true | `capture.updateSettings`，fallback `mergePatch({capture...},"/capture")`（`src/ui/SettingsWindow.cpp:847`、`src/ui/SettingsWindow.cpp:963-982`）。 | 下次截图即时生效（`src/capture/PluginEntry.cpp:102-111`）。 |
| 保存文件 | `/capture/saveToFile` | true | 同上（`src/ui/SettingsWindow.cpp:848`、`src/capture/PluginEntry.cpp:107`）。 | 下次截图即时生效。 |
| 包含鼠标 | `/capture/includeCursor` | false | 同上（`src/ui/SettingsWindow.cpp:849`、`src/capture/PluginEntry.cpp:109`）。 | 下次截图即时生效。 |
| 自动识别窗口 | `/capture/autoDetectWindow` | true | 同上（`src/ui/SettingsWindow.cpp:850`、`src/capture/PluginEntry.cpp:111`）。 | 下次截图即时生效。 |

`capture.updateSettings` 校验字段后一次 `mergePatch` 到 `/capture`；当前四页开关不需要重启（`src/capture/PluginEntry.cpp:1496-1602`）。

### 3.6 关闭、隐藏与退出

- 设置窗默认结构尺寸 `860×640`；上次几何存在 `/ui/settingsWindow/{x,y,width,height,dpi}`，隐藏时持久化（`src/ui/SettingsWindow.h:14-23`、`src/ui/SettingsWindow.cpp:382-416`）。
- `WM_CLOSE` 只调用 `hide()`，不销毁进程；随后确保托盘存在并提示“已收到系统托盘”（`src/ui/SettingsWindow.cpp:1285-1297`）。
- `SettingsWindow::close()` 也只是 `hide()`（`src/ui/SettingsWindow.cpp:1019-1021`）。
- 当前原生关闭路径**不读取** `/general/minimizeToTray`，始终隐藏；GPUI 不应凭空把关闭改成退出（`src/ui/SettingsWindow.cpp:1285-1297`、`handoff/10-config.md:39-40`）。
- 退出只应走设置页按钮、托盘“退出 Tools3000”或 `app.quit`，最终投递宿主 `WM_CLOSE`（`src/ui/SettingsWindow.cpp:993-996`、`src/main.cpp:2170-2173`、`src/main.cpp:2318-2323`）。

## 4. 托盘 / 热键 / `--silent` / 启动 / 退出

### 4.1 热键

| 热键 | 默认 | 注册与动作 |
| --- | --- | --- |
| Toggle Search | `Alt+Space` | 从 `/hotkeys/Toggle Search` 读取，空值禁用，非法值回退 Alt+Space；受搜索插件开关控制；动作切 `NativeCommandWindow`（`src/main.cpp:1437-1478`）。 |
| Toggle Clipboard | `Win+V` | 从 `ClipboardSettings.hotkey` 读取；禁用剪贴板时注销；动作切 `ClipboardWindow`（`src/clipboard/ClipboardManager.h:44-47`、`src/clipboard/ClipboardManager.cpp:968`、`src/main.cpp:2717-2738`）。 |
| Screenshot | `Shift+Win+S` | 设置页通过 `hotkey.rebind` 修改（`src/ui/SettingsWindow.cpp:845-846`、`src/ui/SettingsWindow.cpp:986-990`）。 |

### 4.2 托盘菜单与左键

原生菜单固定包含设置、截图、录屏、动态贴图分组子菜单、搜索、历史剪贴板、非提权时的“以管理员身份重启”、退出；不再追加“暂停手势”（`src/tray/TrayIcon.cpp:1005-1113`、`src/tray/TrayIcon.h:34-44`）。

| 菜单 ID / 动作 | 宿主行为 |
| --- | --- |
| `OpenSettings` | `showSettingsWindow()`（`src/main.cpp:1276`）。 |
| `Screenshot` | 发布 `ActionTriggerScreenshotEvent`（`src/main.cpp:1279`）。 |
| `Recording` | 发布 `ActionToggleRecordingEvent`（`src/main.cpp:1280`）。 |
| `Search` | `NativeCommandWindow::toggleSearch()`（`src/main.cpp:1281-1283`）。 |
| `Clipboard` | `ClipboardWindow::toggle()`（`src/main.cpp:1284-1286`）。 |
| `RestartElevated` | 写 `/general/runAsAdmin=true`，启动 `runas` 后继进程，再关闭当前宿主（`src/main.cpp:1288-1295`、`src/main.cpp:431-450`）。 |
| `Exit` | 向消息窗投递 `WM_CLOSE`（`src/main.cpp:1277`）。 |
| 贴图子菜单 2000..2299 | 调 `capture.pasteAsPin` / `capture.pinGroupControl`，不经过 GPUI（`src/tray/TrayIcon.cpp:1129-1156`）。 |

左键动作读取 `/general/trayLeftClickAction`：`screenshot`、`open_settings`、`open_menu`、`double_click`；双击或键盘选择直接打开设置（`src/tray/TrayIcon.cpp:809-903`）。

托盘创建前把当前 exe 对应通知区记录的 `IsPromoted` 写为 0，并在创建后定时收进溢出区（`src/tray/TrayIcon.cpp:476-482`、`src/tray/TrayIcon.cpp:519-522`、`src/tray/TrayIcon.cpp:527-597`）。

### 4.3 启动与 `--silent`

- 宿主先创建隐藏消息窗并初始化 `MainThreadDispatcher`，再初始化子系统，最后进入 `GetMessageW/TranslateMessage/DispatchMessageW` 主循环（`src/main.cpp:911-928`、`src/main.cpp:966-972`）。
- 正常启动只驻留托盘，不弹设置；设置从托盘或热键打开（`src/main.cpp:962-964`）。
- `--silent` / `--autostart` 在单实例检测阶段直接返回，不唤醒已有实例的设置窗（`src/main.cpp:1111-1115`）。
- `--show-search` 当前打开原生启动器（`src/main.cpp:3971-3976`）。
- `quietBoot` 会跳过启动立即更新检查，并把首次周期检查延后（`src/main.cpp:3995-4004`）。

### 4.4 退出链路

托盘退出、设置退出和 `app.quit` 都是向 `Tools3000_MessageWindow` 投递 `WM_CLOSE`；消息窗处理 `WM_CLOSE/WM_DESTROY` 时卸载热键、刷新输入状态并 `PostQuitMessage(0)`（`src/main.cpp:1277`、`src/main.cpp:2170-2173`、`src/main.cpp:4446-4477`）。主循环退出后先 flush 配置，再按托盘 → 窗口 → 剪贴板 → 插件 → 热键 → 配置/日志的顺序清理（`src/main.cpp:975-987`、`src/main.cpp:4021-4084`）。

## 5. 现有 `t3k_gpui_*` 空壳与宿主缺口

| 缺口 | 证据 | 影响 |
| --- | --- | --- |
| `t3k_gpui_start()` 没有创建 GPUI runtime | 只做 `STARTED.swap(true)` 后返回 1（`src/ui_gpui/src/lib.rs:5-14`）。 | 不能把热键切过去。 |
| toggle/show 全空 | `t3k_gpui_toggle_launcher/toggle_clipboard/show_settings` 函数体为空（`src/ui_gpui/src/lib.rs:16-23`）。 | 没有窗口生命周期。 |
| 没有 stop/hide/event/command ABI | `lib.rs` 仅导出四个函数（`src/ui_gpui/src/lib.rs:7-23`）。 | 无法安全退出、回传事件或接收 host 响应。 |
| 冒烟窗是独立 blocking bin | `application().run(...)` 位于 `main()`（`src/ui_gpui/src/smoke.rs:24-40`），crate 同时产出 staticlib/rlib 和 smoke bin（`src/ui_gpui/Cargo.toml:9-19`）。 | 不能直接在宿主 UI 线程调用，否则会吞掉 Win32 主循环。 |
| CMake 未接 GPUI | Host 源列表仍是 Win32 窗口，依赖仍是原 Rust staticlib target（`CMakeLists.txt:573-589`、`CMakeLists.txt:352-369`）。 | 当前 exe 不含 GPUI。 |
| 启动器核心不可外部调用 | `refresh/activateIndex/openLegacySearch` 为私有；Everything helper 在匿名命名空间（`src/ui/NativeCommandWindow.h:39-45`、`src/ui/NativeCommandWindow.cpp:39-40`、`src/ui/NativeCommandWindow.cpp:91-258`）。 | Rust 无法直接复用，必须加 host façade 或消息。 |
| `search.hide` 指向空壳 | 调用 `SearchWindow::hide()`，而后者为空（`src/main.cpp:1511-1516`、`src/ui/SearchWindow.cpp:19-24`）。 | GPUI 切换前必须先修路由。 |
| 剪贴板窗口控制硬编码 Win32 | `clipboard.showWindow/hideWindow`、固定几何、预览目标都直接调 `ClipboardWindow`（`src/main.cpp:3344-3475`）。 | 需要把“窗口控制”与“数据/动作”分离。 |
| 设置窗口控制硬编码 Win32 | `window.*` 直接调 `SettingsWindow`（`src/main.cpp:2226-2260`）。 | GPUI 设置窗需要独立 window id/命令路由。 |
| 事件推送没有 GPUI 接收者 | 仓库中没有 `registerEventPusher()` 的实际注册点；`pushEvent()` 只同步调用已注册 pusher（`src/core/ipc/MessageBridge.cpp:1647-1705`）。 | `clipboard:updated`、`settings:navigate`、`appearance:changed` 目前不会进入 GPUI。 |
| 设置前端事件入口为空 | `SettingsWindow::pushEventToFrontend()` 空实现（`src/ui/SettingsWindow.cpp:1008`）。 | 不能依赖旧设置窗转发事件。 |
| 公共 FFI 头缺 v2 查询声明 | v2 只在 `.cpp` 手写声明（`src/clipboard/ClipboardManager.cpp:8-14`）。 | 新 Rust 侧若直接走 FFI 容易漏掉 `excludePinned` 参数。 |
| 旧托盘动作仍残留手势入口 | `tray.action` 仍接受 `pauseGesture`，托盘回调枚举也仍有该项，但原生菜单不显示（`src/main.cpp:2288-2289`、`src/tray/TrayIcon.h:34-44`、`src/tray/TrayIcon.cpp:1105-1113`）。 | GPUI 不应把该动作重新暴露给用户。 |

## 6. 建议的最小 C ABI

### 6.1 设计原则

1. **保留 Win32 宿主主循环。** 托盘、热键、剪贴板监听、插件和 `MainThreadDispatcher` 都绑定当前 UI 线程；GPUI smoke 的 `application().run()` 是阻塞调用，不能直接占用该线程（`src/main.cpp:911-928`、`src/main.cpp:966-972`、`src/ui_gpui/src/smoke.rs:24-40`、`src/core/events/MainThreadDispatcher.cpp:26-43`）。
2. **GPUI 窗口单独一个 UI 线程。** `t3k_gpui_start()` 应非阻塞创建 runtime/thread 并返回；所有 GPUI 窗口操作排到该线程。宿主线程不得直接调用 GPUI 对象。
3. **C++ 对象和 HWND 不跨 ABI。** 只传 UTF-8 JSON、窗口 id（`launcher/clipboard/settings`）、请求 id 和错误码。粘贴目标由 host 在显示剪贴板前捕获并内部保存（`src/ui/ClipboardWindow.cpp:451-463`、`src/ui/ClipboardWindow.cpp:511-514`）。
4. **GPUI → host 走异步 request/response。** 大数据响应不塞进固定返回值缓冲区；host 处理后再用 command 回送。`MessageBridge` 同步/异步线程模型决定 host 收到 request 后还需切回 `MainThreadDispatcher`（`src/core/ipc/MessageBridge.h:39-40`、`src/core/ipc/MessageBridge.cpp:1516-1549`）。
5. **事件回调只做转发。** `pushEvent()` 可能在任意线程调用 pusher；回调必须复制字符串并 post 到 GPUI UI 线程，不能触碰窗口（`src/core/ipc/MessageBridge.cpp:1690-1705`）。同理，host 收到 GPUI 事件后也不能直接操作 Win32。

### 6.2 最小导出面

建议首波只保留以下导出，窗口细节全部放进 JSON command/event：

```c
typedef void (*T3kGpuiEventFn)(void* user, const char* event_json);

// 非阻塞；创建 GPUI UI 线程。重复调用返回 already-started。
int32_t t3k_gpui_start(T3kGpuiEventFn event_cb, void* user);

// 线程安全、非阻塞；command_json 由实现复制。
int32_t t3k_gpui_post_command(const char* command_json);

// 幂等；从宿主线程调用，投递停止并 join GPUI UI 线程。
void t3k_gpui_stop(void);

// 可选但建议：ABI 版本，宿主启动时校验。
uint32_t t3k_gpui_abi_version(void);
```

现有三个空壳可保留为 host 侧便捷包装，但不应成为唯一接口：例如 `t3k_gpui_toggle_launcher()` 内部只是 post `{"cmd":"launcher.toggle"}`（当前空壳见 `src/ui_gpui/src/lib.rs:16-23`）。

### 6.3 最小 command / event 契约

| 方向 | 消息 | 必要字段 / 语义 |
| --- | --- | --- |
| host → GPUI | `launcher.show/toggle/hide` | 无 HWND；host 负责在显示前捕获前台和 warmup（`src/ui/NativeCommandWindow.cpp:826-901`）。 |
| host → GPUI | `launcher.results` | `requestId/rows/everythingAvailable`；行 DTO 沿用应用/书签/命令结果，不再硬截 8 条。 |
| GPUI → host | `launcher.query` | `requestId/query/category`；host 用现有索引、frecency、书签、命令和 Everything 路由生成结果。 |
| GPUI → host | `launcher.activate` | `requestId/rowId` 或完整 action DTO；host 执行 frecency、Everything、链接规则、命令和卸载。 |
| host → GPUI | `clipboard.show/toggle/hide` | host 在 show 前保存粘贴目标；hide 由 GPUI 回传或 host 失焦策略触发。 |
| GPUI → host | `clipboard.query/getItem/pasteItem/togglePin/deleteItem` | 直接映射现有 `clipboard.*` MessageBridge；host 返回 JSON response 事件。 |
| host → GPUI | `clipboard.updated` | 来自 `ClipboardManager::notifyChanged()`；GPUI 只刷新可见列表（`src/clipboard/ClipboardManager.cpp:2122-2137`）。 |
| host → GPUI | `settings.show/hide/navigate` | `windowId="settings"`、`page`；不再调用 Win32 `SettingsWindow`。 |
| GPUI → host | `settings.get/update` | 映射 `config.getAll/config.get`、`general.updateSettings`、`clipboard.updateSettings`、`search.saveSettings`、`capture.updateSettings`、`hotkey.rebind`。 |
| host → GPUI | `appearance.changed/settings.navigate` | 现有 `appearance:changed`、`settings:navigate` 事件改名或原样转发（`src/core/ipc/MessageBridge.cpp:3520-3533`、`src/main.cpp:3953-3962`）。 |
| host → GPUI | `shutdown` | 宿主退出前停止接收命令、隐藏窗口并等待 in-flight response。 |

### 6.4 线程 / 事件循环边界

| 操作 | 允许线程 | 约束 |
| --- | --- | --- |
| Win32 托盘、热键、`ClipboardManager` 监听、插件、`ConfigManager` 回调 | 宿主 UI 线程 | 当前主循环和 `MainThreadDispatcher` 的所有权线程（`src/main.cpp:922`、`src/main.cpp:969-972`、`src/core/events/MainThreadDispatcher.cpp:38-43`）。 |
| GPUI 窗口创建、显示、隐藏、渲染、输入法 | GPUI UI 线程 | 由 `t3k_gpui_start()` 创建，`application().run()` 只能在该线程运行（`src/ui_gpui/src/smoke.rs:24-40`）。 |
| `t3k_gpui_post_command()` | 任意线程 | 必须线程安全、非阻塞、复制输入缓冲区。 |
| GPUI event callback | GPUI UI 线程或 runtime 回调线程 | 只复制 JSON；若要操作 host，必须 post 到 `MainThreadDispatcher`。 |
| host request handler | 先 post 到宿主 UI 线程 | 不在 GPUI 线程直接调用 Win32；异步 MessageBridge responder 回来后再 post 响应。 |
| `t3k_gpui_stop()` | 宿主 UI 线程 | 不能在 GPUI 线程自 join；必须在插件/剪贴板/配置销毁前完成（`src/main.cpp:4048-4084`）。 |

`MainThreadDispatcher::post()` 在 owner thread 会内联执行，跨线程回调若担心重入应使用 `postDeferred()`；两者都把任务最终交给宿主消息窗 drain（`src/core/events/MainThreadDispatcher.cpp:65-93`、`src/core/events/MainThreadDispatcher.cpp:158-175`、`src/main.cpp:4221-4225`）。

## 7. 建议的第一波落地顺序

1. 先编出并验证独立 GPUI smoke；在冒烟窗成功前保留所有 Win32 热键入口（`handoff/13-gpui-migration.md:108-123`、`handoff/11-do-not.md:11`）。
2. 增加 host façade / command-event 桥，先修复 `search.hide` 路由，并把启动器查询从 `NativeCommandWindow.cpp` 抽成可调用契约（`src/main.cpp:1511-1516`、`src/ui/NativeCommandWindow.cpp:903-1098`）。
3. 优先迁移剪贴板：数据与动作 MessageBridge 已齐全，只需替换窗口控制和事件接收；严格保持 440×560、右/外侧 8 dip、292 宽预览（`src/main.cpp:2846-3412`、`src/ui/ClipboardWindow.cpp:1470-1496`）。
4. 再迁移启动器：复用现有索引/排序/Everything helper，取消 8 行硬截并加入滚动（`src/ui/NativeCommandWindow.cpp:47`、`src/ui/NativeCommandWindow.cpp:910-914`）。
5. 最后迁移四页设置：复用现有配置消息，补齐 GPUI event pusher 和 `settings.navigate`，关闭只隐藏、退出仍走宿主 `WM_CLOSE`（`src/ui/SettingsWindow.cpp:1285-1297`、`src/core/ipc/MessageBridge.cpp:1647-1705`）。
