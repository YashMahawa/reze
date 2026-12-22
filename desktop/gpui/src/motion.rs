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
pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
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

/// Compose's pager spring (`spring(stiffness = StiffnessMediumLow)`, not
/// bouncy): `dt` seconds on from `away` of the target at `velocity`, how
/// far away it is then and how fast. Exact for any `dt`, so a new target
/// keeps the movement's speed.
pub fn pager_spring(away: f32, velocity: f32, dt: f32) -> (f32, f32) {
    const OMEGA: f32 = 20.0;
    let pull = velocity + OMEGA * away;
    let decay = (-OMEGA * dt).exp();
    ((away + pull * dt) * decay, (velocity - OMEGA * pull * dt) * decay)
}

#[test]
fn the_pager_spring_lands_without_bouncing_at_any_frame_rate() {
    let (mut away, mut velocity) = (-1.0, 0.0);
    for _ in 0..60 {
        (away, velocity) = pager_spring(away, velocity, 1.0 / 120.0);
        assert!(away <= 0.0 && velocity >= 0.0);
    }
    assert!(away > -0.001);
    let once = pager_spring(-1.0, 0.0, 0.1);
    let twice = pager_spring(-1.0, 0.0, 0.05);
    let twice = pager_spring(twice.0, twice.1, 0.05);
    assert!((once.0 - twice.0).abs() < 1e-4 && (once.1 - twice.1).abs() < 1e-3);
}

/// The disclosure chevron last flipped, so only it turns (rows rebuilt for
/// other reasons stay put).
static TURNED: std::sync::Mutex<Option<(u64, std::time::Instant)>> = std::sync::Mutex::new(None);

fn chevron_key(key: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// A click is about to open or close the chevron of `key`.
pub fn turned(key: impl std::hash::Hash) {
    *TURNED.lock().unwrap_or_else(|poison| poison.into_inner()) = Some((chevron_key(key), std::time::Instant::now()));
}

/// The chevron's turn from pointing down: none when open, a quarter towards
/// the text when closed.
fn chevron_angle(closed: bool, rtl: bool) -> f32 {
    match (closed, rtl) {
        (false, _) => 0.0,
        (true, false) => -std::f32::consts::FRAC_PI_2,
        (true, true) => std::f32::consts::FRAC_PI_2,
    }
}

/// A disclosure chevron that turns over 160 ms when it was just clicked
/// (GTK's `style.css`).
pub fn chevron(key: impl std::hash::Hash, closed: bool, color: gpui::Hsla) -> gpui::AnyElement {
    use gpui::{Animation, AnimationExt, IntoElement, Styled};
    let key = chevron_key(key);
    let rtl = crate::i18n::rtl();
    let turn = |angle: f32| gpui::Transformation::rotate(gpui::radians(angle));
    let to = chevron_angle(closed, rtl);
    let icon = gpui::svg().path("icons/CaretDown.svg").flex_none().size(gpui::px(16.0)).text_color(color);
    let recent = TURNED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .is_some_and(|(last, at)| last == key && at.elapsed().as_millis() < 400);
    if !recent || !crate::theme::expressive() {
        return icon.with_transformation(turn(to)).into_any_element();
    }
    let from = chevron_angle(!closed, rtl);
    icon.with_animation(("chevron", key.wrapping_mul(2) + u64::from(closed)), Animation::new(std::time::Duration::from_millis(160)).with_easing(emphasized), move |icon, delta| {
        icon.with_transformation(turn(from + (to - from) * delta))
    })
    .into_any_element()
}

/// The folder just opened and the icon just pressed, with a count so each
/// plays once. Nothing here runs a timer: an animation asks for frames only
/// while it plays.
static OPENED: std::sync::Mutex<Option<(std::path::PathBuf, std::time::Instant, u64)>> = std::sync::Mutex::new(None);
static PRESSED: std::sync::Mutex<Option<(gpui::SharedString, std::time::Instant, u64)>> = std::sync::Mutex::new(None);
static PLAYS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn play() -> (std::time::Instant, u64) {
    (std::time::Instant::now(), PLAYS.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// `folder` is about to open: its rows arrive.
pub fn opened(folder: &std::path::Path) {
    let (at, count) = play();
    *OPENED.lock().unwrap_or_else(|poison| poison.into_inner()) = Some((folder.to_path_buf(), at, count));
}

/// A row that just appeared under an opened folder fades in, dropping 6 px.
pub fn arriving(path: &std::path::Path, row: gpui::Div) -> gpui::AnyElement {
    use gpui::{Animation, AnimationExt, IntoElement, Styled};
    let play = OPENED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .as_ref()
        .filter(|(folder, at, _)| path != folder && path.starts_with(folder) && at.elapsed().as_millis() < 250)
        .map(|(_, _, count)| *count);
    let Some(count) = play.filter(|_| crate::theme::expressive()) else {
        return row.into_any_element();
    };
    let id = gpui::ElementId::Name(format!("arrive-{count}-{}", path.display()).into());
    row.relative()
        .with_animation(id, Animation::new(std::time::Duration::from_millis(120)).with_easing(emphasized_decelerate), |row, delta| {
            row.opacity(delta).top(gpui::px(-6.0 * (1.0 - delta)))
        })
        .into_any_element()
}

/// The button of `key` was just pressed.
pub fn pressed(key: impl Into<gpui::SharedString>) {
    let (at, count) = play();
    *PRESSED.lock().unwrap_or_else(|poison| poison.into_inner()) = Some((key.into(), at, count));
}

/// Its icon springs back from 0.9, turning a little if `turn` says so.
pub fn pressable(key: impl Into<gpui::SharedString>, icon: gpui::Svg, turn: f32) -> gpui::AnyElement {
    use gpui::{Animation, AnimationExt, IntoElement};
    let key = key.into();
    let play = PRESSED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .as_ref()
        .filter(|(last, at, _)| *last == key && at.elapsed().as_millis() < 250)
        .map(|(_, _, count)| *count);
    let Some(count) = play.filter(|_| crate::theme::expressive()) else {
        return icon.into_any_element();
    };
    icon.with_animation(gpui::ElementId::Name(format!("press-{count}").into()), Animation::new(std::time::Duration::from_millis(200)), move |icon, delta| {
        let left = 1.0 - spring(delta);
        let size = 1.0 - 0.1 * left;
        icon.with_transformation(gpui::Transformation::scale(gpui::size(size, size)).with_rotation(gpui::radians(-turn * left)))
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_closed_chevron_points_at_the_text() {
        assert_eq!(super::chevron_angle(false, false), 0.0);
        assert!(super::chevron_angle(true, false) < 0.0);
        assert!(super::chevron_angle(true, true) > 0.0);
    }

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
