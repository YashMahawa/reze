//! GTK's wide display equations: one wider than the column scrolls
//! sideways in its own strip instead of running off the page. Read keeps
//! the formula in the text at full width; a horizontal scroll view in the
//! page's colour lies over its line, holding the same picture.

use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility as _, NSUserInterfaceItemIdentification as _};
use objc2_app_kit::{NSColor, NSEvent, NSImageView, NSResponder, NSScrollView, NSTextAttachment, NSTextView, NSView};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

const MARK: &str = "reze-wide";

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
        strip.setDocumentView(Some(&document));
        // VoiceOver reads the formula from the text beneath.
        strip.setAccessibilityElement(false);
        text.addSubview(&strip as &NSView);
    }
}
