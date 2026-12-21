## Summary / 变更摘要

<!-- Briefly describe what problem this PR solves or what feature it introduces. / 简述本 PR 解决的问题或新增的功能。 -->

- **User-Facing Impact / 用户侧影响**:
- **Technical Approach / 技术方案**:

## Related Issue / 关联 Issue

<!-- e.g. Fixes #123 -->

## Verification Checklist / 自检清单

- [ ] Frontend & static gates pass (`cd ui && npm run lint && npx tsc -b && npm test`)
- [ ] All 8 UI locale files (`en`, `zh`, `zh-TW`, `ja`, `ko`, `ru`, `pt-BR`, `es`) are updated in lockstep if UI text changed
- [ ] Native C++ / Rust unit tests added or updated for core logic changes
- [ ] Compatible with both `x64` and `ARM64` Windows builds and non-ASCII Unicode paths
- [ ] Zero native Unicode emojis in UI code, logs, and commit messages

## GPUI Migration Checklist / GPUI 迁移检查清单

<!-- Complete this section for changes under src/ui_gpui or GPUI host/build/deploy integration. -->

- [ ] `pwsh -NoProfile -File scripts/test-gpui-guards.ps1` and `pwsh -NoProfile -File scripts/verify-gpui-guards.ps1` pass
- [ ] `cargo +nightly build --release --locked --bin tools3000_gpui_smoke` passes with `RUSTFLAGS="-Zcrate-attr=feature(drop_guard)"` when the GPUI crate is present
- [ ] `cargo +nightly test --locked --manifest-path src/ui_gpui/Cargo.toml` passes with the same `RUSTFLAGS` when the GPUI crate is present
- [ ] No WebView2, React `ui/`, or `WebView2Loader` dependency/entry was reintroduced
- [ ] No dropped-module entry was added (gesture/hotcorner/keycast/QuickLook/Text Expander/Keyboard Remapper/Window Manager/WindowKit/File Locksmith/Picasa/remote/feedback/upstream update)
- [ ] Build/deploy allowlists do not automatically stage dropped artifacts, `vendor`, or Cargo `target` output
- [ ] Runtime/UI changes include an isolated smoke or lifecycle verification note; user configuration and production deployment data were not modified
