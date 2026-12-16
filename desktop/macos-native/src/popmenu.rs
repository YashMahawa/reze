//! GTK's `popover.menu`, drawn: a rounded, blurred panel in the palette
//! (8 pt padding, 20 pt corners, the surface with a 1 pt line) holding
//! 40 pt rows of 15 pt text that light up in the raised surface, in place
//! of AppKit's grey 13 pt menus. Arrow keys, Return and Escape work as in
//! a menu, and VoiceOver reads it as one.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSAppearanceCustomization;
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSBezierPath, NSColor, NSEvent, NSFontAttributeName, NSForegroundColorAttributeName, NSPanel,
    NSStringDrawing, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

const PADDING: f64 = 8.0;
const ROW: f64 = 40.0;
const SEPARATOR: f64 = 9.0;
const INSET: f64 = 14.0;
const TEXT: f64 = 15.0;
const ICON: f64 = 18.0;
const ICON_GAP: f64 = 12.0;
const KEYS: f64 = 13.0;
/// Room between a title and its keys.
const KEYS_GAP: f64 = 28.0;

/// One line of a menu: an empty title is a separator.
pub struct Entry {
    pub title: String,
    pub enabled: bool,
    /// An icon left of the title (`crate::chrome::icon`), as GTK's ⋮ menu.
    pub icon: Option<&'static str>,
    /// Keys at the right end, muted.
    pub keys: String,
}

impl Entry {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), enabled: true, icon: None, keys: String::new() }
    }

    pub fn separator() -> Self {
        Self { title: String::new(), enabled: false, icon: None, keys: String::new() }
    }

    pub fn with(mut self, icon: Option<&'static str>, keys: &str) -> Self {
        self.icon = icon;
        self.keys = keys.to_owned();
        self
    }

    fn is_separator(&self) -> bool {
        self.title.is_empty()
    }
}

struct Colors {
    surface: Retained<NSColor>,
    raised: Retained<NSColor>,
    text: Retained<NSColor>,
    line: Retained<NSColor>,
    dark: bool,
}

thread_local! {
    static COLORS: RefCell<Option<Colors>> = const { RefCell::new(None) };
    /// The open menu, so a second one closes the first.
    static OPEN: RefCell<Option<Retained<Popup>>> = const { RefCell::new(None) };
}

/// The palette menus are drawn in; the app sets it with its colours.
pub fn set_colors(ink: &crate::style::Ink) {
    COLORS.with(|colors| {
        *colors.borrow_mut() = Some(Colors {
            surface: ink.frame.clone(),
            raised: ink.raised.clone(),
            text: ink.text.clone(),
            line: ink.line.clone(),
            dark: ink.dark,
        })
    });
}

fn colors() -> Colors {
    COLORS.with(|colors| {
        colors.borrow().as_ref().map(|c| Colors { surface: c.surface.clone(), raised: c.raised.clone(), text: c.text.clone(), line: c.line.clone(), dark: c.dark })
    })
    .unwrap_or_else(|| Colors {
        surface: NSColor::windowBackgroundColor(),
        raised: NSColor::controlBackgroundColor(),
        text: NSColor::labelColor(),
        line: NSColor::separatorColor(),
        dark: false,
    })
}

pub struct PopupIvars {
    entries: Vec<Entry>,
    chosen: RefCell<Option<Box<dyn Fn(usize)>>>,
    selected: Cell<Option<usize>>,
    /// Where keyboard focus returns when the menu closes.
    return_to: RefCell<Option<Retained<objc2_app_kit::NSResponder>>>,
    rows: RefCell<Vec<Retained<Row>>>,
    closing: Cell<bool>,
    /// A caret menu (`/`, `[[`): it never takes the keyboard, so typing
    /// stays in the text and filters it; the text view drives its keys.
    keyless: bool,
}

define_class!(
    /// The borderless panel the menu floats in; it closes when it loses
    /// the keyboard, as a menu does on a click elsewhere.
    #[unsafe(super(NSPanel, NSWindow, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PopupIvars]
    pub struct Popup;

    impl Popup {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            !self.ivars().keyless
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign_key(&self) {
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            self.dismiss(None);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let code = event.keyCode();
            match code {
                125 => self.step(1),
                126 => self.step(-1),
                36 | 76 | 49 => {
                    if let Some(index) = self.ivars().selected.get() {
                        self.dismiss(Some(index));
                    }
                }
                53 => self.dismiss(None),
                _ => {}
            }
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            self.dismiss(None);
        }
    }
);

impl Popup {
    fn step(&self, by: isize) {
        let entries = &self.ivars().entries;
        let usable: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| e.enabled && !e.is_separator()).map(|(i, _)| i).collect();
        if usable.is_empty() {
            return;
        }
        let next = match self.ivars().selected.get().and_then(|at| usable.iter().position(|&i| i == at)) {
            Some(position) => usable[(position as isize + by).rem_euclid(usable.len() as isize) as usize],
            None if by > 0 => usable[0],
            None => usable[usable.len() - 1],
        };
        self.select(Some(next));
    }

    fn select(&self, index: Option<usize>) {
        if self.ivars().selected.get() == index {
            return;
        }
        self.ivars().selected.set(index);
        for row in self.ivars().rows.borrow().iter() {
            row.setNeedsDisplay(true);
            if Some(row.ivars().index) == index {
                // VoiceOver follows the highlighted row, as in a menu.
                let row_view: &NSView = row;
                unsafe {
                    objc2_app_kit::NSAccessibilityPostNotification(row_view, objc2_app_kit::NSAccessibilityFocusedUIElementChangedNotification);
                }
            }
        }
    }

    fn dismiss(&self, chosen: Option<usize>) {
        if self.ivars().closing.replace(true) {
            return;
        }
        let parent = self.parentWindow();
        if let Some(parent) = &parent {
            parent.removeChildWindow(self);
        }
        self.orderOut(None);
        if let (Some(parent), Some(responder)) = (&parent, self.ivars().return_to.borrow_mut().take()) {
            parent.makeKeyWindow();
            parent.makeFirstResponder(Some(&responder));
        }
        OPEN.with(|open| open.borrow_mut().take());
        if let Some(index) = chosen {
            if let Some(callback) = self.ivars().chosen.borrow_mut().take() {
                callback(index);
            }
        }
    }
}

pub struct RowIvars {
    index: usize,
    popup: objc2::rc::Weak<Popup>,
}

define_class!(
    /// One row: its highlight, its title, and the clicks and VoiceOver
    /// presses that choose it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RowIvars]
    pub struct Row;

    impl Row {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(popup) = self.ivars().popup.load() else { return };
            let Some(entry) = popup.ivars().entries.get(self.ivars().index) else { return };
            let colors = colors();
            let bounds = self.bounds();
            if entry.is_separator() {
                colors.line.colorWithAlphaComponent(0.7).setFill();
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(6.0, (bounds.size.height / 2.0).floor()), NSSize::new(bounds.size.width - 12.0, 1.0)));
                return;
            }
            if popup.ivars().selected.get() == Some(self.ivars().index) && entry.enabled {
                colors.raised.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 12.0, 12.0).fill();
            }
            let ink = if entry.enabled { colors.text.clone() } else { colors.text.colorWithAlphaComponent(0.4) };
            let font = crate::chrome::ui_font(TEXT, 500.0);
            let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &*ink as &AnyObject])
            };
            let title = NSString::from_str(&entry.title);
            let size = unsafe { title.sizeWithAttributes(Some(&attributes)) };
            let mut x = INSET;
            if let Some(name) = entry.icon {
                let scale = self.window().map_or(2.0, |window| window.backingScaleFactor());
                if let Some(image) = crate::chrome::icon(name, &ink, ICON, scale) {
                    image.drawInRect(NSRect::new(NSPoint::new(x, ((bounds.size.height - ICON) / 2.0).round()), NSSize::new(ICON, ICON)));
                }
                x += ICON + ICON_GAP;
            }
            let at = NSPoint::new(x, ((bounds.size.height - size.height) / 2.0).round());
            unsafe { title.drawAtPoint_withAttributes(at, Some(&attributes)) };
            if !entry.keys.is_empty() {
                let small = crate::chrome::ui_font(KEYS, 400.0);
                let muted = ink.colorWithAlphaComponent(if entry.enabled { 0.62 } else { 0.4 });
                let keys_attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                    NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*small as &AnyObject, &*muted as &AnyObject])
                };
                let keys = NSString::from_str(&entry.keys);
                let span = unsafe { keys.sizeWithAttributes(Some(&keys_attributes)) };
                let at = NSPoint::new(bounds.size.width - INSET - span.width, ((bounds.size.height - span.height) / 2.0).round());
                unsafe { keys.drawAtPoint_withAttributes(at, Some(&keys_attributes)) };
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.hover();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &NSEvent) {
            self.hover();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.hover();
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.press();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            self.press();
            true
        }
    }
);

impl Row {
    fn usable(&self) -> bool {
        self.ivars().popup.load().is_some_and(|popup| popup.ivars().entries.get(self.ivars().index).is_some_and(|e| e.enabled && !e.is_separator()))
    }

    fn hover(&self) {
        if let Some(popup) = self.ivars().popup.load() {
            popup.select(self.usable().then_some(self.ivars().index));
        }
    }

    fn press(&self) {
        if !self.usable() {
            return;
        }
        if let Some(popup) = self.ivars().popup.load() {
            popup.dismiss(Some(self.ivars().index));
        }
    }
}

/// Open a menu under `below` (a rect in `host`'s coordinates), its first
/// usable row highlighted when `first` (as GTK opens the `/` menu);
/// `chosen` gets the chosen entry's index.
pub fn show(host: &NSView, below: NSRect, entries: Vec<Entry>, first: bool, chosen: impl Fn(usize) + 'static) {
    open(host, below, entries, first, false, chosen);
}

/// A caret menu (GTK's `/` and `[[` popovers): like `show`, first row
/// highlighted, but the keyboard stays in `host`, which forwards the arrow
/// keys, Return and Escape with `caret_key`.
pub fn show_at_caret(host: &NSView, below: NSRect, entries: Vec<Entry>, chosen: impl Fn(usize) + 'static) {
    open(host, below, entries, true, true, chosen);
}

/// The open caret menu, if any.
fn caret_menu() -> Option<Retained<Popup>> {
    OPEN.with(|open| open.borrow().as_ref().filter(|popup| popup.ivars().keyless).cloned())
}

/// Whether a caret menu is open.
pub fn caret_open() -> bool {
    caret_menu().is_some()
}

/// A key the text view got while a caret menu is open.
pub enum CaretKey {
    Up,
    Down,
    Choose,
}

/// Apply `key` to the open caret menu: `true` when the menu used it.
pub fn caret_key(key: CaretKey) -> bool {
    let Some(popup) = caret_menu() else { return false };
    match key {
        CaretKey::Up => popup.step(-1),
        CaretKey::Down => popup.step(1),
        CaretKey::Choose => match popup.ivars().selected.get() {
            Some(index) => popup.dismiss(Some(index)),
            None => {
                popup.dismiss(None);
                return false;
            }
        },
    }
    true
}

/// Close the caret menu, if one is open.
pub fn close_caret() {
    if let Some(popup) = caret_menu() {
        popup.dismiss(None);
    }
}

fn open(host: &NSView, below: NSRect, entries: Vec<Entry>, first: bool, keyless: bool, chosen: impl Fn(usize) + 'static) {
    let mtm = MainThreadMarker::from(host);
    let Some(window) = host.window() else { return };
    // Out of the cell first: dismissing clears it too.
    if let Some(previous) = OPEN.with(|open| open.borrow_mut().take()) {
        previous.dismiss(None);
    }
    let colors = colors();
    let font = crate::chrome::ui_font(TEXT, 500.0);
    let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
    let small = crate::chrome::ui_font(KEYS, 400.0);
    let keys_attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*small as &AnyObject]) };
    let widest = entries
        .iter()
        .map(|entry| {
            let title = unsafe { NSString::from_str(&entry.title).sizeWithAttributes(Some(&attributes)) }.width;
            let icon = if entry.icon.is_some() { ICON + ICON_GAP } else { 0.0 };
            let keys = if entry.keys.is_empty() { 0.0 } else { KEYS_GAP + unsafe { NSString::from_str(&entry.keys).sizeWithAttributes(Some(&keys_attributes)) }.width };
            icon + title + keys
        })
        .fold(0.0_f64, f64::max);
    let width = (widest + INSET * 2.0 + PADDING * 2.0).max(180.0).ceil();
    let heights: Vec<f64> = entries.iter().map(|entry| if entry.is_separator() { SEPARATOR } else { ROW }).collect();
    let height = heights.iter().sum::<f64>() + PADDING * 2.0;
    // Under the anchor, in screen space; above it if the screen ends.
    let in_window = host.convertRect_toView(below, None);
    let on_screen = window.convertRectToScreen(in_window);
    let mut origin = NSPoint::new(on_screen.origin.x, on_screen.origin.y - 4.0 - height);
    // Stay inside the window, as GTK's popovers do: a menu from a button near
    // the right edge opens leftwards instead of hanging past the frame.
    let frame = window.frame();
    origin.x = origin.x.min(frame.origin.x + frame.size.width - 8.0 - width).max(frame.origin.x + 8.0);
    if let Some(screen) = window.screen() {
        let visible = screen.visibleFrame();
        if origin.y < visible.origin.y {
            origin.y = on_screen.origin.y + on_screen.size.height + 4.0;
        }
        origin.x = origin.x.min(visible.origin.x + visible.size.width - width).max(visible.origin.x);
    }
    let frame = NSRect::new(origin, NSSize::new(width, height));
    let ivars = PopupIvars {
        entries,
        chosen: RefCell::new(Some(Box::new(chosen))),
        selected: Cell::new(None),
        return_to: RefCell::new(if keyless { None } else { window.firstResponder() }),
        rows: RefCell::new(Vec::new()),
        closing: Cell::new(false),
        keyless,
    };
    let popup: Retained<Popup> = unsafe {
        msg_send![super(Popup::alloc(mtm).set_ivars(ivars)), initWithContentRect: frame, styleMask: NSWindowStyleMask::Borderless, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { popup.setReleasedWhenClosed(false) };
    popup.setOpaque(false);
    popup.setBackgroundColor(Some(&NSColor::clearColor()));
    popup.setHasShadow(true);
    popup.setLevel(101);
    popup.setAcceptsMouseMovedEvents(true);
    let appearance = objc2_app_kit::NSAppearance::appearanceNamed(if colors.dark { unsafe { objc2_app_kit::NSAppearanceNameDarkAqua } } else { unsafe { objc2_app_kit::NSAppearanceNameAqua } });
    popup.setAppearance(appearance.as_deref());

    // Blurred, rounded and tinted in the palette, with GTK's line.
    let bounds = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
    let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
    blur.setMaterial(NSVisualEffectMaterial::Menu);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    blur.setState(NSVisualEffectState::Active);
    blur.setWantsLayer(true);
    let tint = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    tint.setWantsLayer(true);
    for (view, fill) in [(&*blur as &NSView, None), (&*tint, Some(colors.surface.colorWithAlphaComponent(0.9)))] {
        if let Some(layer) = view.layer() {
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: 20.0_f64] };
            let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
            if let Some(fill) = fill {
                let colour: *const std::ffi::c_void = unsafe { msg_send![&*fill, CGColor] };
                let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
                let edge: *const std::ffi::c_void = unsafe { msg_send![&*colors.line, CGColor] };
                let _: () = unsafe { msg_send![&*layer, setBorderColor: edge] };
                let _: () = unsafe { msg_send![&*layer, setBorderWidth: 1.0_f64] };
            }
        }
    }
    blur.addSubview(&tint);
    // A rounded, clipping holder: the blur's own layer corners don't clip
    // the effect, which left a faint square edge.
    let holder = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    holder.setWantsLayer(true);
    if let Some(layer) = holder.layer() {
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 20.0_f64] };
        let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
    }
    holder.addSubview(&blur);
    popup.setContentView(Some(&holder));

    let mut y = PADDING;
    let mut rows = Vec::new();
    for (index, row_height) in heights.iter().enumerate() {
        let place = NSRect::new(NSPoint::new(PADDING, height - y - row_height), NSSize::new(width - PADDING * 2.0, *row_height));
        let row: Retained<Row> = unsafe { msg_send![super(Row::alloc(mtm).set_ivars(RowIvars { index, popup: objc2::rc::Weak::from_retained(&popup) })), initWithFrame: place] };
        let entry = &popup.ivars().entries[index];
        if entry.is_separator() {
            row.setAccessibilityElement(false);
        } else {
            row.setAccessibilityElement(true);
            row.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityMenuItemRole }));
            row.setAccessibilityLabel(Some(&NSString::from_str(&entry.title)));
            row.setAccessibilityEnabled(entry.enabled);
            let area = unsafe {
                objc2_app_kit::NSTrackingArea::initWithRect_options_owner_userInfo(
                    objc2_app_kit::NSTrackingArea::alloc(),
                    row.bounds(),
                    objc2_app_kit::NSTrackingAreaOptions::MouseEnteredAndExited
                        | objc2_app_kit::NSTrackingAreaOptions::MouseMoved
                        | objc2_app_kit::NSTrackingAreaOptions::ActiveAlways
                        | objc2_app_kit::NSTrackingAreaOptions::InVisibleRect,
                    Some(&row),
                    None,
                )
            };
            row.addTrackingArea(&area);
        }
        blur.addSubview(&row);
        rows.push(row);
        y += row_height;
    }
    *popup.ivars().rows.borrow_mut() = rows;
    blur.setAccessibilityElement(true);
    blur.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityMenuRole }));
    if first {
        popup.step(1);
    }
    unsafe { window.addChildWindow_ordered(&popup, objc2_app_kit::NSWindowOrderingMode::Above) };
    if keyless {
        popup.orderFront(None);
    } else {
        popup.makeKeyAndOrderFront(None);
    }
    OPEN.with(|open| *open.borrow_mut() = Some(popup));
}
