//! A one-line text field (find, filter, the quick switcher, Settings): the
//! platform's input method, selection, clipboard and a placeholder, drawn
//! in Reze's pill style.

use crate::a11y::Named;
use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    actions, div, fill, point, px, size, App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, Window,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::actions::key;

actions!(text_field, [FieldBackspace, FieldDelete, FieldLeft, FieldRight, FieldSelectLeft, FieldSelectRight, FieldSelectAll, FieldHome, FieldEnd, FieldPaste, FieldCopy, FieldCut, FieldSubmit, FieldSubmitBack, FieldEscape, FieldUp, FieldDown, FieldPageUp, FieldPageDown, FieldWordLeft, FieldWordRight, FieldSelectWordLeft, FieldSelectWordRight, FieldSelectHome, FieldSelectEnd, FieldDeleteWordLeft, FieldDeleteWordRight, FieldUndo, FieldRedo]);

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
        key(cx, "pageup", FieldPageUp, context),
        key(cx, "pagedown", FieldPageDown, context),
        key(cx, "shift-home", FieldSelectHome, context),
        key(cx, "shift-end", FieldSelectEnd, context),
        key(cx, "secondary-z", FieldUndo, context),
        key(cx, "secondary-shift-z", FieldRedo, context),
    ]);
    // Word and line movement as GtkEntry has it, and as each desktop does.
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            key(cx, "alt-left", FieldWordLeft, context),
            key(cx, "alt-right", FieldWordRight, context),
            key(cx, "alt-shift-left", FieldSelectWordLeft, context),
            key(cx, "alt-shift-right", FieldSelectWordRight, context),
            key(cx, "alt-backspace", FieldDeleteWordLeft, context),
            key(cx, "alt-delete", FieldDeleteWordRight, context),
            key(cx, "cmd-left", FieldHome, context),
            key(cx, "cmd-right", FieldEnd, context),
            key(cx, "cmd-shift-left", FieldSelectHome, context),
            key(cx, "cmd-shift-right", FieldSelectEnd, context),
        ]);
    } else {
        cx.bind_keys([
            key(cx, "ctrl-left", FieldWordLeft, context),
            key(cx, "ctrl-right", FieldWordRight, context),
            key(cx, "ctrl-shift-left", FieldSelectWordLeft, context),
            key(cx, "ctrl-shift-right", FieldSelectWordRight, context),
            key(cx, "ctrl-backspace", FieldDeleteWordLeft, context),
            key(cx, "ctrl-delete", FieldDeleteWordRight, context),
        ]);
    }
}

pub enum FieldEvent {
    Changed(String),
    Submit { back: bool },
    Escape,
    Up,
    Down,
    PageUp,
    PageDown,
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
    /// How far text longer than the field is scrolled to keep the caret in it.
    scroll: f32,
    bounds: Option<Bounds<Pixels>>,
    selecting: bool,
    pub ink: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub size: f32,
    /// Text centred in the field (the zoom percentage, as GTK's
    /// `xalign(0.5)`), not from its left edge.
    pub centered: bool,
    /// A secret, drawn as dots and never copied out (GTK's PasswordEntry).
    masked: bool,
    history: History,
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
            scroll: 0.0,
            bounds: None,
            selecting: false,
            ink: gpui::black(),
            muted: gpui::hsla(0., 0., 0.4, 1.),
            accent: gpui::blue(),
            size: 15.0,
            centered: false,
            masked: false,
            history: History::default(),
        }
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_owned();
        self.selection = 0..self.text.len();
        // Set by the app, not typed: not undoable, as GtkEntry's set_text.
        self.history = History::default();
        cx.notify();
    }

    /// Select `range` (a name without its extension, as file managers do).
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if self.text.get(range.clone()).is_some() {
            self.selection = range;
            self.reversed = false;
            cx.notify();
        }
    }

    /// Replace the text with the caret at its end (a value shown, not typed).
    pub fn show_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.history = History::default();
        self.text = text.to_owned();
        self.selection = self.text.len()..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    /// Draw the text as dots (or show it again: the peek).
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: &str, cx: &mut Context<Self>) {
        self.placeholder = SharedString::from(placeholder.to_owned());
        cx.notify();
    }

    /// The offset in the drawn line of offset `at` in the text.
    fn drawn(&self, at: usize) -> usize {
        if self.masked { masked_offset(&self.text, at) } else { at }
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
        self.history.break_run();
        cx.notify();
    }

    fn select_to(&mut self, at: usize, cx: &mut Context<Self>) {
        self.history.break_run();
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

    fn snapshot(&self) -> Snapshot {
        Snapshot { text: self.text.clone(), selection: self.selection.clone() }
    }

    /// Put back an undone or redone state.
    fn restore(&mut self, state: Snapshot, cx: &mut Context<Self>) {
        self.text = state.text;
        self.selection = state.selection;
        self.reversed = false;
        self.marked = None;
        self.changed(cx);
    }

    /// Delete the selection, or from the caret to `to` when nothing is
    /// selected (a character or word deletion: `run` groups repeats).
    fn delete_toward(&mut self, to: usize, run: Run, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let at = self.caret();
            self.replace(at.min(to)..at.max(to), "", run, cx);
        } else {
            let range = self.selection.clone();
            self.replace(range, "", Run::Alone, cx);
        }
    }

    fn replace(&mut self, range: Range<usize>, new: &str, run: Run, cx: &mut Context<Self>) {
        if range.is_empty() && new.is_empty() {
            return;
        }
        let before = self.snapshot();
        self.history.record(before, run);
        let new = new.replace(['\n', '\r'], " ");
        self.text.replace_range(range.clone(), &new);
        let at = range.start + new.len();
        self.selection = at..at;
        self.marked = None;
        self.changed(cx);
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match (&self.bounds, &self.line) {
            (Some(bounds), Some(line)) if !self.text.is_empty() => {
                let at = line.closest_index_for_x(position.x - bounds.left());
                if self.masked { unmasked_offset(&self.text, at) } else { at.min(self.text.len()) }
            }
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
        // Typed characters run together into one undo step, as GtkEntry's.
        let composing = self.marked.is_some();
        let run = if (range.is_empty() || composing) && !text.is_empty() { Run::Insert } else { Run::Alone };
        self.replace(range, text, run, cx);
    }
    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.from16(r.start)..self.from16(r.end)).or(self.marked.clone()).unwrap_or(self.selection.clone());
        // A composition is one typing step with the words around it.
        let before = self.snapshot();
        self.history.record(before, Run::Insert);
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
        Some(Bounds::new(point(left + line.x_for_index(self.drawn(start)), bounds.top()), size(px(2.0), bounds.size.height)))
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
            .id("text-field")
            .named(gpui::Role::TextInput, self.placeholder.clone())
            .aria_value(if self.masked { String::new() } else { self.text.clone() })
            .key_context("TextField")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .flex_1()
            .h(px(self.size * 1.6))
            .on_action(cx.listener(|this, _: &FieldBackspace, _, cx| {
                let to = this.previous(this.caret());
                this.delete_toward(to, Run::Delete, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldDelete, _, cx| {
                let to = this.next(this.caret());
                this.delete_toward(to, Run::Delete, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldDeleteWordLeft, _, cx| {
                let to = word_left(&this.text, this.caret());
                this.delete_toward(to, Run::Alone, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldDeleteWordRight, _, cx| {
                let to = word_right(&this.text, this.caret());
                this.delete_toward(to, Run::Alone, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldWordLeft, _, cx| {
                let at = word_left(&this.text, this.caret());
                this.move_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldWordRight, _, cx| {
                let at = word_right(&this.text, this.caret());
                this.move_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectWordLeft, _, cx| {
                let at = word_left(&this.text, this.caret());
                this.select_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectWordRight, _, cx| {
                let at = word_right(&this.text, this.caret());
                this.select_to(at, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldSelectHome, _, cx| this.select_to(0, cx)))
            .on_action(cx.listener(|this, _: &FieldSelectEnd, _, cx| {
                let end = this.text.len();
                this.select_to(end, cx)
            }))
            .on_action(cx.listener(|this, _: &FieldUndo, _, cx| {
                let current = this.snapshot();
                if let Some(state) = this.history.undo(current) {
                    this.restore(state, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FieldRedo, _, cx| {
                let current = this.snapshot();
                if let Some(state) = this.history.redo(current) {
                    this.restore(state, cx);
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
                    this.replace(range, &text, Run::Alone, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FieldCopy, _, cx| {
                if !this.selection.is_empty() && !this.masked {
                    cx.write_to_clipboard(ClipboardItem::new_string(this.text[this.selection.clone()].to_owned()));
                }
            }))
            .on_action(cx.listener(|this, _: &FieldCut, _, cx| {
                if !this.selection.is_empty() && !this.masked {
                    cx.write_to_clipboard(ClipboardItem::new_string(this.text[this.selection.clone()].to_owned()));
                    let range = this.selection.clone();
                    this.replace(range, "", Run::Alone, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &FieldSubmit, _, cx| cx.emit(FieldEvent::Submit { back: false })))
            .on_action(cx.listener(|_, _: &FieldSubmitBack, _, cx| cx.emit(FieldEvent::Submit { back: true })))
            .on_action(cx.listener(|_, _: &FieldEscape, _, cx| cx.emit(FieldEvent::Escape)))
            .on_action(cx.listener(|_, _: &FieldUp, _, cx| cx.emit(FieldEvent::Up)))
            .on_action(cx.listener(|_, _: &FieldDown, _, cx| cx.emit(FieldEvent::Down)))
            .on_action(cx.listener(|_, _: &FieldPageUp, _, cx| cx.emit(FieldEvent::PageUp)))
            .on_action(cx.listener(|_, _: &FieldPageDown, _, cx| cx.emit(FieldEvent::PageDown)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                let at = this.index_at(event.position);
                // GtkEntry: a double click selects the word, a triple click
                // the whole line.
                this.selecting = event.click_count < 2;
                match event.click_count {
                    2 => {
                        this.history.break_run();
                        // A secret's words stay unmarked.
                        this.selection = if this.masked { 0..this.text.len() } else { word_at(&this.text, at) };
                        this.reversed = false;
                        cx.notify();
                    }
                    count if count >= 3 => {
                        this.history.break_run();
                        this.selection = 0..this.text.len();
                        this.reversed = false;
                        cx.notify();
                    }
                    _ if event.modifiers.shift => this.select_to(at, cx),
                    _ => this.move_to(at, cx),
                }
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
        let (text, color) = if field.text.is_empty() {
            (field.placeholder.clone(), field.muted)
        } else if field.masked {
            (SharedString::from(MASK.to_string().repeat(field.text.chars().count())), field.ink)
        } else {
            (SharedString::from(field.text.clone()), field.ink)
        };
        // As GtkEntry: by the text's direction, else the interface's.
        let rtl = crate::richtext::strong_direction(&text).unwrap_or_else(crate::i18n::rtl);
        let font = gpui::Font {
            family: crate::fonts::READING.into(),
            // The centred field is a number (the zoom percentage): `tnum`.
            features: if field.centered { gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])) } else { Default::default() },
            fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![crate::fonts::SANS.into(), crate::fonts::EMOJI.into()])),
            weight: gpui::FontWeight::MEDIUM,
            style: gpui::FontStyle::Normal,
        };
        let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(text, px(field.size), &[run], None);
        // As GtkEntry: longer text scrolls under the field's edges.
        let long = !field.text.is_empty() && line.width + px(2.0) > bounds.size.width;
        let left = if long {
            let caret = f32::from(line.x_for_index(field.drawn(field.caret())));
            bounds.left() - px(scroll_to(field.scroll, caret, f32::from(line.width), f32::from(bounds.size.width)))
        } else if field.centered {
            bounds.left() + ((bounds.size.width - line.width) / 2.0).max(px(0.0))
        } else if rtl {
            bounds.right() - line.width - px(2.0)
        } else {
            bounds.left()
        };
        let top = bounds.top() + (bounds.size.height - px(field.size * 1.3)) / 2.0;
        let height = px(field.size * 1.3);
        let (selection, caret) = if field.text.is_empty() {
            let start = if rtl && !field.centered { left + line.width } else { left };
            (None, Some(fill(Bounds::new(point(start, top), size(px(2.0), height)), field.accent)))
        } else if field.selection.is_empty() {
            let x = line.x_for_index(field.drawn(field.caret()));
            (None, Some(fill(Bounds::new(point(left + x, top), size(px(2.0), height)), field.accent)))
        } else {
            let mut tint = field.accent;
            tint.a = 0.25;
            let (a, b) = (line.x_for_index(field.drawn(field.selection.start)), line.x_for_index(field.drawn(field.selection.end)));
            (Some(fill(Bounds::from_corners(point(left + a.min(b), top), point(left + a.max(b), top + height)), tint)), None)
        };
        (Some(line), selection, caret, left)
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), prepaint: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        let size_px = self.field.read(cx).size;
        let line = prepaint.0.take().unwrap();
        let top = bounds.top() + (bounds.size.height - px(size_px * 1.3)) / 2.0;
        let left = prepaint.3;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.1.take() {
                window.paint_quad(selection);
            }
            let _ = line.paint(point(left, top), px(size_px * 1.3), gpui::TextAlign::Left, None, window, cx);
            if focus.is_focused(window) {
                if let Some(caret) = prepaint.2.take() {
                    window.paint_quad(caret);
                }
            }
        });
        self.field.update(cx, |field, _| {
            field.scroll = f32::from(bounds.left() - left).max(0.0);
            field.line = Some(line);
            // Where the text starts, for clicks (`index_at`) and the
            // input method's caret box.
            field.bounds = Some(Bounds::new(point(left, bounds.top()), bounds.size));
        });
    }
}

/// The scroll that keeps a caret at `caret` inside a field `view` wide
/// showing a longer line `line` wide: as little as moves it into sight,
/// never past the line's end (where the 2 px caret sits).
fn scroll_to(scroll: f32, caret: f32, line: f32, view: f32) -> f32 {
    let room = (view - 2.0).max(0.0);
    scroll.clamp((caret - room).max(0.0), caret.max(0.0)).min((line - room).max(0.0))
}

/// The dot a masked field draws for each character.
const MASK: char = '•';

/// Where offset `at` of `text` falls in its row of dots.
fn masked_offset(text: &str, at: usize) -> usize {
    text[..at.min(text.len())].chars().count() * MASK.len_utf8()
}

/// The offset in `text` of offset `drawn` in its row of dots.
fn unmasked_offset(text: &str, drawn: usize) -> usize {
    text.char_indices().nth(drawn / MASK.len_utf8()).map_or(text.len(), |(at, _)| at)
}

/// Whether a word-bound segment is a word (not spaces or punctuation).
fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// Ctrl+Left (Option+Left): the start of the word before `at`.
fn word_left(text: &str, at: usize) -> usize {
    text[..at].split_word_bound_indices().rev().find(|(_, segment)| is_word(segment)).map_or(0, |(start, _)| start)
}

/// Ctrl+Right (Option+Right): the end of the word after `at`.
fn word_right(text: &str, at: usize) -> usize {
    text[at..].split_word_bound_indices().find(|(_, segment)| is_word(segment)).map_or(text.len(), |(start, segment)| at + start + segment.len())
}

/// A double click: the word (or the run of spaces or punctuation) at `at`.
fn word_at(text: &str, at: usize) -> Range<usize> {
    let mut last = at..at;
    for (start, segment) in text.split_word_bound_indices() {
        let range = start..start + segment.len();
        if at < range.end {
            return range;
        }
        last = range;
    }
    last
}

/// The text and selection before a change, for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
}

/// What kind of change: repeats of typing or of character deletion run
/// together into one undo step; anything else stands alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Insert,
    Delete,
    Alone,
}

/// The field's undo and redo, as GtkEntry's: a run of typed characters (or
/// of Backspace) undoes at once; moving the caret ends a run.
#[derive(Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    run: Option<Run>,
}

impl History {
    const LIMIT: usize = 200;

    /// Note the state `before` a change of kind `run`.
    fn record(&mut self, before: Snapshot, run: Run) {
        let continues = run != Run::Alone && self.run == Some(run);
        if !continues {
            self.undo.push(before);
            if self.undo.len() > Self::LIMIT {
                self.undo.remove(0);
            }
        }
        self.run = Some(run);
        self.redo.clear();
    }

    fn break_run(&mut self) {
        self.run = None;
    }

    fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let state = self.undo.pop()?;
        self.redo.push(current);
        self.run = None;
        Some(state)
    }

    fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let state = self.redo.pop()?;
        self.undo.push(current);
        self.run = None;
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_scrolls_only_as_far_as_the_caret_needs() {
        // Typing at the end: the end shows.
        assert_eq!(scroll_to(0.0, 300.0, 300.0, 102.0), 200.0);
        // Moving back within sight keeps still, past the edge follows.
        assert_eq!(scroll_to(200.0, 250.0, 300.0, 102.0), 200.0);
        assert_eq!(scroll_to(200.0, 150.0, 300.0, 102.0), 150.0);
        assert_eq!(scroll_to(200.0, 0.0, 300.0, 102.0), 0.0);
        // Text deleted at the end: no gap is left.
        assert_eq!(scroll_to(200.0, 150.0, 150.0, 102.0), 50.0);
    }

    #[test]
    fn a_masked_field_maps_dots_to_characters() {
        let text = "aé1";
        assert_eq!(masked_offset(text, 0), 0);
        assert_eq!(masked_offset(text, 3), 6);
        assert_eq!(unmasked_offset(text, 6), 3);
        assert_eq!(unmasked_offset(text, 9), text.len());
    }

    #[test]
    fn word_movement_skips_spaces_and_punctuation() {
        let text = "foo-bar  baz";
        assert_eq!(word_right(text, 0), 3);
        assert_eq!(word_right(text, 3), 7);
        assert_eq!(word_right(text, 7), 12);
        assert_eq!(word_right(text, 12), 12);
        assert_eq!(word_left(text, 12), 9);
        assert_eq!(word_left(text, 9), 4);
        assert_eq!(word_left(text, 4), 0);
        assert_eq!(word_left(text, 0), 0);
        // From inside a word: to its own start or end.
        assert_eq!(word_left(text, 10), 9);
        assert_eq!(word_right(text, 1), 3);
    }

    #[test]
    fn word_movement_keeps_to_character_boundaries() {
        let text = "héllo wörld";
        let world = text.find('w').unwrap();
        assert_eq!(word_right(text, 0), world - 1);
        assert_eq!(word_right(text, world - 1), text.len());
        assert_eq!(word_left(text, text.len()), world);
        assert_eq!(word_left(text, world), 0);
    }

    #[test]
    fn double_click_selects_the_word_or_the_gap() {
        let text = "alpha beta";
        assert_eq!(word_at(text, 2), 0..5);
        assert_eq!(word_at(text, 5), 5..6);
        assert_eq!(word_at(text, 7), 6..10);
        assert_eq!(word_at(text, text.len()), 6..10);
        assert_eq!(word_at("", 0), 0..0);
    }

    fn state(text: &str, at: usize) -> Snapshot {
        Snapshot { text: text.to_owned(), selection: at..at }
    }

    #[test]
    fn typing_undoes_as_one_step_and_redoes() {
        let mut history = History::default();
        history.record(state("", 0), Run::Insert);
        history.record(state("a", 1), Run::Insert);
        history.record(state("ab", 2), Run::Insert);
        assert_eq!(history.undo(state("abc", 3)), Some(state("", 0)));
        assert_eq!(history.undo(state("", 0)), None);
        assert_eq!(history.redo(state("", 0)), Some(state("abc", 3)));
        assert_eq!(history.redo(state("abc", 3)), None);
    }

    #[test]
    fn moving_the_caret_or_a_new_kind_of_change_starts_a_step() {
        let mut history = History::default();
        history.record(state("", 0), Run::Insert);
        history.record(state("a", 1), Run::Insert);
        history.break_run();
        history.record(state("ab", 0), Run::Insert);
        history.record(state("xab", 1), Run::Delete);
        history.record(state("ab", 0), Run::Alone);
        history.record(state("", 0), Run::Alone);
        assert_eq!(history.undo.len(), 5);
        assert_eq!(history.undo(state("pasted", 6)), Some(state("", 0)));
        // A new change after an undo drops the redo.
        history.record(state("", 0), Run::Insert);
        assert_eq!(history.redo(state("x", 1)), None);
    }
}
