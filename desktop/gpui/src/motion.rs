//! Material 3 motion: the standard durations and easing curves (the same
//! tokens the Android app's Compose motion uses), so every transition
//! feels the same on each platform. With Expressive motion off, or the
//! desktop's reduced motion on, durations collapse to a quick fade.

/// Durations in milliseconds (M3 `short4`, `medium2`, `long2`).
pub const SHORT: u64 = 200;
pub const MEDIUM: u64 = 300;
#[allow(dead_code)]
pub const LONG: u64 = 500;

/// A cubic Bézier easing through (x1, y1) and (x2, y2), solved for x.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let sample = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    // Newton steps on x(s) = t, then y(s).
    let mut s = t;
    for _ in 0..8 {
        let x = sample(x1, x2, s) - t;
        let u = 1.0 - s;
        let dx = 3.0 * u * u * x1 + 6.0 * u * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
        if dx.abs() < 1e-5 {
            break;
        }
        s = (s - x / dx).clamp(0.0, 1.0);
    }
    sample(y1, y2, s)
}

/// M3 emphasized (0.2, 0, 0, 1).
pub fn emphasized(t: f32) -> f32 {
    bezier(0.2, 0.0, 0.0, 1.0, t)
}

/// M3 emphasized decelerate (0.05, 0.7, 0.1, 1): things arriving.
pub fn emphasized_decelerate(t: f32) -> f32 {
    bezier(0.05, 0.7, 0.1, 1.0, t)
}

/// M3 emphasized accelerate (0.3, 0, 0.8, 0.15): things leaving.
#[allow(dead_code)]
pub fn emphasized_accelerate(t: f32) -> f32 {
    bezier(0.3, 0.0, 0.8, 0.15, t)
}

/// M3 expressive spatial spring, approximated: a quick overshoot that
/// settles (Android's `MotionScheme.expressive()` fast spatial spring).
#[allow(dead_code)]
pub fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let damping = 0.72f32;
    let omega = 13.0f32;
    1.0 - (-damping * omega * t).exp() * ((omega * (1.0 - damping * damping).sqrt() * t).cos())
}

#[cfg(test)]
mod tests {
    #[test]
    fn curves_start_and_end_in_place() {
        for curve in [super::emphasized, super::emphasized_decelerate, super::emphasized_accelerate] {
            assert!(curve(0.0).abs() < 1e-3);
            assert!((curve(1.0) - 1.0).abs() < 1e-3);
        }
        assert!(super::spring(1.0) > 0.98);
    }
}

/// Preserve the former 60 Hz feel while keeping elapsed travel independent
/// of how many animation frames the compositor delivered.
pub fn scroll_step(position: f32, target: f32, seconds: f32) -> f32 {
    target + (position - target) * 0.78_f32.powf(seconds * 60.0)
}

#[test]
fn outline_motion_has_the_same_duration_at_high_refresh_rates() {
    for hz in [60, 120, 144, 165, 240] {
        let mut position = 0.0;
        for _ in 0..hz {
            let next = scroll_step(position, 1000.0, 0.2 / hz as f32);
            assert!(next >= position && next <= 1000.0);
            position = next;
        }
        assert!((position - scroll_step(0.0, 1000.0, 0.2)).abs() < 0.01);
    }
}
