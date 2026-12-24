//! YouTube cards in Read and Live, as GTK and the AppKit app draw them: a
//! thumbnail image (`![title](https://img.youtube.com/vi/…)`) becomes the
//! video's best thumbnail filling a 16:9 card with rounded corners, a fade
//! with the title along the top and YouTube's red play button in the
//! middle. Thumbnails are fetched once into the shared cache on a
//! worker thread; offline, or with web previews off, the card says so.
//! The card is drawn as an SVG and rasterised like any figure.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::render_cache::Png;

/// GTK's card grid: 640 by 360, an 18-point radius.
const SIZE: (f64, f64) = (640.0, 360.0);

/// The settings key for Writing › Load web previews (GTK's ini key on
/// Linux; the AppKit app's own name on macOS).
pub const PREVIEWS: &str = if cfg!(target_os = "macos") { "web_previews" } else { "webPreviews" };

pub fn web_previews() -> bool {
    crate::settings::flag(PREVIEWS, true)
}

static LANDED: AtomicU64 = AtomicU64::new(0);
static FAILED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static FETCHING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Something fetched from the web arrived (a web picture): lay out again.
pub fn arrived() {
    LANDED.fetch_add(1, Ordering::AcqRel);
}

/// Bumped when a thumbnail arrives, so open notes lay out again.
pub fn landed() -> u64 {
    LANDED.load(Ordering::Acquire)
}

/// The user's cache folder (`~/Library/Caches` on macOS, the XDG one elsewhere).
pub fn cache_root() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Reze/cache"));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Caches"));
    }
    Some(std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(".cache")))
}

/// The shared thumbnail cache: GTK's on Linux, the AppKit app's on macOS.
pub fn cache_folder() -> Option<PathBuf> {
    let root = cache_root()?;
    Some(if cfg!(target_os = "macos") { root.join("Reze/youtube") } else { root.join("reze/youtube") })
}

fn folder() -> Option<PathBuf> {
    cache_folder()
}

fn valid(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The cached thumbnail's bytes, or `None` (and a fetch begins).
fn thumbnail(id: &str) -> Option<Vec<u8>> {
    let path = folder()?.join(reze_document::editing::youtube_thumbnail_file(id));
    if let Ok(bytes) = std::fs::read(&path) {
        if reze_document::editing::youtube_thumbnail_usable(&bytes) {
            return Some(bytes);
        }
    }
    fetch(id, path);
    None
}

fn fetch(id: &str, path: PathBuf) {
    if FAILED
        .lock()
        .ok()
        .and_then(|mut failed| failed.get_or_insert_with(HashMap::new).get(id).map(|when| when.elapsed().as_secs() < 60))
        == Some(true)
    {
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
    std::thread::spawn(move || {
        let get = |url: &str| crate::http::get(url, 2_000_000, 10, "*/*");
        let output = reze_document::editing::youtube_best_thumbnail(&id, get);
        let saved = output.is_some_and(|output| {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let partial = path.with_extension("part");
            std::fs::write(&partial, &output).is_ok() && std::fs::rename(&partial, &path).is_ok()
        });
        if saved {
            LANDED.fetch_add(1, Ordering::AcqRel);
        } else if let Ok(mut failed) = FAILED.lock() {
            failed.get_or_insert_with(HashMap::new).insert(id.clone(), Instant::now());
        }
        if let Ok(mut fetching) = FETCHING.lock() {
            fetching.retain(|busy| *busy != id);
        }
    });
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The card's drawing for video `id` titled `title`, with its thumbnail
/// (JPEG bytes) when there is one.
pub fn card_svg(id: &str, title: &str, picture: Option<&[u8]>, previews: bool) -> String {
    use base64::Engine as _;
    let (width, height) = SIZE;
    let title: String = if title.chars().count() > 44 {
        title.chars().take(43).collect::<String>().trim_end().to_owned() + "…"
    } else {
        title.to_owned()
    };
    let title = if title.trim().is_empty() || title == "YouTube video" { "YouTube".to_owned() } else { title.trim().to_owned() };
    let backdrop = match picture {
        // Fill the card with the thumbnail's 16:9 part: a 4:3 one loses
        // its letterbox bars.
        Some(bytes) => format!(
            r#"<image x="0" y="0" width="{width}" height="{height}" preserveAspectRatio="xMidYMid slice" href="data:image/jpeg;base64,{}"/>"#,
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ),
        None => {
            let note = if previews { crate::i18n::tr("Offline") } else { crate::i18n::tr("Thumbnails off") };
            format!(
                r##"<rect width="{width}" height="{height}" fill="#1f2229"/><text x="24" y="{}" font-family="Manrope, sans-serif" font-size="17" fill="#aab0bd">{} · youtu.be/{}</text>"##,
                height - 28.0,
                note,
                escape(id)
            )
        }
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
<defs><clipPath id="card"><rect width="{width}" height="{height}" rx="18" ry="18"/></clipPath>
<linearGradient id="fade" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#000" stop-opacity="0.62"/><stop offset="1" stop-color="#000" stop-opacity="0"/></linearGradient></defs>
<g clip-path="url(#card)">{backdrop}<rect width="{width}" height="92" fill="url(#fade)"/>
<text x="24" y="44" font-family="Manrope, sans-serif" font-size="24" font-weight="700" fill="#fff">{}</text></g>
<rect x="{}" y="{}" width="68" height="48" rx="13" ry="13" fill="#ff0033"/>
<path d="M {} {} L {} {} L {} {} Z" fill="#fff"/>
</svg>"##,
        escape(&title),
        width / 2.0 - 34.0,
        height / 2.0 - 24.0,
        width / 2.0 - 9.0,
        height / 2.0 - 12.0,
        width / 2.0 + 13.0,
        height / 2.0,
        width / 2.0 - 9.0,
        height / 2.0 + 12.0,
    )
}

/// How much larger than the screen's 100% the reading text is set.
fn reading_zoom(text_percent: f64, system_scale: f64) -> f64 {
    (text_percent / 100.0 * system_scale).clamp(0.25, 4.0)
}

thread_local! {
    static CARDS: std::cell::RefCell<HashMap<(String, String, bool, bool), Arc<Png>>> = std::cell::RefCell::new(HashMap::new());
}

/// The card for a thumbnail target, when it is one and cards are on: its
/// picture and natural size.
pub fn card(target: &str, title: &str) -> Option<(Arc<Png>, (f32, f32))> {
    let id = reze_document::editing::youtube_thumbnail_id(target)?;
    if !valid(id) || !crate::settings::youtube_cards() {
        return None;
    }
    let previews = web_previews();
    let picture = if previews { thumbnail(id) } else { None };
    let key = (id.to_owned(), title.to_owned(), picture.is_some(), previews);
    let png = CARDS.with(|cards| {
        if let Some(found) = cards.borrow().get(&key) {
            return Some(found.clone());
        }
        let svg = card_svg(id, title, picture.as_deref(), previews);
        let png = Arc::new(crate::render_cache::svg_png(&svg, SIZE, 2.0)?);
        let mut cards = cards.borrow_mut();
        if cards.len() > 64 {
            cards.clear();
        }
        cards.insert(key, png.clone());
        Some(png)
    })?;
    // The widest a card gets follows Text size (GTK's `reading_zoom`).
    let zoom = reading_zoom(crate::reading::text_percent(), crate::theme::system_text_scale());
    let (width, height) = reze_document::editing::youtube_card_size(f64::INFINITY, zoom);
    Some((png, (width as f32, height as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_grow_with_the_text_size() {
        assert_eq!(reading_zoom(100.0, 1.0), 1.0);
        assert_eq!(reading_zoom(150.0, 1.0), 1.5);
        assert_eq!(reading_zoom(1000.0, 2.0), 4.0);
    }

    #[test]
    fn card_draws_offline_and_with_a_thumbnail() {
        let offline = card_svg("dQw4w9WgXcQ", "A <video>", None, true);
        assert!(offline.contains("Offline · youtu.be/dQw4w9WgXcQ"));
        assert!(offline.contains("A &lt;video&gt;"));
        assert!(crate::render_cache::svg_png(&offline, SIZE, 1.0).is_some());
        let off = card_svg("dQw4w9WgXcQ", "", None, false);
        assert!(off.contains("Thumbnails off") && off.contains(">YouTube<"));
    }
}

pub fn pending() -> bool {
    FETCHING.lock().is_ok_and(|files| !files.is_empty())
}
