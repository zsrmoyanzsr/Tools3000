//! Shared Win32 window lifecycle helpers for GPUI windows.
//!
//! GPUI does not expose a public hide operation on Windows. The daily windows
//! are created lazily on their first show, so a hidden window can be restored
//! with `ShowWindowAsync(SW_SHOW)` and then activated through GPUI.

#![allow(dead_code)]

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsWindowVisible, ShowWindowAsync, SW_HIDE, SW_SHOW,
};

/// Returns the native Win32 handle of a GPUI window.
pub(crate) fn window_hwnd(window: &Window) -> Option<isize> {
    let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
    hwnd_from_raw(handle.as_raw())
}

fn hwnd_from_raw(handle: RawWindowHandle) -> Option<isize> {
    match handle {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Hides a window without closing its GPUI entity or losing its state.
pub(crate) fn hide_window(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        unsafe {
            ShowWindowAsync(hwnd as _, SW_HIDE);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
    }
}

/// Shows a previously created window and brings it to the foreground.
pub(crate) fn show_window(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        unsafe {
            ShowWindowAsync(hwnd as _, SW_SHOW);
        }
    }
    window.activate_window();
}

/// Returns whether the native window is currently visible.
pub(crate) fn is_window_visible(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        return unsafe { IsWindowVisible(hwnd as _) != 0 };
    }
    let _ = window;
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroIsize;

    #[test]
    fn raw_win32_handle_is_extracted() {
        let raw = RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(
            NonZeroIsize::new(42).unwrap(),
        ));
        assert_eq!(hwnd_from_raw(raw), Some(42));
    }
}
