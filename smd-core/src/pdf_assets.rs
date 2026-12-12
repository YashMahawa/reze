//! Bound Android's staging-directory import before allocating image/font bytes.
use anyhow::{bail, Context, Result};
use std::{collections::{HashMap, HashSet}, fs, io::Read, path::{Component, Path, PathBuf}};

/// The pictures `markdown` shows and the fonts staged in `directory`, read
/// from `directory`. A picture is found at its target's relative path there
/// (`assets/x.png` under `assets/`, as Reze names pictures; `?query` and
/// `#fragment` ignored, percent escapes tried decoded too) and keyed by the
/// target as written, which is how the typesetter looks it up. Fonts are the
/// font files directly in `directory`. A target that is absolute, climbs out
/// with `..`, or passes through a link is skipped (the export then names it).
pub fn load_referenced_assets(markdown: &str, directory: &Path) -> Result<HashMap<String, Vec<u8>>> {
    let referenced: HashSet<_> = crate::image_sources(markdown).into_iter().collect();
    let mut assets = HashMap::new();
    let mut total = 0usize;
    let read = |name: &str, path: &Path, font: bool, total: &mut usize| -> Result<Vec<u8>> {
        // Staging assets must be regular local files, never links to unrelated
        // storage. Inspect limits before allocating, then bound the actual read
        // too in case a file grows after its metadata was observed.
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() { bail!("PDF asset is not a regular file: {name}"); }
        let limit = if font { 20_000_000 } else { crate::portable::MAX_IMAGE };
        let size = meta.len();
        if size > limit as u64 { bail!("PDF asset exceeds its supported size: {name}"); }
        let remaining = crate::portable::MAX_FILE.saturating_sub(*total);
        if size > remaining as u64 { bail!("PDF assets exceed the 120 MB memory budget"); }
        let mut bytes = Vec::new();
        // The validated length is known: reserve once rather than repeatedly
        // growing/copying a large asset on memory-constrained Android devices.
        bytes.try_reserve_exact(size as usize)
            .with_context(|| format!("Not enough memory for PDF asset: {name}"))?;
        fs::File::open(path).with_context(|| format!("Cannot open PDF asset: {name}"))?
            .take(limit.min(remaining) as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit || bytes.len() > remaining { bail!("PDF asset grew beyond its memory budget: {name}"); }
        *total += bytes.len();
        Ok(bytes)
    };
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !crate::is_font_asset(&name) { continue; }
        let bytes = read(&name, &entry.path(), true, &mut total)?;
        assets.insert(name, bytes);
    }
    for source in referenced {
        if assets.contains_key(&source) || crate::is_font_asset(&source) { continue; }
        let Some(path) = staged_picture(directory, &source) else { continue };
        let bytes = read(&source, &path, false, &mut total)?;
        assets.insert(source, bytes);
    }
    Ok(assets)
}

/// Where the picture `source` is staged under `directory`: a relative path
/// of plain parts, none of them a link.
fn staged_picture(directory: &Path, source: &str) -> Option<PathBuf> {
    if source.starts_with("data:") || source.contains("://") || source.starts_with("//") {
        return None;
    }
    let plain = source.split(['?', '#']).next().unwrap_or(source);
    let decoded = smd_document::links::percent_decode(plain);
    for candidate in [Some(plain.to_owned()), decoded].into_iter().flatten() {
        let relative = Path::new(&candidate);
        if relative.as_os_str().is_empty() { continue; }
        let mut path = directory.to_path_buf();
        let mut safe = true;
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    path.push(part);
                    // No link anywhere along the way, the file itself included.
                    if fs::symlink_metadata(&path).map_or(true, |meta| meta.file_type().is_symlink()) {
                        safe = false;
                        break;
                    }
                }
                _ => { safe = false; break; }
            }
        }
        if safe && path != directory { return Some(path); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Android stages a note's pictures under their `assets/…` names: the
    /// export finds them there, for every way a note shows a picture.
    #[test]
    fn staged_pictures_are_found_by_their_assets_paths() {
        let dir = std::env::temp_dir().join(format!("smd-pdf-staged-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";
        for name in ["a", "b c", "wiki", "html", "json"] {
            fs::write(dir.join(format!("assets/{name}.svg")), svg).unwrap();
        }
        fs::write(dir.join("outside.svg"), svg).unwrap();
        let note = concat!(
            "![a](assets/a.svg) ![b](assets/b%20c.svg?x=1) ![[assets/wiki.svg]] <img src=\"assets/html.svg\">\n\n",
            "```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/json.svg\"},{\"label\":\"B\",\"description\":\"b\"}]}\n```\n\n",
            "![up](assets/../outside.svg) ![abs](/etc/hostname)\n",
        );
        let assets = load_referenced_assets(note, &dir).unwrap();
        let mut keys: Vec<_> = assets.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["assets/a.svg", "assets/b%20c.svg?x=1", "assets/html.svg", "assets/json.svg", "assets/wiki.svg"]);
        let shown = &note[..note.find("![up]").unwrap()];
        let pdf = crate::export(shown, &crate::PdfOptions::default(), &assets).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("outside.svg"), dir.join("assets/link.svg")).unwrap();
            assert!(load_referenced_assets("![l](assets/link.svg)", &dir).unwrap().is_empty());
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
