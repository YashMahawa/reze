//! Heading anchors: the `#fragment` a heading answers to. Every app (and
//! exported HTML) must name headings alike, or an in-note link that works
//! on one platform fails on another.
//!
//! A slug is the title in NFC, lower-cased, keeping letters, digits, `_`
//! and `-`, with each space a `-`; a title with none of those is
//! `section`. Repeated slugs get `-1`, `-2`, … in reading order.
use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use crate::{Block, BlockKind};

pub fn heading_slug(title: &str) -> String {
    let clean: String = title
        .nfc()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '_' | '-'))
        .collect();
    let slug: String = clean.trim().chars().map(|c| if c.is_whitespace() { '-' } else { c }).collect();
    if slug.is_empty() {
        "section".into()
    } else {
        slug
    }
}

/// Numbers repeated slugs as headings are met in reading order.
#[derive(Default)]
pub struct HeadingIds(HashMap<String, usize>);

impl HeadingIds {
    pub fn next(&mut self, title: &str) -> String {
        let slug = heading_slug(title);
        let prior = self.0.entry(slug.clone()).or_default();
        let id = if *prior == 0 { slug } else { format!("{slug}-{prior}") };
        *prior += 1;
        id
    }
}

/// What a link's `#fragment` asks for, as a slug: %-decoded and slugged,
/// so `#Study%20notes` and `#study-notes` agree. None for an empty one.
pub fn fragment_slug(fragment: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(fragment).decode_utf8_lossy();
    let decoded = decoded.trim();
    if decoded.is_empty() {
        return None;
    }
    // A slug that already carries a repeat number stays as it is.
    Some(heading_slug(decoded))
}

/// The heading block a `#fragment` names, matched on rendered titles so
/// formatting and fenced examples don't change the destination.
pub fn heading_block(blocks: &[Block], fragment: &str) -> Option<usize> {
    let wanted = fragment_slug(fragment)?;
    let mut ids = HeadingIds::default();
    blocks.iter().position(|block| {
        block.kind == BlockKind::Heading && ids.next(&block.runs.iter().map(|run| run.text.as_str()).collect::<String>()) == wanted
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_follow_gtk() {
        assert_eq!(heading_slug("  Getting Started! "), "getting-started");
        assert_eq!(heading_slug("Café au lait"), "café-au-lait");
        // Decomposed é (e + U+0301) composes first, so both spellings agree.
        assert_eq!(heading_slug("Cafe\u{301}"), heading_slug("Café"));
        assert_eq!(heading_slug("snake_case and-dash"), "snake_case-and-dash");
        assert_eq!(heading_slug("!!!"), "section");
        assert_eq!(heading_slug("Ünïcödé ΑΒΓ"), "ünïcödé-αβγ");
        // Each space is a dash; nothing is collapsed.
        assert_eq!(heading_slug("a  b"), "a--b");
        assert_eq!(heading_slug(""), "section");
        // Vowel signs stay, the virama goes; numerals of every kind stay.
        assert_eq!(heading_slug("नमस्ते दुनिया"), "नमसते-दुनिया");
        assert_eq!(heading_slug("Ⅻ ½ x²"), "ⅻ-½-x²");
    }

    #[test]
    fn repeats_are_numbered_in_order() {
        let mut ids = HeadingIds::default();
        assert_eq!(ids.next("Notes"), "notes");
        assert_eq!(ids.next("Notes"), "notes-1");
        assert_eq!(ids.next("notes"), "notes-2");
        assert_eq!(ids.next("Other"), "other");
    }

    #[test]
    fn fragments_decode_and_slug() {
        assert_eq!(fragment_slug("Study%20notes").as_deref(), Some("study-notes"));
        assert_eq!(fragment_slug("caf%C3%A9-au-lait").as_deref(), Some("café-au-lait"));
        assert_eq!(fragment_slug("notes-1").as_deref(), Some("notes-1"));
        assert_eq!(fragment_slug("  ").as_deref(), None);
        assert_eq!(fragment_slug("%20").as_deref(), None);
        assert_eq!(fragment_slug("a+b").as_deref(), Some("ab"));
    }

    #[test]
    fn links_find_their_heading() {
        let text = "# **Study** notes\n\nx\n\n## Study notes\n\n```\n# not a heading\n```\n\n## Getting started\n";
        let blocks = crate::rich_presentation(text);
        let heading = |fragment| heading_block(&blocks, fragment).and_then(|index| blocks[index].heading_source);
        assert_eq!(heading("Study%20notes"), text.find("# **"));
        assert_eq!(heading("study-notes-1"), text.find("## Study"));
        assert_eq!(heading("getting-started"), text.find("## Getting"));
        assert_eq!(heading("not-a-heading"), None);
        assert_eq!(heading(""), None);
    }
}
