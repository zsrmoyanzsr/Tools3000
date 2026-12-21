use gpui::{
    div, px, rgb, App, Bounds, Element, ElementId, InteractiveElement, LayoutId, ParentElement,
    Pixels, Styled, Window,
};

use super::window::SettingsView;
use crate::settings_model::SettingsPage;
use crate::theme::{colors, layout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InputField {
    Hotkey(SettingsPage),
}

/// A focusable text field registered with the platform IME through GPUI's
/// ElementInputHandler. Layout/painting stays in the regular GPUI element tree.
pub(super) struct HotkeyInput {
    pub view: gpui::WeakEntity<SettingsView>,
    pub field: Option<InputField>,
    pub text: String,
    pub focused: bool,
    pub disabled: bool,
    pub focus: gpui::FocusHandle,
}

impl Element for HotkeyInput {
    type RequestLayoutState = (gpui::Div, <gpui::Div as Element>::RequestLayoutState);
    type PrepaintState = <gpui::Div as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(gpui::ElementId::named_usize("settings-hotkey-input", 0))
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
        let mut field = div()
            .w(gpui::relative(0.62))
            .h_full()
            .px_3()
            .flex()
            .items_center()
            .rounded(px(layout::RADIUS_SMALL))
            .bg(rgb(colors::FIELD.to_rgb_u32()))
            .text_color(rgb(colors::TEXT.to_rgb_u32()))
            .text_sm()
            .font_family("Consolas")
            .child(self.text.clone());
        if self.focused {
            field = field
                .border_1()
                .border_color(rgb(colors::ACCENT.to_rgb_u32()));
        }
        if !self.disabled {
            if let (Some(view), Some(field_id)) = (self.view.upgrade(), self.field) {
                let focus = self.focus.clone();
                field = field.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    view.update(cx, |view, cx| view.begin_edit(field_id, window, cx));
                    window.focus(&focus, cx);
                });
            }
        }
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
        <gpui::Div as Element>::prepaint(
            &mut layout.0,
            global_id,
            inspector_id,
            bounds,
            &mut layout.1,
            window,
            cx,
        )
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
        layout.0.paint(
            global_id,
            inspector_id,
            bounds,
            &mut layout.1,
            prepaint,
            window,
            cx,
        );
        if self.focused {
            if let (Some(view), Some(_)) = (self.view.upgrade(), self.field) {
                view.update(cx, |view, _| view.set_input_bounds(bounds));
                window.handle_input(
                    &self.focus,
                    gpui::ElementInputHandler::new(bounds, view),
                    cx,
                );
            }
        }
    }
}
