//! Inert SVG: what Reze writes when an SVG picture leaves a note as its own
//! `.svg` file (an Obsidian ZIP, an unpacked or extracted asset, a Markdown
//! export's `assets/` folder). Browsers run scripts and fetch URLs in such a
//! file, so it carries no scripts, embedded HTML, event handlers, script URLs,
//! external references or stylesheet instructions. The rules match
//! `desktop/documents.py`'s `inert_svg` and fenced-diagram validation.
use roxmltree::{Document, Node, NodeType, ParsingOptions};
use std::ops::Range;

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const ACTIVE: [&str; 5] = ["script", "foreignobject", "iframe", "object", "embed"];
const ANIMATIONS: [&str; 5] = ["set", "animate", "animatemotion", "animatetransform", "animatecolor"];

fn parse(source: &str) -> Option<Document<'_>> {
    let document = Document::parse_with_options(source, ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    let root = document.root_element();
    let svg = root.tag_name().name() == "svg" && matches!(root.tag_name().namespace(), None | Some(SVG_NS));
    svg.then_some(document)
}

/// CSS as a browser reads it: comments dropped and escapes decoded, so
/// `\75rl(` and `@\69mport` are seen as `url(` and `@import`. Lowercase.
fn css_plain(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '\\' => {
                let mut hex = String::new();
                while hex.len() < 6 && chars.peek().is_some_and(char::is_ascii_hexdigit) {
                    hex.push(chars.next().unwrap_or_default());
                }
                if hex.is_empty() {
                    if let Some(c) = chars.next().filter(|c| *c != '\n') {
                        plain.push(c);
                    }
                } else {
                    if chars.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                        chars.next();
                    }
                    let code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                    plain.push(char::from_u32(code).filter(|c| *c != '\0').unwrap_or('\u{FFFD}'));
                }
            }
            c => plain.push(c),
        }
    }
    plain.to_lowercase()
}

/// `url(…)` naming a file or a web address, in a style value or sheet.
pub fn external_css_url(value: &str) -> bool {
    let lower = css_plain(value);
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("url(") {
        let after = rest[at + 4..].trim_start();
        let unquoted = after.strip_prefix(['"', '\'']).unwrap_or(after).trim_start();
        if ["http:", "https:", "//", "file:"].iter().any(|scheme| unquoted.starts_with(scheme)) {
            return true;
        }
        rest = &rest[at + 4..];
    }
    false
}

/// `@import` in a style sheet, however it is spelled.
fn css_import(css: &str) -> bool {
    css_plain(css).contains("@import")
}

/// `javascript:` or `vbscript:`, even spread out with spaces or tabs.
fn script_url(value: &str) -> bool {
    let compact: String =
        value.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect::<String>().to_ascii_lowercase();
    compact.contains("javascript:") || compact.contains("vbscript:")
}

fn attribute_unsafe(name: &str, value: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("on")
        || script_url(value)
        || (name == "href" && !(value.starts_with('#') || value.to_ascii_lowercase().starts_with("data:image/")))
        || external_css_url(value)
}

fn element_unsafe(node: Node<'_, '_>) -> bool {
    let tag = node.tag_name().name().to_ascii_lowercase();
    if ACTIVE.contains(&tag.as_str()) {
        return true;
    }
    if ANIMATIONS.contains(&tag.as_str()) {
        // <set attributeName="href" to="javascript:…"> turns a link active.
        let target = node.attributes().find(|attribute| attribute.name() == "attributeName").map(|attribute| {
            attribute.value().rsplit(':').next().unwrap_or_default().to_ascii_lowercase()
        });
        if target.is_some_and(|target| target == "href" || target.starts_with("on")) {
            return true;
        }
    }
    if tag == "style" {
        let css: String = node.children().filter_map(|child| child.text()).collect();
        return css_import(&css) || external_css_url(&css);
    }
    false
}

/// What [`inert_svg`] removes from a parsed SVG, as byte ranges of `source`.
fn unsafe_ranges(document: &Document<'_>) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for node in document.descendants() {
        match node.node_type() {
            // <?xml-stylesheet href=…?> loads a stylesheet; the XML
            // declaration itself is not a node.
            NodeType::PI => ranges.push(node.range()),
            NodeType::Element if element_unsafe(node) => ranges.push(node.range()),
            NodeType::Element => ranges.extend(
                node.attributes()
                    .filter(|attribute| attribute_unsafe(attribute.name(), attribute.value()))
                    .map(|attribute| attribute.range()),
            ),
            _ => {}
        }
    }
    ranges
}

/// Whether `source` is an SVG image a browser can open without running code
/// or fetching anything.
pub fn svg_is_inert(source: &str) -> bool {
    parse(source).is_some_and(|document| unsafe_ranges(&document).is_empty())
}

/// `source` as an inert SVG: unchanged when it already is one, otherwise with
/// the active parts removed. `None` when it is not an SVG image at all.
pub fn inert_svg(source: &str) -> Option<String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let document = parse(source)?;
    let mut ranges = unsafe_ranges(&document);
    if ranges.is_empty() {
        return Some(source.to_owned());
    }
    ranges.sort_by_key(|range| range.start);
    let mut cleaned = String::with_capacity(source.len());
    let mut at = 0;
    for range in ranges {
        if range.start > at {
            cleaned.push_str(source.get(at..range.start)?);
        }
        at = at.max(range.end);
    }
    cleaned.push_str(source.get(at..)?);
    // Entities can make the tree differ from the text; check the result again.
    svg_is_inert(&cleaned).then_some(cleaned)
}

/// [`inert_svg`] for file bytes (UTF-8).
pub fn inert_svg_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    inert_svg(std::str::from_utf8(bytes).ok()?).map(String::into_bytes)
}

/// The stand-in written for an SVG picture that is not an image at all.
pub const PLACEHOLDER_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_and_commented_css_still_counts_as_external() {
        assert!(external_css_url(r"fill:\75rl(https://e.example/x)"));
        assert!(external_css_url(r"fill:\000075 rl('//e.example/x')"));
        assert!(external_css_url(r"fill:u\rl(HTTPS://e.example/x)"));
        assert!(external_css_url("fill:url(/**/https://e.example/x)"));
        assert!(css_import(r"@\69mport 'x.css';"));
        assert!(!external_css_url(r"fill:url(#grad) /* https: */"));
        let hostile = r#"<svg xmlns='http://www.w3.org/2000/svg'><style>@\69mport '//e.example/s.css';</style><g style='fill:\75rl(https://e.example/f)'/></svg>"#;
        let cleaned = inert_svg(hostile).unwrap();
        assert!(!cleaned.contains("e.example"), "{cleaned}");
    }

    const HOSTILE: &str = concat!(
        "<?xml version='1.0'?><?xml-stylesheet href='https://e.example/s.css'?>",
        "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' onload='a()'>",
        "<script>a()</script><SCRIPT>b()</SCRIPT><foreignObject><p>h</p></foreignObject>",
        "<iframe/><object/><embed/><a href=' java\tscript:c()'><text>t</text></a>",
        "<animate attributeName='xlink:href' values='#a;javascript:d()'/>",
        "<set attributeName='onclick' to='e()'/><image xlink:href='http://e.example/p.png'/>",
        "<style>@import url(//e.example/x.css);</style><g style=\"fill:url('https://e.example/f')\"/>",
        "<image href='data:image/png;base64,AAAA'/><rect width='1' height='1'/></svg>",
    );

    #[test]
    fn clean_svg_is_kept_byte_for_byte() {
        let clean = "<svg xmlns='http://www.w3.org/2000/svg'><rect width='4' height='4'/><use href='#r'/></svg>";
        assert!(svg_is_inert(clean));
        assert_eq!(inert_svg(clean).as_deref(), Some(clean));
        // Matplotlib's DOCTYPE names a DTD URL that no viewer fetches.
        let matplotlib = "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"no\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"\n  \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\"><path d=\"M0 0\"/></svg>";
        assert_eq!(inert_svg(matplotlib).as_deref(), Some(matplotlib));
    }

    #[test]
    fn active_content_is_removed() {
        assert!(!svg_is_inert(HOSTILE));
        let cleaned = inert_svg(HOSTILE).expect("still an SVG image");
        for marker in [
            "script", "SCRIPT", "foreignObject", "iframe", "object", "embed", "onload", "e.example", "stylesheet",
            "<animate", "<set", "@import", "()",
        ] {
            assert!(!cleaned.contains(marker), "{marker} survived: {cleaned}");
        }
        assert!(cleaned.contains("data:image/png;base64,AAAA") && cleaned.contains("<rect"));
        assert!(svg_is_inert(&cleaned));
        assert_eq!(inert_svg(&cleaned).as_deref(), Some(cleaned.as_str()));
    }

    #[test]
    fn entity_markup_cannot_slip_through() {
        let entity = "<!DOCTYPE svg [<!ENTITY s \"<script>alert(1)</script>\">]><svg xmlns='http://www.w3.org/2000/svg'>&s;<rect/></svg>";
        assert!(!svg_is_inert(entity));
        // The entity's markup is cut where it is defined; what is left is inert.
        let cleaned = inert_svg(entity).expect("still an SVG image");
        assert!(svg_is_inert(&cleaned) && !cleaned.contains("script"), "{cleaned}");
    }

    #[test]
    fn non_svg_is_refused() {
        for source in ["<html/>", "not xml", "<x:svg xmlns:x='urn:other'/>", "<svg xmlns='urn:other'/>"] {
            assert!(inert_svg(source).is_none(), "{source}");
        }
        assert!(inert_svg_bytes(b"\xff\xfe").is_none());
        assert!(svg_is_inert(PLACEHOLDER_SVG));
    }
}
