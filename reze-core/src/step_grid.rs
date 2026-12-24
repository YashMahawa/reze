use anyhow::{bail, Result};
use serde::Deserialize;
use std::collections::HashMap;
use crate::{string, text};

#[derive(Deserialize)]
struct Deck { title: String, steps: Vec<Step> }
#[derive(Deserialize)]
struct Step { label: String, image: Option<String>, description: Option<String>, markdown: Option<String>, diagram: Option<serde_json::Value>, chart: Option<serde_json::Value> }

pub fn render(source: &str, assets: &HashMap<String, Vec<u8>>, footnote_number: &std::cell::Cell<usize>) -> Result<String> {
    if source.len() > 480_000 { bail!("Step cards exceed the export size limit"); }
    if !source.trim_start().starts_with('{') {
        return render_markdown(source, assets, footnote_number);
    }
    let deck: Deck = serde_json::from_str(source)?;
    if deck.title.trim().is_empty() || deck.title.len() > 480 || !(2..=40).contains(&deck.steps.len()) { bail!("Invalid step cards title or number of steps"); }
    // Steps sit side by side at their pictures' own size (`#reze-steps` picks
    // how many fit). One with more than a picture and a caption gets the width.
    let mut infos = Vec::new();
    let mut side_by_side = true;
    let mut cells = String::new();
    for step in &deck.steps {
        if step.label.trim().is_empty() || step.label.len() > 400 || step.description.as_ref().is_some_and(|s| s.len() > 6000) { bail!("Invalid step card label or description"); }
        if step.image.is_none() && step.description.is_none() && step.markdown.is_none() && step.diagram.is_none() && step.chart.is_none() { bail!("Step card has no image or description"); }
        let mut caption = [&step.description, &step.markdown].into_iter().flatten().map(|text| text.chars().count()).sum::<usize>();
        let rich = step.markdown.as_ref().is_some_and(|markdown| crate::captioned_picture(markdown, assets).is_none_or(|pictures| !pictures.is_empty()));
        let beside = rich && step.image.is_some();
        cells.push_str(&format!("[#block(below: 4pt)[#strong[{}]]\n", text(&step.label)));
        if beside { cells.push_str("#grid(columns: (1fr, 1fr), gutter: 10pt, ["); }
        if let Some(image) = &step.image {
            crate::validate_asset_path(image).map_err(|_| anyhow::anyhow!("Invalid PDF asset path: {}", crate::shown_target(image)))?;
            let Some(bytes) = assets.get(image).filter(|_| !crate::is_font_asset(image)) else { bail!("Image unavailable for PDF step: {}", crate::shown_target(image)) };
            infos.push(crate::picture_size::typst_info(bytes));
            cells.push_str(&format!("#reze-image({}, max-height: 90mm)\n", string(image)));
        }
        let mut drawings = Vec::new();
        if let Some(chart) = &step.chart {
            // A static snapshot, sliders at their starting values.
            drawings.push(crate::diagram::validate_svg(&crate::chart::render_svg(&chart.to_string())?)?);
        }
        if let Some(diagram) = &step.diagram {
            let kind = if diagram.get("values").is_some() { "reze-tree" } else { "reze-diagram" };
            drawings.push(crate::diagram::render_vector_block(kind, &diagram.to_string())?);
        }
        for svg in drawings {
            infos.push(crate::picture_size::typst_info(svg.as_bytes()));
            cells.push_str(&format!("{}\n", crate::svg_picture(&svg)));
        }
        if let Some(markdown) = &step.markdown {
            if markdown.len() > 100_000 { bail!("Step Markdown exceeds the export size limit"); }
            if beside { cells.push_str("], ["); }
            cells.push_str(&crate::render_fragment(markdown, assets, footnote_number)?);
            if beside { cells.push_str("])"); }
        }
        // Descriptions are Markdown too ($maths$, **emphasis**), as on screen.
        if let Some(description) = &step.description { cells.push_str(&format!("\n{}\n", crate::render_fragment(description, assets, footnote_number)?)); }
        cells.push_str("],\n");
        if rich { caption = usize::MAX; }
        side_by_side &= caption <= LONGEST_CAPTION;
    }
    let mut out = format!("\n#block(above: 1em, below: 10pt, sticky: true)[#strong[{}]]\n", text(&deck.title));
    out.push_str(&grid(&infos, &cells, side_by_side));
    Ok(out)
}

/// A caption longer than this reads better across the page than in a column.
const LONGEST_CAPTION: usize = 600;

fn grid(infos: &[String], cells: &str, side_by_side: bool) -> String {
    let infos: String = infos.iter().map(|info| format!("{info}, ")).collect();
    format!("#reze-steps(({infos}), most: {}, {cells})\n\n", if side_by_side { 3 } else { 1 })
}

/// A Markdown deck, each step labelled with its number, so nothing that
/// slides on screen is lost on paper. Steps that are a picture and a caption
/// share rows; a deck with longer steps runs down the page.
fn render_markdown(source: &str, assets: &HashMap<String, Vec<u8>>, footnote_number: &std::cell::Cell<usize>) -> Result<String> {
    let Some(deck) = reze_document::parse_steps(source) else { bail!("Invalid step cards: start each step with a \"## Label\" line") };
    let count = deck.steps.len();
    let mut out = String::from("\n");
    if !deck.title.is_empty() {
        out.push_str(&format!("#block(above: 1em, below: 10pt, sticky: true)[#strong[{}]]\n", text(&deck.title)));
    }
    if !deck.intro.is_empty() {
        out.push_str(&format!("#block(below: 9pt, sticky: {})[{}]\n", deck.intro.len() < 400, crate::render_fragment(&deck.intro, assets, footnote_number)?));
    }
    if let Some(step) = deck.steps.iter().find(|step| step.body.len() > 100_000) {
        bail!("Step Markdown exceeds the export size limit: {}", crate::shown_target(&step.label));
    }
    let pictures: Option<Vec<_>> = deck.steps.iter().map(|step| crate::captioned_picture(&step.body, assets)).collect();
    let infos: Vec<String> = pictures.into_iter().flatten().flatten().collect();
    let mut cells = String::new();
    for (index, step) in deck.steps.iter().enumerate() {
        let label = text(&format!("Step {} of {count} · {}", index + 1, deck.label(index)));
        let body = crate::render_fragment(&step.body, assets, footnote_number)?;
        if infos.is_empty() {
            out.push_str(&format!(
                "#reze-keep[#block(width: 100%, inset: (left: 10pt, y: 2pt), stroke: (left: 1.5pt + luma(190)))[#block(below: 5pt, sticky: true)[#text(size: .92em)[#strong[{label}]]]\n{body}\n]]\n"
            ));
        } else {
            cells.push_str(&format!("[#block(below: 4pt)[#strong[{label}]]\n{body}],\n"));
        }
    }
    if !infos.is_empty() { out.push_str(&grid(&infos, &cells, true)); }
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, image_sources, source, PdfOptions};
    /// A note whose step decks nest `depth` levels deep, each fence one
    /// backtick longer than the deck inside it.
    fn nested_decks(depth: usize) -> String {
        let mut inner = String::from("## Leaf\n\nDone ![leaf](leaf.svg)\n");
        for level in 0..depth {
            let fence = "`".repeat(level + 3);
            inner = format!("## Step {level}\n\nText\n\n{fence}reze-steps\n{inner}{fence}\n");
        }
        let fence = "`".repeat(depth + 3);
        format!("Intro\n\n{fence}reze-steps\n{inner}{fence}\n")
    }

    fn small_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new().stack_size(512 * 1024).spawn(run).unwrap().join().expect("must not overflow the stack")
    }

    fn fixture(count: usize) -> (String, HashMap<String, Vec<u8>>) {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="210"><rect x="4" y="4" width="312" height="142" rx="8" fill="#e8f0ff"/><path d="M25 115L125 45L290 100" stroke="#2463b3" stroke-width="4" fill="none"/></svg>"##.to_vec();
        let steps: Vec<_> = (1..=count).map(|i| serde_json::json!({"label":format!("FRAME-{i:02}"),"image":"frame.svg","description":format!("CAPTION-{i:02}")})).collect();
        (format!("# Before\n\n```reze-steps\n{}\n```\n\nEND-SEQUENCE",serde_json::json!({"title":"All stages", "steps":steps})), HashMap::from([("frame.svg".into(),svg)]))
    }
    #[test]
    fn discovers_hidden_frames_and_preserves_code_examples() {
        let (md, _) = fixture(7);
        assert_eq!(image_sources(&md), vec!["frame.svg";7]);
        assert!(image_sources(&format!("````text\n{md}\n````")).is_empty());
    }
    #[test]
    fn every_step_is_one_cell_with_no_interactive_chrome() {
        for n in [2,3,4,5,7,40] {
            let (md, assets) = fixture(n);
            let out = source(&md,&PdfOptions::default(),&assets).unwrap();
            assert_eq!(out.matches("#reze-steps((").count(), 1);
            assert_eq!(out.matches("#reze-image(\"frame.svg\", max-height: 90mm)").count(),n);
            assert!(!out.contains("raw(\"{\\\""));
        }
    }
    #[test]
    fn forty_frames_paginate_without_losing_labels_or_captions() {
        let (md, assets) = fixture(40);
        let bytes = export(&md,&PdfOptions::default(),&assets).unwrap();
        let path = std::env::temp_dir().join(format!("reze-step-grid-{}.pdf",std::process::id()));
        std::fs::write(&path,bytes).unwrap();
        if let Ok(output) = std::process::Command::new("pdftotext").args([path.to_str().unwrap(),"-"]).output() {
            assert!(output.status.success());
            let text=String::from_utf8_lossy(&output.stdout);
            for i in 1..=40 { assert!(text.contains(&format!("FRAME-{i:02}"))); assert!(text.contains(&format!("CAPTION-{i:02}"))); }
            assert!(text.contains("END-SEQUENCE"));
        }
        let _ = std::fs::remove_file(path);
    }
    /// Where each picture of `md` lands: its page and box, in points.
    fn placed(md: &str, assets: &HashMap<String, Vec<u8>>) -> Vec<(usize, f64, f64, f64, f64)> {
        crate::typesetter::picture_boxes(source(md, &PdfOptions::default(), assets).unwrap(), &PdfOptions::default(), assets).unwrap()
    }
    fn labelled(width: u32, height: u32, label: u32) -> Vec<u8> {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="{width}" height="{height}" fill="gray"/><text x="9" y="99" font-size="{label}">KEY</text></svg>"#).into_bytes()
    }
    /// A tree drawn 1000 px wide with 40 px keys prints its keys near the
    /// text's size, two steps to a row, and no row leaves its page.
    #[test]
    fn large_step_drawings_print_compactly() {
        let (md, _) = fixture(5);
        let boxes = placed(&md, &HashMap::from([("frame.svg".into(), labelled(1000, 550, 40))]));
        assert_eq!(boxes.len(), 5);
        for (page, x, y, w, h) in &boxes {
            assert_eq!(*page, 0);
            assert!((200.0..260.0).contains(w) && (h / w - 0.55).abs() < 0.01, "{boxes:?}");
            assert!(*x >= 39.0 && x + w <= 556.0 && y + h <= 802.0, "{boxes:?}");
        }
        assert!((boxes[0].2 - boxes[1].2).abs() < 0.1 && boxes[1].1 > boxes[0].1 + 200.0, "{boxes:?}");
    }
    /// Pictures fit the page both ways and never print above their own size.
    #[test]
    fn pictures_fit_the_page_and_are_never_enlarged() {
        let plain = |w: u32, h: u32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}"/></svg>"#).into_bytes();
        let assets = HashMap::from([
            ("small.svg".to_owned(), plain(80, 40)), ("wide.svg".to_owned(), plain(9000, 900)),
            ("tall.svg".to_owned(), plain(900, 9000)), ("flow.svg".to_owned(), labelled(300, 3000, 16)),
        ]);
        let boxes = placed("![a](small.svg)\n\n![b](wide.svg)\n\n![c](tall.svg)\n\n![d](flow.svg)\n\n![e](tall.svg){width=100%}\n", &assets);
        assert_eq!(boxes.len(), 5, "{boxes:?}");
        assert!((boxes[0].3 - 60.0).abs() < 0.1, "{boxes:?}");
        assert!((boxes[1].3 - 515.9).abs() < 0.5, "{boxes:?}");
        for (_, x, y, w, h) in &boxes { assert!(x + w <= 556.0 && y + h <= 803.0 && *h <= 0.95 * 762.6, "{boxes:?}"); }
        assert!(boxes[3].4 > boxes[2].4, "a labelled flowchart may use the whole page: {boxes:?}");
    }
    #[test]
    fn markdown_steps_with_a_picture_and_caption_share_rows() {
        let deck = "```reze-steps\n## One\n![p](frame.svg)\n\nFirst.\n\n## Two\n![p](frame.svg)\n\nSecond $x$.\n```\n";
        let boxes = placed(deck, &HashMap::from([("frame.svg".into(), labelled(1000, 550, 40))]));
        assert!(boxes.len() == 2 && (boxes[0].2 - boxes[1].2).abs() < 0.1, "{boxes:?}");
    }
    #[test]
    fn matplotlib_figures_with_a_doctype_export() {
        let (md,mut assets)=fixture(5);
        assets.insert("frame.svg".into(),br##"<?xml version="1.0"?><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 260"><path d="M1 1L700 240" stroke="black"/></svg>"##.to_vec());
        assert_eq!(placed(&md, &assets).len(), 5);
    }
    #[test]
    fn rich_steps_typeset_math_and_markdown_beside_the_image() {
        let (_, assets)=fixture(2);
        let md=format!("```reze-step-grid\n{}\n```",serde_json::json!({"title":"Calculation","steps":[{"label":"Mean","image":"frame.svg","markdown":"**Mean**\n\n$x=3$\n\n- One\n- Two"},{"label":"Result","markdown":"The result is **three**."}]}));
        let generated=source(&md,&PdfOptions::default(),&assets).unwrap();
        assert!(generated.contains("#strong["));
        assert!(generated.contains("#grid(columns: (1fr, 1fr)"));
        assert!(export(&md,&PdfOptions::default(),&assets).unwrap().starts_with(b"%PDF-"));
    }
    #[test]
    fn markdown_decks_stack_every_labelled_step() {
        let (_, assets) = fixture(2);
        let md = "Before\n\n````reze-steps\n# Sorting\n\nIntro text.\n\n## Pick pivot\n\n![p](frame.svg)\n\nPivot $p = 3$.\n\n## Partition\n\n```python\nx = 1\n```\n\n## Done\n\n- sorted\n````\n\nEND";
        let generated = source(md, &PdfOptions::default(), &assets).unwrap();
        for label in ["Step 1 of 3 · Pick pivot", "Step 2 of 3 · Partition", "Step 3 of 3 · Done"] {
            assert!(generated.contains(label), "{label}");
        }
        assert!(generated.contains("Sorting"));
        assert!(generated.contains("Intro text."));
        assert_eq!(image_sources(md), vec!["frame.svg"]);
        let bytes = export(md, &PdfOptions::default(), &assets).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }
    #[test]
    fn missing_frames_or_unprepared_diagrams_fail_visibly() {
        let (md, _) = fixture(3);
        assert!(source(&md,&PdfOptions::default(),&HashMap::new()).unwrap_err().to_string().contains("Image unavailable"));
        assert!(render(r#"{"title":"X","steps":[{"label":"A","diagram":{}},{"label":"B","description":"Text"}]}"#,&HashMap::new(), &std::cell::Cell::new(0)).is_err());
        assert!(render(r#"{"title":"X","steps":[{"label":"A","chart":{}},{"label":"B","description":"Text"}]}"#,&HashMap::new(), &std::cell::Cell::new(0)).is_err());
        let charted = render(r#"{"title":"X","steps":[{"label":"A","chart":{"series":[{"expression":"x^2"}]}},{"label":"B","description":"Text"}]}"#,&HashMap::new(), &std::cell::Cell::new(0)).unwrap();
        assert!(charted.contains("format: \"svg\""));
    }

    #[test]
    fn deeply_nested_decks_fail_cleanly_instead_of_overflowing() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec();
        let assets = HashMap::from([("leaf.svg".to_string(), svg)]);
        let shallow = nested_decks(3);
        let ok_assets = assets.clone();
        small_stack(move || assert!(source(&shallow, &PdfOptions::default(), &ok_assets).is_ok()));
        for depth in [crate::MAX_STEP_NESTING_DEPTH + 1, 200] {
            let md = nested_decks(depth);
            let assets = assets.clone();
            let err = small_stack(move || source(&md, &PdfOptions::default(), &assets).unwrap_err().to_string());
            assert!(err.contains("Step cards nest deeper"), "{err}");
        }
        // A failed export leaves the depth counter balanced for the next one.
        let again = nested_decks(3);
        small_stack(move || {
            let _ = source(&nested_decks(40), &PdfOptions::default(), &assets);
            assert!(source(&again, &PdfOptions::default(), &assets).is_ok());
        });
    }

    #[test]
    fn image_discovery_stops_at_the_nesting_limit() {
        let shallow = nested_decks(2);
        assert_eq!(small_stack(move || image_sources(&shallow)), vec!["leaf.svg"]);
        let deep = nested_decks(300);
        assert!(small_stack(move || image_sources(&deep)).is_empty());
        let deep = nested_decks(300);
        assert!(small_stack(move || reze_document::step_images(&deep)).is_empty());
    }
}
