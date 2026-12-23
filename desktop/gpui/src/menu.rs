//! The one menu look: each section of rows its own card, 3 px apart, round
//! at the stack's ends and tight between, with an icon on every row. Menus
//! fade in rising 6 px over 120 ms and leave in 80 ms.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{div, px, Animation, AnimationExt, AnyElement, Div, ElementId, FontWeight, SharedString, Stateful};

use crate::i18n::UiLayout;
use crate::palette::Palette;

pub const IN_MS: u64 = 200;
pub const OUT_MS: u64 = 80;
const OUTER: f32 = 20.0;
const INNER: f32 = 6.0;

/// A number for each menu shown, so each one plays its own entrance.
pub fn serial() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One row; the caller adds its click and focus.
pub fn row(id: impl Into<ElementId>, label: SharedString, icon: Option<&'static str>, keys: Option<String>, enabled: bool, p: &Palette) -> Stateful<Div> {
    let group = SharedString::from(format!("menu-row-{label}"));
    let (hover, primary) = (p.surface_high.blend(Palette::alpha(p.text, 0.09)), p.primary);
    div()
        .id(id)
        .group(group.clone())
        .flex_none()
        .ui_row()
        .items_center()
        .gap(px(13.0))
        .h(px(44.0))
        .px(px(14.0))
        .rounded(px(13.0))
        .whitespace_nowrap()
        .text_size(crate::theme::ui(crate::theme::MENU))
        .font_weight(FontWeight(500.0))
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
        .when_some(icon, |d, name| {
            d.child(
                crate::chrome::icon(name, 22.0)
                    .flex_none()
                    .text_color(p.muted)
                    .when(enabled, |svg| svg.group_hover(group, move |s| s.text_color(primary))),
            )
        })
        .child(div().flex_1().child(label))
        .when_some(keys, |d, keys| d.child(div().flex_none().pl(px(10.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(keys)))
}

/// The cards for `groups` of rows, under one shadow.
pub fn stack(groups: Vec<Vec<AnyElement>>, p: &Palette) -> Div {
    let count = groups.len();
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .rounded(px(OUTER))
        .shadow(Palette::drop_shadow(10.0, 30.0, 0.38))
        .text_color(p.text)
        .children(groups.into_iter().enumerate().map(|(index, rows)| {
            let top = px(if index == 0 { OUTER } else { INNER });
            let bottom = px(if index + 1 == count { OUTER } else { INNER });
            div().flex().flex_col().flex_none().p(px(5.0)).bg(p.surface_high).rounded_t(top).rounded_b(bottom).children(rows)
        }))
}

/// `menu` arriving, or leaving once `leaving`.
pub fn moving<E: IntoElement + Styled + 'static>(menu: E, serial: u64, leaving: bool) -> AnyElement {
    if !crate::theme::expressive() {
        return menu.into_any_element();
    }
    let (ms, key) = if leaving { (OUT_MS, serial * 2 + 1) } else { (IN_MS, serial * 2) };
    let animation = Animation::new(Duration::from_millis(ms));
    menu.with_animation(("menu", key), animation, move |menu, delta| {
        // In: up to its place and a little past it. Out: straight back.
        let (shown, rise) = if leaving {
            let gone = crate::motion::emphasized_decelerate(delta);
            (1.0 - gone, 6.0 * gone)
        } else {
            (crate::motion::emphasized_decelerate(delta), 10.0 * (1.0 - crate::motion::spring(delta)))
        };
        menu.opacity(shown).mt(px(rise))
    })
    .into_any_element()
}
