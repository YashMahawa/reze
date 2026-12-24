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
    /// Code cards take the tables' colours, so the two read as one family:
    /// `code_head` is the header row, `code_body` the rows under it and
    /// `code_line` the line between. A theme's own code roles win.
    pub code_body: Hsla,
    pub code_head: Hsla,
    pub code_line: Hsla,
    /// A theme's own `code-border`, drawn round the card.
    pub code_ring: Option<Hsla>,
    /// The header's icons, and its quieter language and line count.
    pub code_head_text: Hsla,
    pub code_label: Hsla,
    /// Syntax colours by `syntax::KINDS`, readable on `code_body`, and the
    /// same for Source's plain page.
    syntax: [Hsla; 7],
    source_syntax: [Hsla; 7],
    pub selection: Hsla,
    pub find: Hsla,
    /// What a step deck's card is painted with (`on_deck`).
    deck: Option<std::sync::Arc<Palette>>,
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
        // Its headings and links too, unless the desktop gives the accent.
        let designed = theme::designed(value, scheme);
        let extra = |name: &str| if designed { role(name) } else { theme::role(value, scheme, name) }.map(color);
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
            heading: extra("heading").unwrap_or_else(|| if theme::imported(value) { text } else { text.blend(Self::alpha(primary, 0.5)) }),
            link: extra("link").unwrap_or(primary),
            code_bg,
            code_text: extra("code-text").unwrap_or(text),
            code_body: surface,
            code_head: surface,
            code_line: surface,
            code_ring: None,
            code_head_text: text,
            code_label: text,
            syntax: [text; 7],
            source_syntax: [text; 7],
            selection,
            find,
            deck: None,
            pattern,
            artwork: crate::artwork::Artwork::resolve(value, scheme),
        };
        // A theme file names no tonal button colour: it follows the theme's
        // own accent, never the app's.
        let own_accent = theme::imported(value) && theme::variant(value, scheme)["colors"]["primary"].is_string();
        if designed || own_accent {
            // Tonal buttons and chosen rows: the raised surface with a touch
            // of the accent, so only the main button is a strong colour.
            palette.secondary_container = surface_high.blend(Self::alpha(primary, if dark { 0.12 } else { 0.1 }));
            palette.on_secondary_container = text;
        }
        if !designed {
            palette.soften();
        }
        palette.separate();
        palette.settle_code(value);
        palette.deck = Some(std::sync::Arc::new(palette.on_deck()));
        palette
    }

    /// The code cards' colours, from the ones the tables paint with
    /// (`read::table`) or the theme's own, and inks that read on them.
    fn settle_code(&mut self, value: &Value) {
        let colors = &theme::variant(value, self.scheme)["colors"];
        // Only an imported theme's: the built-in palettes' own code fills
        // would leave their code a different shade from their tables.
        let custom = theme::imported(value);
        let own = |name: &str| colors[name].as_str().filter(|_| custom).and_then(crate::seed::seed_of).map(color);
        self.code_body = own("code-bg").unwrap_or(self.surface_low);
        self.code_text = legible(self.code_text, self.code_body, TEXT_CONTRAST);
        self.code_head = own("code-header-bg").unwrap_or_else(|| match own("code-bg") {
            Some(body) => body.blend(Self::alpha(self.code_text, 0.07)),
            None => self.surface_high,
        });
        self.code_ring = own("code-border");
        self.code_line = self.code_ring.unwrap_or(Self::alpha(self.outline, 0.8));
        self.code_head_text = legible(own("code-header-text").unwrap_or(self.text), self.code_head, TEXT_CONTRAST);
        self.code_label = legible(own("code-header-text").unwrap_or(self.muted), self.code_head, TEXT_CONTRAST);
        self.syntax = self.syntax_on(self.code_body);
        self.source_syntax = self.syntax_on(self.surface);
    }

    /// The syntax colours for a dark or light `ground`, each moved just far
    /// enough from it to be read comfortably. Comments keep the theme's tint.
    fn syntax_on(&self, ground: Hsla) -> [Hsla; 7] {
        use reze_document::syntax::{self, Kind};
        let dark = !is_light(ground);
        syntax::KINDS.map(|kind| {
            let ink = if kind == Kind::Comment {
                self.muted
            } else {
                let [r, g, b] = syntax::rgb(syntax::color(kind, dark));
                color(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
            };
            legible(ink, ground, TEXT_CONTRAST)
        })
    }

    /// The palette for a step deck: its `surface` is the card, a clear step
    /// from the page, and `surface_low` the drawings' and tables' panels on
    /// it, as clear a step back.
    pub fn deck(&self) -> &Self {
        self.deck.as_deref().unwrap_or(self)
    }

    fn on_deck(&self) -> Self {
        let solid = |color: Hsla| Self::alpha(color, 1.0);
        let page = solid(self.surface);
        // The page's own depth; on a light page a breath of the accent, so it
        // is never bare white.
        let panel = if self.dark { page } else { page.blend(Self::alpha(self.primary, 0.025)) };
        let card = stand_out(solid(self.surface_high), self.primary, &[page, panel], LAYER_CONTRAST);
        let mut deck = self.clone();
        deck.surface = card;
        deck.surface_low = panel;
        // The tables' and code's header rows, on the panel and the card.
        deck.surface_high = card.blend(Self::alpha(self.primary, if self.dark { 0.14 } else { 0.10 }));
        let grounds = [card, panel, deck.surface_high];
        for ink in [&mut deck.text, &mut deck.muted, &mut deck.primary, &mut deck.link, &mut deck.heading] {
            for ground in grounds {
                *ink = legible(*ink, ground, TEXT_CONTRAST);
            }
        }
        // The arrows and the count, on the card.
        deck.secondary_container = stand_out(self.secondary_container, self.primary, &[card], FILL_CONTRAST);
        deck.on_secondary_container = legible(self.on_secondary_container, deck.secondary_container, TEXT_CONTRAST);
        deck.primary_container = stand_out(self.primary_container, self.primary, &[card], FILL_CONTRAST);
        deck.on_primary_container = legible(self.on_primary_container, deck.primary_container, TEXT_CONTRAST);
        deck.outline = stand_out(self.outline, deck.text, &[page, card, panel], EDGE_CONTRAST);
        // The code keeps a theme's own colours.
        if self.code_ring.is_none() && self.code_body == self.surface_low {
            deck.code_body = panel;
            deck.code_head = deck.surface_high;
            deck.code_line = Self::alpha(deck.outline, 0.8);
            deck.code_text = legible(self.code_text, panel, TEXT_CONTRAST);
            deck.code_head_text = legible(self.code_head_text, deck.code_head, TEXT_CONTRAST);
            deck.code_label = legible(self.code_label, deck.code_head, TEXT_CONTRAST);
            deck.syntax = deck.syntax_on(panel);
        }
        deck
    }

    /// A syntax colour on a code card, or (`page`) on the bare page.
    pub fn syntax(&self, kind: reze_document::syntax::Kind, page: bool) -> Hsla {
        let at = reze_document::syntax::KINDS.iter().position(|known| *known == kind).unwrap_or(0);
        if page { self.source_syntax[at] } else { self.syntax[at] }
    }

    pub fn legible_on(&self, ink: Hsla, ground: Hsla) -> Hsla {
        legible(ink, ground, TEXT_CONTRAST)
    }

    /// The header's Copied check.
    pub fn code_head_accent(&self) -> Hsla {
        legible(self.primary, self.code_head, 3.0)
    }

    /// A cell's output card (between the code's two fills), its words and
    /// its quieter label.
    pub fn code_output(&self) -> (Hsla, Hsla, Hsla) {
        let fill = self.code_body.blend(Self::alpha(self.code_head, 0.5));
        (fill, legible(self.code_text, fill, TEXT_CONTRAST), legible(self.muted, fill, TEXT_CONTRAST))
    }

    /// A failed cell's card and its words.
    pub fn code_error(&self) -> (Hsla, Hsla) {
        let red = color(if is_light(self.code_body) { 0xba1a1a } else { 0xffb4ab });
        let fill = self.code_body.blend(Self::alpha(red, 0.12));
        (fill, legible(red, fill, TEXT_CONTRAST))
    }

    /// A cell's plot on its output card.
    pub fn plot_ink(&self) -> reze_core::plot::Ink {
        let (paper, text, axis) = self.code_output();
        let others = reze_document::syntax::KINDS.iter().filter(|kind| **kind != reze_document::syntax::Kind::Comment);
        let others: Vec<_> = others.map(|kind| Self::bytes(self.syntax(*kind, false))).collect();
        let line = Self::bytes(paper.blend(Self::alpha(self.outline, 0.8)));
        let [paper, text, axis, primary] = [paper, text, axis, self.primary].map(Self::bytes);
        reze_core::plot::Ink { paper, text, axis, line, cycle: reze_core::plot::cycle(primary, &others) }
    }

    /// A seed's, the desktop's or an imported theme's colours without glare:
    /// ink a step off black (or white on a dark page), and on light paper a
    /// pattern that can be seen. The built-in palettes are chosen this way.
    fn soften(&mut self) {
        let most = if self.dark { 13.5 } else { 11.0 };
        for ink in [&mut self.text, &mut self.heading, &mut self.code_text] {
            if contrast(*ink, self.surface) > most {
                *ink = self.surface.blend(Self::alpha(*ink, 0.9));
            }
        }
        if let Some(pattern) = self.pattern.as_mut().filter(|_| !self.dark) {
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

    /// The wash behind `==highlighted==` text: the PDF's marker yellow, thin
    /// enough that the theme's ink stays readable on it, light or dark.
    pub fn highlight(&self) -> Hsla {
        Self::alpha(gpui::rgb(0xf6c945).into(), if self.dark { 0.32 } else { 0.48 })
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

/// The least contrast code, its comments and its labels keep (WCAG AA).
const TEXT_CONTRAST: f64 = 4.5;

fn contrast(a: Hsla, b: Hsla) -> f64 {
    crate::svg_theme::contrast(Palette::bytes(a).map(f64::from), Palette::bytes(b).map(f64::from))
}

fn is_light(ground: Hsla) -> bool {
    contrast(ground, gpui::black()) > contrast(ground, gpui::white())
}

/// `ink`, lighter on a dark `ground` or darker on a light one until it has
/// `least` contrast with it. Its hue stays, and it stops short of pure black
/// and white.
fn legible(ink: Hsla, ground: Hsla, least: f64) -> Hsla {
    let step = if is_light(ground) { -0.02 } else { 0.02 };
    let mut out = ink;
    while contrast(out, ground) < least && (0.08..=0.94).contains(&(out.l + step)) {
        out.l += step;
    }
    out
}

#[test]
fn code_reads_comfortably_in_every_theme() {
    use reze_document::syntax::KINDS;
    let cats: Value = serde_json::from_str(include_str!("../../../public/themes/lazy-sunday-cats.reze-theme.json")).unwrap();
    // A theme whose own code roles are all too close to one another.
    let murky = serde_json::json!({"accent": "blue", "theme": {"variants": {
        "light": {"colors": {"code-bg": "#8fa8b8", "code-text": "#7d95a5", "code-header-bg": "#7f98a8", "code-header-text": "#90a0b0"}},
        "dark": {"colors": {"code-bg": "#4a3a5a", "code-text": "#6a5a7a"}}}}});
    // A light theme with dark code.
    let night = serde_json::json!({"accent": "green", "theme": {"variants": {"light": {"colors": {"code-bg": "#1d2430", "code-text": "#333333"}}}}});
    let mut themes = vec![("cats".to_owned(), serde_json::json!({"theme": cats})), ("murky".to_owned(), murky), ("night".to_owned(), night)];
    for accent in ["system", "red", "blue", "green", "violet", "blueprint", "lagoon", "fuchsia", "marigold", "lazy-sunday", "amber", "teal", "#808080", "#00ff00", "#ffff00"] {
        themes.push((accent.to_owned(), serde_json::json!({ "accent": accent })));
    }
    for (name, value) in themes {
        for scheme in ["light", "dark", "black"] {
            let p = Palette::with_scheme(&value, scheme);
            let reads = |ink: Hsla, ground: Hsla, what: &str| {
                let found = contrast(ink, ground);
                assert!(found >= TEXT_CONTRAST - 0.01, "{name} {scheme} {what}: {found:.2}");
                assert!(!matches!(Palette::bytes(ink), [0, 0, 0] | [255, 255, 255]), "{name} {scheme} {what} is harsh");
            };
            for kind in KINDS {
                reads(p.syntax(kind, false), p.code_body, &format!("{kind:?}"));
                reads(p.syntax(kind, true), p.surface, &format!("Source {kind:?}"));
            }
            reads(p.code_text, p.code_body, "code");
            reads(p.code_head_text, p.code_head, "header");
            reads(p.code_label, p.code_head, "label");
            let (fill, ink) = p.code_error();
            reads(ink, fill, "error");
            let (fill, ink, quiet) = p.code_output();
            reads(ink, fill, "output");
            reads(quiet, fill, "output label");
        }
    }
}

/// Paper light enough to read on for hours, with only a hint of colour, and
/// tables, header rows and lines that can each be told from it.
#[test]
fn built_in_pages_are_calm_and_their_parts_distinct() {
    for (accent, _) in theme::ACCENTS.iter().filter(|(id, _)| *id != "system" && *id != "custom") {
        for scheme in ["light", "dark", "black"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            let name = format!("{accent} {scheme}");
            for ground in [p.surface, p.surface_low, p.surface_high] {
                for (what, ink) in [("text", p.text), ("muted", p.muted), ("heading", p.heading), ("link", p.link), ("primary", p.primary)] {
                    assert!(contrast(ink, ground) >= TEXT_CONTRAST - 0.01, "{name} {what}: {:.2}", contrast(ink, ground));
                }
            }
            assert!(contrast(p.on_primary, p.primary) >= TEXT_CONTRAST && contrast(p.on_primary_container, p.primary_container) >= TEXT_CONTRAST, "{name} buttons");
            assert!(contrast(p.on_secondary_container, p.secondary_container) >= TEXT_CONTRAST, "{name} tonal buttons");
            assert!((11.0..=15.0).contains(&contrast(p.text, p.surface)), "{name} body text");
            assert!(contrast(p.surface, p.surface_low) >= 1.07 && contrast(p.surface_low, p.surface_high) >= 1.12, "{name} surfaces");
            let paper = Palette::bytes(p.surface);
            let tint = paper.iter().max().unwrap() - paper.iter().min().unwrap();
            match scheme {
                "light" => assert!(tint <= 14 && paper.iter().all(|c| *c >= 238), "{name} paper {paper:?}"),
                "black" => assert_eq!(paper, [0, 0, 0], "{name}"),
                _ => assert!(tint <= 28, "{name} paper {paper:?}"),
            }
        }
    }
}

#[test]
fn code_cards_take_the_tables_colours_unless_the_theme_has_its_own() {
    for scheme in ["light", "dark", "black"] {
        for accent in ["red", "blue", "marigold", "lazy-sunday"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            assert_eq!((p.code_head, p.code_body, p.code_line, p.code_ring), (p.surface_high, p.surface_low, Palette::alpha(p.outline, 0.8), None));
        }
    }
    let own = serde_json::json!({"theme": {"variants": {"dark": {"colors": {"code-bg": "#112233", "code-border": "#445566"}}}}});
    let p = Palette::with_scheme(&own, "dark");
    assert_eq!((p.code_body, p.code_ring, p.code_line), (color(0x112233), Some(color(0x445566)), color(0x445566)));
    assert_ne!(p.code_head, p.code_body);
}

/// Android draws the same palettes in Kotlin: its ThemeColoursTest compares
/// what it paints with this file, and this test keeps the file to what the
/// desktop paints. After changing a colour on purpose, run it with
/// `REZE_UPDATE_FIXTURES=1` and follow in `StudyPalette.kt`.
#[test]
fn android_is_checked_against_these_colours() {
    let hex = |ink: Hsla| {
        let [r, g, b] = Palette::bytes(ink);
        format!("#{r:02x}{g:02x}{b:02x}{:02x}", (ink.a * 255.0).round() as u8)
    };
    let mut themes = serde_json::Map::new();
    // System follows the wallpaper on Android, and Custom is any seed.
    for (accent, _) in theme::ACCENTS.iter().filter(|(id, _)| *id != "system" && *id != "custom") {
        let mut schemes = serde_json::Map::new();
        for scheme in ["light", "dark", "black"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            let (output, output_text, output_label) = p.code_output();
            let (error, error_text) = p.code_error();
            let mut colors = serde_json::Map::new();
            for (name, ink) in [
                ("surface", p.surface), ("surface-low", p.surface_low), ("surface-high", p.surface_high),
                ("text", p.text), ("muted", p.muted), ("outline", p.outline),
                ("primary", p.primary), ("on-primary", p.on_primary),
                ("primary-container", p.primary_container), ("on-primary-container", p.on_primary_container),
                ("secondary-container", p.secondary_container), ("on-secondary-container", p.on_secondary_container),
                ("tertiary", p.tertiary), ("tertiary-container", p.tertiary_container), ("on-tertiary-container", p.on_tertiary_container),
                ("heading", p.heading), ("link", p.link),
                ("inline-code", p.code_bg), ("code-text", p.code_text), ("code-body", p.code_body), ("code-head", p.code_head),
                ("code-line", p.code_line), ("code-head-text", p.code_head_text), ("code-label", p.code_label),
                ("output", output), ("output-text", output_text), ("output-label", output_label), ("error", error), ("error-text", error_text),
                ("table-line", Palette::alpha(p.outline, 0.8)), ("selection", p.selection),
                ("find", crate::read_find::wash(&p, false, false)), ("find-current", crate::read_find::wash(&p, true, false)),
                ("settings-card", p.surface_mid()), ("menu", p.glass_low()),
            ] {
                colors.insert(name.into(), hex(ink).into());
            }
            for (at, kind) in reze_document::syntax::KINDS.into_iter().enumerate() {
                colors.insert(format!("syntax-{at}"), hex(p.syntax(kind, false)).into());
                colors.insert(format!("page-syntax-{at}"), hex(p.syntax(kind, true)).into());
            }
            for kind in ["note", "tip", "warning", "danger", "question", "answer", "example"] {
                let ink = crate::read::callout_accent(&p, kind);
                colors.insert(format!("callout-{kind}"), hex(ink).into());
                colors.insert(format!("callout-{kind}-fill"), hex(crate::read::callout_fill(&p, ink)).into());
            }
            if let Some(pattern) = &p.pattern {
                colors.insert("pattern".into(), serde_json::json!([pattern.kind, hex(pattern.color), pattern.spacing, pattern.angle, pattern.size]));
            }
            schemes.insert(scheme.into(), colors.into());
        }
        themes.insert((*accent).into(), schemes.into());
    }
    let found = serde_json::to_string_pretty(&Value::Object(themes)).unwrap() + "\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-fixtures/theme-colours.json");
    if std::env::var_os("REZE_UPDATE_FIXTURES").is_some() {
        std::fs::write(path, &found).unwrap();
    }
    let kept = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
    assert!(kept == found, "test-fixtures/theme-colours.json is out of date; see this test's comment");
}

const FILL_CONTRAST: f64 = 1.3;
const LINE_CONTRAST: f64 = 1.55;

/// `color`, mixed towards `ink` until it has `least` contrast with every one
/// of `grounds`.
/// A step deck's card against the page, and its panels against the card.
const LAYER_CONTRAST: f64 = 1.13;
/// Its edges, against all of them.
const EDGE_CONTRAST: f64 = 1.6;

/// The page, a step deck's card and the panels on it are three tones, with
/// edges, words and controls that show on each.
#[test]
fn a_step_decks_layers_can_be_told_apart_in_every_built_in_theme() {
    for (accent, _) in theme::ACCENTS.iter().filter(|(id, _)| *id != "system" && *id != "custom") {
        for scheme in ["light", "dark", "black"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            let deck = p.deck();
            let name = format!("{accent} {scheme}");
            let (page, card, panel) = (p.surface, deck.surface, deck.surface_low);
            assert!(contrast(page, card) >= LAYER_CONTRAST, "{name} card {:.2}", contrast(page, card));
            assert!(contrast(card, panel) >= LAYER_CONTRAST, "{name} panel {:.2}", contrast(card, panel));
            for ground in [page, card, panel] {
                assert!(contrast(deck.outline, ground) >= EDGE_CONTRAST - 0.01, "{name} edge {:.2}", contrast(deck.outline, ground));
            }
            for ink in [deck.text, deck.muted, deck.primary, deck.link] {
                assert!(contrast(ink, card) >= TEXT_CONTRAST - 0.01 && contrast(ink, panel) >= TEXT_CONTRAST - 0.01, "{name} words");
            }
            assert!(contrast(deck.secondary_container, card) >= FILL_CONTRAST - 0.01 && contrast(deck.on_secondary_container, deck.secondary_container) >= TEXT_CONTRAST - 0.01, "{name} arrows");
            // The other steps' dots, and an arrow with nowhere to go.
            assert!(contrast(card.blend(Palette::alpha(deck.muted, STEP_DOT)), card) >= 2.0, "{name} dots");
            assert!(contrast(card.blend(Palette::alpha(deck.text, STEP_OFF)), card) >= 2.3, "{name} disabled arrow");
        }
    }
}

/// The strength of another step's dot, and of a disabled arrow.
pub const STEP_DOT: f32 = 0.6;
pub const STEP_OFF: f32 = 0.5;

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
    for accent in ["red", "blue", "green", "violet", "blueprint", "lagoon", "fuchsia", "marigold", "lazy-sunday", "#808080"] {
        for scheme in ["light", "dark", "black"] {
            let p = Palette::with_scheme(&serde_json::json!({ "accent": accent }), scheme);
            let channels = |color: Hsla| Palette::bytes(color).map(f64::from);
            for ground in [p.surface, p.surface_low] {
                assert!(crate::svg_theme::contrast(channels(p.secondary_container), channels(ground)) >= FILL_CONTRAST - 0.01, "{accent} {scheme} fill");
                assert!(crate::svg_theme::contrast(channels(p.outline), channels(ground)) >= LINE_CONTRAST - 0.01, "{accent} {scheme} outline");
            }
        }
    }
}

#[test]
fn an_imported_themes_buttons_follow_its_accent_not_the_apps() {
    let colors = serde_json::json!({"surface": "#141a17", "surface-high": "#2a3630", "text": "#dfe7e0", "primary": "#9ed3b1"});
    let palette = |accent: &str| Palette::with_scheme(&serde_json::json!({"accent": accent, "theme": {"variants": {"dark": {"colors": colors}}}}), "dark");
    let [red, blue] = ["red", "blue"].map(|accent| palette(accent).secondary_container);
    assert_eq!(Palette::bytes(red), Palette::bytes(blue));
    let [r, g, _] = Palette::bytes(red);
    assert!(g > r, "green, as the theme is");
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
    let variant = &theme::variant(value, scheme)["background"];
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
