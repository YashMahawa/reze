//! Draw through the shared engine, then adapt explicit Mermaid styles
//! using the same node-local contrast rules as imported SVG diagrams.
pub use crate::visual_core::*;

pub fn svg(language: &str, source: &str, look: &Look) -> Option<String> {
    let svg = crate::visual_core::svg(language, source, look)?;
    if kind(language) == Some(Kind::Mermaid) {
        Some(themed(&svg, look))
    } else {
        Some(svg)
    }
}

#[test]
fn mermaid_custom_node_labels_are_checked_against_their_fills() {
    let look = Look::new([27, 18, 18], [255, 181, 175], true);
    let source = "flowchart LR\n A[Training] --> B[Evaluation]\n style A fill:#f49328,color:#343434\n style B fill:#00897b,color:#343434";
    let original = crate::visual_core::svg("mermaid", source, &look).unwrap();
    let (adapted, report) = crate::svg_theme::adapt_report(&original, look.paper, look.ink, false).unwrap();
    assert_eq!(svg("mermaid", source, &look).unwrap(), adapted);
    let labels: Vec<_> = report.iter().filter(|check| check.what == "text").collect();
    assert!(labels.len() >= 2, "{report:?}");
    for label in labels {
        assert!(label.contrast >= 4.5, "{label:?}");
    }
}
