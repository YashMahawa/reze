//! English grammar hints and what is never proofread, for every app: a word
//! typed twice ("the the"), and a/an against the next word's sound.
//! Spelling is the system's job.

use std::ops::Range;
use std::sync::OnceLock;

/// Byte ranges that are never proofread: front matter, fenced and inline
/// code (fences in quotes, callouts and lists too), maths, links, URLs,
/// HTML tags (across lines as well), comments, and the insides of `<svg>`,
/// `<style>`, `<script>`, `<math>`, `<pre>` and `<code>` (GTK's `protected`).
pub fn protected(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut fence: Option<usize> = None;
    let mut offset = 0;
    let mut first = true;
    let mut front = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if first && trimmed == "---" {
            front = true;
        }
        // A fence may sit in a quote or callout (`> ```svg`) or a list item.
        let bare = trimmed.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
        if front {
            ranges.push(offset..offset + line.len());
            if !first && (trimmed == "---" || trimmed == "...") {
                front = false;
            }
        } else if bare.starts_with("```") || bare.starts_with("~~~") {
            match fence.take() {
                Some(start) => ranges.push(start..offset + line.len()),
                None => fence = Some(offset),
            }
        }
        first = false;
        offset += line.len();
    }
    if let Some(start) = fence {
        ranges.push(start..text.len());
    }
    static PATTERN: OnceLock<[regex::Regex; 3]> = OnceLock::new();
    let [plain, elements, tags] = PATTERN.get_or_init(|| {
        [
            regex::Regex::new(r"(?s)`[^`\n]+`|\$\$.+?\$\$|\$[^$\n]+\$|\\\(.+?\\\)|\\\[.+?\\\]|\]\([^)\s]*\)|<!--.*?-->|<[^>\n]+>|https?://\S+|www\.\S+|\[\[[^\]]*\]\]|!\[[^\]]*\]").unwrap(),
            regex::Regex::new(r"(?is)<(?:svg|style|script|math|pre|code)\b.*?</(?:svg|style|script|math|pre|code)\s*>").unwrap(),
            regex::Regex::new(r"<[A-Za-z/!?][^<>]*>").unwrap(),
        ]
    });
    ranges.extend(plain.find_iter(text).map(|found| found.range()));
    ranges.extend(elements.find_iter(text).map(|found| found.range()));
    // A tag may wrap its attributes over lines, never over a blank one.
    ranges.extend(tags.find_iter(text).map(|found| found.range()).filter(|range| !text[range.clone()].contains("\n\n")));
    ranges.sort_by_key(|range| range.start);
    ranges
}

/// Whether `word` (lower case) starts with a vowel's sound: "hour" does,
/// "useful" and "one-off" do not.
pub fn vowel_sound(word: &str) -> bool {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| word.starts_with(prefix));
    if word.starts_with(['a', 'e', 'i', 'o', 'u']) {
        !starts(&["one", "once", "uni", "use", "usu", "uti", "eu", "ewe", "ubiq", "uran", "uro"])
    } else {
        starts(&["hour", "honest", "honor", "honour", "heir"])
    }
}

/// A slip (in bytes) and the text that fixes it.
#[derive(Debug, PartialEq)]
pub struct Slip {
    pub range: Range<usize>,
    pub fix: String,
}

/// The grammar slips of an English note.
pub fn slips(text: &str) -> Vec<Slip> {
    static WORD: OnceLock<regex::Regex> = OnceLock::new();
    let word = WORD.get_or_init(|| regex::Regex::new(r"\p{L}[\p{L}\p{M}'’]*").unwrap());
    let skip = protected(text);
    let mut skip_index = 0;
    let mut previous: Option<Range<usize>> = None;
    let mut out = Vec::new();
    for found in word.find_iter(text) {
        while skip.get(skip_index).is_some_and(|zone| zone.end <= found.start()) {
            skip_index += 1;
        }
        if skip.get(skip_index).is_some_and(|zone| zone.start <= found.start()) {
            previous = None;
            continue;
        }
        let Some(last) = previous.replace(found.range()) else { continue };
        let token = found.as_str().trim_end_matches(['\'', '’']);
        let gap = &text[last.end..found.start()];
        if token.chars().count() < 2 || gap.is_empty() || !gap.chars().all(|c| c == ' ' || c == '\t') {
            continue;
        }
        let before = text[last.clone()].trim_end_matches(['\'', '’']);
        let (lower, said) = (token.to_lowercase(), before.to_lowercase());
        if lower == said {
            out.push(Slip { range: last.start..found.start() + token.len(), fix: before.to_owned() });
        } else if (said == "a" && vowel_sound(&lower)) || (said == "an" && !vowel_sound(&lower)) {
            let capital = before.starts_with('A');
            let fix = match (said.as_str(), capital) {
                ("a", false) => "an",
                ("a", true) => "An",
                (_, false) => "a",
                (_, true) => "A",
            };
            out.push(Slip { range: last.start..last.start + before.len(), fix: fix.to_owned() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_and_articles_are_found_outside_code() {
        let flagged = |text: &str| slips(text).into_iter().map(|slip| (text[slip.range].to_owned(), slip.fix)).collect::<Vec<_>>();
        let pairs = |list: &[(&str, &str)]| list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(flagged("Read the the note. Take a apple. An useful hint."), pairs(&[("the the", "the"), ("a", "an"), ("An", "A")]));
        assert_eq!(flagged("an hour, a one-off, a user, an idea, a house"), []);
        assert_eq!(flagged("---\ntitle: the the\n---\n`a apple` $a apple$ [x](a/apple) and and\n> ```\n> the the\n> ```\n"), pairs(&[("and and", "and")]));
        assert_eq!(flagged("that, that\nthat"), []);
    }
}
