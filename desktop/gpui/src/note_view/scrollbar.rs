//! The page scrollbar's geometry and look, as GTK's document scrollbar
//! (zoom_surface.rs `vbar`, `thumb_centre`, `install_pill`, `update_pill`;
//! chrome.rs `autohide`; style.css `scrollbar.document-scrollbar`,
//! `.scroll-pill`): a constant 16 px grab lane on the pane's right edge, a
//! thumb never shorter than 48 px, slim and neutral at rest, wider and in
//! the accent under the pointer or while dragged; it fades out 1.4 s after
//! the last scroll or hover and comes back as the pointer nears the edge.
//! While the thumb is dragged a pill beside it names the section at the
//! top of the view and how far through the note it is.

use std::time::Duration;

/// The grab lane's width (GTK: the slider's 6 px plus 5 px borders).
pub const LANE: f32 = 16.0;
/// The pointer this close to the right edge brings the bar back.
pub const WAKE_ZONE: f32 = 36.0;
/// The shortest thumb, however long the note.
pub const MIN_THUMB: f32 = 48.0;
/// The track's inset at each end (GTK's `thumb_centre`: `height - 8`).
pub const END_PAD: f32 = 4.0;
/// The thumb's visible width at rest, and under the pointer or dragged.
pub const REST_WIDTH: f32 = 6.0;
pub const WIDE_WIDTH: f32 = 10.0;
/// How long the bar stays after the last scroll or hover, and its fade.
pub const HIDE_AFTER: Duration = Duration::from_millis(1400);
pub const FADE: Duration = Duration::from_millis(220);
/// The section title's longest run of characters in the pill (GTK's
/// `max_width_chars(36)`).
pub const TITLE_CHARS: usize = 36;

/// The thumb's place down the pane: its top and length, in pixels from
/// the pane's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thumb {
    pub top: f32,
    pub length: f32,
}

impl Thumb {
    pub fn centre(&self) -> f32 {
        self.top + self.length / 2.0
    }

    pub fn contains(&self, y: f32) -> bool {
        y >= self.top && y <= self.top + self.length
    }
}

fn track(view: f32) -> f32 {
    (view - 2.0 * END_PAD).max(1.0)
}

fn length(view: f32, content: f32) -> f32 {
    let track = track(view);
    (track * view / content).clamp(MIN_THUMB.min(track), track)
}

/// The thumb for a `view` px pane on `content` px of page scrolled to
/// `scroll`, or none while the whole page fits.
pub fn thumb(view: f32, content: f32, scroll: f32) -> Option<Thumb> {
    if !(view > 0.0 && content > view + 1.0) {
        return None;
    }
    let length = length(view, content);
    Some(Thumb { top: END_PAD + fraction(view, content, scroll) * (track(view) - length), length })
}

/// How far through the page `scroll` is, 0 to 1.
pub fn fraction(view: f32, content: f32, scroll: f32) -> f32 {
    let movable = content - view;
    if movable <= 0.0 {
        return 0.0;
    }
    (scroll / movable).clamp(0.0, 1.0)
}

/// The scroll that puts the thumb's top at `top`.
pub fn scroll_for(view: f32, content: f32, top: f32) -> f32 {
    let movable = content - view;
    let room = track(view) - length(view, content);
    if movable <= 0.0 || room <= 0.0 {
        return 0.0;
    }
    ((top - END_PAD) / room).clamp(0.0, 1.0) * movable
}

/// Where a press at `y` holds the thumb (from its top): where it was
/// grabbed, or, pressed in the trough, its middle, so the thumb jumps under
/// the pointer and drags from there (GTK 4's primary-button-warps-slider).
pub fn grab(thumb: Thumb, y: f32) -> f32 {
    if thumb.contains(y) { y - thumb.top } else { thumb.length / 2.0 }
}

/// The bar's opacity: full while hovered or dragged (`held`) and for
/// `HIDE_AFTER` after it last woke (`since`), then fading over `FADE`
/// (at once without Expressive motion).
pub fn opacity(held: bool, since: Option<Duration>, animate: bool) -> f32 {
    if held {
        return 1.0;
    }
    let Some(since) = since else { return 0.0 };
    if since < HIDE_AFTER {
        return 1.0;
    }
    if !animate {
        return 0.0;
    }
    let out = ((since - HIDE_AFTER).as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0);
    // CSS ease-out, as GTK's `transition: opacity 220ms ease-out`.
    1.0 - crate::motion::emphasized_decelerate(out)
}

/// The pill's percentage, as GTK's `{:.0}%`.
pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0)
}

/// The section holding source `offset`: the last heading starting at or
/// before it (`sections`: (start, title), in order), as the outline's
/// `section_at`.
pub fn section_at(sections: &[(usize, String)], offset: usize) -> Option<&str> {
    let after = sections.partition_point(|(start, _)| *start <= offset);
    after.checked_sub(1).map(|index| sections[index].1.as_str())
}

/// `title` cut to `chars` characters with an ellipsis.
pub fn ellipsize(title: &str, chars: usize) -> String {
    let title = title.trim();
    if title.chars().count() <= chars {
        return title.to_owned();
    }
    let mut cut: String = title.chars().take(chars.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// The pill's top: centred on the thumb, 8 px clear of the pane's ends.
pub fn pill_top(centre: f32, height: f32, view: f32) -> f32 {
    (centre - height / 2.0).clamp(8.0, (view - height - 8.0).max(8.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_page_fitting_shows_no_bar() {
        assert_eq!(thumb(600.0, 600.0, 0.0), None);
        assert_eq!(thumb(600.0, 400.0, 0.0), None);
        assert_eq!(thumb(0.0, 400.0, 0.0), None);
    }

    #[test]
    fn the_thumb_spans_the_track_from_top_to_bottom() {
        let (view, content) = (608.0, 2400.0);
        let top = thumb(view, content, 0.0).unwrap();
        assert_eq!(top.top, END_PAD);
        // The view's share of the track: 600 · 608 / 2400.
        assert!((top.length - 152.0).abs() < 1e-3);
        let bottom = thumb(view, content, content - view).unwrap();
        assert!((bottom.top + bottom.length - (view - END_PAD)).abs() < 1e-3);
        // Past the ends it stays put.
        assert_eq!(thumb(view, content, -50.0).unwrap(), top);
        assert_eq!(thumb(view, content, 1e9).unwrap(), bottom);
    }

    #[test]
    fn a_long_note_keeps_a_48_px_thumb() {
        assert_eq!(thumb(600.0, 600_000.0, 0.0).unwrap().length, MIN_THUMB);
        // Unless the pane is shorter than that.
        assert_eq!(thumb(40.0, 600.0, 0.0).unwrap().length, 32.0);
    }

    #[test]
    fn dragging_the_thumb_maps_back_to_the_scroll() {
        let (view, content) = (700.0, 5000.0);
        for scroll in [0.0, 123.0, 2150.0, 4300.0] {
            let at = thumb(view, content, scroll).unwrap();
            assert!((scroll_for(view, content, at.top) - scroll).abs() < 0.05, "{scroll}");
        }
        assert_eq!(scroll_for(view, content, -100.0), 0.0);
        assert_eq!(scroll_for(view, content, 10_000.0), content - view);
        assert_eq!(scroll_for(view, 500.0, 50.0), 0.0);
    }

    #[test]
    fn a_trough_press_warps_the_thumb_under_the_pointer() {
        let at = Thumb { top: 100.0, length: 60.0 };
        assert_eq!(grab(at, 110.0), 10.0);
        assert_eq!(grab(at, 400.0), 30.0);
        let (view, content) = (700.0, 5000.0);
        let start = thumb(view, content, 0.0).unwrap();
        let pressed = 400.0;
        let scroll = scroll_for(view, content, pressed - grab(start, pressed));
        let moved = thumb(view, content, scroll).unwrap();
        assert!((moved.centre() - pressed).abs() < 0.05);
    }

    #[test]
    fn the_bar_fades_after_a_moment_unless_held() {
        assert_eq!(opacity(false, None, true), 0.0);
        assert_eq!(opacity(true, None, true), 1.0);
        assert_eq!(opacity(false, Some(Duration::from_millis(1399)), true), 1.0);
        let midway = opacity(false, Some(HIDE_AFTER + FADE / 2), true);
        assert!(midway > 0.0 && midway < 0.5, "ease-out is past halfway: {midway}");
        assert_eq!(opacity(false, Some(HIDE_AFTER + FADE), true), 0.0);
        assert_eq!(opacity(false, Some(HIDE_AFTER), false), 0.0);
        assert_eq!(opacity(true, Some(Duration::from_secs(60)), false), 1.0);
    }

    #[test]
    fn the_pill_names_the_section_and_percent() {
        let sections = vec![(0, "Intro".to_owned()), (120, "Method".to_owned()), (900, "Results".to_owned())];
        assert_eq!(section_at(&sections, 0), Some("Intro"));
        assert_eq!(section_at(&sections, 119), Some("Intro"));
        assert_eq!(section_at(&sections, 120), Some("Method"));
        assert_eq!(section_at(&sections, 5000), Some("Results"));
        assert_eq!(section_at(&sections[1..], 50), None);
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(0.426), "43%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(ellipsize("Short", 36), "Short");
        let long = ellipsize("A heading that runs on well past the thirty six characters", 36);
        assert_eq!(long.chars().count(), 36);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn the_pill_stays_inside_the_pane() {
        assert_eq!(pill_top(300.0, 40.0, 600.0), 280.0);
        assert_eq!(pill_top(5.0, 40.0, 600.0), 8.0);
        assert_eq!(pill_top(598.0, 40.0, 600.0), 552.0);
        assert_eq!(pill_top(10.0, 40.0, 30.0), 8.0);
    }
}
