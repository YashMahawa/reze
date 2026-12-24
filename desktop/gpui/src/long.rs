//! Very long lines. A picture embedded as a `data:` address, or a minified
//! file, is one line of megabytes: laid out whole it would hold the window
//! for minutes. What nobody reads letter by letter is shown as its start,
//! its size and its end; the note keeps every byte.

use std::ops::Range;

use crate::richtext::{Paragraph, Piece};

/// A `data:` address longer than this is shortened,
const DATA: usize = 1024;
/// and so is any other unbroken run of ASCII this long.
const RUN: usize = 16 * 1024;
/// How much of a shortened run shows before and after its size.
const HEAD: usize = 64;
const TAIL: usize = 16;
/// The most of one paragraph that is laid out, in bytes.
const MOST: usize = 96 * 1024;
/// Shorter pieces are never looked at.
const SHORT: usize = DATA;

/// The parts of `text` that show as their size.
pub fn holes(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if text.len() <= SHORT {
        return out;
    }
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let end = bytes[start..].iter().position(|byte| !byte.is_ascii_graphic()).map_or(bytes.len(), |at| start + at);
        let long = end - start;
        if long > RUN || long > DATA && text[start..end].contains(";base64,") {
            // From the address itself, when words lead up to it.
            let from = text[start..end].find("data:").map_or(start, |at| start + at);
            if from + HEAD + TAIL < end {
                out.push(from + HEAD..end - TAIL);
            }
        }
        start = end + 1;
    }
    out
}

/// What stands for `bytes` left out.
fn label(bytes: usize) -> String {
    if bytes < 1_000_000 {
        format!("\u{2026}[{} KB]\u{2026}", bytes.div_ceil(1000))
    } else {
        format!("\u{2026}[{:.1} MB]\u{2026}", bytes as f64 / 1e6)
    }
}

/// How much of `text` is laid out, for an estimate of its height.
pub fn shown_len(text: &str) -> usize {
    let hidden: usize = holes(text).iter().map(Range::len).sum();
    (text.len() - hidden).min(MOST)
}

/// `paragraph` as it is laid out, when it is too long to be laid out whole.
pub fn shortened(paragraph: &Paragraph) -> Option<Paragraph> {
    let length = |piece: &Piece| if let Piece::Text { text, .. } = piece { text.len() } else { 0 };
    let total: usize = paragraph.pieces.iter().map(length).sum();
    if total <= SHORT || total <= MOST && paragraph.pieces.iter().all(|piece| length(piece) <= SHORT || matches!(piece, Piece::Text { text, .. } if holes(text).is_empty())) {
        return None;
    }
    let mut pieces: Vec<Piece> = Vec::with_capacity(paragraph.pieces.len() + 2);
    let mut room = MOST;
    let mut rest: Option<(Piece, usize)> = None;
    for piece in &paragraph.pieces {
        // Past what fits, one piece stands for all the rest.
        if let Some((Piece::Text { source, .. }, left)) = &mut rest {
            source.end = source.end.max(piece.source().end);
            *left += length(piece);
            continue;
        }
        let Piece::Text { text, source, look, replaced, link } = piece else {
            pieces.push(piece.clone());
            continue;
        };
        let exact = !replaced && text.len() == source.len();
        let mut part = |range: Range<usize>, label: Option<String>| {
            let own = if exact { source.start + range.start..source.start + range.end } else if range.start == 0 { source.clone() } else { source.end..source.end };
            let replaced = label.is_some() || !exact;
            Piece::Text { text: label.map_or_else(|| text[range].to_owned().into(), Into::into), source: own, look: look.clone(), replaced, link: link.clone() }
        };
        let holes = holes(text);
        let mut at = 0;
        for hole in holes.iter().cloned().chain(std::iter::once(text.len()..text.len())) {
            if hole.start > at {
                let end = if hole.start - at > room { text.floor_char_boundary(at + room) } else { hole.start };
                if end > at {
                    pieces.push(part(at..end, None));
                    room -= end - at;
                }
                if end < hole.start {
                    rest = Some((part(end..text.len(), Some(String::new())), text.len() - end));
                    break;
                }
            }
            if !hole.is_empty() {
                pieces.push(part(hole.clone(), Some(label(hole.len()))));
            }
            at = hole.end;
        }
    }
    if let Some((Piece::Text { source, look, link, .. }, left)) = rest {
        pieces.push(Piece::Text { text: label(left).into(), source, look, replaced: true, link });
    }
    Some(Paragraph { pieces, ..paragraph.clone() })
}

/// Where the caret goes for `offset` on its way from `from`: over a part
/// that shows as its size, not through it.
pub fn step_over(text: &str, from: usize, offset: usize) -> usize {
    let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |at| offset + at);
    let within = holes(&text[start..end]).into_iter().find(|hole| start + hole.start < offset && offset < start + hole.end);
    match within {
        Some(hole) if offset >= from => start + hole.end,
        Some(hole) => start + hole.start,
        None => offset,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::TestAppContext;

    use super::*;
    use crate::incremental::LiveCache;
    use crate::live::{self, Flavor};
    use crate::page::{ItemKind, Page};
    use crate::read::{self, Context};
    use crate::richtext::BoxContent;

    /// An SVG drawing of about `bytes`, as an address.
    fn address(bytes: usize) -> String {
        let mut svg = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"400\" height=\"300\">");
        let mut n = 0usize;
        while svg.len() < bytes / 4 * 3 {
            svg.push_str(&format!("<path d=\"M{} {}L{} {}\" stroke=\"#1f77b4\"/>", n % 400, n * 7 % 300, n * 13 % 400, n * 3 % 300));
            n += 1;
        }
        svg.push_str("</svg>");
        reze_portable::asset_data("assets/a.svg", svg.as_bytes()).unwrap()
    }

    #[test]
    fn only_what_nobody_reads_is_shortened() {
        assert!(holes(&"word ".repeat(400_000)).is_empty());
        // Chinese has no spaces.
        assert!(holes(&"\u{6f22}\u{5b57}".repeat(20_000)).is_empty());
        assert!(holes(&"x".repeat(9_000)).is_empty());
        let text = format!("See ![a]({}) here", address(4_000));
        let [hole] = &holes(&text)[..] else { panic!() };
        assert!(text[..hole.start].contains("(data:image/svg+xml;base64,"));
        assert!(text[hole.end..].ends_with(") here"));
        assert_eq!(holes(&"x".repeat(2_000_000)).len(), 1);
    }

    #[test]
    fn the_caret_steps_over_it() {
        let text = format!("one\n![a]({})\ntwo", address(4_000));
        let hole = holes(&text[4..]).remove(0);
        let (start, end) = (hole.start + 4, hole.end + 4);
        assert_eq!(step_over(&text, start, start + 1), end);
        assert_eq!(step_over(&text, end, end - 1), start);
        for at in [0, 5, start, end, text.len()] {
            assert_eq!(step_over(&text, 0, at), at);
        }
    }

    #[gpui::test]
    fn a_line_of_megabytes_opens_at_once_in_every_mode(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        let picture = address(1_500_000);
        let notes = [
            ("picture", format!("Intro\n\n![Image]({picture})\n\nAfter\n")),
            ("html", format!("Intro\n\n<img src=\"{picture}\">\n\nAfter\n")),
            ("inline", format!("Words ![Image]({picture}) and more\n")),
            ("unclosed", format!("![Image]({picture}\n")),
            ("link", format!("A [link]({picture}) here\n")),
            ("code", format!("```\n{picture}\n```\n")),
            ("table", format!("| a | b |\n| - | - |\n| {picture} | x |\n")),
            ("list", format!("- {picture}\n- two\n")),
            ("unbroken", format!("{}\n", "x1y2".repeat(500_000))),
            ("json", format!("{}\n", "{\"a\":1,\"b\":[2,3]},".repeat(100_000))),
            ("prose", format!("{}\n", "Many words in one line. ".repeat(80_000))),
            ("marks", format!("{}\n", "a *b* `c` [d](e) ".repeat(60_000))),
        ];
        cx.update(|window, _| {
            let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
            for (name, text) in &notes {
                let at = text.len() / 2;
                let context = || {
                    let mut cx = Context::new(&palette, 18.0, 1.0, None);
                    cx.column = 900.0;
                    cx.fold_code = false;
                    cx
                };
                let check = |mode: &str, window: &mut gpui::Window, build: &mut dyn FnMut(&mut Context) -> Page| {
                    let started = Instant::now();
                    let mut cx = context();
                    let page = build(&mut cx);
                    let built = started.elapsed();
                    let layout = page.layout(900.0, window);
                    let took = started.elapsed();
                    println!("{name} {mode}: built {built:?}, laid out {:?}, {} px", took - built, layout.height);
                    assert!(took < Duration::from_secs(8), "{name} {mode}: {took:?}");
                    assert!(layout.height < 200_000.0, "{name} {mode}: {} px", layout.height);
                    // Every place in the note is still somewhere on the page.
                    if mode != "Read" {
                        let (_, y, _) = layout.caret(&page, at);
                        assert!(y.is_finite() && y <= layout.height);
                        assert_eq!(page.text, **text);
                    }
                    page
                };
                check("Read", window, &mut |cx| read::build(text, cx));
                for (mode, flavor) in [("Live", Flavor::Live), ("Source", Flavor::Source)] {
                    check(mode, window, &mut |cx| live::build(text, flavor, at..at, cx));
                    // Typing: the note as it is after another letter.
                    let mut cache = LiveCache::default();
                    let mut last = check(mode, window, &mut |cx| cache.build(text, flavor, 0..0, 1, Page::default(), cx).0);
                    let typed = format!("{text}a");
                    let started = Instant::now();
                    last = cache.build(&typed, flavor, typed.len()..typed.len(), 1, last, &mut context()).0;
                    last.layout(900.0, window);
                    println!("{name} {mode}: typed {:?}", started.elapsed());
                    assert!(started.elapsed() < Duration::from_secs(8), "{name} {mode}: typing");
                }
                let started = Instant::now();
                crate::spell::check_window(text, None);
                crate::find::find_regex("needle", Default::default()).unwrap().find_iter(text).count();
                assert!(started.elapsed() < Duration::from_secs(2));
            }
        });
    }

    #[test]
    fn an_embedded_picture_is_still_drawn() {
        let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
        let text = format!("Intro\n\n![Image]({})\n\nAfter\n", address(1_200_000));
        for live in [false, true] {
            let mut cx = Context::new(&palette, 18.0, 1.0, None);
            cx.column = 900.0;
            let mut page = Page::default();
            for _ in 0..5 {
                page = if live { live::build(&text, Flavor::Live, 0..0, &mut cx) } else { read::build(&text, &mut cx) };
                crate::render_cache::run_now(cx.take_jobs());
            }
            assert!(page.items.iter().any(|item| matches!(&item.kind, ItemKind::Figure { content: BoxContent::Image(Some(_)), view: Some(_), .. })), "{live}: {} KB", crate::render_cache::stats());
        }
    }
}
