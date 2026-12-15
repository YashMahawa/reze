//! Attributed text for the three modes, built from the shared document model.

use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::{
    NSAttributedStringAttachmentConveniences, NSBackgroundColorAttributeName, NSColor, NSFont,
    NSFontAttributeName, NSFontWeightBold, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSImage, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
    NSStrikethroughStyleAttributeName, NSTextAlignment, NSTextAttachment, NSTextBlock, NSTextBlockDimension, NSTextBlockLayer,
    NSTextBlockValueType, NSTextTab, NSTextTable, NSTextTableBlock, NSTextTableLayoutAlgorithm,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSMutableAttributedString, NSNumber, NSPoint, NSRect,
    NSRectEdge, NSSize, NSString,
};
use serde_json::Value;
use smd_document::{Block, BlockKind, Run, RunKind, BOLD, ITALIC, KBD, STRIKE, SUB, SUP};

thread_local! {
    static READING: std::cell::Cell<f64> = const { std::cell::Cell::new(80.0 / 3.0) };
}

/// The reading size in points: GTK's, 80/3 at a 900-point-tall screen and
/// following the screen's height from 0.85 to 2 times that.
pub fn body() -> f64 {
    READING.with(std::cell::Cell::get) * crate::reading::text_percent() / 100.0
}

/// Size the reading text for a screen `height` points tall.
pub fn fit_screen(height: f64) {
    READING.with(|body| body.set(crate::chrome_layout::reading_size(height)));
}

/// GTK's line height for running text, in ems: Reading › Vertical spacing.
fn leading() -> f64 {
    crate::reading::line_height()
}

/// Table cells and code blocks, as the GTK app pads them.
const CELL_PAD: (f64, f64) = (12.0, 8.0);
const CODE_PAD: (f64, f64) = (18.0, 14.0);

fn heading_size(level: u8) -> f64 {
    body() * crate::chrome_layout::heading(level).0
}

/// The colours a page is painted in: the chosen palette's, or macOS's own
/// (which follow the system's light and dark) for the System accent.
pub struct Ink {
    pub dark: bool,
    pub paper: Retained<NSColor>,
    /// The window around the page.
    pub frame: Retained<NSColor>,
    pub text: Retained<NSColor>,
    /// The text colour as RGB, for formulas drawn as pictures.
    pub text_rgb: [u8; 3],
    pub muted: Retained<NSColor>,
    pub faint: Retained<NSColor>,
    pub accent: Retained<NSColor>,
    /// Text on the accent (a deck's Next button).
    pub on_accent: Retained<NSColor>,
    /// The secondary container (the chosen tab, the zoom percentage) and
    /// its text.
    pub tonal: Retained<NSColor>,
    pub on_tonal: Retained<NSColor>,
    /// The primary container (a properties card's tags) and its text.
    pub container: Retained<NSColor>,
    pub on_container: Retained<NSColor>,
    /// The tertiary container (the quick switcher's Current chip) and its text.
    pub tertiary: Retained<NSColor>,
    pub on_tertiary: Retained<NSColor>,
    pub line: Retained<NSColor>,
    /// Table headers: the raised surface.
    pub raised: Retained<NSColor>,
    /// Table bodies: the low surface (Android's and GTK's table card).
    pub low: Retained<NSColor>,
    /// Code blocks and inline code.
    pub code: Retained<NSColor>,
    /// The page figures are recoloured for.
    pub media: crate::visual::Look,
}

fn color(rgb: u32) -> Retained<NSColor> {
    let [r, g, b] = crate::theme::rgb(rgb).map(|c| f64::from(c) / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

impl Ink {
    pub fn new(value: &Value, scheme: &str) -> Self {
        let role = |name: &str| crate::theme::role(value, scheme, name);
        let dark = scheme != "light";
        let text_rgb = role("text").map(crate::theme::rgb).unwrap_or(if dark { [236, 236, 236] } else { [28, 28, 30] });
        let pick = |name: &str, system: fn() -> Retained<NSColor>| role(name).map(color).unwrap_or_else(system);
        Self {
            dark,
            paper: pick("surface", NSColor::textBackgroundColor),
            frame: pick("surface-low", NSColor::windowBackgroundColor),
            text: pick("text", NSColor::textColor),
            text_rgb,
            muted: pick("muted", NSColor::secondaryLabelColor),
            faint: role("muted").map(|rgb| color(rgb).colorWithAlphaComponent(0.55)).unwrap_or_else(NSColor::tertiaryLabelColor),
            accent: pick("primary", NSColor::controlAccentColor),
            on_accent: pick("on-primary", NSColor::whiteColor),
            tonal: role("secondary-container")
                .map(color)
                .unwrap_or_else(|| NSColor::controlAccentColor().colorWithAlphaComponent(0.22)),
            on_tonal: pick("on-secondary-container", NSColor::textColor),
            container: role("primary-container")
                .map(color)
                .unwrap_or_else(|| NSColor::controlAccentColor().colorWithAlphaComponent(0.3)),
            on_container: pick("on-primary-container", NSColor::textColor),
            tertiary: role("tertiary-container")
                .map(color)
                .unwrap_or_else(|| NSColor::systemYellowColor().colorWithAlphaComponent(0.3)),
            on_tertiary: pick("on-tertiary-container", NSColor::textColor),
            line: pick("outline", NSColor::separatorColor),
            raised: role("surface-high").map(color).unwrap_or_else(|| NSColor::textColor().colorWithAlphaComponent(0.07)),
            low: role("surface-low").map(color).unwrap_or_else(|| NSColor::textColor().colorWithAlphaComponent(0.03)),
            code: crate::theme::code_background(value, scheme)
                .map(color)
                .unwrap_or_else(|| NSColor::textColor().colorWithAlphaComponent(0.055)),
            // macOS's own page and accent for the System accent.
            media: crate::visual::Look::new(
                role("surface").map(crate::theme::rgb).unwrap_or(if dark { [30, 30, 30] } else { [255, 255, 255] }),
                role("primary").map(crate::theme::rgb).unwrap_or(if dark { [10, 132, 255] } else { [0, 122, 255] }),
                dark,
            ),
        }
    }
}

/// What Read needs besides the note: the screen, colours, the note's folder
/// (for pictures) and the width text can take.
pub struct Page<'a> {
    pub scale: f64,
    pub ink: &'a Ink,
    pub folder: Option<&'a Path>,
    pub width: f64,
    /// Where step decks keep their place; without it a deck lists every
    /// step (a nested reader, an export).
    pub steps: Option<&'a crate::steps::Steps>,
}

struct Look {
    font: Retained<NSFont>,
    color: Retained<NSColor>,
    paragraph: Retained<NSMutableParagraphStyle>,
    strike: bool,
    shade: Option<Retained<NSColor>>,
}

/// The line height multiple that makes a line of text at `size` take
/// `ems` of it (CSS's line-height), from Manrope's natural line.
fn line_multiple(size: f64, ems: f64) -> f64 {
    let face = crate::reading::face(size, 400.0);
    let natural = face.ascender() - face.descender() + face.leading();
    if natural <= 0.0 { ems } else { ems * size / natural }
}

fn paragraph(before: f64, after: f64, indent: f64, line: f64) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    style.setParagraphSpacingBefore(before);
    style.setParagraphSpacing(after);
    style.setFirstLineHeadIndent(indent);
    style.setHeadIndent(indent);
    style.setLineHeightMultiple(line);
    style
}

/// Manrope for text and JetBrains Mono for code, as GTK reads; bold is
/// 700, and 800 at a first heading's size.
fn font(size: f64, bold: bool, italic: bool, mono: bool) -> Retained<NSFont> {
    let weight = match bold {
        true if size >= body() * 1.9 => 800.0,
        true => 700.0,
        false => 400.0,
    };
    let base = if mono { crate::chrome::mono(size * 0.9, weight) } else { crate::reading::face(size, weight) };
    if italic && !mono {
        // Kept per base font: the font manager's conversion is not free.
        thread_local! {
            static ITALIC: std::cell::RefCell<Vec<(Retained<NSFont>, Retained<NSFont>)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        if let Some(found) = ITALIC.with(|kept| kept.borrow().iter().find(|(from, _)| Retained::as_ptr(from) == Retained::as_ptr(&base)).map(|(_, to)| to.clone())) {
            return found;
        }
        let manager = objc2_app_kit::NSFontManager::sharedFontManager(objc2::MainThreadMarker::new().expect("main thread"));
        let italic = manager.convertFont_toHaveTrait(&base, objc2_app_kit::NSFontTraitMask::ItalicFontMask);
        ITALIC.with(|kept| {
            let mut kept = kept.borrow_mut();
            if kept.len() > 64 {
                kept.clear();
            }
            kept.push((base, italic.clone()));
        });
        italic
    } else {
        base
    }
}

fn append(target: &NSMutableAttributedString, text: &str, look: &Look) {
    if text.is_empty() {
        return;
    }
    let mut keys: Vec<&NSString> = unsafe { vec![NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName] };
    let mut values: Vec<&AnyObject> = vec![&look.font, &look.color, &look.paragraph];
    let strike = NSNumber::new_i32(1);
    if look.strike {
        keys.push(unsafe { NSStrikethroughStyleAttributeName });
        values.push(&strike);
    }
    if let Some(shade) = &look.shade {
        keys.push(unsafe { NSBackgroundColorAttributeName });
        values.push(shade);
    }
    let attributes = NSDictionary::from_slices(&keys, &values);
    let piece = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(text), &attributes) };
    target.appendAttributedString(&piece);
}

/// A deck's introduction in the secondary colour (GTK `.step-cards-intro`).
fn quiet(text: &NSMutableAttributedString, color: &NSColor) {
    let length = text.length();
    if length > 0 {
        unsafe {
            text.addAttribute_value_range(NSForegroundColorAttributeName, color, objc2_foundation::NSRange::new(0, length));
        }
    }
}

/// An attachment (a picture or formula) carrying the paragraph's style, so
/// it stays inside its table cell or code block.
fn append_attachment(target: &NSMutableAttributedString, attachment: &NSAttributedString, paragraph: &NSMutableParagraphStyle) {
    let piece = NSMutableAttributedString::new();
    piece.appendAttributedString(attachment);
    let length = piece.length();
    unsafe {
        piece.addAttribute_value_range(
            NSParagraphStyleAttributeName,
            paragraph as &AnyObject,
            objc2_foundation::NSRange::new(0, length),
        );
    }
    target.appendAttributedString(&piece);
}

/// Pad every side of a text block: `x` left and right, `y` top and bottom.
fn pad(block: &NSTextBlock, x: f64, y: f64) {
    let absolute = NSTextBlockValueType::AbsoluteValueType;
    for (edge, width) in [(NSRectEdge::MinX, x), (NSRectEdge::MaxX, x), (NSRectEdge::MinY, y), (NSRectEdge::MaxY, y)] {
        block.setWidth_type_forLayer_edge(width, absolute, NSTextBlockLayer::Padding, edge);
    }
}

/// Margins sit outside a block's border and fill. AppKit ignores a table's
/// own margins, so tables carry them on their cells.
fn margin(block: &NSTextBlock, left: f64, top: f64, bottom: f64) {
    let absolute = NSTextBlockValueType::AbsoluteValueType;
    block.setWidth_type_forLayer_edge(left, absolute, NSTextBlockLayer::Margin, NSRectEdge::MinX);
    block.setWidth_type_forLayer_edge(top, absolute, NSTextBlockLayer::Margin, NSRectEdge::MinY);
    block.setWidth_type_forLayer_edge(bottom, absolute, NSTextBlockLayer::Margin, NSRectEdge::MaxY);
}

fn in_block(style: &NSMutableParagraphStyle, block: Retained<NSTextBlock>) {
    style.setTextBlocks(&NSArray::from_retained_slice(&[block]));
}

struct Writer<'a> {
    out: Retained<NSMutableAttributedString>,
    page: &'a Page<'a>,
    /// Tallest a figure may be (step cards keep theirs shorter, as GTK).
    max_height: f64,
    /// The presenter: one deck, full screen.
    presenting: bool,
    /// The callout the blocks being written sit in: its panel and accent.
    callout: Option<(Retained<NSTextBlock>, Retained<NSColor>)>,
    /// The open callout's fold: its number and whether it is open.
    fold: Option<(usize, bool)>,
    /// `<img width height>` of the paragraph being written.
    sizes: Vec<smd_document::html::ImageSize>,
    /// Writing a table cell: inline code is plain monospace there, as in
    /// GTK's grid, without the well that sits darker than the cell card.
    in_cell: bool,
    /// Text put before the next paragraph's runs (a summary's chevron).
    prefix: Option<&'static str>,
}

/// GTK's tallest picture in the page and in a step card.
const PAGE_FIGURE: f64 = 950.0;
const CARD_FIGURE: f64 = 360.0;
/// A step card's padding (GTK `.step-cards`) and border.
const CARD_PAD: (f64, f64) = (26.0, 16.0);

impl Writer<'_> {
    /// One paragraph's runs. `bold` makes every run bold (headings, table
    /// headers); `room` is the width a picture may take.
    fn runs(&mut self, runs: &[Run], size: f64, para: &Retained<NSMutableParagraphStyle>, bold: bool, quiet: bool, room: f64) {
        let ink = self.page.ink;
        let sizes = std::mem::take(&mut self.sizes);
        for (number, run) in runs.iter().enumerate() {
            let code = run.kind == RunKind::Code;
            // <sub>/<sup>: three quarters the size, lowered or raised.
            let script = run.marks & (SUB | SUP) != 0;
            let size_here = if script { size * 0.75 } else { size };
            let size = size_here;
            let math = matches!(run.kind, RunKind::Math | RunKind::DisplayMath);
            let look = Look {
                font: font(size, bold || run.marks & BOLD != 0, run.marks & ITALIC != 0, code || math),
                color: if run.target.is_some() && run.kind != RunKind::Image {
                    ink.accent.clone()
                } else if quiet {
                    ink.muted.clone()
                } else {
                    ink.text.clone()
                },
                paragraph: para.clone(),
                strike: run.marks & STRIKE != 0,
                shade: (code && !self.in_cell).then(|| ink.code.clone()),
            };
            if math {
                let picture = if run.kind == RunKind::DisplayMath {
                    crate::pictures::display_formula(&run.text, size, self.page.scale, ink.text_rgb, self.page.width - 8.0)
                } else {
                    crate::pictures::formula(&run.text, false, size, self.page.scale, ink.text_rgb)
                };
                if let Some(picture) = picture.map(|picture| formula_labelled(&picture, run.text.trim())) {
                    if let (RunKind::DisplayMath, Some(tag)) = (run.kind, run.tag.as_deref()) {
                        // GTK's numbered equation: the formula centred on the
                        // line, its number ("(3)") at the right margin.
                        if !self.at_line_start() {
                            append(&self.out, "\n", &look);
                        }
                        let line = objc2_foundation::NSMutableCopying::mutableCopy(&**para);
                        self.display_spacing(&line, size);
                        let tabs = [
                            unsafe { NSTextTab::initWithTextAlignment_location_options(NSTextTab::alloc(), NSTextAlignment::Center, room / 2.0, &NSDictionary::new()) },
                            unsafe { NSTextTab::initWithTextAlignment_location_options(NSTextTab::alloc(), NSTextAlignment::Right, room - 16.0, &NSDictionary::new()) },
                        ];
                        line.setTabStops(Some(&NSArray::from_retained_slice(&tabs)));
                        // Tabs place the formula and its number: no centring, no indent.
                        line.setAlignment(NSTextAlignment::Left);
                        // The text's leading would stretch the formula's tall line.
                        line.setLineHeightMultiple(1.0);
                        line.setFirstLineHeadIndent(0.0);
                        line.setHeadIndent(0.0);
                        let tabbed = Look { paragraph: line.clone(), ..look };
                        append(&self.out, "\t", &tabbed);
                        append_attachment(&self.out, &picture, &line);
                        append(&self.out, &format!("\t{tag}\n"), &Look { color: ink.muted.clone(), font: font(size, false, false, false), ..tabbed });
                        continue;
                    }
                    if run.kind == RunKind::DisplayMath {
                        // Centred on its own line, as GTK sets a display formula.
                        // Only text before it in the paragraph needs a break:
                        // at a block's start that made an empty line above it.
                        if !self.at_line_start() {
                            append(&self.out, "\n", &look);
                        }
                        let centred = objc2_foundation::NSMutableCopying::mutableCopy(&**para);
                        self.display_spacing(&centred, size);
                        centred.setAlignment(NSTextAlignment::Center);
                        // The text's 1.65 leading would stretch the formula's
                        // tall line by two thirds; GTK sets it at its height.
                        centred.setLineHeightMultiple(1.0);
                        append_attachment(&self.out, &picture, &centred);
                        append(&self.out, "\n", &Look { paragraph: centred, ..look });
                        continue;
                    }
                    append_attachment(&self.out, &picture, para);
                    continue;
                }
            }
            if run.kind == RunKind::Image {
                // A YouTube thumbnail is GTK's card (title, play button).
                let card = run
                    .target
                    .as_deref()
                    .and_then(smd_document::editing::youtube_thumbnail_id)
                    .and_then(|id| crate::youtube::card(id, &run.text, room));
                // <img width>: at most that wide, times the reading scale.
                let html = sizes.iter().find(|found| found.run == number).and_then(|found| found.width);
                let room = html.map_or(room, |width| room.min(f64::from(width) * body() / (80.0 / 3.0)));
                if let Some(picture) = card.or_else(|| run.target.as_deref().and_then(|target| self.picture(target, &run.text, room))) {
                    // VoiceOver reads the alt text.
                    let alt = if run.text.trim().is_empty() { "Picture" } else { run.text.trim() };
                    append_attachment(&self.out, &labelled(&picture, alt), para);
                    continue;
                }
                let alt = if run.text.is_empty() { "picture" } else { run.text.as_str() };
                append(&self.out, &format!("[{alt}]"), &Look { color: ink.muted.clone(), ..look });
                continue;
            }
            let start = self.out.length();
            append(&self.out, &run.text, &look);
            if let Some(target) = run.target.as_deref().filter(|_| run.kind != RunKind::Image) {
                link(&self.out, start, target);
                // Underlined, as Read on every other platform (a formula is not).
                let end = self.out.length();
                if run.kind != RunKind::Math && end > start {
                    unsafe { self.out.addAttribute_value_range(objc2_app_kit::NSUnderlineStyleAttributeName, &NSNumber::new_i32(1), objc2_foundation::NSRange::new(start, end - start)) };
                }
            }
            if script {
                let rise = if run.marks & SUP != 0 { 0.4 * size } else { -0.2 * size };
                let range = objc2_foundation::NSRange::new(start, self.out.length() - start);
                unsafe { self.out.addAttribute_value_range(objc2_app_kit::NSBaselineOffsetAttributeName, &NSNumber::new_f64(rise), range) };
            }
            let _ = KBD;
        }
    }

    /// A local picture as an attachment, shrunk to fit `room` (an SVG
    /// recoloured for the page, as GTK draws one).
    fn picture(&self, target: &str, alt: &str, room: f64) -> Option<Retained<NSAttributedString>> {
        // A portable note's own pictures first, as GTK's `Image::resolve`.
        if let Some((path, stamp)) = crate::pictures::embedded(target) {
            return crate::pictures::picture_with(&path, stamp, self.page.ink.media, room, self.page.scale);
        }
        if let Some(url) = smd_portable::web_image_url(target) {
            return crate::web_images::picture(&url, alt, room, self.page.ink, self.page.scale);
        }
        let path = crate::layout::picture_path(target, self.page.folder)?;
        crate::pictures::picture(&path, self.page.ink.media, room, self.page.scale)
    }

    /// The space the last paragraph written leaves below itself, when it
    /// sits on the page (not inside a table, callout or code panel, whose
    /// own box keeps its margins).
    fn space_left(&self) -> f64 {
        let length = self.out.length();
        if length == 0 {
            return 0.0;
        }
        let found = unsafe { self.out.attribute_atIndex_effectiveRange(objc2_app_kit::NSParagraphStyleAttributeName, length - 1, std::ptr::null_mut()) };
        found
            .and_then(|object| object.downcast::<objc2_app_kit::NSParagraphStyle>().ok())
            .filter(|style| style.textBlocks().is_empty())
            .map_or(0.0, |style| style.paragraphSpacing())
    }

    fn paragraph_block(&mut self, block: &Block) {
        let ink = self.page.ink;
        // GTK's heading scale, gaps (in the heading's ems) and leading;
        // paragraphs keep .95em apart at a 1.65 leading.
        let (size, before, after, leading) = match block.kind {
            BlockKind::Heading => {
                let (_, above, below, leading) = crate::chrome_layout::heading(block.level);
                let size = heading_size(block.level);
                // TextKit adds the paragraph above's spacing to this one's;
                // GTK's margins collapse to the larger. Take back what the
                // paragraph above already left.
                (size, (above * size - self.space_left()).max(0.0), below * size, leading)
            }
            _ => (body(), 0.0, 0.95 * body(), leading()),
        };
        // In a callout the panel is the quote: no extra indent, ink not muted.
        let quote_depth = block.quote_depth.saturating_sub(u8::from(self.callout.is_some()));
        let mut indent = crate::hang::indent(block.list_depth, quote_depth);
        if block.list_depth > 0 {
            // Room for a task's box in every item, so tasks and bullets
            // share one text column.
            let task = crate::task_box::TaskBox::new(size, 0.0, 0.0).size + crate::chrome::width("\u{2002}", &font(size, false, false, false));
            // (The drawn box's attachment adds a few points of its own.)
            indent += (task + 8.0 - crate::hang::LIST_STEP).max(0.0).ceil();
        }
        let para = paragraph(before, after, indent, line_multiple(size, leading));
        // A list item's marker hangs left of its text, so wrapped lines
        // keep the text's column (GTK's `ul`/`ol`).
        if let Some(marker) = block.runs.first().filter(|_| block.list_depth > 0).and_then(|run| crate::hang::list_marker(&run.text)).filter(|marker| !marker.contains(['☐', '☑'])) {
            // (A task's drawn box hangs in `task_marker`.)
            let (first, rest) = crate::hang::hanging(indent, crate::chrome::width(marker, &font(size, false, false, false)));
            para.setFirstLineHeadIndent(first);
            para.setHeadIndent(rest);
        }
        if let Some((panel, _)) = &self.callout {
            in_block(&para, panel.clone());
        }
        if block.kind == BlockKind::Rule {
            append(&self.out, "\u{2014}\u{2014}\u{2014}\n", &Look { font: font(body(), false, false, false), color: ink.muted.clone(), paragraph: para, strike: false, shade: None });
            return;
        }
        // A paragraph that is only pictures stands centred, as a figure.
        if !block.runs.is_empty() && block.runs.iter().all(|run| run.kind == RunKind::Image || run.text.trim().is_empty()) {
            para.setAlignment(NSTextAlignment::Center);
        }
        // HTML's align="center|right".
        match block.align {
            smd_document::html::Align::Center => para.setAlignment(NSTextAlignment::Center),
            smd_document::html::Align::End => para.setAlignment(NSTextAlignment::Right),
            smd_document::html::Align::Start => {}
        }
        self.sizes = block.image_sizes.clone();
        let room = (self.page.width - indent - if self.callout.is_some() { 2.0 * CALLOUT_PAD.0 } else { 0.0 }).max(80.0);
        let mut body: &[Run] = &block.runs;
        let rest;
        if let (Some(kind), Some((panel, accent))) = (block.callout_start.as_deref(), self.callout.clone()) {
            let (title, after_title) = callout_title(&block.runs);
            self.callout_heading(kind, &title, &accent, &panel);
            if self.fold.is_some_and(|(_, open)| !open) {
                return;
            }
            rest = after_title;
            body = &rest;
            if body.iter().all(|run| run.text.trim().is_empty() && run.kind == RunKind::Text) {
                return;
            }
        }
        if let Some(prefix) = self.prefix.take() {
            append(&self.out, prefix, &Look { font: font(size, false, false, false), color: ink.muted.clone(), paragraph: para.clone(), strike: false, shade: None });
        }
        // A task item: its drawn box, wrapped lines hanging under the text,
        // and a done item's text muted.
        let task = body.first().filter(|_| block.list_depth > 0).and_then(|first| task_at(&first.text));
        let (mut para, mut quiet, owned) = (para, quote_depth > 0, Vec::new());
        let owned = if let Some((at, checked)) = task {
            para = self.task_marker(&body[0].text[..at], checked, size, &para, block.source_start);
            quiet |= checked;
            let mut first = body[0].clone();
            first.text.drain(..at + "☐ ".len());
            std::iter::once(first).chain(body[1..].iter().cloned()).collect()
        } else {
            owned
        };
        if task.is_some() {
            body = &owned;
        }
        let start = self.out.length();
        self.runs(body, size, &para, block.kind == BlockKind::Heading, quiet, room);
        // A block that ends in a display formula has ended its line already;
        // another break would leave an empty line under the formula.
        if self.out.length() == start || !self.at_line_start() {
            let end = Look { font: font(size, false, false, false), color: ink.text.clone(), paragraph: para, strike: false, shade: None };
            append(&self.out, "\n", &end);
        }
    }

    /// Whether the text so far ends a line (or there is none).
    fn at_line_start(&self) -> bool {
        let length = self.out.length();
        length == 0 || self.out.string().characterAtIndex(length - 1) == u16::from(b'\n')
    }

    /// GTK's `.katex-display`: `.6em` padding plus `5 px` of struts above
    /// and below, and a `1em` margin that collapses with the paragraph's.
    fn display_spacing(&self, style: &NSMutableParagraphStyle, size: f64) {
        let gap = 0.6 * size + 5.0 + size.max(0.95 * body());
        style.setParagraphSpacingBefore((gap - self.space_left()).max(0.0));
        style.setParagraphSpacing(gap);
    }

    /// A fenced or indented code block: monospaced, on a tinted, padded
    /// block, with its language above the code as the GTK app shows it.
    fn code_block(&mut self, block: &Block) {
        let ink = self.page.ink;
        let code: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        let code = code.strip_suffix('\n').unwrap_or(&code);
        // A one-cell table: a lone text block shrinks to its narrowest
        // line, while a table's cell takes the text width (and follows it).
        let holder = NSTextTable::new();
        holder.setNumberOfColumns(1);
        holder.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::AutomaticLayoutAlgorithm);
        holder.setValue_type_forDimension(100.0, NSTextBlockValueType::PercentageValueType, NSTextBlockDimension::Width);
        let indent = crate::hang::indent(block.list_depth, block.quote_depth);
        // Rounded and outlined, as GTK's and Android's code cards (`RoundedCell`):
        // the hairline is what shows the card on a dark page.
        let cell = RoundedCell::styled(&holder, &ink.code, CODE_RADIUS, Some(ink.line.colorWithAlphaComponent(0.6)), None);
        pad(&cell, CODE_PAD.0, CODE_PAD.1);
        margin(&cell, indent, 4.0, 16.0);
        let frame: Retained<NSTextBlock> = Retained::into_super(Retained::into_super(cell));
        let outer = self.callout.as_ref().map(|(panel, _)| panel.clone());
        let in_block = |style: &NSMutableParagraphStyle, frame: Retained<NSTextBlock>| match &outer {
            Some(panel) => style.setTextBlocks(&NSArray::from_retained_slice(&[panel.clone(), frame])),
            None => in_block(style, frame),
        };
        let language = block.language.trim();
        // GTK's header on every block: the fold caret in a tonal circle, the
        // language chip, the line count, and Copy at the right end.
        let key = code_key(language, code);
        CODE_SOURCES.with(|sources| sources.borrow_mut().insert(key, code.to_owned()));
        let folded = CODE_FOLDED.with(|folded| folded.borrow().contains(&key));
        {
            let label = paragraph(0.0, if folded { 0.0 } else { 6.0 }, 0.0, 1.0);
            in_block(&label, frame.clone());
            crate::cells::tabs(&label, self.code_width(indent));
            let size = (body() * 1.25).round();
            if let Some(caret) = code_icon(&caret_svg(size, folded, &ink.accent), self.page.scale, size) {
                let start = self.out.length();
                append_attachment(&self.out, &caret, &label);
                let range = objc2_foundation::NSRange::new(start, self.out.length() - start);
                code_link(&self.out, range, &format!("{CODE_FOLD_LINK}{key}"), &crate::i18n::tr(if folded { "Expand code" } else { "Collapse code" }));
            }
            append(&self.out, "\u{2002}", &Look { font: font(body() * 0.8, false, false, false), color: ink.muted.clone(), paragraph: label.clone(), strike: false, shade: None });
            // GTK's language chip: the name in bold mono, accent on a
            // tonal accent fill.
            let look = Look {
                font: font(body() * 0.8, true, false, true),
                color: ink.accent.clone(),
                paragraph: label,
                strike: false,
                shade: Some(ink.accent.colorWithAlphaComponent(0.12)),
            };
            // Reze's own fences by their Reze names (`smd-chart` → `reze-chart`), as GTK.
            let name = language.to_lowercase();
            let name = name.strip_prefix("smd-").map_or(name.clone(), |rest| format!("reze-{rest}"));
            let name = if language.is_empty() { crate::i18n::tr("code") } else { name };
            match language_chip(&name, &look.font, &ink.accent) {
                Some(chip) => {
                    let start = self.out.length();
                    self.out.appendAttributedString(&chip);
                    let range = objc2_foundation::NSRange::new(start, self.out.length() - start);
                    unsafe { self.out.addAttribute_value_range(NSParagraphStyleAttributeName, &*look.paragraph as &AnyObject, range) };
                }
                None => append(&self.out, &format!("\u{2009}{name}\u{2009}"), &look),
            }
            let lines = code.lines().count().max(1);
            let count = if lines == 1 { crate::i18n::tr("1 line") } else { crate::i18n::tr("{count} lines").replace("{count}", &lines.to_string()) };
            append(&self.out, &format!("\u{2002}{count}"), &Look { font: font(body() * 0.8, false, false, false), color: ink.muted.clone(), paragraph: look.paragraph.clone(), strike: false, shade: None });
            // A Python cell's play button at the line's end (`crate::cells`);
            // any other block's Copy.
            if crate::cells::is_cell(language) {
                crate::cells::button(&self.out, &look.paragraph, code, self.page.folder, ink, self.page.scale, self.code_width(indent));
            } else if let Some(copy) = code_icon(&copy_svg(size, &ink.text), self.page.scale, size) {
                append(&self.out, "\t", &Look { font: font(body() * 0.8, false, false, false), color: ink.muted.clone(), paragraph: look.paragraph.clone(), strike: false, shade: None });
                let start = self.out.length();
                append_attachment(&self.out, &copy, &look.paragraph);
                let range = objc2_foundation::NSRange::new(start, self.out.length() - start);
                code_link(&self.out, range, &format!("{CODE_COPY_LINK}{key}"), &crate::i18n::tr("Copy code"));
            }
            append(&self.out, "\n", &look);
        }
        if folded {
            return;
        }
        let para = paragraph(0.0, 0.0, 0.0, 1.25);
        in_block(&para, frame);
        let look = Look { font: font(body(), false, false, true), color: ink.text.clone(), paragraph: para, strike: false, shade: None };
        let start = self.out.length();
        append(&self.out, &format!("{}\n", if code.is_empty() { " " } else { code }), &look);
        colour_code(&self.out, start, code, language, ink, body());
        // Its output and plots, in the box under the code, once it has run.
        if crate::cells::is_cell(language) {
            crate::cells::output(&self.out, &look.paragraph, code, ink, self.page.scale, self.code_width(indent));
        }
    }

    /// The text width inside a code block at `indent` (its padding and the
    /// line-fragment padding off).
    fn code_width(&self, indent: f64) -> f64 {
        let callout = if self.callout.is_some() { 2.0 * CALLOUT_PAD.0 } else { 0.0 };
        (self.page.width - indent - callout - 2.0 * CODE_PAD.0 - 10.0).max(80.0)
    }

    /// A chart, tree, diagram, Mermaid or SVG block as a centred picture;
    /// `false` when it does not render (it then shows as code).
    fn figure(&mut self, block: &Block) -> bool {
        let source: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        if crate::visual::kind(&block.language).is_none_or(|kind| kind == crate::visual::Kind::Steps) {
            return false;
        }
        // In a callout the panel is the quote: no extra indent, its padding off the room.
        let quote_depth = block.quote_depth.saturating_sub(u8::from(self.callout.is_some()));
        let indent = crate::hang::indent(block.list_depth, quote_depth);
        let room = (self.page.width - indent - if self.callout.is_some() { 2.0 * CALLOUT_PAD.0 } else { 0.0 }).max(80.0);
        let svg = crate::render_cache::SvgKey::Block { language: block.language.clone(), source, look: self.page.ink.media };
        let fit = crate::pictures::Fit::Block { language: block.language.clone(), room, max_height: self.max_height };
        let Some((picture, _)) = crate::pictures::figure(svg, fit, self.page.scale) else { return false };
        let picture = labelled(&picture, &crate::page_focus::figure_name(&block.language));
        let para = paragraph(8.0, 18.0, indent, 1.0);
        para.setAlignment(NSTextAlignment::Center);
        if let Some((panel, _)) = &self.callout {
            in_block(&para, panel.clone());
        }
        append_attachment(&self.out, &picture, &para);
        let end = Look { font: font(body(), false, false, false), color: self.page.ink.text.clone(), paragraph: para, strike: false, shade: None };
        append(&self.out, "\n", &end);
        true
    }

    /// A step deck as GTK's card: a raised, bordered panel with the deck's
    /// title, its place ("2 / 5") and the presenter button, its
    /// introduction, then the current step under its "STEP n" kicker and
    /// title (its body read as a note of its own, pictures kept shorter),
    /// and Previous, a dot per step and Next. Without a place to keep the
    /// step (`Page::steps`), every step shows in order.
    fn deck(&mut self, block: &Block) -> bool {
        let source: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        let indent = crate::hang::indent(block.list_depth, block.quote_depth);
        self.card(&source, indent)
    }

    fn card(&mut self, source: &str, indent: f64) -> bool {
        let Some(deck) = smd_document::parse_steps(source) else { return false };
        let ink = self.page.ink;
        let holder = NSTextTable::new();
        holder.setNumberOfColumns(1);
        holder.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::AutomaticLayoutAlgorithm);
        holder.setValue_type_forDimension(100.0, NSTextBlockValueType::PercentageValueType, NSTextBlockDimension::Width);
        let fill = ink.paper.blendedColorWithFraction_ofColor(0.62, &ink.raised).unwrap_or_else(|| ink.raised.clone());
        // The presenter's card, rounded with a hairline edge like GTK's.
        let cell = RoundedCell::styled(&holder, &fill, 20.0, Some(objc2::Message::retain(&*ink.line)), None);
        // The presenter's card: GTK's 18/44 padding at 1.45x, here in
        // the magnified page's points.
        let card_pad = if self.presenting { (30.0, 12.0) } else { CARD_PAD };
        pad(&cell, card_pad.0, card_pad.1);
        if self.presenting {
            margin(&cell, 0.0, 0.0, 0.0);
        } else {
            margin(&cell, indent, 10.0, 22.0);
        }
        let card: Retained<NSTextBlock> = Retained::into_super(Retained::into_super(cell));

        let inner = Page {
            scale: self.page.scale,
            ink,
            folder: self.page.folder,
            width: (self.page.width - indent - 2.0 * (card_pad.0 + 1.0)).max(120.0),
            steps: self.page.steps,
        };
        let content = NSMutableAttributedString::new();
        let count = deck.steps.len();
        let id = crate::stepnav::identity(source);
        // A line inside the card is shorter by its line-fragment padding.
        let usable = inner.width - 12.0;
        let place = self.page.steps.map(|steps| {
            steps.remember(id, source);
            steps.current(id, count)
        });
        let heading = paragraph(0.0, 6.0, 0.0, 1.1);
        let title_look = Look { font: NSFont::systemFontOfSize_weight(body() * 0.86, unsafe { NSFontWeightBold }), color: ink.muted.clone(), paragraph: heading.clone(), strike: false, shade: None };
        match place {
            Some(current) => {
                // One picture: a tab stop inside a text block does not
                // hold, and the place and button sit against its right edge.
                let accessory = crate::steps::heading(deck.title.trim(), &format!("{} / {}", current + 1, count), ink, self.presenting, usable);
                tagged(&content, &accessory, &heading, id, "heading");
            }
            None => {
                let title = if deck.title.is_empty() { "Steps".to_owned() } else { deck.title.clone() };
                append(&content, &title, &title_look);
                let chip = if count == 1 { "1 step".to_owned() } else { format!("{count} steps") };
                append(&content, "   ", &Look { font: font(body() * 0.78, false, false, false), color: ink.muted.clone(), paragraph: heading.clone(), strike: false, shade: None });
                append(&content, &format!("\u{2009}{chip}\u{2009}"), &Look {
                    font: NSFont::systemFontOfSize_weight(body() * 0.78, unsafe { NSFontWeightBold }),
                    color: ink.accent.clone(),
                    paragraph: heading.clone(),
                    strike: false,
                    shade: Some(ink.accent.colorWithAlphaComponent(0.14)),
                });
            }
        }
        append(&content, "\n", &Look { font: font(body() * 0.86, false, false, false), color: ink.text.clone(), paragraph: heading, strike: false, shade: None });
        let pictures = if self.presenting { self.max_height } else { CARD_FIGURE };
        if !deck.intro.trim().is_empty() {
            let intro = read_with(&deck.intro, &inner, pictures);
            quiet(&intro, &ink.muted);
            content.appendAttributedString(&intro);
        }
        let shown: Vec<usize> = match place {
            Some(current) => vec![current],
            None => (0..count).collect(),
        };
        for (order, &index) in shown.iter().enumerate() {
            let Some(step) = deck.steps.get(index) else { continue };
            let kicker = paragraph(if order == 0 { 10.0 } else { 22.0 }, 2.0, 0.0, 1.0);
            append(&content, &format!("STEP {}\n", index + 1), &Look {
                font: NSFont::systemFontOfSize_weight(body() * 0.7, unsafe { NSFontWeightBold }),
                color: ink.accent.clone(),
                paragraph: kicker,
                strike: false,
                shade: None,
            });
            let label = paragraph(0.0, 10.0, 0.0, 1.1);
            append(&content, &format!("{}\n", deck.label(index)), &Look {
                font: NSFont::systemFontOfSize_weight(body() * 1.42, unsafe { NSFontWeightBold }),
                color: ink.text.clone(),
                paragraph: label,
                strike: false,
                shade: None,
            });
            content.appendAttributedString(&read_with(&step.body, &inner, pictures));
        }
        if let Some(current) = place {
            let row = paragraph(12.0, 0.0, 0.0, 1.0);
            let controls = crate::steps::controls(usable, count, current, ink);
            tagged(&content, &controls, &row, id, "controls");
            append(&content, "\n", &Look { font: font(4.0, false, false, false), color: ink.text.clone(), paragraph: row, strike: false, shade: None });
            // Any of the card answers the arrow keys under the pointer.
            let length = content.length();
            let tag = NSString::from_str(&crate::stepnav::tag(id, "card"));
            unsafe { content.addAttribute_value_range(crate::steps::deck_key(), &tag, objc2_foundation::NSRange::new(0, length)) };
        }
        crate::figures::nest(&content, &card);
        self.out.appendAttributedString(&content);
        true
    }

    /// Consecutive table rows as one bordered grid: a raised, bold header
    /// row and padded cells on the paper, with hairlines in the outline
    /// colour (the GTK app's `.native-table`).
    fn table(&mut self, rows: &[&Block]) {
        let ink = self.page.ink;
        let grid: Vec<Vec<Vec<Run>>> = rows.iter().map(|row| crate::layout::cells(&row.runs)).collect();
        let columns = grid.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let indent = crate::hang::indent(rows[0].list_depth, rows[0].quote_depth);
        let room = (self.page.width - indent).max(80.0);
        // Each cell laid out once, then
        // measured for the shared column rule, as GTK and Windows do.
        let mut pieces: Vec<Vec<Retained<NSMutableAttributedString>>> = Vec::new();
        let mut measures = vec![smd_document::table_layout::ColumnMeasure { longest_word: 0.0, widest_object: 0.0, one_line: 0.0 }; columns];
        // Padding, the hairline, and the text container's line-fragment
        // padding (5 points a side), which AppKit applies inside every cell.
        let edge = 2.0 * CELL_PAD.0 + 1.0 + 10.0;
        for (row, cells) in rows.iter().zip(&grid) {
            let mut line = Vec::new();
            for column in 0..columns {
                let saved = std::mem::replace(&mut self.out, NSMutableAttributedString::new());
                let para = paragraph(0.0, 0.0, 0.0, 1.25);
                if let Some(runs) = cells.get(column) {
                    // A cell is measured once: a formula or picture that
                    // lands later lays the table out again.
                    self.in_cell = true;
                    crate::pictures::relayout(|| self.runs(runs, body(), &para, row.table_header, false, room - edge));
                    self.in_cell = false;
                }
                let piece = std::mem::replace(&mut self.out, saved);
                let (word, object, one) = measure_cell(&piece);
                let measure = &mut measures[column];
                measure.longest_word = measure.longest_word.max((word + edge) as f32);
                if object > 0.0 {
                    measure.widest_object = measure.widest_object.max((object + edge) as f32);
                }
                measure.one_line = measure.one_line.max((one + edge) as f32);
                line.push(piece);
            }
            pieces.push(line);
        }
        let (mut widths, scroll) = smd_document::table_layout::table_column_widths(&measures, room as f32, body() as f32);
        // Read's page scrolls a wide table sideways in its own strip, as
        // GTK does; elsewhere (Live, slides, exports) it shrinks to fit.
        let sideways = scroll && self.page.steps.is_some();
        let saved = sideways.then(|| std::mem::replace(&mut self.out, NSMutableAttributedString::new()));
        if scroll && !sideways {
            // One table can't scroll sideways inside the text here (GTK's
            // does): the least widths and the cells' text shrink together
            // to the column, so words stay whole instead of breaking.
            let total: f32 = widths.iter().sum();
            if total > 0.0 {
                let fit = (room as f32 / total).min(1.0);
                widths.iter_mut().for_each(|width| *width *= fit);
                for piece in pieces.iter().flatten() {
                    shrink(piece, f64::from(fit));
                }
            }
        }
        let table = NSTextTable::new();
        table.setNumberOfColumns(columns);
        table.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::FixedLayoutAlgorithm);
        table.setCollapsesBorders(true);
        table.setHidesEmptyCells(false);
        let total: f64 = widths.iter().map(|width| f64::from(*width)).sum::<f64>() + indent;
        let limit = if sideways { total } else { total.min(self.page.width) };
        table.setValue_type_forDimension(limit, NSTextBlockValueType::AbsoluteValueType, NSTextBlockDimension::Width);
        for (index, (row, line)) in rows.iter().zip(pieces).enumerate() {
            let header = row.table_header;
            for (column, piece) in line.into_iter().enumerate() {
                // Android's table card: rounded 16 pt at the table's outer
                // corners, header raised, body on the low surface, rows
                // divided, no column lines.
                let sides = CardSides {
                    top: index == 0,
                    bottom: index + 1 == rows.len(),
                    left: column == 0,
                    right: column + 1 == columns,
                };
                let fill = if header { ink.raised.clone() } else { ink.low.clone() };
                let cell = CardCell::new(&table, index, column, fill, (!sides.bottom).then(|| ink.line.clone()), sides);
                cell.setWidth_type_forLayer(1.0, NSTextBlockValueType::AbsoluteValueType, NSTextBlockLayer::Border);
                pad(&cell, CELL_PAD.0, CELL_PAD.1);
                // Centred in its row, as GTK's grid centres each cell.
                cell.setVerticalAlignment(objc2_app_kit::NSTextBlockVerticalAlignment::MiddleAlignment);
                // The widths include the cell's padding and border; the
                // block's width holds the line-fragment padding too.
                let content = (f64::from(widths[column]) - edge + 10.0).max(8.0);
                cell.setValue_type_forDimension(content, NSTextBlockValueType::AbsoluteValueType, NSTextBlockDimension::Width);
                let top = if index == 0 { 4.0 } else { 0.0 };
                margin(&cell, if column == 0 { indent } else { 0.0 }, top, 0.0);
                let para = paragraph(0.0, 0.0, 0.0, 1.25);
                in_block(&para, objc2::rc::Retained::into_super(objc2::rc::Retained::into_super(cell)));
                let length = piece.length();
                if length > 0 {
                    unsafe { piece.addAttribute_value_range(NSParagraphStyleAttributeName, &para, objc2_foundation::NSRange::new(0, length)) };
                    self.out.appendAttributedString(&piece);
                }
                let end = Look { font: font(body(), header, false, false), color: ink.text.clone(), paragraph: para, strike: false, shade: None };
                append(&self.out, "\n", &end);
            }
        }
        if let Some(saved) = saved {
            let wide = std::mem::replace(&mut self.out, saved);
            let para = paragraph(0.0, 0.0, 0.0, 1.0);
            let holder = crate::wide::table_holder(&wide, total, self.page.width);
            append_attachment(&self.out, &holder, &para);
            let end = Look { font: font(body(), false, false, false), color: ink.text.clone(), paragraph: para, strike: false, shade: None };
            append(&self.out, "\n", &end);
        }
        // AppKit drops margins below a table with collapsed borders: a
        // short empty line gives the space instead.
        let gap = Look { font: font(9.0, false, false, false), color: ink.text.clone(), paragraph: paragraph(0.0, 0.0, 0.0, 1.0), strike: false, shade: None };
        append(&self.out, "\n", &gap);
    }
}

/// Scale a laid-out cell's text by `fit` (its pictures keep their size).
fn shrink(piece: &NSMutableAttributedString, fit: f64) {
    let length = piece.length();
    let mut at = 0;
    while at < length {
        let mut span = objc2_foundation::NSRange::new(0, 0);
        let value = unsafe { piece.attribute_atIndex_effectiveRange(NSFontAttributeName, at, &mut span) };
        if let Some(face) = value.and_then(|value| value.downcast::<NSFont>().ok()) {
            let descriptor = face.fontDescriptor();
            if let Some(smaller) = NSFont::fontWithDescriptor_size(&descriptor, face.pointSize() * fit) {
                unsafe { piece.addAttribute_value_range(NSFontAttributeName, &smaller, span) };
            }
        }
        at = (span.location + span.length).max(at + 1);
    }
}

/// A laid-out cell's longest word, widest picture or formula, and width on
/// one line, in points.
fn measure_cell(piece: &NSMutableAttributedString) -> (f64, f64, f64) {
    use objc2_app_kit::NSAttributedStringNSStringDrawing;
    let one = piece.size().width.ceil();
    // Each word measured in its own fonts; a little over, so the widest
    // never needs to break.
    let text: Vec<u16> = piece.string().to_string().encode_utf16().collect();
    let mut word: f64 = 0.0;
    let mut start = None;
    for (at, unit) in text.iter().copied().chain([u16::from(b' ')]).enumerate() {
        let space = unit == u16::from(b' ') || unit == u16::from(b'\n') || unit == u16::from(b'\t') || unit == 0xa0 || unit == 0xfffc;
        match (space, start) {
            (false, None) => start = Some(at),
            (true, Some(first)) => {
                let range = objc2_foundation::NSRange::new(first, at - first);
                word = word.max(piece.attributedSubstringFromRange(range).size().width);
                start = None;
            }
            _ => {}
        }
    }
    let word = word.ceil() + 4.0;
    let mut object: f64 = 0.0;
    let length = piece.length();
    let mut at = 0;
    while at < length {
        let mut span = objc2_foundation::NSRange::new(0, 0);
        let value = unsafe { piece.attribute_atIndex_effectiveRange(objc2_app_kit::NSAttachmentAttributeName, at, &mut span) };
        if let Some(attachment) = value.and_then(|value| value.downcast::<NSTextAttachment>().ok()) {
            object = object.max(attachment.bounds().size.width);
        }
        at = (span.location + span.length).max(at + 1);
    }
    (word, object, one)
}

/// Where a list item's first run has its task box (`☐ `/`☑ `, maybe after
/// an ordered item's "3. "): the glyph's byte offset and whether it is ticked.
fn task_at(first: &str) -> Option<(usize, bool)> {
    let digits = first.chars().take_while(char::is_ascii_digit).count();
    let at = if digits > 0 && first[digits..].starts_with(". ") { digits + 2 } else { 0 };
    crate::task_box::marker(&first[at..]).map(|checked| (at, checked))
}

/// A task's checkbox (`task_box`), drawn when shown so it stays sharp at
/// any zoom, centred on the capitals' middle: an outline in the muted ink, or the
/// accent filled with an on-accent check mark.
fn task_attachment(checked: bool, size: f64, ink: &Ink) -> Retained<NSAttributedString> {
    use objc2::runtime::Bool;
    use objc2_app_kit::{NSBezierPath, NSLineCapStyle, NSLineJoinStyle};
    let geometry = crate::task_box::TaskBox::new(size, 0.0, 0.0);
    let side = geometry.size;
    let shape = crate::task_box::TaskBox { y: 0.0, ..geometry };
    let (fill, mark, edge) = (ink.accent.clone(), ink.on_accent.clone(), ink.muted.clone());
    let handler = block2::RcBlock::new(move |_: NSRect| -> Bool {
        if checked {
            fill.setFill();
            let square = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(square, shape.radius, shape.radius).fill();
            let [first, corner, last] = shape.check();
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(first.0, first.1));
            path.lineToPoint(NSPoint::new(corner.0, corner.1));
            path.lineToPoint(NSPoint::new(last.0, last.1));
            path.setLineWidth(shape.check_stroke);
            path.setLineCapStyle(NSLineCapStyle::Round);
            path.setLineJoinStyle(NSLineJoinStyle::Round);
            mark.setStroke();
            path.stroke();
        } else {
            // The outline drawn inside the box.
            let inset = shape.border / 2.0;
            let square = NSRect::new(NSPoint::new(inset, inset), NSSize::new(side - shape.border, side - shape.border));
            let radius = (shape.radius - inset).max(0.0);
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(square, radius, radius);
            path.setLineWidth(shape.border);
            edge.setStroke();
            path.stroke();
        }
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), true, &handler);
    image.setAccessibilityDescription(Some(&NSString::from_str(if checked { "checked" } else { "not checked" })));
    let attachment = NSTextAttachment::new();
    attachment.setImage(Some(&image));
    // Bounds are y-up from the baseline: the box's bottom edge.
    attachment.setBounds(NSRect::new(NSPoint::new(0.0, -(geometry.y + side)), NSSize::new(side, side)));
    // VoiceOver reads the box as a checkbox with its state (`page_access`).
    let boxed = objc2_foundation::NSMutableAttributedString::from_attributed_nsstring(&NSAttributedString::attributedStringWithAttachment(&attachment));
    unsafe {
        boxed.addAttribute_value_range(&NSString::from_str(crate::page_focus::TASK), &NSString::from_str(if checked { "1" } else { "0" }), objc2_foundation::NSRange::new(0, boxed.length()))
    };
    Retained::into_super(boxed)
}

/// `picture` named `label` for VoiceOver (`page_focus::LABEL`): a
/// formula's TeX, a picture's alt text, a diagram's kind.
fn labelled(picture: &NSAttributedString, label: &str) -> Retained<NSAttributedString> {
    let named = objc2_foundation::NSMutableAttributedString::from_attributed_nsstring(picture);
    if !label.is_empty() {
        unsafe { named.addAttribute_value_range(&NSString::from_str(crate::page_focus::LABEL), &NSString::from_str(label), objc2_foundation::NSRange::new(0, named.length())) };
    }
    Retained::into_super(named)
}

/// A drawn formula: named by its TeX for VoiceOver and carrying the TeX
/// for Find (`page_focus::TEX`).
fn formula_labelled(picture: &NSAttributedString, tex: &str) -> Retained<NSAttributedString> {
    let named = objc2_foundation::NSMutableAttributedString::from_attributed_nsstring(&labelled(picture, tex));
    if !tex.is_empty() {
        unsafe { named.addAttribute_value_range(&NSString::from_str(crate::page_focus::TEX), &NSString::from_str(tex), objc2_foundation::NSRange::new(0, named.length())) };
    }
    Retained::into_super(named)
}

impl Writer<'_> {
    /// A task item's marker (an ordered item's number, the box, the glyph
    /// kept invisibly for copying and search, an en space), returning the
    /// item's paragraph style with wrapped lines hanging under its text.
    fn task_marker(&mut self, number: &str, checked: bool, size: f64, para: &Retained<NSMutableParagraphStyle>, source: Option<usize>) -> Retained<NSMutableParagraphStyle> {
        use objc2_app_kit::NSAttributedStringNSStringDrawing;
        let ink = self.page.ink;
        let hung = objc2_foundation::NSMutableCopying::mutableCopy(&**para);
        let look = Look { font: font(size, false, false, false), color: ink.text.clone(), paragraph: hung.clone(), strike: false, shade: None };
        let marker = NSMutableAttributedString::new();
        append(&marker, number, &look);
        let boxed = marker.length();
        append_attachment(&marker, &task_attachment(checked, size, ink), &hung);
        // A click on the box ticks it in the note (`TASK_LINK` + the item's source byte).
        if let Some(source) = source {
            link(&marker, boxed, &format!("{TASK_LINK}{source}"));
        }
        let hidden = Look { font: font(size * 0.01, false, false, false), color: NSColor::clearColor(), paragraph: hung.clone(), strike: false, shade: None };
        append(&marker, if checked { "☑" } else { "☐" }, &hidden);
        // The en space, kerned so the gap is exactly `task_box::GAP` em
        // (Manrope's en space is narrower than half an em).
        let gap = marker.length();
        append(&marker, "\u{2002}", &look);
        let space = marker.attributedSubstringFromRange(objc2_foundation::NSRange::new(gap, 1)).size().width;
        let kern = NSNumber::new_f64(crate::task_box::GAP * size - space);
        unsafe { marker.addAttribute_value_range(objc2_app_kit::NSKernAttributeName, &kern, objc2_foundation::NSRange::new(gap, 1)) };
        // The box hangs left of the item's text column, as a bullet does
        // (`crate::hang`), so task and bullet items share one column.
        let (first, column) = crate::hang::hanging(para.headIndent(), marker.size().width);
        hung.setFirstLineHeadIndent(first);
        hung.setHeadIndent(column);
        self.out.appendAttributedString(&marker);
        hung
    }
}

/// A deck control (a picture) that answers clicks: tagged with its deck
/// and part, under the pointing hand.
fn tagged(target: &NSMutableAttributedString, picture: &NSAttributedString, paragraph: &NSMutableParagraphStyle, deck: u64, part: &str) {
    let start = target.length();
    append_attachment(target, picture, paragraph);
    let range = objc2_foundation::NSRange::new(start, target.length() - start);
    let tag = NSString::from_str(&crate::stepnav::tag(deck, part));
    let hand = objc2_app_kit::NSCursor::pointingHandCursor();
    unsafe {
        target.addAttribute_value_range(crate::steps::part_key(), &tag, range);
        target.addAttribute_value_range(objc2_app_kit::NSCursorAttributeName, &hand, range);
    }
}

/// The presenter's page: one deck alone, its pictures up to `pictures` tall.
pub fn presenter(source: &str, page: &Page, pictures: f64) -> Retained<NSMutableAttributedString> {
    crate::pictures::begin();
    let mut writer = Writer { out: NSMutableAttributedString::new(), page, callout: None, fold: None, max_height: pictures, presenting: true, sizes: Vec::new(), prefix: None, in_cell: false };
    writer.card(source, 0.0);
    writer.out
}

/// Read mode: the note as the reader sees it.
///
/// Formulas, figures and pictures not drawn yet are placeholders inside
/// `pictures::deferring(true, ..)`, their jobs and slots then taken from
/// `pictures`; otherwise they are drawn here.
pub fn read(source: &str, page: &Page) -> Retained<NSMutableAttributedString> {
    crate::pictures::begin();
    read_with(source, page, PAGE_FIGURE)
}

/// A callout's padding inside its panel (GTK `.callout`: 18 px across, 12 down).
const CALLOUT_PAD: (f64, f64) = (20.0, 12.0);

/// GTK's callout accents (`decorations::callout_color`): dark, then light;
/// other kinds take the theme's accent.
fn callout_accent(kind: &str, ink: &Ink) -> Retained<NSColor> {
    let (dark, light) = match kind {
        "tip" | "success" | "check" => (0x39aa7a, 0x1b6948),
        "warning" | "caution" => (0xd49a3d, 0x7d520d),
        "error" | "danger" | "failure" => (0xdf6f72, 0xa52b30),
        "info" | "question" => (0x65a7e6, 0x245d92),
        "example" | "abstract" | "summary" => (0xad8be3, 0x6b3998),
        _ => return ink.accent.clone(),
    };
    let rgb: u32 = if ink.dark { dark } else { light };
    let channel = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(channel(16), channel(8), channel(0), 1.0)
}

/// The shared reader's callout icons (`.callout-title::before`).
fn callout_icon(kind: &str) -> &'static str {
    match kind {
        "tip" | "hint" => include_str!("../../../public/icons/CalloutTip.svg"),
        "warning" | "caution" => include_str!("../../../public/icons/CalloutWarning.svg"),
        "error" | "danger" => include_str!("../../../public/icons/CalloutError.svg"),
        "success" => include_str!("../../../public/icons/CalloutSuccess.svg"),
        "question" | "faq" => include_str!("../../../public/icons/CalloutQuestion.svg"),
        "answer" | "solution" => include_str!("../../../public/icons/CalloutAnswer.svg"),
        "example" => include_str!("../../../public/icons/CalloutExample.svg"),
        "quote" => include_str!("../../../public/icons/CalloutQuote.svg"),
        _ => include_str!("../../../public/icons/CalloutInfo.svg"),
    }
}

/// A callout's first line (its title, formulas kept as runs) and the runs
/// after it.
fn callout_title(runs: &[Run]) -> (Vec<Run>, Vec<Run>) {
    let mut title: Vec<Run> = Vec::new();
    let mut rest = Vec::new();
    let mut split = false;
    for run in runs {
        if split {
            rest.push(run.clone());
            continue;
        }
        match run.text.split_once('\n') {
            Some((head, tail)) if run.kind == RunKind::Text => {
                title.push(Run { text: head.to_string(), ..run.clone() });
                if !tail.is_empty() {
                    rest.push(Run { text: tail.to_string(), ..run.clone() });
                }
                split = true;
            }
            _ => title.push(run.clone()),
        }
    }
    // Trimmed at both ends, as the title text was.
    if let Some(first) = title.first_mut().filter(|run| run.kind == RunKind::Text) {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = title.last_mut().filter(|run| run.kind == RunKind::Text) {
        last.text = last.text.trim_end().to_string();
    }
    title.retain(|run| !(run.kind == RunKind::Text && run.text.is_empty()));
    (title, rest)
}

/// GTK's callout panel: tinted with its accent, a hairline edge, and the
/// accent's bar down the left.
fn callout_panel(accent: &NSColor, indent: f64) -> Retained<NSTextBlock> {
    let panel = callout_card(accent, indent, None);
    // GTK's 1.55em outside. TextKit adds the paragraph above's .95em to the
    // top margin (GTK collapses them), so the top takes only the rest.
    margin(&panel, indent, 0.6 * body(), 1.55 * body());
    panel
}

/// A plain quote's card, as Android's and GTK's: the callout card in the
/// muted tone, quieter (5% wash, 30% hairline, 50% bar), no icon.
fn quote_panel(muted: &NSColor, indent: f64) -> Retained<NSTextBlock> {
    let panel = quote_card(muted, indent);
    margin(&panel, indent, 0.6 * body(), 1.55 * body());
    panel
}

/// The quiet card itself (Read's panel and Live's lines).
fn quote_card(muted: &NSColor, indent: f64) -> Retained<NSTextBlock> {
    let holder = NSTextTable::new();
    holder.setNumberOfColumns(1);
    holder.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::AutomaticLayoutAlgorithm);
    holder.setValue_type_forDimension(100.0, NSTextBlockValueType::PercentageValueType, NSTextBlockDimension::Width);
    let cell = RoundedCell::with_icon(&holder, &muted.colorWithAlphaComponent(0.05), 14.0, Some(muted.colorWithAlphaComponent(0.3)), Some(muted.colorWithAlphaComponent(0.5)), None);
    pad(&cell, CALLOUT_PAD.0, CALLOUT_PAD.1);
    margin(&cell, indent, 6.0, 18.0);
    Retained::into_super(Retained::into_super(cell))
}

/// Live's code card: Read's rounded code surface around a fenced block.
fn live_code_card(ink: &Ink) -> Retained<NSTextBlock> {
    let holder = NSTextTable::new();
    holder.setNumberOfColumns(1);
    holder.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::AutomaticLayoutAlgorithm);
    holder.setValue_type_forDimension(100.0, NSTextBlockValueType::PercentageValueType, NSTextBlockDimension::Width);
    let cell = RoundedCell::styled(&holder, &ink.code, CODE_RADIUS, Some(ink.line.colorWithAlphaComponent(0.6)), None);
    pad(&cell, CODE_PAD.0, CODE_PAD.1);
    margin(&cell, 0.0, 4.0, 12.0);
    Retained::into_super(Retained::into_super(cell))
}

/// A callout's card; Live's carries its icon (`callout_icon_image`).
fn callout_card(accent: &NSColor, indent: f64, icon: Option<(Retained<objc2_app_kit::NSImage>, f64)>) -> Retained<NSTextBlock> {
    let holder = NSTextTable::new();
    holder.setNumberOfColumns(1);
    holder.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::AutomaticLayoutAlgorithm);
    holder.setValue_type_forDimension(100.0, NSTextBlockValueType::PercentageValueType, NSTextBlockDimension::Width);
    // GTK's callout: a 14 pt rounded card, accent fill and hairline edge,
    // and a 4 pt accent bar inset 12 pt from top and bottom.
    let cell = RoundedCell::with_icon(&holder, &accent.colorWithAlphaComponent(0.08), 14.0, Some(accent.colorWithAlphaComponent(0.36)), Some(objc2::Message::retain(accent)), icon);
    pad(&cell, CALLOUT_PAD.0, CALLOUT_PAD.1);
    margin(&cell, indent, 6.0, 18.0);
    Retained::into_super(Retained::into_super(cell))
}

impl Writer<'_> {
    /// A callout's title line: its icon in the accent, then the title in bold.
    fn callout_heading(&mut self, kind: &str, title: &[Run], accent: &Retained<NSColor>, panel: &Retained<NSTextBlock>) {
        let para = paragraph(0.0, 0.45 * body(), 0.0, line_multiple(body(), leading()));
        in_block(&para, panel.clone());
        let size = (1.15 * 0.89 * body()).round();
        let ink = callout_hex(accent);
        let svg = regex::Regex::new(r##"fill="#[0-9a-fA-F]{3,6}""##)
            .map(|fill| fill.replace_all(callout_icon(kind), format!("fill=\"{ink}\"").as_str()).into_owned())
            .unwrap_or_else(|_| callout_icon(kind).to_string());
        if let Some(image) = crate::pictures::icon(&svg, size, self.page.scale) {
            let attachment = NSTextAttachment::new();
            attachment.setImage(Some(&image));
            // Centred on the title's x-height, as GTK places it.
            attachment.setBounds(NSRect::new(NSPoint::new(0.0, -0.18 * size), NSSize::new(size, size)));
            append_attachment(&self.out, &NSAttributedString::attributedStringWithAttachment(&attachment), &para);
            append(&self.out, "\u{2002}", &Look { font: font(body(), true, false, false), color: accent.clone(), paragraph: para.clone(), strike: false, shade: None });
        }
        let look = Look { font: font(body(), true, false, false), color: accent.clone(), paragraph: para, strike: false, shade: None };
        let start = self.out.length();
        // A foldable callout's title toggles it, its chevron showing which way.
        let chevron = match self.fold {
            Some((_, true)) => " \u{25BE}",
            Some((_, false)) => " \u{25B8}",
            None => "",
        };
        // The title's formulas in the accent, as GTK draws them.
        let tint = callout_rgb(accent);
        for run in title {
            let formula = matches!(run.kind, RunKind::Math | RunKind::DisplayMath)
                .then(|| crate::pictures::formula(&run.text, run.kind == RunKind::DisplayMath, body(), self.page.scale, tint))
                .flatten()
                .map(|picture| formula_labelled(&picture, run.text.trim()));
            match formula {
                Some(picture) => append_attachment(&self.out, &picture, &look.paragraph),
                None => append(&self.out, &run.text, &look),
            }
        }
        append(&self.out, chevron, &look);
        if let Some((number, _)) = self.fold {
            link(&self.out, start, &format!("{CALLOUT_LINK}{number}"));
        }
        append(&self.out, "\n", &look);
    }
}

/// An sRGB colour as RGB bytes, for a formula drawn in it.
fn callout_rgb(color: &NSColor) -> [u8; 3] {
    let srgb = objc2_app_kit::NSColorSpace::sRGBColorSpace();
    let color = color.colorUsingColorSpace(&srgb).unwrap_or_else(|| objc2::Message::retain(color));
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(color.redComponent()), byte(color.greenComponent()), byte(color.blueComponent())]
}

/// An sRGB colour as `#rrggbb`, for tinting an SVG.
fn callout_hex(color: &NSColor) -> String {
    let srgb = objc2_app_kit::NSColorSpace::sRGBColorSpace();
    let color = color.colorUsingColorSpace(&srgb).unwrap_or_else(|| objc2::Message::retain(color));
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(color.redComponent()), byte(color.greenComponent()), byte(color.blueComponent()))
}

use crate::read_patch::{Cache, Group, Layout};
use objc2_foundation::NSRange;

#[derive(Default)]
pub struct Changes {
    incremental: bool,
    replacements: Vec<(NSRange, NSRange)>,
    anchors: Vec<(usize, Option<usize>)>,
}

impl Changes {
    pub fn apply(&self, storage: &objc2_app_kit::NSTextStorage, content: &NSAttributedString) {
        if !self.incremental {
            storage.setAttributedString(content);
        } else if !self.replacements.is_empty() || !self.anchors.is_empty() {
            storage.beginEditing();
            let key = NSString::from_str(crate::split::SOURCE);
            for &(at, offset) in &self.anchors {
                let range = NSRange::new(at, 1);
                unsafe {
                    if let Some(unit) = offset {
                        storage.addAttribute_value_range(&key, &NSNumber::new_usize(unit), range);
                    } else {
                        storage.removeAttribute_range(&key, range);
                    }
                }
            }
            // Use the old coordinates, starting at the end so earlier ones stay valid.
            for &(old, new) in self.replacements.iter().rev() {
                storage.replaceCharactersInRange_withAttributedString(old, &content.attributedSubstringFromRange(new));
            }
            storage.endEditing();
        }
    }
}

struct Pass<'a> {
    previous: Option<&'a Cache>,
    offsets: Vec<Option<usize>>,
    groups: Vec<Group>,
    changes: &'a mut Changes,
    dirty: std::collections::HashSet<usize>,
    next: usize,
    writing: Option<(usize, usize)>,
    length: usize,
    /// The width changed: the properties card is drawn again too.
    resized: bool,
}

impl Pass<'_> {
    fn finish(&mut self, end: usize) {
        let Some((i, start)) = self.writing.take() else { return };
        let group = &mut self.groups[i];
        group.text = self.length..self.length + end - start;
        group.slots.end = crate::pictures::slot_count();
        self.length = group.text.end;
        if let Some(old) = self.previous {
            let range = &old.groups[i].text;
            self.changes.replacements.push((NSRange::new(range.start, range.len()), NSRange::new(start, end - start)));
        }
    }

    fn enter(&mut self, index: usize, out: usize, blocks: &[Block]) -> Option<usize> {
        if self.groups.get(self.next)?.blocks.start != index { return None; }
        self.finish(out);
        let i = self.next;
        self.next += 1;
        let group = &mut self.groups[i];
        if let Some(old) = self.previous {
            if old.reuse(i, blocks, &self.dirty) {
                group.text = self.length..self.length + old.groups[i].text.len();
                self.length = group.text.end;
                group.slots = old.groups[i].slots.clone();
                group.marks.clone_from(&old.groups[i].marks);
                for &(block, relative) in &group.marks {
                    if old.offsets[block] != self.offsets[block] {
                        self.changes.anchors.push((old.groups[i].text.start + relative, self.offsets[block]));
                    }
                }
                return Some(group.blocks.end);
            }
        }
        group.slots.start = crate::pictures::slot_count();
        self.writing = Some((i, out));
        None
    }
}

/// TextKit keeps the unchanged parts, including attachments filled since
/// the previous pass. Retain the model and ranges, never a second text view.
pub fn update(source: &str, page: &Page, appearance: &Value, length: usize, cache: &mut Cache,
              slots: &mut crate::pictures::Slots, changes: &mut Changes) -> Retained<NSMutableAttributedString> {
    let mut blocks = smd_document::rich_presentation_html(source);
    let layout = Layout { width: page.width, scale: page.scale, size: body(), folder: page.folder.map(Path::to_owned),
        appearance: appearance.clone(), properties: crate::properties::parse(source) };
    let Some(groups) = crate::read_patch::groups(&blocks) else {
        *cache = Cache::default();
        crate::pictures::begin();
        return write_blocks(source, page, PAGE_FIGURE, &blocks, None);
    };
    // Compact obsolete placeholder numbers periodically during extended edits.
    let reuse = slots.slots.len() < 8192 && cache.compatible(&layout, length, &blocks, &groups);
    // A new width: only what is drawn to the width is written again.
    let resized = reuse && cache.layout.as_ref().is_some_and(|old| old.width != layout.width);
    if resized {
        cache.invalidate(crate::read_patch::sized);
    }
    if crate::perf::on() {
        if let Some(old) = &cache.layout {
            eprintln!("reze-perf previous={} current={} slots={} width={}->{} scale={}->{} size={}->{} appearance={} folder={} properties={} reuse={}",
                cache.length, length, slots.slots.len(), old.width, layout.width, old.scale, layout.scale,
                old.size, layout.size, old.appearance == layout.appearance, old.folder == layout.folder,
                old.properties == layout.properties, reuse);
        }
    }
    changes.incremental = reuse;
    // Every landed attachment is already visible. Let the completion
    // callback measure its table once, after the other cells arrive.
    let dirty = if reuse && crate::pictures::busy() {
        Default::default()
    } else {
        slots.dirty.take()
    };
    if reuse {
        crate::pictures::resume(std::mem::take(slots));
    } else {
        crate::pictures::begin();
    }
    let offsets = crate::read_patch::offsets(source, &mut blocks);
    let previous = reuse.then_some(&*cache);
    let mut pass = Pass { previous, offsets, groups, changes, dirty, next: 0, writing: None, length: 0, resized };
    let content = write_blocks(source, page, PAGE_FIGURE, &blocks, Some(&mut pass));
    pass.finish(content.length());
    if crate::perf::on() {
        eprintln!("reze-perf read-update groups={} changed={} utf16={}", pass.groups.len(),
            if reuse { pass.changes.replacements.len() } else { pass.groups.len() }, pass.length);
    }
    *cache = Cache { layout: Some(layout), blocks, offsets: pass.offsets, groups: pass.groups, length: pass.length };
    content
}

fn read_with(source: &str, page: &Page, max_height: f64) -> Retained<NSMutableAttributedString> {
    write_blocks(source, page, max_height, &smd_document::rich_presentation_html(source), None)
}

fn write_blocks(source: &str, page: &Page, max_height: f64, blocks: &[Block], mut pass: Option<&mut Pass<'_>>) -> Retained<NSMutableAttributedString> {
    // The probe's totals per kind of block (`REZE_PERF`).
    let timing = crate::perf::on() && max_height == PAGE_FIGURE;
    let mut times: std::collections::BTreeMap<&'static str, (usize, f64)> = std::collections::BTreeMap::new();
    let mut clock = std::time::Instant::now();
    let mut tick = |label: &'static str, clock: &mut std::time::Instant| {
        if timing {
            let entry = times.entry(label).or_default();
            entry.0 += 1;
            entry.1 += clock.elapsed().as_secs_f64() * 1000.0;
            *clock = std::time::Instant::now();
        }
    };
    // Raw HTML's common tags render, as GTK's Read (`rich_presentation_html`).

    // Every formula of the note in one engine pass (when drawn here).
    let snippets: Vec<smd_document::MathSnippet> = blocks
        .iter()
        .filter(|block| block.kind != BlockKind::Code)
        .flat_map(|block| block.runs.iter())
        .filter(|run| matches!(run.kind, RunKind::Math | RunKind::DisplayMath))
        .map(|run| smd_document::MathSnippet { tex: run.text.clone(), display: run.kind == RunKind::DisplayMath })
        .collect();
    let mut snippets = snippets;
    snippets.sort_by(|a, b| (&a.tex, a.display).cmp(&(&b.tex, b.display)));
    snippets.dedup_by(|a, b| a.tex == b.tex && a.display == b.display);
    let ahead: Vec<(String, bool)> = snippets.into_iter().map(|snippet| (snippet.tex, snippet.display)).collect();
    crate::pictures::typeset_ahead(&ahead);
    tick("typeset-ahead", &mut clock);
    let mut writer = Writer { out: NSMutableAttributedString::new(), page, max_height, presenting: false, callout: None, fold: None, sizes: Vec::new(), prefix: None, in_cell: false };
    // Every heading's #anchor, numbered in reading order as on the other
    // platforms (folded sections are skipped below but still count).
    let mut ids = smd_document::anchors::HeadingIds::default();
    let anchors: Vec<Option<String>> = blocks
        .iter()
        .map(|block| (block.kind == BlockKind::Heading).then(|| ids.next(&block.runs.iter().map(|run| run.text.as_str()).collect::<String>())))
        .collect();
    let mut index = 0;
    let mut headings = 0;
    let mut callouts = 0;
    let mut plain_quote = false;
    // The front matter as GTK's properties card, above the note.
    let front = crate::properties::parse(source);
    if let Some(p) = pass.as_deref_mut().filter(|p| p.previous.is_some() && !(p.resized && front.is_some())) {
        let previous = p.previous.unwrap();
        p.length = previous.groups.first().map_or(previous.length, |g| g.text.start);
    } else if let Some(properties) = front {
        let card = crate::props_card::card(&properties, page.ink, page.width - 12.0);
        // GTK's `margin: 0 0 1.65em` at the card's max(13px, .86em) size.
        let para = paragraph(8.0, 1.65 * (0.86 * body()).max(13.0), 0.0, 1.0);
        append_attachment(&writer.out, &card, &para);
        append(&writer.out, "\n", &Look { font: font(body(), false, false, false), color: page.ink.text.clone(), paragraph: para, strike: false, shade: None });
    }
    if let Some(p) = pass.as_deref_mut() {
        if let Some(previous) = p.previous.filter(|_| p.resized && writer.out.length() > 0) {
            // The card, redrawn to the new width, replaces the old one.
            let old = previous.groups.first().map_or(previous.length, |g| g.text.start);
            p.changes.replacements.push((NSRange::new(0, old), NSRange::new(0, writer.out.length())));
            p.length = writer.out.length();
        } else if p.previous.is_none() {
            p.length = writer.out.length();
        }
    }
    // Each block's start carries its source offset, for Split's scroll sync.
    let (mut byte, mut unit) = (0usize, 0usize);
    let mut mark = |out: &NSMutableAttributedString, begin: usize, index: usize, pass: Option<&mut Pass<'_>>| {
        if let Some(p) = pass {
            if out.length() > begin {
                if let Some((group, start)) = p.writing {
                    p.groups[group].marks.push((index, begin - start));
                }
                if let Some(unit) = p.offsets[index] {
                    unsafe { out.addAttribute_value_range(&NSString::from_str(crate::split::SOURCE), &NSNumber::new_usize(unit), NSRange::new(begin, 1)) };
                }
            }
            return;
        }
        let origin = blocks[index].source_start;
        let (Some(origin), true) = (origin, out.length() > begin) else { return };
        if origin < byte || origin > source.len() || !source.is_char_boundary(origin) {
            return;
        }
        unit += source[byte..origin].encode_utf16().count();
        byte = origin;
        let number = NSNumber::new_usize(unit);
        unsafe { out.addAttribute_value_range(&NSString::from_str(crate::split::SOURCE), &number, objc2_foundation::NSRange::new(begin, 1)) };
    };
    tick("properties", &mut clock);
    while index < blocks.len() {
        if let Some(end) = pass.as_deref_mut().and_then(|p| p.enter(index, writer.out.length(), blocks)) {
            headings += blocks[index..end].iter().filter(|b| b.kind == BlockKind::Heading).count();
            index = end;
            continue;
        }
        let block_index = index;
        let block = &blocks[index];
        let begin = writer.out.length();
        // Runs of plain quotes sit in a quiet card of their own.
        if plain_quote && (block.quote_depth == 0 || block.callout_start.is_some()) {
            writer.callout = None;
            plain_quote = false;
        }
        if block.callout_start.is_none() && block.quote_depth > 0 && writer.callout.is_none() {
            let muted = page.ink.muted.clone();
            writer.callout = Some((quote_panel(&muted, 22.0 * f64::from(block.list_depth)), muted));
            plain_quote = true;
        }
        if let Some(kind) = block.callout_start.as_deref() {
            let accent = callout_accent(kind, page.ink);
            let indent = 22.0 * f64::from(block.list_depth);
            writer.callout = Some((callout_panel(&accent, indent), accent));
            writer.fold = block.callout_fold.map(|initial| {
                callouts += 1;
                let number = callouts - 1;
                (number, initial != FOLDED.with(|folded| folded.borrow().contains(&number)))
            });
        }
        let closes = block.callout_end;
        match block.kind {
            BlockKind::TableRow => {
                let rows: Vec<&Block> = blocks[index..].iter().take_while(|row| row.kind == BlockKind::TableRow).collect();
                index += rows.len();
                writer.table(&rows);
                tick("table", &mut clock);
                mark(&writer.out, begin, block_index, pass.as_deref_mut());
                tick("mark", &mut clock);
                if rows.iter().any(|row| row.callout_end) {
                    writer.callout = None;
                }
                continue;
            }
            BlockKind::Code => {
                match crate::visual::kind(&block.language) {
                    Some(crate::visual::Kind::Steps) if writer.deck(block) => {}
                    Some(kind) if kind != crate::visual::Kind::Steps && writer.figure(block) => {}
                    _ => writer.code_block(block),
                }
                tick("code-figure", &mut clock);
            }
            BlockKind::Heading => {
                // Marked with its place among the headings, for Contents.
                let start = writer.out.length();
                writer.paragraph_block(block);
                let range = objc2_foundation::NSRange::new(start, writer.out.length() - start);
                let place = NSNumber::new_usize(headings);
                unsafe { writer.out.addAttribute_value_range(&NSString::from_str(HEADING), &place, range) };
                headings += 1;
                tick("heading", &mut clock);
            }
            _ if block.details.is_some() => {
                // A <details> summary: a chevron, and a click flips it.
                let details = block.details.unwrap_or_default();
                let section = blocks[..index].iter().filter(|block| block.details.is_some()).count();
                let open = details.open != page.steps.is_some_and(|steps| steps.details.borrow().contains(&section));
                writer.prefix = Some(if open { "▾\u{2002}" } else { "▸\u{2002}" });
                let start = writer.out.length();
                writer.paragraph_block(block);
                let range = objc2_foundation::NSRange::new(start, writer.out.length() - start);
                unsafe {
                    writer.out.addAttribute_value_range(crate::steps::details_key(), &NSString::from_str(&section.to_string()), range);
                    writer.out.addAttribute_value_range(objc2_app_kit::NSCursorAttributeName, &objc2_app_kit::NSCursor::pointingHandCursor(), range);
                }
                mark(&writer.out, begin, block_index, pass.as_deref_mut());
                index += 1 + if open { 0 } else { details.body };
                continue;
            }
            _ => {
                let maths = block.runs.iter().any(|run| matches!(run.kind, RunKind::Math | RunKind::DisplayMath));
                writer.paragraph_block(block);
                tick(if block.callout_start.is_some() || writer.callout.is_some() { "callout" } else if maths { "paragraph-maths" } else { "paragraph" }, &mut clock);
            }
        }
        mark(&writer.out, begin, block_index, pass.as_deref_mut());
        anchor(&writer.out, begin, block, anchors[block_index].as_deref());
        tick("mark", &mut clock);
        // A folded callout shows its title alone.
        if block.callout_start.is_some() && !closes && writer.fold.is_some_and(|(_, open)| !open) {
            index += blocks[index..].iter().position(|next| next.callout_end).unwrap_or(blocks.len() - index - 1);
            writer.callout = None;
            writer.fold = None;
            index += 1;
            continue;
        }
        if closes {
            writer.callout = None;
            writer.fold = None;
        }
        index += 1;
    }
    if timing {
        let line: Vec<String> = times.iter().map(|(label, (count, ms))| format!("{label}:{count}:{ms:.0}")).collect();
        eprintln!("reze-perf read-kinds {} length={}", line.join(" "), writer.out.length());
    }
    writer.out
}

/// A code block's fold caret and Copy button links: `reze-code-fold:<key>`.
pub const CODE_FOLD_LINK: &str = "reze-code-fold:";
pub const CODE_COPY_LINK: &str = "reze-code-copy:";

thread_local! {
    /// Code blocks the reader folded, by `code_key`.
    static CODE_FOLDED: std::cell::RefCell<std::collections::HashSet<u64>> = Default::default();
    /// Each drawn code block's text, for its Copy button.
    static CODE_SOURCES: std::cell::RefCell<std::collections::HashMap<u64, String>> = Default::default();
}

fn code_key(language: &str, code: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (language, code).hash(&mut hasher);
    hasher.finish()
}

/// Fold an open code block or open a folded one.
pub fn toggle_code(key: u64) {
    CODE_FOLDED.with(|folded| {
        let mut folded = folded.borrow_mut();
        if !folded.remove(&key) {
            folded.insert(key);
        }
    });
}

/// A drawn code block's text, for Copy.
pub fn code_source(key: u64) -> Option<String> {
    CODE_SOURCES.with(|sources| sources.borrow().get(&key).cloned())
}

/// The fold caret centred in a tonal accent circle: down when open, right
/// when folded (GTK's well).
fn caret_svg(size: f64, folded: bool, accent: &NSColor) -> String {
    let accent = callout_hex(accent);
    let (a, b, c) = if folded {
        ((0.43, 0.34), (0.59, 0.5), (0.43, 0.66))
    } else {
        ((0.34, 0.42), (0.5, 0.58), (0.66, 0.42))
    };
    let point = |(x, y): (f64, f64)| format!("{:.2} {:.2}", x * size, y * size);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}"><circle cx="{half}" cy="{half}" r="{half}" fill="{accent}" fill-opacity="0.14"/><path d="M{} L{} L{}" fill="none" stroke="{accent}" stroke-width="{stroke:.2}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
        point(a), point(b), point(c), half = size / 2.0, stroke = size * 0.09
    )
}

/// Copy: two rounded sheets in a tonal circle, as GTK's copy button.
fn copy_svg(size: f64, ink: &NSColor) -> String {
    let ink = callout_hex(ink);
    let s = size;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 {s} {s}"><circle cx="{h}" cy="{h}" r="{h}" fill="{ink}" fill-opacity="0.08"/><rect x="{x1:.2}" y="{y1:.2}" width="{w:.2}" height="{w:.2}" rx="{r:.2}" fill="none" stroke="{ink}" stroke-width="{t:.2}"/><path d="M{x0:.2} {y2:.2} V{y0:.2} H{x2:.2}" fill="none" stroke="{ink}" stroke-width="{t:.2}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
        h = s / 2.0, x1 = s * 0.4, y1 = s * 0.4, w = s * 0.3, r = s * 0.05, t = s * 0.07,
        x0 = s * 0.3, y0 = s * 0.3, x2 = s * 0.56, y2 = s * 0.56
    )
}

/// A header icon as a text attachment, centred on the label's line.
fn code_icon(svg: &str, scale: f64, size: f64) -> Option<Retained<NSAttributedString>> {
    let (image, (width, height)) = crate::figures::svg_image(svg, scale, |_| (size, size))?;
    image.setSize(NSSize::new(width, height));
    let attachment = NSTextAttachment::new();
    attachment.setImage(Some(&image));
    attachment.setBounds(NSRect::new(NSPoint::new(0.0, -0.3 * size), NSSize::new(width, height)));
    Some(NSAttributedString::attributedStringWithAttachment(&attachment))
}

fn code_link(out: &NSMutableAttributedString, range: objc2_foundation::NSRange, target: &str, tip: &str) {
    unsafe {
        out.addAttribute_value_range(objc2_app_kit::NSLinkAttributeName, &NSString::from_str(target), range);
        out.addAttribute_value_range(objc2_app_kit::NSCursorAttributeName, &objc2_app_kit::NSCursor::pointingHandCursor(), range);
        out.addAttribute_value_range(objc2_app_kit::NSToolTipAttributeName, &NSString::from_str(tip), range);
    }
}

/// The link a foldable callout's title carries: `reze-callout:<n>`.
pub const CALLOUT_LINK: &str = "reze-callout:";
/// A task box's link: its item's source byte follows.
pub const TASK_LINK: &str = "reze-task:";

thread_local! {
    /// Callouts the reader toggled from their written fold, by number.
    static FOLDED: std::cell::RefCell<std::collections::HashSet<usize>> = Default::default();
}

/// Open a folded callout or fold an open one.
pub fn toggle_callout(number: usize) {
    FOLDED.with(|folded| {
        let mut folded = folded.borrow_mut();
        if !folded.remove(&number) {
            folded.insert(number);
        }
    });
}

/// A new note starts with its callouts as written.
pub fn reset_callouts() {
    FOLDED.with(|folded| folded.borrow_mut().clear());
}

/// Where in-note links land: `RezeAnchor` holds a heading's slug or an
/// equation's `eq-<label>`s, one per line.
pub const ANCHOR: &str = "RezeAnchor";


fn link(out: &NSMutableAttributedString, start: usize, target: &str) {
    let end = out.length();
    if end > start {
        unsafe {
            out.addAttribute_value_range(objc2_app_kit::NSLinkAttributeName, &NSString::from_str(target), objc2_foundation::NSRange::new(start, end - start));
        }
    }
}

fn anchor(out: &NSMutableAttributedString, begin: usize, block: &Block, heading: Option<&str>) {
    let mut names: Vec<String> = block.runs.iter().flat_map(|run| run.anchors.iter().cloned()).collect();
    names.extend(heading.map(str::to_owned));
    if names.is_empty() || out.length() <= begin {
        return;
    }
    unsafe {
        out.addAttribute_value_range(&NSString::from_str(ANCHOR), &NSString::from_str(&names.join("\n")), objc2_foundation::NSRange::new(begin, 1));
    }
}

/// The attribute that numbers Read's headings (as `sidebar::headings`).
pub const HEADING: &str = "RezeHeading";

/// Source mode: the Markdown as typed; GTK's code editor: JetBrains Mono at 0.8 of the reading size
/// on a 1.7 leading.
pub fn source(text: &str, ink: &Ink) -> Retained<NSMutableAttributedString> {
    let out = NSMutableAttributedString::new();
    // What was typed, character for character: no ligatures (`-->` stays three).
    let face = crate::chrome::mono_plain(body() * 0.8, 400.0);
    let natural = face.ascender() - face.descender() + face.leading();
    let line = if natural > 0.0 { 1.7 * body() * 0.8 / natural } else { 1.3 };
    let look = Look {
        font: face,
        color: ink.text.clone(),
        paragraph: paragraph(0.0, 0.0, 0.0, line),
        strike: false,
        shade: None,
    };
    // Wrapped lines under `- `, `1. `, `> `, `# ` or a task box continue
    // under the text, as GTK's Source.
    for piece in text.split_inclusive('\n') {
        match crate::hang::hang_text(piece) {
            Some(marker) => {
                let para = paragraph(0.0, 0.0, 0.0, line);
                para.setHeadIndent(crate::chrome::width(marker, &look.font));
                append(&out, piece, &Look { paragraph: para, font: look.font.clone(), color: look.color.clone(), strike: false, shade: None });
            }
            None => append(&out, piece, &look),
        }
    }
    // And no ligatures from fallback faces either.
    let none = NSNumber::new_i32(0);
    unsafe { out.addAttribute_value_range(objc2_app_kit::NSLigatureAttributeName, &none, objc2_foundation::NSRange::new(0, out.length())) };
    colour_source(&out, text, ink, body() * 0.8);
    out
}

/// Source's syntax colours, as GTK's and Windows' Source (the shared Live
/// spans): headings and callout titles bold in the accent, bold, italic and
/// struck text, maths in the accent and links underlined in it; never
/// another face or size, so the text keeps the editor's grid.
fn colour_source(out: &NSMutableAttributedString, text: &str, ink: &Ink, size: f64) {
    use objc2_app_kit::{NSFontAttributeName, NSForegroundColorAttributeName, NSStrikethroughStyleAttributeName, NSUnderlineStyleAttributeName};
    // The rich layout marks callout titles too; markers and maths commands
    // go on last, over what they sit in.
    let mut spans = smd_document::live_layout(text, true).0;
    spans.sort_by_key(|span| matches!(span.style, smd_document::LiveStyle::Marker | smd_document::LiveStyle::MathCommand));
    if spans.is_empty() || out.length() != text.encode_utf16().count() {
        return;
    }
    // UTF-16 offsets of every byte boundary, built once.
    let mut units = vec![0usize; text.len() + 1];
    let mut unit = 0;
    for (byte, c) in text.char_indices() {
        units[byte] = unit;
        unit += c.len_utf16();
    }
    units[text.len()] = unit;
    let bold = crate::chrome::mono_plain(size, 700.0);
    let manager = objc2_app_kit::NSFontManager::sharedFontManager(objc2::MainThreadMarker::new().expect("main thread"));
    let italic = manager.convertFont_toHaveTrait(&crate::chrome::mono_plain(size, 400.0), objc2_app_kit::NSFontTraitMask::ItalicFontMask);
    let single = NSNumber::new_isize(1);
    let regular = crate::chrome::mono_plain(size, 400.0);
    // GTK's Source palette, shared (smd_document::syntax::source_ink).
    let palette = smd_document::syntax::source_ink(ink.dark);
    let hex = |value: &str| {
        let [r, g, b] = smd_document::syntax::rgb(value).map(|c| f64::from(c) / 255.0);
        NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
    };
    let heading = palette.heading.map_or_else(|| ink.accent.clone(), hex);
    let (marker, link, code, math, command) = (hex(palette.marker), hex(palette.link), hex(palette.code), hex(palette.math), hex(palette.command));
    for span in &spans {
        let (start, end) = (span.bytes.start.min(text.len()), span.bytes.end.min(text.len()));
        if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            continue;
        }
        let range = objc2_foundation::NSRange::new(units[start], units[end] - units[start]);
        unsafe {
            match span.style {
                smd_document::LiveStyle::Heading(_) => {
                    out.addAttribute_value_range(NSFontAttributeName, &bold, range);
                    out.addAttribute_value_range(NSForegroundColorAttributeName, &heading, range);
                }
                smd_document::LiveStyle::CalloutTitle => {
                    out.addAttribute_value_range(NSFontAttributeName, &bold, range);
                    out.addAttribute_value_range(NSForegroundColorAttributeName, &ink.accent, range);
                }
                // `#`, `**`, `[!NOTE]`, fences and properties, as GTK's Source.
                smd_document::LiveStyle::Marker | smd_document::LiveStyle::Properties => {
                    out.addAttribute_value_range(NSFontAttributeName, &regular, range);
                    out.addAttribute_value_range(NSForegroundColorAttributeName, &marker, range);
                }
                smd_document::LiveStyle::Code => out.addAttribute_value_range(NSForegroundColorAttributeName, &code, range),
                smd_document::LiveStyle::Bold => out.addAttribute_value_range(NSFontAttributeName, &bold, range),
                smd_document::LiveStyle::Italic => out.addAttribute_value_range(NSFontAttributeName, &italic, range),
                smd_document::LiveStyle::Strike => out.addAttribute_value_range(NSStrikethroughStyleAttributeName, &single, range),
                smd_document::LiveStyle::Math => out.addAttribute_value_range(NSForegroundColorAttributeName, &math, range),
                smd_document::LiveStyle::MathCommand => out.addAttribute_value_range(NSForegroundColorAttributeName, &command, range),
                smd_document::LiveStyle::Link => {
                    out.addAttribute_value_range(NSUnderlineStyleAttributeName, &single, range);
                    out.addAttribute_value_range(NSForegroundColorAttributeName, &link, range);
                }
                _ => {}
            }
        }
    }
    // Fenced code in highlight.js colours, as GTK's and Windows' Source.
    let mut fence: Option<(String, String, usize)> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start_matches(' ');
        let marker = if trimmed.starts_with("```") { Some("```") } else if trimmed.starts_with("~~~") { Some("~~~") } else { None };
        match (&fence, marker) {
            (None, Some(marker)) => fence = Some((marker.to_owned(), fence_language(trimmed), offset + line.len())),
            (Some((open, language, body)), Some(marker)) if marker == open && trimmed.trim_end().trim_start_matches(['`', '~']).is_empty() => {
                let code = &text[*body..offset];
                colour_code(out, units[*body], code, language, ink, size);
                fence = None;
            }
            _ => {}
        }
        offset += line.len();
    }
}

/// Live mode: the Markdown stays editable; headings, emphasis and code take
/// their shape while their marks fade.
pub fn live(text: &str, ink: &Ink) -> Retained<NSMutableAttributedString> {
    // The front matter, as GTK's Live: faint monospace, never Markdown.
    let end = front_matter_end(text).min(text.len());
    if end == 0 {
        return live_from(text, None, ink);
    }
    let out = NSMutableAttributedString::new();
    for line in text[..end].split_inclusive('\n') {
        append(&out, line, &Look { font: font(body(), false, false, true), color: ink.faint.clone(), paragraph: paragraph(0.0, 0.0, 0.0, 1.3), strike: false, shade: None });
    }
    out.appendAttributedString(&live_from(&text[end..], None, ink));
    out
}

/// Where a note's YAML front matter (`---` … `---`) ends, its closing line
/// included; 0 without one.
pub fn front_matter_end(text: &str) -> usize {
    let Some(first) = text.split_inclusive('\n').next() else { return 0 };
    if first.trim_end() != "---" {
        return 0;
    }
    let mut at = first.len();
    for line in text[first.len()..].split_inclusive('\n') {
        at += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            return at;
        }
    }
    0
}

/// Live's styling for `text`, which starts inside a code fence when
/// `fenced`; an edit restyles only the lines it touched with it.
/// `fence`: the language of a code block `text` starts inside (`Some("")`
/// for one without a language), so its lines keep their colours.
pub fn live_from(text: &str, fence: Option<&str>, ink: &Ink) -> Retained<NSMutableAttributedString> {
    let out = NSMutableAttributedString::new();
    let faint = ink.faint.clone();
    let ink_text = ink.text.clone();
    let mut fenced = fence.is_some();
    let mut language = fence.unwrap_or("").to_owned();
    // The open code block's card (GTK's and Android's Live): one block for
    // its fence lines and code.
    let mut code_panel: Option<Retained<NSTextBlock>> = fence.map(|_| live_code_card(ink));
    // The callout the lines sit in (GTK's Live card): Read's panel, its accent.
    let mut callout: Option<(Retained<NSTextBlock>, Retained<NSColor>)> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('>') {
            callout = None;
        } else if callout.is_none() {
            if let Some((kind, _)) = callout_header(trimmed) {
                let accent = callout_accent(&kind, ink);
                callout = Some((callout_card(&accent, 0.0, callout_icon_image(&kind, ink, 2.0)), accent));
            } else if !fenced {
                // A plain quote: Read's quiet card, as GTK's and Windows' Live.
                callout = Some((quote_card(&ink.muted, 0.0), ink.muted.clone()));
            }
        }
        if let Some((panel, accent)) = &callout {
            live_callout_line(&out, line, panel, accent, &ink_text, &faint);
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            if fenced {
                language = fence_language(trimmed);
                code_panel = Some(live_code_card(ink));
            }
            let para = paragraph(0.0, 0.0, 0.0, 1.3);
            if let Some(panel) = &code_panel {
                in_block(&para, panel.clone());
            }
            if !fenced {
                code_panel = None;
            }
            append(&out, line, &Look { font: font(body(), false, false, true), color: faint.clone(), paragraph: para, strike: false, shade: None });
            continue;
        }
        if fenced {
            let start = out.length();
            let para = paragraph(0.0, 0.0, 0.0, 1.3);
            if let Some(panel) = &code_panel {
                in_block(&para, panel.clone());
            }
            append(&out, line, &Look { font: font(body(), false, false, true), color: ink_text.clone(), paragraph: para, strike: false, shade: None });
            colour_code(&out, start, line, &language, ink, body());
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            let size = heading_size(hashes as u8);
            let para = paragraph(14.0, 4.0, 0.0, 1.1);
            let split = line.len() - trimmed.len() + hashes + 1;
            // The `#`s are hidden off the caret's line (`live_widgets`), so
            // wrapped lines start where the first does.
            append(&out, &line[..split], &Look { font: font(size, true, false, false), color: faint.clone(), paragraph: para.clone(), strike: false, shade: None });
            inline(&out, &line[split..], size, true, &para, &ink_text, &faint);
            continue;
        }
        // Wrapped lines of a list item or quote continue under its text.
        let para = paragraph(0.0, 6.0, 0.0, line_multiple(body(), leading()));
        if let Some(marker) = crate::hang::hang_text(line) {
            para.setHeadIndent(crate::chrome::width(marker, &font(body(), false, false, false)));
        }
        let start = out.length();
        inline(&out, line, body(), false, &para, &ink_text, &faint);
        // Manrope substitutes a single glyph for "--". Keep each hyphen
        // distinct on YAML delimiters, including after a partial restyle.
        if trimmed.trim_end() == "---" {
            let range = objc2_foundation::NSRange::new(start, out.length() - start);
            unsafe { out.addAttribute_value_range(objc2_app_kit::NSLigatureAttributeName, &NSNumber::new_i32(0), range) };
        }
    }
    live_links(&out, text, ink);
    out
}

pub use crate::live_plan::callout_header;

/// One line of a callout in Live: in the callout's panel, as Read draws it;
/// its `>` marks faint (hidden off the caret's line), the title in the
/// accent, bold.
fn live_callout_line(
    out: &NSMutableAttributedString,
    line: &str,
    panel: &Retained<NSTextBlock>,
    accent: &Retained<NSColor>,
    ink: &Retained<NSColor>,
    faint: &Retained<NSColor>,
) {
    let para = paragraph(0.0, 2.0, 0.0, line_multiple(body(), leading()));
    in_block(&para, panel.clone());
    let lead = line.len() - line.trim_start().len();
    let trimmed = &line[lead..];
    let mark = |text: &str| append(out, text, &Look { font: font(body(), false, false, false), color: faint.clone(), paragraph: para.clone(), strike: false, shade: None });
    if let Some((_, title)) = callout_header(trimmed) {
        // Room for the icon the card draws, as Read's icon and en space.
        para.setFirstLineHeadIndent((1.15 * 0.89 * body()).round() + 0.5 * body());
        mark(&line[..lead + title]);
        append(out, &line[lead + title..], &Look { font: font(body(), true, false, false), color: accent.clone(), paragraph: para.clone(), strike: false, shade: None });
        return;
    }
    let body_at = trimmed.strip_prefix('>').map_or(0, |rest| 1 + rest.len() - rest.trim_start_matches([' ', '\t']).len());
    mark(&line[..lead + body_at]);
    inline(out, &line[lead + body_at..], body(), false, &para, ink, faint);
}

/// A callout's icon for Live, in its accent, at Read's size: (picture, size).
pub fn callout_icon_image(kind: &str, ink: &Ink, scale: f64) -> Option<(Retained<NSImage>, f64)> {
    let accent = callout_accent(kind, ink);
    let size = (1.15 * 0.89 * body()).round();
    let hex = callout_hex(&accent);
    let svg = regex::Regex::new(r##"fill="#[0-9a-fA-F]{3,6}""##)
        .map(|fill| fill.replace_all(callout_icon(kind), format!("fill=\"{hex}\"").as_str()).into_owned())
        .unwrap_or_else(|_| callout_icon(kind).to_string());
    crate::pictures::icon(&svg, size, scale).map(|image| (image, size))
}

/// A fence line's language (` ```rust {.numbered}` → `rust`).
pub fn fence_language(fence: &str) -> String {
    fence.trim().trim_start_matches(['`', '~']).trim().split([' ', '{']).next().unwrap_or("").to_lowercase()
}

/// Code coloured by the shared highlight.js lexer (`smd_document::syntax`),
/// as GTK, Windows and Android: `code` was appended to `out` at `start`.
fn colour_code(out: &NSMutableAttributedString, start: usize, code: &str, language: &str, ink: &Ink, size: f64) {
    use smd_document::syntax::{self, Kind};
    if code.len() > 60_000 {
        return;
    }
    let spans = syntax::spans(language, code);
    if spans.is_empty() {
        return;
    }
    let mut units = Vec::with_capacity(code.len() + 1);
    let mut at = 0usize;
    for character in code.chars() {
        units.push(at);
        at += character.len_utf16();
    }
    units.push(at);
    let italic = font(size, false, true, true);
    for (from, to, kind) in spans {
        let (Some(&a), Some(&b)) = (units.get(from), units.get(to)) else { continue };
        if b <= a || start + b > out.length() {
            continue;
        }
        let range = objc2_foundation::NSRange::new(start + a, b - a);
        let colour = if kind == Kind::Comment {
            unsafe { out.addAttribute_value_range(NSFontAttributeName, &italic, range) };
            ink.muted.clone()
        } else {
            let hex = syntax::color(kind, ink.dark).trim_start_matches('#');
            match u32::from_str_radix(hex, 16) {
                Ok(rgb) => color(rgb),
                Err(_) => continue,
            }
        };
        unsafe { out.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &colour, range) };
    }
}

/// Links in the accent, underlined, as Read and every other Live draw
/// them (the shared layout finds them; their marks hide in `live_plan`).
fn live_links(out: &NSMutableAttributedString, text: &str, ink: &Ink) {
    if !text.contains("](") && !text.contains('<') {
        return;
    }
    if out.length() != text.encode_utf16().count() {
        return;
    }
    let (spans, _) = smd_document::live_layout(text, true);
    let utf16 = |byte: usize| text.get(..byte).map_or(0, |head| head.encode_utf16().count());
    for span in spans.iter().filter(|span| span.style == smd_document::LiveStyle::Link) {
        let (start, end) = (utf16(span.bytes.start), utf16(span.bytes.end));
        if end <= start {
            continue;
        }
        let range = objc2_foundation::NSRange::new(start, end - start);
        unsafe {
            out.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &ink.accent, range);
            out.addAttribute_value_range(objc2_app_kit::NSUnderlineStyleAttributeName, &NSNumber::new_i32(1), range);
        }
    }
}

/// `**bold**`, `*italic*`, `` `code` `` and `$math$` inside one line.
fn inline(
    out: &NSMutableAttributedString,
    line: &str,
    size: f64,
    heading: bool,
    para: &Retained<NSMutableParagraphStyle>,
    ink: &Retained<NSColor>,
    faint: &Retained<NSColor>,
) {
    let plain = |text: &str, bold: bool, italic: bool, mono: bool| Look {
        font: font(size, bold || heading, italic, mono),
        color: ink.clone(),
        paragraph: para.clone(),
        strike: false,
        shade: None,
    }
    .and_text(text);
    let mark = |text: &str| Look {
        font: font(size, heading, false, false),
        color: faint.clone(),
        paragraph: para.clone(),
        strike: false,
        shade: None,
    }
    .and_text(text);
    let mut rest = line;
    while !rest.is_empty() {
        let next = ["**", "`", "$", "*", "_"]
            .iter()
            .filter_map(|m| rest.find(m).map(|at| (at, *m)))
            .min_by_key(|(at, m)| (*at, std::cmp::Reverse(m.len())));
        let Some((at, marker)) = next else {
            let (look, text) = plain(rest, false, false, false);
            append(out, &text, &look);
            break;
        };
        let after = &rest[at + marker.len()..];
        let Some(close) = after.find(marker).filter(|&c| c > 0) else {
            let (look, text) = plain(&rest[..at + marker.len()], false, false, false);
            append(out, &text, &look);
            rest = after;
            continue;
        };
        let (look, text) = plain(&rest[..at], false, false, false);
        append(out, &text, &look);
        let inner = &after[..close];
        let (bold, italic, mono) = match marker {
            "**" => (true, false, false),
            "*" | "_" => (false, true, false),
            _ => (false, false, true),
        };
        let (look, text) = mark(marker);
        append(out, &text, &look);
        let (look, text) = plain(inner, bold, italic, mono);
        append(out, &text, &look);
        let (look, text) = mark(marker);
        append(out, &text, &look);
        rest = &after[close + marker.len()..];
    }
}

trait AndText {
    fn and_text(self, text: &str) -> (Look, String);
}
impl AndText for Look {
    fn and_text(self, text: &str) -> (Look, String) {
        (self, text.to_owned())
    }
}

#[test]
fn live_yaml_boundaries_disable_hyphen_ligatures() {
    let ink = Ink::new(&Value::Null, "light");
    for text in ["---\ntitle: 🌱\n---\n", "---\r\n"] {
        let styled = live_from(text, None, &ink);
        for (byte, _) in text.match_indices("---") {
            let at = text[..byte].encode_utf16().count();
            let mut span = objc2_foundation::NSRange::new(0, 0);
            let value = unsafe {
                styled.attribute_atIndex_effectiveRange(objc2_app_kit::NSLigatureAttributeName, at, &mut span)
            }.expect("Live YAML ligature setting");
            assert_eq!(value.downcast_ref::<NSNumber>().unwrap().intValue(), 0);
            assert!(span.location + span.length >= at + 3);
        }
    }
}


/// The corner radius of a code card, as GTK's.
const CODE_RADIUS: f64 = 14.0;

pub struct RoundedIvars {
    fill: Retained<NSColor>,
    radius: f64,
    edge: Option<Retained<NSColor>>,
    bar: Option<Retained<NSColor>>,
    /// Live's callout icon, drawn on the card's first line (Read sets it
    /// in the text instead).
    icon: Option<(Retained<objc2_app_kit::NSImage>, f64)>,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGContextGetClipBoundingBox(context: *mut std::ffi::c_void) -> NSRect;
}

/// The area the current drawing may paint, in the view's coordinates.
fn clip_box() -> Option<NSRect> {
    let context = objc2_app_kit::NSGraphicsContext::currentContext()?;
    let port: *mut std::ffi::c_void = unsafe { objc2::msg_send![&*context, graphicsPort] };
    (!port.is_null()).then(|| unsafe { CGContextGetClipBoundingBox(port) })
}

objc2::define_class!(
    /// A text-table cell whose background is a rounded card: AppKit fills
    /// `NSTextBlock` backgrounds as square rectangles.
    #[unsafe(super(NSTextTableBlock, NSTextBlock, objc2_foundation::NSObject))]
    #[ivars = RoundedIvars]
    pub struct RoundedCell;

    impl RoundedCell {
        #[unsafe(method(drawBackgroundWithFrame:inView:characterRange:layoutManager:))]
        fn draw_background(&self, frame: NSRect, _view: &objc2_app_kit::NSView, _range: objc2_foundation::NSRange, _layout: &AnyObject) {
            use objc2::DefinedClass;
            use objc2_app_kit::NSTextBlockLayer;
            use objc2_foundation::NSRectEdge;
            let margin = |edge| self.widthForLayer_edge(NSTextBlockLayer::Margin, edge);
            let (left, right) = (margin(NSRectEdge::MinX), margin(NSRectEdge::MaxX));
            let (top, bottom) = (margin(NSRectEdge::MinY), margin(NSRectEdge::MaxY));
            let mut r = NSRect::new(
                objc2_foundation::NSPoint::new(frame.origin.x + left, frame.origin.y + top),
                objc2_foundation::NSSize::new((frame.size.width - left - right).max(0.0), (frame.size.height - top - bottom).max(0.0)),
            );
            // A block can be laid wider than the text view lets it paint
            // (Live's container): the card fits inside, or its rounded
            // ends, edge and bar are cut off.
            if let Some(clip) = clip_box().filter(|clip| clip.size.width > 0.0 && clip.size.width < 1.0e7) {
                let (from, to) = (r.origin.x.max(clip.origin.x), (r.origin.x + r.size.width).min(clip.origin.x + clip.size.width));
                if to - from > 2.0 * self.ivars().radius {
                    r.origin.x = from;
                    r.size.width = to - from;
                }
            }
            let radius = self.ivars().radius;
            let path = objc2_app_kit::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius);
            self.ivars().fill.setFill();
            path.fill();
            if let Some(edge) = &self.ivars().edge {
                let inner = NSRect::new(
                    objc2_foundation::NSPoint::new(r.origin.x + 0.5, r.origin.y + 0.5),
                    objc2_foundation::NSSize::new((r.size.width - 1.0).max(0.0), (r.size.height - 1.0).max(0.0)),
                );
                let line = objc2_app_kit::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, radius - 0.5, radius - 0.5);
                line.setLineWidth(1.0);
                edge.setStroke();
                line.stroke();
            }
            if let Some(bar) = &self.ivars().bar {
                let mark = NSRect::new(
                    objc2_foundation::NSPoint::new(r.origin.x, r.origin.y + 12.0),
                    objc2_foundation::NSSize::new(4.0, (r.size.height - 24.0).max(1.0)),
                );
                bar.setFill();
                objc2_app_kit::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(mark, 2.0, 2.0).fill();
            }
            if let Some((image, size)) = &self.ivars().icon {
                // Centred on the first line, where the title's indent left room.
                let layout: &objc2_app_kit::NSLayoutManager = unsafe { &*(_layout as *const AnyObject as *const objc2_app_kit::NSLayoutManager) };
                let glyph = layout.glyphIndexForCharacterAtIndex(_range.location);
                let line = unsafe { layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut()) };
                let origin = _view.downcast_ref::<objc2_app_kit::NSTextView>().map_or(objc2_foundation::NSPoint::new(0.0, 0.0), |text| text.textContainerOrigin());
                let pad = self.widthForLayer_edge(NSTextBlockLayer::Padding, NSRectEdge::MinX);
                let at = NSRect::new(
                    objc2_foundation::NSPoint::new((frame.origin.x + left + pad).round(), (origin.y + line.origin.y + (line.size.height - size) / 2.0).round()),
                    objc2_foundation::NSSize::new(*size, *size),
                );
                unsafe { image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(at, NSRect::ZERO, objc2_app_kit::NSCompositingOperation::SourceOver, 1.0, true, None) };
            }
        }
    }
);

#[derive(Clone, Copy)]
pub struct CardSides {
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
}

pub struct CardIvars {
    fill: Retained<NSColor>,
    divider: Option<Retained<NSColor>>,
    sides: CardSides,
}

objc2::define_class!(
    /// One cell of a table card: the card's rounded corners only where the
    /// cell is at the table's edge, a hairline under every row but the last.
    #[unsafe(super(NSTextTableBlock, NSTextBlock, objc2_foundation::NSObject))]
    #[ivars = CardIvars]
    pub struct CardCell;

    impl CardCell {
        #[unsafe(method(drawBackgroundWithFrame:inView:characterRange:layoutManager:))]
        fn draw_card(&self, frame: NSRect, _view: &objc2_app_kit::NSView, _range: objc2_foundation::NSRange, _layout: &AnyObject) {
            use objc2::DefinedClass;
            use objc2_app_kit::{NSBezierPath, NSGraphicsContext, NSTextBlockLayer};
            use objc2_foundation::{NSPoint, NSRectEdge, NSSize};
            let margin = |edge| self.widthForLayer_edge(NSTextBlockLayer::Margin, edge);
            let (left, right) = (margin(NSRectEdge::MinX), margin(NSRectEdge::MaxX));
            let (top, bottom) = (margin(NSRectEdge::MinY), margin(NSRectEdge::MaxY));
            let r = NSRect::new(
                NSPoint::new(frame.origin.x + left, frame.origin.y + top),
                NSSize::new((frame.size.width - left - right).max(0.0), (frame.size.height - top - bottom).max(0.0)),
            );
            let ivars = self.ivars();
            let sides = ivars.sides;
            let radius = 16.0;
            // Stretch the rounded shape past every side that is not the
            // table's edge, and cut it back to the cell: only outer corners round.
            let (grow_left, grow_right) = (if sides.left { 0.0 } else { radius }, if sides.right { 0.0 } else { radius });
            let (grow_up, grow_down) = (if sides.top { 0.0 } else { radius }, if sides.bottom { 0.0 } else { radius });
            let shape = NSRect::new(
                NSPoint::new(r.origin.x - grow_left, r.origin.y - grow_up),
                NSSize::new(r.size.width + grow_left + grow_right, r.size.height + grow_up + grow_down),
            );
            NSGraphicsContext::saveGraphicsState_class();
            NSBezierPath::clipRect(r);
            ivars.fill.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(shape, radius, radius).fill();
            NSGraphicsContext::restoreGraphicsState_class();
            if let Some(divider) = &ivars.divider {
                divider.setFill();
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(r.origin.x, r.origin.y + r.size.height - 1.0), NSSize::new(r.size.width, 1.0)));
            }
        }
    }
);

impl CardCell {
    fn new(table: &NSTextTable, row: usize, column: usize, fill: Retained<NSColor>, divider: Option<Retained<NSColor>>, sides: CardSides) -> Retained<Self> {
        let made = Self::alloc().set_ivars(CardIvars { fill, divider, sides });
        unsafe { objc2::msg_send![super(made), initWithTable: table, startingRow: row as isize, rowSpan: 1isize, startingColumn: column as isize, columnSpan: 1isize] }
    }
}

impl RoundedCell {
    fn new(table: &NSTextTable, fill: &NSColor, radius: f64) -> Retained<Self> {
        Self::styled(table, fill, radius, None, None)
    }

    pub fn styled(table: &NSTextTable, fill: &NSColor, radius: f64, edge: Option<Retained<NSColor>>, bar: Option<Retained<NSColor>>) -> Retained<Self> {
        Self::with_icon(table, fill, radius, edge, bar, None)
    }

    pub fn with_icon(table: &NSTextTable, fill: &NSColor, radius: f64, edge: Option<Retained<NSColor>>, bar: Option<Retained<NSColor>>, icon: Option<(Retained<objc2_app_kit::NSImage>, f64)>) -> Retained<Self> {
        use objc2::Message;
        let made = Self::alloc().set_ivars(RoundedIvars { fill: fill.retain(), radius, edge, bar, icon });
        unsafe { objc2::msg_send![super(made), initWithTable: table, startingRow: 0isize, rowSpan: 1isize, startingColumn: 0isize, columnSpan: 1isize] }
    }
}


/// GTK's `.code-language` chip as an inline picture: the name in bold mono,
/// accent on a 12% accent pill.
fn language_chip(name: &str, font: &NSFont, accent: &NSColor) -> Option<Retained<NSAttributedString>> {
    use objc2_app_kit::{NSBezierPath, NSForegroundColorAttributeName, NSImage, NSStringDrawing, NSTextAttachment};
    use objc2_foundation::{NSDictionary, NSPoint, NSSize};
    let text = NSString::from_str(name);
    let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
        NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[font as &AnyObject, accent as &AnyObject])
    };
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let em = font.pointSize();
    let (pad_x, pad_y) = (0.7 * em, 0.18 * em);
    let chip = NSSize::new((size.width + 2.0 * pad_x).ceil(), (size.height + 2.0 * pad_y).ceil());
    let image = NSImage::initWithSize(<NSImage as AnyThread>::alloc(), chip);
    #[allow(deprecated)]
    image.lockFocus();
    accent.colorWithAlphaComponent(0.12).setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(0.0, 0.0), chip), chip.height / 2.0, chip.height / 2.0).fill();
    unsafe { text.drawAtPoint_withAttributes(NSPoint::new(pad_x, pad_y), Some(&attributes)) };
    #[allow(deprecated)]
    image.unlockFocus();
    let attachment = NSTextAttachment::new();
    attachment.setImage(Some(&image));
    attachment.setBounds(NSRect::new(NSPoint::new(0.0, font.descender() - pad_y), chip));
    Some(NSAttributedString::attributedStringWithAttachment(&attachment))
}
