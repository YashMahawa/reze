//! Data for the native Android reader: the shared block model as JSON, and
//! maths and diagrams drawn to premultiplied RGBA pixels with resvg, so the
//! app needs no web engine. Platform-free so it is tested on the host; the
//! JNI wrappers live in `lib.rs`.
use resvg::{tiny_skia, usvg};
use reze_document::{rich_presentation_html, MathSnippet};
use std::sync::OnceLock;

/// One bitmap never exceeds this, whatever the zoom (16 MiB).
pub const MAX_BITMAP_BYTES: usize = 16 * 1024 * 1024;

/// Blocks of `source`, including the callout and table-header fields the
/// desktop JSON leaves out.
pub fn document_json(source: &str) -> String {
    // UTF-16 offset of a byte, for Java strings, by walking forward once.
    let (mut byte, mut unit) = (0usize, 0u32);
    let mut utf16 = |target: usize| {
        let target = target.min(source.len());
        if target < byte {
            (byte, unit) = (0, 0);
        }
        for (at, character) in source[byte..].char_indices() {
            if byte + at >= target {
                break;
            }
            unit += character.len_utf16() as u32;
        }
        // Land on a character boundary at or after `target`.
        let mut end = target;
        while end < source.len() && !source.is_char_boundary(end) {
            end += 1;
        }
        byte = end;
        unit
    };
    // Raw HTML in notes (a README's centred logo, links, `<details>`) reads
    // as on GTK: `align`, `details` and `imageSizes` ride along when set.
    let blocks: Vec<_> = rich_presentation_html(source)
        .iter()
        .map(|block| {
            let mut value = serde_json::to_value(block).unwrap_or_default();
            // Where the block starts in the note, so every mode can keep its
            // place on the same text (Read rows and Live/Source lines).
            value["source"] = block.source_start.map_or(serde_json::Value::Null, |start| utf16(start).into());
            value["callout"] = serde_json::json!(block.callout_start);
            value["calloutEnd"] = block.callout_end.into();
            if let Some(open) = block.callout_fold {
                value["calloutFold"] = (if open { "open" } else { "folded" }).into();
            }
            value["tableHeader"] = block.table_header.into();
            value
        })
        .collect();
    serde_json::to_string(&blocks).unwrap_or_default()
}

/// Live-mode layout with UTF-16 offsets (Java strings): `spans` are
/// `[start, end, style, a, b]`, `decorations` `[start, end, kind, arg]` and
/// `elements` `[start, end, kind, …]` for formulas, images and diagrams the
/// editor draws over their source when the caret is elsewhere.
pub fn live_json(source: &str) -> String {
    use serde_json::json;
    use reze_document::{live_elements, live_layout, LiveDecoration, LiveElement, LiveStyle};
    // UTF-16 offset of every byte and every character.
    let mut by_byte = vec![0u32; source.len() + 1];
    let mut by_char = Vec::with_capacity(source.len() + 1);
    let mut unit = 0u32;
    for (byte, character) in source.char_indices() {
        by_char.push(unit);
        by_byte[byte..byte + character.len_utf8()].fill(unit);
        unit += character.len_utf16() as u32;
    }
    by_byte[source.len()] = unit;
    by_char.push(unit);
    let bytes = |range: &std::ops::Range<usize>| (by_byte[range.start], by_byte[range.end.min(source.len())]);
    let (mut spans, decorations) = live_layout(source, true);
    spans.extend(reze_document::highlight_spans(source));
    // A formula's commands come after it, so Source draws them over it.
    spans.sort_by_key(|span| span.style == LiveStyle::MathCommand);
    let spans: Vec<_> = spans.iter().map(|span| {
        let (start, end) = bytes(&span.bytes);
        let (name, a, b) = match span.style {
            LiveStyle::Marker => ("marker", 0, 0),
            LiveStyle::Heading(level) => ("heading", level, 0),
            LiveStyle::Bold => ("bold", 0, 0),
            LiveStyle::Italic => ("italic", 0, 0),
            LiveStyle::Strike => ("strike", 0, 0),
            LiveStyle::Highlight => ("highlight", 0, 0),
            LiveStyle::Code => ("code", 0, 0),
            // `a` 1: a `\command` inside the formula (Source colours it apart).
            LiveStyle::Math => ("math", 0, 0),
            LiveStyle::MathCommand => ("math", 1, 0),
            LiveStyle::Link => ("link", 0, 0),
            LiveStyle::Quote => ("quote", 0, 0),
            LiveStyle::CalloutTitle => ("calloutTitle", 0, 0),
            LiveStyle::CalloutTop | LiveStyle::CalloutBottom => ("calloutEdge", 0, 0),
            LiveStyle::ListItem(depth, marker) => ("list", depth, marker),
            LiveStyle::Blank => ("blank", 0, 0),
            LiveStyle::Properties => ("properties", 0, 0),
        };
        json!([start, end, name, a, b])
    }).collect();
    let decorations: Vec<_> = decorations.iter().map(|decoration| {
        let (start, end) = bytes(decoration.range());
        match decoration {
            LiveDecoration::Rule(_) => json!([start, end, "rule", ""]),
            LiveDecoration::HeadingRule(_) => json!([start, end, "headingRule", ""]),
            LiveDecoration::Callout(_, kind) => json!([start, end, "callout", kind]),
            LiveDecoration::Quote(_) => json!([start, end, "quoteCard", ""]),
            LiveDecoration::Bullet(_, depth) => json!([start, end, "bullet", depth.to_string()]),
        }
    }).collect();
    let chars = |index: i32| by_char[(index.max(0) as usize).min(by_char.len() - 1)];
    let elements: Vec<_> = live_elements(source).into_iter().filter_map(|(range, element)| {
        let (start, end) = (chars(range.start), chars(range.end));
        Some(match element {
            LiveElement::Formula(math) => json!([start, end, "formula", math.tex, math.display]),
            LiveElement::Image { target, title, display } => json!([start, end, "image", &*target, &*title, display]),
            LiveElement::Diagram { source, mermaid } => json!([start, end, "diagram", &*source, mermaid]),
            LiveElement::Table(_) => json!([start, end, "table"]),
            LiveElement::Steps(source) => json!([start, end, "steps", steps_json(&source)]),
        })
    }).collect();
    json!({ "spans": spans, "decorations": decorations, "elements": elements }).to_string()
}

fn steps_json(source: &str) -> serde_json::Value {
    use serde_json::{json, Value};
    let Some(deck) = reze_document::parse_steps(source) else { return Value::Null };
    let steps: Vec<_> = deck.steps.into_iter().map(|step| json!({
        "label": step.label,
        "body": step.body,
    })).collect();
    json!({ "title": deck.title, "intro": deck.intro, "steps": steps })
}

/// UTF-16 offset (Java) → character offset, clamped.
fn to_chars(text: &str, units: usize) -> usize {
    let mut count = 0;
    for (chars, character) in text.chars().enumerate() {
        if count >= units {
            return chars;
        }
        count += character.len_utf16();
    }
    text.chars().count()
}

/// Character offset → UTF-16 offset.
fn to_units(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

fn edit_value(text: &str, edit: reze_document::editing::Edit) -> serde_json::Value {
    let result: String = {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..edit.start].iter().collect();
        out.push_str(&edit.text);
        out
    };
    let after = result.clone() + &text.chars().skip(edit.end).collect::<String>();
    serde_json::json!({
        "start": to_units(text, edit.start),
        "end": to_units(text, edit.end),
        "text": edit.text,
        "select": [to_units(&after, edit.select.0), to_units(&after, edit.select.1)],
    })
}

/// The editing transforms of `reze_document::editing` for the Android
/// editors, as one JSON call: `{"op": …}` in, a JSON result out. Offsets in
/// and out are UTF-16 units, as Java strings count them.
pub fn edit_json(request: &str) -> String {
    use serde_json::{json, Value};
    use reze_document::editing as edit;
    let Ok(request) = serde_json::from_str::<Value>(request) else { return "null".into() };
    let text = |name: &str| request[name].as_str().unwrap_or_default().to_owned();
    let number = |name: &str| request[name].as_u64().unwrap_or(0) as usize;
    let character = |name: &str| request[name].as_str().and_then(|s| s.chars().next());
    let result = match request["op"].as_str().unwrap_or_default() {
        "enter" => {
            let line = text("line");
            match edit::enter(&line, to_chars(&line, number("caret"))) {
                edit::Enter::Insert(insert) => json!({ "insert": insert }),
                edit::Enter::Replace { len, with } => json!({ "replace": to_units(&line, len), "with": with }),
                edit::Enter::Default => Value::Null,
            }
        }
        "backspace" => {
            let line = text("line");
            let caret = to_chars(&line, number("caret"));
            edit::backspace_marker(&line, caret)
                .map_or(Value::Null, |count| json!(to_units(&line, caret) - to_units(&line, caret - count)))
        }
        "indent" => {
            let line = text("line");
            let (width, indent) = edit::shift_indent(&line, request["outdent"].as_bool().unwrap_or(false));
            json!({ "width": to_units(&line, width), "indent": indent })
        }
        "listed" => json!(!edit::line_prefix(&text("line")).marker.is_empty()),
        "toggle" => {
            let body = text("text");
            let change = edit::toggle_inline(&body, to_chars(&body, number("start")), to_chars(&body, number("end")), &text("marker"));
            edit_value(&body, change)
        }
        "link" => {
            let body = text("text");
            edit_value(&body, edit::make_link(&body, to_chars(&body, number("start")), to_chars(&body, number("end"))))
        }
        // The formatting pill's toggles, the desktop's own.
        "wikilink" => {
            let body = text("text");
            edit_value(&body, edit::toggle_wikilink(&body, to_chars(&body, number("start")), to_chars(&body, number("end"))))
        }
        "block" => {
            let body = text("text");
            let kind = match request["kind"].as_str() {
                Some("numbered") => edit::Block::Numbered,
                Some("task") => edit::Block::Task,
                Some("quote") => edit::Block::Quote,
                _ => edit::Block::Bullet,
            };
            edit_value(&body, edit::toggle_block_lines(&body, to_chars(&body, number("start")), to_chars(&body, number("end")), kind))
        }
        "fence" => {
            let body = text("text");
            let fence = match request["kind"].as_str() {
                Some("maths") => edit::Fence::Maths,
                Some("callout") => edit::Fence::Callout,
                _ => edit::Fence::Code,
            };
            edit_value(&body, edit::toggle_fence(&body, to_chars(&body, number("start")), to_chars(&body, number("end")), fence))
        }
        "snippet" => {
            let body = text("text");
            edit_value(&body, edit::insert_snippet(&body, to_chars(&body, number("caret")), &text("snippet")))
        }
        "formats" => {
            let body = text("text");
            let f = edit::formats_at(&body, to_chars(&body, number("start")), to_chars(&body, number("end")));
            json!({ "bold": f.bold, "italic": f.italic, "strike": f.strike, "highlight": f.highlight,
                    "inline_code": f.code, "inline_math": f.math, "link": f.link, "wikilink": f.note,
                    "heading": f.heading, "list": f.bullet, "numbered": f.numbered, "task": f.task, "quote": f.quote })
        }
        "heading" => json!(edit::set_heading(&text("line"), number("level"))),
        "task" => json!(edit::toggle_task(&text("line"))),
        "pair" => {
            let open = character("typed");
            let close = open.and_then(edit::pair);
            let pairs = open.is_some_and(|open| edit::should_pair(open, character("before"), character("after")));
            json!({ "close": close.map(String::from), "pairs": pairs,
                    "stepsOver": open.is_some_and(|open| edit::steps_over(open, character("after"))) })
        }
        // Auto-pairing as the desktop editors do it: what typing `typed`
        // between `before` and `after` replaces around the caret.
        "typePair" => {
            let (before, after) = (text("before"), text("after"));
            character("typed").and_then(|typed| edit::type_pair(typed, &before, &after)).map_or(Value::Null, |change| {
                let back: String = before.chars().rev().take(change.delete_before).collect();
                let forward: String = after.chars().take(change.delete_after).collect();
                json!({ "deleteBefore": back.encode_utf16().count(), "deleteAfter": forward.encode_utf16().count(),
                        "insert": change.insert, "caret": to_units(&change.insert, change.caret) })
            })
        }
        "backspacePair" => {
            let (before, after) = (text("before"), text("after"));
            edit::backspace_pair(&before, &after).map_or(Value::Null, |(back, forward)| {
                let back: String = before.chars().rev().take(back).collect();
                let forward: String = after.chars().take(forward).collect();
                json!([back.encode_utf16().count(), forward.encode_utf16().count()])
            })
        }
        "paste" => edit::paste_text(&text("clip"), &text("selection"), &text("before"), request["cards"].as_bool().unwrap_or(true))
            .map_or(Value::Null, Value::from),
        "inCode" => json!(edit::in_code(&text("before"))),
        "html" => json!(edit::html_to_markdown(&text("html"))),
        "youtube" => edit::youtube(&text("url")).map_or(Value::Null, |video| {
            json!({ "id": video.id, "start": video.start, "thumbnail": edit::youtube_thumbnail(&video.id),
                    "markdown": edit::youtube_markdown(&text("url"), &text("title")) })
        }),
        "youtubeThumbnail" => edit::youtube_thumbnail_id(&text("target")).map_or(Value::Null, Value::from),
        // The card's shared rules: thumbnails best first, the narrowest
        // accepted (YouTube's grey placeholder is 120 wide), the cache file
        // and the card's widest at 100%.
        "youtubeThumbnails" => json!({
            "candidates": edit::youtube_thumbnail_candidates(&text("id")),
            "minWidth": edit::YOUTUBE_THUMBNAIL_MIN_WIDTH,
            "file": edit::youtube_thumbnail_file(&text("id")),
            "maxWidth": edit::YOUTUBE_CARD_MAX_WIDTH,
        }),
        "isUrl" => json!(edit::is_url(text("text").trim())),
        "noteKey" => json!(edit::note_key(&text("name"))),
        "fuzzy" => {
            let query = text("query");
            let scores: Vec<Value> = request["candidates"].as_array().map(|list| {
                list.iter().map(|candidate| edit::fuzzy_score(&query, candidate.as_str().unwrap_or_default()).map_or(Value::Null, Value::from)).collect()
            }).unwrap_or_default();
            json!(scores)
        }
        "blockOffset" => {
            let body = text("text");
            edit::block_offset(&body, &text("id")).map_or(Value::Null, |at| json!(to_units(&body, at)))
        }
        "assetName" => json!(edit::asset_file_name(&text("stem"), &text("stamp"), &text("extension"))),
        "repairPaste" => json!(reze_document::repair::repair_pasted(&text("text"), &text("before"))),
        "steps" => steps_json(&text("text")),
        "plotDefaults" => json!(crate::plot::DEFAULTS),
        // A Python cell's figure; `theme` (absent: Matplotlib's own colours)
        // has `[r, g, b]` colours.
        "plotSvg" => {
            let theme = &request["theme"];
            let rgb = |value: &Value| [0, 1, 2].map(|at| value[at].as_u64().unwrap_or(0).min(255) as u8);
            let ink = theme.is_object().then(|| crate::plot::Ink {
                paper: rgb(&theme["paper"]),
                text: rgb(&theme["text"]),
                axis: rgb(&theme["axis"]),
                line: rgb(&theme["line"]),
                cycle: crate::plot::cycle(rgb(&theme["primary"]), &theme["others"].as_array().into_iter().flatten().map(rgb).collect::<Vec<_>>()),
            });
            json!(crate::plot::paint(&text("text"), ink.as_ref()))
        }
        // Where Find's matches show in a drawing's words.
        "svgFind" => {
            let (term, on) = (text("term"), |key: &str| request[key].as_bool().unwrap_or(false));
            let mut pattern = if on("regex") { term.clone() } else { regex::escape(&term) };
            if on("word") {
                pattern = format!(r"\b(?:{pattern})\b");
            }
            let svg = text("text");
            let regex = regex::RegexBuilder::new(&pattern).case_insensitive(!on("case")).size_limit(8 << 20).build().ok();
            match regex.filter(|_| !term.is_empty() && svg.contains("<text")).zip(tree(&svg, true)) {
                Some((regex, tree)) => json!(crate::svg_find::rects(&tree, &|words| {
                    regex.find_iter(words).filter(|found| !found.is_empty()).map(|found| found.range()).collect()
                })),
                None => json!([]),
            }
        }
        "diagramSvg" => {
            let kind = text("kind");
            if kind == "reze-chart" {
                json!(crate::render_visual_block(&kind, &text("text")).ok())
            } else if matches!(kind.as_str(), "svg" | "reze-tree" | "reze-diagram") {
                json!(crate::diagram::render_vector_block(&kind, &text("text")).ok())
            } else {
                Value::Null
            }
        }
        _ => Value::Null,
    };
    result.to_string()
}

/// A drawn picture: size in pixels, baseline from the top in pixels (maths
/// only) and premultiplied RGBA rows.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub baseline: f32,
    pub pixels: Vec<u8>,
}

impl Raster {
    /// `[width, height, baseline]` as big-endian 32-bit values, then pixels:
    /// one buffer per picture keeps the JNI surface to a single byte array.
    pub fn pack(items: &[Option<Raster>]) -> Vec<u8> {
        let mut out = Vec::new();
        for item in items {
            let (w, h, b, pixels) = item
                .as_ref()
                .map_or((0, 0, 0.0, &[][..]), |r| (r.width, r.height, r.baseline, &r.pixels[..]));
            out.extend_from_slice(&w.to_be_bytes());
            out.extend_from_slice(&h.to_be_bytes());
            out.extend_from_slice(&b.to_bits().to_be_bytes());
            out.extend_from_slice(pixels);
        }
        out
    }
}

/// Typeset formulas in one engine run. `px_per_pt` is the device size of
/// one typesetting point; `ink` is the `#rrggbb` text colour.
pub fn formulas(snippets: &[MathSnippet], px_per_pt: f32, ink: &str) -> Vec<Option<Raster>> {
    use reze_document::math_break::wrap_of;
    // Display formulas marked with a width are broken to it by the typesetter,
    // as on the desktop; one that will not fit stays whole.
    let wanted: Vec<(String, f64)> = snippets.iter().filter_map(|s| wrap_of(&s.tex).map(|(width, tex)| (tex.to_owned(), width))).collect();
    let mut broken = wanted
        .chunks(32)
        .flat_map(|chunk| crate::reader_plan::wrapped_formula_images(chunk).unwrap_or_else(|_| chunk.iter().map(|_| None).collect()))
        .zip(&wanted)
        .map(|(image, (_, width))| image.filter(|image| image.width <= width + 2.0));
    let ready: Vec<_> = snippets.iter().map(|s| wrap_of(&s.tex).and_then(|_| broken.next().flatten())).collect();
    let plain: Vec<MathSnippet> = snippets.iter().map(|s| MathSnippet { tex: wrap_of(&s.tex).map_or(s.tex.as_str(), |(_, tex)| tex).to_owned(), display: s.display }).collect();
    let images = if ready.iter().all(Option::is_some) {
        ready
    } else {
        let Ok(whole) = crate::reader_plan::formula_images_partial(&plain) else {
            return snippets.iter().map(|_| None).collect();
        };
        ready.into_iter().zip(whole).map(|(broken, whole)| broken.or(whole)).collect()
    };
    images
        .into_iter()
        .map(|image| {
            let image = image?;
            let svg = image.svg.replace("#000000", ink);
            // Size by the engine's own measure (points), as Linux does: the
            // SVG's pt units become 4/3 as many CSS pixels in usvg, which set
            // Android's maths a third larger than the text around it.
            let tree = tree(&svg, false)?;
            let scale = px_per_pt * (image.width as f32) / tree.size().width().max(f32::EPSILON);
            let mut raster = draw(&tree, scale)?;
            raster.baseline = image.baseline.map_or(raster.height as f32, |b| {
                (b / image.height) as f32 * raster.height as f32
            });
            Some(raster)
        })
        .collect()
}

/// A Mermaid diagram fitted to `width` pixels.
pub fn diagram(source: &str, dark: bool, width: f32, density: f32, body: f32) -> Option<Raster> {
    let svg = reze_document::mermaid::render(source, dark)?;
    svg_fitted(&svg, width, density, body)
}

/// A Mermaid diagram drawn straight in the reader's theme (`paper` and
/// `accent` as `0xAARRGGBB`), as GTK draws it, so it needs no recolouring.
pub fn themed_diagram(source: &str, paper: i32, accent: i32, width: f32, density: f32, body: f32) -> Option<Raster> {
    let rgb = |argb: i32| {
        let v = argb as u32;
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    };
    let palette = reze_document::mermaid::Palette::themed(rgb(paper), rgb(accent));
    let svg = reze_document::mermaid::render_with(source, &palette)?;
    svg_fitted(&svg, width, density, body)
}

/// An SVG picture recoloured for the reader's theme paint by paint, as GTK
/// does (`paper` and `ink` as `0xAARRGGBB`): neutral paper and ink follow
/// the theme, coloured shapes keep their colour, and every label is set to
/// read on the shape it sits on. Drawn as it is when it cannot be themed.
pub fn themed_svg(svg: &str, paper: i32, ink: i32, monochrome: bool, width: f32, density: f32, body: f32) -> Option<Raster> {
    let rgb = |argb: i32| {
        let v = argb as u32;
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    };
    match reze_document::svg_theme::adapt(svg, rgb(paper), rgb(ink), monochrome) {
        Some(themed) => svg_fitted(&themed, width, density, body),
        None => svg_fitted(svg, width, density, body),
    }
}

/// The SVG text [`themed_svg`] draws: recoloured for the theme, or as it
/// is when it cannot be themed.
pub fn themed_svg_text(svg: &str, paper: i32, ink: i32, monochrome: bool) -> String {
    let rgb = |argb: i32| {
        let v = argb as u32;
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    };
    reze_document::svg_theme::adapt(svg, rgb(paper), rgb(ink), monochrome).unwrap_or_else(|| svg.to_owned())
}

/// The SVG text [`themed_diagram`] draws.
pub fn themed_diagram_svg(source: &str, paper: i32, accent: i32) -> Option<String> {
    let rgb = |argb: i32| {
        let v = argb as u32;
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    };
    reze_document::mermaid::render_with(source, &reze_document::mermaid::Palette::themed(rgb(paper), rgb(accent)))
}

/// Part of an SVG drawn sharp, for a zoomed viewer: the whole picture scaled
/// to `full_width` pixels across, and the `width` x `height` pixels of it
/// whose top-left corner is at (`x`, `y`).
pub fn svg_region(svg: &str, full_width: f32, x: f32, y: f32, width: u32, height: u32) -> Option<Raster> {
    let tree = tree(svg, true)?;
    let natural = tree.size().width();
    if !(full_width > 0.0 && natural > 0.0) || width == 0 || height == 0 {
        return None;
    }
    // Never more than a large tablet screen of pixels.
    if u64::from(width) * u64::from(height) * 4 > 2 * MAX_BITMAP_BYTES as u64 {
        return None;
    }
    let scale = full_width / natural;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, -x, -y), &mut pixmap.as_mut());
    Some(Raster { width, height, baseline: 0.0, pixels: pixmap.take() })
}

/// Any SVG (a note's picture) at its natural size (`density` pixels per CSS
/// pixel), shrunk to fit `width` pixels: a small diagram is never blown up.
/// With `body` (the size of the text around it, in CSS pixels; 0 for none) a
/// drawing whose labels are larger is shrunk towards it, as in the PDF.
pub fn svg_fitted(svg: &str, width: f32, density: f32, body: f32) -> Option<Raster> {
    let tree = tree(svg, true)?;
    let shown = crate::picture_size::shown_scale(svg, f64::from(body)) as f32;
    let scale = (width / tree.size().width()).min(density.max(1.0) * shown);
    draw(&tree, scale)
}

/// Web pictures for the Android reader, on the shared rules of
/// `reze_portable::web_image`: Kotlin downloads (it owns the network and its
/// public-address checks), the core decides, saves, checks and prunes.
mod web {
    use reze_portable::{request_web_image, web_image_card_text, WebDownload, WebImage};
    use std::{collections::HashMap, path::PathBuf, sync::{LazyLock, Mutex}};

    /// Downloads handed to Kotlin, by normalized URL, until it reports back.
    static JOBS: LazyLock<Mutex<HashMap<String, WebDownload>>> = LazyLock::new(Default::default);

    /// `{"url", "state", "path"}` for an image target: state `none` (not a web
    /// picture), `cached` (with `path`), `start` (Kotlin downloads, then calls
    /// [`web_image_finish`]), `pending` (another viewer is downloading) or `failed`.
    pub fn web_image_json(dir: &str, target: &str, enabled: bool) -> String {
        let Some(url) = reze_portable::web_image_url(target) else {
            return serde_json::json!({ "url": "", "state": "none" }).to_string();
        };
        if dir.is_empty() {
            return serde_json::json!({ "url": url, "state": "failed" }).to_string();
        }
        let mut started = false;
        let result = request_web_image(PathBuf::from(dir), &url, enabled, |job| {
            started = true;
            JOBS.lock().unwrap().insert(url.clone(), job);
        });
        let (state, path) = match result {
            WebImage::Cached(path) => ("cached", path.to_string_lossy().into_owned()),
            WebImage::Placeholder { .. } if !enabled => ("off", String::new()),
            WebImage::Placeholder { .. } if started => ("start", String::new()),
            WebImage::Placeholder { failed: true } => ("failed", String::new()),
            WebImage::Placeholder { failed: false } => ("pending", String::new()),
        };
        serde_json::json!({ "url": url, "state": state, "path": path }).to_string()
    }

    /// Ends a download [`web_image_json`] started: `bytes` are saved when they
    /// are a picture, otherwise the URL counts as failed (retried after 60 s).
    /// The cached file's path, or an empty string.
    pub fn web_image_finish(dir: &str, url: &str, bytes: Option<Vec<u8>>) -> String {
        if let Some(job) = JOBS.lock().unwrap().remove(url) {
            job.run(move |_| bytes);
        }
        reze_portable::cached_web_image(std::path::Path::new(dir), url)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The placeholder card for a web picture `width` px wide in a note whose
    /// body is `em` px, laid out as on the desktop.
    pub fn web_image_card_json(url: &str, alt: &str, failed: bool, failed_text: &str, width: f64, em: f64) -> String {
        let card = web_image_card_text(url, alt, failed, failed_text);
        let l = card.layout(width, em);
        serde_json::json!({
            "height": l.height, "scale": l.scale, "titleSize": l.title_size, "detailSize": l.detail_size,
            "title": l.title, "detail": l.detail, "glyphTop": l.glyph_top,
            "titleMiddles": l.title_middles, "detailMiddle": l.detail_middle,
        })
        .to_string()
    }
}
pub use web::{web_image_card_json, web_image_finish, web_image_json};

#[cfg(test)]
fn rasterize(svg: &str, scale: f32, fonts: bool) -> Option<Raster> {
    draw(&tree(svg, fonts)?, scale)
}

fn tree(svg: &str, fonts: bool) -> Option<usvg::Tree> {
    if svg.len() > 2_000_000 {
        return None;
    }
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    if fonts {
        options.fontdb = font_database().clone();
    }
    usvg::Tree::from_str(svg, &options).ok()
}

fn draw(tree: &usvg::Tree, scale: f32) -> Option<Raster> {
    let size = tree.size();
    // Shrink rather than refuse a picture that would pass the budget.
    let fit = ((MAX_BITMAP_BYTES as f32 / (4.0 * size.width() * size.height())).sqrt() * 0.98).min(scale);
    let (width, height) = ((size.width() * fit).ceil() as u32, (size.height() * fit).ceil() as u32);
    let mut pixmap = tiny_skia::Pixmap::new(width.max(1), height.max(1))?;
    resvg::render(tree, tiny_skia::Transform::from_scale(fit, fit), &mut pixmap.as_mut());
    Some(Raster { width: pixmap.width(), height: pixmap.height(), baseline: 0.0, pixels: pixmap.take() })
}

/// The iOS app's list of system font files, set once before the first drawing:
/// only the system knows where they are.
pub static PHONE_FONTS: OnceLock<Vec<std::path::PathBuf>> = OnceLock::new();

fn font_database() -> &'static std::sync::Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<std::sync::Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        if cfg!(target_os = "android") {
            fonts.load_fonts_dir("/system/fonts");
            fonts.set_monospace_family("Droid Sans Mono");
            fonts.set_serif_family("Noto Serif");
        } else if cfg!(target_os = "ios") {
            // The app's own fonts, so a drawing reads as on Android; the
            // system's follow for the scripts these lack.
            for font in crate::typesetter::BUNDLED_FONT_DATA {
                fonts.load_font_source(usvg::fontdb::Source::Binary(std::sync::Arc::new(font)));
            }
            for path in PHONE_FONTS.get().into_iter().flatten() {
                let _ = fonts.load_font_file(path);
            }
            fonts.set_monospace_family("JetBrains Mono");
            fonts.set_serif_family("Noto Serif");
        } else {
            fonts.load_system_fonts();
        }
        fonts.set_sans_serif_family("Roboto");
        // Test machines may have no fonts at all: the tests bring their own.
        #[cfg(test)]
        fonts.load_font_data(include_bytes!("../fonts/NotoSans-Regular.ttf").to_vec());
        std::sync::Arc::new(fonts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_carry_callouts_and_table_headers() {
        let json = document_json("> [!note] Title\n> body\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(json.contains("\"tableHeader\":true"), "{json}");
        assert!(json.contains("\"callout\""), "{json}");
    }

    #[test]
    fn live_offsets_count_utf16_units() {
        // "😀" is two UTF-16 units and four bytes; "b" sits after its markers.
        let json: serde_json::Value = serde_json::from_str(&live_json("😀 **b** $x$")).unwrap();
        let bold = json["spans"].as_array().unwrap().iter().find(|s| s[2] == "bold").unwrap();
        assert_eq!(bold[0], 5);
        let formula = &json["elements"][0];
        assert_eq!((formula[0].as_u64(), formula[1].as_u64()), (Some(9), Some(12)));
    }

    #[test]
    fn live_properties_keep_the_yaml_source_range() {
        let source = "---\ntitle: Revision\ntags: [math]\n---\n\n# Body";
        let json: serde_json::Value = serde_json::from_str(&live_json(source)).unwrap();
        let properties = json["spans"].as_array().unwrap().iter().find(|span| span[2] == "properties").unwrap();
        let start = properties[0].as_u64().unwrap() as usize;
        let end = properties[1].as_u64().unwrap() as usize;
        assert_eq!(&source[start..end], "---\ntitle: Revision\ntags: [math]\n---");
    }

    #[test]
    fn step_decks_reach_android_read_and_live_with_shared_markdown() {
        let body = "# Deck\n\nIntro\n\n## First\n$z$ ![a](assets/a.gif)\n\n## Last\n```mermaid\ngraph TD\n```";
        let source = format!("😀\n\n\x60\x60\x60\x60reze-steps\n{body}\n\x60\x60\x60\x60\n");
        let live: serde_json::Value = serde_json::from_str(&live_json(&source)).unwrap();
        let deck = live["elements"].as_array().unwrap().iter().find(|item| item[2] == "steps").unwrap();
        assert_eq!(deck[0], 4);
        assert_eq!(deck[3], steps_json(body));
        assert_eq!(deck[3]["steps"][0]["body"], "$z$ ![a](assets/a.gif)");
        let legacy = r#"{"title":"Old","steps":[{"label":"A","image":"assets/a.png"},{"label":"B","description":"$x$"}]}"#;
        let edit: serde_json::Value = serde_json::from_str(&edit_json(&serde_json::json!({"op":"steps", "text":legacy}).to_string())).unwrap();
        assert_eq!(edit["steps"][0]["body"], "![A](<assets/a.png>)");
        assert_eq!(edit["steps"][1]["body"], "$x$");
        assert!(steps_json("missing step headings").is_null());
    }

    #[test]
    fn themed_diagrams_draw_light_lines_on_a_dark_page() {
        // A dark Material page (0xff1d1b20) with its primary (0xffd0bcff).
        let raster = themed_diagram("graph TD; A --> B", 0xff1d1b20_u32 as i32, 0xffd0bcff_u32 as i32, 400.0, 1.0, 0.0)
            .expect("drawn");
        let opaque: Vec<&[u8]> = raster.pixels.chunks(4).filter(|p| p[3] == 255).collect();
        assert!(!opaque.is_empty());
        let light = opaque.iter().filter(|p| p[0] > 180 && p[1] > 180 && p[2] > 180).count();
        let dark = opaque.iter().filter(|p| p[0] < 70 && p[1] < 70 && p[2] < 70).count();
        // Mostly the page and node fills, with light text and lines on them.
        assert!(light > 50, "{light} light of {}", opaque.len());
        assert!(dark > light, "{dark} dark, {light} light");
    }

    #[test]
    fn themed_svgs_keep_labels_readable_on_their_boxes() {
        // An orange box with a mid-grey label, as notes draw by hand: on a
        // dark page GTK gives the label a dark tone that reads on the orange.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80" viewBox="0 0 200 80"><rect width="200" height="80" fill="#ffffff"/><rect x="10" y="10" width="180" height="60" rx="8" fill="#ffb36b"/><text x="100" y="48" text-anchor="middle" font-size="24" fill="#555555">Server</text></svg>"##;
        let themed = reze_document::svg_theme::adapt(svg, [0x1d, 0x1b, 0x20], [0xe6, 0xe1, 0xe5], false).unwrap();
        let fill = themed.split("<text").nth(1).unwrap().split("fill:").nth(1).unwrap()[..7].to_owned();
        let channel = |i: usize| u8::from_str_radix(&fill[1 + 2 * i..3 + 2 * i], 16).unwrap();
        assert!(channel(0) < 0x50 && channel(1) < 0x50 && channel(2) < 0x50, "label {fill} on orange");
        let raster = themed_svg(svg, 0xff1d1b20_u32 as i32, 0xffe6e1e5_u32 as i32, false, 200.0, 1.0, 0.0).unwrap();
        // The white page behind the drawing turns into the dark page.
        assert!(raster.pixels[..4].iter().take(3).all(|&c| c < 0x40), "{:?}", &raster.pixels[..4]);
    }

    #[test]
    fn a_region_matches_the_same_part_of_the_whole_picture() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50"><rect width="50" height="50" fill="#ff0000"/><rect x="50" width="50" height="50" fill="#0000ff"/></svg>"##;
        // At 8x the picture is 800 px across; its right half starts at 400.
        let right = svg_region(svg, 800.0, 400.0, 0.0, 200, 100).unwrap();
        assert_eq!((right.width, right.height), (200, 100));
        assert!(right.pixels.chunks(4).all(|p| p[2] == 255 && p[0] == 0), "only the blue half");
        let edge = svg_region(svg, 800.0, 300.0, 0.0, 200, 100).unwrap();
        let px = |x: usize| &edge.pixels[x * 4..x * 4 + 4];
        assert_eq!(px(10)[0], 255);
        assert_eq!(px(190)[2], 255);
        assert!(svg_region(svg, 800.0, 0.0, 0.0, 100_000, 100_000).is_none());
    }

    #[test]
    fn formulas_draw_with_a_baseline_inside_the_picture() {
        let snippets = [MathSnippet { tex: r"\frac{a}{b}".into(), display: false }];
        let raster = formulas(&snippets, 3.0, "#112233").pop().flatten().expect("drawn");
        assert!(raster.width > 10 && raster.height > 10);
        assert!(raster.baseline > 0.0 && raster.baseline <= raster.height as f32);
        assert_eq!(raster.pixels.len(), (raster.width * raster.height * 4) as usize);
    }

    #[test]
    fn formulas_are_sized_by_the_engines_points_like_linux() {
        // The SVG is in pt; usvg would read it 4/3 larger. Linux sizes a formula
        // by the engine's width times the scale, and so must Android.
        let snippets = [MathSnippet { tex: "x".into(), display: false }];
        let image = crate::reader_plan::formula_images_partial(&snippets).unwrap().pop().flatten().unwrap();
        let raster = formulas(&snippets, 2.0, "#000000").pop().flatten().unwrap();
        assert!((raster.width as f64 - image.width * 2.0).abs() <= 1.5, "{} vs {}", raster.width, image.width * 2.0);
    }

    #[test]
    fn huge_scales_stay_inside_the_bitmap_budget() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2000" height="2000"><rect width="2000" height="2000"/></svg>"#;
        let raster = rasterize(svg, 50.0, false).unwrap();
        assert!(raster.pixels.len() <= MAX_BITMAP_BYTES);
    }

    #[test]
    fn edits_count_java_units() {
        // "😀" is two UTF-16 units: the toggle's offsets must count them so.
        let out: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"toggle","text":"😀 word","start":4,"end":4,"marker":"**"}"#)).unwrap();
        assert_eq!(out["start"], 3);
        assert_eq!(out["end"], 7);
        assert_eq!(out["text"], "**word**");
        assert_eq!(out["select"], serde_json::json!([6, 6]));
        let enter: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"enter","line":"- [x] done","caret":10}"#)).unwrap();
        assert_eq!(enter["insert"], "\n- [ ] ");
        let paste: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"paste","clip":"https://example.com/a","selection":"site","before":"","cards":true}"#)).unwrap();
        assert_eq!(paste, "[site](https://example.com/a)");
        let video: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"youtube","url":"https://youtu.be/dQw4w9WgXcQ?t=42","title":""}"#)).unwrap();
        assert_eq!(video["id"], "dQw4w9WgXcQ");
        assert_eq!(video["start"], 42);
        // Auto-pairing: the second `*` after "😀 *" makes `**|**`.
        let bold: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"typePair","typed":"*","before":"😀 *","after":""}"#)).unwrap();
        assert_eq!(bold, serde_json::json!({ "deleteBefore": 0, "deleteAfter": 0, "insert": "***", "caret": 1 }));
        let step: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"typePair","typed":"$","before":"$x","after":"$"}"#)).unwrap();
        assert_eq!(step["deleteAfter"], 1);
        let back: serde_json::Value = serde_json::from_str(&edit_json(r#"{"op":"backspacePair","before":"😀 $$","after":"$$"}"#)).unwrap();
        assert_eq!(back, serde_json::json!([1, 1]));
        assert_eq!(edit_json(r#"{"op":"typePair","typed":"*","before":"a","after":""}"#), "null");
    }

    #[test]
    fn blocks_carry_raw_html_alignment_details_and_sizes() {
        let note = "<p align=\"center\"><a href=\"https://x.org\"><img src=\"logo.png\" width=\"120\"></a></p>\n\n<details><summary>More</summary>\n\nBody x<sup>2</sup>\n\n</details>\n";
        let json: serde_json::Value = serde_json::from_str(&document_json(note)).unwrap();
        assert_eq!(json[0]["align"], "center");
        assert_eq!(json[0]["imageSizes"][0]["width"], 120);
        assert_eq!(json[0]["runs"][0]["link"], "https://x.org");
        assert_eq!(json[1]["details"]["open"], false);
        assert_eq!(json[1]["details"]["body"], 1);
        let sup = json[2]["runs"].as_array().unwrap().iter().find(|run| run["text"] == "2").unwrap();
        assert_eq!(sup["marks"], reze_document::SUP);
        // Plain Markdown is unchanged: none of the new fields appear.
        let plain = document_json("# Head\n\nText\n");
        assert!(!plain.contains("align") && !plain.contains("details") && !plain.contains("imageSizes"), "{plain}");
    }

    #[test]
    fn blocks_know_their_utf16_source_offset() {
        let json: serde_json::Value = serde_json::from_str(&document_json("😀 a\n\n# Head\n")).unwrap();
        assert_eq!(json[0]["source"], 0);
        assert_eq!(json[1]["source"], 8);
    }

    #[test]
    fn packing_keeps_failed_pictures_as_empty_slots() {
        let packed = Raster::pack(&[None, Some(Raster { width: 1, height: 1, baseline: 1.0, pixels: vec![9; 4] })]);
        assert_eq!(packed.len(), 12 + 12 + 4);
    }

    /// The Android bridge follows the shared web picture rules: links that are
    /// not public HTTPS pictures are no web pictures, one download per URL,
    /// saved only when it is a picture, a failure remembered.
    #[test]
    fn web_pictures_follow_the_shared_rules() {
        let state = |json: String| serde_json::from_str::<serde_json::Value>(&json).unwrap();
        let dir = std::env::temp_dir().join(format!("reze-android-web-{}", std::process::id()));
        let d = dir.to_str().unwrap();
        for target in ["assets/a.png", "data:image/png;base64,AA==", "https://localhost/a.png", "https://10.0.0.1/a.png", "https://u@example.org/a.png", "https://example.org:8443/a.png"] {
            assert_eq!(state(web_image_json(d, target, true))["state"], "none", "{target}");
        }
        let target = "http://Example.org/android-test.gif";
        let off = state(web_image_json(d, target, false));
        assert_eq!((off["state"].as_str(), off["url"].as_str()), (Some("off"), Some("https://example.org/android-test.gif")));
        assert_eq!(state(web_image_json(d, target, true))["state"], "start");
        assert_eq!(state(web_image_json(d, target, true))["state"], "pending");
        let url = "https://example.org/android-test.gif";
        let saved = web_image_finish(d, url, Some(b"GIF89a".to_vec()));
        assert!(saved.ends_with(".gif"));
        let cached = state(web_image_json(d, target, true));
        assert_eq!((cached["state"].as_str(), cached["path"].as_str()), (Some("cached"), Some(saved.as_str())));
        // Not a picture: failed, and not asked again for a minute.
        let page = "https://example.org/android-page.png";
        assert_eq!(state(web_image_json(d, page, true))["state"], "start");
        assert_eq!(web_image_finish(d, page, Some(b"<html>nope</html>".to_vec())), "");
        assert_eq!(state(web_image_json(d, page, true))["state"], "failed");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The card is the desktop's: the alt text at the body size, the reason
    /// and site a step smaller (never under 15 px), 132 or 180 × scale tall.
    #[test]
    fn web_picture_card_matches_desktop() {
        let card = |failed, alt: &str, em| serde_json::from_str::<serde_json::Value>(&web_image_card_json("https://example.org/a.png", alt, failed, "Image could not be loaded", 360.0, em)).unwrap();
        let loading = card(false, "A diagram", 18.0);
        assert_eq!(loading["title"][0], "A diagram");
        assert_eq!(loading["detail"][0], "example.org");
        assert_eq!(loading["titleSize"], 18.0);
        assert!((loading["detailSize"].as_f64().unwrap() - 15.3).abs() < 1e-9);
        assert!((loading["height"].as_f64().unwrap() - 180.0 * 18.0 / 17.0).abs() < 1e-9);
        let failed = card(true, "", 14.0);
        assert_eq!(failed["title"][0], "Image could not be loaded");
        assert_eq!(failed["detail"][0], "example.org");
        assert_eq!((failed["titleSize"].as_f64(), failed["detailSize"].as_f64(), failed["height"].as_f64()), (Some(17.0), Some(15.0), Some(132.0)));
        let reason = card(true, "Plot", 18.0);
        assert_eq!(reason["detail"][0], "Image could not be loaded · example.org");
        let long = card(false, &"word ".repeat(80), 18.0);
        assert_eq!(long["title"].as_array().unwrap().len(), 2);
        assert!(long["title"][1].as_str().unwrap().ends_with('…'));
        assert!(long["glyphTop"].as_f64().unwrap() >= 10.0);
    }
}

/// The shared lexer's spans over `code` as flat (start, end, kind) triples in
/// UTF-16 units, kind indexing `reze_document::syntax::KINDS`.
pub fn code_spans(language: &str, code: &str) -> Vec<i32> {
    use reze_document::syntax;
    if code.len() > 60_000 {
        return Vec::new();
    }
    // Character index -> UTF-16 offset.
    let mut units = Vec::with_capacity(code.len() + 1);
    let mut at = 0i32;
    for character in code.chars() {
        units.push(at);
        at += character.len_utf16() as i32;
    }
    units.push(at);
    let mut out = Vec::new();
    for (from, to, kind) in syntax::spans(language, code) {
        let Some(index) = syntax::KINDS.iter().position(|known| *known == kind) else { continue };
        let (Some(&start), Some(&end)) = (units.get(from), units.get(to)) else { continue };
        if end > start {
            out.extend([start, end, index as i32]);
        }
    }
    out
}

#[cfg(test)]
mod code_span_tests {
    #[test]
    fn rust_keywords_and_comments_in_utf16() {
        let spans = super::code_spans("rust", "// é\nfn main() {}");
        let kinds: Vec<i32> = spans.chunks(3).map(|t| t[2]).collect();
        assert!(kinds.contains(&6), "{spans:?}");
        assert!(spans.chunks(3).any(|t| t[0] == 5 && t[1] == 7 && t[2] == 0), "{spans:?}");
    }
}
