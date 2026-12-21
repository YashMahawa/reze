//! Names, roles and states for Reze's own controls, told to screen readers
//! through gpui's AccessKit tree, as GTK's `update_property`, `AccessibleRole`
//! and `announce`. An element needs an id to have a node; a screen reader's
//! press then reaches its `on_click` as a pointer click.
//!
//! Material controls (buttons, switches, sliders, menus, snackbars) report
//! themselves; only Reze's own `div`s need this.

use gpui::accesskit::Live;
use gpui::{Role, SharedString, StatefulInteractiveElement};

/// The most note text handed to a screen reader at once.
const EXCERPT: usize = 200_000;

pub trait Named: StatefulInteractiveElement + Sized {
    /// What it is and what it is called.
    fn named(self, role: Role, label: impl Into<SharedString>) -> Self {
        self.role(role).aria_label(label)
    }

    /// A modal sheet: the rest of the window is out of reach (GTK's
    /// `Modal` property).
    fn dialog(self, label: impl Into<SharedString>) -> Self {
        self.named(Role::Dialog, label).a11y_synthetic_children(|tree| tree.parent_node().set_modal())
    }

    /// Changes are spoken when the screen reader is next idle.
    fn live(self) -> Self {
        self.a11y_synthetic_children(|tree| tree.parent_node().set_live(Live::Polite))
    }
}

impl<E: StatefulInteractiveElement> Named for E {}

/// The start of `text`, cut on a character boundary.
pub fn excerpt(text: &str) -> SharedString {
    cut(text, EXCERPT).to_owned().into()
}

fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_excerpt_ends_on_a_character() {
        assert_eq!(super::cut("abc", 8), "abc");
        assert_eq!(super::cut("aé", 2), "a");
        assert_eq!(super::cut("aé", 3), "aé");
    }
}
