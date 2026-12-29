//! Live and Source: the note's own text as the editor lays it out, one
//! page item per line, styled by the shared engine's Live layout
//! (`reze_document::live_layout`). Live hides Markdown markers away from
//! the caret's line, draws bullets and task boxes, and shows formulas,
//! tables, pictures and diagrams in place until the caret enters them, as
//! the GTK editor does. Source shows every character, coloured.
//!
//! Offsets are the note's bytes, so the caret and selection are the
//! note's own.

use std::ops::Range;

use gpui::{FontWeight, Hsla, SharedString, TextAlign};
use reze_document::{LiveDecoration, LiveElement, LiveStyle};

use crate::page::{Card, CardKind, CodeShape, Item, ItemKind, Page};
use crate::palette::Palette;
use crate::read::{self, Context, HEADINGS};
use crate::richtext::{BoxContent, Look, Paragraph, Piece};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Live,
    Source,
}

/// Character offsets (as `live_elements` gives them) to byte offsets.
fn char_to_byte(text: &str, chars: &[i32]) -> Vec<usize> {
    let mut wanted: Vec<(usize, i32)> = chars.iter().copied().enumerate().collect();
    wanted.sort_by_key(|(_, c)| *c);
    let mut out = vec![text.len(); chars.len()];
    let mut iter = text.char_indices().enumerate().peekable();
    for (index, target) in wanted {
        while let Some(&(count, (_, _))) = iter.peek() {
            if count as i32 >= target {
                break;
            }
            iter.next();
        }
        out[index] = iter.peek().map_or(text.len(), |(_, (byte, _))| *byte);
    }
    out
}

/// What Live opens as source besides the markers of the caret's line, as
/// GTK's `reveal_at` and `held_open` (live_projection.rs).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reveal {
    /// The caret, or where it was before the selection began.
    pub point: usize,
    /// That position's line: block widgets on it are open.
    pub line: Range<usize>,
    /// While text is selected, only what it reaches stays open, so Select
    /// All does not expand the note.
    pub selection: Option<Range<usize>>,
    /// Find's shown match opens whatever hides it.
    pub found: Option<Range<usize>>,
}

impl Reveal {
    fn found_in(&self, range: &Range<usize>) -> bool {
        self.found.as_ref().is_some_and(|found| found.start < range.end && range.start < found.end)
    }

    fn selected(&self, range: &Range<usize>) -> bool {
        self.selection.as_ref().is_none_or(|selection| selection.start < range.end && range.start < selection.end)
    }

    /// A block widget (table, picture, diagram, display formula) or a
    /// whole card: open while the held line is one of its lines.
    pub fn block(&self, range: &Range<usize>) -> bool {
        self.found_in(range) || (self.line.start <= range.end && self.line.end >= range.start && self.selected(range))
    }

    /// An inline formula or picture: open only while the caret is on it.
    pub fn inline(&self, range: &Range<usize>) -> bool {
        self.found_in(range) || (range.start <= self.point && self.point <= range.end && self.selected(range))
    }
}

struct Element {
    range: Range<usize>,
    element: LiveElement,
}

/// One list level's indent in Live: Read's (GTK `sync_lists`, 40 px a level).
const NEST: f32 = read::LIST_STEP;

/// Build the editor's page for `text` with the caret (or selection) at
/// `active` (Live shows that place's Markdown).
pub fn build(text: &str, flavor: Flavor, active: Range<usize>, cx: &mut Context) -> Page {
    let mut decks = 0;
    let mut page = build_part(text, 0..text.len(), flavor, active, &mut decks, cx);
    page.text = text.to_owned();
    page
}

/// The bytes of the list marker (and its space) that `bare` starts with.
fn list_marker_end(bare: &str) -> Option<usize> {
    let bytes = bare.as_bytes();
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let sign = match bytes.get(digits) {
        Some(b'-' | b'*' | b'+') if digits == 0 => 1,
        Some(b'.' | b')') if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    matches!(bytes.get(sign), Some(b' ' | b'\t')).then_some(sign + 1)
}

#[test]
fn list_markers_end_after_their_space() {
    assert_eq!(list_marker_end("1. one"), Some(3));
    assert_eq!(list_marker_end("12) two"), Some(4));
    assert_eq!(list_marker_end("- [ ] task"), Some(2));
    assert_eq!(list_marker_end("**bold**"), None);
    assert_eq!(list_marker_end("1.5 volts"), None);
}

/// `build` for the lines of `part` alone: from a line's start to the start
/// of a later line (or the note's end). The part is parsed on its own, so
/// it must be one `crate::incremental::part_starts` cuts, where parsing
/// alone gives what the whole note gives there; its offsets are the
/// note's, and the note's text is read around it as `build` reads it. The
/// page's text is left empty and its cards are numbered from 0. `decks`:
/// the step decks numbered before the part, counted on.
pub(crate) fn build_part(text: &str, part: Range<usize>, flavor: Flavor, active: Range<usize>, decks: &mut usize, cx: &mut Context) -> Page {
    debug_assert!(part.end == text.len() || (part.end > part.start && text.as_bytes()[part.end - 1] == b'\n'));
    let palette = cx.palette;
    let em = cx.size;
    let source = &text[part.clone()];
    let at = part.start;
    let mut breaks = Vec::new();
    let (mut spans, mut decorations) = if flavor == Flavor::Live {
        reze_document::live_layout_with_breaks(source, true, |end| breaks.push(at + end))
    } else {
        reze_document::live_layout(source, true)
    };
    spans.extend(reze_document::highlight_spans(source));
    if at > 0 {
        for span in &mut spans {
            span.bytes = span.bytes.start + at..span.bytes.end + at;
        }
        for decoration in &mut decorations {
            match decoration {
                LiveDecoration::Rule(range) | LiveDecoration::HeadingRule(range) | LiveDecoration::Callout(range, _)
                | LiveDecoration::Quote(range) | LiveDecoration::Bullet(range, _) => *range = range.start + at..range.end + at,
            }
        }
    }
    let mut breaks = breaks.into_iter().peekable();
    let mut previous_prose = false;
    let k = cx.zoom;
    let mut page = Page { zoom: k, ..Page::default() };

    // Live's widgets, by byte range.
    let mut elements: Vec<Element> = Vec::new();
    if flavor == Flavor::Live {
        let raw = reze_document::live_elements_html(source);
        let bounds: Vec<i32> = raw.iter().flat_map(|(range, _)| [range.start, range.end]).collect();
        let bytes = char_to_byte(source, &bounds);
        for (index, (_, element)) in raw.into_iter().enumerate() {
            let range = at + bytes[2 * index]..at + bytes[2 * index + 1];
            elements.push(Element { range, element });
        }
    }
    // Widgets belong to the line where they start. Preserve parser order
    // for coincident starts and visit each widget only once per layout.
    elements.sort_by_key(|element| element.range.start);
    let mut remaining = elements.as_slice();
    let touches = |range: &Range<usize>| active.start <= range.end && active.end >= range.start;
    let reveal = cx.reveal.clone();
    let block_open = |range: &Range<usize>| reveal.as_ref().map_or_else(|| touches(range), |reveal| reveal.block(range));
    let inline_open = |range: &Range<usize>| reveal.as_ref().map_or_else(|| touches(range), |reveal| reveal.inline(range));

    // Cards from decorations, and per-line extras.
    let mut card_ranges: Vec<(Range<usize>, usize)> = Vec::new();
    let mut heading_rules: Vec<Range<usize>> = Vec::new();
    let mut rules: Vec<Range<usize>> = Vec::new();
    let mut bullets = Vec::new();
    for decoration in &decorations {
        match decoration {
            LiveDecoration::Callout(range, kind) => {
                let accent = callout_accent(palette, kind);
                page.cards.push(Card { kind: CardKind::Callout { accent, icon: (flavor == Flavor::Live).then(|| read::callout_icon(kind)), icon_size: crate::page::callout_icon_size(cx.size), tight: flavor == Flavor::Live }, fill: read::callout_fill(palette, accent), parent: None });
                card_ranges.push((range.clone(), page.cards.len() - 1));
            }
            LiveDecoration::Quote(range) => {
                let fill = read::mix(palette.surface, palette.muted, 0.05);
                page.cards.push(Card { kind: CardKind::Quote { accent: palette.muted }, fill, parent: None });
                card_ranges.push((range.clone(), page.cards.len() - 1));
            }
            LiveDecoration::HeadingRule(range) => heading_rules.push(range.clone()),
            LiveDecoration::Rule(range) => rules.push(range.clone()),
            LiveDecoration::Bullet(range, depth) if flavor == Flavor::Live => bullets.push((range.start, *depth)),
            LiveDecoration::Bullet(..) => {}
        }
    }

    // Match markers by byte offset, even when an earlier widget skipped lines.
    bullets.sort_unstable();
    let mut remaining_bullets = bullets.as_slice();

    // Lines.
    let mut line_start = at;
    let mut skip_until = 0usize;
    // Keep front matter editable at the caret. Otherwise use the reader's
    // card and map clicks on the summary back to the original YAML.
    if flavor == Flavor::Live {
        if let Some(span) = spans.iter().find(|s| s.style == LiveStyle::Properties && s.bytes.start == 0 && !block_open(&s.bytes)) {
            let summary = read::build(&text[span.bytes.clone()], cx);
            if matches!(summary.cards.first().map(|card| &card.kind), Some(CardKind::Properties { .. })) {
                let card = page.cards.len();
                page.cards.extend(summary.cards);
                let mut rows = summary.items;
                if text[span.bytes.end..].starts_with("\n\n") {
                    if let Some(last) = rows.last_mut() {
                        last.below = (last.below - 0.55 * em * cx.leading).max(0.0);
                    }
                }
                for mut item in rows {
                    rebase(&mut item, span.bytes.start);
                    item.source = span.bytes.clone();
                    item.card = Some(card);
                    cx.claim(&mut item);
                    page.items.push(item);
                }
                skip_until = span.bytes.end;
            }
        }
    }
    let lines: Vec<Range<usize>> = {
        let mut out = Vec::new();
        for (found, _) in source.match_indices('\n') {
            out.push(line_start..at + found);
            line_start = at + found + 1;
        }
        // A part before the note's end stops at a line's start, which is
        // the next part's.
        if part.end == text.len() {
            out.push(line_start..text.len());
        }
        out
    };
    let indexed = spans_by_line(&lines, &spans);
    // Fenced code's colours and fence lines, worked out once per layout
    // (GTK's `Prepared::new`), not per line or per paint.
    let blocks = fenced_blocks(text, &spans);
    let syntax = syntax_ranges(text, &blocks);
    let fences: Vec<Range<usize>> = blocks.iter().flat_map(|(_, fences)| fences.iter().cloned()).collect();
    // Which lines are fenced code, as the parser sees it: quoted fences,
    // fences in lists and longer ones too.
    let code = code_ranges(text, &spans);
    let links = link_targets(text, &spans);
    for (line, line_spans) in lines.into_iter().zip(indexed) {
        if line.start < skip_until {
            continue;
        }
        if flavor == Flavor::Source && cx.folded.iter().any(|hidden| crate::source_chrome::covers(hidden, line.start, text.len())) {
            continue;
        }
        while breaks.peek().is_some_and(|end| *end < line.start) {
            breaks.next();
        }
        let continues = previous_prose && breaks.peek() == Some(&line.start);
        previous_prose = false;
        let line_text = &text[line.clone()];
        remaining = &remaining[remaining.partition_point(|e| e.range.start < line.start)..];
        let (elements, rest) = remaining.split_at(remaining.partition_point(|e| e.range.start <= line.end));
        remaining = rest;
        remaining_bullets = &remaining_bullets[remaining_bullets.partition_point(|&(at, _)| at < line.start)..];
        let (bullets_here, rest) = remaining_bullets.split_at(remaining_bullets.partition_point(|&(at, _)| at <= line.end));
        remaining_bullets = rest;
        // Count even the deck being edited so following cards keep their
        // own navigation state. A tap on the body reveals its source.
        if let Some(element) = elements.iter().find(|e| matches!(e.element, LiveElement::Steps(_))) {
            let number = *decks;
            *decks += 1;
            if !block_open(&element.range) && line.start == element.range.start {
                if let LiveElement::Steps(body) = &element.element {
                    if let Some(deck) = reze_document::parse_steps(body) {
                        let widget = read::live_deck(cx, &deck, number);
                        let base = page.cards.len();
                        page.cards.extend(widget.cards.into_iter().map(|mut card| {
                            card.parent = card.parent.map(|id| base + id);
                            card
                        }));
                        for mut item in widget.items {
                            item.card = item.card.map(|id| base + id);
                            rebase(&mut item, element.range.start);
                            item.source = element.range.clone();
                            cx.claim(&mut item);
                            page.items.push(item);
                        }
                        skip_until = element.range.end;
                        continue;
                    }
                }
            }
        }
        if flavor == Flavor::Live && cx.fold_code {
            let next = blocks.partition_point(|(block, _)| block.start < line.start);
            if let Some((block, marks)) = blocks.get(next).filter(|(block, _)| block.start <= line.end) {
                let outer = card_ranges.iter().find(|(r, _)| r.start <= line.start && r.end >= line.start).map(|(_, c)| *c);
                if let Some(end) = code_widget(text, &line, block, marks, block_open(block), outer, &mut page, cx) {
                    skip_until = end;
                    continue;
                }
            }
        }
        // An embedded note alone on its line, away from the caret.
        if let Some((element, target)) = elements.iter().find_map(|e| match &e.element {
            LiveElement::Image { target, display: true, .. } if !block_open(&e.range) => Some((e, target)),
            _ => None,
        }) {
            if line_text[..element.range.start.saturating_sub(line.start)].trim_start_matches([' ', '\t', '>']).is_empty() {
                if let Some(found) = cx.note_embed(target) {
                    let widget = read::live_embed(cx, found, target);
                    let base = page.cards.len();
                    let outer = card_ranges.iter().find(|(r, _)| r.start <= line.start && r.end >= line.start).map(|(_, c)| *c);
                    page.cards.extend(widget.cards.into_iter().map(|mut card| {
                        card.parent = card.parent.map(|id| base + id).or(outer);
                        card
                    }));
                    for mut item in widget.items {
                        item.card = item.card.map(|id| base + id);
                        rebase(&mut item, element.range.start);
                        item.source = element.range.clone();
                        cx.claim(&mut item);
                        page.items.push(item);
                    }
                    let end_line = text[element.range.end..].find('\n').map_or(text.len(), |at| element.range.end + at);
                    skip_until = end_line + 1;
                    continue;
                }
            }
        }
        // A widget that starts here and is not being edited replaces its lines.
        if let Some(element) = elements.iter().find(|e| e.element.display() && !block_open(&e.range)) {
            // Only quote markers may come before it: a quoted table or
            // formula is drawn too.
            if line.start == element.range.start || line_text[..element.range.start - line.start].trim_start_matches([' ', '\t', '>']).is_empty() {
                // A drawing stands in a box, as in Read.
                let drawing = match &element.element {
                    LiveElement::Diagram { .. } => true,
                    LiveElement::Image { target, .. } => read::is_drawing(target),
                    _ => false,
                };
                cx.figure_paper = drawing.then_some(palette.surface_low);
                let widget = widget_item(&element.element, element.range.clone(), text, cx);
                cx.figure_paper = None;
                if let Some(mut item) = widget {
                    // Keep blank source lines clickable without adding them
                    // on top of the figure's margins.
                    let blank = 0.55 * em * cx.leading;
                    if text[..line.start].ends_with("\n\n") {
                        item.above = (item.above - blank).max(0.0);
                    }
                    if text[element.range.end..].starts_with("\n\n") {
                        item.below = (item.below - blank).max(0.0);
                    }
                    item.card = card_ranges.iter().find(|(r, _)| r.start <= line.start && r.end >= line.start).map(|(_, c)| *c);
                    if item.card.is_some() {
                        item.left = crate::page::CALLOUT_INSET * k;
                    }
                    let small = |natural: (f32, f32)| !read::boxes_drawing(natural, k) || text[element.range.clone()].starts_with('<') && natural.0 < 200.0 * k;
                    if drawing && matches!(&item.kind, ItemKind::Figure { natural, .. } if !small(*natural)) {
                        page.cards.push(read::diagram_card(palette, palette.surface_low, item.card));
                        item.card = Some(page.cards.len() - 1);
                        item.left += crate::page::CODE_PAD * k;
                        item.right += crate::page::CODE_PAD * k;
                    }
                    if !drawing && matches!(&item.kind, ItemKind::Figure { natural, frame: Some(_), view: Some(_), .. } if !small(*natural)) {
                        page.cards.push(read::photo_card(palette, palette.surface_low, item.card));
                        item.card = Some(page.cards.len() - 1);
                        item.left += crate::page::PHOTO_PAD * k;
                        item.right += crate::page::PHOTO_PAD * k;
                    }
                    cx.claim(&mut item);
                    page.items.push(item);
                    // The rest of the widget's last line is skipped with it.
                    let end_line = text[element.range.end..].find('\n').map_or(text.len(), |at| element.range.end + at);
                    skip_until = end_line + 1;
                    continue;
                }
            }
        }
        let is_active = touches(&line);
        let in_code = overlaps_line(&code, &line);
        let fence = overlaps_line(&fences, &line);
        // A rule line shows as a rule away from the caret.
        if flavor == Flavor::Live && !is_active && rules.iter().any(|r| r.start == line.start) {
            let mut item = Item::new(ItemKind::Rule { color: Palette::alpha(palette.text, 0.72) }, line.clone());
            item.above = 1.25 * em;
            item.below = 0.1 * em;
            cx.claim(&mut item);
            page.items.push(item);
            continue;
        }
        let mut rows = Vec::new();
        let mut paragraph = Paragraph { pieces: Vec::new(), leading: cx.leading, align: TextAlign::Left, first_indent: 0.0, indent: 0.0, empty_size: em, label: 0.0, hang: 0 };
        let mut base = if flavor == Flavor::Source { cx.mono(0.8) } else { cx.body() };
        let mut above = 0.0;
        let mut below = 0.0;
        let mut left = 0.0;
        if in_code {
            base = cx.mono(0.88);
            paragraph.leading = 1.5;
        }
        // A callout's title takes its colour (formulas in it too).
        if flavor == Flavor::Live && line_spans.iter().any(|s| s.style == LiveStyle::CalloutTitle) {
            let card = card_ranges.iter().find(|(r, _)| r.start <= line.start && line.start < r.end.max(r.start + 1)).map(|(_, c)| *c);
            if let Some(CardKind::Callout { accent, .. }) = card.map(|c| &page.cards[c].kind) {
                base.color = *accent;
            }
        }
        for span in &line_spans {
            match span.style {
                LiveStyle::Heading(level) => {
                    let (scale, weight, leading, a, b) = HEADINGS[(level.clamp(1, 6) - 1) as usize];
                    if flavor == Flavor::Live {
                        base.size = em * scale;
                        if level <= 3 { paragraph.leading = leading; }
                        // A blank editor line remains selectable. Count it toward the
                        // collapsed heading margin instead of adding the gap twice.
                        let blank = 0.55 * em * cx.leading;
                        let before = text[..line.start].ends_with("\n\n");
                        let after = text[line.end..].starts_with("\n\n");
                        above = (a * base.size - if before { blank } else { 0.0 }).max(0.0);
                        below = (b * base.size - if after { blank } else { 0.0 }).max(0.0);
                    }
                    base.weight = FontWeight(f32::from(weight));
                    base.color = palette.heading;
                }
                LiveStyle::Properties => {
                    // GTK: the YAML stays as source, small and monospaced.
                    base = cx.mono(0.8);
                    base.color = palette.muted;
                    paragraph.leading = 1.45;
                }
                LiveStyle::Blank if flavor == Flavor::Live => {
                    paragraph.empty_size = em * 0.55;
                }
                LiveStyle::ListItem(depth, _) if flavor == Flavor::Live => {
                    // Outer markers on this line ("- - item") draw their own
                    // bullets, which take the place of their indent.
                    let outer = bullets_here.len().saturating_sub(1);
                    left = NEST * k * usize::from(depth.saturating_sub(1)).saturating_sub(outer) as f32;
                    // The bullet hangs left of the text, which starts at
                    // 40 px a level as in GTK; items keep no gap between them.
                    if !is_active && !bullets_here.is_empty() {
                        left = (left + NEST * k - read::bullet_marker_width(em)).max(0.0);
                    }
                }
                _ => {}
            }
        }
        // GTK's Live spacing for running text and list items. Blank lines
        // keep theirs, which the block margins are reckoned by.
        if flavor == Flavor::Live && !in_code && !line_spans.iter().any(|s| matches!(s.style, LiveStyle::Heading(_) | LiveStyle::Blank | LiveStyle::Properties)) {
            paragraph.leading = read::live_leading(em / k, cx.leading);
        }
        // GTK's Source: CodeMirror's fixed 1.7 leading.
        if flavor == Flavor::Source {
            paragraph.leading = 1.7;
        }
        // Inline widgets on this line (formulas, pictures) away from the caret.
        let inline: Vec<&Element> = elements
            .iter()
            .filter(|e| !e.element.display() && e.range.end <= line.end && !inline_open(&e.range))
            .collect();
        // Cut points: span edges and inline widgets.
        let mut cuts: Vec<usize> = vec![line.start, line.end];
        for span in &line_spans {
            cuts.push(span.bytes.start.clamp(line.start, line.end));
            cuts.push(span.bytes.end.clamp(line.start, line.end));
        }
        for e in &inline {
            cuts.push(e.range.start);
            cuts.push(e.range.end);
        }
        for (range, _) in syntax_on(&syntax, line.start, line.end) {
            cuts.push(range.start.clamp(line.start, line.end));
            cuts.push(range.end.clamp(line.start, line.end));
        }
        // GTK's `code_fence`: Live keeps a fence line quiet, caret or not.
        let quiet_fence = fence && flavor == Flavor::Live;
        let task = reze_document::task_box(line_text).map(|(range, done)| (line.start + range.start..line.start + range.end, done));
        if let Some((range, _)) = &task {
            cuts.push(range.start);
            cuts.push(range.end);
        }
        // A list marker that stays as text (a number, or any marker shown
        // at the caret) hangs, so its words start at the list's column.
        let hang_end = (flavor == Flavor::Live
            && bullets_here.len() <= 1
            && (is_active || bullets_here.is_empty())
            && line_spans.iter().any(|s| matches!(s.style, LiveStyle::ListItem(..))))
        .then(|| {
            let bare = line_text.trim_start_matches([' ', '\t', '>']);
            list_marker_end(bare).map(|end| line.start + line_text.len() - bare.len() + end)
        })
        .flatten();
        cuts.extend(hang_end);
        cuts.retain(|at| text.is_char_boundary(*at));
        cuts.sort_unstable();
        cuts.dedup();
        let properties = line_spans.iter().any(|s| s.style == LiveStyle::Properties);
        // The spans over each piece, in the parser's order: taken up as
        // they start and dropped as they end, for a line can hold a
        // hundred thousand of them.
        let mut starting: Vec<usize> = (0..line_spans.len()).collect();
        starting.sort_by_key(|&span| line_spans[span].bytes.start);
        let mut starting = starting.into_iter().peekable();
        let mut open: Vec<usize> = Vec::new();
        let mut index = 0;
        while index + 1 < cuts.len() {
            let (from, to) = (cuts[index], cuts[index + 1]);
            open.retain(|&span| line_spans[span].bytes.end > from);
            while let Some(span) = starting.next_if(|&span| line_spans[span].bytes.start <= from) {
                if line_spans[span].bytes.end > from {
                    open.insert(open.partition_point(|&other| other < span), span);
                }
            }
            index += 1;
            if from >= to {
                continue;
            }
            if let Some(element) = inline.get(inline.partition_point(|e| e.range.start < from)).filter(|e| e.range.start == from) {
                if let Some(pieces) = inline_pieces(&element.element, element.range.clone(), text, &base, cx) {
                    for mut piece in pieces {
                        // A picture or formula inside a link carries it too.
                        if let Piece::Box { link, .. } = &mut piece {
                            *link = link_for(&links, element.range.start, element.range.end);
                        }
                        paragraph.pieces.push(piece);
                    }
                    while index < cuts.len() && cuts[index] < element.range.end {
                        index += 1;
                    }
                    continue;
                }
            }
            let segment = &text[from..to];
            let active_styles: Vec<LiveStyle> = open.iter().map(|&span| line_spans[span]).filter(|s| s.bytes.end >= to).map(|s| s.style).collect();
            let marker = active_styles.contains(&LiveStyle::Marker);
            // Task boxes: `[ ]` drawn as a box in Live.
            if flavor == Flavor::Live && !is_active {
                if let Some((range, done)) = &task {
                    if from == range.start {
                        paragraph.pieces.push(Piece::Box { width: em * 1.3, height: em, descent: em * 0.2, source: range.clone(), content: BoxContent::Task { done: *done, color: palette.primary }, link: None });
                        while index < cuts.len() && cuts[index] < range.end {
                            index += 1;
                        }
                        continue;
                    }
                }
            }
            if marker && flavor == Flavor::Live && !is_active && !in_code && !properties {
                // Read gives each outer marker of "- - item" its own row.
                // Keep the rows in one source item so editing reveals the
                // original line, with the byte range of every marker intact.
                // A task item shows its box, not a bullet too (GTK's Live);
                // the shared decorations mark a quoted task's dash as a bullet.
                let task_follows = task.as_ref().is_some_and(|(range, _)| range.start >= to && text[to..range.start].trim().is_empty());
                let bullet = bullets_here.binary_search_by_key(&to, |&(at, _)| at).ok().map(|found| bullets_here[found].1);
                if let Some(depth) = bullet.filter(|_| matches!(segment.trim(), "-" | "*" | "+") && !task_follows) {
                    paragraph.pieces.push(Piece::Box { width: read::bullet_marker_width(em), height: em, descent: em * 0.25, source: from..to, content: BoxContent::Bullet(palette.text, depth), link: None });
                    if bullets_here.last().map(|&(at, _)| at) != Some(to) {
                        let next = Paragraph {
                            first_indent: paragraph.first_indent + NEST * k,
                            leading: paragraph.leading,
                            empty_size: paragraph.empty_size,
                            align: paragraph.align,
                            ..Default::default()
                        };
                        rows.push(std::mem::replace(&mut paragraph, next));
                    }
                    continue;
                }
                paragraph.pieces.push(Piece::Hidden { source: from..to });
                continue;
            }
            let mut look = base.clone();
            for style in &active_styles {
                apply(&mut look, *style, palette, flavor, em);
            }
            if marker {
                look.color = if flavor == Flavor::Source { source_color(reze_document::syntax::source_ink(palette.dark).marker) } else { Palette::alpha(palette.muted, 0.8) };
                look.background = None;
            }
            if in_code && flavor == Flavor::Source && !fence {
                look.color = source_color(reze_document::syntax::source_ink(palette.dark).code);
            }
            if let Some(kind) = syntax_at(&syntax, from, to) {
                syntax_look(&mut look, kind, flavor, palette);
            } else if quiet_fence {
                look.color = Palette::alpha(palette.muted, 0.8);
            }
            // A ticked task's words are quiet (GTK's `task_done`).
            if flavor == Flavor::Live && !is_active && task.as_ref().is_some_and(|(range, done)| *done && from >= range.end) {
                look.color = palette.muted;
            }
            let link = link_for(&links, from, to);
            paragraph.pieces.push(Piece::Text { text: SharedString::from(segment.to_owned()), source: from..to, look, replaced: false, link });
        }
        if paragraph.pieces.is_empty() {
            paragraph.pieces.push(Piece::Hidden { source: line.start..line.start });
        }
        // Wrapped lines of list items and quotes hang under their text.
        let prefix = crate::hang::prefix(line_text);
        if prefix > 0 && flavor == Flavor::Live {
            // Quote and callout markers are hidden, so only a list marker
            // under them leaves text to hang beneath.
            let unquoted = line_text.trim_start_matches(|c: char| c == '>' || c == ' ' || c == '\t');
            if crate::hang::prefix(unquoted) > 0 && (is_active || !unquoted.starts_with('#')) {
                paragraph.indent = if !is_active && !bullets_here.is_empty() {
                    paragraph.first_indent + read::bullet_marker_width(em)
                } else { em * 1.2 };
            }
        } else if prefix > 0 {
            paragraph.indent = em * 0.55 * text[line.start..line.start + prefix].chars().count() as f32;
        }
        if in_code && flavor == Flavor::Live {
            paragraph.indent = read::code_hang(line_text, em * 0.9);
            // Its card is the background; only inline code has its own.
            for piece in &mut paragraph.pieces {
                if let Piece::Text { look, .. } = piece {
                    look.background = None;
                }
            }
        }
        if let Some(end) = hang_end {
            paragraph.hang = paragraph.pieces.iter().take_while(|piece| piece.source().end <= end).count();
            paragraph.indent = NEST * k;
        }
        // A callout's title line leaves room for its icon.
        if flavor == Flavor::Live && line_spans.iter().any(|s| s.style == LiveStyle::CalloutTitle) {
            paragraph.first_indent = crate::page::callout_title_inset(em);
            let title = 0.89 * em / k;
            paragraph.leading = read::natural_leading(title);
            below = (em / k * (cx.leading - 1.0) - 4.0).max(0.0) / 2.0 * k;
        }
        // Keep the newline addressable for hit testing. Reveal the original
        // line boundaries at the caret, just as we reveal Markdown markers.
        previous_prose = flavor == Flavor::Live && !is_active && !in_code;
        if continues && previous_prose {
            if let Some(Item { kind: ItemKind::Text(rows), source, .. }) = page.items.last_mut() {
                if let Some(row) = rows.last_mut() {
                    row.pieces.push(Piece::Text {
                        text: " ".into(), source: source.end..line.start,
                        look: base, replaced: true, link: None,
                    });
                    row.pieces.extend(paragraph.pieces);
                    source.end = line.end;
                    continue;
                }
            }
        }
        rows.push(paragraph);
        let mut item = Item::new(ItemKind::Text(rows), line.clone());
        item.above = above;
        item.below = below;
        item.left = left;
        if in_code && flavor == Flavor::Live {
            item.left += 4.0 * k;
        }
        item.card = card_ranges.iter().find(|(r, _)| r.start <= line.start && line.start < r.end.max(r.start + 1)).map(|(_, c)| *c);
        if item.card.is_some() {
            item.left += crate::page::CALLOUT_INSET * k;
            item.right += 8.0 * k;
        }
        if flavor == Flavor::Live && heading_rules.iter().any(|r| r.start <= line.start && r.end >= line.end) {
            item.underline = Some(palette.outline);
        }
        cx.claim(&mut item);
        page.items.push(item);
    }
    // Code blocks get a well in Live.
    if flavor == Flavor::Live {
        code_wells(&mut page, &code, palette);
    }
    page
}

/// Count the fenced `block` that starts on `line` among the note's code
/// and, unless it is `active` (being edited), add it to the page as Read's:
/// the header, and its lines when it is open, each still at its place in
/// the note. Gives the offset the page goes on from.
#[allow(clippy::too_many_arguments)]
fn code_widget(text: &str, line: &Range<usize>, block: &Range<usize>, marks: &[Range<usize>], active: bool, outer: Option<usize>, page: &mut Page, cx: &mut Context) -> Option<usize> {
    let opening = marks.first()?;
    let info = text[opening.clone()].trim_start_matches(['`', '~', ' ']);
    let language = reze_document::fence_language(info.split_whitespace().next().unwrap_or(""));
    if crate::visual::kind(&language).is_some() {
        return None;
    }
    let before = &text[line.start..block.start];
    let nested = before.trim_start_matches([' ', '\t', '>']).is_empty();
    // The code's lines without the quote marks and indent before them.
    let body_start = (opening.end + 1).min(block.end);
    let body_end = marks.get(1).map_or(block.end, |closing| closing.start);
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut at = body_start;
    for found in text[body_start..body_end].split_inclusive('\n') {
        let own = found.trim_end_matches(['\n', '\r']);
        let strip: usize = own.chars().take(before.chars().count()).take_while(|c| matches!(c, ' ' | '\t' | '>')).map(char::len_utf8).sum();
        lines.push(at + strip..at + own.len());
        at += found.len();
    }
    let code: String = lines.iter().map(|line| format!("{}\n", &text[line.clone()])).collect();
    if active || !nested {
        cx.code.push(code);
        return None;
    }
    // A fence longer than any in the code.
    let number = cx.code.len();
    let mark = "`".repeat(code.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
    let widget = read::live_code(cx, &format!("{mark}{info}\n{code}{mark}\n"));
    if cx.code.len() != number + 1 {
        cx.code.truncate(number);
        cx.code.push(code);
        return None;
    }
    let k = cx.zoom;
    let base = page.cards.len();
    page.cards.extend(widget.cards.into_iter().map(|mut card| {
        card.parent = card.parent.map(|id| base + id).or(outer);
        card
    }));
    let blank = 0.55 * cx.size * cx.leading;
    let first = page.items.len();
    let mut open = false;
    for mut item in widget.items {
        item.card = item.card.map(|id| base + id);
        if outer.is_some() {
            item.left += crate::page::CALLOUT_INSET * k;
            item.right += 8.0 * k;
        }
        let rows = match &mut item.kind {
            ItemKind::CodeHead(head) => {
                open = head.open;
                item.source = if open { opening.clone() } else { block.clone() };
                page.items.push(item);
                continue;
            }
            ItemKind::Text(rows) if std::mem::take(&mut open) => std::mem::take(rows),
            _ => {
                // What a Python cell printed.
                rebase(&mut item, block.end);
                item.source = block.end..block.end;
                cx.claim(&mut item);
                page.items.push(item);
                continue;
            }
        };
        let last = rows.len().saturating_sub(1);
        for (row, mut paragraph) in rows.into_iter().enumerate() {
            let own = lines.get(row).cloned().unwrap_or(body_end..body_end);
            let from = paragraph.pieces.iter().find_map(|piece| match piece {
                Piece::Text { source, .. } => Some(source.start),
                _ => None,
            }).unwrap_or(0);
            for piece in &mut paragraph.pieces {
                if let Piece::Text { source, .. } = piece {
                    *source = (own.start + source.start - from).min(own.end)..(own.start + source.end - from).min(own.end);
                }
            }
            let mut shown = item.clone();
            shown.kind = ItemKind::Text(vec![paragraph]);
            shown.source = own;
            if row > 0 { shown.above = 0.0; }
            if row < last { shown.below = 0.0; }
            page.items.push(shown);
        }
    }
    // The blank lines around it stand in Live already.
    if let Some(item) = page.items.get_mut(first).filter(|_| text[..line.start].ends_with("\n\n")) {
        item.above = (item.above - blank).max(0.0);
    }
    if let Some(item) = page.items.last_mut().filter(|_| text[block.end..].starts_with("\n\n")) {
        item.below = (item.below - blank).max(0.0);
    }
    Some(block.end + 1)
}

/// Fenced code blocks (sorted, disjoint byte ranges without their trailing
/// newline), from the parser's code spans. Indented code is not one.
fn code_ranges(text: &str, spans: &[reze_document::LiveSpan]) -> Vec<Range<usize>> {
    spans
        .iter()
        .filter(|span| span.style == LiveStyle::Code)
        .filter_map(|span| {
            let block = text.get(span.bytes.clone())?;
            let fence = block.trim_start_matches(' ');
            (fence.starts_with("```") || fence.starts_with("~~~")).then(|| span.bytes.start..span.bytes.start + block.trim_end_matches(['\r', '\n']).len())
        })
        .collect()
}

/// Whether one of `ranges` (sorted, disjoint) reaches into `line`.
fn overlaps_line(ranges: &[Range<usize>], line: &Range<usize>) -> bool {
    let at = ranges.partition_point(|range| range.end <= line.start);
    ranges.get(at).is_some_and(|range| range.start <= line.end)
}

/// Put each fenced block's lines (fences included) on a code card, inside
/// the quote or callout card it sits in (GTK's wells).
fn code_wells(page: &mut Page, code: &[Range<usize>], palette: &Palette) {
    let k = page.k();
    // The open block's number in `code`, its card, and whether it is nested.
    let mut open: Option<(usize, usize, bool)> = None;
    for index in 0..page.items.len() {
        let item = &page.items[index];
        if !matches!(item.kind, ItemKind::Text(_)) {
            continue;
        }
        let at = code.partition_point(|block| block.end <= item.source.start);
        if code.get(at).is_none_or(|block| block.start > item.source.end) {
            continue;
        }
        // A step deck's rows stand for its whole fence: not a code well.
        let mut cursor = item.card;
        // Nor do a widget's (`code_widget`), on its own card.
        let mut deck = false;
        while let Some(card) = cursor {
            deck |= matches!(page.cards[card].kind, CardKind::StepDeck { .. } | CardKind::Code { shape: CodeShape::Block { .. }, .. });
            cursor = page.cards[card].parent;
        }
        if deck {
            continue;
        }
        let (card, nested) = match open {
            Some((block, card, nested)) if block == at => (card, nested),
            _ => {
                let parent = item.card;
                page.cards.push(Card { kind: CardKind::Code { fill: palette.code_body, ring: palette.code_ring, shape: CodeShape::Plain }, fill: palette.code_body, parent });
                let card = page.cards.len() - 1;
                open = Some((at, card, parent.is_some()));
                (card, parent.is_some())
            }
        };
        let item = &mut page.items[index];
        item.card = Some(card);
        if nested {
            // Inset from the card around it.
            item.left += crate::page::CARD_PAD * k;
            item.right += crate::page::CARD_PAD * k;
        } else {
            item.left = crate::page::CODE_PAD * k;
            item.right = crate::page::CODE_PAD * k;
        }
    }
}

/// Every link's target by its byte range (sorted, disjoint), for the
/// pieces it covers: GTK's `link_preview::editor_href`, worked out once per
/// layout rather than on each pointer move. Each link's own source is
/// parsed with `reze_document::link_at`; images give no target.
fn link_targets(text: &str, spans: &[reze_document::LiveSpan]) -> Vec<(Range<usize>, SharedString)> {
    let mut out: Vec<(Range<usize>, SharedString)> = spans
        .iter()
        .filter(|span| span.style == LiveStyle::Link)
        .filter_map(|span| {
            let source = text.get(span.bytes.clone())?;
            let href = reze_document::link_at(source, 0).or_else(|| {
                // An isolated reference has lost its definition. Only the full
                // parser can mark it as a link (never code or escaped text).
                let label = source.strip_prefix("[^")?.strip_suffix(']')?;
                Some(format!("#{}", reze_document::footnote_anchor(label)))
            })?;
            Some((span.bytes.clone(), SharedString::from(href)))
        })
        .collect();
    out.sort_by_key(|(range, _)| range.start);
    out
}

/// The target of the link that covers `from..to`, if any.
fn link_for(links: &[(Range<usize>, SharedString)], from: usize, to: usize) -> Option<SharedString> {
    let at = links.partition_point(|(range, _)| range.start <= from);
    let (range, href) = links.get(at.checked_sub(1)?)?;
    (to <= range.end && from < range.end).then(|| href.clone())
}

/// GTK `live.rs` `fenced_blocks`: each fenced code block (without its
/// trailing newline) and its fence lines, in bytes, in document order.
fn fenced_blocks(text: &str, spans: &[reze_document::LiveSpan]) -> Vec<(Range<usize>, Vec<Range<usize>>)> {
    spans
        .iter()
        .filter(|span| span.style == LiveStyle::Code)
        .filter_map(|span| {
            let block = text.get(span.bytes.clone())?;
            let fence = block.trim_start_matches(' ');
            if !(fence.starts_with("```") || fence.starts_with("~~~")) || !block.contains('\n') {
                return None;
            }
            let body = block.trim_end_matches(['\r', '\n']);
            let end = span.bytes.start + body.len();
            let first = body.find('\n').map_or(end, |at| span.bytes.start + at);
            let mut fences = vec![span.bytes.start..first];
            if let Some(at) = body.rfind('\n') {
                let last = body[at + 1..].trim_start_matches([' ', '\t', '>']);
                if last.starts_with("```") || last.starts_with("~~~") {
                    fences.push(span.bytes.start + at + 1..end);
                }
            }
            Some((span.bytes.start..end, fences))
        })
        .collect()
}

/// GTK `live.rs` `syntax_ranges`: fenced code coloured by its language, as
/// Read colours it. Byte ranges of the note (the lexer counts characters),
/// sorted and disjoint.
fn syntax_ranges(text: &str, blocks: &[(Range<usize>, Vec<Range<usize>>)]) -> Vec<(Range<usize>, reze_document::syntax::Kind)> {
    let mut out = Vec::new();
    let mut last = 0usize;
    for (block, fences) in blocks {
        let Some(opening) = fences.first() else { continue };
        let body_start = (opening.end + 1).min(block.end);
        let body_end = fences.get(1).map_or(block.end, |closing| closing.start);
        if body_start >= body_end || body_end - body_start > 200_000 || body_start < last {
            continue;
        }
        let (Some(info), Some(body)) = (text.get(opening.clone()), text.get(body_start..body_end)) else { continue };
        let language = info
            .trim_start_matches([' ', '`', '~'])
            .split(|c: char| c.is_whitespace() || c == '{')
            .next()
            .unwrap_or_default();
        last = body_start;
        let spans = reze_document::syntax::spans(language, body);
        if spans.is_empty() {
            continue;
        }
        let bytes: Vec<usize> = body.char_indices().map(|(at, _)| at).chain(std::iter::once(body.len())).collect();
        for (from, to, kind) in spans {
            if let (Some(&start), Some(&end)) = (bytes.get(from), bytes.get(to)) {
                if start < end {
                    out.push((body_start + start..body_start + end, kind));
                }
            }
        }
    }
    out.sort_by_key(|(range, _)| range.start);
    out
}

/// The coloured code ranges that reach into `line`.
fn syntax_on(syntax: &[(Range<usize>, reze_document::syntax::Kind)], start: usize, end: usize) -> &[(Range<usize>, reze_document::syntax::Kind)] {
    let first = syntax.partition_point(|(range, _)| range.end <= start);
    let rest = &syntax[first..];
    &rest[..rest.partition_point(|(range, _)| range.start < end)]
}

/// The colour kind of the piece `from..to`, when one range covers it.
fn syntax_at(syntax: &[(Range<usize>, reze_document::syntax::Kind)], from: usize, to: usize) -> Option<reze_document::syntax::Kind> {
    let at = syntax.partition_point(|(range, _)| range.end <= from);
    syntax.get(at).filter(|(range, _)| range.start <= from && to <= range.end).map(|(_, kind)| *kind)
}

/// Code colours as GTK's Live and Source tag them (`LiveEditor::colour`):
/// Read's highlight.js colours, comments quiet and italic.
fn syntax_look(look: &mut Look, kind: reze_document::syntax::Kind, flavor: Flavor, palette: &Palette) {
    if kind == reze_document::syntax::Kind::Comment {
        look.italic = true;
    }
    look.color = palette.syntax(kind, flavor == Flavor::Source);
}

fn callout_accent(palette: &Palette, kind: &str) -> Hsla {
    let (dark, light): (u32, u32) = match read::callout_family(kind) {
        "tip" | "success" => (0x39aa7a, 0x1b6948),
        "warning" => (0xd49a3d, 0x7d520d),
        "error" => (0xdf6f72, 0xa52b30),
        "info" | "question" => (0x65a7e6, 0x245d92),
        "example" => (0xad8be3, 0x6b3998),
        _ => return palette.primary,
    };
    gpui::rgb(if palette.dark { dark } else { light }).into()
}

fn apply(look: &mut Look, style: LiveStyle, palette: &Palette, flavor: Flavor, em: f32) {
    match style {
        LiveStyle::Bold => look.weight = FontWeight(look.weight.0.max(700.0)),
        LiveStyle::Italic => look.italic = true,
        LiveStyle::Strike => look.strike = true,
        LiveStyle::Highlight => look.background = Some(palette.highlight()),
        LiveStyle::Code => {
            look.family = crate::fonts::MONO.into();
            look.size *= 0.9;
            look.color = palette.code_text;
            if flavor == Flavor::Live {
                look.background = Some(palette.code_bg);
            }
        }
        LiveStyle::Math | LiveStyle::MathCommand => {
            look.color = palette.primary;
            look.family = crate::fonts::MONO.into();
            look.size *= 0.92;
        }
        LiveStyle::Link => {
            look.color = palette.link;
            look.underline = flavor == Flavor::Live;
        }
        LiveStyle::CalloutTitle => {
            look.weight = FontWeight(820.0);
            look.size = em * 0.89;
        }
        _ => {}
    }
    // GTK's Source colours (`reze_document::syntax::source_ink`).
    if flavor == Flavor::Source {
        let ink = reze_document::syntax::source_ink(palette.dark);
        match style {
            LiveStyle::Heading(_) => look.color = ink.heading.map_or(palette.primary, source_color),
            LiveStyle::Code => look.color = source_color(ink.code),
            LiveStyle::Math => look.color = source_color(ink.math),
            LiveStyle::MathCommand => look.color = source_color(ink.command),
            LiveStyle::Link => {
                look.color = source_color(ink.link);
                look.underline = true;
            }
            _ => {}
        }
    }
}

fn source_color(hex: &str) -> Hsla {
    let [r, g, b] = reze_document::syntax::rgb(hex);
    gpui::rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into()
}

/// An inline widget (formula, small picture) as a box; a long formula as
/// several, the line breaking between them as in Read.
fn inline_pieces(element: &LiveElement, range: Range<usize>, text: &str, base: &Look, cx: &mut Context) -> Option<Vec<Piece>> {
    match element {
        LiveElement::Formula(formula) => {
            // Where the TeX stands in its dollars.
            let inside = text.get(range.clone()).and_then(|source| source.find(formula.tex.as_str()));
            let parts = inside.map_or_else(Vec::new, |_| cx.formula_parts(&formula.tex));
            if let (Some(inside), true) = (inside, parts.len() > 1) {
                let (start, last) = (range.start + inside, parts.len() - 1);
                return Some(parts.iter().enumerate().map(|(index, (tex, part))| {
                    let (content, width, height, descent) = cx.formula(tex, false, base.color, base.size);
                    let from = if index == 0 { range.start } else { start + part.start };
                    let to = if index == last { range.end } else { start + part.end };
                    Piece::Box { width, height, descent, source: from..to, content, link: None }
                }).collect());
            }
            let (content, w, h, d) = cx.formula(&formula.tex, false, base.color, base.size);
            if cx.formula_failed(&formula.tex, false) {
                return None;
            }
            Some(vec![Piece::Box { width: w, height: h, descent: d, source: range, content, link: None }])
        }
        LiveElement::Image { target, title, .. } => {
            let (content, natural) = cx.picture_titled(target, title)?;
            // GTK's inline cap, 260 by 150.
            let (w, h) = inline_picture_size(natural, cx.zoom);
            Some(vec![Piece::Box { width: w, height: h, descent: 0.0, source: range, content, link: None }])
        }
        _ => None,
    }
}

/// An inline picture's size: its own, shrunk into 260 by 150 (at 100%).
fn inline_picture_size(natural: (f32, f32), zoom: f32) -> (f32, f32) {
    let (w, h) = crate::page::fit(natural, 260.0 * zoom);
    let tallest = 150.0 * zoom;
    if h > tallest { (w * tallest / h, tallest) } else { (w, h) }
}

#[test]
fn inline_pictures_fit_gtks_box() {
    assert_eq!(inline_picture_size((100.0, 50.0), 1.0), (100.0, 50.0));
    assert_eq!(inline_picture_size((520.0, 100.0), 1.0), (260.0, 50.0));
    assert_eq!(inline_picture_size((200.0, 300.0), 1.0), (100.0, 150.0));
}

/// A block widget (display formula, table, picture, diagram) as an item.
fn widget_item(element: &LiveElement, range: Range<usize>, text: &str, cx: &mut Context) -> Option<Item> {
    let em = cx.size;
    let mut item = match element {
        LiveElement::Formula(formula) => {
            let ink = cx.palette.text;
            let room = cx.column;
            let (content, w, h, _) = cx.display_formula(formula.tex.trim(), ink, em, room);
            if cx.formula_failed(formula.tex.trim(), true) {
                return None;
            }
            // Keeps its size and scrolls sideways when wide (GTK's Live
            // `display_scroller`).
            let mut item = Item::new(ItemKind::Figure { content, natural: (w, h), caption: None, link: None, view: None, frame: None }, range.clone());
            item.scrolls = true;
            item
        }
        LiveElement::Image { target, title, .. } => {
            let (content, mut natural) = cx.picture_titled(target, title)?;
            let view = cx.viewable.take();
            // A raw `<img width height>` keeps its size here too (GTK's
            // `html_picture_sizes`).
            let asked = text.get(range.clone()).and_then(reze_document::html::HtmlTag::parse)
                .filter(|_| matches!(content, BoxContent::Image(Some(_))))
                .and_then(|tag| crate::read::html_size((tag.pixels("width"), tag.pixels("height")), natural, em));
            natural = asked.unwrap_or(natural);
            let k = cx.zoom;
            let bare = crate::read::sized_bare(asked.map(|(w, h)| (w / k, h / k)));
            let frame = if bare { None } else { crate::read::framed(cx.palette, &content, view.as_deref(), (natural.0 / k, natural.1 / k)) };
            Item::new(ItemKind::Figure { content, natural, caption: None, link: None, view, frame }, range.clone())
        }
        LiveElement::Diagram { source, mermaid } => {
            // The document parser has already stripped fences and converted
            // non-Mermaid diagrams to SVG, including chart and tree blocks.
            let language = if *mermaid { "mermaid" } else { "svg" };
            let (content, natural) = cx.figure(language, source, 720.0)?;
            let view = cx.viewable.take();
            Item::new(ItemKind::Figure { content, natural, caption: None, link: None, view, frame: None }, range.clone())
        }
        LiveElement::Table(_) => {
            // The table as Read draws it, from the note's own words, so
            // every mark and link stays; any click goes back to its Markdown.
            let mut page = read::build(&table_slice(text, range.clone()), cx);
            let mut table = page.items.drain(..).find(|item| matches!(item.kind, ItemKind::Table(_)))?;
            rebase(&mut table, range.start);
            table.source = range.clone();
            table
        }
        LiveElement::Steps(_) => return None,
    };
    let gap = match element {
        LiveElement::Formula(_) => read::display_gap(em, cx.zoom),
        LiveElement::Diagram { .. } => 1.2 * em,
        _ => 0.8 * em,
    };
    item.above = gap;
    item.below = gap;
    item.source = range;
    Some(item)
}

/// A table's own Markdown, without the quote markers and indent that the
/// lines of a nested one carry, and with the note's link and footnote
/// definitions so its references still resolve.
fn table_slice(text: &str, range: Range<usize>) -> String {
    let mut out = String::new();
    for line in text.get(range).unwrap_or_default().lines() {
        out.push_str(line.trim_start_matches([' ', '\t', '>']));
        out.push('\n');
    }
    if text.contains("]:") {
        out.push('\n');
        for line in text.lines().filter(|line| line.starts_with('[') && line.contains("]:")) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Point every offset inside `item` at `at` (a widget shown for a range).
fn rebase(item: &mut Item, at: usize) {
    let fix = |paragraph: &mut Paragraph| {
        for piece in &mut paragraph.pieces {
            match piece {
                Piece::Text { source, replaced, .. } => {
                    *source = at..at;
                    *replaced = true;
                }
                Piece::Box { source, .. } | Piece::Hidden { source } => *source = at..at,
            }
        }
    };
    match &mut item.kind {
        ItemKind::Text(paragraphs) => paragraphs.iter_mut().for_each(fix),
        ItemKind::Table(table) => table.rows.iter_mut().flatten().for_each(|cell| fix(&mut cell.paragraph)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn characters_map_to_bytes() {
        assert_eq!(super::char_to_byte("aé$x$", &[0, 2, 5]), vec![0, 3, 6]);
    }
}

/// Index once per build instead of rescanning every span on every line.
/// Preserve parser order for overlapping styles and the newline of an empty row.
fn spans_by_line<'a>(lines: &[Range<usize>], spans: &'a [reze_document::LiveSpan]) -> Vec<Vec<&'a reze_document::LiveSpan>> {
    let mut indexed = vec![Vec::new(); lines.len()];
    for span in spans {
        let start = lines.partition_point(|line| line.end.max(line.start + 1) <= span.bytes.start);
        for index in start..lines.len() {
            if lines[index].start >= span.bytes.end { break; }
            indexed[index].push(span);
        }
    }
    indexed
}

#[test]
fn style_index_matches_intersection_in_parser_order() {
    let text = "# عربي\n\n- **one**\n  - two _italic_\n\n> quoted\n> second\n";
    let (spans, _) = reze_document::live_layout(text, true);
    let mut start = 0;
    let lines: Vec<_> = text.split('\n').map(|line| {
        let range = start..start + line.len();
        start = range.end + 1;
        range
    }).collect();
    for (line, actual) in lines.iter().zip(spans_by_line(&lines, &spans)) {
        let expected: Vec<_> = spans.iter().filter(|s| s.bytes.start < line.end.max(line.start + 1) && s.bytes.end > line.start).collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn code_starts_closed_in_live_and_read_and_opens_for_the_caret() {
    let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
    let text = "Intro\n\n```python\nprint(1)\n\nx = 2\n```\n\nMiddle\n\n> ```rust\n> let y = 3;\n> ```\n\n```reze-tree\n{\"values\":[\"5\",\"3\"]}\n```\n\nEnd\n";
    let make = |caret: Range<usize>, turned: &[usize], live: bool| {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        cx.fold_code = true;
        cx.toggled = std::rc::Rc::new(turned.iter().map(|number| read::CODE_TOGGLE + number).collect());
        let page = if live { build(text, Flavor::Live, caret, &mut cx) } else { read::build(text, &mut cx) };
        let heads: Vec<(usize, bool, String)> = page.items.iter().filter_map(|item| match &item.kind {
            ItemKind::CodeHead(head) => Some((head.number, head.open, head.language.to_string())),
            _ => None,
        }).collect();
        (page, heads, cx.code)
    };
    let away = usize::MAX..usize::MAX;
    let code = ["print(1)\n\nx = 2\n", "let y = 3;\n"];
    let head = |number: usize, open: bool| (number, open, ["Python", "Rust"][number].to_owned());
    // Closed in both, a drawing no code block; the same block turns in both.
    for live in [true, false] {
        for turned in [vec![], vec![0], vec![1]] {
            let (_, heads, found) = make(away.clone(), &turned, live);
            assert_eq!(found, code, "{live}");
            assert_eq!(heads, [head(0, turned.contains(&0)), head(1, turned.contains(&1))], "{live} {turned:?}");
        }
    }
    // Open, each line is at its place in the note.
    for turned in [0, 1] {
        let (page, ..) = make(away.clone(), &[turned], true);
        for line in [["print(1)", "x = 2"].as_slice(), &["let y = 3;"]][turned] {
            let item = page.items.iter().find(|item| text.get(item.source.clone()) == Some(*line)).unwrap_or_else(|| panic!("{line}"));
            let ItemKind::Text(rows) = &item.kind else { panic!("{line}") };
            let shown: String = rows[0].pieces.iter().map(|piece| match piece {
                Piece::Text { text: shown, source, .. } => { assert_eq!(text[source.clone()], **shown); shown.to_string() }
                _ => String::new(),
            }).collect();
            assert_eq!(shown, *line);
            let card = item.card.unwrap();
            assert!(matches!(page.cards[card].kind, CardKind::Code { shape: CodeShape::Block { open: true, .. }, .. }), "on Read's card alone");
        }
    }
    // Being edited it is its Markdown, and the count goes on.
    let caret = text.find("x = 2").unwrap();
    let (page, heads, found) = make(caret..caret, &[], true);
    assert_eq!((heads, found), (vec![head(1, false)], code.map(str::to_owned).to_vec()));
    assert!(page.items.iter().any(|item| &text[item.source.clone()] == "```python"));
}

#[test]
fn rendered_fences_do_not_open_code_cards_on_following_text() {
    let text = "Intro\n\n```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>\n```\n\nAfter";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(text, Flavor::Live, 0..5, &mut cx);
    assert!(page.items.iter().any(|item| matches!(item.kind, ItemKind::Figure { .. })));
    // The drawing's own box is the only card.
    let boxed: Vec<_> = page.items.iter().filter_map(|item| item.card).map(|card| &page.cards[card].kind).collect();
    assert!(boxed.len() <= 1 && boxed.iter().all(|kind| matches!(kind, CardKind::Diagram { .. })));
    assert!(page.items.iter().all(|item| item.card.is_none() || matches!(item.kind, ItemKind::Figure { .. })));
}

#[test]
fn front_matter_is_a_card_only_away_from_the_live_caret() {
    let text = "---\ntitle: Notes\ntags: [one, two]\n---\n\nFirst line";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    for (flavor, caret, card) in [(Flavor::Live, 6, false), (Flavor::Live, text.len(), true), (Flavor::Source, text.len(), false)] {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let page = build(text, flavor, caret..caret, &mut cx);
        assert_eq!(page.text, text);
        assert_eq!(page.cards.iter().any(|c| matches!(c.kind, CardKind::Properties { .. })), card);
        assert_eq!(page.items.last().unwrap().source.end, text.len());
    }
}

#[test]
fn inactive_heading_has_no_indent_for_hidden_hashes() {
    let text = "# A heading that wraps\n\nNext line";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(text, Flavor::Live, text.len()..text.len(), &mut cx);
    let ItemKind::Text(lines) = &page.items[0].kind else { panic!() };
    assert_eq!(lines[0].indent, 0.0);
}

#[test]
fn live_reflows_soft_breaks_only_in_inactive_prose() {
    let text = "one\ntwo\nthree  \nfour\n\nend";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(text, Flavor::Live, text.len()..text.len(), &mut cx);
    assert_eq!(page.items[0].source, 0..15);
    assert_eq!(page.items[1].source, 16..20);
    let ItemKind::Text(rows) = &page.items[0].kind else { panic!() };
    assert_eq!(rows[0].pieces[1].source(), 3..4);
    for (mode, caret) in [(Flavor::Live, 5), (Flavor::Source, text.len())] {
        let page = build(text, mode, caret..caret, &mut cx);
        assert_eq!(page.items[0].source, 0..3);
        assert_eq!(page.items[1].source, 4..7);
    }
}

#[test]
fn live_decks_preserve_step_numbers_while_editing_an_earlier_deck() {
    let deck = "```reze-steps\n# Demo\n## One\nA\n## Two\nB\n```";
    let text = format!("{deck}\n\n{deck}\n\nEnd");
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    std::rc::Rc::make_mut(&mut cx.steps).insert(1, 1);
    for (caret, expected) in [(12, vec![(1, 1)]), (text.len(), vec![(0, 0), (1, 1)])] {
        let page = build(&text, Flavor::Live, caret..caret, &mut cx);
        let nav: Vec<_> = page.items.iter().filter_map(|item| match &item.kind {
            ItemKind::StepNav(nav) => Some((nav.deck, nav.current)),
            _ => None,
        }).collect();
        assert_eq!(nav, expected);
        assert!(page.items.last().unwrap().card.is_none());
    }
}


#[test]
fn nested_markers_stay_on_their_line_and_source_keeps_literal_text() {
    let text = "Title

- - first
- second
";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let markers = |page: Page| {
        let mut ranges = Vec::new();
        for item in page.items {
            if let ItemKind::Text(lines) = item.kind {
                for piece in lines.iter().flat_map(|line| &line.pieces) {
                    if let Piece::Box { content: BoxContent::Bullet(..), source, .. } = piece {
                        ranges.push(source.clone());
                    }
                }
            }
        }
        ranges
    };
    let live = build(text, Flavor::Live, 0..0, &mut cx);
    let nested = live.items.iter().find(|item| item.source.start == 7).unwrap();
    let ItemKind::Text(rows) = &nested.kind else { panic!("expected list text") };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].first_indent, NEST);
    assert_eq!(markers(live), [7..9, 9..11, 17..19]);
    assert_eq!(markers(build(text, Flavor::Live, 12..12, &mut cx)), [17..19]);
    assert!(markers(build(text, Flavor::Source, 0..0, &mut cx)).is_empty());
}

#[test]
fn fenced_code_is_coloured_by_language_in_bytes() {
    use reze_document::syntax::Kind;
    let text = "Intro é\n\n```python {.cell}\ndéf = 1\ndef area(r):\n    return 2  # two\n```\n\n`inline` def";
    let (spans, _) = reze_document::live_layout(text, true);
    let blocks = fenced_blocks(text, &spans);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].1.len(), 2);
    assert_eq!(&text[blocks[0].1[0].clone()], "```python {.cell}");
    assert_eq!(&text[blocks[0].1[1].clone()], "```");
    let syntax = syntax_ranges(text, &blocks);
    let kind_at = |needle: &str| {
        let at = text.find(needle).unwrap();
        syntax_at(&syntax, at, at + needle.len())
    };
    // Byte offsets stay right after a multi-byte character in the block.
    assert_eq!(kind_at("def area"), None);
    assert_eq!(kind_at("def"), Some(Kind::Keyword));
    assert_eq!(kind_at("area"), Some(Kind::Function));
    assert_eq!(kind_at("# two"), Some(Kind::Comment));
    assert!(syntax.iter().all(|(range, _)| text.is_char_boundary(range.start) && text.is_char_boundary(range.end)));
    assert!(syntax.windows(2).all(|pair| pair[0].0.end <= pair[1].0.start));
    // Only the fenced body: not the fence lines or inline code after it.
    let body = text.find("déf").unwrap()..text.rfind("\n```").unwrap();
    assert!(syntax.iter().all(|(range, _)| body.start <= range.start && range.end <= body.end));
    let line = text.find("def area").unwrap()..text.find("\n    return").unwrap();
    assert!(syntax_on(&syntax, line.start, line.end).iter().all(|(range, _)| range.start < line.end && range.end > line.start));
    assert!(!syntax_on(&syntax, line.start, line.end).is_empty());
}

#[test]
fn live_and_source_paint_code_tokens_and_live_quiets_fences() {
    let text = "Top\n\n```python\ndef area(r):\n    return 2  # two\n```\n\nEnd";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let pieces = |page: &Page| {
        let mut out = Vec::new();
        for item in &page.items {
            if let ItemKind::Text(rows) = &item.kind {
                for piece in rows.iter().flat_map(|row| &row.pieces) {
                    if let Piece::Text { text, look, .. } = piece {
                        out.push((text.to_string(), look.clone()));
                    }
                }
            }
        }
        out
    };
    for flavor in [Flavor::Live, Flavor::Source] {
        let mut keyword = Look::new(crate::fonts::MONO, 10.0, palette.text);
        syntax_look(&mut keyword, reze_document::syntax::Kind::Keyword, flavor, &palette);
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let page = build(text, flavor, 0..0, &mut cx);
        let all = pieces(&page);
        let def = all.iter().find(|(t, _)| t == "def").expect("keyword piece");
        assert_eq!(def.1.color, keyword.color, "{flavor:?}");
        let comment = all.iter().find(|(t, _)| t.starts_with("# two")).expect("comment piece");
        assert!(comment.1.italic);
        let fence = all.iter().find(|(t, _)| t.starts_with("```python")).expect("fence piece");
        assert_eq!(fence.1.color == Palette::alpha(palette.muted, 0.8), flavor == Flavor::Live, "{flavor:?}");
    }
}

#[test]
fn link_ranges_map_pieces_to_their_target() {
    let text = "See [the **docs**](https://example.com/a \"Title\") or <https://b.example>, ![pic](x.png).";
    let (spans, _) = reze_document::live_layout(text, true);
    let links = link_targets(text, &spans);
    let first = text.find('[').unwrap()..text.find(") or").unwrap() + 1;
    let auto = text.find('<').unwrap()..text.find('>').unwrap() + 1;
    assert_eq!(links, vec![(first.clone(), SharedString::from("https://example.com/a")), (auto.clone(), SharedString::from("https://b.example"))]);
    let docs = text.find("docs").unwrap();
    assert_eq!(link_for(&links, docs, docs + 4).as_deref(), Some("https://example.com/a"));
    assert_eq!(link_for(&links, first.start, first.end).as_deref(), Some("https://example.com/a"));
    assert_eq!(link_for(&links, auto.start + 1, auto.end - 1).as_deref(), Some("https://b.example"));
    assert_eq!(link_for(&links, 0, 3), None);
    assert_eq!(link_for(&links, first.end, first.end + 3), None);
    // A piece reaching past the link is not the link's.
    assert_eq!(link_for(&links, first.end - 1, first.end + 1), None);
    let pic = text.find("pic").unwrap();
    assert_eq!(link_for(&links, pic, pic + 3), None);
}

#[test]
fn live_and_source_link_pieces_carry_their_target() {
    let text = "Read [the guide](notes/guide.md#setup) first.\n\nLast line";
    let link = text.find('[').unwrap()..text.find(" first").unwrap();
    let palette = Palette::resolve(&serde_json::json!({}), true);
    for (flavor, caret) in [(Flavor::Live, text.len()), (Flavor::Live, 8), (Flavor::Source, 0)] {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let page = build(text, flavor, caret..caret, &mut cx);
        let mut seen = String::new();
        for item in &page.items {
            let ItemKind::Text(rows) = &item.kind else { continue };
            for piece in rows.iter().flat_map(|row| &row.pieces) {
                let Piece::Text { text: shown, source, link: target, .. } = piece else { continue };
                let inside = link.start <= source.start && source.end <= link.end;
                assert_eq!(target.as_deref(), inside.then_some("notes/guide.md#setup"), "{flavor:?} {shown:?}");
                if inside {
                    seen.push_str(shown);
                }
            }
        }
        assert!(seen.contains("the guide"), "{flavor:?}: {seen:?}");
    }
}

#[test]
fn task_items_show_their_box_without_a_bullet() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    for text in ["- [ ] top", "> - [ ] quoted", "1. [ ] numbered"] {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        // The caret sits on the last line, so the task line is drawn, not revealed.
        let note = format!("{text}\n\nEnd");
        let page = build(&note, Flavor::Live, note.len()..note.len(), &mut cx);
        let (mut boxes, mut bullets) = (0, 0);
        for item in &page.items {
            if let ItemKind::Text(rows) = &item.kind {
                for piece in rows.iter().flat_map(|row| &row.pieces) {
                    match piece {
                        Piece::Box { content: BoxContent::Task { .. }, .. } => boxes += 1,
                        Piece::Box { content: BoxContent::Bullet(..), .. } => bullets += 1,
                        _ => {}
                    }
                }
            }
        }
        assert_eq!((boxes, bullets), (1, 0), "{text}");
    }
}

#[test]
fn code_wells_follow_the_parser_through_quotes_lists_and_long_fences() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let text = "> ```python\n> x = 1\n> ```\n\n- item\n\n      ```\n\n````md\n```\ninner\n```\n````\n\nAfter";
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(text, Flavor::Live, text.len()..text.len(), &mut cx);
    let in_well = |needle: &str| {
        let at = text.find(needle).unwrap();
        let item = page.items.iter().find(|item| item.source.start <= at && at <= item.source.end).unwrap();
        item.card.is_some_and(|card| matches!(page.cards[card].kind, CardKind::Code { .. }))
    };
    assert!(in_well("x = 1"));
    assert!(in_well("inner"));
    let boxed = |item: &Item| matches!(&item.kind, ItemKind::Text(rows) if rows.iter().flat_map(|row| &row.pieces).any(|piece| matches!(piece, Piece::Text { look, .. } if look.background.is_some())));
    assert!(!page.items.iter().filter(|item| item.card.is_some_and(|card| matches!(page.cards[card].kind, CardKind::Code { .. }))).any(boxed), "code on its card has no second background");
    assert!(!in_well("After"));
    assert!(!in_well("item"));
    // The quoted block's well sits inside the quote's card.
    let quoted = page.cards.iter().find(|card| matches!(card.kind, CardKind::Code { .. })).unwrap();
    assert!(quoted.parent.is_some_and(|card| matches!(page.cards[card].kind, CardKind::Quote { .. })));
}

#[test]
fn live_tables_keep_their_formatting() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let text = "> | A | B |\n> |---|---|\n> | *it* ~~no~~ | [go](x.md) |\n\nEnd";
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(text, Flavor::Live, text.len()..text.len(), &mut cx);
    let table = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::Table(table) => Some(table),
        _ => None,
    }).expect("a table");
    let pieces: Vec<&Piece> = table.rows[1].iter().flat_map(|cell| &cell.paragraph.pieces).collect();
    let look = |needle: &str| pieces.iter().find_map(|piece| match piece {
        Piece::Text { text, look, link, .. } if text.contains(needle) => Some((look.italic, look.strike, link.clone())),
        _ => None,
    }).expect("cell text");
    assert!(look("it").0);
    assert!(look("no").1);
    assert_eq!(look("go").2.as_deref(), Some("x.md"));
}

#[test]
fn only_the_element_under_the_caret_opens_and_a_selection_opens_nothing_new() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let text = "a $x$ and $y$\n\n$$\nz\n$$\n\nEnd";
    let second = text.find("$y$").unwrap();
    let block = text.find("$$").unwrap();
    let shown = |point: usize, selection: Option<Range<usize>>| {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let line = if point < block { 0..text.find('\n').unwrap() } else { block..block + 2 };
        cx.reveal = Some(Reveal { point, line: line.clone(), selection, found: None });
        let page = build(text, Flavor::Live, line, &mut cx);
        let boxes = page.items.iter().filter_map(|item| match &item.kind {
            ItemKind::Text(rows) => Some(rows.iter().flat_map(|row| &row.pieces).filter(|piece| matches!(piece, Piece::Box { .. })).count()),
            _ => None,
        }).sum::<usize>();
        let figures = page.items.iter().filter(|item| matches!(item.kind, ItemKind::Figure { .. })).count();
        (boxes, figures)
    };
    assert_eq!(shown(0, None), (2, 1));
    assert_eq!(shown(second + 1, None), (1, 1));
    // Select All from the start keeps every widget drawn.
    assert_eq!(shown(0, Some(0..text.len())), (2, 1));
    // A block opened by the caret stays open while selected within.
    assert_eq!(shown(block, None).1, 0);
    assert_eq!(shown(block, Some(0..text.len())).1, 0);
}

#[test]
fn live_footnote_hover_uses_reader_excerpt() {
    let text = "See [^É] or `[^É]`.\n\n[^é]: More detail.";
    let (spans, _) = reze_document::live_layout(text, true);
    let links = link_targets(text, &spans);
    assert_eq!(links.len(), 1);
    let href = link_for(&links, 4, 9).unwrap();
    let excerpt = reze_document::editing::footnote_excerpt(text, href.strip_prefix('#').unwrap()).unwrap();
    assert_eq!(excerpt.1, "More detail.");
}
