//! Where Find's matches show in a drawing's words, for every edition's Read.

use std::ops::Range;

use resvg::usvg;

/// The byte ranges a search finds in a text.
pub type Find<'a> = &'a dyn Fn(&str) -> Vec<Range<usize>>;

/// Each match in the drawing's `<text>`, as fractions of its size: left,
/// top, width, height.
pub fn rects(tree: &usvg::Tree, find: Find) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    group_rects(tree.root(), (tree.size().width(), tree.size().height()), find, &mut out);
    out
}

fn group_rects(group: &usvg::Group, size: (f32, f32), find: Find, out: &mut Vec<[f32; 4]>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => group_rects(group, size, find, out),
            usvg::Node::Text(text) => text_rects(text, size, find, out),
            _ => {}
        }
    }
}

fn text_rects(text: &usvg::Text, size: (f32, f32), find: Find, out: &mut Vec<[f32; 4]>) {
    // The glyphs by line: each one's text, left, baseline and size.
    let mut lines: Vec<Vec<(&str, f32, f32, f32)>> = Vec::new();
    for span in text.layouted().iter().filter(|span| span.visible) {
        for glyph in &span.positioned_glyphs {
            let origin = glyph.transform();
            let glyph = (glyph.text.as_str(), origin.tx, origin.ty, glyph.font_size());
            match lines.last_mut() {
                Some(line) if line.last().is_some_and(|last| (last.2 - glyph.2).abs() < 0.5 * glyph.3 && glyph.1 >= last.1) => line.push(glyph),
                _ => lines.push(vec![glyph]),
            }
        }
    }
    let right = text.bounding_box().right();
    let widest = lines.iter().filter_map(|line| line.last()).map(|last| last.1).fold(f32::NEG_INFINITY, f32::max);
    let to = text.abs_transform();
    for line in &lines {
        let words: String = line.iter().map(|glyph| glyph.0).collect();
        for found in find(&words).into_iter().filter(|found| !found.is_empty()) {
            let mut at = 0;
            let (mut first, mut last) = (None, 0);
            for (index, glyph) in line.iter().enumerate() {
                let end = at + glyph.0.len();
                if end > found.start && at < found.end {
                    first.get_or_insert(index);
                    last = index;
                }
                at = end;
            }
            let Some(first) = first else { continue };
            let (_, left, baseline, em) = line[first];
            let end = line.get(last + 1).map(|next| next.1).unwrap_or_else(|| {
                let glyph = line[last];
                // Only the longest line ends where the text's box does.
                if glyph.1 >= widest { right } else { glyph.1 + 0.6 * glyph.3 }
            });
            let corners = [(left, baseline - 0.8 * em), (end, baseline - 0.8 * em), (left, baseline + 0.22 * em), (end, baseline + 0.22 * em)]
                .map(|(x, y)| (to.sx * x + to.kx * y + to.tx, to.ky * x + to.sy * y + to.ty));
            let min = corners.iter().fold((f32::INFINITY, f32::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1)));
            let max = corners.iter().fold((f32::NEG_INFINITY, f32::NEG_INFINITY), |a, b| (a.0.max(b.0), a.1.max(b.1)));
            out.push([min.0 / size.0, min.1 / size.1, (max.0 - min.0) / size.0, (max.1 - min.1) / size.1]);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_match_is_placed_on_its_word() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="20" y="50" font-family="Noto Sans" font-size="10">left</text><text x="120" y="50" font-family="Noto Sans" font-size="10">Right side</text></svg>"#;
        let find = |more: &str| {
            let request = format!(r#"{{"op":"svgFind","text":{},"term":"right"{more}}}"#, serde_json::json!(svg));
            serde_json::from_str::<Vec<[f32; 4]>>(&crate::android_native::edit_json(&request)).unwrap()
        };
        let rects = find("");
        assert_eq!(rects.len(), 1);
        assert!((rects[0][0] - 0.6).abs() < 0.02 && rects[0][2] > 0.05 && rects[0][2] < 0.25, "{rects:?}");
        assert!(rects[0][1] < 0.5 && rects[0][1] + rects[0][3] > 0.5);
        assert!(find(r#","case":true"#).is_empty());
    }
}
