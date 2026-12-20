use gpui::{canvas, div, point, px, size, AnyElement, Bounds, Hsla, IntoElement, ParentElement, Styled};

const SIZE: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Geometry {
    outer: (f32, f32, f32, f32),
    radius: f32,
    inner: (f32, f32, f32, f32),
    divider: (f32, f32),
}

fn geometry(scale: f32) -> Geometry {
    let scale = scale.max(1.0);
    let snap = |value: f32| (value * scale).round() / scale;
    let (left, top, right, bottom) = (snap(2.0), snap(3.0), snap(20.0), snap(19.0));
    let stroke = 2.15_f32.max(1.0 / scale);
    Geometry {
        outer: (left, top, right - left, bottom - top),
        radius: snap(3.5),
        inner: (left + stroke, top + stroke, right - left - 2.0 * stroke, bottom - top - 2.0 * stroke),
        divider: (snap(7.5), stroke),
    }
}

fn pane_fill(g: &Geometry, shown: f32, rtl: bool) -> (f32, f32) {
    let shown = shown.clamp(0.0, 1.0);
    let (hole_x, _, hole_w, _) = g.inner;
    let width = (g.divider.0 - hole_x).max(0.0) * shown;
    if rtl {
        (hole_x + hole_w - width, width)
    } else {
        (hole_x, width)
    }
}

pub fn element(shown: f32, color: Hsla) -> AnyElement {
    let shown = shown.clamp(0.0, 1.0);
    let rtl = crate::i18n::rtl();
    let frame = canvas(
        |_, _, _| (),
        move |bounds: Bounds<_>, (), window, _| {
            let g = geometry(window.scale_factor());
            let (ox, oy, ow, oh) = g.outer;
            let (ix, iy, iw, ih) = g.inner;
            let (dx, dw) = g.divider;
            let divider_x = if rtl { SIZE - dx - dw } else { dx };
            let at = |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(bounds.origin.x + px(x), bounds.origin.y + px(y)), size(px(w), px(h)));
            let stroke = (g.divider.1).max(1.0);
            window.paint_quad(gpui::fill(at(ox, oy, ow, oh), gpui::transparent_black()).corner_radii(px(g.radius)).border_widths(px(stroke)).border_color(color));
            window.paint_quad(gpui::fill(at(divider_x, iy, dw, ih), color));
            if shown > 0.001 {
                let (px0, pw) = pane_fill(&g, shown, rtl);
                let fill_w = (pw + 0.5).min(iw);
                let fill_x = if rtl { ix + iw - fill_w } else { px0 };
                let inner_r = (g.radius - stroke).max(0.0);
                let corners = if rtl {
                    gpui::Corners { top_right: px(inner_r), bottom_right: px(inner_r), ..Default::default() }
                } else {
                    gpui::Corners { top_left: px(inner_r), bottom_left: px(inner_r), ..Default::default() }
                };
                window.paint_quad(gpui::fill(at(fill_x, iy, fill_w, ih), color).corner_radii(corners));
            }
        },
    )
    .size(px(SIZE));
    div().size(px(SIZE)).flex().items_center().justify_center().child(frame).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_icon_sits_on_whole_device_pixels() {
        for scale in [1.0, 2.0] {
            let g = geometry(scale);
            for value in [g.outer.0, g.outer.1, g.outer.2, g.outer.3, g.divider.0] {
                assert_eq!((value * scale).fract(), 0.0, "{value} at {scale}x");
            }
        }
    }

    #[test]
    fn pane_fill_expands_from_leading_edge() {
        let g = geometry(1.0);
        let (x0, w0) = pane_fill(&g, 0.0, false);
        let (x1, w1) = pane_fill(&g, 1.0, false);
        assert_eq!(w0, 0.0);
        assert!(w1 > 3.0);
        assert_eq!(x0, x1);
        let (rx1, rw1) = pane_fill(&g, 1.0, true);
        assert!((rw1 - w1).abs() < 1e-5);
        assert!(rx1 > x1);
    }
}
