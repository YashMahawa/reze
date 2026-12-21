//! Kinetic scrolling after a touchpad lift-off, as GTK's `momentum.rs`:
//! the glide continues from the lift-off velocity with exponential friction
//! (velocity falls to 1/e in 1/`FRICTION` s), capped at `MAX_VELOCITY`,
//! ending below `REST` or at either end of the page (no overshoot or
//! bounce). The next scroll, click or key cancels it.
//!
//! The lift-off velocity is GTK's `EventControllerScroll` estimate: the
//! deltas of the last `HISTORY` summed over the time they span
//! (`scroll_history_finish`).
//!
//! Lift-off itself: gpui 0.3 on Wayland drops `wl_pointer.axis_stop`, so
//! every touchpad event arrives as `TouchPhase::Moved`. A stream of pixel
//! deltas that pauses for `LIFT_GAP` has ended (libinput sends nothing
//! while the fingers rest, so a pause after slowing down leaves too little
//! velocity to glide). Where the platform reports `TouchPhase::Ended`, that
//! ends it at once.

use std::time::{Duration, Instant};

/// Friction per second (GTK's `FRICTION`).
pub const FRICTION: f32 = 4.0;
/// Below this speed (px/s) the glide ends (GTK's `REST`).
pub const REST: f32 = 24.0;
/// The fastest glide, so a flick at 500% cannot fly a whole note away
/// (GTK's `MAX_VELOCITY`).
pub const MAX_VELOCITY: f32 = 12_000.0;
/// The scroll history the lift-off velocity is taken from (GTK's
/// `SCROLL_CAPTURE_THRESHOLD_MS`).
pub const HISTORY: Duration = Duration::from_millis(150);
/// A touchpad stream silent this long has lifted off (see the module
/// notes). Touchpads report every 7 to 16 ms while the fingers move.
pub const LIFT_GAP: Duration = Duration::from_millis(48);
/// The longest frame a glide step covers (GTK clamps `dt` to 50 ms), so a
/// stalled frame does not throw the page.
const MAX_STEP: f32 = 0.05;

/// macOS glides by itself: AppKit sends its momentum phase as further
/// scroll events, so a glide of ours would run twice.
pub const ENABLED: bool = !cfg!(target_os = "macos");

/// Recent touchpad deltas (already scaled by the scroll speed) and when
/// they came.
#[derive(Default, Debug, Clone)]
pub struct Tracker {
    samples: Vec<(Instant, f32)>,
}

impl Tracker {
    /// Record `delta` at `at`. A pause past `LIFT_GAP` began a new gesture.
    pub fn push(&mut self, at: Instant, delta: f32) {
        if self.samples.last().is_some_and(|(last, _)| at.saturating_duration_since(*last) > LIFT_GAP) {
            self.samples.clear();
        }
        self.samples.retain(|(time, _)| at.saturating_duration_since(*time) <= HISTORY);
        self.samples.push((at, delta));
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// The velocity (px/s) of the recorded stream: GTK's estimate, the sum
    /// of the deltas over the time from the first to the last; zero with
    /// fewer than two moments to measure between.
    pub fn velocity(&self) -> f32 {
        let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) else { return 0.0 };
        let span = last.0.saturating_duration_since(first.0).as_secs_f32();
        if span <= 0.0 {
            return 0.0;
        }
        self.samples.iter().map(|(_, delta)| delta).sum::<f32>() / span
    }
}

/// A glide in flight: its velocity (px/s, in scroll-delta direction) and
/// the moment it last moved.
#[derive(Debug, Clone, Copy)]
pub struct Glide {
    velocity: f32,
    last: Instant,
}

impl Glide {
    /// A glide from `velocity` px/s, or none when it is too slow to see.
    pub fn start(velocity: f32, now: Instant) -> Option<Self> {
        if !velocity.is_finite() || velocity.abs() < REST {
            return None;
        }
        Some(Self { velocity: velocity.clamp(-MAX_VELOCITY, MAX_VELOCITY), last: now })
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Advance to `now`: the distance to move, and whether the glide goes
    /// on afterwards.
    pub fn advance(&mut self, now: Instant) -> (f32, bool) {
        let dt = now.saturating_duration_since(self.last).as_secs_f32().clamp(0.0, MAX_STEP);
        self.last = now;
        let (distance, next) = step(self.velocity, dt);
        self.velocity = next;
        (distance, next.abs() >= REST)
    }
}

/// One step of `dt` seconds from `velocity`: the exact integral of
/// v·e^(−kt) over the step (so the distance does not depend on the frame
/// rate), and the velocity after it.
pub fn step(velocity: f32, dt: f32) -> (f32, f32) {
    let decay = (-FRICTION * dt).exp();
    (velocity * (1.0 - decay) / FRICTION, velocity * decay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_travels_the_same_at_any_frame_rate() {
        for hz in [30.0f32, 60.0, 120.0, 144.0, 240.0] {
            let mut velocity = 3000.0;
            let mut travelled = 0.0;
            for _ in 0..(hz as usize) {
                let (distance, next) = step(velocity, 1.0 / hz);
                travelled += distance;
                velocity = next;
            }
            // One second: v0·(1 − e^−4)/4.
            let expected = 3000.0 * (1.0 - (-4.0f32).exp()) / 4.0;
            assert!((travelled - expected).abs() < 1.0, "{hz} Hz travelled {travelled}, expected {expected}");
            assert!((velocity - 3000.0 * (-4.0f32).exp()).abs() < 0.5);
        }
    }

    #[test]
    fn velocity_falls_to_one_over_e_in_a_quarter_second() {
        let (_, next) = step(1000.0, 1.0 / FRICTION);
        assert!((next - 1000.0 / std::f32::consts::E).abs() < 0.01);
    }

    #[test]
    fn a_glide_is_capped_and_ignores_a_crawl() {
        let now = Instant::now();
        assert!(Glide::start(REST * 0.5, now).is_none());
        assert!(Glide::start(f32::NAN, now).is_none());
        assert_eq!(Glide::start(50_000.0, now).unwrap().velocity(), MAX_VELOCITY);
        assert_eq!(Glide::start(-50_000.0, now).unwrap().velocity(), -MAX_VELOCITY);
    }

    #[test]
    fn a_glide_comes_to_rest() {
        let start = Instant::now();
        let mut glide = Glide::start(MAX_VELOCITY, start).unwrap();
        let mut frames = 0;
        let mut travelled = 0.0;
        loop {
            frames += 1;
            let (distance, more) = glide.advance(start + Duration::from_secs_f32(frames as f32 / 60.0));
            travelled += distance;
            if !more {
                break;
            }
            assert!(frames < 60 * 3, "a glide from the cap ends within ln(12000/24)/4 ≈ 1.55 s");
        }
        // Never further than v0/k, the whole integral.
        assert!(travelled < MAX_VELOCITY / FRICTION);
        assert!(travelled > MAX_VELOCITY / FRICTION * 0.95);
    }

    #[test]
    fn a_stalled_frame_moves_at_most_fifty_milliseconds() {
        let start = Instant::now();
        let mut glide = Glide::start(1000.0, start).unwrap();
        let (distance, _) = glide.advance(start + Duration::from_secs(2));
        assert!((distance - step(1000.0, 0.05).0).abs() < 1e-3);
    }

    #[test]
    fn lift_off_velocity_is_gtks_scroll_history_estimate() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        for frame in 0..5 {
            tracker.push(start + Duration::from_millis(frame * 10), 20.0);
        }
        // 100 px over the 40 ms from the first event to the last.
        assert!((tracker.velocity() - 2500.0).abs() < 0.5);
        tracker.clear();
        assert_eq!(tracker.velocity(), 0.0);
        tracker.push(start, 30.0);
        assert_eq!(tracker.velocity(), 0.0, "one event has no span");
    }

    #[test]
    fn old_deltas_and_earlier_gestures_are_forgotten() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        // A steady stream: only the last 150 ms count.
        for frame in 0..=30 {
            tracker.push(start + Duration::from_millis(frame * 10), if frame < 10 { 100.0 } else { 10.0 });
        }
        assert!((tracker.velocity() - 16.0 * 10.0 / 0.15).abs() < 1.0);
        // A pause past the lift gap starts a new gesture.
        tracker.push(start + Duration::from_millis(300) + LIFT_GAP * 2, -5.0);
        tracker.push(start + Duration::from_millis(310) + LIFT_GAP * 2, -5.0);
        assert!((tracker.velocity() - -1000.0).abs() < 0.5);
    }
}
