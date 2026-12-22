use std::ops::Range;

use gpui::{
    anchored, deferred, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
    rgb, rgba, Anchor, AnchoredPositionMode, AnimationExt, AnyElement, AppContext, Context,
    FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use serde_json::json;
use serde_json::Value;

use super::input::{HotkeyInput, InputField};
use crate::bridge::Bridge;
use crate::settings_model::{
    build_hotkey_patch, build_page_patch, clamp_value, validate_hotkeys, HotkeySettings, Language,
    LogLevel, SearchCategory, SettingsPage, SettingsState, TrayLeftClickAction,
    MAX_CLIPBOARD_MAX_DAYS, MAX_CLIPBOARD_MAX_ITEMS, MAX_CLIPBOARD_WINDOW_HEIGHT,
    MAX_CLIPBOARD_WINDOW_WIDTH, MIN_CLIPBOARD_MAX_DAYS, MIN_CLIPBOARD_MAX_ITEMS,
    MIN_CLIPBOARD_WINDOW_HEIGHT, MIN_CLIPBOARD_WINDOW_WIDTH,
};
use crate::theme::{colors, layout, typography};
use crate::ui_kit;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FocusKey {
    Page(SettingsPage),
    Quit,
    Retry,
    Control(SettingsPage, usize),
    ResetHotkey(SettingsPage),
    ChoicePopup(SettingsPage, usize),
}

pub(super) const INPUT_PADDING: f32 = 12.0;
pub(super) const HOTKEY_TEXT_INSET: f32 = 36.0;
const SCROLL_STEP: f32 = 56.0;
const CONTENT_PADDING: f32 = layout::SPACE_XL;
const PAGE_HEADER_HEIGHT: f32 =
    typography::SETTINGS_TITLE_LINE + typography::SETTINGS_SUBTITLE_LINE + layout::SPACE_XS;
const PAGE_FOOTER_HEIGHT: f32 = typography::SETTINGS_CAPTION_LINE;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChoicePopupState {
    control: (SettingsPage, usize),
    active: usize,
}

#[derive(Clone, Copy)]
struct PageSectionSpec {
    title: &'static str,
    rows: usize,
}

pub(super) struct SettingsView {
    pub(super) bridge: Bridge,
    page: SettingsPage,
    before: Option<SettingsState>,
    pub(super) draft: SettingsState,
    error: Option<String>,
    hotkey_error: Option<String>,
    loading: bool,
    saving: bool,
    load_generation: u64,
    placement_pending: bool,
    hwnd: Option<isize>,
    focus: FocusHandle,
    hotkey_focus: FocusHandle,
    focus_handles: Vec<(FocusKey, FocusHandle)>,
    pub(super) field: Option<InputField>,
    text: String,
    pub(super) selection: Range<usize>,
    pub(super) marked: Option<Range<usize>>,
    input_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    input_layout: Option<gpui::ShapedLine>,
    pub(super) input_scroll: f32,
    appearance: Option<String>,
    page_scroll: f32,
    scroll_drag: Option<f32>,
    choice_popup: Option<ChoicePopupState>,
    show_generation: u64,
    page_generation: u64,
}

impl SettingsView {
    pub(super) fn new(page: SettingsPage, bridge: Bridge, cx: &mut Context<Self>) -> Self {
        let draft = SettingsState::default();
        let text = hotkey_for_page(page, &draft.hotkeys).to_owned();
        Self {
            bridge,
            page,
            before: None,
            draft,
            error: None,
            hotkey_error: None,
            loading: true,
            saving: false,
            load_generation: 0,
            placement_pending: true,
            hwnd: None,
            focus: cx.focus_handle(),
            hotkey_focus: cx.focus_handle().tab_index(90).tab_stop(true),
            focus_handles: Vec::new(),
            field: None,
            text,
            selection: 0..0,
            marked: None,
            input_bounds: None,
            input_layout: None,
            input_scroll: 0.0,
            appearance: None,
            page_scroll: 0.0,
            scroll_drag: None,
            choice_popup: None,
            show_generation: 0,
            page_generation: 0,
        }
    }

    fn focus_handle(&mut self, key: FocusKey, cx: &mut Context<Self>) -> FocusHandle {
        if let Some((_, handle)) = self
            .focus_handles
            .iter()
            .find(|(candidate, _)| *candidate == key)
        {
            return handle.clone();
        }
        let tab_index = match key {
            FocusKey::Page(page) => 1 + page.index() as isize,
            FocusKey::Quit => 10,
            FocusKey::Retry => 11,
            FocusKey::Control(page, index) => 20 + page.index() as isize * 100 + index as isize,
            FocusKey::ResetHotkey(page) => 190 + page.index() as isize,
            FocusKey::ChoicePopup(page, index) => {
                300 + page.index() as isize * 100 + index as isize
            }
        };
        let handle = cx.focus_handle().tab_index(tab_index).tab_stop(true);
        self.focus_handles.push((key, handle.clone()));
        handle
    }

    pub(super) fn navigate_to(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.page != page {
            self.commit_hotkey(cx);
            self.field = None;
            self.page = page;
            self.page_generation = self.page_generation.wrapping_add(1);
            self.text = hotkey_for_page(page, &self.draft.hotkeys).to_owned();
            self.selection = 0..0;
            self.marked = None;
            self.input_scroll = 0.0;
            self.hotkey_error = None;
            self.page_scroll = 0.0;
            self.scroll_drag = None;
            self.choice_popup = None;
        }
    }

    pub(super) fn mark_shown(&mut self) {
        self.show_generation = self.show_generation.wrapping_add(1);
    }

    pub(super) fn set_hwnd(&mut self, hwnd: Option<isize>) {
        self.hwnd = hwnd;
    }

    pub(super) fn set_appearance(&mut self, appearance: Option<&Value>) {
        self.appearance = appearance.and_then(Value::as_str).map(str::to_owned);
    }

    pub(super) fn load(&mut self, bridge: &Bridge, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self.loading = true;
        self.error = None;
        self.hotkey_error = None;
        self.choice_popup = None;
        let Ok((_, receiver)) = bridge.request("settings.get", json!({})) else {
            self.loading = false;
            self.error = Some("无法请求设置：宿主未连接".to_owned());
            if self.placement_pending {
                self.placement_pending = false;
                crate::window_shell::apply_hwnd_geometry(self.hwnd, None);
                let bridge = bridge.clone();
                cx.spawn(async move |_, cx| {
                    if crate::settings::is_visible() {
                        crate::settings::show_loaded_window(&bridge, cx);
                    }
                })
                .detach();
            }
            cx.notify();
            return;
        };
        let bridge = bridge.clone();
        cx.spawn(async move |view, cx| {
            let result = async {
                let response = receiver
                    .recv()
                    .await
                    .map_err(|_| "设置请求已中断".to_owned())?;
                parse_settings_response_with_status(response.status, &response.body)
            }
            .await;
            let mut show_first_frame = false;
            let _ = view.update(cx, |view, view_cx| {
                if generation != view.load_generation {
                    return;
                }
                view.loading = false;
                match result {
                    Ok((state, warnings)) => {
                        if view.placement_pending {
                            view.placement_pending = false;
                            crate::window_shell::apply_hwnd_geometry(
                                view.hwnd,
                                state.window_geometry,
                            );
                            show_first_frame = true;
                        }
                        view.before = Some(state.clone());
                        view.draft = state;
                        view.text = hotkey_for_page(view.page, &view.draft.hotkeys).to_owned();
                        view.selection = 0..0;
                        view.input_scroll = 0.0;
                        let hotkey_key = hotkey_field_key(view.page);
                        let (hotkey_warnings, other_warnings): (Vec<_>, Vec<_>) =
                            warnings.into_iter().partition(|warning| {
                                hotkey_key.is_some_and(|key| warning.contains(key))
                            });
                        view.hotkey_error = validation_message(hotkey_warnings);
                        view.error = validation_message(other_warnings);
                    }
                    Err(error) => {
                        if view.placement_pending {
                            view.placement_pending = false;
                            crate::window_shell::apply_hwnd_geometry(view.hwnd, None);
                            show_first_frame = true;
                        }
                        view.error = Some(error);
                    }
                }
                view_cx.notify();
            });
            if show_first_frame && crate::settings::is_visible() {
                crate::settings::show_loaded_window(&bridge, cx);
            }
            let _ = bridge;
        })
        .detach();
    }

    fn change(&mut self, edit: impl FnOnce(&mut SettingsState), cx: &mut Context<Self>) {
        if self.before.is_none() || self.saving {
            return;
        }
        // Apply the clicked edit before committing hotkey text so both changes
        // share one page patch and one save request batch.
        edit(&mut self.draft);
        self.commit_hotkey(cx);
        if !self.saving {
            self.save(cx);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(before) = &self.before else { return };
        let calls = build_page_patch(self.page, before, &self.draft);
        if calls.is_empty() {
            return;
        }
        self.saving = true;
        self.error = None;
        self.hotkey_error = None;
        let bridge = self.bridge.clone();
        let page = self.page;
        let generation = self.load_generation;
        cx.spawn(async move |view, cx| {
            let result = async {
                for call in calls {
                    let hotkey_call = call.method == "hotkey.rebind";
                    let (_, receiver) = bridge
                        .request(
                            "settings.update",
                            json!({"method": call.method, "params": call.params}),
                        )
                        .map_err(|_| {
                            if hotkey_call {
                                SaveFailure::from_response(
                                    true,
                                    &json!({}),
                                    "无法保存设置：宿主未连接".to_owned(),
                                )
                            } else {
                                SaveFailure::general("无法保存设置：宿主未连接".to_owned())
                            }
                        })?;
                    let response = receiver.recv().await.map_err(|_| {
                        if hotkey_call {
                            SaveFailure::from_response(
                                true,
                                &json!({}),
                                "保存设置时连接中断".to_owned(),
                            )
                        } else {
                            SaveFailure::general("保存设置时连接中断".to_owned())
                        }
                    })?;
                    check_patch_response(response.status, &response.body).map_err(|error| {
                        SaveFailure::from_response(hotkey_call, &response.body, error)
                    })?;
                }
                Ok::<_, SaveFailure>(())
            }
            .await;
            let (result, refreshed) = match result {
                Ok(()) => (Ok(()), None),
                Err(error) => {
                    let refreshed = async {
                        let (_, receiver) = bridge
                            .request("settings.get", json!({}))
                            .map_err(|_| "宿主未连接".to_owned())?;
                        let response = receiver
                            .recv()
                            .await
                            .map_err(|_| "设置请求已中断".to_owned())?;
                        parse_settings_response_with_status(response.status, &response.body)
                    }
                    .await;
                    (Err(error), Some(refreshed))
                }
            };
            let _ = view.update(cx, |view, cx| {
                view.saving = false;
                if generation != view.load_generation {
                    cx.notify();
                    return;
                }
                let outcome =
                    complete_save(page, &mut view.before, &mut view.draft, result, refreshed);
                if outcome.draft_replaced {
                    view.text = hotkey_for_page(view.page, &view.draft.hotkeys).to_owned();
                    view.selection = 0..0;
                }
                view.error = outcome.error;
                view.hotkey_error = if view.page == page {
                    outcome.hotkey_error
                } else {
                    None
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn commit_hotkey(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.field else { return };
        if self.before.is_none() || self.saving {
            self.field = None;
            return;
        }
        let trimmed = self.text.trim().to_owned();
        let mut hotkeys = self.draft.hotkeys.clone();
        self.field = None;
        self.text = trimmed;
        match field {
            InputField::Hotkey(SettingsPage::Clipboard) => {
                hotkeys.toggle_clipboard = self.text.clone()
            }
            InputField::Hotkey(SettingsPage::Search) => hotkeys.toggle_search = self.text.clone(),
            InputField::Hotkey(SettingsPage::Capture) => hotkeys.screenshot = self.text.clone(),
            InputField::Hotkey(SettingsPage::General) => return,
        }
        let errors = validate_hotkeys(&mut hotkeys);
        self.text = hotkey_for_page(self.page, &hotkeys).to_owned();
        let validation_error =
            validation_message(errors.into_iter().map(|error| error.to_string()).collect());
        if let Some(error) = &validation_error {
            self.hotkey_error = Some(error.clone());
        }
        if hotkeys == self.draft.hotkeys {
            return;
        }
        self.draft.hotkeys = hotkeys;
        let calls = build_hotkey_patch(
            self.page,
            &self.before.as_ref().unwrap().hotkeys,
            &self.draft.hotkeys,
        );
        if !calls.is_empty() {
            self.save(cx);
            // save() clears stale request errors; keep the validation message
            // that explains why the submitted hotkey was corrected.
            self.hotkey_error = validation_error;
        }
    }

    fn restore_default_hotkey(&mut self, cx: &mut Context<Self>) {
        if self.before.is_none() || self.saving {
            return;
        }
        let defaults = HotkeySettings::default();
        let default = match self.page {
            SettingsPage::Clipboard => &defaults.toggle_clipboard,
            SettingsPage::Search => &defaults.toggle_search,
            SettingsPage::Capture => &defaults.screenshot,
            SettingsPage::General => return,
        };
        let mut hotkeys = self.draft.hotkeys.clone();
        match self.page {
            SettingsPage::Clipboard => hotkeys.toggle_clipboard = default.clone(),
            SettingsPage::Search => hotkeys.toggle_search = default.clone(),
            SettingsPage::Capture => hotkeys.screenshot = default.clone(),
            SettingsPage::General => unreachable!(),
        }
        self.draft.hotkeys = hotkeys;
        self.text = default.clone();
        self.selection = 0..0;
        self.input_scroll = 0.0;
        self.hotkey_error = None;
        self.save(cx);
    }

    pub(super) fn begin_edit(
        &mut self,
        field: InputField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.before.is_none() {
            return;
        }
        if self.field != Some(field) {
            self.commit_hotkey(cx);
            self.field = Some(field);
            self.text = hotkey_for_page(self.page, &self.draft.hotkeys).to_owned();
            self.selection = 0..self.text.encode_utf16().count();
            self.marked = None;
        }
        window.focus(&self.hotkey_focus, cx);
        cx.notify();
    }

    pub(super) fn set_input_layout(
        &mut self,
        bounds: gpui::Bounds<gpui::Pixels>,
        line: gpui::ShapedLine,
        caret_x: gpui::Pixels,
    ) {
        self.input_bounds = Some(bounds);
        self.input_scroll =
            scrolled_offset(self.input_scroll, caret_x, bounds.size.width, line.width());
        self.input_layout = Some(line);
    }

    pub(super) fn scroll_input(&mut self, delta: gpui::Pixels, cx: &mut Context<Self>) {
        let Some(line) = &self.input_layout else {
            return;
        };
        let Some(bounds) = self.input_bounds else {
            return;
        };
        self.input_scroll = (self.input_scroll + f32::from(delta))
            .clamp(0.0, f32::from(line.width() - bounds.size.width).max(0.0));
        cx.notify();
    }

    pub(super) fn set_input_selection(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = range;
        window.notify_text_selection_changed(&self.hotkey_focus);
        cx.notify();
    }

    fn quit(&mut self, cx: &mut Context<Self>) {
        self.commit_hotkey(cx);
        let _ = self.bridge.emit_event("app.quit", json!({}));
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.before.is_none() || self.saving || self.loading;
        let content_height = if self.loading || self.before.is_none() {
            240.0
        } else {
            page_content_height(self.page)
        };
        let status_banners = usize::from(self.error.is_some())
            + usize::from(self.hotkey_error.is_some())
            + usize::from(self.saving);
        let viewport_height = estimated_page_viewport_height(
            f32::from(window.viewport_size().height),
            status_banners,
        );
        self.page_scroll = clamped_page_scroll(self.page_scroll, content_height, viewport_height);
        let scroll_geometry = ui_kit::vertical_scrollbar(
            viewport_height,
            viewport_height,
            content_height,
            self.page_scroll,
        );
        let mut sidebar = div()
            .w(px(layout::SETTINGS_SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex_col()
            .p_3()
            .gap_1()
            .bg(rgb(colors::SIDEBAR.to_rgb_u32()))
            .border_r_1()
            .border_color(rgb(colors::HAIRLINE.to_rgb_u32()));
        sidebar = sidebar.child(
            div()
                .h(px(68.))
                .px_2()
                .flex_col()
                .justify_center()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(20.))
                        .line_height(px(24.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(colors::TEXT.to_rgb_u32()))
                        .child("Tools3000"),
                )
                .child(
                    div()
                        .text_size(px(typography::SETTINGS_CAPTION_SIZE))
                        .line_height(px(typography::SETTINGS_CAPTION_LINE))
                        .text_color(rgb(colors::MUTED.to_rgb_u32()))
                        .child("设置"),
                ),
        );
        for page in SettingsPage::ALL {
            let selected = page == self.page;
            let focus = self.focus_handle(FocusKey::Page(page), cx);
            let foreground = if selected {
                colors::ACCENT_TEXT
            } else {
                colors::MUTED
            };
            sidebar = sidebar.child(
                div()
                    .id(("settings-page", page.index()))
                    .relative()
                    .h(px(44.))
                    .mx_1()
                    .px_3()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(0x0000_0000))
                    .cursor_pointer()
                    .text_size(px(typography::SETTINGS_NAV_SIZE))
                    .line_height(px(typography::SETTINGS_NAV_LINE))
                    .track_focus(&focus)
                    .tab_stop(true)
                    .focus(|style| {
                        style
                            .border_1()
                            .border_color(rgb(colors::ACCENT.to_rgb_u32()))
                    })
                    .bg(rgb(if selected {
                        colors::ACCENT_SOFT.to_rgb_u32()
                    } else {
                        colors::SIDEBAR.to_rgb_u32()
                    }))
                    .text_color(rgb(foreground.to_rgb_u32()))
                    .when(!selected, |this| {
                        this.hover(|style| style.bg(rgb(colors::HOVER.to_rgb_u32())))
                    })
                    .when(selected, |this| {
                        this.child(ui_kit::animate_selection_bar(
                            ui_kit::generated_id("settings-nav-bar", page.index() as u64, 0),
                            10.0,
                            8.0,
                            div()
                                .absolute()
                                .left(px(-1.))
                                .top(px(10.))
                                .w(px(3.))
                                .h(px(24.))
                                .rounded_r(px(2.))
                                .bg(rgb(colors::ACCENT.to_rgb_u32())),
                        ))
                    })
                    .child(ui_kit::icon(
                        page_icon(page),
                        16.,
                        rgb(foreground.to_rgb_u32()),
                    ))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        window.focus(&focus, cx);
                        view.navigate_to(page, cx);
                    }))
                    .on_key_down(cx.listener(
                        move |view, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                window.prevent_default();
                                cx.stop_propagation();
                                view.navigate_to(page, cx);
                            }
                        },
                    ))
                    .child(page.label()),
            );
        }
        sidebar = sidebar.child(div().flex_1());
        let quit_focus = self.focus_handle(FocusKey::Quit, cx);
        sidebar = sidebar.child(
            div()
                .id("settings-quit")
                .h(px(44.))
                .px_3()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(10.))
                .border_1()
                .border_color(rgba(0x0000_0000))
                .cursor_pointer()
                .text_size(px(typography::SETTINGS_NAV_SIZE))
                .line_height(px(typography::SETTINGS_NAV_LINE))
                .text_color(rgb(colors::DANGER_TEXT.to_rgb_u32()))
                .track_focus(&quit_focus)
                .tab_stop(true)
                .focus(|style| {
                    style
                        .border_1()
                        .border_color(rgb(colors::DANGER_TEXT.to_rgb_u32()))
                })
                .hover(|style| style.bg(rgba(0xFF56_4C18)))
                .child(ui_kit::icon(
                    ui_kit::icons::POWER,
                    16.,
                    rgb(colors::DANGER_TEXT.to_rgb_u32()),
                ))
                .on_click(cx.listener(move |view, _, window, cx| {
                    window.focus(&quit_focus, cx);
                    view.quit(cx);
                }))
                .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        window.prevent_default();
                        cx.stop_propagation();
                        view.quit(cx);
                    }
                }))
                .child("退出 Tools3000"),
        );
        let page_generation = self.page_generation;
        let header = div()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(typography::SETTINGS_TITLE_SIZE))
                    .line_height(px(typography::SETTINGS_TITLE_LINE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(colors::TEXT.to_rgb_u32()))
                    .child(self.page.label()),
            )
            .child(
                div()
                    .text_size(px(typography::SETTINGS_SUBTITLE_SIZE))
                    .line_height(px(typography::SETTINGS_SUBTITLE_LINE))
                    .text_color(rgb(colors::MUTED.to_rgb_u32()))
                    .child(page_description(self.page)),
            );
        let mut content = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex_col()
            .p(px(CONTENT_PADDING))
            .gap_3()
            .child(ui_kit::animate_page_enter(
                ui_kit::generated_id("settings-page-header", page_generation, 0),
                header,
            ));
        if let Some(error) = &self.error {
            content = content.child(error_banner(error));
        }
        if let Some(error) = &self.hotkey_error {
            content = content.child(error_banner(error));
        }
        let mut page_body = div().w_full().flex_col().gap_4();
        if self.loading {
            page_body = page_body.child(loading_panel(
                "正在读取宿主设置…",
                "加载完成前不会展示可编辑的默认值。",
            ));
        } else if self.before.is_none() {
            page_body = page_body.child(load_error_panel(self, cx));
        } else {
            match self.page {
                SettingsPage::General => page_body = general_page(self, disabled, window, cx),
                SettingsPage::Clipboard => page_body = clipboard_page(self, disabled, window, cx),
                SettingsPage::Search => page_body = search_page(self, disabled, window, cx),
                SettingsPage::Capture => page_body = capture_page(self, disabled, window, cx),
            }
        }
        let translated_body = div()
            .relative()
            .w_full()
            .flex_col()
            .gap_4()
            .top(px(-self.page_scroll))
            .child(ui_kit::animate_page_enter(
                ui_kit::generated_id("settings-page-body", page_generation, 0),
                page_body,
            ));
        let mut body = div()
            .id("settings-page-viewport")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(translated_body);
        if let Some(geometry) = scroll_geometry {
            body = body.child(settings_scrollbar(
                geometry,
                viewport_height,
                self.scroll_drag.is_some(),
                content_height,
                cx,
            ));
        }
        if self.saving {
            content = content.child(saving_banner());
        }
        content = content.child(body).child(
            div()
                .w_full()
                .text_size(px(typography::SETTINGS_CAPTION_SIZE))
                .line_height(px(typography::SETTINGS_CAPTION_LINE))
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child(if self.saving {
                    "正在保存…"
                } else if self.loading {
                    "正在读取设置…"
                } else if self.before.is_none() {
                    "设置尚未加载；关闭窗口仍只会隐藏。"
                } else {
                    "修改即时保存；语言即时，开机自启下次登录，截图下次启动；关闭只隐藏。"
                }),
        );
        let (gradient_top, gradient_bottom) = crate::theme::glass_gradient();
        let root = div()
            .id("settings-root")
            .flex()
            .size_full()
            .overflow_hidden()
            .rounded(px(layout::RADIUS_LARGE))
            .border_1()
            .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
            .shadow_lg()
            .bg(linear_gradient(
                0.0,
                linear_color_stop(rgb(gradient_top.to_rgb_u32()), 0.0),
                linear_color_stop(rgb(gradient_bottom.to_rgb_u32()), 1.0),
            ))
            .font(typography::font(gpui::FontWeight::NORMAL))
            .text_color(rgb(colors::TEXT.to_rgb_u32()))
            .track_focus(&self.focus)
            .tab_stop(false)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::scroll_page))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.scroll_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                if view.field.is_some() {
                    view.commit_hotkey(cx);
                    cx.notify();
                }
                if view.choice_popup.take().is_some() {
                    cx.notify();
                }
            }))
            .child(sidebar)
            .child(content);
        ui_kit::animate_show(self.show_generation, root)
    }
}

impl SettingsView {
    fn scroll_page(
        &mut self,
        event: &gpui::ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = match event.delta {
            gpui::ScrollDelta::Pixels(delta) => delta.y,
            gpui::ScrollDelta::Lines(delta) => px(delta.y * SCROLL_STEP),
        };
        // Positive GPUI deltas mean wheel-up; page_scroll grows downward.
        let next = self.page_scroll - f32::from(delta);
        let status_banners = usize::from(self.error.is_some())
            + usize::from(self.hotkey_error.is_some())
            + usize::from(self.saving);
        let viewport_height = estimated_page_viewport_height(
            f32::from(window.viewport_size().height),
            status_banners,
        );
        let content_height = if self.loading || self.before.is_none() {
            240.0
        } else {
            page_content_height(self.page)
        };
        let clamped = clamped_page_scroll(next, content_height, viewport_height);
        if clamped != self.page_scroll {
            self.page_scroll = clamped;
            cx.notify();
        }
    }
}
impl SettingsView {
    fn on_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "tab" {
            if self.marked.is_some() {
                return;
            }
            if self.field.is_some() {
                self.commit_hotkey(cx);
            }
            cx.stop_propagation();
            window.prevent_default();
            if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.notify();
            return;
        }
        let started_edit = self.field.is_none() && self.hotkey_focus.is_focused(window);
        if started_edit {
            if let Some(field) = field_for_page(self.page) {
                self.begin_edit(field, window, cx);
            }
        }
        if started_edit && matches!(event.keystroke.key.as_str(), "enter" | "space") {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        let Some(_field) = self.field else { return };
        let keystroke = &event.keystroke;
        if should_defer_key_to_composition(self.marked.is_some(), keystroke.key.as_str()) {
            // Let the platform IME commit or cancel its composition first.
            cx.stop_propagation();
            return;
        }
        if self.marked.is_some() && !keystroke.modifiers.control {
            return;
        }
        if keystroke.key == "enter" {
            cx.stop_propagation();
            window.prevent_default();
            self.commit_hotkey(cx);
            cx.notify();
            return;
        }
        if keystroke.key == "escape" {
            cx.stop_propagation();
            window.prevent_default();
            self.field = None;
            self.text = hotkey_for_page(self.page, &self.draft.hotkeys).to_owned();
            self.selection = 0..0;
            self.marked = None;
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if matches!(keystroke.key.as_str(), "left" | "right" | "home" | "end") {
            cx.stop_propagation();
            window.prevent_default();
            let total = self.text.encode_utf16().count();
            let caret = if self.selection.is_empty() {
                self.selection.start
            } else if keystroke.modifiers.shift {
                self.selection.start
            } else {
                self.selection.end
            };
            let next = match keystroke.key.as_str() {
                "home" => 0,
                "end" => total,
                "left" => previous_utf16_index(&self.text, caret),
                _ => next_utf16_index(&self.text, caret),
            };
            if keystroke.modifiers.shift {
                self.selection = if next < self.selection.start {
                    next..self.selection.end
                } else {
                    self.selection.start..next
                };
            } else {
                self.selection = next..next;
            }
            self.marked = None;
            window.notify_text_selection_changed(&self.hotkey_focus);
            cx.notify();
            return;
        }
        if keystroke.key == "backspace" {
            cx.stop_propagation();
            window.prevent_default();
            let range = delete_range(&self.text, &self.selection, false);
            replace_utf16(&mut self.text, &range, "");
            self.selection = range.start..range.start;
            self.marked = None;
            window.notify_text_input_changed(&self.hotkey_focus);
            cx.notify();
            return;
        }
        if keystroke.key == "delete" {
            cx.stop_propagation();
            window.prevent_default();
            let range = delete_range(&self.text, &self.selection, true);
            replace_utf16(&mut self.text, &range, "");
            self.selection = range.start..range.start;
            self.marked = None;
            window.notify_text_input_changed(&self.hotkey_focus);
            cx.notify();
            return;
        }
        if keystroke.key == "a" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            self.selection = 0..self.text.encode_utf16().count();
            window.notify_text_selection_changed(&self.hotkey_focus);
            cx.notify();
            return;
        }
        if keystroke.key == "c" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            if !self.selection.is_empty() {
                let start = utf16_to_byte_for_input(&self.text, self.selection.start);
                let end = utf16_to_byte_for_input(&self.text, self.selection.end);
                if start < end {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        self.text[start..end].to_owned(),
                    ));
                }
            }
            return;
        }
        if keystroke.key == "x" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            if !self.selection.is_empty() {
                let range = delete_range(&self.text, &self.selection, false);
                let start = range.start.min(self.text.len());
                let end = range.end.min(self.text.len());
                if start < end {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        self.text[start..end].to_owned(),
                    ));
                    replace_utf16(&mut self.text, &self.selection, "");
                    self.selection = self.selection.start..self.selection.start;
                    self.marked = None;
                    window.notify_text_input_changed(&self.hotkey_focus);
                    window.notify_text_selection_changed(&self.hotkey_focus);
                    cx.notify();
                }
            }
            return;
        }
        if keystroke.key == "v" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                replace_text(&mut self.text, &self.selection, &text, &mut self.marked);
                self.selection = collapse_after_replace(&self.selection, &text);
                window.notify_text_input_changed(&self.hotkey_focus);
                cx.notify();
            }
        }
    }
}

// GPUI sends printable key events through the platform IME input handler. This
// fallback also covers headless/Windows paths that deliver `keystroke.key`
// directly instead of starting a composition.
impl gpui::EntityInputHandler for SettingsView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        text_for_utf16_range(&self.text, range, adjusted)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::UTF16Selection> {
        Some(gpui::UTF16Selection {
            range: self.selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        replace_input_text(
            &mut self.text,
            &mut self.selection,
            &mut self.marked,
            range,
            text,
        );
        window.notify_text_input_changed(&self.hotkey_focus);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        replace_composition_text(
            &mut self.text,
            &mut self.selection,
            &mut self.marked,
            range,
            text,
            selected,
        );
        window.notify_text_input_changed(&self.hotkey_focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        if range.start > range.end {
            return None;
        }
        let line = self.input_layout.clone()?;
        let start = utf16_to_byte(&self.text, range.start);
        let end = utf16_to_byte(&self.text, range.end);
        let start_x = line.x_for_index(start);
        let end_x = line.x_for_index(end);
        self.input_scroll = scrolled_range_offset(
            self.input_scroll,
            start_x,
            end_x,
            bounds.size.width,
            line.width(),
        );
        let x = bounds.left() + start_x - px(self.input_scroll);
        let width = (end_x - start_x).max(px(1.0));
        Some(gpui::Bounds {
            origin: gpui::point(x, bounds.top()),
            size: gpui::size(width, bounds.size.height),
        })
    }
    fn character_index_for_point(
        &mut self,
        point: gpui::Point<gpui::Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.input_bounds?;
        let line = self.input_layout.as_ref()?;
        if !bounds.contains(&point) {
            return None;
        }
        let local_x = point.x - bounds.left() + px(self.input_scroll);
        Some(byte_to_utf16(&self.text, line.closest_index_for_x(local_x)))
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_input_selection(range, window, cx);
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn text_input_editable_range(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        Some(0..self.text.encode_utf16().count())
    }
}

fn page_description(page: SettingsPage) -> &'static str {
    match page {
        SettingsPage::General => "调整界面语言、启动方式与托盘行为。",
        SettingsPage::Clipboard => "管理历史记录、粘贴行为与剪贴板窗口。",
        SettingsPage::Search => "配置默认分类、搜索方式与唤起热键。",
        SettingsPage::Capture => "设置截图输出、辅助功能与截图热键。",
    }
}

fn page_icon(page: SettingsPage) -> &'static str {
    match page {
        SettingsPage::General => ui_kit::icons::SETTINGS,
        SettingsPage::Clipboard => ui_kit::icons::CLIPBOARD,
        SettingsPage::Search => ui_kit::icons::SEARCH,
        SettingsPage::Capture => ui_kit::icons::CAMERA,
    }
}

fn page_sections(page: SettingsPage) -> &'static [PageSectionSpec] {
    match page {
        SettingsPage::General => &[
            PageSectionSpec {
                title: "外观与启动",
                rows: 3,
            },
            PageSectionSpec {
                title: "托盘与诊断",
                rows: 2,
            },
        ],
        SettingsPage::Clipboard => &[
            PageSectionSpec {
                title: "剪贴板行为",
                rows: 7,
            },
            PageSectionSpec {
                title: "存储限制",
                rows: 2,
            },
            PageSectionSpec {
                title: "窗口与快捷键",
                rows: 3,
            },
        ],
        SettingsPage::Search => &[
            PageSectionSpec {
                title: "搜索行为",
                rows: 3,
            },
            PageSectionSpec {
                title: "快捷键",
                rows: 1,
            },
        ],
        SettingsPage::Capture => &[
            PageSectionSpec {
                title: "截图行为",
                rows: 4,
            },
            PageSectionSpec {
                title: "快捷键",
                rows: 1,
            },
        ],
    }
}

fn page_content_height(page: SettingsPage) -> f32 {
    let sections = page_sections(page);
    let rows: usize = sections.iter().map(|section| section.rows).sum();
    let section_chrome =
        sections.len() as f32 * (typography::SETTINGS_SECTION_LINE + layout::SPACE_SM + 2.0);
    let section_gaps = sections.len().saturating_sub(1) as f32 * layout::SPACE_LG;
    rows as f32 * layout::SETTINGS_ROW_HEIGHT + section_chrome + section_gaps
}

fn estimated_page_viewport_height(window_height: f32, status_banners: usize) -> f32 {
    let banners = status_banners as f32 * 48.0;
    (window_height
        - CONTENT_PADDING * 2.0
        - PAGE_HEADER_HEIGHT
        - PAGE_FOOTER_HEIGHT
        - layout::SPACE_MD * 2.0
        - banners)
        .max(160.0)
}

fn clamped_page_scroll(offset: f32, content_height: f32, viewport_height: f32) -> f32 {
    offset.clamp(0.0, (content_height - viewport_height).max(0.0))
}

fn error_banner(message: &str) -> gpui::Div {
    div()
        .w_full()
        .px_3()
        .py_2()
        .flex()
        .items_start()
        .gap_2()
        .rounded(px(layout::RADIUS_SMALL))
        .border_1()
        .border_color(rgb(0x8A_3D42))
        .bg(rgb(0x4A_2628))
        .text_size(px(typography::SETTINGS_BODY_SIZE))
        .line_height(px(typography::SETTINGS_BODY_LINE))
        .text_color(rgb(0xFF_D7_D5))
        .child(ui_kit::icon(
            ui_kit::icons::WARNING,
            16.,
            rgb(colors::DANGER_TEXT.to_rgb_u32()),
        ))
        .child(message.to_owned())
}

fn saving_banner() -> gpui::Div {
    div()
        .w_full()
        .px_3()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(layout::RADIUS_SMALL))
        .border_1()
        .border_color(rgb(colors::ACCENT.to_rgb_u32()))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .text_size(px(typography::SETTINGS_BODY_SIZE))
        .line_height(px(typography::SETTINGS_BODY_LINE))
        .text_color(rgb(colors::TEXT.to_rgb_u32()))
        .child(ui_kit::spinner(18.))
        .child("正在保存，控件暂时不可用…")
}

struct ScrollbarDrag;

impl Render for ScrollbarDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_0().h_0()
    }
}

#[allow(clippy::too_many_arguments)]
fn settings_scrollbar(
    geometry: ui_kit::ScrollbarGeometry,
    track_height: f32,
    active: bool,
    content_height: f32,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let viewport_height = track_height;
    div()
        .id("settings-scrollbar-hit")
        .absolute()
        .top_0()
        .right_0()
        .w(px(ui_kit::SCROLLBAR_HIT_WIDTH))
        .h(px(track_height))
        .cursor_default()
        .child(ui_kit::render_scrollbar(
            "settings-scrollbar",
            geometry,
            track_height,
            active,
        ))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
                if event.button == gpui::MouseButton::Left {
                    view.scroll_drag = Some(0.0);
                    cx.notify();
                }
            }),
        )
        .on_drag(ScrollbarDrag, |_, _, _, cx| cx.new(|_| ScrollbarDrag))
        .on_drag_move(cx.listener(
            move |view, event: &gpui::DragMoveEvent<ScrollbarDrag>, _, cx| {
                let Some(grab_offset) = view.scroll_drag else {
                    return;
                };
                let pointer_y = f32::from(event.event.position.y - event.bounds.top());
                view.page_scroll = ui_kit::scrollbar_drag_offset(
                    pointer_y,
                    grab_offset,
                    track_height,
                    geometry.thumb_height,
                    geometry.max_scroll,
                )
                .clamp(0.0, (content_height - viewport_height).max(0.0));
                cx.notify();
            },
        ))
        .into_any_element()
}

fn loading_panel(title: &str, detail: &str) -> gpui::Div {
    div()
        .w_full()
        .min_h(px(180.))
        .p_6()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .rounded(px(layout::RADIUS_MEDIUM))
        .border_1()
        .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
        .bg(rgb(colors::CARD.to_rgb_u32()))
        .child(ui_kit::spinner(24.))
        .child(
            div()
                .text_size(px(typography::SETTINGS_BODY_SIZE))
                .line_height(px(typography::SETTINGS_BODY_LINE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(colors::TEXT.to_rgb_u32()))
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(typography::SETTINGS_CAPTION_SIZE))
                .line_height(px(typography::SETTINGS_CAPTION_LINE))
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child(detail.to_owned()),
        )
}

fn load_error_panel(view: &mut SettingsView, cx: &mut Context<SettingsView>) -> gpui::Div {
    let retry_focus = view.focus_handle(FocusKey::Retry, cx);
    loading_panel("设置加载失败", "请检查宿主连接后重试；关闭窗口仍只会隐藏。").child(
        div()
            .id("settings-retry")
            .mt_3()
            .h(px(36.))
            .px_4()
            .flex()
            .items_center()
            .rounded(px(layout::RADIUS_SMALL))
            .border_1()
            .border_color(rgb(colors::ACCENT.to_rgb_u32()))
            .bg(rgb(colors::FIELD.to_rgb_u32()))
            .text_color(rgb(colors::TEXT.to_rgb_u32()))
            .cursor_pointer()
            .track_focus(&retry_focus)
            .tab_stop(true)
            .focus(|style| {
                style
                    .border_2()
                    .border_color(rgb(colors::ACCENT.to_rgb_u32()))
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                window.focus(&retry_focus, cx);
                let bridge = view.bridge.clone();
                view.load(&bridge, cx);
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    window.prevent_default();
                    cx.stop_propagation();
                    let bridge = view.bridge.clone();
                    view.load(&bridge, cx);
                }
            }))
            .child("重试"),
    )
}

fn settings_section(title: &str, rows: Vec<gpui::Div>) -> gpui::Div {
    let card = div()
        .w_full()
        .rounded(px(layout::RADIUS_MEDIUM))
        .border_1()
        .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
        .bg(rgb(colors::CARD.to_rgb_u32()))
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            if index == 0 {
                row
            } else {
                row.border_t_1()
                    .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
            }
        }));
    div()
        .w_full()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(typography::SETTINGS_SECTION_SIZE))
                .line_height(px(typography::SETTINGS_SECTION_LINE))
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child(title.to_owned()),
        )
        .child(card)
}

fn setting_row(
    title: &str,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .w_full()
        .h(px(layout::SETTINGS_ROW_HEIGHT))
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(typography::SETTINGS_BODY_SIZE))
                        .line_height(px(typography::SETTINGS_BODY_LINE))
                        .text_color(rgb(colors::TEXT.to_rgb_u32()))
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(typography::SETTINGS_CAPTION_SIZE))
                        .line_height(px(typography::SETTINGS_CAPTION_LINE))
                        .text_color(rgb(colors::MUTED.to_rgb_u32()))
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(description.into()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
}

fn general_page(
    view: &mut SettingsView,
    disabled: bool,
    _window: &Window,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let g = view.draft.general.clone();
    div().w_full().flex_col().gap_4().children([
        settings_section(
            "外观与启动",
            vec![
                setting_row(
                    "语言",
                    "界面与托盘菜单语言",
                    choice_row(
                        cx,
                        view,
                        0,
                        "language",
                        &language_label(g.language),
                        language_options(),
                        g.language,
                        disabled,
                        |language: Language, view, cx| {
                            view.change(|s| s.general.language = language, cx)
                        },
                    ),
                ),
                setting_row(
                    "开机自动启动",
                    "登录 Windows 后自动启动",
                    toggle(
                        cx,
                        view,
                        ("general.autoStart", 0),
                        1,
                        g.auto_start,
                        disabled,
                        |value, view, cx| view.change(|s| s.general.auto_start = value, cx),
                    ),
                ),
                setting_row(
                    "隐藏托盘图标",
                    "在系统托盘中隐藏 Tools3000 图标",
                    toggle(
                        cx,
                        view,
                        ("general.hideTrayIcon", 0),
                        2,
                        g.hide_tray_icon,
                        disabled,
                        |value, view, cx| view.change(|s| s.general.hide_tray_icon = value, cx),
                    ),
                ),
            ],
        ),
        settings_section(
            "托盘与诊断",
            vec![
                setting_row(
                    "托盘左键动作",
                    "单击托盘图标时执行的操作",
                    choice_row(
                        cx,
                        view,
                        3,
                        "tray-action",
                        &tray_label(g.tray_left_click_action),
                        tray_options(),
                        g.tray_left_click_action,
                        disabled,
                        |action, view, cx| {
                            view.change(|s| s.general.tray_left_click_action = action, cx)
                        },
                    ),
                ),
                setting_row(
                    "日志级别",
                    "控制写入日志文件的详细程度",
                    choice_row(
                        cx,
                        view,
                        4,
                        "log-level",
                        &log_label(g.log_level),
                        log_options(),
                        g.log_level,
                        disabled,
                        |level, view, cx| view.change(|s| s.general.log_level = level, cx),
                    ),
                ),
            ],
        ),
    ])
}

fn clipboard_page(
    view: &mut SettingsView,
    disabled: bool,
    window: &Window,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let c = view.draft.clipboard.clone();
    let behavior = [
        ("启用历史", "保存复制过的文本、图片和文件历史", c.enabled, 0),
        (
            "记录图片",
            "将复制的图片写入剪贴板历史",
            c.capture_images,
            1,
        ),
        ("记录文件", "将复制的文件路径写入历史", c.capture_files, 2),
        (
            "选中后自动粘贴",
            "选择历史项后自动粘贴到前台应用",
            c.auto_paste,
            3,
        ),
        (
            "单击即粘贴",
            "单击历史项时直接粘贴",
            c.single_click_paste,
            4,
        ),
        ("粘贴后关闭", "完成粘贴后隐藏剪贴板窗口", c.hide_on_paste, 5),
        (
            "失焦后关闭",
            "切换到其他窗口时隐藏剪贴板窗口",
            c.hide_on_blur,
            6,
        ),
    ];
    let behavior_rows = behavior
        .into_iter()
        .enumerate()
        .map(|(control_index, (title, description, enabled, edit))| {
            setting_row(
                title,
                description,
                toggle(
                    cx,
                    view,
                    ("clipboard.toggle", edit),
                    control_index,
                    enabled,
                    disabled,
                    move |value, view, cx| {
                        view.change(
                            |s| match edit {
                                0 => s.clipboard.enabled = value,
                                1 => s.clipboard.capture_images = value,
                                2 => s.clipboard.capture_files = value,
                                3 => s.clipboard.auto_paste = value,
                                4 => s.clipboard.single_click_paste = value,
                                5 => s.clipboard.hide_on_paste = value,
                                _ => s.clipboard.hide_on_blur = value,
                            },
                            cx,
                        )
                    },
                ),
            )
        })
        .collect();
    let limits = vec![
        setting_row(
            "最多条数",
            format!("限制历史记录数量（{MIN_CLIPBOARD_MAX_ITEMS}–{MAX_CLIPBOARD_MAX_ITEMS}）"),
            number_stepper(
                cx,
                view,
                ("clipboard.maxItems", 0),
                7,
                c.max_items,
                MIN_CLIPBOARD_MAX_ITEMS,
                MAX_CLIPBOARD_MAX_ITEMS,
                disabled,
                |value, view, cx| view.change(|s| s.clipboard.max_items = value, cx),
            ),
        ),
        setting_row(
            "最多天数",
            format!("历史记录保留天数（{MIN_CLIPBOARD_MAX_DAYS}–{MAX_CLIPBOARD_MAX_DAYS}）"),
            number_stepper(
                cx,
                view,
                ("clipboard.maxDays", 0),
                9,
                c.max_days,
                MIN_CLIPBOARD_MAX_DAYS,
                MAX_CLIPBOARD_MAX_DAYS,
                disabled,
                |value, view, cx| view.change(|s| s.clipboard.max_days = value, cx),
            ),
        ),
    ];
    let window_rows = vec![
        setting_row(
            "剪贴板窗口宽度",
            format!("窗口宽度（{MIN_CLIPBOARD_WINDOW_WIDTH}–{MAX_CLIPBOARD_WINDOW_WIDTH} dip）"),
            number_stepper(
                cx,
                view,
                ("clipboard.windowWidthDip", 0),
                11,
                c.window_width_dip,
                MIN_CLIPBOARD_WINDOW_WIDTH,
                MAX_CLIPBOARD_WINDOW_WIDTH,
                disabled,
                |value, view, cx| view.change(|s| s.clipboard.window_width_dip = value, cx),
            ),
        ),
        setting_row(
            "剪贴板窗口高度",
            format!("窗口高度（{MIN_CLIPBOARD_WINDOW_HEIGHT}–{MAX_CLIPBOARD_WINDOW_HEIGHT} dip）"),
            number_stepper(
                cx,
                view,
                ("clipboard.windowHeightDip", 0),
                13,
                c.window_height_dip,
                MIN_CLIPBOARD_WINDOW_HEIGHT,
                MAX_CLIPBOARD_WINDOW_HEIGHT,
                disabled,
                |value, view, cx| view.change(|s| s.clipboard.window_height_dip = value, cx),
            ),
        ),
        setting_row(
            "打开剪贴板热键",
            "用于唤起或隐藏剪贴板窗口",
            hotkey_input(view, cx, disabled, window),
        ),
    ];
    div().w_full().flex_col().gap_4().children([
        settings_section("剪贴板行为", behavior_rows),
        settings_section("存储限制", limits),
        settings_section("窗口与快捷键", window_rows),
    ])
}

fn search_page(
    view: &mut SettingsView,
    disabled: bool,
    window: &Window,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let s = view.draft.search.clone();
    div().w_full().flex_col().gap_4().children([
        settings_section(
            "搜索行为",
            vec![
                setting_row(
                    "默认分类",
                    "打开搜索窗口时选择的分类",
                    choice_row(
                        cx,
                        view,
                        0,
                        "search-category",
                        &category_label(s.default_category),
                        category_options(),
                        s.default_category,
                        disabled,
                        |category: SearchCategory, view, cx| {
                            view.change(|s| s.search.default_category = category, cx)
                        },
                    ),
                ),
                setting_row(
                    "启用拼音搜索",
                    "支持使用拼音首字母查找应用",
                    toggle(
                        cx,
                        view,
                        ("search.pinyinEnabled", 0),
                        1,
                        s.pinyin_enabled,
                        disabled,
                        |value, view, cx| view.change(|s| s.search.pinyin_enabled = value, cx),
                    ),
                ),
                setting_row(
                    "失焦后关闭",
                    "切换到其他窗口时隐藏搜索窗口",
                    toggle(
                        cx,
                        view,
                        ("search.hideOnBlur", 0),
                        2,
                        s.hide_on_blur,
                        disabled,
                        |value, view, cx| view.change(|s| s.search.hide_on_blur = value, cx),
                    ),
                ),
            ],
        ),
        settings_section(
            "快捷键",
            vec![setting_row(
                "打开搜索热键",
                "用于唤起或隐藏搜索窗口",
                hotkey_input(view, cx, disabled, window),
            )],
        ),
    ])
}

fn capture_page(
    view: &mut SettingsView,
    disabled: bool,
    window: &Window,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let c = view.draft.capture.clone();
    let behavior = [
        (
            "复制到剪贴板",
            "截图完成后自动复制到剪贴板",
            c.copy_to_clipboard,
            0,
        ),
        ("保存到文件", "截图完成后保存为图片文件", c.save_to_file, 1),
        (
            "包含鼠标指针",
            "在截图中包含当前鼠标指针",
            c.include_cursor,
            2,
        ),
        (
            "自动识别窗口",
            "截图时自动识别指针下的窗口",
            c.auto_detect_window,
            3,
        ),
    ];
    let behavior_rows = behavior
        .into_iter()
        .enumerate()
        .map(|(control_index, (title, description, enabled, edit))| {
            setting_row(
                title,
                description,
                toggle(
                    cx,
                    view,
                    ("capture.toggle", edit),
                    control_index,
                    enabled,
                    disabled,
                    move |value, view, cx| {
                        view.change(
                            |s| match edit {
                                0 => s.capture.copy_to_clipboard = value,
                                1 => s.capture.save_to_file = value,
                                2 => s.capture.include_cursor = value,
                                _ => s.capture.auto_detect_window = value,
                            },
                            cx,
                        )
                    },
                ),
            )
        })
        .collect();
    div().w_full().flex_col().gap_4().children([
        settings_section("截图行为", behavior_rows),
        settings_section(
            "快捷键",
            vec![setting_row(
                "截图热键",
                "用于启动区域截图",
                hotkey_input(view, cx, disabled, window),
            )],
        ),
    ])
}
fn toggle<T>(
    cx: &mut Context<SettingsView>,
    view: &mut SettingsView,
    id: (&'static str, usize),
    control_index: usize,
    enabled: bool,
    disabled: bool,
    edit: T,
) -> impl IntoElement
where
    T: Fn(bool, &mut SettingsView, &mut Context<SettingsView>) + 'static,
{
    let animation_id = id;
    let id: gpui::ElementId = id.into();
    let focus = view.focus_handle(FocusKey::Control(view.page, control_index), cx);
    let track = if enabled {
        colors::ACCENT
    } else {
        colors::TRACK
    };
    let border = if enabled {
        colors::ACCENT
    } else {
        colors::HAIRLINE
    };
    let click_edit = std::rc::Rc::new(edit);
    let key_edit = click_edit.clone();
    div()
        .id(id)
        .w(px(40.))
        .h(px(24.))
        .flex_shrink_0()
        .rounded_full()
        .relative()
        .border_1()
        .border_color(rgb(border.to_rgb_u32()))
        .cursor_pointer()
        .track_focus(&focus)
        .tab_stop(!disabled)
        .focus(|style| {
            style
                .border_2()
                .border_color(rgb(colors::ACCENT.to_rgb_u32()))
        })
        .bg(rgb(track.to_rgb_u32()))
        .when(disabled, |this| this.opacity(0.55).cursor_default())
        .on_click(cx.listener(move |view, _, window, cx| {
            if !disabled {
                window.focus(&focus, cx);
                click_edit(!enabled, view, cx);
            }
        }))
        .on_key_down(
            cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                if !disabled && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    window.prevent_default();
                    cx.stop_propagation();
                    key_edit(!enabled, view, cx);
                }
            }),
        )
        .child(
            div()
                .absolute()
                .top(px(2.))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .bg(rgb(0xFF_FF_FF))
                .with_animation(
                    (
                        gpui::ElementId::from((animation_id.0, animation_id.1)),
                        if enabled { "on" } else { "off" },
                    ),
                    ui_kit::toggle_animation(),
                    move |knob, delta| {
                        let progress = if enabled { delta } else { 1.0 - delta };
                        knob.left(px(3.0 + progress * 16.0))
                    },
                ),
        )
}

fn choice_row<T: Copy + PartialEq + 'static, F>(
    cx: &mut Context<SettingsView>,
    view: &mut SettingsView,
    control_index: usize,
    id: &str,
    label: &str,
    options: Vec<(&'static str, T)>,
    current: T,
    disabled: bool,
    edit: F,
) -> impl IntoElement
where
    F: Fn(T, &mut SettingsView, &mut Context<SettingsView>) + 'static,
{
    let index = options
        .iter()
        .position(|(_, value)| *value == current)
        .unwrap_or(0);
    let next = options[(index + 1) % options.len()].1;
    let previous = options[(index + options.len() - 1) % options.len()].1;
    let control = (view.page, control_index);
    let id: gpui::ElementId = id.to_owned().into();
    let label: SharedString = label.to_owned().into();
    let focus = view.focus_handle(FocusKey::Control(view.page, control_index), cx);
    let popup_focus = view.focus_handle(FocusKey::ChoicePopup(view.page, control_index), cx);
    let click_edit = std::rc::Rc::new(edit);
    let key_edit = click_edit.clone();
    let focus_for_click = focus.clone();
    let popup_focus_for_click = popup_focus.clone();
    let popup_focus_for_key = popup_focus.clone();
    let mut button = div()
        .id(id)
        .relative()
        .w(px(200.))
        .max_w_full()
        .flex_shrink_0()
        .h(px(36.))
        .px_3()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(layout::RADIUS_SMALL))
        .border_1()
        .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .text_size(px(typography::SETTINGS_BODY_SIZE))
        .line_height(px(typography::SETTINGS_BODY_LINE))
        .text_color(rgb(colors::TEXT.to_rgb_u32()))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(colors::FIELD_HOVER.to_rgb_u32())))
        .track_focus(&focus)
        .tab_stop(!disabled)
        .focus(|style| {
            style
                .border_1()
                .border_color(rgb(colors::ACCENT.to_rgb_u32()))
        })
        .when(disabled, |this| this.opacity(0.55).cursor_default())
        .child(
            div()
                .min_w_0()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label),
        )
        .child(ui_kit::icon(
            ui_kit::icons::CHEVRON_DOWN,
            14.,
            rgb(colors::MUTED.to_rgb_u32()),
        ));
    if !disabled {
        button = button
            .on_click(cx.listener(move |view, _, window, cx| {
                if view
                    .choice_popup
                    .is_some_and(|popup| popup.control == control)
                {
                    view.choice_popup = None;
                    window.focus(&focus_for_click, cx);
                } else {
                    view.choice_popup = Some(ChoicePopupState {
                        control,
                        active: index,
                    });
                    window.focus(&popup_focus_for_click, cx);
                }
                cx.notify();
            }))
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "enter" | "space" => {
                            window.prevent_default();
                            cx.stop_propagation();
                            view.choice_popup = Some(ChoicePopupState {
                                control,
                                active: index,
                            });
                            window.focus(&popup_focus_for_key, cx);
                            cx.notify();
                        }
                        "left" | "up" | "right" | "down" => {
                            window.prevent_default();
                            cx.stop_propagation();
                            let value = if matches!(event.keystroke.key.as_str(), "left" | "up") {
                                previous
                            } else {
                                next
                            };
                            key_edit(value, view, cx);
                        }
                        _ => {}
                    }
                }),
            );
    }

    let popup_open = view
        .choice_popup
        .is_some_and(|popup| popup.control == control);
    if popup_open {
        let active = view
            .choice_popup
            .map(|popup| popup.active)
            .unwrap_or(index)
            .min(options.len() - 1);
        let popup_edit = click_edit.clone();
        let key_popup_edit = click_edit.clone();
        let key_options = options.clone();
        let focus_for_popup_key = focus.clone();
        let popup =
            div()
                .id((
                    "settings-choice-popup",
                    view.page.index() * 100 + control_index,
                ))
                .w(px(200.))
                .p_1()
                .flex_col()
                .rounded(px(layout::RADIUS_SMALL))
                .border_1()
                .border_color(rgb(colors::HAIRLINE_STRONG.to_rgb_u32()))
                .bg(rgb(colors::CARD.to_rgb_u32()))
                .shadow_lg()
                .text_size(px(typography::SETTINGS_BODY_SIZE))
                .line_height(px(typography::SETTINGS_BODY_LINE))
                .text_color(rgb(colors::TEXT.to_rgb_u32()))
                .track_focus(&popup_focus)
                .tab_stop(true)
                .focus(|style| {
                    style
                        .border_1()
                        .border_color(rgb(colors::ACCENT.to_rgb_u32()))
                })
                .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                    if view.choice_popup.take().is_some() {
                        cx.notify();
                    }
                }))
                .on_key_down(
                    cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "up" | "down" => {
                                window.prevent_default();
                                cx.stop_propagation();
                                if let Some(popup) = view.choice_popup.as_mut() {
                                    let count = key_options.len() as isize;
                                    let delta = if event.keystroke.key == "up" { -1 } else { 1 };
                                    popup.active =
                                        (popup.active as isize + delta).rem_euclid(count) as usize;
                                    cx.notify();
                                }
                            }
                            "enter" | "space" => {
                                window.prevent_default();
                                cx.stop_propagation();
                                let selected = view
                                    .choice_popup
                                    .map(|popup| popup.active)
                                    .unwrap_or(0)
                                    .min(key_options.len() - 1);
                                view.choice_popup = None;
                                window.focus(&focus_for_popup_key, cx);
                                key_popup_edit(key_options[selected].1, view, cx);
                            }
                            "escape" => {
                                window.prevent_default();
                                cx.stop_propagation();
                                view.choice_popup = None;
                                window.focus(&focus_for_popup_key, cx);
                                cx.notify();
                            }
                            "tab" => {
                                view.choice_popup = None;
                                cx.notify();
                            }
                            _ => {}
                        }
                    }),
                )
                .children(options.iter().enumerate().map(
                    |(option_index, (option_label, value))| {
                        let selected = *value == current;
                        let focused = option_index == active;
                        let option_control = control;
                        let option_focus = focus.clone();
                        let option_edit = popup_edit.clone();
                        let option_value = *value;
                        div()
                            .id((
                                "settings-choice-option",
                                view.page.index() * 1000 + control_index * 20 + option_index,
                            ))
                            .h(px(36.))
                            .px_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(selected, |this| {
                                this.bg(rgb(colors::ACCENT_SOFT.to_rgb_u32()))
                                    .text_color(rgb(colors::ACCENT_TEXT.to_rgb_u32()))
                            })
                            .when(!selected && focused, |this| {
                                this.bg(rgb(colors::HOVER.to_rgb_u32()))
                            })
                            .on_hover(cx.listener(move |view, hovered, _, cx| {
                                if *hovered
                                    && view.choice_popup.is_some_and(|popup| {
                                        popup.control == option_control
                                            && popup.active != option_index
                                    })
                                {
                                    if let Some(popup) = view.choice_popup.as_mut() {
                                        popup.active = option_index;
                                    }
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.choice_popup = None;
                                window.focus(&option_focus, cx);
                                option_edit(option_value, view, cx);
                            }))
                            .child(*option_label)
                            .when(selected, |this| {
                                this.child(ui_kit::icon(
                                    ui_kit::icons::CHECK,
                                    14.,
                                    rgb(colors::ACCENT_TEXT.to_rgb_u32()),
                                ))
                            })
                    },
                ));
        button = button.child(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position_mode(AnchoredPositionMode::Local)
                    .snap_to_window_with_margin(px(8.))
                    .offset(point(px(0.), px(42.)))
                    .child(ui_kit::animate_pop(
                        (
                            "settings-choice-popup-enter",
                            view.page.index() * 100 + control_index,
                        ),
                        popup,
                    )),
            )
            .with_priority(1),
        );
    }
    button
}
fn number_stepper<T>(
    cx: &mut Context<SettingsView>,
    view: &mut SettingsView,
    id: (&'static str, usize),
    control_index: usize,
    value: u32,
    min: u32,
    max: u32,
    disabled: bool,
    edit: T,
) -> impl IntoElement
where
    T: Fn(u32, &mut SettingsView, &mut Context<SettingsView>) + 'static,
{
    let edit = std::rc::Rc::new(edit);
    let decrement_id: gpui::ElementId = id.into();
    let increment_id: gpui::ElementId = (id.0, id.1 + 1).into();
    let minus_focus = view.focus_handle(FocusKey::Control(view.page, control_index), cx);
    let plus_focus = view.focus_handle(FocusKey::Control(view.page, control_index + 1), cx);
    let mut minus = div()
        .id(decrement_id)
        .w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
        .text_size(px(18.))
        .line_height(px(20.))
        .text_color(rgb(colors::TEXT.to_rgb_u32()))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(colors::FIELD_HOVER.to_rgb_u32())))
        .rounded(px(layout::RADIUS_SMALL))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .track_focus(&minus_focus)
        .tab_stop(!disabled)
        .focus(|style| {
            style
                .border_1()
                .border_color(rgb(colors::ACCENT.to_rgb_u32()))
        })
        .when(disabled, |this| this.opacity(0.55).cursor_default())
        .child("−");
    let mut plus = div()
        .id(increment_id)
        .w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
        .text_size(px(18.))
        .line_height(px(20.))
        .text_color(rgb(colors::TEXT.to_rgb_u32()))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(colors::FIELD_HOVER.to_rgb_u32())))
        .rounded(px(layout::RADIUS_SMALL))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .track_focus(&plus_focus)
        .tab_stop(!disabled)
        .focus(|style| {
            style
                .border_1()
                .border_color(rgb(colors::ACCENT.to_rgb_u32()))
        })
        .when(disabled, |this| this.opacity(0.55).cursor_default())
        .child("+");
    if !disabled {
        let minus_edit = edit.clone();
        let minus_click = minus_edit.clone();
        minus = minus
            .on_click(
                cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                    window.focus(&minus_focus, cx);
                    let mut errors = Vec::new();
                    let step = numeric_step(event.modifiers().shift);
                    let next =
                        clamp_value(value.saturating_sub(step), min, max, "value", &mut errors);
                    minus_click(next, view, cx);
                }),
            )
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(
                        event.keystroke.key.as_str(),
                        "enter" | "space" | "left" | "down"
                    ) {
                        window.prevent_default();
                        cx.stop_propagation();
                        let mut errors = Vec::new();
                        let step = numeric_step(event.keystroke.modifiers.shift);
                        let next =
                            clamp_value(value.saturating_sub(step), min, max, "value", &mut errors);
                        minus_edit(next, view, cx);
                    }
                }),
            );
        let plus_edit = edit.clone();
        let plus_click = plus_edit.clone();
        plus = plus
            .on_click(
                cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                    window.focus(&plus_focus, cx);
                    let mut errors = Vec::new();
                    let step = numeric_step(event.modifiers().shift);
                    let next =
                        clamp_value(value.saturating_add(step), min, max, "value", &mut errors);
                    plus_click(next, view, cx);
                }),
            )
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(
                        event.keystroke.key.as_str(),
                        "enter" | "space" | "right" | "up"
                    ) {
                        window.prevent_default();
                        cx.stop_propagation();
                        let mut errors = Vec::new();
                        let step = numeric_step(event.keystroke.modifiers.shift);
                        let next =
                            clamp_value(value.saturating_add(step), min, max, "value", &mut errors);
                        plus_edit(next, view, cx);
                    }
                }),
            );
    }
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
        .max_w_full()
        .child(minus)
        .child(
            div()
                .w(px(64.))
                .text_size(px(typography::SETTINGS_BODY_SIZE))
                .line_height(px(typography::SETTINGS_BODY_LINE))
                .text_center()
                .font(typography::font_for_family(
                    "Consolas",
                    gpui::FontWeight::NORMAL,
                ))
                .child(value.to_string()),
        )
        .child(plus)
}

fn numeric_step(shift: bool) -> u32 {
    if shift {
        100
    } else {
        10
    }
}

fn hotkey_input(
    view: &mut SettingsView,
    cx: &mut Context<SettingsView>,
    disabled: bool,
    window: &Window,
) -> impl IntoElement {
    let field = field_for_page(view.page);
    let focused = view.hotkey_focus.is_focused(window) && !disabled;
    let reset_focus = view.focus_handle(FocusKey::ResetHotkey(view.page), cx);
    let input = HotkeyInput {
        view: cx.entity().downgrade(),
        field,
        text: view.text.clone(),
        focused,
        disabled,
        has_error: view.hotkey_error.is_some(),
        focus: view.hotkey_focus.clone(),
    };
    div()
        .w(px(260.))
        .max_w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_2()
        .child(input)
        .child(
            div()
                .id(("settings-hotkey-reset", view.page.index()))
                .w(px(32.))
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(layout::RADIUS_SMALL))
                .border_1()
                .border_color(rgb(colors::HAIRLINE.to_rgb_u32()))
                .bg(rgb(colors::FIELD.to_rgb_u32()))
                .text_color(rgb(colors::TEXT.to_rgb_u32()))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(colors::FIELD_HOVER.to_rgb_u32())))
                .track_focus(&reset_focus)
                .tab_stop(!disabled)
                .focus(|style| {
                    style
                        .border_1()
                        .border_color(rgb(colors::ACCENT.to_rgb_u32()))
                })
                .when(disabled, |this| this.opacity(0.55).cursor_default())
                .on_click(cx.listener(move |view, _, window, cx| {
                    if !disabled {
                        window.focus(&reset_focus, cx);
                        view.restore_default_hotkey(cx);
                    }
                }))
                .on_key_down(
                    cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                        if !disabled && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            window.prevent_default();
                            cx.stop_propagation();
                            view.restore_default_hotkey(cx);
                        }
                    }),
                )
                .child(ui_kit::icon(
                    ui_kit::icons::REFRESH,
                    14.,
                    rgb(colors::MUTED.to_rgb_u32()),
                )),
        )
}

fn field_for_page(page: SettingsPage) -> Option<InputField> {
    match page {
        SettingsPage::General => None,
        _ => Some(InputField::Hotkey(page)),
    }
}

fn hotkey_for_page(page: SettingsPage, hotkeys: &HotkeySettings) -> &str {
    match page {
        SettingsPage::Clipboard => &hotkeys.toggle_clipboard,
        SettingsPage::Search => &hotkeys.toggle_search,
        SettingsPage::Capture => &hotkeys.screenshot,
        SettingsPage::General => "",
    }
}

fn hotkey_field_key(page: SettingsPage) -> Option<&'static str> {
    match page {
        SettingsPage::Clipboard => Some("toggleClipboard"),
        SettingsPage::Search => Some("toggleSearch"),
        SettingsPage::Capture => Some("screenshot"),
        SettingsPage::General => None,
    }
}

fn should_defer_key_to_composition(marked: bool, key: &str) -> bool {
    marked && matches!(key, "enter" | "escape")
}

fn language_options() -> Vec<(&'static str, Language)> {
    vec![
        ("自动", Language::Auto),
        ("跟随系统", Language::System),
        ("简体中文", Language::ZhCN),
        ("繁體中文", Language::ZhTW),
        ("香港繁體", Language::ZhHK),
        ("English", Language::EnUS),
        ("日本語", Language::JaJP),
        ("한국어", Language::KoKR),
        ("Русский", Language::RuRU),
        ("Português", Language::PtBR),
        ("Español", Language::EsES),
    ]
}
fn language_label(value: Language) -> &'static str {
    match value {
        Language::Auto => "自动",
        Language::System => "跟随系统",
        Language::ZhCN => "简体中文",
        Language::ZhTW => "繁體中文",
        Language::ZhHK => "香港繁體",
        Language::EnUS => "English",
        Language::JaJP => "日本語",
        Language::KoKR => "한국어",
        Language::RuRU => "Русский",
        Language::PtBR => "Português",
        Language::EsES => "Español",
    }
}
fn tray_options() -> Vec<(&'static str, TrayLeftClickAction)> {
    vec![
        ("截图", TrayLeftClickAction::Screenshot),
        ("打开设置", TrayLeftClickAction::OpenSettings),
        ("打开菜单", TrayLeftClickAction::OpenMenu),
        ("双击打开", TrayLeftClickAction::DoubleClick),
    ]
}
fn tray_index(value: TrayLeftClickAction) -> usize {
    match value {
        TrayLeftClickAction::Screenshot => 0,
        TrayLeftClickAction::OpenSettings => 1,
        TrayLeftClickAction::OpenMenu => 2,
        TrayLeftClickAction::DoubleClick => 3,
    }
}
fn tray_label(value: TrayLeftClickAction) -> &'static str {
    ["截图", "打开设置", "打开菜单", "双击打开"][tray_index(value)]
}
fn log_options() -> Vec<(&'static str, LogLevel)> {
    vec![
        ("Trace", LogLevel::Trace),
        ("Debug", LogLevel::Debug),
        ("Info", LogLevel::Info),
        ("Warn", LogLevel::Warn),
        ("Error", LogLevel::Error),
    ]
}
fn log_index(value: LogLevel) -> usize {
    match value {
        LogLevel::Trace => 0,
        LogLevel::Debug => 1,
        LogLevel::Info => 2,
        LogLevel::Warn => 3,
        LogLevel::Error => 4,
    }
}
fn log_label(value: LogLevel) -> &'static str {
    ["Trace", "Debug", "Info", "Warn", "Error"][log_index(value)]
}
fn category_options() -> Vec<(&'static str, SearchCategory)> {
    vec![
        ("应用", SearchCategory::App),
        ("全部", SearchCategory::All),
        ("书签", SearchCategory::Bookmark),
        ("文件", SearchCategory::File),
    ]
}
fn category_index(value: SearchCategory) -> usize {
    match value {
        SearchCategory::App => 0,
        SearchCategory::All => 1,
        SearchCategory::Bookmark => 2,
        SearchCategory::File => 3,
    }
}
fn category_label(value: SearchCategory) -> &'static str {
    ["应用", "全部", "书签", "文件"][category_index(value)]
}

fn parse_settings_response(body: &Value) -> Result<(SettingsState, Vec<String>), String> {
    let object = body.as_object().ok_or("设置响应不是对象")?;
    if object.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(object
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("宿主拒绝设置请求")
            .to_owned());
    }
    let value = object
        .get("settings")
        .or_else(|| object.get("data"))
        .or_else(|| object.get("result"))
        .unwrap_or(body);
    let (state, errors) = SettingsState::from_json_validated(&value.to_string())
        .map_err(|error| format!("设置数据无效：{error}"))?;
    Ok((
        state,
        errors.into_iter().map(|error| error.to_string()).collect(),
    ))
}

fn parse_settings_response_with_status(
    status: i32,
    body: &Value,
) -> Result<(SettingsState, Vec<String>), String> {
    if let Some(error) = response_error(status, body, "宿主拒绝设置请求") {
        return Err(error);
    }
    parse_settings_response(body)
}

fn check_patch_response(status: i32, body: &Value) -> Result<(), String> {
    if let Some(error) = response_error(status, body, "宿主拒绝设置更新") {
        return Err(error);
    }
    Ok(())
}

fn response_error(status: i32, body: &Value, rejection_message: &str) -> Option<String> {
    let body_error = body
        .as_object()
        .and_then(|object| object.get("error"))
        .and_then(Value::as_str)
        .filter(|error| !error.is_empty())
        .map(str::to_owned);
    if status != 0 {
        return Some(body_error.unwrap_or_else(|| format!("宿主请求失败（status {status}）")));
    }
    if body.as_object().is_some_and(|object| {
        object.get("ok").and_then(Value::as_bool) == Some(false)
            || object.get("success").and_then(Value::as_bool) == Some(false)
    }) {
        return Some(body_error.unwrap_or_else(|| rejection_message.to_owned()));
    }
    None
}

struct SaveFailure {
    message: String,
    hotkey: bool,
}

impl SaveFailure {
    fn general(message: String) -> Self {
        Self {
            message,
            hotkey: false,
        }
    }

    fn from_response(hotkey: bool, body: &Value, error: String) -> Self {
        if !hotkey {
            return Self::general(error);
        }
        let detail = body.to_string().to_ascii_lowercase();
        let combined = format!("{error} {detail}").to_ascii_lowercase();
        let message = if combined.contains("invalid hotkey") || combined.contains("格式无效") {
            format!("热键格式无效，未保存；仍保留原有效值。（{error}）")
        } else if combined.contains("conflict")
            || combined.contains("occupied")
            || combined.contains("占用")
            || combined.contains("冲突")
        {
            format!("热键冲突，未保存；运行时仍使用原热键。（{error}）")
        } else if combined.contains("persist") {
            format!("宿主未能持久化热键；已请求重读以确认实际状态。（{error}）")
        } else {
            // The current host registers before persisting and returns
            // success:false on failure, so a saved-but-unregistered state is
            // not distinguishable in this protocol. Do not claim one.
            format!("宿主拒绝热键注册，未确认配置已保存；已请求重读。（{error}）")
        };
        Self {
            message,
            hotkey: true,
        }
    }
}

struct SaveOutcome {
    error: Option<String>,
    hotkey_error: Option<String>,
    draft_replaced: bool,
}

fn complete_save(
    page: SettingsPage,
    before: &mut Option<SettingsState>,
    draft: &mut SettingsState,
    result: Result<(), SaveFailure>,
    refreshed: Option<Result<(SettingsState, Vec<String>), String>>,
) -> SaveOutcome {
    match result {
        Ok(()) => {
            // Controls are disabled during save, so no newer draft can be
            // acknowledged accidentally by this request batch.
            if let Some(before) = before {
                match page {
                    SettingsPage::General => before.general = draft.general.clone(),
                    SettingsPage::Clipboard => {
                        before.clipboard = draft.clipboard.clone();
                        before.hotkeys.toggle_clipboard = draft.hotkeys.toggle_clipboard.clone();
                    }
                    SettingsPage::Search => {
                        before.search = draft.search.clone();
                        before.hotkeys.toggle_search = draft.hotkeys.toggle_search.clone();
                    }
                    SettingsPage::Capture => {
                        before.capture = draft.capture.clone();
                        before.hotkeys.screenshot = draft.hotkeys.screenshot.clone();
                    }
                }
            }
            SaveOutcome {
                error: None,
                hotkey_error: None,
                draft_replaced: false,
            }
        }
        Err(failure) => {
            if failure.hotkey {
                if let Some(previous) = before {
                    match page {
                        SettingsPage::Clipboard => {
                            draft.hotkeys.toggle_clipboard =
                                previous.hotkeys.toggle_clipboard.clone();
                        }
                        SettingsPage::Search => {
                            draft.hotkeys.toggle_search = previous.hotkeys.toggle_search.clone();
                        }
                        SettingsPage::Capture => {
                            draft.hotkeys.screenshot = previous.hotkeys.screenshot.clone();
                        }
                        SettingsPage::General => {}
                    }
                }
            }
            let error = failure.message.clone();
            let hotkey_error = failure.hotkey.then(|| error.clone());
            match refreshed {
                Some(Ok((state, warnings))) => {
                    let mut message = format!("{error}；已重新读取宿主设置以同步实际状态");
                    if let Some(warning) = validation_message(warnings) {
                        message.push_str("；");
                        message.push_str(&warning);
                    }
                    *before = Some(state.clone());
                    *draft = state;
                    SaveOutcome {
                        error: Some(message),
                        hotkey_error,
                        draft_replaced: true,
                    }
                }
                Some(Err(refresh_error)) => SaveOutcome {
                    error: Some(format!(
                    "{error}；重新读取宿主设置失败：{refresh_error}。未保存的热键已回退为原有效值"
                )),
                    hotkey_error,
                    draft_replaced: false,
                },
                None => SaveOutcome {
                    error: Some(error),
                    hotkey_error,
                    draft_replaced: false,
                },
            }
        }
    }
}

fn validation_message(errors: Vec<String>) -> Option<String> {
    if errors.is_empty() {
        None
    } else {
        Some(format!("部分设置已按有效默认值修正：{}", errors.join("；")))
    }
}

fn delete_range(text: &str, selection: &Range<usize>, forward: bool) -> Range<usize> {
    let total = text.encode_utf16().count();
    let clamp = |index: usize| utf16_to_byte(text, index.min(total));
    if !selection.is_empty() {
        return clamp(selection.start)..clamp(selection.end);
    }
    let index = clamp(selection.start);
    if forward {
        let end = text[index..]
            .chars()
            .next()
            .map_or(index, |ch| index + ch.len_utf8());
        index..end
    } else if index > 0 {
        let start = text[..index]
            .chars()
            .next_back()
            .map_or(0, |ch| index - ch.len_utf8());
        start..index
    } else {
        index..index
    }
}

fn utf16_to_byte(text: &str, target: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units + ch.len_utf16() > target {
            return index;
        }
        units += ch.len_utf16();
        if units == target {
            return index + ch.len_utf8();
        }
    }
    text.len()
}

pub(super) fn utf16_to_byte_for_input(text: &str, target: usize) -> usize {
    utf16_to_byte(text, target)
}

fn byte_to_utf16(text: &str, target: usize) -> usize {
    let target = target.min(text.len());
    text[..target].encode_utf16().count()
}

fn previous_utf16_index(text: &str, mut index: usize) -> usize {
    index = index.min(text.encode_utf16().count());
    if index == 0 {
        return 0;
    }
    let byte = utf16_to_byte(text, index);
    let previous = text[..byte]
        .chars()
        .next_back()
        .map_or(0, |ch| byte - ch.len_utf8());
    byte_to_utf16(text, previous)
}

fn next_utf16_index(text: &str, index: usize) -> usize {
    let total = text.encode_utf16().count();
    if index >= total {
        return total;
    }
    let byte = utf16_to_byte(text, index);
    let end = text[byte..]
        .chars()
        .next()
        .map_or(byte, |ch| byte + ch.len_utf8());
    byte_to_utf16(text, end)
}

fn scrolled_offset(
    current: f32,
    caret_x: gpui::Pixels,
    viewport: gpui::Pixels,
    width: gpui::Pixels,
) -> f32 {
    let caret = f32::from(caret_x);
    let visible = f32::from(viewport).max(1.0);
    let max_scroll = (f32::from(width) - visible).max(0.0);
    if caret < current {
        caret
    } else if caret > current + visible {
        caret - visible
    } else {
        current
    }
    .clamp(0.0, max_scroll)
}

fn scrolled_range_offset(
    current: f32,
    start_x: gpui::Pixels,
    end_x: gpui::Pixels,
    viewport: gpui::Pixels,
    width: gpui::Pixels,
) -> f32 {
    let start = f32::from(start_x);
    let end = f32::from(end_x).max(start + 1.0);
    let visible = f32::from(viewport).max(1.0);
    let max_scroll = (f32::from(width) - visible).max(0.0);
    if start < current {
        start
    } else if end > current + visible {
        end - visible
    } else {
        current
    }
    .clamp(0.0, max_scroll)
}

fn replace_utf16(text: &mut String, range: &Range<usize>, replacement: &str) {
    let start = utf16_to_byte(text, range.start);
    let end = utf16_to_byte(text, range.end);
    text.replace_range(start..end, replacement);
}

fn input_replacement_range(
    range: Option<Range<usize>>,
    marked: &Option<Range<usize>>,
    selection: &Range<usize>,
) -> Range<usize> {
    range
        .or_else(|| marked.clone())
        .unwrap_or_else(|| selection.clone())
}

fn composition_selection(
    composition_start: usize,
    composition_len: usize,
    selected: Option<Range<usize>>,
) -> Range<usize> {
    // Platform composition selections are offsets within the marked text.
    let selected = selected.unwrap_or(0..composition_len);
    let start = composition_start + selected.start.min(composition_len);
    let end = composition_start + selected.end.min(composition_len);
    start..start.max(end)
}

fn replace_input_text(
    text: &mut String,
    selection: &mut Range<usize>,
    marked: &mut Option<Range<usize>>,
    range: Option<Range<usize>>,
    replacement: &str,
) {
    let range = input_replacement_range(range, marked, selection);
    replace_utf16(text, &range, replacement);
    let caret = range.start + replacement.encode_utf16().count();
    *selection = range.start..caret;
    *marked = None;
}

fn replace_composition_text(
    text: &mut String,
    selection: &mut Range<usize>,
    marked: &mut Option<Range<usize>>,
    range: Option<Range<usize>>,
    replacement: &str,
    selected: Option<Range<usize>>,
) {
    let range = input_replacement_range(range, marked, selection);
    let replacement_len = replacement.encode_utf16().count();
    replace_utf16(text, &range, replacement);
    *selection = composition_selection(range.start, replacement_len, selected);
    *marked = Some(range.start..(range.start + replacement_len));
}

fn text_for_utf16_range(
    text: &str,
    range: Range<usize>,
    adjusted: &mut Option<Range<usize>>,
) -> Option<String> {
    let total = text.encode_utf16().count();
    let start = range.start.min(total);
    let end = range.end.min(total);
    if start > end {
        return None;
    }
    if start != range.start || end != range.end {
        *adjusted = Some(start..end);
    }
    let start = utf16_to_byte(text, start);
    let end = utf16_to_byte(text, end);
    Some(text[start..end].to_owned())
}

fn replace_text(
    text: &mut String,
    selection: &Range<usize>,
    replacement: &str,
    marked: &mut Option<Range<usize>>,
) {
    replace_utf16(text, selection, replacement);
    *marked = None;
}

fn collapse_after_replace(selection: &Range<usize>, replacement: &str) -> Range<usize> {
    let end = selection.start + replacement.encode_utf16().count();
    selection.start..end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_model::{SettingsCloseAction, SettingsQuitAction};
    use serde_json::json;

    #[test]
    fn close_only_hides_and_quit_is_separate() {
        assert!(SettingsCloseAction::Hide.hides_window());
        assert!(!SettingsCloseAction::Hide.quits_application());
        assert!(SettingsQuitAction::Quit.quits_application());
    }

    #[test]
    fn load_accepts_canonical_and_wrapped_dtos() {
        let state = SettingsState::default();
        let value = serde_json::to_value(&state).unwrap();
        assert_eq!(parse_settings_response(&value).unwrap().0, state);
        assert_eq!(
            parse_settings_response(&json!({"settings": value}))
                .unwrap()
                .0,
            state
        );
    }

    #[test]
    fn invalid_response_is_a_readable_error() {
        assert!(parse_settings_response(&json!([])).is_err());
        assert!(parse_settings_response(&json!({"ok": false, "error": "denied"})).is_err());
    }

    #[test]
    fn patch_response_rejects_nonzero_status() {
        let error = check_patch_response(17, &json!({"success": true})).unwrap_err();
        assert!(error.contains("17"), "{error}");
        assert_eq!(
            check_patch_response(17, &json!({"error": "host failure"})).unwrap_err(),
            "host failure"
        );
    }

    #[test]
    fn patch_response_rejects_false_body_flags() {
        assert_eq!(
            check_patch_response(0, &json!({"success": false, "error": "denied"})).unwrap_err(),
            "denied"
        );
        assert_eq!(
            check_patch_response(0, &json!({"ok": false})).unwrap_err(),
            "宿主拒绝设置更新"
        );
    }

    #[test]
    fn patch_response_accepts_success() {
        assert!(check_patch_response(0, &json!({"ok": true, "success": true})).is_ok());
        assert!(check_patch_response(0, &json!({})).is_ok());
    }

    #[test]
    fn failed_batch_uses_authoritative_state_instead_of_acknowledging_draft() {
        let before = SettingsState::default();
        let mut draft = before.clone();
        draft.clipboard.enabled = false;
        draft.hotkeys.toggle_clipboard = "Ctrl+Shift+V".to_owned();
        let calls = build_page_patch(SettingsPage::Clipboard, &before, &draft);
        assert_eq!(calls.len(), 2);

        let mut authoritative = before.clone();
        authoritative.clipboard.enabled = false;
        let mut saved_before = Some(before);
        let outcome = complete_save(
            SettingsPage::Clipboard,
            &mut saved_before,
            &mut draft,
            Err(SaveFailure::from_response(
                true,
                &json!({"success": false, "error": "hotkey rebind failed"}),
                "hotkey rebind failed".to_owned(),
            )),
            Some(Ok((authoritative.clone(), Vec::new()))),
        );

        assert!(outcome.draft_replaced);
        assert!(outcome.error.unwrap().contains("hotkey rebind failed"));
        assert_eq!(saved_before, Some(authoritative.clone()));
        assert_eq!(draft, authoritative.clone());
        assert!(build_page_patch(SettingsPage::Clipboard, &authoritative, &draft).is_empty());
    }

    #[test]
    fn failed_refresh_preserves_error_and_current_draft() {
        let before = SettingsState::default();
        let mut draft = before.clone();
        draft.clipboard.enabled = false;
        let mut saved_before = Some(before.clone());
        let outcome = complete_save(
            SettingsPage::Clipboard,
            &mut saved_before,
            &mut draft,
            Err(SaveFailure::general("update failed".to_owned())),
            Some(Err("host disconnected".to_owned())),
        );

        assert!(!outcome.draft_replaced);
        let error = outcome.error.unwrap();
        assert!(error.contains("update failed"), "{error}");
        assert!(error.contains("host disconnected"), "{error}");
        assert_eq!(saved_before, Some(before));
        assert!(!draft.clipboard.enabled);
    }

    #[test]
    fn patches_are_scoped_to_the_edited_page() {
        let before = SettingsState::default();
        let mut after = before.clone();
        after.search.hide_on_blur = false;
        let calls = build_page_patch(SettingsPage::Search, &before, &after);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "search.saveSettings");
        assert_eq!(calls[0].params, json!({"hideOnBlur": false}));
    }

    #[test]
    fn hotkey_and_control_edits_share_one_page_patch() {
        let before = SettingsState::default();
        let mut after = before.clone();
        after.clipboard.enabled = false;
        after.hotkeys.toggle_clipboard = "Ctrl+Shift+V".to_owned();
        let calls = build_page_patch(SettingsPage::Clipboard, &before, &after);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].method, "clipboard.updateSettings");
        assert_eq!(calls[0].params, json!({"enabled": false}));
        assert_eq!(calls[1].method, "hotkey.rebind");
        assert_eq!(
            calls[1].params,
            json!({"name": "Toggle Clipboard", "hotkey": "Ctrl+Shift+V"})
        );
    }

    #[test]
    fn empty_hotkey_is_corrected_by_model_validation() {
        let mut hotkeys = HotkeySettings::default();
        hotkeys.toggle_clipboard = "   ".to_owned();
        let errors = validate_hotkeys(&mut hotkeys);
        assert_eq!(
            hotkeys.toggle_clipboard,
            HotkeySettings::default().toggle_clipboard
        );
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].field, "toggleClipboard");
    }

    #[test]
    fn composition_updates_replace_marked_range_and_keep_relative_selection() {
        let mut text = "A😀niB".to_owned();
        let mut selection = 3..5;
        let mut marked = Some(3..5);
        replace_composition_text(
            &mut text,
            &mut selection,
            &mut marked,
            None,
            "你",
            Some(0..1),
        );
        assert_eq!(text, "A😀你B");
        assert_eq!(marked, Some(3..4));
        assert_eq!(selection, 3..4);

        // Commit must replace the composition, not a stale cursor selection.
        replace_input_text(&mut text, &mut selection, &mut marked, None, "好");
        assert_eq!(text, "A😀好B");
        assert_eq!(marked, None);
        assert_eq!(selection, 3..4);
    }

    #[test]
    fn composition_replacement_supports_non_bmp_text() {
        let mut text = "XabY".to_owned();
        let mut selection = 2..2;
        let mut marked = None;
        replace_composition_text(
            &mut text,
            &mut selection,
            &mut marked,
            Some(1..3),
            "😀",
            Some(0..2),
        );
        assert_eq!(text, "X😀Y");
        assert_eq!(marked, Some(1..3));
        assert_eq!(selection, 1..3);
    }

    #[test]
    fn numeric_steps_cover_large_ranges() {
        assert_eq!(numeric_step(false), 10);
        assert_eq!(numeric_step(true), 100);
        assert_eq!((100u32.saturating_add(numeric_step(true))).min(5000), 200);
        assert_eq!((30u32.saturating_add(numeric_step(true))).min(3650), 130);
    }

    #[test]
    fn utf16_editing_preserves_non_bmp_characters() {
        let mut text = "A😀B".to_owned();
        replace_utf16(&mut text, &(1..3), "中");
        assert_eq!(text, "A中B");
        assert_eq!(
            text_for_utf16_range(&text, 1..2, &mut None).as_deref(),
            Some("中")
        );
        assert_eq!(delete_range(&text, &(2..2), false), 1..4);
        assert_eq!(delete_range(&text, &(2..2), true), 4..5);
    }

    #[test]
    fn hotkey_failures_distinguish_validation_conflict_and_persistence() {
        let invalid = SaveFailure::from_response(
            true,
            &json!({"success": false, "error": "invalid hotkey"}),
            "invalid hotkey".to_owned(),
        );
        assert!(invalid.message.contains("格式无效"));
        assert!(invalid.message.contains("保留原有效值"));

        let conflict = SaveFailure::from_response(
            true,
            &json!({"success": false, "error": "Ctrl+V", "conflictType": "external"}),
            "Ctrl+V".to_owned(),
        );
        assert!(conflict.message.contains("热键冲突"));
        assert!(conflict.message.contains("运行时仍使用原热键"));

        let persistence = SaveFailure::from_response(
            true,
            &json!({"success": false, "error": "failed to persist hotkey"}),
            "failed to persist hotkey".to_owned(),
        );
        assert!(persistence.message.contains("未能持久化"));
        assert!(persistence.message.contains("重读"));
    }

    #[test]
    fn failed_hotkey_refresh_restores_previous_valid_value() {
        let before = SettingsState::default();
        let mut draft = before.clone();
        draft.clipboard.enabled = false;
        draft.hotkeys.toggle_clipboard = "Ctrl+Alt+X".to_owned();
        let mut saved_before = Some(before.clone());
        let outcome = complete_save(
            SettingsPage::Clipboard,
            &mut saved_before,
            &mut draft,
            Err(SaveFailure::from_response(
                true,
                &json!({"success": false, "error": "invalid hotkey"}),
                "invalid hotkey".to_owned(),
            )),
            Some(Err("host disconnected".to_owned())),
        );

        assert_eq!(
            draft.hotkeys.toggle_clipboard,
            before.hotkeys.toggle_clipboard
        );
        assert!(!draft.clipboard.enabled);
        assert!(outcome.hotkey_error.is_some());
        assert!(outcome.error.unwrap().contains("host disconnected"));
    }

    #[test]
    fn input_scroll_keeps_caret_visible_and_clamps_to_text_width() {
        assert_eq!(scrolled_offset(0.0, px(90.0), px(80.0), px(200.0)), 10.0);
        assert_eq!(scrolled_offset(50.0, px(20.0), px(80.0), px(200.0)), 20.0);
        assert_eq!(scrolled_offset(0.0, px(20.0), px(80.0), px(200.0)), 0.0);
        assert_eq!(scrolled_offset(0.0, px(190.0), px(80.0), px(200.0)), 110.0);
        assert_eq!(
            scrolled_range_offset(0.0, px(150.0), px(190.0), px(80.0,), px(200.0)),
            110.0
        );
    }

    #[test]
    fn utf16_navigation_skips_surrogate_pairs() {
        let text = "A😀B";
        assert_eq!(next_utf16_index(&text, 1), 3);
        assert_eq!(previous_utf16_index(&text, 3), 1);
        assert_eq!(next_utf16_index(&text, 3), 4);
        assert_eq!(previous_utf16_index(&text, 0), 0);
    }

    #[test]
    fn composition_defers_enter_and_escape_to_the_ime() {
        assert!(should_defer_key_to_composition(true, "enter"));
        assert!(should_defer_key_to_composition(true, "escape"));
        assert!(!should_defer_key_to_composition(true, "backspace"));
        assert!(!should_defer_key_to_composition(false, "enter"));
    }

    #[test]
    fn every_settings_page_keeps_its_control_count() {
        for (page, expected) in [
            (SettingsPage::General, 5),
            (SettingsPage::Clipboard, 12),
            (SettingsPage::Search, 4),
            (SettingsPage::Capture, 5),
        ] {
            let actual: usize = page_sections(page).iter().map(|section| section.rows).sum();
            assert_eq!(actual, expected, "{page:?}");
            assert!(!page_description(page).is_empty(), "{page:?}");
            for section in page_sections(page) {
                assert!(!section.title.is_empty(), "{page:?}");
            }
        }
    }

    #[test]
    fn clipboard_page_scroll_reaches_the_last_control_at_default_height() {
        let viewport = estimated_page_viewport_height(layout::SETTINGS_DEFAULT_HEIGHT, 0);
        let content = page_content_height(SettingsPage::Clipboard);
        assert!(content > viewport);
        let max_scroll = clamped_page_scroll(f32::MAX, content, viewport);
        assert!(max_scroll > 0.0);
        assert_eq!(max_scroll + viewport, content);
        assert_eq!(clamped_page_scroll(-100.0, content, viewport), 0.0);
        assert_eq!(clamped_page_scroll(20.0, viewport, viewport), 0.0);
    }

    #[test]
    fn danger_text_meets_normal_text_contrast() {
        let danger = crate::theme::ColorToken::new(0xFF, 0xB4, 0xAB);
        assert!(crate::theme::contrast_ratio(danger, colors::CARD) >= 4.5);
    }
}
