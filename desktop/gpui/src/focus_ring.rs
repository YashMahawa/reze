//! Settings › Accessibility › Strong focus rings, as GTK's `settings.rs`
//! (`scale_css`): with the switch on, whatever holds focus wears a 3 px,
//! fully opaque accent outline. Material controls (buttons, switches,
//! sliders, checkboxes, menus) draw their own keyboard ring, coloured from
//! the theme (`material.rs` makes it the accent). Reze's own controls add
//! `ring`/`field` as the last child of the box that shows them.
use gpui::{canvas, px, App, Bounds, Entity, FocusHandle, Focusable, Hsla, InteractiveElement, IntoElement, MouseButton, Pixels, Styled, Window};

use crate::text_field::TextField;

/// GTK's `outline: 3px`.
const WIDTH: f32 = 3.0;

/// When a ring shows, as GTK's selectors: `entry:focus-within` (whenever
/// the field has focus) or `*:focus:focus-visible` (focus reached or used
/// from the keyboard).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When {
    Focused,
    Keyboard,
}

/// Whether the ring is drawn.
fn shows(strong: bool, focused: bool, keyboard: bool, when: When) -> bool {
    strong && focused && (when == When::Focused || keyboard)
}

/// An overlay ring for a box (made `relative`) that holds `focus`: `offset`
/// px outside its edge (GTK's `outline-offset`; 0 hugs the inside of the
/// edge, for boxes whose parent clips), with corners `radius` px plus the
/// offset. It takes no space and no clicks, so nothing moves when it shows.
/// The setting and the focus are read when painting.
pub fn ring(focus: FocusHandle, when: When, color: Hsla, radius: f32, offset: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if shows(crate::theme::strong_focus(), focus.is_focused(window), window.last_input_was_keyboard(), when) {
                window.paint_quad(
                    gpui::fill(bounds, gpui::transparent_black())
                        .corner_radii(px(radius + offset.max(0.0)))
                        .border_widths(px(WIDTH))
                        .border_color(color),
                );
            }
        },
    )
    .absolute()
    .top(px(-offset))
    .bottom(px(-offset))
    .left(px(-offset))
    .right(px(-offset))
}

/// The ring for the box a text field sits in (GTK: `entry:focus-within {
/// outline: 3px solid @smd_accent; outline-offset: 1px }`), in the field's
/// accent. `radius` is the box's corner radius.
pub fn field(field: &Entity<TextField>, radius: f32, cx: &App) -> impl IntoElement {
    let field = field.read(cx);
    ring(field.focus_handle(cx), When::Focused, field.accent, radius, 1.0)
}

/// The inner ring a keyboard-focused row or pill wears: GTK's default
/// focus outline (2 px, a little translucent), or 3 px fully opaque with
/// Strong focus rings, as `ring`. Inset, so a clipping parent never cuts it.
fn key_ring(color: Hsla) -> gpui::BoxShadow {
    let strong = crate::theme::strong_focus();
    let mut color = color;
    if !strong {
        color.a *= 0.75;
    }
    gpui::BoxShadow::new(px(0.0), px(0.0), color).spread_radius(px(if strong { WIDTH } else { 2.0 })).inset()
}

/// Keyboard reach for Reze's own clickable rows and pills, which GTK
/// builds from buttons and list rows: a `Tab` stop in layout order, Enter
/// and Space activate it (gpui turns them into the element's `on_click`
/// once it holds focus), and a ring while the keyboard brought focus there.
/// The element needs an id: gpui keeps its focus handle by id.
pub trait KeyFocus: InteractiveElement + Sized {
    /// A click focuses it too, as a GTK button.
    fn key_focus(self, color: Hsla) -> Self {
        self.tab_index(0).focus_visible(move |style| style.shadow(vec![key_ring(color)]))
    }

    /// Only the keyboard focuses it: a click leaves focus where it was, so
    /// the page's tabs, modes and outline keep the note taking typing.
    fn key_focus_keeping(self, color: Hsla) -> Self {
        self.key_focus(color).on_mouse_down(MouseButton::Left, |_, window: &mut Window, _: &mut App| window.prevent_default())
    }
}

impl<E: InteractiveElement> KeyFocus for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_only_with_the_setting_and_focus() {
        for when in [When::Focused, When::Keyboard] {
            assert!(!shows(false, true, true, when), "setting off");
            assert!(!shows(true, false, true, when), "not focused");
            assert!(shows(true, true, true, when));
        }
        // Fields ring on any focus; other controls only from the keyboard.
        assert!(shows(true, true, false, When::Focused));
        assert!(!shows(true, true, false, When::Keyboard));
    }
}
