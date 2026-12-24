//! A picture of what a note pane shows, for agents' render_tab (GTK takes
//! it from its widgets). GPUI cannot read its window back, so the laid-out
//! page is drawn again as SVG (text at its laid-out places and widths,
//! pictures, cards, tables and rules, on the paper) and rasterised with the
//! app's own fonts.

use std::fmt::Write;
use std::sync::Arc;

use base64::Engine;
use gpui::{Hsla, RenderImage};

use crate::page::{CardKind, ItemKind, Page, PageLayout, Placed};
use crate::richtext::{BoxContent, FragmentKind, Layout, Paragraph, Piece};

fn color(color: Hsla) -> (String, f32) {
    let rgba = color.to_rgb();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (format!("#{:02x}{:02x}{:02x}", channel(rgba.r), channel(rgba.g), channel(rgba.b)), rgba.a)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A decoded picture as a PNG data address.
fn data_url(image: &Arc<RenderImage>) -> Option<String> {
    let image = crate::pictures::full(image);
    let size = image.size(0);
    let mut rgba = image.as_bytes(0)?.to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba)?;
    let mut out = std::io::Cursor::new(Vec::new());
    buffer.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner())))
}

fn rect(svg: &mut String, x: f32, y: f32, w: f32, h: f32, fill: Hsla, radius: f32) {
    let (fill, alpha) = color(fill);
    let _ = write!(svg, r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{radius}" fill="{fill}" fill-opacity="{alpha:.3}"/>"#);
}

/// A bundled icon `side` big, centred on (`x`, `mid`).
fn glyph(svg: &mut String, icon: &str, x: f32, mid: f32, side: f32, ink: Hsla) {
    use gpui::AssetSource;
    let Ok(Some(bytes)) = crate::assets::Assets.load(icon) else { return };
    let (fill, alpha) = color(ink);
    let Ok(body) = std::str::from_utf8(&bytes) else { return };
    let body = body
        .replacen("<svg ", &format!(r#"<svg x="{:.1}" y="{:.1}" "#, x - side / 2.0, mid - side / 2.0), 1)
        .replacen(r#"width="24""#, &format!(r#"width="{side:.1}""#), 1)
        .replacen(r#"height="24""#, &format!(r#"height="{side:.1}""#), 1)
        .replace(r##"stroke="#000""##, &format!(r#"stroke="{fill}""#));
    let _ = write!(svg, r#"<g fill="{fill}" opacity="{alpha:.3}">{body}</g>"#);
}

/// A box with its own corners: top left, top right, bottom right, bottom left.
fn slab(svg: &mut String, x: f32, y: f32, w: f32, h: f32, fill: Hsla, corners: [f32; 4]) {
    let (fill, alpha) = color(fill);
    let _ = write!(svg, r#"<path d="{}" fill="{fill}" fill-opacity="{alpha:.3}"/>"#, slab_path(x, y, w, h, corners));
}

fn slab_path(x: f32, y: f32, w: f32, h: f32, corners: [f32; 4]) -> String {
    let [a, b, c, d] = corners.map(|r| r.min(w / 2.0).min(h / 2.0).max(0.0));
    format!(
        "M{:.1} {y:.1}H{:.1}A{b:.1} {b:.1} 0 0 1 {:.1} {:.1}V{:.1}A{c:.1} {c:.1} 0 0 1 {:.1} {:.1}H{:.1}A{d:.1} {d:.1} 0 0 1 {x:.1} {:.1}V{:.1}A{a:.1} {a:.1} 0 0 1 {:.1} {y:.1}Z",
        x + a, x + w - b, x + w, y + b, y + h - c, x + w - c, y + h, x + d, y + h - d, y + a, x + a
    )
}

fn image(svg: &mut String, x: f32, y: f32, w: f32, h: f32, picture: &Arc<RenderImage>) {
    if let Some(url) = data_url(picture) {
        let _ = write!(svg, r#"<image x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" preserveAspectRatio="none" href="{url}"/>"#);
    }
}

/// One paragraph's lines, its text in the looks its pieces give.
fn paragraph(svg: &mut String, layout: &Layout, paragraph: Option<&Paragraph>, x: f32, y: f32, ink: Hsla) {
    let look_at = |at: usize| {
        paragraph?.pieces.iter().find_map(|piece| match piece {
            Piece::Text { source, look, .. } if source.start <= at && (at < source.end || source.is_empty()) => Some(look.clone()),
            _ => None,
        })
    };
    for line in &layout.lines {
        let baseline = y + line.y + line.baseline;
        for fragment in &line.fragments {
            let left = x + fragment.x + line.align_shift;
            match &fragment.kind {
                FragmentKind::Text { shaped, shift, chip, ascent, descent, .. } => {
                    let text = shaped.text.to_string();
                    if let Some(chip) = chip {
                        let top = baseline - shift - ascent - 2.0;
                        let height = ascent + descent + 4.0;
                        rect(svg, left, top, fragment.width, height, chip.fill, height / 2.0);
                    }
                    let left = left + chip.map_or(0.0, |chip| chip.pad);
                    if text.trim().is_empty() {
                        continue;
                    }
                    let look = look_at(fragment.source.start);
                    let (fill, alpha) = color(look.as_ref().map_or(ink, |look| look.color));
                    let mut family = look.as_ref().map_or("Manrope".to_owned(), |look| look.family.to_string());
                    let weight_value = look.as_ref().map_or(400.0, |look| look.weight.0);
                    // The static Manrope weights name themselves apart.
                    if family == "Manrope" {
                        let named = match weight_value.round() as u32 {
                            450..=549 => Some("Manrope Medium"),
                            550..=649 => Some("Manrope SemiBold"),
                            750.. => Some("Manrope ExtraBold"),
                            _ => None,
                        };
                        if let Some(named) = named {
                            family = format!("{named}, Manrope");
                        }
                    }
                    let size = look.as_ref().map_or(16.0, |look| look.size);
                    let weight = look.as_ref().map_or(400.0, |look| look.weight.0);
                    let italic = if look.as_ref().is_some_and(|look| look.italic) { "italic" } else { "normal" };
                    if let Some(background) = look.as_ref().and_then(|look| look.background.or(look.pill.map(|(fill, _)| fill))) {
                        rect(svg, left, baseline - size, fragment.width, size * 1.3, background, 3.0);
                    }
                    let decoration = match &look {
                        Some(look) if look.underline => " text-decoration=\"underline\"",
                        Some(look) if look.strike => " text-decoration=\"line-through\"",
                        _ => "",
                    };
                    let _ = write!(
                        svg,
                        r#"<text x="{left:.1}" y="{:.1}" font-family="{}, Noto Sans, Noto Emoji" font-size="{size:.1}" font-weight="{weight:.0}" font-style="{italic}" fill="{fill}" fill-opacity="{alpha:.3}" textLength="{:.1}" lengthAdjust="spacingAndGlyphs" xml:space="preserve"{decoration}>{}</text>"#,
                        baseline - shift,
                        family.replace('"', ""),
                        fragment.width.max(1.0),
                        escape(&text)
                    );
                }
                FragmentKind::Box { height, descent, content } => {
                    let top = baseline - (height - descent);
                    match content {
                        BoxContent::Image(Some(picture)) => image(svg, left, top, fragment.width, *height, picture),
                        BoxContent::Bullet(dot, depth) => {
                            let (d, ring) = crate::richtext::bullet_metrics(fragment.width.min(*height), *depth);
                            let (fill, _) = color(*dot);
                            let (cx, cy) = (left + fragment.width / 2.0, top + height / 2.0);
                            let _ = match crate::richtext::bullet_shape(*depth) {
                                crate::richtext::BulletShape::Disc => write!(svg, r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{:.1}" fill="{fill}"/>"#, d / 2.0),
                                crate::richtext::BulletShape::Ring => write!(svg, r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{:.1}" fill="none" stroke="{fill}" stroke-width="{ring:.1}"/>"#, (d - ring) / 2.0),
                                crate::richtext::BulletShape::Square => write!(svg, r#"<rect x="{:.1}" y="{:.1}" width="{d:.1}" height="{d:.1}" rx="{:.1}" fill="{fill}"/>"#, cx - d / 2.0, cy - d / 2.0, d * 0.12),
                            };
                        }
                        BoxContent::Fold { open, color: ink } => {
                            let side = fragment.width;
                            if let Some(picture) = crate::pictures::icon(crate::richtext::fold_caret(*open), crate::palette::Palette::bytes(*ink), (side * 2.0) as u32) {
                                image(svg, left, top + (height - side) / 2.0, side, side, &picture);
                            }
                        }
                        BoxContent::Task { done, color: tick } => {
                            let d = fragment.width.min(*height) * 0.78;
                            let (cx, cy) = (left + fragment.width / 2.0, top + height / 2.0);
                            let (stroke, _) = color(*tick);
                            let fill = if *done { stroke.clone() } else { "none".to_owned() };
                            let _ = write!(svg, r#"<rect x="{:.1}" y="{:.1}" width="{d:.1}" height="{d:.1}" rx="{:.1}" fill="{fill}" stroke="{stroke}"/>"#, cx - d / 2.0, cy - d / 2.0, d * 0.25);
                            if *done {
                                let _ = write!(svg, r#"<path d="M{:.1} {:.1} L{:.1} {:.1} L{:.1} {:.1}" fill="none" stroke="white" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round"/>"#, cx - d * 0.28, cy, cx - d * 0.06, cy + d * 0.22, cx + d * 0.3, cy - d * 0.2, d * 0.14);
                            }
                        }
                        _ => {}
                    }
                }
                FragmentKind::Hidden => {}
            }
        }
    }
}

pub struct Overlay<'a> {
    pub palette: &'a crate::palette::Palette,
    pub selection: std::ops::Range<usize>,
    pub matches: Option<(&'a [std::ops::Range<usize>], Option<usize>, bool)>,
    pub gutter: Option<(&'a [usize], usize, f32)>,
}

/// The part of `page` from `top` down `height` points, `width` wide with
/// the column `left` points in, as SVG.
pub fn svg(page: &Page, layout: &PageLayout, left: f32, top: f32, width: f32, height: f32, overlay: Overlay<'_>) -> String {
    let palette = overlay.palette;
    let (paper, ink) = (palette.surface, palette.text);
    let mut svg = String::new();
    let (fill, _) = color(paper);
    let _ = write!(svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 {top:.1} {width:.1} {height:.1}"><rect x="0" y="{top:.1}" width="{width:.1}" height="{height:.1}" fill="{fill}"/>"#);
    let shown = |y: f32, h: f32| y + h >= top && y <= top + height;
    let offset = left;
    for (card, x, y, w, h) in &layout.cards {
        if !shown(*y, *h) {
            continue;
        }
        let k = page.k_of(Some(*card));
        let card = &page.cards[*card];
        let x = x + offset;
        match &card.kind {
            CardKind::Callout { accent, icon, icon_size, .. } => {
                rect(&mut svg, x, *y, *w, *h, card.fill, 14.0);
                let (stroke, _) = color(*accent);
                let _ = write!(svg, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="14" fill="none" stroke="{stroke}" stroke-opacity="0.36"/>"#, x + 0.5, y + 0.5, w - 1.0, h - 1.0);
                rect(&mut svg, x, *y + 12.0, 4.0, (*h - 24.0).max(1.0), *accent, 2.0);
                if let Some(picture) = icon.and_then(|icon| crate::pictures::icon(icon, crate::palette::Palette::bytes(*accent), (*icon_size * 2.0) as u32)) {
                    // Centred on the title's first line, as on screen.
                    let first = layout.items.get(layout.items.partition_point(|item| item.y < *y));
                    let line = first.and_then(|item| match &item.placed {
                        Placed::Text(lines) => lines.first().and_then(|(_, text)| text.lines.first()),
                        _ => None,
                    }).map_or(*icon_size * 1.5, |line| line.height);
                    let top = first.map_or(y + crate::page::CARD_PAD, |item| item.y) + (line - *icon_size) / 2.0 + 0.5;
                    image(&mut svg, first.map_or(x + crate::page::CALLOUT_INSET, |item| item.x + offset), top, *icon_size, *icon_size, &picture);
                }
            }
            CardKind::Quote { accent } => {
                rect(&mut svg, x, *y, *w, *h, card.fill, 14.0);
                let (stroke, _) = color(*accent);
                let _ = write!(svg, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="14" fill="none" stroke="{stroke}" stroke-opacity="0.3"/>"#, x + 0.5, y + 0.5, w - 1.0, h - 1.0);
                rect(&mut svg, x, *y + 12.0, 4.0, (*h - 24.0).max(1.0), Hsla { a: 0.5, ..*accent }, 2.0);
            }
            CardKind::Code { fill, ring, shape } => {
                let (top, bottom) = shape.corners(k);
                slab(&mut svg, x, *y, *w, *h, *fill, [top, top, bottom, bottom]);
                if let Some(ring) = ring {
                    let (stroke, _) = color(*ring);
                    let d = slab_path(x + 0.5, *y + 0.5, *w - 1.0, *h - 1.0, [top, top, bottom, bottom]);
                    let _ = write!(svg, r#"<path d="{d}" fill="none" stroke="{stroke}"/>"#);
                }
            }
            CardKind::Properties { fill, .. } => rect(&mut svg, x, *y, *w, *h, *fill, 16.0),
            CardKind::StepDeck { fill, border, .. } | CardKind::Diagram { fill, border, .. } => {
                let radius = k * if matches!(card.kind, CardKind::StepDeck { .. }) { crate::page::DECK_RADIUS } else { crate::page::PANEL_RADIUS };
                rect(&mut svg, x, *y, *w, *h, *fill, radius);
                let (stroke, _) = color(*border);
                let _ = write!(svg, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{radius:.1}" fill="none" stroke="{stroke}"/>"#, x + 0.5, y + 0.5, w - 1.0, h - 1.0);
            }
        }
    }
    if let (Some((ranges, current, loose)), Some(span)) =
        (overlay.matches, crate::read_find::shown_span(page, layout, top, top + height))
    {
        let first = ranges.partition_point(|range| range.end < span.start);
        for (index, range) in ranges.iter().enumerate().skip(first) {
            if range.start > span.end { break; }
            let wash = crate::read_find::wash(palette, Some(index) == current, loose);
            for (x, y, w, h) in layout.range_rects(page, range.clone()) {
                if shown(y, h) { rect(&mut svg, x + left, y, w, h, wash, 3.0); }
            }
        }
    }
    for (index, placed) in layout.items.iter().enumerate() {
        if !shown(placed.y, placed.height + 12.0) {
            continue;
        }
        let item = &page.items[index];
        let x = placed.x + offset - layout.shift_at(index);
        if let Some((lines, caret, size)) = overlay.gutter {
            if let Ok(i) = lines.binary_search(&item.source.start) {
                let current = lines.partition_point(|&start| start <= caret) == i + 1;
                let color = if current { palette.primary } else { palette.muted };
                let number = (i + 1).to_string();
                let mid = placed.y + match &placed.placed {
                    Placed::Text(rows) => rows.first().and_then(|(_, row)| row.lines.first()).map_or(placed.height, |line| line.height),
                    _ => placed.height,
                } / 2.0;
                header_text(&mut svg, &number, left - 32.0 - number.len() as f32 * size * 0.3, mid, size, color);
            }
        }
        match (&placed.placed, &item.kind) {
            (Placed::Text(lines), ItemKind::Text(paragraphs)) => {
                for (number, (line_top, text)) in lines.iter().enumerate() {
                    paragraph(&mut svg, text, paragraphs.get(number), x, placed.y + line_top, ink);
                }
            }
            (Placed::Figure { width: w, height: h }, ItemKind::Figure { content: BoxContent::Image(Some(picture)), .. }) => {
                // A wide formula starts at the column's start (it scrolls on screen).
                let left = if *w > placed.width { 0.0 } else { (placed.width - w) / 2.0 };
                image(&mut svg, x + left, placed.y, *w, *h, picture);
            }
            (Placed::Rule, ItemKind::Rule { color: line }) => rect(&mut svg, x, placed.y, placed.width, 1.0, *line, 0.0),
            (Placed::StepHead(row), ItemKind::StepHead(head)) => {
                let (dx, dy, w, h) = row.pill;
                rect(&mut svg, x + dx, placed.y + dy, w, h, head.pill, h * 0.5);
                header_text(&mut svg, &head.label, x + dx + w / 2.0, placed.y + dy + h / 2.0, head.font_size, head.text);
                let (dx, dy, w, h) = row.present;
                rect(&mut svg, x + dx, placed.y + dy, w, h, head.button, h / 2.0);
                header_text(&mut svg, "▣", x + dx + w / 2.0, placed.y + dy + h / 2.0, head.font_size, head.icon);
            }
            (Placed::CodeHead(row), ItemKind::CodeHead(head)) => {
                let k = page.k_of(item.card);
                let card = item.card.and_then(|at| layout.cards.iter().find(|card| card.0 == at)).and_then(|&(at, x, _, w, _)| match page.cards[at].kind {
                    CardKind::Code { shape, .. } => Some((x + offset, w, shape)),
                    _ => None,
                });
                if let Some((left, w, shape)) = card {
                    let (top, bottom) = shape.corners(k);
                    let bottom = if head.open { 0.0 } else { bottom };
                    slab(&mut svg, left, placed.y, w, placed.height, head.fill, [top, top, bottom, bottom]);
                    if head.open {
                        rect(&mut svg, left, placed.y + placed.height, w, k.max(1.0), head.line, 0.0);
                    }
                }
                let mid = placed.y + placed.height * 0.5;
                let size = f32::from(row.language.font_size);
                header_text(&mut svg, &row.language.text, x + row.language_x + f32::from(row.language.width) / 2.0, mid, size, head.muted);
                if let Some((lines, at)) = &row.lines {
                    header_text(&mut svg, &lines.text, x + at + f32::from(lines.width) / 2.0, mid, size, head.muted);
                }
                header_text(&mut svg, if head.open { "▾" } else { "▸" }, x + row.well.0 + row.well.2 / 2.0, mid, size, head.muted);
                let wash = Hsla { a: 0.08, ..head.text };
                let rtl = crate::i18n::rtl();
                for (slot, icon, first) in [(row.run, if head.running { "icons/Stop.svg" } else { "icons/PlayArrow.svg" }, !rtl), (Some(row.copy), "icons/ContentCopy.svg", rtl)] {
                    let Some((dx, dy, w, h)) = slot else { continue };
                    let outer = h / 2.0;
                    let inner = if row.run.is_some() { crate::page::JOINED_RADIUS * k } else { outer };
                    let (l, r) = if first { (outer, inner) } else { (inner, outer) };
                    slab(&mut svg, x + dx, placed.y + dy, w, h, wash, [l, r, r, l]);
                    glyph(&mut svg, icon, x + dx + w / 2.0, mid, 0.97 * head.em, head.text);
                }
            }
            (Placed::StepNav(layout), ItemKind::StepNav(nav)) => {
                let label = |svg: &mut String, line: &gpui::ShapedLine, center: f32, ink: Hsla| {
                    let (fill, alpha) = color(ink);
                    let y = placed.y + placed.height * 0.5 + nav.font_size * 0.33;
                    let _ = write!(svg, r#"<text x="{center}" y="{y}" text-anchor="middle" font-size="{}" fill="{fill}" opacity="{alpha}">{}</text>"#, nav.font_size, escape(&line.text));
                };
                let disabled = Hsla { a: 0.12, ..nav.disabled };
                for (r, line, enabled, fill, ink) in [
                    (layout.prev_rect, &layout.prev, nav.current > 0, nav.tonal, nav.on_tonal),
                    (layout.next_rect, &layout.next, nav.current + 1 < nav.count, nav.filled, nav.on_primary),
                ] {
                    rect(&mut svg, x + r.0, placed.y + r.1, r.2, r.3, if enabled { fill } else { disabled }, r.3 * 0.5);
                    label(&mut svg, line, x + r.0 + r.2 / 2.0, if enabled { ink } else { nav.muted });
                }
                if let Some(counter) = &layout.counter {
                    label(&mut svg, counter, x + placed.width / 2.0, nav.muted);
                }
            }
            (Placed::Table { columns, rows }, ItemKind::Table(table)) => table_shape(&mut svg, table, columns, rows, x, placed.y, ink),
            _ => {}
        }
        if let Some(line) = item.underline {
            rect(&mut svg, x, placed.y + placed.height + placed.rule_gap(), placed.width, 1.0, line, 0.0);
        }
    }
    if !overlay.selection.is_empty() {
        for (x, y, w, h) in layout.range_rects(page, overlay.selection) {
            if shown(y, h) { rect(&mut svg, x + left, y, w, h, palette.selection, 0.0); }
        }
    }
    svg.push_str("</svg>");
    svg
}

/// The table at item `index` alone, whole (a wide one unscrolled), on the
/// page colour: what "Copy as image" puts on the clipboard.
pub fn table_svg(page: &Page, layout: &PageLayout, index: usize, palette: &crate::palette::Palette) -> Option<String> {
    let placed = layout.items.get(index)?;
    let (Placed::Table { columns, rows }, ItemKind::Table(table)) = (&placed.placed, &page.items.get(index)?.kind) else {
        return None;
    };
    let width = columns.last().map_or(0.0, |(left, w)| left + w) + 2.0;
    let height = rows.last().map_or(0.0, |(top, h, _)| top + h) + 2.0;
    let (paper, _) = color(palette.surface);
    let mut svg = String::new();
    let _ = write!(svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="-1 -1 {width:.1} {height:.1}"><rect x="-1" y="-1" width="{width:.1}" height="{height:.1}" fill="{paper}"/>"#);
    table_shape(&mut svg, table, columns, rows, 0.0, 0.0, palette.text);
    svg.push_str("</svg>");
    Some(svg)
}

/// A laid-out table with its top left at (`x`, `y`).
fn table_shape(svg: &mut String, table: &crate::page::Table, columns: &[(f32, f32)], rows: &[(f32, f32, Vec<Layout>)], x: f32, y: f32, ink: Hsla) {
    let total_w = columns.last().map_or(0.0, |(left, w)| left + w);
    // The rows' fills, clipped to the rounded card (GTK's overflow hidden).
    let total_h = rows.last().map_or(0.0, |(top, h, _)| top + h);
    let clip = format!("table-{x:.0}-{y:.0}");
    let _ = write!(svg, r#"<clipPath id="{clip}"><rect x="{x:.1}" y="{y:.1}" width="{total_w:.1}" height="{total_h:.1}" rx="{}"/></clipPath><g clip-path="url(#{clip})">"#, crate::page::TABLE_RADIUS * table.scale);
    let mut bottom = 0.0;
    for (row_index, (row_top, h, _)) in rows.iter().enumerate() {
        let header = table.rows[row_index].first().is_some_and(|cell| cell.header);
        rect(svg, x, y + row_top, total_w, *h, if header { table.header_fill } else { table.body_fill }, 0.0);
        if row_index > 0 {
            rect(svg, x, y + bottom, total_w, row_top - bottom, table.border, 0.0);
        }
        bottom = row_top + h;
    }
    svg.push_str("</g>");
    for (row_index, (row_top, h, cells)) in rows.iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            let source = table.rows[row_index].get(column).map(|cell| &cell.paragraph);
            let (dx, dy) = crate::page::cell_origin(table.scale, *h, cell.height);
            paragraph(svg, cell, source, x + columns[column].0 + dx, y + row_top + dy, ink);
        }
    }
}

/// Draw `svg` at `scale`, with the app's own fonts, as PNG or JPEG bytes,
/// within what an agent may be sent.
pub fn raster(svg: &str, scale: f32, jpeg: bool) -> Option<(Vec<u8>, u32, u32)> {
    raster_within(svg, scale, jpeg, 1280.0, 1024 * 1024)
}

/// `raster` with its own width and size bounds.
pub fn raster_within(svg: &str, scale: f32, jpeg: bool, max_width: f32, max_bytes: usize) -> Option<(Vec<u8>, u32, u32)> {
    // The fonts SVG figures use, loaded once for the app (the app's faces
    // and the system's).
    let mut options = resvg::usvg::Options::default();
    let (fonts, family) = crate::render_cache::svg_fonts();
    options.fontdb = fonts.clone();
    options.font_family = family.clone();
    let tree = resvg::usvg::Tree::from_str(svg, &options).ok()?;
    let width = tree.size().width();
    let height = tree.size().height();
    let mut scale = scale.min(max_width / width).min(8192.0 / height);
    while scale > 0.0 {
        let w = (width * scale).round().max(1.0) as u32;
        let h = (height * scale).round().max(1.0) as u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        if jpeg {
            let rgba = image::RgbaImage::from_raw(w, h, pixmap.take())?;
            let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
            for quality in [85, 70, 55] {
                let mut bytes = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&rgb).ok()?;
                if bytes.len() <= max_bytes { return Some((bytes, w, h)); }
            }
        } else {
            let bytes = pixmap.encode_png().ok()?;
            if bytes.len() <= max_bytes { return Some((bytes, w, h)); }
        }
        if w == 1 && h == 1 { break; }
        scale *= 0.75;
    }
    None
}

fn header_text(svg: &mut String, text: &str, x: f32, mid: f32, size: f32, ink: Hsla) {
    let (fill, alpha) = color(ink);
    let y = mid + size * 0.33;
    let _ = write!(svg, r#"<text x="{x}" y="{y}" text-anchor="middle" font-size="{size}" fill="{fill}" opacity="{alpha}">{}</text>"#, escape(text));
}

#[test]
fn snapshot_respects_remote_limits_for_both_formats() {
    for jpeg in [true, false] {
        let (bytes, w, h) = raster(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2000" height="100"/>"#, 2.0, jpeg).unwrap();
        assert_eq!((w, h), (1280, 64));
        assert!(bytes.len() <= 1024 * 1024);
    }
}

#[test]
fn snapshot_includes_gutter_find_and_selection_in_viewport_coordinates() {
    use crate::page::{Item, PlacedItem};
    let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
    let mut page = Page::default();
    page.items.push(Item::new(ItemKind::Figure {
        content: BoxContent::Empty, natural: (80.0, 24.0), caption: None,
        link: None, view: None, frame: None,
    }, 0..4));
    let mut layout = PageLayout::default();
    layout.items.push(PlacedItem {
        x: 0.0, y: 15.0, width: 80.0, height: 24.0,
        placed: Placed::Figure { width: 80.0, height: 24.0 },
    });
    let rendered = svg(&page, &layout, 80.0, -12.0, 300.0, 180.0, Overlay {
        palette: &palette, selection: 0..4, matches: Some((&[0..4], Some(0), false)),
        gutter: Some((&[0], 0, 16.0)),
    });
    assert!(rendered.contains(">1</text>"));
    assert!(rendered.contains("viewBox=\"0 -12.0 300.0 180.0\""));
    assert_eq!(rendered.matches("<rect ").count(), 3);
}

#[test]
fn a_table_is_pictured_alone_and_whole() {
    use crate::page::{Cell, Item, PlacedItem, Table};
    let palette = crate::palette::Palette::resolve(&serde_json::json!({}), true);
    let mut page = Page::default();
    let table = Table { rows: vec![vec![Cell { paragraph: Paragraph::default(), header: true }]], border: palette.outline, header_fill: palette.surface_high, body_fill: palette.surface_low, scale: 1.0, markdown: "".into(), html: "".into() };
    page.items.push(Item::new(ItemKind::Table(table), 0..0));
    let mut layout = PageLayout::default();
    layout.items.push(PlacedItem { x: 30.0, y: 500.0, width: 100.0, height: 40.0, placed: Placed::Table { columns: vec![(0.0, 400.0)], rows: vec![(0.0, 40.0, vec![])] } });
    // Wider than its column: the picture still has all of it.
    let picture = table_svg(&page, &layout, 0, &palette).unwrap();
    assert!(picture.contains("viewBox=\"-1 -1 402.0 42.0\""), "{picture}");
    let (_, w, h) = raster_within(&picture, 2.0, false, 8192.0, usize::MAX).unwrap();
    assert_eq!((w, h), (804, 84));
    assert!(table_svg(&page, &layout, 1, &palette).is_none());
}
