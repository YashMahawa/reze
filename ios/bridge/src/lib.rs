//! Reze's shared core for the iOS app, behind one C function: a JSON request
//! in, JSON or packed pixels out. Every operation is the function Android
//! calls through JNI, so both apps read, draw and edit a note alike.
//! Offsets are UTF-16 units, as in Swift's `NSString`.

use anyhow::{anyhow, bail, Result};
use reze_core::android_native::{self as native, Raster};
use reze_core::shared_json as shared;
use reze_document::{find, note_links, outline, relink, seed_color, table_layout, MathSnippet};
use reze_portable::{Note, PortableDocument};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The longest note Read lays out, as on Android.
const MAX_READ: usize = 4 * 1_048_576;

struct Request(Value);

impl Request {
    fn text(&self, name: &str) -> Result<&str> {
        self.0[name].as_str().ok_or_else(|| anyhow!("Missing {name}"))
    }
    fn number(&self, name: &str) -> f32 {
        self.0[name].as_f64().unwrap_or(0.0) as f32
    }
    fn index(&self, name: &str) -> usize {
        self.0[name].as_u64().unwrap_or(0) as usize
    }
    fn flag(&self, name: &str) -> bool {
        self.0[name].as_bool().unwrap_or(false)
    }
    /// A colour as `0xAARRGGBB`.
    fn colour(&self, name: &str) -> i32 {
        self.0[name].as_u64().unwrap_or(0) as u32 as i32
    }
    fn list(&self, name: &str) -> Vec<&str> {
        self.0[name].as_array().map(|items| items.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
    }
}

fn picture(raster: Option<Raster>) -> Vec<u8> {
    Raster::pack(&[raster])
}

fn units_before(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

fn run(request: &[u8], blob: Option<&[u8]>) -> Result<Vec<u8>> {
    let r = Request(serde_json::from_slice(request)?);
    let bytes = || blob.ok_or_else(|| anyhow!("Missing file"));
    let answer: Value = match r.text("op")? {
        // Already JSON text, or pixels: handed over as they are.
        "document" => {
            let source = r.text("markdown")?;
            if source.len() > MAX_READ {
                bail!("This note is too long to read here");
            }
            return Ok(native::document_json(source).into_bytes());
        }
        "live" => return Ok(native::live_json(r.text("markdown")?).into_bytes()),
        "edit" => return Ok(native::edit_json(&r.0["request"].to_string()).into_bytes()),
        "search" => {
            return Ok(shared::search_json(r.text("markdown")?, r.text("query")?, r.flag("case"), r.flag("drawings"), r.index("limit")).into_bytes())
        }
        "headings" => return Ok(shared::headings_json(r.text("markdown")?, r.index("limit")).into_bytes()),
        "grammar" => return Ok(shared::grammar_json(r.text("markdown")?, r.text("device")?).into_bytes()),
        "webImage" => return Ok(native::web_image_json(r.text("dir")?, r.text("target")?, r.flag("enabled")).into_bytes()),
        "webImageCard" => {
            return Ok(native::web_image_card_json(
                r.text("url")?, r.text("alt")?, r.flag("failed"), r.text("failedText")?, r.number("width").into(), r.number("em").into(),
            )
            .into_bytes())
        }
        "themeLibrary" => return Ok(reze_core::theme_library::request(&r.0["request"].to_string()).into_bytes()),
        "validateTheme" => return Ok(reze_core::theme::response(r.text("theme")?).into_bytes()),
        "formulas" => {
            let snippets: Vec<MathSnippet> = serde_json::from_value(r.0["snippets"].clone())?;
            return Ok(Raster::pack(&native::formulas(&snippets, r.number("scale"), r.text("ink")?)));
        }
        "svg" => return Ok(picture(native::svg_fitted(r.text("source")?, r.number("width"), r.number("density"), r.number("body")))),
        "diagram" => {
            return Ok(picture(native::diagram(r.text("source")?, r.flag("dark"), r.number("width"), r.number("density"), r.number("body"))))
        }
        "themedDiagram" => {
            return Ok(picture(native::themed_diagram(
                r.text("source")?, r.colour("paper"), r.colour("accent"), r.number("width"), r.number("density"), r.number("body"),
            )))
        }
        "themedSvg" => {
            return Ok(picture(native::themed_svg(
                r.text("source")?, r.colour("paper"), r.colour("ink"), r.flag("monochrome"), r.number("width"), r.number("density"), r.number("body"),
            )))
        }
        "svgRegion" => {
            return Ok(picture(native::svg_region(
                r.text("source")?, r.number("fullWidth"), r.number("x"), r.number("y"), r.index("width") as u32, r.index("height") as u32,
            )))
        }
        "themedSvgText" => json!(native::themed_svg_text(r.text("source")?, r.colour("paper"), r.colour("ink"), r.flag("monochrome"))),
        "themedDiagramSvg" => json!(native::themed_diagram_svg(r.text("source")?, r.colour("paper"), r.colour("accent"))),
        "codeSpans" => json!(native::code_spans(r.text("language")?, r.text("code")?)),
        "anchorOffset" => {
            let markdown = r.text("markdown")?;
            json!(outline::anchor_offset(markdown, r.text("fragment")?).map(|at| units_before(markdown, at)))
        }
        "headingNamed" => json!(outline::heading_named(r.list("titles"), r.text("fragment")?)),
        "pastedPattern" => json!(find::pasted(r.text("term")?)),
        "counts" => {
            let (words, characters) = outline::counts(r.text("markdown")?);
            json!([words, characters])
        }
        "notesAt" => {
            let index = note_links::Index::new(r.list("paths"));
            let mut found = Vec::new();
            for path in r.list("wanted") {
                if let Some(at) = index.at(path, true).map(|at| index.place(at)).filter(|at| !found.contains(at)) {
                    found.push(at);
                }
            }
            json!(found)
        }
        "notesNamed" => {
            let index = note_links::Index::new(r.list("paths"));
            let named: Vec<_> = index.named(r.text("query")?, r.0["folder"].as_str()).into_iter().map(|at| index.place(at)).collect();
            json!(named)
        }
        // `notes` are `[path before the move, text]`; the answer holds each
        // one's new text, or null where no link changes.
        "relink" => {
            let relinker = relink::Relinker::new(relink::Moved { from: r.text("from")?, to: r.text("to")? }, r.list("paths"));
            let notes = r.0["notes"].as_array().ok_or_else(|| anyhow!("Missing notes"))?;
            json!(notes
                .iter()
                .map(|note| relinker.relink(note[1].as_str().unwrap_or_default(), note[0].as_str().unwrap_or_default()))
                .collect::<Vec<_>>())
        }
        // `[[piece, its end in the source], …]`.
        "mathPieces" => {
            let tex = r.text("tex")?;
            json!(reze_document::math_break::parts(tex).into_iter().map(|(piece, range)| json!([piece, tex[..range.end].encode_utf16().count()])).collect::<Vec<_>>())
        }
        "wrappedTex" => json!(reze_document::math_break::wrapped_tex(r.text("tex")?, r.number("width") as f64)),
        // `columns` are `[longest word, widest formula, whole line]`.
        "tableWidths" => {
            let part = |column: &Value, at: usize| column[at].as_f64().unwrap_or(0.0) as f32;
            let columns: Vec<_> = r.0["columns"].as_array().into_iter().flatten().map(|column| table_layout::ColumnMeasure {
                longest_word: part(column, 0), widest_object: part(column, 1), one_line: part(column, 2),
            }).collect();
            json!(table_layout::table_column_widths(&columns, r.number("room"), r.number("em")).0)
        }
        "chart" => reze_core::chart::samples_json(r.text("source")?, &r.0["values"])?,
        "seedRoles" => {
            let seed = seed_color::Hct::of(r.colour("seed") as u32 & 0xff_ffff);
            json!(seed_color::roles(seed, r.flag("dark")))
        }
        "agent" => match reze_core::agent_ops::handle(&r.0["request"], r.text("content")?) {
            Ok(result) => json!({ "result": result }),
            Err(error) => json!({ "error": error }),
        },
        "gifFrames" => json!(reze_portable::gif_frames(bytes()?)),
        "webImageFinish" => json!(native::web_image_finish(r.text("dir")?, r.text("url")?, blob.map(<[u8]>::to_vec))),
        "imageSources" => json!(reze_core::image_sources(r.text("markdown")?)),
        "fontFamilies" => json!(reze_core::font_families(bytes()?)),
        "fonts" => json!(native::PHONE_FONTS.set(r.list("paths").into_iter().map(PathBuf::from).collect()).is_ok()),
        // A note file: its text, and the pictures a portable one carries.
        "openNote" => match Note::decode(bytes()?.to_vec(), r.text("extension")?)? {
            Note::Markdown { text, utf8_bom } => json!({ "markdown": text, "bom": utf8_bom }),
            Note::Portable { document, compressed } => {
                json!({ "markdown": document.markdown, "assets": document.assets, "compressed": compressed })
            }
        },
        "noteText" => json!(Note::searchable_text(bytes()?.to_vec(), r.text("extension")?)?),
        // `assets` maps a name to its `data:` URL.
        "packNote" => {
            let assets: BTreeMap<String, String> = serde_json::from_value(r.0["assets"].clone())?;
            let note = PortableDocument::new(r.text("markdown")?.to_owned(), assets);
            return if r.flag("compressed") { note.encode_compressed() } else { Ok(note.encode()?.into_bytes()) };
        }
        "assetData" => json!(reze_portable::asset_data(r.text("name")?, bytes()?)?),
        "exportPdf" => {
            let markdown = r.text("markdown")?;
            let options: reze_core::PdfOptions = serde_json::from_value(r.0["options"].clone())?;
            let assets = reze_core::pdf_assets::load_referenced_assets(markdown, Path::new(r.text("assets")?))?;
            let web = r.text("webImages")?;
            let mut web_picture =
                |source: &str| Ok(if web.is_empty() { None } else { reze_core::pdf_assets::cached_web_picture(Path::new(web), source) });
            return reze_core::pdf_assets::export_note(markdown, &options, assets, &mut web_picture, &|| false);
        }
        // `paths` maps a picture's target to its `[type, file]`.
        "exportObsidian" => {
            let paths: HashMap<String, (String, PathBuf)> = serde_json::from_value(r.0["paths"].clone())?;
            let mut vault = reze_core::obsidian::Vault::default();
            vault.add_note(r.text("name")?, r.text("markdown")?, &|target| {
                let (mime, path) = paths.get(target)?;
                Some((mime.clone(), std::fs::read(path).ok()?))
            })?;
            return vault.zip();
        }
        other => bail!("Unknown request: {other}"),
    };
    Ok(answer.to_string().into_bytes())
}

/// An error's first byte, which starts neither JSON nor a picture's size.
const FAILED: u8 = 0xff;

/// `run`, with an error or a panic as [`FAILED`] and its message.
fn answer(request: &[u8], blob: Option<&[u8]>) -> Vec<u8> {
    let message = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(request, blob))) {
        Ok(Ok(bytes)) => return bytes,
        Ok(Err(error)) => format!("{error:#}"),
        Err(_) => "Something went wrong in Reze".into(),
    };
    let mut out = vec![FAILED];
    out.extend_from_slice(message.as_bytes());
    out
}

/// # Safety
/// `request` and `blob` (when not null) point to as many readable bytes as
/// their lengths say, and `length` to a writable `size_t`.
#[no_mangle]
pub unsafe extern "C" fn reze_call(
    request: *const u8, request_length: usize, blob: *const u8, blob_length: usize, length: *mut usize,
) -> *mut u8 {
    let request = std::slice::from_raw_parts(request, request_length);
    let blob = (!blob.is_null()).then(|| std::slice::from_raw_parts(blob, blob_length));
    let out = answer(request, blob).into_boxed_slice();
    *length = out.len();
    Box::into_raw(out).cast()
}

/// # Safety
/// `bytes` and `length` are what one `reze_call` gave, freed once.
#[no_mangle]
pub unsafe extern "C" fn reze_free(bytes: *mut u8, length: usize) {
    if !bytes.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes, length)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(request: Value, blob: Option<&[u8]>) -> Vec<u8> {
        let bytes = request.to_string();
        let mut length = 0;
        // SAFETY: the slices live through the call, and the answer is freed once.
        unsafe {
            let (at, size) = blob.map_or((std::ptr::null(), 0), |b| (b.as_ptr(), b.len()));
            let out = reze_call(bytes.as_ptr(), bytes.len(), at, size, &mut length);
            let copy = std::slice::from_raw_parts(out, length).to_vec();
            reze_free(out, length);
            copy
        }
    }
    fn value(request: Value) -> Value {
        serde_json::from_slice(&call(request, None)).unwrap()
    }

    #[test]
    fn a_note_reads_as_blocks_with_utf16_places() {
        let blocks = value(json!({"op": "document", "markdown": "😀 one\n\n# Two"}));
        assert_eq!(blocks[1]["kind"], "heading");
        // A heading's place is where its words start.
        assert_eq!(blocks[1]["source"], 10);
        assert_eq!(value(json!({"op": "anchorOffset", "markdown": "😀 one\n\n# Two", "fragment": "two"})), 8);
    }

    #[test]
    fn a_formula_comes_as_pixels() {
        let out = call(json!({"op": "formulas", "snippets": [{"tex": "x^2", "display": false}], "scale": 2.0, "ink": "#102030"}), None);
        let size = |at: usize| u32::from_be_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        assert!(size(0) > 0 && size(4) > 0);
        assert_eq!(out.len(), 12 + size(0) * size(4) * 4);
    }

    #[test]
    fn a_portable_note_opens_as_it_was_packed() {
        let packed = call(json!({"op": "packNote", "markdown": "# नमस्ते", "assets": {}, "compressed": true}), None);
        let open = json!({"op": "openNote", "extension": "reze"}).to_string();
        let note: Value = serde_json::from_slice(&answer(open.as_bytes(), Some(&packed))).unwrap();
        assert_eq!(note["markdown"], "# नमस्ते");
        assert_eq!(note["compressed"], true);
    }

    #[test]
    fn a_moved_note_keeps_its_links() {
        let out = value(json!({"op": "relink", "paths": ["a.md", "b.md"], "from": "b.md", "to": "sub/b.md",
            "notes": [["a.md", "[b](b.md)"], ["a.md", "none"]]}));
        assert_eq!(out, json!(["[b](sub/b.md)", null]));
    }

    #[test]
    fn a_chart_follows_its_slider() {
        let source = r#"{"title":"Line","x":{"min":0,"max":2,"steps":8},"series":[{"expression":"a*x"},{"expression":"1/(x-1)"}],"sliders":[{"name":"a","min":0,"max":5,"value":1}]}"#;
        let chart = value(json!({"op": "chart", "source": source, "values": {"a": 3}}));
        assert_eq!(chart["series"][0]["points"][8], json!([2.0, 6.0]));
        assert_eq!(chart["series"][1]["points"][4], Value::Null);
        assert_eq!(chart["sliders"][0]["value"], 3.0);
    }

    #[test]
    fn a_table_shares_its_room() {
        let widths = value(json!({"op": "tableWidths", "columns": [[40, 0, 400], [40, 0, 400]], "room": 300, "em": 14}));
        assert_eq!(widths.as_array().unwrap().iter().map(|w| w.as_f64().unwrap()).sum::<f64>(), 300.0);
    }

    #[test]
    fn a_bad_request_says_why() {
        for request in [json!({"op": "nothing"}), json!({"op": "document"})] {
            let out = call(request, None);
            assert_eq!(out[0], FAILED);
            assert!(out.len() > 1);
        }
    }
}
