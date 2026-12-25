//! Lazy native GPUI settings window and host command routing.

use std::cell::{Cell, RefCell};

use gpui::{
    px, size, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
};
use serde_json::{json, Value};

use crate::bridge::{Bridge, HostMessage};
use crate::settings_model::{SettingsPage, WindowGeometry};
use crate::theme::layout;

mod input;
mod window;

/// Capability bit enabled by the settings UI PR.
pub(crate) const CAPABILITY: u32 = 1 << 2;

// GPUI entities and handles are confined to the UI thread. In particular, do
// not replace this with a static Mutex/OnceLock containing a GPUI handle.
thread_local! {
    static SETTINGS_WINDOW: RefCell<Option<WindowHandle<window::SettingsView>>> = const { RefCell::new(None) };
    static SETTINGS_OPENING: Cell<bool> = const { Cell::new(false) };
    static SETTINGS_VISIBLE: Cell<bool> = const { Cell::new(false) };
    static SETTINGS_PENDING_PAGE: std::cell::Cell<Option<SettingsPage>> = const { std::cell::Cell::new(None) };
    static SETTINGS_LAST_SAVED_GEOMETRY: std::cell::Cell<Option<WindowGeometry>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn handle_command(message: &HostMessage, bridge: &Bridge, cx: &mut AsyncApp) -> bool {
    match message.name.as_str() {
        "settings.show" => show(bridge, cx, None, true),
        "settings.hide" => hide(bridge, cx),
        "settings.navigate" => show(
            bridge,
            cx,
            page_from_navigation(message.params.get("page").and_then(Value::as_str)),
            true,
        ),
        "appearance.changed" => {
            if let Some(appearance) = apply_appearance_event(&message.params) {
                SETTINGS_WINDOW.with(|slot| {
                    if let Some(handle) = *slot.borrow() {
                        if let Ok(()) = handle.update(cx, |view, window, cx| {
                            view.set_appearance(appearance);
                            crate::window_shell::apply_titlebar_theme(
                                crate::window_shell::window_hwnd(window),
                            );
                            cx.notify();
                        }) {
                            return;
                        }
                        slot.borrow_mut().take();
                    }
                });
                // Launcher, clipboard and the floating preview repaint with the
                // new palette and density even when they are already visible.
                crate::launcher::refresh_for_appearance(cx);
                crate::clipboard::refresh_for_appearance(cx);
            }
        }
        _ => return false,
    }
    true
}

pub(crate) fn recognizes_command(name: &str) -> bool {
    matches!(
        name,
        "settings.show" | "settings.hide" | "settings.navigate" | "appearance.changed"
    )
}

/// Applies an `appearance.changed` payload to the global theme state.
fn apply_appearance_event(params: &Value) -> Option<crate::theme::Appearance> {
    let payload = params.get("appearance").unwrap_or(params);
    let appearance = crate::theme::Appearance::from_value(payload)?;
    crate::theme::set_appearance(appearance);
    Some(appearance)
}

fn show(bridge: &Bridge, cx: &mut AsyncApp, page: Option<SettingsPage>, reload: bool) {
    SETTINGS_VISIBLE.with(|visible| visible.set(true));
    SETTINGS_WINDOW.with(|slot| {
        if let Some(handle) = *slot.borrow() {
            let result = handle.update(cx, |view, window, cx| {
                if let Some(page) = page {
                    view.navigate_to(page, cx);
                }
                view.mark_shown();
                // Geometry may have been applied through raw Win32 while the
                // window was hidden; sync GPUI's viewport before the first paint.
                window.bounds_changed(cx);
                crate::window_shell::apply_titlebar_theme(crate::window_shell::window_hwnd(window));
                crate::window_shell::show_window(window);
                // Do not call window.activate_window() unconditionally here:
                // show_window() already falls back to it when foreground
                // activation is denied, and a redundant call would consume
                // GPUI's creation-time placement on the first reopen and
                // reset the saved window geometry.
                emit_visibility(bridge, true);
                if reload {
                    view.load(bridge, cx);
                }
                cx.notify();
            });
            if result.is_ok() {
                return;
            }
            // A closed handle must not permanently suppress future settings.
            slot.borrow_mut().take();
        }
        if SETTINGS_OPENING.with(|opening| opening.replace(true)) {
            if let Some(page) = page {
                SETTINGS_PENDING_PAGE.with(|pending| pending.set(Some(page)));
            }
            return;
        }

        let window_size = size(
            px(layout::SETTINGS_DEFAULT_WIDTH),
            px(layout::SETTINGS_DEFAULT_HEIGHT),
        );
        let bounds = cx.update(|cx| Bounds::centered(None, window_size, cx));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Tools3000 设置".into()),
                ..Default::default()
            }),
            kind: WindowKind::Normal,
            window_min_size: Some(size(px(720.), px(540.))),
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            focus: false,
            show: false,
            ..Default::default()
        };
        let initial_page = page.unwrap_or(SettingsPage::General);
        let owned_bridge = bridge.clone();
        let task = cx.open_window(options, move |window, cx| {
            let view =
                cx.new(|cx| window::SettingsView::new(initial_page, owned_bridge.clone(), cx));
            let handle = window.window_handle();
            window.on_window_should_close(cx, {
                let bridge = owned_bridge.clone();
                move |window, _cx| {
                    SETTINGS_VISIBLE.with(|visible| visible.set(false));
                    hide_and_persist(&bridge, window);
                    if handle.downcast::<window::SettingsView>().is_none() {
                        return true;
                    }
                    false
                }
            });
            view
        });
        cx.spawn({
            let bridge = bridge.clone();
            async move |cx| {
                let Ok(handle) = task.await else {
                    SETTINGS_OPENING.with(|opening| opening.set(false));
                    return;
                };
                SETTINGS_WINDOW.with(|slot| *slot.borrow_mut() = Some(handle));
                SETTINGS_OPENING.with(|opening| opening.set(false));
                let visible = SETTINGS_VISIBLE.with(|visible| visible.get());
                let pending_page = SETTINGS_PENDING_PAGE.with(|pending| pending.take());
                let _ = handle.update(cx, |view, window, cx| {
                    let hwnd = crate::window_shell::window_hwnd(window);
                    view.set_hwnd(hwnd);
                    crate::window_shell::apply_titlebar_theme(hwnd);
                    if let Some(page) = pending_page {
                        view.navigate_to(page, cx);
                    }
                    view.mark_shown();
                    // Keep the first frame hidden until settings.get resolves
                    // and the saved DPI-aware placement has been applied.
                    if !visible {
                        crate::window_shell::hide_window(window);
                    }
                    view.load(&bridge, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    });
}

fn hide(bridge: &Bridge, cx: &mut AsyncApp) {
    SETTINGS_VISIBLE.with(|visible| visible.set(false));
    SETTINGS_WINDOW.with(|slot| {
        if let Some(handle) = *slot.borrow() {
            if handle
                .update(cx, |_, window, cx| {
                    hide_and_persist(bridge, window);
                    cx.notify();
                })
                .is_err()
            {
                slot.borrow_mut().take();
                return;
            }
        }
        emit_visibility(bridge, false);
    });
}

pub(crate) fn is_visible() -> bool {
    SETTINGS_VISIBLE.with(|visible| visible.get())
}

pub(crate) fn show_loaded_window(bridge: &Bridge, cx: &mut AsyncApp) {
    SETTINGS_WINDOW.with(|slot| {
        if let Some(handle) = *slot.borrow() {
            if handle
                .update(cx, |view, window, cx| {
                    view.mark_shown();
                    window.bounds_changed(cx);
                    let hwnd = crate::window_shell::window_hwnd(window);
                    crate::window_shell::apply_titlebar_theme(hwnd);
                    let geometry = view.saved_geometry();
                    crate::window_shell::show_window(window);
                    // GPUI applies the creation-time placement on the first
                    // `activate()` task, which would overwrite the persisted
                    // DPI-aware geometry applied while the window was hidden.
                    // Re-apply it on the same foreground executor so the saved
                    // position/size wins instead of the centered default.
                    // Without saved geometry the centered GPUI default stays
                    // authoritative (it is laid out in logical 860x640 client
                    // pixels, unlike `settings_placement(None)` outer bounds).
                    if geometry.is_some() {
                        cx.spawn(async move |_, _| {
                            crate::window_shell::apply_hwnd_geometry(hwnd, geometry);
                        })
                        .detach();
                    }
                    cx.notify();
                })
                .is_ok()
            {
                emit_visibility(bridge, true);
            }
        }
    });
}

fn hide_and_persist(bridge: &Bridge, window: &gpui::Window) {
    let geometry = crate::window_shell::capture_window_geometry(window);
    crate::window_shell::hide_window(window);
    if let Some(geometry) = geometry {
        let unchanged = SETTINGS_LAST_SAVED_GEOMETRY.with(|last| last.get() == Some(geometry));
        if !unchanged {
            SETTINGS_LAST_SAVED_GEOMETRY.with(|last| last.set(Some(geometry)));
            // Fire-and-forget: hiding and the host's main thread never wait
            // for configuration IO. Do not retry on every close/frame.
            let _ = bridge.request("settings.updateWindowGeometry", json!(geometry));
        }
    }
    emit_visibility(bridge, false);
}

fn emit_visibility(bridge: &Bridge, visible: bool) {
    let _ = bridge.emit_event(
        "window.visibility",
        json!({"kind": 2, "windowId": "settings", "visible": visible}),
    );
}

fn page_from_navigation(value: Option<&str>) -> Option<SettingsPage> {
    let value = value?.to_ascii_lowercase();
    Some(if value.contains("clipboard") || value.contains("剪贴板") {
        SettingsPage::Clipboard
    } else if value.contains("search") || value.contains("搜索") {
        SettingsPage::Search
    } else if value.contains("capture") || value.contains("screenshot") || value.contains("截图")
    {
        SettingsPage::Capture
    } else if value.contains("appearance") || value.contains("theme") || value.contains("外观") {
        SettingsPage::Appearance
    } else if value.contains("hotkey") || value.contains("快捷键") {
        SettingsPage::Hotkeys
    } else if value.contains("about") || value.contains("关于") {
        SettingsPage::About
    } else if value.contains("general") || value.contains("常规") {
        SettingsPage::General
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_settings_commands() {
        for name in [
            "settings.show",
            "settings.hide",
            "settings.navigate",
            "appearance.changed",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("clipboard.show"));
    }

    #[test]
    fn advertises_settings_capability() {
        assert_eq!(CAPABILITY, 1 << 2);
    }

    #[test]
    fn appearance_event_applies_global_theme_and_rejects_garbage() {
        let previous = crate::theme::appearance();
        let applied = apply_appearance_event(&json!({
            "appearance": {"theme": "light", "accent": "emerald", "density": "compact"}
        }))
        .expect("object payload applies");
        assert_eq!(applied.theme, crate::theme::ThemeMode::Light);
        assert_eq!(applied.accent, crate::theme::Accent::Emerald);
        assert_eq!(applied.density, crate::theme::Density::Compact);
        assert_eq!(crate::theme::appearance(), applied);
        assert_eq!(crate::theme::palette(), crate::theme::palette_for(applied));

        let flat = apply_appearance_event(&json!({"theme": "dark", "accent": "rose"}))
            .expect("flat payload applies");
        assert_eq!(flat.theme, crate::theme::ThemeMode::Dark);
        assert_eq!(flat.accent, crate::theme::Accent::Rose);
        assert_eq!(flat.density, crate::theme::Density::Comfortable);

        assert!(apply_appearance_event(&json!("light")).is_none());
        assert!(apply_appearance_event(&json!(null)).is_none());
        crate::theme::set_appearance(previous);
    }

    #[test]
    fn navigation_accepts_keys_paths_and_chinese_labels() {
        for (value, expected) in [
            ("general", SettingsPage::General),
            ("/settings/clipboard", SettingsPage::Clipboard),
            ("search", SettingsPage::Search),
            ("/capture", SettingsPage::Capture),
            ("/screenshot", SettingsPage::Capture),
            ("剪贴板", SettingsPage::Clipboard),
            ("搜索", SettingsPage::Search),
            ("截图", SettingsPage::Capture),
            ("常规", SettingsPage::General),
            ("/appearance", SettingsPage::Appearance),
            ("外观", SettingsPage::Appearance),
            ("hotkeys", SettingsPage::Hotkeys),
            ("快捷键", SettingsPage::Hotkeys),
            ("about", SettingsPage::About),
            ("关于", SettingsPage::About),
        ] {
            assert_eq!(page_from_navigation(Some(value)), Some(expected));
        }
        assert_eq!(page_from_navigation(Some("unknown")), None);
        assert_eq!(page_from_navigation(None), None);
    }
}
