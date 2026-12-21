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
        // The System accent has no colours of its own off macOS's AppKit
        // app; it paints in Reze red here.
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
        let code_bg = theme::code_background(value, scheme)
            .or_else(|| theme::code_background(&fallback, scheme))
            .map(color)
            .unwrap_or(surface_high);
        let mut selection = primary;
        selection.a = if dark { 0.38 } else { 0.24 };
        let mut find = pick("tertiary", 0x775a0b);
        find.a = 0.32;
        let pattern = theme_pattern(value, scheme);
        Self {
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
            heading: role("heading").map(color).unwrap_or(text),
            link: role("link").map(color).unwrap_or(primary),
            code_bg,
            code_text: role("code-text").map(color).unwrap_or(text),
            code_border: role("code-border").map(color).unwrap_or(surface_high),
            selection,
            find,
            pattern,
            artwork: crate::artwork::Artwork::resolve(value, scheme),
        }
    }

    /// `color` at `alpha`.
    pub fn alpha(color: Hsla, alpha: f32) -> Hsla {
        Hsla { a: alpha, ..color }
    }

    /// 8-bit sRGB of a colour (for figures drawn by the engine).
    pub fn bytes(color: Hsla) -> [u8; 3] {
        let rgba = color.to_rgb();
        [(rgba.r * 255.0).round() as u8, (rgba.g * 255.0).round() as u8, (rgba.b * 255.0).round() as u8]
    }

    /// A callout's accent by kind, as Read and Live tint callouts.
    pub fn callout(&self, kind: &str) -> Hsla {
        let value = match crate::read::callout_family(kind) {
            "tip" | "success" => if self.dark { 0x7dd3a8 } else { 0x0a6249 },
            "warning" => if self.dark { 0xfdba74 } else { 0x9a3412 },
            "error" => if self.dark { 0xffb4ab } else { 0xba1a1a },
            "question" => if self.dark { 0xc4b5fd } else { 0x5b3fd0 },
            "example" => if self.dark { 0xd8b4fe } else { 0x7e22ce },
            "quote" => return self.muted,
            _ => return self.primary,
        };
        color(value)
    }
}

fn theme_pattern(value: &Value, scheme: &str) -> Option<Pattern> {
    let document = theme::theme(value);
    let variant = &document["variants"][if scheme == "light" { "light" } else { "dark" }]["background"];
    let kind = variant["pattern"].as_str()?.to_owned();
    if kind == "none" {
        return None;
    }
    let hex = variant["color"].as_str().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())?;
    let opacity = variant["opacity"].as_f64().unwrap_or(0.05) as f32;
    let mut color = color(hex);
    color.a = opacity.clamp(0.0, 0.3);
    Some(Pattern { kind, color, spacing: variant["spacing"].as_f64().unwrap_or(24.0).clamp(8.0, 96.0) as f32 })
}
