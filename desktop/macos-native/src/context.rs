//! The note views' right-click menu, as GTK's: Reze's drawn popover in
//! place of AppKit's stock menu, with GTK's items. Spelling suggestions
//! first (when the click is on a misspelling), then the edit actions that
//! apply, selection actions, and Find in note.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{sel, MainThreadMarker, Message};
use objc2_app_kit::{NSApplication, NSEvent, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSTextView, NSWorkspace};
use objc2_foundation::{NSRect, NSSize, NSString, NSURL};

use crate::i18n::tr;
use crate::popmenu::Entry;

enum Act {
    /// One of the spelling items the spell checker put in the menu.
    Item(Retained<NSMenuItem>),
    /// A standard text action, sent to the view.
    Send(Sel),
    Google(String),
    Assistant(String),
    Find,
}

/// Query-string encoding: unreserved bytes stay, the rest are %XX.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            b' ' => "+".to_owned(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn open(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Show the menu for a right-click on `view`; `menu` is AppKit's, which
/// holds the spelling suggestions the spell checker added.
pub fn show(view: &NSTextView, menu: &NSMenu, event: &NSEvent, find: impl Fn() + 'static) {
    let mtm = MainThreadMarker::from(view);
    let mut rows: Vec<(Entry, Option<Act>)> = Vec::new();
    fn separate(rows: &mut Vec<(Entry, Option<Act>)>) {
        if rows.last().is_some_and(|(entry, _)| !entry.title.is_empty()) {
            rows.push((Entry::separator(), None));
        }
    }
    for item in menu.itemArray().iter() {
        let action = item.action();
        let learn = action == Some(sel!(spellLearn:));
        let spelling = action == Some(sel!(spellReplace:)) || learn;
        let none = action.is_none() && item.title().to_string() == "No suggestions";
        if !(spelling || none) {
            continue;
        }
        if learn {
            separate(&mut rows);
        }
        let mut entry = Entry::new(item.title().to_string());
        entry.enabled = spelling;
        rows.push((entry, spelling.then(|| Act::Item(item.clone()))));
    }
    separate(&mut rows);

    let editable = view.isEditable();
    let range = view.selectedRange();
    let selected = (range.length > 0).then(|| view.string().substringWithRange(range).to_string()).filter(|text| !text.trim().is_empty());
    let mut add = |title: &str, enabled: bool, act: Act| {
        let mut entry = Entry::new(tr(title));
        entry.enabled = enabled;
        rows.push((entry, Some(act)));
    };
    if editable {
        let undo = view.undoManager();
        add("Undo", undo.as_ref().is_some_and(|undo| undo.canUndo()), Act::Send(sel!(undo:)));
        add("Redo", undo.as_ref().is_some_and(|undo| undo.canRedo()), Act::Send(sel!(redo:)));
    }
    separate(&mut rows);
    let mut add = |title: &str, enabled: bool, act: Act| {
        let mut entry = Entry::new(tr(title));
        entry.enabled = enabled;
        rows.push((entry, Some(act)));
    };
    if editable {
        add("Cut", selected.is_some(), Act::Send(sel!(cut:)));
    }
    add("Copy", range.length > 0, Act::Send(sel!(copy:)));
    if editable {
        let pasteable = unsafe { NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString) }.is_some();
        add("Paste", pasteable, Act::Send(sel!(paste:)));
        add("Paste as plain text", pasteable, Act::Send(sel!(pasteAsPlainText:)));
    }
    add("Select all", true, Act::Send(sel!(selectAll:)));
    if let Some(text) = &selected {
        separate(&mut rows);
        let mut add = |title: &str, act: Act| rows.push((Entry::new(tr(title)), Some(act)));
        add("Search Google", Act::Google(text.clone()));
        add("Ask ChatGPT…", Act::Assistant(text.clone()));
    }
    separate(&mut rows);
    rows.push((Entry::new(tr("Find in note")), Some(Act::Find)));

    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    let anchor = NSRect::new(point, NSSize::new(0.0, 0.0));
    let (entries, acts): (Vec<Entry>, Vec<Option<Act>>) = rows.into_iter().unzip();
    let target = view.retain();
    crate::popmenu::show(view, anchor, entries, false, move |index| {
        let app = NSApplication::sharedApplication(mtm);
        match acts.get(index) {
            Some(Some(Act::Item(item))) => {
                if let Some(action) = item.action() {
                    let to: Option<Retained<AnyObject>> = item.target();
                    unsafe { app.sendAction_to_from(action, to.as_deref(), Some(item)) };
                }
            }
            Some(Some(Act::Send(action))) => {
                unsafe { app.sendAction_to_from(*action, Some(&target), None) };
            }
            Some(Some(Act::Google(text))) => {
                let query = encode(text.trim());
                if query.len() <= 8000 {
                    open(&format!("https://www.google.com/search?q={query}"));
                }
            }
            Some(Some(Act::Assistant(text))) => {
                // As GTK: the selection goes to the clipboard to paste and
                // review there; nothing is sent on its own.
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                unsafe { board.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) };
                open("https://chatgpt.com/");
            }
            Some(Some(Act::Find)) => find(),
            _ => {}
        }
    });
}
