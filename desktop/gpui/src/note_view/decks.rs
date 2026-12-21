//! Stable deck navigation. Keep heights across step changes, never a
//! hidden step's text, images, selection targets or queued render jobs.
use super::*;
use crate::page::ItemKind;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Tracks(HashMap<usize, Measure>);

struct Measure {
    source: SharedString,
    geometry: (u32, u32, u32),
    tallest: f32,
}

impl Tracks {
    pub(super) fn reserve(&mut self, page: &Page, layout: &mut PageLayout, context: &mut BuildContext, window: &mut Window) {
        let mut previous = std::mem::take(&mut self.0);
        let mut starts = HashMap::new();
        for (index, item) in page.items.iter().enumerate() {
            if let ItemKind::StepHead(head) = &item.kind {
                starts.insert(head.deck, (index, head));
            }
            let ItemKind::StepNav(nav) = &item.kind else { continue };
            let Some((first, head)) = starts.remove(&nav.deck) else { continue };
            let Some(rule) = index.checked_sub(1).filter(|&i| i > first) else { continue };
            let height = layout.items[rule].y - layout.items[first].y;
            let geometry = (layout.width.to_bits(), context.size.to_bits(), context.scale.to_bits());
            let mut measure = previous.remove(&nav.deck)
                .filter(|m| m.geometry == geometry && m.source == head.source)
                .unwrap_or_else(|| {
                    let mut tallest = height;
                    if let Some(deck) = smd_document::parse_steps(&head.source) {
                        for step in 0..deck.steps.len() {
                            if step == nav.current { continue; }
                            let hidden = context.measure_step(&deck, step);
                            let measured = hidden.layout(layout.width, window);
                            if let Some(bottom) = measured.items.len().checked_sub(2) {
                                tallest = tallest.max(measured.items[bottom].y - measured.items[0].y);
                            }
                        }
                    }
                    Measure { source: head.source.clone(), geometry, tallest }
                });
            // A picture with previously unknown dimensions can grow the track.
            measure.tallest = measure.tallest.max(height);
            reserve_before(layout, rule, measure.tallest - height);
            self.0.insert(nav.deck, measure);
        }
    }
}

fn reserve_before(layout: &mut PageLayout, index: usize, extra: f32) {
    if extra <= 0.0 { return; }
    let cut = layout.items[index].y;
    for item in &mut layout.items[index..] { item.y += extra; }
    for (_, _, y, _, h) in &mut layout.cards {
        if *y >= cut { *y += extra; }
        else if *y + *h > cut { *h += extra; }
    }
    layout.height += extra;
}

/// Shrink oversized slides in a few bounded passes. Never oscillate
/// between sizes as a figure or formula arrives.
pub(super) fn fit(current: f32, height: f32, available: f32) -> f32 {
    if available < 120.0 || height <= available + 1.0 || current <= 0.55 { return current; }
    (current * (available / height).sqrt()).min(current - 0.05).max(0.55)
}

#[test]
fn fit_is_bounded_and_settles_without_growing() {
    assert_eq!(fit(1.45, 500.0, 600.0), 1.45);
    let smaller = fit(1.45, 900.0, 600.0);
    assert!(smaller < 1.45 && smaller > 0.55);
    assert_eq!(fit(smaller, 550.0, 600.0), smaller);
    assert_eq!(fit(1.0, 5000.0, 150.0), 0.55);
}
