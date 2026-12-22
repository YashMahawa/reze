//! Stable deck navigation. Keep heights across step changes, never a
//! hidden step's text, images, selection targets or queued render jobs.
use super::*;
use crate::page::ItemKind;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Tracks(HashMap<usize, Measure>);

struct Measure {
    source: SharedString,
    /// Width, size and scale bits, and everything else the steps were
    /// built from.
    key: (u32, u32, u32, u64),
    /// Every step laid out, ready to slide in without building anything.
    steps: Vec<Step>,
    tallest: f32,
}

struct Step {
    page: Page,
    layout: PageLayout,
    /// From the deck's heading to the rule above its controls.
    height: f32,
    /// Figures or pictures were still on their way, `landed` counted.
    waiting: bool,
    landed: u64,
}

fn measure(context: &mut BuildContext, deck: &smd_document::StepDeck, step: usize, width: f32, room: f32, presenting: bool, landed: u64, window: &mut Window) -> Step {
    context.waiting = false;
    let page = context.measure_step(deck, step);
    let mut layout = page.layout_with_room(width, room, window, &[], Vec::new());
    if presenting {
        layout.present(&page, window);
    }
    let height = layout.items.len().checked_sub(2).map_or(0.0, |rule| layout.items[rule].y - layout.items[0].y);
    // A sliding step is drawn on the shown card, without one of its own.
    layout.cards.retain(|card| !matches!(page.cards.get(card.0).map(|c| &c.kind), Some(crate::page::CardKind::StepDeck { .. })));
    Step { page, layout, height, waiting: context.waiting, landed }
}

/// The height every step of a deck is given: the tallest, never less than
/// what has been shown.
fn track_height(kept: f32, shown: f32, steps: impl Iterator<Item = f32>) -> f32 {
    steps.fold(kept.max(shown), f32::max)
}

impl Tracks {
    /// Give every deck the height of its tallest step, so Previous and Next
    /// never move. Whether a step is still waiting for a figure.
    pub(super) fn reserve(&mut self, page: &Page, layout: &mut PageLayout, context: &mut BuildContext, stamp: u64, room: f32, presenting: bool, window: &mut Window) -> bool {
        let mut previous = std::mem::take(&mut self.0);
        let mut starts = HashMap::new();
        let mut waiting = false;
        let landed = crate::render_cache::landed() + crate::youtube::landed();
        for (index, item) in page.items.iter().enumerate() {
            if let ItemKind::StepHead(head) = &item.kind {
                starts.insert(head.deck, (index, head));
            }
            let ItemKind::StepNav(nav) = &item.kind else { continue };
            let Some((first, head)) = starts.remove(&nav.deck) else { continue };
            let Some(rule) = index.checked_sub(1).filter(|&i| i > first) else { continue };
            let height = layout.items[rule].y - layout.items[first].y;
            let key = (layout.width.to_bits(), context.size.to_bits(), context.scale.to_bits(), stamp);
            let mut kept = previous.remove(&nav.deck).filter(|m| m.key == key && m.source == head.source);
            if let Some(kept) = &mut kept {
                // Only the steps whose figures have since landed.
                if kept.steps.iter().any(|step| step.waiting && step.landed != landed) {
                    if let Some(deck) = smd_document::parse_steps(&head.source) {
                        for (number, step) in kept.steps.iter_mut().enumerate() {
                            if step.waiting && step.landed != landed {
                                *step = measure(context, &deck, number, layout.width, room, presenting, landed, window);
                            }
                        }
                    }
                }
            }
            let mut measured = kept.unwrap_or_else(|| {
                let steps = smd_document::parse_steps(&head.source).map_or_else(Vec::new, |deck| {
                    (0..deck.steps.len()).map(|step| measure(context, &deck, step, layout.width, room, presenting, landed, window)).collect()
                });
                Measure { source: head.source.clone(), key, steps, tallest: 0.0 }
            });
            measured.tallest = track_height(measured.tallest, height, measured.steps.iter().map(|step| step.height));
            waiting |= measured.steps.iter().any(|step| step.waiting);
            reserve_before(layout, rule, measured.tallest - height);
            self.0.insert(nav.deck, measured);
        }
        // The hidden steps' figures, drawn before they are asked for.
        let jobs = context.take_jobs();
        if !jobs.is_empty() {
            crate::render_cache::submit(jobs);
        }
        waiting
    }
}

#[test]
fn a_deck_is_as_tall_as_its_tallest_step_and_never_shrinks() {
    assert_eq!(track_height(0.0, 100.0, [80.0, 300.0, 120.0].into_iter()), 300.0);
    assert_eq!(track_height(300.0, 100.0, [80.0].into_iter()), 300.0);
    assert_eq!(track_height(0.0, 400.0, [80.0].into_iter()), 400.0);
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

/// Pixel gestures follow the fingers. Only the adjacent slide is held,
/// for the duration of the drag and release glide.
pub(super) struct Swipe {
    pane: PaneKind,
    deck: usize,
    current: usize,
    count: usize,
    offset: f32,
    speed: f32,
    last: Instant,
    glide: Option<(Instant, usize)>,
    next: Option<(usize, Page, PageLayout)>,
    revision: u64,
}

fn rubber(distance: f32) -> f32 {
    0.28 * (1.0 - 1.0 / (1.0 + distance.abs() * 0.55 / 0.28)) * distance.signum()
}

fn target(current: usize, count: usize, offset: f32, speed: f32) -> usize {
    let direction = if speed.abs() >= 0.9 {
        if speed * offset <= 0.0 { 0.0 } else { speed.signum() }
    } else if offset.abs() >= 0.30 { offset.signum() } else { 0.0 };
    current.saturating_add_signed(direction as isize).min(count.saturating_sub(1))
}

fn sign() -> f32 {
    if crate::i18n::rtl() { -1.0 } else { 1.0 }
}

impl NoteView {
    pub(super) fn slide(&mut self, kind: PaneKind, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ScrollDelta::Pixels(delta) = event.delta else { return false };
        if event.touch_phase == TouchPhase::Started { self.deck_swipe = None; }
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let now = Instant::now();
        if self.deck_swipe.is_none() {
            if dx.abs() <= dy.abs() * 1.5 || !(kind == PaneKind::Reader || self.mode == Mode::Live) { return false; }
            let pane = self.pane(kind);
            if !crate::reading::centered() && pane.layout.width > f32::from(pane.viewport.size.width) { return false; }
            let at = self.page_point(kind, event.position);
            let Some((deck, current, count)) = pane.layout.deck_at(&pane.page, at) else { return false };
            self.deck_swipe = Some(Swipe {
                pane: kind, deck, current, count, offset: 0.0, speed: 0.0,
                last: now, glide: None, next: None, revision: self.revision,
            });
        }
        let Some(mut swipe) = self.deck_swipe.take() else { return false };
        if swipe.pane != kind || swipe.revision != self.revision { return false; }
        if swipe.glide.is_some() {
            self.deck_swipe = Some(swipe);
            return true;
        }
        let pane = self.pane(kind);
        let width = pane.layout.width.max(1.0);
        let step = -dx * sign() / width;
        let elapsed = now.duration_since(swipe.last).as_secs_f32().clamp(0.016, 0.12);
        if dx != 0.0 {
            swipe.speed = 0.5 * (swipe.speed + step / elapsed);
            swipe.offset = (swipe.offset + step).clamp(-1.0, 1.0);
            swipe.last = now;
        }
        let neighbor = swipe.current.saturating_add_signed(if swipe.offset > 0.0 { 1 } else { -1 }).min(swipe.count - 1);
        if neighbor == swipe.current {
            swipe.next = None;
        } else if swipe.next.as_ref().is_none_or(|(i, ..)| *i != neighbor) {
            let source = pane.page.items.iter().find_map(|item| match &item.kind {
                ItemKind::StepHead(head) if head.deck == swipe.deck => Some(&head.source),
                _ => None,
            });
            let Some(deck) = source.and_then(|s| smd_document::parse_steps(s)) else { return false };
            let owner = self.presenter_owner.as_ref().and_then(|owner| owner.upgrade());
            let note = owner.as_ref().map(|owner| owner.read(cx)).unwrap_or(self);
            let mut scratch = BuildContext::new(&self.palette, self.text_size(), window.scale_factor(), read::folder_of(note.path.as_deref()));
            scratch.zoom = self.zoom;
            if let Some(Container::Portable { note: smd_portable::Note::Portable { document, .. } }) = &note.container {
                scratch.assets = Some(&document.assets);
            }
            let page = scratch.measure_step(&deck, neighbor);
            let mut layout = page.layout(width, window);
            if owner.is_some() {
                layout.present(&page, window);
                // Its controls sit where the shown step's do.
                let rule = |l: &PageLayout| l.items.len().checked_sub(2).map(|i| l.items[i].y - l.items[0].y);
                if let (Some(shown), Some(next)) = (rule(&pane.layout), rule(&layout)) {
                    let room = layout.height + shown - next;
                    layout.fill(&page, room);
                }
            }
            // Keep the shorter neighbour's navigation below the clip.
            if let Some(track) = pane.tracks.0.get(&swipe.deck) {
                if let Some(rule) = layout.items.len().checked_sub(2) {
                    let height = layout.items[rule].y - layout.items[0].y;
                    reserve_before(&mut layout, rule, track.tallest - height);
                }
            }
            swipe.next = Some((neighbor, page, layout));
        }
        if event.touch_phase == TouchPhase::Ended { swipe.release(); }
        self.deck_swipe = Some(swipe);
        cx.notify();
        true
    }

    pub(super) fn settle_slide(&mut self, kind: PaneKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(swipe) = self.deck_swipe.as_ref().filter(|s| s.pane == kind) else { return };
        if self.revision != swipe.revision || self.shown_step(swipe.deck) != swipe.current {
            self.deck_swipe = None;
            return;
        }
        let swipe = self.deck_swipe.as_mut().unwrap();
        if swipe.glide.is_none() && swipe.last.elapsed() >= Duration::from_millis(140) { swipe.release(); }
        if let Some((start, to)) = swipe.glide {
            if !crate::theme::expressive() || start.elapsed() >= Duration::from_millis(220) {
                let deck = swipe.deck;
                self.deck_swipe = None;
                self.show_step(deck, to, cx);
                return;
            }
        }
        window.request_animation_frame();
    }
}

impl Swipe {
    fn release(&mut self) {
        let speed = if self.last.elapsed() > Duration::from_millis(200) { 0.0 } else { self.speed };
        self.glide = Some((Instant::now(), target(self.current, self.count, self.offset, speed)));
    }

    pub(super) fn paint(&self, kind: PaneKind, page: &Page, layout: &PageLayout, origin: Point<Pixels>, window: &mut Window, cx: &mut App, wide: &crate::page::WideLook) {
        if kind != self.pane { return; }
        let Some((first, card)) = page.items.iter().enumerate().find_map(|(i, item)| match &item.kind {
            ItemKind::StepHead(head) if head.deck == self.deck => Some((i, item.card?)),
            _ => None,
        }) else { return };
        let Some(last) = page.items.iter().position(|item| matches!(&item.kind, ItemKind::StepNav(nav) if nav.deck == self.deck)) else { return };
        if last <= first { return; }
        let top = layout.items[first].y;
        let height = layout.items[last - 1].y - top;
        let (_, left, _, width, _) = match layout.cards.iter().find(|r| r.0 == card) { Some(r) => *r, None => return };
        let width = width - 8.0;
        if width <= 0.0 || height <= 0.0 { return; }
        let start = if self.next.is_none() { rubber(self.offset) } else { self.offset };
        let position = self.glide.map_or(start, |(time, to)| {
            let end = to as f32 - self.current as f32;
            start + (end - start) * crate::motion::emphasized_decelerate((time.elapsed().as_secs_f32() / 0.22).min(1.0))
        });
        let x = origin.x + px(left + 4.0);
        let y = origin.y + px(top);
        let stage = Bounds::new(point(x, y), size(px(width), px(height)));
        window.paint_quad(gpui::fill(stage, page.cards[card].fill));
        let mut draw = |p: &Page, l: &PageLayout, shift: f32, dy: f32| {
            let from = shift.max(0.0);
            let room = width - shift.abs();
            if room <= 0.0 { return; }
            let bounds = Bounds::new(point(x + px(from), y), size(px(room), px(height)));
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                crate::page::paint(p, l, point(origin.x + px(shift), origin.y + px(dy)), bounds, window, cx, wide, |_| None);
            });
        };
        draw(page, layout, -position * width * sign(), 0.0);
        if let Some((index, p, l)) = &self.next {
            if let Some(head) = l.items.first() {
                draw(p, l, (*index as f32 - self.current as f32 - position) * width * sign(), top - head.y);
            }
        }
    }
}

#[test]
fn swipe_reversals_and_deck_edges() {
    assert_eq!(target(2, 4, 0.2, 1.0), 3);
    assert_eq!(target(2, 4, 0.4, -1.0), 2);
    assert_eq!(target(0, 4, -0.6, 0.0), 0);
    assert_eq!(target(3, 4, 0.7, 1.0), 3);
    assert!(rubber(1.0) < 0.28 && rubber(1.0) > rubber(0.25));
}
