//! Scroll anchoring: the reading place holds while the page is laid out
//! again for anything but an edit (pictures, web previews, Python output and
//! formulas landing, a callout or `<details>` toggled, Live's shown source
//! moving with the caret).
//!
//! GTK holds a mark (`decorations.rs` `ReaderView::jump_keeping`,
//! `keep_jump_visible`) and re-applies it while graphics land
//! (`graphics.rs`). Here the place is captured before the new layout and put
//! back after it:
//!
//! - the line at the top of the text area is inside a text item: that line
//!   (by its source offset within the item) stays at the same height, even
//!   when the item itself rewraps around a formula that landed;
//! - otherwise the first item starting in view keeps its top where it was,
//!   so a picture partly above the view grows upwards, out of sight;
//! - one tall item filling the view keeps the same distance from its top.
//!
//! Items are matched across the rebuild by what they stand for (their
//! block's Markdown offset in Read, their source offset in Live and Source,
//! and their place among items sharing it), so the anchor survives items
//! being added or removed above it. A smooth scroll in flight (a Find step,
//! an outline or link jump) has its target held the same way, which is
//! GTK's `extend_jump`: the jump ends on its target even when pictures
//! above it land on the way.
//!
//! A step deck is one item to the anchor, held by its heading: a step's
//! items come and go with every Previous and Next, and their offsets are
//! the step's own, so matching them would move the view while stepping.

use crate::page::{ItemKind, Page, PageLayout, Placed};

/// What an item stands for, stable across rebuilds of the same text:
/// whether it has a Read block anchor, that anchor (or else its source
/// start), and its place among the consecutive items sharing it.
pub type Key = (bool, usize, usize);

/// Keys from here up stand for step decks: `(true, usize::MAX - deck, n)`,
/// `n` 0 for the deck's heading, which alone is ever held.
const DECKS: usize = usize::MAX - 100_000;

fn in_deck(key: Key) -> bool {
    key.0 && key.1 > DECKS
}

fn deck_key(deck: usize, place: usize) -> Key {
    (true, usize::MAX - deck, place)
}

/// An anchor anywhere in a deck, moved to the deck's heading.
fn onto_deck(spans: &[Span], line: f32, anchor: Anchor) -> Anchor {
    if !in_deck(anchor.key) {
        return anchor;
    }
    match spans.iter().position(|span| span.key == (true, anchor.key.1, 0)) {
        Some(index) => Anchor { index, key: spans[index].key, delta: line - spans[index].y, inner: None },
        None => anchor,
    }
}

/// A laid-out item as the anchor sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub y: f32,
    pub height: f32,
    pub key: Key,
}

/// A held place: the item, and where the anchored line sits against it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub index: usize,
    pub key: Key,
    /// The anchored line's distance below the item's top (negative when
    /// the item starts below the line).
    pub delta: f32,
    /// In a text item: the start of the shown line holding the anchored
    /// line (an offset from the item's source start), and the anchored
    /// line's distance below that shown line's top.
    pub inner: Option<(usize, f32)>,
}

/// The place of page line `line`, with `reach` pixels of view below it.
/// `inner(index, local)` names the text line `local` pixels into item
/// `index` (its offset from the item's source start, and its top), or
/// `None` for an item without text lines.
pub fn capture(spans: &[Span], line: f32, reach: f32, inner: impl Fn(usize, f32) -> Option<(usize, f32)>) -> Option<Anchor> {
    if spans.is_empty() || !line.is_finite() {
        return None;
    }
    let first = spans.partition_point(|span| span.y < line);
    let containing = first.checked_sub(1).filter(|&index| spans[index].y + spans[index].height > line);
    if let Some(index) = containing {
        let local = line - spans[index].y;
        if let Some((offset, top)) = inner(index, local) {
            let anchor = Anchor { index, key: spans[index].key, delta: local, inner: Some((offset, local - top)) };
            return Some(onto_deck(spans, line, anchor));
        }
    }
    let index = match spans.get(first) {
        Some(span) if span.y < line + reach.max(0.0) => first,
        _ => containing.unwrap_or_else(|| first.min(spans.len() - 1)),
    };
    Some(onto_deck(spans, line, Anchor { index, key: spans[index].key, delta: line - spans[index].y, inner: None }))
}

/// The anchor's item in a new layout: whether it is the same item, or the
/// nearest one before it when it is gone (folded away).
fn locate(anchor: &Anchor, spans: &[Span]) -> Option<(usize, bool)> {
    if spans.get(anchor.index).is_some_and(|span| span.key == anchor.key) {
        return Some((anchor.index, true));
    }
    if let Some(index) = spans.iter().position(|span| span.key == anchor.key) {
        return Some((index, true));
    }
    spans
        .iter()
        .enumerate()
        .filter(|(_, span)| span.key <= anchor.key)
        .max_by_key(|(_, span)| span.key)
        .map(|(index, _)| (index, false))
}

/// Where the anchored line is in the new layout `spans`. `inner_y(index,
/// offset)` gives the top of the text line holding `offset` (from the
/// item's source start) inside item `index`.
pub fn restore(anchor: &Anchor, spans: &[Span], inner_y: impl Fn(usize, usize) -> Option<f32>) -> Option<f32> {
    let (index, same) = locate(anchor, spans)?;
    let span = spans[index];
    if let Some((offset, below)) = anchor.inner.filter(|_| same) {
        if let Some(top) = inner_y(index, offset) {
            return Some(span.y + top + below);
        }
    }
    // A deck's heading stands for the whole card below it.
    if in_deck(anchor.key) {
        return Some(span.y + anchor.delta);
    }
    Some(span.y + anchor.delta.min(span.height.max(0.0)))
}

/// A scroll kept on the page: `reach` is the text area's height, so the
/// largest scroll shows the page's end at the bottom.
pub fn clamp_scroll(scroll: f32, page_height: f32, reach: f32) -> f32 {
    scroll.clamp(0.0, (page_height - reach).max(0.0))
}

/// The page's items as spans.
pub fn spans(page: &Page, layout: &PageLayout) -> Vec<Span> {
    let mut previous: Option<Key> = None;
    // The deck being walked, and the items of it seen.
    let mut deck: Option<(usize, usize)> = None;
    page.items
        .iter()
        .zip(&layout.items)
        .map(|(item, placed)| {
            if let ItemKind::StepHead(head) = &item.kind {
                deck = Some((head.deck, 0));
            }
            if let Some((number, place)) = deck {
                deck = (!matches!(item.kind, ItemKind::StepNav(_))).then_some((number, place + 1));
                previous = None;
                return Span { y: placed.y, height: placed.height, key: deck_key(number, place) };
            }
            let base = (item.anchor.is_some(), item.anchor.unwrap_or(item.source.start));
            let ordinal = match previous {
                Some((anchored, at, count)) if (anchored, at) == base => count + 1,
                _ => 0,
            };
            let key = (base.0, base.1, ordinal);
            previous = Some(key);
            Span { y: placed.y, height: placed.height, key }
        })
        .collect()
}

/// The shown line `local` pixels into text item `index`: its start (from
/// the item's source start) and its top within the item.
fn text_line_at(page: &Page, layout: &PageLayout, index: usize, local: f32) -> Option<(usize, f32)> {
    let Placed::Text(paragraphs) = &layout.items.get(index)?.placed else { return None };
    let item = page.items.get(index)?;
    let entry = paragraphs.iter().rev().find(|entry| local >= entry.0).or(paragraphs.first())?;
    let top = entry.0;
    let line = entry.1.lines.iter().find(|line| local - top < line.y + line.height).or(entry.1.lines.last())?;
    let offset = line.source.start.checked_sub(item.source.start)?;
    Some((offset, top + line.y))
}

/// The top, within text item `index`, of the shown line holding `offset`
/// (from the item's source start).
fn text_line_top(page: &Page, layout: &PageLayout, index: usize, offset: usize) -> Option<f32> {
    let Placed::Text(paragraphs) = &layout.items.get(index)?.placed else { return None };
    let item = page.items.get(index)?;
    let offset = item.source.start + offset;
    if offset > item.source.end {
        return None;
    }
    let entry = paragraphs.iter().rev().find(|entry| entry.1.source.start <= offset).or(paragraphs.first())?;
    Some(entry.0 + entry.1.caret(offset, true).y)
}

/// A pane's reading place (and its smooth scroll's target) across one
/// re-layout. Scrolls are the page line at the top of the text area.
pub struct Hold {
    view: Option<Anchor>,
    target: Option<Anchor>,
}

impl Hold {
    /// Capture before the page is built and laid out again. `reach` is the
    /// text area's height. A pane at the very top stays there.
    pub fn capture(page: &Page, layout: &PageLayout, scroll: f32, target: Option<f32>, reach: f32) -> Option<Self> {
        if layout.items.is_empty() {
            return None;
        }
        let spans = spans(page, layout);
        let at = |line: f32| {
            if line > 0.0 {
                capture(&spans, line, reach, |index, local| text_line_at(page, layout, index, local))
            } else {
                None
            }
        };
        let hold = Hold { view: at(scroll), target: target.and_then(|line| at(line)) };
        (hold.view.is_some() || hold.target.is_some()).then_some(hold)
    }

    /// Put the place back in the new layout.
    pub fn restore(&self, page: &Page, layout: &PageLayout, scroll: &mut f32, target: &mut Option<f32>, reach: f32) {
        let spans = spans(page, layout);
        let line = |anchor: &Anchor| {
            restore(anchor, &spans, |index, offset| text_line_top(page, layout, index, offset))
                .map(|line| clamp_scroll(line, layout.height, reach))
        };
        if let Some(next) = self.view.as_ref().and_then(|anchor| line(anchor)) {
            *scroll = next;
        }
        if let (Some(goal), Some(next)) = (target.as_mut(), self.target.as_ref().and_then(|anchor| line(anchor))) {
            *goal = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items of these heights, one after another, keyed by their order.
    fn page(heights: &[f32]) -> Vec<Span> {
        let mut y = 0.0;
        heights
            .iter()
            .enumerate()
            .map(|(index, &height)| {
                let span = Span { y, height, key: (false, index * 10, 0) };
                y += height;
                span
            })
            .collect()
    }

    fn height(spans: &[Span]) -> f32 {
        spans.last().map_or(0.0, |span| span.y + span.height)
    }

    fn no_text(_: usize, _: f32) -> Option<(usize, f32)> {
        None
    }

    fn no_lines(_: usize, _: usize) -> Option<f32> {
        None
    }

    #[test]
    fn a_step_deck_holds_by_its_heading_however_its_steps_change() {
        let span = |y, height, key| Span { y, height, key };
        // A paragraph, then a deck: heading, two body items and controls.
        let old = [span(0.0, 100.0, (true, 0, 0)), span(100.0, 0.0, deck_key(0, 0)), span(100.0, 200.0, deck_key(0, 1)), span(300.0, 200.0, deck_key(0, 2)), span(900.0, 40.0, deck_key(0, 3))];
        for line in [250.0, 700.0, 920.0] {
            let anchor = capture(&old, line, 500.0, no_text).unwrap();
            assert_eq!((anchor.index, anchor.delta), (1, line - 100.0));
            // The next step: one body item, everything else where it was.
            let new = [old[0], old[1], span(100.0, 40.0, deck_key(0, 1)), span(900.0, 40.0, deck_key(0, 2))];
            assert_eq!(restore(&anchor, &new, no_lines), Some(line));
        }
    }

    #[test]
    fn an_item_above_growing_keeps_the_place() {
        let old = page(&[100.0; 10]);
        let anchor = capture(&old, 600.0, 400.0, no_text).unwrap();
        assert_eq!((anchor.index, anchor.delta), (6, 0.0));
        let mut heights = [100.0; 10];
        heights[2] = 350.0;
        let new = page(&heights);
        assert_eq!(restore(&anchor, &new, no_lines), Some(850.0));
    }

    #[test]
    fn an_item_below_growing_changes_nothing() {
        let old = page(&[100.0; 10]);
        let anchor = capture(&old, 650.0, 300.0, no_text).unwrap();
        // The line is inside item 6 (no text): item 7, starting in view, holds.
        assert_eq!((anchor.index, anchor.delta), (7, -50.0));
        let mut heights = [100.0; 10];
        heights[8] = 400.0;
        assert_eq!(restore(&anchor, &page(&heights), no_lines), Some(650.0));
    }

    #[test]
    fn a_picture_partly_above_grows_upwards() {
        let old = page(&[100.0; 10]);
        let anchor = capture(&old, 650.0, 300.0, no_text).unwrap();
        let mut heights = [100.0; 10];
        heights[6] = 300.0;
        // Item 7 (the first starting in view) stays where it was on screen.
        assert_eq!(restore(&anchor, &page(&heights), no_lines), Some(850.0));
    }

    #[test]
    fn the_anchor_item_resizing_keeps_its_top() {
        let old = page(&[100.0; 10]);
        let anchor = capture(&old, 650.0, 300.0, no_text).unwrap();
        let mut heights = [100.0; 10];
        heights[7] = 20.0;
        assert_eq!(restore(&anchor, &page(&heights), no_lines), Some(650.0));
        // One tall item filling the view keeps the line's distance from its
        // top, inside its new height.
        let anchor = capture(&old, 650.0, 30.0, no_text).unwrap();
        assert_eq!((anchor.index, anchor.delta), (6, 50.0));
        let mut heights = [100.0; 10];
        heights[6] = 40.0;
        assert_eq!(restore(&anchor, &page(&heights), no_lines), Some(640.0));
        heights[6] = 500.0;
        assert_eq!(restore(&anchor, &page(&heights), no_lines), Some(650.0));
    }

    #[test]
    fn a_text_line_holds_while_its_item_rewraps() {
        let old = page(&[100.0; 10]);
        // Item 6's shown lines are 20 px; the line at 650 is its third.
        let anchor = capture(&old, 655.0, 300.0, |index, local| (index == 6).then(|| (40, (local / 20.0).floor() * 20.0))).unwrap();
        assert_eq!((anchor.index, anchor.inner), (6, Some((40, 15.0))));
        // A formula above in the same item landed: that line is now 60 px down.
        let mut heights = [100.0; 10];
        heights[6] = 160.0;
        heights[1] = 150.0;
        let new = page(&heights);
        assert_eq!(restore(&anchor, &new, |index, offset| (index == 6 && offset == 40).then_some(100.0)), Some(765.0));
    }

    #[test]
    fn the_page_shrinking_at_the_end_stops_at_its_end() {
        let old = page(&[100.0; 10]);
        let reach = 400.0;
        // Scrolled to the end: 1000 - 400.
        let anchor = capture(&old, 600.0, reach, no_text).unwrap();
        let mut heights = [100.0; 10];
        heights[9] = 20.0;
        let new = page(&heights);
        let line = restore(&anchor, &new, no_lines).unwrap();
        assert_eq!(line, 600.0);
        assert_eq!(clamp_scroll(line, height(&new), reach), 520.0);
        assert_eq!(clamp_scroll(-5.0, height(&new), reach), 0.0);
    }

    #[test]
    fn items_added_or_removed_above_are_matched_by_what_they_stand_for() {
        let old = page(&[100.0; 10]);
        let anchor = capture(&old, 600.0, 400.0, no_text).unwrap();
        // A callout above opened: two items appear after item 1.
        let mut new = page(&[100.0; 12]);
        for (index, span) in new.iter_mut().enumerate() {
            span.key = match index {
                0 | 1 => (false, index * 10, 0),
                2 | 3 => (false, 10, index - 1),
                _ => (false, (index - 2) * 10, 0),
            };
        }
        assert_eq!(restore(&anchor, &new, no_lines), Some(800.0));
        // The anchor's own item folded away: the nearest before it holds.
        let gone: Vec<Span> = page(&[100.0; 10]).into_iter().filter(|span| span.key.1 != 60).collect();
        let gone: Vec<Span> = gone.iter().enumerate().map(|(index, span)| Span { y: index as f32 * 100.0, ..*span }).collect();
        assert_eq!(restore(&anchor, &gone, no_lines), Some(500.0));
    }

    #[test]
    fn an_empty_page_holds_nothing() {
        assert_eq!(capture(&[], 100.0, 400.0, no_text), None);
        let anchor = capture(&page(&[100.0; 3]), 100.0, 400.0, no_text).unwrap();
        assert_eq!(restore(&anchor, &[], no_lines), None);
    }
}
