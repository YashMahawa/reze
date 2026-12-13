//! GTK's scrollbar on every Mac scroll view, in place of AppKit's: an
//! overlay with no track, a 6 pt pill of the text at 30 % that widens to
//! 10 pt in the accent at 82 % under the pointer (the accent itself while
//! dragged), over a faint track only while hovered.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBezierPath, NSColor, NSEvent, NSScrollView, NSScroller, NSScrollerPart, NSScrollerStyle, NSTrackingArea, NSTrackingAreaOptions};
use objc2_foundation::{NSRect, NSSize};

thread_local! {
    /// The palette's text and accent.
    static COLORS: RefCell<Option<(Retained<NSColor>, Retained<NSColor>)>> = const { RefCell::new(None) };
    /// Every drawn scroller, to repaint when the palette changes.
    static ALL: RefCell<Vec<Weak<Scroller>>> = const { RefCell::new(Vec::new()) };
}

/// The app sets the palette; open scrollers repaint in it.
pub fn set_colors(ink: &crate::style::Ink) {
    COLORS.with(|colors| *colors.borrow_mut() = Some((ink.text.clone(), ink.accent.clone())));
    ALL.with(|all| {
        all.borrow_mut().retain(|weak| match weak.load() {
            Some(scroller) => {
                objc2_app_kit::NSView::setNeedsDisplay(&scroller, true);
                true
            }
            None => false,
        })
    });
}

/// The palette's text and accent, for other drawn controls.
pub fn palette() -> (Retained<NSColor>, Retained<NSColor>) {
    colors()
}

fn colors() -> (Retained<NSColor>, Retained<NSColor>) {
    COLORS.with(|colors| colors.borrow().clone()).unwrap_or_else(|| (NSColor::labelColor(), NSColor::controlAccentColor()))
}

pub struct ScrollerIvars {
    hover: Cell<bool>,
    dragging: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSScroller))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ScrollerIvars]
    pub struct Scroller;

    impl Scroller {
        #[unsafe(method(isCompatibleWithOverlayScrollers))]
        fn overlay_compatible() -> bool {
            true
        }

        /// Always an overlay, even with "Show scroll bars: Always":
        /// AppKit's legacy style tiles a grey track beside the content.
        #[unsafe(method(setScrollerStyle:))]
        fn set_style(&self, _style: NSScrollerStyle) {
            let _: () = unsafe { msg_send![super(self), setScrollerStyle: NSScrollerStyle::Overlay] };
        }

        /// AppKit picks the system's style when the view joins a window
        /// (legacy without a trackpad): overlay again.
        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            if self.window().is_some() {
                if let Some(scroll) = self.enclosingScrollView() {
                    if scroll.scrollerStyle() != NSScrollerStyle::Overlay {
                        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
                    }
                    if std::env::var_os("REZE_WIDGET_LOG").is_some() {
                        eprintln!("reze-probe scroller style={:?}", scroll.scrollerStyle());
                    }
                }
            }
        }

        /// No AppKit track: only GTK's hover trough and the pill.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let slot = self.rectForPart(NSScrollerPart::KnobSlot);
            self.drawKnobSlotInRect_highlight(slot, false);
            self.drawKnob();
        }

        #[unsafe(method(drawKnobSlotInRect:highlight:))]
        fn draw_slot(&self, slot: NSRect, _highlight: bool) {
            if !self.ivars().hover.get() && !self.ivars().dragging.get() {
                return;
            }
            let (text, _) = colors();
            text.colorWithAlphaComponent(0.06).setFill();
            let track = inset(slot, 2.0);
            let radius = track.size.width.min(track.size.height) / 2.0;
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(track, radius, radius).fill();
        }

        #[unsafe(method(drawKnob))]
        fn draw_knob(&self) {
            let knob = self.rectForPart(NSScrollerPart::Knob);
            if knob.size.width <= 0.0 || knob.size.height <= 0.0 {
                return;
            }
            let (text, accent) = colors();
            let lit = self.ivars().hover.get() || self.ivars().dragging.get();
            let thickness = if lit { 10.0 } else { 6.0 };
            let vertical = knob.size.height >= knob.size.width;
            // Centred across the scroller, GTK's length along it.
            let pill = if vertical {
                let x = knob.origin.x + (knob.size.width - thickness) / 2.0;
                NSRect::new(objc2_foundation::NSPoint::new(x, knob.origin.y + 2.0), NSSize::new(thickness, (knob.size.height - 4.0).max(32.0)))
            } else {
                let y = knob.origin.y + (knob.size.height - thickness) / 2.0;
                NSRect::new(objc2_foundation::NSPoint::new(knob.origin.x + 2.0, y), NSSize::new((knob.size.width - 4.0).max(32.0), thickness))
            };
            let fill = if self.ivars().dragging.get() {
                accent
            } else if lit {
                accent.colorWithAlphaComponent(0.82)
            } else {
                text.colorWithAlphaComponent(0.30)
            };
            fill.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(pill, thickness / 2.0, thickness / 2.0).fill();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hover.set(true);
            objc2_app_kit::NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hover.set(false);
            objc2_app_kit::NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // AppKit tracks the drag inside the super call.
            self.ivars().dragging.set(true);
            objc2_app_kit::NSView::setNeedsDisplay(self, true);
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            self.ivars().dragging.set(false);
            objc2_app_kit::NSView::setNeedsDisplay(self, true);
        }
    }
);

fn inset(rect: NSRect, by: f64) -> NSRect {
    NSRect::new(
        objc2_foundation::NSPoint::new(rect.origin.x + by, rect.origin.y + by),
        NSSize::new((rect.size.width - by * 2.0).max(0.0), (rect.size.height - by * 2.0).max(0.0)),
    )
}

fn make(mtm: MainThreadMarker, frame: NSRect) -> Retained<Scroller> {
    let this = Scroller::alloc(mtm).set_ivars(ScrollerIvars { hover: Cell::new(false), dragging: Cell::new(false) });
    let scroller: Retained<Scroller> = unsafe { msg_send![super(this), initWithFrame: frame] };
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveInActiveApp | NSTrackingAreaOptions::InVisibleRect,
            Some(&scroller),
            None,
        )
    };
    scroller.addTrackingArea(&area);
    ALL.with(|all| all.borrow_mut().push(Weak::from_retained(&scroller)));
    scroller
}

/// Give `scroll` GTK's overlay scrollbars (those it shows).
pub fn adopt(scroll: &NSScrollView) {

    let mtm = MainThreadMarker::from(scroll);
    if scroll.hasVerticalScroller() {
        let frame = scroll.verticalScroller().map(|s| s.frame()).filter(|f| f.size.height > f.size.width).unwrap_or(NSRect::new(objc2_foundation::NSPoint::new(0.0, 0.0), NSSize::new(15.0, 100.0)));
        scroll.setVerticalScroller(Some(&make(mtm, frame)));
    }
    if scroll.hasHorizontalScroller() {
        let frame = scroll.horizontalScroller().map(|s| s.frame()).filter(|f| f.size.width > f.size.height).unwrap_or(NSRect::new(objc2_foundation::NSPoint::new(0.0, 0.0), NSSize::new(100.0, 15.0)));
        scroll.setHorizontalScroller(Some(&make(mtm, frame)));
    }
    // After the scrollers, so the style reaches them too.
    scroll.setScrollerStyle(NSScrollerStyle::Overlay);
    watch_preference();
}

/// AppKit restyles every scroll view when the system's "Show scroll
/// bars" changes; put GTK's overlay back afterwards.
fn watch_preference() {
    thread_local!(static WATCHING: Cell<bool> = const { Cell::new(false) });
    if WATCHING.with(|watching| watching.replace(true)) {
        return;
    }
    let block = block2::RcBlock::new(|_note: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        ALL.with(|all| {
            for scroller in all.borrow().iter().filter_map(|weak| weak.load()) {
                if let Some(scroll) = scroller.enclosingScrollView() {
                    scroll.setScrollerStyle(NSScrollerStyle::Overlay);
                }
            }
        });
    });
    let center = objc2_foundation::NSNotificationCenter::defaultCenter();
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(objc2_app_kit::NSPreferredScrollerStyleDidChangeNotification),
            None,
            Some(&objc2_foundation::NSOperationQueue::mainQueue()),
            &block,
        )
    };
    // Lives as long as the app.
    std::mem::forget(token);
}
