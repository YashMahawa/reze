//! Search across notes: the matches in one note's Markdown, line by line,
//! ignoring case (ß is ss, ﬁ is fi) unless asked, with drawings' source
//! left out unless asked. Offsets are given in bytes and in UTF-16 units.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

/// Characters (UTF-16 units) of a line a result shows.
const SNIPPET: usize = 140;

/// Fences whose source is a drawing, not the note's words.
const DRAWINGS: [&str; 6] = ["svg", "svg+xml", "image/svg+xml", "mermaid", "reze-chart", "smd-chart"];

pub struct Query {
    text: String,
    case: bool,
    drawings: bool,
}

#[derive(Debug, PartialEq)]
pub struct Match {
    /// From 1.
    pub line: usize,
    /// In the note, in bytes.
    pub span: Range<usize>,
    /// In the note and in the line, in UTF-16 units.
    pub units: Range<usize>,
    pub column: usize,
}

impl Query {
    /// `case`: only as typed. `drawings`: diagrams' and pictures' source too.
    pub fn new(text: &str, case: bool, drawings: bool) -> Self {
        Query { text: if case { text.to_owned() } else { fold(text).0 }, case, drawings }
    }

    /// Up to `limit` matches in `markdown`, and whether there were more.
    pub fn matches(&self, markdown: &str, limit: usize) -> (Vec<Match>, bool) {
        self.matches_outside(markdown, limit, |markdown| if self.drawings { Vec::new() } else { drawings(markdown) })
    }

    /// `matches`, leaving out the ranges `hidden` gives (in order), asked
    /// only of a note that may match.
    pub fn matches_outside(&self, markdown: &str, limit: usize, hidden: impl FnOnce(&str) -> Vec<Range<usize>>) -> (Vec<Match>, bool) {
        let mut found = Vec::new();
        if self.text.is_empty() || !self.may_match(markdown) {
            return (found, false);
        }
        let hidden = hidden(markdown);
        let (mut offset, mut units, mut zone) = (0, 0, 0);
        for (number, line) in markdown.split_inclusive('\n').enumerate() {
            let text = line.trim_end_matches('\n').trim_end_matches('\r');
            let end = offset + text.len();
            // Between the drawings, so no match crosses into one.
            let mut from = offset;
            while from < end {
                while hidden.get(zone).is_some_and(|zone| zone.end <= from) {
                    zone += 1;
                }
                let (to, next) = match hidden.get(zone) {
                    Some(zone) if zone.start <= from => (from, zone.end),
                    Some(zone) if zone.start < end => (zone.start, zone.end),
                    _ => (end, end),
                };
                for span in self.in_line(&markdown[from..to]) {
                    if found.len() >= limit {
                        return (found, true);
                    }
                    let span = from + span.start..from + span.end;
                    let column = width(&markdown[offset..span.start]);
                    let start = units + column;
                    found.push(Match { line: number + 1, units: start..start + width(&markdown[span.clone()]), column, span });
                }
                from = next;
            }
            offset += line.len();
            units += width(line);
        }
        (found, false)
    }

    fn may_match(&self, markdown: &str) -> bool {
        if self.case {
            return markdown.contains(&self.text);
        }
        if self.text.is_ascii() && markdown.is_ascii() {
            return find_ascii(markdown.as_bytes(), self.text.as_bytes(), 0).is_some();
        }
        true // Its lines are folded one by one.
    }

    fn in_line(&self, line: &str) -> Vec<Range<usize>> {
        if self.case {
            return line.match_indices(&self.text).map(|(at, text)| at..at + text.len()).collect();
        }
        let mut out = Vec::new();
        if line.is_ascii() {
            if self.text.is_ascii() {
                let mut from = 0;
                while let Some(at) = find_ascii(line.as_bytes(), self.text.as_bytes(), from) {
                    from = at + self.text.len();
                    out.push(at..from);
                }
            }
            return out;
        }
        // `places[i]`: the characters of `line` the folded byte `i` is from.
        let (folded, places) = fold(line);
        let mut from = 0;
        while let Some(at) = folded.get(from..).and_then(|rest| rest.find(&self.text)).map(|at| at + from) {
            let end = at + self.text.len();
            // Only whole characters: "s" is not half a ß.
            let whole = |edge: usize| edge == 0 || edge == places.len() || places[edge].0 != places[edge - 1].0;
            if !whole(at) || !whole(end) {
                from = at + folded[at..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
            out.push(places[at].0..places[end - 1].1);
            from = end;
        }
        out
    }
}

fn width(text: &str) -> usize {
    if text.is_ascii() { text.len() } else { text.chars().map(char::len_utf16).sum() }
}

fn find_ascii(text: &[u8], lower: &[u8], from: usize) -> Option<usize> {
    let first = *lower.first()?;
    let last = text.len().checked_sub(lower.len())?;
    (from..=last).find(|&at| text[at].to_ascii_lowercase() == first && text[at..at + lower.len()].eq_ignore_ascii_case(lower))
}

/// `text` with case folded, and which bytes of `text` each byte came from.
fn fold(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut out = String::with_capacity(text.len());
    let mut places = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ſ' => out.push('s'),
            'ς' => out.push('σ'),
            'µ' => out.push('μ'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            _ => out.extend(c.to_lowercase()),
        }
        places.resize(out.len(), (at, at + c.len_utf8()));
    }
    (out, places)
}

/// Byte ranges of `markdown` that are a drawing's source: diagram and chart
/// fences, a fence that holds an SVG, and inline `<svg>` outside fences.
pub fn drawings(markdown: &str) -> Vec<Range<usize>> {
    static PATTERNS: OnceLock<[Regex; 3]> = OnceLock::new();
    let [fence, open, close] = PATTERNS.get_or_init(|| {
        [r"^[ \t]{0,3}(`{3,}|~{3,})(.*)$", r"(?i)<svg\b[^>]*>", r"(?i)</svg\s*>"].map(|pattern| Regex::new(pattern).unwrap())
    });
    struct Open {
        marker: u8,
        width: usize,
        start: usize,
        drawing: bool,
        probe: String,
        lines: usize,
    }
    let is_svg = |probe: &str| probe.trim_start().get(..4).is_some_and(|start| start.eq_ignore_ascii_case("<svg"));
    let (mut zones, mut fences) = (Vec::new(), Vec::new());
    let mut current: Option<Open> = None;
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let body = body.strip_suffix('\r').unwrap_or(body);
        let end = offset + line.len();
        let marks = if body.contains("```") || body.contains("~~~") { fence.captures(body) } else { None };
        match (marks, current.as_mut()) {
            (Some(marks), None) => {
                let name = marks[2].split_whitespace().next().unwrap_or_default().to_lowercase();
                current = Some(Open {
                    marker: marks[1].as_bytes()[0],
                    width: marks[1].len(),
                    start: offset,
                    drawing: DRAWINGS.contains(&name.as_str()),
                    probe: String::new(),
                    lines: 0,
                });
            }
            (Some(marks), Some(open)) => {
                if marks[1].as_bytes()[0] == open.marker && marks[1].len() >= open.width {
                    fences.push(open.start..end);
                    if open.drawing || is_svg(&open.probe) {
                        zones.push(open.start..end);
                    }
                    current = None;
                }
            }
            (None, Some(open)) if open.lines < 4 => {
                open.probe.extend(body.chars().take(512));
                open.probe.push('\n');
                open.lines += 1;
            }
            _ => {}
        }
        offset = end;
    }
    if let Some(open) = current {
        fences.push(open.start..markdown.len());
        if open.drawing || is_svg(&open.probe) {
            zones.push(open.start..markdown.len());
        }
    }
    let mut from = 0;
    while let Some(tag) = open.find_at(markdown, from) {
        if let Some(fence) = fences.iter().find(|fence| fence.contains(&tag.start())) {
            from = fence.end;
        } else if tag.as_str().ends_with("/>") {
            zones.push(tag.range());
            from = tag.end();
        } else {
            from = close.find_at(markdown, tag.end()).map_or(markdown.len(), |end| end.end());
            zones.push(tag.start()..from);
        }
    }
    zones.sort_by_key(|zone| zone.start);
    zones
}

/// The part of the line around `found` that a result shows, with "…" where
/// it is cut, and where the match is in it (UTF-16 units).
pub fn snippet(markdown: &str, found: &Match) -> (String, Range<usize>) {
    let start = markdown[..found.span.start].rfind('\n').map_or(0, |at| at + 1);
    let end = markdown[found.span.end..].find('\n').map_or(markdown.len(), |at| at + found.span.end);
    let line = markdown[start..end].trim_end_matches('\r');
    let text = line.trim_start_matches([' ', '\t']);
    let lead = line.len() - text.len();
    let text: Vec<u16> = text.trim_end_matches([' ', '\t', '\r']).encode_utf16().collect();
    let from = found.column.saturating_sub(lead).min(text.len());
    let to = (found.column + found.units.len()).saturating_sub(lead).clamp(from, text.len());
    if text.len() <= SNIPPET {
        return (String::from_utf16_lossy(&text), from..to);
    }
    let before = (SNIPPET.saturating_sub((to - from).max(1)) / 2).max(16);
    let mut first = from.saturating_sub(before);
    let mut last = (first + SNIPPET).min(text.len());
    if last - first < SNIPPET {
        first = last - SNIPPET;
    }
    let low = |unit: u16| (0xdc00..0xe000).contains(&unit);
    if first > 0 && low(text[first]) {
        first -= 1;
    }
    if last < text.len() && low(text[last]) {
        last += 1;
    }
    let cut = usize::from(first > 0);
    let place = |at: usize| cut + at.saturating_sub(first).min(last - first);
    let body = String::from_utf16_lossy(&text[first..last]);
    let shown = format!("{}{body}{}", if first > 0 { "…" } else { "" }, if last < text.len() { "…" } else { "" });
    (shown, place(from)..place(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, query: &str) -> Vec<&'a str> {
        Query::new(query, false, false).matches(text, 50).0.into_iter().map(|hit| &text[hit.span]).collect()
    }

    #[test]
    fn case_and_ligatures_fold_to_whole_characters() {
        assert_eq!(found("Straße STRASSE", "strasse"), ["Straße", "STRASSE"]);
        assert_eq!(found("Straße", "s"), ["S"]);
        assert_eq!(found("Waſſer", "wasser"), ["Waſſer"]);
        assert_eq!(found("oﬃce Office", "office"), ["oﬃce", "Office"]);
        assert_eq!(found("ΟΔΟΣ οδός", "οδοσ"), ["ΟΔΟΣ"]);
        assert_eq!(found("İstanbul", "i\u{307}st"), ["İst"]);
        assert_eq!(found("नमस्ते दुनिया", "दुनिया"), ["दुनिया"]);
        assert!(Query::new("Cat", true, false).matches("cat", 9).0.is_empty());
    }

    #[test]
    fn offsets_are_utf16_and_lines_count_from_one() {
        let (hits, more) = Query::new("cat", false, false).matches("😀 é\r\n😀 Cat cat", 1);
        assert_eq!((hits[0].line, hits[0].column, hits[0].units.clone(), more), (2, 3, 9..12, true));
    }

    #[test]
    fn drawings_are_left_out_unless_asked() {
        let text = "cat\n```mermaid\ncat\n```\n~~~\n<svg>cat</svg>\n~~~\n```js\ncat\n```\n<svg>cat</svg> cat\n```reze-chart\ncat";
        assert_eq!(found(text, "cat").len(), 3);
        assert_eq!(Query::new("cat", false, true).matches(text, 50).0.len(), 7);
    }

    #[test]
    fn snippets_keep_the_match_and_say_where_they_cut() {
        let text = format!("  {} needle {}", "😀".repeat(100), "x".repeat(200));
        let hit = &Query::new("needle", false, false).matches(&text, 5).0[0];
        let (shown, at) = snippet(&text, hit);
        let units: Vec<u16> = shown.encode_utf16().collect();
        assert_eq!(String::from_utf16(&units[at]).unwrap(), "needle");
        assert!(shown.starts_with('…') && shown.ends_with('…') && !shown.contains('\u{fffd}'));
    }
}
