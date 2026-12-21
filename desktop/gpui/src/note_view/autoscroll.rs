//! How fast a drag-selection scrolls the page when the pointer is held at
//! or past a pane's top or bottom edge.
//!
//! GtkTextView's `selection_scan_timeout` runs every 50 ms and scrolls the
//! selection's end (under the pointer) back on screen, so the page moves by
//! the pointer's distance past the edge every 50 ms: 20 × that distance per
//! second, smoothed here into a per-frame speed. Unlike GTK the scroll
//! starts `EDGE` px inside the pane already, so it works when the pane's
//! edge is the screen's (a maximised or full-screen window, where the
//! pointer cannot go past it).

/// The band inside each edge where the scroll starts.
pub const EDGE: f32 = 24.0;
/// Pixels per second for each pixel into the band or past the edge.
pub const RATE: f32 = 20.0;
/// The fastest it goes.
pub const MAX_SPEED: f32 = 6000.0;

/// The scroll speed (px/s; negative up, positive down) for a drag at
/// height `y` in a pane from `top` to `bottom` (all window pixels).
pub fn speed(y: f32, top: f32, bottom: f32) -> f32 {
    if !(y.is_finite() && bottom > top) {
        return 0.0;
    }
    // A short pane keeps a middle where nothing moves.
    let edge = EDGE.min((bottom - top) / 4.0);
    let past = if y < top + edge {
        y - (top + edge)
    } else if y > bottom - edge {
        y - (bottom - edge)
    } else {
        0.0
    };
    (past * RATE).clamp(-MAX_SPEED, MAX_SPEED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_moves_away_from_the_edges() {
        assert_eq!(speed(400.0, 100.0, 900.0), 0.0);
        assert_eq!(speed(100.0 + EDGE, 100.0, 900.0), 0.0);
        assert_eq!(speed(900.0 - EDGE, 100.0, 900.0), 0.0);
    }

    #[test]
    fn it_speeds_up_with_the_distance_past_the_edge() {
        // At the edge itself: the band's depth.
        assert_eq!(speed(900.0, 100.0, 900.0), EDGE * RATE);
        assert_eq!(speed(100.0, 100.0, 900.0), -EDGE * RATE);
        // 50 px below the pane: GTK's 50 px per 50 ms, plus the band.
        assert_eq!(speed(950.0, 100.0, 900.0), (50.0 + EDGE) * RATE);
        assert_eq!(speed(40.0, 100.0, 900.0), -(60.0 + EDGE) * RATE);
        assert!(speed(960.0, 100.0, 900.0) > speed(930.0, 100.0, 900.0));
    }

    #[test]
    fn it_is_capped() {
        assert_eq!(speed(5000.0, 100.0, 900.0), MAX_SPEED);
        assert_eq!(speed(-5000.0, 100.0, 900.0), -MAX_SPEED);
    }

    #[test]
    fn a_short_pane_keeps_a_still_middle() {
        assert_eq!(speed(150.0, 100.0, 200.0), 0.0);
        assert!(speed(120.0, 100.0, 200.0) < 0.0);
        assert!(speed(180.0, 100.0, 200.0) > 0.0);
        assert_eq!(speed(150.0, 200.0, 100.0), 0.0);
        assert_eq!(speed(f32::NAN, 100.0, 900.0), 0.0);
    }
}
