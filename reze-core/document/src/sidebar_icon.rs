//! The sidebar toggle's icon, shared by the desktop apps that draw it
//! themselves (Windows, macOS; GTK's `sidebar_icon.rs` is the original): a
//! panel outline with a divider near its leading edge, the side pane filled
//! when open. On toggle the fill slides in from (or out to) the leading edge
//! over [`DURATION_MS`] with Material 3's emphasized decelerate; no turn or
//! scale. Coordinates are left to right; mirror them for right-to-left.

/// The slide's length for the whole way (a reversal covers only what is left).
pub const DURATION_MS: f64 = 200.0;
/// Material 3 emphasized decelerate.
const EASE: (f64, f64, f64, f64) = (0.05, 0.7, 0.1, 1.0);

/// The icon's parts, in the units the caller draws in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// Outer edge of the frame: x, y, width, height.
    pub outer: (f64, f64, f64, f64),
    pub radius: f64,
    /// The hole inside the frame.
    pub inner: (f64, f64, f64, f64),
    /// The divider: x and width (it spans the hole's height).
    pub divider: (f64, f64),
}

/// The parts for a `size`-unit icon at `scale` device pixels per unit,
/// snapped to whole device pixels so the still icon stays sharp.
pub fn geometry(size: f64, scale: f64) -> Geometry {
    let unit = size / 22.0;
    let snap = |value: f64| (value * unit * scale).round() / scale;
    let (left, top, right, bottom) = (snap(2.0), snap(3.0), snap(20.0), snap(19.0));
    // As heavy as the Material Symbols (weight 500) beside it: about 2.15
    // of 22 units. Only the outer edges snap; a whole-pixel stroke would
    // read thinner or heavier than their soft-edged strokes at 1x.
    let stroke = (2.15 * unit).max(1.0 / scale);
    Geometry {
        outer: (left, top, right - left, bottom - top),
        radius: snap(3.5),
        inner: (left + stroke, top + stroke, right - left - 2.0 * stroke, bottom - top - 2.0 * stroke),
        divider: (snap(7.5), stroke),
    }
}

/// The filled side pane's visible part for `shown` (0 closed, 1 open): x and
/// width, already clipped to the space between the hole's edge and the
/// divider. Width 0 means nothing to fill.
pub fn pane(geometry: &Geometry, shown: f64) -> (f64, f64) {
    let hole = geometry.inner.0;
    let full = geometry.divider.0 - hole;
    let right = hole + full * shown.clamp(0.0, 1.0);
    (hole, (right - hole).max(0.0))
}

/// Where the slide is `elapsed_ms` after it began from `from` towards
/// `to`, and whether it has arrived.
pub fn slide(from: f64, to: f64, elapsed_ms: f64) -> (f64, bool) {
    let span = DURATION_MS * (to - from).abs();
    let t = if span <= 0.0 { 1.0 } else { (elapsed_ms / span).clamp(0.0, 1.0) };
    (from + (to - from) * ease(t), t >= 1.0)
}

/// CSS-style cubic Bézier easing through (0,0), `EASE`, (1,1).
pub fn ease(t: f64) -> f64 {
    let (x1, y1, x2, y2) = EASE;
    let curve = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if curve(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(y1, y2, (low + high) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_decelerates_from_zero_to_one() {
        assert!(ease(0.0).abs() < 1e-6);
        assert!((ease(1.0) - 1.0).abs() < 1e-6);
        assert!(ease(0.25) > 0.75);
    }

    #[test]
    fn still_icon_sits_on_whole_device_pixels() {
        for scale in [1.0, 1.25, 2.0] {
            let g = geometry(22.0, scale);
            for value in [g.outer.0, g.outer.1, g.outer.2, g.outer.3, g.divider.0] {
                assert!(((value * scale).round() - value * scale).abs() < 1e-9, "{value} at {scale}x");
            }
        }
    }

    #[test]
    fn pane_fills_up_to_the_divider_when_open() {
        let g = geometry(22.0, 1.0);
        assert_eq!(pane(&g, 0.0).1, 0.0);
        let (x, w) = pane(&g, 1.0);
        assert_eq!(x, g.inner.0);
        assert_eq!(x + w, g.divider.0);
    }

    #[test]
    fn a_reversal_covers_only_the_rest() {
        let (at, done) = slide(0.5, 1.0, DURATION_MS / 2.0);
        assert!(done && (at - 1.0).abs() < 1e-9);
        let (at, done) = slide(0.0, 1.0, DURATION_MS / 2.0);
        assert!(!done && at > 0.5);
    }
}
