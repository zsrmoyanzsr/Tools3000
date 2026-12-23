# GPUI 宿主集成方案（第一波）

写于 2026-12-21（UTC+8），2026-12-23 更新到 PR #65 与 GPUI v2 生产部署之后。本文保留 `tools3000_ui_gpui` 接入 `Tools3000.exe` 的设计依据；runtime/C ABI、三窗、宿主适配、v2 后端扩展、设置/主题与部署均已实现。真实生产动态验收仍有 NOT RUN 项。

当前生产基线是 PID **26952** 运行的 GPUI v2 `deploy_dist\Tools3000.exe --silent`，日志为 `mode=auto, generation=1`、`ready capabilities=0x7`，`Alt+Space` / `Win+V` 已注册。生产部署详情与备份见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

## 实施状态（截至 2026-12-23）

| 项目 | 状态 | 证据 / 边界 |
| --- | --- | --- |
| GPUI foundation 与冒烟窗 | 已实现并有历史实测 | PR #6；冒烟窗 440×240、`Tools3000 GPUI`，见 [19-gpui-build-result.md](19-gpui-build-result.md) |
| nightly 与 rustflags | 已实现 | `cargo +nightly`；`-Zcrate-attr=feature(drop_guard)` 与 `-Zcrate-attr=feature(trim_prefix_suffix)` 同时传入 |
| vendor 策略 | 本地离线资产，不提交 | `vendor/`、`.cargo/config.toml` 本地 ignored；CI 联网拉取 crates.io 锁定依赖 |
| C ABI / runtime | 已实现 | PR #10；`lib.rs`、`runtime.rs`、`bridge.rs`、`include/t3k_gpui.h` 已提供版本化 ABI、独立 UI 线程、异步队列和停止协议 |
| 模型 / 主题 / shared shell | 已导出 | PR #12、#14、#15、#17；三个窗口可复用模型、主题令牌和 Win32 show/hide/visibility 助手 |
| 三窗 | 已合入 | #18/#20/#21 分别启用 launcher/clipboard/settings bit 0/1/2，汇总 `0b111`；真实交互仍未验收 |
| 宿主路由与回退 | 已合入 | #23 已接入 `main.cpp`/`GpuiHostAdapter`，支持 `win32/auto/gpui`、fallback、ready/fatal/stopped 与停止等待 |
| CMake 与链接 CI | 已合入并构建 | #19/#28 提供可选 target、链接 fixture 与重复符号守卫；#43/#44 已执行 ON Release 构建 |
| 图片路径 | 已恢复 | #36 增加安全 `imagePath` 注入；#38 误回退了 `src/main.cpp`/`PROTOCOL.md`，#43 恢复并加强 canonical/blob 目录校验 |
| 设置几何 | 已合入 | #38 增加 DPI-aware 恢复/持久化与 work area 夹紧；#43 修复窄工作区 clamp panic |
| 字体回退 | 已合入 | #42 实际应用 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI，Consolas 也有 CJK 回退；119 lib 测试 |
| Shutdown | 已修复 | #44 在无窗口 runtime 直接 `PostThreadMessageW(WM_QUIT)` 唤醒；stop 0 ms |
| 隔离验收 | 已执行 / 部分 NOT RUN | #25/#32/#33/#39/#41 提供脚本、host-smoke 与补跑；可见设置/剪贴板交互仍 NOT RUN |
| 生产部署 | 已切换 | 2026-12-23 21:51 启动 PID 26952；`deploy_dist` 52 文件、仅 3 个插件；真实配置哈希未变；备份 `deploy-backups\v2-20261223-215037\deploy_dist` |
| #45 启动竞态 | 已合入 | strict `--show-search` 在 runtime ready 前排队，`onReady` 后显示可见 `Zed::Window`；strict show-search/silent 隔离验收均 `EXIT=0` |
| #46 启动器图标 | 已合入 | 优先加载本地图片 `icon_path`；EXE/LNK/无效路径仍回退字形占位；123 lib 测试通过，真实渲染待验收 |
| v2 宿主/后端 | 已合入并部署 | #61：`settings.get` 全量扩展、新方法、`__deferred` 延迟应答、pins 持久化、`sourceApp`、热更新、托盘更新入口 |
| v2 设置/主题 | 已合入并部署 | #62/#63/#65：7 页设置、外观模式/强调色/密度、快捷键/关于、Spotlight 路由、多窗 `palette()` 与 `appearance.changed` 刷新 |
| v2 性能 | 已合入并部署 | #64：共享 `InstalledAppIndex`、非阻塞卸载查找、FIFO 异步截图复制 |
| 端到端验收 | 部分 NOT RUN | 隔离 staging 与构建/测试通过；真实生产逐项交互、IME、多 DPI、Everything、OCR、原生对话框与签名仍未完成 |

PR #1–#46 的历史合入状态见下文；PR **#59–#65 已全部合并到 `integration/gpui`**。当前仓库 GitHub Actions 已禁用/不触发，PR 无 checks 报告；验证以本地构建/测试与隔离 staging 为准，CI 空列表不能当作通过。历史文档 PR #22 的远端状态本次未重新核对。

### 当前宿主集成状态（2026-12-23）

- **#36 → #38 → #43 imagePath**：#36 为剪贴板图片增加宿主校验后的绝对 `imagePath`；#38 修改设置几何时误回退了 `src/main.cpp` 与 `PROTOCOL.md` 的相关改动；#43 重新注入路径，并要求 canonical 文件仍位于 clipboard blob 目录、扩展名为 PNG、不是 reparse/stale 路径。
- **#38/#43 设置几何**：设置窗保存/恢复物理像素几何并按保存 DPI 与目标 DPI 缩放；#43 修复窄工作区下 `right - width` 早于 clamp 导致的 panic，现在先夹紧尺寸再夹紧位置。
- **#42 字体**：`FontFallbacks` 已从令牌定义变为三窗实际使用；主链为 HarmonyOS Sans SC → Microsoft YaHei UI → Segoe UI，Consolas 也附加同一 CJK 回退链。
- **#44 shutdown**：无窗口 runtime 以前可能等不到 command pump；现在记录 GPUI UI 线程 ID，并在首次停止转换时直接投递 `WM_QUIT`，失败才回退 command pump。
- **#41 验收脚本**：host-smoke 支持单窗口参数；严重日志断言覆盖 `GPUI did not stop within`；`-ShowLauncher` 追加 `--show-search`，禁止与 `-Silent` 组合。
- **#45 strict 启动竞态**：strict GPUI 下 `--show-search` 在 runtime ready 前排队，`onReady` 后显示可见 `Zed::Window`；本地隔离验收 `--gpui=gpui --show-search` 为 `EXIT=0`，`--gpui=gpui --silent` 无可见日常窗口且 `EXIT=0`，无 strict-mode launcher 错误。
- **#46 启动器图标**：优先使用 `row.icon_path` 的本地图片；仅接受绝对磁盘路径、支持的图片扩展名和已存在的常规文件，拒绝相对路径、UNC、目录、缺失文件及 EXE/LNK。加载中/解码失败仍显示字形占位；123 个 lib 测试通过，真实渲染与多 DPI 仍待实窗验收。
- **v2 宿主后端（#61）**：`settings.get` 全量扩展；新增 `hotkey.*`、`plugins.*`、`dialog.updateConfig`、`appearance.update`、`app.*`、`config.*`、`launcher.pin/action`、`clipboard.ocr/exportHistory/importHistory`；`GpuiHostAdapter` 支持 `{"__deferred":true}` 延迟应答；pins 持久化与 `pinned` / `sourceApp` 行字段生效。
- **v2 设置与主题（#62/#63/#65）**：7 页设置、快捷键/关于、Spotlight `spotlight.updateSettings` 路由；`theme::palette()` 与密度应用到启动器/剪贴板/预览；`appearance.changed` 触发刷新；原生标题栏跟随主题。
- **v2 性能（#64）**：`InstalledAppIndex` 移入 `Tools3000Core` 共享实例；卸载查询只读快照 + 后台 worker（5 分钟 TTL）；截图剪贴板复制 FIFO 异步 worker（epoch 校验、shutdown 排空 join）。
- **生产/数据边界**：旧 PID 26544 已优雅停止，当前 PID **26952** 自 2026-12-23 21:51:07 运行 GPUI v2 `--silent`；`deploy_dist` 52 文件、仅 Capture/Search/DialogEnhancer 3 插件，无 Keycast/WindowKit 残留；真实 `config.json` SHA-256 保持 `9360DA4C87E662DD85C2092BEE354894A278ADF1AFEBF11631A9BD1318A079A6`。

下面第 1–9 节保留原方案。凡与上表不一致的“空壳 / 缺 vendor / 尚未编出 / 尚未接入”表述，均以原始设计时点为历史背景，不代表 2026-12-23 的代码状态。

## 1. 结论与当前事实

### 1.1 选定的宿主模型

第一波采用**单进程、双 UI 线程、原生托盘保留**：

- Win32 主线程继续拥有隐藏消息窗 `Tools3000_MessageWindow`、`MainThreadDispatcher`、全局热键、原生托盘、插件和现有 C++ 服务。
- Rust GPUI 在独立线程创建自己的 platform/application，并拥有该线程上的 GPUI 窗口、实体、焦点和输入事件循环。
- C ABI 只负责异步投递命令和事件；两个 UI 线程之间不做同步等待。
- 启动器、剪贴板、设置三个窗口按能力就绪逐个从 Win32 切到 GPUI。托盘右键菜单继续使用现有原生实现。
- GPUI 初始化失败、尚未就绪或对应窗口尚未实现时，`auto` 模式回退到现有 Win32 窗口；`win32` 模式完全强制旧路径。

不建议第一波把 GPUI 事件循环嵌进现有 `GetMessageW` 循环，也不建议把托盘、热键和插件生命周期一并搬进 Rust。那会把本次迁移扩大成主程序重写，并破坏当前可回退基线。

### 1.2 已核对的代码事实

| 事实 | 证据 |
| --- | --- |
| 主入口是 `wWinMain`，主线程以 `CoInitializeEx(..., COINIT_APARTMENTTHREADED)` 初始化 COM | `src/main.cpp:533`、`src/main.cpp:685` |
| 主线程先创建隐藏消息窗，再初始化 `MainThreadDispatcher`，随后初始化托盘、热键、插件等子系统 | `src/main.cpp:912-928` |
| 当前消息循环是主线程 `GetMessageW / TranslateMessage / DispatchMessageW` | `src/main.cpp:966-972` |
| `Toggle Search` 当前直接调用 `NativeCommandWindow::toggleSearch()` | `src/main.cpp:1457-1481` |
| `Toggle Clipboard` 当前经 `MainThreadDispatcher` 调用 `ClipboardWindow::toggle()` | `src/main.cpp:2717-2738` |
| 托盘设置/搜索/剪贴板回调当前分别直接调用 Win32 设置窗、启动器和剪贴板窗 | `src/main.cpp:1272-1286` |
| 设置关闭只隐藏；设置页退出通过向主消息窗发送 `WM_CLOSE` 完成 | `src/ui/SettingsWindow.cpp:357-366`、`src/ui/SettingsWindow.cpp:993-996`、`src/ui/SettingsWindow.cpp:1285-1297` |
| 剪贴板粘贴前解析目标前台窗口，必要时先隐藏自己并激活目标，再调用 `ClipboardManager::activateItem` | `src/ui/ClipboardWindow.cpp:1109-1119` |
| 主线程退出时先 flush 配置/统计，再销毁窗口、关闭剪贴板、卸插件和钩子 | `src/main.cpp:975-1002`、`src/main.cpp:4021-4084` |
| `t3k_gpui_*` 已实现版本化 C ABI；`t3k_gpui_start` 在独立线程启动 GPUI runtime，控制函数异步入队 | `src/ui_gpui/src/lib.rs`、`src/ui_gpui/src/runtime.rs`、`src/ui_gpui/src/bridge.rs` |
| GPUI 冒烟源码使用 `gpui_platform::application()`，已编出 exe 并实际开窗 | `src/ui_gpui/src/smoke.rs`、`handoff/19-gpui-build-result.md` |
| shared shell 与模型已合入；启动器/设置窗口能力位为 bit 0/bit 2，剪贴板能力位仍为 0 | `src/ui_gpui/src/window_shell.rs`、`src/ui_gpui/src/*_model.rs`、`src/ui_gpui/src/{launcher,clipboard,settings}.rs` |

### 1.3 当前 GPUI 构建资产状态

2026-12-22 重新核对到：

- `Cargo.lock` 已记录锁定依赖，包括 `gpui_platform` 和 `gpui_platform_windows 0.3.0`。
- 本机 `vendor/` 已补齐并用于离线复验，但它是 ignored 本地资产，不进入 Git/PR；CI 不依赖 vendor。
- 本机 `.cargo/config.toml` 指向 `vendored-sources`；干净克隆/CI 使用 crates.io，并显式设置两个 rustflags。
- 冒烟 exe 已成功构建并实际开窗；runtime/C ABI 与 shared shell 已通过 PR 合入。
- 构建仍须显式使用 nightly。默认 stable 工具链不变，`gpui 0.3.0` 所需 feature gate 由 rustflags 注入，vendor 中的上游源码保持未修改。

因此，CMake 接入已不再被“vendor 缺包 / C ABI 空壳 / 冒烟未编出”阻塞；PR #19 已新增 Cargo target，剩余工作是处理 Windows 链接与 CRT，并在隔离宿主构建上验证。

## 2. CMake 与构建接入

### 2.1 与现有 CMake 直接 `rustc` 静态库并存

当前 CMake 已有一条独立的 Rust 构建路径：

- 内容搜索：`src/service/rust_content/src/lib.rs` → `build/lib/tools3000_content_rs.lib`。
- 剪贴板：`src/clipboard/rust_clipboard/src/lib.rs` → `build/lib/tools3000_clipboard_rs.lib`。
- 键盘重映射：`src/keyboard_remapper/rust_engine/src/lib.rs` → `build/lib/tools3000_kbd_remap_rs.lib`。

它们都由 `find_program(RUSTC_EXECUTABLE rustc ...)` 找到的编译器直接执行，命令形态是：

```text
rustc --edition 2021 --crate-type staticlib --target <triple> -C opt-level=3 -C panic=abort ...
```

对应实现见 `CMakeLists.txt:293-384`。这条路径不要改成 Cargo，也不要为了 GPUI 把机器默认工具链切成 nightly。

GPUI 使用 Cargo 依赖图，已由 PR #19 增加独立 Cargo custom target：

- 现有 `tools3000_clipboard_rs_target`、`tools3000_content_rs_target`、`tools3000_kbd_remap_rs_target` 保持原样。
- `tools3000_ui_gpui_target` 已加入，显式执行 `cargo +nightly`。
- `Tools3000.exe` 直接链接 GPUI staticlib；不要链进 `Tools3000Core.dll`，也不要链进 `ui_objects`。
- 不把 GPUI 加入现有单元测试 target 的公共依赖，避免每次 UI/Core 测试都重编 GPUI。

### 2.2 建议的 CMake 形态

PR #19 已合入以下 CMake 形态；这里保留设计说明。`option` / Cargo target 位于现有 Rust 静态库目标附近，所有引用 `Tools3000` 的 `add_dependencies` / `target_link_libraries` 均放在现有 `add_executable(Tools3000 ...)` 之后：

```cmake
option(TOOLS3000_ENABLE_GPUI "Build the Rust GPUI daily UI host" OFF)

if(TOOLS3000_ENABLE_GPUI)
    if(NOT CMAKE_SYSTEM_NAME STREQUAL "Windows")
        message(FATAL_ERROR "Tools3000 GPUI host currently requires Windows")
    endif()

    find_program(CARGO_EXECUTABLE NAMES cargo cargo.exe
        HINTS "$ENV{CARGO_HOME}/bin" "$ENV{USERPROFILE}/.cargo/bin")
    if(NOT CARGO_EXECUTABLE)
        message(FATAL_ERROR "cargo not found; cannot build tools3000_ui_gpui")
    endif()

    if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(ARM64|aarch64)$" OR
       VCPKG_TARGET_TRIPLET MATCHES "^arm64")
        message(FATAL_ERROR "First GPUI integration is x64-only")
    elseif(CMAKE_SIZEOF_VOID_P EQUAL 8)
        set(GPUI_TARGET_TRIPLE "x86_64-pc-windows-msvc")
    else()
        message(FATAL_ERROR "First GPUI integration is x64-only")
    endif()

    set(GPUI_PROJECT_DIR "${CMAKE_SOURCE_DIR}/src/ui_gpui")
    set(GPUI_TARGET_DIR "${CMAKE_BINARY_DIR}/ui_gpui-target")
    set(GPUI_CARGO_LIB
        "${GPUI_TARGET_DIR}/${GPUI_TARGET_TRIPLE}/release/tools3000_ui_gpui.lib")
    set(GPUI_STATICLIB "${CMAKE_BINARY_DIR}/lib/tools3000_ui_gpui.lib")

    # Always let Cargo decide whether its incremental rebuild is a no-op. This
    # avoids maintaining a DEPENDS list for thousands of vendored files.
    add_custom_target(tools3000_ui_gpui_target
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${CMAKE_BINARY_DIR}/lib"
        COMMAND "${CARGO_EXECUTABLE}" +nightly build
            --release --locked --offline --lib
            --manifest-path "${GPUI_PROJECT_DIR}/Cargo.toml"
            --target "${GPUI_TARGET_TRIPLE}"
            --target-dir "${GPUI_TARGET_DIR}"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "${GPUI_CARGO_LIB}" "${GPUI_STATICLIB}"
        BYPRODUCTS "${GPUI_STATICLIB}"
        WORKING_DIRECTORY "${GPUI_PROJECT_DIR}"
        COMMENT "Building tools3000_ui_gpui with cargo +nightly"
        VERBATIM)

endif()
```

在现有 `add_executable(Tools3000 ...)` 和 `target_link_libraries(Tools3000 ...)` 附近再加：

```cmake
if(TOOLS3000_ENABLE_GPUI)
    add_dependencies(Tools3000 tools3000_ui_gpui_target)
    target_link_libraries(Tools3000 PRIVATE "${GPUI_STATICLIB}")
    target_compile_definitions(Tools3000 PRIVATE TOOLS3000_HAS_GPUI=1)
endif()
```

实现时注意：

1. `+nightly` 是 `cargo` 的独立参数，不能并进可执行文件路径。
2. 使用 `--locked --offline`，确保 CI 和本机都只消费已提交的 lock/vendor，不临时联网拉包。
3. 使用显式 `--target`，避免 host target 与 CMake 架构不一致；产物路径因此包含 target triple。
4. 使用独立 `build/ui_gpui-target`，不要把 Cargo 的 `target/` 当部署目录，也不要混入现有 `build/bin`。
5. 第一波只支持 x64。现有 deploy 支持 arm64，但 GPUI Windows 后端和 nightly target 尚未验证；arm64 构建应保持 `TOOLS3000_ENABLE_GPUI=OFF`，不能默认失败。
6. 如果团队更希望使用 `add_custom_command(OUTPUT ...)`，至少要把 `Cargo.toml`、`Cargo.lock`、所有 `src/*.rs` 和本地 `.cargo/config.toml` 列入依赖；vendor 是 ignored 本地资产，不应作为仓库依赖。Always-run Cargo target 更简单可靠。

### 2.3 输出路径与发布产物

| 产物 | 路径 | 是否部署 |
| --- | --- | --- |
| GPUI Cargo 中间产物 | `build/ui_gpui-target/<triple>/release/` | 否 |
| GPUI staticlib | `build/lib/tools3000_ui_gpui.lib` | 否，链入 exe |
| 主程序 | `build/bin/Release/Tools3000.exe` | 是 |
| Cargo PDB/增量文件 | `build/ui_gpui-target/` | 否 |
| vendor 源码 | `src/ui_gpui/vendor/` | 否，仅构建期使用 |

staticlib 方案下，GPUI 代码最终进入 `Tools3000.exe` 签名覆盖范围；不需要额外部署 Rust runtime DLL、`gpui_platform*.dll`、vendor 或 Cargo target 目录。若后续改为动态 Rust DLL，必须重新设计部署、签名、卸载和回退，不属于第一波。

### 2.4 CRT、panic 与链接库

#### CRT

当前 CMake 没有显式设置 `CMAKE_MSVC_RUNTIME_LIBRARY`，MSVC 默认使用动态 CRT；现有 `build/Tools3000.vcxproj` 的 Release 配置也明确是 `MultiThreadedDLL`（`/MD`）。Rust `windows-msvc` 默认也使用动态 CRT，但必须用实际产物验证，不能只靠默认值：

- C++ 与 Rust staticlib 必须使用同一 CRT 模型；第一波保持动态 CRT，不全局切 `/MT`。
- 不要在 GPUI Cargo 配置中启用 `+crt-static`，除非同时把整个 C++ 产品切到静态 CRT。
- 建议在 Cargo release profile 增加 `panic = "abort"`，与现有 Rust staticlib 一致，避免 Rust unwind 与 C++ 异常机制跨 ABI 冲突。
- 用 `dumpbin /DIRECTIVES` 检查最终 exe 和 staticlib 是否混入 `LIBCMT` / `MSVCRT` 两套默认库；出现 LNK4098、LNK2038 或重复 CRT 符号时先停下修正，不能用 `/NODEFAULTLIB` 掩盖。

#### 链接库

现有 `TOOLS3000_RUST_STD_WIN_LIBS` 已包含：

```text
ntdll userenv ws2_32 bcrypt synchronization
```

GPUI 还会引入 Windows 平台和图形依赖。`Cargo.lock` 已显示 Windows 后端依赖 `gpui_renderer_d3d11`、`accesskit_windows`、`windows 0.62` 等，因此候选系统导入库包括：

```text
d3d11 dxgi dcomp dwmapi d2d1 dwrite windowscodecs
shcore propsys version uiautomationcore user32 gdi32
ole32 oleaut32 advapi32 shell32 bcrypt ws2_32
userenv ntdll synchronization
```

**这不是最终清单。** 必须以第一次真实链接的 LNK2019/LNK1120 和 COFF 未解析符号审计为准，只保留实际需要的库。不要把整个候选列表无差别加入所有 target；只加到 `Tools3000`。

#### 发布构建注意点

- 继续使用 Release、`/INCREMENTAL:NO`、`/OPT:REF`、`/OPT:ICF`；Rust 侧当前已有 `lto = "thin"`、`codegen-units = 1`，冷链接可能很慢且吃内存。
- 保留现有 `/DEBUG` 生成的 C++ PDB 用于崩溃定位；Rust 调试信息策略另行评估，不要在未验证前全局 strip。
- 最终 exe 仍嵌入 `src/Tools3000.manifest` 的 PerMonitorV2 声明；链接后检查 manifest 没有被 GPUI 依赖覆盖。
- 签名在静态链接完成后进行。staticlib 内的 Rust 代码随 exe 一起签名，不需要单独签 `.lib`。

### 2.5 nightly 与 vendor 可复现性

当前构建基线：

1. 记录 `cargo +nightly --version`、`rustc +nightly --version` 和 `Cargo.lock` 哈希。
2. 本机可用 ignored 的 `vendor/` 与 `.cargo/config.toml` 做 `--offline` 复验；两者都不提交。
3. 干净克隆/CI 不依赖 vendor，由 crates.io 联网拉取锁定依赖，并显式传入两个 rustflags。
4. 冒烟构建与实际开窗已有历史证据；升级 nightly、lock 或重新 vendor 后仍应重新冒烟。
5. 后续 CMake target 必须复用相同 nightly、rustflags 和 `--locked` 策略。

不要依赖“nightly 永远向后兼容”。当前 nightly 日期与 `Cargo.lock` 共同构成可复现构建基线；升级 nightly 或重新 vendor 都视为需要重新冒烟的构建变更。

## 3. 运行时与 C ABI 设计

### 3.1 线程归属

| 线程 | 拥有 | 不允许 |
| --- | --- | --- |
| Win32 主线程 | 隐藏消息窗、`MainThreadDispatcher`、热键、托盘、插件、`ClipboardManager`、配置/日志、Win32 fallback 窗口 | 直接调用 GPUI entity/window/focus API；在等待 GPUI 停止时阻塞消息循环 |
| GPUI UI 线程 | GPUI application、window、entity、focus、IME、渲染、GPUI 窗口消息循环 | 直接调用 C++ 窗口、托盘、`ClipboardManager` 或同步等待主线程 |
| Rust 后台/宿主工作线程 | 搜索、索引、图片解码、IO | 直接操作 UI；跨线程只发命令/事件 |

GPUI UI 线程的 COM apartment 由 `gpui_platform` 按自身要求初始化；不要复用主线程 STA，也不要把主线程的 `CoInitializeEx` 结果当成 GPUI 线程已初始化。

### 3.2 建议的 C ABI 外壳

PR #10 已实现版本化 ABI，头文件位于 `src/ui_gpui/include/t3k_gpui.h`，协议见 [PROTOCOL.md](../src/ui_gpui/PROTOCOL.md)。以下保留原建议契约作为设计依据；当前业务方法名和 payload schema 以头文件、协议与 `handoff/15-gpui-contracts.md` 为准。

```c
#include <stdint.h>

#define T3K_GPUI_ABI_VERSION 1u

enum {
    T3K_GPUI_CAP_LAUNCHER  = 1u << 0,
    T3K_GPUI_CAP_CLIPBOARD = 1u << 1,
    T3K_GPUI_CAP_SETTINGS  = 1u << 2
};

typedef struct T3kGpuiHostV1 T3kGpuiHostV1;

typedef void (*T3kGpuiReadyFn)(uint32_t capabilities, void* userdata);
typedef void (*T3kGpuiFatalFn)(int32_t code, const char* utf8, uint32_t len, void* userdata);
typedef void (*T3kGpuiVisibilityFn)(uint32_t kind, int32_t visible, void* userdata);
typedef void (*T3kGpuiStoppedFn)(int32_t exit_code, void* userdata);
typedef void (*T3kGpuiQuitFn)(void* userdata);

typedef int32_t (*T3kGpuiHostInvokeFn)(
    uint64_t request_id,
    const char* method_utf8, uint32_t method_len,
    const char* params_utf8, uint32_t params_len,
    void* userdata);

struct T3kGpuiHostV1 {
    uint32_t struct_size;
    uint32_t abi_version;
    void* userdata;
    T3kGpuiReadyFn on_ready;
    T3kGpuiFatalFn on_fatal;
    T3kGpuiVisibilityFn on_visibility;
    T3kGpuiStoppedFn on_stopped;
    T3kGpuiQuitFn on_quit_requested;
    T3kGpuiHostInvokeFn invoke_host;
};

int32_t t3k_gpui_abi_version(void);
int32_t t3k_gpui_start(const T3kGpuiHostV1* host);

int32_t t3k_gpui_toggle_launcher(void);
int32_t t3k_gpui_toggle_clipboard(void);
int32_t t3k_gpui_show_settings(void);
int32_t t3k_gpui_hide_launcher(void);
int32_t t3k_gpui_hide_clipboard(void);
int32_t t3k_gpui_hide_settings(void);

int32_t t3k_gpui_post_event(const char* utf8, uint32_t len);
int32_t t3k_gpui_host_response(
    uint64_t request_id, int32_t status, const char* utf8, uint32_t len);

int32_t t3k_gpui_request_stop(void);
int32_t t3k_gpui_wait_stopped(uint32_t timeout_ms);
```

ABI 规则：

- 所有导出函数为 `#[no_mangle] pub extern "C"`，只使用固定宽度整数、函数指针和显式长度字符串。
- 字符串统一 UTF-8，调用方传入的指针只在函数/回调期间有效；Rust 必须立即复制。
- 不使用 `bool`、`wchar_t*`、Rust `String/Vec`、C++ 引用、异常或 STL 容器跨 ABI。
- `struct_size` 用于前向兼容；`abi_version` 不匹配时 `t3k_gpui_start` 返回负数且不启动线程。
- `t3k_gpui_toggle_*` 等返回值表示“命令已接受/已处于目标状态/尚未就绪”，不表示窗口已经显示；真实可见性由 `on_visibility` 异步返回。
- 所有控制函数必须是线程安全的。它们只入队，不直接访问 GPUI 对象。
- `invoke_host` 返回“已接受”后由 C++ 异步处理；响应通过 `t3k_gpui_host_response(request_id, ...)` 回到 GPUI 线程。request id 允许乱序完成。
- 宿主回调函数不得抛 C++ 异常；Rust 侧在进入 FFI 前校验并记录错误。Release 使用 `panic = "abort"` 时，Rust panic 是进程级 fatal，不能承诺转换成 `on_fatal`；若未来要求可恢复 panic，必须另行调整 unwind 策略并增加 `catch_unwind` 边界。

### 3.3 真实生命周期

PR #10 已实现以下状态机与启停流程；#23 已接入宿主侧停止等待，#44 修复无窗口 runtime 的唤醒：

```text
Created -> Starting -> Ready -> Stopping -> Stopped
              |          |
              +----------+----> Failed
```

`t3k_gpui_start`：

1. 校验 ABI/host 指针，复制 callback 表，保存 `userdata`。
2. 用原子状态保证全进程只启动一次；重复调用返回“已启动/已就绪”。
3. 创建专用线程，在该线程初始化 GPUI platform 并进入 application 事件循环。
4. **不创建或显示任何日常窗口**，不调用 `activate(true)`，不打开设置。
5. platform 就绪后回调 `on_ready(capabilities)`；失败回调 `on_fatal`。

`Ready` 后：

- `toggle_launcher` / `toggle_clipboard` / `show_settings` 入 GPUI 命令队列。
- 重复 `show_settings` 只聚焦/恢复已有设置窗，不创建第二个实例。
- 窗口实际显示、隐藏、关闭时发 `on_visibility`，宿主据此更新内部状态。

停止协议：

1. 宿主 `WM_CLOSE` 先进入 Stopping，停止接收新命令，调用 `t3k_gpui_request_stop()`。
2. Rust 在 GPUI UI 线程关闭窗口、完成最后一次状态/持久化请求，然后退出事件循环。
3. Rust 回调 `on_stopped`；宿主主线程收到后调用有超时的 `t3k_gpui_wait_stopped()`，再继续现有 C++ 清理。
4. 不在 GPUI UI 线程回调里 join 自己，也不在主线程同步等待一个仍可能回调宿主的 GPUI 线程。

现有 `MessageWindowProc` 的 `WM_CLOSE` 会立即 `PostQuitMessage`（`src/main.cpp:4446-4476`）。接入后必须把它改成两阶段退出，否则 GPUI 线程来不及停止和 flush。

### 3.4 热键、托盘与消息桥路由

| 来源 | 当前路由 | GPUI 接入后的路由 |
| --- | --- | --- |
| `Toggle Search` / Alt+Space | `HotkeyManager` → `NativeCommandWindow::toggleSearch()` | 热键仍在 Win32 主线程注册；宿主路由器在 GPUI launcher 能力就绪时调用 `t3k_gpui_toggle_launcher()`，否则调用 Win32 |
| `Toggle Clipboard` / Win+V | `HotkeyManager` → `MainThreadDispatcher` → `ClipboardWindow::toggle()` | 宿主主线程调用 `t3k_gpui_toggle_clipboard()` 或 Win32 fallback；不新增第二套全局热键 |
| 托盘“搜索” | `TrayIcon::onSearch` → Win32 启动器 | 同一个宿主路由器 |
| 托盘“历史剪贴板” | `TrayIcon::onClipboard` → Win32 剪贴板 | 同一个宿主路由器 |
| 托盘“设置” | `TrayIcon::onOpenSettings` → `showSettingsWindow()` | 同一个宿主路由器；GPUI 未就绪时仍走 Win32 |
| 截图、录屏、贴图、管理员重启、退出 | 原生 C++ 路径 | 保持不变 |
| 托盘图标与右键菜单 | `TrayIcon` / 原生菜单 | 第一波保持不变，不做 GPUI 托盘 |
| C++ → GPUI 事件 | `MessageBridge::pushEvent` | C++ 适配层注册名为 `gpui` 的 event pusher，序列化后调用 `t3k_gpui_post_event` |
| GPUI → C++ 请求 | 无 | Rust 调用 `invoke_host`；C++ 适配层投递到主线程，再走 `MessageBridge::handleMessageAsync` / 已注册 handler |
| 剪贴板粘贴 | Win32 窗口解析目标并调用 `ClipboardManager` | GPUI 只发 item id、纯文本/自动粘贴标志和宿主保存的目标令牌；实际激活与粘贴留在 Win32 主线程 |

路由适配建议集中在 `src/main.cpp` 和一个新头文件中，不修改三个 Win32 窗口的公开调用方式。现有 `NativeCommandWindow::toggleSearch/toggleClipboard/hide/isVisible`、`ClipboardWindow::toggle/show/hide/destroy`、`SettingsWindow::show/hide/close` 已足够作为 fallback。

### 3.5 `MainThreadDispatcher` 不能当作 GPUI dispatcher

`MainThreadDispatcher` 的 owner 是创建 `Tools3000_MessageWindow` 的 Win32 主线程，内部通过 `PostMessageW` 唤醒（`src/core/events/MainThreadDispatcher.cpp`）。它不知道 GPUI 线程，也不能用于操作 GPUI entity。

因此需要两个独立队列：

- C++ → GPUI：`t3k_gpui_post_event` / 控制函数内部的 Rust MPSC。
- GPUI → C++：`invoke_host` 回调只做复制和投递，由 C++ 适配层调用 `MainThreadDispatcher::postDeferred`。

所有跨线程回调都带 generation/会话号。GPUI 停止或重启后，旧 generation 的迟到事件直接丢弃，避免访问已销毁窗口或已卸载插件。

禁止让 GPUI UI 线程调用 `MainThreadDispatcher::invoke` 同步等待主线程；宿主退出时主线程可能正在等待 GPUI 停止，形成死锁。

### 3.6 Win32 fallback 开关

建议在现有命令行解析中增加 `--gpui=win32|auto|gpui`，不要为此改写用户 `config.json`：

| 模式 | 行为 |
| --- | --- |
| `win32` | 不调用 `t3k_gpui_start`；所有日常入口保持当前 Win32 实现 |
| `auto` | 迁移 canary 默认；GPUI 无窗口启动，按 `on_ready` 能力位逐窗路由；未就绪、失败或窗口未实现时回退 Win32 |
| `gpui` | 严格验收模式；GPUI 启动失败或请求未实现能力时明确失败/记录错误，不静默回退，便于 CI 暴露问题 |

补充规则：

- `--silent` / `--autostart` 只控制“不弹窗”，不代表选择 Win32 或 GPUI。
- `auto` 模式下，GPUI 就绪前收到的热键/托盘请求直接走 Win32，不排队等待 GPUI，也不在两个后端重复显示。
- 管理员重启和 autostart 参数转发应保留显式 `--gpui=<mode>`，否则 canary 重启后会丢失模式。现有 `buildRestartParameters` 只保留 `--silent`（`src/main.cpp:411-415`），后续需补上。
- 第二实例 `--silent` 仍在单实例检查时直接退出，不能唤醒设置（`src/main.cpp:1111-1115`）。
- GPUI 运行中崩溃时，`auto` 将能力位清零，后续请求回退 Win32；不要自动弹出替代窗口，避免用户正在输入时出现第二个界面。

## 4. 迁移切换顺序与回退

### 4.1 切换前置条件

全部满足后才允许改日常入口：

1. `gpui_platform*` vendor 完整，`cargo +nightly build --release --locked --offline` 可复现。
2. `tools3000_gpui_smoke.exe` 实际开窗通过，确认 D3D11、字体、DPI 和中文输入可用。
3. C ABI 状态机、命令队列、停止协议已由 PR #10 实现；#23/#32/#33/#39/#44 已完成宿主联调、host-smoke 与隔离停止验收，生产部署切换仍待完成。
4. `TOOLS3000_ENABLE_GPUI=OFF` 的构建仍能编出纯 Win32 `Tools3000.exe`。
5. 已有已知良好的 exe/Core/Service/插件备份，回退不需要重新编译。
6. 验收使用隔离数据目录和隔离实例，不触碰当前生产 PID 26952。

### 4.2 推荐逐窗顺序

第一波不建议三个窗口一次性切换。推荐顺序：

#### 阶段 0：只接构建，不接入口

- CMake 增加默认关闭的 GPUI option。
- 实现 C ABI，但热键、托盘、设置广播仍全部走 Win32。
- 用 `--gpui=win32` 和 `--gpui=gpui` 分别验证纯 Win32 与 GPUI 无窗口启动。
- 本阶段日常行为必须与当前二进制一致。

#### 阶段 1：设置窗

- 只让托盘“设置”和设置广播在 GPUI settings 能力就绪时调用 `t3k_gpui_show_settings()`。
- 验证关闭只隐藏、Esc 行为、四页配置读写、快捷键捕获、退出请求。
- 设置窗不涉及全局热键注册，适合先验证 ABI、焦点、IME 和配置桥。

#### 阶段 2：启动器

- `Toggle Search` 和托盘“搜索”切到 `t3k_gpui_toggle_launcher()`。
- 验证首次呼出延迟、失焦关闭、Esc、中文输入法、应用搜索、Everything 前缀和 Ctrl+Enter。
- 剪贴板仍走 Win32，确保启动器回归不会牵连粘贴链路。

#### 阶段 3：剪贴板

- `Toggle Clipboard` 和托盘“历史剪贴板”切到 `t3k_gpui_toggle_clipboard()`。
- 验证 440×560 dip、外侧预览、搜索、钉住、删除、右键菜单、纯文本粘贴和单击粘贴。
- 最后验证粘贴目标窗口恢复、自动隐藏、剪贴板 400ms 合并窗口和退出 flush。

托盘原生菜单始终保留，不作为第四个 GPUI 窗口迁移。

### 4.3 `--silent` 启动不弹窗的保证

- `t3k_gpui_start` 只创建 runtime，不调用 `open_window`、`show` 或 `activate`。
- GPUI smoke bin 的 `main()` 会开窗，但 smoke bin 不是 `Tools3000.exe` 的入口，也不在启动时调用。
- 启动路径不调用 `t3k_gpui_show_settings`；`preloadSettingsWindow` 当前也是空实现（`src/main.cpp:4107-4109`）。
- 只有热键、托盘、设置广播或用户显式命令才能触发显示。
- 自动化启动命令继续使用 `--silent`，不要用不带参数的启动来“看看界面”。

### 4.4 回退层级

1. **窗口级回退**：某窗口 GPUI 未实现或未就绪，`auto` 自动走对应 Win32 窗口。
2. **运行时回退**：GPUI 初始化失败、渲染器不可用或 runtime fatal，能力位清零，后续入口走 Win32。
3. **构建级回退**：`TOOLS3000_ENABLE_GPUI=OFF` 重新生成纯 Win32 exe。
4. **部署级回退**：保留上一版已知良好 `deploy_dist`，用旧 exe/Core/Service/插件整体恢复；配置和数据目录不改。

staticlib 已在 exe 内，单改一个 DLL 不能移除 GPUI。若新 exe 在进入命令行解析前崩溃，运行时 fallback 无效，只能使用二进制回退。

## 5. 部署步骤与风险

### 5.1 安全部署顺序

以下是后续实施流程，本次不执行：

1. 确认没有第二个 cargo/cmake/MSBuild 在跑。
2. 完成 nightly + vendor 冒烟，保存构建日志和工具链版本。
3. 使用 `cmake --build build --config Release --target Tools3000 -- /m:2 /p:TrackFileAccess=false` 构建；GPUI cargo target 由 CMake 依赖驱动。
4. 检查最终 exe 架构、manifest、CRT、签名状态和模块清单，确认没有 WebView2。
5. 在用户明确允许停止旧进程后，按项目规则停止 `Tools3000.exe`，备份当前 `deploy_dist`。
6. 至少更新 `Tools3000.exe`、`Tools3000Core.dll`、`Tools3000_Service.exe` 和同批插件；不要混用不同构建批次的 DLL。
7. 签名最终 exe/DLL，运行隔离实例的 GPUI 验收，再以 `--silent` 启动部署目录。
8. 确认新 PID、命令行、时间戳和“未弹设置”，更新 `01-current-state.md` / `13-gpui-migration.md`。

不要直接运行 `scripts/quick_dev.ps1`：它会强杀进程、并行 16 路构建且不带 `--silent`。也不要在当前 vcpkg 工具树不完整时反复运行完整 `deploy.ps1` 指望自愈。

### 5.2 现有 deploy/lifecycle 脚本的特殊风险

- `deploy.ps1` 会优雅等待后强制结束 `Tools3000*`，并可能整体替换 `deploy_dist`（`deploy.ps1:1165-1217`）。当前生产 PID 26952 仍在时禁止运行。
- `scripts/verify_lifecycle.ps1` 会按 exe 路径清理“本轮 harness 进程”（`scripts/verify_lifecycle.ps1:197-205`、`:302-305`）。若把 `-BinDirectory` 指向正在运行的 `deploy_dist`，它也会强杀当前生产 PID 26952。
- 该脚本当前查找 `Tools3000_NativeCommand` / `Tools3000_SearchWindow` 并向 HWND 投递 Esc（`:551-575`），不能原样验证 GPUI 窗口。
- 该脚本启动参数没有 `--silent`（`:308`、`:357`），且包含旧搜索服务生命周期断言；GPUI 验收需要单独脚本或后续适配，不能把旧脚本失败误判为 GPUI 回归。
- 后续 GPUI 自动化应使用 `build/gpui-test` 下的隔离副本、`TOOLS3000_DATA_ROOT` 和 `--lifecycle-test-instance`，并通过 ABI 状态/可见性事件或 UI Automation 验收，不依赖 Win32 窗口类名。

### 5.3 nightly、vendor 与编译耗时

| 风险 | 影响 | 对策 |
| --- | --- | --- |
| nightly 漂移 | 同一 lock 在不同日期编出不同行为或直接失败 | 记录 nightly 日期/版本；升级时重跑冒烟；CI 使用固定 toolchain |
| vendor 不完整 | `--offline` 配置或构建失败 | 先补齐 `gpui_platform*`，再切 vendored-sources；CMake 明确失败，不偷偷联网 |
| nightly rustflags | CMake/CI 忘记传 flag 会编不过 | 统一传 `-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)`；vendor 保持上游未修改 |
| vendor 约 288 MiB、target 约 1.8 GiB | 仓库/磁盘/清理成本 | vendor 只进源码树；target 放 build 下；发布包不带两者 |
| ThinLTO + codegen-units=1 | 冷链接慢、内存高 | 首次手动构建并记录耗时；不要同时跑多个 cargo；按机器内存限制 jobs |
| Cargo 与 C++ 并行构建 | 抢 CPU/内存和文件锁 | 第一波让 CMake 串行驱动 GPUI target；稳定后再评估并行 |

### 5.4 进程退出与剪贴板刷盘

当前剪贴板 Rust 快照会将 400ms 内的写入合并，正常退出再 `flush_durable`。GPUI 接入后最大的退出风险是：主线程已经 `PostQuitMessage` 并开始卸插件，而 GPUI 线程仍在运行或还有粘贴/配置请求在途。

强制约束：

- `WM_CLOSE` 必须两阶段处理，先停 GPUI，再进入现有 C++ teardown。
- GPUI 停止期间不再接受新热键/托盘命令；迟到事件按 generation 丢弃。
- `ClipboardManager::shutdown()` 必须在 GPUI 线程停止/join 后调用。
- 停止等待必须有上限，并纳入现有 8 秒退出看门狗；超时时记录明确错误，优先保证已有数据 flush，不能让看门狗直接跳过刷盘。
- 禁止在 400ms 合并窗口内随手强杀进程。现有 `TerminateProcess` 兜底是最后手段，不是正常退出路径。

### 5.5 DPI、IME、焦点与渲染

- 主 manifest 已声明 PerMonitorV2（`src/Tools3000.manifest`），主线程也会调用 `SetProcessDpiAwarenessContext`。GPUI 必须按逻辑像素布局，440×560 和预览 +8 dip 不能写成物理像素。
- 验证 100%/125%/150%/200% 缩放、跨显示器移动、工作区变化和外接显示器拔插。
- 中文 IME 必须在 GPUI UI 线程接收组合串、候选窗和提交结果；验证 Esc 是取消组合还是隐藏窗口，不能复用 Win32 的自绘输入假设。
- 启动器/剪贴板的失焦关闭只应由 GPUI 自己的 active/focus 事件驱动；不要用主线程 50ms 轮询 GPUI HWND。
- GPUI Windows 后端当前 lock 指向 D3D11 renderer；需验证无 GPU、远程桌面、驱动重置和睡眠唤醒。失败时 `auto` 应回退 Win32 或保持托盘可用。
- HarmonyOS Sans SC 已安装在本机字体目录，但 GPUI/font-kit 是否选中该 family 必须实际截图验证；不能因为 Win32 能显示就假定 GPUI 字体一致。

### 5.6 启动顺序

建议顺序：

1. 现有 DPI、单实例、COM STA、日志、配置初始化。
2. 创建主消息窗和 `MainThreadDispatcher`。
3. 初始化托盘、热键、插件、剪贴板监听等 C++ 子系统。
4. 在进入主消息循环前调用 `t3k_gpui_start(host)`；GPUI 线程异步启动，不显示窗口。
5. 主消息循环开始处理 `on_ready` / `on_fatal` 回调。
6. `auto` 模式在 Ready 前继续 Win32；Ready 后按能力位切换。

如果实测 GPUI 无窗口启动显著增加冷启动时间或内存，可改为首次请求时懒启动，但必须保留“就绪前请求直接走 Win32”的规则，不能把第一次 Alt+Space 卡在 GPUI 冷启动上。

## 6. 第一阶段明确不修改的内容

本次及宿主方案第一波实现完成前，不修改以下文件/行为：

- 不修改 `src/main.cpp` 的热键、托盘、启动和退出路径；在窗口 capability 与宿主路由完成前，不把 `t3k_gpui_*` 接进日常入口。
- 不修改 `CMakeLists.txt`、`deploy.ps1`、`scripts/verify_lifecycle.ps1` 或 `deploy_dist`。
- 不修改 `src/ui/NativeCommandWindow.*`、`src/ui/ClipboardWindow.*`、`src/ui/SettingsWindow.*`、`src/tray/TrayIcon.*`；它们继续是 fallback 和原生能力。
- 不修改 `ClipboardManager` 的存储格式、400ms 合并策略或数据目录。
- 不改用户 `config.json`，不新增后端配置键，不用 PowerShell 重写整份配置。
- 不停止当前生产 PID 26952，不启动第二个生产实例，不弹设置做验收。
- 不恢复 WebView2、React `ui/`、`WebView2Loader`，不恢复已舍去功能，不加载 `Plugin_Gesture`。
- 不把 nightly 设为机器默认工具链，不改系统代理，不安装 VPN/代理。
- 不新增 `.cpp`；宿主适配优先放现有 `src/main.cpp` 和新头文件，避免触发 `GLOB_RECURSE` 全量重配置。
- 原方案文档本身不提交源码改动；后续实现仍按 [PR_WORKFLOW.md](PR_WORKFLOW.md) 使用独立分支与 PR。

## 7. 后续实现任务建议写入范围

| 任务 | 建议写入范围 | 明确不应写 |
| --- | --- | --- |
| GPUI 地基与 vendor | `src/ui_gpui/{Cargo.toml,Cargo.lock,src/smoke.rs}`；`.cargo/config.toml` 与 `vendor/` 仅本地 ignored | 不提交 vendor/target；不改 CMake、主入口、部署目录 |
| C ABI 与 runtime | `src/ui_gpui/src/{lib.rs,runtime.rs,...}`、新头 `src/ui_gpui/include/t3k_gpui.h` | 不改三个 Win32 窗口 |
| CMake 接入 | `CMakeLists.txt` | 不改现有直接 rustc 静态库命令；不改测试公共依赖 |
| 宿主路由 | `src/main.cpp`、必要的新头文件 | 不改 `TrayIcon`、`HotkeyManager` 的注册模型 |
| GPUI 设置 | 已由 PR #20 合入 `src/ui_gpui/src/settings*`；后续仅验收/修正 | 不删除/改写 `SettingsWindow.*` |
| GPUI 启动器 | `src/ui_gpui/src/launcher*`、契约文档 | 不删除/改写 `NativeCommandWindow.*` |
| GPUI 剪贴板 | `src/ui_gpui/src/clipboard*`、契约文档 | 不改 Rust 存储格式；非必要不改 `ClipboardManager.*` |
| GPUI 验收 | 新的 GPUI 专用脚本或适配 `scripts/verify_lifecycle.ps1` | 不把脚本指向生产 `deploy_dist` |
| 发布链路 | 后续再改 `deploy.ps1`、签名/SBOM/打包脚本 | 第一波不扩到完整 deploy 重构 |

## 8. 实施验收清单

### 构建

- [x] `cargo +nightly build --release --locked --offline --bin tools3000_gpui_smoke` 成功且实际开窗（历史证据见 [19-gpui-build-result.md](19-gpui-build-result.md)）。
- [ ] `cargo +nightly build --release --locked --offline --lib` 的 staticlib 交付与最终宿主链接待单独验收。
- [ ] `TOOLS3000_ENABLE_GPUI=OFF` 的 Win32 构建保持可用。
- [ ] `TOOLS3000_ENABLE_GPUI=ON` 只让 `Tools3000` 依赖 GPUI，不让 Core/测试目标依赖。
- [ ] 最终 exe 无 LNK4098/LNK2038，CRT 模型一致，架构为 x64。
- [ ] 发布包不含 vendor、Cargo target 或测试库，最终 exe 已签名。

### 生命周期

- [ ] `--silent` 启动后没有任何 GPUI 日常窗口或设置窗。
- [ ] GPUI Ready 前请求走 Win32，不排队、不双弹。
- [ ] Ready 后按窗口能力切换；未实现窗口仍走 Win32。
- [ ] 重复启动/停止/启动不残留线程、窗口或旧 generation 事件。
- [ ] 托盘退出能停止 GPUI、join 线程、flush 剪贴板并在看门狗内退出。
- [ ] `--gpui=win32` 行为与当前 Win32 基线一致。

### 窗口

- [ ] 设置关闭只隐藏；设置页退出请求到达主消息窗。
- [ ] Alt+Space 启动器支持失焦关闭、Esc、中文 IME、滚动和 Everything 路由。
- [ ] Win+V 剪贴板为 440×560 dip，预览在右侧 +8 dip，空间不足翻左侧。
- [ ] 单击粘贴、纯文本粘贴、钉住、删除、搜索、右键菜单和目标焦点恢复正确。
- [ ] 多 DPI、跨屏、睡眠唤醒、无 GPU/远程桌面场景有明确结果。

### 回退与安全

- [ ] GPUI fatal 后托盘仍在，后续请求可走 Win32。
- [ ] 已知良好部署备份可在不重新编译的情况下恢复。
- [ ] 验收未触碰当前生产 PID 26952，未修改用户配置，未加载 WebView2 或已舍去插件。

## 9. 待落地时确认的开放项

1. CMake Cargo target 的 Windows 链接库、CRT/panic 设置和最终 `Tools3000.exe` 链接结果。
2. 宿主侧 `--gpui=win32|auto|gpui` 路由、两阶段退出、generation 丢弃与 Win32 fallback。
3. GPUI 日常窗口的 COM apartment、DPI、IME、焦点和渲染动态验收；独立线程 runtime 与宿主适配已接入，真实可见设置/剪贴板交互仍未完成。
4. GPUI 无窗口启动的实测耗时和内存增量，决定启动时预热还是首次请求懒启动。
5. `MessageBridge` 到 Rust 的 payload schema、异步 request id 和错误映射在真实宿主上的联调结果。
6. GPUI 窗口句柄/显示事件是否足以安全排除自身作为粘贴目标；若不足，由宿主在显示前保存前台目标并用 generation 校验。

在这些项目有实测证据前，不应把本文的候选链接库、线程初始化方式或性能数字写成已验证事实。

## 10. GPUI v2 宿主扩展与延迟应答（2026-12-23，PR #61–#65）

> 本节记录已合入并部署的 v2 宿主协议。具体请求/响应 JSON schema 以 `src/ui_gpui/PROTOCOL.md` 与 [15-gpui-contracts.md](15-gpui-contracts.md) 为准；验证与部署证据见 [29-gpui-v2-feature-batch.md](29-gpui-v2-feature-batch.md)。

### 10.1 `settings.get` 全量读取

- 剪贴板：补齐 v2 全部新字段。
- 系统：`hotkeys`、`spotlight`、`dialogEnhancer`、`pluginList`、`appearance`、`about`。
- `pluginList` 仅包含 `capture` / `search` / `clipboard` / `dialogenhancer` / `spotlight`，不暴露 dropped 功能。

### 10.2 新增宿主方法

| 类别 | 方法 | 行为 / 边界 |
| --- | --- | --- |
| 快捷键 | `hotkey.getAll` / `hotkey.check` / `hotkey.rebind` | 读取总表、检测冲突、重绑；供 #62 设置页使用 |
| 插件 | `plugins.getAll` / `plugins.setEnabled` | 仅允许列表内插件 id；不重新暴露已舍去功能 |
| 对话框增强 | `dialog.updateConfig` | 持久化并热更新对话框增强配置 |
| 外观 | `appearance.update` | 持久化 `/ui/appearance/*`，广播 `appearance.changed`；runtime ready 时推送当前外观 |
| 应用/关于 | `app.about` / `app.openConfigDir` / `app.openLogDir` / `app.checkUpdate` | 关于页信息、打开目录与本地更新检查入口 |
| 配置备份 | `config.listBackups` / `config.createBackup` / `config.restoreBackup` | 备份列表、立即备份、恢复；恢复后需重启生效 |
| 启动器 | `launcher.pin` / `launcher.action` | 固定状态持久化到 `/search/launcherPins`；action 支持 `runAsAdmin` / `openLocation` / `properties` / `webSearch` / `openUrl`，在后台线程执行 |
| 启动器行数据 | `launcher.query` | 行 JSON 增加 `pinned`；应用查询置顶去重；空查询为 pinned + 最近；file/bookmark 查询不受影响 |
| 剪贴板设置 | `clipboard.updateSettings` | 全字段热更新 |
| OCR | `clipboard.ocr` | 在后台线程使用 `Windows.Media.Ocr`，通过异步应答返回；客户端加载/失败/重试并丢弃过期响应 |
| 历史传输 | `clipboard.exportHistory` / `clipboard.importHistory` | 默认打开原生对话框；导入做 JSON 校验；取消不算失败，导入后刷新；图片以 PNG base64 保存 |
| 剪贴板行数据 | `clipboard.query` / `clipboard.getItem` | 恒含 `sourceApp`，用于来源筛选与展示 |
| 托盘 | 托盘热键与“检查更新” | 托盘显示当前热键，并新增检查更新入口 |

### 10.3 `GpuiHostAdapter` 延迟应答

- 宿主可返回 `{"__deferred":true}`，表示该请求的最终响应稍后通过异步路径返回，而不是立即完成。
- 延迟响应绑定 generation，并核对 started / exiting 状态；runtime 已开始停止或代次变化时，旧响应必须丢弃，不能落入新会话。
- `clipboard.ocr`、`launcher.action` 等后台线程工作依赖此机制；`launcher.action` 仍由后台线程执行后回传结果。

### 10.4 PR #63 / #64 / #65 的宿主契约影响

- #63 补上 `spotlight.updateSettings` 路由，仅接受 `{enabled:bool}`，修复设置页 Spotlight 开关报 unknown method。
- #64 让 `Tools3000.exe` 与 `Plugin_Search.dll` 共享 `Tools3000Core` 中的 `InstalledAppIndex`；`UninstallCommandCache` 以只读快照 + 后台 worker（5 分钟 TTL）避免查询阻塞；`ScreenCapture` 使用 FIFO 异步剪贴板 worker，continuation 以 epoch 校验，保持保存 → 复制 → toast → 历史 → OCR 顺序，`copyToClipboard=false` 不入队，shutdown 排空并 join。
- #65 让宿主处理 `appearance.changed` 并刷新启动器、剪贴板及预览窗；`theme::appearance_revision()` 用于触发刷新；原生标题栏跟随主题（浅色关闭 DWM dark titlebar，属性 20 不可用时回退 19）。

### 10.5 验证边界

本批已通过 Rust 模型/主题/设置测试、host_smoke 26、GPUI ON Release 构建、Search 过滤 16/16 及隔离 staging 实窗验证；生产部署日志确认 `mode=auto, generation=1`、`capabilities=0x7` 与两条热键注册。

以下仍 **NOT RUN**：生产实例窗口逐项交互、真实 IME、多显示器/多 DPI、Everything 路由、托盘“检查更新”点击、OCR 真实结果、导出/导入原生对话框、配置备份恢复（及恢复后重启）、交互式截图/长截图与捕获插件实际行为、`launcher.action` 的 UAC/属性/网页搜索、外部进程改配置时 appearance 刷新、多 DPI/ARM64/签名/安装包/干净 CI。
