//! Source's gutter, as GTK's: a number beside every line in Source and
//! Split (Settings › Writing › Line numbers in Source), the caret's line
//! in the text colour and the rest muted. A ruler of the editor's scroll
//! view, so it scrolls and magnifies with the text.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSRulerOrientation, NSRulerView, NSScrollView,
    NSStringDrawing, NSTextView, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSString};

/// The numbers' size: GTK's, and no text in Reze is under 15 px.
const SIZE: f64 = 15.0;
const PAD: f64 = 12.0;

/// Whether Source numbers its lines (saved as `lineNumbers`, on unless
/// turned off, as GTK's).
pub fn on() -> bool {
    crate::theme::load()["lineNumbers"].as_bool().unwrap_or(true)
}

pub fn set(on: bool) {
    let _ = crate::theme::save("lineNumbers", serde_json::Value::Bool(on));
}

pub struct Ivars {
    text: Weak<NSTextView>,
    /// Where each line starts, in UTF-16 units; empty until drawn after an edit.
    starts: RefCell<Vec<usize>>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>, Retained<NSColor>)>>,
    digits: Cell<usize>,
}

define_class!(
    #[unsafe(super(NSRulerView, NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Gutter;

    impl Gutter {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawHashMarksAndLabelsInRect:))]
        fn draw_marks(&self, dirty: NSRect) {
            let Some(text) = self.ivars().text.load() else { return };
            let colors = self.ivars().colors.borrow();
            let (muted, ink, paper) = match colors.as_ref() {
                Some((muted, ink, paper)) => (muted.clone(), ink.clone(), paper.clone()),
                None => (NSColor::secondaryLabelColor(), NSColor::labelColor(), NSColor::textBackgroundColor()),
            };
            paper.setFill();
            objc2_app_kit::NSRectFill(dirty);
            let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
            self.ensure_starts(&text);
            let starts = self.ivars().starts.borrow();
            let length = text.string().length();
            let visible = text.visibleRect();
            let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(visible, &container);
            let characters = unsafe { layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut()) };
            let first = line_of(&starts, characters.location);
            let last = line_of(&starts, characters.location + characters.length);
            let caret = line_of(&starts, text.selectedRange().location);
            let font = NSFont::monospacedDigitSystemFontOfSize_weight(SIZE, unsafe { objc2_app_kit::NSFontWeightRegular });
            let origin = text.textContainerOrigin();
            let width = self.ruleThickness();
            for line in first..=last.min(starts.len().saturating_sub(1)) {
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
                let top = self.convertPoint_fromView(NSPoint::new(0.0, fragment.origin.y + origin.y), Some(&text)).y;
                let color = if line == caret { &ink } else { &muted };
                let attributes: Retained<NSDictionary<objc2_foundation::NSString, AnyObject>> = unsafe {
                    NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &**color as &AnyObject])
                };
                let label = NSString::from_str(&(line + 1).to_string());
                let size = unsafe { label.sizeWithAttributes(Some(&attributes)) };
                let y = top + ((fragment.size.height - size.height) / 2.0).max(0.0);
                unsafe { label.drawAtPoint_withAttributes(NSPoint::new(width - PAD - size.width, y), Some(&attributes)) };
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
    /// A gutter for `text` in `scroll` (shown with `show`).
    pub fn new(scroll: &NSScrollView, text: &NSTextView) -> Retained<Self> {
        let mtm = MainThreadMarker::from(text);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            text: Weak::from(text),
            starts: RefCell::new(Vec::new()),
            colors: RefCell::new(None),
            digits: Cell::new(0),
        });
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithScrollView: scroll, orientation: NSRulerOrientation::VerticalRuler] };
        this.setClientView(Some(text));
        this.setReservedThicknessForMarkers(0.0);
        this.setReservedThicknessForAccessoryView(0.0);
        scroll.setVerticalRulerView(Some(&this));
        this
    }

    /// Show the numbers or not (Source and Split with the setting on).
    pub fn show(&self, scroll: &NSScrollView, shown: bool) {
        scroll.setHasVerticalRuler(shown);
        scroll.setRulersVisible(shown);
        if shown {
            self.edited();
        }
    }

    pub fn set_colors(&self, muted: &NSColor, ink: &NSColor, paper: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((muted.retain(), ink.retain(), paper.retain()));
        self.setNeedsDisplay(true);
    }

    /// The text changed: find the lines again when next drawn.
    pub fn edited(&self) {
        self.ivars().starts.borrow_mut().clear();
        self.setNeedsDisplay(true);
    }

    /// The caret moved: its number takes the text colour.
    pub fn caret_moved(&self) {
        self.setNeedsDisplay(true);
    }

    fn ensure_starts(&self, text: &NSTextView) {
        if !self.ivars().starts.borrow().is_empty() {
            return;
        }
        let source = text.string().to_string();
        let mut starts = vec![0];
        let mut at = 0;
        for character in source.chars() {
            at += character.len_utf16();
            if character == '\n' {
                starts.push(at);
            }
        }
        // Room for the widest number, so the column never jumps by a pixel.
        let digits = starts.len().to_string().len().max(2);
        if digits != self.ivars().digits.get() {
            self.ivars().digits.set(digits);
            let font = NSFont::monospacedDigitSystemFontOfSize_weight(SIZE, unsafe { objc2_app_kit::NSFontWeightRegular });
            let attributes: Retained<NSDictionary<objc2_foundation::NSString, AnyObject>> =
                unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
            let one = unsafe { NSString::from_str("0").sizeWithAttributes(Some(&attributes)) }.width;
            self.setRuleThickness((one * digits as f64 + 2.0 * PAD).ceil());
        }
        *self.ivars().starts.borrow_mut() = starts;
    }
}
