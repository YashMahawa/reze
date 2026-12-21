//! The small popups of the tabs and the side pane, as GTK's popovers: a
//! context menu at the pointer (`recent.rs` `row_menu`, `workspace.rs`
//! `entry_menu`, `tabs.rs` `connect_tab_menu`) and a name prompt
//! (`workspace.rs` `ask_name`). One at a time; Esc or a press outside
//! closes it, and focus goes back where it was.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{anchored, div, px, AnyElement, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight, MouseButton, Pixels, Point, SharedString, Subscription, Window};

use super::Workspace;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

type Done = Rc<dyn Fn(&mut Workspace, String, &mut Window, &mut Context<Workspace>)>;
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
    Name {
        title: SharedString,
        confirm: SharedString,
        field: Entity<TextField>,
        invalid: bool,
        done: Done,
        _events: Subscription,
    },
}

/// A name usable for one new file or folder (GTK's check).
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.chars().any(std::path::is_separator)
}

impl Workspace {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(at, Body::Menu(items), window, cx);
    }

    /// GTK's `ask_name`: a small name prompt where the menu opened.
    pub(super) fn ask_name(
        &mut self,
        at: Point<Pixels>,
        title: &'static str,
        initial: &str,
        confirm: &'static str,
        done: impl Fn(&mut Workspace, String, &mut Window, &mut Context<Workspace>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self.palette.clone();
        let stem = initial.rfind('.').filter(|at| *at > 0).unwrap_or(initial.len());
        let field = cx.new(|cx| {
            let mut field = TextField::new(title, cx);
            field.set_colors(p.text, p.muted, p.primary);
            field.set_text(initial, cx);
            field.select(0..stem, cx);
            field
        });
        let events = cx.subscribe_in(&field, window, |this: &mut Self, _, event: &FieldEvent, window, cx| match event {
            FieldEvent::Submit { .. } => this.submit_name(window, cx),
            FieldEvent::Escape => {
                this.close_popup(window, cx);
            }
            FieldEvent::Changed(_) => {
                if let Some(Popup { body: Body::Name { invalid, .. }, .. }) = &mut this.popup {
                    *invalid = false;
                    cx.notify();
                }
            }
            _ => {}
        });
        let focus = field.read(cx).focus_handle(cx);
        let body = Body::Name { title: title.into(), confirm: confirm.into(), field, invalid: false, done: Rc::new(done), _events: events };
        self.open_popup(at, body, window, cx);
        window.focus(&focus, cx);
    }

    fn submit_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Popup { body: Body::Name { field, invalid, done, .. }, .. }) = &mut self.popup else { return };
        let name = field.read(cx).text.trim().to_owned();
        if !valid_name(&name) {
            *invalid = true;
            cx.notify();
            return;
        }
        let done = done.clone();
        self.close_popup(window, cx);
        done(self, name, window, cx);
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
            Body::Name { title, confirm, field, invalid, .. } => {
                let button = |id: &'static str, label: SharedString, filled: bool| {
                    div()
                        .id(id)
                        .h(px(40.0))
                        .px(px(20.0))
                        .ui_row()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight(600.0))
                        .when(filled, |d| d.bg(p.primary).text_color(p.on_primary))
                        .when(!filled, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.08))))
                        .child(label)
                        .key_focus(p.primary)
                };
                panel
                    .p(px(16.0))
                    .gap(px(10.0))
                    .rounded(px(24.0))
                    .bg(p.surface_high)
                    .w(px(300.0))
                    .child(div().font_weight(FontWeight(650.0)).child(title.clone()))
                    .child(
                        div()
                            .ui_row()
                            .items_center()
                            .h(px(44.0))
                            .px(px(12.0))
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(if *invalid { gpui::Hsla::from(gpui::rgb(0xe5534b)) } else { p.outline })
                            .when(*invalid, |d| d.border_2())
                            .child(field.clone()),
                    )
                    .child(
                        div()
                            .ui_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(button("name-cancel", crate::i18n::tr("Cancel").into(), false).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.close_popup(window, cx);
                            })))
                            .child(button("name-confirm", confirm.clone(), true).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit_name(window, cx)))),
                    )
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_their_folder() {
        assert!(valid_name("Week 2.md"));
        for name in ["", ".", "..", "a/b"] {
            assert!(!valid_name(name), "{name}");
        }
    }
}
