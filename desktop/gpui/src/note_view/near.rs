//! Only what is near the screen is made ready: a long note opens by shaping
//! the screen and about a screen each way (`Page::layout_near`), the rest
//! standing at estimated heights until it is scrolled to or an idle moment
//! fills it in. Pictures, formulas and diagrams far from the screen are not
//! drawn until they come near (`page::Item::jobs`). The view holds still
//! throughout: the first item in view keeps its place on screen.

use std::time::{Duration, Instant};

use gpui::{Context, Window};

use super::{NoteView, Pane, PaneKind, TOP_PAD};
use crate::page::{Page, Placed};

/// Idle filling: how long after the last need, and how much at a time.
const FILL_DELAY: Duration = Duration::from_millis(250);
const FILL_TICK: Duration = Duration::from_millis(16);
const FILL_SLICE: Duration = Duration::from_millis(4);
/// The scroll rests once it has not moved for this long.
const HOLD: Duration = Duration::from_millis(200);

/// A scroll that waits for its item to be shaped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reveal {
    Caret,
    Match,
    Line(usize),
}

/// The item holding `offset`, as `PageLayout::caret` finds it.
pub(super) fn item_of(page: &Page, offset: usize) -> Option<usize> {
    page.items.iter().rposition(|item| item.source.start <= offset).or((!page.items.is_empty()).then_some(0))
}

impl Pane {
    /// Whether the item holding `offset` still waits to be shaped.
    pub(super) fn unshaped_at(&self, offset: usize) -> bool {
        self.layout.unshaped > 0
            && item_of(&self.page, offset).and_then(|index| self.layout.items.get(index)).is_some_and(|item| matches!(item.placed, Placed::Pending))
    }

    /// Whether the scroll, and the glide's target, are at the page's end:
    /// they stay there as it grows or shrinks (a jump to the end, whose
    /// pictures are only drawn on arrival).
    pub(super) fn at_end(&self) -> (bool, bool) {
        let end = self.max_scroll() - 0.5;
        let there = |at: f32| end > 0.0 && at >= end;
        (there(self.scroll), self.scroll_target.is_some_and(there))
    }

    pub(super) fn keep_at_end(&mut self, (scroll, target): (bool, bool)) {
        let end = self.max_scroll();
        if scroll {
            self.scroll = end;
        }
        if target {
            self.scroll_target = Some(end);
        }
    }

    /// Shape what `want` asks for (`Page::layout_near`) and arrange the page
    /// again, what is at the top of the view staying where it is.
    fn shape_where(&mut self, want: &dyn Fn(usize, f32, f32) -> bool, window: &mut Window) {
        let Some(last) = self.layout.items.len().checked_sub(1) else { return };
        let anchor = |line: f32| {
            let index = self.layout.items.partition_point(|item| item.y < line).min(last);
            (index, self.layout.items[index].y)
        };
        let view = anchor(self.scroll);
        let target = self.scroll_target.map(anchor);
        let ended = self.at_end();
        let carried = self.carried.filter(|(_, scroll, _)| (self.scroll - scroll).abs() < 1.0);
        let reuse: Vec<_> = (0..=last).map(|index| Some((index, 0))).collect();
        let (width, room) = (self.layout.width, self.layout.room);
        let shift = std::mem::take(&mut self.layout.shift);
        let old = std::mem::take(&mut self.layout.items);
        self.layout = self.page.layout_near(width, room, window, &reuse, old, Some(want));
        self.layout.shift = shift;
        let moved = |(index, was): (usize, f32)| self.layout.items.get(index).map_or(0.0, |item| item.y - was);
        if self.scroll > 0.0 {
            let by = moved(view);
            self.scroll = (self.scroll + by).max(0.0);
            if let Some((offset, _, revision)) = carried {
                self.carried = Some((offset, self.scroll, revision));
            }
        }
        if let (Some(to), Some(anchor)) = (self.scroll_target, target) {
            if to > 0.0 {
                self.scroll_target = Some((to + moved(anchor)).max(0.0));
            }
        }
        self.keep_at_end(ended);
    }

    /// Whether drawings landed since the last build can wait: the scroll is
    /// moving and nothing on or just past the screen was built without one.
    pub(super) fn holds_drawings(&self, height: f32) -> bool {
        self.moved.is_some_and(|at| at.elapsed() < HOLD)
            && self.layout.items.len() == self.page.items.len()
            && !self.page.items[self.layout.visible_items(self.scroll - height * 0.25 - TOP_PAD, self.scroll + height * 1.25)].iter().any(|item| item.awaits)
    }

    /// Shape anything unshaped on or near a screen `height` tall.
    pub(super) fn shape_near(&mut self, height: f32, window: &mut Window) {
        // Heights change as items are shaped, so the screen may then reach
        // items it did not: a few rounds settle it.
        for _ in 0..4 {
            if self.layout.unshaped == 0 {
                return;
            }
            let near = self.layout.visible_items(self.scroll - height * 0.5, self.scroll + height * 1.5);
            if !self.layout.items[near].iter().any(|item| matches!(item.placed, Placed::Pending)) {
                return;
            }
            let (top, bottom) = (self.scroll - height - TOP_PAD, self.scroll + height * 2.0);
            self.shape_where(&|_, y, tall| y + tall >= top && y <= bottom, window);
        }
    }

    /// Ask for the drawing that items near a screen `height` tall wait for;
    /// whether there was any.
    fn submit_near(&mut self, height: f32) -> bool {
        // While scrolling, further ahead the faster it goes, so what is
        // coming is drawn before it shows.
        let lead = ((self.scroll - self.near_at) * 10.0).clamp(-height * 3.0, height * 3.0);
        if self.scroll != self.near_at {
            self.moved = Some(Instant::now());
        }
        self.near_at = self.scroll;
        let near = self.layout.visible_items(self.scroll - height - TOP_PAD + lead.min(0.0), self.scroll + height * 2.0 + lead.max(0.0));
        let mut jobs = Vec::new();
        for item in self.page.items.get_mut(near).unwrap_or_default() {
            jobs.append(&mut item.jobs);
        }
        let any = !jobs.is_empty();
        if any {
            crate::render_cache::submit(jobs);
        }
        any
    }
}

impl NoteView {
    /// Before `kind` paints, its scroll settled: shape and draw what the
    /// screen (`height` tall) has come near.
    pub(super) fn make_near(&mut self, kind: PaneKind, height: f32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reveal) = self.reveal_later.filter(|reveal| (*reveal == Reveal::Match) == (kind == PaneKind::Reader)) {
            self.reveal_later = None;
            let offset = match reveal {
                Reveal::Caret => Some(self.caret()),
                Reveal::Line(offset) => Some(offset),
                Reveal::Match => self.find.as_ref().and_then(|state| state.read.current_range()).map(|range| range.start),
            };
            let pane = self.pane_mut(kind);
            if let Some(index) = offset.and_then(|offset| item_of(&pane.page, offset)) {
                pane.shape_where(&|at, _, _| at == index, window);
                match reveal {
                    Reveal::Caret => self.reveal_caret(),
                    Reveal::Match => self.reveal_read_match(),
                    Reveal::Line(offset) => {
                        let y = pane.layout.caret(&pane.page, offset).1;
                        pane.scroll_target = Some((y - 12.0).max(0.0));
                    }
                }
                window.request_animation_frame();
            }
        }
        let pane = self.pane_mut(kind);
        pane.shape_near(height, window);
        // Shorter than estimated near the end: the scroll stays on the page.
        pane.scroll = pane.scroll.min(pane.max_scroll());
        let asked = pane.submit_near(height);
        let waiting = pane.built.as_ref().and_then(|key| Some(key.pictures? + key.web));
        let unshaped = pane.layout.unshaped > 0;
        if let Some(seen) = waiting.filter(|_| asked) {
            self.watch_pictures(seen, cx);
        }
        if unshaped {
            self.fill_when_idle(window, cx);
        }
        let held = kind == PaneKind::Reader
            && self.reader.built.as_ref().and_then(|key| key.pictures).is_some_and(|seen| seen != crate::render_cache::landed());
        if held && self._held.is_none() {
            self._held = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOLD).await;
                let _ = this.update(cx, |view, cx| {
                    view._held = None;
                    cx.notify();
                });
            }));
        }
    }

    /// Shape the rest a slice at a time, then stop. Nothing on screen
    /// changes, so only the end (the scrollbar) is drawn.
    fn fill_when_idle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._fill.is_some() {
            return;
        }
        self._fill = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(FILL_DELAY).await;
            loop {
                let more = this.update_in(cx, |view, window, cx| {
                    let more = view.fill_slice(window);
                    if !more {
                        view._fill = None;
                        cx.notify();
                    }
                    more
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(FILL_TICK).await;
            }
        }));
    }

    /// One slice of idle shaping; whether any is left.
    fn fill_slice(&mut self, window: &mut Window) -> bool {
        // A scroll in flight keeps the frames to itself.
        if self.editor.scroll_target.is_some() || self.reader.scroll_target.is_some() || self.preview_zoom.is_some() {
            return true;
        }
        let started = Instant::now();
        let mut more = false;
        for pane in [&mut self.editor, &mut self.reader] {
            if pane.layout.unshaped > 0 {
                if started.elapsed() < FILL_SLICE {
                    pane.shape_where(&|_, _, _| started.elapsed() < FILL_SLICE, window);
                }
                more |= pane.layout.unshaped > 0;
            }
        }
        more
    }
}
