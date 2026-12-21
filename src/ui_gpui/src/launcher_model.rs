//! UI-independent launcher contracts shared with the native host.
//!
//! This module deliberately has no GPUI or Win32 dependencies. The host remains
//! responsible for querying indexes and activating rows; this model owns only
//! presentation state and the visibility decision after a host response.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_VISIBLE_ROWS: usize = 8;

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
