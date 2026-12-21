//! Pure Rust settings DTOs, validation, and MessageBridge patch construction.
//!
//! This module has no GPUI, Win32, FFI, filesystem, or process dependencies. It
//! never writes config.json: callers send the returned partial payloads through
//! MessageBridge so the existing host remains responsible for persistence.

use serde::{de::Error as _, Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::str::FromStr;

pub const DEFAULT_SETTINGS_WINDOW_WIDTH: u32 = 860;
pub const DEFAULT_SETTINGS_WINDOW_HEIGHT: u32 = 640;
pub const MIN_SETTINGS_WINDOW_WIDTH: u32 = 720;
pub const MIN_SETTINGS_WINDOW_HEIGHT: u32 = 540;
pub const MAX_SETTINGS_WINDOW_DIMENSION: u32 = 16384;
pub const MAX_SETTINGS_WINDOW_COORDINATE: i32 = 1_000_000;
pub const MIN_SETTINGS_WINDOW_DPI: u32 = 24;
pub const MAX_SETTINGS_WINDOW_DPI: u32 = 960;

/// Physical-pixel placement shared with the Win32 settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_window_dpi")]
    pub dpi: u32,
}

fn default_window_dpi() -> u32 {
    96
}

impl WindowGeometry {
    pub fn sanitized(self) -> Self {
        Self {
            x: self.x.clamp(
                -MAX_SETTINGS_WINDOW_COORDINATE,
                MAX_SETTINGS_WINDOW_COORDINATE,
            ),
            y: self.y.clamp(
                -MAX_SETTINGS_WINDOW_COORDINATE,
                MAX_SETTINGS_WINDOW_COORDINATE,
            ),
            width: self
                .width
                .clamp(MIN_SETTINGS_WINDOW_WIDTH, MAX_SETTINGS_WINDOW_DIMENSION),
            height: self
                .height
                .clamp(MIN_SETTINGS_WINDOW_HEIGHT, MAX_SETTINGS_WINDOW_DIMENSION),
            dpi: self
                .dpi
                .clamp(MIN_SETTINGS_WINDOW_DPI, MAX_SETTINGS_WINDOW_DPI),
        }
    }
}

fn optional_i64_field(object: &mut Map<String, Value>, key: &'static str) -> Option<i64> {
    match object.remove(key) {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => value.as_i64(),
        Some(_) => None,
    }
}

fn window_geometry_field(
    object: &mut Map<String, Value>,
    errors: &mut Vec<SettingsValidationError>,
) -> Option<WindowGeometry> {
    let Some(value) = object.remove("windowGeometry") else {
        return None;
    };
    let Some(mut value) = value.as_object().cloned() else {
        if !value.is_null() {
            errors.push(SettingsValidationError::new(
                "windowGeometry",
                "expected an object; ignoring saved placement",
            ));
        }
        return None;
    };
    let x = i32::try_from(optional_i64_field(&mut value, "x")?).ok()?;
    let y = i32::try_from(optional_i64_field(&mut value, "y")?).ok()?;
    let width = u32::try_from(optional_i64_field(&mut value, "width")?).ok()?;
    let height = u32::try_from(optional_i64_field(&mut value, "height")?).ok()?;
    let geometry = WindowGeometry {
        x,
        y,
        width,
        height,
        dpi: optional_i64_field(&mut value, "dpi").unwrap_or(96).clamp(
            MIN_SETTINGS_WINDOW_DPI as i64,
            MAX_SETTINGS_WINDOW_DPI as i64,
        ) as u32,
    };
    if geometry.width == 0 || geometry.height == 0 {
        errors.push(SettingsValidationError::new(
            "windowGeometry",
            "expected positive dimensions; ignoring saved placement",
        ));
        return None;
    }
    Some(geometry.sanitized())
}

pub const MIN_CLIPBOARD_MAX_ITEMS: u32 = 20;
pub const MAX_CLIPBOARD_MAX_ITEMS: u32 = 5000;
pub const MIN_CLIPBOARD_MAX_DAYS: u32 = 0;
pub const MAX_CLIPBOARD_MAX_DAYS: u32 = 3650;
pub const MIN_CLIPBOARD_WINDOW_WIDTH: u32 = 360;
pub const MAX_CLIPBOARD_WINDOW_WIDTH: u32 = 480;
pub const MIN_CLIPBOARD_WINDOW_HEIGHT: u32 = 420;
pub const MAX_CLIPBOARD_WINDOW_HEIGHT: u32 = 1600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    General,
    Clipboard,
    Search,
    Capture,
}

impl SettingsPage {
    pub const ALL: [Self; 4] = [Self::General, Self::Clipboard, Self::Search, Self::Capture];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "常规",
            Self::Clipboard => "剪贴板",
            Self::Search => "搜索",
            Self::Capture => "截图",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Clipboard => 1,
            Self::Search => 2,
            Self::Capture => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCN,
    #[serde(rename = "zh-TW")]
    ZhTW,
    #[serde(rename = "zh-HK")]
    ZhHK,
    #[serde(rename = "en-US")]
    EnUS,
    #[serde(rename = "ja-JP")]
    JaJP,
    #[serde(rename = "ko-KR")]
    KoKR,
    #[serde(rename = "ru-RU")]
    RuRU,
    #[serde(rename = "pt-BR")]
    PtBR,
    #[serde(rename = "es-ES")]
    EsES,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayLeftClickAction {
    #[default]
    Screenshot,
    OpenSettings,
    OpenMenu,
    DoubleClick,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchCategory {
    #[default]
    App,
    All,
    Bookmark,
    File,
}

trait SettingEnum: Sized {
    fn parse(value: &str) -> Option<Self>;
    fn fallback() -> Self;
}

macro_rules! setting_enum {
    ($type:ty, $fallback:ident, { $($value:ident => $text:literal),+ $(,)? }) => {
        impl SettingEnum for $type {
            fn parse(value: &str) -> Option<Self> {
                match value {
                    $($text => Some(Self::$value),)+
                    _ => None,
                }
            }

            fn fallback() -> Self {
                Self::$fallback
            }
        }

        impl FromStr for $type {
            type Err = SettingsValidationError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value).ok_or_else(|| SettingsValidationError::new(
                    stringify!($type),
                    format!("unsupported value {value:?}; using default"),
                ))
            }
        }

        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Ok(Self::parse(&value).unwrap_or_else(Self::fallback))
            }
        }
    };
}

impl SettingEnum for Language {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "system" => Some(Self::System),
            "zh-CN" => Some(Self::ZhCN),
            "zh-TW" => Some(Self::ZhTW),
            "zh-HK" => Some(Self::ZhHK),
            "en-US" => Some(Self::EnUS),
            "ja-JP" => Some(Self::JaJP),
            "ko-KR" => Some(Self::KoKR),
            "ru-RU" => Some(Self::RuRU),
            "pt-BR" => Some(Self::PtBR),
            "es-ES" => Some(Self::EsES),
            _ => None,
        }
    }

    fn fallback() -> Self {
        Self::Auto
    }
}

impl FromStr for Language {
    type Err = SettingsValidationError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| {
            SettingsValidationError::new(
                "language",
                format!("unsupported value {value:?}; using auto"),
            )
        })
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(Self::parse(&value).unwrap_or_else(Self::fallback))
    }
}

setting_enum!(TrayLeftClickAction, Screenshot, {
    Screenshot => "screenshot",
    OpenSettings => "open_settings",
    OpenMenu => "open_menu",
    DoubleClick => "double_click",
});
setting_enum!(LogLevel, Info, {
    Trace => "trace",
    Debug => "debug",
    Info => "info",
    Warn => "warn",
    Error => "error",
});
setting_enum!(SearchCategory, App, {
    App => "app",
    All => "all",
    Bookmark => "bookmark",
    File => "file",
});

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralSettings {
    pub language: Language,
    pub auto_start: bool,
    pub hide_tray_icon: bool,
    pub tray_left_click_action: TrayLeftClickAction,
    pub log_level: LogLevel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipboardSettings {
    pub enabled: bool,
    pub capture_images: bool,
    pub capture_files: bool,
    pub auto_paste: bool,
    pub single_click_paste: bool,
    pub hide_on_paste: bool,
    pub hide_on_blur: bool,
    pub max_items: u32,
    pub max_days: u32,
    pub window_width_dip: u32,
    pub window_height_dip: u32,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            capture_images: true,
            capture_files: true,
            auto_paste: true,
            single_click_paste: true,
            hide_on_paste: true,
            hide_on_blur: true,
            max_items: 100,
            max_days: 30,
            window_width_dip: 440,
            window_height_dip: 560,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchSettings {
    pub default_category: SearchCategory,
    pub pinyin_enabled: bool,
    pub hide_on_blur: bool,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            default_category: SearchCategory::App,
            pinyin_enabled: true,
            hide_on_blur: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptureSettings {
    pub copy_to_clipboard: bool,
    pub save_to_file: bool,
    pub include_cursor: bool,
    pub auto_detect_window: bool,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            copy_to_clipboard: true,
            save_to_file: true,
            include_cursor: false,
            auto_detect_window: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HotkeySettings {
    pub toggle_clipboard: String,
    pub toggle_search: String,
    pub screenshot: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            toggle_clipboard: "Win+V".to_owned(),
            toggle_search: "Alt+Space".to_owned(),
            screenshot: "Shift+Win+S".to_owned(),
        }
    }
}

/// One partial MessageBridge invocation. The host sends `params` as-is; no
/// whole-config snapshot is ever constructed by this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBridgeCall {
    pub method: &'static str,
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsValidationError {
    pub field: &'static str,
    pub message: String,
}

impl SettingsValidationError {
    fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl fmt::Display for SettingsValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for SettingsValidationError {}

pub fn clamp_value<T: Ord + Copy + fmt::Display>(
    value: T,
    min: T,
    max: T,
    field: &'static str,
    errors: &mut Vec<SettingsValidationError>,
) -> T {
    let clamped = value.clamp(min, max);
    if clamped != value {
        errors.push(SettingsValidationError::new(
            field,
            format!("value {value} clamped to {clamped}"),
        ));
    }
    clamped
}

pub fn validate_general(_settings: &mut GeneralSettings) -> Vec<SettingsValidationError> {
    Vec::new()
}

pub fn validate_clipboard(settings: &mut ClipboardSettings) -> Vec<SettingsValidationError> {
    let mut errors = Vec::new();
    settings.max_items = clamp_value(
        settings.max_items,
        MIN_CLIPBOARD_MAX_ITEMS,
        MAX_CLIPBOARD_MAX_ITEMS,
        "maxItems",
        &mut errors,
    );
    settings.max_days = clamp_value(
        settings.max_days,
        MIN_CLIPBOARD_MAX_DAYS,
        MAX_CLIPBOARD_MAX_DAYS,
        "maxDays",
        &mut errors,
    );
    settings.window_width_dip = clamp_value(
        settings.window_width_dip,
        MIN_CLIPBOARD_WINDOW_WIDTH,
        MAX_CLIPBOARD_WINDOW_WIDTH,
        "windowWidthDip",
        &mut errors,
    );
    settings.window_height_dip = clamp_value(
        settings.window_height_dip,
        MIN_CLIPBOARD_WINDOW_HEIGHT,
        MAX_CLIPBOARD_WINDOW_HEIGHT,
        "windowHeightDip",
        &mut errors,
    );
    errors
}

pub fn validate_search(settings: &mut SearchSettings) -> Vec<SettingsValidationError> {
    let _ = settings;
    Vec::new()
}

pub fn validate_capture(settings: &mut CaptureSettings) -> Vec<SettingsValidationError> {
    let _ = settings;
    Vec::new()
}

pub fn validate_hotkeys(settings: &mut HotkeySettings) -> Vec<SettingsValidationError> {
    let mut errors = Vec::new();
    let defaults = HotkeySettings::default();
    validate_hotkey(
        &mut settings.toggle_clipboard,
        &defaults.toggle_clipboard,
        "toggleClipboard",
        &mut errors,
    );
    validate_hotkey(
        &mut settings.toggle_search,
        &defaults.toggle_search,
        "toggleSearch",
        &mut errors,
    );
    validate_hotkey(
        &mut settings.screenshot,
        &defaults.screenshot,
        "screenshot",
        &mut errors,
    );
    errors
}

fn validate_hotkey(
    value: &mut String,
    default: &str,
    field: &'static str,
    errors: &mut Vec<SettingsValidationError>,
) {
    if value.trim().is_empty() {
        errors.push(SettingsValidationError::new(
            field,
            "hotkey cannot be empty; using default",
        ));
        *value = default.to_owned();
    }
}

fn changed<T: PartialEq + Serialize>(
    params: &mut Map<String, Value>,
    key: &str,
    before: &T,
    after: &T,
) {
    if before != after {
        params.insert(
            key.to_owned(),
            serde_json::to_value(after).expect("setting DTO is serializable"),
        );
    }
}

fn call(method: &'static str, params: Map<String, Value>) -> MessageBridgeCall {
    MessageBridgeCall {
        method,
        params: Value::Object(params),
    }
}

pub fn build_general_patch(
    before: &GeneralSettings,
    after: &GeneralSettings,
) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    changed(&mut params, "language", &before.language, &after.language);
    changed(
        &mut params,
        "autoStart",
        &before.auto_start,
        &after.auto_start,
    );
    changed(
        &mut params,
        "hideTrayIcon",
        &before.hide_tray_icon,
        &after.hide_tray_icon,
    );
    changed(
        &mut params,
        "trayLeftClickAction",
        &before.tray_left_click_action,
        &after.tray_left_click_action,
    );
    changed(&mut params, "logLevel", &before.log_level, &after.log_level);
    if params.is_empty() {
        Vec::new()
    } else {
        vec![call("general.updateSettings", params)]
    }
}

pub fn build_clipboard_patch(
    before: &ClipboardSettings,
    after: &ClipboardSettings,
) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    changed(&mut params, "enabled", &before.enabled, &after.enabled);
    changed(
        &mut params,
        "captureImages",
        &before.capture_images,
        &after.capture_images,
    );
    changed(
        &mut params,
        "captureFiles",
        &before.capture_files,
        &after.capture_files,
    );
    changed(
        &mut params,
        "autoPaste",
        &before.auto_paste,
        &after.auto_paste,
    );
    changed(
        &mut params,
        "singleClickPaste",
        &before.single_click_paste,
        &after.single_click_paste,
    );
    changed(
        &mut params,
        "hideOnPaste",
        &before.hide_on_paste,
        &after.hide_on_paste,
    );
    changed(
        &mut params,
        "hideOnBlur",
        &before.hide_on_blur,
        &after.hide_on_blur,
    );
    changed(&mut params, "maxItems", &before.max_items, &after.max_items);
    changed(&mut params, "maxDays", &before.max_days, &after.max_days);
    changed(
        &mut params,
        "windowWidthDip",
        &before.window_width_dip,
        &after.window_width_dip,
    );
    changed(
        &mut params,
        "windowHeightDip",
        &before.window_height_dip,
        &after.window_height_dip,
    );
    if params.is_empty() {
        Vec::new()
    } else {
        vec![call("clipboard.updateSettings", params)]
    }
}

pub fn build_search_patch(
    before: &SearchSettings,
    after: &SearchSettings,
) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    changed(
        &mut params,
        "defaultCategory",
        &before.default_category,
        &after.default_category,
    );
    changed(
        &mut params,
        "pinyinEnabled",
        &before.pinyin_enabled,
        &after.pinyin_enabled,
    );
    changed(
        &mut params,
        "hideOnBlur",
        &before.hide_on_blur,
        &after.hide_on_blur,
    );
    if params.is_empty() {
        Vec::new()
    } else {
        vec![call("search.saveSettings", params)]
    }
}

pub fn build_capture_patch(
    before: &CaptureSettings,
    after: &CaptureSettings,
) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    changed(
        &mut params,
        "copyToClipboard",
        &before.copy_to_clipboard,
        &after.copy_to_clipboard,
    );
    changed(
        &mut params,
        "saveToFile",
        &before.save_to_file,
        &after.save_to_file,
    );
    changed(
        &mut params,
        "includeCursor",
        &before.include_cursor,
        &after.include_cursor,
    );
    changed(
        &mut params,
        "autoDetectWindow",
        &before.auto_detect_window,
        &after.auto_detect_window,
    );
    if params.is_empty() {
        Vec::new()
    } else {
        vec![call("capture.updateSettings", params)]
    }
}

pub fn build_hotkey_patch(
    page: SettingsPage,
    before: &HotkeySettings,
    after: &HotkeySettings,
) -> Vec<MessageBridgeCall> {
    let fields: &[(&str, &str, &str)] = match page {
        SettingsPage::General => &[],
        SettingsPage::Clipboard => &[(
            "Toggle Clipboard",
            &before.toggle_clipboard,
            &after.toggle_clipboard,
        )],
        SettingsPage::Search => &[("Toggle Search", &before.toggle_search, &after.toggle_search)],
        SettingsPage::Capture => &[("Screenshot", &before.screenshot, &after.screenshot)],
    };
    let mut calls = Vec::new();
    for (name, old_value, new_value) in fields {
        if old_value != new_value {
            let mut params = Map::new();
            params.insert("name".to_owned(), Value::String((*name).to_owned()));
            params.insert("hotkey".to_owned(), Value::String((*new_value).to_owned()));
            calls.push(call("hotkey.rebind", params));
        }
    }
    calls
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsState {
    pub general: GeneralSettings,
    pub clipboard: ClipboardSettings,
    pub search: SearchSettings,
    pub capture: CaptureSettings,
    pub hotkeys: HotkeySettings,
    pub window_geometry: Option<WindowGeometry>,
}

pub fn build_page_patch(
    page: SettingsPage,
    before: &SettingsState,
    after: &SettingsState,
) -> Vec<MessageBridgeCall> {
    match page {
        SettingsPage::General => build_general_patch(&before.general, &after.general),
        SettingsPage::Clipboard => {
            let mut calls = build_clipboard_patch(&before.clipboard, &after.clipboard);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls
        }
        SettingsPage::Search => {
            let mut calls = build_search_patch(&before.search, &after.search);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls
        }
        SettingsPage::Capture => {
            let mut calls = build_capture_patch(&before.capture, &after.capture);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls
        }
    }
}

/// Closing the settings window only hides it. Quit is deliberately a separate
/// action handled by the host's normal quit path, never a close patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCloseAction {
    Hide,
}

impl SettingsCloseAction {
    pub const fn hides_window(self) -> bool {
        matches!(self, Self::Hide)
    }

    pub const fn quits_application(self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsQuitAction {
    Quit,
}

impl SettingsQuitAction {
    pub const fn quits_application(self) -> bool {
        matches!(self, Self::Quit)
    }
}

// Validated loaders keep diagnostics that ordinary serde loading intentionally
// discards. Missing and wrongly typed fields use defaults; invalid enums also
// fall back and produce a user-displayable error.
fn json_object(json: &str) -> Result<Map<String, Value>, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| serde_json::Error::custom("settings must be a JSON object"))
}

fn string_field(
    object: &mut Map<String, Value>,
    key: &'static str,
    default: &str,
    errors: &mut Vec<SettingsValidationError>,
) -> String {
    match object.remove(key) {
        None => default.to_owned(),
        Some(Value::String(value)) => value,
        Some(_) => {
            errors.push(SettingsValidationError::new(
                key,
                "expected a string; using default",
            ));
            default.to_owned()
        }
    }
}

fn bool_field(
    object: &mut Map<String, Value>,
    key: &'static str,
    default: bool,
    errors: &mut Vec<SettingsValidationError>,
) -> bool {
    match object.remove(key) {
        None => default,
        Some(Value::Bool(value)) => value,
        Some(_) => {
            errors.push(SettingsValidationError::new(
                key,
                "expected a boolean; using default",
            ));
            default
        }
    }
}

fn number_field(
    object: &mut Map<String, Value>,
    key: &'static str,
    default: u32,
    errors: &mut Vec<SettingsValidationError>,
) -> u32 {
    match object.remove(key) {
        None => default,
        Some(Value::Number(value)) => value
            .as_i64()
            .map(|number| number.clamp(0, i64::from(u32::MAX)) as u32)
            .unwrap_or(default),
        Some(_) => {
            errors.push(SettingsValidationError::new(
                key,
                "expected an integer; using default",
            ));
            default
        }
    }
}

fn enum_field<T: SettingEnum>(
    object: &mut Map<String, Value>,
    key: &'static str,
    errors: &mut Vec<SettingsValidationError>,
) -> T {
    if !object.contains_key(key) {
        return T::fallback();
    }
    let value = string_field(object, key, "", errors);
    match T::parse(&value) {
        Some(parsed) => parsed,
        None if value.is_empty() => T::fallback(),
        None => {
            errors.push(SettingsValidationError::new(
                key,
                format!("unsupported value {value:?}; using default"),
            ));
            T::fallback()
        }
    }
}

pub fn validate_settings(settings: &mut SettingsState) -> Vec<SettingsValidationError> {
    let mut errors = Vec::new();
    errors.extend(validate_general(&mut settings.general));
    errors.extend(validate_clipboard(&mut settings.clipboard));
    errors.extend(validate_search(&mut settings.search));
    errors.extend(validate_capture(&mut settings.capture));
    errors.extend(validate_hotkeys(&mut settings.hotkeys));
    errors
}

impl GeneralSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut settings = Self {
            language: enum_field(&mut object, "language", &mut errors),
            auto_start: bool_field(&mut object, "autoStart", false, &mut errors),
            hide_tray_icon: bool_field(&mut object, "hideTrayIcon", false, &mut errors),
            tray_left_click_action: enum_field(&mut object, "trayLeftClickAction", &mut errors),
            log_level: enum_field(&mut object, "logLevel", &mut errors),
        };
        errors.extend(validate_general(&mut settings));
        Ok((settings, errors))
    }
}

impl ClipboardSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut settings = Self::default();
        settings.enabled = bool_field(&mut object, "enabled", settings.enabled, &mut errors);
        settings.capture_images = bool_field(
            &mut object,
            "captureImages",
            settings.capture_images,
            &mut errors,
        );
        settings.capture_files = bool_field(
            &mut object,
            "captureFiles",
            settings.capture_files,
            &mut errors,
        );
        settings.auto_paste =
            bool_field(&mut object, "autoPaste", settings.auto_paste, &mut errors);
        settings.single_click_paste = bool_field(
            &mut object,
            "singleClickPaste",
            settings.single_click_paste,
            &mut errors,
        );
        settings.hide_on_paste = bool_field(
            &mut object,
            "hideOnPaste",
            settings.hide_on_paste,
            &mut errors,
        );
        settings.hide_on_blur = bool_field(
            &mut object,
            "hideOnBlur",
            settings.hide_on_blur,
            &mut errors,
        );
        settings.max_items = number_field(&mut object, "maxItems", settings.max_items, &mut errors);
        settings.max_days = number_field(&mut object, "maxDays", settings.max_days, &mut errors);
        settings.window_width_dip = number_field(
            &mut object,
            "windowWidthDip",
            settings.window_width_dip,
            &mut errors,
        );
        settings.window_height_dip = number_field(
            &mut object,
            "windowHeightDip",
            settings.window_height_dip,
            &mut errors,
        );
        errors.extend(validate_clipboard(&mut settings));
        Ok((settings, errors))
    }
}

impl SearchSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut settings = Self {
            default_category: enum_field(&mut object, "defaultCategory", &mut errors),
            pinyin_enabled: bool_field(&mut object, "pinyinEnabled", true, &mut errors),
            hide_on_blur: bool_field(&mut object, "hideOnBlur", true, &mut errors),
        };
        errors.extend(validate_search(&mut settings));
        Ok((settings, errors))
    }
}

impl CaptureSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut settings = Self {
            copy_to_clipboard: bool_field(&mut object, "copyToClipboard", true, &mut errors),
            save_to_file: bool_field(&mut object, "saveToFile", true, &mut errors),
            include_cursor: bool_field(&mut object, "includeCursor", false, &mut errors),
            auto_detect_window: bool_field(&mut object, "autoDetectWindow", true, &mut errors),
        };
        errors.extend(validate_capture(&mut settings));
        Ok((settings, errors))
    }
}

impl HotkeySettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let defaults = Self::default();
        let mut settings = Self {
            toggle_clipboard: string_field(
                &mut object,
                "toggleClipboard",
                &defaults.toggle_clipboard,
                &mut errors,
            ),
            toggle_search: string_field(
                &mut object,
                "toggleSearch",
                &defaults.toggle_search,
                &mut errors,
            ),
            screenshot: string_field(&mut object, "screenshot", &defaults.screenshot, &mut errors),
        };
        errors.extend(validate_hotkeys(&mut settings));
        Ok((settings, errors))
    }
}

impl SettingsState {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut section = |key: &str| {
            let value = object
                .remove(key)
                .unwrap_or_else(|| Value::Object(Map::new()));
            let json = Value::Object(value.as_object().cloned().unwrap_or_default()).to_string();
            json
        };
        let (general, mut section_errors) =
            GeneralSettings::from_json_validated(&section("general"))?;
        errors.append(&mut section_errors);
        let (clipboard, mut section_errors) =
            ClipboardSettings::from_json_validated(&section("clipboard"))?;
        errors.append(&mut section_errors);
        let (search, mut section_errors) = SearchSettings::from_json_validated(&section("search"))?;
        errors.append(&mut section_errors);
        let (capture, mut section_errors) =
            CaptureSettings::from_json_validated(&section("capture"))?;
        errors.append(&mut section_errors);
        let (hotkeys, mut section_errors) =
            HotkeySettings::from_json_validated(&section("hotkeys"))?;
        errors.append(&mut section_errors);
        let window_geometry = window_geometry_field(&mut object, &mut errors);
        let settings = Self {
            general,
            clipboard,
            search,
            capture,
            hotkeys,
            window_geometry,
        };
        Ok((settings, errors))
    }
}
