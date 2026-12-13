//! Source's status bar, as GTK's: Markdown, the caret's Ln/Col, then on the
//! right Typewriter and Wrap lines toggles and UTF-8. 42 px under the
//! source pane in Source and Split, on the surface at 72% with a hairline
//! above; toggles are 30 px pills, accent-tinted when on.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility as _, NSButton, NSColor, NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSStringDrawing,
    NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// GTK's .source-status min-height.
pub const HEIGHT: f64 = 42.0;
const PAD: f64 = 18.0;
const GAP: f64 = 14.0;

/// Whether Source wraps long lines (saved as `sourceWrap`, on as GTK's).
pub fn wrap() -> bool {
    crate::theme::load()["sourceWrap"].as_bool().unwrap_or(true)
}

struct Colors {
    surface: Retained<NSColor>,
    line: Retained<NSColor>,
    secondary: Retained<NSColor>,
    text: Retained<NSColor>,
    accent: Retained<NSColor>,
    hover: Retained<NSColor>,
}

thread_local! {
    static COLORS: RefCell<Option<Colors>> = const { RefCell::new(None) };
}

fn attributes(color: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    let font = NSFont::systemFontOfSize(15.0);
    unsafe { NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, color as &AnyObject]) }
}

pub struct BarIvars {
    position: RefCell<String>,
}

define_class!(
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BarIvars]
    pub struct Bar;

    impl Bar {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            COLORS.with(|colors| {
                let colors = colors.borrow();
                let Some(colors) = colors.as_ref() else { return };
                colors.surface.setFill();
                objc2_app_kit::NSRectFill(bounds);
                colors.line.setFill();
                objc2_app_kit::NSRectFill(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(bounds.size.width, 1.0)));
                let attributes = attributes(&colors.secondary);
                let mut x = PAD;
                for piece in ["Markdown".to_owned(), self.ivars().position.borrow().clone()] {
                    let text = NSString::from_str(&piece);
                    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
                    unsafe { text.drawAtPoint_withAttributes(NSPoint::new(x, ((bounds.size.height - size.height) / 2.0).round()), Some(&attributes)) };
                    x += size.width + GAP;
                }
                let text = NSString::from_str("UTF-8");
                let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
                unsafe {
                    text.drawAtPoint_withAttributes(
                        NSPoint::new(bounds.size.width - PAD - size.width, ((bounds.size.height - size.height) / 2.0).round()),
                        Some(&attributes),
                    )
                };
            });
        }
    }
);

pub struct PillIvars {
    hover: Cell<bool>,
}

define_class!(
    /// A GTK status-bar toggle: a 30 px pill, transparent, tinted on hover,
    /// accent at 22% when on.
    #[unsafe(super(NSButton, objc2_app_kit::NSControl, NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PillIvars]
    pub struct Pill;

    impl Pill {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let on = self.state() == 1;
            COLORS.with(|colors| {
                let colors = colors.borrow();
                let Some(colors) = colors.as_ref() else { return };
                let fill = if on {
                    Some(colors.accent.colorWithAlphaComponent(0.22))
                } else if self.ivars().hover.get() {
                    Some(colors.hover.clone())
                } else {
                    None
                };
                if let Some(fill) = fill {
                    crate::chrome::round(bounds, bounds.size.height / 2.0, &fill);
                }
                let attributes = attributes(if on { &colors.text } else { &colors.secondary });
                let title = self.title();
                let size = unsafe { title.sizeWithAttributes(Some(&attributes)) };
                unsafe {
                    title.drawAtPoint_withAttributes(
                        NSPoint::new(((bounds.size.width - size.width) / 2.0).round(), ((bounds.size.height - size.height) / 2.0).round()),
                        Some(&attributes),
                    )
                };
            });
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hover.set(true);
            dirty(self);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hover.set(false);
            dirty(self);
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            let options =
                NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveInKeyWindow | NSTrackingAreaOptions::InVisibleRect;
            let owner: &AnyObject = self;
            let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), self.bounds(), options, Some(owner), None) };
            self.addTrackingArea(&area);
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
        }
    }
);

impl Pill {
    fn new(mtm: MainThreadMarker, title: &str, tip: &str, on: bool, target: &AnyObject, action: objc2::runtime::Sel) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PillIvars { hover: Cell::new(false) });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setButtonType(objc2_app_kit::NSButtonType::PushOnPushOff);
        this.setBordered(false);
        this.setTitle(&NSString::from_str(&crate::i18n::tr(title)));
        this.setToolTip(Some(&NSString::from_str(&crate::i18n::tr(tip))));
        this.setState(if on { 1 } else { 0 });
        unsafe {
            this.setTarget(Some(target));
            this.setAction(Some(action));
        }
        let size = unsafe { this.title().sizeWithAttributes(Some(&attributes(&NSColor::textColor()))) };
        this.setFrameSize(NSSize::new((size.width + 24.0).ceil(), 30.0));
        this
    }
}

/// Ask `view` to draw again (NSControl hides NSView's form of this).
fn dirty(view: &NSView) {
    view.setNeedsDisplay(true);
}

/// The bar and its toggles.
pub struct Status {
    pub bar: Retained<Bar>,
    pub typewriter: Retained<Pill>,
    pub wrap: Retained<Pill>,
}

impl Status {
    /// `target` answers `toggleTypewriter:` and `toggleWrap:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, typewriter: bool) -> Self {
        let bar = Bar::alloc(mtm).set_ivars(BarIvars { position: RefCell::new(crate::i18n::tr("Ln {line}, Col {column}").replace("{line}", "1").replace("{column}", "1")) });
        let bar: Retained<Bar> = unsafe { msg_send![super(bar), initWithFrame: NSRect::ZERO] };
        bar.setAccessibilityElement(false);
        let typewriter =
            Pill::new(mtm, "Typewriter", "Typewriter scrolling", typewriter, target, objc2::sel!(toggleTypewriter:));
        let wrap = Pill::new(mtm, "Wrap lines", "Toggle line wrapping", wrap(), target, objc2::sel!(toggleWrap:));
        bar.addSubview(&typewriter);
        bar.addSubview(&wrap);
        bar.setHidden(true);
        Status { bar, typewriter, wrap }
    }

    /// Place the bar at `frame`; the toggles sit right, before UTF-8.
    pub fn place(&self, frame: NSRect) {
        self.bar.setFrame(frame);
        let utf8 = unsafe { NSString::from_str("UTF-8").sizeWithAttributes(Some(&attributes(&NSColor::textColor()))) }.width;
        let mut right = frame.size.width - PAD - utf8 - GAP;
        for pill in [&self.wrap, &self.typewriter] {
            let width = pill.frame().size.width;
            right -= width;
            pill.setFrameOrigin(NSPoint::new(right, ((HEIGHT - 30.0) / 2.0).round()));
            right -= GAP;
        }
        self.bar.setNeedsDisplay(true);
    }

    pub fn set_colors(ink: &crate::style::Ink) {
        COLORS.with(|colors| {
            *colors.borrow_mut() = Some(Colors {
                surface: crate::chrome::mix(&ink.paper, &ink.raised, 0.72),
                line: ink.line.colorWithAlphaComponent(0.6),
                secondary: ink.muted.clone(),
                text: ink.text.clone(),
                accent: ink.accent.clone(),
                hover: ink.text.colorWithAlphaComponent(0.08),
            });
        });
    }

    pub fn redraw(&self) {
        self.bar.setNeedsDisplay(true);
        dirty(&self.typewriter);
        dirty(&self.wrap);
    }

    /// The caret is on `line`, `column` (both from 1).
    pub fn set_position(&self, line: usize, column: usize) {
        let text = crate::i18n::tr("Ln {line}, Col {column}").replace("{line}", &line.to_string()).replace("{column}", &column.to_string());
        if *self.bar.ivars().position.borrow() != text {
            *self.bar.ivars().position.borrow_mut() = text;
            self.bar.setNeedsDisplay(true);
        }
    }
}

/// Line and column (from 1, the column in characters) of UTF-16 offset `at`.
pub fn position(source: &str, at: usize) -> (usize, usize) {
    let (mut line, mut column, mut units) = (1, 1, 0);
    for character in source.chars() {
        if units >= at {
            break;
        }
        units += character.len_utf16();
        if character == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    #[test]
    fn position_counts_lines_and_characters() {
        assert_eq!(super::position("ab\ncd", 0), (1, 1));
        assert_eq!(super::position("ab\ncd", 2), (1, 3));
        assert_eq!(super::position("ab\ncd", 3), (2, 1));
        assert_eq!(super::position("é😀\nx", 3), (1, 3));
    }
}
