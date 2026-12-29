//! Search, headings, grammar and link moves in the form the phones' apps take
//! them: JSON with UTF-16 offsets, and lists joined with NUL, which no name
//! holds. Android calls these through JNI, iOS through `ios/bridge`.

use reze_document::{note_language, note_search, outline, proofread, relink};
use serde_json::json;

/// The names of a NUL-joined list.
pub fn list(joined: &str) -> impl Iterator<Item = &str> {
    joined.split('\0').filter(|item| !item.is_empty())
}

/// Byte offsets of one text, asked for in order, as UTF-16 ones.
pub struct Units<'a> {
    text: &'a str,
    byte: usize,
    unit: usize,
}

impl<'a> Units<'a> {
    pub fn new(text: &'a str) -> Self {
        Units { text, byte: 0, unit: 0 }
    }
    pub fn at(&mut self, byte: usize) -> usize {
        if byte < self.byte {
            (self.byte, self.unit) = (0, 0);
        }
        self.unit += self.text[self.byte..byte].chars().map(char::len_utf16).sum::<usize>();
        self.byte = byte;
        self.unit
    }
}

pub fn search_json(markdown: &str, query: &str, case: bool, drawings: bool, limit: usize) -> String {
    let (found, more) = note_search::Query::new(query, case, drawings).matches(markdown, limit);
    let matches: Vec<_> = found
        .iter()
        .map(|hit| {
            let (snippet, at) = note_search::snippet(markdown, hit);
            json!([hit.line, hit.column, hit.units.start, hit.units.end, snippet, at.start, at.end])
        })
        .collect();
    json!({ "more": more, "matches": matches }).to_string()
}

pub fn headings_json(markdown: &str, limit: usize) -> String {
    let mut units = Units::new(markdown);
    let headings: Vec<_> = outline::headings(markdown, limit)
        .into_iter()
        .map(|heading| json!([heading.title, heading.level, units.at(heading.offset)]))
        .collect();
    json!(headings).to_string()
}

pub fn grammar_json(note: &str, device: &str) -> String {
    let mut languages = note_language::declared(note);
    if languages.is_empty() {
        languages.push(device.to_owned());
    }
    if !note_language::includes_english(&languages) {
        return "[]".into();
    }
    let mut units = Units::new(note);
    let slips: Vec<_> =
        proofread::slips(note).into_iter().map(|slip| json!([units.at(slip.range.start), units.at(slip.range.end), slip.fix])).collect();
    json!(slips).to_string()
}

/// A move's links over many notes: the files before it, and the paths moved.
/// `relink` reads it, from any thread, until `relinkerFree`.
pub struct Moving {
    // Borrows the strings below, so it is declared, and dropped, first.
    pub relinker: relink::Relinker<'static>,
    _paths: Box<str>,
    _from: Box<str>,
    _to: Box<str>,
}

impl Moving {
    pub fn new(paths: String, from: String, to: String) -> Self {
        let (paths, from, to) = (paths.into_boxed_str(), from.into_boxed_str(), to.into_boxed_str());
        // SAFETY: the boxed text never moves or changes, and outlives the
        // relinker, which is dropped before it.
        let lasting = |text: &str| unsafe { &*(text as *const str) };
        let relinker = relink::Relinker::new(relink::Moved { from: lasting(&from), to: lasting(&to) }, list(lasting(&paths)));
        Moving { relinker, _paths: paths, _from: from, _to: to }
    }
}
