# 搜索与 Everything

Alt+Space 打开 `Tools3000_NativeCommand`。默认分类是应用。文件不走 Tools3000 自己的索引服务。

Everything 解析顺序（`everythingExe()`，结果会缓存）：

1. `HKCU` / `HKLM` 的 `App Paths\Everything.exe`
2. `C:\Program Files\Everything\Everything.exe`
3. `C:\Program Files (x86)\Everything\Everything.exe`

本机实际存在的是第 3 条。不要改去调 WPS 目录里的 Everything。

打开方式：`Everything.exe -search "..."`。查询里的引号和换行会换成空格。

## 前缀

判断函数：`diskServiceQuery`（`NativeCommandWindow.cpp`）。  
冒号同时接受 ASCII `:` 和全角 `：`（`SearchTextMatcher.h`）。

**必须先认盘符路径。** `c:` 是内容搜索短前缀，`c:\` / `c：\` 是盘符。`isDriveLetterPathPrefix` 先执行。全角盘符如 `c：\`、`b：\foo` 也要认成路径。

会交给 Everything 的查询：

| 用户输入 | 交给 Everything 的文本 |
| --- | --- |
| `file:xxx` / `文件:xxx` | `file:xxx` |
| `f:xxx` | `xxx`（文件和文件夹一起，`bothNames`） |
| `folder:xxx` / `文件夹:xxx` / `dir:` | `folder:xxx` |
| `content:xxx` / `内容:xxx` / `文档内容:xxx` | `content:xxx` |
| `c:xxx` | `content:xxx`（启动器把短前缀 `c:` 译成 Everything 的 `content:`） |
| `D:\...` 或 UNC `\\...` | 原路径 |
| `ext:` `path:` `parent:` `size:` `date:` `regex:` `code:` `doc:` `pic:` `dm:` | 规范成对应 `前缀:剩余` |

`f:` 后面如果紧跟 `\` 或 `/`，不当成 `f:` 前缀。

命中文件查询后，启动器只显示一行提示，例如「在 Everything 中搜索 …」。回车或点这一行就 `openEverything`。找不到 Everything 时显示「未找到 Everything」，动作为 `noop`，窗口保持打开。

UNC 路径：`isFilesystemPath` 认 `X:\` 和 `\\`。`diskServiceQuery` 的盘符判断覆盖 `X:\`；UNC 是否总能走进 Everything 提示行，要以当时 `refresh()` 分支为准。今晚没有专门测 UNC。

## Ctrl+Enter

`VK_RETURN` 且 Ctrl 按下、并且当前不是剪贴板模式：调用 `openLegacySearch()`。  
`openLegacySearch()` 用当前输入原文打开 Everything。打开失败则直接 return，**不** `hide()`。打开成功才隐藏搜索框。

普通 Enter 激活当前行。若当前行本身就是 Everything 提示行，也会打开 Everything。

## 其它启动器前缀

这些不走 Everything：

- 空查询：最近打开的应用
- `app:` / `flow:`：只搜应用
- `bm:` / `b:`：书签。`b:\` 这种后面跟斜杠的不当成书签前缀
- `cmd:`：系统命令
- 普通字符串：应用搜索，可带拼音

启动器不展示 `.url` 网页文档链接。

## 应用排序签名

实现：`src\search\SearchTextMatcher.h`

1. `compactAlphaNumLower`：ASCII 小写后，只留 `a-z`、`0-9`、以及 `>= 0x80` 的字节。标点被剥掉。
2. 标点签名：同样先 ASCII 小写，再按顺序留下被 compact 剥掉的字符。
3. 紧凑串相同之后，精确命中还要求 `sameStrippedNonAlphaNumSignature` 为真。

因此：

- 查询 `notepad--`，签名 `--`，Notepad-- 才能精确靠前
- 查询 `notepad++`，签名 `++`，Notepad++ 才能精确靠前
- 查询 `notepad`，签名空，Notepad 精确；`notepad--` / `notepad++` 因签名不同，不能靠紧凑串相同冒充精确
- 策展别名仍按原规则，例如 `7zip` 对 7-Zip，`npp` 对 Notepad++

索引期缓存 `stemCompact` / `aliasesCompact`，查询时不要再每键给别名做 compact 分配。

启动器最终排序：先 `exactAliasMatch`，再 `launcherScore` 加有上限的 frecency（最多 +40）。名称完全匹配应压过“只是常用”。

`refresh()` 每次把 `m_selected` 置 0。

`Tools3000Tests_Search` 含上述签名用例。2026-12-21 14:02 在本机重跑：**123/123 通过**。运行方法见 [06-build-deploy-test.md](06-build-deploy-test.md)。

## 应用索引归并（2026-12-21）

开始菜单里多个快捷方式可以指向同一个 exe，但名称和参数不同。例如：

- `微信输入法.lnk`、`AI 录音笔.lnk`、`隔空传送.lnk` 都指向 `wetype_update.exe`
- `Cursor.lnk` 与 `Grok Build.lnk` 都指向 `Cursor.exe`
- `LibreOffice.lnk` 与 `LibreOffice (故障排查模式).lnk` 都指向 `soffice.exe`

旧逻辑只要目标 exe 相同就并成一条，先扫到的名字留下。本机目录顺序下，「微信输入法」被收成「AI 录音笔」，搜 `微信输入法` / `wetype` 只能看到录音笔。

现在的规则：

- 同路径仍归并
- 同显示名仍归并
- 按目标 exe 归并只用于**跨源**、并且至少一侧名字等于 exe 主名（开始菜单「Visual Studio Code」对 App Paths「Code.exe」）
- 同一来源、名字不同的快捷方式各自保留
- `*_update` / `*updater` 视为包装器，不拿来当归并键，也不提取成搜索别名
- 桌面和公共桌面的 `.lnk` 也会进索引，来源记为 `desktop`

「微信输入法」另有策展别名：`wetype`、`wechat input`、`weixin input`。中文策展词改为精确匹配，避免「微信」误贴到「微信输入法」。

## 卸载行

日常搜应用时不插入卸载行。只有查询去掉前导空白后以 `卸载` / `uninstall` / `uninst` 开头，并且同时满足下面三条，才插入注册表卸载命令：

1. 当前结果第一行标题和输入框全文完全一致（忽略大小写）
2. 第一行本身不是卸载项
3. `findUninstallCommand(应用名)` 找到唯一命令

注册表 `DisplayName` 经常带版本，例如 `Notepad-- 版本 3.8.0`、`Everything 1.4.1.1032 (x86)`。匹配规则：全等，或者「应用名 + 空格或左括号 + 后面出现数字或『版本』」。多条同时命中则放弃，避免误卸。

卸载命令后台预扫（`prefetchUninstallCommands`）。启动器第一次显示时就会预扫。`feature-use.json` 里 `search.uninstall` 目前 count 为 0。

`shouldHideAppFromLauncher`：默认隐藏卸载快捷方式，以及帮助、手册、文档、网站、发行说明、FAQ、教程、许可、修复、故障排查、安装附加组件这类启动噪音。查询以 `卸载` / `uninstall` 开头时才露出卸载项；其它噪音要等查询点名对应词才露出，例如搜 `help` 才看到 `IDM Help`，搜 `故障排查` 才看到 `LibreOffice (故障排查模式)`。卸载名认前缀和后缀，例如 `卸载微信`、`WeGame卸载`、`Uninstall Node.js`。`BCUninstaller` 这种产品名本身带 Uninstaller 的仍保留。帮助类过滤按词边界匹配，避免 `helpndoc` 被 `help` 误伤。没有把裸词 `docs` 当成噪音，以免误伤 Google Docs 这类应用名。

## 不要做的搜索改动

- 不要把 `file:` 重新接到 `SearchPipeClient` 或叫醒 `Tools3000_Service`
- 不要为了文件排序去改 MFT / 索引内核
- 不要让 `c:\` 走进 `c:` 内容前缀
- 不要在找不到 Everything 时先关掉搜索框
