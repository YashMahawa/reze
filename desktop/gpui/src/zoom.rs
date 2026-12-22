//! The reading zoom's range, keyboard steps and percentage field, as GTK's
//! `zoom.rs` has them. Zoom here is a factor (1.0 = 100 %).

use gpui::WindowId;

/// GTK's `MIN` and `MAX` (40 % and 300 %).
pub const MIN: f32 = 0.4;
pub const MAX: f32 = 3.0;

/// The round values keyboard zoom (Ctrl+= and Ctrl+-) and the −/+ buttons
/// step through, as a PDF viewer's zoom menu: never 121 % from two ×1.1
/// steps (GTK's `STEPS`).
const STEPS: [f32; 14] = [0.40, 0.50, 0.67, 0.75, 0.80, 0.90, 1.00, 1.10, 1.25, 1.50, 1.75, 2.00, 2.50, 3.00];

/// `zoom` inside the reading range.
pub fn clamp(zoom: f32) -> f32 {
    zoom.clamp(MIN, MAX)
}

/// The next round step above (`direction` > 0) or below (< 0) `current`;
/// a value between steps (after a pinch) goes to the neighbouring step
/// (GTK's `step`, with its half-percent tolerance).
pub fn step(current: f32, direction: i32) -> f32 {
    let next = if direction > 0 {
        STEPS.iter().copied().find(|value| *value > current + 0.005)
    } else {
        STEPS.iter().rev().copied().find(|value| *value < current - 0.005)
    };
    clamp(next.unwrap_or(current))
}

/// Whether a discrete change (a key, button or wheel notch) is big enough
/// to glide: more than 3 % (GTK's `zoom_to`).
pub fn glides(from: f32, to: f32) -> bool {
    (to / from).ln().abs() > 0.03
}

/// One frame of the glide from `current` towards `goal`, `ms` after the
/// last: the gap shrinks to 0.68 of itself every 60 Hz frame, and lands on
/// `goal` within 0.08 of a percent (GTK's tick in `zoom_to`).
pub fn glide(current: f32, goal: f32, ms: f32) -> f32 {
    let next = current + (goal - current) * (1.0 - 0.68_f32.powf(ms.clamp(0.0, 100.0) / (1000.0 / 60.0)));
    if (goal - next).abs() * 100.0 < 0.08 {
        goal
    } else {
        next
    }
}

/// The page point a zoom gesture holds still: an item, how far down inside
/// it, and how far into the whitespace beside it (at 100 %). It outlives
/// relayouts, so preview and settled page agree on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub item: usize,
    inside: f32,
    gap: f32,
}

impl Held {
    /// The point at `y`, in an item at `top`, `height` tall, laid out at `zoom`.
    pub fn take(item: usize, top: f32, height: f32, y: f32, zoom: f32) -> Self {
        let height = height.max(0.0);
        let offset = y - top;
        let inside = offset.clamp(0.0, height);
        let gap = offset - inside;
        // The margin above the first item is the page's own: it never scales.
        let gap = if item == 0 && gap < 0.0 { gap } else { gap / zoom };
        Self { item, inside: inside / height.max(1.0), gap }
    }

    /// Where the point is once that item sits at `top`, `height` tall, at `zoom`.
    pub fn place(&self, top: f32, height: f32, zoom: f32) -> f32 {
        let scale = if self.item == 0 && self.gap < 0.0 { 1.0 } else { zoom };
        top + self.inside * height.max(1.0) + self.gap * scale
    }
}

/// Settings › Reading › "Re-fit the page when zoomed out" (GTK's
/// `[Reading] ZoomOutReflow`), off by default: zoom magnifies the page
/// like a PDF. The key it is saved under.
pub const REFIT: &str = "zoomOutReflow";

pub fn refits() -> bool {
    crate::settings::flag(REFIT, false)
}

/// The percentage the zoom field shows (GTK's `percentage`).
pub fn label(zoom: f32) -> String {
    format!("{:.0}%", zoom * 100.0)
}

/// A typed percentage ("125", "125%", " 80 % ") as a zoom factor, or
/// `None` outside 40–300 or when it is not a whole number (GTK's
/// `update`, which also trims a trailing `%`; spaces are forgiven here).
pub fn parse_percent(text: &str) -> Option<f32> {
    let value: u16 = text.trim().trim_end_matches('%').trim_end().parse().ok()?;
    (40..=300).contains(&value).then(|| f32::from(value) / 100.0)
}

/// The saved key, GTK's `[Reading] Zoom` (a percentage).
pub const KEY: &str = "zoom";

/// A saved percentage as a zoom factor; 100 % when unset or out of range.
fn from_saved(value: Option<f64>) -> f32 {
    value.filter(|percent| (40.0..=300.0).contains(percent)).map_or(1.0, |percent| (percent / 100.0) as f32)
}

thread_local! {
    /// Each window's reading zoom and how often it has changed: GTK's shared
    /// adjustment, one a window.
    static WINDOWS: std::cell::RefCell<std::collections::HashMap<WindowId, (f32, u64)>> = Default::default();
    /// The zoom last settled on anywhere: what a new window opens at, and
    /// what is saved, with its change count.
    static LAST: std::cell::Cell<Option<(f32, u64)>> = const { std::cell::Cell::new(None) };
}

pub fn last_change() -> (f32, u64) {
    LAST.with(|slot| {
        slot.get().unwrap_or_else(|| {
            // Tests never read the writer's own settings.
            let saved = if cfg!(test) { None } else { crate::theme::load()[KEY].as_f64() };
            let first = (from_saved(saved), 0);
            slot.set(Some(first));
            first
        })
    })
}

/// The zoom a note starts at, before it knows its window.
pub fn last() -> f32 {
    last_change().0
}

/// The zoom every note in `window` shows, and its change count: a note takes
/// the zoom again only when the count moved.
pub fn shared(window: WindowId) -> (f32, u64) {
    let first = (last(), 0);
    WINDOWS.with(|all| *all.borrow_mut().entry(window).or_insert(first))
}

/// A note in `window` settled on `zoom`: its other tabs follow. The window's
/// new change count and the one to save by, or `None` when it was the zoom
/// already.
pub fn share(window: WindowId, zoom: f32) -> Option<(u64, u64)> {
    let (current, count) = shared(window);
    if (current - zoom).abs() < 0.0005 {
        return None;
    }
    WINDOWS.with(|all| all.borrow_mut().insert(window, (zoom, count + 1)));
    let change = last_change().1 + 1;
    LAST.with(|slot| slot.set(Some((zoom, change))));
    Some((count + 1, change))
}

/// Write the zoom out, unless one has changed again since `change`.
pub fn save_if_still(change: u64) {
    let (zoom, now) = last_change();
    if now == change && !cfg!(test) {
        let percent = (f64::from(zoom) * 1000.0).round() / 10.0;
        if let Err(error) = crate::theme::save(KEY, serde_json::json!(percent)) {
            log::warn!("could not keep the zoom: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_its_own_zoom_and_it_is_read_as_gtk_saves_it() {
        assert_eq!(from_saved(Some(125.0)), 1.25);
        assert_eq!(from_saved(Some(20.0)), 1.0);
        assert_eq!(from_saved(None), 1.0);
        let (one, two) = (WindowId::from(1), WindowId::from(2));
        let (_, before) = shared(one);
        let (start, _) = shared(two);
        assert_eq!(share(one, 1.5).map(|(count, _)| count), Some(before + 1));
        assert_eq!(share(one, 1.5), None);
        assert_eq!(shared(one), (1.5, before + 1));
        assert_eq!(shared(two).0, start);
        assert_eq!(shared(WindowId::from(3)).0, 1.5);
    }

    #[test]
    fn typed_percentages_commit_only_inside_the_range() {
        assert_eq!(parse_percent("125"), Some(1.25));
        assert_eq!(parse_percent("125%"), Some(1.25));
        assert_eq!(parse_percent(" 80 % "), Some(0.8));
        assert_eq!(parse_percent("40"), Some(0.4));
        assert_eq!(parse_percent("300%"), Some(3.0));
        for refused in ["39", "301", "", "%", "abc", "1.5", "-50", "1e2"] {
            assert_eq!(parse_percent(refused), None, "{refused:?}");
        }
        assert_eq!(label(1.0), "100%");
        assert_eq!(label(0.67), "67%");
        assert_eq!(label(1.254), "125%");
        // What the field shows reads back as the same zoom.
        for step in STEPS {
            assert_eq!(parse_percent(&label(step)), Some(step));
        }
    }

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
    }

    #[test]
    fn keyboard_zoom_steps_through_round_values() {
        // GTK's `keyboard_zoom_steps_through_round_values`, as factors.
        let mut value = 1.0;
        let mut seen = Vec::new();
        for _ in 0..4 {
            value = step(value, 1);
            seen.push(value);
        }
        assert_eq!(seen, [1.10, 1.25, 1.50, 1.75]);
        for _ in 0..4 {
            value = step(value, -1);
        }
        near(value, 1.0);
        near(step(1.21, 1), 1.25);
        near(step(1.21, -1), 1.10);
        near(step(3.0, 1), 3.0);
        near(step(0.4, -1), 0.4);
        near(step(1.0, -1), 0.9);
        near(step(1.0, 1), 1.1);
        // Within half a percent of a step counts as on it.
        near(step(1.004, 1), 1.1);
        near(step(0.996, -1), 0.9);
    }

    #[test]
    fn discrete_steps_glide_and_land_on_the_step() {
        assert!(glides(1.0, 1.1));
        assert!(!glides(1.0, 1.02));
        near(glide(1.0, 2.0, 1000.0 / 60.0), 1.32);
        // Two half frames travel as far as one.
        near(glide(glide(1.0, 2.0, 1000.0 / 120.0), 2.0, 1000.0 / 120.0), 1.32);
        let mut zoom = 1.0;
        for _ in 0..40 {
            zoom = glide(zoom, 0.67, 1000.0 / 60.0);
        }
        assert_eq!(zoom, 0.67);
    }

    #[test]
    fn zoom_range_is_gtks() {
        near(clamp(0.1), 0.4);
        near(clamp(9.0), 3.0);
        near(clamp(1.3), 1.3);
        // Out of range values step back in.
        near(step(0.2, -1), 0.4);
        near(step(4.0, 1), 3.0);
    }
}
