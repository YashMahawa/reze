//! The sidebar toggle's icon: a panel outline with a divider near its leading
//! edge. Open, the side pane is filled; on toggle that fill slides in from
//! (or out to) the leading edge, with no turn or scale. Drawn here so it
//! stays crisp at any scale and takes the button's text colour.

use gtk::{glib, prelude::*};
use std::{cell::Cell, rc::Rc};

/// Matches `-gtk-icon-size` of the other header buttons.
const SIZE: i32 = 22;
const DURATION_US: f64 = 200_000.0;
/// Material 3 emphasized decelerate.
const EASE: (f64, f64, f64, f64) = (0.05, 0.7, 0.1, 1.0);

/// Replaces `button`'s icon with the sliding panel and keeps it in step with
/// the button's state.
pub(crate) fn install(button: &gtk::ToggleButton) {
    let area = gtk::DrawingArea::builder()
        .content_width(SIZE)
        .content_height(SIZE)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    area.add_css_class("sidebar-toggle-icon");
    // Shown fraction of the side pane, 0 (closed) to 1 (open).
    let shown = Rc::new(Cell::new(if button.is_active() { 1.0 } else { 0.0 }));
    let tick = Rc::new(Cell::new(None::<gtk::TickCallbackId>));
    area.set_draw_func({
        let shown = shown.clone();
        move |area, cairo, width, height| draw(area, cairo, width, height, shown.get())
    });
    button.set_child(Some(&area));
    button.connect_toggled(move |button| {
        let target = if button.is_active() { 1.0 } else { 0.0 };
        if let Some(id) = tick.take() {
            id.remove();
        }
        let animate = area.is_mapped()
            && gtk::Settings::default().is_some_and(|settings| settings.property::<bool>("gtk-enable-animations"));
        if !animate {
            shown.set(target);
            area.queue_draw();
            return;
        }
        let from = shown.get();
        let began = Cell::new(None::<i64>);
        let id = area.add_tick_callback({
            let shown = shown.clone();
            let tick = tick.clone();
            move |area, clock| {
                let now = clock.frame_time();
                let start = *began.get().get_or_insert(now);
                began.set(Some(start));
                // A reversal mid-slide covers only the remaining distance.
                let span = DURATION_US * (target - from).abs();
                let t = if span <= 0.0 { 1.0 } else { ((now - start) as f64 / span).clamp(0.0, 1.0) };
                shown.set(from + (target - from) * ease(t));
                area.queue_draw();
                if t >= 1.0 {
                    tick.set(None);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            }
        });
        tick.set(Some(id));
    });
}

/// The icon's parts in pixels for a `size`-pixel icon at `scale` device
/// pixels per pixel, left to right (mirrored by the caller for RTL).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Geometry {
    /// Outer edge of the frame: x, y, width, height.
    outer: (f64, f64, f64, f64),
    radius: f64,
    /// The hole inside the frame.
    inner: (f64, f64, f64, f64),
    /// The divider: x and width (it spans the hole's height).
    divider: (f64, f64),
}

fn geometry(size: f64, scale: f64) -> Geometry {
    let unit = size / 22.0;
    // Whole device pixels keep the still icon sharp at 1x.
    let snap = |value: f64| (value * unit * scale).round() / scale;
    let (left, top, right, bottom) = (snap(2.0), snap(3.0), snap(20.0), snap(19.0));
    // As heavy as the Material Symbols (weight 500) beside it: about 2.15
    // of 22 units. Only the outer edges snap; a whole-pixel stroke would
    // read thinner or heavier than their soft-edged strokes at 1x.
    let stroke = (2.15 * unit).max(1.0 / scale);
    Geometry {
        outer: (left, top, right - left, bottom - top),
        radius: snap(3.5),
        inner: (left + stroke, top + stroke, right - left - 2.0 * stroke, bottom - top - 2.0 * stroke),
        divider: (snap(7.5), stroke),
    }
}

/// The filled side pane for `shown` (0 to 1): x and width, before clipping
/// to the hole. It keeps its full width and slides in from the hole's
/// leading edge until it meets the divider.
fn pane(geometry: &Geometry, shown: f64) -> (f64, f64) {
    let (hole_x, _, _, _) = geometry.inner;
    let width = geometry.divider.0 - hole_x;
    (hole_x - width * (1.0 - shown.clamp(0.0, 1.0)), width)
}

fn draw(area: &gtk::DrawingArea, cairo: &gtk::cairo::Context, width: i32, height: i32, shown: f64) {
    let size = f64::from(width.min(height));
    let geometry = geometry(size, f64::from(area.scale_factor().max(1)));
    cairo.translate(((f64::from(width) - size) / 2.0).round(), ((f64::from(height) - size) / 2.0).round());
    if area.direction() == gtk::TextDirection::Rtl {
        cairo.translate(size, 0.0);
        cairo.scale(-1.0, 1.0);
    }
    let color = area.color();
    cairo.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), color.alpha().into());
    // Frame: rounded outer edge, square hole.
    let (x, y, w, h) = geometry.outer;
    rounded_rect(cairo, x, y, w, h, geometry.radius);
    let (ix, iy, iw, ih) = geometry.inner;
    cairo.rectangle(ix, iy, iw, ih);
    cairo.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
    let _ = cairo.fill();
    cairo.set_fill_rule(gtk::cairo::FillRule::Winding);
    let (divider_x, divider_width) = geometry.divider;
    cairo.rectangle(divider_x, iy, divider_width, ih);
    let _ = cairo.fill();
    if shown > 0.0 {
        let (pane_x, pane_width) = pane(&geometry, shown);
        cairo.rectangle(ix, iy, divider_x - ix, ih);
        cairo.clip();
        cairo.rectangle(pane_x, iy, pane_width, ih);
        let _ = cairo.fill();
        cairo.reset_clip();
    }
}

fn rounded_rect(cairo: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cairo.new_sub_path();
    cairo.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cairo.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cairo.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cairo.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cairo.close_path();
}

/// CSS-style cubic Bézier easing through (0,0), `EASE`, (1,1).
fn ease(t: f64) -> f64 {
    let (x1, y1, x2, y2) = EASE;
    let curve = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if curve(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(y1, y2, (low + high) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_runs_from_zero_to_one_and_decelerates() {
        assert!(ease(0.0).abs() < 1e-6);
        assert!((ease(1.0) - 1.0).abs() < 1e-6);
        // Emphasized decelerate: most of the way there early on.
        assert!(ease(0.25) > 0.75, "{}", ease(0.25));
        let mut last = 0.0;
        for step in 1..=20 {
            let value = ease(f64::from(step) / 20.0);
            assert!(value >= last);
            last = value;
        }
    }

    #[test]
    fn still_icon_sits_on_whole_device_pixels() {
        for scale in [1.0, 2.0] {
            let g = geometry(22.0, scale);
            for value in [g.outer.0, g.outer.1, g.outer.2, g.outer.3, g.divider.0] {
                assert_eq!((value * scale).fract(), 0.0, "{value} at {scale}x");
            }
        }
        let g = geometry(22.0, 1.0);
        assert_eq!(g.outer, (2.0, 3.0, 18.0, 16.0));
        assert!((g.inner.0 - 4.15).abs() < 1e-9 && (g.inner.2 - 13.7).abs() < 1e-9);
        assert!((g.divider.1 - 2.15).abs() < 1e-9);
    }

    #[test]
    fn pane_slides_in_from_the_leading_edge() {
        let g = geometry(22.0, 1.0);
        let (hole_x, ..) = g.inner;
        // Closed: entirely outside the hole, so only the outline and divider show.
        let (x, width) = pane(&g, 0.0);
        assert!(x + width <= hole_x);
        // Open: exactly fills the hole up to the divider.
        assert_eq!(pane(&g, 1.0), (hole_x, g.divider.0 - hole_x));
        // Halfway: same width, half of it showing.
        let (x, half_width) = pane(&g, 0.5);
        assert_eq!(half_width, width);
        assert_eq!(x + width - hole_x, width / 2.0);
    }
}
