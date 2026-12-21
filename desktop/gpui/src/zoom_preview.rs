//! While the slider is held, rewrap a window of existing blocks. On
//! release the normal builder refreshes all geometry and raster detail.
use crate::page::{ItemKind, Page, PageLayout};
use crate::richtext::{Paragraph, Piece};
use gpui::Window;

pub struct Preview {
    /// Local item zero maps to this item in the settled page.
    pub first_item: usize,
    pub page: Page,
    pub layout: PageLayout,
    pub scroll: f32,
    pub ratio: f32,
}

fn resize(paragraph: &mut Paragraph, ratio: f32) {
    paragraph.empty_size *= ratio;
    paragraph.indent *= ratio;
    // first_indent reserves fixed-width callout artwork.
    for piece in &mut paragraph.pieces {
        match piece {
            Piece::Text { look, .. } => {
                look.size *= ratio;
                look.shift *= ratio;
            }
            Piece::Box {
                width,
                height,
                descent,
                ..
            } => {
                *width *= ratio;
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
                for line in lines {
                    resize(line, ratio);
                }
            }
            ItemKind::Table(table) => {
                for cell in table.rows.iter_mut().flatten() {
                    resize(&mut cell.paragraph, ratio);
                }
            }
            ItemKind::Figure { natural, .. } => {
                natural.0 *= ratio;
                natural.1 *= ratio;
            }
            _ => {}
        }
    }
    page
}

impl Preview {
    pub fn build(
        source: &Page,
        old: &PageLayout,
        scroll: f32,
        centre: f32,
        height: f32,
        width: f32,
        room: f32,
        ratio: f32,
        window: &mut Window,
    ) -> Option<Self> {
        let y = scroll + centre;
        let index = old.item_at(y)?;
        let anchor = &old.items[index];
        // Zooming out can shrink both the type and the number of wrapped
        // lines. Include an extra screen of context around the anchor.
        let extent = height.max(200.0) / ratio.min(1.0).powi(2);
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
        let scroll = if scroll == 0.0 {
            0.0
        } else {
            (anchor.reflow_y(item, y) - centre)
                .clamp(0.0, (layout.height - height).max(0.0))
        };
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
            first_indent: crate::page::CALLOUT_TITLE_INSET,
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
    assert_eq!(lines[0].first_indent, crate::page::CALLOUT_TITLE_INSET);
    page.cards[4].parent = Some(2);
    let nested = section(&page, 22..25, 1.5);
    assert_eq!(nested.cards.len(), 2);
    assert_eq!(nested.items[0].card, Some(1));
    assert_eq!(nested.cards[1].parent, Some(0));
}
