//! The Unicode bidirectional algorithm (UAX #9, `unicode-bidi`) as Reze
//! needs it: levels for layout, visual order, and arrow keys that walk a
//! mixed line as it looks.

use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

/// Whether `text` needs the algorithm in a left-to-right paragraph: it has
/// right-to-left letters or a control that turns text that way.
pub fn needed(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            matches!(c as u32, 0x0590..=0x08FF | 0x200F | 0x202B | 0x202E | 0x2067 | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
        })
}

/// Every byte's embedding level in a paragraph reading as `rtl` says.
pub fn levels(text: &str, rtl: bool) -> Vec<u8> {
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    BidiInfo::new(text, Some(base)).levels.iter().map(|level| level.number()).collect()
}

/// The indices of items at `levels`, left to right (rule L2).
pub fn visual_order(levels: &[u8]) -> Vec<usize> {
    let levels: Vec<Level> = levels.iter().map(|&level| Level::new(level).unwrap_or_else(|_| Level::ltr())).collect();
    BidiInfo::reorder_visual(&levels)
}

/// Where an arrow takes the caret at byte `caret` of `line`: the nearest
/// place seen to that side. `None` past the line's edge.
///
/// A caret shows after the character before it (as layout draws it), so
/// every step moves the same way on screen and none can bounce back.
pub fn visual_step(line: &str, caret: usize, rtl: bool, rightwards: bool) -> Option<usize> {
    let bytes = levels(line, rtl);
    let graphemes: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
    let each: Vec<u8> = graphemes.iter().map(|&(at, _)| bytes[at]).collect();
    let mut shown = vec![0; each.len()];
    for (place, index) in visual_order(&each).into_iter().enumerate() {
        shown[index] = place;
    }
    let mut places = Vec::with_capacity(each.len() + 1);
    if let Some(&level) = each.first() {
        places.push((0, shown[0] + usize::from(level % 2 == 1)));
    }
    for (index, &(at, grapheme)) in graphemes.iter().enumerate() {
        places.push((at + grapheme.len(), shown[index] + usize::from(each[index] % 2 == 0)));
    }
    let here = places.iter().find(|place| place.0 == caret)?.1;
    places
        .into_iter()
        .filter(|&(_, place)| if rightwards { place > here } else { place < here })
        .min_by_key(|&(offset, place)| (place.abs_diff(here), offset.abs_diff(caret), usize::MAX - offset))
        .map(|(offset, _)| offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_right_to_left_text_needs_it() {
        assert!(!needed("plain café"));
        assert!(needed("a אב"));
        assert!(needed("a\u{200F}"));
    }

    #[test]
    fn numbers_read_forwards_inside_right_to_left_text() {
        // A Hebrew letter (two bytes), a space, then a number one level up.
        assert_eq!(levels("\u{5D0} 1", true), [1, 1, 1, 2]);
        // After a Latin letter the number joins that run (rule W7).
        assert_eq!(levels("a 1", true), [2, 2, 2]);
        assert_eq!(visual_order(&[0, 1, 2, 1, 0]), [0, 3, 2, 1, 4]);
    }

    #[test]
    fn arrows_follow_each_run() {
        // "ab אב" shows as a b space ב א.
        let line = "ab \u{5D0}\u{5D1}";
        let walk = |mut at: usize, right: bool| {
            let mut seen = Vec::new();
            while let Some(next) = visual_step(line, at, false, right) {
                seen.push(next);
                at = next;
                assert!(seen.len() < 10, "no bouncing");
            }
            seen
        };
        assert_eq!(walk(0, true), [1, 2, 3, 5]);
        assert_eq!(walk(5, false), [7, 2, 1, 0]);
    }
}
