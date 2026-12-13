//! GTK's progress bar in place of AppKit's: a 6 pt rounded trough of the
//! text at 10 % with the accent filling it (a sliding segment while the
//! amount is unknown). Callers keep NSProgressIndicator's API.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBezierPath, NSProgressIndicator, NSView};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSSize, NSTimer};

pub struct ProgressIvars {
    timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    #[unsafe(super(NSProgressIndicator))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ProgressIvars]
    pub struct Progress;

    impl Progress {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let height = bounds.size.height.min(6.0);
            let width = bounds.size.width;
            let y = bounds.origin.y + (bounds.size.height - height) / 2.0;
            let pill = |from: f64, to: f64| {
                let rect = NSRect::new(NSPoint::new(bounds.origin.x + from, y), NSSize::new((to - from).max(0.0), height));
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, height / 2.0, height / 2.0)
            };
            let (text, accent) = crate::scroller::palette();
            text.colorWithAlphaComponent(0.10).setFill();
            pill(0.0, width).fill();
            let (start, length) = if self.isIndeterminate() {
                let phase = (NSDate::now().timeIntervalSinceReferenceDate() % 1.4) / 1.4;
                (-0.3 + phase * 1.3, 0.3)
            } else {
                let span = (self.maxValue() - self.minValue()).max(f64::EPSILON);
                (0.0, ((self.doubleValue() - self.minValue()) / span).clamp(0.0, 1.0))
            };
            let (from, to) = (start.max(0.0) * width, (start + length).min(1.0) * width);
            if to - from >= 1.0 {
                accent.setFill();
                pill(from, to.max(from + height)).fill();
            }
        }

        #[unsafe(method(setDoubleValue:))]
        fn set_double_value(&self, value: f64) {
            let _: () = unsafe { msg_send![super(self), setDoubleValue: value] };
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(startAnimation:))]
        fn start_animation(&self, _sender: Option<&AnyObject>) {
            if self.ivars().timer.borrow().is_some() {
                return;
            }
            let weak = Weak::from(self);
            let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
                if let Some(bar) = weak.load() {
                    NSView::setNeedsDisplay(&bar, true);
                }
            });
            let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &block) };
            *self.ivars().timer.borrow_mut() = Some(timer);
        }

        #[unsafe(method(stopAnimation:))]
        fn stop_animation(&self, _sender: Option<&AnyObject>) {
            if let Some(timer) = self.ivars().timer.borrow_mut().take() {
                timer.invalidate();
            }
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn moved(&self) {
            // Off screen: no timer keeps it alive.
            if self.window().is_none() {
                if let Some(timer) = self.ivars().timer.borrow_mut().take() {
                    timer.invalidate();
                }
            }
        }
    }
);

/// A GTK progress bar, typed as AppKit's.
pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSProgressIndicator> {
    let this = Progress::alloc(mtm).set_ivars(ProgressIvars { timer: RefCell::new(None) });
    let bar: Retained<Progress> = unsafe { msg_send![super(this), initWithFrame: frame] };
    bar.setStyle(objc2_app_kit::NSProgressIndicatorStyle::Bar);
    Retained::into_super(bar)
}
