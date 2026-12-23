//! UI-independent launcher contracts shared with the native host.
//!
//! This module deliberately has no GPUI or Win32 dependencies. The host remains
//! responsible for querying indexes and activating rows; this model owns only
//! presentation state and the visibility decision after a host response.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_VISIBLE_ROWS: usize = 8;
pub const LOCAL_CALC_ACTION: &str = "copy_result";
pub const LOCAL_WEB_ACTION: &str = "web_search";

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
}
