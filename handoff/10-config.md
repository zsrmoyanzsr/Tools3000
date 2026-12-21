# 配置路径和重要键

## 路径

数据根（当前部署方式）：

`C:\Users\Admin\AppData\Local\Tools3000`

| 用途 | 路径 |
| --- | --- |
| 主配置 | `C:\Users\Admin\AppData\Local\Tools3000\config\config.json` |
| 配置备份 | 同目录 `config.json.bak`、`config_backup.json` |
| 日志 | `C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log` |
| 功能计数 | `C:\Users\Admin\AppData\Local\Tools3000\stats\feature-use.json` |
| 启动器 frecency | `C:\Users\Admin\AppData\Local\Tools3000\launcher_frecency.json` |
| 剪贴板历史 | `C:\Users\Admin\AppData\Local\Tools3000\clipboard\history.t3k` |
| 剪贴板图片 | `C:\Users\Admin\AppData\Local\Tools3000\clipboard\blobs\` |
| 更新目录 | `C:\Users\Admin\AppData\Local\Tools3000\updates\` |

`deploy_dist` 旁没有 `portable.flag`，所以不会改用 exe 旁边的 `data`。

不要用 PowerShell `ConvertTo-Json` 重写整个 `config.json`。

## 当前文件里实际有的关键值

读于 2026-12-21 21:40。缺键不等于功能关闭，缺键走代码默认值。

**general**

- `autoStart`: true
- `theme`: system
- `accentColor`: blue
- `keycastEnabled`: false
- `showOnboarding`: false
- `trayIconTheme`: system
- 没有 `hideTrayIcon` → 默认 false，托盘显示
- 没有 `language` → 启动器 `preferChinese()` 在缺省时按中文；设置页语言默认 `"auto"`
- 没有 `logLevel` → 代码默认 `info`，本轮启动日志为 info
- 没有 `trayLeftClickAction` → 默认 `screenshot`
- 没有 `minimizeToTray` → 关闭设置仍走隐藏，不是退出

**search**

- `enabled`: true
- `defaultCategory`: `app`
- `hideOnBlur`: true
- `hideOnOpen`: true
- `externalApiEnabled`: false
- `lastKnownTotalRecords`: 2050958
- `pipeToken`: 有值。不要无故改
- 没有 `pinyinEnabled` → 设置页默认 true

**clipboard**

- `enabled`: true
- `singleClickPaste`: true
- 没有 `windowWidthDip` / `windowHeightDip` → 440 / 560

**gesture**

- `enabled`: false
- `paused`: false

**plugins**

开启：capture、clipboard、dialog_enhancer、dialogenhancer、search、spotlight  
关闭：file_locksmith、gesture、keyboard_remapper、keycast、picasa_viewer、quick_look、remote、remote_boost、text_expander、window_manager

**hotkeys**

- `Screenshot`: `Shift+Win+S`
- `Pin Paste`: 空
- 没有写出 `Toggle Search` / `Toggle Clipboard` 时，代码默认 `Alt+Space` / `Win+V`

**quicklook**

- `enabled`: false

**ui.settingsWindow**（上次打开设置时保存的几何）

- x 730, y 317, width 1100, height 750, dpi 96

**update**

- 没有 `channel` → 默认 `local`

## 代码默认、但当前文件没写的键

| 键 | 默认 | 含义 |
| --- | --- | --- |
| `/general/hideTrayIcon` | false | 隐藏托盘 |
| `/general/trayLeftClickAction` | `screenshot` | 托盘左键 |
| `/general/language` | 启动器缺省按中文；设置页 `auto` | 界面语言 |
| `/general/logLevel` | `info` | 日志级别 |
| `/clipboard/windowWidthDip` | 440 | 剪贴板宽 |
| `/clipboard/windowHeightDip` | 560 | 剪贴板高 |
| `/clipboard/maxItems` | 100 | 最多条数 |
| `/clipboard/maxDays` | 30 | 最多天数 |
| `/search/pinyinEnabled` | true | 拼音 |
| `/hotkeys/Toggle Search` | `Alt+Space` | 启动器 |
| `/hotkeys/Toggle Clipboard` | `Win+V` | 剪贴板 |
| `/update/channel` | `local` | 更新通道 |
| `/capture/copyToClipboard` | true | 截图后复制 |
| `/capture/saveToFile` | true | 截图后保存 |

## 开机与托盘登记

- 计划任务：`\Tools3000\Autorun for Admin` → `deploy_dist\Tools3000.exe --silent`
- 通知区：`HKCU\Control Panel\NotifyIconSettings` 下对应 `deploy_dist\Tools3000.exe` 的 `IsPromoted = 0`

## 改配置时

- 能通过设置页改的，优先走设置页或 MessageBridge
- 必须手改 JSON 时，只改目标键，保留其它键
- 改完若进程在跑，多数项要看代码是即时读取还是要重启。热键类通常走 `hotkey.rebind`
- 改 `autoStart` 会动计划任务，不要同时写注册表 Run
