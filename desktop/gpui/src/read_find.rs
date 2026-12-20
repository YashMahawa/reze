//! Find in Read, as GTK's find bar on the reader view (`linux-gtk/src/
//! find.rs`: `select_match` with `active_projection` off): Read is
//! searched in the text it shows, not in the note's Markdown, so the count
//! is what the reader sees and every match is painted where it shows.
//! Matches are found when the search or Read's page changes, never while
//! painting; painting only washes the matches in sight.

use std::ops::Range;

use gpui::{point, px, size, Bounds, Pixels, Point, Window};

use crate::page::{ItemKind, Page, PageLayout, Placed};
use crate::palette::Palette;
use crate::richtext::{BoxContent, Paragraph, Piece};

/// Read's matches: byte ranges of its page's text, in order, and the one
/// shown.
#[derive(Default, Clone)]
pub struct ReadFind {
    pub ranges: Vec<Range<usize>>,
    pub current: Option<usize>,
}

impl ReadFind {
    pub fn current_range(&self) -> Option<Range<usize>> {
        self.current.and_then(|index| self.ranges.get(index).cloned())
    }
}

/// Every match of `regex` in Read's shown text, empty ones left out; a
/// match in a formula's TeX finds the whole formula, once.
pub fn matches(page: &Page, regex: &regex::Regex) -> Vec<Range<usize>> {
    let found = regex.find_iter(&page.text).filter(|found| !found.is_empty()).map(|found| found.range()).take(10_000).collect();
    widen(found, &whole_ranges(page))
}

/// The shown text that is drawn as one picture: display formulas and
/// pictures (figures), and inline formulas (boxes), in order.
fn whole_ranges(page: &Page) -> Vec<Range<usize>> {
    fn boxes(paragraph: &Paragraph, whole: &mut Vec<Range<usize>>) {
        for piece in &paragraph.pieces {
            // Bullets and task boxes are list markers, not formulas.
            if let Piece::Box { source, content: BoxContent::Image(_) | BoxContent::Empty, .. } = piece {
                whole.push(source.clone());
            }
        }
    }
    let mut whole = Vec::new();
    for item in &page.items {
        match &item.kind {
            ItemKind::Figure { .. } => whole.push(item.source.clone()),
            ItemKind::Text(paragraphs) => paragraphs.iter().for_each(|paragraph| boxes(paragraph, &mut whole)),
            ItemKind::Table(table) => table.rows.iter().flatten().for_each(|cell| boxes(&cell.paragraph, &mut whole)),
            _ => {}
        }
    }
    whole.retain(|range| !range.is_empty());
    whole.sort_by_key(|range| range.start);
    whole
}

/// `found` (in order) with every match touching one of `whole` (in order,
/// not overlapping) grown to all of it, and matches that then overlap
/// made one: GTK finds a formula by its TeX and marks the whole formula,
/// one match however often the words come in it.
pub fn widen(found: Vec<Range<usize>>, whole: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for mut range in found {
        let first = whole.partition_point(|piece| piece.end <= range.start);
        for piece in &whole[first..] {
            if piece.start >= range.end {
                break;
            }
            range = range.start.min(piece.start)..range.end.max(piece.end);
        }
        match out.last_mut() {
            Some(last) if last.end > range.start => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// The first match starting at or after `from`, wrapping to the first
/// (GTK's `Movement::Update`).
pub fn first_from(ranges: &[Range<usize>], from: usize) -> Option<usize> {
    if ranges.is_empty() {
        return None;
    }
    Some(ranges.partition_point(|range| range.start < from) % ranges.len())
}

/// The next (or previous) match after `current`, wrapping at either end.
pub fn step(count: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match current {
        Some(index) if forward => (index + 1) % count,
        Some(index) => (index + count - 1) % count,
        None => 0,
    })
}

/// The shown text the page holds from page y `top` to `bottom`: the span
/// of the sources of the items there.
pub fn shown_span(page: &Page, layout: &PageLayout, top: f32, bottom: f32) -> Option<Range<usize>> {
    let mut span: Option<Range<usize>> = None;
    for index in layout.visible_items(top, bottom) {
        let Some(item) = page.items.get(index) else { break };
        let source = item.source.clone();
        span = Some(match span {
            Some(old) => old.start.min(source.start)..old.end.max(source.end),
            None => source,
        });
    }
    span
}

/// Where `range` shows on the page: its top and bottom.
pub fn match_extent(page: &Page, layout: &PageLayout, range: Range<usize>) -> Option<(f32, f32)> {
    let rects = layout.range_rects(page, range.clone());
    if !rects.is_empty() {
        let top = rects.iter().map(|rect| rect.1).fold(f32::INFINITY, f32::min);
        let bottom = rects.iter().map(|rect| rect.1 + rect.3).fold(f32::NEG_INFINITY, f32::max);
        return Some((top, bottom));
    }
    // Nothing drawn for it (a picture's label): the item holding it.
    let index = page.items.iter().rposition(|item| item.source.start <= range.start)?;
    let placed = layout.items.get(index)?;
    Some((placed.y, placed.y + placed.height))
}

/// The scroll that brings a match from `top` to `bottom` into a view
/// `view` tall now scrolled to `scroll`: none while it is in sight, else
/// the match a little below the top (GTK's `ReaderView::jump`, 14 %).
pub fn reveal_scroll(scroll: f32, view: f32, top: f32, bottom: f32) -> Option<f32> {
    if top >= scroll && bottom <= scroll + view {
        return None;
    }
    Some((top - view * 0.14).max(0.0))
}

/// Wash the matches in sight under Read's text, the shown one stronger,
/// as the editor's.
pub fn paint(find: &ReadFind, page: &Page, layout: &PageLayout, origin: Point<Pixels>, bounds: Bounds<Pixels>, palette: &Palette, window: &mut Window) {
    if find.ranges.is_empty() {
        return;
    }
    let top = f32::from(bounds.top() - origin.y);
    let bottom = f32::from(bounds.bottom() - origin.y);
    let Some(span) = shown_span(page, layout, top, bottom) else { return };
    // Matches are in order and do not overlap: start at the first that
    // reaches the span.
    let first = find.ranges.partition_point(|range| range.end < span.start);
    for (index, range) in find.ranges.iter().enumerate().skip(first) {
        if range.start > span.end {
            break;
        }
        let color = if Some(index) == find.current { Palette::alpha(palette.primary, 0.42) } else { palette.find };
        for (x, y, w, h) in layout.range_rects(page, range.clone()) {
            window.paint_quad(gpui::fill(Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h))), color).corner_radii(px(3.0)));
        }
    }
}

/// The table cell holding shown-text `offset`: (x, y, width, height) on
/// the page.
pub fn cell_rect(page: &Page, layout: &PageLayout, offset: usize) -> Option<(f32, f32, f32, f32)> {
    let index = page.items.iter().position(|item| matches!(item.kind, ItemKind::Table(_)) && item.source.contains(&offset))?;
    let placed = layout.items.get(index)?;
    let Placed::Table { columns, rows } = &placed.placed else { return None };
    rows.iter().find_map(|(top, height, cells)| {
        let column = cells.iter().position(|cell| cell.source.contains(&offset))?;
        let (left, width) = *columns.get(column)?;
        Some((placed.x + left, placed.y + top, width, *height))
    })
}

/// Over Read's page: the cell holding the shown match marked, as GTK's
/// `.cell-match` (an accent ring, a light accent wash).
pub fn paint_over(find: &ReadFind, page: &Page, layout: &PageLayout, origin: Point<Pixels>, palette: &Palette, window: &mut Window) {
    let Some(range) = find.current_range() else { return };
    if let Some((x, y, w, h)) = cell_rect(page, layout, range.start) {
        let cell = Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h)));
        window.paint_quad(gpui::fill(cell, Palette::alpha(palette.primary, 0.1)).border_widths(px(2.0)).border_color(palette.primary));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str) -> Page {
        Page { text: text.to_owned(), ..Default::default() }
    }

    #[test]
    fn read_is_searched_in_its_shown_text() {
        // Read shows "Bold move", not the Markdown's "**Bold** move".
        let shown = page("Bold move\nanother bold one\n");
        let regex = crate::find::find_regex("bold", crate::find::Options::default()).unwrap();
        assert_eq!(matches(&shown, &regex), [0..4, 18..22]);
        let exact = crate::find::find_regex("bold", crate::find::Options { case: true, ..Default::default() }).unwrap();
        assert_eq!(matches(&shown, &exact), [18..22]);
        let empty = crate::find::find_regex("x*", crate::find::Options { regex: true, ..Default::default() }).unwrap();
        assert!(matches(&shown, &empty).is_empty());
    }

    #[test]
    fn a_formula_is_found_whole_and_once() {
        // "Area x^2 + y^2 here" with "x^2 + y^2" (5..14) drawn as a formula.
        let whole = [5..14, 30..40];
        assert_eq!(widen(vec![0..4, 5..6, 11..12, 20..22], &whole), [0..4, 5..14, 20..22]);
        // A match running into a formula takes all of it.
        assert_eq!(widen(vec![3..7], &whole), [3..14]);
        assert_eq!(widen(vec![28..31, 35..36], &whole), [28..40]);
        assert_eq!(widen(vec![14..16, 29..30], &whole), [14..16, 29..30]);
        assert!(widen(Vec::new(), &whole).is_empty());
    }

    #[test]
    fn read_matches_start_in_sight_and_wrap() {
        let ranges = [2..4, 10..12, 20..22];
        assert_eq!(first_from(&ranges, 0), Some(0));
        assert_eq!(first_from(&ranges, 10), Some(1));
        assert_eq!(first_from(&ranges, 11), Some(2));
        assert_eq!(first_from(&ranges, 30), Some(0));
        assert_eq!(first_from(&[], 3), None);
        assert_eq!(step(3, Some(2), true), Some(0));
        assert_eq!(step(3, Some(0), false), Some(2));
        assert_eq!(step(3, None, false), Some(0));
        assert_eq!(step(0, Some(1), true), None);
    }

    #[test]
    fn the_shown_match_marks_its_table_cell() {
        use crate::page::{Item, PlacedItem, Table};
        use crate::richtext::Layout;
        // "a\tbb\nccc\tdd\n" laid out as a two by two table.
        let mut shown = page("a\tbb\nccc\tdd\n");
        let table = Table { rows: Vec::new(), border: gpui::black(), header_fill: gpui::black(), markdown: "".into() };
        shown.items.push(Item::new(ItemKind::Table(table), 0..shown.text.len()));
        let cell = |source: Range<usize>| Layout { lines: Vec::new(), width: 0.0, height: 0.0, source };
        let rows = vec![(0.0, 30.0, vec![cell(0..1), cell(2..4)]), (30.0, 40.0, vec![cell(5..8), cell(9..11)])];
        let placed = PlacedItem { x: 10.0, y: 100.0, width: 300.0, height: 70.0, placed: Placed::Table { columns: vec![(0.0, 50.0), (50.0, 80.0)], rows } };
        let layout = PageLayout { items: vec![placed], ..Default::default() };
        assert_eq!(cell_rect(&shown, &layout, 2), Some((60.0, 100.0, 80.0, 30.0)));
        assert_eq!(cell_rect(&shown, &layout, 6), Some((10.0, 130.0, 50.0, 40.0)));
        // A tab between cells is in none of them.
        assert_eq!(cell_rect(&shown, &layout, 1), None);
    }

    #[test]
    fn a_match_in_sight_does_not_scroll() {
        assert_eq!(reveal_scroll(100.0, 500.0, 150.0, 170.0), None);
        // Below or above the view: a little under the top.
        assert_eq!(reveal_scroll(100.0, 500.0, 900.0, 920.0), Some(830.0));
        assert_eq!(reveal_scroll(400.0, 500.0, 100.0, 120.0), Some(30.0));
        assert_eq!(reveal_scroll(400.0, 500.0, 20.0, 40.0), Some(0.0));
    }
}
