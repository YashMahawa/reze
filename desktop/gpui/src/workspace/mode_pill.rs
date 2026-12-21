//! The mode switcher's one filled pill, sliding with a spring from the old
//! mode to the new (GTK `mode_switcher.rs`). The buttons note where they
//! are as they are laid out; the pill is painted under them from that.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{canvas, fill, point, prelude::*, px, size, Bounds, Hsla, IntoElement, Pixels};

use crate::motion;

#[derive(Default)]
pub struct ModePill {
    /// Each mode button's bounds in this frame.
    places: [Option<Bounds<Pixels>>; 4],
    active: Option<usize>,
    /// Where the slide under way started (left from the first button,
    /// width) and when.
    from: Option<(f32, f32, Instant)>,
    /// Where the pill was last painted.
    shown: (f32, f32),
}

/// Left and width `progress` of the way from `from` to `to`.
fn between(from: (f32, f32), to: (f32, f32), progress: f32) -> (f32, f32) {
    (from.0 + (to.0 - from.0) * progress, from.1 + (to.1 - from.1) * progress)
}

/// Note where button `index` is (a child of that button, which is
/// `relative`).
pub fn place(state: &Rc<RefCell<ModePill>>, index: usize) -> impl IntoElement {
    let state = state.clone();
    canvas(
        move |bounds, _, _| {
            if let Some(slot) = state.borrow_mut().places.get_mut(index) {
                *slot = Some(bounds);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The pill itself, painted before the buttons. GPUI lays every element
/// out before painting any, so their places are this frame's.
pub fn pill(state: &Rc<RefCell<ModePill>>, active: usize, color: Hsla) -> impl IntoElement {
    let state = state.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let mut state = state.borrow_mut();
            let (Some(Some(first)), Some(Some(target))) = (state.places.first().copied(), state.places.get(active).copied()) else {
                return;
            };
            let to = (f32::from(target.origin.x - first.origin.x), f32::from(target.size.width));
            if state.active != Some(active) {
                // The first frame has nowhere to slide from.
                if state.active.is_some() && crate::theme::expressive() {
                    state.from = Some((state.shown.0, state.shown.1, Instant::now()));
                }
                state.active = Some(active);
            }
            let mut now = to;
            if let Some((left, width, start)) = state.from {
                let progress = start.elapsed().as_secs_f32() * 1000.0 / motion::MEDIUM as f32;
                if progress < 1.0 {
                    now = between((left, width), to, motion::spring(progress));
                    window.request_animation_frame();
                } else {
                    state.from = None;
                }
            }
            state.shown = now;
            let bounds = Bounds::new(point(first.origin.x + px(now.0), target.origin.y), size(px(now.1), target.size.height));
            window.paint_quad(fill(bounds, color).corner_radii(target.size.height / 2.0));
        },
    )
    .absolute()
    .size_0()
}

#[test]
fn the_pill_moves_and_resizes_together() {
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 0.0), (0.0, 60.0));
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 0.5), (50.0, 70.0));
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 1.0), (100.0, 80.0));
}
