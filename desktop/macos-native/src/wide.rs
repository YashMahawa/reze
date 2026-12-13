//! GTK's wide display equations: one wider than the column scrolls
//! sideways in its own strip instead of running off the page. Read keeps
//! the formula in the text at full width; a horizontal scroll view in the
//! page's colour lies over its line, holding the same picture.

use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility as _, NSUserInterfaceItemIdentification as _};
use objc2_app_kit::{NSColor, NSEvent, NSImageView, NSResponder, NSScrollView, NSTextAttachment, NSTextView, NSView};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSAttributedStringAttachmentConveniences as _;
use objc2::AnyThread as _;
use objc2_app_kit::{NSImage, NSLayoutManager, NSTextContainer, NSTextStorage};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSPoint, NSRange, NSRect, NSSize, NSString};

const MARK: &str = "reze-wide";
/// The attribute on a wide table's placeholder that carries the table.
const TABLE: &str = "RezeWideTable";

/// A wide table's place in the page: an empty picture the column's width
/// and the table's height, carrying the table laid out at full `width`.
/// `place` lays a sideways strip holding the real table over it.
pub fn table_holder(table: &NSAttributedString, width: f64, column: f64) -> Retained<NSAttributedString> {
    let storage = { let storage = NSTextStorage::new(); storage.setAttributedString(table); storage };
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width + 10.0, 1.0e7));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    layout.ensureLayoutForTextContainer(&container);
    let height = layout.usedRectForTextContainer(&container).size.height.ceil().max(8.0);
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(column.max(8.0) - 12.0, height));
    let attachment = NSTextAttachment::new();
    attachment.setImage(Some(&image));
    attachment.setBounds(NSRect::new(NSPoint::new(0.0, 0.0), image.size()));
    let piece = NSMutableAttributedString::from_attributed_nsstring(&NSAttributedString::attributedStringWithAttachment(&attachment));
    unsafe { piece.addAttribute_value_range(&NSString::from_str(TABLE), table as &AnyObject, NSRange::new(0, piece.length())) };
    Retained::into_super(piece)
}

define_class!(
    /// Sideways only: a mostly vertical scroll goes on to the page.
    #[unsafe(super(NSScrollView, NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Strip;

    impl Strip {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            if event.scrollingDeltaX().abs() > event.scrollingDeltaY().abs() {
                let _: () = unsafe { msg_send![super(self), scrollWheel: event] };
            } else if let Some(next) = unsafe { self.nextResponder() } {
                next.scrollWheel(event);
            }
        }
    }
);

/// Take every strip away.
pub fn clear(text: &NSTextView) {
    let mark = NSString::from_str(MARK);
    for view in text.subviews().iter() {
        if view.identifier().is_some_and(|id| id.isEqualToString(&mark)) {
            view.removeFromSuperview();
        }
    }
}

/// Lay the strips over `text`'s too-wide pictures again (after a render,
/// a fill or a resize).
pub fn place(text: &NSTextView, paper: &NSColor) {
    let mtm = MainThreadMarker::from(text);
    clear(text);
    let mark = NSString::from_str(MARK);
    let (Some(storage), Some(layout), Some(container)) = (unsafe { text.textStorage() }, unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else { return };
    let padding = container.lineFragmentPadding();
    let column = container.size().width - 2.0 * padding;
    if column < 40.0 {
        return;
    }
    let origin = text.textContainerOrigin();
    let key = unsafe { objc2_app_kit::NSAttachmentAttributeName };
    let length = storage.length();
    let mut at = 0;
    while at < length {
        let mut span = NSRange::new(0, 0);
        let value = unsafe { storage.attribute_atIndex_longestEffectiveRange_inRange(key, at, &mut span, NSRange::new(at, length - at)) };
        at = (span.location + span.length).max(at + 1);
        let Some(attachment) = value.and_then(|value| value.downcast::<NSTextAttachment>().ok()) else { continue };
        let table = unsafe { storage.attribute_atIndex_effectiveRange(&NSString::from_str(TABLE), span.location, std::ptr::null_mut()) };
        if let Some(table) = table.and_then(|value| value.downcast::<NSAttributedString>().ok()) {
            let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(span.location, 1), std::ptr::null_mut()) };
            let glyph = layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
            table_strip(text, &table, NSRect::new(NSPoint::new(origin.x + padding, origin.y + glyph.origin.y), NSSize::new(column, glyph.size.height)), paper);
            continue;
        }
        let Some(image) = attachment.image() else { continue };
        let size = attachment.bounds().size;
        let size = if size.width > 0.0 { size } else { image.size() };
        if size.width <= column + 1.0 {
            continue;
        }
        let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(span.location, 1), std::ptr::null_mut()) };
        let line = unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyphs.location, std::ptr::null_mut()) };
        let glyph = layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
        let frame = NSRect::new(
            NSPoint::new(origin.x + padding, origin.y + line.origin.y),
            NSSize::new(column, line.size.height.max(glyph.size.height)),
        );
        let strip: objc2::rc::Retained<Strip> = unsafe { msg_send![Strip::alloc(mtm), initWithFrame: frame] };
        strip.setIdentifier(Some(&mark));
        strip.setHasHorizontalScroller(true);
        strip.setHasVerticalScroller(false);
        strip.setAutohidesScrollers(true);
        strip.setBackgroundColor(paper);
        strip.setDrawsBackground(true);
        strip.setBorderType(objc2_app_kit::NSBorderType::NoBorder);
        let picture = NSImageView::imageViewWithImage(&image, mtm);
        picture.setImageScaling(objc2_app_kit::NSImageScaling::ScaleProportionallyUpOrDown);
        // The formula where the text puts it, down its line.
        let top = glyph.origin.y - line.origin.y;
        picture.setFrame(NSRect::new(NSPoint::new(0.0, top.max(0.0)), size));
        let document = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.width + 8.0, frame.size.height)));
        document.addSubview(&picture);
        crate::scroller::adopt(&strip);
        strip.setDocumentView(Some(&document));
        // VoiceOver reads the formula from the text beneath.
        strip.setAccessibilityElement(false);
        text.addSubview(&strip as &NSView);
    }
}

/// A strip holding the table itself, selectable and read by VoiceOver.
fn table_strip(text: &NSTextView, table: &NSAttributedString, frame: NSRect, paper: &NSColor) {
    let mtm = MainThreadMarker::from(text);
    let strip: Retained<Strip> = unsafe { msg_send![Strip::alloc(mtm), initWithFrame: frame] };
    strip.setIdentifier(Some(&NSString::from_str(MARK)));
    strip.setHasHorizontalScroller(true);
    strip.setHasVerticalScroller(false);
    strip.setAutohidesScrollers(true);
    strip.setBackgroundColor(paper);
    strip.setDrawsBackground(true);
    strip.setBorderType(objc2_app_kit::NSBorderType::NoBorder);
    let storage = { let storage = NSTextStorage::new(); storage.setAttributedString(table); storage };
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(1.0e6, 1.0e7));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    layout.ensureLayoutForTextContainer(&container);
    let used = layout.usedRectForTextContainer(&container).size;
    let size = NSSize::new(used.width.ceil() + 12.0, frame.size.height);
    container.setContainerSize(size);
    let view = NSTextView::initWithFrame_textContainer(NSTextView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size), Some(&container));
    view.setEditable(false);
    view.setSelectable(true);
    view.setDrawsBackground(false);
    view.setTextContainerInset(NSSize::new(0.0, 0.0));
    crate::scroller::adopt(&strip);
    strip.setDocumentView(Some(&view));
    text.addSubview(&strip as &NSView);
}
