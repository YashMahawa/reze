//! Frosted surfaces, as GTK's `glass.rs`: what was painted behind one is
//! blurred (our patch of GPUI, `vendor/`) under a translucent tint. Where the
//! renderer can't blur, the tint stays solid.

use gpui::{
    fill, px, AnyElement, App, BoxShadow, Bounds, Corners, Element, ElementId, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, Pixels, Window,
};

/// GTK's blur radius behind a frosted surface.
const BLUR: f32 = 28.0;

/// GTK's tint alphas: menus show the frost through a lighter one; dialogs,
/// tooltips and viewer controls stay nearly solid.
pub(crate) fn menu_alpha(dark: bool) -> f32 {
    if dark { 0.8 } else { 0.74 }
}

pub(crate) fn panel_alpha(dark: bool) -> f32 {
    if dark { 0.93 } else { 0.92 }
}

/// The bars around the page on Windows, over the system's acrylic: enough
/// tint that labels keep their contrast on any wallpaper. Elsewhere the
/// compositor decides, as with GTK.
pub(crate) fn chrome(surface: Hsla, dark: bool) -> Hsla {
    if cfg!(windows) { Hsla { a: surface.a * if dark { 0.84 } else { 0.8 }, ..surface } } else { surface }
}

#[test]
fn only_windows_bars_let_the_backdrop_through() {
    assert_eq!(chrome(gpui::white(), false).a < 1.0, cfg!(windows));
    assert!(chrome(gpui::white(), true).a >= 0.8);
}

/// Keep Windows' acrylic light or dark with the theme shown, which need not
/// be the system's.
#[cfg(windows)]
pub(crate) fn follow_scheme(dark: bool, window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(window: isize, attribute: u32, value: *const std::ffi::c_void, size: u32) -> i32;
    }
    const USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let on = i32::from(dark);
    if let Ok(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        // SAFETY: the window's own handle, and one BOOL read before returning.
        unsafe { DwmSetWindowAttribute(handle.hwnd.get(), USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
    }
}

/// `child` on a frosted surface at its own bounds. The child paints no
/// background or shadow of its own: the shadow has to go under the blur.
pub(crate) struct Frosted {
    child: AnyElement,
    radius: f32,
    tint: Hsla,
    alpha: f32,
    shadows: Vec<BoxShadow>,
    opacity: f32,
}

/// `alpha` is the tint's opacity over the blur; without one it is `tint`.
pub(crate) fn frosted(child: impl IntoElement, radius: f32, tint: Hsla, alpha: f32) -> Frosted {
    Frosted { child: child.into_any_element(), radius, tint, alpha, shadows: Vec::new(), opacity: 1.0 }
}

impl Frosted {
    pub(crate) fn shadow(mut self, shadows: Vec<BoxShadow>) -> Self {
        self.shadows = shadows;
        self
    }

    /// Fades the surface with a child that fades.
    pub(crate) fn fade(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl Element for Frosted {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        if self.opacity > 0.0 {
            let corners = Corners::all(px(self.radius)).clamp_radii_for_quad_size(bounds.size);
            let shadows: Vec<BoxShadow> = self.shadows.iter().map(|shadow| BoxShadow { color: shadow.color.opacity(self.opacity), ..shadow.clone() }).collect();
            window.paint_drop_shadows(bounds, corners, &shadows);
            let mut tint = self.tint;
            if gpui::backdrop_blur_supported() {
                window.paint_backdrop_blur(bounds, corners, px(BLUR), self.opacity);
                tint.a = tint.a.min(1.0) * self.alpha;
            }
            tint.a *= self.opacity;
            window.paint_quad(fill(bounds, tint).corner_radii(corners));
        }
        self.child.paint(window, cx);
    }
}
