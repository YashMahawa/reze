//! How large a picture is by nature, and how large the words inside it are,
//! so the PDF prints a diagram with its labels about the size of the text
//! around it instead of stretching it to the page.

/// A picture's size in CSS pixels, with the size of its labels (`None` for
/// photos and drawings without live text): the usual one and the smallest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PictureSize {
    pub width: f64,
    pub height: f64,
    pub labels: Option<(f64, f64)>,
}

impl PictureSize {
    /// The dictionary `document.typ`'s picture functions take.
    pub fn typst(&self) -> String {
        let (label, least) = match self.labels {
            Some((label, least)) => (format!("{label:.3}"), format!("{least:.3}")),
            None => ("none".into(), "none".into()),
        };
        format!("(w: {:.3}, h: {:.3}, label: {label}, least: {least})", self.width, self.height)
    }
}

/// `info: (…)` for a `#reze-image` call, or `none` when the size is unknown.
pub(crate) fn typst_info(bytes: &[u8]) -> String {
    picture_size(bytes).map_or_else(|| "none".into(), |size| size.typst())
}

pub(crate) fn picture_size(bytes: &[u8]) -> Option<PictureSize> {
    if let Some(svg) = std::str::from_utf8(bytes).ok().filter(|text| text.contains("<svg")) {
        return svg_size(svg);
    }
    let size = imagesize::blob_size(bytes).ok()?;
    (size.width > 0 && size.height > 0).then_some(PictureSize { width: size.width as f64, height: size.height as f64, labels: None })
}

/// The smallest print size `document.typ` lets a labelled drawing's small
/// text reach, 6.5pt, in CSS pixels.
const READABLE: f64 = 6.5 * 96.0 / 72.0;

/// How much of its own size an SVG is shown at on screen, where the text
/// around it is `body` CSS pixels: the rule the PDF follows
/// (`reze-natural-width` in `document.typ`). Never more than 1; 1 for
/// drawings without live text.
pub fn shown_scale(svg: &str, body: f64) -> f64 {
    let Some((label, least)) = svg_size(svg).and_then(|size| size.labels) else { return 1.0 };
    if !(body > 0.0) {
        return 1.0;
    }
    (body / label).max(READABLE / least).min(1.0)
}

/// [`shown_scale`] on a full-screen slide: a drawing with labels smaller than
/// the text also grows until they match, within reason.
pub fn slide_scale(svg: &str, body: f64) -> f64 {
    match svg_size(svg).and_then(|size| size.labels) {
        Some((label, least)) if body > 0.0 => (body / label).max(READABLE / least).min(1.8),
        _ => 1.0,
    }
}

fn number(value: &str) -> Option<(f64, &str)> {
    let value = value.trim();
    let end = value.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(value.len());
    let parsed: f64 = value[..end].parse().ok()?;
    parsed.is_finite().then(|| (parsed, value[end..].trim()))
}

/// An absolute CSS length in pixels; `None` for `%`, `auto` and the like.
fn length(value: &str) -> Option<f64> {
    let (value, unit) = number(value)?;
    let pixels = match unit.to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    (value > 0.0).then_some(value * pixels)
}

fn svg_size(svg: &str) -> Option<PictureSize> {
    // From the root on: a DOCTYPE before it (Matplotlib's) is refused by the parser.
    let document = roxmltree::Document::parse(&svg[svg.find("<svg")?..]).ok()?;
    let root = document.root_element();
    let view: Vec<f64> = root.attribute("viewBox").unwrap_or("")
        .split(|c: char| c.is_whitespace() || c == ',').filter_map(|part| part.parse().ok()).collect();
    let view = (view.len() == 4 && view[2] > 0.0 && view[3] > 0.0).then(|| (view[2], view[3]));
    let (width, height) = match (root.attribute("width").and_then(length), root.attribute("height").and_then(length), view) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((vw, vh))) => (w, w * vh / vw),
        (None, Some(h), Some((vw, vh))) => (h * vw / vh, h),
        (None, None, Some(view)) => view,
        _ => return None,
    };
    let scale = view.map_or(1.0, |(vw, vh)| (width / vw).min(height / vh));
    Some(PictureSize { width, height, labels: label_sizes(root, scale) })
}

/// `font-size` in a style declaration list, `font: 10px …` included.
fn declared_size(style: &str) -> Option<&str> {
    style.split(';').rev().find_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        match name.trim() {
            "font-size" => Some(value.trim()),
            "font" => value.split_whitespace().map(|part| part.split('/').next().unwrap_or(part))
                .find(|part| part.starts_with(|c: char| c.is_ascii_digit() || c == '.') && part.ends_with(|c: char| c.is_ascii_alphabetic() || c == '%')),
            _ => None,
        }
    })
}

fn font_size(value: &str, inherited: f64) -> f64 {
    let Some((amount, unit)) = number(value) else { return inherited };
    match unit {
        "em" => amount * inherited,
        "rem" => amount * 16.0,
        "%" => amount / 100.0 * inherited,
        _ => length(value).unwrap_or(inherited),
    }
}

/// How much a `transform` enlarges what it holds.
fn transform_scale(transform: &str) -> f64 {
    let mut scale = 1.0;
    for call in transform.split(')') {
        let Some((name, arguments)) = call.split_once('(') else { continue };
        let values: Vec<f64> = arguments.split(|c: char| c.is_whitespace() || c == ',').filter_map(|part| part.parse().ok()).collect();
        let area = match (name.trim_matches(|c: char| c.is_whitespace() || c == ','), values.as_slice()) {
            ("scale", [s]) => s * s,
            ("scale", [x, y]) => x * y,
            ("matrix", [a, b, c, d, ..]) => a * d - b * c,
            _ => 1.0,
        };
        scale *= area.abs().sqrt();
    }
    scale
}

fn label_sizes(root: roxmltree::Node, scale: f64) -> Option<(f64, f64)> {
    // The stylesheet's sizes by the last class or element name of each selector.
    let mut rules: Vec<(String, String)> = Vec::new();
    for sheet in root.descendants().filter(|node| node.has_tag_name("style") || node.tag_name().name() == "style").filter_map(|node| node.text()) {
        for rule in sheet.split('}') {
            let Some((selectors, body)) = rule.split_once('{') else { continue };
            let Some(size) = declared_size(body) else { continue };
            for selector in selectors.split(',') {
                let last = selector.split_whitespace().last().unwrap_or("");
                let key = last.rfind('.').map_or(last, |dot| &last[dot..]);
                rules.push((key.to_owned(), size.to_owned()));
            }
        }
    }
    let mut sizes: Vec<(f64, usize)> = Vec::new();
    let mut stack = vec![(root, 16.0f64, scale, false)];
    while let Some((node, inherited, scale, in_text)) = stack.pop() {
        if node.is_text() {
            let letters = node.text().unwrap_or("").chars().filter(|c| !c.is_whitespace()).count();
            if in_text && letters > 0 { sizes.push((inherited * scale, letters)); }
            continue;
        }
        let name = node.tag_name().name();
        if !node.is_element() || matches!(name, "style" | "defs" | "title" | "desc" | "metadata") { continue; }
        let class = node.attribute("class").unwrap_or("");
        let from_sheet = rules.iter().rev().find(|(key, _)| key == name || key.strip_prefix('.').is_some_and(|key| class.split_whitespace().any(|c| c == key)));
        let own = node.attribute("style").and_then(declared_size)
            .or(from_sheet.map(|(_, size)| size.as_str()))
            .or(node.attribute("font-size"));
        let size = own.map_or(inherited, |value| font_size(value, inherited));
        let scale = scale * node.attribute("transform").map_or(1.0, transform_scale);
        stack.extend(node.children().map(|child| (child, size, scale, in_text || name == "text")));
    }
    sizes.retain(|(size, _)| size.is_finite() && *size > 0.0);
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let letters: usize = sizes.iter().map(|(_, count)| count).sum();
    let at = |share: f64| {
        let mut seen = 0;
        sizes.iter().find(|(_, count)| { seen += count; seen as f64 > letters as f64 * share }).map(|(size, _)| *size)
    };
    // One stray tiny mark does not decide the smallest size.
    Some((at(0.5)?, at(0.05)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_labels_shrink_to_the_text_and_nothing_grows() {
        let svg = |label: u32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 700 300"><text font-size="{label}">40</text></svg>"#);
        assert_eq!(shown_scale(&svg(32), 16.0), 0.5);
        assert_eq!(shown_scale(&svg(10), 16.0), 1.0);
        assert_eq!(shown_scale(&svg(32), 0.0), 1.0);
        assert_eq!(shown_scale(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#, 16.0), 1.0);
    }

    #[test]
    fn sizes_follow_units_view_box_and_nested_text_styles() {
        let size = picture_size(br#"<svg xmlns="http://www.w3.org/2000/svg" width="500" viewBox="0 0 1000 400"><style>.k{font-size:40px}</style><text class="k">KEYKEY</text><g transform="scale(2)" font-size="11"><text>R<tspan font-size="50%">bb</tspan></text></g></svg>"#).unwrap();
        assert_eq!((size.width, size.height), (500.0, 200.0));
        assert_eq!(size.labels, Some((20.0, 5.5)));
        let size = picture_size(br#"<?xml version="1.0"?><!DOCTYPE svg PUBLIC "a" "b"><svg xmlns="http://www.w3.org/2000/svg" width="72pt" height="36pt"><path d="M0 0"/></svg>"#).unwrap();
        assert_eq!((size.width, size.height, size.labels), (96.0, 48.0, None));
        assert_eq!(declared_size("fill:red; font: 10px 'DejaVu Sans'"), Some("10px"));
        assert!(picture_size(b"<svg>").is_none() && picture_size(b"nonsense").is_none());
    }
}
