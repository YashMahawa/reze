//! Clipboard paste, after GTK's `editing.rs` (`paste`, `read_mime`,
//! `insert_image_bytes`, `fetch_youtube_title`): what a paste puts in the
//! note, chosen in GTK's order. Picture files first, then a raw clipboard
//! image, then words (a link or YouTube card, HTML as Markdown, LaTeX
//! repaired). The editor (`note_view`) stores and inserts; this module
//! only decides, so it can be tested without a window.
//!
//! What gpui 0.3.0's clipboard gives: `ClipboardEntry::String`, `Image`
//! (png, jpeg, webp, gif, svg, bmp, tiff, ico, pnm) and `ExternalPaths`.
//! It has no `text/html` entry on any platform, and on Linux (X11 and
//! Wayland) it never reads `text/uri-list`, so a file manager's copy only
//! arrives as its text: the paths (Nautilus) or `file://` URIs (Dolphin).
//! Those are read here as a file list when every line names a picture
//! file that exists.

use std::path::{Path, PathBuf};

use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat};

/// GTK's insert_files takes at most this many files at once.
const MAX_FILES: usize = 24;

/// What a paste puts in the note.
#[derive(Debug, PartialEq)]
pub enum Pasted {
    /// Picture files, inserted as a drop inserts them (`insert_files`).
    Files(Vec<PathBuf>),
    /// A clipboard image's own bytes, in the format the clipboard gave.
    Image { bytes: Vec<u8>, format: ImageFormat },
    /// Words, still to go through [`text_insert`].
    Text(String),
}

/// GTK keeps a GIF's (or WebP's) own bytes before a PNG or JPEG one.
fn rank(format: ImageFormat) -> u8 {
    match format {
        ImageFormat::Gif => 0,
        ImageFormat::Webp => 1,
        ImageFormat::Png => 2,
        ImageFormat::Jpeg => 3,
        _ => 4,
    }
}

/// Whether `path` names a picture a note can hold (by its extension).
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| reze_portable::asset_mime(extension).is_some())
}

/// What to paste from `item`, GTK's order: a list of picture files; an
/// image when there are no words; else the words. A file manager's copy
/// read as text (see the module notes) counts as files unless the caret
/// (after `before`) is in code. `is_file` says whether a path exists.
pub fn choose(item: &ClipboardItem, before: &str, is_file: impl Fn(&Path) -> bool) -> Option<Pasted> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut text = String::new();
    let mut image: Option<&Image> = None;
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(list) => paths.extend(list.paths().iter().cloned()),
            ClipboardEntry::String(string) => text.push_str(string.text()),
            ClipboardEntry::Image(candidate) => {
                if image.is_none_or(|kept| rank(candidate.format) < rank(kept.format)) {
                    image = Some(candidate);
                }
            }
        }
    }
    if !paths.is_empty() && paths.iter().all(|path| is_picture(path)) {
        paths.truncate(MAX_FILES);
        return Some(Pasted::Files(paths));
    }
    if text.is_empty() {
        if let Some(image) = image {
            return Some(Pasted::Image { bytes: image.bytes.clone(), format: image.format });
        }
        // Other files go in as their paths, one a line (gpui's own
        // `ClipboardItem::text` runs them together).
        if !paths.is_empty() {
            let lines: Vec<String> = paths.iter().map(|path| path.display().to_string()).collect();
            return Some(Pasted::Text(lines.join("\n")));
        }
        return None;
    }
    if !reze_document::editing::in_code(before) {
        // An SVG copied as text (Reze's "Copy as SVG", a drawing app) goes
        // in as a picture; inside code it stays as written.
        if is_svg(&text) {
            return Some(Pasted::Image { bytes: text.into_bytes(), format: ImageFormat::Svg });
        }
        if let Some(mut files) = text_file_list(&text).filter(|files| files.iter().all(|file| is_picture(file) && is_file(file.as_path()))) {
            files.truncate(MAX_FILES);
            return Some(Pasted::Files(files));
        }
    }
    Some(Pasted::Text(text))
}

/// Whether `text` is one whole SVG document.
fn is_svg(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim();
    (text.starts_with("<svg") || text.starts_with("<?xml")) && text.contains("<svg") && text.ends_with("</svg>")
}

/// The files a file manager's copy names as text: every non-empty line a
/// `file://` URI or an absolute path. `None` when any line is not.
pub fn text_file_list(text: &str) -> Option<Vec<PathBuf>> {
    let mut files = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let path = if let Some(rest) = line.strip_prefix("file://") {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            if !rest.starts_with('/') {
                return None;
            }
            let decoded = reze_document::links::percent_decode(rest)?;
            // `file:///C:/x.png` on Windows is `C:/x.png`.
            if cfg!(windows) && decoded.as_bytes().get(2) == Some(&b':') {
                PathBuf::from(&decoded[1..])
            } else {
                PathBuf::from(decoded)
            }
        } else if Path::new(line).is_absolute() {
            PathBuf::from(line)
        } else {
            return None;
        };
        files.push(path);
    }
    (!files.is_empty()).then_some(files)
}

/// The bytes and extension to keep a clipboard image under: GIF, WebP,
/// PNG and JPEG as they are (GTK's `read_mime` list), SVG as it is (the
/// store makes it inert), anything else (BMP from Windows) as PNG, as GTK
/// saves a texture. `None` when it can't be read.
pub fn image_file(bytes: Vec<u8>, format: ImageFormat) -> Option<(Vec<u8>, &'static str)> {
    match format {
        ImageFormat::Gif => Some((bytes, "gif")),
        ImageFormat::Webp => Some((bytes, "webp")),
        ImageFormat::Png => Some((bytes, "png")),
        ImageFormat::Jpeg => Some((bytes, "jpg")),
        ImageFormat::Svg => Some((bytes, "svg")),
        _ => to_png(&bytes).map(|png| (png, "png")),
    }
}

fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The stamp in a pasted or dropped picture's name, as GTK's `store`
/// writes it: `YYYYMMDD-HHMMSS`, local time.
pub fn asset_stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// The text a paste of `text` (and `html`, when the platform offers it)
/// inserts, GTK's order: a URL becomes a link or a YouTube card; HTML
/// outside code becomes Markdown unless it says no more than the text;
/// else the text, its LaTeX repaired when `autofix`. `None`: nothing.
pub fn text_insert(text: Option<&str>, html: Option<&str>, selection: &str, before: &str, cards: bool, autofix: bool) -> Option<String> {
    let insert = if let Some(link) = text.and_then(|text| reze_document::editing::paste_text(text, selection, before, cards)) {
        link
    } else if let Some(markdown) = html
        .filter(|_| !reze_document::editing::in_code(before))
        .map(reze_document::editing::html_to_markdown)
        .filter(|markdown| !markdown.is_empty() && !text.is_some_and(|text| text.trim() == markdown))
    {
        markdown
    } else if let Some(text) = text {
        if autofix {
            reze_document::repair::repair_pasted(text, before)
        } else {
            text.to_owned()
        }
    } else {
        return None;
    };
    Some(insert.replace("\r\n", "\n"))
}

/// The start of a pasted YouTube card before its title is known.
const UNTITLED_CARD: &str = "[![YouTube video](";

/// Whether `insert` is a freshly pasted YouTube card (a block of its own
/// whose title is then fetched).
pub fn is_card(insert: &str) -> bool {
    insert.starts_with(UNTITLED_CARD)
}

/// The video address a card links to.
pub fn card_url(card: &str) -> Option<&str> {
    card.rsplit_once("](").map(|(_, url)| url.trim_end_matches(')'))
}

/// YouTube's oEmbed address for `url` (the URL escaped as glib's
/// `Uri::escape_string(url, None, false)` does in GTK).
pub fn oembed_endpoint(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len() * 3);
    for byte in url.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            escaped.push(byte as char);
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("https://www.youtube.com/oembed?format=json&url={escaped}")
}

/// The title in an oEmbed reply.
pub fn oembed_title(body: &[u8]) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let title = json.get("title")?.as_str()?.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// The video's title from YouTube. Blocks: run it on a worker.
pub fn fetch_title(url: &str) -> Option<String> {
    let body = crate::http::get(&oembed_endpoint(url), 64 * 1024, 10, "application/json")?;
    oembed_title(&body)
}

/// `card` with `title` in place of the generic one; `None` when that
/// changes nothing.
pub fn titled_card(card: &str, title: &str) -> Option<String> {
    reze_document::editing::youtube_markdown(card_url(card)?, title).filter(|titled| titled != card)
}

/// Where `card` still stands unchanged: at `at`, where it was pasted, or,
/// when edits before it moved it, at its one place in `text`. `None` when
/// it was edited or removed (or now appears more than once), so the title
/// never overwrites the user's own words.
pub fn card_at(text: &str, at: usize, card: &str) -> Option<usize> {
    if text.get(at..at + card.len()) == Some(card) {
        return Some(at);
    }
    let mut found = text.match_indices(card).map(|(index, _)| index);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// `offset` after `old_len` bytes at `at` became `new_len` bytes: behind
/// the change it stays, past it it moves, inside it goes to its end.
pub fn shift(offset: usize, at: usize, old_len: usize, new_len: usize) -> usize {
    if offset <= at {
        offset
    } else if offset >= at + old_len {
        offset - old_len + new_len
    } else {
        at + new_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ClipboardString, ExternalPaths};

    fn image(format: ImageFormat) -> ClipboardEntry {
        ClipboardEntry::Image(Image { format, bytes: vec![rank(format)], id: 0 })
    }

    fn paths(list: &[&str]) -> ClipboardEntry {
        ClipboardEntry::ExternalPaths(ExternalPaths(list.iter().map(PathBuf::from).collect()))
    }

    fn text(words: &str) -> ClipboardEntry {
        ClipboardEntry::String(ClipboardString::new(words.to_owned()))
    }

    #[test]
    fn svg_text_pastes_as_a_picture_except_in_code() {
        let svg = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>\n";
        let item = ClipboardItem { entries: vec![text(svg)] };
        let picture = Some(Pasted::Image { bytes: svg.as_bytes().to_vec(), format: ImageFormat::Svg });
        assert_eq!(choose(&item, "", |_| false), picture);
        assert_eq!(choose(&item, "```svg\n", |_| false), Some(Pasted::Text(svg.to_owned())));
        let words = ClipboardItem { entries: vec![text("<svg> starts an SVG")] };
        assert_eq!(choose(&words, "", |_| false), Some(Pasted::Text("<svg> starts an SVG".to_owned())));
    }

    fn item(entries: Vec<ClipboardEntry>) -> ClipboardItem {
        ClipboardItem { entries }
    }

    fn exists(_: &Path) -> bool {
        true
    }

    #[test]
    fn picture_files_come_first() {
        let pasted = choose(&item(vec![text("/a/b.png"), paths(&["/a/b.png", "/a/c.JPG"])]), "", exists);
        assert_eq!(pasted, Some(Pasted::Files(vec!["/a/b.png".into(), "/a/c.JPG".into()])));
    }

    #[test]
    fn a_list_with_other_files_is_its_words() {
        let pasted = choose(&item(vec![paths(&["/a/b.png", "/a/notes.pdf"])]), "", exists);
        assert_eq!(pasted, Some(Pasted::Text("/a/b.png\n/a/notes.pdf".into())));
        let pasted = choose(&item(vec![text("words"), paths(&["/a/notes.pdf"])]), "", exists);
        assert_eq!(pasted, Some(Pasted::Text("words".into())));
    }

    #[test]
    fn at_most_24_files() {
        let many: Vec<String> = (0..30).map(|n| format!("/p/{n}.png")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let Some(Pasted::Files(files)) = choose(&item(vec![paths(&many)]), "", exists) else { panic!() };
        assert_eq!(files.len(), 24);
    }

    #[test]
    fn an_image_only_without_words() {
        let pasted = choose(&item(vec![image(ImageFormat::Png)]), "", exists);
        assert_eq!(pasted, Some(Pasted::Image { bytes: vec![2], format: ImageFormat::Png }));
        let pasted = choose(&item(vec![image(ImageFormat::Png), text("caption")]), "", exists);
        assert_eq!(pasted, Some(Pasted::Text("caption".into())));
    }

    #[test]
    fn gif_and_webp_beat_png_and_jpeg() {
        let pasted = choose(&item(vec![image(ImageFormat::Jpeg), image(ImageFormat::Png), image(ImageFormat::Gif)]), "", exists);
        assert!(matches!(pasted, Some(Pasted::Image { format: ImageFormat::Gif, .. })));
        let pasted = choose(&item(vec![image(ImageFormat::Bmp), image(ImageFormat::Jpeg)]), "", exists);
        assert!(matches!(pasted, Some(Pasted::Image { format: ImageFormat::Jpeg, .. })));
    }

    #[test]
    fn an_empty_clipboard_pastes_nothing() {
        assert_eq!(choose(&item(Vec::new()), "", exists), None);
        assert_eq!(choose(&item(vec![text("")]), "", exists), None);
    }

    // Absolute paths here are Unix ones.
    #[cfg(unix)]
    #[test]
    fn a_file_managers_text_is_a_file_list() {
        let copied = "file:///home/me/My%20Pics/a.png\nfile:///home/me/b.gif\n";
        let pasted = choose(&item(vec![text(copied)]), "", exists);
        assert_eq!(pasted, Some(Pasted::Files(vec!["/home/me/My Pics/a.png".into(), "/home/me/b.gif".into()])));
        let pasted = choose(&item(vec![text("/home/me/a.png")]), "", exists);
        assert_eq!(pasted, Some(Pasted::Files(vec!["/home/me/a.png".into()])));
        // Missing files, other kinds of file, and code stay words.
        assert_eq!(choose(&item(vec![text("/home/me/a.png")]), "", |_| false), Some(Pasted::Text("/home/me/a.png".into())));
        assert_eq!(choose(&item(vec![text("/home/me/a.txt")]), "", exists), Some(Pasted::Text("/home/me/a.txt".into())));
        assert_eq!(choose(&item(vec![text("/home/me/a.png")]), "```\n", exists), Some(Pasted::Text("/home/me/a.png".into())));
    }

    // Absolute paths here are Unix ones.
    #[cfg(unix)]
    #[test]
    fn text_file_lists() {
        assert_eq!(text_file_list("file://localhost/x/y.png"), Some(vec!["/x/y.png".into()]));
        assert_eq!(text_file_list("/x/y.png\nsome words"), None);
        assert_eq!(text_file_list("file://host/x.png"), None);
        assert_eq!(text_file_list("relative/y.png"), None);
        assert_eq!(text_file_list("  \n"), None);
        assert_eq!(text_file_list("https://example.com/y.png"), None);
    }

    #[test]
    fn pictures_by_extension() {
        for name in ["a.png", "b.JPEG", "c.jpg", "d.gif", "e.webp", "f.svg", "g.avif"] {
            assert!(is_picture(Path::new(name)), "{name}");
        }
        for name in ["png", "a.bmp", "a.pdf", "a.md"] {
            assert!(!is_picture(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn image_files_keep_their_own_bytes() {
        assert_eq!(image_file(vec![1], ImageFormat::Gif), Some((vec![1], "gif")));
        assert_eq!(image_file(vec![1], ImageFormat::Webp), Some((vec![1], "webp")));
        assert_eq!(image_file(vec![1], ImageFormat::Png), Some((vec![1], "png")));
        assert_eq!(image_file(vec![1], ImageFormat::Jpeg), Some((vec![1], "jpg")));
        assert_eq!(image_file(vec![1], ImageFormat::Svg), Some((vec![1], "svg")));
        assert_eq!(image_file(vec![1, 2, 3], ImageFormat::Bmp), None);
    }

    #[test]
    fn a_bmp_becomes_png() {
        let mut bmp = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(2, 2).write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
        let (png, extension) = image_file(bmp.into_inner(), ImageFormat::Bmp).unwrap();
        assert_eq!(extension, "png");
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn pasted_pictures_are_named_as_gtk_names_them() {
        let stamp = asset_stamp();
        assert_eq!(stamp.len(), 15);
        assert_eq!(stamp.as_bytes()[8], b'-');
        assert!(stamp.chars().filter(|c| *c != '-').all(|c| c.is_ascii_digit()));
        let name = reze_document::editing::asset_file_name("pasted", &stamp, "png");
        assert_eq!(name, format!("pasted-{stamp}.png"));
    }

    #[test]
    fn text_goes_in_as_gtk_puts_it() {
        let url = "https://example.com/page";
        assert_eq!(text_insert(Some(url), None, "words", "", true, true).as_deref(), Some("[words](https://example.com/page)"));
        assert_eq!(text_insert(Some(url), None, "", "", true, true).as_deref(), Some("<https://example.com/page>"));
        assert_eq!(text_insert(Some("a\r\nb"), None, "", "", true, false).as_deref(), Some("a\nb"));
        assert_eq!(text_insert(None, None, "", "", true, true), None);
    }

    #[test]
    fn html_becomes_markdown_unless_it_adds_nothing() {
        let html = "<p>Hello <b>bold</b></p>";
        let markdown = reze_document::editing::html_to_markdown(html);
        assert_ne!(markdown, "Hello bold");
        assert_eq!(text_insert(Some("Hello bold"), Some(html), "", "", true, false), Some(markdown.clone()));
        assert_eq!(text_insert(None, Some(html), "", "", true, false), Some(markdown));
        // In code, the words stay as they are.
        assert_eq!(text_insert(Some("Hello bold"), Some(html), "", "```\n", true, false).as_deref(), Some("Hello bold"));
        // HTML that says only the words is the words.
        assert_eq!(text_insert(Some("plain"), Some("<span>plain</span>"), "", "", true, false).as_deref(), Some("plain"));
    }

    #[test]
    fn youtube_links_become_cards() {
        let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let card = text_insert(Some(url), None, "", "", true, true).unwrap();
        assert!(is_card(&card), "{card}");
        assert_eq!(card_url(&card), Some(url));
        let plain = text_insert(Some(url), None, "", "", false, true).unwrap();
        assert!(!is_card(&plain));
        assert!(!is_card("<https://example.com>"));
        let titled = titled_card(&card, "Never Gonna [Give] You Up").unwrap();
        assert!(titled.starts_with("[![Never Gonna \\[Give\\] You Up]("), "{titled}");
        assert_eq!(card_url(&titled), Some(url));
        assert!(!is_card(&titled));
        assert_eq!(titled_card(&card, "  "), None);
    }

    #[test]
    fn oembed_requests_and_replies() {
        assert_eq!(
            oembed_endpoint("https://youtu.be/dQw4w9WgXcQ?t=1"),
            "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fyoutu.be%2FdQw4w9WgXcQ%3Ft%3D1"
        );
        assert_eq!(oembed_title(br#"{"title":" A video ","author_name":"x"}"#).as_deref(), Some("A video"));
        assert_eq!(oembed_title(br#"{"title":""}"#), None);
        assert_eq!(oembed_title(b"<html>"), None);
    }

    #[test]
    fn the_title_goes_only_where_the_card_is_unchanged() {
        let card = "[![YouTube video](t)](u)";
        let text = format!("intro\n\n{card}\n");
        assert_eq!(card_at(&text, 7, card), Some(7));
        // Typing above moved it: found at its one place.
        let moved = format!("more intro\n\n{card}\n");
        assert_eq!(card_at(&moved, 7, card), Some(12));
        // Edited, removed, or now twice: left alone.
        assert_eq!(card_at("intro\n\n[![YouTube video](t)](u2)\n", 7, card), None);
        assert_eq!(card_at("intro\n", 7, card), None);
        assert_eq!(card_at(&format!("{card}\n{card}"), 3, card), None);
        // An offset past the end, or not on a character boundary.
        assert_eq!(card_at("é", 1, card), None);
    }

    #[test]
    fn offsets_follow_the_title() {
        assert_eq!(shift(3, 5, 10, 14), 3);
        assert_eq!(shift(5, 5, 10, 14), 5);
        assert_eq!(shift(8, 5, 10, 14), 19);
        assert_eq!(shift(15, 5, 10, 14), 19);
        assert_eq!(shift(20, 5, 10, 14), 24);
    }
}
