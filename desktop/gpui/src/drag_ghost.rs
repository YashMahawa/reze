//! The torn tab under the pointer once it leaves its window. GPUI draws a
//! drag only inside the window that began it, so over another window it
//! seemed to slide underneath. On macOS a small panel above every window
//! follows the pointer instead; elsewhere this does nothing.

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSBackingStoreType, NSBox, NSBoxType, NSColor, NSEvent, NSPanel, NSStatusWindowLevel, NSTextField, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    const WIDTH: f64 = 220.0;
    const HEIGHT: f64 = 40.0;

    thread_local! {
        static PANEL: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
    }

    fn color(color: gpui::Hsla) -> Retained<NSColor> {
        let c = gpui::Rgba::from(color);
        NSColor::colorWithSRGBRed_green_blue_alpha(c.r.into(), c.g.into(), c.b.into(), c.a.into())
    }

    fn make(title: &str, ink: gpui::Hsla, fill: gpui::Hsla, mtm: MainThreadMarker) -> Retained<NSPanel> {
        let size = NSSize::new(WIDTH, HEIGHT);
        let whole = NSRect::new(NSPoint::new(0.0, 0.0), size);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            whole,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // Owned here: closing must not release it a second time.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setLevel(NSStatusWindowLevel);
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        let pill = NSBox::initWithFrame(NSBox::alloc(mtm), whole);
        pill.setBoxType(NSBoxType::Custom);
        pill.setBorderWidth(0.0);
        pill.setCornerRadius(HEIGHT / 2.0);
        pill.setFillColor(&color(fill));
        pill.setContentViewMargins(NSSize::new(0.0, 0.0));
        let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
        label.setTextColor(Some(&color(ink)));
        label.setFrame(NSRect::new(NSPoint::new(18.0, 11.0), NSSize::new(WIDTH - 36.0, 18.0)));
        pill.addSubview(&label);
        panel.setContentView(Some(&pill));
        panel
    }

    pub fn show(title: &str, ink: gpui::Hsla, fill: gpui::Hsla) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        PANEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            let panel = slot.get_or_insert_with(|| make(title, ink, fill, mtm));
            let at = NSEvent::mouseLocation();
            panel.setFrameOrigin(NSPoint::new(at.x - WIDTH / 2.0, at.y - HEIGHT / 2.0));
            panel.orderFrontRegardless();
        });
    }

    pub fn hide() {
        if let Some(panel) = PANEL.with(|slot| slot.borrow_mut().take()) {
            panel.orderOut(None);
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{hide, show};

#[cfg(not(target_os = "macos"))]
pub fn show(_: &str, _: gpui::Hsla, _: gpui::Hsla) {}

#[cfg(not(target_os = "macos"))]
pub fn hide() {}
