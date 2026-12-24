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
    /// A rounded pill behind the run (a tag badge).
    pub chip: Option<Chip>,
    /// Inline code's bordered pill: its fill and edge.
    pub pill: Option<(Hsla, Hsla)>,
}

/// A pill behind a run: its fill, and the room left and right of the words.
/// The room is drawn, not typed, so copying a tag gives the tag alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chip {
    pub fill: Hsla,
    pub pad: f32,
    /// The zoom, for the pill's own reach and row gap.
    pub scale: f32,
}

/// How far a pill reaches above and below its text, together (GTK's 2 px).
const CHIP_REACH: f32 = 4.0;
/// The room kept between wrapped rows of pills (GTK's `row_spacing`).
const CHIP_ROW_GAP: f32 = 6.0;

fn chip_pad(chip: &Option<Chip>) -> f32 {
    chip.map_or(0.0, |chip| chip.pad)
}

/// A line's height and baseline with room for its tallest pill.
fn clear_pills(height: f32, baseline: f32, pill: f32) -> (f32, f32) {
    if pill <= 0.0 {
        return (height, baseline);
    }
    let extra = (pill + CHIP_ROW_GAP - height).max(0.0);
    (height + extra, baseline + extra / 2.0)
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
            chip: None,
            pill: None,
        }
    }

    pub fn font(&self) -> Font {
        thread_local! {
            static FALLBACKS: gpui::FontFallbacks = gpui::FontFallbacks::from_fonts(vec![
                crate::fonts::SANS.into(), crate::fonts::EMOJI.into(),
                // Maths and symbol faces, where the system has them.
                "Noto Sans Math".into(), "STIX Two Math".into(), "Noto Sans Symbols".into(),
                "Noto Sans Symbols 2".into(), "DejaVu Sans".into(),
            ]);
            // Manrope's `liga` turns "(c)" into ©, "->" into → and "--" into
            // a dash, which changes what notes say (GTK's body tag sets
            // `liga 0`). One shared list: fonts are built for every run.
            static NO_LIGATURES: gpui::FontFeatures = gpui::FontFeatures(std::sync::Arc::new(vec![("liga".into(), 0)]));
        }
        Font {
            family: self.family.clone(),
            features: NO_LIGATURES.with(Clone::clone),
            fallbacks: Some(FALLBACKS.with(Clone::clone)),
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
    /// A list bullet at a list depth (1 = top level): GTK's `•`, `◦`, `▪`
    /// (`bullet_shape`).
    Bullet(Hsla, u8),
    /// A task box, ticked or not.
    Task { done: bool, color: Hsla },
    /// A section's fold caret, as on a code block's header: down when open,
    /// else along the line.
    Fold { open: bool, color: Hsla },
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
    /// A label column: past the first piece the line goes on at least this
    /// far in, so the values of label rows line up (the properties card).
    pub label: f32,
    /// This many leading pieces are a list marker: it hangs left of
    /// `indent`, where the text and its wrapped lines start (0: none).
    pub hang: usize,
}

/// A laid-out fragment: text or a box at `x` on its line.
#[derive(Clone)]
pub struct Fragment {
    pub x: f32,
    pub width: f32,
    pub source: Range<usize>,
    pub kind: FragmentKind,
    pub link: Option<SharedString>,
    /// Its bidi embedding level: odd reads from the right. Fragments stay
    /// in reading order on their line; only `x` follows the visual order.
    pub level: u8,
}

#[derive(Clone)]
pub enum FragmentKind {
    /// `rules` are an underline and strike line drawn by hand: a
    /// right-to-left word's glyphs are in visual order, where the shaper's
    /// own decoration lands in the wrong place.
    Text { shaped: ShapedLine, ascent: f32, descent: f32, shift: f32, identity: bool, rules: Option<Rules>, chip: Option<Chip>, pill: Option<(Hsla, Hsla)> },
    Box { height: f32, descent: f32, content: BoxContent },
    Hidden,
}

#[derive(Clone, Copy)]
pub struct Rules {
    pub color: Hsla,
    pub underline: bool,
    pub strike: bool,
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
    /// The paragraph reads from the right.
    pub rtl: bool,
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

/// Each cut includes whether wrapping is allowed after it. Keep trailing
/// spaces on the visual left of RTL words without adding a break before them.
fn shaping_cuts(text: &str, rtl: bool) -> impl Iterator<Item = (usize, bool)> + '_ {
    let mut last = 0;
    unicode_linebreak::linebreaks(text).flat_map(move |(cut, _)| {
        let space = if rtl {
            let end = last + text[last..cut].trim_end().len();
            (end > last && end < cut).then_some((end, false))
        } else { None };
        last = cut;
        // A dash stays on the line of the word before it (GTK's `dash_glue`).
        let breaks = !text[cut..].starts_with(['\u{2013}', '\u{2014}']);
        space.into_iter().chain(std::iter::once((cut, breaks)))
    })
}

pub(crate) fn starts_right_to_left<'a>(pieces: impl IntoIterator<Item = &'a str>) -> bool {
    pieces.into_iter().flat_map(str::chars).find(|c| c.is_alphabetic()).is_some_and(right_to_left_char)
}

/// Whether the paragraph reads from the right: its first letter does.
pub(crate) fn paragraph_rtl(paragraph: &Paragraph) -> bool {
    starts_right_to_left(paragraph.pieces.iter().filter_map(|piece| match piece {
        Piece::Text { text, .. } => Some(text.as_ref()),
        _ => None,
    }))
}

fn has_right_to_left(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(right_to_left_char)
}

/// Cut `cuts` again wherever the bidi level changes, so that every shaped
/// segment reads one way. No line may break at the added cuts.
fn cut_at_levels(cuts: Vec<(usize, bool)>, levels: &[u8]) -> Vec<(usize, bool)> {
    let mut out = Vec::with_capacity(cuts.len());
    let mut from = 0;
    for (cut, breaks) in cuts {
        out.extend((from + 1..cut).filter(|&at| levels[at] != levels[at - 1]).map(|at| (at, false)));
        out.push((cut, breaks));
        from = cut;
    }
    out
}

/// Move one line's fragments, laid from the left in reading order, into
/// visual order (UAX #9 rule L2). A gap (the label column) stays a boundary;
/// a right-to-left paragraph reads from the right edge, `mirror`.
fn reorder_line(fragments: &mut [Fragment], rtl: bool, mirror: f32) {
    let mut start = 0;
    while start < fragments.len() {
        let mut end = start + 1;
        while end < fragments.len() && fragments[end].x - (fragments[end - 1].x + fragments[end - 1].width) < 0.01 {
            end += 1;
        }
        let segment = &mut fragments[start..end];
        let left = segment[0].x;
        let right = segment[segment.len() - 1].x + segment[segment.len() - 1].width;
        let mut x = if rtl { mirror - right } else { left };
        let levels: Vec<u8> = segment.iter().map(|f| f.level).collect();
        for index in crate::bidi::visual_order(&levels) {
            segment[index].x = x;
            x += segment[index].width;
        }
        start = end;
    }
}

fn right_to_left_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// A letter's or digit's direction: `Some(true)` right to left.
fn strong_char(c: char) -> Option<bool> {
    (c.is_alphanumeric()).then(|| right_to_left_char(c))
}

/// The direction of text's first letter or digit, if it has one.
pub(crate) fn strong_direction(text: &str) -> Option<bool> {
    text.chars().find_map(strong_char)
}

/// Brackets turned round, as they show in right-to-left text.
fn mirror_brackets(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '(' => ')',
            ')' => '(',
            '[' => ']',
            ']' => '[',
            '{' => '}',
            '}' => '{',
            '<' => '>',
            '>' => '<',
            c => c,
        })
        .collect()
}

/// How wide a label paragraph's label (its first piece) is, with the gap
/// after it: label rows share the widest, as a grid's column.
pub fn label_width(paragraph: &Paragraph, window: &mut Window) -> f32 {
    let Some(Piece::Text { text, look, .. }) = paragraph.pieces.first() else { return 0.0 };
    let text = if text.len() > 512 { SharedString::from(text[..text.floor_char_boundary(512)].to_owned()) } else { text.clone() };
    let run = look.run(text.len());
    let shaped = window.text_system().shape_line(text, px(look.size), &[run], None);
    f32::from(shaped.width) + 0.45 * look.size
}

/// The width that never wraps a line (Source with "Wrap lines" off).
pub const UNWRAPPED: f32 = 1.0e6;

pub fn layout(paragraph: &Paragraph, width: f32, start: usize, window: &mut Window) -> Layout {
    let short = crate::long::shortened(paragraph);
    let paragraph = short.as_ref().unwrap_or(paragraph);
    let text_system = window.text_system().clone();
    // Text that reads both ways: the paragraph in reading order, each
    // piece's place in it and every byte's bidi level.
    let rtl = paragraph_rtl(paragraph);
    let base = u8::from(rtl);
    let bidi = rtl || paragraph.pieces.iter().any(|piece| matches!(piece, Piece::Text { text, .. } if crate::bidi::needed(text)));
    let mut whole = String::new();
    let mut piece_at = Vec::new();
    if bidi {
        piece_at.reserve(paragraph.pieces.len());
        for piece in &paragraph.pieces {
            piece_at.push(whole.len());
            match piece {
                Piece::Text { text, .. } => whole.push_str(text),
                Piece::Box { .. } => whole.push('\u{FFFC}'),
                Piece::Hidden { .. } => {}
            }
        }
    }
    let levels = if bidi { crate::bidi::levels(&whole, rtl) } else { Vec::new() };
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
        /// Bidi embedding level.
        level: u8,
    }
    let mut atoms: Vec<Atom> = Vec::new();
    // How many atoms the label (the first piece) became.
    let mut label_atoms = 0;
    // How many atoms the hanging marker became.
    let mut hang_atoms = 0;
    for (piece_index, piece) in paragraph.pieces.iter().enumerate() {
        if piece_index == paragraph.hang {
            hang_atoms = atoms.len();
        }
        if piece_index == 1 && paragraph.label > 0.0 {
            label_atoms = atoms.len();
            if let Some(last) = atoms.last_mut() {
                last.breaks_after = true;
            }
        }
        match piece {
            Piece::Hidden { source } => atoms.push(Atom {
                width: 0.0,
                source: source.clone(),
                kind: FragmentKind::Hidden,
                link: None,
                breaks_after: false,
                space: false,
                level: base,
            }),
            Piece::Box { width, height, descent, source, content, link } => atoms.push(Atom {
                width: *width,
                source: source.clone(),
                kind: FragmentKind::Box { height: *height, descent: *descent, content: content.clone() },
                link: link.clone(),
                breaks_after: true,
                space: false,
                level: piece_at.get(piece_index).and_then(|&at| levels.get(at)).copied().unwrap_or(base),
            }),
            Piece::Text { text, source, look, replaced, link } => {
                if text.is_empty() {
                    continue;
                }
                let identity = !replaced && text.len() == source.len();
                let own: &[u8] = if bidi { &levels[piece_at[piece_index]..piece_at[piece_index] + text.len()] } else { &[] };
                let alone = bidi && (rtl || crate::bidi::needed(text) || own.iter().any(|&level| level != 0));
                // A pill is one word: it never breaks inside.
                let cuts: Vec<(usize, bool)> = if look.chip.is_some() {
                    vec![(text.len(), true)]
                } else {
                    let cuts = shaping_cuts(text, alone).collect();
                    if alone { cut_at_levels(cuts, own) } else { cuts }
                };
                // A right-to-left word's glyphs come out in visual order, which
                // can't be cut by byte, so there each word is shaped alone.
                let shaped = (!alone).then(|| {
                    let run = look.run(text.len());
                    text_system.shape_line(text.clone(), px(look.size), &[run], None)
                });
                let mut cursor = shaped.as_ref().map(|shaped| shaped.cursor());
                let mut from = 0;
                for (cut, breaks_after) in cuts {
                    let mut segment = std::borrow::Cow::Borrowed(&text[from..cut]);
                    let level = own.get(from).copied().unwrap_or(0);
                    // Shaped alone, marks without a right-to-left letter are
                    // not turned by the shaper.
                    if level % 2 == 1 && !has_right_to_left(&segment) {
                        segment = std::borrow::Cow::Owned(mirror_brackets(&segment));
                    }
                    let rules = (alone && (look.underline || look.strike)).then_some(Rules { color: look.color, underline: look.underline, strike: look.strike });
                    let piece = match &mut cursor {
                        Some(cursor) => cursor.take_until(cut),
                        None => {
                            let mut run = look.run(segment.len());
                            run.underline = None;
                            run.strikethrough = None;
                            text_system.shape_line(SharedString::from(segment.to_string()), px(look.size), &[run], None)
                        }
                    };
                    let ascent = f32::from(piece.ascent);
                    let descent = f32::from(piece.descent);
                    let piece_source = if identity { source.start + from..source.start + cut } else if from == 0 { source.clone() } else { source.end..source.end };
                    let space = segment.ends_with(char::is_whitespace);
                    atoms.push(Atom {
                        width: f32::from(piece.width()) + 2.0 * chip_pad(&look.chip),
                        source: piece_source,
                        kind: FragmentKind::Text { shaped: piece, ascent, descent, shift: look.shift, identity, rules, chip: look.chip, pill: look.pill },
                        link: link.clone(),
                        breaks_after,
                        space,
                        level,
                    });
                    from = cut;
                }
                if let Some(last) = atoms.last_mut() {
                    // The piece's end is a break only if its text allows one.
                    let ends = look.chip.is_some() || text.ends_with(char::is_whitespace) || matches!(last.kind, FragmentKind::Text { .. }) && text.ends_with(['-', '/']);
                    last.breaks_after = ends;
                }
            }
        }
    }

    // 2. Fill lines greedily.
    let mut lines: Vec<Line> = Vec::new();
    let mut current: Vec<Fragment> = Vec::new();
    let (first_indent, indent) = if paragraph.hang == 0 {
        (paragraph.first_indent, paragraph.indent)
    } else {
        if paragraph.hang >= paragraph.pieces.len() {
            hang_atoms = atoms.len();
        }
        let marker: f32 = atoms[..hang_atoms].iter().map(|atom| atom.width).sum();
        let (first, wrapped) = crate::hang::hanging(f64::from(paragraph.indent), f64::from(marker));
        (first as f32, wrapped as f32)
    };
    let mut x = first_indent;
    let mut line_start = first_indent;
    let mut pending: Vec<Atom> = Vec::new();
    let mut pending_width = 0.0f32;
    let flush_line = |current: &mut Vec<Fragment>, lines: &mut Vec<Line>| {
        // Kept as long as the page: at the length it has.
        current.shrink_to_fit();
        lines.push(Line { y: 0.0, height: 0.0, baseline: 0.0, fragments: std::mem::take(current), source: 0..0, align_shift: 0.0 });
    };
    let limit = width.max(1.0);
    let place = |atom: Atom, x: &mut f32, current: &mut Vec<Fragment>| {
        current.push(Fragment { x: *x, width: atom.width, source: atom.source, kind: atom.kind, link: atom.link, level: atom.level });
        *x += atom.width;
    };
    let total = atoms.len();
    let mut placed = 0;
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
            x = indent;
            line_start = indent;
        }
        if x + pending_width - hanging > limit && pending.len() == 1 && matches!(pending[0].kind, FragmentKind::Text { .. }) {
            // A word wider than the line: cut it by characters.
            let atom = pending.pop().unwrap();
            let level = atom.level;
            for piece in split_long(atom.width, atom.source, atom.kind, atom.link, limit - x, limit - indent) {
                if x + piece.width > limit + 0.5 && x > line_start + 0.5 {
                    flush_line(&mut current, &mut lines);
                    x = indent;
                    line_start = indent;
                }
                current.push(Fragment { x, level, ..piece });
                x += current.last().map_or(0.0, |f| f.width);
            }
        }
        // A run of touching pieces (a long line of code, coloured part by
        // part) wider than a whole line is cut the same way.
        let cut = pending_width - hanging > limit - indent + 0.5;
        for mut atom in pending.drain(..) {
            if cut && matches!(atom.kind, FragmentKind::Text { .. }) && x + atom.width - if atom.space { kind_trailing_space(&atom.kind) } else { 0.0 } > limit + 0.5 {
                let level = atom.level;
                placed += 1;
                for piece in split_long(atom.width, atom.source, atom.kind, atom.link, limit - x, limit - indent) {
                    if x + piece.width > limit + 0.5 && x > line_start + 0.5 {
                        flush_line(&mut current, &mut lines);
                        x = indent;
                        line_start = indent;
                    }
                    current.push(Fragment { x, level, ..piece });
                    x += current.last().map_or(0.0, |f| f.width);
                }
                continue;
            }
            // An indivisible inline formula must stay inside its table cell.
            if let FragmentKind::Box { height, descent, .. } = &mut atom.kind {
                let available = (limit - x).max(1.0);
                if atom.width > available {
                    let ratio = available / atom.width;
                    *height *= ratio;
                    *descent *= ratio;
                    atom.width = available;
                }
            }
            place(atom, &mut x, &mut current);
            placed += 1;
            if placed == label_atoms {
                x = x.max(paragraph.label);
            }
        }
        pending_width = 0.0;
    }
    for atom in pending.drain(..) {
        place(atom, &mut x, &mut current);
    }
    if !current.is_empty() || lines.is_empty() {
        flush_line(&mut current, &mut lines);
    }
    if bidi {
        for line in &mut lines {
            // Hidden markers go with what is before them; white space at a
            // line's end reads as the paragraph does (rule L1).
            let mut previous = base;
            for fragment in &mut line.fragments {
                if matches!(fragment.kind, FragmentKind::Hidden) {
                    fragment.level = previous;
                }
                previous = fragment.level;
            }
            for fragment in line.fragments.iter_mut().rev() {
                match &fragment.kind {
                    FragmentKind::Hidden => {}
                    FragmentKind::Text { shaped, .. } if shaped.text.trim().is_empty() => {}
                    _ => break,
                }
                fragment.level = base;
            }
            // Unwrapped, a line is mirrored in its own width.
            let mirror = if width >= UNWRAPPED { line.fragments.last().map_or(0.0, |f| f.x + f.width) } else { width };
            reorder_line(&mut line.fragments, rtl, mirror);
        }
    }

    // 3. Heights and baselines.
    let mut y = 0.0;
    let mut previous_end = start;
    let empty = paragraph.empty_size.max(1.0);
    for line in &mut lines {
        let mut ink = LineInk::default();
        let mut pill = 0.0f32;
        for fragment in &line.fragments {
            match &fragment.kind {
                FragmentKind::Text { shaped, ascent, descent, shift, chip, .. } => {
                    ink.text(*ascent, *descent, *shift, f32::from(shaped.font_size));
                    if chip.is_some() {
                        let scale = chip.map_or(1.0, |chip| chip.scale);
                        // `clear_pills` adds the gap at 100 %; top it up.
                        pill = pill.max(ascent + descent + CHIP_REACH * scale + CHIP_ROW_GAP * (scale - 1.0));
                    }
                }
                FragmentKind::Box { height, descent, .. } => ink.inline(*height, *descent),
                FragmentKind::Hidden => {}
            }
        }
        let (height, baseline) = ink.metrics(empty, paragraph.leading);
        let (height, baseline) = clear_pills(height, baseline, pill);
        line.y = y;
        line.height = height;
        line.baseline = baseline;
        let first = line.fragments.first().map_or(previous_end, |f| f.source.start);
        let last = line.fragments.iter().map(|f| f.source.end).max().unwrap_or(first);
        line.source = first..last.max(first);
        previous_end = line.source.end;
        let used = line.fragments.iter().map(|f| f.x + f.width).fold(0.0, f32::max);
        let trailing = line.fragments.last().filter(|f| f.level == base).map_or(0.0, trailing_space_fragment);
        line.align_shift = if rtl {
            // Mirrored lines already hug the right; centring moves them back.
            let left = line.fragments.iter().map(|f| f.x).fold(width, f32::min);
            match paragraph.align {
                TextAlign::Center => -(left / 2.0).max(0.0),
                _ => 0.0,
            }
        } else {
            match paragraph.align {
            TextAlign::Center => ((width - (used - trailing)) / 2.0).max(0.0),
            TextAlign::Right => (width - (used - trailing)).max(0.0),
            _ => 0.0,
            }
        };
        y += height;
    }
    let source = lines.first().map_or(start..start, |l| l.source.start..lines.last().unwrap().source.end);
    Layout { lines, width, height: y, source, rtl }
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
    let FragmentKind::Text { shaped, ascent, descent, shift, identity, rules, chip, pill } = kind else {
        return vec![Fragment { x: 0.0, width, source, kind, link, level: 0 }];
    };
    let text = shaped.text.clone();
    let mut out = Vec::new();
    let mut cursor = shaped.cursor();
    let mut from = 0usize;
    let mut room = first.max(8.0);
    let mut used_x = 0.0f32;
    // Glyphs in the order of their bytes are passed once: looking each
    // letter up from the start takes a long word's length squared.
    let glyphs = glyphs(&shaped);
    let ordered = glyphs.is_sorted_by_key(|glyph| glyph.1);
    let end_x = f32::from(shaped.width());
    let mut next = 0usize;
    while from < text.len() {
        // The last character boundary that still fits.
        let mut cut = from;
        for (offset, ch) in text[from..].char_indices() {
            let end = from + offset + ch.len_utf8();
            let x = if ordered {
                while glyphs.get(next).is_some_and(|glyph| glyph.1 < end) { next += 1; }
                glyphs.get(next).map_or(end_x, |glyph| glyph.0)
            } else {
                f32::from(shaped.x_for_index(end))
            };
            if x - used_x > room && cut > from {
                break;
            }
            cut = end;
        }
        let piece = cursor.take_until(cut);
        let piece_width = f32::from(piece.width());
        // A pill too long for the line gives up its padding.
        let chip = chip.map(|chip| Chip { pad: 0.0, ..chip });
        let piece_source = if identity { source.start + from..source.start + cut } else if from == 0 { source.clone() } else { source.end..source.end };
        out.push(Fragment {
            x: 0.0,
            width: piece_width,
            source: piece_source,
            kind: FragmentKind::Text { shaped: piece, ascent, descent, shift, identity, rules, chip, pill },
            link: link.clone(),
            level: 0,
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

    /// The task box under `at` (relative to the paragraph's top left):
    /// where the box's own text starts, and whether it is ticked. The box's
    /// whole column on its line counts, as GTK's box glyph and the gap after
    /// it do in Read.
    pub fn task_at(&self, at: Point<f32>) -> Option<(usize, bool)> {
        let line = self.lines.iter().find(|line| at.y >= line.y && at.y < line.y + line.height)?;
        let x = at.x - line.align_shift;
        line.fragments.iter().find_map(|f| match &f.kind {
            FragmentKind::Box { content: BoxContent::Task { done, .. }, .. } if x >= f.x && x < f.x + f.width => Some((f.source.start, *done)),
            _ => None,
        })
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

impl Fragment {
    fn right_to_left(&self) -> bool {
        self.level % 2 == 1
    }

    /// The x where its text starts and ends, in reading order.
    fn edges(&self) -> (f32, f32) {
        let (left, right) = (self.x, self.x + self.width);
        if self.right_to_left() { (right, left) } else { (left, right) }
    }
}

/// A shaped line's glyphs as (x, byte index), left to right.
fn glyphs(shaped: &ShapedLine) -> Vec<(f32, usize)> {
    shaped.runs.iter().flat_map(|run| run.glyphs.iter().map(|glyph| (f32::from(glyph.position.x), glyph.index))).collect()
}

/// The x of byte `index` in words reading from the right. Shaped as such,
/// their glyphs run backwards and the text before `index` is to its right;
/// marks the shaper left in order are mirrored.
fn right_to_left_x(glyphs: &[(f32, usize)], width: f32, index: usize) -> f32 {
    let backwards = glyphs.first().zip(glyphs.last()).is_some_and(|(first, last)| first.1 > last.1);
    if backwards {
        glyphs.iter().filter(|glyph| glyph.1 < index).map(|glyph| glyph.0).fold(width, f32::min)
    } else {
        width - glyphs.iter().find(|glyph| glyph.1 >= index).map_or(width, |glyph| glyph.0)
    }
}

/// The x of byte `index` of a text fragment's words, from their left.
fn x_in(shaped: &ShapedLine, right_to_left: bool, index: usize) -> f32 {
    if right_to_left {
        right_to_left_x(&glyphs(shaped), f32::from(shaped.width()), index)
    } else {
        f32::from(shaped.x_for_index(index))
    }
}

/// The byte index nearest `x` in a text fragment's words.
fn index_in(shaped: &ShapedLine, right_to_left: bool, x: f32) -> usize {
    if !right_to_left {
        return shaped.closest_index_for_x(px(x));
    }
    let (glyphs, width) = (glyphs(shaped), f32::from(shaped.width()));
    let ends = shaped.text.char_indices().map(|(at, _)| at).chain(std::iter::once(shaped.text.len()));
    ends.min_by(|&a, &b| (right_to_left_x(&glyphs, width, a) - x).abs().total_cmp(&(right_to_left_x(&glyphs, width, b) - x).abs())).unwrap_or(0)
}

fn line_offset_at(line: &Line, x: f32) -> usize {
    let mut best = line.source.start;
    let mut best_distance = f32::MAX;
    for fragment in &line.fragments {
        let (from, to) = fragment.edges();
        match &fragment.kind {
            FragmentKind::Text { shaped, identity: true, .. } => {
                if x >= fragment.x && x <= fragment.x + fragment.width {
                    let index = index_in(shaped, fragment.right_to_left(), x - fragment.x - text_inset(&fragment.kind));
                    return fragment.source.start + index;
                }
            }
            FragmentKind::Hidden => continue,
            _ => {
                if x >= fragment.x && x <= fragment.x + fragment.width {
                    return if (x - from).abs() < (x - to).abs() { fragment.source.start } else { fragment.source.end };
                }
            }
        }
        for (edge, offset) in [(from, fragment.source.start), (to, fragment.source.end)] {
            let distance = (x - edge).abs();
            if distance < best_distance {
                best_distance = distance;
                best = offset;
            }
        }
    }
    best
}

/// How far a fragment's words start inside it (a pill's padding).
pub(crate) fn text_inset(kind: &FragmentKind) -> f32 {
    match kind {
        FragmentKind::Text { chip, .. } => chip_pad(chip),
        _ => 0.0,
    }
}

fn line_x_for(line: &Line, offset: usize) -> f32 {
    let mut x = line.fragments.first().map_or(0.0, |f| f.edges().0);
    for fragment in &line.fragments {
        if offset < fragment.source.start {
            break;
        }
        match &fragment.kind {
            FragmentKind::Text { shaped, identity: true, .. } if offset <= fragment.source.end => {
                let index = (offset - fragment.source.start).min(shaped.text.len());
                // Prefer the end of a visible fragment over a hidden one after it.
                return fragment.x + text_inset(&fragment.kind) + x_in(shaped, fragment.right_to_left(), index);
            }
            _ if offset >= fragment.source.end => x = fragment.edges().1,
            _ => return fragment.edges().0,
        }
    }
    x
}

/// Paint `layout` with its top left at `origin`. `clip` limits painting to
/// the lines that show.
pub fn paint(layout: &Layout, origin: Point<Pixels>, clip: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    paint_marked(layout, origin, clip, window, cx, |_| {});
}

/// `paint` with `marks` between the grounds (code pills, chips, run
/// backgrounds) and the ink, so a Find wash shows on any of them.
pub fn paint_marked(layout: &Layout, origin: Point<Pixels>, clip: Bounds<Pixels>, window: &mut Window, cx: &mut App, marks: impl FnOnce(&mut Window)) {
    let hidden = |line: &Line| {
        let top = origin.y + px(line.y);
        top > clip.bottom() || top + px(line.height) < clip.top()
    };
    for line in &layout.lines {
        let top = origin.y + px(line.y);
        if hidden(line) {
            continue;
        }
        let baseline = top + px(line.baseline);
        // Inline code's pills go behind the whole run (GTK's `draw_code_pills`).
        let spans = line.fragments.iter().filter_map(|fragment| match &fragment.kind {
            FragmentKind::Text { shaped, ascent, descent, shift, pill: Some(colors), .. } => {
                let x = fragment.x + line.align_shift;
                Some((x, x + fragment.width, (f32::from(shaped.font_size), (ascent + descent) / 2.0 - ascent - shift, *colors)))
            }
            _ => None,
        });
        for (from, to, (size_px, middle, (fill, edge))) in merge_spans(spans) {
            let height = 1.6 * size_px;
            let pill = Bounds::new(point(origin.x + px(from - 3.0), baseline + px(middle - height / 2.0)), size(px(to - from + 6.0), px(height)));
            window.paint_quad(gpui::fill(pill, fill).corner_radii(px(5.0)).border_widths(px(1.0)).border_color(edge));
        }
        for fragment in &line.fragments {
            let left = origin.x + px(fragment.x + line.align_shift);
            if let FragmentKind::Text { shaped, ascent, descent, shift, chip, .. } = &fragment.kind {
                let y = baseline - px(*ascent) - px(*shift);
                if let Some(chip) = chip {
                    let reach = CHIP_REACH * chip.scale;
                    let height = ascent + descent + reach;
                    let pill = Bounds::new(point(left, y - px(reach / 2.0)), size(px(fragment.width), px(height)));
                    window.paint_quad(gpui::fill(pill, chip.fill).corner_radii(px(height / 2.0)));
                }
                let left = left + px(chip_pad(chip));
                let _ = shaped.paint_background(point(left, y), px(ascent + descent), TextAlign::Left, None, window, cx);
            }
        }
    }
    marks(window);
    for line in &layout.lines {
        if hidden(line) {
            continue;
        }
        let baseline = origin.y + px(line.y) + px(line.baseline);
        for fragment in &line.fragments {
            let left = origin.x + px(fragment.x + line.align_shift);
            match &fragment.kind {
                FragmentKind::Text { shaped, ascent, descent, shift, rules, chip, .. } => {
                    let y = baseline - px(*ascent) - px(*shift);
                    let left = left + px(chip_pad(chip));
                    let _ = shaped.paint(point(left, y), px(ascent + descent), TextAlign::Left, None, window, cx);
                    if let Some(rules) = rules.filter(|_| !shaped.text.trim().is_empty()) {
                        // Right-to-left words carry no trailing space.
                        let ink = fragment.width;
                        let start = left;
                        let baseline = baseline - px(*shift);
                        if rules.underline {
                            window.paint_quad(gpui::fill(Bounds::new(point(start, baseline + px(descent * 0.35)), size(px(ink), px(1.0))), rules.color));
                        }
                        if rules.strike {
                            window.paint_quad(gpui::fill(Bounds::new(point(start, baseline - px(ascent * 0.3)), size(px(ink), px(1.0))), rules.color));
                        }
                    }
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

/// Join touching spans that look alike (either way round, as mirrored
/// right-to-left lines place them).
fn merge_spans<T: PartialEq>(spans: impl Iterator<Item = (f32, f32, T)>) -> Vec<(f32, f32, T)> {
    let mut out: Vec<(f32, f32, T)> = Vec::new();
    for (from, to, look) in spans {
        match out.last_mut() {
            Some((start, end, last)) if *last == look && from <= *end + 0.5 && to >= *start - 0.5 => {
                *start = start.min(from);
                *end = end.max(to);
            }
            _ => out.push((from, to, look)),
        }
    }
    out
}

#[test]
fn touching_code_words_share_one_pill() {
    let spans = [(0.0, 10.0, 1), (10.0, 20.0, 1), (30.0, 40.0, 1), (20.0, 30.0, 1), (40.0, 50.0, 2)];
    assert_eq!(merge_spans(spans.into_iter()), [(0.0, 10.0 + 10.0, 1), (20.0, 40.0, 1), (40.0, 50.0, 2)]);
}

/// Where to paint a raster made for this place so that each of its pixels
/// lands on one screen pixel: resampled by a fraction, a formula's thin
/// strokes turn soft and dim beside the text. `None` for one drawn at
/// another size (a zoom in progress, a capped or fitted picture).
fn exact_pixels((x, y): (f32, f32), (width, height): (f32, f32), (across, down): (f32, f32), scale: f32) -> Option<((f32, f32), (f32, f32))> {
    if (width * scale - across).abs() >= 1.5 || (height * scale - down).abs() >= 1.5 {
        return None;
    }
    let snap = |v: f32| (v * scale).round() / scale;
    Some(((snap(x), snap(y)), (across / scale, down / scale)))
}

#[test]
fn a_formula_raster_paints_pixel_for_pixel() {
    let place = exact_pixels((10.3, 20.7), (40.4, 18.2), (41.0, 19.0), 1.0);
    assert_eq!(place, Some(((10.0, 21.0), (41.0, 19.0))));
    assert_eq!(exact_pixels((0.0, 0.0), (80.0, 20.0), (41.0, 19.0), 1.0), None);
}

pub fn paint_box(content: &BoxContent, bounds: Bounds<Pixels>, window: &mut Window) {
    match content {
        BoxContent::Image(Some(image)) => {
            // A GIF paints its current frame (and keeps animating).
            let (image, frame) = crate::gif::shown(image);
            let image = crate::stand_in::shown(&image);
            let pixels = image.size(frame);
            let at = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let shown = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let bounds = match exact_pixels(at, shown, (pixels.width.0 as f32, pixels.height.0 as f32), window.scale_factor()) {
                Some(((x, y), (w, h))) => Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                None => bounds,
            };
            let _ = window.paint_image(bounds, bounds, Default::default(), image, frame, false);
        }
        BoxContent::Bullet(color, depth) => {
            let side = bounds.size.width.min(bounds.size.height);
            // GTK's glyph sits .47 em into its column, the gap after it.
            let center = point(bounds.origin.x + side * 0.47, bounds.center().y);
            let (d, ring) = bullet_metrics(f32::from(side), *depth);
            let d = px(d);
            let mark = Bounds::new(point(center.x - d / 2.0, center.y - d / 2.0), size(d, d));
            match bullet_shape(*depth) {
                BulletShape::Disc => window.paint_quad(gpui::fill(mark, *color).corner_radii(d / 2.0)),
                BulletShape::Ring => window.paint_quad(gpui::outline(mark, *color, gpui::BorderStyle::Solid).border_widths(px(ring)).corner_radii(d / 2.0)),
                BulletShape::Square => window.paint_quad(gpui::fill(mark, *color).corner_radii(d * 0.12)),
            }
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
        BoxContent::Fold { open, color } => {
            let side = f32::from(bounds.size.width);
            let pixels = (side * window.scale_factor() * 2.0).round() as u32;
            if let Some(image) = crate::pictures::icon(fold_caret(*open), crate::palette::Palette::bytes(*color), pixels) {
                let square = Bounds::new(point(bounds.origin.x, bounds.center().y - px(side / 2.0)), size(px(side), px(side)));
                let _ = window.paint_image(square, square, Default::default(), image, 0, false);
            }
        }
        BoxContent::Image(None) | BoxContent::Empty => {}
    }
}

/// The caret a code block's header shows, folded pointing towards the
/// text's end.
pub(crate) fn fold_caret(open: bool) -> &'static str {
    if open {
        include_str!("../icons/CaretDown.svg")
    } else if crate::i18n::rtl() {
        include_str!("../icons/CaretLeft.svg")
    } else {
        include_str!("../icons/CaretRight.svg")
    }
}

/// GTK's list bullets by depth (`reader_layout::bullet`): `•` for the top
/// two levels, a hollow `◦` (Manrope at weight 200) for the third, a small
/// square `▪` below that. `depth` counts from 1 at the top level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulletShape {
    Disc,
    Ring,
    Square,
}

pub fn bullet_shape(depth: u8) -> BulletShape {
    match depth {
        0 | 1 => BulletShape::Disc,
        2 => BulletShape::Ring,
        _ => BulletShape::Square,
    }
}

/// A bullet's (diameter or side, ring stroke) in a marker box
/// `side` across: the disc about .37 em as GTK's scaled glyph, the ring as
/// wide with a thin stroke, the square a little smaller, as `▪` is.
pub fn bullet_metrics(side: f32, depth: u8) -> (f32, f32) {
    let disc = (side * 0.37).max(4.0);
    match bullet_shape(depth) {
        BulletShape::Disc => (disc, 0.0),
        BulletShape::Ring => (disc, (disc * 0.16).max(1.0)),
        BulletShape::Square => ((side * 0.3).max(3.5), 0.0),
    }
}

#[test]
fn bullets_vary_by_depth_like_gtk() {
    assert_eq!(bullet_shape(1), BulletShape::Disc);
    assert_eq!(bullet_shape(0), BulletShape::Disc);
    assert_eq!(bullet_shape(2), BulletShape::Ring);
    assert_eq!(bullet_shape(3), BulletShape::Square);
    assert_eq!(bullet_shape(9), BulletShape::Square);
    let (disc, _) = bullet_metrics(25.0, 1);
    let (ring, stroke) = bullet_metrics(25.0, 2);
    let (square, _) = bullet_metrics(25.0, 3);
    assert_eq!(disc, ring);
    assert!(stroke >= 1.0 && stroke < ring / 2.0);
    assert!(square < disc);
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

/// Where `find` matches in the words `layout` shows, for text whose pieces
/// stand for no bytes of their own (Live's table and step deck widgets).
pub fn shown_rects(layout: &Layout, find: &dyn Fn(&str) -> Vec<Range<usize>>) -> Vec<(f32, f32, f32, f32)> {
    let mut out = Vec::new();
    for line in &layout.lines {
        let mut words = String::new();
        let mut parts = Vec::new();
        for fragment in &line.fragments {
            if let FragmentKind::Text { shaped, .. } = &fragment.kind {
                parts.push((words.len(), fragment, shaped));
                words.push_str(&shaped.text);
            }
        }
        for found in find(&words) {
            for (start, fragment, shaped) in &parts {
                let from = found.start.max(*start);
                let to = found.end.min(start + shaped.text.len());
                if from >= to {
                    continue;
                }
                let at = |offset: usize| fragment.x + text_inset(&fragment.kind) + x_in(shaped, fragment.right_to_left(), offset - start);
                let (a, b) = (at(from), at(to));
                out.push((a.min(b) + line.align_shift, line.y, (b - a).abs(), line.height));
            }
        }
    }
    out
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
        if line.fragments.iter().any(Fragment::right_to_left) {
            // Text in one piece may show in several: cover each fragment's
            // part of it.
            let mut spans = Vec::new();
            for fragment in &line.fragments {
                let from = start.max(fragment.source.start);
                let to = end.min(fragment.source.end);
                if from >= to || matches!(fragment.kind, FragmentKind::Hidden) {
                    continue;
                }
                let (a, b) = match &fragment.kind {
                    FragmentKind::Text { shaped, identity: true, .. } => {
                        let at = |offset: usize| {
                            let index = (offset - fragment.source.start).min(shaped.text.len());
                            fragment.x + text_inset(&fragment.kind) + x_in(shaped, fragment.right_to_left(), index)
                        };
                        (at(from), at(to))
                    }
                    _ => (fragment.x, fragment.x + fragment.width),
                };
                spans.push((a.min(b), a.max(b)));
            }
            if range.end > line.source.end {
                let edge = line_x_for(line, line.source.end);
                spans.push(if layout.rtl { (edge - 6.0, edge) } else { (edge, edge + 6.0) });
            }
            out.extend(join_spans(spans).into_iter().map(|(a, b)| (a + line.align_shift, line.y, b - a, line.height)));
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

/// Spans in order, those that touch joined.
fn join_spans(mut spans: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (from, to) in spans {
        match out.last_mut() {
            Some(last) if from <= last.1 + 0.5 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn note_text_turns_ligatures_off() {
        // "(c)", "->" and "--" stay as typed, as GTK's `liga 0`.
        let font = super::Look::new("Manrope", 16.0, gpui::black()).font();
        assert_eq!(font.features.tag_value_list(), [("liga".to_owned(), 0)]);
    }

    #[test]
    fn break_opportunities_follow_spaces() {
        assert_eq!(super::shaping_cuts("one two three", false).collect::<Vec<_>>(), [(4, true), (8, true), (13, true)]);
        assert_eq!(super::shaping_cuts("one \u{2014} two", false).next(), Some((4, false)));
        assert_eq!(super::shaping_cuts("אב גד", true).collect::<Vec<_>>(), [(4, false), (5, true), (9, true)]);
    }

    #[test]
    fn mixed_lines_show_in_visual_order() {
        let fragment = |x: f32, width: f32, level: u8| super::Fragment { x, width, source: 0..0, kind: super::FragmentKind::Hidden, link: None, level };
        // A number inside right-to-left words keeps its place among them.
        let mut line = [fragment(0.0, 10.0, 0), fragment(10.0, 20.0, 1), fragment(30.0, 5.0, 2), fragment(35.0, 30.0, 1), fragment(65.0, 8.0, 0)];
        super::reorder_line(&mut line, false, 100.0);
        assert_eq!(line.map(|f| f.x), [0.0, 45.0, 40.0, 10.0, 65.0]);
        // From the right edge, the label's gap kept.
        let mut line = [fragment(0.0, 10.0, 1), fragment(30.0, 5.0, 2), fragment(35.0, 5.0, 2)];
        super::reorder_line(&mut line, true, 100.0);
        assert_eq!(line.map(|f| f.x), [90.0, 60.0, 65.0]);
    }

    #[test]
    fn segments_end_where_the_direction_changes() {
        assert_eq!(super::cut_at_levels(vec![(4, true)], &[0, 0, 1, 1]), [(2, false), (4, true)]);
    }

    #[test]
    fn right_to_left_words_count_from_the_right() {
        let shaped = [(0.0, 4), (10.0, 2), (20.0, 0)];
        assert_eq!([0, 2, 4, 6].map(|i| super::right_to_left_x(&shaped, 30.0, i)), [30.0, 20.0, 10.0, 0.0]);
        assert_eq!(super::join_spans(vec![(20.0, 30.0), (0.0, 5.0), (5.0, 8.0)]), [(0.0, 8.0), (20.0, 30.0)]);
    }

    #[test]
    fn right_to_left_paragraphs_are_found_by_their_first_letter() {
        assert!(super::starts_right_to_left(["- هذه فقرة"]));
        assert!(super::starts_right_to_left(["12 ", "זוהי פסקה"]));
        assert!(!super::starts_right_to_left(["Reze في العمل"]));
        assert!(!super::starts_right_to_left(["..."]));
        assert_eq!(super::strong_direction("(https://"), Some(false));
        assert_eq!(super::strong_direction("(كل"), Some(true));
        assert_eq!(super::strong_direction("]( "), None);
        assert_eq!(super::mirror_brackets("](x)"), "[)x(");
    }
}

/// Track both extremes independently. A tall numerator and a deep
/// denominator may belong to different inline objects on the same line.
#[derive(Default)]
struct LineInk {
    ascent: f32,
    descent: f32,
    text_size: f32,
    has_image: bool,
    /// The most an inline box reaches above and below the baseline.
    box_above: f32,
    box_below: f32,
}

impl LineInk {
    fn text(&mut self, ascent: f32, descent: f32, shift: f32, em: f32) {
        self.ascent = self.ascent.max(ascent + shift.max(0.0));
        self.descent = self.descent.max(descent - shift.min(0.0));
        self.text_size = self.text_size.max(em);
    }

    fn inline(&mut self, height: f32, descent: f32) {
        self.ascent = self.ascent.max(height - descent);
        self.descent = self.descent.max(descent);
        self.has_image |= height > 0.0;
        self.box_above = self.box_above.max(height - descent);
        self.box_below = self.box_below.max(descent);
    }

    fn metrics(mut self, empty: f32, leading: f32) -> (f32, f32) {
        if self.ascent + self.descent <= 0.0 {
            self.text(empty * 0.8, empty * 0.2, 0.0, empty);
        }
        let natural = self.ascent + self.descent;
        let leading = leading.max(1.0);
        // Keep a pixel on each side even on formula-only lines at tight leading.
        // A tall fraction or integral keeps GTK's .13em of air each side.
        let em = self.text_size.max(empty);
        let tall = self.box_above > 1.05 * em || self.box_below > 0.43 * em;
        let minimum = if tall { 0.26 * em } else if self.has_image { 2.0 } else { 0.0 };
        // Font ascent + descent often exceeds one em. Apply the user's
        // leading to the em once, retaining the actual ink as a hard floor.
        let extra = (self.text_size * leading - natural).max(minimum);
        (natural + extra, self.ascent + extra * 0.5)
    }
}

#[test]
fn rows_of_pills_keep_their_gap() {
    assert_eq!(clear_pills(20.0, 15.0, 0.0), (20.0, 15.0), "no pill, no change");
    assert_eq!(clear_pills(20.0, 15.0, 22.0), (28.0, 19.0));
    assert_eq!(clear_pills(40.0, 30.0, 22.0), (40.0, 30.0), "already roomy");
}

#[test]
fn typeset_latex_clears_adjacent_text_and_formula_lines() {
    use crate::render_cache::{self, FormulaKey, Job, Got};
    let formulas = [r"\frac{\sqrt{x^2+1}}{1+\frac{1}{y}}", r"\sum_{i=0}^{n} a_i"];
    for size in [12.0, 18.0, 36.0] {
        let mut ink = LineInk::default();
        ink.text(size * 0.8, size * 0.2, size * 0.35, size);
        ink.text(size * 0.8, size * 0.2, -size * 0.25, size);
        let mut limits = Vec::new();
        for tex in formulas {
            let key = FormulaKey::new(tex, false, size.into(), 2.0, [235, 235, 244]);
            render_cache::run_now(vec![Job::Formula(key)]);
            let Got::Ready(image) = render_cache::lookup_engine(tex, false) else { panic!("typeset {tex}") };
            let metrics = render_cache::metrics(&image, size.into());
            let (h, d) = (metrics.height as f32, metrics.descent as f32);
            ink.inline(h, d);
            limits.push((h - d, d));
        }
        let (height, baseline) = ink.metrics(size, 1.0);
        for (above, below) in limits {
            assert!(baseline - above >= 0.99);
            assert!(height - baseline - below >= 0.99);
        }
        assert!(baseline >= size * 1.15 && height - baseline >= size * 0.45);
    }
}

#[test]
fn font_extents_do_not_multiply_the_requested_leading() {
    let mut ink = LineInk::default();
    ink.text(32.0, 10.0, 0.0, 32.0);
    assert!((ink.metrics(32.0, 1.65).0 - 52.8).abs() < 0.001);
}
