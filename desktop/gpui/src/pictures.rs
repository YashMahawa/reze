//! Pictures for GPUI: the shared render cache's PNGs (formulas, figures)
//! and picture files decoded into `RenderImage`s once and kept while they
//! are in use, plus small tinted SVG icons drawn with resvg.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gpui::RenderImage;
use resvg::{tiny_skia, usvg};

use crate::render_cache::{FormulaKey, Png};

thread_local! {
    static DECODED: RefCell<HashMap<(usize, Option<crate::media::Look>), (Weak<Png>, Weak<RenderImage>)>> = RefCell::new(HashMap::new());
    static FILES: RefCell<HashMap<(usize, crate::media::Look), (Weak<Vec<u8>>, Option<Weak<RenderImage>>)>> = RefCell::new(HashMap::new());
    static ICONS: RefCell<HashMap<(usize, [u8; 3], u32), Option<Arc<RenderImage>>>> = RefCell::new(HashMap::new());
}

pub(crate) fn frame(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)]))
}

/// Decode bytes (PNG, JPEG, GIF, WebP, BMP) into an image GPUI can draw.
pub fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    decode_with(bytes, None)
}

/// `decode`, through GTK's appearance pass when a look is given.
fn decode_with(bytes: &[u8], look: Option<&crate::media::Look>) -> Option<Arc<RenderImage>> {
    rgba(bytes, look).map(frame)
}

/// The pixels of `decode_with`, still RGBA.
pub(crate) fn rgba(bytes: &[u8], look: Option<&crate::media::Look>) -> Option<image::RgbaImage> {
    let mut rgba = image::load_from_memory(bytes).ok()?.into_rgba8();
    if let Some(look) = look {
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        crate::media::apply(look, &mut rgba, w, h);
    }
    Some(rgba)
}

/// A render-cache PNG as a GPUI image (decoded once while it lives).
pub fn png(png: &Arc<Png>) -> Option<Arc<RenderImage>> {
    png_with(png, None)
}

// Keep the previous raster on screen until the new size is ready. Only
// pages own pixels. A closed note must not leave its images pinned here.
#[derive(Default)]
struct FormulaPreview {
    // Keyed by ink and page text colour too: a theme switch must not show
    // the old colours while the new raster is drawn.
    images: HashMap<(bool, [u8; 3], Option<[u8; 3]>), HashMap<String, Weak<RenderImage>>>,
    count: usize,
}

impl FormulaPreview {
    fn remember(&mut self, key: FormulaKey, image: &Arc<RenderImage>) {
        if self.count >= 4096 {
            self.images.clear();
            self.count = 0;
        }
        let entries = self.images.entry((key.display, key.ink, key.base)).or_default();
        if entries.insert(key.tex, Arc::downgrade(image)).is_none() {
            self.count += 1;
        }
    }

    fn get(&self, key: &FormulaKey) -> Option<Arc<RenderImage>> {
        self.images.get(&(key.display, key.ink, key.base))?.get(&key.tex)?.upgrade()
    }

    /// Drop the entries whose images are gone.
    fn prune(&mut self) {
        for entries in self.images.values_mut() {
            entries.retain(|_, image| image.strong_count() > 0);
        }
        self.images.retain(|_, entries| !entries.is_empty());
        self.count = self.images.values().map(HashMap::len).sum();
    }
}

thread_local! {
    static FORMULAS: RefCell<FormulaPreview> = RefCell::default();
}

pub fn formula(key: FormulaKey, source: &Arc<Png>) -> Option<Arc<RenderImage>> {
    let image = png(source)?;
    FORMULAS.with(|cache| cache.borrow_mut().remember(key, &image));
    Some(image)
}

pub fn previous_formula(key: &FormulaKey) -> Option<Arc<RenderImage>> {
    FORMULAS.with(|cache| cache.borrow().get(key))
}

#[test]
fn formula_preview_tracks_ink_and_style_without_retaining_pixels() {
    let mut cache = FormulaPreview::default();
    let key = |text, display, size, ink| FormulaKey::new(text, display, size, 1.0, [ink; 3]);
    let image = frame(image::RgbaImage::new(1, 1));
    cache.remember(key("x", true, 18.0, 255), &image);
    let zoomed = key("x", true, 36.0, 255);
    assert!(Arc::ptr_eq(&cache.get(&zoomed).unwrap(), &image));
    assert!(cache.get(&key("x", false, 36.0, 255)).is_none());
    assert!(cache.get(&key("x", true, 36.0, 0)).is_none());
    assert!(cache.get(&key("y", true, 36.0, 255)).is_none());
    let themed = |base| FormulaKey::themed("x", true, 36.0, 1.0, [255; 3], [base; 3]);
    cache.remember(themed(230), &image);
    assert!(Arc::ptr_eq(&cache.get(&themed(230)).unwrap(), &image));
    assert!(cache.get(&themed(20)).is_none(), "a new page text colour waits for its own raster");
    drop(image);
    assert!(cache.get(&zoomed).is_none());
    cache.prune();
    assert_eq!(cache.count, 0);
    assert!(cache.images.is_empty(), "pruning forgets dead previews");
}

#[test]
fn a_picture_counts_as_shown_only_while_its_image_lives() {
    let mut rgba = image::RgbaImage::new(2, 2);
    rgba.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
    let mut encoded = std::io::Cursor::new(Vec::new());
    rgba.write_to(&mut encoded, image::ImageFormat::Png).unwrap();
    let source = Arc::new(Png { png: encoded.into_inner(), width: 2.0, height: 2.0 });
    let address = Arc::as_ptr(&source) as usize;
    let image = png(&source).expect("decodes");
    assert!(Arc::ptr_eq(&png(&source).unwrap(), &image), "decoded once while it lives");
    assert!(shown_sources().contains(&address), "in use: the idle trim keeps it");
    assert_eq!(Arc::strong_count(&source), 1, "the cache never holds the source itself");
    drop(image);
    assert!(!shown_sources().contains(&address), "no page shows it: free to trim");
    prune();
    assert!(DECODED.with(|cache| cache.borrow().is_empty()));
}

/// A figure's PNG through the Invert or Contrast pass its look asks for.
pub fn png_with(png: &Arc<Png>, look: Option<crate::media::Look>) -> Option<Arc<RenderImage>> {
    let look = look.filter(crate::media::Look::touches);
    let key = (Arc::as_ptr(png) as usize, look);
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((weak, image)) = cache.get(&key) {
            if weak.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, png)) {
                if let Some(image) = image.upgrade() { return Some(image); }
            }
        }
        let image = decode_with(&png.png, look.as_ref())?;
        if cache.len() > 4096 {
            cache.retain(|_, (source, pixels)| source.strong_count() > 0 && pixels.strong_count() > 0);
        }
        cache.insert(key, (Arc::downgrade(png), Arc::downgrade(&image)));
        Some(image)
    })
}

/// Widths a shrunk picture is decoded at, so a zoom drag decodes it a few
/// times, not at every step.
const STEP: u32 = 256;

/// The width to decode a `width`-pixel picture at when the page shows it at
/// most `shown` device pixels wide: none keeps the file's own pixels. A
/// photo decoded whole for a column half its width costs four times the
/// memory, in RAM and again on the GPU (GTK decodes at the size shown).
fn shrunk_width(width: u32, shown: f32) -> Option<u32> {
    let step = (shown.max(1.0).ceil() as u32).div_ceil(STEP).saturating_mul(STEP);
    (width > step.saturating_add(step / 8)).then_some(step)
}

#[test]
fn pictures_are_decoded_no_wider_than_shown() {
    assert_eq!(shrunk_width(2400, 1676.0), Some(1792));
    assert_eq!(shrunk_width(1800, 1676.0), None, "nearly the size shown: kept whole");
    assert_eq!(shrunk_width(800, 1676.0), None, "never enlarged");
    assert_eq!(shrunk_width(2400, f32::INFINITY), None);
}

/// The picture with every pixel of its file, for the viewer, the clipboard
/// and exports.
pub fn full(image: &Arc<RenderImage>) -> Arc<RenderImage> {
    crate::stand_in::full(image).unwrap_or_else(|| image.clone())
}

/// Whether a picture this large waits to be decoded until it is near the view.
fn stands_in(size: (u32, u32)) -> bool {
    u64::from(size.0) * u64::from(size.1) > crate::stand_in::SMALL
}

/// A picture's pixel size, from its header.
fn header_size(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// A drawn figure's PNG in its look: a large one decoded near the view.
pub fn figure(source: &Arc<Png>, look: Option<crate::media::Look>) -> Option<Arc<RenderImage>> {
    let look = look.filter(crate::media::Look::touches);
    match header_size(&source.png).filter(|size| stands_in(*size)) {
        Some(size) => crate::stand_in::stand(crate::stand_in::Origin::Drawn(source.clone()), size, look, |_| None),
        None => png_with(source, look),
    }
}

/// How GTK shows a bitmap picture on this page.
fn bitmap_look(figure: crate::visual::Look) -> crate::media::Look {
    crate::media::Look::new(figure.with_mode(crate::media::mode(false)), false)
}

/// The picture at `path` when a page already shows it, without its bytes.
pub fn shown_file(path: &std::path::Path, stamp: crate::render_cache::Stamp, figure: crate::visual::Look, shown: impl Fn((f32, f32)) -> f32) -> Option<Arc<RenderImage>> {
    crate::stand_in::of_file(path, stamp, Some(bitmap_look(figure)), |size| shrunk_width(size.0 as u32, shown(size)))
}

/// A picture file's bytes as a GPUI image (decoded once while they live),
/// in GTK's image or diagram appearance. SVG files are rasterised at their
/// own size, recoloured first in Auto and Monochrome.
///
/// `shown` gives, from the file's pixel size, the widest the page shows it in
/// device pixels: a much larger bitmap is decoded down to that (GIFs, whose
/// frames stay whole, excepted), once it is near the view (`stand_in`).
/// `pixel_size` still answers the file's. `on_disk` is the file they are of.
pub fn file(bytes: &Arc<Vec<u8>>, on_disk: Option<(&std::path::Path, crate::render_cache::Stamp)>, figure: crate::visual::Look, shown: impl Fn((f32, f32)) -> f32) -> Option<Arc<RenderImage>> {
    let vector = image::guess_format(bytes).is_err() && std::str::from_utf8(bytes).is_ok_and(|text| text.contains("<svg"));
    // GTK leaves GIFs out of the appearance pass (`Image::texture`): their
    // frames animate as drawn, and the still must match them.
    let gif = !vector && bytes.starts_with(b"GIF8");
    let mode = if gif { crate::media::Mode::Original } else { crate::media::mode(vector) };
    let look = crate::media::Look::new(figure.with_mode(mode), vector);
    let key = (Arc::as_ptr(bytes) as usize, look);
    FILES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((weak, image)) = cache.get(&key) {
            if weak.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, bytes)) {
                match image {
                    None => return None,
                    Some(weak) => if let Some(image) = weak.upgrade() { return Some(image); },
                }
            }
        }
        if !vector && !gif {
            if let Some(size) = header_size(bytes).filter(|size| stands_in(*size)) {
                use crate::stand_in::Origin;
                let origin = match on_disk {
                    Some((path, stamp)) => Origin::File(path.to_path_buf(), stamp),
                    None => Origin::Bytes(bytes.clone()),
                };
                return crate::stand_in::stand(origin, size, Some(look), |size| shrunk_width(size.0 as u32, shown(size)));
            }
        }
        let image = if vector {
            (|| {
                let text = crate::visual::themed(std::str::from_utf8(bytes).ok()?, &figure.with_mode(mode));
                let (w, h) = crate::render_cache::natural_size(&text)?;
                let png = crate::render_cache::svg_png(&text, (w, h), 2.0)?;
                decode_with(&png.png, Some(&look))
            })()
        } else {
            decode_with(bytes, Some(&look))
        };
        if gif {
            if let Some(image) = &image {
                crate::gif::register(image, bytes.clone());
            }
        }
        if cache.len() > 512 {
            cache.retain(|_, (source, pixels)| source.strong_count() > 0 && pixels.as_ref().is_some_and(|p| p.strong_count() > 0));
        }
        cache.insert(key, (Arc::downgrade(bytes), image.as_ref().map(Arc::downgrade)));
        image
    })
}

/// Forget decoded pictures no page shows any more (their entries only:
/// the caches hold sources and images weakly).
pub fn prune() {
    DECODED.with(|cache| cache.borrow_mut().retain(|_, (source, pixels)| source.strong_count() > 0 && pixels.strong_count() > 0));
    FILES.with(|cache| {
        cache.borrow_mut().retain(|_, (source, pixels)| source.strong_count() > 0 && pixels.as_ref().is_some_and(|p| p.strong_count() > 0))
    });
    FORMULAS.with(|cache| cache.borrow_mut().prune());
    crate::gif::prune();
}

/// The render-cache sources (by `Arc` address) whose decoded image a page
/// still holds: the idle trim keeps those, as GTK keeps on-screen rasters.
/// A live `Weak` keeps its allocation, so an address here can't belong to
/// another, newer source.
pub fn shown_sources() -> std::collections::HashSet<usize> {
    let mut shown = std::collections::HashSet::new();
    DECODED.with(|cache| {
        shown.extend(
            cache.borrow().iter()
                .filter(|(_, (source, pixels))| source.strong_count() > 0 && pixels.strong_count() > 0)
                .map(|((address, _), _)| *address),
        )
    });
    FILES.with(|cache| {
        shown.extend(
            cache.borrow().iter()
                .filter(|(_, (source, pixels))| source.strong_count() > 0 && pixels.as_ref().is_some_and(|p| p.strong_count() > 0))
                .map(|((address, _), _)| *address),
        )
    });
    shown
}

/// Read must have drawn nothing new for this long before the sweep trims.
const IDLE: std::time::Duration = std::time::Duration::from_secs(6);
/// What each picture store (formula rasters, figure rasters, picture
/// files: encoded bytes) keeps of what no page shows, once idle; enough to
/// scroll back or reopen a note without drawing again. GTK trims its
/// off-screen rasters to 12 MB in all.
const IDLE_BYTES: usize = 4 << 20;

thread_local! {
    static SWEEPING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// After pictures land or a view lets go of its pages: once Read has been
/// idle for `IDLE`, forget decoded pictures nobody shows, trim the render
/// cache to `IDLE_BYTES` a store, and hand the freed heap back (GTK's
/// `formula_texture::schedule_sweep`). One sweep at a time; it ends after
/// trimming, and the next landing or release arms it again, so an idle
/// app has no timer running.
pub fn schedule_sweep(cx: &gpui::App) {
    if SWEEPING.with(|sweeping| sweeping.replace(true)) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(IDLE / 2).await;
            if crate::render_cache::idle_for().min(crate::stand_in::idle_for()) >= IDLE {
                break;
            }
        }
        prune();
        let views = crate::stand_in::sweep();
        cx.update(|cx| for view in views {
            cx.notify(view);
        });
        let shown = shown_sources();
        let before = crate::render_cache::kept_bytes();
        let freed = crate::render_cache::trim_unused_to(IDLE_BYTES, &|address| shown.contains(&address));
        if crate::memory::debugging() {
            eprintln!("memory: idle sweep dropped {} of {} KB of unused pictures", freed / 1024, before / 1024);
        }
        crate::memory::trim_soon();
        SWEEPING.with(|sweeping| sweeping.set(false));
    })
    .detach();
}

/// The pixel size of a decoded image.
pub fn pixel_size(image: &RenderImage) -> (f32, f32) {
    if let Some(size) = crate::stand_in::size(image) {
        return size;
    }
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

/// GTK opens a picture over the current note. Portable embeds omit BMP,
/// which the standalone viewer can still decode.
pub fn viewer_path(path: &std::path::Path) -> bool {
    crate::paste::is_picture(path) || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bmp"))
}

/// Read a local picture off the UI thread, retaining SVG geometry for zoom.
pub fn for_viewer(path: std::path::PathBuf) -> Option<(Arc<crate::page::Viewable>, Option<Arc<RenderImage>>)> {
    use std::hash::{Hash, Hasher};
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > reze_portable::MAX_FILE as u64 {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let (svg, image) = if path.extension()?.eq_ignore_ascii_case("svg") {
        let text = String::from_utf8(bytes).ok()?;
        let natural = crate::render_cache::natural_size(&text)?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hash);
        let svg = crate::render_cache::Svg { text, natural, id: hash.finish() };
        (Some(Arc::new(svg)), None)
    } else {
        (None, Some(decode(&bytes)?))
    };
    let title = path.file_name()?.to_string_lossy().into_owned().into();
    let view = crate::page::Viewable { title, svg, pass: None, path: Some(path), target: None, source: None };
    Some((Arc::new(view), image))
}

#[test]
fn picture_paths_open_in_the_viewer_and_keep_vector_geometry() {
    use std::path::Path;
    for name in ["X.PNG", "a.jpeg", "x.WeBp", "a.gif", "a.bmp", "a.svg"] {
        assert!(viewer_path(Path::new(name)));
    }
    assert!(!viewer_path(Path::new("notes.png.md")));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plot.SVG");
    std::fs::write(&path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="37" height="22"/>"#).unwrap();
    let (view, image) = for_viewer(path.clone()).unwrap();
    assert_eq!(view.svg.as_ref().unwrap().natural, (37.0, 22.0));
    assert!(image.is_none());
    std::fs::write(&path, "broken").unwrap();
    assert!(for_viewer(path).is_none());
    let png = dir.path().join("sample.png");
    image::RgbaImage::new(21, 33).save(&png).unwrap();
    let (_, bitmap) = for_viewer(png).unwrap();
    assert_eq!(pixel_size(&bitmap.unwrap()), (21.0, 33.0));
}
