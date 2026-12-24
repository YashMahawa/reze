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

fn measure(context: &mut BuildContext, deck: &reze_document::StepDeck, step: usize, width: f32, room: f32, presenting: Option<bool>, landed: u64, tallest: f32, window: &mut Window) -> Step {
    context.waiting = false;
    let mut page = context.measure_step(deck, step);
    page.picture_room = tallest;
    let mut layout = page.layout_with_room(width, room, window, &[], Vec::new());
    if let Some(wide) = presenting {
        layout.present(&page, wide, window);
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
    pub(super) fn reserve(&mut self, page: &Page, layout: &mut PageLayout, context: &mut BuildContext, stamp: u64, room: f32, presenting: Option<bool>, window: &mut Window) -> bool {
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
                    if let Some(deck) = reze_document::parse_steps(&head.source) {
                        for (number, step) in kept.steps.iter_mut().enumerate() {
                            if step.waiting && step.landed != landed {
                                *step = measure(context, &deck, number, layout.width, room, presenting, landed, page.picture_room, window);
                            }
                        }
                    }
                }
            }
            let mut measured = kept.unwrap_or_else(|| {
                let steps = reze_document::parse_steps(&head.source).map_or_else(Vec::new, |deck| {
                    (0..deck.steps.len()).map(|step| measure(context, &deck, step, layout.width, room, presenting, landed, page.picture_room, window)).collect()
                });
                Measure { source: head.source.clone(), key, steps, tallest: 0.0 }
            });
            measured.tallest = track_height(measured.tallest, height, measured.steps.iter().map(|step| step.height));
            waiting |= measured.steps.iter().any(|step| step.waiting);
            reserve_before(layout, rule, measured.tallest - height);
            layout.pad = (measured.tallest - height).max(0.0);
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

pub(crate) fn hold_heights(page: &Page, layout: &mut PageLayout, old: &PageLayout, first: usize, ratio: f32) {
    let mut head = HashMap::new();
    for (index, item) in page.items.iter().enumerate() {
        if let ItemKind::StepHead(spec) = &item.kind {
            head.insert(spec.deck, index);
        }
        let ItemKind::StepNav(nav) = &item.kind else { continue };
        let Some(start) = head.remove(&nav.deck) else { continue };
        let Some(rule) = index.checked_sub(1).filter(|&rule| rule > start) else { continue };
        let (Some(top), Some(bottom)) = (old.items.get(first + start), old.items.get(first + rule)) else { continue };
        let shown = layout.items[rule].y - layout.items[start].y;
        reserve_before(layout, rule, (bottom.y - top.y) * ratio - shown);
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

/// The steps on their way past: after Previous, Next or a key (the page
/// already holds the new step, the laid out ones slide over it until it
/// arrives), or under the fingers.
pub(super) struct Slide {
    pane: PaneKind,
    deck: usize,
    revision: u64,
    /// In steps: 1.5 is half way from the second to the third.
    position: f32,
    velocity: f32,
    target: usize,
    /// The last frame, or the fingers' last movement.
    last: Option<Instant>,
    drag: Option<Drag>,
}

struct Drag {
    current: usize,
    count: usize,
    offset: f32,
    speed: f32,
    /// The platform says when a gesture ends (it has sent `Started`).
    lifts: bool,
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

/// Where a glide to `to` starts from: a far jump passes only its
/// neighbour, as Android's pager.
fn approach(position: f32, to: usize) -> f32 {
    let to = to as f32;
    if (position - to).abs() > 2.0 { to + (position - to).signum() } else { position }
}

/// One frame of the glide: the new position and speed, and whether it has
/// arrived. It stops at its step: a fast flick (macOS accelerates swipes)
/// would otherwise run past it, show the one after and come back.
fn advance(position: f32, velocity: f32, to: usize, dt: f32) -> (f32, f32, bool) {
    let was = position - to as f32;
    let (away, velocity) = crate::motion::pager_spring(was, velocity, dt);
    if was * away < 0.0 {
        return (to as f32, 0.0, true);
    }
    (to as f32 + away, velocity, away.abs() < 0.002 && velocity.abs() < 0.05)
}

fn sign() -> f32 {
    if crate::i18n::rtl() { -1.0 } else { 1.0 }
}

impl NoteView {
    /// The pane whose decks buttons and keys turn.
    pub(super) fn deck_pane(&self) -> PaneKind {
        if self.visible_mode() == Mode::Live { PaneKind::Editor } else { PaneKind::Reader }
    }

    /// Show step `to` of `deck`, sliding there from wherever it is now.
    pub(super) fn turn(&mut self, deck: usize, to: usize, cx: &mut Context<Self>) {
        let from = self.shown_step(deck);
        std::rc::Rc::make_mut(&mut self.steps).insert(deck, to);
        let pane = self.deck_pane();
        // In Live only a click gives a card the keys.
        if pane == PaneKind::Reader {
            self.active_deck = Some(deck);
        }
        let ready = crate::theme::expressive() && self.pane(pane).tracks.0.contains_key(&deck);
        let moving = self.deck_slide.take().filter(|s| s.deck == deck && s.pane == pane && s.revision == self.revision);
        if ready {
            self.deck_slide = match moving {
                Some(mut slide) => {
                    slide.drag = None;
                    slide.position = approach(slide.position, to);
                    slide.target = to;
                    Some(slide)
                }
                None => (from != to).then(|| Slide {
                    pane, deck, revision: self.revision,
                    position: approach(from as f32, to), velocity: 0.0, target: to,
                    last: None, drag: None,
                }),
            };
        }
        cx.notify();
    }

    pub(super) fn slide(&mut self, kind: PaneKind, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        let ScrollDelta::Pixels(delta) = event.delta else { return false };
        if event.touch_phase == TouchPhase::Started {
            self.page_swipe = None;
            self.scroll_lifts = true;
            if self.deck_slide.as_ref().is_some_and(|s| s.drag.is_some()) {
                self.deck_slide = None;
            }
        }
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let now = Instant::now();
        if !self.deck_slide.as_ref().is_some_and(|s| s.drag.is_some()) {
            // One gesture, one axis: once it has scrolled the page, a sideways
            // wobble must not catch a deck under the fingers.
            if same_swipe(self.page_swipe, now) || dx.abs() <= dy.abs() * 1.5 || !(kind == PaneKind::Reader || self.mode == Mode::Live) {
                if dy != 0.0 {
                    self.page_swipe = Some(now);
                }
                return false;
            }
            // What is left of a swipe that already turned: macOS sends its
            // momentum on well after the slide has settled.
            if event.touch_phase != TouchPhase::Started && same_swipe(self.swipe_spent, now) {
                self.swipe_spent = Some(now);
                return true;
            }
            let pane = self.pane(kind);
            if !crate::reading::centered() && pane.layout.width > f32::from(pane.viewport.size.width) { return false; }
            let at = self.page_point(kind, event.position);
            let Some((deck, current, count)) = pane.layout.deck_at(&pane.page, at) else { return false };
            // A gliding deck is caught where it is.
            let position = self.deck_slide.as_ref().filter(|s| s.pane == kind && s.deck == deck).map_or(current as f32, |s| s.position);
            self.deck_slide = Some(Slide {
                pane: kind, deck, revision: self.revision,
                position, velocity: 0.0, target: current, last: Some(now),
                drag: Some(Drag { current, count, offset: (position - current as f32).clamp(-1.0, 1.0), speed: 0.0, lifts: self.scroll_lifts }),
            });
        }
        let Some(mut slide) = self.deck_slide.take() else { return false };
        if slide.pane != kind || slide.revision != self.revision { return false; }
        let width = self.pane(kind).layout.width.max(1.0);
        let step = -dx * sign() / width;
        let elapsed = slide.last.map_or(0.016, |last| now.duration_since(last).as_secs_f32()).clamp(0.016, 0.12);
        if let Some(drag) = &mut slide.drag {
            if dx != 0.0 {
                drag.speed = 0.5 * (drag.speed + step / elapsed);
                drag.offset = (drag.offset + step).clamp(-1.0, 1.0);
                slide.last = Some(now);
            }
            let end = (drag.offset > 0.0 && drag.current + 1 >= drag.count) || (drag.offset < 0.0 && drag.current == 0);
            slide.position = drag.current as f32 + if end { rubber(drag.offset) } else { drag.offset };
        }
        if event.touch_phase == TouchPhase::Ended {
            self.swipe_spent = Some(now);
            self.release(slide, cx);
        } else {
            self.deck_slide = Some(slide);
        }
        cx.notify();
        true
    }

    /// The fingers lifted: on to the next step, or back.
    fn release(&mut self, mut slide: Slide, cx: &mut Context<Self>) {
        let Some(drag) = slide.drag.take() else { return };
        let still = slide.last.is_none_or(|last| last.elapsed() > Duration::from_millis(200));
        let speed = if still { 0.0 } else { drag.speed };
        let to = target(drag.current, drag.count, drag.offset, speed);
        std::rc::Rc::make_mut(&mut self.steps).insert(slide.deck, to);
        if slide.pane == PaneKind::Reader {
            self.active_deck = Some(slide.deck);
        }
        // Never carried away from where it is going (a flick past the end).
        slide.velocity = if (to as f32 - slide.position) * speed < 0.0 { 0.0 } else { speed };
        slide.target = to;
        slide.last = None;
        if crate::theme::expressive() {
            self.deck_slide = Some(slide);
        }
        cx.notify();
    }

    /// Move the slide on by a frame, before `kind` paints. Frames stop once
    /// it has arrived.
    pub(super) fn settle_slide(&mut self, kind: PaneKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut slide) = self.deck_slide.take() else { return };
        if slide.pane != kind {
            self.deck_slide = Some(slide);
            return;
        }
        if slide.revision != self.revision { return; }
        if let Some(lifts) = slide.drag.as_ref().map(|drag| drag.lifts) {
            // Where the lift is reported (Linux), fingers may rest mid-swipe;
            // the long wait only catches a lift that never came.
            let patience = Duration::from_millis(if lifts && cfg!(target_os = "linux") { 3000 } else { 140 });
            if slide.last.is_some_and(|last| last.elapsed() >= patience) {
                // The rest of this stream must not turn a second step.
                self.swipe_spent = Some(Instant::now());
                self.release(slide, cx);
            } else {
                self.deck_slide = Some(slide);
            }
        } else {
            if !crate::theme::expressive() || self.shown_step(slide.deck) != slide.target { return; }
            let now = Instant::now();
            // The first frame, which also lays the new step out, does not
            // count against the movement.
            let dt = slide.last.map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(1.0 / 30.0));
            slide.last = Some(now);
            let (position, velocity, arrived) = advance(slide.position, slide.velocity, slide.target, dt);
            if arrived { return; }
            slide.position = position;
            slide.velocity = velocity;
            self.deck_slide = Some(slide);
        }
        window.request_animation_frame();
    }
}

/// The top of a deck's sliding items and of the rule under them.
fn stage(page: &Page, layout: &PageLayout, deck: usize) -> Option<(usize, f32, f32)> {
    let (index, nav) = page.items.iter().enumerate().find_map(|(i, item)| match &item.kind {
        ItemKind::StepNav(nav) if nav.deck == deck => Some((i, nav)),
        _ => None,
    })?;
    let rule = index.checked_sub(1).filter(|&rule| rule < layout.items.len())?;
    let start = rule.checked_sub(nav.slide_items)?;
    let top = layout.items[start..rule].iter().map(|item| item.y).fold(f32::MAX, f32::min);
    (top < f32::MAX).then(|| (index, top, layout.items[rule].y))
}

impl Slide {
    pub(super) fn paint(&self, tracks: &Tracks, kind: PaneKind, page: &Page, layout: &PageLayout, origin: Point<Pixels>, window: &mut Window, cx: &mut App, wide: &crate::page::WideLook) {
        if kind != self.pane { return; }
        let Some(measured) = tracks.0.get(&self.deck) else { return };
        let Some((index, top, bottom)) = stage(page, layout, self.deck) else { return };
        let Some(card) = page.items[index].card else { return };
        let Some(&(_, left, _, width, _)) = layout.cards.iter().find(|r| r.0 == card) else { return };
        let width = width - 2.0;
        if width <= 0.0 || bottom <= top { return; }
        let bounds = Bounds::new(point(origin.x + px(left + 1.0), origin.y + px(top - layout.centred)), size(px(width), px(bottom - top + layout.centred)));
        window.paint_quad(gpui::fill(bounds, page.cards[card].fill));
        let first = self.position.floor().max(0.0) as usize;
        for number in [first, first + 1] {
            let shift = (number as f32 - self.position) * width * sign();
            if shift.abs() >= width { continue; }
            let Some(step) = measured.steps.get(number) else { continue };
            // Measured pages hold their deck as number 0.
            let Some((_, from, rule)) = stage(&step.page, &step.layout, 0) else { continue };
            // A centred (presented) step sits in the middle of the same room
            // wherever its own content starts.
            let above = top - layout.centred;
            let drop = if layout.centred > 0.0 { ((bottom - above - (rule - from)) / 2.0).max(0.0) } else { 0.0 };
            let top = above + drop;
            // Only the step itself: a shorter one's own controls lie above
            // the deck's, and would ride across the card with it.
            let shown = Bounds::new(point(bounds.origin.x, origin.y + px(top)), size(bounds.size.width, px((rule - from).min(bottom - top))));
            window.with_content_mask(Some(gpui::ContentMask { bounds: shown }), |window| {
                crate::page::paint(&step.page, &step.layout, point(origin.x + px(shift), origin.y + px(top - from)), shown, window, cx, wide, &(), |_| None);
            });
        }
    }
}

/// Whether a scroll event at `now` still belongs to the stream last heard at
/// `last`: fingers or momentum, its events follow closely on each other.
pub(super) fn same_swipe(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(180))
}

#[test]
fn one_stream_of_scrolling_is_one_swipe() {
    let start = Instant::now();
    assert!(!same_swipe(None, start));
    assert!(same_swipe(Some(start), start + Duration::from_millis(16)));
    assert!(!same_swipe(Some(start), start + Duration::from_millis(400)));
}

#[test]
fn swipe_reversals_and_deck_edges() {
    assert_eq!(target(2, 4, 0.2, 1.0), 3);
    assert_eq!(target(2, 4, 0.4, -1.0), 2);
    assert_eq!(target(0, 4, -0.6, 0.0), 0);
    assert_eq!(target(3, 4, 0.7, 1.0), 3);
    assert!(rubber(1.0) < 0.28 && rubber(1.0) > rubber(0.25));
}

#[test]
fn a_new_target_keeps_the_movement_and_a_far_one_starts_beside_it() {
    let (position, velocity, arrived) = advance(0.0, 0.0, 1, 0.05);
    assert!(position > 0.0 && position < 1.0 && velocity > 0.0 && !arrived);
    let (on, _, _) = advance(position, velocity, 2, 0.008);
    assert!(on > position);
    assert_eq!(approach(position, 2), position);
    assert_eq!(approach(0.0, 7), 6.0);
    assert_eq!(approach(9.0, 1), 2.0);
    assert!(advance(0.999_5, 0.01, 1, 0.008).2);
    let (position, velocity, arrived) = advance(0.7, 30.0, 1, 0.033);
    assert_eq!((position, velocity, arrived), (1.0, 0.0, true));
}
