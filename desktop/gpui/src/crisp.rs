//! Sharp redraws of vector pictures at the size they are shown, as GTK
//! re-rasters its diagrams once a zoom settles. The old raster stretches in
//! the meantime. A picture too large to draw whole is drawn only where it is
//! visible, with a margin to pan in, so memory stays bounded at any zoom.

use std::sync::Arc;

use gpui::{point, px, size, Bounds, ContentMask, Corners, Pixels, RenderImage, Window};
use resvg::tiny_skia;

/// The most pixels one redraw holds (64 MB of RGBA).
pub const MAX_PIXELS: f64 = 16.0 * 1024.0 * 1024.0;
/// The longest edge every GPU here takes as one texture.
const MAX_EDGE: f64 = 8192.0;
/// Drawn beyond each side of what is visible, as a share of it.
const MARGIN: f64 = 0.2;

/// What to draw: the whole picture's size in device pixels, and the part of
/// it (in those pixels) that is rasterised.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Raster {
    pub full: (u32, u32),
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Raster {
    /// The drawn part as fractions of the picture: left, top, right, bottom.
    pub fn region(&self) -> [f64; 4] {
        let (w, h) = (f64::from(self.full.0), f64::from(self.full.1));
        [f64::from(self.x) / w, f64::from(self.y) / h, f64::from(self.x + self.width) / w, f64::from(self.y + self.height) / h]
    }

    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Whether this drawing still serves the picture shown `full` pixels
    /// large with `visible` of it in view: the same density, and nothing in
    /// view outside what was drawn.
    pub fn covers(&self, full: (f64, f64), visible: [f64; 4]) -> bool {
        let Some(next) = plan(full, visible) else { return true };
        let close = |a: u32, b: u32| (f64::from(a) - f64::from(b)).abs() <= (f64::from(b) * 0.02).max(1.0);
        let have = self.region();
        close(self.full.0, next.full.0)
            && close(self.full.1, next.full.1)
            && have[0] <= visible[0] + 1e-6
            && have[1] <= visible[1] + 1e-6
            && have[2] >= visible[2] - 1e-6
            && have[3] >= visible[3] - 1e-6
    }
}

/// The drawing for a picture `full` device pixels large of which the
/// fractions `visible` (left, top, right, bottom) are in view; `None` when
/// none of it is.
pub fn plan(full: (f64, f64), visible: [f64; 4]) -> Option<Raster> {
    let [left, top, right, bottom] = visible;
    if !(right > left && bottom > top && full.0 >= 1.0 && full.1 >= 1.0) {
        return None;
    }
    let (w, h) = full;
    if w <= MAX_EDGE && h <= MAX_EDGE && w * h <= MAX_PIXELS {
        let full = (w.round() as u32, h.round() as u32);
        return Some(Raster { full, x: 0, y: 0, width: full.0, height: full.1 });
    }
    let (mx, my) = ((right - left) * MARGIN, (bottom - top) * MARGIN);
    let (left, right) = ((left - mx).max(0.0), (right + mx).min(1.0));
    let (top, bottom) = ((top - my).max(0.0), (bottom + my).min(1.0));
    let (rw, rh) = ((right - left) * w, (bottom - top) * h);
    // Still too large in view (a huge screen): thinner, not cut off.
    let factor = 1.0_f64.min(MAX_EDGE / rw).min(MAX_EDGE / rh).min((MAX_PIXELS / (rw * rh)).sqrt());
    let full = ((w * factor).round().max(1.0), (h * factor).round().max(1.0));
    let span = |from: f64, to: f64, of: f64| {
        let start = (from * of).floor().clamp(0.0, of - 1.0);
        let end = (to * of).ceil().clamp(start + 1.0, of);
        (start as u32, (end - start).min(MAX_EDGE) as u32)
    };
    let (x, width) = span(left, right, full.0);
    let (y, height) = span(top, bottom, full.1);
    Some(Raster { full: (full.0 as u32, full.1 as u32), x, y, width, height })
}

/// A finished redraw.
#[derive(Clone)]
pub struct Sharp {
    pub raster: Raster,
    pub image: Arc<RenderImage>,
}

/// tiny-skia's premultiplied RGBA as the straight alpha GPUI images take.
fn unpremultiply(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

fn pixels(svg: &str, raster: Raster) -> Option<image::RgbaImage> {
    if svg.len() > 1_000_000 {
        return None;
    }
    let tree = crate::render_cache::parse(svg)?;
    let mut bitmap = tiny_skia::Pixmap::new(raster.width, raster.height)?;
    let sx = raster.full.0 as f32 / tree.size().width();
    let sy = raster.full.1 as f32 / tree.size().height();
    let transform = tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, -(raster.x as f32), -(raster.y as f32));
    resvg::render(&tree, transform, &mut bitmap.as_mut());
    let mut data = bitmap.take();
    unpremultiply(&mut data);
    image::RgbaImage::from_raw(raster.width, raster.height, data)
}

/// Draw `raster` of an SVG, through its appearance pass. Slow: call it off
/// the UI thread.
pub fn render(svg: &str, raster: Raster, look: Option<crate::media::Look>) -> Option<Arc<RenderImage>> {
    let mut rgba = pixels(svg, raster)?;
    if let Some(look) = look.filter(crate::media::Look::touches) {
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        crate::media::apply(&look, &mut rgba, w, h);
    }
    Some(crate::pictures::frame(rgba))
}

/// The parts of the unit square outside `inner`.
fn outside(inner: [f64; 4]) -> Vec<[f64; 4]> {
    let [left, top, right, bottom] = inner;
    [[0.0, 0.0, 1.0, top], [0.0, bottom, 1.0, 1.0], [0.0, top, left, bottom], [right, top, 1.0, bottom]]
        .into_iter()
        .filter(|[l, t, r, b]| r > l && b > t)
        .collect()
}

fn part(bounds: Bounds<Pixels>, [left, top, right, bottom]: [f64; 4]) -> Bounds<Pixels> {
    let (w, h) = (bounds.size.width, bounds.size.height);
    Bounds::new(
        point(bounds.origin.x + w * left as f32, bounds.origin.y + h * top as f32),
        size(w * (right - left) as f32, h * (bottom - top) as f32),
    )
}

/// Paint `sharp` into the picture's `bounds`, and `base` (the older, softer
/// raster) only around it, so see-through drawings are not painted twice.
pub fn paint(bounds: Bounds<Pixels>, sharp: &Sharp, radius: Pixels, window: &mut Window, mut base: impl FnMut(&mut Window)) {
    let region = sharp.raster.region();
    let around = outside(region);
    let corners = if around.is_empty() { Corners::all(radius) } else { Corners::all(px(0.0)) };
    for strip in around {
        window.with_content_mask(Some(ContentMask { bounds: part(bounds, strip) }), |window| base(window));
    }
    let placed = part(bounds, region);
    let _ = window.paint_image(placed, placed, corners, sharp.image.clone(), 0, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

    #[test]
    fn a_picture_within_the_cap_is_drawn_whole_at_screen_density() {
        let raster = plan((2160.0, 1500.0), ALL).unwrap();
        assert_eq!(raster, Raster { full: (2160, 1500), x: 0, y: 0, width: 2160, height: 1500 });
        assert_eq!(plan((100.0, 100.0), [0.5, 0.0, 0.5, 1.0]), None);
    }

    #[test]
    fn a_huge_picture_draws_only_what_is_visible_at_full_density() {
        let visible = [0.4, 0.4, 0.5, 0.5];
        let raster = plan((20000.0, 16000.0), visible).unwrap();
        assert_eq!(raster.full, (20000, 16000));
        assert!(raster.pixels() as f64 <= MAX_PIXELS * 1.01);
        assert!(raster.width <= 8192 && raster.height <= 8192);
        let region = raster.region();
        assert!(region[0] < 0.4 && region[1] < 0.4 && region[2] > 0.5 && region[3] > 0.5);
    }

    #[test]
    fn everything_visible_and_too_large_is_drawn_thinner() {
        for full in [(40000.0, 30000.0), (100.0, 90000.0), (90000.0, 100.0)] {
            let raster = plan(full, ALL).unwrap();
            assert!(raster.pixels() as f64 <= MAX_PIXELS * 1.01, "{raster:?}");
            assert!(raster.width <= 8192 && raster.height <= 8192);
            assert_eq!(raster.region(), ALL);
        }
    }

    #[test]
    fn a_drawing_goes_stale_on_zoom_or_on_panning_past_its_margin() {
        let full = (20000.0, 16000.0);
        let raster = plan(full, [0.4, 0.4, 0.5, 0.5]).unwrap();
        assert!(raster.covers(full, [0.41, 0.4, 0.51, 0.5]), "a small pan stays inside");
        assert!(!raster.covers(full, [0.6, 0.4, 0.7, 0.5]));
        assert!(!raster.covers((30000.0, 24000.0), [0.4, 0.4, 0.5, 0.5]));
        assert!(raster.covers(full, [0.5, 0.5, 0.5, 0.5]), "nothing in view needs nothing");
    }

    #[test]
    fn the_older_raster_shows_only_around_the_redraw() {
        assert!(outside(ALL).is_empty());
        let strips = outside([0.25, 0.25, 0.75, 0.75]);
        assert_eq!(strips.len(), 4);
        let area: f64 = strips.iter().map(|[l, t, r, b]| (r - l) * (b - t)).sum();
        assert!((area - 0.75).abs() < 1e-9);
    }

    #[test]
    fn a_region_is_the_same_pixels_as_that_part_of_the_whole() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect x="5" width="5" height="10" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let image = pixels(svg, Raster { full: (100, 100), x: 40, y: 0, width: 20, height: 10 }).unwrap();
        assert_eq!(image.get_pixel(5, 5).0[3], 0);
        let inked = image.get_pixel(15, 5).0;
        assert!(inked[0] >= 253 && inked[1] == 0 && (127..=129).contains(&inked[3]), "{inked:?}");
    }
}
