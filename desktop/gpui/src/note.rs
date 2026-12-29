//! Opening and saving notes: Markdown, and Reze's portable `.reze` (and old `.smd`/`.fmd`)
//! (plain or gzip JSON with embedded assets), through the shared crate.

use std::path::Path;

use reze_portable::Note;

/// What a note was stored as, so saving keeps its format.
pub enum Container {
    Markdown { bom: bool },
    Portable { note: Note },
}

impl Container {
    /// A new portable note (gzip JSON, as Reze saves `.reze`), no pictures yet.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn portable() -> Self {
        let document = reze_portable::PortableDocument::new(String::new(), Default::default());
        Self::Portable { note: Note::Portable { document, compressed: true } }
    }
}

/// Only copied when a picture is added while a save still holds the note.
impl Clone for Container {
    fn clone(&self) -> Self {
        match self {
            Self::Markdown { bom } => Self::Markdown { bom: *bom },
            Self::Portable { note } => {
                let Note::Portable { document, compressed } = note else { unreachable!() };
                let mut copy = reze_portable::PortableDocument::new(document.markdown.clone(), document.assets.clone());
                copy.format = document.format.clone();
                copy.version = document.version;
                Self::Portable { note: Note::Portable { document: copy, compressed: *compressed } }
            }
        }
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
        let packed = reze_core::portable::pack_into(text, assets, |source| {
            Ok(from.and_then(|folder| reze_core::portable::local_image(folder, source).ok()))
        })?;
        let text = packed.markdown.clone();
        return Ok((Container::Portable { note: Note::Portable { document: packed, compressed } }, text));
    }
    if let Some(document) = held {
        let folder = path.parent().unwrap_or(Path::new("."));
        reze_core::portable::write_assets(folder, &document.assets)?;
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
    /// The file as it is now. Its size and time are taken before and after
    /// the read: when another program wrote in between, the time is left
    /// unknown, so the next `changed` reads the file again instead of
    /// trusting a size and time that may not belong to the bytes hashed.
    pub fn read(path: &Path) -> Option<Self> {
        let before = std::fs::metadata(path).ok()?;
        let bytes = std::fs::read(path).ok()?;
        let after = std::fs::metadata(path).ok()?;
        Some(Self::settle((before.len(), before.modified().ok()), (after.len(), after.modified().ok()), hash(&bytes)))
    }

    fn settle(before: (u64, Option<std::time::SystemTime>), after: (u64, Option<std::time::SystemTime>), hash: u64) -> Self {
        let modified = if before == after { after.1 } else { None };
        Self { len: after.0, modified, hash }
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
pub fn save(path: &Path, container: &Container, text: &str) -> anyhow::Result<()> {
    let bytes = encode(container, text)?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = folder.join(format!(".{name}.reze-save"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

/// Save the note as the GTK app does (GIO's `replace_contents` with a
/// backup): through [`write_atomic`], keeping the last version as `name~`.
#[allow(dead_code)]
pub fn save_atomic(path: &Path, container: &Container, text: &str) -> anyhow::Result<()> {
    let bytes = encode(container, text)?;
    write_atomic(path, &bytes, true)?;
    Ok(())
}

/// [`save_atomic`] without the backup: for a note the person did not edit
/// themselves (a link in it followed a rename), whose backup stays theirs.
pub fn save_unasked(path: &Path, container: &Container, text: &str) -> anyhow::Result<()> {
    write_atomic(path, &encode(container, text)?, false)?;
    Ok(())
}

/// The bytes a note's file holds: its text in the format it was stored as.
fn encode(container: &Container, text: &str) -> anyhow::Result<Vec<u8>> {
    Ok(match container {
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
            // A copy with these words: the note's own is shared with the
            // view, and this runs off the UI thread.
            let document = reze_portable::PortableDocument {
                format: document.format.clone(),
                version: document.version,
                markdown: text.to_owned(),
                assets: document.assets.clone(),
            };
            if *compressed {
                document.encode_compressed()?
            } else {
                document.encode()?.into_bytes()
            }
        }
    })
}

/// Replace the file at `path` with `bytes` so that it holds either the old
/// or the new bytes, whatever happens: a uniquely named temp file in the
/// same folder, written and fsynced, then renamed over it (and the folder
/// fsynced). The old file's permissions carry over. With `backup`, the old
/// version stays beside it as `name~` (GIO's backup name). Through a
/// symlink the file it points at is replaced, so the link stays a link.
#[allow(dead_code)]
pub fn write_atomic(path: &Path, bytes: &[u8], backup: bool) -> std::io::Result<()> {
    use std::io::Write;
    let target = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path)?,
        _ => path.to_path_buf(),
    };
    let original = std::fs::metadata(&target).ok();
    let folder = target.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (temporary, mut file) = temporary_file(folder, &name)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| match &original {
            Some(meta) => file.set_permissions(meta.permissions()),
            None => Ok(()),
        })
        .and_then(|()| file.sync_all());
    drop(file);
    let replaced = written
        .and_then(|()| match &original {
            Some(meta) if backup && meta.is_file() => keep_backup(&target),
            _ => Ok(()),
        })
        .and_then(|()| std::fs::rename(&temporary, &target));
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    sync_folder(folder);
    Ok(())
}

/// `name~` beside `path`, where [`write_atomic`] keeps the last version.
#[allow(dead_code)]
pub fn backup_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push("~");
    path.with_file_name(name)
}

/// The current file kept as its backup: a hard link where the file system
/// allows one, else a copy (as GIO does).
fn keep_backup(path: &Path) -> std::io::Result<()> {
    let backup = backup_path(path);
    match std::fs::remove_file(&backup) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if std::fs::hard_link(path, &backup).is_err() {
        std::fs::copy(path, &backup)?;
    }
    Ok(())
}

/// A new, empty, uniquely named hidden file in `folder` for `name`'s next
/// version, so two saves never share one.
fn temporary_file(folder: &Path, name: &str) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".{name}.reze-save-{}-{number}", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

/// Make a rename in `folder` last through a power cut (Unix; Windows
/// cannot open a folder as a file).
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = std::fs::File::open(folder) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

#[cfg(test)]
mod save_as_tests {
    use super::*;

    const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";

    fn data() -> String {
        reze_portable::asset_data("assets/p.svg", SVG).unwrap()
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
        let document = reze_portable::PortableDocument::new("![p](assets/p.svg)".into(), [("assets/p.svg".to_owned(), data())].into());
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

    #[test]
    fn a_write_during_the_read_is_checked_again() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        std::fs::write(&note, "theirs").unwrap();
        let meta = std::fs::metadata(&note).unwrap();
        let now = (meta.len(), meta.modified().ok());
        let steady = Disk::settle(now, now, super::hash(b"theirs"));
        assert_eq!(steady.modified, now.1);
        assert_eq!(steady.changed(&note), None);
        // Size and time moved while reading: the bytes hashed ("mine")
        // may predate them, so the next check must read and compare.
        let raced = Disk::settle((2, None), now, super::hash(b"mine"));
        assert_eq!(raced.modified, None);
        assert!(raced.changed(&note).is_some(), "the other program's bytes are noticed");
        let same = Disk::settle((2, None), now, super::hash(b"theirs"));
        assert_eq!(same.changed(&note), None, "same bytes after all: no change");
    }
}

#[cfg(test)]
mod atomic_tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_save_replaces_the_file_and_keeps_the_last_version_as_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        write_atomic(&note, b"one", true).unwrap();
        assert_eq!(std::fs::read(&note).unwrap(), b"one");
        assert_eq!(names(dir.path()), ["a.md"], "a new file has nothing to back up, and no temp file stays");
        write_atomic(&note, b"two", true).unwrap();
        assert_eq!(std::fs::read(&note).unwrap(), b"two");
        assert_eq!(std::fs::read(backup_path(&note)).unwrap(), b"one");
        write_atomic(&note, b"three", true).unwrap();
        assert_eq!(std::fs::read(&note).unwrap(), b"three");
        assert_eq!(std::fs::read(dir.path().join("a.md~")).unwrap(), b"two", "the backup is the version just replaced");
        assert_eq!(names(dir.path()), ["a.md", "a.md~"]);
        // Without a backup, none is made.
        let other = dir.path().join("b.json");
        write_atomic(&other, b"1", false).unwrap();
        write_atomic(&other, b"2", false).unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"2");
        assert!(!backup_path(&other).exists());
    }

    #[test]
    fn a_failed_save_leaves_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the note should be: the rename cannot replace it.
        let note = dir.path().join("taken.md");
        std::fs::create_dir(&note).unwrap();
        assert!(write_atomic(&note, b"words", true).is_err());
        assert!(note.is_dir());
        assert_eq!(names(dir.path()), ["taken.md"]);
    }

    #[test]
    fn save_atomic_writes_the_container_format() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("bom.md");
        let mut container = Container::Markdown { bom: true };
        save_atomic(&note, &mut container, "# Hi").unwrap();
        assert_eq!(std::fs::read(&note).unwrap(), "\u{feff}# Hi".as_bytes());
        let (text, _) = open(&note).unwrap();
        assert_eq!(text, "# Hi");
        let portable = dir.path().join("p.reze");
        let mut container = Container::portable();
        save_atomic(&portable, &mut container, "words").unwrap();
        assert_eq!(open(&portable).unwrap().0, "words");
    }

    #[cfg(unix)]
    #[test]
    fn permissions_and_symlinks_survive_a_save() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.md");
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.path().join("link.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new", true).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(std::fs::read(dir.path().join("real.md~")).unwrap(), b"old");
    }
}
