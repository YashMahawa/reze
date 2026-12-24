//! The unsaved-changes prompt, the same on every desktop: one wording and
//! one set of buttons (Save, Don't save, Cancel), and what each one does.
//! The apps draw it in GTK's dialog look and translate these strings.

/// The title; `{name}` is the note's file name.
pub const TITLE: &str = "Save changes to “{name}”?";
pub const BODY: &str = "Your changes will be lost if you don’t save them.";
pub const SAVE: &str = "Save";
pub const DONT_SAVE: &str = "Don’t save";
pub const CANCEL: &str = "Cancel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    DontSave,
    Cancel,
}

/// The buttons left to right: Save last, the accent one that Enter presses;
/// Escape (or closing the dialog) is Cancel. GTK, Windows and macOS all
/// read "Don't save | Cancel | Save".
pub const BUTTONS: [Choice; 3] = [Choice::DontSave, Choice::Cancel, Choice::Save];
pub const DEFAULT: Choice = Choice::Save;
pub const ESCAPE: Choice = Choice::Cancel;

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Choice::Save => SAVE,
            Choice::DontSave => DONT_SAVE,
            Choice::Cancel => CANCEL,
        }
    }

    /// The button at `index` of [`BUTTONS`]; anything else is Cancel.
    pub fn at(index: Option<usize>) -> Choice {
        index.and_then(|index| BUTTONS.get(index).copied()).unwrap_or(ESCAPE)
    }
}

/// What the app does next for a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Write the note, then close it only if the write succeeded.
    Save,
    /// An untitled note has no file yet: Save as first, then close only if
    /// a file was chosen and written.
    SaveAs,
    /// Let the edits go and close.
    Close,
    /// Keep the note open, edits and all.
    Stay,
}

pub fn step(choice: Choice, untitled: bool) -> Step {
    match choice {
        Choice::Save if untitled => Step::SaveAs,
        Choice::Save => Step::Save,
        Choice::DontSave => Step::Close,
        Choice::Cancel => Step::Stay,
    }
}

/// After Save or Save as: a failed or cancelled save keeps the note open.
pub fn closes_after_save(saved: bool) -> bool {
    saved
}

/// The title for a note, from an already translated [`TITLE`].
pub fn title(translated: &str, name: &str) -> String {
    translated.replace("{name}", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_do_what_they_say() {
        assert_eq!(step(Choice::Save, false), Step::Save);
        assert_eq!(step(Choice::Save, true), Step::SaveAs);
        assert_eq!(step(Choice::DontSave, true), Step::Close);
        assert_eq!(step(Choice::Cancel, false), Step::Stay);
        assert!(!closes_after_save(false));
        assert_eq!(Choice::at(None), Choice::Cancel);
        assert_eq!(Choice::at(Some(2)), Choice::Save);
        assert_eq!(BUTTONS.last(), Some(&DEFAULT));
        assert_eq!(title(TITLE, "a.md"), "Save changes to “a.md”?");
    }
}
