//! PDF export through the shared engine, in-process (the same Typst
//! renderer the other apps run as `smd-engine`).

use std::collections::HashMap;
use std::path::Path;

pub fn pdf(markdown: &str, folder: Option<&Path>, target: &Path) -> anyhow::Result<()> {
    let mut assets = HashMap::new();
    for source in smd_core::image_sources(markdown) {
        if let Some(path) = crate::layout::picture_path(&source, folder) {
            if let Ok(bytes) = std::fs::read(&path) {
                assets.insert(source, bytes);
            }
        }
    }
    let options = smd_core::PdfOptions::default();
    let bytes = smd_core::export(markdown, &options, &assets)?;
    let partial = target.with_extension("pdf.partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, target)?;
    Ok(())
}
