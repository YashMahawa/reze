//! GTK's PDF sliders: margins, text size and line spacing as drawn
//! sliders, each with its value and unit in a tinted chip after it.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSSlider, NSTextAlignment, NSTextField, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

/// Which value a slider sets: its range, step and unit (GTK's sheet).
#[derive(Clone, Copy)]
pub enum Kind {
    Margin,
    Size,
    Spacing,
    Paragraph,
}

impl Kind {
    fn range(self) -> (f64, f64, f64) {
        match self {
            Self::Margin => (4.0, 60.0, 1.0),
            Self::Size => (5.0, 24.0, 0.5),
            Self::Spacing => (0.9, 2.2, 0.05),
            Self::Paragraph => (0.0, 3.0, 0.05),
        }
    }

    fn chip(self, value: f64) -> String {
        match self {
            Self::Margin => format!("{value:.0} mm"),
            Self::Size => format!("{value} pt"),
            Self::Spacing => format!("{value:.2}×"),
            Self::Paragraph => format!("{value:.2} em"),
        }
    }

    fn snap(self, value: f64) -> f64 {
        let (low, high, step) = self.range();
        ((value / step).round() * step).clamp(low, high)
    }
}

pub struct State {
    rows: RefCell<Vec<(Retained<NSSlider>, Retained<NSTextField>, Kind)>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub struct Sliders;

    impl Sliders {
        #[unsafe(method(moved:))]
        fn moved(&self, sender: &NSSlider) {
            for (slider, chip, kind) in self.ivars().rows.borrow().iter() {
                if std::ptr::eq(&**slider, sender) {
                    let value = kind.snap(slider.doubleValue());
                    chip.setStringValue(&NSString::from_str(&kind.chip(value)));
                    slider.setAccessibilityValueDescription(Some(&NSString::from_str(&kind.chip(value))));
                }
            }
        }
    }
);

impl Sliders {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State { rows: RefCell::new(Vec::new()) });
        unsafe { msg_send![super(this), init] }
    }

    /// A slider in `frame` (its chip after it, inside `frame`'s width).
    pub fn add(&self, view: &NSView, frame: NSRect, kind: Kind, value: f64, ink: &crate::style::Ink, label: &str) {
        let mtm = self.mtm();
        let (low, high, _) = kind.range();
        let chip_width = (76.0 * crate::theme::interface_scale()).round();
        let slider = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(kind.snap(value), low, high, Some(self), Some(sel!(moved:)), mtm)
        };
        slider.setContinuous(true);
        slider.setFrame(NSRect::new(frame.origin, NSSize::new(frame.size.width - chip_width - 8.0, frame.size.height)));
        slider.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr(label))));
        view.addSubview(&slider);
        // The chip: the value in a rounded, lightly filled well.
        let well = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(frame.origin.x + frame.size.width - chip_width, frame.origin.y + (frame.size.height - 30.0) / 2.0), NSSize::new(chip_width, 30.0)),
        );
        well.setWantsLayer(true);
        if let Some(layer) = well.layer() {
            let fill = ink.text.colorWithAlphaComponent(0.07);
            let colour: *const std::ffi::c_void = unsafe { msg_send![&*fill, CGColor] };
            let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: 12.0_f64] };
        }
        let chip = NSTextField::labelWithString(&NSString::from_str(&kind.chip(kind.snap(value))), mtm);
        chip.setFont(Some(&crate::chrome::ui_font(15.0, 600.0)));
        chip.setTextColor(Some(&ink.text));
        chip.setAlignment(NSTextAlignment::Center);
        let height = chip.fittingSize().height.ceil();
        chip.setFrame(NSRect::new(NSPoint::new(0.0, (30.0 - height) / 2.0), NSSize::new(chip_width, height)));
        chip.setAccessibilityElement(false);
        well.addSubview(&chip);
        view.addSubview(&well);
        self.ivars().rows.borrow_mut().push((slider, chip, kind));
    }

    /// GTK's export row: `label` with the value chip at the row's end
    /// (`x`, `y`, `width` wide), the slider the whole width under it;
    /// returns the row's height.
    pub fn add_stacked(&self, view: &NSView, x: f64, y: f64, width: f64, kind: Kind, value: f64, ink: &crate::style::Ink, label: &str) -> f64 {
        let mtm = self.mtm();
        let scale = crate::theme::interface_scale();
        let title = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr(label)), mtm);
        title.setFont(Some(&crate::chrome::ui_font(15.0, 500.0)));
        title.setTextColor(Some(&ink.text));
        let line = (34.0 * scale).round();
        let height = title.fittingSize().height.ceil();
        title.setFrame(NSRect::new(NSPoint::new(x, y + (line - height) / 2.0), NSSize::new(width * 0.6, height)));
        view.addSubview(&title);
        let chip = NSTextField::labelWithString(&NSString::from_str(&kind.chip(kind.snap(value))), mtm);
        chip.setFont(Some(&crate::chrome::ui_font(15.0, 650.0)));
        chip.setTextColor(Some(&ink.on_tertiary));
        chip.setAlignment(NSTextAlignment::Center);
        let chip_width = (84.0 * scale).round();
        let chip_height = chip.fittingSize().height.ceil();
        let tall = (chip_height + 6.0).ceil();
        let well = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(x + width - chip_width, y + (line - tall) / 2.0), NSSize::new(chip_width, tall)));
        well.setWantsLayer(true);
        if let Some(layer) = well.layer() {
            let colour: *const std::ffi::c_void = unsafe { msg_send![&*ink.tertiary, CGColor] };
            let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: tall / 2.0] };
        }
        chip.setFrame(NSRect::new(NSPoint::new(0.0, 3.0), NSSize::new(chip_width, chip_height)));
        chip.setAccessibilityElement(false);
        well.addSubview(&chip);
        view.addSubview(&well);
        let (low, high, _) = kind.range();
        let slider = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(kind.snap(value), low, high, Some(self), Some(sel!(moved:)), mtm)
        };
        slider.setContinuous(true);
        slider.setFrame(NSRect::new(NSPoint::new(x, y + line + 2.0), NSSize::new(width, 30.0)));
        slider.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr(label))));
        view.addSubview(&slider);
        self.ivars().rows.borrow_mut().push((slider, chip, kind));
        line + 2.0 + 30.0 + 10.0
    }

    /// The chosen value of row `index`, snapped to its step.
    pub fn value(&self, index: usize) -> Option<f64> {
        self.ivars().rows.borrow().get(index).map(|(slider, _, kind)| kind.snap(slider.doubleValue()))
    }
}
