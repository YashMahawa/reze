//! Source and Split share GTK's fold column and optional line numbers.
//! Only the fold column takes clicks. Folding changes TextKit layout alone.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSControlCharacterAction, NSEvent, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSGlyphProperty, NSLayoutManager, NSLayoutManagerDelegate, NSLineCapStyle, NSLineJoinStyle,
    NSStringDrawing, NSTextContainer, NSTextStorage, NSTextStorageDelegate, NSTextStorageEditActions, NSTextView, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRange, NSRect, NSSize, NSString};

use crate::folding::Folding;

const SIZE: f64 = 15.0;
const COLUMN: f64 = 22.0;

pub fn on() -> bool {
    crate::theme::load()["lineNumbers"].as_bool().unwrap_or(true)
}

pub fn set(on: bool) {
    let _ = crate::theme::save("lineNumbers", serde_json::Value::Bool(on));
}

fn font(current: bool) -> Retained<NSFont> {
    let weight = unsafe { if current { objc2_app_kit::NSFontWeightSemibold } else { objc2_app_kit::NSFontWeightRegular } };
    // The code's own size, as GTK's numbers (Source is 0.8 of the body).
    NSFont::monospacedDigitSystemFontOfSize_weight((crate::style::body() * 0.8).max(SIZE), weight)
}

pub struct Ivars {
    text: Weak<NSTextView>,
    live: Option<Weak<ProtocolObject<dyn NSLayoutManagerDelegate>>>,
    folding: RefCell<Folding>,
    rendering: Cell<bool>,
    opening: Cell<bool>,
    dirty: Cell<Option<NSRange>>,
    numbers: Cell<bool>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>)>>,
    width: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Gutter;

    unsafe impl NSObjectProtocol for Gutter {}
    unsafe impl NSTextStorageDelegate for Gutter {}
    unsafe impl NSLayoutManagerDelegate for Gutter {}

    impl Gutter {
        #[unsafe(method(textStorage:didProcessEditing:range:changeInLength:))]
        fn process(&self, storage: &NSTextStorage, mask: NSTextStorageEditActions, range: NSRange, delta: isize) {
            if self.ivars().rendering.get() || !mask.contains(NSTextStorageEditActions::EditedCharacters) {
                return;
            }
            let old = range.location..range.end().saturating_add_signed(-delta);
            let dirty = self.ivars().folding.borrow_mut().edit(old, delta, |span| {
                storage.string().substringWithRange(NSRange::new(span.start, span.len())).to_string()
            });
            // TextKit has yet to process this edit. Invalidate after it does,
            // allowing for several storage edits in one Replace All.
            if self.ivars().dirty.get().is_some() {
                self.ivars().dirty.set(Some(NSRange::new(0, storage.length())));
            } else if let Some(span) = dirty {
                self.ivars().dirty.set(Some(NSRange::new(span.start, span.len())));
            }
        }

        #[unsafe(method(layoutManager:shouldGenerateGlyphs:properties:characterIndexes:font:forGlyphRange:))]
        unsafe fn generate(
            &self, layout: &NSLayoutManager, glyphs: *const u16, props: *const NSGlyphProperty,
            chars: *const usize, font: &NSFont, range: NSRange,
        ) -> usize {
            let folding = self.ivars().folding.borrow();
            if range.length == 0 || folding.bodies().next().is_none() {
                return 0;
            }
            let indexes = unsafe { std::slice::from_raw_parts(chars, range.length) };
            let original = unsafe { std::slice::from_raw_parts(props, range.length) };
            let mut changed = None;
            for (at, &index) in indexes.iter().enumerate() {
                if folding.hidden(index) && !original[at].contains(NSGlyphProperty::ControlCharacter) {
                    changed.get_or_insert_with(|| original.to_vec())[at] = NSGlyphProperty::Null;
                }
            }
            let Some(changed) = changed else { return 0 };
            let _: () = unsafe {
                msg_send![layout, setGlyphs: glyphs, properties: changed.as_ptr(), characterIndexes: chars, font: font, forGlyphRange: range]
            };
            range.length
        }

        #[unsafe(method(layoutManager:shouldUseAction:forControlCharacterAtIndex:))]
        fn action(&self, _layout: &NSLayoutManager, action: NSControlCharacterAction, index: usize) -> NSControlCharacterAction {
            if self.ivars().folding.borrow().hidden(index) { NSControlCharacterAction::ZeroAdvancement } else { action }
        }

        // As in Live, collapse fragments TextKit still makes for hidden paragraphs.
        #[unsafe(method(layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:))]
        unsafe fn fragment(
            &self, layout: &NSLayoutManager, rect: *mut NSRect, used: *mut NSRect, baseline: *mut f64,
            _container: &NSTextContainer, glyphs: NSRange,
        ) -> Bool {
            let folding = self.ivars().folding.borrow();
            if glyphs.length == 0 || folding.bodies().next().is_none() {
                return Bool::NO;
            }
            let first = layout.characterIndexForGlyphAtIndex(glyphs.location);
            let Some(body) = folding.hiding(first) else { return Bool::NO };
            if !body.contains(&layout.characterIndexForGlyphAtIndex(glyphs.end() - 1)) {
                return Bool::NO;
            }
            unsafe {
                (*rect).size.height = 0.0;
                (*used).size.height = 0.0;
                *baseline = 0.0;
            }
            Bool::YES
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if point.x >= self.frame().origin.x + self.width() - COLUMN {
                unsafe { msg_send![super(self), hitTest: point] }
            } else {
                None
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let Some(text) = self.ivars().text.load() else { return };
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let mut hit = None;
            self.rows(&text, NSRect::new(point, NSSize::new(1.0, 1.0)), |line, middle, height| {
                if (point.y - middle).abs() <= height / 2.0 {
                    hit = Some(line);
                }
            });
            let Some(line) = hit else { return };
            let Some(body) = self.ivars().folding.borrow_mut().toggle(line) else { return };
            if self.ivars().folding.borrow().hidden(text.selectedRange().location) {
                let mut end = body.start - 1;
                if end > 0 && text.string().characterAtIndex(end - 1) == 13 {
                    end -= 1;
                }
                text.setSelectedRange(NSRange::new(end, 0));
            }
            self.invalidate(body);
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let Some(text) = self.ivars().text.load() else { return };
            let folding = self.ivars().folding.borrow();
            let caret = folding.line_of(text.selectedRange().location);
            let (muted, accent) = self.ivars().colors.borrow().clone().unwrap_or_else(|| (NSColor::secondaryLabelColor(), NSColor::controlAccentColor()));
            let width = self.width();
            let regular = font(false);
            let bold = font(true);
            self.rows(&text, dirty, |line, middle, _| {
                if self.ivars().numbers.get() {
                    let (face, color) = if line == caret { (&bold, &accent) } else { (&regular, &muted) };
                    let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                        NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&**face as &AnyObject, &**color as &AnyObject])
                    };
                    let label = NSString::from_str(&(line + 1).to_string());
                    let size = unsafe { label.sizeWithAttributes(Some(&attributes)) };
                    let at = NSPoint::new(width - 32.0 - size.width, middle - size.height / 2.0);
                    unsafe { label.drawAtPoint_withAttributes(at, Some(&attributes)) };
                }
                if folding.arrow(line) {
                    chevron(width - 16.0, middle + 3.0, folding.folded(line), &muted);
                }
            });
        }
    }
);

fn chevron(x: f64, y: f64, folded: bool, muted: &NSColor) {
    let path = NSBezierPath::bezierPath();
    if folded {
        path.moveToPoint(NSPoint::new(x - 2.5, y - 5.0));
        path.lineToPoint(NSPoint::new(x + 2.5, y));
        path.lineToPoint(NSPoint::new(x - 2.5, y + 5.0));
    } else {
        path.moveToPoint(NSPoint::new(x - 5.0, y - 2.5));
        path.lineToPoint(NSPoint::new(x, y + 2.5));
        path.lineToPoint(NSPoint::new(x + 5.0, y - 2.5));
    }
    path.setLineWidth(1.8);
    path.setLineCapStyle(NSLineCapStyle::Round);
    path.setLineJoinStyle(NSLineJoinStyle::Round);
    muted.setStroke();
    path.stroke();
}

impl Gutter {
    /// Drawing and clicks use the same first fragment of each logical line.
    fn rows(&self, text: &NSTextView, dirty: NSRect, mut visit: impl FnMut(usize, f64, f64)) {
        let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
        let folding = self.ivars().folding.borrow();
        if folding.count() == 0 {
            return;
        }
        let origin = text.textContainerOrigin();
        let band = NSRect::new(NSPoint::new(0.0, dirty.origin.y - origin.y), NSSize::new(container.size().width, dirty.size.height));
        let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(band, &container);
        let characters = unsafe { layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut()) };
        let length = text.string().length();
        let mut line = folding.line_of(characters.location);
        let last = folding.line_of(characters.end());
        while line <= last {
            let start = folding.start(line);
            if let Some(body) = folding.hiding(start) {
                line = folding.line_of(body.end).max(line + 1);
                continue;
            }
            let fragment = if start >= length {
                layout.extraLineFragmentRect()
            } else {
                let glyph = layout.glyphIndexForCharacterAtIndex(start);
                unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut()) }
            };
            let height = fragment.size.height;
            if height > 0.0 {
                visit(line, fragment.origin.y + origin.y + height / 2.0, height);
            }
            line += 1;
        }
    }

    pub fn new(text: &NSTextView) -> Retained<Self> {
        let mtm = MainThreadMarker::from(text);
        let live = unsafe { text.layoutManager() }.and_then(|layout| layout.delegate()).as_ref().map(Weak::from_retained);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            text: Weak::from(text),
            live,
            folding: RefCell::default(),
            rendering: Cell::new(false),
            opening: Cell::new(false),
            dirty: Cell::new(None),
            numbers: Cell::new(false),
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

    pub fn show(&self, shown: bool, reset: bool, source: &str) {
        let Some(text) = self.ivars().text.load() else { return };
        let entering = self.isHidden() && shown;
        if self.isHidden() == shown {
            if let Some(layout) = unsafe { text.layoutManager() } {
                let live = self.ivars().live.as_ref().and_then(Weak::load);
                layout.setDelegate(if shown { Some(ProtocolObject::from_ref(self)) } else { live.as_deref() });
            }
            if let Some(storage) = unsafe { text.textStorage() } {
                storage.setDelegate(shown.then(|| ProtocolObject::from_ref(self)));
            }
            self.setHidden(!shown);
        }
        if !shown {
            self.ivars().folding.take();
            return;
        }
        if entering || reset {
            self.ivars().folding.replace(Folding::new(source));
            self.ivars().opening.set(true);
        }
        self.ivars().numbers.set(on());
        self.update_width();
    }

    // Full renders replace the storage even for a theme change. Keep the
    // existing folds then, and wait for the new note's caret on first show.
    pub fn begin_render(&self) {
        self.ivars().rendering.set(true);
    }

    pub fn end_render(&self) {
        self.ivars().rendering.set(false);
        if self.ivars().opening.replace(false) {
            let Some(text) = self.ivars().text.load() else { return };
            self.ivars().folding.borrow_mut().fold_long_fences(text.selectedRange().location);
            for body in self.ivars().folding.borrow().bodies() {
                self.invalidate(body);
            }
        }
    }

    pub fn width(&self) -> f64 {
        if self.isHidden() { 0.0 } else { self.ivars().width.get() }
    }

    pub fn set_colors(&self, muted: &NSColor, accent: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((muted.retain(), accent.retain()));
        self.setNeedsDisplay(true);
    }

    fn invalidate(&self, span: Range<usize>) {
        let Some(text) = self.ivars().text.load() else { return };
        let Some(layout) = (unsafe { text.layoutManager() }) else { return };
        if !span.is_empty() {
            let range = NSRange::new(span.start, span.len());
            unsafe {
                layout.invalidateGlyphsForCharacterRange_changeInLength_actualCharacterRange(range, 0, std::ptr::null_mut());
                layout.invalidateLayoutForCharacterRange_actualCharacterRange(range, std::ptr::null_mut());
            }
        }
        text.setNeedsDisplay(true);
        self.setNeedsDisplay(true);
    }

    /// Agent edits replace the source before the full render, bypassing
    /// the text storage edit notifications used for typing and undo.
    pub fn edited(&self, source: &str) {
        if self.isHidden() {
            return;
        }
        let Some(text) = self.ivars().text.load() else { return };
        let Some(edit) = crate::live_plan::edit_between(&text.string().to_string(), source) else { return };
        let delta = edit.new_end as isize - edit.old_end as isize;
        self.ivars().folding.borrow_mut().edit(edit.start..edit.old_end, delta, |span| {
            NSString::from_str(source).substringWithRange(NSRange::new(span.start, span.len())).to_string()
        });
    }

    pub fn did_change(&self) -> bool {
        if self.isHidden() {
            return false;
        }
        if let Some(range) = self.ivars().dirty.take() {
            self.invalidate(range.location..range.end());
        }
        self.caret_moved();
        self.update_width()
    }

    fn update_width(&self) -> bool {
        let width = if self.ivars().numbers.get() {
            let digits = self.ivars().folding.borrow().count().to_string().len().max(2);
            let attributes: Retained<NSDictionary<NSString, AnyObject>> =
                unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font(false) as &AnyObject]) };
            let label = NSString::from_str(&"8".repeat(digits));
            16.0 + unsafe { label.sizeWithAttributes(Some(&attributes)) }.width.ceil() + 10.0 + COLUMN
        } else {
            12.0 + COLUMN
        };
        let changed = self.ivars().width.replace(width) != width;
        if let Some(text) = self.ivars().text.load() {
            self.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, text.bounds().size.height)));
        }
        self.setNeedsDisplay(true);
        changed
    }

    /// Find also places the caret at the active match before scrolling.
    pub fn caret_moved(&self) {
        if self.isHidden() || self.ivars().rendering.get() {
            return;
        }
        let Some(text) = self.ivars().text.load() else { return };
        let changed = self.ivars().folding.borrow_mut().unfold_around(text.selectedRange().location);
        if let Some(span) = changed {
            self.invalidate(span);
        }
        self.setNeedsDisplay(true);
    }
}
