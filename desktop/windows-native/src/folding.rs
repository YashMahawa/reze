//! GTK Source folding. RichEdit counts UTF-16 units and one CR per paragraph.
//! The editor normalizes those breaks to LF before indexing.
use std::ops::Range;

const LONG_FENCE: usize = 40;

fn heading_level(line: &str) -> Option<usize> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])).then_some(hashes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Fence {
    marker: u8,
    run: usize,
    closes: bool,
}

fn fence_line(line: &str) -> Option<Fence> {
    let trimmed = line.trim_start_matches([' ', '\t', '>']).trim_start();
    let marker = trimmed.bytes().next().filter(|&b| b == b'`' || b == b'~')?;
    let run = trimmed.bytes().take_while(|&b| b == marker).count();
    let rest = &trimmed[run..];
    (run >= 3 && !(marker == b'`' && rest.contains('`'))).then_some(Fence { marker, run, closes: rest.trim().is_empty() })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Syntax {
    heading: Option<usize>,
    fence: Option<Fence>,
    // GTK's heading scan toggles even on mismatched markers, but not quoted ones.
    toggle: bool,
}

impl Syntax {
    fn new(line: &str) -> Self {
        let trimmed = line.trim_start();
        Self {
            heading: heading_level(line),
            fence: fence_line(line),
            toggle: trimmed.starts_with("```") || trimmed.starts_with("~~~"),
        }
    }
}

fn long_fences(lines: &[Syntax], longer_than: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut open: Option<(usize, Fence)> = None;
    for (index, line) in lines.iter().enumerate() {
        let Some(marker) = line.fence else { continue };
        match open {
            None => open = Some((index, marker)),
            Some((start, fence)) if marker.marker == fence.marker && marker.run >= fence.run && marker.closes => {
                if index - start - 1 > longer_than {
                    found.push((start, index));
                }
                open = None;
            }
            _ => {}
        }
    }
    found
}

#[derive(Default)]
pub struct Folding {
    starts: Vec<usize>,
    // Defer shifting the suffix after typing. Moving to another line only
    // needs to settle the starts crossed since the previous edit.
    suffix: usize,
    shift: isize,
    length: usize,
    lines: Vec<Syntax>,
    fences: Vec<(usize, usize)>,
    // Opening line .. first visible line after the fold, including nested folds.
    folds: Vec<Range<usize>>,
    // Disjoint hidden line ranges for painting and caret checks.
    hidden: Vec<Range<usize>>,
}

impl Folding {
    pub fn new(source: &str) -> Self {
        let mut this = Self::default();
        for line in source.split('\n') {
            this.starts.push(this.length);
            this.lines.push(Syntax::new(line));
            this.length += line.encode_utf16().count() + 1;
        }
        this.length -= 1;
        this.fences = long_fences(&this.lines, 0);
        this
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn count(&self) -> usize {
        self.lines.len()
    }

    pub fn start(&self, line: usize) -> usize {
        match self.starts.get(line) {
            None => self.length,
            Some(&at) if line >= self.suffix => at.wrapping_add_signed(self.shift),
            Some(&at) => at,
        }
    }

    pub fn line_of(&self, at: usize) -> usize {
        let mut low = 0;
        let mut high = self.count();
        while high > low + 1 {
            let mid = (low + high) / 2;
            if self.start(mid) <= at {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }

    fn close(&self, line: usize) -> Option<usize> {
        self.fences.binary_search_by_key(&line, |pair| pair.0).ok().map(|i| self.fences[i].1)
    }

    pub fn arrow(&self, line: usize) -> bool {
        self.lines[line].heading.is_some() || self.close(line).is_some()
    }

    fn fold_end(&self, line: usize, level: usize) -> usize {
        let mut fenced = false;
        for next in line + 1..self.count() {
            fenced ^= self.lines[next].toggle;
            if !fenced && self.lines[next].heading.is_some_and(|other| other <= level) {
                return next;
            }
        }
        self.count()
    }

    fn fold_range(&self, line: usize) -> Option<Range<usize>> {
        let end = match self.lines.get(line)?.heading {
            Some(level) => self.fold_end(line, level),
            None => self.close(line)?, // GTK keeps the closing marker visible.
        };
        (self.start(line + 1) < self.start(end)).then_some(line..end)
    }

    fn body(&self, fold: &Range<usize>) -> Range<usize> {
        self.start(fold.start + 1)..self.start(fold.end)
    }

    fn refold(&mut self) {
        self.folds.sort_unstable_by_key(|fold| fold.start);
        self.hidden.clear();
        for fold in &self.folds {
            if let Some(last) = self.hidden.last_mut().filter(|last| last.end > fold.start) {
                last.end = last.end.max(fold.end);
            } else {
                self.hidden.push(fold.start + 1..fold.end);
            }
        }
    }

    pub fn bodies(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.hidden.iter().map(|lines| self.start(lines.start)..self.start(lines.end))
    }

    pub fn hiding(&self, at: usize) -> Option<Range<usize>> {
        let index = self.hidden.partition_point(|lines| self.start(lines.end) <= at);
        let lines = self.hidden.get(index)?;
        let start = self.start(lines.start);
        (start <= at).then(|| start..self.start(lines.end))
    }

    pub fn hidden(&self, at: usize) -> bool {
        self.hiding(at).is_some()
    }

    pub fn folded(&self, line: usize) -> bool {
        self.folds.binary_search_by_key(&line, |fold| fold.start).is_ok()
    }

    pub fn toggle(&mut self, line: usize) -> Option<Range<usize>> {
        let fold = self.fold_range(line)?;
        if let Some(index) = self.folds.iter().position(|old| old.start == line) {
            self.folds.remove(index);
        } else {
            self.folds.push(fold.clone());
        }
        self.refold();
        Some(self.body(&fold))
    }

    pub fn fold_long_fences(&mut self, caret: usize) {
        let caret = self.line_of(caret);
        let mut opening = Vec::new();
        for &(open, close) in &self.fences {
            if close - open - 1 > LONG_FENCE && !(open < caret && caret <= close) && !self.folded(open) {
                opening.push(open..close);
            }
        }
        self.folds.extend(opening);
        self.refold();
    }

    pub fn unfold_around(&mut self, at: usize) -> Option<Range<usize>> {
        if !self.hidden(at) {
            return None;
        }
        let mut changed = at..at;
        for fold in std::mem::take(&mut self.folds) {
            let body = self.body(&fold);
            if body.contains(&at) {
                changed.start = changed.start.min(body.start);
                changed.end = changed.end.max(body.end);
            } else {
                self.folds.push(fold);
            }
        }
        self.refold();
        Some(changed)
    }

    /// EN_CHANGE gives no range. Typing and ReplaceSel replace the old
    /// selection up to the new caret (Backspace and Delete extend it).
    /// Undo, IME and external replacements can edit elsewhere.
    pub fn changed(
        &mut self, before: &[u16], after: &[u16], selection: Option<(usize, usize)>, caret: usize,
    ) -> Option<Range<usize>> {
        let delta = after.len() as isize - before.len() as isize;
        let known = selection.and_then(|(from, to)| {
            let end = caret.checked_add_signed(-delta)?;
            let start = from.min(caret);
            (start <= end && end <= before.len() && end >= to && (end == to || caret == from)).then_some(start..end)
        });
        let old = known.unwrap_or_else(|| {
            let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
            let suffix = before[prefix..].iter().rev().zip(after[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
            prefix..before.len() - suffix
        });
        let inserted = old.start..old.end.saturating_add_signed(delta);
        // Undo can bring back hidden formatting even after a fold was opened.
        let refresh = !inserted.is_empty() && (selection.is_none()
            || self.hidden(old.start.saturating_sub(1)) || self.hidden(old.start) || self.hidden(old.end));
        let dirty = self.edit(old, delta, |span| String::from_utf16_lossy(&after[span]).replace('\r', "\n"));
        match dirty {
            Some(range) if refresh => Some(range.start.min(inserted.start)..range.end.max(inserted.end)),
            None if refresh => Some(inserted),
            _ => dirty,
        }
    }

    /// Read just the affected logical lines from the updated storage. The
    /// returned span needs hidden formatting refreshed after the edit.
    pub fn edit(&mut self, old: Range<usize>, delta: isize, read: impl FnOnce(Range<usize>) -> String) -> Option<Range<usize>> {
        let first = self.line_of(old.start);
        let last = self.line_of(old.end);
        let from = self.start(first);
        let end = self.start(last + 1) - usize::from(last + 1 < self.count());
        let text = read(from..end.saturating_add_signed(delta));
        let new_length = self.length.saturating_add_signed(delta);
        let emptied_body = text.is_empty() && last + 1 == self.count() && self.folded(first.saturating_sub(1));
        if first == last && !emptied_body && !text.contains('\n') && self.lines[first] == Syntax::new(&text) {
            self.length = new_length;
            let next = first + 1;
            if self.shift == 0 {
                self.suffix = next;
            }
            for start in &mut self.starts[self.suffix.min(next)..self.suffix.max(next)] {
                // Deferred coordinates are relative to the shift and may
                // wrap below zero. start() adds it back before comparison.
                *start = start.wrapping_add_signed(if next < self.suffix { -self.shift } else { self.shift });
            }
            self.suffix = next;
            self.shift += delta;
            return None;
        }

        // Moving or changing a marker can change a distant fold. Follow
        // its opening text across insertions, even at the line start.
        let moved = |at: usize| {
            if at < old.start { at } else { at.max(old.end).saturating_add_signed(delta) }
        };
        let mut anchors = Vec::new();
        for fold in std::mem::take(&mut self.folds) {
            let body = self.body(&fold);
            let start = self.start(fold.start);
            // Deleting the entire opener must not transfer its fold to
            // whichever heading happens to replace it.
            let removed = old.start <= start && old.end >= body.start;
            anchors.push(((!removed).then(|| moved(start)), moved(body.start)..moved(body.end)));
        }
        self.length = new_length;
        for start in &mut self.starts[self.suffix..] {
            *start = start.wrapping_add_signed(self.shift);
        }
        for start in &mut self.starts[last + 1..] {
            *start = moved(*start);
        }
        self.shift = 0;
        self.suffix = 0;
        let mut at = from;
        self.starts.splice(first..=last, text.split('\n').map(|line| {
            let start = at;
            at += line.encode_utf16().count() + 1;
            start
        }));
        self.lines.splice(first..=last, text.split('\n').map(Syntax::new));
        self.fences = long_fences(&self.lines, 0);
        // A fold merely shifted by the edit already has the right formatting.
        let mut dirty = new_length..0;
        for (anchor, previous) in anchors {
            let next = anchor.and_then(|at| self.fold_range(self.line_of(at)));
            if let Some(fold) = &next {
                let body = self.body(fold);
                if !self.folded(fold.start) {
                    self.folds.push(fold.clone());
                }
                if previous == body {
                    continue;
                }
                dirty.start = dirty.start.min(body.start);
                dirty.end = dirty.end.max(body.end);
            }
            dirty.start = dirty.start.min(previous.start);
            dirty.end = dirty.end.max(previous.end);
        }
        self.refold();
        (!dirty.is_empty()).then_some(dirty)
    }
}

/// Change only the hidden bit, without moving RichEdit's selection or
/// recording a formatting operation in the note's undo history.
#[cfg(windows)]
pub unsafe fn format(
    document: &windows::Win32::UI::Controls::RichEdit::ITextDocument,
    clear: Option<Range<usize>>,
    bodies: impl Iterator<Item = Range<usize>>,
) {
    use windows::Win32::UI::Controls::RichEdit::{tomConstants, tomFalse, tomResume, tomSuspend, tomTrue};
    let saved = document.GetSaved();
    if document.Undo(tomSuspend.0).is_err() {
        return;
    }
    let frozen = document.Freeze().is_ok();
    let set = |span: Range<usize>, hidden| {
        if !span.is_empty() {
            if let Ok(font) = document.Range(span.start as i32, span.end as i32).and_then(|range| range.GetFont()) {
                let _ = font.SetHidden(hidden);
            }
        }
    };
    if let Some(span) = clear {
        set(span, tomFalse.0);
    }
    for span in bodies {
        set(span, tomTrue.0);
    }
    if frozen {
        let _ = document.Unfreeze();
    }
    let _ = document.Undo(tomResume.0);
    if let Ok(saved) = saved {
        let _ = document.SetSaved(tomConstants(saved));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_need_one_to_six_leading_hashes_and_space_or_tab() {
        assert_eq!(heading_level("# Title"), Some(1));
        assert_eq!(heading_level("######\tTitle"), Some(6));
        for line in ["#Title", " # Title", "####### Title", "##", " Title"] {
            assert_eq!(heading_level(line), None);
        }
    }

    #[test]
    fn offsets_count_utf16_and_keep_the_final_empty_line() {
        let note = Folding::new("🍎\nλ\n");
        assert_eq!(note.count(), 3);
        assert_eq!((note.start(0), note.start(1), note.start(2)), (0, 3, 5));
        assert_eq!((0..=5).map(|at| note.line_of(at)).collect::<Vec<_>>(), [0, 0, 0, 1, 1, 2]);
        assert_eq!(Folding::new("").count(), 1);
    }

    #[test]
    fn only_matching_fences_with_a_body_get_arrows() {
        let note = Folding::new("> ````svg\n```\n~~~\n````info\n> ````\n~~~\n~~~\n```a`\ntext\n```\n");
        assert_eq!(note.fences, [(0, 4)]);
        assert!(note.arrow(0) && !note.arrow(4));
        assert!(!note.arrow(5) && !note.arrow(7) && !note.arrow(9));
    }

    #[test]
    fn only_over_forty_body_lines_start_folded_and_the_caret_wins() {
        for n in [40, 41] {
            let mut note = Folding::new(&format!("~~~~mermaid\n{}~~~~\nafter", "x\n".repeat(n)));
            assert_eq!(note.fences, [(0, n + 1)]);
            note.fold_long_fences(note.start(n));
            note.fold_long_fences(note.start(n + 1));
            assert!(!note.folded(0));
            note.fold_long_fences(0);
            assert_eq!(note.folded(0), n > LONG_FENCE);
        }
    }

    #[test]
    fn sections_ignore_headings_in_code_and_nested_folds_survive() {
        let mut note = Folding::new("# A\n## B\n```svg\n# inside\n```\n## C\nbody\n# D\n");
        assert_eq!(note.toggle(2), Some(note.start(3)..note.start(4)));
        assert!(!note.hidden(note.start(4)));
        assert_eq!(note.toggle(1), Some(note.start(2)..note.start(5)));
        assert_eq!(note.toggle(0), Some(note.start(1)..note.start(7)));
        note.toggle(0);
        assert!(note.hidden(note.start(3)));
        assert!(!note.hidden(note.start(5)));
        note.unfold_around(note.start(3));
        assert_eq!(note.bodies().count(), 0);
        assert!(note.arrow(7) && note.toggle(7).is_none());
        assert_eq!(Folding::new("# A\nx").toggle(0), Some(4..5));
    }

    fn replace(note: &mut Folding, source: &mut String, old: Range<usize>, with: &str) -> Option<Range<usize>> {
        let start = source[..old.start].encode_utf16().count();
        let end = source[..old.end].encode_utf16().count();
        let delta = with.encode_utf16().count() as isize - (end - start) as isize;
        source.replace_range(old, with);
        let units: Vec<_> = source.encode_utf16().collect();
        let dirty = note.edit(start..end, delta, |span| String::from_utf16(&units[span]).unwrap());
        let fresh = Folding::new(source);
        assert_eq!(note.count(), fresh.count());
        assert_eq!(note.fences, fresh.fences);
        for line in 0..=fresh.count() {
            assert_eq!(note.start(line), fresh.start(line));
        }
        dirty
    }

    #[test]
    fn prose_edits_move_offsets_without_refolding_and_markers_follow_their_text() {
        let mut source = String::from("first\nsecond\n# A\n~~~\nx\n~~~\n# B\nend");
        let mut note = Folding::new(&source);
        note.toggle(2);
        note.toggle(3);
        for (at, text) in [(7, "🍎"), (7, "more"), (0, "a"), (8, "b")] {
            assert!(replace(&mut note, &mut source, at..at, text).is_none());
            assert!(note.hidden(note.start(4)));
        }
        let at = source.find("# A").unwrap();
        assert!(replace(&mut note, &mut source, at..at, "# A\n").is_none());
        assert!(note.folded(3) && note.folded(4) && !note.folded(2));
        let close = source.rfind("~~~").unwrap();
        replace(&mut note, &mut source, close..close + 1, "");
        assert!(!note.folded(4));
        replace(&mut note, &mut source, close..close, "~");
        assert!(note.arrow(4));
        replace(&mut note, &mut source, 0..at + 4, "");
        assert!(note.folded(0));
        replace(&mut note, &mut source, 0..1, "");
        assert!(!note.folded(0));
    }

    #[test]
    fn deleting_an_opener_does_not_fold_the_next_section() {
        let mut source = String::from("# A\ntext\n# B\nbody");
        let mut note = Folding::new(&source);
        note.toggle(0);
        replace(&mut note, &mut source, 0..9, "");
        assert_eq!(note.bodies().count(), 0);
        note.toggle(0);
        replace(&mut note, &mut source, 4..8, "");
        assert!(!note.folded(0));
    }

    #[test]
    fn new_peer_heading_shortens_the_hidden_range() {
        let mut source = String::from("# A\nfirst\nsecond\nend");
        let mut note = Folding::new(&source);
        note.toggle(0);
        assert!(replace(&mut note, &mut source, 10..10, "# ").is_some());
        assert_eq!(note.bodies().collect::<Vec<_>>(), [4..10]);
        assert!(replace(&mut note, &mut source, 10..12, "").is_some());
        assert!(note.hidden(note.start(3)));
    }

    #[test]
    fn typing_after_a_hidden_newline_clears_inherited_formatting() {
        let mut note = Folding::new("~~~\nbody\n~~~");
        note.toggle(0);
        let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let before = units("~~~\rbody\r~~~");
        let after = units("~~~\rbody\r ~~~");
        assert_eq!(note.changed(&before, &after, Some((9, 9)), 10), Some(9..10));
        assert_eq!(note.bodies().collect::<Vec<_>>(), [4..9]);
    }

    #[test]
    fn rich_edit_replacements_and_undo_track_the_original_opener() {
        let mut text = String::from("a\r# H\rbody");
        let mut note = Folding::new(&text.replace('\r', "\n"));
        note.toggle(1);
        for (new, selection, caret, opener) in [
            ("a🍎\r# H\rbody", Some((1, 1)), 3, 1),
            ("a\r# H\rbody", Some((3, 3)), 1, 1),
            ("a\r# H\r# H\rbody", Some((2, 2)), 6, 2),
            ("a\r# H\rbody", Some((2, 6)), 2, 1),
            ("first\ra\r# H\rbody", None, 6, 2),
        ] {
            let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
            note.changed(&units(&text), &units(new), selection, caret);
            assert!(note.folded(opener));
            assert_eq!(note.length(), units(new).len());
            assert!(note.hidden(note.length() - 1));
            text = new.to_owned();
        }
    }

}
