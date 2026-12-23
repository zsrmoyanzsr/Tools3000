//! Shared GPUI UI kit: motion, scrollbars and monochrome chrome icons.
//!
//! The helpers here are deliberately pure/render-only so window modules can
//! own their interaction state while sharing the same visual language.

use std::time::Duration;

use gpui::{
    div, ease_in_out, ease_out_quint, px, rgb, Animation, AnimationExt, AnyElement, ElementId,
    InteractiveElement, IntoElement, ParentElement, Styled,
};

use crate::theme::{palette, typography};

pub const SCROLLBAR_TRACK_WIDTH: f32 = 8.0;
pub const SCROLLBAR_THUMB_WIDTH: f32 = 5.0;
pub const SCROLLBAR_MIN_THUMB: f32 = 36.0;
pub const SCROLLBAR_THUMB_INSET: f32 = 1.5;
/// Pointer hit area (in DIP) measured from the right edge of a scrollable list.
pub const SCROLLBAR_HIT_WIDTH: f32 = 18.0;

pub const SHOW_ANIM_MS: u64 = 220;
pub const TOGGLE_ANIM_MS: u64 = 140;
pub const STAGGER_ANIM_MS: u64 = 360;
pub const STAGGER_STEP_MS: u64 = 28;
pub const STAGGER_MAX_STEPS: usize = 6;
pub const PAGE_ANIM_MS: u64 = 200;
pub const POP_ANIM_MS: u64 = 180;
pub const SPINNER_PERIOD_MS: u64 = 900;
pub const SHIMMER_PERIOD_MS: u64 = 1300;

/// Monochrome Segoe MDL2 Assets glyphs used by GPUI chrome.
pub mod icons {
    pub const SEARCH: &str = "\u{E721}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const CLIPBOARD: &str = "\u{E77F}";
    pub const CAMERA: &str = "\u{E722}";
    pub const POWER: &str = "\u{E7E8}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CLOSE: &str = "\u{E711}";
    pub const PIN: &str = "\u{E718}";
    pub const DELETE: &str = "\u{E74D}";
    pub const COPY: &str = "\u{E8C8}";
    pub const OPEN_LOCATION: &str = "\u{E838}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const CHECK: &str = "\u{E73E}";
    pub const GLOBE: &str = "\u{E774}";
    pub const LINK: &str = "\u{E71B}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const IMAGE: &str = "\u{E91B}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const APP: &str = "\u{E71D}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const INFO: &str = "\u{E946}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const COLOR: &str = "\u{E790}";
    pub const SAVE: &str = "\u{E74E}";
    pub const MORE: &str = "\u{E712}";
    pub const FOLDER: &str = "\u{E8B7}";
}

/// Renders a monochrome chrome icon from the Windows icon-font stack.
pub fn icon(glyph: &'static str, size: f32, color: gpui::Rgba) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .font(typography::icon_font())
        .text_size(px(size * 0.86))
        .line_height(px(size))
        .text_color(color)
        .child(glyph)
        .into_any_element()
}

/// Computed vertical scrollbar thumb geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    pub thumb_top: f32,
    pub thumb_height: f32,
    pub max_scroll: f32,
}

/// Computes the thumb for a vertical scrollbar.
///
/// `offset`, `viewport_height` and `content_height` must use the same unit
/// (rows or pixels); `track_height` is in DIP.
pub fn vertical_scrollbar(
    track_height: f32,
    viewport_height: f32,
    content_height: f32,
    offset: f32,
) -> Option<ScrollbarGeometry> {
    if !(track_height > 0.0) || !(viewport_height > 0.0) || !(content_height > viewport_height) {
        return None;
    }
    let max_scroll = content_height - viewport_height;
    let clamped = offset.clamp(0.0, max_scroll);
    let thumb_height = (track_height * viewport_height / content_height)
        .max(SCROLLBAR_MIN_THUMB.min(track_height))
        .min(track_height);
    let travel = (track_height - thumb_height).max(0.0);
    let thumb_top = if max_scroll > 0.0 {
        travel * (clamped / max_scroll)
    } else {
        0.0
    };
    Some(ScrollbarGeometry {
        thumb_top,
        thumb_height,
        max_scroll,
    })
}

/// Maps a pointer position inside the track to a content offset while dragging.
pub fn scrollbar_drag_offset(
    pointer_y: f32,
    grab_offset: f32,
    track_height: f32,
    thumb_height: f32,
    max_scroll: f32,
) -> f32 {
    let travel = (track_height - thumb_height).max(0.0);
    if travel <= 0.0 || max_scroll <= 0.0 {
        return 0.0;
    }
    let top = (pointer_y - grab_offset).clamp(0.0, travel);
    (top / travel) * max_scroll
}

/// Renders a slim overlay scrollbar. The parent must be `relative()` and the
/// scrollbar is expected to sit inside a fixed-height clipping container.
pub fn render_scrollbar(
    id: &'static str,
    geometry: ScrollbarGeometry,
    track_height: f32,
    active: bool,
) -> AnyElement {
    let pal = palette();
    div()
        .id(id)
        .absolute()
        .top(px(0.0))
        .right(px(2.0))
        .w(px(SCROLLBAR_TRACK_WIDTH))
        .h(px(track_height))
        .rounded_full()
        .bg(rgb(pal.scrollbar_track.to_rgb_u32()))
        .child(
            div()
                .absolute()
                .left(px(SCROLLBAR_THUMB_INSET))
                .top(px(geometry.thumb_top))
                .w(px(SCROLLBAR_THUMB_WIDTH))
                .h(px(geometry.thumb_height))
                .rounded_full()
                .bg(rgb(if active {
                    pal.scrollbar_thumb_hover.to_rgb_u32()
                } else {
                    pal.scrollbar_thumb.to_rgb_u32()
                })),
        )
        .into_any_element()
}

/// Slight overshoot ease-out for springy pop-in motion.
pub fn ease_out_back(delta: f32) -> f32 {
    const C1: f32 = 1.4;
    const C3: f32 = C1 + 1.0;
    let x = delta.clamp(0.0, 1.0) - 1.0;
    1.0 + C3 * x * x * x + C1 * x * x
}

/// Builds a unique element id for generated lists (generation + row index).
pub fn generated_id(prefix: &'static str, generation: u64, index: usize) -> ElementId {
    ElementId::named_usize(format!("{prefix}-{generation}"), index)
}

/// Cubic ease-out show animation shared by the floating GPUI windows.
pub fn show_animation() -> Animation {
    Animation::new(Duration::from_millis(SHOW_ANIM_MS)).with_easing(ease_out_quint())
}

/// Short springy transition used for toggle knobs and selection changes.
pub fn toggle_animation() -> Animation {
    Animation::new(Duration::from_millis(TOGGLE_ANIM_MS)).with_easing(ease_out_back)
}

/// Looping ease-in-out animation used by spinners and shimmer bars.
pub fn loop_animation(period_ms: u64) -> Animation {
    Animation::new(Duration::from_millis(period_ms))
        .repeat()
        .with_easing(ease_in_out)
}

/// Wraps a root element in the shared window show transition.
///
/// `generation` must change each time the window is shown so GPUI replays the
/// animation instead of treating it as the same element.
pub fn animate_show<E>(generation: u64, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            ("gpui-window-show", generation),
            show_animation(),
            |el, delta| el.opacity(delta),
        )
        .into_any_element()
}

/// Like [`animate_show`] but also lifts the element as it fades in with a
/// subtle springy overshoot.
pub fn animate_show_slide<E>(generation: u64, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            ("gpui-window-show-slide", generation),
            Animation::new(Duration::from_millis(SHOW_ANIM_MS)),
            |el, delta| {
                let fade = (1.0 - (1.0 - delta).powi(3)).clamp(0.0, 1.0);
                let settle = ease_out_back(delta);
                let offset = (1.0 - settle) * 14.0;
                el.opacity(fade).relative().top(px(offset))
            },
        )
        .into_any_element()
}

/// Horizontal slide variant for side preview panels entering from the right.
pub fn animate_show_slide_x<E>(generation: u64, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            ("gpui-window-show-slide-x", generation),
            Animation::new(Duration::from_millis(SHOW_ANIM_MS)),
            |el, delta| {
                let fade = (1.0 - (1.0 - delta).powi(3)).clamp(0.0, 1.0);
                let settle = ease_out_back(delta);
                let offset = (1.0 - settle) * 14.0;
                el.opacity(fade).relative().left(px(offset))
            },
        )
        .into_any_element()
}

/// Fraction of the stagger animation a row waits before starting.
pub fn row_enter_delay_fraction(index: usize) -> f32 {
    let steps = index.min(STAGGER_MAX_STEPS) as f32;
    (steps * STAGGER_STEP_MS as f32 / STAGGER_ANIM_MS as f32).min(0.55)
}

/// Staggered fade + rise entrance for result/list rows.
///
/// Pass an id that includes the list generation so a fresh result set replays
/// the cascade; later rows start slightly later and settle first.
pub fn animate_row_enter<E>(id: impl Into<ElementId>, index: usize, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    let delay = row_enter_delay_fraction(index);
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(STAGGER_ANIM_MS)),
            move |el, delta| {
                let local = if delay >= 1.0 {
                    1.0
                } else {
                    ((delta - delay) / (1.0 - delay)).clamp(0.0, 1.0)
                };
                let eased = 1.0 - (1.0 - local).powi(5);
                el.opacity(eased).relative().top(px((1.0 - eased) * 10.0))
            },
        )
        .into_any_element()
}

/// Grows an absolutely positioned selection accent bar from its centre.
///
/// `base_inset` is the resting top/bottom inset and `grow` the extra inset the
/// bar starts from before settling.
pub fn animate_selection_bar<E>(
    id: impl Into<ElementId>,
    base_inset: f32,
    grow: f32,
    element: E,
) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(TOGGLE_ANIM_MS)).with_easing(ease_out_quint()),
            move |el, delta| {
                let eased = delta.clamp(0.0, 1.0);
                let inset = (1.0 - eased) * grow;
                el.opacity(eased)
                    .top(px(base_inset + inset))
                    .bottom(px(base_inset + inset))
            },
        )
        .into_any_element()
}

/// Fade + lift for a page body when switching settings pages.
pub fn animate_page_enter<E>(id: impl Into<ElementId>, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(PAGE_ANIM_MS)).with_easing(ease_out_quint()),
            |el, delta| {
                let eased = delta.clamp(0.0, 1.0);
                el.opacity(eased).relative().top(px((1.0 - eased) * 10.0))
            },
        )
        .into_any_element()
}

/// Fade + slight drop-in with overshoot for popovers and menus.
pub fn animate_pop<E>(id: impl Into<ElementId>, element: E) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(POP_ANIM_MS)),
            |el, delta| {
                let fade = (1.0 - (1.0 - delta).powi(3)).clamp(0.0, 1.0);
                let settle = ease_out_back(delta);
                let offset = (1.0 - settle) * 8.0;
                el.opacity(fade).relative().top(px(offset))
            },
        )
        .into_any_element()
}

/// Three-dot pulsing spinner used by loading states.
pub fn spinner(size: f32) -> AnyElement {
    let pal = palette();
    let dot = (size * 0.24).max(4.0);
    div()
        .flex()
        .items_center()
        .gap(px(dot * 0.7))
        .h(px(size))
        .children((0..3).map(|index| {
            div()
                .size(px(dot))
                .rounded_full()
                .bg(rgb(pal.accent.to_rgb_u32()))
                .with_animation(
                    ("gpui-spinner-dot", index as usize),
                    loop_animation(SPINNER_PERIOD_MS),
                    move |el, delta| {
                        let phase = (delta + index as f32 / 3.0) % 1.0;
                        let pulse = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                        el.opacity(0.25 + 0.75 * pulse)
                    },
                )
        }))
        .into_any_element()
}

/// Rounded shimmer placeholder used for loading rows/cards.
pub fn loading_shimmer(id: &'static str, width: f32, height: f32) -> AnyElement {
    let pal = palette();
    let highlight = (width * 0.4).max(24.0);
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .bg(rgb(pal.field.to_rgb_u32()))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .h_full()
                .w(px(highlight))
                .rounded_full()
                .bg(rgb(pal.accent_soft.to_rgb_u32()))
                .with_animation(id, loop_animation(SHIMMER_PERIOD_MS), move |el, delta| {
                    el.left(px(-highlight + (width + highlight) * delta))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_hidden_when_content_fits() {
        assert!(vertical_scrollbar(300.0, 300.0, 300.0, 0.0).is_none());
        assert!(vertical_scrollbar(300.0, 300.0, 120.0, 0.0).is_none());
        assert!(vertical_scrollbar(0.0, 300.0, 600.0, 0.0).is_none());
    }

    #[test]
    fn scrollbar_thumb_tracks_offset_and_clamps() {
        let start = vertical_scrollbar(400.0, 200.0, 800.0, 0.0).unwrap();
        assert_eq!(start.thumb_height, 100.0);
        assert_eq!(start.thumb_top, 0.0);
        assert_eq!(start.max_scroll, 600.0);

        let middle = vertical_scrollbar(400.0, 200.0, 800.0, 300.0).unwrap();
        assert!((middle.thumb_top - 150.0).abs() < 1e-4);

        let end = vertical_scrollbar(400.0, 200.0, 800.0, 9999.0).unwrap();
        assert_eq!(end.thumb_top, 300.0);
    }

    #[test]
    fn scrollbar_thumb_has_minimum_height() {
        let geometry = vertical_scrollbar(400.0, 50.0, 100_000.0, 0.0).unwrap();
        assert_eq!(geometry.thumb_height, SCROLLBAR_MIN_THUMB);
    }

    #[test]
    fn scrollbar_drag_maps_track_to_content_offset() {
        assert_eq!(scrollbar_drag_offset(0.0, 0.0, 400.0, 100.0, 600.0), 0.0);
        assert_eq!(
            scrollbar_drag_offset(150.0, 0.0, 400.0, 100.0, 600.0),
            300.0
        );
        assert_eq!(
            scrollbar_drag_offset(500.0, 0.0, 400.0, 100.0, 600.0),
            600.0
        );
        assert_eq!(scrollbar_drag_offset(50.0, 0.0, 400.0, 400.0, 600.0), 0.0);
    }

    #[test]
    fn icon_glyphs_are_non_empty() {
        for glyph in [
            icons::SEARCH,
            icons::SETTINGS,
            icons::CLIPBOARD,
            icons::CAMERA,
            icons::POWER,
            icons::CHEVRON_DOWN,
            icons::CLOSE,
            icons::PIN,
            icons::DELETE,
            icons::COPY,
            icons::OPEN_LOCATION,
        ] {
            assert!(!glyph.is_empty());
        }
    }

    #[test]
    fn animation_durations_are_short_and_purposeful() {
        assert!(SHOW_ANIM_MS >= 120 && SHOW_ANIM_MS <= 240);
        assert!(TOGGLE_ANIM_MS >= 100 && TOGGLE_ANIM_MS <= 180);
        assert!(STAGGER_ANIM_MS >= 240 && STAGGER_ANIM_MS <= 480);
        assert!(PAGE_ANIM_MS >= 120 && PAGE_ANIM_MS <= 280);
        assert!(POP_ANIM_MS >= 120 && POP_ANIM_MS <= 240);
        assert!(SPINNER_PERIOD_MS >= 600 && SPINNER_PERIOD_MS <= 1500);
    }

    #[test]
    fn ease_out_back_starts_and_ends_at_rest_with_slight_overshoot() {
        assert!(ease_out_back(0.0).abs() < 1e-4);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-4);
        let peak = (0..=100)
            .map(|step| ease_out_back(step as f32 / 100.0))
            .fold(0.0_f32, f32::max);
        assert!(
            peak > 1.02 && peak < 1.15,
            "unexpected overshoot peak {peak}"
        );
    }

    #[test]
    fn row_enter_delays_are_staggered_and_capped() {
        assert_eq!(row_enter_delay_fraction(0), 0.0);
        assert!(row_enter_delay_fraction(1) > row_enter_delay_fraction(0));
        assert!(row_enter_delay_fraction(3) > row_enter_delay_fraction(2));
        assert_eq!(
            row_enter_delay_fraction(STAGGER_MAX_STEPS),
            row_enter_delay_fraction(50)
        );
        assert!(row_enter_delay_fraction(50) <= 0.55);
    }
}
