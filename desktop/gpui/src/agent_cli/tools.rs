//! The ten MCP tools (0.8's `mcp_server.py`). `agent mcp` serves them and
//! `agent call` runs the same code once.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::live::{params, Live, UNAVAILABLE_REASON};
use super::source::{self, object};
use super::store::{self, Store};
use super::{animate, export, tab_files, Error, Result};

pub const INSTRUCTIONS: &str = "Use bounded reads and search before editing. Every edit requires the current SHA-256 revision; inspect again after a revision conflict.";
const MAX_IMAGE: usize = 8 * 1024 * 1024;

pub enum Block {
    Text(String),
    /// Base64 data and its MIME type.
    Image(String, String),
}

pub struct Reply {
    pub content: Vec<Block>,
    pub structured: Option<Value>,
    pub is_error: bool,
}

fn bad(message: impl Into<String>) -> Error {
    Error::document(message)
}

/// Name, description, required arguments and the arguments' schemas.
fn definitions() -> Vec<(&'static str, &'static str, &'static [&'static str], Value)> {
    let text = || json!({"type": "string"});
    let number = || json!({"type": "integer"});
    let flag = || json!({"type": "boolean"});
    let path = || json!({"type": "string", "description": "A note inside a workspace root, or tab:<id> from list_sessions"});
    vec![
        ("list_sessions", "List currently open desktop tabs, including unsaved source and revision IDs.", &[], json!({})),
        ("view_current", "Use FIRST for the current Reze page or highlighted text. Returns readingContext JSON and an optional viewport image.", &[],
            json!({"path": text(), "tabId": text(), "deviceId": text(), "width": number(), "quality": {"type": "string", "enum": ["standard", "high"]},
                "includeImage": flag(), "include_image": flag()})),
        ("document_inspect", "Return a document digest, bounded heading outline, and asset metadata.", &["path"], json!({"path": path()})),
        ("document_read", "Read a bounded source page; fenced SVG bodies are elided unless view='source'.", &["path"],
            json!({"path": path(), "offset": number(), "limit": number(),
                "heading": {"anyOf": [{"type": "integer"}, {"type": "string"}], "description": "Outline index, exact title, slug or section number"},
                "view": {"type": "string", "enum": ["prose", "source"]}})),
        ("document_search", "Find paginated source matches with optional word, case, regex and diagram filters.", &["path", "query"],
            json!({"path": path(), "query": text(), "limit": number(), "context": number(), "offset": number(),
                "case_sensitive": flag(), "whole_word": flag(), "regex": flag(), "exclude_diagrams": flag()})),
        ("document_action", "Create/open/save/export notes, read context/diagrams, review fixes, list links, or poll. format: md or reze for create_document/save_document; pdf, reze, md or mdzip for export; save_document writes the note's own file, or with save_as, another filename or format a new copy the tab moves to (nothing is overwritten); a tab export writes a new file beside its note (or output_path) and is finished on return (\"reze\" is the portable note with its images; \"smd\" is its old name). action=\"links\" (path, offset, limit): the note's [[wikilinks]] and relative note links, each with the workspace note it resolves to, or null.", &["action"],
            json!({"action": {"type": "string", "enum": ["links", "create", "create_document", "save_document", "open_document",
                    "activate_document", "close_document", "export", "export_document", "job_status", "list_diagrams",
                    "outline", "get_diagram", "get_context", "latex_review", "latex_apply", "list_devices"]},
                "path": path(), "content": text(), "title": text(), "output_path": text(), "filename": text(), "format": text(),
                "options": {"type": "object"}, "background": flag(), "save_as": flag(), "discard_changes": flag(),
                "expected_revision": text(), "repair_indices": {"type": "array", "items": {"type": "integer"}},
                "job_id": text(), "device_id": text(), "diagram_id": text(), "offset": number(), "limit": number()})),
        ("document_patch", "Apply exact-text or 1-based line edits atomically against a SHA-256 revision.", &["path", "expected_revision", "operations"],
            json!({"path": path(), "expected_revision": text(), "operations": {"type": "array", "items": {"type": "object"},
                "description": "{type:'replace',old,new,count?:1|'all',expectedCount?}, {type:'lines',start_line,end_line,text} or {type:'insert',line,text}"}})),
        ("document_assets", "List/replace a note's pictures; extract SVG as paginated XML text, raster as MCP image; preview shows one as a PNG (a GIF as a sheet of its frames).", &["path"],
            json!({"path": path(), "offset": number(), "limit": number(), "action": {"type": "string", "enum": ["list", "replace", "extract", "preview"]},
                "asset_name": text(), "expected_revision": text(), "asset_id": text(), "asset_path": text(),
                "source_offset": number(), "source_limit": number()})),
        ("document_attach_asset", "Attach an image file (PNG, JPEG, SVG, GIF incl. animated, WebP, AVIF) to a note. .reze: embedded as assets/<name>. .md: copied into the assets/ folder beside the note. Either way the result's `markdown` is the reference to insert with document_patch; the note text is not changed here.", &["path", "asset_path", "expected_revision"],
            json!({"path": path(), "asset_path": text(), "expected_revision": text(), "name": text()})),
        ("document_animate", "Make an animated GIF from SVG frames with Reze's own renderer and attach it to a note (like document_attach_asset: the result's `markdown` still has to be inserted with document_patch). Draw key poses only and set tween on a frame to glide to the next one (same markup, differing only in numbers and #rrggbb colours). Returns a sheet of the frames: look at it.", &["path", "expected_revision", "frames"],
            json!({"path": path(), "expected_revision": text(), "name": text(), "replace": flag(),
                "width": {"type": "integer", "description": "Pixels; default twice the SVG's width, at most 1280"}, "loop": flag(), "background": text(),
                "frames": {"type": "array", "maxItems": 120, "items": {"type": "object", "properties": {
                    "svg": text(), "svg_path": text(), "delay_ms": number(), "tween": number(), "tween_delay_ms": number(),
                    "ease": {"type": "string", "enum": ["in-out", "linear", "in", "out"]}, "hidden": flag()}}}})),
        ("document_view", "Return a current viewport or one requested rendered diagram as MCP image content.", &["path"],
            json!({"path": path(), "width": number(), "diagram_id": text(), "expected_revision": text()})),
    ]
}

/// Each tool's name, description and input schema.
pub fn schemas() -> Vec<(&'static str, &'static str, Value)> {
    definitions().into_iter().map(|(name, about, required, properties)| {
        (name, about, json!({"type": "object", "properties": properties, "required": required}))
    }).collect()
}

/// A tool's arguments, typed. `null` is the same as leaving one out.
struct Args<'a>(&'a Map<String, Value>);

impl<'a> Args<'a> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }
    fn typed<T>(&self, key: &str, what: &str, read: impl Fn(&'a Value) -> Option<T>) -> Result<Option<T>> {
        match self.get(key) {
            None => Ok(None),
            Some(value) => read(value).map(Some).ok_or_else(|| bad(format!("{key} must be {what}"))),
        }
    }
    fn text(&self, key: &str) -> Result<Option<&'a str>> {
        self.typed(key, "text", Value::as_str)
    }
    fn required(&self, key: &str) -> Result<&'a str> {
        self.text(key)?.ok_or_else(|| bad(format!("{key} is required")))
    }
    fn number(&self, key: &str, default: i64) -> Result<i64> {
        Ok(self.typed(key, "a whole number", Value::as_i64)?.unwrap_or(default))
    }
    fn flag(&self, key: &str, default: bool) -> Result<bool> {
        Ok(self.typed(key, "a boolean", Value::as_bool)?.unwrap_or(default))
    }
    /// A revision, required by `what`.
    fn revision(&self, what: &str) -> Result<&'a str> {
        self.get("expected_revision").and_then(Value::as_str).filter(|r| store::valid_revision(r))
            .ok_or_else(|| bad(what.to_owned()))
    }
}

fn check(ok: bool, message: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(bad(message)) }
}

fn bounded(value: Value, limit: usize) -> Result<Value> {
    if value.to_string().len() > limit {
        return Err(bad("Live bridge result exceeded the 64 KB tool-output limit"));
    }
    Ok(value)
}

fn pick(value: &Value, keys: &[&str]) -> Map<String, Value> {
    keys.iter().filter_map(|&key| value.get(key).map(|v| (key.to_owned(), v.clone()))).collect()
}

/// A safe file name: no folders, not `.` or `..`.
fn basename(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 160 && !matches!(name, "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn note_suffix(name: &str) -> bool {
    Path::new(name).extension().is_none() || store::is_note(Path::new(name))
}

/// The action's format as the app names it.
fn create_format(format: Option<&str>) -> Result<Option<&str>> {
    match format {
        None => Ok(None),
        Some("md" | "reze" | "smd") => Ok(format.map(|f| if f == "smd" { "reze" } else { f })),
        Some(_) => Err(bad("format must be md or reze")),
    }
}

fn image_reply(data: &[u8], mime: &str, metadata: Value) -> Result<Reply> {
    let magic: &[u8] = match mime {
        "image/png" => b"\x89PNG\r\n\x1a\n",
        "image/jpeg" => b"\xff\xd8\xff",
        _ => b"",
    };
    check(!data.is_empty() && data.len() <= MAX_IMAGE, "Image data must be non-empty and no larger than 8 MB")?;
    check(data.starts_with(magic), "Asset bytes do not match their image type")?;
    Ok(Reply {
        content: vec![Block::Text(metadata.to_string()), Block::Image(STANDARD.encode(data), mime.to_owned())],
        structured: None,
        is_error: false,
    })
}

/// SVG as paged XML text: clients commonly reject it as an image.
fn svg_reply(data: &[u8], mut metadata: Map<String, Value>, offset: i64, limit: i64) -> Result<Reply> {
    check(!data.is_empty() && data.len() <= 25 * 1024 * 1024, "SVG asset must be nonempty and no larger than 25 MB")?;
    check(offset >= 0, "SVG source offset must be nonnegative")?;
    check((1..=12_000).contains(&limit), "SVG source limit must be 1–12000 characters")?;
    let text = std::str::from_utf8(data).map_err(|_| bad("SVG source must be valid UTF-8"))?;
    check(text.chars().take(4096).collect::<String>().to_lowercase().contains("<svg"), "Asset does not contain SVG source")?;
    let total = text.chars().count();
    let page: String = text.chars().skip(offset as usize).take(limit as usize).collect();
    let end = offset as usize + page.chars().count();
    metadata.extend(object(json!({"source": page, "offset": offset, "totalLength": total,
        "next_offset": (end < total).then_some(end), "truncated": end < total})));
    Ok(Reply { content: vec![Block::Text(Value::from(metadata).to_string())], structured: None, is_error: false })
}

fn looks_like_host_path(value: &str) -> bool {
    Path::new(value).is_absolute() || value.starts_with('~') || value.starts_with('/') || value.starts_with(r"\\")
        || (value.len() > 2 && value.as_bytes()[0].is_ascii_alphabetic() && value.as_bytes()[1] == b':'
            && matches!(value.as_bytes()[2], b'/' | b'\\'))
}

/// Absolute host paths in results become their file names: remote clients
/// have no business learning this computer's folder layout.
pub fn redact_host_paths(value: &mut Value, depth: usize) {
    if depth > 8 {
        return;
    }
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let named = matches!(key.as_str(), "path" | "filePath" | "file_path" | "outputPath" | "output_path" | "savedPath" | "saved_path" | "oldPath" | "newPath");
                match item.as_str().filter(|text| named && !text.is_empty() && looks_like_host_path(text)) {
                    Some(text) => {
                        let name = text.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_owned();
                        *item = name.into();
                    }
                    None => redact_host_paths(item, depth + 1),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| redact_host_paths(item, depth + 1)),
        _ => {}
    }
}

/// Without roots, a note may show pictures from its folder and the folders
/// above it up to the home directory, never hidden ones or through links.
fn unrooted_scope(note: &Path) -> PathBuf {
    let folder = store::absolute(note.parent().unwrap_or(note));
    match store::home().map(|home| store::absolute(&home)) {
        Some(home) if folder.starts_with(&home) => home,
        _ => folder,
    }
}

/// The first local picture `source` shows from outside the agent's scope.
///
/// The app draws any picture a note names. An agent that could edit a note to
/// name a private picture and then capture or export the tab would read files
/// it was never given.
pub fn picture_outside_scope(text: &str, note: &str, roots: &[PathBuf]) -> Option<String> {
    let note = (!note.is_empty()).then(|| Path::new(note));
    let mut scope: Option<Store> = None;
    for destination in smd_core::image_sources(text) {
        let lower = destination.to_ascii_lowercase();
        if ["data:", "http://", "https://", "//"].iter().any(|p| lower.starts_with(p)) {
            continue;
        }
        let raw = if lower.starts_with("file:") {
            let rest = destination[5..].trim_start_matches('/');
            let rest = rest.split(['?', '#']).next().unwrap_or("");
            let decoded = smd_document::links::percent_decode(rest).unwrap_or_else(|| rest.to_owned());
            if decoded.as_bytes().get(1) == Some(&b':') { decoded } else { format!("/{decoded}") }
        } else if destination.contains("://") {
            continue; // Another scheme: the app loads no such picture.
        } else {
            let local = destination.split(['#', '?']).next().unwrap_or("");
            smd_document::links::percent_decode(local).unwrap_or_else(|| local.to_owned())
        };
        if raw.is_empty() {
            continue;
        }
        let mut candidate = PathBuf::from(&raw);
        if !(candidate.is_absolute() || raw.starts_with('/')) {
            let Some(note) = note else { continue };
            candidate = note.parent().unwrap_or(note).join(candidate);
        }
        if candidate.symlink_metadata().is_err() {
            continue; // Nothing to show, so nothing to read.
        }
        if scope.is_none() {
            let folders: Vec<String> = if roots.is_empty() {
                match note {
                    Some(note) => vec![unrooted_scope(note).to_string_lossy().into_owned()],
                    None => return Some(destination),
                }
            } else {
                roots.iter().map(|root| root.to_string_lossy().into_owned()).collect()
            };
            scope = Store::new(&folders, false).ok();
        }
        let allowed = scope.as_ref().is_some_and(|scope| scope.resolve(&candidate.to_string_lossy(), true).is_ok());
        if !allowed {
            return Some(destination);
        }
    }
    None
}

pub struct Toolbox {
    pub store: Store,
    pub live: Option<Live>,
    /// Answering other machines: no host paths, no unrooted host files.
    pub remote: bool,
}

/// What a live operation does, which decides what it is checked for.
#[derive(PartialEq, Clone, Copy)]
enum Use {
    Read,
    Edit,
    Picture,
}

impl Toolbox {
    pub fn call(&self, name: &str, arguments: &Value) -> Reply {
        let empty = Map::new();
        let args = Args(arguments.as_object().unwrap_or(&empty));
        match self.run(name, &args) {
            Ok(mut reply) => {
                if self.remote {
                    if let Some(value) = &mut reply.structured {
                        redact_host_paths(value, 0);
                        reply.content = vec![Block::Text(value.to_string())];
                    }
                }
                reply
            }
            Err(error) => {
                let mut message = error.message;
                if self.remote {
                    for root in &self.store.roots {
                        message = message.replace(&*root.to_string_lossy(), "<root>");
                    }
                }
                Reply { content: vec![Block::Text(format!("Error executing tool {name}: {message}"))], structured: None, is_error: true }
            }
        }
    }

    fn value(value: Value) -> Result<Reply> {
        Ok(Reply { content: vec![Block::Text(value.to_string())], structured: Some(value), is_error: false })
    }

    fn run(&self, name: &str, args: &Args) -> Result<Reply> {
        match name {
            "list_sessions" => Self::value(self.list_sessions()?),
            "view_current" => self.view_current(args),
            "document_inspect" => Self::value(self.inspect(args.required("path")?)?),
            "document_read" => Self::value(self.read(args)?),
            "document_search" => Self::value(self.search(args)?),
            "document_action" => Self::value(self.action(args)?),
            "document_patch" => Self::value(self.patch(args)?),
            "document_assets" => self.assets(args),
            "document_attach_asset" => Self::value(self.attach(args)?),
            "document_view" => self.view(args),
            "document_animate" => self.animate(args),
            _ => Err(bad(format!("Unknown tool: {name}"))),
        }
    }

    fn live_id(target: &str) -> Result<Option<&str>> {
        match target.strip_prefix("tab:") {
            None => Ok(None),
            Some("") => Err(bad("Live tab target is missing its session-qualified id")),
            Some(id) => Ok(Some(id)),
        }
    }

    fn live(&self) -> Result<&Live> {
        self.live.as_ref().ok_or_else(|| bad("Live tabs are unavailable in this server; use the desktop app's agent bridge"))
    }

    /// With roots, a live tab is served only when its file is inside them.
    /// Unsaved tabs have no file yet.
    fn in_scope(&self, row: &Value) -> bool {
        self.store.roots.is_empty() || match &row["path"] {
            Value::Null => true,
            Value::String(path) => path.is_empty() || self.store.resolve(path, false).is_ok(),
            _ => false,
        }
    }

    fn tabs(&self) -> Result<Value> {
        let mut listed = self.live()?.list_tabs();
        if let Some(tabs) = listed["tabs"].as_array_mut() {
            tabs.retain(|tab| self.in_scope(tab));
        }
        Ok(listed)
    }

    /// Keep a live operation on `tab` inside the roots before the app sees it.
    fn guard(&self, tab: &str, what: Use) -> Result<&Live> {
        let live = self.live()?;
        if self.store.roots.is_empty() && what == Use::Read {
            return Ok(live);
        }
        let tab = tab.strip_prefix("tab:").unwrap_or(tab);
        let listed = self.tabs()?;
        let row = listed["tabs"].as_array().and_then(|tabs| tabs.iter().find(|row| row["id"] == tab));
        let Some(row) = row else {
            return Err(bad(if self.store.roots.is_empty() {
                "Live tab is no longer open; call list_sessions again"
            } else {
                "This tab is not open or is outside the server's workspace roots; call list_sessions again"
            }));
        };
        let path = row["path"].as_str().unwrap_or("");
        if what == Use::Edit && !path.is_empty() && !store::is_note(Path::new(path)) {
            return Err(bad("Agents edit only notes (.md, .markdown, .smd, .reze, .fmd, .txt); this tab is another kind of file"));
        }
        if what == Use::Picture {
            let (text, _) = live.source(tab)?;
            if let Some(outside) = picture_outside_scope(&text, path, &self.store.roots) {
                let name: String = Path::new(&outside).file_name().unwrap_or_default().to_string_lossy().chars().take(120).collect();
                let (place, hint) = if self.store.roots.is_empty() {
                    ("the note's folders", " (not a hidden folder) or serve its folder with --root")
                } else {
                    ("the server's workspace roots", "")
                };
                return Err(bad(format!("This note shows a picture from outside {place} ({name:?}), so agents cannot capture or export it. Move the picture into the note's folder{hint}.")));
            }
        }
        Ok(live)
    }

    fn list_sessions(&self) -> Result<Value> {
        if self.live.is_none() {
            return Ok(json!({"sessions": [], "count": 0, "available": false, "reason": UNAVAILABLE_REASON}));
        }
        let mut listed = self.live()?.list_tabs();
        let mut hidden = 0;
        if let Some(tabs) = listed["tabs"].as_array_mut() {
            let open = tabs.len();
            tabs.retain(|tab| self.in_scope(tab));
            hidden = open - tabs.len();
        }
        let tabs = listed["tabs"].as_array().cloned().unwrap_or_default();
        let sessions: Vec<Value> = tabs.iter().filter_map(|tab| {
            let id: String = tab["id"].as_str()?.chars().take(300).collect();
            let mut row = object(json!({"id": id, "target": format!("tab:{id}")}));
            for (key, maximum) in [("windowId", 128), ("title", 200), ("path", 300), ("format", 24), ("revision", 64)] {
                if let Some(value) = tab[key].as_str() {
                    row.insert(key.into(), value.chars().take(maximum).collect::<String>().into());
                }
            }
            for key in ["isDirty", "active", "sourceLength"] {
                if let Some(value) = tab.get(key).filter(|v| v.is_boolean() || v.is_i64()) {
                    row.insert(key.into(), value.clone());
                }
            }
            Some(row.into())
        }).collect();
        let available = listed["available"].as_bool().unwrap_or(!sessions.is_empty());
        let mut result = json!({"sessions": sessions.iter().take(32).collect::<Vec<_>>(), "count": sessions.len(),
            "truncated": sessions.len() > 32, "available": available});
        // Say why a tab the person can see is not here.
        if hidden > 0 {
            result["hiddenOutsideRoots"] = hidden.into();
            result["hint"] = "Some open notes are outside this server's --root folders; add their folder with another --root".into();
        }
        if !available {
            result["reason"] = listed["reason"].as_str().unwrap_or(UNAVAILABLE_REASON).into();
        }
        Ok(result)
    }

    fn inspect(&self, path: &str) -> Result<Value> {
        let Some(tab) = Self::live_id(path)? else { return self.store.inspect(path) };
        let live = self.guard(tab, Use::Read)?;
        let (text, snapshot) = live.source(tab)?;
        let outline = source::outline(&text, 0, source::MAX_OUTLINE_PAGE)?;
        let headings: Vec<Value> = outline["headings"].as_array().into_iter().flatten()
            .map(|h| pick(h, &["index", "level", "title", "line", "start"]).into())
            .collect();
        let mut result = pick(&snapshot, &["windowId", "title", "path", "format", "isDirty", "revision"]);
        result.extend(object(json!({"id": tab, "sourceLength": text.chars().count(), "outline": headings,
            "outline_truncated": outline["truncated"], "heading_count": outline["total"], "target": path})));
        if let Some(properties) = store::properties(&text) {
            result.insert("properties".into(), properties);
        }
        bounded(result.into(), 64_000)
    }

    fn read(&self, args: &Args) -> Result<Value> {
        let path = args.required("path")?;
        let view = args.text("view")?.unwrap_or("prose");
        check(view == "prose" || view == "source", "view must be 'prose' or 'source'")?;
        let (offset, limit) = (args.number("offset", 0)?, args.number("limit", source::MAX_PAGE_CHARS)?);
        let heading = args.get("heading");
        let Some(tab) = Self::live_id(path)? else { return self.store.read(path, offset, limit, heading, view) };
        let mut page = object(self.guard(tab, Use::Read)?.read(tab, offset, limit, heading, view)?);
        if let Some(text) = page.remove("text") {
            page.insert("markdown".into(), text);
        }
        page.insert("target".into(), path.into());
        bounded(page.into(), 64_000)
    }

    fn search(&self, args: &Args) -> Result<Value> {
        let path = args.required("path")?;
        let query = args.required("query")?;
        let options = source::Search {
            limit: args.number("limit", 10)?,
            context: args.number("context", 100)?,
            offset: args.number("offset", 0)?,
            case_sensitive: args.flag("case_sensitive", false)?,
            whole_word: args.flag("whole_word", false)?,
            regex: args.flag("regex", false)?,
            exclude_diagrams: args.flag("exclude_diagrams", false)?,
        };
        let Some(tab) = Self::live_id(path)? else { return self.store.search(path, query, options) };
        let mut result = self.guard(tab, Use::Read)?.search(tab, query, options)?;
        result["target"] = path.into();
        bounded(result, 64_000)
    }

    fn patch(&self, args: &Args) -> Result<Value> {
        let path = args.required("path")?;
        let revision = args.required("expected_revision")?;
        let operations = args.get("operations").ok_or_else(|| bad("operations is required"))?;
        let Some(tab) = Self::live_id(path)? else { return self.store.patch(path, revision, operations) };
        source::validate_operations(operations)?;
        check(store::valid_revision(revision), "expected_revision must be the SHA-256 from the current tab")?;
        let result = self.guard(tab, Use::Edit)?.patch(tab, revision, operations)?;
        let mut status = pick(&result, &["revision", "characters", "sourceLength", "operations", "applied", "changed", "isDirty", "tabId"]);
        status.insert("target".into(), path.into());
        bounded(status.into(), 64_000)
    }

    fn attach(&self, args: &Args) -> Result<Value> {
        let path = args.required("path")?;
        let asset = args.required("asset_path")?;
        let revision = args.required("expected_revision")?;
        let name = args.text("name")?;
        let Some(tab) = Self::live_id(path)? else { return self.store.attach(path, asset, revision, name) };
        let asset = self.live_asset_path(asset)?;
        check(store::valid_revision(revision), "expected_revision must be the SHA-256 from the current tab")?;
        let note = self.guard(tab, Use::Edit)?.note(tab)?;
        let mut result = tab_files::attach(&self.store.roots, &note, &asset, revision, name)?;
        result["target"] = path.into();
        bounded(result, 64_000)
    }

    /// A host file a live tab is given: inside the roots when there are any.
    fn live_asset_path(&self, raw: &str) -> Result<String> {
        check(!raw.trim().is_empty() && raw.len() <= 4096 && !raw.contains('\0'), "asset_path must be a non-empty file path")?;
        if !self.store.roots.is_empty() {
            return Ok(self.store.resolve(raw, true)?.to_string_lossy().into_owned());
        }
        check(!self.remote, "This server has no workspace roots; remote clients cannot attach files from this computer")?;
        Ok(store::absolute(&store::expand(raw)).to_string_lossy().into_owned())
    }

    /// Draw the frames, then attach the GIF by the ordinary road.
    fn animate(&self, args: &Args) -> Result<Reply> {
        let path = args.required("path")?;
        let revision = args.revision("document_animate requires expected_revision from document_inspect")?;
        let name = animate::file_name(args.text("name")?)?;
        let replace = args.flag("replace", false)?;
        let read = |file: &str| {
            let file = self.live_asset_path(file)?;
            let data = store::read_limited(std::path::Path::new(&file), 512 * 1024, "Frame file")?;
            String::from_utf8(data).map_err(|_| bad("A frame file must be SVG text"))
        };
        let made = animate::render(args.0, &read)?;
        let (_folder, file) = animate::staged(&made, &name)?;
        let link = format!("assets/{name}");
        let mut result = match Self::live_id(path)? {
            Some(tab) => {
                let note = self.guard(tab, Use::Edit)?.note(tab)?;
                let file = file.to_string_lossy();
                let mut result = if replace {
                    tab_files::replace(&self.store.roots, &note, &link, &file, revision)?
                } else {
                    tab_files::attach(&self.store.roots, &note, &file, revision, Some(&name))?
                };
                result["target"] = path.into();
                result
            }
            None => {
                let note = self.store.resolve_note(path, true)?;
                if replace {
                    self.store.replace_file_asset(note, &link, &file, revision)?
                } else {
                    self.store.attach_file(note, &file, revision, Some(&name))?
                }
            }
        };
        for (key, value) in made.facts() {
            result[key] = value;
        }
        let (png, facts) = animate::sheet(&name, &made.gif)?;
        result["shown"] = facts.get("shown").cloned().unwrap_or_default();
        image_reply(&png, "image/png", bounded(result, 64_000)?)
    }

    fn assets(&self, args: &Args) -> Result<Reply> {
        let path = args.required("path")?;
        let action = args.text("action")?.unwrap_or("list");
        let tab = Self::live_id(path)?;
        let name = args.text("asset_name")?.filter(|s| !s.is_empty());
        let id = args.text("asset_id")?.filter(|s| !s.is_empty());
        if action == "list" {
            let (offset, limit) = (args.number("offset", 0)?, args.number("limit", 50)?);
            return match tab {
                Some(tab) => {
                    let note = self.guard(tab, Use::Picture)?.note(tab)?;
                    let mut page = tab_files::assets(&self.store.roots, &note, offset, limit)?;
                    page.insert("target".into(), path.into());
                    Self::value(bounded(page.into(), 64_000)?)
                }
                None => Self::value(self.store.assets(path, offset, limit)?),
            };
        }
        if action == "replace" {
            let message = "replace requires asset_path and expected_revision from document_inspect";
            let asset = args.text("asset_path")?.filter(|s| !s.is_empty()).ok_or_else(|| bad(message))?;
            let revision = args.revision(message)?;
            let Some(tab) = tab else {
                return Self::value(self.store.replace_asset(path, id.or(name).unwrap_or(""), asset, revision)?);
            };
            let which = id.or(name).ok_or_else(|| bad("replace requires asset_id from document_assets"))?;
            let asset = self.live_asset_path(asset)?;
            let note = self.guard(tab, Use::Edit)?.note(tab)?;
            let mut result = tab_files::replace(&self.store.roots, &note, which, &asset, revision)?;
            result["target"] = path.into();
            return Self::value(bounded(result, 64_000)?);
        }
        if action == "preview" {
            let which = name.or(id).ok_or_else(|| bad("preview requires asset_name from document_assets"))?;
            let revision = args.revision("preview requires the SHA-256 from document_inspect")?;
            let data = match tab {
                Some(tab) => tab_files::picture(&self.store.roots, &self.guard(tab, Use::Picture)?.note(tab)?, which, revision)?.1,
                None => self.store.read_asset(path, which, revision)?.1,
            };
            let (png, mut facts) = animate::sheet(which, &data)?;
            facts.insert("asset".into(), which.into());
            facts.insert("target".into(), path.into());
            return image_reply(&png, "image/png", facts.into());
        }
        let name = name.filter(|_| action == "extract")
            .ok_or_else(|| bad("action must be 'list', 'replace', 'extract' or 'preview' with an asset_id/name"))?;
        let (offset, limit) = (args.number("source_offset", 0)?, args.number("source_limit", 12_000)?);
        if let Some(tab) = tab {
            let revision = args.revision("Image extraction requires the SHA-256 from document_inspect")?;
            let note = self.guard(tab, Use::Picture)?.note(tab)?;
            let (mime, data) = tab_files::picture(&self.store.roots, &note, name, revision)?;
            let metadata = json!({"target": path, "asset": name, "mime_type": mime, "bytes": data.len(),
                "sha256": store::digest(&data), "revision": revision});
            return if mime == "image/svg+xml" {
                svg_reply(&data, object(metadata), offset, limit)
            } else {
                image_reply(&data, &mime, metadata)
            };
        }
        let revision = args.text("expected_revision")?.filter(|s| !s.is_empty())
            .ok_or_else(|| bad("Image extraction requires expected_revision from document_inspect"))?;
        let (mime, data) = self.store.read_asset(path, name, revision)?;
        let metadata = json!({"target": path, "asset": name, "mime_type": mime, "bytes": data.len(),
            "sha256": store::digest(&data), "revision": revision});
        if mime == "image/svg+xml" {
            svg_reply(&data, object(metadata), offset, limit)
        } else {
            image_reply(&data, &mime, metadata)
        }
    }

    /// A note's text and revision: an open tab's, or a file's.
    fn text_of(&self, path: &str, what: Use) -> Result<(String, String)> {
        match Self::live_id(path)? {
            Some(tab) => {
                let note = self.guard(tab, what)?.note(tab)?;
                Ok((note.source, note.revision))
            }
            None => {
                let entry = store::load(&self.store.resolve(path, true)?)?;
                Ok((entry.text, entry.revision))
            }
        }
    }

    fn view(&self, args: &Args) -> Result<Reply> {
        let path = args.required("path")?;
        let width = args.number("width", 1600)?;
        check((64..=1600).contains(&width), "width must be between 64 and 1,600 pixels")?;
        if let Some(diagram) = args.text("diagram_id")? {
            check(valid_diagram_id(diagram), "diagram_id must come from list_diagrams")?;
            let revision = args.revision("Diagram image requires expected_revision from list_diagrams")?;
            let (text, current) = self.text_of(path, Use::Read)?;
            let (data, shown, height) = tab_files::diagram_image(&text, &current, diagram, revision, width as u32)?;
            let metadata = json!({"target": path, "revision": revision, "diagramId": diagram, "width": shown, "height": height,
                "mime_type": "image/png", "bytes": data.len()});
            return image_reply(&data, "image/png", metadata);
        }
        let tab = Self::live_id(path)?.ok_or_else(|| bad("Open the note in Reze to view it; for its text use document_read, and document_assets for original images"))?;
        let image = self.guard(tab, Use::Picture)?.picture(tab, "render_tab", params(json!({"width": width, "imageFormat": "png"})))?;
        let mut metadata = pick(&image.meta, &["revision", "diagramId", "width", "height", "title", "mime_type", "bytes"]);
        metadata.insert("target".into(), path.into());
        let mime = image.meta["mime_type"].as_str().unwrap_or("").to_owned();
        check(mime == "image/png" || mime == "image/jpeg", "MCP viewport images must be PNG or JPEG")?;
        image_reply(&image.data, &mime, metadata.into())
    }

    fn view_current(&self, args: &Args) -> Result<Reply> {
        let quality = args.text("quality")?.unwrap_or("standard");
        check(quality == "standard" || quality == "high", "quality must be 'standard' or 'high'")?;
        let want = args.flag("includeImage", true)?;
        let want = args.flag("include_image", want)?;
        let width = args.typed("width", "a whole number", Value::as_i64)?;
        check(width.is_none_or(|w| (64..=1600).contains(&w)), "width must be between 64 and 1,600 pixels")?;
        check(args.text("deviceId")?.is_none_or(|d| d == "local"), "Local MCP server only serves deviceId 'local'")?;
        let tab = match args.text("path")?.or(args.text("tabId")?) {
            Some(requested) => {
                check(!requested.trim().is_empty() && requested.len() <= 512, "view_current requires a valid open tab target")?;
                Self::live_id(requested)?.unwrap_or(requested).to_owned()
            }
            None => {
                let listed = self.tabs()?;
                let tabs: Vec<&Value> = listed["tabs"].as_array().into_iter().flatten().filter(|t| t["id"].is_string()).collect();
                let active: Vec<&&Value> = tabs.iter().filter(|t| t["active"] == true).collect();
                let chosen = match (active.len(), tabs.len()) {
                    (1, _) => *active[0],
                    (0, 1) => tabs[0],
                    (0, 0) => return Err(bad("No open tab was returned by the desktop app")),
                    _ => return Err(bad("Could not choose a tab safely: provide path or tabId when multiple tabs are open or active")),
                };
                chosen["id"].as_str().unwrap_or("").to_owned()
            }
        };
        let target = format!("tab:{tab}");
        let live = self.guard(&tab, Use::Read)?;
        let mut context = object(live.tab_call(&tab, "get_context", params(json!({"limit": 4000})))?);
        let revision = context.get("revision").and_then(Value::as_str).filter(|r| store::valid_revision(r))
            .ok_or_else(|| bad("The app returned invalid reading context for the selected tab"))?.to_owned();
        let length = context.get("sourceLength").and_then(Value::as_i64);
        if let (Some(length), Some(Value::Object(visible))) = (length, context.get_mut("visibleSource")) {
            let start = visible.get("start").and_then(Value::as_i64);
            let end = visible.get("end").and_then(Value::as_i64);
            if let (Some(start), Some(end)) = (start, end) {
                if 0 <= start && start <= end && end <= length {
                    visible.insert("total_chars".into(), length.into());
                    visible.insert("next_offset".into(), (end < length).then_some(end).into());
                    visible.insert("truncated".into(), (end < length).into());
                }
            }
        }
        context.insert("tabId".into(), tab.clone().into());
        context.insert("target".into(), target.clone().into());
        let mut payload = object(json!({"deviceId": "local", "target": target, "tabId": tab, "revision": revision,
            "quality": quality, "readingContext": context, "readingContextSource": "context_read"}));
        let mut content = Vec::new();
        if want {
            let edge = width.unwrap_or(if quality == "high" { 1600 } else { 1000 });
            let format = if quality == "high" { "png" } else { "jpeg" };
            let image = self.guard(&tab, Use::Picture)?
                .picture(&tab, "render_tab", params(json!({"width": edge, "imageFormat": format})))?;
            if image.meta["revision"] != revision.as_str() {
                return Err(Error::conflict("The reading tab changed while its viewport was being captured; request the current view again"));
            }
            let (shown, height) = (image.meta["width"].as_i64().unwrap_or(0), image.meta["height"].as_i64().unwrap_or(0));
            check((1..=edge).contains(&shown) && (1..=8192).contains(&height),
                "Live renderer returned dimensions outside the requested viewport bounds")?;
            let mime = image.meta["mime_type"].as_str().unwrap_or("").to_owned();
            let mut blocks = image_reply(&image.data, &mime, json!({}))?.content;
            content.extend(blocks.pop());
            let mut capture = object(json!({"tabId": tab, "revision": revision, "contextRevisionMatches": true}));
            if let Some(mode) = image.meta["mode"].as_str() {
                capture.insert("mode".into(), mode.into());
            }
            payload.insert("captureContext".into(), capture.into());
            payload.insert("imagePreview".into(), json!({"mimeType": mime, "byteLength": image.data.len(),
                "width": shown, "height": height, "previewOnly": mime == "image/jpeg"}));
        }
        let mut payload = Value::from(payload);
        if self.remote {
            redact_host_paths(&mut payload, 0);
        }
        let text = payload.to_string();
        check(text.len() <= 48 * 1024, "The current reading context exceeds the bounded response size")?;
        content.push(Block::Text(text));
        Ok(Reply { content, structured: None, is_error: false })
    }

    fn action(&self, args: &Args) -> Result<Value> {
        let action = args.required("action")?;
        let path = args.text("path")?;
        let tab = match path {
            Some(path) => Self::live_id(path)?,
            None => None,
        };
        let format = args.text("format")?;
        let filename = args.text("filename")?;
        let background = args.flag("background", false)?;
        match action {
            "links" => {
                let path = path.filter(|_| tab.is_none()).ok_or_else(|| bad("links requires the path of a note on disk"))?;
                self.store.links(path, args.number("offset", 0)?, args.number("limit", 50)?)
            }
            "create" => match (path, args.text("content")?) {
                (Some(path), Some(content)) => self.store.create(path, content),
                _ => Err(bad("create requires path and content")),
            },
            "create_document" => {
                let live = self.live.as_ref().ok_or_else(|| bad("create_document requires a live desktop session"))?;
                let content = args.text("content")?.filter(|c| c.len() <= 20_000_000)
                    .ok_or_else(|| bad("create_document requires UTF-8 content up to 20 MB"))?;
                let format = create_format(format)?;
                let title = args.text("title")?.unwrap_or("");
                check(title.chars().count() <= 160 && !title.contains('\0'), "title must be at most 160 characters")?;
                check(filename.is_none_or(basename), "filename must be a safe naming hint")?;
                let filename = filename.unwrap_or("");
                check(note_suffix(filename), "filename must name a note (.md, .markdown, .smd, .reze, .fmd, .txt)")?;
                let hint = if title.is_empty() { filename } else { title };
                let format = format.unwrap_or(if matches!(store::extension(Path::new(hint)).as_str(), "reze" | "smd") { "reze" } else { "md" });
                let payload = params(json!({"content": content, "title": title, "filename": filename, "format": format, "background": background}));
                bounded(live.document(None, "create_document", payload)?, 64_000)
            }
            "save_document" => {
                let tab = tab.ok_or_else(|| bad("save_document requires a current tab target"))?;
                let revision = args.revision("save_document requires expected_revision from document_inspect")?;
                let format = create_format(format)?;
                check(args.text("title")?.unwrap_or("").is_empty(), "Use filename for save_document; title applies to create_document")?;
                check(filename.is_none_or(basename), "filename must be a safe basename")?;
                check(note_suffix(filename.unwrap_or("")), "filename must name a note (.md, .markdown, .smd, .reze, .fmd, .txt)")?;
                let mut payload = params(json!({"expectedRevision": revision, "filename": filename.unwrap_or(""), "saveAs": args.flag("save_as", false)?}));
                if let Some(format) = format {
                    payload.insert("format".into(), format.into());
                }
                bounded(self.guard(tab, Use::Edit)?.document(Some(tab), "save_document", payload)?, 64_000)
            }
            "open_document" => {
                let live = self.live.as_ref().ok_or_else(|| bad("open_document requires a live desktop session"))?;
                if let Some(tab) = tab {
                    let mut result = self.guard(tab, Use::Read)?.document(Some(tab), "open_document", params(json!({"background": background})))?;
                    result["target"] = path.into();
                    result["opened"] = true.into();
                    return bounded(result, 64_000);
                }
                let filename = filename.or(path).filter(|f| !f.is_empty() && f.len() <= 4096 && !f.contains('\0'))
                    .ok_or_else(|| bad("open_document requires a bounded path, basename, or open tab target"))?;
                let filename = if !self.store.roots.is_empty() {
                    // Opening a file is still reading it: keep to the roots.
                    self.store.resolve(filename, true)?.to_string_lossy().into_owned()
                } else {
                    check(basename(filename) && !filename.starts_with('.'), "Without workspace roots open_document accepts only a file name, not a path")?;
                    filename.to_owned()
                };
                bounded(live.document(None, "open_document", params(json!({"filename": filename, "background": background})))?, 64_000)
            }
            "activate_document" => {
                let tab = tab.ok_or_else(|| bad("activate_document requires an open desktop tab target"))?;
                let mut result = self.guard(tab, Use::Read)?.document(Some(tab), "activate_document", Map::new())?;
                result["target"] = path.into();
                bounded(result, 64_000)
            }
            "close_document" => {
                let tab = tab.ok_or_else(|| bad("close_document requires an open desktop tab target"))?;
                let revision = args.revision("close_document requires expected_revision from document_inspect")?;
                let payload = params(json!({"expectedRevision": revision, "discardChanges": args.flag("discard_changes", false)?}));
                let mut result = self.guard(tab, Use::Read)?.document(Some(tab), "close_document", payload)?;
                result["target"] = path.into();
                bounded(result, 64_000)
            }
            "export" | "export_document" => {
                let (path, format) = match (path, format) {
                    (Some(path), Some(format @ ("pdf" | "reze" | "smd" | "md" | "mdzip"))) => (path, if format == "smd" { "reze" } else { format }),
                    _ => return Err(bad("export requires a source path and format pdf, reze, md, or mdzip")),
                };
                let options = args.get("options");
                if let Some(tab) = tab {
                    let revision = args.revision("Live export requires expected_revision from document_inspect")?;
                    check(options.is_none_or(|o| o.is_object() && o.to_string().len() <= 8000), "Export options must be an object no larger than 8 KB")?;
                    check(filename.is_none_or(basename), "filename must be a safe basename")?;
                    let note = self.guard(tab, Use::Picture)?.note(tab)?;
                    let mut result = tab_files::export(&self.store.roots, &note, format, revision, options,
                        filename.unwrap_or(""), args.text("output_path")?)?;
                    result["target"] = path.into();
                    return bounded(result, 64_000);
                }
                check(format != "mdzip", "Filesystem export supports pdf, reze, or md; mdzip requires a live tab")?;
                let output = args.text("output_path")?.ok_or_else(|| bad("Filesystem export requires output_path inside an allowed root"))?;
                let empty = options.and_then(Value::as_object).is_some_and(Map::is_empty);
                check(format == "pdf" || options.is_none() || empty, "PDF options apply only to PDF export")?;
                match format {
                    "pdf" => export::pdf(&self.store, path, output, options, None),
                    "reze" => export::portable(&self.store, path, output),
                    _ => export::markdown(&self.store, path, output),
                }
            }
            "job_status" => {
                let job = args.text("job_id")?.filter(|j| !j.is_empty() && j.len() <= 300).ok_or_else(|| bad("job_status requires a live jobId"))?;
                Err(super::live::no_job(job))
            }
            "outline" => {
                let tab = tab.ok_or_else(|| bad("outline requires an open desktop tab target"))?;
                let (offset, limit) = (args.number("offset", 0)?, args.number("limit", 80)?);
                check((0..=20_000_000).contains(&offset) && (1..=80).contains(&limit), "offset must be nonnegative and limit must be 1–80")?;
                let mut result = self.guard(tab, Use::Read)?.outline(tab, offset, limit)?;
                result["target"] = path.into();
                bounded(result, 64_000)
            }
            "list_diagrams" => {
                let path = path.ok_or_else(|| bad("list_diagrams requires a note path or tab target"))?;
                let (offset, limit) = (args.number("offset", 0)?, args.number("limit", 80)?);
                check((0..=20_000_000).contains(&offset) && (1..=80).contains(&limit), "offset must be nonnegative and limit must be 1–80")?;
                let mut request = params(json!({"action": "list_diagrams", "offset": offset, "limit": limit}));
                if args.get("expected_revision").is_some() {
                    request.insert("expectedRevision".into(), args.revision("list_diagrams expected_revision must be a SHA-256 revision")?.into());
                }
                let (text, current) = self.text_of(path, Use::Read)?;
                let mut result = tab_files::diagrams(&text, &current, request)?;
                result["target"] = path.into();
                bounded(result, 64_000)
            }
            "get_diagram" => {
                let path = path.ok_or_else(|| bad("get_diagram requires a note path or tab target"))?;
                let diagram = args.text("diagram_id")?.filter(|d| valid_diagram_id(d)).ok_or_else(|| bad("diagram_id must come from list_diagrams"))?;
                let revision = args.revision("get_diagram requires expected_revision from list_diagrams or document_inspect")?;
                let (offset, limit) = (args.number("offset", 0)?, args.number("limit", 12_000)?);
                check((0..=20_000_000).contains(&offset) && (1..=12_000).contains(&limit), "diagram offset must be nonnegative and limit must be 1–12,000")?;
                let request = params(json!({"action": "get_diagram", "diagramId": diagram, "expectedRevision": revision, "offset": offset, "limit": limit}));
                let (text, current) = self.text_of(path, Use::Read)?;
                let mut result = tab_files::diagrams(&text, &current, request)?;
                result["target"] = path.into();
                bounded(result, 64_000)
            }
            "get_context" | "latex_review" | "latex_apply" => {
                let tab = tab.ok_or_else(|| bad(format!("{action} is available for open desktop tabs only")))?;
                let (what, extra) = if action == "latex_apply" {
                    let revision = args.revision("latex_apply requires expected_revision from latex_review")?;
                    let indices = args.get("repair_indices").and_then(Value::as_array).filter(|list| (1..=40).contains(&list.len()))
                        .ok_or_else(|| bad("latex_apply requires 1–40 selected repair indices"))?;
                    check(indices.iter().all(|i| i.as_u64().is_some()), "repair_indices must be nonnegative integer indices")?;
                    (Use::Edit, params(json!({"expectedRevision": revision, "repairIndices": indices})))
                } else {
                    (Use::Read, Map::new())
                };
                bounded(self.guard(tab, what)?.tab_call(tab, action, extra)?, 24_000)
            }
            "list_devices" => match &self.live {
                None => Ok(json!({"devices": [], "count": 0, "available": false, "reason": UNAVAILABLE_REASON})),
                Some(live) => bounded(live.list_devices(), 64_000),
            },
            _ => Err(bad("Unsupported document action")),
        }
    }
}

fn valid_diagram_id(value: &str) -> bool {
    value.starts_with("diagram:") && (9..=128).contains(&value.len()) && !value.chars().any(char::is_control)
}
