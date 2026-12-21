//! A presented slide can put media alongside the prose. Keep items in
//! document order so selection and image links still refer to the source.
use super::*;

fn beside(width: f32, aspect: f32, chars: usize) -> bool {
    width >= 600.0 && chars > 0 && aspect < 2.0 && (aspect < 1.45 || chars >= 220)
}

impl PageLayout {
    pub fn present(&mut self, page: &Page, window: &mut Window) {
        let Some((nav, spec)) = page.items.iter().enumerate().find_map(|(i, item)| match &item.kind {
            ItemKind::StepNav(spec) => Some((i, spec)),
            _ => None,
        }) else { return };
        let end = nav - 1; // separator before the navigation row
        let start = end - spec.body_items;
        let body = &page.items[start..end];
        let card = page.items[nav].card;
        // A child card owns its own padding and bounds. Keep complex
        // slides in the normal single column rather than splitting a card.
        if body.iter().any(|it| it.card != card || it.scrolls) { return; }
        let mut media = Vec::new();
        let mut prose = Vec::new();
        let mut chars = 0;
        let mut aspect = 0.0_f32;
        for (i, item) in body.iter().enumerate() {
            match &item.kind {
                ItemKind::Figure { view: Some(_), natural: (w, h), .. } => {
                    media.push(start + i);
                    aspect = aspect.max(w / h.max(1.0));
                }
                ItemKind::Text(_) => {
                    chars += page.text.get(item.source.clone()).map_or(0, |s| s.chars().count());
                    prose.push(start + i);
                }
                _ => return,
            }
        }
        if media.is_empty() || prose.is_empty() { return; }
        let left = body[0].left;
        let room = self.width - left - body[0].right;
        let columns = beside(room, aspect, chars);
        if !columns && media.iter().copied().eq(start..start + media.len()) { return; }
        let top = self.items[start].y;
        let previous_bottom = self.items[end - 1].y + self.items[end - 1].height;
        let gap = 24.0;
        let media_width = if columns { (room - gap) * 0.58 } else { room };
        let text_width = if columns { room - gap - media_width } else { room };
        let text_x = if columns { left + media_width + gap } else { left };
        let mut stack = |indices: &[usize], x: f32, width: f32, mut y: f32| {
            let first = y;
            let mut below = 0.0_f32;
            for &i in indices {
                let item = &page.items[i];
                if y > first { y += below.max(item.above); }
                let (placed, height) = place(item, width, window);
                self.items[i] = PlacedItem { x, y, width, height, placed };
                y += height + if item.underline.is_some() { 10.0 } else { 0.0 };
                below = item.below;
            }
            y
        };
        let pictures = stack(&media, left, media_width, top);
        let text = stack(&prose, text_x, text_width, if columns { top } else { pictures + gap });
        let bottom = pictures.max(text);
        if columns {
            for (group, height) in [(media, pictures), (prose, text)] {
                for i in group { self.items[i].y += (bottom - height) / 2.0; }
            }
        }
        let change = bottom - previous_bottom;
        for it in &mut self.items[end..] { it.y += change; }
        for (index, _, y, _, height) in &mut self.cards {
            if Some(*index) == card { *height += change; }
            else if *y >= previous_bottom { *y += change; }
        }
        self.height += change;
        self.slide = true;
    }

    pub(super) fn item_at_point(&self, at: Point<f32>) -> Option<usize> {
        if !self.slide { return self.item_at(at.y); }
        self.nearest_slide_item(at)
    }

    pub(super) fn nearest_slide_item(&self, at: Point<f32>) -> Option<usize> {
        self.items.iter().enumerate().min_by_key(|(_, item)| {
            let dx = (item.x - at.x).max(at.x - item.x - item.width).max(0.0);
            let dy = (item.y - at.y).max(at.y - item.y - item.height).max(0.0);
            (dx * dx + dy * dy).to_bits()
        }).map(|(i, _)| i)
    }
}

#[test]
fn slides_respond_to_media_shape_and_caption_length() {
    assert!(beside(800.0, 1.0, 30));
    assert!(!beside(800.0, 1.6, 30));
    assert!(beside(800.0, 1.6, 220));
    assert!(!beside(800.0, 2.0, 300));
    assert!(!beside(450.0, 1.0, 300));
    assert!(!beside(800.0, 1.0, 0));
}

#[test]
fn slide_hit_testing_distinguishes_columns_on_the_same_row() {
    let mut layout = PageLayout { slide: true, ..Default::default() };
    for x in [520.0, 0.0] {
        layout.items.push(PlacedItem { x, y: 10.0, width: 500.0, height: 100.0, placed: Placed::Rule });
    }
    assert_eq!(layout.item_at_point(point(80.0, 50.0)), Some(1));
    assert_eq!(layout.item_at_point(point(800.0, 50.0)), Some(0));
    assert_eq!(layout.visible_items(20.0, 30.0), 0..2);
}
