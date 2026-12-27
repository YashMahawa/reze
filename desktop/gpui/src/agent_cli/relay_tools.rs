//! Personal relay capabilities. No caller-selected roots, absolute paths or output destinations.
use super::{
    export,
    live::{Live, TabNote},
    store::{self, Entry, Store},
    tab_files, Error, Result,
};
use crate::agents::relay_window;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

const IMAGE_BUDGET: usize = 3_500_000;

fn refused() -> Error {
    Error::usage("Unavailable in the shared workspace")
}

fn folder() -> Option<PathBuf> {
    relay_window(|ws, _, _| ws.workspace_root())
}

fn valid(name: &str) -> bool {
    name.len() <= 1024
        && !name.starts_with('~')
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with([' ', '.']))
}

fn page(v: &Value) -> (usize, usize) {
    (
        v["offset"].as_u64().unwrap_or(0) as usize,
        v["limit"].as_u64().unwrap_or(20).clamp(1, 40) as usize,
    )
}

fn catalog(store: &Store, v: &Value, active: impl Fn() -> bool) -> Result<Value> {
    let root = &store.roots[0];
    let mut dirs = vec![root.clone()];
    let mut names = Vec::new();
    let mut visited = 0;
    let mut truncated = false;
    'walk: while let Some(dir) = dirs.pop() {
        if !active() {
            return Err(refused());
        }
        if dir != *root && store.resolve(&dir.to_string_lossy(), true).is_err() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for item in entries.flatten() {
            visited += 1;
            if visited > 20_000 {
                truncated = true;
                break 'walk;
            }
            let path = item.path();
            let Some(name) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            let name = name.replace(std::path::MAIN_SEPARATOR, "/");
            if !valid(&name) {
                continue;
            }
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() && store::is_note(&path) {
                names.push(name);
            }
        }
    }
    names.sort();
    let (start, limit) = page(v);
    let mut notes = vec![];
    let mut skipped = 0;
    let end = names.len().min(start.saturating_add(limit));
    let search = json!({"action":"search_tab","query":v["query"],"limit":1,"context":90});
    for name in names.iter().skip(start).take(limit) {
        let mut row = json!({"noteId":name});
        if v["action"] == "search_notes" {
            if !active() {
                return Err(refused());
            }
            let Ok(note) = store.resolve_note(name, true).and_then(|p| store::load(&p)) else {
                skipped += 1;
                continue;
            };
            let result = reze_core::agent_ops::handle(&search, &note.text).map_err(Error::usage)?;
            let Some(snippet) = result["matches"][0]["text"].as_str() else {
                continue;
            };
            row["snippet"] = snippet.into();
        }
        notes.push(row);
    }
    Ok(
        json!({"notes":notes,"nextOffset":(end<names.len()).then_some(end),"skipped":skipped,"truncated":truncated}),
    )
}

pub fn workspace(v: &Value) -> Result<Value> {
    let root = folder().ok_or_else(refused)?;
    let store = Store::new(&[root.to_string_lossy().into_owned()], false)?;
    let current = || super::relay::sharing() && folder().as_ref() == Some(&root);
    let create = v["action"] == "create_note";
    if !create && v["action"] != "open_note" {
        let result = catalog(&store, v, current)?;
        return current().then_some(result).ok_or_else(refused);
    }
    let name = v[if create { "filename" } else { "noteId" }]
        .as_str()
        .filter(|s| valid(s))
        .ok_or_else(refused)?;
    if create {
        let content = v["content"].as_str().ok_or_else(refused)?;
        if name.contains('/')
            || name.len() > 200
            || !name.to_ascii_lowercase().ends_with(".md")
            || content.len() > 65536
            || !current()
        {
            return Err(refused());
        }
        store.create(name, content)?;
    }
    let path = store.resolve_note(name, true)?;
    if !path.is_file() {
        return Err(refused());
    }
    let (tab, revision) = relay_window(move |ws, window, cx| {
        if ws.workspace_root() != Some(root) || store.resolve_note(path.to_str()?, true).ok()? != path
        {
            return None;
        }
        ws.open_for_agent(&path, window, cx);
        let view = ws.tab_views().get(ws.active_index())?;
        if view.read(cx).path.as_ref()?.canonicalize().ok()? != path.canonicalize().ok()? {
            return None;
        }
        let session = reze_services::agent_bridge::session_id()?;
        let id = format!(
            "{session}:w{}:t{}",
            cx.entity().entity_id().as_u64(),
            view.entity_id().as_u64()
        );
        Some((
            id,
            reze_services::agent_bridge::revision(&view.read(cx).text),
        ))
    })
    .ok_or_else(refused)?;
    Ok(json!({"tabId":tab,"noteId":name,"revision":revision,"created":create}))
}

fn scoped(path: &Path) -> Result<Store> {
    let root = folder().ok_or_else(refused)?;
    let store = Store::new(&[root.to_string_lossy().into_owned()], false)?;
    store.resolve_note(&path.to_string_lossy(), true)?;
    Ok(store)
}

/// A patched note must not turn a viewport capture into a file reader.
pub fn check_capture(note: &TabNote) -> Result<()> {
    if reze_core::image_sources(&note.source)
        .iter()
        .all(|s| s.starts_with("data:"))
    {
        return Ok(());
    }
    let root = folder().ok_or_else(refused)?;
    if super::tools::picture_outside_scope(&note.source, &note.path.to_string_lossy(), &[root])
        .is_some()
    {
        return Err(refused());
    }
    Ok(())
}

fn output_svg(text: &str) -> Result<String> {
    if text.len() > 32000 {
        return Err(refused());
    }
    let lines: Vec<_> = text.lines().collect();
    let width = lines.iter().map(|s| s.chars().count()).max().unwrap_or(0) * 18 + 40;
    let height = lines.len() * 24 + 40;
    let mut svg =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">"#);
    for (i, line) in lines.iter().enumerate() {
        let escaped = line
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        svg.push_str(&format!(r#"<text x="20" y="{}" xml:space="preserve" font-family="monospace" font-size="16">{escaped}</text>"#,36+i*24));
    }
    Ok(svg + "</svg>")
}

pub fn figure(live: &Live, id: &str, v: &Value) -> Result<Value> {
    let note = live.note(id)?;
    let mut cells = crate::agents::relay_outputs(
        id.trim_start_matches("tab:").to_owned(),
        note.revision.clone(),
    );
    cells.sort_by_key(|c| c.0);
    let mut outputs = vec![];
    for (cell, result) in &cells {
        let Ok(out) = result.as_ref() else { continue };
        for (index, svg) in out.figures.iter().enumerate() {
            outputs.push((
                format!("plot:{cell}:{index}:{}", store::digest(svg.as_bytes())),
                "plot",
                svg.as_str(),
            ));
        }
        for (kind, text) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
            if !text.is_empty() {
                outputs.push((
                    format!("{kind}:{cell}:{}", store::digest(text.as_bytes())),
                    kind,
                    text.as_str(),
                ));
            }
        }
    }
    if v["action"] == "list_figures" {
        let (offset, limit) = page(v);
        let mut rows: Vec<_> = outputs
            .iter()
            .skip(offset)
            .take(limit)
            .map(|(id, kind, _)| json!({"id":id,"kind":kind}))
            .collect();
        let mut total = outputs.len();
        let diagrams = tab_files::diagrams(
            &note.source,
            &note.revision,
            super::live::params(
                json!({"action":"list_diagrams","offset":offset.saturating_sub(total),"limit":(limit-rows.len()).max(1)}),
            ),
        )?;
        total += diagrams["total"].as_u64().unwrap_or_default() as usize;
        for d in diagrams["diagrams"]
            .as_array()
            .ok_or_else(refused)?
            .iter()
            .take(limit - rows.len())
        {
            rows.push(json!({"id":d["id"],"kind":d["kind"],"sourceStart":d["sourceStart"],"preview":d["preview"]}));
        }
        let end = offset.saturating_add(rows.len());
        return Ok(
            json!({"figures":rows,"revision":note.revision,"nextOffset":(end<total).then_some(end)}),
        );
    }
    if v["expectedRevision"] != note.revision {
        return Err(refused());
    }
    let key = v["figureId"].as_str().ok_or_else(refused)?;
    let width = v["width"].as_u64().unwrap_or(1200).clamp(64, 1600) as u32;
    let data = if let Some((_, kind, text)) = outputs.iter().find(|o| o.0 == key) {
        let svg = if *kind == "plot" {
            reze_core::plot::paint(text, None)
        } else {
            output_svg(text)?
        };
        tab_files::draw("svg", &svg, width, IMAGE_BUDGET)?.0
    } else {
        let diagram = reze_core::agent_ops::handle(
            &json!({"action":"diagram_source","diagramId":key,"expectedRevision":note.revision}),
            &note.source,
        )
        .map_err(Error::usage)?;
        if diagram["kind"] != "image" {
            tab_files::draw(
                diagram["kind"].as_str().ok_or_else(refused)?,
                diagram["source"].as_str().ok_or_else(refused)?,
                width,
                IMAGE_BUDGET,
            )?
            .0
        } else {
            let url = diagram["url"].as_str().ok_or_else(refused)?;
            let (mime, bytes) = if url.starts_with("data:") {
                let (mime, data) = reze_portable::image_bytes(url).map_err(|_| refused())?;
                (mime.to_owned(), data)
            } else {
                let path = reze_document::links::percent_decode(url).ok_or_else(refused)?;
                if !valid(&path) {
                    return Err(refused());
                }
                tab_files::picture(&scoped(&note.path)?.roots, &note, url, &note.revision)?
            };
            if mime.contains("svg") {
                tab_files::draw(
                    "svg",
                    std::str::from_utf8(&bytes).map_err(|_| refused())?,
                    width,
                    IMAGE_BUDGET,
                )?
                .0
            } else {
                let mut reader =
                    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
                let mut limits = image::Limits::default();
                limits.max_alloc = Some(128 * 1024 * 1024);
                reader.limits(limits);
                let mut image = reader
                    .decode()
                    .map_err(|_| refused())?
                    .thumbnail(width, 8192);
                loop {
                    let mut buf = std::io::Cursor::new(Vec::new());
                    image
                        .write_to(&mut buf, image::ImageFormat::Png)
                        .map_err(|_| refused())?;
                    if buf.get_ref().len() <= IMAGE_BUDGET {
                        break buf.into_inner();
                    }
                    image =
                        image.thumbnail((image.width() / 2).max(1), (image.height() / 2).max(1));
                }
            }
        }
    };
    if data.len() > IMAGE_BUDGET {
        return Err(refused());
    }
    Ok(json!({"mime_type":"image/png","data":STANDARD.encode(data)}))
}

/// A connection owns one bounded, immutable download. Disconnect drops its bytes.
pub struct Download {
    meta: Value,
    bytes: Vec<u8>,
    created: Instant,
}
impl Download {
    pub fn new(note: TabNote, v: &Value) -> Result<Self> {
        if v["expectedRevision"] != note.revision {
            return Err(refused());
        }
        let format = v["format"].as_str().ok_or_else(refused)?;
        let (mime, bytes) = match format {
            "md" => ("text/markdown", note.source.into_bytes()),
            "pdf" => {
                let linked = reze_core::image_sources(&note.source)
                    .iter()
                    .any(|s| !s.starts_with("data:"));
                let mut assets = Default::default();
                if linked {
                    scoped(&note.path)?;
                    if matches!(
                        store::extension(&note.path).as_str(),
                        "reze" | "smd" | "fmd"
                    ) {
                        if note.dirty {
                            return Err(refused());
                        }
                        assets = store::load(&note.path)?.assets;
                    }
                }
                let entry = Entry::live(note.source, assets, false);
                (
                    "application/pdf",
                    export::pdf_bytes(
                        None,
                        &note.path,
                        &entry,
                        &export::pdf_options(None)?.0,
                        None,
                    )?,
                )
            }
            _ => return Err(refused()),
        };
        if bytes.len() > 128 * 1024 * 1024 {
            return Err(refused());
        }
        let meta = json!({"phase":"completed","status":"completed","jobId":v["requestId"],"filename":format!("note.{format}"),"format":format,"mimeType":mime,"bytes":bytes.len(),"sha256":store::digest(&bytes)});
        Ok(Self {
            meta,
            bytes,
            created: Instant::now(),
        })
    }
    pub fn read(&self, v: &Value) -> Result<Value> {
        if self.created.elapsed().as_secs() > 900 || self.meta["jobId"] != v["jobId"] {
            return Err(refused());
        }
        let mut result = self.meta.clone();
        if v["action"] == "export_chunk" {
            let offset = v["offset"].as_u64().unwrap_or(0) as usize;
            let limit = v["limit"].as_u64().unwrap_or(262144).clamp(1, 524288) as usize;
            if offset > self.bytes.len() {
                return Err(refused());
            }
            let end = self.bytes.len().min(offset + limit);
            result["body"] = STANDARD.encode(&self.bytes[offset..end]).into();
            result["offset"] = offset.into();
            result["nextOffset"] = json!((end < self.bytes.len()).then_some(end));
        }
        Ok(result)
    }
    pub fn status(&self) -> Value {
        self.meta.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_workspace_notes_are_searchable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(dir.path().join("private.md"), "outside").unwrap();
        let db = Store::new(&[root.to_str().unwrap().into()], false).unwrap();
        for name in [
            "/a.md",
            "../a.md",
            "nested/../a.md",
            "C:\\a.md",
            "~/a.md",
            "a//b.md",
            ".secret.md",
            "a.md:stream",
        ] {
            assert!(!valid(name));
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), root.join("escape")).unwrap();
            assert!(db.resolve_note("escape/private.md", true).is_err());
        }
        db.create("a.md", "hello").unwrap();
        db.create("nested/b.reze", "A needle here").unwrap();
        assert!(db.create("a.md", "replacement").is_err());
        assert_eq!(std::fs::read_to_string(root.join("a.md")).unwrap(), "hello");
        let request = json!({"action":"search_notes","query":"NEEDLE","limit":1});
        assert!(catalog(&db, &request, || false).is_err());
        let page = catalog(&db, &request, || true).unwrap();
        assert_eq!(page["nextOffset"], 1);
        let page = catalog(
            &db,
            &json!({"action":"search_notes","query":"needle","offset":1}),
            || true,
        )
        .unwrap();
        assert_eq!(
            page["notes"],
            json!([{"noteId":"nested/b.reze","snippet":"A needle here"}])
        );
        assert!(page["nextOffset"].is_null());
    }

    #[test]
    fn export_is_revision_checked_and_chunked() {
        let text = "hello 🐦".repeat(80000);
        let note = || TabNote {
            path: PathBuf::new(),
            source: text.clone(),
            revision: "current".into(),
            dirty: true,
        };
        let mut request = json!({"format":"md","expectedRevision":"stale","requestId":"test"});
        assert!(Download::new(note(), &request).is_err());
        request["expectedRevision"] = "current".into();
        let export = Download::new(note(), &request).unwrap();
        assert!(export.read(&json!({"jobId":"other"})).is_err());
        let mut data = vec![];
        loop {
            let part=export.read(&json!({"jobId":"test","action":"export_chunk","offset":data.len(),"limit":524288})).unwrap();
            assert!(part.to_string().len() < 750000);
            data.extend(STANDARD.decode(part["body"].as_str().unwrap()).unwrap());
            if part["nextOffset"].is_null() {
                break;
            }
            assert_eq!(part["nextOffset"], data.len());
        }
        assert_eq!(data, text.as_bytes());
        assert_eq!(export.status()["sha256"], store::digest(&data));
    }

    #[test]
    fn android_chart_and_tall_svg_keep_the_whole_drawing() {
        let request = json!({"op":"diagramSvg","kind":"reze-chart","text":r#"{"series":[{"expression":"x"}]}"#});
        let rendered = reze_core::android_native::edit_json(&request.to_string());
        let svg: String = serde_json::from_str(&rendered).unwrap();
        assert!(svg.contains("<svg"));
        let note = "```svg\n<svg xmlns='http://www.w3.org/2000/svg' width='100' height='600'><rect width='100' height='60' fill='red'/><rect y='540' width='100' height='60' fill='blue'/></svg>\n```";
        let result = tab_files::diagrams(
            note,
            "current",
            super::super::live::params(json!({"action":"list_diagrams"})),
        )
        .unwrap();
        let id = result["diagrams"][0]["id"].as_str().unwrap();
        assert!(tab_files::diagram_image(note, "current", id, "stale", 200).is_err());
        let (png, w, h) = tab_files::diagram_image(note, "current", id, "current", 200).unwrap();
        assert_eq!(h, 6 * w);
        let pixels = image::load_from_memory(&png).unwrap().into_rgb8();
        assert_eq!(pixels.get_pixel(w / 2, 10).0, [255, 0, 0]);
        assert_eq!(pixels.get_pixel(w / 2, h - 10).0, [0, 0, 255]);
    }

    #[test]
    fn pdf_and_text_figure_are_real_documents() {
        let note = TabNote {
            path: PathBuf::new(),
            source: "# Paper".into(),
            revision: "current".into(),
            dirty: true,
        };
        let pdf = Download::new(
            note,
            &json!({"format":"pdf","expectedRevision":"current","requestId":"id"}),
        )
        .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        let svg = output_svg("a < b & c\nsecond line").unwrap();
        let (png, w, h) = tab_files::draw("svg", &svg, 800, IMAGE_BUDGET).unwrap();
        assert!(png.starts_with(b"\x89PNG") && w > 0 && h > 0);
    }
}
