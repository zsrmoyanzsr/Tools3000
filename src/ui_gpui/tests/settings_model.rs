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
    assert_eq!(clipboard.hotkey, "Win+V");
    assert!(clipboard.enabled && clipboard.capture_images && clipboard.capture_files);
    assert!(clipboard.auto_paste && clipboard.single_click_paste);
    assert!(clipboard.hide_on_paste && clipboard.hide_on_blur);
    assert_eq!((clipboard.max_items, clipboard.max_days), (100, 30));
    assert_eq!(
        (clipboard.window_width_dip, clipboard.window_height_dip),
        (440, 560)
    );
    assert_eq!(clipboard.max_image_mb, 16);
    assert!(!clipboard.plain_text_by_default);
    assert!(!clipboard.hide_pinned_in_other_categories);
    assert!(clipboard.keep_open_after_drag);
    assert_eq!(
        clipboard.window_position_mode,
        WindowPositionMode::FollowMouse
    );
    assert_eq!(clipboard.excluded_apps, "");
    assert_eq!(clipboard.paste_queue_paste_hotkey, "Alt+Q");
    assert_eq!(clipboard.paste_queue_record_hotkey, "Alt+Shift+Q");
    assert_eq!(clipboard.paste_queue_auto_fill_hotkey, "");
    assert!(!clipboard.paste_queue_hijack_ctrl_v);
    assert!(clipboard.paste_queue_show_overlay);
    assert_eq!(clipboard.paste_queue_tab_delay_ms, 65);
    assert_eq!(clipboard.pin_paste_hotkey, "F3");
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
            paste_queue_paste: "Alt+Q".into(),
            paste_queue_record: "Alt+Shift+Q".into(),
            paste_queue_auto_fill: "".into(),
            pin_paste: "F3".into(),
            toggle_spotlight: "Double+Alt".into(),
        }
    );
    assert_eq!(
        SpotlightSettings::default(),
        SpotlightSettings {
            enabled: true,
            trigger_hotkey: "Double+Alt".into(),
        }
    );
    assert_eq!(hotkey_spec("Toggle Search").unwrap().default, "Alt+Space");
    assert_eq!(
        hotkey_spec("Toggle Search Double Ctrl").unwrap().default,
        "Double+Ctrl"
    );
    assert_eq!(
        hotkey_spec("Toggle Spotlight").unwrap().default,
        "Double+Alt"
    );
    assert!(DialogEnhancerSettings::default().enabled);
    assert!(!DialogEnhancerSettings::default().direct_type_in_explorer);
    assert_eq!(Appearance::default().theme, ThemeMode::Dark);
    assert_eq!(Appearance::default().accent, Accent::Blue);
    assert_eq!(Appearance::default().density, Density::Comfortable);
    assert_eq!(AboutSettings::default().update_channel, "local");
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
    assert_eq!(pages.len(), 7);
    assert_eq!(
        pages.iter().map(|page| page.label()).collect::<Vec<_>>(),
        ["常规", "剪贴板", "搜索", "截图", "外观", "快捷键", "关于"]
    );
    assert_eq!(
        pages.iter().map(|page| page.index()).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6]
    );
}

#[test]
fn v2_settings_sections_default_when_missing_from_legacy_payloads() {
    let (state, errors) = SettingsState::from_json_validated(
        r#"{"general":{"logLevel":"debug"},"clipboard":{"enabled":false}}"#,
    )
    .unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!state.clipboard.enabled);
    assert_eq!(state.clipboard.max_image_mb, 16);
    assert_eq!(state.clipboard.paste_queue_tab_delay_ms, 65);
    assert_eq!(
        state.clipboard.window_position_mode,
        WindowPositionMode::FollowMouse
    );
    assert_eq!(state.hotkeys.toggle_spotlight, "Double+Alt");
    assert_eq!(state.hotkeys.toggle_search, "Alt+Space");
    assert_eq!(state.spotlight, SpotlightSettings::default());
    assert_eq!(state.dialog_enhancer, DialogEnhancerSettings::default());
    assert_eq!(state.appearance, Appearance::default());
    assert_eq!(state.about, AboutSettings::default());
    assert!(state.plugin_list.is_empty());
    // Round-trip through serde also fills defaults for the new fields.
    let decoded: SettingsState = serde_json::from_str(r#"{"clipboard":{}}"#).unwrap();
    assert_eq!(decoded.clipboard, ClipboardSettings::default());
}

#[test]
fn appearance_and_v2_sections_parse_and_validate() {
    let payload = json!({
        "clipboard": {
            "plainTextByDefault": true,
            "hidePinnedInOtherCategories": true,
            "keepOpenAfterDrag": false,
            "maxImageMb": 9999,
            "windowPositionMode": "fixed",
            "excludedApps": "KeePass.exe, keepass.exe\nBitwarden.exe",
            "pasteQueueHijackCtrlV": true,
            "pasteQueueShowOverlay": false,
            "pasteQueueTabDelayMs": 99999,
            "pinPasteHotkey": "F4"
        },
        "hotkeys": {
            "pasteQueuePaste": "Ctrl+Alt+Q",
            "pasteQueueRecord": "Ctrl+Alt+R",
            "pasteQueueAutoFill": "Ctrl+Alt+T",
            "pinPaste": "F4",
            "toggleSpotlight": "Ctrl+Shift+Space"
        },
        "spotlight": {"enabled": false, "triggerHotkey": "Ctrl+Shift+Space"},
        "dialogEnhancer": {
            "enabled": false, "quickSwitch": false, "autoSwitch": false,
            "perAppMemory": false, "ribbonEnabled": false,
            "inlineSearchEnabled": false, "directTypeInDialog": false,
            "directTypeInExplorer": true,
            "quickJumpHotkey": "Alt+G", "inlineSearchHotkey": "Alt+F"
        },
        "appearance": {"theme": "light", "accent": "rose", "density": "compact"},
        "about": {
            "version": "3.0.0", "updateChannel": "local",
            "configPath": "C:/config.json", "logDir": "C:/logs", "deployDir": "C:/app"
        }
    });
    let (state, errors) = SettingsState::from_json_validated(&payload.to_string()).unwrap();
    assert!(state.clipboard.plain_text_by_default);
    assert!(state.clipboard.hide_pinned_in_other_categories);
    assert!(!state.clipboard.keep_open_after_drag);
    assert_eq!(state.clipboard.max_image_mb, MAX_CLIPBOARD_MAX_IMAGE_MB);
    assert_eq!(
        state.clipboard.paste_queue_tab_delay_ms,
        MAX_PASTE_QUEUE_TAB_DELAY_MS
    );
    assert_eq!(
        state.clipboard.window_position_mode,
        WindowPositionMode::Fixed
    );
    assert_eq!(
        normalize_excluded_apps(&state.clipboard.excluded_apps),
        vec!["KeePass.exe", "Bitwarden.exe"]
    );
    assert!(state.clipboard.paste_queue_hijack_ctrl_v);
    assert!(!state.clipboard.paste_queue_show_overlay);
    assert_eq!(state.hotkeys.paste_queue_paste, "Ctrl+Alt+Q");
    assert_eq!(state.hotkeys.paste_queue_auto_fill, "Ctrl+Alt+T");
    assert_eq!(state.hotkeys.toggle_spotlight, "Ctrl+Shift+Space");
    assert!(!state.spotlight.enabled);
    assert_eq!(state.spotlight.trigger_hotkey, "Ctrl+Shift+Space");
    assert!(!state.dialog_enhancer.enabled);
    assert!(state.dialog_enhancer.direct_type_in_explorer);
    assert_eq!(state.dialog_enhancer.quick_jump_hotkey, "Alt+G");
    assert_eq!(state.appearance.theme, ThemeMode::Light);
    assert_eq!(state.appearance.accent, Accent::Rose);
    assert_eq!(state.appearance.density, Density::Compact);
    assert_eq!(state.about.version, "3.0.0");
    assert_eq!(state.about.config_path, "C:/config.json");
    assert!(!errors.is_empty());
    assert!(errors.iter().any(|error| error.field == "maxImageMb"));
    assert!(errors
        .iter()
        .any(|error| error.field == "pasteQueueTabDelayMs"));

    let encoded = serde_json::to_value(&state.appearance).unwrap();
    assert_eq!(
        encoded,
        json!({"theme": "light", "accent": "rose", "density": "compact"})
    );
    assert_eq!(
        serde_json::to_value(WindowPositionMode::RememberLast).unwrap(),
        json!("remember_last")
    );
    // Invalid enum values fall back and report a validation error.
    let (state, errors) = SettingsState::from_json_validated(
        r#"{"appearance":{"theme":"bogus","accent":"nope","density":7}}"#,
    )
    .unwrap();
    assert_eq!(state.appearance, Appearance::default());
    assert_eq!(errors.len(), 3);
    for value in ["dark", "light", "system"] {
        assert!(value.parse::<ThemeMode>().is_ok());
    }
    for value in ["blue", "violet", "emerald", "amber", "rose"] {
        assert!(value.parse::<Accent>().is_ok());
    }
    assert!("compact".parse::<Density>().is_ok());
    assert_eq!(
        "follow_mouse".parse::<WindowPositionMode>().unwrap(),
        WindowPositionMode::FollowMouse
    );
}

#[test]
fn plugin_list_filters_to_allowed_ids_and_dropped_toggles_are_rejected() {
    let payload = json!({
        "pluginList": [
            {"id": "gesture", "name": "Gesture", "enabled": false, "active": false, "editable": true},
            {"id": "keycast", "name": "Keycast", "enabled": false, "active": false, "editable": true},
            {"id": "spotlight", "name": "Spotlight", "enabled": true, "active": true, "editable": true, "state": "running"},
            {"id": "capture", "name": "Capture", "enabled": true, "active": true, "editable": true, "restartRequired": false},
            {"id": "quick_look", "name": "QuickLook", "enabled": false, "active": false, "editable": true},
            {"id": "feedback", "name": "Feedback", "enabled": false, "active": false, "editable": true}
        ]
    });
    let (state, errors) = SettingsState::from_json_validated(&payload.to_string()).unwrap();
    assert!(errors.is_empty());
    let ids: Vec<&str> = state.plugin_list.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["capture", "spotlight"]);
    assert!(state.plugin_list.iter().all(|plugin| plugin.is_allowed()));
    for dropped in [
        "gesture",
        "hotcorner",
        "keycast",
        "quick_look",
        "text_expander",
        "keyboard_remapper",
        "window_manager",
        "file_locksmith",
        "picasa_viewer",
        "remote",
        "remote_boost",
        "feedback",
    ] {
        assert!(!is_allowed_plugin_id(dropped));
        let error = build_plugin_set_enabled(dropped, true).unwrap_err();
        assert!(error.to_string().contains("not exposed"), "{error}");
    }
    let call = build_plugin_set_enabled("spotlight", false).unwrap();
    assert_eq!(call.method, "plugins.setEnabled");
    assert!(call.direct);
    assert_eq!(call.params, json!({"id": "spotlight", "enabled": false}));
}

#[test]
fn appearance_patch_is_direct_and_only_contains_changed_fields() {
    let before = SettingsState::default();
    let mut after = before.clone();
    after.appearance.theme = ThemeMode::Light;
    after.appearance.accent = Accent::Emerald;
    let calls = build_page_patch(SettingsPage::Appearance, &before, &after);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "appearance.update");
    assert!(calls[0].direct);
    assert_eq!(
        calls[0].params,
        json!({"theme": "light", "accent": "emerald"})
    );
    assert!(build_appearance_update(&after.appearance, &after.appearance).is_empty());
    let parsed = parse_appearance_response(&json!({
        "success": true,
        "appearance": {"theme": "system", "accent": "amber", "density": "compact"}
    }))
    .unwrap();
    assert_eq!(parsed.theme, ThemeMode::System);
    assert_eq!(parsed.accent, Accent::Amber);
    assert_eq!(parsed.density, Density::Compact);
    assert!(parse_appearance_response(&json!({"success": true})).is_none());
}

#[test]
fn dialog_spotlight_and_clipboard_patches_use_contract_methods() {
    let before = SettingsState::default();
    let mut after = before.clone();
    after.dialog_enhancer.direct_type_in_explorer = true;
    after.dialog_enhancer.ribbon_enabled = false;
    let dialog = build_page_patch(SettingsPage::General, &before, &after);
    assert_eq!(dialog.len(), 1);
    assert_eq!(dialog[0].method, "dialog.updateConfig");
    assert!(dialog[0].direct);
    assert_eq!(
        dialog[0].params,
        json!({"ribbonEnabled": false, "directTypeInExplorer": true})
    );
    assert_eq!(dialog[0].params.as_object().unwrap().len(), 2);

    let mut after = before.clone();
    after.spotlight.enabled = false;
    let spotlight = build_page_patch(SettingsPage::Search, &before, &after);
    assert_eq!(spotlight.len(), 1);
    assert_eq!(spotlight[0].method, "spotlight.updateSettings");
    assert_eq!(spotlight[0].params, json!({"enabled": false}));

    let mut after = before.clone();
    after.clipboard.plain_text_by_default = true;
    after.clipboard.window_position_mode = WindowPositionMode::RememberLast;
    after.clipboard.keep_open_after_drag = false;
    after.clipboard.max_image_mb = 32;
    after.clipboard.paste_queue_hijack_ctrl_v = true;
    after.clipboard.paste_queue_show_overlay = false;
    after.clipboard.paste_queue_tab_delay_ms = 90;
    after.clipboard.excluded_apps = "KeePass.exe, keepass.exe\nBitwarden.exe".into();
    let calls = build_clipboard_patch(&before.clipboard, &after.clipboard);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "clipboard.updateSettings");
    assert!(!calls[0].direct);
    assert_field(&calls[0], "plainTextByDefault", &true);
    assert_field(&calls[0], "windowPositionMode", &"remember_last");
    assert_field(&calls[0], "keepOpenAfterDrag", &false);
    assert_field(&calls[0], "maxImageMb", &32);
    assert_field(&calls[0], "pasteQueueHijackCtrlV", &true);
    assert_field(&calls[0], "pasteQueueShowOverlay", &false);
    assert_field(&calls[0], "pasteQueueTabDelayMs", &90);
    assert_eq!(
        calls[0].params["excludedApps"],
        json!("KeePass.exe\nBitwarden.exe")
    );
    assert!(calls[0].params.get("excluded_apps").is_none());
}

#[test]
fn hotkey_list_filters_and_orders_supported_names() {
    let response = json!([
        {"name": "WindowKit: Open Workspace Hub", "shortcut": "Ctrl+W", "registered": true, "armed": true},
        {"name": "Toggle Spotlight", "shortcut": "Double+Alt", "registered": true, "armed": true, "conflict": false, "conflictType": "none", "conflictWith": ""},
        {"name": "Screenshot", "shortcut": "Shift+Win+S", "registered": false, "armed": false, "conflict": true, "conflictType": "external", "conflictWith": "被占用"},
        {"name": "Toggle Search", "shortcut": "Double+Ctrl", "registered": true, "armed": true},
        {"name": "Pause Gestures", "shortcut": "", "registered": false, "armed": false},
        {"name": "Dialog Quick Jump", "shortcut": "Ctrl+G", "registered": true, "armed": true}
    ]);
    let entries = parse_hotkey_entries(&response).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Toggle Search",
            "Screenshot",
            "Toggle Spotlight",
            "Dialog Quick Jump"
        ]
    );
    assert_eq!(entries[1].conflict_type, "external");
    assert_eq!(entries[1].conflict_with, "被占用");
    assert!(
        parse_hotkey_entries(&json!({"hotkeys": response}))
            .unwrap()
            .len()
            == 4
    );
    assert!(parse_hotkey_entries(&json!("nope")).is_err());
    assert_eq!(SUPPORTED_HOTKEYS.len(), 11);
    let check = parse_hotkey_check(&json!({
        "conflict": true, "conflictType": "invalid", "conflictWith": "无效的快捷键格式"
    }))
    .unwrap();
    assert!(check.conflict);
    assert_eq!(check.conflict_type, "invalid");
    assert!(parse_hotkey_check(&json!({"success": false, "error": "denied"})).is_err());
    let call = build_hotkey_rebind("Pin Paste", "F4").unwrap();
    assert_eq!(call.method, "hotkey.rebind");
    assert!(call.direct);
    assert_eq!(call.params, json!({"name": "Pin Paste", "hotkey": "F4"}));
    assert!(build_hotkey_rebind("", "F4").is_err());
}

#[test]
fn backup_list_parses_sorts_and_rejects_unsafe_restore_names() {
    let backups = parse_backup_list(&json!({
        "success": true,
        "backups": [
            {"name": "older.json", "sizeBytes": 128, "modifiedUnix": 1700000000},
            {"name": "newer.json", "sizeBytes": 256, "modifiedUnix": 1700001000},
            {"name": "", "sizeBytes": 1, "modifiedUnix": 1},
            "junk"
        ]
    }))
    .unwrap();
    assert_eq!(
        backups.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["newer.json", "older.json"]
    );
    assert_eq!(backups[0].size_bytes, 256);
    assert!(parse_backup_list(&json!({"success": false, "error": "denied"})).is_err());
    assert!(parse_backup_list(&json!({"success": true})).is_err());
    let call = build_restore_backup("backup-2026.json").unwrap();
    assert_eq!(call.method, "config.restoreBackup");
    assert!(call.direct);
    assert_eq!(call.params, json!({"name": "backup-2026.json"}));
    for unsafe_name in [
        "",
        "..",
        "../x.json",
        "a/b.json",
        "a\\b.json",
        "C:x.json",
        " x.json",
    ] {
        assert!(
            build_restore_backup(unsafe_name).is_err(),
            "{unsafe_name:?}"
        );
    }
    assert_eq!(build_open_config_dir().method, "app.openConfigDir");
    assert_eq!(build_open_log_dir().method, "app.openLogDir");
    assert_eq!(build_check_update().method, "app.checkUpdate");
    assert_eq!(build_list_backups().method, "config.listBackups");
    assert_eq!(build_create_backup().method, "config.createBackup");
    assert_eq!(build_check_update().params, json!({}));
}

#[test]
fn update_check_and_excluded_app_helpers_are_robust() {
    let result = parse_update_check_result(&json!({
        "success": true, "status": "available", "message": "", "version": "3.1.0"
    }))
    .unwrap();
    assert!(result.message.contains("3.1.0"));
    let failed = parse_update_check_result(&json!({"success": false, "error": "offline"}));
    assert!(failed.is_err());
    let checking = parse_update_check_result(&json!({
        "success": true, "status": "checking", "message": "正在检查"
    }))
    .unwrap();
    assert_eq!(checking.message, "正在检查");
    assert_eq!(
        normalize_excluded_apps(" A.exe,, B.exe\n a.exe ; C.exe "),
        ["A.exe", "B.exe", "C.exe"]
    );
    assert_eq!(normalize_excluded_apps_text("A.exe, B.exe"), "A.exe\nB.exe");
    assert!(normalize_excluded_apps(" , \n ").is_empty());
}
