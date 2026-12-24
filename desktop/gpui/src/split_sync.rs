//! Split view's geometry, as GTK's `split_sync.rs`: where the divider sits
//! and where the other side scrolls to. Positions map through the rendered
//! blocks' anchors, linear between the two blocks around the top of the
//! leading side, so a tall picture or formula on one side never drags the
//! other out of step.

use std::sync::atomic::{AtomicU64, Ordering};

/// The divider's share of the width, by the source side. Read once, then
/// shared by every tab (GTK's `[Session] SplitRatio`); 0 is "not read yet".
static RATIO: AtomicU64 = AtomicU64::new(0);

/// Neither side is dragged narrower than this share (GTK's panes stop at
/// their minimum widths).
const LEAST: f32 = 0.2;

fn usable(saved: Option<f64>) -> f32 {
    saved.filter(|ratio| ratio.is_finite() && *ratio > 0.0 && *ratio < 1.0).map_or(0.5, |ratio| (ratio as f32).clamp(LEAST, 1.0 - LEAST))
}

pub fn ratio() -> f32 {
    match RATIO.load(Ordering::Relaxed) {
        0 => {
            let ratio = usable(crate::theme::load()["splitRatio"].as_f64());
            set_ratio(ratio);
            ratio
        }
        bits => f64::from_bits(bits) as f32,
    }
}

/// Move the divider (kept in memory until `save_ratio`).
pub fn set_ratio(ratio: f32) {
    RATIO.store(f64::from(usable(Some(f64::from(ratio)))).to_bits(), Ordering::Relaxed);
}

pub fn save_ratio() {
    let _ = crate::theme::save("splitRatio", serde_json::json!(f64::from(ratio())));
}

/// The source side's share with the pointer at `x` between `left` and
/// `right`; mirrored when the source sits on the right.
pub fn ratio_at(x: f32, left: f32, right: f32, mirrored: bool) -> Option<f32> {
    let width = right - left;
    (width > 0.0).then(|| usable(Some(f64::from(((if mirrored { right - x } else { x - left }) / width).clamp(0.01, 0.99)))))
}

/// The block anchors on each side of `at`: `points` are (leading y,
/// following y) by block, and `after` the first block past `at`.
fn around(points: &[(f64, f64)], after: usize) -> &[(f64, f64)] {
    &points[after.saturating_sub(1)..(after + 1).min(points.len())]
}

/// Where the following side scrolls when the leading one is at `top`: its
/// ends when the leader is at an end, else linear between the two blocks
/// around the leader's top (`after`: the first block past it).
pub fn target(top: f32, lead_bottom: f32, other_bottom: f32, points: &[(f64, f64)], after: usize) -> f32 {
    if top <= 0.5 {
        0.0
    } else if top >= lead_bottom - 0.5 {
        other_bottom
    } else {
        (reze_document::editing::interpolate(around(points, after), f64::from(top)) as f32).clamp(0.0, other_bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_side_follows_between_blocks_and_snaps_at_the_ends() {
        let points = [(0.0, 0.0), (100.0, 400.0), (200.0, 420.0)];
        assert_eq!(target(0.0, 300.0, 900.0, &points, 1), 0.0);
        assert_eq!(target(50.0, 300.0, 900.0, &points, 1), 200.0);
        assert_eq!(target(150.0, 300.0, 900.0, &points, 2), 410.0);
        assert_eq!(target(300.0, 300.0, 900.0, &points, 3), 900.0);
        assert_eq!(target(50.0, 300.0, 900.0, &[], 0), 50.0);
    }

    #[test]
    fn the_divider_keeps_both_sides_usable() {
        assert_eq!(usable(None), 0.5);
        assert_eq!(usable(Some(f64::NAN)), 0.5);
        assert_eq!(usable(Some(0.625)), 0.625);
        assert_eq!(ratio_at(300.0, 100.0, 1100.0, false), Some(0.2));
        assert_eq!(ratio_at(350.0, 100.0, 1100.0, true), Some(0.75));
        assert_eq!(ratio_at(5.0, 0.0, 0.0, false), None);
    }
}
