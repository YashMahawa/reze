//! Find in Read, as GTK's find bar on the reader view (`linux-gtk/src/
//! find.rs`: `select_match` with `active_projection` off): Read is
//! searched in the text it shows, not in the note's Markdown, so the count
//! is what the reader sees and every match is painted where it shows.
//! Matches are found when the search or Read's page changes, never while
//! painting; painting only washes the matches in sight.

use std::ops::Range;

use gpui::{point, px, size, Bounds, Hsla, Pixels, Point, Window};

use crate::page::{ItemKind, Page, PageLayout, Placed};
use crate::palette::Palette;
use crate::richtext::{BoxContent, Paragraph, Piece};

/// Read's matches: byte ranges of its page's text, in order, and the one
/// shown; `loose` when they are only close ones (no exact match).
#[derive(Default, Clone)]
pub struct ReadFind {
    pub ranges: Vec<Range<usize>>,
    pub current: Option<usize>,
    pub loose: bool,
    /// The matches (by index) in steps a deck is not showing: their range
    /// is empty, at the place the step comes in the deck's text.
    pub turns: Vec<(usize, Turn)>,
}

/// The `nth` match of step `step` of deck `deck`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub deck: usize,
    pub step: usize,
    pub nth: usize,
}

/// Any way of finding, as `matches_with` takes it.
pub type Finder = std::rc::Rc<dyn Fn(&str) -> Vec<Range<usize>>>;

/// How this search finds in a text: close matches when it fell back to
/// them, else the term, else the term as pasted text.
pub fn finder(term: &str, options: crate::find::Options, loose: bool) -> Option<Finder> {
    if term.is_empty() {
        return None;
    }
    if loose {
        let close = crate::find::loose_ranges(term);
        return Some(std::rc::Rc::new(move |text: &str| close(text).into_iter().map(|(start, end)| start..end).collect()));
    }
    let regex = crate::find::find_regex(term, options).ok()?;
    let pasted = pasted_regex(term, options);
    Some(std::rc::Rc::new(move |text: &str| {
        let all = |regex: &regex::Regex| regex.find_iter(text).filter(|found| !found.is_empty()).map(|found| found.range()).collect::<Vec<_>>();
        let found = all(&regex);
        match &pasted {
            Some(pasted) if found.is_empty() => all(pasted),
            _ => found,
        }
    }))
}

/// A deck on the page: its number, the step shown, that step's text and the
/// place of its controls, and every step's Markdown.
struct Deck<'a> {
    number: usize,
    current: usize,
    text: Range<usize>,
    steps: &'a [String],
}

fn decks(page: &Page) -> impl Iterator<Item = Deck<'_>> {
    page.items.iter().enumerate().filter_map(|(index, item)| {
        let ItemKind::StepNav(nav) = &item.kind else { return None };
        // The controls' unseen rule lies between the slide and them.
        let first = page.items.get(index.checked_sub(nav.slide_items + 1)?)?;
        Some(Deck { number: nav.deck, current: nav.current, text: first.source.start..item.source.start, steps: &nav.steps })
    })
}

/// `ranges` with an entry for each match in the steps the decks hide, in
/// reading order, and which entries those are.
pub fn with_hidden(page: &Page, find: &dyn Fn(&str) -> Vec<Range<usize>>, ranges: Vec<Range<usize>>) -> (Vec<Range<usize>>, Vec<(usize, Turn)>) {
    let mut hidden = Vec::new();
    for deck in decks(page) {
        for (step, source) in deck.steps.iter().enumerate().filter(|(step, _)| *step != deck.current) {
            let at = if step < deck.current { deck.text.start } else { deck.text.end };
            let count = find(&smd_document::shown_text(source)).iter().filter(|found| !found.is_empty()).count().min(1_000);
            hidden.extend((0..count).map(|nth| (at, Turn { deck: deck.number, step, nth })));
        }
    }
    if hidden.is_empty() {
        return (ranges, Vec::new());
    }
    hidden.sort_by_key(|(at, turn)| (*at, turn.deck, turn.step, turn.nth));
    let mut out = Vec::with_capacity(ranges.len() + hidden.len());
    let mut turns = Vec::with_capacity(hidden.len());
    let mut shown = ranges.into_iter().peekable();
    for (at, turn) in hidden {
        while shown.peek().is_some_and(|range| range.start < at) {
            out.extend(shown.next());
        }
        turns.push((out.len(), turn));
        out.push(at..at);
    }
    out.extend(shown);
    (out, turns)
}

/// The match to show once `turn`'s step is on the page: its `nth` in that
/// step (the last there is, else the next after it).
pub fn landed(page: &Page, ranges: &[Range<usize>], turn: Turn) -> Option<Option<usize>> {
    let deck = decks(page).find(|deck| deck.number == turn.deck && deck.current == turn.step)?;
    let inside: Vec<usize> = (0..ranges.len()).filter(|&index| !ranges[index].is_empty() && deck.text.contains(&ranges[index].start)).collect();
    Some(inside.get(turn.nth).or(inside.last()).copied().or_else(|| first_from(ranges, deck.text.end)))
}

/// Where each match shows in an SVG's words, as fractions of its size:
/// left, top, width, height.
pub fn word_rects(svg: &str, find: &dyn Fn(&str) -> Vec<Range<usize>>) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if svg.len() <= 1_000_000 && svg.contains("<text") {
        if let Some(tree) = crate::render_cache::parse(svg) {
            let size = (tree.size().width(), tree.size().height());
            group_rects(tree.root(), size, find, &mut out);
        }
    }
    out
}

fn group_rects(group: &resvg::usvg::Group, size: (f32, f32), find: &dyn Fn(&str) -> Vec<Range<usize>>, out: &mut Vec<[f32; 4]>) {
    for node in group.children() {
        match node {
            resvg::usvg::Node::Group(group) => group_rects(group, size, find, out),
            resvg::usvg::Node::Text(text) => text_rects(text, size, find, out),
            _ => {}
        }
    }
}

fn text_rects(text: &resvg::usvg::Text, size: (f32, f32), find: &dyn Fn(&str) -> Vec<Range<usize>>, out: &mut Vec<[f32; 4]>) {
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

/// Word places found in pictures, by SVG, for the search's life.
pub type Places = std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<[[f32; 4]]>>>;

/// The matching words of item `index`'s picture, found once a search.
fn rects_of(find: &Finder, places: &Places, page: &Page, index: usize) -> std::rc::Rc<[[f32; 4]]> {
    let svg = page.items.get(index).and_then(|item| match &item.kind {
        ItemKind::Figure { view: Some(view), .. } => view.svg.as_ref(),
        _ => None,
    });
    let Some(svg) = svg else { return Vec::new().into() };
    places.borrow_mut().entry(svg.id).or_insert_with(|| word_rects(&svg.text, &**find).into()).clone()
}

/// Wash the matching words of figure `index`; whether it showed any.
fn paint_words(color: Hsla, find: &Finder, places: &Places, page: &Page, layout: &PageLayout, index: usize, origin: Point<Pixels>, window: &mut Window) -> bool {
    let (Some(item), Some(placed)) = (page.items.get(index), layout.items.get(index)) else { return false };
    let (ItemKind::Figure { .. }, Placed::Figure { width, height }) = (&item.kind, &placed.placed) else { return false };
    let rects = rects_of(find, places, page, index);
    if rects.is_empty() {
        return false;
    }
    // The words stay readable under the wash.
    let color = Hsla { a: color.a.min(0.4), ..color };
    let left = layout.figure_x(index, *width);
    let column = Bounds::new(point(origin.x + px(placed.x), origin.y + px(placed.y)), size(px(placed.width), px(*height)));
    let mask = (placed.overflow() > 0.0).then_some(gpui::ContentMask { bounds: column });
    window.with_content_mask(mask, |window| {
        for [x, y, w, h] in rects.iter() {
            let at = point(origin.x + px(left + x * width), origin.y + px(placed.y + y * height));
            window.paint_quad(gpui::fill(Bounds::new(at, size(px(w * width), px(h * height))), color).corner_radii(px(3.0)));
        }
    });
    true
}

/// Live's pictures (a diagram standing for its Markdown): the words found
/// in one whose source holds a match.
pub fn paint_live(ranges: &[Range<usize>], current: Option<usize>, loose: bool, find: &Finder, places: &Places, page: &Page, layout: &PageLayout, origin: Point<Pixels>, bounds: Bounds<Pixels>, palette: &Palette, window: &mut Window) {
    let top = f32::from(bounds.top() - origin.y);
    for index in layout.visible_items(top, top + f32::from(bounds.size.height)) {
        let Some(item) = page.items.get(index) else { break };
        if !matches!(item.kind, ItemKind::Figure { .. }) {
            continue;
        }
        let first = ranges.partition_point(|range| range.end <= item.source.start);
        let inside = ranges[first..].iter().take_while(|range| range.start < item.source.end).count();
        if inside == 0 {
            continue;
        }
        let shown = current.is_some_and(|current| (first..first + inside).contains(&current));
        paint_words(wash(palette, shown, loose), find, places, page, layout, index, origin, window);
    }
}

impl ReadFind {
    pub fn current_range(&self) -> Option<Range<usize>> {
        self.current.and_then(|index| self.ranges.get(index).cloned())
    }
}

/// Words found in pictures' SVGs, by SVG id, for the search's life.
pub type Words = std::collections::HashMap<u64, std::sync::Arc<str>>;

/// Every match of `regex` in Read's shown text, empty ones left out; a
/// match in a formula's TeX finds the whole formula, once. A picture is
/// found, once, by its title, its file and the words its SVG shows (GTK's
/// `searchable_pictures`), not by the "Diagram" label standing for it.
pub fn matches(page: &Page, regex: &regex::Regex, words: &mut Words) -> Vec<Range<usize>> {
    let exact = |text: &str| regex.find_iter(text).filter(|found| !found.is_empty()).map(|found| found.range()).collect::<Vec<_>>();
    matches_with(page, &exact, words)
}

/// Read's matches, exact ones, else (not for a regular expression) close
/// ones as GTK's `select_match` falls back to `loose_ranges`: whether they
/// are close. Nothing to find gives no matches.
pub fn search(page: &Page, term: &str, options: crate::find::Options, words: &mut Words) -> (Vec<Range<usize>>, bool) {
    if term.is_empty() {
        return (Vec::new(), false);
    }
    let Ok(regex) = crate::find::find_regex(term, options) else { return (Vec::new(), false) };
    let exact = matches(page, &regex, words);
    if !exact.is_empty() || options.regex {
        return (exact, false);
    }
    if let Some(pasted) = pasted_regex(term, options) {
        let found = matches(page, &pasted, words);
        if !found.is_empty() {
            return (found, false);
        }
    }
    let close = crate::find::loose_ranges(term);
    let found = matches_with(page, &|text: &str| close(text).into_iter().map(|(start, end)| start..end).collect::<Vec<_>>(), words);
    let loose = !found.is_empty();
    (found, loose)
}

/// `term` as copied text pasted back: the field has one line, Copy writes
/// formulas with their `$` delimiters, and the text searched may break the
/// lines elsewhere or (Source and Live) carry Markdown marks. So any run of
/// white space matches any other, formula delimiters are optional and marks
/// may sit between characters. Every word and symbol must still be there.
pub fn pasted_regex(term: &str, options: crate::find::Options) -> Option<regex::Regex> {
    // A longer paste would only hit the regex size limit.
    if options.regex || term.len() > 4_000 {
        return None;
    }
    // Before the first character, between two, and after the last: only the
    // middle one may take white space on both sides.
    const OPENING: &str = r"(?:(?:\$|\\[\[\]()])\s*)*";
    const CLOSING: &str = r"(?:\s*(?:\$|\\[\[\]()]))*";
    const TRAILING: &str = r"\s*";
    const GAP: &str = r"(?:[\s*_~`>#|]|[-+•◦▪] |[0-9]{1,9}[.)] )+";
    const MARKS: &str = r"[*_~`]*";
    #[derive(PartialEq)]
    enum Last {
        Start,
        Char,
        Gap,
        Delimiter,
    }
    let mut pattern = String::new();
    let mut last = Last::Start;
    let mut chars = term.trim().chars().peekable();
    while let Some(c) = chars.next() {
        let bracket = c == '\\' && chars.peek().is_some_and(|next| "[]()".contains(*next));
        if c == '$' || bracket {
            if bracket {
                chars.next();
            }
            if last != Last::Delimiter {
                // It swallows the white space around it.
                if last == Last::Gap {
                    pattern.truncate(pattern.len() - GAP.len());
                }
                if last == Last::Start {
                    pattern.push_str(OPENING);
                } else {
                    pattern.push_str(CLOSING);
                    pattern.push_str(TRAILING);
                }
                last = Last::Delimiter;
            }
        } else if c.is_whitespace() || "•◦▪".contains(c) {
            if matches!(last, Last::Char) {
                pattern.push_str(GAP);
                last = Last::Gap;
            }
        } else {
            if last == Last::Char {
                pattern.push_str(MARKS);
            }
            pattern.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
            last = Last::Char;
        }
    }
    if last == Last::Delimiter && pattern.ends_with(TRAILING) && pattern != OPENING {
        pattern.truncate(pattern.len() - TRAILING.len());
    }
    if options.word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    regex::RegexBuilder::new(&pattern).case_insensitive(!options.case).size_limit(8 << 20).build().ok()
}

/// The colour of close matches, cooler than exact ones (GTK's
/// `find-active-loose`, #a9c9ef).
pub fn loose_color() -> Hsla {
    gpui::rgb(0xa9c9ef).into()
}

/// The wash for a match: the shown one stronger, close ones cooler.
pub fn wash(palette: &Palette, current: bool, loose: bool) -> Hsla {
    match (loose, current) {
        (false, true) => Palette::alpha(palette.primary, 0.42),
        (false, false) => palette.find,
        (true, true) => Palette::alpha(loose_color(), 0.75),
        (true, false) => Palette::alpha(loose_color(), 0.32),
    }
}

/// `matches` with any way of finding: `find` gives the byte ranges it
/// finds in a text, in order, none empty.
pub fn matches_with(page: &Page, find: &dyn Fn(&str) -> Vec<Range<usize>>, words: &mut Words) -> Vec<Range<usize>> {
    let labels = labels(page);
    let mut found: Vec<Range<usize>> = find(&page.text)
        .into_iter()
        .filter(|found| !found.is_empty())
        .filter(|range| !labels.iter().any(|label| label.start <= range.start && range.end <= label.end))
        .take(10_000)
        .collect();
    let before = found.len();
    for item in &page.items {
        let ItemKind::Figure { view: Some(view), .. } = &item.kind else { continue };
        let svg = view.svg.as_ref().map(|svg| words.entry(svg.id).or_insert_with(|| svg_words(&svg.text).into()).clone());
        // A diagram's title is only "Diagram": a note picture's is its own.
        let title = view.target.is_some().then(|| view.title.as_str());
        let target = view.target.as_ref().map(|(target, _)| target.as_str());
        let hit = [title, target, svg.as_deref()].into_iter().flatten().any(|text| find(text).iter().any(|found| !found.is_empty()));
        if hit && !item.source.is_empty() {
            found.push(item.source.clone());
        }
    }
    if found.len() != before {
        found.sort_by_key(|range| range.start);
    }
    widen(found, &whole_ranges(page))
}

/// The labels Read's text holds for drawn diagrams and figures ("Mermaid
/// diagram", "Figure"): no words a reader sees. A picture of the note
/// keeps its "[title]", which is its title.
fn labels(page: &Page) -> Vec<Range<usize>> {
    page.items
        .iter()
        .filter(|item| match &item.kind {
            ItemKind::Figure { view: Some(view), .. } => view.target.is_none(),
            ItemKind::Figure { view: None, .. } => matches!(page.text.get(item.source.clone()), Some("Mermaid diagram\n" | "Diagram\n" | "Figure\n")),
            _ => false,
        })
        .map(|item| item.source.clone())
        .collect()
}

/// Words a reader can see in an SVG, for Find: `<text>` content and the
/// labels Matplotlib keeps as comments beside glyph paths (GTK's
/// `assets::search_text`).
pub fn svg_words(svg: &str) -> String {
    use std::sync::LazyLock;
    static TEXT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<text\b[^>]*>(.*?)</text>").unwrap());
    static COMMENT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<!--(.*?)-->").unwrap());
    static TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"<[^>]+>").unwrap());
    let mut words = Vec::new();
    for capture in TEXT.captures_iter(svg).chain(COMMENT.captures_iter(svg)) {
        let text = TAG.replace_all(&capture[1], " ");
        let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() && text.len() < 400 {
            words.push(text);
        }
    }
    words.join("\n")
}

/// The shown text that is drawn as one picture: display formulas and
/// pictures (figures), and inline formulas (boxes), in order.
fn whole_ranges(page: &Page) -> Vec<Range<usize>> {
    fn boxes(paragraph: &Paragraph, whole: &mut Vec<Range<usize>>) {
        for piece in &paragraph.pieces {
            // Bullets and task boxes are list markers, not formulas.
            if let Piece::Box { source, content: BoxContent::Image(_) | BoxContent::Empty, .. } = piece {
                whole.push(source.clone());
            }
        }
    }
    let mut whole = Vec::new();
    for item in &page.items {
        match &item.kind {
            ItemKind::Figure { .. } => whole.push(item.source.clone()),
            ItemKind::Text(paragraphs) => paragraphs.iter().for_each(|paragraph| boxes(paragraph, &mut whole)),
            ItemKind::Table(table) => table.rows.iter().flatten().for_each(|cell| boxes(&cell.paragraph, &mut whole)),
            _ => {}
        }
    }
    whole.retain(|range| !range.is_empty());
    whole.sort_by_key(|range| range.start);
    whole
}

/// `found` (in order) with every match touching one of `whole` (in order,
/// not overlapping) grown to all of it, and matches that then overlap
/// made one: GTK finds a formula by its TeX and marks the whole formula,
/// one match however often the words come in it.
pub fn widen(found: Vec<Range<usize>>, whole: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for mut range in found {
        let first = whole.partition_point(|piece| piece.end <= range.start);
        for piece in &whole[first..] {
            if piece.start >= range.end {
                break;
            }
            range = range.start.min(piece.start)..range.end.max(piece.end);
        }
        match out.last_mut() {
            Some(last) if last.end > range.start => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// The first match starting at or after `from`, wrapping to the first
/// (GTK's `Movement::Update`).
pub fn first_from(ranges: &[Range<usize>], from: usize) -> Option<usize> {
    if ranges.is_empty() {
        return None;
    }
    Some(ranges.partition_point(|range| range.start < from) % ranges.len())
}

/// The next (or previous) match after `current`, wrapping at either end.
pub fn step(count: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match current {
        Some(index) if forward => (index + 1) % count,
        Some(index) => (index + count - 1) % count,
        None => 0,
    })
}

/// The shown text the page holds from page y `top` to `bottom`: the span
/// of the sources of the items there.
pub fn shown_span(page: &Page, layout: &PageLayout, top: f32, bottom: f32) -> Option<Range<usize>> {
    let mut span: Option<Range<usize>> = None;
    for index in layout.visible_items(top, bottom) {
        let Some(item) = page.items.get(index) else { break };
        let source = item.source.clone();
        span = Some(match span {
            Some(old) => old.start.min(source.start)..old.end.max(source.end),
            None => source,
        });
    }
    span
}

/// Where `range` shows on the page: its top and bottom.
pub fn match_extent(page: &Page, layout: &PageLayout, range: Range<usize>) -> Option<(f32, f32)> {
    let rects = layout.range_rects(page, range.clone());
    if !rects.is_empty() {
        let top = rects.iter().map(|rect| rect.1).fold(f32::INFINITY, f32::min);
        let bottom = rects.iter().map(|rect| rect.1 + rect.3).fold(f32::NEG_INFINITY, f32::max);
        return Some((top, bottom));
    }
    // Nothing drawn for it (a picture's label): the item holding it.
    let index = page.items.iter().rposition(|item| item.source.start <= range.start)?;
    let placed = layout.items.get(index)?;
    Some((placed.y, placed.y + placed.height))
}

/// The scroll that brings a match from `top` to `bottom` into a view
/// `view` tall now scrolled to `scroll`: none while it is in sight, else
/// the match a little below the top (GTK's `ReaderView::jump`, 14 %).
pub fn reveal_scroll(scroll: f32, view: f32, top: f32, bottom: f32) -> Option<f32> {
    if top >= scroll && bottom <= scroll + view {
        return None;
    }
    Some((top - view * 0.14).max(0.0))
}

/// Find's washes on a page: every match, the shown one stronger.
pub struct Washes<'a> {
    pub ranges: &'a [Range<usize>],
    pub current: Option<usize>,
    pub loose: bool,
    pub finder: Option<&'a Finder>,
    pub places: &'a Places,
    pub page: &'a Page,
    pub layout: &'a PageLayout,
    pub origin: Point<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub palette: &'a Palette,
}

impl Washes<'_> {
    /// The matches (with their index) reaching into `source`.
    fn within<'b>(&'b self, source: &'b Range<usize>) -> impl Iterator<Item = (usize, &'b Range<usize>)> {
        // Matches are in order and do not overlap.
        let first = self.ranges.partition_point(|range| range.end <= source.start);
        self.ranges.iter().enumerate().skip(first).take_while(|(_, range)| range.start < source.end)
    }

    fn quad(&self, window: &mut Window, index: usize, at: Point<Pixels>, (w, h): (f32, f32)) {
        let color = wash(self.palette, Some(index) == self.current, self.loose);
        window.paint_quad(gpui::fill(Bounds::new(at, size(px(w), px(h))), color).corner_radii(px(3.0)));
    }
}

impl crate::page::Marks for Washes<'_> {
    fn pictures(&self, window: &mut Window) {
        if self.ranges.is_empty() {
            return;
        }
        let top = f32::from(self.bounds.top() - self.origin.y);
        for item in self.layout.visible_items(top, top + f32::from(self.bounds.size.height)) {
            let Some(found) = self.page.items.get(item) else { break };
            // Text is washed with its ink; a picture whose words get marked
            // is not washed whole.
            if !matches!(found.kind, ItemKind::Figure { .. }) || self.finder.is_some_and(|finder| !rects_of(finder, self.places, self.page, item).is_empty()) {
                continue;
            }
            for (index, range) in self.within(&found.source) {
                for (x, y, w, h) in self.layout.range_rects_in(self.page, range.clone(), item..item + 1) {
                    self.quad(window, index, point(self.origin.x + px(x), self.origin.y + px(y)), (w, h));
                }
            }
        }
    }

    fn text(&self, window: &mut Window, text: &crate::richtext::Layout, origin: Point<Pixels>, source: &Range<usize>) {
        // Live's table and deck widgets carry no byte offsets: matches are
        // found again in the words they show.
        let mut within = self.within(source).peekable();
        let Some(&(first, _)) = within.peek() else { return };
        if let Some(finder) = self.finder.filter(|_| text.lines.iter().all(|line| line.source.is_empty())) {
            // The shown match stays strong only where it is the item's one.
            let index = if self.current == Some(first) && self.within(source).count() == 1 { first } else { usize::MAX };
            for (x, y, w, h) in crate::richtext::shown_rects(text, &**finder) {
                self.quad(window, index, point(origin.x + px(x), origin.y + px(y)), (w, h));
            }
            return;
        }
        for (index, range) in within {
            for (x, y, w, h) in crate::richtext::range_rects(text, range.clone()) {
                self.quad(window, index, point(origin.x + px(x), origin.y + px(y)), (w, h));
            }
        }
    }
}

/// The table cell holding shown-text `offset`: (x, y, width, height) on
/// the page.
pub fn cell_rect(page: &Page, layout: &PageLayout, offset: usize) -> Option<(f32, f32, f32, f32)> {
    let index = page.items.iter().position(|item| matches!(item.kind, ItemKind::Table(_)) && item.source.contains(&offset))?;
    let placed = layout.items.get(index)?;
    let Placed::Table { columns, rows } = &placed.placed else { return None };
    rows.iter().find_map(|(top, height, cells)| {
        let column = cells.iter().position(|cell| cell.source.contains(&offset))?;
        let (left, width) = *columns.get(column)?;
        Some((placed.x - layout.shift_at(index) + left, placed.y + top, width, *height))
    })
}

/// The match (by index) covering all of `source`, a figure's text.
pub fn covering(ranges: &[Range<usize>], source: &Range<usize>) -> Option<usize> {
    let after = ranges.partition_point(|range| range.start <= source.start);
    let index = after.checked_sub(1)?;
    (ranges[index].end >= source.end && !source.is_empty()).then_some(index)
}

/// Over Read's page: the cell holding the shown match marked, as GTK's
/// `.cell-match` (an accent ring, a light accent wash); found pictures
/// outlined, the shown one in a 3 px accent ring as GTK's `set_found`.
pub fn paint_over(find: &ReadFind, finder: Option<&Finder>, places: &Places, page: &Page, layout: &PageLayout, origin: Point<Pixels>, bounds: Bounds<Pixels>, palette: &Palette, window: &mut Window) {
    if find.ranges.is_empty() {
        return;
    }
    if let Some((x, y, w, h)) = find.current_range().and_then(|range| cell_rect(page, layout, range.start)) {
        let cell = Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h)));
        window.paint_quad(gpui::fill(cell, Palette::alpha(palette.primary, 0.1)).border_widths(px(2.0)).border_color(palette.primary));
    }
    let top = f32::from(bounds.top() - origin.y);
    let bottom = f32::from(bounds.bottom() - origin.y);
    for index in layout.visible_items(top, bottom) {
        let (Some(item), Some(placed)) = (page.items.get(index), layout.items.get(index)) else { break };
        let (ItemKind::Figure { frame, .. }, Placed::Figure { width, height }) = (&item.kind, &placed.placed) else { continue };
        let Some(found) = covering(&find.ranges, &item.source) else { continue };
        // Its words marked where they can be; else (paths for letters, a
        // title or file name) the whole picture ringed.
        let color = wash(palette, Some(found) == find.current, find.loose);
        if finder.is_some_and(|finder| paint_words(color, finder, places, page, layout, index, origin, window)) {
            continue;
        }
        // Divergence: GTK rings only the shown picture; the others found
        // get a quieter ring, as the text's other matches get a wash.
        let (ring, color) = if Some(found) == find.current { (3.0, palette.primary) } else { (2.0, Palette::alpha(palette.primary, 0.45)) };
        let gap = 2.0;
        let x = placed.x + (placed.width - width) / 2.0 - gap - ring;
        let y = placed.y - gap - ring;
        let radius = (if frame.is_some() { crate::page::FRAME_RADIUS } else { 4.0 }) + gap + ring;
        let outline = Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(width + 2.0 * (gap + ring)), px(height + 2.0 * (gap + ring))));
        window.paint_quad(gpui::fill(outline, gpui::transparent_black()).corner_radii(px(radius)).border_widths(px(ring)).border_color(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str) -> Page {
        Page { text: text.to_owned(), ..Default::default() }
    }

    #[test]
    fn read_is_searched_in_its_shown_text() {
        // Read shows "Bold move", not the Markdown's "**Bold** move".
        let shown = page("Bold move\nanother bold one\n");
        let regex = crate::find::find_regex("bold", crate::find::Options::default()).unwrap();
        assert_eq!(matches(&shown, &regex, &mut Words::default()), [0..4, 18..22]);
        let exact = crate::find::find_regex("bold", crate::find::Options { case: true, ..Default::default() }).unwrap();
        assert_eq!(matches(&shown, &exact, &mut Words::default()), [18..22]);
        let empty = crate::find::find_regex("x*", crate::find::Options { regex: true, ..Default::default() }).unwrap();
        assert!(matches(&shown, &empty, &mut Words::default()).is_empty());
    }

    #[test]
    fn a_pasted_copy_is_an_exact_match() {
        let options = crate::find::Options::default();
        // What Copy gives, on the field's one line.
        let copied = r"directly to sinusoids: $$e^{j\omega_0 t} = \cos(\omega_0 t)$$";
        let shown = page("directly to sinusoids:\ne^{j\\omega_0 t} = \\cos(\\omega_0 t)\n");
        let (ranges, loose) = search(&shown, copied, options, &mut Words::default());
        assert!(!loose);
        assert_eq!(ranges, [0..shown.text.len() - 1]);
        // The Markdown, with its marks and line breaks (Source and Live).
        let source = "**Link:** directly to sinusoids:\n\n$$\ne^{j\\omega_0 t} = \\cos(\\omega_0 t)\n$$\n";
        let pasted = pasted_regex(&format!("Link: {copied}"), options).unwrap();
        let found = pasted.find(source).unwrap();
        assert_eq!(&source[found.range()], &source["**".len()..source.len() - 1]);
        // Different words are still not there.
        assert!(!pasted_regex("directly to cosines:", options).unwrap().is_match(source));
    }

    #[test]
    fn read_falls_back_to_close_matches() {
        let options = crate::find::Options::default();
        let shown = page("A time-series model\nthe silhouette score\n");
        let (ranges, loose) = search(&shown, "timeseries", options, &mut Words::default());
        assert!(loose);
        assert_eq!(ranges.iter().map(|r| &shown.text[r.clone()]).collect::<Vec<_>>(), ["time-series"]);
        let (ranges, loose) = search(&shown, "silhoutte", options, &mut Words::default());
        assert!(loose);
        assert_eq!(ranges.iter().map(|r| &shown.text[r.clone()]).collect::<Vec<_>>(), ["silhouette"]);
        // An exact match wins, and is not close.
        let (ranges, loose) = search(&shown, "model", options, &mut Words::default());
        assert_eq!((ranges, loose), (vec![14..19], false));
        // Never for a pattern, nor with nothing to find.
        let pattern = crate::find::Options { regex: true, ..options };
        assert_eq!(search(&shown, "timeseries", pattern, &mut Words::default()), (Vec::new(), false));
        assert_eq!(search(&shown, "", options, &mut Words::default()), (Vec::new(), false));
        assert_eq!(search(&shown, "zzzzqqq", options, &mut Words::default()), (Vec::new(), false));
    }

    #[test]
    fn pictures_are_found_by_the_words_they_show() {
        let svg = r#"<svg><text x="1">Revenue &amp; cost</text><g><text><tspan>Q1</tspan> <tspan>2026</tspan></text></g><!-- Matplotlib label --><path d="M0"/></svg>"#;
        assert_eq!(svg_words(svg), "Revenue & cost\nQ1 2026\nMatplotlib label");
        assert_eq!(svg_words("<svg><rect/></svg>"), "");
    }

    #[test]
    fn a_figure_is_ringed_only_when_a_match_covers_it() {
        let ranges = [0..4, 10..20, 30..32];
        assert_eq!(covering(&ranges, &(10..20)), Some(1));
        assert_eq!(covering(&ranges, &(12..18)), Some(1));
        assert_eq!(covering(&ranges, &(30..40)), None);
        assert_eq!(covering(&ranges, &(5..8)), None);
        assert_eq!(covering(&ranges, &(4..4)), None);
        assert_eq!(covering(&[], &(1..2)), None);
    }

    #[test]
    fn a_formula_is_found_whole_and_once() {
        // "Area x^2 + y^2 here" with "x^2 + y^2" (5..14) drawn as a formula.
        let whole = [5..14, 30..40];
        assert_eq!(widen(vec![0..4, 5..6, 11..12, 20..22], &whole), [0..4, 5..14, 20..22]);
        // A match running into a formula takes all of it.
        assert_eq!(widen(vec![3..7], &whole), [3..14]);
        assert_eq!(widen(vec![28..31, 35..36], &whole), [28..40]);
        assert_eq!(widen(vec![14..16, 29..30], &whole), [14..16, 29..30]);
        assert!(widen(Vec::new(), &whole).is_empty());
    }

    #[test]
    fn read_matches_start_in_sight_and_wrap() {
        let ranges = [2..4, 10..12, 20..22];
        assert_eq!(first_from(&ranges, 0), Some(0));
        assert_eq!(first_from(&ranges, 10), Some(1));
        assert_eq!(first_from(&ranges, 11), Some(2));
        assert_eq!(first_from(&ranges, 30), Some(0));
        assert_eq!(first_from(&[], 3), None);
        assert_eq!(step(3, Some(2), true), Some(0));
        assert_eq!(step(3, Some(0), false), Some(2));
        assert_eq!(step(3, None, false), Some(0));
        assert_eq!(step(0, Some(1), true), None);
    }

    #[test]
    fn the_shown_match_marks_its_table_cell() {
        use crate::page::{Item, PlacedItem, Table};
        use crate::richtext::Layout;
        // "a\tbb\nccc\tdd\n" laid out as a two by two table.
        let mut shown = page("a\tbb\nccc\tdd\n");
        let table = Table { rows: Vec::new(), border: gpui::black(), header_fill: gpui::black(), body_fill: gpui::black(), scale: 1.0, markdown: "".into(), html: "".into() };
        shown.items.push(Item::new(ItemKind::Table(table), 0..shown.text.len()));
        let cell = |source: Range<usize>| Layout { lines: Vec::new(), width: 0.0, height: 0.0, source, rtl: false };
        let rows = vec![(0.0, 30.0, vec![cell(0..1), cell(2..4)]), (30.0, 40.0, vec![cell(5..8), cell(9..11)])];
        let placed = PlacedItem { x: 10.0, y: 100.0, width: 300.0, height: 70.0, placed: Placed::Table { columns: vec![(0.0, 50.0), (50.0, 80.0)], rows } };
        let layout = PageLayout { items: vec![placed], ..Default::default() };
        assert_eq!(cell_rect(&shown, &layout, 2), Some((60.0, 100.0, 80.0, 30.0)));
        assert_eq!(cell_rect(&shown, &layout, 6), Some((10.0, 130.0, 50.0, 40.0)));
        // A tab between cells is in none of them.
        assert_eq!(cell_rect(&shown, &layout, 1), None);
    }

    #[test]
    fn a_match_in_sight_does_not_scroll() {
        assert_eq!(reveal_scroll(100.0, 500.0, 150.0, 170.0), None);
        // Below or above the view: a little under the top.
        assert_eq!(reveal_scroll(100.0, 500.0, 900.0, 920.0), Some(830.0));
        assert_eq!(reveal_scroll(400.0, 500.0, 100.0, 120.0), Some(30.0));
        assert_eq!(reveal_scroll(400.0, 500.0, 20.0, 40.0), Some(0.0));
    }
}
