//! The formatting buttons in the tool bar, between Save and the zoom
//! slider: what fits, what goes into », their menus and their keyboard.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{div, point, px, AnyElement, Bounds, ClickEvent, Context, FocusHandle, Pixels, Point, SharedString, Window};
use smd_document::editing::{Block, Fence, Formats};

use super::popup::Item;
use super::Workspace;
use crate::a11y::Named;
use crate::actions::{FormatActivate, FormatFirst, FormatLast, FormatLeave, FormatNext, FormatPrevious};
use crate::i18n::{tr, UiLayout};
use crate::note_view::Tool;
use crate::palette::Palette;

/// Below this width (before the interface text size) only Bold, Italic and »
/// stay.
const TINY: f32 = 660.0;
const GAP: f32 = 2.0;
const DIVIDER: f32 = 17.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Button {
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
pub(super) struct Plan {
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
    pub(super) fn width(&self) -> f32 {
        let crowded = !self.overflow.is_empty();
        let more = crowded.then_some(More);
        let buttons: f32 = self.shown.iter().copied().chain(more).map(|button| button_width(button, crowded) + GAP).sum();
        // One before each group, the first too (after Save).
        buttons - GAP + if self.dividers { DIVIDER * (GROUPS.len() as f32) } else { 0.0 }
    }

    fn without(count: usize, dividers: bool) -> Self {
        let gone = &DROPPED[..count];
        let order: Vec<Button> = if count == 0 { GROUPS.concat() } else { CROWDED.to_vec() };
        let (overflow, shown): (Vec<Button>, Vec<Button>) = order.into_iter().partition(|button| gone.contains(button));
        Self { shown, overflow, dividers }
    }

    /// Everything, divided by group.
    pub(super) fn full() -> Self {
        Self::without(0, true)
    }

    /// The fewest a bar keeps before the zoom percentage, fullscreen and
    /// centre lock move to More: heading, bold, italic, list, link and ».
    pub(super) fn core() -> Self {
        Self::without(8, false)
    }

    /// As much as fits in `room`; `tiny` keeps Bold, Italic and ».
    pub(super) fn fit(room: f32, tiny: bool) -> Self {
        if tiny {
            return Self::without(DROPPED.len(), false);
        }
        let choices = std::iter::once(Self::full()).chain((0..DROPPED.len()).map(|count| Self::without(count, false)));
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

/// How the tool bar shares its width once it holds the formatting buttons:
/// the slider goes first, then buttons go into », and when not even the
/// common ones fit beside them the percentage, fullscreen and centre lock
/// move to More.
pub(super) fn share(slot: f32, slider: bool, slider_width: f32, middle: f32, tiny: bool) -> (bool, bool, Plan) {
    if !tiny && slider && Plan::full().width() + slider_width + middle <= slot {
        (true, false, Plan::full())
    } else if !tiny && Plan::core().width() + middle <= slot {
        (false, false, Plan::fit(slot - middle, false))
    } else {
        (false, true, Plan::fit(slot, tiny))
    }
}

pub(super) struct FormatBar {
    /// The keyboard's place while the buttons hold it (Alt+F10).
    pub focus: FocusHandle,
    pub index: usize,
    pub plan: Plan,
    anchors: Rc<RefCell<HashMap<Button, Bounds<Pixels>>>>,
}

impl FormatBar {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        Self { focus: cx.focus_handle(), index: 0, plan: Plan::default(), anchors: Default::default() }
    }
}

/// The keys as a tip writes them, on this system.
fn keys(other: &'static str, mac: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

fn details(button: Button) -> (&'static str, &'static str, &'static str) {
    match button {
        Heading => ("Title", tr("Heading"), ""),
        Bold => ("Bold", tr("Bold"), keys("Ctrl+B", "⌘B")),
        Italic => ("Italic", tr("Italic"), keys("Ctrl+I", "⌘I")),
        Strike => ("Strikethrough", tr("Strikethrough"), keys("Ctrl+Shift+X", "⇧⌘X")),
        Highlight => ("Highlight", tr("Highlight"), keys("Ctrl+Shift+E", "⇧⌘E")),
        Code => ("Code", tr("Inline code"), keys("Ctrl+E", "⌘E")),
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

fn lit(button: Button, formats: Formats) -> bool {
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

fn tool(button: Button) -> Option<Tool> {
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

impl Workspace {
    /// The buttons show while a note is being written and the setting is on.
    pub(super) fn formats_shown(&self, cx: &gpui::App) -> Option<Formats> {
        let view = self.current()?.read(cx);
        (crate::settings::format_buttons() && view.editable()).then(|| view.formats())
    }

    pub(super) fn format_buttons(&mut self, formats: Formats, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let plan = self.format_bar.plan.clone();
        let focused = self.format_bar.focus.is_focused(window);
        let stops = plan.stops();
        let at = stops.get(self.format_bar.index.min(stops.len().saturating_sub(1))).copied();
        let crowded = !plan.overflow.is_empty();
        let mut row = div()
            .id("format-bar")
            .role(gpui::Role::Toolbar)
            .aria_label(tr("Formatting"))
            .key_context("FormatBar")
            .track_focus(&self.format_bar.focus)
            .flex_1()
            .min_w(px(0.0))
            .ui_row()
            .items_center()
            .gap(px(GAP))
            .on_action(cx.listener(|this, _: &FormatPrevious, _, cx| this.format_step(-1, cx)))
            .on_action(cx.listener(|this, _: &FormatNext, _, cx| this.format_step(1, cx)))
            .on_action(cx.listener(|this, _: &FormatFirst, _, cx| this.format_step(isize::MIN / 2, cx)))
            .on_action(cx.listener(|this, _: &FormatLast, _, cx| this.format_step(isize::MAX / 2, cx)))
            .on_action(cx.listener(|this, _: &FormatLeave, window, cx| {
                this.focus_note(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FormatActivate, window, cx| {
                let stops = this.format_bar.plan.stops();
                if let Some(button) = stops.get(this.format_bar.index.min(stops.len().saturating_sub(1))).copied() {
                    this.press_format(button, window, cx);
                }
            }));
        for button in stops.iter().copied() {
            if plan.dividers && GROUPS.iter().any(|group| group.first() == Some(&button)) {
                // GAP on each side comes from the row.
                row = row.child(div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(6.0)).bg(p.outline));
            }
            let (icon, label, keys) = details(button);
            let tip: SharedString = if keys.is_empty() { label.into() } else { format!("{label} ({keys})").into() };
            let on = lit(button, formats);
            let ring = focused && at == Some(button);
            let chevron = matches!(button, Heading | Insert) || button == List && !crowded;
            let anchors = self.format_bar.anchors.clone();
            let ink = if on { p.on_secondary_container } else { p.text };
            let element = div()
                .id(("format", button as usize))
                .named(gpui::Role::Button, label)
                .aria_toggled(gpui::Toggled::from(on))
                .flex_none()
                .relative()
                .w(px(button_width(button, crowded)))
                .h(px(44.0))
                .ui_row()
                .items_center()
                .justify_center()
                .gap(px(1.0))
                .rounded(px(14.0))
                .cursor_pointer()
                .when(on, |d| d.bg(p.secondary_container))
                .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.08))))
                .child(crate::chrome::icon(icon, 22.0).text_color(ink))
                .when(chevron, |d| d.child(crate::chrome::icon("CaretDown", 12.0).text_color(ink)))
                .when(ring, |d| d.border_2().border_color(p.primary))
                .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone())).into())
                // A press leaves the note its focus and selection.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.press_format(button, window, cx)));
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
        row.into_any_element()
    }

    /// Alt+F10.
    pub(super) fn focus_formatting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.formats_shown(cx).is_some() {
            self.format_bar.index = 0;
            let focus = self.format_bar.focus.clone();
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    fn format_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.format_bar.plan.stops().len() as isize;
        if count > 0 {
            let at = (self.format_bar.index as isize).min(count - 1);
            // Arrows wrap; Home and End ask for far past the ends.
            self.format_bar.index = if by.abs() == 1 { (at + by).rem_euclid(count) } else { at.saturating_add(by).clamp(0, count - 1) } as usize;
            cx.notify();
        }
    }

    fn apply_format(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_note(window, cx);
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.format(tool, cx));
        }
        cx.notify();
    }

    fn press_format(&mut self, button: Button, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tool) = tool(button) {
            return self.apply_format(tool, window, cx);
        }
        let Some(bounds) = self.format_bar.anchors.borrow().get(&button).copied() else { return };
        let at = point(bounds.origin.x, bounds.origin.y + bounds.size.height + px(6.0));
        let items = match button {
            Heading => self.heading_items(cx),
            List => self.list_items(cx),
            Insert => self.insert_items(),
            _ => self.overflow_items(at, cx),
        };
        self.open_menu(at, items, window, cx);
    }

    fn item(&self, id: &'static str, icon: &'static str, label: &'static str, keys: &str, tool: Tool) -> Item {
        Item::new(id, label, move |this, window, cx| this.apply_format(tool, window, cx)).icon(icon).keys(keys.to_owned())
    }

    fn heading_items(&self, cx: &gpui::App) -> Vec<Item> {
        let level = self.formats_shown(cx).map_or(0, |formats| formats.heading);
        vec![
            self.item("format-h1", "H1", tr("Heading 1"), keys("Ctrl+Shift+1", "⌃⌘1"), Tool::Heading(1)).checked(level == 1),
            self.item("format-h2", "H2", tr("Heading 2"), keys("Ctrl+Shift+2", "⌃⌘2"), Tool::Heading(2)).checked(level == 2),
            self.item("format-h3", "H3", tr("Heading 3"), keys("Ctrl+Shift+3", "⌃⌘3"), Tool::Heading(3)).checked(level == 3),
            self.item("format-paragraph", "Pilcrow", tr("Paragraph"), keys("Ctrl+Shift+0", "⌃⌘0"), Tool::Heading(0)).section(),
        ]
    }

    fn list_items(&self, cx: &gpui::App) -> Vec<Item> {
        let formats = self.formats_shown(cx).unwrap_or_default();
        vec![
            self.item("format-bullets", "BulletList", tr("Bulleted list"), keys("Ctrl+Shift+L", "⇧⌘L"), Tool::Block(Block::Bullet)).checked(formats.bullet),
            self.item("format-numbers", "NumberList", tr("Numbered list"), "", Tool::Block(Block::Numbered)).checked(formats.numbered),
        ]
    }

    fn insert_items(&self) -> Vec<Item> {
        vec![
            self.item("format-table", "Table", tr("Table"), "", Tool::Table),
            self.item("format-callout", "Info", tr("Callout"), "", Tool::Fence(Fence::Callout)),
            self.item("format-code-block", "CodeBlock", tr("Code block"), "", Tool::Fence(Fence::Code)),
            self.item("format-maths-block", "Sigma", tr("Maths block"), "", Tool::Fence(Fence::Maths)),
            self.item("format-divider", "Divider", tr("Divider"), "", Tool::Divider),
            Item::new("format-media", tr("Insert image or file…"), |this, window, cx| {
                this.focus_note(window, cx);
                this.insert_media(window, cx);
            })
            .icon("Image")
            .section(),
        ]
    }

    /// » : the buttons that did not fit, in the bar's groups.
    fn overflow_items(&self, at: Point<Pixels>, cx: &gpui::App) -> Vec<Item> {
        let formats = self.formats_shown(cx).unwrap_or_default();
        let gone = &self.format_bar.plan.overflow;
        let mut items = Vec::new();
        for group in [&[Heading, Strike, Highlight, Code][..], &[Link, NoteLink, List, Task, Quote], &[Math, Insert]] {
            let mut first = true;
            for button in group.iter().copied().filter(|button| gone.contains(button)) {
                let (icon, label, keys) = details(button);
                let id = ["format-o-heading", "", "", "format-o-strike", "format-o-highlight", "format-o-code", "format-o-link", "format-o-note", "format-o-list", "format-o-task", "format-o-quote", "format-o-math", "format-o-insert", ""][button as usize];
                let item = match tool(button) {
                    Some(tool) => self.item(id, icon, label, keys, tool),
                    // These open their own menu where this one was.
                    None => Item::new(id, format!("{label} ›"), move |this, window, cx| {
                        let items = match button {
                            Heading => this.heading_items(cx),
                            List => this.list_items(cx),
                            _ => this.insert_items(),
                        };
                        this.open_menu(at, items, window, cx);
                    })
                    .icon(icon),
                };
                let item = item.checked(lit(button, formats));
                items.push(if first { item.section() } else { item });
                first = false;
            }
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_leave_for_the_overflow_in_their_order() {
        assert!(Plan::full().overflow.is_empty());
        assert_eq!(Plan::fit(1000.0, false), Plan::full());
        assert_eq!(Plan::core().shown, [Heading, Bold, Italic, List, Link]);
        assert_eq!(Plan::fit(Plan::core().width(), false), Plan::core());
        assert_eq!(Plan::fit(900.0, true).shown, [Bold, Italic]);
    }

    #[test]
    fn the_slider_goes_before_any_button() {
        let full = Plan::full().width();
        let (slider, tucked, plan) = share(full + 340.0, true, 160.0, 180.0, false);
        assert!(slider && !tucked && plan.overflow.is_empty());
        let (slider, tucked, plan) = share(full + 190.0, true, 160.0, 180.0, false);
        assert!(!slider && !tucked && plan.overflow.is_empty());
        let (slider, tucked, plan) = share(Plan::core().width(), true, 160.0, 180.0, false);
        assert!(!slider && tucked && plan == Plan::core());
    }
}
