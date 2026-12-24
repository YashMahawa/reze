//! A step deck keeps one box: every step is measured once, one arrangement
//! (`DeckPlan`) is chosen for all of them, and each step is then laid out in
//! it. Nothing about the box follows the step shown, and zoom only magnifies
//! it, until it fills the pane.
use super::*;
use std::collections::HashMap;

/// A deck's text and controls stand this far inside its card.
pub(crate) const SIDE: f32 = 26.0;
/// Between a picture and the words beside it.
const GAP: f32 = 28.0;
/// Above the controls, in ems.
const NAV_GAP: f32 = 0.45;
/// A slide's distance from the screen's top and bottom.
const SLIDE_MARGIN: f32 = 20.0;
/// The pane left free around a card that fills it.
const MARGIN: f32 = 12.0;
/// The sizes tried for the type until every step fits, largest first.
const TYPE: [f32; 7] = [1.0, 0.92, 0.84, 0.76, 0.68, 0.6, 0.52];
/// On a slide, which first grows towards the screen.
const SLIDE_TYPE: [f32; 5] = [1.5, 1.38, 1.26, 1.16, 1.08];
/// Its zoom sizes the type, which must still fit when that is large.
const SLIDE_LEAST: [f32; 3] = [0.44, 0.36, 0.3];

/// How a deck is arranged, in lengths at 100 %.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckPlan {
    /// Pictures beside the words, else above them.
    pub side: bool,
    /// The type's share of the reading size.
    pub scale: f32,
    /// Every step's drawing is sized by this, so a tree's nodes keep their
    /// size from step to step; one less than `alike` tall keeps its own.
    pub figure: f32,
    pub alike: f32,
    /// The tallest a picture may be.
    pub picture: f32,
    /// A step's single picture stands in a frame this tall.
    pub frame: f32,
    /// The pictures' panel: as wide as the deck's widest needs, no more.
    pub media: f32,
    /// From under the deck's heading to above its controls.
    pub stage: f32,
    /// Room above a slide's card.
    pub top: f32,
    /// On a slide, the room over and under the deepest step.
    pub drop: f32,
    /// The zoom at which the card fills the pane.
    pub fit: f32,
}

impl DeckPlan {
    /// The card's own share of the page's magnification.
    fn hold(&self, zoom: f32) -> f32 {
        (self.fit / zoom.max(0.01)).min(1.0)
    }
}

/// Where a deck's steps change, on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stage {
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
}

/// A deck laid out from its card's top at 0.
#[derive(Default)]
pub(super) struct Arranged {
    pub items: Vec<PlacedItem>,
    pub cards: Vec<(usize, f32, f32, f32, f32)>,
    pub height: f32,
    pub stage: Stage,
}

/// The same without its shaped words, to put them back where they were.
#[derive(Clone, Default)]
pub(crate) struct Geometry {
    width: f32,
    items: Vec<(f32, f32, f32, f32)>,
    cards: Vec<(usize, f32, f32, f32, f32)>,
    height: f32,
    stage: Stage,
}

/// The items of one deck: its heading, and what changes with the step.
#[derive(Clone, Copy)]
struct Parts {
    first: usize,
    slide: usize,
    body: usize,
    rule: usize,
    nav: usize,
}

struct Column {
    items: Vec<(usize, PlacedItem)>,
    cards: Vec<(usize, f32, f32, f32, f32)>,
    height: f32,
}

impl Column {
    fn shift(&mut self, dx: f32, dy: f32) {
        for (_, item) in &mut self.items { item.x += dx; item.y += dy; }
        for card in &mut self.cards { card.1 += dx; card.2 += dy; }
    }

    /// Give the picture in `block` a frame `tall`, itself in the middle.
    /// A photo's box (`hug`) keeps to the photo and moves with it.
    fn stretch(&mut self, block: &Block, tall: f32, hug: bool) {
        let extra = tall - self.outer(block);
        if extra.abs() < 0.01 { return; }
        let last = *block.items.last().unwrap_or(&0);
        for (index, item) in &mut self.items {
            if block.items.contains(index) { item.y += extra / 2.0; }
            else if *index > last { item.y += extra; }
        }
        let end = self.cards.iter().find(|card| Some(card.0) == block.card).map(|card| card.2);
        for card in &mut self.cards {
            if Some(card.0) == block.card { if hug { card.2 += extra / 2.0; } else { card.4 += extra; } }
            else if end.is_some_and(|top| card.2 > top) { card.2 += extra; }
        }
        self.height += extra;
    }

    /// How tall `block` stands, its card included.
    fn outer(&self, block: &Block) -> f32 {
        if let Some(card) = block.card.and_then(|at| self.cards.iter().find(|card| card.0 == at)) {
            return card.4;
        }
        let of = |f: fn(&PlacedItem) -> f32| self.items.iter().filter(|(index, _)| block.items.contains(index)).map(move |(_, item)| f(item));
        (of(|item| item.y + item.height).fold(0.0, f32::max) - of(|item| item.y).fold(f32::MAX, f32::min)).max(0.0)
    }
}

/// One picture, with the card around it when it has one.
struct Block {
    card: Option<usize>,
    items: Vec<usize>,
}

/// What a candidate arrangement comes to.
struct Trial {
    plan: DeckPlan,
    height: f32,
    fits: bool,
}

/// The pane a deck is planned for, at 100 %.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub pane: (f32, f32),
    pub column: f32,
    /// Full screen: the card takes all of it.
    pub presenting: bool,
}

impl Page {
    /// The factor for the fixed metrics of what sits in `card`: a deck's
    /// own size on top of the page's zoom.
    pub(crate) fn k_of(&self, card: Option<usize>) -> f32 {
        self.k() * self.deck_card(card).map_or(1.0, |card| match self.cards[card].kind {
            CardKind::StepDeck { scale, .. } => scale,
            _ => 1.0,
        })
    }

    /// The deck's card that `card` is, or sits in.
    pub(crate) fn deck_card(&self, card: Option<usize>) -> Option<usize> {
        let mut cursor = card;
        for _ in 0..=self.cards.len() {
            let at = cursor?;
            let card = self.cards.get(at)?;
            if matches!(card.kind, CardKind::StepDeck { .. }) { return Some(at); }
            cursor = card.parent;
        }
        None
    }

    /// The deck starting at item `first`.
    fn parts(&self, first: usize) -> Option<Parts> {
        let ItemKind::StepHead(head) = &self.items.get(first)?.kind else { return None };
        let (nav, spec) = self.items[first..].iter().enumerate().find_map(|(i, item)| match &item.kind {
            ItemKind::StepNav(nav) if nav.deck == head.deck => Some((first + i, nav)),
            _ => None,
        })?;
        let rule = nav.checked_sub(1)?;
        let slide = rule.checked_sub(spec.slide_items).filter(|&slide| slide > first)?;
        Some(Parts { first, slide, body: rule.checked_sub(spec.body_items)?, rule, nav })
    }

    /// The planned deck starting at item `first`, and its last item.
    pub(super) fn planned(&self, first: usize) -> Option<(DeckPlan, usize)> {
        let ItemKind::StepHead(head) = &self.items[first].kind else { return None };
        let plan = *self.decks.get(&head.deck)?;
        Some((plan, self.parts(first)?.nav))
    }

    /// Size each planned deck for this zoom.
    pub fn refit(&mut self) {
        self.arranged.borrow_mut().clear();
        if self.decks.is_empty() { return; }
        for first in 0..self.items.len() {
            if let Some((plan, _)) = self.planned(first) {
                self.resize_deck(first, plan.scale * plan.hold(self.k()));
            }
        }
    }

    /// Bring the deck at `first` to `to` of its built size.
    fn resize_deck(&mut self, first: usize, to: f32) {
        let Some(parts) = self.parts(first) else { return };
        let Some(own) = self.items[first].card else { return };
        let CardKind::StepDeck { scale, .. } = &mut self.cards[own].kind else { return };
        let ratio = to / scale.max(0.01);
        if (ratio - 1.0).abs() < 1e-5 { return; }
        *scale = to;
        for item in &mut self.items[parts.first..=parts.nav] {
            crate::zoom_preview::scale_item(item, ratio);
        }
        for card in 0..self.cards.len() {
            if card != own && self.deck_card(Some(card)) == Some(own) {
                if let CardKind::Callout { icon_size, .. } = &mut self.cards[card].kind { *icon_size *= ratio; }
            }
        }
    }

    /// The outermost card between `card` and the deck's own.
    fn outermost(&self, card: Option<usize>, own: Option<usize>) -> Option<usize> {
        let mut at = card.filter(|card| Some(*card) != own)?;
        for _ in 0..self.cards.len() {
            match self.cards[at].parent {
                Some(parent) if Some(parent) != own => at = parent,
                _ => break,
            }
        }
        Some(at)
    }

    /// The step's pictures: bare, or alone in their own card.
    fn pictures(&self, parts: Parts) -> Vec<Block> {
        let own = self.items[parts.first].card;
        let mut blocks: Vec<Block> = Vec::new();
        for index in parts.body..parts.rule {
            let card = self.outermost(self.items[index].card, own);
            match blocks.last_mut() {
                Some(last) if card.is_some() && last.card == card => last.items.push(index),
                _ => blocks.push(Block { card, items: vec![index] }),
            }
        }
        blocks.retain(|block| block.items.iter().all(|&at| is_picture(&self.items[at])));
        blocks
    }

    /// Whether `block`'s card is a photo's.
    fn hugged(&self, block: &Block) -> bool {
        block.card.is_some_and(|card| matches!(self.cards[card].kind, CardKind::Diagram { photo: true, .. }))
    }

    /// `items` laid out by themselves, `width` across.
    fn column(&self, own: Option<usize>, items: impl Iterator<Item = usize>, width: f32, plan: &DeckPlan, u: f32, window: &mut Window) -> Column {
        let k = self.k_of(own);
        let mut page = Page { zoom: k, picture_room: plan.picture * u, cards: self.cards.clone(), ..Page::default() };
        for card in &mut page.cards {
            if card.parent == own { card.parent = None; }
        }
        let mut indices = Vec::new();
        for index in items {
            let mut item = self.items[index].clone();
            item.left -= SIDE * k;
            item.right -= SIDE * k;
            if item.card == own { item.card = None; }
            if indices.is_empty() { item.above = 0.0; }
            if is_picture(&item) { item.above *= 0.5; item.below *= 0.7; }
            if is_picture(&item) {
                // Its panel is no wider than the drawings need.
                if item.card.is_some() && plan.media > 0.0 {
                    let spare = ((width - plan.media * u) / 2.0).max(0.0);
                    item.left += spare;
                    item.right += spare;
                }
                if let ItemKind::Figure { natural, .. } = &mut item.kind {
                    if natural.1 >= plan.alike * u {
                        *natural = (natural.0 * plan.figure, natural.1 * plan.figure);
                    }
                }
            }
            indices.push(index);
            page.items.push(item);
        }
        let placed = page.layout_with_room(width, 0.0, window, &[], Vec::new());
        let bottom = placed.items.iter().map(|item| item.y + item.height)
            .chain(placed.cards.iter().map(|card| card.2 + card.4))
            .fold(0.0, f32::max);
        // A picture's own card opens above its first item: start at its top.
        let top = placed.items.iter().map(|item| item.y).chain(placed.cards.iter().map(|card| card.2)).fold(f32::MAX, f32::min).min(bottom);
        let mut column = Column { items: indices.into_iter().zip(placed.items).collect(), cards: placed.cards, height: bottom - top };
        column.shift(0.0, -top);
        column
    }

    /// The space above the step and below it, in the card, over the heading's
    /// own height.
    fn chrome(&self, own: Option<usize>, em: f32) -> (f32, f32) {
        let k = self.k_of(own);
        (CARD_PAD * k + 0.5 * em, NAV_GAP * em + STEP_HEIGHT * k + CARD_PAD * k)
    }

    /// Lay the deck at `first` out by `plan` in a column `width` wide.
    pub(super) fn arrange(&self, first: usize, plan: &DeckPlan, width: f32, window: &mut Window) -> Option<Arranged> {
        let parts = self.parts(first)?;
        let own = self.items[first].card;
        let (k, hold) = (self.k_of(own), plan.hold(self.k()));
        let u = self.k() * hold;
        let ItemKind::StepNav(nav) = &self.items[parts.nav].kind else { return None };
        let em = nav.em;
        let across = width * hold;
        let left = (width - across) / 2.0;
        let (x, inner) = (left + SIDE * k, across - 2.0 * SIDE * k);
        let (above, below) = self.chrome(own, em);

        let mut head = self.column(own, parts.first..parts.slide, inner, plan, u, window);
        head.shift(x, CARD_PAD * k);
        let top = above + head.height;
        let pictures = self.pictures(parts);
        let mut columns = vec![head];
        let mut deepest = plan.stage * u;
        if plan.side && !pictures.is_empty() {
            let media = plan.media * u;
            let gap = GAP * k;
            let (media_x, words_x) = if crate::i18n::rtl() { (x + inner - media, x) } else { (x, x + media + gap) };
            let shown = |index: &usize| pictures.iter().any(|block| block.items.contains(index));
            let mut beside = self.column(own, (parts.slide..parts.rule).filter(shown), media, plan, u, window);
            let mut words = self.column(own, (parts.slide..parts.rule).filter(|index| !shown(index)), inner - media - gap, plan, u, window);
            deepest = deepest.max(beside.height).max(words.height);
            if let [block] = &pictures[..] { beside.stretch(block, (plan.frame * u).max(beside.outer(block)), self.hugged(block)); }
            deepest = deepest.max(beside.height);
            // Android's slide: both in the middle of its height.
            let middle = |height: f32| if plan.top > 0.0 { (deepest - height) / 2.0 } else { 0.0 };
            beside.shift(media_x, top + middle(beside.height));
            words.shift(words_x, top + middle(words.height));
            columns.extend([beside, words]);
        } else {
            let mut step = self.column(own, parts.slide..parts.rule, inner, plan, u, window);
            if let [block] = &pictures[..] {
                let frame = (plan.frame * u).max(step.outer(block));
                step.stretch(block, frame, self.hugged(block));
            }
            deepest = deepest.max(step.height + 2.0 * plan.drop * u);
            step.shift(x, top + plan.drop * u);
            columns.push(step);
        }
        let bottom = top + deepest;
        let height = bottom + below;
        let mut placed: Vec<(usize, PlacedItem)> = Vec::new();
        let mut cards = vec![(own?, left, 0.0, across, height)];
        for column in columns {
            placed.extend(column.items);
            cards.extend(column.cards);
        }
        placed.push((parts.rule, PlacedItem { x, y: bottom, width: inner, height: 0.0, placed: Placed::Rule }));
        let (nav, tall) = place(&self.items[parts.nav], inner, k, 0.0, window);
        placed.push((parts.nav, PlacedItem { x, y: bottom + NAV_GAP * em, width: inner, height: tall, placed: nav }));
        placed.sort_by_key(|(index, _)| *index);
        Some(Arranged {
            items: placed.into_iter().map(|(_, item)| item).collect(),
            cards,
            height,
            stage: Stage { x: left, width: across, top, bottom },
        })
    }

    /// `arrange`, or the same as last time from `old`, when this page was
    /// laid out so before.
    pub(super) fn arrange_again(&self, first: usize, plan: &DeckPlan, width: f32, old: Option<Vec<PlacedItem>>, window: &mut Window) -> Option<Arranged> {
        if let (Some(old), Some(kept)) = (old, self.arranged.borrow().get(&first)) {
            if kept.width == width && kept.items.len() == old.len() {
                let items = old.into_iter().zip(&kept.items)
                    .map(|(item, &(x, y, width, height))| PlacedItem { x, y, width, height, placed: item.placed })
                    .collect();
                return Some(Arranged { items, cards: kept.cards.clone(), height: kept.height, stage: kept.stage });
            }
        }
        let made = self.arrange(first, plan, width, window)?;
        self.arranged.borrow_mut().insert(first, Geometry {
            width,
            items: made.items.iter().map(|item| (item.x, item.y, item.width, item.height)).collect(),
            cards: made.cards.clone(),
            height: made.height,
            stage: made.stage,
        });
        Some(made)
    }
}

/// A picture or drawing (not a formula, which keeps its place in the text).
fn is_picture(item: &Item) -> bool {
    !item.scrolls && matches!(item.kind, ItemKind::Figure { view: Some(_), .. })
}

/// Choose the one arrangement for the deck whose steps are `steps` (each a
/// page of the deck alone, all at one zoom).
pub fn plan_deck(steps: &[&Page], room: Room, window: &mut Window) -> DeckPlan {
    let mut last = None;
    // The pictures above the words, at the largest type that fits: taken
    // unless they can stand beside them at nearly the same size.
    let mut above_at: Option<DeckPlan> = None;
    let scales = SLIDE_TYPE.iter().filter(|_| room.presenting).chain(&TYPE).chain(SLIDE_LEAST.iter().filter(|_| room.presenting));
    for &scale in scales {
        if above_at.is_some_and(|plan| scale < plan.scale * if room.presenting { 0.75 } else { 0.9 }) { break; }
        let mut pages: Vec<Page> = steps.iter().map(|page| (*page).clone()).collect();
        for page in &mut pages { page.resize_deck(0, scale); }
        let beside = try_plan(&pages, scale, room, true, window);
        if above_at.is_some() {
            if let Some(beside) = beside.filter(|beside| beside.fits) { return beside.plan; }
            continue;
        }
        let Some(above) = try_plan(&pages, scale, room, false, window) else { break };
        match beside {
            Some(beside) if beside.fits => {
                // A slide keeps Android's arrangement, at some cost in size.
                let close = beside.plan.figure >= above.plan.figure * if room.presenting { 0.6 } else { 0.8 } && (room.presenting || beside.height <= above.height);
                return if close || !above.fits { beside.plan } else { above.plan };
            }
            beside => {
                if above.fits { above_at = Some(above.plan); }
                last = Some(beside.filter(|beside| beside.height < above.height).unwrap_or(above).plan);
            }
        }
    }
    above_at.or(last).unwrap_or(DeckPlan { side: false, scale: 1.0, figure: 1.0, alike: 0.0, picture: 0.0, frame: 0.0, media: 0.0, stage: 0.0, top: 0.0, drop: 0.0, fit: f32::MAX })
}

fn try_plan(pages: &[Page], scale: f32, room: Room, side: bool, window: &mut Window) -> Option<Trial> {
    let first = pages.first()?;
    let zoom = first.k();
    let own = first.items.first()?.card;
    let k = first.k_of(own);
    let ItemKind::StepNav(nav) = &first.items[first.parts(0)?.nav].kind else { return None };
    let em = nav.em;
    let inner = room.column * zoom - 2.0 * SIDE * k;
    // The most a card may take of the pane, in this page's pixels.
    let most = (room.pane.1 - 2.0 * if room.presenting { SLIDE_MARGIN } else { MARGIN }) * zoom;
    let bare = DeckPlan { side, scale, figure: 1.0, alike: 0.0, picture: 0.0, frame: 0.0, media: 0.0, stage: 0.0, top: 0.0, drop: 0.0, fit: f32::MAX };
    let parts: Vec<Parts> = pages.iter().map(|page| page.parts(0)).collect::<Option<_>>()?;
    let pictures: Vec<Vec<Block>> = pages.iter().zip(&parts).map(|(page, parts)| page.pictures(*parts)).collect();
    let (above, below) = first.chrome(own, em);
    let head = first.column(own, 0..parts[0].slide, inner, &bare, zoom, window).height;
    let chrome = above + head + below;
    let stage = most - chrome;

    let mut widest = 0.0f32;
    let mut tallest = 0.0f32;
    let mut naturals = Vec::new();
    for (page, blocks) in pages.iter().zip(&pictures) {
        for &index in blocks.iter().flat_map(|block| &block.items) {
            if let ItemKind::Figure { natural, .. } = &page.items[index].kind {
                naturals.push(*natural);
                tallest = tallest.max(natural.1);
            }
        }
    }
    // One much smaller than the rest keeps its own size.
    let alike = tallest * 0.45;
    for (w, h) in &naturals { if *h >= alike { widest = widest.max(*w); } }
    let enlarge = (1.0 / scale).max(1.0);
    let most_picture = if room.presenting { f32::MAX } else { step_picture_height(em / scale) * if side { 1.15 } else { 1.0 } };
    let least_picture = (8.0 * em).min(tallest);
    // A picture's own card and what it adds, both ways.
    let framed = pages.iter().zip(&pictures).any(|(_, blocks)| blocks.iter().any(|block| block.card.is_some()));
    let pads = if framed { 2.0 * CODE_PAD * k } else { 0.0 };
    let share = |cap: f32, across: f32| {
        if naturals.is_empty() { return 1.0; }
        enlarge.min(cap / tallest.max(1.0)).min(across / widest.max(1.0)).max(0.01)
    };

    let mut plan = bare;
    plan.alike = alike / zoom;
    let mut words = Vec::new();
    let mut fits;
    let used;
    if side {
        if naturals.is_empty() { return None; }
        // Room for both, a drawing that is not wide, and words that read
        // well in a narrower column.
        let aspect = widest / tallest.max(1.0);
        if aspect > 3.0 || inner < 25.0 * em { return None; }
        for ((page, parts), blocks) in pages.iter().zip(&parts).zip(&pictures) {
            if blocks.is_empty() { continue; }
            let held = |index: usize| blocks.iter().any(|block| block.items.contains(&index));
            if (parts.body..parts.rule).any(|index| !held(index) && matches!(page.items[index].kind, ItemKind::Table(_) | ItemKind::CodeHead(_) | ItemKind::ChartControls(_))) { return None; }
        }
        let cap = most_picture.min(stage - pads);
        plan.figure = share(cap, inner * 0.64 - pads);
        let gap = GAP * k;
        // On a slide a small drawing still has half the width, in its middle.
        let half = if room.presenting { (inner - gap) / 2.0 } else { 0.0 };
        let media = (widest * plan.figure + pads + 1.0).max(half);
        if inner - media - gap < 14.0 * em { return None; }
        plan.media = media / zoom;
        plan.picture = cap.max(1.0) / zoom;
        let mut deepest = 0.0f32;
        let mut frame = 0.0f32;
        for ((page, parts), blocks) in pages.iter().zip(&parts).zip(&pictures) {
            let held = |index: &usize| blocks.iter().any(|block| block.items.contains(index));
            let width = if blocks.is_empty() { inner } else { inner - media - gap };
            let column = page.column(own, (parts.slide..parts.rule).filter(|index| !held(index)), width, &plan, zoom, window);
            // A formula that would have to scroll wants the whole width.
            if column.items.iter().any(|(_, item)| item.overflow() > 0.5) { return None; }
            words.push(column.height);
            if !blocks.is_empty() {
                let shown = page.column(own, (parts.slide..parts.rule).filter(held), media, &plan, zoom, window);
                if let [block] = &blocks[..] { frame = frame.max(shown.outer(block)); }
                deepest = deepest.max(shown.height);
            }
        }
        let most_words = words.iter().copied().fold(0.0, f32::max);
        let need = deepest.max(most_words);
        fits = need <= stage + 0.5 && tallest * plan.figure + 0.5 >= least_picture;
        plan.frame = frame / zoom;
        used = need;
    } else {
        // The words first; the pictures share what is left.
        let mut left = f32::MAX;
        let mut measured = Vec::new();
        for ((page, parts), blocks) in pages.iter().zip(&parts).zip(&pictures) {
            let column = page.column(own, parts.slide..parts.rule, inner, &bare, zoom, window);
            let shown: f32 = blocks.iter().map(|block| column.outer(block)).sum();
            let rest = column.height - shown;
            if !blocks.is_empty() {
                let count: usize = blocks.iter().map(|block| block.items.len()).sum();
                left = left.min((stage - rest - pads * blocks.len() as f32) / count as f32);
            }
            measured.push(rest);
        }
        let least = least_picture.max(1.0);
        let cap = most_picture.min(left);
        fits = cap + 0.5 >= least || naturals.is_empty();
        let cap = cap.max(least);
        plan.figure = share(cap, inner - pads);
        if !naturals.is_empty() { plan.media = (widest * plan.figure + pads + 1.0) / zoom; }
        plan.picture = cap / zoom;
        let mut frame = 0.0f32;
        let mut need = 0.0f32;
        let mut heights = Vec::new();
        for ((page, parts), blocks) in pages.iter().zip(&parts).zip(&pictures) {
            let column = page.column(own, parts.slide..parts.rule, inner, &plan, zoom, window);
            if let [block] = &blocks[..] { frame = frame.max(column.outer(block)); }
            heights.push(column.height);
        }
        for ((height, rest), blocks) in heights.iter().zip(&measured).zip(&pictures) {
            need = need.max(if blocks.len() == 1 { rest + frame } else { *height });
        }
        fits &= need <= stage + 0.5;
        plan.frame = frame / zoom;
        used = need;
    }
    // A slide takes the whole screen: its heading at the top, its controls
    // at the bottom.
    let tall = if room.presenting { used.max(stage) } else { used };
    if !side { plan.drop = (tall - used) / 2.0 / zoom; }
    plan.stage = tall / zoom;
    let height = (chrome + tall) / zoom;
    if !room.presenting {
        // Too much for any size: as large as the page, and it scrolls.
        let tall = ((room.pane.1 - 2.0 * MARGIN) / height).max(1.0);
        plan.fit = (room.pane.0 - 2.0 * MARGIN).max(1.0) / room.column.max(1.0);
        plan.fit = plan.fit.max(1.0).min(tall);
    }
    // Type grows on a slide only while the drawings keep up with it.
    fits &= stage > 0.0 && (scale <= 1.0 || naturals.is_empty() || plan.figure >= 0.98);
    if room.presenting { plan.top = ((room.pane.1 - height) / 2.0).max(0.0); }
    Some(Trial { plan, height, fits })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    const EM: f32 = 28.0;

    fn drawing(width: u32, height: u32) -> String {
        format!("```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><circle cx=\"40\" cy=\"40\" r=\"30\"/></svg>\n```\n")
    }

    /// A tree a step, as notes on AVL rotations have them.
    fn trees(wide: u32) -> String {
        let words = "Delete 1 from the starting tree. Every balance is legal before it, and the walk back up finds the first node that is not. ";
        format!("# Hard AVL deletion: two repair sites in one operation\n\n## Before deletion\n\n{}\n{words}\n\n## Remove 1\n\n{}\n{}\n\n## Left-rotate 3\n\n{}\nLocal root becomes 5.\n\n## In words\n\n{words}\n",
            drawing(wide, 325), drawing(wide, 325), words.repeat(3), drawing(wide - 40, 260))
    }

    /// Each step's page at `zoom`, its drawings drawn.
    fn steps(markdown: &str, zoom: f32, presenting: bool) -> Vec<Page> {
        let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
        let deck = reze_document::parse_steps(markdown).unwrap();
        let mut cx = crate::read::Context::new(&palette, EM * zoom, 1.0, None);
        cx.zoom = zoom;
        cx.column = 1400.0 * zoom;
        cx.presenting = presenting;
        for _ in 0..3 {
            for step in 0..deck.steps.len() { cx.measure_step(&deck, step); }
            crate::render_cache::run_now(cx.take_jobs());
        }
        (0..deck.steps.len()).map(|step| cx.measure_step(&deck, step)).collect()
    }

    /// The deck's card, and its controls, in each step.
    fn boxes(pages: &[Page], plan: DeckPlan, width: f32, window: &mut Window) -> Vec<[(f32, f32, f32, f32); 2]> {
        pages.iter().map(|page| {
            let mut page = page.clone();
            page.decks.insert(0, plan);
            page.refit();
            let layout = page.layout(width, window);
            let card = layout.cards.iter().find(|card| card.0 == page.items[0].card.unwrap()).unwrap();
            for item in &layout.items {
                assert!(item.x >= card.1 - 0.1 && item.x + item.width <= card.1 + card.3 + 0.1, "beside the card");
                assert!(item.y >= card.2 - 0.1 && item.y + item.height <= card.2 + card.4 + 0.1, "off the card");
            }
            for inner in &layout.cards {
                assert!(inner.2 + inner.4 <= card.2 + card.4 + 0.1);
            }
            let nav = layout.items.last().unwrap();
            // The step ends above its controls.
            for item in &layout.items[..layout.items.len() - 1] { assert!(item.y + item.height <= nav.y + 0.1); }
            [(card.1, card.2, card.3, card.4), (nav.x, nav.y, nav.width, nav.height)]
        }).collect()
    }

    fn near(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), by: f32) -> bool {
        (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by && (a.2 - b.2).abs() < by && (a.3 - b.3).abs() < by
    }

    #[gpui::test]
    fn a_deck_fits_the_pane_and_keeps_one_size_across_steps_and_zoom(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            for wide in [480, 1100] {
                let markdown = trees(wide);
                for pane in [(1808.0, 904.0), (1300.0, 700.0), (1000.0, 560.0), (700.0, 900.0)] {
                    let room = Room { pane, column: (pane.0 - 48.0) * 0.86, presenting: false };
                    let base = steps(&markdown, 1.0, false);
                    let plan = plan_deck(&base.iter().collect::<Vec<_>>(), room, window);
                    let mut shape: Option<f32> = None;
                    for zoom in [0.7, 0.89, 1.0, 1.25, 1.6, 2.0] {
                        let pages = steps(&markdown, zoom, false);
                        let found = boxes(&pages, plan, room.column * zoom, window);
                        for step in &found[1..] {
                            assert!(near(step[0], found[0][0], 0.1) && near(step[1], found[0][1], 0.1), "{wide} {pane:?} {zoom}: {found:?}");
                        }
                        let (x, _, w, h) = found[0][0];
                        assert!(h <= pane.1 && w <= pane.0, "{wide} {pane:?} {zoom}: {w} x {h}, {plan:?}");
                        // In the middle of the column, however far that spreads.
                        assert!((x + w / 2.0 - room.column * zoom / 2.0).abs() < 0.5);
                        let ratio = w / h;
                        assert!((ratio / *shape.get_or_insert(ratio) - 1.0).abs() < 0.01, "{wide} {pane:?} {zoom}: {ratio} {shape:?}");
                    }
                }
            }
        });
    }

    #[gpui::test]
    fn a_narrow_drawing_stands_beside_its_words_and_a_wide_one_above(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            let mut plan = |wide, pane: (f32, f32)| {
                let pages = steps(&trees(wide), 1.0, false);
                plan_deck(&pages.iter().collect::<Vec<_>>(), Room { pane, column: pane.0 * 0.86, presenting: false }, window)
            };
            let beside = plan(480, (1808.0, 904.0));
            assert!(beside.side && beside.scale == 1.0 && beside.figure > 0.95, "{beside:?}");
            // The panel hugs the widest drawing.
            assert!((beside.media - 480.0 - 2.0 * CODE_PAD).abs() < 2.0, "{beside:?}");
            assert!(!plan(1100, (1808.0, 904.0)).side);
            // No room for two columns.
            assert!(!plan(480, (640.0, 904.0)).side);
            // On a slide too, where a tree has more room above its words.
            for wide in [480, 900] {
                let pages = steps(&trees(wide), 1.0, true);
                let slide = plan_deck(&pages.iter().collect::<Vec<_>>(), Room { pane: (1920.0, 1080.0), column: 1766.0, presenting: true }, window);
                assert!(slide.side, "{wide}: {slide:?}");
            }
        });
    }

    #[gpui::test]
    fn a_drawing_in_a_card_is_under_the_pointer_wherever_it_stands(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            for (wide, presenting) in [(480, false), (1100, false), (480, true), (1100, true)] {
                let pages = steps(&trees(wide), 1.0, presenting);
                let pane = if presenting { (1920.0, 1080.0) } else { (1808.0, 904.0) };
                let column = if presenting { 1766.0 } else { 1555.0 };
                let plan = plan_deck(&pages.iter().collect::<Vec<_>>(), Room { pane, column, presenting }, window);
                let mut page = pages[0].clone();
                page.decks.insert(0, plan);
                page.refit();
                let layout = page.layout(column, window);
                let index = page.items.iter().position(|item| matches!(item.kind, ItemKind::Figure { .. })).unwrap();
                let item = &layout.items[index];
                let middle = point(item.x + item.width / 2.0, item.y + item.height / 2.0);
                assert_eq!(layout.figure_index_at(&page, middle), Some(index), "{wide} {presenting} {plan:?}");
                assert!(layout.figure_at(&page, middle).is_some());
                // Its Copy button is on it, so reaching it keeps it.
                let (x, y, side) = layout.figure_copy_rect(&page, index).expect("a Copy button");
                assert_eq!(layout.figure_index_at(&page, point(x + side / 2.0, y + side / 2.0)), Some(index), "{wide} {presenting}");
                // The words are not the drawing.
                let words = layout.items.iter().zip(&page.items).rev().find(|(_, item)| matches!(item.kind, ItemKind::Text(_))).unwrap().0;
                assert_eq!(layout.figure_index_at(&page, point(words.x + 5.0, words.y + words.height / 2.0)), None);
            }
        });
    }

    #[gpui::test]
    fn a_photo_stands_in_a_box_that_hugs_it(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("reze-photo-box-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (name, w, h) in [("tall.png", 300, 500), ("wide.jpg", 1600, 400), ("anim.gif", 320, 240), ("tiny.png", 40, 40)] {
            image::RgbImage::from_pixel(w, h, image::Rgb([90, 120, 60])).save(folder.join(name)).unwrap();
        }
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
            let photo = |page: &Page| page.items.iter().position(|item| matches!(item.kind, ItemKind::Figure { .. }));
            for (name, zoom) in [("tall.png", 1.0), ("wide.jpg", 1.0), ("wide.jpg", 1.6), ("anim.gif", 1.0), ("tiny.png", 1.0)] {
                for live in [false, true] {
                    for text in [format!("Before\n\n![Photo]({name})\n\nAfter\n"), format!("> Quoted\n>\n> ![Photo]({name})\n")] {
                        // Live keeps a quoted picture in its line.
                        if live && text.starts_with('>') { continue; }
                        let mut cx = crate::read::Context::new(&palette, 18.0 * zoom, 1.0, Some(folder.clone()));
                        cx.zoom = zoom;
                        cx.column = 900.0;
                        let mut page = Page::default();
                        for _ in 0..3 {
                            page = if live { crate::live::build(&text, crate::live::Flavor::Live, usize::MAX..usize::MAX, &mut cx) } else { crate::read::build(&text, &mut cx) };
                            crate::render_cache::run_now(cx.take_jobs());
                        }
                        let layout = page.layout(900.0, window);
                        let index = photo(&page).unwrap_or_else(|| panic!("no picture: {name} {live} {text:?} {:?}", page.text));
                        let own = page.items[index].card.filter(|card| matches!(page.cards[*card].kind, CardKind::Diagram { photo: true, .. }));
                        assert_eq!(own.is_some(), name != "tiny.png", "{name} {live}");
                        let Some(own) = own else { continue };
                        let (_, x, y, w, h) = *layout.cards.iter().find(|card| card.0 == own).unwrap();
                        let Placed::Figure { width, height } = layout.items[index].placed else { panic!() };
                        let pad = PHOTO_PAD * zoom;
                        assert!((w - width - 2.0 * pad).abs() < 0.1 && (h - height - 2.0 * pad).abs() < 0.1, "{name} {live}: {w} x {h} round {width} x {height}");
                        assert!((layout.figure_x(index, width) - x - pad).abs() < 0.1 && (layout.items[index].y - y - pad).abs() < 0.1);
                        assert!(x >= -0.1 && x + w <= 900.1, "{name} {live}: {x} {w}");
                        assert!(layout.figure_at(&page, point(x + w / 2.0, y + h / 2.0)).is_some(), "a click opens it");
                        assert_eq!(layout.figure_index_at(&page, point(x - 5.0, y + h / 2.0)), None);
                    }
                }
            }
            // On a step card, beside its words and over them.
            for (name, side) in [("tall.png", true), ("wide.jpg", false)] {
                let markdown = format!("# Deck\n\n## One\n\n![Photo]({name})\n\nWords about it.\n\n## Two\n\n![Photo](tall.png)\n\nMore words.\n");
                let deck = reze_document::parse_steps(&markdown).unwrap();
                let mut cx = crate::read::Context::new(&palette, EM, 1.0, Some(folder.clone()));
                cx.column = 1400.0;
                for _ in 0..3 {
                    for step in 0..2 { cx.measure_step(&deck, step); }
                    crate::render_cache::run_now(cx.take_jobs());
                }
                let pages: Vec<Page> = (0..2).map(|step| cx.measure_step(&deck, step)).collect();
                let plan = plan_deck(&pages.iter().collect::<Vec<_>>(), Room { pane: (1808.0, 904.0), column: 1555.0, presenting: false }, window);
                assert_eq!(plan.side, side, "{name} {plan:?}");
                for page in &pages {
                    let mut page = page.clone();
                    page.decks.insert(0, plan);
                    page.refit();
                    let layout = page.layout(1555.0, window);
                    let index = photo(&page).unwrap();
                    let own = page.items[index].card.unwrap();
                    let (_, x, y, w, h) = *layout.cards.iter().find(|card| card.0 == own).unwrap();
                    let Placed::Figure { width, height } = layout.items[index].placed else { panic!() };
                    let pad = PHOTO_PAD * page.k_of(Some(own));
                    assert!((w - width - 2.0 * pad).abs() < 0.1 && (h - height - 2.0 * pad).abs() < 0.1, "{name}: {w} x {h} round {width} x {height}");
                    assert!((layout.items[index].y - y - pad).abs() < 0.1);
                    assert!(layout.figure_at(&page, point(x + w / 2.0, y + h / 2.0)).is_some());
                }
            }
        });
        let _ = std::fs::remove_dir_all(folder);
    }

    #[gpui::test]
    fn a_presented_deck_stands_whole_in_the_middle_of_the_screen(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            for wide in [480, 1100] {
                for zoom in [1.0, 1.9] {
                    for screen in [(1920.0f32, 1080.0f32), (1366.0, 768.0), (1080.0, 1920.0)] {
                        let pages = steps(&trees(wide), zoom, true);
                        let room = Room { pane: (screen.0 / zoom, screen.1 / zoom), column: screen.0 * 0.92 / zoom, presenting: true };
                        let plan = plan_deck(&pages.iter().collect::<Vec<_>>(), room, window);
                        let found = boxes(&pages, plan, screen.0 * 0.92, window);
                        for step in &found {
                            assert!(near(step[0], found[0][0], 0.1) && near(step[1], found[0][1], 0.1), "{found:?}");
                            let (_, y, _, h) = step[0];
                            assert!(h <= screen.1 + 0.5, "{screen:?} {zoom}: {step:?} {plan:?}");
                            assert!((y + h / 2.0 - screen.1 / 2.0).abs() < 1.0, "in the middle: {screen:?} {zoom}: {step:?}");
                        }
                    }
                }
            }
        });
    }
}
