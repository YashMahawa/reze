//! The one motion table every Reze desktop animates with: GTK's spring
//! (`linux-gtk/src/motion.rs`), so a pill, drawer or card moves the same
//! on Linux, Windows and macOS.

/// How long a spring runs before it lands exactly on its target.
pub const SPRING_SECONDS: f64 = 0.45;
/// Expressive motion: a damped spring that overshoots a little and settles.
const FREQUENCY: f64 = 19.75;
const DAMPING: f64 = 0.72;
/// Standard motion (Expressive motion off): ends in the same time, no overshoot.
pub const STANDARD_SECONDS: f64 = 0.3;

/// Progress from 0 to 1 after `elapsed` seconds of a spring (past 1 for a
/// moment, then back), exactly 1 from `SPRING_SECONDS` on.
pub fn spring(elapsed: f64) -> f64 {
    if elapsed >= SPRING_SECONDS {
        return 1.0;
    }
    let elapsed = elapsed.max(0.0);
    let damped = FREQUENCY * (1.0 - DAMPING * DAMPING).sqrt();
    let phase = damped * elapsed;
    let remaining = (-FREQUENCY * DAMPING * elapsed).exp()
        * (phase.cos() + FREQUENCY * DAMPING / damped * phase.sin());
    1.0 - remaining
}

/// Progress from 0 to 1 of standard motion: a cubic ease out.
pub fn standard(elapsed: f64) -> f64 {
    let t = (elapsed / STANDARD_SECONDS).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// The motion a setting asks for: spring when expressive, else standard.
pub fn progress(elapsed: f64, expressive: bool) -> f64 {
    if expressive { spring(elapsed) } else { standard(elapsed) }
}

/// Whether motion that started `elapsed` seconds ago has landed.
pub fn settled(elapsed: f64, expressive: bool) -> bool {
    elapsed >= if expressive { SPRING_SECONDS } else { STANDARD_SECONDS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_starts_overshoots_and_lands() {
        assert!(spring(0.0).abs() < 1e-9);
        let peak = (0..450).map(|ms| spring(ms as f64 / 1000.0)).fold(0.0, f64::max);
        assert!(peak > 1.0 && peak < 1.06, "{peak}");
        assert_eq!(spring(SPRING_SECONDS), 1.0);
    }

    #[test]
    fn standard_is_monotonic_and_lands() {
        let mut last = 0.0;
        for ms in 0..=300 {
            let value = standard(ms as f64 / 1000.0);
            assert!(value >= last);
            last = value;
        }
        assert_eq!(standard(STANDARD_SECONDS), 1.0);
    }
}
