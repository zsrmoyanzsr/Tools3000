//! GPUI launcher window.
//!
//! The native host owns indexes and activation. This module owns only the
//! presentation state, GPUI window, and asynchronous bridge requests. GPUI
//! handles are deliberately confined to the UI thread.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    div, fill, img, linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgb, rgba,
    size, AnyElement, App, AsyncApp, Bounds, ClipboardItem, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, EntityInputHandler, FocusHandle, Focusable, FontWeight,
    GlobalElementId, Hsla, Img, InteractiveElement, IntoElement, LayoutId, ObjectFit,
    ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent, ShapedLine, SharedString,
    Styled, StyledImage, TextAlign, TextInputAction, TextInputConfiguration, TextRun,
    UTF16Selection, UnderlineStyle, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use serde_json::{json, Value};

use crate::bridge::{Bridge, HostMessage, HostResponse};
use crate::launcher_model::{
    parse_activation_result, should_hide_after_activation, LauncherActivationResult,
    LauncherCategory, LauncherEmptyHint, LauncherQueryResult, LauncherQueryState, LauncherRow,
};
use crate::theme::{
    colors, layout as geometry,
    typography::{self, font as configured_font},
};
use crate::ui_kit::{self, icons, ScrollbarGeometry};
use crate::window_shell::{hide_window, is_window_visible, show_window, window_hwnd};

/// Capability bit enabled by the launcher UI PR.
pub(crate) const CAPABILITY: u32 = 1 << 0;

const WINDOW_ID: &str = "launcher";
const SHOW_GRACE_PERIOD: Duration = Duration::from_millis(250);
const EMPTY_ROWS: usize = 1;

thread_local! {
    static LAUNCHER_WINDOW: RefCell<Option<WindowHandle<Launcher>>> = const { RefCell::new(None) };
    static LAUNCHER_CREATING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorkArea {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl WorkArea {
    fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
}

fn launcher_height(result_rows: usize) -> f32 {
    let visible = result_rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
    geometry::LAUNCHER_QUERY_HEIGHT
        + visible as f32 * geometry::LAUNCHER_ROW_HEIGHT
        + geometry::LAUNCHER_FOOTER_HEIGHT
        + geometry::LAUNCHER_BOTTOM_GAP
}

fn launcher_scrollbar(first_visible: usize, total_rows: usize) -> Option<ScrollbarGeometry> {
    let viewport_rows = total_rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
    let track_height = viewport_rows as f32 * geometry::LAUNCHER_ROW_HEIGHT;
    ui_kit::vertical_scrollbar(
        track_height,
        track_height,
        total_rows as f32 * geometry::LAUNCHER_ROW_HEIGHT,
        first_visible as f32 * geometry::LAUNCHER_ROW_HEIGHT,
    )
}

fn scrollbar_hit_test(
    position: (f32, f32),
    window_width: f32,
    list_top: f32,
    list_height: f32,
) -> bool {
    position.0 >= window_width - ui_kit::SCROLLBAR_HIT_WIDTH
        && (list_top..=list_top + list_height).contains(&position.1)
}

fn scrollbar_selection(offset: f32) -> usize {
    (offset / geometry::LAUNCHER_ROW_HEIGHT).round() as usize
}

fn launcher_position(work_area: WorkArea, window_width: i32, window_height: i32) -> (i32, i32) {
    let x = work_area.left + (work_area.width() - window_width) / 2;
    let available = work_area.height().saturating_sub(window_height);
    let y = work_area.top + available / 5;
    (x, y)
}

fn launcher_geometry(work_area: WorkArea, dpi: u32, height: f32) -> (i32, i32, i32, i32) {
    let scale = dpi.max(96) as f32 / 96.0;
    let width = (geometry::LAUNCHER_WIDTH * scale).round() as i32;
    let height = (height * scale).round() as i32;
    let (x, y) = launcher_position(work_area, width, height);
    (x, y, width, height)
}

fn query_params(query: &str, category: LauncherCategory) -> Value {
    json!({ "query": query, "category": category.as_str() })
}

fn activation_params(row: &LauncherRow) -> Value {
    // The complete DTO keeps host routing decisions out of the UI module.
    serde_json::to_value(row).unwrap_or_else(|_| json!({ "rowId": row.id }))
}

fn everything_activation_params(query: &str) -> Value {
    json!({ "everything": true, "query": query })
}

fn activation_response_is_current(
    visible: bool,
    current_generation: u64,
    response_generation: u64,
) -> bool {
    visible && current_generation == response_generation
}

fn response_json(response: &HostResponse) -> Option<Value> {
    (response.status == 0).then(|| response.body.clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherQueryError {
    RequestUnavailable,
    HostRejected(i32),
    Disconnected,
    InvalidResponse,
}

impl LauncherQueryError {
    fn message(self) -> &'static str {
        match self {
            Self::RequestUnavailable => "无法连接搜索服务，请重试",
            Self::HostRejected(_) => "搜索服务返回错误，请重试",
            Self::Disconnected => "与搜索服务的连接已断开，请重试",
            Self::InvalidResponse => "搜索服务返回了无法识别的数据，请重试",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherQueryStatus {
    Idle,
    Loading,
    Ready,
    Error(LauncherQueryError),
}

impl LauncherQueryStatus {
    fn is_error(self) -> bool {
        matches!(self, Self::Error(_))
    }
}

fn parse_query_response(
    response: &HostResponse,
) -> Result<LauncherQueryResult, LauncherQueryError> {
    if response.status != 0 {
        return Err(LauncherQueryError::HostRejected(response.status));
    }
    serde_json::from_value(response.body.clone()).map_err(|_| LauncherQueryError::InvalidResponse)
}

fn ime_reserves_key(marked_range: &Option<Range<usize>>, key: &str, control: bool) -> bool {
    marked_range.is_some() && !control && matches!(key, "enter" | "escape")
}

fn selected_text_range(text: &str, selection: Range<usize>, reversed: bool) -> UTF16Selection {
    UTF16Selection {
        range: utf8_to_utf16_range(text, selection),
        reversed,
    }
}

fn input_caret_for_point(
    point_x: f32,
    bounds_left: f32,
    bounds_right: f32,
    scroll_x: f32,
    closest_index: impl FnOnce(f32) -> usize,
) -> Option<usize> {
    if !(bounds_left..=bounds_right).contains(&point_x) {
        return None;
    }
    Some(closest_index(point_x - bounds_left + scroll_x))
}

/// Keep the caret/active selection inside the input viewport without jumping
/// back to the start whenever a short query becomes visible again.
fn input_scroll_offset(
    selection_start: f32,
    selection_end: f32,
    viewport_width: f32,
    line_width: f32,
    current: f32,
) -> f32 {
    const EDGE_PADDING: f32 = 8.0;
    let max_scroll = (line_width - viewport_width).max(0.0);
    if max_scroll <= 0.0 {
        return 0.0;
    }
    let (caret, other) = if selection_start <= selection_end {
        (selection_end, selection_start)
    } else {
        (selection_start, selection_end)
    };
    let low = caret - viewport_width;
    let high = caret - EDGE_PADDING;
    let current = current.clamp(0.0, max_scroll);
    let next = if current < low {
        low.min(max_scroll)
    } else if current > high {
        high.max(0.0)
    } else {
        current
    };
    if selection_start == selection_end {
        next
    } else {
        next.max(other - viewport_width).clamp(0.0, max_scroll)
    }
}

fn input_line_origin_y(viewport_height: f32) -> f32 {
    (viewport_height - typography::LAUNCHER_SEARCH_LINE) / 2.0
}

fn hover_moved_enough(origin: (i32, i32), current: (i32, i32), threshold: (i32, i32)) -> bool {
    (current.0 - origin.0).abs() > threshold.0 || (current.1 - origin.1).abs() > threshold.1
}

fn launcher_icon_glyph(row: &LauncherRow) -> &'static str {
    let kind = format!("{} {}", row.result_type, row.action).to_ascii_lowercase();
    let path = row.path.to_ascii_lowercase();
    if kind.contains("url")
        || kind.contains("bookmark")
        || path.starts_with("http://")
        || path.starts_with("https://")
    {
        icons::GLOBE
    } else if kind.contains("file")
        || kind.contains("folder")
        || kind.contains("directory")
        || kind.contains("path")
    {
        icons::DOCUMENT
    } else {
        icons::APP
    }
}

fn launcher_icon_placeholder(glyph: &'static str) -> AnyElement {
    ui_kit::icon(glyph, 20.0, rgb(colors::MUTED.to_rgb_u32()).into())
}

/// Only hand local image files to GPUI. The host also supplies executable and
/// shortcut paths as `iconPath`; those use an icon-font placeholder because this
/// crate must not execute them or synthesize an icon from their contents.
fn launcher_icon_path(icon_path: &str) -> Option<PathBuf> {
    let path = Path::new(icon_path);
    if !path.is_absolute() {
        return None;
    }

    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        ) {
            return None;
        }
    }

    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !Img::extensions().contains(&extension.as_str()) {
        return None;
    }

    // GPUI owns asynchronous file reading and decoding. This metadata preflight
    // rejects missing paths and non-regular files (including named pipes) before
    // constructing an image element; no canonicalization or file content read is
    // performed on the UI thread.
    path.metadata().ok().filter(|metadata| metadata.is_file())?;
    Some(path.to_path_buf())
}

fn launcher_icon(icon_path: &str, glyph: &'static str) -> AnyElement {
    match launcher_icon_path(icon_path) {
        Some(path) => img(path)
            .size(px(32.0))
            .object_fit(ObjectFit::Contain)
            .with_loading(move || launcher_icon_placeholder(glyph))
            .with_fallback(move || launcher_icon_placeholder(glyph))
            .into_any_element(),
        None => launcher_icon_placeholder(glyph),
    }
}

fn keycap(text: impl Into<SharedString>, selected: bool) -> AnyElement {
    div()
        .h(px(24.0))
        .px(px(8.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(rgba(0xFFFFFF0C))
        .bg(rgb(colors::KEYCAP.to_rgb_u32()))
        .text_size(px(typography::LAUNCHER_BADGE_SIZE))
        .line_height(px(typography::LAUNCHER_BADGE_LINE))
        .text_color(rgb(if selected {
            colors::TEXT.to_rgb_u32()
        } else {
            colors::MUTED.to_rgb_u32()
        }))
        .child(text.into())
        .into_any_element()
}

fn footer_keycap(text: &'static str) -> AnyElement {
    div()
        .h(px(18.0))
        .px(px(6.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .bg(rgb(colors::KEYCAP.to_rgb_u32()))
        .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
        .line_height(px(typography::LAUNCHER_FOOTER_LINE))
        .text_color(rgb(colors::MUTED.to_rgb_u32()))
        .child(text)
        .into_any_element()
}

fn empty_state_glyph(hint: LauncherEmptyHint) -> &'static str {
    match hint {
        LauncherEmptyHint::RecentApps => icons::HISTORY,
        LauncherEmptyHint::TypeFileOrPath => icons::FOLDER,
        LauncherEmptyHint::SearchEverything => icons::SEARCH,
        LauncherEmptyHint::EverythingUnavailable => icons::WARNING,
        LauncherEmptyHint::NoMatches => icons::SEARCH,
    }
}

#[cfg(windows)]
fn hover_threshold() -> (i32, i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};
    (
        unsafe { GetSystemMetrics(SM_CXDRAG) }.max(4),
        unsafe { GetSystemMetrics(SM_CYDRAG) }.max(4),
    )
}

#[cfg(windows)]
fn current_cursor_position() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut cursor = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut cursor) } != 0).then_some((cursor.x, cursor.y))
}

#[cfg(windows)]
fn cursor_monitor() -> Option<(WorkArea, windows_sys::Win32::Graphics::Gdi::HMONITOR)> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        UI::WindowsAndMessaging::GetCursorPos,
    };
    let mut cursor = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return None;
    }
    let monitor = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: Default::default(),
        rcWork: Default::default(),
        dwFlags: 0,
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let work = info.rcWork;
    Some((
        WorkArea {
            left: work.left,
            top: work.top,
            right: work.right,
            bottom: work.bottom,
        },
        monitor,
    ))
}

#[cfg(windows)]
fn cursor_work_area() -> Option<WorkArea> {
    cursor_monitor().map(|(work_area, _)| work_area)
}

#[cfg(windows)]
fn initial_launcher_bounds() -> Bounds<Pixels> {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let height = launcher_height(0);
    let Some((work_area, monitor)) = cursor_monitor() else {
        return Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(geometry::LAUNCHER_WIDTH), px(height)),
        );
    };
    let (mut dpi_x, mut dpi_y) = (96, 96);
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } < 0 {
        dpi_x = 96;
    }
    let scale = dpi_x.max(96) as f32 / 96.0;
    let (x, y, _, _) = launcher_geometry(work_area, dpi_x, height);
    Bounds::new(
        point(px(x as f32 / scale), px(y as f32 / scale)),
        size(px(geometry::LAUNCHER_WIDTH), px(height)),
    )
}

#[cfg(not(windows))]
fn initial_launcher_bounds() -> Bounds<Pixels> {
    Bounds::new(
        point(px(0.0), px(0.0)),
        size(px(geometry::LAUNCHER_WIDTH), px(launcher_height(0))),
    )
}

#[cfg(windows)]
fn resize_launcher_window(window: &mut Window, height: f32, cx: &mut App) {
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
        },
    };
    let Some(work_area) = cursor_work_area() else {
        return;
    };
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd as HWND) }.max(96);
    let (x, y, width, height) = launcher_geometry(work_area, dpi, height);
    // Apply size and position atomically. Calling Window::resize first can
    // race the platform's asynchronous resize and restore stale placement.
    unsafe {
        SetWindowPos(
            hwnd as HWND,
            -1_isize as HWND,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
    // `SetWindowPos` runs while the App is already borrowed inside a window
    // update, so GPUI's resize callback cannot re-enter `App` to refresh the
    // viewport. Sync it explicitly; otherwise the root keeps laying out at the
    // previous height and clips the newly revealed result rows.
    window.bounds_changed(cx);
}

#[cfg(not(windows))]
fn resize_launcher_window(window: &mut Window, height: f32, _cx: &mut App) {
    window.resize(size(px(geometry::LAUNCHER_WIDTH), px(height)));
}

#[cfg(not(windows))]
fn hover_threshold() -> (i32, i32) {
    (4, 4)
}

#[cfg(not(windows))]
fn current_cursor_position() -> Option<(i32, i32)> {
    None
}

struct Launcher {
    bridge: Bridge,
    focus_handle: FocusHandle,
    query_state: LauncherQueryState,
    visible: bool,
    hide_on_blur: bool,
    shown_at: Instant,
    hover_origin: Option<(i32, i32)>,
    hover_enabled: bool,
    selection: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    undo_stack: Vec<InputUndo>,
    input_drag_anchor: Option<usize>,
    last_input_bounds: Option<Bounds<Pixels>>,
    last_input_layout: Option<ShapedLine>,
    input_scroll_x: f32,
    query_status: LauncherQueryStatus,
    request_generation: u64,
    visibility_generation: u64,
    show_generation: u64,
    results_generation: u64,
    hovered_row: Option<usize>,
    scrollbar_hovered: bool,
    scrollbar_drag: Option<f32>,
    latest_request_id: Option<u64>,
    _activation_subscription: Option<gpui::Subscription>,
}

#[derive(Clone)]
struct InputUndo {
    query: String,
    selection: Range<usize>,
    selection_reversed: bool,
}

impl Launcher {
    fn new(bridge: Bridge, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let subscription = cx.observe_window_activation(window, |view, window, cx| {
            view.on_activation_changed(window, cx);
        });
        Self {
            bridge,
            focus_handle,
            query_state: LauncherQueryState::new(),
            visible: false,
            hide_on_blur: true,
            shown_at: Instant::now(),
            hover_origin: current_cursor_position(),
            hover_enabled: false,
            selection: 0..0,
            selection_reversed: false,
            marked_range: None,
            undo_stack: Vec::new(),
            input_drag_anchor: None,
            last_input_bounds: None,
            last_input_layout: None,
            input_scroll_x: 0.0,
            query_status: LauncherQueryStatus::Idle,
            request_generation: 0,
            visibility_generation: 0,
            show_generation: 0,
            results_generation: 0,
            hovered_row: None,
            scrollbar_hovered: false,
            scrollbar_drag: None,
            latest_request_id: None,
            _activation_subscription: Some(subscription),
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visibility_generation = self.visibility_generation.wrapping_add(1);
        self.show_generation = self.show_generation.wrapping_add(1);
        let visibility_generation = self.visibility_generation;
        self.request_generation = self.request_generation.wrapping_add(1);
        self.query_state = LauncherQueryState::new();
        self.selection = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.undo_stack.clear();
        self.input_drag_anchor = None;
        self.input_scroll_x = 0.0;
        self.query_status = LauncherQueryStatus::Loading;
        self.latest_request_id = None;
        self.last_input_bounds = None;
        self.last_input_layout = None;
        self.visible = true;
        self.shown_at = Instant::now();
        self.hide_on_blur = true;
        self.reset_hover_gate();
        self.sync_window_height(window, cx);
        show_window(window);
        window.focus(&self.focus_handle, cx);
        window.defer(cx, |window, cx| {
            // Re-apply geometry before the next paint in case activation consumed
            // GPUI's stored initial placement.
            let height = f32::from(window.window_bounds().get_bounds().size.height);
            resize_launcher_window(window, height, cx);
        });
        if let Some(window_handle) = LAUNCHER_WINDOW.with(|slot| *slot.borrow()) {
            cx.spawn(async move |_, cx| {
                // Win32 may apply the creation bounds during activation. Apply
                // the cursor-monitor geometry again after that placement settles.
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let _ = window_handle.update(cx, |view, window, cx| {
                    if view.visible && view.visibility_generation == visibility_generation {
                        resize_launcher_window(
                            window,
                            launcher_height(view.query_state.list().rows().len()),
                            cx,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        let _ = self.bridge.emit_event(
            "window.visibility",
            json!({ "kind": 0, "windowId": WINDOW_ID, "visible": true }),
        );
        self.load_settings(cx);
        if let Some(window_handle) = LAUNCHER_WINDOW.with(|slot| *slot.borrow()) {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(SHOW_GRACE_PERIOD).await;
                let _ = window_handle.update(cx, |view, window, cx| {
                    if view.visible
                        && view.hide_on_blur
                        && !window.is_window_active()
                        && view.shown_at.elapsed() >= SHOW_GRACE_PERIOD
                    {
                        view.hide(window, cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_visible = self.visible || is_window_visible(window);
        self.visible = false;
        self.visibility_generation = self.visibility_generation.wrapping_add(1);
        self.request_generation = self.request_generation.wrapping_add(1);
        self.latest_request_id = None;
        self.marked_range = None;
        self.query_status = LauncherQueryStatus::Idle;
        hide_window(window);
        if was_visible {
            let _ = self.bridge.emit_event(
                "window.visibility",
                json!({ "kind": 0, "windowId": WINDOW_ID, "visible": false }),
            );
        }
        cx.notify();
    }

    fn on_activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.visible
            && self.hide_on_blur
            && !window.is_window_active()
            && self.shown_at.elapsed() >= SHOW_GRACE_PERIOD
        {
            self.hide(window, cx);
        }
    }

    fn reset_hover_gate(&mut self) {
        self.hover_origin = current_cursor_position();
        self.hover_enabled = false;
        self.hovered_row = None;
        self.scrollbar_hovered = false;
        self.scrollbar_drag = None;
    }

    fn hover_allowed(&mut self) -> bool {
        if self.hover_enabled {
            return true;
        }
        let Some(origin) = self.hover_origin else {
            return true;
        };
        let Some(current) = current_cursor_position() else {
            return false;
        };
        let (threshold_x, threshold_y) = hover_threshold();
        if hover_moved_enough(origin, current, (threshold_x, threshold_y)) {
            self.hover_enabled = true;
            true
        } else {
            false
        }
    }

    fn sync_window_height(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = if self.query_status.is_error() {
            0
        } else {
            self.query_state.list().rows().len()
        };
        let visible_rows = rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
        self.query_state.list_mut().set_visible_rows(visible_rows);
        resize_launcher_window(window, launcher_height(rows), cx);
    }

    fn load_settings(&mut self, cx: &mut Context<Self>) {
        let generation = self.request_generation;
        let Ok((_, receiver)) = self.bridge.request("search.getSettings", json!({})) else {
            self.start_query(cx);
            return;
        };
        cx.spawn(async move |handle, cx| {
            let response = receiver.recv().await.ok();
            {
                let _ = handle.update(cx, |view, cx| {
                    if !view.visible || view.request_generation != generation {
                        return;
                    }
                    if let Some(body) = response.as_ref().and_then(response_json) {
                        if let Some(category) = body.get("defaultCategory").and_then(Value::as_str)
                        {
                            if let Some(category) = LauncherCategory::parse(category) {
                                view.query_state.set_category(category);
                            }
                        }
                        if let Some(hide_on_blur) = body.get("hideOnBlur").and_then(Value::as_bool)
                        {
                            view.hide_on_blur = hide_on_blur;
                        }
                    }
                    view.start_query(cx);
                });
            }
        })
        .detach();
    }

    fn start_query(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let query = self.query_state.query().to_owned();
        let category = self.query_state.category();
        self.start_query_with(cx, &query, category);
    }

    fn start_query_with(
        &mut self,
        cx: &mut Context<Self>,
        query: &str,
        category: LauncherCategory,
    ) {
        if !self.visible {
            return;
        }
        self.request_generation = self.request_generation.wrapping_add(1);
        let generation = self.request_generation;
        self.latest_request_id = None;
        self.query_status = LauncherQueryStatus::Loading;
        self.reset_hover_gate();
        let Ok((request_id, receiver)) = self
            .bridge
            .request("launcher.query", query_params(query, category))
        else {
            self.query_status = LauncherQueryStatus::Error(LauncherQueryError::RequestUnavailable);
            cx.notify();
            return;
        };
        self.latest_request_id = Some(request_id);
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let result = match receiver.recv().await {
                Ok(response) => parse_query_response(&response),
                Err(_) => Err(LauncherQueryError::Disconnected),
            };
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, window, cx| {
                if !view.visible || view.request_generation != generation {
                    return;
                }
                view.latest_request_id = None;
                match result {
                    Ok(result) => view.apply_result(result, window, cx),
                    Err(error) => view.apply_query_error(error, window, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_host_results(&mut self, params: Value, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if let Some(request_id) = params.get("requestId").and_then(Value::as_u64) {
            if self.latest_request_id != Some(request_id) {
                return;
            }
        }
        self.latest_request_id = None;
        match serde_json::from_value::<LauncherQueryResult>(params) {
            Ok(result) => self.apply_result(result, window, cx),
            Err(_) => self.apply_query_error(LauncherQueryError::InvalidResponse, window, cx),
        }
    }

    fn apply_query_error(
        &mut self,
        error: LauncherQueryError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query_status = LauncherQueryStatus::Error(error);
        self.sync_window_height(window, cx);
        self.reset_hover_gate();
        cx.notify();
    }

    fn apply_result(
        &mut self,
        result: LauncherQueryResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query_state.apply_result(result);
        self.results_generation = self.results_generation.wrapping_add(1);
        self.query_status = LauncherQueryStatus::Ready;
        self.sync_window_height(window, cx);
        self.reset_hover_gate();
        cx.notify();
    }

    fn request_activation(&mut self, params: Value, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let visibility_generation = self.visibility_generation;
        let Ok((_, receiver)) = self.bridge.request("launcher.activate", params) else {
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            if let Ok(response) = receiver.recv().await {
                let Some(window_handle) = window_handle else {
                    return;
                };
                let _ = window_handle.update(cx, |view, window, cx| {
                    if !activation_response_is_current(
                        view.visible,
                        view.visibility_generation,
                        visibility_generation,
                    ) {
                        return;
                    }
                    if let Some(body) = response_json(&response) {
                        if let Ok(result) = serde_json::from_value::<LauncherActivationResult>(body)
                        {
                            if should_hide_after_activation(&result) {
                                view.hide(window, cx);
                            }
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn activate_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.query_status.is_error() {
            return;
        }
        let Some(row) = self.query_state.list().rows().get(index).cloned() else {
            return;
        };
        self.request_activation(activation_params(&row), cx);
    }

    fn activate_everything(&mut self, cx: &mut Context<Self>) {
        let query = self.query_state.query().to_owned();
        self.request_activation(everything_activation_params(&query), cx);
    }

    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.query_state.list().selected() {
            self.activate_index(selected, cx);
        }
    }

    fn move_selection(&mut self, action: SelectionAction, cx: &mut Context<Self>) {
        match action {
            SelectionAction::Up => self.query_state.list_mut().move_up(),
            SelectionAction::Down => self.query_state.list_mut().move_down(),
            SelectionAction::PageUp => self.query_state.list_mut().page_up(),
            SelectionAction::PageDown => self.query_state.list_mut().page_down(),
            SelectionAction::Home => self.query_state.list_mut().home(),
            SelectionAction::End => self.query_state.list_mut().end(),
        }
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // GPUI reports positive deltas when the wheel is rolled up. This list
        // uses positive step counts for moving toward later rows, so flip it.
        let lines = -match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y / px(geometry::LAUNCHER_ROW_HEIGHT),
        };
        let steps = if lines.abs() < 0.5 {
            if lines == 0.0 {
                0
            } else if lines > 0.0 {
                1
            } else {
                -1
            }
        } else {
            lines.round() as isize
        };
        for _ in 0..steps.unsigned_abs() {
            if steps > 0 {
                self.query_state.list_mut().move_down();
            } else {
                self.query_state.list_mut().move_up();
            }
        }
        cx.notify();
    }

    fn list_geometry(&self) -> (f32, f32) {
        let rows = if self.query_status.is_error() {
            EMPTY_ROWS
        } else {
            self.query_state.list().rows().len()
        };
        let visible_rows = rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
        (
            geometry::LAUNCHER_QUERY_HEIGHT,
            visible_rows as f32 * geometry::LAUNCHER_ROW_HEIGHT,
        )
    }

    fn scrollbar_geometry(&self) -> Option<ScrollbarGeometry> {
        launcher_scrollbar(
            self.query_state.list().scroll_offset(),
            self.query_state.list().rows().len(),
        )
    }

    fn begin_scrollbar_drag(
        &mut self,
        position: (f32, f32),
        window_width: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let (list_top, list_height) = self.list_geometry();
        let Some(geometry) = self.scrollbar_geometry() else {
            return false;
        };
        if !scrollbar_hit_test(position, window_width, list_top, list_height) {
            return false;
        }
        let local_y = position.1 - list_top;
        self.scrollbar_drag =
            Some((local_y - geometry.thumb_top).clamp(0.0, geometry.thumb_height));
        self.hovered_row = None;
        self.scrollbar_hovered = true;
        self.update_scrollbar_drag(position.1, list_top);
        cx.notify();
        true
    }

    fn update_scrollbar_drag(&mut self, pointer_y: f32, list_top: f32) {
        let (_, list_height) = self.list_geometry();
        let Some(geometry) = self.scrollbar_geometry() else {
            self.scrollbar_drag = None;
            return;
        };
        let Some(grab_offset) = self.scrollbar_drag else {
            return;
        };
        let offset = ui_kit::scrollbar_drag_offset(
            pointer_y - list_top,
            grab_offset,
            list_height,
            geometry.thumb_height,
            geometry.max_scroll,
        );
        let selection =
            scrollbar_selection(offset).min(self.query_state.list().rows().len().saturating_sub(1));
        self.query_state.list_mut().select(selection);
    }

    fn replace_utf8_range(&mut self, range: Range<usize>, text: &str) {
        let range = normalized_range(&self.query_state.query(), range);
        let mut next = self.query_state.query().to_owned();
        next.replace_range(range.clone(), text);
        let caret = range.start + text.len();
        self.query_state.set_query(next);
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
    }

    fn record_undo(&mut self) {
        self.undo_stack.push(InputUndo {
            query: self.query_state.query().to_owned(),
            selection: self.selection.clone(),
            selection_reversed: self.selection_reversed,
        });
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
    }

    fn undo_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            return false;
        };
        self.query_state.set_query(entry.query);
        self.selection = normalized_range(self.query_state.query(), entry.selection);
        self.selection_reversed = entry.selection_reversed;
        self.marked_range = None;
        self.start_query(cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
        true
    }

    fn ordered_selection(&self) -> (usize, usize) {
        let len = self.query_state.query().len();
        let start = self.selection.start.min(len);
        let end = self.selection.end.min(len);
        if start <= end {
            (start, end)
        } else {
            (end, start)
        }
    }

    fn selection_caret(&self) -> usize {
        let (start, end) = self.ordered_selection();
        if start == end {
            start
        } else if self.selection_reversed {
            start
        } else {
            end
        }
    }

    fn move_input_caret(
        &mut self,
        target: usize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.query_state.query().to_owned();
        let len = text.len();
        let target = normalized_range(&text, target.min(len)..target.min(len)).start;
        if extend {
            let (start, end) = self.ordered_selection();
            let anchor = if start == end {
                start
            } else if self.selection_reversed {
                end
            } else {
                start
            };
            self.selection = target.min(anchor)..target.max(anchor);
            self.selection_reversed = target < anchor;
        } else {
            self.selection = target..target;
            self.selection_reversed = false;
        }
        self.marked_range = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn handle_input_key(
        &mut self,
        key: &str,
        control: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.marked_range.is_some() && !control {
            return false;
        }
        let text = self.query_state.query().to_owned();
        let len = text.len();
        let (start, end) = self.ordered_selection();
        match key {
            "left" | "right" => {
                let from = if start == end {
                    start
                } else if shift {
                    self.selection_caret()
                } else if key == "left" {
                    start
                } else {
                    end
                };
                let target = if key == "left" {
                    if control {
                        word_left(&text, from)
                    } else {
                        previous_char_boundary(&text, from)
                    }
                } else if control {
                    word_right(&text, from)
                } else {
                    next_char_boundary(&text, from)
                };
                self.move_input_caret(target, shift, window, cx);
                true
            }
            "home" | "end" => {
                // Unmodified Home/End remain list navigation; Ctrl/Shift
                // preserve text caret/selection behavior from the native UI.
                if !control && !shift {
                    return false;
                }
                let target = if key == "home" { 0 } else { len };
                self.move_input_caret(target, shift, window, cx);
                true
            }
            "backspace" | "delete" => {
                let range = if start != end {
                    start..end
                } else if key == "backspace" {
                    let from = if control {
                        word_left(&text, start)
                    } else {
                        previous_char_boundary(&text, start)
                    };
                    from..start
                } else {
                    let to = if control {
                        word_right(&text, end)
                    } else {
                        next_char_boundary(&text, end)
                    };
                    end..to
                };
                if !range.is_empty() {
                    self.record_undo();
                    self.replace_utf8_range(range.clone(), "");
                    self.selection = range.start..range.start;
                    self.selection_reversed = false;
                    self.start_query(cx);
                    window.notify_text_input_changed(&self.focus_handle);
                    window.notify_text_selection_changed(&self.focus_handle);
                    cx.notify();
                }
                true
            }
            "a" if control => {
                self.selection = 0..len;
                self.selection_reversed = false;
                self.marked_range = None;
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "c" if control => {
                if start != end {
                    cx.write_to_clipboard(ClipboardItem::new_string(text[start..end].to_owned()));
                }
                true
            }
            "x" if control => {
                if start != end {
                    cx.write_to_clipboard(ClipboardItem::new_string(text[start..end].to_owned()));
                    self.record_undo();
                    self.replace_utf8_range(start..end, "");
                    self.selection = start..start;
                    self.selection_reversed = false;
                    self.start_query(cx);
                    window.notify_text_input_changed(&self.focus_handle);
                    window.notify_text_selection_changed(&self.focus_handle);
                    cx.notify();
                }
                true
            }
            "v" if control => {
                if let Some(pasted) = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .map(|text| text.replace(['\r', '\n'], " "))
                {
                    if !pasted.is_empty() {
                        self.record_undo();
                        self.replace_utf8_range(start..end, &pasted);
                        self.start_query(cx);
                        window.notify_text_input_changed(&self.focus_handle);
                        window.notify_text_selection_changed(&self.focus_handle);
                        cx.notify();
                    }
                }
                true
            }
            "z" if control && !shift => {
                self.undo_input(window, cx);
                true
            }
            _ => false,
        }
    }

    fn input_index_for_point(&self, point: Point<Pixels>) -> Option<usize> {
        let bounds = self.last_input_bounds?;
        let line = self.last_input_layout.as_ref()?;
        let local_x =
            (point.x - bounds.left() + px(self.input_scroll_x)).clamp(px(0.0), line.width());
        let index = line.closest_index_for_x(local_x);
        Some(utf8_to_utf16_offset(self.query_state.query(), index))
    }

    fn replace_input_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.query_state.query().to_owned();
        let range = normalized_range(
            &before,
            input_replacement_range(
                &before,
                self.selection.clone(),
                self.marked_range.clone(),
                range,
            ),
        );
        let mut next = before.clone();
        next.replace_range(range.clone(), text);
        if next != before {
            self.record_undo();
        }
        self.replace_utf8_range(range, text);
        self.start_query(cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn input_text(&self) -> SharedString {
        if self.query_state.query().is_empty() {
            "搜索应用、书签、命令或文件".into()
        } else {
            self.query_state.query().to_owned().into()
        }
    }
}

#[derive(Clone, Copy)]
enum SelectionAction {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

fn selection_action(key: &str) -> Option<SelectionAction> {
    match key {
        "up" => Some(SelectionAction::Up),
        "down" => Some(SelectionAction::Down),
        "pageup" => Some(SelectionAction::PageUp),
        "pagedown" => Some(SelectionAction::PageDown),
        "home" => Some(SelectionAction::Home),
        "end" => Some(SelectionAction::End),
        _ => None,
    }
}

fn normalized_range(text: &str, range: Range<usize>) -> Range<usize> {
    let start = range.start.min(text.len());
    let end = range.end.clamp(start, text.len());
    let mut start = start;
    let mut end = end;
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    start..end
}

fn is_word_char(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn previous_char_boundary(text: &str, index: usize) -> usize {
    let index = floor_char_boundary(text, index);
    text[..index]
        .char_indices()
        .next_back()
        .map(|(offset, _)| offset)
        .unwrap_or(0)
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    let index = floor_char_boundary(text, index);
    text[index..]
        .char_indices()
        .nth(1)
        .map(|(offset, _)| index + offset)
        .unwrap_or(text.len())
}

fn word_left(text: &str, index: usize) -> usize {
    let mut position = floor_char_boundary(text, index);
    while position > 0 {
        let previous = previous_char_boundary(text, position);
        let ch = text[previous..position].chars().next().unwrap_or('\0');
        if is_word_char(ch) {
            break;
        }
        position = previous;
    }
    while position > 0 {
        let previous = previous_char_boundary(text, position);
        let ch = text[previous..position].chars().next().unwrap_or('\0');
        if !is_word_char(ch) {
            break;
        }
        position = previous;
    }
    position
}

fn word_right(text: &str, index: usize) -> usize {
    let mut position = floor_char_boundary(text, index);
    while position < text.len() {
        let next = next_char_boundary(text, position);
        let ch = text[position..next].chars().next().unwrap_or('\0');
        if is_word_char(ch) {
            break;
        }
        position = next;
    }
    while position < text.len() {
        let next = next_char_boundary(text, position);
        let ch = text[position..next].chars().next().unwrap_or('\0');
        if !is_word_char(ch) {
            break;
        }
        position = next;
    }
    position
}

fn word_range_at(text: &str, index: usize) -> Option<Range<usize>> {
    if text.is_empty() {
        return None;
    }
    let index = floor_char_boundary(text, index);
    let start = if index == text.len() {
        previous_char_boundary(text, index)
    } else {
        index
    };
    let next = next_char_boundary(text, start);
    let ch = text[start..next].chars().next()?;
    if !is_word_char(ch) {
        return Some(start..next);
    }
    let mut left = start;
    while left > 0 {
        let previous = previous_char_boundary(text, left);
        let candidate = text[previous..left].chars().next().unwrap_or('\0');
        if !is_word_char(candidate) {
            break;
        }
        left = previous;
    }
    let mut right = next;
    while right < text.len() {
        let following = next_char_boundary(text, right);
        let candidate = text[right..following].chars().next().unwrap_or('\0');
        if !is_word_char(candidate) {
            break;
        }
        right = following;
    }
    Some(left..right)
}

fn utf8_to_utf16_offset(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].encode_utf16().count()
}

fn utf16_to_utf8_offset(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (index, ch) in text.char_indices() {
        if utf16 >= offset {
            return index;
        }
        utf16 += ch.len_utf16();
    }
    text.len()
}

fn utf8_to_utf16_range(text: &str, range: Range<usize>) -> Range<usize> {
    let range = normalized_range(text, range);
    utf8_to_utf16_offset(text, range.start)..utf8_to_utf16_offset(text, range.end)
}

fn utf16_to_utf8_range(text: &str, range: Range<usize>) -> Range<usize> {
    utf16_to_utf8_offset(text, range.start)..utf16_to_utf8_offset(text, range.end)
}

fn utf16_selection_to_utf8(text: &str, range: Range<usize>) -> (Range<usize>, bool) {
    let reversed = range.start > range.end;
    let ordered = if reversed {
        range.end..range.start
    } else {
        range
    };
    (utf16_to_utf8_range(text, ordered), reversed)
}

fn input_replacement_range(
    text: &str,
    selection: Range<usize>,
    marked_range: Option<Range<usize>>,
    requested: Option<Range<usize>>,
) -> Range<usize> {
    requested
        .map(|range| utf16_to_utf8_range(text, range))
        .or(marked_range)
        .unwrap_or(selection)
}

fn composition_selection(
    text: &str,
    insertion_start: usize,
    inserted_text: &str,
    selected: Range<usize>,
) -> Range<usize> {
    let insertion_start_utf16 = utf8_to_utf16_offset(text, insertion_start);
    let inserted_length = inserted_text.encode_utf16().count();
    utf16_to_utf8_range(
        text,
        insertion_start_utf16 + selected.start.min(inserted_length)
            ..insertion_start_utf16 + selected.end.min(inserted_length),
    )
}

impl Focusable for Launcher {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for Launcher {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.query_state.query();
        let range = normalized_range(text, utf16_to_utf8_range(text, range));
        *adjusted_range = Some(utf8_to_utf16_range(text, range.clone()));
        Some(text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(selected_text_range(
            self.query_state.query(),
            self.selection.clone(),
            self.selection_reversed,
        ))
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| utf8_to_utf16_range(self.query_state.query(), range.clone()))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.focus_handle);
            self.start_query(cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_input_range(range, text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Windows sends a composition-relative caret range and no replacement
        // range on updates. Replace the whole active mark, then translate the
        // caret back to an absolute document range.
        let before = self.query_state.query().to_owned();
        let range = normalized_range(
            &before,
            input_replacement_range(
                &before,
                self.selection.clone(),
                self.marked_range.clone(),
                range,
            ),
        );
        if self.marked_range.is_none() {
            let mut next = before.clone();
            next.replace_range(range.clone(), new_text);
            if next != before {
                self.record_undo();
            }
        }
        self.replace_utf8_range(range.clone(), new_text);
        let mark_end = range.start + new_text.len();
        self.marked_range = (!new_text.is_empty()).then(|| range.start..mark_end);
        self.selection = new_selected_range
            .map(|selected| {
                composition_selection(self.query_state.query(), range.start, new_text, selected)
            })
            .unwrap_or_else(|| range.start..mark_end);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_input_layout.as_ref()?;
        let start = utf16_to_utf8_offset(self.query_state.query(), range_utf16.start);
        let end = utf16_to_utf8_offset(self.query_state.query(), range_utf16.end);
        Some(Bounds::from_corners(
            point(
                element_bounds.left() + line.x_for_index(start) - px(self.input_scroll_x),
                element_bounds.top()
                    + px(input_line_origin_y(f32::from(element_bounds.size.height))),
            ),
            point(
                element_bounds.left() + line.x_for_index(end) - px(self.input_scroll_x),
                element_bounds.top()
                    + px(input_line_origin_y(f32::from(element_bounds.size.height))
                        + typography::LAUNCHER_SEARCH_LINE),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.last_input_bounds?;
        let line = self.last_input_layout.as_ref()?;
        if !bounds.contains(&point) {
            return None;
        }
        let index = input_caret_for_point(
            f32::from(point.x),
            f32::from(bounds.left()),
            f32::from(bounds.right()),
            self.input_scroll_x,
            |x| line.closest_index_for_x(px(x)),
        )?;
        Some(utf8_to_utf16_offset(self.query_state.query(), index))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        (self.selection, self.selection_reversed) =
            utf16_selection_to_utf8(self.query_state.query(), range_utf16);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(utf8_to_utf16_offset(
            self.query_state.query(),
            self.query_state.query().len(),
        ))
    }

    fn text_input_editable_range(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let length = utf8_to_utf16_offset(self.query_state.query(), self.query_state.query().len());
        Some(0..length)
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration {
            input_action: TextInputAction::Search,
            ..Default::default()
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.replace_text_in_range(None, &text.replace(['\r', '\n'], " "), window, cx);
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (glass_top, glass_bottom) = crate::theme::glass_gradient();
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font(configured_font(FontWeight::NORMAL))
            .text_color(rgb(colors::TEXT.to_rgb_u32()))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(glass_top.to_rgb_u32()), 0.0),
                linear_color_stop(rgb(glass_bottom.to_rgb_u32()), 1.0),
            ))
            .rounded(px(geometry::RADIUS_MEDIUM))
            .border_1()
            .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .track_focus(&self.focus_handle(cx))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let modifiers = event.keystroke.modifiers;
                if ime_reserves_key(&view.marked_range, key, modifiers.control) {
                    return;
                }
                if view.marked_range.is_some() && !modifiers.control {
                    return;
                }
                if key == "escape" {
                    view.hide(window, cx);
                    return;
                }
                if modifiers.control && key == "enter" {
                    view.activate_everything(cx);
                    return;
                }
                if modifiers.alt {
                    if let Some(digit) = key.chars().next().and_then(|ch| ch.to_digit(10)) {
                        if (1..=9).contains(&digit) {
                            let index =
                                view.query_state.list().scroll_offset() + digit as usize - 1;
                            view.activate_index(index, cx);
                            return;
                        }
                    }
                }
                if key == "enter" && !modifiers.control && !modifiers.alt {
                    view.activate_selected(cx);
                    return;
                }
                if view.handle_input_key(key, modifiers.control, modifiers.shift, window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if let Some(action) = selection_action(key) {
                    view.move_selection(action, cx);
                }
            }))
            .on_scroll(cx.listener(Launcher::scroll))
            .on_mouse_move(
                cx.listener(|view, event: &gpui::MouseMoveEvent, window, cx| {
                    if let Some(anchor) = view.input_drag_anchor {
                        if let Some(index_utf16) = view.input_index_for_point(event.position) {
                            let index = utf16_to_utf8_offset(view.query_state.query(), index_utf16);
                            view.selection = anchor.min(index)..anchor.max(index);
                            view.selection_reversed = index < anchor;
                            view.marked_range = None;
                            window.notify_text_selection_changed(&view.focus_handle);
                            cx.notify();
                        }
                        return;
                    }
                    if view.scrollbar_drag.is_some() {
                        return;
                    }
                    let (list_top, list_height) = view.list_geometry();
                    let position = (f32::from(event.position.x), f32::from(event.position.y));
                    let in_list = (list_top..=list_top + list_height).contains(&position.1);
                    let over_scrollbar = in_list
                        && view.scrollbar_geometry().is_some()
                        && scrollbar_hit_test(
                            position,
                            geometry::LAUNCHER_WIDTH,
                            list_top,
                            list_height,
                        );
                    let scrollbar_hovered = over_scrollbar && view.hover_allowed();
                    if view.scrollbar_hovered != scrollbar_hovered {
                        view.scrollbar_hovered = scrollbar_hovered;
                        cx.notify();
                    }
                    if scrollbar_hovered {
                        view.hovered_row = None;
                    }
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    view.input_drag_anchor = None;
                    if view.scrollbar_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .h(px(geometry::LAUNCHER_QUERY_HEIGHT))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(20.0))
                    .gap(px(geometry::SPACE_MD))
                    .border_b_1()
                    .border_color(rgba(0xFFFFFF12))
                    .bg(rgba(0xFFFFFF05))
                    .cursor(CursorStyle::IBeam)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                            window.focus(&view.focus_handle, cx);
                            if let Some(index_utf16) =
                                view.character_index_for_point(event.position, window, cx)
                            {
                                let index =
                                    utf16_to_utf8_offset(view.query_state.query(), index_utf16);
                                if event.click_count >= 2 {
                                    if let Some(range) =
                                        word_range_at(view.query_state.query(), index)
                                    {
                                        view.selection = range;
                                        view.selection_reversed = false;
                                    }
                                    view.input_drag_anchor = None;
                                } else {
                                    view.selection = index..index;
                                    view.selection_reversed = false;
                                    view.input_drag_anchor = Some(index);
                                }
                                view.marked_range = None;
                                window.notify_text_selection_changed(&view.focus_handle);
                            }
                            cx.notify();
                        }),
                    )
                    .child(ui_kit::icon(
                        icons::SEARCH,
                        18.0,
                        rgb(colors::MUTED.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(LauncherInputElement {
                                entity: cx.weak_entity(),
                            }),
                    ),
            );

        let rows = self.query_state.list().visible_slice();
        if let LauncherQueryStatus::Error(error) = self.query_status {
            root = root.child(
                div()
                    .flex_1()
                    .px(px(geometry::SPACE_LG))
                    .py(px(geometry::SPACE_XS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(440.0))
                            .px(px(geometry::SPACE_LG))
                            .py(px(geometry::SPACE_SM))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(geometry::SPACE_MD))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
                            .bg(rgb(colors::CARD.to_rgb_u32()))
                            .child(ui_kit::icon(
                                icons::WARNING,
                                22.0,
                                rgb(colors::WARNING.to_rgb_u32()).into(),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                                    .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                                    .text_color(rgb(colors::TEXT.to_rgb_u32()))
                                    .child(error.message()),
                            )
                            .child(
                                div()
                                    .id("launcher-query-retry")
                                    .h(px(32.0))
                                    .px(px(geometry::SPACE_LG))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.0))
                                    .bg(rgb(colors::ACCENT_SOFT.to_rgb_u32()))
                                    .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                                    .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                                    .text_color(rgb(colors::ACCENT_TEXT.to_rgb_u32()))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|style| style.bg(rgba(0x0A84FF33)))
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        window.focus(&view.focus_handle, cx);
                                        view.start_query(cx);
                                        view.sync_window_height(window, cx);
                                    }))
                                    .child("重试"),
                            ),
                    ),
            );
        } else if rows.is_empty() && self.query_status == LauncherQueryStatus::Loading {
            root = root.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(geometry::SPACE_MD))
                    .text_size(px(typography::LAUNCHER_EMPTY_SIZE))
                    .line_height(px(typography::LAUNCHER_EMPTY_LINE))
                    .text_color(rgb(colors::MUTED.to_rgb_u32()))
                    .child(ui_kit::spinner(22.0))
                    .child("正在搜索…"),
            );
        } else if rows.is_empty() {
            let hint = self
                .query_state
                .empty_hint()
                .unwrap_or(LauncherEmptyHint::RecentApps);
            let message = match hint {
                LauncherEmptyHint::RecentApps => "最近打开",
                LauncherEmptyHint::TypeFileOrPath => {
                    "输入文件或路径，按 Enter 在 Everything 中搜索"
                }
                LauncherEmptyHint::SearchEverything => "按 Enter 在 Everything 中搜索",
                LauncherEmptyHint::EverythingUnavailable => "未找到 Everything",
                LauncherEmptyHint::NoMatches => "没有匹配的结果",
            };
            root = root.child(
                div()
                    .flex_1()
                    .px(px(geometry::SPACE_XL))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(geometry::SPACE_MD))
                    .text_size(px(typography::LAUNCHER_EMPTY_SIZE))
                    .line_height(px(typography::LAUNCHER_EMPTY_LINE))
                    .text_center()
                    .text_color(rgb(colors::MUTED.to_rgb_u32()))
                    .child(ui_kit::icon(
                        empty_state_glyph(hint),
                        30.0,
                        rgb(colors::MUTED.to_rgb_u32()).into(),
                    ))
                    .child(message),
            );
        } else {
            let scroll_offset = self.query_state.list().scroll_offset();
            let selected = self.query_state.list().selected();
            let results_generation = self.results_generation;
            let mut list = div()
                .id("launcher-results")
                .relative()
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
                        if view.hover_allowed()
                            && view.begin_scrollbar_drag(
                                (f32::from(event.position.x), f32::from(event.position.y)),
                                geometry::LAUNCHER_WIDTH,
                                cx,
                            )
                        {
                            cx.stop_propagation();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|view, event: &gpui::MouseMoveEvent, _, cx| {
                    if view.scrollbar_drag.is_some() {
                        let (list_top, _) = view.list_geometry();
                        view.update_scrollbar_drag(f32::from(event.position.y), list_top);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|view, _, _, cx| {
                        if view.scrollbar_drag.take().is_some() {
                            cx.notify();
                        }
                    }),
                );
            for (visible_index, row) in rows.iter().enumerate() {
                let absolute_index = scroll_offset + visible_index;
                let is_selected = selected == Some(absolute_index);
                let subtitle = if row.subtitle.is_empty() {
                    row.path.as_str()
                } else {
                    row.subtitle.as_str()
                };
                let badge = if visible_index < 9 {
                    (visible_index + 1).to_string()
                } else {
                    String::new()
                };
                let row_element = div()
                    .id(ElementId::named_usize("launcher-row", absolute_index))
                    .h(px(geometry::LAUNCHER_ROW_HEIGHT))
                    .mx(px(geometry::SPACE_SM))
                    .flex()
                    .items_center()
                    .pl(px(geometry::SPACE_MD))
                    .pr(px(geometry::SPACE_MD))
                    .gap(px(geometry::SPACE_MD))
                    .relative()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgba(0x00000000))
                    .when(is_selected, |row| {
                        row.bg(rgb(colors::LAUNCHER_SELECTION_FILL.to_rgb_u32()))
                            .border_color(rgba(0x0A84FF66))
                    })
                    .when(
                        !is_selected && self.hovered_row == Some(absolute_index),
                        |row| row.bg(rgb(colors::HOVER.to_rgb_u32())),
                    )
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_move(cx.listener(move |view, _, _, cx| {
                        if view.scrollbar_drag.is_none() && view.hover_allowed() {
                            if view.query_state.list().selected() != Some(absolute_index) {
                                view.query_state.list_mut().select(absolute_index);
                            }
                            if view.hovered_row != Some(absolute_index) {
                                view.hovered_row = Some(absolute_index);
                                cx.notify();
                            }
                        }
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.query_state.list_mut().select(absolute_index);
                        view.activate_index(absolute_index, cx);
                    }))
                    .when(is_selected, |row| {
                        row.child(ui_kit::animate_selection_bar(
                            ui_kit::generated_id(
                                "launcher-selection-bar",
                                results_generation,
                                absolute_index,
                            ),
                            8.0,
                            10.0,
                            div()
                                .absolute()
                                .left_0()
                                .top(px(8.0))
                                .bottom(px(8.0))
                                .w(px(3.0))
                                .rounded_full()
                                .bg(rgb(colors::ACCENT.to_rgb_u32())),
                        ))
                    })
                    .child(
                        div()
                            .size(px(36.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.0))
                            .bg(rgb(colors::TILE.to_rgb_u32()))
                            .border_1()
                            .border_color(rgba(0xFFFFFF12))
                            .child(launcher_icon(&row.icon_path, launcher_icon_glyph(row))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(typography::LAUNCHER_TITLE_SIZE))
                                    .line_height(px(typography::LAUNCHER_TITLE_LINE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(row.title.clone()),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                                    .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                                    .text_color(rgb(if is_selected {
                                        colors::TEXT
                                    } else {
                                        colors::MUTED
                                    }
                                    .to_rgb_u32()))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(subtitle.to_owned()),
                            ),
                    )
                    .child(keycap(format!("Alt+{badge}"), is_selected));
                list = list.child(ui_kit::animate_row_enter(
                    ui_kit::generated_id("launcher-row-enter", results_generation, absolute_index),
                    visible_index,
                    row_element,
                ));
            }
            if let Some(geometry) = self.scrollbar_geometry() {
                let (_, list_height) = self.list_geometry();
                list = list.child(ui_kit::render_scrollbar(
                    "launcher-scrollbar",
                    geometry,
                    list_height,
                    self.scrollbar_hovered || self.scrollbar_drag.is_some(),
                ));
            }
            root = root.child(list);
        }
        root = root
            .child(
                div()
                    .h(px(geometry::LAUNCHER_FOOTER_HEIGHT))
                    .w_full()
                    .flex_shrink_0()
                    .px(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .border_t_1()
                    .border_color(rgba(0xFFFFFF12))
                    .bg(rgba(0x00000012))
                    .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
                    .line_height(px(typography::LAUNCHER_FOOTER_LINE))
                    .text_color(rgb(colors::MUTED.to_rgb_u32()))
                    .child(footer_keycap("↑↓"))
                    .child("选择")
                    .child("·")
                    .child(footer_keycap("Enter"))
                    .child("打开")
                    .child("·")
                    .child(footer_keycap("Ctrl+Enter"))
                    .child("Everything")
                    .child("·")
                    .child(footer_keycap("Esc"))
                    .child("关闭"),
            )
            .child(div().h(px(geometry::LAUNCHER_BOTTOM_GAP)).w_full());
        ui_kit::animate_show_slide(self.show_generation, root)
    }
}

struct LauncherInputElement {
    entity: gpui::WeakEntity<Launcher>,
}

struct LauncherInputPaintState {
    line: ShapedLine,
    scroll_x: f32,
    selection: Option<(f32, f32)>,
    caret_index: usize,
    focused: bool,
    line_height: Pixels,
}

impl Element for LauncherInputElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<LauncherInputPaintState>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = gpui::Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        style.overflow = point(gpui::Overflow::Hidden, gpui::Overflow::Hidden);
        (_window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let Some(view) = self.entity.upgrade() else {
            return None;
        };
        let (text, query, selection, selection_reversed, marked_range, focused, scroll_x) = {
            let view = view.read(cx);
            (
                view.input_text(),
                view.query_state.query().to_owned(),
                view.selection.clone(),
                view.selection_reversed,
                view.marked_range.clone(),
                view.focus_handle.is_focused(window),
                view.input_scroll_x,
            )
        };
        let color = if query.is_empty() {
            Hsla::from(rgb(colors::MUTED.to_rgb_u32()))
        } else {
            Hsla::from(rgb(colors::TEXT.to_rgb_u32()))
        };
        let run = TextRun {
            len: text.len(),
            font: typography::font(FontWeight::NORMAL),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = marked_range {
            let marked_range = normalized_range(&query, marked_range);
            let mut offset = 0;
            let mut runs = Vec::new();
            for (range, underline) in [
                (0..marked_range.start, None),
                (
                    marked_range.clone(),
                    Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                ),
                (marked_range.end..text.len(), None),
            ] {
                if range.start < offset || range.end > text.len() || range.is_empty() {
                    continue;
                }
                runs.push(TextRun {
                    len: range.end - range.start,
                    underline,
                    ..run.clone()
                });
                offset = range.end;
            }
            runs
        } else {
            vec![run]
        };
        let line = window.text_system().shape_line(
            text,
            px(typography::LAUNCHER_SEARCH_SIZE),
            &runs,
            None,
        );
        let scroll_x = input_scroll_offset(
            f32::from(line.x_for_index(selection.start)),
            f32::from(line.x_for_index(selection.end)),
            f32::from(bounds.size.width),
            f32::from(line.width()),
            scroll_x,
        );
        let selection_bounds = (!selection.is_empty()).then(|| {
            (
                f32::from(line.x_for_index(selection.start.min(selection.end))),
                f32::from(line.x_for_index(selection.start.max(selection.end))),
            )
        });
        let caret_index = if selection_reversed {
            selection.start
        } else {
            selection.end
        };
        let _ = view.update(cx, |view, _| {
            view.input_scroll_x = scroll_x;
            view.last_input_bounds = Some(bounds);
            view.last_input_layout = Some(line.clone());
        });
        Some(LauncherInputPaintState {
            line,
            scroll_x,
            selection: selection_bounds,
            caret_index,
            focused,
            line_height: px(typography::LAUNCHER_SEARCH_LINE),
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(entity) = self.entity.upgrade() else {
            return;
        };
        let focus_handle = entity.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx);
        let Some(state) = state.take() else {
            return;
        };
        let origin = bounds.origin
            + point(
                -px(state.scroll_x),
                px(input_line_origin_y(f32::from(bounds.size.height))),
            );
        if state.focused {
            if let Some((start, end)) = state.selection {
                window.paint_quad(fill(
                    Bounds::from_corners(
                        origin + point(px(start), px(0.0)),
                        origin + point(px(end), state.line_height),
                    ),
                    rgba(0x0A84FF55),
                ));
            }
        }
        let _ = state
            .line
            .paint(origin, state.line_height, TextAlign::Left, None, window, cx);
        if state.focused && state.selection.is_none() {
            window.paint_quad(fill(
                Bounds::new(
                    origin + point(state.line.x_for_index(state.caret_index), px(0.0)),
                    size(px(2.0), state.line_height),
                ),
                rgb(colors::ACCENT.to_rgb_u32()),
            ));
        }
    }
}

fn create_launcher_window(bridge: Bridge, cx: &mut AsyncApp) {
    if LAUNCHER_CREATING.with(Cell::get) {
        return;
    }
    LAUNCHER_CREATING.with(|creating| creating.set(true));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(initial_launcher_bounds())),
        titlebar: None,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let task = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Launcher::new(bridge, window, cx))
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        LAUNCHER_CREATING.with(|creating| creating.set(false));
        if let Ok(handle) = result {
            LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = Some(handle));
            if handle
                .update(cx, |view, window, cx| view.show(window, cx))
                .is_ok()
            {
                return;
            }
            LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None);
        }
    })
    .detach();
}

fn show_launcher(bridge: &Bridge, cx: &mut AsyncApp) {
    if LAUNCHER_CREATING.with(Cell::get) {
        return;
    }
    let existing = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
    if let Some(handle) = existing {
        match handle.update(cx, |view, window, cx| view.show(window, cx)) {
            Ok(()) => return,
            Err(_) => LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None),
        }
    }
    create_launcher_window(bridge.clone(), cx);
}

fn hide_launcher(cx: &mut AsyncApp) {
    let existing = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
    if let Some(handle) = existing {
        if handle
            .update(cx, |view, window, cx| view.hide(window, cx))
            .is_err()
        {
            LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None);
        }
    }
}

fn toggle_launcher(bridge: &Bridge, cx: &mut AsyncApp) {
    let existing = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
    if let Some(handle) = existing {
        match handle.update(cx, |view, window, _| {
            view.visible || is_window_visible(window)
        }) {
            Ok(true) => {
                hide_launcher(cx);
                return;
            }
            Ok(false) => {}
            Err(_) => LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None),
        }
    }
    show_launcher(bridge, cx);
}

pub(crate) fn handle_command(message: &HostMessage, bridge: &Bridge, cx: &mut AsyncApp) -> bool {
    match message.name.as_str() {
        "launcher.show" => show_launcher(bridge, cx),
        "launcher.toggle" => toggle_launcher(bridge, cx),
        "launcher.hide" => hide_launcher(cx),
        "launcher.results" => {
            if let Some(handle) = LAUNCHER_WINDOW.with(|slot| *slot.borrow()) {
                let params = message.params.clone();
                if handle
                    .update(cx, |view, window, cx| {
                        view.apply_host_results(params, window, cx)
                    })
                    .is_err()
                {
                    LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None);
                }
            }
        }
        _ => return false,
    }
    true
}

pub(crate) fn recognizes_command(name: &str) -> bool {
    matches!(
        name,
        "launcher.show" | "launcher.toggle" | "launcher.hide" | "launcher.results"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher_model::{LauncherActivationStatus, LauncherQueryResult};

    #[test]
    fn recognizes_launcher_commands() {
        for name in [
            "launcher.show",
            "launcher.toggle",
            "launcher.hide",
            "launcher.results",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("settings.show"));
        assert_eq!(CAPABILITY, 1 << 0);
    }

    #[test]
    fn height_tracks_results_and_caps_at_eight_rows() {
        assert_eq!(launcher_height(0), 162.0);
        assert_eq!(launcher_height(1), 162.0);
        assert_eq!(launcher_height(8), 582.0);
        assert_eq!(launcher_height(80), 582.0);
    }

    #[test]
    fn launcher_icon_uses_type_aware_font_placeholders() {
        let app = LauncherRow::default();
        let url = LauncherRow {
            result_type: "url".into(),
            ..Default::default()
        };
        let file = LauncherRow {
            action: "open_file".into(),
            ..Default::default()
        };
        assert_eq!(launcher_icon_glyph(&app), icons::APP);
        assert_eq!(launcher_icon_glyph(&url), icons::GLOBE);
        assert_eq!(launcher_icon_glyph(&file), icons::DOCUMENT);
        assert_eq!(launcher_icon_path(""), None);
        assert_eq!(launcher_icon_path("icons/app.png"), None);
        assert_eq!(launcher_icon_path("./app.ico"), None);

        let _ = launcher_icon("", icons::APP);
        let _ = launcher_icon("icons/app.png", icons::APP);
    }

    #[test]
    fn launcher_icon_path_requires_an_existing_local_regular_image_file() {
        use std::fs;
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "tools3000-launcher-icon-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();

        let valid = directory.join("app.PNG");
        fs::write(&valid, b"path decision does not decode image contents").unwrap();
        assert_eq!(launcher_icon_path(valid.to_str().unwrap()), Some(valid));

        assert_eq!(
            launcher_icon_path(directory.join("missing.png").to_str().unwrap()),
            None
        );

        let directory_icon = directory.join("directory.png");
        fs::create_dir(&directory_icon).unwrap();
        assert_eq!(launcher_icon_path(directory_icon.to_str().unwrap()), None);

        let executable = directory.join("app.exe");
        fs::write(&executable, b"not an image").unwrap();
        assert_eq!(launcher_icon_path(executable.to_str().unwrap()), None);

        #[cfg(windows)]
        assert_eq!(launcher_icon_path(r"\\server\share\app.png"), None);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn popup_is_centered_at_one_fifth_available_height() {
        assert_eq!(
            launcher_position(
                WorkArea {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040
                },
                640,
                478
            ),
            (640, 112)
        );
        assert_eq!(
            launcher_position(
                WorkArea {
                    left: -1920,
                    top: 100,
                    right: 0,
                    bottom: 1140
                },
                640,
                114
            ),
            (-1280, 285)
        );
    }

    #[test]
    fn initial_geometry_scales_dip_size_for_the_cursor_monitor_dpi() {
        assert_eq!(
            launcher_geometry(
                WorkArea {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040
                },
                144,
                114.0
            ),
            (480, 173, 960, 171)
        );
    }

    #[test]
    fn queries_preserve_query_and_category() {
        assert_eq!(
            query_params("微信", LauncherCategory::App),
            json!({ "query": "微信", "category": "app" })
        );
    }

    #[test]
    fn everything_uses_the_activation_contract() {
        assert_eq!(
            everything_activation_params("  readme  "),
            json!({ "query": "  readme  ", "everything": true })
        );
    }

    #[test]
    fn activation_sends_the_complete_row() {
        let row = LauncherRow {
            id: "row-1".into(),
            title: "Editor".into(),
            action: "open".into(),
            ..Default::default()
        };
        let params = activation_params(&row);
        assert_eq!(params["id"], "row-1");
        assert_eq!(params["action"], "open");
    }

    #[test]
    fn full_results_are_retained_and_scrollable() {
        let mut state = LauncherQueryState::new();
        state.apply_result(LauncherQueryResult {
            rows: (0..20)
                .map(|index| LauncherRow {
                    id: index.to_string(),
                    title: index.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        assert_eq!(state.list().rows().len(), 20);
        assert_eq!(state.list().visible_slice().len(), 8);
        for _ in 0..15 {
            state.list_mut().move_down();
        }
        assert_eq!(state.list().selected(), Some(15));
        assert_eq!(state.list().scroll_offset(), 8);
    }

    #[test]
    fn scrollbar_tracks_the_first_visible_row_over_the_complete_result_set() {
        assert!(launcher_scrollbar(0, 8).is_none());
        let start = launcher_scrollbar(0, 20).unwrap();
        assert_eq!(start.thumb_top, 0.0);
        assert_eq!(start.thumb_height, 192.0);
        assert_eq!(start.max_scroll, 720.0);

        let middle = launcher_scrollbar(6, 20).unwrap();
        assert_eq!(middle.thumb_top, 144.0);
        let end = launcher_scrollbar(12, 20).unwrap();
        assert_eq!(end.thumb_top, 288.0);
    }

    #[test]
    fn scrollbar_hit_area_only_covers_the_right_edge_of_the_list() {
        assert!(scrollbar_hit_test((632.0, 100.0), 640.0, 64.0, 480.0));
        assert!(!scrollbar_hit_test((620.0, 100.0), 640.0, 64.0, 480.0));
        assert!(!scrollbar_hit_test((632.0, 40.0), 640.0, 64.0, 480.0));
        assert!(!scrollbar_hit_test((632.0, 545.0), 640.0, 64.0, 480.0));
    }

    #[test]
    fn scrollbar_drag_maps_pixels_to_the_nearest_result_row() {
        let geometry = launcher_scrollbar(0, 20).unwrap();
        let offset = ui_kit::scrollbar_drag_offset(
            144.0,
            0.0,
            480.0,
            geometry.thumb_height,
            geometry.max_scroll,
        );
        assert_eq!(scrollbar_selection(offset), 6);
        assert_eq!(scrollbar_selection(geometry.max_scroll), 12);
    }

    #[test]
    fn input_line_is_centered_in_the_search_field_for_ime_bounds() {
        assert_eq!(input_line_origin_y(geometry::LAUNCHER_QUERY_HEIGHT), 20.0);
        assert_eq!(
            input_line_origin_y(geometry::LAUNCHER_QUERY_HEIGHT) + typography::LAUNCHER_SEARCH_LINE,
            44.0
        );
    }

    #[test]
    fn empty_states_have_distinct_iconography_and_keep_one_row_of_space() {
        assert_ne!(
            empty_state_glyph(LauncherEmptyHint::RecentApps),
            empty_state_glyph(LauncherEmptyHint::EverythingUnavailable)
        );
        assert_eq!(
            launcher_height(0),
            geometry::LAUNCHER_QUERY_HEIGHT
                + geometry::LAUNCHER_ROW_HEIGHT
                + geometry::LAUNCHER_FOOTER_HEIGHT
                + geometry::LAUNCHER_BOTTOM_GAP
        );
    }

    #[test]
    fn failed_activation_keeps_launcher_open() {
        assert!(!should_hide_after_activation(&LauncherActivationResult {
            status: LauncherActivationStatus::Failed,
            action: "everything".into(),
            should_hide: true,
            ..Default::default()
        }));
        let parsed =
            parse_activation_result(r#"{"status":"activated","action":"open","shouldHide":true}"#)
                .unwrap();
        assert!(should_hide_after_activation(&parsed));
        assert!(should_hide_after_activation(&LauncherActivationResult {
            status: LauncherActivationStatus::Activated,
            action: "everything".into(),
            ..Default::default()
        }));
    }

    #[test]
    fn stale_activation_responses_cannot_hide_a_new_show() {
        assert!(activation_response_is_current(true, 7, 7));
        assert!(!activation_response_is_current(true, 8, 7));
        assert!(!activation_response_is_current(false, 7, 7));
    }

    #[test]
    fn utf16_ranges_round_trip_surrogate_pairs() {
        let text = "a😀b";
        assert_eq!(utf8_to_utf16_offset(text, text.len()), 4);
        assert_eq!(utf16_to_utf8_offset(text, 3), 5);
        assert_eq!(utf16_to_utf8_range(text, 1..3), 1..5);
        assert_eq!(utf8_to_utf16_range(text, 1..5), 1..3);
    }

    #[test]
    fn selection_keys_are_unambiguous() {
        for key in ["up", "down", "pageup", "pagedown", "home", "end"] {
            assert!(selection_action(key).is_some());
        }
        assert!(selection_action("enter").is_none());
    }

    #[test]
    fn hover_requires_motion_past_either_system_axis() {
        assert!(!hover_moved_enough((100, 100), (103, 103), (4, 4)));
        assert!(!hover_moved_enough((100, 100), (104, 100), (4, 4)));
        assert!(hover_moved_enough((100, 100), (105, 100), (4, 4)));
        assert!(hover_moved_enough((100, 100), (100, 105), (4, 4)));
    }

    #[test]
    fn ime_caret_is_relative_to_inserted_composition() {
        assert_eq!(composition_selection("a漢b", 1, "漢", 0..0), 1..1);
        assert_eq!(composition_selection("a漢b", 1, "漢", 1..1), 4..4);
        assert_eq!(composition_selection("axyb", 1, "xy", 2..2), 3..3);
    }

    #[test]
    fn ime_commit_replaces_the_active_mark_before_selection() {
        assert_eq!(
            input_replacement_range("a漢b", 2..2, Some(1..4), None),
            1..4
        );
        assert_eq!(
            input_replacement_range("a漢b", 2..2, Some(1..4), Some(2..2)),
            4..4
        );
    }

    #[test]
    fn query_response_failures_are_distinct_from_empty_results() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        assert_eq!(
            parse_query_response(&response(-7, json!({}))),
            Err(LauncherQueryError::HostRejected(-7))
        );
        assert_eq!(
            parse_query_response(&response(0, json!({ "rows": "invalid" }))),
            Err(LauncherQueryError::InvalidResponse)
        );
        let result = parse_query_response(&response(
            0,
            json!({ "rows": [], "routesToEverything": true }),
        ))
        .unwrap();
        assert!(result.rows.is_empty());
        assert!(result.routes_to_everything);
    }

    #[test]
    fn ime_owns_enter_and_escape_while_text_is_marked() {
        let marked = Some(1..3);
        assert!(ime_reserves_key(&marked, "enter", false));
        assert!(ime_reserves_key(&marked, "escape", false));
        assert!(!ime_reserves_key(&marked, "enter", true));
        assert!(!ime_reserves_key(&marked, "up", false));
        assert!(!ime_reserves_key(&None, "enter", false));
        assert!(!ime_reserves_key(&None, "escape", false));
    }

    #[test]
    fn selected_text_range_preserves_reversed_direction_and_surrogate_pairs() {
        let selection = selected_text_range("a😀b", 1..5, true);
        assert_eq!(selection.range, 1..3);
        assert!(selection.reversed);
        let forward = selected_text_range("a😀b", 1..5, false);
        assert_eq!(forward.range, selection.range);
        assert!(!forward.reversed);
        assert_eq!(utf16_selection_to_utf8("a😀b", 3..1), (1..5, true));
    }

    #[test]
    fn input_scroll_keeps_both_caret_directions_visible() {
        assert_eq!(input_scroll_offset(250.0, 250.0, 100.0, 300.0, 0.0), 150.0);
        assert_eq!(input_scroll_offset(10.0, 10.0, 100.0, 300.0, 150.0), 2.0);
        assert_eq!(input_scroll_offset(250.0, 250.0, 100.0, 120.0, 0.0), 20.0);
        assert_eq!(input_scroll_offset(90.0, 0.0, 100.0, 300.0, 150.0), 82.0);
        assert_eq!(input_scroll_offset(0.0, 90.0, 100.0, 300.0, 0.0), 0.0);
        assert_eq!(input_scroll_offset(10.0, 10.0, 100.0, 80.0, 30.0), 0.0);
    }

    #[test]
    fn input_click_maps_window_position_through_horizontal_scroll() {
        assert_eq!(
            input_caret_for_point(10.0, 0.0, 100.0, 30.0, |x| {
                assert_eq!(x, 40.0);
                7
            }),
            Some(7)
        );
        assert!(input_caret_for_point(-1.0, 0.0, 100.0, 30.0, |_| 0).is_none());
        assert!(input_caret_for_point(101.0, 0.0, 100.0, 30.0, |_| 0).is_none());
    }

    #[test]
    fn selected_row_text_meets_aa_on_the_selection_fill() {
        use crate::theme::{colors, contrast_ratio};
        assert!(
            contrast_ratio(colors::TEXT, colors::LAUNCHER_SELECTION_FILL) >= 4.5,
            "selected subtitles must not use low-contrast MUTED text"
        );
    }

    #[test]
    fn text_editing_helpers_respect_utf8_words_and_char_boundaries() {
        let text = "alpha beta_2 你好!";
        assert_eq!(word_left(text, text.len()), text.find('你').unwrap());
        assert_eq!(word_right(text, 0), 5);
        assert_eq!(word_right(text, 6), 12);
        assert_eq!(word_range_at("hello world", 7), Some(6..11));
        assert_eq!(word_range_at("你好世界", 4), Some(0..12));
        assert_eq!(next_char_boundary("a😀b", 1), 5);
        assert_eq!(previous_char_boundary("a😀b", 5), 1);
        assert_eq!(previous_char_boundary("a😀b", 2), 0);
        assert_eq!(word_left("a😀b", 5), 0);
    }
}
