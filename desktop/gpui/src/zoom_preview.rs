//! While the slider is held, rewrap a window of existing blocks. On
//! release the normal builder refreshes all geometry and raster detail.
use crate::page::{Item, ItemKind, Page, PageLayout};
use crate::richtext::{Paragraph, Piece};
use gpui::Window;

/// Extra laid out past each edge of the preview (settled page pixels).
const MARGIN: f32 = 80.0;

pub struct Preview {
    /// Local item zero maps to this item in the settled page.
    pub first_item: usize,
    pub page: Page,
    pub layout: PageLayout,
    pub scroll: f32,
    pub ratio: f32,
}

/// GTK magnifies one laid-out page: scale every metric by the same factor,
/// so the preview's lines are the settled page's.
fn resize(paragraph: &mut Paragraph, ratio: f32) {
    paragraph.empty_size *= ratio;
    paragraph.indent *= ratio;
    paragraph.first_indent *= ratio;
    paragraph.label *= ratio;
    for piece in &mut paragraph.pieces {
        match piece {
            Piece::Text { look, .. } => {
                look.size *= ratio;
                look.shift *= ratio;
                if let Some(chip) = &mut look.chip {
                    chip.pad *= ratio;
                    chip.scale *= ratio;
                }
            }
            Piece::Box { width, height, descent, .. } => {
                *width *= ratio;
                *height *= ratio;
                *descent *= ratio;
            }
            Piece::Hidden { .. } => {}
        }
    }
}

/// One item with every length `ratio` times as large.
pub(crate) fn scale_item(item: &mut Item, ratio: f32) {
    item.above *= ratio;
    item.below *= ratio;
    item.left *= ratio;
    item.right *= ratio;
    match &mut item.kind {
        ItemKind::Text(lines) => {
            for line in lines {
                resize(line, ratio);
            }
        }
        ItemKind::Table(table) => {
            table.scale *= ratio;
            for cell in table.rows.iter_mut().flatten() {
                resize(&mut cell.paragraph, ratio);
            }
        }
        ItemKind::Figure { natural, caption, .. } => {
            natural.0 *= ratio;
            natural.1 *= ratio;
            if let Some(tag) = caption {
                tag.size *= ratio;
            }
        }
        ItemKind::CodeHead(head) => head.em *= ratio,
        ItemKind::ChartControls(controls) => controls.em *= ratio,
        ItemKind::StepHead(head) => {
            head.font_size *= ratio;
            head.line *= ratio;
        }
        ItemKind::StepNav(nav) => {
            nav.font_size *= ratio;
            nav.em *= ratio;
        }
        ItemKind::Rule { .. } => {}
    }
}

fn section(source: &Page, range: std::ops::Range<usize>, ratio: f32) -> Page {
    let mut page = Page {
        items: source.items[range].to_vec(),
        zoom: source.k() * ratio,
        picture_room: source.picture_room * ratio,
        decks: source.decks.clone(),
        ..Page::default()
    };
    // A preview can start inside a child. Copy its ancestors first so the
    // deck background stays behind the child through the whole gesture.
    fn copy_card(source: &Page, cards: &mut Vec<crate::page::Card>,
                 map: &mut std::collections::HashMap<usize, usize>, index: usize) -> usize {
        if let Some(&local) = map.get(&index) {
            return local;
        }
        let mut card = source.cards[index].clone();
        card.parent = card.parent.filter(|&p| p < index)
            .map(|p| copy_card(source, cards, map, p));
        let local = cards.len();
        cards.push(card);
        map.insert(index, local);
        local
    }
    let mut map = std::collections::HashMap::new();
    for item in &mut page.items {
        item.card = item.card.map(|i| copy_card(source, &mut page.cards, &mut map, i));
        scale_item(item, ratio);
    }
    for card in &mut page.cards {
        if let crate::page::CardKind::Callout { icon_size, .. } = &mut card.kind {
            *icon_size *= ratio;
        }
    }
    // A deck that fills the pane grows no further.
    page.refit();
    page
}

impl Preview {
    pub fn build(
        source: &Page,
        old: &PageLayout,
        held: crate::zoom::Held,
        zoom: f32,
        centre: f32,
        height: f32,
        width: f32,
        room: f32,
        ratio: f32,
        window: &mut Window,
    ) -> Option<Self> {
        let index = held.item;
        let anchor = old.items.get(index)?;
        let y = held.place(anchor.y, anchor.height, zoom);
        // Lines don't rewrap, so what will show is known: the pane's height
        // at the new zoom around the held point, and a little over.
        let above = (centre + crate::note_view::TOP_PAD).max(0.0) / ratio;
        let below = (height + crate::note_view::TOP_PAD - centre).max(0.0) / ratio;
        let mut range = old.visible_items(y - above - MARGIN, y + below + MARGIN);
        range.start = range.start.min(index);
        range.end = range.end.max(index + 1).min(source.items.len());
        // A step deck's controls arrange the whole body before them: take
        // all of a deck or the layout would differ.
        for (at, item) in source.items.iter().enumerate().skip(range.start) {
            if let ItemKind::StepNav(nav) = &item.kind {
                let from = source.items[..at].iter()
                    .rposition(|item| matches!(&item.kind, ItemKind::StepHead(head) if head.deck == nav.deck))
                    .unwrap_or_else(|| at.saturating_sub(nav.slide_items + 1));
                if from < range.end {
                    range.start = range.start.min(from);
                    range.end = range.end.max(at + 1);
                }
            }
        }
        let first_item = range.start;
        let local = index.checked_sub(first_item)?;
        let page = section(source, range, ratio);
        // Wide formulas keep the margin room they had, magnified too.
        let mut layout = page.layout_with_room(width, room, window, &[], Vec::new());
        // Wide blocks keep their sideways offsets, magnified with the page.
        let count = layout.items.len();
        let shift = old.shift.iter()
            .filter_map(|(&index, &shift)| Some((index.checked_sub(first_item).filter(|local| *local < count)?, shift * ratio)))
            .collect();
        layout.shift = shift;
        let item = layout.items.get(local)?;
        let scroll = (held.place(item.y, item.height, zoom * ratio) - centre)
            .min((layout.height - height).max(0.0));
        // A slice further down may start above its own first item.
        let scroll = if first_item == 0 { scroll.max(0.0) } else { scroll };
        Some(Self {
            first_item,
            page,
            layout,
            scroll,
            ratio,
        })
    }
}

#[test]
fn a_drag_keeps_source_ranges_and_only_copies_visible_cards() {
    use crate::page::{Card, CardKind};
    let fill = gpui::rgb(0x222222).into();
    let mut page = Page::default();
    page.text = "test".repeat(30000);
    page.cards = vec![
        Card {
            kind: CardKind::Properties { fill, border: fill },
            fill,
            parent: None,
        };
        5
    ];
    let mut item = Item::new(
        ItemKind::Text(vec![Paragraph {
            empty_size: 16.0,
            first_indent: 36.0,
            ..Default::default()
        }]),
        50..60,
    );
    item.card = Some(4);
    page.items = vec![item; 100];
    let preview = section(&page, 22..25, 1.5);
    assert_eq!(preview.cards.len(), 1);
    assert_eq!(preview.items.len(), 3);
    assert_eq!(preview.items[0].card, Some(0));
    assert_eq!(preview.items[0].source, 50..60);
    assert!(preview.text.is_empty());
    let ItemKind::Text(lines) = &preview.items[0].kind else {
        panic!()
    };
    assert_eq!(lines[0].empty_size, 24.0);
    assert_eq!(lines[0].first_indent, 54.0);
    page.cards[4].parent = Some(2);
    let nested = section(&page, 22..25, 1.5);
    assert_eq!(nested.cards.len(), 2);
    assert_eq!(nested.items[0].card, Some(1));
    assert_eq!(nested.cards[1].parent, Some(0));
}

/// Where a page puts things across, line by line: the first line's start,
/// wrapped lines' start, box widths and each callout's icon.
#[cfg(test)]
fn horizontal(page: &Page) -> Vec<f32> {
    let mut out = Vec::new();
    for item in &page.items {
        let ItemKind::Text(lines) = &item.kind else { continue };
        for line in lines {
            out.extend([item.left + line.first_indent, item.left + line.indent]);
            out.extend(line.pieces.iter().filter_map(|piece| match piece {
                Piece::Box { width, .. } => Some(*width),
                _ => None,
            }));
        }
    }
    out.extend(page.cards.iter().filter_map(|card| match card.kind {
        crate::page::CardKind::Callout { icon_size, .. } => Some(icon_size),
        _ => None,
    }));
    out
}

#[test]
fn zoom_moves_callout_titles_and_maths_lines_one_way_only() {
    let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
    // Maths no other test typesets, so every build measures it alike.
    let note = "> [!note] A title\n> Body $z_{91}+q$ here\n\n- A point $w_{92}-r$ here\n- [ ] A task $v_{93}$\n";
    let build = |zoom: f32| {
        let mut cx = crate::read::Context::new(&palette, 18.0 * zoom, 2.0, None);
        cx.zoom = zoom;
        crate::read::build(note, &mut cx)
    };
    let base = build(1.0);
    let mut before: Option<Vec<f32>> = None;
    let mut ways: Vec<f32> = Vec::new();
    for step in 18..=40 {
        let zoom = step as f32 * 0.05;
        let settled = horizontal(&build(zoom));
        // What a pinch shows is where the page settles: no jump on release.
        let preview = horizontal(&section(&base, 0..base.items.len(), zoom));
        assert_eq!(preview.len(), settled.len());
        for (shown, built) in preview.iter().zip(&settled) {
            assert!((shown - built).abs() < 0.05, "{zoom}: {shown} != {built}");
        }
        if let Some(before) = &before {
            assert_eq!(before.len(), settled.len());
            ways.resize(settled.len(), 0.0);
            for ((old, new), way) in before.iter().zip(&settled).zip(&mut ways) {
                let moved = new - old;
                if moved.abs() > 0.001 {
                    assert!(*way * moved >= 0.0, "{zoom}: turned back from {old} to {new}");
                    *way = moved.signum();
                }
            }
        }
        before = Some(settled);
    }
}

/// Every distance a page is built from, in the order it is built.
#[cfg(test)]
fn metrics(page: &Page) -> Vec<f32> {
    let mut out = Vec::new();
    let line = |out: &mut Vec<f32>, line: &Paragraph| {
        out.extend([line.empty_size, line.indent, line.first_indent, line.label]);
        for piece in &line.pieces {
            match piece {
                Piece::Text { look, .. } => {
                    out.extend([look.size, look.shift]);
                    out.extend(look.chip.map(|chip| chip.pad));
                }
                Piece::Box { width, height, descent, .. } => out.extend([*width, *height, *descent]),
                Piece::Hidden { .. } => {}
            }
        }
    };
    for item in &page.items {
        out.extend([item.above, item.below, item.left, item.right]);
        match &item.kind {
            ItemKind::Text(lines) => lines.iter().for_each(|text| line(&mut out, text)),
            ItemKind::Table(table) => {
                out.push(table.scale);
                table.rows.iter().flatten().for_each(|cell| line(&mut out, &cell.paragraph));
            }
            ItemKind::CodeHead(head) => out.push(head.em),
            _ => {}
        }
    }
    for card in &page.cards {
        let (top, bottom) = crate::page::card_pads(&card.kind, page.k());
        out.extend([top, bottom]);
    }
    out
}

#[test]
fn every_metric_scales_with_the_zoom() {
    let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
    let note = "# Head\n\nA paragraph of words.\n\n- One\n  - Two\n- [ ] Task\n\n> [!note] Title\n> Body\n\n> Outer\n> > Inner\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n";
    for live in [false, true] {
        let build = |zoom: f32| {
            let mut cx = crate::read::Context::new(&palette, 18.0 * zoom, 2.0, None);
            cx.zoom = zoom;
            if live {
                crate::live::build(note, crate::live::Flavor::Live, 0..0, &mut cx)
            } else {
                crate::read::build(note, &mut cx)
            }
        };
        let base = build(1.0);
        for zoom in [1.0, 1.25, 1.72] {
            let settled = metrics(&build(zoom));
            let preview = metrics(&section(&base, 0..base.items.len(), zoom));
            let expected: Vec<f32> = metrics(&base).iter().map(|value| value * zoom).collect();
            assert_eq!(settled.len(), expected.len());
            assert_eq!(preview.len(), expected.len());
            for (at, ((built, shown), want)) in settled.iter().zip(&preview).zip(&expected).enumerate() {
                assert!((built - want).abs() < 0.01, "live {live}, {zoom}, #{at}: built {built}, want {want}");
                assert!((shown - want).abs() < 0.01, "live {live}, {zoom}, #{at}: shown {shown}, want {want}");
            }
        }
    }
}
