//! "Reopen closed tab" (⇧⌘T): the notes closed in this run, across the
//! app's windows, kept by the shared `reze_document::switcher::ClosedTabs`.

use std::cell::RefCell;
use std::path::PathBuf;

use reze_document::switcher::ClosedTabs;

thread_local! {
    static CLOSED: RefCell<ClosedTabs> = RefCell::new(ClosedTabs::default());
}

/// A tab showing `path` closed.
pub fn closed(path: PathBuf) {
    CLOSED.with(|closed| closed.borrow_mut().push(path));
}

/// Whether there is a note to reopen.
pub fn any() -> bool {
    CLOSED.with(|closed| !closed.borrow().is_empty())
}

/// The most recently closed note still on disk.
pub fn take() -> Option<PathBuf> {
    CLOSED.with(|closed| closed.borrow_mut().pop(|path| path.is_file()))
}
