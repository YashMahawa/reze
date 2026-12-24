//! The side pane: a rail of places (Files, Contents, Recent, Search), New
//! at its top and New window at its foot, then the list of the chosen one.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{div, px, Animation, AnimationExt, AnyElement, ClickEvent, Context, FontWeight, SharedString, Window};

use super::{SidebarTab, Workspace};
use crate::a11y::Named;
use crate::actions::NewWindow;
use crate::focus_ring::KeyFocus;
use crate::i18n::{tr, UiLayout};
use crate::palette::Palette;

pub(super) const RAIL: f32 = 80.0;

fn tip(text: &'static str) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| crate::tooltip::Tooltip(text.into(), 4.0)).into()
}

impl Workspace {
    pub(super) fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let body = match self.sidebar_tab {
            SidebarTab::Folder => self.folder_list(window, cx),
            SidebarTab::Contents => {
                let list = self.contents_list(window, cx);
                self.titled_list(tr("Contents"), None, list, &p)
            }
            SidebarTab::Recent => self.recent_list(cx),
        };
        // A newly chosen list fades in, sliding 8 px.
        if self.side_shown.0 != self.sidebar_tab {
            self.side_shown = (self.sidebar_tab, self.side_shown.1 + 1);
        }
        let turn = self.side_shown.1;
        let body = div().size_full().relative().child(body);
        let body = if turn > 0 && crate::theme::expressive() {
            let way = if crate::i18n::rtl() { -8.0 } else { 8.0 };
            body.with_animation(("side-in", u64::from(turn)), Animation::new(Duration::from_millis(150)).with_easing(crate::motion::emphasized_decelerate), move |body, delta| {
                body.opacity(delta).left(px(way * (1.0 - delta)))
            })
            .into_any_element()
        } else {
            body.into_any_element()
        };
        div()
            .relative()
            .size_full()
            .when(crate::i18n::rtl(), |d| d.text_right())
            .ui_row()
            .bg(p.surface)
            .when_some(p.artwork.sidebar.as_ref(), |d, layer| d.child(layer.backdrop(p.surface)))
            .ui_divider()
            .border_color(Palette::alpha(p.outline, 0.6))
            .child(self.rail(&p, cx))
            .child(div().flex_1().min_w(px(0.0)).h_full().pt(px(12.0)).pl(px(8.0)).pr(px(8.0)).pb(px(8.0)).child(body))
            .child(self.resize_handle())
            .into_any_element()
    }

    /// A list under its name, with what acts on the whole list beside it.
    pub(super) fn titled_list(&self, title: impl Into<SharedString>, actions: Option<AnyElement>, list: AnyElement, p: &Palette) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex_none()
                    .ui_row()
                    .items_center()
                    .gap(px(2.0))
                    .h(px(40.0))
                    .child(div().flex_1().min_w(px(0.0)).px(px(8.0)).truncate().text_size(crate::theme::ui(crate::theme::TITLE)).font_weight(FontWeight(700.0)).text_color(p.text).child(title.into()))
                    .children(actions),
            )
            .child(div().flex_1().min_h(px(0.0)).child(list))
            .into_any_element()
    }

    fn rail(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let item = |id: &'static str, icon: &'static str, label: &'static str, on: bool| {
            let ink = if on { p.on_secondary_container } else { p.muted };
            let hover = Palette::alpha(p.text, 0.08);
            div()
                .id(id)
                .named(gpui::Role::Tab, label)
                .aria_selected(on)
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .gap(px(3.0))
                .w_full()
                .cursor_pointer()
                .rounded(px(17.0))
                .group(id)
                .child(
                    div()
                        .ui_row()
                        .items_center()
                        .justify_center()
                        .w(px(56.0))
                        .h(px(34.0))
                        .rounded(px(17.0))
                        .when(on, |d| d.bg(p.secondary_container))
                        .when(!on, |d| d.group_hover(id, move |s| s.bg(hover)))
                        .child(crate::chrome::icon(icon, 24.0).text_color(ink)),
                )
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(crate::theme::ui(crate::theme::CAPTION))
                        .line_height(crate::theme::ui(18.0))
                        .font_weight(FontWeight(if on { 700.0 } else { 500.0 }))
                        .text_color(if on { p.text } else { p.muted })
                        .child(label),
                )
                .key_focus_keeping(p.primary)
        };
        let tab = self.sidebar_tab;
        let show = |wanted: SidebarTab| {
            crate::chrome::act(cx, move |this: &mut Self, _, cx| {
                this.sidebar_tab = wanted;
                cx.notify();
            })
        };
        div()
            .id("rail")
            .flex_none()
            .w(px(RAIL))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(16.0))
            .py(px(14.0))
            .px(px(4.0))
            .overflow_y_scroll()
            .bg(p.surface_low)
            .child(
                div()
                    .id("rail-new")
                    .named(gpui::Role::Button, tr("New note"))
                    .flex_none()
                    .mb(px(4.0))
                    .size(px(52.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .rounded(px(17.0))
                    .bg(p.primary)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .tooltip(tip(tr("New note")))
                    .child(crate::motion::pressable("rail-new", crate::chrome::icon("Plus", 24.0).text_color(p.on_primary), 0.0))
                    .key_focus(p.primary)
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        crate::motion::pressed("rail-new");
                        this.new_menu(event.position(), window, cx);
                        cx.notify();
                    })),
            )
            .child(item("rail-files", "FolderOpen", tr("Files"), tab == SidebarTab::Folder).on_click({
                let show = show(SidebarTab::Folder);
                move |_, window, cx| show(window, cx)
            }))
            .child(item("rail-contents", "Contents", tr("Contents"), tab == SidebarTab::Contents).on_click({
                let show = show(SidebarTab::Contents);
                move |_, window, cx| show(window, cx)
            }))
            .child(item("rail-recent", "History", tr("Recent"), tab == SidebarTab::Recent).on_click({
                let show = show(SidebarTab::Recent);
                move |_, window, cx| show(window, cx)
            }))
            .child(
                item("rail-search", "FolderSearch", tr("Search"), false)
                    .tooltip(tip(tr("Search across notes")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_folder_search(window, cx))),
            )
            .child(div().flex_1())
            .child(
                item("rail-window", "NewWindow", tr("Window"), false)
                    .tooltip(tip(tr("New window")))
                    .on_click(|_, _, cx| cx.dispatch_action(&NewWindow)),
            )
            .into_any_element()
    }
}
