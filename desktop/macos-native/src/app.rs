//! The application, its window and menus.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, AnyThread, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSAutoresizingMaskOptions, NSBackingStoreType, NSMenu, NSMenuItem, NSModalResponseOK,
    NSOpenPanel, NSPopUpButton, NSScrollView, NSTextDelegate,
    NSTextView, NSTextViewDelegate, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSArray, NSDistributedNotificationCenter, NSNotification, NSNumber, NSObject, NSObjectProtocol, NSPoint,
    NSRect, NSSize, NSString, NSUserDefaults,
};
use serde_json::{json, Value};

use crate::settings::Settings;
use crate::style;

pub(crate) mod pictures;
mod fill;
mod perf;
mod windows;
#[path = "services.rs"]
pub(crate) mod services;

/// Room for the traffic lights before the header's first button.
const CHROME_INSET: f64 = 84.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Live = 0,
    Source = 1,
    Read = 2,
    /// The source beside the reader (`split`).
    Split = 3,
}

#[derive(Default)]
pub struct State {
    agent_window: Cell<u64>,
    agent_tab: Cell<u64>,
    window: OnceCell<Retained<NSWindow>>,
    scroll: OnceCell<Retained<NSScrollView>>,
    text: OnceCell<Retained<NSTextView>>,
    /// Source's line numbers.
    gutter: OnceCell<Retained<crate::gutter::Gutter>>,
    /// Source's status bar (GTK's): Ln/Col, Typewriter, Wrap lines.
    status: OnceCell<crate::source_status::Status>,
    settings: OnceCell<Settings>,
    /// The saved appearance (`crate::theme`).
    appearance: RefCell<Value>,
    /// The text width Read last laid pictures out for.
    laid_width: Cell<f64>,
    /// Set while a mode switch lays the window out: its own render follows.
    refit_paused: Cell<bool>,
    /// The header, tab pills and mode bar (`crate::chrome`).
    chrome: OnceCell<Retained<crate::chrome::ChromeView>>,
    /// Split's reader pane, and the count of edits it is behind.
    split: OnceCell<crate::split::Pane>,
    /// Live's block widgets (formulas, tables, figures).
    widgets: OnceCell<Retained<crate::live_widgets::Widgets>>,
    /// Spelling and grammar underlines over the text (`crate::spell`).
    spell: OnceCell<Retained<crate::spell::Marks>>,
    split_pending: Cell<u64>,
    /// Set while Split moves a pane, so the move is not echoed back.
    split_busy: Cell<bool>,
    /// "Search across notes", made when first asked for.
    search_panel: OnceCell<Retained<crate::search_panel::Panel>>,
    /// Each zoom's number: only the last one's sharpening runs.
    sharpen_generation: Cell<u64>,
    /// The quick switcher (⌘P), made when first asked for.
    switcher: OnceCell<Retained<crate::quick_switcher::Panel>>,
    /// The reading zoom in percent (0 until first set: 100).
    zoom: Cell<f64>,
    /// The centre lock is on unless this is set.
    unlocked: Cell<bool>,
    path: RefCell<Option<PathBuf>>,
    source: RefCell<String>,
    mode: Cell<u8>,
    applying: Cell<bool>,
    dirty: Cell<bool>,
    /// How the open note is stored, so Save keeps Markdown or `.reze`.
    container: RefCell<Option<crate::note::Container>>,
    /// The note's file as last read or written, and whether another app
    /// changed it under unsaved edits.
    disk: Cell<Option<crate::note::Disk>>,
    conflict: Cell<bool>,
    /// While the outside-change question is up.
    asking: Cell<bool>,
    /// A drafts write is waiting for the typing to pause.
    drafts_due: Cell<bool>,
    /// The last PDF options, offered again next time.
    pdf: RefCell<serde_json::Value>,
    /// The Export sheet's last format.
    export_tab: Cell<usize>,
    exporting: Cell<bool>,
    /// Every open note; the one on screen lives in the fields above.
    tabs: RefCell<crate::tabs::Tabs>,
    recent_menu: OnceCell<Retained<NSMenu>>,
    recent: RefCell<Vec<PathBuf>>,
    sidebar: OnceCell<crate::sidebar::Sidebar>,
    sidebar_hidden: Cell<bool>,
    /// Where the ⋮ menu opened (x, y, width, height), for its Share row.
    more_anchor: Cell<(f64, f64, f64, f64)>,
    /// Notes Finder asked to open before the window existed.
    pending: RefCell<Vec<PathBuf>>,
    /// Step decks in Read: their places and the presenter.
    steps: crate::steps::Steps,
    /// Pictures pasted or dropped while Untitled, waiting in the new-note
    /// folder's `assets/`: the first save moves them beside the note.
    untitled_assets: RefCell<Vec<PathBuf>>,
    /// Read's and Split's placeholders waiting for pictures (`fill.rs`),
    /// and whether one needs the view rendered again when all have landed.
    read_cache: RefCell<crate::read_patch::Cache>,
    /// Read's text and cache while another mode shows (`keep_read`):
    /// coming back patches what changed instead of writing the whole note
    /// again (a 60 KB note's Live to Read was 250 ms, mostly that).
    read_kept: RefCell<Option<(Retained<objc2_app_kit::NSTextStorage>, crate::read_patch::Cache, Option<PathBuf>)>>,
    read_restored: Cell<bool>,
    split_cache: RefCell<crate::read_patch::Cache>,
    read_slots: RefCell<crate::pictures::Slots>,
    split_slots: RefCell<crate::pictures::Slots>,
    read_again: Cell<bool>,
    split_again: Cell<bool>,
    /// The fill timer runs; the drawing thread's count it last saw.
    watching: Cell<bool>,
    landed_seen: Cell<u64>,
    /// For the probe: when pictures were first asked for.
    pictures_asked: Cell<Option<std::time::Instant>>,
}

fn refresh_images() {
    crate::web_images::invalidate();
    for window in windows::all() {
        window.invalidate_read(|b| b.runs.iter().any(|r| r.kind == smd_document::RunKind::Image) || crate::visual::kind(&b.language) == Some(crate::visual::Kind::Steps));
        match window.mode() {
            Mode::Read => window.render(true),
            Mode::Split => window.render_split(),
            Mode::Live => { window.update_widgets(); }
            _ => {}
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeAppDelegate"]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            self.build();
            self.watch_disk();
            let mut args = std::env::args_os().skip(1);
            let mut paths = Vec::new();
            let mut settings = false;
            let mut scroll: Option<f64> = None;
            let mut deck = None;
            let mut resize: Option<f64> = None;
            let mut clicks: Vec<String> = Vec::new();
            let mut zoom: Option<f64> = None;
            let mut search: Option<String> = None;
            let mut switcher: Option<String> = None;
            let mut contents = false;
            let mut filter: Option<String> = None;
            let mut heading: Option<usize> = None;
            let mut caret: Option<String> = None;
            let mut details: Option<usize> = None;
            // For the probe: windows and tabs (`windows.rs`), spelling.
            let mut second: Option<String> = None;
            let mut drag: Option<String> = None;
            let mut detach: Option<usize> = None;
            let mut move_tab: Option<usize> = None;
            let mut spell_menu = false;
            let mut dialog: Option<String> = None;
            let mut find: Option<String> = None;
            let mut images: Option<String> = None;
            let mut perf = false;
            let mut tabs: Option<usize> = None;
            while let Some(arg) = args.next() {
                if arg == "--perf" {
                    // For the probe: time a scripted session (`app/perf.rs`).
                    perf = true;
                } else if arg == "--settings" {
                    settings = true;

                } else if arg == "--new-window" {
                    second = args.next().and_then(|path| path.into_string().ok());
                } else if arg == "--drag-tab" {
                    drag = args.next().and_then(|how| how.into_string().ok());
                } else if arg == "--detach-tab" {
                    detach = args.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok());
                } else if arg == "--move-tab" {
                    move_tab = args.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok());
                } else if arg == "--spell-menu" {
                    spell_menu = true;
                } else if arg == "--dialog" {
                    // For the probe: open a dialog (pdf, unsaved) once shown.
                    dialog = args.next().and_then(|kind| kind.into_string().ok());
                } else if arg == "--scroll-end" {
                    // For the probe: show the end of the note.
                    scroll = Some(1.0);
                } else if arg == "--scroll" {
                    // For the probe: `--scroll 0.5` shows the middle.
                    scroll = args.next().and_then(|f| f.into_string().ok()).and_then(|f| f.parse().ok());
                } else if arg == "--resize" {
                    // For the probe: narrow (or widen) the window to this
                    // width once the note shows, as a person dragging it would.
                    resize = args.next().and_then(|w| w.into_string().ok()).and_then(|w| w.parse().ok());
                } else if arg == "--click" {
                    // For the probe: click a chrome control (`probe_click`).
                    clicks.extend(args.next().and_then(|name| name.into_string().ok()));
                } else if arg == "--search" {
                    // For the probe: search across notes for these words.
                    search = args.next().and_then(|words| words.into_string().ok());
                } else if arg == "--switcher" {
                    // For the probe: the quick switcher with this typed.
                    switcher = args.next().and_then(|words| words.into_string().ok());
                } else if arg == "--contents" {
                    contents = true;
                } else if arg == "--filter" {
                    filter = args.next().and_then(|words| words.into_string().ok());
                } else if arg == "--details" {
                    // For the probe: flip the N-th <details> section.
                    details = args.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok());
                } else if arg == "--tab" {
                    // For the probe: press Tab this many times in the page.
                    tabs = args.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok());
                } else if arg == "--caret" {
                    // For the probe: the caret at the first match of a text.
                    caret = args.next().and_then(|text| text.into_string().ok());
                } else if arg == "--images" {
                    // For the probe: pictures in an Untitled note (`pictures.rs`).
                    images = args.next().and_then(|spec| spec.into_string().ok());
                } else if arg == "--find" {
                    // For the probe: the find bar (`find_bar::probe`).
                    find = args.next().and_then(|text| text.into_string().ok());
                } else if arg == "--heading" {
                    heading = args.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok());
                } else if arg == "--zoom" {
                    zoom = args.next().and_then(|z| z.into_string().ok()).and_then(|z| z.parse().ok());
                } else if arg == "--deck" {
                    // For the probe: work the first deck (`steps::probe`).
                    deck = args.next().and_then(|script| script.into_string().ok());
                } else if arg == "--mode" {
                    let mode = match args.next().and_then(|m| m.into_string().ok()).as_deref() {
                        Some("live") => Mode::Live,
                        Some("source") => Mode::Source,
                        Some("split") => Mode::Split,
                        _ => Mode::Read,
                    };
                    self.set_mode(mode as u8);
                } else {
                    paths.push(PathBuf::from(arg));
                }
            }
            let pending = std::mem::take(&mut *self.ivars().pending.borrow_mut());
            if paths.is_empty() && pending.is_empty() {
                self.show_welcome();
            }
            for path in paths.into_iter().chain(pending) {
                self.open_path(path);
            }
            if let (Some(width), Some(window)) = (resize, self.ivars().window.get()) {
                let mut frame = window.frame();
                frame.size.width = width;
                window.setFrame_display(frame, true);
                eprintln!("reze-probe resized to {width} (laid out at {:.0})", self.ivars().laid_width.get());
            }
            if let (Some(fraction), Some(text), Some(view)) = (scroll, self.ivars().text.get(), self.ivars().scroll.get()) {
                // Showing the end lays the whole note out; then the fraction.
                let length = unsafe { text.textStorage() }.map_or(0, |storage| storage.length());
                text.scrollRangeToVisible(objc2_foundation::NSRange::new(length, 0));
                let clip = view.contentView();
                let room = (text.frame().size.height - clip.bounds().size.height).max(0.0);
                clip.scrollToPoint(NSPoint::new(0.0, (fraction.clamp(0.0, 1.0) * room).round()));
                view.reflectScrolledClipView(&clip);
            }
            if let Some(zoom) = zoom {
                self.chrome_command(crate::chrome_layout::Command::Zoom(zoom), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)));
            }
            for name in &clicks {
                self.probe_click(name);
            }
            if let Some(sidebar) = self.ivars().sidebar.get() {
                if let Some(filter) = &filter {
                    sidebar.set_filter(filter);
                }
                if contents {
                    if self.ivars().sidebar_hidden.replace(false) {
                        self.layout_sidebar();
                    }
                    sidebar.show_contents(true);
                }
            }
            if let Some(heading) = heading {
                self.show_heading(heading);
            }
            if let Some(section) = details {
                self.ivars().steps.details.borrow_mut().insert(section);
                self.render(true);
            }
            if let (Some(found), Some(text)) = (caret.as_deref(), self.ivars().text.get()) {
                let source = self.ivars().source.borrow().clone();
                if let Some(at) = source.find(found) {
                    let at = source[..at].encode_utf16().count();
                    text.setSelectedRange(objc2_foundation::NSRange::new(at, 0));
                    text.scrollRangeToVisible(objc2_foundation::NSRange::new(at, 0));
                }
            }
            if let (Some(script), Some(scroll), Some(text)) = (find.as_deref(), self.ivars().scroll.get(), self.ivars().text.get()) {
                crate::find_bar::probe(scroll, text, || self.ink().1, script);
            }
            if let Some(words) = &search {
                self.open_search_for(Some(words));
            }
            if let Some(words) = &switcher {
                self.open_switcher(Some(words));
            }
            if let Some(spec) = &images {
                self.probe_images(spec);
            }
            if let Some(script) = deck {
                crate::steps::probe(self, &script);
            }
            if let (Some(count), Some(text), Some(window)) = (tabs, self.ivars().text.get(), self.ivars().window.get()) {
                window.makeFirstResponder(Some(&**text as &objc2_app_kit::NSResponder));
                crate::page_access::probe_tab(text, count);
            }
            if settings {
                self.open_settings();
            }
            crate::page_access::probe_dump_later(self.mtm());
            self.restore_drafts();
            services::restore();
            self.probe_windows_and_spelling(second, drag, detach, move_tab, spell_menu);
            // For the real-machine probe: how long until the note is on screen.
            if let Some(start) = START.get() {
                eprintln!("reze-probe shown-ms={}", start.elapsed().as_millis());
            }
            if let Some(kind) = dialog {
                let this = self.retain();
                let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                    eprintln!("reze-probe dialog {kind}");
                    if kind == "unsaved" {
                        this.ivars().dirty.set(true);
                        let _ = this.confirm_current();
                    } else if kind == "repair" {
                        crate::app::services::repair_latex(&this);
                    } else if let Some(which) = kind.strip_prefix("agents-guide") {
                        // Settings › AI agents' Step-by-step guide (`-cloud`
                        // for Cloud MCP's), in the app's colours.
                        if let Some(mtm) = MainThreadMarker::new() {
                            crate::settings_panel::theme(&NSView::new(mtm), &this.ink().1);
                        }
                        let guide = if which == "-cloud" { &reze_services::agent_setup::CLOUD_GUIDE } else { &reze_services::agent_setup::LOCAL_GUIDE };
                        crate::agents_page::show_guide(guide);
                    } else {
                        // The Export sheet on PDF, or on Markdown (`export-md`).
                        let start = if kind == "export-md" { 2 } else { 0 };
                        let _ = crate::export_sheet::choose(&this.ivars().pdf.borrow().clone(), &this.ink().1, start);
                    }
                });
                unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.5, false, &block) };
            }
            if perf {
                self.probe_perf();
            }
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<objc2_foundation::NSURL>) {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|url| url.path()).map(|p| PathBuf::from(p.to_string())).collect();
            if self.ivars().window.get().is_none() {
                self.ivars().pending.borrow_mut().extend(paths);
            } else {
                let front = self.front();
                for path in paths {
                    front.open_path(path);
                }
            }
        }

        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> objc2_app_kit::NSApplicationTerminateReply {
            // Every window's unsaved tabs are asked about.
            let all = windows::all();
            if !all.iter().all(|window| window.confirm_unsaved()) {
                return objc2_app_kit::NSApplicationTerminateReply::TerminateCancel;
            }
            crate::cloud_mcp::shutdown();
            crate::agent_bridge::stop();
            // Running cells, pip and installs end with their helpers.
            crate::python::shutdown();
            // A clean quit: everything was saved or let go; the tabs stay.
            for window in &all {
                window.let_go();
            }
            windows::write_session();
            objc2_app_kit::NSApplicationTerminateReply::TerminateNow
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn terminate_after_last_window(&self, _app: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _window: &NSWindow) -> bool {
            let close = self.confirm_unsaved();
            if close {
                self.let_go();
            }
            close
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.window_closed();
        }

        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, _notification: &NSNotification) {
            let _span = crate::perf::span("window-resize");
            let live = self.ivars().window.get().is_some_and(|window| window.inLiveResize());
            self.sync_chrome();
            if self.mode() == Mode::Split {
                // Split needs the room GTK asks for; narrower, Read.
                let wide = self.ivars().window.get().and_then(|window| window.contentView()).is_some_and(|view| view.bounds().size.width >= crate::split::MIN_WIDTH);
                if wide {
                    self.layout_sidebar();
                } else {
                    self.set_mode(Mode::Read as u8);
                }
            }
            self.apply_zoom();
            if !live {
                self.refit();
            }
            self.update_widgets();
        }

        #[unsafe(method(windowDidEndLiveResize:))]
        fn window_did_end_live_resize(&self, _notification: &NSNotification) {
            self.refit();
            // Live's widgets were shown stretched while resizing: drawn anew.
            self.update_widgets();
            if self.mode() == Mode::Split {
                self.render_split();
            }
        }

        #[unsafe(method(youtubeArrived:))]
        fn youtube_arrived(&self, _sender: Option<&AnyObject>) {
            refresh_images();
        }

        #[unsafe(method(splitScrolled:))]
        fn split_scrolled(&self, notification: &NSNotification) {
            if self.mode() == Mode::Live {
                if let Some(widgets) = self.ivars().widgets.get() {
                    widgets.scrolled();
                }
            }
            self.follow_split(notification);
        }

        #[unsafe(method(splitRender:))]
        fn split_render(&self, _sender: Option<&AnyObject>) {
            self.render_split();
        }

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn window_did_enter_full_screen(&self, _notification: &NSNotification) {
            if let Some(chrome) = self.ivars().chrome.get() {
                chrome.set_inset(12.0);
            }
            self.fullscreen_changed();
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn window_did_exit_full_screen(&self, _notification: &NSNotification) {
            if let Some(chrome) = self.ivars().chrome.get() {
                chrome.set_inset(CHROME_INSET);
            }
            self.fullscreen_changed();
        }
    }
    unsafe impl NSTextDelegate for Delegate {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            let _span = crate::perf::span("text-change");
            if self.ivars().applying.get() {
                return;
            }
            let Some(text) = self.ivars().text.get() else { return };
            let previous = std::mem::replace(&mut *self.ivars().source.borrow_mut(), text.string().to_string());
            self.ivars().dirty.set(true);
            if let Some(gutter) = self.ivars().gutter.get() {
                if gutter.did_change() {
                    self.apply_margins();
                }
            }
            if let Some(spell) = self.ivars().spell.get() {
                spell.edited(&previous, &self.ivars().source.borrow());
            }
            self.update_title();
            self.schedule_drafts();
            self.autosave_later();
            if matches!(self.mode(), Mode::Live | Mode::Source | Mode::Split) {
                self.restyle_live(&previous);
            }
            if self.mode() == Mode::Split {
                self.schedule_split();
            }
        }
    }
    unsafe impl NSTextViewDelegate for Delegate {
        /// Live: the block the caret enters shows its Markdown, the one it
        /// leaves its widget; with typewriter scrolling the caret's line
        /// stays in the middle of the page.
        #[unsafe(method(textViewDidChangeSelection:))]
        fn text_view_did_change_selection(&self, _notification: &NSNotification) {
            let _span = crate::perf::span("selection");
            crate::slash::caret_moved();
            if let Some(gutter) = self.ivars().gutter.get() {
                gutter.caret_moved();
            }
            if let (Some(status), Some(text)) = (self.ivars().status.get(), self.ivars().text.get()) {
                if matches!(self.mode(), Mode::Source | Mode::Split) {
                    let (line, column) = crate::source_status::position(&self.ivars().source.borrow(), text.selectedRange().location);
                    status.set_position(line, column);
                }
            }
            if !self.ivars().applying.get() && self.mode() == Mode::Live {
                self.update_widgets();
            }
            if !self.ivars().applying.get() && typewriter_on() && self.mode() != Mode::Read {
                self.centre_caret();
            }
            // Live's widgets may have moved lines: the underlines follow.
            if let Some(spell) = self.ivars().spell.get() {
                spell.setNeedsDisplay(true);
            }
        }

        /// GTK's auto-pairing of brackets, quotes, backticks and `$`.
        #[unsafe(method(textView:shouldChangeTextInRange:replacementString:))]
        fn should_change_text(&self, view: &NSTextView, range: objc2_foundation::NSRange, replacement: Option<&NSString>) -> bool {
            let handled = crate::pairs::typed(view, range, replacement);
            // `[[` (the second `[` just paired): the notes to link to.
            if handled && replacement.is_some_and(|text| text.to_string() == "[") && range.location > 0 {
                let string = view.string();
                if string.substringWithRange(objc2_foundation::NSRange::new(range.location - 1, 1)).to_string() == "[" {
                    crate::slash::wiki(view, crate::steps::Host::folder(self));
                }
            }
            !handled
        }

        /// Backspace between an empty pair deletes both.
        #[unsafe(method(textView:doCommandBySelector:))]
        fn do_command(&self, view: &NSTextView, selector: objc2::runtime::Sel) -> bool {
            // The `/` and `[[` menus take the arrows, Return, Tab and Escape.
            crate::slash::command(selector) || selector == sel!(deleteBackward:) && crate::pairs::backspace(view)
        }

        /// A right-click opens GTK's menu, suggestions first on a misspelling.
        #[unsafe(method_id(textView:menu:forEvent:atIndex:))]
        fn text_view_menu(&self, view: &NSTextView, menu: &NSMenu, event: &objc2_app_kit::NSEvent, index: usize) -> Option<Retained<NSMenu>> {
            if let Some(spell) = self.ivars().spell.get() {
                spell.menu(menu, index, self, sel!(spellReplace:), sel!(spellLearn:));
            }
            // Reze's drawn menu with GTK's items, not AppKit's.
            let me = self.retain();
            crate::context::show(view, menu, event, move || me.find(crate::find_bar::Action::Open));
            None
        }

        /// A click on an attachment (Read's task box) follows its link:
        /// AppKit sends attachments here, never to `clickedOnLink`.
        #[unsafe(method(textView:clickedOnCell:inRect:atIndex:))]
        fn clicked_on_cell(&self, view: &NSTextView, _cell: &AnyObject, _rect: objc2_foundation::NSRect, index: usize) {
            let Some(storage) = (unsafe { view.textStorage() }) else { return };
            if index >= storage.length() {
                return;
            }
            let link = unsafe { storage.attribute_atIndex_effectiveRange(objc2_app_kit::NSLinkAttributeName, index, std::ptr::null_mut()) };
            if let Some(target) = link.and_then(|link| link.downcast::<NSString>().ok()).map(|link| link.to_string()) {
                if target.starts_with(style::TASK_LINK) {
                    self.follow_link(&target);
                }
            }
        }

        #[unsafe(method(textView:clickedOnLink:atIndex:))]
        fn clicked_on_link(&self, _view: &NSTextView, link: &AnyObject, _index: usize) -> objc2::runtime::Bool {
            let target = if let Some(text) = link.downcast_ref::<NSString>() {
                text.to_string()
            } else if let Some(url) = link.downcast_ref::<objc2_foundation::NSURL>() {
                url.absoluteString().map(|text| text.to_string()).unwrap_or_default()
            } else {
                return objc2::runtime::Bool::NO;
            };
            self.follow_link(&target);
            objc2::runtime::Bool::YES
        }
    }

    impl Delegate {
        #[unsafe(method(showLive:))]
        fn show_live(&self, _sender: Option<&AnyObject>) {
            self.set_mode(Mode::Live as u8);
        }

        #[unsafe(method(showSource:))]
        fn show_source(&self, _sender: Option<&AnyObject>) {
            self.set_mode(Mode::Source as u8);
        }

        #[unsafe(method(showRead:))]
        fn show_read(&self, _sender: Option<&AnyObject>) {
            self.set_mode(Mode::Read as u8);
        }

        #[unsafe(method(showSplit:))]
        fn show_split(&self, _sender: Option<&AnyObject>) {
            self.set_mode(Mode::Split as u8);
        }

        /// Find and Find and Replace for the switcher (the menu's items
        /// carry the action in their tag).
        #[unsafe(method(findInNote:))]
        fn find_in_note(&self, _sender: Option<&AnyObject>) {
            self.find(crate::find_bar::Action::Open);
        }

        #[unsafe(method(findReplace:))]
        fn find_replace(&self, _sender: Option<&AnyObject>) {
            self.find(crate::find_bar::Action::Replace);
        }

        /// GTK's zoom keys: 10% a step within the slider's range.
        #[unsafe(method(zoomIn:))]
        fn zoom_in(&self, _sender: Option<&AnyObject>) {
            let zoom = (self.zoom() + 10.0).min(crate::chrome_layout::ZOOM_MAX);
            self.chrome_command(crate::chrome_layout::Command::Zoom(zoom), NSRect::ZERO);
        }

        #[unsafe(method(zoomOut:))]
        fn zoom_out(&self, _sender: Option<&AnyObject>) {
            let zoom = (self.zoom() - 10.0).max(crate::chrome_layout::ZOOM_MIN);
            self.chrome_command(crate::chrome_layout::Command::Zoom(zoom), NSRect::ZERO);
        }

        #[unsafe(method(zoomReset:))]
        fn zoom_reset(&self, _sender: Option<&AnyObject>) {
            self.chrome_command(crate::chrome_layout::Command::ZoomReset, NSRect::ZERO);
        }

        #[unsafe(method(studyFullscreen:))]
        fn study_fullscreen(&self, _sender: Option<&AnyObject>) {
            self.chrome_command(crate::chrome_layout::Command::Fullscreen, NSRect::ZERO);
        }

        #[unsafe(method(spellReplace:))]
        fn spell_replace(&self, sender: &NSMenuItem) {
            let word = sender.representedObject().and_then(|word| word.downcast::<NSString>().ok());
            if let (Some(spell), Some(word)) = (self.ivars().spell.get(), word) {
                spell.replace(&word);
            }
        }

        #[unsafe(method(spellLearn:))]
        fn spell_learn(&self, sender: &NSMenuItem) {
            let word = sender.representedObject().and_then(|word| word.downcast::<NSString>().ok());
            if let (Some(spell), Some(word)) = (self.ivars().spell.get(), word) {
                spell.learn(&word);
            }
        }

        #[unsafe(method(spellToggled:))]
        fn spell_toggled(&self, sender: &objc2_app_kit::NSSwitch) {
            crate::spell::choose("spellcheck", json!(sender.state() == 1));
        }

        #[unsafe(method(autoPairToggled:))]
        fn auto_pair_toggled(&self, sender: &objc2_app_kit::NSSwitch) {
            crate::pairs::set(sender.state() == 1);
        }

        #[unsafe(method(grammarToggled:))]
        fn grammar_toggled(&self, sender: &objc2_app_kit::NSSwitch) {
            crate::spell::choose("grammarcheck", json!(sender.state() == 1));
        }

        #[unsafe(method(spellLanguageChosen:))]
        fn spell_language_chosen(&self, sender: &NSPopUpButton) {
            let code = sender.selectedItem().and_then(|item| item.representedObject()).and_then(|code| code.downcast::<NSString>().ok());
            crate::spell::choose("spelllanguage", json!(code.map_or_else(String::new, |code| code.to_string())));
        }

        /// A `<details>` summary pressed from the keyboard or VoiceOver
        /// (`page_access`): open or close its section, as a click does.
        #[unsafe(method(toggleDetails:))]
        fn toggle_details(&self, section: &NSString) {
            let Ok(section) = section.to_string().parse::<usize>() else { return };
            {
                let mut flipped = self.ivars().steps.details.borrow_mut();
                if !flipped.remove(&section) {
                    flipped.insert(section);
                }
            }
            crate::steps::Host::repaint(self);
        }

        /// A step deck's Previous or Next pressed from the keyboard or
        /// VoiceOver (`page_access`).
        #[unsafe(method(pressStep:))]
        fn press_step(&self, tag: &NSString) {
            let tag = tag.to_string();
            let Some((deck, part)) = crate::stepnav::untag(&tag) else { return };
            crate::steps::press(self, deck, part == "next");
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&AnyObject>) {
            self.open_settings();
        }

        #[unsafe(method(schemeChosen:))]
        fn scheme_chosen(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem();
            if let Some((id, _)) = usize::try_from(index).ok().and_then(|index| crate::theme::SCHEMES.get(index)) {
                self.choose("scheme", json!(id));
            }
        }

        #[unsafe(method(fullscreenChosen:))]
        fn fullscreen_chosen(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem();
            if let Some((id, _)) = usize::try_from(index).ok().and_then(|index| crate::theme::SCHEMES.get(index)) {
                self.choose("fullscreen", json!(id));
            }
        }

        #[unsafe(method(accentChosen:))]
        fn accent_chosen(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem();
            if let Some((id, _)) = usize::try_from(index).ok().and_then(|index| crate::theme::ACCENTS.get(index)) {
                // A swatch replaces an imported theme, as on Windows.
                let _ = crate::theme::save("theme", Value::Null);
                self.choose("accent", json!(id));
            }
        }

        /// Appearance › Custom theme › Import theme…: at most 2 MB, checked
        /// by the engine's own validator (in process), then used.
        #[unsafe(method(importTheme:))]
        fn import_theme(&self, _sender: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setTitle(Some(&NSString::from_str(&crate::i18n::tr("Import Reze theme"))));
            if panel.runModal() != NSModalResponseOK {
                return;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()).map(|path| PathBuf::from(path.to_string())) else { return };
            let input = std::fs::metadata(&path).ok().filter(|meta| meta.len() <= 2 * 1024 * 1024).and_then(|_| std::fs::read_to_string(&path).ok());
            let Some(input) = input else {
                self.tell(&crate::i18n::tr("Choose a theme JSON file under 2 MB."));
                return;
            };
            let response: Value = serde_json::from_str(&smd_core::theme::response(&input)).unwrap_or_default();
            if response["theme"].is_object() {
                self.choose("theme", response["theme"].clone());
            } else {
                let error = response["error"].as_str().map(str::to_owned).unwrap_or_else(|| crate::i18n::tr("Could not validate the theme."));
                self.tell(&error);
            }
        }

        /// Export template…: the theme in use, or a starter document.
        #[unsafe(method(exportThemeTemplate:))]
        fn export_theme_template(&self, _sender: Option<&AnyObject>) {
            let theme = crate::theme::document(&self.ivars().appearance.borrow());
            let text = serde_json::to_string_pretty(&theme).unwrap_or_default() + "\n";
            self.save_text("My theme.supermd-theme.json", &text);
        }

        /// Authoring guide: the theming reference, as Markdown.
        #[unsafe(method(exportThemeGuide:))]
        fn export_theme_guide(&self, _sender: Option<&AnyObject>) {
            self.save_text("Reze theme guide.md", crate::theme::GUIDE);
        }

        /// Appearance › Custom colour: a #RRGGBB (or RRGGBB) seed.
        #[unsafe(method(seedEntered:))]
        fn seed_entered(&self, sender: &objc2_app_kit::NSTextField) {
            let typed = sender.stringValue().to_string();
            let hex = typed.trim().trim_start_matches('#');
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                let _ = crate::theme::save("theme", Value::Null);
                self.choose("accent", json!(format!("#{}", hex.to_lowercase())));
            } else if !hex.is_empty() {
                objc2_app_kit::NSBeep();
            }
        }

        /// Edit › Paste: pictures (a screenshot, a copied image, image files
        /// copied in Finder) go in as images kept with the note, as GTK and
        /// Windows do; anything else is the focused field's own paste.
        #[unsafe(method(pasteSmart:))]
        fn paste_smart(&self, sender: Option<&AnyObject>) {
            if !self.paste_pictures() && !self.ivars().text.get().is_some_and(|text| crate::pairs::paste(text)) {
                let app = NSApplication::sharedApplication(self.mtm());
                #[allow(unused_unsafe)]
                unsafe { app.sendAction_to_from(sel!(paste:), None, sender) };
            }
        }

        #[unsafe(method(motionChosen:))]
        fn motion_chosen(&self, sender: &objc2_app_kit::NSButton) {
            let on = sender.state() == objc2_app_kit::NSControlStateValueOn;
            match crate::theme::set_expressive(on) {
                Ok(saved) => *self.ivars().appearance.borrow_mut() = saved,
                Err(error) => eprintln!("Could not save motion: {error}"),
            }
        }

        #[unsafe(method(webImagesChosen:))]
        fn web_images_chosen(&self, sender: &objc2_app_kit::NSButton) {
            let on = sender.state() == objc2_app_kit::NSControlStateValueOn;
            match crate::web_images::set_enabled(on) {
                Ok(saved) => *self.ivars().appearance.borrow_mut() = saved,
                Err(error) => eprintln!("Could not save web images: {error}"),
            }
            refresh_images();
        }

        /// Settings › Show YouTube thumbnails: Read draws its YouTube cards again.
        #[unsafe(method(webPreviewsChosen:))]
        fn web_previews_chosen(&self, sender: &objc2_app_kit::NSButton) {
            self.invalidate_read(|b| b.runs.iter().any(|r| r.kind == smd_document::RunKind::Image) || crate::visual::kind(&b.language) == Some(crate::visual::Kind::Steps));
            match crate::youtube::set_web_previews(sender.state() == objc2_app_kit::NSControlStateValueOn) {
                Ok(saved) => *self.ivars().appearance.borrow_mut() = saved,
                Err(error) => eprintln!("Could not save web previews: {error}"),
            }
            match self.mode() {
                Mode::Read => self.render(true),
                Mode::Split => self.render_split(),
                _ => {}
            }
        }

        /// Settings › Break long equations onto lines.
        #[unsafe(method(breakEquationsChosen:))]
        fn break_equations_chosen(&self, sender: &objc2_app_kit::NSButton) {
            crate::pictures::set_breaks_equations(sender.state() == objc2_app_kit::NSControlStateValueOn);
            for window in windows::all().iter() {
                window.render(true);
            }
        }

        /// macOS switched between light and dark.
        #[unsafe(method(systemAppearanceChanged:))]
        fn system_appearance_changed(&self, _notification: &NSNotification) {
            if crate::theme::chosen_scheme(&self.shown_appearance()) == "system" {
                self.apply_appearance();
            }
        }

        #[unsafe(method(openDocument:))]
        fn open_document(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            let panel = NSOpenPanel::openPanel(mtm);
            if panel.runModal() == NSModalResponseOK {
                if let Some(url) = panel.URL() {
                    if let Some(path) = url.path() {
                        self.open_path(PathBuf::from(path.to_string()));
                    }
                }
            }
        }

        #[unsafe(method(newDocument:))]
        fn new_document(&self, _sender: Option<&AnyObject>) {
            self.new_tab(None, String::new(), None);
            self.set_mode(Mode::Live as u8);
        }

        #[unsafe(method(closeTab:))]
        fn close_tab(&self, _sender: Option<&AnyObject>) {
            self.close_current();
            self.write_drafts();
        }

        #[unsafe(method(newWindow:))]
        fn new_window_action(&self, _sender: Option<&AnyObject>) {
            self.new_window();
        }

        #[unsafe(method(detachTab:))]
        fn detach_tab_action(&self, _sender: Option<&AnyObject>) {
            let current = self.ivars().tabs.borrow().current;
            self.detach_tab(current, None);
        }

        #[unsafe(method(moveTabLeft:))]
        fn move_tab_left(&self, _sender: Option<&AnyObject>) {
            self.shift_tab(-1);
        }

        #[unsafe(method(moveTabRight:))]
        fn move_tab_right(&self, _sender: Option<&AnyObject>) {
            self.shift_tab(1);
        }

        #[unsafe(method(saveDocumentAs:))]
        fn save_document_as(&self, _sender: Option<&AnyObject>) {
            self.save_as();
        }

        #[unsafe(method(nextTab:))]
        fn next_tab(&self, _sender: Option<&AnyObject>) {
            let tabs = self.ivars().tabs.borrow();
            let (count, current) = (tabs.slots.len().max(1), tabs.current);
            drop(tabs);
            self.switch_to((current + 1) % count);
        }

        #[unsafe(method(previousTab:))]
        fn previous_tab(&self, _sender: Option<&AnyObject>) {
            let tabs = self.ivars().tabs.borrow();
            let (count, current) = (tabs.slots.len().max(1), tabs.current);
            drop(tabs);
            self.switch_to((current + count - 1) % count);
        }

        #[unsafe(method(openSidebarNote:))]
        fn open_sidebar_note(&self, path: &NSString) {
            self.open_path(PathBuf::from(path.to_string()));
        }

        #[unsafe(method(openSidebarHeading:))]
        fn open_sidebar_heading(&self, index: &NSNumber) {
            self.show_heading(index.as_usize());
        }

        #[unsafe(method(findAction:))]
        fn find_action(&self, sender: &NSMenuItem) {
            self.find(crate::find_bar::Action::from_tag(sender.tag()));
        }

        #[unsafe(method(searchNotes:))]
        fn search_notes(&self, _sender: Option<&AnyObject>) {
            self.open_search();
        }

        #[unsafe(method(quickSwitcher:))]
        fn quick_switcher(&self, _sender: Option<&AnyObject>) {
            self.open_switcher(None);
        }

        /// The most recently closed note that is still on disk.
        #[unsafe(method(reopenClosedTab:))]
        fn reopen_closed_tab(&self, _sender: Option<&AnyObject>) {
            if let Some(path) = crate::closed_tabs::take() {
                self.open_path(path);
            }
        }

        #[unsafe(method(autosaveToggled:))]
        fn autosave_toggled(&self, sender: &objc2_app_kit::NSSwitch) {
            let on = sender.state() == 1;
            let _ = crate::theme::save("autosave", serde_json::Value::Bool(on));
            AUTOSAVE_ON.set(Some(on));
        }

        #[unsafe(method(positionToggled:))]
        fn position_toggled(&self, sender: &objc2_app_kit::NSSwitch) {
            crate::positions::set(sender.state() == 1);
        }

        #[unsafe(method(typewriterSwitched:))]
        fn typewriter_switched(&self, sender: &objc2_app_kit::NSSwitch) {
            let on = sender.state() == 1;
            let _ = crate::theme::save("typewriter", serde_json::Value::Bool(on));
            TYPEWRITER.set(Some(on));
            if on {
                self.centre_caret();
            }
        }

        #[unsafe(method(lineNumbersSwitched:))]
        fn line_numbers_switched(&self, sender: &objc2_app_kit::NSSwitch) {
            crate::gutter::set(sender.state() == 1);
            for window in windows::all() {
                window.place_gutter(false);
                window.apply_margins();
            }
        }

        #[unsafe(method(newNoteLocationChosen:))]
        fn new_note_location_chosen(&self, sender: &objc2_app_kit::NSButton) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(false);
            panel.setCanChooseDirectories(true);
            panel.setAllowsMultipleSelection(false);
            panel.setMessage(Some(&NSString::from_str(&crate::i18n::tr("New note location"))));
            let start = crate::images::new_note_folder();
            panel.setDirectoryURL(Some(&objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()))));
            if panel.runModal() != NSModalResponseOK {
                return;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()) else { return };
            let _ = crate::theme::save("newNoteLocation", serde_json::json!(path.to_string()));
            let title = NSString::from_str(&crate::settings_writing::location_title());
            sender.setTitle(&title);
            sender.setToolTip(Some(&title));
        }

        #[unsafe(method(startupChosen:))]
        fn startup_chosen(&self, sender: &NSPopUpButton) {
            let value = if sender.indexOfSelectedItem() == 1 { "new" } else { "restore" };
            let _ = crate::theme::save("startup", serde_json::json!(value));
        }

        #[unsafe(method(toggleTypewriter:))]
        fn toggle_typewriter(&self, sender: Option<&AnyObject>) {
            let on = !typewriter_on();
            let _ = crate::theme::save("typewriter", serde_json::Value::Bool(on));
            TYPEWRITER.set(Some(on));
            // The menu item and every window's status-bar toggle follow.
            if let Some(item) = sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>()) {
                item.setState(if on { 1 } else { 0 });
            }
            for window in windows::all() {
                if let Some(status) = window.ivars().status.get() {
                    status.typewriter.setState(if on { 1 } else { 0 });
                    status.redraw();
                }
            }
            if on {
                self.centre_caret();
            }
        }

        /// Source › Wrap lines (GTK's status-bar toggle), for every window.
        #[unsafe(method(toggleWrap:))]
        fn toggle_wrap(&self, _sender: Option<&AnyObject>) {
            let on = !crate::source_status::wrap();
            let _ = crate::theme::save("sourceWrap", serde_json::Value::Bool(on));
            for window in windows::all() {
                if let Some(status) = window.ivars().status.get() {
                    status.wrap.setState(if on { 1 } else { 0 });
                    status.redraw();
                }
                window.apply_wrap();
            }
        }

        #[unsafe(method(toggleSidebar:))]
        fn toggle_sidebar(&self, sender: Option<&NSMenuItem>) {
            let hidden = !self.ivars().sidebar_hidden.get();
            self.ivars().sidebar_hidden.set(hidden);
            self.layout_sidebar();
            self.slide_sidebar(hidden);
            self.sync_chrome();
            if let Some(item) = sender {
                item.setTitle(if hidden { ns_string!("Show Sidebar") } else { ns_string!("Hide Sidebar") });
            }
        }

        #[unsafe(method(openFolder:))]
        fn open_folder(&self, _sender: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseDirectories(true);
            panel.setCanChooseFiles(false);
            if panel.runModal() == NSModalResponseOK {
                if let Some(path) = panel.URL().and_then(|url| url.path()) {
                    if self.ivars().sidebar_hidden.get() {
                        self.ivars().sidebar_hidden.set(false);
                        self.layout_sidebar();
                    }
                    if let Some(sidebar) = self.ivars().sidebar.get() {
                        sidebar.show_folder(PathBuf::from(path.to_string()), self.ivars().path.borrow().clone());
                    }
                }
            }
        }

        #[unsafe(method(chromeRepair:))]
        fn chrome_repair(&self, _sender: Option<&AnyObject>) {
            crate::app::services::repair_latex(self);
        }

        #[unsafe(method(chromeShare:))]
        fn chrome_share(&self, _sender: Option<&AnyObject>) {
            let (x, y, width, height) = self.ivars().more_anchor.get();
            self.share(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
        }

        #[unsafe(method(insertMedia:))]
        fn insert_media(&self, _sender: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            panel.setAllowsMultipleSelection(true);
            if panel.runModal() == NSModalResponseOK {
                let files: Vec<PathBuf> = panel.URLs().iter().filter_map(|url| url.path()).map(|path| PathBuf::from(path.to_string())).collect();
                self.insert_media_files(&files);
            }
        }

        #[unsafe(method(openRecent:))]
        fn open_recent(&self, sender: &NSMenuItem) {
            // Its full path is its tip (any window may have built the menu).
            let path = sender.toolTip().map(|path| PathBuf::from(path.to_string())).or_else(|| self.ivars().recent.borrow().get(sender.tag().max(0) as usize).cloned());
            if let Some(path) = path {
                self.open_path(path);
            }
        }

        #[unsafe(method(clearRecent:))]
        fn clear_recent(&self, _sender: Option<&AnyObject>) {
            crate::recent::clear();
            self.rebuild_recent();
        }

        #[unsafe(method(saveDocument:))]
        fn save_document(&self, _sender: Option<&AnyObject>) {
            self.save();
        }

        #[unsafe(method(exportPDF:))]
        fn export_pdf(&self, _sender: Option<&AnyObject>) {
            self.export_sheet(0);
        }

        #[unsafe(method(exportObsidian:))]
        fn export_obsidian(&self, _sender: Option<&AnyObject>) {
            self.export(crate::export::Format::Obsidian);
        }

        #[unsafe(method(exportPortable:))]
        fn export_portable(&self, _sender: Option<&AnyObject>) {
            self.export(crate::export::Format::Portable);
        }

        #[unsafe(method(exportMarkdown:))]
        fn export_markdown(&self, _sender: Option<&AnyObject>) {
            self.export(crate::export::Format::Markdown);
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let state = State::default();
        // The sidebar starts closed, as in GTK.
        state.sidebar_hidden.set(true);
        let this = Self::alloc(mtm).set_ivars(state);
        unsafe { msg_send![super(this), init] }
    }

    fn mode(&self) -> Mode {
        match self.ivars().mode.get() {
            0 => Mode::Live,
            1 => Mode::Source,
            3 => Mode::Split,
            _ => Mode::Read,
        }
    }

    fn build(&self) {
        let mtm = self.mtm();
        let screen = objc2_app_kit::NSScreen::mainScreen(mtm);
        if let Some(screen) = &screen {
            style::fit_screen(screen.frame().size.height);
        }
        // The first window uses most of the screen, centred, as a document
        // app should; after that macOS restores the size the person chose.
        let frame = screen.map_or(NSRect::new(NSPoint::new(120.0, 120.0), NSSize::new(1100.0, 760.0)), |screen| first_frame(screen.visibleFrame()));
        // The chrome draws the title bar's row itself, under the traffic
        // lights, as GTK's header does under its window controls.
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        // Restores the last size and place when there is one. Not with a
        // separate settings folder (probes, tests): those start fresh.
        let first = windows::all().len() <= 1;
        if first && std::env::var_os("REZE_CONFIG_DIR").is_none() {
            window.setFrameAutosaveName(ns_string!("RezeMainWindow"));
        }
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.setMinSize(NSSize::new(640.0, 420.0));
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
        // An empty unified toolbar makes the title bar tall enough to set
        // the traffic lights in the middle of the header row.
        let toolbar = objc2_app_kit::NSToolbar::initWithIdentifier(objc2_app_kit::NSToolbar::alloc(mtm), ns_string!("RezeHeader"));
        window.setToolbar(Some(&toolbar));
        window.setToolbarStyle(objc2_app_kit::NSWindowToolbarStyle::Unified);
        window.setTitlebarSeparatorStyle(objc2_app_kit::NSTitlebarSeparatorStyle::None);

        let content = window.contentView().expect("content view");
        let bounds = content.bounds();
        let bar = crate::chrome_layout::HEIGHT;

        let this = self.retain();
        let chrome = crate::chrome::ChromeView::new(
            mtm,
            NSRect::new(NSPoint::new(0.0, bounds.size.height - bar), NSSize::new(bounds.size.width, bar)),
            move |command, at| this.chrome_command(command, at),
        );
        chrome.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin);
        chrome.set_inset(CHROME_INSET);
        content.addSubview(&chrome);
        let _ = self.ivars().chrome.set(chrome);
        self.ivars().tabs.borrow_mut().slots.push(crate::tabs::Parked::default());

        // The sidebar starts closed (GTK parity): no room for it until shown.
        let side = if self.ivars().sidebar_hidden.get() { 0.0 } else { crate::sidebar::WIDTH };
        let sidebar = crate::sidebar::Sidebar::new(mtm, NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(crate::sidebar::WIDTH, bounds.size.height - bar)));
        sidebar.pane.setHidden(side == 0.0);
        content.addSubview(&sidebar.pane);
        let _ = self.ivars().sidebar.set(sidebar);
        // The note's page: VoiceOver reads its controls, Tab walks them.
        let scroll: Retained<NSScrollView> = crate::page_access::scrollable(mtm);
        scroll.setFrame(NSRect::new(NSPoint::new(side, 0.0), NSSize::new(bounds.size.width - side, bounds.size.height - bar)));
        scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        let text: Retained<NSTextView> = scroll
            .documentView()
            .expect("document view")
            .downcast::<NSTextView>()
            .expect("text view");
        let status = crate::source_status::Status::new(mtm, self, typewriter_on());
        content.addSubview(&status.bar);
        let _ = self.ivars().status.set(status);
        // Finder's picture files drop in as GTK's image drop.
        pictures::adopt(&text);
        text.setTextContainerInset(NSSize::new(48.0, 28.0));
        text.setRichText(true);
        text.setAllowsUndo(true);
        text.setUsesFindBar(true);
        text.setIncrementalSearchingEnabled(true);
        text.setDelegate(Some(ProtocolObject::from_ref(self)));
        // Tables and code blocks are TextKit 1 text blocks: asking for the
        // layout manager settles the view on TextKit 1 before any arrive.
        let _ = unsafe { text.layoutManager() };
        let widgets = crate::live_widgets::Widgets::new(mtm);
        widgets.attach(&text);
        let weak = objc2::rc::Weak::from_retained(&self.retain());
        widgets.set_refresh(Box::new(move || {
            if let Some(this) = weak.load() {
                this.update_widgets();
            }
        }));
        let _ = self.ivars().widgets.set(widgets);
        let _ = self.ivars().spell.set(crate::spell::Marks::attach(mtm, &text));
        content.addSubview(&scroll as &NSView);

        let reader = crate::split::Pane::new(mtm, scroll.frame());
        content.addSubview(&reader.scroll as &NSView);
        unsafe {
            let center = objc2_foundation::NSNotificationCenter::defaultCenter();
            for clip in [scroll.contentView(), reader.scroll.contentView()] {
                clip.setPostsBoundsChangedNotifications(true);
                let observer: &AnyObject = self;
                center.addObserver_selector_name_object(observer, sel!(splitScrolled:), Some(objc2_app_kit::NSViewBoundsDidChangeNotification), Some(&clip));
            }
        }
        let _ = self.ivars().split.set(reader);
        let _ = self.ivars().window.set(window.clone());
        let _ = self.ivars().gutter.set(crate::gutter::Gutter::new(&text));
        let _ = self.ivars().scroll.set(scroll);
        let _ = self.ivars().text.set(text);
        self.ivars().mode.set(Mode::Read as u8);
        *self.ivars().appearance.borrow_mut() = crate::theme::load();
        self.reading_loaded();
        self.apply_colors();
        if first {
            self.build_menu(mtm);
        }
        let observer: &AnyObject = self;
        unsafe {
            NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object(
                observer,
                sel!(systemAppearanceChanged:),
                Some(ns_string!("AppleInterfaceThemeChangedNotification")),
                None,
            );
        }
        // The note takes the keys first, not the sidebar's filter.
        if let Some(text) = self.ivars().text.get() {
            window.setInitialFirstResponder(Some(text));
            window.makeFirstResponder(Some(text));
        }
        // REZE_PROBE_BACKGROUND: a test run opens behind the app in use and
        // never takes focus from the person at the computer.
        let background = std::env::var_os("REZE_PROBE_BACKGROUND").is_some();
        if background {
            window.orderBack(None);
        } else {
            window.makeKeyAndOrderFront(None);
        }
        crate::steps::watch(self.retain());
        let this = self.retain();
        crate::cells::connect(move |event| this.cell_event(event));
        let app = NSApplication::sharedApplication(mtm);
        if !background {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }

    fn build_menu(&self, mtm: MainThreadMarker) {
        let bar = NSMenu::new(mtm);
        let item = |title: &str, action: Option<Sel>, key: &str| {
            let made = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(&crate::i18n::tr(title)),
                    action,
                    &NSString::from_str(key),
                )
            };
            // The English title names it for Keyboard shortcuts.
            objc2_app_kit::NSUserInterfaceItemIdentification::setIdentifier(&*made, Some(&NSString::from_str(title)));
            made
        };
        let submenu = |title: &str, items: Vec<Retained<NSMenuItem>>| {
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(&crate::i18n::tr(title)));
            for entry in items {
                menu.addItem(&entry);
            }
            let holder = item(title, None, "");
            holder.setSubmenu(Some(&menu));
            bar.addItem(&holder);
        };
        let sidebar_item = item("Hide Sidebar", Some(sel!(toggleSidebar:)), "s");
        sidebar_item.setKeyEquivalentModifierMask(
            objc2_app_kit::NSEventModifierFlags::Command | objc2_app_kit::NSEventModifierFlags::Control,
        );
        let recent = item("Open Recent", None, "");
        let recent_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Open Recent"));
        recent.setSubmenu(Some(&recent_menu));
        let _ = self.ivars().recent_menu.set(recent_menu);
        submenu("Reze", vec![item("Settings…", Some(sel!(showSettings:)), ","), item("Quit Reze", Some(sel!(terminate:)), "q")]);
        submenu(
            "File",
            vec![
                item("New Tab", Some(sel!(newDocument:)), "t"),
                item("New Window", Some(sel!(newWindow:)), "n"),
                item("Open…", Some(sel!(openDocument:)), "o"),
                item("Open Folder…", Some(sel!(openFolder:)), "O"),
                recent,
                item("Quick Switcher", Some(sel!(quickSwitcher:)), "p"),
                NSMenuItem::separatorItem(mtm),
                item("Close Tab", Some(sel!(closeTab:)), "w"),
                item("Reopen Closed Tab", Some(sel!(reopenClosedTab:)), "T"),
                item("Close Window", Some(sel!(performClose:)), "W"),
                item("Save", Some(sel!(saveDocument:)), "s"),
                item("Save As…", Some(sel!(saveDocumentAs:)), "S"),
                NSMenuItem::separatorItem(mtm),
                item("Move Tab to New Window", Some(sel!(detachTab:)), ""),
                NSMenuItem::separatorItem(mtm),
                item("Export PDF…", Some(sel!(exportPDF:)), "e"),
                item("Export Obsidian ZIP…", Some(sel!(exportObsidian:)), ""),
                item("Export Reze…", Some(sel!(exportPortable:)), ""),
                item("Export Markdown…", Some(sel!(exportMarkdown:)), ""),
            ],
        );
        submenu(
            "Edit",
            vec![
                item("Undo", Some(sel!(undo:)), "z"),
                item("Redo", Some(sel!(redo:)), "Z"),
                item("Cut", Some(sel!(cut:)), "x"),
                item("Copy", Some(sel!(copy:)), "c"),
                item("Paste", Some(sel!(pasteSmart:)), "v"),
                item("Select All", Some(sel!(selectAll:)), "a"),
                item("Find…", Some(sel!(findAction:)), "f"),
                item("Find and Replace…", Some(sel!(findAction:)), "f"),
                item("Find Next", Some(sel!(findAction:)), "g"),
                item("Find Previous", Some(sel!(findAction:)), "G"),
                item("Match Whole Word", Some(sel!(findAction:)), "w"),
                item("Regular Expression", Some(sel!(findAction:)), "r"),
                item("Search Across Notes…", Some(sel!(searchNotes:)), "F"),
            ],
        );
        submenu(
            "View",
            vec![
                item("Live", Some(sel!(showLive:)), "1"),
                item("Source", Some(sel!(showSource:)), "2"),
                item("Read", Some(sel!(showRead:)), "3"),
                item("Split", Some(sel!(showSplit:)), "4"),
                NSMenuItem::separatorItem(mtm),
                item("Zoom In", Some(sel!(zoomIn:)), "+"),
                item("Zoom Out", Some(sel!(zoomOut:)), "-"),
                item("Actual Size", Some(sel!(zoomReset:)), "0"),
                NSMenuItem::separatorItem(mtm),
                sidebar_item,
                {
                    // GTK's and Windows's typewriter scrolling: the line being
                    // written stays in the middle of the page.
                    let typewriter = item("Typewriter Scrolling", Some(sel!(toggleTypewriter:)), "");
                    typewriter.setState(if typewriter_on() { 1 } else { 0 });
                    typewriter
                },
                item("Show Next Tab", Some(sel!(nextTab:)), "}"),
                item("Show Previous Tab", Some(sel!(previousTab:)), "{"),
            ],
        );
        let window_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Window"));
        for entry in [
            item("Minimize", Some(sel!(performMiniaturize:)), "m"),
            item("Zoom", Some(sel!(performZoom:)), ""),
            NSMenuItem::separatorItem(mtm),
            item("Move Tab Left", Some(sel!(moveTabLeft:)), ""),
            item("Move Tab Right", Some(sel!(moveTabRight:)), ""),
            item("Move Tab to New Window", Some(sel!(detachTab:)), ""),
            NSMenuItem::separatorItem(mtm),
            item("Bring All to Front", Some(sel!(arrangeInFront:)), ""),
        ] {
            window_menu.addItem(&entry);
        }
        let holder = item("Window", None, "");
        holder.setSubmenu(Some(&window_menu));
        bar.addItem(&holder);
        // macOS lists the open windows here.
        NSApplication::sharedApplication(mtm).setWindowsMenu(Some(&window_menu));
        if let Some(menu) = bar.itemWithTitle(ns_string!("Edit")).and_then(|edit| edit.submenu()) {
            crate::find_bar::tag_menu(&menu);
        }
        crate::shortcuts::apply(&bar);
        NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
        self.rebuild_recent();
    }

    fn open_path(&self, path: PathBuf) {
        let found = self.ivars().tabs.borrow().find(&path, self.ivars().path.borrow().as_deref());
        if let Some(index) = found {
            self.switch_to(index);
            return;
        }
        let (text, container) = match crate::note::open(&path) {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("Could not open {}: {error}", path.display());
                alert(self.mtm(), &format!("Could not open {}", path.display()), &error.to_string());
                return;
            }
        };
        crate::recent::add(&path);
        self.rebuild_recent();
        // A blank, untouched page (the welcome note, a new note) gives way.
        let blank = self.ivars().path.borrow().is_none() && !self.ivars().dirty.get();
        let disk = crate::note::Disk::read(&path);
        if blank {
            self.ivars().agent_tab.set(0);
            *self.ivars().container.borrow_mut() = Some(container);
            *self.ivars().source.borrow_mut() = text;
            *self.ivars().path.borrow_mut() = Some(path.clone());
            self.ivars().disk.set(disk);
            self.ivars().conflict.set(false);
            self.update_title();
            self.show();
            self.sync_sidebar();
        } else {
            self.new_tab(Some(path.clone()), text, Some(container));
            self.ivars().disk.set(disk);
        }
        if let Some(y) = crate::positions::get(&path) {
            self.scroll_down_to(y);
        }
    }

    /// The page scrolled `y` points down (laid out that far first).
    fn scroll_down_to(&self, y: f64) {
        let ivars = self.ivars();
        let (Some(scroll), Some(text)) = (ivars.scroll.get(), ivars.text.get()) else { return };
        if let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) {
            let visible = scroll.contentView().bounds().size.height;
            unsafe { layout.ensureLayoutForBoundingRect_inTextContainer(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0e6, y + visible)), &container) };
        }
        let clip = scroll.contentView();
        clip.scrollToPoint(NSPoint::new(0.0, y));
        scroll.reflectScrolledClipView(&clip);
    }

    fn show_welcome(&self) {
        *self.ivars().source.borrow_mut() =
            "# Welcome to Reze\n\nOpen a note with **File → Open** (⌘O).\n\nSwitch between *Live*, *Source* and *Read* with ⌘1, ⌘2 and ⌘3.\n".to_owned();
        self.update_title();
        self.show();
    }

    fn update_title(&self) {
        let Some(window) = self.ivars().window.get() else { return };
        let name = self
            .ivars()
            .path
            .borrow()
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Reze".to_owned());
        let edited = if self.ivars().dirty.get() { " — Edited" } else { "" };
        window.setTitle(&NSString::from_str(&format!("{name}{edited}")));
        window.setDocumentEdited(self.ivars().dirty.get());
        self.refresh_tabs();
    }

    fn set_mode(&self, mode: u8) {
        if mode == self.ivars().mode.get() {
            return;
        }
        let source = matches!(self.mode(), Mode::Source | Mode::Split);
        if self.mode() == Mode::Read {
            self.keep_read();
        }
        self.ivars().mode.set(mode);
        if self.mode() == Mode::Read {
            self.restore_read();
        }
        // The render below lays the note out at the new width, so the
        // sidebar's refit must not render it first: switching to Read drew
        // the whole note twice (2 x 130 ms on a 60 KB note).
        self.ivars().refit_paused.set(true);
        self.layout_sidebar();
        self.ivars().refit_paused.set(false);
        // Source and Split share the same selection, scroll position and folds.
        self.render(source && matches!(self.mode(), Mode::Source | Mode::Split));
    }

    fn open_settings(&self) {
        // One Settings window, whichever window first asked for it.
        let made = windows::all().into_iter().find(|other| other.ivars().settings.get().is_some());
        if let Some(other) = made.filter(|other| !std::ptr::eq(&**other, self)) {
            return other.open_settings();
        }
        let settings = self.ivars().settings.get_or_init(|| {
            let target: &AnyObject = self;
            let this = self.retain();
            Settings::new(self.mtm(), target, sel!(schemeChosen:), sel!(accentChosen:), move || this.reading_changed())
        });
        crate::python_settings::attach(&settings.window);
        let (scheme, ink) = self.ink();
        settings.show(&self.ivars().appearance.borrow(), scheme);
        if let Some(window) = self.ivars().window.get() {
            settings.segments.set_colors(&ink.accent, &ink.on_accent, &ink.tonal, &ink.text);
            settings.fullscreen_segments.set_colors(&ink.accent, &ink.on_accent, &ink.tonal, &ink.text);
                crate::settings_panel::open(window, &settings.window, &ink);
        }
    }

    /// Save one appearance choice and repaint with it.
    /// A short message in a sheet-less alert.
    fn tell(&self, text: &str) {
        crate::dialog::tell(text, None);
    }

    /// Ask where to save `text`, starting from `name`, and write it.
    fn save_text(&self, name: &str, text: &str) {
        let panel = objc2_app_kit::NSSavePanel::savePanel(self.mtm());
        panel.setNameFieldStringValue(&NSString::from_str(name));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let Some(path) = panel.URL().and_then(|url| url.path()) else { return };
        if let Err(error) = std::fs::write(path.to_string(), text) {
            self.tell(&error.to_string());
        }
    }

    fn choose(&self, key: &str, value: Value) {
        match crate::theme::save(key, value.clone()) {
            Ok(saved) => *self.ivars().appearance.borrow_mut() = saved,
            Err(error) => {
                eprintln!("Could not save appearance: {error}");
                self.ivars().appearance.borrow_mut()[key] = value;
            }
        }
        self.apply_appearance();
        // Every window takes the new look.
        let saved = self.ivars().appearance.borrow().clone();
        for other in windows::all().iter().filter(|other| !std::ptr::eq(&***other, self)) {
            *other.ivars().appearance.borrow_mut() = saved.clone();
            other.apply_appearance();
        }
        if let Some(settings) = self.ivars().settings.get() {
            let (scheme, _) = self.ink();
            settings.refresh(&self.ivars().appearance.borrow(), scheme);
        }
    }

    /// Whether macOS itself is dark.
    fn system_dark() -> bool {
        NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("AppleInterfaceStyle"))
            .is_some_and(|style| style.to_string().eq_ignore_ascii_case("dark"))
    }

    /// The scheme to paint (light, dark or black) and its colours.
    /// The appearance as shown: in fullscreen, GTK's Fullscreen theme
    /// stands in for the workspace one.
    fn shown_appearance(&self) -> serde_json::Value {
        let mut value = self.ivars().appearance.borrow().clone();
        if self.ivars().window.get().is_some_and(|window| window.styleMask().contains(NSWindowStyleMask::FullScreen)) {
            value["scheme"] = value.get("fullscreen").cloned().unwrap_or_else(|| json!("system"));
        }
        value
    }

    fn ink(&self) -> (&'static str, style::Ink) {
        let value = self.shown_appearance();
        let scheme = crate::theme::scheme(&value, Self::system_dark());
        (scheme, style::Ink::new(&value, scheme))
    }

    /// Window chrome in the scheme: AppKit's own light or dark look (or the
    /// system's), and the page and its frame in the palette's colours.
    fn apply_colors(&self) {
        if let Some(sidebar) = self.ivars().sidebar.get() {
            sidebar.set_ink(self.ink().1);
        }
        let (scheme, ink) = self.ink();
        crate::popmenu::set_colors(&ink);
        crate::dialog::set_colors(&ink);
        crate::scroller::set_colors(&ink);
        let chosen = crate::theme::chosen_scheme(&self.shown_appearance()).to_owned();
        let app = NSApplication::sharedApplication(self.mtm());
        let appearance = match (chosen.as_str(), scheme) {
            ("system", _) => None,
            (_, "light") => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
            _ => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
        };
        app.setAppearance(appearance.as_deref());
        if let Some(window) = self.ivars().window.get() {
            window.setBackgroundColor(Some(&ink.frame));
        }
        if let Some(scroll) = self.ivars().scroll.get() {
            scroll.setBackgroundColor(&ink.paper);
        }
        crate::source_status::Status::set_colors(&ink);
        if let Some(status) = self.ivars().status.get() {
            status.redraw();
        }
        if let Some(gutter) = self.ivars().gutter.get() {
            gutter.set_colors(&ink.muted, &ink.accent);
        }
        if let Some(text) = self.ivars().text.get() {
            text.setBackgroundColor(&ink.paper);
            text.setDrawsBackground(true);
            text.setInsertionPointColor(Some(&ink.text));
        }
        if let Some(pane) = self.ivars().split.get() {
            pane.scroll.setBackgroundColor(&ink.paper);
            pane.text.setBackgroundColor(&ink.paper);
            pane.text.setDrawsBackground(true);
        }
        if let Some(chrome) = self.ivars().chrome.get() {
            chrome.set_ink(self.ink().1);
        }
    }

    /// Entering or leaving fullscreen: the Fullscreen theme when it differs.
    fn fullscreen_changed(&self) {
        let value = self.ivars().appearance.borrow().clone();
        if value["fullscreen"].as_str().unwrap_or("system") != crate::theme::chosen_scheme(&value) {
            self.apply_appearance();
        }
    }

    fn apply_appearance(&self) {
        self.apply_colors();
        self.render(true);
    }

    fn read_column(&self, scroll: &NSScrollView) -> (f64, f64) {
        crate::chrome_layout::read_column(
            scroll.frame().size.width, scroll.contentSize().width,
            crate::reading::width(&self.ivars().appearance.borrow()),
        )
    }

    /// The width text takes in the view.
    fn text_width(&self) -> f64 {
        let Some(text) = self.ivars().text.get() else { return 600.0 };
        match unsafe { text.textContainer() } {
            Some(container) => {
                if let Some(scroll) = self.ivars().scroll.get().filter(|s| self.mode() == Mode::Read && s.magnification() == 1.0) {
                    return self.read_column(scroll).0;
                }
                container.size().width - 2.0 * container.lineFragmentPadding()
            }
            None => text.bounds().size.width - 2.0 * text.textContainerInset().width,
        }
    }

    /// After a resize: pictures, figures and step decks are fitted to the
    /// text width, so Read lays a note with any out again when that width
    /// changed.
    fn refit(&self) {
        let fitted = ["![", "```", "~~~"].iter().any(|mark| self.ivars().source.borrow().contains(mark));
        if self.mode() != Mode::Read || !fitted || self.ivars().refit_paused.get() {
            return;
        }
        if (self.text_width() - self.ivars().laid_width.get()).abs() >= 1.0 {
            self.render(true);
        }
    }

    /// Fill the text view for the current mode, from the top.
    fn show(&self) {
        self.ivars().read_kept.take();
        self.render(false);
    }

    /// Leaving Read: keep its text storage itself and the cache describing
    /// it; the other modes get a copy to write over. Handing the storage
    /// back on return skips re-processing the whole note's attributes.
    fn keep_read(&self) {
        let Some(text) = self.ivars().text.get() else { return };
        let (Some(storage), Some(layout)) = (unsafe { text.textStorage() }, unsafe { text.layoutManager() }) else { return };
        let cache = self.ivars().read_cache.take();
        if cache.layout.is_none() || cache.length != storage.length() {
            return;
        }
        let base: &objc2_foundation::NSAttributedString = &storage;
        let fresh: Retained<objc2_app_kit::NSTextStorage> =
            unsafe { msg_send![objc2_app_kit::NSTextStorage::alloc(), initWithAttributedString: base] };
        self.swap_storage(text, &layout, &storage, &fresh);
        *self.ivars().read_kept.borrow_mut() = Some((storage, cache, self.ivars().path.borrow().clone()));
    }

    /// Puts `incoming` under the text view in place of `outgoing`, its
    /// delegate (the line-number gutter's) moving with it.
    fn swap_storage(
        &self, text: &NSTextView, layout: &objc2_app_kit::NSLayoutManager,
        outgoing: &objc2_app_kit::NSTextStorage, incoming: &objc2_app_kit::NSTextStorage,
    ) {
        let delegate = unsafe { outgoing.delegate() };
        unsafe { outgoing.setDelegate(None) };
        unsafe { incoming.setDelegate(delegate.as_deref()) };
        let selection = text.selectedRange();
        self.ivars().applying.set(true);
        unsafe { layout.replaceTextStorage(incoming) };
        self.ivars().applying.set(false);
        let length = incoming.length();
        let start = selection.location.min(length);
        text.setSelectedRange(objc2_foundation::NSRange::new(start, selection.length.min(length - start)));
    }

    /// Back in Read: the kept text goes back in, for the render to patch.
    fn restore_read(&self) {
        let Some((kept, cache, path)) = self.ivars().read_kept.take() else { return };
        let Some(text) = self.ivars().text.get() else { return };
        let (Some(storage), Some(layout)) = (unsafe { text.textStorage() }, unsafe { text.layoutManager() }) else { return };
        if path != *self.ivars().path.borrow() || cache.length != kept.length() {
            return;
        }
        let _span = crate::perf::span("render-restore");
        self.swap_storage(text, &layout, &storage, &kept);
        *self.ivars().read_cache.borrow_mut() = cache;
        self.ivars().read_restored.set(true);
    }

    /// Source and Split number their lines when the setting is on.
    /// Source and Split wrap long lines unless Wrap lines is off; Live and
    /// Read always wrap.
    fn apply_wrap(&self) {
        let (Some(scroll), Some(text)) = (self.ivars().scroll.get(), self.ivars().text.get()) else { return };
        let Some(container) = (unsafe { text.textContainer() }) else { return };
        let wrap = !matches!(self.mode(), Mode::Source | Mode::Split) || crate::source_status::wrap();
        if container.widthTracksTextView() == wrap {
            return;
        }
        const WIDE: f64 = 1.0e7;
        if wrap {
            text.setHorizontallyResizable(false);
            container.setWidthTracksTextView(true);
            text.setFrameSize(NSSize::new(scroll.contentSize().width, text.frame().size.height));
            text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            scroll.setHasHorizontalScroller(false);
        } else {
            container.setWidthTracksTextView(false);
            container.setContainerSize(NSSize::new(WIDE, WIDE));
            text.setMaxSize(NSSize::new(WIDE, WIDE));
            text.setHorizontallyResizable(true);
            text.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
            scroll.setHasHorizontalScroller(true);
        }
        text.sizeToFit();
    }

    fn place_gutter(&self, reset: bool) {
        let Some(gutter) = self.ivars().gutter.get() else { return };
        gutter.show(matches!(self.mode(), Mode::Source | Mode::Split), reset, &self.ivars().source.borrow());
    }

    /// Fill the text view for the current mode; `keep` holds the scroll
    /// position (a repaint), else the note shows from the top.
    /// Readers find the open note's own pictures (a portable `.smd`).
    fn sync_assets(&self) {
        let container = self.ivars().container.borrow();
        let assets = match container.as_ref() {
            Some(crate::note::Container::Portable { note: smd_portable::Note::Portable { document, .. } }) => Some(&document.assets),
            _ => None,
        };
        crate::pictures::set_assets(assets);
    }

    fn invalidate_read(&self, predicate: impl Fn(&smd_document::Block) -> bool) {
        self.ivars().read_cache.borrow_mut().invalidate(&predicate);
        self.ivars().split_cache.borrow_mut().invalidate(predicate);
    }

    fn render(&self, keep: bool) {
        let _span = crate::perf::span("render");
        self.sync_assets();
        let Some(text) = self.ivars().text.get() else { return };
        self.place_gutter(!keep);
        self.apply_wrap();
        // Read and Live size their content to the column, so their margins
        // come first; Source and Split take theirs from the gutter alone and
        // set them once the new text is in, so the outgoing text is never
        // laid out again for them (render-margins was 50-70 ms of a 60 KB
        // switch to Split).
        let margins_first = !matches!(self.mode(), Mode::Source | Mode::Split);
        if margins_first {
            let _span = crate::perf::span("render-margins");
            self.apply_margins();
        }
        if let Some(sidebar) = self.ivars().sidebar.get() {
            let _span = crate::perf::span("render-headings");
            sidebar.set_headings(crate::sidebar::headings(&self.ivars().source.borrow()));
        }
        let source = self.ivars().source.borrow().clone();
        let mode = self.mode();
        let (_, ink) = self.ink();
        let mut changes = style::Changes::default();
        let restored = self.ivars().read_restored.replace(false);
        if (!keep && !restored) || mode != Mode::Read {
            self.ivars().read_cache.take();
        }
        if !keep || mode != Mode::Split {
            self.ivars().split_cache.take();
        }
        let content = match mode {
            Mode::Read => {
                let window = self.ivars().window.get();
                let scale = window.map(|w| w.backingScaleFactor()).unwrap_or(2.0);
                let folder = self.picture_folder();
                let width = self.text_width();
                self.ivars().laid_width.set(width);
                let page = style::Page { scale, ink: &ink, folder: folder.as_deref(), width, steps: Some(&self.ivars().steps) };
                // Text first: formulas, figures and pictures not drawn yet
                // fill in as the drawing thread finishes them.
                let content = {
                    let _span = crate::perf::span("render-style");
                    crate::pictures::deferring(true, || style::update(
                        &source, &page, &self.ivars().appearance.borrow(),
                        unsafe { text.textStorage() }.map_or(0, |storage| storage.length()),
                        &mut self.ivars().read_cache.borrow_mut(), &mut self.ivars().read_slots.borrow_mut(), &mut changes,
                    ))
                };
                *self.ivars().read_slots.borrow_mut() = crate::pictures::take_slots();
                self.ivars().read_again.set(!self.ivars().read_slots.borrow().dirty.borrow().is_empty());
                content
            }
            Mode::Source | Mode::Split => {
                let _span = crate::perf::span("render-source");
                style::source(&source, &ink)
            }
            Mode::Live => {
                let _span = crate::perf::span("render-live");
                style::live(&source, &ink)
            }
        };
        let scroll = self.ivars().scroll.get();
        let origin = scroll.map(|scroll| scroll.contentView().bounds().origin);
        // Read keeps the block at the top in place (its pictures may have
        // changed size), other modes the point.
        let anchor = match (keep, mode == Mode::Read, scroll) {
            (true, true, Some(scroll)) => fill::source_anchor(scroll, text),
            _ => None,
        };
        let selection = text.selectedRange();
        // The editing modes lay out only what is asked for (the caret's
        // place, Live's widgets near the screen, Split's scroll sync); Read
        // keeps exact places for its anchors.
        if let Some(layout) = unsafe { text.layoutManager() } {
            if layout.allowsNonContiguousLayout() != (mode != Mode::Read) {
                layout.setAllowsNonContiguousLayout(mode != Mode::Read);
            }
        }
        self.ivars().applying.set(true);
        if let Some(storage) = unsafe { text.textStorage() } {
            let _span = crate::perf::span("render-set");
            let gutter = self.ivars().gutter.get();
            if let Some(gutter) = gutter {
                gutter.begin_render();
            }
            changes.apply(&storage, &content);
            if let Some(gutter) = gutter {
                gutter.end_render();
            }
        }
        if !margins_first {
            let _span = crate::perf::span("render-margins");
            self.apply_margins();
        }
        self.ivars().applying.set(false);
        if mode == Mode::Split {
            self.render_split();
        }
        self.update_widgets();
        // Links keep the colour Read gave them (the accent, a callout's own
        // colour on its fold title), with the pointing hand, not AppKit's blue.
        {
            let _span = crate::perf::span("render-links");
            crate::split::plain_links(&text);
        }
        text.setEditable(mode != Mode::Read);
        if let Some(spell) = self.ivars().spell.get() {
            let _span = crate::perf::span("render-spell");
            spell.refresh(mode != Mode::Read);
        }
        {
            let _span = crate::perf::span("render-find");
            crate::find_bar::refresh(&text);
        }
        let _scroll_span = crate::perf::span("render-scroll");
        match (keep, scroll, origin) {
            (true, Some(scroll), Some(origin)) => {
                if selection.end() <= unsafe { text.textStorage() }.map_or(0, |storage| storage.length()) {
                    text.setSelectedRange(selection);
                }
                let clip = scroll.contentView();
                clip.scrollToPoint(origin);
                scroll.reflectScrolledClipView(&clip);
                if let Some(anchor) = anchor {
                    fill::restore_source(scroll, text, anchor);
                }
            }
            (false, Some(scroll), _) => {
                // The very top, inset included (showing character 0 alone
                // can leave the top inset scrolled away).
                let clip = scroll.contentView();
                clip.scrollToPoint(NSPoint::new(0.0, 0.0));
                scroll.reflectScrolledClipView(&clip);
            }
            _ => text.scrollRangeToVisible(objc2_foundation::NSRange::new(0, 0)),
        }
        self.place_wide();
        if mode == Mode::Read {
            self.draw_later(scroll.map_or(0.0, |scroll| fraction_down(scroll)));
        }
    }

    /// Read's too-wide equations scroll sideways in their own strips
    /// (none in the other modes).
    pub(super) fn place_wide(&self) {
        let Some(text) = self.ivars().text.get() else { return };
        if self.mode() == Mode::Read {
            crate::wide::place(text, &self.ink().1.paper);
        } else {
            crate::wide::clear(text);
        }
    }

    /// Live restyles after an edit only the lines it touched (to the end
    /// when a code fence opened or closed), setting attributes in place:
    /// the text, caret and undo stay as they are.
    fn restyle_live(&self, previous: &str) {
        let _span = crate::perf::span("restyle");
        let Some(text) = self.ivars().text.get() else { return };
        let Some(storage) = (unsafe { text.textStorage() }) else { return };
        let source = self.ivars().source.borrow().clone();
        let (mut start, mut end) = crate::live_edit::changed_lines(previous, &source);
        // A callout restyles whole: its lines are one panel.
        let quoted = |line: &str| line.trim_start().starts_with('>');
        while start > 0 {
            let before = source[..start - 1].rfind('\n').map_or(0, |at| at + 1);
            if !quoted(&source[before..start]) {
                break;
            }
            start = before;
        }
        while end < source.len() && quoted(&source[end..]) {
            end = source[end..].find('\n').map_or(source.len(), |at| end + at + 1);
        }
        // So does a code block: its lines are one card.
        {
            let fence = |line: &str| {
                let line = line.trim_start();
                line.starts_with("```") || line.starts_with("~~~")
            };
            let mut open = None;
            let mut at = 0;
            for line in source[..start].split_inclusive('\n') {
                if fence(line) {
                    open = if open.is_some() { None } else { Some(at) };
                }
                at += line.len();
            }
            if let Some(open) = open {
                start = open;
                // On to the end of the closing fence line (or the note).
                let mut inside = true;
                let mut at = end.min(source.len());
                // `end` may already be past the close; otherwise find it.
                let mut scan = start;
                for line in source[start..].split_inclusive('\n') {
                    let next = scan + line.len();
                    if scan > start && fence(line) {
                        inside = false;
                        at = at.max(next);
                        break;
                    }
                    scan = next;
                }
                if inside {
                    at = source.len();
                }
                end = at;
            }
        }
        let (_, ink) = self.ink();
        // The code block the restyle starts inside, by its language.
        let fence = {
            let mut open: Option<&str> = None;
            for line in source[..start].lines() {
                let line = line.trim_start();
                if line.starts_with("```") || line.starts_with("~~~") {
                    open = if open.is_some() { None } else { Some(line) };
                }
            }
            open.map(style::fence_language)
        };
        // An edit in the front matter restyles it whole, from the top.
        let front = style::front_matter_end(&source);
        if self.mode() == Mode::Live && start < front {
            start = 0;
            end = end.max(front.min(source.len()));
        }
        let styled = if self.mode() != Mode::Live {
            style::source(&source[start..end], &ink)
        } else if start == 0 {
            style::live(&source[..end], &ink)
        } else {
            style::live_from(&source[start..end], fence.as_deref(), &ink)
        };
        let offset = source[..start].encode_utf16().count();
        let length = styled.length();
        if offset + length > storage.length() {
            return;
        }
        self.ivars().applying.set(true);
        storage.beginEditing();
        let mut at = 0;
        while at < length {
            let mut span = objc2_foundation::NSRange::new(0, 0);
            let attributes = unsafe { styled.attributesAtIndex_effectiveRange(at, &mut span) };
            unsafe { storage.setAttributes_range(Some(&attributes), objc2_foundation::NSRange::new(offset + span.location, span.length)) };
            at = (span.location + span.length).max(at + 1);
        }
        storage.endEditing();
        self.ivars().applying.set(false);
        self.update_widgets();
    }

    /// Live shows its block widgets for the caret where it is; other modes
    /// none. Returns the widgets still being drawn (pictures are watched
    /// while there are).
    fn update_widgets(&self) -> usize {
        let _span = crate::perf::span("widgets");
        let (Some(text), Some(widgets)) = (self.ivars().text.get(), self.ivars().widgets.get()) else { return 0 };
        if self.mode() != Mode::Live {
            widgets.clear(text);
            return 0;
        }
        self.sync_assets();
        let (scheme, ink) = self.ink();
        let scale = self.ivars().window.get().map(|w| w.backingScaleFactor()).unwrap_or(2.0);
        let folder = self.picture_folder();
        let width = self.text_width();
        let page = style::Page { scale, ink: &ink, folder: folder.as_deref(), width, steps: None };
        let look = format!("{width}:{scheme}:{}:{}:{}", self.ivars().appearance.borrow(), style::body(), crate::web_images::generation());
        let source = self.ivars().source.borrow().clone();
        let interim = self.ivars().window.get().is_some_and(|window| window.inLiveResize());
        let pending = widgets.update(text, &source, &page, &look, interim);
        if pending > 0 {
            self.watch_pictures();
        }
        pending
    }
}

/// How far down its document `scroll` shows, 0 to 1.
fn fraction_down(scroll: &NSScrollView) -> f64 {
    let height = scroll.documentView().map_or(0.0, |view| view.frame().size.height);
    if height <= 0.0 { 0.0 } else { scroll.contentView().bounds().origin.y / height }
}

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();


impl Delegate {
    /// Save in the note's own format; returns whether the file is now current.
    fn save(&self) -> bool {
        let Some(path) = self.ivars().path.borrow().clone() else { return self.save_as() };
        let text = self.ivars().source.borrow().clone();
        let mut container = self.ivars().container.borrow_mut();
        // Another app changed the file since Reze read it: ask before
        // writing over it.
        let outside = self.ivars().disk.get().and_then(|known| known.changed(&path));
        if outside.is_some() || self.ivars().conflict.get() {
            drop(container);
            match self.ask_outside_change(true) {
                Outside::KeepMine => {}
                Outside::Reload => {
                    self.reload_from_disk();
                    return false;
                }
                Outside::Cancel => return false,
            }
            container = self.ivars().container.borrow_mut();
        }
        let kept = container.get_or_insert(crate::note::Container::Markdown { bom: false });
        match crate::note::save(&path, kept, &text) {
            Ok(()) => {
                // An Untitled note's pictures follow it on its first save.
                let moved = self.move_untitled_pictures(&path, kept, &text);
                drop(container);
                if let Err(error) = moved {
                    alert(self.mtm(), &format!("Could not move the note’s images. {error}"), "");
                }
                self.ivars().disk.set(crate::note::Disk::read(&path));
                self.ivars().conflict.set(false);
                self.ivars().dirty.set(false);
                self.write_drafts();
                self.update_title();
                true
            }
            Err(error) => {
                drop(container);
                alert(self.mtm(), &format!("Could not save {}", path.display()), &error.to_string());
                false
            }
        }
    }

    /// Paper, margins, text size, line spacing and page numbers, as GTK's sheet.
    /// GTK's Export sheet, starting on format `start` (0 PDF, 1 Portable,
    /// 2 Markdown, 3 ZIP); then the chosen export.
    fn export_sheet(&self, start: usize) {
        let saved = self.ivars().pdf.borrow().clone();
        let Some((chosen, options)) = crate::export_sheet::choose(&saved, &self.ink().1, start) else { return };
        self.ivars().export_tab.set(chosen);
        let format = match (chosen, options) {
            (0, Some(options)) => {
                *self.ivars().pdf.borrow_mut() = options.clone();
                crate::export::Format::Pdf { options: options.to_string() }
            }
            (1, _) => crate::export::Format::Portable,
            (2, _) => crate::export::Format::Markdown,
            _ => crate::export::Format::Obsidian,
        };
        self.export(format);
    }

    /// Save first, ask where, then run the engine off the main thread.
    fn export(&self, format: crate::export::Format) {
        use objc2_app_kit::NSSavePanel;
        use objc2_foundation::NSURL;
        let mtm = self.mtm();
        if self.ivars().exporting.get() {
            alert(mtm, "An export is already in progress.", "");
            return;
        }
        let Some(source) = self.ivars().path.borrow().clone() else {
            alert(mtm, "Save the note before exporting.", "Open or save a note file first.");
            return;
        };
        if self.ivars().dirty.get() && !self.save() {
            return;
        }
        let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Note".into());
        let output = unsafe {
            let panel = NSSavePanel::savePanel(mtm);
            panel.setNameFieldStringValue(&NSString::from_str(&format!("{stem}.{}", format.extension())));
            if let Some(folder) = source.parent() {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
                panel.setDirectoryURL(Some(&url));
            }
            if panel.runModal() != NSModalResponseOK {
                return;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()) else { return };
            PathBuf::from(path.to_string())
        };
        self.ivars().exporting.set(true);
        let this = self.retain();
        let finished = std::sync::Arc::new(std::sync::Mutex::new(None::<Result<(), String>>));
        let slot = finished.clone();
        std::thread::spawn(move || {
            let result = crate::export::run(&source, &output, &format).map_err(|error| format!("{error:#}"));
            *slot.lock().unwrap() = Some(result);
        });
        // Poll from the main run loop; the export reports once it ends.
        let block = block2::RcBlock::new(move |timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            let Some(result) = finished.lock().unwrap().take() else { return };
            unsafe { timer.as_ref().invalidate() };
            this.ivars().exporting.set(false);
            match result {
                Ok(()) => alert(this.mtm(), "Export saved.", ""),
                Err(error) => alert(this.mtm(), "The export failed.", &error),
            }
        });
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, true, &block);
        }
    }
}

impl Delegate {
    /// Put the note on screen away into its tab slot.
    fn park(&self) -> crate::tabs::Parked {
        let ivars = self.ivars();
        let scroll = ivars.scroll.get().map_or(0.0, |scroll| scroll.contentView().bounds().origin.y);
        if let Some(path) = ivars.path.borrow().as_deref() {
            crate::positions::record(path, scroll);
        }
        crate::tabs::Parked {
            agent_tab: Cell::new(ivars.agent_tab.take()),
            path: ivars.path.borrow_mut().take(),
            source: std::mem::take(&mut *ivars.source.borrow_mut()),
            container: ivars.container.borrow_mut().take(),
            dirty: ivars.dirty.replace(false),
            mode: ivars.mode.get(),
            scroll,
            decks: ivars.steps.park(),
            disk: ivars.disk.take(),
            conflict: ivars.conflict.replace(false),
            untitled_assets: ivars.untitled_assets.take(),
        }
    }

    fn unpark(&self, tab: crate::tabs::Parked) {
        let ivars = self.ivars();
        ivars.agent_tab.set(tab.agent_tab.get());
        *ivars.path.borrow_mut() = tab.path;
        *ivars.source.borrow_mut() = tab.source;
        *ivars.container.borrow_mut() = tab.container;
        ivars.dirty.set(tab.dirty);
        ivars.mode.set(tab.mode);
        ivars.steps.unpark(tab.decks);
        ivars.disk.set(tab.disk);
        ivars.conflict.set(tab.conflict);
        *ivars.untitled_assets.borrow_mut() = tab.untitled_assets;
        style::reset_callouts();
        self.update_title();
        self.show();
        self.sync_sidebar();
        if let Some(scroll) = ivars.scroll.get() {
            let clip = scroll.contentView();
            clip.scrollToPoint(NSPoint::new(0.0, tab.scroll));
            scroll.reflectScrolledClipView(&clip);
        }
    }

    fn new_tab(&self, path: Option<PathBuf>, source: String, container: Option<crate::note::Container>) {
        let parked = self.park();
        let mode = parked.mode;
        {
            let mut tabs = self.ivars().tabs.borrow_mut();
            let current = tabs.current;
            tabs.slots[current] = parked;
            tabs.slots.insert(current + 1, crate::tabs::Parked::default());
            tabs.current = current + 1;
        }
        self.unpark(crate::tabs::Parked { path, source, container, dirty: false, mode, ..Default::default() });
    }

    fn switch_to(&self, index: usize) {
        let current = self.ivars().tabs.borrow().current;
        if index == current || index >= self.ivars().tabs.borrow().slots.len() {
            self.refresh_tabs();
            return;
        }
        let parked = self.park();
        let next = {
            let mut tabs = self.ivars().tabs.borrow_mut();
            tabs.slots[current] = parked;
            tabs.current = index;
            std::mem::take(&mut tabs.slots[index])
        };
        self.unpark(next);
    }

    /// Ask about unsaved changes to the note on screen (the shared
    /// reze_services::unsaved prompt): false means keep it open.
    fn confirm_current(&self) -> bool {
        use reze_services::unsaved;
        if !self.ivars().dirty.get() {
            return true;
        }
        let name = self.ivars().path.borrow().as_ref().and_then(|p| p.file_name()).map_or_else(|| crate::i18n::tr("Untitled"), |n| n.to_string_lossy().into_owned());
        // `ask` lays its buttons out from the right, the first the accent
        // default: Don't save | Cancel  Save, as the Mac convention.
        let order: Vec<unsaved::Choice> = unsaved::BUTTONS.iter().rev().copied().collect();
        let labels: Vec<&str> = order.iter().map(|choice| choice.label()).collect();
        let escape = order.iter().position(|choice| *choice == unsaved::ESCAPE).unwrap_or(1);
        let answer = crate::dialog::ask(&unsaved::title(&crate::i18n::tr(unsaved::TITLE), &name), Some(unsaved::BODY), None, &labels, escape);
        let choice = order.get(answer).copied().unwrap_or(unsaved::ESCAPE);
        match unsaved::step(choice, self.ivars().path.borrow().is_none()) {
            // save() runs Save as for an untitled note; a cancelled or
            // failed save keeps the note open.
            unsaved::Step::Save | unsaved::Step::SaveAs => unsaved::closes_after_save(self.save()),
            unsaved::Step::Close => true,
            unsaved::Step::Stay => false,
        }
    }

    /// Before quitting or closing the window: every unsaved tab is asked about.
    fn confirm_unsaved(&self) -> bool {
        let count = self.ivars().tabs.borrow().slots.len();
        for index in 0..count {
            let dirty = if index == self.ivars().tabs.borrow().current {
                self.ivars().dirty.get()
            } else {
                self.ivars().tabs.borrow().slots[index].dirty
            };
            if dirty {
                self.switch_to(index);
                if !self.confirm_current() {
                    return false;
                }
            }
        }
        true
    }

    fn close_current(&self) {
        if !self.confirm_current() {
            return;
        }
        if let Some(path) = self.ivars().path.borrow().clone() {
            crate::closed_tabs::closed(path);
        }
        let next = {
            let mut tabs = self.ivars().tabs.borrow_mut();
            if tabs.slots.len() <= 1 {
                None
            } else {
                let current = tabs.current;
                tabs.slots.remove(current);
                let index = current.min(tabs.slots.len() - 1);
                tabs.current = index;
                Some(std::mem::take(&mut tabs.slots[index]))
            }
        };
        match next {
            Some(tab) => self.unpark(tab),
            None => {
                let _ = self.park();
                self.show_welcome();
            }
        }
    }

    fn save_as(&self) -> bool {
        use objc2_app_kit::NSSavePanel;
        let mtm = self.mtm();
        let current = self.ivars().path.borrow().clone();
        let path = unsafe {
            let panel = NSSavePanel::savePanel(mtm);
            let name = current.as_ref().and_then(|p| p.file_name()).map_or("Untitled.md".into(), |n| n.to_string_lossy().into_owned());
            panel.setNameFieldStringValue(&NSString::from_str(&name));
            // An Untitled note starts in the new-note folder, as GTK's.
            let folder = current.as_ref().and_then(|p| p.parent()).map_or_else(crate::images::new_note_folder, Path::to_path_buf);
            let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
            panel.setDirectoryURL(Some(&url));
            if panel.runModal() != NSModalResponseOK {
                return false;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()) else { return false };
            PathBuf::from(path.to_string())
        };
        self.save_to(path)
    }

    /// Save the note as `path`, in the format its name asks for.
    fn save_to(&self, path: PathBuf) -> bool {
        // Markdown unless the name asks for Reze's portable note.
        // Pictures go with the note: embedded when it becomes portable,
        // written beside it when a portable note becomes Markdown.
        let from = self.ivars().path.borrow().as_ref().and_then(|current| current.parent().map(Path::to_path_buf));
        let text = self.ivars().source.borrow().clone();
        let converted = crate::note::save_as(&path, from.as_deref(), self.ivars().container.borrow().as_ref(), &text);
        let (container, packed) = match converted {
            Ok(converted) => converted,
            Err(error) => {
                alert(self.mtm(), &format!("Could not save {}", path.display()), &error.to_string());
                return false;
            }
        };
        *self.ivars().container.borrow_mut() = Some(container);
        if packed != text {
            *self.ivars().source.borrow_mut() = packed;
            self.show();
        }
        *self.ivars().path.borrow_mut() = Some(path.clone());
        let saved = self.save();
        if saved {
            crate::recent::add(&path);
            self.rebuild_recent();
        }
        saved
    }

    /// Show the open note's folder in the sidebar (unless the note is
    /// already under the listed folder) and highlight the note.
    fn sync_sidebar(&self) {
        let Some(sidebar) = self.ivars().sidebar.get() else { return };
        let Some(path) = self.ivars().path.borrow().clone() else { return };
        match sidebar.root() {
            Some(root) if path.starts_with(&root) => sidebar.select(&path),
            _ => {
                if let Some(folder) = path.parent() {
                    sidebar.show_folder(folder.to_path_buf(), Some(path.clone()));
                }
            }
        }
    }

    /// Slide the sidebar in when it was just shown.
    fn slide_sidebar(&self, hidden: bool) {
        if let (false, Some(sidebar)) = (hidden, self.ivars().sidebar.get()) {
            sidebar.slide_in();
        }
    }

    fn layout_sidebar(&self) {
        let (Some(sidebar), Some(scroll), Some(window)) = (self.ivars().sidebar.get(), self.ivars().scroll.get(), self.ivars().window.get()) else { return };
        let Some(content) = window.contentView() else { return };
        let bounds = content.bounds();
        let total = scroll.frame().origin.y + scroll.frame().size.height;
        let side = if self.ivars().sidebar_hidden.get() { 0.0 } else { crate::sidebar::WIDTH };
        // Source and Split keep GTK's status bar under the source pane.
        let coding = matches!(self.mode(), Mode::Source | Mode::Split);
        let low = if coding { crate::source_status::HEIGHT } else { 0.0 };
        let height = total - low;
        sidebar.pane.setHidden(side == 0.0);
        // Split shares the width evenly between the source and the reader.
        let room = bounds.size.width - side;
        let split = self.mode() == Mode::Split;
        let left = if split { (room / 2.0).floor() } else { room };
        scroll.setFrame(NSRect::new(NSPoint::new(side, low), NSSize::new(left, height)));
        if let Some(status) = self.ivars().status.get() {
            status.bar.setHidden(!coding);
            status.place(NSRect::new(NSPoint::new(side, 0.0), NSSize::new(left, low.max(1.0))));
        }
        if let Some(pane) = self.ivars().split.get() {
            pane.scroll.setHidden(!split);
            if split {
                pane.scroll.setFrame(NSRect::new(NSPoint::new(side + left + 1.0, 0.0), NSSize::new(room - left - 1.0, total)));
                let margin = crate::chrome_layout::reading_margin(room - left - 1.0, crate::reading::width(&self.ivars().appearance.borrow()));
                let padding = unsafe { pane.text.textContainer() }.map_or(5.0, |container| container.lineFragmentPadding());
                pane.text.setTextContainerInset(NSSize::new((margin - padding).max(0.0), 28.0));
            }
        }
        self.apply_zoom();
        self.refit();
        self.sync_chrome();
    }

    /// The tab pills follow the open notes.
    fn refresh_tabs(&self) {
        self.sync_chrome();
        // The session keeps the tabs a moment later.
        self.schedule_drafts();
    }

    fn rebuild_recent(&self) {
        let mtm = self.mtm();
        let Some(menu) = self.ivars().recent_menu.get().cloned().or_else(|| windows::recent_menu(mtm)) else { return };
        let notes = crate::recent::list();
        menu.removeAllItems();
        for (index, path) in notes.iter().enumerate() {
            let title = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let entry = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(&title), Some(sel!(openRecent:)), ns_string!(""))
            };
            entry.setTag(index as isize);
            entry.setToolTip(Some(&NSString::from_str(&path.to_string_lossy())));
            menu.addItem(&entry);
        }
        if !notes.is_empty() {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        let clear = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), ns_string!("Clear Menu"), Some(sel!(clearRecent:)), ns_string!(""))
        };
        menu.addItem(&clear);
        *self.ivars().recent.borrow_mut() = notes;
    }
}

/// The answer to "this note changed on disk".
enum Outside {
    KeepMine,
    Reload,
    Cancel,
}

impl Delegate {
    /// Every 1.5 s: a note another app changed reloads when it has no
    /// unsaved edits; with edits it is marked, and the one on screen asks.
    fn watch_disk(&self) {
        let this = self.retain();
        let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| this.check_disk());
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.5, true, &block);
        }
    }

    fn check_disk(&self) {
        let ivars = self.ivars();
        if ivars.asking.get() {
            return;
        }
        // Background tabs.
        let mut marked = false;
        {
            let mut tabs = ivars.tabs.borrow_mut();
            let current = tabs.current;
            for (index, slot) in tabs.slots.iter_mut().enumerate() {
                if index == current || slot.conflict {
                    continue;
                }
                let (Some(path), Some(known)) = (slot.path.clone(), slot.disk) else { continue };
                let Some(now) = known.changed(&path) else { continue };
                if slot.dirty {
                    slot.conflict = true;
                    marked = true;
                } else if let Ok((text, container)) = crate::note::open(&path) {
                    slot.source = text;
                    slot.container = Some(container);
                    slot.disk = Some(now);
                }
            }
        }
        if marked {
            self.refresh_tabs();
        }
        // The note on screen.
        let Some(path) = ivars.path.borrow().clone() else { return };
        let Some(known) = ivars.disk.get() else { return };
        let Some(now) = known.changed(&path) else { return };
        if !ivars.dirty.get() {
            self.reload_from_disk();
            return;
        }
        if ivars.conflict.get() {
            return;
        }
        ivars.conflict.set(true);
        self.refresh_tabs();
        match self.ask_outside_change(false) {
            Outside::Reload => self.reload_from_disk(),
            // Keep mine: this version on disk is acknowledged, so the next
            // save writes over it without asking again.
            Outside::KeepMine => {
                ivars.disk.set(Some(now));
                ivars.conflict.set(false);
                self.refresh_tabs();
            }
            Outside::Cancel => {}
        }
    }

    /// Ask what to do about a note another app changed under unsaved edits.
    fn ask_outside_change(&self, saving: bool) -> Outside {
        let name = self.ivars().path.borrow().as_ref().and_then(|p| p.file_name()).map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
        self.ivars().asking.set(true);
        let answer = crate::dialog::ask(
            &format!("“{name}” changed on disk"),
            Some("Another app changed this note while it has unsaved edits here. Keep yours to write them over the other version when you save, or reload to take the version on disk (your edits here are lost)."),
            None,
            &[if saving { "Save Mine" } else { "Keep Mine" }, "Reload from Disk", if saving { "Cancel" } else { "Decide Later" }],
            2,
        );
        self.ivars().asking.set(false);
        if answer == 0 {
            Outside::KeepMine
        } else if answer == 1 {
            Outside::Reload
        } else {
            Outside::Cancel
        }
    }

    /// Take the note's version on disk, keeping the place on the page.
    fn reload_from_disk(&self) {
        let ivars = self.ivars();
        let Some(path) = ivars.path.borrow().clone() else { return };
        let Ok((text, container)) = crate::note::open(&path) else { return };
        let place = ivars.scroll.get().map_or(0.0, |scroll| scroll.contentView().bounds().origin.y);
        *ivars.source.borrow_mut() = text;
        *ivars.container.borrow_mut() = Some(container);
        ivars.disk.set(crate::note::Disk::read(&path));
        ivars.conflict.set(false);
        ivars.dirty.set(false);
        self.update_title();
        self.show();
        if let Some(scroll) = ivars.scroll.get() {
            let clip = scroll.contentView();
            clip.scrollToPoint(NSPoint::new(0.0, place));
            scroll.reflectScrolledClipView(&clip);
        }
    }
}

impl Delegate {
    /// Keep the unsaved notes a second after the typing stops.
    fn schedule_drafts(&self) {
        if self.ivars().drafts_due.replace(true) {
            return;
        }
        let this = self.retain();
        let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            this.ivars().drafts_due.set(false);
            this.write_drafts();
        });
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0, false, &block);
        }
    }

    /// GTK's "Autosave existing notes": write the note 0.9 s after typing
    /// stops. Untitled notes, and ones changed on disk meanwhile, wait for
    /// Save (their words are kept as a draft either way).
    fn autosave_later(&self) {
        if !autosave_on() || self.ivars().path.borrow().is_none() {
            return;
        }
        let key = self as *const Self as usize;
        let turn = AUTOSAVE.with(|turns| {
            let mut turns = turns.borrow_mut();
            let turn = turns.entry(key).or_insert(0);
            *turn += 1;
            *turn
        });
        let this = self.retain();
        let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            if AUTOSAVE.with(|turns| turns.borrow().get(&key).copied()) != Some(turn) {
                return;
            }
            let ivars = this.ivars();
            let Some(path) = ivars.path.borrow().clone() else { return };
            let outside = ivars.disk.get().and_then(|known| known.changed(&path)).is_some();
            if ivars.dirty.get() && !ivars.conflict.get() && !outside {
                this.save();
            }
        });
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.9, false, &block) };
    }

    /// Every window's tabs and unsaved words, kept for the next launch.
    fn write_drafts(&self) {
        windows::write_session();
    }

    /// Bring back the last session's unsaved notes as unsaved tabs.
    fn restore_drafts(&self) {
        self.restore_session();
    }
}

thread_local! {
    static TYPEWRITER: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Whether typewriter scrolling is on (saved as `typewriter`).
thread_local! {
    static AUTOSAVE: RefCell<std::collections::HashMap<usize, u64>> = RefCell::new(std::collections::HashMap::new());
    static AUTOSAVE_ON: Cell<Option<bool>> = const { Cell::new(None) };
}

fn autosave_on() -> bool {
    AUTOSAVE_ON.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = crate::theme::load()["autosave"].as_bool().unwrap_or(true);
            cell.set(Some(on));
            on
        })
    })
}

fn typewriter_on() -> bool {
    TYPEWRITER.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = crate::theme::load()["typewriter"].as_bool().unwrap_or(false);
            cell.set(Some(on));
            on
        })
    })
}

impl Delegate {
    /// Keep the caret's line in the middle of the page while writing.
    fn centre_caret(&self) {
        let (Some(text), Some(scroll)) = (self.ivars().text.get(), self.ivars().scroll.get()) else { return };
        let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
        let caret = text.selectedRange();
        let length = unsafe { text.textStorage() }.map_or(0, |storage| storage.length());
        let at = caret.location.min(length.saturating_sub(1));
        let line = if length == 0 {
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0))
        } else {
            let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(objc2_foundation::NSRange::new(at, 1), std::ptr::null_mut()) };
            layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container)
        };
        let clip = scroll.contentView();
        let visible = clip.bounds();
        let middle = line.origin.y + text.textContainerInset().height + line.size.height / 2.0;
        let room = (text.frame().size.height - visible.size.height).max(0.0);
        let top = (middle - visible.size.height / 2.0).clamp(0.0, room);
        if (top - visible.origin.y).abs() > 1.0 {
            clip.scrollToPoint(NSPoint::new(visible.origin.x, top));
            scroll.reflectScrolledClipView(&clip);
        }
    }
}

/// `%20` and friends in a link, as the other apps decode them.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(byte) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn alert(_mtm: MainThreadMarker, message: &str, detail: &str) {
    crate::dialog::tell(message, Some(detail));
}

pub fn run() {
    START.get_or_init(std::time::Instant::now);
    let mtm = MainThreadMarker::new().expect("Reze must start on the main thread");
    services::install();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let delegate = Delegate::new(mtm);
    windows::register(&delegate);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

impl Delegate {
    /// For the probe: a second window, a tab dragged or moved between
    /// windows, the spelling menu on the first misspelling.
    fn probe_windows_and_spelling(&self, second: Option<String>, drag: Option<String>, detach: Option<usize>, move_tab: Option<usize>, spell_menu: bool) {
        let other = second.map(|path| {
            let next = self.new_window();
            if path != "-" {
                next.open_path(PathBuf::from(path));
            }
            next
        });
        if let Some(index) = detach {
            self.detach_tab(index, None);
        }
        if let Some(index) = move_tab {
            let target = other.clone().or_else(|| windows::all().into_iter().find(|window| !std::ptr::eq(&**window, self)));
            if let Some(target) = target {
                let before = target.ivars().tabs.borrow().slots.len();
                self.move_tab(index, &target, before);
            }
        }
        if let Some(how) = drag {
            // `N:dx,dy`: tab N, dragged right and up by points.
            let parsed = how.split_once(':').and_then(|(tab, by)| {
                let (dx, dy) = by.split_once(',')?;
                Some((tab.parse().ok()?, dx.parse().ok()?, dy.parse().ok()?))
            });
            match parsed {
                Some((tab, dx, dy)) => self.front().probe_drag_tab(tab, dx, dy),
                None => eprintln!("reze-probe drag {how}: not understood"),
            }
        }
        if spell_menu {
            let front = self.front();
            if let (Some(spell), Some(window)) = (front.ivars().spell.get(), front.ivars().window.get()) {
                spell.probe_menu(window);
            }
        }
        for window in windows::all() {
            if let Some(spell) = window.ivars().spell.get() {
                let (spelling, grammar) = spell.counts();
                eprintln!("reze-probe spelling marks={spelling} grammar marks={grammar}");
            }
        }
        // What each window shows once the queued clicks and drags are done.
        let this = self.retain();
        let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| this.probe_windows());
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.0, false, &block) };
    }
}

impl crate::steps::Host for Delegate {
    fn steps(&self) -> &crate::steps::Steps {
        &self.ivars().steps
    }

    fn follow(&self, target: &str) {
        self.follow_link(target);
    }

    fn reader(&self) -> Option<(Retained<NSWindow>, Retained<NSTextView>)> {
        if self.mode() != Mode::Read {
            return None;
        }
        Some((self.ivars().window.get()?.clone(), self.ivars().text.get()?.clone()))
    }

    fn repaint(&self) {
        self.invalidate_read(|b| crate::visual::kind(&b.language) == Some(crate::visual::Kind::Steps));
        if self.mode() == Mode::Read {
            self.render(true);
        }
    }

    fn ink(&self) -> style::Ink {
        Delegate::ink(self).1
    }

    fn switch_tab(&self, index: usize) {
        self.switch_to(index);
    }

    fn folder(&self) -> Option<PathBuf> {
        self.ivars().path.borrow().as_deref().and_then(|path| path.parent()).map(PathBuf::from)
    }
}

/// The chrome: what it shows, and what its controls do.
impl Delegate {
    fn sync_chrome(&self) {
        let Some(chrome) = self.ivars().chrome.get() else { return };
        let ivars = self.ivars();
        let tabs = ivars.tabs.borrow();
        let title = |path: Option<&std::path::Path>, dirty: bool| {
            let name = path.and_then(|path| path.file_name()).map_or_else(|| "Untitled".to_owned(), |name| name.to_string_lossy().into_owned());
            if dirty { format!("{name} \u{2022}") } else { name }
        };
        // A tab whose file another app changed under unsaved edits.
        let title = |path: Option<&std::path::Path>, dirty: bool, conflict: bool| {
            let name = title(path, dirty);
            if conflict { format!("\u{26A0}\u{FE0E} {name}") } else { name }
        };
        let titles = tabs
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                if index == tabs.current {
                    title(ivars.path.borrow().as_deref(), ivars.dirty.get(), ivars.conflict.get())
                } else {
                    title(slot.path.as_deref(), slot.dirty, slot.conflict)
                }
            })
            .collect();
        chrome.set_strip(crate::chrome_layout::Strip {
            tabs: titles,
            current: tabs.current,
            mode: ivars.mode.get(),
            split: self.ivars().window.get().and_then(|window| window.contentView()).is_some_and(|view| view.bounds().size.width >= crate::split::MIN_WIDTH),
            zoom: self.zoom(),
            locked: !ivars.unlocked.get(),
            sidebar: !ivars.sidebar_hidden.get(),
        });
    }

    fn zoom(&self) -> f64 {
        let zoom = self.ivars().zoom.get();
        if zoom <= 0.0 { 100.0 } else { zoom }
    }

    /// Lay the reader out in Split's right pane, in step with the source.
    fn render_split(&self) {
        let _span = crate::perf::span("split-render");
        let Some(pane) = self.ivars().split.get() else { return };
        self.sync_assets();
        let source = self.ivars().source.borrow().clone();
        let (_, ink) = self.ink();
        let scale = self.ivars().window.get().map(|w| w.backingScaleFactor()).unwrap_or(2.0);
        let folder = self.picture_folder();
        let width = match unsafe { pane.text.textContainer() } {
            Some(container) => container.size().width - 2.0 * container.lineFragmentPadding(),
            None => 400.0,
        };
        let page = style::Page { scale, ink: &ink, folder: folder.as_deref(), width, steps: None };
        let mut changes = style::Changes::default();
        let content = {
            let _span = crate::perf::span("split-style");
            crate::pictures::deferring(true, || style::update(
                &source, &page, &self.ivars().appearance.borrow(),
                unsafe { pane.text.textStorage() }.map_or(0, |storage| storage.length()),
                &mut self.ivars().split_cache.borrow_mut(), &mut self.ivars().split_slots.borrow_mut(), &mut changes,
            ))
        };
        *self.ivars().split_slots.borrow_mut() = crate::pictures::take_slots();
        self.ivars().split_again.set(!self.ivars().split_slots.borrow().dirty.borrow().is_empty());
        self.ivars().split_busy.set(true);
        {
            let _span = crate::perf::span("split-fill");
            pane.fill(&content, &changes);
        }
        self.ivars().split_busy.set(false);
        {
            let _span = crate::perf::span("split-sync");
            self.sync_split(false);
        }
        self.draw_later(fraction_down(&pane.scroll));
    }

    /// Re-render the reader a moment after typing stops.
    fn schedule_split(&self) {
        let generation = self.ivars().split_pending.get() + 1;
        self.ivars().split_pending.set(generation);
        let this = self.retain();
        let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            if this.ivars().split_pending.get() == generation && this.mode() == Mode::Split {
                this.render_split();
            }
        });
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.3, false, &block);
        }
    }

    /// One pane scrolled: the other follows (the reader leads only while
    /// the pointer is over it).
    fn follow_split(&self, notification: &NSNotification) {
        if self.mode() != Mode::Split || self.ivars().split_busy.get() {
            return;
        }
        let Some(pane) = self.ivars().split.get() else { return };
        let from_reader = notification.object().is_some_and(|object| std::ptr::eq(Retained::as_ptr(&pane.scroll.contentView()) as *const AnyObject, &*object as *const AnyObject));
        let pointer_on_reader = self.ivars().window.get().is_some_and(|window| {
            let point = window.mouseLocationOutsideOfEventStream();
            let local = pane.scroll.convertPoint_fromView(point, None);
            let bounds = pane.scroll.bounds();
            !pane.scroll.isHidden() && local.x >= 0.0 && local.y >= 0.0 && local.x < bounds.size.width && local.y < bounds.size.height
        });
        if from_reader != pointer_on_reader {
            return;
        }
        self.sync_split(from_reader);
    }

    fn sync_split(&self, from_reader: bool) {
        let (Some(pane), Some(scroll), Some(text)) = (self.ivars().split.get(), self.ivars().scroll.get(), self.ivars().text.get()) else { return };
        let anchors = crate::split::anchors(&pane.text);
        self.ivars().split_busy.set(true);
        if from_reader {
            crate::split::follow((&pane.scroll, &pane.text), (scroll, text), &anchors, true);
        } else {
            crate::split::follow((scroll, text), (&pane.scroll, &pane.text), &anchors, false);
        }
        self.ivars().split_busy.set(false);
    }

    /// A link in Read: a callout's fold, a place in the note, another note,
    /// a file or a web page.
    fn follow_link(&self, target: &str) {
        if crate::cells::follow(target) {
            return;
        }
        if let Some(number) = target.strip_prefix(style::CALLOUT_LINK).and_then(|n| n.parse().ok()) {
            style::toggle_callout(number);
            self.render(true);
            return;
        }
        if let Some(key) = target.strip_prefix(style::CODE_FOLD_LINK).and_then(|n| n.parse().ok()) {
            style::toggle_code(key);
            self.invalidate_read(|block| block.kind == smd_document::BlockKind::Code);
            self.render(true);
            return;
        }
        if let Some(key) = target.strip_prefix(style::CODE_COPY_LINK).and_then(|n| n.parse::<u64>().ok()) {
            if let Some(code) = style::code_source(key) {
                let board = objc2_app_kit::NSPasteboard::generalPasteboard();
                board.clearContents();
                board.setString_forType(&NSString::from_str(&code), unsafe { objc2_app_kit::NSPasteboardTypeString });
            }
            return;
        }
        if let Some(at) = target.strip_prefix(style::TASK_LINK).and_then(|n| n.parse().ok()) {
            services::tick_task(self, at);
            return;
        }
        if let Some(fragment) = target.strip_prefix('#') {
            self.show_anchor(&percent_decode(fragment));
            return;
        }
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        // The shared allowlist: web and mail links go to their apps; local
        // files open only as notes or pictures inside the note's folder or
        // workspace; every other scheme and network path is ignored.
        use smd_document::links::{classify, resolve_local, Link, LocalKind};
        let (decoded, fragment) = match classify(target) {
            Link::Web(url) | Link::Mail(url) => {
                if let Some(url) = objc2_foundation::NSURL::URLWithString(&NSString::from_str(&url)) {
                    workspace.openURL(&url);
                }
                return;
            }
            Link::Anchor(fragment) => {
                self.show_anchor(&fragment);
                return;
            }
            Link::Local { path, fragment } => (path, fragment),
            Link::Blocked => return,
        };
        let Some(folder) = self.ivars().path.borrow().as_ref().and_then(|path| path.parent().map(PathBuf::from)) else { return };
        let root = self.ivars().sidebar.get().and_then(|sidebar| sidebar.root());
        let mut roots = vec![folder.as_path()];
        roots.extend(root.as_deref());
        let mut found = resolve_local(&folder, &decoded, &roots);
        if found.is_none() && std::path::Path::new(&decoded).extension().is_none() {
            found = resolve_local(&folder, &format!("{decoded}.md"), &roots);
        }
        match found {
            Some((path, LocalKind::Note)) => {
                self.open_path(path);
                if !fragment.is_empty() {
                    self.show_anchor(&fragment);
                }
            }
            // A picture opens in its viewer (chosen by its type, never run).
            Some((path, LocalKind::Picture)) => {
                workspace.openURL(&objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())));
            }
            None => alert(
                self.mtm(),
                &format!("“{decoded}” was not opened"),
                "Links open notes and pictures in this note's folder or workspace only.",
            ),
        }
    }

    /// Scroll to the heading or equation an in-note link names.
    fn show_anchor(&self, fragment: &str) {
        let Some(text) = self.ivars().text.get() else { return };
        let Some(storage) = (unsafe { text.textStorage() }) else { return };
        let wanted = if fragment.starts_with("eq-") {
            fragment.to_owned()
        } else {
            let Some(slug) = smd_document::anchors::fragment_slug(fragment) else { return };
            slug
        };
        let key = NSString::from_str(style::ANCHOR);
        let length = storage.length();
        let mut at = 0;
        while at < length {
            let mut span = objc2_foundation::NSRange::new(0, 0);
            let value = unsafe { storage.attribute_atIndex_effectiveRange(&key, at, &mut span) };
            if let Some(names) = value.and_then(|value| value.downcast::<NSString>().ok()) {
                if names.to_string().lines().any(|name| name == wanted) {
                    self.scroll_to(objc2_foundation::NSRange::new(span.location, 0));
                    return;
                }
            }
            at = (span.location + span.length).max(at + 1);
        }
    }

    /// Scroll the `index`th heading (as Contents lists them) to the top.
    fn show_heading(&self, index: usize) {
        let (Some(text), Some(scroll)) = (self.ivars().text.get(), self.ivars().scroll.get()) else { return };
        let Some(storage) = (unsafe { text.textStorage() }) else { return };
        let range = match self.mode() {
            Mode::Read => {
                let key = NSString::from_str(style::HEADING);
                let length = storage.length();
                let mut at = 0;
                let mut found = None;
                while at < length {
                    let mut span = objc2_foundation::NSRange::new(0, 0);
                    let value = unsafe { storage.attribute_atIndex_effectiveRange(&key, at, &mut span) };
                    if let Some(number) = value.and_then(|value| value.downcast::<objc2_foundation::NSNumber>().ok()) {
                        if number.as_usize() == index {
                            found = Some(span);
                            break;
                        }
                    }
                    at = (span.location + span.length).max(at + 1);
                }
                found
            }
            _ => {
                let source = self.ivars().source.borrow();
                heading_line(&source, index).map(|offset| objc2_foundation::NSRange::new(source[..offset].encode_utf16().count(), 0))
            }
        };
        let Some(range) = range else { return };
        self.scroll_to(range);
    }

    /// Put `range`'s line at the top of the page.
    fn scroll_to(&self, range: objc2_foundation::NSRange) {
        let (Some(text), Some(scroll)) = (self.ivars().text.get(), self.ivars().scroll.get()) else { return };
        let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
        let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(range, std::ptr::null_mut()) };
        let line = layout.boundingRectForGlyphRange_inTextContainer(objc2_foundation::NSRange::new(glyphs.location, 1), &container);
        let clip = scroll.contentView();
        let top = (line.origin.y + text.textContainerInset().height - 12.0).max(0.0);
        let room = (text.frame().size.height - clip.bounds().size.height).max(0.0);
        clip.scrollToPoint(NSPoint::new(clip.bounds().origin.x, top.min(room)));
        scroll.reflectScrolledClipView(&clip);
        text.setSelectedRange(objc2_foundation::NSRange::new(range.location, 0));
    }

    fn open_search(&self) {
        self.open_search_for(None);
    }

    /// Show "Search across notes" over the window, for the sidebar's folder
    /// (or the open note's).
    fn open_search_for(&self, words: Option<&str>) {
        let Some(window) = self.ivars().window.get() else { return };
        let Some(content) = window.contentView() else { return };
        let panel = self.ivars().search_panel.get_or_init(|| {
            let this = self.retain();
            crate::search_panel::Panel::new(self.mtm(), content.bounds(), move |ask| this.search_answer(ask))
        });
        if unsafe { panel.superview() }.is_none() {
            panel.setFrame(content.bounds());
            content.addSubview(panel);
            crate::theme::appear(panel, 0.0);
        }
        let root = self
            .ivars()
            .sidebar
            .get()
            .and_then(|sidebar| sidebar.root())
            .or_else(|| self.ivars().path.borrow().as_deref().and_then(|path| path.parent()).map(Path::to_path_buf));
        panel.show(root, self.ink().1, words);
    }

    /// The quick switcher over the window: this window's tabs, the recent
    /// notes, and the notes under the sidebar's folder (or the note's).
    fn open_switcher(&self, query: Option<&str>) {
        use smd_document::switcher::Candidate;
        let Some(window) = self.ivars().window.get() else { return };
        let Some(content) = window.contentView() else { return };
        if let Some(panel) = self.ivars().search_panel.get() {
            panel.removeFromSuperview();
        }
        let panel = self.ivars().switcher.get_or_init(|| {
            let this = objc2::rc::Weak::from(self);
            crate::quick_switcher::Panel::new(self.mtm(), content.bounds(), move |ask| {
                if let Some(this) = this.load() {
                    this.switcher_answer(ask);
                }
            })
        });
        if unsafe { panel.superview() }.is_none() {
            panel.set_backdrop(crate::settings_panel::blurred_snapshot(&content, 24.0));
            panel.setFrame(content.bounds());
            content.addSubview(panel);
            crate::theme::appear(panel, 0.0);
        }
        let root = self
            .ivars()
            .sidebar
            .get()
            .and_then(|sidebar| sidebar.root())
            .or_else(|| self.ivars().path.borrow().as_deref().and_then(|path| path.parent()).map(Path::to_path_buf));
        let mut known = Vec::new();
        if let Some(path) = self.ivars().path.borrow().clone() {
            let mut item = Candidate::new(path, root.as_deref());
            (item.open, item.active) = (true, true);
            known.push(item);
        }
        for path in self.ivars().tabs.borrow().slots.iter().filter_map(|slot| slot.path.clone()) {
            let mut item = Candidate::new(path, root.as_deref());
            item.open = true;
            known.push(item);
        }
        for (rank, path) in crate::recent::list().into_iter().enumerate().filter(|(_, path)| path.is_file()) {
            let mut item = Candidate::new(path, root.as_deref());
            item.recent = Some(rank);
            known.push(item);
        }
        panel.show(root, self.ink().1, known, query);
    }

    fn switcher_answer(&self, ask: crate::quick_switcher::Ask) {
        if let Some(panel) = self.ivars().switcher.get() {
            panel.removeFromSuperview();
        }
        if let (Some(window), Some(text)) = (self.ivars().window.get(), self.ivars().text.get()) {
            window.makeFirstResponder(Some(text));
        }
        match ask {
            crate::quick_switcher::Ask::Close => {}
            crate::quick_switcher::Ask::Open(path) => self.open_path(path),
            crate::quick_switcher::Ask::Command(action) => {
                // Once the switcher is gone, through the responder chain as
                // its menu item sends it.
                let app = NSApplication::sharedApplication(self.mtm());
                let _: bool = unsafe { msg_send![&app, sendAction: action, to: std::ptr::null::<AnyObject>(), from: std::ptr::null::<AnyObject>()] };
            }
        }
    }

    fn search_answer(&self, ask: crate::search_panel::Ask) {
        if let Some(panel) = self.ivars().search_panel.get() {
            panel.removeFromSuperview();
        }
        let hit = match ask {
            crate::search_panel::Ask::Close => None,
            crate::search_panel::Ask::Open(hit) => Some(hit),
        };
        let Some(text) = self.ivars().text.get() else { return };
        if let Some(window) = self.ivars().window.get() {
            window.makeFirstResponder(Some(text));
        }
        let Some(hit) = hit else { return };
        self.open_path(hit.path.clone());
        if hit.line == 0 {
            return;
        }
        let shown = text.string().to_string();
        if let Some((start, length)) = crate::search::locate(&shown, &hit.matched, hit.nth) {
            let range = objc2_foundation::NSRange::new(start, length);
            text.setSelectedRange(range);
            text.scrollRangeToVisible(range);
            text.showFindIndicatorForRange(range);
        }
    }

    /// GTK's reading column: 90% of the pane less its gutters, centred.
    fn apply_margins(&self) {
        let (Some(scroll), Some(text)) = (self.ivars().scroll.get(), self.ivars().text.get()) else { return };
        // Source runs the pane's width, as GTK's code editor.
        let margin = match self.mode() {
            Mode::Source | Mode::Split => self.ivars().gutter.get().map_or(0.0, |gutter| gutter.width()).max(24.0),
            Mode::Read => self.read_column(scroll).1,
            _ => crate::chrome_layout::reading_margin(scroll.contentSize().width, crate::reading::width(&self.ivars().appearance.borrow())),
        };
        let padding = unsafe { text.textContainer() }.map_or(5.0, |container| container.lineFragmentPadding());
        let inset = text.textContainerInset();
        if (inset.width - (margin - padding)).abs() >= 0.5 {
            text.setTextContainerInset(NSSize::new((margin - padding).max(0.0), inset.height));
        }
    }

    /// The zoom magnifies the page as a whole (GTK's, like a PDF viewer's):
    /// the text keeps its width and scrolls sideways when larger.
    fn apply_zoom(&self) {
        self.sharpen_later();
        let (Some(scroll), Some(text)) = (self.ivars().scroll.get(), self.ivars().text.get()) else { return };
        let zoom = self.zoom() / 100.0;
        let shown = scroll.contentSize().width;
        self.apply_margins();
        if (zoom - 1.0).abs() < 1e-6 && (scroll.magnification() - 1.0).abs() < 1e-6 {
            return;
        }
        scroll.setAllowsMagnification(true);
        text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        let width = if zoom >= 1.0 { shown } else { shown / zoom };
        let height = text.frame().size.height;
        text.setFrameSize(NSSize::new(width, height));
        scroll.setHasHorizontalScroller(zoom > 1.0);
        let clip = scroll.contentView();
        let mut origin = clip.bounds().origin;
        let reading = self.mode() == Mode::Read;
        let first_zoom = scroll.magnification() <= 1.0 && zoom > 1.0;
        scroll.setMagnification(zoom);
        if !self.ivars().unlocked.get() || (reading && first_zoom) {
            let visible = clip.bounds().size.width;
            origin.x = if reading {
                crate::chrome_layout::read_zoom_origin(width, visible, text.textContainerInset().width)
            } else {
                ((width - visible) / 2.0).max(0.0)
            };
            clip.scrollToPoint(origin);
            scroll.reflectScrolledClipView(&clip);
        }
    }

    /// 200 ms after the zoom settles: when it needs sharper figures than
    /// are drawn, Read draws its figures again on the drawing thread at the
    /// same size (the last drawing stands in), so nothing moves.
    fn sharpen_later(&self) {
        let generation = self.ivars().sharpen_generation.get() + 1;
        self.ivars().sharpen_generation.set(generation);
        let this = objc2::rc::Weak::from(self);
        let block = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            let Some(this) = this.load() else { return };
            if this.ivars().sharpen_generation.get() != generation {
                return;
            }
            let backing = this.ivars().window.get().map_or(2.0, |window| window.backingScaleFactor());
            if crate::pictures::sharpen_for_zoom(this.zoom(), backing) && this.mode() == Mode::Read {
                this.ivars().read_cache.borrow_mut().invalidate(crate::read_patch::sized);
                this.render(true);
            }
        });
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.2, false, &block) };
    }

    fn chrome_command(&self, command: crate::chrome_layout::Command, at: NSRect) {
        use crate::chrome_layout::Command;
        match command {
            Command::Sidebar => {
                let hidden = !self.ivars().sidebar_hidden.get();
                self.ivars().sidebar_hidden.set(hidden);
                self.layout_sidebar();
                self.slide_sidebar(hidden);
            }
            Command::OpenFolder => unsafe { msg_send![self, openFolder: None::<&AnyObject>] },
            Command::OpenNote => unsafe { msg_send![self, openDocument: None::<&AnyObject>] },
            Command::Save => unsafe { msg_send![self, saveDocument: None::<&AnyObject>] },
            Command::Undo | Command::Redo => {
                if let Some(manager) = self.ivars().text.get().and_then(|text| text.undoManager()) {
                    if command == Command::Undo {
                        manager.undo();
                    } else {
                        manager.redo();
                    }
                }
            }
            Command::Find => self.find(crate::find_bar::Action::Open),
            Command::Share => self.share(at),
            Command::Repair => crate::app::services::repair_latex(self),
            Command::More => self.more_menu(at),
            Command::Export => self.export_sheet(self.ivars().export_tab.get()),
            Command::Settings => self.open_settings(),
            Command::Tab(index) => self.switch_to(index),
            Command::CloseTab(index) => {
                self.switch_to(index);
                self.close_current();
            }
            Command::DragTab(index) => self.drag_tab(index, at),
            Command::NewTab => unsafe { msg_send![self, newDocument: None::<&AnyObject>] },
            Command::Mode(mode) => self.set_mode(mode),
            Command::Zoom(zoom) => {
                self.ivars().zoom.set(zoom.clamp(crate::chrome_layout::ZOOM_MIN, crate::chrome_layout::ZOOM_MAX));
                self.apply_zoom();
                self.sync_chrome();
            }
            Command::ZoomReset => {
                self.ivars().zoom.set(100.0);
                self.apply_zoom();
                self.sync_chrome();
            }
            Command::Fullscreen => {
                if let Some(window) = self.ivars().window.get() {
                    window.toggleFullScreen(None);
                }
            }
            Command::Lock => {
                self.ivars().unlocked.set(!self.ivars().unlocked.get());
                let _ = crate::theme::save("centerLock", json!(!self.ivars().unlocked.get()));
                self.apply_zoom();
                self.sync_chrome();
            }
        }
    }

    /// A menu under a chrome control: GTK's drawn popover menu, whose
    /// choice sends the item's action to the app as its menu item did.
    fn chrome_menu(&self, at: NSRect, items: &[(&str, Option<Sel>, Option<&'static str>, &str)]) {
        let Some(chrome) = self.ivars().chrome.get() else { return };
        let entries = items
            .iter()
            .map(|(title, action, icon, keys)| match (title.is_empty(), action) {
                (true, _) => crate::popmenu::Entry::separator(),
                (false, Some(_)) => crate::popmenu::Entry::new(crate::i18n::tr(title)).with(*icon, keys),
                (false, None) => crate::popmenu::Entry { enabled: false, ..crate::popmenu::Entry::new(crate::i18n::tr(title)).with(*icon, keys) },
            })
            .collect();
        let actions: Vec<Option<Sel>> = items.iter().map(|(_, action, _, _)| *action).collect();
        let app = objc2::rc::Weak::from(self);
        let view: &NSView = chrome;
        crate::popmenu::show(view, at, entries, false, move |index| {
            let (Some(app), Some(Some(action))) = (app.load(), actions.get(index)) else { return };
            let _: *mut AnyObject = unsafe { msg_send![&*app, performSelector: *action, withObject: std::ptr::null::<AnyObject>()] };
        });
    }

    /// Less frequent note actions, and the note's counts (GTK's ⋮ menu).
    fn more_menu(&self, at: NSRect) {
        self.ivars().more_anchor.set((at.origin.x, at.origin.y, at.size.width, at.size.height));
        let source = self.ivars().source.borrow().clone();
        let words = source.split_whitespace().count();
        let characters = source.chars().filter(|c| !c.is_whitespace()).count();
        let minutes = words.div_ceil(200).max(1);
        let stats = format!("{words} words · {characters} characters · {minutes} min read");
        // GTK's: Insert image or file, Reopen closed tab (greyed with
        // nothing to reopen), Save as, Quick switcher; Fix LaTeX and Share
        // when the header has no room for them; then the counts.
        let reopen = crate::closed_tabs::any().then_some(sel!(reopenClosedTab:));
        let mut items: Vec<(&str, Option<Sel>, Option<&'static str>, &str)> = vec![
            ("Insert image or file…", Some(sel!(insertMedia:)), Some("Image"), ""),
            ("Reopen closed tab", reopen, Some("Undo"), "⇧⌘T"),
            ("Save as", Some(sel!(saveDocumentAs:)), Some("FloppyDisk"), "⇧⌘S"),
            ("Quick switcher", Some(sel!(quickSwitcher:)), Some("File"), "⌘P"),
        ];
        let narrow = self.ivars().window.get().and_then(|window| window.contentView()).is_some_and(|view| view.bounds().size.width < crate::chrome_layout::NARROW);
        if narrow {
            items.push(("Fix LaTeX", Some(sel!(chromeRepair:)), Some("Wrench"), ""));
            items.push(("Share note", Some(sel!(chromeShare:)), Some("ShareNetwork"), ""));
        }
        items.push(("", None, None, ""));
        items.push((stats.as_str(), None, None, ""));
        self.chrome_menu(at, &items);
    }

    /// Share the note through macOS (Mail, Messages, AirDrop…).
    fn share(&self, at: NSRect) {
        let Some(chrome) = self.ivars().chrome.get() else { return };
        let item: Retained<AnyObject> = match self.ivars().path.borrow().as_ref() {
            Some(path) => Retained::into_super(Retained::into_super(objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())))),
            None => Retained::into_super(Retained::into_super(NSString::from_str(&self.ivars().source.borrow()))),
        };
        let items = NSArray::from_retained_slice(&[item]);
        let picker = unsafe { objc2_app_kit::NSSharingServicePicker::initWithItems(objc2_app_kit::NSSharingServicePicker::alloc(), &items) };
        picker.showRelativeToRect_ofView_preferredEdge(at, chrome, objc2_foundation::NSRectEdge::MaxY);
    }

    /// For the probe: click a chrome control, through the window as a
    /// person's click arrives.
    fn probe_click(&self, name: &str) {
        use crate::chrome_layout::Command;
        if let Some(target) = name.strip_prefix("link:") {
            return self.probe_click_link(target);
        }
        let command = match name {
            "settings" => Command::Settings,
            "export" => Command::Export,
            "more" => Command::More,
            "sidebar" => Command::Sidebar,
            "lock" => Command::Lock,
            "new" => Command::NewTab,
            "zoom" => Command::Zoom(self.zoom()),
            _ => match name.strip_prefix("mode:").and_then(|m| m.parse().ok()) {
                Some(mode) => Command::Mode(mode),
                None => match name.strip_prefix("tab:").and_then(|m| m.parse().ok()) {
                    Some(tab) => Command::Tab(tab),
                    None => return eprintln!("reze-probe click {name}: unknown"),
                },
            },
        };
        let (Some(chrome), Some(window)) = (self.ivars().chrome.get(), self.ivars().window.get()) else { return };
        let Some(point) = chrome.locate(command) else { return eprintln!("reze-probe click {name}: not shown") };
        let app = NSApplication::sharedApplication(self.mtm());
        for kind in [objc2_app_kit::NSEventType::LeftMouseDown, objc2_app_kit::NSEventType::LeftMouseUp] {
            if let Some(event) = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                point,
                objc2_app_kit::NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            ) {
                app.postEvent_atStart(&event, false);
            }
        }
        eprintln!("reze-probe click {name} at {:.0},{:.0}", point.x, point.y);
    }
}

impl Delegate {
    /// For the probe: a real click on the first text in Read linking to
    /// `target`, through the page's click monitor.
    fn probe_click_link(&self, target: &str) {
        let (Some(text), Some(window)) = (self.ivars().text.get(), self.ivars().window.get()) else { return };
        let (Some(storage), Some(layout), Some(container)) = (unsafe { text.textStorage() }, unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
        let length = storage.length();
        let mut at = 0;
        let mut found = None;
        while at < length {
            let mut span = objc2_foundation::NSRange::new(0, 0);
            let value = unsafe { storage.attribute_atIndex_effectiveRange(objc2_app_kit::NSLinkAttributeName, at, &mut span) };
            if value.and_then(|value| value.downcast::<NSString>().ok()).is_some_and(|link| {
                // `prefix*` clicks the first link starting with `prefix`.
                let link = link.to_string();
                link == target || target.strip_suffix('*').is_some_and(|prefix| link.starts_with(prefix))
            }) {
                found = Some(span);
                break;
            }
            at = (span.location + span.length).max(at + 1);
        }
        let Some(span) = found else { return eprintln!("reze-probe click link:{target}: not found") };
        layout.ensureLayoutForTextContainer(&container);
        let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(objc2_foundation::NSRange::new(span.location, 1), std::ptr::null_mut()) };
        let rect = layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
        let origin = text.textContainerOrigin();
        let inside = NSPoint::new(rect.origin.x + origin.x + rect.size.width / 2.0, rect.origin.y + origin.y + rect.size.height / 2.0);
        text.scrollRangeToVisible(span);
        let point = text.convertPoint_toView(inside, None);
        let app = NSApplication::sharedApplication(self.mtm());
        for kind in [objc2_app_kit::NSEventType::LeftMouseDown, objc2_app_kit::NSEventType::LeftMouseUp] {
            if let Some(event) = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                point,
                objc2_app_kit::NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            ) {
                app.postEvent_atStart(&event, false);
            }
        }
        eprintln!("reze-probe click link:{target} at {:.0},{:.0}", point.x, point.y);
    }
}

/// Where the `index`th heading's line starts in `source` (ATX headings
/// outside fences, as the Contents list counts them).
fn heading_line(source: &str, index: usize) -> Option<usize> {
    let mut fence: Option<char> = None;
    let mut count = 0;
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let mark = trimmed.chars().next();
        if let Some(open) = fence {
            if trimmed.starts_with(&open.to_string().repeat(3)) {
                fence = None;
            }
        } else if matches!(mark, Some('`' | '~')) && trimmed.starts_with(&mark.unwrap().to_string().repeat(3)) {
            fence = mark;
        } else {
            let hashes = trimmed.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with([' ', '\t']) {
                if count == index {
                    return Some(offset);
                }
                count += 1;
            }
        }
        offset += line.len();
    }
    None
}

/// The first window's frame inside the screen's visible area (menu bar and
/// Dock excluded): 88% wide up to 1680 points, 90% tall, centred.
fn first_frame(visible: NSRect) -> NSRect {
    let width = (visible.size.width * 0.88).min(1680.0).max(640.0_f64.min(visible.size.width));
    let height = (visible.size.height * 0.90).max(420.0_f64.min(visible.size.height));
    NSRect::new(
        NSPoint::new(
            visible.origin.x + (visible.size.width - width) / 2.0,
            visible.origin.y + (visible.size.height - height) / 2.0,
        ),
        NSSize::new(width, height),
    )
}

/// Python cells (`crate::cells`): Read paints again when one starts or
/// ends; "Set up Python" opens Settings › Python.
impl Delegate {
    fn cell_event(&self, event: crate::cells::Event) {
        self.invalidate_read(|b| crate::cells::is_cell(&b.language) || crate::visual::kind(&b.language) == Some(crate::visual::Kind::Steps));
        match event {
            crate::cells::Event::Repaint => match self.mode() {
                Mode::Read => self.render(true),
                Mode::Split => self.render_split(),
                _ => {}
            },
            crate::cells::Event::Settings => {
                self.open_settings();
                crate::python_settings::show();
            }
        }
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn the_first_window_fills_most_of_the_screen_centred() {
        let visible = NSRect::new(NSPoint::new(0.0, 70.0), NSSize::new(1920.0, 985.0));
        let frame = first_frame(visible);
        assert!((frame.size.width - 1680.0).abs() < 0.5);
        assert!((frame.size.height - 886.5).abs() < 0.5);
        assert!((frame.origin.x - 120.0).abs() < 0.5);
        assert!((frame.origin.y - (70.0 + 49.25)).abs() < 0.5);
        let laptop = first_frame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 870.0)));
        assert!((laptop.size.width - 1267.2).abs() < 0.5);
        let tiny = first_frame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0)));
        assert!(tiny.size.width <= 600.0 && tiny.size.height <= 400.0);
    }
}

impl Delegate {
    /// The find bar over the note (`crate::find_bar`).
    fn find(&self, action: crate::find_bar::Action) {
        let (Some(scroll), Some(text)) = (self.ivars().scroll.get(), self.ivars().text.get()) else { return };
        crate::find_bar::act(scroll, text, self.ink().1, action);
    }

    /// The reading font and centre lock as saved.
    fn reading_loaded(&self) {
        let value = self.ivars().appearance.borrow().clone();
        crate::reading::apply(&value);
        self.ivars().unlocked.set(!crate::reading::center_lock(&value));
    }

    /// Settings changed the reading font or width.
    /// Settings (one window for all) changed the reading font or width:
    /// every window lays its note out again.
    fn reading_changed(&self) {
        let saved = crate::theme::load();
        crate::reading::apply(&saved);
        for window in windows::all() {
            *window.ivars().appearance.borrow_mut() = saved.clone();
            window.apply_zoom();
            window.render(true);
            if window.mode() == Mode::Split {
                window.layout_sidebar();
            }
        }
    }
}
