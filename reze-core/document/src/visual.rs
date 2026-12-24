//! Study visuals for lightweight readers. Compile the same renderers as the
//! PDF engine without pulling Typst into the GTK application.
#[path = "../../src/chart.rs"]
mod chart;
#[path = "../../src/diagram.rs"]
mod diagram;

pub fn is_visual(language: &str) -> bool {
    matches!(language, "reze-chart" | "reze-tree" | "reze-diagram")
}

/// Accept canonical, lowercase fence names. A failed render leaves the
/// original code available to the reader/editor.
pub fn svg(language: &str, source: &str) -> Option<String> {
    if source.len() > 1_000_000 {
        return None;
    }
    match language {
        "reze-chart" => chart::render_svg(source).and_then(|svg| diagram::validate_svg(&svg)).ok(),
        "reze-tree" | "reze-diagram" => diagram::render_vector_block(language, source).ok(),
        _ => None,
    }
}
