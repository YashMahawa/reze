//! The note panes' own scrolling behaviour, kept out of `note_view.rs`:
//! the kinetic glide after a touchpad lift-off (`momentum`).
//!
//! The glide moves `Pane::scroll` by relative steps, one per frame, so the
//! scroll anchoring (`crate::scroll_anchor`) that corrects `scroll` while
//! pictures or formulas land above the view holds during a glide too: the
//! glide carries on from the corrected place. A jump in flight
//! (`scroll_target`: Find, outline, link) takes over from a glide.

use std::time::Instant;

use gpui::{Context, ScrollDelta, ScrollEvent, Task, TouchPhase, Window};

use super::momentum;
use super::{Mode, NoteView, Pane, PaneKind, TOP_PAD};

/// One pane's scrolling state.
#[derive(Default)]
pub(super) struct PaneScroll {
    /// Recent touchpad deltas, for the lift-off velocity.
    tracker: momentum::Tracker,
    /// The glide in flight.
    glide: Option<momentum::Glide>,
    /// Waits out `momentum::LIFT_GAP` after the latest touchpad delta.
    lift: Option<Task<()>>,
}

impl Pane {
    /// The furthest the pane scrolls.
    pub(super) fn max_scroll(&self) -> f32 {
        (self.layout.height + 2.0 * TOP_PAD - f32::from(self.viewport.size.height)).max(0.0)
    }
}

impl NoteView {
    /// Stop any glide (and a lift-off still pending): a new scroll, a
    /// click or a key does, as in GTK.
    pub(super) fn stop_glides(&mut self) {
        for pane in [&mut self.editor, &mut self.reader] {
            pane.scrolling.glide = None;
            pane.scrolling.lift = None;
        }
    }

    /// After the page took a scroll of `delta` (scaled by the scroll
    /// speed): record a touchpad's delta and wait for its lift-off. A
    /// wheel, or a touchscreen pan (gpui glides those itself), records
    /// nothing.
    pub(super) fn glide_track(&mut self, kind: PaneKind, event: &ScrollEvent, delta: f32, cx: &mut Context<Self>) {
        let touchpad = momentum::ENABLED && event.source == gpui::ScrollSource::Pointer && matches!(event.delta, ScrollDelta::Pixels(_));
        if !touchpad {
            self.pane_mut(kind).scrolling.tracker.clear();
            return;
        }
        if delta.is_finite() && delta != 0.0 {
            self.pane_mut(kind).scrolling.tracker.push(Instant::now(), delta);
        }
        if matches!(event.touch_phase, TouchPhase::Ended) {
            self.lift_off(kind, cx);
            return;
        }
        let lift = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(momentum::LIFT_GAP).await;
            let _ = this.update(cx, |view, cx| view.lift_off(kind, cx));
        });
        self.pane_mut(kind).scrolling.lift = Some(lift);
    }

    /// The fingers lifted: glide on from the stream's velocity.
    fn lift_off(&mut self, kind: PaneKind, cx: &mut Context<Self>) {
        let pane = self.pane_mut(kind);
        let velocity = pane.scrolling.tracker.velocity();
        pane.scrolling.tracker.clear();
        if pane.scroll_target.is_some() {
            return;
        }
        pane.scrolling.glide = momentum::Glide::start(velocity, Instant::now());
        if pane.scrolling.glide.is_some() {
            cx.notify();
        }
    }

    /// One frame of each pane's glide (called from `render`).
    pub(super) fn tick_glides(&mut self, window: &mut Window) {
        let now = Instant::now();
        let mut moved = None;
        for kind in [PaneKind::Editor, PaneKind::Reader] {
            let pane = self.pane_mut(kind);
            if pane.scroll_target.is_some() {
                pane.scrolling.glide = None;
            }
            let Some(glide) = pane.scrolling.glide.as_mut() else { continue };
            let (distance, more) = glide.advance(now);
            let before = pane.scroll;
            pane.scroll = (pane.scroll - distance).clamp(0.0, pane.max_scroll());
            let travelled = (pane.scroll - before).abs();
            if travelled > 0.0 {
                moved = Some(kind);
            }
            // At an end the glide stops there, without a bounce.
            if more && travelled > 0.01 {
                window.request_animation_frame();
            } else {
                pane.scrolling.glide = None;
            }
        }
        if let Some(kind) = moved {
            if self.visible_mode() == Mode::Split && crate::settings::split_scroll_sync() {
                self.sync_split(kind);
            }
        }
    }
}
