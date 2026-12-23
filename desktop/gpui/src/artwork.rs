//! Theme artwork: embedded in the theme, or a file of an imported one. Each
//! picture is decoded once, no larger than the screen shows it, and shared
//! by every area, tab and window while a palette holds it. Nothing animates,
//! so it costs nothing while the window is idle.
use base64::Engine;
use gpui::{
    canvas, point, prelude::*, px, size, Bounds, ContentMask, Hsla, Pixels, RenderImage, Window,
};
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Artwork {
    pub reader: Option<Layer>,
    pub sidebar: Option<Layer>,
    pub toolbar: Option<Layer>,
}

#[derive(Clone)]
pub struct Layer {
    image: Arc<Picture>,
    contain: bool,
    /// The width of one repeat, for `fit: "tile"`.
    tile: Option<f32>,
    opacity: f32,
    anchor: (f32, f32),
}

struct Picture {
    frame: Arc<RenderImage>,
    width: f32,
    height: f32,
    /// The width the file itself asks for.
    natural: f32,
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Artwork")
            .field(&self.anchor)
            .field(&self.opacity)
            .finish()
    }
}

impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
            && self.anchor == other.anchor
            && self.opacity == other.opacity
            && self.contain == other.contain
            && self.tile == other.tile
    }
}

/// The screen's longest side in device pixels.
static SCREEN: AtomicU32 = AtomicU32::new(2560);

pub fn set_screen(longest: f32) {
    if longest.is_finite() && longest > 0.0 {
        SCREEN.store((longest.round() as u32).clamp(1024, 3840), Ordering::Relaxed);
    }
}

/// Decoded pictures still in use, by what they were made from.
static DECODED: Mutex<Vec<(u64, u32, Weak<Picture>)>> = Mutex::new(Vec::new());

/// The bytes of a `data:` picture or of an imported theme's file.
fn source(value: &str) -> Option<(Vec<u8>, bool)> {
    if let Some(path) = value.strip_prefix("file:") {
        let mut bytes = Vec::new();
        std::fs::File::open(path).ok()?.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > 8 * 1024 * 1024 {
            return None;
        }
        return Some((bytes, path.ends_with(".svg")));
    }
    let (header, data) = value.split_once(',')?;
    if !header.starts_with("data:image/") || !header.ends_with(";base64") || data.len() > 700_000 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    Some((bytes, header == "data:image/svg+xml;base64"))
}

/// A static SVG drawn `target` px on its longest side. It can load nothing:
/// no file, no link, no font.
fn vector(bytes: &[u8], target: u32) -> Option<(image::RgbaImage, f32)> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options::default();
    options.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(|_, _| None),
    };
    let tree = usvg::Tree::from_data(bytes, &options).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = target as f32 / width.max(height);
    let (w, h) = ((width * scale).round().max(1.0) as u32, (height * scale).round().max(1.0) as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(w as f32 / width, h as f32 / height), &mut pixmap.as_mut());
    let mut rgba = image::RgbaImage::new(w, h);
    for (pixel, from) in rgba.pixels_mut().zip(pixmap.pixels()) {
        let color = from.demultiply();
        *pixel = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Some((rgba, width))
}

/// A picture no larger than `target` px on its longest side, and its own
/// width.
fn raster(bytes: Vec<u8>, target: u32) -> Option<(image::RgbaImage, f32)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let natural = image.width() as f32;
    let image = if image.width().max(image.height()) > target { image.thumbnail(target, target) } else { image };
    Some((image.into_rgba8(), natural))
}

/// `tile` asks for one repeat: at twice its logical width, not the screen's.
fn decode(value: &str, tile: Option<Option<f32>>) -> Option<Arc<Picture>> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    tile.map(|width| width.map(f32::to_bits)).hash(&mut hasher);
    let key = hasher.finish();
    let screen = SCREEN.load(Ordering::Relaxed);
    let mut decoded = DECODED.lock().unwrap_or_else(|poison| poison.into_inner());
    decoded.retain(|(_, _, picture)| picture.strong_count() > 0);
    if let Some(found) = decoded.iter().find(|(k, s, _)| *k == key && *s == screen).and_then(|(_, _, picture)| picture.upgrade()) {
        return Some(found);
    }
    let (bytes, svg) = source(value)?;
    let target = match tile {
        Some(Some(width)) => (width * 2.0) as u32,
        Some(None) => 1024,
        None => screen,
    };
    let (image, natural) = if svg { vector(&bytes, target)? } else { raster(bytes, target)? };
    let picture = Arc::new(Picture {
        width: image.width() as f32,
        height: image.height() as f32,
        natural,
        frame: crate::pictures::frame(image),
    });
    decoded.push((key, screen, Arc::downgrade(&picture)));
    Some(picture)
}

impl Artwork {
    pub fn resolve(value: &Value, scheme: &str) -> Self {
        let theme = crate::theme::theme(value);
        let areas = &crate::theme::variant(value, scheme)["artwork"];
        let layer = |area: &str| {
            let art = &areas[area];
            // The bars and the sidebar hold controls: fainter art there.
            let most = if area == "reader" { 0.25 } else { 0.12 };
            let opacity = art["opacity"].as_f64().unwrap_or(0.06).clamp(0.0, most) as f32;
            if opacity == 0.0 {
                return None;
            }
            let id = art["image"].as_str()?;
            let data = match id.strip_prefix("asset:") {
                Some(key) => theme["assets"][key].as_str()?,
                None => id,
            };
            let tiled = art["fit"] == "tile";
            let asked = art["tileSize"].as_f64().map(|size| size.clamp(48.0, 512.0) as f32);
            let image = decode(data, tiled.then_some(asked))?;
            let tile = tiled.then(|| asked.unwrap_or(image.natural.clamp(48.0, 512.0)));
            let pos = art["position"].as_str().unwrap_or("center");
            let anchor = (
                if pos.ends_with("left") {
                    0.0
                } else if pos.ends_with("right") {
                    1.0
                } else {
                    0.5
                },
                if pos.starts_with("top") {
                    0.0
                } else if pos.starts_with("bottom") {
                    1.0
                } else {
                    0.5
                },
            );
            Some(Layer {
                image,
                anchor,
                opacity,
                contain: art["fit"] == "contain",
                tile,
            })
        };
        Self {
            reader: layer("reader"),
            sidebar: layer("sidebar"),
            toolbar: layer("toolbar"),
        }
    }
}

impl Artwork {
    /// The bitmaps these areas paint.
    pub fn frames(&self) -> Vec<Arc<RenderImage>> {
        [&self.reader, &self.sidebar, &self.toolbar].into_iter().flatten().map(|layer| layer.image.frame.clone()).collect()
    }
}

impl Layer {
    fn placement(&self, area: Bounds<Pixels>) -> Bounds<Pixels> {
        let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
        let (x, y) = (width / self.image.width, height / self.image.height);
        let scale = if self.contain { x.min(y) } else { x.max(y) };
        let (w, h) = (self.image.width * scale, self.image.height * scale);
        Bounds::new(
            point(
                area.left() + px((width - w) * self.anchor.0),
                area.top() + px((height - h) * self.anchor.1),
            ),
            size(px(w), px(h)),
        )
    }

    pub fn paint(&self, area: Bounds<Pixels>, surface: Hsla, window: &mut Window) {
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            let mut draw = |at: Bounds<Pixels>| {
                let _ = window.paint_image(at, at, Default::default(), self.image.frame.clone(), 0, false);
            };
            match self.tile {
                Some(width) => {
                    // A sliver of a picture would repeat thousands of times.
                    let height = (width * self.image.height / self.image.width).max(16.0);
                    let mut y = 0.0;
                    while y < f32::from(area.size.height) {
                        let mut x = 0.0;
                        while x < f32::from(area.size.width) {
                            draw(Bounds::new(point(area.left() + px(x), area.top() + px(y)), size(px(width), px(height))));
                            x += width;
                        }
                        y += height;
                    }
                }
                None => draw(self.placement(area)),
            }
            window.paint_quad(gpui::fill(
                area,
                crate::palette::Palette::alpha(surface, 1.0 - self.opacity),
            ));
        });
    }

    pub fn backdrop(&self, surface: Hsla) -> impl IntoElement + use<> {
        let layer = self.clone();
        canvas(
            |_, _, _| (),
            move |area, _, window, _| layer.paint(area, surface, window),
        )
        .absolute()
        .inset_0()
    }
}

#[test]
fn cats_share_one_bitmap_and_stay_in_bounds() {
    let theme: Value = serde_json::from_str(include_str!(
        "../../../public/themes/lazy-sunday-cats.supermd-theme.json"
    ))
    .unwrap();
    let value = serde_json::json!({"theme":theme});
    let art = Artwork::resolve(&value, "dark");
    let mut layer = art.reader.unwrap();
    assert!(Arc::ptr_eq(&layer.image, &art.sidebar.unwrap().image));
    assert!(Arc::ptr_eq(&layer.image, &art.toolbar.unwrap().image));
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(634.), px(74.)));
    assert!(layer.placement(bounds).size.height >= bounds.size.height);
    layer.contain = true;
    assert!(layer.placement(bounds).size.width <= bounds.size.width);
    assert!(decode("https://example.invalid/picture", None).is_none());
}

#[test]
fn files_vectors_and_tiles_decode_no_larger_than_needed() {
    let dir = std::env::temp_dir().join(format!("reze-artwork-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("paper.svg");
    std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200"><rect width="400" height="200" fill="#ff0000"/></svg>"##).unwrap();
    let png = dir.join("photo.png");
    image::RgbaImage::from_pixel(5000, 2500, image::Rgba([1, 2, 3, 255])).save(&png).unwrap();
    let file = |path: &std::path::Path| format!("file:{}", path.display());
    let value = serde_json::json!({"theme":{"assets":{"paper":file(&svg),"photo":file(&png)},"variants":{"dark":{"artwork":{
        "reader":{"image":"asset:photo"},
        "sidebar":{"image":"asset:paper","fit":"tile","tileSize":100,"opacity":0.25}}}}}});
    let art = Artwork::resolve(&value, "dark");
    let reader = art.reader.clone().unwrap();
    assert!(reader.image.width <= 3840.0 && reader.image.height <= 1920.0);
    let sidebar = art.sidebar.unwrap();
    assert_eq!((sidebar.image.width, sidebar.image.height, sidebar.tile), (200.0, 100.0, Some(100.0)));
    assert_eq!(sidebar.opacity, 0.12);
    // Another test's window may set the screen's size in between, which
    // decodes afresh.
    let shared = || Arc::ptr_eq(&Artwork::resolve(&value, "dark").reader.unwrap().image, &reader.image);
    let again = || {
        let reader = Artwork::resolve(&value, "dark").reader.unwrap();
        Arc::ptr_eq(&reader.image, &Artwork::resolve(&value, "dark").reader.unwrap().image)
    };
    assert!(shared() || (0..3).any(|_| again()));
    let _ = std::fs::remove_dir_all(dir);
}
