//! The connected button group: segments 2 px apart with 7 px inner corners,
//! the selected one a full pill that slides there on a spring, its corners
//! rounding off as it arrives. The segments note where they are as they are
//! laid out; one canvas under them paints every ground from that.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{canvas, fill, point, prelude::*, px, size, Bounds, Corners, Hsla, IntoElement, Pixels};

use crate::motion;

pub const GAP: f32 = 2.0;
const INNER: f32 = 7.0;

#[derive(Default)]
pub struct Group {
    /// Each segment's bounds, by its own number.
    places: Vec<Option<Bounds<Pixels>>>,
    active: Option<usize>,
    /// Where the slide under way started (left from the group's leftmost
    /// segment, width) and when.
    from: Option<(f32, f32, Instant)>,
    /// Where the pill was last painted.
    shown: (f32, f32),
}

pub type State = Rc<RefCell<Group>>;

/// Left and width `progress` of the way from `from` to `to`.
fn between(from: (f32, f32), to: (f32, f32), progress: f32) -> (f32, f32) {
    (from.0 + (to.0 - from.0) * progress, from.1 + (to.1 - from.1) * progress)
}

/// Note where segment `index` is (a child of that segment, which is
/// `relative`).
pub fn place(state: &State, index: usize) -> impl IntoElement {
    let state = state.clone();
    canvas(
        move |bounds, _, _| {
            let mut state = state.borrow_mut();
            if state.places.len() <= index {
                state.places.resize(index + 1, None);
            }
            state.places[index] = Some(bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The grounds of the segments numbered `shown` and the pill on `active`,
/// painted before them. GPUI lays every element out before painting any, so
/// their places are this frame's.
pub fn ground(state: &State, shown: Vec<usize>, active: usize, track: Hsla, pill: Hsla) -> impl IntoElement {
    let state = state.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let mut state = state.borrow_mut();
            let places: Vec<Bounds<Pixels>> = shown.iter().filter_map(|&at| state.places.get(at).copied().flatten()).collect();
            let Some(target) = state.places.get(active).copied().flatten() else { return };
            let Some(left) = places.iter().map(|bounds| bounds.left()).reduce(Pixels::min) else { return };
            let right = places.iter().map(|bounds| bounds.right()).fold(left, Pixels::max);
            let to = (f32::from(target.left() - left), f32::from(target.size.width));
            if state.active != Some(active) {
                // The first frame has nowhere to slide from.
                if state.active.is_some() && crate::theme::expressive() {
                    state.from = Some((state.shown.0, state.shown.1, Instant::now()));
                }
                state.active = Some(active);
            }
            let mut now = to;
            let mut round = 1.0;
            if let Some((from_left, width, start)) = state.from {
                let progress = start.elapsed().as_secs_f32() * 1000.0 / motion::MEDIUM as f32;
                if progress < 1.0 {
                    now = between((from_left, width), to, motion::spring(progress));
                    round = progress;
                    window.request_animation_frame();
                } else {
                    state.from = None;
                }
            }
            state.shown = now;
            // Under a resting pill there is no ground: its corners would show.
            let resting = state.from.is_none();
            for bounds in places.iter().filter(|bounds| !(resting && **bounds == target)) {
                let full = bounds.size.height / 2.0;
                let outer_left = if bounds.left() - left < px(0.5) { full } else { px(INNER) };
                let outer_right = if right - bounds.right() < px(0.5) { full } else { px(INNER) };
                window.paint_quad(fill(*bounds, track).corner_radii(Corners {
                    top_left: outer_left,
                    bottom_left: outer_left,
                    top_right: outer_right,
                    bottom_right: outer_right,
                }));
            }
            let bounds = Bounds::new(point(left + px(now.0), target.origin.y), size(px(now.1), target.size.height));
            let radius = px(INNER) + (target.size.height / 2.0 - px(INNER)) * round;
            window.paint_quad(fill(bounds, pill).corner_radii(radius));
        },
    )
    .absolute()
    .size_0()
}

/// `segment` shaped like its ground (round at the group's two ends, the small
/// radius inside), so a hover layer lies on it exactly.
pub fn shaped<E: gpui::Styled>(segment: E, index: usize, count: usize) -> E {
    let (mut left, mut right) = (index == 0, index + 1 == count);
    if crate::i18n::rtl() {
        std::mem::swap(&mut left, &mut right);
    }
    let end = |outer: bool| px(if outer { 999.0 } else { INNER });
    segment.rounded_tl(end(left)).rounded_bl(end(left)).rounded_tr(end(right)).rounded_br(end(right))
}

#[test]
fn the_pill_moves_and_resizes_together() {
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 0.0), (0.0, 60.0));
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 0.5), (50.0, 70.0));
    assert_eq!(between((0.0, 60.0), (100.0, 80.0), 1.0), (100.0, 80.0));
}
