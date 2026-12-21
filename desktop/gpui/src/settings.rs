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

pub fn set_flag(key: &'static str, on: bool) {
    let _ = crate::theme::save(key, serde_json::Value::Bool(on));
    FLAGS.lock().unwrap().get_or_insert_with(Default::default).insert(key, on);
    if key == "typewriter" {
        set_typewriter(on);
    }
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
