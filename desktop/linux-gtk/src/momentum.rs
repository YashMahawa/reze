//! Scroll speed and kinetic momentum for panes that handle touchpad
//! scrolling themselves (to apply the scroll-speed setting).
//!
//! GTK's own kinetic deceleration only runs for the scrolled window's
//! controller; a pane that takes the touchpad deltas itself would stop dead
//! when the fingers lift. `Momentum` continues the glide from the lift-off
//! velocity with exponential friction, clamped at the ends (no overshoot or
//! bounce), and is cancelled by the next scroll, click or key.
use gtk::{glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The scroll speed setting as a factor (1.0 is 100%).
pub(super) fn speed() -> f64 {
    crate::fonts::ReadingFont::get().map_or(1.25, |font| font.touchpad_speed())
}

/// Snap a scroll speed (in percent) to the slider's steps: 5% up to 150%,
/// 25% above, so the high end moves in useful increments.
pub(super) fn snap_percent(value: f64) -> f64 {
    let value = value.clamp(MIN_PERCENT, MAX_PERCENT);
    if value <= 150.0 {
        (value / 5.0).round() * 5.0
    } else {
        ((value / 25.0).round() * 25.0).max(150.0)
    }
}

pub(super) const MIN_PERCENT: f64 = 50.0;
pub(super) const MAX_PERCENT: f64 = 500.0;

/// Friction per second: velocity falls to 1/e in 1/FRICTION s, as GTK's
/// kinetic scrolling.
const FRICTION: f64 = 4.0;
/// Below this speed (px/s) the glide ends.
const REST: f64 = 24.0;
/// The fastest glide, so a flick at 500% cannot fly a whole note away.
const MAX_VELOCITY: f64 = 12_000.0;

#[derive(Default)]
pub(super) struct Momentum {
    velocity: Cell<f64>,
    last: Cell<i64>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
}

impl Momentum {
    pub(super) fn new() -> Rc<Self> {
        Rc::default()
    }

    pub(super) fn stop(&self) {
        self.velocity.set(0.0);
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
    }

    /// Glide `step` (which moves the content by a delta and returns false
    /// once it hits an end) from `velocity` px/s, driven by `widget`'s
    /// frame clock.
    pub(super) fn start(
        self: &Rc<Self>,
        widget: &impl IsA<gtk::Widget>,
        velocity: f64,
        step: impl Fn(f64) -> bool + 'static,
    ) {
        self.stop();
        if !velocity.is_finite() || velocity.abs() < REST {
            return;
        }
        self.velocity.set(velocity.clamp(-MAX_VELOCITY, MAX_VELOCITY));
        self.last.set(0);
        let weak = Rc::downgrade(self);
        let id = widget.add_tick_callback(move |_, clock| {
            let Some(momentum) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let last = momentum.last.replace(now);
            if last == 0 {
                return glib::ControlFlow::Continue;
            }
            let dt = ((now - last) as f64 / 1_000_000.0).clamp(0.0, 0.05);
            let velocity = momentum.velocity.get();
            // Exact integral of v·e^(−kt) over the frame, so the distance
            // does not depend on the frame rate.
            let decay = (-FRICTION * dt).exp();
            let distance = velocity * (1.0 - decay) / FRICTION;
            let next = velocity * decay;
            momentum.velocity.set(next);
            if !step(distance) || next.abs() < REST {
                momentum.velocity.set(0.0);
                momentum.tick.take();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        self.tick.replace(Some(id));
    }
}

/// How long a touchpad scroll takes to catch up with the fingers (seconds).
///
/// A touchpad reports at its own rate (often 90 to 125 Hz), which is not the
/// display's. Moved by each report as it arrives, a 144 Hz page gets one
/// report in most frames and none in some, so it stands still for a frame
/// several times a second: a judder that 60 Hz hides (two or three reports in
/// every frame). Easing the reports out over the frames, as browsers do,
/// moves the page by nearly the same distance in each frame.
const PACE: f64 = 0.02;
/// Below this (pixels) the rest of a paced scroll is applied at once.
const PACE_REST: f64 = 0.25;

/// The part of `pending` pixels to move in a frame `dt` seconds long, and
/// what is left: exponential, so the result does not depend on the frame rate.
pub(super) fn paced(pending: f64, dt: f64) -> (f64, f64) {
    let moved = pending * (1.0 - (-dt.max(0.0) / PACE).exp());
    let rest = pending - moved;
    if rest.abs() < PACE_REST {
        (pending, 0.0)
    } else {
        (moved, rest)
    }
}

/// Touchpad scroll deltas applied on the frame clock (see [`PACE`]).
#[derive(Default)]
pub(super) struct Pacer {
    pending: Cell<f64>,
    last: Cell<i64>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
}

impl Pacer {
    pub(super) fn new() -> Rc<Self> {
        Rc::default()
    }

    /// Drop what is still to be scrolled.
    pub(super) fn stop(&self) {
        self.pending.set(0.0);
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
    }

    /// Scroll `delta` pixels over the next frames of `widget`, through
    /// `step` (which moves the content and returns false at an end).
    pub(super) fn add(
        self: &Rc<Self>,
        widget: &impl IsA<gtk::Widget>,
        delta: f64,
        step: impl Fn(f64) -> bool + 'static,
    ) {
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        // Not drawn (no frame clock): scroll at once.
        let Some(clock) = widget.frame_clock().filter(|_| widget.is_mapped()) else {
            self.stop();
            step(delta);
            return;
        };
        // A reversal starts from the fingers, not from the rest of the old way.
        let pending = self.pending.get();
        let pending = if pending * delta < 0.0 { 0.0 } else { pending };
        self.pending.set(pending + delta);
        if self.tick.borrow().is_some() {
            return;
        }
        self.last.set(clock.frame_time());
        let weak = Rc::downgrade(self);
        let id = widget.add_tick_callback(move |_, clock| {
            let Some(pacer) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let last = pacer.last.replace(now);
            let dt = ((now - last) as f64 / 1_000_000.0).clamp(0.0, 0.05);
            let (moved, rest) = paced(pacer.pending.get(), dt);
            pacer.pending.set(rest);
            let open = moved == 0.0 || step(moved);
            if !open || rest == 0.0 {
                pacer.pending.set(0.0);
                pacer.tick.take();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        self.tick.replace(Some(id));
    }
}

/// Move `adjustment` by `delta`, clamped; false once it is at an end.
pub(super) fn nudge(adjustment: &gtk::Adjustment, delta: f64) -> bool {
    let end = (adjustment.upper() - adjustment.page_size()).max(adjustment.lower());
    let value = (adjustment.value() + delta).clamp(adjustment.lower(), end);
    let moved = (value - adjustment.value()).abs() > 0.01;
    adjustment.set_value(value);
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Per-frame distance of a 125 Hz touchpad on a 144 Hz display, raw and paced.
    fn frames(paced_input: bool) -> Vec<f64> {
        let frame = 1.0 / 144.0;
        let report = 1.0 / 125.0;
        let (mut next_report, mut pending, mut out) = (0.0, 0.0, Vec::new());
        for n in 1..=288 {
            let now = f64::from(n) * frame;
            let mut arrived = 0.0;
            while next_report <= now {
                arrived += 10.0;
                next_report += report;
            }
            if paced_input {
                pending += arrived;
                let (moved, rest) = paced(pending, frame);
                pending = rest;
                out.push(moved);
            } else {
                out.push(arrived);
            }
        }
        out.split_off(72) // after the first half second
    }

    #[test]
    fn pacing_evens_out_a_touchpad_slower_than_the_display() {
        let spread = |values: &[f64]| {
            let max = values.iter().cloned().fold(f64::MIN, f64::max);
            let min = values.iter().cloned().fold(f64::MAX, f64::min);
            (max - min) / (values.iter().sum::<f64>() / values.len() as f64)
        };
        let raw = frames(false);
        // Raw: some frames get no report at all and stand still.
        assert!(raw.contains(&0.0));
        assert!(spread(&raw) >= 1.0);
        // Paced: every frame moves, within about a third of the mean.
        let even = frames(true);
        assert!(even.iter().all(|moved| *moved > 0.0));
        assert!(spread(&even) < 0.35, "spread {}", spread(&even));
        // Nothing is lost: the paced page goes as far as the fingers.
        let total = |v: &[f64]| v.iter().sum::<f64>();
        assert!((total(&even) - total(&raw)).abs() < 30.0);
    }

    #[test]
    fn a_paced_scroll_does_not_depend_on_the_frame_rate() {
        let run = |hz: f64| {
            let (mut pending, mut gone, mut t) = (100.0, 0.0, 0.0);
            while t < 0.03 {
                let (moved, rest) = paced(pending, 1.0 / hz);
                gone += moved;
                pending = rest;
                t += 1.0 / hz;
            }
            gone
        };
        assert!((run(60.0) - run(240.0)).abs() < 4.0, "{} vs {}", run(60.0), run(240.0));
        // It settles, with the last fraction of a pixel applied whole.
        assert_eq!(paced(0.2, 0.001), (0.2, 0.0));
    }

    #[test]
    fn speed_snaps_finely_near_100_and_coarsely_above() {
        assert_eq!(snap_percent(97.0), 95.0);
        assert_eq!(snap_percent(123.0), 125.0);
        assert_eq!(snap_percent(160.0), 150.0);
        assert_eq!(snap_percent(190.0), 200.0);
        assert_eq!(snap_percent(437.0), 425.0);
        assert_eq!(snap_percent(900.0), 500.0);
        assert_eq!(snap_percent(10.0), 50.0);
    }
}
