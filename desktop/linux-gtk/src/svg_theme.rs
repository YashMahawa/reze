//! Per-element SVG theming now lives in `smd_document::svg_theme`, shared
//! with the Android reader so both recolour diagrams the same way.
pub(super) use smd_document::svg_theme::{adapt, contrast};
