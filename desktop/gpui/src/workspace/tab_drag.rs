//! Dragging tabs (GTK's `tabs.rs` `connect_tab_drag`, `connect_tab_drops`,
//! `reorder`, `transfer_tab`, `detach_tab`): along the strip to reorder,
//! onto another window to move there, and out of every window to open one.
//! The note's view itself moves, so its undo history, unsaved words and
//! place go with it.
//!
//! GPUI's drags stay inside the window that began them, which keeps the
//! pointer until the button is let go. A release outside is then matched to
//! a window: by where windows are on screen, or on Wayland (no global
//! positions) by which window the pointer enters once it is free.

use std::cell::RefCell;
use std::time::Duration;

use gpui::prelude::*;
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
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let elsewhere = self.home.is_some_and(|home| home != window.window_handle().window_id());
        div()
            .when(elsewhere, |d| d.invisible())
            .flex()
            .items_center()
            .h(px(44.0))
            .max_w(px(290.0))
            .px(px(24.0))
            .rounded_full()
            .bg(self.fill)
            .text_color(self.ink)
            .font_family(crate::fonts::SANS)
            .text_size(crate::theme::ui(16.0))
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
    static ARRIVING: RefCell<Option<Arriving>> = const { RefCell::new(None) };
}

/// The insertion index for a pointer at `x` over tabs centred at `middles`.
fn index_at(x: f32, middles: &[f32], rtl: bool) -> usize {
    middles.iter().position(|middle| if rtl { x > *middle } else { x < *middle }).unwrap_or(middles.len())
}

/// Where the tab at `from` lands when dropped before index `before`.
fn landing(from: usize, before: usize) -> usize {
    before - usize::from(from < before)
}

impl Workspace {
    fn tab_index_at(&self, x: f32) -> usize {
        let scrolled = f32::from(self.tab_scroll.offset().x);
        let middles: Vec<f32> = (0..self.tabs.len())
            .filter_map(|index| self.tab_scroll.bounds_for_item(index))
            .map(|tab| f32::from(tab.origin.x) + f32::from(tab.size.width) / 2.0 + scrolled)
            .collect();
        index_at(x, &middles, crate::i18n::rtl())
    }

    /// The pointer moves with this window's tab held: reorder under it in
    /// the strip, and outside the window show the tab above everything and
    /// mark where another window would take it. Wayland gives no screen
    /// positions, so there only the strip follows.
    pub(super) fn tab_dragged(&mut self, event: &gpui::DragMoveEvent<DraggedTab>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.dragging.clone() else { return };
        let at = event.event.position;
        if (Bounds { origin: Point::default(), size: window.viewport_size() }).contains(&at) {
            self.end_drag_hints(cx);
            if self.tab_scroll.bounds().contains(&at) && !self.modal_open() {
                let before = self.tab_index_at(f32::from(at.x));
                if let Some(from) = self.tabs.iter().position(|tab| *tab == view) {
                    self.move_tab(from, landing(from, before).min(self.tabs.len() - 1), cx);
                }
            }
            return;
        }
        if cx.compositor_name() == "Wayland" || !self.movable(&view) {
            return;
        }
        let drag = event.drag(cx);
        crate::drag_ghost::show(&drag.title, drag.ink, drag.fill);
        let screen = window.bounds().origin + at;
        let me = cx.entity();
        let target = window_under(&me, screen, cx).map(|(to, _, at)| {
            let before = to.read(cx).tab_index_at(f32::from(at.x));
            (to, before)
        });
        hint(&me, target, cx);
    }

    /// The drag ended or came home: no ghost, no insertion marks.
    pub(super) fn end_drag_hints(&mut self, cx: &mut Context<Self>) {
        crate::drag_ghost::hide();
        hint(&cx.entity(), None, cx);
    }

    /// Dropped on this window's strip.
    pub(super) fn drop_tab(&mut self, drag: &DraggedTab, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        self.end_drag_hints(cx);
        if self.modal_open() {
            return;
        }
        let before = self.tab_index_at(f32::from(window.mouse_position().x));
        let Some(from) = self.tabs.iter().position(|tab| *tab == drag.view) else { return };
        self.move_tab(from, landing(from, before).min(self.tabs.len() - 1), cx);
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
        let inside = Bounds { origin: Point::default(), size: window.viewport_size() }.contains(&at);
        let strip = self.tab_scroll.bounds();
        let home = inside && at.y <= strip.bottom() + px(40.0);
        if std::env::var_os("REZE_DEBUG_TABS").is_some() {
            eprintln!("reze: tab released at {at:?}, inside {inside}, by the strip {home}, {} tabs", self.tabs.len());
        }
        if home || !self.movable(&view) {
            return;
        }
        if inside {
            // Over this window's own page: a new window, not one behind it.
            self.detach_tab(view, window, cx);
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
        if self.tabs.len() < 2 || !self.movable(&view) {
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
                crate::open_window(Vec::new(), folder, Default::default(), cx);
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

/// The window under a release at `screen`, other than `from`, and the
/// pointer's place in it.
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
    others.into_iter().find_map(|(workspace, handle)| {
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
    })
}

fn tear_off(from: WeakEntity<Workspace>, from_window: AnyWindowHandle, view: Entity<NoteView>, screen: Point<Pixels>, cx: &mut App) {
    let Some(from) = from.upgrade() else { return };
    let Some((to, to_window, at)) = window_under(&from, screen, cx) else {
        let _ = from_window.update(cx, |_, window, cx| from.update(cx, |from, cx| from.detach_tab(view, window, cx)));
        return;
    };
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
        assert_eq!(landing(0, 2), 1);
        assert_eq!(landing(2, 0), 0);
        assert_eq!(landing(1, 1), 1);
        assert_eq!(landing(1, 2), 1);
    }
}
