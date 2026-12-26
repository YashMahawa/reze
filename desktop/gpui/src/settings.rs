//! App choices beyond appearance, in the shared settings file.

/// Whether notes with a file save themselves after edits (on unless turned off).
pub fn autosave() -> bool {
    flag("autosave", true)
}

/// The mode a note with `text` opens in: an empty note (Untitled, or a new
/// file) opens in Live, ready for typing, as GTK's `DocumentWindow::create`;
/// any other the last chosen mode (GTK keeps it too).
pub fn mode_for(text: &str) -> crate::note_view::Mode {
    let forced = std::env::var("REZE_MODE").ok();
    pick_mode(text.is_empty(), forced.as_deref(), crate::theme::load()["gpuiMode"].as_str())
}

fn pick_mode(empty: bool, forced: Option<&str>, saved: Option<&str>) -> crate::note_view::Mode {
    use crate::note_view::Mode;
    match forced {
        Some(name) => named_mode(name),
        None if empty => Mode::Live,
        None => named_mode(saved.unwrap_or_default()),
    }
}

fn named_mode(name: &str) -> crate::note_view::Mode {
    use crate::note_view::Mode;
    match name {
        "source" => Mode::Source,
        "read" => Mode::Read,
        "split" => Mode::Split,
        "live" => Mode::Live,
        // GTK opens notes in Read until a mode is chosen.
        _ => Mode::Read,
    }
}

pub fn set_default_mode(mode: crate::note_view::Mode) {
    use crate::note_view::Mode;
    let name = match mode {
        Mode::Live => "live",
        Mode::Source => "source",
        Mode::Read => "read",
        Mode::Split => "split",
    };
    let _ = crate::theme::save("gpuiMode", serde_json::Value::String(name.into()));
}

/// Typewriter scrolling: the line being written stays mid-page (GTK's
/// View menu toggle, shared key with the AppKit app).
/// Read once, then kept: the caret asks on every move.
static TYPEWRITER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn typewriter() -> bool {
    use std::sync::atomic::Ordering;
    match TYPEWRITER.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = crate::theme::load()["typewriter"].as_bool().unwrap_or(false);
            TYPEWRITER.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        }
    }
}

pub fn set_typewriter(on: bool) {
    TYPEWRITER.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
    let _ = crate::theme::save("typewriter", serde_json::Value::Bool(on));
}

/// On/off settings read once and kept (they're asked on every key press),
/// until changed here.
static FLAGS: std::sync::Mutex<Option<std::collections::HashMap<&'static str, bool>>> = std::sync::Mutex::new(None);

pub fn flag(key: &'static str, default: bool) -> bool {
    let mut flags = FLAGS.lock().unwrap();
    *flags.get_or_insert_with(Default::default).entry(key).or_insert_with(|| crate::theme::load()[key].as_bool().unwrap_or(default))
}

/// Settings › Battery: the frame cap while the system saves power.
pub const SAVER_RATE: &str = "powerSaverFrameRate";
/// The lowest cap the slider offers.
pub const SAVER_MIN: u32 = 24;

/// The saved cap in frames a second, 60 until one is picked; `None` for the
/// screen's own rate.
pub fn saver_rate(settings: &serde_json::Value) -> Option<u32> {
    match settings[SAVER_RATE].as_str() {
        Some("screen") => None,
        saved => Some(saved.and_then(|value| value.parse().ok()).filter(|rate| *rate >= SAVER_MIN).unwrap_or(60)),
    }
}

/// The shortest time between frames under `cap`.
pub fn saver_interval(cap: Option<u32>) -> Option<std::time::Duration> {
    cap.map(|rate| std::time::Duration::from_micros(1_000_000 / u64::from(rate)))
}

/// What a screen refreshing `screen` times a second really shows under `cap`:
/// frames land on whole refreshes, so the screen's rate over a whole number.
pub fn shown_rate(cap: u32, screen: f32) -> f32 {
    screen / (screen / cap as f32 - 0.05).ceil().max(1.0)
}

#[test]
fn power_saver_frame_rate_defaults_to_60() {
    use serde_json::json;
    assert_eq!(saver_rate(&json!({})), Some(60));
    assert_eq!(saver_rate(&json!({ "powerSaverFrameRate": "7" })), Some(60));
    assert_eq!(saver_rate(&json!({ "powerSaverFrameRate": "48" })), Some(48));
    assert_eq!(saver_rate(&json!({ "powerSaverFrameRate": "screen" })), None);
    assert_eq!(saver_interval(None), None);
    assert_eq!(saver_interval(Some(30)), Some(std::time::Duration::from_micros(33_333)));
}

#[test]
fn a_cap_shows_as_a_whole_share_of_the_screen() {
    assert_eq!(shown_rate(30, 48.0), 24.0);
    assert_eq!(shown_rate(48, 48.0), 48.0);
    assert_eq!(shown_rate(60, 144.0), 48.0);
    assert_eq!(shown_rate(60, 59.94).round(), 60.0);
    assert_eq!(shown_rate(90, 60.0), 60.0);
}

pub fn set_flag(key: &'static str, on: bool) {
    let _ = crate::theme::save(key, serde_json::Value::Bool(on));
    FLAGS.lock().unwrap().get_or_insert_with(Default::default).insert(key, on);
    if key == "typewriter" {
        set_typewriter(on);
    }
}

/// Settings › Writing: the toolbar's formatting buttons.
pub const FORMAT_BUTTONS: &str = "formatButtons";

pub fn format_buttons() -> bool {
    flag(FORMAT_BUTTONS, true)
}

/// Typed brackets, quotes, backticks and $ get their partner (GTK's AutoPair).
pub fn auto_pair() -> bool {
    flag("autoPair", true)
}

/// Pasted text has validated LaTeX and escaped Markdown repaired (GTK's LatexAutofix).
pub fn latex_autofix() -> bool {
    flag("latexAutofix", true)
}

/// A pasted YouTube link becomes a thumbnail card (GTK's YouTubeCards).
pub fn youtube_cards() -> bool {
    flag("youtubeCards", true)
}

/// Line numbers beside Source (GTK's Source › LineNumbers, on by default).
pub fn line_numbers() -> bool {
    flag("lineNumbers", true)
}

/// Split's rendered side follows the source as either scrolls (GTK's).
pub fn split_scroll_sync() -> bool {
    flag("splitScrollSync", true)
}

#[cfg(test)]
mod tests {
    use crate::note_view::Mode;

    #[test]
    fn empty_notes_open_in_live() {
        assert_eq!(super::pick_mode(true, None, Some("read")), Mode::Live);
        assert_eq!(super::pick_mode(true, None, None), Mode::Live);
        assert_eq!(super::pick_mode(false, None, Some("read")), Mode::Read);
        assert_eq!(super::pick_mode(false, None, Some("source")), Mode::Source);
        assert_eq!(super::pick_mode(false, None, None), Mode::Read);
        // Screenshots and tests pick the mode outright.
        assert_eq!(super::pick_mode(true, Some("read"), Some("live")), Mode::Read);
    }
}

pub fn startup() -> &'static str {
    if crate::theme::load()["startup"] == "new" { "new" } else { "restore" }
}

/// Settings › Writing › New note location (GTK's `[Session]
/// NewNoteLocation`): the folder chosen, when it still exists.
pub fn new_note_location() -> Option<std::path::PathBuf> {
    crate::theme::load()["newNoteLocation"]
        .as_str()
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
}

/// Where an Untitled note is first offered to be saved when no workspace
/// folder is open (GTK's `new_note_folder`): the chosen folder, else
/// Downloads, else home.
pub fn new_note_folder() -> Option<std::path::PathBuf> {
    new_note_location()
        .filter(|path| path.is_dir())
        .or_else(|| downloads_dir().filter(|path| path.is_dir()))
        .or_else(home_dir)
}

pub(crate) fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|home| !home.is_empty())
        .map(std::path::PathBuf::from)
}

/// The Downloads folder: on Linux the XDG user dir (`user-dirs.dirs`, as
/// GLib's `user_special_dir` reads it), elsewhere `~/Downloads`.
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    let home = home_dir()?;
    if cfg!(all(unix, not(target_os = "macos"))) {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|dir| !dir.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        if let Some(found) = std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| xdg_download(&text, &home)) {
            return Some(found);
        }
    }
    Some(home.join("Downloads"))
}

/// `XDG_DOWNLOAD_DIR="$HOME/…"` from a `user-dirs.dirs` file.
fn xdg_download(text: &str, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let value = text.lines().find_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?;
    let value = value.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => std::path::PathBuf::from(value),
    };
    // A value equal to home means "no Downloads folder" (xdg-user-dirs).
    (path.is_absolute() && path != home).then_some(path)
}

#[cfg(unix)]
#[test]
fn downloads_follow_user_dirs() {
    let home = std::path::Path::new("/home/a");
    let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
    assert_eq!(xdg_download(text, home), Some(home.join("Téléchargements")));
    assert_eq!(xdg_download("XDG_DOWNLOAD_DIR=\"/data/dl\"\n", home), Some("/data/dl".into()));
    assert_eq!(xdg_download("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", home), None);
    assert_eq!(xdg_download("", home), None);
}
