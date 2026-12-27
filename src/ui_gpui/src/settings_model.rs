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
pub const MIN_CLIPBOARD_MAX_IMAGE_MB: u32 = 1;
pub const MAX_CLIPBOARD_MAX_IMAGE_MB: u32 = 256;
pub const MIN_PASTE_QUEUE_TAB_DELAY_MS: u32 = 0;
pub const MAX_PASTE_QUEUE_TAB_DELAY_MS: u32 = 2000;

/// Only these plugin ids may ever be exposed or toggled from GPUI settings.
/// Dropped features (gesture/keycast/quicklook/...) stay fail-closed.
pub const ALLOWED_PLUGIN_IDS: [&str; 5] = [
    "capture",
    "search",
    "clipboard",
    "dialogenhancer",
    "spotlight",
];

pub fn is_allowed_plugin_id(id: &str) -> bool {
    ALLOWED_PLUGIN_IDS.contains(&id)
}

/// Hotkeys surfaced by the GPUI hotkey overview, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub name: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

pub const SUPPORTED_HOTKEYS: [HotkeySpec; 11] = [
    HotkeySpec {
        name: "Toggle Search",
        label: "搜索窗口",
        default: "Alt+Space",
    },
    HotkeySpec {
        name: "Toggle Search Double Ctrl",
        label: "双击 Ctrl 呼出搜索",
        default: "Double+Ctrl",
    },
    HotkeySpec {
        name: "Toggle Clipboard",
        label: "剪贴板窗口",
        default: "Win+V",
    },
    HotkeySpec {
        name: "Screenshot",
        label: "截图",
        default: "Shift+Win+S",
    },
    HotkeySpec {
        name: "Paste Queue Next",
        label: "粘贴队列：下一项",
        default: "Alt+Q",
    },
    HotkeySpec {
        name: "Toggle Paste Queue Recording",
        label: "开始 / 停止记录粘贴队列",
        default: "Alt+Shift+Q",
    },
    HotkeySpec {
        name: "Paste Queue Auto-Fill Tab",
        label: "粘贴队列自动填充 Tab",
        default: "",
    },
    HotkeySpec {
        name: "Pin Paste",
        label: "贴图粘贴",
        default: "F3",
    },
    HotkeySpec {
        name: "Toggle Spotlight",
        label: "鼠标聚光灯",
        default: "Double+Alt",
    },
    HotkeySpec {
        name: "Dialog Quick Jump",
        label: "对话框快速跳转",
        default: "Ctrl+G",
    },
    HotkeySpec {
        name: "Dialog Inline Search",
        label: "对话框内联搜索",
        default: "Ctrl+Shift+G",
    },
];

pub fn hotkey_spec(name: &str) -> Option<&'static HotkeySpec> {
    SUPPORTED_HOTKEYS.iter().find(|spec| spec.name == name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    General,
    Clipboard,
    Search,
    Capture,
    Appearance,
    Hotkeys,
    About,
}

impl SettingsPage {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Clipboard,
        Self::Search,
        Self::Capture,
        Self::Appearance,
        Self::Hotkeys,
        Self::About,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "常规",
            Self::Clipboard => "剪贴板",
            Self::Search => "搜索",
            Self::Capture => "截图",
            Self::Appearance => "外观",
            Self::Hotkeys => "快捷键",
            Self::About => "关于",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Clipboard => 1,
            Self::Search => 2,
            Self::Capture => 3,
            Self::Appearance => 4,
            Self::Hotkeys => 5,
            Self::About => 6,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Blue,
    Violet,
    Emerald,
    Amber,
    Rose,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowPositionMode {
    #[default]
    FollowMouse,
    RememberLast,
    Fixed,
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
setting_enum!(ThemeMode, Dark, {
    Dark => "dark",
    Light => "light",
    System => "system",
});
setting_enum!(Accent, Blue, {
    Blue => "blue",
    Violet => "violet",
    Emerald => "emerald",
    Amber => "amber",
    Rose => "rose",
});
setting_enum!(Density, Comfortable, {
    Comfortable => "comfortable",
    Compact => "compact",
});
setting_enum!(WindowPositionMode, FollowMouse, {
    FollowMouse => "follow_mouse",
    RememberLast => "remember_last",
    Fixed => "fixed",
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
    pub hotkey: String,
    pub capture_images: bool,
    pub capture_files: bool,
    pub auto_paste: bool,
    pub plain_text_by_default: bool,
    pub single_click_paste: bool,
    pub hide_on_paste: bool,
    pub hide_on_blur: bool,
    pub hide_pinned_in_other_categories: bool,
    pub keep_open_after_drag: bool,
    pub max_items: u32,
    pub max_days: u32,
    pub max_image_mb: u32,
    pub window_width_dip: u32,
    pub window_height_dip: u32,
    pub window_position_mode: WindowPositionMode,
    pub excluded_apps: String,
    pub paste_queue_paste_hotkey: String,
    pub paste_queue_record_hotkey: String,
    pub paste_queue_auto_fill_hotkey: String,
    pub paste_queue_hijack_ctrl_v: bool,
    pub paste_queue_show_overlay: bool,
    pub paste_queue_tab_delay_ms: u32,
    pub pin_paste_hotkey: String,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "Win+V".to_owned(),
            capture_images: true,
            capture_files: true,
            auto_paste: true,
            plain_text_by_default: false,
            single_click_paste: true,
            hide_on_paste: true,
            hide_on_blur: true,
            hide_pinned_in_other_categories: false,
            keep_open_after_drag: true,
            max_items: 100,
            max_days: 30,
            max_image_mb: 16,
            window_width_dip: 440,
            window_height_dip: 560,
            window_position_mode: WindowPositionMode::FollowMouse,
            excluded_apps: String::new(),
            paste_queue_paste_hotkey: "Alt+Q".to_owned(),
            paste_queue_record_hotkey: "Alt+Shift+Q".to_owned(),
            paste_queue_auto_fill_hotkey: String::new(),
            paste_queue_hijack_ctrl_v: false,
            paste_queue_show_overlay: true,
            paste_queue_tab_delay_ms: 65,
            pin_paste_hotkey: "F3".to_owned(),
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
    pub paste_queue_paste: String,
    pub paste_queue_record: String,
    pub paste_queue_auto_fill: String,
    pub pin_paste: String,
    pub toggle_spotlight: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            toggle_clipboard: "Win+V".to_owned(),
            toggle_search: "Alt+Space".to_owned(),
            screenshot: "Shift+Win+S".to_owned(),
            paste_queue_paste: "Alt+Q".to_owned(),
            paste_queue_record: "Alt+Shift+Q".to_owned(),
            paste_queue_auto_fill: String::new(),
            pin_paste: "F3".to_owned(),
            toggle_spotlight: "Double+Alt".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpotlightSettings {
    pub enabled: bool,
    pub trigger_hotkey: String,
}

impl Default for SpotlightSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_hotkey: "Double+Alt".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DialogEnhancerSettings {
    pub enabled: bool,
    pub quick_switch: bool,
    pub auto_switch: bool,
    pub per_app_memory: bool,
    pub ribbon_enabled: bool,
    pub inline_search_enabled: bool,
    pub direct_type_in_dialog: bool,
    pub direct_type_in_explorer: bool,
    pub quick_jump_hotkey: String,
    pub inline_search_hotkey: String,
}

impl Default for DialogEnhancerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            quick_switch: true,
            auto_switch: true,
            per_app_memory: true,
            ribbon_enabled: true,
            inline_search_enabled: true,
            direct_type_in_dialog: true,
            direct_type_in_explorer: false,
            quick_jump_hotkey: "Ctrl+G".to_owned(),
            inline_search_hotkey: "Ctrl+Shift+G".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub enabled: bool,
    pub active: bool,
    #[serde(default = "default_true")]
    pub editable: bool,
    pub restart_required: bool,
    pub state: String,
    pub error: String,
}

fn default_true() -> bool {
    true
}

impl Default for PluginInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            enabled: false,
            active: false,
            editable: true,
            restart_required: false,
            state: String::new(),
            error: String::new(),
        }
    }
}

impl PluginInfo {
    pub fn is_allowed(&self) -> bool {
        is_allowed_plugin_id(&self.id)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    #[serde(deserialize_with = "lenient_theme")]
    pub theme: ThemeMode,
    #[serde(deserialize_with = "lenient_accent")]
    pub accent: Accent,
    #[serde(deserialize_with = "lenient_density")]
    pub density: Density,
}

// The generic setting_enum Deserialize already falls back for invalid strings;
// these wrappers simply keep the derive readable in this compact DTO.
fn lenient_theme<'de, D>(deserializer: D) -> Result<ThemeMode, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?
        .as_deref()
        .and_then(ThemeMode::parse)
        .unwrap_or_default())
}

fn lenient_accent<'de, D>(deserializer: D) -> Result<Accent, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?
        .as_deref()
        .and_then(Accent::parse)
        .unwrap_or_default())
}

fn lenient_density<'de, D>(deserializer: D) -> Result<Density, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?
        .as_deref()
        .and_then(Density::parse)
        .unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AboutSettings {
    pub version: String,
    pub update_channel: String,
    pub config_path: String,
    pub log_dir: String,
    pub deploy_dir: String,
}

impl Default for AboutSettings {
    fn default() -> Self {
        Self {
            version: String::new(),
            update_channel: "local".to_owned(),
            config_path: String::new(),
            log_dir: String::new(),
            deploy_dir: String::new(),
        }
    }
}

impl ThemeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }
}

impl Accent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Emerald => "emerald",
            Self::Amber => "amber",
            Self::Rose => "rose",
        }
    }
}

impl Density {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Compact => "compact",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HotkeyEntry {
    pub name: String,
    pub shortcut: String,
    pub registered: bool,
    pub armed: bool,
    pub scope: String,
    pub conflict: bool,
    pub conflict_type: String,
    pub conflict_with: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HotkeyCheck {
    pub conflict: bool,
    pub conflict_type: String,
    pub conflict_with: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BackupEntry {
    pub name: String,
    pub size_bytes: u64,
    pub modified_unix: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub success: bool,
    pub status: String,
    pub message: String,
    pub version: Option<String>,
    pub url: Option<String>,
    pub error: Option<String>,
}

/// One partial MessageBridge invocation. The host sends `params` as-is; no
/// whole-config snapshot is ever constructed by this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBridgeCall {
    pub method: &'static str,
    pub params: Value,
    /// True for the GPUI v2 host methods that are invoked directly instead of
    /// being wrapped in the legacy `settings.update` proxy.
    pub direct: bool,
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
    settings.max_image_mb = clamp_value(
        settings.max_image_mb,
        MIN_CLIPBOARD_MAX_IMAGE_MB,
        MAX_CLIPBOARD_MAX_IMAGE_MB,
        "maxImageMb",
        &mut errors,
    );
    settings.paste_queue_tab_delay_ms = clamp_value(
        settings.paste_queue_tab_delay_ms,
        MIN_PASTE_QUEUE_TAB_DELAY_MS,
        MAX_PASTE_QUEUE_TAB_DELAY_MS,
        "pasteQueueTabDelayMs",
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

pub fn validate_spotlight(_settings: &mut SpotlightSettings) -> Vec<SettingsValidationError> {
    Vec::new()
}

pub fn validate_dialog(_settings: &mut DialogEnhancerSettings) -> Vec<SettingsValidationError> {
    Vec::new()
}

pub fn validate_appearance(_settings: &mut Appearance) -> Vec<SettingsValidationError> {
    Vec::new()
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
        direct: false,
    }
}

fn direct_call(method: &'static str, params: Map<String, Value>) -> MessageBridgeCall {
    MessageBridgeCall {
        method,
        params: Value::Object(params),
        direct: true,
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
    changed(&mut params, "hotkey", &before.hotkey, &after.hotkey);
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
        "plainTextByDefault",
        &before.plain_text_by_default,
        &after.plain_text_by_default,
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
    changed(
        &mut params,
        "hidePinnedInOtherCategories",
        &before.hide_pinned_in_other_categories,
        &after.hide_pinned_in_other_categories,
    );
    changed(
        &mut params,
        "keepOpenAfterDrag",
        &before.keep_open_after_drag,
        &after.keep_open_after_drag,
    );
    changed(&mut params, "maxItems", &before.max_items, &after.max_items);
    changed(&mut params, "maxDays", &before.max_days, &after.max_days);
    changed(
        &mut params,
        "maxImageMb",
        &before.max_image_mb,
        &after.max_image_mb,
    );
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
    changed(
        &mut params,
        "windowPositionMode",
        &before.window_position_mode,
        &after.window_position_mode,
    );
    if normalize_excluded_apps(&before.excluded_apps)
        != normalize_excluded_apps(&after.excluded_apps)
    {
        params.insert(
            "excludedApps".to_owned(),
            Value::String(normalize_excluded_apps_text(&after.excluded_apps)),
        );
    }
    changed(
        &mut params,
        "pasteQueuePasteHotkey",
        &before.paste_queue_paste_hotkey,
        &after.paste_queue_paste_hotkey,
    );
    changed(
        &mut params,
        "pasteQueueRecordHotkey",
        &before.paste_queue_record_hotkey,
        &after.paste_queue_record_hotkey,
    );
    changed(
        &mut params,
        "pasteQueueAutoFillHotkey",
        &before.paste_queue_auto_fill_hotkey,
        &after.paste_queue_auto_fill_hotkey,
    );
    changed(
        &mut params,
        "pasteQueueHijackCtrlV",
        &before.paste_queue_hijack_ctrl_v,
        &after.paste_queue_hijack_ctrl_v,
    );
    changed(
        &mut params,
        "pasteQueueShowOverlay",
        &before.paste_queue_show_overlay,
        &after.paste_queue_show_overlay,
    );
    changed(
        &mut params,
        "pasteQueueTabDelayMs",
        &before.paste_queue_tab_delay_ms,
        &after.paste_queue_tab_delay_ms,
    );
    changed(
        &mut params,
        "pinPasteHotkey",
        &before.pin_paste_hotkey,
        &after.pin_paste_hotkey,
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
        SettingsPage::General
        | SettingsPage::Appearance
        | SettingsPage::Hotkeys
        | SettingsPage::About => &[],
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

/// Splits the user's comma/newline separated excluded-app list into trimmed,
/// de-duplicated (case-insensitive) entries.
pub fn normalize_excluded_apps(text: &str) -> Vec<String> {
    let mut apps = Vec::new();
    for part in text.split(|ch: char| matches!(ch, ',' | ';' | '\n' | '\r')) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !apps
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            apps.push(trimmed.to_owned());
        }
    }
    apps
}

pub fn normalize_excluded_apps_text(text: &str) -> String {
    normalize_excluded_apps(text).join("\n")
}

pub fn build_appearance_update(before: &Appearance, after: &Appearance) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    if before.theme != after.theme {
        params.insert(
            "theme".to_owned(),
            Value::String(after.theme.as_str().to_owned()),
        );
    }
    if before.accent != after.accent {
        params.insert(
            "accent".to_owned(),
            Value::String(after.accent.as_str().to_owned()),
        );
    }
    if before.density != after.density {
        params.insert(
            "density".to_owned(),
            Value::String(after.density.as_str().to_owned()),
        );
    }
    if params.is_empty() {
        Vec::new()
    } else {
        vec![direct_call("appearance.update", params)]
    }
}

pub fn parse_appearance_response(body: &Value) -> Option<Appearance> {
    let object = body.as_object()?;
    let object = match object.get("appearance") {
        Some(value) => value.as_object()?,
        None if object.contains_key("theme")
            || object.contains_key("accent")
            || object.contains_key("density") =>
        {
            object
        }
        None => return None,
    };
    let parse = |key: &str| object.get(key).and_then(Value::as_str);
    Some(Appearance {
        theme: parse("theme")
            .and_then(ThemeMode::parse)
            .unwrap_or_default(),
        accent: parse("accent").and_then(Accent::parse).unwrap_or_default(),
        density: parse("density")
            .and_then(Density::parse)
            .unwrap_or_default(),
    })
}

pub fn build_hotkey_rebind(
    name: &str,
    hotkey: &str,
) -> Result<MessageBridgeCall, SettingsValidationError> {
    if name.trim().is_empty() {
        return Err(SettingsValidationError::new(
            "name",
            "hotkey name is required",
        ));
    }
    let mut params = Map::new();
    params.insert("name".to_owned(), Value::String(name.to_owned()));
    params.insert("hotkey".to_owned(), Value::String(hotkey.to_owned()));
    Ok(direct_call("hotkey.rebind", params))
}

pub fn build_hotkey_check(name: &str, hotkey: &str) -> MessageBridgeCall {
    let mut params = Map::new();
    params.insert("name".to_owned(), Value::String(name.to_owned()));
    params.insert("hotkey".to_owned(), Value::String(hotkey.to_owned()));
    direct_call("hotkey.check", params)
}

pub fn parse_hotkey_entries(body: &Value) -> Result<Vec<HotkeyEntry>, String> {
    let array = body
        .as_array()
        .or_else(|| body.get("hotkeys").and_then(Value::as_array))
        .ok_or_else(|| "快捷键列表响应格式无效".to_owned())?;
    let mut entries: Vec<HotkeyEntry> = array
        .iter()
        .filter_map(|item| serde_json::from_value::<HotkeyEntry>(item.clone()).ok())
        .filter(|entry| hotkey_spec(&entry.name).is_some())
        .collect();
    entries.sort_by_key(|entry| {
        SUPPORTED_HOTKEYS
            .iter()
            .position(|spec| spec.name == entry.name)
            .unwrap_or(usize::MAX)
    });
    entries.dedup_by(|a, b| a.name == b.name);
    Ok(entries)
}

pub fn parse_hotkey_check(body: &Value) -> Result<HotkeyCheck, String> {
    if let Some(error) = response_body_error(body, "快捷键冲突检查失败") {
        return Err(error);
    }
    serde_json::from_value::<HotkeyCheck>(body.clone())
        .map_err(|error| format!("快捷键冲突检查响应无效：{error}"))
}

pub fn build_dialog_patch(
    before: &DialogEnhancerSettings,
    after: &DialogEnhancerSettings,
) -> Vec<MessageBridgeCall> {
    let mut params = Map::new();
    changed(&mut params, "enabled", &before.enabled, &after.enabled);
    changed(
        &mut params,
        "quickSwitch",
        &before.quick_switch,
        &after.quick_switch,
    );
    changed(
        &mut params,
        "autoSwitch",
        &before.auto_switch,
        &after.auto_switch,
    );
    changed(
        &mut params,
        "perAppMemory",
        &before.per_app_memory,
        &after.per_app_memory,
    );
    changed(
        &mut params,
        "ribbonEnabled",
        &before.ribbon_enabled,
        &after.ribbon_enabled,
    );
    changed(
        &mut params,
        "inlineSearchEnabled",
        &before.inline_search_enabled,
        &after.inline_search_enabled,
    );
    changed(
        &mut params,
        "directTypeInDialog",
        &before.direct_type_in_dialog,
        &after.direct_type_in_dialog,
    );
    changed(
        &mut params,
        "directTypeInExplorer",
        &before.direct_type_in_explorer,
        &after.direct_type_in_explorer,
    );
    if params.is_empty() {
        Vec::new()
    } else {
        vec![direct_call("dialog.updateConfig", params)]
    }
}

pub fn build_spotlight_patch(
    before: &SpotlightSettings,
    after: &SpotlightSettings,
) -> Vec<MessageBridgeCall> {
    if before.enabled == after.enabled {
        return Vec::new();
    }
    let mut params = Map::new();
    params.insert("enabled".to_owned(), Value::Bool(after.enabled));
    vec![direct_call("spotlight.updateSettings", params)]
}

pub fn build_plugin_set_enabled(
    id: &str,
    enabled: bool,
) -> Result<MessageBridgeCall, SettingsValidationError> {
    if !is_allowed_plugin_id(id) {
        return Err(SettingsValidationError::new(
            "id",
            format!("plugin {id:?} is not exposed in GPUI settings"),
        ));
    }
    let mut params = Map::new();
    params.insert("id".to_owned(), Value::String(id.to_owned()));
    params.insert("enabled".to_owned(), Value::Bool(enabled));
    Ok(direct_call("plugins.setEnabled", params))
}

pub fn build_plugin_patch(before: &[PluginInfo], after: &[PluginInfo]) -> Vec<MessageBridgeCall> {
    let mut calls = Vec::new();
    for after_entry in after.iter().filter(|entry| entry.is_allowed()) {
        let Some(before_entry) = before.iter().find(|entry| entry.id == after_entry.id) else {
            continue;
        };
        if before_entry.enabled != after_entry.enabled {
            if let Ok(call) = build_plugin_set_enabled(&after_entry.id, after_entry.enabled) {
                calls.push(call);
            }
        }
    }
    calls
}

pub fn build_open_config_dir() -> MessageBridgeCall {
    direct_call("app.openConfigDir", Map::new())
}

pub fn build_open_log_dir() -> MessageBridgeCall {
    direct_call("app.openLogDir", Map::new())
}

pub fn build_check_update() -> MessageBridgeCall {
    direct_call("app.checkUpdate", Map::new())
}

pub fn build_about() -> MessageBridgeCall {
    direct_call("app.about", Map::new())
}

pub fn build_list_backups() -> MessageBridgeCall {
    direct_call("config.listBackups", Map::new())
}

pub fn build_create_backup() -> MessageBridgeCall {
    direct_call("config.createBackup", Map::new())
}

pub fn validate_backup_name(name: &str) -> Result<(), SettingsValidationError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(SettingsValidationError::new(
            "name",
            "backup name is required",
        ));
    }
    if trimmed != name
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
    {
        return Err(SettingsValidationError::new(
            "name",
            "backup name must be a plain file name",
        ));
    }
    Ok(())
}

pub fn build_restore_backup(name: &str) -> Result<MessageBridgeCall, SettingsValidationError> {
    validate_backup_name(name)?;
    let mut params = Map::new();
    params.insert("name".to_owned(), Value::String(name.to_owned()));
    Ok(direct_call("config.restoreBackup", params))
}

pub fn parse_backup_list(body: &Value) -> Result<Vec<BackupEntry>, String> {
    if let Some(error) = response_body_error(body, "读取备份列表失败") {
        return Err(error);
    }
    let array = body
        .as_array()
        .or_else(|| body.get("backups").and_then(Value::as_array))
        .ok_or_else(|| "备份列表响应格式无效".to_owned())?;
    let mut backups: Vec<BackupEntry> = array
        .iter()
        .filter_map(|item| serde_json::from_value::<BackupEntry>(item.clone()).ok())
        .filter(|entry| !entry.name.trim().is_empty())
        .collect();
    backups.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(backups)
}

pub fn parse_update_check_result(body: &Value) -> Result<UpdateCheckResult, String> {
    if let Some(error) = response_body_error(body, "检查更新失败") {
        return Err(error);
    }
    let mut result: UpdateCheckResult = serde_json::from_value(body.clone())
        .map_err(|error| format!("检查更新响应无效：{error}"))?;
    if result.success && result.message.trim().is_empty() {
        result.message = match result.status.as_str() {
            "checking" => "正在检查更新…".to_owned(),
            "up_to_date" | "latest" | "none" => "当前已是最新版本。".to_owned(),
            "available" | "update_available" => result
                .version
                .as_ref()
                .map(|version| format!("发现新版本 {version}"))
                .unwrap_or_else(|| "发现新版本".to_owned()),
            _ => "检查更新完成。".to_owned(),
        };
    }
    Ok(result)
}

/// Shared error extraction for `{status, body}` style responses.
pub fn response_body_error(body: &Value, rejection_message: &str) -> Option<String> {
    let object = body.as_object()?;
    let body_error = object
        .get("error")
        .and_then(Value::as_str)
        .filter(|error| !error.is_empty())
        .map(str::to_owned);
    if object.get("success").and_then(Value::as_bool) == Some(false)
        || object.get("ok").and_then(Value::as_bool) == Some(false)
    {
        return Some(body_error.unwrap_or_else(|| rejection_message.to_owned()));
    }
    None
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsState {
    pub general: GeneralSettings,
    pub clipboard: ClipboardSettings,
    pub search: SearchSettings,
    pub capture: CaptureSettings,
    pub hotkeys: HotkeySettings,
    #[serde(default)]
    pub spotlight: SpotlightSettings,
    #[serde(default)]
    pub dialog_enhancer: DialogEnhancerSettings,
    #[serde(default)]
    pub plugin_list: Vec<PluginInfo>,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub about: AboutSettings,
    pub window_geometry: Option<WindowGeometry>,
}

pub fn build_page_patch(
    page: SettingsPage,
    before: &SettingsState,
    after: &SettingsState,
) -> Vec<MessageBridgeCall> {
    match page {
        SettingsPage::General => {
            let mut calls = build_general_patch(&before.general, &after.general);
            calls.extend(build_dialog_patch(
                &before.dialog_enhancer,
                &after.dialog_enhancer,
            ));
            calls.extend(build_plugin_patch(&before.plugin_list, &after.plugin_list));
            calls
        }
        SettingsPage::Clipboard => {
            let mut calls = build_clipboard_patch(&before.clipboard, &after.clipboard);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls
        }
        SettingsPage::Search => {
            let mut calls = build_search_patch(&before.search, &after.search);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls.extend(build_spotlight_patch(&before.spotlight, &after.spotlight));
            calls
        }
        SettingsPage::Capture => {
            let mut calls = build_capture_patch(&before.capture, &after.capture);
            calls.extend(build_hotkey_patch(page, &before.hotkeys, &after.hotkeys));
            calls
        }
        SettingsPage::Appearance => build_appearance_update(&before.appearance, &after.appearance),
        SettingsPage::Hotkeys | SettingsPage::About => Vec::new(),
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
    errors.extend(validate_spotlight(&mut settings.spotlight));
    errors.extend(validate_dialog(&mut settings.dialog_enhancer));
    errors.extend(validate_appearance(&mut settings.appearance));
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
        settings.hotkey = string_field(&mut object, "hotkey", &settings.hotkey, &mut errors);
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
        settings.plain_text_by_default = bool_field(
            &mut object,
            "plainTextByDefault",
            settings.plain_text_by_default,
            &mut errors,
        );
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
        settings.hide_pinned_in_other_categories = bool_field(
            &mut object,
            "hidePinnedInOtherCategories",
            settings.hide_pinned_in_other_categories,
            &mut errors,
        );
        settings.keep_open_after_drag = bool_field(
            &mut object,
            "keepOpenAfterDrag",
            settings.keep_open_after_drag,
            &mut errors,
        );
        settings.max_items = number_field(&mut object, "maxItems", settings.max_items, &mut errors);
        settings.max_days = number_field(&mut object, "maxDays", settings.max_days, &mut errors);
        settings.max_image_mb = number_field(
            &mut object,
            "maxImageMb",
            settings.max_image_mb,
            &mut errors,
        );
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
        settings.window_position_mode = enum_field(&mut object, "windowPositionMode", &mut errors);
        settings.excluded_apps = string_field(
            &mut object,
            "excludedApps",
            &settings.excluded_apps,
            &mut errors,
        );
        settings.paste_queue_paste_hotkey = string_field(
            &mut object,
            "pasteQueuePasteHotkey",
            &settings.paste_queue_paste_hotkey,
            &mut errors,
        );
        settings.paste_queue_record_hotkey = string_field(
            &mut object,
            "pasteQueueRecordHotkey",
            &settings.paste_queue_record_hotkey,
            &mut errors,
        );
        settings.paste_queue_auto_fill_hotkey = string_field(
            &mut object,
            "pasteQueueAutoFillHotkey",
            &settings.paste_queue_auto_fill_hotkey,
            &mut errors,
        );
        settings.paste_queue_hijack_ctrl_v = bool_field(
            &mut object,
            "pasteQueueHijackCtrlV",
            settings.paste_queue_hijack_ctrl_v,
            &mut errors,
        );
        settings.paste_queue_show_overlay = bool_field(
            &mut object,
            "pasteQueueShowOverlay",
            settings.paste_queue_show_overlay,
            &mut errors,
        );
        settings.paste_queue_tab_delay_ms = number_field(
            &mut object,
            "pasteQueueTabDelayMs",
            settings.paste_queue_tab_delay_ms,
            &mut errors,
        );
        settings.pin_paste_hotkey = string_field(
            &mut object,
            "pinPasteHotkey",
            &settings.pin_paste_hotkey,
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
            paste_queue_paste: string_field(
                &mut object,
                "pasteQueuePaste",
                &defaults.paste_queue_paste,
                &mut errors,
            ),
            paste_queue_record: string_field(
                &mut object,
                "pasteQueueRecord",
                &defaults.paste_queue_record,
                &mut errors,
            ),
            paste_queue_auto_fill: string_field(
                &mut object,
                "pasteQueueAutoFill",
                &defaults.paste_queue_auto_fill,
                &mut errors,
            ),
            pin_paste: string_field(&mut object, "pinPaste", &defaults.pin_paste, &mut errors),
            toggle_spotlight: string_field(
                &mut object,
                "toggleSpotlight",
                &defaults.toggle_spotlight,
                &mut errors,
            ),
        };
        errors.extend(validate_hotkeys(&mut settings));
        Ok((settings, errors))
    }
}

impl SpotlightSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let defaults = Self::default();
        let mut settings = Self {
            enabled: bool_field(&mut object, "enabled", defaults.enabled, &mut errors),
            trigger_hotkey: string_field(
                &mut object,
                "triggerHotkey",
                &defaults.trigger_hotkey,
                &mut errors,
            ),
        };
        errors.extend(validate_spotlight(&mut settings));
        Ok((settings, errors))
    }
}

impl DialogEnhancerSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let defaults = Self::default();
        let mut settings = Self {
            enabled: bool_field(&mut object, "enabled", defaults.enabled, &mut errors),
            quick_switch: bool_field(
                &mut object,
                "quickSwitch",
                defaults.quick_switch,
                &mut errors,
            ),
            auto_switch: bool_field(&mut object, "autoSwitch", defaults.auto_switch, &mut errors),
            per_app_memory: bool_field(
                &mut object,
                "perAppMemory",
                defaults.per_app_memory,
                &mut errors,
            ),
            ribbon_enabled: bool_field(
                &mut object,
                "ribbonEnabled",
                defaults.ribbon_enabled,
                &mut errors,
            ),
            inline_search_enabled: bool_field(
                &mut object,
                "inlineSearchEnabled",
                defaults.inline_search_enabled,
                &mut errors,
            ),
            direct_type_in_dialog: bool_field(
                &mut object,
                "directTypeInDialog",
                defaults.direct_type_in_dialog,
                &mut errors,
            ),
            direct_type_in_explorer: bool_field(
                &mut object,
                "directTypeInExplorer",
                defaults.direct_type_in_explorer,
                &mut errors,
            ),
            quick_jump_hotkey: string_field(
                &mut object,
                "quickJumpHotkey",
                &defaults.quick_jump_hotkey,
                &mut errors,
            ),
            inline_search_hotkey: string_field(
                &mut object,
                "inlineSearchHotkey",
                &defaults.inline_search_hotkey,
                &mut errors,
            ),
        };
        errors.extend(validate_dialog(&mut settings));
        Ok((settings, errors))
    }
}

impl Appearance {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let mut settings = Self {
            theme: enum_field(&mut object, "theme", &mut errors),
            accent: enum_field(&mut object, "accent", &mut errors),
            density: enum_field(&mut object, "density", &mut errors),
        };
        errors.extend(validate_appearance(&mut settings));
        Ok((settings, errors))
    }
}

impl AboutSettings {
    pub fn from_json_validated(
        json: &str,
    ) -> Result<(Self, Vec<SettingsValidationError>), serde_json::Error> {
        let mut errors = Vec::new();
        let mut object = json_object(json)?;
        let defaults = Self::default();
        let settings = Self {
            version: string_field(&mut object, "version", &defaults.version, &mut errors),
            update_channel: string_field(
                &mut object,
                "updateChannel",
                &defaults.update_channel,
                &mut errors,
            ),
            config_path: string_field(
                &mut object,
                "configPath",
                &defaults.config_path,
                &mut errors,
            ),
            log_dir: string_field(&mut object, "logDir", &defaults.log_dir, &mut errors),
            deploy_dir: string_field(&mut object, "deployDir", &defaults.deploy_dir, &mut errors),
        };
        Ok((settings, errors))
    }
}

fn plugin_list_field(
    object: &mut Map<String, Value>,
    errors: &mut Vec<SettingsValidationError>,
) -> Vec<PluginInfo> {
    let value = object.remove("pluginList").unwrap_or(Value::Null);
    let Some(array) = value.as_array() else {
        if !value.is_null() {
            errors.push(SettingsValidationError::new(
                "pluginList",
                "expected an array; ignoring plugin list",
            ));
        }
        return Vec::new();
    };
    let mut plugins: Vec<PluginInfo> = array
        .iter()
        .filter_map(|item| serde_json::from_value::<PluginInfo>(item.clone()).ok())
        .filter(|plugin| plugin.is_allowed())
        .collect();
    plugins.sort_by_key(|plugin| {
        ALLOWED_PLUGIN_IDS
            .iter()
            .position(|id| *id == plugin.id)
            .unwrap_or(usize::MAX)
    });
    plugins.dedup_by(|a, b| a.id == b.id);
    plugins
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
        let (spotlight, mut section_errors) =
            SpotlightSettings::from_json_validated(&section("spotlight"))?;
        errors.append(&mut section_errors);
        let (dialog_enhancer, mut section_errors) =
            DialogEnhancerSettings::from_json_validated(&section("dialogEnhancer"))?;
        errors.append(&mut section_errors);
        let (appearance, mut section_errors) =
            Appearance::from_json_validated(&section("appearance"))?;
        errors.append(&mut section_errors);
        let (about, mut section_errors) = AboutSettings::from_json_validated(&section("about"))?;
        errors.append(&mut section_errors);
        let plugin_list = plugin_list_field(&mut object, &mut errors);
        let window_geometry = window_geometry_field(&mut object, &mut errors);
        let settings = Self {
            general,
            clipboard,
            search,
            capture,
            hotkeys,
            spotlight,
            dialog_enhancer,
            plugin_list,
            appearance,
            about,
            window_geometry,
        };
        Ok((settings, errors))
    }
}
