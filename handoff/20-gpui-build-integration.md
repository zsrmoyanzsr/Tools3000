# GPUI CMake 可选构建集成

写于 2026-12-22（UTC+8）。本文记录 `TOOLS3000_ENABLE_GPUI` 的构建接入、验证命令和限制。验证基线为 `integration/gpui` 的 `43cf26df22ec936456b14f156eb10b7dc6d39807`。这里只验证编译与链接；不运行 `Tools3000.exe`，不修改生产部署或用户配置。

## 1. 接入方式

- 新增 `option(TOOLS3000_ENABLE_GPUI "Build and link the Rust GPUI daily UI" OFF)`，默认 OFF。
- 仅在 ON 时要求 x64 Windows、存在 `src/ui_gpui/Cargo.toml`、可执行 `cargo +nightly`；ARM64 构建可继续使用默认 OFF。
- ON 时通过 `rustup which --toolchain nightly rustc` 解析 nightly rustc，让 content/clipboard/kbd_remap 三个 direct-rustc 静态库与 GPUI 使用同一 Rust std；OFF 仍使用原 `find_program(rustc)` 结果。
- 记录所选 rustc 路径和版本；工具链切换或 nightly 升级时删除三个旧 direct-rustc 产物，避免 OFF→ON 复用 stable std。
- 新增独立 custom target `tools3000_ui_gpui_target`，不并入 `Tools3000Core`、`ui_objects` 或其他 Rust staticlib，也未被测试 target 链接或依赖。
- Cargo 每次由 `Tools3000` 依赖触发，由 Cargo 自己判断增量重编；`copy_if_different` 避免 staticlib 未变化时无意义地重链主程序。
- ON 时才向 `Tools3000` 添加 `src/ui_gpui/include`、`TOOLS3000_ENABLE_GPUI=1` 和 GPUI staticlib；Windows 导入库按真实链接结果补充（本次无需新增）。现有 manifest、资源复制和插件部署步骤保持不变。
- ON 构建永久添加 `/INCLUDE:t3k_gpui_start`，强制 linker 解析 GPUI C ABI；若 archive 未被拉入或符号无法解析，构建必须失败，避免“空链接”假成功。
- 没有新增 `.cpp`，没有修改 `src/main.cpp` 或 Rust 源码。

## 2. Cargo 命令与产物

CMake 在 `src/ui_gpui` 工作目录执行以下命令：

```text
cargo +nightly build --release --locked --lib --manifest-path <repo>/src/ui_gpui/Cargo.toml --target x86_64-pc-windows-msvc
```

环境变量：

```text
RUSTFLAGS=-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)
CARGO_TARGET_DIR=<cmake-binary-dir>/ui_gpui-target
CARGO_PROFILE_RELEASE_PANIC=abort
RUSTC=<same nightly rustc used by direct staticlibs>
```

`panic=abort` 与现有 direct-rustc staticlib 一致。跨 Rust 静态库的 std 一致性由上述共享 nightly rustc 保证，不使用 `/FORCE:MULTIPLE` 掩盖冲突。

默认产物路径：

| 产物 | 路径 |
| --- | --- |
| Cargo 中间产物 | `<cmake-binary-dir>/ui_gpui-target/<triple>/release/` |
| 复制后的 staticlib | `<cmake-binary-dir>/lib/tools3000_ui_gpui.lib` |
| 主程序（VS 生成器 Release） | `<cmake-binary-dir>/bin/Release/Tools3000.exe` |

`TOOLS3000_GPUI_TARGET_DIR` 是 CMake cache path，默认指向上述目录，只用于本地复用已有 Cargo 缓存；常规构建不需要设置。Cargo 产物不复制到发布目录，也不提交 git。

命令不包含 `--offline`。干净 CI 可以联网解析锁定依赖。本地验证使用 ignored 的 `src/ui_gpui/.cargo/config.toml`，将 crates.io 替换为主仓库 `D:/project/grok/tools3000/src/ui_gpui/vendor`；该配置和 vendor 均不提交。

附加 smoke 链接检查使用相同环境和 `--bin tools3000_gpui_smoke` 替代 `--lib`，不运行生成的 exe。两次 crate 属性均报 `unused_features` 警告，这是向所有依赖注入 crate attribute 的已知噪音，不是错误。

## 3. 配置与构建命令

本机使用 Visual Studio 17 2022、x64、Release，依赖来自主仓库 `vcpkg_installed/x64-windows`。

默认 OFF：

```powershell
cmake -S . -B build-off `
  -DVCPKG_INSTALLED_DIR=D:/project/grok/tools3000/vcpkg_installed `
  -DCMAKE_PREFIX_PATH=D:/project/grok/tools3000/vcpkg_installed/x64-windows `
  -DCMAKE_MODULE_PATH=D:/project/grok/tools3000/.tools3000-test-cache/wt-gpui-cmake-build/build-off/cmake-modules
cmake --build build-off --config Release --target Tools3000 --parallel 4
```

开启 GPUI：

```powershell
cmake -S . -B build-on `
  -DTOOLS3000_ENABLE_GPUI=ON `
  -DVCPKG_INSTALLED_DIR=D:/project/grok/tools3000/vcpkg_installed `
  -DCMAKE_PREFIX_PATH=D:/project/grok/tools3000/vcpkg_installed/x64-windows `
  -DCMAKE_MODULE_PATH=D:/project/grok/tools3000/.tools3000-test-cache/wt-gpui-cmake-build/build-off/cmake-modules `
  -DTOOLS3000_GPUI_TARGET_DIR=D:/project/grok/tools3000/src/ui_gpui/target
cmake --build build-on --config Release --target Tools3000 --parallel 4
cmake --build build-on --config Release --target Tools3000_Service --parallel 4
```

本机 CMake 3.31 自带的 `FindLua` 无法识别当前 vcpkg Lua 5.5 头文件，即使显式传入 include/library 也会清空 `LUA_INCLUDE_DIR`。为隔离这个既有问题，本地构建目录使用 ignored 的 `FindLua.cmake` shim，仅显式指定现有 Lua 5.5 头文件和 `lua.lib`；该 shim 不属于本提交，也不改变产品依赖。

`TOOLS3000_GPUI_TARGET_DIR` 的覆盖仅用于本机复用依赖缓存。默认值和最终复制路径仍由 CMake 管理，链接输入核对为 `build-on/lib/tools3000_ui_gpui.lib`。日志位于 worktree 父目录 `.tools3000-test-cache/gpui-cmake-*.log` 和 `gpui-cargo-smoke-link.log`。

## 4. 静态守卫

`scripts/verify-gpui-guards.ps1` 增加 CMake 集成检查：默认 OFF、两个 nightly rustflags、`panic=abort`、共享 nightly rustc、`cargo +nightly build --release --locked --lib`、强制 GPUI C ABI 链接、独立 `CARGO_TARGET_DIR`、宿主 compile definition，以及禁止强制 `--offline`。没有引入重型 CMake CI。

```powershell
pwsh -NoProfile -File ./scripts/verify-gpui-guards.ps1
pwsh -NoProfile -File ./scripts/test-gpui-guards.ps1
```

后续 CI 补充见 `handoff/24-gpui-cmake-link-ci.md`：禁止链接器掩盖重复 Rust std
符号的选项，并让 GPUI CI 使用 nightly direct-rustc 极小静态库实际执行 CMake
链接冒烟（只构建、不运行 exe）。该 fixture 不依赖 vcpkg 或完整产品 CMake 构建。

## 5. 验证结果与限制

- 静态守卫：通过；7 个 fixture 全部通过。
- OFF 配置：通过，`CMakeCache.txt` 中 `TOOLS3000_ENABLE_GPUI:BOOL=OFF`。
- OFF `Tools3000` 构建：通过；Release `Tools3000.exe` 及现有插件/资源部署步骤成功。
- 失败复现：旧 mixed-toolchain 配置加 `/INCLUDE:t3k_gpui_start` 后，GPUI nightly std 与 clipboard stable std 重复定义 `rust_eh_personality`，出现 `LNK2005/LNK1169`。
- ON 配置：通过，direct rustc 与 GPUI 均使用 `rustc 1.98.0-nightly (cced03bfd 2026-05-28)`；Cargo 为 `1.98.0-nightly (fbb61be30 2026-05-26)`。
- 默认 target 目录：另做 `build-default-config` ON 配置，核对 cache 为 `<binary-dir>/ui_gpui-target`，生成的 Cargo 环境与 staticlib 复制源/目标路径一致。
- Cargo staticlib：通过，`--release --locked --lib` 成功生成并复制到 `build-on/lib/tools3000_ui_gpui.lib`。
- ON `Tools3000` Release 链接：在永久 `/INCLUDE:t3k_gpui_start` 下通过，生成 `build-on/bin/Release/Tools3000.exe`，现有插件/资源部署步骤成功；不再依赖空 archive 链接。
- content 静态库：`Tools3000_Service` Release 构建通过，content/clipboard/kbd_remap 三个 direct-rustc 库均由共享 nightly 重建。
- OFF 回归：修复后 OFF Release 构建通过，仍为 stable `rustc 1.96.0`，生成的 `Tools3000.vcxproj` 不含 GPUI include、宏、staticlib 或 `/INCLUDE`。
- Windows 系统库：本次普通链接没有新增未解析符号，未额外扩充清单；`Tools3000Core` 的既有传递链接已包含 `d3d11`、`dxgi`、`dcomp`、`windowsapp`、`uiautomationcore` 等候选库。
- 附加 native 依赖检查：使用相同 nightly、rustflags、`panic=abort` 构建现有 `tools3000_gpui_smoke` 链接成功；只构建，不运行。
- 工具链切换：同一构建目录 OFF→ON→OFF 验证通过；切换时旧 direct-rustc 产物被清理并改用正确工具链重建。
- 未运行生成的 `Tools3000.exe`，未验证 GPUI 实际开窗、宿主 ABI 调用或运行时回退。
- 未验证干净联网 CI 的 Cargo 构建；本地使用 ignored vendor 配置。
- 未验证 ARM64、其他 Windows SDK、签名、安装包及 `deploy_dist` 发布流程。
- 未停止 PID 25528，未修改 `deploy_dist` 或 `C:\Users\Admin\AppData\Local\Tools3000\config\config.json`。
