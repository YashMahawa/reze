//! Selection helpers that need no window, after GTK's `GtkTextView`:
//! the word or line a double or triple click takes and what a click does
//! to Read's selection. `note_view` applies them.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// `offset` moved back to a character boundary of `text`.
fn floor(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The word around `offset` (a double click): the Unicode word segment
/// holding it or ending at it that has a letter or digit; else the empty
/// range at `offset`.
pub fn word_range(text: &str, offset: usize) -> Range<usize> {
    let offset = floor(text, offset);
    for (index, word) in text.split_word_bound_indices() {
        if offset >= index && offset <= index + word.len() && word.chars().any(char::is_alphanumeric) {
            return index..index + word.len();
        }
        if index > offset {
            break;
        }
    }
    offset..offset
}

/// The line around `offset` with its line break (a triple click), as
/// GTK's triple click takes a whole paragraph however it wraps.
pub fn line_range(text: &str, offset: usize) -> Range<usize> {
    let offset = floor(text, offset);
    let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |at| offset + at + 1);
    start..end
}

/// Read's selection after a press at `offset` with `clicks` clicks:
/// a word, a line, the current selection extended from its anchor (its
/// `start`) with Shift, or an empty selection to drag from.
pub fn read_click(text: &str, current: Range<usize>, offset: usize, clicks: usize, shift: bool) -> Range<usize> {
    let offset = floor(text, offset);
    match clicks {
        2 => word_range(text, offset),
        3 => line_range(text, offset),
        _ if shift => floor(text, current.start)..offset,
        _ => offset..offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_takes_the_word_under_the_pointer() {
        let text = "Hello, wörld again";
        assert_eq!(word_range(text, 2), 0..5);
        // At the word's end still takes it, as GTK does.
        assert_eq!(word_range(text, 5), 0..5);
        let w = text.find("wörld").unwrap();
        assert_eq!(&text[word_range(text, w + 1)], "wörld");
        // Inside a multi-byte character: floored, no panic.
        assert_eq!(&text[word_range(text, w + 2)], "wörld");
        // Between punctuation and space there is no word.
        assert_eq!(word_range("a , b", 2), 2..2);
        assert_eq!(word_range("", 3), 0..0);
    }

    #[test]
    fn triple_click_takes_the_line_and_its_break() {
        let text = "one\ntwo words\nthree";
        assert_eq!(&text[line_range(text, 6)], "two words\n");
        assert_eq!(&text[line_range(text, 0)], "one\n");
        // The last line has no break to take.
        assert_eq!(&text[line_range(text, text.len())], "three");
        assert_eq!(line_range("", 0), 0..0);
        // On a line's own break: that line.
        assert_eq!(&text[line_range(text, 3)], "one\n");
    }

    #[test]
    fn read_clicks_select_words_lines_and_extend_with_shift() {
        let text = "alpha beta\ngamma";
        assert_eq!(read_click(text, 0..0, 7, 1, false), 7..7);
        assert_eq!(read_click(text, 0..0, 7, 2, false), 6..10);
        assert_eq!(read_click(text, 0..0, 7, 3, false), 0..11);
        // Shift keeps the anchor and moves the other end, either way.
        assert_eq!(read_click(text, 2..4, 13, 1, true), 2..13);
        assert_eq!(read_click(text, 8..9, 1, 1, true), 8..1);
        // Past the end: clamped.
        assert_eq!(read_click(text, 0..0, 99, 1, false), text.len()..text.len());
    }
}
