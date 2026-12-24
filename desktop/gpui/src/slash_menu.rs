//! The caret menus, as GTK's (`linux-gtk/src/editing.rs`: `SLASH`,
//! `open_menu`, `fill_menu`, `menu_key`, `accept`): typing `/` at the start
//! of a line or after a space opens an insert menu at the caret, filtered
//! fuzzily as the words after the slash are typed; typing `[[` opens the
//! note-link menu (its rows are `wikilink_menu.rs`'s). ↑/↓ move, Enter or
//! Tab insert, Esc (or a click elsewhere, or leaving the note) closes it.
//!
//! The menu keeps only where its query starts (`anchor`). Its rows are
//! rebuilt from the note's text and caret whenever they are looked at, so
//! any edit or caret move (typing, Backspace, paste, undo, a click) keeps
//! it right, and it closes itself once the query is no longer one (GTK
//! refreshes on typed characters only).

use crate::a11y::Named;
use std::ops::Range;

use gpui::prelude::*;
use gpui::{point, px, Anchor, AnyElement, ClickEvent, Context, Focusable, MouseDownEvent, Pixels, Point, ScrollHandle, Window};

use crate::actions::{Down, Enter, Escape, Tab, Up};
use crate::i18n::UiLayout;
use crate::note_view::NoteView;
use crate::palette::Palette;

/// GTK's `SLASH` entries: the label, and the text put in place of the
/// slash and its query; `‸` marks where the caret goes. The empty one runs
/// Insert image or file….
pub const SLASH: &[(&str, &str)] = &[
    ("Heading 1", "# ‸"),
    ("Heading 2", "## ‸"),
    ("Heading 3", "### ‸"),
    ("Bulleted list", "- ‸"),
    ("Numbered list", "1. ‸"),
    ("Task", "- [ ] ‸"),
    ("Quote", "> ‸"),
    ("Callout", "> [!note] ‸\n> "),
    ("Code block", "```\n‸\n```"),
    ("Maths block", "$$\n‸\n$$"),
    ("Table", "| Column | Column |\n| --- | --- |\n| ‸ | |"),
    ("Divider", "---\n‸"),
    ("Insert image or file…", ""),
    ("Link to note", "[[‸]]"),
];

/// GTK's caret popover: 320 px wide, at most 320 px of rows of 38 px.
const WIDTH: f32 = 320.0;
const ROW: f32 = 38.0;
const MAX_ROWS_HEIGHT: f32 = 320.0;
/// The card's padding and border around the rows.
const CHROME: f32 = 2.0 * 6.0 + 2.0;
/// Space between the caret's line and the menu.
const GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    /// `/`: blocks to insert.
    Slash,
    /// `[[`: notes (and `#` headings) to link.
    Wiki,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Snippet text; `‸` marks where the caret goes.
    Snippet(String),
    /// Run Insert image or file….
    InsertMedia,
    /// A note link target (`[[target]]`).
    Note(String),
    /// Link a note that does not exist yet, creating it beside this one.
    Create(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    /// Quieter text at the row's end (empty for none).
    pub detail: String,
    pub choice: Choice,
}

pub struct CaretMenu {
    pub kind: MenuKind,
    /// Byte offset in the note where the query starts: at the `/`, or
    /// after the `[[`.
    pub anchor: usize,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// What the menu says when no row matches.
    pub empty: &'static str,
    /// The query `rows` were built for.
    built_for: Option<String>,
    scroll: ScrollHandle,
}

impl CaretMenu {
    fn new(kind: MenuKind, anchor: usize) -> Self {
        CaretMenu { kind, anchor, rows: Vec::new(), selected: 0, empty: "", built_for: None, scroll: ScrollHandle::new() }
    }

    /// Rebuild the rows next time they are looked at (what they come from
    /// changed: the workspace's notes arrived).
    pub(crate) fn invalidate(&mut self) {
        self.built_for = None;
    }
}

/// The note's caret menus: the one open, if any, and what the `[[` menu
/// knows of the workspace.
#[derive(Default)]
pub struct CaretMenus {
    pub open: Option<CaretMenu>,
    pub wiki: crate::wikilink_menu::WikiState,
}

/// The query typed into a menu whose query starts at `anchor`, with the
/// caret at `caret`; `None` once it is no longer one and the menu should
/// close (GTK's `fill_menu`): the caret left it, its `/` or `[[` went, it
/// crossed a line or a bracket, it grew past 80 characters, or (for `/`)
/// it holds a space.
pub fn menu_query(kind: MenuKind, text: &str, anchor: usize, caret: usize) -> Option<String> {
    if caret < anchor || caret > text.len() || !text.is_char_boundary(anchor) || !text.is_char_boundary(caret) {
        return None;
    }
    let typed = &text[anchor..caret];
    let query = match kind {
        MenuKind::Slash => typed.strip_prefix('/')?,
        MenuKind::Wiki => text[..anchor].ends_with("[[").then_some(typed)?,
    };
    if query.contains(['\n', ']', '[']) || query.chars().count() > 80 || (kind == MenuKind::Slash && query.contains(' ')) {
        return None;
    }
    Some(query.to_owned())
}

/// Whether a `/` typed after `before` (the character before it, `None`
/// at the start of the note) opens the insert menu: at a line's start or
/// after a space, so paths and fractions don't.
pub fn opens_slash(before: Option<char>) -> bool {
    before.is_none_or(char::is_whitespace)
}

/// The insert menu's rows for `query`: GTK's entries matching it fuzzily
/// (by their translated label), best first once something is typed.
pub fn slash_rows(query: &str) -> Vec<Row> {
    let mut scored: Vec<(i64, Row)> = SLASH
        .iter()
        .filter_map(|&(label, snippet)| {
            let title = crate::i18n::tr(label).to_owned();
            let score = reze_document::editing::fuzzy_score(query, &title)?;
            let choice = if snippet.is_empty() { Choice::InsertMedia } else { Choice::Snippet(snippet.to_owned()) };
            Some((score, Row { title, detail: String::new(), choice }))
        })
        .collect();
    if !query.is_empty() {
        // Stable: equal scores keep GTK's order.
        scored.sort_by_key(|(score, _)| -score);
    }
    scored.into_iter().map(|(_, row)| row).take(40).collect()
}

/// What accepting a row does to the note: replace `range` (the slash or
/// the link's words, and the query) with `text`, then put the caret at
/// `caret` (a byte offset in the note after the edit); `wiki` opens the
/// note-link menu there (after "Link to note" put in `[[]]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insert {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
    pub wiki: Option<usize>,
}

/// The edit for `choice` in `text`, the menu's query running from
/// `anchor` to the caret at `caret` (GTK's `accept`). A link target closes
/// the link with `]]` unless they follow already, and the caret goes past
/// them.
pub fn insert_for(choice: &Choice, text: &str, anchor: usize, caret: usize) -> Insert {
    match choice {
        Choice::Snippet(snippet) => {
            let at = snippet.find('‸').unwrap_or(snippet.len());
            let body = snippet.replacen('‸', "", 1);
            let wiki = (body == "[[]]").then_some(anchor + 2);
            Insert { range: anchor..caret, text: body, caret: anchor + at, wiki }
        }
        Choice::InsertMedia => Insert { range: anchor..caret, text: String::new(), caret: anchor, wiki: None },
        Choice::Note(target) | Choice::Create(target) => {
            let closed = text.get(caret..).is_some_and(|rest| rest.starts_with("]]"));
            let new = if closed { target.clone() } else { format!("{target}]]") };
            let end = anchor + new.len() + if closed { 2 } else { 0 };
            Insert { range: anchor..caret, text: new, caret: end, wiki: None }
        }
    }
}

/// The next row up or down, wrapping (GTK's `menu_key`).
pub fn step(selected: usize, count: usize, down: bool) -> usize {
    match count {
        0 => 0,
        _ if down => (selected + 1) % count,
        _ => (selected + count - 1) % count,
    }
}

/// Where the menu goes for a caret line from `top` to `bottom` in a
/// window `window` tall, the menu `height` tall: its top under the line,
/// or (`true`) its bottom over the line when there is no room below but
/// there is above (GTK's popover flips the same way).
pub fn place(top: f32, bottom: f32, window: f32, height: f32) -> (f32, bool) {
    const MARGIN: f32 = 8.0;
    let below = bottom + GAP;
    if below + height + MARGIN > window && top - GAP - height >= MARGIN {
        (top - GAP, true)
    } else {
        (below, false)
    }
}

enum Key {
    Up,
    Down,
    Accept,
    Escape,
}

impl NoteView {
    /// After text was typed at the caret: a `/` at a line's start or after
    /// a space opens the insert menu at it, a second `[` the note-link menu
    /// after it (GTK's `typed_char`).
    pub(crate) fn caret_menu_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        let selection = self.selection();
        if !selection.is_empty() {
            return;
        }
        let caret = selection.start;
        if typed == "/" && caret >= 1 && self.text.get(caret - 1..caret) == Some("/") {
            let before = self.text[..caret - 1].chars().next_back();
            if opens_slash(before) {
                self.open_caret_menu(MenuKind::Slash, caret - 1, cx);
            }
        } else if typed == "[" && self.text[..caret].ends_with("[[") {
            self.open_caret_menu(MenuKind::Wiki, caret, cx);
        }
    }

    pub(crate) fn open_caret_menu(&mut self, kind: MenuKind, anchor: usize, cx: &mut Context<Self>) {
        self.caret_menus.open = Some(CaretMenu::new(kind, anchor));
        if kind == MenuKind::Wiki {
            self.load_wiki_notes(cx);
        }
        self.refresh_caret_menu();
        cx.notify();
    }

    /// Bring the open menu's rows up to date with the text and caret, or
    /// close it when its query is gone. Whether a menu is open.
    pub(crate) fn refresh_caret_menu(&mut self) -> bool {
        let Some((kind, anchor, built_for)) = self.caret_menus.open.as_ref().map(|menu| (menu.kind, menu.anchor, menu.built_for.clone())) else { return false };
        let selection = self.selection();
        let query = if selection.is_empty() { menu_query(kind, &self.text, anchor, selection.start) } else { None };
        let Some(query) = query else {
            self.caret_menus.open = None;
            return false;
        };
        if built_for.as_deref() == Some(query.as_str()) {
            return true;
        }
        let (rows, empty) = match kind {
            MenuKind::Slash => (slash_rows(&query), "No matching blocks"),
            MenuKind::Wiki => self.wiki_rows(&query),
        };
        if let Some(menu) = self.caret_menus.open.as_mut() {
            menu.rows = rows;
            menu.empty = empty;
            menu.selected = 0;
            menu.built_for = Some(query);
            menu.scroll.scroll_to_item(0);
        }
        true
    }

    /// ↑/↓, Enter/Tab and Esc while a menu is open; whether the key was
    /// the menu's. With no rows, only Esc is (Enter makes a new line).
    fn caret_menu_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.refresh_caret_menu() {
            return false;
        }
        let Some(menu) = self.caret_menus.open.as_mut() else { return false };
        let count = menu.rows.len();
        match key {
            Key::Escape => self.caret_menus.open = None,
            Key::Up | Key::Down if count > 0 => {
                menu.selected = step(menu.selected, count, matches!(key, Key::Down));
                menu.scroll.scroll_to_item(menu.selected);
            }
            Key::Accept if count > 0 => {
                let index = menu.selected;
                self.accept_caret_menu(index, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn caret_menu_up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_menu_key(Key::Up, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn caret_menu_down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_menu_key(Key::Down, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn caret_menu_enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_menu_key(Key::Accept, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn caret_menu_tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_menu_key(Key::Accept, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn caret_menu_escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_menu_key(Key::Escape, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Put row `index` in place of the menu's query (GTK's `accept`).
    fn accept_caret_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.refresh_caret_menu() {
            return;
        }
        let Some(menu) = self.caret_menus.open.take() else { return };
        let Some(row) = menu.rows.get(index).cloned() else { return };
        let caret = self.selection().end;
        if let Choice::Create(name) = &row.choice {
            self.create_linked_note(name, cx);
        }
        let insert = insert_for(&row.choice, &self.text, menu.anchor, caret);
        self.edit(insert.range, &insert.text, Some(insert.caret..insert.caret), "insert", cx);
        if let Some(at) = insert.wiki {
            self.open_caret_menu(MenuKind::Wiki, at, cx);
        }
        if row.choice == Choice::InsertMedia {
            window.dispatch_action(Box::new(crate::actions::InsertMedia), cx);
        }
        cx.notify();
    }

    /// The open menu, pointing at its query's start; closes it when the
    /// note can't take it (Read, focus elsewhere, a right-click menu).
    pub(crate) fn caret_menu_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.caret_menus.open.as_ref()?;
        if !self.editable() || !self.focus_handle(cx).is_focused(window) || self.ctx_menu.is_some() || !self.refresh_caret_menu() {
            self.caret_menus.open = None;
            return None;
        }
        let p = self.palette.clone();
        let anchor = self.caret_menus.open.as_ref()?.anchor;
        let line = self.caret_bounds(anchor);
        let menu = self.caret_menus.open.as_ref()?;
        let height = (menu.rows.len().max(1) as f32 * ROW).min(MAX_ROWS_HEIGHT) + CHROME;
        // Never under the formatting dock.
        let floor = f32::from(window.viewport_size().height).min(self.writing_floor());
        let (y, above) = place(f32::from(line.top()), f32::from(line.bottom()), floor, height);
        let position: Point<Pixels> = point(line.left(), px(y));

        let mut rows = gpui::div().id("caret-menu-rows").role(gpui::Role::ListBox).track_scroll(&menu.scroll).max_h(px(MAX_ROWS_HEIGHT)).overflow_y_scroll().flex().flex_col();
        if menu.rows.is_empty() {
            rows = rows.child(gpui::div().px(px(12.0)).py(px(10.0)).text_color(p.muted).child(crate::i18n::tr(menu.empty)));
        }
        for (index, row) in menu.rows.iter().enumerate() {
            let selected = index == menu.selected;
            let mut item = gpui::div()
                .id(("caret-menu-row", index))
                .named(gpui::Role::ListBoxOption, row.title.clone())
                .aria_selected(selected)
                .flex_none()
                .h(px(ROW))
                .px(px(12.0))
                .ui_row()
                .items_center()
                .gap(px(10.0))
                .rounded(px(12.0))
                .cursor_pointer()
                .font_weight(gpui::FontWeight(500.0))
                .when(selected, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
                .when(!selected, |d| d.hover(|s| s.bg(p.surface_high)))
                .child(gpui::div().flex_1().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(row.title.clone()));
            if !row.detail.is_empty() {
                item = item.child(gpui::div().flex_none().max_w(px(150.0)).overflow_hidden().whitespace_nowrap().text_ellipsis_start().text_color(if selected { p.on_secondary_container } else { p.muted }).child(row.detail.clone()));
            }
            rows = rows.child(item.on_click(cx.listener(move |view, _: &ClickEvent, window, cx| view.accept_caret_menu(index, window, cx))));
        }
        let card = gpui::div()
            .id("caret-menu")
            .occlude()
            .w(px(WIDTH))
            .p(px(6.0))
            .rounded(px(18.0))
            .border_1()
            .border_color(Palette::alpha(p.outline, 0.6))
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .text_color(p.text)
            .child(rows)
            .on_mouse_down_out(cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.caret_menus.open = None;
                cx.notify();
            }));
        let card = crate::glass::frosted(card, 18.0, p.surface, crate::glass::menu_alpha(p.dark)).shadow(crate::palette::Palette::drop_shadow(6.0, 20.0, 0.3));
        let corner = if above { Anchor::BottomLeft } else { Anchor::TopLeft };
        Some(gpui::deferred(gpui::anchored().anchor(corner).position(position).snap_to_window_with_margin(px(8.0)).child(card)).with_priority(2).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn every_entry_shows_until_something_is_typed() {
        let rows = slash_rows("");
        assert_eq!(rows.len(), SLASH.len());
        assert_eq!(rows[0].title, "Heading 1");
        assert_eq!(rows[12].choice, Choice::InsertMedia);
        assert_eq!(rows[13].choice, Choice::Snippet("[[‸]]".into()));
    }

    #[test]
    fn entries_filter_fuzzily_best_first() {
        assert_eq!(titles(&slash_rows("h2")), ["Heading 2"]);
        assert_eq!(titles(&slash_rows("code")), ["Code block"]);
        assert_eq!(titles(&slash_rows("tab")), ["Table"]);
        // "list" is a word start in both; "Bulleted" spends an early l.
        assert_eq!(titles(&slash_rows("list")), ["Numbered list", "Bulleted list"]);
        // A word start beats letters scattered in a longer label.
        assert_eq!(slash_rows("quo")[0].title, "Quote");
        assert_eq!(slash_rows("math")[0].title, "Maths block");
        assert!(slash_rows("zzz").is_empty());
    }

    #[test]
    fn the_query_ends_where_gtk_closes_the_menu() {
        let text = "Intro\n/hea";
        let anchor = 6;
        assert_eq!(menu_query(MenuKind::Slash, text, anchor, text.len()).as_deref(), Some("hea"));
        assert_eq!(menu_query(MenuKind::Slash, text, anchor, anchor + 1).as_deref(), Some(""));
        // The caret went before the slash, or the slash was deleted.
        assert_eq!(menu_query(MenuKind::Slash, text, anchor, anchor - 1), None);
        assert_eq!(menu_query(MenuKind::Slash, "Intro\nhea", anchor, 9), None);
        // A space, a new line or a bracket ends it.
        assert_eq!(menu_query(MenuKind::Slash, "/head x", 0, 7), None);
        assert_eq!(menu_query(MenuKind::Slash, "/head\n", 0, 6), None);
        assert_eq!(menu_query(MenuKind::Slash, "/a[", 0, 3), None);
        let long = format!("/{}", "a".repeat(81));
        assert_eq!(menu_query(MenuKind::Slash, &long, 0, long.len()), None);
        // Offsets past the text or inside a character.
        assert_eq!(menu_query(MenuKind::Slash, "/é", 0, 2), None);
        assert_eq!(menu_query(MenuKind::Slash, "/", 0, 5), None);
    }

    #[test]
    fn a_slash_opens_the_menu_only_at_a_word_start() {
        assert!(opens_slash(None));
        assert!(opens_slash(Some(' ')));
        assert!(opens_slash(Some('\n')));
        assert!(!opens_slash(Some('a')));
        assert!(!opens_slash(Some('/')));
    }

    #[test]
    fn snippets_replace_the_slash_and_put_the_caret_at_the_mark() {
        // "Notes\n/tab|" with the menu's query from byte 6.
        let insert = insert_for(&Choice::Snippet("| Column | Column |\n| --- | --- |\n| ‸ | |".into()), "Notes\n/tab", 6, 10);
        assert_eq!(insert.range, 6..10);
        assert_eq!(insert.text, "| Column | Column |\n| --- | --- |\n|  | |");
        assert_eq!(&insert.text[..insert.caret - 6], "| Column | Column |\n| --- | --- |\n| ");
        let heading = insert_for(&Choice::Snippet("# ‸".into()), "/h1", 0, 3);
        assert_eq!((heading.text.as_str(), heading.caret), ("# ", 2));
        let fence = insert_for(&Choice::Snippet("```\n‸\n```".into()), "a /co", 2, 4);
        assert_eq!((fence.text.as_str(), fence.caret), ("```\n\n```", 2 + 4));
        let callout = insert_for(&Choice::Snippet("> [!note] ‸\n> ".into()), "/", 0, 1);
        assert_eq!((callout.text.as_str(), callout.caret), ("> [!note] \n> ", 10));
        // Insert image or file… only takes the slash away.
        assert_eq!(insert_for(&Choice::InsertMedia, "abc /insert", 4, 9), Insert { range: 4..9, text: String::new(), caret: 4, wiki: None });
        // "Link to note" puts in [[]] and opens the note-link menu inside it.
        let link = insert_for(&Choice::Snippet("[[‸]]".into()), "see /li", 4, 7);
        assert_eq!(link, Insert { range: 4..7, text: "[[]]".into(), caret: 6, wiki: Some(6) });
    }

    #[test]
    fn a_link_target_closes_the_link_once() {
        // "See [[pla|]]" (auto-paired brackets): the target replaces the
        // query and the caret lands after the existing "]]".
        let text = "See [[pla]] now";
        let insert = insert_for(&Choice::Note("Plans".into()), text, 6, 9);
        assert_eq!(insert, Insert { range: 6..9, text: "Plans".into(), caret: 6 + 5 + 2, wiki: None });
        // Without the closing brackets they are added.
        let text = "See [[pla";
        let insert = insert_for(&Choice::Note("Plans#Goals".into()), text, 6, 9);
        assert_eq!(insert, Insert { range: 6..9, text: "Plans#Goals]]".into(), caret: 6 + 13, wiki: None });
        let create = insert_for(&Choice::Create("New idea".into()), "[[New idea]]", 2, 10);
        assert_eq!((create.text.as_str(), create.caret), ("New idea", 12));
    }

    #[test]
    fn the_link_query_needs_its_brackets() {
        let text = "See [[Pla]]";
        assert_eq!(menu_query(MenuKind::Wiki, text, 6, 9).as_deref(), Some("Pla"));
        assert_eq!(menu_query(MenuKind::Wiki, "See [[Notes#Go", 6, 14).as_deref(), Some("Notes#Go"));
        // Spaces are fine in note names; the brackets going ends it.
        assert_eq!(menu_query(MenuKind::Wiki, "[[My note", 2, 9).as_deref(), Some("My note"));
        assert_eq!(menu_query(MenuKind::Wiki, "See [Pla", 5, 8), None);
        assert_eq!(menu_query(MenuKind::Wiki, "[[a]] b", 2, 7), None);
    }

    #[test]
    fn arrows_wrap_and_the_menu_flips_above_near_the_bottom() {
        assert_eq!(step(0, 3, true), 1);
        assert_eq!(step(2, 3, true), 0);
        assert_eq!(step(0, 3, false), 2);
        assert_eq!(step(0, 0, true), 0);
        // Room below: under the line.
        assert_eq!(place(100.0, 120.0, 800.0, 300.0), (124.0, false));
        // No room below, room above: over the line.
        assert_eq!(place(600.0, 620.0, 800.0, 300.0), (596.0, true));
        // No room either way: below, snapped into the window by gpui.
        assert_eq!(place(200.0, 220.0, 400.0, 300.0), (224.0, false));
    }
}
