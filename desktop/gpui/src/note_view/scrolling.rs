//! The note panes' own scrolling behaviour, kept out of `note_view.rs`:
//! the kinetic glide after a touchpad lift-off (`momentum`) and the
//! draggable, self-hiding page scrollbar with its section pill
//! (`scrollbar`), the scroll of a drag-selection held at an edge
//! (`autoscroll`), and the step deck the reader's arrow keys and a
//! sideways wheel turn without a click first.
//!
//! The glide moves `Pane::scroll` by relative steps, one per frame, so the
//! scroll anchoring (`crate::scroll_anchor`) that corrects `scroll` while
//! pictures or formulas land above the view holds during a glide too: the
//! glide carries on from the corrected place. A jump in flight
//! (`scroll_target`: Find, outline, link) takes over from a glide.

use std::time::{Duration, Instant};

use gpui::{
    point, px, size, App, Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollDelta,
    ScrollEvent, SharedString, Task, TouchPhase, WeakEntity, Window,
};

use super::scrollbar::{self, Thumb, LANE};
use super::{autoscroll, momentum};
use super::{Mode, NoteView, Pane, PaneKind, TOP_PAD};
use crate::palette::Palette;

/// One pane's scrolling state.
#[derive(Default)]
pub(super) struct PaneScroll {
    /// Recent touchpad deltas, for the lift-off velocity.
    tracker: momentum::Tracker,
    /// The glide in flight.
    glide: Option<momentum::Glide>,
    /// Waits out `momentum::LIFT_GAP` after the latest touchpad delta.
    lift: Option<Task<()>>,
    /// The scroll the bar last saw: a change wakes it.
    bar_seen: f32,
    /// When the bar last woke (a scroll, the pointer near it).
    bar_wake: Option<Instant>,
    /// Hides the bar once `scrollbar::HIDE_AFTER` has passed.
    bar_hide: Option<Task<()>>,
    /// The pointer is over the bar's lane.
    bar_hover: bool,
    /// The thumb is held.
    bar_drag: Option<BarDrag>,
    /// Where the pointer is while a selection is dragged in the pane.
    drag_at: Option<Point<Pixels>>,
    /// The last frame the edge auto-scroll moved the page.
    auto_last: Option<Instant>,
    /// The step deck under the pointer (GTK's `step_cards::HOVERED`).
    hover_deck: Option<usize>,
    /// The pane took the last press (in Split, where the reader's keys go
    /// to it rather than to the editor's caret: GTK's focused view).
    keys: bool,
}

/// A held thumb: where it was grabbed (from its top), and the note's
/// headings then, (source start, title), for the pill.
struct BarDrag {
    grab: f32,
    sections: Vec<(usize, String)>,
}

impl PaneScroll {
    /// Whether the pane needs the pointer while it is outside the pane:
    /// a drag that left it, or hover state to clear.
    fn watches_pointer(&self) -> bool {
        self.bar_drag.is_some() || self.bar_hover || self.hover_deck.is_some()
    }

    /// Whether the pointer is on the bar (an arrow, not an I-beam).
    pub(super) fn over_bar(&self) -> bool {
        self.bar_hover || self.bar_drag.is_some()
    }
}

impl Pane {
    /// The furthest the pane scrolls.
    pub(super) fn max_scroll(&self) -> f32 {
        (self.layout.height + 2.0 * TOP_PAD - f32::from(self.viewport.size.height)).max(0.0)
    }

    /// The page's whole height, its padding included.
    fn content_height(&self) -> f32 {
        self.layout.height + 2.0 * TOP_PAD
    }

    /// The scrollbar's thumb, while the page is taller than the pane.
    fn thumb(&self) -> Option<Thumb> {
        scrollbar::thumb(f32::from(self.viewport.size.height), self.content_height(), self.scroll)
    }

    /// Whether window point `at` is in the bar's grab lane.
    fn in_bar_lane(&self, at: Point<Pixels>) -> bool {
        self.viewport.contains(&at) && at.x >= self.viewport.right() - px(LANE)
    }

    /// The source offset at the top of the view (the line just under it,
    /// as GTK's `update_pill` looks 4 px down).
    fn top_source_offset(&self, kind: PaneKind) -> usize {
        if self.page.items.is_empty() {
            return 0;
        }
        let y = (self.scroll - TOP_PAD + 4.0).max(0.0);
        match kind {
            PaneKind::Editor => self.layout.offset_at(&self.page, point(0.0, y)),
            PaneKind::Reader => {
                let Some(index) = self.layout.item_at(y) else { return 0 };
                let index = index.min(self.page.items.len() - 1);
                self.page.items[..=index].iter().rev().find_map(|item| item.anchor).unwrap_or(0)
            }
        }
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

// ---- Scrollbar --------------------------------------------------------------

impl NoteView {
    /// A press in a pane: any glide stops; a press in the scrollbar's lane
    /// takes the thumb (warping it under the pointer when pressed in the
    /// trough) and is the bar's alone. Whether the bar took it.
    pub(super) fn scroll_press(&mut self, kind: PaneKind, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        self.stop_glides();
        self.editor.scrolling.keys = kind == PaneKind::Editor;
        self.reader.scrolling.keys = kind == PaneKind::Reader;
        let pane = self.pane(kind);
        if !pane.in_bar_lane(event.position) {
            return false;
        }
        let Some(thumb) = pane.thumb() else { return false };
        let grab = scrollbar::grab(thumb, f32::from(event.position.y - pane.viewport.origin.y));
        let sections = smd_document::rich_presentation_html(&self.text)
            .iter()
            .filter(|block| block.kind == smd_document::BlockKind::Heading)
            .map(|block| (block.source_start.or(block.heading_source).unwrap_or(0), block.runs.iter().map(|run| run.text.as_str()).collect()))
            .collect();
        let pane = self.pane_mut(kind);
        pane.scroll_target = None;
        pane.scroll_frame = None;
        pane.scrolling.bar_drag = Some(BarDrag { grab, sections });
        self.bar_drag_to(kind, event.position.y, cx);
        self.bar_wake(kind, cx);
        cx.notify();
        true
    }

    /// The held thumb follows the pointer at window height `y`.
    fn bar_drag_to(&mut self, kind: PaneKind, y: Pixels, cx: &mut Context<Self>) {
        let pane = self.pane_mut(kind);
        let Some(grab) = pane.scrolling.bar_drag.as_ref().map(|drag| drag.grab) else { return };
        let view = f32::from(pane.viewport.size.height);
        let top = f32::from(y - pane.viewport.origin.y) - grab;
        let next = scrollbar::scroll_for(view, pane.content_height(), top).clamp(0.0, pane.max_scroll());
        if (next - pane.scroll).abs() > 0.01 {
            pane.scroll = next;
            if self.visible_mode() == Mode::Split && crate::settings::split_scroll_sync() {
                self.sync_split(kind);
            }
            cx.notify();
        }
    }

    /// Show the bar now; it hides `scrollbar::HIDE_AFTER` later unless
    /// woken again or hovered (GTK's `autohide` wake).
    fn bar_wake(&mut self, kind: PaneKind, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(scrollbar::HIDE_AFTER + Duration::from_millis(16)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
        let bar = &mut self.pane_mut(kind).scrolling;
        bar.bar_wake = Some(Instant::now());
        bar.bar_hide = Some(hide);
    }

    /// After layout (prepaint): any change of the scroll, whatever moved
    /// it, wakes the bar (GTK wakes it on the adjustment's value-changed).
    pub(super) fn bar_follow(&mut self, kind: PaneKind, cx: &mut Context<Self>) {
        let pane = self.pane_mut(kind);
        if (pane.scroll - pane.scrolling.bar_seen).abs() > 0.5 {
            pane.scrolling.bar_seen = pane.scroll;
            if pane.thumb().is_some() {
                self.bar_wake(kind, cx);
            }
        }
    }

    /// The pointer moved with no button held, inside the pane: the bar
    /// wakes as it nears the edge, and widens over the lane.
    fn bar_pointer(&mut self, kind: PaneKind, at: Point<Pixels>, cx: &mut Context<Self>) {
        let pane = self.pane(kind);
        let over = pane.in_bar_lane(at) && pane.thumb().is_some();
        let near = at.x >= pane.viewport.right() - px(scrollbar::WAKE_ZONE) && pane.thumb().is_some();
        if over != pane.scrolling.bar_hover {
            // Entering and leaving both wake it, as GTK's motion controller.
            self.pane_mut(kind).scrolling.bar_hover = over;
            self.bar_wake(kind, cx);
            cx.notify();
        } else if near {
            let woken = pane.scrolling.bar_wake.is_some_and(|at| at.elapsed() < scrollbar::HIDE_AFTER);
            self.bar_wake(kind, cx);
            if !woken {
                cx.notify();
            }
        }
    }

    /// The pointer moved over the pane (its own mouse-move listener).
    /// Whether the scrollbar took the move (a thumb drag).
    pub(super) fn scroll_pointer(&mut self, kind: PaneKind, event: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        if self.pane(kind).scrolling.bar_drag.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                self.bar_drag_to(kind, event.position.y, cx);
                return true;
            }
            // The button came up where no listener saw it.
            self.pane_mut(kind).scrolling.bar_drag = None;
            self.bar_wake(kind, cx);
            cx.notify();
        }
        if event.pressed_button.is_none() {
            self.bar_pointer(kind, event.position, cx);
            self.deck_hover(kind, event.position);
        } else if self.selecting == Some(kind) && event.pressed_button == Some(MouseButton::Left) {
            // Held at or past an edge, the selection scrolls the page.
            let starting = self.pane(kind).scrolling.auto_last.is_none();
            self.pane_mut(kind).scrolling.drag_at = Some(event.position);
            if starting {
                cx.notify();
            }
        }
        false
    }

    /// Whether a drag begun in the pane is under way: the thumb, a
    /// selection, a wide block's strip.
    fn drags_in(&self, kind: PaneKind) -> bool {
        let pane = self.pane(kind);
        pane.scrolling.bar_drag.is_some() || self.selecting == Some(kind) || pane.wide_drag.is_some()
    }

    /// The pointer moved anywhere in the window (a capture listener the
    /// pane registers only while it needs it): a drag begun in the pane
    /// goes on outside it, and leaving the pane ends its hover.
    fn pointer_anywhere(&mut self, kind: PaneKind, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane(kind).viewport.contains(&event.position) {
            return;
        }
        // A drag begun in the pane (the thumb, a selection, a wide block's
        // strip) follows the pointer outside it, as over it.
        if event.pressed_button.is_some() && self.drags_in(kind) {
            self.mouse_move(kind, event, window, cx);
            return;
        }
        if self.pane(kind).scrolling.bar_hover {
            self.pane_mut(kind).scrolling.bar_hover = false;
            self.bar_wake(kind, cx);
            cx.notify();
        }
        // GTK's motion `leave`: no deck or wide block is hovered any more
        // (a wide block's indicator lingers, then fades).
        let pane = self.pane_mut(kind);
        pane.scrolling.hover_deck = None;
        if let Some(left) = pane.wide_hover.take() {
            self.wide_poke(kind, left, cx);
            cx.notify();
        }
    }

    /// A button came up: a held thumb lets go, and the bar hides a
    /// moment later; an edge auto-scroll ends.
    pub(super) fn scroll_release(&mut self, cx: &mut Context<Self>) {
        for kind in [PaneKind::Editor, PaneKind::Reader] {
            let pane = self.pane_mut(kind);
            pane.scrolling.drag_at = None;
            pane.scrolling.auto_last = None;
            if self.pane_mut(kind).scrolling.bar_drag.take().is_some() {
                self.bar_wake(kind, cx);
                cx.notify();
            }
        }
    }

    /// While painting: listen to the pointer outside the pane too, while
    /// the pane needs it (see `pointer_anywhere`).
    pub(super) fn watch_pointer(&self, kind: PaneKind, view: WeakEntity<NoteView>, window: &mut Window) {
        if !self.pane(kind).scrolling.watches_pointer() && self.pane(kind).wide_hover.is_none() && !self.drags_in(kind) {
            return;
        }
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == gpui::DispatchPhase::Capture {
                let _ = view.update(cx, |view, cx| view.pointer_anywhere(kind, event, window, cx));
            }
        });
    }

    /// Paint the pane's scrollbar (and its pill while dragged) over the
    /// page in `bounds`.
    pub(super) fn paint_scrollbar(&self, kind: PaneKind, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let pane = self.pane(kind);
        let view_h = f32::from(bounds.size.height);
        let content = pane.content_height();
        let Some(thumb) = scrollbar::thumb(view_h, content, pane.scroll) else { return };
        let bar = &pane.scrolling;
        let dragging = bar.bar_drag.is_some();
        let held = dragging || bar.bar_hover;
        let shown = scrollbar::opacity(held, bar.bar_wake.map(|at| at.elapsed()), crate::theme::expressive());
        if shown > 0.0 && shown < 1.0 {
            window.request_animation_frame();
        }
        if shown <= 0.0 {
            return;
        }
        let palette = &self.palette;
        let lane = bounds.right() - px(LANE);
        // A faint track while in use.
        if held {
            let track = Bounds::new(point(lane, bounds.top() + px(2.0)), size(px(LANE), bounds.size.height - px(4.0)));
            window.paint_quad(gpui::fill(track, Palette::alpha(palette.text, 0.07 * shown)).corner_radii(px(LANE / 2.0)));
        }
        let width = if held { scrollbar::WIDE_WIDTH } else { scrollbar::REST_WIDTH };
        let inset = (LANE - width) / 2.0;
        let color = if dragging {
            palette.primary
        } else if bar.bar_hover {
            Palette::alpha(palette.primary, 0.85)
        } else {
            Palette::alpha(palette.text, 0.34)
        };
        let length = (thumb.length - 2.0 * inset).max(width);
        let rect = Bounds::new(point(lane + px(inset), bounds.top() + px(thumb.top + inset)), size(px(width), px(length)));
        window.paint_quad(gpui::fill(rect, color.opacity(shown)).corner_radii(px(width / 2.0)));
        if let Some(drag) = &bar.bar_drag {
            let section = scrollbar::section_at(&drag.sections, pane.top_source_offset(kind));
            let fraction = scrollbar::fraction(view_h, content, pane.scroll);
            self.paint_pill(section, fraction, thumb, bounds, window, cx);
        }
    }

    /// GTK's `.scroll-pill`: the section title and the percentage in a
    /// raised pill left of the thumb, centred on it.
    fn paint_pill(&self, section: Option<&str>, fraction: f32, thumb: Thumb, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let palette = &self.palette;
        let font_size = f32::from(crate::theme::ui(15.0));
        let line = (font_size * 1.3).ceil();
        let font = gpui::Font {
            family: crate::fonts::READING.into(),
            // Steady digits as the percentage runs (GTK's `tnum`).
            features: gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])),
            fallbacks: None,
            weight: gpui::FontWeight(650.0),
            style: gpui::FontStyle::Normal,
        };
        let shape = |text: String, color: gpui::Hsla, window: &mut Window| {
            let text = SharedString::from(text);
            let run = gpui::TextRun { len: text.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(text, px(font_size), &[run], None)
        };
        let (pad_x, pad_y, gap) = (14.0, 7.0, 10.0);
        let view_w = f32::from(bounds.size.width);
        let view_h = f32::from(bounds.size.height);
        let widest = (view_w - LANE - 24.0).max(80.0);
        let percent = shape(scrollbar::percent(fraction), palette.tertiary, window);
        let percent_w = f32::from(percent.width);
        // The title, cut further while the pill would not fit.
        let mut title = None;
        if let Some(section) = section.filter(|section| !section.trim().is_empty()) {
            let mut chars = scrollbar::TITLE_CHARS;
            loop {
                let shaped = shape(scrollbar::ellipsize(section, chars), palette.text, window);
                let room = widest - 2.0 * pad_x - gap - percent_w - 2.0;
                if f32::from(shaped.width) <= room || chars <= 4 {
                    title = (room > 0.0).then_some(shaped);
                    break;
                }
                chars = (chars * 3 / 4).max(4);
            }
        }
        let title_w = title.as_ref().map_or(0.0, |title| f32::from(title.width) + gap);
        let pill_w = (2.0 * pad_x + title_w + percent_w + 2.0).min(widest.max(percent_w + 2.0 * pad_x));
        let pill_h = line + 2.0 * pad_y + 2.0;
        let x = (view_w - LANE - pill_w - 10.0).max(8.0);
        let y = scrollbar::pill_top(thumb.centre(), pill_h, view_h);
        let rect = Bounds::new(point(bounds.left() + px(x), bounds.top() + px(y)), size(px(pill_w), px(pill_h)));
        let radius = px(pill_h / 2.0);
        window.paint_drop_shadows(
            rect,
            gpui::Corners::all(radius),
            &[gpui::BoxShadow {
                color: gpui::black().opacity(0.34),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(22.0),
                spread_radius: px(0.0),
                inset: false,
            }],
        );
        window.paint_quad(gpui::fill(rect, palette.surface_high).corner_radii(radius).border_widths(px(1.0)).border_color(palette.outline));
        let text_y = rect.top() + px(1.0 + pad_y + (line - font_size * 1.2) / 2.0);
        let mut text_x = rect.left() + px(1.0 + pad_x);
        if let Some(title) = &title {
            let _ = title.paint(point(text_x, text_y), px(font_size * 1.2), gpui::TextAlign::Left, None, window, cx);
            text_x = text_x + title.width + px(gap);
        }
        let _ = percent.paint(point(text_x, text_y), px(font_size * 1.2), gpui::TextAlign::Left, None, window, cx);
    }
}

// ---- Drag-selection auto-scroll ---------------------------------------------

impl NoteView {
    /// One frame of the edge auto-scroll (called from `render`): while a
    /// selection is dragged with the pointer at or past the pane's top or
    /// bottom, the page scrolls (faster the further out) and the
    /// selection's end follows to the pointer's place on it.
    pub(super) fn tick_auto_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.selecting else {
            for pane in [&mut self.editor, &mut self.reader] {
                pane.scrolling.drag_at = None;
                pane.scrolling.auto_last = None;
            }
            return;
        };
        let pane = self.pane_mut(kind);
        let Some(at) = pane.scrolling.drag_at else { return };
        let speed = autoscroll::speed(f32::from(at.y), f32::from(pane.viewport.top()), f32::from(pane.viewport.bottom()));
        if speed == 0.0 {
            pane.scrolling.auto_last = None;
            return;
        }
        let now = Instant::now();
        let dt = pane.scrolling.auto_last.map_or(1.0 / 60.0, |last| now.saturating_duration_since(last).as_secs_f32()).min(0.05);
        let before = pane.scroll;
        pane.scroll = (pane.scroll + speed * dt).clamp(0.0, pane.max_scroll());
        if (pane.scroll - before).abs() < 0.01 {
            // At the page's end: wait for the pointer to move.
            pane.scrolling.auto_last = None;
            return;
        }
        pane.scrolling.auto_last = Some(now);
        pane.scroll_target = None;
        pane.scroll_frame = None;
        let offset = self.offset_for(kind, at);
        match kind {
            PaneKind::Reader => self.read_selection.end = offset,
            PaneKind::Editor => {
                // The scroll is this tick's; keep the caret reveal out of it.
                let (scroll, target) = (self.editor.scroll, self.editor.scroll_target);
                self.select_to(offset, cx);
                self.editor.scroll = scroll;
                self.editor.scroll_target = target;
            }
        }
        if self.visible_mode() == Mode::Split && crate::settings::split_scroll_sync() {
            self.sync_split(kind);
        }
        window.request_animation_frame();
    }
}

// ---- Step decks under the pointer -------------------------------------------

impl NoteView {
    /// Note the step deck under the pointer (no button held).
    fn deck_hover(&mut self, kind: PaneKind, at: Point<Pixels>) {
        let at = self.page_point(kind, at);
        let pane = self.pane(kind);
        let deck = pane.layout.deck_at(&pane.page, at).map(|(deck, _, _)| deck);
        self.pane_mut(kind).scrolling.hover_deck = deck;
    }

    /// Whether Read's page takes the arrow keys (wide blocks, decks): in
    /// Read, and in Split once the reader side was last pressed. Live's
    /// arrows stay the caret's, as GTK's editable views ignore them.
    pub(super) fn reader_takes_keys(&self) -> bool {
        match self.visible_mode() {
            Mode::Read => true,
            Mode::Split => self.reader.scrolling.keys,
            Mode::Live | Mode::Source => false,
        }
    }

    /// The deck the reader's keys turn (GTK's `attach_reader`): the one
    /// under the pointer; else the one last clicked while still on
    /// screen; else, for Left and Right (`nearest`), the deck on screen
    /// nearest the middle of the view.
    pub(super) fn key_deck(&self, nearest: bool) -> Option<usize> {
        let pane = if self.visible_mode() == Mode::Live { &self.editor } else { &self.reader };
        if let Some(deck) = pane.scrolling.hover_deck {
            return Some(deck);
        }
        let top = pane.scroll - TOP_PAD;
        let bottom = top + f32::from(pane.viewport.size.height);
        let decks: Vec<(usize, f32, f32)> = pane
            .layout
            .cards
            .iter()
            .filter(|(card, ..)| matches!(pane.page.cards.get(*card).map(|card| &card.kind), Some(crate::page::CardKind::StepDeck { .. })))
            .filter_map(|&(card, _, y, _, h)| {
                let deck = pane.page.items.iter().find_map(|item| match &item.kind {
                    crate::page::ItemKind::StepNav(nav) if item.card == Some(card) => Some(nav.deck),
                    _ => None,
                })?;
                Some((deck, y, h))
            })
            .collect();
        let shown = |deck: usize| decks.iter().any(|&(d, y, h)| d == deck && y + h > top && y < bottom);
        if let Some(deck) = self.active_deck.filter(|&deck| shown(deck)) {
            return Some(deck);
        }
        if !nearest {
            return None;
        }
        nearest_visible(&decks, top, bottom)
    }

    /// A wheel or swipe over a long step scrolls it inside its card; at
    /// either end the page takes the scroll again.
    pub(super) fn step_wheel(&mut self, kind: PaneKind, event: &ScrollEvent, line: f32, cx: &mut Context<Self>) -> bool {
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                let speed = crate::reading::touchpad_speed();
                (f32::from(delta.x) * speed, f32::from(delta.y) * speed)
            }
            ScrollDelta::Lines(lines) => (lines.x * line * 3.0, lines.y * line * 3.0),
        };
        if dy.abs() <= dx.abs() {
            return false;
        }
        let at = self.page_point(kind, event.position);
        let pane = self.pane_mut(kind);
        let Some((deck, ..)) = pane.layout.deck_at(&pane.page, at) else { return false };
        let Some(n) = pane.layout.scrolls.iter().position(|s| s.deck == deck && at.y >= s.top && at.y <= s.top + s.height) else { return false };
        let (step, to) = (pane.layout.scrolls[n].step, pane.layout.scrolls[n].offset - dy);
        if !pane.layout.scroll_step(n, to) {
            return false;
        }
        pane.tracks.1.insert((deck, step), pane.layout.scrolls[n].offset);
        cx.notify();
        true
    }

    /// A sideways wheel notch over a step deck turns it one step (GTK's
    /// `Deck::swipe` for `ScrollUnit::Wheel`), in Read and Live, focused or
    /// not. Whether a deck took the scroll.
    pub(super) fn wheel_deck(&mut self, kind: PaneKind, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        let ScrollDelta::Lines(lines) = event.delta else { return false };
        if !(lines.x.abs() > lines.y.abs()) || !(kind == PaneKind::Reader || self.mode == Mode::Live) {
            return false;
        }
        let at = self.page_point(kind, event.position);
        let pane = self.pane(kind);
        // Unlocked and zoomed, a sideways scroll pans the page instead.
        if !(crate::reading::centered() || pane.layout.width <= f32::from(pane.viewport.size.width)) {
            return false;
        }
        let Some((deck, current, count)) = pane.layout.deck_at(&pane.page, at) else { return false };
        // gpui's deltas move the content: a notch to the right is negative.
        let forward = (lines.x < 0.0) != crate::i18n::rtl();
        let target = if forward { (current + 1).min(count.saturating_sub(1)) } else { current.saturating_sub(1) };
        if target != current {
            self.turn(deck, target, cx);
        }
        true
    }
}

/// Of `decks` (deck, top, height in page pixels), the one partly in the
/// view from `top` to `bottom` whose middle is nearest the view's
/// (GTK's `deck_in_view`).
fn nearest_visible(decks: &[(usize, f32, f32)], top: f32, bottom: f32) -> Option<usize> {
    let middle = (top + bottom) / 2.0;
    decks
        .iter()
        .filter(|&&(_, y, h)| y + h > top && y < bottom)
        .min_by(|a, b| (a.1 + a.2 / 2.0 - middle).abs().total_cmp(&(b.1 + b.2 / 2.0 - middle).abs()))
        .map(|&(deck, ..)| deck)
}

#[cfg(test)]
mod tests {
    use super::nearest_visible;

    #[test]
    fn arrows_turn_the_deck_on_screen_nearest_the_middle() {
        let decks = [(0, -400.0, 300.0), (1, 100.0, 200.0), (2, 500.0, 300.0), (3, 1200.0, 200.0)];
        // View 0..800: deck 0 is above it, 3 below; 1's middle (200) is
        // 200 from 400, 2's (650) 250.
        assert_eq!(nearest_visible(&decks, 0.0, 800.0), Some(1));
        assert_eq!(nearest_visible(&decks, 300.0, 1100.0), Some(2));
        // Partly shown counts.
        assert_eq!(nearest_visible(&decks, 1350.0, 2000.0), Some(3));
        assert_eq!(nearest_visible(&decks, 2000.0, 2800.0), None);
        assert_eq!(nearest_visible(&[], 0.0, 800.0), None);
    }
}
