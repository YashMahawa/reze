//! What an editor reads from a note's Markdown source without laying it
//! out: its headings, where a `#fragment` points, and its word count.

use std::sync::OnceLock;

use regex::Regex;

/// One heading; `offset` is the byte its line starts at.
#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub title: String,
    pub level: u8,
    pub offset: usize,
}

struct Patterns {
    atx: Regex,
    underline: Regex,
    fence: Regex,
    link: Regex,
    emphasis: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let regex = |pattern: &str| Regex::new(pattern).unwrap();
        Patterns {
            atx: regex(r"^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$"),
            underline: regex(r"^ {0,3}(=+|-+)[ \t]*$"),
            fence: regex(r"^ {0,3}(`{3,}|~{3,})"),
            link: regex(r"!?\[([^\]]*)\]\([^)]*\)"),
            emphasis: regex(r"\*\*|__|~~|`"),
        }
    })
}

/// The headings outside fenced code, front matter, quotes and tables:
/// `# Title`, and `Title` over `===` or `---`. Linear in the note's size.
pub fn headings(markdown: &str, limit: usize) -> Vec<Heading> {
    let patterns = patterns();
    let clean = |title: &str| patterns.emphasis.replace_all(&patterns.link.replace_all(title, "$1"), "").trim().to_owned();
    let mut out = Vec::new();
    let mut fence: Option<String> = None;
    let mut previous: Option<(&str, usize)> = None;
    let mut front = markdown.starts_with("---\n") || markdown.starts_with("---\r\n");
    let mut offset = 0;
    for (index, line) in markdown.split_inclusive('\n').enumerate() {
        if out.len() >= limit {
            break;
        }
        let start = offset;
        offset += line.len();
        let line = line.trim_end_matches('\n').trim_end_matches('\r');
        let trimmed = line.trim_start();
        let before = previous.take();
        if front {
            front = !(index > 0 && (line == "---" || line == "..."));
        } else if let Some(open) = &fence {
            if trimmed.starts_with(open.as_str()) && trimmed.trim_end().chars().all(|c| open.starts_with(c)) {
                fence = None;
            }
        } else if let Some(marks) = patterns.fence.captures(line) {
            fence = Some(marks[1].to_owned());
        } else if let Some(atx) = patterns.atx.captures(line) {
            let title = atx.get(2).map_or("", |title| title.as_str());
            out.push(Heading { title: clean(title), level: atx[1].len() as u8, offset: start });
        } else if let (Some(marks), Some((title, at))) = (patterns.underline.captures(line), before) {
            out.push(Heading { title: clean(title), level: if marks[1].starts_with('=') { 1 } else { 2 }, offset: at });
        } else if !(trimmed.is_empty() || line.starts_with("    ") || trimmed.starts_with(['>', '|'])) {
            previous = Some((line, start));
        }
    }
    out.retain(|heading| !heading.title.is_empty());
    out
}

/// The title a `#fragment` names (its place in `titles`), by anchor.
pub fn heading_named<'a>(titles: impl IntoIterator<Item = &'a str>, fragment: &str) -> Option<usize> {
    let wanted = crate::anchors::fragment_slug(fragment)?;
    let mut ids = crate::anchors::HeadingIds::default();
    titles.into_iter().position(|title| ids.next(title) == wanted)
}

/// The byte a link's `#fragment` points at: a `^block`, or a heading by
/// anchor, else by title.
pub fn anchor_offset(markdown: &str, fragment: &str) -> Option<usize> {
    let wanted = fragment.trim();
    if let Some(block) = wanted.strip_prefix('^') {
        let chars = crate::editing::block_offset(markdown, block)?;
        return Some(markdown.char_indices().nth(chars).map_or(markdown.len(), |(at, _)| at));
    }
    if wanted.is_empty() {
        return None;
    }
    let all = headings(markdown, 2000);
    let lower = wanted.to_lowercase();
    heading_named(all.iter().map(|heading| heading.title.as_str()), wanted)
        .or_else(|| all.iter().position(|heading| heading.title.to_lowercase() == lower))
        .map(|at| all[at].offset)
}

/// Words (with a letter or number in them) and characters but line breaks.
pub fn counts(text: &str) -> (usize, usize) {
    (
        text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count(),
        text.chars().filter(|c| !matches!(c, '\n' | '\r')).count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_skip_code_front_matter_and_quotes() {
        let text = "---\ntitle: x\n# no\n---\n# Intro **bold**\n\ntext\n```\n# code\n```\nSetext\n===\n\n## [Link](a.md) ##\nSub\n---\n> # quoted\n### مرحبا\n";
        let found = headings(text, 99);
        assert_eq!(found.iter().map(|h| (h.title.as_str(), h.level)).collect::<Vec<_>>(), [("Intro bold", 1), ("Setext", 1), ("Link", 2), ("Sub", 2), ("مرحبا", 3)]);
        assert!(text[found[1].offset..].starts_with("Setext"));
        assert!(headings("```\n# inside\n", 9).is_empty());
        assert_eq!(headings("# A\r\n#\r\n", 9).len(), 1);
    }

    #[test]
    fn fragments_find_headings_and_blocks() {
        let text = "é\n# Study notes\n# Study notes\npara ^x1\n";
        assert_eq!(anchor_offset(text, "Study%20notes"), Some(3));
        assert_eq!(anchor_offset(text, "study-notes-1"), Some(17));
        assert_eq!(anchor_offset(text, "^x1"), Some(31));
        assert_eq!(anchor_offset(text, "gone"), None);
    }

    #[test]
    fn counts_words_not_marks() {
        assert_eq!(counts("# Two words\n- 😀 —\u{a0}नमस्ते"), (3, 23));
    }
}
