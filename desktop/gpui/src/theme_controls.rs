//! Settings › Appearance pieces from GTK's `appearance.rs`: theme colour
//! swatches drawn by kind (the desktop's accent split on the diagonal, Reze
//! red's four tones, Material's palette swatch, the Lazy Sunday cat, a hue
//! wheel for Custom), and the Custom theme card: presets, the active theme,
//! Import theme…, Export template… and the authoring guide.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, svg, AnyElement, Div, Hsla, RenderImage};
use serde_json::{json, Value};

use crate::palette::Palette;
use crate::seed::{self, Rgb};

/// What a swatch shows (GTK's `Kind`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    System,
    Reze,
    Mono,
    Multi,
    Cat,
    Custom,
}

pub fn kind(id: &str) -> Kind {
    match id {
        "system" => Kind::System,
        "red" => Kind::Reze,
        "blueprint" | "lagoon" | "fuchsia" | "marigold" => Kind::Multi,
        "lazy-sunday" => Kind::Cat,
        "custom" => Kind::Custom,
        _ => Kind::Mono,
    }
}

fn hex(color: &str) -> Option<Rgb> {
    seed::seed_of(color)
}

fn fill(color: Rgb) -> Hsla {
    rgb(color).into()
}

/// The colours a swatch is painted with, as GTK's `swatch_colors`.
fn colors(id: &str, kind: Kind, dark: bool, p: &Palette) -> Vec<Rgb> {
    let seeded = |seed_hex: &str, roles: &[&str]| -> Vec<Rgb> {
        seed::seed_of(seed_hex)
            .map(|seed_value| roles.iter().filter_map(|role| seed::role(seed_value, dark, role)).filter_map(|value| hex(&value)).collect())
            .unwrap_or_default()
    };
    match kind {
        Kind::Reze => seeded(crate::theme::DEFAULT_SEED, &["primary", "secondary-container", "tertiary", "surface-high"]),
        Kind::Mono => crate::theme::ACCENT_SEEDS.iter().find(|(name, _)| *name == id).map(|(_, seed_hex)| seeded(seed_hex, &["primary"])).unwrap_or_default(),
        Kind::System => {
            let sample = Palette::resolve(&json!({ "accent": "system", "scheme": if dark { "dark" } else { "light" } }), dark);
            vec![to_rgb(sample.primary), to_rgb(sample.primary_container)]
        }
        Kind::Multi | Kind::Cat => {
            let Some(doc) = crate::theme::palette(id) else { return Vec::new() };
            let colors = &doc["variants"][if dark { "dark" } else { "light" }]["colors"];
            let roles: &[&str] = if kind == Kind::Cat { &["primary-container", "on-primary-container"] } else { &["primary", "heading", "surface-high"] };
            let found: Vec<Rgb> = roles.iter().filter_map(|role| colors[*role].as_str().and_then(hex)).collect();
            if found.is_empty() { vec![to_rgb(p.primary)] } else { found }
        }
        Kind::Custom => Vec::new(),
    }
}

fn to_rgb(color: Hsla) -> Rgb {
    let rgba = color.to_rgb();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b)
}

thread_local! {
    static DRAWN: RefCell<HashMap<(String, bool), Option<Arc<RenderImage>>>> = RefCell::new(HashMap::new());
}

/// The cat and hue-wheel swatches, drawn once as SVG (GTK draws them with
/// cairo).
fn drawn(key: &str, dark: bool, svg_text: impl FnOnce() -> String) -> Option<Arc<RenderImage>> {
    DRAWN.with(|cache| {
        cache
            .borrow_mut()
            .entry((key.to_owned(), dark))
            .or_insert_with(|| crate::render_cache::svg_png(&svg_text(), (SIZE as f64, SIZE as f64), 2.0).and_then(|png| crate::pictures::png(&Arc::new(png))))
            .clone()
    })
}

const SIZE: f32 = 40.0;

fn css(color: Rgb) -> String {
    format!("#{color:06x}")
}

/// GTK's sleepy cat face on a 24-unit grid.
fn cat_svg(fur: Rgb, face: Rgb) -> String {
    let scale = SIZE / 28.0;
    let offset = SIZE / 2.0 - 12.0 * scale;
    let (fur, face) = (css(fur), css(face));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIZE}" height="{SIZE}" viewBox="0 0 {SIZE} {SIZE}"><rect width="{SIZE}" height="{SIZE}" fill="{fur}"/><g transform="translate({offset} {offset}) scale({scale})"><g fill="{face}"><path d="M4.4 11 L5 3.4 L10.4 7.4 Z M19.6 11 L19 3.4 L13.6 7.4 Z"/><ellipse cx="12" cy="13.6" rx="8.2" ry="6.6"/></g><path d="M5 15.2 L1.4 14.4 M5.2 16.6 L1.8 17.6 M19 15.2 L22.6 14.4 M18.8 16.6 L22.2 17.6" stroke="{face}" stroke-width="0.7" stroke-linecap="round" fill="none"/><path d="M7.4 13.6 A1.7 1.7 0 0 0 9.8 13.6 M14.2 13.6 A1.7 1.7 0 0 0 16.6 13.6" stroke="{fur}" stroke-width="1.2" fill="none"/><path d="M11 15.4 L13 15.4 L12 16.6 Z" fill="{fur}"/></g></svg>"#
    )
}

fn hsv(hue: f64, saturation: f64, value: f64) -> Rgb {
    let chroma = value * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = value - chroma;
    let channel = |c: f64| ((c + m) * 255.0).round() as u32;
    (channel(r) << 16) | (channel(g) << 8) | channel(b)
}

/// GTK's Custom swatch: a hue wheel.
fn wheel_svg(dark: bool) -> String {
    let c = SIZE / 2.0;
    let radius = SIZE;
    let mut wedges = String::new();
    for step in 0..36 {
        let hue = f64::from(step) * 10.0;
        let color = hsv(hue, if dark { 0.5 } else { 0.62 }, if dark { 0.92 } else { 0.84 });
        let from = (hue - 90.0).to_radians();
        let to = from + 10.5_f64.to_radians();
        let (x1, y1) = (f64::from(c) + f64::from(radius) * from.cos(), f64::from(c) + f64::from(radius) * from.sin());
        let (x2, y2) = (f64::from(c) + f64::from(radius) * to.cos(), f64::from(c) + f64::from(radius) * to.sin());
        wedges.push_str(&format!(r#"<path d="M{c} {c} L{x1:.2} {y1:.2} A{radius} {radius} 0 0 1 {x2:.2} {y2:.2} Z" fill="{}"/>"#, css(color)));
    }
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIZE}" height="{SIZE}" viewBox="0 0 {SIZE} {SIZE}">{wedges}</svg>"#)
}

fn multi_svg(top: Rgb, left: Rgb, right: Rgb) -> String {
    let half = SIZE / 2.0;
    let (top, left, right) = (css(top), css(left), css(right));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIZE}" height="{SIZE}" viewBox="0 0 {SIZE} {SIZE}"><defs><clipPath id="c"><circle cx="{half}" cy="{half}" r="{half}"/></clipPath></defs><g clip-path="url(#c)"><rect width="{SIZE}" height="{half}" fill="{top}"/><rect y="{half}" width="{half}" height="{half}" fill="{left}"/><rect x="{half}" y="{half}" width="{half}" height="{half}" fill="{right}"/></g></svg>"#
    )
}

fn quarters_svg(tl: Rgb, tr: Rgb, bl: Rgb, br: Rgb) -> String {
    let half = SIZE / 2.0;
    let (tl, tr, bl, br) = (css(tl), css(tr), css(bl), css(br));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIZE}" height="{SIZE}" viewBox="0 0 {SIZE} {SIZE}"><defs><clipPath id="c"><circle cx="{half}" cy="{half}" r="{half}"/></clipPath></defs><g clip-path="url(#c)"><rect width="{half}" height="{half}" fill="{tl}"/><rect x="{half}" width="{half}" height="{half}" fill="{tr}"/><rect y="{half}" width="{half}" height="{half}" fill="{bl}"/><rect x="{half}" y="{half}" width="{half}" height="{half}" fill="{br}"/></g></svg>"#
    )
}

/// A theme colour swatch, as GTK draws it, round, with the check on a
/// surface dot when chosen.
pub fn swatch(id: &str, chosen: bool, dark: bool, p: &Palette) -> Div {
    let kind = kind(id);
    let colors = colors(id, kind, dark, p);
    let face = div().size(px(SIZE)).rounded_full().overflow_hidden().relative().flex();
    let face = match (kind, colors.as_slice()) {
        (Kind::Custom, _) => match drawn("custom", dark, || wheel_svg(dark)) {
            Some(image) => face.child(img(image).size(px(SIZE)).rounded_full()),
            None => face.bg(p.primary),
        },
        (Kind::Cat, [fur, ink, ..]) => {
            let (fur, ink) = (*fur, *ink);
            match drawn(&format!("cat-{fur:06x}-{ink:06x}"), dark, || cat_svg(fur, ink)) {
                Some(image) => face.child(img(image).size(px(SIZE)).rounded_full()),
                None => face.bg(fill(fur)),
            }
        }
        // Split on the diagonal: the desktop's accent and its container.
        (Kind::System, [primary, container, ..]) => face.bg(linear_gradient(135.0, linear_color_stop(fill(*primary), 0.5), linear_color_stop(fill(*container), 0.5))),
        // Material's palette swatch: a half and two quarters, cleanly circular.
        (Kind::Multi, [top, left, right, ..]) => {
            let (top, left, right) = (*top, *left, *right);
            match drawn(&format!("multi-{top:06x}-{left:06x}-{right:06x}"), dark, || multi_svg(top, left, right)) {
                Some(image) => face.child(img(image).size(px(SIZE)).rounded_full()),
                None => face.bg(fill(top)),
            }
        }
        // Four tones of one seed, in quarters, cleanly circular.
        (Kind::Reze, [primary, secondary, tertiary, surface, ..]) => {
            let (primary, secondary, tertiary, surface) = (*primary, *secondary, *tertiary, *surface);
            match drawn(&format!("reze-{primary:06x}-{tertiary:06x}-{secondary:06x}-{surface:06x}"), dark, || quarters_svg(primary, tertiary, secondary, surface)) {
                Some(image) => face.child(img(image).size(px(SIZE)).rounded_full()),
                None => face.bg(fill(primary)),
            }
        }
        (_, [solid, ..]) => face.bg(fill(*solid)),
        _ => face.bg(p.primary),
    };
    let face = face.border_1().border_color(gpui::hsla(0.0, 0.0, 0.5, 0.22)).when(chosen && kind != Kind::Cat, |d| {
        d.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(22.0)).rounded_full().bg(p.surface).flex().items_center().justify_center().child(svg().path("icons/Check.svg").size(px(15.0)).text_color(p.text))),
        )
    });
    div()
        .size(px(SIZE + 8.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_2()
        .border_color(if chosen && kind == Kind::Cat { p.text } else { gpui::transparent_black() })
        .child(face)
}

/// The line under the swatches (GTK's `Swatches::mark`): the chosen
/// colour's name and what kind of theme it is.
pub fn caption(id: &str) -> String {
    use crate::i18n::tr;
    let label = crate::theme::ACCENTS.iter().find(|(known, _)| *known == id).map_or("Custom", |(_, label)| label);
    // A hex seed is the Custom swatch.
    let kind = if seed::seed_of(id).is_some() { Kind::Custom } else { kind(id) };
    let label = if kind == Kind::Custom { "Custom" } else { label };
    let kind = match kind {
        Kind::System => tr("Follows your desktop"),
        Kind::Reze => tr("Reze palette"),
        Kind::Mono => tr("Material palette from one color"),
        Kind::Multi => tr("Multicolor palette"),
        Kind::Cat => tr("Cozy cats behind your notes"),
        Kind::Custom => tr("Your own color"),
    };
    format!("{} · {kind}", tr(label))
}

#[test]
fn captions_name_the_colour_and_its_kind() {
    assert_eq!(caption("red"), "Reze red · Reze palette");
    assert_eq!(caption("#336699"), "Custom · Your own color");
    assert_eq!(caption("lazy-sunday"), "Lazy Sunday · Cozy cats behind your notes");
}

/// The meow GTK, AppKit and Windows play when the Lazy Sunday cats arrive.
const MEOW: &[u8] = include_bytes!("../../windows-native/src/meow.wav");

/// One short meow, played by the system; silent when nothing can play it.
#[cfg(windows)]
pub fn meow() {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    // SND_ASYNC | SND_NODEFAULT | SND_MEMORY.
    // SAFETY: the sound is a whole WAV file that lives as long as the program.
    unsafe { PlaySoundW(MEOW.as_ptr().cast(), std::ptr::null_mut(), 0x0007) };
}

#[cfg(not(windows))]
pub fn meow() {
    // The desktop's event sounds switched off (GTK's `gtk-enable-event-sounds`).
    let silenced = std::env::var_os("HOME")
        .and_then(|home| std::fs::read_to_string(PathBuf::from(home).join(".config/gtk-4.0/settings.ini")).ok())
        .and_then(|text| crate::gtk_ini::get(&text, "Settings", "gtk-enable-event-sounds"))
        .is_some_and(|value| value == "0" || value.eq_ignore_ascii_case("false"));
    if silenced {
        return;
    }
    let Some(path) = crate::youtube::cache_root().map(|root| root.join("reze/meow.wav")) else { return };
    std::thread::spawn(move || {
        if !path.is_file() {
            let written = path.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_ok()) && std::fs::write(&path, MEOW).is_ok();
            if !written {
                return;
            }
        }
        let players: &[&str] = if cfg!(target_os = "macos") { &["afplay"] } else { &["pw-play", "paplay", "aplay"] };
        for player in players {
            if std::process::Command::new(player).arg(&path).status().is_ok_and(|status| status.success()) {
                break;
            }
        }
    });
}

/// The preset themes GTK bundles.
pub fn presets() -> &'static [Value] {
    static PRESETS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    PRESETS.get_or_init(|| {
        [include_str!("../../../public/themes/lazy-sunday-cats.supermd-theme.json")].iter().filter_map(|text| serde_json::from_str(text).ok()).collect()
    })
}

/// A theme file under 2 MB, checked by the shared engine's validator, as
/// GTK's `import` runs `smd-engine validate-theme`.
pub fn import(path: &std::path::Path) -> Result<Value, String> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let text = std::fs::metadata(path)
        .ok()
        .filter(|meta| meta.len() <= LIMIT)
        .and_then(|_| std::fs::read_to_string(path).ok())
        .ok_or_else(|| crate::i18n::tr("Choose a theme JSON file under 2 MB.").to_owned())?;
    let response: Value = serde_json::from_str(&smd_core::theme::response(&text)).map_err(|_| crate::i18n::tr("Could not validate the theme.").to_owned())?;
    if response["theme"].is_object() {
        return Ok(response["theme"].clone());
    }
    Err(response["error"].as_str().map_or_else(|| crate::i18n::tr("Could not validate the theme.").to_owned(), str::to_owned))
}

/// Where Export template… suggests saving, and the name.
pub fn export_target(value: &Value) -> (Value, String) {
    let theme = crate::theme::document(value);
    let name = format!("{}.json", theme["name"].as_str().unwrap_or("My theme").replace(['/', '\\'], "-"));
    (theme, name)
}

/// The authoring guide, written where GTK writes it, to open as a note.
pub fn guide_path() -> std::io::Result<PathBuf> {
    let folder = crate::youtube::cache_root().ok_or_else(|| std::io::Error::other("no cache folder"))?.join(if cfg!(target_os = "macos") { "Reze" } else { "reze" });
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("Theme authoring guide.md");
    std::fs::write(&path, crate::theme::GUIDE)?;
    Ok(path)
}

/// The name a theme document shows as.
pub fn name(theme: &Value) -> &str {
    theme["name"].as_str().unwrap_or(crate::i18n::tr("Imported theme"))
}

#[allow(dead_code)]
fn unused(_: AnyElement) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_swatch_has_colours() {
        let p = Palette::resolve(&json!({}), true);
        for (id, _) in crate::theme::ACCENTS {
            let kind = kind(id);
            if kind == Kind::Custom {
                continue;
            }
            for dark in [false, true] {
                assert!(!colors(id, kind, dark, &p).is_empty(), "{id}");
            }
        }
    }

    #[test]
    fn the_bundled_preset_validates() {
        let dir = std::env::temp_dir().join(format!("reze-theme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cats.json");
        std::fs::write(&file, include_str!("../../../public/themes/lazy-sunday-cats.supermd-theme.json")).unwrap();
        assert!(import(&file).unwrap()["variants"].is_object());
        std::fs::write(&file, "{\"format\":\"nope\"}").unwrap();
        assert!(import(&file).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
