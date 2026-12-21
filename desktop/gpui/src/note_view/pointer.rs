//! What the pointer is over, and the cursor that says so (GTK `links.rs`
//! `Over`): a hand over links and buttons, the arrow over Read's margins,
//! gaps and pictures, and the I-beam only over text.

use gpui::{point, CursorStyle, Point};

use crate::page::{Page, PageLayout, Placed};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Over {
    Link,
    Button,
    Figure,
    #[default]
    Text,
    /// A margin or the room between blocks.
    Blank,
}

/// Links the page uses for its own controls.
const CONTROLS: [&str; 5] = [crate::read::DETAILS_LINK, crate::read::STEP_LINK, crate::read::RUN_LINK, crate::read::COPY_LINK, crate::read::PY_SETUP];

impl Over {
    /// What is at page point `at`; `read` for Read's page.
    pub fn at(layout: &PageLayout, page: &Page, at: Point<f32>, read: bool) -> Self {
        if let Some(link) = layout.link_at(page, at) {
            return if CONTROLS.iter().any(|prefix| link.starts_with(prefix)) { Self::Button } else { Self::Link };
        }
        if layout.code_head_at(page, at).is_some()
            || layout.present_at(page, at).is_some()
            || layout.scrub_at(page, at).is_some()
            || layout.task_at(page, at, read).is_some()
        {
            return Self::Button;
        }
        if layout.figure_index_at(page, at).is_some() {
            return Self::Figure;
        }
        let words = layout.item_at(at.y).and_then(|index| layout.items.get(index)).is_some_and(|item| {
            let inside = point(at.x - item.x, at.y - item.y);
            matches!(item.placed, Placed::Text(_) | Placed::Table { .. })
                && (0.0..=item.width).contains(&inside.x)
                && (0.0..=item.height).contains(&inside.y)
        });
        if words { Self::Text } else { Self::Blank }
    }

    /// The cursor over this, in Read (`read`) or in the editor, where links
    /// are followed with Ctrl and the margins still place the caret.
    pub fn cursor(self, read: bool) -> CursorStyle {
        match self {
            Self::Button => CursorStyle::PointingHand,
            Self::Link if read => CursorStyle::PointingHand,
            Self::Figure => CursorStyle::Arrow,
            Self::Blank if read => CursorStyle::Arrow,
            _ => CursorStyle::IBeam,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_takes_the_i_beam_in_read() {
        assert_eq!(Over::Text.cursor(true), CursorStyle::IBeam);
        assert_eq!(Over::Blank.cursor(true), CursorStyle::Arrow);
        assert_eq!(Over::Blank.cursor(false), CursorStyle::IBeam);
        assert_eq!(Over::Link.cursor(true), CursorStyle::PointingHand);
        assert_eq!(Over::Link.cursor(false), CursorStyle::IBeam);
        assert_eq!(Over::Button.cursor(false), CursorStyle::PointingHand);
        assert_eq!(Over::Figure.cursor(false), CursorStyle::Arrow);
    }
}
