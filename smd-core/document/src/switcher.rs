//! The quick switcher's ranking (Ctrl/Cmd+P), shared by the desktop apps:
//! jump to any note by name, as the Qt edition's. Candidates are the open
//! tabs, recent notes and every note under the workspace folder; ranking
//! follows Qt's `rank_quick_switcher_items` (exact name, prefix, word
//! start, substring, folder, then fuzzy letters); `>` lists commands.
//! Also the closed-tab stack behind "Reopen closed tab".

use std::path::{Path, PathBuf};

pub const MAX_RESULTS: usize = 100;
const MAX_WALK: usize = 20_000;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub name: String,
    /// Folder shown beside the name: relative to the workspace, else `~/…`.
    pub parent: String,
    pub open: bool,
    pub active: bool,
    pub recent: Option<usize>,
    pub depth: usize,
    /// A command row (type `>`): the detailed action it activates.
    pub action: Option<String>,
    /// The command's shortcut, shown where a note shows its folder.
    pub hint: String,
}

impl Candidate {
    pub fn new(path: PathBuf, root: Option<&Path>) -> Self {
        let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let folder = path.parent().unwrap_or(Path::new(""));
        let (parent, depth) = match root.and_then(|root| folder.strip_prefix(root).ok()) {
            Some(relative) => (relative.to_string_lossy().into_owned(), relative.components().count()),
            None => {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let shown = match folder.strip_prefix(&home).ok().filter(|_| !home.as_os_str().is_empty()) {
                    Some(inside) => format!("~/{}", inside.display()),
                    None => folder.display().to_string(),
                };
                (shown.trim_end_matches('/').to_owned(), 64)
            }
        };
        Self { path, name, parent, open: false, active: false, recent: None, depth, action: None, hint: String::new() }
    }

    /// A command for the `>` list: an existing action under its menu label.
    pub fn command(label: &str, action: &str, hint: String) -> Self {
        Self {
            path: PathBuf::new(),
            name: label.to_owned(),
            parent: String::new(),
            open: false,
            active: false,
            recent: None,
            depth: 0,
            action: Some(action.to_owned()),
            hint,
        }
    }

    fn stem(&self) -> &str {
        self.name.rsplit_once('.').map_or(self.name.as_str(), |(stem, _)| stem)
    }
}

fn boundary(text: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let (previous, current) = (text[index - 1], text[index]);
    " /\\-_.".contains(previous) || !previous.is_alphanumeric() || (previous.is_lowercase() && current.is_uppercase())
}

/// Fuzzy letters in order: Qt's `_subsequence_score`, plus the positions.
fn subsequence(needle: &[char], raw: &[char], folded: &[char]) -> Option<(i64, Vec<usize>)> {
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    if needle.len() > folded.len() {
        return None;
    }
    let mut positions = Vec::with_capacity(needle.len());
    let mut cursor = 0;
    for &letter in needle {
        let at = folded[cursor..].iter().position(|&c| c == letter)? + cursor;
        positions.push(at);
        cursor = at + 1;
    }
    let mut score = 120i64;
    for (index, &at) in positions.iter().enumerate() {
        if index > 0 && at == positions[index - 1] + 1 {
            score += 24;
        }
        if at < raw.len() && boundary(raw, at) {
            score += 18;
        }
    }
    let span = (positions[positions.len() - 1] - positions[0] + 1) as i64;
    score -= (span - needle.len() as i64).max(0) * 3;
    score -= positions[0] as i64 * 2;
    Some((score, positions))
}

fn fold(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// One query word's score and the name letters it matched.
fn score_token(token: &str, item: &Candidate) -> Option<(i64, Vec<usize>)> {
    let token_chars: Vec<char> = token.chars().collect();
    let name_raw: Vec<char> = item.name.chars().collect();
    let name = fold(&item.name);
    let name_text: String = name.iter().collect();
    let stem = item.stem().to_lowercase();
    let parent = item.parent.to_lowercase();
    let combined_raw = if item.parent.is_empty() { item.name.clone() } else { format!("{}/{}", item.parent, item.name) };
    let combined = combined_raw.to_lowercase();
    let range = |start: usize| (start..start + token_chars.len()).collect::<Vec<_>>();
    let char_index = |text: &str, byte: usize| text[..byte].chars().count();
    if token.contains('/') {
        if combined == token || combined.ends_with(&format!("/{token}")) {
            return Some((950, Vec::new()));
        }
        if let Some(byte) = combined.find(token) {
            let bonus = if byte == 0 || combined.as_bytes()[byte - 1] == b'/' { 80 } else { 0 };
            return Some((760 + bonus - (char_index(&combined, byte) as i64).min(60), Vec::new()));
        }
        let raw: Vec<char> = combined_raw.chars().collect();
        return subsequence(&token_chars, &raw, &fold(&combined_raw)).map(|(score, _)| (320 + score, Vec::new()));
    }
    if name_text == token {
        return Some((1050, range(0)));
    }
    if stem == token {
        return Some((1020, range(0)));
    }
    if name_text.starts_with(token) {
        return Some((900 - ((name.len() - token_chars.len()) as i64).min(40), range(0)));
    }
    if let Some(byte) = name_text.find(token) {
        let at = char_index(&name_text, byte);
        let score = if at < name_raw.len() && boundary(&name_raw, at) { 830 - (at as i64).min(40) } else { 740 - (at as i64).min(50) };
        return Some((score, range(at)));
    }
    if !parent.is_empty() {
        if parent == token || parent.ends_with(&format!("/{token}")) {
            return Some((660, Vec::new()));
        }
        if let Some(byte) = parent.find(token) {
            let start = byte == 0 || " /_-.".contains(parent[..byte].chars().last().unwrap_or(' '));
            let at = char_index(&parent, byte) as i64;
            return Some((if start { 620 } else { 560 } - at.min(40), Vec::new()));
        }
    }
    if let Some((score, positions)) = subsequence(&token_chars, &name_raw, &name) {
        return Some((400 + score, positions));
    }
    let raw: Vec<char> = combined_raw.chars().collect();
    subsequence(&token_chars, &raw, &fold(&combined_raw)).map(|(score, _)| (240 + score, Vec::new()))
}

/// Ranked candidate indices with the matched letters of each name.
pub fn rank(items: &[Candidate], query: &str) -> Vec<(usize, Vec<usize>)> {
    // `>` lists commands, as in other editors' palettes; otherwise notes.
    let (commands, query) = match query.trim_start().strip_prefix('>') {
        Some(rest) => (true, rest),
        None => (false, query),
    };
    let cleaned = query.replace('\\', "/");
    let cleaned = cleaned.trim();
    if commands {
        let listed = (0..items.len()).filter(|&i| items[i].action.is_some());
        if cleaned.is_empty() {
            return listed.map(|i| (i, Vec::new())).collect();
        }
        let mut scored: Vec<_> = listed
            .filter_map(|i| match_name(&items[i].name, cleaned).map(|(score, letters)| (-score, i, letters)))
            .collect();
        scored.sort_by_key(|(score, i, _)| (*score, *i));
        return scored.into_iter().take(MAX_RESULTS).map(|(_, i, letters)| (i, letters)).collect();
    }
    if cleaned.is_empty() {
        let mut order: Vec<usize> = (0..items.len()).filter(|&i| items[i].action.is_none()).collect();
        order.sort_by_key(|&i| {
            let item = &items[i];
            (
                if item.open { 0 } else if item.recent.is_some() { 1 } else { 2 },
                item.recent.unwrap_or(usize::MAX),
                item.depth,
                item.name.to_lowercase(),
            )
        });
        return order.into_iter().take(MAX_RESULTS).map(|i| (i, Vec::new())).collect();
    }
    let tokens: Vec<String> = cleaned.split_whitespace().map(str::to_lowercase).collect();
    let whole = cleaned.to_lowercase();
    let mut scored = Vec::new();
    'items: for (index, item) in items.iter().enumerate() {
        if item.action.is_some() {
            continue;
        }
        let mut total = 0;
        let mut letters = Vec::new();
        for token in &tokens {
            let Some((score, positions)) = score_token(token, item) else { continue 'items };
            total += score;
            letters.extend(positions);
        }
        if tokens.len() > 1 {
            let name = item.name.to_lowercase();
            let stem = item.stem().to_lowercase();
            total += if name == whole || stem == whole {
                400
            } else if name.starts_with(&whole) {
                250
            } else if name.contains(&whole) {
                160
            } else {
                0
            };
        }
        total += if item.open { 20 } else if item.recent.is_some() { 12 } else { 0 };
        letters.sort_unstable();
        letters.dedup();
        scored.push(((-total, item.name.chars().count(), item.depth, item.name.to_lowercase()), index, letters));
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0));
    scored.into_iter().take(MAX_RESULTS).map(|(_, index, letters)| (index, letters)).collect()
}

/// Every note under `root` (`is_note` says which files), skipping hidden
/// and build folders; `visit` sees each folder; at most 20,000 entries.
pub fn walk_with(root: &Path, is_note: impl Fn(&Path) -> bool, mut visit: impl FnMut(&Path)) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(folder) = pending.pop() {
        visit(&folder);
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_WALK {
                return found;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || matches!(name.as_ref(), "node_modules" | "target" | "__pycache__") {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && is_note(&path) {
                found.push(path);
            }
        }
    }
    found
}

/// Fuzzy match of every query word against one name, for the folder
/// filter: the score and the matched letters, or None.
pub fn match_name(name: &str, query: &str) -> Option<(i64, Vec<usize>)> {
    let raw: Vec<char> = name.chars().collect();
    let folded = fold(name);
    let mut total = 0;
    let mut letters = Vec::new();
    for token in query.split_whitespace() {
        let needle = fold(token);
        let (score, positions) = subsequence(&needle, &raw, &folded)?;
        total += score;
        letters.extend(positions);
    }
    Some((total, letters))
}

/// Recently closed notes, newest last, at most 20 (Qt's "Reopen closed
/// tab"): a note closed twice is listed once.
#[derive(Default, Debug)]
pub struct ClosedTabs {
    paths: Vec<PathBuf>,
}

impl ClosedTabs {
    pub fn push(&mut self, path: PathBuf) {
        self.paths.retain(|known| known != &path);
        self.paths.push(path);
        let excess = self.paths.len().saturating_sub(20);
        self.paths.drain(..excess);
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The most recently closed note that `exists` still says is there.
    pub fn pop(&mut self, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        while let Some(path) = self.paths.pop() {
            if exists(&path) {
                return Some(path);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> Candidate {
        Candidate::new(PathBuf::from(path), Some(Path::new("/w")))
    }

    #[test]
    fn ranks_like_qt_and_marks_matched_letters() {
        let items = vec![
            item("/w/Sem 3/IML/IML Revision (L17-34).smd"),
            item("/w/ECE/ECE.md"),
            item("/w/Downloads/DC.md"),
            item("/w/notes/Machine learning.md"),
        ];
        let names = |query: &str| rank(&items, query).into_iter().map(|(i, _)| items[i].name.clone()).collect::<Vec<_>>();
        assert_eq!(names("ece")[0], "ECE.md");
        assert_eq!(names("iml rev")[0], "IML Revision (L17-34).smd");
        // Fuzzy letters in order, word starts preferred.
        assert_eq!(names("mlrn")[0], "Machine learning.md");
        // Folder words find notes too.
        assert_eq!(names("downloads")[0], "DC.md");
        assert!(names("zzz").is_empty());
        let (_, letters) = &rank(&items, "dc")[0];
        assert_eq!(letters, &vec![0, 1]);
    }

    #[test]
    fn a_leading_angle_bracket_lists_commands_only() {
        let mut items = vec![item("/w/Export notes.md")];
        items.push(Candidate::command("Export PDF…", "note.export-pdf", String::new()));
        items.push(Candidate::command("Review LaTeX repairs", "note.latex-repair", String::new()));
        let names = |query: &str| rank(&items, query).into_iter().map(|(i, _)| items[i].name.clone()).collect::<Vec<_>>();
        assert_eq!(names("export"), vec!["Export notes.md"]);
        assert_eq!(names(">"), vec!["Export PDF…", "Review LaTeX repairs"]);
        assert_eq!(names("> latex"), vec!["Review LaTeX repairs"]);
        assert_eq!(names(">pdf"), vec!["Export PDF…"]);
        assert_eq!(names(""), vec!["Export notes.md"]);
    }

    #[test]
    fn empty_query_puts_open_then_recent_first() {
        let mut items = vec![item("/w/a.md"), item("/w/b.md"), item("/w/c.md")];
        items[2].open = true;
        items[1].recent = Some(0);
        let order: Vec<_> = rank(&items, "").into_iter().map(|(i, _)| i).collect();
        assert_eq!(order, vec![2, 1, 0]);
    }

    #[test]
    fn closed_tabs_reopen_newest_first_once_each() {
        let mut closed = ClosedTabs::default();
        assert!(closed.is_empty());
        for name in ["/w/a.md", "/w/b.md", "/w/a.md", "/w/gone.md"] {
            closed.push(PathBuf::from(name));
        }
        let exists = |path: &Path| !path.ends_with("gone.md");
        assert_eq!(closed.pop(exists), Some(PathBuf::from("/w/a.md")));
        assert_eq!(closed.pop(exists), Some(PathBuf::from("/w/b.md")));
        assert_eq!(closed.pop(exists), None);
        for index in 0..30 {
            closed.push(PathBuf::from(format!("/w/{index}.md")));
        }
        assert_eq!(closed.paths.len(), 20);
        assert_eq!(closed.pop(|_| true), Some(PathBuf::from("/w/29.md")));
    }
}
