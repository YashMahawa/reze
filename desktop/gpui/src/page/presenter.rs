//! A presented slide can put media alongside the prose. Keep items in
//! document order so selection and image links still refer to the source.
use super::*;

fn beside_inline(width: f32, aspect: f32, chars: usize) -> bool {
    width >= INLINE_BESIDE && aspect < 1.45 && chars >= 40
}

#[test]
fn inline_cards_take_tall_pictures_beside_their_text_when_wide() {
    assert!(beside_inline(900.0, 1.0, 40));
    assert!(!beside_inline(800.0, 1.0, 40));
    assert!(!beside_inline(900.0, 1.5, 40));
    assert!(!beside_inline(900.0, 1.0, 39));
}

/// The new filler for a slide `height` tall (including `old` filler) in a
/// stage `room` tall.
fn filler(old: f32, height: f32, room: f32) -> f32 {
    (old + room - height).max(0.0)
}

#[test]
fn filler_fills_the_stage_and_follows_resizes() {
    assert_eq!(filler(0.0, 400.0, 700.0), 300.0);
    assert_eq!(filler(300.0, 700.0, 700.0), 300.0);
    assert_eq!(filler(300.0, 700.0, 600.0), 200.0);
    assert_eq!(filler(300.0, 700.0, 300.0), 0.0);
    assert_eq!(filler(0.0, 900.0, 700.0), 0.0);
}

impl PageLayout {
    /// Grow or shrink the gap above a presented deck's controls, so the card
    /// fills `room` and Previous/Next stay put from step to step.
    pub fn fill(&mut self, page: &Page, room: f32, centre: bool) {
        let Some(nav) = page.items.iter().position(|item| matches!(item.kind, ItemKind::StepNav(_))) else { return };
        let Some(rule) = nav.checked_sub(1).filter(|&rule| rule < self.items.len()) else { return };
        let stretch = filler(self.stretch, self.height, room);
        let change = stretch - self.stretch;
        if centre {
            self.centre(page, nav, (stretch + self.pad) / 2.0);
        }
        if change.abs() < 0.01 { return; }
        let cut = self.items[rule].y;
        for item in &mut self.items[rule..] { item.y += change; }
        for (_, _, y, _, height) in &mut self.cards {
            if *y >= cut { *y += change; }
            else if *y + *height > cut { *height += change; }
        }
        self.height += change;
        self.stretch = stretch;
    }

    /// Move the step's own items (not the deck's title) to `lift` below
    /// their place, as Android centres a short slide.
    fn centre(&mut self, page: &Page, nav: usize, lift: f32) {
        let change = lift - self.centred;
        let Some(ItemKind::StepNav(spec)) = page.items.get(nav).map(|item| &item.kind) else { return };
        let Some(rule) = nav.checked_sub(1) else { return };
        let Some(start) = rule.checked_sub(spec.slide_items) else { return };
        if change.abs() < 0.01 { return; }
        let top = self.items[start..rule].iter().map(|item| item.y).fold(f32::MAX, f32::min);
        for item in &mut self.items[start..rule] { item.y += change; }
        for (index, _, y, ..) in &mut self.cards {
            if Some(*index) != page.items[nav].card && *y >= top - CARD_PAD * page.k() { *y += change; }
        }
        self.centred = lift;
    }

    /// Arrange a presented step: side by side on a `wide` screen.
    pub fn present(&mut self, page: &Page, wide: bool, window: &mut Window) {
        let Some((nav, spec)) = page.items.iter().enumerate().find_map(|(i, item)| match &item.kind {
            ItemKind::StepNav(spec) => Some((i, spec)),
            _ => None,
        }) else { return };
        if wide {
            self.arrange_step(page, nav, spec, true, window);
        }
        self.slide = true;
    }

    /// Put a step's picture beside its text: the presenter's rule when
    /// `presenting`, else GTK's inline card (a wide card, a tall or square
    /// picture and something to say).
    pub(super) fn arrange_step(&mut self, page: &Page, nav: usize, spec: &StepNav, presenting: bool, window: &mut Window) {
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
                    // A zoom preview carries no text: its source length stands in.
                    chars += page.text.get(item.source.clone()).map_or(item.source.len(), |s| s.chars().count());
                    prose.push(start + i);
                }
                _ => return,
            }
        }
        if media.is_empty() || prose.is_empty() { return; }
        let left = body[0].left;
        let room = self.width - left - body[0].right;
        let k = page.k();
        // Presented, a wide screen puts any picture beside the words.
        if !presenting && !beside_inline(room / k, aspect, chars) { return; }
        // Presented beside its picture, the step's number and label head the
        // text's column (Android's wide presenter).
        let head = if presenting { start.saturating_sub(spec.slide_items.saturating_sub(spec.body_items)) } else { start };
        prose.splice(0..0, head..start);
        // Whatever the items' places now (an inline card may already be
        // side by side).
        let top = self.items[head..end].iter().map(|item| item.y).fold(f32::MAX, f32::min);
        let previous_bottom = self.items[head..end].iter().map(|item| item.y + item.height).fold(0.0, f32::max);
        let gap = k * if presenting { 24.0 } else { 28.0 };
        let beside_width = if presenting {
            (room - gap) * 1.15 / 2.15
        } else {
            // As wide as the picture shows at the card's picture height.
            (step_picture_height(spec.em) * aspect + 24.0 * k).clamp(room * 0.22, room * 0.5)
        };
        let media_width = beside_width;
        let text_width = room - gap - media_width;
        let text_x = left + media_width + gap;
        let mut stack = |indices: &[usize], x: f32, width: f32, mut y: f32| {
            let first = y;
            let mut below = 0.0_f32;
            for &i in indices {
                let item = &page.items[i];
                if y > first { y += below.max(item.above); }
                let (placed, height) = place(item, width, k, page.room_for(item), window);
                self.items[i] = PlacedItem { x, y, width, height, placed };
                y += height + if item.underline.is_some() { 10.0 * k } else { 0.0 };
                below = item.below;
            }
            y
        };
        let pictures = stack(&media, left, media_width, top);
        let text = stack(&prose, text_x, text_width, top);
        let bottom = pictures.max(text);
        for (group, height) in [(media, pictures), (prose, text)] {
            for i in group { self.items[i].y += (bottom - height) / 2.0; }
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
fn slide_hit_testing_distinguishes_columns_on_the_same_row() {
    let mut layout = PageLayout { slide: true, ..Default::default() };
    for x in [520.0, 0.0] {
        layout.items.push(PlacedItem { x, y: 10.0, width: 500.0, height: 100.0, placed: Placed::Rule });
    }
    assert_eq!(layout.item_at_point(point(80.0, 50.0)), Some(1));
    assert_eq!(layout.item_at_point(point(800.0, 50.0)), Some(0));
    assert_eq!(layout.visible_items(20.0, 30.0), 0..2);
}
