use objc2::rc::Retained;
use objc2_app_kit::NSBezierPath;
use objc2_foundation::{NSAttributedString, NSPoint, NSRect, NSSize};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, LazyLock, Mutex,
};

#[path = "../../web_image_curl.rs"]
mod web_image_curl;

static ENABLED: LazyLock<AtomicBool> =
    LazyLock::new(|| AtomicBool::new(crate::theme::load()["webImages"].as_bool().unwrap_or(true)));
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) -> std::io::Result<serde_json::Value> {
    ENABLED.store(on, Ordering::Relaxed);
    crate::theme::save("webImages", serde_json::Value::Bool(on))
}

pub fn invalidate() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn start(job: smd_portable::WebDownload) {
    let done = Arc::new(Mutex::new(None));
    let signal = done.clone();
    std::thread::spawn(move || {
        job.run(web_image_curl::fetch);
        *signal.lock().unwrap() = Some(true);
    });
    crate::youtube::watch(done);
}

pub fn picture(
    url: &str,
    alt: &str,
    room: f64,
    ink: &crate::style::Ink,
    scale: f64,
) -> Option<Retained<NSAttributedString>> {
    let dir = smd_portable::web_image_dir()?;
    match smd_portable::request_web_image(dir, url, enabled(), start) {
        smd_portable::WebImage::Cached(path) => {
            // LRU touches are not changes to the image.
            let meta = path.metadata().ok()?;
            let created = meta.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let stamp = crate::render_cache::Stamp::embedded(created.map_or(0, |t| t.as_nanos() as u64), meta.len() as usize);
            crate::pictures::picture_with(&path, stamp, ink.media, room, scale)
        }
        smd_portable::WebImage::Placeholder { failed } => {
            let card = smd_portable::web_image_card_text(url, alt, failed, &crate::i18n::tr("Image could not be loaded"));
            let width = room.min(640.0);
            let l = card.layout(width, crate::style::body());
            let size = NSSize::new(width, l.height);
            let (surface, text, muted) = (ink.raised.clone(), ink.text.clone(), ink.muted.clone());
            Some(crate::steps::picture(size, 0.0, move || {
                // The shared card's layout, drawn natively (flipped: y down).
                surface.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(0.0, 0.0), size), 16.0, 16.0).fill();
                let title_font = crate::chrome::manrope(l.title_size, 600.0);
                let detail_font = crate::chrome::manrope(l.detail_size, 400.0);
                let (k, top, centre) = (l.scale, l.glyph_top, size.width / 2.0);
                let at = |x: f64, y: f64| NSPoint::new(centre - 17.0 * k + x * k, top + y * k);
                muted.setStroke();
                let frame = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(at(1.0, 1.0), NSSize::new(32.0 * k, 26.0 * k)), 6.0 * k, 6.0 * k);
                frame.setLineWidth(2.0 * k);
                frame.stroke();
                let hill = NSBezierPath::bezierPath();
                hill.moveToPoint(at(2.0, 23.0));
                for point in [(11.0, 14.0), (18.0, 20.0), (23.0, 16.0), (33.0, 24.0)] {
                    hill.lineToPoint(at(point.0, point.1));
                }
                hill.setLineWidth(2.0 * k);
                hill.setLineJoinStyle(objc2_app_kit::NSLineJoinStyle::Round);
                hill.stroke();
                muted.setFill();
                NSBezierPath::bezierPathWithOvalInRect(NSRect::new(at(20.0, 6.0), NSSize::new(6.0 * k, 6.0 * k))).fill();
                let line = |label: &str, font: &objc2::rc::Retained<objc2_app_kit::NSFont>, color: &objc2_app_kit::NSColor, middle: f64| {
                    let left = ((size.width - crate::chrome::width(label, font)) / 2.0).max(24.0);
                    crate::chrome::draw_text(label, font, color, left, middle, size.width - 48.0);
                };
                for (piece, middle) in l.title.iter().zip(&l.title_middles) {
                    line(piece, &title_font, &text, *middle);
                }
                for piece in &l.detail {
                    line(piece, &detail_font, &muted, l.detail_middle);
                }
            }))
        }
    }
}
