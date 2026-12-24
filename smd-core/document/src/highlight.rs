//! `==highlighted==` text, which the Markdown parser does not know.

use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{LiveSpan, LiveStyle, Prepared};

/// A highlight's two `==` markers, as byte ranges of the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlight {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Highlight {
    /// The highlighted words between the markers.
    pub fn body(&self) -> Range<usize> {
        self.open.end..self.close.start
    }
}

/// Every highlight in `source`: `==` pairs within one block's text, so never
/// in code, maths, HTML or properties, nor escaped, nor part of a `===` run.
pub fn highlights(source: &str) -> Vec<Highlight> {
    if !source.contains("==") {
        return Vec::new();
    }
    highlights_in(source, &Prepared::new(source))
}

pub(crate) fn highlights_in(source: &str, prepared: &Prepared<'_>) -> Vec<Highlight> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut opener: Option<usize> = None;
    let mut verbatim = 0u32;
    // Past the last `==` looked at, for a pair split across two text events.
    let mut seen = 0;
    for (event, range) in prepared.events() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::HtmlBlock) => {
                verbatim += 1;
                opener = None;
            }
            Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_) | TagEnd::HtmlBlock) => verbatim = verbatim.saturating_sub(1),
            // Marks inside a highlight do not end it; a block's edge does.
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. } | Tag::Subscript | Tag::Superscript)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image | TagEnd::Subscript | TagEnd::Superscript) => {}
            Event::Start(_) | Event::End(_) | Event::Rule => opener = None,
            Event::Text(_) if verbatim == 0 => {
                let mut at = range.start.max(seen);
                while at < range.end {
                    if bytes[at] != b'=' {
                        at += 1;
                        continue;
                    }
                    let from = at - bytes[..at].iter().rev().take_while(|byte| **byte == b'=').count();
                    let to = at + bytes[at..].iter().take_while(|byte| **byte == b'=').count();
                    let escaped = bytes[..from].iter().rev().take_while(|byte| **byte == b'\\').count() % 2 == 1;
                    at = to;
                    seen = to;
                    if to - from != 2 || escaped {
                        continue;
                    }
                    let opens = source[to..].chars().next().is_some_and(|c| !c.is_whitespace());
                    let closes = source[..from].chars().next_back().is_some_and(|c| !c.is_whitespace());
                    match opener {
                        Some(start) if closes && from > start + 2 => {
                            found.push(Highlight { open: start..start + 2, close: from..to });
                            opener = None;
                        }
                        _ if opens => opener = Some(from),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// Live's spans for the highlights: the markers it hides and the words it washes.
pub fn highlight_spans(source: &str) -> Vec<LiveSpan> {
    highlights(source)
        .into_iter()
        .flat_map(|mark| {
            [
                LiveSpan { bytes: mark.body(), style: LiveStyle::Highlight },
                LiveSpan { bytes: mark.open, style: LiveStyle::Marker },
                LiveSpan { bytes: mark.close, style: LiveStyle::Marker },
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rich_presentation_html, rich_presentation_html_literal_highlights, MARK};

    fn words(source: &str) -> Vec<&str> {
        highlights(source).iter().map(|mark| &source[mark.body()]).collect()
    }

    #[test]
    fn pairs_are_found_in_text_only() {
        assert_eq!(words("a ==two words== and ==**bold**== b"), ["two words", "**bold**"]);
        assert_eq!(words("- ==item==\n\n> ==quoted==\n\n| ==cell== | x |\n|---|---|\n| a | b |"), ["item", "quoted", "cell"]);
        assert!(words("a == b == c").is_empty());
        assert!(words("`==code==` and $a == b$ and \\==escaped== x\n\n```\n==fenced==\n```").is_empty());
        assert!(words("Title\n===\n\n==one\n\ntwo==").is_empty());
    }

    #[test]
    fn read_marks_the_words_and_drops_the_markers() {
        let blocks = rich_presentation_html("a ==**b** c== d");
        let runs = &blocks[0].runs;
        assert_eq!(runs.iter().map(|run| run.text.as_str()).collect::<String>(), "a b c d");
        let marked: String = runs.iter().filter(|run| run.marks & MARK != 0).map(|run| run.text.as_str()).collect();
        assert_eq!(marked, "b c");
        let literal = rich_presentation_html_literal_highlights("a ==b== d");
        assert_eq!(literal[0].runs[0].text, "a ==b== d");
    }
}
