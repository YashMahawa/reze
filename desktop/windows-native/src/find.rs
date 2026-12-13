use regex::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

pub struct Search {
    exact: Regex,
    /// A literal term ignoring case, matched on case-folded text as GTK's
    /// Find does, so `STRASSE` finds `Straße`.
    folded: Option<Regex>,
    fuzzy: Option<Fuzzy>,
}

struct Fuzzy {
    squeezed: Option<Regex>,
    words: Vec<Vec<char>>,
}

impl Search {
    pub fn new(query: &str, options: Options) -> Result<Self, regex::Error> {
        let escaped = if options.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let pattern = if options.word {
            format!(r"\b(?:{escaped})\b")
        } else {
            escaped
        };
        let exact = RegexBuilder::new(&pattern)
            .case_insensitive(!options.case)
            .size_limit(1 << 20)
            .build()?;
        let folded = if options.case || options.regex {
            None
        } else {
            let term = regex::escape(&casefold(query));
            let term = if options.word { format!(r"\b(?:{term})\b") } else { term };
            Some(RegexBuilder::new(&term).size_limit(1 << 20).build()?)
        };
        let fuzzy = (!options.regex).then(|| Fuzzy::new(query));
        Ok(Self { exact, folded, fuzzy })
    }

    /// Every exact match, in byte ranges of [text].
    fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        match &self.folded {
            Some(regex) => folded_ranges(regex, text),
            None => regex_ranges(&self.exact, text),
        }
    }

    /// First exact match at or after the RichEdit selection, in UTF-16 units.
    /// Keep the full haystack for boundaries and expand only the matched groups.
    pub fn replacement(
        &self,
        text: &str,
        from: u32,
        with: &str,
        regex: bool,
    ) -> Option<(Range<u32>, String)> {
        if !regex {
            let mut previous = 0;
            let mut start = 0;
            for found in self.ranges(text) {
                start += text[previous..found.start].encode_utf16().count() as u32;
                previous = found.start;
                if start >= from {
                    let end = start + text[found].encode_utf16().count() as u32;
                    return Some((start..end, with.to_owned()));
                }
            }
            return None;
        }
        let mut previous = 0;
        let mut start = 0;
        for captures in self.exact.captures_iter(text) {
            let found = captures.get(0)?;
            if found.is_empty() {
                continue;
            }
            start += text[previous..found.start()].encode_utf16().count() as u32;
            previous = found.start();
            if start < from {
                continue;
            }
            let end = start + found.as_str().encode_utf16().count() as u32;
            let mut out = String::new();
            if regex {
                captures.expand(with, &mut out);
            } else {
                out.push_str(with);
            }
            return Some((start..end, out));
        }
        None
    }

    /// The whole text with every exact match replaced, and how many there were.
    pub fn replace_all(&self, text: &str, with: &str, regex: bool) -> (String, usize) {
        if regex {
            let count = self.exact.find_iter(text).count();
            return (self.exact.replace_all(text, with).into_owned(), count);
        }
        let ranges = self.ranges(text);
        let mut out = String::with_capacity(text.len());
        let mut previous = 0;
        for range in &ranges {
            out.push_str(&text[previous..range.start]);
            out.push_str(with);
            previous = range.end;
        }
        out.push_str(&text[previous..]);
        (out, ranges.len())
    }

    pub fn matches(&self, text: &str, loose: bool) -> Vec<Range<u32>> {
        let bytes = if loose {
            let Some(fuzzy) = &self.fuzzy else {
                return Vec::new();
            };
            fuzzy.matches(text)
        } else {
            self.ranges(text)
        };
        let mut previous = 0;
        let mut offset = 0;
        bytes
            .into_iter()
            .map(|range| {
                let start = offset + text[previous..range.start].encode_utf16().count() as u32;
                offset = start + text[range.clone()].encode_utf16().count() as u32;
                previous = range.end;
                start..offset
            })
            .collect()
    }
}

/// Unicode full case folding for search: lowercase, plus the folds that
/// change length (`ß` → `ss`, ligatures), as GLib's casefold used by GTK.
fn fold_char(ch: char, out: &mut String) {
    match ch {
        'ß' | 'ẞ' => out.push_str("ss"),
        'ﬀ' => out.push_str("ff"),
        'ﬁ' => out.push_str("fi"),
        'ﬂ' => out.push_str("fl"),
        'ﬃ' => out.push_str("ffi"),
        'ﬄ' => out.push_str("ffl"),
        'ﬅ' | 'ﬆ' => out.push_str("st"),
        'ς' => out.push('σ'),
        'ſ' => out.push('s'),
        _ => out.extend(ch.to_lowercase()),
    }
}

fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    text.chars().for_each(|ch| fold_char(ch, &mut out));
    out
}

/// Matches of a folded term in [text], as byte ranges of the original. A
/// match covering part of one folded character (one `s` of `ß`) is skipped:
/// it cannot be selected or replaced.
fn folded_ranges(regex: &Regex, text: &str) -> Vec<Range<usize>> {
    if text.is_ascii() {
        return regex_ranges(regex, &text.to_ascii_lowercase());
    }
    let mut folded = String::with_capacity(text.len());
    // (folded start, folded end, original start, original end) per character.
    let mut map: Vec<(usize, usize, usize)> = Vec::with_capacity(text.len());
    for (byte, ch) in text.char_indices() {
        let start = folded.len();
        if ch.is_ascii() { folded.push(ch.to_ascii_lowercase()) } else { fold_char(ch, &mut folded) }
        map.push((start, folded.len(), byte));
    }
    let original = |at: usize, end: bool| -> Option<usize> {
        if at == folded.len() { return Some(text.len()); }
        let i = map.partition_point(|&(start, _, _)| start <= at).checked_sub(1)?;
        let (start, stop, byte) = map[i];
        if at == start { Some(byte) } else if end && at == stop { Some(byte + text[byte..].chars().next()?.len_utf8()) } else { None }
    };
    let mut ranges = Vec::new();
    let mut at = 0;
    while let Some(found) = regex.find_at(&folded, at) {
        if found.is_empty() { at = found.end() + folded[found.end()..].chars().next().map_or(1, char::len_utf8); if at > folded.len() { break } continue; }
        match (original(found.start(), false), original(found.end(), true)) {
            (Some(a), Some(b)) => { ranges.push(a..b); at = found.end(); }
            _ => at = found.start() + folded[found.start()..].chars().next().map_or(1, char::len_utf8),
        }
    }
    ranges
}

fn regex_ranges(regex: &Regex, text: &str) -> Vec<Range<usize>> {
    regex
        .find_iter(text)
        .filter(|found| !found.is_empty())
        .map(|found| found.range())
        .collect()
}

impl Fuzzy {
    fn new(query: &str) -> Self {
        let letters: Vec<_> = query
            .chars()
            .filter(|c| c.is_alphanumeric())
            .map(|c| regex::escape(&c.to_string()))
            .collect();
        let squeezed = if letters.len() >= 3 {
            RegexBuilder::new(&letters.join(r"[\s\p{P}\p{S}_]{0,3}"))
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()
                .ok()
        } else {
            None
        };
        let words = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(|word| word.chars().flat_map(char::to_lowercase).collect())
            .collect();
        Self { squeezed, words }
    }

    fn matches(&self, text: &str) -> Vec<Range<usize>> {
        if let Some(pattern) = &self.squeezed {
            let found = regex_ranges(pattern, text);
            if !found.is_empty() {
                return found;
            }
        }
        typo_ranges(text, &self.words)
    }
}

fn allowed_edits(length: usize) -> usize {
    match length {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

fn within_distance(a: &[char], b: &[char], limit: usize) -> bool {
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        let mut best = row[0];
        for (j, y) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(x != y));
            previous = row[j + 1];
            row[j + 1] = next;
            best = best.min(next);
        }
        if best > limit {
            return false;
        }
    }
    row[b.len()] <= limit
}

fn typo_ranges(text: &str, terms: &[Vec<char>]) -> Vec<Range<usize>> {
    if terms.iter().all(|word| allowed_edits(word.len()) == 0) {
        return Vec::new();
    }

    let mut words = Vec::new();
    let mut current = None;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            current
                .get_or_insert_with(|| (index, Vec::new()))
                .1
                .extend(ch.to_lowercase());
        } else if let Some((start, letters)) = current.take() {
            words.push((start..index, letters));
        }
    }
    if let Some((start, letters)) = current {
        words.push((start..text.len(), letters));
    }

    let mut result = Vec::new();
    let mut first = 0;
    while let Some(window) = words.get(first..first + terms.len()) {
        let matches = window
            .iter()
            .zip(terms)
            .enumerate()
            .all(|(index, ((_, word), term))| {
                let limit = allowed_edits(term.len());
                within_distance(word, term, limit)
                    || (index + 1 == terms.len()
                        && term.len() >= 4
                        && word.len() > term.len()
                        && within_distance(&word[..term.len()], term, limit))
            });
        if matches {
            result.push(window[0].0.start..window[window.len() - 1].0.end);
            first += terms.len();
        } else {
            first += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_use_document_utf16_positions() {
        let query = Search::new("alpha", Options::default()).unwrap();
        assert_eq!(query.matches("😀 Alpha ALPHA", false), [3..8, 9..14]);
    }

    #[test]
    fn matches_case_and_whole_words() {
        let query = Search::new(
            "sin",
            Options {
                case: true,
                word: true,
                regex: false,
            },
        )
        .unwrap();
        assert_eq!(query.matches("SIN single sin", false), [11..14]);
    }

    #[test]
    fn matches_patterns_and_rejects_invalid_ones() {
        let options = Options {
            regex: true,
            ..Options::default()
        };
        let query = Search::new(r"f\d{2}", options).unwrap();
        assert_eq!(query.matches("f9 F65 f12", false), [3..6, 7..10]);
        assert!(Search::new("(", options).is_err());
        assert!(query.matches("f61", true).is_empty());
    }

    #[test]
    fn ignoring_case_folds_unicode_as_gtk() {
        let query = Search::new("STRASSE", Options::default()).unwrap();
        assert_eq!(query.matches("Straße strasse", false), [0..6, 7..14]);
        let query = Search::new("straße", Options::default()).unwrap();
        assert_eq!(query.matches("STRASSE", false), [0..7]);
        // One `s` of `ß` is not a match on its own.
        let query = Search::new("as", Options::default()).unwrap();
        assert_eq!(query.matches("aß as", false), [3..5]);
        let query = Search::new("file", Options::default()).unwrap();
        assert_eq!(query.replace_all("ﬁle FILE", "doc", false), ("doc doc".into(), 2));
        let query = Search::new("ΣΟΦΟΣ", Options { word: true, ..Default::default() }).unwrap();
        assert_eq!(query.matches("σοφος σοφοσ", false).len(), 2);
    }

    #[test]
    fn close_matches_ignore_separators_and_allow_typos() {
        let query = Search::new("timeseries", Options::default()).unwrap();
        assert_eq!(query.matches("😀 time-series", true), [3..14]);
        assert_eq!(query.matches("A timeseres.", true), [2..11]);
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;

    #[test]
    fn replaces_literally_or_with_groups() {
        let plain = Search::new("a.b", Options::default()).unwrap();
        assert_eq!(plain.replace_all("a.b axb a.b", "$0!", false), ("$0! axb $0!".into(), 2));
        let word = Search::new("cat", Options { word: true, ..Default::default() }).unwrap();
        assert_eq!(word.replace_all("cat concat Cat", "dog", false), ("dog concat dog".into(), 2));
        let groups = Search::new(r"(\w+)@(\w+)", Options { regex: true, case: true, ..Default::default() }).unwrap();
        assert_eq!(groups.replace_all("me@home", "$2 at $1", true).0, "home at me");
        assert_eq!(groups.replacement("you@work", 0, "$2/$1", true), Some((0..8, "work/you".into())));
    }

    #[test]
    fn single_replace_uses_full_context_and_only_expands_the_match() {
        let search = Search::new(r"\B(f)(oo)", Options { regex: true, ..Default::default() }).unwrap();
        let text = "😀 afoo!";
        let (range, replacement) = search.replacement(text, 0, "$2$1", true).unwrap();
        let mut units: Vec<_> = text.encode_utf16().collect();
        units.splice(range.start as usize..range.end as usize, replacement.encode_utf16());
        assert_eq!(String::from_utf16(&units).unwrap(), "😀 aoof!");
    }

    #[test]
    fn single_replace_advances_past_inserted_matches_without_wrapping() {
        let search = Search::new("cat", Options::default()).unwrap();
        assert_eq!(search.replacement("cat! cat", 4, "cat!", false), Some((5..8, "cat!".into())));
        assert_eq!(search.replacement("cat! cat!", 9, "cat!", false), None);
        assert_eq!(search.replacement("catcat", 3, "$1", false), Some((3..6, "$1".into())));
        assert_eq!(search.replacement("cat", 0, "", false), Some((0..3, String::new())));
    }
}

pub struct WorkspaceHit {
    pub note: usize,
    pub span: Range<usize>,
    pub label: String,
}

impl WorkspaceHit {
    pub fn still_matches(&self, snapshot: &str, current: &str) -> bool {
        let len = self.span.len();
        snapshot.encode_utf16().skip(self.span.start).take(len)
            .eq(current.encode_utf16().skip(self.span.start).take(len))
    }
}

/// Snapshots use the same LF paragraphs as source_text. Search the entire
/// body before clipping snippets, keeping repeated hits on a line distinct.
pub fn workspace_hits(notes: &[(String, String)], query: &str) -> Vec<WorkspaceHit> {
    let mut hits = Vec::new();
    if query.is_empty() {
        return hits;
    }
    let Ok(search) = Search::new(query, Options::default()) else {
        return hits;
    };
    for (note, (name, text)) in notes.iter().enumerate() {
        let mut previous = 0;
        let mut offset = 0;
        let mut line = 1;
        let mut column = 1;
        for found in search.ranges(text).into_iter().take(50) {
            let before = &text[previous..found.start];
            for ch in before.chars() {
                if ch == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
            }
            offset += before.encode_utf16().count();
            let end = offset + text[found.clone()].encode_utf16().count();
            let prefix = &text[..found.start];
            let left = prefix.char_indices().rev().take(50)
                .take_while(|&(_, ch)| ch != '\n').last().map_or(found.start, |(i, _)| i);
            let snippet: String = text[left..].chars().take(140).take_while(|&ch| ch != '\n').collect();
            hits.push(WorkspaceHit {
                note,
                span: offset..end,
                label: format!("{name}  ·  {line}:{column}  ·  {snippet}"),
            });
            if hits.len() == 500 {
                return hits;
            }
            previous = found.end;
            offset = end;
            column += text[found.clone()].chars().count();
        }
    }
    hits
}

#[test]
fn workspace_hits_use_full_bodies_and_distinct_utf16_spans() {
    let notes = [
        ("cat".into(), "unrelated".into()),
        ("draft".into(), format!("😀\n{}Cat cat", "日".repeat(150))),
    ];
    let hits = workspace_hits(&notes, "cat");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].note, 1);
    assert_eq!(hits[0].span, 153..156);
    assert_eq!(hits[1].span, 157..160);
    assert!(hits[1].still_matches(&notes[1].1, &notes[1].1));
    assert!(!hits[1].still_matches(&notes[1].1, &notes[1].1.replace("cat", "dog")));
    assert!(hits[1].label.contains("2:155"));
    assert!(hits[1].label.contains("Cat cat"));
    assert!(workspace_hits(&notes, "").is_empty());
}
