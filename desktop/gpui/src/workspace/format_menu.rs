//! The formatting dock's menus, as the window's popups opening upward.

use gpui::{Context, Pixels, Point, Window};
use smd_document::editing::{Block, Fence, Formats};

use super::popup::Item;
use super::Workspace;
use crate::i18n::tr;
use crate::note_view::dock::{details, lit, tool, Button};
use crate::note_view::Tool;

/// The keys as a menu writes them, on this system.
fn keys(other: &'static str, mac: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

impl Workspace {
    fn apply_format(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_note(window, cx);
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.format(tool, cx));
        }
    }

    fn formats(&self, cx: &gpui::App) -> Formats {
        self.current().map(|view| view.read(cx).formats()).unwrap_or_default()
    }

    /// The menu of `button`, its bottom left corner at `at`; `overflow` is
    /// what » holds.
    pub(super) fn open_format_menu(&mut self, button: Button, at: Point<Pixels>, overflow: &[Button], window: &mut Window, cx: &mut Context<Self>) {
        let items = match button {
            Button::Heading => self.heading_items(cx),
            Button::List => self.list_items(cx),
            Button::Insert => self.insert_items(),
            _ => self.overflow_items(at, overflow, cx),
        };
        self.open_menu_above(at, items, window, cx);
    }

    fn item(&self, id: &'static str, icon: &'static str, label: &'static str, keys: &str, tool: Tool) -> Item {
        Item::new(id, label, move |this, window, cx| this.apply_format(tool, window, cx)).icon(icon).keys(keys.to_owned())
    }

    fn heading_items(&self, cx: &gpui::App) -> Vec<Item> {
        let level = self.formats(cx).heading;
        vec![
            self.item("format-h1", "H1", tr("Heading 1"), keys("Ctrl+Shift+1", "⌃⌘1"), Tool::Heading(1)).checked(level == 1),
            self.item("format-h2", "H2", tr("Heading 2"), keys("Ctrl+Shift+2", "⌃⌘2"), Tool::Heading(2)).checked(level == 2),
            self.item("format-h3", "H3", tr("Heading 3"), keys("Ctrl+Shift+3", "⌃⌘3"), Tool::Heading(3)).checked(level == 3),
            self.item("format-paragraph", "Pilcrow", tr("Paragraph"), keys("Ctrl+Shift+0", "⌃⌘0"), Tool::Heading(0)).section(),
        ]
    }

    fn list_items(&self, cx: &gpui::App) -> Vec<Item> {
        let formats = self.formats(cx);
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
    fn overflow_items(&self, at: Point<Pixels>, gone: &[Button], cx: &gpui::App) -> Vec<Item> {
        let formats = self.formats(cx);
        let mut items = Vec::new();
        use Button::*;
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
                        this.open_menu_above(at, items, window, cx);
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

