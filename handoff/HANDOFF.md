# Qiankun 交接入口

> **Qiankun 是 Tools3000 的新显示名**；内部文件名与兼容路径（`Tools3000.exe`、`%LOCALAPPDATA%\Tools3000` 等）保持不变，详见 [32-qiankun-brand.md](32-qiankun-brand.md)。

旧的单文件交接已经过时。完整、按主题拆开的交接文档在本目录。

**先读 [INDEX.md](INDEX.md)。**

当前生产实例（2026-12-27 13:29 部署 Qiankun PR #80 + 性能优化 PR #81 后核对）：

`D:\project\grok\tools3000\deploy_dist\Tools3000.exe --silent`

PID **30256**，2026-12-27 13:29:40 起。`deploy_dist` 共 52 个文件、3 个插件；`Tools3000.exe` SHA-256 `33D939A0B0CD6E6800551C2B60CEE9A600A315C14A7A1A2400FA7ACFCB1057A8`，`ProductName='Qiankun'`。旧 PID 9876 已通过 `WM_CLOSE` 优雅停止。功能批次见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)，性能修复、回归与部署记录见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

写于 2026-12-21 21:40，2026-12-27 更新当前进程。细节、约束、构建命令、坑和待办都以 `INDEX.md` 及其分册为准。
