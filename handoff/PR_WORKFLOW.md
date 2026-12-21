# GPUI 迁移 PR 流程与集成分支

写于 2026-12-21 晚。用户已授权正常开发流程：分支、提交、推送、提 PR、审查、合并。

## 仓库与分支拓扑

- 上游：`yuan278501381/Tools3000`，`main` 已到 `v1.7.13`（`0e6a00f`）。本地基线固定在 `v1.6.27`（`baa2704`）；**不要整包合并上游 v1.6.28–v1.7.13**。
- 集成 fork：`zsrmoyanzsr/Tools3000`。
- 集成分支：`integration/gpui`，当前基线提交 `8d7940382d05bd01e2073ed53b15af88aa851da1`（树等同本地初始基线提交 `68f221c`）。
- 功能分支从 `integration/gpui` 切出，统一向 `zsrmoyanzsr/Tools3000` 的 `integration/gpui` 开 PR；通过 review 后合并到 `integration/gpui`。
- 当前 `gh` 账号 `zsrmoyanzsr` 对上游只有 pull 权限，无法直接合并上游 PR；上游 PR 只能作为最终交付由仓库 owner 合并。fork 内 PR 由本流程审查合并。

## 网络与推送方式

- 当前网络下 `git push` 到 github.com 容易挂起/断开，且本仓库是 partial clone（`blob:none`），pack-objects 会尝试从 origin 补拉缺失对象。**不要用 `git push`**。
- `git fetch -c http.version=HTTP/1.1` 从 fork 拉取集成分支可用。
- 推送功能分支使用仓库内忽略目录脚本：`D:\project\grok\tools3000\.tools3000-test-cache\api_push.ps1`，它通过 GitHub Git Data API 上传变更 blob/tree/commit/ref，避免 partial clone 对象补齐与 HTTPS pack 挂起。
- 脚本参数：`-Commit <本地commit> -Branch <功能分支> -BaseCommit 8d7940382d05bd01e2073ed53b15af88aa851da1`；只上传 `git diff BaseCommit Commit` 的变更文件。
- PR 创建/审查/合并使用 `gh` CLI（API 通道正常）：
  - `gh pr create --repo zsrmoyanzsr/Tools3000 --base integration/gpui --head <branch> --title "..." --body "..."`
  - `gh pr list --repo zsrmoyanzsr/Tools3000 --state open`
  - `gh pr diff <n> --repo zsrmoyanzsr/Tools3000`
  - `gh pr merge <n> --repo zsrmoyanzsr/Tools3000 --merge --delete-branch`（仅在 review 与检查通过后）

## 每个功能 PR 的标准流程

1. 从 `integration/gpui` 创建独立 worktree/分支（`feat/...` 或 `fix/...`）。
2. 只改本任务文件；不碰正在运行的 PID 25528、用户 `config.json`、`deploy_dist`；不恢复 WebView2；不重新开启已舍去功能。
3. 运行当前 worktree 能运行的静态检查/单测；无法在 worktree 运行的 C++ 构建，在主 worktree 合并后验证，并在 PR 中标注待验证项。
4. 提交（`git -c user.name=zsrmoyanzsr -c user.email=siran69@outlook.com commit`），用 `api_push.ps1` 推送分支。
5. `gh pr create` 向 `integration/gpui` 开 PR，填写改动、验证、未验证项、风险。
6. 审查 agent / 主流程检查 diff、关键约束和测试结果；必要时要求修改。
7. 通过后合并 PR，更新本地 `integration/gpui`，再派发下一波任务。

## Review 必须检查

- 没有把 WebView2 / React `ui/` / `WebView2Loader` 加回来。
- 没有把 gesture/hotcorner、keycast、quicklook、text_expander、keyboard_remapper、window_manager/WindowKit、file_locksmith、picasa_viewer、remote/remote_boost、feedback、online update gateway 重新暴露或默认开启。
- 剪贴板保持 440×560、外侧预览 292 宽（图片 328/其它 180），预览不盖列表。
- 启动器默认应用搜索，文件查询交给 Everything，Ctrl+Enter 语义不变；超过 8 条可滚动。
- `--silent` 不弹设置；设置关闭只隐藏；退出走托盘/设置页。
- 不修改用户真实配置；不停止/启动生产实例；不把 vendor/target/review 截图提交进仓库。
- 变更最小、可回滚；不整包合并上游 v1.6.28–v1.7.13。

## 当前进行中的第一波/第二波任务

- `GPUI Foundation Build`：`src/ui_gpui` 冒烟构建（待完成，随后开 `feat/gpui-foundation` PR）。
- `GPUI Contracts Inventory`、`GPUI Dropped Features Guard`、`GPUI Acceptance Matrix`、`GPUI Host Integration Plan`：文档已落地（`15`–`18`）。
- `Dropped Guards PR`：`feat/dropped-feature-guards`（worktree `.tools3000-test-cache/wt-dropped-guards`）。
- `Launcher Backend PR`：`feat/launcher-backend`（worktree `.tools3000-test-cache/wt-launcher-backend`）。
- `GPUI CI Workflow PR`：`feat/gpui-ci`（worktree `.tools3000-test-cache/wt-gpui-ci`）。
