use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use async_channel::{Receiver, Sender};
use serde_json::{json, Value};

pub(crate) const ABI_VERSION: u32 = 1;
/// Aggregated capability bits; each window module opts in via its own CAPABILITY constant.
pub(crate) const CAPABILITIES: u32 =
    crate::launcher::CAPABILITY | crate::clipboard::CAPABILITY | crate::settings::CAPABILITY;

pub(crate) type T3kGpuiReadyFn = unsafe extern "C" fn(u32, *mut c_void);
pub(crate) type T3kGpuiFatalFn = unsafe extern "C" fn(i32, *const u8, u32, *mut c_void);
pub(crate) type T3kGpuiVisibilityFn = unsafe extern "C" fn(u32, i32, *mut c_void);
pub(crate) type T3kGpuiStoppedFn = unsafe extern "C" fn(i32, *mut c_void);
pub(crate) type T3kGpuiQuitFn = unsafe extern "C" fn(*mut c_void);
pub(crate) type T3kGpuiHostInvokeFn =
    unsafe extern "C" fn(u64, *const u8, u32, *const u8, u32, *mut c_void) -> i32;

#[repr(C)]
pub(crate) struct T3kGpuiHostV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub userdata: *mut c_void,
    pub on_ready: Option<T3kGpuiReadyFn>,
    pub on_fatal: Option<T3kGpuiFatalFn>,
    pub on_visibility: Option<T3kGpuiVisibilityFn>,
    pub on_stopped: Option<T3kGpuiStoppedFn>,
    pub on_quit_requested: Option<T3kGpuiQuitFn>,
    pub invoke_host: Option<T3kGpuiHostInvokeFn>,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) struct HostCallbacks {
    userdata: usize,
    on_ready: Option<T3kGpuiReadyFn>,
    on_fatal: Option<T3kGpuiFatalFn>,
    on_visibility: Option<T3kGpuiVisibilityFn>,
    on_stopped: Option<T3kGpuiStoppedFn>,
    on_quit_requested: Option<T3kGpuiQuitFn>,
    invoke_host: Option<T3kGpuiHostInvokeFn>,
}

impl HostCallbacks {
    pub(crate) fn from_ffi(host: &T3kGpuiHostV1) -> Self {
        Self {
            userdata: host.userdata as usize,
            on_ready: host.on_ready,
            on_fatal: host.on_fatal,
            on_visibility: host.on_visibility,
            on_stopped: host.on_stopped,
            on_quit_requested: host.on_quit_requested,
            invoke_host: host.invoke_host,
        }
    }

    fn userdata(&self) -> *mut c_void {
        self.userdata as *mut c_void
    }

    fn ready(&self, capabilities: u32) {
        if let Some(callback) = self.on_ready {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                callback(capabilities, self.userdata())
            }));
        }
    }

    fn fatal(&self, code: i32, message: &str) {
        if let Some(callback) = self.on_fatal {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                callback(
                    code,
                    message.as_ptr(),
                    message.len() as u32,
                    self.userdata(),
                )
            }));
        }
    }

    #[allow(dead_code)]
    fn visibility(&self, kind: u32, visible: bool) {
        if let Some(callback) = self.on_visibility {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                callback(kind, i32::from(visible), self.userdata())
            }));
        }
    }

    fn stopped(&self, exit_code: i32) {
        if let Some(callback) = self.on_stopped {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                callback(exit_code, self.userdata())
            }));
        }
    }

    fn quit_requested(&self) {
        if let Some(callback) = self.on_quit_requested {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe { callback(self.userdata()) }));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProtocolError {
    InvalidJson,
    InvalidMessage,
}

#[derive(Debug, Clone)]
pub(crate) struct HostMessage {
    pub name: String,
    #[allow(dead_code)]
    pub params: Value,
}

impl HostMessage {
    pub fn parse(input: &str) -> Result<Self, ProtocolError> {
        let value: Value = serde_json::from_str(input).map_err(|_| ProtocolError::InvalidJson)?;
        let object = value.as_object().ok_or(ProtocolError::InvalidMessage)?;
        let name = object
            .get("cmd")
            .or_else(|| object.get("event"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or(ProtocolError::InvalidMessage)?
            .to_owned();

        let params = match object.get("params") {
            Some(Value::Object(params)) => Value::Object(params.clone()),
            Some(_) => return Err(ProtocolError::InvalidMessage),
            None => {
                let params = object
                    .iter()
                    .filter(|(key, _)| key.as_str() != "cmd" && key.as_str() != "event")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                Value::Object(params)
            }
        };

        Ok(Self { name, params })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostResponse {
    pub request_id: u64,
    pub status: i32,
    pub body: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BridgeError {
    HostUnavailable,
    Rejected(i32),
    StringTooLong,
    Serialization,
    CallbackPanicked,
}

#[derive(Clone, Default)]
pub(crate) struct Bridge {
    callbacks: Arc<RwLock<Option<HostCallbacks>>>,
    next_request_id: Arc<AtomicU64>,
    pending: Arc<Mutex<HashMap<u64, Sender<HostResponse>>>>,
}

impl Bridge {
    pub fn set_callbacks(&self, callbacks: HostCallbacks) {
        *self.callbacks.write().unwrap_or_else(|e| e.into_inner()) = Some(callbacks);
    }

    pub fn emit_event(&self, method: &str, params: Value) -> Result<(), BridgeError> {
        self.invoke(method, params, false).map(|_| ())
    }

    #[allow(dead_code)]
    pub fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(u64, Receiver<HostResponse>), BridgeError> {
        self.invoke(method, params, true)?
            .ok_or(BridgeError::HostUnavailable)
    }

    pub fn invoke(
        &self,
        method: &str,
        params: Value,
        expect_response: bool,
    ) -> Result<Option<(u64, Receiver<HostResponse>)>, BridgeError> {
        let callbacks = *self.callbacks.read().unwrap_or_else(|e| e.into_inner());
        let Some(callbacks) = callbacks else {
            return if expect_response {
                Err(BridgeError::HostUnavailable)
            } else {
                Ok(None)
            };
        };
        let Some(callback) = callbacks.invoke_host else {
            return if expect_response {
                Err(BridgeError::HostUnavailable)
            } else {
                Ok(None)
            };
        };

        let method_len = u32::try_from(method.len()).map_err(|_| BridgeError::StringTooLong)?;
        let params_json = serde_json::to_string(&params).map_err(|_| BridgeError::Serialization)?;
        let params_len =
            u32::try_from(params_json.len()).map_err(|_| BridgeError::StringTooLong)?;
        let request_id = if expect_response {
            self.next_request_id.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            0
        };
        let receiver = if expect_response {
            let (sender, receiver) = async_channel::unbounded();
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(request_id, sender);
            Some(receiver)
        } else {
            None
        };

        let status = match catch_unwind(AssertUnwindSafe(|| unsafe {
            callback(
                request_id,
                method.as_ptr(),
                method_len,
                params_json.as_ptr(),
                params_len,
                callbacks.userdata(),
            )
        })) {
            Ok(status) => status,
            Err(_) => {
                if receiver.is_some() {
                    self.pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&request_id);
                }
                return Err(BridgeError::CallbackPanicked);
            }
        };
        if status != 0 {
            if receiver.is_some() {
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&request_id);
            }
            return Err(BridgeError::Rejected(status));
        }

        Ok(receiver.map(|receiver| (request_id, receiver)))
    }

    pub fn complete_response(&self, response: HostResponse) -> bool {
        if response.request_id == 0 {
            return false;
        }
        let sender = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&response.request_id);
        match sender {
            Some(sender) => sender.try_send(response).is_ok(),
            None => false,
        }
    }

    pub fn fail_all_pending(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn ready(&self) {
        if let Some(callbacks) = self.current_callbacks() {
            callbacks.ready(CAPABILITIES);
        }
        let _ = self.emit_event("app.ready", json!({ "capabilities": CAPABILITIES }));
    }

    pub fn fatal(&self, code: i32, message: &str) {
        if let Some(callbacks) = self.current_callbacks() {
            callbacks.fatal(code, message);
        }
    }

    #[allow(dead_code)]
    pub fn visibility(&self, kind: u32, visible: bool) {
        if let Some(callbacks) = self.current_callbacks() {
            callbacks.visibility(kind, visible);
        }
        let _ = self.emit_event(
            "window.visibility",
            json!({ "kind": kind, "windowId": window_id(kind), "visible": visible }),
        );
    }

    pub fn stopped(&self, exit_code: i32) {
        let _ = self.emit_event("app.stopped", json!({ "exitCode": exit_code }));
        if let Some(callbacks) = self.current_callbacks() {
            callbacks.stopped(exit_code);
        }
    }

    pub fn quit_requested(&self) {
        if let Some(callbacks) = self.current_callbacks() {
            callbacks.quit_requested();
        }
        let _ = self.emit_event("app.quitRequested", json!({}));
    }

    fn current_callbacks(&self) -> Option<HostCallbacks> {
        *self.callbacks.read().unwrap_or_else(|e| e.into_inner())
    }
}

#[allow(dead_code)]
fn window_id(kind: u32) -> &'static str {
    match kind {
        0 => "launcher",
        1 => "clipboard",
        2 => "settings",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Context {
        calls: Mutex<Vec<(u64, String, Value)>>,
    }

    unsafe extern "C" fn invoke_host(
        request_id: u64,
        method: *const u8,
        method_len: u32,
        params: *const u8,
        params_len: u32,
        userdata: *mut c_void,
    ) -> i32 {
        let method =
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(method, method_len as usize) })
                .unwrap()
                .to_owned();
        let params = serde_json::from_slice(unsafe {
            std::slice::from_raw_parts(params, params_len as usize)
        })
        .unwrap();
        let context = unsafe { &*(userdata as *const Context) };
        context
            .calls
            .lock()
            .unwrap()
            .push((request_id, method, params));
        0
    }

    fn bridge(context: &Context) -> Bridge {
        let bridge = Bridge::default();
        bridge.set_callbacks(HostCallbacks {
            userdata: context as *const Context as usize,
            on_ready: None,
            on_fatal: None,
            on_visibility: None,
            on_stopped: None,
            on_quit_requested: None,
            invoke_host: Some(invoke_host),
        });
        bridge
    }

    #[test]
    fn requests_and_responses_are_associated_by_id() {
        let context = Context {
            calls: Mutex::new(Vec::new()),
        };
        let bridge = bridge(&context);
        let (first_id, first) = bridge
            .request("launcher.query", json!({ "query": "one" }))
            .unwrap();
        let (second_id, second) = bridge
            .request("clipboard.query", json!({ "limit": 2 }))
            .unwrap();
        assert_ne!(first_id, 0);
        assert_ne!(first_id, second_id);

        assert!(bridge.complete_response(HostResponse {
            request_id: second_id,
            status: 0,
            body: json!({ "rows": ["second"] }),
        }));
        assert!(bridge.complete_response(HostResponse {
            request_id: first_id,
            status: 7,
            body: json!({ "rows": ["first"] }),
        }));

        assert_eq!(
            second.try_recv().unwrap(),
            HostResponse {
                request_id: second_id,
                status: 0,
                body: json!({ "rows": ["second"] }),
            }
        );
        assert_eq!(
            first.try_recv().unwrap(),
            HostResponse {
                request_id: first_id,
                status: 7,
                body: json!({ "rows": ["first"] }),
            }
        );
        assert!(!bridge.complete_response(HostResponse {
            request_id: first_id,
            status: 0,
            body: Value::Null,
        }));

        let calls = context.calls.lock().unwrap();
        assert_eq!(calls[0].0, first_id);
        assert_eq!(calls[0].1, "launcher.query");
        assert_eq!(calls[1].0, second_id);
        assert_eq!(calls[1].1, "clipboard.query");
    }

    #[test]
    fn parses_nested_and_flat_params() {
        let nested =
            HostMessage::parse(r#"{"cmd":"settings.navigate","params":{"page":"general"}}"#)
                .unwrap();
        assert_eq!(nested.name, "settings.navigate");
        assert_eq!(nested.params["page"], "general");

        let flat =
            HostMessage::parse(r#"{"event":"launcher.results","requestId":9,"rows":[]}"#).unwrap();
        assert_eq!(flat.name, "launcher.results");
        assert_eq!(flat.params["requestId"], 9);
        assert!(flat.params.get("event").is_none());
    }
}
