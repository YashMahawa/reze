//! Draw through the shared engine, then adapt explicit Mermaid labels
//! using the same node-local contrast rules as imported SVG diagrams.
pub use crate::visual_core::*;

pub fn svg(language: &str, source: &str, look: &Look) -> Option<String> {
    let svg = crate::visual_core::svg(language, source, look)?;
    if kind(language) != Some(Kind::Mermaid) {
        return Some(svg);
    }
    Some(match look.mode {
        // As GTK: Mermaid is already drawn in the theme's colours. Only a
        // diagram that picks its own fills needs its labels checked.
        Mode::Auto if !colours_itself(source) => svg,
        Mode::Auto => crate::svg_theme::adapt(&svg, look.paper, look.ink, false)
            .and_then(|adapted| replace_labels(&svg, &adapted))
            .unwrap_or(svg),
        Mode::Monochrome => themed(&svg, look),
        _ => svg,
    })
}

/// Whether the diagram's source sets colours of its own.
fn colours_itself(source: &str) -> bool {
    source
        .split(['\n', ';'])
        .any(|line| ["style ", "classDef ", "%%{"].iter().any(|word| line.trim_start().starts_with(word)))
}

#[test]
fn a_plain_mermaid_diagram_keeps_the_themes_label_colour() {
    let look = Look::new([27, 18, 18], [255, 181, 175], true);
    let source = "flowchart LR\n A[Start] --> B[Finish]";
    assert_eq!(svg("mermaid", source, &look), crate::visual_core::svg("mermaid", source, &look));
    assert!(colours_itself("flowchart LR; style A fill:#fff"));
    assert!(!colours_itself("flowchart LR\n A[styled] --> B"));
}

/// Mermaid already styles its paths and markers for the current page.
/// Preserve those exactly, including arrowheads referenced from defs.
fn replace_labels(source: &str, adjusted: &str) -> Option<String> {
    fn labels(xml: &str) -> Option<Vec<std::ops::Range<usize>>> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        Some(
            doc.descendants()
                .filter(|node| node.has_tag_name("text"))
                .map(|node| node.range())
                .collect(),
        )
    }
    let before = labels(source)?;
    let after = labels(adjusted)?;
    if before.len() != after.len() {
        return None;
    }
    let mut output = String::with_capacity(adjusted.len());
    let mut cursor = 0;
    for (old, new) in before.into_iter().zip(after) {
        output.push_str(source.get(cursor..old.start)?);
        output.push_str(&adjusted[new]);
        cursor = old.end;
    }
    output.push_str(&source[cursor..]);
    Some(output)
}

#[test]
fn mermaid_custom_node_labels_are_checked_against_their_fills() {
    let look = Look::new([27, 18, 18], [255, 181, 175], true);
    let source = "flowchart LR\n A[Training] --> B[Evaluation]\n style A fill:#f49328,color:#343434\n style B fill:#00897b,color:#343434";
    let original = crate::visual_core::svg("mermaid", source, &look).unwrap();
    let (adapted, report) =
        crate::svg_theme::adapt_report(&original, look.paper, look.ink, false).unwrap();
    let result = svg("mermaid", source, &look).unwrap();
    assert_eq!(replace_labels(&result, &original).unwrap(), original);
    assert_eq!(result, replace_labels(&original, &adapted).unwrap());
    let labels: Vec<_> = report.iter().filter(|check| check.what == "text").collect();
    assert!(labels.len() >= 2, "{report:?}");
    for label in labels {
        assert!(label.contrast >= 4.5, "{label:?}");
    }
}

/// Choose physical dimensions separately from layout. Bound both dimensions
/// with one factor so large or extremely tall SVGs keep their aspect ratio.
pub fn raster_size(size: (f64, f64), scale: f64) -> (f64, f64) {
    let (w, h) = size;
    let budget = 3.0 * 1024.0 * 1024.0;
    let factor = scale.min(6000.0 / w.max(h)).min((budget / (w * h)).sqrt());
    ((w * factor).floor().max(1.0), (h * factor).floor().max(1.0))
}

#[test]
fn vector_detail_tracks_device_scale_with_a_fixed_pixel_budget() {
    assert_eq!(raster_size((420.0, 84.0), 2.0), (840.0, 168.0));
    for size in [(12000.0, 8000.0), (320.0, 24000.0), (10000.0, 10000.0)] {
        let (w, h) = raster_size(size, 3.0);
        assert!(w * h <= 3.0 * 1024.0 * 1024.0);
        assert!(w.max(h) <= 6000.0);
        assert!((w / h - size.0 / size.1).abs() < 0.002);
    }
}
