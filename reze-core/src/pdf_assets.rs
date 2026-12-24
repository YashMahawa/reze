//! Bound Android's staging-directory import before allocating image/font bytes.
use anyhow::{bail, Context, Result};
use std::{collections::{HashMap, HashSet}, fs, io::Read, path::{Component, Path, PathBuf}};

/// The pictures `markdown` shows and the fonts staged in `directory`, read
/// from `directory`. A picture is found at its target's relative path there
/// (`assets/x.png` under `assets/`, as Reze names pictures; `?query` and
/// `#fragment` ignored, percent escapes tried decoded too) and keyed by the
/// target as written, which is how the typesetter looks it up. Fonts are the
/// font files directly in `directory`. A target that is absolute, climbs out
/// with `..`, or passes through a link is skipped (the export then names it).
pub fn load_referenced_assets(markdown: &str, directory: &Path) -> Result<HashMap<String, Vec<u8>>> {
    let referenced: HashSet<_> = crate::image_sources(markdown).into_iter().collect();
    let mut assets = HashMap::new();
    let mut total = 0usize;
    let read = |name: &str, path: &Path, font: bool, total: &mut usize| -> Result<Vec<u8>> {
        // Staging assets must be regular local files, never links to unrelated
        // storage. Inspect limits before allocating, then bound the actual read
        // too in case a file grows after its metadata was observed.
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() { bail!("PDF asset is not a regular file: {name}"); }
        let limit = if font { 20_000_000 } else { crate::portable::MAX_IMAGE };
        let size = meta.len();
        if size > limit as u64 { bail!("PDF asset exceeds its supported size: {name}"); }
        let remaining = crate::portable::MAX_FILE.saturating_sub(*total);
        if size > remaining as u64 { bail!("PDF assets exceed the 120 MB memory budget"); }
        let mut bytes = Vec::new();
        // The validated length is known: reserve once rather than repeatedly
        // growing/copying a large asset on memory-constrained Android devices.
        bytes.try_reserve_exact(size as usize)
            .with_context(|| format!("Not enough memory for PDF asset: {name}"))?;
        fs::File::open(path).with_context(|| format!("Cannot open PDF asset: {name}"))?
            .take(limit.min(remaining) as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit || bytes.len() > remaining { bail!("PDF asset grew beyond its memory budget: {name}"); }
        *total += bytes.len();
        Ok(bytes)
    };
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !crate::is_font_asset(&name) { continue; }
        let bytes = read(&name, &entry.path(), true, &mut total)?;
        assets.insert(name, bytes);
    }
    for source in referenced {
        if assets.contains_key(&source) || crate::is_font_asset(&source) { continue; }
        let Some(path) = staged_picture(directory, &source) else { continue };
        let bytes = read(&source, &path, false, &mut total)?;
        assets.insert(source, bytes);
    }
    Ok(assets)
}

/// What one PDF may hold: a portable note's own limits.
pub const MAX_PICTURES: usize = 512;
pub const MAX_PICTURE_BYTES: usize = 75_000_000;

/// A typed error, so an app can show it in its own language.
#[derive(Debug)]
pub struct TooManyPictures;

impl std::fmt::Display for TooManyPictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The export contains too many images or exceeds the image size budget.")
    }
}

impl std::error::Error for TooManyPictures {}

fn within_budget(count: usize, total: usize) -> Result<()> {
    if count > MAX_PICTURES || total > MAX_PICTURE_BYTES { return Err(TooManyPictures.into()); }
    Ok(())
}

/// The PDF of a note, for every app (GPUI on Linux, macOS and Windows; Android
/// through JNI): its pictures are gathered here, then typeset. `assets` holds
/// fonts and pictures already read; `picture` reads one more by the target the
/// note shows it with (a linked file, a held picture, a web picture's cached
/// copy), or gives `None`. `data:` pictures are decoded here. `cancelled` is
/// asked between pictures and before typesetting.
pub fn export_note(
    markdown: &str,
    options: &crate::PdfOptions,
    mut assets: HashMap<String, Vec<u8>>,
    picture: &mut dyn FnMut(&str) -> Result<Option<Vec<u8>>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    let markdown = gather_pictures(markdown, &mut assets, picture, cancelled)?;
    if cancelled() { bail!("PDF export canceled."); }
    crate::export(&markdown, options, &assets)
}

/// `markdown` with its `data:` URL and web pictures pointed at flat asset
/// names, and the bytes of every picture `picture` can read in `assets`, so
/// the typesetter finds them all alike. A picture that cannot be used keeps
/// its target and the export names it.
fn gather_pictures(
    markdown: &str,
    assets: &mut HashMap<String, Vec<u8>>,
    picture: &mut dyn FnMut(&str) -> Result<Option<Vec<u8>>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<String> {
    let mut count = assets.keys().filter(|name| !crate::is_font_asset(name)).count();
    let mut total: usize = assets.iter().filter(|(name, _)| !crate::is_font_asset(name)).map(|(_, bytes)| bytes.len()).sum();
    let mut read = |source: &str| -> Result<Option<Vec<u8>>> {
        if cancelled() { bail!("PDF export canceled."); }
        let bytes = if is_data_url(source) { crate::portable::image_bytes(source).ok().map(|(_, bytes)| bytes) } else { picture(source)? };
        if let Some(bytes) = &bytes {
            count += 1;
            total += bytes.len();
            within_budget(count, total)?;
        }
        Ok(bytes)
    };
    let mut named = HashMap::<String, Option<String>>::new();
    let mut next = 0usize;
    let rewritten = reze_document::images::rewrite_images(markdown, |image| -> Result<Option<String>> {
        let source = image.target.as_str();
        if assets.contains_key(source) || !(is_data_url(source) || reze_portable::web_image_url(source).is_some()) { return Ok(None); }
        if let Some(name) = named.get(source) { return Ok(name.clone()); }
        let name = match read(source)? {
            None => None,
            Some(bytes) => {
                let extension = match crate::portable::sniff_image(&bytes) {
                    Some("image/jpeg") => "jpg",
                    Some("image/png") => "png",
                    Some("image/gif") => "gif",
                    Some("image/webp") => "webp",
                    Some("image/avif") => "avif",
                    _ => "svg",
                };
                let name = loop {
                    next += 1;
                    let name = format!("inline-picture-{next}.{extension}");
                    if !assets.contains_key(&name) { break name; }
                };
                assets.insert(name.clone(), bytes);
                Some(name)
            }
        };
        named.insert(source.to_owned(), name.clone());
        Ok(name)
    })?;
    // The rest keep the targets they are written with.
    let mut missing = HashSet::new();
    for source in crate::image_sources(&rewritten) {
        if assets.contains_key(&source) || named.contains_key(&source) || crate::is_font_asset(&source) || !missing.insert(source.clone()) { continue; }
        if let Some(bytes) = read(&source)? { assets.insert(source, bytes); }
    }
    Ok(rewritten)
}

fn is_data_url(source: &str) -> bool {
    source.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("data:"))
}

/// A web picture's copy in the cache `folder`, if it is there.
pub fn cached_web_picture(folder: &Path, source: &str) -> Option<Vec<u8>> {
    let path = reze_portable::cached_web_image(folder, &reze_portable::web_image_url(source)?)?;
    fs::read(path).ok().filter(|bytes| bytes.len() <= crate::portable::MAX_IMAGE)
}

/// Where the picture `source` is staged under `directory`: a relative path
/// of plain parts, none of them a link.
fn staged_picture(directory: &Path, source: &str) -> Option<PathBuf> {
    if source.starts_with("data:") || source.contains("://") || source.starts_with("//") {
        return None;
    }
    let plain = source.split(['?', '#']).next().unwrap_or(source);
    let decoded = reze_document::links::percent_decode(plain);
    for candidate in [Some(plain.to_owned()), decoded].into_iter().flatten() {
        let relative = Path::new(&candidate);
        if relative.as_os_str().is_empty() { continue; }
        let mut path = directory.to_path_buf();
        let mut safe = true;
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    path.push(part);
                    // No link anywhere along the way, the file itself included.
                    if fs::symlink_metadata(&path).map_or(true, |meta| meta.file_type().is_symlink()) {
                        safe = false;
                        break;
                    }
                }
                _ => { safe = false; break; }
            }
        }
        if safe && path != directory { return Some(path); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Android stages a note's pictures under their `assets/…` names: the
    /// export finds them there, for every way a note shows a picture.
    #[test]
    fn staged_pictures_are_found_by_their_assets_paths() {
        let dir = std::env::temp_dir().join(format!("reze-pdf-staged-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";
        for name in ["a", "b c", "wiki", "html", "json"] {
            fs::write(dir.join(format!("assets/{name}.svg")), svg).unwrap();
        }
        fs::write(dir.join("outside.svg"), svg).unwrap();
        let note = concat!(
            "![a](assets/a.svg) ![b](assets/b%20c.svg?x=1) ![[assets/wiki.svg]] <img src=\"assets/html.svg\">\n\n",
            "```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/json.svg\"},{\"label\":\"B\",\"description\":\"b\"}]}\n```\n\n",
            "![up](assets/../outside.svg) ![abs](/etc/hostname)\n",
        );
        let assets = load_referenced_assets(note, &dir).unwrap();
        let mut keys: Vec<_> = assets.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["assets/a.svg", "assets/b%20c.svg?x=1", "assets/html.svg", "assets/json.svg", "assets/wiki.svg"]);
        let shown = &note[..note.find("![up]").unwrap()];
        let pdf = crate::export(shown, &crate::PdfOptions::default(), &assets).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("outside.svg"), dir.join("assets/link.svg")).unwrap();
            assert!(load_referenced_assets("![l](assets/link.svg)", &dir).unwrap().is_empty());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A note's `data:` pictures (Markdown, HTML and repeated) and cached web
    /// pictures export; an unusable one keeps its link and the error stays short.
    #[test]
    fn inline_and_cached_web_pictures_export() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==").unwrap();
        let data = format!("data:image/png;base64,{}", STANDARD.encode(&png));
        let dir = std::env::temp_dir().join(format!("reze-pdf-web-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let url = "https://example.org/pdf-test.png";
        fs::write(dir.join(reze_portable::web_image_key(url)).with_extension("png"), &png).unwrap();
        let note = format!("![x]({data})\n\n<img src=\"{data}\">\n\n![w](http://example.org/pdf-test.png)\n\n![missing](https://example.org/other.png)\n");
        let mut assets = HashMap::new();
        let rewritten = gather_pictures(&note, &mut assets, &mut |source| Ok(cached_web_picture(&dir, source)), &|| false).unwrap();
        assert!(!rewritten.contains("data:"));
        assert_eq!(rewritten.matches("inline-picture-1.png").count(), 2);
        assert!(rewritten.contains("![w](inline-picture-2.png)"));
        assert!(rewritten.contains("https://example.org/other.png"));
        assert_eq!(assets.len(), 2);
        let shown = &rewritten[..rewritten.find("![missing]").unwrap()];
        let pdf = crate::export(shown, &crate::PdfOptions::default(), &assets).unwrap();
        assert!(pdf.starts_with(b"%PDF-") && pdf.windows(7).any(|w| w == b"/Image "  || w == b"/Image\n" || w == b"/Image/"));
        // Without the cache the web picture stays a link; an unsupported data: URL
        // stays too, and the error does not print the whole URL.
        let mut none = HashMap::new();
        let bad = format!("![b](data:text/plain;base64,{})\n", "QUJD".repeat(500));
        let kept = gather_pictures(&bad, &mut none, &mut |_| Ok(None), &|| false).unwrap();
        assert_eq!(kept, bad);
        let error = crate::export(&kept, &crate::PdfOptions::default(), &none).unwrap_err().to_string();
        assert!(error.contains("Image unavailable for PDF") && error.len() < 200, "{error}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn budget_matches_a_portable_note() {
        assert!(within_budget(512, 75_000_000).is_ok());
        assert!(within_budget(513, 10).is_err() && within_budget(5, 75_000_001).is_err());
    }

    /// What GPUI hands over (a reader callback) and what Android hands over
    /// (staged files) make the same PDF.
    #[test]
    fn staged_and_callback_pictures_make_the_same_pdf() {
        let dir = std::env::temp_dir().join(format!("reze-pdf-same-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40'><rect width='9' height='9'/></svg>".to_vec();
        fs::write(dir.join("assets/a.svg"), &svg).unwrap();
        let note = "# Same\n\n![a](assets/a.svg)\n\n```reze-steps\n{\"title\":\"T\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/a.svg\"},{\"label\":\"B\",\"description\":\"b\"}]}\n```\n";
        let options = crate::PdfOptions::default();
        let staged = load_referenced_assets(note, &dir).unwrap();
        let android = export_note(note, &options, staged, &mut |_| Ok(None), &|| false).unwrap();
        let mut reads = 0;
        let desktop = export_note(note, &options, HashMap::new(), &mut |source| { reads += 1; assert_eq!(source, "assets/a.svg"); Ok(Some(svg.clone())) }, &|| false).unwrap();
        assert_eq!(reads, 1);
        assert_eq!(android.len(), desktop.len());
        assert!(export_note(note, &options, HashMap::new(), &mut |_| Ok(None), &|| true).unwrap_err().to_string().contains("canceled"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
