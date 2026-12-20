//! A page of blocks, as Read and the editor show a note: paragraphs,
//! headings, code, figures, tables and rules, with callout and quote
//! cards drawn behind groups of them. `read` and `live` build pages; this
//! lays them out at a width and paints them, and maps points to text
//! offsets and back for carets, selection and links.

use std::ops::Range;

use gpui::{point, px, size, App, Bounds, Hsla, Pixels, Point, SharedString, Window};

use crate::richtext::{self, BoxContent, Layout, Paragraph};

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
    /// The table as Markdown, for its Copy button (GTK's `table_markdown`).
    pub markdown: SharedString,
}

/// The Copy button's side, and its inset from a table's top-right corner.
pub const TABLE_COPY: f32 = 30.0;
const TABLE_COPY_INSET: f32 = 6.0;

#[derive(Clone)]
pub struct StepNav {
    pub deck: usize,
    pub current: usize,
    pub count: usize,
    pub prev: SharedString,
    pub next: SharedString,
    pub font_size: f32,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
}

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
    pub pill: Hsla,
    pub text: Hsla,
    pub button: Hsla,
    pub icon: Hsla,
}

pub const STEP_HEAD: f32 = 32.0;
const STEP_PILL_HEIGHT: f32 = 26.0;

/// The room a deck's title keeps free for its heading tools.
pub fn step_head_room(label_width: f32) -> f32 {
    label_width + 20.0 + 8.0 + STEP_HEAD + 8.0
}

pub struct StepHeadPlaced {
    pub(crate) label: gpui::ShapedLine,
    pub(crate) pill: (f32, f32, f32, f32),
    pub(crate) present: (f32, f32, f32, f32),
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
    language: gpui::ShapedLine,
    lines: gpui::ShapedLine,
    well: (f32, f32, f32, f32),
    chip: (f32, f32, f32, f32),
    count_x: f32,
    run: Option<(f32, f32, f32, f32)>,
    copy: (f32, f32, f32, f32),
}

/// What a press on a code header does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CodeHit {
    Fold(usize),
    Run(usize),
    Copy(usize),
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
    Figure { content: BoxContent, natural: (f32, f32), caption: Option<SharedString>, link: Option<SharedString>, view: Option<std::sync::Arc<Viewable>>, frame: Option<Hsla> },
    Table(Table),
    Rule { color: Hsla },
    StepNav(StepNav),
    StepHead(StepHead),
    CodeHead(CodeHead),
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
}

impl Item {
    pub fn new(kind: ItemKind, source: Range<usize>) -> Self {
        Self { kind, source, above: 0.0, below: 0.0, left: 0.0, right: 0.0, card: None, underline: None, anchor: None }
    }
}

#[derive(Clone, Default)]
pub struct Page {
    /// The offsets' text: the note in the editor, the shown text in Read.
    pub text: String,
    pub items: Vec<Item>,
    pub cards: Vec<Card>,
}

pub(crate) const STEP_HEIGHT: f32 = 44.0;

pub struct StepNavPlaced {
    pub(crate) prev: gpui::ShapedLine,
    pub(crate) next: gpui::ShapedLine,
    pub(crate) counter: Option<gpui::ShapedLine>,
    pub(crate) prev_rect: (f32, f32, f32, f32),
    pub(crate) next_rect: (f32, f32, f32, f32),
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
}

/// A page laid out at a width.
#[derive(Default)]
pub struct PageLayout {
    pub width: f32,
    pub height: f32,
    pub items: Vec<PlacedItem>,
    /// Card rectangles (x, y, w, h) with the card's index.
    pub cards: Vec<(usize, f32, f32, f32, f32)>,
}

pub const CARD_PAD: f32 = 16.0;
/// GTK's picture frame corner.
pub const FRAME_RADIUS: f32 = 12.0;
const CELL_PAD_X: f32 = 14.0;
const CELL_PAD_Y: f32 = 9.0;
/// Fixed icon and gap in both Read and Live, independent of text zoom.
pub const CALLOUT_TITLE_INSET: f32 = 36.0;

/// GTK's callout icon for reading text `em` pixels high: 1.15em of the
/// title's 0.89em.
pub fn callout_icon_size(em: f32) -> f32 {
    (1.15 * 0.89 * em).clamp(12.0, 64.0)
}

/// Where a callout's title starts after its icon: the icon's inset past the
/// text's (8 px), the icon and GTK's .5em gap.
pub fn callout_title_inset(em: f32) -> f32 {
    8.0 + callout_icon_size(em) + 0.5 * 0.89 * em
}

impl Page {
    pub fn layout(&self, width: f32, window: &mut Window) -> PageLayout {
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
            let mut gap = if index == 0 { item.above.min(8.0) } else { previous_below.max(item.above) };
            if opens || closes {
                gap = gap.max(12.0);
            }
            if closes {
                y += CARD_PAD;
                if let Some(prev) = previous_card {
                    if let Some(parent) = self.cards[prev].parent {
                        if item.card != Some(parent) && !is_child_of(item.card, Some(parent)) {
                            y += CARD_PAD;
                        }
                    }
                }
            }
            y += gap;
            if opens {
                y += CARD_PAD;
                if matches!(item.card.map(|i| &self.cards[i].kind), Some(CardKind::StepDeck { .. })) {
                    y += 20.0;
                }
            }
            let x = item.left;
            let inner = (width - item.left - item.right).max(40.0);
            let start = item.source.start;
            let (placed, height) = match &item.kind {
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
                ItemKind::Figure { natural, .. } => {
                    let (w, h) = fit(*natural, inner);
                    (Placed::Figure { width: w, height: h }, h)
                }
                ItemKind::Rule { .. } => (Placed::Rule, 1.0),
                ItemKind::Table(table) => {
                    let (columns, rows, h) = layout_table(table, inner, start, window);
                    (Placed::Table { columns, rows }, h)
                }
                ItemKind::StepNav(nav) => {
                    let shaped = layout_step_nav(nav, inner, window);
                    (Placed::StepNav(Box::new(shaped)), STEP_HEIGHT)
                }
                ItemKind::StepHead(head) => {
                    let placed = layout_step_head(head, inner, window);
                    (Placed::StepHead(Box::new(placed)), if head.overlay { 0.0 } else { STEP_HEAD })
                }
                ItemKind::CodeHead(head) => {
                    let placed = layout_code_head(head, inner, window);
                    (Placed::CodeHead(Box::new(placed)), code_head_height(head.em))
                }
            };
            out.items.push(PlacedItem { x, y, width: inner, height, placed });
            y += height;
            if item.underline.is_some() {
                y += 10.0;
            }
            previous_below = item.below;
            previous_card = item.card;
        }
        if let Some(prev) = previous_card {
            y += CARD_PAD;
            if self.cards[prev].parent.is_some() {
                y += CARD_PAD;
            }
        }
        out.height = y + previous_below.min(24.0);
        let bounds = self.card_spans();
        for (card, span) in bounds.into_iter().enumerate() {
            let Some((first, last, min_left, min_right)) = span else { continue };
            let extra_top = if matches!(self.cards[card].kind, CardKind::StepDeck { .. }) { 20.0 } else { 0.0 };
            let top = out.items[first].y - CARD_PAD - extra_top;
            let bottom = out.items[last].y + out.items[last].height + CARD_PAD;
            let left = (min_left - CARD_PAD).max(0.0);
            let right_margin = (min_right - CARD_PAD).max(0.0);
            out.cards.push((card, left, top, (width - left - right_margin).max(0.0), bottom - top));
        }
        out
    }

    fn card_spans(&self) -> Vec<Option<(usize, usize, f32, f32)>> {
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

fn layout_step_head(head: &StepHead, width: f32, window: &mut Window) -> StepHeadPlaced {
    let label = step_head_label(head.label.clone(), head.font_size, head.text, window);
    let pill_width = f32::from(label.width) + 20.0;
    let present = (width - STEP_HEAD, 0.0, STEP_HEAD, STEP_HEAD);
    let pill = (present.0 - 8.0 - pill_width, (STEP_HEAD - STEP_PILL_HEIGHT) / 2.0, pill_width, STEP_PILL_HEIGHT);
    let mirror = |r: (f32, f32, f32, f32)| if crate::i18n::rtl() { (width - r.0 - r.2, r.1, r.2, r.3) } else { r };
    StepHeadPlaced { label, pill: mirror(pill), present: mirror(present) }
}

fn layout_code_head(head: &CodeHead, width: f32, window: &mut Window) -> CodeHeadPlaced {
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
    let chip = (well.0 + well_d + 10.0, mid - chip_h / 2.0, chip_w, chip_h);
    let count_x = chip.0 + chip_w + 10.0;
    let button = 2.1 * fs;
    let copy = (width - 0.3 * head.em - button, mid - button / 2.0, button, button);
    let run = head.python.then(|| (copy.0 - 8.0 - button, copy.1, button, button));
    let mirror = |r: (f32, f32, f32, f32)| if crate::i18n::rtl() { (width - r.0 - r.2, r.1, r.2, r.3) } else { r };
    let count_x = if crate::i18n::rtl() { width - count_x - f32::from(lines.width) } else { count_x };
    CodeHeadPlaced { language, lines, well: mirror(well), chip: mirror(chip), count_x, run: run.map(mirror), copy: mirror(copy) }
}

fn layout_step_nav(nav: &StepNav, width: f32, window: &mut Window) -> StepNavPlaced {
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
    let mut prev = shape(nav.prev.clone(), prev_color);
    let mut next = shape(nav.next.clone(), next_color);
    let (button, compact, room) = step_space(width, f32::from(prev.width.max(next.width)));
    if compact {
        prev = shape(if rtl { "›" } else { "‹" }.into(), prev_color);
        next = shape(if rtl { "‹" } else { "›" }.into(), next_color);
    }
    let left = (0.0, 0.0, button, STEP_HEIGHT);
    let right = (width - button, 0.0, button, STEP_HEIGHT);
    let (prev_rect, next_rect) = if rtl { (right, left) } else { (left, right) };
    let mut dots = Vec::new();
    let total = 14.0 * nav.count as f32 + 8.0;
    let counter = if nav.count <= 15 && total <= room {
        let mut x = (width - total) / 2.0;
        for index in 0..nav.count {
            let dw = if index == nav.current { 22.0 } else { 6.0 };
            dots.push((if rtl { width - x - dw } else { x }, STEP_HEIGHT * 0.5 - 3.0, dw, 6.0, index));
            x += dw + 8.0;
        }
        None
    } else {
        let label = shape(format!("{} / {}", nav.current + 1, nav.count).into(), nav.muted);
        (f32::from(label.width) <= room).then_some(label)
    };
    StepNavPlaced { prev, next, counter, prev_rect, next_rect, dots }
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
    // Natural widths: each column's widest cell laid out without wrapping.
    let mut natural = vec![0.0f32; columns];
    let mut minimum = vec![0.0f32; columns];
    for row in &table.rows {
        for (column, cell) in row.iter().enumerate() {
            let layout = richtext::layout(&cell.paragraph, 10_000.0, start, window);
            let used = layout.lines.iter().map(|l| l.fragments.last().map_or(0.0, |f| f.x + f.width)).fold(0.0, f32::max);
            natural[column] = natural[column].max(used + 2.0 * CELL_PAD_X);
            for fragment in layout.lines.iter().flat_map(|line| &line.fragments) {
                minimum[column] = minimum[column].max(fragment.width + 2.0 * CELL_PAD_X);
            }
        }
    }
    let widths = table_widths(&natural, &minimum, width);
    let mut x = 0.0;
    let mut placed_columns = Vec::with_capacity(columns);
    for w in &widths {
        placed_columns.push((x, *w));
        x += w;
    }
    let mut rows = Vec::with_capacity(table.rows.len());
    let mut y = 0.0;
    for row in &table.rows {
        let mut layouts = Vec::with_capacity(row.len());
        let mut tallest = 0.0f32;
        for (column, cell) in row.iter().enumerate() {
            let layout = richtext::layout(&cell.paragraph, (widths[column] - 2.0 * CELL_PAD_X).max(10.0), start, window);
            tallest = tallest.max(layout.height);
            layouts.push(layout);
        }
        let h = tallest + 2.0 * CELL_PAD_Y;
        rows.push((y, h, layouts));
        y += h;
    }
    (placed_columns, rows, y)
}

impl PageLayout {
    /// The item under page point `at` (or the nearest one above it).
    pub fn item_at(&self, y: f32) -> Option<usize> {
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
        let first = self.items.partition_point(|item| item.y + item.height < top);
        let after = self.items.partition_point(|item| item.y <= bottom);
        first..after.max(first)
    }

    /// The text offset at page point `at`.
    pub fn offset_at(&self, page: &Page, at: Point<f32>) -> usize {
        let Some(index) = self.item_at(at.y) else { return 0 };
        let placed = &self.items[index];
        let item = &page.items[index];
        let local = point(at.x - placed.x, at.y - placed.y);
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
                match rows.get(row).and_then(|(top, _, cells)| cells.get(column).map(|cell| (top, cell))) {
                    Some((top, cell)) => cell.offset_at(point(local.x - columns[column].0 - CELL_PAD_X, local.y - top - CELL_PAD_Y)),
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
        let index = self.item_at(at.y)?;
        let placed = &self.items[index];
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        let local = point(at.x - placed.x, at.y - placed.y);
        match (&placed.placed, &page.items[index].kind) {
            (Placed::Text(lines), _) => {
                let line = lines.iter().rposition(|(top, _)| local.y >= *top)?;
                let (top, layout) = &lines[line];
                layout.link_at(point(local.x, local.y - top))
            }
            (Placed::Figure { width, .. }, ItemKind::Figure { link, .. }) => {
                let left = (placed.width - width) / 2.0;
                (local.x >= left && local.x <= left + width).then(|| link.clone()).flatten()
            }
            (Placed::Table { columns, rows }, _) => {
                let row = rows.iter().rposition(|(top, ..)| local.y >= *top)?;
                let column = columns.iter().rposition(|(left, _)| local.x >= *left)?;
                let (top, _, cells) = &rows[row];
                cells.get(column)?.link_at(point(local.x - columns[column].0 - CELL_PAD_X, local.y - top - CELL_PAD_Y))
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
        let index = self.item_at(at.y)?;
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

    /// The code header control under `at`: Copy, Run, or the fold row.
    pub fn code_head_at(&self, page: &Page, at: Point<f32>) -> Option<CodeHit> {
        let index = self.item_at(at.y)?;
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

    /// The table under `at`, by item index.
    pub fn table_at(&self, page: &Page, at: Point<f32>) -> Option<usize> {
        let index = self.item_at(at.y)?;
        let placed = &self.items[index];
        let Placed::Table { columns, rows } = &placed.placed else { return None };
        let width = columns.last().map_or(0.0, |(x, w)| x + w);
        let height = rows.last().map_or(0.0, |(y, h, _)| y + h);
        let reach = (width + TABLE_COPY + 2.0 * TABLE_COPY_INSET).min(placed.width);
        let inside = at.x >= placed.x && at.x <= placed.x + reach && at.y >= placed.y && at.y <= placed.y + height;
        (inside && matches!(page.items[index].kind, ItemKind::Table(_))).then_some(index)
    }

    /// Where table `index`'s Copy button sits: (x, y, side) on the page.
    pub fn table_copy_rect(&self, index: usize) -> Option<(f32, f32, f32)> {
        let placed = self.items.get(index)?;
        let Placed::Table { columns, .. } = &placed.placed else { return None };
        let width = columns.last().map_or(0.0, |(x, w)| x + w);
        // Beside a narrow table, over a full-width one's corner (GTK).
        let x = if placed.width - width >= TABLE_COPY + 2.0 * TABLE_COPY_INSET {
            placed.x + width + TABLE_COPY_INSET
        } else {
            placed.x + width - TABLE_COPY - TABLE_COPY_INSET
        };
        Some((x, placed.y + TABLE_COPY_INSET, TABLE_COPY))
    }

    pub fn figure_at(&self, page: &Page, at: Point<f32>) -> Option<(std::sync::Arc<Viewable>, Option<std::sync::Arc<gpui::RenderImage>>)> {
        let index = self.item_at(at.y)?;
        let placed = &self.items[index];
        if at.y < placed.y || at.y > placed.y + placed.height {
            return None;
        }
        let (Placed::Figure { width, .. }, ItemKind::Figure { content, link: None, view: Some(view), .. }) = (&placed.placed, &page.items[index].kind) else {
            return None;
        };
        let left = placed.x + (placed.width - width) / 2.0;
        if at.x < left || at.x > left + width {
            return None;
        }
        let image = match content {
            BoxContent::Image(image) => image.clone(),
            _ => None,
        };
        Some((view.clone(), image))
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
                for (top, _, cells) in rows {
                    for (column, cell) in cells.iter().enumerate() {
                        if offset >= cell.source.start && offset <= cell.source.end {
                            let caret = cell.caret(offset, false);
                            return (placed.x + columns[column].0 + CELL_PAD_X + caret.x, placed.y + top + CELL_PAD_Y + caret.y, caret.height);
                        }
                    }
                }
                (placed.x, placed.y, placed.height.min(24.0))
            }
            Placed::Figure { width, height } => {
                let left = placed.x + (placed.width - width) / 2.0;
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
                    for (top, _, cells) in rows {
                        for (column, cell) in cells.iter().enumerate() {
                            for (x, y, w, h) in richtext::range_rects(cell, range.clone()) {
                                out.push((placed.x + columns[column].0 + CELL_PAD_X + x, placed.y + top + CELL_PAD_Y + y, w, h));
                            }
                        }
                    }
                }
                Placed::Figure { width, height } => {
                    if range.start <= item.source.start && range.end >= item.source.end {
                        out.push((placed.x + (placed.width - width) / 2.0, placed.y, *width, *height));
                    }
                }
                Placed::Rule | Placed::StepNav(_) | Placed::StepHead(_) | Placed::CodeHead(_) => {}
            }
        }
        out
    }
}

/// Paint the page with its top left at `origin`, only what meets `clip`.
pub fn paint<'a>(page: &Page, layout: &PageLayout, origin: Point<Pixels>, clip: Bounds<Pixels>,
    window: &mut Window, cx: &mut App, detail: impl Fn(usize) -> Option<&'a BoxContent>) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let visible = |y: f32, h: f32| !(origin.y + px(y) > clip.bottom() || origin.y + px(y + h) < clip.top());
    for (card, x, y, w, h) in &layout.cards {
        if !visible(*y, *h) {
            continue;
        }
        let card = &page.cards[*card];
        let bounds = Bounds::new(at(*x, *y), size(px(*w), px(*h)));
        match &card.kind {
            CardKind::Callout { accent, icon, icon_size } => {
                window.paint_quad(gpui::fill(bounds, card.fill).corner_radii(px(14.0)).border_widths(px(1.0)).border_color(Hsla { a: 0.35, ..*accent }));
                paint_callout_bar(bounds, *accent, window);
                if let Some(svg) = icon {
                    let ink = crate::palette::Palette::bytes(*accent);
                    let scale = window.scale_factor();
                    let side = *icon_size;
                    // Drawn at twice the device density, so zoom stays sharp (GTK).
                    if let Some(image) = crate::pictures::icon(svg, ink, (side * scale * 2.0).round() as u32) {
                        // Centred on the title's first line, as GTK.
                        let first = layout.items.partition_point(|item| item.y < *y);
                        let line_h = layout.items.get(first)
                            .and_then(|item| match &item.placed {
                                Placed::Text(lines) => lines.first()?.1.lines.first().map(|line| line.height),
                                _ => None,
                            })
                            .unwrap_or(side * 1.5);
                        let first_y = layout.items.get(first).map_or(y + CARD_PAD, |item| item.y);
                        let top = first_y + (line_h - side) / 2.0 + 0.5;
                        let icon_bounds = Bounds::new(at(x + CARD_PAD + 7.0, top), size(px(side), px(side)));
                        let _ = window.paint_image(icon_bounds, icon_bounds, Default::default(), image, 0, false);
                    }
                }
            }
            CardKind::Quote { accent } => {
                window.paint_quad(gpui::fill(bounds, card.fill).corner_radii(px(14.0)));
                paint_callout_bar(bounds, *accent, window);
            }
            CardKind::Code { fill, border } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(14.0)).border_widths(px(1.0)).border_color(*border));
            }
            CardKind::Properties { fill, border } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(16.0)).border_widths(px(1.0)).border_color(*border));
            }
            CardKind::StepDeck { fill, border, accent, progress } => {
                window.paint_quad(gpui::fill(bounds, *fill).corner_radii(px(22.0)).border_widths(px(1.0)).border_color(*border));
                let track_w = (*w - 40.0).max(0.0);
                if track_w > 0.0 {
                    let track = Bounds::new(at(*x + 20.0, *y + 15.0), size(px(track_w), px(4.0)));
                    window.paint_quad(gpui::fill(track, Hsla { a: 0.16, ..*accent }).corner_radii(px(2.0)));
                    let fill_w = (track_w * progress.clamp(0.0, 1.0)).max(8.0).min(track_w);
                    let mut origin = track.origin;
                    if crate::i18n::rtl() { origin.x += px(track_w - fill_w); }
                    let bar = Bounds::new(origin, size(px(fill_w), px(4.0)));
                    window.paint_quad(gpui::fill(bar, *accent).corner_radii(px(2.0)));
                }
            }
        }
    }
    for index in layout.visible_items(f32::from(clip.top() - origin.y) - 12.0, f32::from(clip.bottom() - origin.y)) {
        let placed = &layout.items[index];
        let item = &page.items[index];
        match (&placed.placed, &item.kind) {
            (Placed::Text(lines), _) => {
                for (top, text) in lines {
                    richtext::paint(text, at(placed.x, placed.y + top), clip, window, cx);
                }
            }
            (Placed::Figure { width, height }, ItemKind::Figure { content, frame, .. }) => {
                let bounds = Bounds::new(at(placed.x + (placed.width - width) / 2.0, placed.y), size(px(*width), px(*height)));
                let radius = px(if frame.is_some() { FRAME_RADIUS } else { 8.0 });
                if matches!(content, BoxContent::Image(None) | BoxContent::Empty) {
                    window.paint_quad(gpui::fill(bounds, gpui::hsla(0.0, 0.0, 0.5, 0.08)).corner_radii(radius));
                }
                match (frame, detail(index).unwrap_or(content)) {
                    (Some(_), BoxContent::Image(Some(image))) => {
                        let _ = window.paint_image(bounds, bounds, gpui::Corners::all(radius), image.clone(), 0, false);
                    }
                    (_, content) => richtext::paint_box(content, bounds, window),
                }
                if let Some(edge) = frame {
                    window.paint_quad(gpui::outline(bounds, *edge, gpui::BorderStyle::Solid).corner_radii(radius));
                }
            }
            (Placed::StepHead(placed_head), ItemKind::StepHead(head)) => {
                let rect = |r: (f32, f32, f32, f32)| Bounds::new(at(placed.x + r.0, placed.y + r.1), size(px(r.2), px(r.3)));
                let pill = rect(placed_head.pill);
                window.paint_quad(gpui::fill(pill, head.pill).corner_radii(px(placed_head.pill.3 / 2.0)));
                let line_height = px(head.font_size * 1.25);
                let text_y = pill.origin.y + (pill.size.height - line_height) / 2.0;
                let _ = placed_head.label.paint(point(pill.origin.x + px(10.0), text_y), line_height, gpui::TextAlign::Left, None, window, cx);
                let button = rect(placed_head.present);
                window.paint_quad(gpui::fill(button, head.button).corner_radii(px(STEP_HEAD / 2.0)));
                let icon = STEP_HEAD * 0.56;
                let glyph = Bounds::new(point(button.origin.x + px((STEP_HEAD - icon) / 2.0), button.origin.y + px((STEP_HEAD - icon) / 2.0)), size(px(icon), px(icon)));
                let _ = window.paint_svg(glyph, "icons/Fullscreen.svg".into(), None, gpui::TransformationMatrix::unit(), head.icon, cx);
            }
            (Placed::CodeHead(placed_head), ItemKind::CodeHead(head)) => {
                let rect = |r: (f32, f32, f32, f32)| Bounds::new(at(placed.x + r.0, placed.y + r.1), size(px(r.2), px(r.3)));
                let fs = 0.9 * head.em;
                let well = rect(placed_head.well);
                window.paint_quad(gpui::fill(well, Hsla { a: 0.14, ..head.accent }).corner_radii(px(placed_head.well.2 / 2.0)));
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
                let mut button = |r: (f32, f32, f32, f32), icon: &'static str, fill: Hsla, ink: Hsla| {
                    let b = rect(r);
                    window.paint_quad(gpui::fill(b, fill).corner_radii(px(r.2 / 2.0)));
                    let d = r.2 * 0.52;
                    let glyph = Bounds::new(point(b.origin.x + px((r.2 - d) / 2.0), b.origin.y + px((r.3 - d) / 2.0)), size(px(d), px(d)));
                    let _ = window.paint_svg(glyph, SharedString::from(format!("icons/{icon}.svg")), None, gpui::TransformationMatrix::unit(), ink, cx);
                };
                if let Some(run) = placed_head.run {
                    let fill = Hsla { a: if head.running { 0.22 } else { 0.12 }, ..head.accent };
                    button(run, if head.running { "Stop" } else { "PlayArrow" }, fill, head.accent);
                }
                button(placed_head.copy, "ContentCopy", Hsla { a: 0.12, ..head.accent }, head.text);
            }
            (Placed::Rule, ItemKind::Rule { color }) => {
                window.paint_quad(gpui::fill(Bounds::new(at(placed.x, placed.y), size(px(placed.width), px(1.0))), *color));
            }
            (Placed::StepNav(placed_nav), ItemKind::StepNav(nav)) => {
                let prev_on = nav.current > 0;
                let next_on = nav.current + 1 < nav.count;
                let pb = Bounds::new(at(placed.x + placed_nav.prev_rect.0, placed.y + placed_nav.prev_rect.1), size(px(placed_nav.prev_rect.2), px(placed_nav.prev_rect.3)));
                let prev_bg = if prev_on { Hsla { a: 0.10, ..nav.muted } } else { Hsla { a: 0.04, ..nav.muted } };
                window.paint_quad(gpui::fill(pb, prev_bg).corner_radii(px(STEP_HEIGHT * 0.5)).border_widths(px(1.0)).border_color(if prev_on { nav.border } else { Hsla { a: 0.25, ..nav.border } }));
                let py = placed.y + (placed_nav.prev_rect.3 - f32::from(placed_nav.prev.font_size) * 1.25) / 2.0 - 1.5;
                let px_text = placed.x + placed_nav.prev_rect.0 + (placed_nav.prev_rect.2 - f32::from(placed_nav.prev.width)) / 2.0;
                let _ = placed_nav.prev.paint(at(px_text, py), px(f32::from(placed_nav.prev.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                let nb = Bounds::new(at(placed.x + placed_nav.next_rect.0, placed.y + placed_nav.next_rect.1), size(px(placed_nav.next_rect.2), px(placed_nav.next_rect.3)));
                let next_bg = if next_on { nav.primary } else { Hsla { a: 0.04, ..nav.muted } };
                let mut next_quad = gpui::fill(nb, next_bg).corner_radii(px(STEP_HEIGHT * 0.5));
                if !next_on {
                    next_quad = next_quad.border_widths(px(1.0)).border_color(Hsla { a: 0.25, ..nav.border });
                }
                window.paint_quad(next_quad);
                let ny = placed.y + (placed_nav.next_rect.3 - f32::from(placed_nav.next.font_size) * 1.25) / 2.0 - 1.5;
                let nx_text = placed.x + placed_nav.next_rect.0 + (placed_nav.next_rect.2 - f32::from(placed_nav.next.width)) / 2.0;
                let _ = placed_nav.next.paint(at(nx_text, ny), px(f32::from(placed_nav.next.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                if let Some(counter) = &placed_nav.counter {
                    let cy = placed.y + (STEP_HEIGHT - f32::from(counter.font_size) * 1.25) / 2.0 - 1.5;
                    let cx_text = placed.x + (placed.width - f32::from(counter.width)) / 2.0;
                    let _ = counter.paint(at(cx_text, cy), px(f32::from(counter.font_size) * 1.25), gpui::TextAlign::Left, None, window, cx);
                } else {
                    for (dx, dy, dw, dh, target) in &placed_nav.dots {
                        let color = if *target == nav.current { nav.primary } else { Hsla { a: 0.42, ..nav.muted } };
                        window.paint_quad(gpui::fill(Bounds::new(at(placed.x + dx, placed.y + dy), size(px(*dw), px(*dh))), color).corner_radii(px(*dh / 2.0)));
                    }
                }
            }
            (Placed::Table { columns, rows }, ItemKind::Table(table)) => {
                let total_w = columns.last().map_or(0.0, |(x, w)| x + w);
                let total_h = rows.last().map_or(0.0, |(y, h, _)| y + h);
                let frame = Bounds::new(at(placed.x, placed.y), size(px(total_w), px(total_h)));
                for (row_index, (top, h, cells)) in rows.iter().enumerate() {
                    let header = table.rows[row_index].first().is_some_and(|cell| cell.header);
                    if header {
                        let radius = px(14.0);
                        let top_radius = if row_index == 0 { radius } else { px(0.0) };
                        let bottom_radius = if row_index + 1 == rows.len() { radius } else { px(0.0) };
                        let header = Bounds::new(at(placed.x, placed.y + top), size(px(total_w), px(*h)));
                        window.paint_quad(gpui::fill(header, table.header_fill).corner_radii(gpui::Corners {
                            top_left: top_radius, top_right: top_radius,
                            bottom_left: bottom_radius, bottom_right: bottom_radius,
                        }));
                    }
                    if row_index > 0 {
                        window.paint_quad(gpui::fill(Bounds::new(at(placed.x, placed.y + top), size(px(total_w), px(1.0))), table.border));
                    }
                    for (column, cell) in cells.iter().enumerate() {
                        let (left, _) = columns[column];
                        richtext::paint(cell, at(placed.x + left + CELL_PAD_X, placed.y + top + CELL_PAD_Y), clip, window, cx);
                    }
                }
                window.paint_quad(gpui::outline(frame, table.border, gpui::BorderStyle::Solid).corner_radii(px(14.0)));
            }
            _ => {}
        }
        if let Some(color) = item.underline {
            let y = placed.y + placed.height + 6.0;
            window.paint_quad(gpui::fill(Bounds::new(at(placed.x, y), size(px(placed.width), px(1.0))), color));
        }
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
        x, width: 28.0, source, kind: richtext::FragmentKind::Box { height: 18.0, descent: 4.0, content }, link: None, ltr: false,
    };
    let line = |y: f32, fragments: Vec<richtext::Fragment>| richtext::Line { y, height: 24.0, baseline: 18.0, fragments, source: 0..0, align_shift: 0.0 };
    let text = Layout {
        lines: vec![
            line(0.0, vec![fragment(0.0, 2..5, BoxContent::Task { done: false, color }), fragment(28.0, 6..10, BoxContent::Empty)]),
            line(24.0, vec![fragment(0.0, 13..16, BoxContent::Task { done: true, color }), fragment(28.0, 17..20, BoxContent::Bullet(color))]),
        ],
        width: 200.0,
        height: 48.0,
        source: 0..20,
    };
    let layout = PageLayout {
        width: 220.0,
        height: 100.0,
        items: vec![PlacedItem { x: 10.0, y: 50.0, width: 200.0, height: 48.0, placed: Placed::Text(vec![(0.0, text)]) }],
        cards: Vec::new(),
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

/// Reserve the widest word or formula before distributing room for prose.
/// If they cannot all fit, satisfy short columns first and share the rest
/// equally. A single long equation should not split every row label.
fn table_widths(natural: &[f32], minimum: &[f32], width: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    if total <= width { return natural.to_vec(); }
    let needed: f32 = minimum.iter().sum();
    if needed > width {
        let mut order: Vec<_> = (0..minimum.len()).collect();
        order.sort_unstable_by(|&a, &b| minimum[a].total_cmp(&minimum[b]));
        let mut remaining = width;
        let mut widths = vec![0.0; minimum.len()];
        for (i, column) in order.into_iter().enumerate() {
            let share = remaining / (minimum.len() - i) as f32;
            let allocated = minimum[column].max(2.0 * CELL_PAD_X + 10.0).min(share);
            widths[column] = allocated;
            remaining -= allocated;
        }
        return widths;
    }
    let fraction = (width - needed) / (total - needed);
    minimum.iter().zip(natural).map(|(min, max)| min + (max - min) * fraction).collect()
}

#[test]
fn narrow_table_keeps_short_labels_whole_without_overflow() {
    // DSA's tree table has short task labels next to wide recurrences.
    assert_eq!(table_widths(&[300.0, 960.0], &[166.0, 510.0], 510.0), [166.0, 344.0]);
    assert_eq!(table_widths(&[900.0, 240.0, 800.0], &[500.0, 90.0, 450.0], 510.0), [210.0, 90.0, 210.0]);
    let natural = [96.0, 225.0, 960.0];
    let minimum = [96.0, 134.0, 180.0];
    for width in [160.0, 410.0, 515.0] {
        let widths = table_widths(&natural, &minimum, width);
        assert!((widths.iter().sum::<f32>() - width).abs() < 0.01);
        if width >= 410.0 { assert_eq!(widths[0], 96.0); }
    }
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
