//! The folder list's right-click menu (GTK's `workspace.rs` `entry_menu`):
//! open, new note or folder, rename, show in Files and copy the path. On
//! empty space it acts on the shown folder itself.

use std::path::{Path, PathBuf};

use gpui::{ClipboardItem, Context, Pixels, Point, Window};

use super::popup::Item;
use super::Workspace;
use crate::i18n::tr;

/// The typed name as a note's file name: `.md` unless it has a note suffix.
fn note_name(name: String) -> String {
    if crate::links::is_note_path(Path::new(&name)) {
        name
    } else {
        format!("{name}.md")
    }
}

/// Whether renaming `entry` would move an open note from under its tab.
fn moves(entry: &Path, open: &Path) -> bool {
    let entry = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    open.canonicalize().unwrap_or_else(|_| open.to_path_buf()).starts_with(entry)
}

fn new_note(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path).map(drop)
}

/// Rename in place, never over something else.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    // A change of case only names the same file where case is ignored.
    if to.exists() && to.canonicalize().ok() != from.canonicalize().ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// The rail's New and the list's menu: a note or a folder made in `parent`.
fn create_items(parent: PathBuf, inside: bool, at: Point<Pixels>) -> [Item; 2] {
    let into = parent.clone();
    let note = Item::new("entry-new-note", if inside { tr("New note in this folder…") } else { tr("New note…") }, move |this, window, cx| {
        let into = into.clone();
        let initial = format!("{}.md", tr("Untitled"));
        this.ask_name(at, tr("New note"), &initial, tr("Create"), move |this, name, window, cx| {
            let note = into.join(note_name(name));
            match new_note(&note) {
                Ok(()) => {
                    this.show_in_tree(&note, cx);
                    this.open_listed(&note, window, cx);
                }
                Err(error) => this.notify_text(crate::i18n::trf("Could not create the note: {error}", &[("error", &error.to_string())]), window, cx),
            }
        }, window, cx);
    })
    .icon("NewNote");
    let folder = Item::new("entry-new-folder", if inside { tr("New folder inside…") } else { tr("New folder…") }, move |this, window, cx| {
        let into = parent.clone();
        this.ask_name(at, tr("New folder"), tr("New folder"), tr("Create"), move |this, name, window, cx| {
            let folder = into.join(name);
            match std::fs::create_dir(&folder) {
                Ok(()) => this.show_in_tree(&folder, cx),
                Err(error) => this.notify_text(crate::i18n::trf("Could not create the folder: {error}", &[("error", &error.to_string())]), window, cx),
            }
        }, window, cx);
    })
    .icon("NewFolder");
    [note, folder]
}

impl Workspace {
    /// The rail's New: an untitled note, or one made in the folder.
    pub(super) fn new_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = vec![Item::new("rail-new-note", tr("New note"), |this, window, cx| this.new_note(window, cx)).icon("Plus")];
        if let Some(folder) = self.folder.clone() {
            let [note, folder] = create_items(folder, false, at);
            items.push(note.section());
            items.push(folder);
        }
        self.open_menu(at, items, window, cx);
    }

    /// Whether a tab of any window holds `entry`, or a note inside it.
    fn entry_is_open(&self, entry: &Path, cx: &Context<Self>) -> bool {
        let here = cx.entity_id();
        let others = crate::agents::workspaces().into_iter().filter_map(|(workspace, _)| workspace.upgrade()).filter(|workspace| workspace.entity_id() != here);
        self.tabs
            .iter()
            .cloned()
            .chain(others.flat_map(|workspace| workspace.read(cx).tab_views().to_vec()))
            .any(|view| view.read(cx).path.as_deref().is_some_and(|path| moves(entry, path)))
    }

    pub(super) fn entry_menu(&mut self, entry: Option<(PathBuf, bool)>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else { return };
        let on_entry = entry.is_some();
        let (path, is_folder) = entry.unwrap_or((folder.clone(), true));
        let parent = if is_folder { path.clone() } else { path.parent().map(Path::to_path_buf).unwrap_or(folder) };
        let mut items = Vec::new();
        if on_entry {
            let target = path.clone();
            items.push(Item::new("entry-open", if is_folder { tr("Open folder") } else { tr("Open note") }, move |this, window, cx| {
                // A note opens; a folder becomes the list's top.
                if is_folder {
                    this.browse_folder(target.clone(), cx);
                } else {
                    this.open_listed(&target, window, cx);
                }
            }).icon(if is_folder { "FolderOpen" } else { "File" }));
        }
        let inside = on_entry && is_folder;
        let [first, folder_item] = create_items(parent, inside, at);
        items.push(if on_entry { first.section() } else { first });
        items.push(folder_item);
        if on_entry {
            let target = path.clone();
            items.push(
                Item::new("entry-rename", tr("Rename…"), move |this, window, cx| {
                    if this.entry_is_open(&target, cx) {
                        let message = if is_folder { tr("Close the notes in this folder before renaming it.") } else { tr("Close this note before renaming it.") };
                        this.notify_text(message, window, cx);
                        return;
                    }
                    let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let from = target.clone();
                    this.ask_name(at, tr("Rename"), &name, tr("Rename"), move |this, next, window, cx| {
                        let to = from.with_file_name(next);
                        match rename(&from, &to) {
                            Ok(()) => this.rescan_folder(cx),
                            Err(error) => this.notify_text(crate::i18n::trf("Could not rename: {error}", &[("error", &error.to_string())]), window, cx),
                        }
                    }, window, cx);
                })
                .icon("Rename")
                .section(),
            );
        }
        let target = path.clone();
        let reveal = Item::new("entry-reveal", tr("Show in Files"), move |_, _, cx| cx.reveal_path(&target)).icon("OpenLink");
        items.push(if on_entry { reveal } else { reveal.section() });
        items.push(Item::new("entry-copy-path", tr("Copy path"), move |this, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
            this.notify_text(tr("Path copied."), window, cx);
        }).icon("ContentCopy"));
        self.open_menu(at, items, window, cx);
    }

    /// Something new in the list: open its folders and walk again.
    fn show_in_tree(&mut self, new: &Path, cx: &mut Context<Self>) {
        if let Some(folder) = self.folder.clone() {
            for above in new.ancestors().skip(1).take_while(|above| *above != folder && above.starts_with(&folder)) {
                super::folder_tree::set_expanded(above, true, cx);
            }
        }
        self.rescan_folder(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_notes_get_a_note_suffix_and_nothing_is_overwritten() {
        assert_eq!(note_name("Week 2".into()), "Week 2.md");
        assert_eq!(note_name("v1.2".into()), "v1.2.md");
        assert_eq!(note_name("a.txt".into()), "a.txt");
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (folder.path().join("a.md"), folder.path().join("b.md"));
        new_note(&a).unwrap();
        assert!(new_note(&a).is_err());
        new_note(&b).unwrap();
        assert!(rename(&a, &b).is_err());
        assert!(rename(&a, &folder.path().join("c.md")).is_ok());
        assert!(moves(folder.path(), &b));
    }
}
