//! Pictures for GPUI: the shared render cache's PNGs (formulas, figures)
//! and picture files decoded into `RenderImage`s once and kept while they
//! are in use, plus small tinted SVG icons drawn with resvg.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gpui::RenderImage;
use resvg::{tiny_skia, usvg};

use crate::render_cache::Png;

thread_local! {
    static DECODED: RefCell<HashMap<usize, (Weak<Png>, Arc<RenderImage>)>> = RefCell::new(HashMap::new());
    static FILES: RefCell<HashMap<usize, (Weak<Vec<u8>>, Option<Arc<RenderImage>>)>> = RefCell::new(HashMap::new());
    static ICONS: RefCell<HashMap<(usize, [u8; 3], u32), Option<Arc<RenderImage>>>> = RefCell::new(HashMap::new());
}

fn frame(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)]))
}

/// Decode bytes (PNG, JPEG, GIF, WebP, BMP) into an image GPUI can draw.
pub fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory(bytes).ok()?;
    Some(frame(image.into_rgba8()))
}

/// A render-cache PNG as a GPUI image (decoded once while it lives).
pub fn png(png: &Arc<Png>) -> Option<Arc<RenderImage>> {
    let key = Arc::as_ptr(png) as usize;
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((weak, image)) = cache.get(&key) {
            if weak.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, png)) {
                return Some(image.clone());
            }
        }
        let image = decode(&png.png)?;
        if cache.len() > 4096 {
            cache.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
        cache.insert(key, (Arc::downgrade(png), image.clone()));
        Some(image)
    })
}

/// A picture file's bytes as a GPUI image (decoded once while they live).
/// SVG files are rasterised at their own size.
pub fn file(bytes: &Arc<Vec<u8>>) -> Option<Arc<RenderImage>> {
    let key = Arc::as_ptr(bytes) as usize;
    FILES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((weak, image)) = cache.get(&key) {
            if weak.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, bytes)) {
                return image.clone();
            }
        }
        let image = decode(bytes).or_else(|| {
            let text = std::str::from_utf8(bytes).ok()?;
            let (w, h) = crate::render_cache::natural_size(text)?;
            let png = crate::render_cache::svg_png(text, (w, h), 2.0)?;
            decode(&png.png)
        });
        if cache.len() > 512 {
            cache.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
        cache.insert(key, (Arc::downgrade(bytes), image.clone()));
        image
    })
}

/// The pixel size of a decoded image.
pub fn pixel_size(image: &RenderImage) -> (f32, f32) {
    let size = image.size(0);
    (size.width.0 as f32, size.height.0 as f32)
}

/// A one-colour icon (`svg`, a static string) drawn `size` device pixels
/// square in `ink`.
pub fn icon(svg: &'static str, ink: [u8; 3], size: u32) -> Option<Arc<RenderImage>> {
    let key = (svg.as_ptr() as usize, ink, size);
    ICONS.with(|cache| {
        if let Some(found) = cache.borrow().get(&key) {
            return found.clone();
        }
        let made = draw_icon(svg, ink, size);
        cache.borrow_mut().insert(key, made.clone());
        made
    })
}

fn draw_icon(svg: &str, ink: [u8; 3], size: u32) -> Option<Arc<RenderImage>> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let size = size.clamp(4, 512);
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut rgba = image::RgbaImage::new(size, size);
    for (pixel, source) in rgba.pixels_mut().zip(pixmap.pixels()) {
        *pixel = image::Rgba([ink[0], ink[1], ink[2], source.alpha()]);
    }
    Some(frame(rgba))
}
