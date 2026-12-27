# 乾坤对照 Win顺打磨与生产部署（PR #87–#91）

写于 2026-12-27（Asia/Shanghai）。分支 `qiankun/winshun-batch`（合并提交 `7ca950471cf6d03d25f517f88b6e34dcddb91804`）加修复提交 `cb99fbef97b23a7aa8e4e10f1accce23b7302c9a`。PR [#87](https://github.com/zsrmoyanzsr/Tools3000/pull/87)、[#88](https://github.com/zsrmoyanzsr/Tools3000/pull/88)、[#89](https://github.com/zsrmoyanzsr/Tools3000/pull/89)、[#90](https://github.com/zsrmoyanzsr/Tools3000/pull/90)、[#91](https://github.com/zsrmoyanzsr/Tools3000/pull/91) 全部合并，`integration/gpui` 当前 HEAD `88c43633a6b993ac21713b51f63b241aa31cb7c3`（tree `ac749410f0f0be184b8ad478b20db653cd846087`，与本地修复提交 tree 一致）。

## 结论

- 已实际拉取并核对竞品 **Win顺**（GitHub `LingCore/WinShun`，v0.99.29，C++/Qt，MIT，2545 stars）的 README，把可取之处与缺口落进乾坤，共合并 5 个 PR（4 个并行功能 + 1 个集成修复）。
- 本轮新增：剪贴板拼音全拼/首字母搜索、系统命令目录 37 → 176 条（含 7 个安全开关）、Markdown 预览代码块语法高亮、启动器搜索历史与快捷操作、通用查询混排系统命令与命令标题修复。
- 全部 C++/Rust 测试通过，隔离私有桌面实机验收通过（含新功能截图），新版本已部署到 `deploy_dist` 并以计划任务 `\Tools3000\Autorun for Admin`（`--silent`）启动：**PID 23096**，2026-12-27 23:55:21 启动，0 error / 0 warning，空闲 WS 3.0 MB / Private 71.3 MB。
- 对照笔记：`D:\project\grok\tools3000\.tools3000-test-cache\qiankun-vs-winshun.md`；Win顺 README 原文：`...\.tools3000-test-cache\winshun-readme.md`。

## Win顺可取之处与乾坤取舍

| Win顺 特性 | 乾坤本轮处理 |
| --- | --- |
| NTFS MFT 索引、拼音/同音字、`!` / `\|` / 引号/通配符/ext:/size:/dm: 语法、全文命中行 | 已有（359 万条实测：中文文件名 ~123ms、拼音 14–20ms、同音字 9–13ms、通配符/ext/正则 12–24ms、全文 137–171ms） |
| 剪贴板拼音搜索 | 本轮补齐：PR #87（全拼 + 首字母，`pinyin_data.rs` 由 `UnicodePinyinData.h` 生成） |
| ~1200 个系统设置页 + 系统开关 | 本轮扩充到 176 条：PR #88（104 个 `ms-settings:` 页 + 28 控制面板/管理工具 + 7 个安全动作：静音/音量加/音量减/锁屏/显示桌面/保持唤醒 1 小时/取消；**无**关机/重启/睡眠/休眠/注销） |
| 搜索历史（时钟按钮 + Ctrl+↑/↓） | 本轮补齐：PR #90（历史下拉、删除/清空、循环回填、激活记录） |
| 搜索面板筛选/排序/大图/预览 | 已有；本轮补 Markdown 代码块高亮（PR #89）与 Ctrl+S 排序循环、Ctrl+Shift+Enter 管理员、Ctrl+Shift+C 复制路径、Ctrl+C 复制文件（PR #90） |
| 任务栏搜索框、双击 Ctrl、表格预览、本机 Office 预览 | 已有（任务栏 pill 默认禁用，仅显式开启；Office 复用本机 LibreOffice/GenOffice） |
| 30+ 插件、云备份、AI、资源管理器集成、对话框内搜索、MCP/CLI、多语言 | 不在本轮：乾坤已有 CLI/MCP、对话框增强、8 语言；其余按既有范围不扩；已舍去功能（手势/热角、Keycast、QuickLook、TextExpander、WindowKit/窗口切换、FileLocksmith、Picasa Viewer、remote/remote_boost、问题反馈、在线更新网关）**不得恢复** |

## 本轮改动

### PR #87 剪贴板拼音搜索（`feat/clipboard-pinyin`）

- 新增 `src/ui_gpui/src/pinyin_data.rs`（397 音节 + 3756 汉字，源自 `src/service/UnicodePinyinData.h`），提供 `char_pinyin` / `pinyin_full` / `pinyin_initials`。
- `clipboard_model.rs`：`visible_items()` 在原有子串匹配未命中时，对纯 ASCII 字母词按需做全拼/首字母回退；中文词保持原子串匹配；多词 AND、类型/置顶/来源过滤不变；每字段拼音结果缓存。
- 测试：`tests/clipboard_model.rs` 与模型单测覆盖 `ndbg`/`niandubaogao`/`wx`/`weixin`、多词混合、无关拼音不误命中、同音异字不命中、source_app 命中。

### PR #88 系统命令目录扩充（`feat/qiankun-system-commands`）

- `src/search/SystemCommandCatalog.cpp`：`kBuiltinCommands` 37 → 176 条；原有 37 条 id 全部保留。
- 104 个 `ms-settings:` 设置页、28 个控制面板/管理工具、7 个安全系统动作（`execFile=nullptr`，直接执行：`mute`/`volup`/`voldown`/`lock`/`showdesktop`/`awake60`/`awakeoff`）。
- 每条含唯一 id、中英文标题、别名（中文/英文/全拼/首字母）、`commandHint`、`iconHint`、`supportsRunAs`。
- 测试：`SystemCommandCatalogTest.ExpandedCatalogCoversSettingsAndSafeActions`、`SearchesByChineseEnglishPinyinAndInitials`。

### PR #89 Markdown 预览代码块高亮（`feat/qiankun-markdown-highlight`）

- `launcher_preview.rs`：新增 `CodeSpanKind` / `CodeSpan`、`normalize_code_language`、`highlight_code_line`（纯函数、无新依赖、严格无损还原原行）；覆盖 rust/python/js/ts/json/c/cpp/csharp/java/go/sql/powershell/bash/css/html 与通用回退。
- `launcher.rs`：`MarkdownBlock::Code` 使用 `code_line_text` 按 `Palette` 语义 token 着色，并与搜索词高亮按字节区间拆分叠加；代码行保持 `whitespace_nowrap`。
- 测试：10 个单测覆盖各语言着色、别名归一化、无损还原、未知语言/空行安全、Unicode、fenced code block 语言保留。

### PR #90 启动器搜索历史与快捷操作（`feat/qiankun-search-history`）

- 宿主 `launcher.getHistory` / `recordHistory` / `removeHistory` / `clearHistory`（worker 线程，转发 `search.*` 历史 handler，服务未启动时安全降级）。
- 模型：`LauncherHistoryItem`、`parse_history_response`、`normalize_history_items`（trim/去重/上限 30）、`HistoryCycleState`（Ctrl+↑/↓ 循环回填）。
- UI：搜索框右侧 `HISTORY` 时钟按钮 + 下拉（点击/上下键/Home/End/Enter/Esc/滚轮/单项 ×/Delete/清空历史）；与筛选/排序菜单互斥；`activate_index` / `activate_everything` 激活时记录非空查询。
- 快捷操作：`Ctrl+Shift+Enter` 管理员运行（不支持时页脚提示）、`Ctrl+Shift+C` 复制路径、`Ctrl+C` 无选区时复制文件（宿主 `launcher.action` 新增 `copyFile` 白名单，`WinUtils::copyFileToClipboard` CF_HDROP）、`Ctrl+1..9` 打开第 N 项、`Ctrl+S` 排序循环（相关度 → 修改时间降序 → 升序 → 相关度）。
- `PROTOCOL.md` 与 `host_smoke` mock 同步。

### PR #91 集成修复（`feat/qiankun-command-mix-fix`）

合并 #87–#90 后联调发现并修复：

1. **通用查询不混排系统命令**：`LauncherBackend::query` 只有显式 `cmd:` 才返回命令，GPUI 搜“蓝牙/静音/音量/锁屏”搜不到。现在 `category` 为 `all`/`app`、非显式 `app:` 且 `SystemCommandCatalog::shouldMixLauncherInGeneralQuery(query)` 为真时追加 `searchCommandsToJson`，与原生 SearchPlugin 路径一致；`file` 分类与 `app:` 显式查询不混入。
2. **命令标题被路径截断**：`launcherRowsFromJson` 的 `displayTitle` 把 `/` 后当文件名叶子，`静音 / 取消静音` 被截成 `取消静音`。现在 `resultType == "command"` 保留完整标题。
- 测试：`LauncherBackendTest.GeneralQueryMixesSystemCommandsWithoutCmdPrefix`。

## 构建与测试（最终二进制，2026-12-27 23:40–23:50）

构建目录 `C:\tmp\wt-qiankun-winshun-build`，VS2022 x64 Release，`TOOLS3000_ENABLE_GPUI=ON`，Cargo target `C:/tmp/wt-qiankun-history-build/ui_gpui-target`。目标：`Tools3000 Tools3000_Service Plugin_Search Plugin_Capture Plugin_DialogEnhancer Tools3000Tests_Search Tools3000Tests_Core Tools3000Tests_Capture Tools3000Tests_Dialog Tools3000Tests_Ui` 全部成功。

| 测试 | 结果 |
| --- | --- |
| `Tools3000Tests_Search` | **147 / 147 通过** |
| `Tools3000Tests_Core` | **211 通过 / 4 跳过**（215） |
| `Tools3000Tests_Capture` | **334 通过 / 3 跳过**（337） |
| `Tools3000Tests_Dialog` | **31 / 31 通过** |
| `Tools3000Tests_Ui` | **108 通过 / 6 跳过**（114） |
| Rust `cargo +nightly test --locked --offline`（同树合并提交） | lib **237 通过 / 1 ignored**；host_smoke 41；clipboard_model 24；launcher_model 29；settings_model 19；theme 23；0 失败 |
| `rustfmt --check`、`git diff --check` | 通过 |

## 隔离实机验收（私有桌面，不抢前台）

脚本：`D:\project\grok\tools3000\.tools3000-test-cache\qiankun-acceptance-winshun.ps1` 与 `qiankun-acceptance-winshun-new.ps1`（用 Windows PowerShell 5.1 运行；`PostMessageW` 修正中文输入）。

1. **主验收**（产物 `...\qiankun-acceptance-winshun-final\`，exit 0）：13 项搜索全过（中文文件名 132ms、拼音首字母 15ms、同音字 7–10ms、全拼 16ms、通配符 17ms、ext 16ms、正则 12ms、全文 txt/md/docx/pdf/xlsx 141–149ms）；搜索面板 920×650、预览 960×620；本机 Office 缓存 PDF/PNG；Alt+Space 与 Double+Ctrl 隐藏/显示；任务栏 pill 未创建；`ProductName='乾坤'`；设置窗标题 `乾坤设置`。
2. **新功能验收**（产物 `...\qiankun-acceptance-winshun-final-new\`，exit 0）：
   - `21-search-bluetooth.png`：搜“蓝牙”返回 `蓝牙和设备 cmd://bluetooth`、`蓝牙设备（控制面板） cmd://bthprops`、`蓝牙文件传送.LNK`。
   - `22-search-mute.png`：搜“静音”首项 `静音 / 取消静音`（`cmd://mute`，COMMAND 徽标），标题不再被截断。
   - `24-history-dropdown.png`：历史下拉含 `notes` 与“清空历史”；激活后真实 `service_user_data\Search History.csv` 含 `notes`（脚本 finally 已恢复备份）。
   - `26-preview-markdown-highlight.png`：Markdown TOC + `powershell` 代码块 `Get-ChildItem -Recurse` 语法高亮。

## 生产部署与运行核对

- 部署前备份：`D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\qiankun-20261227-232322\`（`deploy_dist` 52 文件，旧版 `Tools3000.exe` `72995ABE…`、`Tools3000Core.dll` `18D45B09…`，`config.before.json`）。
- 从构建目录复制 6 个二进制到 `D:\project\grok\tools3000\deploy_dist`；6 个 locale 文件哈希一致未动；`deploy_dist` 仍为 **52 个文件**（Capture / Search / DialogEnhancer 三个插件）。
- 部署后哈希：
  - `Tools3000.exe` `AF5672DFC73AD33A5D2346C4B7D67AB77CB0C3DD344D5BBCDB183AA0BD20E79A`（15,253,504 字节，`ProductName='乾坤'`，`FileDescription='乾坤 Desktop Search & Productivity Toolkit'`，`FileVersion=1.6.27.0`）
  - `Tools3000Core.dll` `1E57060A1891D800D2D4DBE9D46ED8D6563C3A8A4EEDDA5F0C41CA4DC15E78F0`
  - `Tools3000_Service.exe` `6A08B663FA9D6A61F77E9B66E52BD0A4301EA0D0EAA6C6321952216D70F02FEE`
  - `plugins\Plugin_Capture.dll` `80C197EF7A6930D57D325AD5DC31A03400B5F48A1C47540861D15B0412F77C5B`
  - `plugins\Plugin_Search.dll` `3FD981DCFE597DAE6293D5DFB3A8623B87EADEC95BC93BD83D6A1DD22AA1D21B`
  - `plugins\Plugin_DialogEnhancer.dll` `EFE9FB0C0B9314D191D8D08DA4D1DE6193F6F853F03433F8221048E992F30AA1`
- 启动：`Start-ScheduledTask -TaskPath '\Tools3000\' -TaskName 'Autorun for Admin'`（动作 `deploy_dist\Tools3000.exe --silent`，工作目录 `deploy_dist`）。
- 启动后核对（23:55:21 起）：
  - 进程：仅 `Tools3000.exe` **PID 23096** 一个；`Tools3000_Service` 进程数 0（按需）；WS 3.0 MB、Private 71.3 MB、45 线程、477 句柄。
  - 日志新增 74 行：`乾坤 v1.6.27 启动`、`Toggle Search=Alt+Space id=1`、`Toggle Search Double Ctrl=Double+Ctrl`、`Toggle Spotlight=Double+Alt`、`任务栏搜索框已禁用（默认不创建任务栏悬浮窗）`、`GPUI host runtime starting: mode=auto, generation=1`、`GPUI ready: capabilities=0x7`、`程序启动完成，进入消息循环`；**0 error / 0 warning**。
  - 窗口：仅隐藏窗口（`Zed::PlatformWindow`、`Tools3000_MessageWindow`、overlay/IME 等），无可见前台窗口，无 `Tools3000_TaskbarSearchBox`。
  - 真实配置 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` SHA-256 `27B6D8F9098F37A21C313EE3261229A64940A888C4D46D1E630DB56EB2A9FD85`，部署前后与 `config.before.json` 一致；`Toggle Search=Alt+Space`、`Toggle Spotlight=Double+Alt`、`qiankunDoubleCtrlMigration=true`、`qiankunAltSpaceRestoreMigration=true`、插件仅 capture/clipboard/dialog_enhancer/search/spotlight 开启。

## 未验证项与边界

- 未在生产桌面合成按键或弹出生产窗口（遵守不抢前台约束）；动态证据来自与部署 exe 同 tree 的隔离私有桌面验收。
- 未做真实前台人工走查与 24h 长稳；未逐页打开全部 104 个 `ms-settings:` URI（个别 Win11 专有页在 Win10 上可能回落设置首页）；未真实触发 7 个安全动作（避免改变当前会话，由白名单/检索单测覆盖）。
- 未测真实剪贴板图片/文本的拼音搜索手动输入（模型与集成测试覆盖）；未在真实搜索服务下验证历史读写与 CF_HDROP 粘贴到资源管理器（宿主转发既有 handler 与 `WinUtils::copyFileToClipboard`）。
- 未做 Win顺 的其他能力（30+ 插件、云同步、AI、资源管理器集成、对话框内搜索等）；已舍去功能保持不恢复。

## 回退

1. 关闭生产实例（向 `Tools3000_MessageWindow` 发送 `WM_CLOSE` 或正常退出）。
2. 从 `deploy-backups\qiankun-20261227-232322\deploy_dist` 还原 52 个文件到 `deploy_dist`，必要时还原 `config.before.json` 到真实配置路径。
3. 重新执行计划任务 `\Tools3000\Autorun for Admin`。