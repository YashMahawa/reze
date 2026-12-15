//! GTK's caret menus. Typing `/` at the start of a line or after a space
//! offers headings, lists, a task, a quote, a callout, code, maths, a
//! table, a divider and a note link; `[[` offers the notes in the folder.
//! As in GTK the keyboard stays in the text: what is typed after `/` or
//! `[[` filters the menu (fuzzy, best first, the first match highlighted),
//! the arrow keys move, Return or Tab inserts, Escape closes, and deleting
//! the `/` (or typing a space) closes it. The choice replaces the `/` and
//! the query, the caret where `‸` is.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::sel;
use objc2_app_kit::{NSTextView, NSView};
use objc2_foundation::{NSRange, NSTimer};

use crate::caret_query::{self, SLASH};
use crate::popmenu::{self, CaretKey};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Slash,
    Wiki,
}

/// The open (or opening) caret menu.
struct Menu {
    view: Weak<NSTextView>,
    kind: Kind,
    /// UTF-16: the `/`, or just after `[[` (set when the menu first shows).
    anchor: Option<usize>,
    /// What the shown rows are (indexes into `SLASH` or `NOTES`).
    rows: Option<Vec<usize>>,
    /// Closes the menu when the text loses the keyboard.
    watch: Option<Retained<NSTimer>>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Each note's file name and its folder under the note's, as GTK lists them.
    static PLACES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn menu_view() -> Option<Retained<NSTextView>> {
    MENU.with(|menu| menu.borrow().as_ref().and_then(|menu| menu.view.load()))
}

fn start(view: &NSTextView, kind: Kind, anchor: Option<usize>) {
    close();
    let watch = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| {
        let Some(view) = menu_view() else { return close() };
        let me = Retained::as_ptr(&view).cast::<std::ffi::c_void>();
        let focused = view.window().is_some_and(|window| window.isKeyWindow() && window.firstResponder().is_some_and(|first| Retained::as_ptr(&first).cast() == me));
        if !focused {
            close();
        }
    });
    let watch = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.3, true, &watch) };
    MENU.with(|menu| *menu.borrow_mut() = Some(Menu { view: Weak::from(view), kind, anchor, rows: None, watch: Some(watch) }));
    // Once the typed character is in.
    let open = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| refresh());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &open) };
}

/// Close the caret menu, if one is open.
pub fn close() {
    if let Some(menu) = MENU.with(|menu| menu.borrow_mut().take()) {
        if let Some(watch) = menu.watch {
            watch.invalidate();
        }
        popmenu::close_caret();
    }
}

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
    start(view, Kind::Slash, Some(at));
}

/// The caret moved or the text changed: filter the open menu by what is
/// typed after `/` or `[[`, or close it.
pub fn caret_moved() {
    if MENU.with(|menu| menu.borrow().is_some()) {
        refresh();
    }
}

fn text(view: &NSTextView, from: usize, to: usize) -> String {
    view.string().substringWithRange(NSRange::new(from, to - from)).to_string()
}

fn refresh() {
    let Some(view) = menu_view() else { return close() };
    let Some(kind) = MENU.with(|menu| menu.borrow().as_ref().map(|menu| menu.kind)) else { return };
    let selection = view.selectedRange();
    let caret = selection.location;
    let length = view.string().length();
    let anchor = match MENU.with(|menu| menu.borrow().as_ref().and_then(|menu| menu.anchor)) {
        Some(anchor) => anchor,
        None => {
            MENU.with(|menu| menu.borrow_mut().as_mut().map(|menu| menu.anchor = Some(caret)));
            caret
        }
    };
    let query = match kind {
        Kind::Slash if selection.length == 0 && caret > anchor && anchor < length && text(&view, anchor, anchor + 1) == "/" => {
            text(&view, anchor + 1, caret)
        }
        Kind::Wiki if selection.length == 0 && caret >= anchor && anchor >= 2 && text(&view, anchor - 2, anchor) == "[[" => text(&view, anchor, caret),
        _ => return close(),
    };
    let rows = match kind {
        Kind::Slash if caret_query::slash_query_ok(&query) => caret_query::slash_matches(&query, crate::i18n::tr),
        Kind::Wiki if caret_query::wiki_query_ok(&query) => NOTES.with(|notes| caret_query::wiki_matches(&query, &notes.borrow())),
        _ => return close(),
    };
    if MENU.with(|menu| menu.borrow().as_ref().is_some_and(|menu| menu.rows.as_ref() == Some(&rows))) {
        return;
    }
    MENU.with(|menu| menu.borrow_mut().as_mut().map(|menu| menu.rows = Some(rows.clone())));
    let entries: Vec<popmenu::Entry> = if rows.is_empty() {
        let empty = match kind {
            Kind::Slash => "No matching blocks",
            Kind::Wiki => "No matching notes. Finish typing to link a new note.",
        };
        vec![popmenu::Entry { enabled: false, ..popmenu::Entry::new(crate::i18n::tr(empty)) }]
    } else {
        match kind {
            Kind::Slash => rows.iter().map(|&index| popmenu::Entry::new(crate::i18n::tr(SLASH[index].0))).collect(),
            // GTK's rows: the file name, its folder at the right; eight at most.
            Kind::Wiki => PLACES.with(|places| {
                let places = places.borrow();
                rows.iter()
                    .take(WIKI_ROWS)
                    .map(|&index| {
                        let (file, folder) = places.get(index).cloned().unwrap_or_default();
                        popmenu::Entry::new(file).with(None, &folder)
                    })
                    .collect()
            }),
        }
    };
    // Under the `/` (or the `[[`); the text view is flipped.
    let Some(layout) = (unsafe { view.layoutManager() }) else { return };
    let Some(container) = (unsafe { view.textContainer() }) else { return };
    let mark = if kind == Kind::Slash { anchor } else { anchor.saturating_sub(1) };
    let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(mark, 1), std::ptr::null_mut()) };
    let mut rect = layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
    let origin = view.textContainerOrigin();
    rect.origin.x += origin.x;
    rect.origin.y += origin.y;
    let host: &NSView = &view;
    popmenu::show_at_caret(host, rect, entries, move |index| chosen(index));
}

/// The text view's key commands while a menu is open: `true` when the
/// menu used the key.
pub fn command(selector: objc2::runtime::Sel) -> bool {
    if MENU.with(|menu| menu.borrow().is_none()) || !popmenu::caret_open() {
        return false;
    }
    if selector == sel!(moveUp:) {
        popmenu::caret_key(CaretKey::Up)
    } else if selector == sel!(moveDown:) {
        popmenu::caret_key(CaretKey::Down)
    } else if selector == sel!(insertNewline:) || selector == sel!(insertTab:) {
        // With nothing matching, Return is a new line again.
        let used = popmenu::caret_key(CaretKey::Choose);
        if !used {
            close();
        }
        used
    } else if selector == sel!(cancelOperation:) {
        close();
        true
    } else {
        false
    }
}

/// The row at `index` was chosen.
fn chosen(index: usize) {
    let Some(view) = menu_view() else { return };
    let Some((kind, anchor, Some(rows))) = MENU.with(|menu| menu.borrow().as_ref().map(|menu| (menu.kind, menu.anchor, menu.rows.clone()))) else { return };
    let Some(&row) = rows.get(index) else { return };
    let Some(anchor) = anchor else { return };
    close();
    let caret = view.selectedRange().location.max(anchor);
    match kind {
        Kind::Slash => {
            let (head, tail) = caret_query::split_template(SLASH[row].1);
            let at = anchor + head.encode_utf16().count();
            crate::pairs::replace(&view, NSRange::new(anchor, caret - anchor), &format!("{head}{tail}"), NSRange::new(at, 0));
        }
        Kind::Wiki => {
            let Some(name) = NOTES.with(|notes| notes.borrow().get(row).cloned()) else { return };
            let string = view.string();
            let closes = string.length() >= caret + 2 && string.substringWithRange(NSRange::new(caret, 2)).to_string() == "]]";
            let after = anchor + name.encode_utf16().count() + if closes { 2 } else { 0 };
            crate::pairs::replace(&view, NSRange::new(anchor, caret - anchor), &name, NSRange::new(after, 0));
        }
    }
}

/// The `[[` menu's most rows, as GTK's.
const WIKI_ROWS: usize = 8;

/// Notes under `folder` (three levels down, at most 60), by name: each
/// note's name, file name and folder under `folder`.
fn notes(folder: &std::path::Path) -> Vec<(String, String, String)> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, depth: u8, out: &mut Vec<(String, String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || out.len() >= 60 {
                continue;
            }
            if path.is_dir() {
                if depth < 3 {
                    walk(root, &path, depth + 1, out);
                }
            } else if matches!(path.extension().and_then(|e| e.to_str()), Some("md" | "smd" | "reze")) {
                if let Some(stem) = path.file_stem() {
                    let place = dir.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                    out.push((stem.to_string_lossy().to_string(), name, place));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, folder, 0, &mut out);
    out.sort_by_key(|(name, file, _)| (name.to_lowercase(), file.clone()));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// GTK's `[[` menu: the notes in the note's folder, filtered by what is
/// typed between the brackets; the choice goes between them and the caret
/// after them.
pub fn wiki(view: &NSTextView, folder: Option<std::path::PathBuf>) {
    let Some(folder) = folder else { return };
    let list = notes(&folder);
    if list.is_empty() {
        return;
    }
    PLACES.with(|places| *places.borrow_mut() = list.iter().map(|(_, file, folder)| (file.clone(), folder.clone())).collect());
    NOTES.with(|notes| *notes.borrow_mut() = list.into_iter().map(|(name, _, _)| name).collect());
    start(view, Kind::Wiki, None);
}
