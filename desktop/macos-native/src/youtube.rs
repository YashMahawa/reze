//! YouTube cards in Read, as GTK draws them: the video's thumbnail with
//! rounded corners, its title over a dark fade along the top and the red
//! play button in the middle. The best thumbnail YouTube has (1280×720,
//! else 640×480, else 480×360; the shared rules in smd_document) comes
//! once, fetched with the system's curl off the main thread, and is kept in
//! ~/Library/Caches/Reze/youtube; offline, the card says so. With
//! Settings › Show YouTube thumbnails off, nothing is fetched and the card is a
//! placeholder that says previews are off.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::{NSBezierPath, NSColor, NSCompositingOperation, NSGradient, NSImage};
use objc2_foundation::{NSAttributedString, NSData, NSPoint, NSRect, NSSize};

use crate::chrome::{draw_text, manrope};

/// GTK's card grid: 640 by 360, an 18-point radius, scaled to the card.
const SIZE: (f64, f64) = (640.0, 360.0);

/// Settings › Show YouTube thumbnails (saved as `web_previews`, on by default):
/// 2 until read from the settings file.
static PREVIEWS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

pub fn web_previews() -> bool {
    use std::sync::atomic::Ordering;
    match PREVIEWS.load(Ordering::Relaxed) {
        2 => {
            let on = previews_in(&crate::theme::load());
            PREVIEWS.store(u8::from(on), Ordering::Relaxed);
            on
        }
        on => on == 1,
    }
}

/// The saved choice: on unless the settings say `"web_previews": false`.
fn previews_in(settings: &serde_json::Value) -> bool {
    settings["web_previews"].as_bool().unwrap_or(true)
}

pub fn set_web_previews(on: bool) -> std::io::Result<serde_json::Value> {
    PREVIEWS.store(u8::from(on), std::sync::atomic::Ordering::Relaxed);
    crate::theme::save("web_previews", serde_json::Value::Bool(on))
}

/// Ids being fetched or that failed lately (when).
static FAILED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static FETCHING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/Reze/youtube"))
}

fn valid(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The cached thumbnail's JPEG bytes, or `None` (and a fetch begins, which
/// asks the app to lay the note out again when it lands).
fn thumbnail(id: &str) -> Option<Vec<u8>> {
    let path = folder()?.join(smd_document::editing::youtube_thumbnail_file(id));
    if let Ok(bytes) = std::fs::read(&path) {
        if smd_document::editing::youtube_thumbnail_usable(&bytes) {
            return Some(bytes);
        }
    }
    fetch(id, path);
    None
}

fn fetch(id: &str, path: PathBuf) {
    if FAILED.lock().ok().and_then(|mut failed| failed.get_or_insert_with(HashMap::new).get(id).map(|when| when.elapsed().as_secs() < 60)) == Some(true) {
        return;
    }
    {
        let Ok(mut fetching) = FETCHING.lock() else { return };
        if fetching.iter().any(|busy| busy == id) {
            return;
        }
        fetching.push(id.to_owned());
    }
    let id = id.to_owned();
    let done = std::sync::Arc::new(Mutex::new(None::<bool>));
    let signal = done.clone();
    std::thread::spawn(move || {
        // --fail: a missing size (404) is no body; a 200 placeholder is
        // caught by the shared size check.
        let get = |url: &str| {
            std::process::Command::new("/usr/bin/curl")
                .args(["--silent", "--fail", "--location", "--proto", "=https", "--connect-timeout", "4", "--max-time", "10"])
                .args(["--max-filesize", "2000000", "--", url])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| output.stdout)
        };
        let output = smd_document::editing::youtube_best_thumbnail(&id, get);
        let saved = output.is_some_and(|output| {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
                // The 480×360 copy older versions kept.
                let _ = std::fs::remove_file(parent.join(format!("{id}.jpg")));
            }
            let partial = path.with_extension("part");
            std::fs::write(&partial, &output).is_ok() && std::fs::rename(&partial, &path).is_ok()
        });
        if !saved {
            if let Ok(mut failed) = FAILED.lock() {
                failed.get_or_insert_with(HashMap::new).insert(id.clone(), Instant::now());
            }
        }
        if let Ok(mut fetching) = FETCHING.lock() {
            fetching.retain(|busy| *busy != id);
        }
        *signal.lock().unwrap() = Some(saved);
    });
    watch(done);
}

pub fn watch(done: std::sync::Arc<Mutex<Option<bool>>>) {
    let block = block2::RcBlock::new(move |timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
        let Some(saved) = *done.lock().unwrap() else { return };
        unsafe { timer.as_ref().invalidate() };
        if saved {
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                if let Some(delegate) = objc2_app_kit::NSApplication::sharedApplication(mtm).delegate() {
                    let _: () = unsafe { objc2::msg_send![&*delegate, youtubeArrived: None::<&objc2::runtime::AnyObject>] };
                }
            }
        }
    });
    unsafe {
        objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, true, &block);
    }
}

/// The card for video `id` titled `title`: 16:9, as wide as `room` up to
/// the shared cap (the view's zoom magnifies it with the page).
pub fn card(id: &str, title: &str, room: f64) -> Option<Retained<NSAttributedString>> {
    if !valid(id) {
        return None;
    }
    let (width, height) = smd_document::editing::youtube_card_size(room, 1.0);
    let (width, height) = (width.floor(), height.floor());
    let scale = width / SIZE.0;
    let title: String = if title.chars().count() > 44 { title.chars().take(43).collect::<String>().trim_end().to_owned() + "…" } else { title.to_owned() };
    let title = if title.trim().is_empty() || title == "YouTube video" { "YouTube".to_owned() } else { title.trim().to_owned() };
    let previews = web_previews();
    let picture = if previews { thumbnail(id) } else { None }
        .and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&bytes)));
    let id = id.to_owned();
    Some(crate::steps::picture(NSSize::new(width, height), 0.0, move || {
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height));
        let radius = 18.0 * scale;
        objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, radius, radius).addClip();
        match &picture {
            Some(image) => {
                // Fill the card with the thumbnail's 16:9 part: a 4:3
                // one loses its letterbox bars.
                let size = image.size();
                let (x, y, w, h) = smd_document::editing::youtube_thumbnail_crop(size.width.max(1.0) as u32, size.height.max(1.0) as u32);
                // AppKit's image space starts at the bottom; the crop is centred, so alike.
                let from = NSRect::new(NSPoint::new(f64::from(x), f64::from(y)), NSSize::new(f64::from(w), f64::from(h)));
                #[allow(unused_unsafe)]
                unsafe { image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(bounds, from, NSCompositingOperation::SourceOver, 1.0, true, None) };
            }
            None => {
                NSColor::colorWithSRGBRed_green_blue_alpha(0x1f as f64 / 255.0, 0x22 as f64 / 255.0, 0x29 as f64 / 255.0, 1.0).setFill();
                NSBezierPath::fillRect(bounds);
                let grey = NSColor::colorWithSRGBRed_green_blue_alpha(0xaa as f64 / 255.0, 0xb0 as f64 / 255.0, 0xbd as f64 / 255.0, 1.0);
                let note = if previews { "Offline" } else { "Thumbnails off" };
                draw_text(&format!("{note} · youtu.be/{id}"), &manrope(17.0 * scale, 400.0), &grey, 24.0 * scale, height - 28.0 * scale, width - 48.0 * scale);
            }
        }
        let fade_top = NSColor::blackColor().colorWithAlphaComponent(0.62);
        let fade_end = NSColor::blackColor().colorWithAlphaComponent(0.0);
        if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &fade_top, &fade_end) {
            gradient.drawInRect_angle(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 92.0 * scale)), 90.0);
        }
        draw_text(&title, &manrope(24.0 * scale, 700.0), &NSColor::whiteColor(), 24.0 * scale, 36.0 * scale, width - 48.0 * scale);
        objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
        // The play button.
        let (cx, cy) = (width / 2.0, height / 2.0);
        let button = NSRect::new(NSPoint::new(cx - 34.0 * scale, cy - 24.0 * scale), NSSize::new(68.0 * scale, 48.0 * scale));
        NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.0, 0.2, 1.0).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(button, 13.0 * scale, 13.0 * scale).fill();
        let play = NSBezierPath::bezierPath();
        play.moveToPoint(NSPoint::new(cx - 9.0 * scale, cy - 12.0 * scale));
        play.lineToPoint(NSPoint::new(cx + 13.0 * scale, cy));
        play.lineToPoint(NSPoint::new(cx - 9.0 * scale, cy + 12.0 * scale));
        play.closePath();
        NSColor::whiteColor().setFill();
        play.fill();
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_previews_default_on_and_follow_the_saved_choice() {
        assert!(super::previews_in(&serde_json::json!({})));
        assert!(!super::previews_in(&serde_json::json!({ "web_previews": false })));
        assert!(super::previews_in(&serde_json::json!({ "web_previews": true })));
    }
}
