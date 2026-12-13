//! Source folding lives in the shared document crate; the Win32 editor
//! only draws the gutter and hides the folded lines in RichEdit.
use std::ops::Range;

pub use smd_document::folding::*;

/// Change only the hidden bit, without moving RichEdit's selection or
/// recording a formatting operation in the note's undo history.
#[cfg(windows)]
pub unsafe fn format(
    document: &windows::Win32::UI::Controls::RichEdit::ITextDocument,
    clear: Option<Range<usize>>,
    bodies: impl Iterator<Item = Range<usize>>,
) {
    use windows::Win32::UI::Controls::RichEdit::{tomConstants, tomFalse, tomResume, tomSuspend, tomTrue};
    let saved = document.GetSaved();
    if document.Undo(tomSuspend.0).is_err() {
        return;
    }
    let frozen = document.Freeze().is_ok();
    let set = |span: Range<usize>, hidden| {
        if !span.is_empty() {
            if let Ok(font) = document.Range(span.start as i32, span.end as i32).and_then(|range| range.GetFont()) {
                let _ = font.SetHidden(hidden);
            }
        }
    };
    if let Some(span) = clear {
        set(span, tomFalse.0);
    }
    for span in bodies {
        set(span, tomTrue.0);
    }
    if frozen {
        let _ = document.Unfreeze();
    }
    let _ = document.Undo(tomResume.0);
    if let Ok(saved) = saved {
        let _ = document.SetSaved(tomConstants(saved));
    }
}
