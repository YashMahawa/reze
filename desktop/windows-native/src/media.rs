#[path = "../../web_image_curl.rs"]
pub(crate) mod web_image_curl;

use crate::formulas::Picture;
use resvg::{tiny_skia, usvg};
use smd_document::{mermaid, Block, BlockKind, RunKind};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use smd_portable::{Note, MAX_IMAGE};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct Source {
    pub path: PathBuf,
    pub note: Arc<Note>,
}

#[derive(Default)]
pub struct Media {
    pub images: HashMap<String, Picture>,
    // The same URL can have different descriptions.
    pub placeholders: HashMap<(usize, usize), Picture>,
    pub diagrams: HashMap<usize, Picture>,
}

pub fn render(
    source: Option<&Source>,
    blocks: &[Block],
    colors: &mermaid::Palette,
    svg: &mut Option<usvg::Options<'static>>,
    obsolete: impl Fn() -> bool,
) -> Media {
    let mut rendered = Media::default();
    let mut remaining = 16 * 1024 * 1024;
    for (index, block) in blocks.iter().enumerate() {
        if obsolete() || remaining == 0 {
            break;
        }
        if block.kind == BlockKind::Code && matches!(block.language.as_str(), "mermaid" | "svg") {
            let content: String = block.runs.iter().map(|run| run.text.as_str()).collect();
            let diagram = match block.language.as_str() {
                "mermaid" if content.len() <= 64 * 1024 => mermaid::render_with(&content, colors)
                    .and_then(|output| svg_picture(output.as_bytes(), svg)),
                "svg" if content.len() <= 1024 * 1024 => {
                    themed_svg(content.as_bytes(), colors, svg)
                }
                _ => None,
            };
            if let Some(diagram) = diagram.filter(|picture| picture.png.len() <= remaining) {
                remaining -= diagram.png.len();
                rendered.diagrams.insert(index, diagram);
            }
        }
        for (position, run) in block.runs.iter().enumerate().filter(|(_, run)| run.kind == RunKind::Image) {
            if remaining == 0 || obsolete() {
                return rendered;
            }
            let Some(target) = run.target.as_deref() else { continue };
            if rendered.images.contains_key(target) {
                continue;
            }
            let Some(mut picture) = image(source, target, &run.text, colors, svg, 440.0) else { continue };
            if picture.png.len() > remaining {
                continue;
            }
            remaining -= picture.png.len();
            if let Some(gif) = &picture.gif {
                if gif.len() > remaining {
                    picture.gif = None;
                } else {
                    remaining -= gif.len();
                }
            }
            if picture.placeholder {
                rendered.placeholders.insert((index, position), picture);
            } else {
                rendered.images.insert(target.to_owned(), picture);
            }
        }
    }
    rendered
}

/// The same renderer for a Read block and an inline Live picture.
pub fn image(
    source: Option<&Source>,
    target: &str,
    alt: &str,
    colors: &mermaid::Palette,
    svg: &mut Option<usvg::Options<'static>>,
    card_width: f64,
) -> Option<Picture> {
    let url = smd_portable::web_image_url(target)
        .filter(|_| smd_document::editing::youtube_thumbnail_id(target).is_none());
    let (mime, bytes) = if let Some(url) = url {
        let dir = smd_portable::web_image_dir()?;
        match smd_portable::request_web_image(dir, &url, WEB_IMAGES.load(Ordering::Relaxed), start_web_image) {
            smd_portable::WebImage::Cached(path) => local_asset(&path)?,
            smd_portable::WebImage::Placeholder { failed } => {
                let text = smd_portable::web_image_card_text(&url, alt, failed, &crate::i18n::tr("Image could not be loaded"));
                let muted = format!("#{:06x}", MUTED.load(Ordering::Relaxed));
                let em = f64::from(READING.load(Ordering::Relaxed));
                let card = smd_portable::web_image_card(&text, card_width, em, &colors.surface, &colors.foreground, &muted);
                let mut picture = svg_picture(card.as_bytes(), svg)?;
                picture.placeholder = true;
                return Some(picture);
            }
        }
    } else {
        asset(source, target)?
    };
    if mime == "image/svg+xml" {
        return themed_svg(&bytes, colors, svg);
    }
    if smd_document::editing::youtube_thumbnail_id(target).is_some() {
        return youtube_card(&bytes);
    }
    let mut picture = raster_picture(&bytes, colors)?;
    if mime == "image/gif" {
        picture.gif = Some(bytes.into());
    }
    Some(picture)
}

pub fn render_engine_visuals(
    engine: &Path,
    blocks: &[Block],
    colors: &mermaid::Palette,
    svg: &mut Option<usvg::Options<'static>>,
    obsolete: impl Fn() -> bool,
) -> HashMap<usize, Picture> {
    use std::time::{Duration, Instant};
    let mut entries = Vec::new();
    let mut positions = Vec::new();
    let mut input = 2;
    for (index, block) in blocks.iter().enumerate() {
        if entries.len() == 48 || obsolete() {
            break;
        }
        if block.kind != BlockKind::Code
            || !matches!(
                block.language.as_str(),
                "smd-chart" | "smd-diagram" | "smd-tree"
            )
        {
            continue;
        }
        let body: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        let entry = (block.language.as_str(), body);
        let size = serde_json::to_vec(&entry).map_or(500_000, |text| text.len() + 1);
        if input + size <= 500_000 {
            input += size;
            entries.push(entry);
            positions.push(index);
        }
    }
    if entries.is_empty() {
        return HashMap::new();
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    let images: Option<Vec<Option<String>>> =
        crate::formulas::run(engine, "visual-blocks-json", &entries, &obsolete, deadline);
    positions
        .into_iter()
        .zip(images.unwrap_or_default())
        .take_while(|_| !obsolete())
        .filter_map(|(index, image)| Some((index, themed_svg(image?.as_bytes(), colors, svg)?)))
        .collect()
}

/// Where an Untitled note's pictures resolve: its holding folder (the
/// new-note folder), which counts as the note's folder, so a picture pasted
/// or dropped there (`assets/<file>`) shows before the first save, under the
/// same rules as a saved note's (see `storage::holding_note`).
pub fn holding_source(folder: &Path) -> Option<Source> {
    Some(Source {
        path: crate::storage::holding_note(folder)?,
        note: Arc::new(Note::Markdown { text: String::new(), utf8_bom: false }),
    })
}

fn asset(source: Option<&Source>, target: &str) -> Option<(String, Vec<u8>)> {
    if target.starts_with("data:") {
        return smd_portable::image_bytes(target)
            .ok()
            .map(|(mime, bytes)| (mime.to_owned(), bytes));
    }
    let source = source?;
    if let Note::Portable { document, .. } = source.note.as_ref() {
        if let Some(data) = document.assets.get(target) {
            return smd_portable::image_bytes(data)
                .ok()
                .map(|(mime, bytes)| (mime.to_owned(), bytes));
        }
    }
    if let Some(id) = smd_document::editing::youtube_thumbnail_id(target) {
        if !WEB_PREVIEWS.load(Ordering::Relaxed) {
            return Some(("image/svg+xml".to_owned(), youtube_placeholder(id).into_bytes()));
        }
        return youtube_thumbnail(id).map(|bytes| ("image/jpeg".to_owned(), bytes));
    }
    let local = crate::storage::local_picture(&source.path, target)?;
    local_asset(&local)
}

fn local_asset(local: &Path) -> Option<(String, Vec<u8>)> {
    let mime = smd_portable::asset_mime(local.to_str()?)?.to_owned();
    let mut file = std::fs::File::open(local).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take((MAX_IMAGE + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_IMAGE).then_some((mime, bytes))
}

pub static MUTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x808080);
/// The reading text's size in px, which the web image card follows.
pub static READING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(18);
pub static WEB_IMAGES: AtomicBool = AtomicBool::new(true);
pub static WINDOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub const WEB_READY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 28;

fn start_web_image(job: smd_portable::WebDownload) {
    std::thread::spawn(move || {
        job.run(web_image_curl::fetch);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(WINDOW.load(Ordering::Relaxed) as _, WEB_READY, 0, 0);
        }
    });
}

/// Settings › Reading › Show YouTube thumbnails.
pub static WEB_PREVIEWS: AtomicBool = AtomicBool::new(true);

/// A YouTube card with web previews off, drawn here without any request:
/// GTK's dark card with the play badge and a note that previews are off.
fn youtube_placeholder(id: &str) -> String {
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let note = crate::i18n::tr("Thumbnails off").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (width, height) = smd_document::editing::youtube_card_size(f64::INFINITY, 1.0);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 640 360"><rect width="640" height="360" rx="18" fill="#1f2229"/><text x="24" y="44" font-family="Manrope, sans-serif" font-size="24" font-weight="700" fill="#ffffff">YouTube</text><text x="24" y="338" font-family="Manrope, sans-serif" font-size="17" fill="#aab0bd">{note} · youtu.be/{id}</text><g transform="translate(320 180)"><rect x="-34" y="-24" width="68" height="48" rx="13" fill="#ff0033"/><path d="M-9 -12 L13 0 L-9 12 Z" fill="#ffffff"/></g></svg>"##
    )
}

/// A YouTube card: the thumbnail cropped to 16:9 (a 4:3 one loses its
/// letterbox bars) with rounded corners and YouTube's play badge in the
/// middle, as wide as every app draws the card (Read fits it to the column
/// and the zoom). Never recoloured by the picture appearance setting.
fn youtube_card(bytes: &[u8]) -> Option<Picture> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok()?;
    let (x, y, w, h) = smd_document::editing::youtube_thumbnail_crop(decoded.width(), decoded.height());
    let mut pixels = decoded.crop_imm(x, y, w, h).to_rgba8();
    youtube_badge(&mut pixels);
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels).write_to(&mut png, image::ImageFormat::Png).ok()?;
    let (width, height) = smd_document::editing::youtube_card_size(f64::INFINITY, 1.0);
    Some(Picture { png: png.into_inner(), size: [width as f32, height as f32, 0.0], gif: None, placeholder: false })
}

/// GTK's card shapes on a 640×360 grid, scaled to the picture: corners
/// rounded at 18, a red 68×48 badge (radius 13) with a white triangle,
/// each edge smoothed by 4×4 samples per pixel.
fn youtube_badge(pixels: &mut image::RgbaImage) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let unit = width / 640.0;
    let inside_rounded = |px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32, radius: f32| {
        let cx = px.clamp(left + radius, right - radius);
        let cy = py.clamp(top + radius, bottom - radius);
        px >= left && px <= right && py >= top && py <= bottom && (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius
    };
    let (mx, my) = (width / 2.0, height / 2.0);
    let badge = (mx - 34.0 * unit, my - 24.0 * unit, mx + 34.0 * unit, my + 24.0 * unit);
    let triangle = |px: f32, py: f32| {
        // (-9,-12), (13,0), (-9,12) around the middle.
        let (x, y) = ((px - mx) / unit, (py - my) / unit);
        x >= -9.0 && y.abs() <= 12.0 * (13.0 - x) / 22.0
    };
    let corner = 18.0 * unit;
    for py in 0..pixels.height() {
        for px in 0..pixels.width() {
            let (fx, fy) = (px as f32, py as f32);
            let near_corner = (fx < corner || fx > width - corner - 1.0) && (fy < corner || fy > height - corner - 1.0);
            let near_badge = fx >= badge.0 - 1.0 && fx <= badge.2 + 1.0 && fy >= badge.1 - 1.0 && fy <= badge.3 + 1.0;
            if !near_corner && !near_badge {
                continue;
            }
            let (mut card, mut red, mut white) = (0u32, 0u32, 0u32);
            for sample in 0..16 {
                let sx = fx + (sample % 4) as f32 * 0.25 + 0.125;
                let sy = fy + (sample / 4) as f32 * 0.25 + 0.125;
                card += u32::from(inside_rounded(sx, sy, 0.0, 0.0, width, height, corner));
                if inside_rounded(sx, sy, badge.0, badge.1, badge.2, badge.3, 13.0 * unit) {
                    if triangle(sx, sy) { white += 1 } else { red += 1 }
                }
            }
            let pixel = pixels.get_pixel_mut(px, py);
            for (channel, red_value) in [0xffu32, 0x00, 0x33].into_iter().enumerate() {
                let base = u32::from(pixel[channel]);
                pixel[channel] = ((base * (16 - red - white) + red_value * red + 0xff * white) / 16) as u8;
            }
            pixel[3] = (u32::from(pixel[3]) * card / 16) as u8;
        }
    }
}

/// A YouTube card's best thumbnail (1280×720 when YouTube has it, else
/// 640×480, else 480×360), as GTK fetches it: from the disk cache
/// (%LOCALAPPDATA%\\Reze\\cache\\youtube), else downloaded once with the
/// curl.exe Windows ships. Runs on the render worker; a failure is
/// remembered for a minute so later renders offline do not wait again.
fn youtube_thumbnail(id: &str) -> Option<Vec<u8>> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Instant;
    static FAILED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let folder = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)?
        .join("Reze")
        .join("cache")
        .join("youtube");
    let path = folder.join(smd_document::editing::youtube_thumbnail_file(id));
    if let Ok(bytes) = std::fs::read(&path) {
        if smd_document::editing::youtube_thumbnail_usable(&bytes) {
            return Some(bytes);
        }
    }
    if FAILED
        .lock()
        .ok()?
        .get_or_insert_with(HashMap::new)
        .get(id)
        .is_some_and(|when| when.elapsed().as_secs() < 60)
    {
        return None;
    }
    let curl = crate::system::system_tool("curl.exe")?;
    // --fail: a missing size (404) is no body; a 200 placeholder is caught
    // by the shared size check.
    let get = |url: &str| {
        let mut command = std::process::Command::new(&curl);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        command
            .args(["--silent", "--fail", "--location", "--proto", "=https", "--connect-timeout", "4", "--max-time", "10"])
            .args(["--max-filesize", "2000000", "--", url])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| output.stdout)
    };
    let Some(output) = smd_document::editing::youtube_best_thumbnail(id, get) else {
        if let Ok(mut failed) = FAILED.lock() {
            failed.get_or_insert_with(HashMap::new).insert(id.to_owned(), Instant::now());
        }
        return None;
    };
    let _ = std::fs::create_dir_all(&folder);
    let partial = path.with_extension("part");
    if std::fs::write(&partial, &output).is_ok() {
        let _ = std::fs::rename(&partial, &path);
        // The 480×360 copy older versions kept.
        let _ = std::fs::remove_file(folder.join(format!("{id}.jpg")));
    }
    Some(output)
}

fn themed_svg(
    bytes: &[u8],
    colors: &mermaid::Palette,
    svg: &mut Option<usvg::Options<'static>>,
) -> Option<Picture> {
    fn rgb(color: &str) -> Option<[u8; 3]> {
        let color = svgtypes::Color::from_str(color).ok()?;
        Some([color.red, color.green, color.blue])
    }
    use std::str::FromStr;
    let mode = SVG_MODE.load(Ordering::Relaxed);
    let pair = rgb(&colors.background).zip(rgb(&colors.foreground));
    // Auto and Monochrome recolour paint by paint, as GTK does, so labels
    // keep their contrast; the other modes work on the drawn pixels.
    if matches!(mode, AUTO | MONOCHROME) {
        let themed = pair.and_then(|(paper, ink)| {
            crate::svg_theme::adapt(std::str::from_utf8(bytes).ok()?, paper, ink, mode == MONOCHROME)
        });
        return svg_picture(themed.as_ref().map_or(bytes, |text| text.as_bytes()), svg);
    }
    let mut picture = svg_picture(bytes, svg)?;
    if let Some((paper, ink)) = pair {
        if let Some(png) = adapt_png(&picture.png, mode, true, paper, ink) {
            picture.png = png;
        }
    }
    Some(picture)
}

/// Settings › Reading › Images and Diagrams, as GTK's choices.
pub const ORIGINAL: u8 = 0;
pub const INVERT: u8 = 1;
pub const AUTO: u8 = 2;
pub const MONOCHROME: u8 = 3;
pub const CONTRAST: u8 = 4;
pub static IMAGE_MODE: AtomicU8 = AtomicU8::new(AUTO);
pub static SVG_MODE: AtomicU8 = AtomicU8::new(AUTO);

fn adapt_png(png: &[u8], mode: u8, vector: bool, paper: [u8; 3], ink: [u8; 3]) -> Option<Vec<u8>> {
    let dark = u32::from(paper[0]) * 54 + u32::from(paper[1]) * 183 + u32::from(paper[2]) * 19 < 128 * 256;
    if mode == ORIGINAL || mode == INVERT && !dark {
        return None;
    }
    let mut image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    adapt_pixels(&mut image, mode, dark, vector, paper, ink);
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image).write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// GTK's picture look (assets.rs `Look::apply`), on straight RGBA.
fn adapt_pixels(data: &mut [u8], mode: u8, dark: bool, vector: bool, paper: [u8; 3], ink: [u8; 3]) {
    let lum = |pixel: &[u8]| (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) / 256;
    let (mut light, mut darkish) = (0_usize, 0_usize);
    for pixel in data.chunks_exact(4).step_by(67).filter(|pixel| pixel[3] > 200) {
        let grayscale = lum(pixel);
        light += usize::from(grayscale > 180);
        darkish += usize::from(grayscale < 76);
    }
    let source_is_dark_paper = darkish > light * 4 && darkish > data.len() / (4 * 67 * 2);
    let light_diagram = vector && dark && mode == AUTO && light > darkish * 4 && light > data.len() / (4 * 67 * 2);
    let minimum_ink = (lum(&paper) + 100).min(180);
    for pixel in data.chunks_exact_mut(4) {
        if mode == CONTRAST {
            for channel in 0..3 {
                let alpha = u32::from(pixel[3]);
                let backdrop = if dark { 235 } else { 246 };
                pixel[channel] = ((u32::from(pixel[channel]) * alpha + backdrop * (255 - alpha)) / 255) as u8;
            }
            pixel[3] = 255;
            continue;
        }
        if pixel[3] == 0 {
            continue;
        }
        if mode == INVERT {
            for channel in &mut pixel[..3] {
                *channel = !*channel;
            }
            continue;
        }
        let maximum = *pixel[..3].iter().max().unwrap();
        let range = maximum - pixel[..3].iter().min().unwrap();
        let original_ink = light_diagram && lum(pixel) < 135;
        let blend = if mode == MONOCHROME || original_ink && maximum < 105 && range <= 42 {
            255
        } else {
            u32::from(34_u8.saturating_sub(range)) * 255 / 34
        };
        if blend != 0 {
            let tone = if source_is_dark_paper { lum(pixel) } else { 255 - lum(pixel) };
            for (channel, value) in pixel[..3].iter_mut().enumerate() {
                let tinted = (u32::from(ink[channel]) * tone + u32::from(paper[channel]) * (255 - tone)) / 255;
                *value = ((tinted * blend + u32::from(*value) * (255 - blend)) / 255) as u8;
            }
        }
        if original_ink {
            let current = lum(pixel);
            if current < minimum_ink {
                let amount = minimum_ink - current;
                for value in &mut pixel[..3] {
                    let channel = u32::from(*value);
                    *value = (channel + (255 - channel) * amount / (255 - current)) as u8;
                }
            }
        }
    }
}

/// Device pixels per point SVG pictures and diagrams are drawn at, in
/// hundredths: 2x until a zoom needs more (Read and Live raise it).
pub static PICTURE_DENSITY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(200);

/// The zoom now shows `needed` device pixels per point: raise the SVG
/// density to it (half steps, 2x to 4x). True when it went up, so the
/// pictures already drawn are drawn again, sharper.
pub fn want_density(needed: f32) -> bool {
    let target = (((needed * 2.0).ceil() / 2.0).clamp(2.0, 4.0) * 100.0) as u32;
    PICTURE_DENSITY.fetch_max(target, Ordering::Relaxed) < target
}

fn svg_picture(bytes: &[u8], options: &mut Option<usvg::Options<'static>>) -> Option<Picture> {
    let options = options.get_or_insert_with(|| {
        let mut options = usvg::Options::default();
        let fonts = options.fontdb_mut();
        for bytes in [
            include_bytes!("../../../smd-core/fonts/Manrope.ttf").as_slice(),
            include_bytes!("../../../smd-core/fonts/NotoSans-Regular.ttf").as_slice(),
            include_bytes!("../../../smd-core/fonts/NotoSans-Bold.ttf").as_slice(),
            include_bytes!("../../../smd-core/fonts/NotoSans-Italic.ttf").as_slice(),
            include_bytes!("../../../smd-core/fonts/NotoSans-BoldItalic.ttf").as_slice(),
            include_bytes!("../../../smd-core/fonts/NotoSerif.ttf").as_slice(),
            crate::fonts::JETBRAINS_MONO,
        ] {
            fonts.load_font_data(bytes.to_vec());
        }
        fonts.set_sans_serif_family("Noto Sans");
        fonts.set_serif_family("Noto Serif");
        fonts.set_monospace_family("JetBrains Mono");
        options.font_family = "Noto Sans".into();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options
    });
    let tree = usvg::Tree::from_data(bytes, options).ok()?;
    let width = tree.size().width();
    let height = tree.size().height();
    // Sharper for a zoom, with a larger bound on the longest edge then.
    let wanted = PICTURE_DENSITY.load(Ordering::Relaxed) as f32 / 100.0;
    let edge = if wanted > 2.0 { 4096.0 } else { 2400.0 };
    let density = wanted.min(edge / width.max(height));
    let size = tree.size().scale_by(density)?.to_int_size();
    let mut bitmap = tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(density, density),
        &mut bitmap.as_mut(),
    );
    picture(bitmap.encode_png().ok()?, width, height, 1120.0)
}

fn raster_picture(bytes: &[u8], colors: &mermaid::Palette) -> Option<Picture> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8_192);
    limits.max_image_height = Some(8_192);
    limits.max_alloc = Some(40 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let (width, height) = (decoded.width(), decoded.height());
    let sized = if width > 2400 || height > 2400 {
        decoded.thumbnail(2400, 2400)
    } else {
        decoded
    };
    let mode = IMAGE_MODE.load(Ordering::Relaxed);
    let sized = {
        let rgb = |color: &str| {
            use std::str::FromStr;
            svgtypes::Color::from_str(color).ok().map(|c| [c.red, c.green, c.blue])
        };
        match rgb(&colors.background).zip(rgb(&colors.foreground)) {
            Some((paper, ink)) if mode != ORIGINAL => {
                let dark = u32::from(paper[0]) * 54 + u32::from(paper[1]) * 183 + u32::from(paper[2]) * 19 < 128 * 256;
                if mode == INVERT && !dark {
                    sized
                } else {
                    let mut pixels = sized.to_rgba8();
                    adapt_pixels(&mut pixels, mode, dark, false, paper, ink);
                    image::DynamicImage::ImageRgba8(pixels)
                }
            }
            _ => sized,
        }
    };
    let mut png = Cursor::new(Vec::new());
    sized.write_to(&mut png, image::ImageFormat::Png).ok()?;
    picture(png.into_inner(), width as f32, height as f32, 900.0)
}

fn picture(png: Vec<u8>, dip_width: f32, dip_height: f32, max_width: f32) -> Option<Picture> {
    if dip_width <= 0.0 || dip_height <= 0.0 {
        return None;
    }
    let scale = 1.0_f32.min(max_width / dip_width).min(640.0 / dip_height);
    Some(Picture {
        png,
        size: [dip_width * scale, dip_height * scale, 0.0],
        gif: None,
        placeholder: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_cards_without_web_previews_are_drawn_locally() {
        let svg = youtube_placeholder("dQw4w9WgXcQ\"><script>");
        assert!(svg.contains("youtu.be/dQw4w9WgXcQscript"));
        assert!(!svg.contains("<image") && !svg.contains("youtube.com"));
        assert!(usvg::Tree::from_str(&svg, &usvg::Options::default()).is_ok());
        WEB_PREVIEWS.store(false, Ordering::Relaxed);
        let note = Arc::new(Note::Markdown { text: String::new(), utf8_bom: false });
        let source = Source { path: PathBuf::from("note.md"), note };
        let (mime, bytes) = asset(Some(&source), "https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg").unwrap();
        WEB_PREVIEWS.store(true, Ordering::Relaxed);
        assert_eq!(mime, "image/svg+xml");
        assert!(String::from_utf8(bytes).unwrap().contains("youtu.be/dQw4w9WgXcQ"));
    }

    #[test]
    fn youtube_cards_crop_letterbox_bars_and_draw_the_badge() {
        // A 480×360 thumbnail: black bars above and below a grey picture.
        let mut thumbnail = image::RgbImage::from_pixel(480, 360, image::Rgb([0, 0, 0]));
        for y in 45..315 {
            for x in 0..480 {
                thumbnail.put_pixel(x, y, image::Rgb([90, 90, 90]));
            }
        }
        let mut jpeg = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(thumbnail).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let card = youtube_card(&jpeg.into_inner()).unwrap();
        assert_eq!(card.size, [760.0, 427.5, 0.0]);
        let drawn = image::load_from_memory(&card.png).unwrap().to_rgba8();
        assert_eq!((drawn.width(), drawn.height()), (480, 270));
        // No bar left: the top and bottom rows (inside the corners) are grey.
        for (x, y) in [(240, 1), (240, 268)] {
            assert!(drawn.get_pixel(x, y)[0] > 60, "bar at {x},{y}");
        }
        // Rounded corners; the red badge with its white triangle in the middle.
        assert_eq!(drawn.get_pixel(0, 0)[3], 0);
        let red = drawn.get_pixel(240 - 18, 135);
        assert!(red[0] > 200 && red[1] < 40, "{red:?}");
        let white = drawn.get_pixel(240, 135);
        assert!(white[0] > 220 && white[1] > 220 && white[2] > 220, "{white:?}");
    }
}
