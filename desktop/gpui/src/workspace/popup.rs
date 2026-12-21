//! The small popups of the tabs and the side pane, as GTK's popovers: a
//! context menu at the pointer (`recent.rs` `row_menu`, `workspace.rs`
//! `entry_menu`, `tabs.rs` `connect_tab_menu`) and a name prompt
//! (`workspace.rs` `ask_name`). One at a time; Esc or a press outside
//! closes it, and focus goes back where it was.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{anchored, div, px, AnyElement, ClickEvent, Context, FocusHandle, FontWeight, MouseButton, Pixels, Point, SharedString, Window};

use super::Workspace;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use crate::palette::Palette;

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

pub(super) struct Item {
    id: &'static str,
    label: SharedString,
    /// A rule above it (GTK's menu sections).
    section: bool,
    run: Run,
}

impl Item {
    pub(super) fn new(id: &'static str, label: impl Into<SharedString>, run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Self {
        Self { id, label: label.into(), section: false, run: Rc::new(run) }
    }

    pub(super) fn section(mut self) -> Self {
        self.section = true;
        self
    }
}

pub(super) struct Popup {
    at: Point<Pixels>,
    body: Body,
    focus: FocusHandle,
    prior: Option<FocusHandle>,
}

enum Body {
    Menu(Vec<Item>),
}

impl Workspace {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(at, Body::Menu(items), window, cx);
    }

    fn open_popup(&mut self, at: Point<Pixels>, body: Body, window: &mut Window, cx: &mut Context<Self>) {
        // A popup replacing another keeps the first one's way back.
        let prior = match self.popup.take() {
            Some(old) => old.prior,
            None => window.focused(cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.popup = Some(Popup { at, body, focus, prior });
        cx.notify();
    }

    /// True when there was a popup to close.
    pub(super) fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.popup.take() else { return false };
        match popup.prior {
            Some(prior) => window.focus(&prior, cx),
            None => self.focus_note(window, cx),
        }
        cx.notify();
        true
    }

    pub(super) fn popup_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette.clone();
        let popup = self.popup.as_ref()?;
        let panel = div()
            .id("popup")
            .track_focus(&popup.focus)
            .occlude()
            .flex()
            .flex_col()
            .p(px(6.0))
            .min_w(px(210.0))
            .rounded(px(19.0))
            .bg(p.surface_low)
            .border_1()
            .border_color(Palette::alpha(p.outline, 0.7))
            .shadow_lg()
            .text_color(p.text)
            .text_size(crate::theme::ui(15.0))
            // A press inside is not a press outside.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        let panel = match &popup.body {
            Body::Menu(items) => panel.children(items.iter().map(|item| {
                let run = item.run.clone();
                let row = div()
                    .id(item.id)
                    .ui_row()
                    .items_center()
                    .h(px(36.0))
                    .px(px(14.0))
                    .rounded(px(13.0))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .font_weight(FontWeight(500.0))
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
                    .child(item.label.clone())
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_popup(window, cx);
                        run(this, window, cx);
                    }));
                div()
                    .flex()
                    .flex_col()
                    .when(item.section, |d| d.child(div().h(px(1.0)).mx(px(8.0)).my(px(4.0)).bg(Palette::alpha(p.outline, 0.6))))
                    .child(row)
            })),
        };
        Some(
            div()
                .id("popup-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    window.prevent_default();
                    this.close_popup(window, cx);
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| {
                    this.close_popup(window, cx);
                }))
                .child(anchored().position(popup.at).snap_to_window_with_margin(px(8.0)).child(panel))
                .into_any_element(),
        )
    }
}
