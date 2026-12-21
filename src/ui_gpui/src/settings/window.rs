use std::ops::Range;

use gpui::{
    div, px, rgb, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use serde_json::json;
use serde_json::Value;

use super::input::{HotkeyInput, InputField};
use crate::bridge::Bridge;
use crate::settings_model::{
    build_hotkey_patch, build_page_patch, clamp_value, validate_hotkeys, HotkeySettings, Language,
    LogLevel, SearchCategory, SettingsCloseAction, SettingsPage, SettingsQuitAction, SettingsState,
    TrayLeftClickAction, MAX_CLIPBOARD_MAX_DAYS, MAX_CLIPBOARD_MAX_ITEMS,
    MAX_CLIPBOARD_WINDOW_HEIGHT, MAX_CLIPBOARD_WINDOW_WIDTH, MIN_CLIPBOARD_MAX_DAYS,
    MIN_CLIPBOARD_MAX_ITEMS, MIN_CLIPBOARD_WINDOW_HEIGHT, MIN_CLIPBOARD_WINDOW_WIDTH,
};
use crate::theme::{colors, layout, typography};

pub(super) struct SettingsView {
    pub(super) bridge: Bridge,
    page: SettingsPage,
    before: Option<SettingsState>,
    pub(super) draft: SettingsState,
    error: Option<String>,
    loading: bool,
    saving: bool,
    load_generation: u64,
    focus: FocusHandle,
    pub(super) field: Option<InputField>,
    text: String,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
    input_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    appearance: Option<String>,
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
            loading: false,
            saving: false,
            load_generation: 0,
            focus: cx.focus_handle(),
            field: None,
            text,
            selection: 0..0,
            marked: None,
            input_bounds: None,
            appearance: None,
        }
    }

    pub(super) fn navigate_to(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.page != page {
            self.commit_hotkey(cx);
            self.field = None;
            self.page = page;
            self.text = hotkey_for_page(page, &self.draft.hotkeys).to_owned();
            self.selection = 0..0;
            self.marked = None;
        }
    }

    pub(super) fn set_appearance(&mut self, appearance: Option<&Value>) {
        self.appearance = appearance.and_then(Value::as_str).map(str::to_owned);
    }

    pub(super) fn load(&mut self, bridge: &Bridge, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self.loading = true;
        self.error = None;
        let Ok((_, receiver)) = bridge.request("settings.get", json!({})) else {
            self.loading = false;
            self.error = Some("无法请求设置：宿主未连接".to_owned());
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
            let _ = view.update(cx, |view, cx| {
                if generation != view.load_generation {
                    return;
                }
                view.loading = false;
                match result {
                    Ok((state, warnings)) => {
                        view.before = Some(state.clone());
                        view.draft = state;
                        view.text = hotkey_for_page(view.page, &view.draft.hotkeys).to_owned();
                        view.selection = 0..0;
                        view.error = validation_message(warnings);
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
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
        let bridge = self.bridge.clone();
        let page = self.page;
        let generation = self.load_generation;
        cx.spawn(async move |view, cx| {
            let result = async {
                for call in calls {
                    let (_, receiver) = bridge
                        .request(
                            "settings.update",
                            json!({"method": call.method, "params": call.params}),
                        )
                        .map_err(|_| "无法保存设置：宿主未连接".to_owned())?;
                    let response = receiver
                        .recv()
                        .await
                        .map_err(|_| "保存设置时连接中断".to_owned())?;
                    check_patch_response(response.status, &response.body)?;
                }
                Ok::<_, String>(())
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
            self.error = Some(error.clone());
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
            self.error = validation_error;
        }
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
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn set_input_bounds(&mut self, bounds: gpui::Bounds<gpui::Pixels>) {
        self.input_bounds = Some(bounds);
    }

    fn quit(&mut self, cx: &mut Context<Self>) {
        self.commit_hotkey(cx);
        let _ = self.bridge.emit_event("app.quit", json!({}));
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The future theme PR can use this retained appearance. For now the
        // shared dark palette is intentional, but host changes still repaint.
        let _appearance = &self.appearance;
        let disabled = self.before.is_none() || self.saving || self.loading;
        let mut sidebar = div()
            .w(px(188.))
            .h_full()
            .flex_col()
            .p_4()
            .gap_2()
            .bg(rgb(colors::SIDEBAR.to_rgb_u32()));
        sidebar = sidebar.child(
            div()
                .px_2()
                .pb_4()
                .text_xl()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(colors::TEXT.to_rgb_u32()))
                .child("Tools3000"),
        );
        for page in SettingsPage::ALL {
            let selected = page == self.page;
            sidebar = sidebar.child(
                div()
                    .id(("settings-page", page.index()))
                    .h_10()
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(px(layout::RADIUS_SMALL))
                    .cursor_pointer()
                    .bg(rgb(if selected {
                        colors::SELECTED
                    } else {
                        colors::SIDEBAR
                    }
                    .to_rgb_u32()))
                    .text_color(rgb(colors::TEXT.to_rgb_u32()))
                    .on_click(cx.listener(move |view, _, _, cx| view.navigate_to(page, cx)))
                    .child(page.label()),
            );
        }
        sidebar = sidebar.child(div().flex_1());
        sidebar = sidebar.child(
            div()
                .id("settings-quit")
                .h_10()
                .px_3()
                .flex()
                .items_center()
                .rounded(px(layout::RADIUS_SMALL))
                .cursor_pointer()
                .bg(rgb(colors::CARD.to_rgb_u32()))
                .text_color(rgb(colors::DANGER.to_rgb_u32()))
                .on_click(cx.listener(|view, _, _, cx| view.quit(cx)))
                .child("退出 Tools3000"),
        );

        let mut content = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex_col()
            .p_6()
            .gap_4()
            .bg(rgb(colors::BG.to_rgb_u32()))
            .child(
                div()
                    .text_color(rgb(colors::TEXT.to_rgb_u32()))
                    .text_2xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.page.label()),
            );
        if let Some(error) = &self.error {
            content = content.child(
                div()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(layout::RADIUS_SMALL))
                    .bg(rgb(0x4A_2628))
                    .text_color(rgb(0xFF_D7_D5))
                    .text_sm()
                    .child(error.clone()),
            );
        }
        let mut body = div().flex_1().min_h_0().w_full().flex_col().gap_3().pr_1();
        body.style().overflow.y = Some(gpui::Overflow::Scroll);
        match self.page {
            SettingsPage::General => body = general_page(body, self, disabled, cx),
            SettingsPage::Clipboard => body = clipboard_page(body, self, disabled, cx),
            SettingsPage::Search => body = search_page(body, self, disabled, cx),
            SettingsPage::Capture => body = capture_page(body, self, disabled, cx),
        }
        content = content.child(body).child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child(if self.saving {
                    "正在保存…"
                } else if self.loading {
                    "正在读取设置…"
                } else if self.before.is_none() {
                    "等待宿主返回设置；当前控件不可编辑。"
                } else {
                    "修改即时保存；关闭窗口不会写入未提交的编辑。"
                }),
        );
        div()
            .id("settings-root")
            .flex()
            .size_full()
            .font_family(typography::FONT_FAMILY)
            .text_color(rgb(colors::TEXT.to_rgb_u32()))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                if view.field.is_some() {
                    view.commit_hotkey(cx);
                    cx.notify();
                }
            }))
            .child(sidebar)
            .child(content)
    }
}

impl SettingsView {
    fn on_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(_field) = self.field else { return };
        let keystroke = &event.keystroke;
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
            window.focus(&self.focus, cx);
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
            window.notify_text_input_changed(&self.focus);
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
            window.notify_text_input_changed(&self.focus);
            cx.notify();
            return;
        }
        if keystroke.key == "a" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            self.selection = 0..self.text.encode_utf16().count();
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
            return;
        }
        if keystroke.key == "v" && keystroke.modifiers.control {
            cx.stop_propagation();
            window.prevent_default();
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                replace_text(&mut self.text, &self.selection, &text, &mut self.marked);
                self.selection = collapse_after_replace(&self.selection, &text);
                window.notify_text_input_changed(&self.focus);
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
        window.notify_text_input_changed(&self.focus);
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
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        let prefix = text_for_utf16_range(
            &self.text,
            0..range.start.min(self.text.encode_utf16().count()),
            &mut None,
        )?;
        let x = bounds.left() + px((prefix.chars().count() as f32) * 8.0 + 12.0);
        let width = ((range.end - range.start) as f32 * 8.0).max(2.0);
        Some(gpui::Bounds {
            origin: gpui::point(x, bounds.top() + px(8.0)),
            size: gpui::size(px(width), bounds.size.height - px(16.0)),
        })
    }
    fn character_index_for_point(
        &mut self,
        point: gpui::Point<gpui::Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        // GPUI does not pass element bounds to this callback. The input element
        // records its latest painted bounds; keep the estimate local to it.
        let left = self
            .input_bounds
            .map_or(0.0, |bounds| f32::from(bounds.left()));
        let local_x = (f32::from(point.x) - left - 12.0).max(0.0);
        let index = ((local_x / 8.0).round() as usize).min(self.text.chars().count());
        Some(self.text.chars().take(index).map(char::len_utf16).sum())
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = range;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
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

fn general_page(
    mut element: gpui::Div,
    view: &mut SettingsView,
    disabled: bool,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let g = view.draft.general.clone();
    element = row(
        element,
        "语言",
        choice_row(
            cx,
            "language",
            &language_label(g.language),
            language_options(),
            g.language,
            disabled,
            |language: Language, view, cx| view.change(|s| s.general.language = language, cx),
        ),
    );
    element = row(
        element,
        "开机自动启动",
        toggle(
            cx,
            ("general.autoStart", 0),
            g.auto_start,
            disabled,
            |value, view, cx| view.change(|s| s.general.auto_start = value, cx),
        ),
    );
    element = row(
        element,
        "隐藏托盘图标",
        toggle(
            cx,
            ("general.hideTrayIcon", 0),
            g.hide_tray_icon,
            disabled,
            |value, view, cx| view.change(|s| s.general.hide_tray_icon = value, cx),
        ),
    );
    element = row(
        element,
        "托盘左键动作",
        choice_row(
            cx,
            "tray-action",
            &tray_label(g.tray_left_click_action),
            tray_options(),
            g.tray_left_click_action,
            disabled,
            |action, view, cx| view.change(|s| s.general.tray_left_click_action = action, cx),
        ),
    );
    row(
        element,
        "日志级别",
        choice_row(
            cx,
            "log-level",
            &log_label(g.log_level),
            log_options(),
            g.log_level,
            disabled,
            |level, view, cx| view.change(|s| s.general.log_level = level, cx),
        ),
    )
}

fn clipboard_page(
    mut element: gpui::Div,
    view: &mut SettingsView,
    disabled: bool,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let c = view.draft.clipboard.clone();
    for (label, enabled, edit) in [
        ("启用历史", c.enabled, 0),
        ("记录图片", c.capture_images, 1),
        ("记录文件", c.capture_files, 2),
        ("选中后自动粘贴", c.auto_paste, 3),
        ("单击即粘贴", c.single_click_paste, 4),
        ("粘贴后关闭", c.hide_on_paste, 5),
        ("失焦后关闭", c.hide_on_blur, 6usize),
    ] {
        element = row(
            element,
            label,
            toggle(
                cx,
                ("clipboard.toggle", edit),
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
        );
    }
    element = row(
        element,
        "最多条数",
        number_stepper(
            cx,
            ("clipboard.maxItems", 0),
            c.max_items,
            MIN_CLIPBOARD_MAX_ITEMS,
            MAX_CLIPBOARD_MAX_ITEMS,
            disabled,
            |value, view, cx| view.change(|s| s.clipboard.max_items = value, cx),
        ),
    );
    element = row(
        element,
        "最多天数",
        number_stepper(
            cx,
            ("clipboard.maxDays", 0),
            c.max_days,
            MIN_CLIPBOARD_MAX_DAYS,
            MAX_CLIPBOARD_MAX_DAYS,
            disabled,
            |value, view, cx| view.change(|s| s.clipboard.max_days = value, cx),
        ),
    );
    element = row(
        element,
        "剪贴板窗口宽度 (dip)",
        number_stepper(
            cx,
            ("clipboard.windowWidthDip", 0),
            c.window_width_dip,
            MIN_CLIPBOARD_WINDOW_WIDTH,
            MAX_CLIPBOARD_WINDOW_WIDTH,
            disabled,
            |value, view, cx| view.change(|s| s.clipboard.window_width_dip = value, cx),
        ),
    );
    element = row(
        element,
        "剪贴板窗口高度 (dip)",
        number_stepper(
            cx,
            ("clipboard.windowHeightDip", 0),
            c.window_height_dip,
            MIN_CLIPBOARD_WINDOW_HEIGHT,
            MAX_CLIPBOARD_WINDOW_HEIGHT,
            disabled,
            |value, view, cx| view.change(|s| s.clipboard.window_height_dip = value, cx),
        ),
    );
    row(
        element,
        "Toggle Clipboard",
        hotkey_input(view, cx, disabled),
    )
}

fn search_page(
    mut element: gpui::Div,
    view: &mut SettingsView,
    disabled: bool,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let s = view.draft.search.clone();
    element = row(
        element,
        "默认分类",
        choice_row(
            cx,
            "search-category",
            &category_label(s.default_category),
            category_options(),
            s.default_category,
            disabled,
            |category: SearchCategory, view, cx| {
                view.change(|s| s.search.default_category = category, cx)
            },
        ),
    );
    element = row(
        element,
        "启用拼音搜索",
        toggle(
            cx,
            ("search.pinyinEnabled", 0),
            s.pinyin_enabled,
            disabled,
            |value, view, cx| view.change(|s| s.search.pinyin_enabled = value, cx),
        ),
    );
    element = row(
        element,
        "失焦后关闭",
        toggle(
            cx,
            ("search.hideOnBlur", 0),
            s.hide_on_blur,
            disabled,
            |value, view, cx| view.change(|s| s.search.hide_on_blur = value, cx),
        ),
    );
    row(element, "Toggle Search", hotkey_input(view, cx, disabled))
}

fn capture_page(
    mut element: gpui::Div,
    view: &mut SettingsView,
    disabled: bool,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let c = view.draft.capture.clone();
    for (label, enabled, edit) in [
        ("复制到剪贴板", c.copy_to_clipboard, 0),
        ("保存到文件", c.save_to_file, 1),
        ("包含鼠标指针", c.include_cursor, 2),
        ("自动识别窗口", c.auto_detect_window, 3usize),
    ] {
        element = row(
            element,
            label,
            toggle(
                cx,
                ("capture.toggle", edit),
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
        );
    }
    row(element, "Screenshot", hotkey_input(view, cx, disabled))
}

fn row(element: gpui::Div, label: &str, control: impl IntoElement) -> gpui::Div {
    element.child(
        div()
            .w_full()
            .min_h(px(56.))
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .rounded(px(layout::RADIUS_SMALL))
            .bg(rgb(colors::CARD.to_rgb_u32()))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(colors::TEXT.to_rgb_u32()))
                    .child(label.to_owned()),
            )
            .child(control),
    )
}

fn toggle<T>(
    cx: &mut Context<SettingsView>,
    id: (&'static str, usize),
    enabled: bool,
    disabled: bool,
    edit: T,
) -> impl IntoElement
where
    T: Fn(bool, &mut SettingsView, &mut Context<SettingsView>) + 'static,
{
    let id: gpui::ElementId = id.into();
    let track = if enabled {
        colors::ACCENT
    } else {
        colors::TRACK
    };
    let knob_x = if enabled { px(22.) } else { px(4.) };
    div()
        .id(id)
        .w(px(42.))
        .h(px(24.))
        .flex_shrink_0()
        .rounded_full()
        .relative()
        .cursor_pointer()
        .bg(rgb(track.to_rgb_u32()))
        .on_click(cx.listener(move |view, _, _, cx| {
            if !disabled {
                edit(!enabled, view, cx);
            }
        }))
        .child(
            div()
                .absolute()
                .left(knob_x)
                .top(px(3.))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .bg(rgb(colors::TEXT.to_rgb_u32())),
        )
}

fn choice_row<T: Copy + PartialEq + 'static, F>(
    cx: &mut Context<SettingsView>,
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
    let id: gpui::ElementId = id.to_owned().into();
    let label: SharedString = label.to_owned().into();
    let mut button = div()
        .id(id)
        .min_w(px(180.))
        .h_9()
        .px_3()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(layout::RADIUS_SMALL))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .cursor_pointer()
        .child(div().text_sm().child(label))
        .child(
            div()
                .text_xs()
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child("▾ 点击切换"),
        );
    if !disabled {
        button = button.on_click(cx.listener(move |view, _, _, cx| {
            edit(next, view, cx);
        }));
    }
    button
}

fn number_stepper<T>(
    cx: &mut Context<SettingsView>,
    id: (&'static str, usize),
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
    let mut minus = div()
        .id(decrement_id)
        .w_8()
        .h_8()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .rounded(px(layout::RADIUS_SMALL))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .child("−");
    let mut plus = div()
        .id(increment_id)
        .w_8()
        .h_8()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .rounded(px(layout::RADIUS_SMALL))
        .bg(rgb(colors::FIELD.to_rgb_u32()))
        .child("+");
    if !disabled {
        let minus_edit = edit.clone();
        minus = minus.on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
            let mut errors = Vec::new();
            let step = numeric_step(event.modifiers().shift);
            let next = clamp_value(value.saturating_sub(step), min, max, "value", &mut errors);
            minus_edit(next, view, cx);
        }));
        let plus_edit = edit.clone();
        plus = plus.on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
            let mut errors = Vec::new();
            let step = numeric_step(event.modifiers().shift);
            let next = clamp_value(value.saturating_add(step), min, max, "value", &mut errors);
            plus_edit(next, view, cx);
        }));
    }
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(minus)
        .child(
            div()
                .w_16()
                .text_center()
                .font_family("Consolas")
                .child(value.to_string()),
        )
        .child(plus)
        .child(
            div()
                .text_xs()
                .text_color(rgb(colors::MUTED.to_rgb_u32()))
                .child(format!("{min}–{max} · ±10 / Shift ±100")),
        )
}

fn numeric_step(shift: bool) -> u32 {
    if shift {
        100
    } else {
        10
    }
}

fn hotkey_input(
    view: &SettingsView,
    cx: &mut Context<SettingsView>,
    disabled: bool,
) -> impl IntoElement {
    let field = field_for_page(view.page);
    HotkeyInput {
        view: cx.entity().downgrade(),
        field,
        text: view.text.clone(),
        focused: view.field == field,
        disabled,
        focus: view.focus.clone(),
    }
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

struct SaveOutcome {
    error: Option<String>,
    draft_replaced: bool,
}

fn complete_save(
    page: SettingsPage,
    before: &mut Option<SettingsState>,
    draft: &mut SettingsState,
    result: Result<(), String>,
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
                draft_replaced: false,
            }
        }
        Err(error) => match refreshed {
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
                    draft_replaced: true,
                }
            }
            Some(Err(refresh_error)) => SaveOutcome {
                error: Some(format!(
                    "{error}；重新读取宿主设置失败：{refresh_error}。当前草稿未修改"
                )),
                draft_replaced: false,
            },
            None => SaveOutcome {
                error: Some(error),
                draft_replaced: false,
            },
        },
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
            Err("hotkey rebind failed".to_owned()),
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
            Err("update failed".to_owned()),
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
}
