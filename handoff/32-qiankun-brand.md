# Qiankun 用户可见品牌改名与文档同步

写于 2026-12-27（Asia/Shanghai）。分支 `feat/qiankun-brand`，基线 `f07a7e23b20a16ff016f7ce92bdcc19f9f247507`。

## 结论

- 用户可见产品名改为 **Qiankun**；中文语境可用 **Qiankun（袖里乾坤）** 或「袖里乾坤」作副标题/说明，主名统一 **Qiankun**。
- **Qiankun 是 Tools3000 的新显示名**。所有内部标识与兼容路径保持不变：`Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe`、`%LOCALAPPDATA%\Tools3000`、配置键、命名管道、互斥体、AUMID、计划任务、插件 DLL 名、CLI 名、仓库名。

## 本分支改动

- `src/VersionInfo.rc.in`：`ProductName` → `Qiankun`，`LegalTrademarks` → `Qiankun by Yy1 ...`，`LegalCopyright` 贡献者部分改为 `Qiankun contributors`。`FileDescription` 仍由 CMake 变量 `@TOOLS3000_FILE_DESCRIPTION@` 提供（`CMakeLists.txt` 不在本分支范围）。
- `src/tray/TrayIcon.cpp`：托盘 tooltip、更新提示、托盘菜单「退出」的可见文案改为 Qiankun。
- `src/ui_gpui/src/settings.rs`、`src/ui_gpui/src/settings/window.rs`：设置窗口标题、侧栏主名、关于页/退出/隐藏托盘/日志目录/备份与恢复提示等可见文案改为 Qiankun。
- `resources/installer/ChineseSimplified.isl`：安装器「正在运行」「用户取消」提示改为 Qiankun。
- `README.md`、`docs/i18n/README.{zh-CN,zh-TW,ja,ko,ru,pt-BR,es}.md`、`docs/DEVELOPER.md`、`docs/PRIVACY.md`：用户可见产品名同步为 Qiankun，并新增「名称与兼容性」说明与「升级方向」说明；同步修正受影响的小节锚点（如 `#why-i-built-qiankun`）。
- `handoff/HANDOFF.md`、`handoff/INDEX.md`、本文件。

## 明确保留不变

- 内部标识/兼容路径/文件名/插件名/CLI 名/AUMID/命名管道/互斥体/计划任务/注册表键/环境变量/CMake 变量（如 `TOOLS3000_*`、`tools3000-cli.exe`、`Tools3000_Picasa_Viewer.exe`、`%LOCALAPPDATA%\Tools3000`、`tools3000.log`）。
- 仓库名、GitHub URL、`tools3000.org` / `api.tools3000.org`、Scoop bucket、Winget 包 ID `Yy1.Tools3000`、安装包/便携包文件名。
- 本分支未改 `src/main.cpp`、`CMakeLists.txt`、`src/search/**`、`src/ui_gpui/src/launcher_model.rs`、`src/ui_gpui/src/settings_model.rs`（由主流程统一处理改名与冲突）。
- `src/ui_gpui/src/smoke.rs` 的冒烟窗口标题（内部冒烟工具，不是用户界面）。
- 历史文档保留原貌，不重写历史记录：`docs/RELEASE_NOTES_*.md`、`docs/archive/**`、`docs/BENCHMARK_AND_COMPARISON.md`、`docs/competitive-feature-matrix-2026-08.md`、`docs/comprehensive-audit-2026-09-05.md` 等审计/基准/发布记录。

## 后续批次实现与验证

本轮 Qiankun 升级方向（自带 NTFS 索引替代 Everything 依赖、全文搜索、预览、任务栏搜索框、双击 Ctrl）已在后续 `feat/qiankun-rename` 批次中实现并完成隔离构建、测试与实机验收，详见 [33-qiankun-feature-batch.md](33-qiankun-feature-batch.md)。

该批次同时补齐了本轮品牌清理中剩余的可见表面（多语言词典、手势/录屏/对话框/文件锁/Keycast/提示浮层、资源管理器与安装器元数据、截图与导出默认文件名等）。内部标识、兼容路径与既有注册表/管道/互斥体/CLI 文件名仍保持不变。

该批次已随 PR #80 合并，并在完成性能优化（PR #81）与回归后部署到生产 `deploy_dist`（PID 30256，2026-12-27 13:29:40 起，`--silent`）。生产核对、配置迁移与回退见 [34-qiankun-perf-deploy.md](34-qiankun-perf-deploy.md)。

## 验证

- `git diff --check`：通过（无空白错误）。
- 搜索审计：`rg` 复查可见字符串与内部标识区分，内部标识/路径/URL 未误改。
- Rust 测试：`cargo +nightly test --offline --lib`（在 `src/ui_gpui` 下；`CARGO_TARGET_DIR` 放在 `C:` 临时目录，`vendor` 以临时目录联接借用主仓库，测试后已移除联接）→ **195 passed; 0 failed; 1 ignored**（`gpui_runtime_starts_without_a_window_and_stops_idempotently` 按设计 ignored）。
- 未验证（本分支不触碰）：真实窗口视觉/DPI/IME 走查、完整 C++/CMake 构建与链接、安装器打包与实机运行、生产部署；生产进程 `Tools3000.exe --silent`、`deploy_dist` 与真实配置均未触碰。
