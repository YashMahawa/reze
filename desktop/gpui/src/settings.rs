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
        _ => Mode::Live,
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
