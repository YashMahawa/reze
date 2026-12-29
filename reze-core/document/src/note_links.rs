//! Which note a link means, over a list of the workspace's files.
//!
//! Paths are workspace-relative with `/` separators. A path link is looked
//! up as written, then ignoring case, then with each note extension. A
//! `[[name]]` finds the note beside the linking one, then any note of that
//! name, best match first; when none has it, case, spaces, dashes and
//! underscores are folded (`[[my-note]]` finds "My Note.md").

use std::collections::HashMap;

/// Note extensions in the order a link without one tries them.
pub const NOTE_EXTENSIONS: [&str; 6] = ["md", "reze", "smd", "fmd", "markdown", "txt"];

/// The name and lower-case extension of a file name (`.hidden` has none).
fn split(name: &str) -> (&str, String) {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => (stem, extension.to_lowercase()),
        _ => (name, String::new()),
    }
}

pub fn is_note(path: &str) -> bool {
    let (_, extension) = split(file_name(path));
    NOTE_EXTENSIONS.contains(&extension.as_str())
}

pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

struct Entry {
    path: String,
    /// Where it was in the list given.
    place: usize,
    lower: String,
    /// Where the extension's dot is in `path`, and in `lower`.
    stem: usize,
    lower_stem: usize,
    extension: usize,
}

impl Entry {
    fn stem(&self) -> &str {
        file_name(&self.path[..self.stem])
    }
}

/// The notes among a workspace's files, ready for looking links up.
pub struct Index {
    entries: Vec<Entry>,
    exact: HashMap<String, usize>,
    lower: HashMap<String, usize>,
    /// By lower-case name without extension, with it, and folded.
    stems: HashMap<String, Vec<usize>>,
    names: HashMap<String, Vec<usize>>,
    folded: HashMap<String, Vec<usize>>,
}

impl Index {
    /// Files that are not notes are left out.
    pub fn new<'a>(files: impl IntoIterator<Item = &'a str>) -> Self {
        let mut index = Index {
            entries: Vec::new(),
            exact: HashMap::new(),
            lower: HashMap::new(),
            stems: HashMap::new(),
            names: HashMap::new(),
            folded: HashMap::new(),
        };
        for (place, path) in files.into_iter().enumerate().filter(|(_, path)| is_note(path)) {
            let at = index.entries.len();
            let lower = path.to_lowercase();
            let (stem, extension) = split(file_name(path));
            let cut = path.len() - (file_name(path).len() - stem.len());
            let entry = Entry {
                stem: cut,
                lower_stem: lower.rfind('.').unwrap_or(lower.len()),
                extension: NOTE_EXTENSIONS.iter().position(|known| *known == extension).unwrap_or(NOTE_EXTENSIONS.len()),
                path: path.to_owned(),
                place,
                lower,
            };
            index.exact.entry(entry.path.clone()).or_insert(at);
            index.lower.entry(entry.lower.clone()).or_insert(at);
            index.stems.entry(entry.stem().to_lowercase()).or_default().push(at);
            index.names.entry(file_name(&entry.lower).to_owned()).or_default().push(at);
            index.folded.entry(crate::editing::note_key(entry.stem())).or_default().push(at);
            index.entries.push(entry);
        }
        index
    }

    pub fn path(&self, at: usize) -> &str {
        &self.entries[at].path
    }

    /// Where the note was in the list the index was made from.
    pub fn place(&self, at: usize) -> usize {
        self.entries[at].place
    }

    /// The note at `path`, trying the note extensions when it has none.
    pub fn at(&self, path: &str, any_case: bool) -> Option<usize> {
        let find = |path: &str| {
            self.exact.get(path).or_else(|| if any_case { self.lower.get(&path.to_lowercase()) } else { None }).copied()
        };
        find(path).or_else(|| {
            if is_note(path) {
                return None;
            }
            NOTE_EXTENSIONS.iter().find_map(|extension| find(&format!("{path}.{extension}")))
        })
    }

    /// The notes `[[query]]` may mean from a note in `folder` (`None` when
    /// the linking note has no place in the workspace), best first.
    pub fn named(&self, query: &str, folder: Option<&str>) -> Vec<usize> {
        let mut found: Vec<usize> = Vec::new();
        let add = |found: &mut Vec<usize>, at: usize| {
            if !found.contains(&at) {
                found.push(at);
            }
        };
        if let Some(folder) = folder {
            let beside = if folder.is_empty() { query.to_owned() } else { format!("{folder}/{query}") };
            if let Some(at) = self.at(&beside, false) {
                add(&mut found, at);
            }
        }
        let lower = query.to_lowercase();
        let known = is_note(query);
        let nested = query.contains('/');
        if nested {
            if let Some(at) = self.at(query, false) {
                add(&mut found, at);
            }
        }
        let name = file_name(&lower);
        let none = Vec::new();
        let ends = |path: &str, wanted: &str| path == wanted || path.strip_suffix(wanted).is_some_and(|rest| rest.ends_with('/'));
        let named = self.names.get(name).unwrap_or(&none);
        let stemmed = if known { &none } else { self.stems.get(name).unwrap_or(&none) };
        let mut matches: Vec<usize> = if nested {
            named
                .iter()
                .filter(|_| known)
                .copied()
                .filter(|&at| ends(&self.entries[at].lower, &lower))
                .chain(stemmed.iter().copied().filter(|&at| ends(&self.entries[at].lower[..self.entries[at].lower_stem], &lower)))
                .collect()
        } else {
            named.iter().chain(stemmed).copied().collect()
        };
        let exact = |entry: &Entry| match (nested, known) {
            (true, true) => ends(&entry.path, query),
            (true, false) => ends(&entry.path[..entry.stem], query),
            (false, true) => file_name(&entry.path) == query,
            (false, false) => entry.stem() == query,
        };
        self.rank(&mut matches, folder, exact);
        for at in matches {
            add(&mut found, at);
        }
        if found.is_empty() && !known {
            let folders = parent(&lower);
            let key = crate::editing::note_key(name);
            let mut close: Vec<usize> = self
                .folded
                .get(&key)
                .filter(|_| !key.is_empty())
                .unwrap_or(&none)
                .iter()
                .copied()
                .filter(|&at| folders.is_empty() || ends(parent(&self.entries[at].lower), folders))
                .collect();
            self.rank(&mut close, folder, |_| false);
            found = close;
        }
        found
    }

    /// Exact case first, then beside the linking note, then the shallowest,
    /// the extension order and the alphabet.
    fn rank(&self, matches: &mut [usize], folder: Option<&str>, exact: impl Fn(&Entry) -> bool) {
        let folder = folder.map(str::to_lowercase);
        matches.sort_by_cached_key(|&at| {
            let entry = &self.entries[at];
            (
                !exact(entry),
                folder.as_deref() != Some(parent(&entry.lower)),
                entry.path.matches('/').count(),
                entry.extension,
                entry.lower.clone(),
                entry.path.clone(),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(files: &[&str], query: &str, folder: Option<&str>) -> Vec<String> {
        let index = Index::new(files.iter().copied());
        index.named(query, folder).into_iter().map(|at| index.path(at).to_owned()).collect()
    }

    #[test]
    fn names_rank_by_case_place_and_depth() {
        let files = ["Archive/Topic.md", "Specs/Deep/topic.md", "Specs/Sibling.smd", "Archive/Sibling.md", "Index.md"];
        assert_eq!(named(&files, "Topic", Some("Specs/Deep")), ["Archive/Topic.md", "Specs/Deep/topic.md"]);
        assert_eq!(named(&files, "Sibling", Some("specs"))[0], "Specs/Sibling.smd");
        assert_eq!(named(&files, "Sibling", None)[0], "Archive/Sibling.md");
        assert_eq!(named(&files, "deep/TOPIC", None), ["Specs/Deep/topic.md"]);
        assert!(named(&files, "opic", None).is_empty());
        assert!(named(&files, "eep/topic", None).is_empty());
    }

    #[test]
    fn dashes_spaces_and_underscores_fold_only_when_nothing_else_fits() {
        let files = ["a/My Note.md", "b/my-note.md", "b/week_2/Plan B.md"];
        assert_eq!(named(&files, "my_note", None), ["a/My Note.md", "b/my-note.md"]);
        assert_eq!(named(&files, "my-note", None), ["b/my-note.md"]);
        assert_eq!(named(&files, "week_2/plan-b", None), ["b/week_2/Plan B.md"]);
        assert!(named(&files, "my_note.md", None).is_empty());
        assert!(named(&files, "--", None).is_empty());
    }

    #[test]
    fn paths_try_case_then_extensions() {
        let index = Index::new(["A/Note.md", "A/v1.2.txt", "pic.png"]);
        assert_eq!(index.at("A/Note", false).map(|at| index.path(at)), Some("A/Note.md"));
        assert_eq!(index.at("a/note.MD", true).map(|at| index.path(at)), Some("A/Note.md"));
        assert_eq!(index.at("a/note", false), None);
        assert_eq!(index.at("A/v1.2", false).map(|at| index.path(at)), Some("A/v1.2.txt"));
        assert_eq!(index.at("pic.png", true), None);
    }
}
