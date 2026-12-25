//! The tab strip (GTK's `tabs.rs`): pill tabs, the path on hover, a dot on
//! a background tab whose file changed on disk under unsaved edits, and the
//! right-click menu.

use gpui::prelude::*;
use gpui::{div, px, svg, AnyElement, ClickEvent, Context, Entity, MouseButton, MouseDownEvent, SharedString, Window};

use super::popup::Item;
use super::tab_drag::{DraggedTab, ARRIVAL};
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

    pub(super) fn tab_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
        let mut strip = div().id("tabs").named(gpui::Role::TabList, tr("Open notes")).ui_row().min_w(px(0.0)).items_center().gap(px(4.0)).h_full().overflow_x_scroll().track_scroll(&self.tab_scroll);
        // Glide every tab towards its place; an arriving one opens a space.
        let elapsed = self.tab_motion.frame.elapsed().as_secs_f32().min(0.05);
        self.tab_motion.frame = std::time::Instant::now();
        let keep = if crate::theme::expressive() { (-elapsed * 20.0).exp() } else { 0.0 };
        let side = if crate::i18n::rtl() { -1.0 } else { 1.0 };
        let mut moving = false;
        let incoming = self.incoming.map(|at| at.min(self.tabs.len()));
        for (index, tab) in self.tabs.iter().enumerate() {
            let target = if incoming.is_some_and(|at| index >= at) { side * ARRIVAL } else { 0.0 };
            let id = tab.entity_id();
            let mut shift = self.tab_motion.shift.get(&id).copied().unwrap_or(0.0);
            shift = target + (shift - target) * keep;
            if (shift - target).abs() < 0.5 {
                shift = target;
            } else {
                moving = true;
            }
            self.tab_motion.shift.insert(id, shift);
            // The held tab's place stays empty: it is under the pointer.
            let held = self.dragging.as_ref() == Some(tab);
            let view = tab.read(cx);
            let active = index == self.active;
            let conflicted = view.conflict.is_some();
            let title = if view.dirty() { format!("{} •", view.title()) } else { view.title() };
            let place = view.path.as_ref().map_or_else(|| view.title(), |path| path.display().to_string());
            let tip = SharedString::from(tab_tip(&place, conflicted));
            let menu = tab.clone();
            // A light theme's container colour all but vanishes into its bar.
            let (pill, pill_ink) = if p.surface.l > 0.5 {
                (p.surface.blend(Palette::alpha(p.primary, 0.3)), p.text)
            } else {
                (p.secondary_container, p.on_secondary_container)
            };
            let drag = DraggedTab { view: tab.clone(), title: SharedString::from(title.clone()), ink: pill_ink, fill: pill, home: None, grab: 0.0 };
            let weak = cx.entity().downgrade();
            strip = strip.child(
                div()
                    // Keyed by the note, not its place: hover state (and the path
                    // shown) must move with a dragged tab.
                    .id(("tab", tab.entity_id())).flex_none().max_w(px(290.0))
                    .relative()
                    .left(px(shift))
                    .when(held, |d| d.opacity(0.0))
                    .named(gpui::Role::Tab, title.clone())
                    .aria_selected(active)
                    .ui_row()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(44.0))
                    .ui_padding(px(20.0), px(9.0))
                    .min_w(px(96.0))
                    .justify_between()
                    .rounded_full()
                    .when(active, |d| d.bg(pill).text_color(pill_ink))
                    .when(!active, |d| d.text_color(p.muted).hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                    .cursor_pointer()
                    .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone(), 4.0)).into())
                    .key_focus_keeping(p.primary)
                    .on_drag(drag, move |drag, grab, window, cx| {
                        let grab = f32::from(grab.x);
                        let _ = weak.update(cx, |this, cx| {
                            this.dragging = (!this.modal_open()).then(|| drag.view.clone());
                            this.tab_motion.hold(grab);
                            this.watch_drag(window, cx);
                            cx.notify();
                        });
                        let home = Some(window.window_handle().window_id());
                        cx.new(|_| DraggedTab { home, grab, ..drag.clone() })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.activate(index, window, cx)))
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.tab_menu(menu.clone(), event.position, window, cx);
                    }))
                    .child(div().min_w(px(0.0)).truncate().text_size(crate::theme::ui(crate::theme::LABEL)).when(active, |d| d.font_weight(gpui::FontWeight(600.0))).child(title))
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
                            .child(svg().path("icons/X.svg").size(px(18.0)).text_color(if active { pill_ink } else { p.muted }))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(index, window, cx)
                            })),
                    ),
            );
        }
        // Room for the tabs that stepped aside.
        if incoming.is_some() {
            strip = strip.child(div().flex_none().w(px(ARRIVAL - 8.0)).h(px(36.0)));
        }
        self.tab_motion.drawn = self.tabs.iter().map(Entity::entity_id).collect();
        if moving {
            window.request_animation_frame();
        }
        div().ui_row().items_center().gap(px(4.0)).h_full().min_w(px(0.0))
            .rounded_full()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(incoming.is_some(), |d| d.bg(p.secondary_container.opacity(0.45)))
            .on_drop(cx.listener(|this, drag: &DraggedTab, window, cx| this.drop_tab(drag, window, cx)))
            .child(strip)
            .child(crate::chrome::icon_button("new-tab", "Plus", tr("New note"), &p, crate::chrome::act(cx, |this, window, cx| this.new_note(window, cx))))
            .into_any_element()
    }

    fn tab_menu(&mut self, view: Entity<NoteView>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let item = Item::new("tab-detach", tr("Move to new window"), move |this, window, cx| {
            this.detach_tab(view.clone(), window, cx);
        })
        .icon("NewWindow");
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
