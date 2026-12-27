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
    GlobalElementId, HighlightStyle, Hsla, Img, InteractiveElement, IntoElement, LayoutId,
    ObjectFit, ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent, ShapedLine,
    SharedString, Styled, StyledImage, StyledText, TextAlign, TextInputAction,
    TextInputConfiguration, TextRun, UTF16Selection, UnderlineStyle, Window, WindowBounds,
    WindowHandle, WindowKind, WindowOptions,
};
use serde_json::{json, Value};

#[path = "launcher_preview.rs"]
mod preview;

use crate::bridge::{Bridge, HostMessage, HostResponse};
use crate::launcher_model::{
    current_unix_ms, effective_file_kind, evaluate_local_query, format_duration_ms,
    format_file_size, format_modified_date, highlight_ranges, is_file_like_row, is_url_path,
    launcher_row_identity, merge_search_rows, next_quick_sort, parse_activation_result,
    parse_history_response, quick_switch_index, row_has_content_match, search_files_params,
    should_hide_after_activation, should_search_files, snippet_highlight_ranges, HistoryCycleState,
    HistoryDirection, LauncherActivationResult, LauncherCategory, LauncherEmptyHint,
    LauncherFileKind, LauncherFileSearchState, LauncherFileSearchStatus, LauncherHistoryItem,
    LauncherQueryResult, LauncherQueryState, LauncherRow, LauncherSearchFilesResponse,
    LauncherSearchFilters, LauncherSizeFilter, LauncherSort, LauncherSortDir, LauncherTab,
    LauncherTimeFilter, LauncherViewMode, FILE_SEARCH_DEBOUNCE_MS, LOCAL_CALC_ACTION,
    LOCAL_WEB_ACTION, PREVIEW_DEFAULT_MAX_CHARS, SEARCH_FILES_DEFAULT_LIMIT,
    SEARCH_HISTORY_DEFAULT_LIMIT,
};
use crate::theme::{
    density_row_height, density_space, effective_density, layout as geometry,
    typography::{self, font as configured_font},
    Density,
};
use crate::ui_kit::{self, icons, ScrollbarGeometry};
use crate::window_shell::{hide_window, is_window_visible, show_window, window_hwnd};

/// Capability bit enabled by the launcher UI PR.
pub(crate) const CAPABILITY: u32 = 1 << 0;

const WINDOW_ID: &str = "launcher";
const SHOW_GRACE_PERIOD: Duration = Duration::from_millis(250);
const EMPTY_ROWS: usize = 1;
const LAUNCHER_WIDE_WIDTH: f32 = 920.0;
const LAUNCHER_WIDE_PREVIEW_WIDTH: f32 = 960.0;
const LAUNCHER_PREVIEW_WIDTH: f32 = 360.0;
const LAUNCHER_TOOLBAR_HEIGHT: f32 = 38.0;
const LAUNCHER_SORTBAR_HEIGHT: f32 = 30.0;
const LAUNCHER_GRID_COLUMNS: usize = 4;
const LAUNCHER_GRID_VISIBLE_ROWS: usize = 3;
const LAUNCHER_GRID_CARD_HEIGHT: f32 = 146.0;
const LAUNCHER_GRID_GAP: f32 = 8.0;
const LAUNCHER_GRID_TOP_PADDING: f32 = 6.0;
const LAUNCHER_PREVIEW_MIN_HEIGHT: f32 = 480.0;
const LAUNCHER_PREVIEW_HEADER_HEIGHT: f32 = 38.0;
const LAUNCHER_MENU_WIDTH: f32 = 224.0;
const LAUNCHER_MENU_ITEM_HEIGHT: f32 = 30.0;
const LAUNCHER_MENU_PADDING: f32 = 4.0;
const LAUNCHER_MENU_MAX_HEIGHT: f32 = 240.0;
const LAUNCHER_HISTORY_MENU_WIDTH: f32 = 360.0;
const LAUNCHER_HISTORY_MENU_MAX_HEIGHT: f32 = 300.0;
const LAUNCHER_HISTORY_EMPTY_HEIGHT: f32 = 84.0;
const LAUNCHER_MENU_MARGIN: f32 = 8.0;
const LAUNCHER_WINDOW_MARGIN: f32 = 8.0;
const LAUNCHER_PREVIEW_PADDING: f32 = 12.0;
const PREVIEW_MAX_FRAMES: usize = 6;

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

fn query_height_for(density: Density) -> f32 {
    density_space(density, geometry::LAUNCHER_QUERY_HEIGHT)
}

fn row_height_for(density: Density) -> f32 {
    density_row_height(density, geometry::LAUNCHER_ROW_HEIGHT)
}

fn footer_height_for(density: Density) -> f32 {
    density_space(density, geometry::LAUNCHER_FOOTER_HEIGHT)
}

fn bottom_gap_for(density: Density) -> f32 {
    density_space(density, geometry::LAUNCHER_BOTTOM_GAP)
}

/// Launcher window height in DIP for the active density. The 640 DIP width,
/// 8 visible row cap and scrolling contract are unaffected by density.
fn launcher_height_for(density: Density, result_rows: usize) -> f32 {
    let visible = result_rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
    query_height_for(density)
        + visible as f32 * row_height_for(density)
        + footer_height_for(density)
        + bottom_gap_for(density)
}

fn launcher_height(result_rows: usize) -> f32 {
    launcher_height_for(effective_density(), result_rows)
}

fn launcher_height_with_context_menu(normal_height: f32, item_count: usize, pointer_y: f32) -> f32 {
    let menu_height = context_menu_height(item_count);
    let below_y = (pointer_y - geometry::SPACE_SM).max(CONTEXT_MENU_MARGIN);
    let fits_below = below_y + menu_height + CONTEXT_MENU_MARGIN <= normal_height;
    let fits_above = pointer_y - geometry::SPACE_SM - menu_height >= CONTEXT_MENU_MARGIN;
    if fits_below || fits_above {
        normal_height
    } else {
        normal_height.max(below_y + menu_height + CONTEXT_MENU_MARGIN)
    }
}

fn toolbar_height_for(density: Density) -> f32 {
    density_space(density, LAUNCHER_TOOLBAR_HEIGHT)
}

fn sortbar_height_for(density: Density) -> f32 {
    density_space(density, LAUNCHER_SORTBAR_HEIGHT)
}

fn grid_card_height_for(density: Density) -> f32 {
    density_row_height(density, LAUNCHER_GRID_CARD_HEIGHT)
}

fn grid_gap_for(density: Density) -> f32 {
    density_space(density, LAUNCHER_GRID_GAP)
}

fn visible_row_capacity(view: LauncherViewMode) -> usize {
    match view {
        LauncherViewMode::List => geometry::LAUNCHER_MAX_VISIBLE_ROWS,
        LauncherViewMode::Grid => LAUNCHER_GRID_COLUMNS * LAUNCHER_GRID_VISIBLE_ROWS,
    }
}

fn visible_rows_for(rows: usize, view: LauncherViewMode) -> usize {
    rows.clamp(EMPTY_ROWS, visible_row_capacity(view))
}

fn grid_view_rows(rows: usize) -> usize {
    let total_rows = rows.div_ceil(LAUNCHER_GRID_COLUMNS);
    total_rows.clamp(1, LAUNCHER_GRID_VISIBLE_ROWS)
}

fn list_viewport_height_for(density: Density, rows: usize, view: LauncherViewMode) -> f32 {
    match view {
        LauncherViewMode::List => visible_rows_for(rows, view) as f32 * row_height_for(density),
        LauncherViewMode::Grid => {
            let grid_rows = grid_view_rows(rows);
            grid_rows as f32 * grid_card_height_for(density)
                + grid_rows.saturating_sub(1) as f32 * grid_gap_for(density)
                + LAUNCHER_GRID_TOP_PADDING
        }
    }
}

/// Pure app/bookmark tabs without preview stay at the compact 640 DIP width.
/// File, content, all-with-files and preview layouts use the wide panel.
fn launcher_is_wide(
    tab: LauncherTab,
    file_results: usize,
    file_search_active: bool,
    preview_visible: bool,
) -> bool {
    preview_visible
        || matches!(tab, LauncherTab::File | LauncherTab::Content)
        || (tab == LauncherTab::All && (file_results > 0 || file_search_active))
}

fn launcher_width_for(
    tab: LauncherTab,
    file_results: usize,
    file_search_active: bool,
    preview_visible: bool,
) -> f32 {
    if preview_visible {
        LAUNCHER_WIDE_PREVIEW_WIDTH
    } else if launcher_is_wide(tab, file_results, file_search_active, preview_visible) {
        LAUNCHER_WIDE_WIDTH
    } else {
        geometry::LAUNCHER_WIDTH
    }
}

fn launcher_height_for_panel(
    density: Density,
    rows: usize,
    tab: LauncherTab,
    view: LauncherViewMode,
    file_results: usize,
    file_search_active: bool,
    preview_visible: bool,
) -> f32 {
    if !launcher_is_wide(tab, file_results, file_search_active, preview_visible) {
        return launcher_height_for(density, rows);
    }
    let rows_height = list_viewport_height_for(density, rows, view);
    let list_column = sortbar_height_for(density) + rows_height;
    let content = if preview_visible {
        list_column.max(density_space(density, LAUNCHER_PREVIEW_MIN_HEIGHT))
    } else {
        list_column
    };
    query_height_for(density)
        + toolbar_height_for(density)
        + content
        + footer_height_for(density)
        + bottom_gap_for(density)
}

/// Physical window geometry with DIP width/height clamped inside the work area.
fn launcher_window_geometry(
    work_area: WorkArea,
    dpi: u32,
    width_dip: f32,
    height_dip: f32,
) -> (i32, i32, i32, i32) {
    let scale = dpi.max(96) as f32 / 96.0;
    let margin = (LAUNCHER_WINDOW_MARGIN * scale).round() as i32;
    let max_width = (work_area.width() - margin * 2).max(1);
    let max_height = (work_area.height() - margin * 2).max(1);
    let width = ((width_dip.max(1.0) * scale).round() as i32).clamp(1, max_width);
    // Density-scaled heights are fractional DIP; round the physical height
    // up so the last row and footer are never clipped by a sub-pixel shortfall.
    let height = ((height_dip.max(1.0) * scale).ceil() as i32).clamp(1, max_height);
    let (x, y) = launcher_position(work_area, width, height);
    (x, y, width, height)
}

fn query_height() -> f32 {
    query_height_for(effective_density())
}

fn row_height() -> f32 {
    row_height_for(effective_density())
}

fn footer_height() -> f32 {
    footer_height_for(effective_density())
}

fn bottom_gap() -> f32 {
    bottom_gap_for(effective_density())
}

/// Scales a base spacing/padding metric (DIP) for the active density.
fn sp(base: f32) -> f32 {
    density_space(effective_density(), base)
}

fn launcher_scrollbar_for(
    density: Density,
    first_visible: usize,
    total_rows: usize,
) -> Option<ScrollbarGeometry> {
    let viewport_rows = total_rows.clamp(EMPTY_ROWS, geometry::LAUNCHER_MAX_VISIBLE_ROWS);
    let row_height = row_height_for(density);
    let track_height = viewport_rows as f32 * row_height;
    ui_kit::vertical_scrollbar(
        track_height,
        track_height,
        total_rows as f32 * row_height,
        first_visible as f32 * row_height,
    )
}

fn launcher_scrollbar(first_visible: usize, total_rows: usize) -> Option<ScrollbarGeometry> {
    launcher_scrollbar_for(effective_density(), first_visible, total_rows)
}

fn grid_scrollbar_for(
    density: Density,
    first_visible_item: usize,
    total_items: usize,
) -> Option<ScrollbarGeometry> {
    if total_items == 0 {
        return None;
    }
    let total_rows = total_items.div_ceil(LAUNCHER_GRID_COLUMNS);
    let viewport_rows = total_rows.clamp(EMPTY_ROWS, LAUNCHER_GRID_VISIBLE_ROWS);
    let card_height = grid_card_height_for(density);
    let gap = grid_gap_for(density);
    let row_pitch = card_height + gap;
    let track_height = viewport_rows as f32 * row_pitch - gap + LAUNCHER_GRID_TOP_PADDING;
    let content_height = total_rows as f32 * row_pitch - gap + LAUNCHER_GRID_TOP_PADDING;
    let first_row = first_visible_item / LAUNCHER_GRID_COLUMNS;
    ui_kit::vertical_scrollbar(
        track_height,
        track_height,
        content_height,
        first_row as f32 * row_pitch,
    )
}

fn grid_scrollbar(
    density: Density,
    first_visible_item: usize,
    total_items: usize,
) -> Option<ScrollbarGeometry> {
    grid_scrollbar_for(density, first_visible_item, total_items)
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

fn scrollbar_selection_for(density: Density, offset: f32) -> usize {
    (offset / row_height_for(density)).round() as usize
}

fn scrollbar_selection(offset: f32) -> usize {
    scrollbar_selection_for(effective_density(), offset)
}

fn launcher_position(work_area: WorkArea, window_width: i32, window_height: i32) -> (i32, i32) {
    let x = work_area.left + (work_area.width() - window_width) / 2;
    let available = work_area.height().saturating_sub(window_height);
    let y = work_area.top + available / 5;
    (x, y)
}

fn launcher_geometry(work_area: WorkArea, dpi: u32, height: f32) -> (i32, i32, i32, i32) {
    launcher_window_geometry(work_area, dpi, geometry::LAUNCHER_WIDTH, height)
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

const CONTEXT_MENU_WIDTH: f32 = 236.0;
const CONTEXT_MENU_ITEM_HEIGHT: f32 = 34.0;
const CONTEXT_MENU_PADDING: f32 = 4.0;
const CONTEXT_MENU_MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherContextMenuAction {
    Open,
    RunAsAdmin,
    OpenLocation,
    CopyPath,
    CopyName,
    TogglePin,
    Properties,
}

impl LauncherContextMenuAction {
    fn label(self, pinned: bool) -> &'static str {
        match self {
            Self::Open => "打开",
            Self::RunAsAdmin => "以管理员身份运行",
            Self::OpenLocation => "打开所在位置",
            Self::CopyPath => "复制路径",
            Self::CopyName => "复制名称",
            Self::TogglePin => {
                if pinned {
                    "取消固定"
                } else {
                    "固定到顶部"
                }
            }
            Self::Properties => "属性",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Open => icons::APP,
            Self::RunAsAdmin => icons::SETTINGS,
            Self::OpenLocation => icons::OPEN_LOCATION,
            Self::CopyPath | Self::CopyName => icons::COPY,
            Self::TogglePin => icons::PIN,
            Self::Properties => icons::INFO,
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Open => "Enter",
            Self::TogglePin => "Ctrl+P",
            _ => "",
        }
    }
}

#[derive(Clone, Debug)]
struct LauncherContextMenuState {
    row_index: usize,
    row: LauncherRow,
    actions: Vec<LauncherContextMenuAction>,
    pointer: (f32, f32),
    selected: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContextMenuKeyAction {
    Move(usize),
    Activate,
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LauncherNotice {
    text: String,
    is_error: bool,
}

fn context_menu_item_height_for(density: Density) -> f32 {
    density_row_height(density, CONTEXT_MENU_ITEM_HEIGHT)
}

fn context_menu_padding_for(density: Density) -> f32 {
    density_space(density, CONTEXT_MENU_PADDING)
}

fn context_menu_height_for(density: Density, item_count: usize) -> f32 {
    item_count as f32 * context_menu_item_height_for(density)
        + context_menu_padding_for(density) * 2.0
}

fn context_menu_height(item_count: usize) -> f32 {
    context_menu_height_for(effective_density(), item_count)
}

fn launcher_context_menu_position(
    pointer: (f32, f32),
    window_width: f32,
    window_height: f32,
    item_count: usize,
) -> (f32, f32) {
    let height = context_menu_height(item_count);
    let max_x = (window_width - CONTEXT_MENU_WIDTH - CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_MARGIN);
    let max_y = (window_height - height - CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_MARGIN);
    let below_y = (pointer.1 - geometry::SPACE_SM).max(CONTEXT_MENU_MARGIN);
    let above_y = pointer.1 - geometry::SPACE_SM - height;
    let y = if below_y <= max_y {
        below_y
    } else if above_y >= CONTEXT_MENU_MARGIN {
        above_y
    } else {
        max_y
    };
    (
        (pointer.0 - geometry::SPACE_SM).clamp(CONTEXT_MENU_MARGIN, max_x),
        y,
    )
}

fn context_menu_key_action(
    key: &str,
    selected: usize,
    count: usize,
) -> Option<ContextMenuKeyAction> {
    if key == "escape" {
        return Some(ContextMenuKeyAction::Close);
    }
    if count == 0 {
        return None;
    }
    let selected = selected.min(count - 1);
    match key {
        "up" => Some(ContextMenuKeyAction::Move(if selected == 0 {
            count - 1
        } else {
            selected - 1
        })),
        "down" => Some(ContextMenuKeyAction::Move((selected + 1) % count)),
        "home" => Some(ContextMenuKeyAction::Move(0)),
        "end" => Some(ContextMenuKeyAction::Move(count - 1)),
        "enter" | "space" => Some(ContextMenuKeyAction::Activate),
        _ => None,
    }
}

fn can_run_as_admin(row: &LauncherRow) -> bool {
    let path = row.path.trim().trim_matches('"').to_ascii_lowercase();
    let extension = Path::new(&path).extension().and_then(|ext| ext.to_str());
    matches!(extension, Some("exe" | "lnk" | "msi" | "bat" | "cmd"))
}

fn context_menu_actions(row: &LauncherRow) -> Vec<LauncherContextMenuAction> {
    if matches!(row.action.as_str(), LOCAL_CALC_ACTION | LOCAL_WEB_ACTION) {
        return vec![
            LauncherContextMenuAction::Open,
            LauncherContextMenuAction::CopyPath,
            LauncherContextMenuAction::CopyName,
        ];
    }
    let mut actions = vec![LauncherContextMenuAction::Open];
    if can_run_as_admin(row) {
        actions.push(LauncherContextMenuAction::RunAsAdmin);
    }
    actions.extend([
        LauncherContextMenuAction::OpenLocation,
        LauncherContextMenuAction::CopyPath,
        LauncherContextMenuAction::CopyName,
        LauncherContextMenuAction::TogglePin,
        LauncherContextMenuAction::Properties,
    ]);
    actions
}

fn row_action_params(action: &str, row: &LauncherRow) -> Value {
    json!({ "action": action, "row": row })
}

/// Ctrl+C copies the selected file (CF_HDROP) only when the row has a path.
fn copy_file_params(row: &LauncherRow) -> Option<Value> {
    if row.path.trim().is_empty() {
        None
    } else {
        Some(row_action_params("copyFile", row))
    }
}

fn web_search_params(query: &str) -> Value {
    json!({ "action": "webSearch", "query": query })
}

fn pin_params(row: &LauncherRow, pinned: bool) -> Value {
    json!({ "row": row, "pinned": pinned })
}

fn host_failure(response: &HostResponse, fallback: &str) -> Option<String> {
    let detail = response
        .body
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|detail| !detail.is_empty());
    if response.status != 0 {
        return Some(match detail {
            Some(detail) => format!("{fallback}：{detail}（错误码 {}）", response.status),
            None => format!("{fallback}（错误码 {}）", response.status),
        });
    }
    match response.body.get("success").and_then(Value::as_bool) {
        Some(false) => Some(match detail {
            Some(detail) => format!("{fallback}：{detail}"),
            None => fallback.to_owned(),
        }),
        Some(true) => None,
        None => Some(format!("{fallback}：返回了无法识别的数据")),
    }
}

fn parse_pin_response(response: &HostResponse) -> Result<bool, String> {
    if let Some(error) = host_failure(response, "固定失败") {
        return Err(error);
    }
    response
        .body
        .get("pinned")
        .and_then(Value::as_bool)
        .ok_or_else(|| "固定失败：返回了无法识别的数据".to_owned())
}

fn parse_action_response(response: &HostResponse) -> Result<Option<String>, String> {
    if let Some(error) = host_failure(response, "操作失败") {
        return Err(error);
    }
    Ok(response
        .body
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(str::to_owned))
}

fn launcher_row_type_label(row: &LauncherRow) -> String {
    if row.is_directory || row.kind.eq_ignore_ascii_case("folder") {
        return "文件夹".into();
    }
    let extension = row.extension.trim().trim_start_matches('.');
    if !extension.is_empty() {
        return extension.to_ascii_uppercase();
    }
    let kind = format!("{} {}", row.result_type, row.action).to_ascii_lowercase();
    if kind.contains("calculator") || kind.contains("calc") {
        return "计算".into();
    }
    if kind.contains("web") || kind.contains("url") || kind.contains("bookmark") {
        return "网页".into();
    }
    if kind.contains("folder") || kind.contains("directory") {
        return "文件夹".into();
    }
    if kind.contains("file") {
        return "文件".into();
    }
    if kind.contains("app") {
        return "应用".into();
    }
    if let Some(extension) = Path::new(&row.path)
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.is_empty())
    {
        return extension.to_ascii_uppercase();
    }
    if !row.result_type.is_empty() {
        return row.result_type.to_ascii_uppercase();
    }
    "项目".into()
}

fn launcher_row_detail_path(row: &LauncherRow) -> &str {
    if !row.path.is_empty() {
        &row.path
    } else if !row.subtitle.is_empty() {
        &row.subtitle
    } else {
        &row.title
    }
}

fn launcher_row_action_hint(row: &LauncherRow) -> String {
    if row.action == LOCAL_CALC_ACTION {
        "Enter 复制结果".into()
    } else if row.action == LOCAL_WEB_ACTION {
        "Enter 搜索网页".into()
    } else if row.pinned {
        "Enter 打开 · Ctrl+P 取消固定 · Shift+F10 菜单".into()
    } else {
        "Enter 打开 · Ctrl+P 固定 · Shift+F10 菜单".into()
    }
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

fn parse_search_files_response(
    response: &HostResponse,
) -> Result<LauncherSearchFilesResponse, String> {
    let detail = response
        .body
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|detail| !detail.is_empty());
    if response.status != 0 {
        return Err(match detail {
            Some(detail) => format!("文件搜索失败：{detail}（错误码 {}）", response.status),
            None => format!("文件搜索失败（错误码 {}）", response.status),
        });
    }
    serde_json::from_value(response.body.clone())
        .map_err(|_| "文件搜索服务返回了无法识别的数据".to_owned())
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
    let pal = crate::theme::palette();
    ui_kit::icon(glyph, 20.0, rgb(pal.muted.to_rgb_u32()).into())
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
    let pal = crate::theme::palette();
    div()
        .h(px(sp(24.0)))
        .px(px(sp(8.0)))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(rgb(pal.hairline.to_rgb_u32()))
        .bg(rgb(pal.keycap.to_rgb_u32()))
        .text_size(px(typography::LAUNCHER_BADGE_SIZE))
        .line_height(px(typography::LAUNCHER_BADGE_LINE))
        .text_color(rgb(if selected {
            pal.text.to_rgb_u32()
        } else {
            pal.muted.to_rgb_u32()
        }))
        .child(text.into())
        .into_any_element()
}

fn footer_keycap(text: &'static str) -> AnyElement {
    let pal = crate::theme::palette();
    div()
        .h(px(sp(18.0)))
        .px(px(sp(6.0)))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .bg(rgb(pal.keycap.to_rgb_u32()))
        .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
        .line_height(px(typography::LAUNCHER_FOOTER_LINE))
        .text_color(rgb(pal.muted.to_rgb_u32()))
        .child(text)
        .into_any_element()
}

fn launcher_footer_hints() -> AnyElement {
    let pal = crate::theme::palette();
    div()
        .h(px(footer_height()))
        .w_full()
        .flex_shrink_0()
        .px(px(sp(20.0)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(sp(6.0)))
        .border_t_1()
        .border_color(rgb(pal.hairline.to_rgb_u32()))
        .bg(rgb(pal.track.to_rgb_u32()))
        .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
        .line_height(px(typography::LAUNCHER_FOOTER_LINE))
        .text_color(rgb(pal.muted.to_rgb_u32()))
        .child(footer_keycap("↑↓"))
        .child("选择")
        .child("·")
        .child(footer_keycap("Enter"))
        .child("打开")
        .child("·")
        .child(footer_keycap("Ctrl+Enter"))
        .child("打开位置")
        .child("·")
        .child(footer_keycap("Alt+P"))
        .child("预览")
        .child("·")
        .child(footer_keycap("Esc"))
        .child("关闭")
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
fn window_work_area(hwnd: isize) -> Option<WorkArea> {
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
    };
    let monitor = unsafe { MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST) };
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
    Some(WorkArea {
        left: work.left,
        top: work.top,
        right: work.right,
        bottom: work.bottom,
    })
}

#[cfg(windows)]
fn initial_launcher_bounds() -> Bounds<Pixels> {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let height = launcher_height(0);
    let Some((work_area, monitor)) = cursor_monitor() else {
        return Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(geometry::LAUNCHER_WIDTH), px(height.ceil())),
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
        size(px(geometry::LAUNCHER_WIDTH), px(height.ceil())),
    )
}

#[cfg(not(windows))]
fn initial_launcher_bounds() -> Bounds<Pixels> {
    Bounds::new(
        point(px(0.0), px(0.0)),
        size(px(geometry::LAUNCHER_WIDTH), px(launcher_height(0).ceil())),
    )
}

#[cfg(windows)]
fn resize_launcher_window(window: &mut Window, width: f32, height: f32, cx: &mut App) {
    resize_launcher_window_impl(window, width, height, false, cx);
}

#[cfg(windows)]
fn resize_launcher_window_keep_origin(window: &mut Window, width: f32, height: f32, cx: &mut App) {
    resize_launcher_window_impl(window, width, height, true, cx);
}

#[cfg(windows)]
fn resize_launcher_window_impl(
    window: &mut Window,
    width: f32,
    height: f32,
    keep_origin: bool,
    cx: &mut App,
) {
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
        },
    };
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    let Some(work_area) = cursor_work_area().or_else(|| window_work_area(hwnd)) else {
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd as HWND) }.max(96);
    let (mut x, mut y, width, height) = launcher_window_geometry(work_area, dpi, width, height);
    if keep_origin {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd as HWND, &mut rect) } != 0 {
            x = rect.left;
            y = rect.top;
        }
        x = x.clamp(
            work_area.left,
            (work_area.right - width).max(work_area.left),
        );
        y = y.clamp(
            work_area.top,
            (work_area.bottom - height).max(work_area.top),
        );
    }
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
fn resize_launcher_window(window: &mut Window, width: f32, height: f32, _cx: &mut App) {
    window.resize(size(px(width), px(height)));
}

#[cfg(not(windows))]
fn resize_launcher_window_keep_origin(window: &mut Window, width: f32, height: f32, _cx: &mut App) {
    window.resize(size(px(width), px(height)));
}

#[cfg(not(windows))]
fn hover_threshold() -> (i32, i32) {
    (4, 4)
}

#[cfg(not(windows))]
fn current_cursor_position() -> Option<(i32, i32)> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherMenu {
    Time,
    Size,
    Location,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LauncherMenuOption {
    value: String,
    label: String,
    selected: bool,
}

fn location_options() -> Vec<(String, String)> {
    let mut options = vec![(String::new(), "不限位置".to_owned())];
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let profile = profile.trim().trim_end_matches(['\\', '/']).to_owned();
        if !profile.is_empty() {
            for (label, folder) in [
                ("桌面", "Desktop"),
                ("文档", "Documents"),
                ("下载", "Downloads"),
                ("图片", "Pictures"),
                ("音乐", "Music"),
                ("视频", "Videos"),
            ] {
                options.push((format!("{profile}\\{folder}"), label.to_owned()));
            }
        }
    }
    if let Ok(drive) = std::env::var("SystemDrive") {
        let drive = drive.trim().trim_end_matches('\\').to_owned();
        if !drive.is_empty() {
            options.push((format!("{drive}\\"), format!("系统盘 ({drive})")));
        }
    }
    options
}

fn location_label(filters: &LauncherSearchFilters) -> String {
    let current = filters.location.trim();
    if current.is_empty() {
        return "不限位置".to_owned();
    }
    location_options()
        .into_iter()
        .find(|(value, _)| value.eq_ignore_ascii_case(current))
        .map(|(_, label)| label)
        .unwrap_or_else(|| current.to_owned())
}

fn menu_options(menu: LauncherMenu, filters: &LauncherSearchFilters) -> Vec<LauncherMenuOption> {
    match menu {
        LauncherMenu::Time => LauncherTimeFilter::ALL
            .into_iter()
            .map(|filter| LauncherMenuOption {
                value: filter.as_str().to_owned(),
                label: filter.label().to_owned(),
                selected: filters.time == filter,
            })
            .collect(),
        LauncherMenu::Size => LauncherSizeFilter::ALL
            .into_iter()
            .map(|filter| LauncherMenuOption {
                value: filter.as_str().to_owned(),
                label: filter.label().to_owned(),
                selected: filters.size == filter,
            })
            .collect(),
        LauncherMenu::Location => {
            let current = filters.location.trim();
            location_options()
                .into_iter()
                .map(|(value, label)| LauncherMenuOption {
                    selected: value.eq_ignore_ascii_case(current),
                    value,
                    label,
                })
                .collect()
        }
    }
}

fn menu_height_for(density: Density, option_count: usize) -> f32 {
    let content = option_count as f32 * density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT)
        + density_space(density, LAUNCHER_MENU_PADDING) * 2.0;
    content.min(density_space(density, LAUNCHER_MENU_MAX_HEIGHT))
}

/// Returns `(total_height, list_height, visible_items)` for the history
/// dropdown. Non-empty lists keep a pinned footer row for "清空历史".
fn history_menu_metrics(density: Density, item_count: usize) -> (f32, f32, usize) {
    let item_height = density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT);
    let padding = density_space(density, LAUNCHER_MENU_PADDING);
    if item_count == 0 {
        let empty_height = density_space(density, LAUNCHER_HISTORY_EMPTY_HEIGHT);
        return (padding * 2.0 + empty_height, empty_height, 0);
    }
    let footer_height = item_height;
    let max_height = density_space(density, LAUNCHER_HISTORY_MENU_MAX_HEIGHT);
    let max_list_height = (max_height - padding * 2.0 - footer_height).max(item_height);
    let visible = ((max_list_height / item_height).floor() as usize).max(1);
    let list_height = item_count.min(visible) as f32 * item_height;
    (
        padding * 2.0 + list_height + footer_height,
        list_height,
        visible,
    )
}

fn menu_visible_range(option_count: usize, scroll: usize, visible: usize) -> Range<usize> {
    if option_count == 0 {
        return 0..0;
    }
    let visible = visible.max(1);
    let start = scroll.min(option_count.saturating_sub(visible));
    start..(start + visible).min(option_count)
}

fn menu_selected_index(options: &[LauncherMenuOption]) -> usize {
    options
        .iter()
        .position(|option| option.selected)
        .unwrap_or(0)
}

fn preview_highlight_style(pal: &crate::theme::Palette) -> HighlightStyle {
    HighlightStyle {
        color: Some(Hsla::from(rgb(pal.text.to_rgb_u32()))),
        background_color: Some(Hsla::from(rgba(pal.accent.with_alpha(0x55)))),
        ..Default::default()
    }
}

fn highlighted_text(
    text: impl Into<SharedString>,
    ranges: Vec<Range<usize>>,
    pal: &crate::theme::Palette,
) -> StyledText {
    let text: SharedString = text.into();
    if ranges.is_empty() {
        return StyledText::new(text);
    }
    let style = preview_highlight_style(pal);
    StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (range, style)))
}

fn launcher_file_glyph(row: &LauncherRow) -> &'static str {
    match effective_file_kind(row) {
        LauncherFileKind::Folder => icons::FOLDER,
        LauncherFileKind::Image => icons::IMAGE,
        LauncherFileKind::Video => icons::CAMERA,
        LauncherFileKind::Audio => icons::APP,
        LauncherFileKind::Content => icons::SEARCH,
        LauncherFileKind::Doc | LauncherFileKind::Archive | LauncherFileKind::Code => {
            icons::DOCUMENT
        }
        LauncherFileKind::All => {
            if row_has_content_match(row) {
                icons::SEARCH
            } else {
                icons::DOCUMENT
            }
        }
    }
}

fn launcher_row_glyph(row: &LauncherRow) -> &'static str {
    if is_file_like_row(row) {
        launcher_file_glyph(row)
    } else {
        launcher_icon_glyph(row)
    }
}

fn preview_image_path(path: &str) -> Option<PathBuf> {
    launcher_icon_path(path)
}

fn preview_image_placeholder(glyph: &'static str) -> AnyElement {
    let pal = crate::theme::palette();
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .bg(rgb(pal.tile.to_rgb_u32()))
        .child(ui_kit::icon(
            glyph,
            36.0,
            rgb(pal.muted.to_rgb_u32()).into(),
        ))
        .into_any_element()
}

fn preview_image_element(path: &str, height: f32, glyph: &'static str) -> AnyElement {
    match preview_image_path(path) {
        Some(path) => img(path)
            .w_full()
            .h(px(height))
            .object_fit(ObjectFit::Contain)
            .with_loading(move || preview_image_placeholder(glyph))
            .with_fallback(move || preview_image_placeholder(glyph))
            .into_any_element(),
        None => div()
            .w_full()
            .h(px(height))
            .child(preview_image_placeholder(glyph))
            .into_any_element(),
    }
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
    notice: Option<LauncherNotice>,
    context_menu: Option<LauncherContextMenuState>,
    local_query: bool,
    tab: LauncherTab,
    filters: LauncherSearchFilters,
    sort: LauncherSort,
    sort_dir: LauncherSortDir,
    view_mode: LauncherViewMode,
    open_menu: Option<LauncherMenu>,
    menu_scroll: usize,
    history: Vec<LauncherHistoryItem>,
    history_loading: bool,
    history_error: Option<String>,
    history_open: bool,
    history_selected: usize,
    history_scroll: usize,
    history_generation: u64,
    history_cycle: HistoryCycleState,
    local_result: Option<LauncherQueryResult>,
    file_search: LauncherFileSearchState,
    search_generation: u64,
    preview_visible: bool,
    preview: preview::PreviewState,
    preview_anim_generation: u64,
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
            notice: None,
            context_menu: None,
            local_query: false,
            tab: LauncherTab::default(),
            filters: LauncherSearchFilters::default(),
            sort: LauncherSort::default(),
            sort_dir: LauncherSortDir::default(),
            view_mode: LauncherViewMode::default(),
            open_menu: None,
            menu_scroll: 0,
            history: Vec::new(),
            history_loading: false,
            history_error: None,
            history_open: false,
            history_selected: 0,
            history_scroll: 0,
            history_generation: 0,
            history_cycle: HistoryCycleState::new(),
            local_result: None,
            file_search: LauncherFileSearchState::default(),
            search_generation: 0,
            preview_visible: false,
            preview: preview::PreviewState::default(),
            preview_anim_generation: 0,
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
        self.notice = None;
        self.context_menu = None;
        self.local_query = false;
        self.tab = LauncherTab::from_host_category(self.query_state.category());
        self.filters = LauncherSearchFilters::default();
        self.sort = LauncherSort::default();
        self.sort_dir = LauncherSortDir::default();
        self.view_mode = LauncherViewMode::default();
        self.open_menu = None;
        self.menu_scroll = 0;
        self.history_open = false;
        self.history_selected = 0;
        self.history_scroll = 0;
        self.history_cycle.reset();
        self.local_result = None;
        self.file_search.reset_idle();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.preview_visible = false;
        self.preview.reset_view();
        self.preview_anim_generation = self.preview_anim_generation.wrapping_add(1);
        self.last_input_bounds = None;
        self.last_input_layout = None;
        self.visible = true;
        self.shown_at = Instant::now();
        self.hide_on_blur = true;
        self.reset_hover_gate();
        self.sync_window_height(window, cx);
        show_window(window);
        window.focus(&self.focus_handle, cx);
        let (width, height) = self.window_size_dip();
        window.defer(cx, move |window, cx| {
            // Re-apply geometry before the next paint in case activation consumed
            // GPUI's stored initial placement.
            resize_launcher_window(window, width, height, cx);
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
                        let (width, height) = view.window_size_dip();
                        resize_launcher_window(window, width, height, cx);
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
        self.load_settings(window, cx);
        self.refresh_history(cx);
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
        self.notice = None;
        self.context_menu = None;
        self.open_menu = None;
        self.history_open = false;
        self.history_selected = 0;
        self.history_scroll = 0;
        self.history_cycle.reset();
        self.history_generation = self.history_generation.wrapping_add(1);
        self.history_loading = false;
        self.local_query = false;
        self.search_generation = self.search_generation.wrapping_add(1);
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
        self.sync_window_size(window, cx, false);
    }

    fn sync_window_height_keep_origin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_window_size(window, cx, true);
    }

    fn file_result_count(&self) -> usize {
        self.query_state
            .list()
            .rows()
            .iter()
            .filter(|row| is_file_like_row(row))
            .count()
    }

    fn file_search_active(&self) -> bool {
        self.file_search.status != LauncherFileSearchStatus::Idle
            || !self.file_search.rows.is_empty()
    }

    fn is_wide_layout(&self) -> bool {
        launcher_is_wide(
            self.tab,
            self.file_result_count(),
            self.file_search_active(),
            self.preview_visible,
        )
    }

    fn window_size_dip(&self) -> (f32, f32) {
        let rows = if self.query_status.is_error() {
            0
        } else {
            self.query_state.list().rows().len()
        };
        let width = launcher_width_for(
            self.tab,
            self.file_result_count(),
            self.file_search_active(),
            self.preview_visible,
        );
        let height = launcher_height_for_panel(
            effective_density(),
            rows,
            self.tab,
            self.view_mode,
            self.file_result_count(),
            self.file_search_active(),
            self.preview_visible,
        );
        (width, height)
    }

    fn sync_window_size(&mut self, window: &mut Window, cx: &mut Context<Self>, keep_origin: bool) {
        let rows = if self.query_status.is_error() {
            0
        } else {
            self.query_state.list().rows().len()
        };
        let visible_rows = visible_rows_for(rows, self.view_mode);
        self.query_state.list_mut().set_visible_rows(visible_rows);
        self.align_grid_scroll();
        let (width, height) = self.window_size_dip();
        if keep_origin {
            resize_launcher_window_keep_origin(window, width, height, cx);
        } else {
            resize_launcher_window(window, width, height, cx);
        }
    }

    fn load_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.request_generation;
        let Ok((_, receiver)) = self.bridge.request("search.getSettings", json!({})) else {
            self.start_query(window, cx);
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let response = receiver.recv().await.ok();
            {
                let Some(window_handle) = window_handle else {
                    return;
                };
                let _ = window_handle.update(cx, |view, window, cx| {
                    if !view.visible || view.request_generation != generation {
                        return;
                    }
                    if let Some(body) = response.as_ref().and_then(response_json) {
                        if let Some(category) = body.get("defaultCategory").and_then(Value::as_str)
                        {
                            if let Some(category) = LauncherCategory::parse(category) {
                                view.query_state.set_category(category);
                                view.tab = LauncherTab::from_host_category(category);
                            }
                        }
                        if let Some(hide_on_blur) = body.get("hideOnBlur").and_then(Value::as_bool)
                        {
                            view.hide_on_blur = hide_on_blur;
                        }
                    }
                    view.start_query(window, cx);
                });
            }
        })
        .detach();
    }

    fn start_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let query = self.query_state.query().to_owned();
        let category = self.query_state.category();
        self.start_query_with(window, cx, &query, category);
    }

    fn refresh_history(&mut self, cx: &mut Context<Self>) {
        self.history_generation = self.history_generation.wrapping_add(1);
        let generation = self.history_generation;
        let Ok((_, receiver)) = self.bridge.request(
            "launcher.getHistory",
            json!({ "limit": SEARCH_HISTORY_DEFAULT_LIMIT }),
        ) else {
            self.history_loading = false;
            if self.history.is_empty() {
                self.history_error = Some("无法连接搜索服务".to_owned());
            }
            cx.notify();
            return;
        };
        self.history_loading = true;
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let response = receiver.recv().await.ok();
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if view.history_generation != generation {
                    return;
                }
                view.history_loading = false;
                let mut failure = None;
                match response {
                    Some(response) if response.status == 0 => {
                        let parsed = parse_history_response(&response.body);
                        if parsed.success {
                            view.history = parsed.history;
                            view.history_error = None;
                        } else {
                            failure = Some("搜索历史暂时不可用".to_owned());
                        }
                    }
                    Some(_) => failure = Some("搜索历史暂时不可用".to_owned()),
                    None => failure = Some("与搜索服务的连接已断开".to_owned()),
                }
                if let Some(message) = failure {
                    if view.history.is_empty() {
                        view.history_error = Some(message);
                    }
                }
                view.clamp_history_state();
                cx.notify();
            });
        })
        .detach();
    }

    fn clamp_history_state(&mut self) {
        self.history_cycle.clamp(self.history.len());
        if self.history.is_empty() {
            self.history_selected = 0;
            self.history_scroll = 0;
            return;
        }
        self.history_selected = self.history_selected.min(self.history.len() - 1);
        let visible = history_menu_metrics(effective_density(), self.history.len()).2;
        let max_scroll = self.history.len().saturating_sub(visible);
        self.history_scroll = self.history_scroll.min(max_scroll);
    }

    fn record_history(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        let _ = self
            .bridge
            .request("launcher.recordHistory", json!({ "query": query }));
    }

    fn ensure_history_selected_visible(&mut self) {
        let visible = history_menu_metrics(effective_density(), self.history.len())
            .2
            .max(1);
        if self.history_selected < self.history_scroll {
            self.history_scroll = self.history_selected;
        } else if self.history_selected >= self.history_scroll + visible {
            self.history_scroll = self.history_selected + 1 - visible;
        }
        let max_scroll = self.history.len().saturating_sub(visible);
        self.history_scroll = self.history_scroll.min(max_scroll);
    }

    fn toggle_history_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_open = !self.history_open;
        if self.history_open {
            self.open_menu = None;
            self.menu_scroll = 0;
            self.context_menu = None;
            self.history_selected = 0;
            self.history_scroll = 0;
            self.history_error = None;
            self.refresh_history(cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn close_history_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            self.history_open = false;
            self.history_scroll = 0;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn handle_history_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.history_open {
            return false;
        }
        match key {
            "escape" => {
                self.close_history_menu(window, cx);
                true
            }
            "up" | "down" | "home" | "end" => {
                let count = self.history.len();
                if count == 0 {
                    return true;
                }
                let current = self.history_selected.min(count - 1);
                self.history_selected = match key {
                    "up" => {
                        if current == 0 {
                            count - 1
                        } else {
                            current - 1
                        }
                    }
                    "down" => (current + 1) % count,
                    "home" => 0,
                    _ => count - 1,
                };
                self.ensure_history_selected_visible();
                cx.notify();
                true
            }
            "enter" | "space" => {
                if let Some(item) = self.history.get(self.history_selected).cloned() {
                    self.apply_history_query(&item.search, window, cx);
                } else {
                    self.close_history_menu(window, cx);
                }
                true
            }
            "delete" => {
                if let Some(item) = self.history.get(self.history_selected).cloned() {
                    self.remove_history_item(&item.search, cx);
                }
                true
            }
            _ => false,
        }
    }

    fn set_query_text(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let caret = query.len();
        let changed = self.query_state.query() != query;
        if changed {
            self.record_undo();
            self.query_state.set_query(query);
        }
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        if changed {
            self.start_query(window, cx);
            window.notify_text_input_changed(&self.focus_handle);
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn apply_history_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.history_open = false;
        self.history_scroll = 0;
        self.history_cycle.reset();
        window.focus(&self.focus_handle, cx);
        self.set_query_text(query.to_owned(), window, cx);
    }

    fn remove_history_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.history.get(index) {
            let search = item.search.clone();
            self.remove_history_item(&search, cx);
        }
    }

    fn remove_history_item(&mut self, search: &str, cx: &mut Context<Self>) {
        let search = search.trim().to_owned();
        if search.is_empty() {
            return;
        }
        let Ok((_, receiver)) = self
            .bridge
            .request("launcher.removeHistory", json!({ "search": search }))
        else {
            self.set_notice("无法连接搜索服务，请重试", true, cx);
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let ok = receiver
                .recv()
                .await
                .ok()
                .map(|response| {
                    response.status == 0
                        && response.body.get("success").and_then(Value::as_bool) == Some(true)
                })
                .unwrap_or(false);
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if !view.visible {
                    return;
                }
                if ok {
                    view.history
                        .retain(|item| !item.search.eq_ignore_ascii_case(&search));
                    view.clamp_history_state();
                    cx.notify();
                } else {
                    view.set_notice("删除搜索历史失败", true, cx);
                }
            });
        })
        .detach();
    }

    fn clear_history(&mut self, cx: &mut Context<Self>) {
        let Ok((_, receiver)) = self.bridge.request("launcher.clearHistory", json!({})) else {
            self.set_notice("无法连接搜索服务，请重试", true, cx);
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let ok = receiver
                .recv()
                .await
                .ok()
                .map(|response| {
                    response.status == 0
                        && response.body.get("success").and_then(Value::as_bool) == Some(true)
                })
                .unwrap_or(false);
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if !view.visible {
                    return;
                }
                if ok {
                    view.history.clear();
                    view.history_cycle.reset();
                    view.clamp_history_state();
                    view.set_notice("已清空搜索历史", false, cx);
                } else {
                    view.set_notice("清空搜索历史失败", true, cx);
                }
            });
        })
        .detach();
    }

    fn copy_path(&mut self, row: &LauncherRow, cx: &mut Context<Self>) {
        if row.path.trim().is_empty() {
            self.set_notice("该结果没有可复制的路径", true, cx);
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(row.path.clone()));
            self.set_notice("已复制路径", false, cx);
        }
    }

    fn cycle_quick_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sort, sort_dir) = next_quick_sort(self.sort, self.sort_dir);
        self.sort = sort;
        self.sort_dir = sort_dir;
        self.open_menu = None;
        self.menu_scroll = 0;
        self.history_open = false;
        self.restart_file_search(true, window, cx);
        self.set_notice(
            format!("排序：{} {}", sort.label(), sort_dir.label()),
            false,
            cx,
        );
    }

    fn start_query_with(
        &mut self,
        window: &mut Window,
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
        self.notice = None;
        self.context_menu = None;
        self.open_menu = None;
        self.history_open = false;
        self.local_query = false;
        self.reset_hover_gate();
        // Invalidate any in-flight file search for the previous query.
        self.search_generation = self.search_generation.wrapping_add(1);
        self.file_search.reset_idle();
        self.local_result = None;
        if let Some(local) = evaluate_local_query(query) {
            self.local_query = true;
            let result = LauncherQueryResult {
                rows: vec![local.row],
                category: category.as_str().to_owned(),
                ..Default::default()
            };
            self.apply_result(result, window, cx);
            return;
        }
        let Ok((request_id, receiver)) = self
            .bridge
            .request("launcher.query", query_params(query, category))
        else {
            self.query_status = LauncherQueryStatus::Error(LauncherQueryError::RequestUnavailable);
            self.sync_window_height(window, cx);
            cx.notify();
            return;
        };
        self.latest_request_id = Some(request_id);
        if should_search_files(query, self.tab) {
            self.file_search.reset_loading();
            self.schedule_file_search(query.to_owned(), false, cx);
        }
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
        self.sync_window_height(window, cx);
        cx.notify();
    }

    fn schedule_file_search(&mut self, query: String, immediate: bool, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let tab = self.tab;
        if !should_search_files(&query, tab) {
            return;
        }
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        let filters = self.filters.clone();
        let params = search_files_params(
            &query,
            tab,
            &filters,
            self.sort,
            self.sort_dir,
            SEARCH_FILES_DEFAULT_LIMIT,
            0,
        );
        let bridge = self.bridge.clone();
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            if !immediate {
                cx.background_executor()
                    .timer(Duration::from_millis(FILE_SEARCH_DEBOUNCE_MS))
                    .await;
            }
            let Some(window_handle) = window_handle else {
                return;
            };
            let current = window_handle
                .update(cx, |view, _, _| {
                    view.visible && view.search_generation == generation
                })
                .unwrap_or(false);
            if !current {
                return;
            }
            let result = match bridge.request("launcher.searchFiles", params) {
                Ok((_, receiver)) => match receiver.recv().await {
                    Ok(response) => parse_search_files_response(&response),
                    Err(_) => Err("与文件搜索服务的连接已断开，请重试".to_owned()),
                },
                Err(_) => Err("无法连接文件搜索服务，请重试".to_owned()),
            };
            let _ = window_handle.update(cx, |view, window, cx| {
                if !view.visible || view.search_generation != generation {
                    return;
                }
                view.apply_file_search_result(result, window, cx);
            });
        })
        .detach();
    }

    fn restart_file_search(
        &mut self,
        immediate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.visible {
            return;
        }
        let query = self.query_state.query().to_owned();
        self.search_generation = self.search_generation.wrapping_add(1);
        if should_search_files(&query, self.tab) {
            self.file_search.reset_loading();
            self.schedule_file_search(query, immediate, cx);
        } else {
            self.file_search.reset_idle();
        }
        self.rebuild_display_rows(true);
        self.results_generation = self.results_generation.wrapping_add(1);
        self.sync_window_height(window, cx);
        self.sync_preview_selection(cx);
        cx.notify();
    }

    fn apply_file_search_result(
        &mut self,
        result: Result<LauncherSearchFilesResponse, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(response) => self.file_search.apply(response),
            Err(message) => self.file_search.fail(message),
        }
        self.rebuild_display_rows(true);
        self.results_generation = self.results_generation.wrapping_add(1);
        self.sync_window_height(window, cx);
        self.sync_preview_selection(cx);
        cx.notify();
    }

    fn rebuild_display_rows(&mut self, preserve_selection: bool) {
        let selected_identity = if preserve_selection {
            self.query_state
                .list()
                .selected_row()
                .map(launcher_row_identity)
        } else {
            None
        };
        let local_rows = self
            .local_result
            .as_ref()
            .map(|result| result.rows.as_slice())
            .unwrap_or(&[]);
        let rows = if self.local_query {
            local_rows.to_vec()
        } else {
            merge_search_rows(
                self.tab,
                local_rows,
                &self.file_search.rows,
                &self.filters,
                self.sort,
                self.sort_dir,
                current_unix_ms(),
            )
        };
        let category = self
            .local_result
            .as_ref()
            .map(|result| result.category.clone())
            .unwrap_or_else(|| self.query_state.category().as_str().to_owned());
        self.query_state.apply_result(LauncherQueryResult {
            rows,
            category,
            everything_available: false,
            routes_to_everything: false,
        });
        if let Some(identity) = selected_identity {
            if let Some(index) = self
                .query_state
                .list()
                .rows()
                .iter()
                .position(|row| launcher_row_identity(row) == identity)
            {
                self.query_state.list_mut().select(index);
            }
        }
    }

    fn apply_host_results(&mut self, params: Value, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if self.local_query {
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
        self.context_menu = None;
        self.open_menu = None;
        self.history_open = false;
        self.local_result = None;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.file_search.reset_idle();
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
        self.local_result = Some(result);
        self.results_generation = self.results_generation.wrapping_add(1);
        self.query_status = LauncherQueryStatus::Ready;
        self.context_menu = None;
        self.rebuild_display_rows(false);
        self.sync_window_height(window, cx);
        self.reset_hover_gate();
        self.sync_preview_selection(cx);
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
        let query = self.query_state.query().trim().to_owned();
        if !query.is_empty() {
            self.record_history(&query);
        }
        match row.action.as_str() {
            LOCAL_CALC_ACTION => {
                let value = row
                    .action_data
                    .get("value")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| row.title.clone());
                if value.is_empty() {
                    self.set_notice("没有可复制的结果", true, cx);
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(value));
                self.set_notice("已复制计算结果", false, cx);
                return;
            }
            LOCAL_WEB_ACTION => {
                let query = row
                    .action_data
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if query.is_empty() {
                    self.set_notice("搜索关键词为空", true, cx);
                    return;
                }
                self.request_launcher_action(web_search_params(&query), Some("已打开网页搜索"), cx);
                return;
            }
            _ => {}
        }
        self.request_activation(activation_params(&row), cx);
    }

    fn activate_everything(&mut self, cx: &mut Context<Self>) {
        let query = self.query_state.query().to_owned();
        self.record_history(&query);
        self.request_activation(everything_activation_params(&query), cx);
    }

    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.query_state.list().selected() {
            self.activate_index(selected, cx);
        }
    }

    fn move_selection(&mut self, action: SelectionAction, cx: &mut Context<Self>) {
        self.notice = None;
        match action {
            SelectionAction::Up => self.query_state.list_mut().move_up(),
            SelectionAction::Down => self.query_state.list_mut().move_down(),
            SelectionAction::PageUp => self.query_state.list_mut().page_up(),
            SelectionAction::PageDown => self.query_state.list_mut().page_down(),
            SelectionAction::Home => self.query_state.list_mut().home(),
            SelectionAction::End => self.query_state.list_mut().end(),
        }
        self.align_grid_scroll();
        self.sync_preview_selection(cx);
        cx.notify();
    }

    fn align_grid_scroll(&mut self) {
        if self.view_mode != LauncherViewMode::Grid {
            return;
        }
        let Some(selected) = self.query_state.list().selected() else {
            return;
        };
        let selected_row = selected / LAUNCHER_GRID_COLUMNS;
        let scroll_row = self.query_state.list().scroll_offset() / LAUNCHER_GRID_COLUMNS;
        let first_row = if selected_row < scroll_row {
            selected_row
        } else if selected_row >= scroll_row + LAUNCHER_GRID_VISIBLE_ROWS {
            selected_row + 1 - LAUNCHER_GRID_VISIBLE_ROWS
        } else {
            scroll_row
        };
        self.query_state
            .list_mut()
            .set_scroll_offset(first_row * LAUNCHER_GRID_COLUMNS);
    }

    fn set_notice(&mut self, message: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.notice = Some(LauncherNotice {
            text: message.into(),
            is_error,
        });
        cx.notify();
    }

    fn set_category(
        &mut self,
        category: LauncherCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_tab(LauncherTab::from_host_category(category), window, cx);
    }

    fn set_tab(&mut self, tab: LauncherTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == tab {
            window.focus(&self.focus_handle, cx);
            return;
        }
        self.tab = tab;
        self.query_state.set_category(tab.host_category());
        self.context_menu = None;
        self.open_menu = None;
        self.history_open = false;
        self.menu_scroll = 0;
        window.focus(&self.focus_handle, cx);
        self.start_query(window, cx);
        cx.notify();
    }

    fn cycle_category(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.tab;
        let next = if forward {
            current.next()
        } else {
            current.previous()
        };
        self.set_tab(next, window, cx);
    }

    fn set_kind_filter(
        &mut self,
        kind: LauncherFileKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.filters.kind == kind {
            window.focus(&self.focus_handle, cx);
            return;
        }
        self.filters.kind = kind;
        self.open_menu = None;
        window.focus(&self.focus_handle, cx);
        self.restart_file_search(true, window, cx);
    }

    fn set_sort(&mut self, sort: LauncherSort, window: &mut Window, cx: &mut Context<Self>) {
        if self.sort == sort {
            self.sort_dir = self.sort_dir.toggle();
        } else {
            self.sort = sort;
            self.sort_dir = sort.default_dir();
        }
        self.restart_file_search(true, window, cx);
    }

    fn toggle_view_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view_mode = self.view_mode.toggle();
        self.hovered_row = None;
        self.scrollbar_drag = None;
        self.align_grid_scroll();
        self.sync_window_height(window, cx);
        cx.notify();
    }

    fn open_launcher_menu(
        &mut self,
        menu: LauncherMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = if self.open_menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        if self.open_menu.is_some() {
            self.history_open = false;
        }
        self.menu_scroll = 0;
        self.context_menu = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_menu.take().is_some() {
            self.menu_scroll = 0;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn apply_menu_option(
        &mut self,
        menu: LauncherMenu,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match menu {
            LauncherMenu::Time => {
                if let Some(filter) = LauncherTimeFilter::parse(value) {
                    self.filters.time = filter;
                }
            }
            LauncherMenu::Size => {
                if let Some(filter) = LauncherSizeFilter::parse(value) {
                    self.filters.size = filter;
                }
            }
            LauncherMenu::Location => {
                self.filters.location = value.to_owned();
            }
        }
        self.open_menu = None;
        self.menu_scroll = 0;
        window.focus(&self.focus_handle, cx);
        self.restart_file_search(true, window, cx);
    }

    fn handle_menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.open_menu else {
            return false;
        };
        if key == "escape" {
            self.close_menu(window, cx);
            return true;
        }
        let options = menu_options(menu, &self.filters);
        let count = options.len();
        if count == 0 {
            return false;
        }
        let current = menu_selected_index(&options);
        let index = match key {
            "up" => {
                if current == 0 {
                    count - 1
                } else {
                    current - 1
                }
            }
            "down" => (current + 1) % count,
            "home" => 0,
            "end" => count - 1,
            "enter" | "space" => current,
            _ => return false,
        };
        let value = options[index].value.clone();
        self.apply_menu_option(menu, &value, window, cx);
        true
    }

    fn activate_selected_location_or_everything(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.query_state.list().selected_row().cloned() {
            let path = row.path.trim();
            if !path.is_empty()
                && !is_url_path(path)
                && !matches!(row.action.as_str(), LOCAL_CALC_ACTION | LOCAL_WEB_ACTION)
            {
                self.request_launcher_action(
                    row_action_params("openLocation", &row),
                    Some("已打开所在位置"),
                    cx,
                );
                return;
            }
        }
        self.activate_everything(cx);
    }

    fn sync_preview_selection(&mut self, cx: &mut Context<Self>) {
        if !self.preview_visible {
            return;
        }
        let Some(row) = self.query_state.list().selected_row().cloned() else {
            self.preview.set_idle();
            return;
        };
        let path = row.path.trim();
        if !is_file_like_row(&row) || path.is_empty() || is_url_path(path) {
            self.preview.set_idle();
            return;
        }
        if self.preview.path() == path {
            return;
        }
        self.start_preview_request(path.to_owned(), 1, cx);
    }

    fn start_preview_request(&mut self, path: String, page: u32, cx: &mut Context<Self>) {
        let Some(request) = self.preview.begin(&path, page) else {
            cx.notify();
            return;
        };
        self.send_preview_request(request, cx);
        cx.notify();
    }

    fn send_preview_request(&mut self, request: preview::PreviewRequest, cx: &mut Context<Self>) {
        let bridge = self.bridge.clone();
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let params =
                preview::preview_params(&request.path, request.page, PREVIEW_DEFAULT_MAX_CHARS);
            let result = match bridge.request("preview.get", params) {
                Ok((_, receiver)) => match receiver.recv().await {
                    Ok(response) => preview::parse_preview_response(&response),
                    Err(_) => Err("与预览服务的连接已断开，请重试".to_owned()),
                },
                Err(_) => Err("无法连接预览服务，请重试".to_owned()),
            };
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if !view.visible || !view.preview_visible {
                    return;
                }
                if view
                    .preview
                    .apply(request.generation, &request.path, request.page, result)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn retry_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.preview.retry() {
            self.send_preview_request(request, cx);
            cx.notify();
        }
    }

    fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview_visible = !self.preview_visible;
        self.preview_anim_generation = self.preview_anim_generation.wrapping_add(1);
        self.open_menu = None;
        self.context_menu = None;
        if self.preview_visible {
            self.sync_preview_selection(cx);
        } else {
            self.preview.reset_view();
        }
        self.sync_window_height(window, cx);
        cx.notify();
    }

    fn change_preview_page(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(request) = self.preview.change_page(delta) {
            self.send_preview_request(request, cx);
        }
        cx.notify();
    }

    fn select_preview_toc(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.preview.select_toc(index) {
            let target = preview::toc_scroll_offset(line, 20.0);
            let max = self.preview_scroll_limit();
            self.preview.set_scroll(target, max);
            cx.notify();
        }
    }

    fn preview_viewport_height(&self) -> f32 {
        let rows = if self.query_status.is_error() {
            0
        } else {
            self.query_state.list().rows().len()
        };
        let density = effective_density();
        let rows_height = list_viewport_height_for(density, rows, self.view_mode);
        let content = (sortbar_height_for(density) + rows_height)
            .max(density_space(density, LAUNCHER_PREVIEW_MIN_HEIGHT));
        (content - LAUNCHER_PREVIEW_HEADER_HEIGHT).max(80.0)
    }

    fn preview_body_height(&self) -> f32 {
        (self.preview_viewport_height() - 16.0).max(60.0)
    }

    fn preview_scroll_limit(&self) -> f32 {
        let viewport = self.preview_body_height();
        let Some(response) = self.preview.response() else {
            return 0.0;
        };
        match preview::PreviewKind::parse(&response.kind) {
            preview::PreviewKind::Text => {
                let lines =
                    preview::split_text_lines(&response.text, preview::PREVIEW_MAX_TEXT_LINES);
                (lines.len() as f32 * preview::PREVIEW_LINE_HEIGHT - viewport).max(0.0)
            }
            preview::PreviewKind::Markdown => {
                let blocks = preview::parse_markdown_blocks(&response.markdown);
                (preview::markdown_blocks_height(&blocks) - viewport).max(0.0)
            }
            preview::PreviewKind::Archive => {
                let entries = response
                    .archive
                    .as_ref()
                    .map(|archive| archive.entries.len())
                    .unwrap_or(0);
                (90.0 + entries as f32 * 24.0 - viewport).max(0.0)
            }
            preview::PreviewKind::Office => {
                if response.pdf.is_some() {
                    return 0.0;
                }
                if let Some(table) = response.table.as_ref() {
                    (64.0 + table.rows.len() as f32 * 24.0 - viewport).max(0.0)
                } else if !response.text.is_empty() {
                    let lines =
                        preview::split_text_lines(&response.text, preview::PREVIEW_MAX_TEXT_LINES);
                    (lines.len() as f32 * preview::PREVIEW_LINE_HEIGHT - viewport).max(0.0)
                } else {
                    0.0
                }
            }
            preview::PreviewKind::Audio | preview::PreviewKind::Video => {
                let frames = response
                    .media
                    .as_ref()
                    .map(|media| media.frame_paths.len().min(PREVIEW_MAX_FRAMES))
                    .unwrap_or(0);
                (120.0 + frames as f32 * 170.0 - viewport).max(0.0)
            }
            _ => 0.0,
        }
    }

    fn scroll_preview(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let lines = -match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y / px(preview::PREVIEW_LINE_HEIGHT),
        };
        let delta = lines * 48.0;
        let max = self.preview_scroll_limit();
        self.preview.scroll_by(delta, max);
        cx.notify();
    }

    fn handle_preview_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "up" | "down" => {
                let delta = if key == "down" { 1 } else { -1 };
                let has_toc = self.preview.kind() == preview::PreviewKind::Markdown
                    && !self.preview.toc().is_empty();
                if has_toc {
                    if let Some(line) = self.preview.move_toc(delta) {
                        let target = preview::toc_scroll_offset(line, 20.0);
                        let max = self.preview_scroll_limit();
                        self.preview.set_scroll(target, max);
                    }
                } else {
                    let max = self.preview_scroll_limit();
                    self.preview.scroll_by(delta as f32 * 60.0, max);
                }
                cx.notify();
                true
            }
            "pageup" | "pagedown" => {
                if self.preview.pdf_page_count() > 0 {
                    let delta = if key == "pagedown" { 1 } else { -1 };
                    self.change_preview_page(delta, cx);
                    return true;
                }
                let page = self.preview_body_height() * 0.8;
                let max = self.preview_scroll_limit();
                let delta = if key == "pagedown" { page } else { -page };
                self.preview.scroll_by(delta, max);
                cx.notify();
                true
            }
            _ => false,
        }
    }

    fn toggle_pin_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.query_status.is_error() {
            return;
        }
        let Some(row) = self.query_state.list().rows().get(index).cloned() else {
            return;
        };
        if matches!(row.action.as_str(), LOCAL_CALC_ACTION | LOCAL_WEB_ACTION) {
            self.set_notice("该结果不支持固定", true, cx);
            return;
        }
        let pinned = !row.pinned;
        let generation = self.request_generation;
        let row_id = row.id.clone();
        let row_path = row.path.clone();
        let Ok((_, receiver)) = self
            .bridge
            .request("launcher.pin", pin_params(&row, pinned))
        else {
            self.set_notice("无法连接搜索服务，请重试", true, cx);
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let result = match receiver.recv().await {
                Ok(response) => parse_pin_response(&response),
                Err(_) => Err("与搜索服务的连接已断开，请重试".to_owned()),
            };
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if !view.visible || view.request_generation != generation {
                    return;
                }
                match result {
                    Ok(pinned) => {
                        let index = view
                            .query_state
                            .list()
                            .rows()
                            .iter()
                            .position(|candidate| {
                                (!row_id.is_empty() && candidate.id == row_id)
                                    || (!row_path.is_empty() && candidate.path == row_path)
                            })
                            .unwrap_or(index);
                        view.query_state.set_row_pinned(index, pinned);
                        view.set_notice(
                            if pinned {
                                "已固定到顶部"
                            } else {
                                "已取消固定"
                            },
                            false,
                            cx,
                        );
                    }
                    Err(message) => view.set_notice(message, true, cx),
                }
            });
        })
        .detach();
    }

    fn request_launcher_action(
        &mut self,
        params: Value,
        success_message: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if !self.visible {
            return;
        }
        let visibility_generation = self.visibility_generation;
        let Ok((_, receiver)) = self.bridge.request("launcher.action", params) else {
            self.set_notice("无法连接搜索服务，请重试", true, cx);
            return;
        };
        let window_handle = LAUNCHER_WINDOW.with(|slot| *slot.borrow());
        cx.spawn(async move |_, cx| {
            let result = match receiver.recv().await {
                Ok(response) => parse_action_response(&response),
                Err(_) => Err("与搜索服务的连接已断开，请重试".to_owned()),
            };
            let Some(window_handle) = window_handle else {
                return;
            };
            let _ = window_handle.update(cx, |view, _window, cx| {
                if !view.visible || view.visibility_generation != visibility_generation {
                    return;
                }
                match result {
                    Ok(message) => {
                        if let Some(message) =
                            message.or_else(|| success_message.map(str::to_owned))
                        {
                            view.set_notice(message, false, cx);
                        }
                    }
                    Err(message) => view.set_notice(message, true, cx),
                }
            });
        })
        .detach();
    }

    fn open_context_menu(
        &mut self,
        index: usize,
        pointer: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.query_status.is_error() {
            return;
        }
        let Some(row) = self.query_state.list().rows().get(index).cloned() else {
            return;
        };
        let actions = context_menu_actions(&row);
        if actions.is_empty() {
            return;
        }
        let item_count = actions.len();
        self.query_state.list_mut().select(index);
        self.notice = None;
        self.context_menu = Some(LauncherContextMenuState {
            row_index: index,
            row,
            actions,
            pointer,
            selected: 0,
        });
        let (normal_width, normal_height) = self.window_size_dip();
        let height = launcher_height_with_context_menu(normal_height, item_count, pointer.1);
        resize_launcher_window_keep_origin(window, normal_width, height, cx);
        cx.notify();
    }

    fn close_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            self.sync_window_height_keep_origin(window, cx);
            cx.notify();
        }
    }

    fn handle_context_menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((selected, action)) = self.context_menu.as_ref().and_then(|menu| {
            context_menu_key_action(key, menu.selected, menu.actions.len())
                .map(|action| (menu.selected, action))
        }) else {
            return;
        };
        match action {
            ContextMenuKeyAction::Move(index) => {
                if let Some(menu) = self.context_menu.as_mut() {
                    menu.selected = index;
                }
                cx.notify();
            }
            ContextMenuKeyAction::Activate => {
                self.activate_context_menu_index(selected, window, cx)
            }
            ContextMenuKeyAction::Close => self.close_context_menu(window, cx),
        }
    }

    fn activate_context_menu_index(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.context_menu.as_mut() {
            if index < menu.actions.len() {
                menu.selected = index;
            }
        }
        self.activate_context_menu_selected(window, cx);
    }

    fn activate_context_menu_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        self.sync_window_height_keep_origin(window, cx);
        let Some(action) = menu.actions.get(menu.selected).copied() else {
            return;
        };
        self.perform_context_menu_action(action, &menu.row, menu.row_index, cx);
        cx.notify();
    }

    fn perform_context_menu_action(
        &mut self,
        action: LauncherContextMenuAction,
        row: &LauncherRow,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        match action {
            LauncherContextMenuAction::Open => self.activate_index(row_index, cx),
            LauncherContextMenuAction::RunAsAdmin => self.request_launcher_action(
                row_action_params("runAsAdmin", row),
                Some("已请求以管理员身份运行"),
                cx,
            ),
            LauncherContextMenuAction::OpenLocation => self.request_launcher_action(
                row_action_params("openLocation", row),
                Some("已打开所在位置"),
                cx,
            ),
            LauncherContextMenuAction::CopyPath => {
                self.copy_path(row, cx);
            }
            LauncherContextMenuAction::CopyName => {
                let name = if row.title.trim().is_empty() {
                    row.id.as_str()
                } else {
                    row.title.as_str()
                };
                if name.trim().is_empty() {
                    self.set_notice("该结果没有可复制的名称", true, cx);
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(name.to_owned()));
                    self.set_notice("已复制名称", false, cx);
                }
            }
            LauncherContextMenuAction::TogglePin => self.toggle_pin_index(row_index, cx),
            LauncherContextMenuAction::Properties => {
                self.request_launcher_action(row_action_params("properties", row), None, cx)
            }
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        if self.history_open {
            let density = effective_density();
            let item_height = density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT);
            let visible = history_menu_metrics(density, self.history.len()).2;
            let max_scroll = self.history.len().saturating_sub(visible);
            let steps = match event.delta {
                ScrollDelta::Lines(lines) => lines.y.round() as isize,
                ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) / item_height).round() as isize,
            };
            let next =
                (self.history_scroll as isize - steps).clamp(0, max_scroll as isize) as usize;
            if next != self.history_scroll {
                self.history_scroll = next;
                cx.notify();
            }
            return;
        }
        if let Some(menu) = self.open_menu {
            let options = menu_options(menu, &self.filters);
            let density = effective_density();
            let item_height = density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT);
            let padding = density_space(density, LAUNCHER_MENU_PADDING);
            let visible =
                (((menu_height_for(density, options.len()) - padding * 2.0) / item_height).floor()
                    as usize)
                    .max(1);
            let max_scroll = options.len().saturating_sub(visible);
            let steps = match event.delta {
                ScrollDelta::Lines(lines) => lines.y.round() as isize,
                ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) / item_height).round() as isize,
            };
            let next = (self.menu_scroll as isize - steps).clamp(0, max_scroll as isize) as usize;
            if next != self.menu_scroll {
                self.menu_scroll = next;
                cx.notify();
            }
            return;
        }
        // GPUI reports positive deltas when the wheel is rolled up. This list
        // uses positive step counts for moving toward later rows, so flip it.
        let lines = -match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y / px(row_height()),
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
        self.align_grid_scroll();
        self.sync_preview_selection(cx);
        cx.notify();
    }

    fn list_geometry(&self) -> (f32, f32) {
        let rows = if self.query_status.is_error() {
            0
        } else {
            self.query_state.list().rows().len()
        };
        let density = effective_density();
        let list_top = query_height()
            + if self.is_wide_layout() {
                toolbar_height_for(density) + sortbar_height_for(density)
            } else {
                0.0
            };
        let list_height = match self.view_mode {
            LauncherViewMode::List => {
                visible_rows_for(rows.max(1), LauncherViewMode::List) as f32 * row_height()
            }
            LauncherViewMode::Grid => {
                let grid_rows = grid_view_rows(rows.max(1));
                grid_rows as f32 * grid_card_height_for(density)
                    + grid_rows.saturating_sub(1) as f32 * grid_gap_for(density)
                    + LAUNCHER_GRID_TOP_PADDING
            }
        };
        (list_top, list_height)
    }

    fn scrollbar_geometry(&self) -> Option<ScrollbarGeometry> {
        let total = self.query_state.list().rows().len();
        let offset = self.query_state.list().scroll_offset();
        match self.view_mode {
            LauncherViewMode::List => launcher_scrollbar_for(effective_density(), offset, total),
            LauncherViewMode::Grid => grid_scrollbar(effective_density(), offset, total),
        }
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
        self.update_scrollbar_drag(position.1, list_top, cx);
        cx.notify();
        true
    }

    fn update_scrollbar_drag(&mut self, pointer_y: f32, list_top: f32, cx: &mut Context<Self>) {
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
        let total = self.query_state.list().rows().len();
        let selection = match self.view_mode {
            LauncherViewMode::List => scrollbar_selection(offset).min(total.saturating_sub(1)),
            LauncherViewMode::Grid => {
                let density = effective_density();
                let pitch = grid_card_height_for(density) + grid_gap_for(density);
                let row = (offset / pitch).round().max(0.0) as usize;
                (row * LAUNCHER_GRID_COLUMNS).min(total.saturating_sub(1))
            }
        };
        self.query_state.list_mut().select(selection);
        self.sync_preview_selection(cx);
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
        self.history_cycle.reset();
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
        self.history_cycle.reset();
        self.start_query(window, cx);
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
                    self.start_query(window, cx);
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
                    self.start_query(window, cx);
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
                        self.start_query(window, cx);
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
        self.start_query(window, cx);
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
            self.start_query(window, cx);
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

impl Launcher {
    fn list_pane_width(&self, window_width: f32) -> f32 {
        if self.preview_visible {
            (window_width - LAUNCHER_PREVIEW_WIDTH).max(240.0)
        } else {
            window_width
        }
    }

    fn file_search_status_line(
        &self,
        pal: &crate::theme::Palette,
    ) -> (String, crate::theme::ColorToken) {
        match &self.file_search.status {
            LauncherFileSearchStatus::Idle => (
                format!("{} 项", self.query_state.list().rows().len()),
                pal.muted,
            ),
            LauncherFileSearchStatus::Loading => ("正在搜索文件…".to_owned(), pal.muted),
            LauncherFileSearchStatus::Starting => ("文件搜索服务启动中…".to_owned(), pal.warning),
            LauncherFileSearchStatus::Error(message) => {
                (format!("文件搜索失败：{message}"), pal.danger_text)
            }
            LauncherFileSearchStatus::Ready => {
                let mut text = format!("{} 个文件", self.file_result_count());
                if self.file_search.elapsed_ms > 0 {
                    text.push_str(&format!(" · {} ms", self.file_search.elapsed_ms));
                }
                if self.file_search.has_more {
                    text.push_str(" · 还有更多");
                }
                (text, pal.muted)
            }
        }
    }

    fn render_search_bar(&self, pal: &crate::theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let selected_tab = self.tab;
        div()
            .h(px(query_height()))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(sp(20.0)))
            .gap(px(sp(geometry::SPACE_MD)))
            .border_b_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.field.to_rgb_u32()))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&view.focus_handle, cx);
                    if let Some(index_utf16) =
                        view.character_index_for_point(event.position, window, cx)
                    {
                        let index = utf16_to_utf8_offset(view.query_state.query(), index_utf16);
                        if event.click_count >= 2 {
                            if let Some(range) = word_range_at(view.query_state.query(), index) {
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
                rgb(pal.muted.to_rgb_u32()).into(),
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
            )
            .child({
                let active = self.history_open;
                let button = div()
                    .id("launcher-history-toggle")
                    .h(px(sp(24.0)))
                    .w(px(sp(28.0)))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(if active {
                        rgba(pal.accent.with_alpha(0x66))
                    } else {
                        rgb(pal.hairline.to_rgb_u32())
                    })
                    .bg(if active {
                        rgb(pal.accent_soft.to_rgb_u32())
                    } else {
                        rgb(pal.field.to_rgb_u32())
                    })
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|view, _, window, cx| {
                        cx.stop_propagation();
                        view.toggle_history_menu(window, cx);
                    }))
                    .child(ui_kit::icon(
                        icons::HISTORY,
                        15.0,
                        rgb(if active { pal.accent_text } else { pal.muted }.to_rgb_u32()).into(),
                    ));
                if active {
                    button
                } else {
                    button.hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                }
            })
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(sp(4.0)))
                    .children(
                        LauncherTab::CHIPS
                            .into_iter()
                            .enumerate()
                            .map(|(index, tab)| {
                                let selected = selected_tab == tab;
                                let chip = div()
                                    .id(ElementId::named_usize("launcher-chip", index))
                                    .h(px(sp(24.0)))
                                    .px(px(sp(8.0)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(if selected {
                                        rgba(pal.accent.with_alpha(0x66))
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .bg(if selected {
                                        rgb(pal.chip_on.to_rgb_u32())
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .text_size(px(12.0))
                                    .line_height(px(16.0))
                                    .text_color(rgb(if selected {
                                        pal.chip_on_text
                                    } else {
                                        pal.muted
                                    }
                                    .to_rgb_u32()))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        cx.stop_propagation();
                                        view.set_tab(tab, window, cx);
                                    }));
                                let chip = if selected {
                                    chip
                                } else {
                                    chip.hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                                };
                                chip.child(tab.label())
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_toolbar(&self, pal: &crate::theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let kind = self.filters.kind;
        let density = effective_density();
        let mut bar = div()
            .h(px(toolbar_height_for(density)))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(sp(16.0)))
            .gap(px(sp(4.0)))
            .border_b_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.bg.to_rgb_u32()));

        bar = bar.child(
            div().flex().items_center().gap(px(sp(3.0))).children(
                LauncherFileKind::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let selected = kind == option;
                        let chip = div()
                            .id(ElementId::named_usize("launcher-kind-chip", index))
                            .h(px(sp(24.0)))
                            .px(px(sp(7.0)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(if selected {
                                rgba(pal.accent.with_alpha(0x55))
                            } else {
                                rgba(0x00000000)
                            })
                            .bg(if selected {
                                rgb(pal.accent_soft.to_rgb_u32())
                            } else {
                                rgba(0x00000000)
                            })
                            .text_size(px(11.5))
                            .line_height(px(16.0))
                            .text_color(rgb(
                                if selected { pal.accent_text } else { pal.muted }.to_rgb_u32()
                            ))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                view.set_kind_filter(option, window, cx);
                            }));
                        let chip = if selected {
                            chip
                        } else {
                            chip.hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                        };
                        chip.child(option.label())
                    }),
            ),
        );
        bar = bar.child(div().flex_1());

        for (index, menu, title, value, active) in [
            (
                0usize,
                LauncherMenu::Time,
                "时间",
                self.filters.time.label().to_owned(),
                self.filters.time != LauncherTimeFilter::Any,
            ),
            (
                1,
                LauncherMenu::Size,
                "大小",
                self.filters.size.label().to_owned(),
                self.filters.size != LauncherSizeFilter::Any,
            ),
            (
                2,
                LauncherMenu::Location,
                "位置",
                location_label(&self.filters),
                !self.filters.location.trim().is_empty(),
            ),
        ] {
            let open = self.open_menu == Some(menu);
            let button = div()
                .id(ElementId::named_usize("launcher-filter-menu", index))
                .h(px(sp(24.0)))
                .px(px(sp(7.0)))
                .flex()
                .items_center()
                .gap(px(sp(3.0)))
                .rounded(px(6.0))
                .border_1()
                .border_color(if open || active {
                    rgba(pal.accent.with_alpha(0x55))
                } else {
                    rgb(pal.hairline.to_rgb_u32())
                })
                .bg(if open {
                    rgb(pal.selected.to_rgb_u32())
                } else if active {
                    rgb(pal.accent_soft.to_rgb_u32())
                } else {
                    rgb(pal.field.to_rgb_u32())
                })
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(rgb(
                    if active { pal.accent_text } else { pal.muted }.to_rgb_u32()
                ))
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |view, _, window, cx| {
                    cx.stop_propagation();
                    view.open_launcher_menu(menu, window, cx);
                }))
                .child(format!("{title}：{value}"))
                .child(ui_kit::icon(
                    if open {
                        icons::CHEVRON_UP
                    } else {
                        icons::CHEVRON_DOWN
                    },
                    9.0,
                    rgb(pal.muted.to_rgb_u32()).into(),
                ));
            bar = bar.child(button.hover(|style| style.bg(rgb(pal.hover.to_rgb_u32()))));
        }

        let view_label = self.view_mode.label();
        let view_button = div()
            .id("launcher-view-toggle")
            .h(px(sp(24.0)))
            .px(px(sp(8.0)))
            .flex()
            .items_center()
            .gap(px(sp(3.0)))
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.field.to_rgb_u32()))
            .text_size(px(11.5))
            .line_height(px(16.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(|view, _, window, cx| {
                cx.stop_propagation();
                view.toggle_view_mode(window, cx);
            }))
            .child(format!("视图：{view_label}"))
            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())));
        bar = bar.child(view_button);

        let preview_button = div()
            .id("launcher-preview-toggle")
            .h(px(sp(24.0)))
            .px(px(sp(8.0)))
            .flex()
            .items_center()
            .gap(px(sp(3.0)))
            .rounded(px(6.0))
            .border_1()
            .border_color(if self.preview_visible {
                rgba(pal.accent.with_alpha(0x66))
            } else {
                rgb(pal.hairline.to_rgb_u32())
            })
            .bg(if self.preview_visible {
                rgb(pal.accent_soft.to_rgb_u32())
            } else {
                rgb(pal.field.to_rgb_u32())
            })
            .text_size(px(11.5))
            .line_height(px(16.0))
            .text_color(rgb(if self.preview_visible {
                pal.accent_text
            } else {
                pal.muted
            }
            .to_rgb_u32()))
            .cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(|view, _, window, cx| {
                cx.stop_propagation();
                view.toggle_preview(window, cx);
            }))
            .child("预览 Alt+P")
            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())));
        bar.child(preview_button).into_any_element()
    }

    fn render_sortbar(&self, pal: &crate::theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let density = effective_density();
        let (status_text, status_color) = self.file_search_status_line(pal);
        let mut bar = div()
            .h(px(sortbar_height_for(density)))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(sp(16.0)))
            .gap(px(sp(3.0)))
            .border_b_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.bg.to_rgb_u32()));
        for (index, sort) in LauncherSort::ALL.into_iter().enumerate() {
            let active = self.sort == sort;
            let arrow = if active {
                if self.sort_dir == LauncherSortDir::Asc {
                    " ↑"
                } else {
                    " ↓"
                }
            } else {
                ""
            };
            let button = div()
                .id(ElementId::named_usize("launcher-sort", index))
                .h(px(sp(22.0)))
                .px(px(sp(7.0)))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .bg(if active {
                    rgb(pal.selected.to_rgb_u32())
                } else {
                    rgba(0x00000000)
                })
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_color(rgb(if active { pal.text } else { pal.muted }.to_rgb_u32()))
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |view, _, window, cx| {
                    cx.stop_propagation();
                    view.set_sort(sort, window, cx);
                }));
            let button = if active {
                button
            } else {
                button.hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
            };
            bar = bar.child(button.child(format!("{}{}", sort.label(), arrow)));
        }
        bar = bar.child(div().flex_1());
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .gap(px(sp(5.0)))
                .when(self.file_search.status.is_loading(), |row| {
                    row.child(ui_kit::spinner(12.0))
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .text_color(rgb(status_color.to_rgb_u32()))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(status_text),
                ),
        );
        bar.into_any_element()
    }

    fn render_loading_state(&self, message: &str, pal: &crate::theme::Palette) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(sp(geometry::SPACE_MD)))
            .text_size(px(typography::LAUNCHER_EMPTY_SIZE))
            .line_height(px(typography::LAUNCHER_EMPTY_LINE))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child(ui_kit::spinner(22.0))
            .child(message.to_owned())
            .into_any_element()
    }

    fn render_error_state(
        &self,
        message: &str,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .px(px(sp(geometry::SPACE_LG)))
            .py(px(sp(geometry::SPACE_XS)))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(480.0))
                    .px(px(sp(geometry::SPACE_LG)))
                    .py(px(sp(geometry::SPACE_SM)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(sp(geometry::SPACE_MD)))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.card.to_rgb_u32()))
                    .child(ui_kit::icon(
                        icons::WARNING,
                        22.0,
                        rgb(pal.warning.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                            .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(message.to_owned()),
                    )
                    .child(
                        div()
                            .id("launcher-query-retry")
                            .h(px(sp(32.0)))
                            .px(px(sp(geometry::SPACE_LG)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .bg(rgb(pal.accent_soft.to_rgb_u32()))
                            .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                            .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                            .text_color(rgb(pal.accent_text.to_rgb_u32()))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(rgba(pal.accent.with_alpha(0x33))))
                            .on_click(cx.listener(|view, _, window, cx| {
                                window.focus(&view.focus_handle, cx);
                                view.start_query(window, cx);
                                view.sync_window_height(window, cx);
                            }))
                            .child("重试"),
                    ),
            )
            .into_any_element()
    }

    fn render_empty_state(&self, pal: &crate::theme::Palette) -> AnyElement {
        let hint = self
            .query_state
            .empty_hint()
            .unwrap_or(LauncherEmptyHint::RecentApps);
        let message = match hint {
            LauncherEmptyHint::RecentApps => "暂无最近打开，输入以搜索",
            LauncherEmptyHint::TypeFileOrPath => "输入文件名、路径或关键词搜索文件",
            LauncherEmptyHint::SearchEverything => "输入关键词以搜索文件",
            LauncherEmptyHint::EverythingUnavailable => "文件搜索服务不可用",
            LauncherEmptyHint::NoMatches => "没有匹配的结果",
        };
        div()
            .flex_1()
            .px(px(sp(geometry::SPACE_XL)))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(sp(geometry::SPACE_MD)))
            .text_size(px(typography::LAUNCHER_EMPTY_SIZE))
            .line_height(px(typography::LAUNCHER_EMPTY_LINE))
            .text_center()
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child(ui_kit::icon(
                empty_state_glyph(hint),
                30.0,
                rgb(pal.muted.to_rgb_u32()).into(),
            ))
            .child(message)
            .into_any_element()
    }

    fn render_results(
        &self,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
        window_width: f32,
    ) -> AnyElement {
        if let LauncherQueryStatus::Error(error) = self.query_status {
            return self.render_error_state(error.message(), pal, cx);
        }
        let rows = self.query_state.list().rows();
        if rows.is_empty() {
            match &self.file_search.status {
                LauncherFileSearchStatus::Loading => {
                    return self.render_loading_state("正在搜索…", pal);
                }
                LauncherFileSearchStatus::Starting => {
                    let status = self.file_search.status_text.trim();
                    let message = if status.is_empty() {
                        "文件搜索服务启动中…".to_owned()
                    } else {
                        format!("文件搜索服务启动中…（{status}）")
                    };
                    return self.render_loading_state(&message, pal);
                }
                LauncherFileSearchStatus::Error(message) => {
                    return self.render_error_state(message, pal, cx);
                }
                _ => {}
            }
            if self.query_status == LauncherQueryStatus::Loading {
                return self.render_loading_state("正在搜索…", pal);
            }
            return self.render_empty_state(pal);
        }

        let total = rows.len();
        let scroll_offset = self.query_state.list().scroll_offset();
        let selected = self.query_state.list().selected();
        let results_generation = self.results_generation;
        let density = effective_density();
        let list_height = self.list_geometry().1;
        let view_mode = self.view_mode;

        let (start, end) = match view_mode {
            LauncherViewMode::List => {
                let visible = self.query_state.list().visible_rows();
                (scroll_offset, (scroll_offset + visible).min(total))
            }
            LauncherViewMode::Grid => {
                let first_row = scroll_offset / LAUNCHER_GRID_COLUMNS;
                let start = first_row * LAUNCHER_GRID_COLUMNS;
                (start, (start + visible_row_capacity(view_mode)).min(total))
            }
        };
        let visible_rows = rows.get(start..end).unwrap_or(&[]);

        let mut container = div()
            .id("launcher-results")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                    let pane_width = view.list_pane_width(f32::from(window.bounds().size.width));
                    if view.hover_allowed()
                        && view.begin_scrollbar_drag(
                            (f32::from(event.position.x), f32::from(event.position.y)),
                            pane_width,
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
                    view.update_scrollbar_drag(f32::from(event.position.y), list_top, cx);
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

        match view_mode {
            LauncherViewMode::List => {
                for (visible_index, row) in visible_rows.iter().enumerate() {
                    let absolute_index = start + visible_index;
                    let is_selected = selected == Some(absolute_index);
                    let row_element = self.render_list_row(
                        row,
                        absolute_index,
                        visible_index,
                        is_selected,
                        results_generation,
                        pal,
                        cx,
                    );
                    container = container.child(row_element);
                }
            }
            LauncherViewMode::Grid => {
                let pane_width = self.list_pane_width(window_width);
                let gap = grid_gap_for(density);
                let card_width =
                    ((pane_width - 24.0 - 3.0 * gap) / LAUNCHER_GRID_COLUMNS as f32).max(84.0);
                let grid = div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(gap))
                    .px(px(12.0))
                    .pt(px(LAUNCHER_GRID_TOP_PADDING))
                    .children(visible_rows.iter().enumerate().map(|(visible_index, row)| {
                        let absolute_index = start + visible_index;
                        let is_selected = selected == Some(absolute_index);
                        self.render_grid_card(
                            row,
                            absolute_index,
                            visible_index,
                            is_selected,
                            card_width,
                            results_generation,
                            pal,
                            cx,
                        )
                    }));
                container = container.child(grid);
            }
        }

        if let Some(geometry) = self.scrollbar_geometry() {
            container = container.child(ui_kit::render_scrollbar(
                "launcher-scrollbar",
                geometry,
                list_height,
                self.scrollbar_hovered || self.scrollbar_drag.is_some(),
            ));
        }
        container.into_any_element()
    }

    fn render_list_row(
        &self,
        row: &LauncherRow,
        absolute_index: usize,
        visible_index: usize,
        is_selected: bool,
        results_generation: u64,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.query_state.query().trim().to_owned();
        let file_like = is_file_like_row(row);
        let glyph = launcher_row_glyph(row);
        let subtitle = if file_like && !row.path.is_empty() {
            row.path.as_str()
        } else if row.subtitle.is_empty() {
            row.path.as_str()
        } else {
            row.subtitle.as_str()
        };
        let badge = if visible_index < 9 {
            (visible_index + 1).to_string()
        } else {
            String::new()
        };

        let mut row_element = div()
            .id(ElementId::named_usize("launcher-row", absolute_index))
            .h(px(row_height()))
            .mx(px(sp(geometry::SPACE_SM)))
            .flex()
            .items_center()
            .pl(px(sp(geometry::SPACE_MD)))
            .pr(px(sp(geometry::SPACE_MD)))
            .gap(px(sp(geometry::SPACE_MD)))
            .relative()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgba(0x00000000))
            .when(is_selected, |row| {
                row.bg(rgb(pal.launcher_selection_fill.to_rgb_u32()))
                    .border_color(rgba(pal.accent.with_alpha(0x66)))
            })
            .when(
                !is_selected && self.hovered_row == Some(absolute_index),
                |row| row.bg(rgb(pal.hover.to_rgb_u32())),
            )
            .cursor(CursorStyle::PointingHand)
            .on_mouse_move(cx.listener(move |view, _, _, cx| {
                if view.scrollbar_drag.is_none() && view.hover_allowed() {
                    let changed = view.query_state.list().selected() != Some(absolute_index);
                    if changed {
                        view.query_state.list_mut().select(absolute_index);
                        view.sync_preview_selection(cx);
                    }
                    if view.hovered_row != Some(absolute_index) {
                        view.hovered_row = Some(absolute_index);
                        cx.notify();
                    }
                }
            }))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.query_state.list_mut().select(absolute_index);
                view.sync_preview_selection(cx);
                view.activate_index(absolute_index, cx);
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&view.focus_handle, cx);
                    view.open_context_menu(
                        absolute_index,
                        (f32::from(event.position.x), f32::from(event.position.y)),
                        window,
                        cx,
                    );
                }),
            );
        if is_selected {
            row_element = row_element.child(ui_kit::animate_selection_bar(
                ui_kit::generated_id("launcher-selection-bar", results_generation, absolute_index),
                8.0,
                10.0,
                div()
                    .absolute()
                    .left_0()
                    .top(px(sp(8.0)))
                    .bottom(px(sp(8.0)))
                    .w(px(3.0))
                    .rounded_full()
                    .bg(rgb(pal.accent.to_rgb_u32())),
            ));
        }
        row_element = row_element.child(
            div()
                .size(px(sp(36.0)))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(rgb(pal.tile.to_rgb_u32()))
                .border_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .child(launcher_icon(&row.icon_path, glyph)),
        );

        let title_color = pal.text;
        let secondary_color = if is_selected { pal.text } else { pal.muted };
        let mut column = div().flex_1().min_w_0().flex().flex_col().gap(px(sp(2.0)));

        let title_ranges = highlight_ranges(&row.title, &query);
        let mut title_row = div().w_full().flex().items_center().gap(px(sp(6.0))).child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(if file_like {
                    14.0
                } else {
                    typography::LAUNCHER_TITLE_SIZE
                }))
                .line_height(px(if file_like {
                    18.0
                } else {
                    typography::LAUNCHER_TITLE_LINE
                }))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .text_color(rgb(title_color.to_rgb_u32()))
                .child(highlighted_text(row.title.clone(), title_ranges, pal)),
        );
        if row.pinned {
            title_row = title_row.child(
                div()
                    .flex_shrink_0()
                    .h(px(sp(18.0)))
                    .px(px(sp(6.0)))
                    .flex()
                    .items_center()
                    .gap(px(sp(3.0)))
                    .rounded(px(5.0))
                    .bg(rgb(pal.accent_soft.to_rgb_u32()))
                    .border_1()
                    .border_color(rgba(pal.accent.with_alpha(0x55)))
                    .child(ui_kit::icon(
                        icons::PIN,
                        10.0,
                        rgb(pal.accent_text.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.accent_text.to_rgb_u32()))
                            .child("已固定"),
                    ),
            );
        }
        column = column.child(title_row);

        let path_ranges = highlight_ranges(subtitle, &query);
        column = column.child(
            div()
                .w_full()
                .text_size(px(if file_like {
                    11.5
                } else {
                    typography::LAUNCHER_SUBTITLE_SIZE
                }))
                .line_height(px(if file_like {
                    15.0
                } else {
                    typography::LAUNCHER_SUBTITLE_LINE
                }))
                .text_color(rgb(secondary_color.to_rgb_u32()))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(highlighted_text(subtitle.to_owned(), path_ranges, pal)),
        );

        if let Some(snippet) = row.snippets.first() {
            let mut ranges = snippet_highlight_ranges(snippet);
            if ranges.is_empty() {
                ranges = highlight_ranges(&snippet.line_content, &query);
            }
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(sp(4.0)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.0))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.subtle.to_rgb_u32()))
                            .child(format!("L{}", snippet.line_number)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(rgb(secondary_color.to_rgb_u32()))
                            .child(highlighted_text(snippet.line_content.clone(), ranges, pal)),
                    )
                    .when(row.snippets.len() > 1, |line| {
                        line.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(rgb(pal.subtle.to_rgb_u32()))
                                .child(format!("+{}", row.snippets.len() - 1)),
                        )
                    }),
            );
        } else if file_like && row.content_match {
            column = column.child(
                div()
                    .w_full()
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(rgb(pal.accent_text.to_rgb_u32()))
                    .child("全文命中"),
            );
        }
        row_element = row_element.child(column);

        if file_like {
            let size_label = if row.is_directory {
                "文件夹".to_owned()
            } else if row.size > 0 {
                format_file_size(row.size)
            } else {
                String::new()
            };
            let date_label = format_modified_date(row.modified_unix_ms);
            if !size_label.is_empty() || !date_label.is_empty() {
                row_element = row_element.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(sp(1.0)))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(rgb(secondary_color.to_rgb_u32()))
                                .child(size_label),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(rgb(secondary_color.to_rgb_u32()))
                                .child(date_label),
                        ),
                );
            }
        }
        if !badge.is_empty() {
            row_element = row_element.child(keycap(format!("Alt+{badge}"), is_selected));
        }
        let id = ui_kit::generated_id("launcher-row-enter", results_generation, absolute_index);
        ui_kit::animate_row_enter(id, visible_index, row_element)
    }

    fn render_grid_card(
        &self,
        row: &LauncherRow,
        absolute_index: usize,
        visible_index: usize,
        is_selected: bool,
        card_width: f32,
        results_generation: u64,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.query_state.query().trim().to_owned();
        let glyph = launcher_row_glyph(row);
        let visual: AnyElement = if let Some(icon) = launcher_icon_path(&row.icon_path) {
            img(icon)
                .size(px(64.0))
                .object_fit(ObjectFit::Contain)
                .with_loading(move || launcher_icon_placeholder(glyph))
                .with_fallback(move || launcher_icon_placeholder(glyph))
                .into_any_element()
        } else if effective_file_kind(row) == LauncherFileKind::Image
            && preview_image_path(&row.path).is_some()
        {
            let path = preview_image_path(&row.path).unwrap();
            img(path)
                .size(px(64.0))
                .object_fit(ObjectFit::Contain)
                .with_loading(move || launcher_icon_placeholder(glyph))
                .with_fallback(move || launcher_icon_placeholder(glyph))
                .into_any_element()
        } else {
            ui_kit::icon(glyph, 40.0, rgb(pal.muted.to_rgb_u32()).into())
        };
        let meta = if row.is_directory {
            "文件夹".to_owned()
        } else if row.size > 0 {
            format_file_size(row.size)
        } else {
            format_modified_date(row.modified_unix_ms)
        };
        let title_ranges = highlight_ranges(&row.title, &query);
        let secondary = if is_selected { pal.text } else { pal.muted };
        let card = div()
            .id(ElementId::named_usize("launcher-grid-card", absolute_index))
            .w(px(card_width))
            .h(px(grid_card_height_for(effective_density())))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(sp(3.0)))
            .p(px(sp(8.0)))
            .rounded(px(10.0))
            .border_1()
            .border_color(if is_selected {
                rgba(pal.accent.with_alpha(0x66))
            } else {
                rgba(0x00000000)
            })
            .when(is_selected, |card| {
                card.bg(rgb(pal.launcher_selection_fill.to_rgb_u32()))
            })
            .when(
                !is_selected && self.hovered_row == Some(absolute_index),
                |card| card.bg(rgb(pal.hover.to_rgb_u32())),
            )
            .cursor(CursorStyle::PointingHand)
            .on_mouse_move(cx.listener(move |view, _, _, cx| {
                if view.scrollbar_drag.is_none() && view.hover_allowed() {
                    let changed = view.query_state.list().selected() != Some(absolute_index);
                    if changed {
                        view.query_state.list_mut().select(absolute_index);
                        view.sync_preview_selection(cx);
                    }
                    if view.hovered_row != Some(absolute_index) {
                        view.hovered_row = Some(absolute_index);
                        cx.notify();
                    }
                }
            }))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.query_state.list_mut().select(absolute_index);
                view.sync_preview_selection(cx);
                view.activate_index(absolute_index, cx);
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&view.focus_handle, cx);
                    view.open_context_menu(
                        absolute_index,
                        (f32::from(event.position.x), f32::from(event.position.y)),
                        window,
                        cx,
                    );
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .bg(rgb(pal.tile.to_rgb_u32()))
                    .child(visual),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal.text.to_rgb_u32()))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(highlighted_text(row.title.clone(), title_ranges, pal)),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(rgb(secondary.to_rgb_u32()))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(meta),
            );
        let id = ui_kit::generated_id("launcher-card-enter", results_generation, absolute_index);
        ui_kit::animate_row_enter(id, visible_index, card)
    }

    fn render_launcher_menu(
        &self,
        menu: LauncherMenu,
        window_width: f32,
        window_height: f32,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = menu_options(menu, &self.filters);
        let density = effective_density();
        let item_height = density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT);
        let padding = density_space(density, LAUNCHER_MENU_PADDING);
        let height = menu_height_for(density, options.len());
        let x = sp(16.0).min(
            (window_width - LAUNCHER_MENU_WIDTH - LAUNCHER_MENU_MARGIN).max(LAUNCHER_MENU_MARGIN),
        );
        let mut y = query_height() + toolbar_height_for(density) + 4.0;
        if y + height > window_height - LAUNCHER_MENU_MARGIN {
            y = (window_height - height - LAUNCHER_MENU_MARGIN).max(LAUNCHER_MENU_MARGIN);
        }
        let visible = (((height - padding * 2.0) / item_height).floor() as usize).max(1);
        let range = menu_visible_range(options.len(), self.menu_scroll, visible);
        div()
            .id("launcher-filter-dropdown")
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(LAUNCHER_MENU_WIDTH))
            .h(px(height))
            .p(px(padding))
            .rounded(px(geometry::RADIUS_MEDIUM))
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(
                options[range.clone()]
                    .iter()
                    .enumerate()
                    .map(|(offset, option)| {
                        let index = range.start + offset;
                        let selected = option.selected;
                        let value = option.value.clone();
                        div()
                            .id(ElementId::named_usize("launcher-menu-option", index))
                            .h(px(item_height))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(sp(6.0)))
                            .px(px(sp(8.0)))
                            .rounded(px(5.0))
                            .when(selected, |item| item.bg(rgb(pal.selected.to_rgb_u32())))
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                view.apply_menu_option(menu, &value, window, cx);
                            }))
                            .child(div().w(px(14.0)).flex_shrink_0().child(if selected {
                                ui_kit::icon(
                                    icons::CHECK,
                                    11.0,
                                    rgb(pal.accent_text.to_rgb_u32()).into(),
                                )
                            } else {
                                div().into_any_element()
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(option.label.clone()),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_history_menu(
        &self,
        window_width: f32,
        window_height: f32,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let density = effective_density();
        let item_height = density_row_height(density, LAUNCHER_MENU_ITEM_HEIGHT);
        let padding = density_space(density, LAUNCHER_MENU_PADDING);
        let (height, list_height, visible) = history_menu_metrics(density, self.history.len());
        let width =
            LAUNCHER_HISTORY_MENU_WIDTH.min((window_width - LAUNCHER_MENU_MARGIN * 2.0).max(200.0));
        let x = (window_width - width - sp(16.0)).max(LAUNCHER_MENU_MARGIN);
        let mut y = query_height() + 4.0;
        if y + height > window_height - LAUNCHER_MENU_MARGIN {
            y = (window_height - height - LAUNCHER_MENU_MARGIN).max(LAUNCHER_MENU_MARGIN);
        }
        let mut menu = div()
            .id("launcher-history-dropdown")
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .p(px(padding))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(geometry::RADIUS_MEDIUM))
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if self.history.is_empty() {
            let (glyph, message, hint) = if self.history_loading {
                (icons::HISTORY, "正在加载搜索历史…", "请稍候")
            } else if let Some(error) = self.history_error.as_deref() {
                (icons::WARNING, error, "完成搜索后会自动记录")
            } else {
                (icons::HISTORY, "暂无搜索历史", "完成搜索后会自动记录")
            };
            menu = menu.child(
                div()
                    .w_full()
                    .h(px(list_height))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(sp(4.0)))
                    .child(ui_kit::icon(
                        glyph,
                        18.0,
                        rgb(pal.muted.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(message.to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(hint),
                    ),
            );
            return menu.into_any_element();
        }

        let range = menu_visible_range(self.history.len(), self.history_scroll, visible);
        let list = div()
            .w_full()
            .h(px(list_height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .children(
                self.history[range.clone()]
                    .iter()
                    .enumerate()
                    .map(|(offset, item)| {
                        let index = range.start + offset;
                        let selected = index == self.history_selected;
                        let search = item.search.clone();
                        let count_label = item
                            .search_count
                            .filter(|count| *count > 1)
                            .map(|count| format!("{count} 次"))
                            .unwrap_or_default();
                        div()
                            .id(ElementId::named_usize("launcher-history-item", index))
                            .h(px(item_height))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(sp(6.0)))
                            .px(px(sp(8.0)))
                            .rounded(px(5.0))
                            .when(selected, |row| row.bg(rgb(pal.selected.to_rgb_u32())))
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                view.apply_history_query(&search, window, cx);
                            }))
                            .child(ui_kit::icon(
                                icons::HISTORY,
                                12.0,
                                rgb(pal.muted.to_rgb_u32()).into(),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(item.search.clone()),
                            )
                            .when(!count_label.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(10.0))
                                        .line_height(px(14.0))
                                        .text_color(rgb(pal.muted.to_rgb_u32()))
                                        .child(count_label.clone()),
                                )
                            })
                            .child(
                                div()
                                    .id(ElementId::named_usize("launcher-history-remove", index))
                                    .size(px(20.0))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|style| style.bg(rgb(pal.track.to_rgb_u32())))
                                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        cx.stop_propagation();
                                        view.remove_history_index(index, cx);
                                    }))
                                    .child(ui_kit::icon(
                                        icons::CLOSE,
                                        10.0,
                                        rgb(pal.muted.to_rgb_u32()).into(),
                                    )),
                            )
                    }),
            );
        menu = menu.child(list);

        let footer = div()
            .h(px(item_height))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(sp(8.0)))
            .border_t_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .text_size(px(10.5))
            .line_height(px(14.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child(format!("搜索历史 · {} 条", self.history.len()))
            .child(
                div()
                    .id("launcher-history-clear")
                    .h(px(sp(20.0)))
                    .px(px(sp(6.0)))
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .text_color(rgb(pal.danger_text.to_rgb_u32()))
                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                    .on_click(cx.listener(|view, _, _, cx| {
                        cx.stop_propagation();
                        view.clear_history(cx);
                    }))
                    .child("清空历史"),
            );
        menu = menu.child(footer);
        menu.into_any_element()
    }

    fn preview_title(&self) -> String {
        if let Some(response) = self.preview.response() {
            if !response.title.trim().is_empty() {
                return response.title.clone();
            }
        }
        if !self.preview.path().is_empty() {
            return Path::new(self.preview.path())
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(self.preview.path())
                .to_owned();
        }
        "预览".to_owned()
    }

    fn render_preview_pane(
        &self,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.preview_title();
        let kind_label = match self.preview.status() {
            preview::PreviewStatus::Idle => "预览",
            preview::PreviewStatus::Loading => "加载中",
            preview::PreviewStatus::Ready | preview::PreviewStatus::Unsupported => {
                self.preview.kind().label()
            }
            preview::PreviewStatus::Error(_) => "错误",
        };
        let close_listener = cx.listener(|view, _, window, cx| {
            cx.stop_propagation();
            view.toggle_preview(window, cx);
        });
        let pane = div()
            .id("launcher-preview-pane")
            .w(px(LAUNCHER_PREVIEW_WIDTH))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_l_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
            .bg(rgb(pal.bg.to_rgb_u32()))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                view.scroll_preview(event, cx);
            }))
            .child(
                div()
                    .h(px(LAUNCHER_PREVIEW_HEADER_HEIGHT))
                    .w_full()
                    .flex_shrink_0()
                    .px(px(LAUNCHER_PREVIEW_PADDING))
                    .flex()
                    .items_center()
                    .gap(px(sp(6.0)))
                    .border_b_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .child(ui_kit::icon(
                        icons::DOCUMENT,
                        14.0,
                        rgb(pal.muted.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .h(px(18.0))
                            .px(px(6.0))
                            .flex()
                            .items_center()
                            .rounded(px(4.0))
                            .bg(rgb(pal.chip_on.to_rgb_u32()))
                            .text_size(px(10.0))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.chip_on_text.to_rgb_u32()))
                            .child(kind_label),
                    )
                    .child(
                        div()
                            .id("launcher-preview-close")
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .on_click(close_listener)
                            .child(ui_kit::icon(
                                icons::CLOSE,
                                11.0,
                                rgb(pal.muted.to_rgb_u32()).into(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_preview_body(pal, cx)),
            );
        ui_kit::animate_show_slide_x(self.preview_anim_generation, pane)
    }

    fn render_preview_body(
        &self,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.preview.status().clone() {
            preview::PreviewStatus::Idle => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(sp(8.0)))
                .px(px(20.0))
                .text_center()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(rgb(pal.muted.to_rgb_u32()))
                .child(ui_kit::icon(
                    icons::DOCUMENT,
                    30.0,
                    rgb(pal.muted.to_rgb_u32()).into(),
                ))
                .child("选中文件以预览")
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(pal.subtle.to_rgb_u32()))
                        .child("Alt+P 或点击预览按钮可关闭"),
                )
                .into_any_element(),
            preview::PreviewStatus::Loading => div()
                .size_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(sp(8.0)))
                .text_size(px(12.0))
                .text_color(rgb(pal.muted.to_rgb_u32()))
                .child(ui_kit::spinner(18.0))
                .child("正在加载预览…")
                .into_any_element(),
            preview::PreviewStatus::Unsupported => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(sp(8.0)))
                .px(px(20.0))
                .text_center()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(rgb(pal.muted.to_rgb_u32()))
                .child(ui_kit::icon(
                    icons::INFO,
                    28.0,
                    rgb(pal.muted.to_rgb_u32()).into(),
                ))
                .child("暂不支持预览此文件")
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(pal.subtle.to_rgb_u32()))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(self.preview.path().to_owned()),
                )
                .into_any_element(),
            preview::PreviewStatus::Error(message) => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(sp(10.0)))
                .px(px(20.0))
                .text_center()
                .child(ui_kit::icon(
                    icons::WARNING,
                    26.0,
                    rgb(pal.warning.to_rgb_u32()).into(),
                ))
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(rgb(pal.text.to_rgb_u32()))
                        .child(message),
                )
                .child(
                    div()
                        .id("launcher-preview-retry")
                        .h(px(28.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .bg(rgb(pal.accent_soft.to_rgb_u32()))
                        .text_size(px(12.0))
                        .text_color(rgb(pal.accent_text.to_rgb_u32()))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(rgba(pal.accent.with_alpha(0x33))))
                        .on_click(cx.listener(|view, _, _, cx| {
                            cx.stop_propagation();
                            view.retry_preview(cx);
                        }))
                        .child("重试"),
                )
                .into_any_element(),
            preview::PreviewStatus::Ready => {
                let response = self.preview.response().cloned().unwrap_or_default();
                match preview::PreviewKind::parse(&response.kind) {
                    preview::PreviewKind::Image => self.render_preview_image(&response, pal),
                    preview::PreviewKind::Pdf => self.render_preview_pdf(&response, pal, cx),
                    preview::PreviewKind::Markdown => {
                        self.render_preview_markdown(&response, pal, cx)
                    }
                    preview::PreviewKind::Text => self.render_preview_text(&response.text, pal),
                    preview::PreviewKind::Archive => self.render_preview_archive(&response, pal),
                    preview::PreviewKind::Audio | preview::PreviewKind::Video => {
                        self.render_preview_media(&response, pal)
                    }
                    preview::PreviewKind::Office => self.render_preview_office(&response, pal, cx),
                    preview::PreviewKind::Unsupported => div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(rgb(pal.muted.to_rgb_u32()))
                        .child("暂不支持预览此文件")
                        .into_any_element(),
                }
            }
        }
    }

    fn render_preview_caption(&self, text: String, pal: &crate::theme::Palette) -> AnyElement {
        div()
            .flex_shrink_0()
            .px(px(LAUNCHER_PREVIEW_PADDING))
            .pb(px(8.0))
            .text_size(px(10.5))
            .line_height(px(14.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .child(text)
            .into_any_element()
    }

    fn render_preview_image(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
    ) -> AnyElement {
        let info = response.image.clone().unwrap_or_default();
        let path = self.preview.path().to_owned();
        let image_height = (self.preview_body_height() - 70.0).clamp(120.0, 420.0);
        let caption = if info.width > 0 && info.height > 0 {
            format!(
                "{} × {} · {}",
                info.width,
                info.height,
                format_file_size(response.size)
            )
        } else {
            format_file_size(response.size)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(LAUNCHER_PREVIEW_PADDING))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mx(px(LAUNCHER_PREVIEW_PADDING))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .bg(rgb(pal.tile.to_rgb_u32()))
                    .child(preview_image_element(&path, image_height, icons::IMAGE)),
            )
            .child(self.render_preview_caption(caption, pal))
            .into_any_element()
    }

    fn render_preview_pdf(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pdf = response.pdf.clone().unwrap_or_default();
        let count = pdf.page_count.max(1);
        let page = if pdf.page > 0 {
            pdf.page
        } else {
            self.preview.page()
        }
        .max(1)
        .min(count);
        let can_prev = self.preview.can_prev_page();
        let can_next = self.preview.can_next_page();
        let prev_listener = cx.listener(|view, _, _, cx| {
            cx.stop_propagation();
            view.change_preview_page(-1, cx);
        });
        let next_listener = cx.listener(|view, _, _, cx| {
            cx.stop_propagation();
            view.change_preview_page(1, cx);
        });
        let image_height = (self.preview_body_height() - 100.0).clamp(120.0, 420.0);
        let image = if pdf.rendered && !pdf.image_path.trim().is_empty() {
            preview_image_element(&pdf.image_path, image_height, icons::DOCUMENT)
        } else if !response.text.trim().is_empty() {
            self.render_preview_text(&response.text, pal)
        } else {
            div()
                .w_full()
                .h(px(image_height))
                .child(preview_image_placeholder(icons::DOCUMENT))
                .into_any_element()
        };
        let controls = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(LAUNCHER_PREVIEW_PADDING))
            .pt(px(8.0))
            .child(
                div()
                    .id("launcher-pdf-prev")
                    .h(px(24.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.field.to_rgb_u32()))
                    .text_size(px(11.0))
                    .text_color(rgb(
                        if can_prev { pal.text } else { pal.subtle }.to_rgb_u32()
                    ))
                    .when(can_prev, |button| {
                        button
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .on_click(prev_listener)
                    })
                    .child("上一页"),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(14.0))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child(format!("第 {page} / {count} 页")),
            )
            .child(
                div()
                    .id("launcher-pdf-next")
                    .h(px(24.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.field.to_rgb_u32()))
                    .text_size(px(11.0))
                    .text_color(rgb(
                        if can_next { pal.text } else { pal.subtle }.to_rgb_u32()
                    ))
                    .when(can_next, |button| {
                        button
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                            .on_click(next_listener)
                    })
                    .child("下一页"),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(controls)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mx(px(LAUNCHER_PREVIEW_PADDING))
                    .mt(px(8.0))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .bg(rgb(pal.tile.to_rgb_u32()))
                    .child(image),
            )
            .child(self.render_preview_caption(
                format!(
                    "{} × {} · {}",
                    pdf.width,
                    pdf.height,
                    format_file_size(response.size)
                ),
                pal,
            ))
            .into_any_element()
    }

    fn render_preview_text(&self, text: &str, pal: &crate::theme::Palette) -> AnyElement {
        let lines = preview::split_text_lines(text, preview::PREVIEW_MAX_TEXT_LINES);
        let query = self.query_state.query().trim().to_owned();
        let line_height = preview::PREVIEW_LINE_HEIGHT;
        let viewport_lines = (self.preview_body_height() / line_height).floor().max(1.0) as usize;
        let scroll = self.preview.scroll().max(0.0);
        let scroll_lines = (scroll / line_height).round().max(0.0) as usize;
        let remainder = (scroll - scroll_lines as f32 * line_height).clamp(0.0, line_height);
        let range = preview::visible_line_range(lines.len(), scroll_lines, viewport_lines);
        let mut column = div().flex().flex_col().w_full().px(px(10.0)).py(px(4.0));
        if lines.is_empty() {
            column = column.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child("（空文件）"),
            );
        }
        for index in range {
            let line = &lines[index];
            let ranges = highlight_ranges(line, &query);
            column = column.child(
                div()
                    .h(px(line_height))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(36.0))
                            .flex_shrink_0()
                            .text_size(px(10.0))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.subtle.to_rgb_u32()))
                            .child(format!("{}", index + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_size(px(12.0))
                            .line_height(px(line_height))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(highlighted_text(line.clone(), ranges, pal)),
                    ),
            );
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(div().relative().top(px(-remainder)).w_full().child(column))
            .into_any_element()
    }

    fn render_preview_markdown(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let blocks = preview::parse_markdown_blocks(&response.markdown);
        let toc = response.toc.clone();
        let query = self.query_state.query().trim().to_owned();
        let toc_index = self.preview.toc_index();
        let scroll = self.preview.scroll().max(0.0);
        let mut column = div().size_full().flex().flex_col().overflow_hidden();
        if !toc.is_empty() {
            let toc_start = if toc.len() > 5 {
                toc_index.saturating_sub(2).min(toc.len() - 5)
            } else {
                0
            };
            let toc_end = (toc_start + 5).min(toc.len());
            column =
                column.child(
                    div()
                        .flex_shrink_0()
                        .max_h(px(118.0))
                        .overflow_hidden()
                        .border_b_1()
                        .border_color(rgb(pal.hairline.to_rgb_u32()))
                        .px(px(8.0))
                        .py(px(5.0))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .children(toc[toc_start..toc_end].iter().enumerate().map(
                            |(offset, item)| {
                                let index = toc_start + offset;
                                let selected = index == toc_index;
                                let indent = item.level.saturating_sub(1).min(4) as f32 * 8.0;
                                div()
                                    .id(ElementId::named_usize("launcher-toc-item", index))
                                    .h(px(21.0))
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .px(px(5.0))
                                    .rounded(px(4.0))
                                    .when(selected, |el| el.bg(rgb(pal.selected.to_rgb_u32())))
                                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        cx.stop_propagation();
                                        view.select_preview_toc(index, cx);
                                    }))
                                    .child(div().w(px(indent)).flex_shrink_0())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .line_height(px(14.0))
                                            .text_color(rgb(if selected {
                                                pal.accent_text
                                            } else {
                                                pal.muted
                                            }
                                            .to_rgb_u32()))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(item.title.clone()),
                                    )
                            },
                        )),
                );
        }
        let body = div()
            .w_full()
            .px(px(LAUNCHER_PREVIEW_PADDING))
            .py(px(8.0))
            .flex()
            .flex_col()
            .children(
                blocks
                    .into_iter()
                    .enumerate()
                    .map(|(index, block)| render_markdown_block(index, block, &query, pal)),
            );
        column
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .overflow_hidden()
                    .child(div().relative().top(px(-scroll)).w_full().child(body)),
            )
            .into_any_element()
    }

    fn render_preview_archive(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
    ) -> AnyElement {
        let archive = response.archive.clone().unwrap_or_default();
        let line_height = 24.0_f32;
        let viewport_lines = (self.preview_body_height() / line_height).floor().max(1.0) as usize;
        let scroll = self.preview.scroll().max(0.0);
        let scroll_lines = (scroll / line_height).round().max(0.0) as usize;
        let remainder = (scroll - scroll_lines as f32 * line_height).clamp(0.0, line_height);
        let range =
            preview::visible_line_range(archive.entries.len(), scroll_lines, viewport_lines);
        let mut summary = format!(
            "{} · {} 个条目（{} 文件 / {} 文件夹） · 解压后 {}",
            if archive.format.is_empty() {
                "压缩包"
            } else {
                archive.format.as_str()
            },
            archive.total_entries,
            archive.total_files,
            archive.total_folders,
            format_file_size(archive.total_uncompressed_bytes)
        );
        if archive.truncated {
            summary.push_str(" · 仅显示部分");
        }
        let mut rows = div().flex().flex_col().w_full();
        for entry in &archive.entries[range] {
            let modified = entry
                .modified
                .as_str()
                .map(str::to_owned)
                .or_else(|| entry.modified.as_i64().map(format_modified_date))
                .unwrap_or_default();
            rows = rows.child(
                div()
                    .h(px(line_height))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .child(ui_kit::icon(
                        if entry.is_directory {
                            icons::FOLDER
                        } else {
                            icons::DOCUMENT
                        },
                        12.0,
                        rgb(pal.muted.to_rgb_u32()).into(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .line_height(px(15.0))
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(entry.path.clone()),
                    )
                    .when(entry.encrypted, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.0))
                                .text_color(rgb(pal.warning.to_rgb_u32()))
                                .child("加密"),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(format_file_size(entry.uncompressed_size)),
                    )
                    .when(!modified.is_empty(), |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(rgb(pal.subtle.to_rgb_u32()))
                                .child(modified.clone()),
                        )
                    }),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(LAUNCHER_PREVIEW_PADDING))
                    .py(px(6.0))
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child(summary),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(div().relative().top(px(-remainder)).w_full().child(rows)),
            )
            .into_any_element()
    }

    fn render_preview_media(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
    ) -> AnyElement {
        let media = response.media.clone().unwrap_or_default();
        let scroll = self.preview.scroll().max(0.0);
        let mut meta_parts = Vec::new();
        if media.duration_ms > 0 {
            meta_parts.push(format!("时长 {}", format_duration_ms(media.duration_ms)));
        }
        if media.width > 0 && media.height > 0 {
            meta_parts.push(format!("{} × {}", media.width, media.height));
        }
        if !media.video_codec.is_empty() {
            meta_parts.push(format!("视频 {}", media.video_codec));
        }
        if !media.audio_codec.is_empty() {
            meta_parts.push(format!("音频 {}", media.audio_codec));
        }
        if media.bitrate > 0 {
            meta_parts.push(format!("{} kbps", media.bitrate / 1000));
        }
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(LAUNCHER_PREVIEW_PADDING));
        if !meta_parts.is_empty() {
            content = content.child(div().flex().flex_wrap().gap(px(5.0)).children(
                meta_parts.into_iter().map(|part| {
                    div()
                        .h(px(20.0))
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .rounded(px(4.0))
                        .bg(rgb(pal.tile.to_rgb_u32()))
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .text_color(rgb(pal.muted.to_rgb_u32()))
                        .child(part)
                }),
            ));
        }
        let frames: Vec<String> = media
            .frame_paths
            .iter()
            .filter(|path| !path.trim().is_empty())
            .take(PREVIEW_MAX_FRAMES)
            .cloned()
            .collect();
        if frames.is_empty() {
            let glyph = if media.has_video || self.preview.kind() == preview::PreviewKind::Video {
                icons::CAMERA
            } else {
                icons::APP
            };
            content = content.child(
                div()
                    .w_full()
                    .h(px(180.0))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .bg(rgb(pal.tile.to_rgb_u32()))
                    .child(preview_image_placeholder(glyph)),
            );
        } else {
            for (index, frame) in frames.into_iter().enumerate() {
                content = content.child(
                    div()
                        .w_full()
                        .h(px(160.0))
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .bg(rgb(pal.tile.to_rgb_u32()))
                        .child(preview_image_element(
                            &frame,
                            160.0,
                            if index == 0 {
                                icons::CAMERA
                            } else {
                                icons::IMAGE
                            },
                        )),
                );
            }
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(div().relative().top(px(-scroll)).w_full().child(content))
            .into_any_element()
    }

    fn render_preview_office(
        &self,
        response: &preview::PreviewResponse,
        pal: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 本机 Office（LibreOffice / GenOffice）已把文档渲染为分页 PDF 时，直接复用 PDF 预览窗格。
        if response.pdf.is_some() {
            return self.render_preview_pdf(response, pal, cx);
        }
        if let Some(table) = response.table.clone() {
            let line_height = 24.0_f32;
            let viewport_lines =
                (self.preview_body_height() / line_height).floor().max(1.0) as usize;
            let scroll = self.preview.scroll().max(0.0);
            let scroll_lines = (scroll / line_height).round().max(0.0) as usize;
            let remainder = (scroll - scroll_lines as f32 * line_height).clamp(0.0, line_height);
            let range = preview::visible_line_range(table.rows.len(), scroll_lines, viewport_lines);
            let columns = table
                .headers
                .len()
                .max(table.rows.iter().map(Vec::len).max().unwrap_or(0))
                .max(1);
            let mut summary = if table.sheet_name.trim().is_empty() {
                "表格".to_owned()
            } else {
                format!("工作表：{}", table.sheet_name)
            };
            summary.push_str(&format!(" · {} 行", table.total_rows));
            if table.truncated {
                summary.push_str(" · 仅显示部分");
            }
            let header = div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(LAUNCHER_PREVIEW_PADDING))
                .py(px(4.0))
                .border_b_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .children((0..columns).map(|column| {
                    let label = table.headers.get(column).cloned().unwrap_or_default();
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal.muted.to_rgb_u32()))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(label)
                }));
            let mut rows = div().flex().flex_col().w_full();
            for row in &table.rows[range] {
                rows = rows.child(
                    div()
                        .h(px(line_height))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(LAUNCHER_PREVIEW_PADDING))
                        .border_b_1()
                        .border_color(rgba(pal.hairline.with_alpha(0x66)))
                        .children((0..columns).map(|column| {
                            let value = row.get(column).cloned().unwrap_or_default();
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.0))
                                .line_height(px(14.0))
                                .text_color(rgb(pal.text.to_rgb_u32()))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(value)
                        })),
                );
            }
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(LAUNCHER_PREVIEW_PADDING))
                        .py(px(5.0))
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .text_color(rgb(pal.muted.to_rgb_u32()))
                        .child(summary),
                )
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .overflow_hidden()
                        .child(div().relative().top(px(-remainder)).w_full().child(rows)),
                )
                .into_any_element();
        }
        if !response.markdown.trim().is_empty() {
            return self.render_preview_markdown(response, pal, cx);
        }
        if !response.text.trim().is_empty() {
            return self.render_preview_text(&response.text, pal);
        }
        let office = response.office.clone().unwrap_or_default();
        let mut parts = Vec::new();
        if !office.format.is_empty() {
            parts.push(format!("格式 {}", office.format));
        }
        if office.paragraph_count > 0 {
            parts.push(format!("段落 {}", office.paragraph_count));
        }
        if office.slide_count > 0 {
            parts.push(format!("幻灯片 {}", office.slide_count));
        }
        if !office.sheet_names.is_empty() {
            parts.push(format!("工作表 {}", office.sheet_names.join("、")));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .px(px(20.0))
            .text_center()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child(ui_kit::icon(
                icons::DOCUMENT,
                28.0,
                rgb(pal.muted.to_rgb_u32()).into(),
            ))
            .child(if parts.is_empty() {
                "Office 文档".to_owned()
            } else {
                parts.join(" · ")
            })
            .into_any_element()
    }
}

fn inline_style(
    highlighted: bool,
    bold: bool,
    code: bool,
    pal: &crate::theme::Palette,
) -> HighlightStyle {
    let mut style = HighlightStyle::default();
    if bold {
        style.font_weight = Some(FontWeight::SEMIBOLD);
    }
    if code {
        style.background_color = Some(Hsla::from(rgb(pal.tile.to_rgb_u32())));
        style.color = Some(Hsla::from(rgb(pal.accent_text.to_rgb_u32())));
    }
    if highlighted {
        style.background_color = Some(Hsla::from(rgba(pal.accent.with_alpha(0x55))));
        style.color = Some(Hsla::from(rgb(pal.text.to_rgb_u32())));
        if bold {
            style.font_weight = Some(FontWeight::SEMIBOLD);
        }
    }
    style
}

fn inline_markdown_text(text: &str, query: &str, pal: &crate::theme::Palette) -> StyledText {
    let spans = preview::parse_inline_spans(text);
    if spans.is_empty() {
        return StyledText::new("");
    }
    let mut plain = String::new();
    let mut span_ranges: Vec<(Range<usize>, bool, bool)> = Vec::new();
    for span in spans {
        let start = plain.len();
        plain.push_str(&span.text);
        span_ranges.push((start..plain.len(), span.bold, span.code));
    }
    let query_ranges = highlight_ranges(&plain, query);
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (range, bold, code) in span_ranges {
        if range.is_empty() {
            continue;
        }
        let mut cursor = range.start;
        for query_range in &query_ranges {
            if query_range.end <= range.start || query_range.start >= range.end {
                continue;
            }
            let start = query_range.start.max(range.start);
            let end = query_range.end.min(range.end);
            if start > cursor {
                highlights.push((cursor..start, inline_style(false, bold, code, pal)));
            }
            if end > start {
                highlights.push((start..end, inline_style(true, bold, code, pal)));
            }
            cursor = cursor.max(end);
        }
        if cursor < range.end {
            highlights.push((cursor..range.end, inline_style(false, bold, code, pal)));
        }
    }
    highlights.sort_by_key(|(range, _)| range.start);
    if highlights.is_empty() {
        StyledText::new(plain)
    } else {
        StyledText::new(plain).with_highlights(highlights)
    }
}

fn render_markdown_block(
    index: usize,
    block: preview::MarkdownBlock,
    query: &str,
    pal: &crate::theme::Palette,
) -> AnyElement {
    let _ = index;
    match block {
        preview::MarkdownBlock::Heading { level, text } => {
            let (size, line) = match level {
                1 => (17.0, 24.0),
                2 => (15.0, 20.0),
                3 => (13.5, 18.0),
                _ => (12.5, 17.0),
            };
            let ranges = highlight_ranges(&text, query);
            div()
                .w_full()
                .mt(px(6.0))
                .mb(px(2.0))
                .text_size(px(size))
                .line_height(px(line))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal.text.to_rgb_u32()))
                .child(highlighted_text(text, ranges, pal))
                .into_any_element()
        }
        preview::MarkdownBlock::Paragraph { text } => div()
            .w_full()
            .mb(px(6.0))
            .text_size(px(12.5))
            .line_height(px(19.0))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .child(inline_markdown_text(&text, query, pal))
            .into_any_element(),
        preview::MarkdownBlock::ListItem { indent, text } => div()
            .w_full()
            .mb(px(2.0))
            .pl(px(indent as f32 * 12.0))
            .flex()
            .items_start()
            .gap(px(5.0))
            .text_size(px(12.5))
            .line_height(px(18.0))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(rgb(pal.accent_text.to_rgb_u32()))
                    .child("•"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(inline_markdown_text(&text, query, pal)),
            )
            .into_any_element(),
        preview::MarkdownBlock::Quote { text } => div()
            .w_full()
            .mb(px(6.0))
            .pl(px(8.0))
            .border_l_2()
            .border_color(rgba(pal.accent.with_alpha(0x66)))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(rgb(pal.muted.to_rgb_u32()))
            .child(inline_markdown_text(&text, query, pal))
            .into_any_element(),
        preview::MarkdownBlock::Code { language, lines } => {
            let display_language = preview::normalize_code_language(&language);
            let mut code = div()
                .w_full()
                .mb(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(rgb(pal.tile.to_rgb_u32()))
                .border_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .flex()
                .flex_col()
                .gap(px(1.0));
            if !display_language.is_empty() {
                code = code.child(
                    div()
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .text_color(rgb(pal.subtle.to_rgb_u32()))
                        .child(display_language),
                );
            }
            for line in lines {
                let ranges = highlight_ranges(&line, query);
                code = code.child(
                    div()
                        .w_full()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(rgb(pal.text.to_rgb_u32()))
                        .child(code_line_text(&language, &line, &ranges, pal)),
                );
            }
            code.into_any_element()
        }
        preview::MarkdownBlock::Rule => div()
            .w_full()
            .my(px(5.0))
            .h(px(1.0))
            .bg(rgb(pal.hairline.to_rgb_u32()))
            .into_any_element(),
    }
}

fn code_syntax_style(kind: preview::CodeSpanKind, pal: &crate::theme::Palette) -> HighlightStyle {
    let color = match kind {
        preview::CodeSpanKind::Plain => pal.text,
        preview::CodeSpanKind::Keyword => pal.accent_text,
        preview::CodeSpanKind::String => pal.success,
        preview::CodeSpanKind::Comment => pal.muted,
        preview::CodeSpanKind::Number => pal.danger_text,
        preview::CodeSpanKind::Type => pal.warning,
        preview::CodeSpanKind::Function => pal.accent,
        preview::CodeSpanKind::Punctuation => pal.subtle,
    };
    let mut style = HighlightStyle {
        color: Some(Hsla::from(rgb(color.to_rgb_u32()))),
        ..Default::default()
    };
    if kind == preview::CodeSpanKind::Comment {
        style.font_style = Some(gpui::FontStyle::Italic);
    }
    style
}

fn code_search_style(pal: &crate::theme::Palette) -> HighlightStyle {
    HighlightStyle {
        color: Some(Hsla::from(rgb(pal.text.to_rgb_u32()))),
        background_color: Some(Hsla::from(rgba(pal.accent.with_alpha(0x66)))),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    }
}

fn code_line_text(
    language: &str,
    line: &str,
    query_ranges: &[Range<usize>],
    pal: &crate::theme::Palette,
) -> StyledText {
    let spans = preview::highlight_code_line(language, line);
    if spans.is_empty() {
        return StyledText::new("");
    }
    let mut plain = String::with_capacity(line.len());
    let mut span_ranges: Vec<(Range<usize>, preview::CodeSpanKind)> = Vec::new();
    for span in spans {
        let start = plain.len();
        plain.push_str(&span.text);
        if plain.len() > start {
            span_ranges.push((start..plain.len(), span.kind));
        }
    }
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (range, kind) in span_ranges {
        let mut cursor = range.start;
        for query_range in query_ranges {
            if query_range.end <= range.start || query_range.start >= range.end {
                continue;
            }
            let start = query_range.start.max(range.start);
            let end = query_range.end.min(range.end);
            if start > cursor {
                highlights.push((cursor..start, code_syntax_style(kind, pal)));
            }
            if end > start {
                highlights.push((start..end, code_search_style(pal)));
            }
            cursor = cursor.max(end);
        }
        if cursor < range.end {
            highlights.push((cursor..range.end, code_syntax_style(kind, pal)));
        }
    }
    if highlights.is_empty() {
        StyledText::new(plain)
    } else {
        StyledText::new(plain).with_highlights(highlights)
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = crate::theme::palette();
        let (glass_top, glass_bottom) = (pal.bg_top, pal.bg_bottom);
        let window_width = f32::from(window.bounds().size.width);
        let window_height = f32::from(window.bounds().size.height);
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font(configured_font(FontWeight::NORMAL))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(glass_top.to_rgb_u32()), 0.0),
                linear_color_stop(rgb(glass_bottom.to_rgb_u32()), 1.0),
            ))
            .rounded(px(geometry::RADIUS_MEDIUM))
            .border_1()
            .border_color(rgb(pal.hairline.to_rgb_u32()))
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
                if view.open_menu.is_some() {
                    if view.handle_menu_key(key, window, cx) {
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    view.close_menu(window, cx);
                }
                if view.history_open {
                    if view.handle_history_key(key, window, cx) {
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    view.close_history_menu(window, cx);
                }
                if view.context_menu.is_some() {
                    view.handle_context_menu_key(key, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if key == "escape" {
                    view.hide(window, cx);
                    return;
                }
                if modifiers.alt
                    && !modifiers.control
                    && view.marked_range.is_none()
                    && key.eq_ignore_ascii_case("p")
                {
                    view.toggle_preview(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.alt
                    && !modifiers.control
                    && view.preview_visible
                    && view.marked_range.is_none()
                    && view.handle_preview_key(key, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control && key == "tab" && view.marked_range.is_none() {
                    view.cycle_category(!modifiers.shift, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control
                    && !modifiers.shift
                    && !modifiers.alt
                    && view.marked_range.is_none()
                    && key.eq_ignore_ascii_case("p")
                {
                    if let Some(selected) = view.query_state.list().selected() {
                        view.toggle_pin_index(selected, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control
                    && !modifiers.alt
                    && !modifiers.shift
                    && view.marked_range.is_none()
                    && matches!(key, "up" | "down")
                {
                    if view.history.is_empty() && !view.history_loading {
                        view.refresh_history(cx);
                    }
                    let direction = if key == "up" {
                        HistoryDirection::Older
                    } else {
                        HistoryDirection::Newer
                    };
                    let current = view.query_state.query().to_owned();
                    if let Some(next) = view.history_cycle.step(direction, &current, &view.history)
                    {
                        view.set_query_text(next, window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control
                    && !modifiers.shift
                    && !modifiers.alt
                    && view.marked_range.is_none()
                    && key.eq_ignore_ascii_case("s")
                {
                    view.cycle_quick_sort(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control
                    && modifiers.shift
                    && !modifiers.alt
                    && key.eq_ignore_ascii_case("c")
                {
                    if !view.query_status.is_error() {
                        if let Some(row) = view.query_state.list().selected_row().cloned() {
                            view.copy_path(&row, cx);
                        }
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control
                    && !modifiers.shift
                    && !modifiers.alt
                    && key.eq_ignore_ascii_case("c")
                {
                    let (start, end) = view.ordered_selection();
                    if start == end {
                        if !view.query_status.is_error() {
                            if let Some(params) = view
                                .query_state
                                .list()
                                .selected_row()
                                .and_then(copy_file_params)
                            {
                                view.request_launcher_action(params, Some("已复制文件"), cx);
                            }
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                }
                if (key.eq_ignore_ascii_case("f10") && modifiers.shift)
                    || matches!(
                        key,
                        "menu" | "contextmenu" | "context_menu" | "apps" | "application"
                    )
                {
                    if let Some(selected) = view.query_state.list().selected() {
                        if !view.query_status.is_error() {
                            let (list_top, _) = view.list_geometry();
                            let visible =
                                selected.saturating_sub(view.query_state.list().scroll_offset());
                            let pointer = (
                                view.list_pane_width(f32::from(window.bounds().size.width)) * 0.5,
                                list_top + visible as f32 * row_height() + row_height() * 0.5,
                            );
                            window.focus(&view.focus_handle, cx);
                            view.open_context_menu(selected, pointer, window, cx);
                        }
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control && key == "enter" {
                    if modifiers.shift {
                        if !view.query_status.is_error() {
                            if let Some(row) = view.query_state.list().selected_row().cloned() {
                                if can_run_as_admin(&row) {
                                    view.request_launcher_action(
                                        row_action_params("runAsAdmin", &row),
                                        Some("已请求以管理员身份运行"),
                                        cx,
                                    );
                                } else {
                                    view.set_notice("该结果不支持以管理员身份运行", true, cx);
                                }
                            }
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    view.activate_selected_location_or_everything(cx);
                    return;
                }
                if modifiers.control
                    && !modifiers.alt
                    && view.marked_range.is_none()
                    && key.chars().next().is_some_and(|ch| ch.is_ascii_digit())
                {
                    if let Some(index) =
                        key.chars()
                            .next()
                            .and_then(|ch| ch.to_digit(10))
                            .and_then(|digit| {
                                quick_switch_index(view.query_state.list().scroll_offset(), digit)
                            })
                    {
                        view.activate_index(index, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                }
                if modifiers.alt {
                    if let Some(index) =
                        key.chars()
                            .next()
                            .and_then(|ch| ch.to_digit(10))
                            .and_then(|digit| {
                                quick_switch_index(view.query_state.list().scroll_offset(), digit)
                            })
                    {
                        view.activate_index(index, cx);
                        return;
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
                    let pane_width = view.list_pane_width(f32::from(window.bounds().size.width));
                    let position = (f32::from(event.position.x), f32::from(event.position.y));
                    let in_list = (list_top..=list_top + list_height).contains(&position.1);
                    let over_scrollbar = in_list
                        && view.scrollbar_geometry().is_some()
                        && scrollbar_hit_test(position, pane_width, list_top, list_height);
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
            .child(self.render_search_bar(&pal, cx));

        if self.is_wide_layout() {
            root = root.child(self.render_toolbar(&pal, cx));
        }

        let mut split = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        let mut list_column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        if self.is_wide_layout() {
            list_column = list_column.child(self.render_sortbar(&pal, cx));
        }
        list_column = list_column.child(self.render_results(&pal, cx, window_width));
        split = split.child(list_column);
        if self.preview_visible {
            split = split.child(self.render_preview_pane(&pal, cx));
        }
        root = root.child(split);

        let footer: AnyElement = if let Some(notice) = self.notice.clone() {
            let color = if notice.is_error {
                pal.danger_text
            } else {
                pal.success
            };
            div()
                .h(px(footer_height()))
                .w_full()
                .flex_shrink_0()
                .px(px(sp(20.0)))
                .flex()
                .items_center()
                .gap(px(sp(6.0)))
                .border_t_1()
                .border_color(rgb(pal.hairline.to_rgb_u32()))
                .bg(rgb(pal.track.to_rgb_u32()))
                .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
                .line_height(px(typography::LAUNCHER_FOOTER_LINE))
                .text_color(rgb(color.to_rgb_u32()))
                .child(ui_kit::icon(
                    if notice.is_error {
                        icons::WARNING
                    } else {
                        icons::CHECK
                    },
                    13.0,
                    rgb(color.to_rgb_u32()).into(),
                ))
                .child(
                    div()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(notice.text),
                )
                .into_any_element()
        } else if !self.query_status.is_error() {
            if let Some(row) = self.query_state.list().selected_row().cloned() {
                let type_label = launcher_row_type_label(&row);
                let path = launcher_row_detail_path(&row).to_owned();
                let hint = launcher_row_action_hint(&row);
                div()
                    .h(px(footer_height()))
                    .w_full()
                    .flex_shrink_0()
                    .px(px(sp(20.0)))
                    .flex()
                    .items_center()
                    .gap(px(sp(8.0)))
                    .border_t_1()
                    .border_color(rgb(pal.hairline.to_rgb_u32()))
                    .bg(rgb(pal.track.to_rgb_u32()))
                    .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
                    .line_height(px(typography::LAUNCHER_FOOTER_LINE))
                    .text_color(rgb(pal.muted.to_rgb_u32()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .h(px(sp(18.0)))
                            .px(px(sp(6.0)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .bg(rgb(pal.chip_on.to_rgb_u32()))
                            .text_color(rgb(pal.chip_on_text.to_rgb_u32()))
                            .child(type_label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(rgb(pal.text.to_rgb_u32()))
                            .child(path),
                    )
                    .child(div().flex_shrink_0().child(hint))
                    .into_any_element()
            } else {
                launcher_footer_hints()
            }
        } else {
            launcher_footer_hints()
        };
        root = root.child(footer).child(div().h(px(bottom_gap())).w_full());

        if let Some(menu) = self.open_menu {
            root = root.child(
                div()
                    .id("launcher-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.close_menu(window, cx);
                        window.focus(&view.focus_handle, cx);
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|view, _, window, cx| {
                            view.close_menu(window, cx);
                            window.focus(&view.focus_handle, cx);
                        }),
                    ),
            );
            root =
                root.child(self.render_launcher_menu(menu, window_width, window_height, &pal, cx));
        }

        if self.history_open {
            root = root.child(
                div()
                    .id("launcher-history-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.close_history_menu(window, cx);
                        window.focus(&view.focus_handle, cx);
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|view, _, window, cx| {
                            view.close_history_menu(window, cx);
                            window.focus(&view.focus_handle, cx);
                        }),
                    ),
            );
            root = root.child(self.render_history_menu(window_width, window_height, &pal, cx));
        }

        if let Some(menu) = self.context_menu.clone() {
            let (menu_x, menu_y) = launcher_context_menu_position(
                menu.pointer,
                window.bounds().size.width.as_f32(),
                window.bounds().size.height.as_f32(),
                menu.actions.len(),
            );
            root = root.child(
                div()
                    .id("launcher-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.close_context_menu(window, cx);
                        window.focus(&view.focus_handle, cx);
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|view, _, window, cx| {
                            view.close_context_menu(window, cx);
                            window.focus(&view.focus_handle, cx);
                        }),
                    ),
            );
            root = root.child(self.render_context_menu(menu, menu_x, menu_y, cx));
        }
        ui_kit::animate_show_slide(self.show_generation, root)
    }
}

impl Launcher {
    fn render_context_menu(
        &self,
        menu: LauncherContextMenuState,
        x: f32,
        y: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = crate::theme::palette();
        let pinned = menu.row.pinned;
        div()
            .id("launcher-context-menu")
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(CONTEXT_MENU_WIDTH))
            .h(px(context_menu_height(menu.actions.len())))
            .p(px(sp(CONTEXT_MENU_PADDING)))
            .rounded(px(geometry::RADIUS_MEDIUM))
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(menu.actions.iter().enumerate().map(|(index, action)| {
                let selected = index == menu.selected;
                let label = action.label(pinned);
                div()
                    .id(ElementId::named_usize("launcher-menu-item", index))
                    .h(px(sp(CONTEXT_MENU_ITEM_HEIGHT)))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(sp(geometry::SPACE_SM)))
                    .gap(px(sp(geometry::SPACE_SM)))
                    .rounded(px(geometry::RADIUS_SMALL))
                    .text_size(px(typography::LAUNCHER_SUBTITLE_SIZE))
                    .line_height(px(typography::LAUNCHER_SUBTITLE_LINE))
                    .text_color(rgb(pal.text.to_rgb_u32()))
                    .border_1()
                    .border_color(if selected {
                        rgba(pal.accent.with_alpha(0x66))
                    } else {
                        rgba(0x00000000)
                    })
                    .when(selected, |item| item.bg(rgb(pal.selected.to_rgb_u32())))
                    .hover(|style| style.bg(rgb(pal.hover.to_rgb_u32())))
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        cx.stop_propagation();
                        view.activate_context_menu_index(index, window, cx);
                    }))
                    .child(ui_kit::icon(
                        action.glyph(),
                        14.0,
                        rgb(pal.muted.to_rgb_u32()).into(),
                    ))
                    .child(div().flex_1().min_w_0().child(label))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(typography::LAUNCHER_FOOTER_SIZE))
                            .line_height(px(typography::LAUNCHER_FOOTER_LINE))
                            .text_color(rgb(pal.muted.to_rgb_u32()))
                            .child(action.shortcut()),
                    )
            }))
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
        let pal = crate::theme::palette();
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
            Hsla::from(rgb(pal.muted.to_rgb_u32()))
        } else {
            Hsla::from(rgb(pal.text.to_rgb_u32()))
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
        let pal = crate::theme::palette();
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

/// Re-applies theme-dependent chrome and repaints an existing launcher window.
/// Called after `appearance.changed` is applied so visible launchers switch
/// palette and density immediately without waiting for the next show.
pub(crate) fn refresh_for_appearance(cx: &mut AsyncApp) {
    let Some(handle) = LAUNCHER_WINDOW.with(|slot| *slot.borrow()) else {
        return;
    };
    if handle
        .update(cx, |view, window, cx| {
            crate::window_shell::apply_titlebar_theme(crate::window_shell::window_hwnd(window));
            if view.visible {
                view.sync_window_height(window, cx);
            }
            window.refresh();
            cx.notify();
        })
        .is_err()
    {
        LAUNCHER_WINDOW.with(|slot| *slot.borrow_mut() = None);
    }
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
        let comfortable = crate::theme::Density::Comfortable;
        assert_eq!(launcher_height_for(comfortable, 0), 162.0);
        assert_eq!(launcher_height_for(comfortable, 1), 162.0);
        assert_eq!(launcher_height_for(comfortable, 8), 582.0);
        assert_eq!(launcher_height_for(comfortable, 80), 582.0);
    }

    #[test]
    fn compact_density_shrinks_launcher_metrics_and_keeps_eight_row_cap() {
        use crate::theme::Density::{Comfortable, Compact};
        assert_eq!(row_height_for(Comfortable), geometry::LAUNCHER_ROW_HEIGHT);
        assert!(row_height_for(Compact) < row_height_for(Comfortable));
        assert!((row_height_for(Compact) / row_height_for(Comfortable) - 0.82).abs() < 0.001);
        assert!(query_height_for(Compact) < query_height_for(Comfortable));
        assert!(footer_height_for(Compact) < footer_height_for(Comfortable));
        assert!(bottom_gap_for(Compact) < bottom_gap_for(Comfortable));
        assert_eq!(
            launcher_height_for(Compact, 0),
            launcher_height_for(Compact, 1)
        );
        let eight = launcher_height_for(Compact, 8);
        assert_eq!(launcher_height_for(Compact, 80), eight);
        assert!((eight - launcher_height_for(Comfortable, 8) * 0.82).abs() < 0.001);
        let work = WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let (_, _, width, physical_height) = launcher_geometry(work, 96, eight);
        assert_eq!(width, 640);
        assert!(physical_height as f32 >= eight);
        // The search field keeps centering the same search line height, and
        // compact mode never grows the 640 DIP width or the 8 row cap.
        assert_eq!(geometry::LAUNCHER_WIDTH, 640.0);
        assert_eq!(geometry::LAUNCHER_MAX_VISIBLE_ROWS, 8);
        assert_eq!(
            input_line_origin_y(query_height_for(Compact)),
            (query_height_for(Compact) - typography::LAUNCHER_SEARCH_LINE) / 2.0
        );
        let compact_scrollbar = launcher_scrollbar_for(Compact, 0, 20).unwrap();
        assert!(
            (compact_scrollbar.thumb_height - row_height_for(Compact) * 8.0 * 8.0 / 20.0).abs()
                < 0.01
        );
        assert!((compact_scrollbar.max_scroll - row_height_for(Compact) * 12.0).abs() < 0.01);
        assert_eq!(
            scrollbar_selection_for(Compact, row_height_for(Compact) * 6.0),
            6
        );
        assert!(
            (context_menu_height_for(Compact, 4)
                - (4.0 * CONTEXT_MENU_ITEM_HEIGHT + CONTEXT_MENU_PADDING * 2.0) * 0.82)
                .abs()
                < 0.001
        );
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
        let comfortable = crate::theme::Density::Comfortable;
        assert!(launcher_scrollbar_for(comfortable, 0, 8).is_none());
        let start = launcher_scrollbar_for(comfortable, 0, 20).unwrap();
        assert_eq!(start.thumb_top, 0.0);
        assert_eq!(start.thumb_height, 192.0);
        assert_eq!(start.max_scroll, 720.0);

        let middle = launcher_scrollbar_for(comfortable, 6, 20).unwrap();
        assert_eq!(middle.thumb_top, 144.0);
        let end = launcher_scrollbar_for(comfortable, 12, 20).unwrap();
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
        let comfortable = crate::theme::Density::Comfortable;
        let geometry = launcher_scrollbar_for(comfortable, 0, 20).unwrap();
        let offset = ui_kit::scrollbar_drag_offset(
            144.0,
            0.0,
            480.0,
            geometry.thumb_height,
            geometry.max_scroll,
        );
        assert_eq!(scrollbar_selection_for(comfortable, offset), 6);
        assert_eq!(
            scrollbar_selection_for(comfortable, geometry.max_scroll),
            12
        );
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
            launcher_height_for(crate::theme::Density::Comfortable, 0),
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
        use crate::theme::{contrast_ratio, palette_for, Accent, Appearance, Density, ThemeMode};
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            for accent in Accent::ALL {
                let pal = palette_for(Appearance {
                    theme,
                    accent,
                    density: Density::Comfortable,
                });
                assert!(
                    contrast_ratio(pal.text, pal.launcher_selection_fill) >= 4.5,
                    "{theme:?}/{accent:?} selected subtitles must not use low-contrast MUTED text"
                );
            }
        }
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

    #[test]
    fn category_chips_change_query_params_and_cycle_keyboard_order() {
        let mut state = LauncherQueryState::new();
        state.set_query("notes");
        state.set_category(LauncherCategory::File);
        assert_eq!(
            query_params(state.query(), state.category()),
            json!({ "query": "notes", "category": "file" })
        );
        state.set_category(LauncherCategory::Bookmark);
        assert_eq!(
            query_params(state.query(), state.category()),
            json!({ "query": "notes", "category": "bookmark" })
        );
        assert_eq!(
            LauncherCategory::CHIPS.map(LauncherCategory::label),
            ["全部", "应用", "文件", "书签"]
        );
        assert_eq!(LauncherCategory::All.next(), LauncherCategory::App);
        assert_eq!(LauncherCategory::All.previous(), LauncherCategory::Bookmark);
    }

    #[test]
    fn pin_response_updates_local_row_and_reports_host_errors() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        assert_eq!(
            parse_pin_response(&response(0, json!({ "success": true, "pinned": true }))),
            Ok(true)
        );
        assert_eq!(
            parse_pin_response(&response(0, json!({ "success": true, "pinned": false }))),
            Ok(false)
        );
        assert!(parse_pin_response(&response(-7, json!({})))
            .unwrap_err()
            .contains("错误码 -7"));
        assert!(parse_pin_response(&response(
            0,
            json!({ "success": false, "error": "配置写入失败" })
        ))
        .unwrap_err()
        .contains("配置写入失败"));
        assert!(parse_pin_response(&response(0, json!({ "success": true }))).is_err());

        let row = LauncherRow {
            id: "row-1".into(),
            title: "Editor".into(),
            path: r"C:\Apps\Editor.exe".into(),
            ..Default::default()
        };
        let params = pin_params(&row, true);
        assert_eq!(params["pinned"], true);
        assert_eq!(params["row"]["path"], r"C:\Apps\Editor.exe");

        let mut state = LauncherQueryState::new();
        state.apply_result(LauncherQueryResult {
            rows: vec![row],
            ..Default::default()
        });
        assert!(state.set_row_pinned(0, true));
        assert!(state.list().rows()[0].pinned);
        assert!(state.result().unwrap().rows[0].pinned);
    }

    #[test]
    fn launcher_action_response_checks_status_and_success() {
        let response = |status, body| HostResponse {
            request_id: 1,
            status,
            body,
        };
        assert_eq!(
            parse_action_response(&response(
                0,
                json!({ "success": true, "message": "已打开" })
            )),
            Ok(Some("已打开".into()))
        );
        assert_eq!(
            parse_action_response(&response(0, json!({ "success": true }))),
            Ok(None)
        );
        assert!(parse_action_response(&response(
            0,
            json!({ "success": false, "error": "拒绝访问" })
        ))
        .unwrap_err()
        .contains("拒绝访问"));
        assert!(parse_action_response(&response(3, json!({ "success": true }))).is_err());
        assert!(parse_action_response(&response(0, json!({}))).is_err());
    }

    #[test]
    fn context_menu_is_clamped_inside_the_launcher_window() {
        let item_count = 7;
        let height = context_menu_height(item_count);
        assert_eq!(height, 246.0);
        let (x, y) = launcher_context_menu_position((500.0, 500.0), 640.0, 582.0, item_count);
        assert!(x >= CONTEXT_MENU_MARGIN);
        assert!(y >= CONTEXT_MENU_MARGIN);
        assert!(x + CONTEXT_MENU_WIDTH <= 640.0 - CONTEXT_MENU_MARGIN + 0.01);
        assert!(y + height <= 582.0 - CONTEXT_MENU_MARGIN + 0.01);

        assert_eq!(
            launcher_context_menu_position((-20.0, -20.0), 640.0, 582.0, item_count),
            (CONTEXT_MENU_MARGIN, CONTEXT_MENU_MARGIN)
        );
        let (x, y) = launcher_context_menu_position((100.0, 120.0), 640.0, 582.0, item_count);
        assert_eq!((x, y), (92.0, 112.0));
    }

    #[test]
    fn context_menu_expands_a_short_launcher_window_to_fit_all_items() {
        let item_count = 7;
        let comfortable = crate::theme::Density::Comfortable;
        let menu_height = context_menu_height_for(comfortable, item_count);
        let normal_height = launcher_height_for(comfortable, 1);
        let pointer_y = 84.0;
        let expanded = launcher_height_with_context_menu(normal_height, item_count, pointer_y);
        let expected_y = pointer_y - geometry::SPACE_SM;
        assert_eq!(
            expanded,
            expected_y + menu_height + CONTEXT_MENU_MARGIN,
            "a one-result launcher must grow enough to show every context menu item"
        );
        let (_, y) = launcher_context_menu_position(
            (geometry::LAUNCHER_WIDTH * 0.5, pointer_y),
            geometry::LAUNCHER_WIDTH,
            expanded,
            item_count,
        );
        assert_eq!(y, expected_y);
        assert!(y + menu_height <= expanded - CONTEXT_MENU_MARGIN + 0.01);

        let tall_normal = launcher_height_for(comfortable, 8);
        assert_eq!(
            launcher_height_with_context_menu(tall_normal, item_count, pointer_y),
            tall_normal,
            "an already-tall launcher should not grow for the menu"
        );

        // Near the bottom of a tall launcher, open upward instead of resizing.
        let bottom_pointer = tall_normal - 40.0;
        assert_eq!(
            launcher_height_with_context_menu(tall_normal, item_count, bottom_pointer),
            tall_normal
        );
        let (_, bottom_y) = launcher_context_menu_position(
            (geometry::LAUNCHER_WIDTH * 0.5, bottom_pointer),
            geometry::LAUNCHER_WIDTH,
            tall_normal,
            item_count,
        );
        assert_eq!(bottom_y, bottom_pointer - geometry::SPACE_SM - menu_height);
        assert!(bottom_y >= CONTEXT_MENU_MARGIN);
    }

    #[test]
    fn context_menu_keyboard_navigation_wraps_and_closes() {
        assert_eq!(
            context_menu_key_action("down", 0, 3),
            Some(ContextMenuKeyAction::Move(1))
        );
        assert_eq!(
            context_menu_key_action("up", 0, 3),
            Some(ContextMenuKeyAction::Move(2))
        );
        assert_eq!(
            context_menu_key_action("down", 2, 3),
            Some(ContextMenuKeyAction::Move(0))
        );
        assert_eq!(
            context_menu_key_action("home", 2, 3),
            Some(ContextMenuKeyAction::Move(0))
        );
        assert_eq!(
            context_menu_key_action("end", 0, 3),
            Some(ContextMenuKeyAction::Move(2))
        );
        assert_eq!(
            context_menu_key_action("enter", 1, 3),
            Some(ContextMenuKeyAction::Activate)
        );
        assert_eq!(
            context_menu_key_action("escape", 1, 3),
            Some(ContextMenuKeyAction::Close)
        );
        assert_eq!(context_menu_key_action("x", 1, 3), None);
    }

    #[test]
    fn context_menu_admin_entry_and_action_params_follow_contract() {
        for extension in ["exe", "lnk", "msi", "bat", "cmd", "EXE"] {
            let row = LauncherRow {
                path: format!(r"C:\Tools\App.{extension}"),
                ..Default::default()
            };
            assert!(
                context_menu_actions(&row).contains(&LauncherContextMenuAction::RunAsAdmin),
                "expected runAsAdmin for .{extension}"
            );
        }
        for extension in ["txt", "pdf", "url", ""] {
            let row = LauncherRow {
                path: if extension.is_empty() {
                    r"C:\Tools\App".into()
                } else {
                    format!(r"C:\Tools\App.{extension}")
                },
                ..Default::default()
            };
            let actions = context_menu_actions(&row);
            assert!(!actions.contains(&LauncherContextMenuAction::RunAsAdmin));
            assert_eq!(
                actions,
                vec![
                    LauncherContextMenuAction::Open,
                    LauncherContextMenuAction::OpenLocation,
                    LauncherContextMenuAction::CopyPath,
                    LauncherContextMenuAction::CopyName,
                    LauncherContextMenuAction::TogglePin,
                    LauncherContextMenuAction::Properties,
                ]
            );
        }

        let row = LauncherRow {
            id: "row-1".into(),
            title: "Editor".into(),
            path: r"C:\Tools\App.exe".into(),
            pinned: true,
            ..Default::default()
        };
        let run_as_admin = row_action_params("runAsAdmin", &row);
        assert_eq!(run_as_admin["action"], "runAsAdmin");
        assert_eq!(run_as_admin["row"]["path"], r"C:\Tools\App.exe");
        assert_eq!(
            row_action_params("openLocation", &row)["action"],
            "openLocation"
        );
        assert_eq!(
            row_action_params("properties", &row)["action"],
            "properties"
        );
        assert_eq!(
            web_search_params("rust gpui"),
            json!({ "action": "webSearch", "query": "rust gpui" })
        );
        assert_eq!(LauncherContextMenuAction::TogglePin.label(true), "取消固定");
        assert_eq!(
            LauncherContextMenuAction::TogglePin.label(false),
            "固定到顶部"
        );
    }

    #[test]
    fn web_search_row_and_detail_bar_describe_selected_row() {
        let local = evaluate_local_query("?gpui docs").unwrap();
        assert_eq!(local.row.title, "搜索网页");
        assert_eq!(local.row.action, LOCAL_WEB_ACTION);
        assert_eq!(local.row.path, "gpui docs");
        assert_eq!(launcher_row_type_label(&local.row), "网页");
        assert_eq!(launcher_row_action_hint(&local.row), "Enter 搜索网页");

        let file = LauncherRow {
            title: "Editor".into(),
            subtitle: "short".into(),
            path: r"C:\Apps\Editor.exe".into(),
            action: "open_file".into(),
            pinned: true,
            ..Default::default()
        };
        assert_eq!(launcher_row_detail_path(&file), r"C:\Apps\Editor.exe");
        assert!(launcher_row_type_label(&file).contains("文件"));
        assert!(launcher_row_action_hint(&file).contains("取消固定"));
    }

    #[test]
    fn window_size_formulas_cover_compact_wide_preview_and_grid() {
        let comfortable = Density::Comfortable;
        assert_eq!(
            launcher_width_for(LauncherTab::App, 0, false, false),
            geometry::LAUNCHER_WIDTH
        );
        assert_eq!(
            launcher_width_for(LauncherTab::Bookmark, 0, false, false),
            geometry::LAUNCHER_WIDTH
        );
        assert_eq!(
            launcher_width_for(LauncherTab::All, 0, false, false),
            geometry::LAUNCHER_WIDTH
        );
        assert_eq!(
            launcher_width_for(LauncherTab::File, 0, false, false),
            LAUNCHER_WIDE_WIDTH
        );
        assert_eq!(
            launcher_width_for(LauncherTab::Content, 0, false, false),
            LAUNCHER_WIDE_WIDTH
        );
        assert_eq!(
            launcher_width_for(LauncherTab::All, 3, false, false),
            LAUNCHER_WIDE_WIDTH
        );
        assert!((900.0..=980.0).contains(&LAUNCHER_WIDE_WIDTH));
        assert!((340.0..=380.0).contains(&LAUNCHER_PREVIEW_WIDTH));
        assert_eq!(
            launcher_width_for(LauncherTab::App, 0, false, true),
            LAUNCHER_WIDE_PREVIEW_WIDTH
        );
        assert!((900.0..=980.0).contains(&LAUNCHER_WIDE_PREVIEW_WIDTH));
        assert!(LAUNCHER_WIDE_PREVIEW_WIDTH - LAUNCHER_PREVIEW_WIDTH >= 560.0);

        assert_eq!(
            launcher_height_for_panel(
                comfortable,
                0,
                LauncherTab::App,
                LauncherViewMode::List,
                0,
                false,
                false,
            ),
            launcher_height_for(comfortable, 0)
        );
        assert_eq!(
            launcher_height_for_panel(
                comfortable,
                8,
                LauncherTab::App,
                LauncherViewMode::List,
                0,
                false,
                false,
            ),
            launcher_height_for(comfortable, 8)
        );

        let wide_list = launcher_height_for_panel(
            comfortable,
            8,
            LauncherTab::File,
            LauncherViewMode::List,
            8,
            false,
            false,
        );
        assert_eq!(
            wide_list,
            geometry::LAUNCHER_QUERY_HEIGHT
                + LAUNCHER_TOOLBAR_HEIGHT
                + LAUNCHER_SORTBAR_HEIGHT
                + 8.0 * geometry::LAUNCHER_ROW_HEIGHT
                + geometry::LAUNCHER_FOOTER_HEIGHT
                + geometry::LAUNCHER_BOTTOM_GAP
        );
        assert!(wide_list > launcher_height_for(comfortable, 8));

        let grid_height = launcher_height_for_panel(
            comfortable,
            12,
            LauncherTab::File,
            LauncherViewMode::Grid,
            12,
            false,
            false,
        );
        let grid_rows =
            3.0 * LAUNCHER_GRID_CARD_HEIGHT + 2.0 * LAUNCHER_GRID_GAP + LAUNCHER_GRID_TOP_PADDING;
        assert_eq!(
            grid_height,
            geometry::LAUNCHER_QUERY_HEIGHT
                + LAUNCHER_TOOLBAR_HEIGHT
                + LAUNCHER_SORTBAR_HEIGHT
                + grid_rows
                + geometry::LAUNCHER_FOOTER_HEIGHT
                + geometry::LAUNCHER_BOTTOM_GAP
        );

        let preview_height = launcher_height_for_panel(
            comfortable,
            1,
            LauncherTab::File,
            LauncherViewMode::List,
            1,
            false,
            true,
        );
        assert_eq!(
            preview_height,
            geometry::LAUNCHER_QUERY_HEIGHT
                + LAUNCHER_TOOLBAR_HEIGHT
                + LAUNCHER_PREVIEW_MIN_HEIGHT
                + geometry::LAUNCHER_FOOTER_HEIGHT
                + geometry::LAUNCHER_BOTTOM_GAP
        );
    }

    #[test]
    fn window_geometry_clamps_wide_and_preview_windows_inside_the_work_area() {
        let small = WorkArea {
            left: 0,
            top: 0,
            right: 1366,
            bottom: 768,
        };
        let (x, y, w, h) = launcher_window_geometry(small, 96, LAUNCHER_WIDE_PREVIEW_WIDTH, 800.0);
        assert!(w <= 1366 - 16);
        assert!(h <= 768 - 16);
        assert!(x >= 0 && y >= 0);
        assert!(x + w <= 1366 - 8 && y + h <= 768 - 8);

        let big = WorkArea {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let (_, _, w, h) = launcher_window_geometry(big, 96, LAUNCHER_WIDE_PREVIEW_WIDTH, 600.0);
        assert_eq!((w, h), (960, 600));

        let left_monitor = WorkArea {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let (x, y, w, h) = launcher_window_geometry(left_monitor, 144, LAUNCHER_WIDE_WIDTH, 600.0);
        assert!(x >= -1920 && x + w <= 0);
        assert!(y >= 0 && y + h <= 1080);
    }

    #[test]
    fn list_and_grid_view_modes_toggle_and_size_their_viewports() {
        assert_eq!(LauncherViewMode::List.toggle(), LauncherViewMode::Grid);
        assert_eq!(LauncherViewMode::Grid.toggle(), LauncherViewMode::List);
        assert_eq!(LauncherViewMode::List.label(), "列表");
        assert_eq!(LauncherViewMode::Grid.label(), "大图");
        assert_eq!(visible_row_capacity(LauncherViewMode::List), 8);
        assert_eq!(
            visible_row_capacity(LauncherViewMode::Grid),
            LAUNCHER_GRID_COLUMNS * LAUNCHER_GRID_VISIBLE_ROWS
        );
        assert_eq!(visible_rows_for(0, LauncherViewMode::List), 1);
        assert_eq!(visible_rows_for(100, LauncherViewMode::List), 8);
        assert_eq!(visible_rows_for(100, LauncherViewMode::Grid), 12);
        assert_eq!(grid_view_rows(0), 1);
        assert_eq!(grid_view_rows(4), 1);
        assert_eq!(grid_view_rows(5), 2);
        assert_eq!(grid_view_rows(40), 3);

        let comfortable = Density::Comfortable;
        assert_eq!(
            list_viewport_height_for(comfortable, 8, LauncherViewMode::List),
            480.0
        );
        assert_eq!(
            list_viewport_height_for(comfortable, 12, LauncherViewMode::Grid),
            3.0 * LAUNCHER_GRID_CARD_HEIGHT + 2.0 * LAUNCHER_GRID_GAP + LAUNCHER_GRID_TOP_PADDING
        );

        let geometry = grid_scrollbar_for(comfortable, 8, 40).unwrap();
        assert_eq!(
            geometry.max_scroll,
            7.0 * (LAUNCHER_GRID_CARD_HEIGHT + LAUNCHER_GRID_GAP)
        );
        assert!(geometry.thumb_top > 0.0);
        assert!(grid_scrollbar_for(comfortable, 0, 12).is_none());
    }

    #[test]
    fn filter_menu_options_visibility_and_selection_helpers() {
        let filters = LauncherSearchFilters {
            kind: LauncherFileKind::Doc,
            time: LauncherTimeFilter::Days7,
            size: LauncherSizeFilter::Medium,
            location: String::new(),
            ext: String::new(),
        };
        let time_options = menu_options(LauncherMenu::Time, &filters);
        assert_eq!(time_options.len(), 5);
        assert_eq!(menu_selected_index(&time_options), 2);
        assert_eq!(time_options[2].value, "7d");
        let size_options = menu_options(LauncherMenu::Size, &filters);
        assert_eq!(size_options.len(), 4);
        assert_eq!(menu_selected_index(&size_options), 2);
        assert_eq!(size_options[2].value, "medium");
        let locations = menu_options(LauncherMenu::Location, &filters);
        assert!(!locations.is_empty());
        assert_eq!(locations[0].value, "");
        assert_eq!(location_label(&filters), "不限位置");
        assert_eq!(menu_visible_range(0, 0, 5), 0..0);
        assert_eq!(menu_visible_range(3, 0, 5), 0..3);
        assert_eq!(menu_visible_range(10, 2, 4), 2..6);
        assert_eq!(menu_visible_range(10, 99, 4), 6..10);
        let height = menu_height_for(Density::Comfortable, 5);
        assert!(height > 0.0 && height <= LAUNCHER_MENU_MAX_HEIGHT);
        assert!(menu_height_for(Density::Comfortable, 50) <= LAUNCHER_MENU_MAX_HEIGHT);
    }

    #[test]
    fn search_files_response_parser_distinguishes_errors_and_starting() {
        let ok = HostResponse {
            request_id: 1,
            status: 0,
            body: json!({
                "available": true,
                "status": "ready",
                "error": "",
                "elapsedMs": 7,
                "hasMore": true,
                "rows": [{
                    "id": "f1",
                    "title": "a.txt",
                    "path": "C:\\a.txt",
                    "size": 10,
                    "modifiedUnixMs": 1700000000000_i64,
                    "extension": "txt",
                    "kind": "doc"
                }]
            }),
        };
        let parsed = parse_search_files_response(&ok).unwrap();
        assert!(parsed.available);
        assert_eq!(parsed.elapsed_ms, 7);
        assert!(parsed.has_more);
        assert_eq!(parsed.rows[0].size, 10);
        assert_eq!(parsed.rows[0].extension, "txt");

        let starting = HostResponse {
            request_id: 1,
            status: 0,
            body: json!({ "available": false, "status": "starting", "rows": [] }),
        };
        let parsed = parse_search_files_response(&starting).unwrap();
        assert_eq!(
            crate::launcher_model::classify_search_status(&parsed),
            LauncherFileSearchStatus::Starting
        );

        let rejected = HostResponse {
            request_id: 1,
            status: -7,
            body: json!({ "error": "bad request" }),
        };
        let message = parse_search_files_response(&rejected).unwrap_err();
        assert!(message.contains("bad request") && message.contains("-7"));
        let invalid = HostResponse {
            request_id: 1,
            status: 0,
            body: json!({ "rows": "nope" }),
        };
        assert!(parse_search_files_response(&invalid).is_err());
    }

    #[test]
    fn row_glyphs_and_preview_highlight_helpers_cover_file_types() {
        let folder = LauncherRow {
            is_directory: true,
            kind: "folder".into(),
            ..Default::default()
        };
        assert_eq!(launcher_row_glyph(&folder), icons::FOLDER);
        let image = LauncherRow {
            extension: "png".into(),
            result_type: "file".into(),
            ..Default::default()
        };
        assert_eq!(launcher_row_glyph(&image), icons::IMAGE);
        let code = LauncherRow {
            extension: "rs".into(),
            result_type: "file".into(),
            ..Default::default()
        };
        assert_eq!(launcher_row_glyph(&code), icons::DOCUMENT);
        let content = LauncherRow {
            content_match: true,
            snippets: vec![crate::launcher_model::LauncherSnippet {
                line_number: 2,
                line_content: "needle".into(),
                match_offset: 0,
                match_length: 6,
            }],
            result_type: "file".into(),
            ..Default::default()
        };
        assert_eq!(launcher_row_glyph(&content), icons::SEARCH);

        let pal = crate::theme::palette();
        let styled = inline_markdown_text("plain **bold** `code` needle", "needle", &pal);
        let _ = styled;
        let text = highlighted_text("Hello", highlight_ranges("Hello", "ell"), &pal);
        let _ = text;
        let code_line = "let x = 42; // needle";
        let highlighted = code_line_text(
            "rust",
            code_line,
            &highlight_ranges(code_line, "needle"),
            &pal,
        );
        let _ = highlighted;
    }

    #[test]
    fn quick_action_helpers_match_launcher_contract() {
        let exe = LauncherRow {
            path: r"C:\Tools\App.exe".into(),
            ..Default::default()
        };
        assert!(can_run_as_admin(&exe));
        assert!(!can_run_as_admin(&LauncherRow {
            path: r"C:\Docs\readme.txt".into(),
            ..Default::default()
        }));
        assert!(!can_run_as_admin(&LauncherRow::default()));

        let params = copy_file_params(&exe).unwrap();
        assert_eq!(params["action"], "copyFile");
        assert_eq!(params["row"]["path"], r"C:\Tools\App.exe");
        assert!(copy_file_params(&LauncherRow::default()).is_none());
        assert!(copy_file_params(&LauncherRow {
            path: "   ".into(),
            ..Default::default()
        })
        .is_none());

        let density = Density::Comfortable;
        let (height, list_height, visible) = history_menu_metrics(density, 0);
        assert!(height > list_height);
        assert_eq!(visible, 0);
        let (height, list_height, visible) = history_menu_metrics(density, 3);
        assert_eq!(visible, 8);
        assert!(list_height < height);
        let (height, list_height, visible) = history_menu_metrics(density, 50);
        assert_eq!(visible, 8);
        assert!(list_height < height && height <= LAUNCHER_HISTORY_MENU_MAX_HEIGHT);
        let (compact_height, _, _) = history_menu_metrics(Density::Compact, 3);
        assert!(compact_height < history_menu_metrics(density, 3).0);
    }
}
