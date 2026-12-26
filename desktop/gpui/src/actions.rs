//! Every command the app answers, as GPUI actions, and their keys: the
//! shared shortcut table (`reze_services::shortcuts`, GTK's actions and
//! defaults) for the app's commands, and the editor's own keys. Ctrl in
//! the table is Command on macOS, as the AppKit app has it.

use gpui::{actions, App, KeyBinding, KeyBindingContextPredicate};

actions!(
    editor,
    [
        Left, Right, Up, Down, SelectLeft, SelectRight, SelectUp, SelectDown, WordLeft, WordRight, SelectWordLeft,
        SelectWordRight, Home, End, SelectHome, SelectEnd, DocStart, DocEnd, PageUp, PageDown, SelectAll, Backspace,
        Delete, DeleteWordLeft, DeleteWordRight, Enter, Tab, Untab, Copy, Cut, Paste, Undo, Redo, Bold, Italic,
        InlineCode, Strikethrough, InsertLink, Heading1, Heading2, Heading3, Heading4, Heading5, Heading6, Paragraph, ToggleTask, ZoomIn, ZoomOut,
        ZoomReset, Escape, InlineMath, Highlight, NoteLink, BulletList, TaskList, QuoteLines, PastePlain, OpenContextMenu, SelectDocStart, SelectDocEnd
    ]
);

actions!(
    reze,
    [
        NewWindow, NewNote, Open, OpenFolder, Save, SaveAs, Find, Replace, FindNext, FindPrevious, FindWord, FindRegex,
        QuickSwitcher, SearchFolder, CloseTab, NextTab, PreviousTab, MoveTabLeft, MoveTabRight, ReopenTab, Tab1, Tab2,
        Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, Tab9, CloseWindow, Settings, Fullscreen, TypewriterScroll, ModeLive,
        ModeSource, ModeRead, ModeSplit, ToggleSidebar, ExportPdf, Quit, About, ReviewRepairs, DetachTab,
        InsertMedia, ShareNote, ToggleTheme, HideApp, MinimizeWindow
    ]
);

// The formatting buttons from the keyboard: Alt+F10 goes to them.
actions!(format_bar, [ToggleFormatBar, FocusFormatting, FormatPrevious, FormatNext, FormatFirst, FormatLast, FormatActivate, FormatLeave]);

// Tab and Shift+Tab walk the window's focus stops, as GTK's focus chain;
// the editor keeps Tab for indenting (its binding is deeper).
actions!(focus, [FocusNext, FocusPrevious]);

pub fn app_action(id: &str) -> Option<Box<dyn gpui::Action>> {
    Some(match id {
        "new_window" => Box::new(NewWindow),
        "new_note" => Box::new(NewNote),
        "open" => Box::new(Open),
        "save" => Box::new(Save),
        "save_as" => Box::new(SaveAs),
        "undo" => Box::new(Undo),
        "redo" => Box::new(Redo),
        "find" => Box::new(Find),
        "replace" => Box::new(Replace),
        "find-word" => Box::new(FindWord),
        "find-regex" => Box::new(FindRegex),
        "find_next" => Box::new(FindNext),
        "find_previous" => Box::new(FindPrevious),
        "quick_switcher" => Box::new(QuickSwitcher),
        "search_folder" => Box::new(SearchFolder),
        "close_tab" => Box::new(CloseTab),
        "next_tab" => Box::new(NextTab),
        "previous_tab" => Box::new(PreviousTab),
        "move_tab_left" => Box::new(MoveTabLeft),
        "move_tab_right" => Box::new(MoveTabRight),
        "reopen_tab" => Box::new(ReopenTab),
        "tab_1" => Box::new(Tab1),
        "tab_2" => Box::new(Tab2),
        "tab_3" => Box::new(Tab3),
        "tab_4" => Box::new(Tab4),
        "tab_5" => Box::new(Tab5),
        "tab_6" => Box::new(Tab6),
        "tab_7" => Box::new(Tab7),
        "tab_8" => Box::new(Tab8),
        "tab_9" => Box::new(Tab9),
        "close_window" => Box::new(CloseWindow),
        "settings" => Box::new(Settings),
        "fullscreen" => Box::new(Fullscreen),
        "zoom_in" => Box::new(ZoomIn),
        "zoom_out" => Box::new(ZoomOut),
        "zoom_reset" => Box::new(ZoomReset),
        "typewriter_scroll" => Box::new(TypewriterScroll),
        "mode_live" => Box::new(ModeLive),
        "mode_editor" => Box::new(ModeSource),
        "mode_reader" => Box::new(ModeRead),
        "mode_split" => Box::new(ModeSplit),
        "export_pdf" => Box::new(ExportPdf),
        "review_repairs" => Box::new(ReviewRepairs),
        "detach_tab" => Box::new(DetachTab),
        "toggle_sidebar" => Box::new(ToggleSidebar),
        "open_folder" => Box::new(OpenFolder),
        "share" => Box::new(ShareNote),
        "toggle_theme" => Box::new(ToggleTheme),
        "insert_media" => Box::new(InsertMedia),
        "format_buttons" => Box::new(ToggleFormatBar),
        _ => return None,
    })
}

/// A shared-table combination as a GPUI keystroke ("Ctrl+Shift+T" →
/// "secondary-shift-t").
pub fn keystroke(combo: &reze_services::shortcuts::Combo) -> String {
    let mut parts = Vec::new();
    if combo.ctrl {
        parts.push("secondary".to_owned());
    }
    if combo.alt {
        parts.push("alt".to_owned());
    }
    if combo.shift {
        parts.push("shift".to_owned());
    }
    let key = match combo.key.as_str() {
        "PgUp" => "pageup".to_owned(),
        "PgDown" => "pagedown".to_owned(),
        "Tab" => "tab".to_owned(),
        "Esc" => "escape".to_owned(),
        other if other.len() > 1 && other.starts_with('F') => other.to_ascii_lowercase(),
        other => other.to_ascii_lowercase(),
    };
    parts.push(key);
    parts.join("-")
}

/// A binding with "secondary" as Command on macOS and Ctrl elsewhere.
pub fn key<A: gpui::Action>(cx: &App, keys: &str, action: A, context: Option<&str>) -> KeyBinding {
    let keys = keys.replace("secondary", if cfg!(target_os = "macos") { "cmd" } else { "ctrl" });
    let predicate = context.map(|context| std::rc::Rc::new(KeyBindingContextPredicate::parse(context).expect("context")));
    KeyBinding::load(&keys, Box::new(action), predicate, false, None, cx).expect("a valid key binding")
}

/// The keys a Mac expects beside, or instead of, the shared table's, with
/// how they read: Chrome's and Safari's for tabs, the usual ones for find.
/// A command the person has rebound keeps only their keys.
const MAC_KEYS: &[(&str, &str, &str)] = &[
    ("next_tab", "ctrl-tab", "⌃Tab"),
    ("next_tab", "cmd-}", "⇧⌘]"),
    ("next_tab", "cmd-alt-right", "⌥⌘→"),
    ("previous_tab", "ctrl-shift-tab", "⌃⇧Tab"),
    ("previous_tab", "cmd-{", "⇧⌘["),
    ("previous_tab", "cmd-alt-left", "⌥⌘←"),
    ("replace", "cmd-alt-f", "⌥⌘F"),
    ("find_next", "cmd-g", "⌘G"),
    ("find_previous", "cmd-shift-g", "⇧⌘G"),
    ("find-word", "cmd-alt-w", "⌥⌘W"),
    ("find-regex", "cmd-alt-r", "⌥⌘R"),
    ("fullscreen", "ctrl-cmd-f", "⌃⌘F"),
];

/// Shared defaults that never reach the app on a Mac, or would take a letter
/// away: Hide, the app switcher, Show Desktop, and Option-W/R, which type ∑ ®.
const MAC_TAKEN: &[&str] = &["cmd-h", "cmd-tab", "cmd-shift-tab", "f11", "alt-w", "alt-r"];

fn untouched(table: &reze_services::shortcuts::Bindings, id: &str) -> bool {
    table.combos(id) == reze_services::shortcuts::Bindings::default().combos(id)
}

fn mac_form(combo: &reze_services::shortcuts::Combo) -> String {
    keystroke(combo).replace("secondary", "cmd")
}

fn mac_label(combo: &reze_services::shortcuts::Combo) -> String {
    let mut text = String::new();
    if combo.alt {
        text.push('⌥');
    }
    if combo.shift {
        text.push('⇧');
    }
    if combo.ctrl {
        text.push('⌘');
    }
    text.push_str(&combo.key);
    text
}

fn mac_shown(table: &reze_services::shortcuts::Bindings, id: &str) -> Vec<String> {
    let extra = MAC_KEYS.iter().filter(|(of, ..)| *of == id && untouched(table, id)).map(|(.., label)| (*label).to_owned());
    let kept = table.combos(id).into_iter().filter(|combo| !MAC_TAKEN.contains(&mac_form(combo).as_str()));
    extra.chain(kept.map(|combo| mac_label(&combo))).collect()
}

/// Every key that runs a shared-table command here, as it is written.
pub fn shown(id: &str) -> Vec<String> {
    let table = crate::keymap::current();
    if cfg!(target_os = "macos") {
        mac_shown(&table, id)
    } else {
        table.combos(id).into_iter().map(|combo| combo.label()).collect()
    }
}

/// The keys no shared command has.
fn mac_only(cx: &App) -> Vec<KeyBinding> {
    vec![key(cx, "cmd-h", HideApp, None), key(cx, "cmd-m", MinimizeWindow, None)]
}

pub fn bind(cx: &mut App) {
    let table = crate::keymap::current();
    let mac = cfg!(target_os = "macos");
    // The Mac's own keys first: a menu shows the first key bound.
    if mac {
        let extra = MAC_KEYS.iter().filter(|(id, ..)| untouched(&table, id));
        let extra: Vec<KeyBinding> = extra.filter_map(|(id, keys, _)| KeyBinding::load(keys, app_action(id)?, None, false, None, cx).ok()).collect();
        cx.bind_keys(extra);
    }
    let mut keys = Vec::new();
    for shortcut in reze_services::shortcuts::SHORTCUTS {
        for combo in table.combos(shortcut.id) {
            let twin = crate::keymap::keypad_twin(&combo);
            for combo in std::iter::once(combo).chain(twin) {
                let text = keystroke(&combo).replace("secondary", if mac { "cmd" } else { "ctrl" });
                if mac && MAC_TAKEN.contains(&text.as_str()) {
                    continue;
                }
                if let Some(action) = app_action(shortcut.id) {
                    // Text fields undo their own typing, so Undo stays with the note.
                    let context = (shortcut.id == "undo").then(|| KeyBindingContextPredicate::parse("Editor").unwrap().into());
                    keys.push(KeyBinding::load(&text, action, context, false, None, cx).ok());
                }
            }
        }
    }
    cx.bind_keys(keys.into_iter().flatten());
    if mac {
        cx.bind_keys(mac_only(cx));
        cx.on_action(|_: &HideApp, cx| cx.hide());
        cx.on_action(|_: &MinimizeWindow, cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.minimize_window());
            }
        });
    }
    let editor = Some("Editor");
    let bindings = [
        key(cx, "left", Left, editor),
        key(cx, "right", Right, editor),
        key(cx, "up", Up, editor),
        key(cx, "down", Down, editor),
        key(cx, "shift-left", SelectLeft, editor),
        key(cx, "shift-right", SelectRight, editor),
        key(cx, "shift-up", SelectUp, editor),
        key(cx, "shift-down", SelectDown, editor),
        key(cx, "home", Home, editor),
        key(cx, "end", End, editor),
        key(cx, "shift-home", SelectHome, editor),
        key(cx, "shift-end", SelectEnd, editor),
        key(cx, "pageup", PageUp, editor),
        key(cx, "pagedown", PageDown, editor),
        key(cx, "backspace", Backspace, editor),
        key(cx, "shift-backspace", Backspace, editor),
        key(cx, "delete", Delete, editor),
        key(cx, "enter", Enter, editor),
        key(cx, "shift-enter", Enter, editor),
        key(cx, "tab", Tab, editor),
        key(cx, "shift-tab", Untab, editor),
        key(cx, "secondary-a", SelectAll, editor),
        key(cx, "secondary-c", Copy, editor),
        key(cx, "secondary-insert", Copy, editor),
        // With focus elsewhere in the window, the note's selection still
        // copies (GTK's window-wide Ctrl+C); text fields copy their own.
        key(cx, "secondary-c", Copy, Some("Workspace")),
        key(cx, "secondary-insert", Copy, Some("Workspace")),
        key(cx, "secondary-x", Cut, editor),
        key(cx, "secondary-v", Paste, editor),
        key(cx, "secondary-z", Undo, editor),
        key(cx, "secondary-shift-z", Redo, editor),
        key(cx, "secondary-b", Bold, editor),
        key(cx, "secondary-i", Italic, editor),
        key(cx, "secondary-e", InlineCode, editor),
        key(cx, "secondary-k", InsertLink, editor),
        key(cx, "secondary-shift-x", Strikethrough, editor),
        // GTK's editor keys: Ctrl+Shift+M wraps inline maths, Ctrl+Shift+V
        // pastes plain text. Ctrl+1…6 (the tab keys) set headings there.
        key(cx, "secondary-shift-m", InlineMath, editor),
        key(cx, "secondary-shift-v", PastePlain, editor),
        key(cx, "secondary-shift-e", Highlight, editor),
        key(cx, "secondary-shift-l", BulletList, editor),
        key(cx, "secondary-shift-c", TaskList, editor),
        key(cx, "secondary-shift-k", NoteLink, editor),
        // ⇧⌘Q logs a Mac out, so Quote is ⇧⌘. there.
        key(cx, if mac { "cmd->" } else { "ctrl-shift-q" }, QuoteLines, editor),
        key(cx, "alt-f10", FocusFormatting, Some("Workspace")),
        key(cx, "secondary-shift-d", ToggleFormatBar, None),
        key(cx, "up", FormatActivate, Some("FormatBar")),
        key(cx, "tab", FormatNext, Some("FormatBar")),
        key(cx, "shift-tab", FormatPrevious, Some("FormatBar")),
        key(cx, "left", FormatPrevious, Some("FormatBar")),
        key(cx, "right", FormatNext, Some("FormatBar")),
        key(cx, "home", FormatFirst, Some("FormatBar")),
        key(cx, "end", FormatLast, Some("FormatBar")),
        key(cx, "enter", FormatActivate, Some("FormatBar")),
        key(cx, "space", FormatActivate, Some("FormatBar")),
        key(cx, "down", FormatActivate, Some("FormatBar")),
        key(cx, "escape", FormatLeave, Some("FormatBar")),
        key(cx, "up", FormatPrevious, Some("Menu")),
        key(cx, "down", FormatNext, Some("Menu")),
        key(cx, "enter", FormatActivate, Some("Menu")),
        key(cx, "space", FormatActivate, Some("Menu")),
        key(cx, "secondary-shift-1", Heading1, editor),
        key(cx, "secondary-shift-2", Heading2, editor),
        key(cx, "secondary-shift-0", Paragraph, editor),
        key(cx, "secondary-enter", ToggleTask, editor),
        // GTK's popover keys for the right-click menu.
        key(cx, "menu", OpenContextMenu, editor),
        key(cx, "shift-f10", OpenContextMenu, editor),
        key(cx, "escape", Escape, None),
        key(cx, "secondary-c", Copy, Some("Workspace")),
        key(cx, "tab", FocusNext, Some("Workspace")),
        key(cx, "shift-tab", FocusPrevious, Some("Workspace")),
    ];
    cx.bind_keys(bindings);
    // On a chart's slider these keys move it, not the page's caret.
    let slider = Some(crate::chart_controls::KEYS);
    cx.bind_keys(["left", "right", "up", "down", "home", "end"].map(|keys| key(cx, keys, gpui::NoAction, slider)));
    // Word and document movement differ by platform, as each desktop has it.
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            key(cx, "alt-left", WordLeft, editor),
            key(cx, "alt-right", WordRight, editor),
            key(cx, "alt-shift-left", SelectWordLeft, editor),
            key(cx, "alt-shift-right", SelectWordRight, editor),
            key(cx, "cmd-left", Home, editor),
            key(cx, "cmd-right", End, editor),
            key(cx, "cmd-shift-left", SelectHome, editor),
            key(cx, "cmd-shift-right", SelectEnd, editor),
            key(cx, "cmd-up", DocStart, editor),
            key(cx, "cmd-down", DocEnd, editor),
            key(cx, "cmd-shift-up", SelectDocStart, editor),
            key(cx, "cmd-shift-down", SelectDocEnd, editor),
            key(cx, "alt-backspace", DeleteWordLeft, editor),
            key(cx, "alt-delete", DeleteWordRight, editor),
            // ⇧⌘3 takes a screenshot, so headings have ⌃⌘ keys too.
            key(cx, "ctrl-cmd-1", Heading1, editor),
            key(cx, "ctrl-cmd-2", Heading2, editor),
            key(cx, "ctrl-cmd-3", Heading3, editor),
            key(cx, "ctrl-cmd-4", Heading4, editor),
            key(cx, "ctrl-cmd-5", Heading5, editor),
            key(cx, "ctrl-cmd-6", Heading6, editor),
            key(cx, "ctrl-cmd-0", Paragraph, editor),
            key(cx, "cmd-q", Quit, None),
            key(cx, "cmd-shift-o", OpenFolder, None),
        ]);
    } else {
        cx.bind_keys([
            key(cx, "ctrl-left", WordLeft, editor),
            key(cx, "ctrl-right", WordRight, editor),
            key(cx, "ctrl-shift-left", SelectWordLeft, editor),
            key(cx, "ctrl-shift-right", SelectWordRight, editor),
            key(cx, "ctrl-home", DocStart, editor),
            key(cx, "ctrl-end", DocEnd, editor),
            key(cx, "ctrl-shift-home", SelectDocStart, editor),
            key(cx, "ctrl-shift-end", SelectDocEnd, editor),
            key(cx, "ctrl-backspace", DeleteWordLeft, editor),
            key(cx, "ctrl-delete", DeleteWordRight, editor),
            key(cx, "ctrl-shift-3", Heading3, editor),
            key(cx, "ctrl-q", Quit, None),
            key(cx, "ctrl-shift-o", OpenFolder, None),
        ]);
    }
}

/// The first key of a shared-table command, as a menu shows it: "⇧⌘T" on
/// macOS, "Ctrl+Shift+T" elsewhere. Empty when none.
pub fn keys(id: &str) -> String {
    shown(id).into_iter().next().unwrap_or_default()
}

#[test]
fn mac_shortcuts_avoid_the_systems_and_read_as_bound() {
    use reze_services::shortcuts::Bindings;
    let defaults = Bindings::default();
    assert_eq!(mac_shown(&defaults, "next_tab"), ["⌃Tab", "⇧⌘]", "⌥⌘→", "⌘PgDown"]);
    assert_eq!(mac_shown(&defaults, "replace"), ["⌥⌘F"]);
    assert_eq!(mac_shown(&defaults, "find-word"), ["⌥⌘W"]);
    assert_eq!(mac_shown(&defaults, "fullscreen"), ["⌃⌘F"]);
    assert_eq!(mac_shown(&Bindings::parse("next_tab=Ctrl+J\n"), "next_tab"), ["⌘J"]);
}
