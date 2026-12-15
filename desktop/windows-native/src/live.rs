use crate::live_inline::Art;
use smd_document::{live_elements_html, live_layout, LiveDecoration, LiveSpan, LiveStyle};
use std::ffi::c_void;
use std::ops::Range;
use std::ptr::null_mut;
use windows::core::{IUnknown, Interface};
use windows::Win32::{Foundation::COLORREF, UI::Controls::RichEdit::*};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, Ellipse,
        FillRect, GdiFlush, GetDC, GetStockObject, InvalidateRect, Polyline, Rectangle, ReleaseDC, RoundRect,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HDC, NULL_BRUSH, PS_NULL, PS_SOLID, SRCCOPY,
    },
    UI::{
        Controls::{EM_CHARFROMPOS, EM_GETRECT, EM_GETSEL, EM_LINEINDEX, EM_POSFROMCHAR, EM_SETSEL},
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GetClientRect, HideCaret, SendMessageW, ShowCaret, WM_SETREDRAW, WM_USER},
    },
};

/// One of Live's rendered blocks (see `live_blocks`) in the editor.
pub struct Shown {
    pub markdown: String,
    /// The block's first byte in the note, and the indent taken off its lines.
    pub note_byte: usize,
    pub dedent: usize,
    /// UTF-16 offsets: each line's start, and the end of the last line.
    pub lines: Vec<i32>,
    pub end: i32,
    /// The block's last line is the note's last line.
    pub at_end: bool,
    /// Its Markdown shows: the caret is on one of its lines.
    pub revealed: bool,
    /// Pixels kept for the rendered block on its first line.
    pub height: i32,
}

impl Shown {
    pub fn range(&self) -> Range<i32> {
        self.lines[0]..self.end
    }

    /// Where each line ends (its newline), for measuring hairline lines.
    pub fn line_ends(&self) -> Vec<i32> {
        self.lines
            .iter()
            .skip(1)
            .map(|start| start - 1)
            .chain([self.end])
            .collect()
    }
}

/// An inline formula or picture (see `live_inline`) in the editor.
pub struct Placed {
    /// Its Markdown, in UTF-16 offsets.
    pub range: Range<i32>,
    pub art: Art,
    /// Its Markdown shows: the caret is on its line.
    pub revealed: bool,
    /// Width, height and depth below the baseline, in logical pixels.
    pub size: [f32; 3],
    /// The characters keeping its room (UTF-16 offsets), when it is drawn.
    pub kept: Vec<i32>,
    pub room: Option<crate::live_inline::Room>,
}

/// Live's look, beyond the text: rules, bullets, task boxes and blocks.
#[derive(Clone, Copy)]
pub struct Ink {
    pub text: u32,
    pub accent: u32,
    pub canvas: u32,
    pub outline: u32,
    /// Read's code card colour, behind Live's fenced code.
    pub surface: u32,
    /// The reading line height (Settings), as GTK's Live spaces its lines.
    pub leading: f32,
}

/// Inner padding of Live's code card, as GTK's.
const CARD_TWIPS: i32 = 180;
/// Room between the card and the blocks around it.
const CARD_MARGIN_TWIPS: i32 = 150;

pub struct Projection {
    /// Fenced code blocks drawn on a card, and quotes with GTK's bar.
    cards: Vec<Range<i32>>,
    quotes: Vec<Range<i32>>,
    markers: Vec<Range<i32>>,
    line: Range<i32>,
    line_starts: Vec<i32>,
    end: i32,
    styled: Range<i32>,
    em: u32,
    /// Source mode, as GTK's: Live's styling with every Markdown mark shown
    /// in a faint ink, one font size, nothing hidden.
    source: bool,
    ink: Ink,
    shown: Vec<Shown>,
    /// A bullet's `-` (drawn as a disc off the caret's line) and its depth;
    /// depth 0 for a task item's `-`, hidden with no disc: its box stands in
    /// for the bullet, as in Read.
    bullets: Vec<(i32, u8)>,
    /// A task's `[ ]` or `[x]` (drawn as a box off the caret's line).
    boxes: Vec<(Range<i32>, bool)>,
    /// `---` lines, drawn as a rule off the caret's line; level 2 headings,
    /// underlined as Read's.
    rules: Vec<Range<i32>>,
    heading_rules: Vec<Range<i32>>,
    /// Inline formulas and pictures whose pictures are ready.
    inline: Vec<Placed>,
    /// Source and Split: the text styled and its styled ranges (a span's
    /// style, or None for a grammar wave), so typing restyles only the
    /// stretch it changed.
    text: String,
    styles: Vec<(Range<i32>, Option<LiveStyle>)>,
    /// Fenced code's token colours (`syntax::KINDS` index), as Read's.
    tokens: Vec<(Range<i32>, usize)>,
    faint: Option<u32>,
    /// Pictures inline items near the viewport still wait for.
    missing: Vec<Art>,
}

/// Rule-height lines: one pixel's worth of twips at 96 dpi.
const HAIRLINE_TWIPS: i32 = 15;
/// GTK's quote margins and the gap Read leaves under a level 2 heading.
const QUOTE_TWIPS: i32 = 24 * 15;
/// Read's list indent per level.
const LIST_TWIPS: i32 = 40 * 15;
const HEADING_GAP_TWIPS: i32 = 8 * 15;

impl Projection {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn install(
        edit: HWND,
        text: &str,
        caret: i32,
        top: i32,
        ink: Ink,
        em: u32,
        source: Option<u32>,
        heights: &dyn Fn(&str) -> Option<i32>,
        art: &dyn Fn(&Art) -> Option<Option<([f32; 3], bool)>>,
        previous: Option<&Projection>,
    ) -> Option<Self> {
        let accent = ink.accent;
        let canvas = ink.canvas;
        let ink_text = ink.text;
        let surface = ink.surface;
        // GTK's Live: `size × (line height − 1) − 4` px over a line's
        // natural height (Manrope's is about 1.37 em), as a multiple.
        let spacing = {
            let size = em as f32;
            let natural = size * 1.37;
            let extra = (size * (ink.leading - 1.0) - 4.0).max(0.0);
            ((natural + extra) / natural * 20.0).round() as i32
        };
        let source = source.is_some();
        // GTK's Source palette, shared (smd_document::syntax::source_ink).
        let palette = source.then(|| SourcePalette::new(channels(canvas) < 382, accent));
        let faint = palette.map(|palette| palette.marker);
        let quiet = blend(ink_text, canvas, 55);
        let mut markers = Vec::new();
        let (spans, decorations) = live_layout(text, true);
        let mut bullets = std::collections::HashMap::new();
        let mut callouts = Vec::new();
        let mut rule_bytes = Vec::new();
        let mut heading_bytes = Vec::new();
        for decoration in &decorations {
            match decoration {
                // Rich Edit still holds the source's list markers.
                LiveDecoration::Bullet(range, depth) => {
                    bullets.insert(range.start, *depth);
                }
                LiveDecoration::Callout(range, kind) => callouts.push((range.clone(), kind.clone())),
                LiveDecoration::Rule(range) => rule_bytes.push(range.clone()),
                LiveDecoration::HeadingRule(range) => heading_bytes.push(range.clone()),
                // Drawn from the quote spans (`quotes`), as a card.
                LiveDecoration::Quote(_) => {}
            }
        }
        let offsets = edited_offsets(text);
        let end = offsets[text.len()];
        let line_starts: Vec<i32> = [0]
            .into_iter()
            .chain(
                text.match_indices('\n')
                    .map(|(newline, _)| offsets[newline + 1]),
            )
            .collect();
        let line = caret_line(&line_starts, end, caret);
        // Rich Edit relayouts formatting ranges. Style a bounded band around
        // the viewport so entering Live remains responsive on long notes.
        let top = top.clamp(0, end);
        let start = caret_line(&line_starts, end, top.saturating_sub(900)).start;
        let limit = caret_line(&line_starts, end, top.saturating_add(2400))
            .end
            .min(end);
        let mut styled = start..limit;
        let dpi = GetDpiForWindow(edit).max(96) as i32;
        // The blocks Read draws in place of their lines, as GTK's Live.
        let mut shown = Vec::new();
        let elements = if source { Vec::new() } else { live_elements_html(text) };
        let projected = if source {
            Vec::new()
        } else {
            crate::live_blocks::projected_with(text, &elements, &spans, &decorations)
        };
        let block_bytes: Vec<Range<usize>> = projected.iter().map(|block| block.bytes.clone()).collect();
        if !source {
            for block in projected {
                let range = offsets[block.bytes.start]..offsets[block.bytes.end];
                if range.start >= styled.end || range.end < styled.start {
                    continue;
                }
                let lines: Vec<i32> = line_starts
                    .iter()
                    .copied()
                    .filter(|start| range.start <= *start && *start <= range.end)
                    .collect();
                if lines.is_empty() {
                    continue;
                }
                let revealed = crate::live_blocks::revealed(&range, &line);
                let height = heights(&block.markdown).unwrap_or_else(|| {
                    (crate::live_blocks::estimate(block.kind, block.lines(), em as f32) * dpi as f32 / 96.0)
                        .round() as i32
                });
                shown.push(Shown {
                    markdown: block.markdown,
                    note_byte: block.bytes.start,
                    dedent: block.dedent,
                    lines,
                    end: range.end,
                    at_end: !text[block.bytes.end..].contains('\n'),
                    revealed,
                    height: height.max(1),
                });
                // The whole block is styled and cleared together.
                styled.start = styled.start.min(range.start);
                styled.end = styled.end.max((range.end + 1).min(end));
            }
        }
        let rendered = |at: i32| shown.iter().any(|block| !block.revealed && block.lines[0] <= at && at <= block.end);
        // Inline formulas and pictures, drawn where their pictures are ready.
        let mut inline = Vec::new();
        let mut missing = Vec::new();
        for item in crate::live_inline::inline(text, &elements, &block_bytes, &spans) {
            let range = offsets[item.bytes.start]..offsets[item.bytes.end];
            if !overlaps(&range, &styled) {
                continue;
            }
            let (picture, placeholder) = match art(&item.art) {
                None => {
                    if !missing.contains(&item.art) {
                        missing.push(item.art.clone());
                    }
                    continue;
                }
                Some(None) => continue,
                Some(Some(picture)) => picture,
            };
            let size = if placeholder { picture } else {
                crate::live_inline::size(&item.art, picture, em as f32, item.scale, item.sized)
            };
            let room = crate::live_inline::room(&text[item.bytes.clone()], size, em as f32 * item.scale);
            let kept = room
                .as_ref()
                .map(|room| room.kept.iter().map(|at| range.start + *at as i32).collect())
                .unwrap_or_default();
            inline.push(Placed {
                revealed: crate::live_blocks::revealed(&range, &line),
                range,
                art: item.art,
                size,
                kept,
                room,
            });
        }
        let in_code: Vec<Range<usize>> = spans
            .iter()
            .filter(|span| span.style == LiveStyle::Code)
            .map(|span| span.bytes.clone())
            .collect();
        // Fenced blocks (not inline code, not diagrams drawn as pictures),
        // their trailing line break left off the card.
        let cards: Vec<(Range<i32>, bool)> = if source {
            Vec::new()
        } else {
            in_code
                .iter()
                .filter(|bytes| {
                    let fence = text[(*bytes).clone()].trim_start_matches(' ');
                    fence.starts_with("```") || fence.starts_with("~~~")
                })
                .map(|bytes| {
                    let body = text[bytes.clone()].trim_end_matches(['\n', '\r']);
                    let end = bytes.start + body.len();
                    let closing = body.lines().count() > 1
                        && body.lines().last().is_some_and(|line| {
                            let fence = line.trim_start_matches(' ');
                            fence.starts_with("```") || fence.starts_with("~~~")
                        });
                    (offsets[bytes.start]..offsets[end], closing)
                })
                .filter(|(range, _)| range.start < range.end && !rendered(range.start))
                .collect()
        };
        // Every quote in the styled band gets GTK's bar, not only repainted ones.
        let quote_bars: Vec<Range<i32>> = if source {
            Vec::new()
        } else {
            spans
                .iter()
                .filter(|span| span.style == LiveStyle::Quote)
                .map(|span| offsets[span.bytes.start]..offsets[span.bytes.end])
                .filter(|range| overlaps(range, &styled) && !rendered(range.start))
                .collect()
        };

        let skip: Vec<Range<usize>> = spans
            .iter()
            .filter(|span| matches!(span.style, LiveStyle::Code | LiveStyle::Math | LiveStyle::MathCommand | LiveStyle::Link | LiveStyle::Properties | LiveStyle::Marker))
            .map(|span| span.bytes.clone())
            // GTK leaves the whole front matter unchecked, values included.
            .chain(front_matter(text))
            .collect();
        let grammar = if GRAMMAR.load(std::sync::atomic::Ordering::Relaxed) && english_note(text) {
            grammar_ranges(text, &skip)
                .into_iter()
                .map(|bytes| offsets[bytes.start]..offsets[bytes.end])
                .filter(|range| overlaps(range, &styled))
                .collect()
        } else {
            Vec::new()
        };
        let spelling = spelling_ranges(text, &offsets, &styled, &skip);
        let styles: Vec<(Range<i32>, Option<LiveStyle>)> = if source {
            spans
                .iter()
                .map(|span| (offsets[span.bytes.start]..offsets[span.bytes.end], Some(span.style)))
                .filter(|(range, _)| range.start < styled.end && styled.start < range.end)
                .chain(grammar.iter().map(|range| (range.clone(), None)))
                .chain(spelling.iter().map(|range| (range.clone(), None)))
                .collect()
        } else {
            Vec::new()
        };
        let tokens = code_tokens(text, &spans, &offsets, &styled);
        // Typing in Source or Split restyles only what it changed, when the
        // styling around it is the same as before (shifted by the edit).
        let paint = previous
            .filter(|previous| {
                source
                    && previous.em == em
                    && previous.faint == faint
                    && (previous.ink.text, previous.ink.accent, previous.ink.canvas) == (ink_text, accent, canvas)
            })
            .and_then(|previous| {
                let (prefix, old_end, new_end) = crate::split_sync::edit_window(&previous.text, text);
                let start = offsets[prefix];
                let new_end = offsets[new_end];
                let delta = new_end - (start + previous.text[prefix..old_end].encode_utf16().count() as i32);
                // Whole lines: grammar and marks are per line.
                let first = caret_line(&line_starts, end, start).start;
                let last = caret_line(&line_starts, end, new_end).end.min(end);
                let shifted = |at: i32| if at >= last - delta { at + delta } else { at };
                if shifted(previous.styled.start) != styled.start || shifted(previous.styled.end) != styled.end {
                    return None;
                }
                let todo = crate::split_sync::restyle(&previous.styles, &styles, first..last - delta, first..last)?;
                // An unclosed string recolours the lines below it too.
                let coloured = crate::split_sync::restyle(&previous.tokens, &tokens, first..last - delta, first..last)?;
                let todo = todo.start.min(coloured.start)..todo.end.max(coloured.end);
                Some(todo.start.max(styled.start)..todo.end.min(styled.end))
            })
            .unwrap_or_else(|| styled.clone());
        // What the last pass styled outside this one goes back to plain.
        let leftovers: Vec<Range<i32>> = previous
            .map(|previous| {
                let old = previous.styled.start.min(end)..previous.styled.end.min(end);
                [old.start..old.end.min(styled.start), old.start.max(styled.end)..old.end]
                    .into_iter()
                    .filter(|range| range.start < range.end)
                    .collect()
            })
            .unwrap_or_default();
        let mut dashes = Vec::new();
        let mut boxes = Vec::new();
        let mut quotes = Vec::new();
        let mut lists: Vec<(Range<i32>, u8, bool)> = Vec::new();
        batch(edit, || {
            if let Some(previous) = previous {
                let style = if previous.source { plain(ink_text) } else { normal(ink_text, previous.em) };
                for range in &leftovers {
                    apply(edit, range, style);
                    paragraph(edit, range, spaced_paragraph(if source { SOURCE_TWENTIETHS } else { spacing }));
                }
            }
            if paint.is_empty() {
                return;
            }
            apply(edit, &paint, if source { plain(ink_text) } else { normal(ink_text, em) });
            paragraph(edit, &paint, spaced_paragraph(if source { SOURCE_TWENTIETHS } else { spacing }));
            if !grammar.is_empty() {
                let mut wave = CHARFORMAT2W::default();
                wave.Base.dwMask = CFM_UNDERLINE | CFM_UNDERLINETYPE;
                wave.Base.dwEffects = CFE_UNDERLINE;
                wave.bUnderlineType = 8;
                wave.bUnderlineColor = 2;
                for range in &grammar {
                    if overlaps(range, &paint) {
                        apply(edit, &(range.start.max(paint.start)..range.end.min(paint.end)), wave);
                    }
                }
            }
            if !spelling.is_empty() {
                let mut wave = CHARFORMAT2W::default();
                wave.Base.dwMask = CFM_UNDERLINE | CFM_UNDERLINETYPE;
                wave.Base.dwEffects = CFE_UNDERLINE;
                wave.bUnderlineType = 8;
                wave.bUnderlineColor = 6;
                for range in &spelling {
                    if overlaps(range, &paint) {
                        apply(edit, &(range.start.max(paint.start)..range.end.min(paint.end)), wave);
                    }
                }
            }
            // Maths commands go on after the formula they sit in.
            let mut ordered: Vec<&LiveSpan> = spans.iter().collect();
            if source {
                ordered.sort_by_key(|span| span.style == LiveStyle::MathCommand);
            }
            for span in ordered {
                let start = offsets[span.bytes.start];
                let end = offsets[span.bytes.end];
                if start >= paint.end || end <= paint.start {
                    continue;
                }
                if span.style == LiveStyle::Marker {
                    if let Some(faint) = faint {
                        let mut style = CHARFORMAT2W::default();
                        style.Base.dwMask = CFM_COLOR;
                        style.Base.crTextColor = COLORREF(faint);
                        apply(edit, &(start.max(paint.start)..end.min(paint.end)), style);
                        continue;
                    }
                    if let Some(depth) = bullets.get(&span.bytes.end) {
                        // The `-` keeps its room, drawn over as a disc.
                        if !rendered(start) {
                            dashes.push((start, *depth));
                        }
                        continue;
                    }
                    if rendered(start) {
                        continue;
                    }
                    let mut offset = start;
                    for part in text[span.bytes.clone()].split_inclusive('\n') {
                        let visible = part.trim_end_matches('\n').encode_utf16().count() as i32;
                        let marker = offset..offset + visible;
                        if visible > 0 && overlaps(&marker, &styled) {
                            show_marker(edit, &marker, &line);
                            markers.push(marker);
                        }
                        offset += part.encode_utf16().count() as i32;
                    }
                    continue;
                }
                if span.style == LiveStyle::Quote && !source && !rendered(start) {
                    quotes.push(start..end);
                }
                let accent = if span.style == LiveStyle::CalloutTitle {
                    callouts
                        .iter()
                        .find(|(range, _)| range.contains(&span.bytes.start))
                        .map_or(accent, |(_, kind)| callout_accent(kind, accent, ink_text))
                } else {
                    accent
                };
                let format = match &palette {
                    Some(palette) => source_span(span.style, accent, palette),
                    None => format_span(span.style, accent, em, quiet),
                };
                if let Some(format) = format {
                    apply(
                        edit,
                        &(start.max(paint.start)..end.min(paint.end)),
                        format,
                    );
                }
            }
            if !tokens.is_empty() {
                let dark = channels(canvas) < 382;
                for (range, kind) in &tokens {
                    if !overlaps(range, &paint) {
                        continue;
                    }
                    apply(edit, &(range.start.max(paint.start)..range.end.min(paint.end)), token_format(*kind, dark, quiet));
                }
            }
            if source {
                return;
            }
            for quote in &quotes {
                let mut format = PARAFORMAT2::default();
                format.Base.dwMask = PFM_STARTINDENT | PFM_RIGHTINDENT;
                format.Base.dxStartIndent = QUOTE_TWIPS;
                format.Base.dxRightIndent = QUOTE_TWIPS;
                paragraph(edit, &(quote.start.max(styled.start)..quote.end.min(styled.end)), format);
            }
            // GTK's code card: the text on the card's colour, inset from its
            // edges, the fences quiet; `paint` rounds the card around it.
            for (card, closing) in &cards {
                let range = card.start.max(paint.start)..card.end.min(paint.end);
                if range.start >= range.end {
                    continue;
                }
                let mut back = CHARFORMAT2W::default();
                back.Base.dwMask = CFM_BACKCOLOR;
                back.crBackColor = COLORREF(surface);
                apply(edit, &range, back);
                // Code keeps single spacing, as Read's code block.
                let mut format = PARAFORMAT2::default();
                format.Base.dwMask = PFM_STARTINDENT | PFM_RIGHTINDENT | PFM_LINESPACING;
                format.Base.dxStartIndent = CARD_TWIPS;
                format.Base.dxRightIndent = CARD_TWIPS;
                paragraph(edit, &range, format);
                let mut quiet_fence = CHARFORMAT2W::default();
                quiet_fence.Base.dwMask = CFM_COLOR;
                quiet_fence.Base.crTextColor = COLORREF(blend(ink_text, canvas, 52));
                let first = caret_line(&line_starts, end, card.start);
                let last = caret_line(&line_starts, end, card.end);
                let mut pad = PARAFORMAT2::default();
                pad.Base.dwMask = PFM_SPACEBEFORE;
                pad.dySpaceBefore = CARD_TWIPS * 2 / 3;
                if overlaps(&(first.start..first.end + 1), &paint) {
                    apply(edit, &(first.start..first.end.min(card.end)), quiet_fence);
                    paragraph(edit, &(first.start..first.start), pad);
                    // The margin goes on the paragraph above: Rich Edit paints
                    // a line's background over its own space before.
                    if first.start > 0 {
                        let mut above = PARAFORMAT2::default();
                        above.Base.dwMask = PFM_SPACEAFTER;
                        above.dySpaceAfter = CARD_MARGIN_TWIPS;
                        paragraph(edit, &(first.start - 1..first.start - 1), above);
                    }
                }
                let mut pad = PARAFORMAT2::default();
                pad.Base.dwMask = PFM_SPACEAFTER;
                pad.dySpaceAfter = CARD_TWIPS * 2 / 3;
                if last.start > first.start && overlaps(&(last.start..last.end + 1), &paint) {
                    if *closing {
                        apply(edit, &last, quiet_fence);
                    }
                    paragraph(edit, &(last.start..last.start), pad);
                    if last.end < end {
                        let mut below = PARAFORMAT2::default();
                        below.Base.dwMask = PFM_SPACEBEFORE;
                        below.dySpaceBefore = CARD_MARGIN_TWIPS;
                        paragraph(edit, &(last.end + 1..last.end + 1), below);
                    }
                }
            }
            // GTK's (and Read's) list layout: an item's text starts 40 px per
            // level in, its bullet, number or box in the room before it.
            for span in &spans {
                let LiveStyle::ListItem(depth, _) = span.style else { continue };
                let range = offsets[span.bytes.start]..offsets[span.bytes.end];
                if !overlaps(&range, &paint) || rendered(range.start) {
                    continue;
                }
                let quoted = quotes.iter().any(|quote| overlaps(quote, &range));
                let room = list_room(em, &text[span.bytes.clone()]);
                let mut format = PARAFORMAT2::default();
                format.Base.dwMask = PFM_STARTINDENT;
                format.Base.dxStartIndent = list_indent(depth, quoted, room);
                lists.push((range.clone(), depth, quoted));
                paragraph(edit, &(range.start.max(paint.start)..range.end.min(paint.end)), format);
            }
            for heading in &heading_bytes {
                let at = offsets[heading.start];
                if overlaps(&(at..at + 1), &styled) && !rendered(at) {
                    let mut format = PARAFORMAT2::default();
                    format.Base.dwMask = PFM_SPACEAFTER;
                    format.dySpaceAfter = HEADING_GAP_TWIPS;
                    paragraph(edit, &(at..at), format);
                }
            }
            // Task boxes: `[ ]` on list lines, outside code.
            let mut byte = 0;
            for (index, text_line) in text.split('\n').enumerate() {
                let line_start = line_starts[index];
                let next = byte + text_line.len() + 1;
                if line_start >= styled.end {
                    break;
                }
                if line_start >= styled.start
                    && !rendered(line_start)
                    && !in_code.iter().any(|code| code.start < byte + text_line.len() && byte < code.end)
                {
                    if let Some((bytes, checked)) = crate::live_blocks::task_box(text_line) {
                        let range = offsets[byte + bytes.start]..offsets[byte + bytes.end];
                        boxes.push((range, checked));
                    }
                }
                byte = next;
            }
            // A task's box replaces its bullet: the `-` keeps its room, unpainted.
            for (dash, depth) in dashes.iter_mut() {
                let at = caret_line(&line_starts, end, *dash);
                if boxes.iter().any(|(range, _)| at.start <= range.start && range.start <= at.end && *dash < range.start) {
                    *depth = 0;
                }
            }
            for (dash, _) in &dashes {
                hide_drawn(edit, &(*dash..*dash + 1), &line, canvas, ink_text);
            }
            for (range, _) in &boxes {
                style_box(edit, range, &line, canvas, ink_text, em);
            }
            // Rendered blocks: their text hidden, their first line as tall
            // as Read's picture of them, the rest hairlines.
            for block in shown.iter().filter(|block| !block.revealed) {
                collapse(edit, block, dpi);
            }
            for item in inline.iter().filter(|item| !item.revealed) {
                keep_room(edit, item, canvas);
            }
        })?;
        // Measure where each item's text landed; a marker whose room was a
        // guess (the first of its kind) is corrected once, then remembered.
        if !lists.is_empty() {
            let dpi = GetDpiForWindow(edit).max(96) as i32;
            let mut fixes = Vec::new();
            for (range, depth, quoted) in &lists {
                let line = caret_line(&line_starts, end, range.start);
                let source_line = text_at(text, &offsets, line.clone());
                let marker = list_marker(&source_line);
                let text_start = line.start + marker.encode_utf16().count() as i32;
                if text_start >= line.end {
                    continue;
                }
                let room_px = position(edit, text_start).x - position(edit, line.start).x;
                // Measured on screen, at the editor's zoom.
                let room = twips_for(room_px, dpi, zoom(edit));
                let key = list_key(&marker);
                let known = ROOMS.with(|rooms| rooms.borrow().get(&(em, key.clone())).copied());
                if known.is_none_or(|known| (known - room).abs() > 15) {
                    ROOMS.with(|rooms| rooms.borrow_mut().insert((em, key), room));
                    fixes.push((range.clone(), list_indent(*depth, *quoted, room)));
                }
            }
            if !fixes.is_empty() {
                batch(edit, || {
                    for (range, indent) in &fixes {
                        let mut format = PARAFORMAT2::default();
                        format.Base.dwMask = PFM_STARTINDENT;
                        format.Base.dxStartIndent = *indent;
                        paragraph(edit, range, format);
                    }
                })?;
            }
        }
        // A drawn item's marks stay hidden until it is revealed as a whole.
        markers.retain(|marker| !inline.iter().any(|item| !item.revealed && item.room.is_some() && overlaps(marker, &item.range)));
        let rules = rule_bytes
            .iter()
            .map(|range| offsets[range.start]..offsets[range.end])
            .filter(|range| overlaps(&(range.start..range.end + 1), &styled) && !rendered(range.start))
            .collect();
        let heading_rules = heading_bytes
            .iter()
            .map(|range| offsets[range.start]..offsets[range.end])
            .filter(|range| overlaps(&(range.start..range.end + 1), &styled) && !rendered(range.start))
            .collect();
        Some(Self {
            cards: cards.into_iter().map(|(range, _)| range).collect(),
            quotes: quote_bars,
            markers,
            line,
            line_starts,
            end,
            styled,
            em,
            source,
            ink,
            shown,
            bullets: dashes,
            boxes,
            rules,
            heading_rules,
            inline,
            missing,
            text: if source { text.to_owned() } else { String::new() },
            styles,
            tokens,
            faint,
        })
    }

    /// Pictures inline items wait for.
    pub fn missing(&self) -> Vec<Art> {
        self.missing.clone()
    }

    pub fn viewport_changed(&self, top: i32) -> bool {
        top < self.styled.start || (self.styled.end < self.end && top + 800 >= self.styled.end)
    }

    /// The caret moved. True when a rendered block must show its Markdown
    /// or go back to rendered: the caller installs Live again.
    pub unsafe fn follow(&mut self, edit: HWND, caret: i32) -> bool {
        if self.source {
            return false;
        }
        let line = caret_line(&self.line_starts, self.end, caret);
        if line == self.line {
            return false;
        }
        if self
            .shown
            .iter()
            .any(|block| block.revealed != crate::live_blocks::revealed(&block.range(), &line))
            || self
                .inline
                .iter()
                .any(|item| item.room.is_some() && item.revealed != crate::live_blocks::revealed(&item.range, &line))
        {
            return true;
        }
        let (canvas, text) = (self.ink.canvas, self.ink.text);
        let near = |range: &Range<i32>| overlaps(range, &self.line) || overlaps(range, &line);
        if batch(edit, || {
            for marker in self.markers.iter().filter(|marker| near(marker)) {
                show_marker(edit, marker, &line);
            }
            for (dash, _) in self.bullets.iter().filter(|(dash, _)| near(&(*dash..*dash + 1))) {
                hide_drawn(edit, &(*dash..*dash + 1), &line, canvas, text);
            }
            for (range, _) in self.boxes.iter().filter(|(range, _)| near(range)) {
                style_box(edit, range, &line, canvas, text, self.em);
            }
        })
        .is_some()
        {
            self.line = line;
        }
        false
    }

    pub unsafe fn clear(&self, edit: HWND, ink: u32) {
        let style = if self.source { plain(ink) } else { normal(ink, self.em) };
        batch(edit, || {
            apply(edit, &self.styled, style);
            paragraph(edit, &self.styled, reset_paragraph());
        });
    }

    /// Rendered blocks (not showing their Markdown), in order.
    pub fn rendered(&self) -> impl Iterator<Item = &Shown> {
        self.shown.iter().filter(|block| !block.revealed)
    }

    pub fn shown_mut(&mut self, first_line: i32) -> Option<&mut Shown> {
        self.shown.iter_mut().find(|block| block.lines[0] == first_line)
    }

    /// The task box at `character` drawn off the caret's line: its range and
    /// whether it is ticked.
    pub fn box_at(&self, character: i32) -> Option<(Range<i32>, bool)> {
        self.boxes
            .iter()
            .find(|(range, _)| range.start <= character && character <= range.end && !overlaps(range, &self.line))
            .cloned()
    }

    /// Draw what Rich Edit cannot: rules, bullets and task boxes, over a
    /// fresh paint of the editor.
    pub unsafe fn paint(&self, edit: HWND, art: &mut crate::live_art::LiveArt) {
        if self.source {
            return;
        }
        let mut client = RECT::default();
        GetClientRect(edit, &mut client);
        let page = drawn_rect(edit);
        let first = character_at(edit, page.left, client.top);
        let last = character_at(edit, page.right, client.bottom).saturating_add(1);
        let visible = |at: i32| first <= at && at <= last;
        let dpi = GetDpiForWindow(edit).max(96) as i32;
        let em = (self.em as i32 * dpi / 96).max(8);
        let line_height = |at: i32| -> (i32, i32) {
            let top = position(edit, at).y;
            let line = SendMessageW(edit, EM_EXLINEFROMCHAR, 0, at as isize);
            let next = SendMessageW(edit, EM_LINEINDEX, (line + 1) as usize, 0);
            let height = if next > at as isize {
                position(edit, next as i32).y - top
            } else {
                0
            };
            (top, if height > 0 { height } else { em * 4 / 3 })
        };
        let dc = GetDC(edit);
        let pixel = (dpi / 96).max(1);
        // A body line's own height, without the spacing Live adds below it.
        let text_height = em * 137 / 100;
        // GTK's code cards: Rich Edit drew the text on the card's colour;
        // the rest of the card is the page's colour, recoloured here inside
        // a rounded rectangle, so text, selection and caret stay untouched.
        // A line's reported top includes its space before and its height
        // the space after: the card's padding, inside it.
        HideCaret(edit);
        for card in self.cards.iter().filter(|card| card.start <= last && card.end >= first) {
            let top = line_height(card.start).0;
            let (last_top, last_height) = line_height((card.end - 1).max(card.start));
            let bottom = last_top + last_height;
            let rect = RECT { left: page.left, top, right: page.right, bottom };
            round_card(dc, rect, client, 12 * dpi / 96, self.ink.canvas, self.ink.surface, blend(self.ink.text, self.ink.canvas, 12));
        }
        // A plain quote: Read's quiet card (the muted tone at 5%, a 30%
        // hairline, a 50% bar inset 12 px), reaching a little past its text.
        for quote in self.quotes.iter().filter(|quote| quote.start <= last && quote.end >= first) {
            let reach = 6 * dpi / 96;
            let top = line_height(quote.start).0 - reach;
            let (last_top, last_height) = line_height((quote.end - 1).max(quote.start));
            let bottom = last_top + last_height + reach;
            let rect = RECT { left: page.left, top, right: page.right, bottom };
            round_card(dc, rect, client, 14 * dpi / 96, self.ink.canvas, blend(self.ink.text, self.ink.canvas, 4), blend(self.ink.text, self.ink.canvas, 22));
            let inset = 12 * dpi / 96;
            if bottom - top > 2 * inset {
                let width = (4 * dpi / 96).max(2);
                let brush = CreateSolidBrush(blend(self.ink.text, self.ink.canvas, 36));
                let pen = CreatePen(PS_NULL, 0, 0);
                let old_brush = SelectObject(dc, brush as _);
                let old_pen = SelectObject(dc, pen as _);
                RoundRect(dc, page.left, top + inset, page.left + width + 1, bottom - inset + 1, width, width);
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                DeleteObject(brush as _);
                DeleteObject(pen as _);
            }
        }
        ShowCaret(edit);
        for rule in self.rules.iter().filter(|rule| visible(rule.end) && !overlaps(&(rule.start..rule.end + 1), &self.line)) {
            let (top, height) = line_height(rule.end);
            fill(dc, page.left, top + height / 2, page.right, top + height / 2 + pixel, blend(self.ink.text, self.ink.canvas, 72));
        }
        for heading in self.heading_rules.iter().filter(|heading| visible(heading.end)) {
            let (top, height) = line_height(heading.end);
            let gap = HEADING_GAP_TWIPS * dpi / 1440;
            let y = top + height - gap / 2;
            fill(dc, page.left, y, page.right, y + pixel, self.ink.outline);
        }
        let brush_pen = |color: u32| (CreateSolidBrush(color), CreatePen(PS_SOLID, (dpi * 3 / 192).max(1), color));
        for (dash, depth) in self.bullets.iter().filter(|(dash, depth)| *depth > 0 && visible(*dash) && !(self.line.start..self.line.end).contains(dash)) {
            let at = position(edit, *dash);
            let after = position(edit, dash + 1);
            let width = if after.y == at.y && after.x > at.x { after.x - at.x } else { em / 2 };
            // Live's line spacing goes below the text: centre on the text.
            let (top, height) = line_height(*dash);
            let height = height.min(text_height);
            let size = (em * 39 / 100).max(4);
            let (cx, cy) = (at.x + width / 2, top + height * 53 / 100);
            let color = blend(self.ink.text, self.ink.canvas, 80);
            let (brush, pen) = brush_pen(color);
            let old_pen = SelectObject(dc, pen as _);
            let old_brush = SelectObject(dc, if *depth == 2 { GetStockObject(NULL_BRUSH) } else { brush as _ });
            let (left, top) = (cx - size / 2, cy - size / 2);
            if *depth >= 3 {
                Rectangle(dc, left, top, left + size, top + size);
            } else {
                Ellipse(dc, left, top, left + size, top + size);
            }
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(brush as _);
            DeleteObject(pen as _);
        }
        for (range, checked) in self.boxes.iter().filter(|(range, _)| visible(range.start) && !overlaps(range, &self.line)) {
            let start = position(edit, range.start);
            let after = position(edit, range.end);
            let width = if after.y == start.y && after.x > start.x { after.x - start.x } else { em };
            let (top, height) = line_height(range.start);
            let height = height.min(text_height);
            let size = (em * 92 / 100).min(height * 85 / 100).max(8);
            let left = start.x + (width - size) / 2;
            let top = top + (height - size) * 55 / 100;
            let radius = size * 2 / 7;
            let (fill_color, edge) = if *checked {
                (self.ink.accent, self.ink.accent)
            } else {
                (self.ink.canvas, blend(self.ink.text, self.ink.canvas, 62))
            };
            let (brush, pen) = brush_pen(edge);
            let inner = CreateSolidBrush(fill_color);
            let old_pen = SelectObject(dc, pen as _);
            let old_brush = SelectObject(dc, inner as _);
            RoundRect(dc, left, top, left + size, top + size, radius, radius);
            if *checked {
                let tick = CreatePen(PS_SOLID, (size / 8).max(2), self.ink.canvas);
                SelectObject(dc, tick as _);
                let mut points = [
                    POINT { x: left + size * 26 / 100, y: top + size * 52 / 100 },
                    POINT { x: left + size * 43 / 100, y: top + size * 69 / 100 },
                    POINT { x: left + size * 75 / 100, y: top + size * 34 / 100 },
                ];
                Polyline(dc, points.as_mut_ptr(), 3);
                SelectObject(dc, pen as _);
                DeleteObject(tick as _);
            }
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(brush as _);
            DeleteObject(inner as _);
            DeleteObject(pen as _);
        }
        // Inline formulas and pictures over the room their Markdown keeps:
        // left at the first kept character, on the line's baseline.
        let drawn: Vec<&Placed> = self
            .inline
            .iter()
            .filter(|item| !item.revealed && item.kept.len() >= 3 && visible(item.range.start))
            .collect();
        if !drawn.is_empty() {
            if let Some(doc) = document(edit) {
                // The room kept for each is in the text's units, which the
                // editor's own zoom (EM_SETZOOM) scales: the picture follows it.
                let scale = dpi as f32 / 96.0 * zoom(edit);
                for item in drawn {
                    let (Some(left), Some(base)) = (point(&doc, item.kept[0]), point(&doc, item.kept[1])) else {
                        continue;
                    };
                    let [width, height, descent] = item.size.map(|value| value * scale);
                    let (width, height) = (width.round() as i32, height.round() as i32);
                    let top = base.y - (height as f32 - descent).round() as i32;
                    art.paint(dc, &item.art, left.x, top, width, height);
                }
            }
        }
        ReleaseDC(edit, dc);
    }
}

/// A character's left edge on its line's baseline, in client pixels.
unsafe fn point(doc: &ITextDocument, at: i32) -> Option<POINT> {
    // tomStart | TA_BASELINE | tomClientCoord | tomAllowOffClient
    let range = doc.Range(at, at + 1).ok()?;
    let mut point = POINT::default();
    range
        .GetPoint(tomConstants(32 | 24 | 256 | 512), &mut point.x, &mut point.y)
        .ok()?;
    Some(point)
}

/// Keep an inline item's room (see `live_inline::room`): its Markdown
/// hidden but for a few characters in the page's colour, sized to the
/// picture's width, the first raised and the last lowered to its height.
unsafe fn keep_room(edit: HWND, item: &Placed, canvas: u32) {
    let Some(room) = item.room.as_ref() else { return };
    // Kept characters first, then the gaps between them: Rich Edit moves a
    // selection out of hidden text, so nothing is selected inside it.
    let last = item.kept.len() - 1;
    for (index, at) in item.kept.iter().enumerate() {
        let mut style = CHARFORMAT2W::default();
        style.Base.dwMask = CFM_HIDDEN | CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_COLOR | CFM_OFFSET;
        style.Base.crTextColor = COLORREF(canvas);
        face(&mut style, "JetBrains Mono");
        size(&mut style, ((room.size * 15.0).round() as i32).max(1));
        style.Base.yOffset = if index == 0 {
            (room.rise * 15.0).round() as i32
        } else if index == last {
            -(room.drop * 15.0).round() as i32
        } else {
            0
        };
        apply(edit, &(*at..*at + 1), style);
    }
    let mut hide = CHARFORMAT2W::default();
    hide.Base.dwMask = CFM_HIDDEN;
    hide.Base.dwEffects = CFE_HIDDEN;
    let mut from = item.range.start;
    for at in item.kept.iter().copied().chain([item.range.end]) {
        if at > from {
            apply(edit, &(from..at), hide);
        }
        from = at + 1;
    }
}

/// Make room for a rendered block (see `live_blocks::plan`): its text
/// hidden, the first line `block.height` pixels tall, the rest hairlines.
unsafe fn collapse(edit: HWND, block: &Shown, dpi: i32) {
    let mut hide = CHARFORMAT2W::default();
    hide.Base.dwMask = CFM_HIDDEN;
    hide.Base.dwEffects = CFE_HIDDEN;
    let ends = block.line_ends();
    let plan = crate::live_blocks::plan(block.lines.len(), block.at_end);
    let zoom = zoom(edit);
    for ((start, end), kind) in block.lines.iter().zip(&ends).zip(plan) {
        apply(edit, &(*start..*end), hide);
        let twips = match kind {
            crate::live_blocks::Line::Reserved => twips_for(block.height, dpi, zoom),
            crate::live_blocks::Line::Hairline => (HAIRLINE_TWIPS * 96 / dpi).max(1),
            crate::live_blocks::Line::Normal => continue,
        };
        paragraph(edit, &(*start..*start), exact(twips));
    }
}

/// Rich Edit's zoom (EM_SETZOOM) as a factor: 1.0 when unset.
pub unsafe fn zoom(edit: HWND) -> f32 {
    let (mut numerator, mut denominator) = (0i32, 0i32);
    SendMessageW(edit, WM_USER + 224, (&mut numerator as *mut i32) as usize, (&mut denominator as *mut i32) as isize);
    if numerator > 0 && denominator > 0 { numerator as f32 / denominator as f32 } else { 1.0 }
}

/// Pixels on screen as twips Rich Edit will draw that tall at its zoom.
fn twips_for(px: i32, dpi: i32, zoom: f32) -> i32 {
    (px as f32 * 1440.0 / dpi as f32 / zoom).round() as i32
}

/// The text's rectangle as drawn: EM_GETRECT gives the insets as set, and
/// Rich Edit draws them scaled by its zoom.
pub unsafe fn drawn_rect(edit: HWND) -> RECT {
    let mut rect = RECT::default();
    SendMessageW(edit, EM_GETRECT, 0, (&mut rect as *mut RECT) as isize);
    let zoom = zoom(edit);
    if (zoom - 1.0).abs() > 0.001 {
        let mut client = RECT::default();
        GetClientRect(edit, &mut client);
        let inset = |value: i32| (value as f32 * zoom).round() as i32;
        rect.left = inset(rect.left);
        rect.top = inset(rect.top);
        rect.right = client.right - inset(client.right - rect.right);
    }
    rect
}

/// A rendered block's first line, made `height` pixels tall.
pub unsafe fn reserve(edit: HWND, block: &Shown) {
    let dpi = GetDpiForWindow(edit).max(96) as i32;
    let at = block.lines[0];
    let twips = twips_for(block.height, dpi, zoom(edit));
    batch(edit, || paragraph(edit, &(at..at), exact(twips)));
}

fn exact(twips: i32) -> PARAFORMAT2 {
    let mut format = PARAFORMAT2::default();
    format.Base.dwMask = PFM_LINESPACING;
    format.bLineSpacingRule = 4;
    format.dyLineSpacing = twips.max(1);
    format
}

thread_local! {
    /// Measured room of each list marker (`-`, `1.`, `- [ ]`) by text size, in twips.
    static ROOMS: std::cell::RefCell<std::collections::HashMap<(u32, String), i32>> = Default::default();
}

/// A list line's marker: indentation, quote marks, bullet or number, task box.
fn list_marker(line: &str) -> String {
    static PREFIX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let prefix = PREFIX.get_or_init(|| {
        regex::Regex::new(r"^[ \t]*(?:>[ \t]?)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?").unwrap()
    });
    prefix.find(line).map_or(String::new(), |found| line[..found.end()].to_owned())
}

/// What decides a marker's width: its kind and digits, not its indentation.
fn list_key(marker: &str) -> String {
    marker.trim_start_matches([' ', '\t', '>']).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The room a list line's marker takes, remembered or guessed (in twips).
fn list_room(em: u32, item: &str) -> i32 {
    let line = item.lines().next().unwrap_or("");
    let marker = list_marker(line);
    let key = list_key(&marker);
    ROOMS.with(|rooms| rooms.borrow().get(&(em, key.clone())).copied()).unwrap_or_else(|| {
        // About 0.6 em a character until measured.
        (marker.trim_start_matches([' ', '\t', '>']).chars().count() as i32 * em as i32 * 9).max(0)
    })
}

/// Read's 40 px a level, less the marker's room.
fn list_indent(depth: u8, quoted: bool, room: i32) -> i32 {
    (LIST_TWIPS * i32::from(depth.clamp(1, 6)) + if quoted { QUOTE_TWIPS } else { 0 } - room).max(0)
}

/// The note text of the UTF-16 `range` (one line).
fn text_at(text: &str, offsets: &[i32], range: Range<i32>) -> String {
    let start = offsets.partition_point(|&at| at < range.start);
    let end = offsets.partition_point(|&at| at < range.end);
    text.get(start.min(text.len())..end.min(text.len())).unwrap_or("").to_owned()
}

/// Source's line pitch: Rich Edit's single mono line is about 1.27 em; GTK's
/// Source is Pango's 1.3 em plus 0.3 em above (1.6 em), so 1.25 lines.
const SOURCE_TWENTIETHS: i32 = 25;

/// Live's reset: `twentieths` of a line apart, as GTK's spacing.
fn spaced_paragraph(twentieths: i32) -> PARAFORMAT2 {
    let mut format = reset_paragraph();
    format.bLineSpacingRule = 5;
    format.dyLineSpacing = twentieths.max(20);
    format
}

fn reset_paragraph() -> PARAFORMAT2 {
    let mut format = PARAFORMAT2::default();
    format.Base.dwMask = PFM_LINESPACING | PFM_STARTINDENT | PFM_RIGHTINDENT | PFM_SPACEAFTER | PFM_SPACEBEFORE;
    format
}

unsafe fn paragraph(edit: HWND, range: &Range<i32>, mut format: PARAFORMAT2) {
    format.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
    SendMessageW(edit, EM_SETSEL, range.start as usize, range.end as isize);
    SendMessageW(edit, EM_SETPARAFORMAT, 0, (&format as *const PARAFORMAT2) as isize);
}

/// A drawn mark's own characters: in the page's colour (keeping their
/// room) off the caret's line, in the text's on it.
/// A task's `[ ]`/`[x]`: hidden under its drawn box off the caret's line.
/// `[x]` is wider than `[ ]` in the body font, which moved a ticked box
/// (and its text) right, so off the caret's line the middle is a half-size
/// mono cell, the same for both; on the caret's line it reads as typed.
unsafe fn style_box(edit: HWND, range: &Range<i32>, active: &Range<i32>, canvas: u32, text: u32, em: u32) {
    hide_drawn(edit, range, active, canvas, text);
    if range.end - range.start == 3 {
        let mut even = CHARFORMAT2W::default();
        if overlaps(range, active) {
            face(&mut even, crate::fonts::body());
            size(&mut even, (em * 15) as i32);
        } else {
            face(&mut even, "JetBrains Mono");
            size(&mut even, (em * 15 / 2) as i32);
        }
        apply(edit, &(range.start + 1..range.start + 2), even);
    }
}

unsafe fn hide_drawn(edit: HWND, range: &Range<i32>, active: &Range<i32>, canvas: u32, text: u32) {
    let mut style = CHARFORMAT2W::default();
    style.Base.dwMask = CFM_COLOR;
    style.Base.crTextColor = COLORREF(if overlaps(range, active) { text } else { canvas });
    apply(edit, range, style);
}

pub unsafe fn position(edit: HWND, character: i32) -> POINT {
    let mut point = POINT::default();
    SendMessageW(edit, EM_POSFROMCHAR, (&mut point as *mut POINT) as usize, character as isize);
    point
}

pub unsafe fn character_at(edit: HWND, x: i32, y: i32) -> i32 {
    let point = POINT { x, y };
    SendMessageW(edit, EM_CHARFROMPOS, 0, (&point as *const POINT) as isize) as i32
}

unsafe fn fill(dc: HDC, left: i32, top: i32, right: i32, bottom: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &RECT { left, top, right, bottom }, brush);
    DeleteObject(brush as _);
}

/// `a` mixed with `b`: `percent` of `a`.
pub fn blend(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        let x = (a >> shift) & 255;
        let y = (b >> shift) & 255;
        ((x * percent + y * (100 - percent)) / 100) << shift
    };
    channel(0) | channel(8) | channel(16)
}

fn normal(ink: u32, em: u32) -> CHARFORMAT2W {
    let mut style = CHARFORMAT2W::default();
    style.Base.dwMask = CFM_HIDDEN | CFM_BOLD | CFM_ITALIC | CFM_STRIKEOUT | CFM_UNDERLINE | CFM_UNDERLINETYPE;
    style.Base.dwMask |= CFM_COLOR | CFM_OFFSET | CFM_BACKCOLOR;
    style.Base.dwEffects |= CFE_AUTOBACKCOLOR;
    style.Base.crTextColor = COLORREF(ink);
    size(&mut style, (em * 15) as i32);
    face(&mut style, crate::fonts::body());
    style
}

/// Source's reset: effects and colour only, keeping Source's own font and size.
// Source folding owns CFM_HIDDEN, including across syntax refreshes.
fn plain(ink: u32) -> CHARFORMAT2W {
    let mut style = CHARFORMAT2W::default();
    style.Base.dwMask = CFM_BOLD | CFM_ITALIC | CFM_STRIKEOUT | CFM_UNDERLINE | CFM_UNDERLINETYPE | CFM_COLOR | CFM_OFFSET | CFM_BACKCOLOR;
    style.Base.dwEffects = CFE_AUTOBACKCOLOR;
    style.Base.crTextColor = COLORREF(ink);
    style
}

/// GTK's Source colours as COLORREFs.
#[derive(Clone, Copy)]
struct SourcePalette {
    heading: u32,
    marker: u32,
    link: u32,
    code: u32,
    math: u32,
    command: u32,
}

impl SourcePalette {
    fn new(dark: bool, accent: u32) -> Self {
        let ink = smd_document::syntax::source_ink(dark);
        let colorref = |hex: &str| {
            let [r, g, b] = smd_document::syntax::rgb(hex);
            u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
        };
        Self {
            heading: ink.heading.map_or(accent, colorref),
            marker: colorref(ink.marker),
            link: colorref(ink.link),
            code: colorref(ink.code),
            math: colorref(ink.math),
            command: colorref(ink.command),
        }
    }
}

/// Source's colouring: weight, slant and GTK's palette, never another face
/// or size, so the text stays on the editor's grid while typing.
fn source_span(kind: LiveStyle, accent: u32, palette: &SourcePalette) -> Option<CHARFORMAT2W> {
    let mut style = CHARFORMAT2W::default();
    let colour = |style: &mut CHARFORMAT2W, value: u32| {
        style.Base.dwMask |= CFM_COLOR;
        style.Base.crTextColor = COLORREF(value);
    };
    match kind {
        LiveStyle::Heading(_) => {
            style.Base.dwMask = CFM_BOLD;
            style.Base.dwEffects = CFE_BOLD;
            colour(&mut style, palette.heading);
        }
        LiveStyle::CalloutTitle => {
            style.Base.dwMask = CFM_BOLD;
            style.Base.dwEffects = CFE_BOLD;
            colour(&mut style, accent);
        }
        LiveStyle::Code => colour(&mut style, palette.code),
        LiveStyle::Properties => colour(&mut style, palette.marker),
        LiveStyle::Bold => {
            style.Base.dwMask = CFM_BOLD;
            style.Base.dwEffects = CFE_BOLD;
        }
        LiveStyle::Italic => {
            style.Base.dwMask = CFM_ITALIC;
            style.Base.dwEffects = CFE_ITALIC;
        }
        LiveStyle::Strike => {
            style.Base.dwMask = CFM_STRIKEOUT;
            style.Base.dwEffects = CFE_STRIKEOUT;
        }
        LiveStyle::Math => colour(&mut style, palette.math),
        LiveStyle::MathCommand => colour(&mut style, palette.command),
        LiveStyle::Link => {
            style.Base.dwMask = CFM_UNDERLINE;
            style.Base.dwEffects = CFE_UNDERLINE;
            colour(&mut style, palette.link);
        }
        _ => return None,
    }
    Some(style)
}

fn format_span(kind: LiveStyle, accent: u32, em: u32, quiet: u32) -> Option<CHARFORMAT2W> {
    let mut style = CHARFORMAT2W::default();
    match kind {
        // GTK's properties: smaller, monospaced and quiet, as Read's card.
        LiveStyle::Properties => {
            face(&mut style, "JetBrains Mono");
            size(&mut style, (0.8 * em as f32 * 15.0).round() as i32);
            style.Base.dwMask |= CFM_COLOR;
            style.Base.crTextColor = COLORREF(quiet);
        }
        LiveStyle::Heading(level) => {
            let index = usize::from(level.saturating_sub(1).min(5));
            strong_face(
                &mut style,
                if index == 0 {
                    "Super MD Manrope 800"
                } else {
                    "Super MD Manrope 700"
                },
            );
            size(
                &mut style,
                ([2.0, 1.5, 1.17, 1.0, 0.83, 0.67][index] * em as f32 * 15.0).round() as i32,
            );
        }
        LiveStyle::Bold => strong_face(&mut style, "Super MD Manrope 700"),
        LiveStyle::CalloutTitle => {
            strong_face(&mut style, "Super MD Manrope 800");
            size(&mut style, (0.89 * em as f32 * 15.0).round() as i32);
            style.Base.dwMask |= CFM_COLOR;
            style.Base.crTextColor = COLORREF(accent);
        }
        LiveStyle::Italic => {
            style.Base.dwMask = CFM_ITALIC;
            style.Base.dwEffects = CFE_ITALIC;
        }
        LiveStyle::Strike => {
            style.Base.dwMask = CFM_STRIKEOUT;
            style.Base.dwEffects = CFE_STRIKEOUT;
        }
        LiveStyle::Code | LiveStyle::Math | LiveStyle::MathCommand => {
            face(&mut style, "JetBrains Mono")
        }
        // The accent, underlined, as Read and every platform's Live.
        LiveStyle::Link => {
            style.Base.dwMask = CFM_UNDERLINE | CFM_COLOR;
            style.Base.dwEffects = CFE_UNDERLINE;
            style.Base.crTextColor = COLORREF(accent);
        }
        LiveStyle::Blank => size(&mut style, 140),
        _ => return None,
    }
    Some(style)
}

fn callout_accent(kind: &str, fallback: u32, ink: u32) -> u32 {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
    let channels = |rgb: u32| (rgb & 255) + ((rgb >> 8) & 255) + ((rgb >> 16) & 255);
    let channel = |shift: u32| ((fallback >> shift) & 255_u32) as f32 / 255.0;
    let accent = crate::callout::accent(
        kind,
        channels(ink) < 382,
        D2D1_COLOR_F {
            r: channel(0),
            g: channel(8),
            b: channel(16),
            a: 1.0,
        },
    );
    let scaled = |value: f32| (value * 255.0).round() as u32;
    scaled(accent.r) | scaled(accent.g) << 8 | scaled(accent.b) << 16
}

fn size(style: &mut CHARFORMAT2W, twips: i32) {
    style.Base.dwMask |= CFM_SIZE;
    style.Base.yHeight = twips;
}

/// A bold Manrope cut, or the imported reading font in bold.
fn strong_face(style: &mut CHARFORMAT2W, manrope: &str) {
    match crate::fonts::custom() {
        Some((family, _, _)) => {
            face(style, family);
            style.Base.dwMask |= CFM_BOLD;
            style.Base.dwEffects |= CFE_BOLD;
        }
        None => face(style, manrope),
    }
}

fn face(style: &mut CHARFORMAT2W, name: &str) {
    style.Base.dwMask |= CFM_FACE;
    for (dest, src) in style.Base.szFaceName.iter_mut().zip(name.encode_utf16()) {
        *dest = src;
    }
}

unsafe fn apply(edit: HWND, range: &Range<i32>, mut style: CHARFORMAT2W) {
    if range.is_empty() {
        return;
    }
    style.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    SendMessageW(edit, EM_SETSEL, range.start as usize, range.end as isize);
    SendMessageW(
        edit,
        EM_SETCHARFORMAT,
        SCF_SELECTION as usize,
        (&style as *const CHARFORMAT2W) as isize,
    );
}

unsafe fn document(edit: HWND) -> Option<ITextDocument> {
    let mut raw: *mut c_void = null_mut();
    SendMessageW(
        edit,
        EM_GETOLEINTERFACE,
        0,
        (&mut raw as *mut *mut c_void) as isize,
    );
    if raw.is_null() {
        return None;
    }
    IUnknown::from_raw(raw).cast().ok()
}

unsafe fn batch(edit: HWND, changes: impl FnOnce()) -> Option<()> {
    let doc = document(edit)?;
    doc.Undo(tomSuspend.0).ok()?;
    let mut start = 0u32;
    let mut end = 0u32;
    let mut scroll = POINT::default();
    SendMessageW(
        edit,
        EM_GETSEL,
        (&mut start as *mut u32) as usize,
        (&mut end as *mut u32) as isize,
    );
    SendMessageW(
        edit,
        EM_GETSCROLLPOS,
        0,
        (&mut scroll as *mut POINT) as isize,
    );
    SendMessageW(edit, WM_SETREDRAW, 0, 0);
    let frozen = doc.Freeze().is_ok();
    changes();
    SendMessageW(edit, EM_SETSEL, start as usize, end as isize);
    if frozen {
        let _ = doc.Unfreeze();
    }
    SendMessageW(edit, EM_SETSCROLLPOS, 0, (&scroll as *const POINT) as isize);
    SendMessageW(edit, WM_SETREDRAW, 1, 0);
    let _ = doc.Undo(tomResume.0);
    InvalidateRect(edit, std::ptr::null(), 0);
    Some(())
}

unsafe fn show_marker(edit: HWND, marker: &Range<i32>, active: &Range<i32>) {
    let mut style = CHARFORMAT2W::default();
    style.Base.dwMask = CFM_HIDDEN;
    if !overlaps(marker, active) {
        style.Base.dwEffects = CFE_HIDDEN;
    }
    apply(edit, marker, style);
}

fn overlaps(a: &Range<i32>, b: &Range<i32>) -> bool {
    a.start < b.end && b.start < a.end
}

/// GTK's fenced-code colouring: each fenced block in the styled band, its
/// body tokenized by the fence's language (UTF-16 ranges, `KINDS` index).
fn code_tokens(text: &str, spans: &[LiveSpan], offsets: &[i32], styled: &Range<i32>) -> Vec<(Range<i32>, usize)> {
    let mut tokens = Vec::new();
    for span in spans.iter().filter(|span| span.style == LiveStyle::Code) {
        let Some(block) = text.get(span.bytes.clone()) else { continue };
        let fence = block.trim_start_matches(' ');
        if !(fence.starts_with("```") || fence.starts_with("~~~")) {
            continue;
        }
        let Some(first) = block.find('\n') else { continue };
        let body_start = span.bytes.start + first + 1;
        let trimmed = block.trim_end_matches(['\r', '\n']);
        let mut body_end = span.bytes.start + trimmed.len();
        if let Some(at) = trimmed.rfind('\n').filter(|at| *at >= first) {
            let last = trimmed[at + 1..].trim_start_matches(' ');
            if at > first && (last.starts_with("```") || last.starts_with("~~~")) {
                body_end = span.bytes.start + at;
            }
        }
        if body_start >= body_end || body_end - body_start > 200_000 {
            continue;
        }
        if offsets[body_end] <= styled.start || offsets[body_start] >= styled.end {
            continue;
        }
        let language = block[..first]
            .trim_start_matches([' ', '`', '~'])
            .split(|c: char| c.is_whitespace() || c == '{')
            .next()
            .unwrap_or_default();
        let body = &text[body_start..body_end];
        let found = crate::syntax::spans(language, body);
        if found.is_empty() {
            continue;
        }
        // syntax::spans counts chars; Rich Edit counts UTF-16 units.
        let bytes: Vec<usize> = body.char_indices().map(|(at, _)| at).chain([body.len()]).collect();
        for (from, to, kind) in found {
            let Some(index) = crate::syntax::KINDS.iter().position(|known| *known == kind) else { continue };
            let (Some(from), Some(to)) = (bytes.get(from), bytes.get(to)) else { continue };
            tokens.push((offsets[body_start + from]..offsets[body_start + to], index));
        }
    }
    tokens
}

/// Read's colours for a token kind; comments quiet and italic, as GTK's.
fn token_format(kind: usize, dark: bool, quiet: u32) -> CHARFORMAT2W {
    let mut style = CHARFORMAT2W::default();
    style.Base.dwMask = CFM_COLOR;
    let kind = crate::syntax::KINDS[kind];
    if kind == crate::syntax::Kind::Comment {
        style.Base.dwMask |= CFM_ITALIC;
        style.Base.dwEffects = CFE_ITALIC;
        style.Base.crTextColor = COLORREF(if dark { quiet } else { 0x0075665d });
        return style;
    }
    let hex = crate::syntax::color(kind, dark);
    style.Base.crTextColor = COLORREF(
        u32::from_str_radix(hex.trim_start_matches('#'), 16)
            .map_or(quiet, |rgb| (rgb & 0xff) << 16 | (rgb & 0xff00) | rgb >> 16),
    );
    style
}

fn channels(colour: u32) -> u32 {
    (colour & 255) + ((colour >> 8) & 255) + ((colour >> 16) & 255)
}

fn edited_offsets(text: &str) -> Vec<i32> {
    let mut offsets = vec![0; text.len() + 1];
    let mut offset = 0;
    for (byte, ch) in text.char_indices() {
        offsets[byte] = offset;
        offset += ch.len_utf16() as i32;
    }
    offsets[text.len()] = offset;
    offsets
}

fn caret_line(starts: &[i32], end: i32, caret: i32) -> Range<i32> {
    let line = starts
        .partition_point(|start| *start <= caret)
        .saturating_sub(1);
    starts[line]
        ..starts
            .get(line + 1)
            .copied()
            .unwrap_or_else(|| end.saturating_add(1))
}

/// Settings › Writing › Grammar check: GTK's English checks, repeated words
/// and a/an by sound, marked with a wavy underline.
pub static GRAMMAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Misspelled words, found by Windows' checker in the note's language and
/// marked with a red wave (RichEdit's own checker draws none in practice).
pub static SPELLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The note's YAML front matter, fences included.
fn front_matter(text: &str) -> Option<Range<usize>> {
    let body = text.strip_prefix("---\r\n").or_else(|| text.strip_prefix("---\n"))?;
    let mut at = text.len() - body.len();
    for line in body.split_inclusive('\n') {
        at += line.len();
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            return Some(0..at);
        }
    }
    None
}

/// Misspellings in the lines of `band` (editor positions), outside `skip`.
#[cfg(windows)]
fn spelling_ranges(text: &str, offsets: &[i32], band: &Range<i32>, skip: &[Range<usize>]) -> Vec<Range<i32>> {
    if !SPELLING.load(std::sync::atomic::Ordering::Relaxed) || text.len() > 2_000_000 {
        return Vec::new();
    }
    let mut from = text.len();
    let mut to = text.len();
    for (byte, _) in text.char_indices() {
        if from == text.len() && offsets[byte] >= band.start {
            from = byte;
        }
        if offsets[byte] > band.end {
            to = byte;
            break;
        }
    }
    // Whole lines, so no word is cut at the band's edges.
    let from = text[..from].rfind('\n').map_or(0, |line| line + 1);
    let to = text[to..].find('\n').map_or(text.len(), |line| to + line);
    if from >= to {
        return Vec::new();
    }
    let language = smd_document::note_language::declared(text)
        .into_iter()
        .next()
        .unwrap_or_else(crate::i18n::user_locale);
    let base = offsets[from];
    let skipped: Vec<Range<i32>> = skip.iter().map(|zone| offsets[zone.start]..offsets[zone.end]).collect();
    crate::spelling::errors(&language, &text[from..to])
        .into_iter()
        .map(|units| base + units.start as i32..base + units.end as i32)
        .filter(|range| range.end - range.start > 1)
        .filter(|range| !skipped.iter().any(|zone| zone.start < range.end && range.start < zone.end))
        .collect()
}

#[cfg(not(windows))]
fn spelling_ranges(_: &str, _: &[i32], _: &Range<i32>, _: &[Range<usize>]) -> Vec<Range<i32>> {
    Vec::new()
}

/// Whether the grammar rules (English ones) apply to this note: English is
/// among the languages it declares, or, declaring none, the system's.
fn english_note(text: &str) -> bool {
    let declared = smd_document::note_language::declared(text);
    if declared.is_empty() {
        crate::i18n::user_locale().to_ascii_lowercase().starts_with("en")
    } else {
        smd_document::note_language::includes_english(&declared)
    }
}

fn grammar_ranges(text: &str, skip: &[Range<usize>]) -> Vec<Range<usize>> {
    static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let word = WORD.get_or_init(|| regex::Regex::new(r"[\p{L}][\p{L}\p{M}'’]*").unwrap());
    let mut found = Vec::new();
    let mut previous: Option<(String, usize)> = None;
    let mut zone = 0;
    for hit in word.find_iter(text) {
        let range = hit.range();
        while zone < skip.len() && skip[zone].end <= range.start {
            zone += 1;
        }
        if skip.get(zone).is_some_and(|area| area.start <= range.start) {
            previous = None;
            continue;
        }
        let token = text[range.clone()].trim_end_matches(['\'', '’']);
        if let Some((last, end)) = &previous {
            let gap = &text[*end..range.start];
            if gap.chars().all(|c| c == ' ' || c == '\t') {
                if last.eq_ignore_ascii_case(token) && token.chars().count() > 1 {
                    found.push(range.start..range.start + token.len());
                }
                if last.eq_ignore_ascii_case("a") || last.eq_ignore_ascii_case("an") {
                    let lower = token.to_ascii_lowercase();
                    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| lower.starts_with(prefix));
                    let vowel_sound = if lower.starts_with(['a', 'e', 'i', 'o', 'u']) {
                        !starts(&["one", "once", "uni", "use", "usu", "uti", "eu", "ewe", "ubiq", "uran", "uro"])
                    } else {
                        starts(&["hour", "honest", "honor", "honour", "heir"])
                    };
                    let wrong = if last.eq_ignore_ascii_case("a") { vowel_sound } else { !vowel_sound };
                    if wrong && token.chars().count() > 1 {
                        found.push(*end - last.len()..*end);
                    }
                }
            }
        }
        previous = Some((token.to_owned(), range.start + token.len()));
    }
    found.sort_by_key(|range| range.start);
    found
}

/// Recolour the `from` pixels of `rect` (within `clip`) to `to`, inside a
/// rounded rectangle of `radius` with a hairline `edge`, anti-aliased at the
/// corners. Only exact `from` pixels change, so it can run on every paint.
unsafe fn round_card(dc: HDC, rect: RECT, clip: RECT, radius: i32, from: u32, to: u32, edge: u32) {
    let area = RECT {
        left: rect.left.max(clip.left),
        top: rect.top.max(clip.top),
        right: rect.right.min(clip.right),
        bottom: rect.bottom.min(clip.bottom),
    };
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 {
        return;
    }
    let memory = CreateCompatibleDC(dc);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits: *mut c_void = null_mut();
    let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        DeleteDC(memory);
        return;
    }
    let old = SelectObject(memory, bitmap as _);
    BitBlt(memory, 0, 0, width, height, dc, area.left, area.top, SRCCOPY);
    GdiFlush();
    let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (width * height) as usize);
    // A COLORREF is 0x00BBGGRR; a DIB pixel 0x00RRGGBB.
    let swap = |c: u32| (c & 0xff) << 16 | (c & 0xff00) | (c >> 16) & 0xff;
    let (from, to, edge) = (swap(from), swap(to), swap(edge));
    let mix = |a: u32, b: u32, t: f32| {
        let channel = |shift: u32| {
            let (x, y) = (((a >> shift) & 255) as f32, ((b >> shift) & 255) as f32);
            ((x + (y - x) * t).round() as u32) << shift
        };
        channel(0) | channel(8) | channel(16)
    };
    let (w, h, r) = ((rect.right - rect.left) as f32, (rect.bottom - rect.top) as f32, radius as f32);
    for row in 0..height {
        let y = (area.top + row - rect.top) as f32 + 0.5;
        for column in 0..width {
            let index = (row * width + column) as usize;
            if pixels[index] & 0xffffff != from {
                continue;
            }
            let x = (area.left + column - rect.left) as f32 + 0.5;
            // Signed distance to the rounded rectangle's edge (negative inside).
            let (dx, dy) = ((x - w / 2.0).abs() - (w / 2.0 - r), (y - h / 2.0).abs() - (h / 2.0 - r));
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r;
            let cover = (0.5 - outside).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            // The hairline: the outermost pixel ring.
            let ring = (1.5 + outside).clamp(0.0, 1.0);
            let fill = mix(to, edge, ring);
            pixels[index] = mix(from, fill, cover);
        }
    }
    BitBlt(dc, area.left, area.top, width, height, memory, 0, 0, SRCCOPY);
    SelectObject(memory, old);
    DeleteObject(bitmap as _);
    DeleteDC(memory);
}
