# Qiankun 交接入口

> **Qiankun 是 Tools3000 的新显示名**；内部文件名与兼容路径（`Tools3000.exe`、`%LOCALAPPDATA%\Tools3000` 等）保持不变，详见 [32-qiankun-brand.md](32-qiankun-brand.md)。

旧的单文件交接已经过时。完整、按主题拆开的交接文档在本目录。

**先读 [INDEX.md](INDEX.md)。**

当前生产实例（2026-12-27 核对，未部署本轮 Qiankun 批次）：

`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`

PID 9876，2026-12-26 02:12:54 起。生产仍是既有 GPUI v2 部署；本轮 Qiankun 功能批次只在隔离 staging 构建与验收，未重新部署，详见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

写于 2026-12-21 21:40，2026-12-23 更新当前进程。细节、约束、构建命令、坑和待办都以 `INDEX.md` 及其分册为准。
