//! Draw through the shared engine, then adapt explicit Mermaid labels
//! using the same node-local contrast rules as imported SVG diagrams.
pub use crate::visual_core::*;

pub fn svg(language: &str, source: &str, look: &Look) -> Option<String> {
    let svg = crate::visual_core::svg(language, source, look)?;
    if kind(language) != Some(Kind::Mermaid) {
        return Some(svg);
    }
    Some(match look.mode {
        // As GTK, the theme's colours stay. Only a label that cannot be read
        // on the fill the diagram gave it is repainted.
        Mode::Auto => crate::svg_theme::readable_labels(&svg, look.paper, look.ink)
            .and_then(|adapted| replace_labels(&svg, &adapted))
            .unwrap_or(svg),
        Mode::Monochrome => themed(&svg, look),
        _ => svg,
    })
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
fn only_unreadable_mermaid_labels_are_repainted() {
    let look = Look::new([27, 18, 18], [255, 181, 175], true);
    // One readable custom fill, one unreadable, one node left to the theme.
    let source = "flowchart LR\n A[Training] --> B[Evaluation] --> C[Report]\n style A fill:#f49328,color:#343434\n style B fill:#00897b,color:#343434";
    let original = crate::visual_core::svg("mermaid", source, &look).unwrap();
    let result = svg("mermaid", source, &look).unwrap();
    let texts = |xml: &str| -> Vec<String> {
        let doc = roxmltree::Document::parse(xml).unwrap();
        doc.descendants().filter(|node| node.has_tag_name("text")).map(|node| xml[node.range()].to_owned()).collect()
    };
    let changed: Vec<String> = texts(&original).into_iter().zip(texts(&result)).filter(|(old, new)| old != new).map(|(old, _)| old).collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(changed[0].contains("Evaluation"), "{changed:?}");
    let plain = "flowchart LR\n A[Start] --> B[Finish]";
    assert_eq!(svg("mermaid", plain, &look), crate::visual_core::svg("mermaid", plain, &look));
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
