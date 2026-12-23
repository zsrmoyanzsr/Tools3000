use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::bridge::{
    Bridge, HostCallbacks, HostMessage, HostResponse, ProtocolError, T3kGpuiHostV1, ABI_VERSION,
};
use async_channel::{Receiver, Sender};

#[cfg(windows)]
mod platform_wake {
    pub const WM_QUIT: u32 = 0x0012;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn PostThreadMessageW(thread_id: u32, message: u32, wparam: usize, lparam: isize) -> i32;
    }

    pub fn current_thread_id() -> u32 {
        // SAFETY: GetCurrentThreadId has no parameters and no return-value invariants.
        unsafe { GetCurrentThreadId() }
    }

    pub fn post_quit(thread_id: u32) -> bool {
        // SAFETY: the ID comes from the dedicated GPUI thread and remains valid
        // until its lifecycle publishes a terminal state.
        unsafe { PostThreadMessageW(thread_id, WM_QUIT, 0, 0) != 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuntimeError {
    InvalidArgument,
    AbiMismatch,
    AlreadyStarted,
    NotStarted,
    NotReady,
    InvalidJson,
    InvalidMessage,
    InternalError,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    Starting,
    Ready,
    Stopping,
    Stopped,
    Failed,
}

impl State {
    fn is_terminal(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed)
    }

    fn accepts_messages(self) -> bool {
        matches!(self, Self::Created | Self::Starting | Self::Ready)
    }
}

struct Lifecycle {
    state: Mutex<State>,
    stopped: Condvar,
}

impl Lifecycle {
    fn new() -> Self {
        Self {
            state: Mutex::new(State::Created),
            stopped: Condvar::new(),
        }
    }

    fn is_created(&self) -> bool {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) == State::Created
    }

    fn try_start(&self) -> Result<(), RuntimeError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state != State::Created {
            return Err(RuntimeError::AlreadyStarted);
        }
        *state = State::Starting;
        Ok(())
    }

    fn mark_ready(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state == State::Starting {
            *state = State::Ready;
            true
        } else {
            false
        }
    }

    fn begin_stop(&self) -> Result<bool, RuntimeError> {
        self.begin_stop_with(|| ()).map(|value| value.is_some())
    }

    fn begin_stop_with<T>(&self, action: impl FnOnce() -> T) -> Result<Option<T>, RuntimeError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *state {
            State::Created => Err(RuntimeError::NotStarted),
            State::Starting | State::Ready => {
                *state = State::Stopping;
                Ok(Some(action()))
            }
            State::Stopping | State::Stopped | State::Failed => Ok(None),
        }
    }

    fn stop_requested(&self) -> bool {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) == State::Stopping
    }

    fn finish(&self, exit_code: i32) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let quit_requested = *state == State::Stopping;
        *state = if exit_code == 0 {
            State::Stopped
        } else {
            State::Failed
        };
        self.stopped.notify_all();
        quit_requested
    }

    fn wait_stopped(&self, timeout: Duration) -> Result<(), RuntimeError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state == State::Created {
            return Err(RuntimeError::NotStarted);
        }
        if state.is_terminal() {
            return Ok(());
        }
        let started = Instant::now();
        loop {
            if state.is_terminal() {
                return Ok(());
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(RuntimeError::Timeout);
            }
            let (next, _) = self
                .stopped
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            state = next;
        }
    }

    fn with_accepting_message<T>(&self, action: impl FnOnce() -> T) -> Result<T, RuntimeError> {
        let state = *self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.accepts_messages() {
            Ok(action())
        } else {
            Err(RuntimeError::NotReady)
        }
    }
}

pub(crate) enum RuntimeCommand {
    Host(HostMessage),
    Response(HostResponse),
    Shutdown,
}

pub(crate) struct RuntimeInner {
    command_tx: Sender<RuntimeCommand>,
    command_rx: Receiver<RuntimeCommand>,
    lifecycle: Lifecycle,
    bridge: Bridge,
    gpui_thread_id: AtomicU32,
}

impl RuntimeInner {
    pub fn new() -> Self {
        let (command_tx, command_rx) = async_channel::unbounded();
        Self {
            command_tx,
            command_rx,
            lifecycle: Lifecycle::new(),
            bridge: Bridge::default(),
            gpui_thread_id: AtomicU32::new(0),
        }
    }

    pub fn start(self: &Arc<Self>, host: *const T3kGpuiHostV1) -> Result<(), RuntimeError> {
        if !self.lifecycle.is_created() {
            return Err(RuntimeError::AlreadyStarted);
        }
        validate_host_header(host)?;
        let host_ref = unsafe { &*host };

        self.lifecycle.try_start()?;
        self.bridge.set_callbacks(HostCallbacks::from_ffi(host_ref));

        let runtime = Arc::clone(self);
        thread::Builder::new()
            .name("tools3000-gpui-ui".to_owned())
            .spawn(move || runtime.run_thread())
            .map_err(|error| {
                self.bridge.fatal(-1, &error.to_string());
                self.bridge.stopped(-1);
                self.lifecycle.finish(-1);
                RuntimeError::InternalError
            })?;
        Ok(())
    }

    pub fn post_json(&self, input: &str) -> Result<(), RuntimeError> {
        let message = HostMessage::parse(input).map_err(|error| match error {
            ProtocolError::InvalidJson => RuntimeError::InvalidJson,
            ProtocolError::InvalidMessage => RuntimeError::InvalidMessage,
        })?;
        self.post_message(message)
    }

    pub fn post_message(&self, message: HostMessage) -> Result<(), RuntimeError> {
        self.lifecycle.with_accepting_message(|| {
            self.command_tx
                .try_send(RuntimeCommand::Host(message))
                .map_err(|_| RuntimeError::InternalError)
        })?
    }

    pub fn host_response(&self, response: HostResponse) -> Result<(), RuntimeError> {
        self.lifecycle.with_accepting_message(|| {
            self.command_tx
                .try_send(RuntimeCommand::Response(response))
                .map_err(|_| RuntimeError::InternalError)
        })?
    }

    pub fn request_stop(&self) -> Result<(), RuntimeError> {
        // GPUI's Windows quit path posts WM_QUIT. Post it directly to the
        // dedicated thread so shutdown does not depend on an idle foreground
        // command task being polled when no daily window exists.
        let posted = self.lifecycle.begin_stop_with(|| {
            #[cfg(windows)]
            {
                let thread_id = self.gpui_thread_id.load(Ordering::Acquire);
                thread_id != 0 && platform_wake::post_quit(thread_id)
            }
            #[cfg(not(windows))]
            {
                false
            }
        })?;
        let Some(posted) = posted else {
            return Ok(());
        };
        if posted {
            return Ok(());
        }
        // Before the Windows message queue exists (and on other platforms),
        // let the command pump perform the normal quit path.
        let _ = self.command_tx.try_send(RuntimeCommand::Shutdown);
        Ok(())
    }

    pub fn wait_stopped(&self, timeout: Duration) -> Result<(), RuntimeError> {
        self.lifecycle.wait_stopped(timeout)
    }

    fn run_thread(self: Arc<Self>) {
        #[cfg(windows)]
        self.gpui_thread_id
            .store(platform_wake::current_thread_id(), Ordering::Release);
        let runtime_for_run = Arc::clone(&self);
        let result = catch_unwind(AssertUnwindSafe(|| {
            gpui_platform::application().run(move |cx| {
                let ready = runtime_for_run.lifecycle.mark_ready();
                if ready {
                    runtime_for_run.bridge.ready();
                }

                let runtime = Arc::clone(&runtime_for_run);
                let receiver = runtime_for_run.command_rx.clone();
                cx.spawn(async move |cx| {
                    while let Ok(command) = receiver.recv().await {
                        match command {
                            RuntimeCommand::Host(message) => {
                                if message.name == "shutdown" {
                                    let _ = runtime.lifecycle.begin_stop();
                                    cx.update(|cx| cx.quit());
                                    break;
                                }
                                if !runtime.dispatch(&message, cx) {
                                    eprintln!(
                                        "Tools3000 GPUI: unhandled host command {}",
                                        message.name
                                    );
                                }
                            }
                            RuntimeCommand::Response(response) => {
                                runtime.bridge.complete_response(response);
                            }
                            RuntimeCommand::Shutdown => {
                                let _ = runtime.lifecycle.begin_stop();
                                cx.update(|cx| cx.quit());
                                break;
                            }
                        }
                    }
                })
                .detach();
            });
        }));

        let exit_code = if result.is_ok() { 0 } else { -1 };
        let quit_requested = self.lifecycle.stop_requested();
        self.bridge.fail_all_pending();
        if let Err(payload) = result {
            let message = if let Some(message) = payload.downcast_ref::<&str>() {
                *message
            } else if let Some(message) = payload.downcast_ref::<String>() {
                message.as_str()
            } else {
                "GPUI runtime panic"
            };
            self.bridge.fatal(exit_code, message);
        } else if !quit_requested {
            self.bridge.quit_requested();
        }
        self.bridge.stopped(exit_code);
        self.lifecycle.finish(exit_code);
    }

    fn dispatch(&self, message: &HostMessage, cx: &mut gpui::AsyncApp) -> bool {
        crate::clipboard::handle_command(message, &self.bridge, cx)
            || crate::launcher::handle_command(message, &self.bridge, cx)
            || crate::settings::handle_command(message, &self.bridge, cx)
    }

    #[cfg(test)]
    fn state(&self) -> State {
        *self.lifecycle.state.lock().unwrap()
    }
}

pub(crate) fn validate_host_header(host: *const T3kGpuiHostV1) -> Result<(), RuntimeError> {
    if host.is_null() {
        return Err(RuntimeError::InvalidArgument);
    }
    let host = unsafe { &*host };
    if host.struct_size < std::mem::size_of::<T3kGpuiHostV1>() as u32 {
        return Err(RuntimeError::InvalidArgument);
    }
    if host.abi_version != ABI_VERSION {
        return Err(RuntimeError::AbiMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::CAPABILITIES;
    use serde_json::json;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn abi_version_and_capabilities_are_stable() {
        assert_eq!(ABI_VERSION, 1);
        assert_eq!(
            CAPABILITIES,
            crate::launcher::CAPABILITY
                | crate::clipboard::CAPABILITY
                | crate::settings::CAPABILITY
        );
        assert_eq!(CAPABILITIES & !0b111, 0);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn host_v1_layout_matches_the_c_header() {
        use std::mem::{offset_of, size_of};

        assert_eq!(size_of::<T3kGpuiHostV1>(), 64);
        assert_eq!(offset_of!(T3kGpuiHostV1, struct_size), 0);
        assert_eq!(offset_of!(T3kGpuiHostV1, abi_version), 4);
        assert_eq!(offset_of!(T3kGpuiHostV1, userdata), 8);
        assert_eq!(offset_of!(T3kGpuiHostV1, on_ready), 16);
        assert_eq!(offset_of!(T3kGpuiHostV1, invoke_host), 56);
    }

    #[test]
    fn lifecycle_rejects_duplicate_start_and_stop_is_idempotent() {
        let lifecycle = Lifecycle::new();
        lifecycle.try_start().unwrap();
        assert_eq!(lifecycle.try_start(), Err(RuntimeError::AlreadyStarted));
        assert!(lifecycle.mark_ready());
        lifecycle.begin_stop().unwrap();
        lifecycle.begin_stop().unwrap();
        assert!(lifecycle.finish(0));
        lifecycle.begin_stop().unwrap();
        assert!(!lifecycle.finish(0));
        assert_eq!(lifecycle.wait_stopped(Duration::ZERO), Ok(()));
    }

    #[test]
    fn wait_stopped_times_out_without_deadlocking() {
        let lifecycle = Lifecycle::new();
        lifecycle.try_start().unwrap();
        assert_eq!(
            lifecycle.wait_stopped(Duration::from_millis(2)),
            Err(RuntimeError::Timeout)
        );
    }

    #[test]
    fn wait_before_start_returns_not_started() {
        let lifecycle = Lifecycle::new();
        assert_eq!(
            lifecycle.wait_stopped(Duration::from_millis(1)),
            Err(RuntimeError::NotStarted)
        );
    }

    #[test]
    fn stop_transition_runs_wake_action_only_once() {
        let lifecycle = Lifecycle::new();
        lifecycle.try_start().unwrap();
        lifecycle.mark_ready();
        let wake_count = Arc::new(AtomicU32::new(0));
        let count_for_wake = Arc::clone(&wake_count);
        assert_eq!(
            lifecycle.begin_stop_with(|| {
                count_for_wake.fetch_add(1, Ordering::SeqCst);
            }),
            Ok(Some(()))
        );
        assert_eq!(lifecycle.begin_stop_with(|| unreachable!()), Ok(None));
        assert_eq!(wake_count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn messages_can_be_posted_before_start() {
        let runtime = RuntimeInner::new();
        assert_eq!(runtime.post_json(r#"{"cmd":"launcher.show"}"#), Ok(()));
        let RuntimeCommand::Host(message) = runtime.command_rx.try_recv().unwrap() else {
            panic!("expected host command");
        };
        assert_eq!(message.name, "launcher.show");
    }

    #[test]
    fn invalid_json_is_rejected_without_queueing() {
        let runtime = RuntimeInner::new();
        assert_eq!(
            runtime.post_json("not json"),
            Err(RuntimeError::InvalidJson)
        );
        assert_eq!(runtime.post_json("[]"), Err(RuntimeError::InvalidMessage));
        assert!(runtime.command_rx.try_recv().is_err());
    }

    #[test]
    fn command_posting_is_thread_safe_and_copies_strings() {
        let runtime = Arc::new(RuntimeInner::new());
        let mut workers = Vec::new();
        for worker in 0..8 {
            let runtime = Arc::clone(&runtime);
            workers.push(thread::spawn(move || {
                for index in 0..50 {
                    let query = format!("worker-{worker}-query-{index}");
                    let message = HostMessage {
                        name: "launcher.query".to_owned(),
                        params: json!({ "query": query }),
                    };
                    runtime.post_message(message).unwrap();
                }
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }

        let mut seen = std::collections::HashSet::new();
        for _ in 0..400 {
            let RuntimeCommand::Host(message) = runtime.command_rx.try_recv().unwrap() else {
                panic!("expected host command");
            };
            seen.insert(message.params["query"].as_str().unwrap().to_owned());
        }
        assert_eq!(seen.len(), 400);
    }

    #[test]
    fn stop_before_start_does_not_change_state() {
        let runtime = RuntimeInner::new();
        assert_eq!(runtime.request_stop(), Err(RuntimeError::NotStarted));
        assert_eq!(runtime.state(), State::Created);
    }

    #[test]
    fn repeated_stop_after_terminal_does_not_queue_more_commands() {
        let runtime = RuntimeInner::new();
        runtime.lifecycle.try_start().unwrap();
        runtime.lifecycle.mark_ready();
        runtime.request_stop().unwrap();
        runtime.request_stop().unwrap();
        runtime.lifecycle.finish(0);
        runtime.request_stop().unwrap();
        assert!(matches!(
            runtime.command_rx.try_recv().unwrap(),
            RuntimeCommand::Shutdown
        ));
        assert!(runtime.command_rx.try_recv().is_err());
    }

    #[test]
    fn messages_are_rejected_after_terminal_state() {
        let runtime = RuntimeInner::new();
        runtime.lifecycle.try_start().unwrap();
        runtime.lifecycle.mark_ready();
        runtime.lifecycle.finish(0);
        assert_eq!(
            runtime.post_json(r#"{"cmd":"launcher.show"}"#),
            Err(RuntimeError::NotReady)
        );
        assert!(runtime.command_rx.try_recv().is_err());
    }

    #[test]
    fn runtime_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RuntimeInner>();
    }

    #[test]
    fn host_response_is_thread_safe() {
        let runtime = Arc::new(RuntimeInner::new());
        let completed = Arc::new(AtomicU64::new(0));
        let mut workers = Vec::new();
        for worker in 0..4 {
            let runtime = Arc::clone(&runtime);
            let completed = Arc::clone(&completed);
            workers.push(thread::spawn(move || {
                for _ in 0..25 {
                    runtime
                        .host_response(HostResponse {
                            request_id: worker + 1,
                            status: 0,
                            body: json!({}),
                        })
                        .unwrap();
                    completed.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(completed.load(Ordering::Relaxed), 100);
    }

    #[test]
    fn appearance_events_reach_settings_after_window_dispatch() {
        // Dispatch order is clipboard -> launcher -> settings. Appearance
        // changes must not be claimed by the window modules so settings can
        // apply the theme and refresh every window.
        assert!(!crate::clipboard::recognizes_command("appearance.changed"));
        assert!(!crate::launcher::recognizes_command("appearance.changed"));
        assert!(crate::settings::recognizes_command("appearance.changed"));
        for name in [
            "clipboard.show",
            "clipboard.hide",
            "clipboard.toggle",
            "launcher.show",
            "launcher.hide",
            "launcher.toggle",
            "launcher.results",
            "settings.show",
            "settings.hide",
            "settings.navigate",
        ] {
            assert!(
                crate::clipboard::recognizes_command(name)
                    || crate::launcher::recognizes_command(name)
                    || crate::settings::recognizes_command(name),
                "{name} was not routed"
            );
        }
    }
}
