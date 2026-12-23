//! A theme's background pattern behind the page, as GTK draws it
//! (`appearance.rs`: `pattern_layers`, `paw_tile`, after the web edition's
//! `customTheme.ts`): `dots`, `grid`, `diagonal` (at the theme's `angle`,
//! 45° when unset), `gradient` (towards `angle`) and `paws`. Always the
//! app's own geometry, never theme-supplied SVG.
//!
//! GTK paints CSS backgrounds; here dots, grid lines and stripes are quads
//! and hairline paths, the gradient is GPUI's linear gradient, and paws are
//! rendered once into a tile of several prints (at the display's scale) and
//! repeated, so a screen of paws costs a few dozen images, not thousands of
//! paths.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{point, px, size, Bounds, ContentMask, Hsla, Pixels, RenderImage, Window};

use crate::palette::Pattern;

/// Paint `pattern` over `bounds`, offset by `scroll`. The page passes 0: a
/// background stays put while the note scrolls and zooms over it.
pub fn paint(pattern: &Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    window.with_content_mask(Some(ContentMask { bounds }), |window| match pattern.kind.as_str() {
        "dots" => dots(pattern, bounds, scroll, window),
        "grid" => grid(pattern, bounds, scroll, window),
        "diagonal" => stripes(pattern, bounds, scroll, window),
        "gradient" => {
            let clear = Hsla { a: 0.0, ..pattern.color };
            let fill = gpui::linear_gradient(pattern.angle, gpui::linear_color_stop(clear, 0.0), gpui::linear_color_stop(pattern.color, 1.0));
            window.paint_quad(gpui::fill(bounds, fill));
        }
        "paws" => paws(pattern, bounds, scroll, window),
        _ => {}
    });
}

/// The first multiple of `step`, shifted by `scroll`, at or before `start`.
fn first(start: f32, step: f32, scroll: f32) -> f32 {
    start - scroll.rem_euclid(step)
}

fn dots(pattern: &Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    let step = pattern.spacing;
    // GTK: a 1.3 px dot in the middle of each tile.
    let mut y = first(f32::from(bounds.top()), step, scroll) + step / 2.0;
    while y - 1.3 < f32::from(bounds.bottom()) {
        let mut x = f32::from(bounds.left()) + step / 2.0;
        while x - 1.3 < f32::from(bounds.right()) {
            window.paint_quad(gpui::fill(Bounds::new(point(px(x - 1.3), px(y - 1.3)), size(px(2.6), px(2.6))), pattern.color).corner_radii(px(1.3)));
            x += step;
        }
        y += step;
    }
}

/// GTK's two 1 px gradients: a line along the top and the left of each tile.
fn grid(pattern: &Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    let step = pattern.spacing;
    let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
    let (top, bottom) = (f32::from(bounds.top()), f32::from(bounds.bottom()));
    let mut y = first(top, step, scroll);
    while y < bottom {
        window.paint_quad(gpui::fill(Bounds::new(point(px(left), px(y)), size(px(right - left), px(1.0))), pattern.color));
        y += step;
    }
    let mut x = left;
    while x < right {
        window.paint_quad(gpui::fill(Bounds::new(point(px(x), px(top)), size(px(1.0), px(bottom - top))), pattern.color));
        x += step;
    }
}

/// The stripes of CSS's `repeating-linear-gradient(angle, …)`: 1 px lines
/// `spacing` apart, square to the gradient's direction (0° up, clockwise),
/// as start and end points within `bounds` (origin moved up by `scroll`).
pub fn stripe_lines(angle: f32, spacing: f32, bounds: (f32, f32, f32, f32), scroll: f32) -> Vec<((f32, f32), (f32, f32))> {
    let (left, top, right, bottom) = bounds;
    let radians = angle.to_radians();
    // The gradient runs along `normal`; the stripes along `along`.
    let normal = (radians.sin(), -radians.cos());
    let along = (radians.cos(), radians.sin());
    let origin = (left, top - scroll);
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];
    let project = |(x, y): (f32, f32)| (x - origin.0) * normal.0 + (y - origin.1) * normal.1;
    let low = corners.iter().map(|corner| project(*corner)).fold(f32::INFINITY, f32::min);
    let high = corners.iter().map(|corner| project(*corner)).fold(f32::NEG_INFINITY, f32::max);
    let reach = (right - left).hypot(bottom - top);
    let mut lines = Vec::new();
    let mut k = (low / spacing).floor();
    while k * spacing <= high && lines.len() < 4096 {
        let distance = k * spacing;
        let centre = (origin.0 + normal.0 * distance, origin.1 + normal.1 * distance);
        let start = (centre.0 - along.0 * reach * 2.0, centre.1 - along.1 * reach * 2.0);
        let end = (centre.0 + along.0 * reach * 2.0, centre.1 + along.1 * reach * 2.0);
        lines.push((start, end));
        k += 1.0;
    }
    lines
}

fn stripes(pattern: &Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    let angle = if pattern.angle == 0.0 { 45.0 } else { pattern.angle };
    let edges = (f32::from(bounds.left()), f32::from(bounds.top()), f32::from(bounds.right()), f32::from(bounds.bottom()));
    for ((x0, y0), (x1, y1)) in stripe_lines(angle, pattern.spacing, edges, scroll) {
        let mut builder = gpui::PathBuilder::stroke(px(1.0));
        builder.move_to(point(px(x0), px(y0)));
        builder.line_to(point(px(x1), px(y1)));
        if let Ok(path) = builder.build() {
            window.paint_path(path, pattern.color);
        }
    }
}

/// The web edition's paw print (GTK's `paw_tile`), centred in a
/// `spacing`-square tile, rotated by `angle` and `size` px across.
fn paw_svg(spacing: f32, size: f32, angle: f32, prints: u32) -> String {
    let half = spacing / 2.0;
    let scale = size / 32.0;
    let side = spacing * prints as f32;
    let mut body = String::new();
    for row in 0..prints {
        for column in 0..prints {
            let (x, y) = (column as f32 * spacing + half, row as f32 * spacing + half);
            body.push_str(&format!(
                r#"<g transform="translate({x} {y}) rotate({angle}) scale({scale}) translate(-16 -16)"><ellipse cx="6" cy="12" rx="3.6" ry="5" transform="rotate(-28 6 12)"/><ellipse cx="13" cy="6.5" rx="3.5" ry="4.8" transform="rotate(-9 13 6.5)"/><ellipse cx="21" cy="7" rx="3.5" ry="4.8" transform="rotate(12 21 7)"/><ellipse cx="27" cy="13" rx="3.5" ry="4.8" transform="rotate(30 27 13)"/><path d="M7.5 24c0-4 5-11 9-11s9 7 9 11c0 6-6 3-9 3s-9 3-9-3Z"/></g>"#
            ));
        }
    }
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}"><g fill="#000">{body}</g></svg>"##)
}

/// How many prints a side of the repeated tile holds: about 256 px.
fn prints_per_side(spacing: f32) -> u32 {
    ((256.0 / spacing).floor() as u32).clamp(1, 16)
}

type PawKey = ([u32; 4], u32, u32, u32, u32);

thread_local! {
    /// The last paw tile drawn (one theme shows at a time).
    static PAWS: RefCell<Option<(PawKey, Option<Arc<RenderImage>>)>> = const { RefCell::new(None) };
}

fn paw_tile(pattern: &Pattern, scale: f32) -> Option<Arc<RenderImage>> {
    let ink = crate::palette::Palette::bytes(pattern.color);
    let alpha = pattern.color.a.clamp(0.0, 1.0);
    let key: PawKey = (
        [u32::from(ink[0]), u32::from(ink[1]), u32::from(ink[2]), alpha.to_bits()],
        pattern.spacing.to_bits(),
        pattern.size.to_bits(),
        pattern.angle.to_bits(),
        scale.to_bits(),
    );
    PAWS.with(|slot| {
        if let Some((known, tile)) = slot.borrow().as_ref() {
            if *known == key {
                return tile.clone();
            }
        }
        let prints = prints_per_side(pattern.spacing);
        let svg = paw_svg(pattern.spacing, pattern.size, pattern.angle, prints);
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok();
        let side = ((pattern.spacing * prints as f32 * scale).round() as u32).clamp(1, 1024);
        let tile = tree.and_then(|tree| {
            let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
            let factor = side as f32 / tree.size().width().max(1.0);
            resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(factor, factor), &mut pixmap.as_mut());
            let mut rgba = image::RgbaImage::new(side, side);
            for (pixel, source) in rgba.pixels_mut().zip(pixmap.pixels()) {
                let a = (f32::from(source.alpha()) * alpha).round() as u8;
                *pixel = image::Rgba([ink[0], ink[1], ink[2], a]);
            }
            Some(crate::pictures::frame(rgba))
        });
        *slot.borrow_mut() = Some((key, tile.clone()));
        tile
    })
}

fn paws(pattern: &Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    let Some(tile) = paw_tile(pattern, window.scale_factor().max(1.0)) else { return };
    let side = pattern.spacing * prints_per_side(pattern.spacing) as f32;
    let mut y = first(f32::from(bounds.top()), side, scroll);
    while y < f32::from(bounds.bottom()) {
        let mut x = f32::from(bounds.left());
        while x < f32::from(bounds.right()) {
            let at = Bounds::new(point(px(x), px(y)), size(px(side), px(side)));
            let _ = window.paint_image(at, at, Default::default(), tile.clone(), 0, false);
            x += side;
        }
        y += side;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stripes_follow_the_css_angle() {
        // 90°: the gradient runs right, so the stripes stand upright.
        let lines = stripe_lines(90.0, 10.0, (0.0, 0.0, 100.0, 50.0), 0.0);
        assert!((11..=12).contains(&lines.len()), "{}", lines.len());
        for ((x0, _), (x1, _)) in &lines {
            assert!((x0 - x1).abs() < 0.01);
        }
        // 0°: it runs up; the stripes lie flat and move with the page.
        let flat = stripe_lines(0.0, 10.0, (0.0, 0.0, 100.0, 50.0), 3.0);
        for ((_, y0), (_, y1)) in &flat {
            assert!((y0 - y1).abs() < 0.01);
            assert!(((y0 + 3.0).rem_euclid(10.0)).min(10.0 - (y0 + 3.0).rem_euclid(10.0)) < 0.01);
        }
        // 135° (Fuchsia): lines rise to the right, "/".
        let ((x0, y0), (x1, y1)) = stripe_lines(135.0, 18.0, (0.0, 0.0, 100.0, 100.0), 0.0)[0];
        assert!((x1 - x0) * (y1 - y0) < 0.0);
        // 45°: they fall to the right, "\".
        let ((x0, y0), (x1, y1)) = stripe_lines(45.0, 18.0, (0.0, 0.0, 100.0, 100.0), 0.0)[0];
        assert!((x1 - x0) * (y1 - y0) > 0.0);
    }

    #[test]
    fn paw_tiles_hold_whole_prints_and_parse() {
        assert_eq!(prints_per_side(24.0), 10);
        assert_eq!(prints_per_side(192.0), 1);
        let svg = paw_svg(24.0, 19.2, 30.0, 2);
        assert_eq!(svg.matches("<path").count(), 4);
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        assert_eq!(tree.size().width(), 48.0);
    }

    #[test]
    fn first_line_starts_at_or_before_the_edge() {
        assert_eq!(first(100.0, 24.0, 0.0), 100.0);
        assert_eq!(first(100.0, 24.0, 30.0), 94.0);
        assert!(first(100.0, 24.0, -5.0) <= 100.0);
    }
}
