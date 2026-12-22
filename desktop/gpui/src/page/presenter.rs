//! A presented slide can put media alongside the prose. Keep items in
//! document order so selection and image links still refer to the source.
use super::*;

fn beside(width: f32, aspect: f32, chars: usize) -> bool {
    width >= 600.0 && chars > 0 && aspect < 2.0 && (aspect < 1.45 || chars >= 220)
}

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
    pub fn fill(&mut self, page: &Page, room: f32) {
        let Some(nav) = page.items.iter().position(|item| matches!(item.kind, ItemKind::StepNav(_))) else { return };
        let Some(rule) = nav.checked_sub(1).filter(|&rule| rule < self.items.len()) else { return };
        let stretch = filler(self.stretch, self.height, room);
        let change = stretch - self.stretch;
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

    pub fn present(&mut self, page: &Page, window: &mut Window) {
        let Some((nav, spec)) = page.items.iter().enumerate().find_map(|(i, item)| match &item.kind {
            ItemKind::StepNav(spec) => Some((i, spec)),
            _ => None,
        }) else { return };
        self.arrange_step(page, nav, spec, true, window);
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
        let columns = if presenting { beside(room / k, aspect, chars) } else { beside_inline(room / k, aspect, chars) };
        if !columns && (!presenting || media.iter().copied().eq(start..start + media.len())) { return; }
        // Presented beside its picture, the step's number and label head the
        // text's column (Android's wide presenter).
        let head = if presenting && columns { start.saturating_sub(spec.slide_items.saturating_sub(spec.body_items)) } else { start };
        prose.splice(0..0, head..start);
        // Whatever the items' places now (an inline card may already be
        // side by side).
        let top = self.items[head..end].iter().map(|item| item.y).fold(f32::MAX, f32::min);
        let previous_bottom = self.items[head..end].iter().map(|item| item.y + item.height).fold(0.0, f32::max);
        let gap = k * if presenting { 24.0 } else { 28.0 };
        let beside_width = if presenting {
            (room - gap) * 0.58
        } else {
            // As wide as the picture shows at the card's picture height.
            (step_picture_height(spec.em) * aspect + 24.0 * k).clamp(room * 0.22, room * 0.5)
        };
        let media_width = if columns { beside_width } else { room };
        let text_width = if columns { room - gap - media_width } else { room };
        let text_x = if columns { left + media_width + gap } else { left };
        let mut stack = |indices: &[usize], x: f32, width: f32, mut y: f32| {
            let first = y;
            let mut below = 0.0_f32;
            for &i in indices {
                let item = &page.items[i];
                if y > first { y += below.max(item.above); }
                let (placed, height) = place(item, width, k, window);
                self.items[i] = PlacedItem { x, y, width, height, placed };
                y += height + if item.underline.is_some() { 10.0 * k } else { 0.0 };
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
        self.items.iter().enumerate().filter_map(|(i, item)| {
            // Only what shows of a scrolling step can be pointed at.
            let (mut top, mut bottom) = (item.y, item.y + item.height);
            if let Some(window) = self.scroller_of(i) {
                top = top.max(window.top);
                bottom = bottom.min(window.top + window.height);
                if bottom <= top {
                    return None;
                }
            }
            let dx = (item.x - at.x).max(at.x - item.x - item.width).max(0.0);
            let dy = (top - at.y).max(at.y - bottom).max(0.0);
            Some((i, (dx * dx + dy * dy).to_bits()))
        }).min_by_key(|&(_, distance)| distance).map(|(i, _)| i)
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
