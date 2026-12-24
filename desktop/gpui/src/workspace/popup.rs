//! The small popups of the header, the tabs and the side pane, as GTK's
//! popovers: the note menu under its button (`chrome.rs` `action_menu`), a
//! context menu at the pointer (`recent.rs` `row_menu`, `workspace.rs`
//! `entry_menu`), one centred under it (`tabs.rs` `connect_tab_menu`) and a name prompt
//! (`workspace.rs` `ask_name`). One at a time; Esc or a press outside
//! closes it, and focus goes back where it was.

use crate::a11y::Named;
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
    /// Lit, as the format the caret is in.
    checked: bool,
    /// An icon tile named by its tooltip, several to a row.
    tile: bool,
    run: Run,
}

impl Item {
    pub(super) fn new(id: &'static str, label: impl Into<SharedString>, run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Self {
        Self { id, label: label.into(), section: false, icon: None, keys: None, disabled: false, checked: false, tile: false, run: Rc::new(run) }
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

    pub(super) fn tile(mut self) -> Self {
        self.tile = true;
        self
    }

    pub(super) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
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
    /// `at` is its bottom left corner: it opens upward.
    up: bool,
    /// The row the arrow keys are on.
    cursor: Option<usize>,
    body: Body,
    focus: FocusHandle,
    prior: Option<FocusHandle>,
    serial: u64,
    /// Closed, and only fading out: it takes no more input.
    leaving: bool,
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

    /// A menu standing on the point, opening upward.
    pub(super) fn open_menu_above(&mut self, at: Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(at, false, Body::Menu(items), window, cx);
        if let Some(popup) = &mut self.popup {
            popup.up = true;
        }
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
        let prior = match self.popup.take().filter(|old| !old.leaving) {
            Some(old) => old.prior,
            None => window.focused(cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.popup = Some(Popup { at, centred, up: false, cursor: None, body, focus, prior, serial: crate::menu::serial(), leaving: false });
        cx.notify();
    }

    /// The menu's rows, if a menu is up.
    fn menu_items(&self) -> Option<&[Item]> {
        match &self.popup.as_ref().filter(|popup| !popup.leaving)?.body {
            Body::Menu(items) | Body::Note(items, _) => Some(items),
            Body::Name { .. } => None,
        }
    }

    fn menu_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(open): Option<Vec<bool>> = self.menu_items().map(|items| items.iter().map(|item| !item.disabled).collect()) else { return };
        let count = open.len();
        let Some(popup) = self.popup.as_mut() else { return };
        let mut at = popup.cursor.unwrap_or(if down { count.saturating_sub(1) } else { 0 });
        for _ in 0..count {
            at = if down { (at + 1) % count } else { (at + count - 1) % count };
            if open[at] {
                popup.cursor = Some(at);
                break;
            }
        }
        cx.notify();
    }

    fn menu_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.popup.as_ref().and_then(|popup| popup.cursor) else { return };
        let Some(run) = self.menu_items().and_then(|items| items.get(at)).map(|item| item.run.clone()) else { return };
        if self.close_popup(window, cx) {
            run(self, window, cx);
        }
    }

    /// True when there was a popup to close. It fades out after its focus
    /// has gone back.
    pub(super) fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.popup.as_mut().filter(|popup| !popup.leaving) else { return false };
        popup.leaving = true;
        let serial = popup.serial;
        let prior = popup.prior.take();
        if crate::theme::expressive() {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(crate::menu::OUT_MS)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.popup.as_ref().is_some_and(|popup| popup.serial == serial) {
                        this.popup = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.popup = None;
        }
        match prior {
            Some(prior) => window.focus(&prior, cx),
            None => self.focus_note(window, cx),
        }
        cx.notify();
        true
    }

    /// The rows as cards, one per section.
    fn menu_cards(items: &[Item], cursor: Option<usize>, p: &Palette, cx: &mut Context<Self>) -> Vec<Vec<AnyElement>> {
        let mut groups: Vec<Vec<AnyElement>> = Vec::new();
        let mut tiles: Vec<AnyElement> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if item.section || groups.is_empty() {
                groups.push(Vec::new());
            }
            let run = item.run.clone();
            if item.tile {
                let text: SharedString = match item.keys.as_deref().filter(|keys| !keys.is_empty()) {
                    Some(keys) => format!("{} ({keys})", item.label).into(),
                    None => item.label.clone(),
                };
                let tile = div()
                    .id(item.id)
                    .named(gpui::Role::MenuItem, item.label.clone())
                    .w(px(62.0))
                    .h(px(44.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.0))
                    .cursor_pointer()
                    .bg(Palette::alpha(p.text, if cursor == Some(index) { 0.16 } else { 0.05 }))
                    .when(item.checked && cursor != Some(index), |d| d.bg(p.secondary_container))
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.12)))
                    .child(crate::chrome::icon(item.icon.unwrap_or("Plus"), 20.0).text_color(p.text))
                    .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(text.clone(), 4.0)).into())
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if this.close_popup(window, cx) {
                            run(this, window, cx);
                        }
                    }));
                tiles.push(tile.into_any_element());
                // The last tile closes the grid.
                if !items.get(index + 1).is_some_and(|next| next.tile) {
                    let grid = div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .p(px(6.0))
                        .child(div().px(px(6.0)).text_size(crate::theme::ui(12.0)).text_color(p.muted).child(crate::i18n::tr("Format")))
                        .child(div().flex().flex_wrap().gap(px(6.0)).w(px(266.0)).children(std::mem::take(&mut tiles)));
                    if let Some(group) = groups.last_mut() {
                        group.push(grid.into_any_element());
                    }
                }
                continue;
            }
            let row = crate::menu::row(item.id, item.label.clone(), item.icon, item.keys.clone(), !item.disabled, p);
            let row = row.when(cursor == Some(index), |d| d.bg(Palette::alpha(p.text, 0.16))).when(item.checked && cursor != Some(index), |d| d.bg(Palette::alpha(p.text, 0.1)));
            let row = if item.disabled {
                row.into_any_element()
            } else {
                row.key_focus(p.primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if this.close_popup(window, cx) {
                            run(this, window, cx);
                        }
                    }))
                    .into_any_element()
            };
            if let Some(group) = groups.last_mut() {
                group.push(row);
            }
        }
        groups
    }

    pub(super) fn popup_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette.clone();
        let popup = self.popup.as_ref()?;
        let (at, centred, up, serial, leaving, cursor) = (popup.at, popup.centred, popup.up, popup.serial, popup.leaving, popup.cursor);
        // A press inside is not a press outside.
        let guard = |panel: gpui::Stateful<gpui::Div>| {
            panel
                .track_focus(&popup.focus)
                .when(!leaving, |d| d.occlude())
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        };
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
                let panel = guard(div().id("popup"))
                    .flex()
                    .flex_col()
                    .p(px(16.0))
                    .gap(px(10.0))
                    .rounded(px(24.0))
                    .border_1()
                    .border_color(p.outline)
                    .text_color(p.text)
                    .text_size(crate::theme::ui(crate::theme::LABEL))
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
                    );
                crate::menu::moving(
                    div().child(crate::glass::frosted(panel, 24.0, p.glass_high(), crate::glass::menu_alpha(p.dark)).shadow(Palette::drop_shadow(10.0, 30.0, 0.38))),
                    serial,
                    leaving,
                )
            }
            Body::Menu(items) => {
                let cards = crate::menu::stack(Self::menu_cards(items, cursor, &p, cx), &p);
                // Up and Down walk the rows.
                let panel = guard(cards.id("popup"))
                    .key_context("Menu")
                    .on_action(cx.listener(|this, _: &crate::actions::FormatPrevious, _, cx| this.menu_step(false, cx)))
                    .on_action(cx.listener(|this, _: &crate::actions::FormatNext, _, cx| this.menu_step(true, cx)))
                    .on_action(cx.listener(|this, _: &crate::actions::FormatActivate, window, cx| this.menu_run(window, cx)));
                crate::menu::moving(panel.min_w(px(if items.iter().any(|item| item.id.starts_with("format-h") || item.id == "format-bullets") { 330.0 } else if items.iter().any(|item| item.id.starts_with("format-")) { 290.0 } else { 260.0 })), serial, leaving)
            }
            Body::Note(items, counts) => {
                let mut groups = Self::menu_cards(items, cursor, &p, cx);
                groups.push(vec![crate::menu::row("menu-counts", counts.clone(), Some("Info"), None, true, &p).cursor_default().into_any_element()]);
                crate::menu::moving(guard(crate::menu::stack(groups, &p).id("popup")).min_w(px(352.0)), serial, leaving)
            }
        };
        Some(
            div()
                .id("popup-backdrop")
                .absolute()
                .inset_0()
                .when(!leaving, |d| {
                    d.occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            window.prevent_default();
                            this.close_popup(window, cx);
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| {
                            this.close_popup(window, cx);
                        }))
                })
                .child(
                    anchored()
                        .anchor(if up { Anchor::BottomLeft } else if centred { Anchor::TopCenter } else { Anchor::TopLeft })
                        .position(at)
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
