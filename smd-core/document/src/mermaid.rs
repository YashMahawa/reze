use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// The five colours a diagram is drawn with, as CSS colours (`#rrggbb`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The page behind the diagram.
    pub background: String,
    /// Text, edges and node outlines.
    pub foreground: String,
    /// Node fill, a step off the page.
    pub surface: String,
    /// Secondary fill (clusters, alternate rows, labels).
    pub alternate: String,
    /// Highlights (notes, active rows, pie and chart series).
    pub accent: String,
}

impl Palette {
    /// The built-in warm palettes.
    pub fn builtin(dark: bool) -> Self {
        let (background, foreground, surface, alternate, accent) = if dark {
            ("#211a14", "#f6e7d9", "#342820", "#514033", "#f1bf8d")
        } else {
            ("#fffaf5", "#291e15", "#f6ebe1", "#ecdccf", "#805326")
        };
        Self {
            background: background.into(),
            foreground: foreground.into(),
            surface: surface.into(),
            alternate: alternate.into(),
            accent: accent.into(),
        }
    }
}

impl Palette {
    /// A diagram drawn straight in an app theme's colours, as GTK's reader
    /// draws it (`assets::Look::mermaid`): the page `paper`, text and lines a
    /// step short of white (on a dark page) or black (on a light one), node
    /// fills 8% and 16% of the way there, and `accent` made readable (4.5:1)
    /// on the page. Drawn so, a diagram needs no recolouring in any theme.
    pub fn themed(paper: [u8; 3], accent: [u8; 3]) -> Self {
        let text = if contrast([0; 3], paper) > contrast([255; 3], paper) { [0.0; 3] } else { [255.0; 3] };
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let mix = |to: [f64; 3], amount: f64| {
            hex([0, 1, 2].map(|i| (f64::from(paper[i]) * (1.0 - amount) + to[i] * amount).round() as u8))
        };
        Self {
            background: mix(text, 0.0),
            foreground: mix(text, 0.82),
            surface: mix(text, 0.08),
            alternate: mix(text, 0.16),
            accent: hex(readable(accent, paper)),
        }
    }
}

/// WCAG contrast of two sRGB colours.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |c: [u8; 3]| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        channel(c[0]) * 0.2126 + channel(c[1]) * 0.7152 + channel(c[2]) * 0.0722
    };
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `color` blended towards black or white (whichever stands off `paper`
/// more) in 5% steps until it reads at 4.5:1, as GTK's `media_ink`.
fn readable(color: [u8; 3], paper: [u8; 3]) -> [u8; 3] {
    let target = if contrast([0; 3], paper) > contrast([255; 3], paper) { 0.0 } else { 255.0 };
    let mut out = color;
    let mut step = 1;
    while contrast(out, paper) < 4.5 && step <= 20 {
        let t = f64::from(step) / 20.0;
        out = [0, 1, 2].map(|i| (f64::from(color[i]) * (1.0 - t) + target * t).round() as u8);
        step += 1;
    }
    out
}

pub fn render(markdown: &str, dark: bool) -> Option<String> {
    render_with(markdown, &Palette::builtin(dark))
}

/// Render drawn in `palette`, so a diagram matches the app's own theme.
pub fn render_with(markdown: &str, palette: &Palette) -> Option<String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs_f64()
        * 1000.0;
    let rendered = ondine::render(markdown, r#"{"fontSize":18,"links":false,"images":false,"responsive":false,"autoDirection":false,"outputLimit":1000000}"#, now).ok()?;
    // resvg ignores `rx` given as CSS, so node corners would come out square.
    let svg = inline_theme(&rendered.svg, palette).map(|svg| svg.replace("style=\"rx:8px;\"", "rx=\"8\""))?;
    Some(readable_labels(&svg, palette))
}

/// A node the note fills itself (`style`/`classDef` `fill:`) keeps the
/// theme's text colour only where that reads on the fill: otherwise its
/// label takes the page colour, or black or white, whichever reads best
/// (light text on an orange box in a dark theme was all but invisible). A
/// label with its own colour (`color:`) is left alone.
fn readable_labels(svg: &str, palette: &Palette) -> String {
    let Ok(document) = roxmltree::Document::parse(svg) else { return svg.to_owned() };
    let (Some(foreground), Some(background)) = (parse_color(&palette.foreground), parse_color(&palette.background)) else {
        return svg.to_owned();
    };
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for node in document.descendants().filter(|n| n.has_tag_name("g") && n.attribute("class").is_some_and(|c| c.split(' ').any(|c| c == "ondine-node"))) {
        let Some(fill) = node
            .children()
            .filter(|child| child.is_element() && !child.has_tag_name("text"))
            .find_map(|shape| style_value(shape.attribute("style")?, "fill"))
            .and_then(parse_color)
        else {
            continue;
        };
        if contrast(foreground, fill) >= 4.5 {
            continue;
        }
        let ink = [foreground, background, [0; 3], [255; 3]]
            .into_iter()
            .max_by(|a, b| contrast(*a, fill).total_cmp(&contrast(*b, fill)))
            .unwrap_or(foreground);
        let ink = format!("#{:02x}{:02x}{:02x}", ink[0], ink[1], ink[2]);
        for text in node.descendants().filter(|n| n.has_tag_name("text")) {
            let own = text.attribute("fill").is_some() || text.attribute("style").is_some_and(|s| style_value(s, "fill").is_some());
            if !own {
                // Right after `<text`.
                inserts.push((text.range().start + 5, format!(" fill=\"{ink}\"")));
            }
        }
    }
    let mut out = svg.to_owned();
    inserts.sort_by(|a, b| b.0.cmp(&a.0));
    for (at, attribute) in inserts {
        out.insert_str(at, &attribute);
    }
    out
}

/// The value of `name` in an inline `style` (`fill:#f00;stroke:…`).
fn style_value<'a>(style: &'a str, name: &str) -> Option<&'a str> {
    style.split(';').find_map(|declaration| {
        let (key, value) = declaration.split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_end_matches("!important").trim()).filter(|v| !v.is_empty())
    })
}

/// `#rgb`, `#rrggbb` or `rgb(r, g, b)`; anything else is not read.
fn parse_color(value: &str) -> Option<[u8; 3]> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        let hex = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 => hex.to_owned(),
            _ => return None,
        };
        let v = u32::from_str_radix(&hex, 16).ok()?;
        return Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    }
    let inner = value.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<u8> = inner.split(',').map(|p| p.trim().parse::<f64>().ok().map(|v| v.clamp(0.0, 255.0).round() as u8)).collect::<Option<_>>()?;
    (parts.len() == 3).then(|| [parts[0], parts[1], parts[2]])
}

fn inline_theme(source: &str, palette: &Palette) -> Option<String> {
    let parsed = roxmltree::Document::parse(source).ok()?;
    let root = parsed.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }
    let (background, foreground, surface, alternate, accent) = (
        palette.background.as_str(),
        palette.foreground.as_str(),
        palette.surface.as_str(),
        palette.alternate.as_str(),
        palette.accent.as_str(),
    );
    let mut variables: HashMap<&str, &str> = HashMap::from([
        ("--ondine-bg", background),
        ("--ondine-fg", foreground),
        ("--ondine-surface", surface),
        ("--ondine-surface-alt", alternate),
        ("--ondine-accent", accent),
        ("--ondine-radius", "8px"),
    ]);
    for declaration in root.attribute("style").unwrap_or("").split(';') {
        if let Some((name, value)) = declaration.split_once(':') {
            if name.trim().starts_with("--") {
                variables.entry(name.trim()).or_insert(value.trim());
            }
        }
    }
    let mut result = String::with_capacity(source.len());
    let mut offset = 0;
    // Only replace attribute values so a literal label such as var(--example)
    // survives compilation and layout.
    for node in root.descendants().filter(|node| node.is_element()) {
        for attribute in node
            .attributes()
            .filter(|attribute| attribute.value().contains("var("))
        {
            let raw = attribute.value();
            let mut style = String::new();
            let input = if attribute.name() == "style" {
                for declaration in raw
                    .split(';')
                    .filter(|item| !item.trim_start().starts_with("--"))
                {
                    style.push_str(declaration);
                    style.push(';');
                }
                &style
            } else {
                raw
            };
            let value = resolve(input, &variables, 0)?;
            let value = mix_colors(&value);
            let range = attribute.range_value();
            result.push_str(&source[offset..range.start]);
            for ch in value.chars() {
                match ch {
                    '&' => result.push_str("&amp;"),
                    '<' => result.push_str("&lt;"),
                    '>' => result.push_str("&gt;"),
                    '"' => result.push_str("&quot;"),
                    '\'' => result.push_str("&apos;"),
                    _ => result.push(ch),
                }
            }
            offset = range.end;
        }
    }
    result.push_str(&source[offset..]);
    (result.len() <= 1_000_000).then_some(result)
}

/// resvg has no CSS `color-mix()`, so a mixed fill would paint black.
/// Replace each `color-mix(in srgb, A P%, B [Q%])` of hex colours with its
/// hex result; anything else is left as written.
fn mix_colors(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("color-mix(") {
        out.push_str(&rest[..start]);
        let inner = &rest[start + 10..];
        let Some(end) = inner.find(')') else { break };
        match mixed(&inner[..end]) {
            Some(hex) => out.push_str(&hex),
            None => out.push_str(&rest[start..start + 10 + end + 1]),
        }
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

fn mixed(arguments: &str) -> Option<String> {
    let mut parts = arguments.split(',').map(str::trim);
    if parts.next()? != "in srgb" {
        return None;
    }
    let stop = |part: &str| -> Option<([f64; 3], Option<f64>)> {
        let mut words = part.split_whitespace();
        let hex = words.next()?.strip_prefix('#')?;
        let hex = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_owned() };
        if hex.len() != 6 {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(f64::from);
        let weight = match words.next() {
            Some(w) => Some(w.strip_suffix('%')?.parse::<f64>().ok()? / 100.0),
            None => None,
        };
        Some(([channel(0)?, channel(2)?, channel(4)?], weight))
    };
    let (a, wa) = stop(parts.next()?)?;
    let (b, wb) = stop(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    let (wa, wb) = match (wa, wb) {
        (Some(x), Some(y)) => (x, y),
        (Some(x), None) => (x, 1.0 - x),
        (None, Some(y)) => (1.0 - y, y),
        (None, None) => (0.5, 0.5),
    };
    let total = wa + wb;
    if total <= 0.0 {
        return None;
    }
    let c: Vec<u8> = (0..3).map(|i| ((a[i] * wa + b[i] * wb) / total).round().clamp(0.0, 255.0) as u8).collect();
    Some(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
}

fn resolve(mut input: &str, variables: &HashMap<&str, &str>, depth: usize) -> Option<String> {
    if depth > 12 || input.len() > 100_000 {
        return None;
    }
    let mut result = String::new();
    while let Some(start) = input.find("var(") {
        result.push_str(&input[..start]);
        let arguments = &input[start + 4..];
        let mut nesting = 1;
        let mut comma = None;
        let end = arguments.char_indices().find_map(|(index, ch)| {
            match ch {
                '(' => nesting += 1,
                ')' => nesting -= 1,
                ',' if nesting == 1 && comma.is_none() => comma = Some(index),
                _ => {}
            }
            (nesting == 0).then_some(index)
        })?;
        let name = arguments[..comma.unwrap_or(end)].trim();
        let value = variables
            .get(name)
            .copied()
            .or_else(|| comma.map(|index| arguments[index + 1..end].trim()))?;
        result.push_str(&resolve(value, variables, depth + 1)?);
        if result.len() > 1_000_000 {
            return None;
        }
        input = &arguments[end + 1..];
    }
    result.push_str(input);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themed_palette_reads_on_its_page_in_both_schemes() {
        let hex = |s: &str| {
            let v = u32::from_str_radix(&s[1..], 16).unwrap();
            [(v >> 16) as u8, (v >> 8) as u8, v as u8]
        };
        // A dark Material page with a muted accent, and a light one.
        for (paper, accent) in [([0x1d, 0x1b, 0x20], [0x4f, 0x37, 0x8b]), ([0xfe, 0xf7, 0xff], [0xd0, 0xbc, 0xff])] {
            let palette = Palette::themed(paper, accent);
            assert_eq!(hex(&palette.background), paper);
            let page = hex(&palette.background);
            // Text and lines on the page and on both node fills.
            for fill in [&palette.background, &palette.surface, &palette.alternate] {
                assert!(contrast(hex(&palette.foreground), hex(fill)) >= 7.0, "{palette:?}");
            }
            assert!(contrast(hex(&palette.accent), page) >= 4.5, "{palette:?}");
            let svg = render_with("graph TD; A --> B", &palette).unwrap();
            assert!(svg.contains(&palette.foreground) && svg.contains(&palette.surface), "{svg}");
        }
        // GTK's numbers for its dark default page (the Linux reader matches).
        let gtk = Palette::themed([23, 18, 14], [244, 232, 219]);
        assert_eq!((gtk.foreground.as_str(), gtk.surface.as_str()), ("#d5d4d4", "#2a2521"));
    }

    #[test]
    fn labels_read_on_the_fills_a_note_gives_its_nodes() {
        let source = "flowchart TD\nA[Site A adapter] --> S[Shared shard]\nS --> C[Own colour]\n\
            classDef site fill:#ffb36b,stroke:#e8892f\nclass A site\nstyle S fill:#33505c\n\
            classDef own fill:#ffb36b,color:#123456\nclass C own";
        let dark = Palette::themed([0x1d, 0x1b, 0x20], [0xd0, 0xbc, 0xff]);
        let svg = render_with(source, &dark).unwrap();
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let label = |text: &str| {
            let node = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some(text)).unwrap();
            (node.attribute("fill").map(str::to_owned), node.attribute("style").map(str::to_owned))
        };
        // Light theme text on an orange box would not read: it turns dark.
        let (fill, _) = label("Site A adapter");
        let fill = parse_color(&fill.expect("a fill on the orange node's label")).unwrap();
        assert!(contrast(fill, [0xff, 0xb3, 0x6b]) >= 4.5);
        // On a dark teal box the theme's light text already reads: unchanged.
        assert_eq!(label("Shared shard").0, None);
        // A label with its own colour keeps it.
        let (fill, style) = label("Own colour");
        assert_eq!(fill, None);
        assert!(style.unwrap().contains("#123456"));
        // Nodes the note does not fill keep the theme's text.
        assert!(!render_with("graph TD; A --> B", &dark).unwrap().contains("<text fill="));
    }

    #[test]
    fn color_mix_becomes_hex() {
        assert_eq!(mix_colors("color-mix(in srgb,#ffffff 50%,#000000)"), "#808080");
        assert_eq!(mix_colors("x color-mix(in srgb,#f00 100%,#000) y"), "x #ff0000 y");
        assert_eq!(mix_colors("color-mix(in oklab,#fff,#000)"), "color-mix(in oklab,#fff,#000)");
        let svg = render("pie\n \"A\" : 3\n \"B\" : 1", true).unwrap();
        assert!(!svg.contains("color-mix("), "{svg}");
    }

    #[test]
    fn native_flowchart_is_drawable_and_keeps_label_literals() {
        let svg = render("flowchart LR\nA[\"var(--example)\"] --> B[Done]", true).unwrap();
        assert!(svg.contains("<text") && svg.contains("var(--example)") && svg.contains("Done"));
        let xml = roxmltree::Document::parse(&svg).unwrap();
        assert!(xml
            .descendants()
            .filter(|node| node.is_element())
            .all(|node| {
                node.attributes()
                    .all(|attribute| !attribute.value().contains("var("))
            }));
    }

    #[test]
    fn nested_fallbacks_resolve_and_cycles_fail() {
        let variables = HashMap::from([("--x", "var(--y, rgb(1,2,3))"), ("--loop", "var(--loop)")]);
        assert_eq!(
            resolve("fill: var(--x)", &variables, 0).as_deref(),
            Some("fill: rgb(1,2,3)")
        );
        assert!(resolve("var(--loop)", &variables, 0).is_none());
    }

    #[test]
    fn sequence_messages_use_visible_ink_in_each_theme() {
        let source = "sequenceDiagram\nA->>B: Open diagram";
        for (dark, ink) in [(true, "#f6e7d9"), (false, "#291e15")] {
            let svg = render(source, dark).unwrap();
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let label = xml
                .descendants()
                .find(|node| node.has_tag_name("text") && node.text() == Some("Open diagram"))
                .unwrap();
            assert_eq!(
                label.ancestors().find_map(|node| node.attribute("fill")),
                Some(ink)
            );
        }
    }
}
