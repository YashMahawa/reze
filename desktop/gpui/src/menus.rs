//! The macOS menu bar, laid out as the AppKit app's (`build_menu` in
//! desktop/macos-native/src/app.rs). GPUI shows each item's key from the
//! key bindings, so the menus always match the shortcuts.

use gpui::{App, Menu, MenuItem, OsAction, SystemMenuType};

use crate::actions::*;

pub fn set(cx: &mut App) {
    cx.set_menus(vec![
        Menu::new("Reze").items([
            MenuItem::action(named("About Reze", "About", ""), About),
            MenuItem::separator(),
            MenuItem::action(named("Settings…", "Settings", "…"), Settings),
            MenuItem::separator(),
            MenuItem::os_submenu(crate::i18n::tr("Services"), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(crate::i18n::tr("Quit Reze"), Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action(crate::i18n::tr("New Tab"), NewNote),
            MenuItem::action(crate::i18n::tr("New Window"), NewWindow),
            MenuItem::action(named("Open…", "Open", "…"), Open),
            MenuItem::action(crate::i18n::tr("Open Folder…"), OpenFolder),
            MenuItem::action(crate::i18n::tr("Quick Switcher"), QuickSwitcher),
            MenuItem::separator(),
            MenuItem::action(named("Close Tab", "Close note tab", ""), CloseTab),
            MenuItem::action(crate::i18n::tr("Reopen Closed Tab"), ReopenTab),
            MenuItem::action(crate::i18n::tr("Close Window"), CloseWindow),
            MenuItem::action(crate::i18n::tr("Save"), Save),
            MenuItem::action(crate::i18n::tr("Save As…"), SaveAs),
            MenuItem::separator(),
            MenuItem::action(named("Move Tab to New Window", "Move to new window", ""), DetachTab),
            MenuItem::separator(),
            MenuItem::action(crate::i18n::tr("Export PDF…"), ExportPdf),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action(crate::i18n::tr("Undo"), Undo, OsAction::Undo),
            MenuItem::os_action(crate::i18n::tr("Redo"), Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(crate::i18n::tr("Cut"), Cut, OsAction::Cut),
            MenuItem::os_action(crate::i18n::tr("Copy"), Copy, OsAction::Copy),
            MenuItem::os_action(crate::i18n::tr("Paste"), Paste, OsAction::Paste),
            MenuItem::os_action(crate::i18n::tr("Select All"), SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action(named("Find…", "Find", "…"), Find),
            MenuItem::action(named("Find and Replace…", "Find and replace", "…"), Replace),
            MenuItem::action(named("Find Next", "Find next match", ""), FindNext),
            MenuItem::action(named("Find Previous", "Find previous match", ""), FindPrevious),
            MenuItem::action(crate::i18n::tr("Match Whole Word"), FindWord),
            MenuItem::action(crate::i18n::tr("Regular Expression"), FindRegex),
            MenuItem::action(named("Search Across Notes…", "Search across notes", "…"), SearchFolder),
        ]),
        Menu::new("View").items([
            MenuItem::action(crate::i18n::tr("Live"), ModeLive),
            MenuItem::action(crate::i18n::tr("Source"), ModeSource),
            MenuItem::action(crate::i18n::tr("Read"), ModeRead),
            MenuItem::action(crate::i18n::tr("Split"), ModeSplit),
            MenuItem::separator(),
            MenuItem::action(crate::i18n::tr("Zoom In"), ZoomIn),
            MenuItem::action(crate::i18n::tr("Zoom Out"), ZoomOut),
            MenuItem::action(crate::i18n::tr("Actual Size"), ZoomReset),
            MenuItem::separator(),
            MenuItem::action(crate::i18n::tr("Toggle Sidebar"), ToggleSidebar),
            MenuItem::action(crate::i18n::tr("Typewriter Scrolling"), TypewriterScroll),
            MenuItem::action(named("Enter Full Screen", "Toggle fullscreen", ""), Fullscreen),
            MenuItem::action(named("Show Next Tab", "Next tab", ""), NextTab),
            MenuItem::action(named("Show Previous Tab", "Previous tab", ""), PreviousTab),
        ]),
        Menu::new("Window").items([
            MenuItem::action(crate::i18n::tr("Move Tab Left"), MoveTabLeft),
            MenuItem::action(crate::i18n::tr("Move Tab Right"), MoveTabRight),
            MenuItem::action(named("Move Tab to New Window", "Move to new window", ""), DetachTab),
        ]),
    ]);
}

/// The AppKit app's English, or GTK's translation of the same command where
/// GTK words it differently.
fn named(english: &'static str, gtk: &'static str, more: &str) -> String {
    if crate::i18n::current() == "en" {
        english.to_owned()
    } else {
        format!("{}{more}", crate::i18n::tr(gtk))
    }
}
