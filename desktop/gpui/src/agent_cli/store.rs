//! Root-confined, revision-guarded note operations on disk (0.8's
//! `agent_documents.py`), on the shared note codec (`reze_portable`).

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use reze_portable::{Note, PortableDocument, MAX_FILE, MAX_IMAGE};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use super::source::{self, object};
use super::{Error, Result};

/// Files the desktop app opens as notes. Agents write only these (and
/// pictures): never a script that happens to sit in a workspace.
pub const NOTE_SUFFIXES: [&str; 6] = ["md", "markdown", "reze", "smd", "fmd", "txt"];
const MAX_MARKDOWN: usize = 20_000_000;

fn bad(message: impl Into<String>) -> Error {
    Error::document(message)
}

pub fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_note(path: &Path) -> bool {
    NOTE_SUFFIXES.contains(&extension(path).as_str())
}

fn portable_name(path: &Path) -> bool {
    matches!(extension(path).as_str(), "reze" | "smd")
}

pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn valid_revision(revision: &str) -> bool {
    revision.len() == 64 && revision.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn expand(value: &str) -> PathBuf {
    match (value.strip_prefix('~'), home()) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') || rest.starts_with(std::path::MAIN_SEPARATOR) => home.join(&rest[1..]),
        _ => PathBuf::from(value),
    }
}

/// Lexically absolute, with `.` and `..` folded (Python's `abspath`).
pub fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    result
}

/// `canonicalize` without Windows' `\\?\` prefix, so it compares with the
/// paths people give.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let found = fs::canonicalize(path)?;
    if cfg!(windows) {
        let text = found.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(found)
}

/// The first symbolic link (or junction) on the way to `path`.
pub fn symlink_component(path: &Path) -> Option<PathBuf> {
    let mut current = PathBuf::new();
    for part in absolute(path).components() {
        current.push(part);
        if matches!(part, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => return Some(current),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            _ => {}
        }
    }
    None
}

fn hidden(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            // Windows: `:` opens a stream of another file.
            name.starts_with('.') || (cfg!(windows) && name.contains(':'))
        }
        _ => false,
    })
}

/// A note read once: its Markdown, assets and the revision of those bytes.
pub struct Entry {
    pub text: String,
    pub assets: BTreeMap<String, String>,
    pub portable: bool,
    bom: bool,
    pub revision: String,
    pub size: usize,
}

pub fn read_limited(path: &Path, limit: usize, what: &str) -> Result<Vec<u8>> {
    // Opening a pipe or device would wait forever.
    if fs::metadata(path).is_ok_and(|meta| !meta.is_file()) {
        return Err(bad(format!("{what} is not a regular file")));
    }
    let file = fs::File::open(path).map_err(|error| bad(format!("Could not read {what}: {error}")))?;
    let mut data = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut data).map_err(|error| bad(format!("Could not read {what}: {error}")))?;
    if data.len() > limit {
        return Err(bad(format!("{what} exceeds the {} MB limit", limit / 1_000_000)));
    }
    Ok(data)
}

pub fn load(path: &Path) -> Result<Entry> {
    let raw = read_limited(path, MAX_FILE, "Document")?;
    let revision = digest(&raw);
    let size = raw.len();
    let note = Note::decode(raw, &extension(path)).map_err(|error| bad(error.to_string()))?;
    Ok(match note {
        Note::Markdown { text, utf8_bom } => Entry { text, assets: BTreeMap::new(), portable: false, bom: utf8_bom, revision, size },
        Note::Portable { document, .. } => {
            Entry { text: document.markdown, assets: document.assets, portable: true, bom: false, revision, size }
        }
    })
}

pub fn serialize(text: &str, assets: &BTreeMap<String, String>, portable: bool, bom: bool) -> Result<Vec<u8>> {
    if portable {
        return PortableDocument::new(text.to_owned(), assets.clone()).encode_compressed().map_err(|error| bad(error.to_string()));
    }
    if !assets.is_empty() {
        return Err(bad("A Markdown file cannot embed portable assets"));
    }
    let mut data = if bom { "\u{feff}".as_bytes().to_vec() } else { Vec::new() };
    data.extend_from_slice(text.as_bytes());
    Ok(data)
}

/// One agent writes a note at a time, across processes.
fn lock(path: &Path) -> Result<fs::File> {
    #[cfg(unix)]
    // SAFETY: getuid has no arguments and cannot fail.
    let user = unsafe { libc::getuid() }.to_string();
    #[cfg(not(unix))]
    let user = "user".to_owned();
    let folder = std::env::temp_dir().join(format!("reze-agent-locks-{user}"));
    #[allow(unused_mut)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&folder).map_err(|_| bad("Could not acquire the document edit lock"))?;
    let meta = fs::symlink_metadata(&folder).map_err(|_| bad("Unsafe agent lock directory"))?;
    if meta.file_type().is_symlink() {
        return Err(bad("Unsafe agent lock directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: as above.
        if meta.uid() != unsafe { libc::getuid() } {
            return Err(bad("Agent lock directory is owned by another user"));
        }
        let _ = fs::set_permissions(&folder, fs::Permissions::from_mode(0o700));
    }
    let name = digest(path.as_os_str().as_encoded_bytes());
    let file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(folder.join(format!("{name}.lock")))
        .map_err(|_| bad("Could not acquire the document edit lock"))?;
    file.lock().map_err(|_| bad("Could not acquire the document edit lock"))?;
    Ok(file)
}

fn staged(path: &Path, data: &[u8]) -> Result<tempfile::NamedTempFile> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let parent = path.parent().ok_or_else(|| bad("Invalid output path"))?;
    let mut file = tempfile::Builder::new().prefix(&format!(".{name}.")).suffix(".agent-tmp").tempfile_in(parent)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Replace `path`, keeping its permissions but never execute bits: an agent
/// edit must not leave a runnable program behind.
pub fn replace_file(path: &Path, data: &[u8]) -> Result<()> {
    // Renaming over it would get round the lock its owner put on it.
    if fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly()) {
        return Err(bad("This file is read-only; no changes were saved"));
    }
    let file = staged(path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            file.as_file().set_permissions(fs::Permissions::from_mode(meta.permissions().mode() & 0o666))?;
        }
    }
    if symlink_component(path).is_some() {
        return Err(bad("Refusing to replace a symlink path"));
    }
    file.persist(path).map_err(|error| bad(format!("Could not save: {}", error.error)))?;
    Ok(())
}

/// Publish a new file whole, never over an existing one.
pub fn create_once(path: &Path, data: &[u8]) -> Result<()> {
    let file = staged(path, data)?;
    if symlink_component(path).is_some() {
        return Err(bad("Refusing to create through a symlink path"));
    }
    file.persist_noclobber(path).map_err(|error| {
        if error.error.kind() == std::io::ErrorKind::AlreadyExists {
            Error::exists("A file already exists at this path; creation never overwrites")
        } else {
            bad(format!("Could not create the file: {}", error.error))
        }
    })?;
    Ok(())
}

pub fn asset_record(name: &str, data: Option<(&str, &[u8])>) -> Value {
    let id = digest(name.as_bytes());
    match data {
        Some((mime, bytes)) => json!({"id": id, "name": name, "mime": mime, "bytes": bytes.len(), "sha256": digest(bytes)}),
        None => json!({"id": id, "name": name, "mime": null, "bytes": null, "sha256": null, "invalid": true}),
    }
}

impl Entry {
    /// A note as an open tab holds it: its text now, its file's pictures.
    pub fn live(text: String, assets: BTreeMap<String, String>, portable: bool) -> Self {
        let size = text.len();
        let revision = digest(text.as_bytes());
        Self { text, assets, portable, bom: false, revision, size }
    }
}

fn mime_of(path: &Path) -> Option<&'static str> {
    reze_portable::asset_mime(&format!("x.{}", extension(path)))
}

fn gif_info(result: &mut Map<String, Value>, mime: &str, data: &[u8]) {
    if mime == "image/gif" {
        let frames = reze_portable::gif_frames(data).map(|(_, _, frames)| frames);
        result.insert("frames".into(), json!(frames));
        result.insert("animated".into(), json!(frames.is_some_and(|frames| frames > 1)));
    }
}

fn image_markdown(stem: &str, link: &str) -> String {
    let alt = stem.split(['-', '_']).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    let alt = alt.trim();
    let alt = if alt.is_empty() { "Image".to_owned() } else { alt.replace('[', "(").replace(']', ")") };
    format!("![{alt}]({link})")
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Make an arbitrary picture name one the note format takes.
fn safe_name(name: &str, sha: &str) -> String {
    let path = Path::new(name);
    let mut base = String::new();
    for c in stem(path).chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            base.push(c);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = base.trim_matches(['.', '-', '_']);
    let base: String = if base.is_empty() { "asset".into() } else { base.chars().take(120).collect() };
    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    format!("{base}-{}{extension}", &sha[..8])
}

fn valid_asset(filename: &str) -> bool {
    reze_portable::new_asset_name(&format!("assets/{filename}"))
}

/// A picture read for attaching: checked bytes and their type.
fn picture(path: &Path) -> Result<(&'static str, Vec<u8>)> {
    let data = read_limited(path, MAX_IMAGE, "Asset")?;
    let mime = mime_of(path).ok_or_else(|| bad("Asset type must be PNG, JPEG, SVG, GIF, WebP, or AVIF"))?;
    if mime == "image/svg+xml" {
        // Attached SVG is inert: no scripts, handlers or external fetches.
        let inert = reze_portable::inert_svg_bytes(&data).ok_or_else(|| bad("The SVG file is not a self-contained SVG image"))?;
        return Ok((mime, inert));
    }
    if reze_portable::sniff_image(&data) != Some(mime) {
        return Err(bad("Asset contents do not match its extension; convert or rename the image first"));
    }
    Ok((mime, data))
}

/// The explicitly allowed folders and what may be done inside them.
pub struct Store {
    pub roots: Vec<PathBuf>,
    /// The caller's spelling of a root that resolves elsewhere (macOS `/var`).
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl Store {
    pub fn new(roots: &[String], allow_empty: bool) -> Result<Self> {
        if roots.is_empty() && !allow_empty {
            return Err(bad("At least one explicit workspace root is required"));
        }
        let (mut normalized, mut aliases) = (Vec::new(), Vec::new());
        for value in roots {
            let supplied = absolute(&expand(value));
            let root = canonical(&supplied).map_err(|error| bad(format!("Workspace root is not available: {value} ({error})")))?;
            if !root.is_dir() {
                return Err(bad(format!("Workspace root is not a directory: {}", root.display())));
            }
            if !normalized.contains(&root) {
                normalized.push(root.clone());
            }
            if supplied != root {
                aliases.push((supplied, root));
            }
        }
        aliases.sort_by_key(|(supplied, _)| std::cmp::Reverse(supplied.components().count()));
        Ok(Self { roots: normalized, aliases })
    }

    /// Resolve a caller's path under one root; no links, no hidden entries.
    pub fn resolve(&self, value: &str, must_exist: bool) -> Result<PathBuf> {
        if value.is_empty() || value.contains('\0') {
            return Err(bad("A file path is required"));
        }
        let raw = expand(value);
        if raw.is_relative() && hidden(&raw) {
            return Err(bad("Hidden files and directories are not allowed"));
        }
        let candidates: Vec<PathBuf> = if raw.is_absolute() {
            vec![raw]
        } else {
            self.roots.iter().map(|root| root.join(&raw)).collect()
        };
        let mut missing = None;
        for candidate in candidates {
            let mut full = absolute(&candidate);
            for (supplied, root) in &self.aliases {
                if let Ok(rest) = full.strip_prefix(supplied) {
                    full = if rest.as_os_str().is_empty() { root.clone() } else { root.join(rest) };
                    break;
                }
            }
            let Some(root) = self.roots.iter().find(|root| full.starts_with(root)) else { continue };
            if let Some(link) = symlink_component(&full) {
                return Err(bad(format!("Symlink paths are not allowed: {}", link.display())));
            }
            if full.strip_prefix(root).is_ok_and(hidden) {
                return Err(bad("Hidden files and directories are not allowed"));
            }
            if (must_exist && !full.exists()) || (!must_exist && !full.parent().is_some_and(Path::is_dir)) {
                let what = if must_exist { "File not found" } else { "The folder for this file does not exist" };
                missing.get_or_insert_with(|| format!("{what}: {value}"));
                continue;
            }
            let resolved = if must_exist || full.exists() {
                canonical(&full)
            } else {
                canonical(full.parent().expect("checked")).map(|parent| parent.join(full.file_name().unwrap_or_default()))
            };
            let Ok(resolved) = resolved else { continue };
            if let Ok(rest) = resolved.strip_prefix(root) {
                if hidden(rest) {
                    return Err(bad("Hidden files and directories are not allowed"));
                }
                return Ok(full);
            }
        }
        Err(bad(missing.unwrap_or_else(|| "Path is outside the configured workspace roots".into())))
    }

    /// Resolve a path the agent may write a note to.
    pub fn resolve_note(&self, value: &str, must_exist: bool) -> Result<PathBuf> {
        let path = self.resolve(value, must_exist)?;
        if !is_note(&path) {
            return Err(bad("Agents can only write notes (.md, .markdown, .smd, .reze, .fmd, .txt)"));
        }
        Ok(path)
    }

    pub fn display(&self, path: &Path) -> String {
        self.roots.iter().find_map(|root| path.strip_prefix(root).ok()).unwrap_or(path).display().to_string()
    }

    fn entry(&self, value: &str) -> Result<(PathBuf, Entry)> {
        let path = self.resolve(value, true)?;
        let entry = load(&path)?;
        Ok((path, entry))
    }

    /// The entry, if it is still the revision the caller read.
    fn expect(&self, path: &Path, revision: &str, stale: &str) -> Result<Entry> {
        let entry = load(path)?;
        if entry.revision != revision {
            return Err(Error::conflict(stale));
        }
        Ok(entry)
    }

    pub fn inspect(&self, value: &str) -> Result<Value> {
        let (path, entry) = self.entry(value)?;
        let outline = source::outline(&entry.text, 0, source::MAX_OUTLINE_PAGE)?;
        let format = if entry.portable || portable_name(&path) { "reze" } else { "markdown" };
        let mut result = object(json!({"path": self.display(&path), "format": format, "portable": entry.portable,
            "revision": entry.revision, "sha256": entry.revision, "bytes": entry.size,
            "characters": entry.text.chars().count(), "lines": source::lines(&entry.text).count(),
            "heading_count": outline["total"], "headings": outline["headings"],
            "headings_truncated": outline["truncated"], "next_heading_offset": outline["nextOffset"]}));
        let (assets, count) = self.asset_page(&path, &entry, 0, 40);
        result.extend(object(json!({"assets": assets, "asset_count": count})));
        if let Some(properties) = properties(&entry.text) {
            result.insert("properties".into(), properties);
        }
        Ok(result.into())
    }

    /// `result` with this note's name and revision.
    fn about(&self, path: &Path, revision: &str, mut result: Map<String, Value>) -> Value {
        result.insert("path".into(), self.display(path).into());
        result.insert("revision".into(), revision.into());
        result.into()
    }

    pub fn read(&self, value: &str, offset: i64, limit: i64, heading: Option<&Value>, view: &str) -> Result<Value> {
        let (path, entry) = self.entry(value)?;
        let mut page = source::read(&entry.text, offset, limit, heading, view)?;
        page.remove("heading");
        Ok(self.about(&path, &entry.revision, page))
    }

    pub fn search(&self, value: &str, query: &str, options: source::Search) -> Result<Value> {
        let (path, entry) = self.entry(value)?;
        let mut result = source::search(&entry.text, query, options)?;
        result.insert("query".into(), query.into());
        Ok(self.about(&path, &entry.revision, result))
    }

    pub fn create(&self, value: &str, content: &str) -> Result<Value> {
        let path = self.resolve_note(value, false)?;
        if content.len() > MAX_MARKDOWN {
            return Err(bad("content must be UTF-8 text no larger than 20 MB"));
        }
        let data = serialize(content, &BTreeMap::new(), portable_name(&path), false)?;
        let _lock = lock(&path)?;
        create_once(&path, &data)?;
        let revision = digest(&data);
        Ok(json!({"path": self.display(&path), "revision": revision, "sha256": revision, "bytes": data.len(),
            "characters": content.chars().count(), "created": true}))
    }

    /// Write `data` over `path` unless someone changed it meanwhile.
    fn commit(path: &Path, revision: &str, data: &[u8], changed: &str) -> Result<String> {
        if digest(&read_limited(path, MAX_FILE, "Document")?) != revision {
            return Err(Error::conflict(changed));
        }
        replace_file(path, data)?;
        Ok(digest(data))
    }

    pub fn patch(&self, value: &str, revision: &str, operations: &Value) -> Result<Value> {
        let path = self.resolve_note(value, true)?;
        if !valid_revision(revision) {
            return Err(bad("expected_revision must be the 64-character SHA-256 from inspect/read"));
        }
        let count = source::validate_operations(operations)?.len();
        let _lock = lock(&path)?;
        let entry = self.expect(&path, revision, "Document changed since it was read; inspect it again before editing")?;
        let (edited, results) = source::apply(&entry.text, operations)?;
        let data = serialize(&edited, &entry.assets, entry.portable, entry.bom)?;
        let next = Self::commit(&path, revision, &data, "Document changed during the edit; no changes were saved")?;
        Ok(json!({"path": self.display(&path), "previous_revision": revision, "revision": next, "sha256": next,
            "bytes": data.len(), "characters": edited.chars().count(), "operations": count, "applied": results.len(),
            "operation_results": results, "saved": true}))
    }

    /// A Markdown note's pictures are files its links name: those that
    /// exist and may be read (inside the roots, not hidden or linked).
    fn linked_pictures(&self, note: &Path, text: &str) -> Vec<(String, PathBuf)> {
        let folder = note.parent().unwrap_or(note);
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        for link in reze_core::image_sources(text) {
            if link.contains("://") || link.starts_with("//") || link.starts_with("data:") || reze_core::is_note_target(&link) {
                continue;
            }
            let local = link.split(['#', '?']).next().unwrap_or("");
            let Some(relative) = reze_document::links::percent_decode(local) else { continue };
            if relative.is_empty() || Path::new(&relative).is_absolute() || relative.starts_with(['/', '\\']) {
                continue;
            }
            let Ok(file) = self.resolve(&folder.join(&relative).to_string_lossy(), true) else { continue };
            if file.is_file() && mime_of(&file).is_some() && !found.iter().any(|(name, _)| *name == link) {
                found.push((link, file));
            }
        }
        found
    }

    /// One page of a note's pictures, and how many there are.
    fn asset_page(&self, note: &Path, entry: &Entry, offset: usize, limit: usize) -> (Vec<Value>, usize) {
        if entry.portable {
            let page = entry.assets.iter().skip(offset).take(limit).map(|(name, data)| match reze_portable::image_bytes(data) {
                Ok((mime, bytes)) => asset_record(name, Some((mime, &bytes))),
                Err(_) => asset_record(name, None),
            }).collect();
            return (page, entry.assets.len());
        }
        let linked = self.linked_pictures(note, &entry.text);
        let page = linked.iter().skip(offset).take(limit).map(|(name, file)| {
            let data = read_limited(file, MAX_IMAGE, "Asset").ok();
            let mut record = asset_record(name, data.as_deref().zip(mime_of(file)).map(|(data, mime)| (mime, data)));
            record["file"] = self.display(file).into();
            record
        }).collect();
        (page, linked.len())
    }

    /// A picture of the note, held in it or (Markdown) linked beside it.
    pub fn note_picture(&self, note: &Path, entry: &Entry, name: &str) -> Result<(String, Vec<u8>)> {
        let missing = || bad("Asset not found; call document_assets for exact names");
        if entry.portable {
            let data = entry.assets.get(name).ok_or_else(missing)?;
            let (mime, bytes) = reze_portable::image_bytes(data).map_err(|error| bad(error.to_string()))?;
            return Ok((mime.to_owned(), bytes));
        }
        let (_, file) = self.linked_pictures(note, &entry.text).into_iter()
            .find(|(link, _)| link == name || digest(link.as_bytes()) == name).ok_or_else(missing)?;
        Ok((mime_of(&file).ok_or_else(missing)?.to_owned(), read_limited(&file, MAX_IMAGE, "Asset")?))
    }

    pub fn page_of_assets(&self, note: &Path, entry: &Entry, offset: i64, limit: i64) -> Result<Map<String, Value>> {
        if offset < 0 || !(1..=50).contains(&limit) {
            return Err(bad("asset offset must be nonnegative and limit must be 1–50"));
        }
        let (page, total) = self.asset_page(note, entry, offset as usize, limit as usize);
        let next = offset as usize + page.len();
        Ok(object(json!({"assets": page, "total": total, "next_offset": (next < total).then_some(next)})))
    }

    pub fn assets(&self, value: &str, offset: i64, limit: i64) -> Result<Value> {
        let (path, entry) = self.entry(value)?;
        let page = self.page_of_assets(&path, &entry, offset, limit)?;
        Ok(self.about(&path, &entry.revision, page))
    }

    /// An asset's bytes, only when asked for by name.
    pub fn read_asset(&self, value: &str, name: &str, revision: &str) -> Result<(String, Vec<u8>)> {
        let (path, entry) = self.entry(value)?;
        if entry.revision != revision {
            return Err(Error::conflict("Document changed since it was read; inspect again before extracting"));
        }
        self.note_picture(&path, &entry, name)
    }

    pub fn attach(&self, value: &str, asset: &str, revision: &str, name: Option<&str>) -> Result<Value> {
        let path = self.resolve_note(value, true)?;
        let asset = self.resolve(asset, true)?;
        self.attach_file(path, &asset, revision, name)
    }

    /// `attach` with both files already checked.
    pub fn attach_file(&self, path: PathBuf, asset: &Path, revision: &str, name: Option<&str>) -> Result<Value> {
        let (mime, bytes) = picture(asset)?;
        let extension = extension(asset);
        let sha = digest(&bytes);
        let original = asset.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut filename = name.filter(|n| !n.is_empty()).unwrap_or(&original).to_owned();
        if name.is_none_or(str::is_empty) && !valid_asset(&filename) {
            filename = safe_name(&filename, &sha);
        }
        let simple = "Asset name must be a simple filename (letters, digits, dot, underscore, hyphen)";
        if !valid_asset(&filename) {
            return Err(bad(simple));
        }
        match Path::new(&filename).extension() {
            None => {
                filename = format!("{filename}.{extension}");
                if !valid_asset(&filename) {
                    return Err(bad(simple));
                }
            }
            Some(_) if reze_portable::asset_mime(&filename) != Some(mime) => {
                return Err(bad("Asset name extension must match the image type"));
            }
            Some(_) => {}
        }
        let link = format!("assets/{filename}");
        let alt = stem(Path::new(name.filter(|n| !n.is_empty()).unwrap_or(&original)));
        let _lock = lock(&path)?;
        let entry = self.expect(&path, revision, "Document changed since it was read; inspect it again before editing")?;
        let mut result = object(json!({"path": self.display(&path), "asset": asset_record(&link, Some((mime, &bytes))),
            "previous_revision": revision, "saved": true, "link": link, "markdown": image_markdown(&alt, &link)}));
        gif_info(&mut result, mime, &bytes);
        if entry.portable {
            if entry.assets.contains_key(&link) {
                return Err(bad(format!("An asset named {link} already exists; choose another name")));
            }
            let mut assets = entry.assets.clone();
            assets.insert(link.clone(), reze_portable::asset_data(&link, &bytes).map_err(|e| bad(e.to_string()))?);
            let data = serialize(&entry.text, &assets, true, false)?;
            let next = Self::commit(&path, revision, &data, "Document changed during the edit; no changes were saved")?;
            result.insert("revision".into(), next.into());
        } else {
            // Markdown keeps its pictures in an `assets` folder beside the
            // note, as the editor does; the note text is unchanged.
            let folder = path.parent().unwrap_or(Path::new("/")).join("assets");
            if fs::symlink_metadata(&folder).is_ok_and(|meta| meta.file_type().is_symlink() || !meta.is_dir()) {
                return Err(bad("The note's assets path is not a plain folder"));
            }
            fs::create_dir_all(&folder)?;
            let target = self.resolve(&folder.join(&filename).to_string_lossy(), false)?;
            create_once(&target, &bytes)
                .map_err(|_| bad(format!("An asset named {link} already exists; choose another name")))?;
            result.insert("file".into(), self.display(&target).into());
            result.insert("revision".into(), revision.into());
        }
        Ok(result.into())
    }

    /// Replace one asset's bytes; the note text and other assets are unchanged.
    pub fn replace_asset(&self, value: &str, id: &str, asset: &str, revision: &str) -> Result<Value> {
        let path = self.resolve_note(value, true)?;
        let asset = self.resolve(asset, true)?;
        self.replace_file_asset(path, id, &asset, revision)
    }

    /// `replace_asset` with both files already checked.
    pub fn replace_file_asset(&self, path: PathBuf, id: &str, asset: &Path, revision: &str) -> Result<Value> {
        let bytes = read_limited(asset, MAX_IMAGE, "Replacement asset")?;
        let mime = mime_of(asset).ok_or_else(|| bad("Replacement type must be PNG, JPEG, SVG, GIF, WebP, or AVIF"))?;
        let bytes = if mime == "image/svg+xml" {
            reze_portable::inert_svg_bytes(&bytes).ok_or_else(|| bad("The replacement SVG is not a self-contained SVG image"))?
        } else {
            bytes
        };
        if id.is_empty() || id.len() > 256 {
            return Err(bad("asset_id must be an exact ID or asset name from document_assets"));
        }
        let _lock = lock(&path)?;
        let entry = self.expect(&path, revision, "Document changed since it was read; inspect again before replacing an asset")?;
        if !entry.portable {
            // A Markdown note's picture is the file it links to.
            let (name, file) = self.linked_pictures(&path, &entry.text).into_iter()
                .find(|(name, _)| name == id || digest(name.as_bytes()) == id)
                .ok_or_else(|| bad("The note links to no such picture; list them with document_assets"))?;
            if mime_of(&file) != Some(mime) {
                return Err(bad("Replacement image must keep the current asset MIME type and extension"));
            }
            if mime != "image/svg+xml" && reze_portable::sniff_image(&bytes) != Some(mime) {
                return Err(bad("Asset contents do not match its extension; convert or rename the image first"));
            }
            let changed = read_limited(&file, MAX_IMAGE, "Asset")? != bytes;
            if changed {
                replace_file(&file, &bytes)?;
            }
            return Ok(json!({"path": self.display(&path), "asset": asset_record(&name, Some((mime, &bytes))),
                "file": self.display(&file), "previous_revision": revision, "revision": revision, "saved": changed, "changed": changed}));
        }
        let name = if entry.assets.contains_key(id) {
            id.to_owned()
        } else {
            entry.assets.keys().find(|name| digest(name.as_bytes()) == id).cloned()
                .ok_or_else(|| bad("Asset ID is not present in the current document"))?
        };
        if reze_portable::asset_mime(&name) != Some(mime) {
            return Err(bad("Replacement image must keep the current asset MIME type and extension"));
        }
        if mime != "image/svg+xml" && reze_portable::sniff_image(&bytes) != Some(mime) {
            return Err(bad("Asset contents do not match its extension; convert or rename the image first"));
        }
        let (old_mime, old) = reze_portable::image_bytes(&entry.assets[&name]).map_err(|e| bad(e.to_string()))?;
        if old_mime != mime {
            return Err(bad("Asset reference MIME type is inconsistent with its extension"));
        }
        if old == bytes {
            return Ok(json!({"path": self.display(&path), "asset": asset_record(&name, Some((mime, &old))),
                "previous_revision": revision, "revision": revision, "saved": false, "changed": false}));
        }
        let mut assets = entry.assets.clone();
        assets.insert(name.clone(), format!("data:{mime};base64,{}", base64_encode(&bytes)));
        let data = serialize(&entry.text, &assets, true, false)?;
        let next = Self::commit(&path, revision, &data, "Document changed during replacement; no changes were saved")?;
        Ok(json!({"path": self.display(&path), "asset": asset_record(&name, Some((mime, &bytes))),
            "previous_revision": revision, "revision": next, "saved": true, "changed": true}))
    }

    pub fn extract(&self, value: &str, name: &str, output: &str, revision: &str) -> Result<Value> {
        let path = self.resolve(value, true)?;
        let output = self.resolve(output, false)?;
        if output == path {
            return Err(bad("Extraction output must be a separate path"));
        }
        let entry = self.expect(&path, revision, "Document changed since it was read; inspect it again before extracting")?;
        let (mime, mut bytes) = self.note_picture(&path, &entry, name)?;
        if mime_of(&output) != Some(mime.as_str()) {
            return Err(bad("Extraction output must keep the image's extension (for example .png)"));
        }
        if mime == "image/svg+xml" {
            // A standalone .svg opens in browsers: write only inert SVG.
            bytes = reze_portable::inert_svg_bytes(&bytes).ok_or_else(|| bad("This SVG asset is not a self-contained SVG image"))?;
        }
        create_once(&output, &bytes).map_err(|error| match error.kind {
            "FileExists" => Error::exists("Extraction never overwrites an existing file"),
            _ => error,
        })?;
        Ok(json!({"path": self.display(&output), "asset": name, "bytes": bytes.len(), "sha256": digest(&bytes), "extracted": true}))
    }

    /// The note's [[wikilinks]] and relative note links, and what each names.
    pub fn links(&self, value: &str, offset: i64, limit: i64) -> Result<Value> {
        if offset < 0 || !(1..=200).contains(&limit) {
            return Err(bad("links offset must be nonnegative and limit must be 1–200"));
        }
        let (path, entry) = self.entry(value)?;
        let found = note_links(&entry.text);
        let parent = path.parent().unwrap_or(&path).to_path_buf();
        let root = self.roots.iter().find(|root| path.starts_with(root)).cloned().unwrap_or_else(|| parent.clone());
        let mut notes = None;
        let page: Vec<Value> = found.iter().skip(offset as usize).take(limit as usize).map(|link| {
            let mut record = link.clone();
            let wiki = record["kind"] == "wikilink";
            let target = record["target"].as_str().unwrap_or("").to_owned();
            let resolved = self.linked(&target, wiki, &parent, &root, &mut notes);
            record.insert("resolved".into(), resolved.map(|path| self.display(&path)).into());
            Value::Object(record)
        }).collect();
        let next = offset as usize + limit as usize;
        Ok(json!({"path": self.display(&path), "revision": entry.revision, "links": page, "total": found.len(),
            "next_offset": (next < found.len()).then_some(next)}))
    }

    fn linked(&self, target: &str, wiki: bool, parent: &Path, root: &Path, notes: &mut Option<Vec<PathBuf>>) -> Option<PathBuf> {
        let target = if wiki { target.to_owned() } else { reze_document::links::percent_decode(target)? };
        let relative = Path::new(&target);
        if relative.is_absolute() {
            return None;
        }
        let mut names = vec![target.clone()];
        if wiki && !is_note(relative) {
            names = ["md", "reze", "smd", "markdown", "fmd", "txt"].iter().map(|e| format!("{target}.{e}")).collect();
        }
        for folder in [parent, root] {
            for name in &names {
                if let Ok(path) = self.resolve(&folder.join(name).to_string_lossy(), true) {
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
        if !wiki {
            return None;
        }
        let notes = notes.get_or_insert_with(|| reze_document::switcher::walk_with(root, crate::switcher::is_note, |_| {}));
        let fold = |text: &str| text.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect::<String>();
        let wanted: Vec<String> = names.iter().map(|name| fold(&name.replace('\\', "/"))).collect();
        notes.iter()
            .filter(|path| {
                let inside = fold(&path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/"));
                wanted.iter().any(|name| inside == *name || inside.ends_with(&format!("/{name}")))
            })
            .filter_map(|path| self.resolve(&path.to_string_lossy(), true).ok())
            .min_by_key(|path| (path.parent() != Some(parent), path.components().count(), path.clone()))
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The front matter's title, authors and tags.
pub fn properties(text: &str) -> Option<Value> {
    let metadata = reze_core::frontmatter::parse_frontmatter(text)?.metadata;
    let mut result = Map::new();
    let short = |text: &str, limit: usize| text.chars().take(limit).collect::<String>();
    if let Some(title) = metadata.title.filter(|t| !t.is_empty()) {
        result.insert("title".into(), short(&title, 300).into());
    }
    if !metadata.authors.is_empty() {
        let authors: Vec<String> = metadata.authors.iter().take(20).map(|a| short(a, 200)).collect();
        result.insert("author".into(), short(&authors.join(", "), 500).into());
        result.insert("authors".into(), json!(authors));
    }
    if !metadata.keywords.is_empty() {
        result.insert("tags".into(), json!(metadata.keywords.iter().take(50).map(|t| short(t, 100)).collect::<Vec<_>>()));
    }
    (!result.is_empty()).then_some(Value::Object(result))
}

/// `[[Wikilinks]]` (with #heading, #^block and |alias) and relative Markdown
/// links to notes, in order, outside code.
pub fn note_links(text: &str) -> Vec<Map<String, Value>> {
    use regex::Regex;
    use std::sync::LazyLock;
    static WIKI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(!?)\[\[([^\[\]\n|#^]*)((?:#\^?[^\[\]\n|]*)?)(?:\|([^\[\]\n]*))?\]\]").expect("fixed")
    });
    static MARKDOWN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[([^\[\]\n]*)\]\(<?([^()<>\s]+|[^()<>\n]+?)>?\)").expect("fixed")
    });
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("fixed"));
    let code: Vec<std::ops::Range<usize>> = pulldown_cmark::Parser::new(text).into_offset_iter()
        .filter(|(event, _)| matches!(event, pulldown_cmark::Event::Code(_) | pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))))
        .map(|(_, range)| range)
        .collect();
    let in_code = |at: usize| code.iter().any(|range| range.contains(&at));
    let position = |byte: usize| text[..byte].chars().count();
    let mut links: Vec<(usize, Map<String, Value>)> = Vec::new();
    for found in WIKI.captures_iter(text) {
        let whole = found.get(0).expect("match");
        let target = found[2].trim();
        if in_code(whole.start()) || !found[1].is_empty() || target.is_empty() {
            continue;
        }
        let mut record = object(json!({"kind": "wikilink", "target": target, "source": whole.as_str(), "offset": position(whole.start())}));
        let fragment = &found[3];
        if let Some(block) = fragment.strip_prefix("#^") {
            record.insert("block".into(), block.into());
        } else if let Some(heading) = fragment.strip_prefix('#') {
            record.insert("heading".into(), heading.into());
        }
        if let Some(alias) = found.get(4).filter(|a| !a.as_str().is_empty()) {
            record.insert("alias".into(), alias.as_str().into());
        }
        links.push((whole.start(), record));
    }
    for found in MARKDOWN.captures_iter(text) {
        let whole = found.get(0).expect("match");
        let destination = found[2].trim();
        if text[..whole.start()].ends_with('!') || in_code(whole.start()) || SCHEME.is_match(destination) || destination.starts_with('#') {
            continue;
        }
        let (target, fragment) = destination.split_once('#').unwrap_or((destination, ""));
        if !is_note(Path::new(target)) {
            continue;
        }
        let mut record = object(json!({"kind": "markdown", "target": target, "source": whole.as_str(), "offset": position(whole.start())}));
        if !fragment.is_empty() {
            record.insert("heading".into(), fragment.into());
        }
        links.push((whole.start(), record));
    }
    links.sort_by_key(|(at, _)| *at);
    links.into_iter().map(|(_, record)| record).collect()
}
