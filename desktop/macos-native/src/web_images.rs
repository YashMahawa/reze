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
            let host = smd_portable::web_image_host(url);
            let label = if failed {
                format!("{} · {host}", crate::i18n::tr("Image could not be loaded"))
            } else if alt.trim().is_empty() {
                host.to_owned()
            } else {
                alt.to_owned()
            };
            let size = NSSize::new(room.min(640.0), 180.0);
            let (surface, muted) = (ink.raised.clone(), ink.muted.clone());
            Some(crate::steps::picture(size, 0.0, move || {
                surface.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    NSRect::new(NSPoint::new(0.0, 0.0), size),
                    16.0,
                    16.0,
                )
                .fill();
                let font = crate::chrome::manrope(16.0, 400.0);
                let left = ((size.width - crate::chrome::width(&label, &font)) / 2.0).max(10.0);
                crate::chrome::draw_text(&label, &font, &muted, left, 90.0, size.width - 20.0);
            }))
        }
    }
}
