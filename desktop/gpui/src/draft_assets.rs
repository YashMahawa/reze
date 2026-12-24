//! Pictures put into a note that has no file yet. They are kept as files in
//! the settings folder's `draft-assets/assets/`, and the note links them as
//! `assets/…`, as it will once it is saved: saving it puts them beside it
//! (or into it, for a `.reze` note). The folder is the same for every
//! Untitled note, so a restored one finds its pictures again.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// A picture embedded in the text is made a file from this many bytes on.
const EMBEDDED: usize = 8 * 1024;
/// How long a picture no unsaved note shows is kept.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The folder an Untitled note's links start from.
pub fn base() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("draft-assets"))
}

/// The names of the draft pictures `text` links, each once.
fn linked(text: &str) -> Vec<&str> {
    let mut names: Vec<&str> = text.match_indices("assets/").filter_map(|(at, found)| {
        let rest = &text[at + found.len()..];
        let end = rest.bytes().position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))).unwrap_or(rest.len());
        let name = &rest[..end];
        crate::paste::is_picture(Path::new(name)).then_some(name)
    }).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Put the draft pictures `text` links into `assets/` in `folder`, where the
/// note is being saved. Gives the text to save: a name another picture has
/// there already is changed. The drafts' own files stay, for Undo and for
/// other Untitled notes.
pub fn settle(base: &Path, folder: &Path, text: &str) -> std::io::Result<String> {
    let mut text = text.to_owned();
    for name in linked(&text.clone()) {
        let Ok(bytes) = std::fs::read(base.join("assets").join(name)) else { continue };
        let assets = folder.join("assets");
        std::fs::create_dir_all(&assets)?;
        let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "png"));
        let mut own = name.to_owned();
        let mut count = 2;
        loop {
            match std::fs::read(assets.join(&own)) {
                Ok(there) if there == bytes => break,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::write(assets.join(&own), &bytes)?;
                    break;
                }
                _ => {
                    own = format!("{stem}-{count}.{extension}");
                    count += 1;
                }
            }
        }
        if own != name {
            text = text.replace(&format!("assets/{name}"), &format!("assets/{own}"));
        }
    }
    Ok(text)
}

/// `text` with its large embedded pictures (`![…](data:image/…)` and
/// `src="data:image/…"`) kept as files by `store`, which gives each one's
/// link. One it can't keep stays as it is.
pub fn unembed(text: &str, mut store: impl FnMut(&[u8], &str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut kept = 0;
    let mut at = 0;
    while let Some(found) = text[at..].find("data:image/") {
        let start = at + found;
        let end = text[start..].bytes().position(|b| b.is_ascii_whitespace() || matches!(b, b')' | b'"' | b'\'' | b'<' | b'>')).map_or(text.len(), |len| start + len);
        at = end;
        let before = &text[..start];
        if end - start < EMBEDDED || !["](", "](<", "src=\"", "src='"].iter().any(|open| before.ends_with(open)) {
            continue;
        }
        let Ok((mime, bytes)) = reze_portable::image_bytes(&text[start..end]) else { continue };
        let extension = match mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/avif" => "avif",
            "image/svg+xml" => "svg",
            _ => continue,
        };
        let Some(link) = store(&bytes, extension) else { continue };
        out.push_str(&text[kept..start]);
        out.push_str(&link);
        kept = end;
    }
    if kept == 0 {
        return None;
    }
    out.push_str(&text[kept..]);
    Some(out)
}

/// Remove the pictures no unsaved note (`drafts`) links that are older than
/// `KEEP`.
pub fn tidy(base: &Path, drafts: &[String]) {
    let wanted: std::collections::HashSet<&str> = drafts.iter().flat_map(|text| linked(text)).collect();
    for entry in std::fs::read_dir(base.join("assets")).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let old = entry.metadata().and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > KEEP);
        if old && !name.to_str().is_some_and(|name| wanted.contains(name)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"16\"/>";

    #[test]
    fn a_drafts_pictures_go_beside_the_saved_note() {
        let (drafts, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir(drafts.path().join("assets")).unwrap();
        std::fs::create_dir(notes.path().join("assets")).unwrap();
        for name in ["pasted-1.svg", "pasted-2.svg", "other.svg"] {
            std::fs::write(drafts.path().join("assets").join(name), SVG).unwrap();
        }
        // Another picture has the second one's name.
        std::fs::write(notes.path().join("assets/pasted-2.svg"), "<svg/>").unwrap();
        let text = "![a](assets/pasted-1.svg) ![b](assets/pasted-2.svg) ![c](assets/missing.png)\n";
        let saved = settle(drafts.path(), notes.path(), text).unwrap();
        assert_eq!(saved, "![a](assets/pasted-1.svg) ![b](assets/pasted-2-2.svg) ![c](assets/missing.png)\n");
        for name in ["pasted-1.svg", "pasted-2-2.svg"] {
            assert_eq!(std::fs::read_to_string(notes.path().join("assets").join(name)).unwrap(), SVG);
        }
        assert_eq!(std::fs::read_to_string(notes.path().join("assets/pasted-2.svg")).unwrap(), "<svg/>");
        assert!(!notes.path().join("assets/other.svg").exists());
        // Saving again there copies nothing twice.
        assert_eq!(settle(drafts.path(), notes.path(), text).unwrap(), saved);
        // Into a .reze note they are packed.
        let (container, packed) = crate::note::save_as(&notes.path().join("n.reze"), Some(drafts.path()), None, "![a](assets/pasted-1.svg)").unwrap();
        let crate::note::Container::Portable { note: reze_portable::Note::Portable { document, .. } } = &container else { panic!() };
        assert_eq!(document.assets.len(), 1, "{packed}");
    }

    #[test]
    fn large_embedded_pictures_become_files() {
        let large = reze_portable::asset_data("assets/a.svg", SVG.replace("/>", &format!("><desc>{}</desc></svg>", "x".repeat(1_000_000))).as_bytes()).unwrap();
        let small = reze_portable::asset_data("assets/a.svg", SVG.as_bytes()).unwrap();
        let text = format!("A ![one]({large}) b <img src=\"{large}\"> ![small]({small}) `{large}`");
        let mut stored = Vec::new();
        let started = std::time::Instant::now();
        let out = unembed(&text, |bytes, extension| {
            stored.push(bytes.len());
            Some(format!("assets/{}.{extension}", stored.len()))
        }).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(out, format!("A ![one](assets/1.svg) b <img src=\"assets/2.svg\"> ![small]({small}) `{large}`"));
        assert!(stored.iter().all(|len| *len > 1_000_000));
        assert_eq!(unembed(&text, |_, _| None), None);
        assert_eq!(unembed("words", |_, _| None), None);
    }

    #[test]
    fn only_old_pictures_nobody_links_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        for (name, days) in [("old.png", 60), ("shown.png", 60), ("new.png", 1)] {
            let file = std::fs::File::create(assets.join(name)).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
        }
        tidy(dir.path(), &["![x](assets/shown.png)".to_owned()]);
        let mut left: Vec<_> = std::fs::read_dir(&assets).unwrap().flatten().map(|entry| entry.file_name()).collect();
        left.sort();
        assert_eq!(left, ["new.png", "shown.png"]);
    }
}
