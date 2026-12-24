//! Stable deck navigation. Keep the plan across step changes, never a
//! hidden step's text, images, selection targets or queued render jobs.
use super::*;
use crate::page::{DeckPlan, ItemKind, Room};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Tracks(HashMap<usize, Measure>);

struct Measure {
    source: SharedString,
    /// Width, size and scale bits, and everything else the steps were
    /// built from.
    key: (u32, u32, u32, u64),
    /// What the plan was made for: the same at every zoom.
    room: (u32, u32, u32, u32, u64),
    plan: DeckPlan,
    /// Every step laid out, ready to slide in without building anything.
    steps: Vec<Step>,
}

struct Step {
    page: Page,
    layout: PageLayout,
    /// Figures or pictures were still on their way, `landed` counted.
    waiting: bool,
    landed: u64,
}

fn build(context: &mut BuildContext, deck: &reze_document::StepDeck, step: usize, landed: u64) -> Step {
    context.waiting = false;
    let page = context.measure_step(deck, step);
    Step { page, layout: PageLayout::default(), waiting: context.waiting, landed }
}

impl Step {
    fn arrange(&mut self, plan: DeckPlan, width: f32, window: &mut Window) {
        self.page.decks.insert(0, plan);
        self.page.refit();
        self.layout = self.page.layout(width, window);
        // A sliding step is drawn on the shown card, without one of its own.
        let page = &self.page;
        self.layout.cards.retain(|card| !matches!(page.cards.get(card.0).map(|c| &c.kind), Some(crate::page::CardKind::StepDeck { .. })));
    }
}

impl Tracks {
    /// Choose each deck's arrangement from all of its steps, and lay them
    /// out in it, before the page is. Whether a step still waits for a
    /// figure.
    pub(super) fn plan(&mut self, page: &mut Page, width: f32, context: &mut BuildContext, stamp: u64, room: Room, window: &mut Window) -> bool {
        let mut previous = std::mem::take(&mut self.0);
        let mut waiting = false;
        let landed = crate::render_cache::landed() + crate::youtube::landed();
        let heads: Vec<(usize, SharedString)> = page.items.iter().filter_map(|item| match &item.kind {
            ItemKind::StepHead(head) => Some((head.deck, head.source.clone())),
            _ => None,
        }).collect();
        page.decks.clear();
        for (number, source) in heads {
            let key = (width.to_bits(), context.size.to_bits(), context.scale.to_bits(), stamp);
            let zoom = context.zoom.max(0.01);
            // In whole pixels at 100 %, so rounding never makes a new plan.
            let own = ((room.column).round() as u32, (context.size / zoom * 20.0).round() as u32, room.pane.0 as u32, room.pane.1 as u32, stamp);
            let kept = previous.remove(&number).filter(|kept| kept.source == source);
            let (mut steps, mut plan, fresh) = match kept {
                Some(kept) if kept.key == key => (kept.steps, Some(kept.plan).filter(|_| kept.room == own), false),
                Some(kept) => (Vec::new(), Some(kept.plan).filter(|_| kept.room == own && !kept.steps.iter().any(|step| step.waiting)), true),
                None => (Vec::new(), None, true),
            };
            let stale = |step: &Step| step.waiting && step.landed != landed;
            if fresh || steps.iter().any(stale) {
                if let Some(deck) = reze_document::parse_steps(&source) {
                    if fresh {
                        steps = (0..deck.steps.len()).map(|step| build(context, &deck, step, landed)).collect();
                    } else {
                        // Only the steps whose figures have since landed.
                        for (step, held) in steps.iter_mut().enumerate().filter(|(_, step)| stale(step)) {
                            *held = build(context, &deck, step, landed);
                        }
                        plan = None;
                    }
                }
            }
            if steps.is_empty() { continue; }
            let new = plan.unwrap_or_else(|| {
                let pages: Vec<&Page> = steps.iter().map(|step| &step.page).collect();
                crate::page::plan_deck(&pages, room, window)
            });
            for step in &mut steps {
                if step.layout.items.is_empty() || step.page.decks.get(&0) != Some(&new) {
                    step.arrange(new, width, window);
                }
            }
            waiting |= steps.iter().any(|step| step.waiting);
            page.decks.insert(number, new);
            self.0.insert(number, Measure { source, key, room: own, plan: new, steps });
        }
        page.refit();
        // The hidden steps' figures, drawn before they are asked for.
        let jobs = context.take_jobs();
        if !jobs.is_empty() {
            crate::render_cache::submit(jobs);
        }
        waiting
    }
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

impl Slide {
    pub(super) fn paint(&self, tracks: &Tracks, kind: PaneKind, page: &Page, layout: &PageLayout, origin: Point<Pixels>, window: &mut Window, cx: &mut App, wide: &crate::page::WideLook) {
        if kind != self.pane { return; }
        let Some(measured) = tracks.0.get(&self.deck) else { return };
        let Some(stage) = layout.stages.get(&self.deck) else { return };
        let Some(card) = page.items.iter().find_map(|item| match &item.kind {
            ItemKind::StepNav(nav) if nav.deck == self.deck => item.card,
            _ => None,
        }) else { return };
        // The step alone, inside the card's outline.
        let width = stage.width - 2.0;
        if width <= 0.0 || stage.bottom <= stage.top { return; }
        let bounds = Bounds::new(point(origin.x + px(stage.x + 1.0), origin.y + px(stage.top)), size(px(width), px(stage.bottom - stage.top + 1.0)));
        window.paint_quad(gpui::fill(bounds, page.cards[card].fill));
        let first = self.position.floor().max(0.0) as usize;
        for number in [first, first + 1] {
            let shift = (number as f32 - self.position) * width * sign();
            if shift.abs() >= width { continue; }
            let Some(step) = measured.steps.get(number) else { continue };
            // Measured pages hold their deck as number 0.
            let Some(own) = step.layout.stages.get(&0) else { continue };
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                crate::page::paint(&step.page, &step.layout, point(origin.x + px(shift), origin.y + px(stage.top - own.top)), bounds, window, cx, wide, &(), |_| None);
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
