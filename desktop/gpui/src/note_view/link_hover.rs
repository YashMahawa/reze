//! Hover previews of links in Read, Live and Source, as GTK's
//! `link_preview.rs` (a tooltip on both text views):
//!
//! - A note link shows the note's name and its opening text, or the linked
//!   heading's section (`links::preview`: `link_excerpt`'s rendered words),
//!   read off the UI thread once per note view and cached; a missing note
//!   says it is not created yet.
//! - A heading of this note shows `# heading`.
//! - A web link shows its address, as GTK's. With Writing › Load web
//!   previews on, the page's title and description are fetched once
//!   (`web_preview`) and shown above the address when they land; GTK
//!   never fetches (a deliberate addition).
//!
//! Timing is GtkTooltip's: the preview shows once the pointer has rested
//! on a link for 500 ms (each move restarts the wait); right after a
//! preview was visible, the next link's shows after 60 ms ("browse mode",
//! for 500 ms). It stays put while the pointer stays on its link, and goes
//! on leaving the link or the pane, a press, a scroll or a key.
//!
//! Placement is GtkTooltip's too: centred under the pointer's cursor,
//! flipped above it when there is no room below, slid sideways to stay in
//! the window. The card is styled as GTK's `tooltip` node.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{point, px, size, Bounds, Context, Pixels, Point, SharedString, Task};

use super::NoteView;
use crate::palette::Palette;

/// GtkTooltip's `HOVER_TIMEOUT`, `BROWSE_TIMEOUT` and `BROWSE_DISABLE_TIMEOUT`.
pub const HOVER: Duration = Duration::from_millis(500);
pub const BROWSE: Duration = Duration::from_millis(60);
pub const BROWSE_DISABLE: Duration = Duration::from_millis(500);
/// The cursor's box the preview hangs under (the default cursor size) and
/// the gap between them.
const CURSOR: f32 = 24.0;
const GAP: f32 = 4.0;
/// GTK's tooltip label wraps at 70 characters: about this wide at 15 px.
const MAX_WIDTH: f32 = 520.0;
/// Characters kept of an address shown on its own.
const ADDRESS: usize = 200;
/// A timer that lands this early still counts (timer granularity).
const SLACK: Duration = Duration::from_millis(5);

/// What a preview shows: a bold title, the text under it, and for a web
/// page whose title was fetched, its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub body: String,
    pub address: Option<String>,
}

impl Card {
    fn plain(title: String) -> Self {
        Card { title, body: String::new(), address: None }
    }

    /// A web link's card: the fetched page's title and description over its
    /// address, or the address alone (GTK).
    pub fn web(uri: String, meta: Option<crate::web_preview::Meta>) -> Self {
        match meta {
            Some(meta) => Card { title: meta.title, body: meta.description, address: Some(uri) },
            // A tracking address can run to thousands of characters.
            None => Card::plain(match uri.char_indices().nth(ADDRESS) {
                Some((at, _)) => format!("{}…", &uri[..at]),
                None => uri,
            }),
        }
    }
}

struct Hovered {
    href: SharedString,
    at: Point<Pixels>,
    due: Instant,
    shown: bool,
}

/// What `track` asks of the view: redraw now, and wake after `wait` to show
/// the preview.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub redraw: bool,
    pub wait: Option<Duration>,
}

#[derive(Default)]
pub struct LinkHover {
    hovered: Option<Hovered>,
    /// Browse mode lasts until then.
    browse_until: Option<Instant>,
    /// Note previews by link: `None` while being read.
    notes: Rc<RefCell<HashMap<String, Option<Card>>>>,
    /// The pending wait; replacing it cancels the old one.
    timer: Option<Task<()>>,
}

impl LinkHover {
    fn delay(&self, now: Instant) -> Duration {
        if self.browse_until.is_some_and(|until| now < until) {
            BROWSE
        } else {
            HOVER
        }
    }

    /// The pointer moved with no button down, over `link` (or none).
    pub fn track(&mut self, link: Option<SharedString>, at: Point<Pixels>, now: Instant) -> Step {
        let delay = self.delay(now);
        if let Some(current) = self.hovered.as_mut().filter(|current| Some(&current.href) == link.as_ref()) {
            if current.shown {
                return Step::default();
            }
            // GTK waits for the pointer to rest: every move starts it over.
            current.at = at;
            current.due = now + delay;
            return Step { redraw: false, wait: Some(delay) };
        }
        let was_shown = self.hovered.as_ref().is_some_and(|hovered| hovered.shown);
        if was_shown {
            self.browse_until = Some(now + BROWSE_DISABLE);
        }
        let delay = self.delay(now);
        // Each new hover reads again: the target may have changed since.
        if let Some(href) = &link {
            self.notes.borrow_mut().remove(href.as_ref());
        }
        self.hovered = link.map(|href| Hovered { href, at, due: now + delay, shown: false });
        Step { redraw: was_shown, wait: self.hovered.as_ref().map(|_| delay) }
    }

    /// The wait ran out: show the preview if it is due. True to redraw.
    pub fn fire(&mut self, now: Instant) -> bool {
        match self.hovered.as_mut() {
            Some(hovered) if !hovered.shown && now + SLACK >= hovered.due => {
                hovered.shown = true;
                true
            }
            _ => false,
        }
    }

    /// Hide the preview and forget the link (a press, scroll, key or the
    /// pointer leaving). True if a preview was visible.
    pub fn hide(&mut self, now: Instant) -> bool {
        self.timer = None;
        let was_shown = self.hovered.take().is_some_and(|hovered| hovered.shown);
        if was_shown {
            self.browse_until = Some(now + BROWSE_DISABLE);
        }
        was_shown
    }

    /// Whether the pointer is over a link (the hand cursor).
    #[cfg(test)]
    pub fn over_link(&self) -> bool {
        self.hovered.is_some()
    }

    /// The link whose preview is showing, and where the pointer rested.
    pub fn shown(&self) -> Option<(SharedString, Point<Pixels>)> {
        self.hovered.as_ref().filter(|hovered| hovered.shown).map(|hovered| (hovered.href.clone(), hovered.at))
    }
}

/// The cursor's box under the pointer at `at`: GtkTooltip hangs the tip
/// from the bottom of the cursor, centred, or from its top when flipped.
pub fn cursor_rect(at: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(point(at.x - px(CURSOR / 2.0), at.y), size(px(CURSOR), px(CURSOR)))
}

impl NoteView {
    /// The hover hook: `link` is under the pointer at `position` (or none).
    pub(super) fn track_link(&mut self, link: Option<SharedString>, position: Point<Pixels>, cx: &mut Context<Self>) {
        let step = self.link_hover.track(link, position, Instant::now());
        self.link_hover.timer = step.wait.map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |view, cx| {
                    if view.link_hover.fire(Instant::now()) {
                        cx.notify();
                    }
                });
            })
        });
        if step.redraw {
            cx.notify();
        }
    }

    /// The pointer left a pane, or something else ended the hover.
    pub(super) fn hide_link_preview(&mut self, cx: &mut Context<Self>) {
        if self.link_hover.hide(Instant::now()) {
            cx.notify();
        }
    }

    /// A link's card, or `None` while a note is still being read.
    fn link_card(&mut self, href: &str, cx: &mut Context<Self>) -> Option<Card> {
        use crate::links::Destination;
        match Destination::parse(href)? {
            Destination::External(uri) => {
                let meta = crate::web_preview::meta(&uri, cx);
                Some(Card::web(uri, meta))
            }
            Destination::Heading(heading) => {
                if let Some(entry) = self.link_hover.notes.borrow().get(href) {
                    return entry.clone();
                }
                let text = self.text.clone();
                self.read_card(href, cx, move || crate::links::preview_here(&text, &heading))
            }
            Destination::Note { relative, heading } => {
                if let Some(entry) = self.link_hover.notes.borrow().get(href) {
                    return entry.clone();
                }
                let source = self.path.clone()?;
                let root = self.workspace_root.clone().or_else(|| source.parent().map(std::path::Path::to_path_buf))?;
                self.read_card(href, cx, move || crate::links::preview(&source, &root, &relative, &heading))
            }
        }
    }

    /// Read a card's title and text off the UI thread.
    fn read_card(&mut self, href: &str, cx: &mut Context<Self>, read: impl FnOnce() -> (String, String) + Send + 'static) -> Option<Card> {
        let notes = self.link_hover.notes.clone();
        notes.borrow_mut().insert(href.to_owned(), None);
        let key = href.to_owned();
        cx.spawn(async move |this, cx| {
            let (title, body) = cx.background_executor().spawn(async move { read() }).await;
            notes.borrow_mut().insert(key, Some(Card { title, body, address: None }));
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        None
    }

    /// The preview card, while one is showing.
    pub(super) fn link_preview_view(&mut self, window: &gpui::Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.ctx_menu.is_some() || self.selecting.is_some() {
            return None;
        }
        let (href, at) = self.link_hover.shown()?;
        let card = self.link_card(&href, cx)?;
        let p = &self.palette;
        let text_size = crate::theme::ui(crate::theme::LABEL);
        // GTK's `tooltip` node: a raised surface, a hairline and a soft shadow.
        let view = gpui::div()
            .max_w(px(MAX_WIDTH).min(window.viewport_size().width - px(16.0)))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(p.outline)
            .text_color(p.text)
            .text_size(text_size)
            .font_family(crate::fonts::READING)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(gpui::div().font_weight(gpui::FontWeight(700.0)).child(card.title))
            .children(card.body.lines().filter(|line| !line.trim().is_empty()).map(|line| gpui::div().line_height(gpui::relative(1.35)).child(line.to_owned())).collect::<Vec<_>>())
            .children(card.address.map(|address| gpui::div().pt(px(2.0)).text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(p.muted).truncate().child(address)));
        let view = crate::glass::frosted(view, 10.0, Palette::alpha(p.surface_high, 0.97), crate::glass::panel_alpha(p.dark))
            .shadow(vec![gpui::BoxShadow::new(px(0.0), px(6.0), gpui::hsla(0.0, 0.0, 0.0, 0.3)).blur_radius(px(18.0))]);
        Some(
            gpui::deferred(
                gpui::anchored()
                    .attach(cursor_rect(at), gpui::Anchor::BottomCenter)
                    .anchor(gpui::Anchor::TopCenter)
                    .offset(point(px(0.0), px(GAP)))
                    .snap_to_window_with_margin(px(8.0))
                    .child(view),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn shows_after_the_pointer_rests() {
        let mut hover = LinkHover::default();
        let t0 = Instant::now();
        let link = Some(SharedString::from("note"));
        assert_eq!(hover.track(link.clone(), at(10.0, 10.0), t0), Step { redraw: false, wait: Some(HOVER) });
        // A move on the same link starts the wait over, from where it rests.
        let t1 = t0 + Duration::from_millis(300);
        assert_eq!(hover.track(link.clone(), at(14.0, 10.0), t1), Step { redraw: false, wait: Some(HOVER) });
        assert!(!hover.fire(t0 + HOVER), "the first wait was restarted");
        assert!(hover.fire(t1 + HOVER));
        assert_eq!(hover.shown(), Some((SharedString::from("note"), at(14.0, 10.0))));
        // Once shown it stays put while the pointer stays on the link.
        assert_eq!(hover.track(link, at(30.0, 12.0), t1 + HOVER + Duration::from_millis(10)), Step::default());
        assert_eq!(hover.shown().map(|(_, at)| at), Some(at(14.0, 10.0)));
    }

    #[test]
    fn browse_mode_shows_the_next_link_quickly() {
        let mut hover = LinkHover::default();
        let t0 = Instant::now();
        hover.track(Some("a".into()), at(0.0, 0.0), t0);
        assert!(hover.fire(t0 + HOVER));
        let t1 = t0 + HOVER + Duration::from_millis(100);
        // Straight onto another link: hide the old one, show the next soon.
        assert_eq!(hover.track(Some("b".into()), at(50.0, 0.0), t1), Step { redraw: true, wait: Some(BROWSE) });
        assert!(hover.shown().is_none());
        assert!(hover.fire(t1 + BROWSE));
        // Off any link, then back after browse mode ran out: the full wait.
        let t2 = t1 + BROWSE + Duration::from_millis(10);
        assert_eq!(hover.track(None, at(80.0, 0.0), t2), Step { redraw: true, wait: None });
        assert!(!hover.over_link());
        let t3 = t2 + BROWSE_DISABLE + Duration::from_millis(1);
        assert_eq!(hover.track(Some("c".into()), at(90.0, 0.0), t3).wait, Some(HOVER));
    }

    #[test]
    fn hide_forgets_the_link() {
        let mut hover = LinkHover::default();
        let t0 = Instant::now();
        hover.track(Some("a".into()), at(0.0, 0.0), t0);
        assert!(!hover.hide(t0), "nothing was visible yet");
        assert!(!hover.fire(t0 + HOVER), "a hidden hover never shows");
        hover.track(Some("a".into()), at(0.0, 0.0), t0);
        assert!(hover.fire(t0 + HOVER));
        assert!(hover.hide(t0 + HOVER));
        assert!(hover.shown().is_none());
    }

    #[test]
    fn hangs_centred_under_the_cursor() {
        let rect = cursor_rect(at(100.0, 40.0));
        assert_eq!(rect.corner(gpui::Anchor::BottomCenter), at(100.0, 64.0));
        assert_eq!(rect.corner(gpui::Anchor::TopCenter), at(100.0, 40.0));
    }

    #[test]
    fn web_cards_fall_back_to_the_address() {
        let uri = "https://example.com/a".to_owned();
        assert_eq!(Card::web(uri.clone(), None), Card { title: uri.clone(), body: String::new(), address: None });
        assert_eq!(Card::web(format!("{uri}{}", "é".repeat(4000)), None).title.chars().count(), ADDRESS + 1);
        let meta = crate::web_preview::Meta { title: "Example".into(), description: "About".into() };
        assert_eq!(Card::web(uri.clone(), Some(meta)), Card { title: "Example".into(), body: "About".into(), address: Some(uri) });
    }
}
