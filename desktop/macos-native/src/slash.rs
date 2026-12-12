//! GTK's `/` insert menu: typing `/` at the start of a line or after a
//! space offers headings, lists, a task, a quote, a callout, code, maths,
//! a table, a divider and a note link; the choice replaces the `/`, the
//! caret where `‸` is.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSMenu, NSMenuItem, NSTextView, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRange, NSString};

/// GTK's list (`editing.rs` `SLASH`), without its file picker.
const SLASH: &[(&str, &str)] = &[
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
    ("Link to note", "[[‸]]"),
];

thread_local! {
    static VIEW: RefCell<Option<Weak<NSTextView>>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(noteChosen:))]
        fn note(&self, item: &NSMenuItem) {
            note_chosen(item.tag());
        }

        #[unsafe(method(slashChosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) else { return };
            let Some((_, template)) = SLASH.get(item.tag().max(0) as usize) else { return };
            let caret = view.selectedRange().location;
            let string = view.string();
            if caret == 0 || string.substringWithRange(NSRange::new(caret - 1, 1)).to_string() != "/" {
                return;
            }
            let (head, tail) = template.split_once('‸').unwrap_or((template, ""));
            let at = caret - 1 + head.encode_utf16().count();
            crate::pairs::replace(&view, NSRange::new(caret - 1, 1), &format!("{head}{tail}"), NSRange::new(at, 0));
        }
    }
);

/// After `/` was typed at `at` (UTF-16, before the `/`): open the menu once
/// the character is in, when the `/` starts a word.
pub fn typed(view: &NSTextView, at: usize) {
    let string = view.string();
    if at > 0 {
        let before = string.substringWithRange(NSRange::new(at - 1, 1)).to_string();
        if !before.chars().all(char::is_whitespace) {
            return;
        }
    }
    VIEW.with(|slot| *slot.borrow_mut() = Some(Weak::from(view)));
    let open = block2::RcBlock::new(|_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
        if let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) {
            show(&view);
        }
    });
    unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &open) };
}

fn show(view: &NSTextView) {
    let mtm = MainThreadMarker::from(view);
    let caret = view.selectedRange().location;
    if caret == 0 || view.string().substringWithRange(NSRange::new(caret - 1, 1)).to_string() != "/" {
        return;
    }
    let target = TARGET.with(|slot| slot.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone());
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (index, (title, _)) in SLASH.iter().enumerate() {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(sel!(slashChosen:)), &NSString::from_str(""))
        };
        let object: &AnyObject = &target;
        unsafe { item.setTarget(Some(object)) };
        item.setTag(index as isize);
        menu.addItem(&item);
    }
    // Under the caret (the text view is flipped).
    let Some(layout) = (unsafe { view.layoutManager() }) else { return };
    let Some(container) = (unsafe { view.textContainer() }) else { return };
    let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(caret - 1, 1), std::ptr::null_mut()) };
    let mut rect = unsafe { layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container) };
    let origin = view.textContainerOrigin();
    rect.origin.x += origin.x;
    rect.origin.y += origin.y;
    let host: &NSView = view;
    // The first item under the caret, highlighted, as GTK opens it.
    menu.popUpMenuPositioningItem_atLocation_inView(menu.itemAtIndex(0).as_deref(), NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height + 4.0), Some(host));
}

thread_local! {
    static NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Notes under `folder` (three levels down, at most 60), by name.
fn notes(folder: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, depth: u8, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || out.len() >= 60 {
                continue;
            }
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, depth + 1, out);
                }
            } else if matches!(path.extension().and_then(|e| e.to_str()), Some("md" | "smd" | "reze")) {
                if let Some(stem) = path.file_stem() {
                    out.push(stem.to_string_lossy().to_string());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, 0, &mut out);
    out.sort_by_key(|name| name.to_lowercase());
    out.dedup();
    out
}

/// GTK's `[[` menu: the notes in the note's folder; the choice goes
/// between the brackets and the caret after them.
pub fn wiki(view: &NSTextView, folder: Option<std::path::PathBuf>) {
    let Some(folder) = folder else { return };
    let list = notes(&folder);
    if list.is_empty() {
        return;
    }
    NOTES.with(|notes| *notes.borrow_mut() = list);
    VIEW.with(|slot| *slot.borrow_mut() = Some(Weak::from(view)));
    let open = block2::RcBlock::new(|_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
        if let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) {
            show_notes(&view);
        }
    });
    unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &open) };
}

fn show_notes(view: &NSTextView) {
    let mtm = MainThreadMarker::from(view);
    let target = TARGET.with(|slot| slot.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone());
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    NOTES.with(|notes| {
        for (index, name) in notes.borrow().iter().enumerate() {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(sel!(noteChosen:)), &NSString::from_str(""))
            };
            let object: &AnyObject = &target;
            unsafe { item.setTarget(Some(object)) };
            item.setTag(index as isize);
            menu.addItem(&item);
        }
    });
    let caret = view.selectedRange().location;
    let Some(layout) = (unsafe { view.layoutManager() }) else { return };
    let Some(container) = (unsafe { view.textContainer() }) else { return };
    let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(caret.saturating_sub(1), 1), std::ptr::null_mut()) };
    let mut rect = unsafe { layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container) };
    let origin = view.textContainerOrigin();
    rect.origin.x += origin.x;
    rect.origin.y += origin.y;
    let host: &NSView = view;
    // The first item under the caret, highlighted, as GTK opens it.
    menu.popUpMenuPositioningItem_atLocation_inView(menu.itemAtIndex(0).as_deref(), NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height + 4.0), Some(host));
}

/// A note was chosen from the `[[` menu.
pub(crate) fn note_chosen(index: isize) {
    let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) else { return };
    let Some(name) = NOTES.with(|notes| notes.borrow().get(index.max(0) as usize).cloned()) else { return };
    let caret = view.selectedRange().location;
    let string = view.string();
    let closes = string.length() >= caret + 2 && string.substringWithRange(NSRange::new(caret, 2)).to_string() == "]]";
    let after = caret + name.encode_utf16().count() + if closes { 2 } else { 0 };
    crate::pairs::replace(&view, NSRange::new(caret, 0), &name, NSRange::new(after, 0));
}
