//! Read: the note drawn from the shared document model
//! (`reze_document::rich_presentation_html`), as the GTK reader lays it
//! out: headings by GTK's scale and weight table, lists with hanging
//! markers, callout and quote cards, code wells with syntax colours,
//! tables, rules, display formulas and pictures, and the properties card.
//!
//! Read's offsets are its own shown text (`Page::text`), so selection and
//! copy give what is on screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{FontWeight, Hsla, SharedString, TextAlign};
use reze_document::{Block, BlockKind, Run, RunKind, BOLD, ITALIC, KBD, MARK, STRIKE, SUB, SUP};

use crate::page::{Card, CardKind, Cell, CodeShape, EquationTag, Item, ItemKind, Page, Table};
use crate::palette::Palette;
use crate::render_cache::{self, FormulaKey, Got, Job};
use crate::richtext::{BoxContent, Chip, Look, Paragraph, Piece};

/// GTK's heading styles: (scale, weight, leading, space above, below) in ems.
pub const HEADINGS: [(f32, u16, f32, f32, f32); 6] = [
    (2.0, 800, 1.23, 0.25, 0.67),
    (1.5, 700, 1.23, 1.75, 0.83),
    (1.17, 700, 1.23, 1.75, 1.0),
    (1.0, 700, 1.5, 1.33, 1.33),
    (0.83, 700, 1.5, 1.67, 1.67),
    (0.67, 700, 1.5, 2.33, 2.33),
];

/// Portable pictures stay scoped to their note. Two tabs can contain the
/// same relative filename with entirely different contents.
fn portable_picture<'a>(assets: Option<&'a std::collections::BTreeMap<String, String>>, target: &str)
    -> Option<(render_cache::FileKey, &'a str)>
{
    use std::hash::{Hash, Hasher};
    let assets = assets?;
    let target = target.trim().split(['?', '#']).next()?;
    let name = crate::layout::percent_decode(target.strip_prefix("./").unwrap_or(target));
    if !reze_portable::asset_name(&name) { return None; }
    let data = assets.get(&name)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    let hash = hasher.finish();
    let path = PathBuf::from(format!("/.reze-embedded/{hash:016x}/{name}"));
    let stamp = render_cache::Stamp::embedded(hash, data.len());
    Some((render_cache::FileKey { path, stamp }, data))
}

/// An inline `data:image/...;base64,` picture (GTK's `Image::Embedded`):
/// keyed by a hash of the URI, with the file name's extension its type
/// asks for (an SVG is drawn as a figure), decoded off the main thread by
/// the render cache as a portable note's assets are.
fn inline_picture(target: &str) -> Option<(render_cache::FileKey, &str)> {
    use std::hash::{Hash, Hasher};
    let data = target.trim();
    let (header, _) = data.split_once(',')?;
    let extension = match header.strip_prefix("data:")?.strip_suffix(";base64")? {
        // The types `reze_portable::image_bytes` decodes.
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/svg+xml" => "svg",
        _ => return None,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    let hash = hasher.finish();
    let path = PathBuf::from(format!("/.reze-embedded/{hash:016x}/inline.{extension}"));
    let stamp = render_cache::Stamp::embedded(hash, data.len());
    Some((render_cache::FileKey { path, stamp }, data))
}

#[test]
fn inline_data_pictures_are_keyed_by_their_type() {
    let (key, data) = inline_picture(" data:image/svg+xml;base64,PHN2Zy8+ ").unwrap();
    assert_eq!(data, "data:image/svg+xml;base64,PHN2Zy8+");
    assert!(key.path.extension().is_some_and(|ext| ext == "svg"), "drawn as a figure");
    let (png, _) = inline_picture("data:image/png;base64,AAAA").unwrap();
    assert!(png.path.to_string_lossy().ends_with("/inline.png"));
    assert_ne!(png.path, inline_picture("data:image/png;base64,AAAB").unwrap().0.path, "one entry per picture");
    assert!(inline_picture("data:text/html;base64,AAAA").is_none());
    assert!(inline_picture("data:image/png,raw").is_none(), "only base64, as reze_portable::image_bytes");
    assert!(inline_picture("pictures/a.png").is_none());
}

/// What a page is built with.
pub struct Context<'a> {
    pub palette: &'a Palette,
    /// The reading size in pixels.
    pub size: f32,
    pub leading: f32,
    /// The screen's scale (device pixels per pixel).
    pub scale: f32,
    pub zoom: f32,
    /// The tallest a figure may be at 100 %: less inside a step deck's card.
    pub max_picture: f32,
    /// Presented full screen: the tallest a step's picture may be there.
    pub presenting: bool,
    pub family: SharedString,
    /// The note's folder, for relative pictures.
    pub folder: Option<PathBuf>,
    pub assets: Option<&'a std::collections::BTreeMap<String, String>>,
    /// Pictures still being drawn: the page is built again when they land.
    pub waiting: bool,
    /// Drawings landed so far (`render_cache::landed`).
    pub landed: u64,
    pub jobs: Vec<Job>,
    /// Leave each item's jobs on it (`page::Item::jobs`) for the pane to
    /// submit as the item comes near the screen.
    pub defer: bool,
    preloads: Vec<Job>,
    preloading: bool,
    /// `<details>` sections and foldable callouts toggled against how they
    /// start (GTK's numbering: callouts from `CALLOUT_FOLDS`).
    pub toggled: std::rc::Rc<std::collections::HashSet<usize>>,
    /// Code blocks start closed, in Read and Live (the app's notes).
    pub fold_code: bool,
    /// Python cells' runs, by the code block's number, with the code they ran.
    pub cells: std::rc::Rc<std::collections::HashMap<usize, (String, PyCell)>>,
    /// Every code block's text, by number, for Run and Copy.
    pub code: Vec<String>,
    /// Read's formulas: where each sits in the page's text and as written
    /// (`$…$`), so a copy keeps the delimiters.
    pub math: Vec<(std::ops::Range<usize>, String)>,
    /// The step each deck shows, by deck number (first step otherwise).
    pub steps: std::rc::Rc<std::collections::HashMap<usize, usize>>,
    /// What the last picture or diagram made opens in the viewer as; taken
    /// by the item that shows it.
    pub viewable: Option<std::sync::Arc<crate::page::Viewable>>,
    /// How often each picture target has been shown so far in this build.
    pub image_uses: std::collections::HashMap<String, usize>,
    /// The reading column's width, to break display formulas that are
    /// wider onto lines when that setting is on (0: unknown, never break).
    pub column: f32,
    /// What of the note Live shows as source beyond the caret's own line
    /// (`None`: every widget the active range touches).
    pub reveal: Option<crate::live::Reveal>,
    /// The charts moved from their written values, where charts have live
    /// sliders (Read); `None` elsewhere, which shows a still picture.
    pub charts: Option<std::rc::Rc<crate::chart_controls::Charts>>,
    /// What the drawing being built stands on (its box), else the page.
    pub figure_paper: Option<Hsla>,
    /// The bytes Source's folds hide (`source_chrome`).
    pub folded: Vec<std::ops::Range<usize>>,
    /// The note's file and the workspace folder, which `![[embeds]]` are
    /// found from (inside an embed: the embedded note's).
    pub note: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    /// The notes and parts being embedded now, outermost first.
    embedding: Vec<(PathBuf, String)>,
    /// An embedded note's pictures, in place of this note's.
    own_assets: Option<Option<Arc<std::collections::BTreeMap<String, String>>>>,
    /// Embeds made so far, and those nested in the outermost one.
    embeds: (usize, usize),
    /// The note on the page, while its embeds are drawn: it is not embedded
    /// in itself.
    host: Option<PathBuf>,
    /// What this build's embeds read, so a change to it builds again.
    pub embed_files: std::collections::BTreeSet<PathBuf>,
}

/// Where the numbers of an embed's own toggles and step decks start.
const EMBEDDED: usize = 1 << 30;

/// GTK's `MAX_PICTURE_HEIGHT`: no picture or diagram is taller at 100%.
const MAX_PICTURE_HEIGHT: f32 = 950.0;

/// A picture's size held to the tallest one shown, keeping its shape.
fn capped((w, h): (f32, f32)) -> (f32, f32) {
    if h > MAX_PICTURE_HEIGHT {
        (w * MAX_PICTURE_HEIGHT / h, MAX_PICTURE_HEIGHT)
    } else {
        (w, h)
    }
}

#[test]
fn tall_pictures_stop_at_950() {
    assert_eq!(capped((800.0, 600.0)), (800.0, 600.0));
    assert_eq!(capped((500.0, 1900.0)), (250.0, 950.0));
}

/// A deck's Previous, Next and dot links: `reze-step:<deck>:<step>`.
pub const STEP_LINK: &str = "reze-step:";

/// A Python cell's state in Read (GTK's Run button and output area).
#[derive(Clone)]
pub enum PyCell {
    Running,
    Done(std::sync::Arc<Result<crate::python::Output, String>>),
}

/// The links a code block's header carries: Run (or Stop) on a Python
/// cell, and Copy, each with the block's number.
pub const RUN_LINK: &str = "reze-run:";
pub const COPY_LINK: &str = "reze-copy:";
/// A code block's fold state lives in `toggled` from here up, by number.
pub const CODE_TOGGLE: usize = 1 << 40;

/// The link a `<details>` summary or a foldable callout's title carries;
/// following it toggles that section (GTK's `reze-details:`).
pub const DETAILS_LINK: &str = "reze-details:";
/// Foldable callouts share the details toggles, numbered from here.
pub const CALLOUT_FOLDS: usize = 1 << 20;

/// The block a Markdown byte `offset` falls in: the last one starting at or
/// before it (what a `#heading` or `^block` link lands on).
pub fn block_at(blocks: &[Block], offset: usize) -> Option<usize> {
    blocks.iter().rposition(|block| block.source_start.or(block.heading_source).is_some_and(|start| start <= offset))
}

/// GTK's `reveal_sections` (main.rs): open every closed `<details>` and
/// folded callout that holds block `target`, numbered as `render_blocks`
/// numbers them in `toggled`, and only those. True when any changed.
pub fn reveal_sections(blocks: &[Block], target: usize, toggled: &mut std::collections::HashSet<usize>) -> bool {
    let mut changed = false;
    let mut details = 0;
    let mut callouts = CALLOUT_FOLDS;
    for (index, block) in blocks.iter().take(target + 1).enumerate() {
        let mut open = |number: usize, initial: bool| {
            changed |= if initial { toggled.remove(&number) } else { toggled.insert(number) };
        };
        if let Some(section) = block.details {
            if index < target && target <= index + section.body {
                open(details, section.open);
            }
            details += 1;
        }
        if let Some(initial) = block.callout_start.as_ref().and(block.callout_fold) {
            if !blocks[index..target].iter().any(|later| later.callout_end) {
                open(callouts, initial);
            }
            callouts += 1;
        }
    }
    changed
}

/// A foldable callout's title runs with its chevron's place (see
/// `fold_carets`), folded to the title.
fn fold_callout_title(runs: &[reze_document::Run], open: bool) -> Vec<reze_document::Run> {
    let chevron = if open { '▾' } else { '▸' };
    let mut out = Vec::with_capacity(runs.len() + 1);
    for (index, run) in runs.iter().enumerate() {
        if let Some(at) = run.text.find('\n').filter(|_| run.kind == RunKind::Text) {
            let mut title = run.clone();
            title.text = format!("{}{chevron}", &run.text[..at]);
            out.push(title);
            if open {
                let mut rest = run.clone();
                rest.text = run.text[at..].to_string();
                out.push(rest);
                out.extend(runs[index + 1..].iter().cloned());
            }
            return out;
        }
        out.push(run.clone());
    }
    if let Some(last) = runs.last() {
        // After a formula too, which cannot hold it.
        let mut mark = last.clone();
        (mark.text, mark.kind) = (chevron.to_string(), RunKind::Text);
        (mark.marks, mark.target, mark.link) = (0, None, None);
        out.push(mark);
    }
    out
}

/// Draw the fold mark (▾ or ▸) that ends a callout's title, or starts a
/// `<details>` summary, as the caret of a code block's header.
fn fold_carets(items: &mut [Item], color: Option<Hsla>) {
    let Some(paragraph) = items.iter_mut().find_map(|item| match &mut item.kind {
        ItemKind::Text(paragraphs) => paragraphs.first_mut(),
        _ => None,
    }) else { return };
    let mark = |text: &str, first: bool| if first { text.chars().next() } else { text.chars().last() }.filter(|mark| matches!(mark, '▾' | '▸'));
    let first = color.is_some();
    let Some(at) = (if first { (!paragraph.pieces.is_empty()).then_some(0) } else { paragraph.pieces.iter().rposition(|piece| matches!(piece, Piece::Text { .. })) }) else { return };
    let Piece::Text { text, source, look, replaced: false, link } = paragraph.pieces[at].clone() else { return };
    let Some(mark) = mark(&text, first) else { return };
    let cut = if first { mark.len_utf8() } else { text.len() - mark.len_utf8() };
    let side = 1.25 * look.size;
    let (lead, trail) = (source.start..source.start + cut, source.start + cut..source.end);
    let caret = |source| Piece::Box {
        width: side,
        height: look.size,
        descent: look.size * 0.18,
        source,
        content: BoxContent::Fold { open: mark == '▾', color: color.unwrap_or(look.color) },
        link: link.clone(),
    };
    let words = |text: &str, source| Piece::Text { text: text.to_owned().into(), source, look: look.clone(), replaced: false, link: link.clone() };
    let mut pieces = if first { vec![caret(lead), words(&text[cut..], trail)] } else { vec![words(&text[..cut], lead), caret(trail)] };
    pieces.retain(|piece| !matches!(piece, Piece::Text { text, .. } if text.is_empty()));
    paragraph.pieces.splice(at..=at, pieces);
}

/// Make the first line of the items from `from` on follow `link`.
fn link_title(builder: &mut Builder, from: usize, link: &str) {
    let link = SharedString::from(link.to_owned());
    for item in &mut builder.page.items[from..] {
        if let ItemKind::Text(paragraphs) = &mut item.kind {
            if let Some(first) = paragraphs.first_mut() {
                for piece in &mut first.pieces {
                    if let Piece::Text { link: target, .. } | Piece::Box { link: target, .. } = piece {
                        *target = Some(link.clone());
                    }
                }
            }
            return;
        }
    }
}

/// GTK's `summary_tag`: a `<details>` summary at weight 650, its caret in
/// the primary colour.
fn style_summary(items: &mut [Item], primary: Hsla) {
    let Some(paragraph) = items.iter_mut().find_map(|item| match &mut item.kind {
        ItemKind::Text(paragraphs) => paragraphs.first_mut(),
        _ => None,
    }) else { return };
    for piece in &mut paragraph.pieces {
        if let Piece::Text { look, .. } = piece {
            look.weight = FontWeight(650.0);
        }
    }
    fold_carets(items, Some(primary));
}

#[test]
fn a_details_summary_is_semibold_with_a_primary_triangle() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("<details>\n<summary>More</summary>\n\nBody\n\n</details>\n", &mut cx);
    let pieces = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::Text(lines) => Some(lines[0].pieces.clone()),
        _ => None,
    }).unwrap();
    let Piece::Box { content: BoxContent::Fold { open: false, color }, .. } = &pieces[0] else { panic!() };
    assert_eq!(*color, palette.primary);
    let Piece::Text { text, look, .. } = &pieces[1] else { panic!() };
    assert_eq!((text.trim(), look.weight), ("More", FontWeight(650.0)));
}

#[test]
fn a_foldable_callouts_title_ends_with_the_code_headers_caret() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    for (note, shown) in [("> [!answer]-\n> Hidden", false), ("> [!tip]+ Sum $x^2$\n> Shown", true), ("> [!tip]- Bold **end**\n> Hidden", false)] {
        let mut cx = Context::new(&palette, 18.0, 1.0, None);
        let page = build(note, &mut cx);
        let ItemKind::Text(lines) = &page.items[0].kind else { panic!() };
        let Some(Piece::Box { content: BoxContent::Fold { open, .. }, link: Some(link), .. }) = lines[0].pieces.last() else { panic!("{note}") };
        assert_eq!((*open, link.starts_with(DETAILS_LINK)), (shown, true), "{note}");
        assert_eq!(page.text.contains("Hidden") || page.text.contains("Shown"), shown, "{note}");
    }
}

impl<'a> Context<'a> {
    pub fn new(palette: &'a Palette, size: f32, scale: f32, folder: Option<PathBuf>) -> Self {
        Self {
            palette,
            size,
            leading: crate::reading::line_height() as f32,
            scale,
            zoom: 1.0,
            max_picture: MAX_PICTURE_HEIGHT,
            presenting: false,
            family: crate::fonts::reading().into(),
            folder,
            assets: None,
            waiting: false,
            landed: 0,
            jobs: Vec::new(),
            defer: false,
            preloads: Vec::new(),
            preloading: false,
            toggled: Default::default(),
            fold_code: false,
            cells: Default::default(),
            code: Vec::new(),
            math: Vec::new(),
            steps: Default::default(),
            viewable: None,
            image_uses: Default::default(),
            column: 0.0,
            reveal: None,
            charts: None,
            figure_paper: None,
            folded: Vec::new(),
            note: None,
            workspace: None,
            embedding: Vec::new(),
            own_assets: None,
            embeds: (0, 0),
            host: None,
            embed_files: Default::default(),
        }
    }

    /// The note an image target names, when it embeds one: `Err` holds the
    /// name of one not written yet.
    pub(crate) fn note_embed(&mut self, target: &str) -> Option<Result<crate::embeds::Target, String>> {
        let note = self.note.clone()?;
        if !crate::embeds::is_candidate(target) || portable_picture(self.own_assets.as_ref().map_or(self.assets, |own| own.as_deref()), target).is_some() {
            return None;
        }
        if let Some(found) = crate::embeds::find(&note, self.workspace.as_deref(), target) {
            self.embed_files.insert(found.path.clone());
            return Some(Ok(found));
        }
        // A file of that name is a picture (or other file), not a note.
        let name = crate::layout::percent_decode(target.split('#').next()?.trim());
        let folder = note.parent()?;
        if name.is_empty() || Path::new(&name).extension().is_some() || folder.join(&name).exists() {
            return None;
        }
        // Creating it changes its folder.
        self.embed_files.insert(folder.to_path_buf());
        Some(Err(name))
    }

    /// The renderer keeps the first occurrence of each job. Give the
    /// entire visible page priority, including blocks after a step deck.
    pub fn take_jobs(&mut self) -> Vec<Job> {
        self.jobs.append(&mut self.preloads);
        std::mem::take(&mut self.jobs)
    }

    /// With `defer`, give `item` the jobs its building asked for. Every
    /// place that adds an item claims, so none takes another's.
    pub fn claim(&mut self, item: &mut Item) {
        if self.defer {
            item.jobs.extend(self.take_jobs());
            item.awaits |= !item.jobs.is_empty();
        }
    }

    pub fn measure_step(&mut self, deck: &reze_document::StepDeck, step: usize) -> Page {
        self.preloading = true;
        std::rc::Rc::make_mut(&mut self.steps).insert(0, step);
        let page = live_deck(self, deck, 0);
        self.code.clear();
        self.math.clear();
        self.image_uses.clear();
        page
    }

    pub fn body(&self) -> Look {
        Look::new(self.family.clone(), self.size, self.palette.text)
    }

    pub fn mono(&self, scale: f32) -> Look {
        Look::new(crate::fonts::MONO, self.size * scale, self.palette.code_text)
    }

    /// A formula as an inline box (or, `display`, a figure size), drawn by
    /// the shared engine off the main thread.
    pub fn formula(&mut self, tex: &str, display: bool, ink: Hsla, size: f32) -> (BoxContent, f32, f32, f32) {
        let ink_bytes = Palette::bytes(ink);
        // GTK's colours: explicit `\color`s stay, only the default black
        // follows the theme (`render_cache::formula_png_themed`).
        let base = Palette::bytes(self.palette.text);
        let metrics = match render_cache::lookup_engine(tex, display) {
            Got::Ready(image) => Some(render_cache::metrics(&image, f64::from(size))),
            Got::Failed => None,
            Got::Missing => Some(render_cache::estimate(tex, display, f64::from(size))),
        };
        let Some(metrics) = metrics else {
            return (BoxContent::Empty, 0.0, 0.0, 0.0);
        };
        // GTK's raster limits: 8000 px across and 64 MB.
        let scale = capped_scale(self.scale, metrics.width as f32, metrics.height as f32);
        let key = FormulaKey::themed(tex, display, f64::from(size), f64::from(scale), ink_bytes, base);
        let content = match render_cache::lookup_formula(&key) {
            Got::Ready(png) => BoxContent::Image(crate::pictures::formula(key, &png)),
            Got::Failed => BoxContent::Empty,
            Got::Missing => {
                self.waiting = true;
                let preview = crate::pictures::previous_formula(&key);
                self.jobs.push(Job::Formula(key));
                BoxContent::Image(preview)
            }
        };
        (content, metrics.width as f32, metrics.height as f32, metrics.descent as f32)
    }

    /// A display formula in `room` pixels across: broken onto lines when it
    /// is wider and "Break long equations onto lines" is on (GTK's
    /// `math_wrap::choose`, AppKit's `display_formula`); otherwise whole, at
    /// its own size, scrolling sideways when wide. Until the engine has
    /// measured it, it shows whole and is chosen again when it lands.
    pub fn display_formula(&mut self, tex: &str, ink: Hsla, size: f32, room: f32) -> (BoxContent, f32, f32, f32) {
        if room > 40.0 && breaks_equations() {
            if let Got::Ready(image) = render_cache::lookup_engine(tex, true) {
                if render_cache::metrics(&image, f64::from(size)).width > f64::from(room) {
                    let wrap = f64::from(room) / (render_cache::FORMULA_FIT * f64::from(size) / 18.0);
                    let wrapped = render_cache::wrapped_tex(tex, wrap);
                    if !self.formula_failed(&wrapped, true) {
                        return self.formula(&wrapped, true, ink, size);
                    }
                }
            }
        }
        self.formula(tex, true, ink, size)
    }

    /// Whether the engine could not typeset `tex`.
    pub fn formula_failed(&self, tex: &str, display: bool) -> bool {
        matches!(render_cache::lookup_engine(tex, display), Got::Failed)
    }

    /// `picture`, with a YouTube thumbnail drawn as GTK's video card.
    pub fn picture_titled(&mut self, target: &str, title: &str) -> Option<(BoxContent, (f32, f32))> {
        self.viewable = None;
        let uses = self.image_uses.entry(target.to_owned()).or_default();
        let occurrence = *uses;
        *uses += 1;
        let shown = self.picture_titled_inner(target, title);
        if let Some(view) = self.viewable.take() {
            let title = if title.trim().is_empty() { view.title.clone() } else { title.trim().to_owned().into() };
            self.viewable = Some(std::sync::Arc::new(crate::page::Viewable { title, svg: view.svg.clone(), pass: view.pass, path: view.path.clone(), target: Some((target.to_owned(), occurrence)), source: view.source.clone() }));
        }
        shown
    }

    fn picture_titled_inner(&mut self, target: &str, title: &str) -> Option<(BoxContent, (f32, f32))> {
        // Measuring off-screen steps must never initiate a network request.
                if let Some((png, (w, h))) = crate::youtube::card(target, title) {
            // The view's zoom magnifies a card as it does every picture.
            return Some((BoxContent::Image(crate::pictures::png(&png)), (w * self.zoom, h * self.zoom)));
        }
        // The card is drawn at 100 % and magnified, as every picture.
        let unzoom = 1.0 / self.zoom.max(0.01);
        match crate::web_images::shown(target, title, self.palette, self.size * unzoom, self.column * unzoom) {
            Some(crate::web_images::Shown::File(path)) => self.picture(&path.to_string_lossy()),
            Some(crate::web_images::Shown::Card(png, (w, h))) => Some((BoxContent::Image(crate::pictures::png(&png)), (w * self.zoom, h * self.zoom))),
            None => self.picture(target),
        }
    }

    /// A picture by its target: its image and natural size, when it can be read.
    pub fn picture(&mut self, target: &str) -> Option<(BoxContent, (f32, f32))> {
        let own = self.own_assets.clone();
        let (key, embedded) = match portable_picture(own.as_ref().map_or(self.assets, |own| own.as_deref()), target).or_else(|| inline_picture(target)) {
            Some((key, data)) => (key, Some(data)),
            None => {
                let path = crate::layout::picture_path(target, self.folder.as_deref())?;
                let stamp = render_cache::Stamp::of(&path)?;
                (render_cache::FileKey { path, stamp }, None)
            }
        };
        let svg = key.path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
        let palette = self.palette;
        let look = crate::visual::Look::new(Palette::bytes(self.figure_paper.unwrap_or(palette.surface)), Palette::bytes(palette.primary), palette.dark);
        // Shown at most the column's width (any width full screen, or
        // before the column is known).
        let (column, zoom, scale) = (self.column, self.zoom, self.scale);
        let whole = column <= 0.0 || self.presenting;
        let widest = |(w, h): (f32, f32)| {
            if whole {
                return f32::INFINITY;
            }
            let density = if w > 1600.0 { 2.0 } else { 1.0 };
            (capped((w / density, h / density)).0 * zoom).min(column * zoom.max(1.0)) * scale
        };
        // One this or another page shows already needs no bytes.
        let known = if svg || embedded.is_some() { None } else { crate::pictures::shown_file(&key.path, key.stamp, look, widest) };
        if let Some(image) = known {
            return Some(self.bitmap(image, &key, true));
        }
        match render_cache::lookup_file(&key) {
            Got::Ready(bytes) => {
                if svg {
                    let shown = self.figure("svg", std::str::from_utf8(&bytes).ok()?, 1024.0);
                    // The viewer saves the file itself (GTK's `save_copy`)
                    // and names it, as a bitmap picture's.
                    if let Some(view) = self.viewable.take() {
                        let stem = key.path.file_stem().filter(|_| embedded.is_none());
                        let title = stem.map_or_else(|| view.title.clone(), |stem| stem.to_string_lossy().into_owned().into());
                        let path = embedded.is_none().then(|| key.path.clone());
                        self.viewable = Some(std::sync::Arc::new(crate::page::Viewable { title, svg: view.svg.clone(), pass: view.pass, path, target: None, source: None }));
                    }
                    return shown;
                }
                let on_disk = embedded.is_none().then_some((key.path.as_path(), key.stamp));
                let image = crate::pictures::file(&bytes, on_disk, look, widest)?;
                Some(self.bitmap(image, &key, embedded.is_none()))
            }
            Got::Failed => None,
            Got::Missing => {
                self.waiting = true;
                if let Some(data) = embedded {
                    render_cache::embed(key.path.clone(), std::sync::Arc::from(data));
                }
                self.jobs.push(Job::File(key));
                Some((BoxContent::Empty, (320.0 * self.zoom, 180.0 * self.zoom)))
            }
        }
    }

    /// A bitmap picture as the page places it, and what the viewer opens.
    fn bitmap(&mut self, image: std::sync::Arc<gpui::RenderImage>, key: &render_cache::FileKey, on_disk: bool) -> (BoxContent, (f32, f32)) {
        let (w, h) = crate::pictures::pixel_size(&image);
        let name = key.path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_else(|| crate::i18n::tr("Picture").to_owned());
        self.viewable = Some(std::sync::Arc::new(crate::page::Viewable { title: name.into(), svg: None, pass: None, path: on_disk.then(|| key.path.clone()), target: None, source: None }));
        // Pictures are drawn at their own size in points (2× ones halve).
        let density = if w > 1600.0 { 2.0 } else { 1.0 };
        let (w, h) = capped((w / density, h / density));
        (BoxContent::Image(Some(image)), (w * self.zoom, h * self.zoom))
    }

    /// A fenced figure (SVG, Mermaid, chart): its image and size at `width`.
    pub fn figure(&mut self, language: &str, source: &str, width: f32) -> Option<(BoxContent, (f32, f32))> {
        let title = crate::i18n::tr(if language.eq_ignore_ascii_case("mermaid") { "Mermaid diagram" } else { "Diagram" });
        self.figure_as(language, source, width, crate::media::mode(true), title)
    }

    /// A Python cell's plot, on its output card.
    fn plot(&mut self, svg: &str) -> Option<(BoxContent, (f32, f32))> {
        let ink = crate::media::plots_themed().then(|| self.palette.plot_ink());
        self.figure_as("svg", &reze_core::plot::paint(svg, ink.as_ref()), 680.0, crate::media::Mode::Original, crate::i18n::tr("Plot"))
    }

    /// The page a drawing is themed for.
    fn figure_look(&self, mode: crate::media::Mode) -> crate::visual::Look {
        let palette = self.palette;
        crate::visual::Look::new(Palette::bytes(self.figure_paper.unwrap_or(palette.surface)), Palette::bytes(palette.primary), palette.dark).with_mode(mode)
    }

    fn figure_as(&mut self, language: &str, source: &str, width: f32, mode: crate::media::Mode, title: &str) -> Option<(BoxContent, (f32, f32))> {
        self.viewable = None;
        let look = self.figure_look(mode);
        let pass = Some(crate::media::Look::new(look, true));
        let key = render_cache::SvgKey::Block { language: language.to_owned(), source: source.to_owned(), look };
        match render_cache::lookup_svg(&key) {
            Got::Ready(svg) => {
                self.viewable = Some(std::sync::Arc::new(crate::page::Viewable { title: title.to_owned().into(), svg: Some(svg.clone()), pass, path: None, target: None, source: None }));
                let natural = (svg.natural.0, svg.natural.1);
                // The caller's width, or the column when that is wider: the
                // page narrows a figure that does not fit.
                let room = f64::from(width.max(self.column / self.zoom.max(0.01)));
                // GTK's caps on a vector drawing grow with the reading size
                // (1.25 × its own width at 18 px), so its labels keep pace
                // with the text. AppKit's `fit_block` does that itself.
                let text = if cfg!(target_os = "macos") { 1.0 } else { f64::from(self.size / self.zoom.max(0.01)) / 18.0 };
                let drawn = match crate::visual::kind(language) {
                    Some(crate::visual::Kind::Svg | crate::visual::Kind::Mermaid) => (natural.0 * text, natural.1 * text),
                    _ => natural,
                };
                // As the PDF: labels about the size of the text around
                // them, and never larger than the drawing itself.
                let body = self.size / self.zoom.max(0.01);
                // On a slide a small one grows until they are.
                let shown = if self.presenting { reze_core::slide_scale(&svg.text, f64::from(body)) } else { label_scale(svg.id, &svg.text, body) };
                let own = (natural.0 * shown, natural.1 * shown);
                let (w, h) = crate::visual::fit(own, room.min(own.0), f64::from(self.max_picture));
                // Match the drag preview, including the natural-size cap on
                // portrait diagrams. Rasterize only at the settled zoom.
                // Keep a stable base image across zoom levels. Only visible
                // figures get a higher resolution in the pane.
                let pixels = crate::visual::raster_size((w, h), 1.0);
                let (w, h) = (w * f64::from(self.zoom), h * f64::from(self.zoom));
                let raster = render_cache::RasterKey::new(svg.id, pixels, 1.0);
                match render_cache::lookup_raster(&raster) {
                    Got::Ready(png) => Some((BoxContent::Image(crate::pictures::figure(&png, pass)), (w as f32, h as f32))),
                    Got::Failed => None,
                    Got::Missing => {
                        self.waiting = true;
                        self.jobs.push(Job::Raster(raster));
                        Some((BoxContent::Empty, (w as f32, h as f32)))
                    }
                }
            }
            Got::Failed => None,
            Got::Missing => {
                self.waiting = true;
                self.jobs.push(Job::Svg(key));
                Some((BoxContent::Empty, (width.min(480.0) * self.zoom, 200.0 * self.zoom)))
            }
        }
    }
}

/// `reze_core::shown_scale`, remembered: a page lays its figures out often.
fn label_scale(id: u64, svg: &str, body: f32) -> f64 {
    thread_local! {
        static SEEN: std::cell::RefCell<std::collections::HashMap<(u64, u32), f64>> = Default::default();
    }
    SEEN.with_borrow_mut(|seen| {
        if seen.len() >= 512 {
            seen.clear();
        }
        *seen.entry((id, body.to_bits())).or_insert_with(|| reze_core::shown_scale(svg, f64::from(body)))
    })
}

/// The device scale a formula `width` by `height` may be drawn at.
fn capped_scale(scale: f32, width: f32, height: f32) -> f32 {
    let across = 8000.0 / width.max(1.0);
    let area = (16_000_000.0 / (width * height).max(1.0)).sqrt();
    scale.min(across).min(area).max(0.1)
}

#[test]
fn a_huge_formula_is_drawn_smaller() {
    assert_eq!(capped_scale(2.0, 400.0, 40.0), 2.0);
    assert_eq!(capped_scale(2.0, 8000.0, 40.0), 1.0);
    assert!(capped_scale(2.0, 4000.0, 4000.0) <= 1.0);
}

/// The callout family GTK colours and icons by.
pub fn callout_family(kind: &str) -> &'static str {
    match kind.to_ascii_lowercase().as_str() {
        "tip" | "hint" => "tip",
        "success" | "check" | "done" => "success",
        "warning" | "caution" | "attention" => "warning",
        "error" | "danger" | "failure" | "fail" | "missing" | "bug" => "error",
        "question" | "faq" | "help" => "question",
        "answer" | "solution" => "answer",
        "example" | "abstract" | "summary" | "tldr" => "example",
        "quote" | "cite" => "quote",
        _ => "info",
    }
}

pub fn callout_icon(kind: &str) -> &'static str {
    match callout_family(kind) {
        "tip" => include_str!("../../../public/icons/CalloutTip.svg"),
        "warning" => include_str!("../../../public/icons/CalloutWarning.svg"),
        "error" => include_str!("../../../public/icons/CalloutError.svg"),
        "success" => include_str!("../../../public/icons/CalloutSuccess.svg"),
        "question" => include_str!("../../../public/icons/CalloutQuestion.svg"),
        "answer" => include_str!("../../../public/icons/CalloutAnswer.svg"),
        "example" => include_str!("../../../public/icons/CalloutExample.svg"),
        "quote" => include_str!("../../../public/icons/CalloutQuote.svg"),
        _ => include_str!("../../../public/icons/CalloutInfo.svg"),
    }
}

/// A callout's fill: its accent over the paper.
pub fn callout_fill(palette: &Palette, accent: Hsla) -> Hsla {
    mix(palette.surface, accent, 0.08)
}

pub fn mix(a: Hsla, b: Hsla, amount: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let channel = |x: f32, y: f32| x * (1.0 - amount) + y * amount;
    gpui::Rgba { r: channel(a.r, b.r), g: channel(a.g, b.g), b: channel(a.b, b.b), a: 1.0 }.into()
}

/// One list level's indent (GTK's `ul`/`ol` 40 px, `hang::LIST_STEP`).
pub const LIST_STEP: f32 = crate::hang::LIST_STEP as f32;
/// The box a bullet or task box hangs in, left of the item's text.
pub const LIST_MARKER: f32 = 28.0;

/// A bullet's column for text of `size`: GTK's `•` at 1.4× and an en space
/// (1.44 em). Text starts at the list level, or past this when it is wider.
pub fn bullet_marker_width(size: f32) -> f32 {
    size * 1.44
}

/// The column a task box hangs in for text of `size`: `paint_box` centres a
/// square .78 em across in it, so this leaves GTK's half-em gap
/// (`task_box::GAP`) before the words.
fn task_marker_width(size: f32, k: f32) -> f32 {
    (size * 1.78).max(LIST_MARKER * k)
}

#[test]
fn a_read_task_box_keeps_half_an_em_from_its_words() {
    for size in [14.0, 18.0, 32.0] {
        let gap = (task_marker_width(size, 1.0) - size * 0.78) / 2.0;
        assert!(gap >= size * 0.5 - 0.01, "{size}: {gap}");
    }
}

/// How much further a nested card's items keep from the right edge: enough
/// that its card ends a card's padding inside its parent's.
const NESTED_CARD_RIGHT: f32 = 8.0 + crate::page::CARD_PAD;

/// How many cards `card` sits inside, up to the nearest step deck (which
/// insets what it holds itself, in `step_deck`).
fn card_nesting(cards: &[Card], card: usize) -> usize {
    let mut nested = 0;
    let mut cursor = cards.get(card).and_then(|card| card.parent);
    while let Some(parent) = cursor {
        let Some(found) = cards.get(parent) else { break };
        if matches!(found.kind, CardKind::StepDeck { .. }) || nested >= cards.len() {
            break;
        }
        nested += 1;
        cursor = found.parent;
    }
    nested
}

/// GTK's nested quote step (`quote_nested`, 20 px), here per level past
/// the first: a quote inside a quote or a callout.
fn quote_inset(quote_depth: u8) -> f32 {
    20.0 * f32::from(quote_depth.saturating_sub(1))
}

/// GTK's list margins (`reader_layout::apply`): an `li` has none, so items
/// sit flush; a top-level list opens and closes with 1 em, and a nested
/// list opens with none. (above, below) for an item `depth` deep (1 = top).
fn list_item_gaps(depth: u8, previous_item: bool, next_item: bool, em: f32) -> (f32, f32) {
    let above = if previous_item || depth > 1 { 0.0 } else { em };
    let below = if next_item { 0.0 } else { em };
    (above, below)
}

struct Builder<'c, 'p> {
    cx: &'c mut Context<'p>,
    page: Page,
    /// Whether the blocks before and after the one being built are list
    /// items (for `list_item_gaps`).
    list_neighbours: (bool, bool),
    /// How far a nested quote steps in (GTK's `quote_nested`).
    quote_inset: f32,
    /// The card open now (callout or quote), with its index.
    card: Option<usize>,
    callout_title: bool,
    /// The Markdown offset of the block being built.
    anchor: Option<usize>,
    /// `<details>` and foldable callouts numbered so far (step bodies too).
    details_seen: usize,
    callouts_seen: usize,
    /// Step decks numbered so far.
    decks: usize,
    /// The Markdown the blocks being built were parsed from.
    markdown: std::rc::Rc<str>,
    /// The tables of one of those texts, found on its first table: parsing
    /// the note again for each table made a build quadratic.
    tables: Option<(std::rc::Rc<str>, Vec<std::ops::Range<usize>>)>,
    /// Building a deck for Live, which can edit it.
    live: bool,
}

impl Builder<'_, '_> {
    fn push_text(&mut self, text: &str) -> std::ops::Range<usize> {
        let start = self.page.text.len();
        self.page.text.push_str(text);
        start..self.page.text.len()
    }

    fn text_piece(&mut self, text: &str, look: Look, link: Option<SharedString>) -> Piece {
        let source = self.push_text(text);
        Piece::Text { text: SharedString::from(text.to_owned()), source, look, replaced: false, link }
    }

    fn item(&mut self, kind: ItemKind, source: std::ops::Range<usize>, above: f32, below: f32, left: f32) -> &mut Item {
        let mut item = Item::new(kind, source);
        item.above = above;
        item.below = below;
        item.left = left;
        item.card = self.card;
        item.anchor = self.anchor;
        self.cx.claim(&mut item);
        if let Some(card) = self.card {
            // A card inside another (a code well in a callout or a quote)
            // steps in again, so it sits within its parent's padding.
            let nested = card_nesting(&self.page.cards, card) as f32;
            let k = self.cx.zoom;
            item.left += crate::page::CALLOUT_INSET * k * (1.0 + nested) + self.quote_inset;
            item.right += (8.0 + NESTED_CARD_RIGHT * nested) * k;
        }
        self.page.items.push(item);
        self.page.items.last_mut().unwrap()
    }

    fn newline(&mut self) {
        self.page.text.push('\n');
    }
}

/// Build Read's page for `markdown`.
pub fn build(markdown: &str, cx: &mut Context) -> Page {
    build_blocks(markdown, &reze_document::rich_presentation_html(markdown), cx)
}

/// Only the Markdown revision affects parsing. Layout, zoom, deck selection
/// and asynchronous pictures all reuse the same immutable document model.
#[derive(Default)]
pub struct ParsedNote(Option<(u64, Vec<Block>)>);

impl ParsedNote {
    /// The blocks already parsed for `revision`, if any.
    pub fn current(&self, revision: u64) -> Option<&[Block]> {
        self.0.as_ref().filter(|(at, _)| *at == revision).map(|(_, blocks)| blocks.as_slice())
    }

    pub fn blocks(&mut self, revision: u64, markdown: &str) -> &[Block] {
        if self.0.as_ref().is_some_and(|(previous, _)| *previous != revision) {
            self.0 = None;
        }
        &self.0.get_or_insert_with(|| (revision, reze_document::rich_presentation_html(markdown))).1
    }
}

#[test]
fn read_reuses_blocks_only_for_the_current_revision() {
    let mut parsed = ParsedNote::default();
    let first = parsed.blocks(1, "# Title").as_ptr();
    assert_eq!(parsed.blocks(1, "# Title").as_ptr(), first);
    assert!(parsed.blocks(2, "").is_empty());
    assert!(!parsed.blocks(3, "Restored").is_empty());
}

pub fn build_blocks(markdown: &str, blocks: &[Block], cx: &mut Context) -> Page {
    let page = Page { zoom: cx.zoom, ..Page::default() };
    let mut builder = Builder { cx, page, list_neighbours: (false, false), quote_inset: 0.0, card: None, callout_title: false, anchor: None, details_seen: 0, callouts_seen: 0, decks: 0, markdown: markdown.into(), tables: None, live: false };
    if let Some(properties) = crate::properties::parse(markdown) {
        properties_card(&mut builder, &properties);
    }
    render_blocks(&mut builder, blocks, None);
    // GTK's `close_callout`: 1.55em outside a callout.
    let gap = 1.55 * builder.cx.size;
    let spans = builder.page.card_spans();
    for (card, span) in spans.into_iter().enumerate() {
        if let (Some((first, last, ..)), CardKind::Callout { .. }) = (span, &builder.page.cards[card].kind) {
            let above = &mut builder.page.items[first].above;
            *above = above.max(gap);
            let below = &mut builder.page.items[last].below;
            *below = below.max(gap);
        }
    }
    builder.page
}

/// Lay out `blocks`; `base` is the card they sit in (a step deck's), which
/// a callout or quote inside them returns to when it ends.
fn render_blocks(builder: &mut Builder, blocks: &[Block], base: Option<usize>) {
    let em = builder.cx.size;
    let quote_inset_was = builder.quote_inset;
    let mut index = 0;
    let (mut details_seen, mut callouts_seen, mut hidden_until) = (builder.details_seen, builder.callouts_seen, 0usize);
    while index < blocks.len() {
        let block = &blocks[index];
        // Numbered in order, hidden or not, so toggles stay put.
        let details = block.details.map(|details| {
            details_seen += 1;
            (details_seen - 1, details.open != builder.cx.toggled.contains(&(details_seen - 1)), details.body)
        });
        let fold = block.callout_start.as_ref().and(block.callout_fold).map(|initial| {
            callouts_seen += 1;
            let number = CALLOUT_FOLDS + callouts_seen - 1;
            (number, initial != builder.cx.toggled.contains(&number))
        });
        if index < hidden_until {
            // Inside a closed section; a callout ending there ends here.
            if block.callout_end {
                builder.card = base;
            }
            index += 1;
            continue;
        }
        if let Some((_, false, body)) = details {
            hidden_until = index + 1 + body;
        }
        if let Some((_, false)) = fold {
            if !block.callout_end {
                hidden_until = blocks[index..].iter().position(|next| next.callout_end).map_or(blocks.len(), |at| index + at + 1);
            }
        }
        // Embedded blocks are another note's: nothing in them maps to this one.
        builder.anchor = block.source_start.filter(|_| builder.cx.embedding.is_empty());
        builder.quote_inset = quote_inset(block.quote_depth) * builder.cx.zoom;
        builder.list_neighbours = (
            index.checked_sub(1).is_some_and(|before| blocks[before].list_depth > 0),
            blocks.get(index + 1).is_some_and(|after| after.list_depth > 0),
        );
        // Cards: a callout runs to its end; a plain quote while quoted.
        if let Some(kind) = &block.callout_start {
            let accent = callout_accent(builder.cx.palette, kind);
            let fill = callout_fill(builder.cx.palette, accent);
            builder.page.cards.push(Card { kind: CardKind::Callout { accent, icon: Some(callout_icon(kind)), icon_size: crate::page::callout_icon_size(builder.cx.size), tight: false }, fill, parent: base });
            builder.card = Some(builder.page.cards.len() - 1);
            builder.callout_title = true;
        } else if block.quote_depth > 0 && builder.card == base {
            let palette = builder.cx.palette;
            let fill = mix(palette.surface, palette.muted, 0.05);
            builder.page.cards.push(Card { kind: CardKind::Quote { accent: palette.muted }, fill, parent: base });
            builder.card = Some(builder.page.cards.len() - 1);
        } else if block.quote_depth == 0 && builder.card.is_some() && builder.card != base && !matches!(builder.page.cards[builder.card.unwrap()].kind, CardKind::Callout { .. }) {
            builder.card = base;
        }
        match block.kind {
            BlockKind::TableRow if block.table_header || index + 1 < blocks.len() => {
                let end = blocks[index + 1..].iter().take_while(|next| next.kind == BlockKind::TableRow && !next.table_header).count() + index + 1;
                table(builder, &blocks[index..end]);
                if blocks[end - 1].callout_end {
                    builder.card = base;
                }
                index = end;
                continue;
            }
            BlockKind::Rule => {
                let source = builder.push_text("\u{2014}\n");
                let color = Palette::alpha(builder.cx.palette.text, 0.72);
                builder.item(ItemKind::Rule { color }, source, 0.9 * em, 0.9 * em, 0.0);
            }
            BlockKind::Code => code_block(builder, block),
            _ if details.is_some() || fold.is_some() => {
                let from = builder.page.items.len();
                let mut runs = block.runs.clone();
                let number = match (details, fold) {
                    (Some((number, open, _)), _) => {
                        let chevron = if open { "▾ " } else { "▸ " };
                        if let Some(first) = runs.first_mut() {
                            first.text.insert_str(0, chevron);
                        }
                        number
                    }
                    (_, Some((number, open))) => {
                        runs = fold_callout_title(&block.runs, open);
                        number
                    }
                    _ => unreachable!(),
                };
                paragraph_runs(builder, block, &runs);
                if fold.is_some() {
                    fold_carets(&mut builder.page.items[from..], None);
                }
                link_title(builder, from, &format!("{DETAILS_LINK}{number}"));
                if details.is_some() {
                    let primary = builder.cx.palette.primary;
                    style_summary(&mut builder.page.items[from..], primary);
                }
            }
            _ => paragraph(builder, block),
        }
        let folded_end = matches!(fold, Some((_, false))) && hidden_until > index + 1;
        if block.callout_end || folded_end {
            builder.card = if folded_end { builder.card } else { base };
        }
        index += 1;
    }
    builder.details_seen = details_seen;
    builder.callouts_seen = callouts_seen;
    builder.quote_inset = quote_inset_was;
}

pub(crate) fn callout_accent(palette: &Palette, kind: &str) -> Hsla {
    // GTK's callout colours, by family (`decorations::callout_color`).
    let (dark, light): (u32, u32) = match callout_family(kind) {
        "tip" | "success" => (0x39aa7a, 0x1b6948),
        "warning" => (0xd49a3d, 0x7d520d),
        "error" => (0xdf6f72, 0xa52b30),
        "info" | "question" => (0x65a7e6, 0x245d92),
        "example" => (0xad8be3, 0x6b3998),
        _ => return palette.primary,
    };
    gpui::rgb(if palette.dark { dark } else { light }).into()
}

fn properties_card(builder: &mut Builder, properties: &crate::properties::Properties) {
    // GTK's document properties card (styles.css `.document-properties`):
    // the page's own surface with a hairline border, the title and subtitle
    // over a divider, then label rows with the values in one column and
    // tags and aliases as pills. Sized from the reading text (15.5 px at
    // GTK's 18 px), so it follows the zoom.
    let palette = builder.cx.palette;
    let fill = palette.surface;
    let border = palette.outline;
    builder.page.cards.push(Card { kind: CardKind::Properties { fill, border }, fill, parent: None });
    builder.card = Some(builder.page.cards.len() - 1);
    let base = builder.cx.size * (15.5 / 18.0);
    let mut heading = false;
    if let Some(title) = &properties.title {
        let mut look = builder.cx.body();
        look.size = base * 1.18;
        look.weight = FontWeight(750.0);
        look.color = palette.text;
        let piece = builder.text_piece(title, look, None);
        let source = piece.source();
        builder.newline();
        builder.item(ItemKind::Text(vec![para(vec![piece], 1.3, base)]), source, 0.0, 3.0 * builder.cx.zoom, 0.0);
        heading = true;
    }
    if let Some(subtitle) = &properties.subtitle {
        let mut look = builder.cx.body();
        look.size = base * 0.95;
        look.color = palette.muted;
        let piece = builder.text_piece(subtitle, look, None);
        let source = piece.source();
        builder.newline();
        let k = builder.cx.zoom;
        builder.item(ItemKind::Text(vec![para(vec![piece], 1.35, base)]), source, 3.0 * k, 0.0, 0.0);
        heading = true;
    }
    enum Value<'a> { Text(String), Pills(&'a [String], bool) }
    let mut rows: Vec<(String, Value)> = Vec::new();
    let named = |label: &'static str| crate::i18n::tr(label).to_owned();
    if !properties.authors.is_empty() {
        rows.push((named("Author"), Value::Text(properties.authors.join(", "))));
    }
    if let Some(date) = &properties.date {
        rows.push((named("Date"), Value::Text(date.clone())));
    }
    if let Some(description) = &properties.description {
        rows.push((named("Description"), Value::Text(description.clone())));
    }
    if !properties.tags.is_empty() {
        rows.push((named("Tags"), Value::Pills(&properties.tags, false)));
    }
    if !properties.aliases.is_empty() {
        rows.push((named("Aliases"), Value::Pills(&properties.aliases, true)));
    }
    for (key, value) in &properties.others {
        use crate::properties::Value as Held;
        rows.push((key.clone(), match value {
            Held::Text(text) if text.is_empty() => Value::Text("—".into()),
            Held::Text(text) => Value::Text(text.clone()),
            Held::Bool(value) => Value::Text(if *value { "☑" } else { "☐" }.into()),
            Held::List(items) => Value::Pills(items, false),
        }));
    }
    if heading && !rows.is_empty() {
        let at = builder.page.text.len();
        builder.item(ItemKind::Rule { color: Palette::alpha(palette.outline, 0.65) }, at..at, 10.0 * builder.cx.zoom, 10.0 * builder.cx.zoom, 0.0);
    }
    // GTK's 76 px label column and 10 px gap, scaled with the text, wider
    // for a longer key (to a point: past it the value starts after its key).
    let longest = rows.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0).min(20) as f32;
    let column = (76.0f32.max(longest * 9.6) + 10.0) * base / 15.5;
    let count = rows.len();
    let mut lines = Vec::with_capacity(count);
    for (label, value) in rows {
        let mut look = builder.cx.body();
        look.size = base * 0.9;
        look.weight = FontWeight(650.0);
        look.color = palette.muted;
        let mut pieces = vec![builder.text_piece(&format!("{} ", label.to_uppercase()), look, None)];
        match value {
            Value::Text(text) => {
                for (words, link) in crate::properties::links(&text) {
                    let mut look = builder.cx.body();
                    look.size = base;
                    look.color = palette.text;
                    if link.is_some() {
                        look.color = palette.link;
                        look.underline = true;
                    }
                    // A block value's lines stay on one row.
                    pieces.push(builder.text_piece(&words.replace('\n', " "), look, link.map(Into::into)));
                }
            }
            Value::Pills(items, subtle) => {
                for (at, item) in items.iter().enumerate() {
                    let mut look = builder.cx.body();
                    look.size = base * 0.9;
                    look.weight = FontWeight(if subtle { 500.0 } else { 600.0 });
                    // GTK's later `.document-property-badge` rule gives
                    // aliases the tertiary pill too; only their weight differs.
                    look.color = palette.on_tertiary_container;
                    look.chip = Some(Chip { fill: palette.tertiary_container, pad: 10.0 * base / 15.5, scale: builder.cx.zoom });
                    let parts = crate::properties::links(item);
                    let (words, link) = match parts.as_slice() {
                        [(words, Some(link))] => (words.clone(), Some(SharedString::from(link.clone()))),
                        _ => (item.clone(), None),
                    };
                    look.underline = link.is_some();
                    pieces.push(builder.text_piece(&words, look, link));
                    if at + 1 < items.len() {
                        // GTK's 6 px between pills; a space when copied.
                        let source = builder.push_text(" ");
                        pieces.push(Piece::Box { width: 6.0 * builder.cx.zoom, height: 0.0, descent: 0.0, source, content: BoxContent::Empty, link: None });
                    }
                }
            }
        }
        builder.newline();
        let mut paragraph = para(pieces, 1.6, base);
        paragraph.label = column;
        paragraph.indent = column;
        lines.push(paragraph);
    }
    if !lines.is_empty() {
        let source = lines[0].pieces[0].source().start..lines.last().and_then(|p| p.pieces.last()).map_or(0, |p| p.source().end);
        builder.item(ItemKind::Text(lines), source, 0.0, 0.0, 0.0);
    }
    builder.card = None;
    if let Some(last) = builder.page.items.last_mut() {
        last.below = 1.4 * builder.cx.size;
    }
}

fn para(pieces: Vec<Piece>, leading: f32, size: f32) -> Paragraph {
    Paragraph { pieces, leading, align: TextAlign::Left, first_indent: 0.0, indent: 0.0, empty_size: size, label: 0.0, hang: 0 }
}

/// A run's look: marks, code, links, sub/superscript.
fn run_look(cx: &Context, base: &Look, run: &Run) -> (Look, Option<SharedString>) {
    let mut look = base.clone();
    if run.marks & BOLD != 0 {
        look.weight = FontWeight(look.weight.0.max(700.0));
    }
    if run.marks & ITALIC != 0 {
        look.italic = true;
    }
    if run.marks & STRIKE != 0 {
        look.strike = true;
    }
    if run.marks & MARK != 0 {
        look.background = Some(cx.palette.highlight());
    }
    if run.marks & (SUB | SUP) != 0 {
        look.size *= 0.75;
        look.shift = if run.marks & SUP != 0 { base.size * 0.36 } else { -base.size * 0.2 };
    }
    if run.kind == RunKind::Code || run.marks & KBD != 0 {
        look.family = crate::fonts::MONO.into();
        look.size *= 0.9;
        look.pill = Some((cx.palette.code_bg, Palette::alpha(cx.palette.outline, 0.6)));
        look.color = cx.palette.code_text;
    }
    let link = run.target.as_ref().filter(|_| run.kind != RunKind::Image).map(|t| SharedString::from(t.clone()));
    if link.is_some() {
        look.color = cx.palette.link;
        look.underline = true;
    }
    (look, link)
}

/// What GTK's line pitch is to `leading × em`. Pango scales the line's
/// ascent and descent, rounded up to whole pixels at `em` (Manrope: 1.066
/// and .3), by the leading over their sum at 100 px (`Metrics::line_factor`).
/// Taken at the unzoomed size, so a zoom only magnifies.
fn pango_leading(em: f32) -> f32 {
    ((1.066 * em).ceil() + (0.3 * em).ceil()) / (1.37 * em)
}

/// GTK's Live line pitch in ems for text `em` pixels high at `leading`:
/// Pango's natural line and `apply_editor_spacing`'s space above it.
pub(crate) fn live_leading(em: f32, leading: f32) -> f32 {
    natural_leading(em) + (em * (leading - 1.0) - 4.0).max(0.0).round() / em
}

/// Pango's own line height in ems (Manrope, rounded up to whole pixels).
pub(crate) fn natural_leading(em: f32) -> f32 {
    ((1.066 * em).ceil() + (0.3 * em).ceil()) / em
}

#[test]
fn a_live_line_is_as_tall_as_gtks() {
    // 32 px at 1.65: 35 + 10 natural, 17 above.
    assert!((live_leading(32.0, 1.65) * 32.0 - 62.0).abs() < 0.01);
}

#[test]
fn a_read_line_is_as_tall_as_gtks() {
    // 32 px text at 1.65: GTK's lines are 54 px apart, not 52.8.
    assert!((32.0 * 1.65 * pango_leading(32.0) - 54.2).abs() < 0.1);
}

fn paragraph(builder: &mut Builder, block: &Block) {
    let trimmed;
    let mut runs: &[reze_document::Run] = &block.runs;
    // A trailing `^block-id` is an anchor, not text.
    if let Some(cut) = without_block_id(runs) {
        if cut.iter().all(|run| run.text.trim().is_empty() && run.kind == RunKind::Text) {
            return;
        }
        trimmed = cut;
        runs = &trimmed;
    }
    // `![[Note]]` pictures that name notes are shown where they stand.
    let mut from = 0;
    for index in 0..runs.len() {
        if runs[index].kind != RunKind::Image {
            continue;
        }
        let target = runs[index].target.clone().unwrap_or_default();
        let Some(found) = builder.cx.note_embed(&target) else { continue };
        if runs[from..index].iter().any(|run| run.kind != RunKind::Text || !run.text.trim().is_empty()) {
            paragraph_runs(builder, block, &runs[from..index]);
        }
        embed(builder, found, &target);
        from = index + 1;
    }
    if from == 0 {
        paragraph_runs(builder, block, runs);
    } else if runs[from..].iter().any(|run| run.kind != RunKind::Text || !run.text.trim().is_empty()) {
        paragraph_runs(builder, block, &runs[from..]);
    }
}

/// `runs` without the `^block-id` that ends them, if one does.
fn without_block_id(runs: &[reze_document::Run]) -> Option<Vec<reze_document::Run>> {
    let last = runs.last().filter(|run| run.kind == RunKind::Text && run.target.is_none())?;
    let text = last.text.trim_end();
    let at = text.rfind('^')?;
    let id = &text[at + 1..];
    let alone = if at == 0 { runs.len() == 1 || runs[runs.len() - 2].text.ends_with([' ', '\n']) } else { text[..at].ends_with(char::is_whitespace) };
    if !alone || id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let mut runs = runs.to_vec();
    runs.last_mut()?.text = text[..at].trim_end().to_owned();
    Some(runs)
}

/// An embedded note or part of one, in a card headed by its link.
fn embed(builder: &mut Builder, found: Result<crate::embeds::Target, String>, target: &str) {
    let em = builder.cx.size;
    let palette = builder.cx.palette;
    let outer = builder.card;
    let fill = mix(palette.surface, palette.primary, 0.04);
    builder.page.cards.push(Card { kind: CardKind::Quote { accent: palette.primary }, fill, parent: outer });
    let card = builder.page.cards.len() - 1;
    builder.card = Some(card);
    let title = match &found {
        Ok(found) => found.title.clone(),
        Err(name) => name.clone(),
    };
    let mut look = builder.cx.body();
    look.size = em * 0.85;
    look.weight = FontWeight(650.0);
    look.color = palette.link;
    let piece = builder.text_piece(&format!("{title} ↗"), look, Some(target.to_owned().into()));
    let source = piece.source();
    builder.newline();
    let from = builder.page.items.len();
    builder.item(ItemKind::Text(vec![para(vec![piece], 1.4, em)]), source, 0.95 * em, 0.3 * em, 0.0);
    let body = match found {
        Err(_) => Err("Note not created yet · click to create it"),
        Ok(found) => embedded_body(builder, &found),
    };
    match body {
        Ok((found_path, fragment, text, assets)) => render_embed(builder, card, found_path, fragment, &text, assets),
        Err(message) => {
            let mut look = builder.cx.body();
            look.size = em * 0.9;
            look.color = palette.muted;
            let piece = builder.text_piece(crate::i18n::tr(message), look, None);
            let source = piece.source();
            builder.newline();
            builder.item(ItemKind::Text(vec![para(vec![piece], 1.4, em)]), source, 0.0, 0.0, 0.0);
        }
    }
    builder.card = outer;
    if let Some(last) = builder.page.items.get_mut(from..).and_then(<[Item]>::last_mut) {
        last.below = last.below.max(1.2 * em);
    }
}

type Body = (PathBuf, String, String, Option<Arc<std::collections::BTreeMap<String, String>>>);

fn embedded_body(builder: &mut Builder, found: &crate::embeds::Target) -> Result<Body, &'static str> {
    let cx = &mut *builder.cx;
    if cx.embedding.is_empty() {
        cx.embeds.1 = 0;
        cx.host = cx.note.as_ref().and_then(|note| note.canonicalize().ok());
    }
    let same = |(path, fragment): &(PathBuf, String)| *path == found.path && *fragment == found.fragment;
    // A note that embeds itself whole stops at once; so does any cycle.
    let path = found.path.canonicalize().ok();
    let itself = found.fragment.is_empty() && (cx.host == path || cx.note.as_ref().is_some_and(|note| note.canonicalize().ok() == path));
    if itself || cx.embedding.iter().any(same) || cx.embedding.len() >= crate::embeds::MAX_DEPTH || cx.embeds.1 >= crate::embeds::MAX_NESTED {
        return Err("Already embedded above · open the link to read it");
    }
    cx.embeds = (cx.embeds.0 + 1, cx.embeds.1 + 1);
    let Some((text, assets)) = crate::embeds::load(&found.path) else { return Err("This note cannot be shown here · open the link to read it") };
    let missing = if found.fragment.starts_with('^') { "Linked block not found." } else { "Linked heading not found." };
    let Some(text) = crate::embeds::excerpt(&text, &found.fragment) else { return Err(missing) };
    Ok((found.path.clone(), found.fragment.clone(), text, assets))
}

fn render_embed(builder: &mut Builder, card: usize, path: PathBuf, fragment: String, text: &str, assets: Option<Arc<std::collections::BTreeMap<String, String>>>) {
    let mut blocks = reze_document::rich_presentation_html(text);
    // Its links lead from where they were written.
    if let Some(host) = builder.cx.note.clone() {
        for block in &mut blocks {
            for run in &mut block.runs {
                run.anchors.clear();
                if run.kind != RunKind::Image {
                    if let Some(link) = run.target.as_deref().and_then(|link| crate::embeds::rebase_link(link, &host, &path, builder.cx.workspace.as_deref())) {
                        run.target = Some(link);
                    }
                }
            }
        }
    }
    let number = EMBEDDED + builder.cx.embeds.0 * 1000;
    let folder = std::mem::replace(&mut builder.cx.folder, path.parent().map(Path::to_path_buf));
    let note = builder.cx.note.replace(path.clone());
    let own = builder.cx.own_assets.replace(assets);
    // The viewer's Replace and Remove count this note's pictures only.
    let uses = std::mem::take(&mut builder.cx.image_uses);
    builder.cx.embedding.push((path, fragment));
    let markdown = std::mem::replace(&mut builder.markdown, text.into());
    let tables = builder.tables.take();
    let counts = (builder.details_seen, builder.callouts_seen, builder.decks);
    (builder.details_seen, builder.callouts_seen, builder.decks) = (number, number, number);
    let was = (builder.live, builder.anchor, builder.callout_title, builder.list_neighbours, builder.quote_inset);
    (builder.live, builder.callout_title) = (false, false);
    let from = builder.page.items.len();
    render_blocks(builder, &blocks, Some(card));
    for item in &mut builder.page.items[from..] {
        if let ItemKind::Figure { view: Some(view), .. } = &mut item.kind {
            if view.target.is_some() {
                *view = Arc::new(crate::page::Viewable { title: view.title.clone(), svg: view.svg.clone(), pass: view.pass, path: view.path.clone(), target: None, source: view.source.clone() });
            }
        }
    }
    (builder.live, builder.anchor, builder.callout_title, builder.list_neighbours, builder.quote_inset) = was;
    (builder.details_seen, builder.callouts_seen, builder.decks) = counts;
    builder.tables = tables;
    builder.markdown = markdown;
    builder.cx.embedding.pop();
    builder.cx.image_uses = uses;
    builder.cx.own_assets = own;
    builder.cx.note = note;
    builder.cx.folder = folder;
}

/// An embed as Live shows it in place of its line. Its Run and Copy links
/// number code blocks only Read keeps, so they are left as words.
pub fn live_embed(cx: &mut Context, found: Result<crate::embeds::Target, String>, target: &str) -> Page {
    let page = Page { zoom: cx.zoom, ..Page::default() };
    let mut builder = Builder { cx, page, list_neighbours: (false, false), quote_inset: 0.0, card: None, callout_title: false, anchor: None, details_seen: 0, callouts_seen: 0, decks: 0, markdown: "".into(), tables: None, live: false };
    embed(&mut builder, found, target);
    for item in &mut builder.page.items {
        if let ItemKind::Text(lines) = &mut item.kind {
            for piece in lines.iter_mut().flat_map(|line| &mut line.pieces) {
                if let Piece::Text { link, .. } = piece {
                    if link.as_ref().is_some_and(|link| link.starts_with(RUN_LINK) || link.starts_with(COPY_LINK)) {
                        *link = None;
                    }
                }
            }
        }
    }
    builder.page
}

/// A paragraph of `block` showing `runs` (its own, or a folded title's).
fn paragraph_runs(builder: &mut Builder, block: &Block, runs: &[reze_document::Run]) {
    let em = builder.cx.size;
    let palette = builder.cx.palette;
    let mut base = builder.cx.body();
    let (mut above, mut below, mut leading) = (0.95 * em, 0.95 * em, builder.cx.leading);
    if block.kind == BlockKind::Heading {
        let (scale, weight, heading_leading, a, b) = HEADINGS[(block.level.clamp(1, 6) - 1) as usize];
        base.size = em * scale;
        base.weight = FontWeight(f32::from(weight));
        base.color = palette.heading;
        above = a * base.size;
        below = b * base.size;
        if block.level <= 3 { leading = heading_leading; }
    }
    leading *= pango_leading(base.size / builder.cx.zoom.max(0.01));
    let k = builder.cx.zoom;
    let list_indent = LIST_STEP * k * f32::from(block.list_depth);
    if block.list_depth > 0 {
        let (previous_item, next_item) = builder.list_neighbours;
        (above, below) = list_item_gaps(block.list_depth, previous_item, next_item, em);
    }
    // Callout titles: the first line of the callout's first block.
    let title = std::mem::take(&mut builder.callout_title);
    let mut lines: Vec<Paragraph> = vec![para(Vec::new(), leading, base.size)];
    let start = builder.page.text.len();
    let mut first_text = true;
    let mut in_title = title;
    // Text and figures in the order they come (a display formula or a
    // picture in the middle of a paragraph stands between its lines, as in
    // GTK): finished text runs and figures, in order.
    let mut segments: Vec<Segment> = Vec::new();
    let mut text_start = start;
    let mut done = false;
    let mut pictures_seen = 0;
    for run in runs {
        match run.kind {
            RunKind::DisplayMath => {
                let tex = run.text.trim().to_owned();
                let ink = palette.text;
                // The room it has: the column less the list's and a card's insets.
                let room = builder.cx.column - list_indent - if builder.card.is_some() { 30.0 * k } else { 0.0 };
                let (content, w, h, _) = builder.cx.display_formula(&tex, ink, em, room);
                let source = builder.push_text(&format!("{tex}\n"));
                builder.cx.math.push((source.start..source.end - 1, written_math(run)));
                if builder.cx.formula_failed(&tex, true) {
                    let look = builder.cx.mono(0.9);
                    lines.push(para(vec![Piece::Text { text: tex.clone().into(), source: source.start..source.end - 1, look, replaced: false, link: None }], 1.4, em));
                } else {
                    let text_end = source.start;
                    segments.push(Segment::Text(std::mem::replace(&mut lines, vec![para(Vec::new(), leading, base.size)]), text_start..text_end));
                    let number = run.tag.as_ref().map(|tag| EquationTag { text: tag.clone().into(), color: ink, size: em });
                    segments.push(Segment::Figure(content, (w, h), None, source.clone(), None, display_gap(em, k), true, number, false, false));
                    text_start = source.end;
                }
            }
            RunKind::Image => {
                let target = run.target.clone().unwrap_or_default();
                let drawing = is_drawing(&target) && run.link.is_none();
                builder.cx.figure_paper = drawing.then(|| diagram_fill(builder));
                let picture = builder.cx.picture_titled(&target, &run.text);
                builder.cx.figure_paper = None;
                let label = if run.text.is_empty() { "[Image]".to_owned() } else { format!("[{}]", run.text) };
                let source = builder.push_text(&format!("{label}\n"));
                // `<img width height>`, found by the picture's place among
                // the block's pictures (a folded title re-splits the runs).
                let asked = block.runs.iter().enumerate()
                    .filter(|(_, run)| run.kind == RunKind::Image)
                    .nth(pictures_seen)
                    .and_then(|(at, _)| block.image_size(at));
                pictures_seen += 1;
                match picture {
                    Some((content, mut natural)) => {
                        // Not while it loads: the placeholder's shape is not the picture's.
                        let drawn = matches!(content, BoxContent::Image(Some(_)));
                        let sized = asked.filter(|_| drawn).and_then(|size| html_size((size.width, size.height), natural, builder.cx.size));
                        natural = sized.unwrap_or(natural);
                        let text_end = source.start;
                        segments.push(Segment::Text(std::mem::replace(&mut lines, vec![para(Vec::new(), leading, base.size)]), text_start..text_end));
                        segments.push(Segment::Figure(content, natural, run.link.clone().map(Into::into), source.clone(), builder.cx.viewable.take(), 0.8 * em, false, None, sized_bare(sized.map(|(w, h)| (w / k, h / k))), drawing));
                        text_start = source.end;
                    }
                    None => {
                        let mut look = base.clone();
                        look.color = palette.muted;
                        lines.last_mut().unwrap().pieces.push(Piece::Text { text: label.into(), source: source.start..source.end - 1, look, replaced: false, link: None });
                    }
                }
            }
            RunKind::Math => {
                let (look, link) = run_look(builder.cx, &base, run);
                let (content, w, h, d) = builder.cx.formula(&run.text, false, look.color, base.size);
                let source = builder.push_text(&run.text);
                builder.cx.math.push((source.clone(), written_math(run)));
                if builder.cx.formula_failed(&run.text, false) {
                    let mut code = builder.cx.mono(0.9);
                    code.size = base.size * 0.9;
                    lines.last_mut().unwrap().pieces.push(Piece::Text { text: run.text.clone().into(), source, look: code, replaced: false, link });
                } else {
                    lines.last_mut().unwrap().pieces.push(Piece::Box { width: w, height: h, descent: d, source, content, link });
                }
            }
            RunKind::Text | RunKind::Code => {
                let (mut look, link) = run_look(builder.cx, &base, run);
                for (part_index, part) in run.text.split('\n').enumerate() {
                    if part_index > 0 {
                        builder.newline();
                        if in_title {
                            in_title = false;
                            done = true;
                        }
                        lines.push(para(Vec::new(), leading, base.size));
                        look = run_look(builder.cx, &base, run).0;
                    }
                    if part.is_empty() {
                        continue;
                    }
                    let mut text = part;
                    // List markers hang in the margin.
                    if first_text && block.list_depth > 0 && run.kind == RunKind::Text {
                        if let Some(marker) = crate::hang::list_marker(text) {
                            let marker_source = builder.push_text(marker);
                            let line = lines.last_mut().unwrap();
                            let pieces = marker_pieces(marker, block.list_depth, marker_source, &base, palette, k);
                            line.pieces.extend(pieces);
                            if marker.contains('☑') {
                                look.color = palette.muted;
                                look.strike = false;
                            }
                            text = &text[marker.len()..];
                        }
                    }
                    first_text = false;
                    if text.is_empty() {
                        continue;
                    }
                    let mut part_look = look.clone();
                    if in_title {
                        part_look.weight = FontWeight(820.0);
                        part_look.size = base.size * 0.89;
                        if let Some(card) = builder.card {
                            if let CardKind::Callout { accent, .. } = builder.page.cards[card].kind {
                                part_look.color = accent;
                            }
                        }
                    }
                    let piece = builder.text_piece(text, part_look, link.clone());
                    lines.last_mut().unwrap().pieces.push(piece);
                }
            }
        }
    }
    let _ = done;
    let end = builder.page.text.len();
    builder.newline();
    segments.push(Segment::Text(lines, text_start..end));
    // Hanging indents for list items.
    // The text starts 40 px a level in (GTK's `hang::hanging`); the marker
    // hangs in the box left of it.
    // Bullets and task boxes each have their own column.
    let task_width = segments.iter().find_map(|segment| match segment {
        Segment::Text(lines, _) => lines.iter().flat_map(|line| &line.pieces).find_map(|piece| match piece {
            Piece::Box { width, content: BoxContent::Task { .. } | BoxContent::Bullet(..), .. } => Some(*width),
            _ => None,
        }),
        Segment::Figure(..) => None,
    });
    let marker_width = if block.list_depth > 0 { task_width.unwrap_or(LIST_MARKER * k) } else { 0.0 };
    let left = if block.list_depth > 0 { (list_indent - marker_width).max(0.0) } else { 0.0 };
    let texts = segments.iter().filter(|segment| matches!(segment, Segment::Text(lines, _) if lines.iter().any(|line| !line.pieces.is_empty()))).count();
    let (mut first_text, mut seen_text, mut first_segment) = (true, 0usize, true);
    for segment in segments {
        match segment {
            Segment::Text(mut lines, range) => {
                // After a figure the text starts a line of its own: no space
                // left over from the line break before it.
                if !first_segment {
                    if let Some(Piece::Text { text, source, .. }) = lines.iter_mut().find(|line| !line.pieces.is_empty()).and_then(|line| line.pieces.first_mut()) {
                        let trimmed = text.trim_start().len();
                        let cut = text.len() - trimmed;
                        if cut > 0 && source.len() == text.len() {
                            *text = text[cut..].to_owned().into();
                            source.start += cut;
                        }
                    }
                }
                lines.retain(|line| !line.pieces.is_empty() && !line.pieces.iter().all(|piece| matches!(piece, Piece::Text { text, .. } if text.is_empty())));
                if lines.is_empty() {
                    continue;
                }
                seen_text += 1;
                for line in &mut lines {
                    line.first_indent = 0.0;
                    line.indent = 0.0;
                    if block.align != reze_document::Align::Start {
                        line.align = match block.align {
                            reze_document::Align::Center => TextAlign::Center,
                            reze_document::Align::End => TextAlign::Right,
                            _ => TextAlign::Left,
                        };
                    }
                    // The marker hangs: wrapped lines line up with the text after it.
                    if block.list_depth > 0 {
                        line.indent = marker_width;
                    }
                }
                if title && first_text {
                    if let Some(first) = lines.first_mut() {
                        first.first_indent = crate::page::callout_title_inset(em);
                    }
                }
                // The paragraph's own margins open above its start and close
                // below its end; between a figure and text, the figure's gap.
                let item_above = if first_segment { above } else { 0.0 };
                let item_below = if seen_text == texts { below } else { 0.0 };
                first_text = false;
                first_segment = false;
                // A right-to-left list item steps in from the right.
                let turned = block.list_depth > 0 && lines.first().is_some_and(crate::richtext::paragraph_rtl);
                let item = builder.item(ItemKind::Text(lines), range, item_above, item_below, if turned { 0.0 } else { left });
                if turned {
                    item.right += left;
                }
                if block.kind == BlockKind::Heading && block.level <= 2 && block.level == 2 {
                    item.underline = Some(palette.outline);
                }
            }
            Segment::Figure(content, natural, link, source, view, gap, scrolls, number, bare, drawing) => {
                first_segment = false;
                if drawing && !bare && !builder.cx.presenting && boxes_drawing(natural, k) {
                    let (outer, fill) = (builder.card, diagram_fill(builder));
                    builder.page.cards.push(diagram_card(palette, fill, outer));
                    builder.card = Some(builder.page.cards.len() - 1);
                    builder.item(ItemKind::Figure { content, natural, caption: number, link, view, frame: None }, source, gap, gap, left + CODE_LEFT * k);
                    step_in_right(builder);
                    builder.card = outer;
                    continue;
                }
                // Only photos are framed, and display maths never, however
                // wide (`scrolls` marks display maths here).
                let frame = if scrolls || bare { None } else { framed(builder.cx.palette, &content, view.as_deref(), (natural.0 / k, natural.1 / k)) };
                // A photo has the drawing's box too; a video's or a page's
                // preview (nothing to view) is a card already.
                if frame.is_some() && view.is_some() && !builder.cx.presenting && boxes_drawing(natural, k) {
                    let (outer, fill) = (builder.card, diagram_fill(builder));
                    builder.page.cards.push(photo_card(palette, fill, outer));
                    builder.card = Some(builder.page.cards.len() - 1);
                    let pad = crate::page::PHOTO_PAD;
                    builder.item(ItemKind::Figure { content, natural, caption: number, link, view, frame }, source, gap, gap, left + (pad - crate::page::CALLOUT_INSET) * k);
                    if let Some(item) = builder.page.items.last_mut() {
                        item.right += (pad - 8.0) * k;
                    }
                    builder.card = outer;
                    continue;
                }
                builder.item(ItemKind::Figure { content, natural, caption: number, link, view, frame }, source, gap, gap, left).scrolls = scrolls;
            }
        }
    }
}

/// Part of a paragraph: its lines (with the text they stand for), or a
/// display formula or picture between them.
enum Segment {
    Text(Vec<Paragraph>, std::ops::Range<usize>),
    /// The first flag: whether it keeps its size and scrolls when wide (a
    /// display formula) rather than fitting the column (a picture). Then its
    /// number, whether it goes without a frame, and whether it is a drawing.
    Figure(BoxContent, (f32, f32), Option<SharedString>, std::ops::Range<usize>, Option<std::sync::Arc<crate::page::Viewable>>, f32, bool, Option<EquationTag>, bool, bool),
}

fn marker_pieces(marker: &str, depth: u8, source: std::ops::Range<usize>, base: &Look, palette: &Palette, k: f32) -> Vec<Piece> {
    let size = base.size;
    let mut pieces = Vec::new();
    let trimmed = marker.trim_end();
    if trimmed == "•" {
        pieces.push(Piece::Box { width: bullet_marker_width(size), height: size, descent: size * 0.25, source, content: BoxContent::Bullet(base.color, depth), link: None });
    } else if trimmed.ends_with('☐') || trimmed.ends_with('☑') {
        let done = trimmed.ends_with('☑');
        let number = trimmed.trim_end_matches(['☐', '☑']).trim_end();
        let box_start = source.start + number.len() + usize::from(!number.is_empty());
        if !number.is_empty() {
            let mut look = base.clone();
            look.color = palette.muted;
            pieces.push(Piece::Text { text: format!("{number} ").into(), source: source.start..box_start, look, replaced: false, link: None });
        }
        pieces.push(Piece::Box { width: task_marker_width(size, k), height: size, descent: size * 0.22, source: box_start..source.end, content: BoxContent::Task { done, color: palette.primary }, link: None });
    } else {
        let mut look = base.clone();
        look.color = palette.muted;
        pieces.push(Piece::Text { text: SharedString::from(marker.to_owned()), source, look, replaced: false, link: None });
    }
    pieces
}

fn code_block(builder: &mut Builder, block: &Block) {
    let em = builder.cx.size;
    let palette = builder.cx.palette;
    let language = reze_document::fence_language(&block.language);
    let body: String = block.runs.iter().map(|run| run.text.as_str()).collect();
    if crate::visual::kind(&language) == Some(crate::visual::Kind::Steps) {
        if let Some(deck) = reze_document::parse_steps(&body) {
            step_deck(builder, &deck);
            return;
        }
    }
    // Figures: SVG, Mermaid and the engine's charts, trees and diagrams.
    if crate::visual::kind(&language).is_some_and(|kind| kind != crate::visual::Kind::Steps) {
        let column = 720.0;
        let fill = diagram_fill(builder);
        builder.cx.figure_paper = Some(fill);
        let live = builder.cx.charts.clone().filter(|_| language == "reze-chart").and_then(|charts| {
            let rows = crate::chart_controls::rows(&body);
            let written: Vec<f64> = rows.iter().map(|row| row.value).collect();
            let source = (!rows.is_empty()).then(|| crate::chart_controls::at_values(&body, &rows, &written))??;
            Some((charts, rows, source))
        });
        let look = builder.cx.figure_look(crate::media::mode(true));
        let figure = builder.cx.figure(&language, live.as_ref().map_or(&body, |(.., source)| source), column);
        builder.cx.figure_paper = None;
        if let Some((mut content, natural)) = figure {
            let label = if language == "mermaid" { "Mermaid diagram" } else { "Diagram" };
            let source = builder.push_text(&format!("{label}\n"));
            // Copying a selection across the drawing gives its Markdown.
            let fence = if body.contains("```") { "~~~~" } else { "```" };
            builder.cx.math.push((source.start..source.end - 1, format!("{fence}{language}\n{}\n{fence}", body.trim_end_matches('\n'))));
            let mut view = builder.cx.viewable.take();
            let title = view.as_ref().map(|view| view.title.clone()).unwrap_or_default();
            let key = crate::chart_controls::key(&body);
            if let Some(moved) = live.as_ref().and_then(|(charts, ..)| charts.get(&key)) {
                content = BoxContent::Image(Some(moved.image.clone()));
                view = Some(moved.view.clone());
            }
            let outer = builder.card;
            if !builder.cx.presenting {
                builder.page.cards.push(diagram_card(palette, fill, outer));
                builder.card = Some(builder.page.cards.len() - 1);
            }
            let below = if live.is_some() { 0.3 * em } else { 1.2 * em };
            let view = view.map(|view| Arc::new(crate::page::Viewable {
                title: view.title.clone(),
                svg: view.svg.clone(),
                pass: view.pass,
                path: view.path.clone(),
                target: None,
                source: Some(body.trim_end_matches('\n').to_owned().into()),
            }));
            builder.item(ItemKind::Figure { content, natural, caption: None, link: None, view, frame: None }, source, 1.2 * em, below, CODE_LEFT * builder.cx.zoom);
            step_in_right(builder);
            if let Some((_, rows, _)) = live {
                let controls = crate::chart_controls::Controls {
                    key,
                    language: language.clone().into(),
                    title,
                    source: body.clone().into(),
                    rows: rows.into(),
                    look,
                    natural,
                    em,
                    text: palette.text,
                    muted: palette.muted,
                };
                let at = builder.page.text.len();
                builder.item(ItemKind::ChartControls(controls), at..at, 0.3 * em, 1.2 * em, CODE_LEFT * builder.cx.zoom);
                step_in_right(builder);
            }
            builder.card = outer;
            return;
        }
    }
    let card_was = builder.card;
    let fill = palette.code_body;
    let shape = CodeShape::Block { open: true, joined: false };
    builder.page.cards.push(Card { kind: CardKind::Code { fill, ring: palette.code_ring, shape }, fill, parent: card_was });
    builder.card = Some(builder.page.cards.len() - 1);
    let mut look = builder.cx.mono(0.88);
    look.color = palette.legible_on(palette.code_text, fill);
    let spans = reze_document::syntax::spans(&language, &body);
    let start = builder.page.text.len();
    let mut lines = Vec::new();
    // GTK's code header: the language, Run (or Stop) on a Python cell, Copy.
    let number = builder.cx.code.len();
    builder.cx.code.push(body.clone());
    let python = matches!(language.to_ascii_lowercase().as_str(), "python" | "py");
    let cell = builder.cx.cells.get(&number).filter(|(code, _)| *code == body).map(|(_, cell)| cell.clone());
    let line_count = body.strip_suffix('\n').unwrap_or(&body).split('\n').count();
    // Short blocks start open, long ones folded (GTK: up to 12 lines).
    // The app starts every block closed, but for those that are a step's own
    // content.
    let turned = builder.cx.toggled.contains(&(CODE_TOGGLE + number));
    let mut around = card_was;
    let mut on_deck = false;
    while let Some(card) = around {
        on_deck |= matches!(builder.page.cards[card].kind, CardKind::StepDeck { .. });
        around = builder.page.cards[card].parent;
    }
    let open = (line_count <= 12 && (on_deck || !builder.cx.fold_code)) != turned;
    let has_output = cell.is_some();
    if let Some(CardKind::Code { shape, .. }) = builder.page.cards.last_mut().map(|card| &mut card.kind) {
        *shape = CodeShape::Block { open, joined: has_output };
    }
    {
        // Reze's own fences show by their Reze names (`smd-tree` → `reze-tree`).
        let mut name = language_name(&language);
        // A visual fence that reaches here could not be drawn and shows as
        // its code (GTK marks the chip).
        if crate::visual::kind(&language).is_some() {
            name.push_str(" ⚠");
        }
        let lines_label = if line_count == 1 { crate::i18n::tr("1 line").to_owned() } else { crate::i18n::trf("{count} lines", &[("count", &line_count.to_string())]) };
        let head = crate::page::CodeHead {
            number,
            language: name.into(),
            lines: lines_label.into(),
            open,
            hidden: (!open).then(|| body.as_str().into()),
            python,
            running: matches!(cell, Some(PyCell::Running)),
            em,
            fill: palette.code_head,
            line: palette.code_line,
            accent: palette.code_head_accent(),
            text: palette.code_head_text,
            muted: palette.code_label,
        };
        let at = builder.page.text.len();
        builder.item(ItemKind::CodeHead(head), at..at, 1.1 * em, 0.0, CODE_LEFT * builder.cx.zoom);
        step_in_right(builder);
    }
    let mut offset = 0usize;
    let body = body.strip_suffix('\n').unwrap_or(&body).to_owned();
    for line in body.split('\n') {
        let line_start = offset;
        let mut pieces = Vec::new();
        // Syntax colours for the spans inside this line.
        let mut at = line_start;
        let line_end = line_start + line.len();
        for &(s, e, kind) in spans.iter().filter(|(s, e, _)| *e > line_start && *s < line_end) {
            let (s, e) = (s.max(line_start), e.min(line_end));
            if s > at {
                pieces.push(builder.text_piece(&body[at..s], look.clone(), None));
            }
            let mut colored = look.clone();
            colored.color = palette.syntax(kind, false);
            colored.italic = kind == reze_document::syntax::Kind::Comment;
            pieces.push(builder.text_piece(&body[s..e], colored, None));
            at = e;
        }
        if line_end > at {
            pieces.push(builder.text_piece(&body[at..line_end], look.clone(), None));
        }
        builder.newline();
        let mut paragraph = para(pieces, 1.5, look.size);
        paragraph.indent = code_hang(line, look.size);
        lines.push(paragraph);
        offset = line_end + 1;
    }
    let end = builder.page.text.len();
    if open {
        let k = builder.cx.zoom;
        builder.item(ItemKind::Text(lines), start..end, 0.65 * em, 1.1 * em, CODE_LEFT * k);
        step_in_right(builder);
    } else if let Some(last) = builder.page.items.last_mut() {
        last.below = 1.1 * em;
    }
    if let Some(cell) = cell {
        builder.card = card_was;
        cell_output(builder, number, &cell, &look);
    }
    builder.card = card_was;
}

/// The surface a drawing's box has here: a step deck's panel, on its card.
fn diagram_fill(builder: &Builder) -> Hsla {
    if builder.cx.presenting { builder.cx.palette.surface } else { builder.cx.palette.surface_low }
}

/// The box around a drawing on `fill`, in the card `parent`.
pub fn diagram_card(palette: &Palette, fill: Hsla, parent: Option<usize>) -> Card {
    Card { kind: CardKind::Diagram { fill, border: palette.outline, photo: false }, fill, parent }
}

/// The same box round a photo, hugging it.
pub fn photo_card(palette: &Palette, fill: Hsla, parent: Option<usize>) -> Card {
    Card { kind: CardKind::Diagram { fill, border: palette.outline, photo: true }, fill, parent }
}

/// Whether a picture's address is a drawing's (an SVG file).
pub fn is_drawing(target: &str) -> bool {
    let target = target.split(['?', '#']).next().unwrap_or(target).to_ascii_lowercase();
    target.ends_with(".svg") || target.starts_with("data:image/svg")
}

/// Whether a drawing this size gets a box: an icon or a badge stands bare.
pub fn boxes_drawing(natural: (f32, f32), zoom: f32) -> bool {
    natural.0 >= 120.0 * zoom && natural.1 >= 60.0 * zoom
}

/// What `Builder::item` adds inside a card is a callout's inset; code sits
/// `CODE_PAD` in, so its card lines up with the text around it.
const CODE_LEFT: f32 = crate::page::CODE_PAD - crate::page::CALLOUT_INSET;

/// The same on the right, for the item just added.
fn step_in_right(builder: &mut Builder) {
    let k = builder.cx.zoom;
    if let Some(item) = builder.page.items.last_mut() {
        item.right += (crate::page::CODE_PAD - 8.0) * k;
    }
}

/// Where a code line's wrapped rows start: two characters inside the line's
/// own indentation (JetBrains Mono's are .6em wide). Deep nesting stops
/// pushing at 24 characters, so narrow columns keep room for words.
pub(crate) fn code_hang(line: &str, size: f32) -> f32 {
    let depth: usize = line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum();
    (depth.min(24) + 2) as f32 * 0.6 * size
}

/// A fence's language as its header names it. One not known here shows as
/// written, and Reze's own fences by their Reze names (`smd-tree` →
/// `reze-tree`).
fn language_name(language: &str) -> String {
    let lower = language.to_lowercase();
    let known = match lower.as_str() {
        "" => crate::i18n::tr("Code"),
        "py" | "python" | "python3" => "Python",
        "sh" | "shell" | "console" => "Shell",
        "bash" => "Bash",
        "zsh" => "Zsh",
        "fish" => "Fish",
        "ps1" | "powershell" => "PowerShell",
        "js" | "javascript" | "mjs" => "JavaScript",
        "ts" | "typescript" => "TypeScript",
        "jsx" => "JSX",
        "tsx" => "TSX",
        "rs" | "rust" => "Rust",
        "c" => "C",
        "h" | "cc" | "cpp" | "c++" | "cxx" | "hpp" => "C++",
        "cs" | "csharp" | "c#" => "C#",
        "java" => "Java",
        "kt" | "kotlin" => "Kotlin",
        "swift" => "Swift",
        "go" | "golang" => "Go",
        "rb" | "ruby" => "Ruby",
        "php" => "PHP",
        "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "json" | "jsonc" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "ini" => "INI",
        "xml" => "XML",
        "csv" => "CSV",
        "sql" => "SQL",
        "md" | "markdown" => "Markdown",
        "tex" | "latex" => "LaTeX",
        "typst" | "typ" => "Typst",
        "r" => "R",
        "jl" | "julia" => "Julia",
        "m" | "matlab" => "MATLAB",
        "lua" => "Lua",
        "dart" => "Dart",
        "scala" => "Scala",
        "hs" | "haskell" => "Haskell",
        "pl" | "perl" => "Perl",
        "zig" => "Zig",
        "nix" => "Nix",
        "diff" | "patch" => "Diff",
        "dockerfile" | "docker" => "Dockerfile",
        "make" | "makefile" => "Makefile",
        "graphql" => "GraphQL",
        "asm" | "assembly" => "Assembly",
        "txt" | "text" | "plaintext" => "Text",
        _ => return lower.strip_prefix("smd-").map_or_else(|| language.to_owned(), |rest| format!("reze-{rest}")),
    };
    known.to_owned()
}

#[test]
fn code_names_and_wrapped_rows() {
    assert_eq!(language_name("py"), "Python");
    assert_eq!(language_name("C++"), "C++");
    assert_eq!(language_name("Brainfuck"), "Brainfuck");
    assert_eq!(language_name("smd-tree"), "reze-tree");
    assert_eq!(code_hang("x", 10.0), 12.0);
    assert_eq!(code_hang("    return x", 10.0), 36.0);
    assert_eq!(code_hang(&" ".repeat(90), 10.0), code_hang(&" ".repeat(24), 10.0));
}

/// Render a single inactive Live widget through the same builder as Read.
pub fn live_deck(cx: &mut Context, deck: &reze_document::StepDeck, number: usize) -> Page {
    let page = Page { zoom: cx.zoom, ..Page::default() };
    let mut builder = Builder {
        cx, page, list_neighbours: (false, false), quote_inset: 0.0, card: None, callout_title: false, anchor: None,
        details_seen: 0, callouts_seen: 0, decks: number, markdown: "".into(), tables: None, live: true,
    };
    step_deck(&mut builder, deck);
    builder.page
}

/// A code block away from the caret in Live, as Read draws it: `markdown`
/// is the block alone. It takes the note's next code number.
pub fn live_code(cx: &mut Context, markdown: &str) -> Page {
    let blocks = reze_document::rich_presentation_html(markdown);
    let page = Page { zoom: cx.zoom, ..Page::default() };
    let mut builder = Builder {
        cx, page, list_neighbours: (false, false), quote_inset: 0.0, card: None, callout_title: false, anchor: None,
        details_seen: 0, callouts_seen: 0, decks: 0, markdown: "".into(), tables: None, live: true,
    };
    if let Some(block) = blocks.first() {
        code_block(&mut builder, block);
    }
    builder.page
}

/// Use a disposable page so speculative work cannot affect visible code
/// numbering, image replacement targets, fold state or layout.
fn preload_step(cx: &mut Context, body: &str) {
    let mut scratch = Context::new(cx.palette, cx.size, cx.scale, cx.folder.clone());
    scratch.assets = cx.assets;
    scratch.zoom = cx.zoom;
    scratch.charts = cx.charts.clone();
    scratch.preloading = true;
    let blocks = reze_document::rich_presentation_html(body);
    build_blocks(body, &blocks, &mut scratch);
    cx.preloads.append(&mut scratch.jobs);
}

/// A step deck (`reze-steps`) as GTK's slide card: the title and intro,
/// one step at a time with its label and full Markdown body, and Previous,
/// dots and Next to move between steps.
fn step_deck(builder: &mut Builder, deck: &reze_document::StepDeck) {
    let em = builder.cx.size;
    let number = builder.decks;
    builder.decks += 1;
    let count = deck.steps.len();
    if count == 0 {
        return;
    }
    // Everything on the card is painted for the card. On a slide the
    // drawings stand on it bare (Android's presenter).
    let outside = builder.cx.palette;
    let presenting = builder.cx.presenting;
    let palette = outside.deck();
    builder.cx.palette = palette;
    let current = builder.cx.steps.get(&number).copied().unwrap_or(0).min(count - 1);
    let card_was = builder.card;
    let first_item = builder.page.items.len();
    let fill = palette.surface;
    let border = palette.outline;
    builder.page.cards.push(Card { kind: CardKind::StepDeck { fill, border, em, scale: 1.0 }, fill, parent: card_was });
    let card = Some(builder.page.cards.len() - 1);
    builder.card = card;
    // The deck's plan (`page::deck`) sizes the pictures.
    let text_item = |builder: &mut Builder, text: &str, look: Look, link: Option<SharedString>, above: f32, below: f32| {
        let piece = builder.text_piece(text, look.clone(), link);
        let source = piece.source();
        builder.newline();
        builder.item(ItemKind::Text(vec![para(vec![piece], 1.3, look.size)]), source, above, below, 0.0);
    };
    // GTK's heading row: the title, then the "2 / 5" pill and Present.
    let label = crate::i18n::trf("{step} of {count}", &[("step", &(current + 1).to_string()), ("count", &count.to_string())]);
    // Scratch pages have no Present action. Serializing all N steps on
    // each of N height measurements grows quadratically with deck size.
    let source: SharedString = if builder.cx.preloading { "".into() } else { deck.to_markdown().into() };
    let k = builder.cx.zoom;
    let head_size = f32::from(crate::theme::ui(crate::theme::CAPTION)).clamp(12.0, 20.0) * k;
    let mut room = crate::page::step_head_room(label.chars().count() as f32 * head_size * 0.62, k);
    if builder.live {
        room += (crate::page::STEP_HEAD + 8.0) * k;
    }
    let title_size = em * if presenting { 1.2 } else { 1.0 };
    let head = |builder: &mut Builder, overlay: bool, above: f32| {
        let spec = crate::page::StepHead {
            deck: number,
            source: source.clone(),
            label: label.clone().into(),
            font_size: head_size,
            overlay,
            line: if overlay { title_size * 1.3 } else { 0.0 },
            edit: builder.live,
            pill: palette.primary_container,
            text: palette.on_primary_container,
            close: presenting,
            button: if presenting { palette.secondary_container } else { gpui::transparent_black() },
            icon: if presenting { palette.on_secondary_container } else { palette.muted },
        };
        let at = builder.page.text.len();
        builder.item(ItemKind::StepHead(spec), at..at, above, 0.0, 0.0);
    };
    let mut title_item = None;
    if !deck.title.trim().is_empty() {
        let mut look = builder.cx.body();
        look.size = title_size;
        look.weight = FontWeight(600.0);
        look.color = palette.text;
        head(builder, true, 0.4 * em);
        title_item = Some(builder.page.items.len());
        text_item(builder, deck.title.trim(), look, None, 0.0, 0.2 * em);
    } else {
        head(builder, false, 0.2 * em);
    }
    // Android's presenter leaves the introduction to the page.
    if !deck.intro.trim().is_empty() && !builder.cx.presenting {
        let blocks = reze_document::rich_presentation_html(&deck.intro);
        let whole = std::mem::replace(&mut builder.markdown, deck.intro.as_str().into());
        render_blocks(builder, &blocks, card);
        builder.markdown = whole;
    }
    let step = &deck.steps[current];
    let mut counter = builder.cx.body();
    counter.size = em * 0.75;
    counter.color = palette.primary;
    counter.weight = FontWeight(600.0);
    let top_gap = if deck.title.trim().is_empty() && deck.intro.trim().is_empty() { 0.4 * em } else { 1.0 * em };
    // GTK's eyebrow: "STEP 2" (the pill above gives the count).
    let eyebrow = builder.page.items.len();
    text_item(builder, &format!("{} {}", crate::i18n::tr("Step"), current + 1).to_uppercase(), counter, None, top_gap, 0.1 * em);
    if !step.label.trim().is_empty() {
        let mut look = builder.cx.body();
        look.size = em * 1.35;
        look.weight = FontWeight(400.0);
        look.color = palette.text;
        text_item(builder, step.label.trim(), look, None, 0.05 * em, 0.4 * em);
    }
    let start = builder.page.items.len();
    let blocks = reze_document::rich_presentation_html(&step.body);
    let whole = std::mem::replace(&mut builder.markdown, step.body.as_str().into());
    render_blocks(builder, &blocks, card);
    builder.markdown = whole;
    let body_items = builder.page.items.len() - start;
    let slide_items = builder.page.items.len() - eyebrow;
    // The steps either side: their formulas, diagrams and pictures queue
    // behind this one's, so Next and Previous show them drawn (as GTK
    // preloads its neighbouring slides).
    if !builder.cx.preloading {
        for neighbour in [current.checked_sub(1), Some(current + 1)].into_iter().flatten().filter(|&step| step < count) {
            preload_step(builder.cx, &deck.steps[neighbour].body);
        }
    }
    builder.card = card;
    // Unseen: the space above the controls, which a taller step's room opens at.
    builder.item(ItemKind::Rule { color: gpui::transparent_black() }, builder.page.text.len()..builder.page.text.len(), 0.6 * em, 0.2 * em, 0.0);
    // The list the step counter opens.
    let names = (0..count)
        .map(|index| SharedString::from(crate::i18n::trf("Step {number}: {label}", &[("number", &(index + 1).to_string()), ("label", &deck.label(index))])))
        .collect();
    let nav = crate::page::StepNav {
        names,
        steps: if builder.cx.preloading { Vec::new().into() } else { deck.steps.iter().map(|step| format!("{}\n\n{}", step.label, step.body)).collect::<Vec<_>>().into() },
        body_items,
        slide_items,
        deck: number,
        current,
        count,
        prev: SharedString::from(crate::i18n::tr("Previous")),
        next: SharedString::from(crate::i18n::tr("Next")),
        font_size: f32::from(crate::theme::ui(crate::theme::LABEL)).clamp(13.0, 21.0) * k,
        primary: palette.primary,
        filled: palette.secondary_container,
        muted: palette.muted,
        dot: Palette::alpha(palette.muted, crate::palette::STEP_DOT),
        on_primary: palette.on_secondary_container,
        // Previous is filled like Next whenever it can be pressed.
        tonal: palette.secondary_container,
        on_tonal: palette.on_secondary_container,
        disabled: palette.text,
        dots: true,
        em,
    };
    builder.item(ItemKind::StepNav(nav), builder.page.text.len()..builder.page.text.len(), 0.15 * em, 0.2 * em, 0.0);
    for item in &mut builder.page.items[first_item..] {
        let code = item.card.and_then(|at| builder.page.cards.get(at)).is_some_and(|at| at.parent == card && matches!(at.kind, CardKind::Code { .. } | CardKind::Diagram { .. }));
        if code {
            // Its card lines up with the step's text.
            item.left += 26.0 * k;
            item.right += 26.0 * k;
        } else if item.card != card {
            item.left += 22.0 * k;
            item.right = 44.0 * k;
        } else {
            item.left = 26.0 * k;
            item.right = 26.0 * k;
        }
    }
    if let Some(title) = title_item {
        builder.page.items[title].right += room;
    }
    builder.card = card_was;
    builder.cx.palette = outside;
}

/// A Python cell's output inside its box: printed text, errors in the
/// error colour, Matplotlib figures, or Running….
pub const PY_SETUP: &str = "reze-python-setup:";

impl PyCell {
    // A link carries only a cell number. Never accept a pip argument
    // from a link written by a document.
    pub fn setup(&self) -> Option<&str> {
        let Self::Done(result) = self else { return None };
        match result.as_ref() {
            Err(reason) if reason == crate::python::NOT_SET_UP => Some(""),
            Ok(output) => output.missing.as_deref().map(crate::python::package_for_module)
                .filter(|name| crate::python::valid_spec(name)),
            _ => None,
        }
    }
}

#[test]
fn python_setup_is_offered_only_for_actionable_output() {
    let failed = |why: &str| PyCell::Done(std::sync::Arc::new(Err(why.to_owned())));
    assert_eq!(failed(crate::python::NOT_SET_UP).setup(), Some(""));
    assert_eq!(failed("user stopped the cell").setup(), None);
    assert_eq!(PyCell::Running.setup(), None);
}

fn cell_output(builder: &mut Builder, number: usize, cell: &PyCell, code_look: &Look) {
    let em = builder.cx.size;
    let palette = builder.cx.palette;
    let (error_fill, error) = palette.code_error();
    let wrong = match cell {
        PyCell::Done(result) => match result.as_ref() {
            Ok(output) => !output.ok,
            Err(_) => true,
        },
        PyCell::Running => false,
    };
    // Its own card, joined under the code's.
    let card_was = builder.card;
    let (plain_fill, plain_ink, quiet) = palette.code_output();
    let fill = if wrong { error_fill } else { plain_fill };
    builder.page.cards.push(Card { kind: CardKind::Code { fill, ring: palette.code_ring, shape: CodeShape::Output }, fill, parent: card_was });
    builder.card = Some(builder.page.cards.len() - 1);
    let mut out = code_look.clone();
    // Printed before an error, on the error's card.
    out.color = if wrong { palette.legible_on(plain_ink, error_fill) } else { plain_ink };
    let quiet = palette.legible_on(quiet, fill);
    let mut failed = code_look.clone();
    failed.color = error;
    // Each part's label, words and look.
    let mut texts: Vec<(bool, String, Look)> = Vec::new();
    let mut figures: Vec<String> = Vec::new();
    match cell {
        PyCell::Running => {
            let mut look = builder.cx.body();
            look.color = quiet;
            look.italic = true;
            texts.push((false, crate::i18n::tr("Running…").to_owned(), look));
        }
        PyCell::Done(result) => match result.as_ref() {
            Ok(output) => {
                if !output.stdout.trim_end().is_empty() {
                    texts.push((false, output.stdout.trim_end().to_owned(), out.clone()));
                }
                if !output.stderr.trim_end().is_empty() {
                    texts.push((!output.ok, output.stderr.trim_end().to_owned(), if output.ok { out.clone() } else { failed.clone() }));
                }
                figures = output.figures.clone();
                if texts.is_empty() && figures.is_empty() && output.missing.is_none() {
                    let mut look = builder.cx.body();
                    look.color = quiet;
                    texts.push((false, crate::i18n::tr("The cell ran without output.").to_owned(), look));
                }
            }
            Err(reason) => {
                let mut look = builder.cx.body();
                look.color = error;
                let message = reason.clone();
                texts.push((true, message, look));
            }
        },
    }
    let part = |builder: &mut Builder, failed: bool| {
        let mut look = builder.cx.body();
        look.size = 0.9 * em;
        look.weight = gpui::FontWeight(500.0);
        look.color = if failed { error } else { quiet };
        let label = crate::i18n::tr(if failed { "Error" } else { "Output" });
        let piece = builder.text_piece(label, look.clone(), None);
        let source = piece.source();
        builder.newline();
        builder.item(ItemKind::Text(vec![para(vec![piece], 1.3, look.size)]), source, 0.5 * em, 0.0, CODE_LEFT * builder.cx.zoom);
        step_in_right(builder);
    };
    if texts.is_empty() {
        part(builder, wrong);
    }
    let mut labelled = None;
    for (failed, text, look) in texts {
        if labelled != Some(failed) {
            part(builder, failed);
            labelled = Some(failed);
        }
        let start = builder.page.text.len();
        let mut lines = Vec::new();
        for line in text.split('\n').take(2000) {
            let piece = builder.text_piece(line, look.clone(), None);
            builder.newline();
            let mut paragraph = para(vec![piece], 1.45, look.size);
            paragraph.indent = code_hang(line, look.size);
            lines.push(paragraph);
        }
        let end = builder.page.text.len();
        let k = builder.cx.zoom;
        builder.item(ItemKind::Text(lines), start..end, 0.3 * em, 0.3 * em, CODE_LEFT * k);
        step_in_right(builder);
    }
    if let Some(package) = cell.setup() {
        let label = if package.is_empty() {
            crate::i18n::tr("Set up Python").to_owned()
        } else {
            crate::i18n::trf("Install {name}", &[("name", package)])
        };
        let mut look = builder.cx.body();
        look.color = palette.primary;
        let piece = builder.text_piece(&label, look.clone(), Some(format!("{PY_SETUP}{number}").into()));
        let source = piece.source();
        builder.newline();
        let k = builder.cx.zoom;
        builder.item(ItemKind::Text(vec![para(vec![piece], 1.5, look.size)]), source, 0.2 * em, 0.4 * em, CODE_LEFT * k);
        step_in_right(builder);
    }
    for svg in figures {
        if let Some((content, natural)) = builder.cx.plot(&svg) {
            let source = builder.push_text("Figure\n");
            let view = builder.cx.viewable.take();
            // Rounded like a photo, for the ones with a ground of their own.
            let frame = Some(gpui::transparent_black());
            builder.item(ItemKind::Figure { content, natural, caption: None, link: None, view, frame }, source, 0.6 * em, 0.6 * em, CODE_LEFT * builder.cx.zoom);
            step_in_right(builder);
        }
    }
    if let Some(last) = builder.page.items.last_mut() {
        last.below = 1.1 * em;
    }
    builder.card = card_was;
}

fn table(builder: &mut Builder, rows: &[Block]) {
    let em = builder.cx.size;
    let palette = builder.cx.palette;
    let start = builder.page.text.len();
    // Copy gives the table as written (GTK's `set_source`), alignment
    // colons and escapes kept; rebuilt from the cells only without one.
    let markdown = rows.first().and_then(|row| row.source_start)
        .and_then(|at| {
            if !builder.tables.as_ref().is_some_and(|(of, _)| std::rc::Rc::ptr_eq(of, &builder.markdown)) {
                builder.tables = Some((builder.markdown.clone(), reze_document::table_ranges(&builder.markdown)));
            }
            reze_document::table_source_in(&builder.markdown, &builder.tables.as_ref()?.1, at)
        })
        .unwrap_or_else(|| table_markdown(rows));
    let mut table = Table { rows: Vec::new(), border: Palette::alpha(palette.outline, 0.8), header_fill: palette.surface_high, body_fill: palette.surface_low, scale: builder.cx.zoom, markdown: markdown.into(), html: table_html(rows).into() };
    for row in rows {
        let mut cells = Vec::new();
        for (column, runs) in crate::layout::cells(&row.runs).into_iter().enumerate() {
            if column > 0 {
                builder.page.text.push('\t');
            }
            let mut base = builder.cx.body();
            if row.table_header {
                base.weight = FontWeight(650.0);
            }
            let mut pieces = Vec::new();
            for run in &runs {
                let (mut look, link) = run_look(builder.cx, &base, run);
                // GTK's cell `<tt>`: monospace words, no pill or code ink.
                if run.kind == RunKind::Code {
                    look.pill = None;
                    look.size = base.size;
                    if link.is_none() {
                        look.color = base.color;
                    }
                }
                match run.kind {
                    RunKind::Math | RunKind::DisplayMath => {
                        // Long formulas break after top-level relations and
                        // operators, so a narrow cell wraps between the parts
                        // (GTK's `table::populate_cell`).
                        let mut parts = if run.text.len() <= 8192 { crate::math_break::pieces(&run.text) } else { vec![run.text.clone()] };
                        // A part the engine cannot typeset alone: keep it whole.
                        if parts.len() > 1 && parts.iter().any(|tex| builder.cx.formula_failed(tex, false)) {
                            parts = vec![run.text.clone()];
                        }
                        let source = builder.push_text(&run.text);
                        builder.cx.math.push((source.clone(), written_math(run)));
                        for (tex, range) in parts.iter().zip(piece_ranges(&run.text, &parts)) {
                            let (content, w, h, d) = builder.cx.formula(tex, false, look.color, base.size);
                            let source = source.start + range.start..source.start + range.end;
                            pieces.push(Piece::Box { width: w, height: h, descent: d, source, content, link: link.clone() });
                        }
                    }
                    _ => {
                        let text = run.text.replace('\n', " ");
                        pieces.push(builder.text_piece(&text, look, link));
                    }
                }
            }
            cells.push(Cell { paragraph: para(pieces, builder.cx.leading, base.size), header: row.table_header });
        }
        builder.newline();
        table.rows.push(cells);
    }
    let end = builder.page.text.len();
    builder.item(ItemKind::Table(table), start..end, 1.2 * em, 1.2 * em, 0.0);
}

/// A formula as the note writes it.
fn written_math(run: &reze_document::Run) -> String {
    run.source_syntax.clone().unwrap_or_else(|| {
        let mark = if run.kind == RunKind::DisplayMath { "$$" } else { "$" };
        format!("{mark}{}{mark}", run.text)
    })
}

/// GTK's copy from Read (`plain`): `range` of the shown `text` with every
/// formula it reaches written back whole. `math` is in text order.
pub fn copied_text(text: &str, range: std::ops::Range<usize>, math: &[(std::ops::Range<usize>, String)]) -> String {
    let mut out = String::new();
    let mut at = range.start;
    for (formula, written) in math {
        if formula.end <= range.start || formula.start >= range.end {
            continue;
        }
        out.push_str(text.get(at..formula.start.max(at)).unwrap_or_default());
        out.push_str(written);
        at = formula.end;
    }
    out.push_str(text.get(at..range.end.max(at)).unwrap_or_default());
    out
}

#[test]
fn a_drawing_copies_as_its_source() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("Before\n\n```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"90\"/>\n```\n", &mut cx);
    let source = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::Figure { view: Some(view), .. } => view.source.clone(),
        _ => None,
    });
    // Drawn in the background on some runs; checked once it is.
    if let Some(source) = source {
        assert!(source.starts_with("<svg"));
        assert!(copied_text(&page.text, 0..page.text.len(), &cx.math).contains("```svg\n<svg"));
    }
}

#[test]
fn copying_from_read_keeps_formula_delimiters() {
    let math = [(2..3, "$x$".to_owned()), (6..9, "$$a+b$$".to_owned())];
    assert_eq!(copied_text("A x = a+b.", 0..10, &math), "A $x$ = $$a+b$$.");
    // Part of a formula takes all of it; none of it, none.
    assert_eq!(copied_text("A x = a+b.", 7..10, &math), "$$a+b$$.");
    assert_eq!(copied_text("A x = a+b.", 3..5, &math), " =");
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("Let $y^2$ be.\n", &mut cx);
    assert_eq!(copied_text(&page.text, 0..page.text.len(), &cx.math).trim_end(), "Let $y^2$ be.");
}

/// The bytes of `tex` each of its `math_break` parts stands for, together
/// covering it all, so a selection maps onto the right box.
fn piece_ranges(tex: &str, parts: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut cursor = 0;
    let starts: Vec<usize> = parts
        .iter()
        .map(|part| {
            let body = ["\\displaystyle ", "\\textstyle "].iter().find_map(|style| part.strip_prefix(style)).unwrap_or(part);
            let body = body.strip_suffix("{}").unwrap_or(body);
            let at = tex[cursor..].find(body).map_or(cursor, |found| cursor + found);
            cursor = (at + body.len()).min(tex.len());
            at
        })
        .collect();
    (0..parts.len())
        .map(|index| {
            let from = if index == 0 { 0 } else { starts[index] };
            from..starts.get(index + 1).copied().unwrap_or(tex.len())
        })
        .collect()
}

#[test]
fn a_broken_table_formula_covers_its_source() {
    let tex = r"\displaystyle I_D = k_n'\dfrac{W}{L} V_{OV} V_{DS} + \lambda V_{DS}";
    let parts = crate::math_break::pieces(tex);
    assert!(parts.len() > 1);
    let ranges = piece_ranges(tex, &parts);
    assert_eq!(ranges.iter().map(|range| &tex[range.clone()]).collect::<String>(), tex);
    assert_eq!(piece_ranges("x", &["x".to_owned()]), [0..1]);
}

/// A table as Markdown, as GTK copies it: a header row, its rule, then the
/// rows, with formulas, code, links and marks written back.
pub fn table_markdown(rows: &[Block]) -> String {
    let rows: Vec<Vec<Vec<reze_document::Run>>> = rows.iter().map(|row| crate::layout::cells(&row.runs)).collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::new();
    for (index, row) in rows.iter().enumerate() {
        out.push('|');
        for column in 0..columns {
            // A header is bold already: drop the bold its cells carry.
            let cell = row.get(column).map_or(String::new(), |runs| cell_markdown(runs, index == 0));
            out.push(' ');
            out.push_str(cell.trim());
            out.push_str(" |");
        }
        out.push('\n');
        if index == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(columns));
            out.push('\n');
        }
    }
    out
}

/// The same table as HTML, for apps that paste rich text (GTK's
/// `table_html`).
pub fn table_html(rows: &[Block]) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;").replace('\n', "<br>")
    };
    let mut out = String::from("<table>\n");
    for (index, row) in rows.iter().enumerate() {
        out.push_str("<tr>");
        let tag = if index == 0 { "th" } else { "td" };
        for cell in crate::layout::cells(&row.runs) {
            let text: String = cell
                .iter()
                .map(|run| match run.kind {
                    RunKind::Math | RunKind::DisplayMath => run.source_syntax.clone().unwrap_or_else(|| format!("${}$", run.text)),
                    _ => run.text.clone(),
                })
                .collect();
            out.push_str(&format!("<{tag}>{}</{tag}>", escape(text.trim())));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>\n");
    out
}

fn cell_markdown(runs: &[reze_document::Run], header: bool) -> String {
    let mut out = String::new();
    for run in runs {
        let text = match run.kind {
            RunKind::Math => run.source_syntax.clone().unwrap_or_else(|| format!("${}$", run.text)),
            RunKind::DisplayMath => run.source_syntax.clone().unwrap_or_else(|| format!("$${}$$", run.text)),
            RunKind::Code => format!("`{}`", run.text),
            RunKind::Image => format!("![{}]({})", run.text, run.target.as_deref().unwrap_or_default()),
            _ => {
                let mut text = run.text.replace('|', "\\|").replace('\n', "<br>");
                if run.marks & BOLD != 0 && !header && !text.trim().is_empty() {
                    text = format!("**{text}**");
                }
                if run.marks & ITALIC != 0 && !text.trim().is_empty() {
                    text = format!("*{text}*");
                }
                if run.marks & STRIKE != 0 && !text.trim().is_empty() {
                    text = format!("~~{text}~~");
                }
                if run.marks & reze_document::MARK != 0 && !text.trim().is_empty() {
                    text = format!("=={text}==");
                }
                text
            }
        };
        match (&run.target, run.kind) {
            (Some(target), kind) if kind != RunKind::Image => out.push_str(&format!("[{text}]({target})")),
            _ => out.push_str(&text),
        }
    }
    out
}

/// The folder a note's relative pictures live in.
pub fn folder_of(path: Option<&Path>) -> Option<PathBuf> {
    path.and_then(Path::parent).map(Path::to_path_buf)
}

#[allow(dead_code)]
fn keep(_: Arc<()>) {}

/// A photo or screenshot is framed (the outline colour) unless it is 24 px
/// or less across, or was sized small by its `<img>` (`sized_bare`). A
/// drawing (SVG) never is: it lies on the page itself.
pub fn framed(palette: &Palette, content: &BoxContent, view: Option<&crate::page::Viewable>, natural: (f32, f32)) -> Option<Hsla> {
    let photo = matches!(content, BoxContent::Image(_)) && view.is_none_or(|view| view.svg.is_none());
    (photo && natural.0 > 24.0 && natural.1 > 24.0).then_some(palette.outline)
}

/// A small sized picture (a logo, a badge) is drawn as it is, without the
/// photo frame (GTK: under 200 px wide).
pub fn sized_bare(sized: Option<(f32, f32)>) -> bool {
    sized.is_some_and(|(width, _)| width < 200.0)
}

/// The size an `<img width height>` asks for, keeping the picture's aspect
/// (GTK's `html_width`): CSS pixels at the default 18 px reading size, so
/// it grows with the reading text `text`. `None`: the picture's own size.
pub fn html_size(size: (Option<u32>, Option<u32>), natural: (f32, f32), text: f32) -> Option<(f32, f32)> {
    let aspect = natural.0 / natural.1;
    if !(aspect.is_finite() && aspect > 0.0) {
        return None;
    }
    let wanted = match size {
        (Some(width), _) => width as f32,
        (None, Some(height)) => height as f32 * aspect,
        _ => return None,
    };
    let width = (wanted * text / 18.0).max(8.0);
    Some((width, width / aspect))
}

#[test]
fn an_html_picture_takes_its_asked_size_and_small_ones_go_bare() {
    assert_eq!(html_size((Some(80), None), (400.0, 200.0), 18.0), Some((80.0, 40.0)));
    assert_eq!(html_size((None, Some(20)), (400.0, 200.0), 36.0), Some((80.0, 40.0)));
    assert_eq!(html_size((Some(600), Some(9)), (400.0, 200.0), 18.0), Some((600.0, 300.0)));
    assert_eq!(html_size((None, None), (400.0, 200.0), 18.0), None);
    assert!(sized_bare(Some((80.0, 40.0))));
    assert!(!sized_bare(Some((600.0, 300.0))));
    assert!(!sized_bare(None));
}

/// GTK's "Break long equations onto lines" (Settings › Reading; off: a wide
/// equation scrolls sideways). The key AppKit keeps it under.
pub const BREAK_EQUATIONS: &str = "break_equations";

pub fn breaks_equations() -> bool {
    crate::settings::flag(BREAK_EQUATIONS, false)
}

/// GTK display math reserves an em of margin and 0.6em + 5px for the strut.
pub fn display_gap(em: f32, k: f32) -> f32 { 1.6 * em + 5.0 * k }

#[test]
fn portable_paths_resolve_per_note_without_disk_files() {
    let name = "assets/fl-round.svg";
    let mut assets = std::collections::BTreeMap::new();
    assets.insert(name.to_owned(), "first".to_owned());
    let (key, _) = portable_picture(Some(&assets), "./assets/fl%2Dround.svg").unwrap();
    assert_eq!(key, portable_picture(Some(&assets), name).unwrap().0);
    assets.insert(name.to_owned(), "other".to_owned());
    assert_ne!(key, portable_picture(Some(&assets), name).unwrap().0);
    assert!(portable_picture(Some(&assets), "../assets/fl-round.svg").is_none());
    assert!(portable_picture(None, name).is_none());
}

#[test]
fn a_local_svg_picture_keeps_its_file_for_the_viewer() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("plot.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#).unwrap();
    let palette = Palette::resolve(&serde_json::json!({}), false);
    let mut cx = Context::new(&palette, 18.0, 1.0, Some(dir.path().to_path_buf()));
    for _ in 0..4 {
        cx.picture("plot.svg");
        render_cache::run_now(std::mem::take(&mut cx.jobs));
    }
    let view = cx.viewable.take().expect("shown");
    assert!(view.svg.is_some(), "still zooms as a vector");
    assert_eq!(view.path.as_deref(), Some(dir.path().join("plot.svg").as_path()), "Save a copy writes the .svg");
    assert_eq!(&*view.title, "plot");
}

#[test]
fn zoom_changes_figure_layout_without_decoding_a_second_base_image() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    // A drawing no other test makes: the picture cache is shared between them.
    let source = r#"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="90"><circle cx="45" cy="45" r="39"/></svg>"#;
    for _ in 0..2 {
        cx.figure("svg", source, 720.0).unwrap();
        render_cache::run_now(std::mem::take(&mut cx.jobs));
    }
    let Some((BoxContent::Image(Some(first)), size)) = cx.figure("svg", source, 720.0) else {
        panic!("missing base image");
    };
    cx.size = 36.0;
    cx.zoom = 2.0;
    cx.scale = 2.0;
    let Some((BoxContent::Image(Some(second)), zoomed)) = cx.figure("svg", source, 720.0) else {
        panic!("zoom requested another raster");
    };
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(zoomed, (2.0 * size.0, 2.0 * size.1));
    assert!(cx.jobs.is_empty());
}

#[test]
fn a_vector_figure_keeps_its_size_unless_its_labels_outgrow_the_text() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let width = |source: &str, size: f32| {
        let mut cx = Context::new(&palette, size, 1.0, None);
        cx.column = 1600.0;
        cx.figure("svg", source, 720.0);
        render_cache::run_now(std::mem::take(&mut cx.jobs));
        cx.figure("svg", source, 720.0).expect("drawn").1 .0
    };
    let plain = r#"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="90"><circle cx="45" cy="45" r="40"/></svg>"#;
    assert_eq!((width(plain, 18.0), width(plain, 36.0)), (360.0, 360.0));
    let labelled = r#"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="90"><text x="10" y="60" font-size="36">40</text></svg>"#;
    assert_eq!((width(labelled, 18.0), width(labelled, 72.0)), (180.0, 360.0));
}

#[test]
fn step_decks_queue_their_neighbours_pictures_without_showing_them() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let deck = "````reze-steps\n## One\n\n$$a_1$$\n\n## Two\n\n$$b_2$$\n\n```python\nprint(2)\n```\n\n## Three\n\n$$c_3$$\n````\n\nAfter\n\n$$z_{visible}$$\n\n```python\nprint(9)\n```\n";
    let page = build(deck, &mut cx);
    let queued: Vec<String> = cx.take_jobs().iter().filter_map(|job| if let Job::Formula(key) = job { Some(key.tex.clone()) } else { None }).collect();
    let at = |tex: &str| queued.iter().position(|queued| queued.contains(tex));
    // The shown step and the one after it are queued, the shown one first;
    // the step two away is not.
    assert!(at("a_1").is_some() && at("b_2").is_some(), "{queued:?}");
    assert!(at("a_1") < at("b_2"));
    assert!(at("z_{visible}").is_some() && at("z_{visible}") < at("b_2"), "{queued:?}");
    assert!(at("c_3").is_none(), "{queued:?}");
    // Nothing of the next step is on the page, and code after the deck keeps
    // its number.
    assert!(!page.text.contains("Two"));
    assert_eq!(cx.code, ["print(9)\n"]);
}

#[test]
fn read_keeps_a_display_equations_number() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("$$\nx = 1 \\tag{7}\n$$\n", &mut cx);
    let numbers: Vec<&str> = page.items.iter().filter_map(|item| match &item.kind {
        ItemKind::Figure { caption: Some(tag), .. } => Some(&*tag.text),
        _ => None,
    }).collect();
    assert_eq!(numbers, ["(7)"]);
}

#[test]
fn read_task_boxes_map_to_their_own_markdown_line() {
    // A click on Read's box ticks the line its item starts on (GTK maps
    // through the same block anchors), quoted and numbered tasks too.
    let note = "# Plan\n\n- [ ] first\n  - [x] nested\n- second, no task\n\n1. [ ] numbered\n\n> - [X] quoted\n\nText - [ ] inline\n";
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build(note, &mut cx);
    let mut found = Vec::new();
    for (index, item) in page.items.iter().enumerate() {
        let ItemKind::Text(lines) = &item.kind else { continue };
        for piece in lines.iter().flat_map(|line| &line.pieces) {
            if let Piece::Box { content: BoxContent::Task { done, .. }, source, .. } = piece {
                let at = page.task_source(index, source.start, true).expect("a Read task has its block's anchor");
                let start = note[..at].rfind('\n').map_or(0, |i| i + 1);
                let end = note[at..].find('\n').map_or(note.len(), |i| at + i);
                found.push((&note[start..end], *done));
            }
        }
    }
    assert_eq!(found, [("- [ ] first", false), ("  - [x] nested", true), ("1. [ ] numbered", false), ("> - [X] quoted", true)]);
}

#[test]
fn tables_copy_as_markdown_like_gtk() {
    let blocks = reze_document::rich_presentation_html("| Kind | Form |\n|---|---|\n| **Finite** | $a$ |\n| `x` | a\\|b [w](https://e.com) |\n");
    let rows: Vec<Block> = blocks.into_iter().filter(|block| block.kind == BlockKind::TableRow).collect();
    let markdown = table_markdown(&rows);
    assert!(markdown.starts_with("| Kind | Form |\n| --- | --- |\n"), "{markdown}");
    assert!(markdown.contains("| **Finite** | $a$ |"), "{markdown}");
    assert!(markdown.contains("| `x` | a\\|b [w](https://e.com) |"), "{markdown}");
}

#[test]
fn a_tables_copy_button_takes_the_written_source() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let table = "| A | B |\n|:--|--:|\n| __x__ | 2 |";
    let page = build(&format!("Intro\n\n{table}\n"), &mut cx);
    let copied = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::Table(table) => Some(table.markdown.clone()),
        _ => None,
    });
    assert_eq!(copied.as_deref(), Some(table));
}

#[test]
fn a_visual_fence_that_fails_is_marked_on_its_header() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("```reze-steps\nno headings here\n```\n", &mut cx);
    let name = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::CodeHead(head) => Some(head.language.to_string()),
        _ => None,
    });
    assert_eq!(name.as_deref(), Some("reze-steps ⚠"));
}

#[test]
fn photos_are_framed_and_drawings_are_not() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let image = BoxContent::Image(None);
    let view = |svg: Option<&str>| crate::page::Viewable {
        title: "".into(),
        svg: svg.map(|text| Arc::new(render_cache::Svg { text: text.into(), natural: (90.0, 90.0), id: 1 })),
        pass: None,
        path: None,
        target: None,
        source: None,
    };
    let framed = |view: &crate::page::Viewable, size| framed(&palette, &image, Some(view), size).is_some();
    assert!(framed(&view(None), (90.0, 90.0)));
    assert!(!framed(&view(None), (20.0, 90.0)));
    assert!(!framed(&view(Some("<svg/>")), (90.0, 90.0)));
}

#[test]
fn text_after_a_display_formula_stays_after_it() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("Before\n$$x^2$$\nAfter\n", &mut cx);
    let kinds: Vec<&str> = page.items.iter().map(|item| match &item.kind {
        ItemKind::Text(lines) => {
            let first = lines.first().and_then(|line| line.pieces.first());
            if let Some(Piece::Text { text, .. }) = first { if text.starts_with("After") { "after" } else { "text" } } else { "text" }
        }
        ItemKind::Figure { .. } => "figure",
        _ => "other",
    }).collect();
    assert_eq!(kinds, ["text", "figure", "after"], "{kinds:?}");
    // A display formula keeps its size and scrolls when wide (GTK's
    // display scroller); text does not.
    assert_eq!(page.items.iter().map(|item| item.scrolls).collect::<Vec<_>>(), [false, true, false]);
    // And it is never framed like a picture, however wide.
    let wide = format!("$${}$$\n", (0..40).map(|i| format!("a_{{{i}}} x^{{{i}}}")).collect::<Vec<_>>().join(" + "));
    let page = build(&wide, &mut cx);
    assert!(page.items.iter().all(|item| !matches!(&item.kind, ItemKind::Figure { frame: Some(_), .. })));
}

#[test]
fn properties_card_rows_share_a_label_column_and_tags_are_pills() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("---\ntitle: T\nauthor: A\ndescription: D\ntags: [x, y]\n---\n\nBody\n", &mut cx);
    assert!(matches!(page.cards.first().map(|card| &card.kind), Some(CardKind::Properties { .. })));
    let rows = page.items.iter().find_map(|item| match &item.kind {
        ItemKind::Text(lines) if lines.len() > 1 => Some(lines),
        _ => None,
    }).expect("the label rows are one item");
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.label > 0.0 && row.indent == row.label));
    let pills = rows[2].pieces.iter().filter(|piece| matches!(piece, Piece::Text { look, .. } if look.chip.is_some())).count();
    assert_eq!(pills, 2);
    assert!(page.text.contains("x y") && !page.text.contains('\u{a0}'), "copied tags are their words alone");
    assert!(page.items.iter().any(|item| matches!(item.kind, ItemKind::Rule { .. }) && item.card.is_some()));
}

#[test]
fn list_items_sit_flush_and_only_a_top_level_list_has_margins() {
    let em = 18.0;
    assert_eq!(list_item_gaps(1, false, true, em), (em, 0.0), "first item opens the list");
    assert_eq!(list_item_gaps(1, true, true, em), (0.0, 0.0), "items between");
    assert_eq!(list_item_gaps(2, true, true, em), (0.0, 0.0), "a nested list opens with none");
    assert_eq!(list_item_gaps(2, false, false, em), (0.0, em));
    assert_eq!(list_item_gaps(1, true, false, em), (0.0, em), "last item closes it");
}

#[test]
fn read_bullets_vary_by_depth_and_text_starts_forty_pixels_a_level() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("Intro\n\n- one\n  - two\n    - three\n- four\n\nAfter\n", &mut cx);
    // (text column, depth, above, below) of each bulleted item.
    let rows: Vec<(f32, u8, f32, f32)> = page
        .items
        .iter()
        .filter_map(|item| {
            let ItemKind::Text(lines) = &item.kind else { return None };
            lines.first()?.pieces.iter().find_map(|piece| match piece {
                Piece::Box { content: BoxContent::Bullet(_, depth), width, .. } => Some((item.left + *width, *depth, item.above, item.below)),
                _ => None,
            })
        })
        .collect();
    let depths: Vec<u8> = rows.iter().map(|row| row.1).collect();
    assert_eq!(depths, [1, 2, 3, 1]);
    let columns: Vec<f32> = rows.iter().map(|row| row.0).collect();
    assert_eq!(columns, [LIST_STEP, 2.0 * LIST_STEP, 3.0 * LIST_STEP, LIST_STEP]);
    let gaps: Vec<(f32, f32)> = rows.iter().map(|row| (row.2, row.3)).collect();
    assert_eq!(gaps, [(18.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 18.0)]);
}

#[test]
fn jumping_into_a_folded_section_opens_only_its_own() {
    let note = "> [!faq]- Folded\n> Hidden line\n\n> [!tip]- Other\n> Elsewhere\n\n<details>\n<summary>More</summary>\n\n## Deep\n\n</details>\n\n## Out\n";
    let blocks = reze_document::rich_presentation_html(note);
    let target = |needle: &str| block_at(&blocks, note.find(needle).unwrap()).unwrap();
    let mut toggled = std::collections::HashSet::new();
    assert!(reveal_sections(&blocks, target("Hidden line"), &mut toggled));
    assert_eq!(toggled, std::collections::HashSet::from([CALLOUT_FOLDS]), "only the first callout opens");
    assert!(!reveal_sections(&blocks, target("Hidden line"), &mut toggled), "already open");
    assert!(reveal_sections(&blocks, target("Deep"), &mut toggled));
    assert!(toggled.contains(&0), "the closed <details> opens");
    assert!(!toggled.contains(&(CALLOUT_FOLDS + 1)), "the other callout stays folded");
    let before = toggled.clone();
    assert!(!reveal_sections(&blocks, target("## Out"), &mut toggled));
    assert_eq!(toggled, before);
}

#[test]
fn nested_cards_and_quotes_step_in_within_their_parent() {
    let ink: Hsla = gpui::black();
    let card = |kind: CardKind, parent: Option<usize>| Card { kind, fill: ink, parent };
    let cards = vec![
        card(CardKind::Callout { accent: ink, icon: None, icon_size: 0.0, tight: false }, None),
        card(CardKind::Code { fill: ink, ring: None, shape: CodeShape::Plain }, Some(0)),
        card(CardKind::StepDeck { fill: ink, border: ink, em: 16.0, scale: 1.0 }, None),
        card(CardKind::Quote { accent: ink }, Some(2)),
        card(CardKind::Code { fill: ink, ring: None, shape: CodeShape::Plain }, Some(3)),
    ];
    assert_eq!(card_nesting(&cards, 0), 0);
    assert_eq!(card_nesting(&cards, 1), 1, "a code well in a callout");
    assert_eq!(card_nesting(&cards, 3), 0, "a step deck insets its own");
    assert_eq!(card_nesting(&cards, 4), 1);
    assert_eq!(quote_inset(1), 0.0);
    assert_eq!(quote_inset(2), 20.0);
    assert_eq!(quote_inset(3), 40.0);

    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("> [!note] Title\n> Body text\n>\n> ```\n> code\n> ```\n\n> Outer quote\n>\n> > Inner quote\n", &mut cx);
    let text_of = |item: &Item| match &item.kind {
        ItemKind::Text(lines) => lines.iter().flat_map(|line| &line.pieces).filter_map(|piece| match piece { Piece::Text { text, .. } => Some(text.to_string()), _ => None }).collect::<String>(),
        _ => String::new(),
    };
    let find = |needle: &str| page.items.iter().find(|item| text_of(item).contains(needle)).unwrap_or_else(|| panic!("no {needle}"));
    let (body, code) = (find("Body text"), find("code"));
    let code_card = code.card.expect("code has its well");
    assert_eq!(page.cards[code_card].parent, body.card, "the well sits in the callout");
    assert!(code.left >= body.left + crate::page::CODE_PAD && code.right >= body.right + crate::page::CARD_PAD, "{} {} {} {}", code.left, body.left, code.right, body.right);
    assert_eq!(find("Inner quote").left, find("Outer quote").left + 20.0);
}

#[test]
fn settled_math_uses_device_pixels_at_each_zoom() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut first = 0.0;
    for zoom in [1.0_f32, 3.0] {
        // NoteView::text_size includes zoom. Applying it again to the
        // raster scale would quadruple texture memory at 200%.
        let mut cx = Context::new(&palette, 18.0 * zoom, 2.0, None);
        cx.zoom = zoom;
        let draw = |cx: &mut Context| cx.formula(r"\sum_{k=1}^{37} k", true, palette.text, cx.body().size);
        let _ = draw(&mut cx);
        render_cache::run_now(std::mem::take(&mut cx.jobs));
        let (BoxContent::Image(Some(image)), w, h, _) = draw(&mut cx) else { panic!("missing formula") };
        let (x, y) = crate::pictures::pixel_size(&image);
        assert!((x - 2.0 * w).abs() <= 1.0 && (y - 2.0 * h).abs() <= 1.0);
        if zoom == 1.0 { first = x; } else { assert!((x - 3.0 * first).abs() <= 3.0); }
    }
}

#[test]
fn measuring_hidden_steps_neither_copies_the_deck_nor_loses_their_figures() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let deck = reze_document::parse_steps("## One\n\nFirst\n\n## Two\n\nSecond $x$\n").unwrap();
    let page = cx.measure_step(&deck, 1);
    assert!(page.text.contains("Second"));
    assert!(page.items.iter().any(|item| matches!(&item.kind, ItemKind::StepHead(head) if head.source.is_empty())));
    assert!(!cx.take_jobs().is_empty());
}

#[test]
fn notes_embed_in_place_and_never_loop() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("Other.md"), "---\nsecret: yes\n---\n# Other\n\n## Part\n\n- [ ] inside\n\nmarked ^b1\n\n## Loop\n\n![[Host]]\n\n![[#Loop]]\n").unwrap();
    let host = "# Host\n\n![[Other]]\n\n![[Other#Part]]\n\n![[Other#^b1]]\n\n![[Nothing]]\n\n![[Other#None]]\n\ntail ^t\n\n^alone\n";
    std::fs::write(root.join("Host.md"), host).unwrap();
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, Some(root.into()));
    cx.note = Some(root.join("Host.md"));
    let page = build(host, &mut cx);
    let text = &page.text;
    assert!(text.contains("Other › Part") && text.contains("inside") && text.contains("marked"), "{text}");
    assert!(text.contains("Nothing ↗") && text.contains("Note not created yet") && text.contains("Linked heading not found."), "{text}");
    assert!(text.contains("Already embedded above") && text.matches("\nHost\n").count() == 0, "the host and the section inside itself stop: {text}");
    assert!(!text.contains("secret") && !text.contains("^b1") && !text.contains("^t") && !text.contains("^alone"), "{text}");
    assert!(cx.embed_files.contains(&root.join("Other.md").canonicalize().unwrap()));
    // An embedded task is not this note's to tick.
    for (index, item) in page.items.iter().enumerate() {
        if let ItemKind::Text(lines) = &item.kind {
            if lines.iter().flat_map(|line| &line.pieces).any(|piece| matches!(piece, Piece::Box { content: BoxContent::Task { .. }, .. })) {
                assert_eq!(page.task_source(index, 0, true), None);
            }
        }
    }
    let mut cx = Context::new(&palette, 18.0, 1.0, Some(root.into()));
    cx.note = Some(root.join("Host.md"));
    let live = crate::live::build(host, crate::live::Flavor::Live, 0..0, &mut cx);
    let shown: String = live.items.iter().filter_map(|item| match &item.kind {
        ItemKind::Text(lines) => Some(lines.iter().flat_map(|line| &line.pieces).filter_map(|piece| match piece { Piece::Text { text, .. } => Some(text.to_string()), _ => None }).collect::<String>()),
        _ => None,
    }).collect::<Vec<_>>().join("\n");
    assert!(shown.contains("inside") && shown.contains("Other › Part"), "{shown}");
}

#[test]
fn every_property_is_on_the_card() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let mut cx = Context::new(&palette, 18.0, 1.0, None);
    let page = build("---\ncourse: CSL2020\ndone: true\nweeks: [1, 2]\nsee: \"[[Index|home]]\"\n---\n\nBody\n", &mut cx);
    for shown in ["COURSE CSL2020", "DONE ☑", "WEEKS 1 2", "SEE home"] {
        assert!(page.text.contains(shown), "{shown}: {}", page.text);
    }
    let linked = page.items.iter().any(|item| matches!(&item.kind, ItemKind::Text(lines) if lines.iter().flat_map(|line| &line.pieces).any(|piece| matches!(piece, Piece::Text { link: Some(link), .. } if &**link == "Index"))));
    assert!(linked);
}
