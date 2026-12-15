//! Opening and saving notes: Markdown, and Reze's portable `.reze` (and old `.smd`/`.fmd`)
//! (plain or gzip JSON with embedded assets), through the shared crate.

use std::path::Path;

use smd_portable::Note;

/// What a note was stored as, so saving keeps its format.
pub enum Container {
    Markdown { bom: bool },
    Portable { note: Note },
}

impl Container {
    /// A new portable note (gzip JSON, as Reze saves `.reze`), no pictures yet.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn portable() -> Self {
        let document = smd_portable::PortableDocument::new(String::new(), Default::default());
        Self::Portable { note: Note::Portable { document, compressed: true } }
    }
}

/// Save As `text` to `path`: the container to write it in and the text to
/// write, so the note keeps every picture. Saving as a portable note embeds
/// the pictures it links beside it (`from`, its folder now; none while
/// Untitled) and keeps the ones it already holds; a picture that cannot be
/// read stays linked. Saving a portable note as Markdown writes its
/// pictures to `assets/` beside `path` (as its links name them).
pub fn save_as(path: &Path, from: Option<&Path>, container: Option<&Container>, text: &str) -> anyhow::Result<(Container, String)> {
    let portable = matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("reze" | "smd" | "fmd"));
    let held = match container {
        Some(Container::Portable { note: Note::Portable { document, .. } }) => Some(document),
        _ => None,
    };
    if portable {
        let compressed = !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fmd"));
        let assets = held.map(|document| document.assets.clone()).unwrap_or_default();
        let packed = smd_core::portable::pack_into(text, assets, |source| {
            Ok(from.and_then(|folder| smd_core::portable::local_image(folder, source).ok()))
        })?;
        let text = packed.markdown.clone();
        return Ok((Container::Portable { note: Note::Portable { document: packed, compressed } }, text));
    }
    if let Some(document) = held {
        let folder = path.parent().unwrap_or(Path::new("."));
        smd_core::portable::write_assets(folder, &document.assets)?;
        return Ok((Container::Markdown { bom: false }, text.to_owned()));
    }
    let bom = matches!(container, Some(Container::Markdown { bom: true }));
    Ok((Container::Markdown { bom }, text.to_owned()))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn open(path: &Path) -> anyhow::Result<(String, Container)> {
    let raw = std::fs::read(path)?;
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("md").to_ascii_lowercase();
    Ok(match Note::decode(raw, &extension)? {
        Note::Markdown { text, utf8_bom } => (text, Container::Markdown { bom: utf8_bom }),
        note @ Note::Portable { .. } => {
            let Note::Portable { document, .. } = &note else { unreachable!() };
            (document.markdown.clone(), Container::Portable { note })
        }
    })
}

/// What a note's file held when Reze last read or wrote it, to notice
/// another app changing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disk {
    len: u64,
    modified: Option<std::time::SystemTime>,
    hash: u64,
}

impl Disk {
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let meta = std::fs::metadata(path).ok()?;
        Some(Self { len: meta.len(), modified: meta.modified().ok(), hash: hash(&bytes) })
    }

    /// The file's new state when its content differs from what Reze knows
    /// (a touch that keeps the bytes is not a change); `None` when the same
    /// or gone.
    pub fn changed(&self, path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() == self.len && meta.modified().ok() == self.modified {
            return None;
        }
        let now = Self::read(path)?;
        (now.hash != self.hash).then_some(now)
    }
}

fn hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Write the note atomically (a sibling temp file renamed over it).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn save(path: &Path, container: &mut Container, text: &str) -> anyhow::Result<()> {
    let bytes = match container {
        Container::Markdown { bom } => {
            let mut bytes = Vec::with_capacity(text.len() + 3);
            if *bom {
                bytes.extend_from_slice("\u{feff}".as_bytes());
            }
            bytes.extend_from_slice(text.as_bytes());
            bytes
        }
        Container::Portable { note } => {
            let Note::Portable { document, compressed } = note else { unreachable!() };
            document.markdown = text.to_owned();
            if *compressed {
                document.encode_compressed()?
            } else {
                document.encode()?.into_bytes()
            }
        }
    };
    let folder = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = folder.join(format!(".{name}.reze-save"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

#[cfg(test)]
mod save_as_tests {
    use super::*;

    const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";

    fn data() -> String {
        smd_portable::asset_data("assets/p.svg", SVG).unwrap()
    }

    #[test]
    fn a_markdown_note_saved_as_reze_takes_in_every_picture_it_links() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        for name in ["a", "wiki", "html", "json"] {
            std::fs::write(dir.path().join(format!("assets/{name}.svg")), SVG).unwrap();
        }
        let text = "![a](assets/a.svg) ![[assets/wiki.svg]] <img src=\"assets/html.svg\">\n\n```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/json.svg\"},{\"label\":\"B\",\"description\":\"b\"}]}\n```\n\n![gone](missing.svg)\n";
        let target = dir.path().join("out/copy.reze");
        let (container, saved) = save_as(&target, Some(dir.path()), Some(&Container::Markdown { bom: false }), text).unwrap();
        // Already named assets/…: the note reads the same.
        assert_eq!(saved, text);
        let Container::Portable { note: Note::Portable { document, compressed } } = container else { panic!("portable") };
        assert!(compressed);
        assert_eq!(document.assets.keys().collect::<Vec<_>>(), ["assets/a.svg", "assets/html.svg", "assets/json.svg", "assets/wiki.svg"]);
    }

    #[test]
    fn a_portable_note_saved_as_markdown_writes_its_pictures_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let document = smd_portable::PortableDocument::new("![p](assets/p.svg)".into(), [("assets/p.svg".to_owned(), data())].into());
        let container = Container::Portable { note: Note::Portable { document, compressed: true } };
        let target = dir.path().join("note.md");
        let (saved, text) = save_as(&target, None, Some(&container), "![p](assets/p.svg)").unwrap();
        assert!(matches!(saved, Container::Markdown { bom: false }));
        assert_eq!(text, "![p](assets/p.svg)");
        assert_eq!(std::fs::read(dir.path().join("assets/p.svg")).unwrap(), SVG);
        // A different picture already there stops the save.
        std::fs::write(dir.path().join("assets/p.svg"), b"<svg/>").unwrap();
        assert!(save_as(&target, None, Some(&container), "![p](assets/p.svg)").is_err());
        // Portable to portable keeps what it holds.
        let (kept, _) = save_as(&dir.path().join("again.fmd"), None, Some(&container), "![p](assets/p.svg)").unwrap();
        let Container::Portable { note: Note::Portable { document, compressed } } = kept else { panic!("portable") };
        assert!(!compressed);
        assert_eq!(document.assets.len(), 1);
    }
}

#[cfg(test)]
mod disk_tests {
    use super::Disk;

    #[test]
    fn another_apps_edit_is_noticed_and_a_touch_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        std::fs::write(&note, "one").unwrap();
        let known = Disk::read(&note).unwrap();
        assert_eq!(known.changed(&note), None);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&note, "one").unwrap();
        assert_eq!(known.changed(&note), None, "same bytes rewritten");
        std::fs::write(&note, "two!").unwrap();
        let now = known.changed(&note).expect("new bytes");
        assert_eq!(now.changed(&note), None);
    }
}
