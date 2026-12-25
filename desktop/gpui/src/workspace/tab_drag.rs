//! Dragging tabs (GTK's `tabs.rs` `connect_tab_drag`, `connect_tab_drops`,
//! `reorder`, `transfer_tab`, `detach_tab`): along the strip to reorder,
//! onto another window to move there, and out of every window to open one.
//! The note's view itself moves, so its undo history, unsaved words and
//! place go with it.
//!
//! GPUI's drags stay inside the window that began them, which keeps the
//! pointer until the button is let go. A release outside is then matched to
//! a window by where windows are on screen. Wayland has no global positions:
//! there, leaving the window turns the drag into a real drag-and-drop, which
//! the compositor draws everywhere and reports to each window it crosses.

use std::cell::{Cell, RefCell};
use std::time::Instant;
use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::EntityId;
use gpui::{div, px, AnyWindowHandle, App, Bounds, Context, Entity, Hsla, Pixels, Point, SharedString, WeakEntity, Window};

use super::placement::{self, Placement};
use super::Workspace;
use crate::i18n::tr;
use crate::note_view::NoteView;

/// The tab being dragged, and what follows the pointer.
#[derive(Clone)]
pub(super) struct DraggedTab {
    pub(super) view: Entity<NoteView>,
    pub(super) title: SharedString,
    pub(super) ink: Hsla,
    pub(super) fill: Hsla,
    /// The window it is dragged from: GPUI would draw it in every window,
    /// and leave a stale copy in the others.
    pub(super) home: Option<gpui::WindowId>,
    /// Where in the tab the pointer took hold of it.
    pub(super) grab: f32,
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let elsewhere = self.home.is_some_and(|home| home != window.window_handle().window_id());
        div()
            .when(elsewhere || GHOST.get(), |d| d.invisible())
            .flex()
            .items_center()
            .h(px(44.0))
            .max_w(px(290.0))
            .px(px(24.0))
            .rounded_full()
            .bg(self.fill)
            .text_color(self.ink)
            .font(crate::fonts::interface())
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .shadow_lg()
            .child(div().min_w(px(0.0)).truncate().child(self.title.clone()))
    }
}

/// A tab on its way to a window that is still opening.
struct Arriving {
    view: Entity<NoteView>,
    from: WeakEntity<Workspace>,
    from_window: AnyWindowHandle,
    placement: Option<Placement>,
}

thread_local! {
    /// The picture outside the window stands in for the one drawn in it.
    static GHOST: Cell<bool> = const { Cell::new(false) };
    static ARRIVING: RefCell<Option<Arriving>> = const { RefCell::new(None) };
}

/// The insertion index for a pointer at `x` over tabs centred at `middles`.
fn index_at(x: f32, middles: &[f32], rtl: bool) -> usize {
    middles.iter().position(|middle| if rtl { x > *middle } else { x < *middle }).unwrap_or(middles.len())
}

/// The space between two tabs, and what a tab arriving from elsewhere opens.
const GAP: f32 = 8.0;
pub(super) const ARRIVAL: f32 = 180.0 + GAP;

/// Where the held tab, spanning `left..right`, belongs among `slots` (start
/// and width in reading order). A neighbour gives way once the held tab's
/// edge passes its middle, so a swap never undoes itself.
fn reordered(from: usize, left: f32, right: f32, slots: &[(f32, f32)]) -> usize {
    let middle = |i: usize| slots[i].0 + slots[i].1 / 2.0;
    let mut to = from;
    while to + 1 < slots.len() && right > middle(to + 1) {
        to += 1;
    }
    if to == from {
        while to > 0 && left < middle(to - 1) {
            to -= 1;
        }
    }
    to
}

/// How the strip's tabs glide to their places.
pub(super) struct TabMotion {
    /// How far from its place each tab is still drawn.
    pub(super) shift: HashMap<EntityId, f32>,
    /// The order the strip was last laid out in.
    pub(super) drawn: Vec<EntityId>,
    pub(super) frame: Instant,
    grab: f32,
}

impl TabMotion {
    pub(super) fn hold(&mut self, grab: f32) {
        self.grab = grab;
        self.frame = Instant::now();
    }
}

impl Default for TabMotion {
    fn default() -> Self {
        Self { shift: HashMap::new(), drawn: Vec::new(), frame: Instant::now(), grab: 0.0 }
    }
}

impl Workspace {
    /// Each tab's place in reading order (mirrored right-to-left, so it
    /// always grows along the strip), whatever it is drawn at just now.
    fn tab_slots(&self) -> Vec<(f32, f32)> {
        let widths: HashMap<EntityId, f32> = self
            .tab_motion
            .drawn
            .iter()
            .enumerate()
            .filter_map(|(i, id)| Some((*id, f32::from(self.tab_scroll.bounds_for_item(i)?.size.width))))
            .collect();
        let Some(first) = self.tab_scroll.bounds_for_item(0) else { return Vec::new() };
        let shift = self.tab_motion.drawn.first().and_then(|id| self.tab_motion.shift.get(id)).copied().unwrap_or(0.0);
        let x = f32::from(first.origin.x) - shift + f32::from(self.tab_scroll.offset().x);
        let mut start = if crate::i18n::rtl() { -(x + f32::from(first.size.width)) } else { x };
        self.tabs
            .iter()
            .map(|tab| {
                let width = widths.get(&tab.entity_id()).copied().unwrap_or(180.0);
                let slot = (start, width);
                start += width + GAP;
                slot
            })
            .collect()
    }

    fn tab_index_at(&self, x: f32) -> usize {
        let middles: Vec<f32> = self.tab_slots().iter().map(|(start, width)| start + width / 2.0).collect();
        index_at(if crate::i18n::rtl() { -x } else { x }, &middles, false)
    }

    /// Whether a tab let go at `at` is meant for the strip, give or take.
    fn by_strip(&self, at: Point<Pixels>) -> bool {
        at.y <= self.tab_scroll.bounds().bottom() + px(40.0)
    }

    /// The held tab's edges, along the strip, with the pointer at `x`.
    fn held_edges(&self, x: f32, width: f32) -> (f32, f32) {
        let left = x - self.tab_motion.grab;
        if crate::i18n::rtl() { (-(left + width), -left) } else { (left, left + width) }
    }

    /// Move the held tab to where the pointer has it; those it passes glide
    /// into the room it leaves.
    fn follow_tab(&mut self, view: &Entity<NoteView>, x: f32, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|tab| tab == view) else { return };
        let before = self.tab_slots();
        let Some(&(_, width)) = before.get(from) else { return };
        let (left, right) = self.held_edges(x, width);
        let to = reordered(from, left, right, &before);
        if to == from {
            return;
        }
        let ids: Vec<EntityId> = self.tabs.iter().map(Entity::entity_id).collect();
        self.move_tab(from, to, cx);
        let sign = if crate::i18n::rtl() { -1.0 } else { 1.0 };
        for (tab, (start, _)) in self.tabs.iter().zip(self.tab_slots()) {
            let id = tab.entity_id();
            if id == view.entity_id() {
                self.tab_motion.shift.remove(&id);
            } else if let Some(old) = ids.iter().position(|known| *known == id) {
                *self.tab_motion.shift.entry(id).or_insert(0.0) += (before[old].0 - start) * sign;
            }
        }
    }

    /// The held tab is let go here: it settles from the pointer to its place.
    fn settle_tab(&mut self, view: &Entity<NoteView>, x: f32) {
        let slots = self.tab_slots();
        let Some(&(start, width)) = self.tabs.iter().position(|tab| tab == view).and_then(|i| slots.get(i)) else { return };
        let away = self.held_edges(x, width).0 - start;
        self.tab_motion.shift.insert(view.entity_id(), if crate::i18n::rtl() { -away } else { away });
    }

    /// The pointer moves with this window's tab held: reorder under it in
    /// the strip, and outside the window show the tab above everything and
    /// mark where another window would take it.
    pub(super) fn tab_dragged(&mut self, event: &gpui::DragMoveEvent<DraggedTab>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.dragging.clone() else { return };
        let at = event.event.position;
        // Another window in front of this one takes the drop where they overlap.
        if (Bounds { origin: Point::default(), size: window.viewport_size() }).contains(&at) && !crate::drag_ghost::elsewhere(window) {
            self.end_drag_hints(cx);
            if self.by_strip(at) && !self.modal_open() {
                self.follow_tab(&view, f32::from(at.x), cx);
            }
            return;
        }
        if !self.movable(&view) {
            return;
        }
        let drag = event.drag(cx);
        #[cfg(target_os = "linux")]
        if cx.compositor_name() == "Wayland" {
            let (title, ink, fill) = (drag.title.clone(), drag.ink, drag.fill);
            self.drag_across(view, title, ink, fill, window, cx);
            return;
        }
        let shown = crate::drag_ghost::show(&drag.title, drag.ink, drag.fill, drag.grab, window.scale_factor());
        GHOST.set(shown);
        let screen = window.bounds().origin + at;
        let me = cx.entity();
        let target = window_under(&me, screen, cx).map(|(to, _, at)| {
            let before = to.read(cx).tab_index_at(f32::from(at.x));
            (to, before)
        });
        hint(&me, target, cx);
    }

    /// Hand the held tab to a Wayland drag-and-drop. Where the compositor
    /// refuses one, GPUI's own drag carries on.
    #[cfg(target_os = "linux")]
    fn drag_across(&mut self, view: Entity<NoteView>, title: SharedString, ink: Hsla, fill: Hsla, window: &mut Window, cx: &mut Context<Self>) {
        use futures::StreamExt;
        use gpui_platform_linux::tab_drag::{self, Event};
        let from_window = window.window_handle();
        let Some(icon) = crate::drag_ghost::icon(&title, ink, fill, window.scale_factor()) else { return };
        let Some(mut events) = tab_drag::start(from_window, icon) else { return };
        cx.stop_active_drag(window);
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let ended = matches!(event, Event::End { .. });
                let view = view.clone();
                let _ = from_window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.drag_event(event, view, window, cx));
                });
                if ended {
                    break;
                }
            }
        })
        .detach();
    }

    #[cfg(target_os = "linux")]
    fn drag_event(&mut self, event: gpui_platform_linux::tab_drag::Event, view: Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_platform_linux::tab_drag::Event;
        // Already dropped somewhere.
        if self.dragging.as_ref() != Some(&view) {
            return;
        }
        let from_window = window.window_handle();
        match event {
            Event::Over { window: over, position } if over == from_window => {
                hint(&cx.entity(), None, cx);
                if self.by_strip(position) {
                    self.follow_tab(&view, f32::from(position.x), cx);
                }
            }
            Event::Over { window: over, position } => {
                let target = workspace_in(over).map(|to| {
                    let before = to.read(cx).tab_index_at(f32::from(position.x));
                    (to, before)
                });
                hint(&cx.entity(), target, cx);
            }
            Event::Left => hint(&cx.entity(), None, cx),
            Event::Drop { window: over, position } => {
                self.dragging = None;
                hint(&cx.entity(), None, cx);
                cx.notify();
                if over == from_window {
                    if self.by_strip(position) {
                        self.follow_tab(&view, f32::from(position.x), cx);
                        self.settle_tab(&view, f32::from(position.x));
                    } else {
                        self.detach_tab(view, window, cx);
                    }
                } else if let Some(to) = workspace_in(over) {
                    let from = cx.entity();
                    cx.defer(move |cx| give_tab(from, from_window, to, over, position, view, cx));
                }
            }
            Event::End { taken } => {
                self.dragging = None;
                hint(&cx.entity(), None, cx);
                cx.notify();
                if !taken {
                    cx.spawn_in(window, async move |this, cx| {
                        // Time for the keyboard to come back and tell of Escape.
                        cx.background_executor().timer(Duration::from_millis(200)).await;
                        if !gpui_platform_linux::tab_drag::called_off() {
                            let _ = this.update_in(cx, |this, window, cx| this.detach_tab(view, window, cx));
                        }
                    })
                    .detach();
                }
            }
        }
    }

    /// The held tab goes back to its place.
    pub(super) fn call_off_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        self.end_drag_hints(cx);
        cx.stop_active_drag(window);
        cx.notify();
    }

    /// Call the drag off if its release never comes, as when a lock screen
    /// or another app takes the pointer: the tab would stay hidden, and its
    /// picture on the screen.
    pub(super) fn watch_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.dragging.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let mut up = 0;
            // A release in the queue is dealt with before the second look.
            while up < 2 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let held = this.update(cx, |this, _| this.dragging.as_ref() == Some(&view)).unwrap_or(false);
                match crate::drag_ghost::held() {
                    Some(down) if held => up = if down { 0 } else { up + 1 },
                    _ => return,
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if this.dragging.as_ref() == Some(&view) {
                    this.call_off_drag(window, cx);
                }
            });
        })
        .detach();
    }

    /// The drag ended or came home: no ghost, no insertion marks.
    pub(super) fn end_drag_hints(&mut self, cx: &mut Context<Self>) {
        crate::drag_ghost::hide();
        GHOST.set(false);
        hint(&cx.entity(), None, cx);
    }

    /// Dropped on this window's strip.
    pub(super) fn drop_tab(&mut self, drag: &DraggedTab, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        self.end_drag_hints(cx);
        if self.modal_open() {
            return;
        }
        cx.notify();
        if !self.tabs.contains(&drag.view) {
            return;
        }
        let x = f32::from(window.mouse_position().x);
        self.follow_tab(&drag.view, x, cx);
        self.settle_tab(&drag.view, x);
    }

    /// Move a tab along the strip; the shown note stays shown.
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let Some(shown) = self.current().cloned() else { return };
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|tab| *tab == shown).unwrap_or(0);
        self.persist(cx);
        cx.notify();
    }

    /// The button came up somewhere this window's strip did not take. As
    /// Chrome, a tab pulled away from the strip leaves it, even inside the
    /// window (a full-screen window has no outside).
    pub(super) fn tab_released(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.dragging.take() else { return };
        self.end_drag_hints(cx);
        let inside = Bounds { origin: Point::default(), size: window.viewport_size() }.contains(&at) && !crate::drag_ghost::elsewhere(window);
        let home = inside && self.by_strip(at);
        if std::env::var_os("REZE_DEBUG_TABS").is_some() {
            eprintln!("reze: tab released at {at:?}, inside {inside}, by the strip {home}, {} tabs", self.tabs.len());
        }
        cx.notify();
        if home || !self.movable(&view) || (inside && self.tabs.len() < 2) {
            self.settle_tab(&view, f32::from(at.x));
            return;
        }
        if inside {
            // Over this window's own page: a new window, not one behind it.
            self.detach_tab_at(view, Some(window.bounds().origin + at), window, cx);
            return;
        }
        let from_window = window.window_handle();
        let screen = window.bounds().origin + at;
        cx.spawn(async move |this, cx| {
            // Time for the freed pointer to enter the window under it.
            cx.background_executor().timer(Duration::from_millis(80)).await;
            cx.update(|cx| tear_off(this, from_window, view, screen, cx));
        })
        .detach();
    }

    /// GTK's `movable_tab`: not under a dialog, nor while exporting.
    fn movable(&self, view: &Entity<NoteView>) -> bool {
        !self.modal_open() && !self.exporting.as_ref().is_some_and(|(_, _, tab)| tab == view) && self.tabs.contains(view)
    }

    /// GTK's "Move to new window". A window's only tab is one already.
    pub(super) fn detach_tab(&mut self, view: Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) {
        self.detach_tab_at(view, None, window, cx);
    }

    /// `detach_tab`, the new window opening under the pointer at `screen`,
    /// where the platform lets a window choose its place. A window's only tab
    /// goes there too, and its old window closes: as good as moving it.
    fn detach_tab_at(&mut self, view: Entity<NoteView>, screen: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let place = screen.filter(|_| cx.compositor_name() != "Wayland").and_then(|screen| torn_place(screen, window, cx));
        if (self.tabs.len() < 2 && place.is_none()) || !self.movable(&view) {
            return;
        }
        let from_window = window.window_handle();
        let from = cx.entity().downgrade();
        let folder = self.root.clone();
        cx.spawn(async move |_, cx| {
            let placement = cx.background_executor().spawn(async { placement::at_pointer() }).await;
            cx.update(|cx| {
                // The tab stays here until the new window has taken it, so
                // a window that fails to open loses nothing.
                ARRIVING.with(|slot| slot.replace(Some(Arriving { view, from, from_window, placement })));
                crate::open_window_at(Vec::new(), folder, Default::default(), place, cx);
            });
        })
        .detach();
    }

    /// A new window takes the tab that was torn off for it, if any.
    pub(super) fn receive_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Arriving { view, from, from_window, placement }) = ARRIVING.with(|slot| slot.take()) else { return };
        self.adopt_tab(view.clone(), 0, window, cx);
        if let Some(placement) = placement {
            // A title of its own finds the window; render leaves it alone
            // while `window_title` matches the note.
            let marker = format!("Reze moving {}-{:?}", std::process::id(), view.entity_id());
            window.set_window_title(&marker);
            self.window_title = view.read(cx).title();
            cx.spawn(async move |this, cx| {
                cx.background_executor().spawn(async move { placement.place_when_mapped(&marker) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.window_title.clear();
                    cx.notify();
                });
            })
            .detach();
        }
        cx.defer(move |cx| {
            let _ = from_window.update(cx, |_, window, cx| {
                if let Some(from) = from.upgrade() {
                    from.update(cx, |from, cx| from.release_tab(&view, window, cx));
                }
            });
        });
    }

    /// Take over a tab from another window, before index `before`.
    fn adopt_tab(&mut self, view: Entity<NoteView>, before: usize, window: &mut Window, cx: &mut Context<Self>) {
        let palette = self.palette.clone();
        view.update(cx, |view, cx| view.set_palette(palette, cx));
        // A moved tab keeps its own scroll: don't jump to the saved place.
        self.placed.insert(view.entity_id());
        // The others already stand clear of it.
        self.tab_motion.shift.clear();
        self.add_tab(view, window, cx);
        let last = self.tabs.len() - 1;
        self.move_tab(last, before.min(last), cx);
    }

    /// The tab now lives elsewhere: forget it without saving or asking. A
    /// window left empty closes (GTK's `finish_transfer`).
    fn release_tab(&mut self, view: &Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab == view) else { return };
        self.placed.remove(&view.entity_id());
        self.conflicted.remove(&view.entity_id());
        self.tab_subscriptions.remove(&view.entity_id());
        self.tabs.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.persist(cx);
        if self.tabs.is_empty() {
            window.remove_window();
            return;
        }
        self.focus_note(window, cx);
        cx.notify();
    }
}

/// Mark the insertion place in `target`'s strip and clear every other
/// window's, `from` aside.
fn hint(from: &Entity<Workspace>, target: Option<(Entity<Workspace>, usize)>, cx: &mut App) {
    for (workspace, _) in crate::agents::workspaces() {
        let Some(workspace) = workspace.upgrade().filter(|workspace| workspace != from) else { continue };
        let wanted = target.as_ref().filter(|(to, _)| *to == workspace).map(|(_, before)| *before);
        if workspace.read(cx).incoming != wanted {
            workspace.update(cx, |workspace, cx| {
                workspace.incoming = wanted;
                cx.notify();
            });
        }
    }
}

/// The window whose strip a release at `screen` is meant for, other than
/// `from`, and the pointer's place in it. As Chrome, let go over the rest of
/// a window the tab gets a window of its own. Wayland, where that one could
/// not open under the pointer, takes it anywhere in the window (`drag_event`).
fn window_under(from: &Entity<Workspace>, screen: Point<Pixels>, cx: &mut App) -> Option<(Entity<Workspace>, AnyWindowHandle, Point<Pixels>)> {
    let wayland = cx.compositor_name() == "Wayland";
    let mut others: Vec<_> = crate::agents::workspaces()
        .into_iter()
        .filter_map(|(workspace, handle)| Some((workspace.upgrade()?, handle)))
        .filter(|(workspace, _)| workspace != from)
        .collect();
    // Front first, where the platform can say.
    if let Some(stack) = cx.window_stack() {
        others.sort_by_key(|(_, handle)| stack.iter().position(|known| known == handle).unwrap_or(usize::MAX));
    }
    // Only the frontmost counts, not what it covers.
    let found = others.into_iter().find_map(|(workspace, handle)| {
        let at = handle
            .update(cx, |_, window, _| {
                if wayland {
                    window.is_window_hovered().then(|| window.mouse_position())
                } else {
                    let bounds = window.bounds();
                    bounds.contains(&screen).then(|| screen - bounds.origin)
                }
            })
            .ok()??;
        Some((workspace, handle, at))
    });
    found.filter(|(workspace, _, at)| wayland || workspace.read(cx).by_strip(*at))
}

/// Where in a torn-off window the pointer has its tab.
const TORN_GRAB: (f32, f32) = (380.0, 28.0);

/// The torn-off window's place on `visible`, the screen's free part: its tab
/// under the pointer, its title bar never above the screen, and its middle
/// on it.
fn torn_bounds(pointer: Point<Pixels>, size: gpui::Size<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let half = gpui::point(size.width / 2.0, size.height / 2.0);
    let edge = px(8.0);
    let x = (pointer.x - px(TORN_GRAB.0).min(half.x)).min(visible.right() - half.x - edge).max(visible.left() - half.x + edge);
    let y = (pointer.y - px(TORN_GRAB.1)).min(visible.bottom() - half.y - edge).max(visible.top());
    Bounds { origin: gpui::point(x, y), size }
}

fn torn_place(screen: Point<Pixels>, window: &Window, cx: &App) -> Option<(Bounds<Pixels>, gpui::DisplayId)> {
    // macOS measures a window's place from its own screen.
    let own = window.display(cx);
    let display = if cfg!(target_os = "macos") { own } else { cx.displays().into_iter().find(|display| display.bounds().contains(&screen)).or(own) }?;
    let visible = display.visible_bounds();
    let from = window.window_bounds().get_bounds().size;
    let size = gpui::size(from.width.min(visible.size.width * 0.9), from.height.min(visible.size.height * 0.9));
    Some((torn_bounds(screen, size, visible), display.id()))
}

fn tear_off(from: WeakEntity<Workspace>, from_window: AnyWindowHandle, view: Entity<NoteView>, screen: Point<Pixels>, cx: &mut App) {
    let Some(from) = from.upgrade() else { return };
    let Some((to, to_window, at)) = window_under(&from, screen, cx) else {
        let _ = from_window.update(cx, |_, window, cx| from.update(cx, |from, cx| from.detach_tab_at(view, Some(screen), window, cx)));
        return;
    };
    give_tab(from, from_window, to, to_window, at, view, cx);
}

/// The workspace shown in `window`.
#[cfg(target_os = "linux")]
fn workspace_in(window: AnyWindowHandle) -> Option<Entity<Workspace>> {
    crate::agents::workspaces().into_iter().find(|(_, handle)| *handle == window)?.0.upgrade()
}

/// Move `view` from one window into another's strip, at `at` in the latter.
fn give_tab(from: Entity<Workspace>, from_window: AnyWindowHandle, to: Entity<Workspace>, to_window: AnyWindowHandle, at: Point<Pixels>, view: Entity<NoteView>, cx: &mut App) {
    if !from.read(cx).movable(&view) || to.read(cx).modal_open() {
        return;
    }
    let path = view.read(cx).path.clone();
    if path.is_some() && to.read(cx).tab_views().iter().any(|tab| tab.read(cx).path == path) {
        let _ = from_window.update(cx, |_, window, cx| {
            from.update(cx, |from, cx| from.notify_text(tr("This note is already open in the destination window."), window, cx))
        });
        return;
    }
    let adopted = to_window.update(cx, |_, window, cx| {
        to.update(cx, |to, cx| {
            let before = to.tab_index_at(f32::from(at.x));
            to.adopt_tab(view.clone(), before, window, cx);
        });
        window.activate_window();
    });
    if adopted.is_ok() {
        let _ = from_window.update(cx, |_, window, cx| from.update(cx, |from, cx| from.release_tab(&view, window, cx)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_land_between_tabs_in_either_direction() {
        assert_eq!(index_at(10.0, &[50.0, 150.0], false), 0);
        assert_eq!(index_at(60.0, &[50.0, 150.0], false), 1);
        assert_eq!(index_at(200.0, &[50.0, 150.0], false), 2);
        assert_eq!(index_at(200.0, &[150.0, 50.0], true), 0);
    }

    #[test]
    fn a_torn_window_opens_under_the_pointer_and_on_the_screen() {
        let visible = Bounds { origin: gpui::point(px(0.0), px(0.0)), size: gpui::size(px(1920.0), px(1040.0)) };
        let size = gpui::size(px(1000.0), px(700.0));
        let at = |x: f32, y: f32| torn_bounds(gpui::point(px(x), px(y)), size, visible);
        for (x, y) in [(500.0, 100.0), (900.0, 400.0)] {
            assert_eq!(at(x, y).origin, gpui::point(px(x - TORN_GRAB.0), px(y - TORN_GRAB.1)));
        }
        for (x, y) in [(0.0, 0.0), (1919.0, 1039.0), (1919.0, 0.0)] {
            let bounds = at(x, y);
            assert!(visible.contains(&bounds.center()) && bounds.top() >= visible.top(), "{bounds:?}");
        }
    }

    #[test]
    fn a_neighbour_gives_way_once_and_stays() {
        // A wide tab passing a narrow one.
        let slots = [(0.0, 290.0), (298.0, 180.0)];
        assert_eq!(reordered(0, 97.0, 387.0, &slots), 0);
        assert_eq!(reordered(0, 99.0, 389.0, &slots), 1);
        // The same place, after the swap.
        let swapped = [(0.0, 180.0), (188.0, 290.0)];
        assert_eq!(reordered(1, 99.0, 389.0, &swapped), 1);
        assert_eq!(reordered(1, 89.0, 379.0, &swapped), 0);
    }
}
