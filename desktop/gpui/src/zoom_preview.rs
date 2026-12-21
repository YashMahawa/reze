//! While the slider is held, rewrap a window of existing blocks. On
//! release the normal builder refreshes all geometry and raster detail.
use crate::page::{ItemKind, Page, PageLayout};
use crate::read::{bullet_marker_width, LIST_MARKER, LIST_STEP};
use crate::richtext::{BoxContent, Paragraph, Piece};
use gpui::Window;

pub struct Preview {
    /// Local item zero maps to this item in the settled page.
    pub first_item: usize,
    pub page: Page,
    pub layout: PageLayout,
    pub scroll: f32,
    pub ratio: f32,
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.001
}

/// A bullet's or task box's column, before and after: as wide as `read.rs`
/// builds it for the marker's text size.
fn task_column(paragraph: &Paragraph, ratio: f32) -> Option<(f32, f32)> {
    let column = |size: f32| (size * 1.78).max(LIST_MARKER);
    paragraph.pieces.iter().find_map(|piece| match piece {
        Piece::Box { width, height, content: BoxContent::Task { .. }, .. } if near(*width, column(*height)) => {
            Some((*width, column(*height * ratio)))
        }
        Piece::Box { width, height, content: BoxContent::Bullet(..), .. } if near(*width, bullet_marker_width(*height)) => {
            Some((*width, bullet_marker_width(*height * ratio)))
        }
        _ => None,
    })
}

/// Magnify what the settled layout magnifies, and nothing else: list
/// markers, nesting and the gap between pills are page constants.
fn resize(paragraph: &mut Paragraph, ratio: f32, task: Option<(f32, f32)>) {
    paragraph.empty_size *= ratio;
    paragraph.indent = match task {
        Some((old, new)) if near(paragraph.indent, old) => new,
        Some((old, new)) if near(paragraph.indent, paragraph.first_indent + old) => paragraph.first_indent + new,
        _ => paragraph.indent * ratio,
    };
    // Live's nesting steps in whole list levels; a callout title's room for
    // its icon scales with the text.
    if !near(paragraph.first_indent, (paragraph.first_indent / LIST_STEP).round() * LIST_STEP) {
        paragraph.first_indent *= ratio;
    }
    paragraph.label *= ratio;
    for piece in &mut paragraph.pieces {
        match piece {
            Piece::Text { look, .. } => {
                look.size *= ratio;
                look.shift *= ratio;
                if let Some(chip) = &mut look.chip {
                    chip.pad *= ratio;
                }
            }
            Piece::Box {
                width,
                height,
                descent,
                content,
                ..
            } => {
                *width = match content {
                    BoxContent::Empty if *height == 0.0 => *width,
                    BoxContent::Task { .. } => match task {
                        Some((old, new)) if near(*width, old) => new,
                        _ => *width * ratio,
                    },
                    _ => *width * ratio,
                };
                *height *= ratio;
                *descent *= ratio;
            }
            Piece::Hidden { .. } => {}
        }
    }
}

fn section(source: &Page, range: std::ops::Range<usize>, ratio: f32) -> Page {
    let mut page = Page {
        items: source.items[range].to_vec(),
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
        item.above *= ratio;
        item.below *= ratio;
        match &mut item.kind {
            ItemKind::Text(lines) => {
                let task = lines.first().and_then(|line| task_column(line, ratio));
                // The text stays on its list level while the box fits left of it.
                if let Some((old, new)) = task {
                    if !lines.first().is_some_and(crate::richtext::paragraph_rtl) {
                        let text = if item.left > 0.0 { item.left + old } else { LIST_STEP };
                        item.left = (text - new).max(0.0);
                    }
                }
                for line in lines {
                    resize(line, ratio, task);
                }
            }
            ItemKind::Table(table) => {
                for cell in table.rows.iter_mut().flatten() {
                    resize(&mut cell.paragraph, ratio, None);
                }
            }
            ItemKind::Figure { natural, .. } => {
                natural.0 *= ratio;
                natural.1 *= ratio;
            }
            ItemKind::CodeHead(head) => head.em *= ratio,
            _ => {}
        }
    }
    for card in &mut page.cards {
        if let crate::page::CardKind::Callout { icon_size, .. } = &mut card.kind {
            *icon_size = (*icon_size * ratio).clamp(12.0, 64.0);
        }
    }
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
        // Zooming out can shrink both the type and the number of wrapped
        // lines. Include an extra screen of context around the anchor.
        // Zoomed in, less of the page shows: shape no more than that.
        let extent = height.max(200.0) / if ratio > 1.0 { ratio } else { ratio * ratio };
        let range = old.visible_items(y - extent, y + extent);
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
    use crate::page::{Card, CardKind, Item};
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
        crate::page::CardKind::Callout { icon_size, .. } => Some(crate::page::callout_icon_offset(icon_size) + icon_size),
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
