//! UI-independent launcher contracts shared with the native host.
//!
//! This module deliberately has no GPUI or Win32 dependencies. The host remains
//! responsible for querying indexes and activating rows; this model owns only
//! presentation state and the visibility decision after a host response.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::ops::Range;

pub const DEFAULT_VISIBLE_ROWS: usize = 8;
pub const LOCAL_CALC_ACTION: &str = "copy_result";
pub const LOCAL_WEB_ACTION: &str = "web_search";
pub const FILE_SEARCH_DEBOUNCE_MS: u64 = 120;
pub const SEARCH_FILES_DEFAULT_LIMIT: u32 = 60;
pub const PREVIEW_DEFAULT_MAX_CHARS: u32 = 24_000;

/// A launcher result row. Field names mirror `search::LauncherRow` in C++.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherRow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub icon_path: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub rule_id: String,
    #[serde(default)]
    pub result_type: String,
    #[serde(default)]
    pub clip_id: u64,
    #[serde(default)]
    pub action_data: Value,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified_unix_ms: i64,
    #[serde(default)]
    pub is_directory: bool,
    #[serde(default)]
    pub extension: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub content_match: bool,
    #[serde(default)]
    pub snippets: Vec<LauncherSnippet>,
    #[serde(default)]
    pub has_preview: bool,
    #[serde(default)]
    pub source: String,
}

/// One content-search hit line. `match_offset`/`match_length` are UTF-16 code
/// unit offsets into `line_content`, matching the native content index contract.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSnippet {
    #[serde(default)]
    pub line_number: u32,
    #[serde(default)]
    pub line_content: String,
    #[serde(default)]
    pub match_offset: u32,
    #[serde(default)]
    pub match_length: u32,
}

/// The complete host response. The host must not truncate this to the visible
/// window; `LauncherListState` handles scrolling over all returned rows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherQueryResult {
    #[serde(default)]
    pub rows: Vec<LauncherRow>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub everything_available: bool,
    #[serde(default)]
    pub routes_to_everything: bool,
}

/// Selection and scrolling state over the complete launcher result set.
#[derive(Debug, Clone)]
pub struct LauncherListState {
    rows: Vec<LauncherRow>,
    selected: Option<usize>,
    scroll_offset: usize,
    visible_rows: usize,
}

impl Default for LauncherListState {
    fn default() -> Self {
        Self::new()
    }
}

impl LauncherListState {
    pub fn new() -> Self {
        Self::with_visible_rows(DEFAULT_VISIBLE_ROWS)
    }

    pub fn with_visible_rows(visible_rows: usize) -> Self {
        Self {
            rows: Vec::new(),
            selected: None,
            scroll_offset: 0,
            visible_rows: visible_rows.max(1),
        }
    }

    /// Replace the complete result set and select its first row.
    pub fn set_rows(&mut self, rows: Vec<LauncherRow>) {
        self.rows = rows;
        self.selected = if self.rows.is_empty() { None } else { Some(0) };
        self.scroll_offset = 0;
    }

    pub fn rows(&self) -> &[LauncherRow] {
        &self.rows
    }

    /// Update the pinned flag for one row without reordering the current list.
    pub fn set_row_pinned(&mut self, index: usize, pinned: bool) -> bool {
        let Some(row) = self.rows.get_mut(index) else {
            return false;
        };
        row.pinned = pinned;
        true
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_row(&self) -> Option<&LauncherRow> {
        self.selected.and_then(|index| self.rows.get(index))
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn visible_rows(&self) -> usize {
        self.visible_rows
    }

    /// Move the scroll viewport without changing the selected row. Used by the
    /// grid view to keep its first visible card aligned to a full row.
    pub fn set_scroll_offset(&mut self, offset: usize) {
        let max_offset = self.rows.len().saturating_sub(self.visible_rows);
        self.scroll_offset = offset.min(max_offset);
        self.ensure_selected_visible();
    }

    /// Resize the viewport while keeping the current selection visible.
    pub fn set_visible_rows(&mut self, visible_rows: usize) {
        self.visible_rows = visible_rows.max(1);
        self.ensure_selected_visible();
    }

    /// Select an absolute row index, clamping it to the result set.
    pub fn select(&mut self, index: usize) {
        if self.rows.is_empty() {
            self.selected = None;
            self.scroll_offset = 0;
            return;
        }
        self.selected = Some(index.min(self.rows.len() - 1));
        self.ensure_selected_visible();
    }

    pub fn move_up(&mut self) {
        self.move_by(-1);
    }

    pub fn move_down(&mut self) {
        self.move_by(1);
    }

    pub fn page_up(&mut self) {
        self.move_page(false);
    }

    pub fn page_down(&mut self) {
        self.move_page(true);
    }

    pub fn home(&mut self) {
        self.select(0);
    }

    pub fn end(&mut self) {
        self.select(self.rows.len().saturating_sub(1));
    }

    /// The rows currently occupying the visible window.
    pub fn visible_slice(&self) -> &[LauncherRow] {
        let end = self
            .scroll_offset
            .saturating_add(self.visible_rows)
            .min(self.rows.len());
        self.rows.get(self.scroll_offset..end).unwrap_or(&[])
    }

    fn move_by(&mut self, delta: isize) {
        let Some(current) = self.selected else {
            return;
        };
        let last = self.rows.len().saturating_sub(1) as isize;
        self.select((current as isize).saturating_add(delta).clamp(0, last) as usize);
    }

    fn move_page(&mut self, forward: bool) {
        if self.rows.is_empty() {
            return;
        }
        let page = self.visible_rows;
        let previous_offset = self.scroll_offset;
        if forward {
            self.move_by(page as isize);
        } else {
            self.move_by(-(page as isize));
        }
        let max_offset = self.rows.len().saturating_sub(page);
        self.scroll_offset = if forward {
            previous_offset.saturating_add(page).min(max_offset)
        } else {
            previous_offset.saturating_sub(page)
        };
        self.ensure_selected_visible();
    }

    fn ensure_selected_visible(&mut self) {
        let Some(selected) = self.selected else {
            self.scroll_offset = 0;
            return;
        };
        if selected < self.scroll_offset {
            self.scroll_offset = selected;
        } else if selected >= self.scroll_offset.saturating_add(self.visible_rows) {
            self.scroll_offset = selected + 1 - self.visible_rows;
        }
        let max_offset = self.rows.len().saturating_sub(self.visible_rows);
        self.scroll_offset = self.scroll_offset.min(max_offset);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherCategory {
    #[default]
    App,
    All,
    Bookmark,
    File,
}

impl LauncherCategory {
    pub const ALL: [Self; 4] = [Self::App, Self::All, Self::Bookmark, Self::File];
    pub const CHIPS: [Self; 4] = [Self::All, Self::App, Self::File, Self::Bookmark];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::All => "all",
            Self::Bookmark => "bookmark",
            Self::File => "file",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == value)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::App => "应用",
            Self::File => "文件",
            Self::Bookmark => "书签",
        }
    }

    pub fn next(self) -> Self {
        let chips = Self::CHIPS;
        let index = chips
            .iter()
            .position(|category| *category == self)
            .unwrap_or(0);
        chips[(index + 1) % chips.len()]
    }

    pub fn previous(self) -> Self {
        let chips = Self::CHIPS;
        let index = chips
            .iter()
            .position(|category| *category == self)
            .unwrap_or(0);
        chips[(index + chips.len() - 1) % chips.len()]
    }
}

/// A query is sent to the host for index/category routing. Ctrl+Enter is the
/// explicit Everything request and preserves the input text verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherQueryRequest<'a> {
    Host {
        query: &'a str,
        category: LauncherCategory,
    },
    Everything {
        query: &'a str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherEmptyHint {
    RecentApps,
    TypeFileOrPath,
    SearchEverything,
    EverythingUnavailable,
    NoMatches,
}

/// Query text and the last complete host result.
///
/// Editing input resets selection immediately but retains the old complete
/// result until a newer host response arrives. This prevents an empty flicker
/// and avoids treating an in-flight query as an empty result set.
#[derive(Debug, Clone)]
pub struct LauncherQueryState {
    query: String,
    category: LauncherCategory,
    result: Option<LauncherQueryResult>,
    list: LauncherListState,
}

impl Default for LauncherQueryState {
    fn default() -> Self {
        Self::new()
    }
}

impl LauncherQueryState {
    pub fn new() -> Self {
        Self::with_category(LauncherCategory::default())
    }

    pub fn with_category(category: LauncherCategory) -> Self {
        Self {
            query: String::new(),
            category,
            result: None,
            list: LauncherListState::new(),
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn category(&self) -> LauncherCategory {
        self.category
    }

    pub fn result(&self) -> Option<&LauncherQueryResult> {
        self.result.as_ref()
    }

    pub fn list(&self) -> &LauncherListState {
        &self.list
    }

    pub fn list_mut(&mut self) -> &mut LauncherListState {
        &mut self.list
    }

    /// Update input without discarding the last complete result.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.list.home();
    }

    pub fn set_category(&mut self, category: LauncherCategory) {
        self.category = category;
        self.list.home();
    }

    pub fn query_request(&self) -> LauncherQueryRequest<'_> {
        LauncherQueryRequest::Host {
            query: &self.query,
            category: self.category,
        }
    }

    /// Ctrl+Enter/direct Everything request. The host performs any platform
    /// query sanitization; the model must not trim or rewrite user input.
    pub fn everything_request(&self) -> LauncherQueryRequest<'_> {
        LauncherQueryRequest::Everything { query: &self.query }
    }

    pub fn apply_result(&mut self, result: LauncherQueryResult) {
        self.list.set_rows(result.rows.clone());
        self.result = Some(result);
    }

    /// Apply the host's authoritative pinned flag to the current local row.
    pub fn set_row_pinned(&mut self, index: usize, pinned: bool) -> bool {
        let list_updated = self.list.set_row_pinned(index, pinned);
        let result_updated = self
            .result
            .as_mut()
            .and_then(|result| result.rows.get_mut(index))
            .map(|row| {
                row.pinned = pinned;
            })
            .is_some();
        list_updated || result_updated
    }

    pub fn empty_hint(&self) -> Option<LauncherEmptyHint> {
        let result = self.result.as_ref()?;
        if !result.rows.is_empty() {
            return None;
        }
        if result.routes_to_everything {
            return Some(if result.everything_available {
                LauncherEmptyHint::SearchEverything
            } else {
                LauncherEmptyHint::EverythingUnavailable
            });
        }
        if self.query.trim().is_empty() {
            return Some(match self.category {
                LauncherCategory::File => LauncherEmptyHint::TypeFileOrPath,
                LauncherCategory::App | LauncherCategory::All => LauncherEmptyHint::RecentApps,
                LauncherCategory::Bookmark => LauncherEmptyHint::NoMatches,
            });
        }
        Some(LauncherEmptyHint::NoMatches)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LauncherActivationStatus {
    #[serde(alias = "Activated")]
    Activated,
    #[serde(alias = "Failed")]
    Failed,
    #[default]
    #[serde(alias = "NoOp", alias = "noop", alias = "no-op")]
    NoOp,
    #[serde(alias = "NotFound", alias = "not_found")]
    NotFound,
    #[serde(alias = "HostRequired", alias = "host_required")]
    HostRequired,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherActivationResult {
    #[serde(default)]
    pub status: LauncherActivationStatus,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub should_hide: bool,
    #[serde(default)]
    pub message: String,
}

/// Match the native host's visibility policy.
///
/// Everything and legacy failures keep the search UI open, including Ctrl+Enter
/// failures. `paste` remains host-owned: its result only supplies the host's
/// `shouldHide` decision and never performs clipboard work in this model.
pub fn should_hide_after_activation(result: &LauncherActivationResult) -> bool {
    if matches!(
        result.status,
        LauncherActivationStatus::NoOp | LauncherActivationStatus::NotFound
    ) {
        return false;
    }
    if matches!(result.action.as_str(), "everything" | "legacy") {
        return result.status == LauncherActivationStatus::Activated;
    }
    result.should_hide
}

/// Parse a host activation response using the same camelCase DTO contract as
/// query results.
pub fn parse_activation_result(json: &str) -> Result<LauncherActivationResult, serde_json::Error> {
    serde_json::from_str(json)
}

/// The local action attached to a synthetic result row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherLocalAction {
    CopyResult { value: String },
    WebSearch { query: String },
}

/// A result computed entirely in the UI before/without host search.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherLocalResult {
    pub row: LauncherRow,
    pub action: LauncherLocalAction,
}

/// Recognize local calculator, unit-conversion and web-search queries.
///
/// Returning `None` means the query should be sent to the host search flow.
pub fn evaluate_local_query(query: &str) -> Option<LauncherLocalResult> {
    let trimmed = query.trim();
    if let Some(rest) = trimmed.strip_prefix('?') {
        let keyword = rest.trim();
        if keyword.is_empty() {
            return None;
        }
        return Some(web_search_result(keyword));
    }

    let explicit = trimmed.strip_prefix('=');
    if let Some(rest) = explicit {
        let expression = rest.trim();
        if expression.is_empty() {
            return None;
        }
        if let Some(formatted) = parse_unit_conversion(expression) {
            return Some(calculator_result(formatted.clone(), formatted, expression));
        }
        return evaluate_expression(expression)
            .map(|value| format_number(value))
            .map(|formatted| calculator_result(formatted.clone(), formatted, expression));
    }

    if let Some(formatted) = parse_unit_conversion(trimmed) {
        return Some(calculator_result(formatted.clone(), formatted, trimmed));
    }
    if looks_like_expression(trimmed) {
        if let Some(value) = evaluate_expression(trimmed) {
            let formatted = format_number(value);
            return Some(calculator_result(formatted.clone(), formatted, trimmed));
        }
    }
    None
}

fn calculator_result(value: String, formatted: String, expression: &str) -> LauncherLocalResult {
    let subtitle = if expression.is_empty() {
        "计算结果".to_owned()
    } else {
        format!("计算结果 · {expression}")
    };
    LauncherLocalResult {
        row: LauncherRow {
            id: "local:calc".into(),
            title: formatted,
            subtitle,
            path: expression.to_owned(),
            action: LOCAL_CALC_ACTION.into(),
            result_type: "calculator".into(),
            action_data: serde_json::json!({
                "value": value,
                "expression": expression,
            }),
            ..Default::default()
        },
        action: LauncherLocalAction::CopyResult { value },
    }
}

fn web_search_result(keyword: &str) -> LauncherLocalResult {
    LauncherLocalResult {
        row: LauncherRow {
            id: "local:web".into(),
            title: "搜索网页".into(),
            subtitle: keyword.to_owned(),
            path: keyword.to_owned(),
            action: LOCAL_WEB_ACTION.into(),
            result_type: "web".into(),
            action_data: serde_json::json!({ "query": keyword }),
            ..Default::default()
        },
        action: LauncherLocalAction::WebSearch {
            query: keyword.to_owned(),
        },
    }
}

fn looks_like_expression(expression: &str) -> bool {
    let trimmed = expression.trim();
    if trimmed.is_empty() || !trimmed.chars().any(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_function = ["sqrt(", "abs(", "round("]
        .iter()
        .any(|name| lower.contains(name));
    let has_operator = trimmed
        .chars()
        .any(|ch| matches!(ch, '+' | '-' | '*' | '/' | '^' | '%' | ')'));
    if !has_function && !has_operator {
        return false;
    }
    trimmed.chars().all(|ch| {
        ch.is_ascii_digit()
            || ch.is_ascii_alphabetic()
            || ch.is_whitespace()
            || matches!(ch, '.' | '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')')
    })
}

/// Evaluate a small arithmetic expression without external dependencies.
pub fn evaluate_expression(expression: &str) -> Option<f64> {
    if expression.len() > 512 {
        return None;
    }
    let mut parser = ExprParser {
        chars: expression.chars().collect(),
        position: 0,
    };
    let value = parser.parse_add_sub()?;
    parser.skip_whitespace();
    if parser.position != parser.chars.len() || !value.is_finite() {
        None
    } else {
        Some(value)
    }
}

struct ExprParser {
    chars: Vec<char>,
    position: usize,
}

impl ExprParser {
    fn skip_whitespace(&mut self) {
        while self
            .chars
            .get(self.position)
            .is_some_and(|ch| ch.is_whitespace())
        {
            self.position += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_whitespace();
        self.chars.get(self.position).copied()
    }

    fn parse_add_sub(&mut self) -> Option<f64> {
        let mut value = self.parse_mul_div()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.position += 1;
                    value += self.parse_mul_div()?;
                }
                Some('-') => {
                    self.position += 1;
                    value -= self.parse_mul_div()?;
                }
                _ => break,
            }
            if !value.is_finite() {
                return None;
            }
        }
        Some(value)
    }

    fn parse_mul_div(&mut self) -> Option<f64> {
        let mut value = self.parse_unary()?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.position += 1;
                    value *= self.parse_unary()?;
                }
                Some('/') => {
                    self.position += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return None;
                    }
                    value /= divisor;
                }
                Some('%') => {
                    self.position += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return None;
                    }
                    value %= divisor;
                }
                _ => break,
            }
            if !value.is_finite() {
                return None;
            }
        }
        Some(value)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some('+') => {
                self.position += 1;
                self.parse_unary()
            }
            Some('-') => {
                self.position += 1;
                self.parse_unary().map(|value| -value)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_primary()?;
        if self.peek() == Some('^') {
            self.position += 1;
            let exponent = self.parse_unary()?;
            let value = base.powf(exponent);
            value.is_finite().then_some(value)
        } else {
            Some(base)
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => {
                self.position += 1;
                let value = self.parse_add_sub()?;
                if self.peek() != Some(')') {
                    return None;
                }
                self.position += 1;
                Some(value)
            }
            '0'..='9' | '.' => self.parse_number(),
            ch if ch.is_ascii_alphabetic() => self.parse_function(),
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.position;
        let mut seen_digit = false;
        let mut seen_dot = false;
        while let Some(ch) = self.chars.get(self.position).copied() {
            if ch.is_ascii_digit() {
                seen_digit = true;
                self.position += 1;
            } else if ch == '.' && !seen_dot {
                seen_dot = true;
                self.position += 1;
            } else {
                break;
            }
        }
        if !seen_digit {
            return None;
        }
        let text: String = self.chars[start..self.position].iter().collect();
        text.parse::<f64>().ok().filter(|value| value.is_finite())
    }

    fn parse_function(&mut self) -> Option<f64> {
        let start = self.position;
        while self
            .chars
            .get(self.position)
            .is_some_and(|ch| ch.is_ascii_alphabetic())
        {
            self.position += 1;
        }
        let name: String = self.chars[start..self.position].iter().collect();
        let name = name.to_ascii_lowercase();
        if self.peek() != Some('(') {
            return None;
        }
        self.position += 1;
        let argument = self.parse_add_sub()?;
        if self.peek() != Some(')') {
            return None;
        }
        self.position += 1;
        match name.as_str() {
            "sqrt" if argument >= 0.0 => Some(argument.sqrt()),
            "abs" => Some(argument.abs()),
            "round" => Some(argument.round()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Meter,
    Kilometer,
    Centimeter,
    Millimeter,
    Mile,
    Foot,
    Inch,
    Kilogram,
    Gram,
    Pound,
    Ounce,
    Celsius,
    Fahrenheit,
    Kelvin,
    Byte,
    Kilobyte,
    Megabyte,
    Gigabyte,
    Terabyte,
    Second,
    Minute,
    Hour,
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnitDimension {
    Length,
    Mass,
    Temperature,
    Data,
    Time,
}

fn parse_unit_token(token: &str) -> Option<Unit> {
    let unit = match token.trim().to_ascii_lowercase().as_str() {
        "m" => Unit::Meter,
        "km" => Unit::Kilometer,
        "cm" => Unit::Centimeter,
        "mm" => Unit::Millimeter,
        "mi" => Unit::Mile,
        "ft" => Unit::Foot,
        "in" => Unit::Inch,
        "kg" => Unit::Kilogram,
        "g" => Unit::Gram,
        "lb" => Unit::Pound,
        "oz" => Unit::Ounce,
        "c" => Unit::Celsius,
        "f" => Unit::Fahrenheit,
        "k" => Unit::Kelvin,
        "b" => Unit::Byte,
        "kb" => Unit::Kilobyte,
        "mb" => Unit::Megabyte,
        "gb" => Unit::Gigabyte,
        "tb" => Unit::Terabyte,
        "s" => Unit::Second,
        "min" => Unit::Minute,
        "h" => Unit::Hour,
        "day" => Unit::Day,
        _ => return None,
    };
    Some(unit)
}

fn unit_dimension(unit: Unit) -> UnitDimension {
    match unit {
        Unit::Meter
        | Unit::Kilometer
        | Unit::Centimeter
        | Unit::Millimeter
        | Unit::Mile
        | Unit::Foot
        | Unit::Inch => UnitDimension::Length,
        Unit::Kilogram | Unit::Gram | Unit::Pound | Unit::Ounce => UnitDimension::Mass,
        Unit::Celsius | Unit::Fahrenheit | Unit::Kelvin => UnitDimension::Temperature,
        Unit::Byte | Unit::Kilobyte | Unit::Megabyte | Unit::Gigabyte | Unit::Terabyte => {
            UnitDimension::Data
        }
        Unit::Second | Unit::Minute | Unit::Hour | Unit::Day => UnitDimension::Time,
    }
}

fn unit_display(unit: Unit) -> &'static str {
    match unit {
        Unit::Celsius => "°C",
        Unit::Fahrenheit => "°F",
        Unit::Kelvin => "K",
        Unit::Meter => "m",
        Unit::Kilometer => "km",
        Unit::Centimeter => "cm",
        Unit::Millimeter => "mm",
        Unit::Mile => "mi",
        Unit::Foot => "ft",
        Unit::Inch => "in",
        Unit::Kilogram => "kg",
        Unit::Gram => "g",
        Unit::Pound => "lb",
        Unit::Ounce => "oz",
        Unit::Byte => "b",
        Unit::Kilobyte => "kb",
        Unit::Megabyte => "mb",
        Unit::Gigabyte => "gb",
        Unit::Terabyte => "tb",
        Unit::Second => "s",
        Unit::Minute => "min",
        Unit::Hour => "h",
        Unit::Day => "day",
    }
}

fn unit_factor(unit: Unit) -> f64 {
    match unit {
        Unit::Meter => 1.0,
        Unit::Kilometer => 1_000.0,
        Unit::Centimeter => 0.01,
        Unit::Millimeter => 0.001,
        Unit::Mile => 1_609.344,
        Unit::Foot => 0.3048,
        Unit::Inch => 0.0254,
        Unit::Kilogram => 1.0,
        Unit::Gram => 0.001,
        Unit::Pound => 0.453_592_37,
        Unit::Ounce => 0.028_349_523_125,
        Unit::Byte => 1.0,
        Unit::Kilobyte => 1024.0,
        Unit::Megabyte => 1024.0 * 1024.0,
        Unit::Gigabyte => 1024.0 * 1024.0 * 1024.0,
        Unit::Terabyte => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        Unit::Second => 1.0,
        Unit::Minute => 60.0,
        Unit::Hour => 3_600.0,
        Unit::Day => 86_400.0,
        Unit::Celsius | Unit::Fahrenheit | Unit::Kelvin => 1.0,
    }
}

fn convert_unit(value: f64, from: Unit, to: Unit) -> Option<f64> {
    if unit_dimension(from) != unit_dimension(to) {
        return None;
    }
    let result = if unit_dimension(from) == UnitDimension::Temperature {
        let celsius = match from {
            Unit::Celsius => value,
            Unit::Fahrenheit => (value - 32.0) * 5.0 / 9.0,
            Unit::Kelvin => value - 273.15,
            _ => return None,
        };
        match to {
            Unit::Celsius => celsius,
            Unit::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
            Unit::Kelvin => celsius + 273.15,
            _ => return None,
        }
    } else {
        value * unit_factor(from) / unit_factor(to)
    };
    result.is_finite().then_some(result)
}

fn parse_unit_conversion(query: &str) -> Option<String> {
    let trimmed = query.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let separator = tokens
        .iter()
        .position(|token| token.eq_ignore_ascii_case("to"))?;
    if separator == 0 || separator + 2 != tokens.len() {
        return None;
    }
    let to = parse_unit_token(tokens[separator + 1])?;
    let left = tokens[..separator].join(" ");
    let (value, from) = parse_value_and_unit(&left)?;
    let converted = convert_unit(value, from, to)?;
    let formatted = format_number(converted);
    let display = format!("{formatted} {}", unit_display(to));
    Some(display)
}

fn parse_value_and_unit(input: &str) -> Option<(f64, Unit)> {
    let parts: Vec<&str> = input.split_whitespace().collect();
    match parts.as_slice() {
        [value, unit] => {
            let value = value
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())?;
            Some((value, parse_unit_token(unit)?))
        }
        [joined] => {
            let chars: Vec<char> = joined.chars().collect();
            let mut end = 0;
            if chars.first().is_some_and(|ch| matches!(ch, '+' | '-')) {
                end = 1;
            }
            let mut seen_digit = false;
            while let Some(ch) = chars.get(end).copied() {
                if ch.is_ascii_digit() {
                    seen_digit = true;
                    end += 1;
                } else if ch == '.' {
                    end += 1;
                } else {
                    break;
                }
            }
            if !seen_digit || end >= chars.len() {
                return None;
            }
            let value: f64 = chars[..end]
                .iter()
                .collect::<String>()
                .parse()
                .ok()
                .filter(|value: &f64| value.is_finite())?;
            let unit: String = chars[end..].iter().collect();
            Some((value, parse_unit_token(&unit)?))
        }
        _ => None,
    }
}

fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let value = if value == 0.0 { 0.0 } else { value };
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 && rounded.abs() < 1e15 {
        return format!("{rounded:.0}");
    }
    if value != 0.0 && value.abs() < 1e-6 {
        return format!("{value:.6e}");
    }
    let mut formatted = format!("{value:.6}");
    while formatted.contains('.') && formatted.ends_with('0') {
        formatted.pop();
    }
    if formatted.ends_with('.') {
        formatted.pop();
    }
    formatted
}

/// UI-level panel tabs. The host still only knows the four `LauncherCategory`
/// values; `Content` maps to the file category for local queries and uses the
/// dedicated `content` category for `launcher.searchFiles`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherTab {
    #[default]
    All,
    File,
    Content,
    App,
    Bookmark,
}

impl LauncherTab {
    pub const CHIPS: [Self; 5] = [
        Self::All,
        Self::File,
        Self::Content,
        Self::App,
        Self::Bookmark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::File => "文件",
            Self::Content => "内容",
            Self::App => "应用",
            Self::Bookmark => "书签",
        }
    }

    /// `launcher.searchFiles` category, or `None` when the tab never searches files.
    pub fn search_category(self) -> Option<&'static str> {
        match self {
            Self::All => Some("all"),
            Self::File => Some("file"),
            Self::Content => Some("content"),
            Self::App | Self::Bookmark => None,
        }
    }

    pub fn host_category(self) -> LauncherCategory {
        match self {
            Self::All => LauncherCategory::All,
            Self::File | Self::Content => LauncherCategory::File,
            Self::App => LauncherCategory::App,
            Self::Bookmark => LauncherCategory::Bookmark,
        }
    }

    pub fn from_host_category(category: LauncherCategory) -> Self {
        match category {
            LauncherCategory::All => Self::All,
            LauncherCategory::File => Self::File,
            LauncherCategory::App => Self::App,
            LauncherCategory::Bookmark => Self::Bookmark,
        }
    }

    pub fn next(self) -> Self {
        let chips = Self::CHIPS;
        let index = chips.iter().position(|tab| *tab == self).unwrap_or(0);
        chips[(index + 1) % chips.len()]
    }

    pub fn previous(self) -> Self {
        let chips = Self::CHIPS;
        let index = chips.iter().position(|tab| *tab == self).unwrap_or(0);
        chips[(index + chips.len() - 1) % chips.len()]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherFileKind {
    #[default]
    All,
    Folder,
    Doc,
    Image,
    Video,
    Audio,
    Archive,
    Code,
    Content,
}

impl LauncherFileKind {
    pub const ALL: [Self; 9] = [
        Self::All,
        Self::Folder,
        Self::Doc,
        Self::Image,
        Self::Video,
        Self::Audio,
        Self::Archive,
        Self::Code,
        Self::Content,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Folder => "folder",
            Self::Doc => "doc",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Archive => "archive",
            Self::Code => "code",
            Self::Content => "content",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "不限",
            Self::Folder => "文件夹",
            Self::Doc => "文档",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
            Self::Archive => "压缩包",
            Self::Code => "代码",
            Self::Content => "全文",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherTimeFilter {
    #[default]
    Any,
    Today,
    Days7,
    Days30,
    Year,
}

impl LauncherTimeFilter {
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::Today,
        Self::Days7,
        Self::Days30,
        Self::Year,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Today => "today",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Year => "year",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "不限",
            Self::Today => "今天",
            Self::Days7 => "7 天内",
            Self::Days30 => "30 天内",
            Self::Year => "一年内",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL
            .into_iter()
            .find(|filter| filter.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherSizeFilter {
    #[default]
    Any,
    Small,
    Medium,
    Large,
}

impl LauncherSizeFilter {
    pub const ALL: [Self; 4] = [Self::Any, Self::Small, Self::Medium, Self::Large];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "不限",
            Self::Small => "小 (< 1 MB)",
            Self::Medium => "中 (1–100 MB)",
            Self::Large => "大 (> 100 MB)",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL
            .into_iter()
            .find(|filter| filter.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherSort {
    #[default]
    Relevance,
    Name,
    Date,
    Size,
    Type,
}

impl LauncherSort {
    pub const ALL: [Self; 5] = [
        Self::Relevance,
        Self::Name,
        Self::Date,
        Self::Size,
        Self::Type,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Name => "name",
            Self::Date => "date",
            Self::Size => "size",
            Self::Type => "type",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Relevance => "相关度",
            Self::Name => "名称",
            Self::Date => "修改时间",
            Self::Size => "大小",
            Self::Type => "类型",
        }
    }

    pub fn default_dir(self) -> LauncherSortDir {
        match self {
            Self::Name | Self::Type => LauncherSortDir::Asc,
            Self::Relevance | Self::Date | Self::Size => LauncherSortDir::Desc,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherSortDir {
    Asc,
    #[default]
    Desc,
}

impl LauncherSortDir {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Asc => "升序",
            Self::Desc => "降序",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// Ctrl+S sort cycle: relevance → modified (newest first) → modified (oldest
/// first) → relevance. Any other active sort returns to relevance.
pub fn next_quick_sort(
    sort: LauncherSort,
    sort_dir: LauncherSortDir,
) -> (LauncherSort, LauncherSortDir) {
    match (sort, sort_dir) {
        (LauncherSort::Relevance, _) => (LauncherSort::Date, LauncherSortDir::Desc),
        (LauncherSort::Date, LauncherSortDir::Desc) => (LauncherSort::Date, LauncherSortDir::Asc),
        _ => (LauncherSort::Relevance, LauncherSortDir::Desc),
    }
}

/// Alt/Ctrl+1..9 target relative to the first visible row.
pub fn quick_switch_index(scroll_offset: usize, digit: u32) -> Option<usize> {
    if (1..=9).contains(&digit) {
        Some(scroll_offset + digit as usize - 1)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LauncherViewMode {
    #[default]
    List,
    Grid,
}

impl LauncherViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::List => "列表",
            Self::Grid => "大图",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::List => Self::Grid,
            Self::Grid => Self::List,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherSearchFilters {
    pub kind: LauncherFileKind,
    pub time: LauncherTimeFilter,
    pub size: LauncherSizeFilter,
    pub location: String,
    pub ext: String,
}

impl LauncherSearchFilters {
    pub fn is_default(&self) -> bool {
        self.kind == LauncherFileKind::All
            && self.time == LauncherTimeFilter::Any
            && self.size == LauncherSizeFilter::Any
            && self.location.trim().is_empty()
            && self.ext.trim().is_empty()
    }
}

pub const SEARCH_HISTORY_DEFAULT_LIMIT: u32 = 30;
pub const SEARCH_HISTORY_MAX_ITEMS: usize = 30;

/// One persisted launcher search-history entry returned by the host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherHistoryItem {
    #[serde(default)]
    pub search: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_search_date: Option<i64>,
}

/// Normalized `launcher.getHistory` response. Failures and malformed bodies
/// degrade to `success:false` with an empty list so the UI never blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherHistoryResponse {
    pub success: bool,
    pub history: Vec<LauncherHistoryItem>,
}

fn history_integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|value| i64::try_from(value).ok()))
            .or_else(|| number.as_f64().filter(|v| v.is_finite()).map(|v| v as i64)),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Trim terms, drop empty ones and de-duplicate case-insensitively while
/// keeping the host's recency order. The list is capped at the history page.
pub fn normalize_history_items(
    items: impl IntoIterator<Item = LauncherHistoryItem>,
) -> Vec<LauncherHistoryItem> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut item in items {
        item.search = item.search.trim().to_owned();
        if item.search.is_empty() {
            continue;
        }
        let key = item.search.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if item.search_count == Some(0) {
            item.search_count = None;
        }
        out.push(item);
        if out.len() >= SEARCH_HISTORY_MAX_ITEMS {
            break;
        }
    }
    out
}

/// Parse `launcher.getHistory` JSON leniently. `searchCount` and
/// `lastSearchDate` are optional; malformed entries are skipped.
pub fn parse_history_response(body: &Value) -> LauncherHistoryResponse {
    let Some(object) = body.as_object() else {
        return LauncherHistoryResponse::default();
    };
    let success = object
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !success {
        return LauncherHistoryResponse {
            success: false,
            history: Vec::new(),
        };
    }
    let mut items = Vec::new();
    if let Some(history) = object.get("history").and_then(Value::as_array) {
        for entry in history {
            let item = match entry {
                Value::String(search) => LauncherHistoryItem {
                    search: search.clone(),
                    ..Default::default()
                },
                Value::Object(map) => {
                    let search = map
                        .get("search")
                        .and_then(Value::as_str)
                        .or_else(|| map.get("query").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_owned();
                    LauncherHistoryItem {
                        search,
                        search_count: map
                            .get("searchCount")
                            .and_then(history_integer)
                            .and_then(|value| u64::try_from(value).ok()),
                        last_search_date: map.get("lastSearchDate").and_then(history_integer),
                    }
                }
                _ => continue,
            };
            items.push(item);
        }
    }
    LauncherHistoryResponse {
        success: true,
        history: normalize_history_items(items),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryDirection {
    /// Ctrl+Up: move to an older history entry.
    Older,
    /// Ctrl+Down: move back toward newer entries, then the original input.
    Newer,
}

/// Cycle state for Ctrl+Up/Ctrl+Down over the search history. The original
/// uncommitted input is captured on the first `Older` step and restored after
/// walking past the newest entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryCycleState {
    original_input: Option<String>,
    index: Option<usize>,
}

impl HistoryCycleState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.original_input = None;
        self.index = None;
    }

    pub fn is_browsing(&self) -> bool {
        self.index.is_some()
    }

    /// Clamp the cursor after the history list shrinks or is cleared.
    pub fn clamp(&mut self, history_len: usize) {
        if history_len == 0 {
            self.reset();
            return;
        }
        if let Some(index) = self.index {
            self.index = Some(index.min(history_len - 1));
        }
    }

    /// Apply one Ctrl+Up (`Older`) or Ctrl+Down (`Newer`) step. Returns the
    /// text to place in the input, or `None` when nothing should change.
    pub fn step(
        &mut self,
        direction: HistoryDirection,
        current_input: &str,
        history: &[LauncherHistoryItem],
    ) -> Option<String> {
        if history.is_empty() {
            return None;
        }
        match direction {
            HistoryDirection::Older => {
                let next = match self.index {
                    None => {
                        self.original_input = Some(current_input.to_owned());
                        0
                    }
                    Some(index) => (index + 1).min(history.len() - 1),
                };
                self.index = Some(next);
                Some(history[next].search.clone())
            }
            HistoryDirection::Newer => {
                let index = self.index?.min(history.len() - 1);
                if index == 0 {
                    self.index = None;
                    Some(self.original_input.take().unwrap_or_default())
                } else {
                    self.index = Some(index - 1);
                    Some(history[index - 1].search.clone())
                }
            }
        }
    }
}

/// True for queries that explicitly address the filesystem even outside the
/// file/content tabs: drive prefixes (`C:\`), UNC (`\\`), and relative roots.
pub fn is_file_query_prefix(query: &str) -> bool {
    let trimmed = query.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.starts_with('/')
        || trimmed.starts_with("./")
        || trimmed.starts_with("../")
        || trimmed.starts_with("~/")
        || trimmed == "~"
    {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/')
}

pub fn should_search_files(query: &str, tab: LauncherTab) -> bool {
    !query.trim().is_empty() && (tab.search_category().is_some() || is_file_query_prefix(query))
}

pub fn search_category_for(query: &str, tab: LauncherTab) -> &'static str {
    tab.search_category().unwrap_or_else(|| {
        if is_file_query_prefix(query) {
            "file"
        } else {
            "all"
        }
    })
}

pub fn search_files_params(
    query: &str,
    tab: LauncherTab,
    filters: &LauncherSearchFilters,
    sort: LauncherSort,
    sort_dir: LauncherSortDir,
    limit: u32,
    offset: u32,
) -> Value {
    serde_json::json!({
        "query": query,
        "category": search_category_for(query, tab),
        "filters": {
            "kind": filters.kind.as_str(),
            "time": filters.time.as_str(),
            "size": filters.size.as_str(),
            "location": filters.location,
            "ext": filters.ext,
        },
        "sort": sort.as_str(),
        "sortDir": sort_dir.as_str(),
        "limit": limit,
        "offset": offset,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSearchFilesResponse {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub rows: Vec<LauncherRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LauncherFileSearchStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Starting,
    Error(String),
}

impl LauncherFileSearchStatus {
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }

    pub fn is_starting(&self) -> bool {
        matches!(self, Self::Starting)
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(message) => Some(message),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherFileSearchState {
    pub status: LauncherFileSearchStatus,
    pub rows: Vec<LauncherRow>,
    pub has_more: bool,
    pub elapsed_ms: u64,
    pub available: bool,
    pub status_text: String,
    pub error: String,
}

impl LauncherFileSearchState {
    pub fn reset_loading(&mut self) {
        self.status = LauncherFileSearchStatus::Loading;
        self.rows.clear();
        self.has_more = false;
        self.elapsed_ms = 0;
        self.status_text.clear();
        self.error.clear();
    }

    pub fn reset_idle(&mut self) {
        *self = Self::default();
    }

    pub fn apply(&mut self, response: LauncherSearchFilesResponse) {
        self.available = response.available;
        self.status_text = response.status.clone();
        self.error = response.error.clone();
        self.elapsed_ms = response.elapsed_ms;
        self.has_more = response.has_more;
        self.status = classify_search_status(&response);
        self.rows = response.rows;
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.status = LauncherFileSearchStatus::Error(message.clone());
        self.error = message;
        self.rows.clear();
        self.has_more = false;
    }
}

pub fn classify_search_status(response: &LauncherSearchFilesResponse) -> LauncherFileSearchStatus {
    let error = response.error.trim();
    if !error.is_empty() {
        return LauncherFileSearchStatus::Error(error.to_owned());
    }
    if response.available {
        return LauncherFileSearchStatus::Ready;
    }
    let status = response.status.trim();
    let lower = status.to_ascii_lowercase();
    if lower.is_empty()
        || [
            "start", "index", "init", "loading", "warm", "prepar", "boot",
        ]
        .iter()
        .any(|keyword| lower.contains(keyword))
    {
        return LauncherFileSearchStatus::Starting;
    }
    if ["unavailable", "disabled", "stopped", "offline", "ready"]
        .iter()
        .any(|keyword| lower == *keyword)
    {
        return LauncherFileSearchStatus::Error("文件搜索服务不可用".to_owned());
    }
    LauncherFileSearchStatus::Error(status.to_owned())
}

/// Legacy `launcher.query` Everything placeholder rows are ignored now that
/// file results come from `launcher.searchFiles`.
pub fn is_legacy_everything_placeholder(row: &LauncherRow) -> bool {
    row.result_type.eq_ignore_ascii_case("everything")
        || row.action.eq_ignore_ascii_case("everything")
        || row.id == "everything"
        || row.id == "everything-help"
}

pub fn is_url_path(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("mailto:")
}

pub fn looks_like_file_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || is_url_path(trimmed) {
        return false;
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") || trimmed.starts_with('/') {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

pub fn is_file_like_row(row: &LauncherRow) -> bool {
    if matches!(row.action.as_str(), LOCAL_CALC_ACTION | LOCAL_WEB_ACTION) {
        return false;
    }
    let kind = row.kind.trim().to_ascii_lowercase();
    if !kind.is_empty() {
        return !matches!(
            kind.as_str(),
            "app" | "application" | "bookmark" | "url" | "web" | "calculator" | "calc"
        );
    }
    let result_type = row.result_type.trim().to_ascii_lowercase();
    let action = row.action.trim().to_ascii_lowercase();
    let combined = format!("{result_type} {action}");
    if combined.contains("bookmark")
        || combined.contains("url")
        || combined.contains("web")
        || combined.contains("calc")
    {
        return false;
    }
    if combined.contains("app") && !combined.contains("file") && !combined.contains("folder") {
        return false;
    }
    combined.contains("file")
        || combined.contains("folder")
        || combined.contains("directory")
        || combined.contains("content")
        || row.is_directory
        || row.has_preview
        || row.content_match
        || !row.snippets.is_empty()
        || !row.extension.trim().is_empty()
        || row.size > 0
        || row.modified_unix_ms > 0
        || looks_like_file_path(&row.path)
}

pub fn launcher_row_identity(row: &LauncherRow) -> String {
    if !row.id.trim().is_empty() {
        row.id.clone()
    } else if !row.path.trim().is_empty() {
        row.path.clone()
    } else {
        row.title.clone()
    }
}

fn extension_of(row: &LauncherRow) -> String {
    let extension = row
        .extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if !extension.is_empty() {
        return extension;
    }
    let path = row.path.trim().trim_matches('"');
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub fn effective_file_kind(row: &LauncherRow) -> LauncherFileKind {
    if row.is_directory {
        return LauncherFileKind::Folder;
    }
    if let Some(kind) = LauncherFileKind::parse(&row.kind.to_ascii_lowercase()) {
        if kind != LauncherFileKind::All {
            return kind;
        }
    }
    let extension = extension_of(row);
    match extension.as_str() {
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "markdown"
        | "rtf" | "odt" | "ods" | "odp" | "csv" | "epub" | "log" => LauncherFileKind::Doc,
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" | "avif" => LauncherFileKind::Image,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" => {
            LauncherFileKind::Video
        }
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "mid" | "midi" => {
            LauncherFileKind::Audio
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" | "tgz" => {
            LauncherFileKind::Archive
        }
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cc" | "cpp" | "cxx" | "h" | "hpp"
        | "hh" | "cs" | "java" | "kt" | "go" | "swift" | "php" | "rb" | "lua" | "json" | "toml"
        | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sql" | "sh" | "bash"
        | "zsh" | "ps1" | "bat" | "cmd" | "vue" | "svelte" | "dart" | "ini" | "cfg" | "conf"
        | "gradle" | "cmake" | "mk" | "proto" => LauncherFileKind::Code,
        _ => LauncherFileKind::All,
    }
}

pub fn row_has_content_match(row: &LauncherRow) -> bool {
    row.content_match
        || !row.snippets.is_empty()
        || row.kind.eq_ignore_ascii_case("content")
        || row.source.eq_ignore_ascii_case("content")
}

pub fn row_matches_kind(row: &LauncherRow, kind: LauncherFileKind) -> bool {
    match kind {
        LauncherFileKind::All => true,
        LauncherFileKind::Content => row_has_content_match(row),
        other => effective_file_kind(row) == other,
    }
}

fn time_cutoff_ms(time: LauncherTimeFilter, now_unix_ms: i64) -> Option<i64> {
    const DAY_MS: i64 = 86_400_000;
    match time {
        LauncherTimeFilter::Any => None,
        LauncherTimeFilter::Today => Some(now_unix_ms - now_unix_ms.rem_euclid(DAY_MS)),
        LauncherTimeFilter::Days7 => Some(now_unix_ms - 7 * DAY_MS),
        LauncherTimeFilter::Days30 => Some(now_unix_ms - 30 * DAY_MS),
        LauncherTimeFilter::Year => Some(now_unix_ms - 365 * DAY_MS),
    }
}

pub fn row_matches_filters(
    row: &LauncherRow,
    filters: &LauncherSearchFilters,
    now_unix_ms: i64,
) -> bool {
    if !row_matches_kind(row, filters.kind) {
        return false;
    }
    if let Some(cutoff) = time_cutoff_ms(filters.time, now_unix_ms) {
        if row.modified_unix_ms > 0 && row.modified_unix_ms < cutoff {
            return false;
        }
    }
    const MB: u64 = 1_048_576;
    match filters.size {
        LauncherSizeFilter::Any => {}
        LauncherSizeFilter::Small if row.size >= MB => return false,
        LauncherSizeFilter::Medium if row.size < MB || row.size > 100 * MB => return false,
        LauncherSizeFilter::Large if row.size <= 100 * MB => return false,
        _ => {}
    }
    let location = filters
        .location
        .trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_ascii_lowercase();
    if !location.is_empty() {
        let path = row
            .path
            .trim()
            .trim_matches('"')
            .replace('/', "\\")
            .to_ascii_lowercase();
        let prefix = location.trim_end_matches('\\');
        if !path.contains(prefix) {
            return false;
        }
    }
    let extensions: Vec<String> = filters
        .ext
        .split([',', ';', ' '])
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .collect();
    if !extensions.is_empty() {
        let extension = extension_of(row);
        if !extensions.iter().any(|wanted| wanted == &extension) {
            return false;
        }
    }
    true
}

pub fn sort_rows(rows: &mut [LauncherRow], sort: LauncherSort, sort_dir: LauncherSortDir) {
    match sort {
        LauncherSort::Relevance => {
            if sort_dir == LauncherSortDir::Asc {
                rows.reverse();
            }
        }
        LauncherSort::Name => rows.sort_by(|a, b| {
            let left = if a.title.trim().is_empty() {
                a.path.to_ascii_lowercase()
            } else {
                a.title.to_ascii_lowercase()
            };
            let right = if b.title.trim().is_empty() {
                b.path.to_ascii_lowercase()
            } else {
                b.title.to_ascii_lowercase()
            };
            left.cmp(&right).then_with(|| a.id.cmp(&b.id))
        }),
        LauncherSort::Date => {
            rows.sort_by(|a, b| a.modified_unix_ms.cmp(&b.modified_unix_ms));
        }
        LauncherSort::Size => {
            rows.sort_by(|a, b| a.size.cmp(&b.size));
        }
        LauncherSort::Type => rows.sort_by(|a, b| {
            extension_of(a).cmp(&extension_of(b)).then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
        }),
    }
    if sort != LauncherSort::Relevance && sort_dir == LauncherSortDir::Desc {
        rows.reverse();
    }
}

pub fn filter_and_sort_rows(
    rows: &[LauncherRow],
    filters: &LauncherSearchFilters,
    sort: LauncherSort,
    sort_dir: LauncherSortDir,
    now_unix_ms: i64,
) -> Vec<LauncherRow> {
    let mut filtered: Vec<LauncherRow> = rows
        .iter()
        .filter(|row| !is_legacy_everything_placeholder(row))
        .filter(|row| row_matches_filters(row, filters, now_unix_ms))
        .cloned()
        .collect();
    sort_rows(&mut filtered, sort, sort_dir);
    filtered
}

fn push_unique_row(
    out: &mut Vec<LauncherRow>,
    seen_ids: &mut HashSet<String>,
    seen_paths: &mut HashSet<String>,
    row: LauncherRow,
) {
    let id = row.id.trim().to_owned();
    let path = row.path.trim().to_lowercase();
    if (!id.is_empty() && seen_ids.contains(&id))
        || (!path.is_empty() && seen_paths.contains(&path))
    {
        return;
    }
    if !id.is_empty() {
        seen_ids.insert(id);
    }
    if !path.is_empty() {
        seen_paths.insert(path);
    }
    out.push(row);
}

fn dedup_rows(rows: Vec<LauncherRow>) -> Vec<LauncherRow> {
    let mut out = Vec::with_capacity(rows.len());
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();
    for row in rows {
        push_unique_row(&mut out, &mut seen_ids, &mut seen_paths, row);
    }
    out
}

/// Merge local launcher rows with asynchronous file-search rows.
///
/// * `All` keeps local apps/bookmarks/pinned rows at the top and appends file
///   results (filtered, sorted and de-duplicated by path/id).
/// * `File` and `Content` only show file results; legacy Everything placeholder
///   rows are dropped everywhere.
/// * `App` and `Bookmark` never include file-search rows.
pub fn merge_search_rows(
    tab: LauncherTab,
    local_rows: &[LauncherRow],
    file_rows: &[LauncherRow],
    filters: &LauncherSearchFilters,
    sort: LauncherSort,
    sort_dir: LauncherSortDir,
    now_unix_ms: i64,
) -> Vec<LauncherRow> {
    let local: Vec<LauncherRow> = local_rows
        .iter()
        .filter(|row| !is_legacy_everything_placeholder(row))
        .cloned()
        .collect();
    match tab {
        LauncherTab::App | LauncherTab::Bookmark => dedup_rows(local),
        LauncherTab::All => {
            let mut out = Vec::new();
            let mut seen_ids = HashSet::new();
            let mut seen_paths = HashSet::new();
            for row in local {
                push_unique_row(&mut out, &mut seen_ids, &mut seen_paths, row);
            }
            let mut files = filter_and_sort_rows(file_rows, filters, sort, sort_dir, now_unix_ms);
            for row in files.drain(..) {
                push_unique_row(&mut out, &mut seen_ids, &mut seen_paths, row);
            }
            out
        }
        LauncherTab::File => {
            let mut files: Vec<LauncherRow> = local
                .into_iter()
                .filter(is_file_like_row)
                .chain(file_rows.iter().cloned())
                .filter(|row| !is_legacy_everything_placeholder(row))
                .filter(|row| is_file_like_row(row))
                .filter(|row| row_matches_filters(row, filters, now_unix_ms))
                .collect();
            sort_rows(&mut files, sort, sort_dir);
            dedup_rows(files)
        }
        LauncherTab::Content => {
            let mut files: Vec<LauncherRow> = local
                .into_iter()
                .filter(is_file_like_row)
                .chain(file_rows.iter().cloned())
                .filter(|row| !is_legacy_everything_placeholder(row))
                .filter(|row| is_file_like_row(row) && row_has_content_match(row))
                .filter(|row| row_matches_filters(row, filters, now_unix_ms))
                .collect();
            sort_rows(&mut files, sort, sort_dir);
            dedup_rows(files)
        }
    }
}

pub fn format_file_size(size: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let bytes = size as f64;
    if bytes < KB {
        return format!("{size} B");
    }
    if bytes < MB {
        return format!("{:.1} KB", bytes / KB);
    }
    if bytes < GB {
        return format!("{:.1} MB", bytes / MB);
    }
    format!("{:.2} GB", bytes / GB)
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

/// Formats a Unix timestamp as a UTC `YYYY-MM-DD` date without pulling in a
/// date-time crate. Returns an empty string for unknown (`<= 0`) timestamps.
pub fn format_modified_date(modified_unix_ms: i64) -> String {
    if modified_unix_ms <= 0 {
        return String::new();
    }
    let days = modified_unix_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn format_duration_ms(duration_ms: u64) -> String {
    let total_seconds = duration_ms / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn current_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSegment {
    pub text: String,
    pub highlighted: bool,
}

fn match_lowercase_len(chars: &[(usize, char)], start: usize, needle: &[char]) -> Option<usize> {
    let mut matched = 0;
    let mut index = start;
    while index < chars.len() && matched < needle.len() {
        for lower in chars[index].1.to_lowercase() {
            if matched >= needle.len() || needle[matched] != lower {
                return None;
            }
            matched += 1;
        }
        index += 1;
    }
    (matched == needle.len()).then_some(index - start)
}

/// Case-insensitive, non-overlapping match byte ranges in `text`.
pub fn highlight_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if let Some(len) = match_lowercase_len(&chars, index, &needle) {
            let start = chars[index].0;
            let end = chars
                .get(index + len)
                .map(|(byte, _)| *byte)
                .unwrap_or(text.len());
            if start < end {
                ranges.push(start..end);
            }
            index += len.max(1);
        } else {
            index += 1;
        }
    }
    ranges
}

/// Convert a UTF-16 `(offset, length)` snippet hit into a UTF-8 byte range.
pub fn match_ranges_utf16(text: &str, offset: u32, length: u32) -> Vec<Range<usize>> {
    if length == 0 || text.is_empty() {
        return Vec::new();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut utf16 = 0u32;
    let mut start_index = None;
    for (index, (_, ch)) in chars.iter().enumerate() {
        let units = ch.len_utf16() as u32;
        if offset < utf16 + units {
            start_index = Some(index);
            break;
        }
        utf16 += units;
        if utf16 == offset {
            start_index = Some(index + 1);
            break;
        }
    }
    let Some(start_index) = start_index else {
        return Vec::new();
    };
    let start_byte = chars
        .get(start_index)
        .map(|(byte, _)| *byte)
        .unwrap_or(text.len());
    let mut consumed = 0u32;
    let mut end_index = start_index;
    while end_index < chars.len() && consumed < length {
        consumed += chars[end_index].1.len_utf16() as u32;
        end_index += 1;
    }
    let end_byte = chars
        .get(end_index)
        .map(|(byte, _)| *byte)
        .unwrap_or(text.len());
    if start_byte < end_byte {
        vec![start_byte..end_byte]
    } else {
        Vec::new()
    }
}

pub fn snippet_highlight_ranges(snippet: &LauncherSnippet) -> Vec<Range<usize>> {
    match_ranges_utf16(
        &snippet.line_content,
        snippet.match_offset,
        snippet.match_length,
    )
}

pub fn segments_from_ranges(text: &str, ranges: &[Range<usize>]) -> Vec<HighlightSegment> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut segments = Vec::new();
    let mut cursor = 0;
    for range in ranges {
        let start = range.start.min(text.len());
        let end = range.end.min(text.len());
        if start > cursor && text.is_char_boundary(cursor) && text.is_char_boundary(start) {
            segments.push(HighlightSegment {
                text: text[cursor..start].to_owned(),
                highlighted: false,
            });
        }
        if end > start && text.is_char_boundary(start) && text.is_char_boundary(end) {
            segments.push(HighlightSegment {
                text: text[start..end].to_owned(),
                highlighted: true,
            });
        }
        cursor = cursor.max(end);
    }
    if cursor < text.len() && text.is_char_boundary(cursor) {
        segments.push(HighlightSegment {
            text: text[cursor..].to_owned(),
            highlighted: false,
        });
    }
    segments
}

pub fn highlight_segments(text: &str, query: &str) -> Vec<HighlightSegment> {
    let ranges = highlight_ranges(text, query);
    segments_from_ranges(text, &ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-6
    }

    #[test]
    fn expression_parser_supports_operators_precedence_and_functions() {
        assert_eq!(evaluate_expression("2+3*4"), Some(14.0));
        assert_eq!(evaluate_expression("(2+3)*4"), Some(20.0));
        assert_eq!(evaluate_expression("-2^2"), Some(-4.0));
        assert_eq!(evaluate_expression("2^3^2"), Some(512.0));
        assert_eq!(evaluate_expression("10%3"), Some(1.0));
        assert_eq!(evaluate_expression("2*(3-1)"), Some(4.0));
        assert!(approx(evaluate_expression("1/3").unwrap(), 1.0 / 3.0));
        assert_eq!(evaluate_expression("sqrt(16)"), Some(4.0));
        assert_eq!(evaluate_expression("abs(-3.5)"), Some(3.5));
        assert_eq!(evaluate_expression("round(2.6)"), Some(3.0));
        assert_eq!(evaluate_expression("1/0"), None);
        assert_eq!(evaluate_expression("2+"), None);
        assert_eq!(evaluate_expression("sqrt(-1)"), None);
    }

    #[test]
    fn local_calculator_rows_show_result_and_copy_value() {
        let explicit = evaluate_local_query("=2+3*4").unwrap();
        assert_eq!(explicit.row.title, "14");
        assert!(explicit.row.subtitle.contains("计算结果"));
        assert_eq!(explicit.row.action, LOCAL_CALC_ACTION);
        assert_eq!(
            explicit.action,
            LauncherLocalAction::CopyResult { value: "14".into() }
        );
        assert_eq!(explicit.row.action_data["value"], serde_json::json!("14"));

        let implicit = evaluate_local_query("2+2").unwrap();
        assert_eq!(implicit.row.title, "4");
        assert_eq!(implicit.row.action, LOCAL_CALC_ACTION);
        assert!(evaluate_local_query("notepad").is_none());
        assert!(evaluate_local_query("7-zip").is_none());
        assert!(evaluate_local_query("=").is_none());
    }

    #[test]
    fn unit_conversion_parses_length_mass_temperature_data_and_time() {
        let length = evaluate_local_query("10 km to mi").unwrap();
        assert_eq!(length.row.title, "6.213712 mi");
        assert!(length.row.subtitle.contains("计算结果"));

        let temperature = evaluate_local_query("100 f to c").unwrap();
        assert_eq!(temperature.row.title, "37.777778 °C");

        let mass = evaluate_local_query("1 kg to lb").unwrap();
        assert_eq!(mass.row.title, "2.204623 lb");

        let data = evaluate_local_query("1 gb to mb").unwrap();
        assert_eq!(data.row.title, "1024 mb");

        let time = evaluate_local_query("1 day to h").unwrap();
        assert_eq!(time.row.title, "24 h");

        let joined = evaluate_local_query("=1.5km to m").unwrap();
        assert_eq!(joined.row.title, "1500 m");

        assert!(evaluate_local_query("10 km to kg").is_none());
        assert!(evaluate_local_query("10 parsec to m").is_none());
    }

    #[test]
    fn web_search_query_builds_one_local_result_row() {
        let web = evaluate_local_query("?rust gpui").unwrap();
        assert_eq!(web.row.title, "搜索网页");
        assert_eq!(web.row.action, LOCAL_WEB_ACTION);
        assert_eq!(web.row.action_data["query"], serde_json::json!("rust gpui"));
        assert_eq!(
            web.action,
            LauncherLocalAction::WebSearch {
                query: "rust gpui".into()
            }
        );
        assert!(evaluate_local_query("?").is_none());
        assert!(evaluate_local_query("?   ").is_none());
    }

    #[test]
    fn pin_flag_round_trips_and_updates_local_rows() {
        let row = LauncherRow {
            id: "row-1".into(),
            title: "Editor".into(),
            path: r"C:\Apps\Editor.exe".into(),
            ..Default::default()
        };
        let parsed: LauncherRow =
            serde_json::from_value(serde_json::json!({ "id": "row-1", "pinned": true })).unwrap();
        assert!(parsed.pinned);

        let mut state = LauncherQueryState::new();
        state.apply_result(LauncherQueryResult {
            rows: vec![row],
            ..Default::default()
        });
        assert!(state.set_row_pinned(0, true));
        assert!(state.list().rows()[0].pinned);
        assert!(state.result().unwrap().rows[0].pinned);
        assert!(state.set_row_pinned(0, false));
        assert!(!state.list().rows()[0].pinned);
        assert!(!state.set_row_pinned(9, true));
    }

    #[test]
    fn category_chips_cover_the_four_categories_and_cycle_both_ways() {
        assert_eq!(
            LauncherCategory::CHIPS.map(LauncherCategory::label),
            ["全部", "应用", "文件", "书签"]
        );
        let mut category = LauncherCategory::All;
        for expected in [
            LauncherCategory::App,
            LauncherCategory::File,
            LauncherCategory::Bookmark,
            LauncherCategory::All,
        ] {
            category = category.next();
            assert_eq!(category, expected);
        }
        for expected in [
            LauncherCategory::Bookmark,
            LauncherCategory::File,
            LauncherCategory::App,
            LauncherCategory::All,
        ] {
            category = category.previous();
            assert_eq!(category, expected);
        }

        let mut state = LauncherQueryState::new();
        state.set_query("notes");
        state.set_category(LauncherCategory::File);
        assert_eq!(
            state.query_request(),
            LauncherQueryRequest::Host {
                query: "notes",
                category: LauncherCategory::File,
            }
        );
    }

    fn file_row(id: &str, path: &str, extension: &str, size: u64) -> LauncherRow {
        LauncherRow {
            id: id.into(),
            title: path.rsplit('\\').next().unwrap_or(path).to_owned(),
            path: path.into(),
            extension: extension.into(),
            size,
            modified_unix_ms: 1_700_000_000_000,
            result_type: "file".into(),
            ..Default::default()
        }
    }

    #[test]
    fn launcher_row_new_fields_default_from_legacy_json_and_round_trip() {
        let legacy: LauncherRow =
            serde_json::from_value(serde_json::json!({ "id": "old", "title": "Old" })).unwrap();
        assert_eq!(legacy.size, 0);
        assert_eq!(legacy.modified_unix_ms, 0);
        assert!(!legacy.is_directory);
        assert!(legacy.extension.is_empty());
        assert!(legacy.kind.is_empty());
        assert!(!legacy.content_match);
        assert!(legacy.snippets.is_empty());
        assert!(!legacy.has_preview);
        assert!(legacy.source.is_empty());

        let parsed: LauncherRow = serde_json::from_value(serde_json::json!({
            "id": "file-1",
            "title": "report.pdf",
            "path": "C:\\Docs\\report.pdf",
            "size": 2048,
            "modifiedUnixMs": 1700000000000_i64,
            "isDirectory": false,
            "extension": "pdf",
            "kind": "doc",
            "contentMatch": true,
            "hasPreview": true,
            "source": "content",
            "snippets": [{
                "lineNumber": 12,
                "lineContent": "Quarterly report",
                "matchOffset": 10,
                "matchLength": 6
            }]
        }))
        .unwrap();
        assert_eq!(parsed.size, 2048);
        assert_eq!(parsed.modified_unix_ms, 1_700_000_000_000);
        assert_eq!(parsed.extension, "pdf");
        assert_eq!(parsed.kind, "doc");
        assert!(parsed.content_match);
        assert!(parsed.has_preview);
        assert_eq!(parsed.source, "content");
        assert_eq!(parsed.snippets.len(), 1);
        assert_eq!(parsed.snippets[0].line_number, 12);
        assert_eq!(parsed.snippets[0].line_content, "Quarterly report");
        assert_eq!(parsed.snippets[0].match_offset, 10);
        assert_eq!(parsed.snippets[0].match_length, 6);

        let value = serde_json::to_value(&parsed).unwrap();
        assert_eq!(value["modifiedUnixMs"], 1_700_000_000_000_i64);
        assert_eq!(value["isDirectory"], false);
        assert_eq!(value["snippets"][0]["lineNumber"], 12);
        assert_eq!(value["snippets"][0]["matchOffset"], 10);
    }

    #[test]
    fn launcher_tabs_cover_five_chips_and_map_to_host_and_search_categories() {
        assert_eq!(
            LauncherTab::CHIPS.map(LauncherTab::label),
            ["全部", "文件", "内容", "应用", "书签"]
        );
        assert_eq!(LauncherTab::All.search_category(), Some("all"));
        assert_eq!(LauncherTab::File.search_category(), Some("file"));
        assert_eq!(LauncherTab::Content.search_category(), Some("content"));
        assert_eq!(LauncherTab::App.search_category(), None);
        assert_eq!(LauncherTab::Bookmark.search_category(), None);
        assert_eq!(LauncherTab::Content.host_category(), LauncherCategory::File);
        assert_eq!(
            LauncherTab::from_host_category(LauncherCategory::Bookmark),
            LauncherTab::Bookmark
        );
        assert_eq!(LauncherTab::All.next(), LauncherTab::File);
        assert_eq!(LauncherTab::Bookmark.next(), LauncherTab::All);
        assert_eq!(LauncherTab::All.previous(), LauncherTab::Bookmark);
    }

    #[test]
    fn file_prefix_detection_and_search_file_gating() {
        for query in [
            r"C:\Users",
            "c:",
            "D:/work",
            r"\\server\share",
            "/home/user",
            "./src",
            "../src",
            "~/docs",
        ] {
            assert!(is_file_query_prefix(query), "{query}");
        }
        for query in ["", "notepad", "file:report", "http://example.com", "a: b"] {
            assert!(!is_file_query_prefix(query), "{query}");
        }
        assert!(should_search_files("notes", LauncherTab::All));
        assert!(should_search_files("notes", LauncherTab::File));
        assert!(should_search_files("notes", LauncherTab::Content));
        assert!(!should_search_files("   ", LauncherTab::File));
        assert!(!should_search_files("notepad", LauncherTab::App));
        assert!(should_search_files(r"C:\work", LauncherTab::App));
        assert_eq!(search_category_for(r"C:\work", LauncherTab::App), "file");
        assert_eq!(search_category_for("notepad", LauncherTab::All), "all");
        assert_eq!(
            search_category_for("needle", LauncherTab::Content),
            "content"
        );
    }

    #[test]
    fn search_files_params_follow_the_backend_contract() {
        let filters = LauncherSearchFilters {
            kind: LauncherFileKind::Code,
            time: LauncherTimeFilter::Days7,
            size: LauncherSizeFilter::Small,
            location: r"D:\work".into(),
            ext: "rs".into(),
        };
        let params = search_files_params(
            "needle",
            LauncherTab::Content,
            &filters,
            LauncherSort::Date,
            LauncherSortDir::Asc,
            40,
            20,
        );
        assert_eq!(
            params,
            serde_json::json!({
                "query": "needle",
                "category": "content",
                "filters": {
                    "kind": "code",
                    "time": "7d",
                    "size": "small",
                    "location": r"D:\work",
                    "ext": "rs"
                },
                "sort": "date",
                "sortDir": "asc",
                "limit": 40,
                "offset": 20
            })
        );
    }

    #[test]
    fn merge_keeps_local_apps_on_top_dedups_and_ignores_everything_placeholders() {
        let app = LauncherRow {
            id: "app-1".into(),
            title: "Editor".into(),
            path: r"C:\Apps\Editor.exe".into(),
            result_type: "app".into(),
            ..Default::default()
        };
        let placeholder = LauncherRow {
            id: "everything".into(),
            title: "Search in Everything".into(),
            result_type: "everything".into(),
            action: "everything".into(),
            ..Default::default()
        };
        let duplicate_app = file_row("file-app", r"C:\Apps\Editor.exe", "exe", 100);
        let first = file_row("file-1", r"C:\Docs\a.txt", "txt", 10);
        let duplicate_id = LauncherRow {
            id: "file-1".into(),
            path: r"C:\Docs\other.txt".into(),
            ..Default::default()
        };
        let second = file_row("file-2", r"C:\Docs\b.txt", "txt", 20);
        let content = LauncherRow {
            content_match: true,
            snippets: vec![LauncherSnippet {
                line_number: 3,
                line_content: "needle here".into(),
                match_offset: 0,
                match_length: 6,
            }],
            ..file_row("file-3", r"C:\Docs\c.md", "md", 30)
        };
        let filters = LauncherSearchFilters::default();
        let local = vec![app.clone(), placeholder.clone()];
        let files = vec![duplicate_app, first, duplicate_id, second, content.clone()];
        let now = 1_700_000_000_000;

        let all = merge_search_rows(
            LauncherTab::All,
            &local,
            &files,
            &filters,
            LauncherSort::Relevance,
            LauncherSortDir::Desc,
            now,
        );
        assert_eq!(all[0].id, "app-1");
        assert!(all.iter().all(|row| row.id != "everything"));
        assert_eq!(all.len(), 4, "duplicate path and duplicate id are dropped");
        assert_eq!(
            all.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["app-1", "file-1", "file-2", "file-3"]
        );

        let file_tab = merge_search_rows(
            LauncherTab::File,
            &local,
            &files,
            &filters,
            LauncherSort::Relevance,
            LauncherSortDir::Desc,
            now,
        );
        assert!(file_tab.iter().all(is_file_like_row));
        assert!(file_tab.iter().all(|row| row.id != "app-1"));

        let content_tab = merge_search_rows(
            LauncherTab::Content,
            &local,
            &files,
            &filters,
            LauncherSort::Relevance,
            LauncherSortDir::Desc,
            now,
        );
        assert_eq!(content_tab.len(), 1);
        assert_eq!(content_tab[0].id, "file-3");

        let app_tab = merge_search_rows(
            LauncherTab::App,
            &local,
            &files,
            &filters,
            LauncherSort::Relevance,
            LauncherSortDir::Desc,
            now,
        );
        assert_eq!(app_tab.len(), 1);
        assert_eq!(app_tab[0].id, "app-1");
    }

    #[test]
    fn filters_cover_kind_time_size_location_and_extension() {
        let now = 1_700_000_000_000_i64;
        let image = LauncherRow {
            size: 500_000,
            modified_unix_ms: now - 3_600_000,
            ..file_row("img", r"C:\Pictures\photo.PNG", "PNG", 500_000)
        };
        let folder = LauncherRow {
            is_directory: true,
            size: 0,
            ..file_row("dir", r"C:\Pictures\Album", "", 0)
        };
        let big_code = LauncherRow {
            size: 200 * 1_048_576,
            modified_unix_ms: now - 20 * 86_400_000,
            ..file_row("code", r"D:\work\main.rs", "rs", 200 * 1_048_576)
        };
        let old_doc = LauncherRow {
            size: 10 * 1_048_576,
            modified_unix_ms: now - 400 * 86_400_000,
            ..file_row("doc", r"D:\docs\old.pdf", "pdf", 10 * 1_048_576)
        };
        let rows = vec![
            image.clone(),
            folder.clone(),
            big_code.clone(),
            old_doc.clone(),
        ];

        let by_kind = |kind| {
            let filters = LauncherSearchFilters {
                kind,
                ..Default::default()
            };
            filter_and_sort_rows(
                &rows,
                &filters,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now,
            )
            .into_iter()
            .map(|row| row.id)
            .collect::<Vec<_>>()
        };
        assert_eq!(by_kind(LauncherFileKind::Image), ["img"]);
        assert_eq!(by_kind(LauncherFileKind::Folder), ["dir"]);
        assert_eq!(by_kind(LauncherFileKind::Code), ["code"]);
        assert_eq!(by_kind(LauncherFileKind::Doc), ["doc"]);
        assert!(by_kind(LauncherFileKind::Content).is_empty());

        let time = LauncherSearchFilters {
            time: LauncherTimeFilter::Today,
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &time,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
            ["img", "dir"]
        );
        let week = LauncherSearchFilters {
            time: LauncherTimeFilter::Days7,
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &week,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )
            .len(),
            2
        );

        let small = LauncherSearchFilters {
            size: LauncherSizeFilter::Small,
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &small,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
            ["img", "dir"]
        );
        let large = LauncherSearchFilters {
            size: LauncherSizeFilter::Large,
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &large,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )[0]
            .id,
            "code"
        );

        let location = LauncherSearchFilters {
            location: r"d:\work".into(),
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &location,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )[0]
            .id,
            "code"
        );
        let ext = LauncherSearchFilters {
            ext: ".pdf".into(),
            ..Default::default()
        };
        assert_eq!(
            filter_and_sort_rows(
                &rows,
                &ext,
                LauncherSort::Relevance,
                LauncherSortDir::Desc,
                now
            )[0]
            .id,
            "doc"
        );
    }

    #[test]
    fn sorting_orders_by_name_date_size_and_type_both_directions() {
        let mut rows = vec![
            file_row("b", r"C:\b.txt", "txt", 30),
            file_row("a", r"C:\a.rs", "rs", 10),
            file_row("c", r"C:\c.pdf", "pdf", 20),
        ];
        rows[0].title = "bravo".into();
        rows[0].modified_unix_ms = 200;
        rows[1].title = "alpha".into();
        rows[1].modified_unix_ms = 300;
        rows[2].title = "charlie".into();
        rows[2].modified_unix_ms = 100;

        let ids = |rows: &[LauncherRow]| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();

        let mut by_name = rows.clone();
        sort_rows(&mut by_name, LauncherSort::Name, LauncherSortDir::Asc);
        assert_eq!(ids(&by_name), ["a", "b", "c"]);
        sort_rows(&mut by_name, LauncherSort::Name, LauncherSortDir::Desc);
        assert_eq!(ids(&by_name), ["c", "b", "a"]);

        let mut by_date = rows.clone();
        sort_rows(&mut by_date, LauncherSort::Date, LauncherSortDir::Desc);
        assert_eq!(ids(&by_date), ["a", "b", "c"]);
        sort_rows(&mut by_date, LauncherSort::Date, LauncherSortDir::Asc);
        assert_eq!(ids(&by_date), ["c", "b", "a"]);

        let mut by_size = rows.clone();
        sort_rows(&mut by_size, LauncherSort::Size, LauncherSortDir::Desc);
        assert_eq!(ids(&by_size), ["b", "c", "a"]);

        let mut by_type = rows.clone();
        sort_rows(&mut by_type, LauncherSort::Type, LauncherSortDir::Asc);
        assert_eq!(ids(&by_type), ["c", "a", "b"]);

        let mut relevance = rows.clone();
        sort_rows(
            &mut relevance,
            LauncherSort::Relevance,
            LauncherSortDir::Desc,
        );
        assert_eq!(ids(&relevance), ["b", "a", "c"]);
        sort_rows(
            &mut relevance,
            LauncherSort::Relevance,
            LauncherSortDir::Asc,
        );
        assert_eq!(ids(&relevance), ["c", "a", "b"]);
    }

    #[test]
    fn search_status_classification_distinguishes_ready_starting_and_errors() {
        let base = LauncherSearchFilesResponse::default();
        assert_eq!(
            classify_search_status(&LauncherSearchFilesResponse {
                available: true,
                ..base.clone()
            }),
            LauncherFileSearchStatus::Ready
        );
        for status in ["", "starting", "Indexing", "initializing", "warming up"] {
            assert_eq!(
                classify_search_status(&LauncherSearchFilesResponse {
                    available: false,
                    status: status.into(),
                    ..base.clone()
                }),
                LauncherFileSearchStatus::Starting,
                "{status}"
            );
        }
        assert_eq!(
            classify_search_status(&LauncherSearchFilesResponse {
                available: false,
                status: "unavailable".into(),
                ..base.clone()
            }),
            LauncherFileSearchStatus::Error("文件搜索服务不可用".into())
        );
        assert_eq!(
            classify_search_status(&LauncherSearchFilesResponse {
                available: true,
                error: "disk offline".into(),
                ..base.clone()
            }),
            LauncherFileSearchStatus::Error("disk offline".into())
        );

        let mut state = LauncherFileSearchState::default();
        state.apply(LauncherSearchFilesResponse {
            available: true,
            elapsed_ms: 12,
            has_more: true,
            rows: vec![file_row("x", r"C:\x.txt", "txt", 1)],
            ..Default::default()
        });
        assert_eq!(state.status, LauncherFileSearchStatus::Ready);
        assert_eq!(state.elapsed_ms, 12);
        assert!(state.has_more);
        assert_eq!(state.rows.len(), 1);
        state.fail("boom");
        assert_eq!(state.status, LauncherFileSearchStatus::Error("boom".into()));
        assert!(state.rows.is_empty());
    }

    #[test]
    fn highlight_segments_and_snippet_ranges_are_case_insensitive_and_utf8_safe() {
        let segments = highlight_segments("Hello World hello", "HELLO");
        assert_eq!(
            segments,
            vec![
                HighlightSegment {
                    text: "Hello".into(),
                    highlighted: true
                },
                HighlightSegment {
                    text: " World ".into(),
                    highlighted: false
                },
                HighlightSegment {
                    text: "hello".into(),
                    highlighted: true
                },
            ]
        );
        assert_eq!(
            highlight_segments("plain", "missing"),
            vec![HighlightSegment {
                text: "plain".into(),
                highlighted: false
            }]
        );
        assert!(highlight_segments("", "x").is_empty());

        let cjk = "部署手册：甲方主体与违约责任";
        let ranges = highlight_ranges(cjk, "甲方主体");
        assert_eq!(ranges.len(), 1);
        assert_eq!(&cjk[ranges[0].clone()], "甲方主体");

        // UTF-16 snippet offsets: an emoji before the match counts as two units.
        let line = "a😀needle tail";
        let ranges = match_ranges_utf16(line, 3, 6);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&line[ranges[0].clone()], "needle");
        let snippet = LauncherSnippet {
            line_number: 1,
            line_content: line.into(),
            match_offset: 3,
            match_length: 6,
        };
        assert_eq!(
            segments_from_ranges(line, &snippet_highlight_ranges(&snippet)),
            vec![
                HighlightSegment {
                    text: "a😀".into(),
                    highlighted: false
                },
                HighlightSegment {
                    text: "needle".into(),
                    highlighted: true
                },
                HighlightSegment {
                    text: " tail".into(),
                    highlighted: false
                },
            ]
        );
        assert!(match_ranges_utf16(line, 999, 3).is_empty());
        assert!(match_ranges_utf16(line, 0, 0).is_empty());
    }

    #[test]
    fn file_size_date_and_duration_formatting_is_stable() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(5 * 1_048_576), "5.0 MB");
        assert_eq!(format_file_size(2 * 1_073_741_824), "2.00 GB");
        assert_eq!(format_modified_date(0), "");
        assert_eq!(format_modified_date(1_700_000_000_000), "2023-11-14");
        assert_eq!(format_modified_date(-5), "");
        assert_eq!(format_duration_ms(65_000), "01:05");
        assert_eq!(format_duration_ms(3_725_000), "1:02:05");
    }
}
