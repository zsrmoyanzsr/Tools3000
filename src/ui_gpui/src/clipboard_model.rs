//! Pure Rust clipboard list, interaction, and preview-placement model.
//!
//! This module deliberately has no GPUI, Win32, or FFI dependencies so it can be
//! tested while the clipboard host is developed separately. Timestamps are Unix
//! milliseconds, matching the clipboard store DTO. Date helpers use UTC because
//! converting to the machine's local time zone would require platform APIs.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[path = "pinyin_data.rs"]
mod pinyin_data;

use pinyin_data::{pinyin_full, pinyin_initials};

pub const DEFAULT_WINDOW_WIDTH: f64 = 440.0;
pub const DEFAULT_WINDOW_HEIGHT: f64 = 560.0;
pub const MIN_WINDOW_WIDTH: f64 = 360.0;
pub const MAX_WINDOW_WIDTH: f64 = 480.0;
pub const MIN_WINDOW_HEIGHT: f64 = 420.0;
pub const MAX_WINDOW_HEIGHT: f64 = 1600.0;

pub const PREVIEW_WIDTH: f64 = 292.0;
pub const IMAGE_PREVIEW_HEIGHT: f64 = 328.0;
pub const TEXT_PREVIEW_HEIGHT: f64 = 180.0;
pub const PREVIEW_GAP: f64 = 8.0;
pub const WORK_AREA_MARGIN: f64 = 4.0;
pub const DEFAULT_VISIBLE_ROWS: usize = 8;
pub const QUICK_PASTE_SLOTS: usize = 9;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipboardKind {
    #[default]
    Text,
    Image,
    Files,
    Color,
}

impl ClipboardKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Files => "files",
            Self::Color => "color",
        }
    }
}

/// List DTO returned by the clipboard store. All fields are defaulted because
/// older stores and list responses may omit detail-only or optional fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardItem {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub kind: ClipboardKind,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub has_rich_text: bool,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub char_count: usize,
    #[serde(default)]
    pub line_count: usize,
    #[serde(default)]
    pub image_file: String,
    /// Absolute, host-validated path to the image blob. Optional for older hosts.
    #[serde(default)]
    pub image_path: Option<PathBuf>,
    #[serde(default)]
    pub image_width: u32,
    #[serde(default)]
    pub image_height: u32,
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub color_hex: String,
    #[serde(default)]
    pub byte_size: u64,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub copy_count: u32,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub html_file: Option<String>,
    #[serde(default)]
    pub rtf_file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardPage {
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub matched: usize,
    #[serde(default)]
    pub pinned_count: usize,
    #[serde(default)]
    pub hidden_pinned_count: usize,
    #[serde(default)]
    pub items: Vec<ClipboardItem>,
}

/// Axis-aligned rectangle in device-independent pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewPlacement {
    pub rect: Rect,
    pub side: PreviewSide,
}

/// Place the full-size preview outside the clipboard window, preferring the
/// right side. The fixed 292 dip width and 328/180 dip heights are contracts:
/// never shrink or clamp the preview over the list. If neither side fits within
/// the 4 dip work-area margins, return `None` so the caller hides the preview.
pub fn preview_placement(
    window_rect: Rect,
    work_area: Rect,
    is_image: bool,
) -> Option<PreviewPlacement> {
    let height = if is_image {
        IMAGE_PREVIEW_HEIGHT
    } else {
        TEXT_PREVIEW_HEIGHT
    };
    let right_x = window_rect.right() + PREVIEW_GAP;
    let (x, side) = if right_x + PREVIEW_WIDTH <= work_area.right() - WORK_AREA_MARGIN {
        (right_x, PreviewSide::Right)
    } else {
        (
            window_rect.x - PREVIEW_WIDTH - PREVIEW_GAP,
            PreviewSide::Left,
        )
    };

    let min_x = work_area.x + WORK_AREA_MARGIN;
    let max_x = work_area.right() - WORK_AREA_MARGIN;
    let min_y = work_area.y + WORK_AREA_MARGIN;
    let max_y = work_area.bottom() - WORK_AREA_MARGIN;
    if max_x - min_x < PREVIEW_WIDTH || max_y - min_y < height {
        return None;
    }

    let placement = PreviewPlacement {
        rect: Rect::new(
            x,
            // Prefer the window's top edge, matching the existing Win32 host.
            window_rect.y.clamp(min_y, max_y - height),
            PREVIEW_WIDTH,
            height,
        ),
        side,
    };
    (placement.rect.x >= min_x && placement.rect.right() <= max_x).then_some(placement)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClipboardFilter {
    #[default]
    All,
    Text,
    Image,
    Files,
    Color,
    Pinned,
}

impl ClipboardFilter {
    pub fn matches(self, kind: ClipboardKind) -> bool {
        matches!(self, Self::All)
            || match self {
                Self::Text => kind == ClipboardKind::Text,
                Self::Image => kind == ClipboardKind::Image,
                Self::Files => kind == ClipboardKind::Files,
                Self::Color => kind == ClipboardKind::Color,
                Self::All | Self::Pinned => true,
            }
    }

    /// Kind-aware match used by the client-side list filter. `Pinned` is also
    /// checked here so the filter stays correct even if an older host ignores
    /// `kind: "pinned"` in `clipboard.query`.
    pub fn matches_item(self, item: &ClipboardItem) -> bool {
        match self {
            Self::Pinned => item.pinned,
            other => other.matches(item.kind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardDateGroup {
    Pinned,
    Today,
    Yesterday,
    Date,
    Earlier,
}

impl ClipboardDateGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pinned => "已钉住",
            Self::Today => "今天",
            Self::Yesterday => "昨天",
            Self::Date => "日期",
            Self::Earlier => "更早",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAction {
    Paste,
    PastePlainText,
    Copy,
    TogglePin,
    PinToDesktop,
    OpenLocation,
    Delete,
    Close,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Delete,
    Escape,
    Character(char),
}

/// Returns true when every lowercased `term` matches `item`.
///
/// Matching keeps the original case-insensitive substring behavior over
/// `preview`, `source_app`, `color_hex`, and `text`. In addition, a pure ASCII
/// letter term may match the full pinyin or pinyin initials of `preview`,
/// `source_app`, or `text` (for example `ndbg` / `niandubaogao` match
/// `年度报告`, and `wx` / `weixin` match `微信`). Chinese terms stay literal
/// substring matches; homophone tolerance is not implemented.
///
/// Lowercased fields are computed at most once per item, and pinyin is built
/// lazily, at most once per non-ASCII field, only when a term needs it.
fn item_matches_terms(item: &ClipboardItem, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }

    let preview_lower = item.preview.to_lowercase();
    let source_lower = item.source_app.to_lowercase();
    let color_lower = item.color_hex.to_lowercase();
    let text_lower = item.text.as_deref().map(str::to_lowercase);

    let direct_match = |term: &str| {
        preview_lower.contains(term)
            || source_lower.contains(term)
            || color_lower.contains(term)
            || text_lower
                .as_deref()
                .is_some_and(|text| text.contains(term))
    };

    let unmatched: Vec<&str> = terms
        .iter()
        .map(String::as_str)
        .filter(|term| !direct_match(term))
        .collect();
    if unmatched.is_empty() {
        return true;
    }

    // Pinyin fallback for ASCII letter terms. Pure ASCII fields are skipped:
    // their pinyin equals their already-checked lowercase text.
    let mut pinyin_fields: Option<Vec<(String, String)>> = None;
    unmatched.iter().all(|term| {
        if !term.chars().all(|ch| ch.is_ascii_lowercase()) {
            return false;
        }
        let fields = pinyin_fields.get_or_insert_with(|| {
            let mut fields = Vec::with_capacity(3);
            for field in [
                Some(item.preview.as_str()),
                Some(item.source_app.as_str()),
                item.text.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if !field.is_empty() && !field.is_ascii() {
                    fields.push((pinyin_full(field), pinyin_initials(field)));
                }
            }
            fields
        });
        fields
            .iter()
            .any(|(full, initials)| full.contains(term) || initials.contains(term))
    })
}

/// Selection and scrolling are indices into the filtered list, not raw items.
#[derive(Debug, Clone)]
pub struct ClipboardListState {
    pub items: Vec<ClipboardItem>,
    pub selected: Option<usize>,
    pub scroll_offset: usize,
    pub filter: ClipboardFilter,
    pub source_app_filter: Option<String>,
    pub search: String,
    pub visible_rows: usize,
}

impl Default for ClipboardListState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            selected: None,
            scroll_offset: 0,
            filter: ClipboardFilter::All,
            source_app_filter: None,
            search: String::new(),
            visible_rows: DEFAULT_VISIBLE_ROWS,
        }
    }
}

impl ClipboardListState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_page(page: ClipboardPage) -> Self {
        let mut state = Self::new();
        state.set_items(page.items);
        state
    }

    pub fn set_items(&mut self, items: Vec<ClipboardItem>) {
        let visible = self.visible_items();
        let selected_id = self
            .selected
            .and_then(|index| visible.get(index))
            .map(|item| item.id);
        self.items = items;
        let count = self.visible_items().len();
        self.selected = match (selected_id, count) {
            (Some(_), 0) => None,
            (Some(id), _) => self
                .visible_items()
                .iter()
                .position(|item| item.id == id)
                .or(Some(0)),
            (None, 0) => None,
            (None, _) => Some(0),
        };
        self.ensure_selected_visible();
    }

    pub fn set_filter(&mut self, filter: ClipboardFilter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.reconcile_selection();
    }

    pub fn set_source_app_filter(&mut self, source_app: Option<String>) {
        let source_app = source_app
            .map(|app| app.trim().to_owned())
            .filter(|app| !app.is_empty());
        if self.source_app_filter == source_app {
            return;
        }
        self.source_app_filter = source_app;
        self.reconcile_selection();
    }

    /// Distinct non-empty `sourceApp` values in the current page, sorted
    /// case-insensitively so the filter menu order is stable.
    pub fn source_apps(&self) -> Vec<String> {
        let mut apps: Vec<String> = Vec::new();
        for item in &self.items {
            let app = item.source_app.trim();
            if !app.is_empty() && !apps.iter().any(|existing| existing == app) {
                apps.push(app.to_owned());
            }
        }
        apps.sort_by_key(|app| app.to_lowercase());
        apps
    }

    pub fn set_search(&mut self, search: impl Into<String>) {
        self.search = search.into();
        self.reconcile_selection();
    }

    pub fn visible_items(&self) -> Vec<&ClipboardItem> {
        let terms: Vec<String> = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.items
            .iter()
            .filter(|item| self.filter.matches_item(item))
            .filter(|item| {
                self.source_app_filter
                    .as_deref()
                    .is_none_or(|source| item.source_app.trim() == source)
            })
            .filter(|item| item_matches_terms(item, &terms))
            .collect()
    }

    pub fn selected_item(&self) -> Option<&ClipboardItem> {
        self.selected
            .and_then(|index| self.visible_items().get(index).copied())
    }

    /// Resolves an Alt+1..9 slot to the matching visible row. Slots start at
    /// the first currently visible row (`scroll_offset`), matching the badges
    /// rendered by the window.
    pub fn quick_paste_item(&self, digit: u8) -> Option<&ClipboardItem> {
        if !(1..=QUICK_PASTE_SLOTS as u8).contains(&digit) {
            return None;
        }
        let index = self.scroll_offset.saturating_add(usize::from(digit - 1));
        self.visible_items().get(index).copied()
    }

    pub fn move_up(&mut self) {
        let count = self.visible_items().len();
        self.selected = match self.selected {
            None if count > 0 => Some(0),
            Some(index) => Some(index.saturating_sub(1)),
            None => None,
        };
        self.ensure_selected_visible();
    }

    pub fn move_down(&mut self) {
        let count = self.visible_items().len();
        self.selected = match self.selected {
            Some(index) if count > 0 => Some((index + 1).min(count - 1)),
            _ if count > 0 => Some(0),
            _ => None,
        };
        self.ensure_selected_visible();
    }

    pub fn page_up(&mut self) {
        self.move_by(self.visible_rows().saturating_sub(1), false);
    }

    pub fn page_down(&mut self) {
        self.move_by(self.visible_rows().saturating_sub(1), true);
    }

    pub fn home(&mut self) {
        if self.visible_items().is_empty() {
            self.selected = None;
        } else {
            self.selected = Some(0);
        }
        self.ensure_selected_visible();
    }

    pub fn end(&mut self) {
        let count = self.visible_items().len();
        self.selected = if count > 0 { Some(count - 1) } else { None };
        self.ensure_selected_visible();
    }

    /// Resolve a key to a model action. Delete with a non-empty query returns
    /// `None`: the search input owns that key so it can edit the query instead.
    pub fn handle_key(
        &mut self,
        key: ClipboardKey,
        modifiers: KeyModifiers,
    ) -> Option<ClipboardAction> {
        match key {
            ClipboardKey::Up => {
                self.move_up();
                None
            }
            ClipboardKey::Down => {
                self.move_down();
                None
            }
            ClipboardKey::PageUp => {
                self.page_up();
                None
            }
            ClipboardKey::PageDown => {
                self.page_down();
                None
            }
            ClipboardKey::Home => {
                self.home();
                None
            }
            ClipboardKey::End => {
                self.end();
                None
            }
            ClipboardKey::Enter if self.selected_item().is_some() => Some(if modifiers.shift {
                ClipboardAction::PastePlainText
            } else {
                ClipboardAction::Paste
            }),
            ClipboardKey::Delete if !self.search.is_empty() => None,
            ClipboardKey::Delete if self.selected_item().is_some() => Some(ClipboardAction::Delete),
            ClipboardKey::Escape => Some(ClipboardAction::Close),
            ClipboardKey::Character('p' | 'P') if modifiers.control => {
                self.selected_item().map(|_| ClipboardAction::TogglePin)
            }
            _ => None,
        }
    }

    pub fn visible_rows(&self) -> usize {
        self.visible_rows.max(1)
    }

    fn reconcile_selection(&mut self) {
        let count = self.visible_items().len();
        self.selected = match count {
            0 => None,
            _ => Some(self.selected.unwrap_or(0).min(count - 1)),
        };
        self.ensure_selected_visible();
    }

    fn move_by(&mut self, amount: usize, forward: bool) {
        let count = self.visible_items().len();
        self.selected = match (self.selected, count) {
            (_, 0) => None,
            (None, _) => Some(0),
            (Some(index), _) => {
                let target = if forward {
                    index.saturating_add(amount)
                } else {
                    index.saturating_sub(amount)
                };
                Some(target.min(count - 1))
            }
        };
        self.ensure_selected_visible();
    }

    /// Clamp scrolling so the selected filtered row is within the viewport.
    pub fn ensure_selected_visible(&mut self) {
        let rows = self.visible_rows();
        match self.selected {
            None => self.scroll_offset = 0,
            Some(index) => {
                if index < self.scroll_offset {
                    self.scroll_offset = index;
                } else if index >= self.scroll_offset + rows {
                    self.scroll_offset = index + 1 - rows;
                }
            }
        }
    }
}

pub fn should_paste_on_single_click(single_click_paste: bool) -> bool {
    single_click_paste
}

/// 1-based badge for the first nine visible rows; later rows get no badge.
pub fn quick_paste_badge(visible_offset: usize) -> Option<u8> {
    (visible_offset < QUICK_PASTE_SLOTS).then_some((visible_offset + 1) as u8)
}

/// Maps an `Alt+1`..`Alt+9` keystroke to its 1-based quick-paste slot.
pub fn quick_paste_digit(key: &str, alt: bool) -> Option<u8> {
    if !alt {
        return None;
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) if ('1'..='9').contains(&ch) => Some(ch as u8 - b'0'),
        _ => None,
    }
}

pub fn should_hide_after_paste(hide_on_paste: bool) -> bool {
    hide_on_paste
}

pub fn can_open_location(kind: ClipboardKind) -> bool {
    matches!(kind, ClipboardKind::Image | ClipboardKind::Files)
}

/// Only image entries can be pinned to the desktop as temporary picture windows.
pub fn can_pin_to_desktop(kind: ClipboardKind) -> bool {
    matches!(kind, ClipboardKind::Image)
}

/// Deterministic relative time formatter. `now_ms` is injected by the caller.
pub fn format_relative_time(created_ms: u64, now_ms: u64) -> String {
    if created_ms == 0 {
        return String::new();
    }
    let elapsed = now_ms.saturating_sub(created_ms);
    if elapsed < 60_000 {
        return "刚刚".to_owned();
    }
    if elapsed < 3_600_000 {
        return format!("{} 分钟前", elapsed / 60_000);
    }
    if is_same_utc_day(created_ms, now_ms) {
        return format_utc_time(created_ms);
    }
    if utc_day_number(created_ms) + 1 == utc_day_number(now_ms) {
        return format!("昨天 {}", format_utc_time(created_ms));
    }
    if elapsed < 7 * 24 * 3_600_000 {
        return format!("{} 天前", elapsed / (24 * 3_600_000));
    }
    format_utc_date(created_ms)
}

pub fn date_group_label(item: &ClipboardItem, now_ms: u64) -> String {
    match date_group(item, now_ms) {
        ClipboardDateGroup::Pinned => ClipboardDateGroup::Pinned.label().to_owned(),
        ClipboardDateGroup::Today => ClipboardDateGroup::Today.label().to_owned(),
        ClipboardDateGroup::Yesterday => ClipboardDateGroup::Yesterday.label().to_owned(),
        ClipboardDateGroup::Earlier => ClipboardDateGroup::Earlier.label().to_owned(),
        ClipboardDateGroup::Date => format_utc_date(item.created_at),
    }
}

pub fn date_group(item: &ClipboardItem, now_ms: u64) -> ClipboardDateGroup {
    if item.pinned {
        ClipboardDateGroup::Pinned
    } else if item.created_at == 0 {
        ClipboardDateGroup::Earlier
    } else if is_same_utc_day(item.created_at, now_ms) {
        ClipboardDateGroup::Today
    } else if utc_day_number(item.created_at) + 1 == utc_day_number(now_ms) {
        ClipboardDateGroup::Yesterday
    } else {
        ClipboardDateGroup::Date
    }
}

fn is_same_utc_day(a_ms: u64, b_ms: u64) -> bool {
    utc_day_number(a_ms) == utc_day_number(b_ms)
}

fn utc_day_number(ms: u64) -> i64 {
    (ms / 86_400_000) as i64
}

fn format_utc_time(ms: u64) -> String {
    let seconds_in_day = (ms % 86_400_000) / 1000;
    format!(
        "{:02}:{:02}",
        seconds_in_day / 3600,
        (seconds_in_day % 3600) / 60
    )
}

fn format_utc_date(ms: u64) -> String {
    let (year, month, day) = civil_from_days(utc_day_number(ms));
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// Howard Hinnant's civil calendar conversion, with day zero at Unix epoch.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (year + if month <= 2 { 1 } else { 0 }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, kind: ClipboardKind, preview: &str) -> ClipboardItem {
        ClipboardItem {
            id,
            kind,
            preview: preview.to_owned(),
            ..Default::default()
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }

    #[test]
    fn list_dto_parses_camel_case_and_tolerates_missing_fields() {
        let page: ClipboardPage = serde_json::from_str(
            r#"{
                "total": 2, "matched": 1, "pinnedCount": 1,
                "hiddenPinnedCount": 0,
                "items": [{
                    "id": 7, "kind": "text", "preview": "hello",
                    "hasRichText": true, "groupId": "g1", "charCount": 5,
                    "lineCount": 1, "imageFile": "", "imageWidth": 0,
                    "imageHeight": 0, "sourceApp": "Editor", "colorHex": "",
                    "byteSize": 5, "createdAt": 1000, "updatedAt": 2000,
                    "pinned": true, "copyCount": 3,
                    "text": "hello", "htmlFile": "a.html", "rtfFile": null
                }]
            }"#,
        )
        .unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.matched, 1);
        assert_eq!(page.pinned_count, 1);
        assert_eq!(page.hidden_pinned_count, 0);
        let entry = &page.items[0];
        assert_eq!(entry.id, 7);
        assert_eq!(entry.kind, ClipboardKind::Text);
        assert!(entry.has_rich_text);
        assert_eq!(entry.group_id, "g1");
        assert_eq!(entry.char_count, 5);
        assert_eq!(entry.line_count, 1);
        assert_eq!(entry.image_file, "");
        assert_eq!(entry.image_path, None);
        assert_eq!(entry.image_width, 0);
        assert_eq!(entry.image_height, 0);
        assert_eq!(entry.source_app, "Editor");
        assert_eq!(entry.color_hex, "");
        assert_eq!(entry.byte_size, 5);
        assert_eq!(entry.created_at, 1000);
        assert_eq!(entry.updated_at, 2000);
        assert!(entry.pinned);
        assert_eq!(entry.copy_count, 3);
        assert_eq!(entry.text.as_deref(), Some("hello"));
        assert_eq!(entry.html_file.as_deref(), Some("a.html"));
        assert_eq!(entry.rtf_file, None);

        let empty: ClipboardPage = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, ClipboardPage::default());
        let minimal: ClipboardItem = serde_json::from_str(r#"{"id": 9}"#).unwrap();
        assert_eq!(minimal.kind, ClipboardKind::Text);
        assert_eq!(minimal.preview, "");
    }

    #[test]
    fn page_dto_round_trips_optional_details() {
        let mut entry = item(1, ClipboardKind::Image, "image");
        entry.image_file = "a.png".into();
        entry.image_path = Some(PathBuf::from(r"D:\clipboard\blobs\a.png"));
        entry.text = Some("detail".into());
        entry.html_file = Some("a.html".into());
        let page = ClipboardPage {
            items: vec![entry],
            ..Default::default()
        };
        let encoded = serde_json::to_string(&page).unwrap();
        assert!(encoded.contains(r#""hasRichText":false"#));
        assert!(encoded.contains(r#""hiddenPinnedCount":0"#));
        assert!(encoded.contains(r#""imagePath":"D:\\clipboard\\blobs\\a.png""#));
        assert_eq!(
            serde_json::from_str::<ClipboardPage>(&encoded).unwrap(),
            page
        );
    }

    #[test]
    fn preview_placement_uses_right_side_and_image_height() {
        assert_eq!(DEFAULT_WINDOW_WIDTH, 440.0);
        assert_eq!(DEFAULT_WINDOW_HEIGHT, 560.0);
        assert_eq!(MIN_WINDOW_WIDTH, 360.0);
        assert_eq!(MAX_WINDOW_WIDTH, 480.0);
        assert_eq!(MIN_WINDOW_HEIGHT, 420.0);
        assert_eq!(MAX_WINDOW_HEIGHT, 1600.0);
        let placement = preview_placement(
            Rect::new(100.0, 200.0, 440.0, 560.0),
            Rect::new(0.0, 0.0, 1920.0, 1080.0),
            true,
        );
        let placement = placement.expect("right side has room");
        assert_eq!(placement.side, PreviewSide::Right);
        assert_eq!(placement.rect, Rect::new(548.0, 200.0, 292.0, 328.0));
    }

    #[test]
    fn preview_placement_flips_left_when_right_does_not_fit() {
        let placement = preview_placement(
            Rect::new(1000.0, 200.0, 440.0, 560.0),
            Rect::new(0.0, 0.0, 1500.0, 1080.0),
            false,
        );
        let placement = placement.expect("left side has room");
        assert_eq!(placement.side, PreviewSide::Left);
        assert_eq!(placement.rect, Rect::new(700.0, 200.0, 292.0, 180.0));
    }

    #[test]
    fn preview_placement_clamps_vertically_with_four_dip_margin() {
        let placement = preview_placement(
            Rect::new(100.0, 950.0, 440.0, 560.0),
            Rect::new(0.0, 0.0, 1920.0, 1080.0),
            true,
        );
        assert_close(
            placement.expect("right side has room").rect.y,
            1080.0 - 4.0 - 328.0,
        );
        let top = preview_placement(
            Rect::new(100.0, -50.0, 440.0, 560.0),
            Rect::new(0.0, 0.0, 1920.0, 1080.0),
            false,
        );
        assert_close(top.expect("right side has room").rect.y, 4.0);
    }

    #[test]
    fn preview_placement_hides_instead_of_overlapping_when_neither_side_fits() {
        let work = Rect::new(50.0, 100.0, 300.0, 500.0);
        assert_eq!(
            preview_placement(Rect::new(60.0, 150.0, 100.0, 400.0), work, false),
            None
        );

        assert_eq!(
            preview_placement(
                Rect::new(60.0, 150.0, 100.0, 400.0),
                Rect::new(50.0, 100.0, 280.0, 180.0),
                true,
            ),
            None
        );
    }

    #[test]
    fn preview_placement_keeps_fixed_size_and_never_overlaps_window() {
        let window = Rect::new(400.0, 100.0, 440.0, 560.0);
        let work = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let right = preview_placement(window, work, true).unwrap();
        assert!(right.rect.x >= window.right() + PREVIEW_GAP);
        assert_eq!(right.rect.width, PREVIEW_WIDTH);
        assert_eq!(right.rect.height, IMAGE_PREVIEW_HEIGHT);

        let near_right_edge = Rect::new(1200.0, 100.0, 440.0, 560.0);
        let left = preview_placement(near_right_edge, work, false).unwrap();
        assert_eq!(left.side, PreviewSide::Left);
        assert!(left.rect.right() <= near_right_edge.x - PREVIEW_GAP);
        assert_eq!(left.rect.width, PREVIEW_WIDTH);
        assert_eq!(left.rect.height, TEXT_PREVIEW_HEIGHT);

        let no_vertical_room = Rect::new(0.0, 0.0, 1920.0, 320.0);
        assert_eq!(preview_placement(window, no_vertical_room, true), None);
    }

    #[test]
    fn image_path_dto_is_optional_and_accepts_absolute_paths() {
        let old: ClipboardItem =
            serde_json::from_str(r#"{"id":1,"kind":"image","imageFile":"a.png"}"#).unwrap();
        assert_eq!(old.image_path, None);

        let new: ClipboardItem = serde_json::from_str(
            r#"{"id":1,"kind":"image","imageFile":"a.png","imagePath":"D:\\clipboard\\blobs\\a.png"}"#,
        )
        .unwrap();
        assert_eq!(
            new.image_path,
            Some(PathBuf::from(r"D:\clipboard\blobs\a.png"))
        );
    }

    #[test]
    fn preview_placement_rejects_too_short_work_area() {
        assert_eq!(
            preview_placement(
                Rect::new(60.0, 150.0, 100.0, 400.0),
                Rect::new(0.0, 0.0, 1920.0, 180.0),
                false,
            ),
            None
        );
    }

    #[test]
    fn filtering_combines_kind_and_case_insensitive_all_term_search() {
        let mut text = item(1, ClipboardKind::Text, "Hello WORLD");
        text.source_app = "Visual Studio Code".into();
        text.text = Some("secret detail".into());
        let mut color = item(2, ClipboardKind::Color, "red");
        color.color_hex = "#FF0000".into();
        let mut state = ClipboardListState::new();
        state.set_items(vec![
            text,
            color,
            item(3, ClipboardKind::Image, "hello image"),
            item(4, ClipboardKind::Files, "notes.txt"),
        ]);
        state.set_search("  HELLO   studio ");
        assert_eq!(state.visible_items().len(), 1);
        assert_eq!(state.visible_items()[0].id, 1);
        state.set_search("#ff0000");
        assert_eq!(state.visible_items()[0].id, 2);
        state.set_search("hello #ff0000");
        assert!(state.visible_items().is_empty());
        state.set_search("secret");
        assert_eq!(state.visible_items()[0].id, 1);
        state.set_filter(ClipboardFilter::Color);
        assert!(state.visible_items().is_empty());
        assert_eq!(state.selected, None);
        state.set_search("");
        assert_eq!(state.visible_items()[0].id, 2);
        assert_eq!(state.selected, Some(0));

        for (filter, expected) in [
            (ClipboardFilter::All, 4),
            (ClipboardFilter::Text, 1),
            (ClipboardFilter::Image, 1),
            (ClipboardFilter::Files, 1),
            (ClipboardFilter::Color, 1),
        ] {
            state.set_filter(filter);
            assert_eq!(state.visible_items().len(), expected);
        }
    }

    #[test]
    fn selection_and_scrolling_follow_filtered_items() {
        let items = (1..=20)
            .map(|id| item(id, ClipboardKind::Text, "row"))
            .collect();
        let mut state = ClipboardListState::from_page(ClipboardPage {
            items,
            ..Default::default()
        });
        assert_eq!(state.visible_rows(), 8);
        assert_eq!(state.selected, Some(0));
        for _ in 0..9 {
            state.move_down();
        }
        assert_eq!(state.selected, Some(9));
        assert_eq!(state.scroll_offset, 2);
        state.move_up();
        assert_eq!(state.selected, Some(8));
        state.page_down();
        assert_eq!(state.selected, Some(15));
        assert_eq!(state.scroll_offset, 8);
        state.page_up();
        assert_eq!(state.selected, Some(8));
        assert_eq!(state.scroll_offset, 8);
        state.end();
        assert_eq!(state.selected, Some(19));
        assert_eq!(state.scroll_offset, 12);
        state.home();
        assert_eq!(state.selected, Some(0));
        assert_eq!(state.scroll_offset, 0);

        state.selected = Some(19);
        state.ensure_selected_visible();
        state.set_search("no match");
        assert_eq!(state.selected, None);
        assert_eq!(state.scroll_offset, 0);
        state.set_search("");
        assert_eq!(state.selected, Some(0));
    }

    #[test]
    fn set_items_preserves_selected_id_and_clamps_stale_selection() {
        let mut state = ClipboardListState::new();
        state.set_items(vec![
            item(1, ClipboardKind::Text, "a"),
            item(2, ClipboardKind::Text, "b"),
        ]);
        state.move_down();
        state.set_items(vec![
            item(1, ClipboardKind::Text, "a"),
            item(3, ClipboardKind::Text, "c"),
            item(2, ClipboardKind::Text, "b"),
        ]);
        assert_eq!(state.selected_item().map(|item| item.id), Some(2));
        state.set_items(vec![item(4, ClipboardKind::Text, "d")]);
        assert_eq!(state.selected_item().map(|item| item.id), Some(4));
        state.set_items(Vec::new());
        assert_eq!(state.selected, None);
        state.move_down();
        state.end();
        assert_eq!(state.selected, None);
    }

    #[test]
    fn keyboard_actions_match_clipboard_contract() {
        let mut state = ClipboardListState::new();
        state.set_items(vec![item(1, ClipboardKind::Text, "a")]);
        let plain = KeyModifiers {
            shift: true,
            control: false,
        };
        let ctrl = KeyModifiers {
            shift: false,
            control: true,
        };
        for (key, selected, offset) in [
            (ClipboardKey::Up, Some(0), 0),
            (ClipboardKey::Down, Some(0), 0),
            (ClipboardKey::PageUp, Some(0), 0),
            (ClipboardKey::PageDown, Some(0), 0),
            (ClipboardKey::Home, Some(0), 0),
            (ClipboardKey::End, Some(0), 0),
        ] {
            assert_eq!(state.handle_key(key, KeyModifiers::default()), None);
            assert_eq!(state.selected, selected);
            assert_eq!(state.scroll_offset, offset);
        }
        assert_eq!(
            state.handle_key(ClipboardKey::Enter, KeyModifiers::default()),
            Some(ClipboardAction::Paste)
        );
        assert_eq!(
            state.handle_key(ClipboardKey::Enter, plain),
            Some(ClipboardAction::PastePlainText)
        );
        assert_eq!(
            state.handle_key(ClipboardKey::Escape, KeyModifiers::default()),
            Some(ClipboardAction::Close)
        );
        assert_eq!(
            state.handle_key(ClipboardKey::Character('p'), ctrl),
            Some(ClipboardAction::TogglePin)
        );
        assert_eq!(
            state.handle_key(ClipboardKey::Delete, KeyModifiers::default()),
            Some(ClipboardAction::Delete)
        );
        state.set_search("query");
        assert_eq!(
            state.handle_key(ClipboardKey::Delete, KeyModifiers::default()),
            None
        );
        assert_eq!(state.selected_item(), None);
    }

    #[test]
    fn action_helpers_follow_settings_and_kind() {
        assert_eq!(ClipboardKind::Text.as_str(), "text");
        assert_eq!(ClipboardKind::Image.as_str(), "image");
        assert_eq!(ClipboardKind::Files.as_str(), "files");
        assert_eq!(ClipboardKind::Color.as_str(), "color");
        assert_eq!(ClipboardAction::Copy, ClipboardAction::Copy);
        assert_eq!(ClipboardAction::PinToDesktop, ClipboardAction::PinToDesktop);
        assert_eq!(ClipboardAction::OpenLocation, ClipboardAction::OpenLocation);
        assert!(should_paste_on_single_click(true));
        assert!(!should_paste_on_single_click(false));
        assert!(should_hide_after_paste(true));
        assert!(!should_hide_after_paste(false));
        assert!(can_open_location(ClipboardKind::Image));
        assert!(can_open_location(ClipboardKind::Files));
        assert!(!can_open_location(ClipboardKind::Text));
        assert!(!can_open_location(ClipboardKind::Color));
        assert!(can_pin_to_desktop(ClipboardKind::Image));
        assert!(!can_pin_to_desktop(ClipboardKind::Text));
        assert!(!can_pin_to_desktop(ClipboardKind::Files));
        assert!(!can_pin_to_desktop(ClipboardKind::Color));
    }

    #[test]
    fn relative_time_and_date_groups_are_deterministic() {
        let now = 1_735_819_200_000; // 2025-01-02 12:00:00 UTC
        assert_eq!(format_relative_time(now - 30_000, now), "刚刚");
        assert_eq!(format_relative_time(now - 120_000, now), "2 分钟前");
        assert_eq!(format_relative_time(now - 3_600_000, now), "11:00");
        assert_eq!(format_relative_time(now - 86_400_000, now), "昨天 12:00");
        assert_eq!(format_relative_time(0, now), "");
        assert_eq!(format_relative_time(1_704_067_200_000, now), "2024-01-01");

        let mut entry = item(1, ClipboardKind::Text, "a");
        entry.created_at = now;
        assert_eq!(date_group_label(&entry, now), "今天");
        entry.created_at = now - 86_400_000;
        assert_eq!(date_group_label(&entry, now), "昨天");
        entry.created_at = 1_704_067_200_000;
        assert_eq!(date_group_label(&entry, now), "2024-01-01");
        entry.created_at = 0;
        assert_eq!(date_group_label(&entry, now), "更早");
        entry.pinned = true;
        assert_eq!(date_group_label(&entry, now), "已钉住");
    }

    #[test]
    fn quick_paste_badges_and_digit_mapping_follow_visible_rows() {
        assert_eq!(quick_paste_badge(0), Some(1));
        assert_eq!(quick_paste_badge(8), Some(9));
        assert_eq!(quick_paste_badge(9), None);
        assert_eq!(quick_paste_badge(50), None);

        assert_eq!(quick_paste_digit("1", true), Some(1));
        assert_eq!(quick_paste_digit("9", true), Some(9));
        assert_eq!(quick_paste_digit("0", true), None);
        assert_eq!(quick_paste_digit("a", true), None);
        assert_eq!(quick_paste_digit("12", true), None);
        assert_eq!(quick_paste_digit("3", false), None);

        let items = (1..=12)
            .map(|id| item(id, ClipboardKind::Text, "row"))
            .collect();
        let mut state = ClipboardListState::from_page(ClipboardPage {
            items,
            ..Default::default()
        });
        assert_eq!(state.quick_paste_item(1).map(|item| item.id), Some(1));
        assert_eq!(state.quick_paste_item(9).map(|item| item.id), Some(9));
        assert_eq!(state.quick_paste_item(0), None);
        assert_eq!(state.quick_paste_item(10), None);

        // Scrolled viewport: badges restart at the first visible row.
        state.scroll_offset = 3;
        assert_eq!(state.quick_paste_item(1).map(|item| item.id), Some(4));
        assert_eq!(state.quick_paste_item(5).map(|item| item.id), Some(8));
        state.set_filter(ClipboardFilter::Image);
        assert_eq!(state.quick_paste_item(1), None);
    }

    #[test]
    fn pinned_filter_and_source_app_filter_combine_with_search() {
        let mut pinned_chrome = item(1, ClipboardKind::Text, "hello");
        pinned_chrome.pinned = true;
        pinned_chrome.source_app = "Chrome".into();
        let mut pinned_editor = item(2, ClipboardKind::Image, "hello");
        pinned_editor.pinned = true;
        pinned_editor.source_app = "VS Code".into();
        let mut plain_chrome = item(3, ClipboardKind::Text, "hello");
        plain_chrome.source_app = "Chrome".into();
        let mut plain_editor = item(4, ClipboardKind::Text, "other");
        plain_editor.source_app = "VS Code".into();
        let mut missing_source = item(5, ClipboardKind::Text, "hello");
        missing_source.source_app = "  ".into();

        let mut state = ClipboardListState::new();
        state.set_items(vec![
            pinned_chrome,
            pinned_editor,
            plain_chrome,
            plain_editor,
            missing_source,
        ]);
        assert_eq!(state.source_apps(), vec!["Chrome", "VS Code"]);

        state.set_filter(ClipboardFilter::Pinned);
        let ids = |state: &ClipboardListState| -> Vec<u64> {
            state.visible_items().iter().map(|item| item.id).collect()
        };
        assert_eq!(ids(&state), vec![1, 2]);

        state.set_source_app_filter(Some("Chrome".into()));
        assert_eq!(ids(&state), vec![1]);
        state.set_search("missing");
        assert!(ids(&state).is_empty());
        assert_eq!(state.selected, None);
        state.set_search("hello");
        assert_eq!(ids(&state), vec![1]);

        state.set_filter(ClipboardFilter::All);
        state.set_source_app_filter(None);
        assert_eq!(ids(&state), vec![1, 2, 3, 5]);
        state.set_source_app_filter(Some("  ".into()));
        assert_eq!(state.source_app_filter, None);
        state.set_search("");
        state.set_source_app_filter(Some("VS Code".into()));
        assert_eq!(ids(&state), vec![2, 4]);
        state.set_filter(ClipboardFilter::Text);
        assert_eq!(ids(&state), vec![4]);
        state.set_search("hello");
        assert!(ids(&state).is_empty());
    }

    #[test]
    fn source_apps_are_deduplicated_and_sorted_case_insensitively() {
        let mut a = item(1, ClipboardKind::Text, "a");
        a.source_app = "chrome".into();
        let mut b = item(2, ClipboardKind::Text, "b");
        b.source_app = "Chrome".into();
        let mut c = item(3, ClipboardKind::Text, "c");
        c.source_app = "Notepad".into();
        let mut d = item(4, ClipboardKind::Text, "d");
        d.source_app = "chrome".into();
        let mut state = ClipboardListState::new();
        state.set_items(vec![a, b, c, d]);
        assert_eq!(state.source_apps(), vec!["chrome", "Chrome", "Notepad"]);
    }

    #[test]
    fn search_matches_chinese_preview_and_text_by_full_pinyin_and_initials() {
        let mut report = item(1, ClipboardKind::Text, "年度报告");
        report.text = Some("年度报告 Hello World".into());
        let mut detail_only = item(2, ClipboardKind::Text, "plain preview");
        detail_only.text = Some("微信聊天记录".into());
        let mut mixed = item(3, ClipboardKind::Text, "Hello 世界");
        mixed.source_app = "Visual Studio Code".into();
        let unrelated = item(4, ClipboardKind::Text, "abcdef");

        let mut state = ClipboardListState::new();
        state.set_items(vec![report, detail_only, mixed, unrelated]);
        let ids = |state: &ClipboardListState| -> Vec<u64> {
            state.visible_items().iter().map(|item| item.id).collect()
        };

        // Preview initials and full pinyin, case-insensitive.
        state.set_search("ndbg");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("NDBG");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("niandubaogao");
        assert_eq!(ids(&state), vec![1]);

        // Text-only field pinyin (preview is ASCII).
        state.set_search("wx");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("weixin");
        assert_eq!(ids(&state), vec![2]);

        // Mixed ASCII + CJK preview.
        state.set_search("sj");
        assert_eq!(ids(&state), vec![3]);
        state.set_search("shijie");
        assert_eq!(ids(&state), vec![3]);

        // Multi-word search still requires every term to match, mixing
        // substring and pinyin hits.
        state.set_search("ndbg hello");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("hello niandu");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("ndbg zzz");
        assert!(ids(&state).is_empty());
        state.set_search("niandu wx");
        assert!(ids(&state).is_empty());

        // Unrelated pinyin never matches.
        state.set_search("wz");
        assert!(ids(&state).is_empty());
        state.set_search("abcx");
        assert!(ids(&state).is_empty());

        // Chinese terms stay literal substring matches: no homophone fallback.
        state.set_search("年度");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("微信");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("威信");
        assert!(ids(&state).is_empty());
    }

    #[test]
    fn search_matches_source_app_by_pinyin_and_combines_with_filters() {
        let mut source_only = item(1, ClipboardKind::Text, "copy text");
        source_only.source_app = "微信".into();
        source_only.pinned = true;
        let mut other = item(2, ClipboardKind::Image, "年度报告截图");
        other.source_app = "记事本".into();
        let plain = item(3, ClipboardKind::Text, "微信");

        let mut state = ClipboardListState::new();
        state.set_items(vec![source_only, other, plain]);
        let ids = |state: &ClipboardListState| -> Vec<u64> {
            state.visible_items().iter().map(|item| item.id).collect()
        };

        // source_app pinyin: item 1 preview is ASCII, source_app is "微信".
        state.set_search("wx");
        assert_eq!(ids(&state), vec![1, 3]);
        state.set_search("weixin");
        assert_eq!(ids(&state), vec![1, 3]);
        state.set_search("jsb");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("jishiben");
        assert_eq!(ids(&state), vec![2]);

        // Kind filter combines with pinyin search.
        state.set_search("wx");
        state.set_filter(ClipboardFilter::Text);
        assert_eq!(ids(&state), vec![1, 3]);
        state.set_filter(ClipboardFilter::Image);
        assert!(ids(&state).is_empty());
        state.set_search("jishiben");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("ndbg");
        assert_eq!(ids(&state), vec![2]);

        // Pinned filter combines with pinyin search.
        state.set_filter(ClipboardFilter::Pinned);
        assert!(ids(&state).is_empty());
        state.set_search("wx");
        assert_eq!(ids(&state), vec![1]);

        // source_app filter combines with pinyin search.
        state.set_filter(ClipboardFilter::All);
        state.set_source_app_filter(Some("记事本".into()));
        state.set_search("jishiben");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("wx");
        assert!(ids(&state).is_empty());
    }
}
