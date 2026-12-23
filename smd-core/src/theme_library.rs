//! The imported themes, shared by the desktop and Android apps.
//!
//! A theme travels as one file: its JSON alone when it is only colours and
//! built-in patterns, else a zip holding `theme.json` and the pictures it
//! names by relative path. Importing copies it into the app's own library
//! (`<root>/<id>.json`, with pictures in `<root>/<id>/`), so the original can
//! be deleted.
//!
//! Zips are untrusted. Nothing is ever written under a name taken from the
//! archive: only the pictures the theme refers to are kept, renamed after
//! their asset.
//!
//! A "runtime" theme is the library's, with each asset's value turned into
//! `file:<absolute path>`. Imported files can never contain such a value.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use crate::theme::{self, Theme};

/// The largest theme file read.
pub const MAX_PACKAGE: u64 = 32 * 1024 * 1024;
/// The most entries a zip may have, and the most they may unpack to.
const MAX_ENTRIES: usize = 64;
const MAX_UNPACKED: u64 = 48 * 1024 * 1024;
/// The most distinct pictures one theme holds.
const MAX_PICTURES: usize = 8;
const AREAS_PER_THEME: &str = "A theme supports at most eight different pictures";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
}

/// A checked theme whose assets name `files`.
struct Package {
    theme: Theme,
    files: BTreeMap<String, Vec<u8>>,
}

fn extension(kind: &str) -> &'static str {
    match kind {
        "image/svg+xml" => "svg",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "webp",
    }
}

fn mime(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// A relative path written in a theme, as a zip entry is named.
fn normalize(path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    (!parts.is_empty() && !parts.contains(&"..")).then(|| parts.join("/"))
}

/// The pictures and `theme.json` of a zip, by path relative to the JSON.
fn unzip(bytes: &[u8]) -> Result<(String, BTreeMap<String, Vec<u8>>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).context("This zip file is damaged")?;
    if archive.len() > MAX_ENTRIES {
        bail!("The zip holds too many files");
    }
    let mut files = BTreeMap::new();
    let mut unpacked = 0u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).context("This zip file is damaged or encrypted")?;
        let raw = entry.name().context("The zip holds an unreadable file name")?.into_owned();
        if raw.starts_with('/') || raw.contains('\\') || raw.contains(':') || raw.split('/').any(|part| part == "..") {
            bail!("The zip holds an unsafe path: {raw}");
        }
        if entry.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            bail!("The zip holds a link, which themes cannot use");
        }
        // What macOS and Windows add when a folder is zipped by hand.
        let base = raw.rsplit('/').next().unwrap_or_default();
        if entry.is_dir() || raw.starts_with("__MACOSX/") || matches!(base, ".DS_Store" | "Thumbs.db" | "desktop.ini") {
            continue;
        }
        let name = normalize(&raw).ok_or_else(|| anyhow!("The zip holds an unsafe path: {raw}"))?;
        if !name.to_ascii_lowercase().ends_with(".json") && mime(&name).is_none() {
            bail!("Themes hold only JSON, SVG, PNG, JPEG and WebP files, not {name}");
        }
        let mut data = Vec::new();
        entry.take(MAX_UNPACKED - unpacked + 1).read_to_end(&mut data).context("This zip file is damaged")?;
        unpacked += data.len() as u64;
        if unpacked > MAX_UNPACKED {
            bail!("The zip unpacks to more than 48 MB");
        }
        if files.insert(name, data).is_some() {
            bail!("The zip holds the same file twice");
        }
    }
    // The theme: `theme.json`, else the only JSON; at the top, or inside the
    // one folder everything is in.
    let prefix = files
        .keys()
        .next()
        .and_then(|first| first.split_once('/'))
        .map(|(folder, _)| format!("{folder}/"))
        .filter(|prefix| files.keys().all(|name| name.starts_with(prefix)))
        .unwrap_or_default();
    let mut files: BTreeMap<String, Vec<u8>> = files.into_iter().map(|(name, data)| (name[prefix.len()..].to_owned(), data)).collect();
    let jsons: Vec<String> = files.keys().filter(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".json")).cloned().collect();
    let chosen = jsons
        .iter()
        .find(|name| name.as_str() == "theme.json")
        .or_else(|| (jsons.len() == 1).then(|| &jsons[0]))
        .ok_or_else(|| anyhow!("The zip needs one theme.json"))?;
    let text = String::from_utf8(files.remove(chosen).unwrap_or_default()).context("theme.json is not UTF-8 text")?;
    Ok((text, files))
}

/// Check `text`, gathering every picture it embeds or names into files.
fn package(text: &str, mut sources: BTreeMap<String, Vec<u8>>) -> Result<Package> {
    let found = |path: &str| normalize(path).is_some_and(|path| sources.contains_key(&path));
    let mut theme = theme::parse_with(text, &found)?;
    let mut files = BTreeMap::new();
    let mut taken: HashMap<Vec<u8>, String> = HashMap::new();
    // Pictures written straight into an area become assets too.
    let mut direct: HashMap<String, String> = HashMap::new();
    let mut extra = BTreeMap::new();
    for variant in theme.variants.values_mut() {
        for art in variant.artwork.values_mut() {
            if art.image.starts_with("asset:") {
                continue;
            }
            let next = direct.len();
            let key = direct
                .entry(art.image.clone())
                .or_insert_with(|| {
                    let mut number = next + 1;
                    while theme.assets.contains_key(&format!("art-{number}")) {
                        number += 1;
                    }
                    let key = format!("art-{number}");
                    extra.insert(key.clone(), art.image.clone());
                    key
                })
                .clone();
            art.image = format!("asset:{key}");
        }
    }
    theme.assets.append(&mut extra);
    let mut renamed: HashMap<String, String> = HashMap::new();
    for (key, value) in std::mem::take(&mut theme.assets) {
        let (kind, data) = if value.starts_with("data:") {
            let (kind, data) = theme::data_image(&value)?;
            (kind.to_owned(), data)
        } else {
            let path = normalize(&value).ok_or_else(|| anyhow!("Unsafe picture path"))?;
            let kind = mime(&path).ok_or_else(|| anyhow!("Unsupported picture type: {path}"))?;
            let data = sources.get(&path).cloned().ok_or_else(|| anyhow!("The theme names a missing picture: {path}"))?;
            theme::validate_bytes(kind, &data, &theme::PACKAGED)?;
            (kind.to_owned(), data)
        };
        // The same picture under two names is kept once.
        if let Some(kept) = taken.get(&data) {
            renamed.insert(key, kept.clone());
            continue;
        }
        let file = format!("{key}.{}", extension(&kind));
        taken.insert(data.clone(), key.clone());
        theme.assets.insert(key, file.clone());
        files.insert(file, data);
    }
    sources.clear();
    for variant in theme.variants.values_mut() {
        for art in variant.artwork.values_mut() {
            if let Some(kept) = art.image.strip_prefix("asset:").and_then(|key| renamed.get(key)) {
                art.image = format!("asset:{kept}");
            }
        }
    }
    if theme.assets.len() > MAX_PICTURES {
        bail!(AREAS_PER_THEME);
    }
    Ok(Package { theme, files })
}

/// Read a theme file: JSON, or a zip (told apart by its first bytes).
fn read_source(source: &Path) -> Result<Package> {
    let file = fs::File::open(source).context("Could not open the theme file")?;
    let mut bytes = Vec::new();
    file.take(MAX_PACKAGE + 1).read_to_end(&mut bytes).context("Could not read the theme file")?;
    if bytes.len() as u64 > MAX_PACKAGE {
        bail!("The theme file is larger than 32 MB");
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let (text, files) = unzip(&bytes)?;
        package(&text, files)
    } else {
        if bytes.len() > theme::MAX_THEME {
            bail!("Theme exceeds 2 MB");
        }
        package(std::str::from_utf8(&bytes).context("The theme is not UTF-8 text")?, BTreeMap::new())
    }
}

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn json_path(root: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        bail!("Unknown theme");
    }
    Ok(root.join(format!("{id}.json")))
}

fn read_stored(root: &Path, id: &str) -> Result<Value> {
    let path = json_path(root, id)?;
    let file = fs::File::open(path).context("The saved theme is missing")?;
    let mut text = String::new();
    file.take(2 * theme::MAX_THEME as u64).read_to_string(&mut text)?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if !value["variants"].is_object() && !value["format"].is_string() {
        bail!("The saved theme is damaged");
    }
    Ok(value)
}

/// The saved themes, by name.
pub fn list(root: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let name = file.file_name();
            let id = name.to_str()?.strip_suffix(".json")?;
            let value = read_stored(root, id).ok()?;
            Some(Entry { id: id.to_owned(), name: value["name"].as_str()?.to_owned() })
        })
        .collect();
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    entries
}

/// A theme name the validator accepts, from any text.
fn clean_name(raw: &str) -> String {
    let kept: String = raw.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>')).collect();
    let kept: String = kept.trim().chars().take(80).collect();
    let kept = kept.trim_end();
    if kept.is_empty() { "Imported theme".to_owned() } else { kept.to_owned() }
}

/// The name a file suggests: its own, without `.zip` or `.json`.
pub fn name_from_file(file_name: &str) -> String {
    let mut name = file_name.rsplit(['/', '\\']).next().unwrap_or_default();
    for suffix in [".zip", ".json", ".supermd-theme", ".reze-theme"] {
        if let Some(cut) = name.len().checked_sub(suffix.len()) {
            if name.get(cut..).is_some_and(|end| end.eq_ignore_ascii_case(suffix)) {
                name = &name[..cut];
            }
        }
    }
    clean_name(name)
}

/// `name`, numbered until no other saved theme has it.
fn unique_name(others: &[Entry], name: &str) -> String {
    let name = clean_name(name);
    let taken = |candidate: &str| others.iter().any(|other| other.name.to_lowercase() == candidate.to_lowercase());
    if !taken(&name) {
        return name;
    }
    (2..)
        .map(|number| {
            let suffix = format!(" {number}");
            let base: String = name.chars().take(80 - suffix.len()).collect();
            format!("{}{suffix}", base.trim_end())
        })
        .find(|candidate| !taken(candidate))
        .unwrap_or_default()
}

fn new_id(root: &Path) -> String {
    let mut stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    loop {
        let id = format!("{stamp:016x}");
        if !root.join(format!("{id}.json")).exists() && !root.join(&id).exists() {
            return id;
        }
        stamp = stamp.wrapping_add(1);
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes)?;
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })?;
    Ok(())
}

/// Every asset's bytes written back into the JSON, to compare two themes.
fn embedded(value: &Value, read: impl Fn(&str) -> Option<Vec<u8>>) -> Value {
    let mut value = value.clone();
    value["name"] = json!("");
    if let Some(assets) = value.get_mut("assets").and_then(Value::as_object_mut) {
        for asset in assets.values_mut() {
            if let Some(bytes) = asset.as_str().and_then(&read) {
                *asset = json!(STANDARD.encode(bytes));
            }
        }
    }
    value
}

fn save(root: &Path, mut package: Package, name: &str) -> Result<Entry> {
    fs::create_dir_all(root).context("Could not prepare the themes folder")?;
    let others = list(root);
    let name = clean_name(name);
    // Importing the very same theme again chooses the one already there.
    package.theme.name = name.clone();
    let value = serde_json::to_value(&package.theme)?;
    let fresh = embedded(&value, |file| package.files.get(file).cloned());
    if let Some(same) = others.iter().find(|other| {
        other.name == name
            && read_stored(root, &other.id).is_ok_and(|stored| embedded(&stored, |file| fs::read(root.join(normalize(file)?)).ok()) == fresh)
    }) {
        return Ok(same.clone());
    }
    let name = unique_name(&others, &name);
    let id = new_id(root);
    package.theme.name = name.clone();
    for file in package.theme.assets.values_mut() {
        *file = format!("{id}/{file}");
    }
    let folder = root.join(&id);
    let written = (|| -> Result<()> {
        if !package.files.is_empty() {
            fs::create_dir(&folder)?;
            for (file, bytes) in &package.files {
                fs::write(folder.join(file), bytes)?;
            }
        }
        write_atomic(&json_path(root, &id)?, serde_json::to_string_pretty(&package.theme)?.as_bytes())
    })();
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&folder);
        return Err(error.context("Could not save the theme"));
    }
    Ok(Entry { id, name })
}

/// Import the theme file at `source`, named after `file_name`.
pub fn install(root: &Path, source: &Path, file_name: &str) -> Result<Entry> {
    save(root, read_source(source)?, &name_from_file(file_name))
}

/// Keep a theme that only lives in the settings (saved by an older version).
pub fn adopt(root: &Path, value: &Value) -> Result<Entry> {
    let name = value["name"].as_str().unwrap_or("Imported theme").to_owned();
    save(root, package(&value.to_string(), BTreeMap::new())?, &name)
}

/// The runtime form of a saved theme.
pub fn load(root: &Path, id: &str) -> Result<Value> {
    let mut value = read_stored(root, id)?;
    if let Some(assets) = value.get_mut("assets").and_then(Value::as_object_mut) {
        for asset in assets.values_mut() {
            let stored = asset.as_str().unwrap_or_default();
            if stored.starts_with("data:") {
                continue;
            }
            let path = normalize(stored)
                .filter(|path| path.starts_with(&format!("{id}/")))
                .map(|path| root.join(path))
                .filter(|path| path.is_file())
                .ok_or_else(|| anyhow!("A picture of this theme is missing"))?;
            *asset = json!(format!("file:{}", path.display()));
        }
    }
    Ok(value)
}

/// Rename a saved theme; returns the name it got.
pub fn rename(root: &Path, id: &str, name: &str) -> Result<String> {
    let mut value = read_stored(root, id)?;
    let others: Vec<Entry> = list(root).into_iter().filter(|other| other.id != id).collect();
    if name.trim().is_empty() {
        bail!("Enter a name for the theme");
    }
    let name = unique_name(&others, name);
    value["name"] = json!(name);
    write_atomic(&json_path(root, id)?, serde_json::to_string_pretty(&value)?.as_bytes())?;
    Ok(name)
}

pub fn remove(root: &Path, id: &str) -> Result<()> {
    fs::remove_file(json_path(root, id)?).context("Could not remove the theme")?;
    let folder = root.join(id);
    if fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

/// "zip" when `theme` holds pictures, else "json".
pub fn export_extension(theme: &Value) -> &'static str {
    let pictures = theme["assets"].as_object().is_some_and(|assets| !assets.is_empty())
        || theme["variants"].as_object().is_some_and(|variants| {
            variants.values().any(|variant| variant["artwork"].as_object().is_some_and(|areas| !areas.is_empty()))
        });
    if pictures { "zip" } else { "json" }
}

/// The one file that carries `theme` (runtime or embedded form). Pictures
/// are read only from inside `root`.
pub fn export(root: &Path, theme: &Value) -> Result<Vec<u8>> {
    if export_extension(theme) == "json" {
        let text = serde_json::to_string_pretty(theme)?;
        theme::parse(&text)?;
        return Ok((text + "\n").into_bytes());
    }
    // Bring the library's pictures in as named sources, then check the whole
    // theme again as an import would.
    let mut theme = theme.clone();
    let mut sources = BTreeMap::new();
    if let Some(assets) = theme.get_mut("assets").and_then(Value::as_object_mut) {
        for (key, value) in assets.iter_mut() {
            let Some(path) = value.as_str().and_then(|value| value.strip_prefix("file:")) else { continue };
            let inside = fs::canonicalize(path).ok().zip(fs::canonicalize(root).ok()).filter(|(file, root)| file.starts_with(root));
            let (path, _) = inside.ok_or_else(|| anyhow!("A picture of this theme is missing"))?;
            let name = path.file_name().and_then(|name| name.to_str()).and_then(mime).ok_or_else(|| anyhow!("Unsupported picture"))?;
            let name = format!("assets/{key}.{}", extension(name));
            sources.insert(name.clone(), fs::read(&path)?);
            *value = json!(name);
        }
    }
    let package = package(&theme.to_string(), sources)?;
    let mut theme = package.theme;
    for file in theme.assets.values_mut() {
        *file = format!("assets/{file}");
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("theme.json", deflated)?;
    zip.write_all((serde_json::to_string_pretty(&theme)? + "\n").as_bytes())?;
    for (file, bytes) in &package.files {
        zip.start_file(format!("assets/{file}"), deflated)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// The same operations as one JSON request, for Android:
/// `{"op": "install" | "load" | "export", "root": …}`. Answers with the
/// result, or `{"error": …}`.
pub fn request(input: &str) -> String {
    let run = || -> Result<Value> {
        let request: Value = serde_json::from_str(input)?;
        let text = |key: &str| request[key].as_str().ok_or_else(|| anyhow!("Missing {key}"));
        let root = Path::new(text("root")?);
        Ok(match text("op")? {
            "install" => {
                let entry = install(root, Path::new(text("source")?), text("fileName")?)?;
                json!({"id": entry.id, "name": entry.name, "theme": load(root, &entry.id)?})
            }
            "load" => json!({"theme": load(root, text("id")?)?}),
            "export" => {
                let destination = text("destination")?;
                fs::write(destination, export(root, &request["theme"])?)?;
                json!({"extension": export_extension(&request["theme"])})
            }
            other => bail!("Unknown theme request: {other}"),
        })
    };
    run().unwrap_or_else(|error| json!({"error": format!("{error:#}")})).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("reze-theme-library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn zipped(folder: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let path = folder.join(name);
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (file, bytes) in files {
            zip.start_file(*file, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" viewBox=\"0 0 10 10\"><path d=\"M0 0L9 9\" stroke=\"#123456\"/></svg>";

    fn theme_with(image: &str) -> String {
        json!({"format":"supermd-theme","version":1,"name":"Inside","assets":{"paper":image},
            "variants":{"dark":{"colors":{"surface":"#101010"},"artwork":{"reader":{"image":"asset:paper","fit":"tile","tileSize":96}}}}})
        .to_string()
    }

    const COLOURS: &str = r##"{"format":"supermd-theme","version":1,"name":"Inside","variants":{"dark":{"colors":{"surface":"#101010"},"background":{"pattern":"dots","color":"#d4bbfc"}}}}"##;

    #[test]
    fn colours_travel_as_json_and_names_never_overwrite() {
        let folder = folder("json");
        let root = folder.join("themes");
        let source = folder.join("Night ink.supermd-theme.json");
        fs::write(&source, COLOURS).unwrap();
        let first = install(&root, &source, "Night ink.supermd-theme.json").unwrap();
        assert_eq!(first.name, "Night ink");
        // The same again is the same theme; a different one gets a number.
        assert_eq!(install(&root, &source, "Night ink.json").unwrap(), first);
        fs::write(&source, COLOURS.replace("#101010", "#202020")).unwrap();
        let second = install(&root, &source, "Night ink.json").unwrap();
        assert_eq!(second.name, "Night ink 2");
        fs::remove_file(&source).unwrap();
        let runtime = load(&root, &second.id).unwrap();
        assert_eq!(export_extension(&runtime), "json");
        let exported = String::from_utf8(export(&root, &runtime).unwrap()).unwrap();
        assert_eq!(theme::parse(&exported).unwrap().name, "Night ink 2");
        assert_eq!(rename(&root, &second.id, "night INK").unwrap(), "night INK 2");
        assert_eq!(rename(&root, &second.id, " Dusk<> ").unwrap(), "Dusk");
        assert!(rename(&root, &second.id, "  ").is_err());
        assert_eq!(list(&root).len(), 2);
        remove(&root, &first.id).unwrap();
        assert_eq!(list(&root), vec![Entry { id: second.id, name: "Dusk".into() }]);
        assert!(remove(&root, "../x").is_err());
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn packages_keep_their_pictures_and_round_trip() {
        let folder = folder("zip");
        let root = folder.join("themes");
        // Zipped by hand: everything in one folder, with macOS's extras.
        let source = zipped(&folder, "Paper.zip", &[
            ("Paper/theme.json", theme_with("art/paper.svg").as_bytes()),
            ("Paper/art/paper.svg", SVG),
            ("__MACOSX/Paper/._theme.json", b"junk"),
            ("Paper/.DS_Store", b"junk"),
        ]);
        let entry = install(&root, &source, "Paper.zip").unwrap();
        fs::remove_file(&source).unwrap();
        let runtime = load(&root, &entry.id).unwrap();
        let file = runtime["assets"]["paper"].as_str().unwrap().strip_prefix("file:").unwrap();
        assert_eq!(fs::read(file).unwrap(), SVG);
        assert_eq!(export_extension(&runtime), "zip");
        let exported = folder.join("Paper.zip");
        fs::write(&exported, export(&root, &runtime).unwrap()).unwrap();
        assert_eq!(install(&root, &exported, "Paper.zip").unwrap(), entry);
        // Another library, as on a phone.
        let phone = folder.join("phone");
        let there = install(&phone, &exported, "Paper.zip").unwrap();
        assert_eq!(load(&phone, &there.id).unwrap()["variants"]["dark"]["artwork"]["reader"]["tileSize"], 96.0);
        // A theme never reads outside the library.
        let mut outside = runtime.clone();
        outside["assets"]["paper"] = json!("file:/etc/hostname");
        assert!(export(&root, &outside).is_err());
        remove(&root, &entry.id).unwrap();
        assert!(!root.join(&entry.id).exists());
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn embedded_pictures_are_taken_out_and_older_themes_still_import() {
        let folder = folder("embedded");
        let root = folder.join("themes");
        let cats = include_str!("../../public/themes/lazy-sunday-cats.supermd-theme.json");
        let entry = adopt(&root, &serde_json::from_str(cats).unwrap()).unwrap();
        let runtime = load(&root, &entry.id).unwrap();
        assert!(runtime["assets"].as_object().unwrap().values().all(|v| v.as_str().unwrap().starts_with("file:")));
        assert!(runtime.to_string().len() < 20_000);
        let zip = folder.join("cats.zip");
        fs::write(&zip, export(&root, &serde_json::from_str(cats).unwrap()).unwrap()).unwrap();
        assert!(install(&folder.join("other"), &zip, "cats.zip").is_ok());
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn hostile_zips_are_refused_and_leave_nothing_behind() {
        let folder = folder("hostile");
        let root = folder.join("themes");
        let good = theme_with("paper.svg");
        let refused = |files: &[(&str, &[u8])]| {
            let source = zipped(&folder, "bad.zip", files);
            assert!(install(&root, &source, "bad.zip").is_err(), "{:?}", files.iter().map(|f| f.0).collect::<Vec<_>>());
        };
        for path in ["../evil.svg", "/evil.svg", "a/../../evil.svg", "C:/evil.svg", "a\\..\\evil.svg", "run.sh", "nested.zip"] {
            refused(&[("theme.json", good.as_bytes()), ("paper.svg", SVG), (path, SVG)]);
        }
        refused(&[("theme.json", good.as_bytes())]);
        refused(&[("paper.svg", SVG)]);
        refused(&[("theme.json", theme_with("../paper.svg").as_bytes()), ("paper.svg", SVG)]);
        refused(&[("theme.json", theme_with("file:/etc/passwd").as_bytes())]);
        refused(&[("theme.json", theme_with("https://example.com/a.png").as_bytes())]);
        refused(&[("theme.json", good.as_bytes()), ("paper.svg", b"<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"file:///etc/passwd\"/></svg>")]);
        refused(&[("theme.json", theme_with("paper.png").as_bytes()), ("paper.png", SVG)]);
        let huge = vec![0u8; 9 * 1024 * 1024];
        refused(&[("theme.json", theme_with("paper.png").as_bytes()), ("paper.png", &huge)]);
        let bomb = vec![0u8; 17 * 1024 * 1024];
        refused(&[("theme.json", good.as_bytes()), ("a.png", &bomb), ("b.png", &bomb), ("c.png", &bomb)]);
        let many: Vec<String> = (0..70).map(|n| format!("{n}.svg")).collect();
        refused(&many.iter().map(|name| (name.as_str(), SVG)).collect::<Vec<_>>());
        // A symbolic link.
        let link = folder.join("link.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&link).unwrap());
        zip.start_file("theme.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(good.as_bytes()).unwrap();
        zip.add_symlink("paper.svg", "/etc/passwd", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        assert!(install(&root, &link, "link.zip").is_err());
        assert!(list(&root).is_empty());
        assert!(!folder.join("evil.svg").exists());
        let _ = fs::remove_dir_all(folder);
    }
}
