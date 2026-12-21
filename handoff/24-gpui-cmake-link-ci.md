# GPUI CMake 链接 CI 与静态守卫

写于 2026-12-22（UTC+8），基线 `integration/gpui` =
`5be08d8e84111b2afe119d7d6b9d94e9616cca0a`。本文补充
`handoff/20-gpui-build-integration.md`：PR #19 的主程序链接验证已经存在，
但 GPUI CI 此前只构建 Cargo binary，没有实际执行 CMake ON 的链接契约。

## 1. 轻量 CMake 链接冒烟

`tests/fixtures/gpui-cmake-link-smoke/` 不读取产品 `CMakeLists.txt`，不依赖
vcpkg、完整 Tools3000 或任何用户配置：

- 输入为预先构建的 `src/ui_gpui/target/release/tools3000_ui_gpui.lib`。
- 使用 nightly rustc 直接构建 content、clipboard、kbd_remap 三个极小
  Rust staticlib，保留 `panic=abort`，每个库包含 Rust std 分配路径。
- C++17 `main.cpp` 调用三个 direct-rustc marker 与
  `t3k_gpui_abi_version()`，并检查 ABI 版本为 1。
- 链接参数包含 `/INCLUDE:t3k_gpui_start`，强制拉入 GPUI archive；程序不调用
  `t3k_gpui_start()`，不创建 GPUI runtime、线程或窗口。
- 仅验证配置、构建与真实链接成功，不运行生成的 exe；不验证 GPUI/WinRT 运行时。
- 设置不同的 `RUSTC_EXECUTABLE` 可验证 mixed-toolchain 链接确实失败，而不是
  靠强制符号或忽略默认库掩盖冲突。

`.github/workflows/gpui-ci.yml` 在原有 Cargo smoke binary 后，以相同 nightly、
rustflags、`--release --locked --lib` 构建 staticlib，并设置
`CARGO_PROFILE_RELEASE_PANIC=abort`。随后在独立 fixture 中使用 Visual Studio
17 2022 / x64 生成器配置并构建；没有新增完整产品 CMake 构建，也不运行 exe。
`build-and-test` job 固定到 `windows-2022`，避免 `windows-latest` 镜像没有
VS 2022 时配置失败；配置和构建失败仍会直接终止该 step。

本地复现命令：

```powershell
$env:RUSTFLAGS = "-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)"
$env:CARGO_PROFILE_RELEASE_PANIC = "abort"
cargo +nightly build --release --locked --offline --lib --manifest-path src/ui_gpui/Cargo.toml
cmake -S tests/fixtures/gpui-cmake-link-smoke -B build/gpui-cmake-link-smoke `
  -G "Visual Studio 17 2022" -A x64 `
  -DGPUI_STATICLIB=src/ui_gpui/target/release/tools3000_ui_gpui.lib
cmake --build build/gpui-cmake-link-smoke --config Release
```

## 2. 禁止链接掩盖手段

`scripts/verify-gpui-guards.ps1` 扫描产品 `CMakeLists.txt`、`scripts/` 和
`tests/` 下的构建源码与配置，禁止 `/FORCE:MULTIPLE`、`/NODEFAULTLIB`、
`--allow-multiple-definition`。注释与文档不参与判定；守卫自身和
`tests/fixtures/gpui-guards/` 下的规则 fixture 属于测试数据，不纳入扫描。
`link-suppression-broken` 同时覆盖 CMake、PowerShell、C++ 路径，并断言三个
禁用 token 均被报告。

## 3. 验证范围

- 工具链：nightly `1.98.0-nightly (cced03bfd 2026-05-28)`，stable
  `1.96.0 (ac68faa20 2026-05-25)`，CMake `3.31.6`，VS 2022 / x64。
- PowerShell AST：`verify-gpui-guards.ps1`、`test-gpui-guards.ps1` 通过。
- 守卫 fixture：8 个正反例通过；产品静态守卫通过。
- 本地 Cargo staticlib：`cargo +nightly build --release --locked --offline --lib`。
- 本地 CMake fixture：VS 2022 / x64 / Release 配置与链接构建通过；未运行 exe。
- mixed-toolchain 反例：stable direct-rustc + nightly GPUI 按预期链接失败，
  日志包含 `rust_eh_personality` 的 `LNK2005` 与 `LNK1169`。
- 未执行完整产品 CMake、部署脚本、真实配置或 GPUI 开窗测试。
- CI 的联网 Cargo 构建与 Windows runner 实际执行结果需在 PR 中确认。
