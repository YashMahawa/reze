use crate::editor::Modifiers;
use crate::{
    accents, chrome, clipboard, editor,
    export::{self, Format},
    find,
    icons::{Icon, Icons},
    live, media, menu, picker, presenter, read_surface, reader, seed,
    session::{Mode, Session, Theme},
    settings, sidebar,
    storage::{self, OpenNote},
    tips,
    workspace::Entry,
};
use smd_document::editing::{self, Edit};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::{Dwm::*, Gdi::*};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize, CF_UNICODETEXT};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_CHARFROMPOS, EM_EMPTYUNDOBUFFER, EM_GETFIRSTVISIBLELINE, EM_GETSEL,
    EM_LIMITTEXT, EM_LINEINDEX, EM_LINESCROLL, EM_REPLACESEL, EM_SCROLLCARET, EM_SETRECTNP,
    EM_SETSEL, EM_UNDO, NMHDR, ODS_FOCUS, WM_MOUSEHOVER, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_LMENU, VK_MENU, VK_RMENU, VK_SHIFT, VK_LWIN, VK_RWIN,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryPoint,
    RemoveWindowSubclass, SHBrowseForFolderW, SHGetPathFromIDListEx, SetWindowSubclass,
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, HDROP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[path = "platform_access.rs"]
mod a11y;
#[path = "services.rs"]
pub(crate) mod services;

const OPEN: usize = 100;
const READ: usize = 101;
const SOURCE: usize = 102;
const SPLIT: usize = 103;
const SAVE: usize = 104;
const LIVE: usize = 105;
const RECENT: usize = 106;
const SETTINGS: usize = 107;
const SAVE_AS: usize = 108;
/// Reopen the most recently closed note, as GTK (Ctrl+Shift+T).
const REOPEN_TAB: usize = 241;
const INSERT_MEDIA: usize = 242;
// The editor's right-click menu, as GTK's.
const EDIT_CUT: usize = 243;
const EDIT_COPY: usize = 244;
const EDIT_PASTE: usize = 245;
const EDIT_PASTE_PLAIN: usize = 246;
const EDIT_SELECT_ALL: usize = 247;
const EDIT_OPEN_LINK: usize = 248;
const EDIT_COPY_LINK: usize = 249;
const EDIT_COPY_CODE: usize = 250;
const EDIT_COPY_TEX: usize = 251;
const EDIT_COPY_TABLE: usize = 252;
const EDIT_GOOGLE: usize = 253;
const EDIT_ASSISTANT: usize = 254;
/// Ctrl+Shift+PageUp / PageDown: move the current tab, as GTK.
const MOVE_TAB_LEFT: usize = 257;
/// A table tool's Copy menu.
const TABLE_COPY_MARKDOWN: usize = 259;
const TABLE_COPY_IMAGE: usize = 260;
const TAB_TO_WINDOW: usize = 268;
const TAB_CLOSE: usize = 269;
const SPELL_ADD: usize = 261;
const SPELL_IGNORE: usize = 262;
/// Spelling suggestions 0–4 in the editor's menu.
const SPELL_SUGGEST: usize = 263;
const MOVE_TAB_RIGHT: usize = 258;
const TAB_STRIP: usize = 109;
const TAB_CLASS: *const u16 = windows_sys::w!("SuperMD.Tabs");
const LIGHT: usize = 112;
const DARK: usize = 113;
const CLEAR_RECENT: usize = 114;
const WORKSPACE: usize = 115;
const TREE: usize = 116;
const SEED: usize = 117;
const RESET_SEED: usize = 118;
const TREE_READY: u32 = WM_APP + 2;
pub const WORKSPACE_OPEN: u32 = WM_APP + 9;
/// Contents: go to heading row `wparam`.
pub const WORKSPACE_HEADING: u32 = WM_APP + 80;
/// Folder with no folder open: ask for one.
pub const WORKSPACE_CHOOSE: u32 = WM_APP + 81;
/// Contents follows typing after a short pause.
const OUTLINE_TIMER: usize = 19;
const PDF: usize = 119;
const THEMED_PDF: usize = 120;
const OBSIDIAN: usize = 121;
const PORTABLE: usize = 175;
const NEW_WINDOW: usize = 176;
const SEARCH_FOLDER: usize = 177;
const WORDS: usize = 122;
const REPAIR: usize = 123;
const CLOSE_TAB: usize = 124;
const NEXT_TAB: usize = 125;
const COMMANDS: usize = 126;
const PRESENT_STEPS: usize = 127;
const AGENTS: usize = 128;
const VIEW_MEDIA: usize = 129;
const ZOOM_IN: usize = 130;
const ZOOM_OUT: usize = 131;
const ZOOM_RESET: usize = 132;
const FULLSCREEN: usize = 133;
const EXPORT_MENU: usize = 134;
const UNDO: usize = 135;
const REDO: usize = 136;
const NEW_TAB: usize = 137;
const SIDEBAR: usize = 138;
const FIND: usize = 139;
const SHARE: usize = 140;
const MORE: usize = 141;
const ZOOM_SLIDER: usize = 142;
const CENTER_LOCK: usize = 143;
const FIND_ENTRY: usize = 144;
const FIND_STATUS: usize = 145;
const FIND_PREVIOUS: usize = 146;
const FIND_NEXT: usize = 147;
const FIND_CLOSE: usize = 148;
const FIND_CASE: usize = 151;
const FIND_WORD: usize = 152;
const FIND_REGEX: usize = 153;
const REPLACE_ENTRY: usize = 154;
const REPLACE_ONE: usize = 155;
const REPLACE_ALL: usize = 156;
const REPLACE_OPEN: usize = 157;
const REPLACE_TOGGLE: usize = 158;
const REPLACE_ACTIONS: &[(usize, &str)] = &[(REPLACE_ONE, "Replace"), (REPLACE_ALL, "Replace all")];
pub const FIND_DOCUMENT_READY: u32 = WM_APP + 4;
pub const READER_MENU: u32 = WM_APP + 5;
pub const READER_MEDIA: u32 = WM_APP + 6;
pub const READER_STEP: u32 = WM_APP + 7;
/// A Python cell's Run pill (wparam: block index).
pub const READER_RUN: u32 = WM_APP + 23;
const CELL_DONE: u32 = WM_APP + 24;
const READER_COPY: usize = 149;
const READER_SELECT_ALL: usize = 150;
const READER_COPY_IMAGE: usize = 160;
const READER_COPY_SVG: usize = 161;
const READER_COPY_TEX: usize = 162;
const READER_COPY_TABLE: usize = 163;
const READER_COPY_CODE: usize = 164;
const READER_REPLACE_IMAGE: usize = 165;
const READER_REMOVE_IMAGE: usize = 166;
const MINIMIZE: usize = 170;
const MAXIMIZE: usize = 171;
const CLOSE_WINDOW: usize = 172;
const PREVIOUS_TAB: usize = 173;
const STUDY_TIMER: usize = 4;
const STUDY_SLIDE_TIMER: usize = 5;
/// The mode pill springing into place after a switch.
const MODE_TIMER: usize = 6;
/// The workspace sidebar sliding in.
const SIDEBAR_TIMER: usize = 7;
/// The find card dropping into its band.
const FIND_TIMER: usize = 8;
/// How far the find card drops as it opens, in 96-dpi pixels; it stays
/// inside its band, where the card is painted.
const FIND_DROP: i32 = 10;
/// The sidebar toggle's icon sliding (open ↔ closed).
const SIDEBAR_POP_TIMER: usize = 0x5b01;
const STUDY_CLASS: *const u16 = windows_sys::w!("SuperMD.Study");
/// Source's status bar (GTK's): Markdown, Ln/Col, Typewriter, Wrap lines, UTF-8.
const STATUS_CLASS: *const u16 = windows_sys::w!("SuperMD.SourceStatus");
const STATUS_TYPEWRITER: usize = 180;
const STATUS_WRAP: usize = 181;
/// RichEdit: wrap to the window (0) or not at all (1).
const EM_SETTARGETDEVICE: u32 = WM_USER + 72;
/// The study bar's buttons, right to left.
const STUDY_BUTTONS: &[(usize, &str)] = &[
    (CENTER_LOCK, "Lock document to centre"),
    (FULLSCREEN, "Exit fullscreen (Esc · F11)"),
    (EXPORT_MENU, "Export"),
    (SAVE, "Save note"),
];
const FIND_ACTIONS: &[(usize, &str)] = &[
    (FIND_STATUS, "Match count"),
    (FIND_PREVIOUS, "Previous match"),
    (FIND_NEXT, "Next match"),
    (FIND_CASE, "Match case"),
    (FIND_WORD, "Match whole word"),
    (FIND_REGEX, "Regular expression"),
    (REPLACE_TOGGLE, "Find and replace"),
    (FIND_CLOSE, "Close find"),
];

const TOOLBAR: &[(usize, &str)] = &[
    (SIDEBAR, "Workspace folders"),
    (WORKSPACE, "Open folder"),
    (OPEN, "Open note"),
    (SAVE, "Save note"),
    (UNDO, "Undo"),
    (REDO, "Redo"),
    (FIND, "Find in note"),
    (AGENTS, "AI agents"),
    (SHARE, "Share note"),
    (MORE, "More note actions"),
    (EXPORT_MENU, "Export"),
    (SETTINGS, "Settings"),
    (MINIMIZE, "Minimize"),
    (MAXIMIZE, "Maximize"),
    (CLOSE_WINDOW, "Close"),
    (LIVE, "Live"),
    (SOURCE, "Source"),
    (READ, "Read"),
    (SPLIT, "Split"),
    (ZOOM_SLIDER, "Content zoom"),
    (ZOOM_RESET, "Reset zoom"),
    (FULLSCREEN, "Study fullscreen"),
    (CENTER_LOCK, "Lock document to centre"),
];
const PALETTE_COMMANDS: &[(usize, &str)] = &[
    (OPEN, "Open note"),
    (WORKSPACE, "Open workspace"),
    (RECENT, "Recent notes"),
    (SAVE, "Save note"),
    (SAVE_AS, "Save note as"),
    (UNDO, "Undo"),
    (REDO, "Redo"),
    (CLOSE_TAB, "Close tab"),
    (REOPEN_TAB, "Reopen closed tab"),
    (INSERT_MEDIA, "Insert image or file…"),
    (READ, "Read mode"),
    (LIVE, "Live mode"),
    (SOURCE, "Source mode"),
    (SPLIT, "Split mode"),
    (LIGHT, "Light theme"),
    (DARK, "Dark theme"),
    (SEED, "Custom seed color"),
    (WORDS, "Word count"),
    (PRESENT_STEPS, "Present steps"),
    (VIEW_MEDIA, "View note media"),
    (ZOOM_IN, "Zoom in"),
    (ZOOM_OUT, "Zoom out"),
    (ZOOM_RESET, "Reset zoom"),
    (FULLSCREEN, "Toggle study fullscreen"),
    (AGENTS, "AI agents"),
    (REPAIR, "Repair LaTeX"),
    (PDF, "Export PDF"),
    (THEMED_PDF, "Export light Material PDF"),
    (OBSIDIAN, "Export Obsidian ZIP"),
    (PORTABLE, "Export Reze…"),
    (NEW_WINDOW, "New window"),
    (SEARCH_FOLDER, "Search across notes"),
];
/// A palette command's shortcut (its action in the key map) and icon,
/// shown under and before its name as GTK's switcher does.
fn palette_extras(command: usize) -> (Option<&'static str>, Icon) {
    match command {
        OPEN => (Some("open"), Icon::OpenNote),
        WORKSPACE => (None, Icon::OpenFolder),
        RECENT => (None, Icon::OpenNote),
        SAVE => (Some("save"), Icon::Save),
        SAVE_AS => (Some("save_as"), Icon::Save),
        UNDO => (Some("undo"), Icon::Undo),
        REDO => (Some("redo"), Icon::Redo),
        CLOSE_TAB => (Some("close_tab"), Icon::Close),
        REOPEN_TAB => (Some("reopen_tab"), Icon::Undo),
        INSERT_MEDIA => (None, Icon::Image),
        READ => (Some("mode_reader"), Icon::Book),
        LIVE => (Some("mode_live"), Icon::OpenNote),
        SOURCE => (Some("mode_editor"), Icon::Code),
        SPLIT => (Some("mode_split"), Icon::Sidebar),
        LIGHT | DARK | SEED => (None, Icon::Palette),
        WORDS => (None, Icon::Words),
        PRESENT_STEPS => (None, Icon::Fullscreen),
        VIEW_MEDIA => (None, Icon::Image),
        ZOOM_IN => (Some("zoom_in"), Icon::Add),
        ZOOM_OUT => (Some("zoom_out"), Icon::Find),
        ZOOM_RESET => (Some("zoom_reset"), Icon::Find),
        FULLSCREEN => (Some("fullscreen"), Icon::Fullscreen),
        AGENTS => (None, Icon::Robot),
        REPAIR => (None, Icon::Formula),
        PDF | THEMED_PDF | OBSIDIAN | PORTABLE => (None, Icon::Export),
        NEW_WINDOW => (Some("new_window"), Icon::OpenNote),
        SEARCH_FOLDER => (Some("search_folder"), Icon::Find),
        _ => (None, Icon::Keyboard),
    }
}
const EXPORT_DONE: u32 = WM_APP + 3;
/// A pasted YouTube card's title arrived: lparam is a Box<(card, updated)>.
const YOUTUBE_TITLE: u32 = WM_APP + 91;
const RECENT_FIRST: usize = 200;
const EDIT: usize = 110;
const RENDERED: usize = 111;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_GETTEXTEX: u32 = WM_USER + 94;
const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95;
const GTL_PRECISE: u32 = 2;
const GTL_NUMBYTES: u32 = 16;
const UTF16_CODE_PAGE: u32 = 1200;
const EM_SETEVENTMASK: u32 = WM_USER + 69;
const EM_EXLIMITTEXT: u32 = WM_USER + 53;
const EM_SETCHARFORMAT: u32 = WM_USER + 68;
const EM_SETTEXTMODE: u32 = WM_USER + 89;
const EM_REDO: u32 = WM_USER + 84;
const EM_PASTESPECIAL: u32 = WM_USER + 64;
const TM_RICHTEXT: usize = 2;
const LIVE_TIMER: usize = 2;
const LIVE_SCROLL_TIMER: usize = 3;
const TM_MULTILEVELUNDO: usize = 8;
const SCF_ALL: usize = 4;
const EM_EXLINEFROMCHAR: u32 = WM_USER + 54;
/// RichEdit's EM_POSFROMCHAR: a POINTL out, the character in.
const EM_POSFROMCHAR_PT: u32 = 0x00D6;
const EM_SETZOOM: u32 = WM_USER + 225;
const CFM_FACE: u32 = 0x2000_0000;
const CFM_SIZE: u32 = 0x8000_0000;
const CFM_COLOR: u32 = 0x4000_0000;
const ENM_CHANGE: isize = 1;
#[derive(Clone, Copy)]
struct Palette {
    canvas: u32,
    tabs: u32,
    surface: u32,
    surface_low: u32,
    text: u32,
    accent: u32,
    on_accent: u32,
    outline: u32,
    /// On-surface-variant: muted text and task box borders.
    muted: u32,
    /// Material secondary-container and its ink: chosen rows, the active
    /// tab, tonal buttons, as GTK and Android paint them.
    secondary: u32,
    on_secondary: u32,
    tertiary: u32,
    tag_colors: Option<(u32, u32)>,
    backdrop: accents::Backdrop,
}

/// GDI colours from Material roles (0xRRGGBB) for one swatch.
fn palette_from(roles: accents::Roles) -> Palette {
    let s = roles.scheme;
    Palette {
        canvas: from_rgb(s.surface),
        tabs: from_rgb(s.surface),
        surface: from_rgb(s.surface_high),
        surface_low: from_rgb(s.surface_low),
        text: from_rgb(s.on_surface),
        accent: from_rgb(s.primary),
        on_accent: from_rgb(s.on_primary),
        outline: from_rgb(s.outline_variant),
        muted: from_rgb(s.on_surface_variant),
        secondary: from_rgb(s.secondary_container),
        on_secondary: from_rgb(s.on_secondary_container),
        tertiary: from_rgb(s.tertiary),
        tag_colors: Some((from_rgb(s.tertiary_container), from_rgb(s.on_tertiary_container))),
        backdrop: roles.backdrop,
    }
}

/// The Windows accent colour (0xRRGGBB), when the desktop sets one.
unsafe fn system_accent() -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let status = RegGetValueW(
        HKEY_CURRENT_USER,
        windows_sys::w!("Software\\Microsoft\\Windows\\DWM"),
        windows_sys::w!("AccentColor"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut value as *mut u32).cast(),
        &mut size,
    );
    // Stored as 0xAABBGGRR.
    (status == 0).then(|| (value & 0xff) << 16 | (value & 0xff00) | (value >> 16) & 0xff)
}

fn from_rgb(value: u32) -> u32 {
    rgb(value >> 16, (value >> 8) & 255, value & 255)
}

/// The find card's fields and buttons: lighter than the card, as Linux.
fn find_field(colors: &Palette) -> u32 {
    mix(colors.surface, colors.canvas, 60)
}

pub(crate) fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| -> u32 {
        (((a >> shift) & 255_u32) * (100 - percent) + ((b >> shift) & 255_u32) * percent + 50_u32)
            / 100_u32
    };
    rgb(channel(0), channel(8), channel(16))
}

const fn rgb(red: u32, green: u32, blue: u32) -> u32 {
    red | green << 8 | blue << 16
}

#[derive(Default)]
struct Document {
    file: Option<OpenNote>,
    draft: Option<String>,
    dirty: bool,
    disk_notice: bool,
    autosave_at: Option<std::time::Instant>,
    mode: Mode,
    reader_anchor: read_surface::Anchor,
    source_anchor: isize,
    /// Where this tab was left, as text (`session.places`).
    place: Option<smd_document::reading_place::ReadingPlace>,
    /// The editor's selection when this tab was left, as GTK keeps each
    /// tab's caret.
    caret: Option<(usize, usize)>,
    step_positions: crate::projection::StepPositions,
    /// This tab's own undo history, kept across tab switches (the shared
    /// editor's undo stack is cleared when another note loads into it):
    /// each step the change made between two pauses in typing (only the
    /// changed text, with its place, so undo puts the caret back there).
    history: Vec<smd_document::text_edit::TextEdit>,
    future: Vec<smd_document::text_edit::TextEdit>,
    /// The text at the last pause; `history` entries from `native_from` on
    /// were made since the note last loaded, so the editor can undo them.
    settled: Option<String>,
    native_from: usize,
}

impl Document {
    fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(|file| file.path.as_path())
    }

    fn differs_from_saved(&self, text: &str) -> bool {
        editor::differs_from_saved(text, self.file.as_ref().map_or("", OpenNote::markdown))
    }

    fn text(&self) -> &str {
        self.draft
            .as_deref()
            .or_else(|| self.file.as_ref().map(OpenNote::markdown))
            .unwrap_or("")
    }
}

struct Completion {
    notes: Vec<(String, PathBuf)>,
    names: Vec<String>,
    headings: Option<(String, Vec<String>)>,
}

struct Window {
    source: Cell<HWND>,
    /// The editor's overlay scrollbar (Live and Source), as Read's: when it
    /// last moved, whether the pointer is over it, the grab while dragged.
    bar_seen: Cell<Option<std::time::Instant>>,
    bar_hover: Cell<bool>,
    bar_drag: Cell<Option<i32>>,
    bar_line: Cell<isize>,
    folding: RefCell<crate::folding::Folding>,
    /// Reuse the dirty check's buffer for edits without an explicit range.
    fold_text: RefCell<Vec<u16>>,
    before_edit: Cell<Option<(usize, usize)>>,
    gutter_digits: Cell<usize>,
    /// Split: the reader leads scrolling (it had the last input), and a
    /// pane is being moved to follow the other.
    split_reader_leads: Cell<bool>,
    split_busy: Cell<bool>,
    /// Split: the source's last synced scroll position.
    split_source_y: Cell<i32>,
    source_loaded: Cell<bool>,
    positions: RefCell<crate::source_position::Positions>,
    editor_fonts: OnceCell<crate::fonts::Bundled>,
    live: RefCell<Option<live::Projection>>,
    /// Set while Read is shown after Live: Live's styling stays in the hidden
    /// editor and is reused on the way back if this key (text and look) still matches.
    live_parked: Cell<Option<u64>>,
    live_needs_parse: Cell<bool>,
    /// Live's rendered blocks: Read surfaces inside the editor.
    live_embeds: RefCell<crate::live_embeds::Embeds>,
    /// Pictures for Live's inline formulas and images.
    live_art: RefCell<crate::live_art::LiveArt>,
    /// Set while the rendered blocks are being laid over the editor.
    placing: Cell<bool>,
    tabs: Cell<HWND>,
    tab_names: RefCell<Vec<Vec<u16>>>,
    chrome: OnceCell<Option<chrome::Canvas>>,
    tree: Cell<HWND>,
    scan_revision: Arc<AtomicUsize>,
    scanned_workspace: Arc<Mutex<Option<Entry>>>,
    /// The folder the drawer lists: the workspace or, without one, the
    /// open note's folder (as GTK and Mac).
    tree_root: RefCell<Option<PathBuf>>,
    inactive: RefCell<Vec<Document>>,
    active: Cell<usize>,
    session: RefCell<Session>,
    session_path: Option<PathBuf>,
    reader: Cell<HWND>,
    zoom: Cell<usize>,
    zoom_drag: Cell<bool>,
    sidebar_open: Cell<bool>,
    find_active: Cell<bool>,
    find_index: Cell<usize>,
    /// Notes closed in this window, newest last (at most 20), for Reopen closed tab.
    closed: RefCell<Vec<PathBuf>>,
    /// Where a `/` that opened the insert menu sits (UTF-16), while what is
    /// typed after it still filters the menu, as GTK's.
    slash_at: Cell<Option<i32>>,
    /// Split: the source pane's share of the width (GTK's movable divider),
    /// the gutter that drags it and the span it divides (left, width).
    split_ratio: Cell<f32>,
    split_handle: Cell<RECT>,
    split_span: Cell<(i32, i32)>,
    split_drag: Cell<bool>,
    /// Link previews: the link waiting out the hover delay, the one shown,
    /// and each note link's (title, excerpt), read once as GTK's.
    link_pending: RefCell<Option<String>>,
    link_shown: RefCell<Option<String>>,
    link_cache: RefCell<std::collections::HashMap<String, Option<(String, String)>>>,
    find_options: Cell<find::Options>,
    find_status: RefCell<String>,
    find_background: Cell<HBRUSH>,
    /// The Replace row is open (the bar's Replace toggle, Ctrl+H).
    replace_shown: Cell<bool>,
    /// The find card, its band and its two fields, for painting.
    find_rects: Cell<[RECT; 4]>,
    /// The find card's drop: when it started and how far up it is now.
    find_reveal: Cell<Option<(std::time::Instant, i32)>>,
    fullscreen: Cell<Option<WINDOWPLACEMENT>>,
    /// The toolbar button under the pointer.
    hovered: Cell<usize>,
    /// Fullscreen's study bar: shown, sliding, waiting to hide.
    study: Cell<HWND>,
    status: Cell<HWND>,
    status_hover: Cell<usize>,
    /// The wrap the editor was last given: 0 not yet, 1 wraps, 2 does not.
    wrapped: Cell<u8>,
    study_shown: Cell<bool>,
    study_slide: Cell<Option<(std::time::Instant, bool)>>,
    mode_pop: Cell<Option<std::time::Instant>>,
    sidebar_slide: Cell<Option<std::time::Instant>>,
    sidebar_pop: Cell<Option<std::time::Instant>>,
    /// Where the sidebar icon's slide began (0 closed, 1 open).
    sidebar_icon_from: Cell<f64>,
    study_hover: Cell<usize>,
    tooltip: Cell<HWND>,
    buttons: RefCell<Vec<HWND>>,
    icons: RefCell<Icons>,
    mode: Cell<Mode>,
    document: RefCell<Document>,
    palette: Cell<Palette>,
    exporting: Cell<bool>,
    /// Where the Share menu's file goes, to open the Share sheet on it.
    sharing: RefCell<Option<Option<PathBuf>>>,
    /// Python cell output for the open note, and the runs in progress.
    cells: RefCell<HashMap<u64, crate::python::CellView>>,
    cell_runs: RefCell<HashMap<u64, Arc<AtomicBool>>>,
    cells_note: RefCell<Option<PathBuf>>,
    export_result: Arc<Mutex<Option<anyhow::Result<()>>>>,
    populating: Cell<bool>,
    /// Startup is reopening the last session's tabs: they load without
    /// being shown (one activation at the end), as GTK restores them.
    restoring: Cell<bool>,
    /// A tab being dragged (pressed in the strip): where the press began,
    /// and whether it has moved far enough to count as a drag.
    tab_drag: Cell<Option<(POINT, bool)>>,
    /// The first tab the strip shows; kept still while a tab is dragged, so
    /// the strip does not scroll under the pointer.
    tab_first: Cell<usize>,
    font: Cell<HFONT>,
}

pub(crate) unsafe fn modifiers() -> Modifiers {
    let down = |key: u16| GetKeyState(key as i32) < 0;
    Modifiers::classify(down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU), down(VK_LWIN) || down(VK_RWIN))
}

impl Window {
    unsafe fn add_controls(&self, parent: HWND, instance: HINSTANCE) -> bool {
        self.font.set(chrome_font(parent));
        self.tooltip.set(tips::create(parent, instance));
        for &(id, name) in TOOLBAR {
            let button = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(crate::i18n::tr(name)).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                0,
                0,
                0,
                0,
                parent,
                id as HMENU,
                instance,
                null(),
            );
            if button.is_null() {
                return false;
            }
            self.buttons.borrow_mut().push(button);
            SetWindowSubclass(button, Some(hover_proc), 3, (self as *const Self) as usize);
            if !matches!(id, LIVE | SOURCE | READ | SPLIT | ZOOM_RESET) {
                SetWindowSubclass(
                    button,
                    Some(tooltip_proc),
                    2,
                    (self as *const Self) as usize,
                );
            }
            if id == ZOOM_SLIDER {
                SetWindowSubclass(button, Some(zoom_proc), 1, (self as *const Self) as usize);
            }
        }
        let field = CreateWindowExW(
            0,
            crate::text_field::class_name(),
            null(),
            WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            parent,
            FIND_ENTRY as HMENU,
            instance,
            null(),
        );
        if field.is_null() {
            return false;
        }
        SendMessageW(field, WM_SETFONT, self.font.get() as usize, 1);
        SendMessageW(
            field,
            0x1501,
            0,
            windows_sys::w!("Find in this note") as isize,
        );
        SendMessageW(field, EM_LIMITTEXT, 0, 0);
        let replace = CreateWindowExW(
            0,
            crate::text_field::class_name(),
            null(),
            WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            parent,
            REPLACE_ENTRY as HMENU,
            instance,
            null(),
        );
        if replace.is_null() {
            return false;
        }
        SendMessageW(replace, WM_SETFONT, self.font.get() as usize, 1);
        SendMessageW(replace, 0x1501, 0, wide(&crate::i18n::tr("Replace with")).as_ptr() as isize);
        SendMessageW(replace, EM_LIMITTEXT, 0, 0);
        for &(id, name) in FIND_ACTIONS.iter().chain(REPLACE_ACTIONS) {
            let control = CreateWindowExW(
                0,
                windows_sys::w!("BUTTON"),
                wide(name).as_ptr(),
                WS_CHILD | BS_OWNERDRAW as u32 | if id == FIND_STATUS { 0 } else { WS_TABSTOP },
                0,
                0,
                0,
                0,
                parent,
                id as HMENU,
                instance,
                null(),
            );
            if control.is_null() {
                return false;
            }
        }
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(study_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: STUDY_CLASS,
            ..Default::default()
        });
        let study = CreateWindowExW(
            0,
            STUDY_CLASS,
            windows_sys::w!("Study controls"),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance,
            (self as *const Self).cast(),
        );
        self.study.set(study);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(status_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: STATUS_CLASS,
            ..Default::default()
        });
        let status = CreateWindowExW(
            0,
            STATUS_CLASS,
            windows_sys::w!("Source status"),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance,
            (self as *const Self).cast(),
        );
        self.status.set(status);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(tabs_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: TAB_CLASS,
            ..Default::default()
        });
        let tabs = CreateWindowExW(
            0,
            TAB_CLASS,
            windows_sys::w!("Note tabs"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            TAB_STRIP as HMENU,
            instance,
            (self as *const Self).cast(),
        );
        if tabs.is_null() {
            return false;
        }
        let tree = sidebar::create(
            parent,
            instance,
            TREE,
            self.sidebar_colors(),
            self.font.get(),
        );
        if tree.is_null() {
            return false;
        }
        self.tree.set(tree);
        self.tabs.set(tabs);
        let reader = read_surface::create(parent, RENDERED as i32, self.reader_colors());
        if reader.is_null() {
            return false;
        }
        self.reader.set(reader);
        {
            let session = self.session.borrow();
            crate::formulas::BREAK_EQUATIONS.store(
                session.preferences.break_equations,
                std::sync::atomic::Ordering::Relaxed,
            );
            crate::media::IMAGE_MODE.store(session.preferences.image_appearance, std::sync::atomic::Ordering::Relaxed);
            crate::media::SVG_MODE.store(session.preferences.svg_appearance, std::sync::atomic::Ordering::Relaxed);
            crate::media::WEB_PREVIEWS.store(session.preferences.web_previews, std::sync::atomic::Ordering::Relaxed);
            crate::media::WEB_IMAGES.store(session.preferences.web_images, std::sync::atomic::Ordering::Relaxed);
            crate::chrome::STRONG_FOCUS.store(session.preferences.strong_focus, std::sync::atomic::Ordering::Relaxed);
            crate::live::GRAMMAR.store(session.preferences.grammar_check, std::sync::atomic::Ordering::Relaxed);
            read_surface::REFIT.store(session.preferences.refit_zoom_out, std::sync::atomic::Ordering::Relaxed);
            read_surface::TOUCHPAD_SPEED.store(session.preferences.touchpad_speed, std::sync::atomic::Ordering::Relaxed);
            read_surface::reading(reader, session.reading, session.preferences.reduce_motion);
        }
        self.apply_zoom();
        self.apply_theme(parent);
        a11y::install(self, parent);
        true
    }

    unsafe fn create_editor(&self, parent: HWND) -> bool {
        let library = windows_sys::w!("Msftedit.dll");
        if GetModuleHandleW(library).is_null()
            && LoadLibraryExW(library, null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32).is_null()
        {
            return false;
        }
        self.editor_fonts.get_or_init(crate::fonts::Bundled::editor);
        let instance = GetWindowLongPtrW(parent, GWLP_HINSTANCE) as HINSTANCE;
        let mut bounds = RECT::default();
        GetClientRect(self.reader.get(), &mut bounds);
        let source = CreateWindowExW(
            0,
            wide("RICHEDIT50W").as_ptr(),
            null(),
            WS_CHILD | WS_TABSTOP | WS_CLIPCHILDREN | (ES_MULTILINE | ES_AUTOVSCROLL) as u32,
            0,
            0,
            bounds.right.max(1),
            bounds.bottom.max(1),
            parent,
            EDIT as HMENU,
            instance,
            null(),
        );
        if source.is_null() {
            return false;
        }
        // Rich Edit keeps source offsets intact while Live styles syntax ranges.
        if SendMessageW(source, EM_SETTEXTMODE, TM_RICHTEXT | TM_MULTILEVELUNDO, 0) != 0 {
            DestroyWindow(source);
            return false;
        }
        self.source.set(source);
        a11y::label_editor(source);
        // Advanced typography: kerning, ligatures and sub-pixel positions,
        // as modern Windows apps (Notepad, WordPad) draw Rich Edit text.
        const EM_SETTYPOGRAPHYOPTIONS: u32 = WM_USER + 202;
        const TO_ADVANCEDTYPOGRAPHY: usize = 1;
        SendMessageW(source, EM_SETTYPOGRAPHYOPTIONS, TO_ADVANCEDTYPOGRAPHY, TO_ADVANCEDTYPOGRAPHY as isize);
        SendMessageW(source, WM_SETFONT, self.font.get() as usize, 1);
        apply_spell_check(source, self.session.borrow().preferences.spell_check);
        SetWindowSubclass(
            self.source.get(),
            Some(edit_proc),
            1,
            (self as *const Window) as usize,
        );
        DragAcceptFiles(self.source.get(), 1);
        SendMessageW(
            self.source.get(),
            EM_SETEVENTMASK,
            0,
            ENM_CHANGE | 0x0008_0000,
        );
        SendMessageW(source, EM_EXLIMITTEXT, 0, i32::MAX as isize);
        SendMessageW(source, EM_SETBKGNDCOLOR, 0, self.colors().canvas as isize);
        SendMessageW(source, EM_SETZOOM, self.zoom.get(), 100);
        self.style_editor(self.mode.get());
        true
    }

    unsafe fn layout(&self, parent: HWND) {
        let mut client = RECT::default();
        GetClientRect(parent, &mut client);
        let width = client.right.max(0);
        let fullscreen = self.fullscreen.get().is_some();
        let top = if fullscreen {
            0
        } else {
            self.scale(parent, 184)
        };
        let find_open = self.find_active.get();
        // Replace edits the Markdown, so it is offered where the Markdown is.
        // Live edits the Markdown too, so it replaces as GTK's Live does.
        let editing = matches!(self.mode.get(), Mode::Live | Mode::Source | Mode::Split);
        let replace_open = find_open && editing && self.replace_shown.get();
        let s = |value: i32| self.scale(parent, value);
        let find_top = top;
        // Room above and below the card for GTK's float and its shadow.
        let band = if find_open { s(86) + if replace_open { s(48) } else { 0 } } else { 0 };
        let top = top + band;
        let height = (client.bottom - top).max(0);
        let left = ((width - s(900)) / 2).max(s(24));
        let right = width - left;
        // A floating card, as Linux: the find row, then Replace when open.
        let card_width = (right - left).min(s(760));
        let card = RECT {
            left: (width - card_width) / 2,
            top: find_top + s(14),
            right: (width + card_width) / 2,
            bottom: find_top + band - s(10),
        };
        let (pad, size, gap) = (s(11), s(40), s(6));
        let row = card.top + pad;
        let options = self.find_options.get();
        let mut x = card.right - pad;
        for &(id, _) in FIND_ACTIONS.iter().rev() {
            let shown = find_open
                && match id {
                    FIND_WORD => options.word,
                    FIND_REGEX => options.regex,
                    // Shown in every mode; outside Source it opens Source.
                    REPLACE_TOGGLE => true,
                    _ => true,
                };
            let button = GetDlgItem(parent, id as i32);
            if shown {
                let wide = if id == FIND_STATUS { s(92) } else { size };
                x -= wide;
                MoveWindow(button, x, row, wide, size, 1);
                // A toggle's state can change without it moving.
                InvalidateRect(button, null(), 0);
                x -= gap;
            }
            ShowWindow(button, if shown { SW_SHOWNA } else { SW_HIDE });
        }
        let field_rect = RECT { left: card.left + pad, top: row, right: x - gap, bottom: row + size };
        // The drawn field fills its well inside the outline.
        let place = |control: HWND, rect: RECT, shown: bool| {
            MoveWindow(
                control,
                rect.left + s(14),
                rect.top + s(2),
                (rect.right - rect.left - s(28)).max(0),
                (size - s(4)).max(0),
                1,
            );
            ShowWindow(control, if shown { SW_SHOWNA } else { SW_HIDE });
        };
        place(GetDlgItem(parent, FIND_ENTRY as i32), field_rect, find_open);
        let replace_y = row + s(48);
        let mut x = card.right - pad;
        for &(id, _) in REPLACE_ACTIONS.iter().rev() {
            let button = GetDlgItem(parent, id as i32);
            let wide = if id == REPLACE_ALL { s(116) } else { s(96) };
            x -= wide;
            MoveWindow(button, x, replace_y, wide, size, 1);
            x -= gap;
            ShowWindow(button, if replace_open { SW_SHOWNA } else { SW_HIDE });
        }
        let replace_rect = RECT { left: card.left + pad, top: replace_y, right: x - gap, bottom: replace_y + size };
        place(GetDlgItem(parent, REPLACE_ENTRY as i32), replace_rect, replace_open);
        let band_rect = RECT { left: 0, top: find_top, right: width, bottom: find_top + band };
        self.find_rects.set(if find_open {
            [band_rect, card, field_rect, if replace_open { replace_rect } else { RECT::default() }]
        } else {
            [RECT::default(); 4]
        });
        // Layout put the card at rest: a drop under way continues from there.
        if let Some((start, _)) = self.find_reveal.get() {
            self.find_reveal.set(Some((start, 0)));
        }
        InvalidateRect(parent, &band_rect, 1);
        let chrome_visibility = if fullscreen { SW_HIDE } else { SW_SHOWNA };
        MoveWindow(
            self.tabs.get(),
            self.scale(parent, 16),
            self.scale(parent, 68),
            (width - self.scale(parent, 32)).max(0),
            self.scale(parent, 48),
            1,
        );
        ShowWindow(self.tabs.get(), chrome_visibility);
        let folded = folded_tools(parent);
        let compact = compact_toolbar(parent);
        for (&(id, _), &button) in TOOLBAR.iter().zip(self.buttons.borrow().iter()) {
            if folded.contains(&id) {
                ShowWindow(button, SW_HIDE);
                continue;
            }
            let (left, y, w, from_right) = match id {
                // Narrow: Open note and Export as icons, the rest closing up.
                OPEN if compact => (116, 12, 44, false),
                SAVE if compact => (168, 12, 44, false),
                UNDO if compact => (220, 12, 44, false),
                REDO if compact => (272, 12, 44, false),
                MORE if compact => (308, 12, 44, true),
                EXPORT_MENU if compact => (256, 12, 44, true),
                // With Agents and Share folded into ⋮, Find takes Share's place.
                FIND if !folded.is_empty() => (422, 12, 44, true),
                SIDEBAR => (12, 12, 44, false),
                WORKSPACE => (64, 12, 44, false),
                OPEN => (116, 12, 134, false),
                SAVE => (257, 12, 44, false),
                UNDO => (309, 12, 44, false),
                REDO => (361, 12, 44, false),
                FIND => (526, 12, 44, true),
                AGENTS => (474, 12, 44, true),
                SHARE => (422, 12, 44, true),
                MORE => (370, 12, 44, true),
                EXPORT_MENU => (318, 12, 106, true),
                SETTINGS => (204, 12, 44, true),
                MINIMIZE => (148, 12, 44, true),
                MAXIMIZE => (100, 12, 44, true),
                CLOSE_WINDOW => (52, 12, 44, true),
                LIVE => (16, 132, 64, false),
                SOURCE => (82, 132, 78, false),
                READ => (162, 132, 66, false),
                SPLIT => (230, 132, 64, false),
                ZOOM_SLIDER => (349, 128, 140, true),
                ZOOM_RESET => (200, 131, 90, true),
                FULLSCREEN => (105, 128, 44, true),
                CENTER_LOCK => (56, 128, 44, true),
                _ => continue,
            };
            let x = self.scale(parent, left);
            MoveWindow(
                button,
                if from_right { width - x } else { x },
                self.scale(parent, y),
                self.scale(parent, w),
                self.scale(
                    parent,
                    match id {
                        LIVE | SOURCE | READ | SPLIT => 36,
                        ZOOM_RESET => 38,
                        _ => 44,
                    },
                ),
                1,
            );
            ShowWindow(button, chrome_visibility);
        }
        let source = self.source.get();
        let anchor = if source.is_null() {
            0
        } else {
            visible_character(source)
        };
        let mode = self.mode.get();
        if fullscreen && self.study_shown.get() && self.study_slide.get().is_none() {
            MoveWindow(self.study.get(), 0, 0, width, self.scale(parent, 56), 1);
        }
        // As GTK, the drawer opens without a folder too, on Contents.
        let show_tree = !fullscreen && self.sidebar_open.get();
        let margin = self.scale(parent, 12);
        let sidebar = if show_tree {
            self.scale(parent, SIDEBAR_WIDTH)
        } else {
            0
        };
        let slide = match self.sidebar_slide.get() {
            Some(start) if show_tree => {
                let eased = self.motion(start, true);
                ((eased - 1.0) * sidebar as f32).round() as i32
            }
            _ => 0,
        };
        // GTK's drawer: the browser sits in the panel's padding, clear of
        // the dividing line.
        let padding = self.scale(parent, SIDEBAR_PADDING);
        let _ = margin;
        MoveWindow(
            self.tree.get(),
            padding + slide,
            top + padding,
            (sidebar - padding * 2 - 1).max(0),
            (height - padding).max(0),
            1,
        );
        ShowWindow(self.tree.get(), if show_tree { SW_SHOW } else { SW_HIDE });
        let section = (width - sidebar).max(0);
        let gutter = self.scale(parent, 16);
        let least = self.scale(parent, 240).max(self.status_natural(self.status.get())).min(section / 2);
        let divider = ((section as f32 * self.split_ratio.get()) as i32 - gutter)
            .clamp((least - gutter).max(0), (section - least - gutter).max(0));
        let handle = if mode == Mode::Split {
            RECT { left: sidebar + divider, top, right: sidebar + divider + gutter * 2, bottom: top + height }
        } else {
            RECT::default()
        };
        let before = self.split_handle.replace(handle);
        if (before.left, before.right, before.top, before.bottom) != (handle.left, handle.right, handle.top, handle.bottom) {
            InvalidateRect(parent, &before, 1);
            InvalidateRect(parent, &handle, 1);
        }
        self.split_span.set((sidebar, section));
        let (rx, rw) = if mode == Mode::Split {
            (sidebar + divider + gutter * 2, (section - divider - gutter * 2).max(0))
        } else {
            (sidebar, section)
        };
        let source_width = if mode == Mode::Split {
            divider
        } else {
            section
        };
        MoveWindow(self.reader.get(), rx, top, rw, height, 1);
        ShowWindow(
            self.reader.get(),
            if matches!(mode, Mode::Live | Mode::Source) {
                SW_HIDE
            } else {
                SW_SHOW
            },
        );
        if source.is_null() {
            return;
        }
        // Source and Split keep GTK's status bar under the source pane.
        let coding = matches!(mode, Mode::Source | Mode::Split);
        let bar = if coding { self.scale(parent, 42).min(height) } else { 0 };
        // The new size and the new format rectangle each re-wrap the note;
        // frozen, Rich Edit wraps it once, which is what a drag pays.
        let document = self.text_document();
        let frozen = document.as_ref().is_some_and(|document| document.Freeze().is_ok());
        MoveWindow(source, sidebar, top, source_width, height - bar, 1);
        MoveWindow(self.status.get(), sidebar, top + height - bar, source_width, bar, 1);
        ShowWindow(self.status.get(), if coding { SW_SHOW } else { SW_HIDE });
        InvalidateRect(self.status.get(), null(), 0);
        self.apply_wrap();
        let mut rect = RECT::default();
        GetClientRect(source, &mut rect);
        let width = rect.right;
        let code = mode != Mode::Live;
        let side = if code {
            match self.gutter_width(source) {
                0 => self.scale(parent, 24),
                gutter => gutter,
            }
        } else {
            let percent = self.session.borrow().reading.normalized().width as i32;
            let column = ((width - self.scale(parent, 48)) * percent + 50) / 100;
            ((width - column.max(self.scale(parent, 240))) / 2).max(self.scale(parent, 8))
        }
        .min((width - 1).max(0) / 2);
        // Rich Edit scales the format rectangle's insets by its own zoom
        // (EM_SETZOOM), so they are given unzoomed: the text then starts
        // just past the gutter at every zoom, not under it below 100%.
        let zoom = self.zoom.get().max(1) as i32;
        let unzoom = |value: i32| value * 100 / zoom;
        let top_inset = self.scale(parent, if code { 24 } else { 22 }).min(rect.bottom);
        rect.left = unzoom(side);
        rect.right -= unzoom(side);
        rect.top = unzoom(top_inset);
        SendMessageW(source, EM_SETRECTNP, 0, (&rect as *const RECT) as isize);
        if frozen {
            if let Some(document) = &document {
                let _ = document.Unfreeze();
            }
        }
        ShowWindow(
            self.source.get(),
            if mode == Mode::Read { SW_HIDE } else { SW_SHOW },
        );
        if visible_character(source) != anchor {
            restore_character(source, anchor);
        }
    }

    unsafe fn tab_rects(&self, hwnd: HWND) -> (Vec<(usize, RECT)>, RECT) {
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area);
        let plus_width = self.scale(hwnd, 40);
        let gap = self.scale(hwnd, 4);
        let height = self.scale(hwnd, 40);
        let top = (area.bottom - height) / 2;
        let limit = (area.right - plus_width).max(0);
        let names = self.tab_names.borrow();
        let dc = GetDC(hwnd);
        let previous_font = SelectObject(dc, self.font.get());
        let widths = names
            .iter()
            .map(|name| {
                let mut size = SIZE::default();
                GetTextExtentPoint32W(
                    dc,
                    name.as_ptr(),
                    name.len().saturating_sub(1) as i32,
                    &mut size,
                );
                size.cx + self.scale(hwnd, 60 + 36) + 1
            })
            .collect::<Vec<_>>();
        SelectObject(dc, previous_font);
        ReleaseDC(hwnd, dc);
        // As Adwaita's tab bar: when the tabs overflow, the wide ones
        // shrink to an equal share (short names keep their width); only
        // past a readable minimum does the strip scroll, and then the
        // active tab is always whole.
        let minimum = self.scale(hwnd, 150);
        let count = widths.len() as i32;
        let available = limit - gap * (count - 1).max(0);
        let mut widths = widths;
        if count > 0 && widths.iter().sum::<i32>() > available {
            let mut cap = available / count;
            loop {
                let (short, used) = widths.iter().filter(|w| **w < cap).fold((0, 0), |(n, u), w| (n + 1, u + w));
                let next = if count > short { (available - used) / (count - short) } else { cap };
                if next <= cap {
                    break;
                }
                cap = next;
            }
            let cap = cap.max(minimum);
            for width in &mut widths {
                *width = (*width).min(cap);
            }
        }
        // The strip keeps its place, as a browser's: it scrolls only to
        // bring the active tab whole into view, or to fill space at its end
        // (never while a tab is dragged, which would move tabs under it).
        let active = self.active.get();
        let mut first = self.tab_first.get().min(active).min(widths.len().saturating_sub(1));
        let span = |range: std::ops::Range<usize>| widths[range].iter().map(|width| width + gap).sum::<i32>();
        if active < widths.len() {
            while first < active && span(first..active + 1) > limit {
                first += 1;
            }
            if self.tab_drag.get().is_none() {
                while first > 0 && span(first - 1..widths.len()) <= limit {
                    first -= 1;
                }
            }
        }
        self.tab_first.set(first);
        let mut x = 0;
        let mut tabs = Vec::new();
        for (index, nominal) in widths.into_iter().enumerate().skip(first) {
            let width = nominal.min(limit - x);
            if width <= self.scale(hwnd, 42) {
                break;
            }
            tabs.push((
                index,
                RECT {
                    left: x,
                    top,
                    right: x + width,
                    bottom: top + height,
                },
            ));
            x += width + gap;
        }
        let plus = RECT {
            left: x.min(limit),
            top,
            right: (x + plus_width).min(area.right),
            bottom: top + height,
        };
        (tabs, plus)
    }

    unsafe fn draw_tabs(&self, hwnd: HWND, hdc: HDC) {
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area);
        let (tabs, plus) = self.tab_rects(hwnd);
        let colors = self.colors();
        let active = self.active.get();
        let focused = GetFocus() == hwnd;
        let painted = self
            .chrome
            .get_or_init(|| chrome::Canvas::new().ok())
            .as_ref()
            .is_some_and(|canvas| {
                canvas
                    .paint(hdc, area, colors.tabs, |canvas| {
                        if let Some((_, rect)) = tabs.iter().find(|(index, _)| *index == active) {
                            canvas.rounded(
                                *rect,
                                self.scale(hwnd, 18) as f32,
                                colors.secondary,
                                focused.then_some(colors.accent),
                            );
                        }
                    })
                    .is_ok()
            });
        if !painted {
            let brush = CreateSolidBrush(colors.tabs);
            FillRect(hdc, &area, brush);
            DeleteObject(brush);
        }
        let old = SelectObject(hdc, self.font.get());
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, colors.text);
        let padding = self.scale(hwnd, 30);
        let close_width = self.scale(hwnd, 36);
        let names = self.tab_names.borrow();
        for (index, rect) in tabs {
            let close = RECT {
                left: rect.right - close_width,
                ..rect
            };
            let padding = padding.min(((close.left - rect.left) - self.scale(hwnd, 16)).max(0) / 2);
            let name = RECT {
                left: rect.left + padding,
                right: close.left - padding,
                ..rect
            };
            SetTextColor(
                hdc,
                if index == active {
                    colors.on_secondary
                } else {
                    colors.text
                },
            );
            draw_tab_label(hdc, &names[index], name, DT_LEFT | DT_END_ELLIPSIS);
            if !self.draw_tab_icon(hwnd, hdc, Icon::Close, close, active == index) {
                draw_tab_label(hdc, &[0x00d7, 0], close, DT_CENTER);
            }
        }
        if !self.draw_tab_icon(hwnd, hdc, Icon::Add, plus, false) {
            draw_tab_label(hdc, &[0x002b, 0], plus, DT_CENTER);
        }
        SelectObject(hdc, old);
    }

    unsafe fn draw_tab_icon(
        &self,
        hwnd: HWND,
        hdc: HDC,
        icon: Icon,
        area: RECT,
        active: bool,
    ) -> bool {
        let colors = self.colors();
        let size = self.scale(hwnd, if matches!(icon, Icon::Add) { 18 } else { 16 });
        let left = (area.left + area.right - size) / 2;
        let top = (area.top + area.bottom - size) / 2;
        self.icons
            .borrow_mut()
            .draw(
                icon,
                hdc,
                left,
                top,
                size,
                colors.text,
                if active { colors.secondary } else { colors.tabs },
            )
            .is_some()
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as usize;
        let zoom;
        let find_status;
        let label: &str = match id {
            ZOOM_OUT => "−",
            ZOOM_IN => "+",
            ZOOM_RESET => {
                zoom = format!("{}%", self.zoom.get());
                &zoom
            }
            FULLSCREEN => "Fullscreen",
            FIND_STATUS => {
                find_status = self.find_status.borrow();
                &find_status
            }
            FIND_PREVIOUS => "˄",
            FIND_NEXT => "˅",
            FIND_CASE => "Match case",
            FIND_WORD => "Match whole word",
            FIND_REGEX => "Regular expression",
            REPLACE_TOGGLE => "Find and replace",
            FIND_CLOSE => "×",
            REPLACE_ONE => "Replace",
            REPLACE_ALL => "Replace all",
            _ => {
                let Some(&(_, name)) = TOOLBAR.iter().find(|&&(command, _)| command == id) else {
                    return;
                };
                name
            }
        };
        let label = crate::i18n::tr(label);
        let active = matches!(
            (id, self.mode.get()),
            (READ, Mode::Read) | (LIVE, Mode::Live) | (SOURCE, Mode::Source) | (SPLIT, Mode::Split)
        );
        let colors = self.colors();
        if id == ZOOM_SLIDER {
            self.draw_zoom(item, colors);
            return;
        }
        let options = self.find_options.get();
        let enabled = match id {
            FIND_CASE => options.case,
            FIND_WORD => options.word,
            FIND_REGEX => options.regex,
            REPLACE_TOGGLE => self.replace_shown.get(),
            _ => false,
        };
        let prominent = active || enabled || id == EXPORT_MENU;
        let in_find = FIND_ACTIONS.iter().chain(REPLACE_ACTIONS).any(|&(command, _)| command == id);
        // On the find card: round light buttons, as Linux; the count is bare.
        let background = if in_find { colors.surface } else { colors.surface_low };
        let rest = if in_find && id != FIND_STATUS { find_field(&colors) } else { background };
        let locked = id == CENTER_LOCK && self.session.borrow().center_lock.unwrap_or(true);
        let tonal = matches!(id, ZOOM_RESET | FULLSCREEN) || locked;
        let hovered = self.hovered.get() == id;
        let closing = id == CLOSE_WINDOW && hovered;
        let color = if closing {
            from_rgb(0xc42b1c)
        } else if prominent {
            if hovered {
                mix(colors.accent, colors.on_accent, 10)
            } else {
                colors.accent
            }
        } else if tonal {
            if hovered {
                mix(colors.secondary, colors.on_secondary, 8)
            } else {
                colors.secondary
            }
        } else if hovered && id != FIND_STATUS {
            mix(rest, colors.text, 9)
        } else if item.itemState & ODS_FOCUS != 0 && !in_find {
            colors.surface
        } else {
            rest
        };
        let mut rect = item.rcItem;
        let focused = item.itemState & ODS_FOCUS != 0;
        let painted = self
            .chrome
            .get_or_init(|| chrome::Canvas::new().ok())
            .as_ref()
            .is_some_and(|canvas| {
                canvas
                    .paint(item.hDC, rect, background, |canvas| {
                        let outline = if focused {
                            Some(colors.accent)
                        } else if id == FULLSCREEN || locked {
                            Some(colors.outline)
                        } else {
                            None
                        };
                        let radius = match id {
                            ZOOM_RESET => 12,
                            FULLSCREEN | CENTER_LOCK => 18,
                            _ => (rect.bottom - rect.top) / 2,
                        };
                        let radius = if matches!(id, ZOOM_RESET | FULLSCREEN | CENTER_LOCK) {
                            self.scale(item.hwndItem, radius)
                        } else {
                            radius
                        };
                        let pill = if active && self.mode_pop.get().is_some() {
                            // Grows from 70 % of the button, as the GTK switcher.
                            let scale = 0.7 + 0.3 * self.mode_scale();
                            let (w, h) = ((rect.right - rect.left) as f32, (rect.bottom - rect.top) as f32);
                            let (dx, dy) = ((w * (1.0 - scale) / 2.0).round() as i32, (h * (1.0 - scale) / 2.0).round() as i32);
                            RECT { left: rect.left + dx, top: rect.top + dy, right: rect.right - dx, bottom: rect.bottom - dy }
                        } else {
                            rect
                        };
                        let radius = radius.min((pill.bottom - pill.top) / 2);
                        canvas.rounded(pill, radius as f32, color, outline);
                    })
                    .is_ok()
            });
        if !painted {
            let brush = CreateSolidBrush(color);
            FillRect(item.hDC, &rect, brush);
            DeleteObject(brush);
        }
        let old_font = SelectObject(item.hDC, self.font.get());
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let ink = if closing {
            from_rgb(0xffffff)
        } else if prominent {
            colors.on_accent
        } else if tonal {
            colors.on_secondary
        } else {
            colors.text
        };
        SetTextColor(item.hDC, ink);
        let icon = match id {
            // Open or closed shows in the icon (a filled panel or an outline).
            SIDEBAR => Some(if self.sidebar_open.get() {
                Icon::Sidebar
            } else {
                Icon::SidebarClosed
            }),
            MINIMIZE => Some(Icon::Minimize),
            MAXIMIZE => Some(if IsZoomed(GetParent(item.hwndItem)) != 0 {
                Icon::Restore
            } else {
                Icon::Maximize
            }),
            CLOSE_WINDOW => Some(Icon::Close),
            UNDO => Some(Icon::Undo),
            REDO => Some(Icon::Redo),
            FIND => Some(Icon::Find),
            AGENTS => Some(Icon::Agents),
            SHARE => Some(Icon::Share),
            MORE => Some(Icon::More),
            FIND_CLOSE => Some(Icon::Close),
            FIND_CASE => Some(Icon::MatchCase),
            FIND_WORD => Some(Icon::WholeWord),
            FIND_REGEX => Some(Icon::Regex),
            REPLACE_TOGGLE => Some(Icon::FindReplace),
            FIND_PREVIOUS => Some(Icon::FindPrevious),
            FIND_NEXT => Some(Icon::FindNext),
            CENTER_LOCK => Some(if self.session.borrow().center_lock.unwrap_or(true) {
                Icon::Lock
            } else {
                Icon::Unlock
            }),
            WORKSPACE => Some(Icon::OpenFolder),
            OPEN => Some(Icon::OpenNote),
            SAVE => Some(Icon::Save),
            SETTINGS => Some(Icon::Settings),
            EXPORT_MENU => Some(Icon::Export),
            FULLSCREEN => Some(if self.fullscreen.get().is_some() {
                Icon::ExitFullscreen
            } else {
                Icon::Fullscreen
            }),
            _ => None,
        };
        let label_with_icon = matches!(id, OPEN | EXPORT_MENU) && !compact_toolbar(GetParent(item.hwndItem));
        let wide_label = wide(label);
        let painted_icon = icon.is_some_and(|icon| {
            let size = self.scale(
                item.hwndItem,
                match id {
                    FULLSCREEN => 24,
                    MINIMIZE | MAXIMIZE | CLOSE_WINDOW => 18,
                    _ => 22,
                },
            );
            let gap = self.scale(item.hwndItem, 6);
            let left = if label_with_icon {
                let mut text_size = SIZE::default();
                GetTextExtentPoint32W(
                    item.hDC,
                    wide_label.as_ptr(),
                    wide_label.len() as i32 - 1,
                    &mut text_size,
                );
                (rect.left + rect.right - size - gap - text_size.cx) / 2
            } else {
                (rect.left + rect.right - size) / 2
            };
            let top = (rect.top + rect.bottom - size) / 2;
            let drawn = if id == SIDEBAR {
                // The side pane slides in or out (`smd_document::sidebar_icon`).
                crate::icons::draw_sidebar(item.hDC, left, top, size, ink, color, self.sidebar_icon_shown())
            } else {
                self.icons.borrow_mut().draw(icon, item.hDC, left, top, size, ink, color)
            };
            if drawn.is_none() {
                return false;
            }
            rect.left = left + size + gap;
            true
        });
        if !painted_icon || label_with_icon {
            let alignment = if painted_icon { DT_LEFT } else { DT_CENTER };
            DrawTextW(
                item.hDC,
                wide_label.as_ptr(),
                -1,
                &mut rect,
                alignment | DT_VCENTER | DT_SINGLELINE,
            );
        }
        SelectObject(item.hDC, old_font);
    }

    unsafe fn draw_zoom(&self, item: &DRAWITEMSTRUCT, colors: Palette) {
        let Some(canvas) = self
            .chrome
            .get_or_init(|| chrome::Canvas::new().ok())
            .as_ref()
        else {
            return;
        };
        let hwnd = item.hwndItem;
        let rect = item.rcItem;
        let middle = (rect.top + rect.bottom) / 2;
        let half = self.scale(hwnd, 9);
        let width = (rect.right - rect.left).max(1);
        let pressed = self.zoom_drag.get();
        let handle_width = self.scale(hwnd, if pressed { 4 } else { 6 });
        let handle_height = self.scale(hwnd, if pressed { 38 } else { 32 });
        let position = (width - handle_width) * (self.zoom.get() as i32 - 40) / 260;
        let track = RECT {
            top: middle - half,
            bottom: middle + half,
            ..rect
        };
        let filled = width * (self.zoom.get() as i32 - 40) / 260 - self.scale(hwnd, 6);
        let focused = item.itemState & ODS_FOCUS != 0;
        let _ = canvas.paint(item.hDC, rect, colors.surface_low, |canvas| {
            canvas.pill(track, mix(colors.surface_low, colors.accent, 22), None);
            if filled > 0 {
                canvas.pill(
                    RECT {
                        right: rect.left + filled,
                        ..track
                    },
                    colors.accent,
                    None,
                );
            }
            let handle = RECT {
                left: rect.left + position,
                top: middle - handle_height / 2,
                right: rect.left + position + handle_width,
                bottom: middle + handle_height / 2,
            };
            if focused {
                let x = self.scale(hwnd, 4);
                let y = self.scale(hwnd, 2);
                canvas.pill(
                    RECT {
                        left: handle.left - x,
                        top: handle.top - y,
                        right: handle.right + x,
                        bottom: handle.bottom + y,
                    },
                    colors.surface_low,
                    Some(colors.text),
                );
            }
            canvas.pill(handle, colors.accent, None);
        });
    }

    unsafe fn dark_scheme(&self) -> bool {
        let session = self.session.borrow();
        let theme = if self.fullscreen.get().is_some() {
            session.fullscreen_theme
        } else {
            session.theme.unwrap_or_default()
        };
        match theme {
            Theme::System => system_dark(),
            Theme::Light => false,
            Theme::Dark | Theme::Black => true,
        }
    }

    fn colors(&self) -> Palette {
        self.palette.get()
    }

    unsafe fn scale(&self, hwnd: HWND, value: i32) -> i32 {
        value * (GetDpiForWindow(hwnd).max(96) as i32) / 96
    }

    unsafe fn show_settings(&self, hwnd: HWND) {
        let session = self.session.borrow();
        let appearance = settings::Values {
            theme: session.theme.unwrap_or_default(),
            fullscreen: session.fullscreen_theme,
            seed: session.seed,
            accent: accents::index(session.accent.as_deref(), session.seed),
            reading: session.reading.normalized(),
            preferences: session.preferences,
        };
        drop(session);
        let apply = |appearance: settings::Values| -> settings::Style {
            let mut session = self.session.borrow_mut();
            session.theme = Some(appearance.theme);
            session.fullscreen_theme = appearance.fullscreen;
            session.seed = appearance.seed;
            session.accent = Some(accents::SWATCHES[appearance.accent].0.to_owned());
            session.reading = appearance.reading;
            let resized = session.preferences.interface_size != appearance.preferences.interface_size;
            session.preferences = appearance.preferences;
            drop(session);
            // GTK applies the interface text size at once.
            if resized {
                INTERFACE_SIZE.store(
                    [100, 112, 125, 140][usize::from(appearance.preferences.interface_size.min(3))],
                    std::sync::atomic::Ordering::Relaxed,
                );
                self.refresh_font(hwnd);
            }
            crate::formulas::BREAK_EQUATIONS.store(
                appearance.preferences.break_equations,
                std::sync::atomic::Ordering::Relaxed,
            );
            crate::media::IMAGE_MODE.store(appearance.preferences.image_appearance, std::sync::atomic::Ordering::Relaxed);
            crate::media::SVG_MODE.store(appearance.preferences.svg_appearance, std::sync::atomic::Ordering::Relaxed);
            crate::media::WEB_PREVIEWS.store(appearance.preferences.web_previews, std::sync::atomic::Ordering::Relaxed);
            crate::media::WEB_IMAGES.store(appearance.preferences.web_images, std::sync::atomic::Ordering::Relaxed);
            crate::chrome::STRONG_FOCUS.store(appearance.preferences.strong_focus, std::sync::atomic::Ordering::Relaxed);
            crate::accents::USE_IMPORTED.store(appearance.preferences.imported_theme, std::sync::atomic::Ordering::Relaxed);
            crate::live::GRAMMAR.store(appearance.preferences.grammar_check, std::sync::atomic::Ordering::Relaxed);
            read_surface::REFIT.store(appearance.preferences.refit_zoom_out, std::sync::atomic::Ordering::Relaxed);
            read_surface::TOUCHPAD_SPEED.store(appearance.preferences.touchpad_speed, std::sync::atomic::Ordering::Relaxed);
            apply_spell_check(self.source.get(), appearance.preferences.spell_check);
            crate::formulas::WRAP_POINTS.store(0, std::sync::atomic::Ordering::Relaxed);
            read_surface::reading(
                self.reader.get(),
                appearance.reading,
                appearance.preferences.reduce_motion,
            );
            self.apply_theme(hwnd);
            *self.live_art.borrow_mut() = Default::default();
            self.live_embeds.borrow_mut().invalidate_images();
            // Spelling and grammar waves follow their switches in every editor.
            self.refresh_live(true);
            // Line numbers on or off move the Source text.
            self.layout(hwnd);
            InvalidateRect(self.source.get(), null(), 1);
            self.highlight_reader();
            if matches!(self.mode.get(), Mode::Read | Mode::Split) {
                self.render();
            }
            self.settings_style()
        };
        settings::open(hwnd, appearance, self.settings_style(), &apply);
    }

    /// The Settings sheet's colors, from the current palette.
    unsafe fn settings_style(&self) -> settings::Style {
        let colors = self.colors();
        // GTK's sheet sits on the paper color; rows are derived from it.
        settings::Style {
            background: colors.canvas,
            card: colors.surface,
            text: colors.text,
            accent: colors.accent,
            on_accent: colors.on_accent,
            secondary: colors.secondary,
            on_secondary: colors.on_secondary,
            dark: self.dark_scheme(),
            system: system_accent(),
            font: self.font.get(),
        }
    }

    unsafe fn apply_theme(&self, hwnd: HWND) {
        let session = self.session.borrow();
        let fullscreen = self.fullscreen.get().is_some();
        let theme = if fullscreen {
            session.fullscreen_theme
        } else {
            session.theme.unwrap_or_default()
        };
        let dark_theme = match theme {
            Theme::System => system_dark(),
            Theme::Light => false,
            Theme::Dark | Theme::Black => true,
        };
        let dark = i32::from(dark_theme);
        let mut contrast = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let high_contrast = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
        let scheme = match theme {
            Theme::Black => Palette {
                canvas: from_rgb(0x080808),
                tabs: from_rgb(0x0c0c0c),
                surface: from_rgb(0x1c1c1c),
                surface_low: from_rgb(0x101010),
                text: from_rgb(0xe5e5e5),
                accent: from_rgb(0xd4d4d4),
                on_accent: from_rgb(0x151515),
                outline: from_rgb(0x454545),
                muted: from_rgb(0xa8a8a8),
                secondary: from_rgb(0x2b2b2b),
                on_secondary: from_rgb(0xe5e5e5),
                tertiary: from_rgb(0xbdbdbd),
                tag_colors: None,
                backdrop: accents::Backdrop::Plain,
            },
            _ => palette_from(accents::roles(
                accents::index(session.accent.as_deref(), session.seed),
                session.seed,
                system_accent(),
                dark_theme,
            )),
        };
        self.palette.set(if high_contrast {
            Palette {
                canvas: GetSysColor(COLOR_WINDOW),
                tabs: GetSysColor(COLOR_WINDOW),
                surface: GetSysColor(COLOR_BTNFACE),
                surface_low: GetSysColor(COLOR_WINDOW),
                text: GetSysColor(COLOR_WINDOWTEXT),
                accent: GetSysColor(COLOR_HIGHLIGHT),
                on_accent: GetSysColor(COLOR_HIGHLIGHTTEXT),
                outline: GetSysColor(COLOR_WINDOWTEXT),
                muted: GetSysColor(COLOR_WINDOWTEXT),
                secondary: GetSysColor(COLOR_HIGHLIGHT),
                on_secondary: GetSysColor(COLOR_HIGHLIGHTTEXT),
                tertiary: GetSysColor(COLOR_HOTLIGHT),
                tag_colors: None,
                backdrop: accents::Backdrop::Plain,
            }
        } else {
            scheme
        });
        drop(session);
        let palette = self.colors();
        if let Ok(mut colors) = crate::notice::COLORS.lock() {
            *colors = Some(crate::notice::Colors {
                background: palette.surface_low,
                text: palette.text,
                accent: palette.accent,
                on_accent: palette.on_accent,
                button: palette.surface,
                font: self.font.get() as isize,
            });
        }
        let mica = if high_contrast || fullscreen {
            DWMSBT_NONE
        } else {
            DWMSBT_MAINWINDOW
        };
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            4,
        );
        let corners = if fullscreen {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_ROUND
        };
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corners as *const i32).cast(),
            4,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&mica as *const i32).cast(),
            4,
        );
        let colors = self.colors();
        let brush = self
            .find_background
            .replace(CreateSolidBrush(find_field(&colors)));
        if !brush.is_null() {
            DeleteObject(brush);
        }
        sidebar::theme(self.tree.get(), self.sidebar_colors(), self.font.get());
        SendMessageW(
            self.source.get(),
            EM_SETBKGNDCOLOR,
            0,
            colors.canvas as isize,
        );
        read_surface::theme(self.reader.get(), self.reader_colors());
        self.style_editor(self.mode.get());
        self.refresh_live(true);
        InvalidateRect(hwnd, null(), 1);
        InvalidateRect(self.tabs.get(), null(), 1);
        for &button in self.buttons.borrow().iter() {
            InvalidateRect(button, null(), 1);
        }
    }

    fn change_workspace(&self, path: PathBuf) {
        if let Ok(mut folder) = read_surface::WORKSPACE_DIR.lock() {
            *folder = Some(path.clone());
        }
        self.session.borrow_mut().workspace = Some(path);
    }

    /// A new interface font (DPI or Accessibility › Interface text size)
    /// in the editor, the find fields, the drawer and every toolbar button.
    unsafe fn refresh_font(&self, hwnd: HWND) {
        let font = chrome_font(hwnd);
        if font.is_null() {
            return;
        }
        SendMessageW(self.source.get(), WM_SETFONT, font as usize, 1);
        for field in [FIND_ENTRY, REPLACE_ENTRY] {
            SendMessageW(GetDlgItem(hwnd, field as i32), WM_SETFONT, font as usize, 1);
        }
        sidebar::theme(self.tree.get(), self.sidebar_colors(), font);
        DeleteObject(self.font.replace(font));
        self.style_editor(self.mode.get());
        for &button in self.buttons.borrow().iter() {
            InvalidateRect(button, null(), 0);
        }
        InvalidateRect(self.tabs.get(), null(), 1);
    }

    unsafe fn refresh_workspace(&self, hwnd: HWND) {
        let workspace = self.session.borrow().workspace.clone();
        let Some(root) = workspace.or_else(|| self.document.borrow().path().and_then(Path::parent).map(Path::to_owned)) else {
            return;
        };
        self.tree_root.replace(Some(root.clone()));
        let generation = self.scan_revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.scanned_workspace.lock().unwrap().take();
        let revision = self.scan_revision.clone();
        let result = self.scanned_workspace.clone();
        let hwnd = hwnd as usize;
        std::thread::spawn(move || {
            let obsolete = || revision.load(Ordering::Acquire) != generation;
            let scanned = Entry::scan(root, obsolete);
            let mut result = result.lock().unwrap();
            if !obsolete() {
                *result = Some(scanned);
                PostMessageW(hwnd as HWND, TREE_READY, 0, 0);
            }
        });
    }

    unsafe fn show_workspace(&self) {
        let Some(root) = self.scanned_workspace.lock().unwrap().take() else {
            return;
        };
        sidebar::install(self.tree.get(), root);
    }

    fn sidebar_colors(&self) -> sidebar::Colors {
        let colors = self.colors();
        sidebar::Colors {
            // GTK's drawer is the chrome's surface, a step off the page.
            background: colors.surface_low,
            surface: colors.surface,
            text: colors.text,
            accent: colors.accent,
            secondary: colors.secondary,
            on_secondary: colors.on_secondary,
            tertiary: colors.tertiary,
        }
    }

    fn document_paths(&self) -> Vec<PathBuf> {
        let inactive = self.inactive.borrow();
        let current = self.document.borrow();
        let mut ordered: Vec<_> = inactive.iter().collect();
        ordered.insert(self.active.get(), &current);
        ordered
            .into_iter()
            .filter_map(|doc| doc.path().map(Path::to_owned))
            .collect()
    }

    unsafe fn search_folder(&self, parent: HWND) {
        enum Target {
            Tab(usize),
            File(PathBuf),
        }
        let mut targets = Vec::new();
        let mut notes = Vec::new();
        let mut open = std::collections::HashSet::new();
        // The active tab's draft is only stashed on a tab switch.
        {
            let inactive = self.inactive.borrow();
            let current = self.document.borrow();
            let mut tabs: Vec<_> = inactive.iter().collect();
            tabs.insert(self.active.get(), &current);
            for (index, doc) in tabs.into_iter().enumerate() {
                if let Some(path) = doc.path() {
                    open.insert(path.to_owned());
                }
                let text = if index == self.active.get() {
                    self.source_text()
                } else {
                    doc.text().replace("\r\n", "\n").replace('\r', "\n")
                };
                targets.push(Target::Tab(index));
                notes.push((label(doc), text));
            }
        }
        if let Some(root) = self.session.borrow().workspace.as_deref() {
            // Bound retained disk snapshots separately from open documents.
            let mut remaining = 64 * 1024 * 1024usize;
            for path in folder_notes(root) {
                let Ok(path) = path.canonicalize() else { continue };
                if !open.insert(path.clone()) || !path.metadata().is_ok_and(|m| m.len() <= 4 * 1024 * 1024) {
                    continue;
                }
                let Ok(file) = OpenNote::open(&path) else { continue };
                let text = file.markdown().replace("\r\n", "\n").replace('\r', "\n");
                if text.len() > remaining {
                    break;
                }
                remaining -= text.len();
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                targets.push(Target::File(path));
                notes.push((name, text));
            }
        }
        let colors = self.colors();
        self.expressive(); // Publishes the motion setting for the sheet.
        let Some(hit) = picker::search(parent, &notes, colors.canvas, colors.text) else { return };
        if self.find_active.get() {
            self.close_find(parent);
        }
        match &targets[hit.note] {
            Target::Tab(index) => self.select(parent, *index),
            Target::File(path) => {
                self.open(parent, path.clone());
                if self.document.borrow().path() != Some(path.as_path()) {
                    return;
                }
            }
        }
        let text = self.source_text();
        if !hit.still_matches(&notes[hit.note].1, &text) {
            message(parent, crate::i18n::tr("This match changed. Search again for its current location."), MB_OK);
            return;
        }
        self.show_mode(parent, Mode::Source);
        if self.mode.get() == Mode::Source {
            let source = self.source.get();
            SendMessageW(source, EM_SETSEL, hit.span.start, hit.span.end as isize);
            SendMessageW(source, EM_SCROLLCARET, 0, 0);
        }
    }

    unsafe fn quick_switcher(&self, parent: HWND) {
        let open_folder = self.document.borrow().path().and_then(Path::parent).map(Path::to_owned);
        let session = self.session.borrow();
        let mut seen = std::collections::HashSet::new();
        let notes: Vec<_> = self
            .document_paths()
            .into_iter()
            .chain(session.recent.iter().cloned())
            .chain(sidebar::notes(self.tree.get()))
            .filter(|path| seen.insert(path.clone()))
            .collect();
        let names: Vec<_> = notes
            .iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                let folder = path.parent().unwrap_or(Path::new(""));
                // Relative to the workspace or, without one, to the open
                // note's folder (GTK's "Workspace folder" for its notes).
                let root = session.workspace.clone().or_else(|| open_folder.clone());
                let folder = root
                    .as_deref()
                    .and_then(|root| folder.strip_prefix(root).ok())
                    .unwrap_or(folder);
                // Long-path folders read as plain paths (no \\?\ prefix).
                let folder = folder.display().to_string();
                let folder = folder.strip_prefix(r"\\?\").unwrap_or(&folder);
                // Two lines in the sheet, as GTK: the name, then its folder.
                let folder = if folder.is_empty() { crate::i18n::tr("Workspace folder") } else { folder };
                format!("{name}{}{folder}", picker::ROW_SEPARATOR)
            })
            .collect();
        drop(session);
        let open = self.document.borrow().path().map(Path::to_owned);
        let current = open.and_then(|open| notes.iter().position(|path| *path == open));
        // Commands: the name, then its shortcut under it (GTK's rows).
        let commands: Vec<String> = PALETTE_COMMANDS
            .iter()
            .map(|&(command, name)| {
                let name = crate::i18n::tr(name);
                match palette_extras(command).0.map(crate::shortcuts::hint).filter(|hint| !hint.is_empty()) {
                    Some(hint) => format!("{name}{}{hint}", picker::ROW_SEPARATOR),
                    None => name.to_owned(),
                }
            })
            .collect();
        let icons: Vec<Icon> = PALETTE_COMMANDS.iter().map(|&(command, _)| palette_extras(command).1).collect();
        let labels: Vec<_> = names.iter().chain(commands.iter()).map(String::as_str).collect();
        let colors = self.colors();
        self.expressive(); // Publishes the motion setting for the sheet.
        if let Some(selected) =
            picker::quick_switcher(parent, &labels, notes.len(), current, &icons, colors.canvas, colors.text)
        {
            if let Some(path) = notes.get(selected) {
                self.open(parent, path.clone());
            } else if let Some(&(command, _)) = PALETTE_COMMANDS.get(selected - notes.len()) {
                SendMessageW(parent, WM_COMMAND, command, 0);
            }
        }
    }

    fn persist(&self) -> anyhow::Result<()> {
        self.write_session(true)
    }

    fn write_session(&self, keep_drafts: bool) -> anyhow::Result<()> {
        let Some(path) = self.session_path.as_deref() else {
            return Ok(());
        };
        let mut session = self.session.borrow_mut();
        // A second window keeps the first window's tabs for the next start.
        if !extra_window() {
            session.paths = self.document_paths();
        }
        let active = self.document.borrow();
        if !extra_window() {
            session.active = active.path().map(Path::to_owned);
        }
        session.modes = self
            .inactive
            .borrow()
            .iter()
            .filter_map(|note| Some((note.path()?.to_owned(), note.mode)))
            .chain(active.path().map(|path| (path.to_owned(), self.mode.get())))
            .collect();
        {
            let mut drafts = std::collections::BTreeMap::new();
            let mut untitled = 0;
            let mut keep = |path: Option<&Path>, text: String| {
                let key = path.map_or_else(|| { untitled += 1; format!("untitled:{untitled}") }, |path| path.display().to_string());
                drafts.insert(key, text);
            };
            if keep_drafts && active.dirty {
                keep(active.path(), unsafe { self.source_text() });
            }
            for note in self.inactive.borrow().iter().filter(|note| keep_drafts && note.dirty) {
                if let Some(text) = &note.draft {
                    keep(note.path(), text.clone());
                }
            }
            if extra_window() {
                // Its own file: the session's drafts are the first window's.
                crate::window_drafts::write(path, std::process::id(), &drafts)?;
                // And its tabs, so it opens again at the next start.
                let tabs = crate::window_drafts::WindowTabs {
                    paths: self.document_paths(),
                    active: active.path().map(Path::to_owned),
                };
                crate::window_drafts::write_tabs(path, std::process::id(), &tabs)?;
                // The main window may have discarded drafts since we opened.
                session.drafts = Session::read(Some(path)).drafts;
            } else {
                session.drafts = drafts;
            }
        }
        session.new_note_folder = crate::session::NEW_NOTE_FOLDER.lock().ok().and_then(|folder| folder.clone());
        if let Some(choice) = crate::fonts::CHOSEN.lock().ok().and_then(|mut chosen| chosen.take()) {
            session.reading_font = choice;
        }
        if session.preferences.restore_positions {
            let current = active.path().map(|path| {
                let reader = if matches!(self.mode.get(), Mode::Read | Mode::Split) {
                    unsafe { read_surface::anchor(self.reader.get()) }
                } else {
                    active.reader_anchor
                };
                let source = if self.source_loaded.get() {
                    unsafe { visible_character(self.source.get()) }
                } else {
                    active.source_anchor
                };
                (path.to_owned(), (reader, source))
            });
            let inactive = self.inactive.borrow();
            let others = inactive
                .iter()
                .filter_map(|note| Some((note.path()?.to_owned(), (note.reader_anchor, note.source_anchor))));
            for (path, position) in others.chain(current) {
                session.positions.insert(path, position);
            }
            let places = inactive
                .iter()
                .filter_map(|note| Some((note.path()?.to_owned(), note.place.clone()?)))
                .chain(active.path().and_then(|path| {
                    Some((path.to_owned(), unsafe { self.reading_place() }.or_else(|| active.place.clone())?))
                }));
            for (path, place) in places.collect::<Vec<_>>() {
                session.places.insert(path, place);
            }
            while session.places.len() > 300 {
                let first = session.places.keys().next().cloned();
                first.map(|key| session.places.remove(&key));
            }
            while session.positions.len() > 300 {
                let first = session.positions.keys().next().cloned();
                first.map(|key| session.positions.remove(&key));
            }
        }
        session.write(path)
    }

    unsafe fn active_label(&self, doc: &Document) -> Vec<u16> {
        wide(&label(doc))
    }

    /// The caret's place for the status bar, as GTK's "Ln 3, Col 7".
    unsafe fn caret_position(&self) -> String {
        let mut end = 0u32;
        SendMessageW(self.source.get(), EM_GETSEL, 0, &mut end as *mut u32 as isize);
        let (line, column) = self.positions.borrow().at(end as usize);
        crate::i18n::tr("Ln {line}, Col {column}").replace("{line}", &line.to_string()).replace("{column}", &column.to_string())
    }

    /// Source and Split wrap unless Wrap lines is off; Live always wraps.
    unsafe fn apply_wrap(&self) {
        let wrap = !matches!(self.mode.get(), Mode::Source | Mode::Split) || self.session.borrow().preferences.source_wrap;
        let state = if wrap { 1 } else { 2 };
        if self.wrapped.replace(state) != state {
            SendMessageW(self.source.get(), EM_SETTARGETDEVICE, 0, if wrap { 0 } else { 1 });
            self.invalidate_gutter();
        }
    }

    /// The status bar's toggles, right to left before UTF-8: Wrap lines,
    /// then Typewriter; 30 px pills with 12 px padding, 14 px apart.
    unsafe fn status_buttons(&self, bar: HWND) -> Vec<(usize, RECT, String)> {
        let mut client = RECT::default();
        GetClientRect(bar, &mut client);
        let dc = GetDC(bar);
        let previous = SelectObject(dc, self.font.get());
        let measure = |text: &str| {
            let text = wide(text);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len().saturating_sub(1) as i32, &mut size);
            size.cx
        };
        let gap = self.scale(bar, 14);
        let height = self.scale(bar, 30);
        let mut right = client.right - self.scale(bar, 18) - measure("UTF-8") - gap;
        let mut found = Vec::new();
        for (id, title) in [(STATUS_WRAP, "Wrap lines"), (STATUS_TYPEWRITER, "Typewriter")] {
            let title = crate::i18n::tr(title).to_string();
            let width = measure(&title) + self.scale(bar, 24);
            let top = (client.bottom - height) / 2;
            found.push((id, RECT { left: right - width, top, right, bottom: top + height }, title));
            right -= width + gap;
        }
        SelectObject(dc, previous);
        ReleaseDC(bar, dc);
        found
    }

    /// The status bar's natural width, as GTK's minimum: the file kind and
    /// a long caret position on the left, the toggles and UTF-8 on the right.
    unsafe fn status_natural(&self, bar: HWND) -> i32 {
        if bar.is_null() {
            return 0;
        }
        let dc = GetDC(bar);
        let previous = SelectObject(dc, self.font.get());
        let measure = |text: &str| {
            let text = wide(&crate::i18n::tr(text));
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len().saturating_sub(1) as i32, &mut size);
            size.cx
        };
        let text = measure("Markdown") + measure("Ln 10000, Col 100") + measure("UTF-8")
            + measure("Wrap lines") + measure("Typewriter");
        SelectObject(dc, previous);
        ReleaseDC(bar, dc);
        text + self.scale(bar, 18 * 2 + 24 * 2 + 14 * 4)
    }

    unsafe fn status_on(&self, id: usize) -> bool {
        let preferences = self.session.borrow().preferences;
        if id == STATUS_WRAP { preferences.source_wrap } else { preferences.typewriter }
    }

    unsafe fn refresh_tabs(&self, parent: HWND) {
        let inactive = self.inactive.borrow();
        let current = self.document.borrow();
        let mut names: Vec<_> = inactive.iter().map(|doc| wide(&label(doc))).collect();
        names.insert(self.active.get(), self.active_label(&current));
        self.tab_names.replace(names);
        InvalidateRect(self.tabs.get(), null(), 0);
        self.title(parent);
        drop(current);
        drop(inactive);
        self.refresh_outline(true);
    }

    /// Contents: the note's headings with GTK's anchors (repeats get -1, -2…).
    unsafe fn refresh_outline(&self, note_changed: bool) {
        let text = if self.source_loaded.get() {
            self.source_text()
        } else {
            self.document.borrow().text().to_string()
        };
        let mut ids = smd_document::anchors::HeadingIds::default();
        let headings = smd_document::rich_presentation(&text)
            .into_iter()
            .filter(|block| block.kind == smd_document::BlockKind::Heading)
            .map(|block| {
                let title: String = block.runs.iter().map(|run| run.text.as_str()).collect();
                let id = ids.next(&title);
                (block.level.clamp(1, 6), title.trim().to_owned(), id)
            })
            .collect();
        sidebar::outline(self.tree.get(), headings, note_changed);
    }

    /// The find card, painted behind its fields and buttons.
    unsafe fn paint_find(&self, parent: HWND, hdc: HDC) {
        let [band, card, field, replace] = self.find_rects.get();
        if !self.find_active.get() || band.bottom <= band.top {
            return;
        }
        let colors = self.colors();
        let focus = GetFocus();
        let radius = self.scale(parent, 22) as f32;
        let corner = self.scale(parent, 12) as f32;
        let fill = find_field(&colors);
        let painted = self
            .chrome
            .get_or_init(|| chrome::Canvas::new().ok())
            .as_ref()
            .is_some_and(|canvas| {
                canvas
                    .paint(hdc, band, colors.canvas, |canvas| {
                        // GTK's elevated card: a soft shadow under it, drawn
                        // as widening rings fading into the page.
                        let step = self.scale(parent, 1).max(1);
                        for ring in (1..=6).rev() {
                            let spread = ring * step;
                            let shade = mix(colors.canvas, colors.text, (7 - ring) as u32);
                            let rect = RECT { left: card.left - spread, top: card.top - spread + 2 * step, right: card.right + spread, bottom: card.bottom + spread + 2 * step };
                            canvas.rounded(rect, radius + spread as f32, shade, None);
                        }
                        canvas.rounded(card, radius, colors.surface, Some(mix(colors.surface, colors.outline, 45)));
                        for (rect, id) in [(field, FIND_ENTRY), (replace, REPLACE_ENTRY)] {
                            if rect.right > rect.left {
                                let focused = focus == GetDlgItem(parent, id as i32);
                                let outline = if focused { colors.accent } else { mix(fill, colors.outline, 45) };
                                canvas.rounded(rect, corner, fill, Some(outline));
                            }
                        }
                    })
                    .is_ok()
            });
        if !painted {
            let brush = CreateSolidBrush(colors.surface);
            FillRect(hdc, &card, brush);
            DeleteObject(brush);
        }
    }

    /// The Source editor's Text Object Model document.
    unsafe fn text_document(&self) -> Option<windows::Win32::UI::Controls::RichEdit::ITextDocument> {
        use windows::core::Interface;
        const EM_GETOLEINTERFACE: u32 = WM_USER + 60;
        let mut raw: *mut core::ffi::c_void = null_mut();
        SendMessageW(self.source.get(), EM_GETOLEINTERFACE, 0, &mut raw as *mut _ as isize);
        (!raw.is_null())
            .then(|| windows::core::IUnknown::from_raw(raw))
            .and_then(|unknown| unknown.cast::<windows::Win32::UI::Controls::RichEdit::ITextDocument>().ok())
    }

    /// A quiet wash behind every find match in Source (the active one is
    /// the selection), kept out of the undo history; empty clears it.
    unsafe fn wash_source(&self, ranges: &[std::ops::Range<u32>], active: Option<usize>) {
        use windows::Win32::UI::Controls::RichEdit::{tomAutoColor, tomResume, tomSuspend};
        thread_local!(static WASHED: Cell<bool> = const { Cell::new(false) });
        if ranges.is_empty() && !WASHED.get() {
            return;
        }
        let Some(document) = self.text_document() else { return };
        let populating = self.populating.replace(true);
        let _ = document.Undo(tomSuspend.0);
        if WASHED.get() {
            if let Ok(font) = document.Range(0, i32::MAX).and_then(|all| all.GetFont()) {
                let _ = font.SetBackColor(tomAutoColor.0);
            }
        }
        let colors = self.colors();
        let tint = |amount: f32| {
            let mix = |shift: u32| {
                let channel = |color: u32| ((color >> shift) & 0xff) as f32;
                ((channel(colors.canvas) * (1.0 - amount) + channel(colors.accent) * amount).round() as u32) << shift
            };
            (mix(0) | mix(8) | mix(16)) as i32
        };
        // The current match stands out as Read shows it; the rest are quieter.
        let (wash, current) = (tint(0.16), tint(0.42));
        for (index, range) in ranges.iter().enumerate().take(5_000) {
            if let Ok(font) = document.Range(range.start as i32, range.end as i32).and_then(|found| found.GetFont()) {
                let _ = font.SetBackColor(if Some(index) == active { current } else { wash });
            }
        }
        WASHED.set(!ranges.is_empty());
        let _ = document.Undo(tomResume.0);
        self.populating.set(populating);
    }

    /// Put back unsaved text from the last run (a crash included): over
    /// its note when the file still differs, or as a new untitled tab.
    unsafe fn restore_drafts(&self, parent: HWND, drafts: std::collections::BTreeMap<String, String>) {
        if drafts.is_empty() {
            return;
        }
        self.stash();
        let apply = |doc: &mut Document| {
            let Some(path) = doc.path() else { return };
            if let Some(text) = drafts.get(&path.display().to_string()) {
                if doc.differs_from_saved(text) {
                    doc.draft = Some(text.clone());
                    doc.dirty = true;
                }
            }
        };
        apply(&mut self.document.borrow_mut());
        self.inactive.borrow_mut().iter_mut().for_each(apply);
        for (key, text) in drafts.iter().filter(|(key, _)| key.starts_with("untitled:")) {
            let _ = key;
            self.inactive.borrow_mut().push(Document {
                mode: Mode::Live,
                draft: Some(text.clone()),
                dirty: true,
                ..Default::default()
            });
        }
        self.activate(parent);
    }

    unsafe fn text_changed(&self, parent: HWND, replaced_all: bool) {
        let units = self.source_units();
        let text = Self::decode_source(&units);
        self.folds_changed(units, replaced_all);
        let mut doc = self.document.borrow_mut();
        let dirty = doc.differs_from_saved(&text);
        let changed = doc.dirty != dirty;
        doc.dirty = dirty;
        if !dirty {
            doc.draft = None;
        }
        doc.autosave_at = (dirty && !doc.disk_notice && doc.file.is_some() && self.session.borrow().preferences.autosave)
            .then(|| std::time::Instant::now() + std::time::Duration::from_millis(900));
        drop(doc);
        if self.mode.get() == Mode::Source {
            self.positions.replace(crate::source_position::Positions::new(&text));
        }
        if changed || self.mode.get() == Mode::Source {
            self.refresh_tabs(parent);
        }
        self.arm_autosave(parent);
        SetTimer(parent, DRAFT_TIMER, 3000, None);
    }

    /// Where the reader is in the current note, as text: the top of Read's
    /// page or of the editor, in the note's source.
    unsafe fn reading_place(&self) -> Option<smd_document::reading_place::ReadingPlace> {
        let utf16 = if matches!(self.mode.get(), Mode::Read | Mode::Split) || !self.source_loaded.get() {
            let (_, _, block, anchors) = read_surface::split_view(self.reader.get())?;
            crate::split_sync::source_of(&anchors, block)?
        } else {
            visible_character(self.source.get()).max(0) as usize
        };
        let text = self.source_text();
        let mut seen = 0;
        let byte = text
            .char_indices()
            .find(|(_, c)| {
                seen += c.len_utf16();
                seen > utf16
            })
            .map_or(text.len(), |(at, _)| at);
        smd_document::reading_place::ReadingPlace::record(&text, byte)
    }

    unsafe fn stash(&self) {
        // A tab restored without being shown has nothing on screen to keep.
        if self.restoring.get() {
            return;
        }
        self.settle();
        let draft = self.document.borrow().dirty.then(|| self.source_text());
        let mut document = self.document.borrow_mut();
        if let Some(draft) = draft {
            document.draft = Some(draft);
        }
        if matches!(self.mode.get(), Mode::Read | Mode::Split) {
            document.reader_anchor = read_surface::anchor(self.reader.get());
        }
        drop(document);
        let place = self.reading_place();
        let mut document = self.document.borrow_mut();
        if place.is_some() {
            document.place = place;
        }
        if self.source_loaded.get() {
            document.source_anchor = visible_character(self.source.get());
            let (mut start, mut end) = (0u32, 0u32);
            SendMessageW(self.source.get(), EM_GETSEL, &mut start as *mut u32 as usize, &mut end as *mut u32 as isize);
            document.caret = Some((start as usize, end as usize));
        }
        document.mode = self.mode.get();
    }

    unsafe fn activate(&self, parent: HWND) {
        // Another tab may have changed a linked note since its preview.
        self.link_cache.borrow_mut().clear();
        // Without a workspace the drawer follows the open note's folder.
        if self.session.borrow().workspace.is_none() {
            let folder = self.document.borrow().path().and_then(Path::parent).map(Path::to_owned);
            if folder.is_some() && folder != *self.tree_root.borrow() {
                self.refresh_workspace(parent);
            }
        }
        self.hide_link_tip(parent);
        let mode = self.document.borrow().mode;
        self.folding.take();
        self.fold_text.take();
        // Live's styling and its parked copy belong to the tab being left:
        // carried over, the next tab's Live resumed it and stayed raw
        // Markdown (a tab in Read, after a new tab, then Live).
        self.live_parked.take();
        if let Some(projection) = self.live.take() {
            let populating = self.populating.replace(true);
            projection.clear(self.source.get(), self.colors().text);
            self.populating.set(populating);
        }
        self.clear_embeds();
        KillTimer(parent, LIVE_TIMER);
        KillTimer(parent, LIVE_SCROLL_TIMER);
        if self.source_loaded.get() {
            self.set_editor_text(windows_sys::w!(""));
            self.source_loaded.set(false);
        }
        read_surface::clear(self.reader.get());
        self.show_mode(parent, mode);
        self.refresh_tabs(parent);
    }

    unsafe fn set_editor_text(&self, text: *const u16) {
        self.populating.set(true);
        let source = self.source.get();
        SendMessageW(source, EM_SETSEL, 0, -1);
        SendMessageW(source, EM_REPLACESEL, 0, text as isize);
        SendMessageW(source, EM_SETSEL, 0, 0);
        self.hang_paragraphs(None);
        // Windows checks spelling in each run's language: the note's own.
        let language = smd_document::note_language::declared(&self.document.borrow().text().to_owned())
            .into_iter()
            .next();
        set_editor_language(source, language.as_deref());
        SendMessageW(source, EM_EMPTYUNDOBUFFER, 0, 0);
        self.populating.set(false);
        if let Ok(mut document) = self.document.try_borrow_mut() {
            document.native_from = document.history.len();
            if document.settled.is_none() {
                document.settled = Some(document.text().replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
    }

    /// Record a pause in typing in this tab's history.
    unsafe fn settle(&self) {
        if !self.source_loaded.get() {
            return;
        }
        let now = self.source_text();
        let mut document = self.document.borrow_mut();
        let before = document.settled.replace(now.clone());
        if let Some(edit) = before.and_then(|before| smd_document::text_edit::TextEdit::between(&before, &now)) {
            document.history.push(edit);
            document.future.clear();
            if document.history.len() > 100 {
                document.history.remove(0);
                document.native_from = document.native_from.saturating_sub(1);
            }
        }
    }

    /// Ctrl+Z / Ctrl+Y: the editor's own undo first; past what it holds
    /// (after a tab switch or reload), this tab's history.
    unsafe fn undo_redo(&self, undo: bool) -> bool {
        const EM_CANUNDO: u32 = 0x00C6;
        const EM_CANREDO: u32 = WM_USER + 85;
        let source = self.source.get();
        let native = if undo { EM_CANUNDO } else { EM_CANREDO };
        if SendMessageW(source, native, 0, 0) != 0 {
            return SendMessageW(source, if undo { EM_UNDO } else { EM_REDO }, 0, 0) != 0;
        }
        self.settle();
        let edit = {
            let mut document = self.document.borrow_mut();
            if undo {
                let floor = document.native_from;
                document.history.truncate(floor);
                document.history.pop()
            } else {
                document.future.pop()
            }
        };
        let Some(edit) = edit else { return false };
        // Only the changed span is replaced, and the caret lands on it (as
        // GTK's undo does), not the whole note with the caret at the top.
        let (from, len, with) = if undo {
            (edit.at, edit.inserted_len(), edit.removed.clone())
        } else {
            (edit.at, edit.removed_len(), edit.inserted.clone())
        };
        SendMessageW(source, EM_SETSEL, from, (from + len) as isize);
        SendMessageW(source, EM_REPLACESEL, 1, wide(&with).as_ptr() as isize);
        let end = from + with.encode_utf16().count();
        SendMessageW(source, EM_SETSEL, from, end as isize);
        SendMessageW(source, EM_SCROLLCARET, 0, 0);
        SendMessageW(source, EM_EMPTYUNDOBUFFER, 0, 0);
        self.hang_paragraphs(Some(from));
        let mut document = self.document.borrow_mut();
        if undo {
            document.future.push(edit);
        } else {
            document.history.push(edit);
        }
        document.native_from = document.history.len();
        drop(document);
        // What the editor really holds now, so the next pause records
        // only new typing.
        let now = self.source_text();
        self.document.borrow_mut().settled = Some(now);
        true
    }

    /// Wrapped list and quote lines continue under their text, not under
    /// the marker, as GTK and Android show Source: each paragraph's hanging
    /// indent is the measured width of its `- `, `1. `, `> ` or `- [ ] `.
    /// With `near`, only the paragraphs around that character (typing);
    /// a paragraph whose indent is already right is left alone, so typing
    /// adds no invisible undo steps.
    unsafe fn hang_paragraphs(&self, near: Option<usize>) {
        use windows::Win32::UI::Controls::RichEdit::{PARAFORMAT2, PFM_OFFSET};
        const EM_SETPARAFORMAT: u32 = WM_USER + 71;
        const EM_GETPARAFORMAT: u32 = WM_USER + 61;
        const EM_POSFROMCHAR: u32 = 0x00D6;
        static PREFIX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let prefix = PREFIX.get_or_init(|| {
            regex::Regex::new(r"^[ \t]*(?:(?:>[ \t]?)|(?:[-*+][ \t]+(?:\[[ xX]\][ \t]+)?)|(?:\d{1,9}[.)][ \t]+))*").unwrap()
        });
        let source = self.source.get();
        // Indents are layout, not edits: keep them out of the undo history.
        let document = self.text_document();
        if let Some(document) = &document {
            let _ = document.Undo(windows::Win32::UI::Controls::RichEdit::tomSuspend.0);
        }
        let text = self.source_text();
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(source).max(96) as i32;
        let (mut from, mut to) = (0u32, 0u32);
        SendMessageW(source, EM_GETSEL, &mut from as *mut u32 as usize, &mut to as *mut u32 as isize);
        let populating = self.populating.replace(true);
        let started = std::time::Instant::now();
        let whole = near.is_none();
        // No selection or change notifications for the moves below: each
        // EM_SETSEL otherwise reaches the window as EN_SELCHANGE.
        const EM_GETEVENTMASK: u32 = WM_USER + 59;
        let mask = if whole { SendMessageW(source, EM_GETEVENTMASK, 0, 0) } else { 0 };
        if whole {
            SendMessageW(source, EM_SETEVENTMASK, 0, 0);
            SendMessageW(source, WM_SETREDRAW, 0, 0);
        }
        let x_at = |index: usize| {
            let mut point = POINT::default();
            SendMessageW(source, EM_POSFROMCHAR, &mut point as *mut POINT as usize, index as isize);
            point.x
        };
        let lines: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches('\r')).collect();
        let live = self.mode.get() == Mode::Live;
        // Typing touches the caret's paragraph and the one before it (Enter).
        let caret_line = near.map(|at| {
            let mut start = 0;
            lines.iter().position(|line| {
                start += line.encode_utf16().count() + 1;
                at < start
            }).unwrap_or(lines.len().saturating_sub(1))
        });
        let mut hangs: Vec<(usize, i32)> = Vec::new();
        let mut start = 0usize;
        for (index, line) in lines.iter().enumerate() {
            let length = line.encode_utf16().count();
            let wanted = caret_line.is_none_or(|at| index + 1 >= at && index <= at);
            if wanted {
                let marker = prefix.find(line).map_or(0, |found| line[..found.end()].encode_utf16().count());
                // Live hides `>` away from the caret: hang from after it, as
                // GTK, rather than from wherever it was when this ran.
                let quoted = if live {
                    let trimmed = line.trim_start_matches(|ch: char| ch == '>' || ch == ' ' || ch == '\t');
                    let quote = &line[..line.len() - trimmed.len()];
                    if quote.contains('>') { quote.encode_utf16().count().min(marker) } else { 0 }
                } else {
                    0
                };
                let offset = if marker == 0 || marker == length || marker == quoted {
                    0
                } else {
                    (x_at(start + marker) - x_at(start + quoted)).max(0) * 1440 / dpi
                };
                if whole {
                    // Every paragraph is at 0 already; set them after
                    // measuring all, so a format change never makes the
                    // next measurement lay the note out again.
                    if offset > 15 {
                        hangs.push((start, offset));
                    }
                    start += length + 1;
                    continue;
                }
                let mut current = PARAFORMAT2::default();
                current.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
                SendMessageW(source, EM_SETSEL, start, start as isize);
                SendMessageW(source, EM_GETPARAFORMAT, 0, &mut current as *mut PARAFORMAT2 as isize);
                if (current.Base.dxOffset - offset).abs() > 15 {
                    let mut format = PARAFORMAT2::default();
                    format.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
                    format.Base.dwMask = PFM_OFFSET;
                    format.Base.dxOffset = offset;
                    SendMessageW(source, EM_SETPARAFORMAT, 0, &format as *const PARAFORMAT2 as isize);
                }
            }
            start += length + 1;
        }
        // Frozen, Rich Edit lays the note out once at the end instead of
        // after each paragraph's new indent, as folding and Live do.
        let frozen = whole && document.as_ref().is_some_and(|document| document.Freeze().is_ok());
        if whole {
            // One reset for every paragraph, then only the lines with a list
            // or quote marker: no per-line read back (EM_SETSEL plus
            // EM_GETPARAFORMAT for each of a long note's lines was most of
            // a mode switch). A hang never moves a line's first character,
            // so the measurements above still hold.
            let mut format = PARAFORMAT2::default();
            format.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
            format.Base.dwMask = PFM_OFFSET;
            format.Base.dxOffset = 0;
            SendMessageW(source, EM_SETSEL, 0, -1);
            SendMessageW(source, EM_SETPARAFORMAT, 0, &format as *const PARAFORMAT2 as isize);
        }
        for (at, offset) in hangs {
            let mut format = PARAFORMAT2::default();
            format.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
            format.Base.dwMask = PFM_OFFSET;
            format.Base.dxOffset = offset;
            SendMessageW(source, EM_SETSEL, at, at as isize);
            SendMessageW(source, EM_SETPARAFORMAT, 0, &format as *const PARAFORMAT2 as isize);
        }
        if frozen {
            if let Some(document) = &document {
                let _ = document.Unfreeze();
            }
        }
        SendMessageW(source, EM_SETSEL, from as usize, to as isize);
        if whole {
            SendMessageW(source, EM_SETEVENTMASK, 0, mask);
            SendMessageW(source, WM_SETREDRAW, 1, 0);
            InvalidateRect(source, null(), 1);
        }
        if let Some(document) = &document {
            let _ = document.Undo(windows::Win32::UI::Controls::RichEdit::tomResume.0);
        }
        self.populating.set(populating);
        if whole {
            crate::perf_log::span("hang_paragraphs", started);
        }
    }

    unsafe fn load_editor(&self) -> bool {
        let parent = GetParent(self.reader.get());
        if self.source.get().is_null() && !self.create_editor(parent) {
            message(
                parent,
                "Windows could not start the note editor.",
                MB_OK | MB_ICONERROR,
            );
            return false;
        }
        if !self.source_loaded.get() {
            let text = wide(self.document.borrow().text());
            self.set_editor_text(text.as_ptr());
            self.source_loaded.set(true);
            let caret = self.document.borrow().caret;
            if let Some((start, end)) = caret {
                SendMessageW(self.source.get(), EM_SETSEL, start, end as isize);
            }
            restore_character(self.source.get(), self.document.borrow().source_anchor);
        }
        true
    }

    unsafe fn select(&self, parent: HWND, requested: usize) {
        let previous = self.active.get();
        if previous == requested || requested > self.inactive.borrow().len() {
            return;
        }
        self.stash();
        let target = if requested > previous {
            requested - 1
        } else {
            requested
        };
        let mut inactive = self.inactive.borrow_mut();
        let doc = inactive.remove(target);
        let old = self.document.replace(doc);
        inactive.insert(
            if previous > requested {
                previous - 1
            } else {
                previous
            },
            old,
        );
        self.active.set(requested);
        drop(inactive);
        self.activate(parent);
    }

    /// Runs a shortcut's action; false when it does not apply here (the
    /// key then goes on to the focused control).
    unsafe fn run_shortcut(&self, hwnd: HWND, action: &str, target: HWND, repeat: bool) -> bool {
        // Held keys repeat only what makes sense to repeat.
        let repeats = matches!(
            action,
            "next_tab" | "previous_tab" | "move_tab_left" | "move_tab_right" | "zoom_in" | "zoom_out" | "find_next" | "find_previous"
        );
        if repeat && !repeats {
            return true;
        }
        let command = match action {
            "new_window" => NEW_WINDOW,
            "new_note" => NEW_TAB,
            "open" => OPEN,
            "save" => SAVE,
            "save_as" => SAVE_AS,
            "redo" => REDO,
            "find" => FIND,
            "replace" => REPLACE_OPEN,
            "find-word" | "find-regex" if !self.find_active.get() => return false,
            "find-word" => FIND_WORD,
            "find-regex" => FIND_REGEX,
            "find_next" | "find_previous" => {
                if self.find_active.get() {
                    self.update_find(hwnd, if action == "find_next" { 1 } else { -1 });
                } else {
                    self.open_find(hwnd);
                }
                return true;
            }
            "quick_switcher" => COMMANDS,
            "search_folder" => SEARCH_FOLDER,
            "close_tab" => CLOSE_TAB,
            "next_tab" => NEXT_TAB,
            "previous_tab" => PREVIOUS_TAB,
            "move_tab_left" => MOVE_TAB_LEFT,
            "move_tab_right" => MOVE_TAB_RIGHT,
            "reopen_tab" => REOPEN_TAB,
            "close_window" => CLOSE_WINDOW,
            "settings" => SETTINGS,
            "fullscreen" => {
                self.toggle_fullscreen(hwnd);
                return true;
            }
            "zoom_in" => ZOOM_IN,
            "zoom_out" => ZOOM_OUT,
            "zoom_reset" => ZOOM_RESET,
            "typewriter_scroll" => STATUS_TYPEWRITER,
            "mode_live" => LIVE,
            "mode_editor" => SOURCE,
            "mode_reader" => READ,
            "mode_split" => SPLIT,
            _ => {
                let Some(number) = action.strip_prefix("tab_").and_then(|n| n.parse::<usize>().ok()) else { return false };
                // In the editor Ctrl+1–6 make headings: the editor keeps them.
                if target == self.source.get() {
                    return false;
                }
                let count = self.inactive.borrow().len() + 1;
                let wanted = if number == 9 { count - 1 } else { number - 1 };
                if wanted < count {
                    self.select(hwnd, wanted);
                }
                return true;
            }
        };
        SendMessageW(hwnd, WM_COMMAND, command, 0);
        true
    }

    unsafe fn open_find(&self, parent: HWND) {
        let opening = !self.find_active.get();
        self.find_active.set(true);
        self.layout(parent);
        // GTK's revealer: the card drops in on the shared curve.
        if opening && self.expressive() {
            self.find_reveal.set(Some((std::time::Instant::now(), 0)));
            self.find_frame(parent);
            SetTimer(parent, FIND_TIMER, 8, None);
        }
        let field = GetDlgItem(parent, FIND_ENTRY as i32);
        SetFocus(field);
        SendMessageW(field, EM_SETSEL, 0, -1);
        self.update_find(parent, 0);
    }

    unsafe fn close_find(&self, parent: HWND) {
        self.find_active.set(false);
        self.find_reveal.set(None);
        KillTimer(parent, FIND_TIMER);
        read_surface::show_match(self.reader.get(), None, Vec::new());
        self.wash_source(&[], None);
        self.layout(parent);
        SetFocus(if self.mode.get() == Mode::Read {
            self.reader.get()
        } else {
            self.source.get()
        });
    }

    unsafe fn update_find(&self, parent: HWND, movement: i32) {
        self.show_find(parent, movement, None);
    }

    unsafe fn show_find(&self, parent: HWND, movement: i32, after_replace: Option<u32>) {
        if !self.find_active.get() {
            return;
        }
        let query = field_text(GetDlgItem(parent, FIND_ENTRY as i32));
        let in_reader = self.mode.get() == Mode::Read;
        let mut reader_matches = Vec::new();
        let mut source_matches = Vec::new();
        let search =
            (!query.trim().is_empty()).then(|| find::Search::new(&query, self.find_options.get()));
        let mut loose = false;
        if let Some(Ok(search)) = &search {
            if in_reader {
                reader_matches = read_surface::find_matches(self.reader.get(), search, false);
                if reader_matches.is_empty() && !self.find_options.get().regex {
                    reader_matches = read_surface::find_matches(self.reader.get(), search, true);
                    loose = !reader_matches.is_empty();
                }
            } else {
                let source = self.source_text();
                source_matches = search.matches(&source, false);
                if after_replace.is_none() && source_matches.is_empty() && !self.find_options.get().regex {
                    source_matches = search.matches(&source, true);
                    loose = !source_matches.is_empty();
                }
            }
        }
        let count = reader_matches.len() + source_matches.len();
        let index = if count == 0 {
            0
        } else if let Some(end) = after_replace {
            // Don't wrap back into text we just inserted. Find Next can still wrap.
            source_matches.iter().position(|range| range.start >= end).unwrap_or(count)
        } else if movement == 0 {
            // Typing keeps the search where the reader is: in the editor,
            // the first match at or after the selection (the match being
            // grown); in Read, the match shown before, if it still exists.
            if in_reader {
                self.find_index.get().min(count - 1)
            } else {
                let editor = self.source.get();
                let mut caret = 0u32;
                SendMessageW(editor, EM_GETSEL, &mut caret as *mut u32 as usize, 0);
                // As GTK: a caret scrolled out of view no longer anchors the
                // search; it starts from the page being read.
                let (top, bottom) = visible_chars(editor);
                if caret < top || caret > bottom {
                    caret = top;
                }
                source_matches.iter().position(|range| range.start >= caret).unwrap_or(0)
            }
        } else {
            (self.find_index.get() as i32 + movement).rem_euclid(count as i32) as usize
        };
        self.find_index.set(index.min(count.saturating_sub(1)));
        if in_reader {
            read_surface::show_match(self.reader.get(), reader_matches.get(index).cloned(), reader_matches.clone());
        } else if let Some(range) = source_matches.get(index) {
            self.wash_source(&source_matches, Some(index));
            let source = self.source.get();
            SendMessageW(source, EM_SETSEL, range.start as usize, range.end as isize);
            SendMessageW(source, EM_SCROLLCARET, 0, 0);
            self.highlight_reader();
        } else {
            self.wash_source(&[], None);
        }
        self.find_status.replace(if index == count && count != 0 {
            format!("– / {count}")
        } else if loose {
            format!("{} / {count} close", index + 1)
        } else if count != 0 {
            format!("{} / {count}", index + 1)
        } else if search.as_ref().is_some_and(Result::is_err) {
            "Invalid pattern".into()
        } else if search.is_some() {
            "No matches".into()
        } else {
            String::new()
        });
        InvalidateRect(GetDlgItem(parent, FIND_STATUS as i32), null(), 0);
    }

    /// Replace the current match (then go to the next) or every match, in
    /// the Markdown, as one undoable edit.
    unsafe fn replace_found(&self, parent: HWND, all: bool) {
        if !matches!(self.mode.get(), Mode::Live | Mode::Source | Mode::Split) {
            return;
        }
        let read = |id: usize| field_text(GetDlgItem(parent, id as i32));
        let (query, with) = (read(FIND_ENTRY), read(REPLACE_ENTRY));
        let options = self.find_options.get();
        let Some(Ok(search)) = (!query.is_empty()).then(|| find::Search::new(&query, options)) else {
            return;
        };
        let source = self.source_text();
        let editor = self.source.get();
        if all {
            let (text, count) = search.replace_all(&source, &with, options.regex);
            if count == 0 {
                return;
            }
            SendMessageW(editor, EM_SETSEL, 0, -1);
            SendMessageW(editor, EM_REPLACESEL, 1, wide(&text).as_ptr() as isize);
            self.hang_paragraphs(None);
            self.find_index.set(0);
            self.update_find(parent, 0);
            self.find_status.replace(crate::i18n::tr("Replaced {count}").replace("{count}", &count.to_string()));
            InvalidateRect(GetDlgItem(parent, FIND_STATUS as i32), null(), 0);
            return;
        }
        let mut from = 0u32;
        SendMessageW(editor, EM_GETSEL, &mut from as *mut u32 as usize, 0);
        let Some((range, replacement)) = search.replacement(&source, from, &with, options.regex) else {
            return;
        };
        SendMessageW(editor, EM_SETSEL, range.start as usize, range.end as isize);
        SendMessageW(editor, EM_REPLACESEL, 1, wide(&replacement).as_ptr() as isize);
        let end = range.start + replacement.encode_utf16().count() as u32;
        SendMessageW(editor, EM_SETSEL, end as usize, end as isize);
        self.show_find(parent, 0, Some(end));
    }

    unsafe fn new_tab(&self, parent: HWND) {
        if self.document.borrow().path().is_none() && !self.document.borrow().dirty {
            self.show_mode(parent, Mode::Live);
            return;
        }
        self.stash();
        let mut inactive = self.inactive.borrow_mut();
        inactive.insert(
            self.active.get(),
            self.document.replace(Document {
                mode: Mode::Live,
                ..Default::default()
            }),
        );
        self.active.set(inactive.len());
        drop(inactive);
        self.activate(parent);
    }

    /// Whether a dragged tab at `point` (strip coordinates) is far enough
    /// from the strip to become a window of its own.
    unsafe fn tab_outside(&self, strip: HWND, point: POINT) -> bool {
        let mut rect: RECT = std::mem::zeroed();
        GetClientRect(strip, &mut rect);
        let margin = self.scale(strip, 48);
        point.y < rect.top - margin || point.y > rect.bottom + margin
    }

    /// A tab's menu, as GTK's: move it to a window of its own, or close it.
    unsafe fn tab_menu(&self, parent: HWND, index: usize, count: usize, at: POINT) {
        use crate::i18n::tr;
        let items = vec![
            menu::Item::new(TAB_TO_WINDOW, tr("Move to new window")).icon(Icon::OpenNote).enabled(count > 1),
            menu::Item::new(TAB_CLOSE, tr("Close tab")).icon(Icon::Close).shortcut(crate::shortcuts::hint("close_tab")).group(),
        ];
        let colors = self.colors();
        let action = menu::show(
            parent,
            RECT { left: at.x, top: at.y, right: at.x, bottom: at.y },
            &items,
            menu::Style { background: colors.surface, selected: mix(colors.surface, colors.accent, 18), ink: colors.text, font: self.font.get() },
        );
        match action {
            TAB_TO_WINDOW => self.move_to_window(parent, index),
            TAB_CLOSE => self.close_tab_at(parent, index),
            _ => {}
        }
    }

    /// The tab at `index` goes to a new Reze window (its own process, as
    /// New window), saved first so the new window opens its edits.
    unsafe fn move_to_window(&self, parent: HWND, index: usize) {
        self.select(parent, index);
        if self.document.borrow().dirty {
            self.save(parent, false);
        }
        let (path, dirty) = {
            let document = self.document.borrow();
            (document.path().map(Path::to_owned), document.dirty)
        };
        let Some(path) = path.filter(|_| !dirty) else { return };
        let Ok(exe) = std::env::current_exe() else { return };
        if std::process::Command::new(exe).arg("--new-window").arg(&path).spawn().is_ok() {
            self.close_tab(parent);
        }
    }

    unsafe fn close_tab_at(&self, parent: HWND, requested: usize) {
        let active = self.active.get();
        if active == requested {
            self.close_tab(parent);
            return;
        }
        let index = requested - usize::from(requested > active);
        let dirty = self
            .inactive
            .borrow()
            .get(index)
            .is_some_and(|doc| doc.dirty);
        if dirty {
            // Shown first, so Save can write it and the prompt names it.
            self.select(parent, requested);
            self.close_tab(parent);
            return;
        }
        let closed = self.inactive.borrow_mut().remove(index);
        self.remember_closed(&closed);
        if requested < active {
            self.active.set(active - 1);
        }
        self.refresh_tabs(parent);
    }

    /// The shared unsaved-changes prompt (reze_services::unsaved) for the
    /// note on screen: false keeps it open.
    unsafe fn confirm_current(&self, parent: HWND) -> bool {
        use reze_services::unsaved;
        use crate::i18n::tr;
        let (dirty, untitled, name) = {
            let doc = self.document.borrow();
            let name = doc.path().and_then(Path::file_name).map_or_else(|| tr("Untitled").to_owned(), |name| name.to_string_lossy().into_owned());
            (doc.dirty, doc.file.is_none(), name)
        };
        if !dirty {
            return true;
        }
        let labels: Vec<&str> = unsaved::BUTTONS.iter().map(|choice| tr(choice.label())).collect();
        let default = unsaved::BUTTONS.iter().position(|choice| *choice == unsaved::DEFAULT).unwrap_or(2);
        let answer = crate::notice::ask_titled(parent, Some(&unsaved::title(tr(unsaved::TITLE), &name)), tr(unsaved::BODY), &labels, default);
        match unsaved::step(unsaved::Choice::at(answer), untitled) {
            // save() runs Save as for an untitled note.
            unsaved::Step::Save | unsaved::Step::SaveAs => unsaved::closes_after_save(self.save(parent, false)),
            unsaved::Step::Close => true,
            unsaved::Step::Stay => false,
        }
    }

    unsafe fn close_tab(&self, parent: HWND) {
        if !self.confirm_current(parent) {
            return;
        }
        self.remember_closed(&self.document.borrow());
        let mut inactive = self.inactive.borrow_mut();
        let (index, next) = if inactive.is_empty() {
            (0, Document::default())
        } else {
            let index = self.active.get().min(inactive.len() - 1);
            (index, inactive.remove(index))
        };
        self.active.set(index);
        self.document.replace(next);
        drop(inactive);
        self.activate(parent);
    }

    fn remember_closed(&self, doc: &Document) {
        let Some(path) = doc.path() else { return };
        let mut closed = self.closed.borrow_mut();
        closed.retain(|known| known != path);
        closed.push(path.to_owned());
        let excess = closed.len().saturating_sub(20);
        closed.drain(..excess);
    }

    /// Opens the most recently closed note that still exists.
    unsafe fn reopen_closed(&self, parent: HWND) {
        loop {
            let Some(path) = self.closed.borrow_mut().pop() else { return };
            if path.exists() {
                self.open(parent, path);
                return;
            }
        }
    }

    unsafe fn open(&self, parent: HWND, path: PathBuf) {
        let file = match OpenNote::open(&path) {
            Ok(file) => file,
            // Restoring the last session, a note that no longer reads is
            // left out quietly (the window is not even shown yet).
            Err(_) if self.restoring.get() => return,
            Err(error) => {
                message(
                    parent,
                    &format!("Could not open {}. {error}", path.display()),
                    MB_OK | MB_ICONERROR,
                );
                return;
            }
        };
        self.session.borrow_mut().remember(&file.path);
        if self.document.borrow().path() == Some(&file.path) {
            return;
        }
        let already_open = self
            .inactive
            .borrow()
            .iter()
            .position(|doc| doc.path() == Some(&file.path));
        if let Some(index) = already_open {
            self.select(parent, index + usize::from(index >= self.active.get()));
            return;
        }
        self.stash();
        let mode = self
            .session
            .borrow()
            .modes
            .get(&file.path)
            .copied()
            // An empty note opens ready for typing, as GTK; others read.
            .unwrap_or(match &*file.note {
                smd_portable::Note::Markdown { text, .. } if text.trim().is_empty() => Mode::Live,
                smd_portable::Note::Portable { document, .. } if document.markdown.trim().is_empty() => Mode::Live,
                _ => Mode::Read,
            });
        let (mut reader_anchor, mut source_anchor) = {
            let session = self.session.borrow();
            session
                .preferences
                .restore_positions
                .then(|| session.positions.get(&file.path).copied())
                .flatten()
                .unwrap_or_default()
        };
        // The place's words, wherever edits above them have moved them.
        let place = {
            let session = self.session.borrow();
            session.preferences.restore_positions.then(|| session.places.get(&file.path).cloned()).flatten()
        };
        if let Some(place) = &place {
            let text = match &*file.note {
                smd_portable::Note::Markdown { text, .. } => text.as_str(),
                smd_portable::Note::Portable { document, .. } => document.markdown.as_str(),
            };
            // Found where it was, the note has not moved: the saved
            // positions are finer (a place inside a long paragraph).
            if let Some(found) = place.find(text).filter(|&found| found != place.at) {
                let utf16 = text[..found].encode_utf16().count();
                source_anchor = utf16 as isize;
                reader_anchor = read_surface::Anchor::at_source(utf16);
            }
        }
        let old = self.document.replace(Document {
            mode,
            file: Some(file),
            reader_anchor,
            source_anchor,
            place,
            ..Default::default()
        });
        if old.file.is_some() || old.dirty {
            let mut inactive = self.inactive.borrow_mut();
            inactive.insert(self.active.get(), old);
            self.active.set(inactive.len());
        }
        if !self.restoring.get() {
            self.activate(parent);
        }
    }

    /// Coming back to the window: a note another program changed reloads
    /// when it has no unsaved edits (as Android does); with edits, it says
    /// so once and keeps them (saving then asks for Save As).
    unsafe fn check_disk(&self, parent: HWND) {
        let (path, dirty) = {
            let document = self.document.borrow();
            match document.file.as_ref() {
                Some(file) if file.changed_on_disk() => (file.path.clone(), document.dirty),
                _ => return,
            }
        };
        if dirty {
            let mut doc = self.document.borrow_mut();
            doc.autosave_at = None;
            let warned = std::mem::replace(&mut doc.disk_notice, true);
            drop(doc);
            if !warned {
                // GTK's two ways out: take the other version (keeping these
                // edits in a recovered copy), or keep these and save over it.
                // Dismissed, the edits stay and autosave waits.
                let choice = crate::notice::ask(
                    parent,
                    &crate::i18n::tr("Another program changed this note while you were editing. Reload its version, or keep yours and save over it."),
                    &[&crate::i18n::tr("Keep mine"), &crate::i18n::tr("Reload from disk")],
                );
                match choice {
                    Some(0) => self.keep_mine(parent),
                    Some(1) => self.reload_from_disk(parent, &path),
                    _ => {}
                }
            }
            return;
        }
        let Ok(file) = OpenNote::open(&path) else { return };
        {
            let mut document = self.document.borrow_mut();
            document.file = Some(file);
            document.draft = None;
            document.disk_notice = false;
        }
        self.activate(parent);
    }

    /// Keep mine: save over the other program's version from now on.
    unsafe fn keep_mine(&self, parent: HWND) {
        let mut doc = self.document.borrow_mut();
        let Some(file) = doc.file.as_mut() else { return };
        if file.keep_mine().is_err() {
            return;
        }
        doc.disk_notice = false;
        if doc.dirty && self.session.borrow().preferences.autosave {
            doc.autosave_at = Some(std::time::Instant::now() + std::time::Duration::from_millis(900));
        }
        drop(doc);
        self.arm_autosave(parent);
    }

    /// Reload from disk, keeping the edits it replaces in a recovered copy
    /// (%LOCALAPPDATA%\Reze\recovered), as GTK does.
    unsafe fn reload_from_disk(&self, parent: HWND, path: &Path) {
        let mine = self.source_text();
        let copy = match recover_copy(path, &mine) {
            Ok(copy) => copy,
            Err(error) => {
                crate::notice::tell(parent, &format!("{} {error}", crate::i18n::tr("Could not keep a copy of your edits, so the note was not reloaded.")));
                return;
            }
        };
        let Ok(file) = OpenNote::open(path) else {
            crate::notice::tell(parent, &crate::i18n::tr("Could not reload the note from disk."));
            return;
        };
        {
            let mut document = self.document.borrow_mut();
            document.file = Some(file);
            document.draft = None;
            document.dirty = false;
            document.autosave_at = None;
            document.disk_notice = false;
        }
        self.activate(parent);
        let open = crate::notice::ask(
            parent,
            &crate::i18n::tr("Reloaded from disk. Your edits are kept in a recovered copy."),
            &[&crate::i18n::tr("OK"), &crate::i18n::tr("Open copy")],
        );
        if open == Some(1) {
            self.open(parent, copy);
        }
    }

    /// Settings › AI agents: GTK's and the Mac's page (Local and Cloud MCP).
    unsafe fn agents(&self, parent: HWND) {
        settings::START_PAGE.store(settings::AGENTS_PAGE, std::sync::atomic::Ordering::Relaxed);
        self.show_settings(parent);
    }

    /// Live Agent Access as it was when Reze last ran.
    unsafe fn live_agents(&self, hwnd: HWND) {
        if let Err(error) = services::restore() {
            message(hwnd, &error, MB_OK | MB_ICONERROR);
        }
    }

    /// One request from an agent, on the window thread, as GTK's bridge.
    unsafe fn agent_request(
        &self,
        hwnd: HWND,
        payload: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        use serde_json::{json, Value};
        let mode_name = |mode: Mode| match mode {
            Mode::Read => "read",
            Mode::Live => "live",
            Mode::Source => "source",
            Mode::Split => "split",
        };
        // Every open note: the active one reads from the editor.
        let active_source = self.source_text();
        let mut tabs = Vec::new();
        {
            let inactive = self.inactive.borrow();
            let document = self.document.borrow();
            let count = inactive.len() + 1;
            let mut rest = inactive.iter();
            for position in 0..count {
                let is_active = position == self.active.get();
                let doc = if is_active {
                    &*document
                } else {
                    rest.next().unwrap()
                };
                let source = if is_active {
                    active_source.clone()
                } else {
                    doc.text().to_owned()
                };
                let path = doc
                    .path()
                    .map(|path| {
                        let path = path.display().to_string();
                        path.strip_prefix(r"\\?\")
                            .map(str::to_owned)
                            .unwrap_or(path)
                    })
                    .unwrap_or_default();
                let id = if path.is_empty() {
                    format!("draft-{position}")
                } else {
                    format!("tab-{}", &reze_services::agent_bridge::revision(&path)[..12])
                };
                tabs.push((id, position, is_active, label(doc), path, doc.dirty, source));
            }
        }
        let action = payload["action"].as_str().unwrap_or_default();
        if action == "list_tabs" {
            let list: Vec<Value> = tabs
                .iter()
                .map(|(id, _, active, title, path, dirty, source)| {
                    json!({
                        "id": id,
                        "windowId": "main",
                        "title": title,
                        "path": path,
                        "format": "markdown",
                        "isDirty": dirty,
                        "sourceLength": source.chars().count(),
                        "revision": reze_services::agent_bridge::revision(source),
                        "active": active,
                    })
                })
                .collect();
            return Ok(json!({ "tabs": list }));
        }
        let tab_id = payload["tabId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128)
            .ok_or("tabId is required")?;
        let (id, position, active, title, path, dirty, source) = tabs
            .into_iter()
            .find(|tab| tab.0 == tab_id)
            .ok_or("The requested live tab is no longer open")?;
        // Agents edit notes, never a script open as text: Windows runs
        // .bat/.ps1/.vbs by extension, so those stay read-only to agents.
        let editable = || -> Result<(), String> {
            if path.is_empty() || crate::storage::agent_editable(std::path::Path::new(&path)) {
                Ok(())
            } else {
                Err("Agents can only edit notes (.md, .markdown, .smd, .reze, .fmd, .txt)".to_owned())
            }
        };
        let current = reze_services::agent_bridge::revision(&source);
        let base =
            json!({ "tabId": id, "revision": current, "sourceLength": source.chars().count() });
        let merge = |extra: Value| {
            let mut value = base.clone();
            if let (Value::Object(target), Value::Object(extra)) = (&mut value, extra) {
                target.extend(extra);
            }
            value
        };
        let check_revision = || -> Result<(), String> {
            (payload["expectedRevision"].as_str() == Some(current.as_str()))
                .then_some(())
                .ok_or_else(|| {
                    "Revision conflict: the note changed; read it again before editing".to_owned()
                })
        };
        let need_active = || -> Result<(), String> {
            active.then_some(()).ok_or_else(|| {
                "The note is not on screen; activate its tab and try again".to_owned()
            })
        };
        match action {
            "get_source" => Ok(merge(
                json!({ "source": source, "title": title, "isDirty": dirty }),
            )),
            "set_source" => {
                editable()?;
                need_active()?;
                check_revision()?;
                let next = payload["source"].as_str().ok_or("source must be text")?;
                if !self.load_editor() {
                    return Err("Could not load the editor".to_owned());
                }
                self.set_editor_text(wide(next).as_ptr());
                self.text_changed(hwnd, true);
                match self.mode.get() {
                    Mode::Live | Mode::Source => self.refresh_live(true),
                    Mode::Read => self.render(),
                    Mode::Split => {
                        self.render();
                        self.refresh_live(true);
                    }
                }
                Ok(json!({
                    "tabId": id,
                    "revision": reze_services::agent_bridge::revision(next),
                    "sourceLength": next.chars().count(),
                    "isDirty": self.document.borrow().dirty,
                }))
            }
            "get_context" => {
                let limit = payload["limit"].as_u64().unwrap_or(6000).clamp(1, 12_000) as usize;
                let mode = self.mode.get();
                let (visible, selection) = if active && matches!(mode, Mode::Read | Mode::Split) {
                    read_surface::context(self.reader.get(), limit)
                } else {
                    let start = if active {
                        visible_character(self.source.get()).max(0) as usize
                    } else {
                        0
                    };
                    (source.chars().skip(start).take(limit).collect(), None)
                };
                Ok(merge(json!({
                    "title": title,
                    "mode": mode_name(if active { mode } else { Mode::Read }),
                    "active": active,
                    "isDirty": dirty,
                    "visibleText": visible,
                    "selection": selection,
                })))
            }
            "latex_review" => {
                let repairs = smd_document::repair::suggest_repairs(&source);
                let clip = |text: &str| text.chars().take(2000).collect::<String>();
                let view: Vec<Value> = repairs
                    .iter()
                    .take(40)
                    .enumerate()
                    .map(|(index, repair)| {
                        json!({
                            "index": index,
                            "before": clip(&repair.before),
                            "after": clip(&repair.after),
                            "reason": repair.reason,
                        })
                    })
                    .collect();
                let truncated = view.len() < repairs.len();
                Ok(merge(
                    json!({ "repairs": view, "total": repairs.len(), "truncated": truncated }),
                ))
            }
            "render_tab" => {
                need_active()?;
                let width = payload["width"].as_u64().unwrap_or(1600).clamp(64, 1600) as u32;
                let jpeg = match payload["imageFormat"].as_str().unwrap_or("png") {
                    "png" => false,
                    "jpeg" => true,
                    _ => return Err("imageFormat must be png or jpeg".into()),
                };
                let (data, w, h) = capture_view(hwnd, width, jpeg)?;
                Ok(merge(json!({
                    "title": title,
                    "mode": mode_name(self.mode.get()),
                    "mime_type": if jpeg { "image/jpeg" } else { "image/png" },
                    "data": base64_encode(&data),
                    "width": w,
                    "height": h,
                })))
            }
            "activate_document" | "open_document" => {
                if !active {
                    self.select(hwnd, position);
                }
                Ok(merge(json!({ "active": true })))
            }
            "save_document" => {
                editable()?;
                need_active()?;
                check_revision()?;
                self.save(hwnd, false);
                Ok(merge(json!({ "saving": true })))
            }
            _ => Err("This operation is not available in the Windows edition yet".into()),
        }
    }

    unsafe fn begin_export(&self, hwnd: HWND, command: usize) {
        if self.exporting.get() {
            message(hwnd, "An export is already in progress.", MB_OK);
            return;
        }
        let path = {
            let doc = self.document.borrow();
            if doc.dirty {
                None
            } else {
                doc.path().map(Path::to_owned)
            }
        };
        let Some(path) = path else {
            message(hwnd, "Save the note before exporting.", MB_OK);
            return;
        };
        // GTK's "Export note" dialog: the format, and for PDF its options.
        let colors = self.colors();
        let saved = self.session.borrow().pdf_options.clone();
        let mut saved = saved.unwrap_or_else(|| serde_json::json!({}));
        if command == THEMED_PDF {
            saved["themed"] = serde_json::json!(true);
        }
        let start = match command {
            PORTABLE => 1,
            OBSIDIAN => 3,
            _ => 0,
        };
        let Some(choice) = crate::pdf_options::ask(
            hwnd,
            Some(&saved),
            crate::pdf_options::Colors {
                background: colors.canvas,
                text: colors.text,
                accent: colors.accent,
                on_accent: colors.on_accent,
                surface: colors.surface,
            },
            start,
        ) else {
            return;
        };
        let format = match choice {
            crate::pdf_options::Choice::Portable => Format::Portable,
            crate::pdf_options::Choice::Markdown => Format::Markdown,
            crate::pdf_options::Choice::Zip => Format::Obsidian,
            crate::pdf_options::Choice::Pdf { options, themed } => {
                self.session.borrow_mut().pdf_options = Some(options.clone());
                // The light Material theme: the accent, deepened enough to
                // read on paper.
                let light_accent = themed.then(|| {
                    let rgb = from_rgb(self.colors().accent);
                    let [_, r, g, b] = rgb.to_be_bytes();
                    let luminance = 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
                    let scale = (0.45 * 255.0 / luminance.max(1.0)).min(1.0);
                    let [r, g, b] = [r, g, b].map(|byte| (scale * f64::from(byte)).round() as u8);
                    format!("#{r:02x}{g:02x}{b:02x}")
                });
                Format::Pdf { light_accent, options: Some(options.to_string()) }
            }
        };
        let suffix = format.extension();
        let filter = match suffix {
            "pdf" => "PDF document\0*.pdf\0\0",
            "reze" => "Reze note\0*.reze\0\0",
            "md" => "Markdown\0*.md\0\0",
            _ => "Obsidian ZIP\0*.zip\0\0",
        };
        let suggested = path
            .file_stem()
            .map(|stem| format!("{}.{suffix}", stem.to_string_lossy()));
        let Some(output) =
            file_dialog_in(hwnd, true, filter, suffix, path.parent(), suggested.as_deref())
        else {
            return;
        };
        self.exporting.set(true);
        if let Some(shared) = self.sharing.borrow_mut().as_mut() {
            *shared = Some(output.clone());
        }
        let result = self.export_result.clone();
        let hwnd = hwnd as usize;
        std::thread::spawn(move || {
            let exported = export::run(path, output, format);
            result.lock().unwrap().replace(exported);
            PostMessageW(hwnd as HWND, EXPORT_DONE, 0, 0);
        });
    }

    unsafe fn finish_export(&self, hwnd: HWND) {
        let result = self.export_result.lock().unwrap().take();
        if !matches!(result, Some(Ok(()))) {
            self.sharing.replace(None);
        }
        self.exporting.set(false);
        match result {
            Some(Ok(())) => match self.sharing.take().flatten() {
                // Shared: Windows' Share sheet takes the saved copy.
                Some(path) if crate::share::file(hwnd, &path).is_ok() => {}
                Some(_) => {
                    message(hwnd, "Share copy saved. Windows' Share sheet could not open.", MB_OK | MB_ICONINFORMATION);
                }
                None => {
                    message(hwnd, "Export saved.", MB_OK | MB_ICONINFORMATION);
                }
            },
            Some(Err(error)) => {
                message(hwnd, &format!("{error:#}"), MB_OK | MB_ICONERROR);
            }
            None => {}
        }
    }

    unsafe fn repair_math(&self, hwnd: HWND) {
        use smd_document::repair;
        let text = self.source_text();
        let changes = repair::suggest_repairs(&text);
        if changes.is_empty() {
            message(hwnd, "No LaTeX repairs found.", MB_OK);
            return;
        }
        let colors = self.colors();
        if let Some(chosen) = crate::repair::choose(
            hwnd,
            &text,
            &changes,
            crate::repair::Style {
                background: colors.canvas,
                surface: colors.surface,
                text: colors.text,
                accent: colors.accent,
                on_accent: colors.on_accent,
                font: self.font.get(),
            },
        ) {
            if self.source_text() != text {
                message(
                    hwnd,
                    "The note changed. Open the review again to see current repairs.",
                    MB_OK,
                );
                return;
            }
            let repaired = repair::apply_repairs(&text, &chosen);
            let selection = self.selection(&text);
            let caret = selection.0.min(repaired.chars().count());
            self.apply_edit(
                &text,
                Edit {
                    start: 0,
                    end: text.chars().count(),
                    text: repaired,
                    select: (caret, caret),
                },
            );
            if self.mode.get() == Mode::Read {
                self.render();
            }
        }
    }

    unsafe fn popup(&self, parent: HWND, anchor: usize) -> usize {
        use menu::Item;
        let items = if anchor == RECENT {
            let session = self.session.borrow();
            let mut items: Vec<_> = session
                .recent
                .iter()
                .enumerate()
                .map(|(index, path)| {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    Item::new(RECENT_FIRST + index, name)
                })
                .collect();
            if items.is_empty() {
                items.push(Item::new(0, "No recent notes"));
            } else {
                items.push(Item::new(CLEAR_RECENT, "Clear recent notes"));
            }
            items
        } else if anchor == EXPORT_MENU {
            [
                (PDF, "Export PDF…"),
                (THEMED_PDF, "Export light Material PDF…"),
                (OBSIDIAN, "Export Obsidian ZIP…"),
                (PORTABLE, "Export Reze…"),
            ]
            .into_iter()
            .map(|(id, title)| Item::new(id, title))
            .collect::<Vec<_>>()
        } else if anchor == MORE {
            let folded = folded_tools(parent);
            let mut items: Vec<Item> = [(FIND, "Find in note", Icon::Find), (SHARE, "Share…", Icon::Share), (AGENTS, "AI agents…", Icon::Agents)]
                .into_iter()
                .filter(|(id, ..)| folded.contains(id))
                .map(|(id, title, icon)| Item::new(id, title).icon(icon))
                .collect();
            // GTK's menu: four commands with icons and keys, then the
            // note's word count as its footer. The rest live in the quick
            // switcher (Ctrl+P).
            let first = items.len();
            let hint = crate::shortcuts::hint;
            items.extend([
                Item::new(INSERT_MEDIA, "Insert image or file…").icon(Icon::Image),
                Item::new(REOPEN_TAB, "Reopen closed tab")
                    .icon(Icon::Undo)
                    .shortcut(hint("reopen_tab"))
                    .enabled(!self.closed.borrow().is_empty()),
                Item::new(SAVE_AS, "Save as").icon(Icon::Save).shortcut(hint("save_as")),
                Item::new(COMMANDS, "Quick switcher").icon(Icon::OpenNote).shortcut(hint("quick_switcher")),
            ]);
            if first > 0 {
                items[first].group = true;
            }
            let text = self.source_text();
            let words = text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count();
            let characters = text.chars().filter(|ch| !matches!(ch, '\r' | '\n')).count();
            items.push(Item::footer(format!("{words} words · {characters} characters · {} min read", words.div_ceil(200))));
            items
        } else {
            let dark = self.session.borrow().theme == Some(Theme::Dark);
            let mut items = [
                (LIGHT, "Light"),
                (DARK, "Dark"),
                (SEED, "Custom seed color…"),
                (RESET_SEED, "Reset seed color"),
                (SAVE_AS, "Save as…"),
                (WORDS, "Word count"),
                (PRESENT_STEPS, "Present steps…"),
                (AGENTS, "AI agents…"),
                (REPAIR, "Repair LaTeX…"),
            ]
            .into_iter()
            .map(|(id, title)| Item::new(id, title))
            .collect::<Vec<_>>();
            items[usize::from(dark)].checked = true;
            items
        };
        let mut rect = RECT::default();
        GetWindowRect(
            GetDlgItem(parent, if anchor == RECENT || folded_tools(parent).contains(&anchor) { MORE } else { anchor } as i32),
            &mut rect,
        );
        if self.fullscreen.get().is_some() && anchor == EXPORT_MENU {
            let study = self.study.get();
            if let Some(&(_, button)) = self
                .study_buttons(study)
                .iter()
                .find(|&&(id, _)| id == EXPORT_MENU)
            {
                rect = button;
                MapWindowPoints(study, null_mut(), (&mut rect as *mut RECT).cast(), 2);
            }
        }
        let colors = self.colors();
        menu::show(
            parent,
            rect,
            &items,
            menu::Style {
                background: colors.surface,
                selected: mix(colors.surface, colors.accent, 18),
                ink: colors.text,
                font: self.font.get(),
            },
        )
    }

    unsafe fn source_text(&self) -> String {
        if !self.source_loaded.get() {
            return self
                .document
                .borrow()
                .text()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
        }
        Self::decode_source(&self.source_units())
    }

    fn decode_source(units: &[u16]) -> String {
        String::from_utf16_lossy(units).replace("\r\n", "\n").replace('\r', "\n")
    }

    // GT_DEFAULT includes hidden text and counts one unit per paragraph.
    unsafe fn source_units(&self) -> Vec<u16> {
        let edit = self.source.get();
        let options = TextLength {
            flags: GTL_PRECISE | GTL_NUMBYTES,
            code_page: UTF16_CODE_PAGE,
        };
        let size = SendMessageW(
            edit,
            EM_GETTEXTLENGTHEX,
            (&options as *const TextLength) as usize,
            0,
        );
        let mut buffer = vec![0u16; size.max(0) as usize / 2 + 1];
        let request = GetText {
            capacity_bytes: (buffer.len() * 2) as u32,
            flags: 0,
            code_page: UTF16_CODE_PAGE,
            default_char: null(),
            used_default_char: null_mut(),
        };
        let read = SendMessageW(
            edit,
            EM_GETTEXTEX,
            (&request as *const GetText) as usize,
            buffer.as_mut_ptr() as isize,
        );
        let read = (read.max(0) as usize).min(buffer.len().saturating_sub(1));
        buffer.truncate(read);
        buffer
    }

    unsafe fn selection(&self, text: &str) -> (usize, usize) {
        let mut start = 0u32;
        let mut end = 0u32;
        SendMessageW(
            self.source.get(),
            EM_GETSEL,
            (&mut start as *mut u32) as usize,
            (&mut end as *mut u32) as isize,
        );
        (
            editor::utf16_to_char(text, start as usize),
            editor::utf16_to_char(text, end as usize),
        )
    }

    unsafe fn apply_edit(&self, text: &str, edit: Edit) {
        if !self.load_editor() {
            return;
        }
        let hwnd = self.source.get();
        let start = editor::char_to_utf16(text, edit.start);
        let end = editor::char_to_utf16(text, edit.end);
        if start != end || !edit.text.is_empty() {
            SendMessageW(hwnd, EM_SETSEL, start, end as isize);
            SendMessageW(hwnd, EM_REPLACESEL, 1, wide(&edit.text).as_ptr() as isize);
        }
        let after = self.source_text();
        SendMessageW(
            hwnd,
            EM_SETSEL,
            editor::char_to_utf16(&after, edit.select.0),
            editor::char_to_utf16(&after, edit.select.1) as isize,
        );
    }

    /// Read's task box clicked: tick or untick that task in the note, as
    /// typing `x` between its brackets would (undoable, saved as any edit).
    unsafe fn tick_task(&self, block: usize) {
        let Some(utf16) = read_surface::block_source(self.reader.get(), block) else { return };
        if !self.load_editor() {
            return;
        }
        let text = self.source_text();
        let at = editor::utf16_to_char(&text, utf16);
        let edit = editor::per_line(&text, at, at, editing::toggle_task);
        // Only a tick: a line that is not a task is never made into one.
        let before: String = text.chars().skip(edit.start).take(edit.end - edit.start).collect();
        if before.chars().count() != edit.text.chars().count() || before == edit.text {
            return;
        }
        let caret = self.selection(&text);
        // The page stays where it is while the note renders again.
        self.document.borrow_mut().reader_anchor = read_surface::anchor(self.reader.get());
        self.apply_edit(&text, edit);
        let after = self.source_text();
        SendMessageW(
            self.source.get(),
            EM_SETSEL,
            editor::char_to_utf16(&after, caret.0),
            editor::char_to_utf16(&after, caret.1) as isize,
        );
        if self.mode.get() == Mode::Read {
            self.render();
        }
    }

    /// Keep an image with the note and return its Markdown target: inside a
    /// portable note, beside a saved one, or, for a note not saved yet, in
    /// the new-note folder (where Save starts), moving with it on first save.
    unsafe fn store_image(&self, bytes: &[u8], name_hint: &str) -> Option<String> {
        let parent = GetParent(self.source.get());
        let mut borrowed = self.document.borrow_mut();
        let document = &mut *borrowed;
        let result = match document.file.as_mut() {
            Some(note) => note.insert_asset(bytes, name_hint),
            None => match crate::session::new_note_folder() {
                // Its first save finds the picture again from its link.
                Some(folder) => storage::insert_untitled_asset(&folder, bytes, name_hint),
                None => Err(anyhow::anyhow!("Choose a new note location in Settings › Writing first.")),
            },
        };
        drop(borrowed);
        match result {
            Ok(target) => Some(target),
            Err(error) => {
                message(parent, &format!("{error:#}"), MB_OK | MB_ICONERROR);
                None
            }
        }
    }

    unsafe fn insert_block(&self, markdown: &str) {
        let text = self.source_text();
        let (start, end) = self.selection(&text);
        self.apply_edit(&text, editor::block_edit(&text, start, end, markdown));
        SendMessageW(self.source.get(), EM_SCROLLCARET, 0, 0);
    }

    unsafe fn insert_image(&self, bytes: &[u8], name_hint: &str) {
        if let Some(target) = self.store_image(bytes, name_hint) {
            self.insert_block(&format!("![Image]({target})"));
        }
    }

    /// ⋮ › Insert image or file…: a picture goes in with the note (as a
    /// drop does), any other file as a link to it.
    unsafe fn insert_media(&self, parent: HWND) {
        let Some(path) = file_dialog_in(parent, false, MEDIA_FILTER, "", None, None) else { return };
        self.insert_files(&[path]);
        if self.mode.get() == Mode::Read {
            self.render();
        }
    }

    /// The image viewer's Replace and Remove (GTK's `edit_image`): finds the
    /// picture's own link in the source. Remove takes its line when it stood
    /// alone; Replace keeps its alt text. Both undo as one step.
    unsafe fn edit_image(&self, parent: HWND, slot: usize, remove: bool) {
        use smd_document::editing::{image_links, image_removal, replaced_image};
        let text = self.source_text();
        let found = crate::projection::media_image(&text, &self.document.borrow().step_positions, slot)
            .and_then(|(target, occurrence)| image_links(&text, &target).into_iter().nth(occurrence));
        let Some(link) = found else {
            crate::notice::tell(parent, &crate::i18n::tr("Couldn't locate this image in the source. Use Source mode to edit its reference."));
            return;
        };
        let chars = |byte: usize| text[..byte].chars().count();
        if remove {
            let taken = image_removal(&text, link);
            let at = chars(taken.start);
            self.apply_edit(&text, Edit { start: at, end: chars(taken.end), text: String::new(), select: (at, at) });
            self.render();
            read_surface::toast(self.reader.get(), "Removed the image. Undo brings it back.");
            return;
        }
        let expected = text[link.clone()].to_owned();
        let Some(path) = file_dialog_in(parent, false, MEDIA_FILTER, "", None, None) else { return };
        let Some(markdown) = self.file_markdown(&path) else { return };
        // The note may have changed while the chooser was open.
        let now = self.source_text();
        if now.get(link.clone()) != Some(expected.as_str()) {
            crate::notice::tell(parent, &crate::i18n::tr("The note changed; the image was not replaced."));
            return;
        }
        let (start, end) = (chars(link.start), chars(link.end));
        let markdown = replaced_image(&expected, markdown);
        let caret = start + markdown.chars().count();
        self.apply_edit(&now, Edit { start, end, text: markdown, select: (caret, caret) });
        self.render();
    }

    /// The Markdown for one chosen file: a picture is kept with the note,
    /// anything else linked where it is.
    unsafe fn file_markdown(&self, path: &Path) -> Option<String> {
        let (folder, markdown_note) = {
            let doc = self.document.borrow();
            let folder = doc.path().and_then(Path::parent).map(Path::to_owned);
            let markdown = doc.file.as_ref().is_some_and(|file| {
                matches!(file.note.as_ref(), smd_portable::Note::Markdown { .. })
            });
            (folder, markdown)
        };
        if let Some(link) = editor::file_link(path, folder.as_deref(), markdown_note) {
            return Some(link);
        }
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = read_image_file(path).ok()?;
        let target = self.store_image(&bytes, &name)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        Some(format!("![{stem}]({target})"))
    }

    unsafe fn insert_files(&self, paths: &[PathBuf]) -> bool {
        let (folder, markdown_note) = {
            let doc = self.document.borrow();
            let folder = doc.path().and_then(Path::parent).map(Path::to_owned);
            let markdown = doc.file.as_ref().is_some_and(|file| {
                matches!(file.note.as_ref(), smd_portable::Note::Markdown { .. })
            });
            (folder, markdown)
        };
        let mut links = Vec::new();
        let mut skipped = Vec::new();
        for path in paths.iter().take(MAX_DROPPED_FILES) {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            if let Some(link) = editor::file_link(path, folder.as_deref(), markdown_note) {
                links.push(link);
                continue;
            }
            match read_image_file(path) {
                Ok(bytes) => {
                    if let Some(target) = self.store_image(&bytes, &name) {
                        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                        links.push(format!("![{stem}]({target})"));
                    }
                }
                Err(_) => skipped.push(name),
            }
        }
        if !links.is_empty() {
            self.insert_block(&links.join("\n\n"));
        }
        if !skipped.is_empty() {
            message(
                GetParent(self.source.get()),
                &format!("Could not read image. {}", skipped.join(", ")),
                MB_OK | MB_ICONERROR,
            );
        }
        !links.is_empty()
    }

    unsafe fn drop_files(&self, drop: HDROP) {
        let mut point = POINT::default();
        let client = DragQueryPoint(drop, &mut point) != 0;
        let paths = clipboard::drop_paths(drop);
        DragFinish(drop);
        if paths.is_empty() {
            return;
        }
        if client {
            let editor = self.source.get();
            let offset = SendMessageW(editor, EM_CHARFROMPOS, 0, (&point as *const POINT) as isize);
            if offset >= 0 {
                SendMessageW(editor, EM_SETSEL, offset as usize, offset);
            }
        }
        self.insert_files(&paths);
    }

    unsafe fn paste(&self) -> bool {
        let Some(contents) = clipboard::read(self.source.get()) else {
            return false;
        };
        // Files copied in File Explorer: images go in as pictures.
        if !contents.files.is_empty() && contents.files.iter().all(|path| smd_portable::asset_mime(&path.to_string_lossy()).is_some()) {
            return self.insert_files(&contents.files);
        }
        if let Some(bytes) = contents.image.as_deref().filter(|_| contents.text.is_none()) {
            self.insert_image(bytes, "image.png");
            return true;
        }

        let text = self.source_text();
        let (start, end) = self.selection(&text);
        let selected: String = text.chars().skip(start).take(end - start).collect();
        let before: String = text.chars().take(start).collect();
        let plain = contents
            .text
            .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"));
        let replacement = plain
            .as_deref()
            .and_then(|plain| {
                editing::paste_text(
                    plain,
                    &selected,
                    &before,
                    self.session.borrow().preferences.youtube_cards,
                )
            })
            .or_else(|| {
                (!editing::in_code(&before))
                    .then_some(contents.html)
                    .flatten()
                    .map(|html| editing::html_to_markdown(&html))
                    .filter(|text| !text.is_empty() && !plain.as_ref().is_some_and(|p| p.trim() == text.as_str()))
            })
            .or_else(|| plain.map(|text| {
                editor::paste_plain(text, &before, self.session.borrow().preferences.latex_autofix)
            }));
        // A card is a block of its own, like a picture; its title follows.
        if let Some(card) = replacement.as_ref().filter(|text| text.starts_with("[![YouTube video](")) {
            self.insert_block(card);
            fetch_youtube_title(GetParent(self.source.get()), card.clone());
            return true;
        }
        if let Some(replacement) = replacement {
            let caret = start + replacement.chars().count();
            self.apply_edit(
                &text,
                Edit {
                    start,
                    end,
                    text: replacement,
                    select: (caret, caret),
                },
            );
        }
        true
    }

    /// The note a link's target opens, by Read's local-link policy; a unique
    /// wiki stem can also name a note nested anywhere in the workspace.
    fn note_for_link(&self, target: &str) -> Option<PathBuf> {
        read_surface::local_note(target).or_else(|| {
            // Recheck its relative path through the same local-link policy.
            let smd_document::links::Link::Local { path, .. } = smd_document::links::classify(target) else {
                return None;
            };
            if path.contains('/') || Path::new(&path).extension().is_some() { return None; }
            let root = self.session.borrow().workspace.clone()
                .or_else(|| self.document.borrow().path()?.parent().map(Path::to_owned))?;
            let root = editor::ordinary_path(&root);
            let notes = self.wiki_candidates();
            let (_, file) = &notes[editor::wiki_index(&notes, &path)?];
            let relative = file.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/");
            read_surface::note_in(&root, None, &relative)
        })
    }

    /// A link preview's (title, excerpt), as GTK's: a note's name (› the
    /// heading) over its readable opening, a heading here, a web address.
    fn link_preview(&self, target: &str) -> Option<(String, String)> {
        use smd_document::links::{classify, Link};
        match classify(target) {
            Link::Web(address) | Link::Mail(address) => Some((address, String::new())),
            Link::Anchor(heading) => Some((format!("# {heading}"), String::new())),
            Link::Blocked => None,
            Link::Local { fragment, .. } => {
                if let Some(cached) = self.link_cache.borrow().get(target) {
                    return cached.clone();
                }
                let found = self.note_for_link(target).and_then(|path| {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::fs::File::open(&path).ok()?.take(8 << 20).read_to_end(&mut bytes).ok()?;
                    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_owned();
                    let text = smd_portable::Note::searchable_text(bytes, &extension).ok()?;
                    let name = path.file_stem()?.to_string_lossy().into_owned();
                    let title = if fragment.is_empty() { name } else { format!("{name} › {fragment}") };
                    Some((title, smd_document::editing::link_excerpt(&text, &fragment)))
                });
                let entry = found.or_else(|| Some((crate::i18n::tr("Could not find the linked note in this workspace.").to_string(), String::new())));
                self.link_cache.borrow_mut().insert(target.to_owned(), entry.clone());
                entry
            }
        }
    }

    /// The pointer is over `link` (or no link): its preview follows after
    /// GTK's tooltip delay; leaving it hides the preview.
    unsafe fn hover_link(&self, parent: HWND, link: Option<String>) {
        if link.is_some() && (*self.link_shown.borrow() == link || *self.link_pending.borrow() == link) {
            return;
        }
        self.hide_link_tip(parent);
        if link.is_some() {
            self.link_pending.replace(link);
            SetTimer(parent, LINK_TIP_TIMER, 450, None);
        }
    }

    unsafe fn show_link_tip(&self, parent: HWND) {
        KillTimer(parent, LINK_TIP_TIMER);
        let Some(link) = self.link_pending.borrow_mut().take() else { return };
        if GetForegroundWindow() != parent {
            return;
        }
        let Some((title, excerpt)) = self.link_preview(&link) else { return };
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        let colors = self.colors();
        crate::link_tip::show(
            parent,
            at,
            &title,
            &excerpt,
            crate::link_tip::Colors { surface: colors.surface, ink: colors.text },
            ui_font(parent),
        );
        self.link_shown.replace(Some(link));
    }

    unsafe fn hide_link_tip(&self, parent: HWND) {
        KillTimer(parent, LINK_TIP_TIMER);
        self.link_pending.replace(None);
        if self.link_shown.replace(None).is_some() || crate::link_tip::shown() {
            crate::link_tip::hide();
        }
    }

    /// GTK's editor menu: what is under the pointer (table, code, formula,
    /// link) first, then editing, the selection's web actions, and the note.
    /// `pointer` is the right-click's screen point; `None` opens at the caret
    /// (the Menu key or Shift+F10). Over a rendered block (`on_block`) the
    /// caret stays, so Live keeps the block drawn, as GTK.
    unsafe fn editor_menu(&self, hwnd: HWND, pointer: Option<POINT>, on_block: bool) {
        use crate::i18n::tr;
        let source = self.source.get();
        if source.is_null() || self.mode.get() == Mode::Read {
            return;
        }
        let text = self.source_text();
        let (start, end) = self.selection(&text);
        let (at, client) = match pointer {
            Some(screen) => {
                let mut client = screen;
                ScreenToClient(source, &mut client);
                let unit = SendMessageW(source, EM_CHARFROMPOS, 0, &client as *const POINT as isize).max(0) as usize;
                let at = editor::utf16_to_char(&text, unit);
                // A click outside the selection moves the caret there, as GTK.
                if !on_block && !(start < end && (start..=end).contains(&at)) {
                    SendMessageW(source, EM_SETSEL, unit, unit as isize);
                }
                (at, client)
            }
            None => {
                let mut client = live::position(source, editor::char_to_utf16(&text, end) as i32);
                client.y += 20 * GetDpiForWindow(source).max(96) as i32 / 96;
                (end, client)
            }
        };
        let (start, end) = self.selection(&text);
        let selected: String = text.chars().skip(start).take(end.saturating_sub(start)).collect();
        let link = self.editor_link_at(client.x, client.y);
        let table = editor::table_at(&text, at);
        let (code, tex) = match smd_document::copyable_at(&text, at as i32) {
            Some(smd_document::Copyable::Code(code)) => (Some(code), None),
            Some(smd_document::Copyable::Math { tex, .. }) => (None, Some(tex)),
            None => (None, None),
        };
        let mut items: Vec<menu::Item> = Vec::new();
        let section = |items: &mut Vec<menu::Item>, group: Vec<menu::Item>| {
            for (index, item) in group.into_iter().enumerate() {
                items.push(if index == 0 && !items.is_empty() { item.group() } else { item });
            }
        };
        // A misspelled word under the pointer: GTK's suggestions first.
        let language = smd_document::note_language::declared(&text)
            .into_iter()
            .next()
            .unwrap_or_else(crate::i18n::user_locale);
        let misspelling = (self.session.borrow().preferences.spell_check && start == end && code.is_none() && tex.is_none())
            .then(|| editor::word_at(&text, at))
            .flatten()
            .filter(|(word, _)| crate::spelling::misspelled(&language, word));
        let suggestions = misspelling
            .as_ref()
            .map(|(word, _)| crate::spelling::suggestions(&language, word))
            .unwrap_or_default();
        if misspelling.is_some() {
            let mut group: Vec<menu::Item> = suggestions
                .iter()
                .enumerate()
                .map(|(index, word)| menu::Item::new(SPELL_SUGGEST + index, word.clone()))
                .collect();
            if group.is_empty() {
                group.push(menu::Item::new(SPELL_SUGGEST + 9, tr("No suggestions")).enabled(false));
            }
            section(&mut items, group);
            section(&mut items, vec![
                menu::Item::new(SPELL_ADD, tr("Add to dictionary")).icon(Icon::Add),
                menu::Item::new(SPELL_IGNORE, tr("Ignore")),
            ]);
        }
        if table.is_some() {
            section(&mut items, vec![menu::Item::new(EDIT_COPY_TABLE, tr("Copy as Markdown")).icon(Icon::Table)]);
        }
        if code.is_some() {
            section(&mut items, vec![menu::Item::new(EDIT_COPY_CODE, tr("Copy code")).icon(Icon::Code)]);
        }
        if tex.is_some() {
            section(&mut items, vec![menu::Item::new(EDIT_COPY_TEX, tr("Copy LaTeX")).icon(Icon::Formula)]);
        }
        if let Some(href) = &link {
            let external = href.contains("://") || href.starts_with("mailto:");
            section(&mut items, vec![
                menu::Item::new(EDIT_OPEN_LINK, tr(if external { "Open link" } else { "Open linked note" })).icon(Icon::OpenNote),
                menu::Item::new(EDIT_COPY_LINK, tr("Copy link address")).icon(Icon::Copy),
            ]);
        }
        section(&mut items, vec![
            menu::Item::new(UNDO, tr("Undo")).icon(Icon::Undo).shortcut("Ctrl+Z"),
            menu::Item::new(REDO, tr("Redo")).icon(Icon::Redo).shortcut(crate::shortcuts::hint("redo")),
        ]);
        let has_selection = start != end;
        section(&mut items, vec![
            menu::Item::new(EDIT_CUT, tr("Cut")).shortcut("Ctrl+X").enabled(has_selection),
            menu::Item::new(EDIT_COPY, tr("Copy")).icon(Icon::Copy).shortcut("Ctrl+C").enabled(has_selection),
            menu::Item::new(EDIT_PASTE, tr("Paste")).shortcut("Ctrl+V"),
            menu::Item::new(EDIT_PASTE_PLAIN, tr("Paste as plain text")).shortcut("Ctrl+Shift+V"),
            menu::Item::new(EDIT_SELECT_ALL, tr("Select all")).icon(Icon::SelectAll).shortcut("Ctrl+A"),
        ]);
        if !selected.trim().is_empty() {
            section(&mut items, vec![
                menu::Item::new(EDIT_GOOGLE, tr("Search Google")).icon(Icon::Find),
                menu::Item::new(EDIT_ASSISTANT, tr("Ask ChatGPT…")).icon(Icon::Robot),
            ]);
        }
        section(&mut items, vec![
            menu::Item::new(INSERT_MEDIA, tr("Insert image or file…")).icon(Icon::Image),
            menu::Item::new(FIND, tr("Find in note")).icon(Icon::Find).shortcut(crate::shortcuts::hint("find")),
        ]);
        let mut anchor = client;
        ClientToScreen(source, &mut anchor);
        let colors = self.colors();
        let action = menu::show(
            hwnd,
            RECT { left: anchor.x, top: anchor.y, right: anchor.x, bottom: anchor.y },
            &items,
            menu::Style { background: colors.surface, selected: mix(colors.surface, colors.accent, 18), ink: colors.text, font: self.font.get() },
        );
        let open = |url: &str| {
            windows_sys::Win32::UI::Shell::ShellExecuteW(hwnd, windows_sys::w!("open"), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL);
        };
        match action {
            SPELL_SUGGEST..=267 => {
                if let (Some((_, range)), Some(word)) = (&misspelling, suggestions.get(action - SPELL_SUGGEST)) {
                    let from = editor::char_to_utf16(&text, range.start);
                    let to = editor::char_to_utf16(&text, range.end);
                    SendMessageW(source, EM_SETSEL, from, to as isize);
                    SendMessageW(source, EM_REPLACESEL, 1, wide(word).as_ptr() as isize);
                }
            }
            SPELL_ADD | SPELL_IGNORE => {
                if let Some((word, _)) = &misspelling {
                    if action == SPELL_ADD {
                        crate::spelling::add(&language, word);
                    } else {
                        crate::spelling::ignore(&language, word);
                    }
                    self.refresh_live(true);
                }
            }
            EDIT_CUT => { SendMessageW(source, WM_CUT, 0, 0); }
            EDIT_COPY => { SendMessageW(source, WM_COPY, 0, 0); }
            EDIT_PASTE => { SendMessageW(source, WM_PASTE, 0, 0); }
            EDIT_PASTE_PLAIN => { SendMessageW(source, EM_PASTESPECIAL, CF_UNICODETEXT as usize, 0); }
            EDIT_SELECT_ALL => { SendMessageW(source, EM_SETSEL, 0, -1); }
            EDIT_OPEN_LINK => {
                if let (Some(href), Ok(mut slot)) = (link, read_surface::CLICKED_LINK.lock()) {
                    *slot = Some(href);
                    PostMessageW(hwnd, read_surface::READER_LINK, 0, 0);
                }
            }
            EDIT_COPY_LINK | EDIT_COPY_CODE | EDIT_COPY_TEX | EDIT_COPY_TABLE => {
                let copied = match action {
                    EDIT_COPY_LINK => link,
                    EDIT_COPY_CODE => code,
                    EDIT_COPY_TEX => tex,
                    _ => table,
                };
                if let Some(copied) = copied {
                    crate::clipboard::write_text(hwnd, &copied);
                }
            }
            EDIT_GOOGLE => {
                let url = format!("https://www.google.com/search?q={}", editor::query_escape(selected.trim()));
                if url.len() > 8000 {
                    crate::notice::tell(hwnd, tr("This selection is too long for a search. Select a smaller excerpt."));
                } else {
                    open(&url);
                }
            }
            EDIT_ASSISTANT => {
                // As GTK: no assistant takes a prefilled prompt, so the excerpt
                // goes to the clipboard for the person to review and send.
                crate::clipboard::write_text(hwnd, &selected);
                open("https://chatgpt.com/");
                crate::notice::tell(hwnd, tr("Selected text copied. Paste it into ChatGPT, review it, then send."));
            }
            0 => {}
            command => { SendMessageW(hwnd, WM_COMMAND, command, 0); }
        }
    }

    /// The link under the pointer in the editor (Live, Source or Split):
    /// only the pointer's line is read and parsed.
    unsafe fn editor_link_at(&self, x: i32, y: i32) -> Option<String> {
        use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, EM_GETTEXTRANGE, TEXTRANGEW};
        let source = self.source.get();
        if source.is_null() || self.mode.get() == Mode::Read {
            return None;
        }
        let point = POINT { x, y };
        let at = SendMessageW(source, EM_CHARFROMPOS, 0, &point as *const POINT as isize) as i32;
        if at < 0 {
            return None;
        }
        // The pointer must be on the character, not past the line's end.
        let near = live::position(source, at);
        if (near.x - x).abs() > 24 * GetDpiForWindow(source).max(96) as i32 / 96 {
            return None;
        }
        const AROUND: i32 = 1024;
        let from = (at - AROUND).max(0);
        let mut buffer = vec![0u16; (AROUND * 2 + 1) as usize];
        let range = TEXTRANGEW {
            chrg: CHARRANGE { cpMin: from, cpMax: at + AROUND },
            lpstrText: windows::core::PWSTR(buffer.as_mut_ptr()),
        };
        let read = SendMessageW(source, EM_GETTEXTRANGE, 0, &range as *const _ as isize) as usize;
        let units = &buffer[..read.min(buffer.len())];
        let caret = (at - from) as usize;
        let start = units[..caret.min(units.len())].iter().rposition(|&unit| unit == 13 || unit == 10).map_or(0, |i| i + 1);
        let end = units[caret.min(units.len())..].iter().position(|&unit| unit == 13 || unit == 10).map_or(units.len(), |i| caret + i);
        let line = String::from_utf16_lossy(&units[start..end]);
        let column = String::from_utf16_lossy(&units[start..caret.min(end)]).chars().count();
        smd_document::link_at(&line, column as i32)
    }

    /// GTK's title for a pasted YouTube card, if the card is still there;
    /// the caret keeps its place.
    unsafe fn retitle_card(&self, card: &str, updated: String) {
        let text = self.source_text();
        let Some(at) = text.find(card) else { return };
        let start = text[..at].chars().count();
        let end = start + card.chars().count();
        let shift = |at: usize| if at >= end { at + updated.chars().count() - card.chars().count() } else { at.min(start) };
        let (from, to) = self.selection(&text);
        let select = (shift(from), shift(to));
        self.apply_edit(&text, Edit { start, end, text: updated, select });
        if self.mode.get() != Mode::Source {
            self.render();
        }
    }

    fn wiki_candidates(&self) -> Vec<(String, PathBuf)> {
        let session = self.session.borrow();
        let doc = self.document.borrow();
        let parent = doc.path().and_then(Path::parent).map(editor::ordinary_path);
        let workspace = session.workspace.as_deref().map(editor::ordinary_path);
        let root = workspace.as_deref().or(parent.as_deref());
        let nearby = match parent.as_deref() {
            Some(folder) if workspace.is_none() => crate::workspace::nearby_notes(folder),
            Some(folder) => std::fs::read_dir(folder).into_iter().flatten().take(500)
                .filter_map(Result::ok).filter_map(|entry| {
                    let path = entry.path();
                    (entry.file_type().ok()?.is_file() && crate::workspace::note_path(&path)).then_some(path)
                }).collect(),
            None => Vec::new(),
        };
        let tree = unsafe { sidebar::notes(self.tree.get()) };
        let mut paths: Vec<_> = nearby.into_iter().chain(tree)
            .chain(session.recent.iter().cloned()).map(|p| editor::ordinary_path(&p)).collect();
        paths.sort_unstable();
        paths.dedup();
        paths
            .into_iter()
            .filter_map(|path| {
                let relative = root
                    .and_then(|root| path.strip_prefix(root).ok())
                    .unwrap_or_else(|| Path::new(path.file_name().unwrap_or_default()));
                let title = relative.with_extension("").to_str()?.replace('\\', "/");
                if title.contains(['[', ']', '|', '#']) {
                    return None;
                }
                Some((title, path))
            })
            .collect()
    }

    unsafe fn follow_note(&self, parent: HWND, path: PathBuf, fragment: Option<&str>) {
        let destination = path.canonicalize().ok();
        self.open(parent, path);
        // An unsuccessful open leaves the old tab active.
        if destination.is_some() && self.document.borrow().path() == destination.as_deref() {
            if let Some(fragment) = fragment.filter(|s| !s.is_empty()) {
                self.reveal_heading(parent, fragment);
            }
        }
    }

    unsafe fn reveal_heading(&self, parent: HWND, fragment: &str) {
        if self.find_active.get() {
            self.close_find(parent);
        }
        if self.mode.get() != Mode::Read {
            let text = self.source_text();
            if let Some(byte) = crate::live_blocks::heading_for(&text, fragment) {
                let at = text[..byte].encode_utf16().count();
                let source = self.source.get();
                SetFocus(source);
                SendMessageW(source, EM_SETSEL, at, at as isize);
                SendMessageW(source, EM_SCROLLCARET, 0, 0);
            }
        }
        if matches!(self.mode.get(), Mode::Read | Mode::Split) {
            read_surface::reveal_heading(self.reader.get(), fragment);
        }
    }

    unsafe fn wikilink_command(&self, command: usize, text: &str, caret: usize) -> bool {
        let Some(link) = editor::wiki_at(text, caret) else {
            return false;
        };
        let parent = GetParent(self.source.get());
        if command == 13 && link.target.is_empty() && modifiers() != Modifiers::CtrlShift {
            if let Some(fragment) = link.fragment() {
                self.reveal_heading(parent, fragment);
                return true;
            }
        }
        let candidates = self.wiki_candidates();
        if command == 13 {
            let found = editor::wiki_index(&candidates, link.target).map(|i| &candidates[i]);
            if let Some((_, path)) = found {
                if modifiers() == Modifiers::CtrlShift {
                    // Shift previews the word content in the selected note.
                    match OpenNote::open(path) {
                        Ok(note) => {
                            let summary = note
                                .markdown()
                                .lines()
                                .filter(|line| !line.trim().is_empty())
                                .take(7)
                                .collect::<Vec<_>>()
                                .join("\r\n");
                            let summary: String = summary.chars().take(720).collect();
                            message(
                                parent,
                                &format!(
                                    "{}\r\n\r\n{summary}",
                                    path.file_name().unwrap_or_default().to_string_lossy()
                                ),
                                MB_OK,
                            );
                        }
                        Err(error) => {
                            message(parent, &format!("{error:#}"), MB_OK | MB_ICONERROR);
                        }
                    }
                } else {
                    self.follow_note(parent, path.clone(), link.fragment());
                }
                return true;
            }
            // Missing target: offer creation through the existing link picker.
        }

        let title = link.target.trim();
        let root = self
            .document
            .borrow()
            .path()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| self.session.borrow().workspace.clone());
        let create = if editor::valid_note_title(title) && root.is_some() {
            Some(format!("Create note “{title}”"))
        } else {
            None
        };
        if command == 13 && create.is_none() {
            // GTK explains instead of leaving Ctrl+Enter to do nothing.
            crate::notice::tell(parent, &crate::i18n::tr("Could not find the linked note in this workspace."));
            return true;
        }
        let mut labels: Vec<_> = candidates.iter().map(|(title, _)| title.as_str()).collect();
        if let Some(label) = create.as_deref() {
            labels.push(label);
        }
        let Some(selected) = picker::choose(parent, "Link to a note", title, &labels) else {
            return true;
        };
        let selected_title = if let Some((title, _)) = candidates.get(selected) {
            title
        } else {
            let Some(root) = root else {
                return true;
            };
            let path = root.join(format!("{title}.md"));
            match storage::create(&path, String::new(), None, false) {
                Ok(_) => self.refresh_workspace(parent),
                Err(error) => {
                    message(
                        parent,
                        &format!("Could not create the note. {error:#}"),
                        MB_OK | MB_ICONERROR,
                    );
                    return true;
                }
            }
            title
        };
        let (replacement, end) = if link.closed {
            (selected_title.to_owned(), link.range.end)
        } else {
            (
                format!("{selected_title}{}]]", link.suffix),
                link.range.end + link.suffix.chars().count(),
            )
        };
        let caret = link.range.start + replacement.chars().count();
        self.apply_edit(
            text,
            Edit {
                start: link.range.start,
                end,
                text: replacement,
                select: (caret, caret),
            },
        );
        true
    }

    /// The `/` insert menu, filtered by what is typed after the slash: arrows
    /// and Enter choose, Esc leaves the text as typed. Returns true when the
    /// choice was Link to note, so note suggestions follow at once.
    unsafe fn complete_slash(&self, next: &mut Option<MSG>) -> bool {
        use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, EM_GETTEXTRANGE, TEXTRANGEW};
        let Some(at) = self.slash_at.get() else { return false };
        let source = self.source.get();
        let (mut from, mut to) = (0i32, 0i32);
        SendMessageW(source, EM_GETSEL, &mut from as *mut i32 as usize, &mut to as *mut i32 as isize);
        if source.is_null() || GetFocus() != source || from != to || from <= at || from - at > 26 {
            self.slash_at.set(None);
            return false;
        }
        let mut buffer = [0u16; 32];
        let range = TEXTRANGEW {
            chrg: CHARRANGE { cpMin: at, cpMax: from },
            lpstrText: windows::core::PWSTR(buffer.as_mut_ptr()),
        };
        SendMessageW(source, EM_GETTEXTRANGE, 0, &range as *const _ as isize);
        let typed = String::from_utf16_lossy(&buffer[..(from - at) as usize]);
        let Some(query) = typed.strip_prefix('/').filter(|query| editor::slash_query_ok(query)) else {
            self.slash_at.set(None);
            return false;
        };
        let rows = editor::slash_matches(query);
        if rows.is_empty() {
            self.slash_at.set(None);
            return false;
        }
        let choice = self.caret_menu(rows.iter().map(|&index| editor::SLASH[index].0), Some(next));
        let Some(choice) = choice else {
            // Typing goes on filtering; Esc or a click elsewhere ends it.
            if next.is_none() {
                self.slash_at.set(None);
            }
            return false;
        };
        self.slash_at.set(None);
        let index = rows[choice];
        let text = self.source_text();
        let start = editor::utf16_to_char(&text, at as usize);
        let typed_chars = typed.chars().count();
        self.insert_choice(start + typed_chars, &typed, |_| {
            editor::slash_query_edit(start, typed_chars - 1, editor::SLASH[index].1)
        });
        editor::SLASH[index].1.starts_with("[[")
    }

    unsafe fn complete_wiki(&self, cache: &mut Option<Completion>, next: &mut Option<MSG>) {
        use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, EM_GETTEXTRANGE, TEXTRANGEW};
        let source = self.source.get();
        if source.is_null() || GetFocus() != source { return; }
        // Ordinary typing should not copy the entire document.
        let (mut from, mut to) = (0i32, 0i32);
        SendMessageW(source, EM_GETSEL, &mut from as *mut i32 as usize, &mut to as *mut i32 as isize);
        let mut buffer = [0u16; 513];
        let range = TEXTRANGEW {
            chrg: CHARRANGE { cpMin: (from - 512).max(0), cpMax: from },
            lpstrText: windows::core::PWSTR(buffer.as_mut_ptr()),
        };
        if from != to || from < 2 {
            *cache = None;
            return;
        }
        SendMessageW(source, EM_GETTEXTRANGE, 0, &range as *const _ as isize);
        let prefix = String::from_utf16_lossy(&buffer[..from.min(512) as usize]);
        if !prefix.rsplit_once("[[").is_some_and(|(_, tail)| !tail.contains(['[', ']', '|', '\r', '\n'])) {
            *cache = None;
            return;
        }
        let text = self.source_text();
        let caret = editor::utf16_to_char(&text, from as usize);
        let Some(link) = editor::wiki_at(&text, caret) else { return };
        let Some(query) = link.query(caret) else { return };
        let own = self.document.borrow().path().map(editor::ordinary_path);
        let state = cache.get_or_insert_with(|| {
            let notes = self.wiki_candidates();
            let names = editor::wiki_names(&notes, own.as_deref());
            Completion { notes, names, headings: None }
        });
        let mut create = None;
        let mut choices = if let Some((note, partial)) = query.split_once('#') {
            if !state.headings.as_ref().is_some_and(|(name, _)| name == note) {
                let path = editor::wiki_index(&state.notes, note).map(|i| &state.notes[i].1);
                let markdown = if note.is_empty() || path.is_some() && path == own.as_ref() {
                    text.clone()
                } else if let Some(path) = path {
                    self.inactive.borrow().iter()
                        .find(|doc| doc.path().map(editor::ordinary_path).as_ref() == Some(path))
                        .map(|doc| doc.text().to_owned())
                        .or_else(|| OpenNote::open(path).ok().map(|file| file.markdown().to_owned()))
                        .unwrap_or_default()
                } else { String::new() };
                let titles = smd_document::rich_presentation(&markdown).into_iter()
                    .filter(|block| block.heading_source.is_some())
                    .map(|block| block.runs.iter().map(|run| run.text.as_str()).collect::<String>())
                    .filter(|title| !title.contains(['[', ']', '|'])).collect();
                state.headings = Some((note.to_owned(), titles));
            }
            editor::wiki_matches(partial, &state.headings.as_ref().unwrap().1)
        } else {
            let mut rows = editor::wiki_matches(&query, &state.names);
            let title = query.trim();
            if editor::valid_note_title(title) && editor::wiki_index(&state.notes, title).is_none() {
                if let Some(folder) = own.as_deref().and_then(Path::parent) {
                    create = Some((rows.len(), folder.join(format!("{title}.md"))));
                    rows.push(format!("Create note “{title}”"));
                }
            }
            rows
        };
        // GTK's rows: the file's name with its extension, its folder after.
        let root = self.tree_root.borrow().clone();
        let details: Vec<(String, String)> = choices
            .iter()
            .map(|name| {
                let note = (!query.contains('#'))
                    .then(|| editor::wiki_index(&state.notes, name).map(|i| &state.notes[i].1))
                    .flatten();
                match note {
                    Some(path) => {
                        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let folder = path.parent().unwrap_or(Path::new(""));
                        let folder = root.as_deref().map(editor::ordinary_path).and_then(|root| folder.strip_prefix(root).ok().map(Path::to_owned)).unwrap_or_else(|| folder.to_owned());
                        (file, folder.display().to_string().replace('\\', "/"))
                    }
                    None => (name.clone(), String::new()),
                }
            })
            .collect();
        let Some(index) = self.caret_menu_detailed(&details, Some(next)) else { return };
        if self.source_text() != text || self.selection(&text) != (caret, caret) { return; }
        let mut choice = choices.swap_remove(index);
        if let Some((_, path)) = create.filter(|(i, _)| *i == index) {
            let parent = GetParent(source);
            if let Err(error) = storage::create(&path, String::new(), None, false) {
                message(parent, &format!("Could not create the note. {error:#}"), MB_OK | MB_ICONERROR);
                return;
            }
            self.refresh_workspace(parent);
            choice = query.trim().to_owned();
        } else if let Some((note, _)) = query.split_once('#') {
            choice = format!("{note}#{choice}");
        }
        self.insert_choice(caret, &query, |_| link.complete(&text, &choice));
        *cache = None;
    }

    unsafe fn caret_menu<'a>(&self, labels: impl Iterator<Item = &'a str>, typing: Option<&mut Option<MSG>>) -> Option<usize> {
        let details: Vec<(String, String)> = labels.map(|label| (label.to_owned(), String::new())).collect();
        self.caret_menu_detailed(&details, typing)
    }

    /// The caret menu with a muted note after each label (a note's folder).
    unsafe fn caret_menu_detailed(&self, rows: &[(String, String)], typing: Option<&mut Option<MSG>>) -> Option<usize> {
        let mut items: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, (label, note))| {
                let item = menu::Item::new(i + 1, label.clone());
                if note.is_empty() { item } else { item.shortcut(note.clone()) }
            })
            .collect();
        items.first_mut()?.highlighted = true;
        let source = self.source.get();
        let owner = GetParent(source);
        SendMessageW(source, EM_SCROLLCARET, 0, 0);
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let mut anchor = if GetGUIThreadInfo(0, &mut info) != 0 && info.hwndCaret == source {
            info.rcCaret
        } else {
            let mut at = 0u32;
            SendMessageW(source, EM_GETSEL, &mut at as *mut u32 as usize, 0);
            // RichEdit has no position for the end of the text: anchor to
            // the character just typed (the / or [) instead.
            let point = live::position(source, at.saturating_sub(1) as i32);
            RECT {
                left: point.x,
                right: point.x,
                top: point.y,
                bottom: point.y + 20 * GetDpiForWindow(source).max(96) as i32 / 96,
            }
        };
        MapWindowPoints(source, null_mut(), (&mut anchor as *mut RECT).cast(), 2);
        let colors = self.colors();
        let choice = menu::show_at(
            owner,
            anchor,
            &items,
            menu::Style {
                background: colors.surface,
                selected: mix(colors.surface, colors.accent, 18),
                ink: colors.text,
                font: ui_font(owner),
            },
            typing,
        );
        if GetForegroundWindow() == owner {
            SetFocus(source);
        }
        choice.checked_sub(1)
    }

    unsafe fn insert_choice(&self, at: usize, trigger: &str, edit: impl FnOnce(&str) -> Edit) {
        // The menu pumps messages. Recheck the trigger and selection before editing.
        let text = self.source_text();
        let len = trigger.chars().count();
        let before = text.chars().skip(at.saturating_sub(len)).take(len);
        if self.selection(&text) != (at, at) || !before.eq(trigger.chars()) {
            return;
        }
        use windows::Win32::UI::Controls::RichEdit::EM_STOPGROUPTYPING;
        SendMessageW(self.source.get(), EM_STOPGROUPTYPING, 0, 0);
        self.apply_edit(&text, edit(&text));
        SendMessageW(self.source.get(), EM_STOPGROUPTYPING, 0, 0);
        SendMessageW(self.source.get(), EM_SCROLLCARET, 0, 0);
    }

    unsafe fn edit_key(&self, event: &MSG, mods: Modifiers) -> bool {
        if event.hwnd != self.source.get() {
            return false;
        }
        let ctrl = matches!(mods, Modifiers::Ctrl | Modifiers::CtrlShift);
        let shift = matches!(mods, Modifiers::Shift | Modifiers::CtrlShift);
        if event.message == WM_CHAR && !matches!(mods, Modifiers::Plain | Modifiers::Shift) {
            return false;
        }
        if event.message == WM_KEYDOWN && event.wParam == 86 && ctrl {
            if shift {
                SendMessageW(event.hwnd, EM_PASTESPECIAL, CF_UNICODETEXT as usize, 0);
            } else {
                SendMessageW(event.hwnd, WM_PASTE, 0, 0);
            }
            return true;
        }
        if event.message == WM_KEYDOWN && ctrl {
            if let Some(format) = editor::format_key(event.wParam, shift) {
                let text = self.source_text();
                let (start, end) = self.selection(&text);
                self.apply_edit(&text, format.edit(&text, start, end));
                SendMessageW(event.hwnd, EM_SCROLLCARET, 0, 0);
                return true;
            }
        }
        // Handle Shift+Enter before RichEdit can turn it into a soft break.
        let shift_enter = mods == Modifiers::Shift;
        let action = match (event.message, event.wParam) {
            // Ctrl+Shift+Enter previews a wiki link.
            // Plain Enter too: RichEdit acts on the key itself, before the
            // character would reach us.
            (WM_KEYDOWN, 13) if ctrl || shift_enter || mods == Modifiers::Plain => 13,
            (WM_KEYDOWN, 32) if ctrl && !shift => event.wParam,
            (WM_KEYDOWN, 8 | 9) if matches!(mods, Modifiers::Plain | Modifiers::Shift) => event.wParam,
            (WM_CHAR, 13 | 47) => event.wParam,
            (WM_CHAR, key)
                if char::from_u32(key as u32)
                    .is_some_and(|ch| editing::pair(ch).is_some() || ")]}".contains(ch)) =>
            {
                key
            }
            _ => return false,
        };
        let text = self.source_text();
        let (start, end) = self.selection(&text);
        if event.message == WM_KEYDOWN && ctrl && matches!(action, 13 | 32) {
            if action == 32 || shift || (start == end && editor::wiki_at(&text, start).is_some()) {
                return start == end && self.wikilink_command(action, &text, start);
            }
            self.apply_edit(&text, editor::per_line(&text, start, end, editing::toggle_task));
            SendMessageW(event.hwnd, EM_SCROLLCARET, 0, 0);
            return true;
        }
        if event.message == WM_CHAR && action == 47 {
            if start != end || !text.chars().take(start).last().is_none_or(char::is_whitespace) {
                return false;
            }
            // Let RichEdit type the slash first so Esc leaves it in place;
            // the menu then opens (and filters) from `complete_slash`.
            let mut at = 0i32;
            SendMessageW(event.hwnd, EM_GETSEL, &mut at as *mut i32 as usize, 0);
            SendMessageW(event.hwnd, WM_CHAR, action, event.lParam);
            self.slash_at.set(Some(at));
            return true;
        }
        let edit = match (event.message, action) {
            (WM_KEYDOWN | WM_CHAR, 13) => editor::enter_edit(&text, start, end, shift),
            (WM_KEYDOWN, 8) => editor::backspace_edit(
                &text, start, end, self.session.borrow().preferences.auto_pair,
            ),
            (WM_KEYDOWN, 9) => editor::indent_edit(&text, start, end, shift),
            (WM_CHAR, key) if self.session.borrow().preferences.auto_pair => {
                char::from_u32(key as u32).and_then(|ch| editor::pair_edit(&text, start, end, ch))
            }
            _ => None,
        };
        if let Some(edit) = edit {
            // A refused indent (e.g. the first item) still consumes Tab.
            if action == 9 && text.chars().skip(edit.start).take(edit.end - edit.start).eq(edit.text.chars()) {
                return true;
            }
            self.apply_edit(&text, edit);
            return true;
        }
        false
    }

    unsafe fn style_editor(&self, mode: Mode) {
        let started = std::time::Instant::now();
        self.style_editor_now(mode);
        crate::perf_log::span("style_editor", started);
    }

    unsafe fn style_editor_now(&self, mode: Mode) {
        let source = self.source.get();
        if source.is_null() {
            return;
        }
        let anchor = visible_character(source);
        let format = CharFormat::source(
            self.colors().text,
            mode,
            self.session
                .borrow()
                .reading
                .sized(read_surface::logical_height(self.reader.get()))
                .normalized()
                .size,
        );
        if mode != Mode::Live {
            // Twips to pixels: 15 a pixel.
            SOURCE_PX.store((format.height / 15).max(1) as u32, std::sync::atomic::Ordering::Relaxed);
        }
        let populating = self.populating.replace(true);
        // A mode's look is not an edit: Ctrl+Z must never undo it.
        let document = self.text_document();
        if let Some(document) = &document {
            let _ = document.Undo(windows::Win32::UI::Controls::RichEdit::tomSuspend.0);
        }
        SendMessageW(
            source,
            EM_SETCHARFORMAT,
            SCF_ALL,
            (&format as *const CharFormat) as isize,
        );
        if let Some(document) = &document {
            let _ = document.Undo(windows::Win32::UI::Controls::RichEdit::tomResume.0);
        }
        self.populating.set(populating);
        restore_character(source, anchor);
    }

    /// What Live's styling depends on: the text, the colours and the text size.
    unsafe fn live_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.source_text().hash(&mut hasher);
        let colors = self.colors();
        (colors.text, colors.accent, colors.surface).hash(&mut hasher);
        self.session
            .borrow()
            .reading
            .sized(read_surface::logical_height(self.reader.get()))
            .normalized()
            .size
            .hash(&mut hasher);
        hasher.finish()
    }

    unsafe fn refresh_live(&self, reparse: bool) {
        if !matches!(self.mode.get(), Mode::Live | Mode::Source | Mode::Split) || self.populating.get() || !self.source_loaded.get() {
            return;
        }
        let source = self.source.get();
        let mut caret = 0u32;
        SendMessageW(source, EM_GETSEL, (&mut caret as *mut u32) as usize, 0);
        let top = visible_character(source).max(0) as i32;
        self.populating.set(true);
        // A rendered block the caret enters (or leaves) needs a new pass.
        let mut reinstall = reparse;
        if !reinstall {
            let scrolled = self.live.borrow().as_ref().is_none_or(|projection| projection.viewport_changed(top));
            reinstall = scrolled;
        }
        if !reinstall {
            let entered = self.live.borrow_mut().as_mut().is_some_and(|projection| projection.follow(source, caret as i32));
            reinstall = entered;
        }
        if reinstall {
            let text = self.source_text();
            // The new pass restyles what changed and returns what the last
            // one styled outside its band to plain, in one batch.
            let previous = self.live.take();
            let colors = self.colors();
            let palette = self.media_palette();
            let origin = self.media_origin();
            self.live_art
                .borrow_mut()
                .prepare(colors.text, &palette, origin.as_ref().map(|origin| origin.path.clone()));
            let art = self.live_art.borrow();
            let embeds = self.live_embeds.borrow();
            let install_started = std::time::Instant::now();
            let projection = live::Projection::install(
                source,
                &text,
                caret as i32,
                top,
                live::Ink {
                    text: colors.text,
                    accent: colors.accent,
                    canvas: colors.canvas,
                    outline: colors.outline,
                    surface: colors.surface,
                    leading: self.session.borrow().reading.leading,
                },
                self.session
                    .borrow()
                    .reading
                    .sized(read_surface::logical_height(self.reader.get()))
                    .normalized()
                    .size,
                (self.mode.get() != Mode::Live).then(|| {
                    // Markdown marks in Source and Split (as GTK): the text's ink, part way to the page.
                    let (ink, page) = (colors.text, colors.surface);
                    let mix = |shift: u32| {
                        let a = (ink >> shift) & 255;
                        let b = (page >> shift) & 255;
                        ((a * 55 + b * 45) / 100) << shift
                    };
                    mix(0) | mix(8) | mix(16)
                }),
                &|markdown| embeds.height(markdown),
                &|wanted| art.picture(wanted),
                previous.as_ref(),
            );
            crate::perf_log::span("projection", install_started);
            if projection.is_none() {
                if let Some(previous) = previous.as_ref() {
                    previous.clear(source, colors.text);
                }
            }
            drop(embeds);
            drop(art);
            if let Some(projection) = projection.as_ref() {
                let missing = projection.missing();
                if !missing.is_empty() {
                    self.live_art
                        .borrow_mut()
                        .request(missing, GetParent(source), origin, palette);
                }
            }
            self.live.replace(projection);
            self.sync_embeds();
        }
        self.populating.set(false);
        if reinstall {
            // Placing the blocks can paint the editor at once, while Live's
            // own marks (bullets, rules, inline pictures) are not drawn;
            // paint it again now that they can be.
            InvalidateRect(source, null(), 0);
        }
    }

    /// Lay Live's rendered blocks (Read surfaces) over the room the editor
    /// keeps for them; none outside Live.
    unsafe fn sync_embeds(&self) {
        let source = self.source.get();
        let live = self.live.borrow();
        let blocks: Vec<&live::Shown> = match live.as_ref() {
            Some(projection) if self.mode.get() == Mode::Live => projection.rendered().collect(),
            _ => Vec::new(),
        };
        let session = self.session.borrow();
        let (reading, reduce_motion) = (session.reading, session.preferences.reduce_motion);
        drop(session);
        let placing = self.placing.replace(true);
        let mut embeds = self.live_embeds.borrow_mut();
        embeds.sync(source, &blocks, self.reader_colors(), reading, reduce_motion, &|markdown, positions| {
            self.embed_preview(markdown, positions)
        });
        embeds.place(source, &blocks);
        self.placing.set(placing);
    }

    fn embed_preview(&self, markdown: &str, positions: &crate::projection::StepPositions) -> reader::Preview {
        reader::Preview {
            source: reader::Source::Edited(markdown.to_owned()),
            text: self.colors().text,
            origin: self.media_origin(),
            palette: self.media_palette(),
            step_positions: positions.clone(),
            cells: Arc::new(HashMap::new()),
        }
    }

    /// Follow the editor's scrolling and edits with the rendered blocks.
    unsafe fn place_embeds(&self) {
        if self.placing.get() || self.populating.get() || self.mode.get() != Mode::Live {
            return;
        }
        let (Ok(live), Ok(mut embeds)) = (self.live.try_borrow(), self.live_embeds.try_borrow_mut()) else {
            return;
        };
        let Some(projection) = live.as_ref() else { return };
        if embeds.is_empty() {
            return;
        }
        self.placing.set(true);
        let blocks: Vec<&live::Shown> = projection.rendered().collect();
        embeds.place(self.source.get(), &blocks);
        self.placing.set(false);
    }

    unsafe fn clear_embeds(&self) {
        self.live_embeds.borrow_mut().clear();
    }

    /// Read laid out a rendered block: give its line that height.
    unsafe fn embed_height(&self, hwnd: HWND, height: i32) {
        if height <= 0 {
            return;
        }
        self.live_embeds.borrow_mut().reported(hwnd, height);
        let Some((first, ..)) = self.live_embeds.borrow().get(hwnd).and_then(|embed| embed.block) else {
            return;
        };
        let source = self.source.get();
        let populating = self.populating.replace(true);
        if let Some(block) = self.live.borrow_mut().as_mut().and_then(|projection| projection.shown_mut(first)) {
            if block.height != height && !block.revealed {
                block.height = height;
                live::reserve(source, block);
            }
        }
        self.populating.set(populating);
        self.place_embeds();
    }

    /// A click on a rendered block brings its Markdown back, caret first.
    /// A table's hover tool: Edit shows its source (Live); Copy offers GTK's
    /// Copy as Markdown and Copy as image.
    unsafe fn table_tool(&self, owner: HWND, surface: HWND, packed: isize) {
        let (slot, tool) = ((packed >> 2) as usize, packed & 3);
        if tool == read_surface::TABLE_EDIT {
            self.embed_click(surface);
            return;
        }
        let Some(anchor) = read_surface::tool_rect(surface, slot, tool) else {
            return;
        };
        let colors = self.colors();
        let items = [
            menu::Item::new(TABLE_COPY_MARKDOWN, crate::i18n::tr("Copy as Markdown")).icon(Icon::Table),
            menu::Item::new(TABLE_COPY_IMAGE, crate::i18n::tr("Copy as image")).icon(Icon::Image),
        ];
        let action = menu::show(
            owner,
            anchor,
            &items,
            menu::Style { background: colors.surface, selected: mix(colors.surface, colors.accent, 18), ink: colors.text, font: self.font.get() },
        );
        let copied = match action {
            TABLE_COPY_MARKDOWN => read_surface::table_markdown(surface, slot)
                .is_some_and(|text| crate::clipboard::write_text(owner, &text)),
            TABLE_COPY_IMAGE => {
                read_surface::hide_tools(surface, true);
                let png = read_surface::table_rect(surface, slot).and_then(|rect| capture_region(surface, rect));
                read_surface::hide_tools(surface, false);
                png.is_some_and(|png| crate::clipboard::write_image(owner, &png, None))
            }
            _ => false,
        };
        if copied && surface == self.reader.get() {
            read_surface::toast(surface, "Copied");
        }
    }

    unsafe fn embed_click(&self, hwnd: HWND) {
        let Some((first, ..)) = self.live_embeds.borrow().get(hwnd).and_then(|embed| embed.block) else {
            return;
        };
        let source = self.source.get();
        SetFocus(source);
        SendMessageW(source, EM_SETSEL, first as usize, first as isize);
        self.refresh_live(false);
        SendMessageW(source, EM_SCROLLCARET, 0, 0);
    }

    /// A step deck's buttons inside a rendered block.
    unsafe fn embed_step(&self, parent: HWND, hwnd: HWND, packed: isize) {
        let (local, action) = ((packed / 4) as usize, packed % 4 - 1);
        let Some((markdown, note_byte, dedent)) = self
            .live_embeds
            .borrow()
            .get(hwnd)
            .and_then(|embed| embed.block.map(|(_, byte, dedent)| (embed.markdown.clone(), byte, dedent)))
        else {
            return;
        };
        if action == 0 {
            if dedent == 0 {
                self.step_action(parent, note_byte + local, 0);
            }
            return;
        }
        let Some(deck) = crate::projection::deck_at(&markdown, local) else {
            return;
        };
        let mut embeds = self.live_embeds.borrow_mut();
        let Some(embed) = embeds.get_mut(hwnd) else { return };
        let current = embed.positions.get(&local).copied().unwrap_or(0);
        let next = (current as isize + action).clamp(0, deck.steps.len() as isize - 1) as usize;
        embed.positions.insert(local, next);
        if dedent == 0 {
            self.document.borrow_mut().step_positions.insert(note_byte + local, next);
        }
        embeds.refresh(hwnd, &|markdown, positions| self.embed_preview(markdown, positions));
    }

    /// A picture or diagram inside a rendered block, opened full screen.
    unsafe fn embed_media(&self, parent: HWND, hwnd: HWND, index: usize) {
        let deck = self
            .live_embeds
            .borrow()
            .get(hwnd)
            .and_then(|embed| crate::projection::media_deck(&embed.markdown, &embed.positions));
        if let Some(deck) = deck {
            let colors = self.colors();
            presenter::open_at(
                parent,
                deck,
                self.media_origin(),
                self.media_palette(),
                [colors.canvas, colors.text, colors.accent],
                index,
                true,
                false,
            );
        }
    }

    /// Live's clicks on the editor: a task box ticks, Ctrl+click follows a
    /// link. True when the click was taken.
    unsafe fn live_click(&self, edit: HWND, x: i32, y: i32, control: bool) -> bool {
        if self.mode.get() != Mode::Live {
            return false;
        }
        let character = live::character_at(edit, x, y);
        if character < 0 {
            return false;
        }
        if control {
            let text = self.source_text();
            let chars = crate::live_blocks::characters_before(&text, character as usize) as i32;
            let Some(target) = smd_document::link_at(&text, chars) else {
                return false;
            };
            if let Some(fragment) = target.strip_prefix('#') {
                if let Some(byte) = crate::live_blocks::heading_for(&text, fragment) {
                    let at = text[..byte].encode_utf16().count();
                    SendMessageW(edit, EM_SETSEL, at, at as isize);
                    SendMessageW(edit, EM_SCROLLCARET, 0, 0);
                }
            } else {
                if let Ok(mut slot) = read_surface::CLICKED_LINK.lock() {
                    *slot = Some(target);
                }
                PostMessageW(GetParent(edit), read_surface::READER_LINK, 0, 0);
            }
            return true;
        }
        let found = self.live.borrow().as_ref().and_then(|projection| projection.box_at(character));
        let Some((range, checked)) = found else {
            return false;
        };
        // Only a click on the drawn box itself, not the text after it.
        let start = live::position(edit, range.start);
        let end = live::position(edit, range.end);
        if end.y == start.y && (x < start.x || x > end.x) {
            return false;
        }
        let (mut from, mut to) = (0u32, 0u32);
        SendMessageW(edit, EM_GETSEL, (&mut from as *mut u32) as usize, (&mut to as *mut u32) as isize);
        let mark = wide(crate::live_blocks::toggled(checked));
        SendMessageW(edit, EM_SETSEL, (range.start + 1) as usize, (range.start + 2) as isize);
        SendMessageW(edit, EM_REPLACESEL, 1, mark.as_ptr() as isize);
        SendMessageW(edit, EM_SETSEL, from as usize, to as isize);
        true
    }

    unsafe fn show_mode(&self, parent: HWND, mode: Mode) {
        let started = std::time::Instant::now();
        self.show_mode_now(parent, mode);
        crate::perf_log::span(&format!("show_mode {}", mode as u8), started);
    }

    unsafe fn show_mode_now(&self, parent: HWND, mode: Mode) {
        let mode = if mode != Mode::Read && !self.load_editor() {
            Mode::Read
        } else {
            mode
        };
        let previous = self.mode.replace(mode);
        if mode == Mode::Source {
            self.positions.replace(crate::source_position::Positions::new(&self.source_text()));
        }
        if mode == Mode::Source || previous == Mode::Source {
            self.refresh_tabs(parent);
        }
        if previous != mode && !self.session.borrow().preferences.reduce_motion {
            self.mode_pop.set(Some(std::time::Instant::now()));
            SetTimer(parent, MODE_TIMER, 8, None);
        }
        // Live → Read keeps Live's styling in the hidden editor, so going back
        // to Live with the same text and look needs no new pass (as GTK).
        let parked = self.live_parked.take();
        let park = previous == Mode::Live && mode == Mode::Read && self.live.borrow().is_some();
        let resume = mode == Mode::Live && parked.is_some() && parked == Some(self.live_key());
        if park {
            self.live_parked.set(Some(self.live_key()));
        } else if parked.is_some() && !resume {
            // Leaving the parked Live for another mode, or the note changed:
            // finish leaving Live now.
            let populating = self.populating.replace(true);
            if let Some(projection) = self.live.take() {
                projection.clear(self.source.get(), self.colors().text);
            }
            self.clear_embeds();
            self.populating.set(populating);
            self.style_editor(mode);
        }
        // Live and Source both colour the editor; switching between them
        // restyles from scratch.
        if matches!(previous, Mode::Live | Mode::Source | Mode::Split) && mode != previous && !park {
            let populating = self.populating.replace(true);
            if let Some(projection) = self.live.take() {
                projection.clear(self.source.get(), self.colors().text);
            }
            self.clear_embeds();
            self.populating.set(populating);
            KillTimer(parent, LIVE_TIMER);
            KillTimer(parent, LIVE_SCROLL_TIMER);
        }
        if !park && parked.is_none() && (previous == Mode::Live) != (mode == Mode::Live) {
            self.style_editor(mode);
        }
        // Quotes hang differently in Live (their `>` hidden) and Source.
        if mode != Mode::Read && (previous == Mode::Live) != (mode == Mode::Live) && !resume {
            self.hang_paragraphs(None);
        }
        // Live clears its own hidden markers before Source restores folds.
        self.show_folds(previous);
        if matches!(mode, Mode::Read | Mode::Split) {
            self.render();
        }
        self.highlight_reader();
        self.layout(parent);
        if resume {
            self.refresh_live(false);
        } else if matches!(mode, Mode::Live | Mode::Source | Mode::Split) {
            self.live_needs_parse.set(true);
            SetTimer(parent, LIVE_TIMER, 75, None);
        }
        for &button in self.buttons.borrow().iter() {
            InvalidateRect(button, null(), 1);
        }
        SetFocus(if mode == Mode::Read {
            self.reader.get()
        } else {
            self.source.get()
        });
    }

    /// Where the note's pictures resolve: beside it (or inside it), or for
    /// an Untitled note in the new-note folder, where its pasted or dropped
    /// pictures wait for its first save.
    fn media_origin(&self) -> Option<media::Source> {
        match self.document.borrow().file.as_ref() {
            Some(file) => Some(media::Source {
                path: file.path.clone(),
                note: file.note.clone(),
            }),
            None => crate::session::new_note_folder().and_then(|folder| media::holding_source(&folder)),
        }
    }

    fn media_palette(&self) -> smd_document::mermaid::Palette {
        let colors = self.colors();
        crate::media::MUTED.store(from_rgb(colors.muted), std::sync::atomic::Ordering::Relaxed);
        let reading = self.session.borrow().reading.sized(unsafe { read_surface::logical_height(self.reader.get()) }).normalized().size;
        crate::media::READING.store(reading, std::sync::atomic::Ordering::Relaxed);
        let css = |value| seed::hex(from_rgb(value));
        smd_document::mermaid::Palette {
            background: css(colors.canvas),
            foreground: css(colors.text),
            surface: css(colors.surface),
            alternate: css(colors.surface),
            accent: css(colors.accent),
        }
    }

    fn reader_colors(&self) -> read_surface::Colors {
        let colors = self.colors();
        read_surface::Colors {
            background: colors.canvas,
            text: colors.text,
            surface: colors.surface,
            accent: colors.accent,
            outline: colors.outline,
            muted: colors.muted,
            on_accent: colors.on_accent,
            callout_surface: colors.canvas,
            card_surface: colors.surface_low,
            tag_colors: colors.tag_colors.unwrap_or((colors.secondary, colors.on_secondary)),
            backdrop: colors.backdrop,
        }
    }

    /// Run a Python cell, or stop it when it is already running.
    unsafe fn run_cell(&self, hwnd: HWND, index: usize) {
        let Some(code) = read_surface::cell_code(self.reader.get(), index) else {
            return;
        };
        let key = crate::python::cell_key(&code);
        if let Some(stop) = self.cell_runs.borrow().get(&key) {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.cell_runs.borrow_mut().insert(key, stop.clone());
        self.cells.borrow_mut().insert(
            key,
            crate::python::CellView {
                text: "Running… (click Run again to stop)".into(),
                figures: Vec::new(),
            },
        );
        self.render();
        let folder = self
            .document
            .borrow()
            .path()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let window = hwnd as usize;
        std::thread::spawn(move || {
            let result = match crate::python::chosen() {
                Some(python) => crate::python::run_cell(&python, &code, folder.as_deref(), &stop),
                None => Err("Python isn't set up yet. Set it up in Settings › Python.".into()),
            };
            let done = Box::into_raw(Box::new((key, crate::python::view(result))));
            if PostMessageW(window as HWND, CELL_DONE, 0, done as isize) == 0 {
                drop(Box::from_raw(done));
            }
        });
    }

    unsafe fn render(&self) {
        let document = self.document.borrow();
        let note = document.path().map(Path::to_path_buf);
        if *self.cells_note.borrow() != note {
            self.cells.borrow_mut().clear();
            self.cells_note.replace(note);
        }
        let source = if document.dirty {
            reader::Source::Edited(self.source_text())
        } else if let Some(file) = &document.file {
            reader::Source::Note(file.note.clone())
        } else {
            reader::Source::Edited(document.text().to_owned())
        };
        read_surface::request(
            self.reader.get(),
            reader::Preview {
                source,
                text: self.colors().text,
                origin: self.media_origin(),
                palette: self.media_palette(),
                step_positions: document.step_positions.clone(),
                cells: Arc::new(self.cells.borrow().clone()),
            },
            document.reader_anchor,
        );
    }

    unsafe fn highlight_reader(&self) {
        let position = if self.mode.get() == Mode::Split
            && !self.populating.get()
            && self.session.borrow().preferences.split_sync
        {
            let mut start = 0u32;
            SendMessageW(
                self.source.get(),
                EM_GETSEL,
                (&mut start as *mut u32) as usize,
                0,
            );
            Some(start as usize)
        } else {
            None
        };
        read_surface::highlight(self.reader.get(), position);
    }

    fn split_syncs(&self) -> bool {
        self.mode.get() == Mode::Split && !self.populating.get() && self.session.borrow().preferences.split_sync
    }

    /// Split: line the other pane up with the leading one, as GTK's.
    unsafe fn split_follow(&self, from_reader: bool) {
        if !self.split_syncs() || self.split_busy.get() {
            return;
        }
        let (source, reader) = (self.source.get(), self.reader.get());
        let Some((scroll, reader_max, top_block, anchors)) = read_surface::split_view(reader) else {
            return;
        };
        if anchors.is_empty() {
            return;
        }
        let mut client = RECT::default();
        GetClientRect(source, &mut client);
        // The source's scroll position in pixels, and whether its last line shows.
        let mut at = POINT::default();
        SendMessageW(source, EM_GETSCROLLPOS_SYNC, 0, (&mut at as *mut POINT) as isize);
        let bottom_char = live::character_at(source, client.left + 1, client.bottom - 1);
        let last_shown = SendMessageW(source, EM_EXLINEFROMCHAR, 0, bottom_char as isize)
            >= SendMessageW(source, EM_GETLINECOUNT, 0, 0) - 1;
        let source_y = |offset: usize| f64::from(live::position(source, offset as i32).y);
        let reader_y = |block: usize| read_surface::block_top(reader, block).map_or(0.0, f64::from);
        self.split_busy.set(true);
        if from_reader {
            let (before, after) = crate::split_sync::around(&anchors, top_block, true);
            // (reader y, the source's y from its client top)
            let points: Vec<(f64, f64)> =
                [before, after].into_iter().flatten().map(|index| (reader_y(anchors[index].1), source_y(anchors[index].0))).collect();
            let top = f64::from(scroll);
            if top <= 0.5 {
                SendMessageW(source, WM_VSCROLL, SB_TOP as usize, 0);
            } else if top >= f64::from(reader_max) - 0.5 {
                SendMessageW(source, WM_VSCROLL, SB_BOTTOM as usize, 0);
            } else if !points.is_empty() {
                let shift = smd_document::editing::interpolate(&points, top).round() as i32;
                if shift != 0 {
                    let mut to = POINT { x: at.x, y: (at.y + shift).max(0) };
                    SendMessageW(source, EM_SETSCROLLPOS_BAR, 0, (&mut to as *mut POINT) as isize);
                }
            }
            let mut now = POINT::default();
            SendMessageW(source, EM_GETSCROLLPOS_SYNC, 0, (&mut now as *mut POINT) as isize);
            self.split_source_y.set(now.y);
            InvalidateRect(source, null(), 0);
        } else {
            let top_char = live::character_at(source, client.left + 1, client.top).max(0) as usize;
            let (before, after) = crate::split_sync::around(&anchors, top_char, false);
            // (the source's y from its client top, reader y)
            let points: Vec<(f64, f64)> =
                [before, after].into_iter().flatten().map(|index| (source_y(anchors[index].0), reader_y(anchors[index].1))).collect();
            let at_start = at.y <= 0;
            let at_end = !at_start && last_shown;
            let y = crate::split_sync::target(&points, 0.0, at_start, at_end, f64::from(reader_max));
            read_surface::scroll_to(reader, y as f32);
            self.split_source_y.set(at.y);
        }
        self.split_busy.set(false);
    }

    /// Split: a click in the reader puts the source caret at that block.
    unsafe fn split_click(&self, block: usize) {
        if self.mode.get() != Mode::Split {
            return;
        }
        let source = self.source.get();
        let Some((.., anchors)) = read_surface::split_view(self.reader.get()) else { return };
        let Some(offset) = crate::split_sync::source_of(&anchors, block) else { return };
        // Keep the panes where they are: the caret lands on screen already
        // when they are in step, else the source scrolls to it.
        self.split_reader_leads.set(true);
        SendMessageW(source, EM_SETSEL, offset, offset as isize);
        SendMessageW(source, EM_SCROLLCARET, 0, 0);
        SetFocus(source);
        self.highlight_reader();
    }

    unsafe fn toggle_fullscreen(&self, hwnd: HWND) {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if let Some(placement) = self.fullscreen.take() {
            SetWindowLongW(hwnd, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW) as i32);
            SetWindowPlacement(hwnd, &placement);
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        } else {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut placement) == 0
                || GetMonitorInfoW(
                    MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                ) == 0
            {
                return;
            }
            self.fullscreen.set(Some(placement));
            SetWindowLongW(hwnd, GWL_STYLE, (style & !WS_OVERLAPPEDWINDOW) as i32);
            let rect = monitor.rcMonitor;
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.apply_theme(hwnd);
        self.show_mode(hwnd, self.mode.get());
        if self.fullscreen.get().is_some() {
            // Show the way out for a moment, then get out of the way.
            self.show_study(hwnd, true);
            SetTimer(hwnd, STUDY_TIMER, 2200, None);
        } else {
            KillTimer(hwnd, STUDY_TIMER);
            KillTimer(hwnd, STUDY_SLIDE_TIMER);
            self.study_slide.set(None);
            self.study_shown.set(false);
            ShowWindow(self.study.get(), SW_HIDE);
        }
    }

    unsafe fn hover(&self, hwnd: HWND, id: usize) {
        let previous = self.hovered.replace(id);
        if previous != id {
            for button in [previous, id] {
                if button != 0 {
                    InvalidateRect(GetDlgItem(hwnd, button as i32), null(), 0);
                }
            }
        }
    }

    unsafe fn over_study(&self) -> bool {
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let mut rect = RECT::default();
        GetWindowRect(self.study.get(), &mut rect);
        rect.bottom += self.scale(self.study.get(), 24);
        IsWindowVisible(self.study.get()) != 0 && PtInRect(&rect, point) != 0
    }

    /// In fullscreen the pointer at the top edge brings the study bar; it
    /// leaves 2.2 s after the pointer does, as GTK's.
    unsafe fn study_pointer(&self, hwnd: HWND) {
        if self.fullscreen.get().is_none() {
            return;
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        ScreenToClient(hwnd, &mut point);
        if !self.study_shown.get() {
            if point.y <= self.scale(hwnd, 3) {
                KillTimer(hwnd, STUDY_TIMER);
                self.show_study(hwnd, true);
            }
        } else if self.over_study() {
            KillTimer(hwnd, STUDY_TIMER);
        } else {
            SetTimer(hwnd, STUDY_TIMER, 2200, None);
        }
    }

    unsafe fn show_study(&self, hwnd: HWND, show: bool) {
        if self.study_shown.get() == show && self.study_slide.get().is_none() {
            return;
        }
        self.study_shown.set(show);
        let study = self.study.get();
        if show {
            InvalidateRect(study, null(), 0);
        }
        if self.session.borrow().preferences.reduce_motion {
            self.study_slide.set(None);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            SetWindowPos(
                study,
                HWND_TOP,
                0,
                0,
                client.right,
                self.scale(hwnd, 56),
                SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW },
            );
            return;
        }
        self.study_slide
            .set(Some((std::time::Instant::now(), show)));
        SetTimer(hwnd, STUDY_SLIDE_TIMER, 8, None);
        self.slide_study(hwnd);
    }

    /// Expressive motion's spring, else standard motion, from the one shared
    /// table (`smd_document::motion`), as GTK and the Mac move. `spring`
    /// false always eases (no overshoot), for things leaving.
    fn motion(&self, start: std::time::Instant, spring: bool) -> f32 {
        smd_document::motion::progress(start.elapsed().as_secs_f64(), spring && self.expressive()) as f32
    }

    fn landed(&self, start: std::time::Instant, spring: bool) -> bool {
        smd_document::motion::settled(start.elapsed().as_secs_f64(), spring && self.expressive())
    }

    fn expressive(&self) -> bool {
        let prefs = self.session.borrow().preferences;
        let on = prefs.expressive_motion && !prefs.reduce_motion;
        // Dialogs (the quick switcher) read it from here.
        crate::picker::FADE.store(on, std::sync::atomic::Ordering::Relaxed);
        on
    }

    /// How far the mode pill has grown, 0..1 (past 1 briefly with
    /// expressive motion), or 1 when still.
    fn mode_scale(&self) -> f32 {
        let Some(start) = self.mode_pop.get() else { return 1.0 };
        self.motion(start, true)
    }

    unsafe fn slide_sidebar(&self, hwnd: HWND) {
        if self.sidebar_open.get() && !self.session.borrow().preferences.reduce_motion {
            self.sidebar_slide.set(Some(std::time::Instant::now()));
            SetTimer(hwnd, SIDEBAR_TIMER, 8, None);
        }
    }

    /// Only the tree moves while it slides; the note settles at once.
    unsafe fn sidebar_frame(&self, hwnd: HWND) {
        let Some(start) = self.sidebar_slide.get() else {
            KillTimer(hwnd, SIDEBAR_TIMER);
            return;
        };
        let done = self.landed(start, true);
        if done {
            KillTimer(hwnd, SIDEBAR_TIMER);
            self.sidebar_slide.set(None);
        }
        let mut rect = RECT::default();
        GetWindowRect(self.tree.get(), &mut rect);
        let mut origin = POINT { x: rect.left, y: rect.top };
        ScreenToClient(hwnd, &mut origin);
        let sidebar = self.scale(hwnd, SIDEBAR_WIDTH);
        let margin = self.scale(hwnd, SIDEBAR_PADDING);
        let eased = self.motion(start, true);
        let x = margin + if done { 0 } else { ((eased - 1.0) * sidebar as f32).round() as i32 };
        // Fresh paint each frame: copied bits left a stale strip behind.
        SetWindowPos(self.tree.get(), null_mut(), x, origin.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
        if done {
            // The drawer's panel and line are the window's own paint.
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }

    /// One frame of the find card's drop: its controls and painted card
    /// move together, to the place layout gave them when it lands.
    unsafe fn find_frame(&self, parent: HWND) {
        let Some((start, applied)) = self.find_reveal.get() else {
            KillTimer(parent, FIND_TIMER);
            return;
        };
        let done = self.landed(start, true) || !self.find_active.get();
        let drop = self.scale(parent, FIND_DROP);
        let offset = if done { 0 } else { ((self.motion(start, true) - 1.0) * drop as f32).round() as i32 };
        let delta = offset - applied;
        if delta != 0 {
            let ids = FIND_ACTIONS.iter().chain(REPLACE_ACTIONS).map(|&(id, _)| id).chain([FIND_ENTRY, REPLACE_ENTRY]);
            for id in ids {
                let control = GetDlgItem(parent, id as i32);
                let mut rect = RECT::default();
                GetWindowRect(control, &mut rect);
                let mut origin = POINT { x: rect.left, y: rect.top };
                ScreenToClient(parent, &mut origin);
                SetWindowPos(control, null_mut(), origin.x, origin.y + delta, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let [band, mut card, mut field, mut replace] = self.find_rects.get();
            for rect in [&mut card, &mut field, &mut replace] {
                if rect.bottom > rect.top {
                    rect.top += delta;
                    rect.bottom += delta;
                }
            }
            self.find_rects.set([band, card, field, replace]);
            InvalidateRect(parent, &band, 0);
        }
        if done {
            KillTimer(parent, FIND_TIMER);
            self.find_reveal.set(None);
        } else {
            self.find_reveal.set(Some((start, offset)));
        }
    }

    unsafe fn pop_mode(&self, hwnd: HWND) {
        let done = self
            .mode_pop
            .get()
            .is_none_or(|start| self.landed(start, true));
        if done {
            KillTimer(hwnd, MODE_TIMER);
            self.mode_pop.set(None);
        }
        for (&(id, _), &button) in TOOLBAR.iter().zip(self.buttons.borrow().iter()) {
            if matches!(id, LIVE | SOURCE | READ | SPLIT) {
                InvalidateRect(button, null(), 0);
            }
        }
    }

    unsafe fn slide_study(&self, hwnd: HWND) {
        let Some((start, show)) = self.study_slide.get() else {
            KillTimer(hwnd, STUDY_SLIDE_TIMER);
            return;
        };
        // Springs in, eases out (a spring would dip it back in view).
        let eased = self.motion(start, show);
        let progress = if show { eased } else { 1.0 - eased };
        let height = self.scale(hwnd, 56);
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let y = ((progress - 1.0) * height as f32).round() as i32;
        SetWindowPos(
            self.study.get(),
            HWND_TOP,
            0,
            y,
            client.right,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if self.landed(start, show) {
            KillTimer(hwnd, STUDY_SLIDE_TIMER);
            self.study_slide.set(None);
            if !show {
                ShowWindow(self.study.get(), SW_HIDE);
            }
        }
    }

    unsafe fn study_buttons(&self, study: HWND) -> Vec<(usize, RECT)> {
        let mut client = RECT::default();
        GetClientRect(study, &mut client);
        let size = self.scale(study, 40);
        let top = (client.bottom - size) / 2;
        let mut right = client.right - self.scale(study, 12);
        STUDY_BUTTONS
            .iter()
            .map(|&(id, _)| {
                let rect = RECT {
                    left: right - size,
                    top,
                    right,
                    bottom: top + size,
                };
                right -= size + self.scale(study, 6);
                (id, rect)
            })
            .collect()
    }

    unsafe fn change_zoom(&self, command: usize) {
        let current = self.zoom.get() as f64;
        let next = match command {
            ZOOM_IN => (current * 1.1).round() as usize,
            ZOOM_OUT => (current / 1.1).round() as usize,
            _ => 100,
        };
        self.set_zoom(next);
    }

    unsafe fn set_zoom(&self, next: usize) {
        let next = next.clamp(40, 300);
        if self.zoom.replace(next) != next {
            self.session.borrow_mut().zoom = Some(next);
            self.apply_zoom();
            let parent = GetParent(self.reader.get());
            // The text's insets are kept in step with the zoom (see layout).
            self.layout(parent);
            for id in [ZOOM_RESET, ZOOM_SLIDER] {
                InvalidateRect(GetDlgItem(parent, id as i32), null(), 0);
            }
        }
    }

    unsafe fn apply_zoom(&self) {
        let source = self.source.get();
        if !source.is_null() {
            let anchor = visible_character(source);
            SendMessageW(source, EM_SETZOOM, self.zoom.get(), 100);
            restore_character(source, anchor);
            // Live's rendered blocks are drawn at the editor's zoom too.
            if let Ok(mut embeds) = self.live_embeds.try_borrow_mut() {
                embeds.set_zoom(self.zoom.get());
            }
            // The overlay (pictures, formulas, boxes) is drawn over the text,
            // so the whole editor repaints, not only what Rich Edit moved.
            InvalidateRect(source, null(), 1);
            // Live's pictures follow the zoom as Read's do.
            let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(source).max(96) as f32;
            if crate::media::want_density(self.zoom.get() as f32 / 100.0 * dpi / 96.0) {
                let (palette, origin) = (self.media_palette(), self.media_origin());
                self.live_art.borrow_mut().sharpen(GetParent(source), origin, palette);
            }
        }
        read_surface::zoom(
            self.reader.get(),
            self.zoom.get(),
            self.session.borrow().center_lock.unwrap_or(true),
        );
    }

    unsafe fn view_media(&self, hwnd: HWND, index: usize) {
        let text = self.source_text();
        let deck = crate::projection::media_deck(&text, &self.document.borrow().step_positions);
        if let Some(deck) = deck {
            let colors = self.colors();
            let edit = presenter::open_at(
                hwnd,
                deck,
                self.media_origin(),
                self.media_palette(),
                [colors.canvas, colors.text, colors.accent],
                index,
                true,
                true,
            );
            match edit {
                Some(presenter::Edit::Replace(slot)) => self.edit_image(hwnd, slot, false),
                Some(presenter::Edit::Remove(slot)) => self.edit_image(hwnd, slot, true),
                None => {}
            }
        } else {
            message(hwnd, "This note has no images or diagrams.", MB_OK);
        }
    }

    unsafe fn reader_menu(&self, hwnd: HWND, at: LPARAM) {
        let x = at as i16 as i32;
        let y = (at >> 16) as i16 as i32;
        let colors = self.colors();
        // What is under the pointer comes first, as in GTK's reader menu.
        let copyables = read_surface::copyables(self.reader.get(), POINT { x, y });
        let mut items = Vec::new();
        for copyable in &copyables {
            match copyable {
                read_surface::Copyable::Image { svg, media, .. } => {
                    items.push(menu::Item::new(READER_COPY_IMAGE, "Copy image").icon(Icon::Image));
                    if svg.is_some() {
                        items
                            .push(menu::Item::new(READER_COPY_SVG, "Copy as SVG").icon(Icon::Code));
                    }
                    // GTK's image viewer: Replace and Remove edit the note.
                    if media.is_some() {
                        items.push(menu::Item::new(READER_REPLACE_IMAGE, "Replace image…").icon(Icon::Image));
                        items.push(menu::Item::new(READER_REMOVE_IMAGE, "Remove image").icon(Icon::Close));
                    }
                }
                read_surface::Copyable::Tex(_) => {
                    items.push(menu::Item::new(READER_COPY_TEX, "Copy TeX").icon(Icon::Formula))
                }
                read_surface::Copyable::Table(_) => items.push(
                    menu::Item::new(READER_COPY_TABLE, "Copy table as Markdown").icon(Icon::Table),
                ),
                read_surface::Copyable::Code(_) => {
                    items.push(menu::Item::new(READER_COPY_CODE, "Copy code").icon(Icon::Code))
                }
            }
        }
        let has_media = self.document.borrow().text().contains("![");
        let general = [
            menu::Item::new(READER_COPY, "Copy")
                .icon(Icon::Copy)
                .shortcut("Ctrl+C")
                .enabled(read_surface::has_selection(self.reader.get())),
            menu::Item::new(READER_SELECT_ALL, "Select all")
                .icon(Icon::SelectAll)
                .shortcut("Ctrl+A"),
            menu::Item::new(FIND, "Find in note")
                .icon(Icon::Find)
                .shortcut(crate::shortcuts::hint("find")),
            menu::Item::new(VIEW_MEDIA, "View media…")
                .icon(Icon::Image)
                .enabled(has_media),
            menu::Item::new(WORDS, "Word count").icon(Icon::Words),
        ];
        let grouped = !items.is_empty();
        for (index, item) in general.into_iter().enumerate() {
            items.push(if index == 0 && grouped {
                item.group()
            } else {
                item
            });
        }
        let action = menu::show(
            hwnd,
            RECT {
                left: x,
                top: y,
                right: x,
                bottom: y,
            },
            &items,
            menu::Style {
                background: colors.surface,
                selected: mix(colors.surface, colors.accent, 18),
                ink: colors.text,
                font: self.font.get(),
            },
        );
        match action {
            READER_COPY => {
                SendMessageW(self.reader.get(), WM_COPY, 0, 0);
                read_surface::toast(self.reader.get(), "Copied");
            }
            READER_SELECT_ALL => read_surface::select_all(self.reader.get()),
            READER_REPLACE_IMAGE | READER_REMOVE_IMAGE => {
                let slot = copyables.iter().find_map(|copyable| match copyable {
                    read_surface::Copyable::Image { media, .. } => *media,
                    _ => None,
                });
                if let Some(slot) = slot {
                    self.edit_image(hwnd, slot, action == READER_REMOVE_IMAGE);
                }
            }
            READER_COPY_IMAGE | READER_COPY_SVG | READER_COPY_TEX | READER_COPY_TABLE
            | READER_COPY_CODE => {
                for copyable in &copyables {
                    match (action, copyable) {
                        (READER_COPY_IMAGE, read_surface::Copyable::Image { png, .. }) => {
                            crate::clipboard::write_image(hwnd, png, None);
                        }
                        (READER_COPY_SVG, read_surface::Copyable::Image { svg: Some(svg), .. }) => {
                            crate::clipboard::write_svg(hwnd, svg);
                        }
                        (READER_COPY_TEX, read_surface::Copyable::Tex(text))
                        | (READER_COPY_TABLE, read_surface::Copyable::Table(text))
                        | (READER_COPY_CODE, read_surface::Copyable::Code(text)) => {
                            crate::clipboard::write_text(hwnd, text);
                        }
                        _ => continue,
                    }
                    read_surface::toast(self.reader.get(), "Copied");
                    break;
                }
            }
            0 => {}
            command => {
                SendMessageW(hwnd, WM_COMMAND, command, 0);
            }
        }
    }

    unsafe fn step_action(&self, hwnd: HWND, source: usize, action: isize) {
        let Some(deck) = crate::projection::deck_at(&self.source_text(), source) else {
            return;
        };
        let current = self
            .document
            .borrow()
            .step_positions
            .get(&source)
            .copied()
            .unwrap_or(0);
        if action == 0 {
            let colors = self.colors();
            presenter::open_at(
                hwnd,
                deck,
                self.media_origin(),
                self.media_palette(),
                [colors.canvas, colors.text, colors.accent],
                current,
                false,
                false,
            );
        } else {
            let next = (current as isize + action).clamp(0, deck.steps.len() as isize - 1) as usize;
            self.document
                .borrow_mut()
                .step_positions
                .insert(source, next);
            self.render();
        }
    }

    unsafe fn present_steps(&self, parent: HWND) {
        let decks = crate::projection::decks(&self.source_text());
        if decks.is_empty() {
            message(parent, "This note has no step cards.", MB_OK);
            return;
        }
        let choices: Vec<_> = decks
            .iter()
            .map(|deck| {
                if deck.title.is_empty() {
                    deck.steps[0].label.as_str()
                } else {
                    deck.title.as_str()
                }
            })
            .collect();
        let selected = if decks.len() == 1 {
            Some(0)
        } else {
            picker::choose(parent, "Choose step cards", "", &choices)
        };
        if let Some(deck) = selected.and_then(|index| decks.into_iter().nth(index)) {
            let colors = self.colors();
            presenter::open(
                parent,
                deck,
                self.media_origin(),
                self.media_palette(),
                [colors.canvas, colors.text, colors.accent],
            );
        }
    }

    unsafe fn title(&self, parent: HWND) {
        if let Ok(mut folder) = read_surface::NOTE_DIR.lock() {
            *folder = self.document.borrow().path().and_then(Path::parent).map(Path::to_owned);
        }
        if let Ok(mut folder) = read_surface::WORKSPACE_DIR.lock() {
            *folder = self.session.borrow().workspace.clone();
        }
        let title = format!("{} · Reze", label(&self.document.borrow()));
        SetWindowTextW(parent, wide(&title).as_ptr());
    }

    // Deadlines travel with their documents when tabs move or switch.
    unsafe fn arm_autosave(&self, parent: HWND) {
        KillTimer(parent, AUTOSAVE_TIMER);
        let next = self.inactive.borrow().iter()
            .filter_map(|doc| doc.autosave_at)
            .chain(self.document.borrow().autosave_at)
            .min();
        if let Some(next) = next {
            let delay = next.saturating_duration_since(std::time::Instant::now());
            SetTimer(parent, AUTOSAVE_TIMER, delay.as_millis() as u32 + 1, None);
        }
    }

    unsafe fn autosave(&self, parent: HWND) {
        let now = std::time::Instant::now();
        let enabled = self.session.borrow().preferences.autosave;
        let due = |doc: &mut Document| {
            if doc.autosave_at.is_some_and(|at| at <= now) {
                doc.autosave_at = None;
                return enabled && doc.dirty && doc.file.is_some();
            }
            false
        };
        let mut errors = Vec::new();
        let mut saved = false;
        for doc in self.inactive.borrow_mut().iter_mut() {
            if due(doc) {
                if let (Some(file), Some(text)) = (&mut doc.file, &doc.draft) {
                    match file.save(text.clone()) {
                        Ok(()) => {
                            doc.draft = None;
                            doc.dirty = false;
                            saved = true;
                        }
                        Err(error) => errors.push(format!("{}: {error}", file.path.display())),
                    }
                }
            }
        }
        if saved {
            self.refresh_tabs(parent);
        }
        if due(&mut self.document.borrow_mut()) {
            self.save(parent, false);
        }
        self.arm_autosave(parent);
        for error in errors {
            message(parent, &format!("Could not save the note. {error}"), MB_OK | MB_ICONERROR);
        }
    }

    /// True when the note is written (or had nothing to write).
    unsafe fn save(&self, parent: HWND, save_as: bool) -> bool {
        let text = self.source_text();
        let use_new_path = save_as || self.document.borrow().file.is_none();
        // What the editor held, to notice a Save As that re-pointed pictures.
        let typed = use_new_path.then(|| text.clone());
        let result = if use_new_path {
            let Some(path) = choose_file(parent, true) else {
                return false;
            };
            let first = self.document.borrow().file.is_none();
            // The save dialog asked before replacing a file.
            let created = storage::create(&path, text.clone(), self.document.borrow().file.as_ref(), true);
            // A note's first save takes the pictures it was given while
            // unsaved. They are read from its text, so a note restored from
            // drafts after a restart takes them too.
            match (created, crate::session::new_note_folder()) {
                (Ok(mut note), Some(folder)) if first => {
                    let others: Vec<String> = self
                        .inactive
                        .borrow()
                        .iter()
                        .filter_map(|other| other.draft.clone().or_else(|| other.file.as_ref().map(|file| file.markdown().to_owned())))
                        .collect();
                    let pictures = storage::untitled_pictures(&folder, &text, &others);
                    if !pictures.is_empty() {
                        let adopted = storage::adopt_untitled_assets(&mut note, &folder, &pictures)
                            .and_then(|()| if matches!(note.note.as_ref(), smd_portable::Note::Portable { .. }) { note.save(text) } else { Ok(()) });
                        if let Err(error) = adopted {
                            message(parent, &format!("Could not move the note’s images. {error:#}"), MB_OK | MB_ICONERROR);
                        }
                    }
                    Ok(Some(note))
                }
                (created, _) => created.map(Some),
            }
        } else {
            let mut doc = self.document.borrow_mut();
            if !doc.dirty {
                return true;
            }
            doc.file
                .as_mut()
                .expect("document has a file")
                .save(text)
                .map(|()| None)
        };
        match result {
            Ok(file) => {
                let mut doc = self.document.borrow_mut();
                if let Some(file) = file {
                    doc.file = Some(file);
                }
                doc.draft = None;
                doc.dirty = false;
                doc.disk_notice = false;
                doc.autosave_at = None;
                if let Some(path) = doc.path() {
                    self.session.borrow_mut().remember(path);
                }
                // Saving as a portable note can point pictures at the
                // assets it now holds: show the note as written.
                let repointed = typed.as_deref().is_some_and(|typed| doc.file.as_ref().is_some_and(|file| file.markdown() != typed));
                drop(doc);
                if repointed {
                    self.activate(parent);
                }
                self.refresh_tabs(parent);
                if use_new_path {
                    self.refresh_workspace(parent);
                }
                true
            }
            Err(error) => {
                message(
                    parent,
                    &format!("Could not save the note. {error}"),
                    MB_OK | MB_ICONERROR,
                );
                false
            }
        }
    }

    /// Closing the window: one prompt per unsaved note in tab order, as GTK
    /// and macOS; Cancel on any keeps the window.
    unsafe fn allow_close(&self, parent: HWND) -> bool {
        let count = self.inactive.borrow().len() + 1;
        for tab in 0..count {
            let active = self.active.get();
            let dirty = if tab == active {
                self.document.borrow().dirty
            } else {
                self.inactive.borrow().get(tab - usize::from(tab > active)).is_some_and(|doc| doc.dirty)
            };
            if dirty {
                if tab != active {
                    self.select(parent, tab);
                }
                if !self.confirm_current(parent) {
                    return false;
                }
            }
        }
        true
    }
}

pub(crate) unsafe fn choose_workspace(parent: HWND) -> Option<PathBuf> {
    let mut label = [0u16; 260];
    let mut path = vec![0u16; 32_768];
    let title = wide("Choose a folder for your notes");
    let browse = BROWSEINFOW {
        hwndOwner: parent,
        pszDisplayName: label.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    let item = SHBrowseForFolderW(&browse);
    if item.is_null() {
        return None;
    }
    let accepted = SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0);
    CoTaskMemFree(item.cast());
    if accepted == 0 {
        return None;
    }
    let end = path.iter().position(|unit| *unit == 0)?;
    PathBuf::from(OsString::from_wide(&path[..end]))
        .canonicalize()
        .ok()
}

/// GTK's limit for one drop or paste of image files.
const MAX_DROPPED_FILES: usize = 24;

fn read_image_file(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() || smd_portable::asset_mime(&path.to_string_lossy()).is_none() {
        return Err(std::io::Error::other("Drop an image file."));
    }
    let mut bytes = Vec::new();
    file.take((smd_portable::MAX_IMAGE + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > smd_portable::MAX_IMAGE {
        return Err(std::io::Error::other("Images up to 25 MB can be added to a note."));
    }
    Ok(bytes)
}

fn label(doc: &Document) -> String {
    let name = doc
        .path()
        .and_then(Path::file_name)
        .unwrap_or(OsStr::new("Untitled"));
    format!(
        "{}{}",
        name.to_string_lossy(),
        if doc.dirty { " •" } else { "" }
    )
}

#[repr(C)]
struct TextLength {
    flags: u32,
    code_page: u32,
}

#[repr(C)]
struct GetText {
    capacity_bytes: u32,
    flags: u32,
    code_page: u32,
    default_char: *const u8,
    used_default_char: *mut i32,
}

#[repr(C)]
struct CharFormat {
    size: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch: u8,
    face: [u16; 32],
}

impl CharFormat {
    fn source(color: u32, mode: Mode, reading_size: u32) -> Self {
        let family = if mode == Mode::Live {
            crate::fonts::body()
        } else {
            "JetBrains Mono"
        };
        let mut face = [0; 32];
        for (slot, unit) in face.iter_mut().zip(family.encode_utf16()) {
            *slot = unit;
        }
        Self {
            size: std::mem::size_of::<Self>() as u32,
            mask: CFM_COLOR | CFM_FACE | CFM_SIZE,
            effects: 0,
            // Source is GTK's code editor: monospace at 0.8 of the reading
            // size (15 twips a pixel), so it follows Text size as Live does.
            height: if mode == Mode::Live {
                (reading_size * 15) as i32
            } else {
                (reading_size * 12) as i32
            },
            offset: 0,
            color,
            charset: 1,
            pitch: 0,
            face,
        }
    }
}

unsafe fn visible_character(edit: HWND) -> isize {
    let line = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
    SendMessageW(edit, EM_LINEINDEX, line as usize, 0).max(0)
}

unsafe fn restore_character(edit: HWND, character: isize) {
    let line = SendMessageW(edit, EM_EXLINEFROMCHAR, 0, character);
    let current = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
    if line >= 0 && line != current {
        SendMessageW(edit, EM_LINESCROLL, 0, line - current);
    }
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe fn message(parent: HWND, text: &str, style: u32) -> i32 {
    // Reze's own sheet, sized to its text (notice.rs), as every dialog.
    let text = crate::i18n::tr(text);
    if style & 0x0f == MB_YESNO {
        let buttons = [crate::i18n::tr("No"), crate::i18n::tr("Yes")];
        let default = if style & 0xf00 == MB_DEFBUTTON2 { 0 } else { 1 };
        match crate::notice::ask_default(parent, &text, &[&buttons[0], &buttons[1]], default) {
            Some(1) => IDYES,
            _ => IDNO,
        }
    } else {
        crate::notice::tell(parent, &text);
        IDOK
    }
}

const MEDIA_FILTER: &str = "Images\0*.png;*.jpg;*.jpeg;*.gif;*.webp;*.svg;*.bmp;*.avif\0All files\0*.*\0\0";

unsafe fn choose_file(parent: HWND, save: bool) -> Option<PathBuf> {
    let folder = save.then(crate::session::new_note_folder).flatten();
    file_dialog_in(
        parent,
        save,
        "Reze notes\0*.md;*.reze;*.fmd;*.smd;*.markdown\0All files\0*.*\0\0",
        "md",
        folder.as_deref(),
        None,
    )
}

pub(crate) unsafe fn file_dialog(
    parent: HWND,
    save: bool,
    filter: &str,
    suffix: &str,
) -> Option<PathBuf> {
    file_dialog_in(parent, save, filter, suffix, None, None)
}

unsafe fn file_dialog_in(
    parent: HWND,
    save: bool,
    filter: &str,
    suffix: &str,
    folder: Option<&Path>,
    name: Option<&str>,
) -> Option<PathBuf> {
    let initial = folder.map(|folder| wide(&folder.to_string_lossy()));
    let mut file = vec![0_u16; 32_768];
    // A suggested name, as GTK's save sheet: the note's own, with the new suffix.
    if let Some(name) = name {
        for (slot, unit) in file.iter_mut().zip(name.encode_utf16().take(32_000)) {
            *slot = unit;
        }
    }
    let filters = wide(filter);
    let suffix = wide(suffix);
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: parent,
        lpstrFilter: filters.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: suffix.as_ptr(),
        lpstrInitialDir: initial.as_ref().map_or(null(), |folder| folder.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..std::mem::zeroed()
    };
    let accepted = if save {
        GetSaveFileNameW(&mut options)
    } else {
        GetOpenFileNameW(&mut options)
    };
    if accepted == 0 {
        return None;
    }
    let end = file.iter().position(|&unit| unit == 0)?;
    Some(PathBuf::from(OsString::from_wide(&file[..end])))
}

unsafe fn draw_tab_label(hdc: HDC, name: &[u16], mut rect: RECT, flags: u32) {
    DrawTextW(
        hdc,
        name.as_ptr(),
        -1,
        &mut rect,
        flags | DT_NOPREFIX | DT_VCENTER | DT_SINGLELINE,
    );
}

unsafe extern "system" fn tabs_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let parent = GetParent(hwnd);
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            window.draw_tabs(hwnd, dc);
            EndPaint(hwnd, &paint);
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            InvalidateRect(hwnd, null(), 0);
        }
        WM_GETDLGCODE => return DLGC_WANTARROWS as isize,
        WM_KEYDOWN if modifiers() == Modifiers::Plain && matches!(wparam, 0x25 | 0x27 | 0x24 | 0x23) => {
            let active = window.active.get();
            let last = window.inactive.borrow().len();
            let index = match wparam {
                0x25 => active.saturating_sub(1),
                0x27 => (active + 1).min(last),
                0x24 => 0,
                _ => last,
            };
            window.select(parent, index);
            SetFocus(hwnd);
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            let (tabs, plus) = window.tab_rects(hwnd);
            if let Some((index, rect)) = tabs.iter().find(|(_, rect)| PtInRect(rect, point) != 0) {
                if msg == WM_MBUTTONDOWN || point.x >= rect.right - window.scale(hwnd, 36) {
                    window.close_tab_at(parent, *index);
                } else {
                    window.select(parent, *index);
                    // Dragged along the strip it moves; dropped away from
                    // the window's tabs it becomes a window, as GTK's.
                    window.tab_drag.set(Some((point, false)));
                    SetCapture(hwnd);
                }
            } else if msg == WM_LBUTTONDOWN && PtInRect(&plus, point) != 0 {
                window.new_tab(parent);
            }
        }
        WM_MOUSEMOVE => {
            let Some((start, dragging)) = window.tab_drag.get() else { return 0 };
            let point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            let threshold = window.scale(hwnd, 8);
            if !dragging && (point.x - start.x).abs() < threshold && (point.y - start.y).abs() < threshold {
                return 0;
            }
            window.tab_drag.set(Some((start, true)));
            let (tabs, _) = window.tab_rects(hwnd);
            let active = window.active.get();
            // Over another tab (at any height): the dragged tab takes its place.
            let over = tabs.iter().find(|(_, rect)| point.x >= rect.left && point.x < rect.right);
            if let Some((index, _)) = over.filter(|(index, _)| *index != active) {
                window.active.set(*index);
                window.refresh_tabs(parent);
            }
            SetCursor(LoadCursorW(null_mut(), if window.tab_outside(hwnd, point) { IDC_SIZEALL } else { IDC_ARROW }));
        }
        WM_LBUTTONUP => {
            let Some((_, dragging)) = window.tab_drag.take() else { return 0 };
            ReleaseCapture();
            let point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            InvalidateRect(hwnd, null(), 0);
            if dragging {
                let count = window.inactive.borrow().len() + 1;
                if count > 1 && window.tab_outside(hwnd, point) {
                    window.move_to_window(parent, window.active.get());
                } else {
                    let _ = window.persist();
                }
            }
        }
        WM_CAPTURECHANGED => {
            if window.tab_drag.take().is_some_and(|(_, dragging)| dragging) {
                let _ = window.persist();
            }
        }
        WM_RBUTTONUP => {
            let point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            let (tabs, _) = window.tab_rects(hwnd);
            if let Some((index, _)) = tabs.iter().find(|(_, rect)| PtInRect(rect, point) != 0) {
                let mut screen = point;
                ClientToScreen(hwnd, &mut screen);
                window.tab_menu(parent, *index, tabs.len(), screen);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}

unsafe extern "system" fn tooltip_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    state: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        TrackMouseEvent, TME_HOVER, TME_LEAVE, TRACKMOUSEEVENT,
    };
    let window = &*(state as *const Window);
    let tip = window.tooltip.get();
    match msg {
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(tooltip_proc), id);
        }
        WM_MOUSEMOVE if IsWindowVisible(tip) == 0 => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_HOVER | TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 460,
            };
            TrackMouseEvent(&mut track);
        }
        WM_MOUSEHOVER => {
            let colors = window.colors();
            tips::show(tip, hwnd, colors.surface, colors.text, window.font.get());
        }
        WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_KILLFOCUS => {
            ShowWindow(tip, SW_HIDE);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `rect` (screen pixels) of what `hwnd` shows, as a PNG.
unsafe fn capture_region(hwnd: HWND, rect: RECT) -> Option<Vec<u8>> {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right.max(1), client.bottom.max(1));
    let screen = GetDC(hwnd);
    let memory = CreateCompatibleDC(screen);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        DeleteDC(memory);
        ReleaseDC(hwnd, screen);
        return None;
    }
    let previous = SelectObject(memory, bitmap);
    if windows_sys::Win32::Storage::Xps::PrintWindow(hwnd, memory, 3) == 0 {
        BitBlt(memory, 0, 0, w, h, screen, 0, 0, SRCCOPY);
    }
    let mut origin = POINT::default();
    ClientToScreen(hwnd, &mut origin);
    let (left, top) = ((rect.left - origin.x).clamp(0, w), (rect.top - origin.y).clamp(0, h));
    let (right, bottom) = ((rect.right - origin.x).clamp(left, w), (rect.bottom - origin.y).clamp(top, h));
    let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
    let mut rgb = Vec::with_capacity(((right - left) * (bottom - top) * 3) as usize);
    for row in top..bottom {
        let line = &pixels[((row * w + left) * 4) as usize..((row * w + right) * 4) as usize];
        for pixel in line.chunks_exact(4) {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    SelectObject(memory, previous);
    DeleteObject(bitmap);
    DeleteDC(memory);
    ReleaseDC(hwnd, screen);
    let image = image::RgbImage::from_raw((right - left) as u32, (bottom - top) as u32, rgb)?;
    let mut data = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut data), image::ImageFormat::Png).ok()?;
    Some(data)
}

/// What the window shows, as an image no wider than `width`, for agents.
unsafe fn capture_view(hwnd: HWND, width: u32, jpeg: bool) -> Result<(Vec<u8>, u32, u32), String> {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right.max(1), client.bottom.max(1));
    let screen = GetDC(hwnd);
    let memory = CreateCompatibleDC(screen);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        DeleteDC(memory);
        ReleaseDC(hwnd, screen);
        return Err("Could not capture the view".into());
    }
    let previous = SelectObject(memory, bitmap);
    // PW_CLIENTONLY | PW_RENDERFULLCONTENT: includes GPU-drawn content.
    if windows_sys::Win32::Storage::Xps::PrintWindow(hwnd, memory, 3) == 0 {
        BitBlt(memory, 0, 0, w, h, screen, 0, 0, SRCCOPY);
    }
    let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for pixel in pixels.chunks_exact(4) {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    SelectObject(memory, previous);
    DeleteObject(bitmap);
    DeleteDC(memory);
    ReleaseDC(hwnd, screen);
    let mut image =
        image::RgbImage::from_raw(w as u32, h as u32, rgb).ok_or("Could not capture the view")?;
    if image.width() > width {
        let height = (image.height() as u64 * width as u64 / image.width() as u64).max(1) as u32;
        image =
            image::imageops::resize(&image, width, height, image::imageops::FilterType::Triangle);
    }
    let mut data = Vec::new();
    let format = if jpeg {
        image::ImageFormat::Jpeg
    } else {
        image::ImageFormat::Png
    };
    image
        .write_to(&mut std::io::Cursor::new(&mut data), format)
        .map_err(|error| error.to_string())?;
    Ok((data, image.width(), image.height()))
}

unsafe fn frame_border(hwnd: HWND) -> i32 {
    let dpi = GetDpiForWindow(hwnd).max(96);
    GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
}

/// Hover for every toolbar button; Maximize lets its hits through to the
/// window, which answers HTMAXBUTTON for Windows 11's snap layouts.
unsafe extern "system" fn hover_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    state: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    let window = &*(state as *const Window);
    let button = GetDlgCtrlID(hwnd) as usize;
    match msg {
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(hover_proc), id);
        }
        WM_NCHITTEST if button == MAXIMIZE && window.fullscreen.get().is_none() => {
            return HTTRANSPARENT as isize;
        }
        WM_MOUSEMOVE if window.hovered.get() != button => {
            window.hover(GetParent(hwnd), button);
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
        }
        WM_MOUSELEAVE if window.hovered.get() == button => {
            window.hover(GetParent(hwnd), 0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

/// Fullscreen's study bar: the note's name, then save, export, exit and
/// the centre lock, as GTK's.
unsafe extern "system" fn study_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    if msg == WM_NCCREATE {
        let create = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, w, l);
    };
    let parent = GetParent(hwnd);
    let point = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    let hit = || {
        window
            .study_buttons(hwnd)
            .into_iter()
            .find(|(_, rect)| PtInRect(rect, point) != 0)
            .map_or(0, |(id, _)| id)
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let colors = window.colors();
            let buttons = window.study_buttons(hwnd);
            let hovered = window.study_hover.get();
            let locked = window.session.borrow().center_lock.unwrap_or(true);
            let fill = |id: usize| {
                if id == hovered {
                    Some(mix(colors.surface_low, colors.text, 9))
                } else if id == CENTER_LOCK && locked {
                    Some(colors.secondary)
                } else {
                    None
                }
            };
            let painted = window
                .chrome
                .get_or_init(|| chrome::Canvas::new().ok())
                .as_ref()
                .is_some_and(|canvas| {
                    canvas
                        .paint(hdc, client, colors.surface_low, |canvas| {
                            for &(id, rect) in &buttons {
                                if let Some(color) = fill(id) {
                                    canvas.pill(rect, color, None);
                                }
                            }
                            canvas.rounded(
                                RECT {
                                    top: client.bottom - 1,
                                    ..client
                                },
                                0.0,
                                mix(colors.surface_low, colors.outline, 40),
                                None,
                            );
                        })
                        .is_ok()
                });
            if !painted {
                let brush = CreateSolidBrush(colors.surface_low);
                FillRect(hdc, &client, brush);
                DeleteObject(brush);
            }
            let previous = SelectObject(hdc, window.font.get());
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, colors.text);
            let title = wide(&label(&window.document.borrow()));
            let mut rect = RECT {
                left: window.scale(hwnd, 20),
                right: buttons.last().map_or(client.right, |(_, r)| r.left)
                    - window.scale(hwnd, 12),
                ..client
            };
            DrawTextW(
                hdc,
                title.as_ptr(),
                -1,
                &mut rect,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            for &(id, rect) in &buttons {
                let icon = match id {
                    SAVE => Icon::Save,
                    EXPORT_MENU => Icon::Export,
                    FULLSCREEN => Icon::ExitFullscreen,
                    _ if locked => Icon::Lock,
                    _ => Icon::Unlock,
                };
                let (background, ink) = match fill(id) {
                    Some(color) if id == CENTER_LOCK && locked && id != hovered => {
                        (color, colors.on_secondary)
                    }
                    Some(color) => (color, colors.text),
                    None => (colors.surface_low, colors.text),
                };
                let size = window.scale(hwnd, 22);
                window.icons.borrow_mut().draw(
                    icon,
                    hdc,
                    (rect.left + rect.right - size) / 2,
                    (rect.top + rect.bottom - size) / 2,
                    size,
                    ink,
                    background,
                );
            }
            SelectObject(hdc, previous);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_MOUSEMOVE => {
            KillTimer(parent, STUDY_TIMER);
            let over = hit();
            if window.study_hover.replace(over) != over {
                InvalidateRect(hwnd, null(), 0);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            return 0;
        }
        WM_MOUSELEAVE => {
            window.study_hover.set(0);
            InvalidateRect(hwnd, null(), 0);
            SetTimer(parent, STUDY_TIMER, 2200, None);
            return 0;
        }
        WM_LBUTTONUP => {
            let id = hit();
            if id != 0 {
                SendMessageW(parent, WM_COMMAND, id, 0);
                InvalidateRect(hwnd, null(), 0);
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, w, l)
}

/// Source's status bar: painted and clicked here, as the study bar.
unsafe extern "system" fn status_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    if msg == WM_NCCREATE {
        let create = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, w, l);
    };
    let point = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    let hit = || window.status_buttons(hwnd).into_iter().find(|(_, rect, _)| PtInRect(rect, point) != 0).map_or(0, |(id, ..)| id);
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let colors = window.colors();
            // GTK's .source-status: the surface at 72% over the page.
            let background = mix(colors.canvas, colors.surface_low, 72);
            let buttons = window.status_buttons(hwnd);
            let hovered = window.status_hover.get();
            let fill = |id: usize| {
                if window.status_on(id) {
                    Some(mix(background, colors.accent, 22))
                } else if id == hovered {
                    Some(mix(background, colors.surface, 90))
                } else {
                    None
                }
            };
            let painted = window.chrome.get_or_init(|| chrome::Canvas::new().ok()).as_ref().is_some_and(|canvas| {
                canvas
                    .paint(hdc, client, background, |canvas| {
                        for (id, rect, _) in &buttons {
                            if let Some(color) = fill(*id) {
                                canvas.pill(*rect, color, None);
                            }
                        }
                        canvas.rounded(RECT { bottom: 1, ..client }, 0.0, mix(background, colors.outline, 60), None);
                    })
                    .is_ok()
            });
            if !painted {
                let brush = CreateSolidBrush(background);
                FillRect(hdc, &client, brush);
                DeleteObject(brush);
            }
            let previous = SelectObject(hdc, window.font.get());
            SetBkMode(hdc, TRANSPARENT as i32);
            let pad = window.scale(hwnd, 18);
            let gap = window.scale(hwnd, 14);
            let draw = |text: &str, rect: &mut RECT, flags: u32, color: u32| {
                SetTextColor(hdc, color);
                let text = wide(text);
                DrawTextW(hdc, text.as_ptr(), -1, rect, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            };
            let mut left = RECT { left: pad, ..client };
            let mut size = SIZE::default();
            let markdown = wide("Markdown");
            GetTextExtentPoint32W(hdc, markdown.as_ptr(), markdown.len() as i32 - 1, &mut size);
            draw("Markdown", &mut left, DT_LEFT, colors.muted);
            left.left += size.cx + gap;
            draw(&window.caret_position(), &mut left, DT_LEFT, colors.muted);
            let mut right = RECT { right: client.right - pad, ..client };
            draw("UTF-8", &mut right, DT_RIGHT, colors.muted);
            for (id, mut rect, title) in buttons {
                draw(&title, &mut rect, DT_CENTER, if window.status_on(id) { colors.text } else { colors.muted });
            }
            SelectObject(hdc, previous);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_MOUSEMOVE => {
            let over = hit();
            if window.status_hover.replace(over) != over {
                InvalidateRect(hwnd, null(), 0);
            }
            let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut track);
            return 0;
        }
        WM_MOUSELEAVE => {
            window.status_hover.set(0);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_LBUTTONUP => {
            let id = hit();
            if id != 0 {
                SendMessageW(GetParent(hwnd), WM_COMMAND, id, 0);
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe extern "system" fn zoom_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    subclass: usize,
    state: usize,
) -> LRESULT {
    let window = &*(state as *const Window);
    match msg {
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(zoom_proc), subclass);
        }
        WM_GETDLGCODE => return DLGC_WANTARROWS as isize,
        WM_KEYDOWN if modifiers() == Modifiers::Plain && matches!(w, 0x25 | 0x27 | 0x24 | 0x23) => {
            let next = match w {
                0x25 => window.zoom.get().saturating_sub(5),
                0x27 => window.zoom.get() + 5,
                0x24 => 40,
                _ => 300,
            };
            window.set_zoom(next);
            return 0;
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE if msg == WM_LBUTTONDOWN || window.zoom_drag.get() => {
            if msg == WM_LBUTTONDOWN {
                SetFocus(hwnd);
                SetCapture(hwnd);
                window.zoom_drag.set(true);
            }
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let width = area.right.max(1);
            let point = (l as i16 as i32).clamp(0, width);
            window.set_zoom(40 + ((point * 260 + width / 2) / width) as usize);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_LBUTTONUP if window.zoom_drag.get() => {
            ReleaseCapture();
            return 0;
        }
        WM_CAPTURECHANGED => {
            window.zoom_drag.set(false);
            InvalidateRect(hwnd, null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

const BAR_TIMER: usize = 0x5BA2;
const AUTOSAVE_TIMER: usize = 0x5BA3;
/// GTK's workspace drawer: a 244 px browser inside 10 px of padding,
/// with a 1 px line on its right, in 96-dpi pixels.
const SIDEBAR_WIDTH: i32 = 265;
const SIDEBAR_PADDING: i32 = 10;
const DRAFT_TIMER: usize = 0x5BA4;
/// GTK's tooltip delay before a link preview shows.
const LINK_TIP_TIMER: usize = 0x5BA6;
const EM_LINEFROMCHAR: u32 = 0x00C9;

/// Rich Edit's own spell checking (Windows 8 and later), as GTK's switch.
/// The language of all the editor's text and of what is typed next
/// (`de`, `en_GB`, `fr-CA`): Windows' spell checker follows it. None is the
/// user's own locale.
unsafe fn set_editor_language(source: HWND, tag: Option<&str>) {
    use windows_sys::Win32::Globalization::LocaleNameToLCID;
    const SCF_DEFAULT: usize = 0;
    const SCF_ALL: usize = 4;
    let lcid = tag
        .map(|tag| {
            let name = wide(&tag.replace('_', "-"));
            LocaleNameToLCID(name.as_ptr(), 0)
        })
        .filter(|lcid| *lcid != 0)
        .unwrap_or(0x0400); // LOCALE_USER_DEFAULT
    use windows::Win32::UI::Controls::RichEdit::{CFM_LCID, CHARFORMAT2W};
    let mut format = CHARFORMAT2W::default();
    format.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    format.Base.dwMask = CFM_LCID;
    format.lcid = lcid;
    for scope in [SCF_DEFAULT, SCF_ALL] {
        SendMessageW(source, EM_SETCHARFORMAT, scope, &format as *const CHARFORMAT2W as isize);
    }
}

unsafe fn apply_spell_check(source: HWND, on: bool) {
    const EM_SETLANGOPTIONS: u32 = WM_USER + 120;
    const EM_GETLANGOPTIONS: u32 = WM_USER + 121;
    const EM_SETEDITSTYLE: u32 = WM_USER + 204;
    const IMF_SPELLCHECKING: isize = 0x0800;
    const SES_USECTF: usize = 0x0001_0000;
    if source.is_null() {
        return;
    }
    if on {
        SendMessageW(source, EM_SETEDITSTYLE, SES_USECTF, SES_USECTF as isize);
    }
    // Reze marks misspellings itself (live::SPELLING), as GTK does; the
    // text services stay on for the language of each run.
    crate::live::SPELLING.store(on, std::sync::atomic::Ordering::Relaxed);
    let options = SendMessageW(source, EM_GETLANGOPTIONS, 0, 0) & !IMF_SPELLCHECKING;
    SendMessageW(source, EM_SETLANGOPTIONS, 0, options);
}

/// Typewriter scrolling: keep the caret's line in the middle of the view.
unsafe fn typewriter(hwnd: HWND) {
    let Some((.., first, _, _)) = editor_bar(hwnd) else {
        return;
    };
    let caret = SendMessageW(hwnd, EM_LINEFROMCHAR, usize::MAX, 0);
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let mut bottom = POINTL { x: 4, y: client.bottom - 1 };
    let at = SendMessageW(hwnd, EM_CHARFROMPOS, 0, &mut bottom as *mut POINTL as isize);
    let visible = (SendMessageW(hwnd, EM_EXLINEFROMCHAR, 0, at) - first + 1).max(1);
    let target = (caret - visible / 2).max(0);
    if target != first {
        SendMessageW(hwnd, EM_LINESCROLL, 0, target - first);
    }
}
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_EXSETSEL_BAR: u32 = WM_USER + 55;
const EM_SETSCROLLPOS_BAR: u32 = WM_USER + 222;
const EM_GETSCROLLPOS_SYNC: u32 = WM_USER + 221;
const BAR_HOLD_MS: u32 = 1200;

/// Track and thumb of the editor's overlay scrollbar, in client pixels:
/// (zone left, thumb top, thumb length, first line, last first line, track).
unsafe fn editor_bar(hwnd: HWND) -> Option<(i32, i32, i32, isize, isize, i32)> {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let px = |value: i32| value * dpi / 96;
    let lines = SendMessageW(hwnd, EM_GETLINECOUNT, 0, 0);
    let first = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
    let mut bottom = POINTL { x: px(4), y: client.bottom - 1 };
    let at = SendMessageW(hwnd, EM_CHARFROMPOS, 0, &mut bottom as *mut POINTL as isize);
    let last = SendMessageW(hwnd, EM_EXLINEFROMCHAR, 0, at);
    let visible = (last - first + 1).max(1);
    if lines <= visible || client.bottom < px(80) {
        return None;
    }
    let maximum = (lines - visible).max(1);
    let inset = px(6);
    let track = client.bottom - 2 * inset;
    let length = ((track as isize * visible / lines) as i32).max(px(36)).min(track);
    let top = inset + ((track - length) as isize * first.min(maximum) / maximum) as i32;
    Some((client.right - px(16), top, length, first, maximum, track))
}

unsafe fn invalidate_editor_bar(hwnd: HWND) {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    client.left = client.right - 16 * GetDpiForWindow(hwnd).max(96) as i32 / 96;
    InvalidateRect(hwnd, &client, 0);
}

unsafe fn editor_bar_visible(window: &Window) -> bool {
    window.bar_drag.get().is_some()
        || window.bar_hover.get()
        || window
            .bar_seen
            .get()
            .is_some_and(|seen| seen.elapsed().as_millis() < u128::from(BAR_HOLD_MS))
}

unsafe fn paint_editor_bar(window: &Window, hwnd: HWND) {
    if !editor_bar_visible(window) {
        return;
    }
    let Some((zone, top, length, ..)) = editor_bar(hwnd) else {
        return;
    };
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let wide = window.bar_hover.get() || window.bar_drag.get().is_some();
    let width = (if wide { 10 } else { 6 }) * dpi / 96;
    let colors = window.colors();
    let tone = mix(colors.canvas, colors.text, if wide { 55 } else { 42 });
    let dc = GetDC(hwnd);
    let brush = CreateSolidBrush(tone);
    let old_brush = SelectObject(dc, brush as _);
    let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let left = zone + (16 * dpi / 96 - width) / 2;
    RoundRect(dc, left, top, left + width + 1, top + length + 1, width, width);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush as _);
    ReleaseDC(hwnd, dc);
}

/// The scrollbar's own mouse handling; `Some` swallows the message.
unsafe fn editor_bar_message(window: &Window, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    match msg {
        WM_TIMER if wparam == BAR_TIMER => {
            KillTimer(hwnd, BAR_TIMER);
            if !editor_bar_visible(window) {
                invalidate_editor_bar(hwnd);
            }
            Some(0)
        }
        WM_LBUTTONDOWN => {
            let (zone, top, length, ..) = editor_bar(hwnd)?;
            if x < zone {
                return None;
            }
            let grab = if (top..top + length).contains(&y) { y - top } else { length / 2 };
            window.bar_drag.set(Some(grab));
            SetCapture(hwnd);
            editor_bar_drag(window, hwnd, y);
            Some(0)
        }
        WM_MOUSEMOVE => {
            if window.bar_drag.get().is_some() {
                editor_bar_drag(window, hwnd, y);
                return Some(0);
            }
            let over = editor_bar(hwnd).is_some_and(|(zone, ..)| x >= zone);
            if over != window.bar_hover.get() {
                window.bar_hover.set(over);
                if !over {
                    window.bar_seen.set(Some(std::time::Instant::now()));
                    SetTimer(hwnd, BAR_TIMER, BAR_HOLD_MS, None);
                }
                invalidate_editor_bar(hwnd);
            }
            over.then_some(0)
        }
        WM_LBUTTONUP if window.bar_drag.get().is_some() => {
            window.bar_drag.set(None);
            ReleaseCapture();
            window.bar_seen.set(Some(std::time::Instant::now()));
            SetTimer(hwnd, BAR_TIMER, BAR_HOLD_MS, None);
            invalidate_editor_bar(hwnd);
            Some(0)
        }
        WM_SETCURSOR => {
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            ScreenToClient(hwnd, &mut point);
            let over = window.fold_column(point.x)
                || window.bar_drag.get().is_some()
                || editor_bar(hwnd).is_some_and(|(zone, ..)| point.x >= zone);
            over.then(|| {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
                1
            })
        }
        _ => None,
    }
}

unsafe fn editor_bar_drag(window: &Window, hwnd: HWND, y: i32) {
    let Some((_, _, length, first, maximum, track)) = editor_bar(hwnd) else {
        return;
    };
    let grab = window.bar_drag.get().unwrap_or(length / 2);
    let inset = 6 * GetDpiForWindow(hwnd).max(96) as i32 / 96;
    let room = (track - length).max(1);
    let target = ((y - grab - inset).clamp(0, room) as isize * maximum + room as isize / 2) / room as isize;
    if target != first {
        SendMessageW(hwnd, EM_LINESCROLL, 0, target - first);
        SetTimer(GetParent(hwnd), LIVE_SCROLL_TIMER, 100, None);
    }
    invalidate_editor_bar(hwnd);
}

/// Source's text size in 96-dpi pixels (set with its format).
static SOURCE_PX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(24);

/// The numbers' font: GTK's gutter, the editor's monospace at 0.92 of its
/// size, never under 15 px; the caret's line is semibold.
unsafe fn gutter_font(hwnd: HWND, weight: i32) -> HFONT {
    let px = (SOURCE_PX.load(std::sync::atomic::Ordering::Relaxed) as f32 * 0.92).round().max(15.0) as u32;
    CreateFontW(
        -((px * GetDpiForWindow(hwnd).max(96) / 96) as i32),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        CLEARTYPE_NATURAL_QUALITY as u32,
        0,
        windows_sys::w!("JetBrains Mono"),
    )
}

unsafe fn editor_selection(edit: HWND) -> (usize, usize) {
    let (mut from, mut to) = (0u32, 0u32);
    SendMessageW(edit, EM_GETSEL, &mut from as *mut u32 as usize, &mut to as *mut u32 as isize);
    (from as usize, to as usize)
}

/// The text's rectangle as drawn: Rich Edit scales the insets it was given
/// by its zoom (see `layout`), and EM_GETRECT returns them as given, so the
/// gutter would otherwise paint over the first column below 100%.
unsafe fn editor_rect(edit: HWND) -> RECT {
    crate::live::drawn_rect(edit)
}

const FOLD_COLUMN: i32 = 22;

impl Window {
    fn gutter(&self) -> bool {
        self.source_loaded.get() && matches!(self.mode.get(), Mode::Source | Mode::Split)
    }

    unsafe fn show_folds(&self, previous: Mode) {
        if !self.gutter() {
            if matches!(previous, Mode::Source | Mode::Split) && self.folding.borrow().bodies().next().is_some() {
                let length = self.folding.borrow().length();
                self.apply_folds(Some(0..length));
            }
            return;
        }
        let (from, to) = editor_selection(self.source.get());
        let opening = self.folding.borrow().count() == 0;
        if opening {
            let units = self.source_units();
            let mut folds = crate::folding::Folding::new(&Self::decode_source(&units));
            folds.fold_long_fences(from);
            self.folding.replace(folds);
            self.fold_text.replace(units);
        }
        if opening || !matches!(previous, Mode::Source | Mode::Split) {
            self.unfold_selection(from, to);
            self.apply_folds(None);
        }
    }

    unsafe fn apply_folds(&self, clear: Option<std::ops::Range<usize>>) {
        let folds = self.folding.borrow();
        let bodies = folds.bodies().filter(|body| self.gutter() && clear.as_ref().is_none_or(|span| {
            body.start < span.end && span.start < body.end
        })).collect::<Vec<_>>();
        drop(folds);
        if clear.is_none() && bodies.is_empty() {
            return;
        }
        let Some(document) = self.text_document() else { return };
        let populating = self.populating.replace(true);
        crate::folding::format(&document, clear, bodies.into_iter());
        self.populating.set(populating);
        InvalidateRect(self.source.get(), null(), 0);
    }

    unsafe fn folds_changed(&self, units: Vec<u16>, replaced_all: bool) {
        if self.folding.borrow().count() == 0 {
            return;
        }
        let (from, to) = editor_selection(self.source.get());
        let before = self.fold_text.replace(units);
        let selection = self.before_edit.take();
        let replaced = replaced_all || !before.is_empty() && selection == Some((0, before.len()));
        let dirty = self.folding.borrow_mut().changed(
            &before, &self.fold_text.borrow(), selection.filter(|_| !replaced), from,
        );
        if self.gutter() {
            if replaced {
                // Replace All rewrites the formatting even on unchanged lines.
                let length = self.folding.borrow().length();
                self.apply_folds(Some(0..length));
            } else if let Some(span) = dirty {
                self.apply_folds(Some(span));
            }
            self.unfold_selection(from, to);
            self.invalidate_gutter();
        }
    }

    unsafe fn unfold_selection(&self, from: usize, to: usize) {
        for at in [from, to] {
            let changed = self.folding.borrow_mut().unfold_around(at);
            if let Some(span) = changed {
                self.apply_folds(Some(span));
            }
        }
    }

    unsafe fn invalidate_gutter(&self) {
        let edit = self.source.get();
        let mut rect = RECT::default();
        GetClientRect(edit, &mut rect);
        rect.right = editor_rect(edit).left;
        InvalidateRect(edit, &rect, 0);
    }

    unsafe fn fold_column(&self, x: i32) -> bool {
        if !self.gutter() {
            return false;
        }
        let edit = self.source.get();
        let width = editor_rect(edit).left;
        (width - self.scale(edit, FOLD_COLUMN)..width).contains(&x)
    }

    unsafe fn click_fold(&self, y: i32) {
        let edit = self.source.get();
        let format = editor_rect(edit);
        if y < format.top || y >= format.bottom {
            return;
        }
        let mut hit = None;
        self.gutter_rows(format, |line, top, height| {
            if (top..top + height).contains(&y) {
                hit = Some(line);
            }
        });
        let Some(line) = hit else { return };
        let Some(body) = self.folding.borrow_mut().toggle(line) else { return };
        let (from, to) = editor_selection(edit);
        if self.folding.borrow().hidden(from) || self.folding.borrow().hidden(to) {
            let end = body.start - 1;
            SendMessageW(edit, EM_SETSEL, end, end as isize);
        }
        self.apply_folds(Some(body));
    }

    unsafe fn gutter_width(&self, edit: HWND) -> i32 {
        if !self.gutter() {
            return 0;
        }
        if !self.session.borrow().preferences.line_numbers {
            self.gutter_digits.set(0);
            return self.scale(edit, 12 + FOLD_COLUMN);
        }
        let digits = self.folding.borrow().count().to_string().len().max(2);
        self.gutter_digits.set(digits);
        let dc = GetDC(edit);
        let font = gutter_font(edit, 400);
        let old = SelectObject(dc, font as _);
        let mut size = SIZE::default();
        GetTextExtentPoint32W(dc, wide(&"8".repeat(digits)).as_ptr(), digits as i32, &mut size);
        SelectObject(dc, old);
        DeleteObject(font as _);
        ReleaseDC(edit, dc);
        self.scale(edit, 16 + 10 + FOLD_COLUMN) + size.cx
    }

    /// Painting and hit testing share the first display row of each logical
    /// line. Skip entire hidden sections, even when RichEdit reports their
    /// first character as the beginning of the next display row.
    unsafe fn gutter_rows(&self, format: RECT, mut visit: impl FnMut(usize, i32, i32)) {
        let edit = self.source.get();
        let folds = self.folding.borrow();
        let mut line = folds.line_of(visible_character(edit) as usize);
        let top_of = |index: usize| {
            let mut point = POINTL::default();
            SendMessageW(edit, EM_POSFROMCHAR_PT, &mut point as *mut POINTL as usize, index as isize);
            point.y
        };
        let mut height = self.scale(edit, 18);
        while line < folds.count() {
            let at = folds.start(line);
            if let Some(body) = folds.hiding(at) {
                line = folds.line_of(body.end).max(line + 1);
                continue;
            }
            let y = top_of(at);
            if y >= format.bottom {
                break;
            }
            let display = SendMessageW(edit, EM_EXLINEFROMCHAR, 0, at as isize);
            let next = SendMessageW(edit, EM_LINEINDEX, (display + 1) as usize, 0);
            if next > at as isize {
                let next = next as usize;
                let bottom = top_of(folds.hiding(next).map_or(next, |body| body.end));
                if bottom > y {
                    height = bottom - y;
                }
            }
            if y + height > format.top {
                visit(line, y, height);
            }
            line += 1;
        }
    }
}

unsafe fn paint_line_numbers(window: &Window, hwnd: HWND) {
    if !window.gutter() {
        return;
    }
    let numbers = window.session.borrow().preferences.line_numbers;
    let digits = if numbers { window.folding.borrow().count().to_string().len().max(2) } else { 0 };
    if digits != window.gutter_digits.get() {
        window.layout(GetParent(hwnd));
        return;
    }
    let format = editor_rect(hwnd);
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let folds = window.folding.borrow();
    let colors = window.colors();
    let dc = GetDC(hwnd);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, format.top, format.left, format.bottom);
    let mut rows = Vec::new();
    window.gutter_rows(format, |line, y, height| rows.push((line, y, height)));
    // The same antialiased paths and GDI transfer as the rest of the chrome.
    let gutter = RECT { left: 0, right: format.left, ..format };
    let _ = chrome::Canvas::default().paint(dc, gutter, colors.canvas, |canvas| {
        for &(line, y, height) in &rows {
            if folds.arrow(line) {
                let cx = format.left as f32 - 16.0 * scale;
                let cy = y as f32 + height as f32 / 2.0 + 3.0 * scale;
                canvas.chevron(cx, cy, scale, folds.folded(line), colors.muted);
            }
        }
    });
    if numbers {
        // One quiet colour for every number, the caret's line too, as GTK's
        // and the Mac's gutters.
        let font = gutter_font(hwnd, 400);
        let old = SelectObject(dc, font as _);
        SetTextColor(dc, colors.muted);
        SetBkMode(dc, TRANSPARENT as _);
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut metrics);
        let right = format.left - window.scale(hwnd, 32);
        for (line, y, height) in rows {
            let label = wide(&(line + 1).to_string());
            let mut rect = RECT { left: 0, top: y + (height - metrics.tmHeight) / 2, right, bottom: y + height };
            DrawTextW(dc, label.as_ptr(), -1, &mut rect, DT_RIGHT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX);
        }
        SelectObject(dc, old);
        DeleteObject(font as _);
    }
    RestoreDC(dc, saved);
    ReleaseDC(hwnd, dc);
}

/// After the editor handled a message: draw the thumb over a fresh paint,
/// and show it for a moment whenever the view moved.
unsafe fn editor_bar_after(window: &Window, hwnd: HWND, msg: u32) {
    if msg == WM_PAINT {
        paint_line_numbers(window, hwnd);
        paint_editor_bar(window, hwnd);
        return;
    }
    if matches!(msg, WM_KEYDOWN | WM_CHAR) && window.session.borrow().preferences.typewriter {
        typewriter(hwnd);
    }
    if !matches!(
        msg,
        WM_MOUSEWHEEL | WM_KEYDOWN | WM_CHAR | WM_VSCROLL | WM_SIZE | WM_MOUSEMOVE | WM_SETTEXT
            | EM_LINESCROLL | EM_SCROLLCARET | EM_SETSEL | EM_EXSETSEL_BAR | EM_SETSCROLLPOS_BAR | EM_REPLACESEL
    ) {
        return;
    }
    // The scroll position, not the first line: inside a tall line (a chart,
    // a table) a wheel notch moves the view without changing the line, and
    // Rich Edit's pixel copy would carry the old thumb along with it.
    let mut at = POINT::default();
    SendMessageW(hwnd, EM_GETSCROLLPOS_SYNC, 0, (&mut at as *mut POINT) as isize);
    let first = at.y as isize;
    if first != window.bar_line.get() {
        window.bar_line.set(first);
        window.bar_seen.set(Some(std::time::Instant::now()));
        SetTimer(hwnd, BAR_TIMER, BAR_HOLD_MS, None);
        invalidate_editor_bar(hwnd);
    }
}

/// Scroll an editor by a wheel's `delta` (120 a notch): 96 DIP a notch, as
/// Read, and a touchpad's small deltas in proportion.
unsafe fn editor_wheel(hwnd: HWND, delta: i16) {
    let dpi = GetDpiForWindow(hwnd).max(96) as f32;
    let step = (-f32::from(delta) / 120.0 * 96.0 * dpi / 96.0).round() as i32;
    if step == 0 {
        return;
    }
    let mut at = POINT::default();
    SendMessageW(hwnd, EM_GETSCROLLPOS_SYNC, 0, (&mut at as *mut POINT) as isize);
    at.y = (at.y + step).max(0);
    SendMessageW(hwnd, EM_SETSCROLLPOS_BAR, 0, (&mut at as *mut POINT) as isize);
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    state: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(edit_proc), id);
    } else if msg == WM_DROPFILES {
        let window = &*(state as *const Window);
        window.drop_files(wparam as HDROP);
        return 0;
    } else if msg == WM_PASTE {
        let window = &*(state as *const Window);
        if !window.paste() {
            SendMessageW(hwnd, EM_PASTESPECIAL, CF_UNICODETEXT as usize, 0);
        }
        return 0;
    }
    let window = &*(state as *const Window);
    match msg {
        read_surface::EMBED_HEIGHT => {
            window.embed_height(wparam as HWND, lparam as i32);
            return 0;
        }
        read_surface::EMBED_CLICK => {
            window.embed_click(wparam as HWND);
            return 0;
        }
        read_surface::TABLE_TOOL => {
            window.table_tool(GetParent(hwnd), wparam as HWND, lparam);
            return 0;
        }
        read_surface::EMBED_STEP => {
            window.embed_step(GetParent(hwnd), wparam as HWND, lparam);
            return 0;
        }
        read_surface::EMBED_MEDIA => {
            window.embed_media(GetParent(hwnd), wparam as HWND, lparam as usize);
            return 0;
        }
        // An embedded surface's link (Ctrl+click), for the window to open.
        read_surface::READER_LINK => {
            PostMessageW(GetParent(hwnd), read_surface::READER_LINK, 0, 0);
            return 0;
        }
        FIND_DOCUMENT_READY | READER_MENU | READER_MEDIA | READER_STEP | READER_RUN => return 0,
        _ => {}
    }
    if window.gutter() && !window.populating.get() {
        if msg == WM_LBUTTONDOWN && window.fold_column((lparam & 0xffff) as i16 as i32) {
            window.click_fold((lparam >> 16) as i16 as i32);
            return 0;
        }
        // Reveal programmatic jumps and Find before RichEdit can adjust a
        // selection that would land inside a hidden paragraph.
        if msg == EM_SETSEL && wparam != usize::MAX && lparam >= 0 {
            window.unfold_selection(wparam, lparam as usize);
        }
    }
    if let Some(result) = editor_bar_message(window, hwnd, msg, wparam, lparam) {
        return result;
    }
    if msg == WM_LBUTTONDOWN
        && window.live_click(
            hwnd,
            (lparam & 0xffff) as i16 as i32,
            ((lparam >> 16) & 0xffff) as i16 as i32,
            wparam & 0x0008 != 0 && modifiers() == Modifiers::Ctrl,
        )
    {
        return 0;
    }
    let editing = (msg == EM_REPLACESEL
        || msg == WM_CHAR && (wparam >= 32 || matches!(wparam, 8 | 9 | 13))
        || msg == WM_KEYDOWN && wparam == 0x2e)
        && !window.populating.get() && window.folding.borrow().count() != 0;
    if editing {
        window.before_edit.set(Some(editor_selection(hwnd)));
    }
    // Rich Edit only scrolls for the wheel with its own scroll bar, which the
    // drawn one replaced (20d222c9): scroll it here, as far a notch as Read.
    let result = if msg == WM_MOUSEWHEEL && wparam & 0x0008 == 0 {
        editor_wheel(hwnd, (wparam >> 16) as u16 as i16);
        0
    } else {
        DefSubclassProc(hwnd, msg, wparam, lparam)
    };
    if editing {
        window.before_edit.set(None);
    }
    if window.mode.get() == Mode::Live && !window.populating.get() {
        if matches!(
            msg,
            WM_MOUSEWHEEL | WM_VSCROLL | WM_KEYDOWN | WM_CHAR | WM_SIZE | WM_TIMER | WM_SETTEXT | WM_PASTE | WM_UNDO
                | EM_UNDO | EM_REDO | EM_SETRECTNP | EM_LINESCROLL | EM_SCROLLCARET | EM_SETSCROLLPOS_BAR | EM_REPLACESEL
                | WM_LBUTTONUP
        ) || (msg == WM_MOUSEMOVE && wparam & 1 != 0)
        {
            window.place_embeds();
        }
        // Rules, bullets and task boxes over a fresh paint, and again after
        // typing, which Rich Edit draws straight to the screen.
        if matches!(msg, WM_PAINT | WM_CHAR | WM_KEYDOWN | WM_MOUSEWHEEL | WM_VSCROLL | EM_REPLACESEL) {
            if let (Ok(live), Ok(mut art)) = (window.live.try_borrow(), window.live_art.try_borrow_mut()) {
                if let Some(projection) = live.as_ref() {
                    projection.paint(hwnd, &mut art);
                }
            }
        }
    }
    editor_bar_after(window, hwnd, msg);
    if window.mode.get() == Mode::Split && hwnd == window.source.get() {
        // Input in the source makes it lead Split's scrolling; the reader
        // follows whenever the source's view moves.
        if matches!(msg, WM_MOUSEWHEEL | WM_KEYDOWN | WM_CHAR | WM_LBUTTONDOWN | WM_VSCROLL) {
            window.split_reader_leads.set(false);
        }
        let moves = matches!(
            msg,
            WM_MOUSEWHEEL | WM_VSCROLL | WM_KEYDOWN | WM_CHAR | WM_SIZE | WM_TIMER | WM_MOUSEMOVE | WM_LBUTTONUP
                | EM_LINESCROLL | EM_SCROLLCARET | EM_REPLACESEL | WM_PASTE | WM_UNDO | EM_UNDO | EM_REDO
        );
        if moves && !window.split_reader_leads.get() && !window.split_busy.get() && !window.populating.get() {
            let mut at = POINT::default();
            SendMessageW(hwnd, EM_GETSCROLLPOS_SYNC, 0, (&mut at as *mut POINT) as isize);
            if at.y != window.split_source_y.get() {
                window.split_follow(false);
            }
        }
    }
    if matches!(msg, WM_MOUSEWHEEL | WM_VSCROLL) || (msg == WM_KEYDOWN && matches!(wparam as u16, 0x21..=0x28)) {
        let window = &*(state as *const Window);
        if matches!(window.mode.get(), Mode::Live | Mode::Source | Mode::Split) {
            SetTimer(GetParent(hwnd), LIVE_SCROLL_TIMER, 100, None);
        }
    }
    result
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let setup = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, setup.lpCreateParams as isize);
    }
    let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    match msg {
        WM_CREATE => {
            crate::media::WINDOW.store(hwnd as usize, std::sync::atomic::Ordering::Relaxed);
            if !window.add_controls(hwnd, (*(lparam as *const CREATESTRUCTW)).hInstance) {
                return -1;
            }
            window.layout(hwnd);
        }
        WM_SIZE => {
            window.layout(hwnd);
            InvalidateRect(GetDlgItem(hwnd, MAXIMIZE as i32), null(), 0);
        }
        // The toolbar row is the title bar: the client area takes the
        // caption, and the side and bottom frames stay the system's.
        WM_NCCALCSIZE if wparam != 0 => {
            if window.fullscreen.get().is_some() {
                return 0;
            }
            let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
            let top = params.rgrc[0].top;
            let result = DefWindowProcW(hwnd, msg, wparam, lparam);
            if result != 0 {
                return result;
            }
            params.rgrc[0].top = top
                + if IsZoomed(hwnd) != 0 {
                    frame_border(hwnd)
                } else {
                    0
                };
            return 0;
        }
        WM_NCHITTEST if window.fullscreen.get().is_none() => {
            let hit = DefWindowProcW(hwnd, msg, wparam, lparam);
            if hit != HTCLIENT as isize {
                return hit;
            }
            let mut point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut point);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let border = frame_border(hwnd);
            if IsZoomed(hwnd) == 0 && point.y < border {
                return if point.x < border * 2 {
                    HTTOPLEFT
                } else if point.x >= client.right - border * 2 {
                    HTTOPRIGHT
                } else {
                    HTTOP
                } as isize;
            }
            // Maximize answers as the system's own button, so Windows 11
            // offers its snap layouts on hover.
            let mut button = RECT::default();
            GetWindowRect(GetDlgItem(hwnd, MAXIMIZE as i32), &mut button);
            let mut screen = point;
            ClientToScreen(hwnd, &mut screen);
            if PtInRect(&button, screen) != 0 {
                return HTMAXBUTTON as isize;
            }
            if point.y < window.scale(hwnd, 64) {
                return HTCAPTION as isize;
            }
            return HTCLIENT as isize;
        }
        WM_NCMOUSEMOVE => {
            let over = if wparam == HTMAXBUTTON as usize {
                MAXIMIZE
            } else {
                0
            };
            window.hover(hwnd, over);
            if over != 0 {
                let mut track = windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT,
                    >() as u32,
                    dwFlags: windows_sys::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE
                        | windows_sys::Win32::UI::Input::KeyboardAndMouse::TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut track);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_NCMOUSELEAVE => {
            if window.hovered.get() == MAXIMIZE {
                window.hover(hwnd, 0);
            }
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam == HTMAXBUTTON as usize => return 0,
        WM_NCLBUTTONUP if wparam == HTMAXBUTTON as usize => {
            ShowWindow(
                hwnd,
                if IsZoomed(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
            return 0;
        }
        WM_LBUTTONDOWN if in_rect(window.split_handle.get(), lparam) => {
            window.split_drag.set(true);
            SetCapture(hwnd);
            let handle = window.split_handle.get();
            InvalidateRect(hwnd, &handle, 1);
            return 0;
        }
        WM_MOUSEMOVE if window.split_drag.get() => {
            let x = (lparam & 0xffff) as i16 as i32;
            let (left, width) = window.split_span.get();
            if width > 0 {
                window.split_ratio.set(((x - left) as f32 / width as f32).clamp(0.2, 0.8));
                window.layout(hwnd);
            }
            return 0;
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED if window.split_drag.get() => {
            window.split_drag.set(false);
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
            let handle = window.split_handle.get();
            InvalidateRect(hwnd, &handle, 1);
            return 0;
        }
        WM_SETCURSOR if window.split_drag.get() || {
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            ScreenToClient(hwnd, &mut point);
            let handle = window.split_handle.get();
            (handle.left..handle.right).contains(&point.x) && (handle.top..handle.bottom).contains(&point.y)
        } => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            return 1;
        }
        WM_MOUSEMOVE => {
            if window.hovered.get() != 0 {
                window.hover(hwnd, 0);
            }
        }
        WM_TIMER if wparam == STUDY_TIMER => {
            KillTimer(hwnd, STUDY_TIMER);
            if !window.over_study() {
                window.show_study(hwnd, false);
            }
        }
        WM_TIMER if wparam == STUDY_SLIDE_TIMER => window.slide_study(hwnd),
        WM_TIMER if wparam == MODE_TIMER => window.pop_mode(hwnd),
        WM_TIMER if wparam == SIDEBAR_TIMER => window.sidebar_frame(hwnd),
        WM_TIMER if wparam == FIND_TIMER => window.find_frame(hwnd),
        WM_TIMER if wparam == SIDEBAR_POP_TIMER => {
            if window.sidebar_pop.get().is_none() || window.sidebar_icon_settled() {
                window.sidebar_pop.set(None);
                KillTimer(hwnd, SIDEBAR_POP_TIMER);
            }
            InvalidateRect(GetDlgItem(hwnd, SIDEBAR as i32), null(), 0);
        }
        WM_ACTIVATE => {
            if wparam & 0xffff == 0 {
                window.hide_link_tip(hwnd);
            }
            InvalidateRect(window.reader.get(), null(), 0);
            if wparam & 0xffff != 0 {
                window.check_disk(hwnd);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_SYSCOLORCHANGE | WM_SETTINGCHANGE => {
            window.apply_theme(hwnd);
            if matches!(window.mode.get(), Mode::Read | Mode::Split) {
                window.render();
            }
        }
        TREE_READY => window.show_workspace(),
        WORKSPACE_HEADING => {
            if let Some(id) = sidebar::heading(window.tree.get(), wparam) {
                window.reveal_heading(hwnd, &id);
            }
        }
        WORKSPACE_CHOOSE => {
            if let Some(path) = choose_workspace(hwnd) {
                window.change_workspace(path);
                window.layout(hwnd);
                window.refresh_workspace(hwnd);
            }
        }
        WM_TIMER if wparam == OUTLINE_TIMER => {
            KillTimer(hwnd, OUTLINE_TIMER);
            window.refresh_outline(false);
        }
        WORKSPACE_OPEN => {
            if let Some(path) = sidebar::path(window.tree.get(), wparam) {
                window.open(hwnd, path);
            }
        }
        EXPORT_DONE => window.finish_export(hwnd),
        YOUTUBE_TITLE if lparam != 0 => {
            let (card, updated) = *Box::from_raw(lparam as *mut (String, String));
            window.retitle_card(&card, updated);
        }
        services::SERVICE_TASK if lparam != 0 => services::task(hwnd, lparam),
        WM_TIMER if wparam == services::SERVICE_TIMER => services::timer(hwnd),
        WM_GETMINMAXINFO if lparam != 0 => {
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize.x = window.scale(hwnd, 945);
            info.ptMinTrackSize.y = window.scale(hwnd, 390);
        }
        WM_DPICHANGED => {
            window.refresh_font(hwnd);
            let rect = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        WM_ERASEBKGND => {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            let colors = window.colors();
            let brush = CreateSolidBrush(colors.canvas);
            FillRect(wparam as HDC, &rect, brush);
            DeleteObject(brush);
            if window.fullscreen.get().is_none() {
                let chrome = RECT {
                    bottom: window.scale(hwnd, 184),
                    ..rect
                };
                let brush = CreateSolidBrush(colors.surface_low);
                FillRect(wparam as HDC, &chrome, brush);
                DeleteObject(brush);
                let band = RECT {
                    top: window.scale(hwnd, 68),
                    bottom: window.scale(hwnd, 116),
                    ..rect
                };
                let brush = CreateSolidBrush(colors.tabs);
                FillRect(wparam as HDC, &band, brush);
                DeleteObject(brush);
                let divider = RECT {
                    top: chrome.bottom - window.scale(hwnd, 1),
                    ..chrome
                };
                let line = CreateSolidBrush(mix(colors.surface_low, colors.outline, 40));
                FillRect(wparam as HDC, &divider, line);
                // GTK's workspace drawer: the chrome's surface from the
                // window's edge, closed off from the page by a line.
                if window.sidebar_open.get() {
                    let width = window.scale(hwnd, SIDEBAR_WIDTH);
                    let panel = RECT { top: chrome.bottom, right: width - 1, ..rect };
                    let brush = CreateSolidBrush(colors.surface_low);
                    FillRect(wparam as HDC, &panel, brush);
                    DeleteObject(brush);
                    let edge = RECT { top: chrome.bottom, left: width - 1, right: width, ..rect };
                    FillRect(wparam as HDC, &edge, line);
                }
                DeleteObject(line);
            }
            // GTK's Split divider: one line down the middle of the gutter.
            let handle = window.split_handle.get();
            if handle.right > handle.left {
                let mid = (handle.left + handle.right) / 2;
                let rule = RECT { left: mid, right: mid + window.scale(hwnd, 1).max(1), ..handle };
                let brush = CreateSolidBrush(if window.split_drag.get() {
                    window.colors().accent
                } else {
                    mix(window.colors().canvas, window.colors().outline, 60)
                });
                FillRect(wparam as HDC, &rule, brush);
                DeleteObject(brush);
            }
            window.paint_find(hwnd, wparam as HDC);
            return 1;
        }
        WM_NOTIFY if lparam != 0 => {
            let header = &*(lparam as *const NMHDR);
            if header.idFrom == EDIT && header.code == 0x0702 && !window.populating.get() {
                if window.gutter() && window.before_edit.get().is_none() {
                    let (start, end) = editor_selection(window.source.get());
                    window.unfold_selection(start, end);
                    window.invalidate_gutter();
                }
                if matches!(window.mode.get(), Mode::Source | Mode::Split) {
                    InvalidateRect(window.status.get(), null(), 0);
                }
                window.highlight_reader();
                if matches!(window.mode.get(), Mode::Live | Mode::Source | Mode::Split) && !window.live_needs_parse.get() {
                    window.refresh_live(false);
                }
            }
        }
        WM_DRAWITEM if lparam != 0 => {
            window.draw_button(&*(lparam as *const DRAWITEMSTRUCT));
            return 1;
        }
        FIND_DOCUMENT_READY => {
            window.update_find(hwnd, 0);
            // A new render lays the reader out again: line it up with the source.
            if !window.split_reader_leads.get() {
                window.split_source_y.set(i32::MIN);
                window.split_follow(false);
            }
        }
        READER_MENU => window.reader_menu(hwnd, lparam),
        read_surface::READER_LINK => {
            // A note link opens in Reze; a web or mail link in its app.
            let target = read_surface::CLICKED_LINK.lock().ok().and_then(|mut slot| slot.take());
            if let Some(target) = target {
                let note = window.note_for_link(&target);
                if let Some(note) = note {
                    window.follow_note(hwnd, note, target.split_once('#').map(|(_, fragment)| fragment));
                } else if matches!(
                    smd_document::links::classify(&target),
                    smd_document::links::Link::Web(_) | smd_document::links::Link::Mail(_)
                ) {
                    windows_sys::Win32::UI::Shell::ShellExecuteW(
                        hwnd,
                        windows_sys::w!("open"),
                        wide(&target).as_ptr(),
                        null(),
                        null(),
                        windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                    );
                }
            }
        }
        read_surface::READER_HOVER => {
            let link = read_surface::HOVERED_LINK.lock().ok().and_then(|mut slot| slot.take());
            window.hover_link(hwnd, link);
        }
        WM_TIMER if wparam == LINK_TIP_TIMER => window.show_link_tip(hwnd),
        read_surface::READER_INPUT => window.split_reader_leads.set(true),
        read_surface::READER_SCROLLED => {
            if window.split_reader_leads.get() {
                window.split_follow(true);
            }
        }
        read_surface::READER_SOURCE => window.split_click(wparam),
        read_surface::READER_TASK => window.tick_task(wparam),
        READER_MEDIA => window.view_media(hwnd, wparam),
        read_surface::TABLE_TOOL => window.table_tool(hwnd, wparam as HWND, lparam),
        READER_STEP => window.step_action(hwnd, wparam, lparam),
        READER_RUN => window.run_cell(hwnd, wparam),
        crate::media::WEB_READY => {
            *window.live_art.borrow_mut() = Default::default();
            window.live_embeds.borrow_mut().invalidate_images();
            match window.mode.get() {
                Mode::Live => window.refresh_live(true),
                Mode::Read | Mode::Split => window.render(),
                _ => {}
            }
        }
        crate::live_art::READY => {
            let news = window.live_art.borrow_mut().receive();
            if news && matches!(window.mode.get(), Mode::Live) {
                window.refresh_live(true);
            }
        }
        CELL_DONE if lparam != 0 => {
            let (key, view) = *Box::from_raw(lparam as *mut (u64, crate::python::CellView));
            window.cell_runs.borrow_mut().remove(&key);
            window.cells.borrow_mut().insert(key, view);
            if matches!(window.mode.get(), Mode::Read | Mode::Split) {
                window.render();
            }
        }
        message if message == crate::text_field::accent_message() => {
            return (window.colors().accent as isize) | (1 << 32);
        }
        WM_CTLCOLOREDIT
            if lparam as HWND == GetDlgItem(hwnd, FIND_ENTRY as i32)
                || lparam as HWND == GetDlgItem(hwnd, REPLACE_ENTRY as i32) =>
        {
            let colors = window.colors();
            SetTextColor(wparam as HDC, colors.text);
            SetBkColor(wparam as HDC, find_field(&colors));
            return window.find_background.get() as isize;
        }
        WM_COMMAND => match (wparam & 0xffff, wparam >> 16) {
            (FIND, 0) => window.open_find(hwnd),
            // Ctrl+H: find with the replace field ready (Live, Source, Split).
            (REPLACE_OPEN, 0) => {
                window.replace_shown.set(true);
                window.open_find(hwnd);
                // The replace field, once there is something to find.
                if matches!(window.mode.get(), Mode::Live | Mode::Source | Mode::Split)
                    && GetWindowTextLengthW(GetDlgItem(hwnd, FIND_ENTRY as i32)) > 0
                {
                    let field = GetDlgItem(hwnd, REPLACE_ENTRY as i32);
                    SetFocus(field);
                    SendMessageW(field, EM_SETSEL, 0, -1);
                }
            }
            (FIND_CLOSE, 0) => window.close_find(hwnd),
            (REPLACE_ONE, 0) => window.replace_found(hwnd, false),
            (REPLACE_ALL, 0) => window.replace_found(hwnd, true),
            (id @ (FIND_CASE | FIND_WORD | FIND_REGEX), 0) => {
                let mut options = window.find_options.get();
                match id {
                    FIND_CASE => options.case = !options.case,
                    FIND_WORD => options.word = !options.word,
                    _ => options.regex = !options.regex,
                }
                window.find_options.set(options);
                window.layout(hwnd);
                InvalidateRect(GetDlgItem(hwnd, id as i32), null(), 0);
                window.update_find(hwnd, 0);
            }
            (FIND_NEXT, 0) => window.update_find(hwnd, 1),
            (FIND_PREVIOUS, 0) => window.update_find(hwnd, -1),
            (FIND_ENTRY | REPLACE_ENTRY, 0x0100 | 0x0200) => {
                // Focus moves the accent outline between the fields.
                let band = window.find_rects.get()[0];
                InvalidateRect(hwnd, &band, 1);
            }
            (REPLACE_TOGGLE, 0) => {
                let editing = matches!(window.mode.get(), Mode::Live | Mode::Source | Mode::Split);
                if !editing {
                    // Replace edits the Markdown: take the person to it, row open.
                    window.replace_shown.set(true);
                    window.show_mode(hwnd, Mode::Source);
                } else {
                    window.replace_shown.set(!window.replace_shown.get());
                }
                window.layout(hwnd);
                let field = if window.replace_shown.get() { REPLACE_ENTRY } else { FIND_ENTRY };
                SetFocus(GetDlgItem(hwnd, field as i32));
            }
            (FIND_ENTRY, notification) if notification == EN_CHANGE as usize => {
                window.update_find(hwnd, 0)
            }
            (OPEN, 0) => {
                if let Some(path) = choose_file(hwnd, false) {
                    window.open(hwnd, path);
                }
            }
            (SETTINGS, 0) => window.show_settings(hwnd),
            // GTK's Export opens the "Export note" dialog directly.
            (EXPORT_MENU, 0) => window.begin_export(hwnd, PDF),
            (RECENT | MORE, 0) => {
                let command = window.popup(hwnd, wparam & 0xffff);
                if command != 0 {
                    SendMessageW(hwnd, WM_COMMAND, command, 0);
                }
            }
            (COMMANDS, 0) => window.quick_switcher(hwnd),
            (LIGHT | DARK | RESET_SEED, 0) => {
                let command = wparam & 0xffff;
                if command == RESET_SEED {
                    window.session.borrow_mut().seed = None;
                } else {
                    window.session.borrow_mut().theme = Some(if command == DARK {
                        Theme::Dark
                    } else {
                        Theme::Light
                    });
                }
                window.apply_theme(hwnd);
                window.show_mode(hwnd, window.mode.get());
            }
            (SEED, 0) => window.show_settings(hwnd),
            (PDF | THEMED_PDF | OBSIDIAN | PORTABLE, 0) => window.begin_export(hwnd, wparam & 0xffff),
            (SEARCH_FOLDER, 0) => window.search_folder(hwnd),
            (NEW_WINDOW, 0) => {
                // A second Reze window, as GTK's New window: its own process.
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--new-window").spawn();
                }
            }
            (WORDS, 0) => {
                let text = window.source_text();
                let words = text
                    .split_whitespace()
                    .filter(|word| word.chars().any(char::is_alphanumeric))
                    .count();
                let characters = text.chars().filter(|ch| !matches!(ch, '\r' | '\n')).count();
                let minutes = words.div_ceil(200);
                message(
                    hwnd,
                    &format!("{words} words · {characters} characters · {minutes} min read"),
                    MB_OK,
                );
            }
            (REPAIR, 0) => window.repair_math(hwnd),
            (PRESENT_STEPS, 0) => window.present_steps(hwnd),
            (VIEW_MEDIA, 0) => window.view_media(hwnd, 0),
            (AGENTS, 0) => window.agents(hwnd),
            (SAVE_AS, 0) => {
                window.save(hwnd, true);
            }
            (action @ (UNDO | REDO), 0) => {
                if window.source_loaded.get()
                    && window.undo_redo(action == UNDO)
                    && window.mode.get() == Mode::Read
                {
                    window.render();
                }
            }
            (CLEAR_RECENT, 0) => window.session.borrow_mut().recent.clear(),
            (id @ RECENT_FIRST..=211, 0) => {
                let path = window
                    .session
                    .borrow()
                    .recent
                    .get(id - RECENT_FIRST)
                    .cloned();
                if let Some(path) = path {
                    window.open(hwnd, path);
                }
            }
            (SIDEBAR, 0) => {
                // The icon slides from where it is now (a reversal mid-slide
                // covers only what is left); Reduce motion switches at once.
                window.sidebar_icon_from.set(window.sidebar_icon_shown());
                if !window.session.borrow().preferences.reduce_motion {
                    window.sidebar_pop.set(Some(std::time::Instant::now()));
                    SetTimer(hwnd, SIDEBAR_POP_TIMER, 16, None);
                } else {
                    window.sidebar_pop.set(None);
                }
                window.sidebar_open.set(!window.sidebar_open.get());
                if window.session.borrow().workspace.is_none() {
                    sidebar::prefer_contents(window.tree.get());
                }
                window.slide_sidebar(hwnd);
                window.layout(hwnd);
                // The drawer's panel and line are the window's own paint.
                InvalidateRect(hwnd, null(), 1);
            }
            (SHARE, 0) => {
                let menu_anchor = SHARE;
                let mut rect = RECT::default();
                GetWindowRect(GetDlgItem(hwnd, menu_anchor as i32), &mut rect);
                let colors = window.colors();
                let command = menu::show(
                    hwnd,
                    rect,
                    &[
                        menu::Item::new(THEMED_PDF, "Save a shareable PDF…"),
                        menu::Item::new(OBSIDIAN, "Save an Obsidian ZIP…"),
                        menu::Item::new(PORTABLE, "Prepare share copy"),
                    ],
                    menu::Style {
                        background: colors.surface,
                        selected: mix(colors.surface, colors.accent, 18),
                        ink: colors.text,
                        font: window.font.get(),
                    },
                );
                if command != 0 {
                    window.sharing.replace(Some(None));
                    window.begin_export(hwnd, command);
                    if !window.exporting.get() {
                        window.sharing.replace(None);
                    }
                }
            }
            (command @ (STATUS_TYPEWRITER | STATUS_WRAP), 0) => {
                {
                    let mut session = window.session.borrow_mut();
                    let preferences = &mut session.preferences;
                    if command == STATUS_WRAP {
                        preferences.source_wrap = !preferences.source_wrap;
                    } else {
                        preferences.typewriter = !preferences.typewriter;
                    }
                }
                window.apply_wrap();
                InvalidateRect(window.status.get(), null(), 0);
            }
            (CENTER_LOCK, 0) => {
                let mut session = window.session.borrow_mut();
                session.center_lock = Some(!session.center_lock.unwrap_or(true));
                drop(session);
                window.apply_zoom();
                InvalidateRect(GetDlgItem(hwnd, CENTER_LOCK as i32), null(), 0);
            }
            (WORKSPACE, 0) => {
                if let Some(path) = choose_workspace(hwnd) {
                    window.sidebar_open.set(true);
                    window.change_workspace(path);
                    window.layout(hwnd);
                    InvalidateRect(hwnd, null(), 1);
                    window.refresh_workspace(hwnd);
                }
            }
            (id @ (ZOOM_IN | ZOOM_OUT | ZOOM_RESET), 0) => window.change_zoom(id),
            (FULLSCREEN, 0) => window.toggle_fullscreen(hwnd),
            (MINIMIZE, 0) => {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
            (MAXIMIZE, 0) => {
                ShowWindow(
                    hwnd,
                    if IsZoomed(hwnd) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            (CLOSE_WINDOW, 0) => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            (LIVE, 0) => window.show_mode(hwnd, Mode::Live),
            (READ, 0) => window.show_mode(hwnd, Mode::Read),
            (SOURCE, 0) => window.show_mode(hwnd, Mode::Source),
            (SPLIT, 0) => window.show_mode(hwnd, Mode::Split),
            (SAVE, 0) => {
                window.save(hwnd, false);
            }
            (CLOSE_TAB, 0) => window.close_tab(hwnd),
            (REOPEN_TAB, 0) => window.reopen_closed(hwnd),
            (INSERT_MEDIA, 0) => window.insert_media(hwnd),
            (NEW_TAB, 0) => window.new_tab(hwnd),
            (command @ (MOVE_TAB_LEFT | MOVE_TAB_RIGHT), 0) => {
                // The others keep their order; only the current tab's place changes.
                let count = window.inactive.borrow().len() + 1;
                let at = window.active.get();
                let to = if command == MOVE_TAB_LEFT { at.checked_sub(1) } else { (at + 1 < count).then_some(at + 1) };
                if let Some(to) = to {
                    window.active.set(to);
                    window.refresh_tabs(hwnd);
                    let _ = window.persist();
                }
            }
            (command @ (NEXT_TAB | PREVIOUS_TAB), 0) => {
                let count = window.inactive.borrow().len() + 1;
                let step = if command == NEXT_TAB { 1 } else { count - 1 };
                window.select(hwnd, (window.active.get() + step) % count);
            }
            (EDIT, notification)
                if notification == EN_CHANGE as usize && !window.populating.get() =>
            {
                let mut caret = 0u32;
                SendMessageW(window.source.get(), EM_GETSEL, &mut caret as *mut u32 as usize, 0);
                window.hang_paragraphs(Some(caret as usize));
                // Typed text would take a match's wash; it returns on the next search.
                window.wash_source(&[], None);
                window.text_changed(hwnd, false);
                if window.sidebar_open.get() {
                    SetTimer(hwnd, OUTLINE_TIMER, 400, None);
                }
                if window.mode.get() == Mode::Split {
                    KillTimer(hwnd, 1);
                    SetTimer(hwnd, 1, 140, None);
                }
                if matches!(window.mode.get(), Mode::Live | Mode::Source | Mode::Split) {
                    window.live_needs_parse.set(true);
                    KillTimer(hwnd, LIVE_TIMER);
                    SetTimer(hwnd, LIVE_TIMER, 90, None);
                }
            }
            _ => {}
        },
        WM_TIMER if wparam == DRAFT_TIMER => {
            KillTimer(hwnd, DRAFT_TIMER);
            window.settle();
            let _ = window.persist();
        }
        WM_TIMER if wparam == AUTOSAVE_TIMER => {
            window.autosave(hwnd);
        }
        WM_TIMER if wparam == LIVE_SCROLL_TIMER => {
            KillTimer(hwnd, LIVE_SCROLL_TIMER);
            if !window.live_needs_parse.get() {
                window.refresh_live(false);
            }
        }
        WM_TIMER if wparam == LIVE_TIMER => {
            KillTimer(hwnd, LIVE_TIMER);
            window.live_needs_parse.set(false);
            window.refresh_live(true);
        }
        WM_TIMER if wparam == 1 => {
            KillTimer(hwnd, 1);
            if window.mode.get() == Mode::Split {
                window.render();
            }
        }
        WM_CLOSE => {
            if window.exporting.get() {
                message(hwnd, "The export is still running.", MB_OK);
                return 0;
            }
            if window.allow_close(hwnd) {
                if !extra_window() {
                    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..std::mem::zeroed() };
                    if GetWindowPlacement(hwnd, &mut placement) != 0 && window.fullscreen.get().is_none() {
                        let r = placement.rcNormalPosition;
                        window.session.borrow_mut().window =
                            Some(([r.left, r.top, r.right, r.bottom], IsZoomed(hwnd) != 0));
                    }
                }
                // A confirmed close discards drafts, including the last recovery snapshot.
                if let Err(error) = window.write_session(false) {
                    message(
                        hwnd,
                        &format!("Could not save the session. {error}"),
                        MB_OK | MB_ICONERROR,
                    );
                    return 0;
                }
                // A second window closed while others stay was closed on its
                // own: it does not come back. The last windows open do.
                if extra_window() && other_windows(hwnd) {
                    if let Some(session) = window.session_path.as_deref() {
                        let _ = crate::window_drafts::remove(&crate::window_drafts::tabs_path(session, std::process::id()));
                    }
                }
                DestroyWindow(hwnd);
            }
        }
        WM_DESTROY => {
            window.scan_revision.fetch_add(1, Ordering::AcqRel);
            services::shutdown();
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}

struct OleApartment;
impl Drop for OleApartment {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

unsafe fn system_dark() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut light = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    RegGetValueW(
        HKEY_CURRENT_USER,
        windows_sys::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        windows_sys::w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut light as *mut u32).cast(),
        &mut size,
    ) == 0
        && light == 0
}

/// Accessibility › Interface text size, in percent (Default … Largest).
pub(crate) static INTERFACE_SIZE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Reze's interface font at this window's DPI, shared and kept for the
/// run: dialogs, pickers and bars use it instead of the 8 pt system font.
pub(crate) unsafe fn ui_font(hwnd: HWND) -> HFONT {
    static FONTS: std::sync::Mutex<Vec<(u32, u32, usize)>> = std::sync::Mutex::new(Vec::new());
    let dpi = GetDpiForWindow(hwnd).max(96);
    let percent = INTERFACE_SIZE.load(std::sync::atomic::Ordering::Relaxed);
    let Ok(mut fonts) = FONTS.lock() else { return chrome_font(hwnd) };
    if let Some(&(_, _, font)) = fonts.iter().find(|&&(d, p, _)| d == dpi && p == percent) {
        return font as HFONT;
    }
    let font = chrome_font(hwnd);
    fonts.push((dpi, percent, font as usize));
    font
}

/// Markdown notes under `root`, hidden folders skipped, at most 4000.
fn folder_notes(root: &Path) -> Vec<PathBuf> {
    let mut notes = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown" | "fmd" | "reze" | "smd"))
            {
                notes.push(path);
                if notes.len() >= 4000 {
                    return notes;
                }
            }
        }
    }
    notes.sort();
    notes
}

/// Started from New window: opens empty and leaves the saved tabs alone.
/// Whether process `pid` is still running (a second window's drafts are its own until it ends).
/// Whether another Reze window (of any process) is open besides `own`.
unsafe fn other_windows(own: HWND) -> bool {
    let class = wide("SuperMdNativeWindow");
    let mut found = FindWindowExW(null_mut(), null_mut(), class.as_ptr(), null());
    while !found.is_null() {
        if found != own {
            return true;
        }
        found = FindWindowExW(null_mut(), found, class.as_ptr(), null());
    }
    false
}

fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let running = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE as u32;
        CloseHandle(handle);
        running
    }
}

fn extra_window() -> bool {
    std::env::args_os().any(|arg| arg == "--new-window")
}

unsafe fn chrome_font(hwnd: HWND) -> HFONT {
    let percent = INTERFACE_SIZE.load(std::sync::atomic::Ordering::Relaxed).clamp(100, 150);
    CreateFontW(
        -((15 * percent * GetDpiForWindow(hwnd).max(96) / 9600) as i32),
        0,
        0,
        0,
        500,
        0,
        0,
        0,
        1,
        0,
        0,
        // ClearType, natural widths: the system's own UI text.
        CLEARTYPE_NATURAL_QUALITY as u32,
        0,
        wide(crate::fonts::CHROME).as_ptr(),
    )
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font.get());
            DeleteObject(self.find_background.get());
        }
    }
}

/// Reze's folder in Local AppData. Super MD (Reze's former name) used
/// "Super MD Native"; on the first start it is renamed, so settings, tabs
/// and recent notes carry over.
fn data_folder(base: &std::path::Path) -> PathBuf {
    let folder = base.join("Reze");
    let old = base.join("Super MD Native");
    if !folder.exists() && old.is_dir() && std::fs::rename(&old, &folder).is_err() {
        return old;
    }
    folder
}

pub fn run() {
    crate::system::harden_process();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _ole = (unsafe { OleInitialize(null()) } >= 0).then(|| OleApartment);
    let session_path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| data_folder(&path).join("session.json"));
    let session = Session::read(session_path.as_deref());
    if let Some(folder) = session_path.as_deref().and_then(Path::parent) {
        crate::accents::set_imported(
            std::fs::read_to_string(folder.join("theme.json"))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok()),
        );
    }
    crate::accents::USE_IMPORTED.store(session.preferences.imported_theme, std::sync::atomic::Ordering::Relaxed);
    crate::fonts::load_custom(session.reading_font.as_deref());
    crate::i18n::init(session.preferences.language);
    INTERFACE_SIZE.store(
        [100, 112, 125, 140][usize::from(session.preferences.interface_size.min(3))],
        std::sync::atomic::Ordering::Relaxed,
    );
    if let Ok(mut folder) = crate::session::NEW_NOTE_FOLDER.lock() {
        *folder = session.new_note_folder.clone();
    }
    let sidebar_open = session.workspace.is_some();
    let restored = if session.preferences.restore_tabs {
        session.paths.clone()
    } else {
        Vec::new()
    };
    let active = session
        .active
        .clone()
        .filter(|_| session.preferences.restore_tabs);
    let zoom = session.zoom.unwrap_or(100).clamp(40, 300);
    let _fonts = crate::fonts::Bundled::register();
    let window = Box::new(Window {
        source: Cell::new(null_mut()),
        source_loaded: Cell::new(false),
        positions: RefCell::default(),
        editor_fonts: OnceCell::new(),
        live: RefCell::new(None),
        live_parked: Cell::new(None),
        live_needs_parse: Cell::new(false),
        live_embeds: RefCell::default(),
        live_art: RefCell::default(),
        placing: Cell::new(false),
        bar_seen: Cell::new(None),
        bar_hover: Cell::new(false),
        bar_drag: Cell::new(None),
        bar_line: Cell::new(-1),
        folding: RefCell::default(),
        fold_text: RefCell::default(),
        before_edit: Cell::new(None),
        gutter_digits: Cell::new(0),
        split_reader_leads: Cell::new(false),
        split_busy: Cell::new(false),
        split_source_y: Cell::new(i32::MIN),
        tabs: Cell::new(null_mut()),
        tab_names: RefCell::new(Vec::new()),
        chrome: OnceCell::new(),
        tree: Cell::new(null_mut()),
        scan_revision: Arc::new(AtomicUsize::new(0)),
        scanned_workspace: Arc::new(Mutex::new(None)),
        tree_root: RefCell::new(None),
        inactive: RefCell::new(Vec::new()),
        active: Cell::new(0),
        session: RefCell::new(session),
        session_path,
        reader: Cell::new(null_mut()),
        zoom: Cell::new(zoom),
        zoom_drag: Cell::new(false),
        sidebar_open: Cell::new(sidebar_open),
        find_active: Cell::new(false),
        find_index: Cell::new(0),
        closed: RefCell::new(Vec::new()),
        slash_at: Cell::new(None),
        split_ratio: Cell::new(0.5),
        split_handle: Cell::new(RECT::default()),
        split_span: Cell::new((0, 0)),
        split_drag: Cell::new(false),
        link_pending: RefCell::new(None),
        link_shown: RefCell::new(None),
        link_cache: RefCell::new(std::collections::HashMap::new()),
        find_options: Cell::new(find::Options::default()),
        find_status: RefCell::new(String::new()),
        find_background: Cell::new(null_mut()),
        replace_shown: Cell::new(false),
        find_rects: Cell::new([RECT::default(); 4]),
        find_reveal: Cell::new(None),
        fullscreen: Cell::new(None),
        hovered: Cell::new(0),
        study: Cell::new(null_mut()),
        status: Cell::new(null_mut()),
        status_hover: Cell::new(0),
        wrapped: Cell::new(0),
        study_shown: Cell::new(false),
        study_slide: Cell::new(None),
        mode_pop: Cell::new(None),
        sidebar_slide: Cell::new(None),
        sidebar_pop: Cell::new(None),
        sidebar_icon_from: Cell::new(0.0),
        study_hover: Cell::new(0),
        tooltip: Cell::new(null_mut()),
        buttons: RefCell::new(Vec::new()),
        icons: RefCell::default(),
        // A blank start is a new note in Live, ready for typing, as GTK.
        mode: Cell::new(Mode::Read),
        document: RefCell::new(Document { mode: Mode::Live, ..Default::default() }),
        populating: Cell::new(false),
        restoring: Cell::new(false),
        tab_drag: Cell::new(None),
        tab_first: Cell::new(0),
        font: Cell::new(null_mut()),
        palette: Cell::new(palette_from(accents::roles(
            accents::SYSTEM,
            None,
            None,
            false,
        ))),
        exporting: Cell::new(false),
        sharing: RefCell::new(None),
        cells: RefCell::new(HashMap::new()),
        cell_runs: RefCell::new(HashMap::new()),
        cells_note: RefCell::new(None),
        export_result: Arc::new(Mutex::new(None)),
    });
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("SuperMdNativeWindow");
        let registered = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadImageW(instance, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&registered) == 0 {
            return;
        }
        // Four fifths of the work area, centred in it: 1080p at 125% opens
        // roomy and the bottom edge stays above the taskbar.
        let mut work = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
            work = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
        }
        let (work_width, work_height) = (work.right - work.left, work.bottom - work.top);
        let width = (work_width * 4 / 5).max(1150).min(work_width);
        let height = (work_height * 22 / 25).max(800).min(work_height);
        let mut frame = RECT {
            left: work.left + (work_width - width) / 2,
            top: work.top + (work_height - height) / 2,
            right: work.left + (work_width + width) / 2,
            bottom: work.top + (work_height + height) / 2,
        };
        // First run opens maximized (the system's own maximize, not Reze's
        // fullscreen); after that, as the window was last left, if that
        // place is still on a screen.
        let mut maximized = !extra_window();
        if let Some(([left, top, right, bottom], was_maximized)) = window.session.borrow().window.filter(|_| !extra_window()) {
            let saved = RECT { left, top, right, bottom };
            if right - left >= 480 && bottom - top >= 360
                && !windows_sys::Win32::Graphics::Gdi::MonitorFromRect(&saved, windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL).is_null()
            {
                frame = saved;
            }
            maximized = was_maximized;
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Reze").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            frame.left,
            frame.top,
            frame.right - frame.left,
            frame.bottom - frame.top,
            null_mut(),
            null_mut(),
            instance,
            (window.as_ref() as *const Window).cast(),
        );
        if hwnd.is_null() {
            return;
        }
        // Windows sends the WM_NCCALCSIZE that lets the toolbar row be the
        // title bar only on a frame change; without one, real Windows keeps
        // drawing its own caption above ours (Wine happened not to).
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // The Reze icon at this monitor's exact title bar and taskbar sizes.
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let side = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(instance, 1 as *const u16, IMAGE_ICON, side, side, 0);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
        window.refresh_tabs(hwnd);
        if !extra_window() {
            // Every tab, as GTK (no cap): each loads unseen, one is shown.
            window.restoring.set(true);
            for path in restored.into_iter().filter(|path| path.is_file()) {
                window.open(hwnd, path);
            }
            // Drafts of notes not reopened above come back too, with those
            // of second windows that crashed.
            let mut drafts = std::mem::take(&mut window.session.borrow_mut().drafts);
            let orphans = window
                .session_path
                .as_deref()
                .map(|session| crate::window_drafts::take_orphans(session, process_alive, &mut drafts))
                .unwrap_or_default();
            for key in drafts.keys().filter(|key| !key.starts_with("untitled:")) {
                let path = PathBuf::from(key);
                if path.is_file() && window.document.borrow().path() != Some(path.as_path())
                    && !window.inactive.borrow().iter().any(|doc| doc.path() == Some(path.as_path()))
                {
                    window.open(hwnd, path);
                }
            }
            if let Some(path) = active.filter(|path| path.is_file()) {
                window.open(hwnd, path);
            }
            window.restoring.set(false);
            if window.document.borrow().file.is_some() {
                window.activate(hwnd);
            }
            window.restore_drafts(hwnd, drafts);
            // The second windows open at the end come back, each in its
            // own process again, as GTK restores every window.
            if window.session.borrow().preferences.restore_tabs {
                if let (Some(session), Ok(exe)) = (window.session_path.as_deref(), std::env::current_exe()) {
                    for file in crate::window_drafts::ended_windows(session, process_alive) {
                        let _ = std::process::Command::new(&exe).arg("--new-window").arg("--restore").arg(&file).spawn();
                    }
                }
            }
            // Safe in the session first, then the windows' files go.
            if !orphans.is_empty() && window.persist().is_ok() {
                orphans.iter().for_each(|file| drop(std::fs::remove_file(file)));
            }
        }
        // A second window restoring its tabs from the last session.
        if let Some(file) = crate::system::restore_file().filter(|_| extra_window()) {
            if let Some(tabs) = crate::window_drafts::read_tabs(&file) {
                window.restoring.set(true);
                for path in tabs.paths.into_iter().filter(|path| path.is_file()) {
                    window.open(hwnd, path);
                }
                if let Some(path) = tabs.active.filter(|path| path.is_file()) {
                    window.open(hwnd, path);
                }
                window.restoring.set(false);
                if window.document.borrow().file.is_some() {
                    window.activate(hwnd);
                }
            }
            let _ = crate::window_drafts::remove(&file);
        }
        if let Some(path) = crate::system::launch_file() {
            window.open(hwnd, path);
        }
        ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        window.refresh_workspace(hwnd);
        services::install(hwnd);
        window.live_agents(hwnd);
        let mut event = MSG::default();
        let mut next = None;
        let mut completion = None;
        loop {
            if let Some(pending) = next.take() {
                event = pending;
            } else if GetMessageW(&mut event, null_mut(), 0, 0) <= 0 {
                break;
            }
            if matches!(event.message, WM_LBUTTONDOWN | WM_COMMAND | TREE_READY)
                || event.message == WM_KEYDOWN && (!matches!(modifiers(), Modifiers::Plain | Modifiers::Shift)
                    || matches!(event.wParam, 0x21..=0x28)) {
                completion = None;
            }
            if event.message == WM_MOUSEMOVE && window.fullscreen.get().is_some() {
                window.study_pointer(hwnd);
            }
            let mods = if matches!(event.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR) {
                modifiers()
            } else {
                Modifiers::Plain
            };
            let ctrl = matches!(mods, Modifiers::Ctrl | Modifiers::CtrlShift);
            let shift = matches!(mods, Modifiers::Shift | Modifiers::CtrlShift);
            let typing = matches!(mods, Modifiers::Plain | Modifiers::Shift);
            if event.message == WM_KEYDOWN && mods == Modifiers::Plain
                && event.wParam == 27 && window.fullscreen.get().is_some()
            {
                if event.lParam & (1 << 30) == 0 {
                    window.toggle_fullscreen(hwnd);
                }
                continue;
            }
            if event.message == WM_KEYDOWN && window.find_active.get() {
                if event.wParam == 27 && mods == Modifiers::Plain {
                    window.close_find(hwnd);
                    continue;
                }
                let field = GetDlgItem(hwnd, FIND_ENTRY as i32);
                if event.hwnd == field && event.wParam == 65 && ctrl && !shift {
                    SendMessageW(field, EM_SETSEL, 0, -1);
                    continue;
                }
                if typing && event.hwnd == field && event.wParam == 13 {
                    let movement = if shift {
                        -1
                    } else {
                        1
                    };
                    window.update_find(hwnd, movement);
                    continue;
                }
            }
            // Settings › Keyboard shortcuts: GTK's actions and defaults,
            // as the person set them (`reze_services::shortcuts`).
            if matches!(event.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                let down = |key| GetKeyState(key as i32) < 0;
                let (ctrl_down, alt_down, shift_down) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
                // Right Alt is AltGr, which types characters (², ³, {) on
                // many layouts: Ctrl+Alt counts only with the left Alt.
                let altgr = ctrl_down && down(VK_RMENU) && !down(VK_LMENU);
                let action = (!altgr)
                    .then(|| crate::shortcuts::action(event.wParam, ctrl_down, alt_down, shift_down))
                    .flatten();
                if let Some(action) = action {
                    let repeat = event.lParam & (1 << 30) != 0;
                    if window.run_shortcut(hwnd, action, event.hwnd, repeat) {
                        continue;
                    }
                }
                // Undo stays the editor's own key, as on every desktop.
                if event.message == WM_KEYDOWN && ctrl && event.wParam == 90 {
                    SendMessageW(hwnd, WM_COMMAND, if shift { REDO } else { UNDO }, 0);
                    continue;
                }
            }
            if event.message == WM_KEYDOWN
                && event.wParam == 9
                && typing
                && event.hwnd != window.source.get()
            {
                let previous = i32::from(shift);
                // Read's page walks its own links and buttons first.
                let reader = window.reader.get();
                if event.hwnd == reader && read_surface::tab(reader, previous == 0) {
                    continue;
                }
                let next = GetNextDlgTabItem(hwnd, GetFocus(), previous);
                if !next.is_null() {
                    SetFocus(next);
                    if next == reader {
                        read_surface::tab(reader, previous == 0);
                    }
                    continue;
                }
            }
            if mods == Modifiers::Plain && crate::uia::enter_presses(&event, hwnd) {
                continue;
            }
            // Link previews: over the editor's links, and gone on any key,
            // click or scroll.
            match event.message {
                WM_MOUSEMOVE if event.hwnd == window.source.get() => {
                    let (x, y) = ((event.lParam & 0xffff) as i16 as i32, ((event.lParam >> 16) & 0xffff) as i16 as i32);
                    let link = if event.wParam & 0x13 == 0 { window.editor_link_at(x, y) } else { None };
                    window.hover_link(hwnd, link);
                }
                WM_MOUSEMOVE if event.hwnd != window.reader.get() && window.link_shown.borrow().is_some() => {
                    window.hide_link_tip(hwnd);
                }
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    window.hide_link_tip(hwnd);
                }
                _ => {}
            }
            // The editor's own menu (RichEdit has none), also over Live's
            // rendered blocks, which sit inside it.
            let source = window.source.get();
            if !source.is_null() && (event.hwnd == source || GetParent(event.hwnd) == source) {
                match event.message {
                    WM_RBUTTONUP => {
                        let mut at = POINT { x: (event.lParam & 0xffff) as i16 as i32, y: ((event.lParam >> 16) & 0xffff) as i16 as i32 };
                        ClientToScreen(event.hwnd, &mut at);
                        window.editor_menu(hwnd, Some(at), event.hwnd != source);
                        continue;
                    }
                    WM_RBUTTONDOWN if event.hwnd != source => continue,
                    WM_KEYDOWN | WM_SYSKEYDOWN if event.hwnd == source
                        && (event.wParam == 0x5D || event.wParam == 0x79 && mods == Modifiers::Shift) =>
                    {
                        window.editor_menu(hwnd, None, false);
                        continue;
                    }
                    WM_CONTEXTMENU => continue,
                    _ => {}
                }
            }
            let complete = event.hwnd == window.source.get()
                && (event.message == WM_CHAR && (event.wParam >= 32 || event.wParam == 8)
                    || event.message == WM_KEYDOWN && matches!(event.wParam, 8 | 46) && mods == Modifiers::Plain);
            if window.edit_key(&event, mods) {
                // List continuation, pairs and formatting skip the editor's
                // own key handling: keep typewriter centring for them too.
                if window.session.borrow().preferences.typewriter && event.hwnd == window.source.get() {
                    typewriter(event.hwnd);
                }
                if complete {
                    window.complete_slash(&mut next);
                    if next.is_none() { window.complete_wiki(&mut completion, &mut next); }
                }
                continue;
            }
            // Native edit controls can interpret modified letters as ordinary
            // Ctrl commands. Keep translated AltGr characters, never a second
            // shortcut. Explicit Ctrl+Shift bindings were consumed above.
            if event.message == WM_KEYDOWN && matches!(event.wParam, 0x41..=0x5a) {
                if mods == Modifiers::CtrlShift {
                    continue;
                }
                if mods == Modifiers::Other && GetKeyState(VK_CONTROL as i32) < 0 {
                    TranslateMessage(&event);
                    continue;
                }
            }
            if event.message == WM_CHAR && mods == Modifiers::Other
                && matches!(event.wParam, 1 | 3 | 22 | 24..=26)
            {
                continue;
            }
            TranslateMessage(&event);
            DispatchMessageW(&event);
            if complete {
                window.complete_slash(&mut next);
                if next.is_none() { window.complete_wiki(&mut completion, &mut next); }
            }
        }
        UnregisterClassW(class.as_ptr(), instance);
    }
}

/// Toolbar buttons folded into the ⋮ menu when the window is too narrow
/// for both ends of the toolbar, as GTK's adaptive header: Agents and
/// Share first, then Find.
/// A narrow window shows Open note and Export as icons only (GTK's
/// toolbar collapses its labels).
unsafe fn compact_toolbar(hwnd: HWND) -> bool {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    client.right * 96 / GetDpiForWindow(hwnd).max(96) as i32 <= 760
}

unsafe fn folded_tools(hwnd: HWND) -> &'static [usize] {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    let logical = client.right * 96 / GetDpiForWindow(hwnd).max(96) as i32;
    if logical >= 940 {
        &[]
    } else if logical >= 860 {
        &[AGENTS, SHARE]
    } else {
        &[AGENTS, SHARE, FIND]
    }
}

/// A field's whole text: Find and Replace take long patterns and pasted
/// paragraphs, as GTK's do, so there is no fixed-size buffer.
unsafe fn field_text(field: HWND) -> String {
    let mut buffer = vec![0u16; GetWindowTextLengthW(field).max(0) as usize + 1];
    let len = GetWindowTextW(field, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&buffer[..len])
}

/// The first and last characters a RichEdit shows.
unsafe fn visible_chars(editor: HWND) -> (u32, u32) {
    let mut client = RECT::default();
    GetClientRect(editor, &mut client);
    let mut top = POINTL { x: 1, y: 1 };
    let mut bottom = POINTL { x: client.right - 1, y: client.bottom - 1 };
    let first = SendMessageW(editor, EM_CHARFROMPOS, 0, &mut top as *mut POINTL as isize).max(0) as u32;
    let last = SendMessageW(editor, EM_CHARFROMPOS, 0, &mut bottom as *mut POINTL as isize).max(0) as u32;
    (first, last.max(first))
}

/// Writes edits that Reload from disk replaces next to Reze's data, named
/// after the note and the time: `Note (edits 2026-12-14 02.30.05).md`.
fn recover_copy(note: &Path, text: &str) -> std::io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let folder = base.join("Reze").join("recovered");
    std::fs::create_dir_all(&folder)?;
    let stem = note.file_stem().map_or_else(|| "Note".into(), |stem| stem.to_string_lossy().into_owned());
    let stamp = local_stamp();
    let mut target = folder.join(format!("{stem} (edits {stamp}).md"));
    let mut n = 2;
    while target.exists() {
        target = folder.join(format!("{stem} (edits {stamp} {n}).md"));
        n += 1;
    }
    std::fs::write(&target, text)?;
    Ok(target)
}

/// The local time as `2026-12-14 02.30.05`.
fn local_stamp() -> String {
    #[cfg(windows)]
    unsafe {
        let mut now = std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond)
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        format!("{secs}")
    }
}

fn in_rect(rect: RECT, lparam: LPARAM) -> bool {
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

/// Asks YouTube's oEmbed for a pasted card's title off the UI thread, as
/// GTK does, and posts the retitled card back to the window.
fn fetch_youtube_title(hwnd: HWND, card: String) {
    let Some(url) = card.rsplit_once("](").map(|(_, url)| url.trim_end_matches(')').to_owned()) else { return };
    let escaped: String = url
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect();
    let endpoint = format!("https://www.youtube.com/oembed?format=json&url={escaped}");
    let target = hwnd as isize;
    std::thread::spawn(move || {
        let Some(body) = crate::media::web_image_curl::fetch(&endpoint).filter(|body| body.len() <= 64 * 1024) else { return };
        let Some(title) = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|json| json.get("title")?.as_str().map(str::to_owned))
        else {
            return;
        };
        let Some(updated) = smd_document::editing::youtube_markdown(&url, &title) else { return };
        let message = Box::into_raw(Box::new((card, updated)));
        unsafe {
            if PostMessageW(target as HWND, YOUTUBE_TITLE, 0, message as isize) == 0 {
                drop(Box::from_raw(message));
            }
        }
    });
}

/// The sidebar toggle's icon slide (`smd_document::sidebar_icon`).
impl Window {
    fn sidebar_icon_target(&self) -> f64 {
        if self.sidebar_open.get() && self.session.borrow().workspace.is_some() { 1.0 } else { 0.0 }
    }

    /// How far open the icon's side pane shows now, 0 to 1.
    fn sidebar_icon_shown(&self) -> f64 {
        let to = self.sidebar_icon_target();
        match self.sidebar_pop.get() {
            Some(start) => {
                smd_document::sidebar_icon::slide(self.sidebar_icon_from.get(), to, start.elapsed().as_secs_f64() * 1000.0).0
            }
            None => to,
        }
    }

    fn sidebar_icon_settled(&self) -> bool {
        self.sidebar_pop.get().is_none_or(|start| {
            smd_document::sidebar_icon::slide(self.sidebar_icon_from.get(), self.sidebar_icon_target(), start.elapsed().as_secs_f64() * 1000.0).1
        })
    }
}
