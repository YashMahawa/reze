//! Live and Source built part by part, so typing or moving the caret in a
//! long note builds and shapes only what changed (GTK builds the whole
//! layout off the main thread and restyles the changed window: `live.rs`
//! `Prepared`, `changed_window`).
//!
//! The note is cut into parts where parsing a part alone gives exactly
//! what parsing the whole note gives there (`part_starts`). Each part is
//! built on its own (`live::build_part`) and kept, with what it depended
//! on: its text (and a few bytes around it, which `build` reads), where
//! the caret was if it was near, and the counters the build numbers
//! things by (step decks, code blocks, uses of each picture). A new build
//! takes every part that still matches from the last page, its offsets
//! moved past the edit, and builds only the rest: the edited part and the
//! parts the caret left and entered. A note that defines link references
//! or footnotes, which resolve across the whole note, is one part.
//!
//! The page it gives is the one `live::build` gives, except that cards are
//! numbered part by part (the same cards, in another order); the tests
//! hold the two to that. With it comes, per item, the last layout's item
//! that can be kept (`Page::layout_reusing`): a kept part's items, and
//! items of rebuilt parts that lay out exactly as before
//! (`page::same_layout`).
//!
//! Read is built whole (one parse gives every block and its numbering)
//! and gets the same layout reuse through `match_items`.

use std::collections::HashMap;
use std::ops::Range;

use crate::live::{self, Flavor};
use crate::page::{self, Item, ItemKind, Page};
use crate::read::Context;
use crate::richtext::{BoxContent, Paragraph, Piece};

/// Where an item's layout can come from: the last layout's item and how
/// far its text offsets moved.
pub type Reuse = Option<(usize, isize)>;

/// Each block formula's and diagram's last drawing in Live, by where its
/// source starts, with the zoom it was made at: it stands in, at its size,
/// while an edited one is drawn.
#[derive(Default)]
pub struct Drawn(HashMap<usize, (ItemKind, f32)>);

impl Drawn {
    /// Keep the drawings on their blocks over an edit that turned `removed`
    /// into `added` bytes; a block replaced whole loses its.
    pub fn shift(&mut self, removed: &Range<usize>, added: usize) {
        if self.0.is_empty() {
            return;
        }
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .filter_map(|(start, drawn)| {
                if start < removed.start {
                    Some((start, drawn))
                } else {
                    (start >= removed.end).then(|| (start - removed.len() + added, drawn))
                }
            })
            .collect();
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Note the drawings `page` has, and give each figure still waiting the
    /// one its block last showed.
    pub fn hold(&mut self, page: &mut Page) {
        for item in &mut page.items {
            let ItemKind::Figure { content, .. } = &item.kind else { continue };
            let blank = matches!(content, BoxContent::Empty | BoxContent::Image(None));
            if !blank && !item.awaits {
                self.0.insert(item.source.start, (item.kind.clone(), page.zoom));
            } else if blank && item.awaits {
                if let Some((kind, _)) = self.0.get(&item.source.start).filter(|(_, zoom)| *zoom == page.zoom) {
                    item.kind = kind.clone();
                }
            }
        }
    }
}

/// Parts are at least this long (bytes), so a note of short paragraphs is
/// not a part per line.
const MIN_PART: usize = 1024;

/// How far around a part `live::build_part` reads the note.
const MARGIN: usize = 4;

/// One part as it was built.
struct Part {
    range: Range<usize>,
    /// Its items and cards on the page built.
    items: Range<usize>,
    cards: Range<usize>,
    /// The caret or selection, from the part's start, when it reached the
    /// part (Live shows the Markdown there).
    active: Option<(isize, isize)>,
    /// `Context::reveal` likewise: point, line, selection and found, from
    /// the part's start (-2 when there is none).
    reveal: Option<[isize; 7]>,
    /// What Source's folds hid of it, from its start.
    folded: Vec<(usize, usize)>,
    /// Step decks numbered before it, and how many it numbered.
    decks: (usize, usize),
    /// Code blocks numbered before it, and the ones it added.
    code: (usize, Vec<String>),
    /// Each picture it showed: shown how often before it, and how often in it.
    images: Vec<(String, usize, usize)>,
    waiting: bool,
}

/// The parts of the editor pane's last page.
pub struct LiveCache {
    /// What the parts were built with besides the text and the caret.
    settings: Option<(Flavor, u64)>,
    /// `Context::landed` at the last build.
    landed: u64,
    parts: Vec<Part>,
    min_part: usize,
}

impl Default for LiveCache {
    fn default() -> Self {
        Self { settings: None, landed: 0, parts: Vec::new(), min_part: MIN_PART }
    }
}

/// What a build did, for `REZE_DEBUG_EDIT`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub parts: usize,
    pub built: usize,
    pub items: usize,
    pub kept: usize,
}

impl LiveCache {
    pub fn clear(&mut self) {
        self.settings = None;
        self.parts.clear();
    }

    /// The editor's page for `text`, as `live::build` builds it, taking
    /// unchanged parts from `old`: the page this cache built last.
    /// `settings` stands for everything else the build reads (size,
    /// palette, toggles, pictures landed…): when it differs nothing is
    /// kept. Also gives, per item, the old layout's item to keep.
    pub fn build(&mut self, text: &str, flavor: Flavor, active: Range<usize>, settings: u64, old: Page, cx: &mut Context) -> (Page, Vec<Reuse>, Stats) {
        let Page { text: old_text, items: old_items, cards: old_cards, .. } = old;
        // The old page must be the one these parts describe.
        let consistent = self.settings == Some((flavor, settings))
            && self.parts.last().is_some_and(|part| part.range.end == old_text.len() && part.items.end == old_items.len() && part.cards.end == old_cards.len());
        let old_parts = if consistent { std::mem::take(&mut self.parts) } else { Vec::new() };
        let mut old_items: Vec<Option<Item>> = if consistent { old_items.into_iter().map(Some).collect() } else { Vec::new() };
        let old_len = old_text.len();
        let new_len = text.len();
        let (prefix, suffix) = if consistent { common_ends(old_text.as_bytes(), text.as_bytes()) } else { (0, 0) };
        let delta = new_len as isize - old_len as isize;
        // Where a new offset was in the old text (bounds of the edit).
        let edit_end = new_len - suffix;
        let back = |at: usize, high: bool| -> usize {
            if at <= prefix {
                at
            } else if at >= edit_end {
                at.wrapping_add_signed(-delta)
            } else if high {
                old_len - suffix
            } else {
                prefix
            }
        };

        // Something drawn arrived: the parts waiting for it are built again.
        let landed = std::mem::replace(&mut self.landed, cx.landed) != cx.landed;
        let starts = part_starts(text, self.min_part);
        let mut page = Page { zoom: cx.zoom, ..Page::default() };
        // An edit leaves nearly as many items as there were.
        page.items.reserve_exact(old_items.len() + old_items.len() / 16);
        page.cards.reserve_exact(old_cards.len());
        let mut reuse: Vec<Reuse> = Vec::with_capacity(old_items.len() + old_items.len() / 16);
        let mut parts: Vec<Part> = Vec::with_capacity(starts.len());
        let mut decks = 0usize;
        let mut waiting = cx.waiting;
        let mut stats = Stats { parts: starts.len(), ..Default::default() };
        for (index, &start) in starts.iter().enumerate() {
            let end = starts.get(index + 1).copied().unwrap_or(new_len);
            let meets = |range: &Range<usize>| range.start <= end && range.end >= start;
            let touched = flavor == Flavor::Live
                && (meets(&active) || cx.reveal.as_ref().is_some_and(|reveal| meets(&reveal.line) || reveal.found.as_ref().is_some_and(meets)));
            let relative = |at: usize| (at as isize - start as isize).clamp(-1, (end - start) as isize + 1);
            let part_active = touched.then(|| (relative(active.start), relative(active.end)));
            let part_reveal = cx.reveal.as_ref().filter(|_| touched).map(|reveal| {
                let pair = |range: &Option<Range<usize>>| range.as_ref().map_or((-2, -2), |range| (relative(range.start), relative(range.end)));
                let (selection, found) = (pair(&reveal.selection), pair(&reveal.found));
                [relative(reveal.point), relative(reveal.line.start), relative(reveal.line.end), selection.0, selection.1, found.0, found.1]
            });
            let part_folded: Vec<(usize, usize)> = cx.folded.iter()
                .filter(|hidden| hidden.start <= end && hidden.end > start)
                .map(|hidden| (hidden.start.saturating_sub(start), hidden.end.min(end + 1) - start))
                .collect();
            // The same bytes (with the margin `build_part` reads) before the
            // edit, or after it, moved.
            let before = (end + MARGIN).min(new_len) <= prefix;
            let after = start.saturating_sub(MARGIN) >= edit_end && start >= MARGIN;
            let candidate = if !consistent {
                None
            } else if before {
                Some((start..end, 0isize))
            } else if after {
                Some((start.wrapping_add_signed(-delta)..end.wrapping_add_signed(-delta), delta))
            } else {
                None
            };
            let kept = candidate.and_then(|(range, shift)| {
                let at = old_parts.binary_search_by_key(&range.start, |part| part.range.start).ok()?;
                let part = &old_parts[at];
                let fits = part.range == range
                    && (range.start == 0) == (start == 0)
                    && (range.end == old_len) == (end == new_len)
                    && part.active == part_active
                    && part.reveal == part_reveal
                    && part.folded == part_folded
                    && !(part.waiting && landed)
                    && (part.decks.1 == 0 || part.decks.0 == decks)
                    && (part.code.1.is_empty() || part.code.0 == cx.code.len())
                    && part.images.iter().all(|(target, before, _)| cx.image_uses.get(target).copied().unwrap_or(0) == *before)
                    && part.items.clone().all(|item| old_items.get(item).is_some_and(Option::is_some));
                fits.then_some((at, shift))
            });
            let item_base = page.items.len();
            let card_base = page.cards.len();
            let record = match kept {
                Some((at, shift)) => {
                    let part = &old_parts[at];
                    for item in part.items.clone() {
                        let Some(mut moved) = old_items[item].take() else { continue };
                        shift_item(&mut moved, shift);
                        moved.card = moved.card.map(|card| card - part.cards.start + card_base);
                        page.items.push(moved);
                        reuse.push(Some((item, shift)));
                    }
                    for card in part.cards.clone() {
                        let mut card = old_cards[card].clone();
                        card.parent = card.parent.map(|parent| parent - part.cards.start + card_base);
                        page.cards.push(card);
                    }
                    decks += part.decks.1;
                    cx.code.extend(part.code.1.iter().cloned());
                    for (target, before, count) in &part.images {
                        cx.image_uses.insert(target.clone(), before + count);
                    }
                    waiting |= part.waiting;
                    stats.kept += part.items.len();
                    Part {
                        range: start..end,
                        items: item_base..page.items.len(),
                        cards: card_base..page.cards.len(),
                        active: part_active,
                        reveal: part_reveal,
                        folded: part_folded,
                        decks: (decks - part.decks.1, part.decks.1),
                        code: (cx.code.len() - part.code.1.len(), part.code.1.clone()),
                        images: part.images.clone(),
                        waiting: part.waiting,
                    }
                }
                None => {
                    stats.built += 1;
                    let decks_before = decks;
                    let code_before = cx.code.len();
                    let uses_before = cx.image_uses.clone();
                    cx.waiting = false;
                    // Away from the caret nothing in the part may touch it.
                    let shown_active = if touched || flavor == Flavor::Source { active.clone() } else { usize::MAX..usize::MAX };
                    let built = live::build_part(text, start..end, flavor, shown_active, &mut decks, cx);
                    let part_waiting = cx.waiting;
                    waiting |= part_waiting;
                    let mut images: Vec<(String, usize, usize)> = cx.image_uses.iter()
                        .filter_map(|(target, count)| {
                            let before = uses_before.get(target).copied().unwrap_or(0);
                            (*count != before).then(|| (target.clone(), before, count - before))
                        })
                        .collect();
                    images.sort();
                    // Layouts of the old items here that lay out the same.
                    let low = back(start, false);
                    let high = back(end, true).max(low + 1);
                    let mut by_source: HashMap<(usize, usize), usize> = HashMap::new();
                    let first = old_parts.partition_point(|part| part.range.end <= low);
                    for part in old_parts[first..].iter().take_while(|part| part.range.start < high) {
                        for item in part.items.clone() {
                            if let Some(old) = old_items.get(item).and_then(Option::as_ref) {
                                if matches!(old.kind, ItemKind::Text(_) | ItemKind::Table(_)) {
                                    by_source.entry((old.source.start, old.source.end)).or_insert(item);
                                }
                            }
                        }
                    }
                    for mut item in built.items {
                        let hint = matching(&by_source, &item, delta, |at| old_items.get(at).and_then(Option::as_ref));
                        stats.kept += usize::from(hint.is_some());
                        item.card = item.card.map(|card| card + card_base);
                        page.items.push(item);
                        reuse.push(hint);
                    }
                    for mut card in built.cards {
                        card.parent = card.parent.map(|parent| parent + card_base);
                        page.cards.push(card);
                    }
                    Part {
                        range: start..end,
                        items: item_base..page.items.len(),
                        cards: card_base..page.cards.len(),
                        active: part_active,
                        reveal: part_reveal,
                        folded: part_folded,
                        decks: (decks_before, decks - decks_before),
                        code: (code_before, cx.code[code_before..].to_vec()),
                        images,
                        waiting: part_waiting,
                    }
                }
            };
            parts.push(record);
        }
        cx.waiting = waiting;
        let mut buffer = old_text;
        buffer.clear();
        buffer.push_str(text);
        page.text = buffer;
        stats.items = page.items.len();
        self.parts = parts;
        self.settings = Some((flavor, settings));
        (page, reuse, stats)
    }
}

/// The old item at `item`'s offsets (or at them before the edit moved
/// them by `delta`) when it lays out the same.
fn matching<'a>(by_source: &HashMap<(usize, usize), usize>, item: &Item, delta: isize, old: impl Fn(usize) -> Option<&'a Item>) -> Reuse {
    let find = |shift: isize| -> Reuse {
        let start = item.source.start.checked_add_signed(-shift)?;
        let end = item.source.end.checked_add_signed(-shift)?;
        let &index = by_source.get(&(start, end))?;
        page::same_layout(old(index)?, item, shift).then_some((index, shift))
    };
    find(0).or_else(|| if delta != 0 { find(delta) } else { None })
}

/// For a page built whole (Read): per item of `new`, the item of `old`
/// that lays out the same, at the same offsets or moved by the change in
/// the text's length.
pub fn match_items(old: &Page, new: &Page) -> Vec<Reuse> {
    if old.items.is_empty() {
        return vec![None; new.items.len()];
    }
    let delta = new.text.len() as isize - old.text.len() as isize;
    let mut by_source: HashMap<(usize, usize), usize> = HashMap::with_capacity(old.items.len());
    for (index, item) in old.items.iter().enumerate() {
        if matches!(item.kind, ItemKind::Text(_) | ItemKind::Table(_)) {
            by_source.entry((item.source.start, item.source.end)).or_insert(index);
        }
    }
    new.items.iter().map(|item| matching(&by_source, item, delta, |at| old.items.get(at))).collect()
}

/// Move every text offset in `item` by `delta`. Not `anchor`: in Live it
/// is an offset in a widget's own Markdown (a table's, a deck's), not the
/// note's.
fn shift_item(item: &mut Item, delta: isize) {
    if delta == 0 {
        return;
    }
    page::shift_range(&mut item.source, delta);
    let fix = |paragraph: &mut Paragraph| {
        for piece in &mut paragraph.pieces {
            match piece {
                Piece::Text { source, .. } | Piece::Box { source, .. } | Piece::Hidden { source } => page::shift_range(source, delta),
            }
        }
    };
    match &mut item.kind {
        ItemKind::Text(paragraphs) => paragraphs.iter_mut().for_each(fix),
        ItemKind::Table(table) => table.rows.iter_mut().flatten().for_each(|cell| fix(&mut cell.paragraph)),
        _ => {}
    }
}

/// The lengths of the common start and end of `old` and `new`, not
/// overlapping in either.
pub(crate) fn common_ends(old: &[u8], new: &[u8]) -> (usize, usize) {
    const STEP: usize = 64;
    let most = old.len().min(new.len());
    let mut prefix = 0;
    while prefix + STEP <= most && old[prefix..prefix + STEP] == new[prefix..prefix + STEP] {
        prefix += STEP;
    }
    while prefix < most && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let room = most - prefix;
    let mut suffix = 0;
    while suffix + STEP <= room && old[old.len() - suffix - STEP..old.len() - suffix] == new[new.len() - suffix - STEP..new.len() - suffix] {
        suffix += STEP;
    }
    while suffix < room && old[old.len() - suffix - 1] == new[new.len() - suffix - 1] {
        suffix += 1;
    }
    (prefix, suffix)
}

/// Where `text` can be cut into parts that each parse alone as they parse
/// within the whole note (pulldown-cmark's block structure starts afresh
/// there), and that `live::build_part` builds alone as `live::build` does:
/// the start of a line that follows an empty line ("\n\n" before it) after
/// a line that is not indented, starts at its first column with a plain
/// block (not a list item, which
/// may continue a loose list, nor `---`/`+++`, which could open front
/// matter at a part's start), outside fenced code (as the parser and as
/// Live's own fence toggle see it), raw HTML that runs past empty lines
/// (comments, `<pre>`, `<script>`, `<style>`, `<textarea>`, `<?`, `<!X`,
/// CDATA) and front matter. Parts are at least `min` bytes. Only the
/// start (0) when the note defines link references or footnotes, which
/// resolve across the whole note. A `]:` elsewhere (`a[1]:` in code or in a
/// sentence) is not a definition (`defines`).
pub fn part_starts(text: &str, min: usize) -> Vec<usize> {
    let mut starts = vec![0];
    // Looked for line by line only where one could be.
    let may_define = text.contains("]:");
    let mut lines = text.split_inclusive('\n');
    let mut at = 0usize;
    let mut toggle_in_front = false;
    // Front matter: until its closing line.
    let first = text.split('\n').next().unwrap_or_default().trim_end();
    if first == "---" || first == "+++" {
        let mut closed = false;
        for line in lines.by_ref() {
            at += line.len();
            // Live reveals it at the caret, where its lines toggle fences too.
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                toggle_in_front = !toggle_in_front;
            }
            if at == line.len() {
                continue;
            }
            if matches!(line.trim_end(), "---" | "..." | "+++") {
                closed = true;
                break;
            }
        }
        if !closed {
            return starts;
        }
    }
    // Fenced code as the parser sees it (character, length, indent), and
    // Live's own toggle on any line starting with a fence.
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut toggle = toggle_in_front;
    // The end marker of an open raw HTML block, lower case.
    let mut html: Option<&'static str> = None;
    let mut previous_empty = false;
    // Whether the last line with text was indented: indented code may hold
    // the empty lines after it until a line shows it has ended, which the
    // end of a part would not.
    let mut indented = false;
    for line in lines {
        let start = at;
        at += line.len();
        let body = line.strip_suffix('\n').unwrap_or(line);
        let open = fence.is_some() || toggle || html.is_some();
        if previous_empty && !indented && !open && start - starts.last().copied().unwrap_or(0) >= min && plain_start(body) {
            starts.push(start);
        }
        previous_empty = body.is_empty();
        if !body.trim().is_empty() {
            indented = body.starts_with([' ', '\t']);
        }
        let indent = body.len() - body.trim_start_matches(' ').len();
        let rest = &body[indent..];
        let trimmed = body.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            toggle = !toggle;
        }
        // A line indented less than its fence may have left the list item,
        // and the code, behind.
        if may_define && fence.is_none_or(|(_, _, opened)| indent < opened) && defines(text, start, body) {
            return vec![0];
        }
        if let Some(marker) = html {
            if contains_lower(body, marker) {
                html = None;
            }
            continue;
        }
        match fence {
            Some((mark, length, _)) => {
                let run = rest.bytes().take_while(|byte| *byte == mark).count();
                if indent <= 3 && run >= length && rest[run..].trim().is_empty() {
                    fence = None;
                }
            }
            None if indent <= 3 => {
                let mark = rest.bytes().next().unwrap_or(0);
                let run = rest.bytes().take_while(|byte| *byte == mark).count();
                // Backticks after the run make it inline code, not a fence.
                if (mark == b'~' || (mark == b'`' && !rest.get(run..).unwrap_or_default().contains('`'))) && run >= 3 {
                    fence = Some((mark, run, indent));
                } else if mark == b'<' {
                    if let Some(marker) = html_end(rest) {
                        // Closed on its own line when the marker follows.
                        if !contains_lower(rest.get(2..).unwrap_or_default(), marker) {
                            html = Some(marker);
                        }
                    }
                }
            }
            None => {}
        }
    }
    starts
}

/// Whether the line at `start` opens a link reference or footnote
/// definition: `[label]:` after any quote and list markers. The label may
/// run over lines; it holds no bare brackets.
fn defines(text: &str, start: usize, line: &str) -> bool {
    let mut rest = line.trim_start();
    loop {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let marker = match rest.as_bytes().get(digits) {
            Some(b'>') if digits == 0 => 1,
            Some(b'-' | b'*' | b'+') if digits == 0 => 1,
            Some(b'.' | b')') if (1..=9).contains(&digits) => digits + 1,
            _ => break,
        };
        rest = rest[marker..].trim_start();
    }
    if !rest.starts_with('[') {
        return false;
    }
    let open = start + line.len() - rest.len();
    let mut bytes = text.as_bytes()[open + 1..].iter().copied().take(4000).peekable();
    let mut newline = false;
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next();
                newline = false;
            }
            b'[' => return false,
            b']' => return bytes.peek() == Some(&b':'),
            // An empty line ends the block.
            b'\n' if newline => return false,
            b'\n' => newline = true,
            b'\r' | b' ' | b'\t' => {}
            _ => newline = false,
        }
    }
    false
}

/// Whether a part may start with this line: a plain top-level block.
fn plain_start(line: &str) -> bool {
    let Some(&first) = line.as_bytes().first() else { return false };
    if first == b' ' || first == b'\t' || line.starts_with("---") || line.starts_with("+++") {
        return false;
    }
    let after = |at: usize| matches!(line.as_bytes().get(at), None | Some(b' ' | b'\t' | b'\r'));
    // A list item may belong to the list before the empty line.
    if matches!(first, b'-' | b'*' | b'+') && after(1) {
        return false;
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) && matches!(line.as_bytes().get(digits), Some(b'.' | b')')) && after(digits + 1) {
        return false;
    }
    true
}

/// The end of a raw HTML block that may run past empty lines (CommonMark
/// kinds 1 to 5), for a line starting with `<`.
fn html_end(line: &str) -> Option<&'static str> {
    let head: String = line.chars().take(12).collect::<String>().to_ascii_lowercase();
    if head.starts_with("<!--") {
        return Some("-->");
    }
    if head.starts_with("<?") {
        return Some("?>");
    }
    if head.starts_with("<![cdata[") {
        return Some("]]>");
    }
    if head.starts_with("<!") && head.as_bytes().get(2).is_some_and(u8::is_ascii_alphabetic) {
        return Some(">");
    }
    for (tag, end) in [("<script", "</script>"), ("<pre", "</pre>"), ("<style", "</style>"), ("<textarea", "</textarea>")] {
        if head.starts_with(tag) && matches!(head.as_bytes().get(tag.len()), None | Some(b' ' | b'\t' | b'>' | b'\r')) {
            return Some(end);
        }
    }
    None
}

fn contains_lower(text: &str, marker: &str) -> bool {
    text.to_ascii_lowercase().contains(marker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{Card, CardKind};
    use crate::palette::Palette;

    fn palette() -> Palette {
        Palette::resolve(&serde_json::json!({}), true)
    }

    fn card_name(card: &Card) -> String {
        let kind = match &card.kind {
            CardKind::Callout { accent, icon, icon_size, tight } => format!("callout {accent:?} {} {icon_size} {tight}", icon.is_some()),
            CardKind::Quote { accent } => format!("quote {accent:?}"),
            CardKind::Code { fill, ring, shape } => format!("code {fill:?} {ring:?} {shape:?}"),
            CardKind::Properties { fill, border } => format!("properties {fill:?} {border:?}"),
            CardKind::Diagram { fill, border, photo } => format!("diagram {fill:?} {border:?} {photo}"),
            CardKind::StepDeck { fill, border, .. } => format!("deck {fill:?} {border:?}"),
        };
        format!("{kind} {:?}", card.fill)
    }

    /// A card by what it is and the cards it sits in, not its number.
    fn card_chain(page: &Page, card: Option<usize>) -> String {
        let mut out = String::new();
        let mut cursor = card;
        let mut hops = 0;
        while let Some(index) = cursor {
            if hops > page.cards.len() {
                break;
            }
            hops += 1;
            out.push_str(&card_name(&page.cards[index]));
            out.push_str(" < ");
            cursor = page.cards[index].parent;
        }
        out
    }

    fn paragraph_print(paragraph: &Paragraph) -> String {
        let mut out = format!("[{} {:?} {} {} {} {}]", paragraph.leading, paragraph.align, paragraph.first_indent, paragraph.indent, paragraph.empty_size, paragraph.label);
        out += &format!("<{}>", paragraph.hang);
        for piece in &paragraph.pieces {
            out.push_str(&match piece {
                Piece::Text { text, source, look, replaced, link } => format!(" T({text:?} {source:?} {look:?} {replaced} {link:?})"),
                Piece::Box { width, height, descent, source, content, link } => format!(" B({width} {height} {descent} {source:?} {} {link:?})", content_print(content)),
                Piece::Hidden { source } => format!(" H({source:?})"),
            });
        }
        out
    }

    fn content_print(content: &BoxContent) -> String {
        match content {
            BoxContent::Image(image) => format!("image {}", image.is_some()),
            BoxContent::Bullet(color, depth) => format!("bullet {color:?} {depth}"),
            BoxContent::Task { done, color } => format!("task {done} {color:?}"),
            BoxContent::Fold { open, color } => format!("fold {open} {color:?}"),
            BoxContent::Empty => "empty".into(),
        }
    }

    /// Everything about a page's items, with cards by what they are.
    fn print(page: &Page) -> Vec<String> {
        let mut out = vec![format!("text {}", page.text.len())];
        let mut cards: Vec<String> = page.cards.iter().enumerate().map(|(index, _)| card_chain(page, Some(index))).collect();
        cards.sort();
        out.push(format!("cards {cards:?}"));
        for item in &page.items {
            let kind = match &item.kind {
                ItemKind::Text(paragraphs) => paragraphs.iter().map(paragraph_print).collect::<Vec<_>>().join(" / "),
                ItemKind::Figure { content, natural, caption, link, view, frame } => {
                    format!("figure {} {natural:?} {caption:?} {link:?} {} {frame:?}", content_print(content), view.is_some())
                }
                ItemKind::Table(table) => {
                    let rows: Vec<String> = table.rows.iter().map(|row| row.iter().map(|cell| format!("{} {}", cell.header, paragraph_print(&cell.paragraph))).collect::<Vec<_>>().join(" | ")).collect();
                    format!("table {:?} {:?} {:?} {rows:?}", table.border, table.header_fill, table.markdown)
                }
                ItemKind::Rule { color } => format!("rule {color:?}"),
                ItemKind::ChartControls(controls) => format!("sliders {:?} {}", controls.rows, controls.em),
                ItemKind::StepNav(nav) => format!("nav {} {} {} {} {} {}", nav.deck, nav.current, nav.count, nav.prev, nav.next, nav.font_size),
                ItemKind::StepHead(head) => format!("head {} {:?} {} {} {}", head.deck, head.source, head.label, head.font_size, head.overlay),
                ItemKind::CodeHead(head) => format!("code {} {} {} {} {} {} {} {:?} {:?} {:?} {:?}", head.number, head.language, head.lines, head.open, head.python, head.running, head.em, head.fill, head.line, head.text, head.muted),
            };
            out.push(format!(
                "{:?} above {} below {} left {} right {} card [{}] underline {:?} anchor {:?} scrolls {} :: {kind}",
                item.source, item.above, item.below, item.left, item.right, card_chain(page, item.card), item.underline, item.anchor, item.scrolls
            ));
        }
        out
    }

    /// The incremental page must be `live::build`'s, item for item, and
    /// every layout it keeps must be for an item that lays out the same.
    fn check(cache: &mut LiveCache, last: &mut Page, text: &str, flavor: Flavor, active: Range<usize>, label: &str) -> Stats {
        let palette = palette();
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        std::rc::Rc::make_mut(&mut cx.steps).insert(1, 1);
        let previous = last.clone();
        let (page, reuse, stats) = cache.build(text, flavor, active.clone(), 7, std::mem::take(last), &mut cx);
        let mut whole_cx = Context::new(&palette, 18.0, 1.0, None);
        std::rc::Rc::make_mut(&mut whole_cx.steps).insert(1, 1);
        let whole = live::build(text, flavor, active.clone(), &mut whole_cx);
        let (got, want) = (print(&page), print(&whole));
        for (index, (got, want)) in got.iter().zip(&want).enumerate() {
            assert_eq!(got, want, "{label} {flavor:?} {active:?}: line {index} differs");
        }
        assert_eq!(got.len(), want.len(), "{label} {flavor:?} {active:?}: item count");
        assert_eq!(page.text, text);
        assert_eq!(cx.waiting, whole_cx.waiting, "{label}: waiting");
        assert_eq!(cx.code, whole_cx.code, "{label}: code blocks");
        assert_eq!(cx.image_uses, whole_cx.image_uses, "{label}: picture uses");
        // Card numbers stay inside the page and parents come first.
        for item in &page.items {
            assert!(item.card.is_none_or(|card| card < page.cards.len()), "{label}: card number");
        }
        assert_eq!(reuse.len(), page.items.len(), "{label}: one reuse per item");
        for (index, hint) in reuse.iter().enumerate() {
            let Some((old, delta)) = *hint else { continue };
            let (old, new) = (&previous.items[old], &page.items[index]);
            if matches!(new.kind, ItemKind::Text(_) | ItemKind::Table(_)) {
                assert!(page::same_layout(old, new, delta), "{label}: item {index} keeps a layout that differs");
            } else {
                assert!(old.left == new.left && old.right == new.right && old.source.start.wrapping_add_signed(delta) == new.source.start, "{label}: kept figure {index}");
            }
        }
        *last = page;
        stats
    }

    fn note() -> String {
        let mut text = String::from("---\ntitle: Parts\ntags: [one, two]\n---\n\n# Parts\n\nIntro with *style* and a [link](https://example.com) and $q_{parts}^2$.\nA soft break goes on here.\n\n");
        for round in 0..3 {
            text.push_str(&format!("## Section {round}\n\nPlain paragraph {round} with **bold** text.\n\n"));
            text.push_str("1. first\n\n2. second\n   continued\n\n- one\n  - nested\n- [ ] task\n- [x] done\n\nAfter the list.\n\n");
            text.push_str("```python\ndef f(x):\n\n    return x  # blank line above\n```\n\nBetween code.\n\n");
            text.push_str("| a | b |\n|---|---|\n| 1 | $w_{part}$ |\n| **2** | three |\n\n");
            text.push_str("> [!note] Title\n> body line\n\n> plain quote\n> more\n\nText.\n\n");
            text.push_str("$$\nk = \\frac{7}{9}\n$$\n\n<!-- a comment\n\nthat spans -->\n\nPara after comment.\n\n");
            text.push_str("    indented code\n\n    more indented\n\nSetext title\n===\n\n***\n\n---\n\nAfter rule.\n\n");
            text.push_str("```reze-steps\n# Demo\n## One\nA\n## Two\nB\n```\n\nAfter deck.\n\n");
            text.push_str("~~~~\nfour tildes\n\n~~~\nstill code\n~~~~\n\nOut of code.\n\n");
        }
        text.push_str("The end");
        text
    }

    fn line_starts(text: &str) -> Vec<usize> {
        std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect()
    }

    #[test]
    fn parts_never_cut_inside_code_html_or_front_matter() {
        let text = note();
        let starts = part_starts(&text, 0);
        assert!(starts.len() > 20, "{starts:?}");
        for &start in &starts[1..] {
            assert_eq!(&text[start - 2..start], "\n\n");
            let before = &text[..start];
            assert_eq!(before.matches("```").count() % 2, 0, "cut inside a fence at {start}");
            assert_eq!(before.matches("<!--").count(), before.matches("-->").count(), "cut inside a comment at {start}");
            assert!(!text[start..].starts_with("---") && !text[start..].starts_with(' '));
            assert!(!text[start..].starts_with("1.") && !text[start..].starts_with("2.") && !text[start..].starts_with("- "));
            assert!(start > text.find("\n---\n\n#").unwrap(), "cut inside front matter");
        }
        // A tilde fence closes only on its own length.
        let tildes = text.find("~~~~\nfour").unwrap();
        let out = text[tildes..].find("Out of code").unwrap() + tildes;
        assert!(!starts.iter().any(|&start| start > tildes && start < out));
        // References resolve across the note: one part.
        assert_eq!(part_starts(&format!("{text}\n\n[ref]: https://example.com"), 0), vec![0]);
        for defined in [
            "[^1]: A footnote.",
            "> [ref]: https://example.com",
            "- [ref]: <a b.png>",
            "1. [ref]: x",
            "[a long\nlabel]: x",
            "[a\\]b]: x",
            "- item\n\n    [ref]: x",
            "- item\n  ```\n  code\n\n[ref]: x",
            "``` not a `fence\n\n[ref]: x",
        ] {
            assert_eq!(part_starts(&format!("{text}\n\n{defined}"), 0), vec![0], "{defined}");
        }
        for plain in [
            "Indexing a[1]: the second.",
            "`[x]: y` inline.",
            "```\n[ref]: x\n```",
            "~~~py\n\n[ref]: x\n\n~~~",
            "```\na[1]: x\n```",
            "[see] and then: more",
            "[[wiki]]: a note",
            "- [ ] task]: odd",
        ] {
            assert!(part_starts(&format!("{text}\n\n{plain}"), 0).len() > 20, "{plain}");
        }
        assert_eq!(part_starts("Unclosed\n\n```\ncode\n\nmore\n\nend", 0), vec![0, 10]);
        assert_eq!(part_starts("One\n\nTwo\n\n<pre>\n\nx\n\n</pre>\n\nThree", 0), vec![0, 5, 10, 28]);
        assert_eq!(part_starts("One\n\n<!-- note -->\n\nTwo", 0), vec![0, 5, 20]);
    }

    #[test]
    fn a_waiting_figure_keeps_its_old_drawing_and_size() {
        let figure = |content: BoxContent, side: f32, awaits: bool| {
            let mut item = Item::new(ItemKind::Figure { content, natural: (side, side), caption: None, link: None, view: None, frame: None }, 10..20);
            item.awaits = awaits;
            Page { items: vec![item], zoom: 1.0, ..Page::default() }
        };
        let side = |page: &Page| match &page.items[0].kind {
            ItemKind::Figure { natural, .. } => natural.0,
            _ => 0.0,
        };
        // Any drawn content stands for a picture here.
        let ink = gpui::black();
        let mut drawn = Drawn::default();
        drawn.hold(&mut figure(BoxContent::Bullet(ink, 1), 300.0, false));
        let mut edited = figure(BoxContent::Empty, 200.0, true);
        drawn.hold(&mut edited);
        assert_eq!(side(&edited), 300.0);
        // Typing above moves the block; its drawing moves with it.
        drawn.shift(&(0..0), 5);
        assert!(drawn.0.contains_key(&15));
        // Replaced whole: another block's drawing is not shown for it.
        drawn.shift(&(12..30), 1);
        assert!(drawn.0.is_empty());
    }

    #[test]
    fn common_ends_do_not_overlap() {
        assert_eq!(common_ends(b"abcabc", b"abcabc"), (6, 0));
        assert_eq!(common_ends(b"aaa", b"aaaa"), (3, 0));
        assert_eq!(common_ends(b"xay", b"xby"), (1, 1));
        let long = "z".repeat(300);
        let (old, new) = (format!("{long}A{long}"), format!("{long}BC{long}"));
        assert_eq!(common_ends(old.as_bytes(), new.as_bytes()), (300, 300));
    }

    #[test]
    fn incremental_live_matches_a_whole_build_through_edits_and_caret_moves() {
        let base = note();
        for flavor in [Flavor::Live, Flavor::Source] {
            let mut cache = LiveCache { min_part: 0, ..Default::default() };
            let mut last = Page::default();
            check(&mut cache, &mut last, &base, flavor, 0..0, "first");
            // The caret on every line, down and back up.
            let lines = line_starts(&base);
            for &at in lines.iter().chain(lines.iter().rev()) {
                check(&mut cache, &mut last, &base, flavor, at..at, "caret");
            }
            // A selection over several parts.
            check(&mut cache, &mut last, &base, flavor, 40..base.len() / 2, "selection");
            let mut text = base.clone();
            let edit = |text: &mut String, cache: &mut LiveCache, last: &mut Page, at: usize, remove: usize, insert: &str, label: &str| {
                text.replace_range(at..at + remove, insert);
                let caret = at + insert.len();
                check(cache, last, text, flavor, caret..caret, label);
            };
            // Typing in a paragraph, a letter at a time.
            let para = text.find("Plain paragraph 1").unwrap() + 5;
            for (index, letter) in ["x", "y", " ", "z"].iter().enumerate() {
                edit(&mut text, &mut cache, &mut last, para + index, 0, *letter, "typing");
            }
            // Backspace.
            edit(&mut text, &mut cache, &mut last, para + 3, 1, "", "backspace");
            // A new heading.
            let after = text.find("After the list.").unwrap();
            edit(&mut text, &mut cache, &mut last, after, 0, "# New heading\n\n", "heading");
            // Inside a code fence, with an empty line.
            let code = text.find("return x").unwrap();
            edit(&mut text, &mut cache, &mut last, code, 0, "\n\nprint(1)\n", "code");
            // A table cell.
            let cell = text.find("three").unwrap();
            edit(&mut text, &mut cache, &mut last, cell, 0, "very ", "table");
            // Splitting a list item, then a new item after an empty line.
            let item = text.find("- one").unwrap() + 3;
            edit(&mut text, &mut cache, &mut last, item, 0, "\n- ", "split list");
            let second = text.find("2. second").unwrap();
            edit(&mut text, &mut cache, &mut last, second, 0, "3. inserted\n\n", "ordered");
            // A fence opened and left open: the rest is code.
            let middle = text.find("Between code.").unwrap();
            edit(&mut text, &mut cache, &mut last, middle, 0, "```\n", "open fence");
            edit(&mut text, &mut cache, &mut last, middle, 4, "", "close fence");
            // A comment opened over parts, then closed.
            let para = text.find("Para after comment.").unwrap();
            edit(&mut text, &mut cache, &mut last, para, 0, "<!--\n\n", "open comment");
            edit(&mut text, &mut cache, &mut last, para, 6, "", "drop comment");
            // A deck before the others.
            let start = text.find("## Section 0").unwrap();
            edit(&mut text, &mut cache, &mut last, start, 0, "```reze-steps\n# First\n## A\nx\n## B\ny\n```\n\n", "deck");
            // The front matter's end, then the very start.
            let close = text.find("\n---\n\n# Parts").unwrap() + 1;
            edit(&mut text, &mut cache, &mut last, close, 3, "", "front matter");
            edit(&mut text, &mut cache, &mut last, close, 0, "---", "front matter back");
            edit(&mut text, &mut cache, &mut last, 0, 0, "Top\n\n", "start");
            // A reference definition: one part, then parts again.
            let end = text.len();
            edit(&mut text, &mut cache, &mut last, end, 0, "\n\n[ref]: https://example.com", "reference");
            let added = text.len() - end;
            edit(&mut text, &mut cache, &mut last, end, added, "", "no reference");
            // `]:` that defines nothing leaves the parts apart.
            let para = 0;
            edit(&mut text, &mut cache, &mut last, para, 0, "Then a[1]: and `[x]: y`.\n\n```\nb[2]: z\n\n[c]: d\n```\n\n", "not a definition");
            assert!(cache.parts.len() > 1);
            // A footnote, used far from its definition.
            edit(&mut text, &mut cache, &mut last, para, 0, "Noted[^n].\n\n", "footnote use");
            let end = text.len();
            edit(&mut text, &mut cache, &mut last, end, 0, "\n\n> [^n]: The note.", "footnote");
            assert_eq!(cache.parts.len(), 1);
            let all = text.len();
            edit(&mut text, &mut cache, &mut last, 0, all, "", "empty");
            edit(&mut text, &mut cache, &mut last, 0, 0, base.as_str(), "pasted back");
        }
    }

    #[test]
    fn incremental_live_matches_a_whole_build_with_a_selection() {
        let text = note();
        let palette = palette();
        let mut cache = LiveCache { min_part: 0, ..Default::default() };
        let mut last = Page::default();
        let caret = text.find("| a | b |").unwrap();
        let line = caret..caret + "| a | b |".len();
        let found = text.find("k = ").unwrap();
        for (selection, found) in [(None, None), (Some(0..text.len()), None), (Some(caret..caret + 30), None), (None, Some(found..found + 1))] {
            let reveal = live::Reveal { point: caret, line: line.clone(), selection, found };
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            cx.reveal = Some(reveal.clone());
            let (page, _, _) = cache.build(&text, Flavor::Live, line.clone(), 7, std::mem::take(&mut last), &mut cx);
            let mut whole = Context::new(&palette, 18.0, 1.0, None);
            whole.reveal = Some(reveal);
            assert_eq!(print(&page), print(&live::build(&text, Flavor::Live, line.clone(), &mut whole)));
            last = page;
        }
    }

    #[test]
    fn incremental_source_matches_a_whole_build_as_folds_change() {
        let text = note();
        let palette = palette();
        let mut cache = LiveCache { min_part: 0, ..Default::default() };
        let mut last = Page::default();
        let outline = crate::source_chrome::Outline::new(&text);
        let section = outline.hidden(&text, text.find("## Section 1").unwrap()).unwrap();
        let fence = outline.hidden(&text, text.find("```python").unwrap()).unwrap();
        for folded in [vec![], vec![section.clone()], vec![section, fence.clone()], vec![fence], vec![]] {
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            cx.folded = folded.clone();
            let (page, _, _) = cache.build(&text, Flavor::Source, 0..0, 7, std::mem::take(&mut last), &mut cx);
            let mut whole = Context::new(&palette, 18.0, 1.0, None);
            whole.folded = folded;
            assert_eq!(print(&page), print(&live::build(&text, Flavor::Source, 0..0, &mut whole)));
            last = page;
        }
    }

    #[test]
    fn typing_keeps_all_but_the_edited_part() {
        let text = note().repeat(4);
        let mut cache = LiveCache::default();
        let mut last = Page::default();
        let at = text[..text.len() / 2].rfind("Plain paragraph").unwrap() + 5;
        let first = check(&mut cache, &mut last, &text, Flavor::Live, at..at, "first");
        assert!(first.parts > 4, "{first:?}");
        let mut edited = text.clone();
        edited.insert(at, 'x');
        let stats = check(&mut cache, &mut last, &edited, Flavor::Live, at + 1..at + 1, "typed");
        assert!(stats.built <= 2, "{stats:?}");
        assert!(stats.kept * 10 >= stats.items * 9, "{stats:?}");
        // The caret moving to another part rebuilds just the two.
        let away = edited.len() / 5;
        let away = edited[..away].rfind("\n\n").unwrap() + 2;
        let stats = check(&mut cache, &mut last, &edited, Flavor::Live, away..away, "moved");
        assert!(stats.built <= 3, "{stats:?}");
        // Another size or palette keeps nothing.
        let palette = palette();
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let (_, reuse, stats) = cache.build(&edited, Flavor::Live, away..away, 8, last, &mut cx);
        assert_eq!(stats.built, stats.parts);
        assert!(reuse.iter().all(Option::is_none));
    }

    /// `cargo test --release incremental::tests::timing -- --ignored --nocapture`:
    /// a whole build of a 2 MB note against an incremental one after a
    /// keystroke and after a caret move (build only; shaping is saved
    /// as well, by the reuse each gives).
    #[test]
    #[ignore]
    fn timing() {
        let mut text = String::new();
        while text.len() < 2 * 1024 * 1024 {
            text.push_str(&note().replace("---\ntitle: Parts\ntags: [one, two]\n---\n\n", ""));
            text.push_str("\n\n");
        }
        let palette = palette();
        let time = |f: &mut dyn FnMut()| {
            let started = std::time::Instant::now();
            f();
            started.elapsed()
        };
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let whole = time(&mut || {
            live::build(&text, Flavor::Live, 0..0, &mut cx);
        });
        let mut cache = LiveCache::default();
        let mut last = Page::default();
        let mut stats = Stats::default();
        let first = time(&mut || {
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            let (page, _, s) = cache.build(&text, Flavor::Live, 0..0, 1, std::mem::take(&mut last), &mut cx);
            last = page;
            stats = s;
        });
        let at = text[..text.len() / 2].rfind("Plain paragraph").unwrap() + 5;
        text.insert(at, 'x');
        let typed = time(&mut || {
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            let (page, _, s) = cache.build(&text, Flavor::Live, at + 1..at + 1, 1, std::mem::take(&mut last), &mut cx);
            last = page;
            stats = s;
        });
        let typed_stats = stats;
        let moved = time(&mut || {
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            let (page, _, s) = cache.build(&text, Flavor::Live, at + 40..at + 40, 1, std::mem::take(&mut last), &mut cx);
            last = page;
            stats = s;
        });
        eprintln!("{} bytes, {} items, {} parts", text.len(), last.items.len(), stats.parts);
        eprintln!("whole live::build: {whole:?}; first incremental build: {first:?}");
        eprintln!("after a keystroke: {typed:?} ({typed_stats:?}); after a caret move: {moved:?} ({stats:?})");
    }
}
