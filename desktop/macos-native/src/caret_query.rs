//! What the `/` and `[[` caret menus show for the text typed after them:
//! GTK's rules (`editing.rs` `fill_menu`), platform-free so they are tested
//! on the host.

use smd_document::editing as edit;

/// GTK's `/` list (`editing.rs` `SLASH`), without its file picker.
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

/// Whether text typed after `/` can still name an entry (GTK closes the
/// menu on a space or a new line).
pub fn slash_query_ok(query: &str) -> bool {
    query.chars().count() <= 24 && !query.contains(|c: char| c.is_whitespace() || c == '/')
}

/// Whether text typed after `[[` can still name a note.
pub fn wiki_query_ok(query: &str) -> bool {
    query.chars().count() <= 80 && !query.contains(['\n', '\r', '[', ']'])
}

/// The `/` entries for `query`, best first (all of them, in order, before
/// anything is typed): GTK's fuzzy ranking over each entry's English and
/// translated name.
pub fn slash_matches(query: &str, translate: impl Fn(&str) -> String) -> Vec<usize> {
    if query.is_empty() {
        return (0..SLASH.len()).collect();
    }
    let mut rows: Vec<_> = SLASH
        .iter()
        .enumerate()
        .filter_map(|(index, (label, _))| {
            let score = edit::fuzzy_score(query, label).max(edit::fuzzy_score(query, &translate(label)))?;
            Some((std::cmp::Reverse(score), index))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, index)| index).collect()
}

/// The notes for `query`, best then shortest first, at most 40.
pub fn wiki_matches(query: &str, notes: &[String]) -> Vec<usize> {
    let mut rows: Vec<_> = notes
        .iter()
        .enumerate()
        .filter_map(|(index, name)| Some((std::cmp::Reverse(edit::fuzzy_score(query, name)?), name.len(), index)))
        .collect();
    if !query.is_empty() {
        rows.sort();
    }
    rows.into_iter().take(40).map(|(_, _, index)| index).collect()
}

/// `template` split at its caret mark: the text before and after it.
pub fn split_template(template: &str) -> (&str, &str) {
    template.split_once('‸').unwrap_or((template, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english(text: &str) -> String {
        text.to_owned()
    }

    fn label(index: usize) -> &'static str {
        SLASH[index].0
    }

    #[test]
    fn typing_after_slash_filters_and_ranks() {
        assert_eq!(slash_matches("", english).len(), SLASH.len());
        assert_eq!(label(slash_matches("", english)[0]), "Heading 1");
        assert_eq!(label(slash_matches("Task", english)[0]), "Task");
        assert_eq!(label(slash_matches("task", english)[0]), "Task");
        assert_eq!(label(slash_matches("tab", english)[0]), "Table");
        assert_eq!(label(slash_matches("h2", english)[0]), "Heading 2");
        assert_eq!(label(slash_matches("code", english)[0]), "Code block");
        assert!(slash_matches("zzz", english).is_empty());
    }

    #[test]
    fn translated_names_match_too() {
        let german = |text: &str| if text == "Task" { "Aufgabe".to_owned() } else { text.to_owned() };
        assert_eq!(label(slash_matches("aufg", german)[0]), "Task");
        assert_eq!(label(slash_matches("task", german)[0]), "Task");
    }

    #[test]
    fn a_space_or_new_line_ends_the_slash_query() {
        assert!(slash_query_ok(""));
        assert!(slash_query_ok("Task"));
        assert!(!slash_query_ok("Task "));
        assert!(!slash_query_ok("a\nb"));
        assert!(!slash_query_ok("usr/bin"));
        assert!(wiki_query_ok("Waves and optics"));
        assert!(!wiki_query_ok("Waves]]"));
    }

    #[test]
    fn notes_rank_by_match_then_length() {
        let notes: Vec<String> = ["Oscillators", "Waves", "Wave optics", "Physics"].iter().map(|s| s.to_string()).collect();
        assert_eq!(wiki_matches("", &notes), vec![0, 1, 2, 3]);
        assert_eq!(wiki_matches("wave", &notes), vec![1, 2]);
        assert_eq!(wiki_matches("opt", &notes)[0], 2);
    }

    #[test]
    fn templates_split_at_the_caret() {
        assert_eq!(split_template("- [ ] ‸"), ("- [ ] ", ""));
        assert_eq!(split_template("```\n‸\n```"), ("```\n", "\n```"));
    }
}
