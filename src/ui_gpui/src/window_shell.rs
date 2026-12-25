//! Shared Win32 window lifecycle helpers for GPUI windows.
//!
//! GPUI does not expose a public hide operation on Windows. The daily windows
//! are created lazily on their first show, so a hidden window can be restored
//! with `ShowWindowAsync(SW_SHOW)` and then activated through GPUI.

#![allow(dead_code)]

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::settings_model::{
    WindowGeometry, DEFAULT_SETTINGS_WINDOW_HEIGHT, DEFAULT_SETTINGS_WINDOW_WIDTH,
    MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH,
};

#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsWindowVisible, SetForegroundWindow, ShowWindowAsync, SW_HIDE, SW_SHOW,
};

/// Returns the native Win32 handle of a GPUI window.
pub(crate) fn window_hwnd(window: &Window) -> Option<isize> {
    let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
    hwnd_from_raw(handle.as_raw())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WorkArea {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

fn intersects_work_area(x: i32, y: i32, width: i32, height: i32, work: WorkArea) -> bool {
    x < work.right
        && y < work.bottom
        && x.saturating_add(width) > work.left
        && y.saturating_add(height) > work.top
}

fn settings_placement(
    saved: Option<WindowGeometry>,
    work: WorkArea,
    current_dpi: u32,
) -> (i32, i32, i32, i32) {
    let mut centered = saved.is_none();
    let (mut x, mut y, mut width, mut height) = match saved {
        Some(saved) => {
            let saved = saved.sanitized();
            let scale = current_dpi as f64 / f64::from(saved.dpi);
            (
                (f64::from(work.left) + ((f64::from(saved.x) - f64::from(work.left)) * scale))
                    .round() as i64,
                (f64::from(work.top) + ((f64::from(saved.y) - f64::from(work.top)) * scale)).round()
                    as i64,
                (f64::from(saved.width) * scale).round() as i64,
                (f64::from(saved.height) * scale).round() as i64,
            )
        }
        None => (
            0,
            0,
            i64::from(DEFAULT_SETTINGS_WINDOW_WIDTH),
            i64::from(DEFAULT_SETTINGS_WINDOW_HEIGHT),
        ),
    };
    if centered || !intersects_work_area(x as i32, y as i32, width as i32, height as i32, work) {
        centered = true;
    }
    let work_width = (i64::from(work.right) - i64::from(work.left)).max(1);
    let work_height = (i64::from(work.bottom) - i64::from(work.top)).max(1);
    let min_width = i64::from(MIN_SETTINGS_WINDOW_WIDTH).min(work_width);
    let min_height = i64::from(MIN_SETTINGS_WINDOW_HEIGHT).min(work_height);
    width = width.clamp(min_width, work_width);
    height = height.clamp(min_height, work_height);
    if centered {
        x = (i64::from(work.left) + i64::from(work.right) - width) / 2;
        y = (i64::from(work.top) + i64::from(work.bottom) - height) / 2;
    }
    x = x.clamp(i64::from(work.left), i64::from(work.right) - width);
    y = y.clamp(i64::from(work.top), i64::from(work.bottom) - height);
    (x as i32, y as i32, width as i32, height as i32)
}

/// Restores physical-pixel placement without activation. Saved dimensions and
/// offsets are scaled from the DPI at save time to the destination monitor DPI.
#[cfg(windows)]
pub(crate) fn apply_window_geometry(window: &Window, saved: Option<WindowGeometry>) {
    apply_hwnd_geometry(window_hwnd(window), saved);
}

#[cfg(windows)]
pub(crate) fn apply_hwnd_geometry(hwnd: Option<isize>, saved: Option<WindowGeometry>) {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, MONITORINFO,
            MONITOR_DEFAULTTONEAREST,
        },
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
    };
    let Some(hwnd) = hwnd else {
        return;
    };
    let monitor = saved.map_or_else(
        || unsafe { MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST) },
        |saved| {
            let rect = RECT {
                left: saved.x,
                top: saved.y,
                right: saved.x.saturating_add(saved.width as i32),
                bottom: saved.y.saturating_add(saved.height as i32),
            };
            unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) }
        },
    );
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: Default::default(),
        rcWork: Default::default(),
        dwFlags: 0,
    };
    if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return;
    }
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } < 0 {
        dpi_x = 96;
    }
    let work = WorkArea {
        left: info.rcWork.left,
        top: info.rcWork.top,
        right: info.rcWork.right,
        bottom: info.rcWork.bottom,
    };
    let (x, y, width, height) = settings_placement(saved, work, dpi_x.max(24) as u32);
    unsafe {
        SetWindowPos(
            hwnd as _,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn apply_window_geometry(window: &Window, _saved: Option<WindowGeometry>) {
    window.resize(gpui::size(
        gpui::px(DEFAULT_SETTINGS_WINDOW_WIDTH as f32),
        gpui::px(DEFAULT_SETTINGS_WINDOW_HEIGHT as f32),
    ));
}

#[cfg(not(windows))]
pub(crate) fn apply_hwnd_geometry(_hwnd: Option<isize>, _saved: Option<WindowGeometry>) {}

/// Whether a resolved theme (`Dark` or `Light`, never `System`) wants the
/// native caption bar drawn in dark mode.
pub(crate) fn titlebar_dark_for_resolved(theme: crate::theme::ThemeMode) -> bool {
    matches!(theme, crate::theme::ThemeMode::Dark)
}

/// Applies the native caption bar appearance for the active GPUI appearance.
/// Light themes clear DWM's immersive dark mode; dark themes keep the existing
/// dark caption bar. `system` resolves through `AppsUseLightTheme`.
pub(crate) fn apply_titlebar_theme(hwnd: Option<isize>) {
    apply_titlebar_theme_for(hwnd, crate::theme::effective_theme());
}

/// Forces a dark native caption bar on the frameless-dark settings window even
/// when Windows itself is using the light app theme.
pub(crate) fn force_dark_titlebar(hwnd: Option<isize>) {
    apply_titlebar_theme_for(hwnd, crate::theme::ThemeMode::Dark);
}

#[cfg(windows)]
fn set_dwm_dark_titlebar(hwnd: Option<isize>, dark: bool) {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attribute: u32,
            value: *const core::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let Some(hwnd) = hwnd else {
        return;
    };
    let enabled: i32 = i32::from(dark);
    unsafe {
        let result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &enabled as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        if result != 0 {
            // Windows 10 1809-1909 used attribute 19 before it became 20.
            let _ = DwmSetWindowAttribute(
                hwnd,
                19,
                &enabled as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
}

/// Applies the native caption bar appearance for an explicit resolved theme.
pub(crate) fn apply_titlebar_theme_for(hwnd: Option<isize>, resolved: crate::theme::ThemeMode) {
    set_dwm_dark_titlebar(hwnd, titlebar_dark_for_resolved(resolved));
}

#[cfg(not(windows))]
fn set_dwm_dark_titlebar(_hwnd: Option<isize>, _dark: bool) {}

/// Captures outer window bounds in physical pixels. Hidden/minimized windows
/// are never persisted, and the caller decides when to deduplicate requests.
#[cfg(windows)]
pub(crate) fn capture_window_geometry(window: &Window) -> Option<WindowGeometry> {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{GetWindowRect, IsIconic},
        },
    };
    let hwnd = window_hwnd(window)?;
    if unsafe { IsIconic(hwnd as _) } != 0 {
        return None;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd as _, &mut rect) } == 0 {
        return None;
    }
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(
        WindowGeometry {
            x: rect.left,
            y: rect.top,
            width: width as u32,
            height: height as u32,
            dpi: unsafe { GetDpiForWindow(hwnd as _) }.max(96) as u32,
        }
        .sanitized(),
    )
}

#[cfg(not(windows))]
pub(crate) fn capture_window_geometry(_window: &Window) -> Option<WindowGeometry> {
    None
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
            // Hotkey/tray shows already own the foreground activation right.
            // Avoid GPUI's synthetic Alt tap in that common case: the tap lands
            // on the previously focused app (e.g. Notepad) and can leave it in
            // menu-keytip mode, which swallows the clipboard auto-paste Ctrl+V.
            if SetForegroundWindow(hwnd as _) != 0 && GetForegroundWindow() == hwnd as _ {
                return;
            }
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

    #[test]
    fn titlebar_follows_resolved_theme() {
        use crate::theme::ThemeMode;
        assert!(titlebar_dark_for_resolved(ThemeMode::Dark));
        assert!(!titlebar_dark_for_resolved(ThemeMode::Light));
        // `system` resolves before this point (`effective_theme()`);
        // unreadable registry values fall back to dark in theme.rs.
        assert!(titlebar_dark_for_resolved(crate::theme::resolve_theme(
            ThemeMode::Dark
        )));
        assert!(!titlebar_dark_for_resolved(crate::theme::resolve_theme(
            ThemeMode::Light
        )));
        apply_titlebar_theme(None);
        apply_titlebar_theme_for(None, ThemeMode::Light);
    }

    fn work_area() -> WorkArea {
        WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }

    #[test]
    fn placement_restores_dpi_scaled_bounds() {
        let saved = WindowGeometry {
            x: 100,
            y: 50,
            width: 860,
            height: 640,
            dpi: 96,
        };
        assert_eq!(
            settings_placement(Some(saved), work_area(), 144),
            (150, 75, 1290, 960)
        );
    }

    #[test]
    fn placement_scales_offsets_from_nonzero_secondary_monitor_origins() {
        let saved = WindowGeometry {
            x: 2020,
            y: 150,
            width: 860,
            height: 640,
            dpi: 96,
        };
        let right_monitor = WorkArea {
            left: 1920,
            top: 100,
            right: 3840,
            bottom: 1200,
        };
        assert_eq!(
            settings_placement(Some(saved), right_monitor, 144),
            (2070, 175, 1290, 960)
        );
        let left_monitor = WorkArea {
            left: -1920,
            top: -1000,
            right: 0,
            bottom: 100,
        };
        let saved = WindowGeometry {
            x: -1820,
            y: -950,
            ..saved
        };
        assert_eq!(
            settings_placement(Some(saved), left_monitor, 144),
            (-1770, -925, 1290, 960)
        );
    }

    #[test]
    fn placement_centers_missing_or_offscreen_geometry() {
        let work = WorkArea {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(settings_placement(None, work, 96), (-1390, 200, 860, 640));
        let saved = WindowGeometry {
            x: 100,
            y: 50,
            width: 860,
            height: 640,
            dpi: 96,
        };
        assert_eq!(
            settings_placement(Some(saved), work, 96),
            (-1390, 200, 860, 640)
        );
    }

    #[test]
    fn placement_clamps_size_and_position_to_work_area() {
        let work = WorkArea {
            left: 100,
            top: 50,
            right: 1000,
            bottom: 700,
        };
        let saved = WindowGeometry {
            x: 950,
            y: 680,
            width: 5000,
            height: 5000,
            dpi: 96,
        };
        assert_eq!(
            settings_placement(Some(saved), work, 96),
            (100, 50, 900, 650)
        );
    }

    #[test]
    fn placement_fits_narrow_work_area_without_panicking() {
        let work = WorkArea {
            left: 10,
            top: 20,
            right: 650,
            bottom: 500,
        };
        assert_eq!(settings_placement(None, work, 96), (10, 20, 640, 480));
        let saved = WindowGeometry {
            x: 100,
            y: 100,
            width: 860,
            height: 640,
            dpi: 96,
        };
        assert_eq!(
            settings_placement(Some(saved), work, 96),
            (10, 20, 640, 480)
        );
    }

    #[test]
    fn placement_does_not_treat_a_saved_origin_as_missing() {
        let saved = WindowGeometry {
            x: 0,
            y: 0,
            width: 860,
            height: 640,
            dpi: 96,
        };
        assert_eq!(
            settings_placement(Some(saved), work_area(), 96),
            (0, 0, 860, 640)
        );
    }
}
