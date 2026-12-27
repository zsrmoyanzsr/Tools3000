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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeSpanKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
    Type,
    Function,
    Punctuation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpan {
    pub text: String,
    pub kind: CodeSpanKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeLanguage {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Json,
    C,
    Cpp,
    CSharp,
    Java,
    Go,
    Sql,
    PowerShell,
    Bash,
    Html,
    Css,
    Semicolon,
    Generic,
}

/// Canonicalize a fenced-code language label so aliases such as `rs` or `py`
/// display and highlight consistently. Unknown labels are trimmed and
/// lowercased but otherwise preserved.
pub fn normalize_code_language(language: &str) -> String {
    let lower = language.trim().to_ascii_lowercase();
    let token = lower
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | ':'))
        .next()
        .unwrap_or("")
        .trim_matches(|ch| matches!(ch, '{' | '}' | '.' | '!'));
    match token {
        "rust" | "rs" => "rust",
        "python" | "py" | "py3" | "python3" => "python",
        "javascript" | "js" | "jsx" | "mjs" | "cjs" | "node" => "javascript",
        "typescript" | "ts" | "tsx" | "mts" | "cts" => "typescript",
        "json" | "jsonc" | "json5" | "geojson" => "json",
        "c" | "h" => "c",
        "cpp" | "c++" | "cc" | "cxx" | "hpp" | "hxx" | "hh" => "cpp",
        "csharp" | "cs" | "c#" | "dotnet" => "csharp",
        "java" => "java",
        "go" | "golang" => "go",
        "sql" | "mysql" | "postgres" | "postgresql" | "sqlite" | "plsql" => "sql",
        "powershell" | "ps" | "ps1" | "pwsh" | "posh" => "powershell",
        "bash" | "sh" | "zsh" | "shell" | "shellscript" | "console" => "bash",
        "html" | "htm" | "xml" | "xhtml" | "svg" | "vue" => "html",
        "css" | "scss" | "sass" | "less" => "css",
        "" => "",
        other => other,
    }
    .to_owned()
}

fn code_language(language: &str) -> CodeLanguage {
    match normalize_code_language(language).as_str() {
        "rust" => CodeLanguage::Rust,
        "python" => CodeLanguage::Python,
        "javascript" => CodeLanguage::JavaScript,
        "typescript" => CodeLanguage::TypeScript,
        "json" => CodeLanguage::Json,
        "c" => CodeLanguage::C,
        "cpp" => CodeLanguage::Cpp,
        "csharp" => CodeLanguage::CSharp,
        "java" => CodeLanguage::Java,
        "go" => CodeLanguage::Go,
        "sql" => CodeLanguage::Sql,
        "powershell" => CodeLanguage::PowerShell,
        "bash" => CodeLanguage::Bash,
        "html" => CodeLanguage::Html,
        "css" => CodeLanguage::Css,
        "ini" | "toml" | "lisp" | "elisp" | "clojure" | "asm" | "nasm" => CodeLanguage::Semicolon,
        _ => CodeLanguage::Generic,
    }
}

/// Highlight a single line of code into lossless, ordered spans.
///
/// Concatenating every `span.text` in order always reproduces `line` exactly.
pub fn highlight_code_line(language: &str, line: &str) -> Vec<CodeSpan> {
    let mut spans = Vec::new();
    if line.is_empty() {
        return spans;
    }
    let lang = code_language(language);
    if lang == CodeLanguage::Html {
        lex_html_line(line, &mut spans);
    } else {
        lex_code_line(lang, line, &mut spans);
    }
    spans
}

fn push_code_span(spans: &mut Vec<CodeSpan>, text: &str, kind: CodeSpanKind) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.kind == kind {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(CodeSpan {
        text: text.to_owned(),
        kind,
    });
}

fn line_comment_prefix(lang: CodeLanguage) -> Option<&'static str> {
    match lang {
        CodeLanguage::Rust
        | CodeLanguage::JavaScript
        | CodeLanguage::TypeScript
        | CodeLanguage::C
        | CodeLanguage::Cpp
        | CodeLanguage::CSharp
        | CodeLanguage::Java
        | CodeLanguage::Go
        | CodeLanguage::Generic => Some("//"),
        CodeLanguage::Python | CodeLanguage::PowerShell | CodeLanguage::Bash => Some("#"),
        CodeLanguage::Sql => Some("--"),
        CodeLanguage::Semicolon => Some(";"),
        CodeLanguage::Json | CodeLanguage::Html | CodeLanguage::Css => None,
    }
}

fn line_comment_allowed(lang: CodeLanguage, line: &str, index: usize) -> bool {
    match lang {
        CodeLanguage::Bash | CodeLanguage::PowerShell => {
            if index == 0 {
                return true;
            }
            let prev = line[..index].chars().next_back().unwrap_or(' ');
            prev.is_whitespace() || matches!(prev, ';' | '|' | '&' | '(' | ')' | '}')
        }
        _ => true,
    }
}

fn block_comment_markers(lang: CodeLanguage) -> Option<(&'static str, &'static str)> {
    match lang {
        CodeLanguage::Rust
        | CodeLanguage::JavaScript
        | CodeLanguage::TypeScript
        | CodeLanguage::C
        | CodeLanguage::Cpp
        | CodeLanguage::CSharp
        | CodeLanguage::Java
        | CodeLanguage::Go
        | CodeLanguage::Sql
        | CodeLanguage::Css
        | CodeLanguage::Generic => Some(("/*", "*/")),
        CodeLanguage::PowerShell => Some(("<#", "#>")),
        _ => None,
    }
}

fn lex_code_line(lang: CodeLanguage, line: &str, spans: &mut Vec<CodeSpan>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let ch = line[i..].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            let start = i;
            i += ch.len_utf8();
            while i < len {
                let next = line[i..].chars().next().unwrap_or(' ');
                if next.is_whitespace() {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            push_code_span(spans, &line[start..i], CodeSpanKind::Plain);
            continue;
        }

        if let Some(prefix) = line_comment_prefix(lang) {
            if line[i..].starts_with(prefix) && line_comment_allowed(lang, line, i) {
                push_code_span(spans, &line[i..], CodeSpanKind::Comment);
                break;
            }
        }

        if let Some((open, close)) = block_comment_markers(lang) {
            if line[i..].starts_with(open) {
                let end = line[i + open.len()..]
                    .find(close)
                    .map(|offset| i + open.len() + offset + close.len())
                    .unwrap_or(len);
                push_code_span(spans, &line[i..end], CodeSpanKind::Comment);
                i = end;
                continue;
            }
        }

        if let Some(end) = scan_code_string(lang, line, i) {
            let kind = if lang == CodeLanguage::Json && next_non_space_is_colon(line, end) {
                CodeSpanKind::Type
            } else {
                CodeSpanKind::String
            };
            push_code_span(spans, &line[i..end], kind);
            i = end;
            continue;
        }

        if lang == CodeLanguage::Css && ch == '#' {
            if let Some(end) = scan_css_hex_color(line, i) {
                push_code_span(spans, &line[i..end], CodeSpanKind::Number);
                i = end;
                continue;
            }
        }

        if lang == CodeLanguage::Rust && ch == '\'' {
            // Char literals are handled by `scan_code_string`; anything left
            // that looks like `'a` / `'static` is a lifetime.
            let end = scan_identifier(line, i + 1);
            if end > i + 1 {
                push_code_span(spans, &line[i..end], CodeSpanKind::Type);
                i = end;
                continue;
            }
        }

        if ch.is_ascii_digit() || (ch == '.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let end = scan_number(line, i);
            push_code_span(spans, &line[i..end], CodeSpanKind::Number);
            i = end;
            continue;
        }

        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let end = scan_identifier(line, i);
            if end > i {
                let kind = classify_identifier(lang, line, i, end);
                push_code_span(spans, &line[i..end], kind);
                i = end;
                continue;
            }
        }

        if lang == CodeLanguage::Css && ch == '@' {
            let end = scan_identifier(line, i + 1);
            if end > i + 1 {
                push_code_span(spans, &line[i..end], CodeSpanKind::Keyword);
                i = end;
                continue;
            }
        }

        if ch.is_ascii_punctuation() {
            push_code_span(spans, &line[i..i + 1], CodeSpanKind::Punctuation);
        } else {
            push_code_span(spans, &line[i..i + ch.len_utf8()], CodeSpanKind::Plain);
        }
        i += ch.len_utf8();
    }
}

fn next_non_space_is_colon(line: &str, end: usize) -> bool {
    line[end..].trim_start().starts_with(':')
}

fn css_property_ahead(line: &str, end: usize) -> bool {
    let rest = line[end..].trim_start();
    rest.starts_with(':') && !rest.starts_with("::")
}

fn looks_like_call(line: &str, end: usize) -> bool {
    let rest = line[end..].trim_start();
    if rest.starts_with('(') {
        return true;
    }
    if let Some(after_bang) = rest.strip_prefix('!') {
        let after_bang = after_bang.trim_start();
        return after_bang.starts_with('(')
            || after_bang.starts_with('[')
            || after_bang.starts_with('{');
    }
    false
}

fn is_pascal_type(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_uppercase() {
        return false;
    }
    let mut has_lower = false;
    for ch in chars {
        if ch.is_lowercase() {
            has_lower = true;
        } else if !(ch.is_uppercase() || ch.is_ascii_digit() || ch == '_') {
            return false;
        }
    }
    has_lower
}

fn classify_identifier(lang: CodeLanguage, line: &str, start: usize, end: usize) -> CodeSpanKind {
    let word = &line[start..end];
    let lower = word.to_ascii_lowercase();
    if is_code_keyword(lang, word, &lower) {
        return CodeSpanKind::Keyword;
    }
    if is_code_type(lang, word, &lower) {
        return CodeSpanKind::Type;
    }
    if lang == CodeLanguage::Css && css_property_ahead(line, end) {
        return CodeSpanKind::Type;
    }
    if matches!(lang, CodeLanguage::PowerShell | CodeLanguage::Bash)
        && word.starts_with('$')
        && word.len() > 1
    {
        return CodeSpanKind::Type;
    }
    if looks_like_call(line, end) {
        return CodeSpanKind::Function;
    }
    if is_pascal_type(word) {
        return CodeSpanKind::Type;
    }
    CodeSpanKind::Plain
}

fn scan_identifier(line: &str, start: usize) -> usize {
    let mut end = start;
    for (offset, ch) in line[start..].char_indices() {
        let valid = if offset == 0 {
            ch.is_alphabetic() || ch == '_' || ch == '$'
        } else {
            ch.is_alphanumeric() || ch == '_' || ch == '$'
        };
        if valid {
            end = start + offset + ch.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn scan_number(line: &str, start: usize) -> usize {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = start;
    if bytes[i] == b'0' && i + 1 < len {
        let next = bytes[i + 1];
        if matches!(next, b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
            i += 2;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            return i;
        }
    }
    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
        i += 1;
    }
    if i < len && bytes[i] == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit() {
        i += 1;
        while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
    }
    if i < len && matches!(bytes[i], b'e' | b'E') {
        let mut j = i + 1;
        if j < len && matches!(bytes[j], b'+' | b'-') {
            j += 1;
        }
        if j < len && bytes[j].is_ascii_digit() {
            i = j;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
        }
    }
    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    i
}

fn scan_css_hex_color(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
        i += 1;
    }
    let digits = i - start - 1;
    if !matches!(digits, 3 | 4 | 6 | 8) {
        return None;
    }
    if let Some(next) = line[i..].chars().next() {
        if next.is_alphanumeric() || next == '_' || next == '-' {
            return None;
        }
    }
    Some(i)
}

fn scan_quoted(
    bytes: &[u8],
    start: usize,
    quote: u8,
    escape: Option<u8>,
    double_escape: bool,
) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if escape == Some(b) {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == quote {
            if double_escape && bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_python_string(bytes: &[u8], start: usize, quote: u8) -> usize {
    let len = bytes.len();
    if start + 2 < len && bytes[start + 1] == quote && bytes[start + 2] == quote {
        let mut i = start + 3;
        while i < len {
            if bytes[i] == b'\\' {
                i = (i + 2).min(len);
                continue;
            }
            if i + 2 < len && bytes[i] == quote && bytes[i + 1] == quote && bytes[i + 2] == quote {
                return i + 3;
            }
            i += 1;
        }
        return len;
    }
    scan_quoted(bytes, start, quote, Some(b'\\'), false)
}

fn scan_rust_char(line: &str, start: usize) -> Option<usize> {
    let rest = &line[start + 1..];
    let first = rest.chars().next()?;
    if first == '\'' {
        return None;
    }
    if first == '\\' {
        let after = &rest[1..];
        let escaped = after.chars().next()?;
        let mut end = 1 + escaped.len_utf8();
        if escaped == 'x' {
            let hex_len = after[1..]
                .chars()
                .take(2)
                .map(char::len_utf8)
                .sum::<usize>();
            end = 2 + hex_len;
        } else if escaped == 'u' {
            let close = after.find('}')?;
            end = 2 + close;
        }
        let tail = &rest[end..];
        if tail.starts_with('\'') {
            return Some(start + 1 + end + 1);
        }
        return None;
    }
    let after = &rest[first.len_utf8()..];
    if after.starts_with('\'') {
        Some(start + 1 + first.len_utf8() + 1)
    } else {
        None
    }
}

fn scan_rust_string(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let first = *bytes.get(start)?;
    if first == b'r' || (first == b'b' && bytes.get(start + 1) == Some(&b'r')) {
        let mut j = if first == b'r' { start + 1 } else { start + 2 };
        let mut hashes = 0;
        while j < len && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if j < len && bytes[j] == b'"' {
            let mut k = j + 1;
            while k < len {
                if bytes[k] == b'"' {
                    let mut closing = 0;
                    while closing < hashes
                        && k + 1 + closing < len
                        && bytes[k + 1 + closing] == b'#'
                    {
                        closing += 1;
                    }
                    if closing == hashes {
                        return Some(k + 1 + hashes);
                    }
                }
                k += 1;
            }
            return Some(len);
        }
    }
    if first == b'"' {
        return Some(scan_quoted(bytes, start, b'"', Some(b'\\'), false));
    }
    if first == b'\'' {
        return scan_rust_char(line, start);
    }
    if first == b'b' {
        if bytes.get(start + 1) == Some(&b'"') {
            return Some(scan_quoted(bytes, start + 1, b'"', Some(b'\\'), false));
        }
        if bytes.get(start + 1) == Some(&b'\'') {
            return scan_rust_char(line, start + 1);
        }
    }
    None
}

fn scan_code_string(lang: CodeLanguage, line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let first = *bytes.get(start)?;
    match lang {
        CodeLanguage::Rust => scan_rust_string(line, start),
        CodeLanguage::Python => {
            if first == b'"' || first == b'\'' {
                Some(scan_python_string(bytes, start, first))
            } else {
                None
            }
        }
        CodeLanguage::JavaScript | CodeLanguage::TypeScript => {
            if first == b'"' || first == b'\'' || first == b'`' {
                Some(scan_quoted(bytes, start, first, Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Json => {
            if first == b'"' {
                Some(scan_quoted(bytes, start, b'"', Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::C | CodeLanguage::Cpp | CodeLanguage::Java => {
            if first == b'"' || first == b'\'' {
                Some(scan_quoted(bytes, start, first, Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::CSharp => {
            if first == b'"' {
                if start > 0 && bytes[start - 1] == b'@' {
                    Some(scan_quoted(bytes, start, b'"', None, true))
                } else {
                    Some(scan_quoted(bytes, start, b'"', Some(b'\\'), false))
                }
            } else if first == b'\'' {
                Some(scan_quoted(bytes, start, b'\'', Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Go => {
            if first == b'`' {
                Some(scan_quoted(bytes, start, b'`', None, false))
            } else if first == b'"' || first == b'\'' {
                Some(scan_quoted(bytes, start, first, Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Sql => {
            if first == b'\'' || first == b'"' {
                Some(scan_quoted(bytes, start, first, None, true))
            } else {
                None
            }
        }
        CodeLanguage::PowerShell => {
            if first == b'\'' {
                Some(scan_quoted(bytes, start, b'\'', None, true))
            } else if first == b'"' {
                Some(scan_quoted(bytes, start, b'"', Some(b'`'), true))
            } else {
                None
            }
        }
        CodeLanguage::Bash => {
            if first == b'\'' {
                Some(scan_quoted(bytes, start, b'\'', None, false))
            } else if first == b'"' {
                Some(scan_quoted(bytes, start, b'"', Some(b'\\'), false))
            } else if first == b'`' {
                Some(scan_quoted(bytes, start, b'`', Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Css => {
            if first == b'"' || first == b'\'' {
                Some(scan_quoted(bytes, start, first, Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Semicolon | CodeLanguage::Generic => {
            if first == b'"' || first == b'\'' {
                Some(scan_quoted(bytes, start, first, Some(b'\\'), false))
            } else {
                None
            }
        }
        CodeLanguage::Html => None,
    }
}

fn scan_html_name(line: &str, start: usize) -> usize {
    let mut end = start;
    for (offset, ch) in line[start..].char_indices() {
        let valid = if offset == 0 {
            ch.is_alphabetic() || ch == '_'
        } else {
            ch.is_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')
        };
        if valid {
            end = start + offset + ch.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn lex_html_line(line: &str, spans: &mut Vec<CodeSpan>) {
    let len = line.len();
    let mut i = 0;
    let mut in_tag = false;
    while i < len {
        if in_tag {
            let ch = line[i..].chars().next().unwrap_or(' ');
            if ch.is_whitespace() {
                let start = i;
                i += ch.len_utf8();
                while i < len {
                    let next = line[i..].chars().next().unwrap_or(' ');
                    if next.is_whitespace() {
                        i += next.len_utf8();
                    } else {
                        break;
                    }
                }
                push_code_span(spans, &line[start..i], CodeSpanKind::Plain);
                continue;
            }
            if line[i..].starts_with("/>") {
                push_code_span(spans, "/>", CodeSpanKind::Punctuation);
                i += 2;
                in_tag = false;
                continue;
            }
            if line[i..].starts_with("?>") {
                push_code_span(spans, "?>", CodeSpanKind::Punctuation);
                i += 2;
                in_tag = false;
                continue;
            }
            if ch == '>' {
                push_code_span(spans, ">", CodeSpanKind::Punctuation);
                i += 1;
                in_tag = false;
                continue;
            }
            if ch == '=' {
                push_code_span(spans, "=", CodeSpanKind::Punctuation);
                i += 1;
                continue;
            }
            if ch == '"' || ch == '\'' {
                let end = scan_quoted(line.as_bytes(), i, ch as u8, None, false);
                push_code_span(spans, &line[i..end], CodeSpanKind::String);
                i = end;
                continue;
            }
            let start = i;
            while i < len {
                let c = line[i..].chars().next().unwrap_or(' ');
                if c.is_whitespace() || matches!(c, '=' | '>' | '/' | '"' | '\'' | '?') {
                    break;
                }
                i += c.len_utf8();
            }
            if i == start {
                let advance = ch.len_utf8();
                push_code_span(
                    spans,
                    &line[start..start + advance],
                    CodeSpanKind::Punctuation,
                );
                i = start + advance;
            } else {
                push_code_span(spans, &line[start..i], CodeSpanKind::Type);
            }
            continue;
        }

        if line[i..].starts_with("<!--") {
            let end = line[i + 4..]
                .find("-->")
                .map(|offset| i + 4 + offset + 3)
                .unwrap_or(len);
            push_code_span(spans, &line[i..end], CodeSpanKind::Comment);
            i = end;
            continue;
        }
        if line[i..].starts_with("</") {
            push_code_span(spans, "</", CodeSpanKind::Punctuation);
            i += 2;
            let end = scan_html_name(line, i);
            if end > i {
                push_code_span(spans, &line[i..end], CodeSpanKind::Keyword);
                i = end;
            }
            in_tag = true;
            continue;
        }
        if line[i..].starts_with("<!") || line[i..].starts_with("<?") {
            push_code_span(spans, &line[i..i + 2], CodeSpanKind::Punctuation);
            i += 2;
            let end = scan_html_name(line, i);
            if end > i {
                push_code_span(spans, &line[i..end], CodeSpanKind::Keyword);
                i = end;
            }
            in_tag = true;
            continue;
        }
        if line[i..].starts_with('<')
            && line[i + 1..]
                .chars()
                .next()
                .is_some_and(char::is_alphabetic)
        {
            push_code_span(spans, "<", CodeSpanKind::Punctuation);
            i += 1;
            let end = scan_html_name(line, i);
            push_code_span(spans, &line[i..end], CodeSpanKind::Keyword);
            i = end;
            in_tag = true;
            continue;
        }
        if line[i..].starts_with('&') {
            if let Some(semi) = line[i..].find(';') {
                let entity = &line[i + 1..i + semi];
                if !entity.is_empty()
                    && entity.len() <= 10
                    && entity
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '#')
                {
                    push_code_span(spans, &line[i..i + semi + 1], CodeSpanKind::Number);
                    i += semi + 1;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        let advance = ch.len_utf8();
        push_code_span(spans, &line[i..i + advance], CodeSpanKind::Plain);
        i += advance;
    }
}

fn is_code_keyword(lang: CodeLanguage, word: &str, lower: &str) -> bool {
    match lang {
        CodeLanguage::Rust => matches!(
            word,
            "as" | "async"
                | "await"
                | "break"
                | "const"
                | "continue"
                | "crate"
                | "dyn"
                | "else"
                | "enum"
                | "extern"
                | "false"
                | "fn"
                | "for"
                | "if"
                | "impl"
                | "in"
                | "let"
                | "loop"
                | "macro_rules"
                | "match"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "return"
                | "self"
                | "Self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "true"
                | "type"
                | "union"
                | "unsafe"
                | "use"
                | "where"
                | "while"
                | "yield"
        ),
        CodeLanguage::Python => matches!(
            word,
            "False"
                | "None"
                | "True"
                | "and"
                | "as"
                | "assert"
                | "async"
                | "await"
                | "break"
                | "case"
                | "class"
                | "continue"
                | "def"
                | "del"
                | "elif"
                | "else"
                | "except"
                | "finally"
                | "for"
                | "from"
                | "global"
                | "if"
                | "import"
                | "in"
                | "is"
                | "lambda"
                | "match"
                | "nonlocal"
                | "not"
                | "or"
                | "pass"
                | "raise"
                | "return"
                | "try"
                | "while"
                | "with"
                | "yield"
        ),
        CodeLanguage::JavaScript => matches!(
            word,
            "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "debugger"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "from"
                | "function"
                | "get"
                | "if"
                | "import"
                | "in"
                | "instanceof"
                | "let"
                | "new"
                | "null"
                | "of"
                | "return"
                | "set"
                | "static"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "typeof"
                | "undefined"
                | "var"
                | "void"
                | "while"
                | "with"
                | "yield"
        ),
        CodeLanguage::TypeScript => matches!(
            word,
            "abstract"
                | "as"
                | "asserts"
                | "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "debugger"
                | "declare"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "enum"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "from"
                | "function"
                | "get"
                | "if"
                | "implements"
                | "import"
                | "in"
                | "infer"
                | "instanceof"
                | "interface"
                | "is"
                | "keyof"
                | "let"
                | "module"
                | "namespace"
                | "new"
                | "null"
                | "of"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "require"
                | "return"
                | "satisfies"
                | "set"
                | "static"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "type"
                | "typeof"
                | "undefined"
                | "var"
                | "void"
                | "while"
                | "with"
                | "yield"
        ),
        CodeLanguage::Json => matches!(word, "true" | "false" | "null"),
        CodeLanguage::C => matches!(
            word,
            "NULL"
                | "_Alignas"
                | "_Alignof"
                | "_Atomic"
                | "_Bool"
                | "_Generic"
                | "_Noreturn"
                | "_Static_assert"
                | "_Thread_local"
                | "auto"
                | "break"
                | "case"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "else"
                | "enum"
                | "extern"
                | "for"
                | "goto"
                | "if"
                | "inline"
                | "register"
                | "restrict"
                | "return"
                | "sizeof"
                | "static"
                | "struct"
                | "switch"
                | "typedef"
                | "union"
                | "volatile"
                | "while"
        ),
        CodeLanguage::Cpp => matches!(
            word,
            "NULL"
                | "alignas"
                | "alignof"
                | "and"
                | "and_eq"
                | "asm"
                | "auto"
                | "bitand"
                | "bitor"
                | "bool"
                | "break"
                | "case"
                | "catch"
                | "char"
                | "char8_t"
                | "char16_t"
                | "char32_t"
                | "class"
                | "compl"
                | "concept"
                | "const"
                | "const_cast"
                | "consteval"
                | "constexpr"
                | "constinit"
                | "continue"
                | "co_await"
                | "co_return"
                | "co_yield"
                | "decltype"
                | "default"
                | "delete"
                | "do"
                | "double"
                | "dynamic_cast"
                | "else"
                | "enum"
                | "explicit"
                | "export"
                | "extern"
                | "false"
                | "float"
                | "for"
                | "friend"
                | "goto"
                | "if"
                | "inline"
                | "int"
                | "long"
                | "mutable"
                | "namespace"
                | "new"
                | "noexcept"
                | "not"
                | "not_eq"
                | "nullptr"
                | "operator"
                | "or"
                | "or_eq"
                | "private"
                | "protected"
                | "public"
                | "register"
                | "reinterpret_cast"
                | "requires"
                | "return"
                | "short"
                | "signed"
                | "sizeof"
                | "static"
                | "static_assert"
                | "static_cast"
                | "struct"
                | "switch"
                | "template"
                | "this"
                | "thread_local"
                | "throw"
                | "true"
                | "try"
                | "typedef"
                | "typeid"
                | "typename"
                | "union"
                | "unsigned"
                | "using"
                | "virtual"
                | "void"
                | "volatile"
                | "wchar_t"
                | "while"
                | "xor"
                | "xor_eq"
        ),
        CodeLanguage::CSharp => matches!(
            word,
            "abstract"
                | "as"
                | "async"
                | "await"
                | "base"
                | "bool"
                | "break"
                | "byte"
                | "case"
                | "catch"
                | "char"
                | "checked"
                | "class"
                | "const"
                | "continue"
                | "decimal"
                | "default"
                | "delegate"
                | "do"
                | "double"
                | "else"
                | "enum"
                | "event"
                | "explicit"
                | "extern"
                | "false"
                | "finally"
                | "fixed"
                | "float"
                | "for"
                | "foreach"
                | "get"
                | "goto"
                | "if"
                | "implicit"
                | "in"
                | "init"
                | "int"
                | "interface"
                | "internal"
                | "is"
                | "lock"
                | "long"
                | "nameof"
                | "namespace"
                | "new"
                | "null"
                | "object"
                | "operator"
                | "out"
                | "override"
                | "params"
                | "partial"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "record"
                | "ref"
                | "required"
                | "return"
                | "sbyte"
                | "sealed"
                | "set"
                | "short"
                | "sizeof"
                | "stackalloc"
                | "static"
                | "string"
                | "struct"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "typeof"
                | "uint"
                | "ulong"
                | "unchecked"
                | "unsafe"
                | "ushort"
                | "using"
                | "var"
                | "virtual"
                | "void"
                | "volatile"
                | "when"
                | "where"
                | "while"
                | "with"
                | "yield"
        ),
        CodeLanguage::Java => matches!(
            word,
            "abstract"
                | "assert"
                | "boolean"
                | "break"
                | "byte"
                | "case"
                | "catch"
                | "char"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "double"
                | "else"
                | "enum"
                | "extends"
                | "false"
                | "final"
                | "finally"
                | "float"
                | "for"
                | "goto"
                | "if"
                | "implements"
                | "import"
                | "instanceof"
                | "int"
                | "interface"
                | "long"
                | "native"
                | "new"
                | "null"
                | "package"
                | "permits"
                | "private"
                | "protected"
                | "public"
                | "record"
                | "return"
                | "sealed"
                | "short"
                | "static"
                | "strictfp"
                | "super"
                | "switch"
                | "synchronized"
                | "this"
                | "throw"
                | "throws"
                | "transient"
                | "true"
                | "try"
                | "var"
                | "void"
                | "volatile"
                | "while"
                | "yield"
        ),
        CodeLanguage::Go => matches!(
            word,
            "break"
                | "case"
                | "chan"
                | "const"
                | "continue"
                | "default"
                | "defer"
                | "else"
                | "fallthrough"
                | "for"
                | "func"
                | "go"
                | "goto"
                | "if"
                | "import"
                | "interface"
                | "map"
                | "package"
                | "range"
                | "return"
                | "select"
                | "struct"
                | "switch"
                | "type"
                | "var"
        ),
        CodeLanguage::Sql => matches!(
            lower,
            "all"
                | "alter"
                | "and"
                | "as"
                | "asc"
                | "begin"
                | "between"
                | "by"
                | "cascade"
                | "case"
                | "check"
                | "commit"
                | "constraint"
                | "create"
                | "cross"
                | "database"
                | "default"
                | "delete"
                | "desc"
                | "distinct"
                | "drop"
                | "else"
                | "end"
                | "exists"
                | "false"
                | "foreign"
                | "from"
                | "full"
                | "grant"
                | "group"
                | "having"
                | "if"
                | "ignore"
                | "in"
                | "index"
                | "inner"
                | "insert"
                | "into"
                | "is"
                | "join"
                | "key"
                | "left"
                | "like"
                | "limit"
                | "not"
                | "null"
                | "offset"
                | "on"
                | "or"
                | "order"
                | "outer"
                | "over"
                | "partition"
                | "primary"
                | "references"
                | "replace"
                | "returning"
                | "revoke"
                | "right"
                | "rollback"
                | "schema"
                | "select"
                | "set"
                | "table"
                | "then"
                | "top"
                | "transaction"
                | "true"
                | "truncate"
                | "union"
                | "unique"
                | "update"
                | "use"
                | "values"
                | "view"
                | "when"
                | "where"
                | "window"
                | "with"
        ),
        CodeLanguage::PowerShell => matches!(
            lower,
            "begin"
                | "break"
                | "catch"
                | "class"
                | "continue"
                | "data"
                | "define"
                | "do"
                | "dynamicparam"
                | "else"
                | "elseif"
                | "end"
                | "enum"
                | "exit"
                | "false"
                | "filter"
                | "finally"
                | "for"
                | "foreach"
                | "from"
                | "function"
                | "hidden"
                | "if"
                | "in"
                | "null"
                | "param"
                | "process"
                | "return"
                | "static"
                | "switch"
                | "throw"
                | "trap"
                | "true"
                | "try"
                | "until"
                | "using"
                | "var"
                | "while"
                | "workflow"
        ),
        CodeLanguage::Bash => matches!(
            word,
            "alias"
                | "break"
                | "case"
                | "continue"
                | "coproc"
                | "declare"
                | "do"
                | "done"
                | "elif"
                | "else"
                | "esac"
                | "eval"
                | "exec"
                | "exit"
                | "export"
                | "false"
                | "fi"
                | "for"
                | "function"
                | "if"
                | "in"
                | "local"
                | "readonly"
                | "return"
                | "select"
                | "set"
                | "shift"
                | "source"
                | "then"
                | "time"
                | "trap"
                | "true"
                | "typeset"
                | "unalias"
                | "unset"
                | "until"
                | "while"
        ),
        CodeLanguage::Css => matches!(
            lower,
            "absolute"
                | "auto"
                | "black"
                | "block"
                | "blue"
                | "bold"
                | "border-box"
                | "bottom"
                | "calc"
                | "center"
                | "column"
                | "contain"
                | "content-box"
                | "cover"
                | "currentcolor"
                | "dashed"
                | "default"
                | "dotted"
                | "double"
                | "fill"
                | "fixed"
                | "flex"
                | "gray"
                | "green"
                | "grey"
                | "grid"
                | "hidden"
                | "hsl"
                | "hsla"
                | "important"
                | "inherit"
                | "initial"
                | "inline"
                | "inline-block"
                | "inline-flex"
                | "inline-grid"
                | "italic"
                | "left"
                | "linear-gradient"
                | "none"
                | "normal"
                | "nowrap"
                | "pointer"
                | "radial-gradient"
                | "red"
                | "relative"
                | "revert"
                | "rgb"
                | "rgba"
                | "right"
                | "row"
                | "scroll"
                | "solid"
                | "space-around"
                | "space-between"
                | "space-evenly"
                | "static"
                | "sticky"
                | "stroke"
                | "top"
                | "transparent"
                | "unset"
                | "url"
                | "var"
                | "visible"
                | "white"
                | "wrap"
        ),
        CodeLanguage::Semicolon | CodeLanguage::Generic => {
            matches!(lower, "true" | "false" | "null")
        }
        CodeLanguage::Html => false,
    }
}

fn is_code_type(lang: CodeLanguage, word: &str, lower: &str) -> bool {
    match lang {
        CodeLanguage::Rust => matches!(
            word,
            "Arc"
                | "AsMut"
                | "AsRef"
                | "BTreeMap"
                | "BTreeSet"
                | "Box"
                | "Cell"
                | "Clone"
                | "Copy"
                | "Cow"
                | "Debug"
                | "Default"
                | "Display"
                | "Duration"
                | "Eq"
                | "Err"
                | "From"
                | "HashMap"
                | "HashSet"
                | "Hash"
                | "Instant"
                | "Into"
                | "Iterator"
                | "Mutex"
                | "None"
                | "Ok"
                | "Option"
                | "Ord"
                | "Ordering"
                | "PartialEq"
                | "PartialOrd"
                | "Path"
                | "PathBuf"
                | "Rc"
                | "RefCell"
                | "Result"
                | "RwLock"
                | "Send"
                | "Sized"
                | "Some"
                | "String"
                | "Sync"
                | "Vec"
                | "VecDeque"
                | "bool"
                | "char"
                | "f32"
                | "f64"
                | "i128"
                | "i16"
                | "i32"
                | "i64"
                | "i8"
                | "isize"
                | "str"
                | "u128"
                | "u16"
                | "u32"
                | "u64"
                | "u8"
                | "usize"
        ),
        CodeLanguage::Python => matches!(
            word,
            "Exception"
                | "IndexError"
                | "KeyError"
                | "OSError"
                | "RuntimeError"
                | "StopIteration"
                | "TypeError"
                | "ValueError"
                | "bool"
                | "bytearray"
                | "bytes"
                | "complex"
                | "dict"
                | "float"
                | "frozenset"
                | "int"
                | "list"
                | "memoryview"
                | "object"
                | "range"
                | "set"
                | "slice"
                | "str"
                | "tuple"
                | "type"
        ),
        CodeLanguage::JavaScript => matches!(
            word,
            "Array"
                | "ArrayBuffer"
                | "BigInt"
                | "Boolean"
                | "DataView"
                | "Date"
                | "Error"
                | "Float64Array"
                | "Function"
                | "Int32Array"
                | "JSON"
                | "Map"
                | "Math"
                | "Number"
                | "Object"
                | "Promise"
                | "Proxy"
                | "RangeError"
                | "Reflect"
                | "RegExp"
                | "Set"
                | "String"
                | "Symbol"
                | "TypeError"
                | "Uint8Array"
                | "WeakMap"
                | "WeakSet"
        ),
        CodeLanguage::TypeScript => matches!(
            word,
            "Array"
                | "ArrayBuffer"
                | "Awaited"
                | "BigInt"
                | "Boolean"
                | "DataView"
                | "Date"
                | "Error"
                | "Exclude"
                | "Extract"
                | "Float64Array"
                | "Function"
                | "Int32Array"
                | "JSON"
                | "Map"
                | "Math"
                | "NonNullable"
                | "Number"
                | "Object"
                | "Omit"
                | "Parameters"
                | "Partial"
                | "Pick"
                | "Promise"
                | "Proxy"
                | "RangeError"
                | "Readonly"
                | "Record"
                | "Reflect"
                | "RegExp"
                | "Required"
                | "ReturnType"
                | "Set"
                | "String"
                | "Symbol"
                | "TypeError"
                | "Uint8Array"
                | "WeakMap"
                | "WeakSet"
                | "any"
                | "bigint"
                | "boolean"
                | "never"
                | "number"
                | "object"
                | "string"
                | "symbol"
                | "unknown"
        ),
        CodeLanguage::Json => false,
        CodeLanguage::C => matches!(
            word,
            "FILE"
                | "bool"
                | "double"
                | "float"
                | "int"
                | "int16_t"
                | "int32_t"
                | "int64_t"
                | "int8_t"
                | "intptr_t"
                | "long"
                | "ptrdiff_t"
                | "short"
                | "signed"
                | "size_t"
                | "ssize_t"
                | "uint16_t"
                | "uint32_t"
                | "uint64_t"
                | "uint8_t"
                | "uintptr_t"
                | "unsigned"
                | "void"
                | "wchar_t"
        ),
        CodeLanguage::Cpp => matches!(
            word,
            "FILE"
                | "array"
                | "deque"
                | "double"
                | "float"
                | "int"
                | "int16_t"
                | "int32_t"
                | "int64_t"
                | "int8_t"
                | "intptr_t"
                | "istream"
                | "list"
                | "long"
                | "map"
                | "optional"
                | "ostream"
                | "pair"
                | "priority_queue"
                | "ptrdiff_t"
                | "queue"
                | "set"
                | "shared_ptr"
                | "short"
                | "signed"
                | "size_t"
                | "ssize_t"
                | "stack"
                | "string"
                | "string_view"
                | "stringstream"
                | "tuple"
                | "uint16_t"
                | "uint32_t"
                | "uint64_t"
                | "uint8_t"
                | "uintptr_t"
                | "unique_ptr"
                | "unordered_map"
                | "unordered_set"
                | "unsigned"
                | "variant"
                | "vector"
                | "void"
                | "wchar_t"
                | "weak_ptr"
                | "wstring"
        ),
        CodeLanguage::CSharp => matches!(
            word,
            "Action"
                | "Array"
                | "Boolean"
                | "Byte"
                | "CancellationToken"
                | "Char"
                | "Console"
                | "Convert"
                | "DateTime"
                | "Decimal"
                | "Dictionary"
                | "Double"
                | "Exception"
                | "Func"
                | "Guid"
                | "HashSet"
                | "ICollection"
                | "IDictionary"
                | "IEnumerable"
                | "IList"
                | "Int32"
                | "Int64"
                | "List"
                | "Math"
                | "Memory"
                | "Nullable"
                | "Object"
                | "Span"
                | "Stream"
                | "String"
                | "StringBuilder"
                | "Task"
                | "TimeSpan"
                | "ValueTask"
        ),
        CodeLanguage::Java => matches!(
            word,
            "ArrayList"
                | "Arrays"
                | "Boolean"
                | "Byte"
                | "Character"
                | "Collection"
                | "Collections"
                | "Double"
                | "Duration"
                | "Exception"
                | "Float"
                | "HashMap"
                | "HashSet"
                | "Instant"
                | "Integer"
                | "Iterable"
                | "LinkedList"
                | "List"
                | "LocalDate"
                | "LocalDateTime"
                | "Long"
                | "Map"
                | "Math"
                | "Object"
                | "Objects"
                | "Optional"
                | "RuntimeException"
                | "Set"
                | "Short"
                | "Stream"
                | "String"
                | "StringBuilder"
                | "System"
                | "Thread"
                | "TreeMap"
        ),
        CodeLanguage::Go => matches!(
            word,
            "any"
                | "bool"
                | "byte"
                | "complex128"
                | "complex64"
                | "error"
                | "float32"
                | "float64"
                | "int"
                | "int16"
                | "int32"
                | "int64"
                | "int8"
                | "rune"
                | "string"
                | "uint"
                | "uint16"
                | "uint32"
                | "uint64"
                | "uint8"
                | "uintptr"
        ),
        CodeLanguage::Sql => matches!(
            lower,
            "bigint"
                | "bigserial"
                | "blob"
                | "bool"
                | "boolean"
                | "bytea"
                | "char"
                | "date"
                | "datetime"
                | "decimal"
                | "double"
                | "float"
                | "int"
                | "integer"
                | "json"
                | "nchar"
                | "numeric"
                | "nvarchar"
                | "real"
                | "serial"
                | "smallint"
                | "text"
                | "time"
                | "timestamp"
                | "tinyint"
                | "uuid"
                | "varchar"
        ),
        CodeLanguage::PowerShell => matches!(
            lower,
            "array"
                | "bool"
                | "boolean"
                | "datetime"
                | "decimal"
                | "double"
                | "float"
                | "guid"
                | "hashtable"
                | "int"
                | "int32"
                | "int64"
                | "long"
                | "object"
                | "psobject"
                | "pscustomobject"
                | "scriptblock"
                | "string"
                | "timespan"
                | "void"
        ),
        CodeLanguage::Bash
        | CodeLanguage::Html
        | CodeLanguage::Css
        | CodeLanguage::Semicolon
        | CodeLanguage::Generic => false,
    }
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

    fn assert_code_lossless(language: &str, line: &str) -> Vec<CodeSpan> {
        let spans = highlight_code_line(language, line);
        let rebuilt: String = spans.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(rebuilt, line, "language={language} line={line:?}");
        spans
    }

    fn has_code_span(spans: &[CodeSpan], text: &str, kind: CodeSpanKind) -> bool {
        spans
            .iter()
            .any(|span| span.text == text && span.kind == kind)
    }

    fn has_code_kind(spans: &[CodeSpan], kind: CodeSpanKind) -> bool {
        spans.iter().any(|span| span.kind == kind)
    }

    #[test]
    fn code_language_aliases_normalize_to_canonical_names() {
        assert_eq!(normalize_code_language("rs"), "rust");
        assert_eq!(normalize_code_language("Rust"), "rust");
        assert_eq!(normalize_code_language("py"), "python");
        assert_eq!(normalize_code_language("py3"), "python");
        assert_eq!(normalize_code_language("js"), "javascript");
        assert_eq!(normalize_code_language("JSX"), "javascript");
        assert_eq!(normalize_code_language("ts"), "typescript");
        assert_eq!(normalize_code_language("tsx"), "typescript");
        assert_eq!(normalize_code_language("sh"), "bash");
        assert_eq!(normalize_code_language("shell"), "bash");
        assert_eq!(normalize_code_language("ps1"), "powershell");
        assert_eq!(normalize_code_language("pwsh"), "powershell");
        assert_eq!(normalize_code_language("c++"), "cpp");
        assert_eq!(normalize_code_language("cc"), "cpp");
        assert_eq!(normalize_code_language("cs"), "csharp");
        assert_eq!(normalize_code_language("c#"), "csharp");
        assert_eq!(normalize_code_language("htm"), "html");
        assert_eq!(normalize_code_language("xml"), "html");
        assert_eq!(normalize_code_language("scss"), "css");
        assert_eq!(normalize_code_language("rust,no_run"), "rust");
        assert_eq!(normalize_code_language("  py  "), "python");
        assert_eq!(normalize_code_language(""), "");
        assert_eq!(normalize_code_language("CustomLang"), "customlang");
    }

    #[test]
    fn code_highlight_rust_handles_keywords_strings_comments_and_numbers() {
        let line = r#"let mut count: u32 = 42; // count items"#;
        let spans = assert_code_lossless("rust", line);
        assert!(has_code_span(&spans, "let", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "mut", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "u32", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "42", CodeSpanKind::Number));
        assert!(has_code_span(
            &spans,
            "// count items",
            CodeSpanKind::Comment
        ));

        let spans = assert_code_lossless("rs", "fn main() { println!(\"hi\"); }");
        assert!(has_code_span(&spans, "fn", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "main", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "println", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "\"hi\"", CodeSpanKind::String));

        let spans = assert_code_lossless("rust", r#"let s = "a\"b"; // tail"#);
        assert!(has_code_span(&spans, r#""a\"b""#, CodeSpanKind::String));
        assert!(has_code_span(&spans, "// tail", CodeSpanKind::Comment));

        let spans = assert_code_lossless("rust", "let x = 1; /* block */ let y = 2;");
        assert!(has_code_span(&spans, "/* block */", CodeSpanKind::Comment));
        assert!(has_code_span(&spans, "1", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "2", CodeSpanKind::Number));

        let spans = assert_code_lossless("rust", r##"let r = r#"say "hi""#;"##);
        assert!(has_code_span(
            &spans,
            r##"r#"say "hi""#"##,
            CodeSpanKind::String
        ));

        let spans = assert_code_lossless("rust", r"let c = '\'';");
        assert!(has_code_span(&spans, r"'\''", CodeSpanKind::String));

        let spans = assert_code_lossless("rust", "fn f<'a>(x: &'a str) -> &'a str { x }");
        assert!(has_code_span(&spans, "'a", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "str", CodeSpanKind::Type));

        let spans = assert_code_lossless("rust", "let v = Vec::new();");
        assert!(has_code_span(&spans, "Vec", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "new", CodeSpanKind::Function));

        let spans = assert_code_lossless("rust", "let url = \"http://example.com\"; // real");
        assert!(has_code_span(
            &spans,
            "\"http://example.com\"",
            CodeSpanKind::String
        ));
        assert!(has_code_span(&spans, "// real", CodeSpanKind::Comment));

        let spans = assert_code_lossless("rust", "let 名称 = \"你好\"; // 注释");
        assert!(has_code_span(&spans, "\"你好\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "// 注释", CodeSpanKind::Comment));
    }

    #[test]
    fn code_highlight_does_not_match_keywords_inside_identifiers() {
        let spans = assert_code_lossless("rust", "let_x = fnx; return_value");
        assert!(!has_code_kind(&spans, CodeSpanKind::Keyword));

        let spans = assert_code_lossless("python", "defx = 1; import_os = 2");
        assert!(!has_code_kind(&spans, CodeSpanKind::Keyword));

        let spans = assert_code_lossless("c", "intx = 1; return_val = 2;");
        assert!(!has_code_kind(&spans, CodeSpanKind::Keyword));

        let spans = assert_code_lossless("javascript", "constant = 1; returned = 2;");
        assert!(!has_code_kind(&spans, CodeSpanKind::Keyword));
    }

    #[test]
    fn code_highlight_python_and_javascript_spans() {
        let spans = assert_code_lossless("python", "def greet(name): return f\"hi {name}\" # note");
        assert!(has_code_span(&spans, "def", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "return", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "greet", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "\"hi {name}\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "# note", CodeSpanKind::Comment));

        let spans = assert_code_lossless("py", "x = \"\"\"doc\"\"\"  # tail");
        assert!(has_code_span(
            &spans,
            "\"\"\"doc\"\"\"",
            CodeSpanKind::String
        ));
        assert!(has_code_span(&spans, "# tail", CodeSpanKind::Comment));

        let spans = assert_code_lossless(
            "js",
            "const total = items.reduce((sum, item) => sum + item, 0); // sum",
        );
        assert!(has_code_span(&spans, "const", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "reduce", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "0", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "// sum", CodeSpanKind::Comment));

        let spans = assert_code_lossless("javascript", "const msg = `hello ${name}`;");
        assert!(has_code_span(
            &spans,
            "`hello ${name}`",
            CodeSpanKind::String
        ));

        let spans = assert_code_lossless("typescript", "interface User { readonly id: number; }");
        assert!(has_code_span(&spans, "interface", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "readonly", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "User", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "number", CodeSpanKind::Type));
    }

    #[test]
    fn code_highlight_json_marks_keys_literals_and_numbers() {
        let line = r#"{"name": "qiankun", "count": 3, "ok": true, "active": false, "ratio": 1.5}"#;
        let spans = assert_code_lossless("json", line);
        assert!(has_code_span(&spans, "\"name\"", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "\"qiankun\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "3", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "true", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "false", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "1.5", CodeSpanKind::Number));
    }

    #[test]
    fn code_highlight_c_family_languages() {
        let spans = assert_code_lossless("c", "int main(void) { return 0; /* ok */ }");
        assert!(has_code_span(&spans, "int", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "main", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "return", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "0", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "/* ok */", CodeSpanKind::Comment));

        let spans = assert_code_lossless("cpp", "std::vector<int> values; // list");
        assert!(has_code_span(&spans, "vector", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "int", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "// list", CodeSpanKind::Comment));

        let spans = assert_code_lossless("csharp", "public static void Main() { var x = \"hi\"; }");
        assert!(has_code_span(&spans, "public", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "void", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "Main", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "\"hi\"", CodeSpanKind::String));

        let spans = assert_code_lossless("csharp", r#"var path = @"C:\temp\"; // tail"#);
        assert!(has_code_span(&spans, r#""C:\temp\""#, CodeSpanKind::String));
        assert!(has_code_span(&spans, "// tail", CodeSpanKind::Comment));

        let spans = assert_code_lossless(
            "java",
            "public static void main(String[] args) { System.out.println(\"hi\"); }",
        );
        assert!(has_code_span(&spans, "public", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "main", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "String", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "println", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "\"hi\"", CodeSpanKind::String));

        let spans = assert_code_lossless("go", "func main() { x := 42 // ok");
        assert!(has_code_span(&spans, "func", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "main", CodeSpanKind::Function));
        assert!(has_code_span(&spans, "42", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "// ok", CodeSpanKind::Comment));
    }

    #[test]
    fn code_highlight_sql_powershell_and_bash() {
        let spans = assert_code_lossless(
            "sql",
            "SELECT id, name FROM users WHERE age >= 18 -- filter",
        );
        assert!(has_code_span(&spans, "SELECT", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "FROM", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "WHERE", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "18", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "-- filter", CodeSpanKind::Comment));

        let spans = assert_code_lossless(
            "powershell",
            "function Get-Item { param($Path) return $Path } # note",
        );
        assert!(has_code_span(&spans, "function", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "param", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "return", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "$Path", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "# note", CodeSpanKind::Comment));

        let spans = assert_code_lossless("bash", "if [ -f \"$file\" ]; then echo \"ok\" # done");
        assert!(has_code_span(&spans, "if", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "then", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "\"$file\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "\"ok\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "# done", CodeSpanKind::Comment));

        let spans = assert_code_lossless("sh", "echo $# ${#arr}");
        assert!(!has_code_kind(&spans, CodeSpanKind::Comment));
    }

    #[test]
    fn code_highlight_html_and_css() {
        let spans =
            assert_code_lossless("html", "<!-- note --><div class=\"box\">text &amp;</div>");
        assert!(has_code_span(
            &spans,
            "<!-- note -->",
            CodeSpanKind::Comment
        ));
        assert!(has_code_span(&spans, "div", CodeSpanKind::Keyword));
        assert!(has_code_span(&spans, "class", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "\"box\"", CodeSpanKind::String));
        assert!(has_code_span(&spans, "&amp;", CodeSpanKind::Number));

        let spans = assert_code_lossless(
            "css",
            "/* base */ .box { color: #ff8800; margin: 12px; display: flex; }",
        );
        assert!(has_code_span(&spans, "/* base */", CodeSpanKind::Comment));
        assert!(has_code_span(&spans, "color", CodeSpanKind::Type));
        assert!(has_code_span(&spans, "#ff8800", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "12px", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "flex", CodeSpanKind::Keyword));
    }

    #[test]
    fn code_highlight_unknown_and_empty_lines_are_safe() {
        assert!(highlight_code_line("rust", "").is_empty());
        assert!(highlight_code_line("unknown-lang", "").is_empty());
        let spans = assert_code_lossless("unknown-lang", "count = 12 // note");
        assert!(has_code_span(&spans, "12", CodeSpanKind::Number));
        assert!(has_code_span(&spans, "// note", CodeSpanKind::Comment));
        let spans = assert_code_lossless("unknown-lang", "label = \"x\"");
        assert!(has_code_span(&spans, "\"x\"", CodeSpanKind::String));
        let spans = assert_code_lossless("unknown-lang", "   ");
        assert_eq!(
            spans,
            vec![CodeSpan {
                text: "   ".into(),
                kind: CodeSpanKind::Plain
            }]
        );
    }

    #[test]
    fn markdown_fenced_code_blocks_keep_language_for_highlighting() {
        let blocks = parse_markdown_blocks("```py\nprint(\"hi\")\n```");
        assert_eq!(
            blocks,
            vec![MarkdownBlock::Code {
                language: "py".into(),
                lines: vec!["print(\"hi\")".into()],
            }]
        );
        if let MarkdownBlock::Code { language, lines } = &blocks[0] {
            assert_eq!(normalize_code_language(language), "python");
            let spans = assert_code_lossless(language, &lines[0]);
            assert!(has_code_span(&spans, "print", CodeSpanKind::Function));
            assert!(has_code_span(&spans, "\"hi\"", CodeSpanKind::String));
        }
    }
}
