# GPUI 迁移 PR 流程与集成分支

写于 2026-12-21 晚，2026-12-23 更新。用户已授权正常开发流程：分支、提交、API 推送、提 PR、审查、合并。

## 仓库与分支拓扑

- 上游：`yuan278501381/Tools3000`，`main` 已到 `v1.7.13`（`0e6a00f`）。本地基线固定在 `v1.6.27`（`baa2704`）；**不要整包合并上游 v1.6.28–v1.7.13**。
- 集成 fork：`zsrmoyanzsr/Tools3000`。
- 集成分支：`integration/gpui`。截至 2026-12-23，PR #1–#46 的历史集成状态之后，v2 批次 #59–#65 已全部合入，当前 GitHub 集成头为 `7186f15c2f2c35c77a150494502e07a0ae90b6b9`；本地对象库等价基线为 `90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc`（`feat/gpui-v2-final`，tree `2d9555ab86934462241a3a1fca93fd9f936c52ba`）。
- 功能分支从 `integration/gpui` 切出，统一向 `zsrmoyanzsr/Tools3000` 的 `integration/gpui` 开 PR；通过 review 与必需检查后合并到 `integration/gpui`。
- 当前 `gh` 账号 `zsrmoyanzsr` 对上游只有 pull 权限，无法直接合并上游 PR；上游 PR 只能作为最终交付由仓库 owner 合并。fork 内 PR 由本流程审查合并。

## 网络与推送方式

- 当前网络下 `git push` 到 github.com 容易挂起/断开，且本仓库是 partial clone（`blob:none`），pack-objects 会尝试从 origin 补拉缺失对象。**不要用 `git push`**。
- `git fetch -c http.version=HTTP/1.1 https://github.com/zsrmoyanzsr/Tools3000.git integration/gpui` 可从 fork 拉取集成分支。
- 推送功能分支使用仓库内忽略目录脚本：`D:\project\grok\tools3000\.tools3000-test-cache\api_push.ps1`。它通过 GitHub Git Data API 上传变更 blob/tree/commit/ref，避免 partial clone 对象补齐与 HTTPS pack 挂起。
- 脚本固定从主仓库 `D:\project\grok\tools3000` 读取 Git 对象；worktree 的提交必须已存在于共享对象库中。

### 推送参数

```powershell
pwsh -NoProfile -File D:\project\grok\tools3000\.tools3000-test-cache\api_push.ps1 `
  -Commit <本地commit> `
  -Branch <功能分支> `
  -BaseCommit <完整40位远端SHA> `
  -LocalBaseCommit <本地base SHA>
```

- `-BaseCommit`：远端 `integration/gpui` 的**完整 40 位 SHA**，既用于查询远端 base tree，也作为新远端 commit 的 parent。
- `-LocalBaseCommit`：本地 diff 的起点，建议同样传完整 40 位 SHA；脚本用它计算 `git diff LocalBaseCommit Commit` 的变更文件。
- 两个 base 通常相同，但本地基线提交与远端 merge commit 不同时必须分别填写，不能混用。
- **不能传短 SHA。** Git Data API 需要完整对象 SHA；本地能解析的短 SHA 不代表 API 能解析。
- 脚本会创建或更新指定功能分支的远端 ref，只用于本任务专属分支；不要指向 `integration/gpui` 或他人的在途分支。

### api_push.ps1 的整文件替换风险

`api_push.ps1` 以 `-BaseCommit` 的远端 tree 为基准，只上传 `git diff LocalBaseCommit Commit` 中列出的文件，并对每个变更文件做**整文件替换**。它不会自动合并该文件在 base 中已被其他 PR 更新的内容。

- 如果分支树早于最新 base，且同一文件在 base 中已被其他 PR 修改，推送时可能静默回退那些后续改动。
- 实际事故：#38 修改设置几何时，基于旧树通过 API 推送，误回退了 #36 在 `src/main.cpp` 与 `src/ui_gpui/PROTOCOL.md` 中的剪贴板 `imagePath` 改动；#43 随后恢复。
- 最终推送前必须 rebase/同步最新 `integration/gpui`，重新检查 diff；`-BaseCommit` 用届时最新远端完整 SHA，`-LocalBaseCommit` 用 rebase 后的原始 base 完整 SHA。
- 推送后必须核对 PR 文件清单、完整 diff 和 head tree，确认没有意外删除/回退其他 PR 的内容：

```powershell
gh pr view <n> --repo zsrmoyanzsr/Tools3000 --json files,headRefOid,baseRefOid
gh pr diff <n> --repo zsrmoyanzsr/Tools3000
gh api repos/zsrmoyanzsr/Tools3000/git/trees/<headRefOid> --jq '.tree[].path'
```

示例（v2 文档同步分支）：

```powershell
pwsh -NoProfile -File D:\project\grok\tools3000\.tools3000-test-cache\api_push.ps1 `
  -Commit <本地commit> `
  -Branch docs/gpui-v2-sync `
  -BaseCommit 7186f15c2f2c35c77a150494502e07a0ae90b6b9 `
  -LocalBaseCommit 90ee82ced2acd5a4f8a2edc47576c7cc3fe6c3fc
```

## 每个功能 PR 的标准流程

1. 从 `integration/gpui` 创建独立 worktree/分支（`feat/...`、`fix/...` 或 `docs/...`）。
2. 只改本任务文件；不碰正在运行的 PID 26952、用户 `config.json`、`deploy_dist`；不恢复 WebView2；不重新开启已舍去功能。
3. 运行当前 worktree 能运行的静态检查/单测；无法在 worktree 运行的 C++ 构建，在主 worktree 合并后验证，并在 PR 中标注待验证项。
4. 提交（`git -c user.name=zsrmoyanzsr -c user.email=siran69@outlook.com commit`），用 `api_push.ps1` 推送分支。
5. `gh pr create` 向 `integration/gpui` 开 PR，填写改动、验证、未验证项、风险。
6. 等待 CI，并让审查 agent / 主流程检查 diff、关键约束和测试结果；必要时修改并重新推送。
7. 必需检查与 review 都通过后，由审查/主流程合并 PR；随后同步本地 `integration/gpui`，再派发下一波任务。

## CI 等待、合并与同步

PR 创建后不要立即合并：

```powershell
$repo = "zsrmoyanzsr/Tools3000"
$pr = 123  # 替换为实际 PR 编号

gh pr view $pr --repo $repo --json number,state,mergeable,mergeStateStatus,statusCheckRollup
gh pr checks $pr --repo $repo --watch
gh pr diff $pr --repo $repo
```

- `gh pr checks --watch` 必须等待所有检查结束；`FAILURE`、`CANCELLED`、`TIMED_OUT` 或仍 `IN_PROGRESS` 都不能当作通过。
- 如果检查列表为空，应确认分支是否触发了预期 workflow，不能把“没有检查”当成 CI 通过。
- 当前仓库的 GitHub Actions 已禁用/不触发，PR 没有 checks 报告；空 checks 只能记为“无 CI 证据”，必须同时附本地构建、测试或隔离实窗证据，并由 review 核对。不要伪造 checks 或把本地结果写成 GitHub CI 通过。
- review 通过且必需检查全部成功后，由审查/主流程执行：

```powershell
gh pr merge $pr --repo $repo --merge --delete-branch
```

- 本次文档同步任务只创建 PR，**不自行合并自己的 PR**。
- 合并后同步本地集成分支并核对远端 SHA：

```powershell
git fetch -c http.version=HTTP/1.1 https://github.com/zsrmoyanzsr/Tools3000.git integration/gpui
git switch integration/gpui
git merge --ff-only FETCH_HEAD
git rev-parse HEAD
gh api repos/zsrmoyanzsr/Tools3000/branches/integration/gpui --jq '.commit.sha'
```

- 若本地 `integration/gpui` 有未提交改动或分叉，先停止并检查，不要用 force 覆盖。
- 后续任务必须从同步后的完整远端 SHA 重新切分支，并把该 SHA 作为 `-BaseCommit` / `-LocalBaseCommit`。

## Review 必须检查

- 没有把 WebView2 / React `ui/` / `WebView2Loader` 加回来。
- 没有把 gesture/hotcorner、keycast、quicklook、text_expander、keyboard_remapper、window_manager/WindowKit、file_locksmith、picasa_viewer、remote/remote_boost、feedback、online update gateway 重新暴露或默认开启。
- 剪贴板保持 440×560、外侧预览 292 宽（图片 328/其它 180），预览不盖列表。
- 启动器默认应用搜索，文件查询交给 Everything，Ctrl+Enter 语义不变；超过 8 条可滚动。
- `--silent` 不弹设置；设置关闭只隐藏；退出走托盘/设置页。
- 不修改用户真实配置；不停止/启动生产实例；不把 vendor/target/review 截图提交进仓库。
- 变更最小、可回滚；不整包合并上游 v1.6.28–v1.7.13。
- 文档中的“已实现 / 已合并 / 已验收”有当前代码或 PR 证据；计划、未合并分支和未运行检查明确标注为待办或未验证。

## 当前任务状态

- 已合入：PR #59–#65 全部，覆盖剪贴板 v2、启动器 v2、宿主/后端扩展、设置七页与主题系统、Spotlight 路由修复、共享索引/非阻塞卸载/异步截图复制、多窗外观与密度应用；生产已部署到 PID 26952。详见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。
- 历史文档 PR #22 的远端 OPEN/MERGED 状态本次未重新核对；不要把它当作新增功能项或本批范围。
- 后续如出现新 PR，必须更新 base SHA、rebase 文档分支，并再次核对 PR 文件清单/diff/tree；不得用旧树直接推送。
