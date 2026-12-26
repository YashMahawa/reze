//! An open tab's pictures, diagrams and exports, worked out here from the
//! tab's source and its file, so they need nothing more from the app (which
//! reloads a note whose file changes).

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::live::TabNote;
use super::source::object;
use super::store::{self, Entry, Store};
use super::{export, Error, Result};

fn bad(message: impl Into<String>) -> Error {
    Error::document(message)
}

fn current(note: &TabNote, revision: &str) -> Result<()> {
    if note.revision != revision {
        return Err(Error::conflict("Live tab changed since it was read; inspect the current tab and retry"));
    }
    Ok(())
}

/// The tab's note as its file holds it, and the store that may touch it: the
/// server's roots, or without any, the note's own folder.
fn opened(roots: &[PathBuf], note: &TabNote) -> Result<(Store, Entry)> {
    if note.path.as_os_str().is_empty() {
        return Err(bad("This tab has never been saved, so it has no file or pictures folder yet; save it first"));
    }
    if !store::is_note(&note.path) {
        return Err(bad("This tab is not a note (.md, .markdown, .smd, .reze, .fmd, .txt)"));
    }
    let folders = if roots.is_empty() { vec![note.path.parent().unwrap_or(Path::new("/")).to_path_buf()] } else { roots.to_vec() };
    let folders: Vec<String> = folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect();
    let store = Store::new(&folders, false)?;
    let file = store.resolve(&note.path.to_string_lossy(), true)?;
    let entry = store::load(&file)?;
    let entry = if entry.portable {
        // Its pictures are in the file, which unsaved edits may not match.
        if note.dirty {
            return Err(bad("This .reze tab has unsaved changes; save it first (document_action save_document), then retry"));
        }
        entry
    } else {
        Entry::live(note.source.clone(), Default::default(), false)
    };
    Ok((store, entry))
}

pub fn assets(roots: &[PathBuf], note: &TabNote, offset: i64, limit: i64) -> Result<Map<String, Value>> {
    let (store, entry) = opened(roots, note)?;
    let mut page = store.page_of_assets(&note.path, &entry, offset, limit)?;
    page.insert("revision".into(), note.revision.clone().into());
    Ok(page)
}

pub fn picture(roots: &[PathBuf], note: &TabNote, name: &str, revision: &str) -> Result<(String, Vec<u8>)> {
    current(note, revision)?;
    let (store, entry) = opened(roots, note)?;
    store.note_picture(&note.path, &entry, name)
}

/// `asset` has been checked by the caller.
pub fn attach(roots: &[PathBuf], note: &TabNote, asset: &str, revision: &str, name: Option<&str>) -> Result<Value> {
    current(note, revision)?;
    let (store, _) = opened(roots, note)?;
    let file = store::load(&note.path)?.revision;
    let mut result = store.attach_file(note.path.clone(), Path::new(asset), &file, name)?;
    // The tab's words are unchanged, and so is its revision.
    result["revision"] = note.revision.clone().into();
    result["previous_revision"] = note.revision.clone().into();
    Ok(result)
}

pub fn replace(roots: &[PathBuf], note: &TabNote, id: &str, asset: &str, revision: &str) -> Result<Value> {
    current(note, revision)?;
    let (store, entry) = opened(roots, note)?;
    let file = if entry.portable { entry.revision } else { store::load(&note.path)?.revision };
    let mut result = store.replace_file_asset(note.path.clone(), id, Path::new(asset), &file)?;
    result["revision"] = note.revision.clone().into();
    result["previous_revision"] = note.revision.clone().into();
    Ok(result)
}

/// A tab's export: a new file beside its note (or at `output`), finished when
/// this returns.
pub fn export(roots: &[PathBuf], note: &TabNote, format: &str, revision: &str, options: Option<&Value>, filename: &str, output: Option<&str>) -> Result<Value> {
    current(note, revision)?;
    let (store, entry) = opened(roots, note)?;
    let source = note.path.clone();
    let (extension, label) = match format {
        "pdf" => ("pdf", "pdf"),
        "reze" | "smd" => ("reze", "reze"),
        "md" => ("md", "markdown"),
        "mdzip" => ("zip", "obsidian-zip"),
        _ => return Err(bad("export requires format pdf, reze, md, or mdzip")),
    };
    let target = match output {
        Some(output) => store.resolve(output, false)?,
        None => {
            let folder = source.parent().ok_or_else(|| bad("No containing folder"))?;
            let hint = Path::new(if filename.is_empty() { source.as_path() } else { Path::new(filename) });
            let stem = hint.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let free = (1..100).map(|n| folder.join(if n == 1 { format!("{stem}.{extension}") } else { format!("{stem}-{n}.{extension}") }))
                .find(|path| !path.exists()).ok_or_else(|| bad("Too many exports of this name already; pass another filename"))?;
            store.resolve(&free.to_string_lossy(), false)?
        }
    };
    if target == source || store::extension(&target) != extension {
        return Err(bad(format!("The export must be a separate .{extension} file")));
    }
    if target.exists() {
        return Err(Error::exists("Export never overwrites an existing file"));
    }
    let options = options.filter(|o| !o.as_object().is_some_and(Map::is_empty));
    if format != "pdf" && options.is_some() {
        return Err(bad("PDF options apply only to PDF export"));
    }
    let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let shown = target.display().to_string();
    let mut result = match format {
        "pdf" => export::pdf_entry(&store, source, entry, target, options, None),
        "md" => export::markdown_entry(&store, source, entry, target),
        "mdzip" => export::obsidian_entry(&store, source, entry, target),
        _ => export::portable_entry(&store, source, entry, target),
    }?;
    result["format"] = label.into();
    result["filename"] = name.into();
    result["path"] = shown.into();
    result["status"] = "completed".into();
    Ok(result)
}

fn ask(text: &str, request: Value) -> Result<Value> {
    reze_core::agent_ops::handle(&request, text).map_err(bad)
}

/// `list_diagrams` or `get_diagram` over a note's text.
pub fn diagrams(text: &str, current: &str, mut request: Map<String, Value>) -> Result<Value> {
    if request.get("expectedRevision").and_then(Value::as_str).is_some_and(|given| given != current) {
        return Err(Error::conflict("The note changed since it was read; list the diagrams again"));
    }
    request.entry("expectedRevision").or_insert_with(|| current.into());
    let mut result = object(ask(text, request.into())?);
    result.insert("revision".into(), current.into());
    Ok(result.into())
}

/// One drawn diagram as a PNG on white.
pub fn diagram_image(text: &str, current: &str, id: &str, revision: &str, width: u32) -> Result<(Vec<u8>, u32, u32)> {
    if current != revision {
        return Err(Error::conflict("The note changed since it was read; list the diagrams again"));
    }
    let diagram = ask(text, json!({"action": "diagram_source", "diagramId": id, "expectedRevision": revision}))?;
    let kind = diagram["kind"].as_str().unwrap_or("");
    let source = diagram["source"].as_str().unwrap_or("");
    if kind == "image" {
        return Err(bad("This is a picture, not a drawn diagram; get it with document_assets (action extract)"));
    }
    draw(kind, source, width, 6 * 1024 * 1024)
}

pub(super) fn draw(kind: &str, source: &str, width: u32, budget: usize) -> Result<(Vec<u8>, u32, u32)> {
    // A drawing must not pull other files into its picture.
    let checked = if kind == "svg" {
        let inert = reze_portable::inert_svg_bytes(source.as_bytes()).ok_or_else(|| bad("This SVG is not a self-contained drawing"))?;
        String::from_utf8(inert).map_err(|_| bad("SVG source must be valid UTF-8"))?
    } else {
        source.to_owned()
    };
    let look = crate::visual_core::Look::new([255; 3], [60, 60, 60], false).with_mode(crate::visual_core::Mode::Original);
    let svg = crate::visual_core::svg(kind, &checked, &look).filter(|svg| kind == "svg" || !svg.contains("<image"))
        .ok_or_else(|| bad("This diagram could not be drawn; check its source with get_diagram"))?;
    // A white page behind it: agents' viewers may show transparency as black.
    let open = svg.find("<svg").and_then(|at| svg[at..].find('>').map(|end| at + end + 1));
    let svg = match open {
        Some(at) if !svg[..at].ends_with("/>") => format!("{}<rect x=\"-50000\" y=\"-50000\" width=\"100000\" height=\"100000\" fill=\"#ffffff\"/>{}", &svg[..at], &svg[at..]),
        _ => svg,
    };
    crate::snapshot::raster_within(&svg, 8.0, false, width as f32, budget)
        .ok_or_else(|| bad("This diagram could not be drawn as a picture"))
}
