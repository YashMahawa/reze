//! The formatting buttons' and their keys' edits, and what they light.

use gpui::{Context, Window};
use reze_document::editing::{Block, Fence, Formats};

use super::NoteView;

/// Past this much selected text the buttons stay unlit: finding the
/// formats parses it again for each.
const MOST_PARSED: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Heading(usize),
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Link,
    NoteLink,
    Block(Block),
    Math,
    Fence(Fence),
    Table,
    Divider,
}

impl NoteView {
    /// The formats around the selection, kept until it or the text changes.
    pub(crate) fn formats(&self) -> Formats {
        let key = (self.revision(), self.selection.start, self.selection.end);
        if let Some((known, formats)) = self.formats.get() {
            if known == key {
                return formats;
            }
        }
        let (from, to) = (self.clamp(self.selection.start), self.clamp(self.selection.end));
        let (start, end) = (self.line_start(from), self.line_end(to));
        let line = self.text[..start].matches('\n').count();
        let fenced = matches!(reze_document::editing::enclosing_fence(&self.text, line), Some((Fence::Code | Fence::Maths, ..)));
        let formats = if fenced || end - start > MOST_PARSED {
            Formats::default()
        } else {
            let context = &self.text[start..end];
            let chars = |at: usize| context[..at - start].chars().count();
            reze_document::editing::formats_at(context, chars(from), chars(to))
        };
        self.formats.set(Some((key, formats)));
        formats
    }

    /// Turn `tool`'s format on or off around the selection.
    pub(crate) fn format(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        // A note just opened has no caret yet; the edit puts one there.
        self.caret_shown = true;
        let selection = self.selection.clone();
        let change = match tool {
            Tool::Heading(level) => crate::edit_keys::heading_lines(&self.text, selection, level),
            Tool::Bold => return self.toggle("**", cx),
            Tool::Italic => return self.toggle("*", cx),
            Tool::Strike => return self.toggle("~~", cx),
            Tool::Highlight => return self.toggle("==", cx),
            Tool::Code => return self.toggle("`", cx),
            Tool::Math => return self.toggle("$", cx),
            Tool::Link => return self.toggle_link(cx),
            Tool::NoteLink => crate::edit_keys::wikilink(&self.text, selection),
            Tool::Block(kind) => crate::edit_keys::block_lines(&self.text, selection, kind),
            Tool::Fence(fence) => crate::edit_keys::fence(&self.text, selection, fence),
            Tool::Table => crate::edit_keys::snippet(&self.text, self.caret(), "| Column | Column |\n| --- | --- |\n| ‸ | |"),
            Tool::Divider => crate::edit_keys::snippet(&self.text, self.caret(), "---\n‸"),
        };
        let empty_link = tool == Tool::NoteLink && change.text == "[[]]";
        let anchor = change.select.start;
        self.edit(change.range, &change.text, Some(change.select), "format", cx);
        if empty_link {
            self.open_caret_menu(crate::slash_menu::MenuKind::Wiki, anchor, cx);
        }
    }

    /// A shared key in a note being written.
    pub(super) fn format_key(&mut self, tool: Tool, _: &mut Window, cx: &mut Context<Self>) {
        self.format(tool, cx);
    }

}
