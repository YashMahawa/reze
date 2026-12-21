//! Names, roles and states for Reze's own controls, told to screen readers
//! through gpui's AccessKit tree, as GTK's `update_property`, `AccessibleRole`
//! and `announce`. An element needs an id to have a node; a screen reader's
//! press then reaches its `on_click` as a pointer click.
//!
//! Material controls (buttons, switches, sliders, menus, snackbars) report
//! themselves; only Reze's own `div`s need this.

use gpui::accesskit::{self, Live, TextDirection, TextPosition, TextSelection};
use gpui::{Role, SharedString, StatefulInteractiveElement};
use unicode_segmentation::UnicodeSegmentation;

/// The most note text handed to a screen reader at once.
const EXCERPT: usize = 200_000;

/// The most characters in one line node: word starts are counted in bytes.
const RUN: usize = 255;

/// Text with its caret and selection, as a screen reader is given it: the
/// whole of it, or as much around the caret as is handed over at once.
#[derive(Clone)]
pub struct Spoken {
    text: SharedString,
    anchor: usize,
    focus: usize,
}

impl Spoken {
    /// `anchor` and `focus` are byte offsets; `focus` is where the caret is.
    pub fn new(text: &str, anchor: usize, focus: usize) -> Self {
        let mut start = cut(text, focus.saturating_sub(EXCERPT / 2)).len();
        start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        // One line longer than the window starts inside it.
        if focus - start.min(focus) > EXCERPT {
            start = cut(text, focus - EXCERPT / 2).len();
        }
        let shown = cut(&text[start..], EXCERPT);
        let within = |offset: usize| cut(shown, offset.saturating_sub(start)).len();
        Self { anchor: within(anchor), focus: within(focus), text: shown.to_owned().into() }
    }
}

/// A line, or part of a long one, as AccessKit's text run.
struct Run<'a> {
    start: usize,
    text: &'a str,
    /// Each character's (grapheme's) length in bytes.
    lengths: Vec<u8>,
    /// The characters that start words.
    words: Vec<u8>,
}

/// `text` cut into runs, one per line and its newline; an empty last line has
/// an empty run, where the caret can be.
fn runs(text: &str) -> Vec<Run<'_>> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let words: Vec<usize> = line.split_word_bound_indices().filter(|(_, word)| !word.trim().is_empty()).map(|(at, _)| at).collect();
        let mut run = Run { start: at, text: "", lengths: Vec::new(), words: Vec::new() };
        let mut from = 0;
        let characters = line.grapheme_indices(true).flat_map(|(at, grapheme)| {
            // A grapheme too long to count is told character by character.
            let whole = (grapheme.len() <= usize::from(u8::MAX)).then_some((at, grapheme.len()));
            let parts = whole.is_none().then(|| grapheme.char_indices().map(move |(i, c)| (at + i, c.len_utf8())));
            whole.into_iter().chain(parts.into_iter().flatten())
        });
        for (offset, length) in characters {
            if run.lengths.len() == RUN {
                run.text = &line[from..offset];
                out.push(std::mem::replace(&mut run, Run { start: at + offset, text: "", lengths: Vec::new(), words: Vec::new() }));
                from = offset;
            }
            if words.binary_search(&offset).is_ok() {
                run.words.push(run.lengths.len() as u8);
            }
            run.lengths.push(length as u8);
        }
        run.text = &line[from..];
        out.push(run);
        at += line.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        out.push(Run { start: text.len(), text: "", lengths: Vec::new(), words: Vec::new() });
    }
    out
}

/// The run and character at byte `offset`.
fn place(runs: &[Run<'_>], offset: usize) -> (usize, usize) {
    let index = runs.partition_point(|run| run.start <= offset).saturating_sub(1);
    let run = &runs[index];
    let mut at = run.start;
    let character = run.lengths.iter().take_while(|&&length| {
        at += usize::from(length);
        at <= offset
    });
    (index, character.count())
}

pub trait Named: StatefulInteractiveElement + Sized {
    /// What it is and what it is called.
    fn named(self, role: Role, label: impl Into<SharedString>) -> Self {
        self.role(role).aria_label(label)
    }

    /// A modal sheet: the rest of the window is out of reach (GTK's
    /// `Modal` property).
    fn dialog(self, label: impl Into<SharedString>) -> Self {
        self.named(Role::Dialog, label).a11y_synthetic_children(|tree| tree.parent_node().set_modal())
    }

    /// The element's text line by line, with the caret and selection, so a
    /// screen reader can read and follow it.
    fn text_lines(self, spoken: Spoken) -> Self {
        self.a11y_synthetic_children(move |tree| {
            let runs = runs(&spoken.text);
            let ids: Vec<_> = (0..runs.len()).map(|line| tree.synthetic_node_id(("line", line))).collect();
            for (run, &id) in runs.iter().zip(&ids) {
                let mut node = accesskit::Node::new(Role::TextRun);
                node.set_value(run.text);
                node.set_character_lengths(run.lengths.clone());
                node.set_word_starts(run.words.clone());
                let rtl = crate::richtext::strong_direction(run.text) == Some(true);
                node.set_text_direction(if rtl { TextDirection::RightToLeft } else { TextDirection::LeftToRight });
                tree.push_child(id, node);
            }
            let position = |offset| {
                let (line, character_index) = place(&runs, offset);
                TextPosition { node: ids[line], character_index }
            };
            tree.parent_node().set_text_selection(TextSelection { anchor: position(spoken.anchor), focus: position(spoken.focus) });
        })
    }

    /// Changes are spoken when the screen reader is next idle.
    fn live(self) -> Self {
        self.a11y_synthetic_children(|tree| tree.parent_node().set_live(Live::Polite))
    }
}

impl<E: StatefulInteractiveElement> Named for E {}

/// The start of `text`, cut on a character boundary.
pub fn excerpt(text: &str) -> SharedString {
    cut(text, EXCERPT).to_owned().into()
}

fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_and_places_are_counted_in_characters() {
        let runs = super::runs("a\u{301}b cd\ne\n");
        assert_eq!(runs.iter().map(|run| run.text).collect::<Vec<_>>(), ["a\u{301}b cd\n", "e\n", ""]);
        assert_eq!(runs[0].lengths, [3, 1, 1, 1, 1, 1]);
        assert_eq!(runs[0].words, [0, 3]);
        assert_eq!(super::place(&runs, 3), (0, 1));
        assert_eq!(super::place(&runs, 8), (1, 0));
        assert_eq!(super::place(&runs, 10), (2, 0));
    }

    #[test]
    fn a_long_line_is_told_in_pieces() {
        let text = "x".repeat(600);
        let runs = super::runs(&text);
        assert_eq!(runs.iter().map(|run| run.lengths.len()).collect::<Vec<_>>(), [255, 255, 90]);
        assert_eq!(super::place(&runs, 600), (2, 90));
    }

    #[test]
    fn an_excerpt_ends_on_a_character() {
        assert_eq!(super::cut("abc", 8), "abc");
        assert_eq!(super::cut("aé", 2), "a");
        assert_eq!(super::cut("aé", 3), "aé");
    }
}
