//! The `[[` note-link menu's rows, as GTK's (`linux-gtk/src/editing.rs`:
//! `MenuKind::Wiki`, `load_notes`, `link_name`, `headings_of`,
//! `fill_menu`, `accept`): the workspace's notes matching the typed words
//! fuzzily, each named as `[[…]]` names it, with its folder; after `#`,
//! the headings of the note named before it (this note's own for a bare
//! `[[#`); and a "Create note “name”" row last when no note has that name.
//! The menu itself (keys, look, inserting) is `slash_menu.rs`'s.
//!
//! The workspace is walked off the UI thread when the menu opens; the last
//! walk is kept meanwhile, so only the first one shows "Finding notes…".

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Context, Task};
use reze_document::editing::{fuzzy_score, note_key};

use crate::note_view::{NoteEvent, NoteView};
use crate::slash_menu::{Choice, Row};

/// What the `[[` menu knows of the workspace.
#[derive(Default)]
pub struct WikiState {
    /// Notes, as paths relative to the workspace with `/` between folders,
    /// from the last walk; `None` before the first one ends.
    notes: Option<Rc<Vec<String>>>,
    /// The walk running.
    walking: Option<Task<()>>,
    /// The last note whose headings were read: its name and headings.
    headings: Option<(String, Rc<Vec<String>>)>,
}

/// How a note is named in `[[…]]`: its file name without `.md`, or its
/// path (without `.md`) when another note shares the name (GTK's
/// `link_name`).
pub fn link_name(path: &str, all: &[String]) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let key = note_key(file);
    if all.iter().filter(|other| note_key(other) == key).count() > 1 {
        path.strip_suffix(".md").unwrap_or(path).to_owned()
    } else {
        file.strip_suffix(".md").unwrap_or(file).to_owned()
    }
}

/// Rows sorted as GTK's: best score first, then the shorter title; the
/// "Create note" row (scored lowest) stays last. At most 40.
fn ranked(mut rows: Vec<(i64, Row)>) -> Vec<Row> {
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.len().cmp(&b.1.title.len())));
    rows.into_iter().map(|(_, row)| row).take(40).collect()
}

/// The notes matching `query`, `own` (this note, relative) left out; with
/// `can_create`, a row to create `query` as a note when no note has that
/// name and the walk has ended (`loading` false).
pub fn note_rows(query: &str, notes: &[String], own: Option<&str>, loading: bool, can_create: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let typed = query.trim();
    if !typed.is_empty() && !loading && can_create && !notes.iter().any(|path| note_key(path) == note_key(typed)) {
        let title = crate::i18n::trf("Create note “{name}”", &[("name", typed)]);
        rows.push((i64::MIN, Row { title, detail: String::new(), choice: Choice::Create(typed.to_owned()) }));
    }
    for path in notes {
        if own == Some(path.as_str()) {
            continue;
        }
        let name = link_name(path, notes);
        if let Some(score) = fuzzy_score(query, &name) {
            let folder = path.rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_owned());
            rows.push((score, Row { title: name.clone(), detail: folder, choice: Choice::Note(name) }));
        }
    }
    ranked(rows)
}

/// The headings of note `note` matching `query` (typed after its `#`).
pub fn heading_rows(note: &str, query: &str, headings: &[String]) -> Vec<Row> {
    let rows = headings
        .iter()
        .filter_map(|title| {
            let score = fuzzy_score(query, title)?;
            Some((score, Row { title: title.clone(), detail: String::new(), choice: Choice::Note(format!("{note}#{title}")) }))
        })
        .collect();
    ranked(rows)
}

/// The note (relative path) a link names: by its link name, else by name
/// as links compare names.
pub fn find_note<'a>(note: &str, notes: &'a [String]) -> Option<&'a String> {
    notes.iter().find(|path| link_name(path, notes) == note || note_key(path) == note_key(note))
}

/// What the menu says with no rows.
pub fn empty_text(query: &str, loading: bool) -> &'static str {
    if loading {
        "Finding notes…"
    } else if query.contains('#') {
        "No matching headings"
    } else {
        "No matching notes. Finish typing to link a new note."
    }
}

/// A note's headings, as their text reads (GTK's `headings_of`).
pub fn headings_in(markdown: &str) -> Vec<String> {
    reze_document::rich_presentation(markdown)
        .into_iter()
        .filter(|block| block.heading_source.is_some())
        .map(|block| block.runs.iter().map(|run| run.text.as_str()).collect::<String>())
        .collect()
}

/// The headings of the note file at `path`; none when it can't be read.
fn headings_of(path: &Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match reze_portable::Note::decode(bytes, extension) {
        Ok(reze_portable::Note::Markdown { text, .. }) => headings_in(&text),
        Ok(reze_portable::Note::Portable { document, .. }) => headings_in(&document.markdown),
        Err(_) => Vec::new(),
    }
}

/// `path` relative to `root`, with `/` between folders.
fn relative(path: &Path, root: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?;
    Some(inside.to_string_lossy().replace('\\', "/"))
}

impl NoteView {
    /// Where `[[` looks for notes: the window's folder, else this note's.
    fn wiki_root(&self) -> Option<PathBuf> {
        self.workspace_root.clone().or_else(|| self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf))
    }

    /// Walk the workspace for notes off the UI thread, unless a walk is
    /// running; the open menu's rows follow when it ends.
    pub(crate) fn load_wiki_notes(&mut self, cx: &mut Context<Self>) {
        if self.caret_menus.wiki.walking.is_some() {
            return;
        }
        let Some(root) = self.wiki_root() else {
            self.caret_menus.wiki.notes.get_or_insert_with(Default::default);
            return;
        };
        self.caret_menus.wiki.walking = Some(cx.spawn(async move |this, cx| {
            let notes = cx
                .background_executor()
                .spawn(async move {
                    let mut notes: Vec<String> = reze_document::switcher::walk_with(&root, crate::switcher::is_note, |_| {})
                        .iter()
                        .filter_map(|path| relative(path, &root))
                        .collect();
                    notes.sort();
                    notes
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let wiki = &mut view.caret_menus.wiki;
                wiki.walking = None;
                wiki.notes = Some(Rc::new(notes));
                // Rebuild the open menu's rows with them.
                if let Some(menu) = view.caret_menus.open.as_mut() {
                    menu.invalidate();
                }
                cx.notify();
            });
        }));
    }

    /// The `[[` menu's rows for `query`, and what it says with none.
    pub(crate) fn wiki_rows(&mut self, query: &str) -> (Vec<Row>, &'static str) {
        let loading = self.caret_menus.wiki.notes.is_none();
        let notes = self.caret_menus.wiki.notes.clone().unwrap_or_default();
        let root = self.wiki_root();
        let rows = if let Some((note, heading)) = query.split_once('#') {
            let headings = self.wiki_headings(note, &notes, root.as_deref());
            heading_rows(note, heading, &headings)
        } else {
            let own = self.path.as_deref().zip(root.as_deref()).and_then(|(own, root)| relative(own, root));
            let can_create = self.path.as_deref().is_some_and(|own| crate::links::new_note_path(own, query.trim()).is_some());
            note_rows(query, &notes, own.as_deref(), loading, can_create)
        };
        (rows, empty_text(query, loading))
    }

    /// The headings of the note `note` names (this one's own when it is
    /// empty), read once per name while the menu is used.
    fn wiki_headings(&mut self, note: &str, notes: &[String], root: Option<&Path>) -> Rc<Vec<String>> {
        if note.is_empty() {
            return Rc::new(headings_in(&self.text));
        }
        if let Some((name, headings)) = &self.caret_menus.wiki.headings {
            if name == note {
                return headings.clone();
            }
        }
        let path = find_note(note, notes).zip(root).map(|(path, root)| root.join(path));
        let headings = Rc::new(path.map(|path| headings_of(&path)).unwrap_or_default());
        self.caret_menus.wiki.headings = Some((note.to_owned(), headings.clone()));
        headings
    }

    /// Make the note a "Create note" row links, beside this one, and say so
    /// (GTK's `Choice::Create`); the next walk lists it.
    pub(crate) fn create_linked_note(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(path) = self.path.as_deref().and_then(|own| crate::links::new_note_path(own, name)) else { return };
        let message = match crate::links::create_note(&path) {
            Ok(()) => {
                let file = path.file_name().map(|file| file.to_string_lossy().into_owned()).unwrap_or_default();
                crate::i18n::trf("Created {name}", &[("name", file.as_str())])
            }
            Err(error) => crate::i18n::trf("Could not create the note. {error}", &[("error", error.to_string().as_str())]),
        };
        self.caret_menus.wiki.headings = None;
        cx.emit(NoteEvent::Notify(message, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| path.to_string()).collect()
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn notes_are_named_as_links_name_them() {
        let all = notes(&["Plans.md", "work/Ideas.md", "home/Ideas.md", "Diary.reze"]);
        assert_eq!(link_name("Plans.md", &all), "Plans");
        assert_eq!(link_name("Diary.reze", &all), "Diary.reze", "only .md is dropped, as GTK");
        // Two notes called Ideas: each by its path.
        assert_eq!(link_name("work/Ideas.md", &all), "work/Ideas");
        assert_eq!(link_name("home/Ideas.md", &all), "home/Ideas");
    }

    #[test]
    fn notes_filter_fuzzily_with_their_folder() {
        let all = notes(&["Plans.md", "work/Project plan.md", "Diary.md", "Me.md"]);
        let rows = note_rows("plan", &all, Some("Me.md"), false, false);
        assert_eq!(titles(&rows), ["Plans", "Project plan"]);
        assert_eq!(rows[1].detail, "work");
        assert_eq!(rows[0].choice, Choice::Note("Plans".into()));
        // Nothing typed: every note but this one, shorter names first on ties.
        let rows = note_rows("", &all, Some("Me.md"), false, true);
        assert_eq!(rows.len(), 3);
        assert!(!titles(&rows).contains(&"Me"));
    }

    #[test]
    fn a_missing_note_can_be_created_from_the_menu() {
        let all = notes(&["Plans.md"]);
        let rows = note_rows("Road map", &all, None, false, true);
        assert_eq!(rows.last().unwrap().choice, Choice::Create("Road map".into()));
        assert_eq!(rows.last().unwrap().title, "Create note “Road map”");
        // Not when a note has that name (as links compare names), while the
        // walk runs, or when it can't be made.
        assert!(note_rows("plans", &all, None, false, true).iter().all(|row| !matches!(row.choice, Choice::Create(_))));
        assert!(note_rows("Road map", &all, None, true, true).is_empty());
        assert!(note_rows("Road map", &all, None, false, false).is_empty());
        assert!(note_rows("  ", &all, None, false, true).iter().all(|row| !matches!(row.choice, Choice::Create(_))));
        // It stays last below matches.
        let rows = note_rows("Pla", &all, None, false, true);
        assert_eq!(titles(&rows), ["Plans", "Create note “Pla”"]);
    }

    #[test]
    fn headings_complete_after_a_hash() {
        let markdown = "# Plans\n\nIntro\n\n## Goals for **2027**\n\ntext\n\n### Risks\n";
        let headings = headings_in(markdown);
        assert_eq!(headings, ["Plans", "Goals for 2027", "Risks"]);
        let rows = heading_rows("Plans", "go", &headings);
        assert_eq!(titles(&rows), ["Goals for 2027"]);
        assert_eq!(rows[0].choice, Choice::Note("Plans#Goals for 2027".into()));
        assert_eq!(heading_rows("", "", &headings).len(), 3);
        let all = notes(&["work/Plans.md", "Diary.md"]);
        assert_eq!(find_note("Plans", &all).map(String::as_str), Some("work/Plans.md"));
        assert_eq!(find_note("plans", &all).map(String::as_str), Some("work/Plans.md"), "names compare as links do");
        assert_eq!(find_note("Nope", &all), None);
    }

    #[test]
    fn the_empty_menu_says_why() {
        assert_eq!(empty_text("pla", true), "Finding notes…");
        assert_eq!(empty_text("Plans#zz", false), "No matching headings");
        assert_eq!(empty_text("zzz", false), "No matching notes. Finish typing to link a new note.");
    }
}
