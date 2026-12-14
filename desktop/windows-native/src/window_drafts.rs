//! A second window's unsaved drafts: one file per window process beside the
//! session (the session itself keeps only the first window's), so a crash in
//! any window loses nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Where window `pid` keeps its drafts.
pub fn path(session: &Path, pid: u32) -> PathBuf {
    session.with_file_name(format!("drafts-{pid}.json"))
}

/// Writes (or, with nothing unsaved, removes) a second window's drafts.
pub fn write(session: &Path, pid: u32, drafts: &BTreeMap<String, String>) -> anyhow::Result<()> {
    let file = path(session, pid);
    if drafts.is_empty() {
        match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => return Ok(()),
        }
    }
    crate::storage::write_atomic(&file, &serde_json::to_vec(drafts)?, None, true)
}

/// Gathers the drafts of second windows whose process has ended (a crash:
/// a clean close removes its file) into `into`, keeping a draft already
/// there for the same note. Returns the files read, to remove once the
/// drafts are safe in the session.
pub fn take_orphans(session: &Path, alive: impl Fn(u32) -> bool, into: &mut BTreeMap<String, String>) -> Vec<PathBuf> {
    let Some(folder) = session.parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut taken = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix("drafts-")?.strip_suffix(".json")?.parse::<u32>().ok())
        else {
            continue;
        };
        if alive(pid) {
            continue;
        }
        let path = entry.path();
        let Ok(drafts) = std::fs::read(&path)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| Ok(serde_json::from_slice::<BTreeMap<String, String>>(&bytes)?))
        else {
            continue;
        };
        for (key, text) in drafts {
            let key = match key.strip_prefix("untitled:") {
                Some(number) => format!("untitled:{pid}-{number}"),
                None => key,
            };
            into.entry(key).or_insert(text);
        }
        taken.push(path);
    }
    taken
}

/// A second window's tabs, so the windows open at the end come back (as
/// GTK's session keeps every window).
#[derive(Default, serde::Serialize, serde::Deserialize, PartialEq, Debug)]
pub struct WindowTabs {
    pub paths: Vec<PathBuf>,
    pub active: Option<PathBuf>,
}

/// Where window `pid` keeps its tabs.
pub fn tabs_path(session: &Path, pid: u32) -> PathBuf {
    session.with_file_name(format!("window-{pid}.json"))
}

/// Writes (or, with no tabs, removes) a second window's tabs.
pub fn write_tabs(session: &Path, pid: u32, tabs: &WindowTabs) -> anyhow::Result<()> {
    let file = tabs_path(session, pid);
    if tabs.paths.is_empty() {
        return remove(&file);
    }
    crate::storage::write_atomic(&file, &serde_json::to_vec(tabs)?, None, true)
}

pub fn remove(file: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// The tab files of second windows that have ended, oldest window first:
/// each becomes a window again at startup.
pub fn ended_windows(session: &Path, alive: impl Fn(u32) -> bool) -> Vec<PathBuf> {
    let Some(folder) = session.parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.strip_prefix("window-")?.strip_suffix(".json")?.parse::<u32>().ok()?;
            (!alive(pid)).then(|| (pid, entry.path()))
        })
        .collect();
    found.sort_by_key(|(_, path)| std::fs::metadata(path).and_then(|meta| meta.modified()).ok());
    found.into_iter().map(|(_, path)| path).collect()
}

/// A window's tabs from its file (None if unreadable).
pub fn read_tabs(file: &Path) -> Option<WindowTabs> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ended_windows_tabs_come_back_and_a_live_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session.json");
        let tabs = WindowTabs { paths: vec![PathBuf::from("a.md"), PathBuf::from("b.md")], active: Some(PathBuf::from("b.md")) };
        write_tabs(&session, 7, &tabs).unwrap();
        write_tabs(&session, 8, &tabs).unwrap();
        let ended = ended_windows(&session, |pid| pid == 8);
        assert_eq!(ended, vec![tabs_path(&session, 7)]);
        assert_eq!(read_tabs(&ended[0]), Some(tabs));
        write_tabs(&session, 7, &WindowTabs::default()).unwrap();
        assert!(ended_windows(&session, |_| false).len() == 1);
    }

    #[test]
    fn a_crashed_windows_drafts_come_back_and_a_live_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session.json");
        let mut first = BTreeMap::new();
        first.insert("C:\\notes\\a.md".to_string(), "window draft".to_string());
        first.insert("untitled:1".to_string(), "loose".to_string());
        write(&session, 41, &first).unwrap();
        write(&session, 42, &first).unwrap();
        let mut drafts = BTreeMap::new();
        drafts.insert("C:\\notes\\a.md".to_string(), "main draft".to_string());
        drafts.insert("untitled:1".to_string(), "main loose".to_string());
        let taken = take_orphans(&session, |pid| pid == 42, &mut drafts);
        assert_eq!(taken, vec![path(&session, 41)]);
        assert_eq!(drafts["C:\\notes\\a.md"], "main draft");
        assert_eq!(drafts["untitled:1"], "main loose");
        assert_eq!(drafts["untitled:41-1"], "loose");
        // Nothing left unsaved: the file goes.
        write(&session, 42, &BTreeMap::new()).unwrap();
        assert!(!path(&session, 42).exists());
    }
}
