# GPUI 只读基线与部署前安全准备

写于 2026-12-22（UTC+8）。本文件记录新增脚本的用法、本机只读核对结果、隔离 fixture 测试和未验证项。本轮没有停止/重启/强杀/启动 Tools3000，没有对生产 `deploy_dist` 执行 `prepare-gpui-deploy.ps1 -Apply`，没有修改真实 `deploy_dist`、用户配置、计划任务或现有部署/构建脚本。Apply 的失败清理、回滚和成功提交仅在隔离 fixture 中验证。

## 1. 新增文件

- `scripts/gpui-deploy-policy.ps1`：共享的主仓库定位、retained allowlist 和舍去产物识别策略；加载时不执行检查或写入。
- `scripts/verify-gpui-baseline.ps1`：只读基线核验，支持中文摘要或 JSON。
- `scripts/prepare-gpui-deploy.ps1`：默认 dry-run；显式 `-Apply` 才允许创建完整备份并隔离明确列出的舍去产物。
- `scripts/test-gpui-baseline-scripts.ps1`：在 `.tools3000-test-cache` 下创建临时 fixture，测试结束后清理。

现有 `deploy.ps1`、`scripts/build.ps1`、`scripts/verify-gpui-guards.ps1` 均未修改。

## 2. 只读基线核验

### 2.1 用法

```powershell
# 默认核对 PID 25528、主仓库 deploy_dist 和当前用户配置。
pwsh -NoProfile -File scripts/verify-gpui-baseline.ps1

# JSON 输出，便于保存证据。
pwsh -NoProfile -File scripts/verify-gpui-baseline.ps1 -Json

# 显式覆盖预期值或路径。
pwsh -NoProfile -File scripts/verify-gpui-baseline.ps1 `
  -ExpectedPid 25528 `
  -ExpectedConfigSha256 D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9 `
  -ExpectedStartTime '2026-12-21T20:22:46.1711203+08:00' `
  -DeployDir D:\project\grok\tools3000\deploy_dist `
  -ConfigPath C:\Users\Admin\AppData\Local\Tools3000\config\config.json `
  -Json
```

脚本只查询进程、CIM 命令行、已加载模块、计划任务、文件元数据/哈希和部署目录内容，不写文件、不结束进程、不启动进程。模块枚举失败会报 FAIL，不会把“无结果”当作“未加载”。配置只报告 MATCH/DRIFT/MISSING，不输出配置内容或令牌。

模块检查同时覆盖 WebView2 与 Keycast、Gesture、HotCorner、QuickLook、TextExpander、KeyboardRemapper、WindowKit/WindowManager、FileLocksmith、PicasaViewer、Remote/RemoteBoost、Feedback、Update 等舍去模块/程序。Capture、Search、DialogEnhancer 会额外校验是否从预期 `deploy_dist\plugins` 加载；未加载或路径不符为 WARN，并列出实际路径。

提供 `-ExpectedStartTime` 时会按 1 秒容差比较启动时间；未提供时只确认启动时间可读，并明确报告“未比较启动时间”，不再无条件声称启动时间符合基线。计划任务会校验 Execute、`--silent` 和 WorkingDirectory 是否等于预期 DeployDir。

`-SkipHostChecks` 仅供隔离 fixture 测试使用；真实基线核验不要使用该开关。

### 2.2 本机结果

最终有效核对时间：**2026-12-22 00:56:23（UTC+8）**。命令退出码 **0**，总体 **PASS**；本次显式提供了 `-ExpectedStartTime`。

| 检查 | 结果 | 证据 |
| --- | --- | --- |
| PID 25528 | PASS | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe`；命令行包含 `--silent`；启动时间与 `-ExpectedStartTime` 匹配 |
| 已加载模块 | PASS | 共 168 个模块；未发现 WebView2 或任何已列出的 GPUI 舍去模块/程序 |
| 保留插件模块 | PASS | Capture、Search、DialogEnhancer 均从预期 `deploy_dist\plugins` 目录加载 |
| 计划任务 | PASS | `\Tools3000\Autorun for Admin` 为 Ready；目标、`--silent` 参数和工作目录均正确 |
| 用户配置 SHA256 | PASS / MATCH | `D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9`；11,478 字节 |
| 主 exe | PASS | 2,928,128 字节；文件/产品版本 `1.6.27.0` |
| 舍去产物 | WARN | `plugins\Plugin_Keycast.dll`、`plugins\Plugin_Keycast.plugin.json`、`Tools3000_WindowKit.exe`；均未删除 |

核对后再次只读确认：PID 25528 仍存在且 `HasExited=False`，路径和启动时间未变；配置 SHA256 仍为上述基线值。

本机证据文件位于被 Git 忽略的 `.tools3000-test-cache\gpui-baseline-result.json`，不提交到仓库。

## 3. 部署前准备脚本

### 3.1 Dry-run

```powershell
pwsh -NoProfile -File scripts/prepare-gpui-deploy.ps1 `
  -DeployDir D:\project\grok\tools3000\deploy_dist `
  -BackupDir D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\manual-20261222 `
  -ConfigPath C:\Users\Admin\AppData\Local\Tools3000\config\config.json
```

Dry-run 不写任何文件，并输出：

- DeployDir/BackupDir 路径安全检查；
- 当前运行中的全部 Tools3000 实例及 Apply 阻断提示；
- retained allowlist 完整性、插件 manifest id、未知根目录 `Tools3000_*.exe` / `Plugin_*.dll/json` 检查；
- 完整备份计划、保留文件、其他不自动替换的运行库；
- 明确列入 quarantine 的舍去产物清单。

`-ConfigPath` 只记录路径，不读取内容、不修改配置。Clipboard 是宿主/Rust 保留能力，不是单独部署的插件。

### 3.2 路径与 fail-closed 规则

- DeployDir 只允许主仓库 `deploy_dist`、主仓库 `.tools3000-test-cache` 下的显式测试目录，或 `build\gpui-test` 下的显式测试目录。
- 拒绝根目录、Windows/Program Files/ProgramData/用户 AppData 等系统或用户数据目录。
- 拒绝 DeployDir 全部祖先、子目录和文件级 junction/symlink 等重解析点。
- BackupDir 必须位于脚本所在仓库根的 `.tools3000-test-cache` 下、不能已存在、不能与 DeployDir 相同；在 linked worktree 中运行时会使用该 worktree 自己的缓存。
- BackupDir 不能位于 DeployDir 内，DeployDir 也不能位于 BackupDir 内，避免递归复制产生嵌套备份。
- BackupDir 会检查全部现有祖先，拒绝缓存根或上级目录中的重解析点。
- retained allowlist 缺失、manifest id 不匹配、出现未知程序/插件、备份不存在或备份 SHA256 不一致时失败关闭。
- 未 `-Force` 时，只要存在运行中的 Tools3000 就拒绝 Apply。生产 `deploy_dist` 即使使用 `-Force`，只要仍有 Tools3000 运行也拒绝 Apply。`-Force` 只用于显式测试目录的受控场景，脚本仍不会结束进程。
- 生产 DeployDir 一律禁止 `-SkipProcessCheck`，不仅是 `-Apply` 组合。`-FixtureProductionDeployDir` 仅供 fixture 模拟生产路径，且只能指向允许的测试根。

### 3.3 Apply 的实际边界

**本轮未执行 `-Apply`。** 在另行批准的部署窗口，确认已正常退出 Tools3000 后，命令形式为：

```powershell
pwsh -NoProfile -File scripts/prepare-gpui-deploy.ps1 `
  -DeployDir D:\project\grok\tools3000\deploy_dist `
  -BackupDir D:\project\grok\tools3000\.tools3000-test-cache\deploy-backups\manual-20261222 `
  -ConfigPath C:\Users\Admin\AppData\Local\Tools3000\config\config.json `
  -Apply
```

Apply 的执行顺序：

1. 完成全部只读校验和进程检查。
2. 将当前 DeployDir 完整复制到 BackupDir 同父目录的临时目录。
3. 对临时备份逐文件 SHA256 校验；失败时清理临时备份，不提交最终 BackupDir，也不开始隔离。
4. 再次检查所有 Tools3000 实例，然后通过同卷重命名将临时备份提交为最终 BackupDir。
5. 仅把明确识别的舍去产物移动到 `BackupDir\quarantine`，不删除文件。
6. 隔离逐项记录；中途失败时按逆序补偿回滚。回滚成功会明确报告 DeployDir 已恢复；回滚不完整会明确警告 DeployDir 可能已修改，并给出完整备份位置。

脚本不会自动复制新 exe/DLL，不会停止或启动进程，不会修改配置或计划任务。完整备份在隔离前已提交，因此隔离失败时仍保留回退来源。脚本结束后仍需按项目正式流程构建、签名、部署，并在隔离实例完成 GPUI 验收。

`-SkipProcessCheck` 仅供隔离 fixture 测试使用；生产路径会直接拒绝。`-FixtureProductionDeployDir` 也仅供测试，不能指向真实部署目录。

## 4. Fixture 测试

运行命令：

```powershell
pwsh -NoProfile -File scripts/test-gpui-baseline-scripts.ps1

# Windows PowerShell 5.1（脚本使用 UTF-8 BOM，避免中文按 ANSI 误读）
powershell.exe -NoProfile -File scripts/test-gpui-baseline-scripts.ps1
```

最终结果：**PowerShell 7 与 Windows PowerShell 5.1 均为 93 项断言全部通过、退出码 0**，临时 fixture 与测试链接均已清理。覆盖：

- 4 个脚本（含测试脚本自身）的 PowerShell AST 解析；
- 配置 SHA256 MATCH、DRIFT、文件缺失；
- 舍去模块分类、保留插件预期路径、计划任务工作目录、启动时间比较；
- 舍去产物 WARN 清单（WindowKit、Keycast、Gesture、HotCorner、WindowManager、Remote、PicasaViewer、Feedback、Update、`ui`、WebView2Loader）；
- 本地 `update.json` / `updates\manifest.json` 不被误列为舍去产物；
- 默认 dry-run、备份/quarantine 计划、不创建备份、不修改配置或残留文件；
- 根目录 DeployDir 拒绝，以及 BackupDir/DeployDir 双向嵌套拒绝；
- 生产路径拒绝 `-SkipProcessCheck`；
- retained 文件缺失、未知根目录 exe、未知根目录/插件目录 DLL 失败关闭；
- DeployDir 文件级 symlink 与 BackupDir 祖先 junction 拒绝；
- fixture Apply 备份失败后临时目录清理、隔离中途失败补偿回滚、成功提交与 quarantine 验证。

fixture 测试通过 `-SkipHostChecks` / `-SkipProcessCheck` 明确跳过真实 PID、计划任务和运行进程查询，不接触真实 `deploy_dist`、PID 25528 或用户配置。测试日志位于被忽略的 `.tools3000-test-cache\gpui-baseline-tests.log` 与 `.tools3000-test-cache\gpui-baseline-tests-ps51.log`。

## 5. 限制与未验证项

- 未对生产执行 `prepare-gpui-deploy.ps1 -Apply`；fixture 已覆盖备份失败清理、隔离失败回滚和成功提交，但未在生产规模数据上演练。
- 未测试真实“运行中进程阻止 Apply”的分支，因为不能停止 PID 25528；该分支通过代码检查和 fixture 开关隔离验证，但不冒充运行时证据。
- 未测试回滚本身失败、备份目标已存在、权限不足导致的部分目录创建失败等所有异常组合。
- 未运行生产 deploy_dist 的真实 dry-run；当前 retained release gate 要求 CLI、合规文档等文件，缺失时会按设计失败关闭。
- 模块清单和计划任务状态是本次快照，不代表未来部署状态；正式切换后必须重新核验。
- 本脚本不替代 GPUI 冒烟、宿主行为验收、签名/SBOM 检查或用户批准的交互验收。
