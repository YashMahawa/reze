//! Editing transforms shared by the native editors: list continuation,
//! inline toggles, auto-pairing, paste conversion (links, YouTube cards,
//! HTML), note-name matching and scroll mapping. Pure text in, text out;
//! offsets are in characters so hosts can apply them to their buffers.
use regex::Regex;
use std::sync::LazyLock;
use std::ops::Range;

/// A replacement of `start..end` (characters into the given text) with
/// `text`, leaving the selection at `select` (characters into the result).
#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub select: (usize, usize),
}

static LIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([ \t]*)((?:>[ \t]?)*)(?:([-*+]|(\d{1,9})([.)]))([ \t]+)(\[[ xX]\][ \t]+)?)?").unwrap()
});

/// The structure at the start of a line: indent, quote markers and a list
/// marker (with a task box), and how many characters they take.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LinePrefix {
    pub indent: String,
    pub quote: String,
    pub marker: String,
    pub task: bool,
    pub len: usize,
}

pub fn line_prefix(line: &str) -> LinePrefix {
    let Some(caps) = LIST.captures(line) else { return LinePrefix::default() };
    let text = |index| caps.get(index).map_or("", |m| m.as_str());
    let marker = if caps.get(3).is_some() { format!("{}{}", text(3), text(6)) } else { String::new() };
    LinePrefix {
        indent: text(1).into(),
        quote: text(2).into(),
        marker: format!("{marker}{}", text(7)),
        task: caps.get(7).is_some(),
        len: caps[0].chars().count(),
    }
}

/// What Enter does on a Markdown line.
#[derive(Debug, PartialEq, Eq)]
pub enum Enter {
    /// Insert this text (a newline and the continued marker) at the caret.
    Insert(String),
    /// The item was empty: replace the line's first `len` characters.
    Replace { len: usize, with: String },
    /// Not a list or quote: the toolkit's own newline.
    Default,
}

/// Smart Enter: continue bullets, numbers, tasks and quotes; an empty item
/// ends the list (or steps out one level when nested).
pub fn enter(line: &str, caret: usize) -> Enter {
    let prefix = line_prefix(line);
    if prefix.quote.is_empty() && prefix.marker.is_empty() || caret < prefix.len {
        return Enter::Default;
    }
    let content: String = line.chars().skip(prefix.len).collect();
    if content.trim().is_empty() {
        let with = if !prefix.marker.is_empty() && !prefix.indent.is_empty() {
            // Step out a level, keeping the marker.
            format!("{}{}{}", outdented(&prefix.indent), prefix.quote, prefix.marker.replace("[x]", "[ ]").replace("[X]", "[ ]"))
        } else if !prefix.marker.is_empty() {
            format!("{}{}", prefix.indent, prefix.quote)
        } else {
            // An empty quote line ends the quote: drop one level.
            let quote = prefix.quote.trim_end();
            let mut levels: Vec<&str> = quote.split('>').skip(1).collect();
            levels.pop();
            levels.iter().map(|_| "> ").collect()
        };
        return Enter::Replace { len: prefix.len, with };
    }
    let mut marker = prefix.marker.clone();
    if let Some(caps) = LIST.captures(line) {
        if let Some(number) = caps.get(4).and_then(|m| m.as_str().parse::<u64>().ok()) {
            marker = format!("{}{}{}", number + 1, &caps[5], &caps[6]);
            if prefix.task {
                marker.push_str("[ ] ");
            }
        } else if prefix.task {
            marker = format!("{}{}[ ] ", &caps[3], &caps[6]);
        }
    }
    Enter::Insert(format!("\n{}{}{}", prefix.indent, prefix.quote, marker))
}

fn outdented(indent: &str) -> String {
    if let Some(rest) = indent.strip_prefix('\t') {
        return rest.into();
    }
    let spaces = indent.len() - indent.trim_start_matches(' ').len();
    indent[spaces.min(4)..].into()
}

/// Backspace right after a list marker removes the marker (keeping the
/// indent and quote); returns how many characters before the caret go.
pub fn backspace_marker(line: &str, caret: usize) -> Option<usize> {
    let prefix = line_prefix(line);
    (!prefix.marker.is_empty() && caret == prefix.len).then(|| prefix.marker.chars().count())
}

/// Keep the quote leader in place. Whitespace after its last marker is
/// indentation inside the quote, not indentation of the quote itself.
fn indent_parts(line: &str) -> (&str, &str, &str) {
    let prefix = LIST.find(line).unwrap().as_str();
    let quote_end = prefix.rfind('>').map_or(0, |i| {
        i + 1 + usize::from(line[i + 1..].starts_with([' ', '\t']))
    });
    let rest = &line[quote_end..];
    let body = rest.trim_start_matches([' ', '\t']);
    (&line[..quote_end], &rest[..rest.len() - body.len()], body)
}

/// Tab and Shift+Tab on a line: the prefix length and its replacement.
pub fn shift_indent(line: &str, outdent: bool) -> (usize, String) {
    let (quote, indent, _) = indent_parts(line);
    let next = if outdent { outdented(indent) } else { format!("    {indent}") };
    (quote.len() + indent.len(), format!("{quote}{next}"))
}

/// Tab on whole lines selected by the host. The selection is in characters
/// relative to these lines. Return None to let the editor handle literal Tab.
pub fn indent_lines(before: &str, lines: &str, after: &str, selection: (usize, usize), out: bool) -> Option<Edit> {
    use pulldown_cmark::{Event, Parser, Tag};

    let first = lines.split('\n').next()?;
    let (quote, indent, body) = indent_parts(first);
    let marker = line_prefix(body).marker;
    let listed = !marker.is_empty();
    if !listed && !lines.contains('\n') && !(out && !indent.is_empty()) {
        return None;
    }
    // Use Markdown's fence lengths, nesting and quote rules. Do not treat
    // list-shaped code as a list or replace a selection spanning a fence.
    let context = format!("{before}{lines}");
    let code = Parser::new(&context).into_offset_iter().any(|(event, range)| {
        matches!(event, Event::Start(Tag::CodeBlock(_))) && range.end > before.len()
    });
    let unchanged = || Edit { start: 0, end: lines.chars().count(), text: lines.into(), select: selection };
    if code {
        return (selection.0 != selection.1 || out).then(unchanged);
    }

    let mut level = indent.len();
    let mut previous = None;
    let mut parent = None;
    let mut last_child = None;
    if listed {
        for line in before.lines().rev() {
            let (q, spaces, content) = indent_parts(line);
            if q != quote || line.trim().is_empty() { break; }
            let prefix = line_prefix(content);
            if spaces.len() > level {
                if !prefix.marker.is_empty() && last_child.as_ref().is_none_or(|(depth, _)| spaces.len() < *depth) {
                    last_child = Some((spaces.len(), prefix.marker));
                }
                continue;
            }
            if prefix.marker.is_empty() { break; }
            if spaces.len() == level {
                if previous.is_none() { previous = Some(prefix.marker); }
                if !out { break; }
            } else {
                parent = Some((spaces.len(), prefix.marker));
                break;
            }
        }
        // The first item has no parent to nest under. Four spaces there
        // would turn a top-level list into an indented code block.
        if !out && previous.is_none() { return Some(unchanged()); }
        level = if out {
            parent.as_ref().map_or_else(|| outdented(indent).len(), |p| p.0)
        } else {
            let width = previous.as_deref()?.split('[').next()?.len();
            last_child.as_ref().map_or(level + width.max(4), |p| p.0)
        };
        if level == indent.len() { return Some(unchanged()); }
    }

    let number = |s: &str| -> Option<(usize, char)> {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        let delimiter = s[digits..].chars().next()?;
        matches!(delimiter, '.' | ')').then_some((s[..digits].parse().ok()?, delimiter))
    };
    let mut next = if out { parent } else { last_child }
        .and_then(|(_, marker)| number(&marker)).map_or(1, |(n, _)| n + 1);
    let mut replacement = Vec::new();
    let mut caret = selection.0;
    for line in lines.split('\n') {
        let (q, spaces, content) = indent_parts(line);
        let mut result = if listed && q == quote && spaces.len() >= indent.len() {
            let mut tail = content.to_owned();
            if spaces.len() == indent.len() && !line_prefix(content).marker.is_empty() {
                if let Some((_, delimiter)) = number(content) {
                    let digits = content.find(delimiter)?;
                    tail.replace_range(..digits, &next.to_string());
                    next += 1;
                }
            }
            format!("{q}{}{}{tail}", " ".repeat(level), &spaces[indent.len()..])
        } else {
            let (width, prefix) = shift_indent(line, out);
            format!("{prefix}{}", &line[width..])
        };
        if line.is_empty() { result.clear(); }
        if replacement.is_empty() {
            caret = (caret + result.chars().count()).saturating_sub(line.chars().count());
        }
        replacement.push(result);
    }
    let mut text = replacement.join("\n");
    let select = if selection.0 == selection.1 { (caret, caret) } else { (0, text.chars().count()) };
    let mut end = lines.chars().count();
    // Move the item's indented continuation and children with it. Once
    // back at the outer level only update adjacent ordered siblings.
    if listed {
        let mut following = after.split('\n').skip(1).peekable();
        while let Some(line) = following.peek() {
            let Some(rest) = line.strip_prefix(quote) else { break };
            let Some(child) = rest.strip_prefix(indent) else { break };
            if !child.starts_with([' ', '\t']) || child.trim().is_empty() { break; }
            text.push_str(&format!("\n{quote}{}{child}", " ".repeat(level)));
            end += 1 + line.chars().count();
            following.next();
        }
        if let Some((start, delimiter)) = number(&marker) {
            let mut n = if out { next } else { start };
            for line in following {
                let (q, spaces, body) = indent_parts(line);
                let Some((_, sep)) = number(&line_prefix(body).marker) else { break };
                if q != quote || spaces.len() != level.min(indent.len()) || sep != delimiter { break; }
                text.push_str(&format!("\n{q}{spaces}{n}{}", &body[body.find(sep)?..]));
                end += 1 + line.chars().count();
                n += 1;
            }
        }
    }
    Some(Edit { start: 0, end, text, select })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\'' || c == '-'
}

fn word_at(chars: &[char], caret: usize) -> (usize, usize) {
    let mut start = caret;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = caret;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    (start, end)
}

/// Match the innermost parsed span of this kind around a caret or selection.
/// The parser resolves nesting and escaped markers. Slice the original source
/// to retain any inline formatting inside a link or another span.
fn unwrap_span(text: &str, start: usize, end: usize, marker: &str) -> Option<Edit> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let options = Options::ENABLE_MATH | Options::ENABLE_STRIKETHROUGH;
    let byte = |at| text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let selected = byte(start)..byte(end);
    // The parser knows neither highlights nor note links.
    if marker == "==" {
        return delimited(text, "==", "==").into_iter().find(|range| holds(text, range, start, end)).map(|range| unwrapped(text, range.start + 2..range.end - 2, range, start, end));
    }
    let mut found = None;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if range.start > selected.start || range.end < selected.end { continue; }
        let raw = &text[range.clone()];
        let (left, right) = match (&event, marker) {
            (Event::Start(Tag::Link { .. }), "[]()") if raw.starts_with('[') => {
                let mut depth = 0;
                let mut escape = false;
                let close = raw.char_indices().find_map(|(index, ch)| {
                    if escape { escape = false; return None; }
                    match ch {
                        '\\' => escape = true,
                        '[' => depth += 1,
                        ']' => { depth -= 1; if depth == 0 { return Some(index); } }
                        _ => {}
                    }
                    None
                })?;
                (1, close)
            }
            (Event::Start(Tag::Strong), "**" | "__")
            | (Event::Start(Tag::Emphasis), "*" | "_")
            | (Event::Start(Tag::Strikethrough), "~~")
            | (Event::InlineMath(_), "$")
            | (Event::Code(_), "`") if raw.starts_with(marker) && raw.ends_with(marker) => {
                let width = if marker == "`" { raw.bytes().take_while(|&b| b == b'`').count() } else { marker.len() };
                (width, raw.len() - width)
            }
            _ => continue,
        };
        let from = text[..range.start].chars().count();
        let to = from + raw.chars().count();
        if !(from <= start && end <= to) || (start == end && (start == from || start == to)) {
            continue;
        }
        let body = &raw[left..right];
        let len = body.chars().count();
        let offset = |pos: usize| from + pos.saturating_sub(from + left).min(len);
        found = Some(Edit {
            start: from,
            end: to,
            text: body.into(),
            select: (offset(start), offset(end)),
        });
    }
    found
}

/// The `open`…`close` pairs of one line at a time, outside inline code, as
/// byte ranges that include the markers.
fn delimited(text: &str, open: &str, close: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut base = 0;
    for line in text.split_inclusive('\n') {
        let (mut at, mut from, mut code) = (0, None, false);
        while at < line.len() {
            let rest = &line[at..];
            if let Some(escaped) = rest.strip_prefix('\\') {
                at += 1 + escaped.chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if rest.starts_with('`') {
                code = !code;
            }
            match from {
                None if !code && rest.starts_with(open) => {
                    from = Some(at);
                    at += open.len();
                    continue;
                }
                Some(start) if !code && rest.starts_with(close) => {
                    found.push(base + start..base + at + close.len());
                    from = None;
                    at += close.len();
                    continue;
                }
                _ => at += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
        base += line.len();
    }
    found
}

/// Whether the characters `start..end` lie inside the span at bytes `range`;
/// a bare caret at either outer edge is outside it.
fn holds(text: &str, range: &Range<usize>, start: usize, end: usize) -> bool {
    let from = text[..range.start].chars().count();
    let to = from + text[range.clone()].chars().count();
    from <= start && end <= to && !(start == end && (start == from || start == to))
}

/// The span at bytes `range` replaced by its `body`, keeping the selection.
fn unwrapped(text: &str, body: Range<usize>, range: Range<usize>, start: usize, end: usize) -> Edit {
    let from = text[..range.start].chars().count();
    let to = from + text[range.clone()].chars().count();
    let left = text[range.start..body.start].chars().count();
    let len = text[body.clone()].chars().count();
    let offset = |pos: usize| from + pos.saturating_sub(from + left).min(len);
    Edit { start: from, end: to, text: text[body].into(), select: (offset(start), offset(end)) }
}

/// Link to note: `[[selection or word]]`, or the link's own words again
/// when the selection is already inside one.
pub fn toggle_wikilink(text: &str, start: usize, end: usize) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = (start.min(end).min(chars.len()), start.max(end).min(chars.len()));
    if let Some(range) = delimited(text, "[[", "]]").into_iter().find(|range| holds(text, range, start, end)) {
        let inner = range.start + 2..range.end - 2;
        let body = text[inner.clone()].find('|').map_or(inner.clone(), |bar| inner.start + bar + 1..inner.end);
        return unwrapped(text, body, range, start, end);
    }
    let prefix = line_prefix(text).len;
    let (start, end) = if start == end { word_at(&chars, start) } else { (start.max(prefix.min(end)), end) };
    let inner: String = chars[start..end].iter().collect();
    let length = inner.chars().count();
    Edit { start, end, text: format!("[[{inner}]]"), select: (start + 2, start + 2 + length) }
}

/// A kind of line the toolbar turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Bullet,
    Numbered,
    Task,
    Quote,
}

fn is_numbered(marker: &str) -> bool {
    marker.starts_with(|c: char| c.is_ascii_digit())
}

fn is_kind(prefix: &LinePrefix, kind: Block) -> bool {
    match kind {
        Block::Bullet => !prefix.task && prefix.marker.starts_with(['-', '*', '+']),
        Block::Numbered => !prefix.task && is_numbered(&prefix.marker),
        Block::Task => prefix.task,
        Block::Quote => !prefix.quote.is_empty(),
    }
}

/// Make every line of `lines` a list item, task or quote, or plain again
/// when they all are one already. Blank lines stay out of lists.
pub fn toggle_block(lines: &str, kind: Block) -> String {
    let all_blank = lines.split('\n').all(|line| line.trim().is_empty());
    let skip = |line: &str| !all_blank && line.trim().is_empty();
    let on = !all_blank && lines.split('\n').filter(|line| !skip(line)).all(|line| is_kind(&line_prefix(line), kind)) || all_blank && is_kind(&line_prefix(lines), kind);
    // The number reached at each depth of a numbered list.
    let mut counts: Vec<(usize, usize)> = Vec::new();
    let change = |line: &str| {
        if kind == Block::Quote {
            return match on {
                true => {
                    let prefix = line_prefix(line);
                    let at = prefix.indent.len();
                    let rest = line.get(at + 1..).unwrap_or_default();
                    format!("{}{}", &line[..at], rest.strip_prefix([' ', '\t']).unwrap_or(rest))
                }
                false if line.is_empty() && !all_blank => ">".into(),
                false => format!("> {line}"),
            };
        }
        if skip(line) {
            return line.to_owned();
        }
        let prefix = line_prefix(line);
        let start = prefix.indent.len() + prefix.quote.len();
        let head = &line[..start];
        let body = &line[start + prefix.marker.len()..];
        if on {
            return format!("{head}{body}");
        }
        match kind {
            Block::Bullet => format!("{head}- {body}"),
            Block::Numbered => {
                let depth = prefix.indent.len();
                counts.retain(|(at, _)| *at <= depth);
                if counts.last().is_none_or(|(at, _)| *at < depth) {
                    counts.push((depth, 0));
                }
                let number = counts.last_mut().map_or(1, |(_, count)| {
                    *count += 1;
                    *count
                });
                format!("{head}{number}. {body}")
            }
            _ if !prefix.marker.is_empty() => format!("{head}{}[ ] {body}", prefix.marker),
            _ => format!("{head}- [ ] {body}"),
        }
    };
    lines.split('\n').map(change).collect::<Vec<_>>().join("\n")
}

/// `toggle_block` on every line the selection touches; the selection stays on
/// the same words. Offsets count chars.
pub fn toggle_block_lines(text: &str, start: usize, end: usize, kind: Block) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let from = start.min(end).min(chars.len());
    let mut to = start.max(end).min(chars.len());
    // A selection ending at a line's start does not take that line.
    if to > from && chars[to - 1] == '\n' {
        to -= 1;
    }
    let first = chars[..from].iter().rposition(|c| *c == '\n').map_or(0, |at| at + 1);
    let last = chars[to..].iter().position(|c| *c == '\n').map_or(chars.len(), |at| to + at);
    let old: String = chars[first..last].iter().collect();
    let new = toggle_block(&old, kind);
    let moved = |offset: usize| {
        let (mut before, mut after) = (0, 0);
        for (was, is) in old.split('\n').zip(new.split('\n')) {
            let (length, now) = (was.chars().count(), is.chars().count());
            if offset <= before + length {
                // Only the line's start changed: what follows kept its place.
                let kept = was.chars().rev().zip(is.chars().rev()).take_while(|(a, b)| a == b).count();
                let (old_head, new_head) = (length - kept, now - kept);
                let column = offset - before;
                return after + if column >= old_head { column - old_head + new_head } else { new_head };
            }
            before += length + 1;
            after += now + 1;
        }
        new.chars().count()
    };
    let select = (first + moved(from - first), first + moved(to - first));
    Edit { start: first, end: last, text: new, select }
}

/// A block with lines of its own around its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fence {
    Code,
    Maths,
    Callout,
}

/// The fence holding line number `line`, as its first and last lines.
pub fn enclosing_fence(text: &str, line: usize) -> Option<(Fence, usize, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut at = 0;
    while at < lines.len() && at <= line {
        let trimmed = lines[at].trim_start();
        let tick = ["```", "~~~"].into_iter().find(|tick| trimmed.starts_with(tick));
        let kind = if tick.is_some() { Some(Fence::Code) } else if lines[at].trim() == "$$" { Some(Fence::Maths) } else { None };
        if let Some(kind) = kind {
            let close = tick.unwrap_or("$$");
            let end = (at + 1..lines.len()).find(|i| lines[*i].trim_start().starts_with(close)).unwrap_or(lines.len() - 1);
            if line <= end {
                return Some((kind, at, end));
            }
            at = end + 1;
            continue;
        }
        at += 1;
    }
    let quoted = |i: usize| lines.get(i).is_some_and(|l| l.trim_start().starts_with('>'));
    if !quoted(line) {
        return None;
    }
    let first = (0..=line).rev().take_while(|i| quoted(*i)).last()?;
    let last = (line..lines.len()).take_while(|i| quoted(*i)).last()?;
    lines[first].trim_start().trim_start_matches('>').trim_start().starts_with("[!").then_some((Fence::Callout, first, last))
}

/// Code block, maths block and callout: put the selected lines in one, or
/// take the lines around the caret out of theirs. A blank line gets an
/// empty block with the caret in it.
pub fn toggle_fence(text: &str, start: usize, end: usize, fence: Fence) -> Edit {
    let total = text.chars().count();
    let (start, end) = (start.min(end).min(total), start.max(end).min(total));
    let lines: Vec<&str> = text.split('\n').collect();
    let starts: Vec<usize> = lines.iter().scan(0, |at, line| {
        let start = *at;
        *at += line.chars().count() + 1;
        Some(start)
    }).collect();
    let line_of = |at: usize| starts.partition_point(|start| *start <= at).saturating_sub(1);
    let (first, mut last) = (line_of(start), line_of(end));
    if last > first && end == starts[last] {
        last -= 1;
    }
    let span = |a: usize, b: usize| (starts[a], starts[b] + lines[b].chars().count());
    // A code or maths block inside a quote or callout stays inside it.
    if fence != Fence::Callout && !line_prefix(lines[first]).quote.is_empty() {
        return fence_in_quote(&lines, start, end, fence);
    }
    if let Some((kind, open, close)) = enclosing_fence(text, first) {
        if kind == fence {
            let (from, to) = span(open, close);
            let body: Vec<String> = match kind {
                Fence::Callout => lines[open..=close].iter().enumerate().filter_map(|(i, line)| {
                    let rest = line.trim_start().strip_prefix('>').unwrap_or(line);
                    let rest = rest.strip_prefix(' ').unwrap_or(rest);
                    // The header goes; a title on it stays as a line.
                    if i > 0 { return Some(rest.to_owned()); }
                    let title = rest.split_once(']').map_or("", |(_, title)| title.trim_start_matches(['+', '-']).trim());
                    (!title.is_empty()).then(|| title.to_owned())
                }).collect(),
                _ => {
                    let inner = if close > open && lines[close].trim_start().starts_with(['`', '~', '$']) { close } else { close + 1 };
                    lines[open + 1..inner].iter().map(|line| (*line).to_owned()).collect()
                }
            };
            let text = body.join("\n");
            let caret = from + text.chars().count();
            return Edit { start: from, end: to, text, select: (caret, caret) };
        }
    }
    let (from, to) = span(first, last);
    let body = lines[first..=last].join("\n");
    let blank = body.trim().is_empty();
    let before = if first > 0 && !lines[first - 1].trim().is_empty() { "\n" } else { "" };
    let after = if lines.get(last + 1).is_some_and(|line| !line.trim().is_empty()) { "\n" } else { "" };
    let (open, inner, close) = match fence {
        Fence::Code => ("```\n", body.clone(), "\n```"),
        Fence::Maths => ("$$\n", body.clone(), "\n$$"),
        Fence::Callout => ("> [!note]\n> ", body.split('\n').collect::<Vec<_>>().join("\n> "), ""),
    };
    let inner = if blank { String::new() } else { inner };
    let head = from + before.len() + open.chars().count();
    let tail = head + inner.chars().count();
    let select = if blank || start == end { (tail, tail) } else { (head, tail) };
    Edit { start: from, end: to, text: format!("{before}{open}{inner}{close}{after}"), select }
}

/// `toggle_fence` on the quoted lines around the selection with one level
/// of quoting taken off, then quoted again.
fn fence_in_quote(lines: &[&str], start: usize, end: usize, fence: Fence) -> Edit {
    let quoted = |line: &str| line.trim_start().starts_with('>');
    let mut at = 0;
    let line = lines.iter().position(|line| {
        at += line.chars().count() + 1;
        start < at
    }).unwrap_or(lines.len() - 1);
    let open = (0..=line).rev().take_while(|i| quoted(lines[*i])).last().unwrap_or(line);
    let close = (line..lines.len()).take_while(|i| quoted(lines[*i])).last().unwrap_or(line);
    let base: usize = lines[..open].iter().map(|line| line.chars().count() + 1).sum();
    let bare: Vec<&str> = lines[open..=close].iter().map(|line| {
        let rest = line.trim_start().strip_prefix('>').unwrap_or(line);
        rest.strip_prefix(' ').unwrap_or(rest)
    }).collect();
    let inner = bare.join("\n");
    // Where a place in the note falls among the unquoted lines.
    let unquoted = |place: usize| {
        let (mut old, mut new) = (base, 0);
        for (was, is) in lines[open..=close].iter().zip(&bare) {
            let (was, is) = (was.chars().count(), is.chars().count());
            if place <= old + was {
                return new + place.saturating_sub(old + was - is);
            }
            old += was + 1;
            new += is + 1;
        }
        new.saturating_sub(1)
    };
    let mut edit = toggle_fence(&inner, unquoted(start), unquoted(end), fence);
    // A fence needs no blank line around it inside a quote, and one would
    // stay behind as an empty quoted line when the block is taken off again.
    if let Some(rest) = edit.text.strip_prefix('\n').filter(|rest| rest.starts_with("```") || rest.starts_with("$$")) {
        edit.text = rest.to_owned();
        edit.select = (edit.select.0 - 1, edit.select.1 - 1);
    }
    if let Some(rest) = edit.text.strip_suffix('\n').filter(|rest| rest.ends_with("```") || rest.ends_with("$$")) {
        edit.text = rest.to_owned();
    }
    let chars: Vec<char> = inner.chars().collect();
    let next: String = chars[..edit.start].iter().copied().chain(edit.text.chars()).chain(chars[edit.end..].iter().copied()).collect();
    let requoted = next.split('\n').map(|line| if line.is_empty() { ">".to_owned() } else { format!("> {line}") }).collect::<Vec<_>>().join("\n");
    // Two more characters for the quote on every line up to the place.
    let quoted_at = |place: usize| {
        let mut seen = 0;
        let mut added = 0;
        for line in next.split('\n') {
            added += if line.is_empty() { 1 } else { 2 };
            seen += line.chars().count() + 1;
            if place < seen {
                break;
            }
        }
        base + place + added
    };
    let to = base + lines[open..=close].join("\n").chars().count();
    Edit { start: base, end: to, text: requoted, select: (quoted_at(edit.select.0), quoted_at(edit.select.1)) }
}

/// Table and divider: a block of its own at the caret's line (in place of
/// it when blank), `‸` marking where the caret goes.
pub fn insert_snippet(text: &str, caret: usize, snippet: &str) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let start = chars[..caret].iter().rposition(|c| *c == '\n').map_or(0, |at| at + 1);
    let end = chars[caret..].iter().position(|c| *c == '\n').map_or(chars.len(), |at| caret + at);
    let blank = chars[start..end].iter().all(|c| c.is_whitespace());
    let (from, to) = if blank { (start, end) } else { (end, end) };
    let head: String = chars[..from].iter().collect();
    let tail: String = chars[to..].iter().collect();
    let before = if head.is_empty() || head.ends_with("\n\n") { "" } else if head.ends_with('\n') { "\n" } else { "\n\n" };
    let after = if tail.starts_with("\n\n") || tail.is_empty() || snippet.ends_with("\n‸") { "" } else { "\n" };
    let at = snippet.find('‸').map_or(snippet.chars().count(), |at| snippet[..at].chars().count());
    let body = snippet.replacen('‸', "", 1);
    let select = from + before.len() + at;
    Edit { start: from, end: to, text: format!("{before}{body}{after}"), select: (select, select) }
}

/// What the toolbar lights: the formats around the selection, `context`
/// being its whole lines and `start..end` characters into them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formats {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub highlight: bool,
    pub code: bool,
    pub math: bool,
    pub link: bool,
    pub note: bool,
    pub heading: u8,
    pub bullet: bool,
    pub numbered: bool,
    pub task: bool,
    pub quote: bool,
}

pub fn formats_at(context: &str, start: usize, end: usize) -> Formats {
    let first = context.split('\n').next().unwrap_or_default();
    let prefix = line_prefix(first);
    let chars: Vec<char> = context.chars().collect();
    let (start, end) = (start.min(end).min(chars.len()), start.max(end).min(chars.len()));
    let inside = |marker: &str| unwrap_span(context, start, end, marker).is_some();
    // A pair just put in, the caret between its halves.
    let empty = |marker: &str| {
        let run = |mut chars: Box<dyn Iterator<Item = &char> + '_>| {
            let first = marker.chars().next().unwrap_or(' ');
            let mut count = 0;
            while chars.next() == Some(&first) {
                count += 1;
            }
            count
        };
        let (left, right) = (run(Box::new(chars[..start].iter().rev())), run(Box::new(chars[end..].iter())));
        let n = left.min(right);
        start == end && if marker == "*" { n == 1 || n == 3 } else { n >= marker.len() }
    };
    let holds_one = |ranges: Vec<Range<usize>>| ranges.iter().any(|range| holds(context, range, start, end));
    Formats {
        bold: inside("**") || inside("__") || empty("**"),
        italic: inside("*") || inside("_") || empty("*"),
        strike: inside("~~") || empty("~~"),
        highlight: inside("==") || empty("=="),
        code: inside("`") || empty("`"),
        math: inside("$") || empty("$"),
        link: inside("[]()"),
        note: holds_one(delimited(context, "[[", "]]")),
        heading: HEADING.captures(first).map_or(0, |caps| caps[1].len() as u8),
        bullet: is_kind(&prefix, Block::Bullet),
        numbered: is_kind(&prefix, Block::Numbered),
        task: prefix.task,
        quote: !prefix.quote.is_empty(),
    }
}

/// Bold, italic, code, strike, maths, highlight: wrap the selection (or the
/// word at the caret) in `marker`, or unwrap it when it is already wrapped.
pub fn toggle_inline(text: &str, start: usize, end: usize, marker: &str) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let k = marker.chars().count();
    let first = marker.chars().next().unwrap_or('*');
    let (mut start, mut end) = (start.min(end).min(chars.len()), start.max(end).min(chars.len()));
    // Markdown spans cannot cross list-item boundaries. Apply the toggle
    // inside each selected item, leaving its structural prefix untouched.
    if chars[start..end].contains(&'\n') && text.lines().any(|l| !line_prefix(l).marker.is_empty()) {
        let mut at = 0;
        let mut result = String::new();
        for line in text.split_inclusive('\n') {
            let body = line.trim_end_matches(['\r', '\n']);
            let len = body.chars().count();
            let from = start.saturating_sub(at).max(line_prefix(body).len);
            let to = end.saturating_sub(at).min(len);
            if from < to && !body.trim().is_empty() {
                let edit = toggle_inline(body, from, to, marker);
                result.extend(line.chars().take(edit.start));
                result.push_str(&edit.text);
                result.extend(line.chars().skip(edit.end));
            } else {
                result.push_str(line);
            }
            at += line.chars().count();
        }
        let to = (result.chars().count() + end).saturating_sub(chars.len());
        return Edit { start: 0, end: chars.len(), text: result, select: (start, to) };
    }
    let caret = (start == end).then_some(start);
    let prefix = line_prefix(text);
    if start < end && start < prefix.len && end > prefix.len {
        start = prefix.len;
    }
    if start == end {
        (start, end) = word_at(&chars, start);
    } else {
        // "word " → "**word** ": markers hug the text.
        while start < end && chars[start].is_whitespace() {
            start += 1;
        }
        while end > start && chars[end - 1].is_whitespace() {
            end -= 1;
        }
    }
    let run = |mut at: usize, step: isize| {
        let mut count = 0;
        loop {
            let index = if step < 0 { at.checked_sub(1) } else { Some(at).filter(|i| *i < chars.len()) };
            match index {
                Some(i) if chars[i] == first => {
                    count += 1;
                    at = if step < 0 { i } else { i + 1 };
                }
                _ => return count,
            }
        }
    };
    let single = |n: usize| if k == 1 && "*_".contains(first) { n == 1 || n == 3 } else { n >= k };
    let (left, right) = (run(start, -1), run(end, 1));
    let inner: String = chars[start..end].iter().collect();
    let shift = caret.map(|c| c - start);
    if single(left.min(right)) && left.min(right) >= k {
        let select = shift.map_or((start - k, end - k), |s| (start - k + s, start - k + s));
        return Edit { start: start - k, end: end + k, text: inner, select };
    }
    if let Some(edit) = unwrap_span(text, caret.unwrap_or(start), caret.unwrap_or(end), marker) { return edit; }
    // Bold and italic written with underscores come off too.
    let other = match marker { "**" => Some("__"), "*" => Some("_"), _ => None };
    if let Some(edit) = other.and_then(|other| unwrap_span(text, caret.unwrap_or(start), caret.unwrap_or(end), other)) { return edit; }
    let selected = &chars[start..end];
    if selected.len() >= 2 * k
        && selected[..k].iter().all(|c| *c == first)
        && selected[selected.len() - k..].iter().all(|c| *c == first)
    {
        let stripped: String = selected[k..selected.len() - k].iter().collect();
        let length = stripped.chars().count();
        return Edit { start, end, text: stripped, select: (start, start + length) };
    }
    let length = end - start;
    let text = format!("{marker}{inner}{marker}");
    let select = match shift {
        Some(s) => (start + k + s, start + k + s),
        None => (start + k, start + k + length),
    };
    Edit { start, end, text, select }
}

/// Ctrl+K: `[selection](|)`, or `[|](url)` when the selection is a URL.
pub fn make_link(text: &str, start: usize, end: usize) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = (start.min(end).min(chars.len()), start.max(end).min(chars.len()));
    if let Some(edit) = unwrap_span(text, start, end, "[]()") { return edit; }
    let prefix = line_prefix(text).len;
    let (start, end) = if start == end { word_at(&chars, start) } else { (start.max(prefix.min(end)), end) };
    let inner: String = chars[start..end].iter().collect();
    if is_url(inner.trim()) {
        return Edit { start, end, text: format!("[]({})", inner.trim()), select: (start + 1, start + 1) };
    }
    let at = start + 3 + inner.chars().count();
    let select = if inner.is_empty() { (start + 1, start + 1) } else { (at, at) };
    Edit { start, end, text: format!("[{inner}]()"), select }
}

static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,6})[ \t]+").unwrap());

/// Ctrl+1…6: make the line a heading of `level`, or plain text when it
/// already is one. Returns the new line.
pub fn set_heading(line: &str, level: usize) -> String {
    let (current, body) = match HEADING.captures(line) {
        Some(caps) => (caps[1].len(), &line[caps[0].len()..]),
        None => (0, line),
    };
    if current == level || level == 0 {
        body.into()
    } else {
        format!("{} {body}", "#".repeat(level.min(6)))
    }
}

/// Ctrl+Enter: tick or untick a task; a list item or plain line becomes one.
pub fn toggle_task(line: &str) -> String {
    let prefix = line_prefix(line);
    let start = prefix.indent.len() + prefix.quote.len();
    let rest = &line[start..];
    if prefix.task {
        let marker_end = prefix.marker.find('[').unwrap_or(0);
        let (head, tail) = rest.split_at(marker_end);
        let toggled = if tail.starts_with("[ ]") { tail.replacen("[ ]", "[x]", 1) } else { format!("[ ]{}", &tail[3..]) };
        return format!("{}{}{head}{toggled}", prefix.indent, prefix.quote);
    }
    if !prefix.marker.is_empty() {
        let marker_len = prefix.marker.len();
        return format!("{}{}{}[ ] {}", prefix.indent, prefix.quote, &rest[..marker_len], &rest[marker_len..]);
    }
    format!("{}{}- [ ] {}", prefix.indent, prefix.quote, rest.trim_start())
}

/// The closing partner of an auto-paired character.
pub fn pair(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' => '"',
        '`' => '`',
        '$' => '$',
        '*' => '*',
        '_' => '_',
        '~' => '~',
        '=' => '=',
        '\'' => '\'',
        _ => return None,
    })
}

/// Whether typing `open` between `before` and `after` (no selection)
/// should also insert its partner. Quotes and maths only pair at a word
/// boundary ("don't", "$5"), emphasis only as `**`.
pub fn should_pair(open: char, before: Option<char>, after: Option<char>) -> bool {
    let free_after = after.is_none_or(|c| c.is_whitespace() || ")]}.,;:!?".contains(c));
    let word_before = before.is_some_and(char::is_alphanumeric);
    match open {
        '(' | '[' | '{' => free_after,
        '"' | '`' => free_after && !word_before,
        '$' => free_after && !word_before && before != Some('\\'),
        // The second `*` of `**` (the first stays, so `* ` bullets work).
        '*' => free_after && before == Some('*'),
        _ => false,
    }
}

/// Typing a closer that is already the next character steps over it.
pub fn steps_over(typed: char, after: Option<char>) -> bool {
    after == Some(typed) && ")]}\"`$*'".contains(typed)
}

/// An auto-pair edit around the caret: `delete_before` characters before it
/// and `delete_after` after it become `insert`, with the caret `caret`
/// characters into `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairEdit {
    pub delete_before: usize,
    pub delete_after: usize,
    pub insert: String,
    pub caret: usize,
}

/// Markdown delimiters that pair as runs (`**`, `$$`, ```` ``` ````), with
/// the longest run that still grows as a pair.
fn run_cap(c: char) -> Option<usize> {
    match c {
        '`' | '*' | '_' => Some(3),
        '$' | '~' | '=' => Some(2),
        _ => None,
    }
}

/// Where a delimiter run may open: line start, space or an opening bracket.
fn opens_run(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || "([{<\"'".contains(c))
}

fn free_after(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || ")]}.,;:!?".contains(c))
}

/// Whether the line after `before` is inside a fenced code block (fences on
/// earlier lines only, so the fence being typed does not count).
fn in_fence(before: &str) -> bool {
    let earlier = before.rfind('\n').map_or("", |at| &before[..at]);
    earlier
        .lines()
        .filter(|line| line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~"))
        .count()
        % 2
        == 1
}

/// What typing `typed` (no selection) between `before` and `after` does
/// beyond inserting it, or `None` for a plain insert. Brackets and quotes
/// pair; `**`, `__`, `~~`, `==` and `$$` grow as balanced pairs from inside
/// an empty pair or after the first delimiter; a closer already next to the
/// caret is stepped over; three backticks or tildes alone on a line open a
/// fenced block with its closing fence. Inside a fenced block only brackets
/// and quotes pair.
pub fn type_pair(typed: char, before: &str, after: &str) -> Option<PairEdit> {
    let prev = before.chars().next_back();
    let next = after.chars().next();
    let step = || PairEdit { delete_before: 0, delete_after: 1, insert: typed.to_string(), caret: 1 };
    if prev == Some('\\') {
        return None;
    }
    let fenced = in_fence(before);
    match typed {
        ')' | ']' | '}' => return (next == Some(typed)).then(step),
        '(' | '[' | '{' => {
            let close = pair(typed)?;
            return free_after(next).then(|| PairEdit { delete_before: 0, delete_after: 0, insert: format!("{typed}{close}"), caret: 1 });
        }
        '"' => {
            if next == Some('"') {
                return Some(step());
            }
            let word_before = prev.is_some_and(char::is_alphanumeric);
            return (free_after(next) && !word_before)
                .then(|| PairEdit { delete_before: 0, delete_after: 0, insert: "\"\"".into(), caret: 1 });
        }
        _ => {}
    }
    let cap = run_cap(typed)?;
    let line_before = before.rsplit('\n').next().unwrap_or_default();
    let line_after = after.split('\n').next().unwrap_or_default();
    // Inside inline code only the backtick itself is Markdown.
    let inline_code = line_before.matches('`').count() % 2 == 1;
    if fenced || (inline_code && typed != '`') {
        return None;
    }
    let b = line_before.chars().rev().take_while(|&c| c == typed).count();
    let a = line_after.chars().take_while(|&c| c == typed).count();
    let run_start = line_before.chars().rev().nth(b);
    let after_run = line_after.chars().nth(a);
    let double = |count: usize| PairEdit {
        delete_before: 0,
        delete_after: 0,
        insert: typed.to_string().repeat(1 + count),
        caret: 1,
    };
    if a > 0 {
        let empty = a == b && opens_run(run_start) && run_start != Some('\\');
        if !empty {
            // `**bold|**` or `$x|$`: step over the closer, unless the run
            // after the caret opens something (`$5 and |$x$`).
            return (b > 0 || !opens_run(prev)).then(step);
        }
        let alone = line_before.chars().rev().skip(b).all(|c| c == ' ' || c == '\t')
            && line_after.chars().skip(a).all(char::is_whitespace);
        if b == 2 && alone {
            let indent: String = line_before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            return Some(match typed {
                // ``|`` alone on a line: a fenced block, caret on the info string.
                '`' | '~' => PairEdit {
                    delete_before: 0,
                    delete_after: a,
                    insert: format!("{typed}\n{indent}{}", typed.to_string().repeat(3)),
                    caret: 1,
                },
                // `***`, `___` or `===` alone: a rule or heading underline.
                _ => PairEdit { delete_before: 0, delete_after: a, insert: typed.to_string(), caret: 1 },
            });
        }
        // Growing an empty pair: `$|$` to `$$|$$`, `**|**` to `***|***`.
        return (b < cap).then(|| double(1));
    }
    match b {
        // A lone delimiter: only code and maths pair at once (`*` stays
        // single for bullets and italics, `_` for snake_case).
        0 => {
            let word_before = prev.is_some_and(char::is_alphanumeric);
            (matches!(typed, '`' | '$') && free_after(next) && !word_before).then(|| double(1))
        }
        // The second delimiter of `**`, `__`, `~~`, `==` or `$$`: both closers.
        1 => (opens_run(run_start) && free_after(after_run)).then(|| double(2)),
        _ => None,
    }
}

/// Characters to delete before and after the caret for a Backspace inside
/// an empty auto-paired pair (`(|)`, `"|"`, `$$|$$`, `**|**`), or `None`
/// for an ordinary Backspace. An empty fenced block typed as one goes whole.
pub fn backspace_pair(before: &str, after: &str) -> Option<(usize, usize)> {
    let prev = before.chars().next_back()?;
    let next = after.chars().next()?;
    let line_before = before.rsplit('\n').next().unwrap_or_default();
    if matches!((prev, next), ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"')) {
        let escaped = line_before.chars().rev().nth(1) == Some('\\');
        return (!escaped).then_some((1, 1));
    }
    if prev != next && next == '\n' && (prev == '`' || prev == '~') {
        let indent: String = line_before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let fence = prev.to_string().repeat(3);
        let closing = format!("\n{indent}{fence}");
        let rest = after.strip_prefix(&closing)?;
        return (line_before == format!("{indent}{fence}") && rest.chars().next().is_none_or(|c| c == '\n'))
            .then(|| (3, closing.chars().count()));
    }
    run_cap(prev)?;
    if prev != next || in_fence(before) {
        return None;
    }
    let line_after = after.split('\n').next().unwrap_or_default();
    let b = line_before.chars().rev().take_while(|&c| c == prev).count();
    let a = line_after.chars().take_while(|&c| c == prev).count();
    let run_start = line_before.chars().rev().nth(b);
    (a == b && opens_run(run_start)).then_some((1, 1))
}

pub fn is_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && text.len() > 10
        && text.len() < 4096
        && !text.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
        && text.split("://").nth(1).is_some_and(|rest| rest.split('/').next().is_some_and(|host| host.contains('.')))
}

/// A YouTube video: its id and start time in seconds.
#[derive(Debug, PartialEq, Eq)]
pub struct YouTube {
    pub id: String,
    pub start: Option<u32>,
}

pub fn youtube(url: &str) -> Option<YouTube> {
    if !is_url(url) {
        return None;
    }
    let rest = url.split_once("://")?.1;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.").trim_start_matches("music.");
    let (path, query) = path.split_once('?').map_or((path, ""), |(p, q)| (p, q));
    let path = path.split('#').next().unwrap_or_default();
    let param = |name: &str| {
        query.split(['&', '#']).find_map(|pair| pair.strip_prefix(name).and_then(|v| v.strip_prefix('=')))
    };
    let id = match host {
        "youtu.be" => path.split('/').next(),
        "youtube.com" | "youtube-nocookie.com" => match path.split_once('/') {
            Some(("shorts" | "embed" | "live" | "v", id)) => id.split('/').next(),
            _ if path == "watch" => param("v"),
            _ => None,
        },
        _ => None,
    }?;
    if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return None;
    }
    let start = param("t").or_else(|| param("start")).and_then(seconds);
    Some(YouTube { id: id.into(), start })
}

fn seconds(text: &str) -> Option<u32> {
    if let Ok(plain) = text.trim_end_matches('s').parse() {
        return Some(plain);
    }
    let (mut total, mut number) = (0u32, 0u32);
    for c in text.chars() {
        match c {
            '0'..='9' => number = number.checked_mul(10)?.checked_add(c as u32 - '0' as u32)?,
            'h' => (total, number) = (total + number * 3600, 0),
            'm' => (total, number) = (total + number * 60, 0),
            's' => (total, number) = (total + number, 0),
            _ => return None,
        }
    }
    Some(total + number)
}

/// The thumbnail URL of a YouTube video.
pub fn youtube_thumbnail(id: &str) -> String {
    format!("https://img.youtube.com/vi/{id}/hqdefault.jpg")
}

/// The video id when `target` is a YouTube thumbnail image URL.
pub fn youtube_thumbnail_id(target: &str) -> Option<&str> {
    let rest = target
        .strip_prefix("https://img.youtube.com/vi/")
        .or_else(|| target.strip_prefix("https://i.ytimg.com/vi/"))?;
    let (id, _) = rest.split_once('/')?;
    (id.len() == 11).then_some(id)
}

/// The thumbnails a card tries, best first: 1280×720 (missing for some
/// videos), then 640×480 and 480×360, both 4:3 with the 16:9 picture
/// letterboxed. Notes keep storing [`youtube_thumbnail`]; the apps draw the
/// best of these instead.
pub fn youtube_thumbnail_candidates(id: &str) -> [String; 3] {
    ["maxresdefault", "sddefault", "hqdefault"].map(|size| format!("https://i.ytimg.com/vi/{id}/{size}.jpg"))
}

/// The narrowest thumbnail a card accepts. For a size it does not have,
/// YouTube may answer 200 OK with a 120×90 grey placeholder.
pub const YOUTUBE_THUMBNAIL_MIN_WIDTH: u32 = 320;

/// The cache file of a video's best thumbnail (named apart from the old
/// 480×360 `<id>.jpg`, so those are fetched again at the better size).
pub fn youtube_thumbnail_file(id: &str) -> String {
    format!("{id}.hd.jpg")
}

/// A JPEG's width and height, read from its frame header.
pub fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut at = 2;
    while at + 4 <= bytes.len() {
        if bytes[at] != 0xff {
            return None;
        }
        let marker = bytes[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        // Start of frame (baseline, progressive, ...), not DHT/JPG/DAC.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let frame = bytes.get(at + 4..at + 9)?;
            let height = u32::from(u16::from_be_bytes([frame[1], frame[2]]));
            let width = u32::from(u16::from_be_bytes([frame[3], frame[4]]));
            return (width > 0 && height > 0).then_some((width, height));
        }
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
    None
}

/// Whether downloaded bytes are a real thumbnail: a JPEG at least
/// [`YOUTUBE_THUMBNAIL_MIN_WIDTH`] wide, not YouTube's grey placeholder.
pub fn youtube_thumbnail_usable(bytes: &[u8]) -> bool {
    jpeg_size(bytes).is_some_and(|(width, _)| width >= YOUTUBE_THUMBNAIL_MIN_WIDTH)
}

/// The best thumbnail `fetch` can get: each candidate in turn, the first
/// usable one wins. `fetch` returns a body for a 200 reply.
pub fn youtube_best_thumbnail(id: &str, mut fetch: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    youtube_thumbnail_candidates(id)
        .iter()
        .find_map(|url| fetch(url).filter(|bytes| youtube_thumbnail_usable(bytes)))
}

/// The 16:9 part of a `width`×`height` thumbnail, centred, as (x, y,
/// width, height): the 4:3 sizes lose their letterbox bars, a 16:9 one is
/// kept whole.
pub fn youtube_thumbnail_crop(width: u32, height: u32) -> (u32, u32, u32, u32) {
    let (w, h) = (u64::from(width), u64::from(height));
    if w * 9 >= h * 16 {
        let cropped = ((h * 16 / 9) as u32).clamp(1, width.max(1));
        ((width - cropped) / 2, 0, cropped, height)
    } else {
        let cropped = ((w * 9 / 16) as u32).clamp(1, height.max(1));
        (0, (height - cropped) / 2, width, cropped)
    }
}

/// A YouTube card's widest, in reading pixels at 100% zoom; it grows with
/// the zoom like other pictures and never passes the column.
pub const YOUTUBE_CARD_MAX_WIDTH: f64 = 760.0;

/// A card's size for a reading column `column` wide at `zoom` (1.0 = 100%):
/// 16:9, as wide as the column up to [`YOUTUBE_CARD_MAX_WIDTH`].
pub fn youtube_card_size(column: f64, zoom: f64) -> (f64, f64) {
    let width = column.min(YOUTUBE_CARD_MAX_WIDTH * zoom.max(0.1)).max(1.0);
    (width, width * 9.0 / 16.0)
}

/// Portable Markdown for a YouTube card: a thumbnail image that links to
/// the video, as GitHub and Obsidian render it.
pub fn youtube_markdown(url: &str, title: &str) -> Option<String> {
    let video = youtube(url)?;
    let title = escape_brackets(if title.trim().is_empty() { "YouTube video" } else { title.trim() });
    Some(format!("[![{title}]({})]({url})", youtube_thumbnail(&video.id)))
}

fn escape_brackets(text: &str) -> String {
    text.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]")
}

/// Whether the caret after `before` sits in a code block or inline code,
/// where pasted text stays verbatim.
pub fn in_code(before: &str) -> bool {
    let fences = before.lines().filter(|line| line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~")).count();
    let line = before.rsplit('\n').next().unwrap_or_default();
    fences % 2 == 1 || line.matches('`').count() % 2 == 1
}

/// Text to insert for a plain-text paste, or `None` for a verbatim paste:
/// a URL over a selection becomes `[selection](url)`, a YouTube URL a
/// thumbnail card (when `cards`), a bare URL an autolink.
pub fn paste_text(clip: &str, selection: &str, before: &str, cards: bool) -> Option<String> {
    let url = clip.trim();
    if !is_url(url) || in_code(before) {
        return None;
    }
    let selection = selection.trim();
    if !selection.is_empty() && !selection.contains('\n') && !is_url(selection) {
        return Some(format!("[{}]({url})", escape_brackets(selection)));
    }
    // Inside an existing link destination `](…` or `<…`: verbatim.
    if before.ends_with("](") || before.ends_with('<') {
        return None;
    }
    if cards {
        if let Some(card) = youtube_markdown(url, "") {
            return Some(card);
        }
    }
    Some(format!("<{url}>"))
}

/// Rich clipboard HTML as clean Markdown: headings, emphasis, code, links,
/// images, lists, quotes and paragraphs; scripts, styles and attributes go.
pub fn html_to_markdown(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<!--.*?-->|<(/?)([a-zA-Z][a-zA-Z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>"#).unwrap()
    });
    static ATTR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)\b(href|src|alt)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap());
    let html = html.split_once("<!--StartFragment-->").map_or(html, |(_, rest)| rest);
    let html = html.split_once("<!--EndFragment-->").map_or(html, |(fragment, _)| fragment);
    let mut out = String::new();
    let mut links: Vec<String> = Vec::new();
    let mut lists: Vec<Option<u32>> = Vec::new();
    let (mut quote, mut pre, mut skip) = (0usize, false, 0usize);
    let mut last = 0;
    let newline = |out: &mut String, quote: usize, blank: bool| {
        while out.ends_with([' ', '\t']) {
            out.pop();
        }
        if out.is_empty() {
            return;
        }
        let prefix = "> ".repeat(quote);
        if blank && !out.ends_with("\n\n") && !out.ends_with(&format!("\n{}\n", prefix.trim_end())) {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(prefix.trim_end());
            out.push('\n');
        } else if !out.ends_with('\n') {
            out.push('\n');
        }
    };
    let start_line = |out: &mut String, quote: usize| {
        if out.is_empty() || out.ends_with('\n') {
            out.push_str(&"> ".repeat(quote));
        }
    };
    for caps in TAG.captures_iter(html) {
        let whole = caps.get(0).unwrap();
        if skip == 0 {
            let text = decode_entities(&html[last..whole.start()]);
            if pre {
                out.push_str(&text);
            } else {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let spaced = html[last..whole.start()].starts_with(char::is_whitespace) && !out.ends_with([' ', '\n']) && !out.is_empty();
                if !text.is_empty() {
                    start_line(&mut out, quote);
                    if spaced {
                        out.push(' ');
                    }
                    out.push_str(&escape_inline(&text));
                    if html[..whole.start()].ends_with(char::is_whitespace) {
                        out.push(' ');
                    }
                }
            }
        }
        last = whole.end();
        let Some(name) = caps.get(2) else { continue };
        let name = name.as_str().to_ascii_lowercase();
        let closing = !caps[1].is_empty();
        let attr = |key: &str| {
            ATTR.captures_iter(&caps[3])
                .find(|a| a[1].eq_ignore_ascii_case(key))
                .and_then(|a| a.get(2).or(a.get(3)).or(a.get(4)))
                .map(|m| decode_entities(m.as_str()))
        };
        match (name.as_str(), closing) {
            ("script" | "style" | "head" | "title", false) => skip += 1,
            ("script" | "style" | "head" | "title", true) => skip = skip.saturating_sub(1),
            _ if skip > 0 => {}
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                newline(&mut out, quote, true);
                start_line(&mut out, quote);
                out.push_str(&"#".repeat(usize::from(name.as_bytes()[1] - b'0')));
                out.push(' ');
            }
            ("p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table", _) | ("ul" | "ol", true) if lists.is_empty() || !closing => {
                if name == "ul" || name == "ol" {
                    lists.pop();
                }
                newline(&mut out, quote, name != "div");
            }
            ("ul", false) => {
                newline(&mut out, quote, lists.is_empty());
                lists.push(None);
            }
            ("ol", false) => {
                newline(&mut out, quote, lists.is_empty());
                lists.push(Some(1));
            }
            ("ul" | "ol", true) => {
                lists.pop();
                newline(&mut out, quote, lists.is_empty());
            }
            ("li", false) => {
                newline(&mut out, quote, false);
                start_line(&mut out, quote);
                out.push_str(&"    ".repeat(lists.len().saturating_sub(1)));
                match lists.last_mut() {
                    Some(Some(n)) => {
                        out.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => out.push_str("- "),
                }
            }
            ("tr", true) => newline(&mut out, quote, false),
            ("td" | "th", true) => out.push(' '),
            ("br", _) => {
                out.push('\n');
            }
            ("hr", _) => {
                newline(&mut out, quote, true);
                out.push_str("---\n\n");
            }
            ("blockquote", false) => {
                newline(&mut out, quote, true);
                quote += 1;
            }
            ("blockquote", true) => {
                quote = quote.saturating_sub(1);
                newline(&mut out, quote, true);
            }
            ("strong" | "b", _) => out.push_str("**"),
            ("em" | "i", _) => out.push('*'),
            ("s" | "del" | "strike", _) => out.push_str("~~"),
            ("code", _) if !pre => out.push('`'),
            ("pre", false) => {
                newline(&mut out, quote, true);
                out.push_str("```\n");
                pre = true;
            }
            ("pre", true) => {
                pre = false;
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str("```\n\n");
            }
            ("a", false) => {
                links.push(attr("href").unwrap_or_default());
                out.push('[');
            }
            ("a", true) => {
                let href = links.pop().unwrap_or_default();
                if href.is_empty() || href.starts_with("javascript:") {
                    if let Some(at) = out.rfind('[') {
                        out.remove(at);
                    }
                } else {
                    out.push_str(&format!("]({})", link_destination(&href)));
                }
            }
            ("img", _) => {
                if let Some(src) = attr("src").filter(|src| !src.starts_with("data:") || src.len() < 2_000_000) {
                    start_line(&mut out, quote);
                    out.push_str(&format!("![{}]({})", escape_brackets(&attr("alt").unwrap_or_default()), link_destination(&src)));
                }
            }
            _ => {}
        }
    }
    if skip == 0 {
        let tail = decode_entities(&html[last..]);
        out.push_str(&escape_inline(&tail.split_whitespace().collect::<Vec<_>>().join(" ")));
    }
    // Empty emphasis left by styled spaces.
    let out = out.replace("****", "").replace("** **", " ");
    let mut lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    // A quote's closing paragraph gap leaves a bare `>` before the blank.
    for index in 0..lines.len() {
        if lines[index] == ">" && lines.get(index + 1).is_none_or(|next| next.is_empty()) {
            lines[index] = "";
        }
    }
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_string()
}

fn link_destination(href: &str) -> String {
    if href.contains([' ', '(', ')']) { format!("<{href}>") } else { href.into() }
}

fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "*_`[]<>\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.bytes().take(12).position(|byte| byte == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|n| n.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A note name as links compare it: no folder, no extension, case and
/// runs of spaces, dashes and underscores folded.
pub fn note_key(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = name.to_lowercase();
    let stem = [".md", ".reze", ".smd", ".markdown", ".fmd"]
        .iter()
        .find_map(|suffix| lower.strip_suffix(suffix))
        .unwrap_or(&lower);
    stem.split(|c: char| c.is_whitespace() || c == '_' || c == '-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fuzzy match for `[[` completion and the switcher: every query character
/// in order; contiguous runs, word starts and a prefix score higher.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let query: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if query.is_empty() {
        return Some(0);
    }
    let lower: Vec<char> = candidate.to_lowercase().chars().collect();
    let (mut score, mut at, mut previous) = (0i64, 0usize, None::<usize>);
    for q in &query {
        let found = (at..lower.len()).find(|i| lower[*i] == *q)?;
        score += 10;
        if previous == Some(found.wrapping_sub(1)) {
            score += 15;
        }
        if found == 0 || !lower[found - 1].is_alphanumeric() {
            score += 20;
        }
        score -= (found - at) as i64;
        previous = Some(found);
        at = found + 1;
    }
    Some(score - lower.len() as i64 / 4)
}

/// The character offset of the line carrying block id `^id`.
pub fn block_offset(text: &str, id: &str) -> Option<usize> {
    let id = id.trim_start_matches('^');
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end();
        if let Some(head) = trimmed.strip_suffix(id).and_then(|head| head.strip_suffix('^')) {
            if head.is_empty() || head.ends_with(char::is_whitespace) {
                return Some(offset);
            }
        }
        offset += line.chars().count();
    }
    None
}

/// Map a position through sorted anchor pairs (source → rendered), linear
/// between neighbours; before the first and after the last, offset.
pub fn interpolate(anchors: &[(f64, f64)], x: f64) -> f64 {
    let Some(first) = anchors.first() else { return x };
    let after = anchors.partition_point(|(from, _)| *from <= x);
    if after == 0 {
        return first.1 - (first.0 - x);
    }
    let (a, b) = (anchors[after - 1], anchors.get(after).copied());
    match b {
        Some(b) if b.0 > a.0 => a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0),
        _ => a.1 + (x - a.0),
    }
}

/// A file name for a pasted or dropped image: `stem-YYYYMMDD-HHMMSS.ext`,
/// safe for `.reze` assets (ASCII letters, digits, `-`, `_`, `.`).
pub fn asset_file_name(stem: &str, stamp: &str, extension: &str) -> String {
    let mut clean: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while clean.contains("--") {
        clean = clean.replace("--", "-");
    }
    let clean = clean.trim_matches('-');
    let clean = if clean.is_empty() { "image" } else { &clean[..clean.len().min(60)] };
    format!("{clean}-{stamp}.{}", extension.to_ascii_lowercase())
}

static IMAGE_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"!\[(?:[^\]\\]|\\.)*\]\(\s*(<[^>]*>|[^\s)]+)(?:\s+"[^"]*")?\s*\)"#).expect("image link pattern")
});

/// Each `![…](target)` in `text` (byte ranges), for the image viewer's
/// Replace and Remove: `<target>` and a title still match.
pub fn image_links(text: &str, target: &str) -> Vec<Range<usize>> {
    let wanted = target.trim().trim_start_matches('<').trim_end_matches('>');
    IMAGE_LINK
        .captures_iter(text)
        .filter(|found| found[1].trim_start_matches('<').trim_end_matches('>') == wanted)
        .filter_map(|found| found.get(0).map(|whole| whole.range()))
        .collect()
}

/// What Remove takes out for the image link at `link`: its whole line
/// (newline included) when it stood alone there, else just the link.
pub fn image_removal(text: &str, link: Range<usize>) -> Range<usize> {
    let line_start = text[..link.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[link.end..].find('\n').map_or(text.len(), |at| link.end + at);
    let alone = text[line_start..link.start].trim().is_empty() && text[link.end..line_end].trim().is_empty();
    if alone && line_end < text.len() {
        line_start..line_end + 1
    } else {
        link
    }
}

/// Replace keeps the old picture's alt text on the chosen file's link.
pub fn replaced_image(old: &str, chosen: String) -> String {
    let alt = old.strip_prefix("![").and_then(|rest| rest.split_once("](")).map(|(alt, _)| alt);
    match (alt.filter(|alt| !alt.is_empty()), chosen.strip_prefix("![").and_then(|rest| rest.split_once("]("))) {
        (Some(alt), Some((_, link))) => format!("![{alt}]({link}"),
        _ => chosen,
    }
}

/// Characters of a link preview's excerpt.
const EXCERPT: usize = 420;

/// A link preview's text (GTK's and Windows' hover): readable text of a
/// note, from the linked heading (or `^block` line), or
/// from the top past any front matter, without Markdown syntax.
pub fn link_excerpt(text: &str, heading: &str) -> String {
    // Embedded pictures can be megabytes on one line; cut through, they would
    // read as text.
    let text = &*without_data(text);
    let body = if let Some(id) = heading.strip_prefix('^') {
        let Some(start) = block_offset(text, id) else { return String::new() };
        let start = text.char_indices().nth(start).map_or(text.len(), |(at, _)| at);
        let line = text[start..].lines().next().unwrap_or("");
        return plain(line.trim_end().trim_end_matches(&format!("^{id}")));
    } else if heading.is_empty() {
        strip_front_matter(text)
    } else {
        let slug = |title: &str| note_key(title);
        let blocks = crate::rich_presentation(text);
        let Some(start) = blocks.iter().find_map(|block| {
            let source = block.heading_source?;
            let title: String = block.runs.iter().map(|run| run.text.as_str()).collect();
            (slug(&title) == slug(heading)).then_some(source)
        }) else {
            return String::new();
        };
        let after = text[start..].find('\n').map_or(text.len(), |end| start + end + 1);
        &text[after..]
    };
    plain(&body[..body.len().min(excerpt_floor(body, 4096))])
}

fn excerpt_floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `text` with the payload of every `data:…;base64,` address left out.
fn without_data(text: &str) -> std::borrow::Cow<'_, str> {
    const MARK: &str = ";base64,";
    if !text.contains(MARK) {
        return text.into();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(MARK) {
        let (before, after) = rest.split_at(at + MARK.len());
        out.push_str(before);
        rest = after.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='));
    }
    out.push_str(rest);
    out.into()
}

/// The words of the footnote a `#fn-…` anchor names, with its `[^label]`.
pub fn footnote_excerpt(text: &str, anchor: &str) -> Option<(String, String)> {
    let hex = anchor.strip_prefix("fn-")?;
    let bytes = (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?;
    let label = String::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    let (label, first) = lines.by_ref().find_map(|line| {
        let (found, first) = line.trim_start().strip_prefix("[^")?.split_once("]:")?;
        (found.to_lowercase() == label).then_some((found, first))
    })?;
    let mut body = first.trim().to_owned();
    for line in lines {
        if !(line.starts_with("    ") || line.starts_with('\t')) || body.len() > 4096 {
            break;
        }
        body.push('\n');
        body.push_str(line.trim());
    }
    Some((format!("[^{label}]"), plain(&body)))
}

fn strip_front_matter(text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) {
        if let Some(end) = rest.find("\n---") {
            let after = &rest[end + 4..];
            return after.trim_start_matches('\r').strip_prefix('\n').unwrap_or(after);
        }
    }
    text
}

/// Rendered words of the Markdown, a paragraph per line, cut to `EXCERPT`.
fn plain(markdown: &str) -> String {
    let mut out = String::new();
    for block in crate::rich_presentation(markdown) {
        let line: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        let mut words: Vec<&str> = line.split_whitespace().collect();
        // A trailing `^block-id` is an anchor, not text.
        if words.last().is_some_and(|word| word.len() > 1 && word.starts_with('^')) {
            words.pop();
        }
        let line = words.join(" ");
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
        if out.chars().count() >= EXCERPT {
            break;
        }
    }
    if out.chars().count() > EXCERPT {
        out = out.chars().take(EXCERPT).collect::<String>().trim_end().to_owned() + "…";
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_and_ends_lists_and_quotes() {
        assert_eq!(enter("- item", 6), Enter::Insert("\n- ".into()));
        assert_eq!(enter("  * nested", 10), Enter::Insert("\n  * ".into()));
        assert_eq!(enter("9. nine", 7), Enter::Insert("\n10. ".into()));
        assert_eq!(enter("3) three", 8), Enter::Insert("\n4) ".into()));
        assert_eq!(enter("- [x] done", 10), Enter::Insert("\n- [ ] ".into()));
        assert_eq!(enter("> quoted", 8), Enter::Insert("\n> ".into()));
        assert_eq!(enter("> - in quote", 12), Enter::Insert("\n> - ".into()));
        assert_eq!(enter("- ", 2), Enter::Replace { len: 2, with: String::new() });
        assert_eq!(enter("- [ ] ", 6), Enter::Replace { len: 6, with: String::new() });
        assert_eq!(enter("    - ", 6), Enter::Replace { len: 6, with: "- ".into() });
        assert_eq!(enter("> ", 2), Enter::Replace { len: 2, with: String::new() });
        assert_eq!(enter("> > ", 4), Enter::Replace { len: 4, with: "> ".into() });
        assert_eq!(enter("plain", 5), Enter::Default);
        assert_eq!(enter("-not a list", 11), Enter::Default);
        assert_eq!(enter("- item", 1), Enter::Default);
        assert_eq!(backspace_marker("  - [ ] ", 8), Some(6));
        assert_eq!(backspace_marker("- x", 3), None);
        assert_eq!(shift_indent("- a", false), (0, "    ".into()));
        assert_eq!(shift_indent("> - a", false), (2, ">     ".into()));
        assert_eq!(shift_indent(">     - a", true), (6, "> ".into()));
        assert_eq!(shift_indent("      - a", true), (6, "  ".into()));
    }

    #[test]
    fn tab_respects_markdown_structure() {
        let change = |before: &str, line: &str, after: &str, out| {
            let caret = line.chars().count();
            indent_lines(before, line, after, (caret, caret), out)
        };
        let nested = change("1. A\n", "2. β", "\n3. C\n\nBody", false).unwrap();
        assert_eq!(nested.text, "    1. β\n2. C");
        assert_eq!(nested.end, 9);
        let children = change("1. A\n", "2. B", "\n    - child\n3. C", false).unwrap();
        assert_eq!(children.text, "    1. B\n        - child\n2. C");
        let multiple = indent_lines("1. A\n", "2. B\n3. C", "\n4. D", (0, 9), false).unwrap();
        assert_eq!(multiple.text, "    1. B\n    2. C\n2. D");
        assert_eq!(multiple.select, (0, 17));
        assert_eq!(nested.select, (8, 8));
        let lifted = change("1. A\n", "    1. β", "\n2. C", true).unwrap();
        assert_eq!(lifted.text, "2. β\n3. C");
        assert_eq!(change("> 1. A\n", "> 2. B", "", false).unwrap().text, ">     1. B");
        assert_eq!(change("1) A\n    1) B\n", "2) C", "", false).unwrap().text, "    2) C");
        assert_eq!(change("", "- first", "", false).unwrap().text, "- first");
        assert!(change("~~~~rust\n~~~\n", "- code", "", false).is_none());
        assert!(change("> ```\n", "> 2. code", "", false).is_none());
        assert_eq!(change("```\n    - code\n```\n- a\n", "- b", "", false).unwrap().text, "    - b");
    }

    #[test]
    fn toggles_inline_markers_on_selection_or_word() {
        let e = toggle_inline("say hello now", 6, 6, "**");
        assert_eq!((e.start, e.end, e.text.as_str(), e.select), (4, 9, "**hello**", (8, 8)));
        let e = toggle_inline("say **hello** now", 8, 8, "**");
        assert_eq!((e.start, e.end, e.text.as_str(), e.select), (4, 13, "hello", (6, 6)));
        let e = toggle_inline("a **b** c", 2, 7, "**");
        assert_eq!((e.text.as_str(), e.select), ("b", (2, 3)));
        // Italic inside bold is not "already italic".
        let e = toggle_inline("**bold**", 2, 6, "*");
        assert_eq!(e.text, "*bold*");
        let e = toggle_inline("***both***", 3, 7, "*");
        assert_eq!(e.text, "both");
        let e = toggle_inline("x  ", 2, 2, "`");
        assert_eq!((e.text.as_str(), e.select), ("``", (3, 3)));
        let e = toggle_inline("word ", 0, 5, "~~");
        assert_eq!((e.start, e.end, e.text.as_str()), (0, 4, "~~word~~"));
        let e = make_link("see docs", 4, 8);
        assert_eq!((e.text.as_str(), e.select), ("[docs]()", (11, 11)));
        let e = make_link("https://a.io/x", 0, 14);
        assert_eq!((e.text.as_str(), e.select), ("[](https://a.io/x)", (1, 1)));
        assert_eq!(set_heading("Title", 2), "## Title");
        assert_eq!(set_heading("## Title", 2), "Title");
        assert_eq!(set_heading("### Title", 1), "# Title");
        assert_eq!(toggle_task("- [ ] a"), "- [x] a");
        assert_eq!(toggle_task("  - [x] a"), "  - [ ] a");
        assert_eq!(toggle_task("- a"), "- [ ] a");
        assert_eq!(toggle_task("plain"), "- [ ] plain");
        assert_eq!(toggle_task("> - b"), "> - [ ] b");
    }

    #[test]
    fn toggles_enclosing_span_and_link_without_splitting_words() {
        let bold = toggle_inline("🙂 **one two**!", 9, 9, "**");
        assert_eq!((bold.start, bold.end, bold.text.as_str(), bold.select), (2, 13, "one two", (7, 7)));
        assert_eq!(toggle_inline("$a + b$", 5, 5, "$").text, "a + b");
        assert_eq!(toggle_inline("~~a value~~", 4, 7, "~~").text, "a value");
        assert_eq!(toggle_inline("`one two`", 4, 4, "`").text, "one two");
        let link = make_link("🙂 [one two](a(b)c)", 9, 9);
        assert_eq!((link.start, link.text.as_str(), link.select), (2, "one two", (8, 8)));
        assert_eq!(make_link("[one two](url)", 1, 8).text, "one two");
        assert_eq!(make_link("[a](url)", 0, 8).text, "a");
        assert_eq!(toggle_task("> 2) work"), "> 2) [ ] work");
        assert_eq!(toggle_task("2. [x] done"), "2. [ ] done");
        assert_eq!(toggle_inline("- a\n- b", 0, 7, "**").text, "- **a**\n- **b**");
        assert_eq!(toggle_inline("- **a**\n- **b**", 0, 15, "**").text, "- a\n- b");
        assert_eq!(toggle_inline("- [ ] work", 0, 10, "**").text, "**work**");
    }

    #[test]
    fn pairs_brackets_quotes_and_emphasis_only_where_natural() {
        assert!(should_pair('(', Some(' '), None));
        assert!(!should_pair('(', Some(' '), Some('x')));
        assert!(!should_pair('"', Some('a'), None));
        assert!(should_pair('$', Some(' '), Some(' ')));
        assert!(!should_pair('$', Some('\\'), None));
        assert!(should_pair('*', Some('*'), None));
        assert!(!should_pair('*', Some(' '), None));
        assert!(steps_over(')', Some(')')));
        assert!(!steps_over(')', Some('x')));
    }

    /// Types `keys` into `start` (caret at `|`) as an editor with
    /// auto-pairing does, Backspace as `\u{8}`.
    fn typed(start: &str, keys: &str) -> String {
        let at = start.find('|').unwrap();
        let (mut before, mut after) = (start[..at].to_owned(), start[at + 1..].to_owned());
        for key in keys.chars() {
            if key == '\u{8}' {
                let (back, forward) = backspace_pair(&before, &after).unwrap_or((1, 0));
                for _ in 0..back {
                    before.pop();
                }
                after = after.chars().skip(forward).collect();
                continue;
            }
            match type_pair(key, &before, &after) {
                Some(edit) => {
                    for _ in 0..edit.delete_before {
                        before.pop();
                    }
                    after = after.chars().skip(edit.delete_after).collect();
                    let head: String = edit.insert.chars().take(edit.caret).collect();
                    let tail: String = edit.insert.chars().skip(edit.caret).collect();
                    before.push_str(&head);
                    after = tail + &after;
                }
                None => before.push(key),
            }
        }
        format!("{before}|{after}")
    }

    #[test]
    fn auto_pairs_markdown_runs_as_balanced_pairs() {
        assert_eq!(typed("|", "**"), "**|**");
        assert_eq!(typed("|", "**bold**"), "**bold**|");
        assert_eq!(typed("a |", "*it*"), "a *it*|");
        assert_eq!(typed("|", "* item"), "* item|");
        assert_eq!(typed("|", "$"), "$|$");
        assert_eq!(typed("|", "$$"), "$$|$$");
        assert_eq!(typed("|", "$$x$$"), "$$x$$|");
        assert_eq!(typed("|", "$x$"), "$x$|");
        assert_eq!(typed("costs |", "5$"), "costs 5$|");
        assert_eq!(typed("|", "~~"), "~~|~~");
        assert_eq!(typed("|", "~~gone~~"), "~~gone~~|");
        assert_eq!(typed("|", "==hi=="), "==hi==|");
        assert_eq!(typed("|", "__b__"), "__b__|");
        assert_eq!(typed("|", "snake_case"), "snake_case|");
        assert_eq!(typed("|", "`code`"), "`code`|");
        assert_eq!(typed("|", "``"), "``|``");
        assert_eq!(typed("|", "```"), "```|\n```");
        assert_eq!(typed("  |", "```py"), "  ```py|\n  ```");
        assert_eq!(typed("say |", "```"), "say ```|```");
        assert_eq!(typed("|", "***"), "***|");
        assert_eq!(typed("|", "___"), "___|");
        assert_eq!(typed("|", "~~~"), "~~~|\n~~~");
        assert_eq!(typed("|", "(x)"), "(x)|");
        assert_eq!(typed("|", "[["), "[[|]]");
        assert_eq!(typed("|", "\"q\""), "\"q\"|");
        assert_eq!(typed("don|", "'t"), "don't|");
        assert_eq!(typed("\\|", "*"), "\\*|");
        assert_eq!(typed("\\|", "$"), "\\$|");
        // Inside a fence or inline code, Markdown delimiters stay literal.
        assert_eq!(typed("```\n|", "**$"), "```\n**$|");
        assert_eq!(typed("```\nx\n|", "```"), "```\nx\n```|");
        assert_eq!(typed("`a |", "*"), "`a *|");
        assert_eq!(typed("```\n|", "("), "```\n(|)");
    }

    #[test]
    fn backspace_deletes_empty_pairs_only() {
        assert_eq!(typed("|", "(\u{8}"), "|");
        assert_eq!(typed("|", "**\u{8}"), "*|*");
        assert_eq!(typed("|", "**\u{8}\u{8}"), "|");
        assert_eq!(typed("|", "$$\u{8}\u{8}"), "|");
        assert_eq!(typed("|", "```\u{8}"), "|");
        assert_eq!(typed("|", "~~\u{8}"), "~|~");
        assert_eq!(typed("**b|**", "\u{8}"), "**|**");
        assert_eq!(typed("**b*|*", "\u{8}"), "**b|*");
        assert_eq!(typed("\\(|)", "\u{8}"), "\\|)");
        assert_eq!(backspace_pair("a", "b"), None);
    }

    #[test]
    fn pastes_links_cards_and_verbatim_code() {
        assert_eq!(paste_text("https://example.com/a", "docs", "", true).unwrap(), "[docs](https://example.com/a)");
        assert_eq!(paste_text(" https://example.com ", "", "", true).unwrap(), "<https://example.com>");
        assert_eq!(paste_text("https://example.com", "", "```\n", true), None);
        assert_eq!(paste_text("https://example.com", "", "see `", true), None);
        assert_eq!(paste_text("not a url", "x", "", true), None);
        assert_eq!(paste_text("https://example.com", "", "[a](", true), None);
        let card = paste_text("https://youtu.be/dQw4w9WgXcQ?t=42", "", "", true).unwrap();
        assert_eq!(card, "[![YouTube video](https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg)](https://youtu.be/dQw4w9WgXcQ?t=42)");
        assert_eq!(paste_text("https://youtu.be/dQw4w9WgXcQ", "", "", false).unwrap(), "<https://youtu.be/dQw4w9WgXcQ>");
        for (url, start) in [
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s", Some(90)),
            ("https://m.youtube.com/watch?feature=share&v=dQw4w9WgXcQ", None),
            ("https://youtube.com/shorts/dQw4w9WgXcQ?si=abc", None),
            ("https://www.youtube.com/embed/dQw4w9WgXcQ?start=12", Some(12)),
            ("https://youtu.be/dQw4w9WgXcQ?t=75s", Some(75)),
        ] {
            assert_eq!(youtube(url), Some(YouTube { id: "dQw4w9WgXcQ".into(), start }), "{url}");
        }
        for url in ["https://youtube.com/watch?v=short", "https://example.com/watch?v=dQw4w9WgXcQ", "https://www.youtube.com/@channel"] {
            assert_eq!(youtube(url), None, "{url}");
        }
        assert_eq!(youtube_thumbnail_id("https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg"), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_markdown("https://youtu.be/dQw4w9WgXcQ", "A [live] set").unwrap(), "[![A \\[live\\] set](https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg)](https://youtu.be/dQw4w9WgXcQ)");
    }

    /// A JPEG's start: SOI, an APP0 segment, a DQT stub, then the frame header.
    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x4a, 0x46, 0xff, 0xdb, 0x00, 0x03, 0x00];
        bytes.extend([0xff, 0xc2, 0x00, 0x11, 0x08]);
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend([0x03, 0x01, 0x22, 0x00]);
        bytes
    }

    #[test]
    fn youtube_cards_take_the_best_thumbnail_without_bars() {
        let candidates = youtube_thumbnail_candidates("dQw4w9WgXcQ");
        assert_eq!(candidates[0], "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg");
        assert!(candidates[2].ends_with("/hqdefault.jpg"));
        assert_eq!(jpeg_size(&jpeg(1280, 720)), Some((1280, 720)));
        assert_eq!(jpeg_size(b"<html>"), None);
        assert_eq!(jpeg_size(&[0xff, 0xd8, 0xff, 0xe0]), None);
        // The grey 120×90 "no such size" picture counts as missing.
        assert!(!youtube_thumbnail_usable(&jpeg(120, 90)));
        assert!(youtube_thumbnail_usable(&jpeg(640, 480)));
        // maxres is missing (a 404, or the placeholder): sd wins; hq is never asked.
        let mut asked = Vec::new();
        let best = youtube_best_thumbnail("dQw4w9WgXcQ", |url| {
            asked.push(url.to_owned());
            if url.contains("maxres") { Some(jpeg(120, 90)) } else { Some(jpeg(640, 480)) }
        });
        assert_eq!(best, Some(jpeg(640, 480)));
        assert_eq!(asked.len(), 2);
        assert_eq!(youtube_best_thumbnail("dQw4w9WgXcQ", |_| None), None);
        // 4:3 loses its letterbox bars; 16:9 stays whole; tall keeps the middle.
        assert_eq!(youtube_thumbnail_crop(480, 360), (0, 45, 480, 270));
        assert_eq!(youtube_thumbnail_crop(640, 480), (0, 60, 640, 360));
        assert_eq!(youtube_thumbnail_crop(1280, 720), (0, 0, 1280, 720));
        assert_eq!(youtube_thumbnail_crop(2000, 720), (360, 0, 1280, 720));
        // As wide as the column up to the cap, which grows with the zoom.
        assert_eq!(youtube_card_size(1500.0, 1.0), (760.0, 427.5));
        assert_eq!(youtube_card_size(1500.0, 1.5), (1140.0, 641.25));
        assert_eq!(youtube_card_size(400.0, 1.0), (400.0, 225.0));
        assert_eq!(youtube_thumbnail_file("dQw4w9WgXcQ"), "dQw4w9WgXcQ.hd.jpg");
    }

    #[test]
    fn unicode_entity_window_in_html_paste() {
        let html = "<span>&amp;中文日本語 &amp;🐾🐾🐾</span>";
        assert_eq!(html_to_markdown(html), "&中文日本語 &🐾🐾🐾");
        assert_eq!(decode_entities("&abcdefghijé"), "&abcdefghijé");
    }

    #[test]
    fn converts_rich_html_to_clean_markdown() {
        let html = r#"<html><head><style>p{}</style></head><body><!--StartFragment--><h2>Title &amp; more</h2><p>Some <b>bold</b>, <em>italic</em> and <a href="https://x.io/a b">a link</a>.</p><ul><li>one</li><li>two<ol><li>sub</li></ol></li></ul><blockquote><p>quoted</p></blockquote><pre><code>let x = 1 &lt; 2;</code></pre><img src="https://x.io/p.png" alt="pic"><script>alert(1)</script><!--EndFragment--></body></html>"#;
        let md = html_to_markdown(html);
        assert_eq!(
            md,
            "## Title & more\n\nSome **bold**, *italic* and [a link](<https://x.io/a b>).\n\n- one\n- two\n    1. sub\n\n> quoted\n\n```\nlet x = 1 < 2;\n```\n\n![pic](https://x.io/p.png)"
        );
        assert_eq!(html_to_markdown("<meta charset='utf-8'><span>a_b</span>"), "a\\_b");
    }

    #[test]
    fn matches_note_names_blocks_and_maps_scroll() {
        assert_eq!(note_key("Course/Linear_Algebra  Notes.smd"), "linear algebra notes");
        assert_eq!(note_key("linear-algebra notes"), "linear algebra notes");
        let near = fuzzy_score("lin alg", "Linear Algebra").unwrap();
        let far = fuzzy_score("lin alg", "Calling all lines again").unwrap_or(i64::MIN);
        assert!(near > far);
        assert_eq!(fuzzy_score("xyz", "Linear"), None);
        let text = "# A\npara ^intro\nnot^x\n- item ^li-2\n";
        assert_eq!(block_offset(text, "^intro"), Some(4));
        assert_eq!(block_offset(text, "x"), None);
        assert_eq!(block_offset(text, "li-2"), Some(22));
        let anchors = [(0.0, 0.0), (100.0, 300.0), (200.0, 350.0)];
        assert_eq!(interpolate(&anchors, 50.0), 150.0);
        assert_eq!(interpolate(&anchors, 150.0), 325.0);
        assert_eq!(interpolate(&anchors, 250.0), 400.0);
        assert_eq!(interpolate(&[], 7.0), 7.0);
        assert_eq!(asset_file_name("My Photo (1)", "20261204-101500", "PNG"), "my-photo-1-20261204-101500.png");
        assert_eq!(asset_file_name("", "1", "gif"), "image-1.gif");
    }

    #[test]
    fn image_links_find_remove_and_keep_alt() {
        let text = "Intro\n![A cat](pics/cat.png)\n\nSee ![x](<pics/cat.png> \"t\") and ![dog](dog.png)\n";
        let links = image_links(text, "pics/cat.png");
        assert_eq!(links.len(), 2);
        assert_eq!(&text[links[0].clone()], "![A cat](pics/cat.png)");
        let alone = image_removal(text, links[0].clone());
        assert_eq!(&text[alone], "![A cat](pics/cat.png)\n");
        let inline = image_removal(text, links[1].clone());
        assert_eq!(&text[inline], "![x](<pics/cat.png> \"t\")");
        assert_eq!(replaced_image("![A cat](pics/cat.png)", "![new](new.png)".into()), "![A cat](new.png)");
        assert_eq!(replaced_image("![](a.png)", "![new](new.png)".into()), "![new](new.png)");
        assert_eq!(replaced_image("![A](a.png)", "[file.pdf](file.pdf)".into()), "[file.pdf](file.pdf)");
    }

    #[test]
    fn link_excerpts_follow_the_heading_or_block_and_skip_syntax() {
        let note = "---\ntags: [a]\n---\n# Title\n\nFirst **bold** line.\n\n## Part two\n\nSecond part. ^key\n";
        assert_eq!(link_excerpt(note, ""), "Title\nFirst bold line.\nPart two\nSecond part.");
        assert_eq!(link_excerpt(note, "part two"), "Second part.");
        assert_eq!(link_excerpt(note, "^key"), "Second part.");
        assert_eq!(link_excerpt(note, "Nowhere"), "");
        let long = format!("{}\n", "word ".repeat(200));
        assert!(link_excerpt(&long, "").ends_with('…'));
        assert_eq!(link_excerpt("---\r\ntags: [a]\r\n---\r\nBody.\r\n", ""), "Body.");
        let picture = format!("![Cat](data:image/png;base64,{})\n\nAfter it.\n", "QUJD".repeat(300_000));
        assert_eq!(link_excerpt(&picture, ""), "Cat\nAfter it.");
    }

    #[test]
    fn footnote_excerpts_are_the_definition() {
        let note = "Text[^Note 1].\n\n[^Note 1]: The **small** print,\n    continued.\n\nMore.\n";
        let anchor = "fn-6e6f74652031";
        assert_eq!(footnote_excerpt(note, anchor), Some(("[^Note 1]".into(), "The small print, continued.".into())));
        assert_eq!(footnote_excerpt(note, "fn-7a"), None);
        assert_eq!(footnote_excerpt(note, "intro"), None);
    }

    fn apply(text: &str, edit: &Edit) -> String {
        let chars: Vec<char> = text.chars().collect();
        format!("{}{}{}", chars[..edit.start].iter().collect::<String>(), edit.text, chars[edit.end..].iter().collect::<String>())
    }

    #[test]
    fn highlights_and_note_links_toggle_from_anywhere_inside() {
        assert_eq!(apply("a ==two words== b", &toggle_inline("a ==two words== b", 6, 6, "==")), "a two words b");
        assert_eq!(apply("a word b", &toggle_inline("a word b", 3, 3, "==")), "a ==word== b");
        assert_eq!(apply("a __b__ c", &toggle_inline("a __b__ c", 4, 4, "**")), "a b c");
        assert_eq!(apply("see Plans now", &toggle_wikilink("see Plans now", 6, 6)), "see [[Plans]] now");
        assert_eq!(apply("see [[Plans|the plan]].", &toggle_wikilink("see [[Plans|the plan]].", 8, 8)), "see the plan.");
        assert_eq!(toggle_wikilink("", 0, 0).select, (2, 2));
    }

    #[test]
    fn lists_tasks_and_quotes_go_on_and_off() {
        for (kind, on) in [(Block::Bullet, "- a\n\n- b"), (Block::Numbered, "1. a\n\n2. b"), (Block::Task, "- [ ] a\n\n- [ ] b"), (Block::Quote, "> a\n>\n> b")] {
            assert_eq!(toggle_block("a\n\nb", kind), on);
            assert_eq!(toggle_block(on, kind), "a\n\nb");
        }
        assert_eq!(toggle_block("- a\n  - b", Block::Numbered), "1. a\n  1. b");
        assert_eq!(toggle_block("1. a", Block::Task), "1. [ ] a");
        assert_eq!(toggle_block("- [x] a", Block::Bullet), "- a");
        assert_eq!(toggle_block("", Block::Bullet), "- ");
        assert_eq!(toggle_block("", Block::Quote), "> ");
        assert_eq!(toggle_block("> ", Block::Quote), "");
    }

    #[test]
    fn fenced_blocks_wrap_and_unwrap() {
        for (fence, on) in [(Fence::Code, "```\nx\n```"), (Fence::Maths, "$$\nx\n$$"), (Fence::Callout, "> [!note]\n> x")] {
            let edit = toggle_fence("x", 0, 0, fence);
            assert_eq!(apply("x", &edit), on);
            let back = toggle_fence(on, edit.select.0, edit.select.0, fence);
            assert_eq!(apply(on, &back), "x");
        }
        assert_eq!(apply("a\n\nb", &toggle_fence("a\n\nb", 2, 2, Fence::Code)), "a\n\n```\n\n```\n\nb");
    }

    #[test]
    fn fences_stay_inside_a_callout() {
        let text = "> [!note]\n> x";
        let on = toggle_fence(text, 12, 12, Fence::Code);
        let wrapped = apply(text, &on);
        assert_eq!(wrapped, "> [!note]\n> ```\n> x\n> ```");
        let off = toggle_fence(&wrapped, on.select.0, on.select.0, Fence::Code);
        assert_eq!(apply(&wrapped, &off), "> [!note]\n> x");
    }

    #[test]
    fn snippets_stand_on_their_own() {
        assert_eq!(apply("text", &insert_snippet("text", 2, "---\n‸")), "text\n\n---\n");
        assert_eq!(apply("a\n\nb", &insert_snippet("a\n\nb", 2, "| ‸ |")), "a\n\n|  |\n\nb");
    }

    #[test]
    fn the_formats_around_the_caret() {
        let at = |text: &str, caret: usize| formats_at(text, caret, caret);
        assert!(at("a **bold** b", 6).bold && !at("a **bold** b", 6).italic && !at("a **bold** b", 11).bold);
        assert!(at("==x y==", 4).highlight && at("[[Note]]", 4).note && at("[a](b)", 1).link);
        assert!(at("****", 2).bold && !at("****", 2).italic);
        let line = at("> - [ ] a", 9);
        assert!(line.quote && line.task && !line.bullet);
        assert_eq!(at("## Title", 4).heading, 2);
    }
}
