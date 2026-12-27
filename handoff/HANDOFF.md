# 乾坤（Qiankun）交接入口

> **乾坤是 Tools3000 的显示名**；内部文件名与兼容路径（`Tools3000.exe`、`%LOCALAPPDATA%\Tools3000` 等）保持不变，详见 [32-qiankun-brand.md](32-qiankun-brand.md) 与 [35-qiankun-usability-office.md](35-qiankun-usability-office.md)。

旧的单文件交接已经过时。完整、按主题拆开的交接文档在本目录。

**先读 [INDEX.md](INDEX.md)。**

当前生产实例（2026-12-27 16:40 部署乾坤 PR #85 后核对）：

`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`

PID **2388**，2026-12-27 16:40:50 起。`deploy_dist` 共 52 个文件、3 个插件；`Tools3000.exe` SHA-256 `72995ABE8D7E5C9887452241C1490E4381B2BAE552C39D6A0F2C3EE9B38EF9F4`，`ProductName='乾坤'`。默认热键 `Toggle Search=Alt+Space`，双击 Ctrl 作为独立别名 `Toggle Search Double Ctrl` 同时可用；任务栏搜索 pill 默认禁用。可用性修复、本机 Office 预览、截图文件名编码修复与部署记录见 [35-qiankun-usability-office.md](35-qiankun-usability-office.md)。

写于 2026-12-21 21:40，2026-12-27 16:41 更新当前进程。细节、约束、构建命令、坑和待办都以 `INDEX.md` 及其分册为准。