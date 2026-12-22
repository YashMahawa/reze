//! The small popups of the header, the tabs and the side pane, as GTK's
//! popovers: the note menu under its button (`chrome.rs` `action_menu`), a
//! context menu at the pointer (`recent.rs` `row_menu`, `workspace.rs`
//! `entry_menu`), one centred under it (`tabs.rs` `connect_tab_menu`) and a name prompt
//! (`workspace.rs` `ask_name`). One at a time; Esc or a press outside
//! closes it, and focus goes back where it was.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{anchored, div, point, px, Anchor, AnyElement, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight, MouseButton, Pixels, Point, SharedString, Subscription, Window};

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
    icon: Option<&'static str>,
    keys: Option<String>,
    disabled: bool,
    run: Run,
}

impl Item {
    pub(super) fn new(id: &'static str, label: impl Into<SharedString>, run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Self {
        Self { id, label: label.into(), section: false, icon: None, keys: None, disabled: false, run: Rc::new(run) }
    }

    pub(super) fn section(mut self) -> Self {
        self.section = true;
        self
    }

    pub(super) fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }

    pub(super) fn keys(mut self, keys: String) -> Self {
        self.keys = Some(keys).filter(|keys| !keys.is_empty() && keys != "Disabled");
        self
    }

    pub(super) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Where a `gtk::Popover` set to open below hangs from its button: centred
/// on it, 6 px under it (`action_menu`'s offset).
fn under(button: Bounds<Pixels>) -> Point<Pixels> {
    point(button.origin.x + button.size.width / 2.0, button.origin.y + button.size.height + px(6.0))
}

pub(super) struct Popup {
    at: Point<Pixels>,
    /// `at` is the popup's top centre (a popover below), not its top left
    /// corner (a context menu at the pointer).
    centred: bool,
    body: Body,
    focus: FocusHandle,
    prior: Option<FocusHandle>,
}

enum Body {
    Menu(Vec<Item>),
    /// The header's note menu, closed by the note's counts.
    Note(Vec<Item>, SharedString),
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
        self.open_popup(at, false, Body::Menu(items), window, cx);
    }

    /// A menu centred under the point, as a popover with no start alignment.
    pub(super) fn open_menu_below(&mut self, at: Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(at, true, Body::Menu(items), window, cx);
    }

    /// The note menu under its header button.
    pub(super) fn open_note_menu(&mut self, button: Bounds<Pixels>, items: Vec<Item>, counts: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(under(button), true, Body::Note(items, counts), window, cx);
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
        self.open_popup(at, true, body, window, cx);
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

    fn open_popup(&mut self, at: Point<Pixels>, centred: bool, body: Body, window: &mut Window, cx: &mut Context<Self>) {
        // A popup replacing another keeps the first one's way back.
        let prior = match self.popup.take() {
            Some(old) => old.prior,
            None => window.focused(cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.popup = Some(Popup { at, centred, body, focus, prior });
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

    /// One menu row: GTK's `popover.menu modelbutton`, or the taller
    /// `.menu-row` of the note menu with its icon and keys.
    fn menu_row(item: &Item, p: &Palette, note: bool, cx: &mut Context<Self>) -> gpui::Div {
        let run = item.run.clone();
        let hover = p.surface_high;
        let row = div()
            .id(item.id)
            .ui_row()
            .items_center()
            .gap(px(12.0))
            .h(px(if note { 44.0 } else { 40.0 }))
            .px(px(14.0))
            .rounded(px(if note { 14.0 } else { 12.0 }))
            .whitespace_nowrap()
            .when(note, |d| d.text_size(crate::theme::ui(16.0)).font_weight(FontWeight(500.0)))
            .when_some(item.icon, |d, name| d.child(crate::chrome::icon(name, 20.0).text_color(if item.disabled { Palette::alpha(p.text, 0.4) } else { p.text })))
            .child(div().flex_1().child(item.label.clone()))
            .when_some(item.keys.clone(), |d, keys| d.child(div().flex_none().text_size(crate::theme::ui(15.0)).text_color(p.muted).child(keys)));
        let row = if item.disabled {
            row.text_color(Palette::alpha(p.text, 0.4)).into_any_element()
        } else {
            row.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .key_focus(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_popup(window, cx);
                    run(this, window, cx);
                }))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .when(item.section, |d| d.child(div().h(px(1.0)).mx(px(6.0)).my(px(4.0)).bg(Palette::alpha(p.outline, 0.7))))
            .child(row)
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
            .p(px(8.0))
            .min_w(px(210.0))
            .rounded(px(19.0))
            .border_1()
            .border_color(p.outline)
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
            Body::Menu(items) => panel.children(items.iter().map(|item| Self::menu_row(item, &p, false, cx))),
            Body::Note(items, counts) => panel
                // As GTK's popover: this wide, or wider for its longest row.
                .min_w(px(268.0))
                .rounded(px(23.0))
                .gap(px(2.0))
                .children(items.iter().map(|item| Self::menu_row(item, &p, true, cx)))
                .child(
                    div()
                        .mt(px(4.0))
                        .px(px(12.0))
                        .pt(px(10.0))
                        .pb(px(4.0))
                        .border_t_1()
                        .border_color(p.outline)
                        .text_size(crate::theme::ui(15.0))
                        .text_color(p.muted)
                        .child(counts.clone()),
                ),
        };
        let (radius, tint) = match &popup.body {
            Body::Name { .. } => (24.0, p.glass_high()),
            Body::Note(..) => (23.0, p.glass_low()),
            Body::Menu(_) => (19.0, p.glass_low()),
        };
        let panel = crate::glass::frosted(panel, radius, tint, crate::glass::menu_alpha(p.dark)).shadow(Palette::drop_shadow(10.0, 30.0, 0.38));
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
                .child(
                    anchored()
                        .anchor(if popup.centred { Anchor::TopCenter } else { Anchor::TopLeft })
                        .position(popup.at)
                        .snap_to_window_with_margin(px(8.0))
                        .child(panel),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_menu_hangs_under_the_middle_of_its_button() {
        let button = Bounds::new(point(px(900.0), px(12.0)), gpui::size(px(44.0), px(44.0)));
        assert_eq!(under(button), point(px(922.0), px(62.0)));
    }

    #[test]
    fn names_stay_inside_their_folder() {
        assert!(valid_name("Week 2.md"));
        for name in ["", ".", "..", "a/b"] {
            assert!(!valid_name(name), "{name}");
        }
    }
}
