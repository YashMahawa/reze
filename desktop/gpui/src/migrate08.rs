//! What 0.8 kept in its own format becomes this build's, once, before
//! anything reads it: open tabs with their unsaved words, and on Windows the
//! settings too. 0.8's files are left as they were (or copied aside before
//! they are replaced), and every unsaved draft is also written to the
//! recovered-copies folder, so nothing is lost whatever "On startup" says.
//!
//! * Linux (GTK): `native-gtk-session.json`, tabs as file URIs.
//! * Windows (Win32): `session.json`, one flat object with everything in it.
//! * macOS (AppKit) already uses this build's files.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::session::{Tab, Window};

const LIMIT: u64 = 64 * 1024 * 1024;
/// The GTK session already imported (its modification time).
const MARKER: &str = "imported-0.8";

pub fn run() {
    let Some(config) = crate::theme::config_dir() else { return };
    let recovered = crate::theme::data_dir().map(|data| data.join("recovered"));
    let outcome = if cfg!(target_os = "linux") {
        gtk(&config, recovered.as_deref())
    } else if cfg!(windows) {
        win32(&config, recovered.as_deref())
    } else {
        Ok(())
    };
    if let Err(error) = outcome {
        eprintln!("reze: could not bring over the 0.8 session: {error}");
    }
}

fn read_json(path: &Path) -> Option<Value> {
    std::fs::metadata(path).ok().filter(|meta| meta.len() <= LIMIT)?;
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn modified(path: &Path) -> Option<u128> {
    let time = std::fs::metadata(path).ok()?.modified().ok()?;
    time.duration_since(std::time::UNIX_EPOCH).ok().map(|since| since.as_nanos())
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(folder)?;
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(partial, path)
}

/// Each unsaved draft as a file of its own, never over an existing one.
fn keep_drafts(windows: &[Window], recovered: Option<&Path>) -> std::io::Result<()> {
    let Some(folder) = recovered else { return Ok(()) };
    let drafts = windows.iter().flat_map(|window| &window.tabs).filter_map(|tab| Some((tab.path.as_deref(), tab.draft.as_deref()?)));
    for (number, (path, draft)) in drafts.filter(|(_, draft)| !draft.trim().is_empty()).enumerate() {
        std::fs::create_dir_all(folder)?;
        let name = path.and_then(Path::file_stem).map_or_else(|| "Untitled".into(), |stem| stem.to_string_lossy().into_owned());
        let file = folder.join(format!("{name} (0.8 draft {}) {}.md", number + 1, crate::theme::local_stamp()));
        if !file.exists() {
            std::fs::write(file, draft)?;
        }
    }
    Ok(())
}

fn file_path(uri: &str) -> Option<PathBuf> {
    let bytes = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| bytes.get(at + 1..at + 3)).flatten();
        match hex.and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

fn gtk_windows(value: &Value) -> Vec<Window> {
    value["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|window| {
            let saved = window["active"].as_u64().unwrap_or(0) as usize;
            let mut active = 0;
            let mut tabs = Vec::new();
            for (index, tab) in window["tabs"].as_array().into_iter().flatten().enumerate() {
                let untitled = tab["untitled"].as_bool().unwrap_or(false);
                let draft = tab["draft"].as_str().map(str::to_owned);
                let path = if untitled { None } else { tab["uri"].as_str().and_then(file_path) };
                if path.is_none() && draft.as_deref().is_none_or(str::is_empty) {
                    continue;
                }
                active += usize::from(index < saved);
                tabs.push(Tab { path, draft });
            }
            (!tabs.is_empty()).then(|| Window { active: active.min(tabs.len() - 1), tabs })
        })
        .collect()
}

fn gtk(config: &Path, recovered: Option<&Path>) -> std::io::Result<()> {
    let (old, ours, marker) = (config.join("native-gtk-session.json"), config.join("session.json"), config.join(MARKER));
    let Some(changed) = modified(&old) else { return Ok(()) };
    // Imported already, or an earlier preview of this build ran since.
    let done = std::fs::read_to_string(&marker).is_ok_and(|text| text.trim() == changed.to_string());
    if done || modified(&ours).is_some_and(|ours| ours > changed) {
        return Ok(());
    }
    let Some(value) = read_json(&old) else { return Ok(()) };
    let mut windows = gtk_windows(&value);
    keep_drafts(&windows, recovered)?;
    if let Some(mine) = read_json(&ours) {
        write(&config.join("session.before-0.9.json"), mine.to_string().as_bytes())?;
        // A preview's own unsaved words come too.
        let unsaved: Vec<Tab> = mine["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|window| window["tabs"].as_array().into_iter().flatten())
            .filter_map(|tab| Some(Tab { path: tab["path"].as_str().map(PathBuf::from), draft: Some(tab["draft"].as_str()?.to_owned()) }))
            .collect();
        if !unsaved.is_empty() {
            windows.push(Window { tabs: unsaved, active: 0 });
        }
    }
    if let Some(text) = crate::session::encode(&windows) {
        write(&ours, text.as_bytes())?;
    }
    write(&marker, changed.to_string().as_bytes())
}

/// The Win32 app's session: the first window's tabs and drafts, and drafts
/// files a crash left for other windows.
fn win32_window(value: &Value, extra: &[Map<String, Value>]) -> Vec<Window> {
    let mut drafts: Vec<(String, String)> = Vec::new();
    let first = value["drafts"].as_object().into_iter();
    for map in first.chain(extra) {
        for (key, text) in map {
            if let Some(text) = text.as_str() {
                drafts.push((key.clone(), text.to_owned()));
            }
        }
    }
    let restore = value["preferences"]["restore_tabs"].as_bool().unwrap_or(true);
    let paths = value["paths"].as_array().into_iter().flatten().filter(|_| restore).filter_map(Value::as_str);
    let mut tabs: Vec<Tab> = paths.map(|path| Tab { path: Some(PathBuf::from(path)), draft: None }).collect();
    for (key, text) in drafts {
        let path = (!key.starts_with("untitled:")).then(|| PathBuf::from(&key));
        match tabs.iter_mut().find(|tab| path.is_some() && tab.path == path && tab.draft.is_none()) {
            Some(tab) => tab.draft = Some(text),
            None => tabs.push(Tab { path, draft: Some(text) }),
        }
    }
    let showing = value["active"].as_str().map(PathBuf::from);
    let active = tabs.iter().position(|tab| tab.path == showing).unwrap_or(0);
    if tabs.is_empty() { Vec::new() } else { vec![Window { tabs, active }] }
}

/// The Win32 app's settings under this build's names.
fn win32_settings(value: &Value) -> Vec<(&'static str, Value)> {
    let preferences = &value["preferences"];
    let mut out = Vec::new();
    for (old, new) in [
        ("auto_pair", "autoPair"), ("youtube_cards", "youtubeCards"), ("split_sync", "splitScrollSync"),
        ("break_equations", "break_equations"), ("autosave", "autosave"), ("latex_autofix", "latexAutofix"),
        ("spell_check", "spellCheck"), ("grammar_check", "grammarCheck"), ("typewriter", "typewriter"),
        ("restore_positions", "restore_position"), ("strong_focus", "strongFocus"), ("line_numbers", "lineNumbers"),
        ("source_wrap", "sourceWrap"), ("web_previews", "webPreviews"), ("web_images", "webImages"),
    ] {
        if preferences[old].is_boolean() {
            out.push((new, preferences[old].clone()));
        }
    }
    if preferences["restore_tabs"] == false {
        out.push(("startup", json!("new")));
    }
    for (old, new) in [
        (&preferences["touchpad_speed"], "touchpadScrollSpeed"), (&value["reading"]["text_percent"], "textSize"),
        (&value["reading"]["width"], "readingWidth"), (&value["reading"]["leading"], "lineHeight"),
        (&value["zoom"], "zoom"),
    ] {
        if old.is_number() {
            out.push((new, old.clone()));
        }
    }
    for (old, new) in [
        (&value["theme"], "scheme"), (&value["fullscreen_theme"], "fullscreen"), (&value["accent"], "accent"),
        (&value["new_note_folder"], "newNoteLocation"),
    ] {
        if old.is_string() {
            out.push((new, old.clone()));
        }
    }
    if value["center_lock"].is_boolean() {
        out.push(("centerLock", value["center_lock"].clone()));
    }
    if value["live_agents"] == true {
        out.push(("agentAccess", json!(true)));
    }
    for key in ["cloudMode", "cloudHostname", "cloudTokenInLink", "cloudQuickUrl"] {
        if let Some(kept) = value["services"].get(key) {
            out.push((key, kept.clone()));
        }
    }
    out
}

fn win32(config: &Path, recovered: Option<&Path>) -> std::io::Result<()> {
    let ours = config.join("session.json");
    let Some(value) = read_json(&ours) else { return Ok(()) };
    if !value["paths"].is_array() || value.get("windows").is_some() {
        return Ok(());
    }
    // The whole of it stays here, whatever is or isn't carried over.
    write(&config.join("session.0.8.json"), value.to_string().as_bytes())?;
    let extra: Vec<Map<String, Value>> = std::fs::read_dir(config)?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("drafts-") && name.ends_with(".json")
        })
        .filter_map(|entry| read_json(&entry.path())?.as_object().cloned())
        .collect();
    let windows = win32_window(&value, &extra);
    keep_drafts(&windows, recovered)?;
    for (key, setting) in win32_settings(&value) {
        crate::theme::save(key, setting)?;
    }
    if value["preferences"]["imported_theme"] == true {
        if let Some(theme) = read_json(&config.join("theme.json")) {
            crate::theme::save("theme", theme)?;
        }
    }
    let recent = config.join("native-gtk-recent.json");
    if !recent.exists() {
        let list: Vec<(String, bool)> = value["recent"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|path| (recent_uri(path), false))
            .collect();
        write(&recent, serde_json::to_vec(&list)?.as_slice())?;
    }
    let positions = config.join("native-gtk-positions.json");
    if !positions.exists() {
        let list: Vec<(String, String, u64)> = value["places"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(path, place)| {
                Some((crate::positions::file_uri(Path::new(path)), place["snippet"].as_str()?.to_owned(), place["ordinal"].as_u64()?))
            })
            .collect();
        write(&positions, serde_json::to_vec(&list)?.as_slice())?;
    }
    match crate::session::encode(&windows) {
        Some(text) => write(&ours, text.as_bytes()),
        None => std::fs::remove_file(&ours),
    }
}

/// The recent list's own URI form (`recent.rs`).
fn recent_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_tabs_and_unsaved_words_come_over_once() {
        let root = tempfile::tempdir().unwrap();
        let (config, recovered) = (root.path().join("config"), root.path().join("recovered"));
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("native-gtk-session.json"), json!({"version":1,"windows":[{"active":2,"tabs":[
            {"uri":"file:///n/My%20note%20%231.md","untitled":false,"draft":null},
            {"uri":"file:///n/Untitled.md","untitled":true,"draft":""},
            {"uri":"file:///n/Untitled%202.md","untitled":true,"draft":"never saved"},
            {"uri":"file:///n/b.md","untitled":false,"draft":"edited"},
        ]}]}).to_string()).unwrap();
        gtk(&config, Some(&recovered)).unwrap();
        let session = read_json(&config.join("session.json")).unwrap();
        assert_eq!(session["windows"][0]["tabs"], json!([
            {"path":"/n/My note #1.md","draft":null}, {"path":null,"draft":"never saved"}, {"path":"/n/b.md","draft":"edited"},
        ]));
        assert_eq!(session["windows"][0]["active"], 1);
        assert_eq!(std::fs::read_dir(&recovered).unwrap().count(), 2);
        // Every tab closed since: the old session must not come back.
        std::fs::remove_file(config.join("session.json")).unwrap();
        gtk(&config, Some(&recovered)).unwrap();
        assert!(!config.join("session.json").exists());
    }

    #[test]
    fn a_win32_session_becomes_windows_and_settings() {
        let value = json!({
            "paths":["C:\\n\\a.md"], "active":"C:\\n\\a.md", "drafts":{"C:\\n\\a.md":"changed","untitled:1":"new words"},
            "preferences":{"restore_tabs":false,"autosave":false,"touchpad_speed":150}, "theme":"dark",
            "reading":{"text_percent":120,"width":80,"leading":1.5},
        });
        let windows = win32_window(&value, &[json!({"C:\\n\\c.md":"from a second window"}).as_object().unwrap().clone()]);
        // Not restoring tabs still keeps every unsaved word.
        assert_eq!(windows[0].tabs.len(), 3);
        assert!(windows[0].tabs.iter().all(|tab| tab.draft.is_some()));
        let settings = win32_settings(&value);
        for wanted in [("autosave", json!(false)), ("startup", json!("new")), ("scheme", json!("dark")), ("textSize", json!(120)), ("touchpadScrollSpeed", json!(150))] {
            assert!(settings.contains(&wanted), "{wanted:?}");
        }
    }
}
