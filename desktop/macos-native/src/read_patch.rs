//! Keep the reader's existing TextKit runs. Tables and callouts must be
//! replaced as a unit because their paragraphs share a text block.
use smd_document::{Block, BlockKind};
use std::ops::Range;

#[derive(PartialEq)]
pub struct Layout {
    pub width: f64,
    pub scale: f64,
    pub size: f64,
    pub folder: Option<std::path::PathBuf>,
    pub appearance: serde_json::Value,
    pub properties: Option<crate::properties::Properties>,
}

#[derive(Default)]
pub struct Cache {
    pub layout: Option<Layout>,
    pub blocks: Vec<Block>,
    pub groups: Vec<Group>,
    pub offsets: Vec<Option<usize>>,
    pub length: usize,
}

#[derive(Default)]
pub struct Group {
    pub blocks: Range<usize>,
    pub text: Range<usize>,
    pub slots: Range<usize>,
    pub dirty: bool,
    pub marks: Vec<(usize, usize)>,
}

/// A longer edit moves subsequent source anchors without changing the
/// rendered paragraphs. Compare the presentation separately from position.
pub fn offsets(source: &str, blocks: &mut [Block]) -> Vec<Option<usize>> {
    let (mut byte, mut units) = (0, 0);
    blocks
        .iter_mut()
        .map(|block| {
            block.heading_source = None;
            let start = block.source_start.take()?;
            units += source.get(byte..start)?.encode_utf16().count();
            byte = start;
            Some(units)
        })
        .collect()
}

/// A change to a disclosure may hide any number of following blocks.
/// Let the normal writer resolve these dependencies.
pub fn groups(blocks: &[Block]) -> Option<Vec<Group>> {
    let mut groups = Vec::new();
    let mut start = 0;
    if blocks
        .iter()
        .any(|b| b.details.is_some() || b.callout_fold.is_some())
    {
        return None;
    }
    while start < blocks.len() {
        let mut end = start + 1;
        if blocks[start].callout_start.is_some() {
            end = start + blocks[start..].iter().position(|b| b.callout_end)? + 1;
        } else if blocks[start].kind == BlockKind::TableRow {
            while end < blocks.len() && blocks[end].kind == BlockKind::TableRow {
                end += 1;
            }
        }
        groups.push(Group {
            blocks: start..end,
            ..Default::default()
        });
        start = end;
    }
    Some(groups)
}

impl Layout {
    /// Everything but the width matches.
    pub fn same_but_width(&self, other: &Layout) -> bool {
        self.scale == other.scale && self.size == other.size && self.folder == other.folder
            && self.appearance == other.appearance && self.properties == other.properties
    }
}

/// Whether a block is drawn to the page's width (pictures, display maths,
/// tables, code and its figures), so a new width must redraw it.
pub fn sized(block: &Block) -> bool {
    matches!(block.kind, BlockKind::TableRow | BlockKind::Code)
        || block.runs.iter().any(|run| matches!(run.kind, smd_document::RunKind::Image | smd_document::RunKind::DisplayMath))
}

impl Cache {
    pub fn invalidate(&mut self, predicate: impl Fn(&Block) -> bool) {
        for group in &mut self.groups {
            group.dirty |= self.blocks[group.blocks.clone()].iter().any(&predicate);
        }
    }

    pub fn compatible(
        &self,
        layout: &Layout,
        length: usize,
        blocks: &[Block],
        groups: &[Group],
    ) -> bool {
        // A new width alone keeps the cache: TextKit rewraps text itself,
        // and the groups sized to the width are invalidated (see `sized`).
        self.layout.as_ref().is_some_and(|old| old.same_but_width(layout))
            && self.length == length
            && self.groups.len() == groups.len()
            && self
                .groups
                .iter()
                .zip(groups)
                .all(|(a, b)| a.blocks == b.blocks)
            && self
                .blocks
                .iter()
                .zip(blocks)
                .all(|(a, b)| a.kind == b.kind)
    }

    pub fn reuse(
        &self,
        index: usize,
        blocks: &[Block],
        dirty_slots: &std::collections::HashSet<usize>,
    ) -> bool {
        let group = &self.groups[index];
        !group.dirty
            && !group.slots.clone().any(|slot| dirty_slots.contains(&slot))
            && self.blocks[group.blocks.clone()] == blocks[group.blocks.clone()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smd_document::rich_presentation_html as parse;

    #[test]
    fn one_changed_paragraph_keeps_its_neighbours() {
        let before = "One\n\nTwo\n\nThree";
        let after = "One\n\nNew 🌱\n\nThree";
        let mut old = parse(before);
        let mut new = parse(after);
        let a = offsets(before, &mut old);
        let b = offsets(after, &mut new);
        assert_eq!(a[2].unwrap() + 3, b[2].unwrap());
        let cache = Cache {
            groups: groups(&old).unwrap(),
            blocks: old,
            ..Default::default()
        };
        let reused: Vec<_> = (0..3)
            .map(|i| cache.reuse(i, &new, &Default::default()))
            .collect();
        assert_eq!(reused, [true, false, true]);
    }

    #[test]
    fn table_reflows_only_when_its_own_slot_changes() {
        let blocks = parse("One\n\n| A | B |\n|---|---|\n| $x$ | 1 |\n\nLast");
        let mut cache = Cache {
            groups: groups(&blocks).unwrap(),
            blocks,
            ..Default::default()
        };
        assert_eq!(cache.groups.len(), 3);
        cache.groups[1].slots = 1..3;
        assert!(cache.reuse(1, &cache.blocks, &[0].into()));
        assert!(!cache.reuse(1, &cache.blocks, &[2].into()));
        cache.invalidate(|block| block.kind == BlockKind::TableRow);
        assert!(!cache.reuse(1, &cache.blocks, &Default::default()));
        assert!(cache.reuse(2, &cache.blocks, &Default::default()));
    }
}
