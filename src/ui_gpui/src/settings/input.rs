use std::ops::Range;

use gpui::{
    div, fill, point, prelude::FluentBuilder, px, rgb, rgba, App, Bounds, Element, ElementId,
    EntityInputHandler, InteractiveElement, LayoutId, ParentElement, Pixels, ShapedLine, Styled,
    TextAlign, TextRun, UnderlineStyle, Window,
};

use super::window::{SettingsView, HOTKEY_TEXT_INSET, INPUT_PADDING};
use crate::settings_model::SettingsPage;
use crate::theme::{layout, palette, typography};
use crate::ui_kit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InputField {
    Hotkey(SettingsPage),
    HotkeyEntry(usize),
    HotkeyName(&'static str),
    ExcludedApps,
}

pub(super) fn field_id(field: Option<InputField>) -> usize {
    match field {
        None => 0,
        Some(InputField::Hotkey(_)) => 1,
        Some(InputField::HotkeyEntry(index)) => 100 + index,
        Some(InputField::HotkeyName("Toggle Spotlight")) => 2,
        Some(InputField::HotkeyName(_)) => 3,
        Some(InputField::ExcludedApps) => 4,
    }
}

/// A focusable text field registered with the platform IME through GPUI's
/// ElementInputHandler. Layout/painting stays in the regular GPUI element tree.
pub(super) struct HotkeyInput {
    pub view: gpui::WeakEntity<SettingsView>,
    pub field: Option<InputField>,
    pub text: String,
    pub focused: bool,
    pub disabled: bool,
    pub has_error: bool,
    pub focus: gpui::FocusHandle,
}

impl Element for HotkeyInput {
    type RequestLayoutState = (gpui::Div, <gpui::Div as Element>::RequestLayoutState);
    type PrepaintState = (<gpui::Div as Element>::PrepaintState, Option<ShapedLine>);

    fn id(&self) -> Option<ElementId> {
        Some(gpui::ElementId::named_usize(
            "settings-hotkey-input",
            field_id(self.field),
        ))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        Some(std::panic::Location::caller())
    }

    fn request_layout(
        &mut self,
        global_id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let pal = palette();
        let mut field = div()
            .w_full()
            .h(px(36.))
            .px_3()
            .relative()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(layout::RADIUS_SMALL))
            .border_1()
            .border_color(rgb(if self.has_error {
                pal.danger_text.to_rgb_u32()
            } else {
                pal.hairline.to_rgb_u32()
            }))
            .bg(rgb(pal.field.to_rgb_u32()))
            .text_color(rgb(pal.text.to_rgb_u32()))
            .text_size(px(15.))
            .line_height(px(20.))
            .hover(|style| style.bg(rgb(pal.field_hover.to_rgb_u32())))
            .track_focus(&self.focus)
            .tab_stop(!self.disabled)
            .focus(|style| style.border_2().border_color(rgb(pal.accent.to_rgb_u32())))
            .when(self.disabled, |this| this.opacity(0.55).cursor_default());
        if self.focused {
            field = field.border_color(rgb(pal.accent.to_rgb_u32()));
        }
        if !self.disabled {
            if let (Some(view), Some(field_id)) = (self.view.upgrade(), self.field) {
                let focus = self.focus.clone();
                let scroll_view = self.view.clone();
                field = field
                    .on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
                        view.update(cx, |view, cx| {
                            view.begin_edit(field_id, window, cx);
                            if let Some(index) =
                                view.character_index_for_point(event.position, window, cx)
                            {
                                view.set_input_selection(index..index, window, cx);
                            }
                        });
                        window.focus(&focus, cx);
                    })
                    .on_scroll(move |event: &gpui::ScrollEvent, _, cx| {
                        if let Some(view) = scroll_view.upgrade() {
                            let delta = match event.delta {
                                // Positive GPUI deltas mean wheel-up/left; input_scroll grows to the right.
                                gpui::ScrollDelta::Pixels(delta) => -delta.x,
                                gpui::ScrollDelta::Lines(delta) => -px(delta.x * 24.0),
                            };
                            if delta != px(0.0) {
                                cx.stop_propagation();
                                let _ = view.update(cx, |view, cx| view.scroll_input(delta, cx));
                            }
                        }
                    });
            }
        }
        field = field.child(div().absolute().left(px(INPUT_PADDING)).top(px(10.)).child(
            ui_kit::icon(ui_kit::icons::KEYBOARD, 16., rgb(pal.muted.to_rgb_u32())),
        ));
        let (id, frame) =
            <gpui::Div as Element>::request_layout(&mut field, global_id, inspector_id, window, cx);
        (id, (field, frame))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let div_prepaint = <gpui::Div as Element>::prepaint(
            &mut layout.0,
            global_id,
            inspector_id,
            bounds,
            &mut layout.1,
            window,
            cx,
        );
        let Some(view) = self.view.upgrade() else {
            return (div_prepaint, None);
        };
        let (selection, marked) = {
            let view = view.read(cx);
            (view.selection.clone(), view.marked.clone())
        };
        let line = shape_input(window, &self.text, marked);
        let text_bounds = Bounds::new(
            point(bounds.left() + px(HOTKEY_TEXT_INSET), bounds.top()),
            gpui::size(
                (bounds.size.width - px(HOTKEY_TEXT_INSET + INPUT_PADDING)).max(px(1.0)),
                bounds.size.height,
            ),
        );
        let caret_byte = super::window::utf16_to_byte_for_input(&self.text, selection.end);
        let caret_x = line.x_for_index(caret_byte);
        let _ = view.update(cx, |view, _| {
            view.set_input_layout(text_bounds, line.clone(), caret_x)
        });
        (div_prepaint, Some(line))
    }

    fn paint(
        &mut self,
        global_id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (div_prepaint, line) = prepaint;
        layout.0.paint(
            global_id,
            inspector_id,
            bounds,
            &mut layout.1,
            div_prepaint,
            window,
            cx,
        );
        let Some(view) = self.view.upgrade() else {
            return;
        };
        let Some(line) = line.take() else { return };
        let text_bounds = Bounds::new(
            point(bounds.left() + px(HOTKEY_TEXT_INSET), bounds.top()),
            gpui::size(
                (bounds.size.width - px(HOTKEY_TEXT_INSET + INPUT_PADDING)).max(px(1.0)),
                bounds.size.height,
            ),
        );
        let (selection, scroll) = {
            let view = view.read(cx);
            (view.selection.clone(), view.input_scroll)
        };
        let pal = palette();
        let line_height = window.line_height();
        let origin = point(
            text_bounds.left() - px(scroll),
            bounds.top() + px((f32::from(bounds.size.height) - f32::from(line_height)) / 2.0),
        );
        window.with_content_mask(
            Some(gpui::ContentMask {
                bounds: text_bounds,
            }),
            |window| {
                if self.focused {
                    let start = super::window::utf16_to_byte_for_input(&self.text, selection.start);
                    let end = super::window::utf16_to_byte_for_input(&self.text, selection.end);
                    let start_x = line.x_for_index(start);
                    let end_x = line.x_for_index(end);
                    if selection.is_empty() {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + start_x, origin.y),
                                gpui::size(px(2.0), line_height),
                            ),
                            rgb(pal.accent.to_rgb_u32()),
                        ));
                    } else {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + start_x, origin.y),
                                gpui::size((end_x - start_x).max(px(1.0)), line_height),
                            ),
                            rgba(
                                (u32::from(pal.accent.r) << 24)
                                    | (u32::from(pal.accent.g) << 16)
                                    | (u32::from(pal.accent.b) << 8)
                                    | 0x55,
                            ),
                        ));
                    }
                }
                let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            },
        );
        if self.focused && !self.disabled {
            if self.field.is_some() {
                window.handle_input(
                    &self.focus,
                    gpui::ElementInputHandler::new(text_bounds, view),
                    cx,
                );
            }
        }
    }
}

fn shape_input(window: &Window, text: &str, marked: Option<Range<usize>>) -> ShapedLine {
    let color = gpui::Hsla::from(rgb(palette().text.to_rgb_u32()));
    let run = TextRun {
        len: text.len(),
        font: typography::font(gpui::FontWeight::NORMAL),
        color,
        ..Default::default()
    };
    let runs = marked
        .and_then(|range| {
            let start = super::window::utf16_to_byte_for_input(text, range.start);
            let end = super::window::utf16_to_byte_for_input(text, range.end);
            (start < end).then(|| {
                let mut runs = Vec::new();
                if start > 0 {
                    runs.push(TextRun {
                        len: start,
                        ..run.clone()
                    });
                }
                runs.push(TextRun {
                    len: end - start,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                });
                if end < text.len() {
                    runs.push(TextRun {
                        len: text.len() - end,
                        ..run.clone()
                    });
                }
                runs
            })
        })
        .unwrap_or_else(|| vec![run]);
    window
        .text_system()
        .shape_line(text.to_owned().into(), px(15.), &runs, None)
}
