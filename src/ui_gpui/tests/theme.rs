//! Compile the pure-Rust theme module directly so its contract tests do not
//! depend on the GPUI library target or initialize a platform runtime.
#[path = "../src/theme.rs"]
mod theme;
