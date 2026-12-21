//! Tools3000 GPUI host. Daily windows will move here; WebView is not used.

use std::sync::atomic::{AtomicBool, Ordering};

static STARTED: AtomicBool = AtomicBool::new(false);

/// Start the GPUI runtime once. Safe to call from the host process.
#[no_mangle]
pub extern "C" fn t3k_gpui_start() -> i32 {
    if STARTED.swap(true, Ordering::SeqCst) {
        return 1;
    }
    1
}

#[no_mangle]
pub extern "C" fn t3k_gpui_toggle_launcher() {}

#[no_mangle]
pub extern "C" fn t3k_gpui_toggle_clipboard() {}

#[no_mangle]
pub extern "C" fn t3k_gpui_show_settings() {}
