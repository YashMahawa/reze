//! Pure Markdown scanning, heading resolution, search, paging and patching
//! (0.8's `agent/source_ops.py`). Offsets agents see are code points.

use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;
use unicode_general_category::{get_general_category, GeneralCategory as G};

use super::{Error, Result};

pub const MAX_PAGE_CHARS: i64 = 12_000;
pub const MAX_OUTLINE_PAGE: i64 = 80;
const MAX_QUERY_CHARS: usize = 500;
const MAX_TEXT: usize = 20_000_000;

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("fixed pattern")
}
static HEADING: LazyLock<Regex> = LazyLock::new(|| fixed(r"^(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$"));
static FENCE: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\s{0,3}(`{3,}|~{3,})"));
static BRACED: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\.?([A-Za-z][A-Za-z0-9_-]*)(?:$|[\s,#])"));

fn bad(message: impl Into<String>) -> Error {
    Error::document(message)
}

/// Code-point positions of a string, without an index per character.
pub struct Chars<'a> {
    pub text: &'a str,
    /// Byte offset of every `STEP`th character.
    marks: Vec<usize>,
    pub len: usize,
}

const STEP: usize = 256;

impl<'a> Chars<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut marks = Vec::new();
        let mut len = 0;
        for (byte, _) in text.char_indices() {
            if len % STEP == 0 {
                marks.push(byte);
            }
            len += 1;
        }
        Self { text, marks, len }
    }

    /// The byte offset of character `at` (the end when past it).
    pub fn byte(&self, at: usize) -> usize {
        if at >= self.len {
            return self.text.len();
        }
        let start = self.marks[at / STEP];
        self.text[start..].char_indices().nth(at % STEP).map_or(self.text.len(), |(byte, _)| start + byte)
    }

    /// The character offset of byte `at`, a character boundary.
    pub fn index(&self, at: usize) -> usize {
        if at >= self.text.len() {
            return self.len;
        }
        let mark = self.marks.partition_point(|&byte| byte <= at).saturating_sub(1);
        mark * STEP + self.text[self.marks[mark]..at].chars().count()
    }

    pub fn slice(&self, from: usize, to: usize) -> &'a str {
        let from = self.byte(from);
        &self.text[from..self.byte(to).max(from)]
    }
}

/// Python's `str.splitlines(keepends=True)`.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut end = rest.len();
        for (at, c) in rest.char_indices() {
            if matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}') {
                end = at + c.len_utf8();
                if c == '\r' && rest[end..].starts_with('\n') {
                    end += 1;
                }
                break;
            }
        }
        let (line, tail) = rest.split_at(end);
        rest = tail;
        Some(line)
    })
}

fn body_of(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

fn fence_language(info: &str) -> String {
    let trimmed = info.trim();
    if trimmed.len() >= 4 && trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Some(found) = BRACED.captures(trimmed[1..trimmed.len() - 1].trim()) {
            let lower = found[1].to_lowercase();
            if matches!(lower.as_str(), "python" | "py" | "mermaid") {
                return lower;
            }
        }
    }
    trimmed.split_whitespace().next().unwrap_or("").to_lowercase()
}

/// A fenced block: byte offsets of its body, and its body's lines.
pub struct Fence {
    body_start: usize,
    body_end: usize,
    line_start: usize,
    line_end: usize,
    svg: bool,
    diagram: bool,
}

struct Open {
    mark: u8,
    size: usize,
    body_start: usize,
    line_start: usize,
    svg: bool,
    diagram: bool,
    probe: String,
    probed: usize,
}

impl Open {
    fn close(self, body_end: usize, line_end: usize) -> Fence {
        let svg = self.svg || self.probe.trim_start().to_lowercase().starts_with("<svg");
        Fence {
            body_start: self.body_start,
            body_end,
            line_start: self.line_start,
            line_end: line_end.max(self.line_start),
            svg,
            diagram: self.diagram || svg,
        }
    }
}

struct Heading {
    index: usize,
    level: usize,
    title: String,
    line: usize,
    /// Byte offset of the heading's line, and of its section's end.
    start: usize,
    end: usize,
}

fn scan(text: &str) -> (Vec<Heading>, Vec<Fence>) {
    let front = reze_core::frontmatter::parse_frontmatter(text).map_or(0, |front| front.end);
    let (mut headings, mut fences) = (Vec::new(), Vec::new());
    let (mut offset, mut number) = (0, 1);
    let mut open: Option<Open> = None;
    for line in lines(text) {
        let next = offset + line.len();
        let body = body_of(line);
        if offset >= front {
            if let Some(found) = FENCE.captures(body) {
                let marker = found.get(1).expect("group");
                let mark = marker.as_str().as_bytes()[0];
                match open.as_ref() {
                    None => {
                        let language = fence_language(&body[marker.end()..]);
                        let svg = matches!(language.as_str(), "svg" | "svg+xml" | "image/svg+xml");
                        open = Some(Open {
                            mark,
                            size: marker.len(),
                            body_start: next,
                            line_start: number + 1,
                            svg,
                            diagram: svg || matches!(language.as_str(), "mermaid" | "reze-chart" | "reze-chart"),
                            probe: String::new(),
                            probed: 0,
                        });
                    }
                    Some(fence) if mark == fence.mark && marker.len() >= fence.size => {
                        let fence = open.take().expect("open");
                        fences.push(fence.close(offset, number - 1));
                    }
                    Some(_) => {}
                }
            } else if let Some(fence) = open.as_mut() {
                if !fence.svg && fence.probed < 4 {
                    fence.probe.extend(body.chars().take(512));
                    fence.probed += 1;
                }
            } else if let Some(found) = HEADING.captures(body) {
                headings.push(Heading {
                    index: headings.len(),
                    level: found[1].len(),
                    title: found[2].chars().take(300).collect(),
                    line: number,
                    start: offset,
                    end: text.len(),
                });
            }
        }
        offset = next;
        number += 1;
    }
    if let Some(fence) = open {
        fences.push(fence.close(text.len(), number - 1));
    }
    let mut stack: Vec<usize> = Vec::new();
    for at in 0..headings.len() {
        while let Some(&top) = stack.last() {
            if headings[top].level < headings[at].level {
                break;
            }
            headings[top].end = headings[at].start;
            stack.pop();
        }
        stack.push(at);
    }
    (headings, fences)
}

fn heading_json(chars: &Chars, heading: &Heading) -> Value {
    let start = chars.index(heading.start);
    json!({"index": heading.index, "level": heading.level, "title": heading.title, "line": heading.line,
        "start": start, "sectionStart": start, "sectionEnd": chars.index(heading.end)})
}

pub fn outline(source: &str, offset: i64, limit: i64) -> Result<Map<String, Value>> {
    let (headings, _) = scan(source);
    if offset < 0 || offset as usize > headings.len() {
        return Err(bad("outline offset must be between 0 and the heading count"));
    }
    if !(1..=MAX_OUTLINE_PAGE).contains(&limit) {
        return Err(bad(format!("outline limit must be between 1 and {MAX_OUTLINE_PAGE}")));
    }
    let chars = Chars::new(source);
    let start = offset as usize;
    let end = headings.len().min(start + limit as usize);
    let page: Vec<Value> = headings[start..end].iter().map(|h| heading_json(&chars, h)).collect();
    let next = (end < headings.len()).then_some(end);
    Ok(object(json!({"headings": page, "offset": offset, "total": headings.len(), "nextOffset": next,
        "truncated": end < headings.len(), "documentLength": chars.len})))
}

pub fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Lowercase letters and numbers, joined by `-`.
fn slug(title: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let text = title.nfkd().collect::<String>().to_lowercase();
    text.split(|c: char| !word(c) || c == '_').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// A letter, number or underscore.
fn word(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric() || matches!(get_general_category(c),
        G::UppercaseLetter | G::LowercaseLetter | G::TitlecaseLetter | G::ModifierLetter | G::OtherLetter
        | G::DecimalNumber | G::LetterNumber | G::OtherNumber)
}

fn ambiguous(selector: &str, matches: &[&Heading]) -> Error {
    let mut candidates = matches.iter().take(5)
        .map(|h| format!("{}: {} (line {})", h.index, h.title.chars().take(80).collect::<String>(), h.line))
        .collect::<Vec<_>>().join("; ");
    if matches.len() > 5 {
        candidates.push_str("; …");
    }
    let shown: String = selector.chars().take(80).collect();
    bad(format!("Heading selector '{shown}' is ambiguous ({} matches); candidates: {candidates}. Use an outline index or a more specific exact title/slug.", matches.len()))
}

/// A zero-based outline index, or an exact title, slug or section number.
fn resolve<'a>(headings: &'a [Heading], selector: &Value) -> Result<&'a Heading> {
    if let Some(index) = selector.as_i64() {
        return usize::try_from(index).ok().and_then(|i| headings.get(i))
            .ok_or_else(|| bad(format!("Heading index {index} is not present in this document")));
    }
    let query = selector.as_str().map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 300)
        .ok_or_else(|| bad("heading must be an outline index or exact title, slug, or numbered heading prefix"))?;
    let wanted = slug(query);
    let tries: [Box<dyn Fn(&Heading) -> bool>; 3] = [
        Box::new(|h| h.title == query),
        Box::new(move |h| slug(&h.title) == wanted),
        Box::new(|h| {
            let numbered = query.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
            numbered && h.title.strip_prefix(query).is_some_and(|rest| match rest.chars().next() {
                None => true,
                Some('.') => rest[1..].starts_with(char::is_whitespace),
                Some(c) => c.is_whitespace() || matches!(c, ':' | ')' | '-' | '—'),
            })
        }),
    ];
    for matching in tries {
        let found: Vec<&Heading> = headings.iter().filter(|h| matching(h)).collect();
        match found.len() {
            0 => {}
            1 => return Ok(found[0]),
            _ => return Err(ambiguous(query, &found)),
        }
    }
    let shown: String = query.chars().take(80).collect();
    Err(bad(format!("No heading matches '{shown}'; use an exact title, slug, or outline index")))
}

/// Byte ranges of the fenced diagrams' bodies.
fn diagram_spans(fences: &[Fence]) -> Vec<(usize, usize)> {
    fences.iter().filter(|f| f.diagram).map(|f| (f.body_start, f.body_end)).collect()
}

/// One page of the source; `prose` leaves fenced SVG bodies out, and they
/// cost none of the page.
pub fn read(source: &str, offset: i64, limit: i64, heading: Option<&Value>, view: &str) -> Result<Map<String, Value>> {
    let chars = Chars::new(source);
    if offset < 0 || offset as usize > chars.len {
        return Err(bad("offset must be between 0 and the document character count"));
    }
    if !(1..=MAX_PAGE_CHARS).contains(&limit) {
        return Err(bad(format!("limit must be between 1 and {MAX_PAGE_CHARS}")));
    }
    if view != "prose" && view != "source" {
        return Err(bad("view must be 'prose' or 'source'"));
    }
    let (headings, fences) = scan(source);
    let svg: Vec<(&Fence, usize, usize)> = if view == "prose" {
        fences.iter().filter(|f| f.svg).map(|f| (f, chars.index(f.body_start), chars.index(f.body_end))).collect()
    } else {
        Vec::new()
    };
    let selected = heading.map(|selector| resolve(&headings, selector)).transpose()?;
    let (from, to) = selected.map_or((0, chars.len), |h| (chars.index(h.start), chars.index(h.end)));
    let offset = offset as usize;
    if offset > to {
        return Err(bad(format!("offset must be within the selected section (sectionEnd {to})")));
    }
    let start = if heading.is_none() { offset } else { from.max(offset) };
    let mut cursor = start;
    let mut left = limit as usize;
    let mut end = None;
    for &(_, open, close) in &svg {
        if close <= cursor || open >= to {
            continue;
        }
        if open > cursor {
            let used = (open.min(to) - cursor).min(left);
            cursor += used;
            left -= used;
            if left == 0 {
                end = Some(cursor);
                break;
            }
        }
        cursor = cursor.max(close).min(to);
        if cursor >= to {
            end = Some(to);
            break;
        }
    }
    let end = end.unwrap_or_else(|| to.min(cursor + left));
    let mut text = String::new();
    let mut omissions = Vec::new();
    let mut cursor = start;
    for &(fence, open, close) in &svg {
        let (left, right) = (start.max(open), end.min(close));
        if left >= right {
            continue;
        }
        text.push_str(chars.slice(cursor, left));
        let omitted_lines = (fence.line_end - fence.line_start + 1).max(1);
        omissions.push(json!({"source_start": open, "source_end": close, "line_start": fence.line_start,
            "line_end": fence.line_end, "omitted_chars": close - open, "omitted_lines": omitted_lines}));
        text.push_str(&format!("[SVG omitted: {} chars, source lines {}–{}]\n", close - open, fence.line_start, fence.line_end));
        cursor = right;
    }
    text.push_str(chars.slice(cursor, end));
    let mut result = object(json!({"start": start, "end": end, "total_chars": to - from,
        "next_offset": (end < to).then_some(end), "truncated": end < to, "view": view,
        "returned_chars": text.chars().count(), "text": text, "svg_omissions": omissions,
        "sectionStart": from, "sectionEnd": to, "documentLength": chars.len}));
    if let Some(h) = selected {
        result.insert("heading".into(), json!({"index": h.index, "level": h.level, "title": h.title, "line": h.line}));
    }
    Ok(result)
}

#[derive(Clone, Copy)]
pub struct Search {
    pub limit: i64,
    pub context: i64,
    pub offset: i64,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub exclude_diagrams: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self { limit: 10, context: 100, offset: 0, case_sensitive: false, whole_word: false, regex: false, exclude_diagrams: false }
    }
}

/// The literal, class and anchor subset of regular expressions.
fn safe_pattern(query: &str) -> Result<()> {
    let (mut escaped, mut class) = (false, false);
    for c in query.chars() {
        if escaped {
            if c.is_ascii_digit() || c == 'k' {
                return Err(bad("regex supports no backreferences"));
            }
            if !class && matches!(c, 'b' | 'B') {
                return Err(bad("regex supports no zero-width word-boundary assertions"));
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '[' {
            class = true;
        } else if c == ']' {
            class = false;
        } else if !class && "*+?{}()|".contains(c) {
            return Err(bad("regex supports literals, dot, character classes and anchors only; quantifiers, groups and alternation are not supported"));
        }
    }
    if escaped {
        return Err(bad("regex ends with an incomplete escape"));
    }
    Ok(())
}

pub fn search(source: &str, query: &str, options: Search) -> Result<Map<String, Value>> {
    let Search { limit, context, offset, case_sensitive, whole_word, regex, exclude_diagrams } = options;
    if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(bad(format!("query must contain 1–{MAX_QUERY_CHARS} characters")));
    }
    let chars = Chars::new(source);
    if offset < 0 || offset as usize > chars.len {
        return Err(bad("offset must be between 0 and the document character count"));
    }
    if !(1..=25).contains(&limit) || !(0..=500).contains(&context) {
        return Err(bad("limit must be 1–25 and context 0–500"));
    }
    let pattern = if regex {
        safe_pattern(query)?;
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let pattern = RegexBuilder::new(&pattern)
        .multi_line(true)
        .case_insensitive(!case_sensitive)
        .size_limit(1 << 20)
        .build()
        .map_err(|_| bad("regex is not valid in the supported safe subset"))?;
    if regex && pattern.is_match("") {
        return Err(bad("regex must match at least one character"));
    }
    let spans = if exclude_diagrams { diagram_spans(&scan(source).1) } else { Vec::new() };
    let mut matches = Vec::new();
    let (mut total, mut remaining, mut span) = (0usize, 0usize, 0usize);
    let (mut line, mut counted) = (1usize, 0usize);
    let mut last_end = 0usize;
    for found in pattern.find_iter(source) {
        let (start, end) = (found.start(), found.end());
        if end <= start {
            continue;
        }
        if whole_word && (source[..start].chars().next_back().is_some_and(word) || source[end..].chars().next().is_some_and(word)) {
            continue;
        }
        if exclude_diagrams {
            while span < spans.len() && spans[span].1 <= start {
                span += 1;
            }
            if span < spans.len() && start < spans[span].1 && end > spans[span].0 {
                continue;
            }
        }
        total += 1;
        let first = chars.index(start);
        if first < offset as usize {
            continue;
        }
        remaining += 1;
        if matches.len() < limit as usize {
            let last = chars.index(end);
            let from = first.saturating_sub(context as usize);
            let to = chars.len.min(last + context as usize);
            line += source[counted..start].matches('\n').count();
            counted = start;
            last_end = last;
            matches.push(json!({"offset": first, "line": line, "start": from, "end": to, "snippet": chars.slice(from, to),
                "match": chars.slice(first, last.min(first + 500)),
                "matchOffset": first, "matchLength": last - first, "snippetOffset": from}));
        }
    }
    let more = remaining > matches.len();
    let next = (more && !matches.is_empty()).then_some(last_end);
    Ok(object(json!({"matches": matches, "totalMatches": total, "remainingMatches": remaining,
        "nextOffset": next, "truncated": more})))
}

/// Whether a JSON value is a positive whole number, as line numbers are.
fn positive(value: Option<&Value>) -> Option<usize> {
    value?.as_u64().filter(|&n| n >= 1).map(|n| n as usize)
}

pub fn validate_operations(operations: &Value) -> Result<&Vec<Value>> {
    let list = operations.as_array().filter(|list| (1..=100).contains(&list.len()))
        .ok_or_else(|| bad("Provide 1–100 patch operations"))?;
    if operations.to_string().len() > 64_000 {
        return Err(bad("Patch operations exceed 64 KB"));
    }
    for (index, operation) in list.iter().enumerate() {
        let fail = |message: String| bad(format!("operations[{index}]: {message}"));
        let fields = operation.as_object().ok_or_else(|| fail("Each patch operation must be an object".into()))?;
        let kind = operation["type"].as_str().unwrap_or("");
        let allowed: &[&str] = match kind {
            "replace" => &["count", "expectedCount", "new", "old", "type"],
            "lines" => &["end_line", "start_line", "text", "type"],
            "insert" => &["line", "text", "type"],
            _ => &["type"],
        };
        if let Some(unknown) = fields.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(fail(format!("Unknown field '{unknown}'; expected {}", allowed.join(", "))));
        }
        match kind {
            "replace" => {
                if operation["old"].as_str().is_none_or(str::is_empty) {
                    return Err(fail("replace.old must be non-empty text".into()));
                }
                if !operation["new"].is_string() {
                    return Err(fail("replace.new must be text".into()));
                }
                if fields.contains_key("expectedCount") && positive(fields.get("expectedCount")).is_none() {
                    return Err(fail("replace.expectedCount must be a positive integer".into()));
                }
                if fields.get("count").is_some_and(|count| count != 1 && count != "all") {
                    return Err(fail("replace.count must be 1 or 'all'".into()));
                }
            }
            "lines" => {
                let (start, end) = (positive(fields.get("start_line")), positive(fields.get("end_line")));
                if !matches!((start, end), (Some(start), Some(end)) if end >= start) {
                    return Err(fail("Line range must be 1-based, inclusive, with end_line >= start_line".into()));
                }
                if !operation["text"].is_string() {
                    return Err(fail("lines.text must be text".into()));
                }
            }
            "insert" => {
                if positive(fields.get("line")).is_none() {
                    return Err(fail("insert.line must be a positive 1-based line number".into()));
                }
                if !operation["text"].is_string() {
                    return Err(fail("insert.text must be text".into()));
                }
            }
            _ => return Err(fail("Patch type must be 'replace', 'lines' or 'insert'".into())),
        }
    }
    Ok(list)
}

/// Apply a batch in order; the edited text and each operation's code-point
/// range.
pub fn apply(source: &str, operations: &Value) -> Result<(String, Vec<Value>)> {
    let list = validate_operations(operations)?;
    let mut edited = source.to_owned();
    let mut summaries = Vec::new();
    for (index, operation) in list.iter().enumerate() {
        let fail = |message: String| bad(format!("operations[{index}]: {message}"));
        let kind = operation["type"].as_str().unwrap_or("");
        let before = edited.chars().count();
        let (start, end, next) = if kind == "replace" {
            let old = operation["old"].as_str().unwrap_or("");
            let new = operation["new"].as_str().unwrap_or("");
            let expected = positive(operation.get("expectedCount"));
            let all = operation.get("count").map_or(expected.is_some_and(|n| n > 1), |count| count == "all");
            let found = edited.matches(old).count();
            if found < 1 || (!all && found != 1) || expected.is_some_and(|n| n != found) {
                let wanted = expected.map_or_else(|| if all { "at least one".into() } else { "one".into() }, |n| n.to_string());
                return Err(fail(format!("Exact replacement expected {wanted} match; found {found}")));
            }
            let first = edited.find(old).expect("counted");
            let last = if all { edited.rfind(old).expect("counted") } else { first };
            let next = edited.replacen(old, new, if all { usize::MAX } else { 1 });
            (edited[..first].chars().count(), edited[..last + old.len()].chars().count(), next)
        } else {
            let parts: Vec<&str> = lines(&edited).collect();
            let offset_of = |line: usize| parts[..line].iter().map(|part| part.chars().count()).sum::<usize>();
            let text = operation["text"].as_str().unwrap_or("");
            if kind == "insert" {
                let line = positive(operation.get("line")).expect("validated");
                if line > parts.len() + 1 {
                    return Err(fail(format!("insert.line must be between 1 and {}", parts.len() + 1)));
                }
                let mut text = text.to_owned();
                let breaks = ['\r', '\n', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];
                let delimiter = if edited.contains("\r\n") { "\r\n" } else { "\n" };
                if line == parts.len() + 1 {
                    if parts.last().is_some_and(|last| !last.ends_with(breaks)) {
                        text.insert_str(0, delimiter);
                    }
                } else if !text.is_empty() && !text.ends_with(breaks) {
                    // Inserted before a line: keep it on a line of its own.
                    text.push_str(delimiter);
                }
                let at = offset_of(line - 1);
                let next = [parts[..line - 1].concat(), text, parts[line - 1..].concat()].concat();
                (at, at, next)
            } else {
                let first = positive(operation.get("start_line")).expect("validated");
                let last = positive(operation.get("end_line")).expect("validated");
                if first > parts.len() + 1 || last > parts.len() + 1 {
                    return Err(fail("Line range must be 1-based, inclusive, with end_line <= line_count + 1".into()));
                }
                let to = last.min(parts.len());
                let mut text = text.to_owned();
                if !text.is_empty() && !text.ends_with(['\n', '\r']) && last <= parts.len()
                    && parts[first - 1..to].last().is_some_and(|line| line.ends_with('\n'))
                {
                    let crlf = parts[first - 1..to].last().is_some_and(|line| line.ends_with("\r\n"));
                    text.push_str(if crlf { "\r\n" } else { "\n" });
                }
                let next = [parts[..first - 1].concat(), text, parts[to..].concat()].concat();
                (offset_of(first - 1), offset_of(to), next)
            }
        };
        edited = next;
        if edited.len() > MAX_TEXT {
            return Err(fail("Edited Markdown exceeds the 20 MB limit".into()));
        }
        summaries.push(json!({"operationIndex": index, "type": kind, "startOffset": start, "endOffset": end,
            "deltaChars": edited.chars().count() as i64 - before as i64}));
    }
    Ok((edited, summaries))
}

#[test]
fn inserted_text_keeps_lines_apart() {
    let insert = |source: &str, line: usize, text: &str| apply(source, &json!([{"type":"insert","line":line,"text":text}])).unwrap().0;
    assert_eq!(insert("one\ntwo\n", 1, "NEW"), "NEW\none\ntwo\n");
    assert_eq!(insert("one\ntwo\n", 2, "NEW"), "one\nNEW\ntwo\n");
    assert_eq!(insert("one\ntwo\n", 2, "NEW\n"), "one\nNEW\ntwo\n");
    assert_eq!(insert("one\ntwo", 3, "NEW"), "one\ntwo\nNEW");
    assert_eq!(insert("one\ntwo\n", 3, "NEW"), "one\ntwo\nNEW");
    assert_eq!(insert("one\r\ntwo\r\n", 2, "NEW"), "one\r\nNEW\r\ntwo\r\n");
    assert_eq!(insert("one\ntwo", 2, ""), "one\ntwo");
}
