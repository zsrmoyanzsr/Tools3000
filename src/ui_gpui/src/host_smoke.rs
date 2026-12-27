//! Isolated C-ABI host harness for the three daily GPUI windows.
//!
//! This binary intentionally owns no configuration, clipboard store, indexes,
//! or production window. All host work is canned and asynchronous. The only
//! process it stops is its own GPUI runtime.

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tools3000_ui_gpui::{
    t3k_gpui_abi_version, t3k_gpui_host_response, t3k_gpui_post_event, t3k_gpui_request_stop,
    t3k_gpui_wait_stopped,
};

extern "C" {
    // The Rust signature mentions a crate-private table, so an external Rust
    // caller binds the exported C symbol to the equivalent public-layout table.
    #[link_name = "t3k_gpui_start"]
    fn start(host: *const HostV1) -> i32;
}

const ABI_VERSION: u32 = 1;
const ALL_CAPABILITIES: u32 = 0b111;
const DEFAULT_HOLD_MS: u64 = 1_500;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(15);

// Keep this repr(C) table in lockstep with t3k_gpui.h. It deliberately lives in
// the bin, rather than exposing the library's private bridge types publicly.
#[repr(C)]
struct HostV1 {
    struct_size: u32,
    abi_version: u32,
    userdata: *mut c_void,
    on_ready: Option<unsafe extern "C" fn(u32, *mut c_void)>,
    on_fatal: Option<unsafe extern "C" fn(i32, *const u8, u32, *mut c_void)>,
    on_visibility: Option<unsafe extern "C" fn(u32, i32, *mut c_void)>,
    on_stopped: Option<unsafe extern "C" fn(i32, *mut c_void)>,
    on_quit_requested: Option<unsafe extern "C" fn(*mut c_void)>,
    invoke_host:
        Option<unsafe extern "C" fn(u64, *const u8, u32, *const u8, u32, *mut c_void) -> i32>,
}

#[derive(Default)]
struct State {
    ready: Option<u32>,
    fatal: Option<String>,
    stopped: Option<i32>,
    quit_requested: bool,
    visibility: Vec<(u32, bool)>,
    methods: Vec<String>,
    response_failures: Vec<String>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    everything_failure: bool,
}

impl Shared {
    fn new(everything_failure: bool) -> Self {
        Self {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            everything_failure,
        }
    }

    fn log(&self, event: &str, fields: Value) {
        println!(
            "[HOST_SMOKE] {}",
            json!({ "event": event, "fields": fields })
        );
    }
}

unsafe fn copy_utf8<'a>(ptr: *const u8, len: u32) -> &'a str {
    if ptr.is_null() {
        return "<null>";
    }
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
        .unwrap_or("<invalid-utf8>")
}

unsafe extern "C" fn on_ready(capabilities: u32, userdata: *mut c_void) {
    let shared = unsafe { &**(userdata as *const Arc<Shared>) };
    shared.state.lock().unwrap().ready = Some(capabilities);
    shared.log("ready", json!({ "capabilities": capabilities }));
    shared.changed.notify_all();
}

unsafe extern "C" fn on_fatal(code: i32, message: *const u8, len: u32, userdata: *mut c_void) {
    let shared = unsafe { &**(userdata as *const Arc<Shared>) };
    let message = unsafe { copy_utf8(message, len) }.to_owned();
    shared.log("fatal", json!({ "code": code, "message": message }));
    shared.state.lock().unwrap().fatal = Some(message);
    shared.changed.notify_all();
}

unsafe extern "C" fn on_visibility(kind: u32, visible: i32, userdata: *mut c_void) {
    let shared = unsafe { &**(userdata as *const Arc<Shared>) };
    let visible = visible != 0;
    shared
        .state
        .lock()
        .unwrap()
        .visibility
        .push((kind, visible));
    shared.log(
        "visibility",
        json!({ "kind": kind, "windowId": window_name(kind), "visible": visible }),
    );
    shared.changed.notify_all();
}

unsafe extern "C" fn on_stopped(exit_code: i32, userdata: *mut c_void) {
    let shared = unsafe { &**(userdata as *const Arc<Shared>) };
    shared.state.lock().unwrap().stopped = Some(exit_code);
    shared.log("stopped", json!({ "exitCode": exit_code }));
    shared.changed.notify_all();
}

unsafe extern "C" fn on_quit_requested(userdata: *mut c_void) {
    let shared = unsafe { &**(userdata as *const Arc<Shared>) };
    shared.state.lock().unwrap().quit_requested = true;
    // Intentionally do not exit or request stop here: the main harness owns the
    // scripted lifecycle, just as a real tray host would.
    shared.log("quitRequested", json!({ "accepted": true }));
}

unsafe extern "C" fn invoke_host(
    request_id: u64,
    method: *const u8,
    method_len: u32,
    params: *const u8,
    params_len: u32,
    userdata: *mut c_void,
) -> i32 {
    // Copy both strings before returning from the runtime callback. The worker
    // owns these copies and may call back into the ABI after this function ends.
    let method = unsafe { copy_utf8(method, method_len) }.to_owned();
    let params = unsafe { copy_utf8(params, params_len) }.to_owned();
    let shared_arc = unsafe { &*(userdata as *const Arc<Shared>) };
    let parsed_params = serde_json::from_str::<Value>(&params).unwrap_or(Value::Null);
    if method == "window.visibility" {
        // settings/launcher emit the event directly; clipboard also invokes
        // on_visibility. Observe both paths without assuming they are paired.
        if let (Some(kind), Some(visible)) = (
            parsed_params.get("kind").and_then(Value::as_u64),
            parsed_params.get("visible").and_then(Value::as_bool),
        ) {
            if let Ok(kind) = u32::try_from(kind) {
                shared_arc
                    .state
                    .lock()
                    .unwrap()
                    .visibility
                    .push((kind, visible));
                shared_arc.changed.notify_all();
            }
        }
    }
    shared_arc
        .state
        .lock()
        .unwrap()
        .methods
        .push(method.clone());
    shared_arc.log(
        "hostInvoke",
        json!({
            "requestId": request_id,
            "method": method,
            "params": parsed_params,
        }),
    );
    shared_arc.changed.notify_all();
    let weak = Arc::downgrade(shared_arc);
    thread::spawn(move || {
        // The callback temporarily borrows the Arc through userdata; this Weak
        // keeps the worker valid without extending the mock host's lifetime.
        let Some(shared) = weak.upgrade() else {
            return;
        };
        thread::sleep(Duration::from_millis(20));
        let (status, body) = match respond(shared.everything_failure, &method, &params) {
            Ok(body) => (0, body),
            Err(message) => (1, json!({ "success": false, "error": message })),
        };
        let serialized = serde_json::to_vec(&body).expect("canned JSON is serializable");
        shared.log(
            "hostResponse",
            json!({ "requestId": request_id, "status": status }),
        );
        if request_id != 0 {
            let response_status = {
                t3k_gpui_host_response(
                    request_id,
                    status,
                    serialized.as_ptr(),
                    serialized.len() as u32,
                )
            };
            if response_status != 0 {
                shared.state.lock().unwrap().response_failures.push(format!(
                    "{method} request {request_id}: ABI response status {response_status}"
                ));
            }
        }
    });
    0
}

fn respond(everything_failure: bool, method: &str, params: &str) -> Result<Value, String> {
    let params: Value = serde_json::from_str(params).map_err(|error| error.to_string())?;
    let body = match method {
        "search.getSettings" => json!({
            "defaultCategory": params.get("category").and_then(Value::as_str).unwrap_or("app"),
            // Keep the scripted smoke window up until the harness hides it;
            // production blur policy is outside this isolated check.
            "hideOnBlur": false
        }),
        "launcher.query" => launcher_query(),
        "launcher.activate" => {
            if params.get("everything").and_then(Value::as_bool) == Some(true) {
                json!({
                    "status": if everything_failure { "failed" } else { "activated" },
                    "action": "everything",
                    "shouldHide": !everything_failure,
                    "message": if everything_failure { "Mock Everything failure" } else { "Mock Everything activation" }
                })
            } else {
                json!({
                    "status": "activated",
                    "action": params.get("action").and_then(Value::as_str).unwrap_or("open"),
                    "shouldHide": true,
                    "message": "Mock activation"
                })
            }
        }
        "settings.get" => settings_state(),
        "settings.update" => {
            let update_method = params.get("method").and_then(Value::as_str).unwrap_or("");
            if !matches!(
                update_method,
                "general.updateSettings"
                    | "clipboard.updateSettings"
                    | "search.saveSettings"
                    | "capture.updateSettings"
                    | "hotkey.rebind"
            ) {
                return Err(format!("Unsupported mock settings method: {update_method}"));
            }
            json!({ "success": true, "method": update_method })
        }
        "clipboard.getSettings" => clipboard_settings(),
        "clipboard.query" => clipboard_page(),
        "clipboard.getItem" => json!({
            "success": true,
            "item": clipboard_items().into_iter().find(|item: &Value| {
                Some(item["id"].as_u64().unwrap_or(0))
                    == params.get("id").and_then(Value::as_u64)
            }).ok_or_else(|| "Unknown mock clipboard item".to_owned())?
        }),
        "clipboard.pasteItem" => json!({ "success": true, "removed": false }),
        "clipboard.togglePin" => json!({ "success": true, "pinned": true }),
        "clipboard.deleteItem" => json!({ "success": true }),
        "clipboard.openLocation" => json!({ "success": true }),
        "launcher.getHistory" => json!({ "success": true, "history": [] }),
        "launcher.recordHistory" | "launcher.removeHistory" | "launcher.clearHistory" => {
            json!({ "success": true })
        }
        "window.visibility" | "app.ready" | "app.stopped" | "app.quitRequested" => Value::Null,
        _ => return Err(format!("Unhandled mock host method: {method}")),
    };
    Ok(body)
}

fn launcher_query() -> Value {
    let rows: Vec<Value> = (1..=12)
        .map(|index| {
            json!({
                "id": format!("mock-row-{index}"),
                "title": format!("Mock application {index:02}"),
                "subtitle": "Host smoke canned result",
                "iconPath": "",
                "path": format!("C:\\Mock\\App{index:02}.exe"),
                "action": "open",
                "ruleId": "host-smoke",
                "resultType": "app",
                "clipId": 0,
                "actionData": { "mock": true }
            })
        })
        .collect();
    json!({
        "rows": rows,
        "category": "app",
        "everythingAvailable": true,
        "routesToEverything": false
    })
}

fn settings_state() -> Value {
    // Complete canonical SettingsState; no file is read or written.
    json!({
        "general": {
            "language": "zh-CN",
            "autoStart": false,
            "hideTrayIcon": false,
            "trayLeftClickAction": "screenshot",
            "logLevel": "info"
        },
        "clipboard": {
            "enabled": true, "captureImages": true, "captureFiles": true,
            "autoPaste": false, "singleClickPaste": true, "hideOnPaste": false,
            "hideOnBlur": true, "maxItems": 100, "maxDays": 30,
            "windowWidthDip": 440, "windowHeightDip": 560
        },
        "search": { "defaultCategory": "app", "pinyinEnabled": true, "hideOnBlur": true },
        "capture": {
            "copyToClipboard": true, "saveToFile": true,
            "includeCursor": false, "autoDetectWindow": true
        },
        "hotkeys": {
            "toggleClipboard": "Win+V", "toggleSearch": "Alt+Space", "screenshot": "Shift+Win+S"
        }
    })
}

fn clipboard_settings() -> Value {
    json!({
        "autoPaste": false,
        "plainTextByDefault": false,
        "hideOnBlur": false,
        "hideOnPaste": false,
        "singleClickPaste": true,
        "windowPositionMode": "follow_mouse",
        "windowWidthDip": 440,
        "windowHeightDip": 560
    })
}

fn clipboard_items() -> Vec<Value> {
    vec![
        json!({
            "id": 101, "kind": "text", "preview": "Host smoke text item",
            "hasRichText": false, "groupId": "", "charCount": 20, "lineCount": 1,
            "imageFile": "", "imageWidth": 0, "imageHeight": 0,
            "sourceApp": "tools3000_gpui_host_smoke", "colorHex": "",
            "byteSize": 20, "createdAt": 1700000000000u64, "updatedAt": 1700000000000u64,
            "pinned": true, "copyCount": 0, "text": "Host smoke text item",
            "htmlFile": null, "rtfFile": null
        }),
        json!({
            "id": 102, "kind": "files", "preview": "C:\\Mock\\host-smoke.txt",
            "hasRichText": false, "groupId": "mock-files", "charCount": 0, "lineCount": 0,
            "imageFile": "", "imageWidth": 0, "imageHeight": 0,
            "sourceApp": "tools3000_gpui_host_smoke", "colorHex": "",
            "byteSize": 32, "createdAt": 1700000000000u64, "updatedAt": 1700000000000u64,
            "pinned": false, "copyCount": 0, "text": "C:\\Mock\\host-smoke.txt",
            "htmlFile": null, "rtfFile": null
        }),
    ]
}

fn clipboard_page() -> Value {
    let items = clipboard_items();
    json!({
        "total": items.len(), "matched": items.len(), "pinnedCount": 1,
        "hiddenPinnedCount": 0, "items": items
    })
}

fn window_name(kind: u32) -> &'static str {
    match kind {
        0 => "launcher",
        1 => "clipboard",
        2 => "settings",
        _ => "unknown",
    }
}

fn window_kind(name: &str) -> u32 {
    match name {
        "launcher" => 0,
        "clipboard" => 1,
        "settings" => 2,
        _ => unreachable!("validated window name"),
    }
}

fn post(command: &str, params: Value) -> Result<(), String> {
    let json = serde_json::to_vec(&json!({ "cmd": command, "params": params })).unwrap();
    let status = t3k_gpui_post_event(json.as_ptr(), json.len() as u32);
    if status == 0 {
        Ok(())
    } else {
        Err(format!("{command} rejected with ABI status {status}"))
    }
}

fn wait_for(
    shared: &Shared,
    description: &str,
    predicate: impl Fn(&State) -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + CALLBACK_TIMEOUT;
    let mut state = shared.state.lock().unwrap();
    loop {
        if let Some(message) = &state.fatal {
            return Err(format!("GPUI fatal error: {message}"));
        }
        if predicate(&state) {
            return Ok(());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("Timed out waiting for {description}"));
        }
        let (next, _) = shared.changed.wait_timeout(state, remaining).unwrap();
        state = next;
    }
}

fn wait_visibility(shared: &Shared, kind: u32, visible: bool) -> Result<(), String> {
    wait_for(
        shared,
        &format!("{} visibility={visible}", window_name(kind)),
        |state| state.visibility.contains(&(kind, visible)),
    )
}

#[derive(Debug)]
struct Options {
    windows: Vec<&'static str>,
    hold: Duration,
    everything_failure: bool,
}

fn parse_args() -> Result<Option<Options>, String> {
    let mut windows = BTreeSet::<&'static str>::new();
    let mut hold_ms = DEFAULT_HOLD_MS;
    let mut everything_failure = false;
    let mut no_windows = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!(
                    "Usage: tools3000_gpui_host_smoke [--windows all|none|settings,launcher,clipboard] [--hold-ms 500..60000] [--everything-failure]"
                );
                return Ok(None);
            }
            "--windows" => {
                let value = args.next().ok_or("--windows needs a value")?;
                if value == "none" {
                    no_windows = true;
                    continue;
                }
                for name in value.split(',') {
                    let selected_name: &'static str = match name {
                        "all" => continue,
                        "launcher" => "launcher",
                        "clipboard" => "clipboard",
                        "settings" => "settings",
                        _ => return Err(format!("Unknown window: {name}")),
                    };
                    windows.insert(selected_name);
                }
                if windows.is_empty() && value != "all" {
                    return Err("--windows selected no windows".to_owned());
                }
            }
            "--hold-ms" => {
                hold_ms = args
                    .next()
                    .ok_or("--hold-ms needs a value")?
                    .parse()
                    .map_err(|_| "--hold-ms must be an integer".to_owned())?;
                if !(500..=60_000).contains(&hold_ms) {
                    return Err("--hold-ms must be in 500..=60000".to_owned());
                }
            }
            "--everything-failure" => everything_failure = true,
            _ => return Err(format!("Unknown argument: {arg}")),
        }
    }
    let windows = if no_windows {
        Vec::new()
    } else if windows.is_empty() || windows.contains("all") {
        vec!["settings", "launcher", "clipboard"]
    } else {
        // Scripted order is stable regardless of CLI order.
        ["settings", "launcher", "clipboard"]
            .into_iter()
            .filter(|name| windows.contains(name))
            .collect()
    };
    Ok(Some(Options {
        windows,
        hold: Duration::from_millis(hold_ms),
        everything_failure,
    }))
}

fn run_smoke(options: Options) -> Result<(), String> {
    if t3k_gpui_abi_version() != ABI_VERSION as i32 {
        return Err("C ABI version mismatch before start".to_owned());
    }
    println!("[HOST_SMOKE] ABI version: {}", ABI_VERSION);

    let shared = Arc::new(Shared::new(options.everything_failure));
    let host = HostV1 {
        struct_size: std::mem::size_of::<HostV1>() as u32,
        abi_version: ABI_VERSION,
        // Callbacks receive a pointer to this Arc, not Arc::as_ptr (which
        // returns the pointee and cannot be dereferenced back to an Arc).
        userdata: &shared as *const Arc<Shared> as *mut c_void,
        on_ready: Some(on_ready),
        on_fatal: Some(on_fatal),
        on_visibility: Some(on_visibility),
        on_stopped: Some(on_stopped),
        on_quit_requested: Some(on_quit_requested),
        invoke_host: Some(invoke_host),
    };
    let start_status = unsafe { start(&host) };
    if start_status != 0 {
        return Err(format!("t3k_gpui_start returned {start_status}"));
    }
    let result = (|| {
        wait_for(&shared, "app.ready", |state| state.ready.is_some())?;
        let capabilities = shared.state.lock().unwrap().ready.unwrap();
        if capabilities != ALL_CAPABILITIES {
            return Err(format!(
                "Expected capabilities 0b{ALL_CAPABILITIES:b}, got 0b{capabilities:b}"
            ));
        }
        wait_for(&shared, "app.ready host event", |state| {
            state.methods.iter().any(|method| method == "app.ready")
        })?;
        for name in &options.windows {
            let kind = window_kind(name);
            let params = if *name == "settings" {
                json!({ "page": "clipboard" })
            } else {
                json!({})
            };
            post(&format!("{name}.show"), params)?;
            wait_visibility(&shared, kind, true)?;
            println!(
                "[HOST_SMOKE] Showing {} for {} ms",
                name,
                options.hold.as_millis()
            );
            thread::sleep(options.hold);
            post(&format!("{name}.hide"), json!({}))?;
            wait_visibility(&shared, kind, false)?;
        }
        let methods = shared.state.lock().unwrap().methods.clone();
        let required: &[&str] = &["app.ready"];
        for method in required {
            if !methods.iter().any(|seen| seen == method) {
                return Err(format!("Missing host event {method}"));
            }
        }
        Ok(())
    })();

    // Always request graceful shutdown after a successful start, including when
    // a window assertion fails. No other process or window is touched.
    let stop_started = Instant::now();
    let stop_status = t3k_gpui_request_stop();
    if stop_status != 0 {
        return Err(format!("t3k_gpui_request_stop returned {stop_status}"));
    }
    let wait_status = t3k_gpui_wait_stopped(15_000);
    let stop_elapsed = stop_started.elapsed();
    let state = shared.state.lock().unwrap();
    let stopped = state.stopped;
    let quit_requested = state.quit_requested;
    let response_failures = state.response_failures.clone();
    let methods = state.methods.clone();
    drop(state);
    shared.log(
        "summary",
        json!({
            "windows": options.windows,
            "stopped": stopped,
            "stopElapsedMs": stop_elapsed.as_millis(),
            "quitRequested": quit_requested,
            "methods": methods,
            "responseFailures": response_failures,
        }),
    );
    result?;
    if wait_status != 0 {
        return Err(format!("t3k_gpui_wait_stopped returned {wait_status}"));
    }
    if stopped != Some(0) {
        return Err(format!("Expected app.stopped exitCode=0, got {stopped:?}"));
    }
    if quit_requested {
        return Err("Unexpected app.quitRequested during scripted shutdown".to_owned());
    }
    if !response_failures.is_empty() {
        return Err(format!("Host response failures: {response_failures:?}"));
    }
    Ok(())
}

fn main() {
    let result = parse_args().and_then(|options| match options {
        Some(options) => run_smoke(options),
        None => Ok(()),
    });
    match result {
        Ok(()) => {
            println!("[HOST_SMOKE] PASS");
            println!(
                "[HOST_SMOKE] No production configuration, clipboard, or processes were modified."
            );
        }
        Err(error) => {
            eprintln!("[HOST_SMOKE] FAIL: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(dead_code)]
    #[path = "../clipboard_model.rs"]
    mod clipboard_model;
    #[allow(dead_code)]
    #[path = "../launcher_model.rs"]
    mod launcher_model;
    #[allow(dead_code)]
    #[path = "../settings_model.rs"]
    mod settings_model;

    #[test]
    fn mock_dtos_match_rust_wire_contracts() {
        let query = launcher_query();
        assert_eq!(query["rows"].as_array().unwrap().len(), 12);
        let parsed_query: launcher_model::LauncherQueryResult =
            serde_json::from_value(query.clone()).unwrap();
        assert_eq!(parsed_query.rows.len(), 12);
        for row in query["rows"].as_array().unwrap() {
            for field in [
                "id",
                "title",
                "subtitle",
                "iconPath",
                "path",
                "action",
                "ruleId",
                "resultType",
                "clipId",
                "actionData",
            ] {
                assert!(row.get(field).is_some(), "missing LauncherRow.{field}");
            }
        }
        for section in ["general", "clipboard", "search", "capture", "hotkeys"] {
            assert!(settings_state().get(section).is_some());
        }
        let settings = clipboard_settings();
        for field in [
            "autoPaste",
            "plainTextByDefault",
            "hideOnBlur",
            "hideOnPaste",
            "singleClickPaste",
            "windowPositionMode",
            "windowWidthDip",
            "windowHeightDip",
        ] {
            assert!(
                settings.get(field).is_some(),
                "missing clipboard setting {field}"
            );
        }
        let page = clipboard_page();
        assert_eq!(page["total"], 2);
        let parsed_page: clipboard_model::ClipboardPage =
            serde_json::from_value(page.clone()).unwrap();
        assert_eq!(parsed_page.items.len(), 2);
        for item in page["items"].as_array().unwrap() {
            for field in [
                "id",
                "kind",
                "preview",
                "hasRichText",
                "groupId",
                "charCount",
                "lineCount",
                "imageFile",
                "imageWidth",
                "imageHeight",
                "sourceApp",
                "colorHex",
                "byteSize",
                "createdAt",
                "updatedAt",
                "pinned",
                "copyCount",
                "text",
                "htmlFile",
                "rtfFile",
            ] {
                assert!(item.get(field).is_some(), "missing ClipboardItem.{field}");
            }
        }
        let parsed_settings: settings_model::SettingsState =
            serde_json::from_value(settings_state()).unwrap();
        assert_eq!(parsed_settings.clipboard.window_width_dip, 440);
        assert!(!parsed_settings.clipboard.auto_paste);
    }

    #[test]
    fn activation_and_clipboard_results_are_canned() {
        assert_eq!(
            respond(
                false,
                "launcher.activate",
                r#"{"everything":true,"query":"mock"}"#
            )
            .unwrap()["status"],
            "activated"
        );
        assert_eq!(
            respond(
                true,
                "launcher.activate",
                r#"{"everything":true,"query":"mock"}"#
            )
            .unwrap()["status"],
            "failed"
        );
        for (method, expected) in [
            ("clipboard.pasteItem", "success"),
            ("clipboard.togglePin", "pinned"),
            ("clipboard.deleteItem", "success"),
            ("clipboard.openLocation", "success"),
        ] {
            let body = respond(false, method, r#"{"id":101}"#).unwrap();
            assert_eq!(body[expected], true);
        }
        assert!(respond(false, "unknown.method", "{}").is_err());
    }
}
