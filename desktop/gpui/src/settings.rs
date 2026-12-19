//! App choices beyond appearance, in the shared settings file.

/// Whether notes with a file save themselves after edits (on unless turned off).
pub fn autosave() -> bool {
    crate::theme::load()["autosave"].as_bool().unwrap_or(true)
}

/// The mode new notes open in: the one last chosen (GTK keeps it too).
pub fn default_mode() -> crate::note_view::Mode {
    use crate::note_view::Mode;
    // `REZE_MODE` picks the mode for screenshots and tests.
    let forced = std::env::var("REZE_MODE").ok();
    match forced.as_deref().or(crate::theme::load()["gpuiMode"].as_str()) {
        Some("source") => Mode::Source,
        Some("read") => Mode::Read,
        Some("split") => Mode::Split,
        Some("live") => Mode::Live,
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
