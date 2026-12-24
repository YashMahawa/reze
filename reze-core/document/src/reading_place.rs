//! Where a reader is, kept as text rather than offsets (GTK's reading
//! anchor, shared): a short run of plain words at the top of the view,
//! which occurrence of it that is, how many there are and how far through
//! the note it sits. Text survives edits above it, formulas and tables
//! replacing their source, a re-render and a change of mode, unlike
//! character offsets or line numbers.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadingPlace {
    pub snippet: String,
    pub ordinal: u32,
    pub total: u32,
    pub fraction: f64,
    /// Where the snippet was (bytes) when recorded: found there again, the
    /// note has not moved and an app's finer position still holds.
    #[serde(default)]
    pub at: usize,
}

/// The longest stretch of plain words in `text`, without the characters
/// that differ between a note's source and its rendered page (Markdown
/// markers, bullets, TeX, formula and picture placeholders). Its outer
/// words are dropped when cut by markup (`at $f = …$` reads `at f`).
pub fn plain_words(text: &str, whole: bool) -> Option<String> {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | ',' | '.' | ';' | '\'' | '?' | '!');
    let mut best: Option<(usize, String)> = None;
    let mut part = String::new();
    let mut start_cut = false;
    let mut chars = text.chars().peekable();
    loop {
        let next = chars.next();
        if let Some(c) = next.filter(|c| plain(*c)) {
            part.push(c);
            continue;
        }
        // A word touching the markup may read differently in the source.
        let end_cut = (next.is_some() || !whole) && !part.ends_with(char::is_whitespace);
        let cut_first = start_cut && !part.starts_with(char::is_whitespace);
        let mut words: Vec<&str> = part.split_whitespace().collect();
        if words.len() >= 3 {
            if end_cut {
                words.pop();
            }
            if cut_first {
                words.remove(0);
            }
        }
        // A lone letter at either end is often a maths variable shown as
        // its source (`at f = …`) before the formula is typeset.
        while words.len() > 2 && words.last().is_some_and(|word| word.chars().count() == 1) {
            words.pop();
        }
        while words.len() > 2 && words.first().is_some_and(|word| word.chars().count() == 1) {
            words.remove(0);
        }
        let candidate = words.join(" ");
        let score = candidate.chars().filter(|c| c.is_alphanumeric()).count();
        if score > best.as_ref().map_or(0, |(best, _)| *best) {
            best = Some((score, candidate));
        }
        part.clear();
        start_cut = next.is_some_and(|c| !c.is_whitespace());
        if next.is_none() {
            break;
        }
    }
    let (score, snippet) = best?;
    // Snippets never span words that wrap differently: cut at a word.
    let mut cut = String::new();
    for word in snippet.split(' ') {
        if cut.chars().count() + word.chars().count() > 48 && !cut.is_empty() {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(word);
    }
    (score >= 8 && cut.chars().filter(|c| c.is_alphanumeric()).count() >= 8).then_some(cut)
}

/// Runs of consecutive words of `snippet`, longest first, that are still
/// distinctive (ten letters or digits or more).
pub fn sub_phrases(snippet: &str) -> impl Iterator<Item = String> {
    let words: Vec<String> = snippet.split(' ').map(str::to_owned).collect();
    let count = words.len();
    let letters = |phrase: &str| phrase.chars().filter(|c| c.is_alphanumeric()).count();
    (1..count).rev().flat_map(move |size| {
        // Among runs of a length, the most distinctive (longest) first.
        let mut runs: Vec<String> = (0..=count - size)
            .map(|start| words[start..start + size].join(" "))
            .filter(|phrase| letters(phrase) >= 10)
            .collect();
        runs.sort_by_key(|phrase| std::cmp::Reverse(letters(phrase)));
        runs
    })
}

/// Byte offsets where `snippet` starts in `text` (at most 512).
fn matches(text: &str, snippet: &str) -> Vec<usize> {
    text.match_indices(snippet).map(|(at, _)| at).take(512).collect()
}

impl ReadingPlace {
    /// The place at byte `at` of `text` (the start of the top line): the
    /// first of the next 24 lines with plain words to remember.
    pub fn record(text: &str, at: usize) -> Option<Self> {
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let start = text[..at].rfind('\n').map_or(0, |line| line + 1);
        let length = text.len().max(1) as f64;
        let mut line_start = start;
        for line in text[start..].split_inclusive('\n').take(24) {
            if let Some(snippet) = plain_words(line.trim_end_matches(['\n', '\r']), true) {
                let found = matches(text, &snippet);
                let ordinal = found.iter().take_while(|&&found| found < line_start).count() as u32;
                let place = found.get(ordinal as usize).copied().unwrap_or(line_start);
                return Some(Self { snippet, ordinal, total: found.len() as u32, fraction: place as f64 / length, at: place });
            }
            line_start += line.len();
        }
        None
    }

    /// The place's byte offset in `text`: the same occurrence when the text
    /// has as many, otherwise the one nearest the same share of the text,
    /// and when the phrase is gone, the longest run of its words still there.
    pub fn find(&self, text: &str) -> Option<usize> {
        let found = matches(text, &self.snippet);
        if found.len() as u32 == self.total {
            if let Some(&at) = found.get(self.ordinal as usize) {
                return Some(at);
            }
        }
        let length = text.len().max(1) as f64;
        let nearest = |found: Vec<usize>| {
            found.into_iter().min_by(|a, b| {
                let distance = |at: &usize| (*at as f64 / length - self.fraction).abs();
                distance(a).total_cmp(&distance(b))
            })
        };
        if !found.is_empty() {
            return nearest(found);
        }
        sub_phrases(&self.snippet).find_map(|phrase| nearest(matches(text, &phrase)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Signals\n\nIntro line here.\n\nThe Fourier series writes a periodic signal as sines.\n\nLater text about filters and codecs.\n";

    #[test]
    fn a_place_survives_text_added_above_it() {
        let at = NOTE.find("The Fourier").unwrap();
        let place = ReadingPlace::record(NOTE, at).unwrap();
        let edited = format!("A new paragraph written above everything else.\n\n{NOTE}");
        let found = place.find(&edited).unwrap();
        assert!(edited[found..].starts_with("The Fourier"), "{:?}", &edited[found..]);
    }

    #[test]
    fn a_place_finds_its_words_when_markup_splits_them() {
        let at = NOTE.find("The Fourier").unwrap();
        let place = ReadingPlace::record(NOTE, at).unwrap();
        let edited = NOTE.replace("periodic signal", "**periodic** signal");
        let found = place.find(&edited).unwrap();
        let line = edited[..found].rfind('\n').map_or(0, |line| line + 1);
        assert!(edited[line..].starts_with("The Fourier"), "{:?}", &edited[found..]);
    }

    #[test]
    fn an_unmoved_place_is_found_where_it_was_recorded() {
        let place = ReadingPlace::record(NOTE, NOTE.find("The Fourier").unwrap()).unwrap();
        assert_eq!(place.find(NOTE), Some(place.at));
    }

    #[test]
    fn repeated_words_keep_their_occurrence() {
        let text = "Same sentence repeated here.\n\nSame sentence repeated here.\n\nSame sentence repeated here.\n";
        let second = text[1..].find("Same").unwrap() + 1;
        let place = ReadingPlace::record(text, second).unwrap();
        assert_eq!(place.ordinal, 1);
        assert_eq!(place.find(text), Some(second));
    }

    #[test]
    fn markup_only_lines_are_skipped_to_the_next_prose() {
        let text = "$$\nx^2\n$$\n\nPlain prose follows the formula.\n";
        let place = ReadingPlace::record(text, 0).unwrap();
        assert!(place.snippet.starts_with("Plain prose"));
    }
}
