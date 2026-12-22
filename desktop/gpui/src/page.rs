//! A page of blocks, as Read and the editor show a note: paragraphs,
//! headings, code, figures, tables and rules, with callout and quote
//! cards drawn behind groups of them. `read` and `live` build pages; this
//! lays them out at a width and paints them, and maps points to text
//! offsets and back for carets, selection and links.

use std::ops::Range;

use gpui::{point, px, size, App, Bounds, Hsla, Pixels, Point, SharedString, Window};

use crate::richtext::{self, BoxContent, Layout, Paragraph};
use smd_document::table_layout::{table_column_widths, ColumnMeasure};

#[derive(Clone)]
pub enum CardKind {
    /// A callout: its accent, icon (an SVG string) and title-less body.
    /// `icon_size`: GTK's `.callout-title::before`, 1.15em of the 0.89em title.
    Callout { accent: Hsla, icon: Option<&'static str>, icon_size: f32 },
    /// A plain quote, drawn as a muted callout without an icon.
    Quote { accent: Hsla },
    /// A code block's well.
    Code { fill: Hsla, border: Hsla },
    /// The properties (front matter) card.
    Properties { fill: Hsla, border: Hsla },
    /// A step deck (`smd-steps`) slide card with a top progress track.
    StepDeck { fill: Hsla, border: Hsla, accent: Hsla, progress: f32 },
}

#[derive(Clone)]
pub struct Card {
    pub kind: CardKind,
    pub fill: Hsla,
    pub parent: Option<usize>,
}

#[derive(Clone)]
pub struct Cell {
    pub paragraph: Paragraph,
    pub header: bool,
}

#[derive(Clone)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
    pub border: Hsla,
    pub header_fill: Hsla,
    /// GTK's `.table-cell`: the body rows' tonal surface.
    pub body_fill: Hsla,
    /// The zoom: GTK magnifies the padding, corner and dividers with the text.
    pub scale: f32,
    /// The table as Markdown, for its Copy button (GTK's `table_markdown`).
    pub markdown: SharedString,
    /// The same as HTML, offered beside the Markdown.
    pub html: SharedString,
}

/// GTK's table corner; no outer stroke, rows divided, no column lines.
pub const TABLE_RADIUS: f32 = 16.0;
/// The line between rows (GTK's grid `row_spacing`).
const TABLE_ROW_GAP: f32 = 1.0;
/// A table tool button (GTK `.media-copy`), the room beside a narrow table
/// for the tools (`GUTTER`), their spacing, and their inset over a wide one.
pub const TABLE_COPY: f32 = 36.0;
const TABLE_GUTTER: f32 = 48.0;
const TABLE_TOOL_GAP: f32 = 6.0;
const TABLE_TOOL_INSET: f32 = 8.0;

/// GTK's `table.tools`: (Copy, Edit) corners from the table's top left, for
/// a table `table` wide in a column `column` wide. Beside a narrow table
/// they stack in the gutter; over a full-width one's corner they sit in a
/// row, Edit (Live only) at the right of Copy.
fn table_tools(table: f32, column: f32, live: bool) -> ((f32, f32), (f32, f32)) {
    let step = TABLE_COPY + TABLE_TOOL_GAP;
    if column - table >= TABLE_GUTTER {
        let x = table + TABLE_GUTTER - TABLE_COPY;
        ((x, 0.0), (x, step))
    } else {
        let x = table - TABLE_TOOL_INSET - TABLE_COPY;
        ((if live { x - step } else { x }, TABLE_TOOL_INSET), (x, TABLE_TOOL_INSET))
    }
}

/// Where a cell's words start in its column and row: GTK's side padding,
/// and centred up and down (`valign: center`).
pub(crate) fn cell_origin(scale: f32, row: f32, words: f32) -> (f32, f32) {
    (CELL_PAD_X * scale, (row - words) / 2.0)
}

fn table_scale(kind: &ItemKind) -> f32 {
    match kind {
        ItemKind::Table(table) => table.scale,
        _ => 1.0,
    }
}

#[test]
fn table_tools_sit_as_gtk() {
    // Narrow: stacked in the gutter, flush with its far edge.
    assert_eq!(table_tools(200.0, 600.0, true), ((212.0, 0.0), (212.0, 42.0)));
    // Full width: over the corner; Live's Copy makes room for Edit.
    assert_eq!(table_tools(600.0, 600.0, false).0, (556.0, 8.0));
    assert_eq!(table_tools(600.0, 600.0, true), ((514.0, 8.0), (556.0, 8.0)));
    assert_eq!(cell_origin(2.0, 70.0, 30.0), (24.0, 20.0));
}
/// A picture's hover Copy button and its inset from the top-right corner.
pub const FIGURE_COPY: f32 = 36.0;
const FIGURE_COPY_INSET: f32 = 10.0;

#[derive(Clone)]
pub struct StepNav {
    pub body_items: usize,
    /// The items before the controls' rule that change with the step: its
    /// number, label and body.
    pub slide_items: usize,
    pub deck: usize,
    pub current: usize,
    pub count: usize,
    pub prev: SharedString,
    pub next: SharedString,
    /// Each step's dot tooltip ("Step 2: label"), when the deck has dots.
    pub names: Vec<SharedString>,
    pub font_size: f32,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
    /// The reading size, for the inline picture height.
    pub em: f32,
}

/// GTK's `PICTURE_HEIGHT`: a card's pictures stop at 360px at 18px text.
pub fn step_picture_height(em: f32) -> f32 {
    360.0 * em / 18.0
}

/// GTK's `INLINE_BESIDE`: a card puts a picture beside its text from here.
const INLINE_BESIDE: f32 = 860.0;

/// A step deck's heading tools (GTK's heading row): the "2 / 5" pill and
/// the Present button at the card's top right. Over the deck's title row
/// (`overlay`, no height of its own; the title keeps clear of it), or a row
/// of its own when the deck has no title.
#[derive(Clone)]
pub struct StepHead {
    pub deck: usize,
    /// The deck as Markdown, for the presenter.
    pub source: SharedString,
    pub label: SharedString,
    pub font_size: f32,
    pub overlay: bool,
    /// Live's "Edit step Markdown" button, left of the pill.
    pub edit: bool,
    pub pill: Hsla,
    pub text: Hsla,
    pub button: Hsla,
    pub icon: Hsla,
}

pub const STEP_HEAD: f32 = 32.0;
const STEP_PILL_HEIGHT: f32 = 26.0;

/// The room a deck's title keeps free for its heading tools.
pub fn step_head_room(label_width: f32, k: f32) -> f32 {
    label_width + (20.0 + 8.0 + STEP_HEAD + 8.0) * k
}

pub struct StepHeadPlaced {
    pub(crate) label: gpui::ShapedLine,
    pub(crate) pill: (f32, f32, f32, f32),
    pub(crate) present: (f32, f32, f32, f32),
    pub(crate) edit: Option<(f32, f32, f32, f32)>,
}

/// GTK's code header (`.code-header`): a caret in a tonal circle, the
/// language as a tonal monospace chip, the line count, and round Run (a
/// Python cell) and Copy buttons. The caret row folds the block.
#[derive(Clone)]
pub struct CodeHead {
    pub number: usize,
    pub language: SharedString,
    pub lines: SharedString,
    pub open: bool,
    pub python: bool,
    pub running: bool,
    /// The reading text size the header is sized from.
    pub em: f32,
    pub accent: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
}

pub struct CodeHeadPlaced {
    pub(crate) language: gpui::ShapedLine,
    pub(crate) lines: gpui::ShapedLine,
    pub(crate) well: (f32, f32, f32, f32),
    pub(crate) chip: (f32, f32, f32, f32),
    pub(crate) count_x: f32,
    pub(crate) run: Option<(f32, f32, f32, f32)>,
    pub(crate) copy: (f32, f32, f32, f32),
}

/// What a press on a code header does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CodeHit {
    Fold(usize),
    Run(usize),
    Copy(usize),
    /// A step deck's progress dot: (deck, step).
    Dot(usize, usize),
}

pub fn code_head_height(em: f32) -> f32 {
    2.5 * em
}

#[derive(Clone)]
pub enum ItemKind {
    /// Lines stacked without gaps (a paragraph with hard breaks, code).
    Text(Vec<Paragraph>),
    /// A picture as wide as `natural` allows (scaled down to the column),
    /// centred. `None` while it is drawn.
    /// `frame`: GTK's photo frame for a picture or diagram, a 12 px rounded
    /// clip with a 1 px outline in this colour (not for formulas or small
    /// sized pictures such as badges).
    Figure { content: BoxContent, natural: (f32, f32), caption: Option<EquationTag>, link: Option<SharedString>, view: Option<std::sync::Arc<Viewable>>, frame: Option<Hsla> },
    Table(Table),
    Rule { color: Hsla },
    StepNav(StepNav),
    StepHead(StepHead),
    CodeHead(CodeHead),
}

/// A display equation's `\tag{…}` number, drawn at the column's right
/// edge (MathJax's place; GTK sets it just after the formula).
#[derive(Clone, Debug, PartialEq)]
pub struct EquationTag {
    pub text: SharedString,
    pub color: Hsla,
    pub size: f32,
}

impl EquationTag {
    /// Extra height for the number under a centred formula `formula` wide
    /// in a box `column` wide, when the room beside it is too narrow.
    pub fn below(&self, column: f32, formula: f32) -> f32 {
        // A generous estimate, so layout and paint agree without shaping.
        let width = self.text.chars().count() as f32 * self.size * 0.62 + 8.0;
        if (column - formula) / 2.0 >= width { 0.0 } else { self.size * 1.5 }
    }
}

#[test]
fn an_equation_number_goes_under_a_formula_that_leaves_it_no_room() {
    let tag = EquationTag { text: "(12)".into(), color: gpui::black(), size: 16.0 };
    assert_eq!(tag.below(600.0, 200.0), 0.0);
    assert_eq!(tag.below(600.0, 590.0), 24.0);
    assert_eq!(tag.below(600.0, 900.0), 24.0);
}

/// What a picture or diagram opens in the viewer as: its title, the SVG it
/// was drawn from (drawn again sharper when zoomed) with its appearance
/// pass, and its file.
pub struct Viewable {
    pub title: SharedString,
    pub svg: Option<std::sync::Arc<crate::render_cache::Svg>>,
    pub pass: Option<crate::media::Look>,
    pub path: Option<std::path::PathBuf>,
    /// The note's own picture: its link target and which use of that
    /// target it is, for the viewer's Replace and Remove.
    pub target: Option<(String, usize)>,
}

#[derive(Clone)]
pub struct Item {
    pub kind: ItemKind,
    /// The text offsets the item stands for.
    pub source: Range<usize>,
    /// Space above and below, collapsing with neighbours (the larger wins).
    pub above: f32,
    pub below: f32,
    /// Insets from the column's left and right.
    pub left: f32,
    pub right: f32,
    /// The card (by index in `Page::cards`) the item sits on.
    pub card: Option<usize>,
    /// A hairline under the item (level 1 and 2 headings).
    pub underline: Option<Hsla>,
    /// In Read: where the block it shows starts in the note's Markdown,
    /// for Split's scroll sync.
    pub anchor: Option<usize>,
    /// A figure that keeps its natural width past the column and scrolls
    /// sideways instead of shrinking (a display formula, GTK's
    /// `wide::make`). Tables always may.
    pub scrolls: bool,
}

impl Item {
    pub fn new(kind: ItemKind, source: Range<usize>) -> Self {
        Self { kind, source, above: 0.0, below: 0.0, left: 0.0, right: 0.0, card: None, underline: None, anchor: None, scrolls: false }
    }
}

#[derive(Clone, Default)]
pub struct Page {
    /// The offsets' text: the note in the editor, the shown text in Read.
    pub text: String,
    pub items: Vec<Item>,
    pub cards: Vec<Card>,
    /// The zoom the page was built at. GTK magnifies one laid-out page, so
    /// every margin and padding is scaled by this, as the text is (0: 100 %).
    pub zoom: f32,
}

pub(crate) const STEP_HEIGHT: f32 = 44.0;

pub struct StepNavPlaced {
    pub(crate) prev: gpui::ShapedLine,
    pub(crate) next: gpui::ShapedLine,
    pub(crate) counter: Option<gpui::ShapedLine>,
    pub(crate) prev_rect: (f32, f32, f32, f32),
    pub(crate) next_rect: (f32, f32, f32, f32),
    pub(crate) track: Option<(f32, f32)>,
    pub(crate) dots: Vec<(f32, f32, f32, f32, usize)>,
}

pub enum Placed {
    Text(Vec<(f32, Layout)>),
    Figure { width: f32, height: f32 },
    Table { columns: Vec<(f32, f32)>, rows: Vec<(f32, f32, Vec<Layout>)> },
    Rule,
    StepNav(Box<StepNavPlaced>),
    StepHead(Box<StepHeadPlaced>),
    CodeHead(Box<CodeHeadPlaced>),
}

pub struct PlacedItem {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub placed: Placed,
}

impl PlacedItem {
    /// Scale positions inside the block, preserving pixel distances in the
    /// surrounding whitespace in both the zoom preview and the final layout.
    pub fn reflow_y(&self, next: &Self, y: f32) -> f32 {
        let offset = y - self.y;
        let inside = offset.clamp(0.0, self.height.max(0.0));
        next.y + inside / self.height.max(1.0) * next.height + (offset - inside)
    }

    /// How far under a heading's line its rule sits: GTK's .36em.
    pub fn rule_gap(&self) -> f32 {
        let size = match &self.placed {
            Placed::Text(lines) => lines.last().and_then(|(_, layout)| layout.lines.last()).map(|line| {
                line.fragments.iter().filter_map(|fragment| match &fragment.kind {
                    richtext::FragmentKind::Text { shaped, .. } => Some(f32::from(shaped.font_size)),
                    _ => None,
                }).fold(0.0, f32::max)
            }),
            _ => None,
        };
        0.36 * size.filter(|size| *size > 0.0).unwrap_or(24.0)
    }

    /// How much wider than the column a wide block is (a table, or a
    /// formula that keeps its size), or 0 when it fits.
    pub fn overflow(&self) -> f32 {
        let content = match &self.placed {
            Placed::Table { columns, .. } => columns.last().map_or(0.0, |(x, w)| x + w),
            Placed::Figure { width, .. } => *width,
            _ => return 0.0,
        };
        let over = content - self.width;
        if over > WIDE_MIN { over } else { 0.0 }
    }

    /// The block's own height, without the scroll indicator's room.
    pub fn content_height(&self) -> f32 {
        match &self.placed {
            _ if self.overflow() <= 0.0 => self.height,
            Placed::Figure { height, .. } => *height,
            Placed::Table { rows, .. } => rows.last().map_or(0.0, |(y, h, _)| y + h),
            _ => self.height,
        }
    }

    /// Move the text offsets its shaped lines map to by `delta`: its item's
    /// text moved with an edit before it (`Page::layout_reusing`).
    pub fn shift_offsets(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        match &mut self.placed {
            Placed::Text(lines) => {
                for (_, layout) in lines.iter_mut() {
                    shift_layout(layout, delta);
                }
            }
            Placed::Table { rows, .. } => {
                for (_, _, layouts) in rows.iter_mut() {
                    for layout in layouts.iter_mut() {
                        shift_layout(layout, delta);
                    }
                }
            }
            Placed::Figure { .. } | Placed::Rule | Placed::StepNav(_) | Placed::StepHead(_) | Placed::CodeHead(_) => {}
        }
    }
}

/// `range` moved by `delta` bytes.
pub fn shift_range(range: &mut Range<usize>, delta: isize) {
    *range = range.start.wrapping_add_signed(delta)..range.end.wrapping_add_signed(delta);
}

fn shift_layout(layout: &mut Layout, delta: isize) {
    shift_range(&mut layout.source, delta);
    for line in &mut layout.lines {
        shift_range(&mut line.source, delta);
        for fragment in &mut line.fragments {
            shift_range(&mut fragment.source, delta);
        }
    }
}

/// Whether `new` lays out exactly as `old` did, its text offsets moved by
/// `delta`: the same text, looks, boxes, insets and indents, so `old`'s
/// shaped lines can stand for it (`Page::layout_reusing`). Only text and
/// tables, whose shaping is worth keeping; figures, rules and the deck and
/// code tools are cheap to place again. Pictures must be the very same
/// image, never one that merely has its size.
pub fn same_layout(old: &Item, new: &Item, delta: isize) -> bool {
    if old.left != new.left || old.right != new.right || !moved(&old.source, &new.source, delta) {
        return false;
    }
    match (&old.kind, &new.kind) {
        (ItemKind::Text(a), ItemKind::Text(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_paragraph(a, b, delta)),
        (ItemKind::Table(a), ItemKind::Table(b)) => {
            a.border == b.border && a.header_fill == b.header_fill && a.body_fill == b.body_fill && a.scale == b.scale && a.rows.len() == b.rows.len()
                && a.rows.iter().zip(&b.rows).all(|(a, b)| {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.header == b.header && same_paragraph(&a.paragraph, &b.paragraph, delta))
                })
        }
        _ => false,
    }
}

fn moved(old: &Range<usize>, new: &Range<usize>, delta: isize) -> bool {
    old.start.wrapping_add_signed(delta) == new.start && old.end.wrapping_add_signed(delta) == new.end
}

fn same_paragraph(a: &Paragraph, b: &Paragraph, delta: isize) -> bool {
    a.leading == b.leading && a.align == b.align && a.first_indent == b.first_indent && a.indent == b.indent
        && a.empty_size == b.empty_size && a.label == b.label && a.pieces.len() == b.pieces.len()
        && a.pieces.iter().zip(&b.pieces).all(|(a, b)| same_piece(a, b, delta))
}

fn same_piece(a: &richtext::Piece, b: &richtext::Piece, delta: isize) -> bool {
    use richtext::Piece;
    match (a, b) {
        (Piece::Text { text: t1, source: s1, look: l1, replaced: r1, link: k1 }, Piece::Text { text: t2, source: s2, look: l2, replaced: r2, link: k2 }) => {
            moved(s1, s2, delta) && r1 == r2 && t1 == t2 && l1 == l2 && k1 == k2
        }
        (Piece::Box { width: w1, height: h1, descent: d1, source: s1, content: c1, link: k1 }, Piece::Box { width: w2, height: h2, descent: d2, source: s2, content: c2, link: k2 }) => {
            moved(s1, s2, delta) && w1 == w2 && h1 == h2 && d1 == d2 && k1 == k2 && same_content(c1, c2)
        }
        (Piece::Hidden { source: s1 }, Piece::Hidden { source: s2 }) => moved(s1, s2, delta),
        _ => false,
    }
}

fn same_content(a: &BoxContent, b: &BoxContent) -> bool {
    match (a, b) {
        (BoxContent::Image(Some(a)), BoxContent::Image(Some(b))) => std::sync::Arc::ptr_eq(a, b),
        (BoxContent::Image(None), BoxContent::Image(None)) | (BoxContent::Empty, BoxContent::Empty) => true,
        (BoxContent::Bullet(a, d1), BoxContent::Bullet(b, d2)) => a == b && d1 == d2,
        (BoxContent::Task { done: d1, color: c1 }, BoxContent::Task { done: d2, color: c2 }) => d1 == d2 && c1 == c2,
        _ => false,
    }
}

// ---- Wide blocks (GTK's `wide.rs`) ------------------------------------------
//
// A table whose columns cannot fit, or a display formula wider than the
// column, keeps its size and scrolls sideways on its own: a sideways (or
// Shift+wheel) scroll moves just that block, Left/Right/Home/End pan the
// hovered one in Read, edge fades show there is more, and a slim accent bar
// under it shows how far it is scrolled. One mechanism for both: an offset
// per item (`PageLayout::shift`), applied when painting and hit-testing.

/// Overflow below this (rounding) is no overflow.
const WIDE_MIN: f32 = 0.5;
/// How far the content fades out at an edge with more beyond it.
pub const WIDE_FADE: f32 = 28.0;
/// Room under an overflowing block for its scroll indicator.
pub const WIDE_ROOM: f32 = 9.0;
/// The indicator's thickness.
const WIDE_BAR: f32 = 3.0;
/// How long the indicator stays after the pointer leaves or a scroll ends.
pub const WIDE_LINGER: std::time::Duration = std::time::Duration::from_millis(1000);
/// Then it fades out over this long (GTK: about 250 ms).
const WIDE_FADE_OUT: std::time::Duration = std::time::Duration::from_millis(250);

/// A sideways offset kept inside `0..=overflow` (0 for a block that fits).
pub fn clamp_shift(shift: f32, overflow: f32) -> f32 {
    if overflow <= 0.0 || !shift.is_finite() {
        0.0
    } else {
        shift.clamp(0.0, overflow)
    }
}

/// The edge fades' strengths (left, right), 0 to 1: each grows in over the
/// first `WIDE_FADE` pixels scrolled from its end, so it comes and goes
/// smoothly (GTK's `Fade::snapshot`).
pub fn wide_fades(shift: f32, overflow: f32) -> (f32, f32) {
    if overflow <= 0.0 {
        return (0.0, 0.0);
    }
    let shift = clamp_shift(shift, overflow);
    ((shift / WIDE_FADE).clamp(0.0, 1.0), ((overflow - shift) / WIDE_FADE).clamp(0.0, 1.0))
}

/// The indicator's place under a block `page` wide: (x from the block's
/// left, length). Its length is the share in view, its place how far the
/// block is scrolled.
pub fn wide_indicator(shift: f32, overflow: f32, page: f32) -> (f32, f32) {
    let upper = page + overflow.max(0.0);
    let length = if upper > 0.0 { (page * page / upper).max(24.0).min(page) } else { page };
    let x = if overflow > 0.0 { (page - length) * clamp_shift(shift, overflow) / overflow } else { 0.0 };
    (x, length)
}

/// The offset after dragging the indicator `dx` from where it was at
/// `from`: the bar follows the pointer, the content moves by its ratio.
pub fn wide_drag(from: f32, dx: f32, overflow: f32, page: f32) -> f32 {
    clamp_shift(from + dx * (page + overflow) / page.max(1.0), overflow)
}

/// A key that pans a wide block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pan {
    Back,
    Forward,
    Start,
    End,
}

/// The offset after `pan` (GTK's `wide::pan`: a fifth of the block, 40 to
/// 160 px, a step).
pub fn wide_pan(pan: Pan, shift: f32, overflow: f32, page: f32) -> f32 {
    let step = (page * 0.2).clamp(40.0, 160.0);
    let next = match pan {
        Pan::Back => shift - step,
        Pan::Forward => shift + step,
        Pan::Start => 0.0,
        Pan::End => overflow,
    };
    clamp_shift(next, overflow)
}

/// The indicator's opacity: full while `held` (hovered, dragged) and for
/// `WIDE_LINGER` after it was last poked (`since`), then fading out
/// (at once with reduced motion).
pub fn wide_indicator_opacity(held: bool, since: Option<std::time::Duration>, animate: bool) -> f32 {
    if held {
        return 1.0;
    }
    let Some(since) = since else { return 0.0 };
    if since < WIDE_LINGER {
        return 1.0;
    }
    if !animate {
        return 0.0;
    }
    let out = (since - WIDE_LINGER).as_secs_f32() / WIDE_FADE_OUT.as_secs_f32();
    (1.0 - out).clamp(0.0, 1.0)
}

/// What painting wide blocks needs from the view: the page's paper (the
/// fades blend into it and any cards on it), the accent for the indicator,
/// and the block whose indicator shows (index in the painted layout) with
/// its opacity.
pub struct WideLook {
    pub paper: Hsla,
    pub accent: Hsla,
    pub indicator: Option<(usize, f32)>,
    pub code: CodeLook,
}

/// The code headers' pointer state (GTK's `.code-header` button states).
#[derive(Clone, Copy, Default)]
pub struct CodeLook {
    /// The block just copied: its Copy button shows a check.
    pub copied: Option<usize>,
    pub hover: Option<CodeHit>,
    pub pressed: bool,
    /// The pointer has rested: show the button's tooltip.
    pub tip: bool,
    /// Text on the accent fill.
    pub on_accent: Hsla,
}

/// The step whose dot (x, y, width, height, step) is within 4 px of `x`.
fn dot_under(dots: &[(f32, f32, f32, f32, usize)], x: f32) -> Option<usize> {
    dots.iter().find(|(left, _, width, ..)| x >= left - 4.0 && x <= left + width + 4.0).map(|dot| dot.4)
}

#[test]
fn a_dot_reaches_a_little_past_itself() {
    let dots = [(10.0, 0.0, 22.0, 6.0, 0), (40.0, 0.0, 6.0, 6.0, 1)];
    assert_eq!(dot_under(&dots, 7.0), Some(0));
    assert_eq!(dot_under(&dots, 49.0), Some(1));
    assert_eq!(dot_under(&dots, 55.0), None);
}

/// A small inverse pill naming a code header button or step dot, under it.
fn paint_code_tip(label: SharedString, button: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let size_px = f32::from(crate::theme::ui(13.0));
    let text = step_head_label(label, size_px, gpui::hsla(0.0, 0.0, 0.96, 1.0), window);
    let (width, height) = (f32::from(text.width) + 20.0, size_px * 1.25 + 12.0);
    // Kept inside the page: a long step name near an edge slides in.
    let clip = window.content_mask().bounds;
    let left = f32::from(button.center().x) - width / 2.0;
    let left = left.min(f32::from(clip.right()) - width - 4.0).max(f32::from(clip.left()) + 4.0);
    let origin = point(px(left), button.bottom() + px(6.0));
    window.paint_layer(|window| {
        window.paint_quad(gpui::fill(Bounds::new(origin, size(px(width), px(height))), gpui::hsla(0.0, 0.0, 0.18, 0.96)).corner_radii(px(8.0)));
        let _ = text.paint(point(origin.x + px(10.0), origin.y + px(6.0)), px(size_px * 1.25), gpui::TextAlign::Left, None, window, cx);
    });
}

/// The colour behind `item`: the paper under the cards it sits on.
fn backdrop(page: &Page, item: &Item, paper: Hsla) -> Hsla {
    let mut chain: Vec<&Card> = Vec::new();
    let mut cursor = item.card;
    while let Some(index) = cursor {
        let Some(card) = page.cards.get(index) else { break };
        if chain.len() > page.cards.len() {
            break;
        }
        chain.push(card);
        cursor = card.parent;
    }
    chain.iter().rev().fold(paper, |under, card| {
        let fill = match &card.kind {
            CardKind::Code { fill, .. } | CardKind::Properties { fill, .. } | CardKind::StepDeck { fill, .. } => *fill,
            CardKind::Callout { .. } | CardKind::Quote { .. } => card.fill,
        };
        under.blend(fill)
    })
}

/// A wide block's edge fades over its content (the backdrop's colour from
/// clear to the fade's strength: GTK's alpha mask over a plain backdrop)
/// and its indicator in the room under it. `view`: the block's visible
/// window, its content `content_h` tall.
#[allow(clippy::too_many_arguments)]
fn paint_wide_edges(view: Bounds<Pixels>, content_h: f32, shift: f32, overflow: f32, back: Hsla, accent: Hsla, shown: f32, window: &mut Window) {
    let page = f32::from(view.size.width);
    let (left, right) = wide_fades(shift, overflow);
    let reach = WIDE_FADE.min(page / 2.0);
    let clear = Hsla { a: 0.0, ..back };
    if left > 0.0 {
        let bounds = Bounds::new(view.origin, size(px(reach), px(content_h)));
        let from = Hsla { a: back.a * left, ..back };
        window.paint_quad(gpui::fill(bounds, gpui::linear_gradient(90.0, gpui::linear_color_stop(from, 0.0), gpui::linear_color_stop(clear, 1.0))));
    }
    if right > 0.0 {
        let bounds = Bounds::new(point(view.origin.x + px(page - reach), view.origin.y), size(px(reach), px(content_h)));
        let to = Hsla { a: back.a * right, ..back };
        window.paint_quad(gpui::fill(bounds, gpui::linear_gradient(90.0, gpui::linear_color_stop(clear, 0.0), gpui::linear_color_stop(to, 1.0))));
    }
    if shown > 0.0 {
        let (x, length) = wide_indicator(shift, overflow, page);
        let y = content_h + (WIDE_ROOM - WIDE_BAR) / 2.0;
        let bar = Bounds::new(point(view.origin.x + px(x), view.origin.y + px(y)), size(px(length), px(WIDE_BAR)));
        // The accent, so it never reads as a table rule.
        window.paint_quad(gpui::fill(bar, Hsla { a: 0.6 * shown * accent.a, ..accent }).corner_radii(px(WIDE_BAR / 2.0)));
    }
}

/// How wide a block `natural` wide shows when its column is `inner` and
/// `room` is offered: `None` when it fits the column or no more room is
/// offered, else up to `room` (it scrolls sideways past that).
fn spread_wide(natural: f32, inner: f32, room: f32) -> Option<f32> {
    (natural - inner > WIDE_MIN && room > inner).then(|| natural.min(room))
}

#[test]
fn a_wide_formula_spreads_into_the_offered_room() {
    // No room, or a formula that fits: the column, as before.
    assert_eq!(spread_wide(900.0, 600.0, 0.0), None);
    assert_eq!(spread_wide(500.0, 600.0, 1000.0), None);
    assert_eq!(spread_wide(900.0, 600.0, 580.0), None);
    // Room enough to show it all, or only part (it still scrolls).
    assert_eq!(spread_wide(900.0, 600.0, 1000.0), Some(900.0));
    assert_eq!(spread_wide(1200.0, 600.0, 1000.0), Some(1000.0));
}

/// Where a figure `width` wide starts across its item, in the block's own
/// (unscrolled) coordinates: centred when it fits, at the start when wide.
fn figure_left(placed: &PlacedItem, width: f32) -> f32 {
    if width - placed.width > WIDE_MIN { 0.0 } else { (placed.width - width) / 2.0 }
}

/// `rect` cut to the visible part of a wide block (`left..right` across),
/// or `None` when it is all scrolled away.
fn clip_across(rect: (f32, f32, f32, f32), left: f32, right: f32) -> Option<(f32, f32, f32, f32)> {
    let (x, y, w, h) = rect;
    let start = x.max(left);
    let end = (x + w).min(right);
    (end > start).then_some((start, y, end - start, h))
}

mod presenter;

/// A page laid out at a width.
#[derive(Default)]
pub struct PageLayout {
    pub(crate) slide: bool,
    pub width: f32,
    pub height: f32,
    pub items: Vec<PlacedItem>,
    /// Card rectangles (x, y, w, h) with the card's index.
    pub cards: Vec<(usize, f32, f32, f32, f32)>,
    /// How far each wide block (by item index) is scrolled sideways. Only
    /// these offsets change on a sideways scroll, never the layout; read
    /// through `shift_at`, which clamps them to the block's overflow.
    pub shift: std::collections::HashMap<usize, f32>,
    /// Room added above a presented deck's controls to fill the screen.
    pub(crate) stretch: f32,
}

pub const CARD_PAD: f32 = 16.0;

/// A card's padding above and below its content: GTK's `close_callout`
/// (13 and 14 px, plus the callout's last child's .3em), else `CARD_PAD`.
pub fn card_pads(kind: &CardKind, k: f32) -> (f32, f32) {
    match kind {
        CardKind::Callout { icon_size, .. } => (13.0 * k, 14.0 * k + 0.3 * icon_size / (1.15 * 0.89)),
        CardKind::Quote { .. } => (13.0 * k, 14.0 * k),
        _ => (CARD_PAD * k, CARD_PAD * k),
    }
}
/// GTK's picture frame corner.
pub const FRAME_RADIUS: f32 = 12.0;
pub(crate) const CELL_PAD_X: f32 = 12.0;
pub(crate) const CELL_PAD_Y: f32 = 9.0;
/// GTK's callout icon for reading text `em` pixels high: 1.15em of the
/// title's 0.89em.
pub fn callout_icon_size(em: f32) -> f32 {
    1.15 * 0.89 * em
}

/// How far past the text's edge a callout's icon starts: a part of the icon,
/// so that it magnifies with the page.
pub fn callout_icon_offset(icon_size: f32) -> f32 {
    0.43 * icon_size
}

/// Where a callout's title starts after its icon: the icon's offset, the icon
/// and GTK's .5em gap. All of it scales with the text, so a zoom preview and
/// the settled page put the title in the same place.
pub fn callout_title_inset(em: f32) -> f32 {
    let icon = callout_icon_size(em);
    callout_icon_offset(icon) + icon + 0.5 * 0.89 * em
}

impl Page {
    /// The factor for the page's fixed metrics.
    pub(crate) fn k(&self) -> f32 {
        if self.zoom > 0.0 { self.zoom } else { 1.0 }
    }

    pub fn layout(&self, width: f32, window: &mut Window) -> PageLayout {
        self.layout_reusing(width, window, &[], Vec::new())
    }

    /// `layout`, keeping shaped lines: item `i` takes its layout from
    /// `old` (the items of the last layout, at this same `width`) when
    /// `reuse[i]` names the old item that lays out the same, with its text
    /// offsets moved by the delta given (`crate::incremental`). The rest
    /// are shaped anew, and every item's place is worked out again, which
    /// is cheap next to shaping.
    pub fn layout_reusing(&self, width: f32, window: &mut Window, reuse: &[Option<(usize, isize)>], old: Vec<PlacedItem>) -> PageLayout {
        self.layout_with_room(width, 0.0, window, reuse, old)
    }

    /// `layout_reusing`, with a display formula wider than its column free
    /// to spread to `room` across, centred on it, into the page's margins
    /// (GTK `ReaderView::set_wide_room`: zoomed out, a wide formula keeps
    /// its size on screen and shows more of itself; prose never moves).
    /// `room` 0 offers none.
    pub fn layout_with_room(&self, width: f32, room: f32, window: &mut Window, reuse: &[Option<(usize, isize)>], old: Vec<PlacedItem>) -> PageLayout {
        let k = self.k();
        let mut old: Vec<Option<PlacedItem>> = old.into_iter().map(Some).collect();
        let mut out = PageLayout { width, ..Default::default() };
        let mut y = 0.0f32;
        let mut previous_below = 0.0f32;
        let mut previous_card: Option<usize> = None;
        for (index, item) in self.items.iter().enumerate() {
            // A card's padding opens above its first item and closes below its last.
            let is_child_of = |child: Option<usize>, parent: Option<usize>| match (child, parent) {
                (Some(c), Some(p)) => self.cards.get(c).is_some_and(|card| card.parent == Some(p)),
                _ => false,
            };
            let opens = item.card.is_some() && item.card != previous_card && !is_child_of(previous_card, item.card);
            let closes = previous_card.is_some() && item.card != previous_card && !is_child_of(item.card, previous_card);
            let mut gap = if index == 0 { item.above.min(8.0 * k) } else { previous_below.max(item.above) };
            if opens || closes {
                gap = gap.max(12.0 * k);
            }
            if closes {
                if let Some(prev) = previous_card {
                    y += card_pads(&self.cards[prev].kind, k).1;
                    if let Some(parent) = self.cards[prev].parent {
                        if item.card != Some(parent) && !is_child_of(item.card, Some(parent)) {
                            y += card_pads(&self.cards[parent].kind, k).1;
                        }
                    }
                }
            }
            y += gap;
            if opens {
                y += item.card.map_or(CARD_PAD * k, |card| card_pads(&self.cards[card].kind, k).0);
                if matches!(item.card.map(|i| &self.cards[i].kind), Some(CardKind::StepDeck { .. })) {
                    y += 20.0 * k;
                }
            }
            let x = item.left;
            let inner = (width - item.left - item.right).max(40.0 * k);
            let kept = reuse.get(index).copied().flatten()
                .and_then(|(at, delta)| old.get_mut(at).and_then(Option::take).map(|placed| (placed, delta)))
                .filter(|(placed, _)| placed.width == inner);
            let (placed, height) = match kept {
                Some((mut kept, delta)) => {
                    kept.shift_offsets(delta);
                    (kept.placed, kept.height)
                }
                None => place(item, inner, k, window),
            };
            let (x, shown, height) = match &placed {
                Placed::Figure { width: natural, height: drawn } if item.scrolls => match spread_wide(*natural, inner, room) {
                    Some(shown) => {
                        let room = if natural - shown > WIDE_MIN { WIDE_ROOM * k } else { 0.0 };
                        let number = match &item.kind {
                            ItemKind::Figure { caption: Some(tag), .. } => tag.below(shown, *natural),
                            _ => 0.0,
                        };
                        (x - (shown - inner) / 2.0, shown, drawn + room + number)
                    }
                    None => (x, inner, height),
                },
                _ => (x, inner, height),
            };
            out.items.push(PlacedItem { x, y, width: shown, height, placed });
            y += height;
            if item.underline.is_some() {
                y += out.items.last().map_or(0.0, PlacedItem::rule_gap) + k;
            }
            previous_below = item.below;
            previous_card = item.card;
        }
        if let Some(prev) = previous_card {
            y += card_pads(&self.cards[prev].kind, k).1;
            if let Some(parent) = self.cards[prev].parent {
                y += card_pads(&self.cards[parent].kind, k).1;
            }
        }
        out.height = y + previous_below.min(24.0 * k);
        for (index, item) in self.items.iter().enumerate() {
            if let ItemKind::StepNav(nav) = &item.kind {
                out.arrange_step(self, index, nav, false, window);
            }
        }
        let bounds = self.card_spans();
        for (card, span) in bounds.into_iter().enumerate() {
            let Some((first, last, min_left, min_right)) = span else { continue };
            let extra_top = if matches!(self.cards[card].kind, CardKind::StepDeck { .. }) { 20.0 * k } else { 0.0 };
            let (pad_top, pad_bottom) = card_pads(&self.cards[card].kind, k);
            let top = out.items[first].y - pad_top - extra_top;
            let bottom = out.items[last].y + out.items[last].height + pad_bottom;
            let left = (min_left - CARD_PAD * k).max(0.0);
            let right_margin = (min_right - CARD_PAD * k).max(0.0);
            out.cards.push((card, left, top, (width - left - right_margin).max(0.0), bottom - top));
        }
        out
    }

    pub(crate) fn card_spans(&self) -> Vec<Option<(usize, usize, f32, f32)>> {
        // Track every card's span including any nested cards (parents paint first).
        let mut bounds: Vec<Option<(usize, usize, f32, f32)>> = vec![None; self.cards.len()];
        for (index, item) in self.items.iter().enumerate() {
            let mut cursor = item.card;
            let mut hops = 0;
            while let Some(card) = cursor {
                if hops >= self.cards.len() {
                    break;
                }
                hops += 1;
                let entry = &mut bounds[card];
                match entry {
                    Some((first, last, min_left, min_right)) => {
                        *first = (*first).min(index);
                        *last = (*last).max(index);
                        *min_left = min_left.min(item.left);
                        *min_right = min_right.min(item.right);
                    }
                    None => *entry = Some((index, index, item.left, item.right)),
                }
                cursor = self.cards[card].parent;
            }
        }
        bounds
    }

    /// Where the task box whose text starts at `offset` in item `index`
    /// sits in the note's Markdown, as an offset on the task's line. The
    /// editor's page text is the note, so in Live that is the box's own `[`.
    /// Read's text is what it shows: there it is where the list item starts
    /// in the note (`Item::anchor`, the block's `source_start`), as GTK's
    /// `tick_task` maps through its anchors. `None` inside a step deck,
    /// whose blocks are parsed from the deck's own text, not the note's.
    pub fn task_source(&self, index: usize, offset: usize, read: bool) -> Option<usize> {
        let item = self.items.get(index)?;
        let mut cursor = item.card;
        let mut hops = 0;
        while let Some(card) = cursor {
            let card = self.cards.get(card)?;
            if matches!(card.kind, CardKind::StepDeck { .. }) || hops > self.cards.len() {
                return None;
            }
            hops += 1;
            cursor = card.parent;
        }
        if read { item.anchor } else { Some(offset) }
    }
}

/// One item's own layout `inner` wide, before it is placed: what it
/// shows and its height.
fn place(item: &Item, inner: f32, k: f32, window: &mut Window) -> (Placed, f32) {
    let start = item.source.start;
    match &item.kind {
        ItemKind::Text(paragraphs) => {
            let mut lines = Vec::with_capacity(paragraphs.len());
            let mut h = 0.0;
            // Label rows (the properties card) share one value column.
            let column = paragraphs.iter().filter(|p| p.label > 0.0)
                .map(|p| richtext::label_width(p, window).max(p.label))
                .fold(0.0f32, f32::max)
                .min(inner * 0.45);
            for paragraph in paragraphs {
                let first = paragraph.pieces.first().map_or(start, |p| p.source().start);
                let layout = if paragraph.label > 0.0 {
                    let mut row = paragraph.clone();
                    row.label = column;
                    row.indent = column;
                    richtext::layout(&row, inner, first, window)
                } else {
                    richtext::layout(paragraph, inner, first, window)
                };
                lines.push((h, layout));
                h += lines.last().unwrap().1.height;
            }
            (Placed::Text(lines), h)
        }
        ItemKind::Figure { natural, caption, .. } => {
            // A display formula keeps its size and scrolls (never
            // shrunk); a picture fits the column.
            let (w, h) = if item.scrolls && natural.0 > 0.0 && natural.1 > 0.0 { *natural } else { fit(*natural, inner) };
            let room = if w - inner > WIDE_MIN { WIDE_ROOM * k } else { 0.0 };
            let number = caption.as_ref().map_or(0.0, |tag| tag.below(inner, w));
            (Placed::Figure { width: w, height: h }, h + room + number)
        }
        ItemKind::Rule { .. } => (Placed::Rule, k),
        ItemKind::Table(table) => {
            let (columns, rows, h) = layout_table(table, inner, start, window);
            let total = columns.last().map_or(0.0, |(x, w)| x + w);
            let room = if total - inner > WIDE_MIN { WIDE_ROOM * k } else { 0.0 };
            (Placed::Table { columns, rows }, h + room)
        }
        ItemKind::StepNav(nav) => {
            let shaped = layout_step_nav(nav, inner, k, window);
            (Placed::StepNav(Box::new(shaped)), STEP_HEIGHT * k)
        }
        ItemKind::StepHead(head) => {
            let placed = layout_step_head(head, inner, k, window);
            (Placed::StepHead(Box::new(placed)), if head.overlay { 0.0 } else { STEP_HEAD * k })
        }
        ItemKind::CodeHead(head) => {
            let placed = layout_code_head(head, inner, k, window);
            (Placed::CodeHead(Box::new(placed)), code_head_height(head.em))
        }
    }
}

// Keep the indicator centred between equal hit targets. When translations
// or UI scaling leave too little space, use directional chevrons instead.
fn step_space(width: f32, label: f32) -> (f32, bool, f32) {
    let full = (label + 32.0).max(96.0);
    let compact = full * 2.0 + 80.0 > width;
    let button = if compact { 48.0_f32.min((width - 8.0).max(0.0) / 2.0) } else { full };
    (button, compact, (width - button * 2.0 - 24.0).max(0.0))
}

#[test]
fn step_targets_leave_space_for_progress_at_narrow_widths() {
    for width in [72.0, 150.0, 256.0, 350.0, 620.0] {
        for label in [48.0, 135.0, 280.0] {
            let (button, compact, room) = step_space(width, label);
            assert!(2.0 * button + room + 8.0 <= width);
            assert!(compact || button >= label + 32.0);
            assert!(button >= 32.0);
        }
    }
}

/// The pill's label shaped, as `layout_step_head` shapes it (for the room
/// a title keeps free).
pub fn step_head_label(label: SharedString, size: f32, color: Hsla, window: &mut Window) -> gpui::ShapedLine {
    let font = gpui::Font { family: crate::fonts::SANS.into(), features: Default::default(), fallbacks: None, weight: gpui::FontWeight(650.0), style: gpui::FontStyle::Normal };
    let run = gpui::TextRun { len: label.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(label, px(size), &[run], None)
}

fn layout_step_head(head: &StepHead, width: f32, k: f32, window: &mut Window) -> StepHeadPlaced {
    let label = step_head_label(head.label.clone(), head.font_size, head.text, window);
    let side = STEP_HEAD * k;
    let pill_width = f32::from(label.width) + 20.0 * k;
    let present = (width - side, 0.0, side, side);
    let pill = (present.0 - 8.0 * k - pill_width, (STEP_HEAD - STEP_PILL_HEIGHT) * k / 2.0, pill_width, STEP_PILL_HEIGHT * k);
    let mirror = |r: (f32, f32, f32, f32)| if crate::i18n::rtl() { (width - r.0 - r.2, r.1, r.2, r.3) } else { r };
    let edit = head.edit.then(|| (pill.0 - 8.0 * k - side, 0.0, side, side));
    StepHeadPlaced { label, pill: mirror(pill), present: mirror(present), edit: edit.map(mirror) }
}

fn layout_code_head(head: &CodeHead, width: f32, k: f32, window: &mut Window) -> CodeHeadPlaced {
    let fs = 0.9 * head.em;
    let height = code_head_height(head.em);
    let shape = |text: SharedString, family: &'static str, weight: f32, color: Hsla| {
        let font = gpui::Font { family: family.into(), features: Default::default(), fallbacks: None, weight: gpui::FontWeight(weight), style: gpui::FontStyle::Normal };
        let run = gpui::TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(text, px(fs), &[run], None)
    };
    let language = shape(head.language.clone(), crate::fonts::MONO, 700.0, head.accent);
    let lines = shape(head.lines.clone(), crate::fonts::SANS, 500.0, head.muted);
    let mid = height / 2.0;
    let start = 0.3 * head.em + 0.15 * fs;
    let well_d = 1.75 * fs;
    let well = (start, mid - well_d / 2.0, well_d, well_d);
    let chip_h = 1.6 * fs;
    let chip_w = f32::from(language.width) + 1.4 * fs;
    let chip = (well.0 + well_d + 10.0 * k, mid - chip_h / 2.0, chip_w, chip_h);
    let count_x = chip.0 + chip_w + 10.0 * k;
    let button = 2.1 * fs;
    let copy = (width - 0.3 * head.em - button, mid - button / 2.0, button, button);
    let run = head.python.then(|| (copy.0 - 8.0 * k - button, copy.1, button, button));
    let mirror = |r: (f32, f32, f32, f32)| if crate::i18n::rtl() { (width - r.0 - r.2, r.1, r.2, r.3) } else { r };
    let count_x = if crate::i18n::rtl() { width - count_x - f32::from(lines.width) } else { count_x };
    CodeHeadPlaced { language, lines, well: mirror(well), chip: mirror(chip), count_x, run: run.map(mirror), copy: mirror(copy) }
}

fn layout_step_nav(nav: &StepNav, width: f32, k: f32, window: &mut Window) -> StepNavPlaced {
    let text_system = window.text_system();
    let font = gpui::Font {
        family: crate::fonts::SANS.into(),
        features: Default::default(),
        fallbacks: None,
        weight: gpui::FontWeight(650.0),
        style: gpui::FontStyle::Normal,
    };
    let shape = |text: SharedString, color: Hsla| {
        let len = text.len();
        let run = gpui::TextRun { len, font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
        text_system.shape_line(text, px(nav.font_size), &[run], None)
    };
    let prev_color = if nav.current > 0 { nav.primary } else { Hsla { a: 0.45, ..nav.muted } };
    let next_color = if nav.current + 1 < nav.count { nav.on_primary } else { Hsla { a: 0.45, ..nav.muted } };
    let rtl = crate::i18n::rtl();
    // With GTK's chevrons, pointing the way each goes.
    let (back, on) = if rtl { ("›", "‹") } else { ("‹", "›") };
    let mut prev = shape(format!("{back}  {}", nav.prev).into(), prev_color);
    let mut next = shape(format!("{}  {on}", nav.next).into(), next_color);
    // Worked out at 100 %, then magnified.
    let (button, compact, room) = step_space(width / k, f32::from(prev.width.max(next.width)) / k);
    let (button, room) = (button * k, room * k);
    let height = STEP_HEIGHT * k;
    if compact {
        prev = shape(if rtl { "›" } else { "‹" }.into(), prev_color);
        next = shape(if rtl { "‹" } else { "›" }.into(), next_color);
    }
    let left = (0.0, 0.0, button, height);
    let right = (width - button, 0.0, button, height);
    let (prev_rect, next_rect) = if rtl { (right, left) } else { (left, right) };
    let mut dots = Vec::new();
    let total = (14.0 * nav.count as f32 + 8.0) * k;
    let track = (nav.count > 15 && room >= 32.0 * k).then_some(((width - room) / 2.0, room));
    let counter = if track.is_some() {
        None
    } else if nav.count <= 15 && total <= room {
        let mut x = (width - total) / 2.0;
        for index in 0..nav.count {
            let dw = k * if index == nav.current { 22.0 } else { 6.0 };
            dots.push((if rtl { width - x - dw } else { x }, height * 0.5 - 3.0 * k, dw, 6.0 * k, index));
            x += dw + 8.0 * k;
        }
        None
    } else {
        let label = shape(format!("{} / {}", nav.current + 1, nav.count).into(), nav.muted);
        (f32::from(label.width) <= room).then_some(label)
    };
    StepNavPlaced { prev, next, counter, prev_rect, next_rect, dots, track }
}

/// A picture's size in a column: its own size, smaller to fit.
pub fn fit(natural: (f32, f32), width: f32) -> (f32, f32) {
    let (w, h) = natural;
    if w <= 0.0 || h <= 0.0 {
        return (width.min(240.0), 24.0);
    }
    if w <= width {
        (w, h)
    } else {
        (width, h * width / w)
    }
}

fn layout_table(table: &Table, width: f32, start: usize, window: &mut Window) -> (Vec<(f32, f32)>, Vec<(f32, f32, Vec<Layout>)>, f32) {
    let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    // Each column as the shared rule measures it: the longest cell on one
    // line, its longest word (GTK's 76 to 260 px at 16 px) and its widest
    // formula or picture, which never shrinks.
    // GTK's numbers: a cell asks for its words and 29 px, its longest word
    // and 32 px (76 to 260), a formula and 32 px.
    let s = table.scale;
    let mut measures = vec![ColumnMeasure { longest_word: 0.0, widest_object: 0.0, one_line: 0.0 }; columns];
    for row in &table.rows {
        for (column, cell) in row.iter().enumerate() {
            let layout = richtext::layout(&cell.paragraph, 10_000.0, start, window);
            let used = layout.lines.iter().map(|l| l.fragments.last().map_or(0.0, |f| f.x + f.width)).fold(0.0, f32::max);
            let measure = &mut measures[column];
            measure.one_line = measure.one_line.max(used + 29.0 * s);
            for fragment in layout.lines.iter().flat_map(|line| &line.fragments) {
                let padded = fragment.width + 32.0 * s;
                match fragment.kind {
                    richtext::FragmentKind::Text { .. } => {
                        let word = padded.clamp(76.0 * s, 260.0 * s);
                        measure.longest_word = measure.longest_word.max(word);
                    }
                    _ => measure.widest_object = measure.widest_object.max(padded),
                }
            }
        }
    }
    for measure in &mut measures {
        measure.one_line = measure.one_line.max(measure.longest_word);
    }
    // GTK's `balance`: the one rule every Reze reader shares (it scrolls
    // sideways when even the least widths do not fit).
    let (widths, _) = table_column_widths(&measures, width, 16.0 * s);
    let mut x = 0.0;
    let mut placed_columns = Vec::with_capacity(columns);
    for w in &widths {
        placed_columns.push((x, *w));
        x += w;
    }
    let mut rows = Vec::with_capacity(table.rows.len());
    let mut y = 0.0;
    for row in &table.rows {
        if !rows.is_empty() {
            y += TABLE_ROW_GAP * s;
        }
        let mut layouts = Vec::with_capacity(row.len());
        let mut tallest = 0.0f32;
        for (column, cell) in row.iter().enumerate() {
            let layout = richtext::layout(&cell.paragraph, (widths[column] - 2.0 * CELL_PAD_X * s).max(10.0), start, window);
            tallest = tallest.max(layout.height);
            layouts.push(layout);
        }
        let h = tallest + 2.0 * CELL_PAD_Y * s;
        rows.push((y, h, layouts));
        y += h;
    }
    (placed_columns, rows, y)
}

impl PageLayout {
    /// How far wide block `index` is scrolled sideways (0 for any other).
    pub fn shift_at(&self, index: usize) -> f32 {
        let Some(placed) = self.items.get(index) else { return 0.0 };
        clamp_shift(self.shift.get(&index).copied().unwrap_or(0.0), placed.overflow())
    }

    /// Scroll wide block `index` to `shift` (clamped); whether it moved.
    pub fn set_shift(&mut self, index: usize, shift: f32) -> bool {
        let Some(overflow) = self.items.get(index).map(PlacedItem::overflow) else { return false };
        let before = self.shift_at(index);
        let next = clamp_shift(shift, overflow);
        if next > 0.0 {
            self.shift.insert(index, next);
        } else {
            self.shift.remove(&index);
        }
        (next - before).abs() > 0.01
    }

    /// The wide block (one wider than the column) under page point `at`,
    /// its indicator's room included.
    pub fn wide_at(&self, at: Point<f32>) -> Option<usize> {
        let index = self.item_at_point(at)?;
        let placed = &self.items[index];
        let inside = at.y >= placed.y && at.y <= placed.y + placed.height && at.x >= placed.x && at.x <= placed.x + placed.width;
        (inside && placed.overflow() > 0.0).then_some(index)
    }

    /// The wide block whose indicator strip (the room under it) is at `at`.
    pub fn wide_strip_at(&self, at: Point<f32>) -> Option<usize> {
        let index = self.wide_at(at)?;
        let placed = &self.items[index];
        (at.y >= placed.y + placed.content_height()).then_some(index)
    }

    /// Where figure `index`, `width` wide, starts on the page, scrolled.
    pub(crate) fn figure_x(&self, index: usize, width: f32) -> f32 {
        let placed = &self.items[index];
        placed.x + figure_left(placed, width) - self.shift_at(index)
    }

    /// The item under page point `at` (or the nearest one above it).
    pub fn item_at(&self, y: f32) -> Option<usize> {
        if self.slide { return self.nearest_slide_item(point(self.width / 2.0, y)); }
        if self.items.is_empty() {
            return None;
        }
        let i = self.items.partition_point(|item| item.y + item.height <= y);
        let Some(item) = self.items.get(i) else { return self.items.len().checked_sub(1) };
        if y < item.y && i > 0 {
            let above = &self.items[i - 1];
            if y - (above.y + above.height) <= item.y - y { return Some(i - 1); }
        }
        Some(i)
    }

    /// Preserve the same fraction of the block under the viewport centre
    /// when zoom or a resize changes wrapping. Edits use the caret instead.
    pub fn reflow_scroll(&self, next: &Self, scroll: f32, centre: f32) -> f32 {
        if scroll <= 0.0 || self.items.len() != next.items.len() {
            return scroll;
        }
        let Some(i) = self.item_at(scroll + centre) else { return scroll };
        let old = &self.items[i];
        let new = &next.items[i];
        (old.reflow_y(new, scroll + centre) - centre).max(0.0)
    }

    /// Page items are ordered by vertical position, even when Markdown
    /// source ranges are out of order (figures and tables).
    pub fn visible_items(&self, top: f32, bottom: f32) -> Range<usize> {
        if self.slide {
            let visible = |item: &PlacedItem| item.y + item.height >= top && item.y <= bottom;
            let Some(first) = self.items.iter().position(visible) else { return 0..0 };
            return first..self.items.iter().rposition(visible).unwrap() + 1;
        }
        let first = self.items.partition_point(|item| item.y + item.height < top);
        let after = self.items.partition_point(|item| item.y <= bottom);
        first..after.max(first)
    }

    /// The text offset at page point `at`.
    pub fn offset_at(&self, page: &Page, at: Point<f32>) -> usize {
        let Some(index) = self.item_at_point(at) else { return 0 };
        let placed = &self.items[index];
        let item = &page.items[index];
        // In the block's own coordinates: a wide block's scroll undone.
        let local = point(at.x - placed.x + self.shift_at(index), at.y - placed.y);
        match &placed.placed {
            Placed::Text(lines) => {
                if local.y < 0.0 {
                    return lines.first().map_or(item.source.start, |(_, l)| l.offset_at(point(local.x, 0.0)));
                }
                let line = lines.iter().rposition(|(top, _)| local.y >= *top).unwrap_or(0);
                let (top, layout) = &lines[line];
                layout.offset_at(point(local.x, local.y - top))
            }
            Placed::Table { columns, rows } => {
                let row = rows.iter().rposition(|(top, ..)| local.y >= *top).unwrap_or(0);
                let column = columns.iter().rposition(|(left, _)| local.x >= *left).unwrap_or(0);
                match rows.get(row).and_then(|(top, height, cells)| cells.get(column).map(|cell| (top, height, cell))) {
                    Some((top, height, cell)) => {
                        let (dx, dy) = cell_origin(table_scale(&item.kind), *height, cell.height);
                        cell.offset_at(point(local.x - columns[column].0 - dx, local.y - top - dy))
                    }
                    None => item.source.start,
                }
            }
            Placed::Figure { .. } | Placed::Rule | Placed::StepNav(_) | Placed::StepHead(_) | Placed::CodeHead(_) => {
                if local.y < placed.height / 2.0 {
                    item.source.start
                } else {
                    item.source.end
                }
            }
        }
    }

    /// The link at page point `at`.
    pub fn link_at(&self, page: &Page, at: Point<f32>) -> Option<SharedString> {
        let index = self.item_at_point(at)?;
        let placed = &self.items[index];
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        // A wide block's hidden part is not under the pointer.
        if placed.overflow() > 0.0 && (at.x < placed.x || at.x > placed.x + placed.width) {
            return None;
        }
        let local = point(at.x - placed.x + self.shift_at(index), at.y - placed.y);
        match (&placed.placed, &page.items[index].kind) {
            (Placed::Text(lines), _) => {
                let line = lines.iter().rposition(|(top, _)| local.y >= *top)?;
                let (top, layout) = &lines[line];
                layout.link_at(point(local.x, local.y - top))
            }
            (Placed::Figure { width, .. }, ItemKind::Figure { link, .. }) => {
                let left = figure_left(placed, *width);
                (local.x >= left && local.x <= left + width).then(|| link.clone()).flatten()
            }
            (Placed::Table { columns, rows }, _) => {
                let row = rows.iter().rposition(|(top, ..)| local.y >= *top)?;
                let column = columns.iter().rposition(|(left, _)| local.x >= *left)?;
                let (top, height, cells) = &rows[row];
                let cell = cells.get(column)?;
                let (dx, dy) = cell_origin(table_scale(&page.items[index].kind), *height, cell.height);
                cell.link_at(point(local.x - columns[column].0 - dx, local.y - top - dy))
            }
            (Placed::StepNav(placed_nav), ItemKind::StepNav(nav)) => {
                let in_rect = |r: (f32, f32, f32, f32)| local.x >= r.0 && local.x <= r.0 + r.2 && local.y >= r.1 && local.y <= r.1 + r.3;
                if nav.current > 0 && in_rect(placed_nav.prev_rect) {
                    return Some(SharedString::from(format!("{}{}:{}", crate::read::STEP_LINK, nav.deck, nav.current - 1)));
                }
                if nav.current + 1 < nav.count && in_rect(placed_nav.next_rect) {
                    return Some(SharedString::from(format!("{}{}:{}", crate::read::STEP_LINK, nav.deck, nav.current + 1)));
                }
                for (dx, _, dw, _, target) in &placed_nav.dots {
                    if local.x >= *dx - 4.0 && local.x <= *dx + *dw + 4.0 {
                        return Some(SharedString::from(format!("{}{}:{}", crate::read::STEP_LINK, nav.deck, target)));
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The task box under page point `at`: an offset in the note's
    /// Markdown on the task's line (see `Page::task_source`; `read` for
    /// Read's page) and whether the box is ticked. Only the box's column on
    /// its line reaches it (GTK: Read's box glyph and its gap; Live's box
    /// with 30 % slack, which the 1.3em column covers across).
    pub fn task_at(&self, page: &Page, at: Point<f32>, read: bool) -> Option<(usize, bool)> {
        let index = self.item_at_point(at)?;
        let placed = &self.items[index];
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        let Placed::Text(lines) = &placed.placed else { return None };
        let local = point(at.x - placed.x, at.y - placed.y);
        let line = lines.iter().rposition(|(top, _)| local.y >= *top)?;
        let (top, layout) = &lines[line];
        let (offset, done) = layout.task_at(point(local.x, local.y - top))?;
        Some((page.task_source(index, offset, read)?, done))
    }

    /// The picture or diagram at page point `at` that opens in the viewer
    /// (one inside a link follows the link instead), with what it shows.
    /// The step deck under `at`: (deck, shown step, steps), from its card
    /// and its Previous/Next row.
    pub fn deck_at(&self, page: &Page, at: Point<f32>) -> Option<(usize, usize, usize)> {
        let card = self.cards.iter().rev().find(|(card, x, y, w, h)| {
            matches!(page.cards[*card].kind, CardKind::StepDeck { .. }) && at.x >= *x && at.x <= x + w && at.y >= *y && at.y <= y + h
        })?.0;
        page.items.iter().find_map(|item| match &item.kind {
            ItemKind::StepNav(nav) if item.card == Some(card) => Some((nav.deck, nav.current, nav.count)),
            _ => None,
        })
    }

    /// The deck whose Present button is under `at`.
    pub fn present_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        self.items.iter().zip(&page.items).find_map(|(placed, item)| {
            let (Placed::StepHead(head), ItemKind::StepHead(spec)) = (&placed.placed, &item.kind) else { return None };
            let (x, y, w, h) = head.present;
            let (x, y) = (placed.x + x, placed.y + y);
            (at.x >= x && at.x <= x + w && at.y >= y && at.y <= y + h).then_some(spec.deck)
        })
    }

    /// Whether page point `at` is over words (an I-beam), not a margin or
    /// a picture (an arrow).
    pub fn text_at(&self, at: Point<f32>) -> bool {
        self.item_at_point(at).and_then(|index| self.items.get(index)).is_some_and(|placed| {
            matches!(placed.placed, Placed::Text(_) | Placed::Table { .. })
                && at.x >= placed.x && at.x <= placed.x + placed.width
                && at.y >= placed.y && at.y <= placed.y + placed.height
        })
    }

    /// Where the picture, formula or table under `at` starts in the note.
    pub fn object_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        let index = self.item_at_point(at)?;
        let (placed, item) = (self.items.get(index)?, page.items.get(index)?);
        let inside = at.y >= placed.y && at.y <= placed.y + placed.height && at.x >= placed.x && at.x <= placed.x + placed.width;
        (inside && matches!(item.kind, ItemKind::Figure { .. } | ItemKind::Table(_))).then_some(item.source.start)
    }

    /// Live's "Edit table Markdown" button, beside table `index`'s Copy.
    pub fn table_edit_rect(&self, index: usize) -> Option<(f32, f32, f32)> {
        self.table_tool(index, true, true)
    }

    /// The offset of the deck whose Edit button is under `at` (Live).
    pub fn edit_step_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        self.items.iter().zip(&page.items).find_map(|(placed, item)| {
            let Placed::StepHead(head) = &placed.placed else { return None };
            let (x, y, w, h) = head.edit?;
            let (x, y) = (placed.x + x, placed.y + y);
            (at.x >= x && at.x <= x + w && at.y >= y && at.y <= y + h).then_some(item.source.start)
        })
    }

    /// The code header control under `at`: Copy, Run, or the fold row.
    pub fn code_head_at(&self, page: &Page, at: Point<f32>) -> Option<CodeHit> {
        let index = self.item_at_point(at)?;
        let (placed, item) = (&self.items[index], &page.items[index]);
        let (Placed::CodeHead(head), ItemKind::CodeHead(spec)) = (&placed.placed, &item.kind) else { return None };
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        let inside = |r: (f32, f32, f32, f32)| at.x >= placed.x + r.0 && at.x <= placed.x + r.0 + r.2;
        if inside(head.copy) {
            return Some(CodeHit::Copy(spec.number));
        }
        if head.run.is_some_and(inside) {
            return Some(CodeHit::Run(spec.number));
        }
        // The summary: from the caret to the end of the line count.
        let (left, right) = (head.well.0.min(head.count_x), (head.chip.0 + head.chip.2).max(head.count_x + f32::from(head.lines.width)));
        (at.x >= placed.x + left - 4.0 && at.x <= placed.x + right + 8.0).then_some(CodeHit::Fold(spec.number))
    }

    /// The step dot under `at`, as far around it as a click reaches.
    pub fn dot_at(&self, page: &Page, at: Point<f32>) -> Option<CodeHit> {
        let index = self.item_at_point(at)?;
        let (placed, item) = (&self.items[index], &page.items[index]);
        let (Placed::StepNav(nav_placed), ItemKind::StepNav(nav)) = (&placed.placed, &item.kind) else { return None };
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        dot_under(&nav_placed.dots, at.x - placed.x).map(|step| CodeHit::Dot(nav.deck, step))
    }

    /// The table under `at`, by item index.
    pub fn table_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        let index = self.item_at_point(at)?;
        let placed = &self.items[index];
        let Placed::Table { columns, rows } = &placed.placed else { return None };
        let width = columns.last().map_or(0.0, |(x, w)| x + w);
        let height = rows.last().map_or(0.0, |(y, h, _)| y + h);
        let reach = (width + TABLE_GUTTER).min(placed.width);
        // Down to Live's Edit button under Copy on a one-row table.
        let height = height.max(2.0 * TABLE_COPY + TABLE_TOOL_GAP);
        let inside = at.x >= placed.x && at.x <= placed.x + reach && at.y >= placed.y && at.y <= placed.y + height;
        (inside && matches!(page.items[index].kind, ItemKind::Table(_))).then_some(index)
    }

    /// Where table `index`'s Copy button sits: (x, y, side) on the page
    /// (`live`: beside Live's Edit button).
    pub fn table_copy_rect(&self, index: usize, live: bool) -> Option<(f32, f32, f32)> {
        self.table_tool(index, live, false)
    }

    fn table_tool(&self, index: usize, live: bool, edit: bool) -> Option<(f32, f32, f32)> {
        let placed = self.items.get(index)?;
        let Placed::Table { columns, .. } = &placed.placed else { return None };
        // A wide table's buttons sit over its visible corner.
        let width = columns.last().map_or(0.0, |(x, w)| x + w).min(placed.width);
        let (copy, pencil) = table_tools(width, placed.width, live);
        let (x, y) = if edit { pencil } else { copy };
        Some((placed.x + x, placed.y + y, TABLE_COPY))
    }

    pub fn scrub_at(&self, page: &Page, at: Point<f32>) -> Option<(usize, f32, f32, usize)> {
        let index = self.item_at_point(at)?;
        let item = self.items.get(index)?;
        let (Placed::StepNav(layout), ItemKind::StepNav(nav)) = (&item.placed, &page.items.get(index)?.kind) else { return None };
        let (left, width) = layout.track?;
        let start = item.x + left;
        ((start - 5.0..=start + width + 5.0).contains(&at.x) && (item.y..=item.y + item.height).contains(&at.y))
            .then_some((nav.deck, start, width, nav.count))
    }

    pub fn figure_at(&self, page: &Page, at: Point<f32>) -> Option<(std::sync::Arc<Viewable>, Option<std::sync::Arc<gpui::RenderImage>>)> {
        let index = self.figure_index_at(page, at)?;
        let ItemKind::Figure { content, view: Some(view), .. } = &page.items[index].kind else { return None };
        let image = match content {
            BoxContent::Image(image) => image.clone(),
            _ => None,
        };
        Some((view.clone(), image))
    }

    /// The picture or diagram (one the viewer opens) under `at`, by index.
    pub fn figure_index_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        let index = self.item_at_point(at)?;
        let placed = &self.items[index];
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        let (Placed::Figure { width, .. }, ItemKind::Figure { link: None, view: Some(_), .. }) = (&placed.placed, &page.items[index].kind) else {
            return None;
        };
        let left = self.figure_x(index, *width);
        // A wide formula is seen only through its block's window.
        let (from, to) = if placed.overflow() > 0.0 { (placed.x, placed.x + placed.width) } else { (left, left + width) };
        (at.x >= from && at.x <= to).then_some(index)
    }

    /// Where picture `index`'s hover Copy button sits: (x, y, side) on the
    /// page, at its top-right corner (GTK's `media_copy::attach_hover`: 36
    /// px, 10 px in; none on pictures under 48 × 32 or still drawing).
    pub fn figure_copy_rect(&self, page: &Page, index: usize) -> Option<(f32, f32, f32)> {
        let placed = self.items.get(index)?;
        let (Placed::Figure { width, height }, ItemKind::Figure { content: BoxContent::Image(Some(_)), view: Some(_), .. }) = (&placed.placed, &page.items.get(index)?.kind) else {
            return None;
        };
        if *width < 48.0 || *height < 32.0 || placed.overflow() > 0.0 {
            return None;
        }
        let x = self.figure_x(index, *width) + width - FIGURE_COPY - FIGURE_COPY_INSET;
        Some((x, placed.y + FIGURE_COPY_INSET, FIGURE_COPY))
    }

    /// Where the caret for `offset` is drawn: (x, y, height) on the page.
    pub fn caret(&self, page: &Page, offset: usize) -> (f32, f32, f32) {
        // The item holding the offset: the last one starting at or before it.
        let index = page
            .items
            .iter()
            .rposition(|item| item.source.start <= offset)
            .unwrap_or(0);
        let Some(placed) = self.items.get(index) else { return (0.0, 0.0, 20.0) };
        let item = &page.items[index];
        let shift = self.shift_at(index);
        match &placed.placed {
            Placed::Text(lines) => {
                let line = lines
                    .iter()
                    .rposition(|(_, layout)| layout.source.start <= offset)
                    .unwrap_or(0);
                let (top, layout) = &lines[line];
                let caret = layout.caret(offset, false);
                (placed.x + caret.x, placed.y + top + caret.y, caret.height)
            }
            Placed::Table { columns, rows } => {
                for (top, height, cells) in rows {
                    for (column, cell) in cells.iter().enumerate() {
                        if offset >= cell.source.start && offset <= cell.source.end {
                            let caret = cell.caret(offset, false);
                            let (dx, dy) = cell_origin(table_scale(&item.kind), *height, cell.height);
                            return (placed.x - shift + columns[column].0 + dx + caret.x, placed.y + top + dy + caret.y, caret.height);
                        }
                    }
                }
                (placed.x, placed.y, placed.height.min(24.0))
            }
            Placed::Figure { width, height } => {
                let left = placed.x + figure_left(placed, *width) - shift;
                let x = if offset >= item.source.end { left + width } else { left };
                (x, placed.y, *height)
            }
            Placed::Rule | Placed::StepNav(_) | Placed::StepHead(_) | Placed::CodeHead(_) => (placed.x, placed.y - 8.0, 16.0),
        }
    }

    /// Rectangles (page coordinates) covering `range`.
    pub fn range_rects(&self, page: &Page, range: Range<usize>) -> Vec<(f32, f32, f32, f32)> {
        let mut out = Vec::new();
        if range.is_empty() {
            return out;
        }
        for (index, placed) in self.items.iter().enumerate() {
            let item = &page.items[index];
            if item.source.end < range.start || item.source.start > range.end {
                continue;
            }
            match &placed.placed {
                Placed::Text(lines) => {
                    for (top, layout) in lines {
                        for (x, y, w, h) in richtext::range_rects(layout, range.clone()) {
                            out.push((placed.x + x, placed.y + top + y, w, h));
                        }
                    }
                }
                Placed::Table { columns, rows } => {
                    // Only the visible part of a wide table.
                    let left = placed.x - self.shift_at(index);
                    let wide = placed.overflow() > 0.0;
                    for (top, height, cells) in rows {
                        for (column, cell) in cells.iter().enumerate() {
                            let (dx, dy) = cell_origin(table_scale(&item.kind), *height, cell.height);
                            for (x, y, w, h) in richtext::range_rects(cell, range.clone()) {
                                let rect = (left + columns[column].0 + dx + x, placed.y + top + dy + y, w, h);
                                if !wide {
                                    out.push(rect);
                                } else if let Some(rect) = clip_across(rect, placed.x, placed.x + placed.width) {
                                    out.push(rect);
                                }
                            }
                        }
                    }
                }
                Placed::Figure { width, height } => {
                    if range.start <= item.source.start && range.end >= item.source.end {
                        let rect = (self.figure_x(index, *width), placed.y, *width, *height);
                        if placed.overflow() <= 0.0 {
                            out.push(rect);
                        } else if let Some(rect) = clip_across(rect, placed.x, placed.x + placed.width) {
                            out.push(rect);
                        }
                    }
                }
                Placed::Rule | Placed::StepNav(_) | Placed::StepHead(_) | Placed::CodeHead(_) => {}
            }
        }
        out
    }
}

/// Paint the page with its top left at `origin`, only what meets `clip`.
/// Wide blocks paint scrolled by their `layout.shift`, clipped to the
/// column, with `wide`'s edge fades and indicator.
#[allow(clippy::too_many_arguments)]
pub fn paint<'a>(page: &Page, layout: &PageLayout, origin: Point<Pixels>, clip: Bounds<Pixels>,
    window: &mut Window, cx: &mut App, wide: &WideLook, detail: impl Fn(usize) -> Option<&'a crate::crisp::Sharp>) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    // A wide block's window: its column, content and indicator room.
    let window_of = |placed: &PlacedItem| Bounds::new(at(placed.x, placed.y), size(px(placed.width), px(placed.height)));
    let visible = |y: f32, h: f32| !(origin.y + px(y) > clip.bottom() || origin.y + px(y + h) < clip.top());
    for (card, x, y, w, h) in &layout.cards {
        if !visible(*y, *h) {
            continue;
        }
        let card = &page.cards[*card];
        let bounds = Bounds::new(at(*x, *y), size(px(*w), px(*h)));
        match &card.kind {
            CardKind::Callout { accent, icon, icon_size } => {
                window.paint_quad(gpui::fill(bounds, card.fill).corner_radii(px(14.0)).border_widths(px(1.0)).border_color(Hsla { a: 0.36, ..*accent }));
                paint_callout_bar(bounds, *accent, window);
                if let Some(svg) = icon {
                    let ink = crate::palette::Palette::bytes(*accent);
                    let scale = window.scale_factor();
                    let side = *icon_size;
                    // Drawn at twice the device density, so zoom stays sharp (GTK).
                    if let Some(image) = crate::pictures::icon(svg, ink, (side * scale * 2.0).round() as u32) {
                        // Centred on the title's first line, as GTK.
                        let first = layout.items.partition_point(|item| item.y < *y);
                        let title = layout.items.get(first).and_then(|item| match &item.placed {
                            Placed::Text(lines) => lines.first().map(|(_, paragraph)| (paragraph, item.x, item.width)),
                            _ => None,
                        });
                        let line_h = title.and_then(|(paragraph, ..)| paragraph.lines.first()).map_or(side * 1.5, |line| line.height);
                        let first_y = layout.items.get(first).map_or(y + CARD_PAD * page.k(), |item| item.y);
                        let top = first_y + (line_h - side) / 2.0 + 0.5;
                        // A right-to-left title starts at the right: its icon mirrors.
                        let left = match title {
                            Some((paragraph, item_x, item_width)) if paragraph.rtl => item_x + item_width - (x + CARD_PAD * page.k() + callout_icon_offset(side) - item_x) - side,
                            _ => x + CARD_PAD * page.k() + callout_icon_offset(side),
                        };
                        let icon_bounds = Bounds::new(at(left, top), size(px(side), px(side)));
                        let _ = window.paint_image(icon_bounds, icon_bounds, Default::default(), image, 0, false);
                    }
                }
            }
            CardKind::Quote { accent } => {
                // A plain quote is quieter (GTK: border .3, bar .5).
                window.paint_quad(gpui::fill(bounds, card.fill).corner_radii(px(14.0)).border_widths(px(1.0)).border_color(Hsla { a: 0.3, ..*accent }));
                paint_callout_bar(bounds, Hsla { a: 0.5, ..*accent }, window);
            }
            CardKind::Code { fill, border } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(14.0)).border_widths(px(1.0)).border_color(*border));
            }
            CardKind::Properties { fill, border } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(16.0)).border_widths(px(1.0)).border_color(*border));
            }
            CardKind::StepDeck { fill, border, accent, progress } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(22.0)).border_widths(px(1.0)).border_color(*border));
                let k = page.k();
                let track_w = (*w - 40.0 * k).max(0.0);
                if track_w > 0.0 {
                    let track = Bounds::new(at(*x + 20.0 * k, *y + 15.0 * k), size(px(track_w), px(4.0 * k)));
                    window.paint_quad(gpui::fill(track, Hsla { a: 0.16, ..*accent }).corner_radii(px(2.0)));
                    let fill_w = (track_w * progress.clamp(0.0, 1.0)).max(8.0 * k).min(track_w);
                    let mut origin = track.origin;
                    if crate::i18n::rtl() { origin.x += px(track_w - fill_w); }
                    let bar = Bounds::new(origin, size(px(fill_w), px(4.0 * k)));
                    window.paint_quad(gpui::fill(bar, *accent).corner_radii(px(2.0)));
                }
            }
        }
    }
    // Painted after everything, over the text below its button.
    let mut code_tip: Option<(SharedString, Bounds<Pixels>)> = None;
    for index in layout.visible_items(f32::from(clip.top() - origin.y) - 12.0, f32::from(clip.bottom() - origin.y)) {
        let placed = &layout.items[index];
        let item = &page.items[index];
        match (&placed.placed, &item.kind) {
            (Placed::Text(lines), _) => {
                for (top, text) in lines {
                    richtext::paint(text, at(placed.x, placed.y + top), clip, window, cx);
                }
            }
            (Placed::Figure { width, height }, ItemKind::Figure { content, frame, caption, .. }) => {
                let bounds = Bounds::new(at(layout.figure_x(index, *width), placed.y), size(px(*width), px(*height)));
                let radius = px(if frame.is_some() { FRAME_RADIUS } else { 8.0 });
                let overflow = placed.overflow();
                let mask = (overflow > 0.0).then(|| gpui::ContentMask { bounds: window_of(placed) });
                let sharp = detail(index).filter(|_| matches!(content, BoxContent::Image(Some(_))));
                window.with_content_mask(mask, |window| {
                    if matches!(content, BoxContent::Image(None) | BoxContent::Empty) {
                        window.paint_quad(gpui::fill(bounds, gpui::hsla(0.0, 0.0, 0.5, 0.08)).corner_radii(radius));
                    }
                    let base = |window: &mut Window| match (frame, content) {
                        (Some(_), BoxContent::Image(Some(image))) => {
                            let (image, frame) = crate::gif::shown(image);
                            let _ = window.paint_image(bounds, bounds, gpui::Corners::all(radius), image, frame, false);
                        }
                        (_, content) => richtext::paint_box(content, bounds, window),
                    };
                    match sharp {
                        // Redrawn at the size shown (vectors only).
                        Some(sharp) => crate::crisp::paint(bounds, sharp, if frame.is_some() { radius } else { px(0.0) }, window, base),
                        None => base(window),
                    }
                    if let Some(edge) = frame {
                        window.paint_quad(gpui::outline(bounds, *edge, gpui::BorderStyle::Solid).corner_radii(radius));
                    }
                    if overflow > 0.0 {
                        let shown = wide.indicator.filter(|(shown_at, _)| *shown_at == index).map_or(0.0, |(_, shown)| shown);
                        paint_wide_edges(window_of(placed), *height, layout.shift_at(index), overflow, backdrop(page, item, wide.paper), wide.accent, shown, window);
                    }
                });
                if let Some(tag) = caption {
                    let line = step_head_label(tag.text.clone(), tag.size, tag.color, window);
                    let line_height = tag.size * 1.25;
                    // Beside the formula's middle, else under it.
                    let top = if tag.below(placed.width, *width) > 0.0 {
                        placed.y + placed.height - line_height
                    } else {
                        placed.y + (*height - line_height) / 2.0
                    };
                    let left = placed.x + placed.width - f32::from(line.width);
                    let _ = line.paint(at(left, top), px(line_height), gpui::TextAlign::Left, None, window, cx);
                }
            }
            (Placed::StepHead(placed_head), ItemKind::StepHead(head)) => {
                let rect = |r: (f32, f32, f32, f32)| Bounds::new(at(placed.x + r.0, placed.y + r.1), size(px(r.2), px(r.3)));
                let pill = rect(placed_head.pill);
                window.paint_quad(gpui::fill(pill, head.pill).corner_radii(px(placed_head.pill.3 / 2.0)));
                let line_height = px(head.font_size * 1.25);
                let text_y = pill.origin.y + (pill.size.height - line_height) / 2.0;
                let _ = placed_head.label.paint(point(pill.origin.x + (pill.size.width - placed_head.label.width) / 2.0, text_y), line_height, gpui::TextAlign::Left, None, window, cx);
                let button = rect(placed_head.present);
                window.paint_quad(gpui::fill(button, head.button).corner_radii(px(placed_head.present.2 / 2.0)));
                let side = placed_head.present.2;
                let icon = side * 0.56;
                let glyph = Bounds::new(point(button.origin.x + px((side - icon) / 2.0), button.origin.y + px((side - icon) / 2.0)), size(px(icon), px(icon)));
                let _ = window.paint_svg(glyph, "icons/Fullscreen.svg".into(), None, gpui::TransformationMatrix::unit(), head.icon, cx);
                if let Some(edit) = placed_head.edit {
                    let button = rect(edit);
                    window.paint_quad(gpui::fill(button, head.button).corner_radii(px(side / 2.0)));
                    let glyph = Bounds::new(point(button.origin.x + px((side - icon) / 2.0), button.origin.y + px((side - icon) / 2.0)), size(px(icon), px(icon)));
                    let _ = window.paint_svg(glyph, "icons/Code.svg".into(), None, gpui::TransformationMatrix::unit(), head.icon, cx);
                }
            }
            (Placed::CodeHead(placed_head), ItemKind::CodeHead(head)) => {
                let rect = |r: (f32, f32, f32, f32)| Bounds::new(at(placed.x + r.0, placed.y + r.1), size(px(r.2), px(r.3)));
                let fs = 0.9 * head.em;
                let look = wide.code;
                let folding = look.hover == Some(CodeHit::Fold(head.number));
                let well = rect(placed_head.well);
                if folding {
                    let (from, to) = (placed_head.well.0.min(placed_head.count_x), (placed_head.chip.0 + placed_head.chip.2).max(placed_head.count_x + f32::from(placed_head.lines.width)));
                    let summary = rect((from - 2.0, placed_head.well.1 - 2.0, to - from + 10.0, placed_head.well.3 + 4.0));
                    window.paint_quad(gpui::fill(summary, Hsla { a: 0.07, ..head.accent }).corner_radii(summary.size.height / 2.0));
                }
                window.paint_quad(gpui::fill(well, Hsla { a: if folding { 0.22 } else { 0.14 }, ..head.accent }).corner_radii(px(placed_head.well.2 / 2.0)));
                let caret = 1.25 * fs;
                let glyph = Bounds::new(point(well.origin.x + (well.size.width - px(caret)) / 2.0, well.origin.y + (well.size.height - px(caret)) / 2.0), size(px(caret), px(caret)));
                // Folded, the caret points along the line (towards the text's end).
                let caret_icon = if head.open { "icons/CaretDown.svg" } else if crate::i18n::rtl() { "icons/CaretLeft.svg" } else { "icons/CaretRight.svg" };
                let _ = window.paint_svg(glyph, caret_icon.into(), None, gpui::TransformationMatrix::unit(), head.accent, cx);
                let chip = rect(placed_head.chip);
                window.paint_quad(gpui::fill(chip, Hsla { a: 0.12, ..head.accent }).corner_radii(px(placed_head.chip.3 / 2.0)));
                let line_height = px(fs * 1.3);
                let text_y = chip.origin.y + (chip.size.height - line_height) / 2.0;
                let _ = placed_head.language.paint(point(chip.origin.x + px(0.7 * fs), text_y), line_height, gpui::TextAlign::Left, None, window, cx);
                let _ = placed_head.lines.paint(point(at(placed.x + placed_head.count_x, 0.0).x, text_y), line_height, gpui::TextAlign::Left, None, window, cx);
                let mut button = |r: (f32, f32, f32, f32), icon: &'static str, fill: Hsla, ink: Hsla, pressed: bool| {
                    let b = rect(r);
                    // Pressed, the circle squares off (GTK's shape morph).
                    let radius = if pressed { 0.6 * fs } else { r.2 / 2.0 };
                    window.paint_quad(gpui::fill(b, fill).corner_radii(px(radius)));
                    let d = r.2 * 0.52;
                    let glyph = Bounds::new(point(b.origin.x + px((r.2 - d) / 2.0), b.origin.y + px((r.3 - d) / 2.0)), size(px(d), px(d)));
                    let _ = window.paint_svg(glyph, SharedString::from(format!("icons/{icon}.svg")), None, gpui::TransformationMatrix::unit(), ink, cx);
                };
                let running = look.hover == Some(CodeHit::Run(head.number));
                if let Some(run) = placed_head.run {
                    let fill = Hsla { a: if head.running || running { 0.22 } else { 0.12 }, ..head.accent };
                    button(run, if head.running { "Stop" } else { "PlayArrow" }, fill, head.accent, running && look.pressed);
                }
                let copying = look.hover == Some(CodeHit::Copy(head.number));
                let copied = look.copied == Some(head.number);
                if copied {
                    button(placed_head.copy, "Check", head.accent, look.on_accent, copying && look.pressed);
                } else {
                    button(placed_head.copy, "ContentCopy", Hsla { a: if copying { 0.22 } else { 0.12 }, ..head.accent }, head.text, copying && look.pressed);
                }
                if look.tip {
                    if copying {
                        code_tip = Some((crate::i18n::tr(if copied { "Copied" } else { "Copy code" }).into(), rect(placed_head.copy)));
                    } else if let Some(run) = placed_head.run.filter(|_| running) {
                        code_tip = Some((crate::i18n::tr(if head.running { "Stop" } else { "Run" }).into(), rect(run)));
                    }
                }
            }
            (Placed::Rule, ItemKind::Rule { color }) => {
                window.paint_quad(gpui::fill(Bounds::new(at(placed.x, placed.y), size(px(placed.width), px(placed.height))), *color));
            }
            (Placed::StepNav(placed_nav), ItemKind::StepNav(nav)) => {
                let prev_on = nav.current > 0;
                let next_on = nav.current + 1 < nav.count;
                let pb = Bounds::new(at(placed.x + placed_nav.prev_rect.0, placed.y + placed_nav.prev_rect.1), size(px(placed_nav.prev_rect.2), px(placed_nav.prev_rect.3)));
                let prev_bg = if prev_on { Hsla { a: 0.10, ..nav.muted } } else { Hsla { a: 0.04, ..nav.muted } };
                window.paint_quad(gpui::fill(pb, prev_bg).corner_radii(px(placed.height * 0.5)).border_widths(px(1.0)).border_color(if prev_on { nav.border } else { Hsla { a: 0.25, ..nav.border } }));
                let py = placed.y + (placed_nav.prev_rect.3 - f32::from(placed_nav.prev.font_size) * 1.25) / 2.0 - 1.5;
                let px_text = placed.x + placed_nav.prev_rect.0 + (placed_nav.prev_rect.2 - f32::from(placed_nav.prev.width)) / 2.0;
                let _ = placed_nav.prev.paint(at(px_text, py), px(f32::from(placed_nav.prev.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                let nb = Bounds::new(at(placed.x + placed_nav.next_rect.0, placed.y + placed_nav.next_rect.1), size(px(placed_nav.next_rect.2), px(placed_nav.next_rect.3)));
                let next_bg = if next_on { nav.primary } else { Hsla { a: 0.04, ..nav.muted } };
                let mut next_quad = gpui::fill(nb, next_bg).corner_radii(px(placed.height * 0.5));
                if !next_on {
                    next_quad = next_quad.border_widths(px(1.0)).border_color(Hsla { a: 0.25, ..nav.border });
                }
                window.paint_quad(next_quad);
                let ny = placed.y + (placed_nav.next_rect.3 - f32::from(placed_nav.next.font_size) * 1.25) / 2.0 - 1.5;
                let nx_text = placed.x + placed_nav.next_rect.0 + (placed_nav.next_rect.2 - f32::from(placed_nav.next.width)) / 2.0;
                let _ = placed_nav.next.paint(at(nx_text, ny), px(f32::from(placed_nav.next.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                if let Some((left, width)) = placed_nav.track {
                    let x = placed.x + left;
                    let y = placed.y + placed.height / 2.0;
                    let fraction = nav.current as f32 / (nav.count - 1) as f32;
                    let rtl = crate::i18n::rtl();
                    let thumb = x + width * if rtl { 1.0 - fraction } else { fraction };
                    let mut bar = |x, w, h, color| window.paint_quad(gpui::fill(
                        Bounds::new(at(x, y - h * 0.5), size(px(w), px(h))), color).corner_radii(px(3.0)));
                    bar(x, width, 6.0, Hsla { a: 0.16, ..nav.primary });
                    bar(if rtl { thumb } else { x }, width * fraction, 6.0, nav.primary);
                    bar(thumb - 3.0, 6.0, 24.0, nav.primary);
                } else if let Some(counter) = &placed_nav.counter {
                    let cy = placed.y + (placed.height - f32::from(counter.font_size) * 1.25) / 2.0 - 1.5;
                    let cx_text = placed.x + (placed.width - f32::from(counter.width)) / 2.0;
                    let _ = counter.paint(at(cx_text, cy), px(f32::from(counter.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                } else {
                    if let Some(CodeHit::Dot(deck, step)) = wide.code.hover.filter(|_| wide.code.tip) {
                        let dot = placed_nav.dots.iter().find(|dot| deck == nav.deck && dot.4 == step);
                        if let (Some(&(dx, dy, dw, dh, _)), Some(name)) = (dot, nav.names.get(step)) {
                            let dot = Bounds::new(at(placed.x + dx, placed.y + dy), size(px(dw), px(dh + 4.0)));
                            code_tip = Some((name.clone(), dot));
                        }
                    }
                    for (dx, dy, dw, dh, target) in &placed_nav.dots {
                        let color = dot_color(*target, nav);
                        window.paint_quad(gpui::fill(Bounds::new(at(placed.x + dx, placed.y + dy), size(px(*dw), px(*dh))), color).corner_radii(px(*dh / 2.0)));
                    }
                }
            }
            (Placed::Table { columns, rows }, ItemKind::Table(table)) => {
                let total_w = columns.last().map_or(0.0, |(x, w)| x + w);
                let total_h = rows.last().map_or(0.0, |(y, h, _)| y + h);
                // A wide table paints scrolled, inside its column.
                let overflow = placed.overflow();
                let shift = layout.shift_at(index);
                let x0 = placed.x - shift;
                let mask = (overflow > 0.0).then(|| gpui::ContentMask { bounds: window_of(placed) });
                window.with_content_mask(mask, |window| {
                    let radius = px(TABLE_RADIUS * table.scale);
                    for (row_index, (top, h, cells)) in rows.iter().enumerate() {
                        let header = table.rows[row_index].first().is_some_and(|cell| cell.header);
                        let top_radius = if row_index == 0 { radius } else { px(0.0) };
                        let bottom_radius = if row_index + 1 == rows.len() { radius } else { px(0.0) };
                        let row = Bounds::new(at(x0, placed.y + top), size(px(total_w), px(*h)));
                        let fill = if header { table.header_fill } else { table.body_fill };
                        window.paint_quad(gpui::fill(row, fill).corner_radii(gpui::Corners {
                            top_left: top_radius, top_right: top_radius,
                            bottom_left: bottom_radius, bottom_right: bottom_radius,
                        }));
                        // The divider lies in the gap above the row, on the page.
                        if row_index > 0 {
                            let gap = TABLE_ROW_GAP * table.scale;
                            window.paint_quad(gpui::fill(Bounds::new(at(x0, placed.y + top - gap), size(px(total_w), px(gap))), table.border));
                        }
                        for (column, cell) in cells.iter().enumerate() {
                            let (left, width) = columns[column];
                            // Columns scrolled out of view are skipped.
                            if overflow > 0.0 && (left + width < shift || left > shift + placed.width) {
                                continue;
                            }
                            let (dx, dy) = cell_origin(table.scale, *h, cell.height);
                            richtext::paint(cell, at(x0 + left + dx, placed.y + top + dy), clip, window, cx);
                        }
                    }
                    if overflow > 0.0 {
                        let shown = wide.indicator.filter(|(shown_at, _)| *shown_at == index).map_or(0.0, |(_, shown)| shown);
                        paint_wide_edges(window_of(placed), total_h, shift, overflow, backdrop(page, item, wide.paper), wide.accent, shown, window);
                    }
                });
            }
            _ => {}
        }
        if let Some(color) = item.underline {
            let y = placed.y + placed.height + placed.rule_gap();
            window.paint_quad(gpui::fill(Bounds::new(at(placed.x, y), size(px(placed.width), px(1.0))), color));
        }
    }
    if let Some((label, button)) = code_tip {
        paint_code_tip(label, button, window, cx);
    }
}

#[test]
fn viewport_search_includes_partial_lines_and_resolves_gaps() {
    let mut layout = PageLayout::default();
    assert_eq!(layout.item_at(0.0), None);
    layout.items = (0..11_014).map(|i| PlacedItem {
        x: 0.0, y: 30.0 * i as f32, width: 100.0, height: 20.0, placed: Placed::Rule,
    }).collect();
    assert_eq!(layout.item_at(25.0), Some(0));
    assert_eq!(layout.item_at(25.1), Some(1));
    assert_eq!(layout.visible_items(300_010.0, 300_060.0), 10_000..10_003);
    assert_eq!(layout.visible_items(21.0, 29.0), 1..1);
    assert_eq!(layout.item_at(f32::MAX), Some(11_013));
}

#[test]
fn zoom_holds_the_same_block_under_the_viewport_centre() {
    let layout = |h| PageLayout {
        items: (0..10).map(|i| PlacedItem {
            x: 0.0, y: h * i as f32, width: 100.0, height: h, placed: Placed::Rule,
        }).collect(),
        ..PageLayout::default()
    };
    let small = layout(100.0);
    let large = layout(200.0);
    let anchor = &small.items[1];
    assert_eq!(anchor.reflow_y(&large.items[1], 95.0), 195.0);
    assert_eq!(anchor.reflow_y(&large.items[1], 206.0), 406.0);
    assert_eq!(small.reflow_scroll(&large, 0.0, 200.0), 0.0);
    assert_eq!(small.reflow_scroll(&large, 250.0, 200.0), 700.0);
    assert_eq!(large.reflow_scroll(&small, 700.0, 200.0), 250.0);
}

#[test]
fn task_boxes_are_hit_across_their_column_on_their_line() {
    let color: Hsla = gpui::black();
    let fragment = |x: f32, source: Range<usize>, content: BoxContent| richtext::Fragment {
        x, width: 28.0, source, kind: richtext::FragmentKind::Box { height: 18.0, descent: 4.0, content }, link: None, level: 0,
    };
    let line = |y: f32, fragments: Vec<richtext::Fragment>| richtext::Line { y, height: 24.0, baseline: 18.0, fragments, source: 0..0, align_shift: 0.0 };
    let text = Layout {
        lines: vec![
            line(0.0, vec![fragment(0.0, 2..5, BoxContent::Task { done: false, color }), fragment(28.0, 6..10, BoxContent::Empty)]),
            line(24.0, vec![fragment(0.0, 13..16, BoxContent::Task { done: true, color }), fragment(28.0, 17..20, BoxContent::Bullet(color, 1))]),
        ],
        width: 200.0,
        height: 48.0,
        source: 0..20,
        rtl: false,
    };
    let layout = PageLayout {
        width: 220.0,
        height: 100.0,
        items: vec![PlacedItem { x: 10.0, y: 50.0, width: 200.0, height: 48.0, placed: Placed::Text(vec![(0.0, text)]) }],
        cards: Vec::new(),
        slide: false,
        shift: Default::default(),
        stretch: 0.0,
    };
    let mut page = Page::default();
    page.items = vec![Item::new(ItemKind::Text(Vec::new()), 0..20)];
    // Live: the page text is the note, so the box's own `[`; the whole
    // column on the box's line reaches it.
    assert_eq!(layout.task_at(&page, point(12.0, 60.0), false), Some((2, false)));
    assert_eq!(layout.task_at(&page, point(37.9, 73.9), false), Some((2, false)));
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), false), Some((13, true)));
    // Off the box: the text after it, the margin before it, above the item.
    assert_eq!(layout.task_at(&page, point(40.0, 60.0), false), None);
    assert_eq!(layout.task_at(&page, point(5.0, 60.0), false), None);
    assert_eq!(layout.task_at(&page, point(20.0, 45.0), false), None);
    // Read: where the item's block starts in the note's Markdown.
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), true), None);
    page.items[0].anchor = Some(40);
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), true), Some((40, true)));
    // A step deck's blocks come from the deck's own text: never ticked,
    // even through a card nested inside the deck.
    page.cards = vec![
        Card { kind: CardKind::StepDeck { fill: color, border: color, accent: color, progress: 0.0 }, fill: color, parent: None },
        Card { kind: CardKind::Quote { accent: color }, fill: color, parent: Some(0) },
    ];
    page.items[0].card = Some(1);
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), true), None);
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), false), None);
    page.cards[0].kind = CardKind::Quote { accent: color };
    assert_eq!(layout.task_at(&page, point(20.0, 80.0), true), Some((40, true)));
}

#[test]
fn narrow_table_keeps_words_and_formulas_whole_and_scrolls() {
    let measure = |word: f32, object: f32, line: f32| ColumnMeasure { longest_word: word, widest_object: object, one_line: line };
    // A wide recurrence keeps its size: the table scrolls.
    let (widths, scroll) = table_column_widths(&[measure(166.0, 0.0, 300.0), measure(90.0, 510.0, 960.0)], 510.0, 16.0);
    assert!(scroll);
    assert!(widths[0] >= 166.0 && widths[1] >= 510.0, "{widths:?}");
}

#[test]
fn wide_offsets_clamp_to_the_overflow() {
    assert_eq!(clamp_shift(30.0, 0.0), 0.0);
    assert_eq!(clamp_shift(-5.0, 100.0), 0.0);
    assert_eq!(clamp_shift(150.0, 100.0), 100.0);
    assert_eq!(clamp_shift(f32::NAN, 100.0), 0.0);
    assert_eq!(clamp_shift(42.0, 100.0), 42.0);
}

#[test]
fn wide_fades_show_only_where_there_is_more() {
    // A block that fits: no fades.
    assert_eq!(wide_fades(0.0, 0.0), (0.0, 0.0));
    // At the start only the right fades; at the end only the left.
    assert_eq!(wide_fades(0.0, 200.0), (0.0, 1.0));
    assert_eq!(wide_fades(200.0, 200.0), (1.0, 0.0));
    // Both in the middle; each grows in over the first WIDE_FADE pixels.
    assert_eq!(wide_fades(100.0, 200.0), (1.0, 1.0));
    let (left, right) = wide_fades(WIDE_FADE / 2.0, 200.0);
    assert!((left - 0.5).abs() < 1e-5 && right == 1.0);
}

#[test]
fn wide_keys_and_indicator_follow_gtk() {
    // A fifth of the block a step, 40 to 160 px.
    assert_eq!(wide_pan(Pan::Forward, 0.0, 1000.0, 400.0), 80.0);
    assert_eq!(wide_pan(Pan::Forward, 0.0, 1000.0, 100.0), 40.0);
    assert_eq!(wide_pan(Pan::Forward, 0.0, 1000.0, 2000.0), 160.0);
    assert_eq!(wide_pan(Pan::Back, 30.0, 1000.0, 400.0), 0.0);
    assert_eq!(wide_pan(Pan::End, 30.0, 1000.0, 400.0), 1000.0);
    assert_eq!(wide_pan(Pan::Start, 300.0, 1000.0, 400.0), 0.0);
    assert_eq!(wide_pan(Pan::Forward, 990.0, 1000.0, 400.0), 1000.0);
    // The bar's length is the share in view; it travels the whole width.
    assert_eq!(wide_indicator(0.0, 300.0, 300.0), (0.0, 150.0));
    assert_eq!(wide_indicator(300.0, 300.0, 300.0), (150.0, 150.0));
    assert_eq!(wide_indicator(0.0, 100_000.0, 300.0).1, 24.0);
    // Dragging the bar by its free travel scrolls the whole overflow.
    assert_eq!(wide_drag(0.0, 150.0, 300.0, 300.0), 300.0);
    assert_eq!(wide_drag(100.0, -1000.0, 300.0, 300.0), 0.0);
}

#[test]
fn wide_indicator_lingers_then_fades() {
    use std::time::Duration;
    assert_eq!(wide_indicator_opacity(true, None, true), 1.0);
    assert_eq!(wide_indicator_opacity(false, None, true), 0.0);
    assert_eq!(wide_indicator_opacity(false, Some(Duration::from_millis(500)), true), 1.0);
    let fading = wide_indicator_opacity(false, Some(WIDE_LINGER + WIDE_FADE_OUT / 2), true);
    assert!((fading - 0.5).abs() < 0.01);
    assert_eq!(wide_indicator_opacity(false, Some(WIDE_LINGER + WIDE_FADE_OUT), true), 0.0);
    // Reduced motion: gone at once after the linger.
    assert_eq!(wide_indicator_opacity(false, Some(WIDE_LINGER + Duration::from_millis(1)), false), 0.0);
}

#[test]
fn wide_blocks_scroll_by_offset_and_hit_under_the_pointer() {
    let wide = |x: f32, y: f32, content: f32| PlacedItem {
        x, y, width: 400.0, height: 60.0 + WIDE_ROOM, placed: Placed::Figure { width: content, height: 60.0 },
    };
    let mut layout = PageLayout { width: 440.0, height: 400.0, ..Default::default() };
    layout.items = vec![
        PlacedItem { x: 20.0, y: 0.0, width: 400.0, height: 40.0, placed: Placed::Rule },
        wide(20.0, 50.0, 1000.0),
        // A formula that fits: centred, no overflow, never shifted.
        PlacedItem { x: 20.0, y: 150.0, width: 400.0, height: 60.0, placed: Placed::Figure { width: 300.0, height: 60.0 } },
    ];
    assert_eq!(layout.items[1].overflow(), 600.0);
    assert_eq!(layout.items[1].content_height(), 60.0);
    assert_eq!(layout.items[2].overflow(), 0.0);
    // Item under the pointer: only the wide block, inside its column and
    // its indicator room; the strip is that room.
    assert_eq!(layout.wide_at(point(100.0, 70.0)), Some(1));
    assert_eq!(layout.wide_at(point(100.0, 20.0)), None);
    assert_eq!(layout.wide_at(point(10.0, 70.0)), None);
    assert_eq!(layout.wide_at(point(100.0, 170.0)), None);
    assert_eq!(layout.wide_strip_at(point(100.0, 70.0)), None);
    assert_eq!(layout.wide_strip_at(point(100.0, 115.0)), Some(1));
    // Offsets clamp, and only a wide block takes one.
    assert!(layout.set_shift(1, 250.0));
    assert_eq!(layout.shift_at(1), 250.0);
    assert!(!layout.set_shift(1, 250.0));
    assert!(layout.set_shift(1, 5000.0));
    assert_eq!(layout.shift_at(1), 600.0);
    assert!(!layout.set_shift(2, 40.0));
    assert_eq!(layout.shift_at(2), 0.0);
    // A stale offset (the block got narrower) reads clamped.
    layout.items[1].placed = Placed::Figure { width: 500.0, height: 60.0 };
    assert_eq!(layout.shift_at(1), 100.0);
    // The scrolled figure starts left of its column; the one that fits is centred.
    assert_eq!(layout.figure_x(1, 500.0), 20.0 - 100.0);
    assert_eq!(layout.figure_x(2, 300.0), 70.0);
    assert_eq!(clip_across((0.0, 0.0, 100.0, 10.0), 20.0, 420.0), Some((20.0, 0.0, 80.0, 10.0)));
    assert_eq!(clip_across((0.0, 0.0, 10.0, 10.0), 20.0, 420.0), None);
}

#[test]
fn nested_card_keeps_parent_step_deck_single_and_behind_child() {
    let fill = gpui::rgb(0x222222).into();
    let border = gpui::rgb(0x444444).into();
    let accent = gpui::rgb(0xffb4ab).into();
    let mut page = Page::default();
    page.cards = vec![
        Card { kind: CardKind::StepDeck { fill, border, accent, progress: 0.5 }, fill, parent: None },
        Card { kind: CardKind::Code { fill, border }, fill, parent: Some(0) },
    ];
    let item = |card: usize, left: f32, right: f32| {
        let mut it = Item::new(ItemKind::Rule { color: border }, 0..0);
        it.card = Some(card);
        it.left = left;
        it.right = right;
        it
    };
    page.items = vec![item(0, 22.0, 16.0), item(1, 38.0, 32.0), item(0, 22.0, 16.0)];
    let bounds = page.card_spans();
    assert_eq!(bounds[0], Some((0, 2, 22.0, 16.0)));
    assert_eq!(bounds[1], Some((1, 1, 38.0, 32.0)));
}

/// GTK's `.callout::before`: a 4 px bar on the box's left edge, 12 px short
/// of its top and bottom (clear of the rounded corners), rounded on the
/// outside.
fn paint_callout_bar(bounds: Bounds<Pixels>, accent: Hsla, window: &mut Window) {
    let rtl = crate::i18n::rtl();
    let height = (bounds.size.height - px(24.0)).max(px(1.0));
    let x = if rtl { bounds.right() - px(4.0) } else { bounds.origin.x };
    let bar = Bounds::new(point(x, bounds.origin.y + px(12.0)), size(px(4.0), height));
    let round = px(4.0);
    let corners = if rtl {
        gpui::Corners { top_left: round, bottom_left: round, ..Default::default() }
    } else {
        gpui::Corners { top_right: round, bottom_right: round, ..Default::default() }
    };
    window.paint_quad(gpui::fill(bar, accent).corner_radii(corners));
}

/// A step dot: the current one, the ones gone by (GTK's `.done`), the rest.
pub(crate) fn dot_color(target: usize, nav: &StepNav) -> Hsla {
    match target.cmp(&nav.current) {
        std::cmp::Ordering::Equal => nav.primary,
        std::cmp::Ordering::Less => Hsla { a: 0.45, ..nav.primary },
        std::cmp::Ordering::Greater => Hsla { a: 0.32, ..nav.muted },
    }
}

pub fn scrub_step(fraction: f32, count: usize, rtl: bool) -> usize {
    let t = fraction.clamp(0.0, 1.0);
    ((if rtl { 1.0 - t } else { t }) * count.saturating_sub(1) as f32).round() as usize
}

#[test]
fn long_decks_scrub_to_nearest_step_and_clamp_outside() {
    assert_eq!(scrub_step(-0.5, 17, false), 0);
    assert_eq!(scrub_step(0.49, 17, false), 8);
    assert_eq!(scrub_step(1.4, 17, false), 16);
    assert_eq!(scrub_step(0.25, 17, true), 12);
}

#[test]
fn callouts_and_quotes_take_gtk_padding() {
    let ink: Hsla = gpui::black();
    let em = 18.0;
    let (top, bottom) = card_pads(&CardKind::Callout { accent: ink, icon: None, icon_size: callout_icon_size(em) }, 1.0);
    assert_eq!(top, 13.0);
    assert!((bottom - (14.0 + 0.3 * em)).abs() < 1e-4);
    assert_eq!(card_pads(&CardKind::Quote { accent: ink }, 1.0), (13.0, 14.0));
    assert_eq!(card_pads(&CardKind::Code { fill: ink, border: ink }, 1.0), (CARD_PAD, CARD_PAD));
}
