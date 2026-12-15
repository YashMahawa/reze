//! The quick switcher (⌘P), as GTK's: a card over the dimmed window, drawn
//! like "Search across notes", listing the open tabs, recent notes and
//! every note under the folder, ranked as GTK ranks them
//! (`smd_document::switcher`); `>` lists commands. The arrows move, Return
//! opens, a click opens, Escape closes.

use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::NSAccessibility as _;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent, NSFont, NSResponder,
    NSScrollView, NSTableColumn, NSTableRowView, NSTableView, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewSelectionHighlightStyle, NSTableViewStyle, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{ns_string, NSIndexSet, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use smd_document::switcher::{rank, Candidate, MAX_RESULTS};

use crate::chrome::{draw_text, icon, manrope, mix, outline, round, width};
use crate::style::Ink;

/// What the switcher asks of the window.
pub enum Ask {
    Open(PathBuf),
    /// A `>` command: the menu action to send.
    Command(Sel),
    Close,
}

type Handler = Box<dyn Fn(Ask)>;

/// The `>` commands: the app's menu actions under GTK's labels, with the
/// Mac keys.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("New note", "newDocument:", "⌘T"),
    ("New window", "newWindow:", "⌘N"),
    ("Open note", "openDocument:", "⌘O"),
    ("Open folder", "openFolder:", "⇧⌘O"),
    ("Save note", "saveDocument:", "⌘S"),
    ("Save as", "saveDocumentAs:", "⇧⌘S"),
    ("Close note tab", "closeTab:", "⌘W"),
    ("Reopen closed tab", "reopenClosedTab:", "⇧⌘T"),
    ("Export PDF…", "exportPDF:", "⌘E"),
    ("Search across notes", "searchNotes:", "⇧⌘F"),
    ("Live mode", "showLive:", "⌘1"),
    ("Source mode", "showSource:", "⌘2"),
    ("Read mode", "showRead:", "⌘3"),
    ("Split mode", "showSplit:", "⌘4"),
    ("Find in note", "findInNote:", "⌘F"),
    ("Find and replace", "findReplace:", "⌥⌘F"),
    ("Zoom in", "zoomIn:", "⌘+"),
    ("Zoom out", "zoomOut:", "⌘-"),
    ("Reset zoom", "zoomReset:", "⌘0"),
    ("Toggle fullscreen", "studyFullscreen:", "⌃⌘F"),
    ("Next tab", "nextTab:", "⇧⌘]"),
    ("Previous tab", "previousTab:", "⇧⌘["),
    ("Move tab left", "moveTabLeft:", ""),
    ("Move tab right", "moveTabRight:", ""),
    ("Move to new window", "detachTab:", ""),
    ("Toggle typewriter scrolling", "toggleTypewriter:", ""),
    ("Settings", "showSettings:", "⌘,"),
];

/// The `>` commands as switcher candidates, in the interface language.
pub fn commands() -> Vec<Candidate> {
    COMMANDS.iter().map(|(label, action, keys)| Candidate::command(&crate::i18n::tr(label), action, (*keys).to_owned())).collect()
}

thread_local! {
    static INK: RefCell<Option<Ink>> = const { RefCell::new(None) };
}

fn with_ink<R>(paint: impl FnOnce(&Ink) -> R) -> Option<R> {
    INK.with(|ink| ink.borrow().as_ref().map(paint))
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn inside(r: NSRect, point: NSPoint) -> bool {
    point.x >= r.origin.x && point.x < r.origin.x + r.size.width && point.y >= r.origin.y && point.y < r.origin.y + r.size.height
}

const ROW: f64 = 54.0;

/// The card and its parts, in a window `size`.
struct Spots {
    card: NSRect,
    close: NSRect,
    field: NSRect,
    status: f64,
    list: NSRect,
    hint: f64,
}

fn spots(size: NSSize) -> Spots {
    let w = (size.width - 80.0).clamp(320.0, 640.0);
    let h = (size.height - 80.0).clamp(240.0, 540.0);
    let card = rect(((size.width - w) / 2.0).round(), ((size.height - h) / 2.0).round(), w, h);
    let (x, y) = (card.origin.x, card.origin.y);
    Spots {
        card,
        close: rect(x + w - 54.0, y + 10.0, 36.0, 36.0),
        field: rect(x + 18.0, y + 56.0, w - 36.0, 40.0),
        status: y + 118.0,
        list: rect(x + 18.0, y + 138.0, w - 36.0, (h - 138.0 - 48.0).max(ROW)),
        hint: y + h - 24.0,
    }
}

// ---- The list -------------------------------------------------------------

#[derive(Default)]
pub struct ListState {
    items: RefCell<Vec<Candidate>>,
    /// The shown rows: an item and the name letters that matched.
    shown: RefCell<Vec<(usize, Vec<usize>)>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeSwitcherList"]
    #[ivars = ListState]
    pub struct List;

    unsafe impl NSObjectProtocol for List {}
    unsafe impl NSControlTextEditingDelegate for List {}

    unsafe impl NSTableViewDataSource for List {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _view: &NSTableView) -> NSInteger {
            self.ivars().shown.borrow().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for List {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn cell_for(&self, view: &NSTableView, _column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            let (index, letters) = self.ivars().shown.borrow().get(row as usize).cloned().unwrap_or_default();
            let item = self.ivars().items.borrow().get(index).cloned();
            item.map(|item| Retained::into_super(NoteCell::new(view.mtm(), item, letters)))
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_for(&self, view: &NSTableView, _row: NSInteger) -> Option<Retained<NSTableRowView>> {
            let row: Retained<Row> = unsafe { msg_send![Row::alloc(view.mtm()), init] };
            Some(Retained::into_super(row))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height(&self, _view: &NSTableView, _row: NSInteger) -> f64 {
            ROW
        }
    }
);

define_class!(
    #[unsafe(super(NSTableRowView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeSwitcherRow"]
    pub struct Row;

    impl Row {
        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, _dirty: NSRect) {}

        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _dirty: NSRect) {
            with_ink(|ink| {
                ink.raised.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), 12.0, 12.0).fill();
            });
        }

        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool {
            false
        }
    }
);

pub struct CellState {
    item: Candidate,
    letters: Vec<usize>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeSwitcherCell"]
    #[ivars = CellState]
    pub struct NoteCell;

    impl NoteCell {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let scale = self.window().map_or(2.0, |window| window.backingScaleFactor());
            let CellState { item, letters } = self.ivars();
            with_ink(|ink| {
                let command = item.action.is_some();
                if let Some(image) = icon(if command { "Keyboard" } else { "File" }, &ink.muted, 20.0, scale) {
                    image.drawInRect(rect(14.0, (bounds.size.height - 20.0) / 2.0, 20.0, 20.0));
                }
                // On the right: a command's keys, or Current, Open, Recent.
                // A command's keys go under its name, as GTK's subtitle.
                let badge = if command {
                    String::new()
                } else if item.active {
                    crate::i18n::tr("Current")
                } else if item.open {
                    crate::i18n::tr("Open")
                } else if item.recent.is_some() {
                    crate::i18n::tr("Recent")
                } else {
                    String::new()
                };
                // GTK's badge: 15 px semibold on the tertiary container.
                let small = if command { crate::chrome::ui_font(13.0, 600.0) } else { crate::chrome::ui_font(15.0, 650.0) };
                let mut right = bounds.size.width - 10.0;
                if !badge.is_empty() {
                    let (pad, tall) = if command { (10.0, 24.0) } else { (12.0, 34.0) };
                    let span = width(&badge, &small).ceil() + 2.0 * pad;
                    let pill = rect(right - span, (bounds.size.height - tall) / 2.0, span, tall);
                    if !command {
                        round(pill, tall / 2.0, &ink.tertiary);
                    }
                    draw_text(&badge, &small, if command { &ink.muted } else { &ink.on_tertiary }, pill.origin.x + pad, bounds.size.height / 2.0, span);
                    right = pill.origin.x - 10.0;
                }
                // The name, its matched letters bold; the folder under it.
                let x = 48.0;
                let regular = crate::chrome::ui_font(15.0, 600.0);
                let bold = crate::chrome::ui_font(15.0, 800.0);
                let subtitle = if command {
                    item.hint.clone()
                } else if item.parent.is_empty() {
                    crate::i18n::tr("Workspace folder")
                } else {
                    item.parent.clone()
                };
                let name_middle = if subtitle.is_empty() { bounds.size.height / 2.0 } else { bounds.size.height / 2.0 - 9.0 };
                let mut at = x;
                for (piece, strong) in pieces(&item.name, letters) {
                    if at >= right {
                        break;
                    }
                    at += draw_text(&piece, if strong { &bold } else { &regular }, &ink.text, at, name_middle, right - at) - 1.0;
                }
                if !subtitle.is_empty() {
                    draw_text(&subtitle, &crate::chrome::ui_font(13.0, 400.0), &ink.muted, x, bounds.size.height / 2.0 + 11.0, right - x);
                }
            });
        }
    }
);

impl NoteCell {
    fn new(mtm: MainThreadMarker, item: Candidate, letters: Vec<usize>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CellState { item, letters });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityStaticTextRole }));
        let item = &this.ivars().item;
        let label = if item.parent.is_empty() || item.action.is_some() { item.name.clone() } else { format!("{}, {}", item.name, item.parent) };
        this.setAccessibilityLabel(Some(&NSString::from_str(&label)));
        this
    }
}

/// `name` in runs: (text, matched).
fn pieces(name: &str, letters: &[usize]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (index, letter) in name.chars().enumerate() {
        let strong = letters.contains(&index);
        match out.last_mut() {
            Some((text, was)) if *was == strong => text.push(letter),
            _ => out.push((letter.to_string(), strong)),
        }
    }
    out
}

// ---- The panel ------------------------------------------------------------

#[derive(Default)]
pub struct PanelState {
    /// Each opening's number: a slower folder walk from an older one is dropped.
    generation: Cell<u64>,
    field: OnceCell<Retained<NSTextField>>,
    table: OnceCell<Retained<NSTableView>>,
    scroll: OnceCell<Retained<NSScrollView>>,
    list: OnceCell<Retained<List>>,
    handler: OnceCell<Handler>,
    /// The page under the switcher, blurred once on opening (GTK's scrim).
    backdrop: RefCell<Option<Retained<objc2_app_kit::NSImage>>>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeSwitcherPanel"]
    #[ivars = PanelState]
    pub struct Panel;

    impl Panel {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.paint();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let at = spots(self.bounds().size);
            if inside(at.close, point) || !inside(at.card, point) {
                self.ask(Ask::Close);
            }
        }

        /// Clicks and scrolls stay in the panel, off the note beneath.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, _event: &NSEvent) {}

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.ask(Ask::Close);
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            unsafe { msg_send![super(self), setFrameSize: size] }
            self.place();
        }

        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _notification: &NSNotification) {
            self.refresh();
        }

        /// The field keeps the keyboard: the arrows move through the list,
        /// Return opens, Escape closes.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn field_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            let used = selector == sel!(moveDown:)
                || selector == sel!(moveUp:)
                || selector == sel!(pageDown:)
                || selector == sel!(scrollPageDown:)
                || selector == sel!(pageUp:)
                || selector == sel!(scrollPageUp:)
                || selector == sel!(insertNewline:)
                || selector == sel!(cancelOperation:);
            if selector == sel!(moveDown:) {
                self.step(1);
            } else if selector == sel!(moveUp:) {
                self.step(-1);
            } else if selector == sel!(pageDown:) || selector == sel!(scrollPageDown:) {
                self.step(8);
            } else if selector == sel!(pageUp:) || selector == sel!(scrollPageUp:) {
                self.step(-8);
            } else if selector == sel!(insertNewline:) {
                self.activate(None);
            } else if selector == sel!(cancelOperation:) {
                self.ask(Ask::Close);
            }
            used
        }

        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, table: &NSTableView) {
            let row = table.clickedRow();
            if row >= 0 {
                self.activate(Some(row as usize));
            }
        }
    }

    unsafe impl NSObjectProtocol for Panel {}
    unsafe impl NSControlTextEditingDelegate for Panel {}
    unsafe impl NSTextFieldDelegate for Panel {}
);

impl Panel {
    pub fn new(mtm: MainThreadMarker, frame: NSRect, handler: impl Fn(Ask) + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PanelState::default());
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        let _ = this.ivars().handler.set(Box::new(handler));
        let list: Retained<List> = unsafe { msg_send![super(List::alloc(mtm).set_ivars(ListState::default())), init] };
        let table = NSTableView::new(mtm);
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("note"));
        table.addTableColumn(&column);
        column.setResizingMask(objc2_app_kit::NSTableColumnResizingOptions::AutoresizingMask);
        table.setColumnAutoresizingStyle(objc2_app_kit::NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::Regular);
        table.setIntercellSpacing(NSSize::new(0.0, 2.0));
        table.setBackgroundColor(&NSColor::clearColor());
        table.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
        // The field keeps the keyboard; a click on a row opens it.
        table.setRefusesFirstResponder(true);
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*list)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*list)));
            table.setTarget(Some(&this));
            table.setAction(Some(sel!(rowClicked:)));
        }
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), spots(frame.size).list);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        crate::scroller::adopt(&scroll);
        scroll.setDocumentView(Some(&table));
        scroll.setDrawsBackground(false);
        table.sizeLastColumnToFit();
        this.addSubview(&scroll);
        let field = NSTextField::new(mtm);
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
        field.setFont(Some(&crate::chrome::ui_font(16.0, 400.0)));
        field.setPlaceholderString(Some(&NSString::from_str(&crate::i18n::tr("Go to note… (> for commands)"))));
        field.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Note name"))));
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        this.addSubview(&field);
        let _ = this.ivars().field.set(field);
        let _ = this.ivars().table.set(table);
        let _ = this.ivars().scroll.set(scroll);
        let _ = this.ivars().list.set(list);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityGroupRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Quick switcher"))));
        this.place();
        this
    }

    fn ask(&self, ask: Ask) {
        if let Some(handler) = self.ivars().handler.get() {
            handler(ask);
        }
    }

    /// Show over the window: `known` (open tabs, recent notes) at once,
    /// then every note under `root` once the walk is done; `query` typed.
    /// The page under the switcher, blurred, captured before it opens.
    pub fn set_backdrop(&self, page: Option<Retained<objc2_app_kit::NSImage>>) {
        *self.ivars().backdrop.borrow_mut() = page;
        self.setNeedsDisplay(true);
    }

    pub fn show(&self, root: Option<PathBuf>, ink: Ink, mut known: Vec<Candidate>, query: Option<&str>) {
        if let Some(field) = self.ivars().field.get() {
            field.setTextColor(Some(&ink.text));
            field.setStringValue(&NSString::from_str(query.unwrap_or("")));
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(field));
            }
            // The caret after what is typed, not the text selected.
            if let Some(editor) = field.currentEditor() {
                editor.setSelectedRange(objc2_foundation::NSRange::new(field.stringValue().length(), 0));
            }
        }
        INK.with(|slot| *slot.borrow_mut() = Some(ink));
        // Open tabs first; one entry per note.
        known.sort_by_key(|item| !item.open);
        let mut unique: Vec<Candidate> = Vec::new();
        for item in known {
            match unique.iter_mut().find(|other| other.path == item.path) {
                Some(other) => {
                    other.open |= item.open;
                    other.active |= item.active;
                    other.recent = other.recent.or(item.recent);
                }
                None => unique.push(item),
            }
        }
        unique.extend(commands());
        if let Some(list) = self.ivars().list.get() {
            *list.ivars().items.borrow_mut() = unique;
        }
        self.refresh();
        let generation = self.ivars().generation.get() + 1;
        self.ivars().generation.set(generation);
        let Some(root) = root else { return };
        let slot = Arc::new(Mutex::new(None::<Vec<PathBuf>>));
        let filler = slot.clone();
        let folder = root.clone();
        std::thread::spawn(move || {
            let found = smd_document::switcher::walk_with(&folder, crate::workspace::note_path, |_| {});
            *filler.lock().unwrap() = Some(found);
        });
        let this = self.retain();
        let block = block2::RcBlock::new(move |timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            let Some(found) = slot.lock().unwrap().take() else { return };
            unsafe { timer.as_ref().invalidate() };
            if this.ivars().generation.get() != generation {
                return;
            }
            if let Some(list) = this.ivars().list.get() {
                let mut items = list.ivars().items.borrow_mut();
                for path in found {
                    if !items.iter().any(|item| item.action.is_none() && item.path == path) {
                        items.push(Candidate::new(path, Some(&root)));
                    }
                }
            }
            this.refresh();
        });
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.03, true, &block);
        }
    }

    fn query(&self) -> String {
        self.ivars().field.get().map(|field| field.stringValue().to_string()).unwrap_or_default()
    }

    /// Rank for the field's text; the first row chosen.
    fn refresh(&self) {
        let query = self.query();
        if let Some(list) = self.ivars().list.get() {
            let ranked = rank(&list.ivars().items.borrow(), &query);
            *list.ivars().shown.borrow_mut() = ranked;
        }
        if let Some(table) = self.ivars().table.get() {
            table.reloadData();
            if table.numberOfRows() > 0 {
                table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
                table.scrollRowToVisible(0);
            }
        }
        self.setNeedsDisplay(true);
    }

    fn step(&self, by: isize) {
        let Some(table) = self.ivars().table.get() else { return };
        let count = table.numberOfRows();
        if count == 0 {
            return;
        }
        let next = (table.selectedRow().max(0) + by).clamp(0, count - 1);
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(next as usize), false);
        table.scrollRowToVisible(next);
    }

    /// Open row `row` (or the chosen one).
    fn activate(&self, row: Option<usize>) {
        let Some(list) = self.ivars().list.get() else { return };
        let row = row.or_else(|| self.ivars().table.get().map(|table| table.selectedRow()).filter(|row| *row >= 0).map(|row| row as usize));
        let Some(row) = row else { return };
        let item = list.ivars().shown.borrow().get(row).and_then(|(index, _)| list.ivars().items.borrow().get(*index).cloned());
        let Some(item) = item else { return };
        match item.action {
            Some(action) => {
                let Ok(name) = CString::new(action) else { return };
                self.ask(Ask::Command(Sel::register(&name)));
            }
            None => self.ask(Ask::Open(item.path)),
        }
    }

    fn place(&self) {
        let at = spots(self.bounds().size);
        if let Some(field) = self.ivars().field.get() {
            field.setFrame(rect(at.field.origin.x + 40.0, at.field.origin.y + 9.0, at.field.size.width - 52.0, 22.0));
        }
        if let Some(scroll) = self.ivars().scroll.get() {
            scroll.setFrame(at.list);
        }
    }

    /// GTK's line over the list: how many notes, or why nothing shows.
    fn status(&self) -> String {
        let tr = crate::i18n::tr;
        let query = self.query();
        let Some(list) = self.ivars().list.get() else { return String::new() };
        let rows = list.ivars().shown.borrow().len();
        if query.trim_start().starts_with('>') {
            return match rows {
                0 => String::new(),
                count => tr("{count} commands").replace("{count}", &count.to_string()),
            };
        }
        let total = list.ivars().items.borrow().iter().filter(|item| item.action.is_none()).count();
        match (query.trim().is_empty(), rows) {
            (true, _) if total == 1 => tr("1 note · open and recent first"),
            (true, _) => tr("{total} notes · open and recent first").replace("{total}", &total.to_string()),
            // The empty state in the list says it.
            (false, 0) => String::new(),
            (false, 1) => tr("1 note"),
            (false, count) if count >= MAX_RESULTS => tr("Best {count} of many").replace("{count}", &MAX_RESULTS.to_string()),
            (false, count) => tr("{count} notes").replace("{count}", &count.to_string()),
        }
    }

    fn paint(&self) {
        let bounds = self.bounds();
        let at = spots(bounds.size);
        let scale = self.window().map_or(2.0, |window| window.backingScaleFactor());
        let status = self.status();
        with_ink(|ink| {
            // GTK's scrim: the page blurred, then darkened.
            if let Some(page) = self.ivars().backdrop.borrow().as_ref() {
                unsafe {
                    page.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                        bounds, NSRect::ZERO, objc2_app_kit::NSCompositingOperation::Copy, 1.0, true, None,
                    )
                };
            }
            NSColor::colorWithSRGBRed_green_blue_alpha(0.03, 0.02, 0.02, if ink.dark { 0.5 } else { 0.34 }).setFill();
            NSBezierPath::fillRect(bounds);
            round(at.card, 28.0, &ink.frame);
            outline(at.card, 28.0, &ink.line);
            let title = crate::i18n::tr("Quick switcher");
            let title_font = crate::chrome::ui_font(19.0, 700.0);
            let title_width = width(&title, &title_font);
            draw_text(&title, &title_font, &ink.text, at.card.origin.x + (at.card.size.width - title_width) / 2.0, at.card.origin.y + 28.0, at.card.size.width);
            round(at.close, at.close.size.width / 2.0, &ink.tonal);
            if let Some(image) = icon("X", &ink.text, 20.0, scale) {
                image.drawInRect(rect(at.close.origin.x + 8.0, at.close.origin.y + 8.0, 20.0, 20.0));
            }
            round(at.field, 12.0, &ink.paper);
            outline(at.field, 12.0, &ink.accent);
            if let Some(image) = icon("MagnifyingGlass", &ink.muted, 18.0, scale) {
                image.drawInRect(rect(at.field.origin.x + 14.0, at.field.origin.y + 11.0, 18.0, 18.0));
            }
            draw_text(&status, &crate::chrome::ui_font(15.0, 400.0), &ink.muted, at.field.origin.x, at.status, at.card.size.width - 36.0);
            let query = self.query();
            let empty = !query.trim().is_empty() && self.ivars().list.get().is_some_and(|list| list.ivars().shown.borrow().is_empty());
            if let Some(scroll) = self.ivars().scroll.get() {
                scroll.setHidden(empty);
            }
            if empty {
                // Nothing matched: an icon and the words, centred, as search does.
                let command = query.trim_start().starts_with('>');
                let middle = at.list.origin.y + at.list.size.height / 2.0;
                let x = at.list.origin.x + at.list.size.width / 2.0;
                if let Some(image) = icon(if command { "Keyboard" } else { "MagnifyingGlass" }, &ink.muted, 40.0, scale) {
                    image.drawInRect(rect(x - 20.0, middle - 52.0, 40.0, 40.0));
                }
                let lines = if command {
                    [crate::i18n::tr("No command matches."), String::new()]
                } else {
                    [crate::i18n::tr("No note name matches."), crate::i18n::tr("⇧⌘F searches inside notes.")]
                };
                for (index, line) in lines.iter().enumerate().filter(|(_, line)| !line.is_empty()) {
                    let font = crate::chrome::ui_font(if index == 0 { 16.0 } else { 15.0 }, if index == 0 { 500.0 } else { 400.0 });
                    let span = width(line, &font).min(at.list.size.width);
                    draw_text(line, &font, &ink.muted, x - span / 2.0, middle + 6.0 + 26.0 * index as f64, at.list.size.width);
                }
            } else {
                round(at.list, 14.0, &mix(&ink.paper, &ink.frame, 0.5));
            }
            let hint = crate::i18n::tr("↑↓ choose · Return opens · ⇧⌘F searches inside notes");
            draw_text(&hint, &crate::chrome::ui_font(13.0, 400.0), &ink.muted, at.field.origin.x, at.hint, at.card.size.width - 36.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_letters_split_the_name_into_runs() {
        assert_eq!(pieces("Waves.md", &[0, 1]), vec![("Wa".to_owned(), true), ("ves.md".to_owned(), false)]);
        assert_eq!(pieces("ab", &[]), vec![("ab".to_owned(), false)]);
    }
}
