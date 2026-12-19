//! The macOS menu bar, laid out as the AppKit app's (`build_menu` in
//! desktop/macos-native/src/app.rs). GPUI shows each item's key from the
//! key bindings, so the menus always match the shortcuts.

use gpui::{App, Menu, MenuItem, OsAction, SystemMenuType};

use crate::actions::*;

pub fn set(cx: &mut App) {
    cx.set_menus(vec![
        Menu::new("Reze").items([
            MenuItem::action("About Reze", About),
            MenuItem::separator(),
            MenuItem::action("Settings…", Settings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit Reze", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Tab", NewNote),
            MenuItem::action("New Window", NewWindow),
            MenuItem::action("Open…", Open),
            MenuItem::action("Open Folder…", OpenFolder),
            MenuItem::action("Quick Switcher", QuickSwitcher),
            MenuItem::separator(),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::action("Reopen Closed Tab", ReopenTab),
            MenuItem::action("Close Window", CloseWindow),
            MenuItem::action(crate::i18n::tr("Save"), Save),
            MenuItem::action("Save As…", SaveAs),
            MenuItem::separator(),
            MenuItem::action("Move Tab to New Window", DetachTab),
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
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find…", Find),
            MenuItem::action("Find and Replace…", Replace),
            MenuItem::action("Find Next", FindNext),
            MenuItem::action("Find Previous", FindPrevious),
            MenuItem::action("Match Whole Word", FindWord),
            MenuItem::action("Regular Expression", FindRegex),
            MenuItem::action("Search Across Notes…", SearchFolder),
        ]),
        Menu::new("View").items([
            MenuItem::action(crate::i18n::tr("Live"), ModeLive),
            MenuItem::action(crate::i18n::tr("Source"), ModeSource),
            MenuItem::action(crate::i18n::tr("Read"), ModeRead),
            MenuItem::action(crate::i18n::tr("Split"), ModeSplit),
            MenuItem::separator(),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Actual Size", ZoomReset),
            MenuItem::separator(),
            MenuItem::action("Toggle Sidebar", ToggleSidebar),
            MenuItem::action("Typewriter Scrolling", TypewriterScroll),
            MenuItem::action("Enter Full Screen", Fullscreen),
            MenuItem::action("Show Next Tab", NextTab),
            MenuItem::action("Show Previous Tab", PreviousTab),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Move Tab Left", MoveTabLeft),
            MenuItem::action("Move Tab Right", MoveTabRight),
            MenuItem::action("Move Tab to New Window", DetachTab),
        ]),
    ]);
}
