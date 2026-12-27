//! Built-in launcher preview contracts, cache and lightweight markdown/text
//! presentation helpers. Included from `launcher.rs` with `#[path]` so the
//! crate root does not need another module declaration.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::bridge::HostResponse;

pub const PREVIEW_CACHE_LIMIT: usize = 24;
pub const PREVIEW_LINE_HEIGHT: f32 = 18.0;
pub const PREVIEW_MAX_TEXT_LINES: usize = 600;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTocItem {
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub line: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImageInfo {
    #[serde(default)]
    pub width: u64,
    #[serde(default)]
    pub height: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPdfInfo {
    #[serde(default)]
    pub page_count: u32,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub width: u64,
    #[serde(default)]
    pub height: u64,
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub rendered: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewArchiveEntry {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub is_directory: bool,
    #[serde(default)]
    pub uncompressed_size: u64,
    #[serde(default)]
    pub compressed_size: u64,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub modified: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewArchiveInfo {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub total_entries: u64,
    #[serde(default)]
    pub total_files: u64,
    #[serde(default)]
    pub total_folders: u64,
    #[serde(default)]
    pub total_uncompressed_bytes: u64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub entries: Vec<PreviewArchiveEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewMediaInfo {
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub width: u64,
    #[serde(default)]
    pub height: u64,
    #[serde(default)]
    pub video_codec: String,
    #[serde(default)]
    pub audio_codec: String,
    #[serde(default)]
    pub bitrate: u64,
    #[serde(default)]
    pub has_video: bool,
    #[serde(default)]
    pub has_audio: bool,
    #[serde(default)]
    pub frame_paths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTableInfo {
    #[serde(default)]
    pub sheet_name: String,
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub total_rows: u64,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOfficeInfo {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub paragraph_count: u64,
    #[serde(default)]
    pub slide_count: u64,
    #[serde(default)]
    pub sheet_names: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResponse {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub markdown: String,
    #[serde(default)]
    pub toc: Vec<PreviewTocItem>,
    #[serde(default)]
    pub image: Option<PreviewImageInfo>,
    #[serde(default)]
    pub pdf: Option<PreviewPdfInfo>,
    #[serde(default)]
    pub archive: Option<PreviewArchiveInfo>,
    #[serde(default)]
    pub media: Option<PreviewMediaInfo>,
    #[serde(default)]
    pub table: Option<PreviewTableInfo>,
    #[serde(default)]
    pub office: Option<PreviewOfficeInfo>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewKind {
    #[default]
    Unsupported,
    Text,
    Markdown,
    Image,
    Pdf,
    Archive,
    Audio,
    Video,
    Office,
}

impl PreviewKind {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "text" | "code" | "plain" | "txt" => Self::Text,
            "markdown" | "md" => Self::Markdown,
            "image" => Self::Image,
            "pdf" => Self::Pdf,
            "archive" => Self::Archive,
            "audio" => Self::Audio,
            "video" => Self::Video,
            "office" => Self::Office,
            _ => Self::Unsupported,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unsupported => "不支持",
            Self::Text => "文本",
            Self::Markdown => "Markdown",
            Self::Image => "图片",
            Self::Pdf => "PDF",
            Self::Archive => "压缩包",
            Self::Audio => "音频",
            Self::Video => "视频",
            Self::Office => "Office",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PreviewStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error(String),
    Unsupported,
}

impl PreviewStatus {
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(message) => Some(message),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PreviewKey {
    pub path: String,
    pub page: u32,
}

#[derive(Debug, Clone)]
pub struct PreviewCache {
    entries: HashMap<PreviewKey, PreviewResponse>,
    order: VecDeque<PreviewKey>,
    limit: usize,
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self::new(PREVIEW_CACHE_LIMIT)
    }
}

impl PreviewCache {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    pub fn get(&self, path: &str, page: u32) -> Option<&PreviewResponse> {
        self.entries.get(&PreviewKey {
            path: path.to_owned(),
            page,
        })
    }

    pub fn insert(&mut self, path: &str, page: u32, response: PreviewResponse) {
        let key = PreviewKey {
            path: path.to_owned(),
            page,
        };
        if self.entries.contains_key(&key) {
            return;
        }
        while self.entries.len() >= self.limit {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, response);
    }

    pub fn remove(&mut self, path: &str, page: u32) {
        let key = PreviewKey {
            path: path.to_owned(),
            page,
        };
        if self.entries.remove(&key).is_some() {
            self.order.retain(|candidate| candidate != &key);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRequest {
    pub generation: u64,
    pub path: String,
    pub page: u32,
}

fn status_for_response(response: &PreviewResponse) -> PreviewStatus {
    let kind = PreviewKind::parse(&response.kind);
    if !response.success {
        if kind == PreviewKind::Unsupported {
            return PreviewStatus::Unsupported;
        }
        let message = response.error.trim();
        return PreviewStatus::Error(if message.is_empty() {
            "预览失败".to_owned()
        } else {
            message.to_owned()
        });
    }
    if kind == PreviewKind::Unsupported {
        PreviewStatus::Unsupported
    } else {
        PreviewStatus::Ready
    }
}

#[derive(Debug, Clone, Default)]
pub struct PreviewState {
    generation: u64,
    path: String,
    page: u32,
    status: PreviewStatus,
    response: Option<PreviewResponse>,
    toc_index: usize,
    scroll: f32,
    cache: PreviewCache,
    pending: Option<(String, u32)>,
}

impl PreviewState {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn page(&self) -> u32 {
        self.page.max(1)
    }

    pub fn status(&self) -> &PreviewStatus {
        &self.status
    }

    pub fn response(&self) -> Option<&PreviewResponse> {
        self.response.as_ref()
    }

    pub fn kind(&self) -> PreviewKind {
        self.response
            .as_ref()
            .map(|response| PreviewKind::parse(&response.kind))
            .unwrap_or_default()
    }

    pub fn toc_index(&self) -> usize {
        self.toc_index
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn cache(&self) -> &PreviewCache {
        &self.cache
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    pub fn pending(&self) -> Option<&(String, u32)> {
        self.pending.as_ref()
    }

    /// Clears the visible preview while keeping the `(path, page)` cache warm.
    pub fn reset_view(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.path.clear();
        self.page = 1;
        self.status = PreviewStatus::Idle;
        self.response = None;
        self.toc_index = 0;
        self.scroll = 0.0;
        self.pending = None;
    }

    pub fn set_idle(&mut self) {
        self.reset_view();
    }

    /// Starts (or reuses) a preview for `(path, page)`.
    ///
    /// Returns `None` when the result is already cached or the target is
    /// already loading; otherwise returns the request that must be sent to the
    /// host and whose response must carry the same generation.
    pub fn begin(&mut self, path: &str, page: u32) -> Option<PreviewRequest> {
        let page = page.max(1);
        let path = path.trim();
        if path.is_empty() {
            self.reset_view();
            return None;
        }
        if self.path == path && self.page == page && self.status == PreviewStatus::Loading {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        self.path = path.to_owned();
        self.page = page;
        self.toc_index = 0;
        self.scroll = 0.0;
        self.pending = None;
        if let Some(cached) = self.cache.get(path, page) {
            self.status = status_for_response(cached);
            self.response = Some(cached.clone());
            return None;
        }
        self.status = PreviewStatus::Loading;
        self.response = None;
        self.pending = Some((path.to_owned(), page));
        Some(PreviewRequest {
            generation: self.generation,
            path: path.to_owned(),
            page,
        })
    }

    pub fn retry(&mut self) -> Option<PreviewRequest> {
        let path = self.path.clone();
        if path.is_empty() {
            return None;
        }
        let page = self.page.max(1);
        self.cache.remove(&path, page);
        self.generation = self.generation.wrapping_add(1);
        self.status = PreviewStatus::Loading;
        self.response = None;
        self.pending = Some((path.clone(), page));
        Some(PreviewRequest {
            generation: self.generation,
            path,
            page,
        })
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    pub fn apply(
        &mut self,
        generation: u64,
        path: &str,
        page: u32,
        result: Result<PreviewResponse, String>,
    ) -> bool {
        if generation != self.generation || self.path != path || self.page != page.max(1) {
            return false;
        }
        self.pending = None;
        match result {
            Ok(response) => {
                let status = status_for_response(&response);
                if status == PreviewStatus::Ready {
                    self.cache.insert(path, page.max(1), response.clone());
                }
                self.status = status;
                self.response = Some(response);
            }
            Err(message) => {
                self.status = PreviewStatus::Error(message);
                self.response = None;
            }
        }
        true
    }

    pub fn pdf(&self) -> Option<&PreviewPdfInfo> {
        self.response
            .as_ref()
            .and_then(|response| response.pdf.as_ref())
    }

    pub fn pdf_page_count(&self) -> u32 {
        self.pdf().map(|pdf| pdf.page_count).unwrap_or(0)
    }

    pub fn can_prev_page(&self) -> bool {
        self.status == PreviewStatus::Ready && self.page > 1 && self.pdf_page_count() > 0
    }

    pub fn can_next_page(&self) -> bool {
        self.status == PreviewStatus::Ready
            && self.pdf_page_count() > 0
            && self.page < self.pdf_page_count()
    }

    pub fn change_page(&mut self, delta: i32) -> Option<PreviewRequest> {
        let count = self.pdf_page_count();
        if count == 0 || self.path.is_empty() {
            return None;
        }
        let current = self.page.max(1) as i64;
        let target = (current + delta as i64).clamp(1, count as i64) as u32;
        if target == self.page {
            return None;
        }
        let path = self.path.clone();
        self.begin(&path, target)
    }

    pub fn toc(&self) -> &[PreviewTocItem] {
        self.response
            .as_ref()
            .map(|response| response.toc.as_slice())
            .unwrap_or(&[])
    }

    pub fn move_toc(&mut self, delta: i32) -> Option<u32> {
        let toc = self.toc();
        if toc.is_empty() {
            return None;
        }
        let last = toc.len() - 1;
        let next = (self.toc_index as i64 + delta as i64).clamp(0, last as i64) as usize;
        if next == self.toc_index {
            return None;
        }
        let line = toc[next].line;
        self.toc_index = next;
        Some(line)
    }

    pub fn select_toc(&mut self, index: usize) -> Option<u32> {
        let toc = self.toc();
        let line = toc.get(index)?.line;
        self.toc_index = index;
        Some(line)
    }

    pub fn set_scroll(&mut self, scroll: f32, max: f32) {
        self.scroll = scroll.clamp(0.0, max.max(0.0));
    }

    pub fn scroll_by(&mut self, delta: f32, max: f32) {
        self.set_scroll(self.scroll + delta, max);
    }

    pub fn reset_scroll(&mut self) {
        self.scroll = 0.0;
    }
}

pub fn preview_params(path: &str, page: u32, max_chars: u32) -> Value {
    json!({
        "path": path,
        "page": page.max(1),
        "maxChars": max_chars,
    })
}

pub fn parse_preview_response(response: &HostResponse) -> Result<PreviewResponse, String> {
    let detail = response
        .body
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|detail| !detail.is_empty());
    if response.status != 0 {
        return Err(match detail {
            Some(detail) => format!("预览失败：{detail}（错误码 {}）", response.status),
            None => format!("预览失败（错误码 {}）", response.status),
        });
    }
    serde_json::from_value(response.body.clone())
        .map_err(|_| "预览服务返回了无法识别的数据".to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    ListItem {
        indent: u8,
        text: String,
    },
    Quote {
        text: String,
    },
    Code {
        language: String,
        lines: Vec<String>,
    },
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub text: String,
    pub bold: bool,
    pub code: bool,
}

fn parse_heading(trimmed: &str) -> Option<(u8, String)> {
    let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_owned();
    Some((hashes as u8, text))
}

fn parse_list_item(line: &str) -> Option<(u8, String)> {
    let indent_spaces = line
        .chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .count();
    let rest = line.trim_start();
    let text = if let Some(text) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        text
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let after_digits = &rest[digits..];
        let marker = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))?;
        marker
    };
    let indent = ((indent_spaces / 2).min(4)) as u8;
    Some((indent, text.trim().to_owned()))
}

pub fn parse_markdown_blocks(markdown: &str) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut lines = markdown.lines();
    let mut paragraph: Vec<String> = Vec::new();
    let flush_paragraph = |paragraph: &mut Vec<String>, blocks: &mut Vec<MarkdownBlock>| {
        if !paragraph.is_empty() {
            blocks.push(MarkdownBlock::Paragraph {
                text: paragraph.join(" "),
            });
            paragraph.clear();
        }
    };
    while let Some(raw) = lines.next() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_paragraph(&mut paragraph, &mut blocks);
            let language = trimmed.trim_start_matches('`').trim().to_owned();
            let mut code_lines = Vec::new();
            for code_line in lines.by_ref() {
                let code_line = code_line.trim_end_matches('\r');
                if code_line.trim().starts_with("```") {
                    break;
                }
                code_lines.push(code_line.to_owned());
            }
            blocks.push(MarkdownBlock::Code {
                language,
                lines: code_lines,
            });
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            continue;
        }
        if matches!(trimmed, "---" | "***" | "___") {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Rule);
            continue;
        }
        if let Some((level, text)) = parse_heading(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Heading { level, text });
            continue;
        }
        if let Some(quote) = trimmed.strip_prefix("> ") {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Quote {
                text: quote.trim().to_owned(),
            });
            continue;
        }
        if let Some((indent, text)) = parse_list_item(line) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::ListItem { indent, text });
            continue;
        }
        paragraph.push(trimmed.to_owned());
    }
    flush_paragraph(&mut paragraph, &mut blocks);
    blocks
}

pub fn parse_inline_spans(text: &str) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let mut buffer = String::new();
    let flush = |buffer: &mut String, spans: &mut Vec<InlineSpan>| {
        if !buffer.is_empty() {
            spans.push(InlineSpan {
                text: std::mem::take(buffer),
                bold: false,
                code: false,
            });
        }
    };
    let mut rest = text;
    while let Some(index) = rest.find(['*', '`']) {
        buffer.push_str(&rest[..index]);
        let after = &rest[index..];
        if let Some(code_rest) = after.strip_prefix('`') {
            if let Some(end) = code_rest.find('`') {
                flush(&mut buffer, &mut spans);
                spans.push(InlineSpan {
                    text: code_rest[..end].to_owned(),
                    bold: false,
                    code: true,
                });
                rest = &code_rest[end + 1..];
                continue;
            }
        }
        if let Some(bold_rest) = after.strip_prefix("**") {
            if let Some(end) = bold_rest.find("**") {
                flush(&mut buffer, &mut spans);
                spans.push(InlineSpan {
                    text: bold_rest[..end].to_owned(),
                    bold: true,
                    code: false,
                });
                rest = &bold_rest[end + 2..];
                continue;
            }
        }
        buffer.push('*');
        rest = &after[1..];
    }
    buffer.push_str(rest);
    flush(&mut buffer, &mut spans);
    spans
}

pub fn markdown_blocks_height(blocks: &[MarkdownBlock]) -> f32 {
    blocks
        .iter()
        .map(|block| match block {
            MarkdownBlock::Heading { level, .. } => match level {
                1 => 32.0,
                2 => 28.0,
                _ => 24.0,
            },
            MarkdownBlock::Paragraph { text } => {
                let chars = text.chars().count().max(1);
                let lines = chars.div_ceil(32).max(1) as f32;
                lines * 20.0 + 8.0
            }
            MarkdownBlock::ListItem { .. } => 22.0,
            MarkdownBlock::Quote { .. } => 26.0,
            MarkdownBlock::Code { lines, .. } => {
                lines.len().max(1) as f32 * PREVIEW_LINE_HEIGHT + 16.0
            }
            MarkdownBlock::Rule => 13.0,
        })
        .sum()
}

pub fn split_text_lines(text: &str, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| line.trim_end_matches('\r').to_owned())
        .take(max_lines.max(1))
        .collect();
    if text.is_empty() {
        lines.clear();
    }
    lines
}

pub fn max_line_scroll(total_lines: usize, viewport_lines: usize) -> usize {
    total_lines.saturating_sub(viewport_lines.max(1))
}

pub fn visible_line_range(
    total_lines: usize,
    scroll_lines: usize,
    viewport_lines: usize,
) -> Range<usize> {
    if total_lines == 0 {
        return 0..0;
    }
    let viewport = viewport_lines.max(1);
    let start = scroll_lines.min(total_lines.saturating_sub(viewport));
    let end = (start + viewport).min(total_lines);
    start..end
}

pub fn toc_scroll_offset(line: u32, line_height: f32) -> f32 {
    line.saturating_sub(1) as f32 * line_height
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(kind: &str, success: bool) -> PreviewResponse {
        PreviewResponse {
            success,
            kind: kind.into(),
            ..Default::default()
        }
    }

    #[test]
    fn preview_response_parses_the_full_backend_contract_and_defaults() {
        let parsed: PreviewResponse = serde_json::from_value(json!({
            "success": true,
            "error": "",
            "kind": "pdf",
            "title": "report.pdf",
            "path": "C:\\Docs\\report.pdf",
            "mime": "application/pdf",
            "size": 4096,
            "text": "",
            "markdown": "",
            "toc": [{ "level": 1, "title": "Intro", "line": 3 }],
            "image": { "width": 800, "height": 600 },
            "pdf": {
                "pageCount": 5,
                "page": 2,
                "width": 595,
                "height": 842,
                "imagePath": "C:\\cache\\p2.png",
                "rendered": true
            },
            "archive": {
                "format": "zip",
                "totalEntries": 2,
                "totalFiles": 1,
                "totalFolders": 1,
                "totalUncompressedBytes": 100,
                "truncated": false,
                "entries": [{
                    "path": "a.txt",
                    "isDirectory": false,
                    "uncompressedSize": 10,
                    "compressedSize": 8,
                    "encrypted": false,
                    "modified": "2026-12-27"
                }]
            },
            "media": {
                "durationMs": 65000,
                "width": 1920,
                "height": 1080,
                "videoCodec": "h264",
                "audioCodec": "aac",
                "bitrate": 3200000,
                "hasVideo": true,
                "hasAudio": true,
                "framePaths": ["C:\\cache\\f0.png"]
            },
            "table": {
                "sheetName": "Sheet1",
                "headers": ["A", "B"],
                "rows": [["1", "2"]],
                "totalRows": 1,
                "truncated": false
            },
            "office": {
                "format": "docx",
                "paragraphCount": 12,
                "slideCount": 0,
                "sheetNames": []
            }
        }))
        .unwrap();
        assert!(parsed.success);
        assert_eq!(PreviewKind::parse(&parsed.kind), PreviewKind::Pdf);
        assert_eq!(parsed.pdf.as_ref().unwrap().page_count, 5);
        assert_eq!(parsed.pdf.as_ref().unwrap().image_path, "C:\\cache\\p2.png");
        assert_eq!(parsed.image.as_ref().unwrap().width, 800);
        assert_eq!(parsed.archive.as_ref().unwrap().entries[0].path, "a.txt");
        assert_eq!(parsed.media.as_ref().unwrap().duration_ms, 65_000);
        assert_eq!(parsed.table.as_ref().unwrap().headers, ["A", "B"]);
        assert_eq!(parsed.office.as_ref().unwrap().paragraph_count, 12);
        assert_eq!(parsed.toc[0].line, 3);

        let minimal: PreviewResponse =
            serde_json::from_value(json!({ "kind": "text", "text": "hi" })).unwrap();
        assert!(!minimal.success);
        assert!(minimal.pdf.is_none());
        assert!(minimal.toc.is_empty());
    }

    #[test]
    fn preview_response_parser_reports_host_and_payload_errors() {
        let ok = HostResponse {
            request_id: 1,
            status: 0,
            body: json!({ "success": true, "kind": "text", "text": "hello" }),
        };
        assert!(parse_preview_response(&ok).unwrap().success);

        let failed = HostResponse {
            request_id: 1,
            status: 3,
            body: json!({ "error": "locked" }),
        };
        let message = parse_preview_response(&failed).unwrap_err();
        assert!(message.contains("locked") && message.contains("错误码 3"));

        let invalid = HostResponse {
            request_id: 1,
            status: 0,
            body: json!({ "kind": 42 }),
        };
        assert!(parse_preview_response(&invalid).is_err());
        assert_eq!(
            preview_params("C:\\a.txt", 0, 1000),
            json!({ "path": "C:\\a.txt", "page": 1, "maxChars": 1000 })
        );
    }

    #[test]
    fn preview_cache_hits_and_evicts_the_oldest_entry() {
        let mut cache = PreviewCache::new(2);
        cache.insert("a", 1, response("text", true));
        cache.insert("b", 1, response("text", true));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("a", 1).is_some());
        assert!(cache.get("a", 2).is_none());
        cache.insert("c", 1, response("text", true));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("a", 1).is_none());
        assert!(cache.get("b", 1).is_some());
        assert!(cache.get("c", 1).is_some());
        cache.remove("b", 1);
        assert!(cache.get("b", 1).is_none());
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn preview_state_caches_by_path_and_page_and_drops_stale_generations() {
        let mut state = PreviewState::default();
        let request = state.begin("C:\\a.txt", 1).unwrap();
        assert_eq!(state.status(), &PreviewStatus::Loading);
        assert_eq!(state.pending(), Some(&("C:\\a.txt".to_owned(), 1)));

        assert!(state.apply(
            request.generation,
            &request.path,
            request.page,
            Ok(response("text", true))
        ));
        assert_eq!(state.status(), &PreviewStatus::Ready);
        assert_eq!(state.cache_len(), 1);
        assert!(state.pending().is_none());

        // Cached target returns immediately with no new host request.
        let next = state.begin("C:\\b.txt", 1).unwrap();
        assert!(state.begin("C:\\a.txt", 1).is_none());
        assert_eq!(state.status(), &PreviewStatus::Ready);
        assert_eq!(state.path(), "C:\\a.txt");

        // Stale response from the abandoned request is ignored.
        let current = state.begin("C:\\b.txt", 1).unwrap();
        assert!(!state.apply(
            next.generation,
            &next.path,
            next.page,
            Ok(response("text", true))
        ));
        assert!(state.apply(
            current.generation,
            &current.path,
            current.page,
            Err("disconnected".into())
        ));
        assert_eq!(state.status(), &PreviewStatus::Error("disconnected".into()));
        assert_eq!(state.cache_len(), 1);

        // Retry issues a fresh generation.
        let retry = state.retry().unwrap();
        assert_ne!(retry.generation, current.generation);
        assert_eq!(state.status(), &PreviewStatus::Loading);
    }

    #[test]
    fn preview_unsupported_and_failed_responses_map_to_distinct_statuses() {
        let mut state = PreviewState::default();
        let request = state.begin("C:\\a.bin", 1).unwrap();
        assert!(state.apply(
            request.generation,
            &request.path,
            request.page,
            Ok(response("unsupported", false))
        ));
        assert_eq!(state.status(), &PreviewStatus::Unsupported);
        assert_eq!(state.cache_len(), 0);

        let request = state.begin("C:\\b.txt", 1).unwrap();
        assert!(state.apply(
            request.generation,
            &request.path,
            request.page,
            Ok(PreviewResponse {
                success: false,
                error: "access denied".into(),
                kind: "text".into(),
                ..Default::default()
            })
        ));
        assert_eq!(
            state.status(),
            &PreviewStatus::Error("access denied".into())
        );
        assert_eq!(state.cache_len(), 0);
    }

    #[test]
    fn pdf_page_navigation_clamps_and_requests_the_new_page() {
        let mut state = PreviewState::default();
        let request = state.begin("C:\\doc.pdf", 1).unwrap();
        let mut pdf_response = response("pdf", true);
        pdf_response.pdf = Some(PreviewPdfInfo {
            page_count: 3,
            page: 1,
            rendered: true,
            ..Default::default()
        });
        assert!(state.apply(
            request.generation,
            &request.path,
            request.page,
            Ok(pdf_response)
        ));
        assert_eq!(state.pdf_page_count(), 3);
        assert!(!state.can_prev_page());
        assert!(state.can_next_page());
        assert!(state.change_page(-1).is_none());

        let next = state.change_page(1).unwrap();
        assert_eq!(next.page, 2);
        assert_eq!(state.page(), 2);
        let mut page_two = response("pdf", true);
        page_two.pdf = Some(PreviewPdfInfo {
            page_count: 3,
            page: 2,
            rendered: true,
            ..Default::default()
        });
        assert!(state.apply(next.generation, &next.path, next.page, Ok(page_two)));
        assert!(state.can_prev_page());
        assert!(state.can_next_page());

        let last = state.change_page(5).unwrap();
        assert_eq!(last.page, 3);
        let mut page_three = response("pdf", true);
        page_three.pdf = Some(PreviewPdfInfo {
            page_count: 3,
            page: 3,
            rendered: true,
            ..Default::default()
        });
        assert!(state.apply(last.generation, &last.path, last.page, Ok(page_three)));
        assert!(!state.can_next_page());
        assert!(state.change_page(1).is_none());
    }

    #[test]
    fn office_response_with_rendered_pdf_supports_page_navigation() {
        let mut state = PreviewState::default();
        let request = state.begin("C:\\Docs\\report.docx", 1).unwrap();
        let mut office = response("office", true);
        office.office = Some(PreviewOfficeInfo {
            format: "docx".into(),
            paragraph_count: 4,
            ..Default::default()
        });
        office.pdf = Some(PreviewPdfInfo {
            page_count: 2,
            page: 1,
            width: 1200,
            height: 1697,
            image_path: "C:\\cache\\office-p1.png".into(),
            rendered: true,
        });
        assert!(state.apply(request.generation, &request.path, request.page, Ok(office)));
        assert_eq!(state.kind(), PreviewKind::Office);
        assert_eq!(state.pdf_page_count(), 2);
        assert!(!state.can_prev_page());
        assert!(state.can_next_page());
        let next = state.change_page(1).unwrap();
        assert_eq!(next.page, 2);
        assert_eq!(state.page(), 2);
    }

    #[test]
    fn toc_navigation_and_scroll_helpers_are_clamped() {
        let mut state = PreviewState::default();
        let request = state.begin("C:\\doc.md", 1).unwrap();
        let mut markdown = response("markdown", true);
        markdown.markdown = "# Title\n\nText".into();
        markdown.toc = vec![
            PreviewTocItem {
                level: 1,
                title: "Title".into(),
                line: 1,
            },
            PreviewTocItem {
                level: 2,
                title: "Next".into(),
                line: 20,
            },
        ];
        assert!(state.apply(
            request.generation,
            &request.path,
            request.page,
            Ok(markdown)
        ));
        assert_eq!(state.toc_index(), 0);
        assert_eq!(state.move_toc(-1), None);
        assert_eq!(state.move_toc(1), Some(20));
        assert_eq!(state.toc_index(), 1);
        assert_eq!(state.move_toc(1), None);
        assert_eq!(state.select_toc(0), Some(1));
        assert_eq!(state.select_toc(9), None);
        assert_eq!(state.toc_index(), 0);
        assert_eq!(toc_scroll_offset(21, 20.0), 400.0);
        assert_eq!(toc_scroll_offset(0, 20.0), 0.0);

        state.set_scroll(100.0, 60.0);
        assert_eq!(state.scroll(), 60.0);
        state.scroll_by(-20.0, 60.0);
        assert_eq!(state.scroll(), 40.0);
        state.scroll_by(-100.0, 60.0);
        assert_eq!(state.scroll(), 0.0);
    }

    #[test]
    fn markdown_parser_handles_headings_lists_quotes_code_and_inline_spans() {
        let blocks = parse_markdown_blocks(
            "# Title\n\nParagraph **bold** and `code`\nstill paragraph\n\n- one\n  - two\n1. first\n> quote\n```rust\nfn main() {}\n```\n---",
        );
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Heading {
                    level: 1,
                    text: "Title".into()
                },
                MarkdownBlock::Paragraph {
                    text: "Paragraph **bold** and `code` still paragraph".into()
                },
                MarkdownBlock::ListItem {
                    indent: 0,
                    text: "one".into()
                },
                MarkdownBlock::ListItem {
                    indent: 1,
                    text: "two".into()
                },
                MarkdownBlock::ListItem {
                    indent: 0,
                    text: "first".into()
                },
                MarkdownBlock::Quote {
                    text: "quote".into()
                },
                MarkdownBlock::Code {
                    language: "rust".into(),
                    lines: vec!["fn main() {}".into()]
                },
                MarkdownBlock::Rule,
            ]
        );
        assert!(markdown_blocks_height(&blocks) > 100.0);

        assert_eq!(
            parse_inline_spans("plain **bold** and `code` *literal"),
            vec![
                InlineSpan {
                    text: "plain ".into(),
                    bold: false,
                    code: false
                },
                InlineSpan {
                    text: "bold".into(),
                    bold: true,
                    code: false
                },
                InlineSpan {
                    text: " and ".into(),
                    bold: false,
                    code: false
                },
                InlineSpan {
                    text: "code".into(),
                    bold: false,
                    code: true
                },
                InlineSpan {
                    text: " *literal".into(),
                    bold: false,
                    code: false
                },
            ]
        );
        assert!(parse_inline_spans("").is_empty());
    }

    #[test]
    fn text_line_helpers_bound_scrolling_to_content() {
        assert_eq!(
            split_text_lines("one\r\ntwo\nthree", 2),
            vec!["one".to_owned(), "two".to_owned()]
        );
        assert!(split_text_lines("", 10).is_empty());
        assert_eq!(max_line_scroll(100, 20), 80);
        assert_eq!(max_line_scroll(5, 20), 0);
        assert_eq!(visible_line_range(100, 10, 20), 10..30);
        assert_eq!(visible_line_range(100, 95, 20), 80..100);
        assert_eq!(visible_line_range(5, 0, 20), 0..5);
        assert_eq!(visible_line_range(0, 0, 20), 0..0);
    }
}
