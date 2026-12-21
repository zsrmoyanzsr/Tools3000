# GPUI 隔离启动验收记录（f9de3c9）

执行日期：2026-12-22（Asia/Shanghai）。

验收 worktree：`D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-result`

分支：`docs/gpui-isolated-result`

基线：`f9de3c98285315f616597107d1c672cfbc6e28be`

## 1. 结论

**FAIL。** 使用指定集成构建完成 5 条真实宿主启动命令，但每条都在 3000 ms
预热期内以退出码 `-1073741515`（`0xC0000135`，`STATUS_DLL_NOT_FOUND`）结束。
因此进程存活断言失败；顶层窗口、禁止模块、严重日志和 GPUI runtime 断言均在
到达检查点前终止，状态为 **NOT RUN**，不能视为通过。

静态导入与文件解析证据指向测试构建目录缺少直接运行依赖，至少包括
`fmt.dll`、`lua.dll`、`spdlog.dll`、`z.dll`。本次未修改源码、未从生产目录补齐
依赖来掩盖交付问题，也未修改或重建 `deploy_dist`。

## 2. 脚本安全边界核对

已阅读：

- `scripts/run-gpui-isolated-acceptance.ps1`
- `scripts/test-gpui-isolated-acceptance.ps1`

确认的关键边界：

1. 仅接受 `build\gpui-test\Tools3000.exe` 或
   `build\gpui-test-<suffix>\Tools3000.exe`；`deploy_dist`、任意安装副本、
   其他文件名及解析到这些位置的 junction/symlink 均拒绝。
2. 默认 dry-run 不创建沙箱、不启动进程；只有显式 `-Execute` 才执行。
3. 沙箱使用独立 `TOOLS3000_DATA_ROOT`、`LOCALAPPDATA`、`APPDATA` 和
   `TOOLS3000_TEST_MODE=1`，只写最小测试配置，不读取或复制真实配置。
4. 启动参数固定为 `--lifecycle-test-instance --no-elevate --gpui=<mode>`，
   仅 `-Silent` 附加 `--silent`。
5. 只清理 `Process.Start` 返回的进程对象；关闭或强制清理前重新核对 PID 与
   `MainModule.FileName`。PID 25528 被明确拒绝，不按进程名杀进程。
6. 沙箱删除前验证其仍位于 Temp 的 `tools3000_gpui_sandbox_*` 专用前缀下。

## 3. 构建来源、复制与哈希

来源 worktree 当前 HEAD 已核对为：

```text
f9de3c98285315f616597107d1c672cfbc6e28be
```

来源 Release：

```text
D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-integration-verify\build-integration-on3\bin\Release
```

复制目标：

```text
D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-result\build\gpui-test-f9de3c9
```

使用 `robocopy <source> <dest> /E /COPY:DAT /DCOPY:DAT /R:1 /W:1` 保留目录
结构。Robocopy 退出码为 `1`（文件复制成功、无失败项）。源目录共 16 个文件、
107,129,877 字节；复制后逐文件比对路径、长度和 SHA-256，缺失/多余/不匹配均为
0。关键文件：

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `Tools3000.exe` | 11932672 | `B73C8203B225D47725BE7A8E1A8C24A553C47418F127D34CBE512BDB48CED8CB` |
| `Tools3000Core.dll` | 4171264 | `0FCF3509C0E2F692EFFBFE804F31A037E5B1C6CEB93CB408436088FA768C266A` |

完整构建清单：

| 相对路径 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `plugins\Plugin_Capture.dll` | 5966848 | `C990B98E78738C765F1422A089372C5CFAB289C184F2330695AA8EC47B057277` |
| `plugins\Plugin_Capture.plugin.json` | 456 | `83F7F835C54E41BC4CC973489D65BC7FC39417C695B450072DA9EB5A84D2FDA4` |
| `plugins\Plugin_DialogEnhancer.dll` | 623104 | `376F09415A2F755C1E729D0A4B8881CA11996F831E0FB7910368161C173F34F3` |
| `plugins\Plugin_DialogEnhancer.plugin.json` | 486 | `3B08776FABF1A01A0243A01BF893A31C7A7F4F7B9A271A3604D51D5A9E9E908B` |
| `plugins\Plugin_Search.dll` | 1011712 | `BAF4DC607FF16CBCA15F8F85CB298BC9A9EB562A5B0A41A5D90F4F532212BD0C` |
| `plugins\Plugin_Search.plugin.json` | 349 | `E81194BC5D3B2463286E3F98728BCAAFC050143F5D86F736CB292D54795CB2AD` |
| `resources\locales\native\es-ES.json` | 79931 | `B31BED7DA817B1AC6D4C1F5A37DA27BAE527E216309930ABE65ECC69CDE0C33A` |
| `resources\locales\native\ja-JP.json` | 91060 | `FC8A15A1405B3BBCDC6C898872EAEB87C0DEAC9E801CA12D9BCD1BCBF6E05278` |
| `resources\locales\native\ko-KR.json` | 87552 | `C41CE30CEB46D956E6DFCF452444C38A81B274378FE58547037775F2C5EC2419` |
| `resources\locales\native\pt-BR.json` | 80555 | `EF307C0E0D6E4346A28910B1834D4B4E87CED12F4AE4BA973774C5CE3B9DFBAF` |
| `resources\locales\native\ru-RU.json` | 102489 | `5A7A5B8579CCEA2F43E286E7E4B5AE87383B14F050DACB602D6337F03CDDA80D` |
| `resources\locales\native\zh-TW.json` | 78359 | `C90D922323D3386F86D479A55B1F308B8A55D0AE77210452B954ABB4958123A2` |
| `Tools3000.exe` | 11932672 | `B73C8203B225D47725BE7A8E1A8C24A553C47418F127D34CBE512BDB48CED8CB` |
| `Tools3000.pdb` | 35827712 | `170C69C46D88081B5CD22FE3FFB887B9D33D3A9638040869EA1CB7DE44ECFA2A` |
| `Tools3000Core.dll` | 4171264 | `0FCF3509C0E2F692EFFBFE804F31A037E5B1C6CEB93CB408436088FA768C266A` |
| `Tools3000Core.pdb` | 47075328 | `777BC363F68BFDD00675C5A94CAD9894574955894C12FAF9886D5830B2B5DF2A` |

`build/` 被仓库 `.gitignore` 忽略；构建、sandbox、日志、哈希清单和截图均未提交。

## 4. 预检

### 4.1 脚本 fixture 测试

```powershell
pwsh -NoProfile -File scripts/test-gpui-isolated-acceptance.ps1
```

退出码 `0`；38 项断言、0 失败。测试未启动真实 Tools3000。

### 4.2 dry-run

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe -Mode gpui -Silent
```

退出码 `0`；输出确认未创建 sandbox、未启动进程。

## 5. 真实宿主启动命令与结果

以下命令均在本 worktree 根目录执行。每条命令都使用相同的已校验测试 exe。

### 5.1 Win32 silent

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe `
  -Mode win32 -Silent -WarmupMs 3000 -TimeoutSec 30 -Execute
```

- 实际子进程参数：`--lifecycle-test-instance --no-elevate --gpui=win32 --silent`
- 自有 PID：`8212`
- 脚本退出码：`1`
- 进程存活：**FAIL**，预热期退出 `-1073741515`
- 顶层窗口/类名/标题/尺寸：**NOT RUN**，未到达窗口枚举
- 禁止 WebView2/msedge/EmbeddedBrowser 模块：**NOT RUN**
- 严重日志：**NOT RUN**
- sandbox 清理：已确认不存在

### 5.2 auto silent

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe `
  -Mode auto -Silent -WarmupMs 3000 -TimeoutSec 30 -Execute
```

- 实际子进程参数：`--lifecycle-test-instance --no-elevate --gpui=auto --silent`
- 自有 PID：`23996`
- 脚本退出码：`1`
- 进程存活：**FAIL**，预热期退出 `-1073741515`
- 顶层窗口/类名/标题/尺寸：**NOT RUN**
- 禁止模块：**NOT RUN**
- 严重日志：**NOT RUN**
- sandbox 清理：已确认不存在

### 5.3 GPUI silent

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe `
  -Mode gpui -Silent -WarmupMs 3000 -TimeoutSec 30 -Execute
```

- 实际子进程参数：`--lifecycle-test-instance --no-elevate --gpui=gpui --silent`
- 自有 PID：`8304`
- 脚本退出码：`1`
- 进程存活：**FAIL**，预热期退出 `-1073741515`
- 顶层窗口/类名/标题/尺寸：**NOT RUN**
- 禁止模块：**NOT RUN**
- 严重日志：**NOT RUN**
- GPUI runtime fatal：**NOT RUN**，进程未进入宿主初始化完成阶段
- sandbox 清理：已确认不存在

### 5.4 GPUI 非 silent

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe `
  -Mode gpui -WarmupMs 3000 -TimeoutSec 30 -Execute
```

- 实际子进程参数：`--lifecycle-test-instance --no-elevate --gpui=gpui`
- 自有 PID：`2620`
- 脚本退出码：`1`
- 进程存活：**FAIL**，预热期退出 `-1073741515`
- 顶层窗口/类名/标题/尺寸：**NOT RUN**
- 禁止模块：**NOT RUN**
- 严重日志：**NOT RUN**
- GPUI runtime fatal：**NOT RUN**
- sandbox 清理：已确认不存在

源码核对结果：`src/main.cpp:1002-1004` 明确启动只驻留托盘、不弹设置；
`src/main.cpp:4117-4120` 仅在带 `--show-search` 且非 silent 时主动打开启动器。
验收脚本固定参数不包含 `--show-search`，因此本次非 silent 场景源码预期为
**不自动出现日常窗口**。未添加 `-ExpectWindowClass`/`-ExpectWindowTitle`，
也没有放宽任何脚本断言。由于进程在窗口枚举前退出，实际窗口列表和尺寸仍为
**NOT RUN**，不能用“预期无窗口”替代真实观察。

### 5.5 auto 非 silent（补测）

```powershell
pwsh -NoProfile -File scripts/run-gpui-isolated-acceptance.ps1 `
  -ExePath build\gpui-test-f9de3c9\Tools3000.exe `
  -Mode auto -WarmupMs 3000 -TimeoutSec 30 -Execute
```

- 实际子进程参数：`--lifecycle-test-instance --no-elevate --gpui=auto`
- 自有 PID：`25672`
- 脚本退出码：`1`
- 进程存活：**FAIL**，预热期退出 `-1073741515`
- 顶层窗口/类名/标题/尺寸：**NOT RUN**
- 禁止模块：**NOT RUN**
- 严重日志：**NOT RUN**
- sandbox 清理：已确认不存在

## 6. 真实宿主问题证据与建议

### 6.1 失败特征

5 条命令均在启动后立即失败，统一退出码：

```text
-1073741515 = 0xC0000135 = STATUS_DLL_NOT_FOUND
```

失败发生在 `Assert-GpuiRuntimeArtifacts` 和顶层窗口枚举之前，故没有可检查的
宿主日志、模块列表或窗口列表。Application 事件日志在执行时间窗内未检索到
匹配的 Tools3000/自有 PID 记录。

### 6.2 静态依赖定位

使用 Visual Studio `dumpbin /dependents` 检查测试 exe 与 Core DLL，并核对
测试目录、System32、`deploy_dist` 和 vcpkg bin。以下直接导入在测试目录和
System32 均不存在，但存在于现有部署/vcpkg 运行依赖目录：

| DLL | 测试 exe 直接导入 | Tools3000Core.dll 直接导入 | deploy_dist | vcpkg x64-windows\bin |
| --- | --- | --- | --- | --- |
| `fmt.dll` | 是 | 是 | 存在 | 存在 |
| `spdlog.dll` | 是 | 是 | 存在 | 存在 |
| `z.dll` | 是 | 是 | 存在 | 存在 |
| `lua.dll` | 否 | 是 | 存在 | 存在 |

`icuuc.dll` 也出现在 exe 导入清单中，但本机 System32 可解析，未列为缺失项。
本次未确定加载器首先报失的是哪一个 DLL；上述缺失项与
`STATUS_DLL_NOT_FOUND` 一致，且足以解释指定 Release 目录不能独立启动。

### 6.3 建议

1. 将集成构建的部署/运行时依赖收集步骤纳入可复现的测试构建交付，至少覆盖
   exe/Core 的全部非系统直接依赖；不要仅复制 `bin\Release` 中的 exe、Core、
   plugins 和 resources。
2. 依赖齐全后，在原隔离脚本和安全断言不变的前提下重跑本表 5 条命令。
3. 若构建系统有意让调用方提供依赖搜索路径，应在验收文档和脚本预检中明确
   该路径，并增加友好的预检失败信息；不要通过读取生产配置或放松路径白名单
   解决。

本次按任务要求只记录问题，不修改源码。

## 7. 生产实例与数据完整性

运行前后只读核对结果：

| 项目 | 运行前 | 运行后 | 结论 |
| --- | --- | --- | --- |
| PID | `25528` | `25528` | 不变 |
| 可执行路径 | `D:\project\grok\tools3000\deploy_dist\Tools3000.exe` | 同左 | 不变 |
| 命令行 | `"D:\project\grok\tools3000\deploy_dist\Tools3000.exe" --silent ` | 同左 | 不变 |
| 启动时间 | `2026-12-21T20:22:46.1711203+08:00` | 同左 | 不变 |
| 真实配置 SHA-256 | `D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9` | 同左 | 不变 |
| `deploy_dist` 文件 | 50 个 | 50 个 | 路径、长度、UTC 修改时间和 SHA-256 全部一致 |
| 测试构建 | 16 个文件 | 16 个文件 | 复制后哈希未变化 |

真实配置路径：

```text
C:\Users\Admin\AppData\Local\Tools3000\config\config.json
```

5 个自有 PID（`8212`、`23996`、`8304`、`2620`、`25672`）运行后均不存在；
Temp 下无本次 `tools3000_gpui_sandbox_*` 目录残留。未按进程名执行清理，未触碰
PID 25528。

## 8. 未验证项

- 由于所有构建在预热期退出，未验证真实顶层窗口、窗口类名/标题/尺寸。
- 未验证运行中禁止 WebView2/msedge/EmbeddedBrowser 模块。
- 未验证宿主日志不存在 CRITICAL/FATAL/panic。
- 未验证 GPUI runtime 初始化、窗口创建或 fatal 状态。
- 未生成截图，因为进程没有进入可创建窗口的阶段。

原始命令输出、SHA-256 清单和前后核对 JSON 保存在 ignored 的
`build/acceptance-evidence/`，仅作为本次执行证据，不纳入提交。
