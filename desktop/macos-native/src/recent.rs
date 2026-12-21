//! Recent notes, kept like the GTK app's list: `native-gtk-recent.json` in
//! the settings folder, `[uri, pinned]` pairs, newest first, at most twelve.
//! Pinned notes stay put.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes to the list this run, so a panel showing it knows to read again.
static CHANGES: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

const LIMIT: usize = 12;
type Entry = (String, bool);

fn file() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("native-gtk-recent.json"))
}

fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

fn read(file: &Path) -> Vec<Entry> {
    std::fs::read(file).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

/// The remembered notes that still exist, newest first.
pub fn list() -> Vec<PathBuf> {
    let Some(file) = file() else { return Vec::new() };
    list_in(&file)
}

fn list_in(file: &Path) -> Vec<PathBuf> {
    read(file).iter().filter_map(|(uri, _)| path(uri)).filter(|path| path.is_file()).take(LIMIT).collect()
}

/// Remember `note` as the newest.
pub fn add(note: &Path) {
    let Some(file) = file() else { return };
    if let Err(error) = add_in(&file, note) {
        eprintln!("Could not save recent notes: {error}");
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

fn add_in(file: &Path, note: &Path) -> std::io::Result<()> {
    let note = note.canonicalize().unwrap_or_else(|_| note.to_path_buf());
    let key = uri(&note);
    let mut entries = read(file);
    let pinned = entries.iter().find(|(uri, _)| *uri == key).is_some_and(|(_, pinned)| *pinned);
    entries.retain(|(uri, _)| *uri != key);
    let at = if pinned { 0 } else { entries.iter().take_while(|(_, pinned)| *pinned).count() };
    entries.insert(at, (key, pinned));
    entries.truncate(LIMIT.max(entries.iter().filter(|(_, pinned)| *pinned).count()));
    store_in(file, &entries)
}

fn store_in(file: &Path, entries: &[Entry]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec(entries).unwrap_or_default())?;
    std::fs::rename(temporary, file)
}

/// Forget every note that is not pinned.
pub fn clear() {
    let Some(file) = file() else { return };
    let mut entries = read(&file);
    entries.retain(|(_, pinned)| *pinned);
    let _ = std::fs::write(&file, serde_json::to_vec(&entries).unwrap_or_default());
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

// ---- What GTK's `recent.rs` does beyond the above (the GPUI app's panel) ----

/// GTK's `is_scratch`: an editor's or a tool's temporary copy, or anything
/// in a temporary or cache folder, is not a note someone opened.
#[allow(dead_code)]
pub fn is_scratch(note: &Path) -> bool {
    let name = note.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let scratch_name = name.ends_with(".tmp")
        || name.contains(".tmp.")
        || name.contains(".tmp-")
        || name.starts_with(".goutputstream")
        || name.ends_with('~')
        || name.ends_with(".swp")
        || name.ends_with(".part");
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    let cache = if cfg!(target_os = "macos") {
        home.map(|home| home.join("Library/Caches"))
    } else if cfg!(windows) {
        None // %TEMP% is the temporary folder.
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".cache")))
    };
    scratch_name
        || [std::env::temp_dir(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp")]
            .into_iter()
            .chain(cache)
            .any(|folder| !folder.as_os_str().is_empty() && note.starts_with(folder))
}

/// GTK's `touched`: `notes` after opening `note` (moved to the front of
/// the unpinned notes; a pinned or already-front note stays) or toggling
/// its pin; `None` when nothing changes. Notes are compared by path, as
/// GTK escapes fewer characters in its URIs than `uri` does.
#[allow(dead_code)]
fn touched(mut notes: Vec<Entry>, note: &Path, pin: bool) -> Option<Vec<Entry>> {
    let position = notes.iter().position(|(uri, _)| path(uri).as_deref() == Some(note));
    let pinned = notes.iter().take_while(|(_, pinned)| *pinned).count();
    if !pin && (position.is_some_and(|i| i <= pinned) || pinned >= LIMIT) {
        return None;
    }
    let mut entry = position.map_or_else(|| (uri(note), false), |i| notes.remove(i));
    if pin {
        entry.1 = !entry.1;
    }
    let first_unpinned = notes.partition_point(|(_, pinned)| *pinned);
    notes.insert(first_unpinned, entry);
    notes.truncate(LIMIT);
    Some(notes)
}

#[allow(dead_code)]
fn change_in(file: &Path, change: impl FnOnce(Vec<Entry>) -> Option<Vec<Entry>>) {
    if let Some(notes) = change(read(file)) {
        if let Err(error) = store_in(file, &notes) {
            eprintln!("Could not save recent notes: {error}");
        }
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
}

/// The remembered notes and whether each is pinned, in the order shown.
/// Scratch files older builds remembered are dropped for good.
#[allow(dead_code)]
pub fn entries() -> Vec<(PathBuf, bool)> {
    let Some(file) = file() else { return Vec::new() };
    let all = read(&file);
    let kept: Vec<Entry> = all.iter().filter(|(uri, _)| !path(uri).is_some_and(|note| is_scratch(&note))).cloned().collect();
    if kept.len() != all.len() {
        let _ = store_in(&file, &kept);
    }
    kept.into_iter().filter_map(|(uri, pinned)| Some((path(&uri)?, pinned))).take(LIMIT).collect()
}

/// GTK's `remember`: `add`, but scratch files are left out and a pinned
/// note keeps its place.
#[allow(dead_code)]
pub fn remember(note: &Path) {
    let note = note.canonicalize().unwrap_or_else(|_| note.to_path_buf());
    if is_scratch(&note) {
        return;
    }
    if let Some(file) = file() {
        change_in(&file, |notes| touched(notes, &note, false));
    }
}

#[allow(dead_code)]
pub fn toggle_pin(note: &Path) {
    if let Some(file) = file() {
        change_in(&file, |notes| touched(notes, note, true));
    }
}

/// Forget one note.
#[allow(dead_code)]
pub fn forget(note: &Path) {
    if let Some(file) = file() {
        change_in(&file, |mut notes| {
            notes.retain(|(uri, _)| path(uri).as_deref() != Some(note));
            Some(notes)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_round_trip_spaces_and_unicode() {
        let note = Path::new("/Users/a/Sem 3/DSA quiz #3 — notes.smd");
        assert_eq!(path(&uri(note)).as_deref(), Some(note));
        assert!(uri(note).starts_with("file:///Users/a/Sem%203/"));
    }

    #[test]
    fn scratch_files_are_not_recent_notes() {
        let notes = Path::new("/home/a/Notes");
        assert!(is_scratch(&notes.join("Signals.md.tmp")));
        assert!(is_scratch(&notes.join(".goutputstream-ABC123")));
        assert!(is_scratch(&std::env::temp_dir().join("note.md")));
        assert!(!is_scratch(&notes.join("Signals.md")));
        assert!(!is_scratch(&notes.join("tmp notes.md")));
    }

    #[test]
    fn opening_and_pinning_follow_gtk() {
        let list = |names: &[(&str, bool)]| -> Vec<Entry> {
            names.iter().map(|(name, pinned)| (uri(Path::new(name)), *pinned)).collect()
        };
        let start = list(&[("/p", true), ("/a", false), ("/b", false)]);
        assert_eq!(touched(start.clone(), Path::new("/b"), false).unwrap(), list(&[("/p", true), ("/b", false), ("/a", false)]));
        assert_eq!(touched(start.clone(), Path::new("/a"), false), None);
        assert_eq!(touched(start.clone(), Path::new("/p"), false), None);
        assert_eq!(touched(start.clone(), Path::new("/b"), true).unwrap(), list(&[("/p", true), ("/b", true), ("/a", false)]));
        assert_eq!(touched(start, Path::new("/p"), true).unwrap(), list(&[("/p", false), ("/a", false), ("/b", false)]));
    }

    #[test]
    fn newest_first_without_duplicates_and_pins_stay() {
        let dir = std::env::temp_dir().join(format!("reze-mac-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("recent.json");
        let notes: Vec<_> = (0..3).map(|i| dir.join(format!("n{i}.md"))).collect();
        for note in &notes {
            std::fs::write(note, "x").unwrap();
        }
        let pinned = (uri(&notes[2].canonicalize().unwrap()), true);
        std::fs::write(&file, serde_json::to_vec(&vec![pinned]).unwrap()).unwrap();
        add_in(&file, &notes[0]).unwrap();
        add_in(&file, &notes[1]).unwrap();
        add_in(&file, &notes[0]).unwrap();
        let names: Vec<_> = list_in(&file).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["n2.md", "n0.md", "n1.md"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
