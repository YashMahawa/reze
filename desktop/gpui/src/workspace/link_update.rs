//! Links that follow a rename in the folder list, as on Android: every note
//! of the workspace that links to what was renamed is updated. An open note
//! changes as an agent's edit does (undone and saved as usual); the others
//! are written in place, but only when still as they were read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use gpui::{AsyncWindowContext, Context, Entity, Window};
use reze_document::relink::{Moved, Relinker};

use super::Workspace;
use crate::note_view::NoteView;

/// The most entries a workspace may have for its links to be followed.
const MAX_ENTRIES: usize = 20_000;

/// One rename at a time: the next waits until the links of the last are
/// written, as it starts from them.
static TURN: LazyLock<futures::lock::Mutex<()>> = LazyLock::new(Default::default);

/// Every file under `root` but in hidden and build folders; `None` when
/// there are too many, or a folder can't be read.
fn list(root: &Path) -> Option<Vec<PathBuf>> {
    let (mut files, mut pending, mut seen) = (Vec::new(), vec![root.to_path_buf()], 0);
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).ok()? {
            let entry = entry.ok()?;
            seen += 1;
            if seen > MAX_ENTRIES {
                return None;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || matches!(name.as_ref(), "node_modules" | "target" | "__pycache__") {
                continue;
            }
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    Some(files)
}

/// `path` from `root`, with `/` between folders.
fn place(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?;
    let parts: Vec<_> = inside.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A path whose folder is spelt the one way the file system has for it.
fn settled(path: &Path) -> Option<PathBuf> {
    Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?))
}

/// A rename that was done, and the workspace's files.
struct Renamed {
    from: String,
    to: String,
    files: Vec<PathBuf>,
    /// Where each file was before.
    before: Vec<String>,
}

impl Renamed {
    fn new(root: &Path, from: &Path, to: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let (from, to) = (place(&root, &settled(from)?)?, place(&root, &settled(to)?)?);
        let files = list(&root)?;
        let back = Moved { from: &to, to: &from };
        let before = files.iter().map(|file| Some(back.apply(&place(&root, file)?))).collect::<Option<Vec<_>>>()?;
        Some(Self { from, to, files, before })
    }

    fn relinker(&self) -> Relinker<'_> {
        Relinker::new(Moved { from: &self.from, to: &self.to }, self.before.iter().map(String::as_str))
    }

    /// `text`, of the note now at `path`, with its links updated.
    fn relink(&self, path: &Path, text: &str) -> Option<String> {
        let at = self.files.iter().position(|file| file == path)?;
        self.relinker().relink(text, &self.before[at])
    }
}

/// Update the note at `path` on disk; whether it changed.
fn update_file(path: &Path, relink: impl Fn(&str) -> Option<String>) -> bool {
    let update = || -> anyhow::Result<bool> {
        let meta = path.metadata()?;
        if !meta.is_file() || meta.permissions().readonly() || meta.len() > reze_portable::MAX_FILE as u64 {
            return Ok(false);
        }
        let Some(known) = crate::note::Disk::read(path) else { return Ok(false) };
        let (text, container) = crate::note::open(path)?;
        let Some(next) = relink(&text) else { return Ok(false) };
        if known.changed(path).is_some() {
            return Ok(false);
        }
        crate::note::save_unasked(path, &container, &next)?;
        Ok(true)
    };
    update().unwrap_or_else(|error| {
        eprintln!("reze: links in {} not updated: {error:#}", path.display());
        false
    })
}

/// The open notes' new text, by file, with the text it was made from, and
/// how many of the others were written.
fn update_files(renamed: &Renamed, open: &HashMap<PathBuf, String>) -> (Vec<(PathBuf, String, String)>, usize) {
    let relinker = renamed.relinker();
    let (mut edits, mut written) = (Vec::new(), 0);
    for (path, before) in renamed.files.iter().zip(&renamed.before) {
        if !crate::links::is_note_path(path) {
            continue;
        }
        if let Some(text) = open.get(path) {
            edits.extend(relinker.relink(text, before).map(|next| (path.clone(), text.clone(), next)));
        } else if update_file(path, |text| relinker.relink(text, before)) {
            written += 1;
        }
    }
    (edits, written)
}

/// The tabs of every window with a file.
fn open_notes(cx: &mut AsyncWindowContext) -> Vec<(PathBuf, Entity<NoteView>, String)> {
    let mut open = Vec::new();
    for (workspace, _) in crate::agents::workspaces() {
        let _ = workspace.update(cx, |workspace, cx| {
            for view in workspace.tab_views() {
                let note = view.read(cx);
                if let Some(path) = note.path.as_deref().and_then(|path| path.canonicalize().ok()) {
                    open.push((path, view.clone(), note.text.clone()));
                }
            }
        });
    }
    open
}

/// Update every link to what was renamed; how many notes changed.
async fn follow(root: PathBuf, from: PathBuf, to: PathBuf, cx: &mut AsyncWindowContext) -> usize {
    let open: HashMap<PathBuf, String> = open_notes(cx).into_iter().map(|(path, _, text)| (path, text)).collect();
    let run = cx.background_executor().spawn(async move {
        let renamed = Arc::new(Renamed::new(&root, &from, &to)?);
        let (edits, written) = update_files(&renamed, &open);
        Some((renamed, edits, written))
    });
    let Some((renamed, edits, mut changed)) = run.await else { return 0 };
    if edits.is_empty() {
        return changed;
    }
    let mut views: HashMap<PathBuf, Entity<NoteView>> = HashMap::new();
    for (path, view, _) in open_notes(cx) {
        views.entry(path).or_insert(view);
    }
    for (path, text, next) in edits {
        let Some(view) = views.get(&path) else {
            // Closed meanwhile.
            let renamed = renamed.clone();
            let update = cx.background_executor().spawn(async move {
                crate::writer::drain();
                update_file(&path, |text| renamed.relink(&path, text))
            });
            changed += usize::from(update.await);
            continue;
        };
        let edited = cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                // Typed in meanwhile: from the words as they are now.
                let next = if view.text == text { Some(next) } else { renamed.relink(&path, &view.text) };
                next.map(|next| view.update_links(&next, cx)).is_some()
            })
        });
        changed += usize::from(edited.unwrap_or(false));
    }
    changed
}

impl Workspace {
    /// Rename a note or folder of the list, and have the links to it follow.
    pub(super) fn rename_entry(&mut self, from: PathBuf, to: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let _turn = TURN.lock().await;
            let done = this.update_in(cx, |this, window, cx| match super::entry_menu::rename(&from, &to) {
                Ok(()) => {
                    this.rescan_folder(cx);
                    this.root.clone()
                }
                Err(error) => {
                    this.notify_text(crate::i18n::trf("Could not rename: {error}", &[("error", &error.to_string())]), window, cx);
                    None
                }
            });
            let Ok(Some(root)) = done else { return };
            let changed = follow(root, from, to, cx).await;
            if changed > 0 {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.notify_text(crate::i18n::trf("Links updated in notes: {count}", &[("count", &changed.to_string())]), window, cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn write(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(root: &Path, path: &str) -> String {
        std::fs::read_to_string(root.join(path)).unwrap()
    }

    #[test]
    fn notes_on_disk_follow_a_renamed_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "Week 1/Plan.md", "![p](pics/a.png) [i](../Index.md)\n");
        write(root, "Week 1/pics/a.png", "x");
        write(root, "Index.md", "\u{feff}[[Plan]]\r\n[l](<Week 1/Plan.md#two>) ![p](Week%201/pics/a.png)\r\n`[[Week 1/Plan]]`\r\n");
        write(root, "other.md", "[[Nothing]] Week 1/Plan.md\n");
        write(root, "locked.md", "[[Week 1/Plan]]\n");
        write(root, ".hidden/n.md", "[[Week 1/Plan]]\n");
        let portable = reze_portable::PortableDocument::new("[[Week 1/Plan]]".into(), Default::default());
        std::fs::write(root.join("p.reze"), portable.encode_compressed().unwrap()).unwrap();
        let locked = root.join("locked.md");
        let mut permissions = locked.metadata().unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&locked, permissions.clone()).unwrap();
        let stamp = root.join("other.md").metadata().unwrap().modified().unwrap();

        std::fs::rename(root.join("Week 1"), root.join("Box")).unwrap();
        let renamed = Renamed::new(root, &root.join("Week 1"), &root.join("Box")).unwrap();
        let (edits, written) = update_files(&renamed, &HashMap::new());
        assert!(edits.is_empty());
        assert_eq!(written, 2);
        assert_eq!(read(root, "Index.md"), "\u{feff}[[Plan]]\r\n[l](<Box/Plan.md#two>) ![p](Box/pics/a.png)\r\n`[[Week 1/Plan]]`\r\n");
        assert_eq!(crate::note::open(&root.join("p.reze")).unwrap().0, "[[Box/Plan]]");
        assert_eq!(read(root, "Box/Plan.md"), "![p](pics/a.png) [i](../Index.md)\n");
        assert!(!root.join("Index.md~").exists());
        assert_eq!(read(root, "locked.md"), "[[Week 1/Plan]]\n");
        assert_eq!(read(root, ".hidden/n.md"), "[[Week 1/Plan]]\n");
        assert_eq!(root.join("other.md").metadata().unwrap().modified().unwrap(), stamp);
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&locked, permissions).unwrap();
    }

    #[gpui::test]
    fn an_open_note_follows_a_rename_as_one_edit(cx: &mut TestAppContext) {
        let config = tempfile::tempdir().unwrap();
        std::env::set_var("REZE_CONFIG_DIR", config.path());
        std::fs::write(config.path().join("native-gtk-theme.json"), r#"{"updateAutomatically":false}"#).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        write(&root, "Plan.md", "# Plan\n");
        write(&root, "Index.md", "[[Plan]] end\n");
        write(&root, "closed.md", "[[Plan]]\n");
        cx.update(|cx| {
            let palette = crate::palette::Palette::resolve(&crate::theme::load(), true);
            crate::material::init(&palette, cx);
        });
        let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::new(Vec::new(), None, Default::default(), window, cx));
        let view = cx.update(|_, cx| workspace.read(cx).current().cloned().unwrap());
        // Given its file by hand: opening one watches it on a real thread,
        // which the test scheduler forbids.
        view.update(cx, |view, cx| {
            let end = view.text.len();
            view.edit(0..end, "[[Plan]] end, unsaved\n", Some(12..12), "type", cx);
            view.path = Some(root.join("Index.md"));
        });
        cx.update(|window, cx| {
            workspace.update(cx, |this, cx| {
                this.root = Some(root.clone());
                // Twice in a row: the second starts from the first's links.
                this.rename_entry(root.join("Plan.md"), root.join("Study.md"), window, cx);
                this.rename_entry(root.join("Study.md"), root.join("The Plan.md"), window, cx);
            })
        });
        cx.executor().allow_parking();
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            assert_eq!(view.text, "[[The Plan]] end, unsaved\n");
            assert_eq!(view.selection(), 16..16, "the caret stays at its word");
            view.undo(cx);
            view.undo(cx);
            assert_eq!(view.text, "[[Plan]] end, unsaved\n");
        });
        assert_eq!(read(&root, "closed.md"), "[[The Plan]]\n");
        assert!(root.join("The Plan.md").exists());
    }
}
