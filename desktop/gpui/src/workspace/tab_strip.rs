//! The tab strip (GTK's `tabs.rs`): pill tabs, the path on hover, a dot on
//! a background tab whose file changed on disk under unsaved edits, and the
//! right-click menu.

use gpui::prelude::*;
use gpui::{div, px, svg, AnyElement, ClickEvent, Context, Entity, MouseButton, MouseDownEvent, SharedString, Window};

use super::popup::Item;
use super::tab_drag::DraggedTab;
use super::Workspace;
use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::{tr, UiLayout};
use crate::note_view::NoteView;
use crate::palette::Palette;

/// GTK's `tab_tip`: where the note lives, and a conflict when there is one.
fn tab_tip(place: &str, conflicted: bool) -> String {
    if conflicted {
        format!("{}\n{place}", tr("Changed on disk while you were editing. Open the tab to reload or keep your version."))
    } else {
        place.to_owned()
    }
}

impl Workspace {
    /// A note's conflict came or went: its tab's dot follows.
    pub(super) fn follow_conflict(&mut self, view: &Entity<NoteView>, cx: &mut Context<Self>) {
        let id = view.entity_id();
        let changed = if view.read(cx).conflict.is_some() { self.conflicted.insert(id) } else { self.conflicted.remove(&id) };
        if changed {
            cx.notify();
        }
    }

    pub(super) fn tab_strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        // GTK's `reveal_tab`: a newly shown tab scrolls into sight. A wheel
        // over the strip already scrolls it sideways in GPUI.
        let shown = self.current().map(Entity::entity_id);
        if shown != self.revealed_tab {
            self.revealed_tab = shown;
            if shown.is_some() {
                self.tab_scroll.scroll_to_item(self.active);
            }
        }
        let mut strip = div().id("tabs").named(gpui::Role::TabList, tr("Open notes")).ui_row().min_w(px(0.0)).items_center().gap(px(8.0)).h_full().overflow_x_scroll().track_scroll(&self.tab_scroll);
        let mark = || div().flex_none().w(px(4.0)).h(px(36.0)).rounded_full().bg(p.primary);
        let incoming = self.incoming.map(|at| at.min(self.tabs.len()));
        for (index, tab) in self.tabs.iter().enumerate() {
            if incoming == Some(index) {
                strip = strip.child(mark());
            }
            let view = tab.read(cx);
            let active = index == self.active;
            let conflicted = view.conflict.is_some();
            let title = if view.dirty() { format!("{} •", view.title()) } else { view.title() };
            let place = view.path.as_ref().map_or_else(|| view.title(), |path| path.display().to_string());
            let tip = SharedString::from(tab_tip(&place, conflicted));
            let menu = tab.clone();
            let drag = DraggedTab { view: tab.clone(), title: SharedString::from(title.clone()), ink: p.on_secondary_container, fill: p.secondary_container, home: None };
            let weak = cx.entity().downgrade();
            strip = strip.child(
                div()
                    // Keyed by the note, not its place: hover state (and the path
                    // shown) must move with a dragged tab.
                    .id(("tab", tab.entity_id())).flex_none().max_w(px(290.0))
                    .named(gpui::Role::Tab, title.clone())
                    .aria_selected(active)
                    .ui_row()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(44.0))
                    .ui_padding(px(28.0), px(12.0))
                    .min_w(px(180.0))
                    .justify_between()
                    .rounded_full()
                    .when(active, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
                    .when(!active, |d| d.text_color(p.text).hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                    .cursor_pointer()
                    .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone())).into())
                    .key_focus_keeping(p.primary)
                    .on_drag(drag, move |drag, _, window, cx| {
                        let _ = weak.update(cx, |this, _| this.dragging = (!this.modal_open()).then(|| drag.view.clone()));
                        let home = Some(window.window_handle().window_id());
                        cx.new(|_| DraggedTab { home, ..drag.clone() })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.activate(index, window, cx)))
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.tab_menu(menu.clone(), event.position, window, cx);
                    }))
                    .child(div().min_w(px(0.0)).truncate().text_size(crate::theme::ui(16.0)).child(title))
                    // The active tab shows the banner instead of the dot.
                    .when(conflicted && !active, |d| {
                        let red = gpui::Hsla::from(gpui::rgb(0xd0473c));
                        d.child(div().flex_none().size(px(8.0)).rounded_full().bg(red))
                    })
                    .child(
                        div()
                            .id(("close-tab", tab.entity_id())).flex_none()
                            .named(gpui::Role::Button, tr("Close note tab"))
                            .size(px(28.0))
                            .ui_row()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
                            .child(svg().path("icons/X.svg").size(px(16.0)).text_color(if active { p.on_secondary_container } else { p.text }))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(index, window, cx)
                            })),
                    ),
            );
        }
        if incoming == Some(self.tabs.len()) {
            strip = strip.child(mark());
        }
        div().ui_row().items_center().gap(px(8.0)).h(px(48.0)).flex_none().px(px(18.0)).bg(p.surface)
            .when(incoming.is_some(), |d| d.bg(p.secondary_container.opacity(0.45)))
            .on_drop(cx.listener(|this, drag: &DraggedTab, window, cx| this.drop_tab(drag, window, cx)))
            .child(strip)
            .child(crate::chrome::icon_button("new-tab", "Plus", tr("New note"), &p, crate::chrome::act(cx, |this, window, cx| this.new_note(window, cx))))
            .into_any_element()
    }

    fn tab_menu(&mut self, view: Entity<NoteView>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let item = Item::new("tab-detach", tr("Move to new window"), move |this, window, cx| {
            this.detach_tab(view.clone(), window, cx);
        });
        self.open_menu_below(at, vec![item], window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conflicted_tab_says_so_in_its_tip() {
        assert_eq!(tab_tip("/n/a.md", false), "/n/a.md");
        assert!(tab_tip("/n/a.md", true).ends_with("\n/n/a.md"));
    }
}
