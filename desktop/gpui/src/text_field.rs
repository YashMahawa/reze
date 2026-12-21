//! A one-line text field (find, filter, the quick switcher, Settings): the
//! platform's input method, selection, clipboard and a placeholder, drawn
//! in Reze's pill style.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    actions, div, fill, point, px, size, App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, Window,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::actions::key;

actions!(text_field, [FieldBackspace, FieldDelete, FieldLeft, FieldRight, FieldSelectLeft, FieldSelectRight, FieldSelectAll, FieldHome, FieldEnd, FieldPaste, FieldCopy, FieldCut, FieldSubmit, FieldSubmitBack, FieldEscape, FieldUp, FieldDown]);

pub fn bind(cx: &mut App) {
    let context = Some("TextField");
    cx.bind_keys([
        key(cx, "backspace", FieldBackspace, context),
        key(cx, "delete", FieldDelete, context),
        key(cx, "left", FieldLeft, context),
        key(cx, "right", FieldRight, context),
        key(cx, "shift-left", FieldSelectLeft, context),
        key(cx, "shift-right", FieldSelectRight, context),
        key(cx, "secondary-a", FieldSelectAll, context),
        key(cx, "home", FieldHome, context),
        key(cx, "end", FieldEnd, context),
        key(cx, "secondary-v", FieldPaste, context),
        key(cx, "secondary-c", FieldCopy, context),
        key(cx, "secondary-x", FieldCut, context),
        key(cx, "enter", FieldSubmit, context),
        key(cx, "shift-enter", FieldSubmitBack, context),
        key(cx, "escape", FieldEscape, context),
        key(cx, "up", FieldUp, context),
        key(cx, "down", FieldDown, context),
    ]);
}

pub enum FieldEvent {
    Changed(String),
    Submit { back: bool },
    Escape,
    Up,
    Down,
}

impl EventEmitter<FieldEvent> for TextField {}

pub struct TextField {
    focus: FocusHandle,
    pub text: String,
    placeholder: SharedString,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    line: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    selecting: bool,
    pub ink: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub size: f32,
    /// Text centred in the field (the zoom percentage, as GTK's
    /// `xalign(0.5)`), not from its left edge.
    pub centered: bool,
}

impl TextField {
    pub fn new(placeholder: &str, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            text: String::new(),
            placeholder: SharedString::from(placeholder.to_owned()),
            selection: 0..0,
            reversed: false,
            marked: None,
            line: None,
            bounds: None,
            selecting: false,
            ink: gpui::black(),
            muted: gpui::hsla(0., 0., 0.4, 1.),
            accent: gpui::blue(),
            size: 15.0,
            centered: false,
        }
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_owned();
        self.selection = 0..self.text.len();
        cx.notify();
    }

    /// Replace the text with the caret at its end (a value shown, not typed).
    pub fn show_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_owned();
        self.selection = self.text.len()..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    pub fn set_colors(&mut self, ink: Hsla, muted: Hsla, accent: Hsla) {
        self.ink = ink;
        self.muted = muted;
        self.accent = accent;
    }

    fn caret(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    fn move_to(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selection = at..at;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.reversed { self.selection.start = at } else { self.selection.end = at }
        if self.selection.end < self.selection.start {
            self.reversed = !self.reversed;
            self.selection = self.selection.end..self.selection.start;
        }
        cx.notify();
    }

    fn previous(&self, at: usize) -> usize {
        self.text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, at: usize) -> usize {
        self.text[at..].grapheme_indices(true).nth(1).map_or(self.text.len(), |(i, _)| at + i)
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Changed(self.text.clone()));
        cx.notify();
    }

    fn replace(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        let new = new.replace(['\n', '\r'], " ");
        self.text.replace_range(range.clone(), &new);
        let at = range.start + new.len();
        self.selection = at..at;
        self.marked = None;
        self.changed(cx);
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match (&self.bounds, &self.line) {
            (Some(bounds), Some(line)) if !self.text.is_empty() => line.closest_index_for_x(position.x - bounds.left()).min(self.text.len()),
            _ => 0,
        }
    }

    fn to16(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].encode_utf16().count()
    }

    fn from16(&self, units: usize) -> usize {
        let mut count = 0;
        for (at, ch) in self.text.char_indices() {
            if count >= units {
                return at;
            }
            count += ch.len_utf16();
        }
        self.text.len()
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.from16(range.start)..self.from16(range.end);
        actual.replace(self.to16(range.start)..self.to16(range.end));
        Some(self.text[range].to_owned())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.to16(self.selection.start)..self.to16(self.selection.end), reversed: self.reversed })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.to16(r.start)..self.to16(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.from16(r.start)..self.from16(r.end)).or(self.marked.clone()).unwrap_or(self.selection.clone());
        self.replace(range, text, cx);
    }
    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.from16(r.start)..self.from16(r.end)).or(self.marked.clone()).unwrap_or(self.selection.clone());
        self.text.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let start16 = self.to16(range.start);
        self.selection = selected.map(|s| self.from16(start16 + s.start)..self.from16(start16 + s.end)).unwrap_or(range.start + text.len()..range.start + text.len());
        self.changed(cx);
    }
    fn bounds_for_range(&mut self, range: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let start = self.from16(range.start);
        let left = self.bounds.map_or(bounds.left(), |shown| shown.left());
        Some(Bounds::new(point(left + line.x_for_index(start), bounds.top()), size(px(2.0), bounds.size.height)))
    }
    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.to16(self.index_at(at)))
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("TextField")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .flex_1()
            .h(px(self.size * 1.6))
            .on_action(cx.listener(|this, _: &FieldBackspace, _, cx| {
                if this.selection.is_empty() {
                    let at = this.caret();
                    let previous = this.previous(at);
                    this.replace(previous..at, "", cx);
                } else {
                    let range = this.selection.clone();
                    this.replace(range, "", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FieldDelete, _, cx| {
                if this.selection.is_empty() {
                    let at = this.caret();
                    let next = this.next(at);
                    this.replace(at..next, "", cx);
                } else {
                    let range = this.selection.clone();
                    this.replace(range, "", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FieldLeft, _, cx| {
                let at = if this.selection.is_empty() { this.previous(this.caret()) } else { this.selection.start };
                this.move_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldRight, _, cx| {
                let at = if this.selection.is_empty() { this.next(this.caret()) } else { this.selection.end };
                this.move_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectLeft, _, cx| {
                let at = this.previous(this.caret());
                this.select_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectRight, _, cx| {
                let at = this.next(this.caret());
                this.select_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectAll, _, cx| {
                this.selection = 0..this.text.len();
                cx.notify()
            }))
            .on_action(cx.listener(|this, _: &FieldHome, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &FieldEnd, _, cx| {
                let end = this.text.len();
                this.move_to(end, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldPaste, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let range = this.selection.clone();
                    this.replace(range, &text, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FieldCopy, _, cx| {
                if !this.selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(this.text[this.selection.clone()].to_owned()));
                }
            }))
            .on_action(cx.listener(|this, _: &FieldCut, _, cx| {
                if !this.selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(this.text[this.selection.clone()].to_owned()));
                    let range = this.selection.clone();
                    this.replace(range, "", cx);
                }
            }))
            .on_action(cx.listener(|_, _: &FieldSubmit, _, cx| cx.emit(FieldEvent::Submit { back: false })))
            .on_action(cx.listener(|_, _: &FieldSubmitBack, _, cx| cx.emit(FieldEvent::Submit { back: true })))
            .on_action(cx.listener(|_, _: &FieldEscape, _, cx| cx.emit(FieldEvent::Escape)))
            .on_action(cx.listener(|_, _: &FieldUp, _, cx| cx.emit(FieldEvent::Up)))
            .on_action(cx.listener(|_, _: &FieldDown, _, cx| cx.emit(FieldEvent::Down)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.selecting = true;
                let at = this.index_at(event.position);
                if event.modifiers.shift { this.select_to(at, cx) } else { this.move_to(at, cx) }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.selecting = false))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.selecting {
                    let at = this.index_at(event.position);
                    this.select_to(at, cx)
                }
            }))
            .child(FieldElement { field: cx.entity() })
    }
}

struct FieldElement {
    field: Entity<TextField>,
}

impl Element for FieldElement {
    type RequestLayoutState = ();
    /// The shaped line, selection, caret and where the text starts.
    type PrepaintState = (Option<ShapedLine>, Option<gpui::PaintQuad>, Option<gpui::PaintQuad>, Pixels);

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = gpui::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        let field = self.field.read(cx);
        let (text, color) = if field.text.is_empty() { (field.placeholder.clone(), field.muted) } else { (SharedString::from(field.text.clone()), field.ink) };
        let font = gpui::Font {
            family: crate::fonts::READING.into(),
            features: Default::default(),
            fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![crate::fonts::SANS.into(), crate::fonts::EMOJI.into()])),
            weight: gpui::FontWeight::MEDIUM,
            style: gpui::FontStyle::Normal,
        };
        let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(text, px(field.size), &[run], None);
        let left = if field.centered { bounds.left() + ((bounds.size.width - line.width) / 2.0).max(px(0.0)) } else { bounds.left() };
        let top = bounds.top() + (bounds.size.height - px(field.size * 1.3)) / 2.0;
        let height = px(field.size * 1.3);
        let (selection, caret) = if field.text.is_empty() {
            (None, Some(fill(Bounds::new(point(left, top), size(px(2.0), height)), field.accent)))
        } else if field.selection.is_empty() {
            let x = line.x_for_index(field.caret());
            (None, Some(fill(Bounds::new(point(left + x, top), size(px(2.0), height)), field.accent)))
        } else {
            let mut tint = field.accent;
            tint.a = 0.25;
            let (a, b) = (line.x_for_index(field.selection.start), line.x_for_index(field.selection.end));
            (Some(fill(Bounds::from_corners(point(left + a, top), point(left + b, top + height)), tint)), None)
        };
        (Some(line), selection, caret, left)
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), prepaint: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        if let Some(selection) = prepaint.1.take() {
            window.paint_quad(selection);
        }
        let size_px = self.field.read(cx).size;
        let line = prepaint.0.take().unwrap();
        let top = bounds.top() + (bounds.size.height - px(size_px * 1.3)) / 2.0;
        let left = prepaint.3;
        let _ = line.paint(point(left, top), px(size_px * 1.3), gpui::TextAlign::Left, None, window, cx);
        if focus.is_focused(window) {
            if let Some(caret) = prepaint.2.take() {
                window.paint_quad(caret);
            }
        }
        self.field.update(cx, |field, _| {
            field.line = Some(line);
            // Where the text starts, for clicks (`index_at`) and the
            // input method's caret box.
            field.bounds = Some(Bounds::new(point(left, bounds.top()), bounds.size));
        });
    }
}
