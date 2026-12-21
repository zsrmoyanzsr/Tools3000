# GPUI CMake link smoke

This fixture links a prebuilt `tools3000_ui_gpui.lib` against three tiny
direct-rustc staticlibs carrying Rust std and a C++17 entry point. It verifies
the production `/INCLUDE:t3k_gpui_start` contract. The executable is built but
not run: CI verifies the real CMake link, not GPUI/WinRT runtime availability.

The direct-rustc compiler defaults to nightly through `rustup`. Pass a
different `RUSTC_EXECUTABLE` to check that a mixed Rust std ABI fails the link.

```powershell
$env:RUSTFLAGS = "-Zcrate-attr=feature(drop_guard) -Zcrate-attr=feature(trim_prefix_suffix)"
$env:CARGO_PROFILE_RELEASE_PANIC = "abort"
cargo +nightly build --release --locked --lib --manifest-path src/ui_gpui/Cargo.toml
cmake -S tests/fixtures/gpui-cmake-link-smoke -B build/gpui-cmake-link-smoke `
  -G "Visual Studio 17 2022" -A x64 `
  -DGPUI_STATICLIB=src/ui_gpui/target/release/tools3000_ui_gpui.lib
cmake --build build/gpui-cmake-link-smoke --config Release
```
