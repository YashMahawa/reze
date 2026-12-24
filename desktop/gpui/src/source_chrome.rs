//! Source's code-editor chrome, as GTK's `source_chrome.rs`: heading and
//! fence folding, where the caret is (Ln, Col) and the status bar. Folding
//! never changes the text: `live::build_part` leaves the folded lines out.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{div, px, AnyElement, App, ClickEvent, SharedString, Window};

use crate::i18n::UiLayout;
use crate::palette::Palette;

/// Fences with more than this many lines start folded.
pub const LONG_FENCE: usize = 40;

pub fn heading_level(line: &str) -> Option<usize> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])).then_some(hashes)
}

/// Where a note's lines start and which of them open a fence or a heading,
/// found once per revision.
#[derive(Default)]
pub struct Outline {
    starts: Vec<usize>,
    /// Fences with a closing line, as (opening line, closing line).
    fences: Vec<(usize, usize)>,
}

impl Outline {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        let mut fences = Vec::new();
        let mut open: Option<(usize, u8, usize)> = None;
        for (index, line) in text.split('\n').enumerate() {
            let trimmed = line.trim_start_matches([' ', '\t', '>']).trim_start();
            let marker = trimmed.bytes().next().filter(|&b| b == b'`' || b == b'~');
            let run = marker.map_or(0, |marker| trimmed.bytes().take_while(|&b| b == marker).count());
            match (open, marker) {
                (None, Some(marker)) if run >= 3 && !(marker == b'`' && trimmed[run..].contains('`')) => {
                    open = Some((index, marker, run));
                }
                (Some((start, fence, length)), Some(marker))
                    if marker == fence && run >= length && trimmed[run..].trim().is_empty() =>
                {
                    fences.push((start, index));
                    open = None;
                }
                _ => {}
            }
        }
        Self { starts, fences }
    }

    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset).saturating_sub(1)
    }

    fn line<'a>(&self, text: &'a str, line: usize) -> &'a str {
        let Some(&start) = self.starts.get(line) else { return "" };
        let end = self.starts.get(line + 1).map_or(text.len(), |next| next - 1);
        text.get(start..end).unwrap_or_default()
    }

    /// The line starting at `at` can fold: a heading or a fence's opening.
    pub fn foldable(&self, text: &str, at: usize) -> bool {
        let line = self.line_of(at);
        heading_level(self.line(text, line)).is_some() || self.fences.binary_search_by_key(&line, |fence| fence.0).is_ok()
    }

    /// What a fold at the line starting `at` hides, whole lines: a heading's
    /// section, or a fence's body (its closing line stays in sight).
    pub fn hidden(&self, text: &str, at: usize) -> Option<Range<usize>> {
        let line = self.line_of(at);
        if self.starts.get(line) != Some(&at) {
            return None;
        }
        let end_line = if let Some(level) = heading_level(self.line(text, line)) {
            let mut next = line + 1;
            let mut fenced = false;
            while next < self.starts.len() {
                let found = self.line(text, next);
                let trimmed = found.trim_start();
                if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                    fenced = !fenced;
                }
                if !fenced && heading_level(found).is_some_and(|other| other <= level) {
                    break;
                }
                next += 1;
            }
            next
        } else {
            self.fences[self.fences.binary_search_by_key(&line, |fence| fence.0).ok()?].1
        };
        let from = *self.starts.get(line + 1)?;
        let to = self.starts.get(end_line).copied().unwrap_or(text.len());
        (from < to).then_some(from..to)
    }

    /// The long fences that start folded, unless `caret` is in one.
    pub fn long_folds(&self, caret: usize) -> Vec<usize> {
        let caret = self.line_of(caret);
        self.fences
            .iter()
            .filter(|&&(open, close)| close - open - 1 > LONG_FENCE && !(open < caret && caret <= close))
            .map(|&(open, _)| self.starts[open])
            .collect()
    }
}

/// The folds of one Source editor: which lines are folded and what that
/// hides, kept up with the text.
pub struct Folds {
    revision: u64,
    outline: Outline,
    /// The folded lines' starts.
    lines: Vec<usize>,
    hidden: Vec<Range<usize>>,
}

impl Folds {
    /// Entering Source: long fences start folded (GTK's `fold_long_fences`).
    pub fn new(text: &str, caret: usize, revision: u64) -> Self {
        let outline = Outline::new(text);
        let lines = outline.long_folds(caret);
        let mut folds = Self { revision, outline, lines, hidden: Vec::new() };
        folds.refold(text);
        folds
    }

    /// Follow an edit. `old` is the text at `revision`, when still known.
    pub fn update(&mut self, old: Option<(u64, &str)>, text: &str, revision: u64) {
        if self.revision == revision {
            return;
        }
        if let Some((_, old)) = old.filter(|(at, _)| *at == self.revision) {
            self.lines = remap(&self.lines, old, text);
        }
        self.revision = revision;
        self.outline = Outline::new(text);
        self.refold(text);
    }

    /// Hide every folded range again, dropping folds that no longer can.
    fn refold(&mut self, text: &str) {
        let outline = &self.outline;
        let mut hidden = Vec::with_capacity(self.lines.len());
        self.lines.retain(|&at| outline.hidden(text, at).map(|range| hidden.push(range)).is_some());
        self.hidden = hidden;
    }

    /// Open every fold that hides `offset`: the caret is never in one.
    pub fn reveal(&mut self, text: &str, offset: usize) {
        if !self.hidden.iter().any(|range| covers(range, offset, text.len())) {
            return;
        }
        let mut kept = self.hidden.iter().map(|range| !covers(range, offset, text.len()));
        self.lines.retain(|_| kept.next().unwrap_or(true));
        self.refold(text);
    }

    /// Fold or unfold the line starting at `at`; what it then hides.
    pub fn toggle(&mut self, text: &str, at: usize) -> Option<Range<usize>> {
        let hidden = if let Some(index) = self.lines.iter().position(|&line| line == at) {
            self.lines.remove(index);
            None
        } else {
            let hidden = self.outline.hidden(text, at)?;
            self.lines.push(at);
            Some(hidden)
        };
        self.refold(text);
        hidden
    }

    pub fn folded(&self, at: usize) -> bool {
        self.lines.contains(&at)
    }

    pub fn foldable(&self, text: &str, at: usize) -> bool {
        self.outline.foldable(text, at)
    }

    pub fn hidden(&self) -> &[Range<usize>] {
        &self.hidden
    }
}

/// Whether `offset` is inside `hidden` (the note's end counts when the fold
/// runs to it).
pub fn covers(hidden: &Range<usize>, offset: usize, len: usize) -> bool {
    hidden.contains(&offset) || (hidden.end == len && offset == len)
}

/// Fold lines carried over an edit of `old` into `new`: like GTK's marks,
/// one before the edit stays, one after it moves, one inside it goes.
pub fn remap(folds: &[usize], old: &str, new: &str) -> Vec<usize> {
    let (prefix, suffix) = crate::incremental::common_ends(old.as_bytes(), new.as_bytes());
    folds
        .iter()
        .filter_map(|&at| {
            if at <= prefix {
                Some(at)
            } else if at >= old.len() - suffix {
                Some(at - (old.len() - suffix) + (new.len() - suffix))
            } else {
                None
            }
        })
        .collect()
}

/// The caret's line and column (in characters), counting from 1.
pub fn position(text: &str, caret: usize) -> (usize, usize) {
    let before = text.get(..caret).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    (line, column)
}

fn toggle(
    id: &'static str,
    label: &'static str,
    tip: &'static str,
    on: bool,
    p: &Palette,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover = Palette::alpha(p.surface_high, 0.9);
    div()
        .id(id)
        .h(px(30.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .rounded(px(15.0))
        .cursor_pointer()
        .when(on, |d| d.bg(Palette::alpha(p.primary, 0.22)).text_color(p.text))
        .when(!on, |d| d.hover(move |style| style.bg(hover)))
        .tooltip(move |_, cx| {
            // The wording is GTK's; this computer's key goes in its place.
            let tip = crate::i18n::tr(tip).replace("Ctrl+Alt+T", &crate::actions::keys("typewriter_scroll"));
            cx.new(|_| crate::tooltip::Tooltip(SharedString::from(tip), 4.0)).into()
        })
        .on_click(click)
        .child(crate::i18n::tr(label))
}

/// GTK's status bar under Source: the language, the caret's place,
/// Typewriter, Wrap lines and the encoding.
pub fn status_bar(
    p: &Palette,
    line: usize,
    column: usize,
    typewriter: (bool, impl Fn(&ClickEvent, &mut Window, &mut App) + 'static),
    wrap: (bool, impl Fn(&ClickEvent, &mut Window, &mut App) + 'static),
) -> AnyElement {
    let place = crate::i18n::trf("Ln {line}, Col {column}", &[("line", &line.to_string()), ("column", &column.to_string())]);
    div()
        .id("source-status")
        .flex_none()
        .w_full()
        .min_h(px(42.0))
        .px(px(18.0))
        .py(px(4.0))
        .ui_row()
        .items_center()
        .gap(px(14.0))
        .bg(Palette::alpha(p.surface, 0.72))
        .border_t_1()
        .border_color(Palette::alpha(p.outline, 0.6))
        .text_size(crate::theme::ui(crate::theme::LABEL))
        .text_color(p.muted)
        .child("Markdown")
        .when(line > 0, |bar| bar.child(place))
        .child(div().flex_1())
        .child(toggle("source-typewriter", "Typewriter", "Toggle typewriter scrolling (Ctrl+Alt+T)", typewriter.0, p, typewriter.1))
        .child(toggle("source-wrap", "Wrap lines", "Toggle line wrapping", wrap.0, p, wrap.1))
        .child("UTF-8")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(body: usize, fence: &str) -> String {
        let mut text = format!("# Title\n\n{fence}python\n");
        for line in 0..body {
            text.push_str(&format!("line {line}\n"));
        }
        text.push_str(fence);
        text.push_str("\nafter\n\n## Part\n\nbody\n\n# Next\n");
        text
    }

    #[test]
    fn long_fences_start_folded_and_keep_their_closing_line() {
        let text = note(41, "````");
        let outline = Outline::new(&text);
        let open = text.find("````python").unwrap();
        assert_eq!(outline.long_folds(0), [open]);
        assert!(outline.long_folds(text.find("line 3").unwrap()).is_empty());
        let hidden = outline.hidden(&text, open).unwrap();
        assert_eq!(&text[hidden.start..hidden.start + 6], "line 0");
        assert!(text[hidden.end..].starts_with("````\n"));
        assert!(Outline::new(&note(40, "```")).long_folds(0).is_empty());
    }

    #[test]
    fn a_heading_folds_its_section_and_folds_follow_edits() {
        let text = note(2, "```");
        let outline = Outline::new(&text);
        let part = text.find("## Part").unwrap();
        let hidden = outline.hidden(&text, part).unwrap();
        assert_eq!(&text[hidden], "\nbody\n\n");
        let title = outline.hidden(&text, 0).unwrap();
        assert!(text[title.end..].starts_with("# Next"));
        assert!(outline.foldable(&text, 0) && !outline.foldable(&text, text.find("after").unwrap()));
        let edited = format!("x\n{text}");
        assert_eq!(remap(&[0, part], &text, &edited), [0, part + 2]);
        let cut = text.replacen("## Part\n", "", 1);
        assert!(remap(&[part + 3], &text, &cut).is_empty());
        assert_eq!(position("ab\ncdé", 7), (2, 4));
    }

    #[test]
    fn the_caret_opens_folds_and_toggles_stick() {
        let text = note(41, "```");
        let open = text.find("```python").unwrap();
        let mut folds = Folds::new(&text, 0, 1);
        assert!(folds.folded(open) && folds.hidden().len() == 1);
        folds.reveal(&text, text.find("line 7").unwrap());
        assert!(!folds.folded(open) && folds.hidden().is_empty());
        assert!(folds.toggle(&text, open).is_some());
        assert!(folds.toggle(&text, open).is_none());
        assert!(folds.hidden().is_empty());
    }
}
