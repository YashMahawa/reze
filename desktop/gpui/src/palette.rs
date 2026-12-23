//! The colours one window paints with, resolved from the shared appearance
//! settings (`theme`): Material roles from the chosen accent or palette,
//! the theme's own extras (heading, link, code), and the scheme.

use gpui::{rgb, Hsla};
use serde_json::Value;

use crate::theme;

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub scheme: &'static str,
    pub dark: bool,
    pub surface: Hsla,
    pub surface_low: Hsla,
    pub surface_high: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub outline: Hsla,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub primary_container: Hsla,
    pub on_primary_container: Hsla,
    pub secondary_container: Hsla,
    pub on_secondary_container: Hsla,
    pub tertiary: Hsla,
    pub tertiary_container: Hsla,
    pub on_tertiary_container: Hsla,
    pub heading: Hsla,
    pub link: Hsla,
    pub code_bg: Hsla,
    pub code_text: Hsla,
    pub code_border: Hsla,
    pub selection: Hsla,
    pub find: Hsla,
    /// The page's background pattern, when the palette has one.
    pub pattern: Option<Pattern>,
    pub artwork: crate::artwork::Artwork,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub kind: String,
    pub color: Hsla,
    pub spacing: f32,
    /// Degrees: the stripes' and the gradient's direction, the paws' turn.
    pub angle: f32,
    /// A paw print's width.
    pub size: f32,
}

fn color(value: u32) -> Hsla {
    rgb(value).into()
}

impl Palette {
    pub fn resolve(value: &Value, system_dark: bool) -> Self {
        Self::with_scheme(value, theme::scheme(value, system_dark))
    }

    pub fn with_scheme(value: &Value, scheme: &'static str) -> Self {
        let dark = scheme != "light";
        // The System accent takes the desktop's Material palette where one
        // is found (Caelestia's, as GTK's `system_color`); any role it
        // leaves out, and every role elsewhere, paints in Reze red.
        let fallback = serde_json::json!({ "scheme": scheme, "accent": "red" });
        let role = |name: &str| {
            theme::role(value, scheme, name)
                .or_else(|| theme::role(&fallback, scheme, name))
        };
        let pick = |name: &str, default: u32| color(role(name).unwrap_or(default));
        let surface = pick("surface", if dark { 0x1a1111 } else { 0xfff8f7 });
        let text = pick("text", if dark { 0xf1dedc } else { 0x231918 });
        let primary = pick("primary", if dark { 0xffb4a9 } else { 0xc42424 });
        let surface_high = pick("surface-high", if dark { 0x322827 } else { 0xf5dddb });
        // A theme's own soft code fill, else GTK's raised surface.
        let code_bg = theme::role(value, scheme, "code-bg")
            .or_else(|| theme::code_background(value, scheme))
            .or_else(|| theme::code_background(&fallback, scheme))
            .map(color)
            .unwrap_or(surface_high);
        let selection = Self::alpha(primary, selection_alpha(surface, primary, text));
        let mut find = pick("tertiary", 0x775a0b);
        find.a = 0.32;
        let pattern = theme_pattern(value, scheme);
        let mut palette = Self {
            scheme,
            dark,
            surface,
            surface_low: pick("surface-low", if dark { 0x231918 } else { 0xfff0ee }),
            surface_high,
            text,
            muted: pick("muted", if dark { 0xd8c2bf } else { 0x534341 }),
            outline: pick("outline", if dark { 0x534341 } else { 0xd8c2bf }),
            primary,
            on_primary: pick("on-primary", if dark { 0x690003 } else { 0xffffff }),
            primary_container: pick("primary-container", if dark { 0x93000a } else { 0xffdad5 }),
            on_primary_container: pick("on-primary-container", if dark { 0xffdad5 } else { 0x410001 }),
            secondary_container: pick("secondary-container", if dark { 0x5d3f3b } else { 0xffdad5 }),
            on_secondary_container: pick("on-secondary-container", if dark { 0xffdad5 } else { 0x2c1512 }),
            tertiary: pick("tertiary", if dark { 0xe2c28c } else { 0x705c2e }),
            tertiary_container: pick("tertiary-container", if dark { 0x574419 } else { 0xfcdfa6 }),
            on_tertiary_container: pick("on-tertiary-container", if dark { 0xfcdfa6 } else { 0x261900 }),
            heading: role("heading").map(color).unwrap_or(text),
            link: role("link").map(color).unwrap_or(primary),
            code_bg,
            code_text: role("code-text").map(color).unwrap_or(text),
            code_border: role("code-border").map(color).unwrap_or(surface_high),
            selection,
            find,
            pattern,
            artwork: crate::artwork::Artwork::resolve(value, scheme),
        };
        if !dark {
            palette.soften(value);
        }
        palette.separate();
        palette
    }

    /// Light pages without glare: ink a step off black, a pattern that can
    /// be seen, and warm neutral paper for the default theme.
    fn soften(&mut self, value: &Value) {
        let custom = value["theme"]["variants"].is_object();
        if theme::accent(value) == "red" && !custom {
            // Warm cream rather than pink or white.
            self.surface = color(0xf5ece3);
            self.surface_low = color(0xeee2d8);
            self.surface_high = color(0xe6d6ca);
            self.outline = color(0xd3c1b6);
            self.code_bg = color(0xece1d8);
            self.code_border = color(0xdccbc0);
            self.secondary_container = color(0xf3d3cb);
            self.selection = Self::alpha(self.primary, selection_alpha(self.surface, self.primary, self.text));
        } else if !custom && self.surface.l > 0.94 {
            // A near-white paper takes its theme's colour: the page a clear
            // tint, the bars and cards a step deeper.
            let (paper, deep, ink) = (self.surface, self.surface_high, self.text);
            let shade = |under: Hsla, tint: f32, dim: f32| under.blend(Self::alpha(deep, tint)).blend(Self::alpha(ink, dim));
            self.surface = shade(paper, 0.45, 0.025);
            self.surface_low = shade(self.surface_low, 0.6, 0.03);
            self.surface_high = shade(deep, 0.0, 0.05);
            self.code_bg = shade(paper, 0.75, 0.025);
            self.code_border = shade(deep, 0.0, 0.09);
            self.selection = Self::alpha(self.primary, selection_alpha(self.surface, self.primary, self.text));
        }
        for ink in [&mut self.text, &mut self.heading, &mut self.code_text] {
            if crate::svg_theme::contrast(Self::bytes(*ink).map(f64::from), Self::bytes(self.surface).map(f64::from)) > 11.0 {
                *ink = self.surface.blend(Self::alpha(*ink, 0.9));
            }
        }
        if let Some(pattern) = &mut self.pattern {
            // Small dots cover far less than lines, so they need more.
            let boost = if pattern.kind == "dots" { 3.0 } else { 1.8 };
            pattern.color.a = (pattern.color.a * boost).min(0.25);
        }
    }

    /// Button fills and card outlines that can be told from the page and the
    /// bars in every theme, keeping their hue: the accent is mixed in until
    /// they are.
    fn separate(&mut self) {
        let grounds = [self.surface, self.surface_low];
        self.secondary_container = stand_out(self.secondary_container, self.primary, &grounds, FILL_CONTRAST);
        self.outline = stand_out(self.outline, self.primary, &grounds, LINE_CONTRAST);
    }

    /// `color` at `alpha`.
    /// Between the low and high containers: sheets and settings rows.
    pub fn surface_mid(&self) -> Hsla {
        self.surface_low.blend(Self::alpha(self.surface_high, 0.5))
    }

    pub fn alpha(color: Hsla, alpha: f32) -> Hsla {
        Hsla { a: alpha, ..color }
    }

    /// GTK's frosted menu and dialog surface (`glass.rs` `tint` for
    /// "surface-low"), opaque since GPUI can't blur what is behind it.
    pub fn glass_low(&self) -> Hsla {
        let paper = if self.dark { self.surface_high } else { self.surface_low.blend(Self::alpha(gpui::white(), 0.55)) };
        Self::alpha(paper, 1.0)
    }

    /// The same for "surface-high" (the name prompt).
    pub fn glass_high(&self) -> Hsla {
        let paper = self.surface_high.blend(if self.dark { Self::alpha(self.text, 0.05) } else { Self::alpha(gpui::white(), 0.55) });
        Self::alpha(paper, 1.0)
    }

    /// A CSS `box-shadow: 0 {y}px {blur}px rgba(0, 0, 0, {alpha})`.
    pub fn drop_shadow(y: f32, blur: f32, alpha: f32) -> Vec<gpui::BoxShadow> {
        vec![gpui::BoxShadow::new(gpui::px(0.0), gpui::px(y), Self::alpha(gpui::black(), alpha)).blur_radius(gpui::px(blur))]
    }

    /// The window's own ground: GTK's 0.985 cap on surfaces. Windows shows a
    /// little of its acrylic through the page, and more through the bars
    /// (`glass::chrome`).
    pub fn window_paper(surface: Hsla) -> Hsla {
        let most = if cfg!(target_os = "linux") { 0.985 } else if cfg!(windows) { 0.95 } else { 1.0 };
        Hsla { a: surface.a.min(most), ..surface }
    }

    /// 8-bit sRGB of a colour (for figures drawn by the engine).
    pub fn bytes(color: Hsla) -> [u8; 3] {
        let rgba = color.to_rgb();
        [(rgba.r * 255.0).round() as u8, (rgba.g * 255.0).round() as u8, (rgba.b * 255.0).round() as u8]
    }
}

const FILL_CONTRAST: f64 = 1.3;
const LINE_CONTRAST: f64 = 1.55;

/// `color`, mixed towards `ink` until it has `least` contrast with every one
/// of `grounds`.
fn stand_out(color: Hsla, ink: Hsla, grounds: &[Hsla], least: f64) -> Hsla {
    let channels = |color: Hsla| Palette::bytes(color).map(f64::from);
    let clear = |color: Hsla| grounds.iter().all(|ground| crate::svg_theme::contrast(channels(color), channels(*ground)) >= least);
    (0..=12)
        .map(|step| color.blend(Palette::alpha(ink, step as f32 * 0.05)))
        .find(|mixed| clear(*mixed))
        .unwrap_or_else(|| color.blend(Palette::alpha(ink, 0.6)))
}

#[test]
fn fills_and_outlines_stand_out_in_every_theme() {
    for accent in ["red", "blue", "green", "purple", "fuchsia", "marigold"] {
        for scheme in ["light", "dark"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            let channels = |color: Hsla| Palette::bytes(color).map(f64::from);
            for ground in [p.surface, p.surface_low] {
                assert!(crate::svg_theme::contrast(channels(p.secondary_container), channels(ground)) >= FILL_CONTRAST - 0.01, "{accent} {scheme} fill");
                assert!(crate::svg_theme::contrast(channels(p.outline), channels(ground)) >= LINE_CONTRAST - 0.01, "{accent} {scheme} outline");
            }
        }
    }
}

/// GTK's `appearance::selection`: the strongest accent tint, up to 40%,
/// that keeps body text at 4.5:1. GPUI paints the selection over the text,
/// so it stays translucent and both text and paper are judged tinted.
/// Never below 12%, so a selection always shows.
fn selection_alpha(paper: Hsla, accent: Hsla, text: Hsla) -> f32 {
    let channels = |color: Hsla| Palette::bytes(color).map(f64::from);
    let (paper, accent, text) = (channels(paper), channels(accent), channels(text));
    (3..=10)
        .rev()
        .map(|step| 0.04 * f64::from(step))
        .find(|&alpha| {
            let tint = |under: [f64; 3]| [0, 1, 2].map(|i| under[i] + (accent[i] - under[i]) * alpha);
            crate::svg_theme::contrast(tint(text), tint(paper)) >= 4.5
        })
        .unwrap_or(0.12) as f32
}

#[test]
fn selections_keep_text_readable() {
    // Black on white takes a strong tint; a weak pairing keeps the floor.
    let strong = selection_alpha(gpui::white(), color(0xc42424), gpui::black());
    assert!(strong > 0.2 && strong <= 0.4 + 1e-6, "{strong}");
    assert!((selection_alpha(gpui::white(), color(0xc42424), color(0x999999)) - 0.12).abs() < 1e-6);
}

fn theme_pattern(value: &Value, scheme: &str) -> Option<Pattern> {
    let document = theme::theme(value);
    let variant = &document["variants"][if scheme == "light" { "light" } else { "dark" }]["background"];
    let kind = variant["pattern"].as_str()?.to_owned();
    if !matches!(kind.as_str(), "dots" | "grid" | "diagonal" | "gradient" | "paws") {
        return None;
    }
    let hex = variant["color"].as_str().and_then(crate::seed::seed_of)?;
    // GTK's `pattern_layers` ranges and defaults.
    let number = |key: &str, fallback: f64, low: f64, high: f64| variant[key].as_f64().filter(|value| value.is_finite()).unwrap_or(fallback).clamp(low, high) as f32;
    let mut color = color(hex);
    color.a = number("opacity", 0.06, 0.0, 0.25);
    let spacing = number("spacing", 24.0, 12.0, 192.0).round();
    Some(Pattern { kind, color, spacing, angle: number("angle", 0.0, 0.0, 360.0), size: number("size", 24.0, 8.0, 64.0).min(spacing * 0.8) })
}

#[test]
fn patterns_take_gtk_ranges() {
    let value = serde_json::json!({"theme": {"variants": {"light": {"background": {"pattern": "paws", "color": "#7255a5", "opacity": 0.9, "spacing": 4, "angle": 135, "size": 60}}}}});
    let pattern = theme_pattern(&value, "light").unwrap();
    assert_eq!((pattern.kind.as_str(), pattern.spacing, pattern.angle), ("paws", 12.0, 135.0));
    assert!((pattern.color.a - 0.25).abs() < 1e-6);
    assert!((pattern.size - 9.6).abs() < 1e-4);
    let odd = serde_json::json!({"theme": {"variants": {"light": {"background": {"pattern": "stars", "color": "#7255a5"}}}}});
    assert!(theme_pattern(&odd, "light").is_none());
    let bad = serde_json::json!({"theme": {"variants": {"light": {"background": {"pattern": "dots", "color": "url(x)"}}}}});
    assert!(theme_pattern(&bad, "light").is_none());
}

#[test]
fn the_window_ground_is_never_quite_opaque_where_the_desktop_blurs() {
    let paper = Palette::window_paper(gpui::white());
    assert!(paper.a >= 0.95);
    assert_eq!(paper.a < 1.0, cfg!(any(target_os = "linux", windows)));
    assert_eq!(Palette::window_paper(Palette::alpha(gpui::white(), 0.5)).a, 0.5);
}
