//! Paragraph layout for Read and the editor: styled text and inline boxes
//! (formulas, pictures, bullets) broken into lines at Unicode line-break
//! opportunities. GPUI shapes plain lines; this puts words, boxes and
//! different sizes on shared baselines, which inline formulas and Live's
//! hidden Markdown markers need.
//!
//! Every piece remembers which bytes of its owner's text it shows, so a
//! point maps to a text offset and back (caret, selection, links). Hidden
//! pieces (Live's markers away from the caret) take no room but keep their
//! offsets.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    point, px, size, App, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Point, RenderImage, ShapedLine, SharedString,
    StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window,
};

/// How a run of text looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub family: SharedString,
    pub size: f32,
    pub weight: FontWeight,
    pub italic: bool,
    pub color: Hsla,
    pub background: Option<Hsla>,
    pub underline: bool,
    pub strike: bool,
    /// Raise (positive) or lower the run, in pixels (`<sup>`, `<sub>`).
    pub shift: f32,
}

impl Look {
    pub fn new(family: impl Into<SharedString>, size: f32, color: Hsla) -> Self {
        Self {
            family: family.into(),
            size,
            weight: FontWeight::NORMAL,
            italic: false,
            color,
            background: None,
            underline: false,
            strike: false,
            shift: 0.0,
        }
    }

    pub fn font(&self) -> Font {
        Font {
            family: self.family.clone(),
            features: Default::default(),
            fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
                crate::fonts::SANS.into(),
                crate::fonts::EMOJI.into(),
            ])),
            weight: self.weight,
            style: if self.italic { FontStyle::Italic } else { FontStyle::Normal },
        }
    }

    fn run(&self, len: usize) -> TextRun {
        TextRun {
            len,
            font: self.font(),
            color: self.color,
            background_color: self.background,
            underline: self.underline.then(|| UnderlineStyle { color: Some(self.color), thickness: px(1.0), wavy: false }),
            strikethrough: self.strike.then(|| StrikethroughStyle { color: Some(self.color), thickness: px(1.0) }),
        }
    }
}

/// What an inline box shows.
#[derive(Clone)]
pub enum BoxContent {
    /// A picture (formula, image); `None` while it is being drawn.
    Image(Option<Arc<RenderImage>>),
    /// A list bullet: a filled dot.
    Bullet(Hsla),
    /// A task box, ticked or not.
    Task { done: bool, color: Hsla },
    /// Room only (a placeholder the size of a picture not drawn yet).
    Empty,
}

/// One piece of a paragraph.
#[derive(Clone)]
pub enum Piece {
    /// Text shown as is: `text` is `source` of the owner's text, unless
    /// `replaced` (then the text stands for the whole range).
    Text { text: SharedString, source: Range<usize>, look: Look, replaced: bool, link: Option<SharedString> },
    /// A box `width` by `height` reaching `descent` below the baseline.
    Box { width: f32, height: f32, descent: f32, source: Range<usize>, content: BoxContent, link: Option<SharedString> },
    /// Bytes that take no room (hidden markers).
    Hidden { source: Range<usize> },
}

impl Piece {
    pub fn source(&self) -> Range<usize> {
        match self {
            Piece::Text { source, .. } | Piece::Box { source, .. } | Piece::Hidden { source } => source.clone(),
        }
    }
}

/// A paragraph to lay out.
#[derive(Clone, Default)]
pub struct Paragraph {
    pub pieces: Vec<Piece>,
    /// Line height as a multiple of the largest text on the line.
    pub leading: f32,
    pub align: TextAlign,
    /// The first line starts this far in (list markers hang outside).
    pub first_indent: f32,
    /// Wrapped lines start this far in.
    pub indent: f32,
    /// The paragraph's own empty-line height when it has no pieces.
    pub empty_size: f32,
}

/// A laid-out fragment: text or a box at `x` on its line.
#[derive(Clone)]
pub struct Fragment {
    pub x: f32,
    pub width: f32,
    pub source: Range<usize>,
    pub kind: FragmentKind,
    pub link: Option<SharedString>,
}

#[derive(Clone)]
pub enum FragmentKind {
    Text { shaped: ShapedLine, ascent: f32, descent: f32, shift: f32, identity: bool },
    Box { height: f32, descent: f32, content: BoxContent },
    Hidden,
}

#[derive(Clone)]
pub struct Line {
    pub y: f32,
    pub height: f32,
    pub baseline: f32,
    pub fragments: Vec<Fragment>,
    /// The source bytes the line covers.
    pub source: Range<usize>,
    pub align_shift: f32,
}

/// A paragraph laid out at a width.
#[derive(Clone, Default)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub width: f32,
    pub height: f32,
    pub source: Range<usize>,
}

/// A place in the paragraph for a text offset: the caret's x, its line's
/// top and height.
#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub line: usize,
}

fn break_opportunities(text: &str) -> Vec<usize> {
    unicode_linebreak::linebreaks(text).map(|(at, _)| at).filter(|&at| at < text.len()).collect()
}

/// Lay `paragraph` out `width` pixels wide. `start` is where the paragraph's
/// source begins (for an empty paragraph's offsets).
pub fn layout(paragraph: &Paragraph, width: f32, start: usize, window: &mut Window) -> Layout {
    let text_system = window.text_system().clone();
    // 1. Shape each text piece whole, then cut it into fragments at the
    // places a line may break.
    struct Atom {
        width: f32,
        source: Range<usize>,
        kind: FragmentKind,
        link: Option<SharedString>,
        /// A line may break after this atom.
        breaks_after: bool,
        /// Trailing white space, which may hang past the line's end.
        space: bool,
    }
    let mut atoms: Vec<Atom> = Vec::new();
    for piece in &paragraph.pieces {
        match piece {
            Piece::Hidden { source } => atoms.push(Atom {
                width: 0.0,
                source: source.clone(),
                kind: FragmentKind::Hidden,
                link: None,
                breaks_after: false,
                space: false,
            }),
            Piece::Box { width, height, descent, source, content, link } => atoms.push(Atom {
                width: *width,
                source: source.clone(),
                kind: FragmentKind::Box { height: *height, descent: *descent, content: content.clone() },
                link: link.clone(),
                breaks_after: true,
                space: false,
            }),
            Piece::Text { text, source, look, replaced, link } => {
                if text.is_empty() {
                    continue;
                }
                let run = look.run(text.len());
                let shaped = text_system.shape_line(text.clone(), px(look.size), &[run], None);
                let ascent = f32::from(shaped.ascent);
                let descent = f32::from(shaped.descent);
                let identity = !replaced && text.len() == source.len();
                let mut cuts = break_opportunities(text);
                cuts.push(text.len());
                let mut cursor = shaped.cursor();
                let mut from = 0;
                for cut in cuts {
                    if cut <= from {
                        continue;
                    }
                    let piece = cursor.take_until(cut);
                    let segment = &text[from..cut];
                    let piece_source = if identity { source.start + from..source.start + cut } else if from == 0 { source.clone() } else { source.end..source.end };
                    let space = segment.ends_with(char::is_whitespace);
                    atoms.push(Atom {
                        width: f32::from(piece.width()),
                        source: piece_source,
                        kind: FragmentKind::Text { shaped: piece, ascent, descent, shift: look.shift, identity },
                        link: link.clone(),
                        breaks_after: true,
                        space,
                    });
                    from = cut;
                }
                if let Some(last) = atoms.last_mut() {
                    // The piece's end is a break only if its text allows one.
                    let ends = text.ends_with(char::is_whitespace) || matches!(last.kind, FragmentKind::Text { .. }) && text.ends_with(['-', '/']);
                    last.breaks_after = ends;
                }
            }
        }
    }

    // 2. Fill lines greedily.
    let mut lines: Vec<Line> = Vec::new();
    let mut current: Vec<Fragment> = Vec::new();
    let mut x = paragraph.first_indent;
    let mut line_start = paragraph.first_indent;
    let mut pending: Vec<Atom> = Vec::new();
    let mut pending_width = 0.0f32;
    let flush_line = |current: &mut Vec<Fragment>, lines: &mut Vec<Line>| {
        lines.push(Line { y: 0.0, height: 0.0, baseline: 0.0, fragments: std::mem::take(current), source: 0..0, align_shift: 0.0 });
    };
    let limit = width.max(1.0);
    let mut place = |atom: Atom, x: &mut f32, current: &mut Vec<Fragment>| {
        current.push(Fragment { x: *x, width: atom.width, source: atom.source, kind: atom.kind, link: atom.link });
        *x += atom.width;
    };
    let total = atoms.len();
    for (index, atom) in atoms.into_iter().enumerate() {
        let breaks = atom.breaks_after || index + 1 == total;
        let space = atom.space;
        pending_width += atom.width;
        pending.push(atom);
        if !breaks {
            continue;
        }
        // The word (atoms between breaks) without its trailing space.
        let hanging = if space { pending.last().map_or(0.0, |a| kind_trailing_space(&a.kind)) } else { 0.0 };
        if x + pending_width - hanging > limit && x > line_start + 0.5 {
            flush_line(&mut current, &mut lines);
            x = paragraph.indent;
            line_start = paragraph.indent;
        }
        if x + pending_width - hanging > limit && pending.len() == 1 && matches!(pending[0].kind, FragmentKind::Text { .. }) {
            // A word wider than the line: cut it by characters.
            let atom = pending.pop().unwrap();
            for piece in split_long(atom.width, atom.source, atom.kind, atom.link, limit - x, limit - paragraph.indent) {
                if x + piece.width > limit + 0.5 && x > line_start + 0.5 {
                    flush_line(&mut current, &mut lines);
                    x = paragraph.indent;
                    line_start = paragraph.indent;
                }
                current.push(Fragment { x, ..piece });
                x += current.last().map_or(0.0, |f| f.width);
            }
        }
        for atom in pending.drain(..) {
            place(atom, &mut x, &mut current);
        }
        pending_width = 0.0;
    }
    for atom in pending.drain(..) {
        place(atom, &mut x, &mut current);
    }
    if !current.is_empty() || lines.is_empty() {
        flush_line(&mut current, &mut lines);
    }

    // 3. Heights and baselines.
    let mut y = 0.0;
    let mut previous_end = start;
    let empty = paragraph.empty_size.max(1.0);
    for line in &mut lines {
        let (mut ascent, mut descent) = (0.0f32, 0.0f32);
        let mut text_size = 0.0f32;
        for fragment in &line.fragments {
            match &fragment.kind {
                FragmentKind::Text { ascent: a, descent: d, shift, .. } => {
                    ascent = ascent.max(a + shift.max(0.0));
                    descent = descent.max(d - shift.min(0.0));
                    text_size = text_size.max(a + d);
                }
                FragmentKind::Box { height, descent: d, .. } => {
                    ascent = ascent.max(height - d);
                    descent = descent.max(*d);
                }
                FragmentKind::Hidden => {}
            }
        }
        if ascent + descent <= 0.0 {
            ascent = empty * 0.8;
            descent = empty * 0.2;
            text_size = empty;
        }
        let natural = ascent + descent;
        let leading = paragraph.leading.max(1.0);
        let height = (text_size * leading).max(natural + (leading - 1.0) * text_size * 0.5);
        let extra = height - natural;
        line.y = y;
        line.height = height;
        line.baseline = extra / 2.0 + ascent;
        let first = line.fragments.first().map_or(previous_end, |f| f.source.start);
        let last = line.fragments.iter().map(|f| f.source.end).max().unwrap_or(first);
        line.source = first..last.max(first);
        previous_end = line.source.end;
        let used = line.fragments.last().map_or(0.0, |f| f.x + f.width);
        let trailing = line.fragments.last().map_or(0.0, trailing_space_fragment);
        line.align_shift = match paragraph.align {
            TextAlign::Center => ((width - (used - trailing)) / 2.0).max(0.0),
            TextAlign::Right => (width - (used - trailing)).max(0.0),
            _ => 0.0,
        };
        y += height;
    }
    let source = lines.first().map_or(start..start, |l| l.source.start..lines.last().unwrap().source.end);
    Layout { lines, width, height: y, source }
}

fn trailing_space_fragment(fragment: &Fragment) -> f32 {
    kind_trailing_space(&fragment.kind)
}

fn kind_trailing_space(kind: &FragmentKind) -> f32 {
    if let FragmentKind::Text { shaped, .. } = kind {
        let text = shaped.text.as_ref();
        let trimmed = text.trim_end_matches(char::is_whitespace).len();
        if trimmed < text.len() {
            return f32::from(shaped.width() - shaped.x_for_index(trimmed));
        }
    }
    0.0
}

/// A word longer than the line, cut where it overflows (first piece
/// `first` wide, the rest `rest`).
fn split_long(width: f32, source: Range<usize>, kind: FragmentKind, link: Option<SharedString>, first: f32, rest: f32) -> Vec<Fragment> {
    let FragmentKind::Text { shaped, ascent, descent, shift, identity } = kind else {
        return vec![Fragment { x: 0.0, width, source, kind, link }];
    };
    let text = shaped.text.clone();
    let mut out = Vec::new();
    let mut cursor = shaped.cursor();
    let mut from = 0usize;
    let mut room = first.max(8.0);
    let mut used_x = 0.0f32;
    while from < text.len() {
        // The last character boundary that still fits.
        let mut cut = from;
        for (offset, ch) in text[from..].char_indices() {
            let end = from + offset + ch.len_utf8();
            if f32::from(shaped.x_for_index(end)) - used_x > room && cut > from {
                break;
            }
            cut = end;
        }
        let piece = cursor.take_until(cut);
        let piece_width = f32::from(piece.width());
        let piece_source = if identity { source.start + from..source.start + cut } else if from == 0 { source.clone() } else { source.end..source.end };
        out.push(Fragment {
            x: 0.0,
            width: piece_width,
            source: piece_source,
            kind: FragmentKind::Text { shaped: piece, ascent, descent, shift, identity },
            link: link.clone(),
        });
        used_x = f32::from(shaped.x_for_index(cut));
        from = cut;
        room = rest.max(8.0);
    }
    out
}

impl Layout {
    /// The text offset closest to `at` (relative to the paragraph's top left).
    pub fn offset_at(&self, at: Point<f32>) -> usize {
        let Some(line) = self.lines.iter().find(|line| at.y < line.y + line.height).or(self.lines.last()) else {
            return self.source.start;
        };
        line_offset_at(line, at.x - line.align_shift)
    }

    /// The link under `at`, if any.
    pub fn link_at(&self, at: Point<f32>) -> Option<SharedString> {
        let line = self.lines.iter().find(|line| at.y >= line.y && at.y < line.y + line.height)?;
        let x = at.x - line.align_shift;
        line.fragments.iter().find(|f| x >= f.x && x < f.x + f.width).and_then(|f| f.link.clone())
    }

    /// Where the caret for `offset` goes. `prefer_next` puts an offset at a
    /// line break at the start of the next line.
    pub fn caret(&self, offset: usize, prefer_next: bool) -> Caret {
        let mut chosen = None;
        for (index, line) in self.lines.iter().enumerate() {
            let contains = offset >= line.source.start && offset <= line.source.end;
            if contains {
                chosen = Some(index);
                if !(prefer_next && offset == line.source.end && index + 1 < self.lines.len()) {
                    break;
                }
            }
        }
        let index = chosen.unwrap_or(if offset < self.source.start { 0 } else { self.lines.len().saturating_sub(1) });
        let Some(line) = self.lines.get(index) else {
            return Caret { x: 0.0, y: 0.0, height: 16.0, line: 0 };
        };
        Caret { x: line_x_for(line, offset) + line.align_shift, y: line.y, height: line.height, line: index }
    }
}

fn line_offset_at(line: &Line, x: f32) -> usize {
    let mut best = line.source.start;
    let mut best_distance = f32::MAX;
    for fragment in &line.fragments {
        match &fragment.kind {
            FragmentKind::Text { shaped, identity: true, .. } => {
                if x >= fragment.x && x <= fragment.x + fragment.width {
                    let index = shaped.closest_index_for_x(px(x - fragment.x));
                    return fragment.source.start + index;
                }
                for (edge, offset) in [(fragment.x, fragment.source.start), (fragment.x + fragment.width, fragment.source.end)] {
                    let distance = (x - edge).abs();
                    if distance < best_distance {
                        best_distance = distance;
                        best = offset;
                    }
                }
            }
            FragmentKind::Hidden => {}
            _ => {
                let mid = fragment.x + fragment.width / 2.0;
                if x >= fragment.x && x <= fragment.x + fragment.width {
                    return if x < mid { fragment.source.start } else { fragment.source.end };
                }
                for (edge, offset) in [(fragment.x, fragment.source.start), (fragment.x + fragment.width, fragment.source.end)] {
                    let distance = (x - edge).abs();
                    if distance < best_distance {
                        best_distance = distance;
                        best = offset;
                    }
                }
            }
        }
    }
    best
}

fn line_x_for(line: &Line, offset: usize) -> f32 {
    let mut x = line.fragments.first().map_or(0.0, |f| f.x);
    for fragment in &line.fragments {
        if offset < fragment.source.start {
            break;
        }
        match &fragment.kind {
            FragmentKind::Text { shaped, identity: true, .. } if offset <= fragment.source.end => {
                let index = (offset - fragment.source.start).min(shaped.text.len());
                // Prefer the end of a visible fragment over a hidden one after it.
                return fragment.x + f32::from(shaped.x_for_index(index));
            }
            _ if offset >= fragment.source.end => x = fragment.x + fragment.width,
            _ => return fragment.x,
        }
    }
    x
}

/// Paint `layout` with its top left at `origin`. `clip` limits painting to
/// the lines that show.
pub fn paint(layout: &Layout, origin: Point<Pixels>, clip: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    for line in &layout.lines {
        let top = origin.y + px(line.y);
        if top > clip.bottom() || top + px(line.height) < clip.top() {
            continue;
        }
        let baseline = top + px(line.baseline);
        for fragment in &line.fragments {
            let left = origin.x + px(fragment.x + line.align_shift);
            match &fragment.kind {
                FragmentKind::Text { shaped, ascent, descent, shift, .. } => {
                    let y = baseline - px(*ascent) - px(*shift);
                    let _ = shaped.paint_background(point(left, y), px(ascent + descent), TextAlign::Left, None, window, cx);
                    let _ = shaped.paint(point(left, y), px(ascent + descent), TextAlign::Left, None, window, cx);
                }
                FragmentKind::Box { height, descent, content } => {
                    let bounds = Bounds::new(point(left, baseline - px(height - descent)), size(px(fragment.width), px(*height)));
                    paint_box(content, bounds, window);
                }
                FragmentKind::Hidden => {}
            }
        }
    }
}

pub fn paint_box(content: &BoxContent, bounds: Bounds<Pixels>, window: &mut Window) {
    match content {
        BoxContent::Image(Some(image)) => {
            let _ = window.paint_image(bounds, bounds, Default::default(), image.clone(), 0, false);
        }
        BoxContent::Bullet(color) => {
            let d = (bounds.size.width.min(bounds.size.height) * 0.32).max(px(4.0));
            let center = bounds.center();
            window.paint_quad(gpui::fill(Bounds::new(point(center.x - d / 2.0, center.y - d / 2.0), size(d, d)), *color).corner_radii(d / 2.0));
        }
        BoxContent::Task { done, color } => {
            let d = bounds.size.width.min(bounds.size.height) * 0.78;
            let center = bounds.center();
            let square = Bounds::new(point(center.x - d / 2.0, center.y - d / 2.0), size(d, d));
            if *done {
                window.paint_quad(gpui::fill(square, *color).corner_radii(d * 0.25));
                let path = check_path(square);
                if let Some(path) = path {
                    window.paint_path(path, gpui::white());
                }
            } else {
                window.paint_quad(gpui::outline(square, *color, gpui::BorderStyle::Solid).corner_radii(d * 0.25));
            }
        }
        BoxContent::Image(None) | BoxContent::Empty => {}
    }
}

fn check_path(square: Bounds<Pixels>) -> Option<gpui::Path> {
    let w = square.size.width;
    let o = square.origin;
    let mut builder = gpui::PathBuilder::stroke(w * 0.12);
    builder.move_to(point(o.x + w * 0.24, o.y + w * 0.52));
    builder.line_to(point(o.x + w * 0.43, o.y + w * 0.70));
    builder.line_to(point(o.x + w * 0.77, o.y + w * 0.32));
    builder.build().ok()
}

/// Rectangles covering the text between `range` on each line (selection,
/// find highlights).
pub fn range_rects(layout: &Layout, range: Range<usize>) -> Vec<(f32, f32, f32, f32)> {
    let mut out = Vec::new();
    if range.is_empty() {
        return out;
    }
    for line in &layout.lines {
        let start = range.start.max(line.source.start);
        let end = range.end.min(line.source.end);
        if start > end || (start == end && !(range.start <= line.source.start && range.end > line.source.end)) {
            continue;
        }
        let x0 = line_x_for(line, start) + line.align_shift;
        let mut x1 = line_x_for(line, end) + line.align_shift;
        if range.end > line.source.end {
            // The selection runs on past this line: show its end.
            x1 = x1.max(x0) + 6.0;
        }
        if x1 > x0 {
            out.push((x0, line.y, x1 - x0, line.height));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn break_opportunities_follow_spaces() {
        assert_eq!(super::break_opportunities("one two three"), vec![4, 8]);
        assert!(super::break_opportunities("word").is_empty());
    }
}
