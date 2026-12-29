//! One open note: its text, file and history, and the panes that show it
//! (the editor in Live or Source, Read, or both side by side in Split).
//! The editor is Reze's own GPUI text editor over the page layout
//! (`page`, `richtext`): caret, selection, IME, clipboard, undo, list
//! continuation and the Markdown shortcuts, as the GTK editor has them.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    point, px, size, App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, Style, Task, TouchPhase, UTF16Selection, Window, Entity, EventEmitter,
};
use gpui::prelude::*;
use gpui::AnimationExt;
use unicode_segmentation::UnicodeSegmentation;

use crate::actions::*;
use crate::live::Flavor;
use crate::note::Container;
use crate::page::{Page, PageLayout};
use crate::palette::Palette;
use crate::read::{self, Context as BuildContext};

mod autoscroll;
mod charts;
mod decks;
mod format;
pub use format::Tool;
pub mod dock;
mod history;
mod momentum;
mod near;
mod scrollbar;
mod scrolling;
mod link_hover;
mod pointer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Live,
    Source,
    Read,
    Split,
}

impl Mode {
    /// The mode's name in the agent bridge.
    pub fn agent_name(self) -> &'static str {
        match self {
            Mode::Live => "live",
            Mode::Source => "source",
            Mode::Read => "read",
            Mode::Split => "split",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Live => crate::i18n::tr("Live"),
            Mode::Source => crate::i18n::tr("Source"),
            Mode::Read => crate::i18n::tr("Read"),
            Mode::Split => crate::i18n::tr("Split"),
        }
    }

    pub fn split_fits(width: f32, scale: f32) -> bool {
        width >= 720.0 * scale
    }

    pub fn visible(self, split_available: bool) -> Self {
        if self == Self::Split && !split_available { Self::Read } else { self }
    }

    pub const ALL: [Mode; 4] = [Mode::Live, Mode::Source, Mode::Read, Mode::Split];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneKind {
    Editor,
    Reader,
}

/// One pane's page, its layout and scroll.
#[derive(Default)]
pub struct Pane {
    /// Its code blocks' text, by the number their headers carry.
    code: Vec<String>,
    page: Page,
    layout: PageLayout,
    tracks: decks::Tracks,
    /// What the page was built from, so it is built again only on change.
    built: Option<BuildKey>,
    parsed: read::ParsedNote,
    /// The editor page's parts, so an edit or caret move builds only
    /// what changed (`crate::incremental`).
    live_cache: crate::incremental::LiveCache,
    /// Per item of a page just built, the last layout's item whose shaped
    /// lines it can keep (`Page::layout_reusing`).
    reuse: Option<Vec<crate::incremental::Reuse>>,
    /// What Read's page was built with (as `live_cache` keeps for Live).
    read_settings: Option<u64>,
    /// The files the page's embeds read, and how often they have changed.
    embed_files: std::collections::BTreeSet<PathBuf>,
    embed_changes: u64,
    /// Revision, width and wide-formula room the layout was made at.
    laid_out: Option<(u64, u32, u32, u32)>,
    /// The tallest a picture may be (`page::picture_room`; 0: no limit).
    picture_room: f32,
    /// The pane at 100 %, for the step decks (`page::plan_deck`).
    deck_room: Option<crate::page::Room>,
    pub scroll: f32,
    /// Room kept free under the page for the formatting dock.
    cover: f32,
    /// The scroll when drawing was last asked for (`near`).
    near_at: f32,
    /// When the scroll last moved.
    moved: Option<Instant>,
    /// Live's figures as last drawn.
    drawn: crate::incremental::Drawn,
    /// Where the column sat on screen when last painted.
    origin: Point<Pixels>,
    viewport: Bounds<Pixels>,
    column: f32,
    pan_x: f32,
    zoom_focus: Option<f32>,
    /// Where across the pane a zoom is anchored (from the pane's centre),
    /// and the zoom last painted: a zoom keeps the point under the pointer
    /// in place sideways too, as a PDF viewer's.
    zoom_anchor_x: Option<f32>,
    /// The page point the gesture holds, and how far down the pane.
    zoom_hold: Option<(crate::zoom::Held, f32)>,
    painted_zoom: Option<f32>,
    /// The page's sideways travel each way (0 while it fits), as last
    /// painted, and a middle-button pan or horizontal scrollbar drag in
    /// progress (GTK's zoom surface).
    pan_limit: f32,
    pan_drag: Option<PanDrag>,
    /// Zoomed out, how wide a display formula may spread into the page's
    /// margins (`wide_room`); 0 at 100 % and above.
    wide_room: f32,
    details: std::collections::HashMap<usize, FigureDetail>,
    /// A spring toward a scroll target (Expressive motion).
    scroll_target: Option<f32>,
    scroll_frame: Option<Instant>,
    source_lines: Vec<usize>,
    /// Source unwrapped: how wide its longest line is (0 while wrapping),
    /// half of what overflows the column, and a caret to bring into view.
    content_width: f32,
    overflow: f32,
    follow_x: bool,
    preview: Option<crate::zoom_preview::Preview>,
    /// The wide block (table, formula) under the pointer: its indicator
    /// shows, and in Read the arrow keys pan it (GTK's `wide::HOVERED`).
    wide_hover: Option<usize>,
    /// The wide block last scrolled or left, and when: its indicator
    /// lingers, then fades.
    wide_poke: Option<(usize, Instant)>,
    /// A drag along a wide block's indicator: the block, where the
    /// pointer started across the page, and the offset then.
    wide_drag: Option<(usize, f32, f32)>,
    /// Kinetic glide, scrollbar and edge auto-scroll (`scrolling`).
    scrolling: scrolling::PaneScroll,
    /// A Markdown offset to put at the top once the page is next laid out
    /// (a remembered reading place, or one carried across a mode switch).
    place: Option<usize>,
    /// The place last revealed here, with the scroll and revision it gave:
    /// until either changes, leaving this mode takes the same place again,
    /// so switching back and forth never creeps.
    carried: Option<(usize, f32, u64)>,
}

/// Read's item for Markdown `offset`: of the blocks starting at or before
/// it, the last.
fn anchored_item(anchors: impl Iterator<Item = Option<usize>>, offset: usize) -> Option<usize> {
    anchors.enumerate().filter_map(|(index, at)| at.filter(|at| *at <= offset).map(|at| (index, at))).max_by_key(|(_, at)| *at).map(|(index, _)| index)
}

#[test]
fn a_reading_place_lands_on_the_block_that_holds_it() {
    let anchors = [None, Some(0), Some(10), None, Some(30)];
    assert_eq!(anchored_item(anchors.into_iter(), 12), Some(2));
    assert_eq!(anchored_item(anchors.into_iter(), 30), Some(4));
    assert_eq!(anchored_item([None, Some(5)].into_iter(), 2), None);
}

/// A drag that moves a magnified page (GTK `zoom_surface.rs`): the
/// middle button pans both ways, the horizontal scrollbar sideways.
#[derive(Clone, Copy)]
struct PanDrag {
    button: MouseButton,
    from: Point<Pixels>,
    pan_x: f32,
    scroll: f32,
    bar: bool,
}

pub(crate) struct FigureDetail {
    key: (u64, Option<crate::media::Look>),
    /// The last redraw, stretched while a newer one is drawn.
    pub(crate) image: Option<crate::crisp::Sharp>,
    wanted: crate::crisp::Raster,
    _task: Task<()>,
}

impl Pane {
    fn update_details(&mut self, kind: PaneKind, scale: f32, cx: &mut Context<NoteView>) {
        use crate::page::{ItemKind, Placed};
        use crate::richtext::BoxContent;
        // The viewport on the page, which paints at `origin` less the scroll.
        let seen_x = (f32::from(self.viewport.left() - self.origin.x), f32::from(self.viewport.right() - self.origin.x));
        let seen_y = (f32::from(self.viewport.top() - self.origin.y) + self.scroll, f32::from(self.viewport.bottom() - self.origin.y) + self.scroll);
        let height = f32::from(self.viewport.size.height);
        let visible = self.layout.visible_items(self.scroll - TOP_PAD, self.scroll + height);
        let overscan = (height * 0.5).max(160.0);
        let keep = self.layout.visible_items(self.scroll - TOP_PAD - overscan, self.scroll + height + overscan);
        // Pictures about to scroll in are decoded ahead.
        let ahead = self.layout.visible_items(self.scroll - TOP_PAD - height, self.scroll + 2.0 * height);
        for item in self.page.items.get(ahead).unwrap_or_default() {
            match &item.kind {
                ItemKind::Figure { content: BoxContent::Image(Some(image)), .. } => crate::stand_in::near(image),
                ItemKind::Text(paragraphs) => for piece in paragraphs.iter().flat_map(|paragraph| &paragraph.pieces) {
                    if let crate::richtext::Piece::Box { content: BoxContent::Image(Some(image)), .. } = piece {
                        crate::stand_in::near(image);
                    }
                },
                _ => {}
            }
        }
        for index in visible.clone() {
            let item = &self.page.items[index];
            let placed = &self.layout.items[index].placed;
            let (Placed::Figure { width, height }, ItemKind::Figure {
                content: BoxContent::Image(Some(base)), view: Some(view), ..
            }) = (placed, &item.kind) else {
                self.details.remove(&index);
                continue;
            };
            let Some(svg) = &view.svg else {
                self.details.remove(&index);
                continue;
            };
            let full = (f64::from(*width * scale), f64::from(*height * scale));
            if full.0 <= f64::from(crate::pictures::pixel_size(base).0) + 0.5 {
                self.details.remove(&index);
                continue;
            }
            let placed = &self.layout.items[index];
            let x = self.layout.figure_x(index, *width);
            let (mut from, mut to) = seen_x;
            // A wide figure is seen only through its block's window.
            if placed.overflow() > 0.0 {
                from = from.max(placed.x);
                to = to.min(placed.x + placed.width);
            }
            let share = |at: f32, start: f32, length: f32| f64::from((at - start) / length.max(1.0)).clamp(0.0, 1.0);
            let shown = [share(from, x, *width), share(seen_y.0, placed.y, *height), share(to, x, *width), share(seen_y.1, placed.y, *height)];
            let pass = view.pass;
            let key = (svg.id, pass);
            if self.details.get(&index).is_some_and(|d| d.key == key && d.wanted.covers(full, shown)) { continue; }
            let Some(raster) = crate::crisp::plan(full, shown) else { continue };
            let previous = self.details.remove(&index).filter(|d| d.key == key).and_then(|d| d.image);
            let svg = svg.clone();
            let task = cx.spawn(async move |this, cx| {
                // A fast scroll drops the task before decoding any pixels.
                cx.background_executor().timer(Duration::from_millis(90)).await;
                let image = cx.background_executor().spawn(async move { crate::crisp::render(&svg.text, raster, pass) }).await;
                let Some(image) = image else { return };
                let _ = this.update(cx, |view, cx| {
                    let details = &mut view.pane_mut(kind).details;
                    if let Some(detail) = details.get_mut(&index).filter(|d| d.key == key && d.wanted == raster) {
                        detail.image = Some(crate::crisp::Sharp { raster, image });
                        cx.notify();
                    }
                });
            });
            self.details.insert(index, FigureDetail { key, image: previous, wanted: raster, _task: task });
        }
        // Count new visible jobs first. Never evict visible detail, but
        // bound nearby decoded RGBA even on HiDPI displays.
        let mut pixels = 0u64;
        let mut nearby = 0;
        self.details.retain(|index, detail| {
            if visible.contains(index) { return true; }
            if !keep.contains(index) || detail.image.is_none() { return false; }
            nearby += 1;
            pixels += detail.wanted.pixels();
            true
        });
        const SPARE_PIXELS: u64 = 4 * 1024 * 1024; // 16 MiB per pane
        if nearby == 0 { return; }
        let mut spare = 8usize.saturating_sub(self.details.len() - nearby);
        if nearby > spare || pixels > SPARE_PIXELS {
            let centre = self.scroll + height * 0.5;
            let mut ranked: Vec<_> = self.details.keys().copied().filter(|i| !visible.contains(i)).collect();
            ranked.sort_unstable_by_key(|&i| {
                let item = &self.layout.items[i];
                (item.y + item.height * 0.5 - centre).abs() as u32
            });
            let mut left = SPARE_PIXELS;
            for index in ranked {
                let cost = self.details[&index].wanted.pixels();
                if spare == 0 || cost > left {
                    self.details.remove(&index);
                } else {
                    spare -= 1;
                    left -= cost;
                }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct BuildKey {
    revision: u64,
    /// The `<details>` and callout toggles, in Read.
    toggles: u64,
    steps: u64,
    active: Option<Range<usize>>,
    /// Live's opened source beyond the caret's line (`live::Reveal`).
    reveal: Option<crate::live::Reveal>,
    /// What Source's folds hide.
    folded: Vec<Range<usize>>,
    flavor: Option<Flavor>,
    palette: u64,
    settings: u64,
    size: u32,
    // A settled pane has no outstanding raster dependencies. Completions
    // in other windows must not trigger a full parse and layout here.
    pictures: Option<u64>,
    web: u64,
    scale: u32,
    /// Settings › Images & diagrams, so a new choice redraws pictures.
    media: u64,
    /// Python cells starting, stopping and finishing.
    cells: u64,
    /// The embedded notes' files as last read.
    embeds: u64,
    /// The column display formulas break to, while "Break long equations
    /// onto lines" is on (0 when off): a new width builds them again.
    breaks: u32,
}

pub enum NoteEvent {
    /// The words changed (title, dirty dot, autosave).
    Edited,
    /// Saved, renamed or reloaded.
    Saved,
    /// A link was followed: the target as written.
    OpenLink(String),
    PythonSetup(String),
    /// A message for the window, with a file it can offer to open.
    Notify(String, Option<PathBuf>),
    /// A picture or diagram was clicked: open it in the viewer.
    /// Read's pictures can be replaced or removed from the viewer.
    View(std::sync::Arc<crate::page::Viewable>, Option<std::sync::Arc<gpui::RenderImage>>, bool),
    /// A step deck's Present button: show the deck (as Markdown) full
    /// screen from this step, as GTK's presenter.
    Present(SharedString, usize, usize),
    /// A formatting button with a menu: open it with its bottom left corner
    /// here; the last is what » holds.
    FormatMenu(dock::Button, Point<Pixels>, Vec<dock::Button>),
    /// Notes or folders dropped on the page: the window opens them.
    Drop(Vec<PathBuf>),
}

impl EventEmitter<NoteEvent> for NoteView {}

pub struct NoteView {
    pub dock: dock::Dock,
    /// The formats last found, by revision and selection.
    formats: std::cell::Cell<Option<((u64, usize, usize), reze_document::editing::Formats)>>,
    pub path: Option<PathBuf>,
    /// Shared with the writer thread while a save is on its way.
    pub container: Option<Arc<Container>>,
    pub text: String,
    pub saved_text: String,
    pub untitled_number: usize,
    /// What an agent called a note it made, until it has a file: the tab's
    /// title and the extension Save As suggests.
    pub agent_name: Option<(String, &'static str)>,
    pub mode: Mode,
    split_available: bool,
    revision: u64,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// The x the caret keeps when moving up and down.
    goal_x: Option<f32>,
    undo: history::History,
    redo: history::History,
    last_edit: Option<(Instant, &'static str)>,
    pub editor: Pane,
    pub reader: Pane,
    focus: FocusHandle,
    selecting: Option<PaneKind>,
    /// The caret when nothing was last selected (Live keeps what was open
    /// there while a selection lasts), and where the last first click
    /// landed (a double click selects there even if the text has moved).
    reveal_held: usize,
    press_offset: usize,
    /// Source's folds, from entering Source until Live rebuilds the editor.
    source_folds: Option<crate::source_chrome::Folds>,
    /// Split: the divider is being dragged; the pointer is over Read, which
    /// then leads the scroll; the source scroll and Read layout last synced.
    dividing: bool,
    reader_leads: bool,
    split_seen: (f32, u64),
    /// Read's own selection (its shown text).
    read_selection: Range<usize>,
    pub palette: Palette,
    palette_key: u64,
    /// Bumped when a setting the page is built from may have changed.
    settings_generation: u64,
    pub find: Option<FindState>,
    caret_visible: bool,
    /// Whether the editor has a caret at all: not until it is clicked, and
    /// not across a change of mode. Without one the keys scroll, typing does
    /// nothing and Live shows no markers.
    caret_shown: bool,
    blink_epoch: usize,
    _blink: Option<Task<()>>,
    _pictures: Option<Task<()>>,
    /// Shaping the rest of a page while idle (`near`), and a scroll waiting
    /// for its place to be shaped.
    _fill: Option<Task<()>>,
    /// Looks again once the scroll rests, for drawings Read has not taken in.
    _held: Option<Task<()>>,
    reveal_later: Option<near::Reveal>,
    _disk_watch: Option<Task<()>>,
    /// The tab is in the background (`release_large_layout` until it is
    /// drawn again), and the pending release of what hidden views hold.
    hidden: bool,
    _release: Option<Task<()>>,
    /// The file's state another program wrote under unsaved edits, until
    /// the writer reloads it or keeps theirs. Autosave waits meanwhile.
    pub conflict: Option<crate::note::Disk>,
    /// Read's `<details>` sections and foldable callouts toggled against
    /// how they start.
    /// Shared with each build (`read::Context`), copied only if it changes
    /// while one holds it, as `cells` and `steps` are.
    toggled: std::rc::Rc<std::collections::HashSet<usize>>,
    /// Python cells' runs by code block number, the code each ran, and a
    /// stop flag for the ones running.
    cells: std::rc::Rc<std::collections::HashMap<usize, (String, crate::read::PyCell)>>,
    stops: std::collections::HashMap<usize, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    cells_generation: u64,
    /// Read's formulas in its shown text, from the last build.
    read_math: Vec<(Range<usize>, String)>,
    /// The step each deck in Read shows.
    steps: std::rc::Rc<std::collections::HashMap<usize, usize>>,
    /// Read's charts drawn at their sliders' values, and the sliders.
    charts: std::rc::Rc<crate::chart_controls::Charts>,
    chart_sliders: std::collections::HashMap<u64, crate::chart_controls::Moved>,
    /// Misspellings and grammar slips (byte ranges) for the revision
    /// they were found in, and the pending check.
    spelling: Vec<Range<usize>>,
    grammar: Vec<Range<usize>>,
    /// What the latest check was asked for.
    proofread_for: Option<crate::spell::Asked>,
    _proofread: Option<Task<()>>,
    /// The right-click menu, while open (GTK's context_menu).
    pub ctx_menu: Option<ContextMenu>,
    /// The menu just closed, while it fades out.
    ctx_leaving: Option<ContextMenu>,
    /// The `/` insert and `[[` note-link menus at the caret
    /// (`slash_menu.rs`, `wikilink_menu.rs`).
    pub caret_menus: crate::slash_menu::CaretMenus,
    /// The link under the pointer and its preview (`link_hover.rs`).
    link_hover: link_hover::LinkHover,
    /// The picture or table under the pointer, which shows its Copy button (GTK's
    /// table tools), by pane and item.
    hover_copy: Option<(PaneKind, usize)>,
    /// What the pointer is over, for its cursor.
    over: (PaneKind, pointer::Over),
    /// The code header control under the pointer and since when, whether it
    /// is held down, and the block just copied.
    code_hover: Option<(PaneKind, crate::page::CodeHit, Instant)>,
    code_pressed: bool,
    code_copied: Option<(usize, Instant)>,
    /// A captured drag on the long-deck slider.
    /// Resolve media through the owner without giving a temporary
    /// presentation the path or save identity of the source document.
    pub presenter_owner: Option<gpui::WeakEntity<NoteView>>,
    /// The last clicked deck, while it remains on screen.
    pub active_deck: Option<usize>,
    /// A drag and its release glide, with at most one neighbouring page.
    deck_slide: Option<decks::Slide>,
    /// When the swipe that last turned a deck was last heard.
    swipe_spent: Option<std::time::Instant>,
    /// When the current gesture last scrolled the page rather than a deck.
    page_swipe: Option<std::time::Instant>,
    /// Touch gestures report their start and end here.
    scroll_lifts: bool,
    /// Where notes are looked up from (the window's folder).
    pub workspace_root: Option<PathBuf>,
    autosave: Option<Task<()>>,
    /// The autosave on the writer thread: `saved_text` and `disk` are not
    /// news until `settle` has taken its result.
    writing: Option<Writing>,
    /// A long note's search after an edit, on its way: until it lands the
    /// old matches stand, moved along with the text.
    finding: Option<Task<()>>,
    pub disk: Option<crate::note::Disk>,
    pub zoom: f32,
    preview_zoom: Option<f32>,
    /// The shared zoom's change count this note has taken.
    zoom_generation: u64,
    /// The window whose zoom this note follows, once it has been drawn.
    zoom_window: Option<gpui::WindowId>,
    wheel_settle: Option<Task<()>>,
    /// Ctrl or Cmd, from the key events: a streamed or bridged pointer can
    /// send scroll events that carry no modifiers while the key is held.
    zoom_key: bool,
    /// A new search wants its deck turned, at the next frame.
    want_turn: bool,
    /// Forgets `zoom_key` when focus leaves: the release goes elsewhere.
    zoom_blur: Option<gpui::Subscription>,
    /// How much of the page's top the floating Find bar covers: a match is
    /// scrolled out from under it.
    pub find_cover: f32,
    /// A discrete zoom step in flight: where it is going and when it last
    /// moved.
    zoom_glide: Option<(f32, std::time::Instant)>,
    pinch_start: Option<f32>,
    display: Option<(Bounds<Pixels>, f32, f32)>,
    /// When the screen was last asked for its height.
    display_checked: Option<Instant>,
}

/// How long a hidden tab or mode keeps its pages: `REZE_RELEASE_AFTER`
/// seconds when set (GTK's `REZE_RELEASE_AFTER`), else 90 s.
fn release_delay(setting: Option<&str>) -> Duration {
    Duration::from_secs(setting.and_then(|seconds| seconds.trim().parse().ok()).unwrap_or(90))
}

/// Which panes a release frees, `(editor, reader)`: both of a background
/// tab, else the one the visible mode doesn't show.
fn panes_to_release(hidden_tab: bool, visible: Mode) -> (bool, bool) {
    if hidden_tab {
        return (true, true);
    }
    match visible {
        Mode::Read => (true, false),
        Mode::Live | Mode::Source => (false, true),
        Mode::Split => (false, false),
    }
}

/// What replaces the match at `range`: `with` as typed, or with `$1`
/// groups expanded against the whole text (so anchors and look-around
/// see the match in place) when the search is a regular expression.
fn replacement_for(regex: &regex::Regex, text: &str, range: &Range<usize>, with: &str, pattern: bool) -> String {
    if !pattern {
        return with.to_owned();
    }
    let mut out = String::new();
    if let Some(found) = regex.captures_at(text, range.start).filter(|c| c.get(0).is_some_and(|m| m.start() == range.start)) {
        found.expand(with, &mut out);
    }
    out
}

/// The find bar's count: "2 / 7", or for close matches GTK's "No exact
/// match · close 2 / 7".
fn replaced_status(count: usize) -> String {
    crate::i18n::trf("Replaced {count}", &[("count", &count.to_string())])
}

/// "2 of 7".
fn position(current: usize, total: usize) -> String {
    crate::i18n::trf("{current} of {total}", &[("current", &current.to_string()), ("total", &total.to_string())])
}

fn find_count(count: usize, current: Option<usize>, loose: bool) -> String {
    match (count, current) {
        (0, _) => crate::i18n::tr("No results").into(),
        (count, Some(index)) if loose => {
            let position = position(index + 1, count);
            crate::i18n::trf("No exact match · close {position}", &[("position", position.as_str())])
        }
        (count, Some(index)) => position(index + 1, count),
        (count, None) => format!("{count} found"),
    }
}

#[derive(Default, Clone)]
pub struct FindState {
    pub term: String,
    pub options: crate::find::Options,
    pub ranges: Vec<Range<usize>>,
    pub current: Option<usize>,
    /// Whether `ranges` are only close matches (no exact one), GTK's
    /// `loose_ranges` fallback: marked cooler, never replaced.
    pub loose: bool,
    /// The pattern does not compile.
    invalid: bool,
    /// How many Replace All changed, until the next search or edit.
    replaced: Option<usize>,
    /// Read's own matches, in the text Read shows (GTK searches the
    /// reader view, not the Markdown under it).
    pub read: crate::read_find::ReadFind,
    /// The Read page `read` was found in; `None` after the search changed.
    read_for: Option<BuildKey>,
    /// Words Read's pictures show, by SVG, while the bar is open.
    words: crate::read_find::Words,
    /// Where the matching words lie in pictures.
    places: crate::read_find::Places,
    finder: Option<crate::read_find::Finder>,
    /// A match in a hidden step, waiting for its deck to turn there.
    turning: Option<crate::read_find::Turn>,
}

/// Caret toggles before it stops blinking: ten seconds at 530 ms.
const BLINKS: u32 = 19;

/// `title` as a file name ending in `extension`.
fn file_name_for(title: &str, extension: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let name = name.trim().trim_matches('.');
    let name = [".md", ".reze"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name);
    format!("{}.{extension}", if name.is_empty() { "Untitled" } else { name })
}

impl NoteView {
    pub fn new(path: Option<PathBuf>, text: String, container: Option<Container>, mode: Mode, palette: Palette, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            path,
            container: container.map(Arc::new),
            saved_text: text.clone(),
            text,
            untitled_number: 0,
            agent_name: None,
            mode,
            split_available: true,
            revision: 1,
            selection: 0..0,
            reversed: false,
            marked: None,
            goal_x: None,
            undo: Default::default(),
            redo: Default::default(),
            last_edit: None,
            editor: Pane::default(),
            reader: Pane::default(),
            focus: cx.focus_handle(),
            selecting: None,
            reveal_held: 0,
            press_offset: 0,
            source_folds: None,
            dividing: false,
            reader_leads: false,
            split_seen: (0.0, 0),
            read_selection: 0..0,
            palette_key: 0,
            settings_generation: 0,
            palette,
            find: None,
            caret_visible: true,
            // A blank note is there to be typed in.
            formats: Default::default(),
            dock: dock::Dock::new(cx),
            caret_shown: false,
            blink_epoch: 0,
            _blink: None,
            _pictures: None,
            _fill: None,
            _held: None,
            reveal_later: None,
            _disk_watch: None,
            hidden: false,
            _release: None,
            conflict: None,
            toggled: Default::default(),
            cells: Default::default(),
            stops: Default::default(),
            cells_generation: 0,
            read_math: Vec::new(),
            steps: Default::default(),
            charts: Default::default(),
            chart_sliders: Default::default(),
            spelling: Vec::new(),
            grammar: Vec::new(),
            proofread_for: None,
            _proofread: None,
            ctx_menu: None,
            ctx_leaving: None,
            caret_menus: Default::default(),
            link_hover: Default::default(),
            hover_copy: None,
            over: (PaneKind::Editor, pointer::Over::Text),
            code_hover: None,
            code_pressed: false,
            code_copied: None,
            presenter_owner: None,
            active_deck: None,
            deck_slide: None,
            swipe_spent: None,
            page_swipe: None,
            scroll_lifts: false,
            workspace_root: None,
            autosave: None,
            writing: None,
            finding: None,
            disk: None,
            zoom: crate::zoom::last(),
            zoom_generation: 0,
            zoom_window: None,
            preview_zoom: None,
            wheel_settle: None,
            zoom_key: false,
            want_turn: false,
            zoom_blur: None,
            find_cover: 0.0,
            zoom_glide: None,
            pinch_start: None,
            display: None,
            display_checked: None,
        };
        view.caret_shown = view.text.is_empty();
        if let Some(path) = &view.path {
            view.disk = crate::note::Disk::read(path);
        }
        view.watch_disk(cx);
        view
    }

    /// GTK's check_disk, once a second: a note another program changed
    /// reloads when it has no unsaved edits; with edits, the conflict banner
    /// offers "Reload from disk" or "Keep mine" and stays until one is chosen.
    /// Hear of changes others make (GTK's `GFileMonitor`); where none are
    /// announced, look every second (every five while Reze is not active).
    /// A look costs one `stat`: the file is read and hashed only when its
    /// size or time moved (`note::Disk::changed`).
    fn watch_disk(&mut self, cx: &mut Context<Self>) {
        let changes = self.path.as_deref().and_then(crate::watch::file);
        if self.path.is_none() {
            self._disk_watch = None;
            return;
        }
        self._disk_watch = Some(cx.spawn(async move |this, cx| {
            if let Some(mut changes) = changes {
                // Anything written between the load and the watch.
                if this.update(cx, |view, cx| view.check_disk(cx)).is_err() {
                    return;
                }
                while changes.next().await {
                    cx.background_executor().timer(crate::watch::SETTLE).await;
                    changes.drain();
                    if this.update(cx, |view, cx| view.check_disk(cx)).is_err() {
                        return;
                    }
                }
            }
            loop {
                let Ok(delay) = this.update(cx, |_, cx| crate::watch::poll_delay(Duration::from_millis(1000), cx)) else { return };
                cx.background_executor().timer(delay).await;
                if this.update(cx, |view, cx| view.check_disk(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    pub fn check_disk(&mut self, cx: &mut Context<Self>) {
        // Our own write is not another program's: looked at again once it
        // has settled.
        if self.writing.is_some() {
            return;
        }
        let (Some(path), Some(known)) = (self.path.clone(), self.disk) else { return };
        if check_note_file(&path).is_err() {
            return;
        }
        let Some(now) = known.changed(&path) else { return };
        if self.dirty() {
            if self.conflict != Some(now) {
                self.autosave = None;
                self.conflict = Some(now);
                cx.notify();
            }
            return;
        }
        self.reload(cx);
    }

    /// Read the file again, replacing the words (as one undo step).
    fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.path.clone() else { return false };
        let Ok((text, container)) = open_note(&path) else { return false };
        self.container = Some(Arc::new(container));
        self.disk = crate::note::Disk::read(&path);
        self.saved_text = text.clone();
        self.conflict = None;
        if text != self.text {
            let caret = self.caret().min(text.len());
            let caret = (0..=caret).rev().find(|&at| text.is_char_boundary(at)).unwrap_or(0);
            let len = self.text.len();
            self.edit(0..len, &text, Some(caret..caret), "reload", cx);
            // The edit scheduled an autosave of what is already on disk.
            self.autosave = None;
        }
        cx.emit(NoteEvent::Saved);
        cx.notify();
        true
    }

    /// "Reload from disk": the other program's version replaces the
    /// unsaved edits, which are first kept as a recovered copy.
    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let copy = if self.dirty() {
            match recover_copy(self.path.as_deref(), &self.text) {
                Ok(copy) => Some(copy),
                Err(error) => {
                    cx.emit(NoteEvent::Notify(crate::i18n::trf("Could not keep a copy of your edits, so the note was not reloaded. {error}", &[("error", &error.to_string())]), None));
                    return;
                }
            }
        } else {
            None
        };
        if !self.reload(cx) {
            cx.emit(NoteEvent::Notify(crate::i18n::tr("Could not reload the note from disk.").into(), None));
            return;
        }
        if let Some(copy) = copy {
            cx.emit(NoteEvent::Notify(crate::i18n::tr("Reloaded from disk. Your edits are kept in a recovered copy.").into(), Some(copy)));
        }
    }

    /// "Keep mine": the next save writes over the other program's version.
    pub fn keep_mine(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(version) = self.conflict.take() else { return };
        self.disk = Some(version);
        if self.dirty() {
            self.schedule_autosave(cx);
        }
        cx.notify();
    }

    /// Open `path` (Markdown or a portable note).
    pub fn open(path: &Path, mode: Mode, palette: Palette, cx: &mut Context<Self>) -> anyhow::Result<Self> {
        let (text, container) = open_note(path)?;
        Ok(Self::new(Some(path.to_path_buf()), text, Some(container), mode, palette, cx))
    }

    /// Open `path` as a new view.
    pub fn open_entity(path: &Path, palette: Palette, cx: &mut App) -> anyhow::Result<Entity<Self>> {
        let (text, container) = open_note(path)?;
        let mode = crate::settings::mode_for(&text);
        let path = path.to_path_buf();
        Ok(cx.new(|cx| Self::new(Some(path), text, Some(container), mode, palette, cx)))
    }

    /// Changes with every edit, for work that follows the words.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn title(&self) -> String {
        self.title_ref().into_owned()
    }

    pub fn title_ref(&self) -> std::borrow::Cow<'_, str> {
        match &self.path {
            Some(path) => path.file_name().map(|n| n.to_string_lossy()).unwrap_or_else(|| crate::i18n::tr("Note").into()),
            // The welcome note is the one that never had a number.
            None if self.agent_name.is_some() => self.agent_name.as_ref().map(|(title, _)| title.as_str()).unwrap_or_default().into(),
            None if self.untitled_number == 0 && self.container.is_some() => crate::i18n::tr("Welcome").into(),
            None => crate::i18n::tr("Untitled").into(),
        }
    }

    /// The file name to offer when a note without a file is first saved.
    pub fn suggested_name(&self) -> String {
        self.agent_name.as_ref().map_or_else(|| "Untitled.md".into(), |(title, extension)| file_name_for(title, extension))
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    /// The tab went to the background. Large inactive documents can retain
    /// hundreds of MiB in shaped text, so theirs goes at once; any other
    /// tab's pages go once it has stayed hidden a while (`schedule_release`).
    /// Drop only reconstructible page data, keeping the edit and scroll state.
    pub fn release_large_layout(&mut self, cx: &mut Context<Self>) {
        self.hidden = true;
        self.schedule_release(cx);
        self.wheel_settle = None;
        self.pinch_start = None;
        self.preview_zoom = None;
        self.link_hover.hide(Instant::now());
        self.editor.details.clear();
        self.reader.details.clear();
        self.editor.preview = None;
        self.reader.preview = None;
        self.reader.parsed = Default::default();
        if self.text.len() < 256 * 1024 { return; }
        for pane in [&mut self.reader, &mut self.editor] {
            *pane = Pane { scroll: pane.scroll, ..Pane::default() };
        }
        self._pictures = None;
        crate::memory::trim_soon();
    }

    /// GTK's schedule_release: once a tab or mode has stayed hidden for
    /// 90 s (`REZE_RELEASE_AFTER` seconds to test), drop the pages it holds
    /// (`release_hidden`). A newer call restarts the wait.
    fn schedule_release(&mut self, cx: &mut Context<Self>) {
        let after = release_delay(std::env::var("REZE_RELEASE_AFTER").ok().as_deref());
        self._release = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |view, cx| {
                view._release = None;
                view.release_hidden(cx);
            });
        }));
    }

    /// GTK's release_hidden, whatever the note's size: the pages of a
    /// background tab, or the pane the mode doesn't show (Read's page in
    /// Live and Source, the editor's in Read), with their shaped text,
    /// pictures and formulas. They're built again on return; the text,
    /// undo history and scroll places stay.
    fn release_hidden(&mut self, cx: &mut Context<Self>) {
        let (editor, reader) = panes_to_release(self.hidden, self.visible_mode());
        let mut released = false;
        for (release, pane) in [(editor, &mut self.editor), (reader, &mut self.reader)] {
            if release && pane.built.is_some() {
                *pane = Pane { scroll: pane.scroll, ..Pane::default() };
                released = true;
            }
        }
        if reader && released {
            self.read_selection = 0..0;
            self.reader.parsed = Default::default();
        }
        if self.hidden {
            self._pictures = None;
            self.editor.details.clear();
            self.reader.details.clear();
        }
        if released {
            if crate::memory::debugging() {
                eprintln!("memory: released hidden views of {}", self.title_ref());
            }
            // Their pictures are no longer in use: trim them once idle,
            // and return the freed pages to the system.
            crate::pictures::schedule_sweep(cx);
            crate::memory::trim_soon();
        }
    }

    pub fn invalidate_reading(&mut self, cx: &mut Context<Self>) {
        // A new generation, not a forgotten page: the rebuild starts afresh
        // and still holds the reading place.
        self.settings_generation += 1;
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        if palette != self.palette {
            self.palette = palette;
            // A version, so what was built for the old colours is rebuilt.
            self.palette_key += 1;
            cx.notify();
        }
    }

    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        // Keep the reading place (GTK's `carry_position`): the text at the
        // top of the view being left goes to the top of the one shown.
        let place = self.reading_offset();
        self.mode = mode;
        // The new mode starts without a caret.
        self.caret_shown = self.text.is_empty();
        let caret = self.caret();
        self.selection = caret..caret;
        self.reversed = false;
        // The pane this mode hides goes after a while (GTK: unmap).
        self.schedule_release(cx);
        crate::stand_in::hidden(cx.entity_id());
        crate::pictures::schedule_sweep(cx);
        if let Some(place) = place {
            self.reveal_place(place, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus
    }

    // ---- Spelling and grammar -----------------------------------------------

    /// Check the note a moment after typing stops (GTK's pause), in the
    /// modes that edit; nothing while both checks are off. The check runs
    /// on the spell thread, so typing never waits for it, and its marks are
    /// dropped if the note changed meanwhile. A long note is checked around
    /// the view, and again once the view leaves the part checked (GTK's
    /// check_window).
    fn schedule_proofread(&mut self, cx: &mut Context<Self>) {
        let settings = crate::spell::settings();
        let shown = self.proofread_view();
        let dictionaries = crate::spell::dictionaries_generation();
        if let Some(asked) = &self.proofread_for {
            if crate::spell::up_to_date(asked, self.revision, settings, dictionaries, shown.as_ref().map(|(shown, _)| shown)) {
                return;
            }
        }
        if !self.editable() {
            return;
        }
        let window = crate::spell::check_window(&self.text, shown.map(|(_, around)| around));
        let revision = self.revision;
        self.proofread_for = Some((revision, settings, dictionaries, window.clone()));
        if settings == (false, false) {
            self.spelling.clear();
            self.grammar.clear();
            self._proofread = None;
            return;
        }
        self._proofread = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(450)).await;
            let Ok(Some(text)) = this.update(cx, |view, _| (view.revision == revision).then(|| view.text.clone())) else { return };
            let Ok(checked) = crate::spell::check_in_background(text, window, revision, settings).await else { return };
            let _ = this.update(cx, |view, cx| {
                if let Some((spelling, grammar)) = checked.current(view.revision) {
                    view.spelling = spelling;
                    view.grammar = grammar;
                    cx.notify();
                }
            });
        }));
    }

    /// For a long note, the editor's source on screen, and with a screen
    /// above and below it; `None` for a short note (checked whole) or
    /// before the editor is laid out.
    fn proofread_view(&self) -> Option<(Range<usize>, Range<usize>)> {
        let pane = &self.editor;
        let height = f32::from(pane.viewport.size.height);
        if self.text.len() <= crate::spell::WHOLE_NOTE_LIMIT || height <= 0.0 || pane.layout.items.is_empty() {
            return None;
        }
        let at = |x: f32, y: f32| pane.layout.offset_at(&pane.page, gpui::point(x, y.max(0.0))).min(self.text.len());
        let right = f32::MAX / 4.0;
        let shown = at(0.0, pane.scroll)..at(right, pane.scroll + height);
        let around = at(0.0, pane.scroll - height)..at(right, pane.scroll + 2.0 * height);
        Some((shown, around))
    }

    /// Right-click in the editor: suggestions for a misspelled word.
    /// GTK's right-click menu: what is under the pointer (a misspelling,
    /// a picture, a table, code, a formula, a link) and the selection.
    fn right_click(&mut self, kind: PaneKind, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = self.page_point(kind, event.position);
        let editor = kind == PaneKind::Editor;
        let offset = self.offset_for(kind, event.position);
        // A click outside the selection moves the caret there, so Paste
        // lands where the person pointed (GTK, Qt).
        if editor && self.editable() {
            self.show_caret(cx);
        }
        if editor && self.editable() && !(self.selection.start <= offset && offset <= self.selection.end) {
            self.selection = offset..offset;
        }
        let selection = if editor {
            self.text.get(self.selection.clone()).unwrap_or_default().to_owned()
        } else {
            read::copied_text(&self.reader.page.text, ordered(self.read_selection.clone()), &self.read_math)
        };
        let spelling = editor.then(|| self.spelling.iter().find(|range| range.start <= offset && offset <= range.end).cloned()).flatten().map(|range| {
            let word = self.text.get(range.clone()).unwrap_or_default().to_owned();
            let guesses = crate::spell::suggestions(&word, &self.text);
            (range, guesses)
        });
        let pane = self.pane(kind);
        let link = pane.layout.link_at(&pane.page, at).filter(|link| {
            ![crate::read::DETAILS_LINK, crate::read::STEP_LINK, crate::read::RUN_LINK, crate::read::COPY_LINK, crate::read::PY_SETUP].iter().any(|prefix| link.starts_with(prefix))
        });
        let picture = pane.layout.figure_at(&pane.page, at);
        let table = pane.layout.table_at(&pane.page, at).and_then(|index| match &pane.page.items[index].kind {
            crate::page::ItemKind::Table(table) => Some((index, table.markdown.clone(), table.html.clone())),
            _ => None,
        });
        // The code block or formula there, from the note's source: the
        // offset in the editor, the block's start in Read.
        let source_at = if editor {
            Some(offset)
        } else {
            pane.layout.item_at(at.y).and_then(|index| pane.page.items[index].anchor)
        };
        let block = source_at.and_then(|offset| {
            let offset = offset.min(self.text.len());
            let characters = self.text[..self.text.floor_char_boundary(offset)].chars().count();
            reze_document::copyable_at(&self.text, characters as i32)
        });
        self.link_hover.hide(Instant::now());
        self.ctx_menu = Some(ContextMenu { at: event.position, kind, spelling, selection, link, picture, table, tools: false, block, steps: None, serial: crate::menu::serial() });
        cx.notify();
    }

    /// The Menu key or Shift+F10: the right-click menu at the caret, or at
    /// Read's selection.
    fn menu_key(&mut self, _: &OpenContextMenu, _: &mut Window, cx: &mut Context<Self>) {
        let kind = if self.visible_mode() == Mode::Read { PaneKind::Reader } else { PaneKind::Editor };
        let offset = match kind {
            PaneKind::Editor if self.reversed => self.selection.start,
            PaneKind::Editor => self.selection.end,
            PaneKind::Reader => ordered(self.read_selection.clone()).end,
        };
        let pane = self.pane(kind);
        let (x, y, height) = pane.layout.caret(&pane.page, offset);
        // Scrolled out of sight, the menu opens at the pane's edge.
        let bounds = pane.viewport;
        let top = (pane.origin.y + px(y - pane.scroll + height / 2.0)).max(bounds.top()).min(bounds.bottom());
        let position = point(pane.origin.x + px(x), top);
        let event = MouseDownEvent { button: MouseButton::Right, position, modifiers: Default::default(), click_count: 1, first_mouse: false };
        self.right_click(kind, &event, cx);
    }

    /// Escape closes the right-click menu first; whether it was open.
    pub fn close_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.ctx_menu.take() else { return false };
        self.leave_menu(menu, cx);
        true
    }

    /// Let the closed menu fade out.
    fn leave_menu(&mut self, menu: ContextMenu, cx: &mut Context<Self>) {
        if crate::theme::expressive() {
            let serial = menu.serial;
            self.ctx_leaving = Some(menu);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(crate::menu::OUT_MS)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.ctx_leaving.as_ref().is_some_and(|menu| menu.serial == serial) {
                        this.ctx_leaving = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn spell_choice(&mut self, guess: Option<String>, cx: &mut Context<Self>) {
        let Some((range, _)) = self.ctx_menu.take().and_then(|menu| menu.spelling) else { return };
        let word = self.text.get(range.clone()).unwrap_or_default().to_owned();
        match guess {
            Some(guess) => {
                let caret = range.start + guess.len();
                self.edit(range, &guess, Some(caret..caret), "spell", cx);
            }
            None => {
                crate::spell::learn(&word, &self.text);
                self.proofread_for = None;
            }
        }
        cx.notify();
    }

    // ---- Link previews -------------------------------------------------------

    fn copy_picture(view: &crate::page::Viewable, image: Option<&std::sync::Arc<gpui::RenderImage>>, paper: gpui::Hsla, what: crate::viewer::CopyAs, cx: &mut Context<Self>) {
        let message = match crate::viewer::copy_to_clipboard(view, image, (0.0, 0.0), paper, what, cx) {
            true if what == crate::viewer::CopyAs::Source => "Copied the source.",
            true if what == crate::viewer::CopyAs::Svg => "Copied the SVG.",
            true => "Copied the picture.",
            false => "Could not copy the picture.",
        };
        cx.emit(NoteEvent::Notify(crate::i18n::tr(message).into(), None));
    }

    /// GTK's "Copy as image": the table drawn at twice its size.
    fn copy_table_image(&mut self, kind: PaneKind, index: usize, cx: &mut Context<Self>) {
        let pane = self.pane(kind);
        let png = crate::snapshot::table_svg(&pane.page, &pane.layout, index, &self.palette)
            .and_then(|svg| crate::snapshot::raster_within(&svg, 2.0, false, 8192.0, usize::MAX));
        let message = match png {
            Some((bytes, ..)) if crate::clipboard::copy(ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.clone())), None, cx) => "Copied the picture.",
            _ => "Could not copy the picture.",
        };
        cx.emit(NoteEvent::Notify(crate::i18n::tr(message).into(), None));
    }

    /// GTK's `copy-formula-image`: the formula at twice its size, on the
    /// page's paper.
    fn copy_formula_image(&mut self, tex: &str, display: bool, cx: &mut Context<Self>) {
        let ink = Palette::bytes(self.palette.text);
        let size = f64::from(self.text_size());
        let message = match formula_on_paper(tex, display, size, ink, Palette::bytes(self.palette.surface)) {
            Some(bytes) if crate::clipboard::copy(ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.clone())), None, cx) => "Copied the picture.",
            _ => "Could not copy the picture.",
        };
        cx.emit(NoteEvent::Notify(crate::i18n::tr(message).into(), None));
    }

    /// The pointer moved with no button down: track the link under it, and
    /// show its preview once it rests there (GTK's link tooltips).
    fn hover(&mut self, kind: PaneKind, position: Point<Pixels>, cx: &mut Context<Self>) {
        // Read shows links; the editor's are links too in Live and Source.
        let at = self.page_point(kind, position);
        let pane = self.pane(kind);
        let table = pane.layout.table_at(&pane.page, at).or_else(|| pane.layout.figure_index_at(&pane.page, at)).map(|index| (kind, index));
        if table != self.hover_copy {
            self.hover_copy = table;
            cx.notify();
        }
        let pane = self.pane(kind);
        let code = pane.layout.code_head_at(&pane.page, at).or_else(|| pane.layout.steps_at(&pane.page, at));
        if code != self.code_hover.map(|(_, hit, _)| hit) {
            self.code_hover = code.map(|hit| (kind, hit, Instant::now()));
            cx.notify();
        }
        let live = kind == PaneKind::Editor && self.visible_mode() == Mode::Live;
        let pane = self.pane(kind);
        let copy = table.is_some_and(|(_, index)| {
            let rect = pane.layout.figure_copy_rect(&pane.page, index).or_else(|| pane.layout.table_copy_rect(index, live));
            let edit = pane.layout.table_edit_rect(index).filter(|_| live);
            [rect, edit].into_iter().flatten().any(|(x, y, side)| (x..=x + side).contains(&at.x) && (y..=y + side).contains(&at.y))
        });
        let over = if copy { pointer::Over::Button } else { pointer::Over::at(&pane.layout, &pane.page, at, kind == PaneKind::Reader) };
        if self.over != (kind, over) {
            self.over = (kind, over);
            cx.notify();
        }
        let pane = self.pane(kind);
        let link = pane.layout.link_at(&pane.page, at).filter(|link| {
            ![crate::read::DETAILS_LINK, crate::read::STEP_LINK, crate::read::RUN_LINK, crate::read::COPY_LINK, crate::read::PY_SETUP].iter().any(|prefix| link.starts_with(prefix))
        });
        self.track_link(link, position, cx);
    }

    fn context_menu_view(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let leaving = self.ctx_menu.is_none();
        let menu = self.ctx_menu.as_ref().or(self.ctx_leaving.as_ref())?;
        let serial = menu.serial;
        let p = self.palette.clone();
        let editable = menu.kind == PaneKind::Editor && self.editable();
        let tr = crate::i18n::tr;
        type Run = Box<dyn Fn(&mut NoteView, &mut Window, &mut Context<NoteView>)>;
        let mut sections: Vec<Vec<(SharedString, String, bool, Option<Run>)>> = Vec::new();
        if let Some((range, guesses)) = &menu.spelling {
            let word = self.text.get(range.clone()).unwrap_or_default().to_owned();
            let mut rows: Vec<(SharedString, String, bool, Option<Run>)> = Vec::new();
            if guesses.is_empty() {
                rows.push(("ctx-spell-none".into(), tr("No suggestions").into(), false, None));
            }
            for (index, guess) in guesses.iter().enumerate() {
                let chosen = guess.clone();
                rows.push((SharedString::from(format!("ctx-spell-{index}")), guess.clone(), true, Some(Box::new(move |view, _, cx| view.spell_choice(Some(chosen.clone()), cx)))));
            }
            sections.push(rows);
            sections.push(vec![("ctx-spell-learn".into(), crate::i18n::trf("Add “{word}” to dictionary", &[("word", &word)]), false, Some(Box::new(|view, _, cx| view.spell_choice(None, cx))))]);
        }
        if let Some((deck, current, names)) = &menu.steps {
            let deck = *deck;
            let rows: Vec<(SharedString, String, bool, Option<Run>)> = names.iter().enumerate().map(|(step, name)| {
                let mark = if step == *current { "• " } else { "" };
                (SharedString::from(format!("ctx-step-{step}")), format!("{mark}{name}"), false, Some(Box::new(move |view: &mut NoteView, _: &mut Window, cx: &mut Context<NoteView>| view.turn(deck, step, cx)) as Run))
            }).collect();
            sections.push(rows);
        }
        if let Some((view, image)) = &menu.picture {
            let mut rows: Vec<(SharedString, String, bool, Option<Run>)> = Vec::new();
            for what in crate::viewer::choices(view, image.as_ref()) {
                let (view, image) = (view.clone(), image.clone());
                rows.push((SharedString::from(format!("ctx-copy-{what:?}")), what.label().into(), false, Some(Box::new(move |note, _, cx| {
                    Self::copy_picture(&view, image.as_ref(), note.palette.surface, what, cx);
                }))));
            }
            sections.push(rows);
        }
        if let Some((index, markdown, html)) = menu.table.clone() {
            let kind = menu.kind;
            sections.push(vec![
                ("ctx-table".into(), tr("Copy as Markdown").into(), false, Some(Box::new(move |_, _, cx| {
                    // As GTK: the Markdown, with HTML beside it.
                    if crate::clipboard::copy(ClipboardItem::new_string(markdown.to_string()), Some(&html), cx) {
                        cx.emit(NoteEvent::Notify(crate::i18n::tr("Copied the table as Markdown.").into(), None));
                    }
                }))),
                ("ctx-table-image".into(), tr("Copy as image").into(), false, Some(Box::new(move |view, _, cx| view.copy_table_image(kind, index, cx)))),
            ]);
        }

        match menu.block.clone() {
            // The drawing's own rows already give its source.
            Some(reze_document::Copyable::Code(_)) if menu.picture.as_ref().is_some_and(|(view, _)| view.source.is_some()) => {}
            Some(reze_document::Copyable::Code(code)) => sections.push(vec![("ctx-code".into(), tr("Copy code").into(), false, Some(Box::new(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                cx.emit(NoteEvent::Notify(crate::i18n::tr("Copied the code.").into(), None));
            })))]),
            Some(reze_document::Copyable::Math { tex, display }) => {
                let formula = tex.clone();
                sections.push(vec![
                    ("ctx-latex".into(), tr("Copy LaTeX").into(), false, Some(Box::new(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(tex.clone()));
                        cx.emit(NoteEvent::Notify(crate::i18n::tr("Copied the LaTeX.").into(), None));
                    }))),
                    ("ctx-latex-image".into(), tr("Copy as image").into(), false, Some(Box::new(move |view, _, cx| view.copy_formula_image(&formula, display, cx)))),
                ]);
            }
            None => {}
        }
        if let Some(link) = menu.link.clone() {
            let external = link.contains("://") || link.starts_with("mailto:");
            let open = link.clone();
            sections.push(vec![
                ("ctx-open-link".into(), tr(if external { "Open link" } else { "Open linked note" }).into(), false, Some(Box::new(move |_, _, cx| cx.emit(NoteEvent::OpenLink(open.to_string()))))),
                ("ctx-copy-link".into(), tr("Copy link address").into(), false, Some(Box::new(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()))))),
            ]);
        }
        if editable {
            sections.push(vec![
                ("ctx-undo".into(), tr("Undo").into(), false, Some(Box::new(|view, _, cx| view.undo(cx)))),
                ("ctx-redo".into(), tr("Redo").into(), false, Some(Box::new(|view, _, cx| view.redo(cx)))),
            ]);
        }
        let selected = !menu.selection.trim().is_empty();
        let mut clipboard: Vec<(SharedString, String, bool, Option<Run>)> = Vec::new();
        // With nothing selected there is nothing to cut or copy: no dead rows
        // beside the block's own copies.
        if editable && selected {
            clipboard.push(("ctx-cut".into(), tr("Cut").into(), false, Some(Box::new(|view, window, cx| view.cut(&Cut, window, cx)))));
        }
        if selected {
            clipboard.push(("ctx-copy".into(), tr("Copy").into(), false, Some(Box::new(|view, window, cx| view.copy(&Copy, window, cx)))));
        }
        if editable {
            clipboard.push(("ctx-paste".into(), tr("Paste").into(), false, Some(Box::new(|view, window, cx| view.paste(&Paste, window, cx)))));
            clipboard.push(("ctx-paste-plain".into(), tr("Paste as plain text").into(), false, Some(Box::new(|view, _, cx| view.paste_plain(cx)))));
        }
        clipboard.push(("ctx-select-all".into(), tr("Select all").into(), false, Some(Box::new(|view, window, cx| view.select_all(&SelectAll, window, cx)))));
        sections.push(clipboard);
        if selected {
            let (google, chat) = (menu.selection.clone(), menu.selection.clone());
            sections.push(vec![
                ("ctx-google".into(), tr("Search Google").into(), false, Some(Box::new(move |_, _, cx| {
                    let url = format!("https://www.google.com/search?q={}", percent_encode(google.trim()));
                    if url.len() > 8000 {
                        cx.emit(NoteEvent::Notify(crate::i18n::tr("This selection is too long for a search. Select a smaller excerpt.").into(), None));
                    } else {
                        crate::links::open_url(&url, cx);
                    }
                }))),
                ("ctx-chatgpt".into(), tr("Ask ChatGPT…").into(), false, Some(Box::new(move |_, _, cx| {
                    // As GTK: the excerpt goes to the clipboard, to review before sending.
                    cx.write_to_clipboard(ClipboardItem::new_string(chat.clone()));
                    crate::links::open_url("https://chatgpt.com/", cx);
                    cx.emit(NoteEvent::Notify(crate::i18n::tr("Selected text copied. Paste it into ChatGPT, review it, then send.").into(), None));
                }))),
            ]);
        }
        let mut note: Vec<(SharedString, String, bool, Option<Run>)> = Vec::new();
        if editable {
            note.push(("ctx-insert".into(), tr("Insert image or file…").into(), false, Some(Box::new(|_, window, cx| window.dispatch_action(Box::new(crate::actions::InsertMedia), cx)))));
        }
        note.push(("ctx-find".into(), tr("Find in note").into(), false, Some(Box::new(|_, window, cx| window.dispatch_action(Box::new(crate::actions::Find), cx)))));
        if menu.kind == PaneKind::Reader {
            note.push(("ctx-live".into(), tr("Edit in Live").into(), false, Some(Box::new(|_, window, cx| window.dispatch_action(Box::new(crate::actions::ModeLive), cx)))));
        }
        // Unsaved edits are kept as a recovered copy first.
        if self.path.is_some() {
            note.push(("ctx-reload".into(), tr("Reload from disk").into(), false, Some(Box::new(|view, _, cx| view.reload_from_disk(cx)))));
        }
        sections.push(note);
        if menu.tools {
            sections.retain(|rows| rows.iter().any(|(id, ..)| id.to_string().starts_with("ctx-table") || id.to_string().starts_with("ctx-copy-") || id.to_string().starts_with("ctx-step")));
        }

        let mut groups: Vec<Vec<gpui::AnyElement>> = Vec::new();
        for rows in sections {
            let mut group = Vec::new();
            for (id, label, strong, run) in rows {
                // The keys beside its window actions, and the system's own.
                let keys = menu_shortcut(&id).map(crate::actions::keys).filter(|keys| !keys.is_empty()).or_else(|| fixed_keys(&id));
                let row = crate::menu::row(id.clone(), label.clone().into(), menu_icon(&id), keys, run.is_some(), &p)
                    .named(gpui::Role::MenuItem, label)
                    .when(strong, |d| d.font_weight(gpui::FontWeight(700.0)));
                group.push(match run {
                    Some(run) => row
                        .on_click(cx.listener(move |view, _: &gpui::ClickEvent, window, cx| {
                            // Nothing more from a menu already leaving.
                            let Some(menu) = view.ctx_menu.take() else { return };
                            // A spelling row reads the menu it was on.
                            view.ctx_menu = Some(menu);
                            run(view, window, cx);
                            view.close_menu(cx);
                        }))
                        .into_any_element(),
                    None => row.into_any_element(),
                });
            }
            if !group.is_empty() {
                groups.push(group);
            }
        }
        let list = crate::menu::stack(groups, &p)
            .id("note-context-menu")
            .role(gpui::Role::Menu)
            .min_w(px(260.0))
            .max_h(px(620.0))
            .overflow_y_scroll()
            .when(!leaving, |d| {
                d.occlude().on_mouse_down_out(cx.listener(|view, _: &MouseDownEvent, _, cx| {
                    view.close_menu(cx);
                }))
            });
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(menu.at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(crate::menu::moving(list, serial, leaving)),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// Paste as plain text: the clipboard's words as they are, with no link
    /// or LaTeX repair.
    fn paste_plain(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_selection(&text.replace("\r\n", "\n"), "paste", cx);
        }
    }

    // ---- Python cells -------------------------------------------------------

    /// GTK's Run button: run code block `number` with the chosen Python in
    /// the note's folder; a second press stops it. Nothing runs on open.
    fn run_cell(&mut self, kind: PaneKind, number: usize, cx: &mut Context<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        if let Some(stop) = self.stops.get(&number) {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let Some(code) = self.pane(kind).code.get(number).cloned() else { return };
        let folder = self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        self.stops.insert(number, stop.clone());
        std::rc::Rc::make_mut(&mut self.cells).insert(number, (code.clone(), crate::read::PyCell::Running));
        self.cells_generation += 1;
        cx.notify();
        let ran = code.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::python::run(crate::python::interpreter().as_deref(), &ran, folder.as_deref(), &stop) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.stops.remove(&number);
                std::rc::Rc::make_mut(&mut view.cells).insert(number, (code, crate::read::PyCell::Done(std::sync::Arc::new(result))));
                view.cells_generation += 1;
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Pictures landing from the drawing thread ---------------------------

    /// Arm only when a page requests an outstanding picture. Rebuilding a
    /// settled tab must not require a permanent polling task. The drawing
    /// thread wakes this when a picture lands (GTK's async callbacks:
    /// `render_cache::landed_since`); only web pictures and YouTube cards,
    /// which have no waker, are still checked every 60ms while they load.
    fn watch_pictures(&mut self, mut seen: u64, cx: &mut Context<Self>) {
        if self._pictures.is_some() { return; }
        self._pictures = Some(cx.spawn(async move |this, cx| {
            // What the drawing thread had landed when `seen` was last
            // brought up to date; anything after it wakes the wait.
            let mut drawn = crate::render_cache::landed();
            loop {
                if drawn + crate::youtube::landed() == seen {
                    let web = crate::web_images::pending() || crate::youtube::pending();
                    // The bound only covers a check missed between landings.
                    let bound = Duration::from_millis(if web { 60 } else { 2000 });
                    let landed = crate::render_cache::landed_since(drawn);
                    let timer = cx.background_executor().timer(bound);
                    futures::future::select(std::pin::pin!(landed), std::pin::pin!(timer)).await;
                }
                let pending = crate::render_cache::waiting() != 0 || crate::web_images::pending() || crate::youtube::pending();
                drawn = crate::render_cache::landed();
                let now = drawn + crate::youtube::landed();
                if now != seen || !pending {
                    let changed = now != seen;
                    if this.update(cx, |view, cx| {
                        if !pending { view._pictures = None; }
                        if changed {
                            cx.notify();
                            // Pictures replaced others: trim once Read is idle.
                            crate::pictures::schedule_sweep(cx);
                        }
                    }).is_err() || !pending { break; }
                    seen = now;
                }
            }
        }));
    }

    // ---- Caret blink ------------------------------------------------------

    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        self._blink = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            // As GTK (`gtk-cursor-blink-timeout`): after ten seconds without
            // input the caret stays lit, so an idle note draws no frames.
            for toggle in 1.. {
                let done = toggle >= BLINKS;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.blink_epoch != epoch {
                            return false;
                        }
                        view.caret_visible = done || !view.caret_visible;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive || done {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(530)).await;
            }
        }));
    }

    // ---- Selection --------------------------------------------------------

    pub fn caret(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    /// A selection shows where it is, with or without a caret.
    fn has_caret(&self) -> bool {
        self.caret_shown || !self.selection.is_empty()
    }

    /// The pointer put the caret here.
    fn show_caret(&mut self, cx: &mut Context<Self>) {
        self.caret_shown = true;
        self.restart_blink(cx);
        cx.notify();
    }

    /// Without a caret the arrows move the page: by `lines` of text.
    fn scroll_keys(&mut self, lines: f32, cx: &mut Context<Self>) {
        let step = self.text_size() * crate::reading::line_height() as f32;
        let pane = if self.visible_mode() == Mode::Read { &mut self.reader } else { &mut self.editor };
        let from = pane.scroll_target.unwrap_or(pane.scroll);
        pane.scroll_target = Some((from + lines * step).clamp(0.0, pane.max_scroll()));
        cx.notify();
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    /// The note's Markdown shown on screen (byte range), for agents'
    /// reading context: the editor's lines in view, or Read's blocks.
    pub fn visible_source(&self) -> Range<usize> {
        let reading = self.visible_mode() == Mode::Read;
        let pane = if reading { &self.reader } else { &self.editor };
        let height = f32::from(pane.viewport.size.height).max(1.0);
        let (top, bottom) = (pane.scroll, pane.scroll + height);
        if reading {
            let anchors: Vec<usize> = pane
                .layout
                .items
                .iter()
                .zip(&pane.page.items)
                .filter(|(placed, _)| placed.y + placed.height >= top && placed.y <= bottom)
                .filter_map(|(_, item)| item.anchor)
                .collect();
            let start = anchors.iter().min().copied().unwrap_or(0).min(self.text.len());
            let after = pane.page.items.iter().filter_map(|item| item.anchor).filter(|at| *at > anchors.iter().max().copied().unwrap_or(0)).min();
            return start..after.unwrap_or(self.text.len()).max(start);
        }
        let start = pane.layout.offset_at(&pane.page, gpui::point(0.0, top)).min(self.text.len());
        let end = pane.layout.offset_at(&pane.page, gpui::point(f32::MAX / 4.0, bottom)).min(self.text.len()).max(start);
        start..end
    }

    /// A picture of the pane on screen (Read in Read and Split), `width`
    /// pixels wide, for agents.
    pub fn snapshot(&self, width: u32, jpeg: bool) -> Option<(Vec<u8>, u32, u32)> {
        let pane = if matches!(self.mode, Mode::Read | Mode::Split) { &self.reader } else { &self.editor };
        let (w, h) = (f32::from(pane.viewport.size.width), f32::from(pane.viewport.size.height));
        if w < 10.0 || h < 10.0 || pane.layout.items.is_empty() {
            return None;
        }
        let left = f32::from(pane.origin.x - pane.viewport.origin.x);
        let top = pane.scroll - f32::from(pane.origin.y - pane.viewport.origin.y);
        let reading = matches!(self.mode, Mode::Read | Mode::Split);
        let overlay = crate::snapshot::Overlay {
            palette: &self.palette,
            selection: if reading { ordered(self.read_selection.clone()) } else { self.selection.clone() },
            matches: self.find.as_ref().and_then(|find| match self.mode {
                Mode::Split => None,
                Mode::Read => Some((find.read.ranges.as_slice(), find.read.current, find.read.loose)),
                _ => Some((find.ranges.as_slice(), find.current, find.loose)),
            }),
            gutter: (self.mode == Mode::Source && crate::settings::line_numbers())
                .then(|| (pane.source_lines.as_slice(), self.caret(), self.text_size() * 0.8 * 0.92)),
        };
        let svg = crate::snapshot::svg(&pane.page, &pane.layout, left, top, w, h, overlay);
        crate::snapshot::raster(&svg, width as f32 / w, jpeg)
    }

    /// Replace the whole note with `next` as one undoable edit of only the
    /// part that changed (an agent's write).
    pub fn replace_text(&mut self, next: &str, cx: &mut Context<Self>) {
        self.replace_changed(next, false, cx);
    }

    /// `replace_text` for links that follow a rename: the caret stays at its
    /// words and the note where it was scrolled.
    pub fn update_links(&mut self, next: &str, cx: &mut Context<Self>) {
        let (scroll, later) = (self.editor.scroll, self.reveal_later);
        self.replace_changed(next, true, cx);
        self.editor.scroll = scroll;
        self.reveal_later = later;
    }

    fn replace_changed(&mut self, next: &str, stay: bool, cx: &mut Context<Self>) {
        if self.text == next {
            return;
        }
        let old = self.text.clone();
        let prefix = old.bytes().zip(next.bytes()).take_while(|(a, b)| a == b).count();
        let mut prefix = prefix;
        while !old.is_char_boundary(prefix) || !next.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let max_suffix = (old.len() - prefix).min(next.len() - prefix);
        let mut suffix = old.bytes().rev().zip(next.bytes().rev()).take(max_suffix).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(old.len() - suffix) || !next.is_char_boundary(next.len() - suffix) {
            suffix -= 1;
        }
        let select = stay.then(|| {
            let (end, grown) = (old.len() - suffix, next.len() - suffix);
            let place = |at: usize| match at {
                at if at <= prefix => at,
                at if at >= end => at - end + grown,
                at => (prefix..=at.min(grown)).rev().find(|&at| next.is_char_boundary(at)).unwrap_or(prefix),
            };
            place(self.selection.start)..place(self.selection.end)
        });
        let reversed = self.reversed;
        self.edit(prefix..old.len() - suffix, &next[prefix..next.len() - suffix], select, "agent", cx);
        self.reversed = stay && reversed;
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = crate::long::step_over(&self.text, self.caret().min(self.text.len()), self.clamp(offset));
        self.selection = offset..offset;
        self.reversed = false;
        self.after_move(cx);
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = crate::long::step_over(&self.text, self.caret().min(self.text.len()), self.clamp(offset));
        if self.reversed {
            self.selection.start = offset;
        } else {
            self.selection.end = offset;
        }
        if self.selection.end < self.selection.start {
            self.reversed = !self.reversed;
            self.selection = self.selection.end..self.selection.start;
        }
        self.after_move(cx);
    }

    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let (start, end) = (self.clamp(range.start), self.clamp(range.end));
        self.selection = start.min(end)..start.max(end);
        self.reversed = false;
        self.after_move(cx);
    }

    fn after_move(&mut self, cx: &mut Context<Self>) {
        if self.visible_mode() == Mode::Live {
            self.active_deck = None;
        }
        self.reveal_caret();
        self.restart_blink(cx);
        // A drag sets PRIMARY once, on release (`mouse_up`).
        if self.selecting.is_none() {
            self.sync_primary(PaneKind::Editor, cx);
        }
        cx.notify();
    }

    /// Linux's PRIMARY selection follows the selection, as GtkTextView's
    /// does, so a middle click elsewhere pastes it. An empty selection
    /// leaves PRIMARY as it was (gpui can't give up ownership).
    fn sync_primary(&self, kind: PaneKind, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            let selected = match kind {
                PaneKind::Reader => Some(read::copied_text(&self.reader.page.text, ordered(self.read_selection.clone()), &self.read_math)),
                PaneKind::Editor => self.text.get(self.selection.clone()).map(str::to_owned),
            };
            if let Some(text) = selected.filter(|text| !text.is_empty()) {
                cx.write_to_primary(ClipboardItem::new_string(text));
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let _ = (kind, cx);
    }

    fn clamp(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text[..offset].grapheme_indices(true).next_back().map_or(0, |(at, _)| at)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text[offset..].grapheme_indices(true).nth(1).map_or(self.text.len(), |(at, _)| offset + at)
    }

    fn previous_word(&self, offset: usize) -> usize {
        let before = &self.text[..offset];
        let mut at = offset;
        for (index, word) in before.split_word_bound_indices().rev() {
            at = index;
            if word.chars().any(|c| c.is_alphanumeric()) {
                break;
            }
        }
        at
    }

    fn next_word(&self, offset: usize) -> usize {
        let after = &self.text[offset..];
        for (index, word) in after.split_word_bound_indices() {
            if word.chars().any(|c| c.is_alphanumeric()) {
                return offset + index + word.len();
            }
        }
        self.text.len()
    }

    fn line_start(&self, offset: usize) -> usize {
        self.text[..offset].rfind('\n').map_or(0, |at| at + 1)
    }

    fn line_end(&self, offset: usize) -> usize {
        self.text[offset..].find('\n').map_or(self.text.len(), |at| offset + at)
    }

    fn word_at(&self, offset: usize) -> Range<usize> {
        crate::select::word_range(&self.text, offset)
    }

    // ---- Editing ----------------------------------------------------------

    pub(crate) fn editable(&self) -> bool {
        self.visible_mode() != Mode::Read
    }

    /// Where byte `offset` shows in the editor, in window coordinates: a
    /// caret-wide box as tall as its line (the caret menus point at it).
    pub(crate) fn caret_bounds(&self, offset: usize) -> Bounds<Pixels> {
        let pane = &self.editor;
        let (x, y, h) = pane.layout.caret(&pane.page, offset);
        Bounds::new(point(pane.origin.x + px(x), pane.origin.y + px(y - pane.scroll)), size(px(2.0), px(h)))
    }

    /// Replace `range` with `new`, select `select` (absolute offsets after
    /// the edit), and record it for undo (`kind` merges typing).
    pub fn edit(&mut self, range: Range<usize>, new: &str, select: Option<Range<usize>>, kind: &'static str, cx: &mut Context<Self>) {
        let range = self.clamp(range.start)..self.clamp(range.end);
        let merge = matches!(self.last_edit, Some((at, last)) if last == kind && kind == "type" && at.elapsed() < Duration::from_millis(900));
        if !merge {
            self.undo.push(self.text.clone(), self.selection.clone());
        }
        self.redo.clear();
        self.last_edit = Some((Instant::now(), kind));
        self.text.replace_range(range.clone(), new);
        let caret = range.start + new.len();
        let select = select.unwrap_or(caret..caret);
        self.selection = self.clamp(select.start)..self.clamp(select.end);
        self.reversed = false;
        self.goal_x = None;
        self.revision += 1;
        self.active_deck = None;
        self.marked = None;
        self.editor.drawn.shift(&range, new.len());
        self.find_after_edit(range, new.len(), kind, cx);
        self.schedule_autosave(cx);
        cx.emit(NoteEvent::Edited);
        self.after_move(cx);
    }

    fn replace_selection(&mut self, new: &str, kind: &'static str, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        self.edit(range, new, None, kind, cx);
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some((text, selection)) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.text, text), self.selection.clone());
            self.selection = selection;
            self.reversed = false;
            self.revision += 1;
            self.last_edit = None;
            self.editor.drawn.clear();
            self.refresh_find();
            self.schedule_autosave(cx);
            cx.emit(NoteEvent::Edited);
            self.after_move(cx);
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some((text, selection)) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.text, text), self.selection.clone());
            self.selection = selection;
            self.reversed = false;
            self.revision += 1;
            self.last_edit = None;
            self.editor.drawn.clear();
            self.refresh_find();
            self.schedule_autosave(cx);
            cx.emit(NoteEvent::Edited);
            self.after_move(cx);
        }
    }

    /// Apply LaTeX repairs made against `snapshot` as one undo step; `None`
    /// when the note has changed since. Each repair whose text no longer
    /// matches is skipped. Returns how many were applied.
    pub fn apply_repairs(&mut self, snapshot: &str, repairs: &[&reze_document::repair::Repair], cx: &mut Context<Self>) -> Option<usize> {
        if self.text != snapshot {
            return None;
        }
        let mut ordered: Vec<&&reze_document::repair::Repair> = repairs.iter().collect();
        ordered.sort_by_key(|repair| std::cmp::Reverse(repair.from));
        let mut text = self.text.clone();
        let mut applied = 0;
        let mut floor = usize::MAX;
        for repair in ordered {
            // Overlapping repairs: the later one wins, the earlier is skipped.
            if repair.to > floor || text.get(repair.from..repair.to) != Some(repair.before.as_str()) {
                continue;
            }
            text.replace_range(repair.from..repair.to, &repair.after);
            floor = repair.from;
            applied += 1;
        }
        if applied > 0 {
            let caret = self.caret().min(text.len());
            let caret = (0..=caret).rev().find(|&at| text.is_char_boundary(at)).unwrap_or(0);
            let len = self.text.len();
            self.edit(0..len, &text, Some(caret..caret), "repair", cx);
        }
        Some(applied)
    }

    /// Unsaved words kept from the last session, over the file's own. They
    /// stay unsaved (and so are saved by autosave) and can't be undone away.
    /// An edited welcome note comes back from the session with its pictures.
    pub fn keep_welcome_pictures(&mut self, draft: &str) {
        if self.path.is_none() && self.container.is_none() {
            if let Some(container) = crate::welcome::container(draft) {
                self.container = Some(Arc::new(container));
                self.untitled_number = 0;
            }
        }
    }

    pub fn apply_draft(&mut self, draft: String, cx: &mut Context<Self>) {
        // Older versions put an Untitled note's pictures into its text.
        let draft = if self.path.is_none() { self.unembedded(draft) } else { draft };
        if draft == self.text {
            return;
        }
        self.text = draft;
        self.selection = 0..0;
        self.revision += 1;
        self.undo.clear();
        self.redo.clear();
        self.schedule_autosave(cx);
        cx.emit(NoteEvent::Edited);
        cx.notify();
    }

    /// GTK's insert_files: pictures inside the note's folder are linked in
    /// place, others copied into its `assets/` folder (or into a portable
    /// note); other files are linked. Each goes in as its own paragraph.
    pub fn insert_files(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let folder = self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let mut links = Vec::new();
        for file in files.into_iter().take(24) {
            let name = file.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
            let extension = file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            let relative = folder.as_deref().and_then(|folder| file.strip_prefix(folder).ok()).map(Path::to_path_buf);
            if reze_portable::asset_mime(&extension).is_some() {
                if let Some(markdown) = self.picture_markdown(&file, cx) {
                    links.push(markdown);
                }
            } else {
                let target = relative.unwrap_or_else(|| file.clone());
                links.push(format!("[{name}]({})", link_target(&target.to_string_lossy())));
            }
        }
        if !links.is_empty() {
            self.insert_block(&links.join("\n\n"), cx);
        }
    }

    /// Files dropped on the note, as GTK's `DropTarget` (`editing.rs`):
    /// refused in Read; else the caret first moves to the drop point
    /// (`links::drop_position`: below the last block, the note's end) and
    /// the files go in there. Only the editor pane takes drops, as only
    /// GTK's editor view has the drop target.
    fn drop_files(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        // Pictures and attachments go into the note; anything else is
        // opened in tabs.
        let (files, opened): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|file| {
            !file.is_dir() && file.extension().and_then(|e| e.to_str()).and_then(|e| reze_portable::asset_mime(&e.to_ascii_lowercase())).is_some()
        });
        if !opened.is_empty() {
            cx.emit(NoteEvent::Drop(opened));
        }
        if files.is_empty() {
            return;
        }
        if !self.editable() {
            cx.emit(NoteEvent::Drop(files));
            return;
        }
        // gpui sets the mouse position to the drop point before it hands
        // the drop to listeners (FileDropEvent::Submit).
        let position = window.mouse_position();
        let pane = self.pane(PaneKind::Editor);
        if !pane.viewport.contains(&position) {
            cx.emit(NoteEvent::Drop(files));
            return;
        }
        let at = self.page_point(PaneKind::Editor, position);
        let bottom = pane.layout.items.last().map(|placed| placed.y + placed.height);
        let hit = pane.layout.offset_at(&pane.page, at);
        let offset = crate::select::drop_offset(at.y, bottom, hit, self.text.len());
        self.move_to(offset, cx);
        self.goal_x = None;
        self.insert_files(files, cx);
    }

    /// The Markdown for a picture file: linked in place when it sits beside
    /// a Markdown note, else copied into the note (GTK's insert_files).
    fn picture_markdown(&mut self, file: &Path, cx: &mut Context<Self>) -> Option<String> {
        let folder = self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let name = file.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let extension = file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        reze_portable::asset_mime(&extension)?;
        let relative = folder.as_deref().and_then(|folder| file.strip_prefix(folder).ok()).map(Path::to_path_buf);
        let markdown_note = !matches!(self.container.as_deref(), Some(Container::Portable { .. }));
        let target = match relative.filter(|_| markdown_note && self.path.is_some()) {
            Some(relative) => link_target(&relative.to_string_lossy()),
            None => match self.store_picture(file, &extension, &name) {
                Ok(target) => target,
                Err(error) => {
                    cx.emit(NoteEvent::Notify(crate::i18n::trf("Could not save the image. {error}", &[("error", &error.to_string())]), None));
                    return None;
                }
            },
        };
        Some(format!("![{name}]({target})"))
    }

    /// The viewer's Remove: take the picture (its whole line when it stood
    /// alone) out of the note, as one undoable edit.
    pub fn remove_image(&mut self, target: &str, occurrence: usize, cx: &mut Context<Self>) {
        let Some(link) = reze_document::editing::image_links(&self.text, target).into_iter().nth(occurrence) else {
            cx.emit(NoteEvent::Notify(crate::i18n::tr("Couldn't locate this image in the source. Use Source mode to edit its reference.").to_owned(), None));
            return;
        };
        let taken = reze_document::editing::image_removal(&self.text, link);
        self.edit(taken, "", None, "image", cx);
        cx.emit(NoteEvent::Notify(crate::i18n::tr("Removed the image. Undo brings it back.").to_owned(), None));
    }

    /// The viewer's Replace: point the picture at `file` instead, keeping
    /// its description.
    pub fn replace_image(&mut self, target: &str, occurrence: usize, file: &Path, cx: &mut Context<Self>) {
        let Some(link) = reze_document::editing::image_links(&self.text, target).into_iter().nth(occurrence) else {
            cx.emit(NoteEvent::Notify(crate::i18n::tr("The note changed; the image was not replaced.").to_owned(), None));
            return;
        };
        let expected = self.text[link.clone()].to_owned();
        let Some(markdown) = self.picture_markdown(file, cx) else { return };
        let markdown = reze_document::editing::replaced_image(&expected, markdown);
        self.edit(link, &markdown, None, "image", cx);
    }

    /// The folder the note's links start from: its own, or the drafts' while
    /// it is Untitled.
    pub fn links_from(&self) -> Option<PathBuf> {
        links_from(self.path.as_deref())
    }

    /// `text`, its large embedded pictures kept with the note as files: a
    /// picture inside the text is one line of megabytes.
    fn unembedded(&mut self, text: String) -> String {
        crate::draft_assets::unembed(&text, |bytes, extension| self.store_bytes(bytes, extension, "pasted").ok()).unwrap_or(text)
    }

    /// A picture copied into the note: held in a portable note, else in
    /// `assets/` beside it. Returns the link target.
    fn store_picture(&mut self, file: &Path, extension: &str, stem: &str) -> anyhow::Result<String> {
        let bytes = std::fs::read(file)?;
        self.store_bytes(&bytes, extension, stem)
    }

    /// GTK's `store`: picture bytes kept with the note under
    /// `stem-YYYYMMDD-HHMMSS.ext`. Returns the link target.
    fn store_bytes(&mut self, bytes: &[u8], extension: &str, stem: &str) -> anyhow::Result<String> {
        if bytes.len() > reze_portable::MAX_IMAGE {
            anyhow::bail!(crate::i18n::tr("Images up to 25 MB can be added to a note."));
        }
        // A kept SVG is made inert first, as exports make theirs.
        let bytes: std::borrow::Cow<[u8]> = if extension == "svg" {
            reze_portable::inert_svg_bytes(bytes).ok_or_else(|| anyhow::anyhow!(crate::i18n::tr("It is not a self-contained SVG image.")))?.into()
        } else {
            bytes.into()
        };
        let extension = if extension == "jpeg" { "jpg" } else { extension };
        let stamp = crate::paste::asset_stamp();
        let unique = |taken: &dyn Fn(&str) -> bool| {
            let mut name = reze_document::editing::asset_file_name(stem, &stamp, extension);
            let mut count = 2;
            while taken(&name) {
                name = reze_document::editing::asset_file_name(&format!("{stem}-{count}"), &stamp, extension);
                count += 1;
            }
            name
        };
        if let Some(Container::Portable { note: reze_portable::Note::Portable { document, .. } }) = self.container.as_mut().map(Arc::make_mut) {
            let name = unique(&|name: &str| document.assets.contains_key(&format!("assets/{name}")));
            let key = format!("assets/{name}");
            document.assets.insert(key.clone(), reze_portable::asset_data(&key, &bytes)?);
            // The note changed even before its words do.
            self.saved_text.clear();
            if let Some(writing) = &mut self.writing {
                writing.without_new_pictures = true;
            }
            return Ok(key);
        }
        // Checked as an export would: a picture the note can't show is refused.
        reze_portable::asset_data(&format!("assets/draft.{extension}"), &bytes)?;
        // An Untitled note's are kept with the drafts until its first save.
        let parent = self.links_from().ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
        let folder = parent.join("assets");
        let name = unique(&|name: &str| folder.join(name).exists());
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(&name), bytes)?;
        Ok(format!("assets/{name}"))
    }

    /// Insert `markdown` at the caret as a paragraph of its own (in Read,
    /// at the end of the note).
    pub fn insert_block(&mut self, markdown: &str, cx: &mut Context<Self>) {
        let at = if self.visible_mode() == Mode::Read { self.text.len() } else { self.selection.start };
        let end = if self.visible_mode() == Mode::Read { at } else { self.selection.end };
        let before = &self.text[..at];
        let after = &self.text[end..];
        let mut text = String::new();
        if at > 0 && !before.ends_with("\n\n") {
            text.push_str(if before.ends_with('\n') { "\n" } else { "\n\n" });
        }
        text.push_str(markdown);
        if !after.starts_with("\n\n") {
            text.push_str(if after.starts_with('\n') || after.is_empty() { "\n" } else { "\n\n" });
        }
        let caret = at + text.len();
        self.edit(at..end, &text, Some(caret..caret), "insert", cx);
    }

    /// Replace the whole text (a reload from disk), as one undo step.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        let len = self.text.len();
        self.edit(0..len, &text, Some(0..0), "reload", cx);
    }

    // ---- Saving -----------------------------------------------------------

    /// GTK's autosave: a note with a file is written 900 ms after its last edit.
    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave = None;
        if self.path.is_none() || self.conflict.is_some() || !crate::settings::autosave() {
            return;
        }
        self.autosave = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let _ = this.update(cx, |view, cx| {
                if view.dirty() && crate::settings::autosave() {
                    view.save_behind(cx);
                }
            });
        }));
    }

    /// Autosave: write on the writer thread. One write at a time: edits made
    /// meanwhile are saved after it settles.
    fn save_behind(&mut self, cx: &mut Context<Self>) {
        if self.writing.is_some() {
            return;
        }
        let job = match self.write_job() {
            Ok(job) => job,
            Err(error) => {
                eprintln!("reze: autosave failed: {error:#}");
                return;
            }
        };
        let text = self.text.clone();
        let (result, woken) = crate::writer::submit(job);
        let task = cx.spawn(async move |this, cx| {
            let _ = woken.await;
            let _ = this.update(cx, |view, cx| view.settle(cx));
        });
        self.writing = Some(Writing { result, text, without_new_pictures: false, _task: task });
    }

    /// Take the result of an autosave on its way, waiting for it if need
    /// be: call before trusting `dirty`, or touching the file or container.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else { return };
        let result = writing.result.recv().unwrap_or_else(|_| Err(anyhow::anyhow!("the writer stopped")));
        let saved = self.written(result, cx);
        if writing.without_new_pictures {
            self.saved_text.clear();
        }
        if let Err(error) = &saved {
            eprintln!("reze: autosave failed: {error:#}");
            // Perhaps another program's change, unheard while writing.
            self.check_disk(cx);
        }
        // Typed (or undone) since: that is not on disk yet.
        if self.dirty() && (saved.is_ok() || self.text != writing.text) {
            self.schedule_autosave(cx);
        }
    }

    /// The write of the words as they are now, to run on the writer thread.
    fn write_job(&self) -> anyhow::Result<impl FnOnce() -> anyhow::Result<Written> + Send + 'static> {
        let Some(path) = self.path.clone() else { anyhow::bail!("no file yet") };
        // Never write over a version another program saved meanwhile.
        if self.conflict.is_some() {
            anyhow::bail!("{} changed on disk", path.display());
        }
        let container = self.container.clone().unwrap_or_else(|| Arc::new(Container::Markdown { bom: false }));
        let (text, saved, known) = (self.text.clone(), self.saved_text.clone(), self.disk);
        Ok(move || write_note(&path, known, &saved, &container, text))
    }

    fn written(&mut self, result: anyhow::Result<Written>, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let Written { path, text, disk } = result?;
        self.saved_text = text;
        self.disk = disk;
        self.watch_disk(cx);
        crate::recent::remember(&path);
        cx.emit(NoteEvent::Saved);
        cx.notify();
        Ok(())
    }

    /// Save now, and only return once the words are on disk (Ctrl+S, closing).
    pub fn save(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.settle(cx);
        let job = self.write_job()?;
        // Behind the other notes' autosaves: the same file may be open twice.
        let result = crate::writer::submit(job).0.recv().unwrap_or_else(|_| Err(anyhow::anyhow!("the writer stopped")));
        self.written(result, cx)
    }

    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.settle(cx);
        crate::writer::drain();
        let from = self.links_from();
        let (mut container, mut text) = crate::note::save_as(&path, from.as_deref(), self.container.as_deref(), &self.text)?;
        if let (None, Container::Markdown { .. }, Some(base), Some(folder)) = (&self.path, &container, &from, path.parent()) {
            text = crate::draft_assets::settle(base, folder, &text)?;
        }
        // Write it (as the AppKit app's save_as then save): until now Save As
        // only marked the note saved, and nothing reached the new file.
        crate::note::save_atomic(&path, &mut container, &text)?;
        self.container = Some(Arc::new(container));
        if text != self.text {
            // Portable Save As rewrites data: URLs into short asset names.
            // Source selections and pending search hits use byte offsets.
            self.selection = after_pack(&self.text, &text, self.selection.clone());
            self.marked = None;
            self.goal_x = None;
            self.last_edit = None;
            self.text = text;
            self.revision += 1;
            self.refresh_find();
        }
        self.saved_text = self.text.clone();
        self.path = Some(path.clone());
        self.conflict = None;
        self.autosave = None;
        self.disk = crate::note::Disk::read(&path);
        self.watch_disk(cx);
        crate::recent::remember(&path);
        cx.emit(NoteEvent::Saved);
        cx.notify();
        Ok(())
    }

    // ---- Find ---------------------------------------------------------------

    pub fn set_find(&mut self, term: String, options: crate::find::Options, cx: &mut Context<Self>) {
        let state = self.find.get_or_insert_with(FindState::default);
        state.term = term;
        state.options = options;
        self.refresh_find();
        if let Some(found) = self.find.as_ref().and_then(|f| f.current.map(|i| f.ranges[i].clone())) {
            self.select_range(found, cx);
        }
        if self.visible_mode() == Mode::Read {
            self.reveal_read_match();
        }
        cx.notify();
    }

    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find = None;
        self.finding = None;
        cx.notify();
    }

    /// The matches after `removed` became `added` bytes. A long note is
    /// searched off the UI thread; Replace needs the matches at once.
    fn find_after_edit(&mut self, removed: Range<usize>, added: usize, kind: &str, cx: &mut Context<Self>) {
        let behind = self.text.len() >= FIND_BEHIND && kind != "replace";
        let Some(state) = self.find.as_mut().filter(|state| behind && !state.term.is_empty()) else {
            self.refresh_find();
            return;
        };
        shift_ranges(&mut state.ranges, &removed, added);
        state.current = current_match(&state.ranges, self.selection.start);
        state.read_for = None;
        state.replaced = None;
        let (text, term, options) = (self.text.clone(), state.term.clone(), state.options);
        let revision = self.revision;
        self.finding = Some(cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { matches_in(&text, &term, options) }).await;
            let _ = this.update(cx, |view, cx| {
                if view.revision == revision {
                    view.finding = None;
                    view.found(found);
                    cx.notify();
                }
            });
        }));
    }

    fn refresh_find(&mut self) {
        self.finding = None;
        let Some(state) = self.find.as_mut() else { return };
        state.read_for = None;
        state.replaced = None;
        let found = if state.term.is_empty() { Matches::default() } else { matches_in(&self.text, &state.term, state.options) };
        self.found(found);
    }

    /// Show what a search of the words as they are now found.
    fn found(&mut self, found: Matches) {
        let caret = self.selection.start;
        let Some(state) = self.find.as_mut() else { return };
        state.current = current_match(&found.ranges, caret);
        state.ranges = found.ranges;
        state.loose = found.loose;
        state.invalid = found.invalid;
        state.read_for = None;
        state.places.borrow_mut().clear();
        state.finder = crate::read_find::finder(&state.term, state.options, found.loose);
        state.turning = None;
        state.read.turns.clear();
        self.refresh_read_find();
    }

    /// A search still on its way runs now: stepping and replacing need it.
    fn finish_find(&mut self) {
        if self.finding.is_some() {
            self.refresh_find();
        }
    }

    /// Read's matches, in the page Read shows, when the search or that
    /// page changed (pictures landing, sections folding). The shown match
    /// stays when it is still in sight; else the first one from the top of
    /// the view (GTK's `select_match` starts in the scrolled view). Whether
    /// anything changed.
    fn refresh_read_find(&mut self) -> bool {
        if self.visible_mode() != Mode::Read {
            return false;
        }
        let Some(state) = self.find.as_mut() else { return false };
        let pane = &self.reader;
        if pane.built.is_none() || state.read_for == pane.built {
            return false;
        }
        // A new search, not the same one in a page that changed.
        let fresh = state.read_for.is_none();
        state.read_for = pane.built.clone();
        let (ranges, loose) = crate::read_find::search(&pane.page, &state.term, state.options, &mut state.words);
        // Nothing shown: a hidden step may still hold it.
        let finder = crate::read_find::finder(&state.term, state.options, loose);
        let (ranges, turns) = match &finder {
            Some(finder) => crate::read_find::with_hidden(&pane.page, &**finder, ranges),
            None => (ranges, Vec::new()),
        };
        state.finder = finder;
        state.places.borrow_mut().clear();
        let height = f32::from(pane.viewport.size.height);
        let span = crate::read_find::shown_span(&pane.page, &pane.layout, pane.scroll - TOP_PAD, pane.scroll - TOP_PAD + height);
        let from = match (state.read.current_range(), span) {
            (Some(old), Some(span)) if span.contains(&old.start) => old.start,
            (_, Some(span)) => span.start,
            _ => 0,
        };
        // The same matches (a picture or formula landed): the shown one
        // stays, even while the view is still on its way to it.
        let mut current = if ranges == state.read.ranges { state.read.current } else { crate::read_find::first_from(&ranges, from) };
        let mut landed = false;
        if let Some(turn) = state.turning {
            if let Some(found) = crate::read_find::landed(&pane.page, &ranges, turn) {
                current = found;
                state.turning = None;
                landed = true;
            }
        }
        let changed = ranges != state.read.ranges || current != state.read.current || loose != state.read.loose;
        state.read = crate::read_find::ReadFind { ranges, current, loose, turns };
        if landed {
            self.reveal_read_match();
        } else if fresh {
            // The first match of a new search may be in a hidden step.
            self.want_turn = true;
        }
        changed
    }

    /// Scroll Read to its shown match, unless it is in sight.
    fn reveal_read_match(&mut self) {
        let Some(range) = self.find.as_ref().and_then(|state| state.read.current_range()) else { return };
        let pane = &mut self.reader;
        if pane.unshaped_at(range.start) {
            self.reveal_later = Some(near::Reveal::Match);
        }
        let Some((top, bottom)) = crate::read_find::match_extent(&pane.page, &pane.layout, range) else { return };
        let view = f32::from(pane.viewport.size.height) - 2.0 * TOP_PAD;
        if view <= 0.0 {
            return;
        }
        let scroll = pane.scroll_target.unwrap_or(pane.scroll);
        let cover = (self.find_cover - TOP_PAD).max(0.0);
        if let Some(target) = crate::read_find::reveal_scroll(scroll + cover, view - cover, top, bottom) {
            pane.scroll_target = Some((target - cover).max(0.0));
        }
    }

    /// Turn a deck to the shown match, when it is in a step not shown.
    fn turn_to_match(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.find.as_mut() else { return };
        let Some(current) = state.read.current else { return };
        let Some(turn) = state.read.turns.iter().find(|(index, _)| *index == current).map(|(_, turn)| *turn) else { return };
        state.turning = Some(turn);
        if turn.deck >= crate::read::CODE_TOGGLE {
            // A closed code block: the search opens it.
            flip(&mut self.toggled, turn.deck);
            cx.notify();
            return;
        }
        self.turn(turn.deck, turn.step, cx);
    }

    pub fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.finish_find();
        if let Some(state) = self.find.as_mut() {
            state.replaced = None;
        }
        // Read steps through what it shows, and scrolls to it.
        if self.visible_mode() == Mode::Read {
            self.refresh_read_find();
            let Some(state) = self.find.as_mut() else { return };
            let Some(next) = crate::read_find::step(state.read.ranges.len(), state.read.current, forward) else { return };
            state.read.current = Some(next);
            self.turn_to_match(cx);
            self.reveal_read_match();
            cx.notify();
            return;
        }
        let Some(state) = self.find.as_mut() else { return };
        if state.ranges.is_empty() {
            return;
        }
        let count = state.ranges.len();
        let next = match state.current {
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
            None => 0,
        };
        state.current = Some(next);
        let range = state.ranges[next].clone();
        self.select_range(range, cx);
    }

    pub fn replace(&mut self, with: &str, all: bool, cx: &mut Context<Self>) {
        // Read and Live show rendered text: replacing there would change the
        // Markdown out of sight (GTK's `find::is_source`).
        if !self.shows_markdown() {
            return;
        }
        self.finish_find();
        let Some(state) = self.find.clone() else { return };
        // Close matches are never replaced (the shared `plan_replace`).
        if state.loose {
            return;
        }
        let Ok(regex) = crate::find::find_regex(&state.term, state.options) else { return };
        if all {
            let count = regex.find_iter(&self.text).count();
            let replaced = if state.options.regex { regex.replace_all(&self.text, with).into_owned() } else { regex.replace_all(&self.text, regex::NoExpand(with)).into_owned() };
            if replaced != self.text {
                let len = self.text.len();
                self.edit(0..len, &replaced, Some(0..0), "replace", cx);
            }
            if let Some(state) = self.find.as_mut() {
                state.replaced = Some(count);
            }
            cx.notify();
        } else if let Some(range) = state.current.and_then(|i| state.ranges.get(i).cloned()) {
            let new = replacement_for(&regex, &self.text, &range, with, state.options.regex);
            let end = range.start + new.len();
            // `edit` re-runs the search and makes the first match after the
            // caret current: that is the next match, so select it rather
            // than stepping again (which skipped one on every Replace).
            self.edit(range, &new, Some(end..end), "replace", cx);
            self.select_current_match(cx);
        }
    }

    /// Whether the note's Markdown is on screen (Source, or Split's editor):
    /// Replace edits the Markdown, so it works only there, as GTK's.
    pub fn shows_markdown(&self) -> bool {
        matches!(self.visible_mode(), Mode::Source | Mode::Split)
    }

    fn select_current_match(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.find.as_ref().and_then(|state| state.current.and_then(|i| state.ranges.get(i).cloned())) else { return };
        self.select_range(range, cx);
    }

    pub fn find_status(&self) -> String {
        match &self.find {
            Some(state) if state.invalid => crate::i18n::tr("Invalid pattern").into(),
            Some(state) if state.replaced.is_some() => replaced_status(state.replaced.unwrap_or(0)),
            // Read counts what it shows.
            Some(state) if !state.term.is_empty() && self.visible_mode() == Mode::Read => find_count(state.read.ranges.len(), state.read.current, state.read.loose),
            Some(state) if !state.term.is_empty() => find_count(state.ranges.len(), state.current, state.loose),
            _ => String::new(),
        }
    }

    /// Whether the matches shown are only close ones (the bar says so in
    /// a cooler colour, as GTK's `.find-status.loose`).
    pub fn find_loose(&self) -> bool {
        match &self.find {
            Some(state) if self.visible_mode() == Mode::Read => state.read.loose && !state.read.ranges.is_empty(),
            Some(state) => state.loose && !state.ranges.is_empty(),
            None => false,
        }
    }

    // ---- Panes ------------------------------------------------------------

    /// The lines Live shows the markers of (the caret's) and what else it
    /// opens. While the button is held nothing changes, so the words do
    /// not move under a click or a drag (GTK's `held`).
    fn live_reveal(&mut self) -> (Range<usize>, crate::live::Reveal) {
        if self.selecting == Some(PaneKind::Editor) {
            if let Some(built) = self.editor.built.as_ref().filter(|built| built.revision == self.revision) {
                if let (Some(active), Some(reveal)) = (&built.active, &built.reveal) {
                    return (active.clone(), reveal.clone());
                }
            }
        }
        if !self.has_caret() {
            // Nowhere: no line shows its Markdown.
            let nowhere = usize::MAX..usize::MAX;
            return (nowhere.clone(), crate::live::Reveal { point: usize::MAX, line: nowhere, selection: None, found: None });
        }
        let caret = self.caret();
        let selected = !self.selection.is_empty();
        if !selected {
            self.reveal_held = caret;
        }
        let held = self.clamp(self.reveal_held);
        // A selection taken to a line's end (triple click) is still on it.
        let shown = if selected && !self.reversed && self.text[..caret].ends_with('\n') { caret - 1 } else { caret };
        let line = |at: usize| self.line_start(at)..self.line_end(at);
        let found = self.find.as_ref()
            .and_then(|find| find.current.and_then(|index| find.ranges.get(index)))
            .filter(|range| selected && **range == self.selection)
            .cloned();
        let reveal = crate::live::Reveal { point: held, line: line(held), selection: selected.then(|| self.selection.clone()), found };
        (line(shown), reveal)
    }

    pub fn shown_zoom(&self) -> f32 {
        self.preview_zoom.unwrap_or(self.zoom)
    }

    pub fn slider_zoom(&mut self, zoom: f32, commit: bool, cx: &mut Context<Self>) {
        self.zoom_glide = None;
        self.wheel_settle = None;
        self.pinch_start = None;
        if commit {
            self.preview_zoom = None;
            self.commit_zoom(zoom, cx);
        } else {
            self.preview_zoom = (zoom != self.zoom).then_some(zoom);
        }
        cx.notify();
    }

    /// The zoom a step goes on from: where a glide is heading.
    pub fn zoom_target(&self) -> f32 {
        self.zoom_glide.map_or_else(|| self.shown_zoom(), |(goal, _)| goal)
    }

    /// A key, button or wheel-notch zoom: glide there around the focal
    /// point (GTK's `zoom_to`), or go at once with motion off.
    pub fn glide_zoom(&mut self, goal: f32, cx: &mut Context<Self>) {
        // A slide already fills the screen.
        if self.presenter_owner.is_some() { return; }
        if !crate::theme::expressive() || !crate::zoom::glides(self.shown_zoom(), goal) {
            self.slider_zoom(goal, true, cx);
            return;
        }
        self.wheel_settle = None;
        self.pinch_start = None;
        let now = std::time::Instant::now();
        let last = self.zoom_glide.map_or_else(|| now - Duration::from_millis(16), |(_, last)| last);
        self.zoom_glide = Some((goal, last));
        cx.notify();
    }

    /// The frame's share of a zoom glide; the last frame settles on the goal.
    fn advance_zoom_glide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((goal, last)) = self.zoom_glide else { return };
        let now = std::time::Instant::now();
        let next = crate::zoom::glide(self.shown_zoom(), goal, now.saturating_duration_since(last).as_secs_f32() * 1000.0);
        if next == goal {
            self.zoom_glide = None;
            self.preview_zoom = None;
            self.commit_zoom(goal, cx);
        } else {
            self.zoom_glide = Some((goal, now));
            self.preview_zoom = Some(next);
        }
        window.request_animation_frame();
    }

    /// Settle on `zoom` and share it: every tab of this window shows it, and
    /// it is saved 700 ms after the last change (GTK's `zoom::shared`). A
    /// presented slide keeps its own.
    fn commit_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom = zoom;
        if self.presenter_owner.is_some() {
            return;
        }
        let Some(window) = self.zoom_window else { return };
        let Some((count, change)) = crate::zoom::share(window, zoom) else { return };
        self.zoom_generation = count;
        // Only this window shows the zoom: the note, and through `observe`
        // its bars. Nothing else is redrawn.
        cx.notify();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(700)).await;
            cx.update(|_| crate::zoom::save_if_still(change));
            // The trim redraws the window once: well clear of the zoom.
            cx.background_executor().timer(Duration::from_millis(2300)).await;
            cx.update(|cx| {
                // The sizes the zoom passed through: glyphs on the GPU,
                // pictures and layouts in the heap.
                if crate::zoom::last_change().1 == change {
                    if let Some(handle) = cx.windows().into_iter().find(|handle| handle.window_id() == window) {
                        let _ = handle.update(cx, |_, window, _| window.trim_glyphs());
                    }
                    crate::memory::trim_soon();
                }
            });
        })
        .detach();
    }

    /// Take the zoom another tab of `window` settled on since this one
    /// looked, or the window's own on arriving in it.
    pub fn follow_zoom(&mut self, window: gpui::WindowId) {
        if self.presenter_owner.is_some() || self.preview_zoom.is_some() {
            return;
        }
        let (zoom, count) = crate::zoom::shared(window);
        if self.zoom_window != Some(window) || count != self.zoom_generation {
            self.zoom_window = Some(window);
            self.zoom_generation = count;
            self.zoom = zoom;
        }
    }

    fn text_size(&self) -> f32 {
        let height = self.display.map_or(900.0, |(_, _, height)| height);
        crate::style::body_size(height) * self.zoom
    }

    /// Build and lay out `kind`'s page for the column `width` wide.
    fn prepare(&mut self, kind: PaneKind, width: f32, window: &mut Window, app: &App) -> Option<u64> {
        let size = self.text_size();
        let scale = window.scale_factor();
        let flavor = match (kind, self.mode) {
            (PaneKind::Reader, _) => None,
            (_, Mode::Source | Mode::Split) => Some(Flavor::Source),
            _ => Some(Flavor::Live),
        };
        let toggles = if flavor != Some(Flavor::Source) {
            use std::hash::{Hash, Hasher};
            let mut sorted: Vec<usize> = self.toggled.iter().copied().collect();
            sorted.sort_unstable();
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sorted.hash(&mut hasher);
            hasher.finish()
        } else {
            0
        };
        let turned = if flavor != Some(Flavor::Source) {
            use std::hash::{Hash, Hasher};
            let mut steps: Vec<(usize, usize)> = self.steps.iter().map(|(deck, step)| (*deck, *step)).collect();
            steps.sort_unstable();
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            steps.hash(&mut hasher);
            hasher.finish()
        } else {
            0
        };
        let pictures = crate::render_cache::landed();
        let (active, reveal) = if flavor == Some(Flavor::Live) {
            let (active, reveal) = self.live_reveal();
            (Some(active), Some(reveal))
        } else {
            (None, None)
        };
        let folded = if flavor == Some(Flavor::Source) {
            let caret = self.caret();
            let old = self.editor.built.as_ref().map(|built| (built.revision, self.editor.page.text.as_str()));
            let folds = match &mut self.source_folds {
                Some(folds) => {
                    folds.update(old, &self.text, self.revision);
                    folds
                }
                none => none.insert(crate::source_chrome::Folds::new(&self.text, caret, self.revision)),
            };
            folds.reveal(&self.text, caret);
            folds.hidden().to_vec()
        } else {
            if kind == PaneKind::Editor {
                self.source_folds = None;
            }
            Vec::new()
        };
        // Source with "Wrap lines" off keeps every line whole (GTK's).
        let wrap = flavor != Some(Flavor::Source) || crate::settings::flag("sourceWrap", true);
        let layout_width = if wrap { width } else { crate::richtext::UNWRAPPED };
        let mut key = BuildKey {
            revision: self.revision,
            toggles,
            steps: turned,
            active,
            reveal,
            folded,
            flavor,
            palette: self.palette_key,
            settings: self.settings_generation,
            size: (size * 100.0) as u32,
            scale: scale.to_bits(),
            // Read takes in every drawing landed by building all its blocks:
            // while scrolling it waits until one is wanted (`holds_drawings`).
            pictures: self.pane(kind).built.as_ref().and_then(|old| old.pictures).map(|seen| {
                let held = kind == PaneKind::Reader && self.presenter_owner.is_none() && self.reader.holds_drawings(f32::from(window.viewport_size().height));
                if held { seen } else { pictures }
            }),
            web: crate::youtube::landed(),
            media: crate::media::generation(),
            cells: self.cells_generation,
            embeds: crate::embeds::stamp(self.pane(kind).embed_files.iter()),
            // In 16 px steps, so a window drag does not rebuild every frame.
            // Counted at 100 %, so a zoom keeps each equation's breaks.
            breaks: if read::breaks_equations() { (width / self.zoom.max(0.01) / 16.0).floor().max(0.0) as u32 * 16 } else { 0 },
        };
        let mut watch = None;
        let owner = self.presenter_owner.as_ref().and_then(|owner| owner.upgrade());
        let (path, container) = match &owner {
            Some(owner) => {
                let note = owner.read(app);
                (&note.path, note.container.as_deref())
            }
            None => (&self.path, self.container.as_deref()),
        };
        let caret_at = self.caret();
        let pane = match kind {
            PaneKind::Editor => &mut self.editor,
            PaneKind::Reader => &mut self.reader,
        };
        // Wide blocks keep their sideways offsets across a new layout,
        // magnified with the page on zoom.
        let shift_ratio = pane.built.as_ref().filter(|old| old.size > 0 && key.size > 0).map_or(1.0, |old| key.size as f32 / old.size as f32);
        let reflow = pane.built.as_ref().is_some_and(|old| {
            old.revision == key.revision && old.flavor == key.flavor
                && old.active == key.active && old.reveal == key.reveal && (old.size != key.size || (pane.column - width).abs() >= 0.25)
        });
        // Anything but an edit, a zoom or a resize (pictures, previews,
        // Python output or formulas landing; a toggle; Live's shown source
        // following the caret) keeps the reading place: GTK's jump_keeping.
        let reach = f32::from(pane.viewport.size.height) - 2.0 * TOP_PAD;
        // A pane that grew or shrank under pictures it limits keeps it too.
        let tallest = pane.picture_room;
        // Its decks are planned for the whole pane.
        let deck_room = pane.deck_room;
        let limit_key = |page: &Page| {
            let decks = deck_room.filter(|_| page.items.iter().any(|item| matches!(item.kind, crate::page::ItemKind::StepNav(_))));
            let pane = decks.map_or(0, |room| (room.pane.0 as u32).rotate_left(16) ^ room.pane.1 as u32);
            pane ^ if tallest > 0.0 && page.has_taller_than(tallest) { tallest.to_bits() } else { 0 }
        };
        let resized = pane.laid_out.is_some_and(|laid| laid.3 != limit_key(&pane.page));
        let ended = pane.at_end();
        let hold = if !reflow && pane.built.as_ref().is_some_and(|old| (resized || old != &key) && old.revision == key.revision && old.flavor == key.flavor) {
            crate::scroll_anchor::Hold::capture(&pane.page, &pane.layout, pane.scroll, pane.scroll_target, reach)
        } else {
            None
        };
        let mut rebuilt = false;
        if pane.built.as_ref() != Some(&key) {
            let mut cx = BuildContext::new(&self.palette, size, scale, links_from(path.as_deref()));
            if let Some(Container::Portable { note: reze_portable::Note::Portable { document, .. } }) = container {
                cx.assets = Some(&document.assets);
            }
            cx.note = path.clone();
            cx.workspace = self.workspace_root.clone();
            cx.zoom = self.zoom;
            cx.presenting = self.presenter_owner.is_some();
            // Figures and web cards fill the column as it is now; equations
            // break at the key's 16 px step.
            cx.column = if key.breaks > 0 { key.breaks as f32 * self.zoom } else { width.floor().max(0.0) };
            cx.reveal = key.reveal.clone();
            cx.folded = key.folded.clone();
            cx.defer = wrap && self.presenter_owner.is_none();
            cx.landed = pictures;
            cx.toggled = self.toggled.clone();
            cx.fold_code = true;
            cx.cells = self.cells.clone();
            cx.steps = self.steps.clone();
            cx.charts = flavor.is_none().then(|| self.charts.clone());
            let started = Instant::now();
            // Live keeps parts, which read nothing again: an embedded note
            // that changed builds them all, listing its files afresh.
            if pane.built.as_ref().is_none_or(|old| old.embeds != key.embeds) {
                if pane.built.is_some() {
                    pane.embed_changes += 1;
                }
                pane.embed_files.clear();
            }
            // Everything the build reads besides the text and the caret: a
            // change keeps nothing. A cleared key (`invalidate_reading`)
            // means something else changed: start afresh too.
            let settings = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                // Not the drawings landed: that would reshape the whole note
                // for each one. Read matches its items (images by identity),
                // Live rebuilds the parts that were waiting.
                (key.toggles, key.palette, key.settings, key.size, key.scale, key.web, key.media, key.cells, key.breaks, pane.embed_changes).hash(&mut hasher);
                // Read matches its blocks one by one, so a turned deck keeps
                // the rest of the note; Live's parts are cached whole.
                flavor.map(|_| key.steps).hash(&mut hasher);
                (cx.leading.to_bits(), cx.zoom.to_bits(), &cx.family, &cx.folder, cx.assets.map(|assets| assets as *const _ as usize)).hash(&mut hasher);
                hasher.finish()
            };
            let fresh = pane.built.is_none();
            let old = std::mem::take(&mut pane.page);
            let (page, reuse) = match flavor {
                Some(flavor) => {
                    if fresh {
                        pane.live_cache.clear();
                    }
                    let (mut page, reuse, stats) = pane.live_cache.build(&self.text, flavor, key.active.clone().unwrap_or(0..0), settings, old, &mut cx);
                    if flavor == Flavor::Live {
                        pane.drawn.hold(&mut page);
                    }
                    if debug_edit() {
                        eprintln!("reze: {flavor:?} build {:?}: {} of {} parts built, {} of {} items keep their layout", started.elapsed(), stats.built, stats.parts, stats.kept, stats.items);
                    }
                    (page, reuse)
                }
                None => {
                    let page = read::build_blocks(&self.text, pane.parsed.blocks(self.revision, &self.text), &mut cx);
                    let same = !fresh && pane.read_settings == Some(settings);
                    let reuse = if same { crate::incremental::match_items(&old, &page) } else { Vec::new() };
                    if debug_edit() {
                        eprintln!("reze: Read build {:?}: {} of {} items keep their layout", started.elapsed(), reuse.iter().filter(|hint| hint.is_some()).count(), page.items.len());
                    }
                    pane.read_settings = Some(settings);
                    (page, reuse)
                }
            };
            pane.page = page;
            pane.reuse = Some(reuse);
            if flavor == Some(Flavor::Source) && pane.built.as_ref().is_none_or(|previous| previous.revision != key.revision || previous.flavor != flavor) {
                pane.source_lines.clear();
                pane.source_lines.push(0);
                pane.source_lines.extend(self.text.match_indices('\n').map(|(at, _)| at + 1));
            }
            let jobs = cx.take_jobs();
            if !jobs.is_empty() {
                crate::render_cache::submit(jobs);
            }
            pane.code = std::mem::take(&mut cx.code);
            if flavor.is_none() {
                self.read_math = std::mem::take(&mut cx.math);
            }
            if flavor.is_none() {
                pane.embed_files.clear();
            }
            pane.embed_files.append(&mut cx.embed_files);
            key.embeds = crate::embeds::stamp(pane.embed_files.iter());
            key.pictures = cx.waiting.then_some(pictures);
            if cx.waiting || crate::youtube::pending() || crate::web_images::pending()
                || key.web != crate::youtube::landed() {
                watch = Some(pictures + key.web);
            }
            pane.built = Some(key.clone());
            rebuilt = true;
        }
        let width_key = (layout_width * 4.0) as u32;
        let room = pane.wide_room;
        let room_key = (room * 4.0) as u32;
        let picture_key = limit_key(&pane.page);
        if rebuilt || pane.laid_out != Some((key.revision, width_key, room_key, picture_key)) {
            let same_limit = pane.laid_out.is_some_and(|laid| laid.3 == picture_key);
            pane.page.picture_room = tallest;
            pane.preview = None;
            let started = Instant::now();
            if let Some(deck_room) = deck_room.filter(|_| pane.page.items.iter().any(|item| matches!(item.kind, crate::page::ItemKind::StepNav(_)))) {
                let mut sizing = BuildContext::new(&self.palette, size, scale, links_from(path.as_deref()));
                sizing.note = path.clone();
                sizing.workspace = self.workspace_root.clone();
                sizing.zoom = self.zoom;
                sizing.presenting = self.presenter_owner.is_some();
                sizing.column = if key.breaks > 0 { key.breaks as f32 * self.zoom } else { width.floor().max(0.0) };
                sizing.toggled = self.toggled.clone();
                sizing.fold_code = true;
                sizing.cells = self.cells.clone();
                sizing.charts = flavor.is_none().then(|| self.charts.clone());
                if let Some(Container::Portable { note: reze_portable::Note::Portable { document, .. } }) = container {
                    sizing.assets = Some(&document.assets);
                }
                let stamp = {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    (key.palette, key.settings, key.media, key.cells, key.breaks).hash(&mut hasher);
                    hasher.finish()
                };
                // A hidden step's figure landing lays the page out again,
                // before its step is asked for.
                if pane.tracks.plan(&mut pane.page, layout_width, &mut sizing, stamp, deck_room, window) {
                    if let Some(built) = &mut pane.built {
                        built.pictures = Some(pictures);
                    }
                    watch = Some(pictures + key.web);
                }
            } else {
                pane.tracks = Default::default();
            }
            // Only what is near is shaped (`near`): the screen's height each
            // way, what was near before, and what the pane is about to show.
            let lazy = wrap && self.presenter_owner.is_none();
            let height = f32::from(window.viewport_size().height);
            let same_items = pane.layout.items.len() == pane.page.items.len();
            let near = if same_items { pane.layout.visible_items(pane.scroll - height, pane.scroll + height * 2.0) } else { 0..0 };
            let shaped: Vec<bool> = if same_items && !reflow {
                pane.layout.items.iter().map(|item| !matches!(item.placed, crate::page::Placed::Pending)).collect()
            } else {
                Vec::new()
            };
            let caret_item = if kind == PaneKind::Editor { near::item_of(&pane.page, caret_at) } else { None };
            let place_item = pane.place.and_then(|offset| {
                let offset = offset.min(self.text.len());
                match kind {
                    PaneKind::Reader => anchored_item(pane.page.items.iter().map(|item| item.anchor), offset),
                    PaneKind::Editor => near::item_of(&pane.page, offset),
                }
            });
            // Before the first layout the place is unknown: then `place_item`
            // and its neighbours stand for the screen.
            let (top, bottom) = match place_item {
                Some(_) => (1.0, 0.0),
                None => (pane.scroll - height, pane.scroll + height * 2.0),
            };
            let want = |index: usize, y: f32, tall: f32| {
                (y + tall >= top && y <= bottom)
                    || near.contains(&index)
                    || shaped.get(index) == Some(&true)
                    || caret_item == Some(index)
                    || place_item.is_some_and(|at| index + 2 >= at && index <= at + 40)
            };
            let want: Option<&dyn Fn(usize, f32, f32) -> bool> = lazy.then_some(&want);
            // A page just built keeps the shaped lines of its unchanged items
            // from the last layout, when that was at this very width.
            let reuse = pane.reuse.take().filter(|_| rebuilt && !reflow && same_limit && pane.layout.width.to_bits() == layout_width.to_bits());
            let mut layout = match reuse {
                Some(mut reuse) => {
                    // A deck may have been resized since it was matched.
                    if !pane.page.decks.is_empty() {
                        let mut inside = false;
                        for (item, hint) in pane.page.items.iter().zip(&mut reuse) {
                            inside |= matches!(item.kind, crate::page::ItemKind::StepHead(_));
                            if inside { *hint = None; }
                            inside &= !matches!(item.kind, crate::page::ItemKind::StepNav(_));
                        }
                    }
                    let old = std::mem::take(&mut pane.layout.items);
                    pane.page.layout_near(layout_width, room, window, &reuse, old, want)
                }
                None => pane.page.layout_near(layout_width, room, window, &[], Vec::new(), want),
            };
            pane.content_width = 0.0;
            if !wrap {
                for placed in &layout.items {
                    if let crate::page::Placed::Text(lines) = &placed.placed {
                        let right = lines.iter().flat_map(|(_, text)| &text.lines).filter_map(|line| line.fragments.last()).map(|f| f.x + f.width).fold(0.0f32, f32::max);
                        pane.content_width = pane.content_width.max(placed.x + right);
                    }
                }
                // Cards end with the longest line, not at the unwrapped width.
                for card in &mut layout.cards {
                    card.3 = card.3.min(pane.content_width + crate::page::CARD_PAD * pane.page.k() - card.1).max(0.0);
                }
            }
            if debug_edit() {
                eprintln!("reze: layout {:?} ({} items, {} to shape later)", started.elapsed(), layout.items.len(), layout.unshaped);
            }
            layout.shift = std::mem::take(&mut pane.layout.shift).into_iter().map(|(index, shift)| (index, shift * shift_ratio)).collect();
            if reflow && pane.scroll_target.is_none() {
                let centre = pane.zoom_focus.take().unwrap_or(f32::from(pane.viewport.size.height) * 0.5 - TOP_PAD);
                pane.scroll = pane.layout.reflow_scroll(&layout, pane.scroll, centre);
            }
            pane.layout = layout;
            pane.laid_out = Some((key.revision, width_key, room_key, picture_key));
            pane.column = width;
            if let Some(hold) = &hold {
                hold.restore(&pane.page, &pane.layout, &mut pane.scroll, &mut pane.scroll_target, reach);
                pane.keep_at_end(ended);
            }
        }
        if !pane.layout.items.is_empty() {
            if let Some(offset) = pane.place.take() {
                let offset = offset.min(self.text.len());
                let y = match kind {
                    _ if offset == 0 => Some(0.0),
                    PaneKind::Reader => anchored_item(pane.page.items.iter().map(|item| item.anchor), offset)
                        .and_then(|index| pane.layout.items.get(index))
                        .map(|placed| placed.y),
                    PaneKind::Editor => {
                        let line = self.text.get(..offset).and_then(|before| before.rfind('\n')).map_or(0, |at| at + 1);
                        Some(pane.layout.caret(&pane.page, line).1)
                    }
                };
                if let Some(y) = y {
                    pane.scroll = (y - 12.0).max(0.0);
                    pane.scroll_target = None;
                    pane.carried = Some((offset, pane.scroll, self.revision));
                }
            }
        }
        watch
    }

    fn pane(&self, kind: PaneKind) -> &Pane {
        match kind {
            PaneKind::Editor => &self.editor,
            PaneKind::Reader => &self.reader,
        }
    }

    fn pane_mut(&mut self, kind: PaneKind) -> &mut Pane {
        match kind {
            PaneKind::Editor => &mut self.editor,
            PaneKind::Reader => &mut self.reader,
        }
    }

    /// Keep the caret on screen after it moves.
    fn reveal_caret(&mut self) {
        if !self.editable() {
            return;
        }
        let caret = self.caret();
        let pane = &mut self.editor;
        pane.follow_x = true;
        if pane.page.items.is_empty() {
            return;
        }
        if pane.unshaped_at(caret) {
            self.reveal_later = Some(near::Reveal::Caret);
        }
        let (_, y, h) = pane.layout.caret(&pane.page, caret);
        let view = f32::from(pane.viewport.size.height) - 2.0 * TOP_PAD;
        if view <= 0.0 {
            return;
        }
        if crate::settings::typewriter() {
            // GTK's typewriter scrolling: the line being written stays in
            // the middle of the page.
            let target = (y + h / 2.0 - view / 2.0).max(0.0);
            if (target - pane.scroll).abs() > 0.5 {
                pane.scroll_target = Some(target);
            }
            return;
        }
        let cover = if self.find.is_some() { (self.find_cover - TOP_PAD).max(0.0) } else { 0.0 };
        // Kept above the formatting dock, too.
        let view = (view - (pane.cover - TOP_PAD).max(0.0)).max(h);
        if y < pane.scroll + cover {
            pane.scroll = (y - cover - 24.0).max(0.0);
        } else if y + h > pane.scroll + view {
            pane.scroll = y + h - view + 24.0;
        }
    }

    fn page_point(&self, kind: PaneKind, position: Point<Pixels>) -> Point<f32> {
        let pane = self.pane(kind);
        point(f32::from(position.x - pane.origin.x), f32::from(position.y - pane.origin.y) + pane.scroll)
    }

    fn offset_for(&self, kind: PaneKind, position: Point<Pixels>) -> usize {
        let at = self.page_point(kind, position);
        let pane = self.pane(kind);
        pane.layout.offset_at(&pane.page, at)
    }

    // ---- Mouse ------------------------------------------------------------

    fn mouse_down(&mut self, kind: PaneKind, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The scrollbar's lane is the bar's (and any press stops a glide).
        if self.scroll_press(kind, event, cx) {
            return;
        }
        self.hide_link_preview(cx);
        window.focus(&self.focus, cx);
        let at = self.page_point(kind, event.position);
        // A press on a wide block's indicator strip drags it sideways (GTK).
        let pane = self.pane_mut(kind);
        if let Some(index) = pane.layout.wide_strip_at(at) {
            pane.wide_drag = Some((index, at.x, pane.layout.shift_at(index)));
            self.wide_poke(kind, index, cx);
            cx.notify();
            return;
        }
        if kind == PaneKind::Editor && self.click_fold(at, cx) {
            return;
        }
        // Pictures copy as PNG, tables as Markdown.
        if let Some((pane_kind, index)) = self.hover_copy.filter(|(pane_kind, _)| *pane_kind == kind) {
            let pane = self.pane(pane_kind);
            if let Some((x, y, side)) = pane.layout.figure_copy_rect(&pane.page, index) {
                if (x..=x + side).contains(&at.x) && (y..=y + side).contains(&at.y) {
                    if let Some((view, image)) = pane.layout.figure_at(&pane.page, at) {
                        // A drawn block has its source and its picture to
                        // offer: the button asks which.
                        if view.source.is_some() {
                            self.ctx_menu = Some(ContextMenu { at: event.position, kind, spelling: None, selection: String::new(), link: None, picture: Some((view, image)), table: None, tools: true, block: None, steps: None, serial: crate::menu::serial() });
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        let choices = crate::viewer::choices(&view, image.as_ref());
                        Self::copy_picture(&view, image.as_ref(), self.palette.surface, choices[choices.len() - 1], cx);
                        return;
                    }
                }
            }
            if let (Some((x, y, side)), Some(crate::page::ItemKind::Table(table))) = (pane.layout.table_copy_rect(index, kind == PaneKind::Editor && self.mode == Mode::Live), pane.page.items.get(index).map(|item| &item.kind)) {
                if at.x >= x && at.x <= x + side && at.y >= y && at.y <= y + side {
                    // GTK's menu button: Copy as Markdown, Copy as image.
                    let table = Some((index, table.markdown.clone(), table.html.clone()));
                    self.ctx_menu = Some(ContextMenu { at: event.position, kind, spelling: None, selection: String::new(), link: None, picture: None, table, tools: true, block: None, steps: None, serial: crate::menu::serial() });
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            }
        }
        // Live's table pencil, and a Shift+click on a drawn object, put the
        // caret in its Markdown (GTK).
        if kind == PaneKind::Editor && self.mode == Mode::Live {
            let pane = self.pane(kind);
            let pencil = self.hover_copy.filter(|(pane_kind, _)| *pane_kind == kind).and_then(|(_, index)| {
                let (x, y, side) = pane.layout.table_edit_rect(index)?;
                ((x..=x + side).contains(&at.x) && (y..=y + side).contains(&at.y)).then(|| pane.page.items.get(index).map(|item| item.source.start)).flatten()
            });
            let object = event.modifiers.shift.then(|| pane.layout.object_at(&pane.page, at)).flatten();
            if let Some(start) = pencil.or(object) {
                self.show_caret(cx);
                self.move_to(start, cx);
                return;
            }
        }
        // A plain click on a task's box ticks it, in Read and Live (GTK).
        let modified = event.modifiers.shift || event.modifiers.control || event.modifiers.alt || event.modifiers.platform;
        if event.click_count == 1 && !modified && self.tick_task_at(kind, at, cx) {
            return;
        }
        let pane = self.pane(kind);
        if let Some(hit) = pane.layout.code_head_at(&pane.page, at) {
            self.code_pressed = true;
            cx.notify();
            match hit {
                crate::page::CodeHit::Fold(number) => {
                    let key = crate::read::CODE_TOGGLE + number;
                    flip(&mut self.toggled, key);
                    cx.notify();
                }
                crate::page::CodeHit::Run(number) => self.run_cell(kind, number, cx),
                crate::page::CodeHit::Copy(number) => {
                    if let Some(code) = self.pane(kind).code.get(number) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.trim_end_matches('\n').to_owned()));
                        self.show_copied(number, cx);
                    }
                }
                crate::page::CodeHit::Steps(_) => {}
            }
            return;
        }
        if kind == PaneKind::Reader || self.mode == Mode::Live {
            if let Some(crate::page::CodeHit::Steps(deck)) = pane.layout.steps_at(&pane.page, at) {
                let listed = pane.page.items.iter().find_map(|item| match &item.kind {
                    crate::page::ItemKind::StepNav(nav) if nav.deck == deck => Some((deck, nav.current, nav.names.clone())),
                    _ => None,
                });
                self.ctx_menu = Some(ContextMenu { at: event.position, kind, spelling: None, selection: String::new(), link: None, picture: None, table: None, tools: true, block: None, steps: listed, serial: crate::menu::serial() });
                cx.stop_propagation();
                cx.notify();
                return;
            }
            // Live's "Edit step Markdown": the caret goes into the deck.
            if let Some(start) = pane.layout.edit_step_at(&pane.page, at) {
                self.show_caret(cx);
                self.move_to(start, cx);
                return;
            }
            if let Some(deck) = pane.layout.present_at(&pane.page, at) {
                let source = pane.page.items.iter().find_map(|item| match &item.kind {
                    crate::page::ItemKind::StepHead(head) if head.deck == deck => Some(head.source.clone()),
                    _ => None,
                });
                if let Some(source) = source {
                    let step = self.steps.get(&deck).copied().unwrap_or(0);
                    cx.emit(NoteEvent::Present(source, deck, step));
                    return;
                }
            }
        }
        // The clicked deck takes the keys (in Live until the caret moves).
        if kind == PaneKind::Reader || self.mode == Mode::Live {
            self.active_deck = pane.layout.deck_at(&pane.page, at).map(|(deck, _, _)| deck);
        }
        let pane = self.pane(kind);
        // Links: a click in Read, or with Ctrl/Cmd in Live. As in GTK, a
        // click in Source (or Split's editor) only places the caret.
        let follow = kind == PaneKind::Reader || (self.mode == Mode::Live && event.modifiers.secondary(cx));
        if let Some(link) = pane.layout.link_at(&pane.page, at) {
            if let Some(id) = link.strip_prefix(crate::read::PY_SETUP).and_then(|s| s.parse::<usize>().ok()) {
                if let Some(package) = self.cells.get(&id).and_then(|(_, cell)| cell.setup()) {
                    cx.emit(NoteEvent::PythonSetup(package.to_owned()));
                }
                return;
            }
            if follow || (self.mode == Mode::Live && link.starts_with(crate::read::STEP_LINK)) {
                if let Some(number) = link.strip_prefix(crate::read::DETAILS_LINK).and_then(|n| n.parse::<usize>().ok()) {
                    // A summary or a foldable callout's title: show or hide it.
                    flip(&mut self.toggled, number);
                    cx.notify();
                    return;
                }
                if let Some((deck, step)) = link.strip_prefix(crate::read::STEP_LINK).and_then(|rest| rest.split_once(':')) {
                    if let (Ok(deck), Ok(step)) = (deck.parse::<usize>(), step.parse::<usize>()) {
                        self.turn(deck, step, cx);
                    }
                    return;
                }
                if let Some(number) = link.strip_prefix(crate::read::RUN_LINK).and_then(|n| n.parse::<usize>().ok()) {
                    self.run_cell(kind, number, cx);
                    return;
                }
                if let Some(number) = link.strip_prefix(crate::read::COPY_LINK).and_then(|n| n.parse::<usize>().ok()) {
                    if let Some(code) = self.pane(kind).code.get(number) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.trim_end_matches('\n').to_owned()));
                        cx.emit(NoteEvent::Notify(crate::i18n::tr("Copied the code.").into(), None));
                    }
                    return;
                }
                cx.emit(NoteEvent::OpenLink(link.to_string()));
                return;
            }
        }
        // One click on a picture or diagram opens the viewer, in Read and in
        // Live (as GTK); the caret stays put.
        if event.click_count == 1 && !event.modifiers.shift && (kind == PaneKind::Reader || self.mode == Mode::Live) {
            if let Some((view, image)) = pane.layout.figure_at(&pane.page, at) {
                cx.emit(NoteEvent::View(view, image, kind == PaneKind::Reader));
                return;
            }
        }
        // A press on a Live card's own surface gives it the arrows and
        // leaves the caret out of its source; "Edit step Markdown" edits.
        if kind != PaneKind::Reader && self.mode == Mode::Live && self.active_deck.is_some() {
            cx.notify();
            return;
        }
        let offset = pane.layout.offset_at(&pane.page, at);
        // Showing a line's syntax moves its words, so a double or triple
        // click selects where the first click landed (GTK's `press_mark`).
        let offset = if kind != PaneKind::Editor {
            offset
        } else if event.click_count <= 1 {
            self.press_offset = offset;
            offset
        } else {
            self.clamp(self.press_offset)
        };
        self.selecting = Some(kind);
        if kind == PaneKind::Reader {
            // GTK's Read view: double click a word, triple click a line,
            // Shift+click extends from the anchor.
            let next = crate::select::read_click(&self.reader.page.text, self.read_selection.clone(), offset, event.click_count, event.modifiers.shift);
            self.read_selection = next;
            cx.notify();
            return;
        }
        self.show_caret(cx);
        match event.click_count {
            2 => {
                let word = self.word_at(offset);
                self.select_range(word, cx);
            }
            3 => {
                let (start, end) = (self.line_start(offset), self.line_end(offset));
                self.select_range(start..(end + 1).min(self.text.len()), cx);
            }
            _ if event.modifiers.shift => self.select_to(offset, cx),
            _ => self.move_to(offset, cx),
        }
        self.goal_x = None;
    }

    /// The Copy button's check, for 1.6 s (GTK's `code_header`).
    fn show_copied(&mut self, number: usize, cx: &mut Context<Self>) {
        let at = Instant::now();
        self.code_copied = Some((number, at));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |view, cx| {
                // A later copy keeps its own time.
                if view.code_copied.is_some_and(|(_, since)| since == at) {
                    view.code_copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// A press on a fold arrow in Source's gutter folds or opens it.
    fn click_fold(&mut self, at: Point<f32>, cx: &mut Context<Self>) -> bool {
        let pane = &self.editor;
        if (at.x - (pane.overflow - pane.pan_x - FOLD_ARROW)).abs() > 9.0 {
            return false;
        }
        let Some(start) = pane.layout.item_at(at.y)
            .filter(|&index| pane.layout.items.get(index).is_some_and(|placed| at.y >= placed.y && at.y <= placed.y + placed.height))
            .and_then(|index| pane.page.items.get(index))
            .map(|item| item.source.start)
        else {
            return false;
        };
        let Some(folds) = self.source_folds.as_mut().filter(|folds| folds.foldable(&self.text, start)) else { return false };
        if let Some(hidden) = folds.toggle(&self.text, start) {
            // Keep the caret out of what was just hidden.
            if crate::source_chrome::covers(&hidden, self.caret(), self.text.len()) {
                let end = self.line_end(start);
                self.selection = end..end;
                self.reversed = false;
            }
        }
        cx.notify();
        true
    }

    fn mouse_move(&mut self, kind: PaneKind, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_pointer(kind, event, cx) {
            return;
        }
        if event.pressed_button.is_none() {
            self.hover(kind, event.position, cx);
            self.wide_hover(kind, event.position, cx);
        }
        if let Some((index, from_x, from)) = self.pane(kind).wide_drag.filter(|_| event.pressed_button == Some(MouseButton::Left)) {
            let at = self.page_point(kind, event.position);
            let pane = self.pane_mut(kind);
            if let Some(placed) = pane.layout.items.get(index) {
                let next = crate::page::wide_drag(from, at.x - from_x, placed.overflow(), placed.width);
                if pane.layout.set_shift(index, next) {
                    cx.notify();
                }
            }
            return;
        }
        if self.selecting != Some(kind) || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let offset = self.offset_for(kind, event.position);
        if kind == PaneKind::Reader {
            self.read_selection.end = offset;
            cx.notify();
        } else {
            self.select_to(offset, cx);
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.code_pressed) {
            cx.notify();
        }
        self.scroll_release(cx);
        let selected = self.selecting.take();
        for kind in [PaneKind::Editor, PaneKind::Reader] {
            if let Some((index, ..)) = self.pane_mut(kind).wide_drag.take() {
                self.wide_poke(kind, index, cx);
            }
        }
        // A finished click or drag selection becomes PRIMARY (GTK).
        if let Some(kind) = selected {
            self.sync_primary(kind, cx);
            // Live now shows the syntax where the caret landed.
            cx.notify();
        }
    }

    /// Middle click on Linux pastes the PRIMARY selection where clicked,
    /// as GtkTextView does, in an editable pane only; the selection there
    /// is left alone rather than replaced.
    fn middle_click(&mut self, kind: PaneKind, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            if kind != PaneKind::Editor || !self.editable() {
                return;
            }
            let Some(item) = cx.read_from_primary() else { return };
            window.focus(&self.focus, cx);
            let offset = self.offset_for(kind, event.position);
            self.show_caret(cx);
            self.move_to(offset, cx);
            self.goal_x = None;
            self.paste_item(&item, cx);
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let _ = (kind, event, window, cx);
    }

    /// A middle-button press on a magnified page (or one wider than the
    /// pane) starts a pan, as GTK's middle-button `GestureDrag`; a left
    /// press on the horizontal scrollbar drags it, jumping the thumb under
    /// the pointer first. Anything else goes on to selection and paste.
    fn pan_press(&mut self, kind: PaneKind, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let magnified = self.shown_zoom() > 1.0;
        let pane = self.pane_mut(kind);
        let width = f32::from(pane.viewport.size.width);
        let bar = event.button == MouseButton::Left
            && pane.pan_limit > 0.0
            && event.position.y >= pane.viewport.bottom() - px(HBAR_GRAB)
            && event.position.y <= pane.viewport.bottom();
        let middle = event.button == MouseButton::Middle && (pane.pan_limit > 0.0 || magnified);
        if !bar && !middle {
            return;
        }
        if bar {
            let x = f32::from(event.position.x - pane.viewport.origin.x);
            if let Some((left, thumb, _)) = hbar_geometry(width, pane.pan_limit, pane.pan_x) {
                if x < left || x > left + thumb {
                    pane.pan_x = hbar_warp(width, pane.pan_limit, x);
                }
            }
        }
        pane.pan_drag = Some(PanDrag { button: event.button, from: event.position, pan_x: pane.pan_x, scroll: pane.scroll, bar });
        pane.scroll_target = None;
        pane.scroll_frame = None;
        cx.stop_propagation();
        cx.notify();
    }

    /// The pointer moved during a pan or scrollbar drag (anywhere in the
    /// window): the page follows the hand, as GTK's `drag_update`.
    fn pan_drag_move(&mut self, kind: PaneKind, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.pane(kind).pan_drag else { return };
        if event.pressed_button != Some(drag.button) {
            self.pane_mut(kind).pan_drag = None;
            cx.notify();
            return;
        }
        let dx = f32::from(event.position.x - drag.from.x);
        let dy = f32::from(event.position.y - drag.from.y);
        let pane = self.pane_mut(kind);
        let width = f32::from(pane.viewport.size.width);
        if drag.bar {
            let per_px = hbar_geometry(width, pane.pan_limit, drag.pan_x).map_or(0.0, |(_, _, per_px)| per_px);
            pane.pan_x = drag.pan_x - dx * per_px;
        } else {
            pane.pan_x = drag.pan_x + dx;
            let max = (pane.layout.height + 2.0 * TOP_PAD - f32::from(pane.viewport.size.height)).max(0.0);
            pane.scroll = (drag.scroll - dy).clamp(0.0, max);
        }
        pane.pan_x = pane.pan_x.clamp(-pane.pan_limit, pane.pan_limit);
        pane.zoom_hold = None;
        pane.preview = None;
        if !drag.bar && self.visible_mode() == Mode::Split && crate::settings::split_scroll_sync() {
            self.sync_split(kind);
        }
        cx.notify();
    }

    fn pan_drag_end(&mut self, kind: PaneKind, cx: &mut Context<Self>) {
        if self.pane_mut(kind).pan_drag.take().is_some() {
            cx.notify();
        }
    }

    fn zoom_focus(&mut self, kind: PaneKind, position: Point<Pixels>) {
        let pane = self.pane_mut(kind);
        pane.zoom_focus = Some(f32::from(position.y - pane.viewport.origin.y) - TOP_PAD);
        pane.zoom_anchor_x = Some(f32::from(position.x - pane.viewport.origin.x) - f32::from(pane.viewport.size.width) / 2.0);
    }

    fn pinch(&mut self, kind: PaneKind, event: &PinchEvent, cx: &mut Context<Self>) {
        if self.presenter_owner.is_some() { return; }
        use TouchPhase::*;
        match event.phase {
            Started => {
                self.zoom_glide = None;
                self.wheel_settle = None;
                self.pinch_start = Some(self.shown_zoom());
                self.zoom_focus(kind, event.position);
            }
            Moved if event.delta.is_finite() && event.delta != 0.0 => {
                self.zoom_focus(kind, event.position);
                let start = *self.pinch_start.get_or_insert(self.zoom);
                let next = crate::zoom::clamp(pinch_delta(start, self.shown_zoom(), event.delta));
                self.preview_zoom = Some(next);
                cx.notify();
            }
            Ended | Cancelled => {
                let Some(start) = self.pinch_start.take() else { return };
                let zoom = if matches!(event.phase, Cancelled) { start } else { snap_zoom(start, self.shown_zoom()) };
                self.slider_zoom(zoom, true, cx);
            }
            _ => {}
        }
    }

    fn scroll(&mut self, kind: PaneKind, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_link_preview(cx);
        self.stop_glides();
        if self.zoom_key || event.modifiers.control || event.modifiers.secondary(cx) {
            if self.presenter_owner.is_some() { return; }
            let lines = match event.delta {
                ScrollDelta::Pixels(delta) => f32::from(delta.y) / 40.0,
                ScrollDelta::Lines(lines) => lines.y,
            };
            if lines.is_finite() && lines != 0.0 {
                let factor = (lines.clamp(-9.0, 9.0) * 0.06).exp();
                // A mouse notch glides; a touchpad follows the fingers.
                // Windows reports a precision touchpad (and its pinch) as
                // fractions of a line: those follow the fingers too, or
                // every small step would lay the whole note out again.
                if matches!(event.delta, ScrollDelta::Lines(lines) if lines.y.abs() >= 1.0) {
                    let goal = snap_zoom(self.zoom, crate::zoom::clamp(self.zoom_target() * factor));
                    self.zoom_focus(kind, event.position);
                    self.glide_zoom(goal, cx);
                    return;
                }
                let next = crate::zoom::clamp(self.shown_zoom() * factor);
                self.zoom_focus(kind, event.position);
                self.slider_zoom(next, false, cx);
                // Accumulate sub-percent touchpad deltas before snapping. Only
                // the last event in a burst rebuilds the full document.
                self.wheel_settle = Some(cx.spawn(async move |this, cx| {
                    // GTK's settle delay: a resting finger does not rebuild.
                    cx.background_executor().timer(Duration::from_millis(220)).await;
                    let _ = this.update(cx, |view, cx| {
                        let zoom = snap_zoom(view.zoom, view.shown_zoom());
                        view.preview_zoom = None;
                        view.wheel_settle = None;
                        view.commit_zoom(zoom, cx);
                        cx.notify();
                    });
                }));
            }
            return;
        }
        let line = f32::from(window.line_height());
        if self.wide_wheel(kind, event, line, cx) || self.wheel_deck(kind, event, cx) {
            return;
        }
        if self.slide(kind, event, cx) { return; }
        let line = window.line_height();
        let (dx, delta) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                let speed = crate::reading::touchpad_speed();
                (f32::from(delta.x) * speed, f32::from(delta.y) * speed)
            }
            ScrollDelta::Lines(lines) => (lines.x * f32::from(line) * 3.0, lines.y * f32::from(line) * 3.0),
        };
        let pane = self.pane_mut(kind);
        if !crate::reading::centered() {
            pane.pan_x += dx;
        }
        pane.zoom_hold = None;
        pane.preview = None;
        let max = (pane.layout.height + 2.0 * TOP_PAD - f32::from(pane.viewport.size.height)).max(0.0);
        pane.scroll = (pane.scroll - delta).clamp(0.0, max);
        pane.scroll_target = None;
        pane.scroll_frame = None;
        if self.visible_mode() == Mode::Split && crate::settings::split_scroll_sync() {
            self.sync_split(kind);
        }
        self.glide_track(kind, event, delta, cx);
        cx.notify();
    }

    /// A sideways scroll (or Shift+wheel) over a wide block scrolls just
    /// that block; a vertical one still scrolls the page (GTK's
    /// `wide::make` wheel). `line`: the pixels a wheel line moves.
    fn wide_wheel(&mut self, kind: PaneKind, event: &ScrollEvent, line: f32, cx: &mut Context<Self>) -> bool {
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                let speed = crate::reading::touchpad_speed();
                (f32::from(delta.x) * speed, f32::from(delta.y) * speed)
            }
            ScrollDelta::Lines(lines) => (lines.x * line * 3.0, lines.y * line * 3.0),
        };
        // Shift turns a plain wheel sideways (where the platform has not
        // already); otherwise only a mostly sideways scroll is the block's.
        let sideways = if event.modifiers.shift {
            if dx != 0.0 { dx } else { dy }
        } else if dx.abs() >= dy.abs() {
            dx
        } else {
            0.0
        };
        if sideways == 0.0 || !sideways.is_finite() {
            return false;
        }
        let at = self.page_point(kind, event.position);
        let pane = self.pane_mut(kind);
        let Some(index) = pane.layout.wide_at(at) else { return false };
        let shift = pane.layout.shift_at(index);
        // Content follows the fingers: a swipe left shows what is right.
        pane.layout.set_shift(index, shift - sideways);
        self.wide_poke(kind, index, cx);
        cx.notify();
        true
    }

    /// Show wide block `index`'s indicator now; it lingers, then fades.
    fn wide_poke(&mut self, kind: PaneKind, index: usize, cx: &mut Context<Self>) {
        self.pane_mut(kind).wide_poke = Some((index, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::page::WIDE_LINGER + Duration::from_millis(16)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The wide block under the pointer, as it moves (no button held).
    fn wide_hover(&mut self, kind: PaneKind, position: Point<Pixels>, cx: &mut Context<Self>) {
        let at = self.page_point(kind, position);
        let over = self.pane(kind).layout.wide_at(at);
        let before = self.pane(kind).wide_hover;
        if over == before {
            return;
        }
        self.pane_mut(kind).wide_hover = over;
        if let Some(left) = before {
            // Its indicator lingers after the pointer leaves.
            self.wide_poke(kind, left, cx);
        }
        cx.notify();
    }

    /// In Read (and Split's reader side, once pressed), Left/Right/Home/End
    /// pan the wide block under the pointer, no click needed (GTK's
    /// `wide::keys_pan_hovered`: a read-only view's arrows move no caret).
    /// Whether a block took the key.
    fn wide_key(&mut self, pan: crate::page::Pan, cx: &mut Context<Self>) -> bool {
        if !self.reader_takes_keys() {
            return false;
        }
        let pane = &mut self.reader;
        let Some(index) = pane.wide_hover else { return false };
        let Some(placed) = pane.layout.items.get(index) else { return false };
        let overflow = placed.overflow();
        if overflow <= 0.0 {
            return false;
        }
        let next = crate::page::wide_pan(pan, pane.layout.shift_at(index), overflow, placed.width);
        pane.layout.set_shift(index, next);
        self.wide_poke(PaneKind::Reader, index, cx);
        cx.notify();
        true
    }

    /// Read's blocks as (source offset, item), each where it starts, in
    /// the note's order.
    fn split_blocks(&self) -> Vec<(usize, usize)> {
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for (index, item) in self.reader.page.items.iter().enumerate() {
            if let Some(anchor) = item.anchor {
                if blocks.last().is_none_or(|&(last, _)| anchor > last) {
                    blocks.push((anchor.min(self.text.len()), index));
                }
            }
        }
        blocks
    }

    /// GTK's Split scroll sync: the other side shows what the top of the
    /// side being scrolled shows.
    fn sync_split(&mut self, from: PaneKind) {
        let (editor, reader) = (&self.editor, &self.reader);
        if editor.page.items.is_empty() || reader.page.items.is_empty() {
            return;
        }
        let mut blocks = self.split_blocks();
        blocks.retain(|&(_, index)| index < reader.layout.items.len());
        if blocks.is_empty() {
            return;
        }
        let bottom = |pane: &Pane| (pane.layout.height + 2.0 * TOP_PAD - f32::from(pane.viewport.size.height)).max(0.0);
        let from_reader = from == PaneKind::Reader;
        let (lead, other) = if from_reader { (reader, editor) } else { (editor, reader) };
        let top = lead.scroll;
        let after = if from_reader {
            blocks.partition_point(|&(_, index)| reader.layout.items[index].y <= top)
        } else {
            let offset = editor.layout.offset_at(&editor.page, Point { x: 0.0, y: top });
            blocks.partition_point(|&(anchor, _)| anchor <= offset)
        };
        // Only the two blocks around the top need measuring.
        let first = after.saturating_sub(1);
        let points: Vec<(f64, f64)> = blocks[first..(after + 1).min(blocks.len())]
            .iter()
            .map(|&(anchor, index)| {
                let source = f64::from(editor.layout.caret(&editor.page, anchor).1);
                let shown = f64::from(reader.layout.items[index].y);
                if from_reader { (shown, source) } else { (source, shown) }
            })
            .collect();
        let target = crate::split_sync::target(top, bottom(lead), bottom(other), &points, after - first);
        let pane = self.pane_mut(if from_reader { PaneKind::Editor } else { PaneKind::Reader });
        pane.scroll = target;
        pane.scroll_target = None;
        pane.scroll_frame = None;
        self.split_seen = (self.editor.scroll, self.reader.laid_out.map_or(0, |laid| laid.0));
    }

    /// The source moved by itself (typing, the caret, a jump) or Read was
    /// drawn again: line Read up with it, unless the pointer is over Read.
    fn align_split(&mut self) {
        let now = (self.editor.scroll, self.reader.laid_out.map_or(0, |laid| laid.0));
        if self.split_seen != now && !self.reader_leads && crate::settings::split_scroll_sync() {
            self.sync_split(PaneKind::Editor);
        }
    }

    /// Where the block the source caret is in sits in Read: the top and
    /// bottom of its items.
    fn active_block(&self) -> Option<(f32, f32)> {
        let caret = self.caret();
        let blocks = self.split_blocks();
        let after = blocks.partition_point(|&(anchor, _)| anchor <= caret);
        let first = blocks.get(after.checked_sub(1)?)?.1;
        let end = blocks.get(after).map_or(self.reader.page.items.len(), |&(_, index)| index);
        let items = self.reader.layout.items.get(first..end)?;
        let top = items.first()?.y;
        let bottom = items.iter().map(|item| item.y + item.height).fold(top, f32::max);
        Some((top, bottom))
    }

    /// A drag of Split's divider.
    fn divide(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.dividing {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_divide(cx);
            return;
        }
        let mirrored = crate::i18n::rtl();
        let (first, last) = if mirrored { (&self.reader, &self.editor) } else { (&self.editor, &self.reader) };
        let left = f32::from(first.viewport.left());
        let right = f32::from(last.viewport.right());
        if let Some(ratio) = crate::split_sync::ratio_at(f32::from(event.position.x), left, right, mirrored) {
            crate::split_sync::set_ratio(ratio);
            cx.notify();
        }
    }

    fn end_divide(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.dividing) {
            crate::split_sync::save_ratio();
            cx.notify();
        }
    }

    // ---- Keyboard actions -------------------------------------------------

    fn vertical(&mut self, lines: f32, extend: bool, cx: &mut Context<Self>) {
        if !self.has_caret() {
            if !extend {
                self.scroll_keys(lines, cx);
            }
            return;
        }
        let caret = self.caret();
        let pane = &self.editor;
        let (x, y, h) = pane.layout.caret(&pane.page, caret);
        let goal = self.goal_x.unwrap_or(x);
        let target_y = if lines < 0.0 { y - 2.0 } else { y + h + 2.0 };
        let target_y = target_y + (lines.abs() - 1.0).max(0.0) * h * lines.signum();
        let offset = if target_y < 0.0 {
            0
        } else if target_y > pane.layout.height {
            self.text.len()
        } else {
            pane.layout.offset_at(&pane.page, point(goal, target_y))
        };
        if extend {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
        self.goal_x = Some(goal);
    }

    /// In Read (and Split's reader side, once pressed), step a deck with
    /// no click needed: the hovered one, the clicked one on screen, or for
    /// Left/Right the one nearest the middle (`key_deck`). `Some(delta)` by
    /// one, `None` to the first (`first`) or last step. Whether a deck took
    /// the key.
    fn step_key(&mut self, delta: Option<isize>, first: bool, cx: &mut Context<Self>) -> bool {
        let Some(route) = deck_keys(self.visible_mode(), self.reader_takes_keys(), self.active_deck.is_some()) else { return false };
        let deck = match route {
            DeckKeys::Reader => self.key_deck(delta.is_some()),
            DeckKeys::Focused => self.active_deck,
        };
        let Some(deck) = deck else { return false };
        let Some(count) = self.pane(self.deck_pane()).page.items.iter().find_map(|item| match &item.kind {
            crate::page::ItemKind::StepNav(nav) if nav.deck == deck => Some(nav.count),
            _ => None,
        }) else {
            return false;
        };
        // The step asked for, not the one last built: two presses within
        // a frame move two steps.
        let current = self.shown_step(deck).min(count.saturating_sub(1));
        let rtl = crate::i18n::rtl();
        let target = match delta {
            Some(delta) => (current as isize + if rtl { -delta } else { delta }).clamp(0, count as isize - 1) as usize,
            None if first => 0,
            None => count - 1,
        };
        if target != current {
            self.turn(deck, target, cx);
        }
        true
    }

    pub fn shown_step(&self, deck: usize) -> usize {
        self.steps.get(&deck).copied().unwrap_or(0)
    }

    fn presentation_key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        self.stop_glides();
        let stroke = &event.keystroke;
        if stroke.modifiers != Default::default() || event.is_held && stroke.key == "f5" {
            return;
        }
        if self.presenter_owner.is_some() && matches!(stroke.key.as_str(), "space" | "pageup" | "pagedown") {
            let forward = stroke.key != "pageup";
            let delta = if forward != crate::i18n::rtl() { 1 } else { -1 };
            self.step_key(Some(delta), false, cx);
            cx.stop_propagation();
        } else if self.presenter_owner.is_none()
            && (stroke.key == "f5" || (stroke.key == "f" && self.reader_takes_keys() && self.key_deck(false).is_some())) {
            let live = self.visible_mode() == Mode::Live;
            let pane = if live { &self.editor } else { &self.reader };
            if !live && !self.reader_takes_keys() { return; }
            let Some(deck) = self.key_deck(true) else { return };
            if let Some(head) = pane.page.items.iter().find_map(|item| match &item.kind {
                crate::page::ItemKind::StepHead(head) if deck == head.deck => Some(head),
                _ => None,
            }) {
                cx.emit(NoteEvent::Present(head.source.clone(), head.deck, self.shown_step(head.deck)));
                cx.stop_propagation();
            }
        }
    }

    /// Show `step` of `deck` (the presenter opens on the reader's step).
    pub fn show_step(&mut self, deck: usize, step: usize, cx: &mut Context<Self>) {
        self.turn(deck, step, cx);
    }

    /// Whether an arrow goes on through the text: → does, except in a
    /// right-to-left paragraph, where ← does (GTK moves by what is seen).
    fn forward(&self, rightwards: bool) -> bool {
        let caret = self.caret();
        let line = &self.text[self.line_start(caret)..self.line_end(caret)];
        rightwards != crate::richtext::starts_right_to_left([line])
    }

    /// The character an arrow reaches from the caret.
    fn neighbour(&self, rightwards: bool) -> usize {
        let caret = self.caret();
        let (start, end) = (self.line_start(caret), self.line_end(caret));
        let line = &self.text[start..end];
        // A line reading both ways is walked as it looks.
        if crate::bidi::needed(line) {
            let rtl = crate::richtext::starts_right_to_left([line]);
            if let Some(offset) = crate::bidi::visual_step(line, caret - start, rtl, rightwards) {
                return start + offset;
            }
            // Past the line's edge: on to the next line, or back.
            return if rightwards != rtl { self.next_boundary(end) } else { self.previous_boundary(start) };
        }
        if self.forward(rightwards) { self.next_boundary(self.caret()) } else { self.previous_boundary(self.caret()) }
    }

    fn word_neighbour(&self, rightwards: bool) -> usize {
        if self.forward(rightwards) { self.next_word(self.caret()) } else { self.previous_word(self.caret()) }
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.wide_key(crate::page::Pan::Back, cx) || self.step_key(Some(-1), false, cx) {
            return;
        }
        if !self.has_caret() {
            return;
        }
        if self.selection.is_empty() {
            self.move_to(self.neighbour(false), cx);
        } else {
            self.move_to(if self.forward(false) { self.selection.end } else { self.selection.start }, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.wide_key(crate::page::Pan::Forward, cx) || self.step_key(Some(1), false, cx) {
            return;
        }
        if !self.has_caret() {
            return;
        }
        if self.selection.is_empty() {
            self.move_to(self.neighbour(true), cx);
        } else {
            self.move_to(if self.forward(true) { self.selection.end } else { self.selection.start }, cx);
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1.0, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1.0, false, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.neighbour(false), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.neighbour(true), cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1.0, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1.0, true, cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.move_to(self.word_neighbour(false), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.move_to(self.word_neighbour(true), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.word_neighbour(false), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.word_neighbour(true), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        if self.wide_key(crate::page::Pan::Start, cx) || self.step_key(None, true, cx) {
            return;
        }
        if !self.has_caret() {
            return self.scroll_keys(f32::NEG_INFINITY, cx);
        }
        self.move_to(self.home_target(), cx);
    }

    /// Where Home goes from the caret: the line's text first (after its
    /// list marker), then its start, as GTK.
    fn home_target(&self) -> usize {
        let caret = self.caret();
        let start = self.line_start(caret);
        home_stop(caret, start, start + crate::hang::prefix(&self.text[start..self.line_end(caret)]))
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        if self.wide_key(crate::page::Pan::End, cx) || self.step_key(None, false, cx) {
            return;
        }
        if !self.has_caret() {
            return self.scroll_keys(f32::INFINITY, cx);
        }
        self.move_to(self.line_end(self.caret()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.home_target(), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.line_end(self.caret()), cx);
    }

    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return self.scroll_keys(f32::NEG_INFINITY, cx);
        }
        self.move_to(0, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return self.scroll_keys(f32::INFINITY, cx);
        }
        self.move_to(self.text.len(), cx);
    }

    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(0, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_caret() {
            return;
        }
        self.select_to(self.text.len(), cx);
    }

    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        let lines = (f32::from(self.editor.viewport.size.height) / (self.text_size() * crate::reading::line_height() as f32)).max(3.0);
        self.vertical(-lines, false, cx);
    }

    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        let lines = (f32::from(self.editor.viewport.size.height) / (self.text_size() * crate::reading::line_height() as f32)).max(3.0);
        self.vertical(lines, false, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.visible_mode() == Mode::Read {
            self.read_selection = 0..self.reader.page.text.len();
            self.sync_primary(PaneKind::Reader, cx);
            cx.notify();
            return;
        }
        self.selection = 0..self.text.len();
        self.reversed = false;
        self.sync_primary(PaneKind::Editor, cx);
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selection.is_empty() {
            let caret = self.caret();
            if caret == 0 {
                return;
            }
            let start = self.line_start(caret);
            let line = &self.text[start..self.line_end(caret)];
            // A list marker goes in one step, as GTK.
            if let Some(chars) = reze_document::editing::backspace_marker(line, self.text[start..caret].chars().count()) {
                let marker_bytes: usize = self.text[..caret].chars().rev().take(chars).map(char::len_utf8).sum();
                self.edit(caret - marker_bytes..caret, "", None, "delete", cx);
                return;
            }
            // An empty pair goes together: (|) → |.
            if let Some((before, after)) = reze_document::editing::backspace_pair(&self.text[..caret], &self.text[caret..]) {
                let back: usize = self.text[..caret].chars().rev().take(before).map(char::len_utf8).sum();
                let forward: usize = self.text[caret..].chars().take(after).map(char::len_utf8).sum();
                self.edit(caret - back..caret + forward, "", None, "delete", cx);
                return;
            }
            let previous = self.previous_boundary(caret);
            self.edit(previous..caret, "", None, "delete", cx);
        } else {
            self.replace_selection("", "delete", cx);
        }
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selection.is_empty() {
            let caret = self.caret();
            let next = self.next_boundary(caret);
            self.edit(caret..next, "", None, "delete", cx);
        } else {
            self.replace_selection("", "delete", cx);
        }
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            let caret = self.caret();
            let start = if self.selection.is_empty() { self.previous_word(caret) } else { self.selection.start };
            let end = if self.selection.is_empty() { caret } else { self.selection.end };
            self.edit(start..end, "", None, "delete", cx);
        }
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            let caret = self.caret();
            let end = if self.selection.is_empty() { self.next_word(caret) } else { self.selection.end };
            let start = if self.selection.is_empty() { caret } else { self.selection.start };
            self.edit(start..end, "", None, "delete", cx);
        }
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let caret = self.selection.start;
        let start = self.line_start(caret);
        let end = self.line_end(caret);
        let line = self.text[start..end].to_owned();
        let column = self.text[start..caret].chars().count();
        if self.selection.is_empty() {
            match reze_document::editing::enter(&line, column) {
                reze_document::editing::Enter::Insert(insert) => {
                    self.edit(caret..caret, &insert, None, "enter", cx);
                    return;
                }
                reze_document::editing::Enter::Replace { len, with } => {
                    let bytes: usize = line.chars().take(len).map(char::len_utf8).sum();
                    let at = start + with.len();
                    self.edit(start..start + bytes, &with, Some(at..at), "enter", cx);
                    return;
                }
                reze_document::editing::Enter::Default => {}
            }
        }
        self.replace_selection("\n", "enter", cx);
    }

    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        self.indent(false, cx);
    }

    fn untab(&mut self, _: &Untab, _: &mut Window, cx: &mut Context<Self>) {
        self.indent(true, cx);
    }

    fn indent(&mut self, out: bool, cx: &mut Context<Self>) {
        if !self.editable() {
            // Read: Tab and Shift+Tab move focus on, as GTK's reader.
            cx.propagate();
            return;
        }
        let start = self.line_start(self.selection.start);
        let end = self.line_end(self.selection.end);
        let before = self.text[..start].to_owned();
        let lines = self.text[start..end].to_owned();
        let after = self.text[end..].to_owned();
        let selection = (self.text[start..self.selection.start].chars().count(), self.text[start..self.selection.end].chars().count());
        match reze_document::editing::indent_lines(&before, &lines, &after, selection, out) {
            Some(edit) => {
                // `Edit` offsets are characters within the block.
                let to_bytes = |text: &str, chars: usize| text.char_indices().nth(chars).map_or(text.len(), |(at, _)| at);
                let s = start + to_bytes(&lines, edit.start);
                let e = start + to_bytes(&lines, edit.end);
                let mut next = self.text.clone();
                next.replace_range(s..e, &edit.text);
                let new_block = &next[start..];
                let sel = (start + to_bytes(new_block, edit.select.0), start + to_bytes(new_block, edit.select.1));
                self.edit(s..e, &edit.text, Some(sel.0..sel.1), "indent", cx);
            }
            None if !out => self.replace_selection("    ", "type", cx),
            None => {}
        }
    }

    /// Copy what is selected, for Ctrl+C pressed outside the note; false
    /// when nothing is.
    pub fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let selected = if self.visible_mode() == Mode::Read { &self.read_selection } else { &self.selection };
        if selected.is_empty() {
            return false;
        }
        self.copy(&Copy, window, cx);
        true
    }

    pub(crate) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = if self.visible_mode() == Mode::Read {
            let range = ordered(self.read_selection.clone());
            Some(read::copied_text(&self.reader.page.text, range, &self.read_math))
        } else {
            self.text.get(self.selection.clone()).map(str::to_owned)
        };
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, action: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || self.selection.is_empty() {
            return;
        }
        self.copy(&Copy, window, cx);
        let _ = action;
        self.replace_selection("", "cut", cx);
    }

    /// GTK's paste (`editing.rs`), in its order: picture files, then a
    /// clipboard image, then words (`crate::paste` chooses). Each paste is
    /// one undo step; a YouTube card's title arrives later.
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        self.paste_item(&item, cx);
    }

    /// Paste `item` (the clipboard, or PRIMARY on a middle click) at the
    /// selection, through `crate::paste`.
    fn paste_item(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) {
        let pasted = crate::paste::choose(item, &self.text[..self.selection.start], |path| path.is_file());
        match pasted {
            None => {}
            Some(crate::paste::Pasted::Files(files)) => self.insert_files(files, cx),
            Some(crate::paste::Pasted::Image { bytes, format }) => self.paste_image(bytes, format, cx),
            Some(crate::paste::Pasted::Text(text)) => {
                // gpui offers no text/html, so no HTML to turn into Markdown.
                let insert = crate::paste::text_insert(
                    Some(&text),
                    None,
                    &self.text[self.selection.clone()],
                    &self.text[..self.selection.start],
                    crate::settings::youtube_cards(),
                    crate::settings::latex_autofix(),
                );
                match insert {
                    Some(card) if crate::paste::is_card(&card) => self.paste_card(card, cx),
                    Some(insert) => {
                        let code = reze_document::editing::in_code(&self.text[..self.selection.start]);
                        let insert = if code { insert } else { self.unembedded(insert) };
                        self.replace_selection(&insert, "paste", cx)
                    }
                    None => {}
                }
            }
        }
    }

    /// GTK's insert_image_bytes: keep a clipboard image with the note as
    /// `pasted-…` and put its picture in as a paragraph of its own.
    fn paste_image(&mut self, bytes: Vec<u8>, format: gpui::ImageFormat, cx: &mut Context<Self>) {
        let stored = match crate::paste::image_file(bytes, format) {
            Some((bytes, extension)) => self.store_bytes(&bytes, extension, "pasted"),
            None => Err(anyhow::anyhow!(crate::i18n::tr("This kind of image can't be read."))),
        };
        match stored {
            Ok(target) => self.insert_block(&format!("![{}]({target})", crate::i18n::tr("Image")), cx),
            Err(error) => cx.emit(NoteEvent::Notify(crate::i18n::trf("Could not save the image. {error}", &[("error", &error.to_string())]), None)),
        }
    }

    /// A pasted YouTube card goes in as a block of its own, like a picture
    /// (GTK); its title is then fetched from YouTube on a worker and put in
    /// if the card is still there unchanged. Offline, the generic title
    /// stays. With web previews off nothing is fetched (GTK fetches anyway).
    fn paste_card(&mut self, card: String, cx: &mut Context<Self>) {
        let from = self.selection.start;
        self.insert_block(&card, cx);
        if !crate::youtube::web_previews() {
            return;
        }
        // The block may open with up to two newlines before the card.
        let Some(at) = self.text.get(from..).and_then(|rest| rest.find(&card)).map(|found| from + found) else { return };
        let Some(url) = crate::paste::card_url(&card).map(str::to_owned) else { return };
        let revision = self.revision;
        cx.spawn(async move |this, cx| {
            let title = cx.background_executor().spawn(async move { crate::paste::fetch_title(&url) }).await;
            let Some(title) = title else { return };
            let _ = this.update(cx, |view, cx| view.retitle_card(at, &card, &title, revision, cx));
        })
        .detach();
    }

    /// Put `title` in the card pasted at `at` when the note was at
    /// `revision`. Untouched since, it joins the paste's undo step;
    /// otherwise it is a step of its own. The caret and view stay put.
    fn retitle_card(&mut self, at: usize, card: &str, title: &str, revision: u64, cx: &mut Context<Self>) {
        let Some(titled) = crate::paste::titled_card(card, title) else { return };
        let Some(at) = crate::paste::card_at(&self.text, at, card) else { return };
        if self.revision != revision {
            self.undo.push(self.text.clone(), self.selection.clone());
            self.redo.clear();
            self.last_edit = None;
        }
        self.text.replace_range(at..at + card.len(), &titled);
        let shift = |offset: usize| crate::paste::shift(offset, at, card.len(), titled.len());
        self.selection = shift(self.selection.start)..shift(self.selection.end);
        self.marked = self.marked.take().map(|marked| shift(marked.start)..shift(marked.end));
        self.revision += 1;
        self.refresh_find();
        self.schedule_autosave(cx);
        cx.emit(NoteEvent::Edited);
        cx.notify();
    }

    fn undo_action(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.undo(cx);
    }

    fn redo_action(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.redo(cx);
    }

    fn toggle(&mut self, marker: &str, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let change = crate::edit_keys::toggle_marker(&self.text, self.selection.clone(), marker);
        self.edit(change.range, &change.text, Some(change.select), "format", cx);
    }

    /// Ctrl+Shift+M: inline maths, as GTK's `toggle("$")`.
    fn inline_math(&mut self, _: &InlineMath, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle("$", cx);
    }

    fn paste_plain_action(&mut self, _: &PastePlain, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_plain(cx);
    }

    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle("**", cx);
    }

    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle("*", cx);
    }

    fn inline_code(&mut self, _: &InlineCode, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle("`", cx);
    }

    fn strike(&mut self, _: &Strikethrough, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle("~~", cx);
    }

    fn link(&mut self, _: &InsertLink, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_link(cx);
    }

    fn toggle_link(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let to_char = |text: &str, byte: usize| text[..byte].chars().count();
        let edit = reze_document::editing::make_link(&self.text, to_char(&self.text, self.selection.start), to_char(&self.text, self.selection.end));
        let byte = |chars: usize, text: &str| text.char_indices().nth(chars).map_or(text.len(), |(at, _)| at);
        let s = byte(edit.start, &self.text);
        let e = byte(edit.end, &self.text);
        let mut next = self.text.clone();
        next.replace_range(s..e, &edit.text);
        let sel = byte(edit.select.0, &next)..byte(edit.select.1, &next);
        self.edit(s..e, &edit.text, Some(sel), "format", cx);
    }

    fn heading(&mut self, level: usize, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let change = crate::edit_keys::heading_lines(&self.text, self.selection.clone(), level);
        self.edit(change.range, &change.text, Some(change.select), "format", cx);
    }

    /// Ctrl+1…6, the tab-number keys: while writing they set the heading
    /// level (GTK's `tabs.rs` routes "tab" to `editing::heading`); in Read
    /// they go on to the workspace and switch tabs.
    fn tab_heading(&mut self, level: usize, cx: &mut Context<Self>) {
        // On a Mac ⌘1…9 always pick a tab, as in browsers; headings are ⌃⌘1…6.
        if self.editable() && !cfg!(target_os = "macos") {
            self.heading(level, cx);
        } else {
            cx.propagate();
        }
    }

    fn heading_1(&mut self, _: &Heading1, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(1, cx);
    }
    fn heading_2(&mut self, _: &Heading2, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(2, cx);
    }
    fn heading_3(&mut self, _: &Heading3, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(3, cx);
    }
    fn heading_4(&mut self, _: &Heading4, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(4, cx);
    }
    fn heading_5(&mut self, _: &Heading5, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(5, cx);
    }
    fn heading_6(&mut self, _: &Heading6, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(6, cx);
    }
    fn paragraph_action(&mut self, _: &Paragraph, _: &mut Window, cx: &mut Context<Self>) {
        self.heading(0, cx);
    }

    fn toggle_task(&mut self, _: &ToggleTask, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        // Ctrl+Enter on a link follows it, as GTK's editor does.
        if let Some(href) = crate::edit_keys::link_at_caret(&self.text, self.caret()) {
            cx.emit(NoteEvent::OpenLink(href));
            return;
        }
        let start = self.line_start(self.caret());
        let end = self.line_end(self.caret());
        let line = reze_document::editing::toggle_task(&self.text[start..end]);
        let caret = (self.caret() + line.len()).saturating_sub(end - start).max(start);
        self.edit(start..end, &line, Some(caret..caret), "format", cx);
    }

    /// A plain click on a task's box in Read (Split's reader too) or Live
    /// ticks or unticks it: one undoable edit of the note (GTK `tick_task`
    /// and `tick_task_at`). Read stays read-only otherwise, and the caret,
    /// selection and scroll stay put, so Live does not open the task's line.
    fn tick_task_at(&mut self, kind: PaneKind, at: Point<f32>, cx: &mut Context<Self>) -> bool {
        let read = kind == PaneKind::Reader;
        if !read && self.visible_mode() != Mode::Live {
            return false;
        }
        let pane = self.pane(kind);
        let Some((offset, done)) = pane.layout.task_at(&pane.page, at, read) else { return false };
        let offset = self.clamp(offset);
        let (start, end) = (self.line_start(offset), self.line_end(offset));
        let Some(line) = ticked_line(&self.text[start..end], done) else { return false };
        let (selection, reversed) = (self.selection.clone(), self.reversed);
        let (scroll, target) = (self.editor.scroll, self.editor.scroll_target);
        self.edit(start..end, &line, Some(selection), "task", cx);
        // `edit` keeps an editor caret in view; a tick is not a caret move.
        self.reversed = reversed;
        self.editor.scroll = scroll;
        self.editor.scroll_target = target;
        true
    }

    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        // GTK's round steps (110, 125, 150 %…), not ±10 %.
        self.glide_zoom(crate::zoom::step(self.zoom_target(), 1), cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.glide_zoom(crate::zoom::step(self.zoom_target(), -1), cx);
    }

    fn zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.glide_zoom(1.0, cx);
    }

    fn visible_mode(&self) -> Mode {
        self.mode.visible(self.split_available)
    }

    /// Scroll the active pane so `offset` (a source offset) is near the top.
    pub fn reveal_source_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        // A jump outranks a place still waiting for its layout.
        self.editor.place = None;
        self.reader.place = None;
        match self.visible_mode() {
            Mode::Read => {
                // Read's items keep their source blocks in order: find the
                // heading by its text instead.
                let heading = self.text[offset..self.line_end(offset)].trim_start_matches('#').trim().to_owned();
                let pane = &mut self.reader;
                if let Some(index) = pane.page.items.iter().position(|item| pane.page.text.get(item.source.clone()).is_some_and(|t| t.trim() == heading)) {
                    if let Some(placed) = pane.layout.items.get(index) {
                        pane.scroll_target = Some((placed.y - 12.0).max(0.0));
                    }
                }
            }
            _ => {
                self.move_to(offset, cx);
                if self.editor.unshaped_at(offset) {
                    self.reveal_later = Some(near::Reveal::Line(offset));
                }
                let (_, y, _) = self.editor.layout.caret(&self.editor.page, offset);
                self.editor.scroll_target = Some((y - 12.0).max(0.0));
            }
        }
        cx.notify();
    }

    /// Scroll to a heading or `^block` of this note (a link's `#fragment`),
    /// as GTK's open_heading; waits for the page when it is not laid out yet.
    pub fn open_heading(&mut self, fragment: &str, cx: &mut Context<Self>) {
        let fragment = fragment.trim().to_owned();
        if fragment.is_empty() {
            return;
        }
        let Some(offset) = crate::links::heading_offset(&self.text, &fragment) else {
            let message = if fragment.starts_with('^') { "Linked block not found." } else { "Linked heading not found." };
            cx.emit(NoteEvent::Notify(crate::i18n::tr(message).to_owned(), None));
            return;
        };
        self.jump_to_offset(offset, cx);
    }

    /// Scroll to the block at `offset` of the Markdown (a heading from a
    /// link or the Contents outline). A target inside a closed `<details>`
    /// or a folded callout opens that section first (GTK's
    /// `reveal_sections`); Read is built again before it scrolls.
    pub fn jump_to_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = offset.min(self.text.len());
        if !self.text.is_char_boundary(offset) {
            return;
        }
        let blocks = self.reader.parsed.blocks(self.revision, &self.text);
        let opened = read::block_at(blocks, offset).is_some_and(|target| read::reveal_sections(blocks, target, std::rc::Rc::make_mut(&mut self.toggled)));
        if opened {
            self.reader.built = None;
            cx.notify();
        }
        self.reveal_offset_when_laid_out(offset, 0, cx);
    }

    /// Where the reader is: the Markdown offset at the top of the shown
    /// pane, `0` at the very top, `None` before it is laid out (for GTK's
    /// "Continue from the last reading position", `crate::positions`).
    pub fn reading_offset(&self) -> Option<usize> {
        let pane = if self.visible_mode() == Mode::Read { &self.reader } else { &self.editor };
        if let Some(place) = pane.place {
            return Some(place);
        }
        if pane.layout.items.is_empty() {
            return None;
        }
        if let Some((offset, scroll, revision)) = pane.carried {
            if revision == self.revision && (pane.scroll - scroll).abs() < 1.0 {
                return Some(offset);
            }
        }
        if pane.scroll <= 24.0 {
            return Some(0);
        }
        // What is read at the top: a block showing only its bottom margin,
        // or a blank line, belongs to what was scrolled past.
        let y = pane.scroll + 32.0;
        Some(if self.visible_mode() == Mode::Read {
            pane.layout.items.iter().zip(&pane.page.items)
                .filter(|(placed, _)| placed.y + placed.height > y)
                .find_map(|(_, item)| item.anchor)
                .unwrap_or_else(|| self.visible_source().start)
        } else {
            let at = pane.layout.offset_at(&pane.page, gpui::point(0.0, y)).min(self.text.len());
            let rest = self.text.get(at..).unwrap_or_default();
            at + (rest.len() - rest.trim_start().len())
        })
    }

    /// The offset just under the top of the shown pane, for the Contents
    /// outline's section mark (GTK's `follow`, 32 px down).
    pub fn section_top(&self) -> usize {
        let reading = self.visible_mode() == Mode::Read;
        let pane = if reading { &self.reader } else { &self.editor };
        if pane.layout.items.is_empty() {
            return 0;
        }
        let y = pane.scroll + 32.0;
        if reading {
            pane.layout.items.iter().zip(&pane.page.items).filter(|(placed, _)| placed.y <= y).filter_map(|(_, item)| item.anchor).max().unwrap_or(0)
        } else {
            pane.layout.offset_at(&pane.page, gpui::point(0.0, y)).min(self.text.len())
        }
    }

    /// Put a reading place at the top of the shown page when it is next
    /// laid out, without moving the caret (GTK's `reader.jump`).
    pub fn reveal_place(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = offset.min(self.text.len());
        if !self.text.is_char_boundary(offset) {
            return;
        }
        let mode = self.visible_mode();
        if mode != Mode::Read {
            self.editor.place = Some(offset);
        }
        if matches!(mode, Mode::Read | Mode::Split) {
            self.reader.place = Some(offset);
        }
        cx.notify();
    }

    fn reveal_offset_when_laid_out(&mut self, offset: usize, tries: u32, cx: &mut Context<Self>) {
        let pane = if self.visible_mode() == Mode::Read { &self.reader } else { &self.editor };
        // Wait for a first layout, or for a page being built again.
        if (pane.layout.items.is_empty() || pane.built.is_none()) && tries < 40 {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let _ = this.update(cx, |view, cx| view.reveal_offset_when_laid_out(offset, tries + 1, cx));
            })
            .detach();
            return;
        }
        if self.visible_mode() == Mode::Read {
            // Read's items know where their blocks start in the Markdown.
            let pane = &mut self.reader;
            let index = pane.page.items.iter().enumerate().filter(|(_, item)| item.anchor.is_some_and(|at| at <= offset)).max_by_key(|(_, item)| item.anchor).map(|(index, _)| index);
            // A jump into a folded code block opens it (GTK's `reveal_code`).
            let folded = index.and_then(|index| match &pane.page.items[index].kind {
                crate::page::ItemKind::CodeHead(head) if !head.open => Some(head.number),
                _ => None,
            });
            if let Some(number) = folded.filter(|_| tries < 40) {
                // Flipping the toggle of a closed block opens it.
                let key = read::CODE_TOGGLE + number;
                let toggled = std::rc::Rc::make_mut(&mut self.toggled);
                if !toggled.remove(&key) {
                    toggled.insert(key);
                }
                self.reader.built = None;
                cx.notify();
                self.reveal_offset_when_laid_out(offset, tries + 1, cx);
                return;
            }
            if let Some(placed) = index.and_then(|index| pane.layout.items.get(index)) {
                pane.scroll_target = Some((placed.y - 12.0).max(0.0));
                cx.notify();
                return;
            }
        }
        let line = self.line_start(offset);
        self.reveal_source_offset(line, cx);
    }

    // ---- UTF-16 for the platform's input methods ---------------------------

    fn to_utf16(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].encode_utf16().count()
    }

    fn from_utf16(&self, units: usize) -> usize {
        let mut count = 0;
        for (at, ch) in self.text.char_indices() {
            if count >= units {
                return at;
            }
            count += ch.len_utf16();
        }
        self.text.len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.from_utf16(range.start)..self.from_utf16(range.end)
    }
}

fn ordered(range: Range<usize>) -> Range<usize> {
    range.start.min(range.end)..range.start.max(range.end)
}

/// `REZE_DEBUG_EDIT`: print how long each build and layout took.
fn debug_edit() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("REZE_DEBUG_EDIT").is_some());
    *ON
}

/// Fold or unfold section `key`.
fn flip(toggled: &mut std::rc::Rc<std::collections::HashSet<usize>>, key: usize) {
    let toggled = std::rc::Rc::make_mut(toggled);
    if !toggled.remove(&key) {
        toggled.insert(key);
    }
}

#[test]
fn a_fold_flips_without_touching_a_build_in_hand() {
    let mut toggled = std::rc::Rc::default();
    flip(&mut toggled, 3);
    let held = toggled.clone();
    flip(&mut toggled, 3);
    assert!(toggled.is_empty() && held.contains(&3));
}

impl EntityInputHandler for NoteView {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selection), reversed: self.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || !self.has_caret() {
            return;
        }
        let range = range.map(|r| self.range_from_utf16(&r)).or(self.marked.clone()).unwrap_or(self.selection.clone());
        // Typed pairs: ( → (|), and stepping over a typed closer.
        let mut chars = text.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            // An opener typed over a selection wraps it, the text staying
            // selected (GTK typed_char): `*` twice makes `**bold**`.
            if !range.is_empty() && self.marked.is_none() && crate::settings::auto_pair() {
                if let Some((wrapped, inner)) = self.text.get(range.clone()).and_then(|inner| crate::select::wrap_pair(ch, inner)) {
                    let start = range.start;
                    self.edit(range, &wrapped, Some(start + inner.start..start + inner.end), "wrap", cx);
                    return;
                }
            }
            if range.is_empty() && self.marked.is_none() && crate::settings::auto_pair() {
                let (before, after) = (&self.text[..range.start], &self.text[range.start..]);
                if let Some(pair) = reze_document::editing::type_pair(ch, before, after) {
                    let back: usize = before.chars().rev().take(pair.delete_before).map(char::len_utf8).sum();
                    let forward: usize = after.chars().take(pair.delete_after).map(char::len_utf8).sum();
                    let start = range.start - back;
                    let caret = start + pair.insert.chars().take(pair.caret).map(char::len_utf8).sum::<usize>();
                    self.edit(start..range.start + forward, &pair.insert, Some(caret..caret), "type", cx);
                    self.caret_menu_typed(text, cx);
                    return;
                }
            }
        }
        self.edit(range, text, None, "type", cx);
        self.caret_menu_typed(text, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || !self.has_caret() {
            return;
        }
        let range = range.map(|r| self.range_from_utf16(&r)).or(self.marked.clone()).unwrap_or(self.selection.clone());
        self.text.replace_range(range.clone(), text);
        self.revision += 1;
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let start16 = self.to_utf16(range.start);
        self.selection = selected
            .map(|s| self.range_from_utf16(&(start16 + s.start..start16 + s.end)))
            .unwrap_or(range.start + text.len()..range.start + text.len());
        self.reversed = false;
        cx.emit(NoteEvent::Edited);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range);
        let pane = &self.editor;
        let (x, y, h) = pane.layout.caret(&pane.page, range.start);
        let origin = point(pane.origin.x + px(x), pane.origin.y + px(y - pane.scroll));
        Some(Bounds::new(origin, size(px(2.0), px(h))))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let offset = self.offset_for(PaneKind::Editor, at);
        Some(self.to_utf16(offset))
    }
}

/// Which deck Left, Right, Home and End turn: the reader's (hovered, last
/// used or on screen), or in Live the card last clicked, which holds the
/// keys until the caret moves (GTK's focused card).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeckKeys {
    Reader,
    Focused,
}

fn deck_keys(mode: Mode, reader_takes_keys: bool, deck_focused: bool) -> Option<DeckKeys> {
    if reader_takes_keys {
        Some(DeckKeys::Reader)
    } else {
        (mode == Mode::Live && deck_focused).then_some(DeckKeys::Focused)
    }
}

#[test]
fn deck_keys_go_to_the_reader_or_the_clicked_live_card() {
    assert_eq!(deck_keys(Mode::Read, true, false), Some(DeckKeys::Reader));
    assert_eq!(deck_keys(Mode::Split, true, false), Some(DeckKeys::Reader));
    assert_eq!(deck_keys(Mode::Split, false, true), None);
    assert_eq!(deck_keys(Mode::Live, false, true), Some(DeckKeys::Focused));
    assert_eq!(deck_keys(Mode::Live, false, false), None);
    assert_eq!(deck_keys(Mode::Source, false, true), None);
}

impl Focusable for NoteView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Space above the page's first line and below its last.
pub const TOP_PAD: f32 = 36.0;

impl Render for NoteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.want_turn) {
            self.turn_to_match(cx);
        }
        if self.zoom_blur.is_none() {
            let focus = self.focus.clone();
            self.zoom_blur = Some(cx.on_focus_out(&focus, window, |view, _, _, _| view.zoom_key = false));
        }
        if self.hidden {
            // In front again: keep what it shows; the pane its mode hides
            // may still go after a while.
            self.hidden = false;
            self._release = None;
            if self.visible_mode() != Mode::Split {
                self.schedule_release(cx);
            }
        }
        self.split_available = Mode::split_fits(window.viewport_size().width.into(), crate::theme::text_scale() as f32);
        self.schedule_proofread(cx);
        // Smooth scrolling toward a target (outline jumps), Expressive motion.
        for kind in [PaneKind::Editor, PaneKind::Reader] {
            let pane = self.pane_mut(kind);
            if let Some(target) = pane.scroll_target {
                let now = Instant::now();
                let elapsed = pane.scroll_frame.replace(now).map_or(1.0 / 60.0, |at| now.duration_since(at).as_secs_f32());
                let next = if crate::theme::expressive() { crate::motion::scroll_step(pane.scroll, target, elapsed) } else { target };
                if (next - target).abs() < 0.5 {
                    pane.scroll = target;
                    pane.scroll_target = None;
                    pane.scroll_frame = None;
                } else {
                    pane.scroll = next;
                    window.request_animation_frame();
                }
            }
        }
        self.tick_glides(window);
        self.tick_auto_scroll(window, cx);
        let palette = self.palette.clone();
        let entity = cx.entity();
        let over = self.over;
        let over_bar = (self.editor.scrolling.over_bar(), self.reader.scrolling.over_bar());
        // Built only while a screen reader is listening.
        let spoken = window.is_a11y_active().then(|| {
            let (from, to) = (self.selection.start, self.selection.end);
            let editor = crate::a11y::Spoken::new(&self.text, if self.reversed { to } else { from }, self.caret());
            let read = crate::a11y::Spoken::new(&self.reader.page.text, self.read_selection.start, self.read_selection.end);
            (crate::a11y::excerpt(&self.text), crate::a11y::excerpt(&self.reader.page.text), editor, read)
        });
        let reading = self.visible_mode() == Mode::Read;
        let pane = |kind: PaneKind, cx: &mut Context<Self>| {
            let on_bar = if kind == PaneKind::Editor { over_bar.0 } else { over_bar.1 };
            gpui::div()
                .id(if kind == PaneKind::Editor { "note-editor-pane" } else { "note-reader-pane" })
                .role(if kind == PaneKind::Editor { gpui::Role::MultilineTextInput } else { gpui::Role::Document })
                .aria_label(crate::i18n::tr(if kind == PaneKind::Editor { "Editing" } else { "Read" }))
                .when_some(spoken.as_ref(), |d, (note, page, editor, read)| {
                    let (value, lines) = if kind == PaneKind::Editor { (note, editor) } else { (page, read) };
                    d.aria_value(value.clone()).text_lines(lines.clone())
                })
                // The note holds the keys; this is what it is typing into.
                .when((kind == PaneKind::Editor) != reading, |d| d.aria_active_descendant())
                // Leaving the pane (or typing) ends a link's hover preview.
                .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                    // Whichever side the pointer is in leads Split's scroll.
                    if *hovered {
                        view.reader_leads = kind == PaneKind::Reader;
                    }
                    if !*hovered {
                        view.hide_link_preview(cx);
                    }
                }))
                .flex_1()
                .h_full()
                .min_w(px(0.0))
                // Any button's press ends a touchpad glide (GTK), before a
                // middle-button pan or anything else claims it.
                .capture_any_mouse_down(cx.listener(|view, _: &MouseDownEvent, _, _| view.stop_glides()))
                .cursor(if on_bar {
                    CursorStyle::Arrow
                } else if over.0 == kind {
                    over.1.cursor(kind == PaneKind::Reader)
                } else {
                    CursorStyle::IBeam
                })
                .on_mouse_down(MouseButton::Left, cx.listener(move |view, event, window, cx| view.mouse_down(kind, event, window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |view, event, _, cx| view.right_click(kind, event, cx)))
                .when(cfg!(any(target_os = "linux", target_os = "freebsd")), |this| {
                    this.on_mouse_down(MouseButton::Middle, cx.listener(move |view, event, window, cx| view.middle_click(kind, event, window, cx)))
                })
                .on_mouse_move(cx.listener(move |view, event, window, cx| view.mouse_move(kind, event, window, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                .on_scroll(cx.listener(move |view, event, window, cx| view.scroll(kind, event, window, cx)))
                .on_pinch(cx.listener(move |view, event, _, cx| view.pinch(kind, event, cx)))
                // Before selection or paste see it: a middle-button pan or
                // a press on the horizontal scrollbar of a magnified page.
                .capture_any_mouse_down(cx.listener(move |view, event: &MouseDownEvent, _, cx| view.pan_press(kind, event, cx)))
                .child(PageElement { view: entity.clone(), kind })
        };
        // Source (and Split's source side) carries GTK's status bar.
        let status = matches!(self.visible_mode(), Mode::Source | Mode::Split).then(|| {
            // Line 0: no caret, no place to name.
            let (line, column) = if self.has_caret() { crate::source_chrome::position(&self.text, self.caret()) } else { (0, 0) };
            let typewriter = crate::settings::typewriter();
            let wrap = crate::settings::flag("sourceWrap", true);
            crate::source_chrome::status_bar(
                &palette,
                line,
                column,
                (typewriter, cx.listener(move |view: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    crate::settings::set_flag("typewriter", !typewriter);
                    view.reveal_caret();
                    cx.notify();
                })),
                (wrap, cx.listener(move |view: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    crate::settings::set_flag("sourceWrap", !wrap);
                    view.reveal_caret();
                    cx.notify();
                })),
            )
        });
        let dock = self.dock_view(window, cx);
        // The writing pane with the dock over its foot.
        let writing = |pane: gpui::AnyElement, dock: Option<gpui::AnyElement>| gpui::div().relative().flex().flex_1().h_full().min_w(px(0.0)).min_h(px(0.0)).child(pane).children(dock);
        let editor = |pane: gpui::AnyElement, status: Option<gpui::AnyElement>, dock: Option<gpui::AnyElement>| {
            gpui::div()
                .flex()
                .flex_col()
                .flex_1()
                .h_full()
                .min_w(px(0.0))
                .child(writing(pane, dock))
                .children(status)
        };
        let mut body = gpui::div().ui_row().size_full();
        match self.visible_mode() {
            Mode::Live => body = body.child(writing(pane(PaneKind::Editor, cx).into_any_element(), dock)),
            Mode::Source => body = body.child(editor(pane(PaneKind::Editor, cx).into_any_element(), status, dock)),
            Mode::Read => body = body.child(pane(PaneKind::Reader, cx)),
            Mode::Split => {
                // A hairline with a wider grab strip (GTK's Paned).
                let divider = gpui::div()
                    .id("split-divider")
                    .flex_none()
                    .w(px(7.0))
                    .h_full()
                    .flex()
                    .justify_center()
                    .cursor(CursorStyle::ResizeColumn)
                    .on_mouse_down(MouseButton::Left, cx.listener(|view: &mut Self, _: &MouseDownEvent, _, cx| {
                        view.dividing = true;
                        cx.stop_propagation();
                    }))
                    .child(gpui::div().w(px(1.0)).h_full().bg(palette.outline));
                let source = editor(pane(PaneKind::Editor, cx).into_any_element(), status, dock)
                    .flex_grow_0()
                    .flex_shrink_0()
                    .flex_basis(gpui::relative(crate::split_sync::ratio()));
                body = body
                    .child(source)
                    .child(divider)
                    .child(pane(PaneKind::Reader, cx))
                    .on_mouse_move(cx.listener(|view: &mut Self, event: &MouseMoveEvent, _, cx| view.divide(event, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(|view: &mut Self, _: &MouseUpEvent, _, cx| view.end_divide(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|view: &mut Self, _: &MouseUpEvent, _, cx| view.end_divide(cx)));
            }
        }
        gpui::div()
            // A node of its own, so a screen reader knows where focus is and
            // lets the pane inside claim it.
            .id("note-view")
            .role(gpui::Role::Group)
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_modifiers_changed(cx.listener(|view, event: &gpui::ModifiersChangedEvent, _, cx| {
                view.zoom_key = event.modifiers.control || event.modifiers.secondary(cx);
            }))
            // Any key ends a touchpad glide, as in GTK.
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                view.reader_leads = false;
                view.presentation_key(event, cx)
            }))
            // Files dropped on the note go in as GTK's drop does.
            .on_drop(cx.listener(|view, paths: &gpui::ExternalPaths, window, cx| view.drop_files(paths.paths().to_vec(), window, cx)))
            .size_full()
            // The caret menu's keys come first while it is open.
            .capture_action(cx.listener(Self::caret_menu_up))
            .capture_action(cx.listener(Self::caret_menu_down))
            .capture_action(cx.listener(Self::caret_menu_enter))
            .capture_action(cx.listener(Self::caret_menu_tab))
            .capture_action(cx.listener(Self::caret_menu_escape))
            .on_action(cx.listener(Self::menu_key))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            // Editing keys need a caret to act at.
            .when(self.has_caret() && !self.dock.focus.is_focused(window), |d| {
                d
                    .on_action(cx.listener(Self::backspace))
                    .on_action(cx.listener(Self::delete))
                    .on_action(cx.listener(Self::delete_word_left))
                    .on_action(cx.listener(Self::delete_word_right))
                    .on_action(cx.listener(Self::enter))
                    .on_action(cx.listener(Self::tab))
                    .on_action(cx.listener(Self::untab))
                    .on_action(cx.listener(Self::cut))
                    .on_action(cx.listener(Self::paste))
                    .on_action(cx.listener(Self::bold))
                    .on_action(cx.listener(Self::italic))
                    .on_action(cx.listener(Self::inline_code))
                    .on_action(cx.listener(Self::strike))
                    .on_action(cx.listener(Self::link))
                    .on_action(cx.listener(Self::heading_1))
                    .on_action(cx.listener(Self::heading_2))
                    .on_action(cx.listener(Self::heading_3))
            .on_action(cx.listener(Self::heading_4))
            .on_action(cx.listener(Self::heading_5))
            .on_action(cx.listener(Self::heading_6))
                    .on_action(cx.listener(Self::paragraph_action))
                    .on_action(cx.listener(Self::toggle_task))
                    .on_action(cx.listener(Self::inline_math))
                    .on_action(cx.listener(|view, _: &Highlight, window, cx| view.format_key(Tool::Highlight, window, cx)))
                    .on_action(cx.listener(|view, _: &NoteLink, window, cx| view.format_key(Tool::NoteLink, window, cx)))
                    .on_action(cx.listener(|view, _: &BulletList, window, cx| view.format_key(Tool::Block(reze_document::editing::Block::Bullet), window, cx)))
                    .on_action(cx.listener(|view, _: &TaskList, window, cx| view.format_key(Tool::Block(reze_document::editing::Block::Task), window, cx)))
                    .on_action(cx.listener(|view, _: &QuoteLines, window, cx| view.format_key(Tool::Block(reze_document::editing::Block::Quote), window, cx)))
                    .on_action(cx.listener(Self::paste_plain_action))
            })
            .on_action(cx.listener(Self::undo_action))
            .on_action(cx.listener(Self::redo_action))
            .on_action(cx.listener(|view, _: &Tab1, _, cx| view.tab_heading(1, cx)))
            .on_action(cx.listener(|view, _: &Tab2, _, cx| view.tab_heading(2, cx)))
            .on_action(cx.listener(|view, _: &Tab3, _, cx| view.tab_heading(3, cx)))
            .on_action(cx.listener(|view, _: &Tab4, _, cx| view.tab_heading(4, cx)))
            .on_action(cx.listener(|view, _: &Tab5, _, cx| view.tab_heading(5, cx)))
            .on_action(cx.listener(|view, _: &Tab6, _, cx| view.tab_heading(6, cx)))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_reset))
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .children(self.conflict.is_some().then(|| self.conflict_banner(cx)))
                    .child(gpui::div().flex_1().min_h(px(0.0)).child(body)),
            )
            .children(self.context_menu_view(cx))
            .children(self.caret_menu_view(window, cx))
            .children(self.link_preview_view(window, cx))
    }
}

/// A table's or picture's tool button (GTK `.media-copy`): a tonal circle
/// with a soft shadow and hairline, tinted under the pointer.
fn paint_tool(button: Bounds<Pixels>, icon: &'static str, palette: &Palette, window: &mut Window, cx: &mut App) {
    let side = f32::from(button.size.width);
    let radius = px(side / 2.0);
    let shadow = gpui::BoxShadow::new(px(0.0), px(1.0), gpui::hsla(0.0, 0.0, 0.0, 0.18)).blur_radius(px(3.0));
    window.paint_drop_shadows(button, gpui::Corners::all(radius), &[shadow]);
    let fill = if button.contains(&window.mouse_position()) {
        crate::read::mix(palette.surface_high, palette.primary, 0.2)
    } else {
        Palette::alpha(palette.surface_high, 0.94)
    };
    window.paint_quad(gpui::fill(button, fill).corner_radii(radius).border_widths(px(1.0)).border_color(Palette::alpha(palette.outline, 0.8)));
    let inset = px((side - 18.0) / 2.0);
    let glyph = Bounds::new(point(button.origin.x + inset, button.origin.y + inset), size(px(18.0), px(18.0)));
    let _ = window.paint_svg(glyph, icon.into(), None, gpui::TransformationMatrix::unit(), palette.text, cx);
}

/// GTK's error underline: a small wave from `from` to `to` at `y`.
fn paint_wave(window: &mut Window, from: Pixels, to: Pixels, y: Pixels, color: Hsla) {
    if to <= from {
        return;
    }
    let mut path = gpui::PathBuilder::stroke(px(1.1));
    path.move_to(point(from, y));
    let mut x = from;
    let mut up = true;
    while x < to {
        let next = (x + px(2.0)).min(to);
        path.line_to(point(next, if up { y - px(1.2) } else { y + px(1.2) }));
        x = next;
        up = !up;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Paints one pane: the page, selection, find highlights, caret and
/// scrollbar, and takes the platform's text input for the editor.
struct PageElement {
    view: Entity<NoteView>,
    kind: PaneKind,
}

impl Element for PageElement {
    type RequestLayoutState = ();
    /// The sliders under the charts on screen.
    type PrepaintState = Vec<gpui::AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = gpui::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Vec<gpui::AnyElement> {
        let kind = self.kind;
        self.view.update(cx, |view, _cx| {
            // GPUI enumerates displays on lookup. Keep that out of scroll frames.
            let frame = window.bounds();
            let scale = window.scale_factor();
            // A move to another monitor need not change the window's frame
            // (Wayland), so the screen is also asked again now and then.
            let stale = view.display_checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(2));
            if stale || view.display.is_none_or(|(old, factor, _)| old != frame || factor != scale) {
                view.display_checked = Some(Instant::now());
                let height = window.display(_cx).map_or(900.0, |display| f32::from(display.bounds().size.height));
                view.display = Some((frame, scale, height));
                crate::style::set_screen_height(height);
            }
            view.settle_slide(kind, window, _cx);
            view.advance_zoom_glide(window, _cx);
            view.follow_zoom(window.window_handle().window_id());
            let pane_width = f32::from(bounds.size.width);
            let presenting = view.presenter_owner.is_some();
            // A slide uses the whole screen, whatever the reading width; its
            // zoom only sizes its type.
            let share = if presenting { 0.92 } else { crate::reading::column_share() };
            // Source reflows to the magnified type, as a code editor's zoom;
            // every other page is magnified whole, as a PDF.
            let reflows = kind == PaneKind::Editor && view.visible_mode() != Mode::Live;
            let magnify = |zoom: f32| if reflows || presenting { 1.0 } else { zoom };
            // Opted in (Settings › Reading), a settled zoom below 100 %
            // lays the page out again at the wider width (GTK
            // `relayout_for_zoom`); a zoom in progress still magnifies.
            let refit = !reflows && crate::zoom::refits();
            let settled = magnify(view.zoom);
            let (column, mut limit) = zoom_geometry(pane_width, share, settled, settled, refit);
            // Source's line numbers stand left of the text, so a narrow pane
            // (Split's) gives up column width to fit them.
            let gutter = if kind == PaneKind::Editor && matches!(view.mode, Mode::Source | Mode::Split) && crate::settings::line_numbers() {
                let lines = match view.pane(kind).source_lines.len() {
                    0 => view.text.matches('\n').count() + 1,
                    lines => lines,
                };
                gutter_width(lines, view.text_size() / view.zoom * view.shown_zoom() * 0.8 * 0.92)
            } else {
                0.0
            };
            let (column, lead) = beside_gutter(pane_width, column, gutter);
            view.pane_mut(kind).wide_room = wide_room(pane_width, column, settled, refit);
            // The presenter gives pictures its own room.
            view.pane_mut(kind).picture_room = if view.presenter_owner.is_some() { 0.0 }
                else { crate::page::picture_room(f32::from(bounds.size.height) - 2.0 * TOP_PAD, settled) };
            // In 8 px steps, so a window drag plans the decks now and then.
            let step = |length: f32| (length / 8.0).floor() * 8.0;
            view.pane_mut(kind).deck_room = Some(if presenting {
                // The slide's zoom sizes its type; the slide is the screen.
                let zoom = view.zoom.max(0.01);
                crate::page::Room { pane: (pane_width / zoom, step(f32::from(bounds.size.height) - 2.0 * TOP_PAD) / zoom - 16.0), column: column / zoom, presenting: true }
            } else {
                crate::page::Room { pane: (step(pane_width), step(f32::from(bounds.size.height))), column: column / settled, presenting: false }
            });
            // A completed picture must not invalidate the entire document on
            // a drag frame. The settled layout picks up all completed jobs.
            // A slide always fits the screen: it takes its new size at the end.
            let preview = view.preview_zoom.map(|z| z / view.zoom).filter(|_| !presenting);
            let current = view.pane(kind).built.as_ref();
            if preview.is_none() || current.is_none_or(|key| key.revision != view.revision) {
                if let Some(seen) = view.prepare(kind, column, window, _cx) { view.watch_pictures(seen, _cx); }
            }
            // Read's page changed under an open search: find again in it,
            // and draw once more so the bar's count follows.
            if kind == PaneKind::Reader && view.refresh_read_find() {
                window.request_animation_frame();
            }
            if kind == PaneKind::Reader && view.want_turn {
                // Turned at the next render, which can notify.
                window.request_animation_frame();
            }
            let (column, zoomed_limit) = if preview.is_some() {
                zoom_geometry(pane_width, share, settled, magnify(view.shown_zoom()), refit)
            } else { (column, limit) };
            // A zoom in progress centres its own, magnified column.
            let (column, lead) = beside_gutter(pane_width, column, gutter);
            limit = zoomed_limit;
            // Unwrapped Source pans from its line starts to its longest
            // line's end, on the zoomed page's own scrollbar and gestures.
            let caret = view.caret();
            let pane = view.pane_mut(kind);
            let overflow = if pane.content_width > 0.0 { (pane.content_width + 8.0 - column).max(0.0) / 2.0 } else { 0.0 };
            // Keep what is on screen where it was as lines grow and shrink.
            pane.pan_x += overflow - pane.overflow;
            if overflow > 0.0 && pane.follow_x {
                let x = pane.layout.caret(&pane.page, caret).0;
                let from = overflow - pane.pan_x;
                if x < from + 8.0 {
                    pane.pan_x = overflow - (x - 24.0).max(0.0);
                } else if x > from + column - 24.0 {
                    pane.pan_x = overflow - (x - column + 24.0);
                }
            }
            pane.follow_x = false;
            pane.overflow = overflow;
            limit = limit.max(overflow);
            let pinching = view.pinch_start.is_some();
            let gesture = preview.is_some() || pinching || view.wheel_settle.is_some() || view.zoom_glide.is_some();
            let zoom = view.zoom;
            let shown_zoom = view.shown_zoom();
            let pane = view.pane_mut(kind);
            let height = f32::from(bounds.size.height) - 2.0 * TOP_PAD;
            if let Some(ratio) = preview {
                if pane.preview.as_ref().is_none_or(|old| old.ratio != ratio || old.layout.width != column) {
                    // Without a pointer, GTK's focus: the top, else 35 % down.
                    let centre = pane.zoom_focus.or(pane.zoom_hold.map(|(_, at)| at))
                        .unwrap_or(if pane.scroll < 1.0 { -TOP_PAD } else { height * 0.35 });
                    // The same spot keeps its point; a new one takes what is
                    // on screen there now.
                    let held = match pane.zoom_hold {
                        Some((held, at)) if (at - centre).abs() < 0.5 => Some(held),
                        _ => match &pane.preview {
                            Some(old) => hold_at(&old.layout, old.first_item, old.scroll + centre, zoom * old.ratio),
                            None => hold_at(&pane.layout, 0, pane.scroll + centre, zoom),
                        },
                    };
                    pane.zoom_hold = held.map(|held| (held, centre));
                    let room = pane.wide_room * ratio;
                    pane.preview = held.and_then(|held| {
                        crate::zoom_preview::Preview::build(&pane.page, &pane.layout, held, zoom, centre, height, column, room, ratio, window)
                    });
                }
            } else {
                pane.preview = None;
            }
            // The settled page follows the held point too: nothing moves on
            // release, and a scroll mid-gesture starts from what is shown.
            if let Some((held, centre)) = pane.zoom_hold {
                if let Some(item) = pane.layout.items.get(held.item) {
                    pane.scroll = (held.place(item.y, item.height, zoom) - centre).max(0.0);
                }
            }
            if !gesture {
                pane.zoom_focus = None;
                pane.zoom_hold = None;
            }
            let shown = magnify(shown_zoom);
            let zoomed = pane.painted_zoom.filter(|old| (old - shown).abs() > 1e-4);
            if let Some(old) = zoomed {
                if crate::reading::centered() {
                    pane.pan_x = 0.0;
                } else {
                    pane.pan_x = pan_after_zoom(pane_width, column, limit, old, shown, pane.pan_x, pane.zoom_anchor_x);
                }
            } else if limit > 0.0 && pane.pan_limit <= 0.0 && !crate::reading::centered() {
                // Unlocked, a page that has just grown wider than the pane
                // (opened magnified, or the pane narrowed) starts at its
                // line starts (GTK `size_allocate`, `line_starts_pan`).
                pane.pan_x = line_starts_pan(limit);
            }
            pane.painted_zoom = Some(shown);
            if overflow == 0.0 && pane.content_width > 0.0 {
                pane.pan_x = 0.0;
            }
            if preview.is_none() && !pinching { pane.zoom_anchor_x = None; }
            // Centre lock: a magnified page stays put, with no sideways
            // scrolling or bar (as on Android).
            let limit = if crate::reading::centered() { 0.0 } else { limit };
            pane.pan_x = pane.pan_x.clamp(-limit, limit);
            pane.pan_limit = limit;
            let left = bounds.origin.x + px(lead - overflow + pane.pan_x);
            pane.origin = point(left, bounds.origin.y + px(TOP_PAD));
            // The dock is laid out to the pane's width.
            if kind == PaneKind::Editor && pane.viewport.size.width != bounds.size.width {
                let view = _cx.entity();
                window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
            }
            pane.viewport = bounds;
            pane.scroll = pane.scroll.clamp(0.0, pane.max_scroll());
            if kind == PaneKind::Reader && view.visible_mode() == Mode::Split && preview.is_none() {
                view.align_split();
            }
            if preview.is_none() {
                view.make_near(kind, f32::from(bounds.size.height), window, _cx);
                let pane = view.pane_mut(kind);
                pane.update_details(kind, scale, _cx);
            }
            view.bar_follow(kind, _cx);
        });
        if kind != PaneKind::Reader {
            return Vec::new();
        }
        let rows = self.view.update(cx, |view, cx| view.chart_rows(bounds, cx));
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            rows.into_iter().map(|(mut row, at)| {
                row.layout_as_root(at.size.map(gpui::AvailableSpace::Definite), window, cx);
                row.prepaint_at(at.origin, window, cx);
                row
            }).collect()
        })
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), rows: &mut Vec<gpui::AnyElement>, window: &mut Window, cx: &mut App) {
        let kind = self.kind;
        // A pan or horizontal scrollbar drag follows the pointer anywhere
        // in the window until the button is let go.
        if self.view.read(cx).pane(kind).pan_drag.is_some() {
            let (moved, released) = (self.view.downgrade(), self.view.downgrade());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Bubble {
                    let _ = moved.update(cx, |view, cx| view.pan_drag_move(kind, event, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Bubble {
                    let _ = released.update(cx, |view, cx| view.pan_drag_end(kind, cx));
                }
            });
        }
        let focused = self.view.read(cx).focus.is_focused(window);
        if kind == PaneKind::Editor {
            let focus = self.view.read(cx).focus.clone();
            window.handle_input(&focus, ElementInputHandler::new(bounds, self.view.clone()), cx);
        }
        let weak = self.view.downgrade();
        self.view.update(cx, |view, cx| {
        let pane = view.pane(kind);
        let palette = &view.palette;
        let (page, layout, scroll) = match &pane.preview {
            Some(preview) => (&preview.page, &preview.layout, preview.scroll),
            None => (&pane.page, &pane.layout, pane.scroll),
        };
        let origin = point(pane.origin.x, pane.origin.y - px(scroll));
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if let Some(layer) = &palette.artwork.reader { layer.paint(bounds, palette.surface, window); }
            // Round a slide's card the page is plain.
            if let Some(pattern) = palette.pattern.as_ref().filter(|_| view.presenter_owner.is_none()) {
                paint_pattern(pattern, bounds, 0.0, window);
            }
            // The items on screen: all that marks need to look at.
            let top = f32::from(bounds.top() - origin.y);
            let shown = layout.visible_items(top, top + f32::from(bounds.size.height));
            // GTK's active-line wash in Source, across the whole pane.
            if kind == PaneKind::Editor && view.visible_mode() != Mode::Live && view.caret_shown && view.selection.is_empty() && pane.preview.is_none() {
                let caret = view.caret();
                let index = page.items.partition_point(|item| item.source.start <= caret);
                if let Some(placed) = index.checked_sub(1).and_then(|index| layout.items.get(index)) {
                    let line = Bounds::new(point(bounds.left(), origin.y + px(placed.y)), size(bounds.size.width, px(placed.height)));
                    window.paint_quad(gpui::fill(line, Palette::alpha(palette.primary, 0.07)));
                }
            }
            // Split marks the block being written: a soft accent wash with a
            // slim bar at its left (GTK's `draw_active_block`).
            if kind == PaneKind::Reader && view.visible_mode() == Mode::Split && view.has_caret() && pane.preview.is_none() {
                if let Some((top, end)) = view.active_block() {
                    let area = Bounds::new(point(origin.x - px(14.0), origin.y + px(top - 4.0)), size(px(layout.width + 28.0), px(end - top + 8.0)));
                    if area.bottom() >= bounds.top() && area.top() <= bounds.bottom() {
                        window.paint_quad(gpui::fill(area, Palette::alpha(palette.primary, 0.07)).corner_radii(px(10.0)));
                        let bar = Bounds::new(area.origin, size(px(3.0), area.size.height));
                        window.paint_quad(gpui::fill(bar, Palette::alpha(palette.primary, 0.75)).corner_radii(px(1.5)));
                    }
                }
            }
            // Wide blocks: the indicator of the one hovered or dragged, or
            // the one last scrolled while it lingers (index in the painted
            // layout, which while zooming is a slice of the page).
            let held = pane.wide_drag.map(|(index, ..)| index).or(pane.wide_hover);
            let indicator = held.map(|index| (index, true)).or_else(|| pane.wide_poke.map(|(index, _)| (index, false))).and_then(|(index, held)| {
                let since = pane.wide_poke.filter(|(poked, _)| *poked == index).map(|(_, at)| at.elapsed());
                let shown = crate::page::wide_indicator_opacity(held, since, crate::theme::expressive());
                let local = match &pane.preview {
                    Some(preview) => index.checked_sub(preview.first_item)?,
                    None => index,
                };
                (shown > 0.0).then_some((local, shown))
            });
            if indicator.is_some_and(|(_, shown)| shown < 1.0) {
                window.request_animation_frame();
            }
            let hover = view.code_hover.filter(|(pane_kind, ..)| *pane_kind == kind);
            let tip = hover.is_some_and(|(.., since)| since.elapsed() >= Duration::from_millis(500));
            if hover.is_some() && !tip {
                window.request_animation_frame();
            }
            let code = crate::page::CodeLook {
                copied: view.code_copied.map(|(number, _)| number),
                hover: hover.map(|(_, hit, _)| hit),
                pressed: view.code_pressed,
                tip,
                on_accent: palette.on_primary,
            };
            let wide = crate::page::WideLook { paper: palette.surface, accent: palette.primary, indicator, code };
            // Find matches, over the cards and under the text: Read's in
            // its own text.
            let marks = view.find.as_ref().and_then(|find| {
                let (ranges, current, loose) = match kind {
                    PaneKind::Reader if view.visible_mode() == Mode::Read => (&find.read.ranges, find.read.current, find.read.loose),
                    PaneKind::Editor => (&find.ranges, find.current, find.loose),
                    _ => return None,
                };
                Some(crate::read_find::Washes { ranges, current, loose, finder: find.finder.as_ref(), places: &find.places, page, layout, origin, bounds, palette })
            });
            let marks: &dyn crate::page::Marks = match &marks {
                Some(washes) => washes,
                None => &(),
            };
            crate::page::paint(page, layout, origin, bounds, window, cx, &wide, marks, |index| {
                // A drag lays out only a slice. Reuse its sharp pixels without
                // launching new raster jobs or confusing local and page indices.
                let Some(preview) = &pane.preview else {
                    return pane.details.get(&index)?.image.as_ref();
                };
                let detail = pane.details.get(&(preview.first_item + index))?;
                let crate::page::ItemKind::Figure { view: Some(figure), .. } = &page.items[index].kind else { return None };
                if figure.svg.as_ref()?.id != detail.key.0 || figure.pass != detail.key.1 { return None; }
                detail.image.as_ref()
            });
            if let Some(slide) = view.deck_slide.as_ref().filter(|_| pane.preview.is_none()) {
                slide.paint(&pane.tracks, kind, page, layout, origin, window, cx, &wide);
            }
            // GIFs painted above advance on one timer while they show.
            crate::gif::pump(window, cx);
            crate::stand_in::pump(kind as u8, window, cx);
            // Read's shown match: its table cell (and picture) marked.
            if let Some(find) = &view.find {
                if kind == PaneKind::Reader && view.visible_mode() == Mode::Read {
                    crate::read_find::paint_over(&find.read, find.finder.as_ref(), &find.places, page, layout, origin, bounds, palette, window);
                } else if let (PaneKind::Editor, Mode::Live, Some(finder)) = (kind, view.visible_mode(), &find.finder) {
                    crate::read_find::paint_live(&find.ranges, find.current, find.loose, finder, &find.places, page, layout, origin, bounds, palette, window);
                }
            }
            // The picture or table under the pointer shows its Copy button at its
            // top-right corner, as GTK's table tools.
            if let Some((_, index)) = view.hover_copy.filter(|(pane_kind, _)| *pane_kind == kind && pane.preview.is_none()) {
                let live = kind == PaneKind::Editor && view.visible_mode() == Mode::Live;
                let tool = |(x, y, side): (f32, f32, f32)| Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(side), px(side)));
                if let Some(rect) = layout.table_copy_rect(index, live).or_else(|| layout.figure_copy_rect(page, index)) {
                    paint_tool(tool(rect), "icons/ContentCopy.svg", palette, window, cx);
                }
                if let Some(rect) = layout.table_edit_rect(index).filter(|_| live) {
                    paint_tool(tool(rect), "icons/EditNote.svg", palette, window, cx);
                }
            }
            // Proofreading: GTK's red wave under misspellings, blue under grammar.
            if kind == PaneKind::Editor {
                let red: Hsla = gpui::rgb(0xed5c5c).into();
                let blue: Hsla = gpui::rgb(0x6ba8fa).into();
                for (ranges, color) in [(&view.spelling, red), (&view.grammar, blue)] {
                    for range in ranges.iter() {
                        for (x, y, w, h) in layout.range_rects_in(page, range.clone(), shown.clone()) {
                            paint_wave(window, origin.x + px(x), origin.x + px(x + w), origin.y + px(y + h - 2.0), color);
                        }
                    }
                }
            }
            // Selection.
            let selection = match kind {
                PaneKind::Editor => view.selection.clone(),
                PaneKind::Reader => ordered(view.read_selection.clone()),
            };
            if !selection.is_empty() {
                for (x, y, w, h) in layout.range_rects_in(page, selection, shown.clone()) {
                    window.paint_quad(gpui::fill(Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h))), palette.selection));
                }
            }
            // Caret.
            if kind == PaneKind::Editor && focused && pane.preview.is_none() && view.caret_shown && view.caret_visible && view.selection.is_empty() {
                let (x, y, h) = layout.caret(page, view.caret());
                let caret = Bounds::new(point(origin.x + px(x - 1.0), origin.y + px(y + h * 0.12)), size(px(2.0), px(h * 0.76)));
                window.paint_quad(gpui::fill(caret, palette.primary).corner_radii(px(1.0)));
            }
            // GTK's gutter in Source (and Split's source side): line
            // numbers and fold arrows. It stays put as unwrapped text pans
            // under it.
            if kind == PaneKind::Editor && matches!(view.mode, Mode::Source | Mode::Split) {
                let fixed = point(origin.x + px(pane.overflow - pane.pan_x), origin.y);
                if pane.overflow > 0.0 {
                    let right = fixed.x - px(4.0);
                    window.paint_quad(gpui::fill(Bounds::new(bounds.origin, size((right - bounds.left()).max(px(0.0)), bounds.size.height)), palette.surface));
                }
                paint_line_numbers(view, page, layout, fixed, bounds, window, cx);
            }
            // GTK's page scrollbar: draggable, self-hiding, with the
            // section pill while dragged (`scrolling`).
            view.paint_scrollbar(kind, bounds, window, cx);
            view.watch_pointer(kind, weak.clone(), window);
            // GTK's horizontal scrollbar while the page is wider than the pane.
            if let Some((x, thumb, _)) = hbar_geometry(f32::from(bounds.size.width), pane.pan_limit, pane.pan_x) {
                let held = pane.pan_drag.is_some_and(|drag| drag.bar);
                let bar = Bounds::new(point(bounds.left() + px(x), bounds.bottom() - px(9.0)), size(px(thumb), px(5.0)));
                window.paint_quad(gpui::fill(bar, Palette::alpha(palette.muted, if held { 0.6 } else { 0.35 })).corner_radii(px(2.5)));
            }
        });
        });
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for row in rows {
                row.paint(window, cx);
            }
        });
    }
}


const SIDE_PAD: f32 = 28.0;
/// A fold arrow's centre, left of the text (line numbers end 32 px left).
const FOLD_ARROW: f32 = 16.0;

/// Each source line's number, right-aligned in the margin left of the
/// text, the caret's line in the accent colour.
fn paint_line_numbers(view: &NoteView, page: &Page, layout: &PageLayout, origin: Point<Pixels>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let pane = &view.editor;
    // GTK's gutter: the editor's monospace face at 92% of the source text
    // (itself 80% of the reading size), the caret's line semibold in the
    // accent, the rest muted, right-aligned 32 px before the text.
    let size = view.text_size() / view.zoom * view.shown_zoom() * 0.8 * 0.92;
    let font = gpui::Font { family: crate::fonts::MONO.into(), ..gpui::font(crate::fonts::MONO) };
    let bold = gpui::Font { weight: gpui::FontWeight::SEMIBOLD, ..font.clone() };
    let caret = if view.has_caret() { view.caret() } else { usize::MAX };
    let numbers = crate::settings::line_numbers();
    let (top, bottom) = (f32::from(bounds.top()), f32::from(bounds.bottom()));
    for index in layout.visible_items(top - f32::from(origin.y), bottom - f32::from(origin.y)) {
        let item = &page.items[index];
        let start = item.source.start.min(view.text.len());
        let Ok(number) = pane.source_lines.binary_search(&start) else { continue };
        let line = number + 1;
        let placed = &layout.items[index];
        let y = placed.y;
        let h = match &placed.placed {
            crate::page::Placed::Text(lines) => lines.first().and_then(|(_, layout)| layout.lines.first()).map_or(placed.height, |row| row.height),
            _ => placed.height,
        };
        let y = f32::from(origin.y) + y;
        if y + h < top || y > bottom {
            continue;
        }
        let end = pane.source_lines.get(line).map_or(view.text.len(), |next| next - 1);
        let current = (start..=end).contains(&caret);
        if view.source_folds.as_ref().is_some_and(|folds| folds.foldable(&view.text, start)) {
            let folded = view.source_folds.as_ref().is_some_and(|folds| folds.folded(start));
            let (x, y) = (origin.x - px(FOLD_ARROW), px(y + h / 2.0));
            let mut path = gpui::PathBuilder::stroke(px(1.8));
            if folded {
                path.move_to(point(x - px(2.5), y - px(5.0)));
                path.line_to(point(x + px(2.5), y));
                path.line_to(point(x - px(2.5), y + px(5.0)));
            } else {
                path.move_to(point(x - px(5.0), y - px(2.5)));
                path.line_to(point(x, y + px(2.5)));
                path.line_to(point(x + px(5.0), y - px(2.5)));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, view.palette.muted);
            }
        }
        if !numbers {
            continue;
        }
        let color = if current { view.palette.primary } else { view.palette.muted };
        let text = SharedString::from(line.to_string());
        let run = gpui::TextRun { len: text.len(), font: if current { bold.clone() } else { font.clone() }, color, background_color: None, underline: None, strikethrough: None };
        let shaped = window.text_system().shape_line(text, px(size), &[run], None);
        let x = f32::from(origin.x) - 32.0 - f32::from(shaped.width);
        let baseline_y = y + (h - size * 1.2) / 2.0;
        let _ = shaped.paint(point(px(x), px(baseline_y)), px(size * 1.2), gpui::TextAlign::Left, None, window, cx);
    }
}

fn paint_pattern(pattern: &crate::palette::Pattern, bounds: Bounds<Pixels>, scroll: f32, window: &mut Window) {
    crate::pattern::paint(pattern, bounds, scroll, window);
}

#[allow(dead_code)]
fn _unused(_: Hsla, _: SharedString) {}

/// Keep unsaved edits that "Reload from disk" replaces, in the data
/// folder's `recovered` folder, named after the note and the time (GTK's).
fn recover_copy(path: Option<&Path>, text: &str) -> Result<PathBuf, String> {
    let folder = crate::theme::data_dir().ok_or("no data folder")?.join("recovered");
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let stem = path.and_then(Path::file_stem).map_or_else(|| crate::i18n::tr("Note").into(), |stem| stem.to_string_lossy().into_owned());
    let stamp = crate::theme::local_stamp();
    let mut target = folder.join(format!("{stem} (edits {stamp}).md"));
    let mut n = 2;
    while target.exists() {
        target = folder.join(format!("{stem} (edits {stamp} {n}).md"));
        n += 1;
    }
    std::fs::write(&target, text).map_err(|error| error.to_string())?;
    Ok(target)
}

impl NoteView {
    fn conflict_banner(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = &self.palette;
        let button = |id: &'static str, label: &'static str, primary: bool| {
            gpui::div()
                .id(id)
                .named(gpui::Role::Button, label)
                .h(px(40.0))
                .px(px(18.0))
                .ui_row()
                .items_center()
                .rounded_full()
                .flex_none()
                .bg(if primary { p.primary } else { p.secondary_container })
                .text_color(if primary { p.on_primary } else { p.on_secondary_container })
                .font_weight(gpui::FontWeight(650.0))
                .text_size(crate::theme::ui(crate::theme::LABEL))
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .child(label)
        };
        gpui::div()
            .id("conflict-banner")
            .named(gpui::Role::Alert, crate::i18n::tr("Changed on disk"))
            .aria_description(crate::i18n::tr("Another program changed this note while you were editing. Reload its version, or keep yours and save over it."))
            .live()
            .ui_row()
            .items_center()
            .gap(px(14.0))
            .mx(px(16.0))
            .mt(px(10.0))
            .px(px(18.0))
            .py(px(12.0))
            .rounded(px(20.0))
            .bg(p.primary_container)
            .text_color(p.on_primary_container)
            .child(gpui::svg().path("icons/Info.svg").size(px(22.0)).flex_none().text_color(p.on_primary_container))
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(2.0))
                    .child(gpui::div().font_weight(gpui::FontWeight(700.0)).text_size(crate::theme::ui(crate::theme::LABEL)).child(crate::i18n::tr("Changed on disk")))
                    .child(gpui::div().text_size(crate::theme::ui(crate::theme::LABEL)).child(
                        crate::i18n::tr("Another program changed this note while you were editing. Reload its version, or keep yours and save over it."),
                    )),
            )
            .child(button("conflict-keep", crate::i18n::tr("Keep mine"), false).on_click(cx.listener(|view, _: &gpui::ClickEvent, _, cx| view.keep_mine(cx))))
            .child(button("conflict-reload", crate::i18n::tr("Reload from disk"), true).on_click(cx.listener(|view, _: &gpui::ClickEvent, _, cx| view.reload_from_disk(cx))))
            .with_animation(
                "conflict-in",
                gpui::Animation::new(Duration::from_millis(crate::motion::MEDIUM)).with_easing(crate::motion::emphasized_decelerate),
                |el, delta| el.opacity(delta).mt(px(10.0 - 12.0 * (1.0 - delta))),
            )
            .into_any_element()
    }
}

fn link_target(path: &str) -> String {
    let path = path.replace('\\', "/");
    if path.contains([' ', '(', ')', '<', '>']) { format!("<{path}>") } else { path }
}

/// The page is laid out at the pane's reading width and magnified whole,
/// as a PDF (GTK's zoom surface): wrapping, maths and tables keep their
/// places at every zoom. Past the pane it pans, with enough travel to show
/// the gutter on either side; below 100% it sits smaller in the middle.
/// The shared-table command behind a right-click row that GTK binds as a
/// window action, and so shows keys for; its text view's own actions
/// (Undo, Cut, Copy, Paste, Select all) show none.
fn menu_shortcut(row: &str) -> Option<&'static str> {
    match row {
        "ctx-redo" => Some("redo"),
        "ctx-find" => Some("find"),
        "ctx-live" => Some("mode_live"),
        _ => None,
    }
}

/// The keys every app has for the clipboard and undo.
fn fixed_keys(row: &str) -> Option<String> {
    let letter = match row {
        "ctx-undo" => "Z",
        "ctx-cut" => "X",
        "ctx-copy" => "C",
        "ctx-paste" => "V",
        "ctx-select-all" => "A",
        _ => return None,
    };
    Some(format!("{}{letter}", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" }))
}

fn menu_icon(row: &str) -> Option<&'static str> {
    Some(match row {
        "ctx-spell-learn" => "Dictionary",
        "ctx-table" => "Table",
        "ctx-table-image" | "ctx-latex-image" | "ctx-insert" => "Image",
        "ctx-code" => "CodeBlock",
        "ctx-latex" => "MathOperations",
        "ctx-open-link" => "OpenLink",
        "ctx-copy-link" => "Link",
        "ctx-undo" => "Undo",
        "ctx-redo" => "Redo",
        "ctx-cut" => "ContentCut",
        "ctx-copy" => "ContentCopy",
        "ctx-paste" => "ContentPaste",
        "ctx-paste-plain" => "PastePlain",
        "ctx-select-all" => "SelectAll",
        "ctx-google" => "Search",
        "ctx-chatgpt" => "Chat",
        "ctx-find" => "MagnifyingGlass",
        "ctx-live" => "EditNote",
        "ctx-reload" => "ArrowClockwise",
        _ if row.starts_with("ctx-spell-none") => return None,
        _ if row.starts_with("ctx-spell-") => "Spell",
        _ if row.starts_with("ctx-step-") => "Step",
        "ctx-copy-Source" => "CodeBlock",
        "ctx-copy-Svg" => "Polyline",
        _ if row.starts_with("ctx-copy-") => "Image",
        _ => return None,
    })
}

#[test]
fn every_menu_row_has_an_icon() {
    let copies = [menu_icon("ctx-copy-Source"), menu_icon("ctx-copy-Svg"), menu_icon("ctx-copy-Png"), menu_icon("ctx-copy")];
    for (at, icon) in copies.iter().enumerate() {
        assert!(icon.is_some() && !copies[at + 1..].contains(icon), "each copy row has its own icon");
    }
    for row in ["ctx-copy", "ctx-reload", "ctx-spell-0", "ctx-step-3", "ctx-copy-Png", "ctx-chatgpt"] {
        assert!(menu_icon(row).is_some(), "{row}");
    }
}

#[test]
fn menu_rows_name_real_shortcuts_as_gtk_hints_them() {
    let known = |id: &str| reze_services::shortcuts::SHORTCUTS.iter().any(|shortcut| shortcut.id == id);
    for row in ["ctx-redo", "ctx-find", "ctx-live"] {
        assert!(menu_shortcut(row).is_some_and(known), "{row}");
    }
    for row in ["ctx-undo", "ctx-cut", "ctx-copy", "ctx-paste", "ctx-select-all"] {
        assert_eq!(menu_shortcut(row), None);
    }
}

/// The width `lines` line numbers take left of the text at `size`: the gap
/// to the text, the digits of the monospace face, and a little air.
fn gutter_width(lines: usize, size: f32) -> f32 {
    32.0 + lines.to_string().len() as f32 * size * 0.62 + 6.0
}

/// The column and its left margin in a pane `width` wide: centred, unless
/// that leaves less than `gutter` on the left.
fn beside_gutter(width: f32, column: f32, gutter: f32) -> (f32, f32) {
    let lead = (width - column) / 2.0;
    // No numbers to fit: a magnified column wider than the pane stays so.
    if gutter <= 0.0 || lead >= gutter {
        return (column, lead);
    }
    (column.min(width - gutter - SIDE_PAD).max(120.0), gutter)
}

#[test]
fn a_narrow_pane_keeps_the_line_numbers_whole() {
    let gutter = gutter_width(364, 18.0);
    let (column, lead) = beside_gutter(600.0, 540.0, gutter);
    assert_eq!(lead, gutter);
    assert!(lead + column <= 600.0);
    assert_eq!(beside_gutter(1600.0, 900.0, gutter), (900.0, 350.0));
    // Zoomed past the pane, as a PDF: the same width, off both sides.
    assert_eq!(beside_gutter(600.0, 900.0, 0.0), (900.0, -150.0));
}

fn column_geometry(width: f32, share: f32, zoom: f32) -> (f32, f32) {
    let available = (width - 2.0 * SIDE_PAD).max(120.0);
    // GTK `set_reading_margins`: the share of the pane less a 16 px gutter
    // each side and the scrollbar's 16 px, never narrower than 240 px.
    let base = ((width - 48.0) * share).max(240.0).min(available).max(120.0);
    let column = base * zoom;
    (column, (column - available).max(0.0) / 2.0)
}

#[test]
fn the_column_grows_with_the_zoom_so_lines_wrap_alike() {
    for width in [500.0, 900.0, 1600.0] {
        let base = column_geometry(width, 0.9, 1.0).0;
        for zoom in [1.25, 1.72] {
            assert!((column_geometry(width, 0.9, zoom).0 / zoom - base).abs() < 0.01);
        }
    }
}

/// The page point at `y` of `layout`, whose first item is the page's `first`.
fn hold_at(layout: &PageLayout, first: usize, y: f32, zoom: f32) -> Option<crate::zoom::Held> {
    let index = layout.item_at(y)?;
    let item = layout.items.get(index)?;
    Some(crate::zoom::Held::take(first + index, item.y, item.height, y, zoom))
}

/// The column (and its sideways travel) for a page settled at zoom
/// `settled` and shown at `shown` (the same but while a pinch, wheel or
/// slider zoom is in progress). Magnified like a PDF, unless `refit` and
/// settled below 100 %: then laid out as if the pane were 1/zoom as wide,
/// so the column fills about as much of the pane as at 100 % with more
/// words a line (GTK `relayout_for_zoom`, `laid_out`), and a zoom in
/// progress magnifies that layout.
fn zoom_geometry(width: f32, share: f32, settled: f32, shown: f32, refit: bool) -> (f32, f32) {
    if !refit || settled >= 1.0 {
        return column_geometry(width, share, shown);
    }
    let available = (width - 2.0 * SIDE_PAD).max(120.0);
    let column = column_geometry(width / settled, share, settled).0.min(available) * (shown / settled);
    (column, (column - available).max(0.0) / 2.0)
}

/// Zoomed out, how wide (screen px) a display formula wider than the
/// `column` may spread: its width on screen at 100 % (column / zoom), up
/// to the page less a 16 px gutter each side, magnified (the whole pane
/// when re-fitted); 0 at 100 % and above or when that is no wider than
/// the column. GTK `offer_wide_room`, which also rounds to 4 px.
fn wide_room(width: f32, column: f32, zoom: f32, refit: bool) -> f32 {
    if zoom >= 0.999 || column <= 0.0 {
        return 0.0;
    }
    let page = if refit { width } else { width * zoom };
    let room = ((column / zoom).min(page - 32.0 * zoom) / 4.0).floor() * 4.0;
    if room > column { room } else { 0.0 }
}

/// How far up from the pane's bottom a press grabs the horizontal
/// scrollbar (GTK's 16 px grab zone).
const HBAR_GRAB: f32 = 16.0;

/// The pan after a zoom from `old` to `new` (`column` and `limit` at
/// `new`). Pointer zoom keeps the point under the pointer (`anchor`, from
/// the pane's centre) in place; keyboard, slider and typed zoom has no
/// focal point and, while the line starts were on screen, keeps them where
/// they were rather than pushing them off the left edge (GTK `apply`);
/// otherwise it zooms about the pane's centre. Clamped by the caller.
fn pan_after_zoom(width: f32, column: f32, limit: f32, old: f32, new: f32, pan_x: f32, anchor: Option<f32>) -> f32 {
    if let Some(anchor) = anchor {
        let under = anchor - pan_x;
        return pan_x + under * (1.0 - new / old);
    }
    let old_left = (width - column * old / new) / 2.0 + pan_x;
    if limit > 0.0 && old_left >= 0.0 {
        old_left - (width - column) / 2.0
    } else {
        pan_x * new / old
    }
}

fn home_stop(caret: usize, start: usize, prefix: usize) -> usize {
    if caret != prefix && prefix > start { prefix } else { start }
}

#[test]
fn home_stops_after_a_list_marker_first() {
    assert_eq!(home_stop(9, 4, 6), 6);
    assert_eq!(home_stop(6, 4, 6), 4);
    assert_eq!(home_stop(9, 4, 4), 4);
}

/// The pan that shows a page wider than the pane from its line starts,
/// `SIDE_PAD` from the pane's left edge (GTK `line_starts_pan`, 16 px:
/// here the page's own gutter, which the pan never goes past).
fn line_starts_pan(limit: f32) -> f32 {
    limit
}

/// The horizontal scrollbar of a pane `width` wide whose page pans
/// `limit` each way: the thumb's left and width from the pane's left
/// edge, and how far the page pans per pixel the thumb moves; `None`
/// while the page fits. Line starts (pan `limit`) put the thumb left.
fn hbar_geometry(width: f32, limit: f32, pan_x: f32) -> Option<(f32, f32, f32)> {
    if limit <= 0.0 || width <= 64.0 {
        return None;
    }
    let track = width - 16.0;
    let thumb = (track * width / (width + 2.0 * limit)).max(36.0).min(track);
    let travel = track - thumb;
    if travel <= 0.0 {
        return None;
    }
    let along = (limit - pan_x.clamp(-limit, limit)) / (2.0 * limit);
    Some((8.0 + travel * along, thumb, 2.0 * limit / travel))
}

/// The pan that centres the scrollbar thumb on `x` (from the pane's left),
/// as GTK's trough click warps the slider.
fn hbar_warp(width: f32, limit: f32, x: f32) -> f32 {
    let Some((_, thumb, per_px)) = hbar_geometry(width, limit, limit) else { return 0.0 };
    let left = (x - thumb / 2.0 - 8.0).max(0.0);
    (limit - left * per_px).clamp(-limit, limit)
}

// Wayland reports successive differences of the gesture’s absolute
// scale. Compounding those differences makes zoom depend on event rate.
pub(crate) fn pinch_delta(start: f32, current: f32, delta: f32) -> f32 {
    current + start * delta
}

/// GTK's `snap`: a wheel or pinch that started elsewhere settles on 100 %
/// when it ends close to it; small steps away from 100 % are never held.
fn snap_zoom(from: f32, zoom: f32) -> f32 {
    if (from - 1.0).abs() > 0.005 && (zoom - 1.0).abs() < 0.03 { 1.0 } else { zoom }
}

/// `line` with its task box ticked or unticked, or `None` when it is not
/// a task whose box shows `done`. As GTK's `tick_task`, a click never
/// turns a plain line into a task: only the box's mark changes.
fn ticked_line(line: &str, done: bool) -> Option<String> {
    let (brackets, checked) = reze_document::task_box(line)?;
    if checked != done {
        return None;
    }
    let toggled = reze_document::editing::toggle_task(line);
    if toggled != line && toggled.len() == line.len() {
        return Some(toggled);
    }
    // `toggle_task` wants text after the box, so a bare "- [ ]" would get
    // a second box: flip the mark itself, as GTK's Live `tick_task_at` does.
    let mark = brackets.start + 1;
    Some(format!("{}{}{}", &line[..mark], if checked { " " } else { "x" }, &line[mark + 1..]))
}

#[test]
fn a_tick_only_flips_a_task_box_that_matches_the_click() {
    assert_eq!(ticked_line("- [ ] write", false).as_deref(), Some("- [x] write"));
    assert_eq!(ticked_line("  * [x] done", true).as_deref(), Some("  * [ ] done"));
    assert_eq!(ticked_line("> 1. [X] quoted", true).as_deref(), Some("> 1. [ ] quoted"));
    assert_eq!(ticked_line("2) [ ] work", false).as_deref(), Some("2) [x] work"));
    // A box with nothing after it still flips (GTK Live's direct flip).
    assert_eq!(ticked_line("- [ ]", false).as_deref(), Some("- [x]"));
    assert_eq!(ticked_line("> - [x]", true).as_deref(), Some("> - [ ]"));
    // A stale box (the note changed under it) or a line that is no task.
    assert_eq!(ticked_line("- [x] write", false), None);
    assert_eq!(ticked_line("- write", false), None);
    assert_eq!(ticked_line("plain", false), None);
    assert_eq!(ticked_line("[ ] not a list", false), None);
}

#[test]
fn replace_expands_groups_against_the_match_in_place() {
    let text = "cat concat cat";
    let word = crate::find::find_regex(r"\bcat\b", crate::find::Options { regex: true, ..Default::default() }).unwrap();
    let ranges: Vec<_> = word.find_iter(text).map(|m| m.range()).collect();
    assert_eq!(ranges, [0..3, 11..14]);
    // The second match keeps its word boundary only when seen in place.
    assert_eq!(replacement_for(&word, text, &ranges[1], "[$0]", true), "[cat]");
    assert_eq!(replacement_for(&word, text, &ranges[1], "[$0]", false), "[$0]");
}

#[test]
fn pinch_zoom_is_rate_independent_and_snaps_near_default() {
    let mut zoom = 1.5;
    for _ in 0..20 {
        zoom = pinch_delta(1.5, zoom, 0.01);
    }
    assert!((zoom - pinch_delta(1.5, 1.5, 0.2)).abs() < 0.0001);
    assert!((pinch_delta(1.5, zoom, -0.2) - 1.5).abs() < 0.0001);
    assert_eq!(snap_zoom(1.5, 1.02), 1.0);
    assert_eq!(snap_zoom(0.5, 0.98), 1.0);
    assert_eq!(snap_zoom(1.0, 1.02), 1.02);
    assert_eq!(snap_zoom(1.5, 1.15), 1.15);
}

#[test]
fn zoom_magnifies_the_page_like_a_pdf() {
    // The column scales with the zoom, so every line keeps its words.
    for width in [634.0, 1440.0] {
        for share in [0.6, 1.0] {
            let (one, _) = column_geometry(width, share, 1.0);
            for zoom in [0.5, 0.8, 1.6, 3.0] {
                assert!((column_geometry(width, share, zoom).0 - one * zoom).abs() < 0.01);
            }
        }
    }
}

#[test]
fn horizontal_pan_only_exposes_zoomed_overflow() {
    for width in [180.0, 634.0, 1440.0] {
        assert_eq!(column_geometry(width, 1.0, 1.0).1, 0.0);
        assert_eq!(column_geometry(width, 1.0, 0.5).1, 0.0);
        let (column, limit) = column_geometry(width, 1.0, 2.0);
        assert!(limit > 0.0);
        assert_eq!((width - column) / 2.0 + limit, SIDE_PAD);
    }
}

#[test]
fn a_zoom_without_a_focal_point_keeps_the_line_starts() {
    let width = 1400.0;
    let (one, _) = column_geometry(width, 0.6, 1.0);
    let (two, limit) = column_geometry(width, 0.6, 2.0);
    assert!(limit > 0.0);
    // Centred at 100 %, a keyboard zoom to 200 % keeps the column's left
    // edge on screen: clamped, the line starts sit at the gutter.
    let pan = pan_after_zoom(width, two, limit, 1.0, 2.0, 0.0, None).clamp(-limit, limit);
    assert!(((width - two) / 2.0 + pan - SIDE_PAD).abs() < 1e-3);
    // Line starts already scrolled off: zoom about the centre, as before.
    let off = pan_after_zoom(width, two, limit, 1.8, 2.0, -limit, None);
    assert!((off - -limit * 2.0 / 1.8).abs() < 1e-3);
    // A page that still fits zooms about the centre.
    assert_eq!(pan_after_zoom(width, one * 0.8, 0.0, 1.0, 0.8, 0.0, None), 0.0);
    // A pointer zoom keeps the point under the pointer.
    let anchor = 300.0;
    let pan = pan_after_zoom(width, two, limit, 1.0, 2.0, 0.0, Some(anchor));
    assert!(((anchor - 0.0) / 1.0 - (anchor - pan) / 2.0).abs() < 1e-3);
}

#[test]
fn a_zoom_session_keeps_the_point_under_the_pointer() {
    let (width, share) = (1000.0, 0.6);
    let (base, _) = column_geometry(width, share, 1.0);
    // Two blocks and the gap between, all magnified alike.
    let item = |index: usize, zoom: f32| (if index == 0 { 8.0 * zoom } else { 128.0 * zoom }, 100.0 * zoom);
    // The pointer: across from the pane's centre, and down from the page's
    // top margin.
    let (x, y) = (20.0, 150.0);
    let (mut zoom, mut pan, mut scroll) = (2.0f32, 0.0f32, 140.0f32);
    let step = |new: f32, zoom: &mut f32, pan: &mut f32, scroll: &mut f32| {
        let index = usize::from(*scroll + y >= item(1, *zoom).0);
        let (top, height) = item(index, *zoom);
        let held = crate::zoom::Held::take(index, top, height, *scroll + y, *zoom);
        // The point under the pointer, in 100 % units from the column's centre.
        let across = (x - *pan) / *zoom;
        let (column, limit) = column_geometry(width, share, new);
        *pan = pan_after_zoom(width, column, limit, *zoom, new, *pan, Some(x)).clamp(-limit, limit);
        let (top, height) = item(index, new);
        *scroll = (held.place(top, height, new) - y).max(0.0);
        *zoom = new;
        assert!((*pan + across * base * new / base - x).abs() < 1.0, "across at {new}");
        assert!((held.place(top, height, new) - *scroll - y).abs() < 1.0, "down at {new}");
    };
    step(2.5, &mut zoom, &mut pan, &mut scroll);
    // The reader pans; further zooming starts from there.
    pan += 60.0;
    for new in [3.0, 2.5, 2.2, 2.4] {
        step(new, &mut zoom, &mut pan, &mut scroll);
    }
    // Settling at the same zoom moves nothing.
    let before = (pan, scroll);
    step(zoom, &mut zoom, &mut pan, &mut scroll);
    assert!((pan - before.0).abs() < 1.0 && (scroll - before.1).abs() < 1.0);
}

#[test]
fn a_zoom_out_refits_only_when_opted_in_and_settled() {
    let (width, share) = (1400.0, 0.6);
    // Off, or at 100 % and above: the PDF-like magnification.
    for (settled, shown) in [(0.5, 0.5), (1.5, 1.5), (1.0, 0.8)] {
        assert_eq!(zoom_geometry(width, share, settled, shown, false), column_geometry(width, share, shown));
    }
    assert_eq!(zoom_geometry(width, share, 1.5, 1.5, true), column_geometry(width, share, 1.5));
    // On and settled at 50 %: the column fills about as much of the pane
    // as at 100 % (more words a line), never wider than the pane.
    let (hundred, _) = column_geometry(width, share, 1.0);
    let (half, limit) = zoom_geometry(width, share, 0.5, 0.5, true);
    assert!(half >= hundred && half <= width - 2.0 * SIDE_PAD, "{half}");
    assert_eq!(limit, 0.0);
    // A zoom in progress from there magnifies that layout.
    let (moving, _) = zoom_geometry(width, share, 0.5, 0.6, true);
    assert!((moving - half * 1.2).abs() < 1e-3);
}

#[test]
fn zoomed_out_wide_formulas_get_the_margins() {
    let width = 1400.0;
    // None at 100 % and above.
    assert_eq!(wide_room(width, 784.0, 1.0, false), 0.0);
    assert_eq!(wide_room(width, 1568.0, 2.0, false), 0.0);
    // At 50 %, magnified: the 100 % column's width, capped by the
    // magnified page less its gutters (GTK: reader width - 32).
    let column = 392.0;
    assert_eq!(wide_room(width, column, 0.5, false), 684.0);
    // A full-width column has nowhere wider to go than the page.
    assert_eq!(wide_room(width, 1344.0 * 0.5, 0.5, false), 684.0);
    assert_eq!(wide_room(width, 690.0, 0.5, false), 0.0);
    // Re-fitted: up to the whole pane less the gutters.
    assert_eq!(wide_room(width, 812.0, 0.5, true), 1384.0);
}

#[test]
fn horizontal_scrollbar_tracks_the_pan() {
    assert!(hbar_geometry(800.0, 0.0, 0.0).is_none());
    let (width, limit) = (800.0, 200.0);
    // Line starts: thumb at the left; the far edge: at the right.
    let (left, thumb, per_px) = hbar_geometry(width, limit, limit).unwrap();
    assert_eq!(left, 8.0);
    assert!((thumb - (width - 16.0) * width / (width + 2.0 * limit)).abs() < 1e-3);
    let (right, ..) = hbar_geometry(width, limit, -limit).unwrap();
    assert!((right + thumb - (width - 8.0)).abs() < 1e-3);
    // Moving the thumb its whole travel pans the page its whole travel.
    assert!(((right - left) * per_px - 2.0 * limit).abs() < 1e-3);
    // A trough click centres the thumb under the pointer.
    let pan = hbar_warp(width, limit, width / 2.0);
    let (at, ..) = hbar_geometry(width, limit, pan).unwrap();
    assert!((at + thumb / 2.0 - width / 2.0).abs() < 1e-3);
    assert_eq!(hbar_warp(width, limit, 0.0), limit);
    assert_eq!(hbar_warp(width, limit, width), -limit);
}

#[test]
fn narrow_split_uses_read_for_input_and_restores_when_widened() {
    let selected = Mode::Split;
    for (width, scale, expected) in [(635.0, 1.0, Mode::Read), (900.0, 1.5, Mode::Read), (1080.0, 1.5, Mode::Split)] {
        let fits = Mode::split_fits(width, scale);
        assert_eq!(selected.visible(fits), expected);
        assert_eq!(Mode::Live.visible(fits), Mode::Live);
        assert_eq!(Mode::Source.visible(fits), Mode::Source);
    }
}

/// What the right-click menu acts on.
pub struct ContextMenu {
    at: Point<Pixels>,
    kind: PaneKind,
    /// A misspelling under the pointer: its range and suggestions.
    spelling: Option<(Range<usize>, Vec<String>)>,
    selection: String,
    link: Option<SharedString>,
    picture: Option<(std::sync::Arc<crate::page::Viewable>, Option<std::sync::Arc<gpui::RenderImage>>)>,
    /// A table's item, Markdown and HTML.
    table: Option<(usize, SharedString, SharedString)>,
    /// Opened from a table's Copy button: only its copies are offered.
    tools: bool,
    block: Option<reze_document::Copyable>,
    /// A deck's steps, listed from its counter: (deck, shown, names).
    steps: Option<(usize, usize, Vec<SharedString>)>,
    serial: u64,
}

/// A query for a web address (RFC 3986 unreserved characters kept).
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[test]
fn search_queries_are_percent_encoded() {
    assert_eq!(percent_encode("a b&c/ü"), "a+b%26c%2F%C3%BC");
}

#[test]
fn note_input_rejects_binary_text_and_non_files_before_decoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.md");
    std::fs::write(&path, b"first\0second").unwrap();
    assert!(open_note(&path).is_err());
    assert!(open_note(dir.path()).is_err());
    std::fs::File::create(&path).unwrap().set_len(reze_portable::MAX_FILE as u64 + 1).unwrap();
    assert!(check_note_file(&path).is_err());
    std::fs::write(&path, "valid").unwrap();
    assert_eq!(open_note(&path).unwrap().0, "valid");
}

/// From this length a note is searched off the UI thread after an edit.
const FIND_BEHIND: usize = 32 * 1024;

#[derive(Default)]
struct Matches {
    ranges: Vec<Range<usize>>,
    loose: bool,
    invalid: bool,
}

fn matches_in(text: &str, term: &str, options: crate::find::Options) -> Matches {
    let Ok(regex) = crate::find::find_regex(term, options) else {
        return Matches { invalid: true, ..Default::default() };
    };
    let mut ranges: Vec<_> = regex.find_iter(text).filter(|m| !m.is_empty()).map(|m| m.range()).take(10_000).collect();
    // A pasted copy: same words, other line breaks and marks.
    if ranges.is_empty() {
        if let Some(pasted) = crate::read_find::pasted_regex(term, options) {
            ranges = pasted.find_iter(text).filter(|m| !m.is_empty()).map(|m| m.range()).take(10_000).collect();
        }
    }
    // No exact match: close ones, as GTK (never for a pattern).
    let mut loose = false;
    if ranges.is_empty() && !options.regex {
        ranges = crate::find::loose_ranges(term)(text).into_iter().map(|(start, end)| start..end).take(10_000).collect();
        loose = !ranges.is_empty();
    }
    Matches { ranges, loose, invalid: false }
}

/// The first match from `caret` on, else the first of all.
fn current_match(ranges: &[Range<usize>], caret: usize) -> Option<usize> {
    ranges.iter().position(|range| range.start >= caret).or((!ranges.is_empty()).then_some(0))
}

/// Keep matches on their words over an edit; those it touched are dropped.
fn shift_ranges(ranges: &mut Vec<Range<usize>>, removed: &Range<usize>, added: usize) {
    ranges.retain_mut(|range| {
        if range.end <= removed.start {
            return true;
        }
        if range.start < removed.end {
            return false;
        }
        *range = range.start - removed.len() + added..range.end - removed.len() + added;
        true
    });
}

#[test]
fn matches_move_with_an_edit_and_touched_ones_go() {
    let mut ranges = vec![0..3, 5..8, 10..13];
    // Two bytes typed inside the second match.
    shift_ranges(&mut ranges, &(6..6), 2);
    assert_eq!(ranges, [0..3, 12..15]);
    // Four bytes removed between them.
    shift_ranges(&mut ranges, &(4..8), 0);
    assert_eq!(ranges, [0..3, 8..11]);
    assert_eq!(current_match(&ranges, 4), Some(1));
    assert_eq!(current_match(&ranges, 20), Some(0));
}

/// A save on the writer thread, and what it was asked to write.
struct Writing {
    result: std::sync::mpsc::Receiver<anyhow::Result<Written>>,
    text: String,
    /// A picture was added since: what lands lacks it.
    without_new_pictures: bool,
    _task: Task<()>,
}

struct Written {
    path: PathBuf,
    text: String,
    disk: Option<crate::note::Disk>,
}

/// Write `text` over the note at `path`, unless the file no longer holds
/// what Reze last saw there (`known`, `saved`).
fn write_note(path: &Path, known: Option<crate::note::Disk>, saved: &str, container: &Container, text: String) -> anyhow::Result<Written> {
    if let Some(known) = known {
        check_note_file(path)?;
        // Size and time first: the file is read (and hashed) only when
        // they moved, not on every autosave.
        if known.changed(path).is_some() && saved != std::fs::read_to_string(path).unwrap_or_default() {
            anyhow::bail!("{} changed on disk", path.display());
        }
    }
    crate::note::save_atomic(path, container, &text)?;
    Ok(Written { path: path.to_path_buf(), disk: crate::note::Disk::read(path), text })
}

fn open_note(path: &Path) -> anyhow::Result<(String, Container)> {
    // Not a version older than one still being written.
    crate::writer::drain();
    check_note_file(path)?;
    let (text, container) = crate::note::open(path)?;
    anyhow::ensure!(!text.contains('\0'), "{}", crate::i18n::tr("Open a Markdown or Reze note."));
    Ok((text, container))
}

// Check before reading, including when another application replaces an
// open note with a pipe or an oversized file between watcher ticks.
fn check_note_file(path: &Path) -> anyhow::Result<()> {
    let meta = path.metadata()?;
    anyhow::ensure!(meta.is_file(), "{}", crate::i18n::tr("Choose a regular note file."));
    anyhow::ensure!(meta.len() <= reze_portable::MAX_FILE as u64, "{}", crate::i18n::tr("Note exceeds 120 MB."));
    Ok(())
}

#[test]
fn find_count_says_when_matches_are_only_close() {
    assert_eq!(find_count(7, Some(1), false), "2 of 7");
    assert_eq!(find_count(2, Some(0), true), "No exact match · close 1 of 2");
    assert_eq!(find_count(3, None, false), "3 found");
    assert_eq!(find_count(0, None, true), "No results");
    assert_eq!(replaced_status(3), "Replaced 3");
    // The editor's fallback finds what the shared close matcher finds, in bytes.
    let text = "αβ: a time-series model";
    let found: Vec<_> = crate::find::loose_ranges("timeseries")(text).into_iter().map(|(a, b)| &text[a..b]).collect();
    assert_eq!(found, ["time-series"]);
}

#[test]
fn hidden_views_release_after_ninety_seconds_unless_told_otherwise() {
    assert_eq!(release_delay(None), Duration::from_secs(90));
    assert_eq!(release_delay(Some("5")), Duration::from_secs(5));
    assert_eq!(release_delay(Some(" 0 ")), Duration::ZERO);
    assert_eq!(release_delay(Some("soon")), Duration::from_secs(90));
}

#[test]
fn a_release_frees_the_panes_nobody_sees() {
    for mode in Mode::ALL {
        assert_eq!(panes_to_release(true, mode), (true, true), "a background tab lets go of both in {mode:?}");
    }
    assert_eq!(panes_to_release(false, Mode::Read), (true, false));
    assert_eq!(panes_to_release(false, Mode::Live), (false, true));
    assert_eq!(panes_to_release(false, Mode::Source), (false, true));
    assert_eq!(panes_to_release(false, Mode::Split), (false, false), "Split shows both");
}

#[test]
fn an_agents_title_names_the_file_save_as_offers() {
    assert_eq!(file_name_for("Week 2: Heaps", "md"), "Week 2- Heaps.md");
    assert_eq!(file_name_for("../notes.reze", "reze"), "-notes.reze");
    assert_eq!(file_name_for("...", "md"), "Untitled.md");
}

fn links_from(path: Option<&Path>) -> Option<PathBuf> {
    if path.is_some() { read::folder_of(path) } else { crate::draft_assets::base() }
}

fn after_pack(old: &str, new: &str, selection: Range<usize>) -> Range<usize> {
    let (prefix, suffix) = crate::incremental::common_ends(old.as_bytes(), new.as_bytes());
    let remap = |at: usize| {
        let at = at.min(old.len());
        let mapped = if at >= old.len() - suffix {
            new.len() - (old.len() - at)
        } else if at <= prefix {
            at
        } else {
            new.len() - suffix
        };
        new.floor_char_boundary(mapped)
    };
    remap(selection.start)..remap(selection.end)
}

#[test]
fn portable_save_as_keeps_a_selection_after_an_inline_image() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="16"/>"#;
    let old = format!("![orbit]({})\n\nMoon 🌙", reze_portable::asset_data("assets/draft.svg", svg).unwrap());
    let path = tempfile::tempdir().unwrap();
    let (_, new) = crate::note::save_as(&path.path().join("deck.reze"), None, None, &old).unwrap();
    assert!(new.len() < old.len());
    let start = old.find("Moon").unwrap();
    assert_eq!(&new[after_pack(&old, &new, start..old.len())], "Moon 🌙");
    assert_eq!(after_pack(&old, &new, old.len()..old.len()), new.len()..new.len());
}

/// `tex` rasterised at 2× over `paper` with a small margin, as PNG bytes.
/// Typesets it here if the page never drew it.
fn formula_on_paper(tex: &str, display: bool, size: f64, ink: [u8; 3], paper: [u8; 3]) -> Option<Vec<u8>> {
    use crate::render_cache::{self, FormulaKey, Got, Job};
    let mut engine = render_cache::lookup_engine(tex, display);
    if matches!(engine, Got::Missing) {
        render_cache::run_now(vec![Job::Formula(FormulaKey::themed(tex, display, size, 2.0, ink, ink))]);
        engine = render_cache::lookup_engine(tex, display);
    }
    let Got::Ready(engine) = engine else { return None };
    let drawn = render_cache::formula_png_themed(&engine, size, 2.0, ink, ink)?;
    let formula = image::load_from_memory(&drawn.png).ok()?.to_rgba8();
    let [r, g, b] = paper;
    let mut sheet = image::RgbaImage::from_pixel(formula.width() + 24, formula.height() + 24, image::Rgba([r, g, b, 255]));
    image::imageops::overlay(&mut sheet, &formula, 12, 12);
    let mut bytes = std::io::Cursor::new(Vec::new());
    sheet.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

#[test]
fn a_formula_copies_as_a_picture_on_paper() {
    let png = formula_on_paper("x^2 + 1", false, 18.0, [0, 0, 0], [255, 255, 255]).unwrap();
    let image = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 255]);
    assert!(image.pixels().any(|pixel| pixel.0[0] < 128));
}

pub(crate) type CompletedCell = (usize, std::sync::Arc<Result<crate::python::Output, String>>);

impl NoteView {
    /// Only completed results whose code is still present. Never start a cell.
    pub(crate) fn relay_outputs(&self) -> Vec<CompletedCell> {
        self.cells.iter().filter_map(|(&number, (code, cell))| {
            let crate::read::PyCell::Done(result) = cell else { return None };
            let shown = self.editor.code.get(number) == Some(code) || self.reader.code.get(number) == Some(code);
            (shown && result.is_ok() && self.text.contains(code.trim())).then(|| (number, result.clone()))
        }).collect()
    }
}
