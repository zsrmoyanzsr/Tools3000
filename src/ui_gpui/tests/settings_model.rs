#[path = "../src/settings_model.rs"]
mod settings_model;

use serde_json::json;
use settings_model::*;

fn assert_field<T: PartialEq + serde::Serialize>(
    call: &MessageBridgeCall,
    field: &str,
    expected: &T,
) {
    assert_eq!(call.params[field], serde_json::to_value(expected).unwrap());
}

#[test]
fn defaults_match_the_host_contract() {
    assert_eq!(DEFAULT_SETTINGS_WINDOW_WIDTH, 860);
    assert_eq!(DEFAULT_SETTINGS_WINDOW_HEIGHT, 640);
    assert_eq!(
        GeneralSettings::default(),
        GeneralSettings {
            language: Language::Auto,
            auto_start: false,
            hide_tray_icon: false,
            tray_left_click_action: TrayLeftClickAction::Screenshot,
            log_level: LogLevel::Info,
        }
    );
    let clipboard = ClipboardSettings::default();
    assert!(clipboard.enabled && clipboard.capture_images && clipboard.capture_files);
    assert!(clipboard.auto_paste && clipboard.single_click_paste);
    assert!(clipboard.hide_on_paste && clipboard.hide_on_blur);
    assert_eq!((clipboard.max_items, clipboard.max_days), (100, 30));
    assert_eq!(
        (clipboard.window_width_dip, clipboard.window_height_dip),
        (440, 560)
    );
    assert_eq!(
        SearchSettings::default(),
        SearchSettings {
            default_category: SearchCategory::App,
            pinyin_enabled: true,
            hide_on_blur: true,
        }
    );
    assert_eq!(
        CaptureSettings::default(),
        CaptureSettings {
            copy_to_clipboard: true,
            save_to_file: true,
            include_cursor: false,
            auto_detect_window: true,
        }
    );
    assert_eq!(
        HotkeySettings::default(),
        HotkeySettings {
            toggle_clipboard: "Win+V".into(),
            toggle_search: "Alt+Space".into(),
            screenshot: "Shift+Win+S".into(),
        }
    );
}

#[test]
fn window_geometry_is_optional_and_uses_camel_case() {
    let (legacy, errors) = SettingsState::from_json_validated("{}").unwrap();
    assert_eq!(legacy.window_geometry, None);
    assert!(errors.is_empty());
    let geometry = WindowGeometry {
        x: -120,
        y: 40,
        width: 900,
        height: 700,
        dpi: 144,
    };
    let (state, errors) =
        SettingsState::from_json_validated(&json!({"windowGeometry": geometry}).to_string())
            .unwrap();
    assert_eq!(state.window_geometry, Some(geometry));
    assert!(errors.is_empty());
    assert_eq!(json!(geometry)["dpi"], 144);
    let direct: WindowGeometry = serde_json::from_value(json!({
        "x": 0, "y": 0, "width": 860, "height": 640
    }))
    .unwrap();
    assert_eq!(direct.dpi, 96);
}

#[test]
fn window_geometry_reads_clamp_but_never_crash_on_bad_values() {
    let (state, errors) = SettingsState::from_json_validated(
        r#"{"windowGeometry":{"x":-9999999,"y":9999999,"width":1,"height":999999,"dpi":1}}"#,
    )
    .unwrap();
    assert_eq!(
        state.window_geometry,
        Some(WindowGeometry {
            x: -MAX_SETTINGS_WINDOW_COORDINATE,
            y: MAX_SETTINGS_WINDOW_COORDINATE,
            width: MIN_SETTINGS_WINDOW_WIDTH,
            height: MAX_SETTINGS_WINDOW_DIMENSION,
            dpi: MIN_SETTINGS_WINDOW_DPI,
        })
    );
    assert!(errors.is_empty());
    for value in [
        json!(null),
        json!([]),
        json!({"x": 0, "y": 0, "width": 0, "height": 640, "dpi": 96}),
        json!({"x": 0.5, "y": 0, "width": 860, "height": 640, "dpi": 96}),
        json!({"x": 0, "y": 0, "width": 860}),
    ] {
        let (state, _) =
            SettingsState::from_json_validated(&json!({"windowGeometry": value}).to_string())
                .unwrap();
        assert_eq!(state.window_geometry, None);
    }
    let (state, _) = SettingsState::from_json_validated(
        r#"{"windowGeometry":{"x":0,"y":0,"width":860,"height":640,"dpi":"96"}}"#,
    )
    .unwrap();
    assert_eq!(state.window_geometry.unwrap().dpi, 96);
}

#[test]
fn clipboard_ranges_are_clamped_with_diagnostics() {
    let mut settings = ClipboardSettings {
        max_items: 1,
        max_days: 4000,
        window_width_dip: 1,
        window_height_dip: 9999,
        ..Default::default()
    };
    let errors = validate_clipboard(&mut settings);
    assert_eq!(settings.max_items, 20);
    assert_eq!(settings.max_days, 3650);
    assert_eq!(settings.window_width_dip, 360);
    assert_eq!(settings.window_height_dip, 1600);
    assert_eq!(errors.len(), 4);
    assert!(errors
        .iter()
        .all(|error| error.to_string().contains("clamped")));

    let mut settings = ClipboardSettings {
        max_items: 9000,
        max_days: 0,
        window_width_dip: 900,
        window_height_dip: 420,
        ..Default::default()
    };
    assert_eq!(validate_clipboard(&mut settings).len(), 2);
    assert_eq!((settings.max_items, settings.window_width_dip), (5000, 480));
    assert!(validate_clipboard(&mut settings).is_empty());
}

#[test]
fn invalid_enums_fall_back_and_report_displayable_errors() {
    for value in [
        "auto", "system", "zh-CN", "zh-TW", "zh-HK", "en-US", "ja-JP", "ko-KR", "ru-RU", "pt-BR",
        "es-ES",
    ] {
        let language: Language = serde_json::from_str(&format!("\"{value}\"")).unwrap();
        assert_eq!(serde_json::to_value(language).unwrap(), value);
    }

    for value in ["screenshot", "open_settings", "open_menu", "double_click"] {
        assert!(value.parse::<TrayLeftClickAction>().is_ok());
    }
    for value in ["trace", "debug", "info", "warn", "error"] {
        assert!(value.parse::<LogLevel>().is_ok());
    }
    for value in ["app", "all", "bookmark", "file"] {
        assert!(value.parse::<SearchCategory>().is_ok());
    }

    let (general, errors) = GeneralSettings::from_json_validated(
        r#"{"language":"xx","trayLeftClickAction":"quit","logLevel":"verbose"}"#,
    )
    .unwrap();
    assert_eq!(general.language, Language::Auto);
    assert_eq!(
        general.tray_left_click_action,
        TrayLeftClickAction::Screenshot
    );
    assert_eq!(general.log_level, LogLevel::Info);
    assert_eq!(errors.len(), 3);
    assert!(errors.iter().all(|error| !error.to_string().is_empty()));

    let (search, errors) =
        SearchSettings::from_json_validated(r#"{"defaultCategory":"plugin"}"#).unwrap();
    assert_eq!(search.default_category, SearchCategory::App);
    assert_eq!(errors[0].field, "defaultCategory");

    let general: GeneralSettings = serde_json::from_str(r#"{"logLevel":"verbose"}"#).unwrap();
    assert_eq!(general.log_level, LogLevel::Info);
}

#[test]
fn missing_and_wrongly_typed_fields_use_defaults() {
    let general: GeneralSettings = serde_json::from_str("{}").unwrap();
    let clipboard: ClipboardSettings = serde_json::from_str("{}").unwrap();
    let search: SearchSettings = serde_json::from_str("{}").unwrap();
    let capture: CaptureSettings = serde_json::from_str("{}").unwrap();
    let hotkeys: HotkeySettings = serde_json::from_str("{}").unwrap();
    assert_eq!(general, GeneralSettings::default());
    assert_eq!(clipboard, ClipboardSettings::default());
    assert_eq!(search, SearchSettings::default());
    assert_eq!(capture, CaptureSettings::default());
    assert_eq!(hotkeys, HotkeySettings::default());

    let (clipboard, errors) = ClipboardSettings::from_json_validated(
        r#"{"enabled":"yes","maxItems":-1,"maxDays":"forever"}"#,
    )
    .unwrap();
    assert!(clipboard.enabled);
    assert_eq!(clipboard.max_items, 20);
    assert_eq!(clipboard.max_days, 30);
    assert_eq!(errors.len(), 3);

    let (hotkeys, errors) = HotkeySettings::from_json_validated(r#"{"screenshot":" "}"#).unwrap();
    assert_eq!(hotkeys.screenshot, "Shift+Win+S");
    assert_eq!(errors.len(), 1);

    let (mut state, errors) = SettingsState::from_json_validated("{}").unwrap();
    assert_eq!(state, SettingsState::default());
    assert!(errors.is_empty());
    assert!(validate_settings(&mut state).is_empty());
}

#[test]
fn dtos_use_camel_case_json_keys() {
    let general: GeneralSettings = serde_json::from_str(
        r#"{"language":"en-US","autoStart":true,"hideTrayIcon":true,"trayLeftClickAction":"open_settings","logLevel":"debug"}"#,
    )
    .unwrap();
    assert!(general.auto_start);
    assert_eq!(
        general.tray_left_click_action,
        TrayLeftClickAction::OpenSettings
    );
    assert_eq!(serde_json::to_value(general).unwrap()["hideTrayIcon"], true);

    let clipboard: ClipboardSettings = serde_json::from_str(
        r#"{"captureImages":false,"captureFiles":false,"singleClickPaste":false,"hideOnPaste":false,"hideOnBlur":false,"maxItems":20,"maxDays":0,"windowWidthDip":360,"windowHeightDip":420}"#,
    )
    .unwrap();
    assert!(!clipboard.capture_images);
    let encoded = serde_json::to_value(clipboard).unwrap();
    assert_eq!(encoded["maxItems"], 20);
    assert_eq!(encoded["windowWidthDip"], 360);
    assert_eq!(encoded["windowHeightDip"], 420);
    assert!(encoded.get("windowWidth").is_none());
    assert!(encoded.get("windowHeight").is_none());
}

#[test]
fn patches_contain_only_changed_fields_and_use_the_right_methods() {
    let before = SettingsState::default();
    let mut after = before.clone();
    after.general.auto_start = true;
    after.clipboard.enabled = false;
    after.clipboard.max_items = 250;
    after.clipboard.window_width_dip = 460;
    after.clipboard.window_height_dip = 600;
    after.search.pinyin_enabled = false;
    after.capture.include_cursor = true;
    after.hotkeys.toggle_clipboard = "Ctrl+Shift+V".into();
    after.hotkeys.toggle_search = "Ctrl+Space".into();
    after.hotkeys.screenshot = "PrintScreen".into();

    assert!(build_general_patch(&before.general, &before.general).is_empty());
    let general = build_general_patch(&before.general, &after.general);
    assert_eq!(general.len(), 1);
    assert_eq!(general[0].method, "general.updateSettings");
    assert_eq!(general[0].params.as_object().unwrap().len(), 1);
    assert_field(&general[0], "autoStart", &true);

    let clipboard = build_clipboard_patch(&before.clipboard, &after.clipboard);
    assert_eq!(clipboard.len(), 1);
    assert_eq!(clipboard[0].method, "clipboard.updateSettings");
    assert_eq!(clipboard[0].params.as_object().unwrap().len(), 4);
    assert_field(&clipboard[0], "enabled", &false);
    assert_field(&clipboard[0], "maxItems", &250);
    assert_field(&clipboard[0], "windowWidthDip", &460);
    assert_field(&clipboard[0], "windowHeightDip", &600);
    assert!(clipboard[0].params.get("windowWidth").is_none());
    assert!(clipboard[0].params.get("windowHeight").is_none());

    let search = build_search_patch(&before.search, &after.search);
    assert_eq!(search[0].method, "search.saveSettings");
    assert_eq!(search[0].params.as_object().unwrap().len(), 1);
    assert_field(&search[0], "pinyinEnabled", &false);

    let capture = build_capture_patch(&before.capture, &after.capture);
    assert_eq!(capture[0].method, "capture.updateSettings");
    assert_eq!(capture[0].params.as_object().unwrap().len(), 1);
    assert_field(&capture[0], "includeCursor", &true);

    for (page, name, hotkey) in [
        (SettingsPage::Clipboard, "Toggle Clipboard", "Ctrl+Shift+V"),
        (SettingsPage::Search, "Toggle Search", "Ctrl+Space"),
        (SettingsPage::Capture, "Screenshot", "PrintScreen"),
    ] {
        let calls = build_hotkey_patch(page, &before.hotkeys, &after.hotkeys);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "hotkey.rebind");
        assert_eq!(calls[0].params, json!({"name": name, "hotkey": hotkey}));
    }
    assert!(build_hotkey_patch(SettingsPage::General, &before.hotkeys, &after.hotkeys).is_empty());
}

#[test]
fn page_patches_do_not_leak_between_pages() {
    let before = SettingsState::default();
    let mut after = before.clone();
    after.search.default_category = SearchCategory::Bookmark;
    after.hotkeys.toggle_search = "Ctrl+Space".into();
    assert!(build_page_patch(SettingsPage::General, &before, &after).is_empty());
    assert!(build_page_patch(SettingsPage::Clipboard, &before, &after).is_empty());
    assert!(build_page_patch(SettingsPage::Capture, &before, &after).is_empty());
    assert_eq!(
        build_page_patch(SettingsPage::Search, &before, &after).len(),
        2
    );
    assert!(build_page_patch(SettingsPage::General, &before, &before).is_empty());
}

#[test]
fn close_hides_and_quit_is_separate() {
    let close = SettingsCloseAction::Hide;
    assert!(close.hides_window());
    assert!(!close.quits_application());
    let quit = SettingsQuitAction::Quit;
    assert!(quit.quits_application());
    assert_ne!(format!("{close:?}"), format!("{quit:?}"));
}

#[test]
fn settings_pages_have_stable_labels_and_order() {
    let pages = SettingsPage::ALL;
    assert_eq!(pages.len(), 4);
    assert_eq!(
        pages.iter().map(|page| page.label()).collect::<Vec<_>>(),
        ["常规", "剪贴板", "搜索", "截图"]
    );
    assert_eq!(
        pages.iter().map(|page| page.index()).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
}
