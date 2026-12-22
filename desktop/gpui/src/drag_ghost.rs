//! The torn tab under the pointer once it leaves its window. GPUI draws a
//! drag only inside the window that began it, so over another window it
//! seemed to slide underneath. On macOS a small panel above every window
//! follows the pointer instead. On Wayland the same pill is the icon of a
//! real drag-and-drop (`icon`); elsewhere this does nothing.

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

/// The pill as a Wayland drag icon, sharp at `scale`.
#[cfg(target_os = "linux")]
pub fn icon(title: &str, ink: gpui::Hsla, fill: gpui::Hsla, scale: f32) -> Option<gpui_platform_linux::tab_drag::Icon> {
    use resvg::{tiny_skia, usvg};
    const WIDTH: u32 = 220;
    const HEIGHT: u32 = 40;
    const LETTERS: usize = 24;
    let hex = |color: gpui::Hsla| {
        let c = gpui::Rgba::from(color);
        format!("#{:02x}{:02x}{:02x}", (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8)
    };
    let mut label: String = title.chars().take(LETTERS).collect();
    if title.chars().count() > LETTERS {
        label.push('…');
    }
    let label = label.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}"><rect width="{WIDTH}" height="{HEIGHT}" rx="20" fill="{}"/><text x="18" y="25" font-size="14" font-family="{}" fill="{}">{label}</text></svg>"#,
        hex(fill),
        "Manrope, Noto Sans",
        hex(ink),
    );
    let (fonts, _) = crate::render_cache::svg_fonts();
    let options = usvg::Options { fontdb: fonts.clone(), ..Default::default() };
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let scale = scale.ceil().clamp(1.0, 4.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(WIDTH * scale, HEIGHT * scale)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale as f32, scale as f32), &mut pixmap.as_mut());
    // Wayland's ARGB8888 is BGRA in memory, premultiplied as tiny-skia's.
    let mut pixels = pixmap.take();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(gpui_platform_linux::tab_drag::Icon { width: WIDTH * scale, height: HEIGHT * scale, scale, pixels })
}
