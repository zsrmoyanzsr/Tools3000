//! GPUI clipboard history window.
//!
//! The host remains the owner of clipboard storage and paste targeting. This
//! module only renders host DTOs and sends `clipboard.*` requests through the
//! shared bridge. Native Win32 calls are limited to window placement/chrome;
//! GPUI objects never leave the UI thread.
//!
//! Keyboard navigation uses explicit GPUI tab stops and focus-visible styles.
//! UIA/Narrator naming, real IME candidate placement, transparency/compositing,
//! and multi-DPI behavior still require isolated real-window acceptance.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    div, fill, img, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, App, AppContext,
    AsyncApp, Bounds, ClipboardItem as GpuiClipboardItem, ContentMask, Context, Element, ElementId,
    ElementInputHandler, EntityInputHandler, FocusHandle, FontWeight, GlobalElementId, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    ShapedLine, SharedString, StatefulInteractiveElement, Styled, StyledImage, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::bridge::{Bridge, HostMessage, HostResponse};
use crate::clipboard_model::{
    can_open_location, can_pin_to_desktop, date_group, date_group_label, format_relative_time,
    preview_placement, quick_paste_badge, quick_paste_digit, ClipboardAction, ClipboardFilter,
    ClipboardItem, ClipboardKey, ClipboardKind, ClipboardListState, ClipboardPage, KeyModifiers,
    Rect, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MAX_WINDOW_HEIGHT, MAX_WINDOW_WIDTH,
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};
use crate::theme::{
    density_row_height, density_space, effective_density, layout, typography, ColorToken, Density,
};
use crate::ui_kit::{self, icons, ScrollbarGeometry};
use crate::window_shell;

/// Capability bit enabled by the clipboard UI PR.
pub(crate) const CAPABILITY: u32 = 1 << 1;

thread_local! {
    static WINDOW: RefCell<Option<WindowHandle<ClipboardWindow>>> = const { RefCell::new(None) };
    static PREVIEW: RefCell<Option<WindowHandle<ClipboardPreview>>> = const { RefCell::new(None) };
    static PENDING_PREVIEW: RefCell<Option<PreviewUpdate>> = const { RefCell::new(None) };
    static CREATING_WINDOW: Cell<bool> = const { Cell::new(false) };
    static CREATING_PREVIEW: Cell<bool> = const { Cell::new(false) };
    static WANTED_VISIBLE: Cell<bool> = const { Cell::new(false) };
}

type PreviewUpdate = (
    ClipboardItem,
    Option<String>,
    OcrUiState,
    Option<crate::clipboard_model::PreviewPlacement>,
    f64,
);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum OcrStatus {
    #[default]
    Idle,
    Loading,
    Success(String),
    Error(String),
}

/// OCR state owned by the main clipboard window and mirrored into the preview.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct OcrUiState {
    item_id: Option<u64>,
    status: OcrStatus,
}

impl OcrUiState {
    fn for_item(&self, item_id: u64) -> Self {
        if self.item_id == Some(item_id) {
            self.clone()
        } else {
            Self::default()
        }
    }

    /// Starts an OCR request. Returns `false` while the same item is already
    /// loading so repeated clicks cannot issue duplicate host requests.
    fn begin(&mut self, item_id: u64) -> bool {
        if self.item_id == Some(item_id) && self.status == OcrStatus::Loading {
            return false;
        }
        self.item_id = Some(item_id);
        self.status = OcrStatus::Loading;
        true
    }

    /// Applies a completed result, ignoring responses for stale items.
    fn finish(&mut self, item_id: u64, status: OcrStatus) -> bool {
        if self.item_id != Some(item_id) || self.status != OcrStatus::Loading {
            return false;
        }
        self.status = status;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryTransfer {
    Export,
    Import,
}

impl HistoryTransfer {
    fn method(self) -> &'static str {
        match self {
            Self::Export => "clipboard.exportHistory",
            Self::Import => "clipboard.importHistory",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Export => "导出",
            Self::Import => "导入",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HistoryOutcome {
    message: String,
    is_error: bool,
    refresh: bool,
}

/// In-flight guard for `clipboard.pinImage`. At most one pin request may run
/// at a time so repeated clicks cannot create duplicate desktop pins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PinUiState {
    in_flight: Option<u64>,
}

impl PinUiState {
    fn begin(&mut self, item_id: u64) -> bool {
        if self.in_flight.is_some() {
            return false;
        }
        self.in_flight = Some(item_id);
        true
    }

    fn finish(&mut self, item_id: u64) -> bool {
        if self.in_flight != Some(item_id) {
            return false;
        }
        self.in_flight = None;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PinToDesktopOutcome {
    message: String,
    is_error: bool,
    hide: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContextMenuEntry {
    Action(ClipboardAction),
    Ocr,
    ExportHistory,
    ImportHistory,
}

fn context_menu_entries(kind: ClipboardKind) -> Vec<ContextMenuEntry> {
    let mut entries = vec![
        ContextMenuEntry::Action(ClipboardAction::Paste),
        ContextMenuEntry::Action(ClipboardAction::PastePlainText),
        ContextMenuEntry::Action(ClipboardAction::Copy),
        ContextMenuEntry::Action(ClipboardAction::TogglePin),
    ];
    if kind == ClipboardKind::Image {
        entries.push(ContextMenuEntry::Action(ClipboardAction::PinToDesktop));
    }
    entries.push(ContextMenuEntry::Action(ClipboardAction::OpenLocation));
    entries.push(ContextMenuEntry::Action(ClipboardAction::Delete));
    if kind == ClipboardKind::Image {
        entries.push(ContextMenuEntry::Ocr);
    }
    entries.push(ContextMenuEntry::ExportHistory);
    entries.push(ContextMenuEntry::ImportHistory);
    entries
}

#[derive(Debug, Clone)]
struct ClipboardSettings {
    auto_paste: bool,
    plain_text_by_default: bool,
    hide_on_blur: bool,
    hide_on_paste: bool,
    single_click_paste: bool,
    follow_mouse: bool,
    width: f64,
    height: f64,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            auto_paste: true,
            plain_text_by_default: false,
            hide_on_blur: true,
            hide_on_paste: true,
            single_click_paste: true,
            follow_mouse: true,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
        }
    }
}

impl ClipboardSettings {
    fn from_value(value: &Value) -> Self {
        #[derive(Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Wire {
            auto_paste: Option<bool>,
            plain_text_by_default: Option<bool>,
            hide_on_blur: Option<bool>,
            hide_on_paste: Option<bool>,
            single_click_paste: Option<bool>,
            window_position_mode: Option<String>,
            window_width_dip: Option<f64>,
            window_height_dip: Option<f64>,
        }

        impl Default for Wire {
            fn default() -> Self {
                Self {
                    auto_paste: None,
                    plain_text_by_default: None,
                    hide_on_blur: None,
                    hide_on_paste: None,
                    single_click_paste: None,
                    window_position_mode: None,
                    window_width_dip: None,
                    window_height_dip: None,
                }
            }
        }

        let wire: Wire = serde_json::from_value(value.clone()).unwrap_or_default();
        let defaults = Self::default();
        Self {
            auto_paste: wire.auto_paste.unwrap_or(defaults.auto_paste),
            plain_text_by_default: wire
                .plain_text_by_default
                .unwrap_or(defaults.plain_text_by_default),
            hide_on_blur: wire.hide_on_blur.unwrap_or(defaults.hide_on_blur),
            hide_on_paste: wire.hide_on_paste.unwrap_or(defaults.hide_on_paste),
            single_click_paste: wire
                .single_click_paste
                .unwrap_or(defaults.single_click_paste),
            follow_mouse: wire
                .window_position_mode
                .as_deref()
                .map(|mode| mode == "follow_mouse")
                .unwrap_or(true),
            width: wire
                .window_width_dip
                .unwrap_or(defaults.width)
                .clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH),
            height: wire
                .window_height_dip
                .unwrap_or(defaults.height)
                .clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MonitorSnapshot {
    /// Physical pixels, matching Win32 and GPUI `Pixels` values.
    work_area: Rect,
    scale: f64,
}

impl MonitorSnapshot {
    fn fallback() -> Self {
        Self {
            work_area: Rect::new(0.0, 0.0, 1920.0, 1040.0),
            scale: 1.0,
        }
    }

    fn current() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::POINT;
            use windows_sys::Win32::Graphics::Gdi::{
                GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
            };
            use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
            use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

            let mut cursor = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut cursor) } == 0 {
                return Self::fallback();
            }
            let monitor = unsafe {
                MonitorFromPoint(
                    POINT {
                        x: cursor.x,
                        y: cursor.y,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            };
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: Default::default(),
                rcWork: Default::default(),
                dwFlags: 0,
            };
            if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
                return Self::fallback();
            }
            let mut dpi_x = 96;
            let mut dpi_y = 96;
            let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            let work = info.rcWork;
            Self {
                work_area: Rect::new(
                    work.left as f64,
                    work.top as f64,
                    (work.right - work.left) as f64,
                    (work.bottom - work.top) as f64,
                ),
                scale: (dpi_x.max(72) as f64) / 96.0,
            }
        }
        #[cfg(not(windows))]
        {
            Self::fallback()
        }
    }

    fn window_rect(self, width: f64, height: f64) -> Rect {
        let work = self.work_area;
        let physical_width = (width * self.scale).min((work.width - 32.0).max(1.0));
        let physical_height = (height * self.scale).min((work.height - 32.0).max(1.0));
        Rect::new(
            work.x + (work.width - physical_width) * 0.5,
            work.y + (work.height - physical_height) * 0.38,
            physical_width,
            physical_height,
        )
    }

    fn dip_rect(self, rect: Rect) -> Rect {
        Rect::new(
            rect.x / self.scale,
            rect.y / self.scale,
            rect.width / self.scale,
            rect.height / self.scale,
        )
    }
}

#[derive(Debug, Clone)]
struct ContextMenuState {
    item_id: u64,
    position: Point<Pixels>,
    entries: Vec<ContextMenuEntry>,
}

const CLIPBOARD_HEADER_HEIGHT: f32 = 56.0;
const CLIPBOARD_SEARCH_HEIGHT: f32 = 42.0;
const CLIPBOARD_SEARCH_BLOCK_HEIGHT: f32 = 62.0;
const CLIPBOARD_FILTER_BLOCK_HEIGHT: f32 = 48.0;
const CONTEXT_MENU_WIDTH: f32 = 236.0;
const CONTEXT_MENU_ITEM_HEIGHT: f32 = 36.0;
const CONTEXT_MENU_PADDING: f32 = 8.0;
const CONTEXT_MENU_MARGIN: f32 = 8.0;
const CONTEXT_MENU_MAX_ENTRIES: usize = 12;
const SOURCE_MENU_WIDTH: f32 = 224.0;
const SOURCE_MENU_ITEM_HEIGHT: f32 = 34.0;
const SOURCE_MENU_MAX_HEIGHT: f32 = 260.0;
const FOOTER_MENU_WIDTH: f32 = 188.0;
const FOOTER_MENU_ITEM_HEIGHT: f32 = 36.0;

/// Scales a base spacing/padding metric (DIP) for the active density.
fn sp(base: f32) -> f32 {
    density_space(effective_density(), base)
}

fn row_height_for(density: Density) -> f32 {
    density_row_height(density, layout::CLIPBOARD_ROW_HEIGHT)
}

fn group_height_for(density: Density) -> f32 {
    density_space(density, layout::CLIPBOARD_GROUP_HEIGHT)
}

fn header_height_for(density: Density) -> f32 {
    density_space(density, CLIPBOARD_HEADER_HEIGHT)
}

fn search_height_for(density: Density) -> f32 {
    density_space(density, CLIPBOARD_SEARCH_HEIGHT)
}

fn search_block_height_for(density: Density) -> f32 {
    density_space(density, CLIPBOARD_SEARCH_BLOCK_HEIGHT)
}

fn filter_block_height_for(density: Density) -> f32 {
    density_space(density, CLIPBOARD_FILTER_BLOCK_HEIGHT)
}

fn footer_height_for(density: Density) -> f32 {
    density_space(density, layout::CLIPBOARD_FOOTER_HEIGHT)
}

fn list_viewport_height_for(density: Density, window_height: f32) -> f32 {
    (window_height
        - header_height_for(density)
        - search_block_height_for(density)
        - filter_block_height_for(density)
        - footer_height_for(density))
    .max(1.0)
}

fn list_top_for(density: Density) -> f32 {
    header_height_for(density) + search_block_height_for(density) + filter_block_height_for(density)
}

fn context_menu_item_height_for(density: Density) -> f32 {
    density_row_height(density, CONTEXT_MENU_ITEM_HEIGHT)
}

fn context_menu_padding_for(density: Density) -> f32 {
    density_space(density, CONTEXT_MENU_PADDING)
}

fn context_menu_height_for(entry_count: usize, density: Density) -> f32 {
    entry_count as f32 * context_menu_item_height_for(density) + context_menu_padding_for(density)
}

fn source_menu_item_height_for(density: Density) -> f32 {
    density_row_height(density, SOURCE_MENU_ITEM_HEIGHT)
}

fn footer_menu_item_height_for(density: Density) -> f32 {
    density_row_height(density, FOOTER_MENU_ITEM_HEIGHT)
}

const CLIPBOARD_FILTERS: [(ClipboardFilter, &str); 6] = [
    (ClipboardFilter::All, "全部"),
    (ClipboardFilter::Text, "文本"),
    (ClipboardFilter::Image, "图片"),
    (ClipboardFilter::Files, "文件"),
    (ClipboardFilter::Color, "颜色"),
    (ClipboardFilter::Pinned, "收藏"),
];

#[derive(Debug, Clone, Copy)]
struct ScrollbarDrag {
    grab_offset: f32,
}

#[derive(Debug, Clone, Copy)]
struct ListRowGeometry {
    index: usize,
    group_top: f32,
    group_start: bool,
    top: f32,
    height: f32,
}

impl ListRowGeometry {
    fn bottom(self) -> f32 {
        self.top + self.height
    }

    fn visible_top(self) -> f32 {
        if self.group_start {
            self.group_top
        } else {
            self.top
        }
    }
}

const PASTE_DEDUP_WINDOW: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PasteKey {
    item_id: u64,
    action: ClipboardAction,
}

#[derive(Debug, Clone, Copy)]
struct PasteAttempt {
    key: PasteKey,
    at: Instant,
}

#[derive(Debug, Default)]
struct PasteDedup {
    in_flight: Vec<PasteKey>,
    last_attempts: Vec<PasteAttempt>,
}

impl PasteDedup {
    fn can_start(&self, key: PasteKey, now: Instant, cooldown: Duration) -> bool {
        if self.in_flight.contains(&key) {
            return false;
        }
        !self
            .last_attempts
            .iter()
            .any(|attempt| attempt.key == key && now.duration_since(attempt.at) < cooldown)
    }

    fn begin_at(&mut self, key: PasteKey, now: Instant, cooldown: Duration) -> bool {
        if !self.can_start(key, now, cooldown) {
            return false;
        }
        self.in_flight.push(key);
        self.last_attempts.retain(|attempt| attempt.key != key);
        self.last_attempts.push(PasteAttempt { key, at: now });
        true
    }

    fn finish(&mut self, key: PasteKey) {
        self.in_flight.retain(|in_flight| *in_flight != key);
    }
}

fn should_paste_on_click(single_click_paste: bool, click_count: usize) -> bool {
    if single_click_paste {
        click_count == 1
    } else {
        click_count >= 2
    }
}

struct ClipboardWindow {
    bridge: Bridge,
    list: ClipboardListState,
    settings: ClipboardSettings,
    focus_handle: FocusHandle,
    filter_focus: [FocusHandle; 6],
    source_focus: FocusHandle,
    list_focus: FocusHandle,
    close_focus: FocusHandle,
    footer_focus: FocusHandle,
    menu_focus: [FocusHandle; CONTEXT_MENU_MAX_ENTRIES],
    selection: Range<usize>,
    selection_reversed: bool,
    marked_text: Option<Range<usize>>,
    search_undo: Vec<SearchUndo>,
    refresh_generation: u64,
    settings_generation: u64,
    show_generation: u64,
    appearance_revision: u64,
    visible: bool,
    shown_at: Instant,
    paste_grace_until: Option<Instant>,
    paste_dedup: PasteDedup,
    hover_origin: Option<Point<Pixels>>,
    search_text_bounds: Option<Bounds<Pixels>>,
    search_scroll_x: f32,
    hovered: Option<usize>,
    context_menu: Option<ContextMenuState>,
    source_menu: Option<usize>,
    footer_menu: Option<usize>,
    monitor: MonitorSnapshot,
    window_rect: Rect,
    preview_id: Option<u64>,
    preview_text: Option<String>,
    ocr: OcrUiState,
    ocr_generation: u64,
    pin: PinUiState,
    history_busy: Option<HistoryTransfer>,
    pending_status: Option<String>,
    loading: bool,
    status: String,
    status_error: bool,
    error: Option<String>,
    total_items: usize,
    list_viewport_height: f32,
    list_scroll_pixels: f32,
    list_bounds: Option<Bounds<Pixels>>,
    scrollbar_hovered: bool,
    scrollbar_drag: Option<ScrollbarDrag>,
}

#[derive(Clone)]
struct SearchUndo {
    search: String,
    selection: Range<usize>,
    selection_reversed: bool,
}

impl ClipboardWindow {
    fn new(bridge: Bridge, cx: &mut Context<Self>) -> Self {
        let monitor = MonitorSnapshot::current();
        let window_rect = monitor.window_rect(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT);
        Self {
            bridge,
            list: ClipboardListState::new(),
            settings: ClipboardSettings::default(),
            focus_handle: cx.focus_handle().tab_index(0).tab_stop(true),
            filter_focus: std::array::from_fn(|_| cx.focus_handle().tab_index(1).tab_stop(true)),
            source_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            list_focus: cx.focus_handle().tab_index(2).tab_stop(true),
            close_focus: cx.focus_handle().tab_index(3).tab_stop(true),
            footer_focus: cx.focus_handle().tab_index(3).tab_stop(true),
            menu_focus: std::array::from_fn(|_| cx.focus_handle().tab_index(4).tab_stop(true)),
            selection: 0..0,
            selection_reversed: false,
            marked_text: None,
            search_undo: Vec::new(),
            refresh_generation: 0,
            settings_generation: 0,
            show_generation: 0,
            appearance_revision: 0,
            visible: false,
            shown_at: Instant::now(),
            paste_grace_until: None,
            paste_dedup: PasteDedup::default(),
            hover_origin: Some(global_cursor_position()),
            search_text_bounds: None,
            search_scroll_x: 0.0,
            hovered: None,
            context_menu: None,
            source_menu: None,
            footer_menu: None,
            monitor,
            window_rect,
            preview_id: None,
            preview_text: None,
            ocr: OcrUiState::default(),
            ocr_generation: 0,
            pin: PinUiState::default(),
            history_busy: None,
            pending_status: None,
            loading: false,
            status: String::new(),
            status_error: false,
            error: None,
            total_items: 0,
            list_viewport_height: 0.0,
            list_scroll_pixels: 0.0,
            list_bounds: None,
            scrollbar_hovered: false,
            scrollbar_drag: None,
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_generation = self.refresh_generation.wrapping_add(1);
        let generation = self.refresh_generation;
        let bridge = self.bridge.clone();
        let filter = self.list.filter;
        let query = self.list.search.clone();
        self.loading = true;
        self.status = self.pending_status.take().unwrap_or_default();
        self.status_error = false;
        self.error = None;
        self.reset_hover_gate();
        cx.notify();
        let Some(window) = window_handle() else {
            self.loading = false;
            self.status = "窗口已关闭".to_owned();
            return;
        };
        cx.spawn(async move |_, cx| {
            let response = match bridge.request(
                "clipboard.query",
                json!({
                    "query": query,
                    "kind": filter.host_name(),
                    "limit": 120,
                    "offset": 0,
                    "groupId": "",
                    "excludePinned": false,
                }),
            ) {
                Ok((_, receiver)) => receiver.recv().await.ok(),
                Err(_) => None,
            };
            let page = response
                .filter(|response| response.status == 0)
                .and_then(|response| serde_json::from_value::<ClipboardPage>(response.body).ok());
            if window
                .update(cx, |view, _, cx| {
                    if view.refresh_generation != generation {
                        return;
                    }
                    view.loading = false;
                    if let Some(page) = page {
                        view.total_items = page.total;
                        view.error = None;
                        view.list.set_items(page.items);
                        view.ensure_selected_list_scroll(now_ms());
                        if page.total > 0 && view.list.visible_items().is_empty() {
                            view.status = "没有匹配的剪贴板条目".to_owned();
                        }
                    } else {
                        view.total_items = 0;
                        view.error = Some("无法读取剪贴板历史".to_owned());
                    }
                    view.refresh_preview(cx);
                    cx.notify();
                })
                .is_err()
            {
                clear_window_handle();
            }
        })
        .detach();
    }

    fn reload_on_show(
        &mut self,
        reveal_when_ready: bool,
        start_focus_watch: bool,
        cx: &mut Context<Self>,
    ) {
        self.refresh_generation = self.refresh_generation.wrapping_add(1);
        let generation = self.refresh_generation;
        self.settings_generation = self.settings_generation.wrapping_add(1);
        let settings_generation = self.settings_generation;
        let show_generation = self.show_generation;
        let bridge = self.bridge.clone();
        let filter = self.list.filter;
        let query = self.list.search.clone();
        self.loading = true;
        self.status.clear();
        self.pending_status = None;
        self.status_error = false;
        self.error = None;
        self.reset_hover_gate();
        cx.notify();
        let Some(window) = window_handle() else {
            self.loading = false;
            self.status = "窗口已关闭".to_owned();
            return;
        };
        cx.spawn(async move |_, cx| {
            let settings_request = bridge.request("clipboard.getSettings", json!({})).ok();
            let query_request = bridge
                .request(
                    "clipboard.query",
                    json!({
                        "query": query,
                        "kind": filter.host_name(),
                        "limit": 120,
                        "offset": 0,
                        "groupId": "",
                        "excludePinned": false,
                    }),
                )
                .ok();
            let settings_response = match settings_request {
                Some((_, receiver)) => receiver.recv().await.ok(),
                None => None,
            };
            let query_response = match query_request {
                Some((_, receiver)) => receiver.recv().await.ok(),
                None => None,
            };
            let settings = settings_response
                .filter(|response| response.status == 0)
                .map(|response| ClipboardSettings::from_value(&response.body));
            let page = query_response
                .filter(|response| response.status == 0)
                .and_then(|response| serde_json::from_value::<ClipboardPage>(response.body).ok());
            let revealed = window.update(cx, |view, window, cx| {
                if view.settings_generation == settings_generation {
                    if let Some(settings) = settings {
                        view.apply_settings(settings, window, cx);
                    }
                }
                if view.refresh_generation != generation {
                    return false;
                }
                view.loading = false;
                if let Some(page) = page {
                    view.total_items = page.total;
                    view.error = None;
                    view.list.set_items(page.items);
                    view.ensure_selected_list_scroll(now_ms());
                    if page.total > 0 && view.list.visible_items().is_empty() {
                        view.status = "没有匹配的剪贴板条目".to_owned();
                    }
                } else {
                    view.total_items = 0;
                    view.error = Some("无法读取剪贴板历史".to_owned());
                }
                let reveal =
                    reveal_when_ready && view.visible && view.show_generation == show_generation;
                if reveal {
                    position_main_window(
                        window,
                        view.monitor,
                        view.settings.width,
                        view.settings.height,
                        cx,
                    );
                    view.window_rect = view
                        .monitor
                        .window_rect(view.settings.width, view.settings.height);
                    view.shown_at = Instant::now();
                    window_shell::show_window(window);
                    window.focus(&view.focus_handle, cx);
                }
                if reveal || window_shell::is_window_visible(window) {
                    view.refresh_preview(cx);
                } else {
                    hide_preview_window(&mut cx.to_async());
                }
                cx.notify();
                reveal
            });
            if matches!(revealed, Ok(true)) {
                bridge.visibility(1, true);
                if start_focus_watch {
                    watch_focus(window, bridge, show_generation, cx);
                }
            }
            if revealed.is_err() {
                clear_window_handle();
            }
        })
        .detach();
    }

    fn apply_settings(
        &mut self,
        settings: ClipboardSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let resized = (self.settings.width - settings.width).abs() > 0.01
            || (self.settings.height - settings.height).abs() > 0.01;
        self.settings = settings;
        if resized {
            position_main_window(
                window,
                self.monitor,
                self.settings.width,
                self.settings.height,
                cx,
            );
            self.window_rect = self
                .monitor
                .window_rect(self.settings.width, self.settings.height);
            self.refresh_preview(cx);
        }
        cx.notify();
    }

    fn reset_hover_gate(&mut self) {
        self.hover_origin = Some(global_cursor_position());
        self.hovered = None;
    }

    fn hover_gate_open(&mut self, position: Point<Pixels>) -> bool {
        let origin = self.hover_origin.unwrap_or_else(global_cursor_position);
        self.hover_origin = Some(origin);
        let threshold = drag_threshold_pixels();
        hover_exceeds_origin(position, origin, threshold)
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            hide_preview_window(&mut cx.to_async());
            return;
        }
        let visible = self.list.visible_items();
        let index = self.hovered.or(self.list.selected);
        let Some(item) = index.and_then(|index| visible.get(index)).copied() else {
            self.preview_id = None;
            self.preview_text = None;
            hide_preview_window(&mut cx.to_async());
            return;
        };
        if self.preview_id != Some(item.id) {
            self.preview_id = Some(item.id);
            self.preview_text = None;
        }
        let placement = preview_placement(
            self.monitor.dip_rect(self.window_rect),
            self.monitor.dip_rect(self.monitor.work_area),
            item.kind == ClipboardKind::Image,
        );
        if placement.is_none() {
            self.preview_id = None;
            self.preview_text = None;
            hide_preview_window(&mut cx.to_async());
            return;
        }
        update_preview_window(
            item.clone(),
            self.preview_text.clone(),
            self.ocr.for_item(item.id),
            placement,
            self.monitor.scale,
            &mut cx.to_async(),
        );
        if item.text.is_none() || (item.kind == ClipboardKind::Image && item.image_path.is_none()) {
            let bridge = self.bridge.clone();
            let item_id = item.id;
            let window = window_handle();
            cx.spawn(async move |_, cx| {
                let Ok((_, receiver)) =
                    bridge.request("clipboard.getItem", json!({ "id": item_id }))
                else {
                    return;
                };
                let Ok(response) = receiver.recv().await else {
                    return;
                };
                if response.status != 0 {
                    return;
                }
                let Some(item) = response
                    .body
                    .get("item")
                    .and_then(|value| serde_json::from_value::<ClipboardItem>(value.clone()).ok())
                else {
                    return;
                };
                if let Some(window) = window {
                    let current = window
                        .read_with(cx, |view, _| {
                            view.visible && view.preview_id == Some(item_id)
                        })
                        .unwrap_or(false);
                    if !current {
                        return;
                    }
                    let _ = window.update(cx, |view, _, cx| {
                        view.preview_text = item.text.clone();
                        let placement = preview_placement(
                            view.monitor.dip_rect(view.window_rect),
                            view.monitor.dip_rect(view.monitor.work_area),
                            item.kind == ClipboardKind::Image,
                        );
                        if placement.is_none() {
                            view.preview_id = None;
                            view.preview_text = None;
                            hide_preview_window(&mut cx.to_async());
                            return;
                        }
                        update_preview_window(
                            item,
                            view.preview_text.clone(),
                            view.ocr.for_item(item_id),
                            placement,
                            view.monitor.scale,
                            &mut cx.to_async(),
                        );
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    fn selected_id(&self) -> Option<u64> {
        self.list.selected_item().map(|item| item.id)
    }

    fn perform_action(
        &mut self,
        action: ClipboardAction,
        item_id: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if action == ClipboardAction::Close {
            // This runs inside the window's own key/click handler. Defer the
            // hide until the effect cycle finishes so `hide_clipboard_window`
            // does not re-enter the window update and lose the window handle.
            let bridge = self.bridge.clone();
            cx.spawn(async move |_, cx| {
                hide_clipboard_window(&bridge, cx);
            })
            .detach();
            return;
        }
        let Some(item_id) = item_id.or_else(|| self.selected_id()) else {
            return;
        };
        match action {
            ClipboardAction::Close => unreachable!(),
            ClipboardAction::Paste | ClipboardAction::PastePlainText | ClipboardAction::Copy => {
                let paste_key = PasteKey { item_id, action };
                if !self
                    .paste_dedup
                    .begin_at(paste_key, Instant::now(), PASTE_DEDUP_WINDOW)
                {
                    return;
                }
                let plain_text_only = action == ClipboardAction::PastePlainText
                    || (action == ClipboardAction::Paste && self.settings.plain_text_by_default);
                let auto_paste = action != ClipboardAction::Copy && self.settings.auto_paste;
                let hide_after = action != ClipboardAction::Copy && self.settings.hide_on_paste;
                let bridge = self.bridge.clone();
                let window = window_handle();
                if auto_paste && !hide_after {
                    self.paste_grace_until = Some(Instant::now() + Duration::from_millis(1200));
                }
                cx.spawn(async move |_, cx| {
                    let request = bridge.request(
                        "clipboard.pasteItem",
                        json!({
                            "id": item_id,
                            "plainTextOnly": plain_text_only,
                            "autoPaste": auto_paste,
                            "hideAfter": hide_after,
                        }),
                    );
                    // Invoke the host while this window is still foreground so
                    // the host can resolve the real paste target, then hide GPUI
                    // only after the host has handled the request. Hiding first
                    // emits window.visibility(false), which clears the host's
                    // saved paste target before the queued host handler runs.
                    let request_sent = request.is_ok();
                    if let Ok((_, receiver)) = request {
                        let _ = receiver.recv().await;
                    }
                    if hide_after && request_sent {
                        hide_clipboard_window(&bridge, cx);
                    }
                    if let Some(window) = window {
                        let _ = window.update(cx, |view, _, _| {
                            view.paste_dedup.finish(paste_key);
                        });
                    }
                })
                .detach();
            }
            ClipboardAction::TogglePin | ClipboardAction::Delete => {
                let method = if action == ClipboardAction::TogglePin {
                    "clipboard.togglePin"
                } else {
                    "clipboard.deleteItem"
                };
                let bridge = self.bridge.clone();
                let window = window_handle();
                cx.spawn(async move |_, cx| {
                    if let Ok((_, receiver)) = bridge.request(method, json!({ "id": item_id })) {
                        let _ = receiver.recv().await;
                    }
                    if let Some(window) = window {
                        let _ = window.update(cx, |view, _, cx| view.refresh(cx));
                    }
                })
                .detach();
            }
            ClipboardAction::PinToDesktop => self.pin_to_desktop(item_id, cx),
            ClipboardAction::OpenLocation => self.open_location(item_id, cx),
        }
    }

    fn pin_to_desktop(&mut self, item_id: u64, cx: &mut Context<Self>) {
        let Some(item) = self.list.items.iter().find(|item| item.id == item_id) else {
            self.status = "仅图片条目可钉在桌面".to_owned();
            self.status_error = false;
            cx.notify();
            return;
        };
        if !can_pin_to_desktop(item.kind) {
            self.status = "仅图片条目可钉在桌面".to_owned();
            self.status_error = false;
            cx.notify();
            return;
        }
        if !self.pin.begin(item_id) {
            return;
        }
        self.status = "正在钉到桌面…".to_owned();
        self.status_error = false;
        cx.notify();
        let bridge = self.bridge.clone();
        let window = window_handle();
        cx.spawn(async move |_, cx| {
            let response = match bridge.request("clipboard.pinImage", json!({ "id": item_id })) {
                Ok((_, receiver)) => receiver.recv().await.ok(),
                Err(_) => None,
            };
            let outcome = pin_to_desktop_outcome(response.as_ref());
            if outcome.hide {
                hide_clipboard_window(&bridge, cx);
            }
            if let Some(window) = window {
                let _ = window.update(cx, |view, _, cx| {
                    if !view.pin.finish(item_id) {
                        return;
                    }
                    view.status = outcome.message.clone();
                    view.status_error = outcome.is_error;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn open_location(&mut self, item_id: u64, cx: &mut Context<Self>) {
        let Some(item) = self
            .list
            .items
            .iter()
            .find(|item| item.id == item_id)
            .cloned()
        else {
            return;
        };
        if !can_open_location(item.kind) {
            self.status = "该类型不支持打开所在位置".to_owned();
            cx.notify();
            return;
        }
        self.status = "正在打开文件所在位置…".to_owned();
        cx.notify();
        let bridge = self.bridge.clone();
        let window = window_handle();
        cx.spawn(async move |_, cx| {
            let success = async {
                let (_, receiver) = bridge
                    .request("clipboard.openLocation", json!({ "id": item_id }))
                    .map_err(|_| ())?;
                let response = receiver.recv().await.map_err(|_| ())?;
                Ok::<bool, ()>(
                    response.status == 0
                        && response
                            .body
                            .get("success")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                )
            }
            .await
            .unwrap_or(false);
            if let Some(window) = window {
                let _ = window.update(cx, |view, _, cx| {
                    view.status = if success {
                        String::new()
                    } else {
                        "宿主无法打开该条目所在位置".to_owned()
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn push_preview_ocr(&mut self, cx: &mut Context<Self>) {
        let ocr = self
            .preview_id
            .map(|id| self.ocr.for_item(id))
            .unwrap_or_default();
        cx.spawn(async move |_, cx| {
            if let Some(handle) = preview_handle() {
                let _ = handle.update(cx, |preview, _, cx| {
                    if preview.ocr != ocr {
                        preview.ocr = ocr;
                        preview.ocr_copied = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn start_ocr(&mut self, item_id: u64, cx: &mut Context<Self>) {
        let Some(kind) = self
            .list
            .items
            .iter()
            .find(|item| item.id == item_id)
            .map(|item| item.kind)
        else {
            return;
        };
        if kind != ClipboardKind::Image {
            self.status = "仅图片条目支持识别图片文字".to_owned();
            self.status_error = false;
            cx.notify();
            return;
        }
        if !self.ocr.begin(item_id) {
            return;
        }
        self.ocr_generation = self.ocr_generation.wrapping_add(1);
        let generation = self.ocr_generation;
        self.status = "正在识别图片文字…".to_owned();
        self.status_error = false;
        self.push_preview_ocr(cx);
        cx.notify();
        let bridge = self.bridge.clone();
        let window = window_handle();
        cx.spawn(async move |_, cx| {
            let response = match bridge.request("clipboard.ocr", json!({ "id": item_id })) {
                Ok((_, receiver)) => receiver.recv().await.ok(),
                Err(_) => None,
            };
            let status = ocr_status_from_response(response.as_ref());
            let message = ocr_status_message(&status);
            let is_error = matches!(status, OcrStatus::Error(_));
            if let Some(window) = window {
                let _ = window.update(cx, |view, _, cx| {
                    if view.ocr_generation != generation {
                        return;
                    }
                    if !view.ocr.finish(item_id, status) {
                        return;
                    }
                    view.status = message;
                    view.status_error = is_error;
                    view.push_preview_ocr(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn start_history_transfer(&mut self, kind: HistoryTransfer, cx: &mut Context<Self>) {
        if self.history_busy.is_some() {
            return;
        }
        self.history_busy = Some(kind);
        self.status = format!("正在{}剪贴板历史…", kind.verb());
        self.status_error = false;
        cx.notify();
        let bridge = self.bridge.clone();
        let window = window_handle();
        cx.spawn(async move |_, cx| {
            let response = match bridge.request(kind.method(), json!({})) {
                Ok((_, receiver)) => receiver.recv().await.ok(),
                Err(_) => None,
            };
            let outcome = history_transfer_outcome(kind, response.as_ref());
            if let Some(window) = window {
                let _ = window.update(cx, |view, _, cx| {
                    view.history_busy = None;
                    view.status_error = outcome.is_error;
                    if outcome.refresh {
                        view.pending_status = Some(outcome.message.clone());
                        view.refresh(cx);
                    } else {
                        view.status = outcome.message.clone();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn replace_search_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: Option<Range<usize>>,
        mark_composition: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (selection, marked_text) = apply_search_replacement(
            &mut self.list.search,
            &self.selection,
            self.marked_text.clone(),
            range,
            text,
            mark,
            mark_composition,
        );
        self.selection = selection;
        self.selection_reversed = false;
        self.marked_text = marked_text;
        self.list.set_search(self.list.search.clone());
        self.list_scroll_pixels = 0.0;
        window.notify_text_input_changed(&self.focus_handle);
        self.refresh(cx);
    }

    fn record_search_undo(&mut self) {
        self.search_undo.push(SearchUndo {
            search: self.list.search.clone(),
            selection: self.selection.clone(),
            selection_reversed: self.selection_reversed,
        });
        if self.search_undo.len() > 64 {
            self.search_undo.remove(0);
        }
    }

    fn undo_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.search_undo.pop() else {
            return false;
        };
        self.list.search = entry.search;
        self.selection = entry.selection;
        self.selection_reversed = entry.selection_reversed;
        self.marked_text = None;
        self.list.set_search(self.list.search.clone());
        self.list_scroll_pixels = 0.0;
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        self.refresh(cx);
        true
    }

    fn search_ordered_selection(&self) -> (usize, usize) {
        let len = self.list.search.len();
        let start = self.selection.start.min(len);
        let end = self.selection.end.min(len);
        if start <= end {
            (start, end)
        } else {
            (end, start)
        }
    }

    fn search_selection_caret(&self) -> usize {
        let (start, end) = self.search_ordered_selection();
        if start == end {
            start
        } else if self.selection_reversed {
            start
        } else {
            end
        }
    }

    fn move_search_caret(
        &mut self,
        target: usize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut target = target.min(self.list.search.len());
        while target > 0 && !self.list.search.is_char_boundary(target) {
            target -= 1;
        }
        if extend {
            let (start, end) = self.search_ordered_selection();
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
        self.marked_text = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn edit_key(
        &mut self,
        key: &str,
        control: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.list.search.clone();
        let len = text.len();
        let (start, end) = self.search_ordered_selection();
        match key {
            "left" | "right" => {
                let from = if start == end {
                    start
                } else if shift {
                    self.search_selection_caret()
                } else if key == "left" {
                    start
                } else {
                    end
                };
                let target = if key == "left" {
                    if control {
                        search_word_left(&text, from)
                    } else {
                        search_previous_char_boundary(&text, from)
                    }
                } else if control {
                    search_word_right(&text, from)
                } else {
                    search_next_char_boundary(&text, from)
                };
                self.move_search_caret(target, shift, window, cx);
                true
            }
            "home" | "end" => {
                let target = if key == "home" { 0 } else { len };
                self.move_search_caret(target, shift, window, cx);
                true
            }
            "backspace" | "delete" => {
                let range = if start != end {
                    start..end
                } else if key == "backspace" {
                    let from = if control {
                        search_word_left(&text, start)
                    } else {
                        search_previous_char_boundary(&text, start)
                    };
                    from..start
                } else {
                    let to = if control {
                        search_word_right(&text, end)
                    } else {
                        search_next_char_boundary(&text, end)
                    };
                    end..to
                };
                if !range.is_empty() {
                    self.record_search_undo();
                    self.replace_search_range(
                        Some(utf16_range(range.clone(), &self.list.search)),
                        "",
                        None,
                        false,
                        window,
                        cx,
                    );
                    self.selection = range.start..range.start;
                    self.selection_reversed = false;
                    window.notify_text_selection_changed(&self.focus_handle);
                }
                true
            }
            "a" if control => {
                self.selection = 0..len;
                self.selection_reversed = false;
                self.marked_text = None;
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                true
            }
            "c" if control => {
                if start != end {
                    cx.write_to_clipboard(GpuiClipboardItem::new_string(
                        text[start..end].to_owned(),
                    ));
                }
                true
            }
            "x" if control => {
                if start != end {
                    cx.write_to_clipboard(GpuiClipboardItem::new_string(
                        text[start..end].to_owned(),
                    ));
                    self.record_search_undo();
                    self.replace_search_range(
                        Some(utf16_range(start..end, &self.list.search)),
                        "",
                        None,
                        false,
                        window,
                        cx,
                    );
                    self.selection = start..start;
                    self.selection_reversed = false;
                    window.notify_text_selection_changed(&self.focus_handle);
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
                        self.record_search_undo();
                        self.replace_search_range(
                            Some(utf16_range(start..end, &self.list.search)),
                            &pasted,
                            None,
                            false,
                            window,
                            cx,
                        );
                        window.notify_text_selection_changed(&self.focus_handle);
                    }
                }
                true
            }
            "z" if control && !shift => {
                self.undo_search(window, cx);
                true
            }
            _ => false,
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = KeyModifiers {
            shift: event.keystroke.modifiers.shift,
            control: event.keystroke.modifiers.control,
        };
        // Let the platform IME consume composition commits/cancels. Treating
        // these keys as window actions would paste or hide mid-composition.
        if should_defer_key_during_composition(self.marked_text.is_some(), key) {
            cx.stop_propagation();
            return;
        }
        if self.marked_text.is_some() && !modifiers.control {
            return;
        }
        if key == "escape" {
            cx.stop_propagation();
            if self.context_menu.take().is_some() {
                window.focus(&self.list_focus, cx);
                cx.notify();
                return;
            }
            if self.source_menu.take().is_some() {
                window.focus(&self.source_focus, cx);
                cx.notify();
                return;
            }
            if self.footer_menu.take().is_some() {
                window.focus(&self.footer_focus, cx);
                cx.notify();
                return;
            }
            self.perform_action(ClipboardAction::Close, None, cx);
            return;
        }
        if let Some(highlighted) = self.source_menu.as_mut() {
            let count = self.list.source_apps().len() + 1;
            match key {
                "up" => *highlighted = (*highlighted + count - 1) % count,
                "down" => *highlighted = (*highlighted + 1) % count,
                "enter" | "space" => {
                    let selected = self.source_menu.take().unwrap_or(0);
                    let apps = self.list.source_apps();
                    let source = if selected == 0 {
                        None
                    } else {
                        apps.get(selected - 1).cloned()
                    };
                    self.list.set_source_app_filter(source);
                    self.list_scroll_pixels = 0.0;
                    self.reset_hover_gate();
                    window.focus(&self.source_focus, cx);
                    self.refresh(cx);
                }
                _ => return,
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(highlighted) = self.footer_menu.as_mut() {
            let entries = [HistoryTransfer::Export, HistoryTransfer::Import];
            match key {
                "up" => *highlighted = (*highlighted + entries.len() - 1) % entries.len(),
                "down" => *highlighted = (*highlighted + 1) % entries.len(),
                "enter" | "space" => {
                    let selected = self.footer_menu.take().unwrap_or(0);
                    if let Some(kind) = entries.get(selected).copied() {
                        window.focus(&self.footer_focus, cx);
                        self.start_history_transfer(kind, cx);
                    }
                }
                _ => return,
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.context_menu.is_some() {
            let action_count = self
                .context_menu
                .as_ref()
                .map(|menu| menu.entries.len())
                .unwrap_or(0)
                .clamp(1, self.menu_focus.len());
            let focused = self
                .menu_focus
                .iter()
                .position(|handle| handle.is_focused(window))
                .unwrap_or(0)
                .min(action_count - 1);
            match key {
                "up" => window.focus(
                    &self.menu_focus[(focused + action_count - 1) % action_count],
                    cx,
                ),
                "down" => window.focus(&self.menu_focus[(focused + 1) % action_count], cx),
                "home" => window.focus(&self.menu_focus[0], cx),
                "end" => window.focus(&self.menu_focus[action_count - 1], cx),
                "enter" | "space" => self.activate_menu_action(focused, cx),
                _ => {}
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.close_focus.is_focused(window) {
            return;
        }
        if let Some(digit) = quick_paste_digit(key, event.keystroke.modifiers.alt) {
            window.prevent_default();
            cx.stop_propagation();
            if let Some(item_id) = self.list.quick_paste_item(digit).map(|item| item.id) {
                self.perform_action(ClipboardAction::Paste, Some(item_id), cx);
            }
            return;
        }
        if let Some(focused) = self
            .filter_focus
            .iter()
            .position(|handle| handle.is_focused(window))
        {
            match key {
                "left" | "up" => {
                    if focused == 0 {
                        window.focus_prev(cx);
                    } else {
                        window.focus(&self.filter_focus[focused - 1], cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "right" | "down" => {
                    if focused + 1 < self.filter_focus.len() {
                        window.focus(&self.filter_focus[focused + 1], cx);
                    } else {
                        window.focus(&self.source_focus, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "enter" | "space" => {
                    self.list.set_filter(CLIPBOARD_FILTERS[focused].0);
                    self.list_scroll_pixels = 0.0;
                    self.reset_hover_gate();
                    self.refresh(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }
        if self.source_focus.is_focused(window) {
            match key {
                "left" | "up" => {
                    window.focus(&self.filter_focus[self.filter_focus.len() - 1], cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "right" | "down" => {
                    window.focus_next(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "enter" | "space" => {
                    let apps = self.list.source_apps();
                    let current = self
                        .list
                        .source_app_filter
                        .as_ref()
                        .and_then(|selected| apps.iter().position(|app| app == selected))
                        .map(|index| index + 1)
                        .unwrap_or(0);
                    self.source_menu = Some(current);
                    self.footer_menu = None;
                    self.context_menu = None;
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
                _ => {}
            }
            return;
        }
        if self.footer_focus.is_focused(window) {
            match key {
                "left" | "up" => {
                    window.focus_prev(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "right" | "down" => {
                    window.focus_next(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "enter" | "space" => {
                    if self.footer_menu.take().is_none() {
                        self.footer_menu = Some(0);
                        self.source_menu = None;
                        self.context_menu = None;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
                _ => {}
            }
            return;
        }
        let search_focused = self.focus_handle.is_focused(window);
        let list_focused = self.list_focus.is_focused(window);
        if !search_focused && !list_focused {
            return;
        }
        if key == "f10" && modifiers.shift {
            if let Some(item_id) = self.selected_id() {
                let kind = self
                    .list
                    .items
                    .iter()
                    .find(|item| item.id == item_id)
                    .map(|item| item.kind)
                    .unwrap_or_default();
                self.context_menu = Some(ContextMenuState {
                    item_id,
                    position: point(px(180.0), px(160.0)),
                    entries: context_menu_entries(kind),
                });
                self.source_menu = None;
                self.footer_menu = None;
                window.focus(&self.menu_focus[0], cx);
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if search_focused
            && matches!(key, "home" | "end" | "left" | "right")
            && self.edit_key(key, modifiers.control, modifiers.shift, window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if let Some(key) = clipboard_key(key) {
            self.clear_transient_status();
            let action = self.list.handle_key(key, modifiers);
            self.ensure_selected_list_scroll(now_ms());
            self.refresh_preview(cx);
            cx.notify();
            if let Some(action) = action {
                cx.stop_propagation();
                self.perform_action(action, None, cx);
                return;
            }
        }
        if search_focused && self.edit_key(key, modifiers.control, modifiers.shift, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.clear_transient_status();
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => delta.y.as_f32(),
            ScrollDelta::Lines(delta) => delta.y * row_height_for(effective_density()) * 3.0,
        };
        // Positive GPUI deltas mean wheel-up; scroll offsets grow downward.
        self.list_scroll_pixels -= delta;
        self.sync_list_scroll(now_ms());
        self.reset_hover_gate();
        cx.notify();
    }

    fn select_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.clear_transient_status();
        self.list.selected = Some(index);
        self.ensure_selected_list_scroll(now_ms());
        self.hovered = None;
        self.refresh_preview(cx);
        cx.notify();
    }

    fn hover_row(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.hover_gate_open(position) {
            return;
        }
        if self.hovered != Some(index) || self.list.selected != Some(index) {
            self.clear_transient_status();
            self.hovered = Some(index);
            self.list.selected = Some(index);
            self.ensure_selected_list_scroll(now_ms());
            self.refresh_preview(cx);
            cx.notify();
        }
    }

    fn clear_transient_status(&mut self) {
        if !self.status_error && !self.status.is_empty() {
            self.status.clear();
        }
    }
}

impl ClipboardWindow {
    fn list_geometry(&self, now: u64) -> (Vec<ListRowGeometry>, f32) {
        list_geometry_for(&self.list.visible_items(), now, effective_density())
    }

    fn sync_list_scroll(&mut self, now: u64) {
        let (rows, content_height) = self.list_geometry(now);
        let viewport = self.list_viewport_height.max(1.0);
        let max_scroll = (content_height - viewport).max(0.0);
        self.list_scroll_pixels = self.list_scroll_pixels.clamp(0.0, max_scroll);
        let first_visible = rows
            .iter()
            .position(|row| row.bottom() > self.list_scroll_pixels + 0.5)
            .unwrap_or(rows.len());
        self.list.scroll_offset = first_visible;
        self.list.visible_rows = rows
            .iter()
            .filter(|row| {
                row.top >= self.list_scroll_pixels - 0.5
                    && row.top < self.list_scroll_pixels + viewport
            })
            .count()
            .max(1);
    }

    fn ensure_selected_list_scroll(&mut self, now: u64) {
        self.sync_list_scroll(now);
        let viewport = self.list_viewport_height.max(1.0);
        let (rows, content_height) = self.list_geometry(now);
        let max_scroll = (content_height - viewport).max(0.0);
        if let Some(selected) = self.list.selected {
            if let Some(row) = rows.iter().find(|row| row.index == selected) {
                if row.visible_top() < self.list_scroll_pixels {
                    self.list_scroll_pixels = row.visible_top();
                } else if row.bottom() > self.list_scroll_pixels + viewport {
                    self.list_scroll_pixels = row.bottom() - viewport;
                }
                self.list_scroll_pixels = self.list_scroll_pixels.clamp(0.0, max_scroll);
                self.list.scroll_offset = rows
                    .iter()
                    .position(|row| row.bottom() > self.list_scroll_pixels + 0.5)
                    .unwrap_or(rows.len());
            }
        }
    }

    fn empty_message(&self) -> &'static str {
        empty_history_message(
            self.loading,
            self.error.is_some(),
            self.total_items,
            !self.list.search.trim().is_empty(),
            self.list.filter,
        )
    }

    fn toggle_source_menu(&mut self) {
        if self.source_menu.take().is_some() {
            return;
        }
        let apps = self.list.source_apps();
        let current = self
            .list
            .source_app_filter
            .as_ref()
            .and_then(|selected| apps.iter().position(|app| app == selected))
            .map(|index| index + 1)
            .unwrap_or(0);
        self.source_menu = Some(current);
        self.footer_menu = None;
        self.context_menu = None;
    }

    fn toggle_footer_menu(&mut self) {
        if self.footer_menu.take().is_some() {
            return;
        }
        self.footer_menu = Some(0);
        self.source_menu = None;
        self.context_menu = None;
    }

    fn activate_menu_action(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(entry) = menu.entries.get(index).copied() else {
            return;
        };
        match entry {
            ContextMenuEntry::Action(action) => {
                self.perform_action(action, Some(menu.item_id), cx);
            }
            ContextMenuEntry::Ocr => self.start_ocr(menu.item_id, cx),
            ContextMenuEntry::ExportHistory => {
                self.start_history_transfer(HistoryTransfer::Export, cx)
            }
            ContextMenuEntry::ImportHistory => {
                self.start_history_transfer(HistoryTransfer::Import, cx)
            }
        }
        cx.notify();
    }
}

impl Render for ClipboardWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let density = effective_density();
        let now = now_ms();
        let window_height = window.bounds().size.height.as_f32();
        self.list_viewport_height = list_viewport_height_for(density, window_height);
        self.sync_list_scroll(now);
        let visible = self.list.visible_items();
        let count = visible.len();
        let (geometry, content_height) = self.list_geometry(now);
        let viewport = self.list_viewport_height;
        let scrollbar =
            ui_kit::vertical_scrollbar(viewport, viewport, content_height, self.list_scroll_pixels);
        let list_top = list_top_for(density);
        let list_inset = density_space(density, layout::SPACE_SM);
        self.list_bounds = Some(Bounds::new(
            point(px(list_inset), px(list_top)),
            size(
                px((window.bounds().size.width.as_f32() - list_inset * 2.0).max(1.0)),
                px(viewport),
            ),
        ));

        let list_body: AnyElement = if self.error.is_some() {
            self.render_empty_state(cx, true)
        } else if self.loading && count == 0 {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(sp(layout::SPACE_MD)))
                .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                .text_color(rgb(pal.muted.to_rgb_u32()))
                .child(ui_kit::spinner(28.0))
                .child("正在加载…")
                .into_any_element()
        } else if count == 0 {
            self.render_empty_state(cx, false)
        } else {
            let range = visible_row_range(&geometry, self.list_scroll_pixels, viewport);
            let mut previous_group = None;
            let mut rows = Vec::new();
            for (visible_offset, row) in geometry
                .into_iter()
                .skip(range.start)
                .take(range.end - range.start)
                .enumerate()
            {
                let item = visible[row.index];
                let group = date_group(item, now);
                if previous_group != Some(group) {
                    rows.push(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(row.group_top - self.list_scroll_pixels))
                            .h(px(group_height_for(density)))
                            .flex()
                            .items_center()
                            .px(px(sp(layout::SPACE_LG)))
                            .text_size(px(typography::CLIPBOARD_GROUP_SIZE))
                            .line_height(px(typography::CLIPBOARD_GROUP_LINE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(date_group_label(item, now))
                            .into_any_element(),
                    );
                    previous_group = Some(group);
                }
                rows.push(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(row.top - self.list_scroll_pixels))
                        .h(px(row_height_for(density)))
                        .px(px(sp(layout::SPACE_SM)))
                        .child(self.render_row(item, row.index, visible_offset, now, cx))
                        .into_any_element(),
                );
            }
            div().absolute().inset_0().children(rows).into_any_element()
        };

        let list_focus = self.list_focus.clone();
        let scrollbar_hovered = self.scrollbar_hovered;
        let mut scrollbar_hit = div()
            .id("clipboard-scrollbar-hit")
            .absolute()
            .right_0()
            .top_0()
            .w(px(ui_kit::SCROLLBAR_HIT_WIDTH))
            .h_full()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let was_hovered = this.scrollbar_hovered;
                this.scrollbar_hovered = true;
                if let (Some(drag), Some(bounds)) = (this.scrollbar_drag, this.list_bounds) {
                    let pointer_y = event.position.y.as_f32() - bounds.top().as_f32();
                    if let Some(geometry) = this.scrollbar_geometry() {
                        this.list_scroll_pixels = ui_kit::scrollbar_drag_offset(
                            pointer_y,
                            drag.grab_offset,
                            this.list_viewport_height,
                            geometry.thumb_height,
                            geometry.max_scroll,
                        );
                        this.sync_list_scroll(now_ms());
                    }
                }
                if !was_hovered || this.scrollbar_drag.is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.scrollbar_drag = None;
                    cx.notify();
                }),
            );
        if let Some(geometry) = scrollbar {
            let grab_offset = geometry.thumb_top;
            scrollbar_hit = scrollbar_hit
                .cursor(gpui::CursorStyle::Arrow)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let pointer_y = this.list_bounds.map_or(0.0, |bounds| {
                            event.position.y.as_f32() - bounds.top().as_f32()
                        });
                        this.scrollbar_drag = Some(ScrollbarDrag {
                            grab_offset: (pointer_y - grab_offset)
                                .clamp(0.0, geometry.thumb_height),
                        });
                        this.scrollbar_hovered = true;
                        cx.stop_propagation();
                    }),
                )
                .child(ui_kit::render_scrollbar(
                    "clipboard-scrollbar",
                    geometry,
                    viewport,
                    scrollbar_hovered || self.scrollbar_drag.is_some(),
                ));
        }

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font(typography::font(FontWeight::NORMAL))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(rgb(pal.bg_top.to_rgb_u32()), 0.0),
                gpui::linear_color_stop(rgb(pal.bg_bottom.to_rgb_u32()), 1.0),
            ))
            .rounded(px(layout::RADIUS_LARGE))
            .border_1()
            .border_color(rgb(pal.hairline_strong.to_rgb_u32()))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .overflow_hidden()
            .key_context("Clipboard")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(self.render_header(cx))
            .child(self.render_search(window, cx))
            .child(self.render_filters(cx))
            .child(
                div()
                    .id("clipboard-list")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgba(0xFFFFFF00))
                    .track_focus(&list_focus)
                    .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.focus(&this.list_focus, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(list_body)
                    .when(scrollbar.is_some(), |this| this.child(scrollbar_hit)),
            )
            .child(self.render_footer(cx));

        if let Some(menu) = self.context_menu.clone() {
            root = root.child(
                div()
                    .id("clipboard-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_menu = None;
                        cx.notify();
                    })),
            );
            root = root.child(self.render_context_menu(menu, window, cx));
        }
        if self.source_menu.is_some() {
            root = root.child(
                div()
                    .id("clipboard-source-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.source_menu = None;
                        cx.notify();
                    })),
            );
            root = root.child(self.render_source_menu(window, cx));
        }
        if self.footer_menu.is_some() {
            root = root.child(
                div()
                    .id("clipboard-footer-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.footer_menu = None;
                        cx.notify();
                    })),
            );
            root = root.child(self.render_footer_menu(window, cx));
        }
        ui_kit::animate_show(self.show_generation, root)
    }
}

impl ClipboardWindow {
    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let close_focus = self.close_focus.clone();
        div()
            .w_full()
            .h(px(header_height_for(effective_density())))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(sp(layout::SPACE_LG)))
            .border_b(px(1.0))
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(sp(layout::SPACE_SM)))
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_TITLE_SIZE))
                            .line_height(px(typography::CLIPBOARD_TITLE_LINE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("剪贴板历史"),
                    )
                    .child(
                        div()
                            .h(px(sp(24.0)))
                            .px(px(sp(layout::SPACE_SM)))
                            .rounded_full()
                            .bg(rgb(pal.track.to_rgb_u32()))
                            .flex()
                            .items_center()
                            .text_size(px(typography::CLIPBOARD_COUNT_SIZE))
                            .line_height(px(typography::CLIPBOARD_COUNT_LINE))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(format!("{} 项", self.list.visible_items().len())),
                    ),
            )
            .child(
                div()
                    .id("clipboard-close")
                    .w(px(sp(36.0)))
                    .h(px(sp(36.0)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0xFFFFFF00))
                    .track_focus(&close_focus)
                    .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                    .cursor(gpui::CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.perform_action(ClipboardAction::Close, None, cx);
                    }))
                    .child(ui_kit::icon(icons::CLOSE, 16.0, rgb(pal.text.to_rgb_u32()))),
            )
    }

    fn render_row(
        &self,
        item: &ClipboardItem,
        index: usize,
        visible_index: usize,
        now: u64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = crate::theme::palette();
        let is_selected = self.list.selected == Some(index);
        let is_hovered = self.hovered == Some(index);
        let background = if is_selected {
            pal.selected
        } else if is_hovered {
            pal.hover
        } else {
            pal.card
        };
        let item_id = item.id;
        let item_kind = item.kind;
        let quick_badge = quick_paste_badge(visible_index);
        let title = row_title(item);
        let meta = row_meta(item, now);
        let tile = render_item_tile(item);
        let refresh_generation = self.refresh_generation;
        let row_element = div()
            .id(("clipboard-row", item_id))
            .relative()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .rounded(px(10.0))
            .bg(rgb(background.to_rgb_u32()))
            .cursor(gpui::CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.list_focus, cx);
                    this.select_row(index, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                let click_count = match event {
                    gpui::ClickEvent::Mouse(event) => event.up.click_count,
                    _ => 0,
                };
                if should_paste_on_click(this.settings.single_click_paste, click_count) {
                    this.perform_action(ClipboardAction::Paste, Some(item_id), cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.list_focus, cx);
                    this.clear_transient_status();
                    this.list.selected = Some(index);
                    this.hovered = None;
                    this.context_menu = Some(ContextMenuState {
                        item_id,
                        position: event.position,
                        entries: context_menu_entries(item_kind),
                    });
                    this.source_menu = None;
                    this.footer_menu = None;
                    window.focus(&this.menu_focus[0], cx);
                    this.refresh_preview(cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    if !event.dragging() {
                        this.hover_row(index, event.position + window.bounds().origin, cx);
                    }
                }),
            )
            .when(is_selected, |this| {
                this.child(ui_kit::animate_selection_bar(
                    ui_kit::generated_id("clipboard-selection-bar", refresh_generation, index),
                    0.0,
                    10.0,
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.0))
                        .bg(rgb(pal.accent.to_rgb_u32())),
                ))
            })
            .child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(sp(layout::SPACE_SM)))
                    .px(px(sp(layout::SPACE_MD)))
                    .child(tile)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(sp(layout::SPACE_XS)))
                            .child(
                                div()
                                    .text_size(px(typography::CLIPBOARD_ROW_TITLE_SIZE))
                                    .line_height(px(typography::CLIPBOARD_ROW_TITLE_LINE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal.text.to_rgb_u32()))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                                    .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                                    .text_color(rgb(pal.muted.to_rgb_u32()))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(meta),
                            ),
                    )
                    .when(item.pinned, |this| {
                        this.child(
                            div()
                                .h(px(sp(22.0)))
                                .px(px(sp(6.0)))
                                .gap(px(sp(3.0)))
                                .rounded(px(layout::RADIUS_SMALL))
                                .bg(rgb(pal.accent_soft.to_rgb_u32()))
                                .flex()
                                .items_center()
                                .text_size(px(typography::CLIPBOARD_COUNT_SIZE))
                                .line_height(px(typography::CLIPBOARD_COUNT_LINE))
                                .text_color(rgb(pal.accent_text.to_rgb_u32()))
                                .child(ui_kit::icon(
                                    icons::PIN,
                                    11.0,
                                    rgb(pal.accent_text.to_rgb_u32()),
                                ))
                                .child("钉住"),
                        )
                    })
                    .when_some(quick_badge, |this, badge| {
                        this.child(
                            div()
                                .h(px(sp(22.0)))
                                .min_w(px(sp(22.0)))
                                .px(px(sp(5.0)))
                                .rounded(px(6.0))
                                .bg(rgb(pal.keycap.to_rgb_u32()))
                                .border_1()
                                .border_color(rgb(pal.hairline.to_rgb_u32()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(typography::CLIPBOARD_KEYCAP_SIZE))
                                .line_height(px(typography::CLIPBOARD_KEYCAP_LINE))
                                .text_color(rgb(pal.muted.to_rgb_u32()))
                                .child(badge.to_string()),
                        )
                    }),
            );
        ui_kit::animate_row_enter(
            ui_kit::generated_id("clipboard-row-enter", refresh_generation, index),
            visible_index,
            row_element,
        )
    }

    fn render_empty_state(&self, cx: &mut Context<Self>, error: bool) -> AnyElement {
        let pal = crate::theme::palette();
        let message = self.empty_message();
        let glyph = if error {
            icons::WARNING
        } else if self.list.search.trim().is_empty() && self.list.filter == ClipboardFilter::All {
            icons::CLIPBOARD
        } else {
            icons::SEARCH
        };
        let color = if error { pal.warning } else { pal.accent_text };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(sp(layout::SPACE_LG)))
            .child(
                div()
                    .w(px(320.0))
                    .max_w_full()
                    .p(px(sp(layout::SPACE_XL)))
                    .rounded(px(layout::RADIUS_MEDIUM))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.card.to_rgb_u32()))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(sp(layout::SPACE_MD)))
                    .text_center()
                    .child(
                        div()
                            .w(px(sp(44.0)))
                            .h(px(sp(44.0)))
                            .rounded_full()
                            .bg(rgb(
                                if error { pal.accent_soft } else { pal.track }.to_rgb_u32()
                            ))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ui_kit::icon(glyph, 22.0, rgb(color.to_rgb_u32()))),
                    )
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_ROW_TITLE_SIZE))
                            .line_height(px(typography::CLIPBOARD_ROW_TITLE_LINE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(message),
                    )
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                            .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(if error {
                                "请检查剪贴板服务后重试"
                            } else if message == "暂无剪贴板记录" {
                                "复制文本、图片、文件或颜色后会显示在这里"
                            } else {
                                "试试其他关键词或筛选条件"
                            }),
                    )
                    .when(error, |this| {
                        this.child(
                            div()
                                .id("clipboard-retry")
                                .h(px(sp(32.0)))
                                .px(px(sp(layout::SPACE_MD)))
                                .mt(px(sp(layout::SPACE_XS)))
                                .rounded(px(layout::RADIUS_SMALL))
                                .bg(rgb(pal.accent.to_rgb_u32()))
                                .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                                .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                                .text_color(rgb(pal.chip_on_text.to_rgb_u32()))
                                .flex()
                                .items_center()
                                .cursor(gpui::CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                                .child("重试"),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let footer_focus = self.footer_focus.clone();
        let keycap = |label: &'static str| {
            div()
                .h(px(sp(22.0)))
                .min_w(px(sp(22.0)))
                .px(px(sp(4.0)))
                .rounded(px(6.0))
                .bg(rgb(pal.keycap.to_rgb_u32()))
                .border_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(typography::CLIPBOARD_KEYCAP_SIZE))
                .line_height(px(typography::CLIPBOARD_KEYCAP_LINE))
                .text_color(rgb(pal.text.to_rgb_u32()))
                .child(label)
                .into_any_element()
        };
        div()
            .w_full()
            .h(px(footer_height_for(effective_density())))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(sp(layout::SPACE_SM)))
            .px(px(sp(layout::SPACE_MD)))
            .border_t(px(1.0))
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .text_size(px(typography::CLIPBOARD_KEYCAP_SIZE))
            .line_height(px(typography::CLIPBOARD_KEYCAP_LINE))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(if self.status.is_empty() {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(sp(3.0)))
                            .overflow_hidden()
                            .child(keycap("↑↓"))
                            .child("选择")
                            .child(keycap("↵"))
                            .child("粘贴")
                            .child(keycap("⇧↵"))
                            .child("纯文本")
                            .child(keycap("Alt+1-9"))
                            .child("快捷")
                            .child(keycap("Ctrl+P"))
                            .child("钉住")
                            .child(keycap("Esc"))
                            .child("隐藏")
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(rgb(if self.status_error {
                                pal.danger_text
                            } else {
                                pal.muted
                            }
                            .to_rgb_u32()))
                            .child(self.status.clone())
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .id("clipboard-footer-more")
                    .w(px(sp(28.0)))
                    .h(px(sp(28.0)))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(layout::RADIUS_SMALL))
                    .border_1()
                    .border_color(rgba(0xFFFFFF00))
                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                    .track_focus(&footer_focus)
                    .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                    .cursor(gpui::CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.footer_focus, cx);
                        this.toggle_footer_menu();
                        cx.notify();
                    }))
                    .child(ui_kit::icon(icons::MORE, 15.0, rgb(pal.muted.to_rgb_u32()))),
            )
    }

    fn scrollbar_geometry(&self) -> Option<ScrollbarGeometry> {
        let (_, content_height) = self.list_geometry(now_ms());
        ui_kit::vertical_scrollbar(
            self.list_viewport_height,
            self.list_viewport_height,
            content_height,
            self.list_scroll_pixels,
        )
    }

    fn render_search(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let focus_handle = self.focus_handle.clone();
        let focused = self.focus_handle.is_focused(window);
        let density = effective_density();
        div()
            .w_full()
            .h(px(search_block_height_for(density)))
            .flex_shrink_0()
            .px(px(density_space(density, layout::SPACE_MD)))
            .pt(px(density_space(density, layout::SPACE_MD)))
            .pb(px(density_space(density, layout::SPACE_SM)))
            .child(
                div()
                    .id("clipboard-search")
                    .h(px(search_height_for(density)))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(density_space(density, layout::SPACE_MD)))
                    .gap(px(density_space(density, layout::SPACE_SM)))
                    .rounded(px(10.0))
                    .bg(rgb(
                        if focused { pal.accent_soft } else { pal.field }.to_rgb_u32()
                    ))
                    .border_1()
                    .border_color(rgb(
                        if focused { pal.accent } else { pal.hairline }.to_rgb_u32()
                    ))
                    .track_focus(&focus_handle)
                    .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                    .cursor(gpui::CursorStyle::IBeam)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, window, cx| {
                            window.focus(&focus_handle, cx);
                        }),
                    )
                    .child(ui_kit::icon(
                        icons::SEARCH,
                        17.0,
                        rgb(pal.muted.to_rgb_u32()),
                    ))
                    .child(ClipboardInputElement {
                        entity: cx.weak_entity(),
                    }),
            )
    }

    fn render_filters(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let filters = CLIPBOARD_FILTERS;
        let focus_handles = self.filter_focus.clone();
        let source_focus = self.source_focus.clone();
        let source_menu_open = self.source_menu.is_some();
        let source_label = self
            .list
            .source_app_filter
            .clone()
            .unwrap_or_else(|| "全部来源".to_owned());
        let source_active = self.list.source_app_filter.is_some();
        div()
            .w_full()
            .h(px(filter_block_height_for(effective_density())))
            .flex_shrink_0()
            .px(px(sp(layout::SPACE_MD)))
            .pb(px(sp(layout::SPACE_MD)))
            .child(
                div()
                    .h(px(sp(36.0)))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(sp(6.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .p(px(sp(3.0)))
                            .rounded_full()
                            .bg(rgb(pal.track.to_rgb_u32()))
                            .flex()
                            .items_center()
                            .gap(px(sp(3.0)))
                            .children(filters.into_iter().enumerate().map(
                                |(index, (filter, label))| {
                                    let active = self.list.filter == filter;
                                    div()
                                        .id(label)
                                        .h(px(sp(30.0)))
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(layout::RADIUS_SMALL))
                                        .border_1()
                                        .border_color(rgba(0xFFFFFF00))
                                        .bg(rgb(if active { pal.chip_on } else { pal.track }
                                            .to_rgb_u32()))
                                        .hover(|style| {
                                            style.bg(rgb(if active {
                                                pal.chip_on
                                            } else {
                                                pal.hover
                                            }
                                            .to_rgb_u32()))
                                        })
                                        .text_size(px(typography::CLIPBOARD_COUNT_SIZE))
                                        .line_height(px(typography::CLIPBOARD_COUNT_LINE))
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(rgb(if active {
                                            pal.chip_on_text
                                        } else {
                                            pal.muted
                                        }
                                        .to_rgb_u32()))
                                        .track_focus(&focus_handles[index])
                                        .focus_visible(|style| {
                                            style.border_color(rgb(pal.accent.to_rgb_u32()))
                                        })
                                        .cursor(gpui::CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.list.set_filter(filter);
                                            this.list_scroll_pixels = 0.0;
                                            this.reset_hover_gate();
                                            this.refresh(cx);
                                        }))
                                        .child(label)
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("clipboard-source-filter")
                            .w(px(104.0))
                            .h(px(sp(34.0)))
                            .flex_shrink_0()
                            .px(px(sp(8.0)))
                            .flex()
                            .items_center()
                            .gap(px(sp(4.0)))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(rgb(if source_menu_open || source_active {
                                pal.accent
                            } else {
                                pal.hairline
                            }
                            .to_rgb_u32()))
                            .bg(rgb(if source_menu_open {
                                pal.field_hover
                            } else {
                                pal.field
                            }
                            .to_rgb_u32()))
                            .hover(|style| style.bg(rgb(pal.field_hover.to_rgb_u32())))
                            .track_focus(&source_focus)
                            .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                            .cursor(gpui::CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.focus(&this.source_focus, cx);
                                this.toggle_source_menu();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(px(typography::CLIPBOARD_COUNT_SIZE))
                                    .line_height(px(typography::CLIPBOARD_COUNT_LINE))
                                    .text_color(rgb(if source_active {
                                        pal.accent_text
                                    } else {
                                        pal.muted
                                    }
                                    .to_rgb_u32()))
                                    .child(source_label),
                            )
                            .child(ui_kit::icon(
                                icons::CHEVRON_DOWN,
                                12.0,
                                rgb(if source_active {
                                    pal.accent_text
                                } else {
                                    pal.muted
                                }
                                .to_rgb_u32()),
                            )),
                    ),
            )
    }

    fn render_context_menu(
        &self,
        menu: ContextMenuState,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = crate::theme::palette();
        let pinned = self
            .list
            .visible_items()
            .iter()
            .find(|item| item.id == menu.item_id)
            .is_some_and(|item| item.pinned);
        let entries = menu.entries.clone();
        let focus_handles = self.menu_focus.clone();
        let density = effective_density();
        let menu_height = context_menu_height_for(entries.len(), density);
        let (x, y) = context_menu_position_for(
            menu.position,
            window.bounds().size.width.as_f32(),
            window.bounds().size.height.as_f32(),
            menu_height,
        );
        div()
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(CONTEXT_MENU_WIDTH))
            .h(px(menu_height))
            .p(px(density_space(density, 4.0)))
            .rounded(px(layout::RADIUS_MEDIUM))
            .bg(rgb(pal.sidebar.to_rgb_u32()))
            .border_1()
            .border_color(rgb(pal.hairline_strong.to_rgb_u32()))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(entries.into_iter().enumerate().map(|(index, entry)| {
                let (label, glyph, shortcut, color) =
                    context_menu_entry_presentation(entry, pinned);
                let focus_handle = &focus_handles[index.min(focus_handles.len() - 1)];
                div()
                    .id(("clipboard-menu-item", index))
                    .h(px(context_menu_item_height_for(density)))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(density_space(density, layout::SPACE_SM)))
                    .gap(px(density_space(density, layout::SPACE_SM)))
                    .rounded(px(layout::RADIUS_SMALL))
                    .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                    .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                    .text_color(rgb(color.to_rgb_u32()))
                    .border_1()
                    .border_color(rgba(0xFFFFFF00))
                    .hover(|style| style.bg(rgb(pal.selected.to_rgb_u32())))
                    .track_focus(focus_handle)
                    .focus_visible(|style| style.border_color(rgb(pal.accent.to_rgb_u32())))
                    .cursor(gpui::CursorStyle::PointingHand)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.activate_menu_action(index, cx)),
                    )
                    .child(ui_kit::icon(glyph, 14.0, rgb(color.to_rgb_u32())))
                    .child(div().flex_1().child(label))
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_KEYCAP_SIZE))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(shortcut),
                    )
            }))
    }

    fn render_source_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let apps = self.list.source_apps();
        let option_count = apps.len() + 1;
        let highlighted = self
            .source_menu
            .unwrap_or(0)
            .min(option_count.saturating_sub(1));
        let density = effective_density();
        let menu_height = (option_count as f32 * source_menu_item_height_for(density)
            + context_menu_padding_for(density))
        .min(SOURCE_MENU_MAX_HEIGHT);
        let window_width = window.bounds().size.width.as_f32();
        let window_height = window.bounds().size.height.as_f32();
        let x = (window_width - SOURCE_MENU_WIDTH - 12.0).max(CONTEXT_MENU_MARGIN);
        let preferred_y = list_top_for(density) + density_space(density, 2.0);
        let y = preferred_y
            .min((window_height - menu_height - CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_MARGIN));
        let options: Vec<Option<String>> = std::iter::once(None)
            .chain(apps.into_iter().map(Some))
            .collect();
        div()
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(SOURCE_MENU_WIDTH))
            .h(px(menu_height))
            .p(px(density_space(density, 4.0)))
            .rounded(px(layout::RADIUS_MEDIUM))
            .bg(rgb(pal.sidebar.to_rgb_u32()))
            .border_1()
            .border_color(rgb(pal.hairline_strong.to_rgb_u32()))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("clipboard-source-menu-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(options.into_iter().enumerate().map(|(index, option)| {
                        let selected = self.list.source_app_filter == option;
                        let is_highlighted = index == highlighted;
                        let label = option.clone().unwrap_or_else(|| "全部来源".to_owned());
                        div()
                            .id(("clipboard-source-option", index))
                            .h(px(source_menu_item_height_for(density)))
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(density_space(density, layout::SPACE_SM)))
                            .px(px(density_space(density, layout::SPACE_SM)))
                            .rounded(px(layout::RADIUS_SMALL))
                            .bg(rgb(if is_highlighted {
                                pal.selected
                            } else {
                                pal.sidebar
                            }
                            .to_rgb_u32()))
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .cursor(gpui::CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.source_menu = None;
                                this.list.set_source_app_filter(option.clone());
                                this.list_scroll_pixels = 0.0;
                                this.reset_hover_gate();
                                window.focus(&this.source_focus, cx);
                                this.refresh(cx);
                            }))
                            .child(
                                div()
                                    .w(px(14.0))
                                    .flex()
                                    .items_center()
                                    .when(selected, |this| {
                                        this.child(ui_kit::icon(
                                            icons::CHECK,
                                            12.0,
                                            rgb(pal.accent_text.to_rgb_u32()),
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                                    .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                                    .text_color(rgb(if selected {
                                        pal.accent_text
                                    } else {
                                        pal.text
                                    }
                                    .to_rgb_u32()))
                                    .child(label),
                            )
                    })),
            )
    }

    fn render_footer_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let entries = [HistoryTransfer::Export, HistoryTransfer::Import];
        let highlighted = self
            .footer_menu
            .unwrap_or(0)
            .min(entries.len().saturating_sub(1));
        let density = effective_density();
        let menu_height = entries.len() as f32 * footer_menu_item_height_for(density)
            + context_menu_padding_for(density);
        let window_width = window.bounds().size.width.as_f32();
        let window_height = window.bounds().size.height.as_f32();
        let x = (window_width - FOOTER_MENU_WIDTH - 12.0).max(CONTEXT_MENU_MARGIN);
        let y = (window_height
            - footer_height_for(density)
            - menu_height
            - density_space(density, 4.0))
        .max(CONTEXT_MENU_MARGIN);
        div()
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(FOOTER_MENU_WIDTH))
            .h(px(menu_height))
            .p(px(density_space(density, 4.0)))
            .rounded(px(layout::RADIUS_MEDIUM))
            .bg(rgb(pal.sidebar.to_rgb_u32()))
            .border_1()
            .border_color(rgb(pal.hairline_strong.to_rgb_u32()))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(entries.into_iter().enumerate().map(|(index, kind)| {
                let (label, glyph) = match kind {
                    HistoryTransfer::Export => ("导出历史…", icons::SAVE),
                    HistoryTransfer::Import => ("导入历史…", icons::FOLDER),
                };
                let is_highlighted = index == highlighted;
                div()
                    .id(("clipboard-footer-menu-item", index))
                    .h(px(footer_menu_item_height_for(density)))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(density_space(density, layout::SPACE_SM)))
                    .px(px(density_space(density, layout::SPACE_SM)))
                    .rounded(px(layout::RADIUS_SMALL))
                    .bg(rgb(if is_highlighted {
                        pal.selected
                    } else {
                        pal.sidebar
                    }
                    .to_rgb_u32()))
                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                    .cursor(gpui::CursorStyle::PointingHand)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.footer_menu = None;
                        window.focus(&this.footer_focus, cx);
                        this.start_history_transfer(kind, cx);
                    }))
                    .child(ui_kit::icon(glyph, 14.0, rgb(pal.text.to_rgb_u32())))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                            .line_height(px(typography::CLIPBOARD_ROW_META_LINE))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(label),
                    )
            }))
    }
}

struct ClipboardPreview {
    item: ClipboardItem,
    text: Option<String>,
    ocr: OcrUiState,
    ocr_copied: bool,
    show_generation: u64,
    visible: bool,
    preview_scroll: gpui::ScrollHandle,
    ocr_scroll: gpui::ScrollHandle,
    preview_scroll_drag: Option<ScrollbarDrag>,
    ocr_scroll_drag: Option<ScrollbarDrag>,
    preview_scrollbar_hovered: bool,
    ocr_scrollbar_hovered: bool,
    scroll_probe: bool,
}

impl ClipboardPreview {
    fn begin_ocr(&mut self, cx: &mut Context<Self>) {
        let item_id = self.item.id;
        if self.item.kind != ClipboardKind::Image || !self.ocr.begin(item_id) {
            return;
        }
        self.ocr_copied = false;
        cx.notify();
        if let Some(main) = window_handle() {
            let _ = main.update(cx, |view, _, cx| view.start_ocr(item_id, cx));
        }
    }

    fn pin_to_desktop(&mut self, cx: &mut Context<Self>) {
        let item_id = self.item.id;
        if !can_pin_to_desktop(self.item.kind) {
            return;
        }
        if let Some(main) = window_handle() {
            let _ = main.update(cx, |view, _, cx| {
                view.perform_action(ClipboardAction::PinToDesktop, Some(item_id), cx);
            });
        }
    }

    fn render_pin_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let pal = crate::theme::palette();
        let density = effective_density();
        let panel_sp = |value: f32| density_space(density, value);
        div()
            .id("clipboard-preview-pin")
            .h(px(panel_sp(28.0)))
            .px(px(panel_sp(8.0)))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(panel_sp(4.0)))
            .rounded(px(7.0))
            .border_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.field.to_rgb_u32()))
            .hover(|style| style.bg(rgb(pal.field_hover.to_rgb_u32())))
            .cursor(gpui::CursorStyle::PointingHand)
            .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
            .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .on_click(cx.listener(|this, _, _, cx| this.pin_to_desktop(cx)))
            .child(ui_kit::icon(
                icons::PIN,
                12.0,
                rgb(pal.accent_text.to_rgb_u32()),
            ))
            .child("钉在桌面")
            .into_any_element()
    }

    fn render_scrollbar_overlay(
        &self,
        handle: gpui::ScrollHandle,
        scrollbar_id: &'static str,
        hit_id: &'static str,
        geometry: ui_kit::ScrollbarGeometry,
        viewport_height: f32,
        active: bool,
        ocr: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grab_offset = geometry.thumb_top;
        let handle_down = handle.clone();
        let handle_move = handle;
        div()
            .id(hit_id)
            .absolute()
            .right(px(0.0))
            .top(px(0.0))
            .w(px(ui_kit::SCROLLBAR_HIT_WIDTH))
            .h(px(viewport_height))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let target = if ocr {
                    &mut this.ocr_scrollbar_hovered
                } else {
                    &mut this.preview_scrollbar_hovered
                };
                if *target != *hovered {
                    *target = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let bounds = handle_down.bounds();
                    let pointer_y = event.position.y.as_f32() - bounds.top().as_f32();
                    let drag = ScrollbarDrag {
                        grab_offset: (pointer_y - grab_offset).clamp(0.0, geometry.thumb_height),
                    };
                    if ocr {
                        this.ocr_scroll_drag = Some(drag);
                    } else {
                        this.preview_scroll_drag = Some(drag);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let drag = if ocr {
                    this.ocr_scroll_drag
                } else {
                    this.preview_scroll_drag
                };
                if let Some(drag) = drag {
                    let bounds = handle_move.bounds();
                    let pointer_y = event.position.y.as_f32() - bounds.top().as_f32();
                    set_scroll_handle_from_pointer(&handle_move, pointer_y, drag.grab_offset);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let drag = if ocr {
                        this.ocr_scroll_drag.take()
                    } else {
                        this.preview_scroll_drag.take()
                    };
                    if drag.is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(ui_kit::render_scrollbar(
                scrollbar_id,
                geometry,
                viewport_height,
                active,
            ))
            .into_any_element()
    }

    fn render_ocr_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let pal = crate::theme::palette();
        let density = effective_density();
        let panel_sp = |value: f32| density_space(density, value);
        let button_style = |element: gpui::Stateful<gpui::Div>| {
            element
                .h(px(panel_sp(28.0)))
                .px(px(panel_sp(8.0)))
                .flex()
                .items_center()
                .gap(px(panel_sp(4.0)))
                .rounded(px(7.0))
                .border_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .bg(rgb(pal.field.to_rgb_u32()))
                .hover(|style| style.bg(rgb(pal.field_hover.to_rgb_u32())))
                .cursor(gpui::CursorStyle::PointingHand)
                .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                .text_color(rgb(pal.text.to_rgb_u32()))
        };
        match &self.ocr.status {
            OcrStatus::Idle => button_style(
                div()
                    .id("clipboard-preview-ocr-start")
                    .on_click(cx.listener(|this, _, _, cx| this.begin_ocr(cx))),
            )
            .child(ui_kit::icon(
                icons::TEXT,
                12.0,
                rgb(pal.accent_text.to_rgb_u32()),
            ))
            .child("识别图片文字")
            .into_any_element(),
            OcrStatus::Loading => div()
                .h(px(panel_sp(28.0)))
                .flex()
                .items_center()
                .gap(px(panel_sp(layout::SPACE_SM)))
                .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                .text_color(rgb(pal.muted.to_rgb_u32()))
                .child(ui_kit::spinner(16.0))
                .child("正在识别图片文字…")
                .into_any_element(),
            OcrStatus::Error(message) => div()
                .flex()
                .flex_col()
                .gap(px(panel_sp(layout::SPACE_XS)))
                .child(
                    div()
                        .max_h(px(panel_sp(38.0)))
                        .overflow_hidden()
                        .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                        .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                        .text_color(rgb(pal.danger_text.to_rgb_u32()))
                        .child(message.clone()),
                )
                .child(
                    button_style(
                        div()
                            .id("clipboard-preview-ocr-retry")
                            .on_click(cx.listener(|this, _, _, cx| this.begin_ocr(cx))),
                    )
                    .child(ui_kit::icon(
                        icons::REFRESH,
                        12.0,
                        rgb(pal.text.to_rgb_u32()),
                    ))
                    .child("重试"),
                )
                .into_any_element(),
            OcrStatus::Success(text) => {
                let copy_text = text.clone();
                let text_for_view = text.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(panel_sp(layout::SPACE_XS)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(panel_sp(layout::SPACE_SM)))
                            .child(
                                div()
                                    .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                                    .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                                    .text_color(rgb(pal.muted.to_rgb_u32()))
                                    .child("识别文字"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(panel_sp(6.0)))
                                    .when(self.ocr_copied, |this| {
                                        this.child(
                                            div()
                                                .text_size(px(
                                                    typography::CLIPBOARD_PREVIEW_CAPTION_SIZE,
                                                ))
                                                .line_height(px(
                                                    typography::CLIPBOARD_PREVIEW_CAPTION_LINE,
                                                ))
                                                .text_color(rgb(pal.accent_text.to_rgb_u32()))
                                                .child("已复制"),
                                        )
                                    })
                                    .child(
                                        button_style(
                                            div().id("clipboard-preview-ocr-copy").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(
                                                        GpuiClipboardItem::new_string(
                                                            copy_text.clone(),
                                                        ),
                                                    );
                                                    this.ocr_copied = true;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(ui_kit::icon(
                                            icons::COPY,
                                            12.0,
                                            rgb(pal.text.to_rgb_u32()),
                                        ))
                                        .child("复制文字"),
                                    ),
                            ),
                    )
                    .child({
                        let handle = self.ocr_scroll.clone();
                        let ocr_height = panel_sp(64.0);
                        let (scrollbar, viewport_height) =
                            scroll_handle_geometry(&handle, ocr_height);
                        let mut panel = div()
                            .relative()
                            .w_full()
                            .h(px(ocr_height))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(rgb(pal.hairline.to_rgb_u32()))
                            .bg(rgb(pal.card.to_rgb_u32()))
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("clipboard-preview-ocr-scroll")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&handle)
                                    .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                                    .p(px(panel_sp(6.0)))
                                    .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                                    .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                                    .text_color(rgb(pal.text.to_rgb_u32()))
                                    .child(text_for_view),
                            );
                        if let Some(geometry) = scrollbar {
                            panel = panel.child(self.render_scrollbar_overlay(
                                handle,
                                "clipboard-preview-ocr-scrollbar",
                                "clipboard-preview-ocr-scrollbar-hit",
                                geometry,
                                viewport_height,
                                self.ocr_scrollbar_hovered || self.ocr_scroll_drag.is_some(),
                                true,
                                cx,
                            ));
                        }
                        panel.into_any_element()
                    })
                    .into_any_element()
            }
        }
    }
}

impl Render for ClipboardPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let density = effective_density();
        let preview_sp = |value: f32| density_space(density, value);
        if self.scroll_probe {
            self.scroll_probe = false;
            let entity = cx.entity();
            let entity_id = entity.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(entity_id));
        }
        let title = row_title(&self.item);
        let meta = row_meta(&self.item, now_ms());
        let body = preview_body(&self.item, self.text.as_deref());
        let color = item_color(&self.item);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(preview_sp(layout::SPACE_LG)))
            .gap(px(preview_sp(layout::SPACE_SM)))
            .font(typography::font(FontWeight::NORMAL))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(rgb(pal.bg_top.to_rgb_u32()), 0.0),
                gpui::linear_color_stop(rgb(pal.bg_bottom.to_rgb_u32()), 1.0),
            ))
            .border_1()
            .border_color(rgb(pal.hairline_strong.to_rgb_u32()))
            .rounded(px(layout::RADIUS_PREVIEW))
            .shadow(vec![gpui::BoxShadow {
                color: rgba(0x00000059).into(),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(18.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(preview_sp(2.0)))
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                            .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(meta),
                    )
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_ROW_TITLE_SIZE))
                            .line_height(px(typography::CLIPBOARD_ROW_TITLE_LINE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    ),
            )
            .child(if let Some(color) = color {
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(px(preview_sp(layout::SPACE_MD)))
                    .rounded(px(layout::RADIUS_MEDIUM))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.card.to_rgb_u32()))
                    .flex()
                    .flex_col()
                    .gap(px(preview_sp(layout::SPACE_MD)))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .rounded(px(layout::RADIUS_SMALL))
                            .bg(color.to_rgba())
                            .border_1()
                            .border_color(rgb(pal.hairline_strong.to_rgb_u32())),
                    )
                    .child(
                        div()
                            .text_size(px(typography::CLIPBOARD_PREVIEW_BODY_SIZE))
                            .line_height(px(typography::CLIPBOARD_PREVIEW_BODY_LINE))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(self.item.color_hex.clone()),
                    )
                    .into_any_element()
            } else if self.item.kind == ClipboardKind::Image {
                let item = self.item.clone();
                let fallback_item = item.clone();
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(layout::RADIUS_MEDIUM))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.card.to_rgb_u32()))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(clipboard_image(
                                item.image_path.as_deref(),
                                ObjectFit::Contain,
                                move || image_placeholder(&fallback_item, false),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(preview_sp(layout::SPACE_SM)))
                            .px(px(preview_sp(layout::SPACE_MD)))
                            .py(px(preview_sp(layout::SPACE_SM)))
                            .border_t(px(1.0))
                            .border_color(rgb(pal.hairline.to_rgb_u32()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(typography::CLIPBOARD_PREVIEW_CAPTION_SIZE))
                                    .line_height(px(typography::CLIPBOARD_PREVIEW_CAPTION_LINE))
                                    .text_color(rgb(pal.muted.to_rgb_u32()))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(format!(
                                        "{} × {} · {}",
                                        item.image_width,
                                        item.image_height,
                                        if item.image_file.is_empty() {
                                            "剪贴板历史"
                                        } else {
                                            &item.image_file
                                        }
                                    )),
                            )
                            .child(self.render_pin_button(cx)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .w_full()
                            .child(self.render_ocr_panel(cx)),
                    )
                    .into_any_element()
            } else {
                let handle = self.preview_scroll.clone();
                let (scrollbar, viewport_height) = scroll_handle_geometry(&handle, 0.0);
                let mut panel = div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(layout::RADIUS_MEDIUM))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.card.to_rgb_u32()))
                    .overflow_hidden()
                    .child(
                        div()
                            .id("clipboard-preview-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&handle)
                            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                            .p(px(preview_sp(layout::SPACE_MD)))
                            .text_size(px(typography::CLIPBOARD_PREVIEW_BODY_SIZE))
                            .line_height(px(typography::CLIPBOARD_PREVIEW_BODY_LINE))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(body),
                    );
                if let Some(geometry) = scrollbar {
                    panel = panel.child(self.render_scrollbar_overlay(
                        handle,
                        "clipboard-preview-scrollbar",
                        "clipboard-preview-scrollbar-hit",
                        geometry,
                        viewport_height,
                        self.preview_scrollbar_hovered || self.preview_scroll_drag.is_some(),
                        false,
                        cx,
                    ));
                }
                panel.into_any_element()
            });
        ui_kit::animate_show_slide_x(self.show_generation, root)
    }
}

impl ClipboardWindow {
    fn shaped_search_line(&self, window: &Window) -> gpui::ShapedLine {
        let pal = crate::theme::palette();
        let text = if self.list.search.is_empty() {
            "搜索剪贴板历史…".to_owned()
        } else {
            self.list.search.clone()
        };
        let color = if self.list.search.is_empty() {
            Hsla::from(rgb(pal.muted.to_rgb_u32()))
        } else {
            Hsla::from(rgb(pal.text.to_rgb_u32()))
        };
        let runs = search_text_runs(&text, self.marked_text.clone(), color);
        window.text_system().shape_line(
            SharedString::from(text),
            px(typography::CLIPBOARD_SEARCH_SIZE),
            &runs,
            None,
        )
    }
}

fn search_text_runs(text: &str, marked_text: Option<Range<usize>>, color: Hsla) -> Vec<TextRun> {
    let run = TextRun {
        len: text.len(),
        font: typography::font(FontWeight::NORMAL),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let Some(marked_text) = marked_text
        .filter(|range| range.start < range.end && range.end <= text.encode_utf16().count())
    else {
        return vec![run];
    };
    let marked_text = utf16_range_to_bytes(text, marked_text);
    let mut runs = Vec::new();
    for (range, underline) in [
        (0..marked_text.start, None),
        (
            marked_text.clone(),
            Some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.0),
                wavy: false,
            }),
        ),
        (marked_text.end..text.len(), None),
    ] {
        if range.is_empty() {
            continue;
        }
        runs.push(TextRun {
            len: range.end - range.start,
            underline,
            ..run.clone()
        });
    }
    runs
}

fn horizontal_scroll_for_focus(
    content_width: f32,
    viewport_width: f32,
    caret_x: f32,
    selection: Option<(f32, f32)>,
    current_scroll: f32,
    padding: f32,
) -> f32 {
    let viewport_width = viewport_width.max(1.0);
    let padding = padding.max(0.0);
    let max_scroll = (content_width - viewport_width).max(0.0);
    let mut scroll = current_scroll.clamp(0.0, max_scroll);
    let inner_width = (viewport_width - padding * 2.0).max(1.0);
    let (target_start, target_end) = match selection {
        Some((start, end)) if (end - start).abs() <= inner_width => {
            (start.min(end), start.max(end))
        }
        _ => (caret_x, caret_x),
    };
    if target_start < scroll + padding {
        scroll = target_start - padding;
    } else if target_end > scroll + viewport_width - padding {
        scroll = target_end - viewport_width + padding;
    }
    scroll.clamp(0.0, max_scroll)
}

fn should_defer_key_during_composition(composing: bool, key: &str) -> bool {
    composing && matches!(key, "enter" | "escape" | "tab")
}

struct ClipboardInputElement {
    entity: gpui::WeakEntity<ClipboardWindow>,
}

struct ClipboardInputPaintState {
    line: ShapedLine,
    scroll_x: f32,
    selection: Option<(f32, f32)>,
    caret_index: usize,
    focused: bool,
    line_height: Pixels,
}

impl Element for ClipboardInputElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<ClipboardInputPaintState>;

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
        let pal = crate::theme::palette();
        let view = self.entity.upgrade()?;
        let (text, query_empty, selection, marked_text, focused, current_scroll) = {
            let view = view.read(cx);
            (
                if view.list.search.is_empty() {
                    "搜索剪贴板历史…".to_owned()
                } else {
                    view.list.search.clone()
                },
                view.list.search.is_empty(),
                view.selection.clone(),
                view.marked_text.clone(),
                view.focus_handle.is_focused(window),
                view.search_scroll_x,
            )
        };
        let color = if query_empty {
            Hsla::from(rgb(pal.muted.to_rgb_u32()))
        } else {
            Hsla::from(rgb(pal.text.to_rgb_u32()))
        };
        let runs = search_text_runs(&text, marked_text, color);
        let line = window.text_system().shape_line(
            SharedString::from(text),
            px(typography::CLIPBOARD_SEARCH_SIZE),
            &runs,
            None,
        );
        let caret_index = selection.end;
        let caret_x = line.x_for_index(caret_index).as_f32();
        let selection_bounds = (!selection.is_empty()).then(|| {
            (
                line.x_for_index(selection.start).as_f32(),
                line.x_for_index(selection.end).as_f32(),
            )
        });
        let scroll_x = horizontal_scroll_for_focus(
            if query_empty {
                0.0
            } else {
                line.width().as_f32()
            },
            bounds.size.width.as_f32(),
            caret_x,
            selection_bounds,
            current_scroll,
            density_space(effective_density(), 6.0),
        );
        let _ = view.update(cx, |view, _| {
            view.search_text_bounds = Some(bounds);
            view.search_scroll_x = scroll_x;
        });
        Some(ClipboardInputPaintState {
            line,
            scroll_x,
            selection: selection_bounds,
            caret_index,
            focused,
            line_height: px(typography::CLIPBOARD_SEARCH_LINE),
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
        let pal = crate::theme::palette();
        let Some(entity) = self.entity.upgrade() else {
            return;
        };
        let focus_handle = entity.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx);
        let Some(state) = state.take() else {
            return;
        };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let origin = bounds.origin
                + point(
                    px(-state.scroll_x),
                    px(((bounds.size.height - state.line_height) / 2.0).as_f32()),
                );
            if state.focused {
                if let Some((start, end)) = state.selection {
                    window.paint_quad(fill(
                        Bounds::from_corners(
                            origin + point(px(start), px(0.0)),
                            origin + point(px(end), state.line_height),
                        ),
                        rgba(pal.accent.with_alpha(0x55)),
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
                    rgb(pal.accent.to_rgb_u32()),
                ));
            }
        });
    }
}

impl EntityInputHandler for ClipboardWindow {
    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        true
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let utf16_len = self.list.search.encode_utf16().count();
        let range = range.start.min(utf16_len)..range.end.min(utf16_len);
        if range.start > range.end {
            return None;
        }
        *adjusted_range = Some(range.clone());
        let start = utf16_offset_to_byte(&self.list.search, range.start);
        let end = utf16_offset_to_byte(&self.list.search, range.end);
        Some(self.list.search.get(start..end)?.to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: byte_to_utf16(&self.list.search, self.selection.start)
                ..byte_to_utf16(&self.list.search, self.selection.end),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_text.clone()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.list.search.clone();
        let replacement = range
            .clone()
            .or(self.marked_text.clone())
            .unwrap_or_else(|| utf16_range(self.selection.clone(), &before));
        let start = utf16_offset_to_byte(&before, replacement.start);
        let end = utf16_offset_to_byte(&before, replacement.end);
        let mut next = before.clone();
        next.replace_range(start..end, &text.replace(['\r', '\n'], " "));
        if next != before {
            self.record_search_undo();
        }
        self.replace_search_range(range, text, None, false, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.marked_text.is_none() {
            let before = self.list.search.clone();
            let replacement = range
                .clone()
                .or_else(|| Some(utf16_range(self.selection.clone(), &before)))
                .unwrap_or_default();
            let start = utf16_offset_to_byte(&before, replacement.start);
            let end = utf16_offset_to_byte(&before, replacement.end);
            let mut next = before.clone();
            next.replace_range(start..end, &new_text.replace(['\r', '\n'], " "));
            if next != before {
                self.record_search_undo();
            }
        }
        self.replace_search_range(range, new_text, new_selected_range, true, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if range_utf16.start > range_utf16.end {
            return None;
        }
        let line = self.shaped_search_line(window);
        let start_byte = utf16_offset_to_byte(&self.list.search, range_utf16.start);
        let end_byte = utf16_offset_to_byte(&self.list.search, range_utf16.end);
        let scroll = px(self.search_scroll_x);
        let start_x = (line.x_for_index(start_byte) - scroll)
            .max(px(0.0))
            .min(element_bounds.size.width);
        let end_x = (line.x_for_index(end_byte) - scroll)
            .max(px(0.0))
            .min(element_bounds.size.width);
        let x = element_bounds.left() + start_x;
        let width = (end_x - start_x)
            .max(px(1.0))
            .min(element_bounds.right() - x);
        let line_height = px(typography::CLIPBOARD_SEARCH_LINE);
        Some(Bounds::new(
            point(
                x,
                element_bounds.top() + (element_bounds.size.height - line_height) / 2.0,
            ),
            size(width, line_height),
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
        point_position: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.search_text_bounds?;
        if !bounds.contains(&point_position) {
            return None;
        }
        if self.list.search.is_empty() {
            return Some(0);
        }
        let line = self.shaped_search_line(window);
        let local_x = (point_position.x - bounds.left() + px(self.search_scroll_x))
            .clamp(px(0.0), line.width());
        let byte_index = line.closest_index_for_x(local_x);
        Some(byte_to_utf16(&self.list.search, byte_index))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = utf16_offset_to_byte(&self.list.search, range_utf16.start);
        let end = utf16_offset_to_byte(&self.list.search, range_utf16.end);
        self.selection = start..end;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.list.search.encode_utf16().count())
    }

    fn text_input_editable_range(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        Some(0..self.list.search.encode_utf16().count())
    }

    fn paste(&mut self, item: GpuiClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.replace_text_in_range(None, &text.replace(['\r', '\n'], " "), window, cx);
        }
    }
}

pub(crate) fn handle_command(message: &HostMessage, bridge: &Bridge, cx: &mut AsyncApp) -> bool {
    if !recognizes_command(&message.name) {
        return false;
    }
    match message.name.as_str() {
        "clipboard.show" => show_clipboard_window(bridge.clone(), cx),
        "clipboard.toggle" => {
            let visible = window_handle().and_then(|handle| {
                handle
                    .update(cx, |_, window, _| window_shell::is_window_visible(window))
                    .ok()
            });
            match visible {
                Some(true) => hide_clipboard_window(bridge, cx),
                _ => show_clipboard_window(bridge.clone(), cx),
            }
        }
        "clipboard.hide" => hide_clipboard_window(bridge, cx),
        "clipboard.updated" => {
            if let Some(handle) = window_handle() {
                let visible = handle
                    .update(cx, |_, window, _| window_shell::is_window_visible(window))
                    .unwrap_or(false);
                if visible {
                    let settings_changed = is_clipboard_settings_payload(&message.params);
                    let _ = handle.update(cx, |view, window, cx| {
                        if settings_changed {
                            view.settings_generation = view.settings_generation.wrapping_add(1);
                            view.apply_settings(
                                ClipboardSettings::from_value(&message.params),
                                window,
                                cx,
                            );
                        }
                        view.refresh(cx);
                    });
                }
            }
        }
        _ => {}
    }
    true
}

fn show_clipboard_window(bridge: Bridge, cx: &mut AsyncApp) {
    WANTED_VISIBLE.set(true);
    if let Some(handle) = window_handle() {
        let generation = handle
            .update(cx, |view, window, cx| {
                // Appearance may have changed while hidden (including local
                // settings edits that never round-tripped through the host).
                let revision = crate::theme::appearance_revision();
                if view.appearance_revision != revision {
                    view.appearance_revision = revision;
                    view.list_viewport_height = list_viewport_height_for(
                        effective_density(),
                        window.bounds().size.height.as_f32(),
                    );
                }
                view.show_generation = view.show_generation.wrapping_add(1);
                view.visible = true;
                view.monitor = MonitorSnapshot::current();
                view.window_rect = view
                    .monitor
                    .window_rect(view.settings.width, view.settings.height);
                if view.settings.follow_mouse {
                    position_main_window(
                        window,
                        view.monitor,
                        view.settings.width,
                        view.settings.height,
                        cx,
                    );
                }
                view.shown_at = Instant::now();
                view.paste_grace_until = None;
                view.reset_hover_gate();
                view.context_menu = None;
                view.source_menu = None;
                view.footer_menu = None;
                window_shell::show_window(window);
                window.focus(&view.focus_handle, cx);
                cx.notify();
                view.show_generation
            })
            .ok();
        if let Some(generation) = generation {
            bridge.visibility(1, true);
            let _ = handle.update(cx, |view, _, cx| view.reload_on_show(false, false, cx));
            watch_focus(handle, bridge, generation, cx);
            return;
        }
        clear_window_handle();
    }
    ensure_clipboard_window(bridge, cx);
}

fn ensure_clipboard_window(bridge: Bridge, cx: &mut AsyncApp) {
    if CREATING_WINDOW.replace(true) {
        return;
    }
    let monitor = MonitorSnapshot::current();
    let rect = monitor.window_rect(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT);
    let bounds = logical_bounds(rect, monitor.scale);
    let close_bridge = bridge.clone();
    cx.spawn(async move |cx| {
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_background: WindowBackgroundAppearance::Transparent,
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_movable: true,
                ..Default::default()
            },
            move |_, cx| cx.new(move |cx| ClipboardWindow::new(bridge, cx)),
        );
        match opening.await {
            Ok(handle) => {
                WINDOW.with(|slot| *slot.borrow_mut() = Some(handle));
                let configured = handle.update(cx, |view, window, cx| {
                    view.show_generation = view.show_generation.wrapping_add(1);
                    view.visible = WANTED_VISIBLE.get();
                    view.monitor = monitor;
                    view.window_rect = rect;
                    configure_main_window(window);
                    position_main_window(
                        window,
                        monitor,
                        view.settings.width,
                        view.settings.height,
                        cx,
                    );
                    window.on_window_should_close(cx, move |window, cx| {
                        window_shell::hide_window(window);
                        WANTED_VISIBLE.set(false);
                        if let Some(handle) = window_handle() {
                            let _ = handle.update(cx, |view, _, _| {
                                view.visible = false;
                                view.show_generation = view.show_generation.wrapping_add(1);
                            });
                        }
                        hide_preview_window(&mut cx.to_async());
                        close_bridge.visibility(1, false);
                        false
                    });
                    cx.notify();
                });
                if configured.is_err() {
                    CREATING_WINDOW.set(false);
                    clear_window_handle();
                } else {
                    let created_bridge = handle
                        .read_with(cx, |view, _| view.bridge.clone())
                        .unwrap_or_default();
                    CREATING_WINDOW.set(false);
                    if WANTED_VISIBLE.get() {
                        let _ =
                            handle.update(cx, |view, _, cx| view.reload_on_show(true, true, cx));
                    } else {
                        let _ = handle.update(cx, |view, window, cx| {
                            view.visible = false;
                            window_shell::hide_window(window);
                            cx.notify();
                        });
                        created_bridge.visibility(1, false);
                    }
                }
            }
            Err(_) => CREATING_WINDOW.set(false),
        }
    })
    .detach();
}

fn hide_clipboard_window(bridge: &Bridge, cx: &mut AsyncApp) {
    WANTED_VISIBLE.set(false);
    hide_preview_window(cx);
    if let Some(handle) = window_handle() {
        if handle
            .update(cx, |view, window, cx| {
                window_shell::hide_window(window);
                view.visible = false;
                view.show_generation = view.show_generation.wrapping_add(1);
                view.context_menu = None;
                view.source_menu = None;
                view.footer_menu = None;
                view.reset_hover_gate();
                cx.notify();
            })
            .is_err()
        {
            clear_window_handle();
        }
    }
    bridge.visibility(1, false);
}

/// Re-applies theme-dependent chrome and repaints existing clipboard and
/// preview windows after `appearance.changed` was applied. Hidden windows keep
/// their state; their next render reads the new palette and density.
pub(crate) fn refresh_for_appearance(cx: &mut AsyncApp) {
    if let Some(handle) = window_handle() {
        if handle
            .update(cx, |view, window, cx| {
                window_shell::apply_titlebar_theme(window_shell::window_hwnd(window));
                view.appearance_revision = crate::theme::appearance_revision();
                view.list_viewport_height = list_viewport_height_for(
                    effective_density(),
                    window.bounds().size.height.as_f32(),
                );
                view.sync_list_scroll(now_ms());
                window.refresh();
                cx.notify();
            })
            .is_err()
        {
            clear_window_handle();
        }
    }
    if let Some(handle) = preview_handle() {
        if handle
            .update(cx, |_, window, cx| {
                window_shell::apply_titlebar_theme(window_shell::window_hwnd(window));
                window.refresh();
                cx.notify();
            })
            .is_err()
        {
            clear_preview_handle();
        }
    }
}

fn watch_focus(
    handle: WindowHandle<ClipboardWindow>,
    bridge: Bridge,
    generation: u64,
    cx: &mut AsyncApp,
) {
    cx.spawn(async move |cx| loop {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        let decision = handle.update(cx, |view, window, _| {
            if view.show_generation != generation {
                return Some(false);
            }
            if !window_shell::is_window_visible(window) {
                return Some(false);
            }
            let grace = view
                .paste_grace_until
                .is_some_and(|until| Instant::now() < until);
            if view.settings.hide_on_blur
                && !grace
                && view.shown_at.elapsed() >= Duration::from_millis(200)
                && !window.is_window_active()
            {
                return Some(true);
            }
            None
        });
        match decision {
            Ok(Some(true)) => {
                hide_clipboard_window(&bridge, cx);
                break;
            }
            Ok(Some(false)) | Err(_) => break,
            Ok(None) => {}
        }
    })
    .detach();
}

fn update_preview_window(
    item: ClipboardItem,
    text: Option<String>,
    ocr: OcrUiState,
    placement: Option<crate::clipboard_model::PreviewPlacement>,
    scale: f64,
    cx: &mut AsyncApp,
) {
    // Callers frequently invoke this from inside another window's `update`
    // closure. Updating the preview window synchronously there would re-enter
    // the App borrow and panic, which used to drop the handle and spawn a
    // duplicate preview window. Defer the preview work to the foreground
    // executor so it runs after the current effect cycle.
    cx.spawn(async move |cx| {
        update_preview_window_now(item, text, ocr, placement, scale, cx);
    })
    .detach();
}

fn update_preview_window_now(
    item: ClipboardItem,
    text: Option<String>,
    ocr: OcrUiState,
    placement: Option<crate::clipboard_model::PreviewPlacement>,
    scale: f64,
    cx: &mut AsyncApp,
) {
    // 剪贴板主窗已隐藏/关闭后，任何迟到的异步预览更新都不得再把浮窗显示到桌面上。
    if !WANTED_VISIBLE.get() {
        hide_preview_window(cx);
        return;
    }
    let Some(placement) = placement else {
        // A narrow work area must never produce a compressed preview over the
        // clipboard list. Keep the latest request so an in-flight creation is
        // hidden as soon as it finishes.
        if CREATING_PREVIEW.get() {
            PENDING_PREVIEW.with(|slot| {
                *slot.borrow_mut() = Some((item, text, ocr, None, scale));
            });
        }
        hide_preview_window(cx);
        return;
    };
    if let Some(handle) = preview_handle() {
        if handle
            .update(cx, |preview, window, cx| {
                let content_changed = preview.item.id != item.id || preview.text != text;
                let ocr_changed = preview.ocr != ocr;
                if content_changed {
                    preview.preview_scroll.set_offset(point(px(0.0), px(0.0)));
                    preview.preview_scroll_drag = None;
                    preview.preview_scrollbar_hovered = false;
                }
                if ocr_changed {
                    preview.ocr_scroll.set_offset(point(px(0.0), px(0.0)));
                    preview.ocr_scroll_drag = None;
                    preview.ocr_scrollbar_hovered = false;
                }
                preview.item = item.clone();
                preview.text = text.clone();
                if ocr_changed {
                    preview.ocr = ocr.clone();
                    preview.ocr_copied = false;
                }
                if content_changed || ocr_changed {
                    preview.scroll_probe = true;
                }
                if !preview.visible {
                    preview.show_generation = preview.show_generation.wrapping_add(1);
                }
                preview.visible = true;
                position_preview_window(window, placement.rect, scale, cx);
                cx.notify();
            })
            .is_err()
        {
            clear_preview_handle();
        } else {
            return;
        }
    }
    if CREATING_PREVIEW.replace(true) {
        PENDING_PREVIEW.with(|slot| {
            *slot.borrow_mut() = Some((item, text, ocr, Some(placement), scale));
        });
        return;
    }
    let bounds = dip_bounds(placement.rect);
    cx.spawn(async move |cx| {
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_background: WindowBackgroundAppearance::Transparent,
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_movable: false,
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|_| ClipboardPreview {
                    item,
                    text,
                    ocr,
                    ocr_copied: false,
                    show_generation: 0,
                    visible: false,
                    preview_scroll: gpui::ScrollHandle::new(),
                    ocr_scroll: gpui::ScrollHandle::new(),
                    preview_scroll_drag: None,
                    ocr_scroll_drag: None,
                    preview_scrollbar_hovered: false,
                    ocr_scrollbar_hovered: false,
                    scroll_probe: true,
                })
            },
        );
        match opening.await {
            Ok(handle) => {
                PREVIEW.with(|slot| *slot.borrow_mut() = Some(handle));
                CREATING_PREVIEW.set(false);
                if let Some((item, text, ocr, placement, scale)) =
                    PENDING_PREVIEW.with(|slot| slot.borrow_mut().take())
                {
                    update_preview_window_now(item, text, ocr, placement, scale, cx);
                } else {
                    if handle
                        .update(cx, |preview, window, cx| {
                            preview.visible = true;
                            preview.show_generation = preview.show_generation.wrapping_add(1);
                            position_preview_window(window, placement.rect, scale, cx);
                            cx.notify();
                        })
                        .is_err()
                    {
                        clear_preview_handle();
                    }
                }
            }
            Err(_) => CREATING_PREVIEW.set(false),
        }
    })
    .detach();
}

fn hide_preview_window(cx: &mut AsyncApp) {
    if CREATING_PREVIEW.get() {
        // Cancel a not-yet-created preview as well; otherwise its original
        // request could show the window after the list was hidden or cleared.
        PENDING_PREVIEW.with(|slot| {
            *slot.borrow_mut() = Some((
                ClipboardItem::default(),
                None,
                OcrUiState::default(),
                None,
                1.0,
            ));
        });
    }
    // See `update_preview_window`: never re-enter the App borrow from inside
    // another window update.
    cx.spawn(async move |cx| {
        if let Some(handle) = preview_handle() {
            if handle
                .update(cx, |preview, window, _| {
                    preview.visible = false;
                    window_shell::hide_window(window)
                })
                .is_err()
            {
                clear_preview_handle();
            }
        }
    })
    .detach();
}

fn window_handle() -> Option<WindowHandle<ClipboardWindow>> {
    WINDOW.with(|slot| *slot.borrow())
}
fn clear_window_handle() {
    WINDOW.with(|slot| *slot.borrow_mut() = None);
    CREATING_WINDOW.set(false);
}

fn preview_handle() -> Option<WindowHandle<ClipboardPreview>> {
    PREVIEW.with(|slot| *slot.borrow())
}
fn clear_preview_handle() {
    PREVIEW.with(|slot| *slot.borrow_mut() = None);
    CREATING_PREVIEW.set(false);
}

/// GPUI `WindowBounds` are logical (DIP) coordinates relative to the virtual
/// desktop and get scaled by the target display's factor when placed. Raw Win32
/// rects from [`MonitorSnapshot::window_rect`] are physical pixels, so divide
/// by the monitor scale before handing them to `open_window`; otherwise GPUI
/// scales a second time on non-100% displays and the window opens oversized
/// (and its initial placement no longer matches `position_main_window`).
fn logical_bounds(rect: Rect, scale: f64) -> Bounds<Pixels> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    Bounds::new(
        point(px((rect.x / scale) as f32), px((rect.y / scale) as f32)),
        size(
            px((rect.width / scale) as f32),
            px((rect.height / scale) as f32),
        ),
    )
}

/// Preview placement rects are already computed in DIPs by `preview_placement`,
/// which matches GPUI's logical window bounds directly.
fn dip_bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(rect.x as f32), px(rect.y as f32)),
        size(px(rect.width as f32), px(rect.height as f32)),
    )
}

/// Positions a topmost GPUI popup so that its **client** area lands on the
/// requested physical-pixel rect. Raw `SetWindowPos` takes outer-window
/// coordinates, while GPUI's layout contracts (440x560 clipboard, 292x328/180
/// preview) are client/DIP sizes. Without compensating for the invisible
/// resize frame, every call to `SetWindowPos` shrinks the content by the frame
/// thickness (16x8 px at 96 DPI), which is visible after the clipboard is
/// hidden and shown again.
#[cfg(windows)]
fn set_client_rect_topmost(
    hwnd: windows_sys::Win32::Foundation::HWND,
    client_x: i32,
    client_y: i32,
    client_w: i32,
    client_h: i32,
    flags: u32,
) {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, SetWindowPos, HWND_TOPMOST},
    };
    // Moving a window to a monitor with a different DPI makes the platform
    // deliver `WM_DPICHANGED` from inside `SetWindowPos`, and GPUI's handler
    // re-applies the system-suggested rect. When the requested rect is already
    // sized for the destination DPI, that suggestion scales it a second time
    // (e.g. 440x560 -> 352x448 at 125% -> 100%). Apply once, and if the
    // platform changed the result, recompute the frame and apply again after
    // the DPI change has settled.
    for attempt in 0..2 {
        let mut window_rect = RECT::default();
        let mut client_rect = RECT::default();
        let mut origin = POINT { x: 0, y: 0 };
        let (mut outer_x, mut outer_y, mut outer_w, mut outer_h) =
            (client_x, client_y, client_w, client_h);
        let have_metrics = unsafe { GetWindowRect(hwnd, &mut window_rect) } != 0
            && unsafe { GetClientRect(hwnd, &mut client_rect) } != 0
            && unsafe { ClientToScreen(hwnd, &mut origin) } != 0;
        if have_metrics {
            let frame_w =
                (window_rect.right - window_rect.left) - (client_rect.right - client_rect.left);
            let frame_h =
                (window_rect.bottom - window_rect.top) - (client_rect.bottom - client_rect.top);
            let frame_left = origin.x - window_rect.left;
            let frame_top = origin.y - window_rect.top;
            outer_x = client_x - frame_left;
            outer_y = client_y - frame_top;
            outer_w = client_w + frame_w;
            outer_h = client_h + frame_h;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                outer_x,
                outer_y,
                outer_w,
                outer_h,
                flags,
            );
        }
        if attempt == 0 {
            let mut actual_client = RECT::default();
            let mut actual_origin = POINT { x: 0, y: 0 };
            let matches = unsafe { GetClientRect(hwnd, &mut actual_client) } != 0
                && unsafe { ClientToScreen(hwnd, &mut actual_origin) } != 0
                && (actual_client.right - actual_client.left) == client_w
                && (actual_client.bottom - actual_client.top) == client_h
                && actual_origin.x == client_x
                && actual_origin.y == client_y;
            if matches {
                break;
            }
        }
    }
}

#[cfg(windows)]
fn position_main_window(
    window: &mut Window,
    monitor: MonitorSnapshot,
    width: f64,
    height: f64,
    cx: &mut App,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
    let Some(hwnd) = window_shell::window_hwnd(window) else {
        return;
    };
    let rect = monitor.window_rect(width, height);
    set_client_rect_topmost(
        hwnd as HWND,
        rect.x.round() as i32,
        rect.y.round() as i32,
        rect.width.round() as i32,
        rect.height.round() as i32,
        SWP_NOACTIVATE,
    );
    // Resizing through raw Win32 inside a window update prevents GPUI's
    // resize callback from re-entering App; refresh the viewport ourselves.
    window.bounds_changed(cx);
}

#[cfg(not(windows))]
fn position_main_window(
    _window: &mut Window,
    _monitor: MonitorSnapshot,
    _width: f64,
    _height: f64,
    _cx: &mut App,
) {
}

#[cfg(windows)]
fn configure_main_window(window: &Window) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };
    let Some(hwnd) = window_shell::window_hwnd(window) else {
        return;
    };
    unsafe {
        let style = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE) as isize;
        SetWindowLongPtrW(
            hwnd as _,
            GWL_EXSTYLE,
            style | WS_EX_TOOLWINDOW as isize | WS_EX_TOPMOST as isize,
        );
    }
}

#[cfg(not(windows))]
fn configure_main_window(_window: &Window) {}

#[cfg(windows)]
fn position_preview_window(window: &mut Window, rect: Rect, scale: f64, cx: &mut App) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };
    let Some(hwnd) = window_shell::window_hwnd(window) else {
        return;
    };
    unsafe {
        let style = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE) as isize;
        SetWindowLongPtrW(
            hwnd as _,
            GWL_EXSTYLE,
            style | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize | WS_EX_TOPMOST as isize,
        );
    }
    set_client_rect_topmost(
        hwnd as HWND,
        (rect.x * scale).round() as i32,
        (rect.y * scale).round() as i32,
        (rect.width * scale).round() as i32,
        (rect.height * scale).round() as i32,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    // The preview is created hidden and positioned with raw Win32 from inside
    // a window update; sync GPUI's viewport so the layout matches the resized
    // client area instead of the creation-time default.
    window.bounds_changed(cx);
}

#[cfg(not(windows))]
fn position_preview_window(_window: &mut Window, _rect: Rect, _scale: f64, _cx: &mut App) {}

#[cfg(windows)]
fn drag_threshold_pixels() -> f32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};
    unsafe { GetSystemMetrics(SM_CXDRAG).max(GetSystemMetrics(SM_CYDRAG)) as f32 }
}

#[cfg(windows)]
fn global_cursor_position() -> Point<Pixels> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut cursor = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return point(px(0.0), px(0.0));
    }
    point(px(cursor.x as f32), px(cursor.y as f32))
}

#[cfg(not(windows))]
fn drag_threshold_pixels() -> f32 {
    4.0
}

#[cfg(not(windows))]
fn global_cursor_position() -> Point<Pixels> {
    point(px(0.0), px(0.0))
}

fn hover_exceeds_origin(position: Point<Pixels>, origin: Point<Pixels>, threshold: f32) -> bool {
    (position.x - origin.x).abs() > px(threshold) || (position.y - origin.y).abs() > px(threshold)
}

impl ClipboardFilter {
    fn host_name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Text => "text",
            Self::Image => "image",
            Self::Files => "files",
            Self::Color => "color",
            Self::Pinned => "pinned",
        }
    }
}

fn clipboard_key(key: &str) -> Option<ClipboardKey> {
    match key {
        "up" => Some(ClipboardKey::Up),
        "down" => Some(ClipboardKey::Down),
        "pageup" => Some(ClipboardKey::PageUp),
        "pagedown" => Some(ClipboardKey::PageDown),
        "home" => Some(ClipboardKey::Home),
        "end" => Some(ClipboardKey::End),
        "enter" => Some(ClipboardKey::Enter),
        "delete" => Some(ClipboardKey::Delete),
        "escape" => Some(ClipboardKey::Escape),
        _ => key.chars().next().map(ClipboardKey::Character),
    }
}

fn list_geometry_for(
    items: &[&ClipboardItem],
    now: u64,
    density: Density,
) -> (Vec<ListRowGeometry>, f32) {
    let mut rows = Vec::with_capacity(items.len());
    let mut top = 0.0;
    let mut group_top = 0.0;
    let mut previous_group = None;
    let group_height = group_height_for(density);
    let row_height = row_height_for(density);
    for (index, item) in items.iter().enumerate() {
        let group = date_group(item, now);
        let group_start = previous_group != Some(group);
        if group_start {
            group_top = top;
            top += group_height;
            previous_group = Some(group);
        }
        rows.push(ListRowGeometry {
            index,
            group_top,
            group_start,
            top,
            height: row_height,
        });
        top += row_height;
    }
    (rows, top)
}

/// Comfortable-density list geometry used by existing pure tests.
#[cfg(test)]
fn list_geometry(items: &[&ClipboardItem], now: u64) -> (Vec<ListRowGeometry>, f32) {
    list_geometry_for(items, now, Density::Comfortable)
}

fn empty_history_message(
    loading: bool,
    error: bool,
    total: usize,
    has_query: bool,
    filter: ClipboardFilter,
) -> &'static str {
    if loading {
        "正在加载…"
    } else if error {
        "无法读取剪贴板历史"
    } else if !has_query && filter == ClipboardFilter::All && total == 0 {
        "暂无剪贴板记录"
    } else {
        "没有匹配的剪贴板条目"
    }
}

fn visible_row_range(rows: &[ListRowGeometry], scroll: f32, viewport: f32) -> Range<usize> {
    if rows.is_empty() {
        return 0..0;
    }
    let start = rows.partition_point(|row| row.bottom() <= scroll + 0.5);
    let end = rows.partition_point(|row| row.visible_top() < scroll + viewport.max(1.0));
    start.min(rows.len())..end.max(start.min(rows.len()) + usize::from(start < rows.len()))
}

fn scroll_handle_geometry(
    handle: &gpui::ScrollHandle,
    fallback_height: f32,
) -> (Option<ui_kit::ScrollbarGeometry>, f32) {
    let measured = handle.bounds().size.height.as_f32();
    let viewport_height = if measured > 1.0 {
        measured
    } else {
        fallback_height
    };
    let max_scroll = handle.max_offset().y.as_f32().max(0.0);
    let scroll_top = (-handle.offset().y.as_f32()).clamp(0.0, max_scroll);
    (
        ui_kit::vertical_scrollbar(
            viewport_height,
            viewport_height,
            viewport_height + max_scroll,
            scroll_top,
        ),
        viewport_height,
    )
}

fn set_scroll_handle_from_pointer(handle: &gpui::ScrollHandle, pointer_y: f32, grab_offset: f32) {
    let viewport_height = handle.bounds().size.height.as_f32();
    let max_scroll = handle.max_offset().y.as_f32().max(0.0);
    if viewport_height <= 1.0 || max_scroll <= 0.0 {
        return;
    }
    let scroll_top = (-handle.offset().y.as_f32()).clamp(0.0, max_scroll);
    let Some(geometry) = ui_kit::vertical_scrollbar(
        viewport_height,
        viewport_height,
        viewport_height + max_scroll,
        scroll_top,
    ) else {
        return;
    };
    let offset = ui_kit::scrollbar_drag_offset(
        pointer_y,
        grab_offset,
        viewport_height,
        geometry.thumb_height,
        max_scroll,
    );
    handle.set_offset(point(px(0.0), px(-offset)));
}

#[cfg(test)]
fn context_menu_position(
    pointer: Point<Pixels>,
    window_width: f32,
    window_height: f32,
) -> (f32, f32) {
    let menu_height = context_menu_height_for(
        context_menu_entries(ClipboardKind::Text).len(),
        Density::Comfortable,
    );
    context_menu_position_for(pointer, window_width, window_height, menu_height)
}

fn context_menu_position_for(
    pointer: Point<Pixels>,
    window_width: f32,
    window_height: f32,
    menu_height: f32,
) -> (f32, f32) {
    let max_x = (window_width - CONTEXT_MENU_WIDTH - CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_MARGIN);
    let max_y = (window_height - menu_height - CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_MARGIN);
    (
        (pointer.x.as_f32() - layout::SPACE_SM).clamp(CONTEXT_MENU_MARGIN, max_x),
        (pointer.y.as_f32() - layout::SPACE_SM).clamp(CONTEXT_MENU_MARGIN, max_y),
    )
}

fn context_menu_entry_presentation(
    entry: ContextMenuEntry,
    pinned: bool,
) -> (&'static str, &'static str, &'static str, ColorToken) {
    let pal = crate::theme::palette();
    match entry {
        ContextMenuEntry::Action(ClipboardAction::Paste) => {
            ("粘贴", icons::CLIPBOARD, "Enter", pal.text)
        }
        ContextMenuEntry::Action(ClipboardAction::PastePlainText) => {
            ("纯文本粘贴", icons::TEXT, "⇧↵", pal.text)
        }
        ContextMenuEntry::Action(ClipboardAction::Copy) => {
            ("复制", icons::COPY, "Ctrl+C", pal.text)
        }
        ContextMenuEntry::Action(ClipboardAction::TogglePin) => (
            if pinned { "取消钉住" } else { "钉住" },
            icons::PIN,
            "Ctrl+P",
            pal.text,
        ),
        ContextMenuEntry::Action(ClipboardAction::PinToDesktop) => {
            ("钉在桌面", icons::PIN, "", pal.text)
        }
        ContextMenuEntry::Action(ClipboardAction::OpenLocation) => {
            ("打开所在位置", icons::OPEN_LOCATION, "", pal.text)
        }
        ContextMenuEntry::Action(ClipboardAction::Delete) => {
            ("删除", icons::DELETE, "Del", pal.danger_text)
        }
        ContextMenuEntry::Action(ClipboardAction::Close) => ("关闭", icons::CLOSE, "Esc", pal.text),
        ContextMenuEntry::Ocr => ("识别图片文字", icons::TEXT, "", pal.text),
        ContextMenuEntry::ExportHistory => ("导出历史…", icons::SAVE, "", pal.text),
        ContextMenuEntry::ImportHistory => ("导入历史…", icons::FOLDER, "", pal.text),
    }
}

fn body_string(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn body_bool(body: &Value, key: &str) -> Option<bool> {
    body.get(key).and_then(Value::as_bool)
}

fn body_u64(body: &Value, key: &str) -> Option<u64> {
    body.get(key).and_then(Value::as_u64)
}

fn ocr_status_from_response(response: Option<&HostResponse>) -> OcrStatus {
    let Some(response) = response else {
        return OcrStatus::Error("识别失败：宿主无响应".to_owned());
    };
    let error = body_string(&response.body, "error");
    if response.status != 0 {
        return OcrStatus::Error(match error {
            Some(error) => format!("识别失败：{error}"),
            None => format!("识别失败（宿主错误 {}）", response.status),
        });
    }
    if body_bool(&response.body, "success") != Some(true) {
        return OcrStatus::Error(
            error.unwrap_or_else(|| "无法识别图片文字，请确认已安装 Windows OCR 语言包".to_owned()),
        );
    }
    let text = response
        .body
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if text.trim().is_empty() {
        return OcrStatus::Error("未识别到图片中的文字".to_owned());
    }
    OcrStatus::Success(text)
}

fn ocr_status_message(status: &OcrStatus) -> String {
    match status {
        OcrStatus::Idle => String::new(),
        OcrStatus::Loading => "正在识别图片文字…".to_owned(),
        OcrStatus::Success(text) => format!("已识别图片文字，共 {} 字", text.chars().count()),
        OcrStatus::Error(message) => message.clone(),
    }
}

fn pin_to_desktop_outcome(response: Option<&HostResponse>) -> PinToDesktopOutcome {
    let Some(response) = response else {
        return PinToDesktopOutcome {
            message: "钉到桌面失败：宿主无响应".to_owned(),
            is_error: true,
            hide: false,
        };
    };
    let error = body_string(&response.body, "error");
    if response.status != 0 {
        return PinToDesktopOutcome {
            message: match error {
                Some(error) => format!("钉到桌面失败：{error}"),
                None => format!("钉到桌面失败（宿主错误 {}）", response.status),
            },
            is_error: true,
            hide: false,
        };
    }
    if body_bool(&response.body, "success") != Some(true) {
        return PinToDesktopOutcome {
            message: match error {
                Some(error) => format!("钉到桌面失败：{error}"),
                None => "无法钉到桌面，请确认图片仍然可用".to_owned(),
            },
            is_error: true,
            hide: false,
        };
    }
    PinToDesktopOutcome {
        message: "已钉到桌面".to_owned(),
        is_error: false,
        hide: true,
    }
}

fn history_transfer_outcome(
    kind: HistoryTransfer,
    response: Option<&HostResponse>,
) -> HistoryOutcome {
    let verb = kind.verb();
    let Some(response) = response else {
        return HistoryOutcome {
            message: format!("{verb}失败：宿主无响应"),
            is_error: true,
            refresh: false,
        };
    };
    let body = &response.body;
    let error = body_string(body, "error");
    if response.status == 0 && body_bool(body, "cancelled") == Some(true) {
        return HistoryOutcome {
            message: format!("已取消{verb}"),
            is_error: false,
            refresh: false,
        };
    }
    if response.status != 0 {
        return HistoryOutcome {
            message: match error {
                Some(error) => format!("{verb}失败：{error}"),
                None => format!("{verb}失败（宿主错误 {}）", response.status),
            },
            is_error: true,
            refresh: false,
        };
    }
    if body_bool(body, "success") != Some(true) {
        return HistoryOutcome {
            message: match error {
                Some(error) => format!("{verb}失败：{error}"),
                None => format!("{verb}历史失败"),
            },
            is_error: true,
            refresh: false,
        };
    }
    let path = body_string(body, "path");
    match kind {
        HistoryTransfer::Export => {
            let message = match (body_u64(body, "count"), path) {
                (Some(count), Some(path)) => format!("已导出 {count} 条到 {path}"),
                (Some(count), None) => format!("已导出 {count} 条"),
                (None, Some(path)) => format!("已导出剪贴板历史到 {path}"),
                (None, None) => "已导出剪贴板历史".to_owned(),
            };
            HistoryOutcome {
                message,
                is_error: false,
                refresh: false,
            }
        }
        HistoryTransfer::Import => {
            let mut message = match (body_u64(body, "imported"), body_u64(body, "skipped")) {
                (Some(imported), Some(skipped)) if skipped > 0 => {
                    format!("已导入 {imported} 条，跳过 {skipped} 条")
                }
                (Some(imported), _) => format!("已导入 {imported} 条"),
                (None, _) => "已导入剪贴板历史".to_owned(),
            };
            if let Some(path) = path {
                message.push_str(&format!("（{path}）"));
            }
            HistoryOutcome {
                message,
                is_error: false,
                refresh: true,
            }
        }
    }
}

fn render_item_tile(item: &ClipboardItem) -> AnyElement {
    let pal = crate::theme::palette();
    let tile_size = sp(44.0);
    let color = item_color(item);
    let tile = div()
        .w(px(tile_size))
        .h(px(tile_size))
        .flex_shrink_0()
        .relative()
        .rounded(px(10.0))
        .bg(rgb(pal.tile.to_rgb_u32()))
        .border_1()
        .border_color(rgb(pal.hairline.to_rgb_u32()))
        .overflow_hidden();
    if let Some(color) = color {
        return tile
            .p(px(6.0))
            .child(
                div()
                    .size_full()
                    .rounded(px(layout::RADIUS_SMALL))
                    .bg(color.to_rgba())
                    .border_1()
                    .border_color(rgb(pal.hairline_strong.to_rgb_u32())),
            )
            .into_any_element();
    }
    match item.kind {
        ClipboardKind::Image => tile
            .child(clipboard_image(
                item.image_path.as_deref(),
                ObjectFit::Cover,
                move || {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(pal.tile.to_rgb_u32()))
                        .child(ui_kit::icon(
                            icons::IMAGE,
                            22.0,
                            rgb(pal.muted.to_rgb_u32()),
                        ))
                        .into_any_element()
                },
            ))
            .into_any_element(),
        ClipboardKind::Files => tile
            .flex()
            .items_center()
            .justify_center()
            .child(ui_kit::icon(
                icons::DOCUMENT,
                22.0,
                rgb(pal.muted.to_rgb_u32()),
            ))
            .into_any_element(),
        ClipboardKind::Color => tile
            .flex()
            .items_center()
            .justify_center()
            .child(ui_kit::icon(
                icons::COLOR,
                22.0,
                rgb(pal.muted.to_rgb_u32()),
            ))
            .into_any_element(),
        ClipboardKind::Text => tile
            .flex()
            .items_center()
            .justify_center()
            .child(ui_kit::icon(icons::TEXT, 21.0, rgb(pal.muted.to_rgb_u32())))
            .into_any_element(),
    }
}

fn row_title(item: &ClipboardItem) -> String {
    match item.kind {
        ClipboardKind::Text => sanitize_preview(&item.preview, 96),
        ClipboardKind::Image => format!("图片 {}×{}", item.image_width, item.image_height),
        ClipboardKind::Files => {
            let first = item.preview.lines().next().unwrap_or("文件");
            let name = first.rsplit(['\\', '/']).next().unwrap_or(first);
            let count = item.text.as_deref().map(count_file_lines).unwrap_or(1);
            if count > 1 {
                format!("{name} 等 {count} 项")
            } else {
                name.to_owned()
            }
        }
        ClipboardKind::Color => {
            if item.color_hex.is_empty() {
                sanitize_preview(&item.preview, 32)
            } else {
                item.color_hex.clone()
            }
        }
    }
}

fn row_meta(item: &ClipboardItem, now: u64) -> String {
    let kind = match item.kind {
        ClipboardKind::Text => "文本",
        ClipboardKind::Image => "图片",
        ClipboardKind::Files => "文件",
        ClipboardKind::Color => "颜色",
    };
    let relative = format_relative_time(item.created_at, now);
    let source = if item.source_app.is_empty() {
        "未知来源".to_owned()
    } else {
        item.source_app.clone()
    };
    format!("{kind} · {relative} · {source}")
}

fn preview_body(item: &ClipboardItem, detail: Option<&str>) -> String {
    match item.kind {
        ClipboardKind::Image => format!(
            "图片预览\n{} × {}\n{}",
            item.image_width,
            item.image_height,
            if item.image_file.is_empty() {
                "存储于剪贴板历史"
            } else {
                &item.image_file
            },
        ),
        ClipboardKind::Files => sanitize_multiline_preview(
            detail.or(item.text.as_deref()).unwrap_or(&item.preview),
            usize::MAX,
        ),
        _ => sanitize_multiline_preview(
            detail.or(item.text.as_deref()).unwrap_or(&item.preview),
            usize::MAX,
        ),
    }
}

/// Render only host-provided absolute image paths. GPUI owns asynchronous decode
/// and invokes the fallback for missing or invalid files; no synthetic thumbnail
/// is presented as a successfully decoded image.
fn clipboard_image(
    image_path: Option<&std::path::Path>,
    object_fit: ObjectFit,
    fallback: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    match image_path.filter(|path| path.is_absolute()) {
        Some(path) => img(path.to_path_buf())
            .size_full()
            .object_fit(object_fit)
            .with_fallback(fallback)
            .into_any_element(),
        None => fallback(),
    }
}

fn image_placeholder(item: &ClipboardItem, compact: bool) -> AnyElement {
    let pal = crate::theme::palette();
    let mut placeholder = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(if compact { 0.0 } else { sp(6.0) }))
        .text_center();
    if compact {
        placeholder = placeholder
            .bg(rgb(pal.track.to_rgb_u32()))
            .text_size(px(22.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child("▧");
    } else {
        placeholder = placeholder
            .child(
                div()
                    .w(px(sp(64.0)))
                    .h(px(sp(52.0)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(layout::RADIUS_MEDIUM))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.track.to_rgb_u32()))
                    .text_size(px(24.0))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child("▧"),
            )
            .child(
                div()
                    .text_size(px(typography::CLIPBOARD_ROW_TITLE_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("图片暂时无法预览"),
            )
            .child(
                div()
                    .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child(format!("{} × {} 像素", item.image_width, item.image_height)),
            )
            .child(
                div()
                    .max_w_full()
                    .px(px(sp(layout::SPACE_MD)))
                    .text_size(px(typography::CLIPBOARD_ROW_META_SIZE))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(if item.image_file.is_empty() {
                        "存储于剪贴板历史".to_owned()
                    } else {
                        item.image_file.clone()
                    }),
            )
            .child(
                div()
                    .text_size(px(typography::CLIPBOARD_COUNT_SIZE))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child("未加载到有效图片文件"),
            );
    }
    placeholder.into_any_element()
}

fn sanitize_preview(value: &str, max_chars: usize) -> String {
    sanitize_text(value, max_chars, false)
}

fn sanitize_multiline_preview(value: &str, max_chars: usize) -> String {
    sanitize_text(value, max_chars, true)
}

fn sanitize_text(value: &str, max_chars: usize, preserve_newlines: bool) -> String {
    let mut output = String::new();
    let mut count = 0;
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if count >= max_chars {
            output.push('…');
            break;
        }
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next == 'm' {
                        break;
                    }
                }
            }
            continue;
        }
        if ch.is_control() && ch != '\n' && ch != '\t' && ch != '\r' {
            continue;
        }
        if ch == '\r' {
            continue;
        }
        output.push(if ch == '\t' || (ch == '\n' && !preserve_newlines) {
            ' '
        } else {
            ch
        });
        count += 1;
    }
    output.trim().to_owned()
}

fn count_file_lines(text: &str) -> usize {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .count()
        .max(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ParsedHexColor {
    rgb: ColorToken,
    alpha: u8,
}

impl ParsedHexColor {
    fn to_rgba(self) -> gpui::Rgba {
        // gpui::rgba expects 0xRRGGBBAA, while the parsed token stores the
        // alpha separately (and CSS hex uses 0xRRGGBBAA for eight digits).
        rgba(((self.rgb.to_rgb_u32() & 0x00FF_FFFF) << 8) | u32::from(self.alpha))
    }
}

fn item_color(item: &ClipboardItem) -> Option<ParsedHexColor> {
    parse_hex_color(&item.color_hex)
}

fn parse_hex_color(value: &str) -> Option<ParsedHexColor> {
    let value = value.trim().trim_start_matches('#');
    if !value.is_ascii() || !matches!(value.len(), 3 | 6 | 8) {
        return None;
    }
    if value.len() == 3 {
        let expanded: String = value.chars().flat_map(|ch| [ch, ch]).collect();
        return parse_hex_color(&expanded);
    }
    let (alpha, rgb) = if value.len() == 8 {
        (u8::from_str_radix(&value[..2], 16).ok()?, &value[2..])
    } else {
        (255, value)
    };
    Some(ParsedHexColor {
        rgb: ColorToken::new(
            u8::from_str_radix(&rgb[0..2], 16).ok()?,
            u8::from_str_radix(&rgb[2..4], 16).ok()?,
            u8::from_str_radix(&rgb[4..6], 16).ok()?,
        ),
        alpha,
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn byte_to_utf16(value: &str, byte_offset: usize) -> usize {
    value[..byte_offset.min(value.len())].encode_utf16().count()
}

fn utf16_offset_to_byte(value: &str, utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (byte, ch) in value.char_indices() {
        if units >= utf16_offset {
            return byte;
        }
        units += ch.len_utf16();
    }
    value.len()
}

fn utf16_range_to_bytes(value: &str, range: Range<usize>) -> Range<usize> {
    utf16_offset_to_byte(value, range.start)..utf16_offset_to_byte(value, range.end)
}

fn utf16_range(range: Range<usize>, value: &str) -> Range<usize> {
    byte_to_utf16(value, range.start)..byte_to_utf16(value, range.end)
}

fn search_is_word_char(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn search_floor_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn search_previous_char_boundary(text: &str, index: usize) -> usize {
    let index = search_floor_char_boundary(text, index);
    text[..index]
        .char_indices()
        .next_back()
        .map(|(offset, _)| offset)
        .unwrap_or(0)
}

fn search_next_char_boundary(text: &str, index: usize) -> usize {
    let index = search_floor_char_boundary(text, index);
    text[index..]
        .char_indices()
        .nth(1)
        .map(|(offset, _)| index + offset)
        .unwrap_or(text.len())
}

fn search_word_left(text: &str, index: usize) -> usize {
    let mut position = search_floor_char_boundary(text, index);
    while position > 0 {
        let previous = search_previous_char_boundary(text, position);
        let ch = text[previous..position].chars().next().unwrap_or('\0');
        if search_is_word_char(ch) {
            break;
        }
        position = previous;
    }
    while position > 0 {
        let previous = search_previous_char_boundary(text, position);
        let ch = text[previous..position].chars().next().unwrap_or('\0');
        if !search_is_word_char(ch) {
            break;
        }
        position = previous;
    }
    position
}

fn search_word_right(text: &str, index: usize) -> usize {
    let mut position = search_floor_char_boundary(text, index);
    while position < text.len() {
        let next = search_next_char_boundary(text, position);
        let ch = text[position..next].chars().next().unwrap_or('\0');
        if search_is_word_char(ch) {
            break;
        }
        position = next;
    }
    while position < text.len() {
        let next = search_next_char_boundary(text, position);
        let ch = text[position..next].chars().next().unwrap_or('\0');
        if !search_is_word_char(ch) {
            break;
        }
        position = next;
    }
    position
}

/// Applies a platform text edit. `range`, `marked_text`, and
/// `new_selected_range` are UTF-16 offsets; the returned selection is a byte
/// range for internal string editing, while the returned mark remains UTF-16.
fn apply_search_replacement(
    search: &mut String,
    selection: &Range<usize>,
    marked_text: Option<Range<usize>>,
    range: Option<Range<usize>>,
    text: &str,
    new_selected_range: Option<Range<usize>>,
    mark_composition: bool,
) -> (Range<usize>, Option<Range<usize>>) {
    let utf16_len = search.encode_utf16().count();
    let replacement = range
        .or(marked_text)
        .unwrap_or_else(|| utf16_range(selection.clone(), search));
    let start_utf16 = replacement.start.min(utf16_len);
    let end_utf16 = replacement.end.min(utf16_len).max(start_utf16);
    let start_byte = utf16_offset_to_byte(search, start_utf16);
    let end_byte = utf16_offset_to_byte(search, end_utf16);
    let sanitized = text.replace(['\r', '\n'], " ");
    let sanitized_utf16_len = sanitized.encode_utf16().count();
    search.replace_range(start_byte..end_byte, &sanitized);

    let replacement_end_utf16 = start_utf16 + sanitized_utf16_len;
    let marked_text =
        (mark_composition && !sanitized.is_empty()).then_some(start_utf16..replacement_end_utf16);
    let selected_utf16 = if sanitized.is_empty() {
        replacement_end_utf16..replacement_end_utf16
    } else {
        new_selected_range.map_or(replacement_end_utf16..replacement_end_utf16, |selected| {
            let selected_start = selected.start.min(sanitized_utf16_len);
            let selected_end = selected.end.min(sanitized_utf16_len).max(selected_start);
            start_utf16 + selected_start..start_utf16 + selected_end
        })
    };
    let selection = utf16_offset_to_byte(search, selected_utf16.start)
        ..utf16_offset_to_byte(search, selected_utf16.end);
    (selection, marked_text)
}

pub(crate) fn recognizes_command(name: &str) -> bool {
    matches!(
        name,
        "clipboard.show" | "clipboard.toggle" | "clipboard.hide" | "clipboard.updated"
    )
}

fn is_clipboard_settings_payload(params: &Value) -> bool {
    [
        "autoPaste",
        "plainTextByDefault",
        "hideOnBlur",
        "hideOnPaste",
        "singleClickPaste",
        "windowPositionMode",
        "windowWidthDip",
        "windowHeightDip",
    ]
    .iter()
    .any(|key| params.get(*key).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_clipboard_commands() {
        for name in [
            "clipboard.show",
            "clipboard.toggle",
            "clipboard.hide",
            "clipboard.updated",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("launcher.show"));
    }

    #[test]
    fn clipboard_capability_is_bit_one() {
        assert_eq!(CAPABILITY, 1 << 1);
    }

    #[test]
    fn settings_defaults_and_clamps_match_host_contract() {
        let defaults = ClipboardSettings::from_value(&json!({}));
        assert_eq!(defaults.width, 440.0);
        assert_eq!(defaults.height, 560.0);
        assert!(defaults.follow_mouse);
        assert!(defaults.single_click_paste);
        let clamped = ClipboardSettings::from_value(&json!({
            "windowWidthDip": 10, "windowHeightDip": 9999,
            "windowPositionMode": "fixed", "singleClickPaste": false,
        }));
        assert_eq!(clamped.width, MIN_WINDOW_WIDTH);
        assert_eq!(clamped.height, MAX_WINDOW_HEIGHT);
        assert!(!clamped.follow_mouse);
        assert!(!clamped.single_click_paste);
    }

    #[test]
    fn key_mapping_covers_list_navigation() {
        assert_eq!(clipboard_key("pageup"), Some(ClipboardKey::PageUp));
        assert_eq!(clipboard_key("pagedown"), Some(ClipboardKey::PageDown));
        assert_eq!(clipboard_key("enter"), Some(ClipboardKey::Enter));
        assert_eq!(clipboard_key("p"), Some(ClipboardKey::Character('p')));
    }

    #[test]
    fn utf16_ranges_round_trip_for_surrogate_pairs() {
        let text = "a😀b";
        assert_eq!(byte_to_utf16(text, 1), 1);
        assert_eq!(byte_to_utf16(text, 5), 3);
        assert_eq!(utf16_range_to_bytes(text, 1..3), 1..5);
        assert_eq!(utf16_offset_to_byte(text, 2), 5);
    }

    #[test]
    fn row_titles_and_colors_are_safe_and_readable() {
        let image = ClipboardItem {
            kind: ClipboardKind::Image,
            image_width: 640,
            image_height: 480,
            ..Default::default()
        };
        assert_eq!(row_title(&image), "图片 640×480");
        let color = ClipboardItem {
            kind: ClipboardKind::Color,
            color_hex: "#0A84FF".to_owned(),
            ..Default::default()
        };
        assert_eq!(row_title(&color), "#0A84FF");
        assert_eq!(
            parse_hex_color("#0A84FF"),
            Some(ParsedHexColor {
                rgb: crate::theme::colors::ACCENT,
                alpha: 255
            })
        );
        assert_eq!(
            sanitize_preview("\u{1b}[31mred\u{1b}[0m\nnext", 20),
            "red next"
        );
    }

    #[test]
    fn image_render_uses_fallback_for_missing_or_relative_paths() {
        let calls = std::rc::Rc::new(Cell::new(0));
        let fallback_calls = calls.clone();
        let _ = clipboard_image(None, ObjectFit::Cover, move || {
            fallback_calls.set(fallback_calls.get() + 1);
            div().into_any_element()
        });
        let fallback_calls = calls.clone();
        let _ = clipboard_image(
            Some(std::path::Path::new("relative.png")),
            ObjectFit::Cover,
            move || {
                fallback_calls.set(fallback_calls.get() + 1);
                div().into_any_element()
            },
        );
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn filter_host_names_match_query_contract() {
        assert_eq!(ClipboardFilter::All.host_name(), "all");
        assert_eq!(ClipboardFilter::Image.host_name(), "image");
        assert_eq!(ClipboardFilter::Files.host_name(), "files");
        assert_eq!(ClipboardFilter::Color.host_name(), "color");
    }

    #[test]
    fn open_location_allows_host_supported_image_and_files() {
        assert!(can_open_location(ClipboardKind::Image));
        assert!(can_open_location(ClipboardKind::Files));
        assert!(!can_open_location(ClipboardKind::Text));
        assert!(!can_open_location(ClipboardKind::Color));
    }

    #[test]
    fn follow_mouse_geometry_keeps_dip_size_at_multiple_dpis() {
        let at_96 = MonitorSnapshot {
            work_area: Rect::new(0.0, 0.0, 1920.0, 1040.0),
            scale: 1.0,
        }
        .window_rect(440.0, 560.0);
        assert!((at_96.width - 440.0).abs() < 1e-9);
        assert!((at_96.height - 560.0).abs() < 1e-9);
        assert!((at_96.x - 740.0).abs() < 1e-9);

        let at_150 = MonitorSnapshot {
            work_area: Rect::new(0.0, 0.0, 2880.0, 1560.0),
            scale: 1.5,
        }
        .window_rect(440.0, 560.0);
        assert!((at_150.width / 1.5 - 440.0).abs() < 1e-9);
        assert!((at_150.height / 1.5 - 560.0).abs() < 1e-9);
        assert!((at_150.x - 1110.0).abs() < 1e-9);
    }

    #[test]
    fn multiline_preview_keeps_line_breaks_but_strips_controls() {
        assert_eq!(
            sanitize_multiline_preview("one\ntwo\u{1b}[31m!\u{1b}[0m", 20),
            "one\ntwo!"
        );
        assert_eq!(sanitize_preview("one\ntwo", 20), "one two");
    }

    #[test]
    fn ime_replacement_prioritizes_mark_and_round_trips_non_bmp() {
        let mut search = "a😀b".to_owned();
        let (selection, marked) = apply_search_replacement(
            &mut search,
            &(5..5),
            Some(1..3),
            None,
            "界",
            Some(0..1),
            true,
        );
        assert_eq!(search, "a界b");
        assert_eq!(selection, 1..4);
        assert_eq!(marked, Some(1..2));

        let (selection, marked) =
            apply_search_replacement(&mut search, &selection, marked, None, "好", None, false);
        assert_eq!(search, "a好b");
        assert_eq!(selection, 4..4);
        assert_eq!(marked, None);
    }

    #[test]
    fn ime_combining_input_and_empty_composition_are_handled() {
        let mut search = "e".to_owned();
        let (selection, marked) = apply_search_replacement(
            &mut search,
            &(1..1),
            None,
            None,
            "\u{301}",
            Some(0..1),
            true,
        );
        assert_eq!(search, "e\u{301}");
        assert_eq!(selection, 1..3);
        assert_eq!(marked, Some(1..2));

        let (selection, marked) =
            apply_search_replacement(&mut search, &selection, marked, None, "", None, true);
        assert_eq!(search, "e");
        assert_eq!(selection, 1..1);
        assert_eq!(marked, None);
    }

    #[test]
    fn ime_selected_range_is_relative_to_replacement_text() {
        let mut search = "ab".to_owned();
        let (selection, marked) = apply_search_replacement(
            &mut search,
            &(2..2),
            Some(1..2),
            None,
            "😀",
            Some(0..2),
            true,
        );
        assert_eq!(search, "a😀");
        assert_eq!(selection, 1..5);
        assert_eq!(marked, Some(1..3));
    }

    #[test]
    fn hover_gate_uses_strictly_greater_than_threshold() {
        let origin = point(px(100.0), px(100.0));
        assert!(!hover_exceeds_origin(
            point(px(104.0), px(100.0)),
            origin,
            4.0
        ));
        assert!(hover_exceeds_origin(
            point(px(104.1), px(100.0)),
            origin,
            4.0
        ));
    }

    #[test]
    fn click_paste_policy_never_pastes_on_both_click_counts() {
        assert!(should_paste_on_click(true, 1));
        assert!(!should_paste_on_click(true, 2));
        assert!(!should_paste_on_click(true, 3));
        assert!(!should_paste_on_click(false, 1));
        assert!(should_paste_on_click(false, 2));
        assert!(should_paste_on_click(false, 3));
        assert!(!should_paste_on_click(true, 0));
        assert!(!should_paste_on_click(false, 0));
    }

    #[test]
    fn paste_dedup_blocks_in_flight_and_cooldown_for_same_action() {
        let now = Instant::now();
        let cooldown = Duration::from_millis(500);
        let paste = PasteKey {
            item_id: 7,
            action: ClipboardAction::Paste,
        };
        let plain_text = PasteKey {
            item_id: 7,
            action: ClipboardAction::PastePlainText,
        };
        let mut dedup = PasteDedup::default();

        assert!(dedup.begin_at(paste, now, cooldown));
        assert!(!dedup.begin_at(paste, now, cooldown));
        assert!(dedup.begin_at(plain_text, now, cooldown));

        dedup.finish(paste);
        assert!(!dedup.can_start(paste, now + Duration::from_millis(499), cooldown));
        assert!(dedup.can_start(paste, now + cooldown, cooldown));

        dedup.finish(plain_text);
        assert!(dedup.can_start(plain_text, now + cooldown, cooldown));
    }

    #[test]
    fn settings_change_payloads_are_distinguished_from_item_updates() {
        assert!(is_clipboard_settings_payload(
            &json!({ "windowWidthDip": 440 })
        ));
        assert!(!is_clipboard_settings_payload(
            &json!({ "id": 7, "pinned": true })
        ));
    }

    #[test]
    fn long_search_scroll_keeps_caret_and_short_selection_visible() {
        assert_eq!(
            horizontal_scroll_for_focus(300.0, 100.0, 95.0, None, 0.0, 6.0),
            1.0
        );
        assert_eq!(
            horizontal_scroll_for_focus(300.0, 100.0, 299.0, None, 0.0, 6.0),
            200.0
        );
        assert_eq!(
            horizontal_scroll_for_focus(300.0, 100.0, 20.0, None, 150.0, 6.0),
            14.0
        );
        assert_eq!(
            horizontal_scroll_for_focus(300.0, 100.0, 60.0, Some((45.0, 75.0)), 0.0, 6.0),
            0.0
        );
        assert_eq!(
            horizontal_scroll_for_focus(300.0, 100.0, 50.0, Some((0.0, 90.0)), 0.0, 6.0),
            0.0
        );
    }

    #[test]
    fn composition_commit_and_cancel_keys_are_deferred() {
        assert!(should_defer_key_during_composition(true, "enter"));
        assert!(should_defer_key_during_composition(true, "escape"));
        assert!(should_defer_key_during_composition(true, "tab"));
        assert!(!should_defer_key_during_composition(true, "left"));
        assert!(!should_defer_key_during_composition(false, "enter"));
        assert!(!should_defer_key_during_composition(false, "escape"));
    }

    #[test]
    fn marked_text_runs_use_utf16_offsets_and_underline_non_bmp_text() {
        let text = "a😀b";
        let color = Hsla::from(rgb(crate::theme::colors::TEXT.to_rgb_u32()));
        let runs = search_text_runs(text, Some(1..3), color);
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        assert_eq!(runs.len(), 3);
        assert!(runs[0].underline.is_none());
        assert!(runs[1].underline.is_some());
        assert!(runs[2].underline.is_none());
    }

    #[test]
    fn selected_row_meta_meets_wcag_aa() {
        use crate::theme::{contrast_ratio, palette_for, Accent, Appearance, Density, ThemeMode};
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            for accent in Accent::ALL {
                let pal = palette_for(Appearance {
                    theme,
                    accent,
                    density: Density::Comfortable,
                });
                assert!(
                    contrast_ratio(pal.text, pal.selected) >= 4.5,
                    "{theme:?}/{accent:?}"
                );
                assert!(
                    contrast_ratio(pal.muted, pal.selected) >= 4.5,
                    "{theme:?}/{accent:?} muted on selected"
                );
            }
        }
    }

    #[test]
    fn hex_color_parser_supports_rgb_and_argb_without_panicking() {
        let short = parse_hex_color(" #f0a ").unwrap();
        assert_eq!(short.rgb, ColorToken::new(255, 0, 170));
        assert_eq!(short.alpha, 255);
        assert_eq!(short.to_rgba(), rgba(0xFF00AAFF));

        let alpha = parse_hex_color("#80112233").unwrap();
        assert_eq!(alpha.rgb, ColorToken::new(17, 34, 51));
        assert_eq!(alpha.alpha, 128);
        assert_eq!(alpha.to_rgba(), rgba(0x11223380));

        let green = parse_hex_color("#10B981").unwrap();
        assert_eq!(green.to_rgba(), rgba(0x10B981FF));
        for invalid in ["", "#12", "#1234", "#12345", "#gg0000", "你好", "#1234567"] {
            assert_eq!(parse_hex_color(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn empty_state_distinguishes_empty_history_from_filtered_results() {
        assert_eq!(
            empty_history_message(false, false, 0, false, ClipboardFilter::All),
            "暂无剪贴板记录"
        );
        assert_eq!(
            empty_history_message(false, false, 4, false, ClipboardFilter::All),
            "没有匹配的剪贴板条目"
        );
        assert_eq!(
            empty_history_message(false, false, 4, true, ClipboardFilter::All),
            "没有匹配的剪贴板条目"
        );
        assert_eq!(
            empty_history_message(false, false, 4, false, ClipboardFilter::Color),
            "没有匹配的剪贴板条目"
        );
        assert_eq!(
            empty_history_message(false, true, 0, false, ClipboardFilter::All),
            "无法读取剪贴板历史"
        );
    }

    #[test]
    fn list_scroll_geometry_includes_group_headers() {
        let now = 200_000_000;
        let first = ClipboardItem {
            created_at: now,
            ..Default::default()
        };
        let second = ClipboardItem {
            created_at: now - 1,
            ..Default::default()
        };
        let older = ClipboardItem {
            created_at: now - 100_000_000,
            ..Default::default()
        };
        let items = [&first, &second, &older];
        let (rows, height) = list_geometry(&items, now);
        assert_eq!(
            height,
            2.0 * layout::CLIPBOARD_GROUP_HEIGHT + 3.0 * layout::CLIPBOARD_ROW_HEIGHT
        );
        assert!(rows[0].group_start);
        assert_eq!(rows[0].group_top, 0.0);
        assert_eq!(rows[0].top, layout::CLIPBOARD_GROUP_HEIGHT);
        assert!(!rows[1].group_start);
        assert_eq!(rows[1].group_top, 0.0);
        assert!(rows[2].group_start);
        assert_eq!(
            rows[2].group_top,
            2.0 * layout::CLIPBOARD_ROW_HEIGHT + layout::CLIPBOARD_GROUP_HEIGHT
        );
        assert_eq!(
            rows[2].top - rows[2].group_top,
            layout::CLIPBOARD_GROUP_HEIGHT
        );
        assert_eq!(
            rows[2].top,
            2.0 * layout::CLIPBOARD_GROUP_HEIGHT + 2.0 * layout::CLIPBOARD_ROW_HEIGHT
        );
        assert_eq!(
            rows[2].bottom(),
            2.0 * layout::CLIPBOARD_GROUP_HEIGHT + 3.0 * layout::CLIPBOARD_ROW_HEIGHT
        );
        let range = visible_row_range(&rows, 100.0, 100.0);
        assert_eq!(range, 1..3);
        // A group header at the bottom edge keeps its first row in the render
        // range even before the row body itself enters the viewport.
        assert_eq!(visible_row_range(&rows, 100.0, 70.0), 1..3);
        let geometry = ui_kit::vertical_scrollbar(200.0, 100.0, height, 50.0).unwrap();
        assert_eq!(geometry.max_scroll, height - 100.0);
        assert!(geometry.thumb_top > 0.0);
    }

    #[test]
    fn compact_density_scales_clipboard_metrics_without_changing_fixed_geometry() {
        use crate::theme::Density::{Comfortable, Compact};
        // Hard constraints stay fixed: 440x560 window, 292 dip preview, image
        // preview 328 / other 180, and preview never overlaps the list.
        assert_eq!(DEFAULT_WINDOW_WIDTH, 440.0);
        assert_eq!(DEFAULT_WINDOW_HEIGHT, 560.0);
        assert_eq!(crate::clipboard_model::PREVIEW_WIDTH, 292.0);
        assert_eq!(crate::clipboard_model::IMAGE_PREVIEW_HEIGHT, 328.0);
        assert_eq!(crate::clipboard_model::TEXT_PREVIEW_HEIGHT, 180.0);

        assert_eq!(row_height_for(Comfortable), layout::CLIPBOARD_ROW_HEIGHT);
        assert_eq!(
            group_height_for(Comfortable),
            layout::CLIPBOARD_GROUP_HEIGHT
        );
        assert!(row_height_for(Compact) < row_height_for(Comfortable));
        assert!((row_height_for(Compact) / row_height_for(Comfortable) - 0.82).abs() < 0.001);
        assert!(group_height_for(Compact) < group_height_for(Comfortable));
        assert!(header_height_for(Compact) < header_height_for(Comfortable));
        assert!(search_height_for(Compact) < search_height_for(Comfortable));
        assert!(search_block_height_for(Compact) < search_block_height_for(Comfortable));
        assert!(filter_block_height_for(Compact) < filter_block_height_for(Comfortable));
        assert!(footer_height_for(Compact) < footer_height_for(Comfortable));
        assert!(context_menu_item_height_for(Compact) < context_menu_item_height_for(Comfortable));
        assert!(context_menu_padding_for(Compact) < context_menu_padding_for(Comfortable));
        assert!(source_menu_item_height_for(Compact) < source_menu_item_height_for(Comfortable));
        assert!(footer_menu_item_height_for(Compact) < footer_menu_item_height_for(Comfortable));

        // Compact rows leave more room for the list without moving its top
        // edge past the header/search/filter blocks.
        assert!(list_top_for(Compact) < list_top_for(Comfortable));
        assert!(
            list_viewport_height_for(Compact, DEFAULT_WINDOW_HEIGHT as f32)
                > list_viewport_height_for(Comfortable, DEFAULT_WINDOW_HEIGHT as f32)
        );

        let now = 200_000_000;
        let first = ClipboardItem {
            created_at: now,
            ..Default::default()
        };
        let older = ClipboardItem {
            created_at: now - 100_000_000,
            ..Default::default()
        };
        let items = [&first, &older];
        let (comfortable_rows, comfortable_height) = list_geometry_for(&items, now, Comfortable);
        let (compact_rows, compact_height) = list_geometry_for(&items, now, Compact);
        assert!(compact_height < comfortable_height);
        assert_eq!(compact_rows[0].top, group_height_for(Compact));
        assert_eq!(compact_rows[0].height, row_height_for(Compact));
        assert!(
            (compact_rows[1].top - (2.0 * group_height_for(Compact) + row_height_for(Compact)))
                .abs()
                < 0.001
        );
        assert_eq!(comfortable_rows[0].top, layout::CLIPBOARD_GROUP_HEIGHT);

        // Menu clamp keeps the compact menu inside the 440x560 window.
        let compact_menu =
            context_menu_height_for(context_menu_entries(ClipboardKind::Image).len(), Compact);
        let (x, y) =
            context_menu_position_for(point(px(500.0), px(500.0)), 440.0, 560.0, compact_menu);
        assert!(x >= CONTEXT_MENU_MARGIN);
        assert!(y >= CONTEXT_MENU_MARGIN);
        assert!(x + CONTEXT_MENU_WIDTH <= 440.0 - CONTEXT_MENU_MARGIN + 0.01);
        assert!(y + compact_menu <= 560.0 - CONTEXT_MENU_MARGIN + 0.01);
    }

    #[test]
    fn context_menu_is_clamped_inside_window_bounds() {
        assert_eq!(
            context_menu_position(point(px(500.0), px(500.0)), 440.0, 560.0),
            (196.0, 256.0)
        );
        assert_eq!(
            context_menu_position(point(px(-20.0), px(-20.0)), 440.0, 560.0),
            (8.0, 8.0)
        );
        assert_eq!(
            context_menu_position(point(px(100.0), px(120.0)), 440.0, 560.0),
            (92.0, 112.0)
        );
    }

    #[test]
    fn search_editing_helpers_respect_utf8_words_and_boundaries() {
        let text = "alpha beta_2 你好!";
        assert_eq!(search_word_left(text, text.len()), text.find('你').unwrap());
        assert_eq!(search_word_right(text, 0), 5);
        assert_eq!(search_word_right(text, 6), 12);
        assert_eq!(search_next_char_boundary("a😀b", 1), 5);
        assert_eq!(search_previous_char_boundary("a😀b", 5), 1);
        assert_eq!(search_previous_char_boundary("a😀b", 2), 0);
    }

    #[test]
    fn quick_paste_shortcuts_map_badges_and_alt_digits() {
        assert_eq!(quick_paste_badge(0), Some(1));
        assert_eq!(quick_paste_badge(8), Some(9));
        assert_eq!(quick_paste_badge(9), None);
        assert_eq!(quick_paste_digit("1", true), Some(1));
        assert_eq!(quick_paste_digit("9", true), Some(9));
        assert_eq!(quick_paste_digit("3", false), None);
        assert_eq!(quick_paste_digit("0", true), None);
        assert_eq!(quick_paste_digit("enter", true), None);
    }

    #[test]
    fn pinned_filter_uses_host_kind_and_client_fallback() {
        assert_eq!(ClipboardFilter::Pinned.host_name(), "pinned");
        let plain = ClipboardItem::default();
        assert!(!ClipboardFilter::Pinned.matches_item(&plain));
        let pinned = ClipboardItem {
            kind: ClipboardKind::Image,
            pinned: true,
            ..Default::default()
        };
        assert!(ClipboardFilter::Pinned.matches_item(&pinned));
        assert!(!ClipboardFilter::Text.matches_item(&pinned));
    }

    #[test]
    fn context_menu_entries_offer_ocr_for_images_and_history_for_all() {
        let pal = crate::theme::palette_for(crate::theme::Appearance::default());
        let text = context_menu_entries(ClipboardKind::Text);
        assert!(!text.contains(&ContextMenuEntry::Ocr));
        assert!(!text.contains(&ContextMenuEntry::Action(ClipboardAction::PinToDesktop)));
        assert!(text.contains(&ContextMenuEntry::ExportHistory));
        assert!(text.contains(&ContextMenuEntry::ImportHistory));
        assert_eq!(text.len(), 8);

        let image = context_menu_entries(ClipboardKind::Image);
        assert!(image.contains(&ContextMenuEntry::Action(ClipboardAction::PinToDesktop)));
        assert!(image.contains(&ContextMenuEntry::Ocr));
        assert_eq!(image.len(), 10);
        assert!(image.len() <= CONTEXT_MENU_MAX_ENTRIES);
        for kind in [ClipboardKind::Files, ClipboardKind::Color] {
            assert!(!context_menu_entries(kind)
                .contains(&ContextMenuEntry::Action(ClipboardAction::PinToDesktop)));
        }

        let (label, glyph, shortcut, color) = context_menu_entry_presentation(
            ContextMenuEntry::Action(ClipboardAction::PinToDesktop),
            false,
        );
        assert_eq!(label, "钉在桌面");
        assert_eq!(glyph, icons::PIN);
        assert_eq!(shortcut, "");
        assert_eq!(color, pal.text);

        let (label, _, _, color) = context_menu_entry_presentation(ContextMenuEntry::Ocr, false);
        assert_eq!(label, "识别图片文字");
        assert_eq!(color, pal.text);
        let (label, _, _, color) = context_menu_entry_presentation(
            ContextMenuEntry::Action(ClipboardAction::Delete),
            false,
        );
        assert_eq!(label, "删除");
        assert_eq!(color, pal.danger_text);

        let image_menu_height =
            context_menu_height_for(image.len(), crate::theme::Density::Comfortable);
        assert_eq!(
            context_menu_position_for(point(px(500.0), px(500.0)), 440.0, 560.0, image_menu_height),
            (196.0, 184.0)
        );
        assert!(image_menu_height + 2.0 * CONTEXT_MENU_MARGIN <= 560.0);
    }

    #[test]
    fn pin_to_desktop_response_controls_hide_and_error_messages() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        let success = pin_to_desktop_outcome(Some(&response(0, json!({ "success": true }))));
        assert_eq!(
            success,
            PinToDesktopOutcome {
                message: "已钉到桌面".to_owned(),
                is_error: false,
                hide: true,
            }
        );
        let status_error = pin_to_desktop_outcome(Some(&response(
            5,
            json!({ "success": false, "error": "宿主忙" }),
        )));
        assert!(status_error.is_error);
        assert!(!status_error.hide);
        assert_eq!(status_error.message, "钉到桌面失败：宿主忙");
        let status_error_without_message =
            pin_to_desktop_outcome(Some(&response(7, json!({ "success": true }))));
        assert!(status_error_without_message.is_error);
        assert!(!status_error_without_message.hide);
        assert_eq!(
            status_error_without_message.message,
            "钉到桌面失败（宿主错误 7）"
        );
        let rejected = pin_to_desktop_outcome(Some(&response(
            0,
            json!({ "success": false, "error": "图片文件不存在" }),
        )));
        assert!(rejected.is_error);
        assert!(!rejected.hide);
        assert_eq!(rejected.message, "钉到桌面失败：图片文件不存在");
        let rejected_without_message =
            pin_to_desktop_outcome(Some(&response(0, json!({ "success": false }))));
        assert!(rejected_without_message.is_error);
        assert!(!rejected_without_message.hide);
        assert_eq!(
            rejected_without_message.message,
            "无法钉到桌面，请确认图片仍然可用"
        );
        // `cancelled` is not part of the pinImage contract: success:false is a failure.
        let cancelled = pin_to_desktop_outcome(Some(&response(
            0,
            json!({ "success": false, "cancelled": true }),
        )));
        assert!(cancelled.is_error);
        assert!(!cancelled.hide);
        let missing = pin_to_desktop_outcome(None);
        assert!(missing.is_error);
        assert!(!missing.hide);
        assert_eq!(missing.message, "钉到桌面失败：宿主无响应");
    }

    #[test]
    fn pin_ui_state_allows_one_in_flight_request_at_a_time() {
        let mut pin = PinUiState::default();
        assert_eq!(pin.in_flight, None);
        assert!(pin.begin(7));
        assert_eq!(pin.in_flight, Some(7));
        assert!(!pin.begin(7));
        assert!(!pin.begin(9));
        assert_eq!(pin.in_flight, Some(7));
        assert!(!pin.finish(9));
        assert_eq!(pin.in_flight, Some(7));
        assert!(pin.finish(7));
        assert_eq!(pin.in_flight, None);
        assert!(pin.begin(9));
        assert!(pin.finish(9));
    }

    #[test]
    fn ocr_state_blocks_duplicate_requests_and_ignores_stale_responses() {
        let mut state = OcrUiState::default();
        assert!(state.begin(7));
        assert_eq!(state.status, OcrStatus::Loading);
        assert!(!state.begin(7));
        assert!(!state.finish(8, OcrStatus::Success("wrong".into())));
        assert!(state.finish(7, OcrStatus::Success("hello".into())));
        assert_eq!(state.for_item(7).status, OcrStatus::Success("hello".into()));
        assert_eq!(state.for_item(9), OcrUiState::default());
        assert!(state.begin(7));
        assert!(state.finish(7, OcrStatus::Error("无语言包".into())));
        assert!(state.begin(7));
        assert!(state.begin(9));
        assert!(!state.finish(7, OcrStatus::Success("stale".into())));
        assert_eq!(state.status, OcrStatus::Loading);

        assert_eq!(
            ocr_status_message(&OcrStatus::Success("你好".into())),
            "已识别图片文字，共 2 字"
        );
        assert_eq!(
            ocr_status_message(&OcrStatus::Error("无语言包".into())),
            "无语言包"
        );
    }

    #[test]
    fn ocr_response_parses_status_success_and_errors() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        assert_eq!(
            ocr_status_from_response(Some(&response(
                0,
                json!({ "success": true, "text": "abc\nDEF" })
            ))),
            OcrStatus::Success("abc\nDEF".into())
        );
        assert_eq!(
            ocr_status_from_response(Some(&response(
                0,
                json!({ "success": false, "error": "未安装 OCR 语言包" })
            ))),
            OcrStatus::Error("未安装 OCR 语言包".into())
        );
        assert_eq!(
            ocr_status_from_response(Some(&response(0, json!({ "success": false })))),
            OcrStatus::Error("无法识别图片文字，请确认已安装 Windows OCR 语言包".into())
        );
        assert_eq!(
            ocr_status_from_response(Some(&response(0, json!({ "success": true, "text": "  " })))),
            OcrStatus::Error("未识别到图片中的文字".into())
        );
        assert_eq!(
            ocr_status_from_response(Some(&response(2, json!({ "success": false })))),
            OcrStatus::Error("识别失败（宿主错误 2）".into())
        );
        assert_eq!(
            ocr_status_from_response(Some(&response(
                3,
                json!({ "success": false, "error": "图片已删除" })
            ))),
            OcrStatus::Error("识别失败：图片已删除".into())
        );
        assert_eq!(
            ocr_status_from_response(None),
            OcrStatus::Error("识别失败：宿主无响应".into())
        );
    }

    #[test]
    fn history_transfer_outcomes_cover_success_cancel_and_failure() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        let outcome = history_transfer_outcome(
            HistoryTransfer::Export,
            Some(&response(
                0,
                json!({ "success": true, "path": "D:\\out.json", "count": 3 }),
            )),
        );
        assert_eq!(outcome.message, "已导出 3 条到 D:\\out.json");
        assert!(!outcome.is_error);
        assert!(!outcome.refresh);

        let cancelled = history_transfer_outcome(
            HistoryTransfer::Export,
            Some(&response(0, json!({ "success": false, "cancelled": true }))),
        );
        assert_eq!(cancelled.message, "已取消导出");
        assert!(!cancelled.is_error);
        assert!(!cancelled.refresh);

        let imported = history_transfer_outcome(
            HistoryTransfer::Import,
            Some(&response(
                0,
                json!({
                    "success": true,
                    "imported": 5,
                    "skipped": 2,
                    "path": "D:\\in.json"
                }),
            )),
        );
        assert_eq!(imported.message, "已导入 5 条，跳过 2 条（D:\\in.json）");
        assert!(!imported.is_error);
        assert!(imported.refresh);

        let import_cancelled = history_transfer_outcome(
            HistoryTransfer::Import,
            Some(&response(0, json!({ "success": true, "cancelled": true }))),
        );
        assert_eq!(import_cancelled.message, "已取消导入");
        assert!(!import_cancelled.is_error);
        assert!(!import_cancelled.refresh);

        let failed = history_transfer_outcome(
            HistoryTransfer::Import,
            Some(&response(
                0,
                json!({ "success": false, "error": "文件格式无效" }),
            )),
        );
        assert_eq!(failed.message, "导入失败：文件格式无效");
        assert!(failed.is_error);
        assert!(!failed.refresh);

        let host_error = history_transfer_outcome(
            HistoryTransfer::Export,
            Some(&response(4, json!({ "success": false }))),
        );
        assert_eq!(host_error.message, "导出失败（宿主错误 4）");
        assert!(host_error.is_error);

        let no_response = history_transfer_outcome(HistoryTransfer::Export, None);
        assert_eq!(no_response.message, "导出失败：宿主无响应");
        assert!(no_response.is_error);
    }

    #[test]
    fn window_creation_bounds_are_logical_not_double_scaled() {
        let monitor = MonitorSnapshot {
            work_area: Rect::new(1920.0, 0.0, 2560.0, 1370.0),
            scale: 1.25,
        };
        let physical = monitor.window_rect(440.0, 560.0);
        assert!((physical.width - 550.0).abs() < 1e-9);
        assert!((physical.height - 700.0).abs() < 1e-9);
        let logical = logical_bounds(physical, monitor.scale);
        // GPUI multiplies logical bounds by the display scale factor again, so
        // the round-trip must land back on the physical 550x700 client rect.
        assert!((logical.origin.x.as_f32() * 1.25 - physical.x as f32).abs() < 0.01);
        assert!((logical.origin.y.as_f32() * 1.25 - physical.y as f32).abs() < 0.01);
        assert!((logical.size.width.as_f32() * 1.25 - 550.0).abs() < 0.01);
        assert!((logical.size.height.as_f32() * 1.25 - 700.0).abs() < 0.01);
        // Preview placements are already DIPs and must be handed over as-is.
        let preview = dip_bounds(Rect::new(292.0, 180.0, 292.0, 328.0));
        assert_eq!(preview.origin.x.as_f32(), 292.0);
        assert_eq!(preview.origin.y.as_f32(), 180.0);
        assert_eq!(preview.size.width.as_f32(), 292.0);
        assert_eq!(preview.size.height.as_f32(), 328.0);
    }
}
