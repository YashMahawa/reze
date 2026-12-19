//! Pictures linked from the web (`![…](https://…)`), as GTK shows them:
//! with Writing › Show web images on (the default), each is fetched once
//! with curl into the shared cache (`smd_portable::web_image_dir`) and then
//! drawn like a local picture; meanwhile, when it fails or with the setting
//! off, a card shows its description and the site. Nothing else is fetched.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::render_cache::Png;

pub fn enabled() -> bool {
    crate::settings::flag("webImages", true)
}

/// System curl with no user options or URL globs, HTTPS only (the AppKit
/// and Windows apps' flags).
fn fetch(url: &str) -> Option<Vec<u8>> {
    let output = std::process::Command::new(if cfg!(target_os = "macos") { "/usr/bin/curl" } else { "curl" })
        .args(["--disable", "--globoff", "--silent", "--fail", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-filesize", "26214400", "--max-time", "20", "--location", "--max-redirs", "3", "--", url])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

/// What a web picture shows now: the cached file, or a card to draw.
pub enum Shown {
    File(PathBuf),
    Card(Arc<Png>, (f32, f32)),
}

thread_local! {
    static CARDS: std::cell::RefCell<HashMap<(String, String, bool, [u8; 9]), Arc<Png>>> = std::cell::RefCell::new(HashMap::new());
}

/// The picture for `target` when it is a web address, else `None`.
pub fn shown(target: &str, alt: &str, palette: &crate::palette::Palette, em: f32) -> Option<Shown> {
    let url = smd_portable::web_image_url(target)?;
    let dir = smd_portable::web_image_dir()?;
    let failed = match smd_portable::request_web_image(dir, &url, enabled(), |job| {
        std::thread::spawn(move || {
            job.run(fetch);
            crate::youtube::arrived();
        });
    }) {
        smd_portable::WebImage::Cached(path) => return Some(Shown::File(path)),
        smd_portable::WebImage::Placeholder { failed } => failed,
    };
    let width = 640.0;
    let hex = |color| {
        let [r, g, b] = crate::palette::Palette::bytes(color);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let colors = {
        let [a, b, c] = [palette.surface_high, palette.text, palette.muted].map(crate::palette::Palette::bytes);
        [a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]]
    };
    let key = (url.clone(), alt.to_owned(), failed, colors);
    let card = smd_portable::web_image_card_text(&url, alt, failed, crate::i18n::tr("Image could not be loaded"));
    let svg = smd_portable::web_image_card(&card, width, f64::from(em), &hex(palette.surface_high), &hex(palette.text), &hex(palette.muted));
    let size = crate::render_cache::natural_size(&svg)?;
    let png = CARDS.with(|cards| {
        if let Some(found) = cards.borrow().get(&key) {
            return Some(found.clone());
        }
        let png = Arc::new(crate::render_cache::svg_png(&svg, size, 2.0)?);
        let mut cards = cards.borrow_mut();
        if cards.len() > 128 {
            cards.clear();
        }
        cards.insert(key, png.clone());
        Some(png)
    })?;
    Some(Shown::Card(png, (size.0 as f32, size.1 as f32)))
}
