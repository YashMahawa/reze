use smd_document::editing::{self, Edit, Enter};
use std::path::{Path, PathBuf};

/// RichEdit text is read back with LF line endings.
pub fn differs_from_saved(text: &str, saved: &str) -> bool {
    if saved.contains('\r') {
        text != saved.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text != saved
    }
}

pub fn paste_plain(text: String, before: &str, autofix: bool) -> String {
    if autofix {
        smd_document::repair::repair_pasted(&text, before)
    } else {
        text
    }
}

/// RichEdit replaces the selection in one undoable operation. Count only
/// newlines outside that selection and keep a single final newline at EOF.
pub fn block_edit(text: &str, start: usize, end: usize, markdown: &str) -> Edit {
    let before = text
        .chars()
        .take(start)
        .skip(start.saturating_sub(2))
        .collect::<String>();
    let after = text.chars().skip(end).take(2).collect::<String>();
    let mut replacement = String::new();
    if !before.is_empty() && !before.ends_with("\n\n") {
        replacement.push_str(if before.ends_with('\n') { "\n" } else { "\n\n" });
    }
    replacement.push_str(markdown);
    if !after.starts_with("\n\n") {
        replacement.push_str(if after.is_empty() || after.starts_with('\n') {
            "\n"
        } else {
            "\n\n"
        });
    }
    let caret = start + replacement.chars().count();
    Edit {
        start,
        end,
        text: replacement,
        select: (caret, caret),
    }
}

// Canonical note paths on Windows use a verbatim prefix, Explorer drops usually don't.
pub fn ordinary_path(path: &Path) -> PathBuf {
    let value = path.to_string_lossy();
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    PathBuf::from(value.strip_prefix(r"\\?\").unwrap_or(&value))
}

/// None means the image needs to be stored as an asset first.
/// The Markdown table around character `at`: its consecutive `|` lines,
/// when they include a delimiter row (`|---|`), for "Copy as Markdown".
pub fn table_at(text: &str, at: usize) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut seen = 0;
    let line = lines.iter().position(|line| {
        seen += line.chars().count() + 1;
        at < seen
    })?;
    let row = |line: &str| line.trim_start().starts_with('|');
    if !row(lines[line]) {
        return None;
    }
    let first = (0..=line).rev().take_while(|&index| row(lines[index])).last()?;
    let last = (line..lines.len()).take_while(|&index| row(lines[index])).last()?;
    let table = &lines[first..=last];
    let delimiter = |line: &&str| {
        let cells = line.trim().trim_matches('|');
        cells.contains('-') && cells.chars().all(|ch| matches!(ch, '|' | '-' | ':' | ' ' | '\t'))
    };
    table.iter().any(delimiter).then(|| table.join("\n"))
}

/// `text` for a URL's query, every byte outside the unreserved set escaped.
pub fn query_escape(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            b' ' => "+".to_owned(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub fn file_link(path: &Path, folder: Option<&Path>, markdown_note: bool) -> Option<String> {
    let path = ordinary_path(path);
    let folder = folder.map(ordinary_path);
    let relative = folder.as_ref().and_then(|dir| path.strip_prefix(dir).ok());
    let image = smd_portable::asset_mime(&path.to_string_lossy()).is_some();
    if image && (!markdown_note || relative.is_none()) {
        return None;
    }
    let target = relative
        .unwrap_or(&path)
        .to_string_lossy()
        .replace('\\', "/");
    let target = if target.contains([' ', '(', ')', '<', '>']) {
        format!("<{target}>")
    } else {
        target
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let prefix = if image { "!" } else { "" };
    Some(format!("{prefix}[{name}]({target})"))
}

pub fn utf16_to_char(text: &str, offset: usize) -> usize {
    let mut units = 0;
    let mut chars = 0;
    for ch in text.chars() {
        units += ch.len_utf16();
        if units > offset {
            break;
        }
        chars += 1;
    }
    chars
}

pub fn char_to_utf16(text: &str, offset: usize) -> usize {
    text.chars().take(offset).map(char::len_utf16).sum()
}

/// The word (letters, marks and inner apostrophes) holding character
/// `at`, or ending at it, with its character range.
pub fn word_at(text: &str, at: usize) -> Option<(String, std::ops::Range<usize>)> {
    let chars: Vec<char> = text.chars().collect();
    let letter = |c: char| c.is_alphabetic() || unicode_mark(c);
    let inside = |index: usize| {
        chars.get(index).is_some_and(|&c| {
            letter(c) || (matches!(c, '\'' | '’') && index > 0 && chars.get(index - 1).is_some_and(|&c| letter(c))
                && chars.get(index + 1).is_some_and(|&c| letter(c)))
        })
    };
    let at = if inside(at) { at } else { at.checked_sub(1).filter(|&at| inside(at))? };
    let mut start = at;
    while start > 0 && inside(start - 1) {
        start -= 1;
    }
    let mut end = at + 1;
    while inside(end) {
        end += 1;
    }
    (end - start > 1).then(|| (chars[start..end].iter().collect(), start..end))
}

fn unicode_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x0900..=0x097F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF)
}

pub const SLASH: &[(&str, &str)] = &[
    ("Heading 1", "# ‸"),
    ("Heading 2", "## ‸"),
    ("Heading 3", "### ‸"),
    ("Bulleted list", "- ‸"),
    ("Numbered list", "1. ‸"),
    ("Task", "- [ ] ‸"),
    ("Quote", "> ‸"),
    ("Callout", "> [!note] ‸\n> "),
    ("Code block", "```\n‸\n```"),
    ("Maths block", "$$\n‸\n$$"),
    ("Table", "| Column | Column |\n| --- | --- |\n| ‸ | |"),
    ("Divider", "---\n‸"),
    ("Link to note", "[[‸]]"),
];

/// Replaces `/` and the `query_len` characters typed after it with `template`.
pub fn slash_query_edit(start: usize, query_len: usize, template: &str) -> Edit {
    let (head, tail) = template.split_once('‸').expect("slash template caret");
    let caret = start + head.chars().count();
    Edit {
        start,
        end: start + 1 + query_len,
        text: format!("{head}{tail}"),
        select: (caret, caret),
    }
}

/// The `/` menu's entries for what was typed after the slash, best first:
/// GTK's fuzzy ranking over each entry's English and translated name.
pub fn slash_matches(query: &str) -> Vec<usize> {
    let query = query.trim();
    if query.is_empty() {
        return (0..SLASH.len()).collect();
    }
    let mut rows: Vec<_> = SLASH.iter().enumerate().filter_map(|(index, (label, _))| {
        let english = editing::fuzzy_score(query, label);
        let local = editing::fuzzy_score(query, &crate::i18n::tr(label));
        Some((std::cmp::Reverse(english.max(local)?), index))
    }).collect();
    rows.sort_unstable();
    rows.into_iter().map(|(_, index)| index).collect()
}

/// Whether text typed after `/` can still be a command name.
pub fn slash_query_ok(query: &str) -> bool {
    query.chars().count() <= 24 && !query.contains(['/', '\r', '\n', '\t']) && !query.starts_with(' ')
}

pub fn note_edit(text: &str, start: usize, name: &str) -> Edit {
    let closes = text
        .chars()
        .skip(start)
        .take(2)
        .take_while(|&c| c == ']')
        .count();
    let caret = start + name.chars().count() + 2;
    Edit {
        start,
        end: start,
        text: format!("{name}{}", &"]]"[closes..]),
        select: (caret, caret),
    }
}

pub fn pair_edit(text: &str, start: usize, end: usize, typed: char) -> Option<Edit> {
    if start == end {
        let (before, after) = split_line_context(text, start);
        let change = editing::type_pair(typed, &before, &after)?;
        let from = start - change.delete_before;
        let caret = from + change.caret;
        return Some(Edit {
            start: from,
            end: start + change.delete_after,
            text: change.insert,
            select: (caret, caret),
        });
    }
    let close = editing::pair(typed)?;
    let inner: String = text.chars().skip(start).take(end - start).collect();
    Some(Edit {
        start,
        end,
        text: format!("{typed}{inner}{close}"),
        select: (start + 1, end + 1),
    })
}

/// The text before `caret` and up to the end of the line after the caret's,
/// as the shared auto-pairing reads them.
fn split_line_context(text: &str, caret: usize) -> (String, String) {
    let before: String = text.chars().take(caret).collect();
    let mut newlines = 0;
    let after: String = text
        .chars()
        .skip(caret)
        .take_while(|ch| {
            if *ch == '\n' {
                newlines += 1;
            }
            newlines < 2
        })
        .collect();
    (before, after)
}

/// Split at whole-line boundaries while keeping editor offsets in characters.
fn line_span(text: &str, from: usize, to: usize) -> (&str, &str, &str, usize) {
    let byte = |at| text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let first = text[..byte(from)].rfind('\n').map_or(0, |i| i + 1);
    let last = byte(to);
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);
    (
        &text[..first],
        &text[first..end],
        &text[end..],
        text[..first].chars().count(),
    )
}

fn offset_edit(mut edit: Edit, base: usize) -> Edit {
    edit.start += base;
    edit.end += base;
    edit.select.0 += base;
    edit.select.1 += base;
    edit
}

pub fn per_line(text: &str, from: usize, to: usize, change: impl Fn(&str) -> String) -> Edit {
    let (_, lines, _, base) = line_span(text, from, to);
    let replacement = lines.split('\n').map(change).collect::<Vec<_>>().join("\n");
    let len = replacement.chars().count();
    let old = lines.chars().count();
    let caret = base + (to - base + len).saturating_sub(old);
    Edit {
        start: base,
        end: base + old,
        text: replacement,
        select: if from == to {
            (caret, caret)
        } else {
            (base, base + len)
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifiers {
    Plain,
    Shift,
    Ctrl,
    CtrlShift,
    Alt,
    Other,
}

impl Modifiers {
    pub fn classify(ctrl: bool, shift: bool, alt: bool, win: bool) -> Self {
        match (ctrl, shift, alt, win) {
            (false, false, false, false) => Self::Plain,
            (false, true, false, false) => Self::Shift,
            (true, false, false, false) => Self::Ctrl,
            (true, true, false, false) => Self::CtrlShift,
            (false, false, true, false) => Self::Alt,
            _ => Self::Other, // Includes AltGr (Ctrl+Alt).
        }
    }
}

pub enum Format {
    Inline(&'static str),
    Link,
    Heading(usize),
}

pub fn format_key(key: usize, shift: bool) -> Option<Format> {
    Some(match (key, shift) {
        (66, false) => Format::Inline("**"),
        (73, false) => Format::Inline("*"),
        (69, false) => Format::Inline("`"),
        (75, false) => Format::Link,
        (88, true) => Format::Inline("~~"),
        (77, true) => Format::Inline("$"),
        (49..=54, false) => Format::Heading(key - 48),
        _ => return None,
    })
}

impl Format {
    pub fn edit(self, text: &str, from: usize, to: usize) -> Edit {
        if let Self::Heading(level) = self {
            return per_line(text, from, to, |line| editing::set_heading(line, level));
        }
        let (_, lines, _, base) = line_span(text, from, to);
        let edit = if let Self::Inline(marker) = self {
            editing::toggle_inline(lines, from - base, to - base, marker)
        } else {
            editing::make_link(lines, from - base, to - base)
        };
        offset_edit(edit, base)
    }
}

pub fn indent_edit(text: &str, from: usize, to: usize, out: bool) -> Option<Edit> {
    // A selection ending at column zero excludes the next line.
    let last = if from < to && text.chars().nth(to - 1) == Some('\n') {
        to - 1
    } else {
        to
    };
    let (before, lines, after, base) = line_span(text, from, last);
    let change = editing::indent_lines(before, lines, after, (from - base, last - base), out)?;
    Some(offset_edit(change, base))
}

pub fn backspace_edit(text: &str, start: usize, end: usize, pairing: bool) -> Option<Edit> {
    if start != end || start == 0 {
        return None;
    }
    let (_, line, _, base) = line_span(text, start, end);
    let caret = start - base;
    let marker = editing::backspace_marker(line, caret).or_else(|| {
        let prefix = editing::line_prefix(line);
        if caret == prefix.len
            && prefix.marker.is_empty()
            && line.trim_end().ends_with('>')
            && line.chars().skip(caret).all(char::is_whitespace)
        {
            return prefix.quote.rfind('>').map(|i| prefix.quote.len() - i);
        }
        None
    });
    let (back, forward) = if let Some(count) = marker {
        (count, 0)
    } else if pairing {
        let (before, after) = split_line_context(text, start);
        editing::backspace_pair(&before, &after)?
    } else {
        return None;
    };
    Some(Edit {
        start: start - back,
        end: start + forward,
        text: String::new(),
        select: (start - back, start - back),
    })
}

pub fn enter_edit(text: &str, start: usize, end: usize, shift: bool) -> Option<Edit> {
    if shift {
        return Some(Edit {
            start,
            end,
            text: "\n".into(),
            select: (start + 1, start + 1),
        });
    }
    if start != end {
        return None;
    }
    let prefix: String = text.chars().take(start).collect();
    let suffix = text.chars().skip(start).take_while(|ch| *ch != '\n');
    let line_prefix = prefix.rsplit('\n').next().unwrap_or("");
    let caret_in_line = line_prefix.chars().count();
    let mut line = line_prefix.to_owned();
    line.extend(suffix);
    let (start, end, text) = match editing::enter(&line, caret_in_line) {
        Enter::Default => return None,
        Enter::Insert(prefix) => (start, end, prefix),
        Enter::Replace { len, with } => {
            let line_start = start - caret_in_line;
            (line_start, line_start + len, with)
        }
    };
    let caret = start + text.chars().count();
    Some(Edit {
        start,
        end,
        text,
        select: (caret, caret),
    })
}

pub struct WikiLink<'a> {
    pub target: &'a str,
    pub suffix: &'a str,
    pub range: std::ops::Range<usize>,
    pub closed: bool,
}

pub fn wiki_at(text: &str, caret: usize) -> Option<WikiLink<'_>> {
    let byte = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(offset, _)| offset);
    let prefix = &text[..byte];
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let open = line_start + text[line_start..byte].rfind("[[")?;
    if open > 0 && text.as_bytes()[open - 1] == b'\\' || editing::in_code(&text[..open]) {
        return None;
    }
    let tail = text[open + 2..].split('\n').next()?;
    let closing = tail.find("]]");
    let content = closing.map_or(&text[open + 2..byte], |close| &tail[..close]);
    if content.contains(['[', ']']) || byte > open + 2 + content.len() {
        return None;
    }
    let target = content.split(['#', '|']).next()?;
    let start = text[..open + 2].chars().count();
    Some(WikiLink {
        target,
        suffix: &content[target.len()..],
        range: start..start + target.chars().count(),
        closed: closing.is_some(),
    })
}

impl WikiLink<'_> {
    pub fn fragment(&self) -> Option<&str> {
        let heading = self.suffix.strip_prefix('#')?.split('|').next()?.trim();
        (!heading.is_empty()).then_some(heading)
    }

    pub fn query(&self, caret: usize) -> Option<String> {
        let prefix: String = self.target.chars().chain(self.suffix.chars())
            .take(caret.checked_sub(self.range.start)?).collect();
        (!prefix.contains('|')).then_some(prefix)
    }

    pub fn complete(&self, text: &str, choice: &str) -> Edit {
        let suffix = if choice.contains('#') {
            self.suffix.find('|').map_or("", |i| &self.suffix[i..])
        } else {
            self.suffix
        };
        let end = self.range.end + self.suffix.chars().count();
        let mut edit = note_edit(text, end, &format!("{choice}{suffix}"));
        edit.start = self.range.start;
        let caret = edit.select.0 - (end - edit.start);
        edit.select = (caret, caret);
        edit
    }
}

pub fn wiki_index(notes: &[(String, PathBuf)], target: &str) -> Option<usize> {
    let key = editing::note_key(target);
    notes.iter().position(|(name, _)| name.eq_ignore_ascii_case(target)).or_else(|| {
        if target.contains('/') { return None; }
        notes.iter().position(|(name, _)| editing::note_key(name) == key)
    })
}

pub fn wiki_names(notes: &[(String, PathBuf)], own: Option<&Path>) -> Vec<String> {
    let mut counts = std::collections::HashMap::new();
    for (name, _) in notes {
        *counts.entry(editing::note_key(name)).or_insert(0usize) += 1;
    }
    notes.iter().filter(|(_, path)| Some(path.as_path()) != own).map(|(name, _)| {
        if counts[&editing::note_key(name)] > 1 {
            name.clone()
        } else {
            name.rsplit('/').next().unwrap_or(name).to_owned()
        }
    }).collect()
}

pub fn wiki_matches(query: &str, names: &[String]) -> Vec<String> {
    let mut rows: Vec<_> = names.iter().filter_map(|name| {
        Some((std::cmp::Reverse(editing::fuzzy_score(query, name)?), name.len(), name))
    }).collect();
    rows.sort_unstable();
    rows.into_iter().take(40).map(|(_, _, name)| name.clone()).collect()
}

pub fn valid_note_title(title: &str) -> bool {
    if title.is_empty()
        || title.chars().count() > 140
        || title.ends_with(['.', ' '])
        || title
            .chars()
            .any(|ch| ch.is_control() || "<>:\"/\\|?*[]#".contains(ch))
    {
        return false;
    }
    let stem = title
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.chars().count() == 1 && "0123456789¹²³".contains(rest))
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_word_under_the_pointer() {
        let text = "Ths isn't rihgt.";
        assert_eq!(super::word_at(text, 1), Some(("Ths".into(), 0..3)));
        assert_eq!(super::word_at(text, 3), Some(("Ths".into(), 0..3)));
        assert_eq!(super::word_at(text, 6), Some(("isn't".into(), 4..9)));
        assert_eq!(super::word_at(text, 15), Some(("rihgt".into(), 10..15)));
        assert_eq!(super::word_at("a  b", 2), None);
    }

    use super::*;

    #[test]
    fn plain_paste_respects_latex_preference_and_context() {
        let raw = r"\\(x_1\\)";
        assert_eq!(paste_plain(raw.into(), "Value ", true), "$x_1$");
        assert_eq!(paste_plain(raw.into(), "Value ", false), raw);
        assert_eq!(paste_plain(raw.into(), "Value $a + ", true), raw);
    }

    #[test]
    fn undo_to_saved_text_ignores_only_line_endings() {
        assert!(!differs_from_saved("a\nb\n", "a\r\nb\r"));
        assert!(!differs_from_saved("", ""));
        assert!(differs_from_saved("a\nb", "a\r\nb\r\n"));
        assert!(differs_from_saved(" ", ""));
    }

    #[test]
    fn slash_query_filters_and_replaces_what_was_typed() {
        let first = slash_matches("cod")[0];
        assert_eq!(SLASH[first].0, "Code block");
        assert_eq!(SLASH[slash_matches("h2")[0]].0, "Heading 2");
        assert_eq!(slash_matches("").len(), SLASH.len());
        assert!(slash_matches("zzzq").is_empty());
        let edit = slash_query_edit(4, 3, "> ‸");
        assert_eq!((edit.start, edit.end, edit.text.as_str(), edit.select), (4, 8, "> ", (6, 6)));
        assert!(slash_query_ok("table") && !slash_query_ok("a/b") && !slash_query_ok(" x"));
    }

    #[test]
    fn slash_replaces_one_character_and_selects_the_marker() {
        assert_eq!(SLASH.len(), 13);
        for &(_, template) in SLASH {
            let edit = slash_query_edit(2, 0, template);
            assert_eq!((edit.start, edit.end), (2, 3));
            assert_eq!(edit.select.0, edit.select.1);
            let mut marked: Vec<_> = edit.text.chars().collect();
            marked.insert(edit.select.0 - 2, '‸');
            assert_eq!(marked.into_iter().collect::<String>(), template);
        }
    }

    #[test]
    fn note_choice_steps_past_existing_closers_and_adds_missing_ones() {
        for suffix in ["", "]", "]]"] {
            let edit = note_edit(&format!("🧪 [[{suffix}"), 4, "📚日");
            assert_eq!((edit.start, edit.end), (4, 4));
            assert_eq!(format!("{}{suffix}", edit.text), "📚日]]");
            assert_eq!(edit.select, (8, 8));
        }
    }

    #[test]
    fn wiki_menu_disambiguates_before_excluding_self_and_filters_as_you_type() {
        let notes = vec![
            ("a/Plan".into(), "own.md".into()),
            ("b/Plan".into(), "other.md".into()),
            ("b/Science".into(), "science.md".into()),
        ];
        let names = wiki_names(&notes, Some(Path::new("own.md")));
        assert_eq!(names, ["b/Plan", "Science"]);
        assert_eq!(wiki_matches("scn", &names), ["Science"]);
        assert_eq!(wiki_index(&notes, "b/Plan"), Some(1));
        assert_eq!(wiki_index(&notes, "missing/Plan"), None);
    }

    #[test]
    fn automatic_completion_replaces_partial_text_and_keeps_alias() {
        let text = "😀[[Note#He|alias]]";
        let link = wiki_at(text, 10).unwrap();
        assert_eq!(link.query(10).as_deref(), Some("Note#He"));
        assert!(link.query(11).is_none());
        let edit = link.complete(text, "Note#Heading");
        assert_eq!((edit.start, edit.end), (3, 16));
        assert_eq!(edit.text, "Note#Heading|alias");
        assert_eq!(edit.select, (23, 23));
        assert_eq!(wiki_at("[[Sc", 4).unwrap().complete("[[Sc", "Science").text, "Science]]");
    }

    #[test]
    fn wiki_heading_stops_before_the_alias() {
        assert_eq!(wiki_at("[[Note#Part 2|read]]", 5).unwrap().fragment(), Some("Part 2"));
        assert_eq!(wiki_at("[[#Here]]", 3).unwrap().fragment(), Some("Here"));
        assert_eq!(wiki_at("[[Note|#alias]]", 5).unwrap().fragment(), None);
    }

    #[test]
    fn wiki_completion_preserves_aliases_and_uses_character_offsets() {
        let link = wiki_at("🧪 [[Study note|alias]]", 8).unwrap();
        assert_eq!(link.target, "Study note");
        assert_eq!(link.suffix, "|alias");
        assert_eq!(link.range, 4..14);
        assert!(link.closed);
        assert!(wiki_at("line [[Closed]] space", 20).is_none());
        assert!(wiki_at("    `[[code", 11).is_none());
        assert!(!valid_note_title("COM1.chapter"));
        assert!(!valid_note_title("../private"));
        assert!(valid_note_title("Study note"));
    }

    #[test]
    fn selection_coordinates_survive_surrogate_pairs() {
        let text = "🧪x";
        assert_eq!(utf16_to_char(text, 2), 1);
        assert_eq!(char_to_utf16(text, 1), 2);
        let edit = pair_edit(text, 1, 2, '(').unwrap();
        assert_eq!(edit.text, "(x)");
        assert_eq!(edit.select, (2, 3));
    }

    #[test]
    fn auto_pairs_bold_maths_and_fences_and_backspaces_pairs() {
        fn typed(text: &str, caret: usize, keys: &str) -> (String, usize) {
            let (mut text, mut caret) = (text.to_owned(), caret);
            for key in keys.chars() {
                let edit = pair_edit(&text, caret, caret, key).unwrap_or_else(|| Edit {
                    start: caret,
                    end: caret,
                    text: key.to_string(),
                    select: (caret + 1, caret + 1),
                });
                let chars: Vec<char> = text.chars().collect();
                text = chars[..edit.start]
                    .iter()
                    .chain(edit.text.chars().collect::<Vec<_>>().iter())
                    .chain(chars[edit.end..].iter())
                    .collect();
                caret = edit.select.0;
            }
            (text, caret)
        }
        assert_eq!(typed("🧪 ", 2, "**"), ("🧪 ****".into(), 4));
        assert_eq!(typed("", 0, "$$"), ("$$$$".into(), 2));
        assert_eq!(typed("", 0, "```"), ("```\n```".into(), 3));
        let edit = backspace_edit("🧪 ****", 4, 4, true).unwrap();
        assert_eq!((edit.start, edit.end), (3, 5));
        assert!(backspace_edit("ab", 1, 1, true).is_none());
    }

    #[test]
    fn shift_enter_inserts_only_a_line_break() {
        for (text, start, end) in [("1. 🧪", 4, 4), ("- ", 2, 2), ("> quote", 2, 7)] {
            let edit = enter_edit(text, start, end, true).unwrap();
            assert_eq!((edit.start, edit.end), (start, end));
            assert_eq!(edit.text, "\n");
            assert_eq!(edit.select, (start + 1, start + 1));
        }
    }

    #[test]
    fn list_continuation_uses_the_shared_char_offsets() {
        let edit = enter_edit("1. 🧪", 4, 4, false).unwrap();
        assert_eq!(edit.text, "\n2. ");
        assert_eq!(edit.select, (8, 8));
    }

    #[test]
    fn tab_uses_surrounding_lines_and_excludes_column_zero() {
        let edit = indent_edit("🧪\na\nb\nc", 2, 6, false).unwrap();
        assert_eq!((edit.start, edit.end, edit.select), (2, 5, (2, 13)));
        assert_eq!(edit.text, "    a\n    b");
        assert_eq!(
            indent_edit("- a\n- b", 7, 7, false).unwrap().text,
            "    - b"
        );
        assert_eq!(
            indent_edit("- a\n    - b", 11, 11, true).unwrap().text,
            "- b"
        );
        assert!(indent_edit("plain", 2, 2, false).is_none());
    }

    #[test]
    fn backspace_removes_one_marker_even_without_pairing() {
        for (line, left) in [("- ", 0), ("> - [x] ", 2), ("> > ", 2), ("  1. ", 2)] {
            let at = line.len() + 2;
            let edit = backspace_edit(&format!("🧪\n{line}"), at, at, false).unwrap();
            assert_eq!((edit.start, edit.end), (left + 2, at));
        }
        assert!(backspace_edit("> text", 2, 2, true).is_none());
        assert!(backspace_edit("()", 1, 1, false).is_none());
    }

    #[test]
    fn formatting_respects_line_prefixes_and_heading_toggles() {
        let code = format_key(69, false).unwrap().edit("🧪\n- abc", 2, 7);
        assert_eq!((code.start, code.end), (4, 7));
        assert_eq!(code.text, "`abc`");
        let heading = format_key(50, false).unwrap().edit("🧪\na\n## b", 2, 8);
        assert_eq!(heading.text, "## a\nb");
        assert_eq!(heading.select, (2, 8));
        assert!(format_key(48, false).is_none());
        assert!(format_key(88, false).is_none());
        assert_eq!(
            format_key(88, true).unwrap().edit("abc", 0, 3).text,
            "~~abc~~"
        );
    }

    #[test]
    fn task_changes_preserve_caret_and_select_whole_lines() {
        let change = per_line("🧪\nplan", 4, 4, editing::toggle_task);
        assert_eq!(change.text, "- [ ] plan");
        assert_eq!(change.select, (10, 10));
        let change = per_line("- [ ] a\n> - [x] b", 1, 12, editing::toggle_task);
        assert_eq!(change.text, "- [x] a\n> - [ ] b");
        assert_eq!(change.select, (0, 17));
    }

    #[test]
    fn modifiers_distinguish_altgr_and_shifted_shortcuts() {
        use Modifiers::*;
        assert_eq!(Modifiers::classify(true, false, false, false), Ctrl);
        assert_eq!(Modifiers::classify(true, true, false, false), CtrlShift);
        for shift in [true, false] {
            assert_eq!(Modifiers::classify(true, shift, true, false), Other);
            assert_eq!(Modifiers::classify(true, shift, false, true), Other);
        }
    }

    #[test]
    fn blocks_replace_selections_and_supply_only_missing_newlines() {
        let edit = block_edit("🧪oldb", 1, 4, "pic");
        assert_eq!(edit.text, "\n\npic\n\n");
        assert_eq!(edit.select, (8, 8));
        assert_eq!(block_edit("a\n\nb", 2, 2, "pic").text, "\npic\n");
        assert_eq!(block_edit("a\n\n\n\nb", 3, 3, "pic").text, "pic");
        assert_eq!(block_edit("", 0, 0, "pic").text, "pic\n");
        assert_eq!(block_edit("abc", 0, 0, "pic").text, "pic\n\n");
    }

    #[test]
    fn file_links_use_relative_paths_and_reserve_external_images_for_storage() {
        let folder = Some(Path::new(r"\\?\C:/notes"));
        let link = |name: &str| file_link(Path::new(name), folder, true);
        assert_eq!(
            link("C:/notes/sub/a (1).pdf").unwrap(),
            "[a (1)](<sub/a (1).pdf>)"
        );
        assert_eq!(link("C:/notes2/b.md").unwrap(), "[b](C:/notes2/b.md)");
        assert_eq!(link("C:/notes/c.PNG").unwrap(), "![c](c.PNG)");
        assert!(link("D:/other/c.png").is_none());
        assert!(file_link(Path::new("C:/notes/c.png"), folder, false).is_none());
    }

    #[test]
    fn tables_are_found_around_the_caret_and_queries_escape() {
        let note = "Intro\n| a | b |\n|---|:-:|\n| 1 | 2 |\nAfter";
        let inside = note.find("| 1").unwrap() + 2;
        assert_eq!(table_at(note, inside).as_deref(), Some("| a | b |\n|---|:-:|\n| 1 | 2 |"));
        assert_eq!(table_at(note, 1), None);
        assert_eq!(table_at("| not | a table |", 3), None);
        assert_eq!(query_escape("a b&c/é"), "a+b%26c%2F%C3%A9");
    }
}
