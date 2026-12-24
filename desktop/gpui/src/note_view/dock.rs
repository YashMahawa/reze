//! The formatting dock: a pill at the bottom centre of the writing pane,
//! over the note. What doesn't fit goes into »; the chevron folds it into
//! a small round button. Menus open upward (the window's popups).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{div, point, px, AnyElement, Bounds, ClickEvent, Context, FocusHandle, MouseButton, Pixels, SharedString, Window};
use smd_document::editing::{Block, Formats};

use super::{NoteEvent, NoteView, Tool};
use crate::a11y::Named;
use crate::actions::{FormatActivate, FormatFirst, FormatLast, FormatLeave, FormatNext, FormatPrevious};
use crate::i18n::{tr, UiLayout};
use crate::palette::Palette;

/// The pill's height, its distance from the pane's bottom, and the space
/// the page keeps free under its last line and the caret for them.
const HEIGHT: f32 = 56.0;
const GAP_BELOW: f32 = 10.0;
pub(super) const COVER: f32 = HEIGHT + GAP_BELOW + 8.0;
/// Margins beside the pill and its own padding.
const SIDES: f32 = 2.0 * 10.0 + 2.0 * 8.0;
/// The hide button and the hairline before it.
const HIDE: f32 = 32.0 + 2.0;

const GAP: f32 = 2.0;
const DIVIDER: f32 = 17.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Heading,
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Link,
    NoteLink,
    List,
    Task,
    Quote,
    Math,
    Insert,
    More,
}

use Button::*;

/// The bar's order, group by group.
const GROUPS: [&[Button]; 4] = [&[Heading, Bold, Italic, Strike, Highlight, Code], &[Link, NoteLink], &[List, Task, Quote], &[Math, Insert]];
/// Once some are in », the common ones stand in this order.
const CROWDED: [Button; 13] = [Heading, Bold, Italic, Strike, Highlight, Code, List, Link, NoteLink, Task, Quote, Math, Insert];
/// Which go into » first.
const DROPPED: [Button; 11] = [Insert, Math, Quote, Task, NoteLink, Code, Highlight, Strike, Link, List, Heading];

/// What the bar shows: the buttons with their group dividers, and » 's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub shown: Vec<Button>,
    pub overflow: Vec<Button>,
    pub dividers: bool,
}

fn button_width(button: Button, crowded: bool) -> f32 {
    match button {
        Heading => if crowded { 50.0 } else { 56.0 },
        List if !crowded => 52.0,
        Insert => 52.0,
        _ => 40.0,
    }
}

impl Plan {
    pub(crate) fn width(&self) -> f32 {
        let crowded = !self.overflow.is_empty();
        let more = crowded.then_some(More);
        let buttons: f32 = self.shown.iter().copied().chain(more).map(|button| button_width(button, crowded) + GAP).sum();
        // Between the groups.
        buttons - GAP + if self.dividers { DIVIDER * (GROUPS.len() - 1) as f32 } else { 0.0 }
    }

    fn without(count: usize, dividers: bool) -> Self {
        let gone = &DROPPED[..count];
        let order: Vec<Button> = if count == 0 { GROUPS.concat() } else { CROWDED.to_vec() };
        let (overflow, shown): (Vec<Button>, Vec<Button>) = order.into_iter().partition(|button| gone.contains(button));
        Self { shown, overflow, dividers }
    }

    /// Everything, divided by group.
    pub(crate) fn full() -> Self {
        Self::without(0, true)
    }

    /// As much as fits in `room`, Bold and Italic staying longest.
    pub(crate) fn fit(room: f32) -> Self {
        let choices = std::iter::once(Self::full()).chain((0..=DROPPED.len()).map(|count| Self::without(count, false)));
        choices.into_iter().find(|plan| plan.width() <= room).unwrap_or_else(|| Self::without(DROPPED.len(), false))
    }

    /// Every button that can take the keyboard, in the bar's order.
    fn stops(&self) -> Vec<Button> {
        let mut stops = self.shown.clone();
        if !self.overflow.is_empty() {
            stops.push(More);
        }
        stops
    }
}

pub struct Dock {
    /// The keyboard's place while the buttons hold it (Alt+F10).
    pub focus: FocusHandle,
    index: usize,
    plan: Plan,
    anchors: Rc<RefCell<HashMap<Button, Bounds<Pixels>>>>,
}

impl Dock {
    pub(super) fn new(cx: &mut Context<NoteView>) -> Self {
        Self { focus: cx.focus_handle(), index: 0, plan: Plan::default(), anchors: Default::default() }
    }
}

/// The keys as a tip writes them, on this system.
fn keys(other: &'static str, mac: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

pub(crate) fn details(button: Button) -> (&'static str, &'static str, &'static str) {
    match button {
        Heading => ("Title", tr("Heading"), ""),
        Bold => ("Bold", tr("Bold"), keys("Ctrl+B", "⌘B")),
        Italic => ("Italic", tr("Italic"), keys("Ctrl+I", "⌘I")),
        Strike => ("Strikethrough", tr("Strikethrough"), keys("Ctrl+Shift+X", "⇧⌘X")),
        Highlight => ("Highlight", tr("Highlight"), keys("Ctrl+Shift+E", "⇧⌘E")),
        Code => ("InlineCode", tr("Inline code"), keys("Ctrl+E", "⌘E")),
        Link => ("Link", tr("Link"), keys("Ctrl+K", "⌘K")),
        NoteLink => ("NoteLink", tr("Link to note"), keys("Ctrl+Shift+K", "⇧⌘K")),
        List => ("BulletList", tr("List"), ""),
        Task => ("TaskBox", tr("Task"), keys("Ctrl+Shift+C", "⇧⌘C")),
        Quote => ("Quote", tr("Quote"), keys("Ctrl+Shift+Q", "⇧⌘.")),
        Math => ("Function", tr("Inline maths"), keys("Ctrl+Shift+M", "⇧⌘M")),
        Insert => ("AddCircle", tr("Insert"), ""),
        More => ("MoreTools", tr("More formatting"), ""),
    }
}

pub(crate) fn lit(button: Button, formats: Formats) -> bool {
    match button {
        Heading => formats.heading > 0,
        Bold => formats.bold,
        Italic => formats.italic,
        Strike => formats.strike,
        Highlight => formats.highlight,
        Code => formats.code,
        Link => formats.link,
        NoteLink => formats.note,
        List => formats.bullet || formats.numbered,
        Task => formats.task,
        Quote => formats.quote,
        Math => formats.math,
        Insert | More => false,
    }
}

pub(crate) fn tool(button: Button) -> Option<Tool> {
    Some(match button {
        Bold => Tool::Bold,
        Italic => Tool::Italic,
        Strike => Tool::Strike,
        Highlight => Tool::Highlight,
        Code => Tool::Code,
        Link => Tool::Link,
        NoteLink => Tool::NoteLink,
        Task => Tool::Block(Block::Task),
        Quote => Tool::Block(Block::Quote),
        Math => Tool::Math,
        Heading | List | Insert | More => return None,
    })
}

/// A tip that stands above its control when there is room below the
/// pointer, so it never covers the pill.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    move |window, cx| {
        let above = f32::from(window.viewport_size().height - window.mouse_position().y) > 64.0;
        cx.new(|_| crate::tooltip::Tooltip(text.clone(), if above { -74.0 } else { 4.0 })).into()
    }
}

fn with_keys(label: &str, keys: &str) -> SharedString {
    if keys.is_empty() { label.to_owned().into() } else { format!("{label} ({keys})").into() }
}

/// The key that hides or shows the dock, as tips and menus write it.
pub fn toggle_keys() -> &'static str {
    keys("Ctrl+Shift+D", "⇧⌘D")
}

impl NoteView {
    /// The buttons belong to a note being written, outside study full screen.
    fn dock_applies(&self, window: &Window) -> bool {
        self.editable() && !window.is_fullscreen()
    }

    /// The dock for the writing pane, and the room the page leaves it.
    pub(super) fn dock_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let applies = self.dock_applies(window);
        let open = crate::settings::format_buttons();
        self.editor.cover = if applies { COVER } else { 0.0 };
        if !applies {
            return None;
        }
        let p = self.palette.clone();
        let pill = div()
            .occlude()
            .ui_row()
            .items_center()
            .h(px(HEIGHT))
            .rounded_full()
            .bg(p.surface_high)
            .shadow(Palette::drop_shadow(6.0, 22.0, 0.34))
            .text_color(p.text);
        let content = if open {
            let width = f32::from(self.editor.viewport.size.width);
            // Before the pane is first painted, the window's width stands in.
            let width = if width > 0.0 { width } else { f32::from(window.viewport_size().width) };
            self.dock.plan = Plan::fit(width - SIDES - HIDE);
            pill.px(px(8.0)).child(self.dock_buttons(window, cx))
        } else {
            let tip_text = with_keys(tr("Show formatting buttons"), toggle_keys());
            pill.w(px(HEIGHT)).justify_center().child(
                div()
                    .id("format-dock-show")
                    .named(gpui::Role::Button, tr("Show formatting buttons"))
                    .size(px(44.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
                    .child(crate::chrome::icon("Title", 22.0).text_color(p.text))
                    .tooltip(tip(tip_text))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.toggle_dock(window, cx))),
            )
        };
        // Centred over the pane; only the pill itself takes the pointer.
        Some(div().absolute().left_0().right_0().bottom(px(GAP_BELOW)).flex().justify_center().child(content).into_any_element())
    }

    /// Hide or show the buttons: the Settings › Writing choice.
    pub(crate) fn toggle_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::set_flag(crate::settings::FORMAT_BUTTONS, !crate::settings::format_buttons());
        if self.dock.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// The window height the writing pane leaves clear of the dock.
    pub(crate) fn writing_floor(&self) -> f32 {
        let pane = &self.editor;
        f32::from(pane.viewport.bottom()) - pane.cover + 8.0
    }

    /// Alt+F10.
    pub(crate) fn focus_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock_applies(window) && crate::settings::format_buttons() {
            self.dock.index = 0;
            let focus = self.dock.focus.clone();
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    fn dock_buttons(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let plan = self.dock.plan.clone();
        let formats = self.formats();
        let tips = self.focus.is_focused(window) || self.dock.focus.is_focused(window);
        let focused = self.dock.focus.is_focused(window);
        let stops = plan.stops();
        let at = stops.get(self.dock.index.min(stops.len().saturating_sub(1))).copied();
        let crowded = !plan.overflow.is_empty();
        let divider = || div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(6.0)).bg(Palette::alpha(p.outline, 0.8));
        let mut row = div()
            .id("format-dock")
            .role(gpui::Role::Toolbar)
            .aria_label(tr("Formatting"))
            .key_context("FormatBar")
            .track_focus(&self.dock.focus)
            .ui_row()
            .items_center()
            .gap(px(GAP))
            .on_action(cx.listener(|view, _: &FormatPrevious, _, cx| view.dock_step(-1, cx)))
            .on_action(cx.listener(|view, _: &FormatNext, _, cx| view.dock_step(1, cx)))
            .on_action(cx.listener(|view, _: &FormatFirst, _, cx| view.dock_step(isize::MIN / 2, cx)))
            .on_action(cx.listener(|view, _: &FormatLast, _, cx| view.dock_step(isize::MAX / 2, cx)))
            .on_action(cx.listener(|view, _: &FormatLeave, window, cx| {
                window.focus(&view.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &FormatActivate, window, cx| {
                let stops = view.dock.plan.stops();
                if let Some(button) = stops.get(view.dock.index.min(stops.len().saturating_sub(1))).copied() {
                    view.press_dock(button, window, cx);
                }
            }));
        for button in stops.iter().copied() {
            if plan.dividers && GROUPS[1..].iter().any(|group| group.first() == Some(&button)) {
                row = row.child(divider());
            }
            let (icon, label, keys) = details(button);
            let on = lit(button, formats);
            let ring = focused && at == Some(button);
            let chevron = matches!(button, Button::Heading | Button::Insert) || button == Button::List && !crowded;
            let anchors = self.dock.anchors.clone();
            let ink = if on { p.on_secondary_container } else { p.text };
            let element = div()
                .id(("format", button as usize))
                .named(gpui::Role::Button, label)
                .aria_toggled(gpui::Toggled::from(on))
                .flex_none()
                .w(px(button_width(button, crowded)))
                .h(px(40.0))
                .ui_row()
                .items_center()
                .justify_center()
                .gap(px(1.0))
                .rounded_full()
                .cursor_pointer()
                .border_2()
                .border_color(if ring { p.primary } else { gpui::transparent_black() })
                .when(on, |d| d.bg(p.secondary_container))
                .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.08))))
                .child(crate::chrome::icon(icon, 22.0).text_color(ink))
                .when(chevron, |d| d.child(crate::chrome::icon("CaretDown", 12.0).text_color(ink)))
                .when(tips, |d| d.tooltip(tip(with_keys(label, keys))))
                // A press leaves the note its focus and selection.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| view.press_dock(button, window, cx)));
            row = row.child(
                div()
                    .flex_none()
                    .on_children_prepainted(move |bounds, _, _| {
                        if let Some(bounds) = bounds.first() {
                            anchors.borrow_mut().insert(button, *bounds);
                        }
                    })
                    .child(element),
            );
        }
        let hide = div()
            .id("format-dock-hide")
            .named(gpui::Role::Button, tr("Hide formatting buttons"))
            .flex_none()
            .w(px(28.0))
            .h(px(40.0))
            .ui_row()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
            .child(crate::chrome::icon("CaretDown", 16.0).text_color(p.muted))
            .tooltip(tip(with_keys(tr("Hide formatting buttons"), toggle_keys())))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.toggle_dock(window, cx)));
        row.child(div().flex_none().pl(px(2.0)).child(hide)).into_any_element()
    }

    fn dock_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.dock.plan.stops().len() as isize;
        if count > 0 {
            let at = (self.dock.index as isize).min(count - 1);
            // Arrows wrap; Home and End ask for far past the ends.
            self.dock.index = if by.abs() == 1 { (at + by).rem_euclid(count) } else { at.saturating_add(by).clamp(0, count - 1) } as usize;
            cx.notify();
        }
    }

    fn press_dock(&mut self, button: Button, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tool) = tool(button) {
            window.focus(&self.focus, cx);
            return self.format(tool, cx);
        }
        let Some(bounds) = self.dock.anchors.borrow().get(&button).copied() else { return };
        // The menu's bottom left corner, above the pill.
        let at = point(bounds.origin.x, bounds.origin.y - px(14.0));
        cx.emit(NoteEvent::FormatMenu(button, at, self.dock.plan.overflow.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_leave_for_the_overflow_in_their_order() {
        use Button::*;
        assert_eq!(Plan::fit(1000.0), Plan::full());
        assert!(Plan::full().overflow.is_empty());
        let core = Plan::without(8, false);
        assert_eq!(core.shown, [Heading, Bold, Italic, List, Link]);
        assert_eq!(Plan::fit(core.width()), core);
        assert_eq!(Plan::fit(0.0).shown, [Bold, Italic]);
    }
}
