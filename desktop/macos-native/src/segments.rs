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
    /// GTK's segmented group: the row's whole width, in equal parts (0: each
    /// pill as wide as its title).
    span: Cell<f64>,
    /// The pills' (untranslated) titles: the theme names unless given.
    labels: Vec<&'static str>,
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
            let font = NSFont::systemFontOfSize_weight((15.0 * crate::theme::interface_scale()).round(), unsafe { objc2_app_kit::NSFontWeightSemibold });
            let cells = self.cells();
            let grouped = self.ivars().span.get() > 0.0;
            let last = cells.len().saturating_sub(1);
            for (index, r) in cells.into_iter().enumerate() {
                let chosen = index == self.ivars().chosen.get();
                (if chosen { &accent } else { &tonal }).setFill();
                let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, HEIGHT / 2.0, HEIGHT / 2.0);
                if grouped && !chosen && (index > 0 || index < last) {
                    // GTK's group: round outside, nearly square between parts
                    // (one path, so a translucent fill is painted once).
                    let inner = |x: f64, width: f64| NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(x, r.origin.y), NSSize::new(width, r.size.height)), 6.0, 6.0);
                    let shape = if index == 0 {
                        pill.appendBezierPath(&inner(r.origin.x + r.size.width / 2.0, r.size.width / 2.0));
                        pill
                    } else if index == last {
                        pill.appendBezierPath(&inner(r.origin.x, r.size.width / 2.0));
                        pill
                    } else {
                        inner(r.origin.x, r.size.width)
                    };
                    shape.setWindingRule(objc2_app_kit::NSWindingRule::NonZero);
                    shape.fill();
                } else {
                    pill.fill();
                }
                let title = NSString::from_str(&crate::i18n::tr(self.ivars().labels[index]));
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
            let hit = self.cells().into_iter().position(|r| {
                at.x >= r.origin.x && at.x <= r.origin.x + r.size.width && at.y >= r.origin.y && at.y <= r.origin.y + r.size.height
            });
            if let Some(index) = hit {
                self.pick(index);
            }
        }
    }
);

impl Segments {
    fn widths_of(labels: &[&str]) -> Vec<f64> {
        let font = NSFont::systemFontOfSize_weight((15.0 * crate::theme::interface_scale()).round(), unsafe { objc2_app_kit::NSFontWeightSemibold });
        labels
            .iter()
            .map(|name| {
                let attributes: Retained<NSDictionary<NSString, AnyObject>> =
                    unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
                (unsafe { NSString::from_str(&crate::i18n::tr(name)).sizeWithAttributes(Some(&attributes)) }.width + 2.0 * PAD).ceil()
            })
            .collect()
    }

    fn cells(&self) -> Vec<NSRect> {
        let span = self.ivars().span.get();
        let count = self.ivars().labels.len().max(1) as f64;
        if span > 0.0 {
            let width = (span - 3.0 * (count - 1.0)) / count;
            return (0..self.ivars().labels.len())
                .map(|index| NSRect::new(NSPoint::new((index as f64 * (width + 3.0)).round(), 0.0), NSSize::new(width.floor(), HEIGHT)))
                .collect();
        }
        let mut x = 0.0;
        Self::widths_of(&self.ivars().labels)
            .into_iter()
            .map(|width| {
                let r = NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, HEIGHT));
                x += width + GAP;
                r
            })
            .collect()
    }

    fn themes() -> Vec<&'static str> {
        crate::theme::SCHEMES.iter().map(|(_, name)| *name).collect()
    }

    fn width_of(labels: &[&str]) -> f64 {
        Self::widths_of(labels).iter().sum::<f64>() + GAP * (labels.len() as f64 - 1.0)
    }

    pub fn width() -> f64 {
        Self::width_of(&Self::themes())
    }

    pub const HEIGHT: f64 = HEIGHT;

    pub fn new(mtm: MainThreadMarker, origin: NSPoint, popup: &NSPopUpButton, target: &AnyObject) -> Retained<Self> {
        Self::with_labels(mtm, origin, popup, target, Self::themes(), "Theme")
    }

    /// Pills titled `labels` (translated when drawn), named `name` for
    /// VoiceOver; a click picks the popup's item of the same index.
    pub fn with_labels(mtm: MainThreadMarker, origin: NSPoint, popup: &NSPopUpButton, target: &AnyObject, labels: Vec<&'static str>, name: &str) -> Retained<Self> {
        let width = Self::width_of(&labels);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            labels,
            chosen: Cell::new(0),
            span: Cell::new(0.0),
            popup: OnceCell::new(),
            target: OnceCell::new(),
            colors: RefCell::new(None),
        });
        let frame = NSRect::new(origin, NSSize::new(width, HEIGHT));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = this.ivars().popup.set(popup.retain());
        let _ = this.ivars().target.set(target.retain());
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityRadioGroupRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr(name))));
        this
    }

    /// Fill `width` as GTK's segmented group: equal parts, joined.
    pub fn stretch(&self, width: f64) {
        self.ivars().span.set(width);
        self.setFrameSize(NSSize::new(width, HEIGHT));
        self.setNeedsDisplay(true);
    }

    fn pick(&self, index: usize) {
        self.set_chosen(index);
        if let (Some(popup), Some(target)) = (self.ivars().popup.get(), self.ivars().target.get()) {
            popup.selectItemAtIndex(index as isize);
            if let Some(action) = popup.action() {
                let _: bool = unsafe { msg_send![&**popup, sendAction: action, to: &**target] };
            }
        }
    }

    pub fn set_chosen(&self, index: usize) {
        self.ivars().chosen.set(index);
        let value = NSString::from_str(&self.ivars().labels.get(index).map_or(String::new(), |name| crate::i18n::tr(name)));
        unsafe { self.setAccessibilityValue(Some(&*value as &AnyObject)) };
        self.setNeedsDisplay(true);
    }

    pub fn set_colors(&self, accent: &NSColor, on_accent: &NSColor, tonal: &NSColor, text: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((accent.retain(), on_accent.retain(), tonal.retain(), text.retain()));
        self.setNeedsDisplay(true);
    }
}

thread_local! {
    /// Pill rows outside the Theme row, coloured with the Settings panel.
    static ADOPTED: RefCell<Vec<Retained<Segments>>> = const { RefCell::new(Vec::new()) };
}

/// Colour `segments` with the panel's theme from now on.
pub fn adopt(segments: &Segments) {
    ADOPTED.with(|all| all.borrow_mut().push(segments.retain()));
}

/// The panel's colours for every adopted pill row.
pub fn color_adopted(accent: &NSColor, on_accent: &NSColor, tonal: &NSColor, text: &NSColor) {
    ADOPTED.with(|all| {
        for segments in all.borrow().iter() {
            segments.set_colors(accent, on_accent, tonal, text);
        }
    });
}

pub struct ToggleIvars {
    control: OnceCell<Retained<objc2_app_kit::NSControl>>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>, Retained<NSColor>)>>,
}

define_class!(
    /// GTK's switch in the palette, over a hidden `NSSwitch`: a click
    /// flips the switch and sends its action, so the app is unchanged.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ToggleIvars]
    pub struct Toggle;

    impl Toggle {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            if crate::theme::strong_focus() { NSRect::ZERO } else { (NSRect::new(NSPoint::new(1.0, (self.bounds().size.height - 26.0) / 2.0), NSSize::new(46.0, 26.0)), 13.0).0 }
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            let (shape, radius) = (NSRect::new(NSPoint::new(1.0, (self.bounds().size.height - 26.0) / 2.0), NSSize::new(46.0, 26.0)), 13.0);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(shape, radius, radius).fill();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                49 | 36 | 76 => self.flip(),
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(control) = self.ivars().control.get() else { return };
            let state: isize = unsafe { msg_send![&**control, state] };
            let on = state == 1;
            let colors = self.ivars().colors.borrow();
            let Some((accent, on_accent, off)) = colors.as_ref() else { return };
            let b = self.bounds();
            let track = NSRect::new(NSPoint::new(1.0, (b.size.height - 26.0) / 2.0), NSSize::new(46.0, 26.0));
            let shape = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(track, 13.0, 13.0);
            if on {
                accent.setFill();
                shape.fill();
            } else {
                off.colorWithAlphaComponent(0.12).setFill();
                shape.fill();
                off.colorWithAlphaComponent(0.55).setStroke();
                shape.setLineWidth(1.5);
                shape.stroke();
            }
            let knob = if on { 18.0 } else { 14.0 };
            let x = if on { track.origin.x + track.size.width - 4.0 - knob } else { track.origin.x + 6.0 };
            let y = track.origin.y + (track.size.height - knob) / 2.0;
            (if on { on_accent } else { off }).setFill();
            NSBezierPath::bezierPathWithOvalInRect(NSRect::new(NSPoint::new(x, y), NSSize::new(knob, knob))).fill();
            strong_ring(self, NSRect::new(NSPoint::new(track.origin.x - 1.5, track.origin.y - 1.5), NSSize::new(track.size.width + 3.0, track.size.height + 3.0)), 14.5);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.flip();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            self.flip();
            true
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<AnyObject>> {
            self.ivars().control.get().map(|control| {
                let state: isize = unsafe { msg_send![&**control, state] };
                objc2_foundation::NSNumber::new_isize(state).into()
            })
        }
    }
);

impl Toggle {
    /// Over `control` (an `NSSwitch`), which it hides.
    pub fn over(control: &objc2_app_kit::NSControl) -> Option<Retained<Self>> {
        let mtm = MainThreadMarker::from(control);
        let parent = unsafe { control.superview() }?;
        let frame = control.frame();
        let this = Self::alloc(mtm).set_ivars(ToggleIvars { control: OnceCell::new(), colors: RefCell::new(None) });
        let place = NSRect::new(NSPoint::new(frame.origin.x + frame.size.width - 48.0, frame.origin.y + (frame.size.height - 30.0) / 2.0), NSSize::new(48.0, 30.0));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: place] };
        let _ = this.ivars().control.set(control.retain());
        control.setHidden(true);
        // VoiceOver reaches the drawn switch, as it did the hidden control.
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityCheckBoxRole }));
        let label = control.accessibilityLabel().or_else(|| control.downcast_ref::<objc2_app_kit::NSButton>().map(|button| button.title()));
        this.setAccessibilityLabel(label.as_deref());
        this.setAccessibilityHelp(control.accessibilityHelp().as_deref());
        parent.addSubview(&this);
        Some(this)
    }

    fn flip(&self) {
        let Some(control) = self.ivars().control.get() else { return };
        let state: isize = unsafe { msg_send![&**control, state] };
        let _: () = unsafe { msg_send![&**control, setState: if state == 1 { 0isize } else { 1isize }] };
        if let (Some(action), target) = (control.action(), unsafe { control.target() }) {
            unsafe { control.sendAction_to(Some(action), target.as_deref()) };
        }
        self.setNeedsDisplay(true);
    }

    pub fn set_colors(&self, accent: &NSColor, on_accent: &NSColor, off: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((accent.retain(), on_accent.retain(), off.retain()));
        self.setNeedsDisplay(true);
    }
}

thread_local! {
    /// The palette's accent, its ink and the outline, for `Radio`.
    static RADIO_COLORS: RefCell<Option<(Retained<NSColor>, Retained<NSColor>, Retained<NSColor>)>> = const { RefCell::new(None) };
}

/// Settings sets these when it takes the palette.
pub fn set_radio_colors(accent: &NSColor, on_accent: &NSColor, off: &NSColor) {
    RADIO_COLORS.with(|colors| *colors.borrow_mut() = Some((accent.retain(), on_accent.retain(), off.retain())));
}

pub struct RadioIvars {
    control: OnceCell<Retained<objc2_app_kit::NSButton>>,
    /// A row choice (`Radio::row`): its line under the title.
    subtitle: OnceCell<String>,
}

define_class!(
    /// GTK's radio button in the palette, over a hidden `NSButton` radio:
    /// a click chooses it and sends its action, so the page is unchanged.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RadioIvars]
    pub struct Radio;

    impl Radio {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            if self.ivars().subtitle.get().is_some() {
                return if crate::theme::strong_focus() { NSRect::ZERO } else { self.bounds() };
            }
            if crate::theme::strong_focus() { NSRect::ZERO } else { (NSRect::new(NSPoint::new(1.0, ((self.bounds().size.height - 18.0) / 2.0).round()), NSSize::new(18.0, 18.0)), 9.0).0 }
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            if self.ivars().subtitle.get().is_some() {
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), 20.0, 20.0).fill();
                return;
            }
            let (shape, radius) = (NSRect::new(NSPoint::new(1.0, ((self.bounds().size.height - 18.0) / 2.0).round()), NSSize::new(18.0, 18.0)), 9.0);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(shape, radius, radius).fill();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                49 | 36 | 76 => self.choose(),
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(control) = self.ivars().control.get() else { return };
            let on = control.state() == 1;
            let (accent, on_accent, off) = RADIO_COLORS.with(|colors| colors.borrow().clone()).unwrap_or_else(|| {
                (NSColor::controlAccentColor(), NSColor::whiteColor(), NSColor::secondaryLabelColor())
            });
            let b = self.bounds();
            if let Some(subtitle) = self.ivars().subtitle.get() {
                return self.draw_row(control, subtitle, on, &accent, &off, b);
            }
            let side = 18.0;
            let ring = NSRect::new(NSPoint::new(1.0, ((b.size.height - side) / 2.0).round()), NSSize::new(side, side));
            let circle = NSBezierPath::bezierPathWithOvalInRect(ring);
            if on {
                accent.setFill();
                circle.fill();
                on_accent.setFill();
                let dot = 7.0;
                NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                    NSPoint::new(ring.origin.x + (side - dot) / 2.0, ring.origin.y + (side - dot) / 2.0),
                    NSSize::new(dot, dot),
                ))
                .fill();
            } else {
                let inner = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                    NSPoint::new(ring.origin.x + 0.75, ring.origin.y + 0.75),
                    NSSize::new(side - 1.5, side - 1.5),
                ));
                off.setStroke();
                inner.setLineWidth(1.5);
                inner.stroke();
            }
            let font = control.font().unwrap_or_else(|| NSFont::systemFontOfSize(15.0));
            let color = NSColor::labelColor();
            let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &*color as &AnyObject])
            };
            let title = control.title();
            let size = unsafe { title.sizeWithAttributes(Some(&attributes)) };
            let at = NSPoint::new(side + 9.0, ((b.size.height - size.height) / 2.0).round());
            unsafe { title.drawAtPoint_withAttributes(at, Some(&attributes)) };
            strong_ring(self, NSRect::new(NSPoint::new(ring.origin.x - 1.0, ring.origin.y - 1.0), NSSize::new(side + 2.0, side + 2.0)), 10.0);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.choose();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            self.choose();
            true
        }
    }
);

impl Radio {
    /// GTK's list choice: a tonal row with a check when chosen, the title
    /// over `subtitle`.
    fn draw_row(&self, control: &objc2_app_kit::NSButton, subtitle: &str, on: bool, accent: &NSColor, muted: &NSColor, b: NSRect) {
        let flipped = self.isFlipped();
        if on {
            accent.colorWithAlphaComponent(0.16).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, 20.0, 20.0).fill();
            let (cx, cy) = (b.size.width - 27.0, b.size.height / 2.0);
            let dir = if flipped { 1.0 } else { -1.0 };
            let check = NSBezierPath::bezierPath();
            check.moveToPoint(NSPoint::new(cx - 7.0, cy + dir * 0.5));
            check.lineToPoint(NSPoint::new(cx - 2.0, cy + dir * 5.0));
            check.lineToPoint(NSPoint::new(cx + 7.0, cy - dir * 5.0));
            check.setLineWidth(2.2);
            check.setLineCapStyle(objc2_app_kit::NSLineCapStyle::Round);
            check.setLineJoinStyle(objc2_app_kit::NSLineJoinStyle::Round);
            accent.setStroke();
            check.stroke();
        }
        let draw = |text: &NSString, font: &NSFont, color: &NSColor, top: f64| {
            let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[font as &AnyObject, color as &AnyObject])
            };
            let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
            let y = if flipped { top } else { b.size.height - top - size.height };
            unsafe { text.drawAtPoint_withAttributes(NSPoint::new(16.0, y.round()), Some(&attributes)) };
        };
        let scale = crate::theme::interface_scale();
        draw(&control.title(), &NSFont::systemFontOfSize_weight((16.0 * scale).round(), unsafe { objc2_app_kit::NSFontWeightMedium }), &NSColor::labelColor(), 14.0);
        draw(&NSString::from_str(subtitle), &NSFont::systemFontOfSize((15.0 * scale).round()), muted, 14.0 + (24.0 * scale).round());
        strong_ring(self, b, 20.0);
    }

    /// GTK's list row over `control` (an `NSButton` radio), `width` wide,
    /// `height` tall, its `subtitle` under the title.
    pub fn row(control: &objc2_app_kit::NSButton, subtitle: &str, width: f64, height: f64) -> Option<Retained<Self>> {
        let mtm = MainThreadMarker::from(control);
        let parent = unsafe { control.superview() }?;
        let frame = control.frame();
        let ivars = RadioIvars { control: OnceCell::new(), subtitle: OnceCell::new() };
        let _ = ivars.subtitle.set(subtitle.to_owned());
        let this = Self::alloc(mtm).set_ivars(ivars);
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::new(frame.origin, NSSize::new(width, height))] };
        let _ = this.ivars().control.set(control.retain());
        control.setHidden(true);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityRadioButtonRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str(&format!("{}, {subtitle}", control.title()))));
        parent.addSubview(&this);
        Some(this)
    }

    /// Over `control` (an `NSButton` radio, already in its view), which it hides.
    pub fn over(control: &objc2_app_kit::NSButton) -> Option<Retained<Self>> {
        let mtm = MainThreadMarker::from(control);
        let parent = unsafe { control.superview() }?;
        let frame = control.frame();
        let this = Self::alloc(mtm).set_ivars(RadioIvars { control: OnceCell::new(), subtitle: OnceCell::new() });
        let place = NSRect::new(frame.origin, NSSize::new(frame.size.width + 10.0, frame.size.height.max(22.0)));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: place] };
        let _ = this.ivars().control.set(control.retain());
        control.setHidden(true);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityRadioButtonRole }));
        this.setAccessibilityLabel(Some(&control.title()));
        parent.addSubview(&this);
        Some(this)
    }

    fn choose(&self) {
        let Some(control) = self.ivars().control.get() else { return };
        control.setState(1);
        if let (Some(action), target) = (control.action(), unsafe { control.target() }) {
            unsafe { control.sendAction_to(Some(action), target.as_deref()) };
        }
        self.setNeedsDisplay(true);
    }
}

pub struct SliderIvars {
    control: OnceCell<Retained<objc2_app_kit::NSSlider>>,
    pressed: Cell<bool>,
    colors: RefCell<Option<Retained<NSColor>>>,
}

/// GTK's (and Qt's) expressive slider, in 96-dpi points.
const SLIDER_TRACK: f64 = 18.0;
const SLIDER_HANDLE: f64 = 32.0;
const SLIDER_HANDLE_WIDTH: f64 = 6.0;
const SLIDER_PRESSED_WIDTH: f64 = 4.0;
const SLIDER_GAP: f64 = 6.0;

define_class!(
    /// GTK's expressive slider over a hidden `NSSlider`: an 18 pt rounded
    /// track, a fill stopping 6 pt short of a 6 × 32 handle (4 × 38 while
    /// pressed). Dragging sets the slider and sends its action.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SliderIvars]
    pub struct Slider;

    impl Slider {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            if crate::theme::strong_focus() { NSRect::ZERO } else { (self.bounds(), 8.0).0 }
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            let (shape, radius) = (self.bounds(), 8.0);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(shape, radius, radius).fill();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                123 | 125 => self.step(-1.0),
                124 | 126 => self.step(1.0),
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(control) = self.ivars().control.get() else { return };
            let Some(accent) = self.ivars().colors.borrow().clone() else { return };
            let b = self.bounds();
            let width = b.size.width;
            let fraction = self.fraction(control);
            let handle_width = if self.ivars().pressed.get() { SLIDER_PRESSED_WIDTH } else { SLIDER_HANDLE_WIDTH };
            let handle_height = SLIDER_HANDLE + (SLIDER_HANDLE_WIDTH - handle_width) * 3.0;
            let x = fraction * (width - handle_width);
            let top = ((b.size.height - SLIDER_TRACK) / 2.0).round();
            accent.colorWithAlphaComponent(0.22).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(0.0, top), NSSize::new(width, SLIDER_TRACK)), SLIDER_TRACK / 2.0, SLIDER_TRACK / 2.0).fill();
            let filled = (x - SLIDER_GAP).max(0.0);
            if filled > 0.5 {
                let radius = (SLIDER_TRACK / 2.0).min(filled / 2.0);
                accent.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(0.0, top), NSSize::new(filled, SLIDER_TRACK)), radius, radius).fill();
            }
            // Clear the track behind the handle's gap on both sides.
            let handle = NSRect::new(NSPoint::new(x, ((b.size.height - handle_height) / 2.0).round()), NSSize::new(handle_width, handle_height));
            accent.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(handle, 3.0_f64.min(handle_width / 2.0), 3.0_f64.min(handle_width / 2.0)).fill();
            strong_ring(self, b, 8.0);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(true);
            self.track(event);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.track(event);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.ivars().pressed.set(false);
            self.track(event);
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn accessibility_increment(&self) -> bool {
            self.step(1.0);
            true
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn accessibility_decrement(&self) -> bool {
            self.step(-1.0);
            true
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<AnyObject>> {
            self.ivars().control.get().map(|control| objc2_foundation::NSNumber::new_f64(control.doubleValue()).into())
        }
    }
);

impl Slider {
    /// Over `control`, which it hides, as tall as GTK's (44 pt).
    pub fn over(control: &objc2_app_kit::NSSlider) -> Option<Retained<Self>> {
        let mtm = MainThreadMarker::from(control);
        let parent = unsafe { control.superview() }?;
        let frame = control.frame();
        let this = Self::alloc(mtm).set_ivars(SliderIvars { control: OnceCell::new(), pressed: Cell::new(false), colors: RefCell::new(None) });
        let place = NSRect::new(NSPoint::new(frame.origin.x, frame.origin.y + (frame.size.height - 44.0) / 2.0), NSSize::new(frame.size.width, 44.0));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: place] };
        let _ = this.ivars().control.set(control.retain());
        control.setHidden(true);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilitySliderRole }));
        this.setAccessibilityLabel(control.accessibilityLabel().as_deref());
        this.setAccessibilityHelp(control.accessibilityHelp().as_deref());
        parent.addSubview(&this);
        Some(this)
    }

    pub fn set_color(&self, accent: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some(accent.retain());
        self.setNeedsDisplay(true);
    }

    fn fraction(&self, control: &objc2_app_kit::NSSlider) -> f64 {
        let (min, max) = (control.minValue(), control.maxValue());
        if max <= min { 0.0 } else { ((control.doubleValue() - min) / (max - min)).clamp(0.0, 1.0) }
    }

    fn set_fraction(&self, fraction: f64) {
        let Some(control) = self.ivars().control.get() else { return };
        let (min, max) = (control.minValue(), control.maxValue());
        control.setDoubleValue(min + fraction.clamp(0.0, 1.0) * (max - min));
        if let (Some(action), target) = (control.action(), unsafe { control.target() }) {
            unsafe { control.sendAction_to(Some(action), target.as_deref()) };
        }
        self.setNeedsDisplay(true);
    }

    fn track(&self, event: &NSEvent) {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let width = self.bounds().size.width - SLIDER_HANDLE_WIDTH;
        if width > 0.0 {
            self.set_fraction((point.x - SLIDER_HANDLE_WIDTH / 2.0) / width);
        }
    }

    fn step(&self, by: f64) {
        let Some(control) = self.ivars().control.get() else { return };
        let fraction = self.fraction(control);
        self.set_fraction(fraction + by * 0.05);
    }
}

pub struct DropdownIvars {
    control: OnceCell<Retained<NSPopUpButton>>,
    colors: RefCell<Option<(Retained<NSColor>, Retained<NSColor>)>>,
}

define_class!(
    /// GTK's dropdown over a hidden `NSPopUpButton`: a 32 pt tonal pill
    /// with the chosen item in 15 pt text and a chevron, opening Reze's
    /// drawn popover menu (not AppKit's) to choose through the pop-up, so
    /// the action it already sends is unchanged.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DropdownIvars]
    pub struct Dropdown;

    impl Dropdown {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.setNeedsDisplay(true);
            true
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            if crate::theme::strong_focus() { NSRect::ZERO } else { (self.bounds(), 12.0).0 }
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            let (shape, radius) = (self.bounds(), 12.0);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(shape, radius, radius).fill();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                49 | 36 | 76 | 125 => self.open(),
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }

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
            let Some(control) = self.ivars().control.get() else { return };
            let colors = self.ivars().colors.borrow();
            let (tonal, text) = match colors.as_ref() {
                Some((tonal, text)) => (tonal.clone(), text.clone()),
                None => (NSColor::quaternaryLabelColor(), NSColor::labelColor()),
            };
            let b = self.bounds();
            let enabled = control.isEnabled();
            tonal.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, 12.0, 12.0).fill();
            let ink = if enabled { text.clone() } else { text.colorWithAlphaComponent(0.45) };
            let font = NSFont::systemFontOfSize((15.0 * crate::theme::interface_scale()).round());
            let title = control.titleOfSelectedItem().unwrap_or_else(|| NSString::from_str(""));
            let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
                NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font as &AnyObject, &*ink as &AnyObject])
            };
            let size = unsafe { title.sizeWithAttributes(Some(&attributes)) };
            let room = NSRect::new(NSPoint::new(DROPDOWN_PAD, (b.size.height - size.height) / 2.0), NSSize::new((b.size.width - DROPDOWN_PAD * 2.0 - 18.0).max(1.0), size.height));
            unsafe { title.drawInRect_withAttributes(room, Some(&attributes)) };
            // The chevron, 10 × 6, centred on the text's line.
            let cx = b.size.width - DROPDOWN_PAD - 5.0;
            let cy = (b.size.height / 2.0).round();
            let chevron = NSBezierPath::bezierPath();
            chevron.moveToPoint(NSPoint::new(cx - 5.0, cy - 2.5));
            chevron.lineToPoint(NSPoint::new(cx, cy + 2.5));
            chevron.lineToPoint(NSPoint::new(cx + 5.0, cy - 2.5));
            chevron.setLineWidth(1.8);
            chevron.setLineCapStyle(objc2_app_kit::NSLineCapStyle::Round);
            chevron.setLineJoinStyle(objc2_app_kit::NSLineJoinStyle::Round);
            ink.setStroke();
            chevron.stroke();
            strong_ring(self, self.bounds(), 12.0);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.open();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            self.open();
            true
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<AnyObject>> {
            self.ivars().control.get().and_then(|control| control.titleOfSelectedItem()).map(|title| title.into())
        }
    }
);

const DROPDOWN_PAD: f64 = 14.0;

impl Dropdown {
    /// Over `control`, which it hides, at its frame (32 pt tall).
    pub fn over(control: &NSPopUpButton) -> Option<Retained<Self>> {
        let mtm = MainThreadMarker::from(control);
        let parent = unsafe { control.superview() }?;
        let frame = control.frame();
        let height = 32.0_f64.max(frame.size.height.min(40.0));
        let place = NSRect::new(NSPoint::new(frame.origin.x, frame.origin.y + (frame.size.height - height) / 2.0), NSSize::new(frame.size.width, height));
        let this = Self::alloc(mtm).set_ivars(DropdownIvars { control: OnceCell::new(), colors: RefCell::new(None) });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: place] };
        let _ = this.ivars().control.set(control.retain());
        this.setAutoresizingMask(control.autoresizingMask());
        control.setHidden(true);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityPopUpButtonRole }));
        this.setAccessibilityLabel(control.accessibilityLabel().as_deref());
        this.setAccessibilityHelp(control.accessibilityHelp().as_deref());
        this.setToolTip(control.toolTip().as_deref());
        parent.addSubview(&this);
        Some(this)
    }

    pub fn set_colors(&self, tonal: &NSColor, text: &NSColor) {
        *self.ivars().colors.borrow_mut() = Some((tonal.retain(), text.retain()));
        self.setNeedsDisplay(true);
    }

    fn open(&self) {
        let Some(control) = self.ivars().control.get() else { return };
        if !control.isEnabled() {
            return;
        }
        let entries: Vec<crate::popmenu::Entry> = control
            .itemArray()
            .iter()
            .map(|item| {
                if item.isSeparatorItem() {
                    crate::popmenu::Entry::separator()
                } else {
                    let mut entry = crate::popmenu::Entry::new(item.title().to_string());
                    entry.enabled = item.isEnabled();
                    entry
                }
            })
            .collect();
        let popup = control.clone();
        let this = self.retain();
        crate::popmenu::show(self, self.bounds(), entries, false, move |index| {
            popup.selectItemAtIndex(index as isize);
            if let (Some(action), target) = (popup.action(), unsafe { popup.target() }) {
                unsafe { popup.sendAction_to(Some(action), target.as_deref()) };
            }
            this.setNeedsDisplay(true);
        });
    }
}

/// Strong focus rings (GTK's Accessibility setting): a 3 pt, fully
/// opaque outline drawn by the view in place of macOS's soft ring.
fn strong_ring(view: &NSView, shape: NSRect, radius: f64) {
    if !crate::theme::strong_focus() {
        return;
    }
    let focused = view.window().and_then(|window| window.firstResponder()).is_some_and(|responder| {
        std::ptr::eq(&*responder as *const _ as *const std::ffi::c_void, view as *const _ as *const std::ffi::c_void)
    });
    if !focused {
        return;
    }
    let ring = NSRect::new(NSPoint::new(shape.origin.x + 1.5, shape.origin.y + 1.5), NSSize::new(shape.size.width - 3.0, shape.size.height - 3.0));
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ring, (radius - 1.5).max(0.0), (radius - 1.5).max(0.0));
    path.setLineWidth(3.0);
    NSColor::keyboardFocusIndicatorColor().colorWithAlphaComponent(1.0).setStroke();
    path.stroke();
}
