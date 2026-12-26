//! Exports without the app's window (0.8's `agent_exports.py`), by the
//! engine built into `reze`. Outputs are new files inside the roots.

use serde_json::{json, Value};
use reze_core::PdfOptions;
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::store::{self, Entry, Store};
use super::{Error, Result};

const MAX_PDF: usize = 250_000_000;
const PAGE_SIZES: [&str; 11] = ["a3", "a4", "a5", "a6", "iso-b4", "iso-b5", "iso-b6", "letter", "legal", "tabloid", "executive"];

fn bad(message: impl Into<String>) -> Error {
    Error::document(message)
}

/// The desktop's page controls, and nothing else.
pub fn pdf_options(value: Option<&Value>) -> Result<(PdfOptions, Value)> {
    let mut merged = serde_json::to_value(PdfOptions::default())?;
    if let Some(value) = value {
        let given = value.as_object().ok_or_else(|| bad("PDF options must be a JSON object"))?;
        for (key, value) in given {
            if merged.get(key).is_none() {
                return Err(bad(format!("Unsupported PDF option(s): {key}")));
            }
            merged[key] = value.clone();
        }
    }
    if !merged["pageSize"].as_str().is_some_and(|size| PAGE_SIZES.contains(&size)) {
        return Err(bad("pageSize must be a supported A, ISO B, Letter, Legal, Tabloid, or Executive size"));
    }
    for (key, low, high) in [("margin", 4.0, 60.0), ("fontSize", 5.0, 24.0), ("lineHeight", 0.9, 2.2), ("paragraphSpacing", 0.0, 3.0)] {
        if !merged[key].as_f64().is_some_and(|number| (low - 1e-6..=high + 1e-6).contains(&number)) {
            return Err(bad(format!("{key} must be between {low} and {high}")));
        }
    }
    if !merged["fontFamily"].as_str().is_some_and(|family| !family.trim().is_empty() && family.len() <= 120) {
        return Err(bad("fontFamily must be a non-empty name up to 120 characters"));
    }
    if !merged["pageNumbers"].is_boolean() || !merged["themed"].is_boolean() {
        return Err(bad("pageNumbers and themed must be booleans"));
    }
    if !merged["themeAccent"].as_str().is_some_and(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(bad("themeAccent must be a six-digit hexadecimal color"));
    }
    let options: PdfOptions = serde_json::from_value(merged.clone()).map_err(|error| bad(error.to_string()))?;
    options.validate().map_err(|error| bad(error.to_string()))?;
    Ok((options, merged))
}

fn remote(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("//")
}

/// The relative path a picture link names, if it may be read: inside the
/// note's folder, never hidden or through a link.
fn local_picture(note_dir: &Path, source: &str) -> Result<PathBuf> {
    let local = source.split(['#', '?']).next().unwrap_or("");
    let relative = reze_document::links::percent_decode(local).ok_or_else(|| bad("Image path is not valid"))?;
    let path = Path::new(&relative);
    if relative.is_empty() || path.is_absolute() || relative.starts_with(['/', '\\']) || relative.as_bytes().get(1) == Some(&b':') {
        return Err(bad("Image path must be relative to its note"));
    }
    let shown: String = source.chars().take(160).collect();
    if path.components().any(|part| matches!(part, Component::Normal(name) if name.to_string_lossy().starts_with('.'))) {
        return Err(bad(format!("Hidden image paths are not allowed: {shown:?}")));
    }
    let candidate = store::absolute(&note_dir.join(path));
    if store::symlink_component(&candidate).is_some() {
        return Err(bad(format!("Symlink image paths are not allowed: {shown:?}")));
    }
    if !candidate.starts_with(note_dir) {
        return Err(bad("Image is outside the note's folder"));
    }
    Ok(candidate)
}

fn note_dir(source: &Path) -> Result<PathBuf> {
    Ok(store::canonical(source.parent().ok_or_else(|| bad("No containing folder"))?)?)
}

/// The local pictures of a note, checked before anything reads them.
fn check_local_images(note: &Path, markdown: &str, embedded: &std::collections::BTreeMap<String, String>) -> Result<()> {
    let folder = note_dir(note)?;
    for source in reze_core::image_sources(markdown) {
        if embedded.contains_key(&source) || source.starts_with("data:") || source.contains("://")
            || source.starts_with("//") || reze_core::is_note_target(&source)
        {
            continue;
        }
        local_picture(&folder, &source)?;
    }
    Ok(())
}

fn published(store: &Store, target: &Path, data: &[u8], limit: usize) -> Result<serde_json::Map<String, Value>> {
    if data.is_empty() || data.len() > limit {
        return Err(bad(format!("Generated output must be between 1 byte and {} MB", limit / 1_000_000)));
    }
    store::create_once(target, data).map_err(|error| match error.kind {
        "FileExists" => Error::exists("Export never overwrites an existing file"),
        _ => error,
    })?;
    Ok(super::source::object(json!({"path": store.display(target), "bytes": data.len(),
        "sha256": store::digest(data), "saved": true})))
}

/// The source note and a new output of one of `extensions`.
fn pair(store: &Store, source: &str, output: &str, extensions: &[&str], what: &str) -> Result<(PathBuf, PathBuf)> {
    let source = store.resolve(source, true)?;
    let target = store.resolve(output, false)?;
    if source == target {
        return Err(bad(format!("{what} output must be a separate file")));
    }
    if !extensions.contains(&store::extension(&target).as_str()) {
        return Err(bad(format!("{what} output must use the .{} extension", extensions.join(" or ."))));
    }
    if target.exists() {
        return Err(Error::exists("Export never overwrites an existing file"));
    }
    Ok((source, target))
}

pub fn portable(store: &Store, source: &str, output: &str) -> Result<Value> {
    let (source, target) = pair(store, source, output, &["reze", "smd"], "Portable export")?;
    let entry = store::load(&source)?;
    portable_entry(store, source, entry, target)
}

pub fn portable_entry(store: &Store, source: PathBuf, entry: Entry, target: PathBuf) -> Result<Value> {
    check_local_images(&source, &entry.text, &entry.assets)?;
    let folder = note_dir(&source)?;
    let unresolved = reze_core::image_sources(&entry.text).into_iter()
        .any(|s| !entry.assets.contains_key(&s) && !s.starts_with("data:") && !reze_core::is_note_target(&s));
    let document = if unresolved {
        let packed = reze_core::portable::pack_into(&entry.text, entry.assets, |picture| {
            if reze_core::is_note_target(picture) {
                return Ok(None);
            }
            if remote(picture) || picture.contains("://") {
                anyhow::bail!("Remote image requires explicit download in the app: {picture}");
            }
            reze_core::portable::local_image(&folder, picture).map(Some)
        })
        .map_err(|error| bad(format!("{error:#}")))?;
        packed
    } else {
        reze_portable::PortableDocument::new(entry.text, entry.assets)
    };
    let data = document.encode_compressed().map_err(|error| bad(error.to_string()))?;
    let mut result = published(store, &target, &data, reze_portable::MAX_FILE)?;
    result.insert("source".into(), store.display(&source).into());
    result.insert("format".into(), "reze".into());
    result.insert("assets".into(), document.assets.len().into());
    Ok(result.into())
}

/// The note as Markdown at a new path; a portable note's pictures go in
/// `assets/` beside it, never over a different file.
pub fn markdown(store: &Store, source: &str, output: &str) -> Result<Value> {
    let (source, target) = (store.resolve(source, true)?, store.resolve(output, false)?);
    if source == target {
        return Err(bad("Markdown export output must be a separate file"));
    }
    if matches!(store::extension(&target).as_str(), "reze" | "smd" | "fmd") {
        return Err(bad("Markdown export output must not use a portable extension; use format reze"));
    }
    if target.exists() {
        return Err(Error::exists("Export never overwrites an existing file"));
    }
    let entry = store::load(&source)?;
    markdown_entry(store, source, entry, target)
}

pub fn markdown_entry(store: &Store, source: PathBuf, entry: Entry, target: PathBuf) -> Result<Value> {
    let mut written = Vec::new();
    let result = (|| -> Result<Value> {
        let folder = target.parent().ok_or_else(|| bad("Invalid output path"))?;
        for (name, data) in &entry.assets {
            let shown: String = name.chars().take(160).collect();
            if !reze_portable::asset_name(name) {
                return Err(bad(format!("Unsafe portable asset name: {shown:?}")));
            }
            let (mime, mut payload) = reze_portable::image_bytes(data).map_err(|error| bad(error.to_string()))?;
            if mime == "image/svg+xml" {
                payload = reze_portable::inert_svg_bytes(&payload)
                    .ok_or_else(|| bad(format!("This SVG is not a self-contained image: {shown:?}")))?;
            }
            let path = folder.join(name);
            let parent = path.parent().expect("assets/…");
            if store::symlink_component(&path).is_some() || (parent.exists() && !parent.is_dir()) {
                return Err(bad("The assets path must be a folder, not a link"));
            }
            fs::create_dir_all(parent)?;
            if path.exists() {
                if fs::read(&path)? != payload {
                    return Err(Error::exists(format!("An image with different contents already exists at {name}")));
                }
            } else {
                store::create_once(&path, &payload)?;
                written.push(path);
            }
        }
        store.create(&target.to_string_lossy(), &entry.text)
    })();
    match result {
        Ok(mut result) => {
            result["source"] = store.display(&source).into();
            result["format"] = "markdown".into();
            result["assets"] = entry.assets.len().into();
            Ok(result)
        }
        Err(error) => {
            for path in written {
                let _ = fs::remove_file(path);
            }
            Err(error)
        }
    }
}

/// An Obsidian-ready ZIP: one plain .md plus assets/.
pub fn obsidian(store: &Store, source: &str, output: &str) -> Result<Value> {
    let (source, target) = pair(store, source, output, &["zip"], "Obsidian export")?;
    let entry = store::load(&source)?;
    obsidian_entry(store, source, entry, target)
}

pub fn obsidian_entry(store: &Store, source: PathBuf, entry: Entry, target: PathBuf) -> Result<Value> {
    check_local_images(&source, &entry.text, &entry.assets)?;
    let folder = note_dir(&source)?;
    let resolve = |picture: &str| -> Option<(String, Vec<u8>)> {
        if let Some(data) = entry.assets.get(picture).map(String::as_str).or(picture.starts_with("data:").then_some(picture)) {
            return reze_portable::image_bytes(data).ok().map(|(mime, bytes)| (mime.to_owned(), bytes));
        }
        if picture.contains("://") || picture.starts_with("//") {
            return None;
        }
        let file = local_picture(&folder, picture).ok()?;
        if fs::metadata(&file).ok()?.len() > reze_portable::MAX_IMAGE as u64 {
            return None;
        }
        let mime = reze_portable::asset_mime(file.to_str()?)?;
        Some((mime.to_owned(), fs::read(file).ok()?))
    };
    let mut vault = reze_core::obsidian::Vault::default();
    let stem: String = source.file_stem().unwrap_or_default().to_string_lossy()
        .chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let stem = stem.trim().trim_end_matches(['.', ' ']);
    vault.add_note(if stem.is_empty() { "Note" } else { stem }, &entry.text, &resolve).map_err(|e| bad(format!("{e:#}")))?;
    let data = vault.zip().map_err(|e| bad(format!("{e:#}")))?;
    let assets = vault.files.keys().filter(|name| name.starts_with("assets/")).count();
    let mut result = published(store, &target, &data, reze_portable::MAX_FILE)?;
    result.insert("source".into(), store.display(&source).into());
    result.insert("format".into(), "obsidian-zip".into());
    result.insert("assets".into(), assets.into());
    Ok(result.into())
}

fn fonts(folder: &Path, assets: &mut HashMap<String, Vec<u8>>) -> Result<()> {
    if !folder.is_dir() {
        return Err(bad("font-dir must be a directory"));
    }
    let mut files: Vec<PathBuf> = fs::read_dir(folder)?.flatten().map(|e| e.path())
        .filter(|path| matches!(store::extension(path).as_str(), "ttf" | "otf")).collect();
    files.sort();
    if files.len() > 32 {
        return Err(bad("PDF font directory exceeds 32 font files"));
    }
    let mut total = 0;
    for path in files {
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(bad("PDF font directories cannot contain symlink fonts"));
        }
        total += meta.len();
        if meta.len() == 0 || meta.len() > 20_000_000 || total > 64_000_000 {
            return Err(bad("PDF font assets exceed the per-file or 64 MB total limit"));
        }
        assets.insert(format!("__font_{}", path.file_name().unwrap_or_default().to_string_lossy()), fs::read(&path)?);
    }
    Ok(())
}

pub fn pdf(store: &Store, source: &str, output: &str, options: Option<&Value>, font_dir: Option<&str>) -> Result<Value> {
    let (source, target) = pair(store, source, output, &["pdf"], "PDF")?;
    let entry = store::load(&source)?;
    pdf_entry(store, source, entry, target, options, font_dir)
}

pub fn pdf_entry(store: &Store, source: PathBuf, entry: Entry, target: PathBuf, options: Option<&Value>, font_dir: Option<&str>) -> Result<Value> {
    let (options, normalized) = pdf_options(options)?;
    let data = pdf_bytes(Some(store), &source, &entry, &options, font_dir)?;
    let mut result = published(store, &target, &data, MAX_PDF)?;
    result.insert("source".into(), store.display(&source).into());
    result.insert("format".into(), "pdf".into());
    result.insert("options".into(), normalized);
    Ok(result.into())
}

/// The relay returns bytes directly and never publishes a file on the host.
pub(super) fn pdf_bytes(store: Option<&Store>, source: &Path, entry: &Entry, options: &PdfOptions, font_dir: Option<&str>) -> Result<Vec<u8>> {
    let mut assets = HashMap::new();
    for picture in reze_core::image_sources(&entry.text) {
        let held = entry.assets.get(&picture).map(String::as_str).or(picture.starts_with("data:").then_some(picture.as_str()));
        let bytes = if let Some(data) = held {
            reze_portable::image_bytes(data).map_err(|e| bad(e.to_string()))?.1
        } else if reze_core::is_note_target(&picture) {
            continue;
        } else {
            let shown: String = picture.chars().take(180).collect();
            if remote(&picture) {
                return Err(bad(format!("PDF export cannot fetch remote image {shown:?}; embed it first in the app")));
            }
            if picture.contains("://") {
                return Err(bad(format!("Unsupported image URL scheme in {shown:?}")));
            }
            if source.as_os_str().is_empty() { return Err(bad("No folder for linked picture")); }
            let file = local_picture(&note_dir(source)?, &picture)?;
            if !file.is_file() {
                return Err(bad(format!("Local image is unavailable: {shown:?}")));
            }
            if reze_portable::asset_mime(&file.to_string_lossy()).is_none() {
                return Err(bad("Local image type must be PNG, JPEG, SVG, GIF, WebP, or AVIF"));
            }
            store::read_limited(&file, reze_portable::MAX_IMAGE, "Local image")?
        };
        assets.insert(picture, bytes);
    }
    if let Some(folder) = font_dir {
        // A caller's font folder is read like any other input.
        fonts(&store.ok_or_else(|| bad("No font folder"))?.resolve(folder, true)?, &mut assets)?;
    }
    let data = reze_core::export(&entry.text, options, &assets).map_err(|e| bad(format!("{e:#}")))?;
    if !data.starts_with(b"%PDF-") {
        return Err(bad("Native PDF export produced an invalid PDF"));
    }
    Ok(data)
}
