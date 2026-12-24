//! The editor's formatting keys as pure edits of the note's text (byte
//! offsets), so they can be tested without a window: GTK's `toggle`,
//! `per_line(set_heading)` and the link check of its Ctrl+Enter
//! (`linux-gtk/src/editing.rs`).

use std::ops::Range;

/// Replace `range` with `text`, then select `select` (offsets after the
/// edit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

/// The whole lines holding `from..to`, without the last line's newline.
fn line_span(text: &str, from: usize, to: usize) -> Range<usize> {
    let start = text[..from].rfind('\n').map_or(0, |at| at + 1);
    let end = text[to..].find('\n').map_or(text.len(), |at| to + at);
    start..end
}

fn ordered(text: &str, selection: &Range<usize>) -> (usize, usize) {
    let clamp = |at: usize| {
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let (a, b) = (clamp(selection.start), clamp(selection.end));
    (a.min(b), a.max(b))
}

fn byte_of(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(at, _)| at)
}

/// A character-offset edit of `context` (which starts at byte `base` of
/// the note) as a byte-offset edit of the note.
fn from_chars(base: usize, context: &str, edit: smd_document::editing::Edit) -> TextEdit {
    let start = byte_of(context, edit.start);
    let end = byte_of(context, edit.end);
    let mut next = context.to_owned();
    next.replace_range(start..end, &edit.text);
    let (a, b) = (byte_of(&next, edit.select.0), byte_of(&next, edit.select.1));
    TextEdit { range: base + start..base + end, text: edit.text, select: base + a.min(b)..base + a.max(b) }
}

/// Wrap the selection (or the word at the caret) in `marker`, or unwrap
/// it: Ctrl+B, I, E, Shift+X and Shift+M (`$`, inline maths). As GTK, only
/// the selected lines are the context, so a list marker or quote on those
/// lines is never wrapped.
pub fn toggle_marker(text: &str, selection: Range<usize>, marker: &str) -> TextEdit {
    let (from, to) = ordered(text, &selection);
    let span = line_span(text, from, to);
    let context = &text[span.clone()];
    let chars = |at: usize| context[..at - span.start].chars().count();
    let edit = smd_document::editing::toggle_inline(context, chars(from), chars(to), marker);
    from_chars(span.start, context, edit)
}

/// Set every selected line's heading level (0 makes a paragraph; the
/// level a line already has makes it a paragraph again), as GTK's
/// `per_line(set_heading)`: a caret keeps its place in the text, a
/// selection grows to the rewritten lines.
pub fn heading_lines(text: &str, selection: Range<usize>, level: usize) -> TextEdit {
    let (from, to) = ordered(text, &selection);
    let span = line_span(text, from, to);
    let old = &text[span.clone()];
    let new = old.split('\n').map(|line| smd_document::editing::set_heading(line, level)).collect::<Vec<_>>().join("\n");
    let select = if from == to {
        let mut caret = ((to - span.start) + new.len()).saturating_sub(old.len()).min(new.len());
        while !new.is_char_boundary(caret) {
            caret -= 1;
        }
        span.start + caret..span.start + caret
    } else {
        span.start..span.start + new.len()
    };
    TextEdit { range: span, text: new, select }
}

/// Link to note on or off.
pub fn wikilink(text: &str, selection: Range<usize>) -> TextEdit {
    let (from, to) = ordered(text, &selection);
    let span = line_span(text, from, to);
    let context = &text[span.clone()];
    let chars = |at: usize| context[..at - span.start].chars().count();
    let edit = smd_document::editing::toggle_wikilink(context, chars(from), chars(to));
    from_chars(span.start, context, edit)
}

/// Lists, tasks and quotes on or off for the selected lines; the selection
/// stays on the same words.
pub fn block_lines(text: &str, selection: Range<usize>, kind: smd_document::editing::Block) -> TextEdit {
    let (from, mut to) = ordered(text, &selection);
    // A selection ending at a line's start does not take that line.
    if to > from && text[..to].ends_with('\n') {
        to -= 1;
    }
    let span = line_span(text, from, to);
    let old = &text[span.clone()];
    let new = smd_document::editing::toggle_block(old, kind);
    let moved = |offset: usize| {
        let (mut before, mut after) = (0, 0);
        for (was, is) in old.split('\n').zip(new.split('\n')) {
            if offset <= before + was.len() {
                // Only the line's start changed: what follows kept its place.
                let kept = was.bytes().rev().zip(is.bytes().rev()).take_while(|(a, b)| a == b).count();
                let (old_head, new_head) = (was.len() - kept, is.len() - kept);
                let column = offset - before;
                let mut column = if column >= old_head { column - old_head + new_head } else { new_head };
                while !is.is_char_boundary(column) {
                    column -= 1;
                }
                return after + column;
            }
            before += was.len() + 1;
            after += is.len() + 1;
        }
        new.len()
    };
    let select = span.start + moved(from - span.start)..span.start + moved(to - span.start);
    TextEdit { range: span, text: new, select }
}

/// Code block, maths block and callout on or off.
pub fn fence(text: &str, selection: Range<usize>, fence: smd_document::editing::Fence) -> TextEdit {
    let (from, to) = ordered(text, &selection);
    let edit = smd_document::editing::toggle_fence(text, text[..from].chars().count(), text[..to].chars().count(), fence);
    from_chars(0, text, edit)
}

/// A block put in at the caret's line.
pub fn snippet(text: &str, caret: usize, snippet: &str) -> TextEdit {
    let (caret, _) = ordered(text, &(caret..caret));
    from_chars(0, text, smd_document::editing::insert_snippet(text, text[..caret].chars().count(), snippet))
}

/// The link the caret is on, as GTK's `editor_href`: Ctrl+Enter follows it
/// instead of ticking a task. Only the caret's line is parsed.
pub fn link_at_caret(text: &str, caret: usize) -> Option<String> {
    let (caret, _) = ordered(text, &(caret..caret));
    let span = line_span(text, caret, caret);
    let line = &text[span.clone()];
    let character = line[..caret - span.start].chars().count();
    smd_document::link_at(line, i32::try_from(character).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edit: &TextEdit) -> (String, String) {
        let mut next = text.to_owned();
        next.replace_range(edit.range.clone(), &edit.text);
        let selected = next[edit.select.clone()].to_owned();
        (next, selected)
    }

    #[test]
    fn list_toggles_keep_the_selection_on_its_words() {
        let text = "intro\none two\nthree\nend";
        let on = block_lines(text, 10..19, smd_document::editing::Block::Bullet);
        let (next, selected) = apply(text, &on);
        assert_eq!((next.as_str(), selected.as_str()), ("intro\n- one two\n- three\nend", "two\n- three"));
        let off = block_lines(&next, on.select.clone(), smd_document::editing::Block::Bullet);
        assert_eq!(apply(&next, &off).0, text);
    }

    #[test]
    fn heading_sets_each_level_and_keeps_the_caret_on_its_letter() {
        for level in 1..=6 {
            let edit = heading_lines("intro\nhello world\nend", 8..8, level);
            let (next, _) = apply("intro\nhello world\nend", &edit);
            let hashes = "#".repeat(level);
            assert_eq!(next, format!("intro\n{hashes} hello world\nend"));
            // The caret stays after "he".
            assert_eq!(&next[edit.select.start - 2..edit.select.start], "he");
        }
    }

    #[test]
    fn heading_of_the_same_level_or_zero_makes_a_paragraph() {
        let edit = heading_lines("## Title", 5..5, 2);
        assert_eq!(apply("## Title", &edit).0, "Title");
        assert_eq!(edit.select, 2..2);
        let edit = heading_lines("#### Title", 0..0, 0);
        assert_eq!(apply("#### Title", &edit).0, "Title");
        assert_eq!(edit.select, 0..0);
        let edit = heading_lines("# Title", 7..7, 3);
        assert_eq!(apply("# Title", &edit).0, "### Title");
        assert_eq!(edit.select, 9..9);
    }

    #[test]
    fn heading_rewrites_every_selected_line_and_selects_them() {
        let text = "a\nbé\nc\nd";
        let edit = heading_lines(text, 1..6, 4);
        let (next, selected) = apply(text, &edit);
        assert_eq!(next, "#### a\n#### bé\n#### c\nd");
        assert_eq!(selected, "#### a\n#### bé\n#### c");
    }

    #[test]
    fn inline_math_wraps_a_selection_and_unwraps_it_again() {
        let text = "area x+y here";
        let edit = toggle_marker(text, 5..8, "$");
        let (next, selected) = apply(text, &edit);
        assert_eq!(next, "area $x+y$ here");
        assert_eq!(selected, "x+y");
        let again = toggle_marker(&next, edit.select.clone(), "$");
        let (back, selected) = apply(&next, &again);
        assert_eq!(back, text);
        assert_eq!(selected, "x+y");
    }

    #[test]
    fn inline_math_wraps_the_word_at_the_caret() {
        let text = "let α be";
        let caret = text.find('α').unwrap() + 'α'.len_utf8();
        let edit = toggle_marker(text, caret..caret, "$");
        let (next, _) = apply(text, &edit);
        assert_eq!(next, "let $α$ be");
        assert!(next.is_char_boundary(edit.select.start));
    }

    #[test]
    fn marker_context_is_the_selected_lines_only() {
        // A list marker on the second line is never wrapped, though the
        // note's first line is not a list item.
        let text = "Title\n- item";
        let edit = toggle_marker(text, 6..12, "**");
        assert_eq!(apply(text, &edit).0, "Title\n- **item**");
    }

    #[test]
    fn link_at_caret_finds_the_link_on_the_caret_line() {
        let text = "first\nsee [docs](https://example.com) now";
        let inside = text.find("docs").unwrap() + 1;
        assert_eq!(link_at_caret(text, inside).as_deref(), Some("https://example.com"));
        assert_eq!(link_at_caret(text, 2), None);
        assert_eq!(link_at_caret(text, text.len()), None);
    }
}
