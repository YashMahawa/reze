//! GTK's auto-pairing in the editor: typing an opening bracket, quote,
//! backtick or `$` adds its partner, typing the closer over it steps past,
//! typing an opener over a selection wraps it, and Backspace between an
//! empty pair deletes both. The rules are the shared ones
//! (`smd_document::editing`); this only maps them onto `NSTextView`.

use std::cell::Cell;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEventType, NSTextView};
use objc2_foundation::{MainThreadMarker, NSRange, NSString};
use smd_document::editing as edit;

thread_local! {
    /// Set while a pair edit is being applied (its own change passes).
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Settings › Writing › Auto-pair brackets and quotes (on by default).
pub fn on() -> bool {
    ON.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = crate::theme::load()["auto_pair"].as_bool().unwrap_or(true);
            cell.set(Some(on));
            on
        })
    })
}

pub fn set(on: bool) {
    ON.with(|cell| cell.set(Some(on)));
    let _ = crate::theme::save("auto_pair", serde_json::Value::Bool(on));
}

fn utf16(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The text up to `at` (UTF-16) and from it to the end of the next line,
/// as GTK's `pair_context`.
fn context(string: &NSString, at: usize) -> (String, String) {
    let before = string.substringToIndex(at).to_string();
    let rest = string.substringFromIndex(at).to_string();
    let mut cut = rest.len();
    let mut lines = rest.match_indices('\n');
    if let (Some(_), Some((second, _))) = (lines.next(), lines.next()) {
        cut = second;
    } else if let Some(first) = rest.find('\n') {
        // Only one line break: to the end of the following line.
        cut = rest[first + 1..].find('\n').map_or(rest.len(), |end| first + 1 + end);
    }
    (before, rest[..cut].to_owned())
}

pub(crate) fn replace(view: &NSTextView, range: NSRange, text: &str, selection: NSRange) {
    BUSY.with(|busy| busy.set(true));
    let text = NSString::from_str(text);
    let _: () = unsafe { msg_send![view, insertText: &*text, replacementRange: range] };
    BUSY.with(|busy| busy.set(false));
    view.setSelectedRange(selection);
}

fn from_keyboard(view: &NSTextView) -> bool {
    let mtm = MainThreadMarker::from(view);
    NSApplication::sharedApplication(mtm).currentEvent().is_some_and(|event| event.r#type() == NSEventType::KeyDown)
}

/// `textView:shouldChangeTextInRange:replacementString:`: `true` when the
/// typed character was handled here (the view must not insert it).
pub fn typed(view: &NSTextView, range: NSRange, replacement: Option<&NSString>) -> bool {
    if BUSY.with(Cell::get) || !view.isEditable() {
        return false;
    }
    let Some(replacement) = replacement.map(|text| text.to_string()) else { return false };
    let mut chars = replacement.chars();
    let (Some(typed), None) = (chars.next(), chars.next()) else { return false };
    if typed == '/' && range.length == 0 && from_keyboard(view) {
        // The `/` goes in; the insert menu opens after it.
        crate::slash::typed(view, range.location);
        return false;
    }
    if !(edit::pair(typed).is_some() || ")]}".contains(typed)) || !on() || !from_keyboard(view) {
        return false;
    }
    let string: Retained<NSString> = view.string();
    if range.length > 0 {
        // Typing an opener over a selection wraps it.
        let Some(close) = edit::pair(typed) else { return false };
        let inner = string.substringWithRange(range).to_string();
        let length = utf16(&inner);
        replace(view, range, &format!("{typed}{inner}{close}"), NSRange::new(range.location + typed.len_utf16(), length));
        return true;
    }
    let (before, after) = context(&string, range.location);
    let Some(change) = edit::type_pair(typed, &before, &after) else { return false };
    let back: usize = before.chars().rev().take(change.delete_before).map(char::len_utf16).sum();
    let forward: usize = after.chars().take(change.delete_after).map(char::len_utf16).sum();
    let from = range.location - back;
    let caret = from + utf16(&change.insert.chars().take(change.caret).collect::<String>());
    replace(view, NSRange::new(from, back + forward), &change.insert, NSRange::new(caret, 0));
    true
}

/// Backspace between an empty pair deletes both; `true` when handled.
pub fn backspace(view: &NSTextView) -> bool {
    if !view.isEditable() || !on() {
        return false;
    }
    let selection = view.selectedRange();
    if selection.length > 0 || selection.location == 0 {
        return false;
    }
    let string: Retained<NSString> = view.string();
    let (before, after) = context(&string, selection.location);
    let Some((back, forward)) = edit::backspace_pair(&before, &after) else { return false };
    let back16: usize = before.chars().rev().take(back).map(char::len_utf16).sum();
    let forward16: usize = after.chars().take(forward).map(char::len_utf16).sum();
    let from = selection.location - back16;
    replace(view, NSRange::new(from, back16 + forward16), "", NSRange::new(from, 0));
    true
}

/// Settings › Writing › LaTeX autofix on paste (on by default).
pub fn latex_autofix() -> bool {
    crate::theme::load()["latex_autofix"].as_bool().unwrap_or(true)
}

/// GTK's text paste: a link over a selection becomes a Markdown link, a
/// YouTube link a card, a bare URL an autolink; rich text comes in as
/// Markdown; plain text has its LaTeX repaired. `false` when the clipboard
/// has no text (the view's own paste runs).
pub fn paste(view: &NSTextView) -> bool {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeString};
    if !view.isEditable() {
        return false;
    }
    let board = NSPasteboard::generalPasteboard();
    let text = board.stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string());
    let html = board.stringForType(unsafe { NSPasteboardTypeHTML }).map(|text| text.to_string());
    let selection = view.selectedRange();
    let string: Retained<NSString> = view.string();
    let selected = string.substringWithRange(selection).to_string();
    // GTK's 16 384 characters before the caret, as UTF-16 here (a split
    // surrogate at the cut only costs that one character).
    let start = selection.location.saturating_sub(16_384);
    let before = string.substringWithRange(NSRange::new(start, selection.location - start)).to_string();
    let insert = if let Some(link) = text.as_deref().and_then(|text| edit::paste_text(text, &selected, &before, true)) {
        link
    } else if let Some(markdown) = html
        .filter(|_| !edit::in_code(&before))
        .map(|html| edit::html_to_markdown(&html))
        .filter(|markdown| !markdown.is_empty() && !text.as_deref().is_some_and(|text| text.trim() == markdown))
    {
        markdown
    } else if let Some(text) = text {
        if latex_autofix() {
            smd_document::repair::repair_pasted(&text, &before)
        } else {
            text
        }
    } else {
        return false;
    };
    // A YouTube card is a block of its own, like a picture.
    let insert = if insert.starts_with("[![YouTube video](") {
        let at_line_start = before.is_empty() || before.ends_with('\n');
        format!("{}{insert}\n", if at_line_start { "" } else { "\n\n" })
    } else {
        insert
    };
    let caret = selection.location + utf16(&insert);
    replace(view, selection, &insert, NSRange::new(caret, 0));
    true
}
