//! `reze agent live --sessions-dir D …`: the running app's shared tabs from a
//! terminal (0.8's `agent_live_cli.py`).

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::live::{params, Live, Picture};
use super::source::{self, object};
use super::store;
use super::{Args, Error, Result};

const MAX_IMAGE: usize = 8 * 1024 * 1024;

fn usage(message: impl Into<String>) -> Error {
    Error::usage(message)
}

fn read_text(path: &str, limit: usize, what: &str) -> Result<String> {
    let path = store::expand(path);
    if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
        return Err(usage(format!("{what} must be a regular file")));
    }
    let data = store::read_limited(&path, limit, what).map_err(|e| usage(e.message))?;
    String::from_utf8(data).map_err(|_| usage(format!("{what} must be UTF-8 text")))
}

fn parse_json(text: &str, what: &str) -> Result<Value> {
    if text.len() > 64_000 {
        return Err(usage(format!("{what} exceeds the 64 KB limit")));
    }
    serde_json::from_str(text).map_err(|error| usage(format!("Invalid {what} JSON: {error}")))
}

fn asset_input(path: &str, what: &str) -> Result<String> {
    let path = store::expand(path);
    let meta = fs::symlink_metadata(&path).ok().filter(|meta| meta.is_file())
        .ok_or_else(|| usage(format!("{what} must be a regular local file")))?;
    if smd_portable::asset_mime(&format!("x.{}", store::extension(&path))).is_none() {
        return Err(usage(format!("{what} must be PNG, JPEG, SVG, GIF, WebP, or AVIF")));
    }
    if meta.len() == 0 || meta.len() > 25 * 1024 * 1024 {
        return Err(usage(format!("{what} must be between 1 byte and 25 MB")));
    }
    Ok(store::canonical(&path)?.to_string_lossy().into_owned())
}

/// Save a picture from the app to a new private file.
fn write_media(path: &str, picture: &Picture, allowed: &[(&str, &str)], what: &str) -> Result<Value> {
    if picture.data.is_empty() || picture.data.len() > MAX_IMAGE {
        return Err(usage(format!("Desktop returned an invalid or oversized {what}")));
    }
    let mime = picture.meta["mime_type"].as_str().or(picture.meta["mimeType"].as_str()).unwrap_or("");
    let extension = allowed.iter().find(|(kind, _)| *kind == mime).map(|(_, extension)| *extension)
        .ok_or_else(|| usage(format!("Desktop returned an unsupported {what} format")))?;
    let mut target: PathBuf = store::expand(path);
    if target.extension().is_none() {
        target.set_extension(extension);
    } else {
        let given = store::extension(&target);
        if given != extension && !(extension == "jpg" && given == "jpeg") {
            return Err(usage(format!("Output extension must match {mime} (.{extension})")));
        }
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&target)?;
    if let Err(error) = file.write_all(&picture.data) {
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    let shown: &Path = &target;
    Ok(json!({"path": store::canonical(shown)?.display().to_string(), "mimeType": mime, "bytes": picture.data.len(),
        "width": picture.meta["width"], "height": picture.meta["height"], "revision": picture.meta["revision"]}))
}

const ASSETS: [(&str, &str); 6] = [("image/png", "png"), ("image/jpeg", "jpg"), ("image/svg+xml", "svg"),
    ("image/gif", "gif"), ("image/webp", "webp"), ("image/avif", "avif")];

fn create_format(args: &Args) -> Result<Option<&str>> {
    match args.value("--format") {
        None => Ok(None),
        Some(format @ ("md" | "reze" | "smd")) => Ok(Some(format)),
        Some(_) => Err(usage("argument --format: choose from md, reze, smd")),
    }
}

fn indices(value: &str) -> Result<Vec<u64>> {
    if value.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut list: Vec<u64> = value.split(',').map(|part| part.trim().parse())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| usage("--indices must be comma-separated nonnegative integers"))?;
    let count = list.len();
    let given = list.clone();
    list.sort_unstable();
    list.dedup();
    if count > 40 || list.len() != count {
        return Err(usage("--indices must contain up to 40 unique nonnegative indexes"));
    }
    Ok(given)
}

/// A command's flags, switches and argument count.
fn shape(command: &str) -> Option<(&'static [&'static str], &'static [&'static str], usize)> {
    Some(match command {
        "list" => (&[], &[], 0),
        "context" => (&["--limit"], &[], 1),
        "read" => (&["--offset", "--limit", "--heading", "--view"], &[], 1),
        "search" => (&["--limit", "--context", "--offset"], &["--case-sensitive", "--whole-word", "--regex", "--exclude-diagrams"], 2),
        "patch" => (&["--revision", "--operations-json", "--operations-file"], &[], 1),
        "create" => (&["--content-file", "--title", "--filename", "--format"], &["--background"], 0),
        "save" => (&["--revision", "--filename", "--format"], &["--save-as"], 1),
        "activate" => (&[], &[], 1),
        "close" => (&["--revision"], &["--discard-changes"], 1),
        "open" => (&[], &["--background"], 1),
        "export" => (&["--revision", "--filename", "--options-json", "--options-file"], &[], 2),
        "job" => (&[], &[], 1),
        "download" => (&[], &[], 2),
        "latex-review" => (&[], &[], 1),
        "latex-apply" => (&["--revision", "--indices"], &[], 1),
        "diagrams" => (&["--revision", "--offset", "--limit"], &[], 1),
        "diagram" => (&["--revision", "--offset", "--limit"], &[], 2),
        "diagram-image" => (&["--revision", "--width"], &[], 3),
        "assets" => (&["--offset", "--limit"], &[], 1),
        "extract" => (&["--revision"], &[], 3),
        "attach" => (&["--revision", "--name"], &[], 2),
        "replace-asset" => (&["--revision"], &[], 3),
        "snapshot" => (&["--width"], &[], 2),
        _ => return None,
    })
}

pub fn run(words: &[String]) -> Result<Value> {
    let mut at = 0;
    while words.get(at).is_some_and(|word| word.starts_with("--")) {
        at += if words[at].contains('=') { 1 } else { 2 };
    }
    let global = Args::parse(&words[..at.min(words.len())], &["--sessions-dir"], &[])?;
    let command = words.get(at).ok_or_else(|| usage("the following arguments are required: command"))?.as_str();
    let (values, switches, count) = shape(command).ok_or_else(|| usage(format!("invalid choice: '{command}'")))?;
    let args = Args::parse(&words[at + 1..], values, switches)?;
    let at = args.positionals(count, command)?;
    let live = Live::new(&store::expand(global.required("--sessions-dir")?))?;
    // Tab ids are `session:window:tab`; `tab:` in front is MCP's spelling.
    let tab = || -> Result<&str> {
        let value = at[0].as_str();
        if value.is_empty() || value.len() > 400 {
            return Err(usage("A live tab ID from `agent live list` is required"));
        }
        Ok(value.strip_prefix("tab:").unwrap_or(value))
    };
    let revision = || -> Result<&str> {
        let value = args.required("--revision")?;
        if value.len() != 64 {
            return Err(usage("expected_revision must be the current SHA-256 revision"));
        }
        Ok(value)
    };
    let range = |name: &str, default: i64, low: i64, high: i64| -> Result<i64> {
        let value = args.number(name, default)?;
        if !(low..=high).contains(&value) {
            return Err(usage(format!("{name} must be between {low} and {high}")));
        }
        Ok(value)
    };
    let flag = |name: &str| args.has(name);

    Ok(match command {
        "list" => live.list_tabs(),
        "context" => live.tab_call(tab()?, "get_context", params(json!({"limit": range("--limit", 6000, 1, 12_000)?})))?,
        "read" => {
            let heading = args.value("--heading").map(|text| text.parse::<u64>().map_or_else(|_| Value::from(text), Value::from));
            live.read(tab()?, args.number("--offset", 0)?, args.number("--limit", 12_000)?, heading.as_ref(), args.value("--view").unwrap_or("prose"))?
        }
        "search" => live.search(tab()?, &at[1], source::Search {
            limit: args.number("--limit", 10)?,
            context: args.number("--context", 100)?,
            offset: args.number("--offset", 0)?,
            case_sensitive: flag("--case-sensitive"),
            whole_word: flag("--whole-word"),
            regex: flag("--regex"),
            exclude_diagrams: flag("--exclude-diagrams"),
        })?,
        "patch" => {
            let text = match (args.value("--operations-json"), args.value("--operations-file")) {
                (Some(text), None) => text.to_owned(),
                (None, Some(file)) => read_text(file, 64_000, "operations file")?,
                _ => return Err(usage("Provide exactly one of --operations-json or --operations-file")),
            };
            let operations = parse_json(&text, "operations")?;
            if !operations.is_array() {
                return Err(usage("Patch operations must be a JSON array"));
            }
            live.patch(tab()?, revision()?, &operations)?
        }
        "create" => {
            let content = read_text(args.required("--content-file")?, 20_000_000, "content file")?;
            let title = args.value("--title").unwrap_or("");
            let filename = args.value("--filename").unwrap_or("");
            let hint = if title.is_empty() { filename } else { title };
            let portable = matches!(store::extension(Path::new(hint)).as_str(), "reze" | "smd");
            let format = create_format(&args)?.unwrap_or(if portable { "reze" } else { "md" });
            live.document(None, "create_document", params(json!({"content": content, "title": title,
                "filename": filename, "format": format, "background": flag("--background")})))?
        }
        "save" => {
            let mut payload = params(json!({"expectedRevision": revision()?,
                "filename": args.value("--filename").unwrap_or(""), "saveAs": flag("--save-as")}));
            if let Some(format) = create_format(&args)? {
                payload.insert("format".into(), format.into());
            }
            live.document(Some(tab()?), "save_document", payload)?
        }
        "activate" => live.document(Some(tab()?), "activate_document", Default::default())?,
        "close" => live.document(Some(tab()?), "close_document",
            params(json!({"expectedRevision": revision()?, "discardChanges": flag("--discard-changes")})))?,
        "open" => live.document(None, "open_document", params(json!({"filename": at[0], "background": flag("--background")})))?,
        "export" => {
            let format = at[1].as_str();
            if !matches!(format, "pdf" | "reze" | "smd" | "md" | "mdzip") {
                return Err(usage("argument format: choose from pdf, reze, smd, md, mdzip"));
            }
            let text = match (args.value("--options-json"), args.value("--options-file")) {
                (Some(_), Some(_)) => return Err(usage("Provide only one of --options-json or --options-file")),
                (Some(text), None) => Some(text.to_owned()),
                (None, Some(file)) => Some(read_text(file, 16_000, "options file")?),
                (None, None) => None,
            };
            let options = text.map_or(Ok(json!({})), |text| parse_json(&text, "options"))?;
            if !options.is_object() || options.to_string().len() > 8000 {
                return Err(usage("Export options must be a JSON object smaller than 8 KB"));
            }
            live.tab_call(tab()?, "export_document", params(json!({
                "format": if format == "reze" { "smd" } else { format }, "options": options,
                "expectedRevision": revision()?, "filename": args.value("--filename").unwrap_or("")})))?
        }
        "job" => live.job(&at[0], "job_status", Default::default())?,
        // The app's bridge hands the file over in pieces once it has an
        // export job; this edition's bridge has none.
        "download" => live.job(&at[0], "export_chunk", params(json!({"offset": 0, "limit": 262_144})))?,
        "latex-review" => live.tab_call(tab()?, "latex_review", Default::default())?,
        "latex-apply" => {
            let chosen = indices(args.required("--indices")?)?;
            if chosen.is_empty() {
                return Err(usage("--indices must name at least one repair"));
            }
            live.tab_call(tab()?, "latex_apply", params(json!({"expectedRevision": revision()?, "repairIndices": chosen})))?
        }
        "diagrams" => {
            let mut extra = params(json!({"offset": range("--offset", 0, 0, 20_000_000)?, "limit": range("--limit", 80, 1, 80)?}));
            if args.value("--revision").is_some() {
                extra.insert("expectedRevision".into(), revision()?.into());
            }
            live.tab_call(tab()?, "list_diagrams", extra)?
        }
        "diagram" => live.tab_call(tab()?, "get_diagram", params(json!({"diagramId": at[1], "expectedRevision": revision()?,
            "offset": range("--offset", 0, 0, 20_000_000)?, "limit": range("--limit", 12_000, 1, 12_000)?})))?,
        "diagram-image" => {
            let width = range("--width", 1600, 64, 1600)?;
            let picture = live.picture(tab()?, "get_diagram_image",
                params(json!({"diagramId": at[1], "expectedRevision": revision()?, "width": width})))?;
            write_media(&at[2], &picture, &ASSETS[..1], "diagram image")?
        }
        "assets" => {
            let (offset, limit) = (range("--offset", 0, 0, i64::MAX)?, range("--limit", 50, 1, 50)?);
            let page = live.tab_call(tab()?, "get_source", params(json!({"assetOffset": offset, "assetLimit": limit})))?;
            let mut result = object(page);
            result.retain(|key, _| matches!(key.as_str(), "revision" | "assets" | "assetCount" | "assetsNextOffset"));
            result.into()
        }
        "extract" => {
            let picture = live.picture(tab()?, "get_tab_image", params(json!({"assetName": at[1], "expectedRevision": revision()?})))?;
            let mut result = write_media(&at[2], &picture, &ASSETS, "embedded asset")?;
            for key in ["asset", "sha256"] {
                if let Some(value) = picture.meta.get(key) {
                    result[key] = value.clone();
                }
            }
            result
        }
        "attach" => {
            let asset = asset_input(&at[1], "Asset")?;
            let mut extra = params(json!({"assetAction": "attach", "assetPath": asset, "expectedRevision": revision()?}));
            if let Some(name) = args.value("--name") {
                extra.insert("assetName".into(), name.into());
            }
            live.tab_call(tab()?, "asset_action", extra)?
        }
        "replace-asset" => {
            let asset = asset_input(&at[2], "Replacement asset")?;
            live.tab_call(tab()?, "replace_tab_asset", params(json!({"assetName": at[1], "assetPath": asset, "expectedRevision": revision()?})))?
        }
        "snapshot" => {
            let width = range("--width", 1600, 64, 1600)?;
            let picture = live.picture(tab()?, "render_tab", params(json!({"width": width, "imageFormat": "png"})))?;
            write_media(&at[1], &picture, &[("image/png", "png"), ("image/jpeg", "jpg"), ("image/webp", "webp")], "viewport image")?
        }
        _ => unreachable!("shape knows every command"),
    })
}
