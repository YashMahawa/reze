//! Source folding lives in the shared document crate; the AppKit editor
//! only draws the gutter and hides the folded lines.
pub use smd_document::folding::*;
