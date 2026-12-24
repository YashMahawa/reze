//! GTK's "Continue from the last reading position" (`session.rs`:
//! `record_position`, `restore_position`): where each note was last read,
//! kept as text (a short run of plain words and which occurrence of it
//! that is) rather than a scroll offset, so the place survives edits above
//! it, formulas and pictures landing, a different window width and a change
//! of mode.
//!
//! The list is GTK's own file, `native-gtk-positions.json` beside the
//! settings: `[[file URI, snippet, occurrence], …]`, the last 200 notes. The
//! GTK app and this one read each other's places.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use reze_document::reading_place::ReadingPlace;

const FILE: &str = "native-gtk-positions.json";
/// GTK's `POSITION_LIMIT`.
const LIMIT: usize = 200;
/// A list larger than this is not a positions file.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

type Entry = (String, String, u32);

thread_local! {
    static ENTRIES: RefCell<Option<Vec<Entry>>> = const { RefCell::new(None) };
}

/// Settings › Writing › Continue from the last reading position (GTK's
/// `[Session] RestorePosition`, on by default).
pub fn restores() -> bool {
    crate::settings::flag(KEY, true)
}

/// The JSON key, mapped to GTK's `[Session] RestorePosition` in `gtk_ini`.
/// The AppKit app keeps the same switch under this name on macOS.
pub const KEY: &str = "restore_position";

fn file() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join(FILE))
}

fn with_entries<T>(work: impl FnOnce(&mut Vec<Entry>) -> T) -> T {
    ENTRIES.with(|slot| {
        let mut slot = slot.borrow_mut();
        let entries = slot.get_or_insert_with(|| {
            file()
                .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_BYTES))
                .and_then(|path| std::fs::read(path).ok())
                .map(|bytes| parse(&bytes))
                .unwrap_or_default()
        });
        work(entries)
    })
}

fn parse(bytes: &[u8]) -> Vec<Entry> {
    serde_json::from_slice::<Vec<Entry>>(bytes).unwrap_or_default()
}

/// A local path as GLib writes it (`g_filename_to_uri`), so GTK's entries
/// are found by the same key: `file://` and the absolute path, each byte
/// outside GLib's safe set percent-escaped.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    // Windows: `C:\notes\a.md` → `/C:/notes/a.md`.
    let text = if cfg!(windows) { format!("/{}", text.replace('\\', "/")) } else { text.into_owned() };
    let mut uri = String::from("file://");
    for byte in text.bytes() {
        let safe = byte.is_ascii_alphanumeric() || b"!$&'()*+,-./:=@_~".contains(&byte);
        if safe {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// `entries` with `uri`'s place replaced (or removed when `place` is
/// `None`: the very top needs no anchor), oldest first, at most `LIMIT`.
fn updated(mut entries: Vec<Entry>, uri: &str, place: Option<(String, u32)>) -> Vec<Entry> {
    entries.retain(|(known, _, _)| known != uri);
    if let Some((snippet, ordinal)) = place {
        entries.push((uri.to_owned(), snippet, ordinal));
    }
    let excess = entries.len().saturating_sub(LIMIT);
    entries.drain(..excess);
    entries
}

/// Remember that `path` is read at byte `top` of `text` (0: the top).
pub fn record(path: &Path, text: &str, top: usize) {
    if !restores() {
        return;
    }
    let uri = file_uri(path);
    let place = (top > 0).then(|| ReadingPlace::record(text, top)).flatten().map(|place| (place.snippet, place.ordinal));
    let changed = with_entries(|entries| {
        let next = updated(entries.clone(), &uri, place);
        let changed = next != *entries;
        *entries = next;
        changed
    });
    if changed {
        write();
    }
}

fn write() {
    let Some(path) = file() else { return };
    let text = with_entries(|entries| serde_json::to_vec(entries).unwrap_or_default());
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let partial = path.with_extension("json.partial");
    if std::fs::write(&partial, text).is_ok() {
        let _ = std::fs::rename(&partial, &path);
    }
}

/// Where `path` was last read, as a byte offset into `text` now.
pub fn find(path: &Path, text: &str) -> Option<usize> {
    if !restores() {
        return None;
    }
    let uri = file_uri(path);
    let (snippet, ordinal) = with_entries(|entries| entries.iter().find(|(known, _, _)| *known == uri).map(|(_, snippet, ordinal)| (snippet.clone(), *ordinal)))?;
    locate(text, snippet, ordinal)
}

/// The `ordinal`th `snippet` in `text`, else the first, else the longest
/// run of its words still there (`ReadingPlace::find`).
fn locate(text: &str, snippet: String, ordinal: u32) -> Option<usize> {
    if snippet.is_empty() {
        return None;
    }
    let total = text.match_indices(snippet.as_str()).take(512).count() as u32;
    ReadingPlace { snippet, ordinal, total, fraction: 0.0, at: 0 }.find(text).filter(|at| *at > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_match_glib() {
        if cfg!(windows) {
            return;
        }
        assert_eq!(file_uri(Path::new("/home/a/My notes/Café #1.md")), "file:///home/a/My%20notes/Caf%C3%A9%20%231.md");
        assert_eq!(file_uri(Path::new("/x/a+b=c@d,(e).md")), "file:///x/a+b=c@d,(e).md");
        assert_eq!(file_uri(Path::new("/x/50%;?.md")), "file:///x/50%25%3B%3F.md");
    }

    #[test]
    fn the_list_keeps_one_place_per_note_and_the_newest_two_hundred() {
        let mut entries = Vec::new();
        for n in 0..205 {
            entries = updated(entries, &format!("file:///{n}"), Some(("words here now".into(), 0)));
        }
        assert_eq!(entries.len(), LIMIT);
        assert_eq!(entries[0].0, "file:///5");
        let entries = updated(entries, "file:///5", Some(("other words".into(), 2)));
        assert_eq!(entries.len(), LIMIT);
        assert_eq!(entries.last().unwrap(), &("file:///5".to_owned(), "other words".to_owned(), 2));
        // Back at the top: forgotten, as GTK.
        let entries = updated(entries, "file:///5", None);
        assert!(entries.iter().all(|(uri, _, _)| uri != "file:///5"));
    }

    #[test]
    fn reads_gtk_entries_and_finds_the_same_occurrence() {
        let gtk = br#"[["file:///n.md","Same sentence repeated here",1]]"#;
        let entries = parse(gtk);
        assert_eq!(entries[0].2, 1);
        let text = "# T\n\nSame sentence repeated here.\n\nSame sentence repeated here.\n";
        let second = text.rfind("Same").unwrap();
        assert_eq!(locate(text, entries[0].1.clone(), entries[0].2), Some(second));
        // Fewer occurrences now: the first is used.
        let first = text.find("Same").unwrap();
        assert_eq!(locate(text, entries[0].1.clone(), 5), Some(first));
        assert_eq!(locate(text, String::new(), 0), None);
        assert!(parse(b"not json").is_empty());
    }

    #[test]
    fn a_recorded_place_is_found_after_text_is_added_above() {
        let text = "# Notes\n\nIntro.\n\nThe Fourier series writes a periodic signal as sines.\n";
        let at = text.find("The Fourier").unwrap();
        let place = ReadingPlace::record(text, at).unwrap();
        let edited = format!("A paragraph written above everything.\n\n{text}");
        let found = locate(&edited, place.snippet, place.ordinal).unwrap();
        assert!(edited[found..].starts_with("The Fourier"));
    }
}
