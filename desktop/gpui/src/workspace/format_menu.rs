//! The formatting dock's menus, as the window's popups opening upward.

use gpui::{Context, Pixels, Point, Window};
use reze_document::editing::{Block, Fence, Formats};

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
    /// what did not fit in the bar.
    pub(super) fn open_format_menu(&mut self, button: Button, at: Point<Pixels>, overflow: &[Button], window: &mut Window, cx: &mut Context<Self>) {
        let items = match button {
            Button::Heading => self.heading_items(cx),
            Button::List => self.list_items(cx),
            // "+": what did not fit, as tiles, over the inserts.
            _ => {
                let mut items = self.overflow_items(at, overflow, cx);
                let split = !items.is_empty();
                items.extend(self.insert_items().into_iter().enumerate().map(|(index, item)| if split && index == 0 { item.section() } else { item }));
                items
            }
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

    /// The buttons that did not fit, as tiles named by their tooltips.
    fn overflow_items(&self, at: Point<Pixels>, gone: &[Button], cx: &gpui::App) -> Vec<Item> {
        let formats = self.formats(cx);
        use Button::*;
        gone.iter().copied().map(|button| {
            let (icon, label, keys) = details(button);
            let id = ["format-o-heading", "", "", "format-o-strike", "format-o-highlight", "format-o-code", "format-o-link", "format-o-note", "format-o-list", "format-o-task", "format-o-quote", "format-o-math", ""][button as usize];
            let item = match tool(button) {
                Some(tool) => self.item(id, icon, label, keys, tool),
                // These open their own menu where this one was.
                None => Item::new(id, label, move |this, window, cx| {
                    let items = match button {
                        Heading => this.heading_items(cx),
                        _ => this.list_items(cx),
                    };
                    this.open_menu_above(at, items, window, cx);
                })
                .icon(icon),
            };
            item.checked(lit(button, formats)).tile()
        }).collect()
    }
}
