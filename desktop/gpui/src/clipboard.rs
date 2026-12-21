//! Copies that other apps can paste. gpui 0.3.0's Wayland clipboard offers
//! only text MIME types and has no HTML entry, so on Linux Wayland the copy
//! is served here (through the compositor's data-control protocol) under its
//! real types. Elsewhere, X11 included, it goes through gpui.

use gpui::{App, ClipboardItem};

/// Whether copies are served here: Linux under Wayland.
pub fn served_here() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Puts `item` on the clipboard, with `html` beside its text where that can
/// be offered. `false`: nothing usable was copied.
#[must_use]
pub fn copy(item: ClipboardItem, html: Option<&str>, cx: &mut App) -> bool {
    #[cfg(target_os = "linux")]
    if served_here() {
        let offers = offers(&item, html);
        let png = offers.iter().find(|(mime, _)| *mime == "image/png").map(|(_, bytes)| bytes.clone());
        match serve(offers) {
            Ok(()) => return true,
            Err(error) => {
                log::warn!("Could not serve the Wayland clipboard: {error}");
                // A compositor without data-control (GNOME) still takes
                // gpui's text; a picture alone goes through `wl-copy`.
                if item.text().is_none() {
                    return png.is_some_and(|png| wl_copy_png(&png));
                }
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = html;
    cx.write_to_clipboard(item);
    true
}

/// The MIME types to offer and what each serves. Plain text comes first:
/// `wl-clipboard-rs` answers the other plain text names (`text/plain`,
/// `UTF8_STRING`, …) with the first textual type listed.
#[cfg(any(target_os = "linux", test))]
fn offers(item: &ClipboardItem, html: Option<&str>) -> Vec<(&'static str, Vec<u8>)> {
    let mut text = String::new();
    let mut images = Vec::new();
    for entry in item.entries() {
        match entry {
            gpui::ClipboardEntry::String(string) => text.push_str(string.text()),
            gpui::ClipboardEntry::Image(image) => images.push((image.format.mime_type(), image.bytes.clone())),
            gpui::ClipboardEntry::ExternalPaths(_) => {}
        }
    }
    let mut offers = Vec::new();
    if !text.is_empty() {
        offers.push(("text/plain;charset=utf-8", text.into_bytes()));
    }
    if let Some(html) = html {
        offers.push(("text/html", html.as_bytes().to_vec()));
    }
    offers.extend(images);
    offers
}

#[cfg(target_os = "linux")]
fn serve(offers: Vec<(&'static str, Vec<u8>)>) -> Result<(), wl_clipboard_rs::copy::Error> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
    let sources = offers
        .into_iter()
        .map(|(mime, bytes)| MimeSource { source: Source::Bytes(bytes.into_boxed_slice()), mime_type: MimeType::Specific(mime.to_owned()) })
        .collect();
    // Served from a background thread until something else is copied.
    Options::new().copy_multi(sources)
}

/// `wl-copy` (wl-clipboard) can set the selection without data-control. It
/// offers one type and leaves a process serving it.
#[cfg(target_os = "linux")]
fn wl_copy_png(png: &[u8]) -> bool {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let spawned = Command::new("wl-copy").args(["--type", "image/png"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = spawned else { return false };
    // Taking stdin closes it after the write, which `wl-copy` waits for.
    let written = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(png).is_ok());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        match child.try_wait() {
            Ok(Some(status)) => return written && status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Image, ImageFormat};

    fn types(item: &ClipboardItem, html: Option<&str>) -> Vec<&'static str> {
        offers(item, html).into_iter().map(|(mime, _)| mime).collect()
    }

    fn picture(format: ImageFormat) -> ClipboardItem {
        ClipboardItem::new_image(&Image::from_bytes(format, vec![1, 2, 3]))
    }

    #[test]
    fn pictures_go_under_their_own_types() {
        for (format, mime) in [(ImageFormat::Png, "image/png"), (ImageFormat::Jpeg, "image/jpeg"), (ImageFormat::Gif, "image/gif")] {
            assert_eq!(offers(&picture(format), None), vec![(mime, vec![1, 2, 3])]);
        }
    }

    #[test]
    fn svg_goes_as_text_and_as_a_picture() {
        let mut item = ClipboardItem::new_string("<svg/>".to_owned());
        item.entries.extend(picture(ImageFormat::Svg).entries);
        item.entries.extend(picture(ImageFormat::Png).entries);
        assert_eq!(types(&item, None), ["text/plain;charset=utf-8", "image/svg+xml", "image/png"]);
    }

    #[test]
    fn a_table_offers_markdown_before_html() {
        let item = ClipboardItem::new_string("| a |".to_owned());
        assert_eq!(
            offers(&item, Some("<table></table>")),
            vec![("text/plain;charset=utf-8", b"| a |".to_vec()), ("text/html", b"<table></table>".to_vec())]
        );
    }
}
