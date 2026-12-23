//! Shared GPUI design tokens.
//!
//! Window code can pass [`ColorToken::to_rgb_u32`] directly to `gpui::rgb`,
//! while tests and host-side design checks can use the values without
//! initializing a GPUI platform runtime.
//!
//! These tokens mirror the existing Win32 glass palette. They do not change the
//! Win32 implementation or its rendering path.

/// An opaque sRGB color. Alpha belongs to the GPUI paint/style that uses it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColorToken {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ColorToken {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Returns the `0xRRGGBB` value expected by `gpui::rgb`.
    pub const fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }

    /// Returns the `0xRRGGBBAA` value expected by `gpui::rgba`.
    pub const fn with_alpha(self, alpha: u8) -> u32 {
        (self.to_rgb_u32() << 8) | alpha as u32
    }

    /// Returns an uppercase CSS-style color, for example `#242428`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// WCAG 2.x relative luminance for an opaque sRGB color.
    pub fn relative_luminance(self) -> f64 {
        fn linearize(channel: u8) -> f64 {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }

        0.2126 * linearize(self.r) + 0.7152 * linearize(self.g) + 0.0722 * linearize(self.b)
    }
}

/// WCAG contrast ratio. The result is independent of argument order.
pub fn contrast_ratio(a: ColorToken, b: ColorToken) -> f64 {
    let a = a.relative_luminance();
    let b = b.relative_luminance();
    let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Refined cool-dark glass palette for the GPUI launcher, clipboard and
/// settings surfaces. The original Win32 `UiGlass` tokens are kept as names so
/// existing code keeps compiling, but every value has been retuned for a
/// richer, higher-contrast dark theme.
pub mod colors {
    use super::ColorToken;

    pub const BG_TOP: ColorToken = ColorToken::new(36, 40, 52);
    pub const BG_BOTTOM: ColorToken = ColorToken::new(20, 22, 30);
    pub const BG: ColorToken = ColorToken::new(26, 29, 38);
    pub const SIDEBAR: ColorToken = ColorToken::new(18, 20, 27);
    pub const CARD: ColorToken = ColorToken::new(36, 40, 52);
    pub const CARD_HOVER: ColorToken = ColorToken::new(44, 49, 64);
    pub const FIELD: ColorToken = ColorToken::new(42, 46, 60);
    pub const FIELD_HOVER: ColorToken = ColorToken::new(50, 55, 72);
    pub const HOVER: ColorToken = ColorToken::new(49, 54, 70);
    pub const SELECTED: ColorToken = ColorToken::new(58, 66, 88);
    pub const CHIP_ON: ColorToken = ColorToken::new(62, 72, 98);
    pub const CHIP_ON_TEXT: ColorToken = ColorToken::new(245, 247, 250);
    pub const TRACK: ColorToken = ColorToken::new(30, 33, 44);
    pub const TEXT: ColorToken = ColorToken::new(245, 247, 250);
    pub const MUTED: ColorToken = ColorToken::new(166, 176, 194);
    pub const SUBTLE: ColorToken = ColorToken::new(140, 151, 170);
    pub const ACCENT: ColorToken = ColorToken::new(10, 132, 255);
    pub const ACCENT_HOVER: ColorToken = ColorToken::new(64, 156, 255);
    pub const ACCENT_TEXT: ColorToken = ColorToken::new(124, 192, 255);
    pub const ACCENT_SOFT: ColorToken = ColorToken::new(32, 58, 94);
    pub const DANGER: ColorToken = ColorToken::new(255, 86, 76);
    pub const DANGER_TEXT: ColorToken = ColorToken::new(255, 140, 132);
    pub const SUCCESS: ColorToken = ColorToken::new(60, 200, 130);
    pub const WARNING: ColorToken = ColorToken::new(255, 196, 84);
    pub const KEYCAP: ColorToken = ColorToken::new(46, 51, 66);
    pub const HAIRLINE: ColorToken = ColorToken::new(58, 64, 82);
    pub const HAIRLINE_STRONG: ColorToken = ColorToken::new(80, 90, 114);
    pub const TILE: ColorToken = ColorToken::new(44, 49, 63);
    pub const LAUNCHER_SELECTION_FILL: ColorToken = ColorToken::new(44, 84, 138);
    pub const SCROLLBAR_TRACK: ColorToken = ColorToken::new(34, 38, 50);
    pub const SCROLLBAR_THUMB: ColorToken = ColorToken::new(96, 106, 128);
    pub const SCROLLBAR_THUMB_HOVER: ColorToken = ColorToken::new(136, 148, 174);
}

/// Typography shared by the GPUI launcher, clipboard, and settings windows.
pub mod typography {
    use gpui::{Font, FontFallbacks, FontWeight};

    pub const FONT_FAMILY: &str = "HarmonyOS Sans SC";

    /// First available fallback wins; the final fallback covers missing CJK UI
    /// fonts on non-Windows hosts.
    pub const FONT_FALLBACKS: [&str; 3] = [FONT_FAMILY, "Microsoft YaHei UI", "Segoe UI"];

    /// Segoe MDL2 Assets ships with Windows 10/11 and provides crisp,
    /// monochrome chrome icons (search, chevrons, pin, close, ...). The
    /// Win11 Fluent Icons font keeps the same codepoints as a fallback.
    pub const ICON_FONT_FAMILY: &str = "Segoe MDL2 Assets";
    pub const ICON_FONT_FALLBACKS: [&str; 2] = ["Segoe Fluent Icons", "Segoe UI Symbol"];

    fn configured_font(family: &str, weight: FontWeight) -> Font {
        let mut font = gpui::font(family);
        font.weight = weight;
        font.fallbacks = Some(FontFallbacks::from_fonts(
            FONT_FALLBACKS
                .iter()
                .map(|family| (*family).to_owned())
                .collect(),
        ));
        font
    }

    /// Returns the shared UI font with the complete fallback stack.
    pub fn font(weight: FontWeight) -> Font {
        configured_font(FONT_FAMILY, weight)
    }

    /// Returns a specialized family with the same CJK-capable fallback stack.
    pub fn font_for_family(family: &str, weight: FontWeight) -> Font {
        configured_font(family, weight)
    }

    /// Returns the Windows icon-font stack used for monochrome chrome icons.
    pub fn icon_font() -> Font {
        let mut font = gpui::font(ICON_FONT_FAMILY);
        font.weight = FontWeight::NORMAL;
        font.fallbacks = Some(FontFallbacks::from_fonts(
            ICON_FONT_FALLBACKS
                .iter()
                .map(|family| (*family).to_owned())
                .collect(),
        ));
        font
    }

    /// GPUI renders text through its own font stack with grayscale
    /// antialiasing. Do not place GDI/DirectWrite text over a GPUI surface:
    /// overlapping those paths causes double glyphs, blur, and color fringes.
    pub const GRAYSCALE_ANTIALIASING: bool = true;

    /// Numeric weights follow DirectWrite/OpenType conventions and can be
    /// mapped to the corresponding `gpui::FontWeight` at the render boundary.
    pub const WEIGHT_REGULAR: u16 = 400;
    pub const WEIGHT_MEDIUM: u16 = 500;
    pub const WEIGHT_SEMIBOLD: u16 = 600;

    // Every text run should set an explicit line height so CJK glyphs never
    // collide with the next line or with a subtitle in the same row.
    pub const LAUNCHER_TITLE_SIZE: f32 = 18.0;
    pub const LAUNCHER_TITLE_LINE: f32 = 24.0;
    pub const LAUNCHER_SUBTITLE_SIZE: f32 = 13.0;
    pub const LAUNCHER_SUBTITLE_LINE: f32 = 18.0;
    pub const LAUNCHER_SEARCH_SIZE: f32 = 17.0;
    pub const LAUNCHER_SEARCH_LINE: f32 = 24.0;
    pub const LAUNCHER_BADGE_SIZE: f32 = 11.0;
    pub const LAUNCHER_BADGE_LINE: f32 = 14.0;
    pub const LAUNCHER_EMPTY_SIZE: f32 = 15.0;
    pub const LAUNCHER_EMPTY_LINE: f32 = 22.0;
    pub const LAUNCHER_FOOTER_SIZE: f32 = 11.0;
    pub const LAUNCHER_FOOTER_LINE: f32 = 14.0;

    pub const CLIPBOARD_TITLE_SIZE: f32 = 18.0;
    pub const CLIPBOARD_TITLE_LINE: f32 = 24.0;
    pub const CLIPBOARD_COUNT_SIZE: f32 = 12.0;
    pub const CLIPBOARD_COUNT_LINE: f32 = 16.0;
    pub const CLIPBOARD_SEARCH_SIZE: f32 = 15.0;
    pub const CLIPBOARD_SEARCH_LINE: f32 = 20.0;
    pub const CLIPBOARD_ROW_TITLE_SIZE: f32 = 15.0;
    pub const CLIPBOARD_ROW_TITLE_LINE: f32 = 20.0;
    pub const CLIPBOARD_ROW_META_SIZE: f32 = 12.0;
    pub const CLIPBOARD_ROW_META_LINE: f32 = 16.0;
    pub const CLIPBOARD_PREVIEW_BODY_SIZE: f32 = 13.0;
    pub const CLIPBOARD_PREVIEW_BODY_LINE: f32 = 20.0;
    pub const CLIPBOARD_PREVIEW_CAPTION_SIZE: f32 = 12.0;
    pub const CLIPBOARD_PREVIEW_CAPTION_LINE: f32 = 16.0;
    pub const CLIPBOARD_KEYCAP_SIZE: f32 = 11.0;
    pub const CLIPBOARD_KEYCAP_LINE: f32 = 14.0;
    pub const CLIPBOARD_GROUP_SIZE: f32 = 12.0;
    pub const CLIPBOARD_GROUP_LINE: f32 = 16.0;

    pub const SETTINGS_TITLE_SIZE: f32 = 22.0;
    pub const SETTINGS_TITLE_LINE: f32 = 28.0;
    pub const SETTINGS_SUBTITLE_SIZE: f32 = 13.0;
    pub const SETTINGS_SUBTITLE_LINE: f32 = 18.0;
    pub const SETTINGS_BODY_SIZE: f32 = 14.0;
    pub const SETTINGS_BODY_LINE: f32 = 20.0;
    pub const SETTINGS_CAPTION_SIZE: f32 = 12.0;
    pub const SETTINGS_CAPTION_LINE: f32 = 16.0;
    pub const SETTINGS_SECTION_SIZE: f32 = 12.0;
    pub const SETTINGS_SECTION_LINE: f32 = 16.0;
    pub const SETTINGS_NAV_SIZE: f32 = 14.0;
    pub const SETTINGS_NAV_LINE: f32 = 20.0;
}

/// Logical (DIP) geometry. GPUI handles DPI scaling at the window boundary.
pub mod layout {
    pub const CLIPBOARD_DEFAULT_WIDTH: f32 = 440.0;
    pub const CLIPBOARD_DEFAULT_HEIGHT: f32 = 560.0;
    pub const CLIPBOARD_PREVIEW_WIDTH: f32 = 292.0;
    pub const CLIPBOARD_PREVIEW_IMAGE_HEIGHT: f32 = 328.0;
    pub const CLIPBOARD_PREVIEW_OTHER_HEIGHT: f32 = 180.0;
    pub const CLIPBOARD_PREVIEW_OUTER_GAP: f32 = 8.0;
    pub const WORK_AREA_MARGIN: f32 = 4.0;

    pub const LAUNCHER_WIDTH: f32 = 640.0;
    pub const LAUNCHER_MAX_VISIBLE_ROWS: usize = 8;
    pub const LAUNCHER_QUERY_HEIGHT: f32 = 64.0;
    pub const LAUNCHER_ROW_HEIGHT: f32 = 60.0;
    pub const LAUNCHER_FOOTER_HEIGHT: f32 = 32.0;
    pub const LAUNCHER_BOTTOM_GAP: f32 = 6.0;

    pub const CLIPBOARD_ROW_HEIGHT: f32 = 68.0;
    pub const CLIPBOARD_GROUP_HEIGHT: f32 = 30.0;
    pub const CLIPBOARD_FOOTER_HEIGHT: f32 = 42.0;

    pub const SETTINGS_DEFAULT_WIDTH: f32 = 860.0;
    pub const SETTINGS_DEFAULT_HEIGHT: f32 = 640.0;
    pub const SETTINGS_SIDEBAR_WIDTH: f32 = 208.0;
    pub const SETTINGS_ROW_HEIGHT: f32 = 64.0;

    pub const RADIUS_SMALL: f32 = 8.0;
    pub const RADIUS_MEDIUM: f32 = 12.0;
    pub const RADIUS_LARGE: f32 = 16.0;
    pub const RADIUS_PREVIEW: f32 = 14.0;

    pub const SPACE_XS: f32 = 4.0;
    pub const SPACE_SM: f32 = 8.0;
    pub const SPACE_MD: f32 = 12.0;
    pub const SPACE_LG: f32 = 16.0;
    pub const SPACE_XL: f32 = 24.0;
    pub const SPACE_XXL: f32 = 32.0;
}

/// Vertical glass gradient stops, ordered from top to bottom.
pub const fn glass_gradient() -> (ColorToken, ColorToken) {
    (colors::BG_TOP, colors::BG_BOTTOM)
}

// ── GPUI v2 appearance and dynamic palette ─────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Accent {
    #[default]
    Blue,
    Violet,
    Emerald,
    Amber,
    Rose,
}

impl Accent {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "blue" => Some(Self::Blue),
            "violet" => Some(Self::Violet),
            "emerald" => Some(Self::Emerald),
            "amber" => Some(Self::Amber),
            "rose" => Some(Self::Rose),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Emerald => "emerald",
            Self::Amber => "amber",
            Self::Rose => "rose",
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Blue,
        Self::Violet,
        Self::Emerald,
        Self::Amber,
        Self::Rose,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "comfortable" => Some(Self::Comfortable),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Compact => "compact",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Appearance {
    pub theme: ThemeMode,
    pub accent: Accent,
    pub density: Density,
}

impl Appearance {
    /// Leniently parses a host event payload. Missing or invalid fields keep
    /// the current defaults; `None` is only returned for non-object payloads.
    pub fn from_value(value: &serde_json::Value) -> Option<Self> {
        let object = value.as_object()?;
        let nested = object
            .get("appearance")
            .and_then(serde_json::Value::as_object);
        let source = nested.unwrap_or(object);
        let text = |key: &str| source.get(key).and_then(serde_json::Value::as_str);
        Some(Self {
            theme: text("theme").and_then(ThemeMode::parse).unwrap_or_default(),
            accent: text("accent").and_then(Accent::parse).unwrap_or_default(),
            density: text("density").and_then(Density::parse).unwrap_or_default(),
        })
    }

    pub fn density_scale(self) -> f32 {
        density_scale(self.density)
    }
}

/// Compact density shrinks row heights, padding and gaps by about 18%.
pub const fn density_scale(density: Density) -> f32 {
    match density {
        Density::Comfortable => 1.0,
        Density::Compact => 0.82,
    }
}

/// Scales a base row height (DIP) for the active density.
pub fn density_row_height(density: Density, comfortable_height: f32) -> f32 {
    comfortable_height * density_scale(density)
}

/// Scales a base spacing/padding metric (DIP) for the active density.
pub fn density_space(density: Density, comfortable_space: f32) -> f32 {
    comfortable_space * density_scale(density)
}

/// Resolves `system` by reading `HKCU\...\Themes\Personalize\AppsUseLightTheme`
/// (1 = light, anything else or read failure = dark).
pub fn system_theme() -> ThemeMode {
    system_theme_from_registry_value(read_apps_use_light_theme())
}

/// Pure mapping used by tests and by [`system_theme`].
pub fn system_theme_from_registry_value(value: Option<u32>) -> ThemeMode {
    match value {
        Some(1) => ThemeMode::Light,
        _ => ThemeMode::Dark,
    }
}

pub fn resolve_theme(theme: ThemeMode) -> ThemeMode {
    match theme {
        ThemeMode::System => system_theme(),
        other => other,
    }
}

#[cfg(windows)]
fn read_apps_use_light_theme() -> Option<u32> {
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: *mut c_void,
            sub_key: *const u16,
            options: u32,
            sam: u32,
            result: *mut *mut c_void,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: *mut c_void,
            value_name: *const u16,
            reserved: *mut u32,
            value_type: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: *mut c_void) -> i32;
    }

    const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
    const KEY_READ: u32 = 0x20019;
    const REG_DWORD: u32 = 4;

    let sub_key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut hkey: *mut c_void = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub_key.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut value_type = 0u32;
        let mut data = 0u32;
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            (&mut data as *mut u32).cast::<u8>(),
            &mut data_len,
        );
        RegCloseKey(hkey);
        if status == 0 && value_type == REG_DWORD && data_len >= 4 {
            Some(data)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
fn read_apps_use_light_theme() -> Option<u32> {
    None
}

/// Complete semantic palette consumed by GPUI windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg_top: ColorToken,
    pub bg_bottom: ColorToken,
    pub bg: ColorToken,
    pub sidebar: ColorToken,
    pub card: ColorToken,
    pub card_hover: ColorToken,
    pub field: ColorToken,
    pub field_hover: ColorToken,
    pub hover: ColorToken,
    pub selected: ColorToken,
    pub chip_on: ColorToken,
    pub chip_on_text: ColorToken,
    pub track: ColorToken,
    pub text: ColorToken,
    pub muted: ColorToken,
    pub subtle: ColorToken,
    pub accent: ColorToken,
    pub accent_hover: ColorToken,
    pub accent_text: ColorToken,
    pub accent_soft: ColorToken,
    pub danger: ColorToken,
    pub danger_text: ColorToken,
    pub success: ColorToken,
    pub warning: ColorToken,
    pub keycap: ColorToken,
    pub hairline: ColorToken,
    pub hairline_strong: ColorToken,
    pub tile: ColorToken,
    pub launcher_selection_fill: ColorToken,
    pub scrollbar_track: ColorToken,
    pub scrollbar_thumb: ColorToken,
    pub scrollbar_thumb_hover: ColorToken,
}

#[derive(Clone, Copy)]
struct AccentColors {
    accent: ColorToken,
    hover: ColorToken,
    text: ColorToken,
    soft: ColorToken,
}

fn accent_colors(light: bool, accent: Accent) -> AccentColors {
    if light {
        match accent {
            Accent::Blue => AccentColors {
                accent: ColorToken::new(37, 99, 235),
                hover: ColorToken::new(29, 78, 216),
                text: ColorToken::new(29, 78, 216),
                soft: ColorToken::new(219, 234, 254),
            },
            Accent::Violet => AccentColors {
                accent: ColorToken::new(124, 58, 237),
                hover: ColorToken::new(109, 40, 217),
                text: ColorToken::new(91, 33, 182),
                soft: ColorToken::new(237, 233, 254),
            },
            Accent::Emerald => AccentColors {
                accent: ColorToken::new(16, 185, 129),
                hover: ColorToken::new(5, 150, 105),
                text: ColorToken::new(4, 120, 87),
                soft: ColorToken::new(209, 250, 229),
            },
            Accent::Amber => AccentColors {
                accent: ColorToken::new(217, 119, 6),
                hover: ColorToken::new(180, 83, 9),
                text: ColorToken::new(146, 64, 14),
                soft: ColorToken::new(254, 243, 199),
            },
            Accent::Rose => AccentColors {
                accent: ColorToken::new(225, 29, 72),
                hover: ColorToken::new(190, 18, 60),
                text: ColorToken::new(190, 18, 60),
                soft: ColorToken::new(255, 228, 230),
            },
        }
    } else {
        match accent {
            Accent::Blue => AccentColors {
                accent: colors::ACCENT,
                hover: colors::ACCENT_HOVER,
                text: colors::ACCENT_TEXT,
                soft: colors::ACCENT_SOFT,
            },
            Accent::Violet => AccentColors {
                accent: ColorToken::new(139, 92, 246),
                hover: ColorToken::new(167, 139, 250),
                text: ColorToken::new(196, 181, 253),
                soft: ColorToken::new(51, 35, 90),
            },
            Accent::Emerald => AccentColors {
                accent: ColorToken::new(16, 185, 129),
                hover: ColorToken::new(52, 211, 153),
                text: ColorToken::new(110, 231, 183),
                soft: ColorToken::new(18, 61, 50),
            },
            Accent::Amber => AccentColors {
                accent: ColorToken::new(245, 158, 11),
                hover: ColorToken::new(251, 191, 36),
                text: ColorToken::new(252, 211, 77),
                soft: ColorToken::new(74, 52, 18),
            },
            Accent::Rose => AccentColors {
                accent: ColorToken::new(244, 63, 94),
                hover: ColorToken::new(251, 113, 133),
                text: ColorToken::new(253, 164, 175),
                soft: ColorToken::new(77, 29, 42),
            },
        }
    }
}

fn dark_palette(accent: Accent) -> Palette {
    let accent = accent_colors(false, accent);
    Palette {
        bg_top: colors::BG_TOP,
        bg_bottom: colors::BG_BOTTOM,
        bg: colors::BG,
        sidebar: colors::SIDEBAR,
        card: colors::CARD,
        card_hover: colors::CARD_HOVER,
        field: colors::FIELD,
        field_hover: colors::FIELD_HOVER,
        hover: colors::HOVER,
        selected: colors::SELECTED,
        chip_on: colors::CHIP_ON,
        chip_on_text: colors::CHIP_ON_TEXT,
        track: colors::TRACK,
        text: colors::TEXT,
        muted: colors::MUTED,
        subtle: colors::SUBTLE,
        accent: accent.accent,
        accent_hover: accent.hover,
        accent_text: accent.text,
        accent_soft: accent.soft,
        danger: colors::DANGER,
        danger_text: colors::DANGER_TEXT,
        success: colors::SUCCESS,
        warning: colors::WARNING,
        keycap: colors::KEYCAP,
        hairline: colors::HAIRLINE,
        hairline_strong: colors::HAIRLINE_STRONG,
        tile: colors::TILE,
        launcher_selection_fill: colors::LAUNCHER_SELECTION_FILL,
        scrollbar_track: colors::SCROLLBAR_TRACK,
        scrollbar_thumb: colors::SCROLLBAR_THUMB,
        scrollbar_thumb_hover: colors::SCROLLBAR_THUMB_HOVER,
    }
}

fn light_palette(accent: Accent) -> Palette {
    let accent = accent_colors(true, accent);
    Palette {
        bg_top: ColorToken::new(247, 248, 251),
        bg_bottom: ColorToken::new(238, 241, 246),
        bg: ColorToken::new(244, 245, 248),
        sidebar: ColorToken::new(235, 238, 244),
        card: ColorToken::new(255, 255, 255),
        card_hover: ColorToken::new(243, 246, 251),
        field: ColorToken::new(255, 255, 255),
        field_hover: ColorToken::new(240, 244, 250),
        hover: ColorToken::new(232, 237, 246),
        selected: ColorToken::new(215, 229, 250),
        chip_on: accent.soft,
        chip_on_text: accent.text,
        track: ColorToken::new(221, 226, 234),
        text: ColorToken::new(27, 31, 39),
        muted: ColorToken::new(78, 89, 105),
        subtle: ColorToken::new(90, 101, 119),
        accent: accent.accent,
        accent_hover: accent.hover,
        accent_text: accent.text,
        accent_soft: accent.soft,
        danger: ColorToken::new(220, 38, 38),
        danger_text: ColorToken::new(185, 28, 28),
        success: ColorToken::new(21, 128, 61),
        warning: ColorToken::new(180, 83, 9),
        keycap: ColorToken::new(232, 236, 243),
        hairline: ColorToken::new(216, 222, 232),
        hairline_strong: ColorToken::new(181, 190, 204),
        tile: ColorToken::new(248, 249, 252),
        launcher_selection_fill: ColorToken::new(215, 229, 250),
        scrollbar_track: ColorToken::new(229, 233, 240),
        scrollbar_thumb: ColorToken::new(167, 176, 191),
        scrollbar_thumb_hover: ColorToken::new(127, 138, 156),
    }
}

/// Builds the palette for an explicit appearance without reading global state.
pub fn palette_for(appearance: Appearance) -> Palette {
    match resolve_theme(appearance.theme) {
        ThemeMode::Light => light_palette(appearance.accent),
        _ => dark_palette(appearance.accent),
    }
}

static APPEARANCE: std::sync::RwLock<Appearance> = std::sync::RwLock::new(Appearance {
    theme: ThemeMode::Dark,
    accent: Accent::Blue,
    density: Density::Comfortable,
});

pub fn appearance() -> Appearance {
    *APPEARANCE.read().unwrap_or_else(|error| error.into_inner())
}

pub fn set_appearance(appearance: Appearance) {
    *APPEARANCE
        .write()
        .unwrap_or_else(|error| error.into_inner()) = appearance;
    APPEARANCE_REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
}

static APPEARANCE_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Monotonic counter bumped by every [`set_appearance`] call. Windows use it
/// to detect appearance changes that happened while they were hidden.
pub fn appearance_revision() -> u64 {
    APPEARANCE_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

/// Palette for the current global appearance. Reads the Windows
/// `AppsUseLightTheme` value when the theme mode is `system`.
pub fn palette() -> Palette {
    palette_for(appearance())
}

/// Effective theme (never returns `System`).
pub fn effective_theme() -> ThemeMode {
    resolve_theme(appearance().theme)
}

pub fn effective_density() -> Density {
    appearance().density
}

#[cfg(test)]
mod tests {
    use gpui::Styled;

    use super::colors::*;
    use super::layout::*;
    use super::typography::*;
    use super::{contrast_ratio, glass_gradient, ColorToken};

    fn assert_color(actual: ColorToken, expected: (u8, u8, u8)) {
        assert_eq!(actual, ColorToken::new(expected.0, expected.1, expected.2));
    }

    #[test]
    fn palette_matches_refined_glass_tokens() {
        assert_color(BG_TOP, (36, 40, 52));
        assert_color(BG_BOTTOM, (20, 22, 30));
        assert_color(BG, (26, 29, 38));
        assert_color(SIDEBAR, (18, 20, 27));
        assert_color(CARD, (36, 40, 52));
        assert_color(CARD_HOVER, (44, 49, 64));
        assert_color(FIELD, (42, 46, 60));
        assert_color(FIELD_HOVER, (50, 55, 72));
        assert_color(HOVER, (49, 54, 70));
        assert_color(SELECTED, (58, 66, 88));
        assert_color(CHIP_ON, (62, 72, 98));
        assert_color(CHIP_ON_TEXT, (245, 247, 250));
        assert_color(TRACK, (30, 33, 44));
        assert_color(TEXT, (245, 247, 250));
        assert_color(MUTED, (166, 176, 194));
        assert_color(SUBTLE, (140, 151, 170));
        assert_color(ACCENT, (10, 132, 255));
        assert_color(ACCENT_HOVER, (64, 156, 255));
        assert_color(ACCENT_TEXT, (124, 192, 255));
        assert_color(ACCENT_SOFT, (32, 58, 94));
        assert_color(DANGER, (255, 86, 76));
        assert_color(DANGER_TEXT, (255, 140, 132));
        assert_color(SUCCESS, (60, 200, 130));
        assert_color(WARNING, (255, 196, 84));
        assert_color(KEYCAP, (46, 51, 66));
        assert_color(HAIRLINE, (58, 64, 82));
        assert_color(HAIRLINE_STRONG, (80, 90, 114));
        assert_color(TILE, (44, 49, 63));
        assert_color(LAUNCHER_SELECTION_FILL, (44, 84, 138));
        assert_color(SCROLLBAR_TRACK, (34, 38, 50));
        assert_color(SCROLLBAR_THUMB, (96, 106, 128));
        assert_color(SCROLLBAR_THUMB_HOVER, (136, 148, 174));
    }

    #[test]
    fn rgb_and_hex_conversions_use_rrggbb_order() {
        assert_eq!(BG_TOP.to_rgb_u32(), 0x24_28_34);
        assert_eq!(BG_BOTTOM.to_rgb_u32(), 0x14_16_1E);
        assert_eq!(ACCENT.to_rgb_u32(), 0x0A_84_FF);
        assert_eq!(TEXT.to_rgb_u32(), 0xF5_F7_FA);
        assert_eq!(BG_TOP.to_hex(), "#242834");
        assert_eq!(ACCENT.to_hex(), "#0A84FF");
        assert_eq!(ColorToken::new(0, 15, 255).to_hex(), "#000FFF");
    }

    #[test]
    fn configured_font_keeps_harmonyos_fallbacks_and_weight() {
        assert_eq!(FONT_FAMILY, "HarmonyOS Sans SC");
        assert_eq!(
            FONT_FALLBACKS,
            [FONT_FAMILY, "Microsoft YaHei UI", "Segoe UI"]
        );

        let font = font(gpui::FontWeight::SEMIBOLD);
        assert_eq!(font.family.as_ref(), FONT_FAMILY);
        assert_eq!(font.weight, gpui::FontWeight::SEMIBOLD);
        assert_eq!(
            font.fallbacks.as_ref().unwrap().fallback_list(),
            FONT_FALLBACKS
        );
        assert!(GRAYSCALE_ANTIALIASING);
        assert_eq!(
            (WEIGHT_REGULAR, WEIGHT_MEDIUM, WEIGHT_SEMIBOLD),
            (400, 500, 600)
        );
    }

    #[test]
    fn styled_element_keeps_fallbacks_when_weight_is_refined() {
        let mut root = gpui::div()
            .font(font(gpui::FontWeight::MEDIUM))
            .font_weight(gpui::FontWeight::SEMIBOLD);
        let style = gpui::Styled::style(&mut root);

        assert_eq!(style.text.font_family.as_deref(), Some(FONT_FAMILY));
        assert_eq!(
            style.text.font_fallbacks.as_ref().unwrap().fallback_list(),
            FONT_FALLBACKS
        );
        assert_eq!(style.text.font_weight, Some(gpui::FontWeight::SEMIBOLD));
    }

    #[test]
    fn specialized_font_keeps_cjk_fallbacks() {
        let font = font_for_family("Consolas", gpui::FontWeight::NORMAL);
        assert_eq!(font.family.as_ref(), "Consolas");
        assert_eq!(font.weight, gpui::FontWeight::NORMAL);
        assert_eq!(
            font.fallbacks.as_ref().unwrap().fallback_list(),
            FONT_FALLBACKS
        );
    }

    #[test]
    fn icon_font_uses_windows_icon_stack() {
        let font = icon_font();
        assert_eq!(font.family.as_ref(), ICON_FONT_FAMILY);
        assert_eq!(
            font.fallbacks.as_ref().unwrap().fallback_list(),
            ICON_FONT_FALLBACKS
        );
    }

    #[test]
    fn typography_sizes_match_the_design_contract() {
        assert_eq!(LAUNCHER_TITLE_SIZE, 18.0);
        assert_eq!(LAUNCHER_TITLE_LINE, 24.0);
        assert_eq!(LAUNCHER_SUBTITLE_SIZE, 13.0);
        assert_eq!(LAUNCHER_SUBTITLE_LINE, 18.0);
        assert_eq!(LAUNCHER_SEARCH_SIZE, 17.0);
        assert_eq!(LAUNCHER_SEARCH_LINE, 24.0);
        assert_eq!(LAUNCHER_BADGE_SIZE, 11.0);
        assert_eq!(LAUNCHER_EMPTY_SIZE, 15.0);
        assert_eq!(CLIPBOARD_TITLE_SIZE, 18.0);
        assert_eq!(CLIPBOARD_TITLE_LINE, 24.0);
        assert_eq!(CLIPBOARD_COUNT_SIZE, 12.0);
        assert_eq!(CLIPBOARD_SEARCH_SIZE, 15.0);
        assert_eq!(CLIPBOARD_SEARCH_LINE, 20.0);
        assert_eq!(CLIPBOARD_ROW_TITLE_SIZE, 15.0);
        assert_eq!(CLIPBOARD_ROW_TITLE_LINE, 20.0);
        assert_eq!(CLIPBOARD_ROW_META_SIZE, 12.0);
        assert_eq!(CLIPBOARD_ROW_META_LINE, 16.0);
        assert_eq!(CLIPBOARD_PREVIEW_BODY_SIZE, 13.0);
        assert_eq!(CLIPBOARD_PREVIEW_BODY_LINE, 20.0);
        assert_eq!(CLIPBOARD_PREVIEW_CAPTION_SIZE, 12.0);
        assert_eq!(CLIPBOARD_KEYCAP_SIZE, 11.0);
        assert_eq!(CLIPBOARD_GROUP_SIZE, 12.0);
        assert_eq!(SETTINGS_BODY_SIZE, 14.0);
        assert_eq!(SETTINGS_BODY_LINE, 20.0);
        assert_eq!(SETTINGS_CAPTION_SIZE, 12.0);
        assert_eq!(SETTINGS_TITLE_SIZE, 22.0);
        assert_eq!(SETTINGS_TITLE_LINE, 28.0);
        assert_eq!(SETTINGS_NAV_SIZE, 14.0);
        assert_eq!(SETTINGS_NAV_LINE, 20.0);
    }

    #[test]
    fn geometry_matches_existing_window_contracts() {
        assert_eq!(
            (CLIPBOARD_DEFAULT_WIDTH, CLIPBOARD_DEFAULT_HEIGHT),
            (440.0, 560.0)
        );
        assert_eq!(CLIPBOARD_PREVIEW_WIDTH, 292.0);
        assert_eq!(CLIPBOARD_PREVIEW_IMAGE_HEIGHT, 328.0);
        assert_eq!(CLIPBOARD_PREVIEW_OTHER_HEIGHT, 180.0);
        assert_eq!(CLIPBOARD_PREVIEW_OUTER_GAP, 8.0);
        assert_eq!(WORK_AREA_MARGIN, 4.0);
        assert_eq!(LAUNCHER_WIDTH, 640.0);
        assert_eq!(LAUNCHER_MAX_VISIBLE_ROWS, 8);
        assert_eq!((LAUNCHER_QUERY_HEIGHT, LAUNCHER_ROW_HEIGHT), (64.0, 60.0));
        assert_eq!(LAUNCHER_FOOTER_HEIGHT, 32.0);
        assert_eq!(LAUNCHER_BOTTOM_GAP, 6.0);
        assert_eq!(CLIPBOARD_ROW_HEIGHT, 68.0);
        assert_eq!(CLIPBOARD_GROUP_HEIGHT, 30.0);
        assert_eq!(CLIPBOARD_FOOTER_HEIGHT, 42.0);
        assert_eq!(
            (SETTINGS_DEFAULT_WIDTH, SETTINGS_DEFAULT_HEIGHT),
            (860.0, 640.0)
        );
        assert_eq!(SETTINGS_SIDEBAR_WIDTH, 208.0);
        assert_eq!(SETTINGS_ROW_HEIGHT, 64.0);
        assert_eq!(
            (RADIUS_SMALL, RADIUS_MEDIUM, RADIUS_LARGE),
            (8.0, 12.0, 16.0)
        );
        assert_eq!(RADIUS_PREVIEW, 14.0);
        assert_eq!(
            (SPACE_XS, SPACE_SM, SPACE_MD, SPACE_LG, SPACE_XL, SPACE_XXL),
            (4.0, 8.0, 12.0, 16.0, 24.0, 32.0)
        );
    }

    #[test]
    fn glass_gradient_preserves_top_to_bottom_order() {
        assert_eq!(glass_gradient(), (BG_TOP, BG_BOTTOM));
        assert!(BG_TOP.relative_luminance() > BG_BOTTOM.relative_luminance());
    }

    #[test]
    fn primary_text_meets_wcag_aaa_on_background() {
        assert!(contrast_ratio(TEXT, BG) >= 7.0);
    }

    #[test]
    fn muted_text_meets_wcag_aa_on_background() {
        assert!(contrast_ratio(MUTED, BG) >= 4.5);
        assert!(contrast_ratio(SUBTLE, BG) >= 4.5);
        assert!(contrast_ratio(SUBTLE, CARD) >= 4.5);
        assert!(contrast_ratio(MUTED, CARD) >= 4.5);
        assert!(contrast_ratio(TEXT, SELECTED) >= 4.5);
        assert!(contrast_ratio(CHIP_ON_TEXT, CHIP_ON) >= 4.5);
        assert!(contrast_ratio(ACCENT_TEXT, CARD) >= 4.5);
        assert!(contrast_ratio(DANGER_TEXT, CARD) >= 4.5);
        assert!(contrast_ratio(ACCENT_TEXT, ACCENT_SOFT) >= 4.5);
    }

    #[test]
    fn accent_contrast_is_recorded_without_changing_the_product_color() {
        let ratio = contrast_ratio(ACCENT, BG);
        // On the darker retuned background the product accent now clears AA
        // for normal text. On lighter cards use ACCENT_TEXT instead.
        assert!(ratio >= 4.5);
        assert!(contrast_ratio(ACCENT, CARD) < 4.5);
        assert_color(ACCENT, (10, 132, 255));
    }

    #[test]
    fn dark_gray_is_not_near_black() {
        let luminance = BG.relative_luminance();
        // The base surface stays visibly lifted above pure black while the
        // gradient top clears 0.02 luminance for a softer glass feel.
        assert!(luminance > 0.01);
        assert!(luminance < 0.02);
        assert!(BG_TOP.relative_luminance() > 0.02);
        assert_eq!(BG, ColorToken::new(26, 29, 38));
    }

    #[test]
    fn gray_text_is_neutral_and_contrast_is_symmetric() {
        assert!(TEXT.r.abs_diff(TEXT.g) <= 8);
        assert!(TEXT.g.abs_diff(TEXT.b) <= 8);
        assert!(MUTED.r.abs_diff(MUTED.g) <= 16);
        assert!(MUTED.g.abs_diff(MUTED.b) <= 24);
        assert_eq!(contrast_ratio(TEXT, BG), contrast_ratio(BG, TEXT));
        assert_eq!(contrast_ratio(BG, BG), 1.0);
        assert_eq!(
            contrast_ratio(ColorToken::new(0, 0, 0), ColorToken::new(255, 255, 255)),
            21.0
        );
    }

    #[test]
    fn default_appearance_palette_matches_existing_dark_tokens() {
        let pal = super::palette_for(super::Appearance::default());
        assert_eq!(pal.bg, super::colors::BG);
        assert_eq!(pal.card, super::colors::CARD);
        assert_eq!(pal.text, super::colors::TEXT);
        assert_eq!(pal.accent, super::colors::ACCENT);
        assert_eq!(pal.accent_text, super::colors::ACCENT_TEXT);
        assert_eq!(pal.danger_text, super::colors::DANGER_TEXT);
        assert_eq!(pal.bg_top, BG_TOP);
        assert_eq!(pal.bg_bottom, BG_BOTTOM);
    }

    #[test]
    fn light_palette_meets_wcag_aa_for_text_and_semantics() {
        for accent in super::Accent::ALL {
            let pal = super::palette_for(super::Appearance {
                theme: super::ThemeMode::Light,
                accent,
                density: super::Density::Comfortable,
            });
            for surface in [
                pal.bg,
                pal.card,
                pal.sidebar,
                pal.field,
                pal.selected,
                pal.tile,
            ] {
                assert!(
                    contrast_ratio(pal.text, surface) >= 4.5,
                    "text on light {accent:?} surface {surface:?} failed: {}",
                    contrast_ratio(pal.text, surface)
                );
            }
            for surface in [pal.bg, pal.card, pal.field] {
                assert!(
                    contrast_ratio(pal.muted, surface) >= 4.5,
                    "muted on {accent:?} failed: {}",
                    contrast_ratio(pal.muted, surface)
                );
                assert!(
                    contrast_ratio(pal.subtle, surface) >= 4.5,
                    "subtle on {accent:?} failed: {}",
                    contrast_ratio(pal.subtle, surface)
                );
                assert!(
                    contrast_ratio(pal.accent_text, surface) >= 4.5,
                    "accent_text on {accent:?} failed: {}",
                    contrast_ratio(pal.accent_text, surface)
                );
                assert!(
                    contrast_ratio(pal.danger_text, surface) >= 4.5,
                    "danger_text on {accent:?} failed: {}",
                    contrast_ratio(pal.danger_text, surface)
                );
            }
            assert!(
                contrast_ratio(pal.accent_text, pal.accent_soft) >= 4.5,
                "accent_text on soft {accent:?} failed: {}",
                contrast_ratio(pal.accent_text, pal.accent_soft)
            );
            assert!(
                contrast_ratio(pal.chip_on_text, pal.chip_on) >= 4.5,
                "chip {accent:?} failed: {}",
                contrast_ratio(pal.chip_on_text, pal.chip_on)
            );
        }
    }

    #[test]
    fn dark_palette_accent_text_meets_wcag_aa_for_every_accent() {
        for accent in super::Accent::ALL {
            let pal = super::palette_for(super::Appearance {
                theme: super::ThemeMode::Dark,
                accent,
                density: super::Density::Comfortable,
            });
            assert!(
                contrast_ratio(pal.accent_text, pal.card) >= 4.5,
                "{accent:?}"
            );
            assert!(contrast_ratio(pal.accent_text, pal.bg) >= 4.5, "{accent:?}");
            assert!(
                contrast_ratio(pal.accent_text, pal.accent_soft) >= 4.5,
                "{accent:?}"
            );
            assert!(
                contrast_ratio(pal.danger_text, pal.card) >= 4.5,
                "{accent:?}"
            );
        }
    }

    #[test]
    fn density_compact_scales_metrics_by_about_eighteen_percent() {
        let comfortable = super::density_scale(super::Density::Comfortable);
        let compact = super::density_scale(super::Density::Compact);
        assert_eq!(comfortable, 1.0);
        assert!((0.80..=0.85).contains(&compact), "{compact}");
        assert_eq!(
            super::density_row_height(super::Density::Comfortable, 64.0),
            64.0
        );
        assert!(super::density_row_height(super::Density::Compact, 64.0) < 64.0);
        assert!(super::density_space(super::Density::Compact, 12.0) < 12.0);
        assert_eq!(
            super::Appearance {
                density: super::Density::Compact,
                ..Default::default()
            }
            .density_scale(),
            compact
        );
    }

    #[test]
    fn system_theme_reads_apps_use_light_theme_value() {
        assert_eq!(
            super::system_theme_from_registry_value(Some(1)),
            super::ThemeMode::Light
        );
        assert_eq!(
            super::system_theme_from_registry_value(Some(0)),
            super::ThemeMode::Dark
        );
        assert_eq!(
            super::system_theme_from_registry_value(None),
            super::ThemeMode::Dark
        );
        assert_eq!(
            super::resolve_theme(super::ThemeMode::Light),
            super::ThemeMode::Light
        );
        assert_eq!(
            super::resolve_theme(super::ThemeMode::Dark),
            super::ThemeMode::Dark
        );
    }

    #[test]
    fn appearance_parses_lenient_event_payloads() {
        let parsed = super::Appearance::from_value(&serde_json::json!({
            "theme": "light",
            "accent": "rose",
            "density": "compact"
        }))
        .unwrap();
        assert_eq!(parsed.theme, super::ThemeMode::Light);
        assert_eq!(parsed.accent, super::Accent::Rose);
        assert_eq!(parsed.density, super::Density::Compact);
        let nested = super::Appearance::from_value(&serde_json::json!({
            "appearance": {"theme": "system", "accent": "bogus"}
        }))
        .unwrap();
        assert_eq!(nested.theme, super::ThemeMode::System);
        assert_eq!(nested.accent, super::Accent::Blue);
        assert_eq!(nested.density, super::Density::Comfortable);
        assert!(super::Appearance::from_value(&serde_json::json!("light")).is_none());
    }

    #[test]
    fn set_appearance_updates_global_palette_without_touching_dark_constants() {
        let previous = super::appearance();
        let light = super::Appearance {
            theme: super::ThemeMode::Light,
            accent: super::Accent::Emerald,
            density: super::Density::Compact,
        };
        super::set_appearance(light);
        assert_eq!(super::appearance(), light);
        assert_eq!(super::palette(), super::palette_for(light));
        assert_eq!(super::effective_theme(), super::ThemeMode::Light);
        assert_eq!(super::effective_density(), super::Density::Compact);
        super::set_appearance(previous);
        assert_eq!(super::colors::BG, ColorToken::new(26, 29, 38));
    }

    #[test]
    fn color_tokens_pack_rgba_and_appearance_revision_advances() {
        assert_eq!(ColorToken::new(10, 132, 255).with_alpha(0x66), 0x0A84FF66);
        assert_eq!(ColorToken::new(0, 0, 0).with_alpha(0x00), 0x00000000);
        assert_eq!(ColorToken::new(255, 255, 255).with_alpha(0x12), 0xFFFFFF12);

        let before = super::appearance_revision();
        let previous = super::appearance();
        super::set_appearance(super::Appearance {
            theme: super::ThemeMode::Light,
            accent: super::Accent::Rose,
            density: super::Density::Compact,
        });
        assert!(super::appearance_revision() > before);
        super::set_appearance(previous);
        assert!(super::appearance_revision() > before);
    }

    #[test]
    fn light_palette_accent_and_status_colors_stay_readable_on_cards() {
        for accent in super::Accent::ALL {
            let pal = super::palette_for(super::Appearance {
                theme: super::ThemeMode::Light,
                accent,
                density: super::Density::Comfortable,
            });
            assert!(contrast_ratio(pal.warning, pal.card) >= 3.0);
            assert!(contrast_ratio(pal.danger_text, pal.card) >= 4.5);
            assert!(contrast_ratio(pal.success, pal.card) >= 3.0);
            assert!(contrast_ratio(pal.chip_on_text, pal.chip_on) >= 4.5);
        }
    }
}
