//! GTK's Theme row: System, Light, Dark and Pure black as a row of pills,
//! the chosen one filled with the accent. A click chooses through the
//! (hidden) pop-up the app already answers, as the swatches do.

use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSAccessibility, NSStringDrawing, NSBezierPath, NSColor, NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSPopUpButton, NSView};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

const HEIGHT: f64 = 34.0;
const GAP: f64 = 6.0;
const PAD: f64 = 16.0;

pub struct Ivars {
    chosen: Cell<usize>,
    popup: OnceCell<Retained<NSPopUpButton>>,
    target: OnceCell<Retained<AnyObject>>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>, Retained<NSColor>, Retained<NSColor>)>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Segments;

    impl Segments {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let colors = self.ivars().colors.borrow();
            let fallback = (NSColor::controlAccentColor(), NSColor::whiteColor(), NSColor::quaternaryLabelColor(), NSColor::labelColor());
            let (accent, on_accent, tonal, text) = match colors.as_ref() {
                Some((a, b, c, d)) => (a.clone(), b.clone(), c.clone(), d.clone()),
                None => fallback,
            };
            let font = NSFont::systemFontOfSize_weight(15.0, unsafe { objc2_app_kit::NSFontWeightSemibold });
            for (index, r) in Self::cells().into_iter().enumerate() {
                let chosen = index == self.ivars().chosen.get();
                (if chosen { &accent } else { &tonal }).setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, HEIGHT / 2.0, HEIGHT / 2.0).fill();
                let title = NSString::from_str(crate::theme::SCHEMES[index].1);
                let color = if chosen { &on_accent } else { &text };
                let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                    NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &**color as &AnyObject])
                };
                let size = unsafe { title.sizeWithAttributes(Some(&attributes)) };
                let at = NSPoint::new(r.origin.x + (r.size.width - size.width) / 2.0, r.origin.y + (r.size.height - size.height) / 2.0);
                unsafe { title.drawAtPoint_withAttributes(at, Some(&attributes)) };
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = Self::cells().into_iter().position(|r| {
                at.x >= r.origin.x && at.x <= r.origin.x + r.size.width && at.y >= r.origin.y && at.y <= r.origin.y + r.size.height
            });
            if let Some(index) = hit {
                self.pick(index);
            }
        }
    }
);

impl Segments {
    fn widths() -> Vec<f64> {
        let font = NSFont::systemFontOfSize_weight(15.0, unsafe { objc2_app_kit::NSFontWeightSemibold });
        crate::theme::SCHEMES
            .iter()
            .map(|(_, name)| {
                let attributes: Retained<NSDictionary<NSString, AnyObject>> =
                    unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
                (unsafe { NSString::from_str(name).sizeWithAttributes(Some(&attributes)) }.width + 2.0 * PAD).ceil()
            })
            .collect()
    }

    fn cells() -> Vec<NSRect> {
        let mut x = 0.0;
        Self::widths()
            .into_iter()
            .map(|width| {
                let r = NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, HEIGHT));
                x += width + GAP;
                r
            })
            .collect()
    }

    pub fn width() -> f64 {
        Self::widths().iter().sum::<f64>() + GAP * (crate::theme::SCHEMES.len() as f64 - 1.0)
    }

    pub const HEIGHT: f64 = HEIGHT;

    pub fn new(mtm: MainThreadMarker, origin: NSPoint, popup: &NSPopUpButton, target: &AnyObject) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            chosen: Cell::new(0),
            popup: OnceCell::new(),
            target: OnceCell::new(),
            colors: RefCell::new(None),
        });
        let frame = NSRect::new(origin, NSSize::new(Self::width(), HEIGHT));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = this.ivars().popup.set(popup.retain());
        let _ = this.ivars().target.set(target.retain());
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityRadioGroupRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str("Theme")));
        this
    }

    fn pick(&self, index: usize) {
        self.set_chosen(index);
        if let (Some(popup), Some(target)) = (self.ivars().popup.get(), self.ivars().target.get()) {
            popup.selectItemAtIndex(index as isize);
            let _: () = unsafe { msg_send![&**target, schemeChosen: &**popup] };
        }
    }

    pub fn set_chosen(&self, index: usize) {
        self.ivars().chosen.set(index);
        let value = NSString::from_str(crate::theme::SCHEMES.get(index).map_or("", |(_, name)| name));
        unsafe { self.setAccessibilityValue(Some(&*value as &AnyObject)) };
        self.setNeedsDisplay(true);
    }

    pub fn set_colors(&self, accent: &NSColor, on_accent: &NSColor, tonal: &NSColor, text: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((accent.retain(), on_accent.retain(), tonal.retain(), text.retain()));
        self.setNeedsDisplay(true);
    }
}
