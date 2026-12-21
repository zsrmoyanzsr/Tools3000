# GPUI 隔离启动验收补跑（运行时 DLL 已补齐）

执行日期：2026-12-22（Asia/Shanghai）。

验收 worktree：`D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun`

分支：`docs/gpui-isolated-rerun`

基线：`1b93a69a8bcc943ff893400ddbaaeb46bed0c3ff`

## 1. 结论

**运行时 DLL 阻塞已解除；5/5 条真实宿主验收命令均为 PASS，退出码均为 0。**
没有使用 SKIP，也没有修改验收脚本的路径、PID、sandbox 或模块/日志断言。

必须同时保留以下限制和异常：

- 所有用例都进入顶层窗口枚举；gpui/auto 创建了隐藏的 `Zed::PlatformWindow`（16×16），但 **5/5 用例均没有可见窗口**。因此非 silent 的“可见 UI 呈现”只能记为 **NOT RUN**，不能把脚本 PASS 解释为可见 UI 验收通过。
- `01-gpui-silent` 日志出现产品错误：`GPUI did not stop within 3000ms: -9`；随后脚本仍报告自有进程已关闭。
- 5 个用例均记录到 10 条全局热键冲突 warning（`error=1409`），与仍在运行的生产实例共享桌面热键一致。
- 生产 PID 与 `deploy_dist` 完整性通过。真实配置 SHA-256 的变化已归因为生产 PID 25528 在验收前执行更新检查并自行写配置；测试实例未修改真实配置。

## 2. 脚本安全边界与预检

- `scripts/run-gpui-isolated-acceptance.ps1` 相对基线无 diff；当前 SHA-256：`5FC3A059055572E037CEA9224525BCCB183AB67A62A862DB32779104E5B0D953`。
- staging 使用白名单允许的 `build\gpui-test-rerun\Tools3000.exe`；53 个文件中 reparse point 为 0。
- dry-run：PASS，退出码 0，未创建 sandbox、未启动进程。
- `scripts/test-gpui-isolated-acceptance.ps1`：38 个 fixture 断言，0 失败，PASS。
- 每条命令均显式使用 `-Execute`；sandbox 配置、日志和 AppData 路径均位于 Temp 专属目录。

## 3. 静态依赖核对与 staging

### 3.1 来源

来源 worktree HEAD：

````text
f9de3c98285315f616597107d1c672cfbc6e28be
````

来源 Release：

````text
D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-integration-verify\build-integration-on3\bin\Release
````

staging：

````text
D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun
````

### 3.2 方法与闭包

使用 Visual Studio `dumpbin /IMPORTS`（而非只读取普通 `/DEPENDENTS`）提取每个 PE 的普通与 delay-load 导入；从 exe、Core、全部插件及后续递归发现的 DLL 建立闭包。解析顺序为 staging、`vcpkg_installed\x64-windows\bin`、System32；`api-ms-win-*`/`ex-ms-*` 作为系统 API set；`deploy_dist` 只用于核对，不作为运行时复制来源。

结果：42 个 PE 节点、681 条导入边，缺失/仅 deploy 可解析的依赖均为 0。导入边分类：staged 128、vcpkg 32、system-redist 5、system-os 136、system-api-set 380。

exe/Core 的关键非系统直接依赖为 `fmt.dll`、`spdlog.dll`、`z.dll`、`lua.dll`（Core）、`icuuc.dll` 和 VC Runtime；插件还直接或延迟导入 OpenCV、FFmpeg、libwebp 等，已一并纳入闭包。32 个 vcpkg DLL 与现有 `deploy_dist` 中对应文件的 SHA-256 全部一致。

### 3.3 原 Release 文件校验

来源 16 个文件全部逐路径、长度、SHA-256 匹配；staging 总计 53 个文件、165,758,725 字节。

| File | Bytes | SHA256 | Match |
| --- | --- | --- | --- |
| plugins\Plugin_Capture.dll | 5966848 | C990B98E78738C765F1422A089372C5CFAB289C184F2330695AA8EC47B057277 | True |
| plugins\Plugin_Capture.plugin.json | 456 | 83F7F835C54E41BC4CC973489D65BC7FC39417C695B450072DA9EB5A84D2FDA4 | True |
| plugins\Plugin_DialogEnhancer.dll | 623104 | 376F09415A2F755C1E729D0A4B8881CA11996F831E0FB7910368161C173F34F3 | True |
| plugins\Plugin_DialogEnhancer.plugin.json | 486 | 3B08776FABF1A01A0243A01BF893A31C7A7F4F7B9A271A3604D51D5A9E9E908B | True |
| plugins\Plugin_Search.dll | 1011712 | BAF4DC607FF16CBCA15F8F85CB298BC9A9EB562A5B0A41A5D90F4F532212BD0C | True |
| plugins\Plugin_Search.plugin.json | 349 | E81194BC5D3B2463286E3F98728BCAAFC050143F5D86F736CB292D54795CB2AD | True |
| resources\locales\native\es-ES.json | 79931 | B31BED7DA817B1AC6D4C1F5A37DA27BAE527E216309930ABE65ECC69CDE0C33A | True |
| resources\locales\native\ja-JP.json | 91060 | FC8A15A1405B3BBCDC6C898872EAEB87C0DEAC9E801CA12D9BCD1BCBF6E05278 | True |
| resources\locales\native\ko-KR.json | 87552 | C41CE30CEB46D956E6DFCF452444C38A81B274378FE58547037775F2C5EC2419 | True |
| resources\locales\native\pt-BR.json | 80555 | EF307C0E0D6E4346A28910B1834D4B4E87CED12F4AE4BA973774C5CE3B9DFBAF | True |
| resources\locales\native\ru-RU.json | 102489 | 5A7A5B8579CCEA2F43E286E7E4B5AE87383B14F050DACB602D6337F03CDDA80D | True |
| resources\locales\native\zh-TW.json | 78359 | C90D922323D3386F86D479A55B1F308B8A55D0AE77210452B954ABB4958123A2 | True |
| Tools3000.exe | 11932672 | B73C8203B225D47725BE7A8E1A8C24A553C47418F127D34CBE512BDB48CED8CB | True |
| Tools3000.pdb | 35827712 | 170C69C46D88081B5CD22FE3FFB887B9D33D3A9638040869EA1CB7DE44ECFA2A | True |
| Tools3000Core.dll | 4171264 | 0FCF3509C0E2F692EFFBFE804F31A037E5B1C6CEB93CB408436088FA768C266A | True |
| Tools3000Core.pdb | 47075328 | 777BC363F68BFDD00675C5A94CAD9894574955894C12FAF9886D5830B2B5DF2A | True |

### 3.4 补入的 37 个运行时 DLL

32 个来自 `D:\project\grok\tools3000\vcpkg_installed\x64-windows\bin`，5 个来自 `C:\Windows\System32`；仅复制到测试 staging，未修改系统目录。

| DLL | Bytes | SHA256 | Source |
| --- | --- | --- | --- |
| abseil_dll.dll | 2008064 | 786EA9714FD7165771F840841418D01C9CF1A41821E3CDE7BF1C57A3DE816DBB | vcpkg x64-windows\bin |
| avcodec-62.dll | 15311360 | AF5D3A5CF7D45622518E1C414D887979BED97A7C658DAF99927470483DCED4CB | vcpkg x64-windows\bin |
| avformat-62.dll | 2528256 | 7A4408201F58F69B765FB3C8A36C72B673B0B8028BFD0BA2E5B6BBB230E9A883 | vcpkg x64-windows\bin |
| avutil-60.dll | 879104 | 7A4DBD32CB070A4462D2B90500A569F066E546FF137BC60708CC7EDEECA6CD5F | vcpkg x64-windows\bin |
| fmt.dll | 131072 | F41058AD14D7494FF8E6FC27BEDEAF79E7D3350D90D1F8B9F05E4EDC9C8385C6 | vcpkg x64-windows\bin |
| icuuc.dll | 36864 | 59D134DDC15AE0594F0A328979F8201662FC82634DDB7C537B156E7CF871F5EB | System32 |
| jpeg62.dll | 686080 | A7E4FA1B474F0D0E0FB54BEB313F7101FAB6C6BCA227389244654DF893B62FF8 | vcpkg x64-windows\bin |
| liblzma.dll | 188928 | 8F0B481F60035F84BBDEDC1AA8859F78D1736BBAB3DA6A2522807AAF6D9BDBF2 | vcpkg x64-windows\bin |
| libpng16.dll | 198656 | 5D29C9B9933D6CF5593DECC12A20DBDF4EDF70FE59EB0890C54B1BB286504792 | vcpkg x64-windows\bin |
| libprotobuf.dll | 11422208 | 331E26CF88B66247B7EE156A3E3B47A0A65C9DFF6313B9C15D9F470130721BEC | vcpkg x64-windows\bin |
| libsharpyuv.dll | 25600 | 9379B18DE970596A706FDCAB1490AD6278C538AE5905295377353103166F65CC | vcpkg x64-windows\bin |
| libwebp.dll | 372224 | 12E5E79DC4EF7B9339D7EA6D158E56D5143E33AA488BCA06FD883DD9714BD416 | vcpkg x64-windows\bin |
| libwebpdecoder.dll | 162304 | BC88E2C39BFB8B2145FC87C6E7FE7FA9521001E8F072238ABC705EA7C6E38B37 | vcpkg x64-windows\bin |
| libwebpdemux.dll | 20480 | 56E817C32CDB5055A176364B6FBCEFE3CD381D175D934EB3CFDA80CD303CC9B3 | vcpkg x64-windows\bin |
| libwebpmux.dll | 41472 | 852138F8FEF9A3421C1D5088A48F9BE8681454429C69B7950D4AEB21E2AFEBCA | vcpkg x64-windows\bin |
| libx264-164.dll | 2040832 | 6406ED545CF684A572C6DBC5AFC9B52990E3C8F0303956D493CCACFD056FD0D7 | vcpkg x64-windows\bin |
| lua.dll | 253440 | 9D62EAFA073C2C82AB7895A08EF9906D8EA99892A062125C1D06D4C8780BAD47 | vcpkg x64-windows\bin |
| MSVCP140_ATOMIC_WAIT.dll | 57792 | 3D0CBFAA1BF3EECF5A3F4491D2960EE803CB994F30292C6ADC4A07C498F60E2B | System32 |
| MSVCP140.dll | 643512 | 7C26614E1D733892C2DEAC7E245CE115504B1D80592DD0A01B08E3E5A55F89CA | System32 |
| opencv_calib3d4.dll | 2439168 | 5C8C0D5CBD4C1D6C55B68783B5A1374AA6D310E863BD94ABF0EA61150B679DE6 | vcpkg x64-windows\bin |
| opencv_core4.dll | 3162112 | 3E8D34D1C1639320551F3DEC743F6C4E8BCC3EDD2507CC7664D6CD59575DC0E4 | vcpkg x64-windows\bin |
| opencv_dnn4.dll | 4487168 | E46E40183BEC571A653B8ACE3B9A19D7A1C7F956284E8149DF9B1D3253A0A9AC | vcpkg x64-windows\bin |
| opencv_features2d4.dll | 733184 | E0F47CAEFBCEDD2C4A4906615A2D12E2C597C9E7822FDB9EA5FBE9389EA18B51 | vcpkg x64-windows\bin |
| opencv_flann4.dll | 428032 | D49E4D81E8D2DCBE26401BFDDC414BB8552C55B847F4591257DF3FC0549E6B01 | vcpkg x64-windows\bin |
| opencv_imgcodecs4.dll | 486400 | 86BE1A7BB8337EC73BC829151ABE026A96F660A329033398112E0440B95E20AB | vcpkg x64-windows\bin |
| opencv_imgproc4.dll | 4608512 | B1BEECF3C3C7C3223E22BD36B4BD29FD656389AA8EBB4AC06A4E88EDA0CA62BA | vcpkg x64-windows\bin |
| opencv_objdetect4.dll | 1207296 | CEF4B9D7B699B3B70337347D668C4F467F52B2D0A1E843805D098424778B8AF1 | vcpkg x64-windows\bin |
| opencv_photo4.dll | 615936 | C5D2EA65FC983099FBAB7AFEA154A0A0126891B478C6A710E55A17AD02DC7843 | vcpkg x64-windows\bin |
| openh264-7.dll | 805888 | 4F13D666405F266EE60B52AD86348D798DCCB7B5EAFB75CE12AC091FBB4317C4 | vcpkg x64-windows\bin |
| opus.dll | 444416 | FB254EB7897633BE56CD6378D162B4533E43385CD75B46600DB8BAEF26EAD754 | vcpkg x64-windows\bin |
| spdlog.dll | 286208 | D1E195141C67BB89B91FF90AFD86E595C6E0FE81B53BEA62B3BB0BA669A13DC2 | vcpkg x64-windows\bin |
| swresample-6.dll | 123904 | 68B0DB08651BF456AC93A1ABBF2419445F319E2EB0E4EEB0CF9B3342EC98ABD9 | vcpkg x64-windows\bin |
| swscale-9.dll | 1003520 | 35043AC762D6DD01EFB31A8F5159E3F3F7932840736E53F73AA373B64FF08F3D | vcpkg x64-windows\bin |
| tiff.dll | 468992 | 8C5D2BF57C0A93C2A5582786874F1215B8DB534EBBE9C718AAD3B30C01662200 | vcpkg x64-windows\bin |
| VCRUNTIME140_1.dll | 50112 | A7146C08F89FE5B04541AB507CDB59FF7B44534D4BA3C668A426C6450A03434E | System32 |
| VCRUNTIME140.dll | 178616 | D1F4225DF2CD877DBF130D5668A021DCE3F94118455FF5EC952061C30AFC9CE7 | System32 |
| z.dll | 91136 | BBAFB8179279C45C883CB7FBE8AC35D4041F20CCA864C6BF4D6D9844C1A4ACA5 | vcpkg x64-windows\bin |

验收后重新计算 staging 全部 53 个文件的路径、长度和 SHA-256，与“原 Release 16 个 + 补入 37 个”的期望清单差异为 0。

## 4. 验收命令与结果

以下命令均由监控包装器启动原验收脚本；包装器只读采集窗口尺寸、模块和日志，不改变脚本参数或断言。

| Case | Exit | PID | Windows | HostWindow | Modules | SevereLogs | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01-gpui-silent | 0 | 28428 | 15 / visible 0 | Zed::PlatformWindow, visible=False, 16x16 | 89, forbidden 0 | 0 | PASS |
| 02-auto-silent | 0 | 7740 | 15 / visible 0 | Zed::PlatformWindow, visible=False, 16x16 | 94, forbidden 0 | 0 | PASS |
| 03-win32-silent | 0 | 16748 | 13 / visible 0 | 无 Zed::PlatformWindow | 78, forbidden 0 | 0 | PASS |
| 04-gpui-nonsilent | 0 | 21736 | 15 / visible 0 | Zed::PlatformWindow, visible=False, 16x16 | 94, forbidden 0 | 0 | PASS |
| 05-auto-nonsilent | 0 | 20972 | 15 / visible 0 | Zed::PlatformWindow, visible=False, 16x16 | 94, forbidden 0 | 0 | PASS |

窗口阶段：5/5 均到达顶层窗口枚举；gpui/auto 4 条均创建隐藏 `Zed::PlatformWindow`，win32 无该窗口。可见 UI 验收：**NOT RUN**。

### 01-gpui-silent

```text
pwsh.exe -NoLogo -NoProfile -File "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\scripts\run-gpui-isolated-acceptance.ps1" -ExePath "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun\Tools3000.exe" -Mode gpui -TimeoutSec 30 -Execute -Silent
```

### 02-auto-silent

```text
pwsh.exe -NoLogo -NoProfile -File "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\scripts\run-gpui-isolated-acceptance.ps1" -ExePath "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun\Tools3000.exe" -Mode auto -TimeoutSec 30 -Execute -Silent
```

### 03-win32-silent

```text
pwsh.exe -NoLogo -NoProfile -File "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\scripts\run-gpui-isolated-acceptance.ps1" -ExePath "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun\Tools3000.exe" -Mode win32 -TimeoutSec 30 -Execute -Silent
```

### 04-gpui-nonsilent

```text
pwsh.exe -NoLogo -NoProfile -File "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\scripts\run-gpui-isolated-acceptance.ps1" -ExePath "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun\Tools3000.exe" -Mode gpui -TimeoutSec 30 -Execute
```

### 05-auto-nonsilent

```text
pwsh.exe -NoLogo -NoProfile -File "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\scripts\run-gpui-isolated-acceptance.ps1" -ExePath "D:\project\grok\tools3000\.tools3000-test-cache\wt-gpui-isolated-rerun\build\gpui-test-rerun\Tools3000.exe" -Mode auto -TimeoutSec 30 -Execute
```

### 4.1 窗口明细

#### 01-gpui-silent 窗口明细

| Class | Title | Visible | Size |
| --- | --- | --- | --- |
| Tools3000_PasteQueueOverlay |  | False | 1x1 |
| Tools3000_ToastOverlay |  | False | 600x80 |
| Tools3000_SpotlightOverlay |  | False | 1x1 |
| Zed::PlatformWindow |  | False | 16x16 |
| tooltips_class32 |  | False | 0x0 |
| Tools3000_DialogRibbonOverlay | Tools3000 Dialog Ribbon | False | 360x25 |
| Tools3000_MessageWindow | Tools3000MessageWindow | False | 0x0 |

完整顶层窗口（含 helper/IME）见 ignored `build/acceptance-evidence/01-gpui-silent/observation.json`。

#### 02-auto-silent 窗口明细

| Class | Title | Visible | Size |
| --- | --- | --- | --- |
| Tools3000_PasteQueueOverlay |  | False | 1x1 |
| Tools3000_ToastOverlay |  | False | 600x80 |
| Tools3000_SpotlightOverlay |  | False | 1x1 |
| Zed::PlatformWindow |  | False | 16x16 |
| tooltips_class32 |  | False | 0x0 |
| Tools3000_DialogRibbonOverlay | Tools3000 Dialog Ribbon | False | 360x25 |
| Tools3000_MessageWindow | Tools3000MessageWindow | False | 0x0 |

完整顶层窗口（含 helper/IME）见 ignored `build/acceptance-evidence/02-auto-silent/observation.json`。

#### 03-win32-silent 窗口明细

| Class | Title | Visible | Size |
| --- | --- | --- | --- |
| Tools3000_PasteQueueOverlay |  | False | 1x1 |
| Tools3000_ToastOverlay |  | False | 600x80 |
| Tools3000_SpotlightOverlay |  | False | 1x1 |
| tooltips_class32 |  | False | 0x0 |
| Tools3000_DialogRibbonOverlay | Tools3000 Dialog Ribbon | False | 360x25 |
| Tools3000_MessageWindow | Tools3000MessageWindow | False | 0x0 |

完整顶层窗口（含 helper/IME）见 ignored `build/acceptance-evidence/03-win32-silent/observation.json`。

#### 04-gpui-nonsilent 窗口明细

| Class | Title | Visible | Size |
| --- | --- | --- | --- |
| Tools3000_PasteQueueOverlay |  | False | 1x1 |
| Tools3000_ToastOverlay |  | False | 600x80 |
| Tools3000_SpotlightOverlay |  | False | 1x1 |
| Zed::PlatformWindow |  | False | 16x16 |
| tooltips_class32 |  | False | 0x0 |
| Tools3000_DialogRibbonOverlay | Tools3000 Dialog Ribbon | False | 360x25 |
| Tools3000_MessageWindow | Tools3000MessageWindow | False | 0x0 |

完整顶层窗口（含 helper/IME）见 ignored `build/acceptance-evidence/04-gpui-nonsilent/observation.json`。

#### 05-auto-nonsilent 窗口明细

| Class | Title | Visible | Size |
| --- | --- | --- | --- |
| Tools3000_PasteQueueOverlay |  | False | 1x1 |
| Tools3000_ToastOverlay |  | False | 600x80 |
| Tools3000_SpotlightOverlay |  | False | 1x1 |
| Zed::PlatformWindow |  | False | 16x16 |
| tooltips_class32 |  | False | 0x0 |
| Tools3000_DialogRibbonOverlay | Tools3000 Dialog Ribbon | False | 360x25 |
| Tools3000_MessageWindow | Tools3000MessageWindow | False | 0x0 |

完整顶层窗口（含 helper/IME）见 ignored `build/acceptance-evidence/05-auto-nonsilent/observation.json`。

### 4.2 模块与日志

- 运行中模块数依次为 89、94、78、94、94；每条均确认 15 个业务/运行时模块从 staging 加载。
- 禁止模块（WebView/msedge/EmbeddedBrowser）均为 0。
- 每条捕获日志的 `CRITICAL`/`FATAL`/`panicked at` 均为 0。
- gpui/auto 日志均出现 `GPUI host runtime starting` 与 `GPUI ready: capabilities=0x7`。
- win32 日志出现 `[WindowKit] Disabled by GPUI migration policy; controller remains inactive`，没有启动 GPUI runtime。
- `01-gpui-silent` 额外出现 `[error] GPUI did not stop within 3000ms: -9`；其余 4 条无 error 级日志。
- 所有用例均有 10 条热键冲突 warning：Translate Selection、Toggle Paste Queue Recording、Repeat Last Capture、Record、OCR、Pin Toggle、Pin Hide All、Pin Arrange、Mute System Audio、Mute Microphone。

## 5. 产品问题与验收限制（只记录，未改源码）

1. **GPUI 停止超时错误**：`01-gpui-silent` 在关闭阶段记录 `GPUI did not stop within 3000ms: -9`。脚本最终 PASS，但该 error 不被现有严重日志断言覆盖，建议单独跟踪。
2. **非 silent 未呈现可见窗口**：`--gpui=gpui` 与 `--gpui=auto` 非 silent 均只有隐藏 16×16 `Zed::PlatformWindow`。当前命令未传 `-ExpectWindowClass`/`-ExpectWindowTitle`，因此脚本 PASS 不代表可见 UI 已验收；需确认这是否为 `--lifecycle-test-instance` 的预期行为。
3. **win32 模式无活动窗口控制器**：日志明确记录 WindowKit 被 GPUI migration policy 禁用。本次只验证进程/模块/日志与隐藏辅助窗口，不把它解释为 win32 UI 可用。
4. **全局热键冲突**：隔离 sandbox 不隔离桌面全局热键；与生产实例并跑时出现 10 条 `error=1409` warning。该现象未造成本次启动失败。

## 6. 生产实例与数据完整性

| 项目 | 运行前 | 运行后 | 结论 |
| --- | --- | --- | --- |
| PID | 25528 | 25528 | PASS |
| 路径 | `deploy_dist\Tools3000.exe` | 同左 | PASS |
| 命令行 | `"...\Tools3000.exe" --silent` | 同左 | PASS |
| 启动时间 | `2026-12-21T20:22:46.1711203+08:00` | 同左 | PASS |
| `deploy_dist` | 50 个文件 | 50 个文件；路径/长度/UTC 修改时间/SHA-256 差异 0 | PASS |
| 真实配置 SHA-256 | `D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9` | `3494DC60AC3020CAFC5ED78641730DE75924675B86FB9F0887617D9904E012D8` | PASS（生产进程验收前自行更新；测试未修改） |

真实配置路径：`C:\Users\Admin\AppData\Local\Tools3000\config\config.json`。

根因证据：生产日志 `C:\Users\Admin\AppData\Local\Tools3000\logs\tools3000.log` 记录：

```text
[2026-12-22 01:34:46.199] [info] [tid:15336] [20261222-013446-ADD7] 更新检查完成: upToDate
```

`config.json` 的 LastWriteTime 为 `2026-12-22T01:34:46.4002790+08:00`，`config.json.bak` 为 `2026-12-22T01:34:46.4042763+08:00`，两者 SHA-256 均为 `3494DC60AC3020CAFC5ED78641730DE75924675B86FB9F0887617D9904E012D8`。该时间早于首条实际验收启动 `01:35:49`，且之后验收运行期间 mtime 未再变化。5 条验收捕获日志中，真实配置路径出现次数为 0，日志均指向各自 Temp sandbox。因此该项是生产 PID 25528 自身在验收前更新检查导致，并非测试实例修改；未改写或恢复用户配置。

脚本自有 PID（含首次监控包装器异常时由脚本自行清理的 28556）28556、28428、7740、16748、21736、20972 均已不存在；Temp 下 `tools3000_gpui_sandbox_*` 残留为 0。未按进程名杀进程，未触碰 PID 25528。

## 7. 状态汇总

| 检查项 | 状态 |
| --- | --- |
| 静态直接/间接依赖闭包 | PASS |
| dry-run 与脚本安全测试 | PASS |
| `--gpui=win32 --silent` | PASS |
| `--gpui=auto --silent` | PASS |
| `--gpui=gpui --silent` | PASS |
| `--gpui=gpui` 非 silent（脚本断言） | PASS |
| `--gpui=auto` 非 silent（脚本断言） | PASS |
| 可见 UI 呈现 | NOT RUN（未观察到可见窗口） |
| 生产 PID / `deploy_dist` 完整性 | PASS |
| 真实配置完整性 | PASS（验收前由生产进程更新检查写入；测试未修改） |
| 运行时依赖阻塞 | 已解除 |

## 8. 证据与未验证项

原始输出、依赖闭包、逐文件哈希、窗口/模块快照和前后核对 JSON 位于 ignored `build/acceptance-evidence/`；staging 位于 ignored `build/gpui-test-rerun/`。均未提交。

首次运行 01 时，只读监控包装器因重定向 stdout 的共享模式冲突退出；原验收脚本继续自行完成并清理 PID 28556。随后修正为共享读取并重跑 01，得到表中 canonical PID 28428 与退出码 0。

未验证：可见 UI 的实际呈现与交互；delay-load FFmpeg/OpenCV 功能路径（本次只做静态闭包和 staging 校验，未执行捕获功能）。未生成截图，因为没有可见窗口。
