//! Tools3000 GPUI host runtime and versioned C ABI.
//!
//! The Win32 host keeps its main thread. This crate starts one dedicated GPUI UI
//! thread, accepts copied UTF-8 JSON commands from any thread, and never opens a
//! daily window until a UI module handles a command.

mod bridge;
mod clipboard;
#[allow(dead_code)]
mod clipboard_model;
mod launcher;
#[allow(dead_code)]
mod launcher_model;
mod runtime;
mod settings;
#[allow(dead_code)]
mod settings_model;
#[allow(dead_code)]
mod theme;
mod ui_kit;
mod window_shell;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bridge::{HostResponse, T3kGpuiHostV1};
use runtime::{RuntimeError, RuntimeInner};

const STATUS_OK: i32 = 0;
const STATUS_ALREADY_STARTED: i32 = 1;
const STATUS_INVALID_ARGUMENT: i32 = -1;
const STATUS_ABI_MISMATCH: i32 = -2;
const STATUS_NOT_STARTED: i32 = -3;
const STATUS_NOT_READY: i32 = -4;
const STATUS_INVALID_UTF8: i32 = -6;
const STATUS_INVALID_JSON: i32 = -7;
const STATUS_INTERNAL_ERROR: i32 = -8;
const STATUS_TIMEOUT: i32 = -9;

static RUNTIME: OnceLock<Arc<RuntimeInner>> = OnceLock::new();

fn runtime() -> &'static Arc<RuntimeInner> {
    RUNTIME.get_or_init(|| Arc::new(RuntimeInner::new()))
}

fn status(error: RuntimeError) -> i32 {
    match error {
        RuntimeError::InvalidArgument => STATUS_INVALID_ARGUMENT,
        RuntimeError::AbiMismatch => STATUS_ABI_MISMATCH,
        RuntimeError::AlreadyStarted => STATUS_ALREADY_STARTED,
        RuntimeError::NotStarted => STATUS_NOT_STARTED,
        RuntimeError::NotReady => STATUS_NOT_READY,
        RuntimeError::InvalidJson => STATUS_INVALID_JSON,
        RuntimeError::InvalidMessage => STATUS_INVALID_JSON,
        RuntimeError::InternalError => STATUS_INTERNAL_ERROR,
        RuntimeError::Timeout => STATUS_TIMEOUT,
    }
}

fn ffi_guard(action: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(action)).unwrap_or(STATUS_INTERNAL_ERROR)
}

/// Returns the supported T3kGpuiHostV1 ABI version.
#[no_mangle]
pub extern "C" fn t3k_gpui_abi_version() -> i32 {
    bridge::ABI_VERSION as i32
}

/// Starts the process-wide GPUI runtime without blocking or opening windows.
#[no_mangle]
#[allow(private_interfaces)]
pub extern "C" fn t3k_gpui_start(host: *const T3kGpuiHostV1) -> i32 {
    ffi_guard(|| match runtime().start(host) {
        Ok(()) => STATUS_OK,
        Err(error) => status(error),
    })
}

#[no_mangle]
pub extern "C" fn t3k_gpui_toggle_launcher() -> i32 {
    post_static_command(r#"{"cmd":"launcher.toggle"}"#)
}

#[no_mangle]
pub extern "C" fn t3k_gpui_toggle_clipboard() -> i32 {
    post_static_command(r#"{"cmd":"clipboard.toggle"}"#)
}

#[no_mangle]
pub extern "C" fn t3k_gpui_show_settings() -> i32 {
    post_static_command(r#"{"cmd":"settings.show"}"#)
}

#[no_mangle]
pub extern "C" fn t3k_gpui_hide_launcher() -> i32 {
    post_static_command(r#"{"cmd":"launcher.hide"}"#)
}

#[no_mangle]
pub extern "C" fn t3k_gpui_hide_clipboard() -> i32 {
    post_static_command(r#"{"cmd":"clipboard.hide"}"#)
}

#[no_mangle]
pub extern "C" fn t3k_gpui_hide_settings() -> i32 {
    post_static_command(r#"{"cmd":"settings.hide"}"#)
}

fn post_static_command(json: &'static str) -> i32 {
    ffi_guard(|| match runtime().post_json(json) {
        Ok(()) => STATUS_OK,
        Err(error) => status(error),
    })
}

/// Copies and queues one host-to-GPUI JSON command or event.
#[no_mangle]
pub extern "C" fn t3k_gpui_post_event(utf8: *const u8, len: u32) -> i32 {
    ffi_guard(|| {
        if utf8.is_null() {
            return STATUS_INVALID_ARGUMENT;
        }
        let bytes = unsafe { std::slice::from_raw_parts(utf8, len as usize) };
        let input = match std::str::from_utf8(bytes) {
            Ok(input) => input,
            Err(_) => return STATUS_INVALID_UTF8,
        };
        match runtime().post_json(input) {
            Ok(()) => STATUS_OK,
            Err(error) => status(error),
        }
    })
}

/// Completes an asynchronous GPUI-to-host request.
#[no_mangle]
pub extern "C" fn t3k_gpui_host_response(
    request_id: u64,
    response_status: i32,
    utf8: *const u8,
    len: u32,
) -> i32 {
    ffi_guard(|| {
        if utf8.is_null() {
            return STATUS_INVALID_ARGUMENT;
        }
        let bytes = unsafe { std::slice::from_raw_parts(utf8, len as usize) };
        let Ok(body) = std::str::from_utf8(bytes) else {
            return STATUS_INVALID_UTF8;
        };
        let body = if body.is_empty() {
            serde_json::Value::Null
        } else {
            match serde_json::from_str(body) {
                Ok(body) => body,
                Err(_) => return STATUS_INVALID_JSON,
            }
        };
        match runtime().host_response(HostResponse {
            request_id,
            status: response_status,
            body,
        }) {
            Ok(()) => STATUS_OK,
            Err(error) => status(error),
        }
    })
}

/// Requests graceful shutdown. Safe to call repeatedly and from any thread.
#[no_mangle]
pub extern "C" fn t3k_gpui_request_stop() -> i32 {
    ffi_guard(|| match runtime().request_stop() {
        Ok(()) => STATUS_OK,
        Err(error) => status(error),
    })
}

/// Waits for the terminal runtime state without joining or calling host code.
#[no_mangle]
pub extern "C" fn t3k_gpui_wait_stopped(timeout_ms: u32) -> i32 {
    ffi_guard(
        || match runtime().wait_stopped(Duration::from_millis(timeout_ms as u64)) {
            Ok(()) => STATUS_OK,
            Err(error) => status(error),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn abi_version_is_one() {
        assert_eq!(t3k_gpui_abi_version(), 1);
    }

    #[test]
    fn start_rejects_null_and_mismatched_host_without_starting() {
        assert_eq!(t3k_gpui_start(std::ptr::null()), STATUS_INVALID_ARGUMENT);
        let host = T3kGpuiHostV1 {
            struct_size: std::mem::size_of::<T3kGpuiHostV1>() as u32,
            abi_version: 2,
            userdata: std::ptr::null_mut(),
            on_ready: None,
            on_fatal: None,
            on_visibility: None,
            on_stopped: None,
            on_quit_requested: None,
            invoke_host: None,
        };
        assert_eq!(t3k_gpui_start(&host), STATUS_ABI_MISMATCH);
        assert_eq!(t3k_gpui_request_stop(), STATUS_NOT_STARTED);
    }

    #[test]
    fn post_event_rejects_invalid_utf8_and_json() {
        assert_eq!(t3k_gpui_post_event([0xff].as_ptr(), 1), STATUS_INVALID_UTF8);
        assert_eq!(
            t3k_gpui_post_event(b"not json".as_ptr(), 8),
            STATUS_INVALID_JSON
        );
        assert_eq!(
            t3k_gpui_post_event(std::ptr::null(), 0),
            STATUS_INVALID_ARGUMENT
        );
    }

    struct RuntimeTestContext {
        ready: AtomicBool,
        stopped: AtomicBool,
        fatal: AtomicU32,
        capabilities: AtomicU32,
    }

    unsafe extern "C" fn on_ready(capabilities: u32, userdata: *mut c_void) {
        let context = unsafe { &*(userdata as *const RuntimeTestContext) };
        context.capabilities.store(capabilities, Ordering::SeqCst);
        context.ready.store(true, Ordering::SeqCst);
    }

    unsafe extern "C" fn on_fatal(code: i32, _utf8: *const u8, _len: u32, userdata: *mut c_void) {
        let context = unsafe { &*(userdata as *const RuntimeTestContext) };
        context.fatal.store(code as u32, Ordering::SeqCst);
    }

    unsafe extern "C" fn on_stopped(_exit_code: i32, userdata: *mut c_void) {
        let context = unsafe { &*(userdata as *const RuntimeTestContext) };
        context.stopped.store(true, Ordering::SeqCst);
    }

    #[test]
    #[ignore = "requires GPUI platform initialization; opens no window"]
    fn gpui_runtime_starts_without_a_window_and_stops_idempotently() {
        let context = Arc::new(RuntimeTestContext {
            ready: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            fatal: AtomicU32::new(u32::MAX),
            capabilities: AtomicU32::new(0),
        });
        let host = T3kGpuiHostV1 {
            struct_size: std::mem::size_of::<T3kGpuiHostV1>() as u32,
            abi_version: 1,
            userdata: Arc::as_ptr(&context) as *mut c_void,
            on_ready: Some(on_ready),
            on_fatal: Some(on_fatal),
            on_visibility: None,
            on_stopped: Some(on_stopped),
            on_quit_requested: None,
            invoke_host: None,
        };
        let queued = br#"{"cmd":"settings.show","params":{"page":"general"}}"#;

        assert_eq!(
            t3k_gpui_post_event(queued.as_ptr(), queued.len() as u32),
            STATUS_OK
        );
        assert_eq!(t3k_gpui_start(&host), STATUS_OK);
        assert_eq!(t3k_gpui_start(&host), STATUS_ALREADY_STARTED);

        let deadline = Instant::now() + Duration::from_secs(10);
        while !context.ready.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(context.ready.load(Ordering::SeqCst));
        assert_eq!(context.capabilities.load(Ordering::SeqCst), 0);
        assert_eq!(context.fatal.load(Ordering::SeqCst), u32::MAX);

        assert_eq!(t3k_gpui_request_stop(), STATUS_OK);
        assert_eq!(t3k_gpui_request_stop(), STATUS_OK);
        assert_eq!(t3k_gpui_wait_stopped(10_000), STATUS_OK);
        assert!(context.stopped.load(Ordering::SeqCst));
        assert_eq!(t3k_gpui_wait_stopped(0), STATUS_OK);
    }
}
