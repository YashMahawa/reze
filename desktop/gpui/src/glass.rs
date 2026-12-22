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

impl IntoElement for Frosted {
    type Element = Self;

    fn into_element(self) -> Self {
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
