//! Animated GIFs for agents: SVG frames (with tweening between them) drawn by
//! the same renderer as the app's figures into one small GIF, and a contact
//! sheet so whoever made or attached a picture can look at it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Cursor;
use std::path::Path;

use image::AnimationDecoder as _;
use resvg::{tiny_skia, usvg};
use serde_json::{json, Map, Value};

use super::store;
use super::Error;

type Result<T> = std::result::Result<T, Error>;

/// What a finished animation may be: it has to play in the app.
pub const MAX_GIF: usize = 8 * 1024 * 1024;
const MAX_KEYFRAMES: usize = 120;
const MAX_FRAMES: usize = 240;
const MAX_SVG: usize = 512 * 1024;
const MAX_SVG_TOTAL: usize = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 1600;
const MAX_MILLISECONDS: u64 = 60_000;

fn bad(message: impl Into<String>) -> Error {
    Error::document(message.into())
}

pub struct Animation {
    pub gif: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub frames: usize,
    pub duration_ms: u64,
}

impl Animation {
    pub fn facts(&self) -> Map<String, Value> {
        let value = json!({"width": self.width, "height": self.height, "frames": self.frames,
            "duration_ms": self.duration_ms, "bytes": self.gif.len()});
        value.as_object().cloned().unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
enum Ease {
    Linear,
    In,
    Out,
    InOut,
}

impl Ease {
    fn at(self, t: f64) -> f64 {
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut if t < 0.5 => 4.0 * t * t * t,
            Ease::InOut => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
        }
    }
}

struct Keyframe {
    svg: String,
    delay: u64,
    tween: usize,
    tween_delay: u64,
    ease: Ease,
    hidden: bool,
}

fn whole(row: &Map<String, Value>, key: &str, default: u64, range: std::ops::RangeInclusive<u64>, at: usize) -> Result<u64> {
    let value = match row.get(key).filter(|v| !v.is_null()) {
        None => default,
        Some(value) => value.as_u64().ok_or_else(|| bad(format!("frames[{at}].{key} must be a whole number")))?,
    };
    if !range.contains(&value) {
        return Err(bad(format!("frames[{at}].{key} must be between {} and {}", range.start(), range.end())));
    }
    Ok(value)
}

/// The `frames` of a specification; `read` turns a frame's `svg_path` into
/// its text, or refuses it.
fn keyframes(spec: &Map<String, Value>, read: &dyn Fn(&str) -> Result<String>) -> Result<Vec<Keyframe>> {
    let rows = spec.get("frames").and_then(Value::as_array).ok_or_else(|| bad("frames must be a list of SVG frames"))?;
    if rows.is_empty() || rows.len() > MAX_KEYFRAMES {
        return Err(bad(format!("frames must hold between 1 and {MAX_KEYFRAMES} entries; use tween for in-between frames")));
    }
    let mut total = 0;
    rows.iter().enumerate().map(|(at, row)| {
        let row = row.as_object().ok_or_else(|| bad(format!("frames[{at}] must be an object with svg or svg_path")))?;
        const KEYS: [&str; 7] = ["svg", "svg_path", "delay_ms", "tween", "tween_delay_ms", "ease", "hidden"];
        if let Some(key) = row.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(bad(format!("frames[{at}] has an unknown field {key:?}; known: {}", KEYS.join(", "))));
        }
        let svg = match (row.get("svg").and_then(Value::as_str), row.get("svg_path").and_then(Value::as_str)) {
            (Some(svg), None) => svg.to_owned(),
            (None, Some(path)) => read(path)?,
            _ => return Err(bad(format!("frames[{at}] needs exactly one of svg or svg_path"))),
        };
        total += svg.len();
        if svg.len() > MAX_SVG || total > MAX_SVG_TOTAL {
            return Err(bad("Each frame may be up to 512 KB of SVG, and all of them 8 MB"));
        }
        let ease = match row.get("ease").and_then(Value::as_str).unwrap_or("in-out") {
            "linear" => Ease::Linear,
            "in" => Ease::In,
            "out" => Ease::Out,
            "in-out" => Ease::InOut,
            _ => return Err(bad(format!("frames[{at}].ease must be linear, in, out or in-out"))),
        };
        Ok(Keyframe {
            svg,
            delay: whole(row, "delay_ms", 100, 20..=10_000, at)?,
            tween: whole(row, "tween", 0, 0..=120, at)? as usize,
            tween_delay: whole(row, "tween_delay_ms", 40, 20..=1000, at)?,
            ease,
            hidden: row.get("hidden").and_then(Value::as_bool).unwrap_or(false),
        })
    }).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Color([u8; 3]),
}

/// `svg` cut into the text between its numbers and colours, and those, each
/// with the slice it was written as.
fn tokens(svg: &str) -> (Vec<&str>, Vec<(Token, &str)>) {
    let bytes = svg.as_bytes();
    let (mut between, mut found) = (Vec::new(), Vec::new());
    let (mut from, mut at) = (0, 0);
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    while at < bytes.len() {
        let mut end = at;
        let mut token = None;
        if bytes[at] == b'#' {
            end = at + 1;
            while bytes.get(end).is_some_and(u8::is_ascii_alphanumeric) {
                end += 1;
            }
            let hex = &svg[at + 1..end];
            if (hex.len() == 6 || hex.len() == 3) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let each = |i: usize| {
                    let pair = if hex.len() == 6 { hex[i * 2..i * 2 + 2].to_owned() } else { hex[i..i + 1].repeat(2) };
                    u8::from_str_radix(&pair, 16).unwrap_or(0)
                };
                token = Some(Token::Color([each(0), each(1), each(2)]));
            }
        } else {
            let start = at + usize::from(bytes[at] == b'-');
            if digit(start) || (bytes.get(start) == Some(&b'.') && digit(start + 1)) {
                end = start;
                while digit(end) {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'.') && digit(end + 1) {
                    end += 1;
                    while digit(end) {
                        end += 1;
                    }
                }
                token = svg[at..end].parse().ok().map(Token::Number);
            }
        }
        match token {
            Some(token) => {
                between.push(&svg[from..at]);
                found.push((token, &svg[at..end]));
                at = end;
                from = end;
            }
            None => at = end.max(at + 1),
        }
    }
    between.push(&svg[from..]);
    (between, found)
}

/// The drawing `t` of the way from `a` to `b`: every number and colour that
/// differs is interpolated; everything else must be the same.
fn between(a: &str, b: &str, t: f64) -> Option<String> {
    let ((left, from), (right, to)) = (tokens(a), tokens(b));
    if left != right || from.len() != to.len() {
        return None;
    }
    let mut out = String::with_capacity(a.len() + 64);
    for (index, literal) in left.iter().enumerate() {
        out.push_str(literal);
        let Some((&(start, written), &(end, _))) = from.get(index).zip(to.get(index)) else { continue };
        if start == end {
            out.push_str(written);
            continue;
        }
        match (start, end) {
            (Token::Color(x), Token::Color(y)) => {
                let mix = |i: usize| (f64::from(x[i]) + (f64::from(y[i]) - f64::from(x[i])) * t).round().clamp(0.0, 255.0) as u8;
                let _ = write!(out, "#{:02x}{:02x}{:02x}", mix(0), mix(1), mix(2));
            }
            (Token::Number(x), Token::Number(y)) => {
                // A counter in a label stays a whole number on the way.
                let label = out.rfind(['<', '>']).is_some_and(|i| out.as_bytes()[i] == b'>')
                    && x.fract() == 0.0 && y.fract() == 0.0;
                let mut value = x + (y - x) * t;
                value = if label { value.round() } else { (value * 100.0).round() / 100.0 };
                // `10-5` in path data must not become `105`.
                if value >= 0.0 && out.ends_with(|c: char| c.is_ascii_digit()) {
                    out.push(' ');
                }
                let _ = write!(out, "{value}");
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The frames to show, each with its delay.
fn sequence(keys: &[Keyframe], repeats: bool) -> Result<Vec<(Cow<'_, str>, u64)>> {
    let mut shown = Vec::new();
    for (at, key) in keys.iter().enumerate() {
        if !key.hidden {
            shown.push((Cow::Borrowed(key.svg.as_str()), key.delay));
        }
        if key.tween == 0 {
            continue;
        }
        let next = match keys.get(at + 1) {
            Some(next) => next,
            None if repeats => &keys[0],
            None => return Err(bad("The last frame cannot tween when loop is false; there is nothing after it")),
        };
        for step in 1..=key.tween {
            let t = key.ease.at(step as f64 / (key.tween + 1) as f64);
            let svg = between(&key.svg, &next.svg, t).ok_or_else(|| bad(format!(
                "frames[{at}] cannot tween to the next frame: they must be the same markup, differing only in numbers and #rrggbb colours. Keep every element in both and hide one with opacity=\"0\""
            )))?;
            shown.push((Cow::Owned(svg), key.tween_delay));
            if shown.len() > MAX_FRAMES {
                break;
            }
        }
        if shown.len() > MAX_FRAMES {
            break;
        }
    }
    if shown.is_empty() || shown.len() > MAX_FRAMES {
        return Err(bad(format!("An animation has between 1 and {MAX_FRAMES} shown frames; lower the tween counts")));
    }
    if shown.iter().map(|(_, delay)| delay).sum::<u64>() > MAX_MILLISECONDS {
        return Err(bad("An animation may last up to 60 seconds"));
    }
    Ok(shown)
}

fn tree(svg: &str, at: usize) -> Result<usvg::Tree> {
    let inert = reze_portable::inert_svg_bytes(svg.as_bytes())
        .ok_or_else(|| bad(format!("Frame {at} is not a self-contained SVG image (no scripts, handlers or outside links)")))?;
    let mut options = usvg::Options::default();
    let (fonts, family) = crate::render_cache::svg_fonts();
    options.fontdb = fonts.clone();
    options.font_family = family.clone();
    usvg::Tree::from_data(&inert, &options).map_err(|error| bad(format!("Frame {at} could not be read as SVG: {error}")))
}

fn draw(svg: &str, at: usize, width: u32, height: u32, size: (f32, f32), background: [u8; 3]) -> Result<Vec<u32>> {
    let tree = tree(svg, at)?;
    let own = (tree.size().width(), tree.size().height());
    if (own.0 - size.0).abs() > 0.5 || (own.1 - size.1).abs() > 0.5 {
        return Err(bad(format!("Every frame must have the same size: frame {at} is {}×{}, the first {}×{}", own.0, own.1, size.0, size.1)));
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| bad("The animation size is not usable"))?;
    pixmap.fill(tiny_skia::Color::from_rgba8(background[0], background[1], background[2], 255));
    let transform = tiny_skia::Transform::from_scale(width as f32 / size.0, height as f32 / size.1);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // Opaque everywhere, so premultiplied is plain RGB.
    Ok(pixmap.data().chunks_exact(4).map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])).collect())
}

fn channels(color: u32) -> [i32; 3] {
    let [_, r, g, b] = color.to_be_bytes();
    [r.into(), g.into(), b.into()]
}

/// Up to 255 colours for these counts: the flat areas exactly, the rest
/// (mostly smoothed edges) by median cut.
fn palette(counts: &HashMap<u32, u64>) -> Vec<u32> {
    let mut colors: Vec<(u32, u64)> = counts.iter().map(|(&c, &n)| (c, n)).collect();
    colors.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if colors.len() <= 255 {
        return colors.into_iter().map(|(c, _)| c).collect();
    }
    let total: u64 = colors.iter().map(|c| c.1).sum();
    let flat = colors.iter().take(128).take_while(|c| c.1 > total / 2000).count();
    let mut chosen: Vec<u32> = colors[..flat].iter().map(|c| c.0).collect();
    let mut boxes = vec![colors.split_off(flat)];
    while chosen.len() + boxes.len() < 255 {
        // Split the box whose colours spread furthest, weighted by use.
        let spread = |part: &[(u32, u64)]| {
            (0..3).map(|channel| {
                let values = part.iter().map(|c| channels(c.0)[channel]);
                (values.clone().max().unwrap_or(0) - values.min().unwrap_or(0), channel)
            }).max().unwrap_or((0, 0))
        };
        let Some((index, _, channel)) = boxes.iter().enumerate()
            .filter(|(_, part)| part.len() > 1)
            .map(|(index, part)| {
                let (range, channel) = spread(part);
                let weight = (part.iter().map(|c| c.1).sum::<u64>() as f64).sqrt();
                (index, f64::from(range) * weight, channel)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
        else { break };
        let mut part = boxes.swap_remove(index);
        part.sort_unstable_by_key(|c| (channels(c.0)[channel], c.0));
        let half = part.iter().map(|c| c.1).sum::<u64>() / 2;
        let mut seen = 0;
        let cut = part.iter().position(|c| {
            seen += c.1;
            seen >= half
        }).unwrap_or(0).clamp(1, part.len() - 1);
        let rest = part.split_off(cut);
        boxes.push(part);
        boxes.push(rest);
    }
    for part in boxes.iter().filter(|part| !part.is_empty()) {
        let weight: u64 = part.iter().map(|c| c.1).sum();
        let mean = |channel: usize| (part.iter().map(|c| channels(c.0)[channel] as u64 * c.1).sum::<u64>() / weight) as u8;
        chosen.push(u32::from_be_bytes([0, mean(0), mean(1), mean(2)]));
    }
    chosen
}

/// Palette index meaning "as the frame before".
const SAME: u8 = 255;

/// The changed rectangle of `next` over `shown`, unchanged pixels inside it
/// transparent; `None` when nothing changed.
fn difference(shown: &[u8], next: &[u8], width: usize) -> Option<(usize, usize, usize, usize, Vec<u8>)> {
    let (mut left, mut top, mut right, mut bottom) = (width, usize::MAX, 0, 0);
    for (i, (a, b)) in shown.iter().zip(next).enumerate() {
        if a != b {
            let (x, y) = (i % width, i / width);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = y;
        }
    }
    if top == usize::MAX {
        return None;
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    let mut pixels = Vec::with_capacity(w * h);
    for y in top..=bottom {
        for x in left..=right {
            let i = y * width + x;
            pixels.push(if shown[i] == next[i] { SAME } else { next[i] });
        }
    }
    Some((left, top, w, h, pixels))
}

fn color_of(text: &str) -> Option<[u8; 3]> {
    match tokens(text).1.as_slice() {
        [(Token::Color(rgb), written)] if *written == text => Some(*rgb),
        _ => None,
    }
}

/// Draw a specification: `{frames, width?, loop?, background?}`.
pub fn render(spec: &Map<String, Value>, read: &dyn Fn(&str) -> Result<String>) -> Result<Animation> {
    let repeats = match spec.get("loop").filter(|v| !v.is_null()) {
        None => true,
        Some(value) => value.as_bool().ok_or_else(|| bad("loop must be true or false"))?,
    };
    let background = match spec.get("background").filter(|v| !v.is_null()) {
        None => [255; 3],
        Some(value) => value.as_str().and_then(color_of).ok_or_else(|| bad("background must be a #rrggbb colour"))?,
    };
    let asked = match spec.get("width").filter(|v| !v.is_null()) {
        None => None,
        Some(value) => Some(value.as_u64().filter(|w| (64..=u64::from(MAX_SIDE)).contains(w))
            .ok_or_else(|| bad("width must be between 64 and 1600 pixels"))? as u32),
    };
    let keys = keyframes(spec, read)?;
    let shown = sequence(&keys, repeats)?;

    let first = tree(&shown[0].0, 0)?;
    let size = (first.size().width(), first.size().height());
    // Twice the drawing's own size stays sharp on dense screens.
    let fit = |width: u32| {
        let width = width.min((MAX_SIDE as f32 * size.0 / size.1) as u32).max(1);
        (width, ((width as f32 * size.1 / size.0).round() as u32).clamp(1, MAX_SIDE))
    };
    let (mut width, mut height) = fit(asked.unwrap_or(((size.0 * 2.0).round() as u32).min(1280)));
    // The app animates a GIF only while its frames fit this much memory.
    let memory = |w: u32, h: u32| w as usize * h as usize * 4 * shown.len();
    if memory(width, height) > crate::gif::MAX_FRAMES_BYTES && shown.len() > 1 {
        let smaller = (f64::from(width) * (crate::gif::MAX_FRAMES_BYTES as f64 / memory(width, height) as f64).sqrt()) as u32 - 1;
        if asked.is_some() {
            return Err(bad(format!("{} frames at {width}×{height} are too many for the app to animate; use width {smaller} or fewer frames", shown.len())));
        }
        (width, height) = fit(smaller);
    }

    let mut counts = HashMap::<u32, u64>::new();
    for (at, (svg, _)) in shown.iter().enumerate() {
        let pixels = draw(svg, at, width, height, size, background)?;
        for run in pixels.chunk_by(|a, b| a == b) {
            *counts.entry(run[0]).or_default() += run.len() as u64;
        }
    }
    let colors = palette(&counts);
    let mut nearest = HashMap::<u32, u8>::new();
    let mut index = |color: u32| {
        *nearest.entry(color).or_insert_with(|| {
            let want = channels(color);
            colors.iter().enumerate().min_by_key(|(_, &c)| {
                let have = channels(c);
                let d = [want[0] - have[0], want[1] - have[1], want[2] - have[2]];
                2 * d[0] * d[0] + 4 * d[1] * d[1] + 3 * d[2] * d[2]
            }).map_or(0, |(i, _)| i as u8)
        })
    };
    let mut table = vec![0u8; 256 * 3];
    for (i, color) in colors.iter().enumerate() {
        table[i * 3..i * 3 + 3].copy_from_slice(&color.to_be_bytes()[1..]);
    }

    let failed = |error: gif::EncodingError| bad(format!("Could not encode the GIF: {error}"));
    let mut bytes = Vec::new();
    let mut frames = 0;
    let mut duration = 0;
    {
        let mut encoder = gif::Encoder::new(&mut bytes, width as u16, height as u16, &table).map_err(failed)?;
        if repeats && shown.len() > 1 {
            encoder.set_repeat(gif::Repeat::Infinite).map_err(failed)?;
        }
        let mut canvas: Vec<u8> = Vec::new();
        // Held back until the next differing frame, so holds merge into it.
        let mut pending: Option<gif::Frame<'static>> = None;
        for (at, (svg, delay)) in shown.iter().enumerate() {
            let next: Vec<u8> = draw(svg, at, width, height, size, background)?.into_iter().map(&mut index).collect();
            let hundredths = ((delay + 5) / 10).max(2) as u16;
            duration += u64::from(hundredths) * 10;
            let changed = if canvas.is_empty() {
                Some((0, 0, width as usize, height as usize, next.clone()))
            } else {
                difference(&canvas, &next, width as usize)
            };
            match (changed, pending.as_mut()) {
                (None, Some(held)) => held.delay = held.delay.saturating_add(hundredths),
                (Some((left, top, w, h, pixels)), _) => {
                    if let Some(done) = pending.take() {
                        encoder.write_frame(&done).map_err(failed)?;
                    }
                    pending = Some(gif::Frame {
                        left: left as u16,
                        top: top as u16,
                        width: w as u16,
                        height: h as u16,
                        delay: hundredths,
                        transparent: (!canvas.is_empty()).then_some(SAME),
                        dispose: gif::DisposalMethod::Keep,
                        buffer: Cow::Owned(pixels),
                        ..gif::Frame::default()
                    });
                    frames += 1;
                    canvas = next;
                }
                (None, None) => {}
            }
        }
        if let Some(done) = pending {
            encoder.write_frame(&done).map_err(failed)?;
        }
    }
    if bytes.len() > MAX_GIF {
        return Err(bad(format!("The GIF would be {} MB, over the 8 MB limit; use a smaller width, fewer tween frames or less moving at once", bytes.len() / 1_000_000 + 1)));
    }
    Ok(Animation { gif: bytes, width, height, frames, duration_ms: duration })
}

/// The frames of a GIF laid out in a grid (or any other picture, scaled to be
/// looked at), as PNG, with what is shown.
pub fn sheet(name: &str, bytes: &[u8]) -> Result<(Vec<u8>, Map<String, Value>)> {
    let broken = |_| bad("This picture could not be decoded");
    let mime = reze_portable::sniff_image(bytes);
    let (picture, facts) = if mime == Some("image/gif") {
        let (w, h, count) = reze_portable::gif_frames(bytes).ok_or_else(|| bad("This GIF is damaged or cut short"))?;
        if u32::from(w) > 4096 || u32::from(h) > 4096 || count == 0 || count > 2000
            || usize::from(w) * usize::from(h) * count > 500_000_000
        {
            return Err(bad("This GIF is too large to lay out; extract it instead"));
        }
        let cells = count.min(12);
        let picked: Vec<usize> = (0..cells).map(|i| if cells == 1 { 0 } else { i * (count - 1) / (cells - 1) }).collect();
        let columns = if cells <= 2 { cells } else if cells <= 9 { 3 } else { 4 } as u32;
        let cell_w = (1600 / columns).min(u32::from(w)).max(1);
        let cell_h = (cell_w * u32::from(h) / u32::from(w).max(1)).max(1);
        let gap = 6;
        let rows = (cells as u32).div_ceil(columns);
        let mut grid = image::RgbaImage::from_pixel(columns * (cell_w + gap) - gap, rows * (cell_h + gap) - gap, image::Rgba([255, 0, 255, 255]));
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(broken)?;
        let (mut time, mut next, mut shown) = (0u64, 0, Vec::new());
        for (number, frame) in decoder.into_frames().enumerate() {
            let frame = frame.map_err(broken)?;
            let (numerator, denominator) = frame.delay().numer_denom_ms();
            if picked.get(next) == Some(&number) {
                let small = image::imageops::thumbnail(frame.buffer(), cell_w, cell_h);
                let cell = next as u32;
                image::imageops::replace(&mut grid, &small, i64::from((cell % columns) * (cell_w + gap)), i64::from((cell / columns) * (cell_h + gap)));
                shown.push(json!({"frame": number, "at_ms": time}));
                next += 1;
            }
            time += u64::from(numerator / denominator.max(1));
        }
        (image::DynamicImage::ImageRgba8(grid), json!({"width": w, "height": h, "frames": count, "duration_ms": time,
            "sheet": "frames left to right, top to bottom", "shown": shown}))
    } else if mime.is_none() && name.to_ascii_lowercase().ends_with(".svg") {
        let svg = std::str::from_utf8(bytes).map_err(|_| bad("This SVG is not text"))?;
        let (png, width, height) = crate::snapshot::raster_within(svg, 4.0, false, 1200.0, MAX_GIF)
            .ok_or_else(|| bad("This SVG could not be drawn"))?;
        return Ok((png, json!({"width": width, "height": height}).as_object().cloned().unwrap_or_default()));
    } else {
        let (w, h) = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_dimensions().map_err(broken)?;
        if w > 8192 || h > 8192 {
            return Err(bad("This picture is too large to show; extract it instead"));
        }
        let decoded = image::load_from_memory(bytes).map_err(broken)?;
        let small = if w > 1200 || h > 1200 { decoded.thumbnail(1200, 1200) } else { decoded };
        (small, json!({"width": w, "height": h}))
    };
    let mut png = Vec::new();
    picture.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).map_err(broken)?;
    Ok((png, facts.as_object().cloned().unwrap_or_default()))
}

/// The name a new animation is attached under.
pub fn file_name(name: Option<&str>) -> Result<String> {
    let name = name.filter(|n| !n.is_empty()).unwrap_or("animation.gif");
    let name = match Path::new(name).extension() {
        None => format!("{name}.gif"),
        Some(extension) if extension.eq_ignore_ascii_case("gif") => name.to_owned(),
        Some(_) => return Err(bad("An animation's name must end in .gif")),
    };
    if !reze_portable::new_asset_name(&format!("assets/{name}")) {
        return Err(bad("Asset name must be a simple filename (letters, digits, dot, underscore, hyphen)"));
    }
    Ok(name)
}

/// The animation as a file, for attaching by the ordinary road.
pub fn staged(animation: &Animation, name: &str) -> Result<(tempfile::TempDir, std::path::PathBuf)> {
    let folder = tempfile::tempdir()?;
    let path = store::canonical(folder.path())?.join(name);
    std::fs::write(&path, &animation.gif)?;
    Ok((folder, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: &str, fill: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect x="{x}" y="10" width="20" height="20" fill="{fill}"/></svg>"#)
    }

    #[test]
    fn numbers_and_colours_tween_and_markup_must_match() {
        let half = between(&frame("0", "#000000"), &frame("40", "#ff0000"), 0.5).unwrap();
        assert_eq!(half, frame("20", "#800000"));
        assert_eq!(between(r#"<path d="M10-5"/>"#, r#"<path d="M10 5"/>"#, 0.5), None);
        assert_eq!(between(r#"<path d="M10-5"/>"#, r#"<path d="M10-15"/>"#, 0.5).unwrap(), r#"<path d="M10-10"/>"#);
        assert_eq!(between(r#"<path d="M10-4"/>"#, r#"<path d="M10-0"/>"#, 1.0).unwrap(), r#"<path d="M10 0"/>"#);
        assert_eq!(between("<text>1</text>", "<text>4</text>", 0.5).unwrap(), "<text>3</text>");
        assert_eq!(between("<a/>", "<b/>", 0.5), None);
        assert_eq!(between(r##"<use href="#abc"/>"##, r##"<use href="#abc"/>"##, 0.5).unwrap(), r##"<use href="#abc"/>"##);
    }

    #[test]
    fn frames_become_a_looping_gif_with_holds_merged() {
        let spec = json!({"frames": [
            {"svg": frame("0", "#cc3344"), "delay_ms": 500, "tween": 3},
            {"svg": frame("40", "#cc3344"), "delay_ms": 300},
            {"svg": frame("40", "#cc3344"), "delay_ms": 200},
        ]});
        let none = |_: &str| Err(bad("no files"));
        let made = render(spec.as_object().unwrap(), &none).unwrap();
        assert_eq!((made.width, made.height, made.frames, made.duration_ms), (160, 80, 5, 1120));
        assert_eq!(reze_portable::gif_frames(&made.gif), Some((160, 80, 5)));
        let (png, facts) = sheet("a.gif", &made.gif).unwrap();
        assert!(png.starts_with(b"\x89PNG") && facts["frames"] == 5);
        // The last shown frame matches what a decoder composes.
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(&made.gif)).unwrap();
        let last = decoder.into_frames().collect_frames().unwrap().pop().unwrap();
        assert_eq!(last.buffer().get_pixel(100, 40).0, [0xcc, 0x33, 0x44, 255]);
        assert_eq!(last.buffer().get_pixel(10, 40).0, [255, 255, 255, 255]);
        for wrong in [json!({}), json!({"frames": []}), json!({"frames": [{"svg": "<svg"}]}), json!({"frames": [{"svg": frame("0", "#000"), "delay_ms": 1}]}),
            json!({"frames": [{"svg": frame("0", "#000"), "tween": 2}], "loop": false}), json!({"frames": [{"svg": frame("0", "#000")}], "width": 9000})]
        {
            assert!(render(wrong.as_object().unwrap(), &none).is_err(), "{wrong}");
        }
    }
}
