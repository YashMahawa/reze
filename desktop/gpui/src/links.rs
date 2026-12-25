//! Where a link in a note leads, as GTK's `links.rs`: web and mail
//! addresses (through the shared allowlist), a heading of this note, or a
//! note or picture in the workspace, found by path or, as `[[wikilinks]]`,
//! by name anywhere in the workspace (the nearest wins). A missing
//! `[[New note]]` can be made beside the linking note. Other files are
//! never opened from a note.

use std::path::{Path, PathBuf};

use reze_document::links::{classify, Link};

/// GTK's browser-focus helper (Hyprland may keep a browser from taking focus).
#[cfg(target_os = "linux")]
mod hypr_focus;

/// Open a web or mail address, then bring the browser forward under
/// Hyprland. GPUI reports no launch result, so focus is asked for at once.
pub fn open_url(url: &str, cx: &mut gpui::App) {
    #[cfg(target_os = "linux")]
    let launched = hypr_focus::watch(url);
    cx.open_url(url);
    #[cfg(target_os = "linux")]
    if let Some(launched) = launched {
        let _ = launched.send(true);
    }
}

pub enum Destination {
    External(String),
    Heading(String),
    Note { relative: String, heading: String },
}

impl Destination {
    pub fn parse(href: &str) -> Option<Self> {
        match classify(href) {
            Link::Web(uri) | Link::Mail(uri) => Some(Self::External(uri)),
            Link::Anchor(heading) => Some(Self::Heading(heading)),
            Link::Local { path, fragment } => {
                if path.is_empty() {
                    return (!fragment.is_empty()).then_some(Self::Heading(fragment));
                }
                // Only paths relative to the note or the workspace.
                if path.starts_with('/') || path.contains('\\') || Path::new(&path).is_absolute() || path.as_bytes().get(1) == Some(&b':') {
                    return None;
                }
                Some(Self::Note { relative: path, heading: fragment })
            }
            Link::Blocked => None,
        }
    }
}

pub fn is_note_path(path: &Path) -> bool {
    path.extension().is_some_and(|suffix| reze_document::links::NOTE_EXTENSIONS.iter().any(|extension| suffix.eq_ignore_ascii_case(extension)))
}

fn resolve_note(source: &Path, workspace: &Path, relative: &str) -> Option<PathBuf> {
    let workspace = workspace.canonicalize().ok()?;
    let folder = source.parent()?;
    for base in [folder, workspace.as_path()] {
        let Ok(path) = base.join(relative).canonicalize() else { continue };
        if !path.starts_with(&workspace) {
            return None;
        }
        if is_note_path(&path) && path.is_file() {
            return Some(path);
        }
    }
    None
}

/// A picture inside the linking note's folder or the workspace.
pub fn resolve_file(source: &Path, workspace: &Path, relative: &str) -> Option<PathBuf> {
    if is_note_path(Path::new(relative)) {
        return None;
    }
    let folder = source.parent()?;
    match reze_document::links::resolve_local(folder, relative, &[folder, workspace])? {
        (path, reze_document::links::LocalKind::Picture) => Some(path),
        _ => None,
    }
}

/// Whether a link names a kind of file other than a note, so a missing
/// one must not become a new `name.gif.md` note.
pub(crate) fn names_other_file(name: &str) -> bool {
    Path::new(name).extension().and_then(|suffix| suffix.to_str()).is_some_and(|suffix| {
        let suffix = suffix.to_ascii_lowercase();
        reze_portable::asset_mime(&suffix).is_some() || ["pdf", "zip", "docx", "pptx", "xlsx", "csv", "mp4", "mp3", "html", "ipynb", "py"].contains(&suffix.as_str())
    })
}

/// Every note in the workspace by its folded name, from the last walk
/// while no folder has changed since.
fn named(root: &Path, key: &str) -> Vec<PathBuf> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Stamps = Vec<(PathBuf, Option<std::time::SystemTime>)>;
    static INDEX: Mutex<Option<(PathBuf, Stamps, HashMap<String, Vec<PathBuf>>)>> = Mutex::new(None);
    let stamp = |path: &Path| path.symlink_metadata().ok().filter(|meta| meta.is_dir()).and_then(|meta| meta.modified().ok());
    let mut cache = INDEX.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((cached, folders, names)) = cache.as_ref() {
        if cached == root && folders.iter().all(|(path, when)| stamp(path) == *when) {
            if let Some(hits) = names.get(key) {
                return hits.clone();
            }
        }
    }
    let mut folders = Vec::new();
    let paths = reze_document::switcher::walk_with(root, is_note_path, |path| folders.push((path.to_owned(), stamp(path))));
    let mut names: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for path in paths {
        names.entry(reze_document::editing::note_key(&path.to_string_lossy())).or_default().push(path);
    }
    let result = names.get(key).cloned().unwrap_or_default();
    *cache = Some((root.to_owned(), folders, names));
    result
}

/// A link target as `[[wikilinks]]` name notes: a relative path first, then
/// the same with a note extension, then any note in the workspace with that
/// name (case, spaces, dashes and underscores folded), the nearest winning.
pub fn resolve_link(source: &Path, workspace: &Path, relative: &str) -> Option<PathBuf> {
    if let Some(path) = resolve_note(source, workspace, relative) {
        return Some(path);
    }
    if is_note_path(Path::new(relative)) {
        return None;
    }
    for extension in ["md", "reze", "smd"] {
        if let Some(path) = resolve_note(source, workspace, &format!("{relative}.{extension}")) {
            return Some(path);
        }
    }
    let key = reze_document::editing::note_key(relative);
    let folder = source.parent()?.canonicalize().ok()?;
    let workspace = workspace.canonicalize().ok()?;
    named(&workspace, &key)
        .into_iter()
        // Cached names are hints: check the target itself on every use.
        .filter(|path| path.is_file() && path.canonicalize().ok().as_ref() == Some(path))
        .filter(|path| {
            // A folder in the link (`[[week 2/notes]]`) must match too.
            relative.rsplit_once('/').is_none_or(|(dirs, _)| {
                path.parent()
                    .and_then(|parent| parent.strip_prefix(&workspace).ok())
                    .is_some_and(|parent| Path::new(&parent.to_string_lossy().to_lowercase()).ends_with(dirs.to_lowercase()))
            })
        })
        .min_by_key(|path| (!path.starts_with(&folder), path.components().count()))
}

/// Where clicking an unresolved `[[New note]]` makes it: beside the linking
/// note, as Markdown. `None` for targets that are not plain names.
pub fn new_note_path(source: &Path, relative: &str) -> Option<PathBuf> {
    let name = relative.trim();
    if name.is_empty()
        || name.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.split('/').any(|part| part.is_empty() || part == "." || part == "..")
        || name.chars().count() > 200
    {
        return None;
    }
    let file = if Path::new(name).extension().is_some_and(|suffix| suffix.eq_ignore_ascii_case("md")) {
        name.to_owned()
    } else if is_note_path(Path::new(name)) || names_other_file(name) {
        return None;
    } else {
        format!("{name}.md")
    };
    Some(source.parent()?.join(file))
}

/// Make `path` as a Markdown note headed with its name, never replacing a file.
pub fn create_note(path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let title = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(format!("# {title}\n\n").as_bytes())
}

/// A hover preview's title and excerpt for a note link, as GTK's: the
/// note's name and opening text, or the linked heading's section.
pub fn preview(source: &Path, workspace: &Path, relative: &str, heading: &str) -> (String, String) {
    let found = (|| {
        let path = resolve_link(source, workspace, relative)?;
        let bytes = std::fs::read(&path).ok()?;
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_owned();
        let text = reze_portable::Note::searchable_text(bytes, &extension).ok()?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        let title = if heading.is_empty() { name } else { format!("{name} › {heading}") };
        // A nested `#A#B` is previewed from B's own section.
        Some((title, excerpt(&text, heading)))
    })();
    found.unwrap_or_else(|| (crate::i18n::tr("Note not created yet · click to create it").to_owned(), String::new()))
}

/// The words under `heading` of `text` (or its opening, when empty).
fn excerpt(text: &str, heading: &str) -> String {
    // A nested `#A#B` is previewed from B's own section.
    let found = match heading.rsplit_once('#').and_then(|(_, last)| Some((crate::embeds::heading_range(text, heading)?, last))) {
        Some((section, last)) => reze_document::editing::link_excerpt(&text[section], last),
        None => reze_document::editing::link_excerpt(text, heading),
    };
    if !found.is_empty() || heading.is_empty() {
        return found;
    }
    // An anchor the title does not spell ("intro-1" for a second "Intro").
    match heading_offset(text, heading) {
        Some(at) => reze_document::editing::link_excerpt(text[at..].split_once('\n').map_or("", |(_, after)| after), ""),
        None => found,
    }
}

/// A link within this note: the footnote's words, or the heading's section.
pub fn preview_here(text: &str, fragment: &str) -> (String, String) {
    reze_document::editing::footnote_excerpt(text, fragment).unwrap_or_else(|| {
        let title = if fragment.starts_with('^') { fragment.to_owned() } else { format!("# {fragment}") };
        (title, excerpt(text, fragment))
    })
}

/// Where `fragment` (a heading's anchor or text, or a `^block`) starts in
/// `text`, as GTK's `reference_target`.
pub fn heading_offset(text: &str, fragment: &str) -> Option<usize> {
    let fragment = fragment.trim();
    if let Some(id) = fragment.strip_prefix('^') {
        let offset = reze_document::editing::block_offset(text, id)?;
        return Some(text.char_indices().nth(offset).map_or(text.len(), |(byte, _)| byte));
    }
    // `#A#B`: B inside A.
    if fragment.contains('#') {
        if let Some(range) = crate::embeds::heading_range(text, fragment) {
            return Some(range.start);
        }
    }
    let slug = reze_document::anchors::fragment_slug(fragment).unwrap_or_default();
    let mut ids = reze_document::anchors::HeadingIds::default();
    let mut matched = None;
    for block in reze_document::rich_presentation_html(text) {
        if block.runs.iter().any(|run| run.anchors.iter().any(|id| id == fragment)) {
            return block.source_start;
        }
        if block.kind != reze_document::BlockKind::Heading {
            continue;
        }
        let title: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        let id = ids.next(&title);
        let at = block.source_start.or(block.heading_source);
        if id == fragment || title.trim() == fragment {
            return at;
        }
        if id == slug && matched.is_none() {
            matched = at;
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_follow_the_shared_allowlist() {
        assert!(matches!(Destination::parse("https://example.com/x"), Some(Destination::External(_))));
        assert!(matches!(Destination::parse("mailto:a@b.c"), Some(Destination::External(_))));
        assert!(matches!(Destination::parse("#Intro"), Some(Destination::Heading(h)) if h == "Intro"));
        assert!(matches!(Destination::parse("week%202/notes.md#Plan"), Some(Destination::Note { relative, heading }) if relative == "week 2/notes.md" && heading == "Plan"));
        for blocked in ["javascript:alert(1)", "file:///etc/passwd", "/etc/passwd", "ftp://x/y", "C:/x.md"] {
            assert!(Destination::parse(blocked).is_none(), "{blocked}");
        }
    }

    #[test]
    fn wikilinks_resolve_by_name_and_new_notes_sit_beside() {
        let root = std::env::temp_dir().join(format!("reze-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("week 2")).unwrap();
        std::fs::write(root.join("index.md"), "# Index\n").unwrap();
        std::fs::write(root.join("week 2/Lab Notes.md"), "# Lab\n\nFirst line.\n").unwrap();
        let source = root.join("index.md");
        let found = resolve_link(&source, &root, "lab-notes").unwrap();
        assert!(found.ends_with("week 2/Lab Notes.md"));
        assert!(resolve_link(&source, &root, "week 2/lab notes").is_some());
        assert!(resolve_link(&source, &root, "missing").is_none());
        assert_eq!(new_note_path(&source, "Ideas"), Some(root.join("Ideas.md")));
        assert_eq!(new_note_path(&source, "photo.png"), None);
        assert_eq!(new_note_path(&source, "../escape"), None);
        let (title, excerpt) = preview(&source, &root, "Lab Notes", "");
        assert_eq!(title, "Lab Notes");
        assert!(excerpt.contains("First line"), "{excerpt}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn previews_cover_spaces_case_reze_files_and_this_note() {
        let root = std::env::temp_dir().join(format!("reze-previews-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Week 2/a")).unwrap();
        std::fs::create_dir_all(root.join("z")).unwrap();
        std::fs::write(root.join("Week 2/My Plan.reze"), "# Plan\n\n## Next Steps\n\nShip it.\n").unwrap();
        std::fs::write(root.join("Week 2/a/Twin.md"), "Near.\n").unwrap();
        std::fs::write(root.join("z/Twin.md"), "Far.\n").unwrap();
        let source = root.join("Week 2/index.md");
        for href in ["<My Plan.reze#next-steps>", "My%20Plan.reze#Next%20Steps", "my-plan#Next Steps", "Week%202/My%20Plan.reze#next-steps"] {
            let Some(Destination::Note { relative, heading }) = Destination::parse(href) else { panic!("{href}") };
            assert_eq!(preview(&source, &root, &relative, &heading).1, "Ship it.", "{href}");
        }
        // Of two notes by one name, the one under the linking note's folder.
        assert!(resolve_link(&source, &root, "twin").unwrap().ends_with("a/Twin.md"));
        // Windows backslashes read as folders; drives and shares are never followed.
        for href in ["Week 2\\My Plan.reze", "Week%202%5CMy%20Plan.reze"] {
            assert!(matches!(Destination::parse(href), Some(Destination::Note { relative, .. }) if relative == "Week 2/My Plan.reze"), "{href}");
        }
        for href in ["C:\\x.md", "\\\\host\\share\\x.md", "%5C%5Chost%5Cx.md"] {
            assert!(Destination::parse(href).is_none(), "{href}");
        }
        let here = "# Intro\n\nOne.\n\n# Intro\n\nTwo.[^a]\n\n[^a]: Aside.\n";
        assert_eq!(preview_here(here, "intro-1"), ("# intro-1".into(), "Two.[a]\n[a] Aside.".into()));
        assert_eq!(preview_here(here, "fn-61"), ("[^a]".into(), "Aside.".into()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn headings_are_found_by_anchor_or_text() {
        let text = "# Intro\n\nHi\n\n## Next Steps\n\nGo\n";
        let line = text.find("## Next").unwrap()..text.find("\n\nGo").unwrap();
        assert!(heading_offset(text, "next-steps").is_some_and(|at| line.contains(&at)));
        assert!(heading_offset(text, "Next Steps").is_some_and(|at| line.contains(&at)));
        assert_eq!(heading_offset(text, "nothing"), None);
    }
}
