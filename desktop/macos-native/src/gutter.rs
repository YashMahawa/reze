//! Source's gutter, as GTK's: a number beside every line in Source and
//! Split (Settings › Writing › Line numbers in Source), the caret's line
//! in the text colour and the rest muted. A see-through view inside the
//! editor's left inset, so it scrolls and magnifies with the text and
//! never takes a click.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSStringDrawing, NSTextView,
    NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// The numbers' size: GTK's, and no text in Reze is under 15 px.
const SIZE: f64 = 15.0;
/// Space before the numbers and between them and the text.
const PAD: f64 = 16.0;

/// Whether Source numbers its lines (saved as `lineNumbers`, on unless
/// turned off, as GTK's).
pub fn on() -> bool {
    crate::theme::load()["lineNumbers"].as_bool().unwrap_or(true)
}

pub fn set(on: bool) {
    let _ = crate::theme::save("lineNumbers", serde_json::Value::Bool(on));
}

fn font() -> Retained<NSFont> {
    NSFont::monospacedDigitSystemFontOfSize_weight(SIZE, unsafe { objc2_app_kit::NSFontWeightRegular })
}

pub struct Ivars {
    text: Weak<NSTextView>,
    /// Where each line starts, in UTF-16 units.
    starts: RefCell<Vec<usize>>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>)>>,
    width: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Gutter;

    impl Gutter {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Clicks go through to the text.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let Some(text) = self.ivars().text.load() else { return };
            let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
            let starts = self.ivars().starts.borrow();
            if starts.is_empty() {
                return;
            }
            let colors = self.ivars().colors.borrow();
            let (muted, ink) = match colors.as_ref() {
                Some((muted, ink)) => (muted.clone(), ink.clone()),
                None => (NSColor::secondaryLabelColor(), NSColor::labelColor()),
            };
            let length = text.string().length();
            let origin = text.textContainerOrigin();
            // The dirty band, in the container's coordinates.
            let band = NSRect::new(NSPoint::new(0.0, dirty.origin.y - origin.y), NSSize::new(container.size().width, dirty.size.height));
            let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(band, &container);
            let characters = unsafe { layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut()) };
            let first = line_of(&starts, characters.location);
            let last = line_of(&starts, characters.location + characters.length);
            let caret = line_of(&starts, text.selectedRange().location);
            let font = font();
            let right = self.ivars().width.get() - PAD;
            for line in first..=last.min(starts.len() - 1) {
                let start = starts[line];
                let fragment = if start >= length {
                    // The empty line after a final newline.
                    let extra = layout.extraLineFragmentRect();
                    if extra.size.height <= 0.0 {
                        continue;
                    }
                    extra
                } else {
                    let glyph = layout.glyphIndexForCharacterAtIndex(start);
                    unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut()) }
                };
                let color = if line == caret { &ink } else { &muted };
                let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                    NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &**color as &AnyObject])
                };
                let label = NSString::from_str(&(line + 1).to_string());
                let size = unsafe { label.sizeWithAttributes(Some(&attributes)) };
                let y = fragment.origin.y + origin.y + ((fragment.size.height - size.height) / 2.0).max(0.0);
                unsafe { label.drawAtPoint_withAttributes(NSPoint::new(right - size.width, y), Some(&attributes)) };
            }
        }
    }
);

/// The line holding UTF-16 offset `at`.
fn line_of(starts: &[usize], at: usize) -> usize {
    match starts.binary_search(&at) {
        Ok(line) => line,
        Err(next) => next.saturating_sub(1),
    }
}

impl Gutter {
    /// A gutter inside `text`'s left inset (hidden until `show`).
    pub fn new(text: &NSTextView) -> Retained<Self> {
        let mtm = MainThreadMarker::from(text);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            text: Weak::from(text),
            starts: RefCell::new(Vec::new()),
            colors: RefCell::new(None),
            width: Cell::new(0.0),
        });
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0))] };
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        this.setHidden(true);
        text.addSubview(&this);
        this
    }

    /// Show the numbers or not.
    pub fn show(&self, shown: bool, source: &str) {
        self.setHidden(!shown);
        if shown {
            self.edited(source);
        }
    }

    /// The width the text's inset must leave for the numbers, 0 when hidden.
    pub fn width(&self) -> f64 {
        if self.isHidden() { 0.0 } else { self.ivars().width.get() }
    }

    pub fn set_colors(&self, muted: &NSColor, ink: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((muted.retain(), ink.retain()));
        self.setNeedsDisplay(true);
    }

    /// The text is now `source`: find its lines. True when the column
    /// changed width (a new digit), so the text's inset must follow.
    pub fn edited(&self, source: &str) -> bool {
        if self.isHidden() {
            return false;
        }
        let mut starts = Vec::with_capacity(self.ivars().starts.borrow().len() + 1);
        starts.push(0);
        let mut at = 0;
        for character in source.chars() {
            at += character.len_utf16();
            if character == '\n' {
                starts.push(at);
            }
        }
        let digits = starts.len().to_string().len().max(2);
        *self.ivars().starts.borrow_mut() = starts;
        let font = font();
        let attributes: Retained<NSDictionary<NSString, AnyObject>> =
            unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
        let one = unsafe { NSString::from_str("0").sizeWithAttributes(Some(&attributes)) }.width;
        let width = (one * digits as f64 + 2.0 * PAD).ceil();
        let changed = (width - self.ivars().width.get()).abs() >= 0.5;
        self.ivars().width.set(width);
        if let Some(text) = self.ivars().text.load() {
            self.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, text.bounds().size.height)));
        }
        self.setNeedsDisplay(true);
        changed
    }

    /// The caret moved: its number takes the text colour.
    pub fn caret_moved(&self) {
        if !self.isHidden() {
            self.setNeedsDisplay(true);
        }
    }
}
