//! The side pane's folder list (GTK's `workspace.rs` `sidebar` and
//! `track_active_note`, and `note_folders.rs`): folders that hold notes or
//! are still empty, notes including `.txt`, which folders are open (kept in
//! `native-gtk-folders.json`), the filter with its ranking and marked
//! letters, and the open note revealed.
//!
//! GTK watches folders with `GFileMonitor`; `crate::watch` does on Linux.
//! Elsewhere the walked folders' times are checked every two seconds while
//! the list shows, and a change rescans.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use gpui::prelude::*;
use gpui::{div, px, AnyElement, ClickEvent, Context, Entity, FontWeight, HighlightStyle, MouseButton, MouseDownEvent, SharedString, StyledText, Task, UnderlineStyle, Window, uniform_list, ScrollStrategy, UniformListScrollHandle};

use super::{SidebarTab, Workspace};
use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

/// Entries read at most per walk (GTK's `MAX_WALK`); folders beyond stay.
const MAX_WALK: usize = 40_000;
/// Folders whose times are checked, nearest the root first.
const MAX_WATCHED: usize = 512;
/// Expanded folders remembered, at most.
const MAX_EXPANDED: usize = 2000;

#[derive(Debug, PartialEq)]
pub(super) struct Node {
    pub(super) path: PathBuf,
    name: String,
    dir: bool,
    children: Vec<Node>,
}

type Stamp = (PathBuf, Option<SystemTime>);

struct Scan {
    nodes: Vec<Node>,
    watched: Vec<Stamp>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct FolderState {
    scan: Option<Rc<Scan>>,
    generation: u64,
    /// The folder and note last revealed, so a folder closed by hand stays
    /// closed.
    revealed: Option<(PathBuf, Option<PathBuf>)>,
    scroll: UniformListScrollHandle,
    watch: Option<Task<()>>,
}

fn modified(folder: &Path) -> Option<SystemTime> {
    std::fs::metadata(folder).and_then(|meta| meta.modified()).ok()
}

struct Walk {
    seen: usize,
    limit: usize,
    watched: Vec<(usize, Stamp)>,
}

impl Walk {
    /// The rows under `folder`, and whether it is worth showing: it holds a
    /// note somewhere below, is empty (a place for a new note), or could
    /// not be read to the end.
    fn folder(&mut self, folder: &Path, depth: usize) -> (Vec<Node>, bool) {
        self.watched.push((depth, (folder.to_path_buf(), modified(folder))));
        if depth > 64 || self.seen >= self.limit {
            return (Vec::new(), true);
        }
        let Ok(entries) = std::fs::read_dir(folder) else { return (Vec::new(), true) };
        let (mut folders, mut notes) = (Vec::new(), Vec::new());
        let (mut any, mut keep) = (false, false);
        for entry in entries.flatten() {
            any = true;
            self.seen += 1;
            if self.seen > self.limit {
                keep = true;
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "target" | "__pycache__") {
                    continue;
                }
                let (children, shown) = self.folder(&path, depth + 1);
                if shown {
                    keep = true;
                    folders.push(Node { path, name, dir: true, children });
                }
            } else if crate::links::is_note_path(&path) && (kind.is_file() || (kind.is_symlink() && path.is_file())) {
                keep = true;
                notes.push(Node { path, name, dir: false, children: Vec::new() });
            }
        }
        let by_name = |a: &Node, b: &Node| a.name.to_lowercase().cmp(&b.name.to_lowercase());
        folders.sort_by(by_name);
        notes.sort_by(by_name);
        folders.extend(notes);
        (folders, keep || !any)
    }
}

fn scan(root: &Path, limit: usize) -> Scan {
    let error = std::fs::read_dir(root).err().map(|error| error.to_string());
    let mut walk = Walk { seen: 0, limit, watched: Vec::new() };
    let (nodes, _) = walk.folder(root, 0);
    walk.watched.sort_by_key(|(depth, _)| *depth);
    let watched = walk.watched.into_iter().take(MAX_WATCHED).map(|(_, stamp)| stamp).collect();
    Scan { nodes, watched, error }
}

struct Shown<'a> {
    node: &'a Node,
    depth: usize,
    open: bool,
    /// The name's characters the filter matched.
    letters: Vec<usize>,
}

/// GTK's filter and sorter, level by level: names that match (folders too),
/// the best match first while filtering; open folders list their own.
fn rows<'a>(nodes: &'a [Node], query: &str, open: &dyn Fn(&Path) -> bool, depth: usize, out: &mut Vec<Shown<'a>>) {
    let filtering = !query.trim().is_empty();
    let mut level: Vec<(i64, &Node, Vec<usize>)> = nodes
        .iter()
        .filter_map(|node| {
            if !filtering {
                return Some((0, node, Vec::new()));
            }
            let (score, letters) = reze_document::switcher::match_name(&node.name, query)?;
            Some((score, node, letters))
        })
        .collect();
    if filtering {
        level.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.dir.cmp(&a.1.dir)).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    }
    for (_, node, letters) in level {
        let expanded = node.dir && open(&node.path);
        out.push(Shown { node, depth, open: expanded, letters });
        if expanded {
            rows(&node.children, query, open, depth + 1, out);
        }
    }
}

/// The byte ranges of the matched characters, neighbours joined.
fn marked(name: &str, letters: &[usize]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (index, (at, letter)) in name.char_indices().enumerate() {
        if letters.contains(&index) {
            let end = at + letter.len_utf8();
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => ranges.push(at..end),
            }
        }
    }
    ranges
}

fn holds(nodes: &[Node], path: &Path) -> bool {
    nodes.iter().any(|node| node.path == path || (node.dir && path.starts_with(&node.path) && holds(&node.children, path)))
}

// ---- Which folders are open --------------------------------------------

fn expanded_file() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("native-gtk-folders.json"))
}

static EXPANDED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| {
    let saved = expanded_file()
        .filter(|file| std::fs::metadata(file).is_ok_and(|meta| meta.len() <= 1 << 20))
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    Mutex::new(saved)
});

fn expanded() -> std::sync::MutexGuard<'static, Vec<String>> {
    EXPANDED.lock().unwrap_or_else(|error| error.into_inner())
}

fn is_expanded(folder: &Path) -> bool {
    let key = folder.to_string_lossy();
    expanded().iter().any(|known| *known == key)
}

/// True when the list changed.
fn remember(list: &mut Vec<String>, key: String, open: bool) -> bool {
    match (list.iter().position(|known| *known == key), open) {
        (Some(_), true) | (None, false) => false,
        (Some(index), false) => {
            list.remove(index);
            true
        }
        (None, true) => {
            list.push(key);
            let excess = list.len().saturating_sub(MAX_EXPANDED);
            list.drain(..excess);
            true
        }
    }
}

/// Forget `root` and every folder under it; true when the list changed.
fn forget_under(list: &mut Vec<String>, root: &Path) -> bool {
    let before = list.len();
    list.retain(|known| !Path::new(known).starts_with(root));
    list.len() != before
}

pub(super) fn set_expanded(folder: &Path, open: bool, cx: &gpui::App) {
    if remember(&mut expanded(), folder.to_string_lossy().into_owned(), open) {
        save_expanded(cx);
    }
}

fn save_expanded(cx: &gpui::App) {
    cx.background_executor()
        .spawn(async {
            // One writer at a time, each writing the list as it is then.
            static WRITING: Mutex<()> = Mutex::new(());
            let _one = WRITING.lock().unwrap_or_else(|error| error.into_inner());
            let Some(file) = expanded_file() else { return };
            let list = expanded().clone();
            let partial = file.with_extension("json.partial");
            let saved = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))
                .and_then(|_| std::fs::write(&partial, serde_json::to_vec(&list)?))
                .and_then(|_| std::fs::rename(&partial, &file));
            if let Err(error) = saved {
                log::warn!("could not save the folder list state: {error}");
            }
        })
        .detach();
}

// ---- Which folder a tab shows --------------------------------------------

/// GTK's `location_for`: a note's own folder, inside the workspace `root`
/// when it belongs to it. Returns the root and the folder shown.
fn location_for(root: Option<&Path>, note: &Path) -> Option<(PathBuf, PathBuf)> {
    let folder = note.parent()?.to_path_buf();
    let root = root.filter(|root| note.starts_with(root)).map_or_else(|| folder.clone(), Path::to_path_buf);
    Some((root, folder))
}

impl Workspace {
    /// Keep what the list shows for the tab it was showing it for.
    pub(super) fn keep_location(&mut self) {
        if let (Some(id), Some(root), Some(folder)) = (self.located, self.root.clone(), self.folder.clone()) {
            self.places.insert(id, (root, folder));
        }
    }

    /// Each tab has its own folder list, as in GTK: show the active one's,
    /// by default its note's folder.
    pub(super) fn follow_location(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        let id = view.entity_id();
        if self.located == Some(id) {
            return;
        }
        self.keep_location();
        let place = self.places.get(&id).cloned().or_else(|| view.read(cx).path.as_deref().and_then(|path| location_for(None, path)));
        let Some((root, folder)) = place else {
            // An unsaved note stays where the list is.
            self.located = self.folder.is_some().then_some(id);
            return;
        };
        self.located = Some(id);
        self.root = Some(root.clone());
        view.update(cx, |view, _| view.workspace_root = Some(root));
        if self.folder.as_ref() != Some(&folder) {
            self.folder = Some(folder);
            self.watch_folder(cx);
        }
    }

    /// Open from Recent, the switcher, search or a link: the list shows the
    /// note's folder and can still go up to the workspace.
    pub(super) fn open_within(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let place = location_for(self.root.as_deref(), path);
        self.open_in(path, place, window, cx);
    }

    /// The workspace folder itself, whichever subfolder the list is showing.
    pub(crate) fn workspace_root(&self) -> Option<PathBuf> {
        self.root.clone()
    }

    /// An agent opening a note of the workspace: the list may show its
    /// subfolder, but the workspace (and so what agents reach) stays.
    pub(crate) fn open_for_agent(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = location_for(self.root.as_deref(), path) else { return };
        self.keep_location();
        self.open_path(path, window, cx);
        if let Some(id) = self.current().map(Entity::entity_id) {
            self.places.insert(id, place);
            self.located = None;
            self.follow_location(cx);
        }
    }

    /// Open from the folder list: the list stays as it is.
    pub(super) fn open_listed(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.root.clone().zip(self.folder.clone());
        self.open_in(path, place, window, cx);
    }

    fn open_in(&mut self, path: &Path, place: Option<(PathBuf, PathBuf)>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_path(path, window, cx);
        // A tab already open keeps its own.
        if let (Some(id), Some(place)) = (self.current().map(Entity::entity_id), place) {
            self.places.entry(id).or_insert(place);
        }
    }
}

/// A 36 px round button beside the folder's name.
fn header_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    enabled: bool,
    on: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (hover, ring) = (Palette::alpha(p.text, 0.08), p.primary);
    div()
        .id(id)
        .named(gpui::Role::Button, label)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded_full()
        .child(crate::chrome::icon(name, 22.0).text_color(p.text))
        .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(label.into(), 4.0)).into())
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .key_focus(ring)
                .on_click(move |_, window, cx| on(window, cx))
        })
}

// ---- The list in the window ---------------------------------------------

impl Workspace {
    /// Walk the shown folder again, off the UI thread.
    pub(super) fn rescan_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else { return };
        self.files.generation += 1;
        let generation = self.files.generation;
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { scan(&folder, MAX_WALK) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.files.generation != generation {
                    return;
                }
                let same = this.files.scan.as_ref().is_some_and(|old| old.nodes == found.nodes && old.error == found.error);
                this.files.scan = Some(Rc::new(found));
                this.follow_folder(cx);
                if !same {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Start over on a new folder: forget the old walk and watch this one.
    pub(super) fn watch_folder(&mut self, cx: &mut Context<Self>) {
        self.files.scan = None;
        self.files.revealed = None;
        self.files.watch = None;
        self.rescan_folder(cx);
    }

    /// Walk the folder again when something in the walked folders changes.
    /// Started after each walk, which says which folders those are.
    fn follow_folder(&mut self, cx: &mut Context<Self>) {
        let Some(watched) = self.files.scan.as_ref().map(|scan| scan.watched.clone()) else { return };
        let changes = crate::watch::folders(watched.iter().map(|(folder, _)| folder.as_path()));
        self.files.watch = Some(cx.spawn(async move |this, cx| {
            let mut changes = changes;
            loop {
                // Announced where the platform can; else looked for, less often
                // while Reze is not the active app.
                match &mut changes {
                    Some(follow) => {
                        let stale = watched.iter().any(|(folder, stamp)| modified(folder) != *stamp);
                        if !stale {
                            if !follow.next().await {
                                changes = None;
                                continue;
                            }
                            cx.background_executor().timer(crate::watch::SETTLE).await;
                            follow.drain();
                        }
                    }
                    None => {
                        let Ok(delay) = this.update(cx, |_, cx| crate::watch::poll_delay(Duration::from_secs(2), cx)) else { return };
                        cx.background_executor().timer(delay).await;
                        let Ok(listed) = this.update(cx, |this, _| this.sidebar && this.sidebar_tab == SidebarTab::Folder) else { return };
                        if !listed {
                            continue;
                        }
                    }
                }
                let folders = watched.clone();
                let changed = cx.background_executor().spawn(async move { folders.iter().any(|(folder, stamp)| modified(folder) != *stamp) }).await;
                if changed {
                    // The new walk starts its own watch.
                    let _ = this.update(cx, |this, cx| this.rescan_folder(cx));
                    return;
                }
            }
        }));
    }

    /// GTK's "Collapse all folders": close everything under the shown one.
    fn collapse_folders(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else { return };
        if forget_under(&mut expanded(), &folder) {
            save_expanded(cx);
            cx.notify();
        }
    }

    /// Typing in the filter; Esc empties it first (GTK).
    pub(super) fn filter_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let FieldEvent::Escape = event {
            if self.filter.read(cx).text.is_empty() {
                window.dispatch_action(Box::new(crate::actions::Escape), cx);
            } else {
                self.filter.update(cx, |field, cx| field.show_text("", cx));
            }
        }
        cx.notify();
    }

    /// Open the folders down to the active note, once per note (GTK's
    /// `track_active_note`). True when it should be scrolled to.
    fn reveal_active(&mut self, note: Option<&Path>, cx: &mut Context<Self>) -> bool {
        let (Some(folder), Some(scan)) = (self.folder.clone(), self.files.scan.clone()) else { return false };
        let target = (folder.clone(), note.map(Path::to_path_buf));
        if self.files.revealed.as_ref() == Some(&target) {
            return false;
        }
        if let Some(note) = note.filter(|note| note.starts_with(&folder)) {
            // Not listed yet (just made): try again after the next walk.
            if !holds(&scan.nodes, note) {
                return false;
            }
            for above in note.ancestors().skip(1).take_while(|above| *above != folder) {
                set_expanded(above, true, cx);
            }
        }
        self.files.revealed = Some(target);
        true
    }

    pub(super) fn folder_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let query = self.filter.read(cx).text.clone();
        let folder_name = self.folder.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| crate::i18n::tr("No folder").into());
        let current = self.current().and_then(|view| view.read(cx).path.clone());
        let parent = self.folder.as_deref().filter(|folder| self.root.as_deref() != Some(*folder)).and_then(Path::parent).map(Path::to_path_buf);
        let can_go_up = parent.is_some();
        let reveal = self.reveal_active(current.as_deref(), cx);
        let scan = self.files.scan.clone();
        let mut shown = Vec::new();
        if let Some(scan) = &scan {
            rows(&scan.nodes, &query, &is_expanded, 0, &mut shown);
        }
        if reveal {
            if let Some(index) = shown.iter().position(|row| current.as_deref() == Some(row.node.path.as_path())) {
                self.files.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            }
        }
        let empty = scan.is_some() && shown.is_empty() && !query.trim().is_empty();
        let error = scan.as_ref().and_then(|scan| scan.error.clone());
        // Only the rows on screen are built, so what they need is kept by
        // value for the list to ask for.
        let listed: Rc<Vec<Listed>> = Rc::new(
            shown
                .into_iter()
                .map(|Shown { node, depth, open, letters }| Listed { path: node.path.clone(), name: node.name.clone().into(), dir: node.dir, depth, open, letters })
                .collect(),
        );
        let count = listed.len();
        let tree = uniform_list(
            "tree-rows",
            count,
            cx.processor(move |this: &mut Self, range: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>| {
                range.filter_map(|at| listed.get(at)).map(|row| this.tree_row(row, current.as_deref(), window, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.files.scroll)
        .size_full();
        let actions = div()
            .ui_row()
            .gap(px(2.0))
            .child(header_button("parent-folder", "ArrowUp", crate::i18n::tr("Parent folder"), &p, can_go_up, crate::chrome::act(cx, move |this, _, cx| {
                if let Some(parent) = parent.clone() {
                    this.browse_folder(parent, cx);
                }
            })))
            .child(header_button("collapse-folders", "CollapseAll", crate::i18n::tr("Collapse all folders"), &p, true, crate::chrome::act(cx, |this, _, cx| this.collapse_folders(cx))))
            .into_any_element();
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex_none()
                    .ui_row()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(44.0))
                    .px(px(14.0))
                    .rounded_full()
                    .bg(p.surface_low)
                    .relative()
                    .child(crate::chrome::icon("MagnifyingGlass", 22.0).flex_none().text_color(p.muted))
                    .child(self.filter.clone())
                    .child(crate::focus_ring::field(&self.filter, 22.0, cx)),
            )
            .children(error.map(|error| div().px(px(6.0)).text_color(p.muted).child(error)))
            .when(empty, |d| d.child(div().px(px(6.0)).text_color(p.muted).child(crate::i18n::tr("No names here match. Search across notes looks inside every note."))))
            .child(
                div()
                    .id("tree")
                    .named(gpui::Role::Tree, crate::i18n::tr("Your files"))
                    .flex_1()
                    .min_h(px(0.0))
                    // Empty space stands for the shown folder itself.
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, window, cx| this.entry_menu(None, event.position, window, cx)))
                    .child(tree),
            )
            .into_any_element();
        let _ = window;
        self.titled_list(folder_name, Some(actions), body, &p)
    }

    fn tree_row(&mut self, row: &Listed, current: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let Listed { path, name, dir: is_dir, depth, open, letters } = row;
        let (is_dir, open, depth) = (*is_dir, *open, *depth);
        let selected = current == Some(path.as_path());
        let clicked = path.clone();
        let entry = path.clone();
        let name = name.clone();
        let size = crate::theme::ui(crate::theme::LABEL);
        let indent = 8.0 + 20.0 * depth as f32;
        let width = f32::from(self.list_width()) - 16.0;
        let cut = super::outline::truncated(window, &name, size, if selected { 600.0 } else { 400.0 }, width - indent - 6.0 - 20.0 - 16.0 - 18.0);
        let bold = HighlightStyle { font_weight: Some(FontWeight(800.0)), underline: Some(UnderlineStyle { thickness: px(1.0), ..Default::default() }), ..Default::default() };
        let label = StyledText::new(name.clone()).with_highlights(marked(&name, letters).into_iter().map(|range| (range, bold)));
        let icon = match (is_dir, open) {
            (true, true) => "FolderOpen",
            (true, false) => "Folder",
            _ => "File",
        };
        let tip = name.clone();
        let line = div()
            .id(SharedString::from(format!("row-{}", path.display())))
            .named(gpui::Role::TreeItem, name.clone())
            .aria_level(depth + 1)
            .aria_selected(selected)
            .when(is_dir, |d| d.aria_expanded(open))
            .relative()
            .ui_row()
            .items_center()
            .gap(px(9.0))
            .h(px(36.0))
            .ui_padding(px(indent), px(6.0))
            .rounded(px(12.0))
            .cursor_pointer()
            .text_size(size)
            .text_color(p.text)
            .when(selected, |d| d.bg(p.surface_high).font_weight(FontWeight(600.0)))
            .when(selected, |d| {
                d.child(div().absolute().top(px(9.0)).bottom(px(9.0)).w(px(3.0)).rounded(px(3.0)).bg(p.primary).when(crate::i18n::rtl(), |d| d.right_0()).when(!crate::i18n::rtl(), |d| d.left_0()))
            })
            .when(!selected, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
            .child(crate::chrome::icon(icon, 20.0).flex_none().text_color(if is_dir || selected { p.primary } else { p.muted }))
            .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
            .when(is_dir, |d| d.child(crate::motion::chevron(path, !open, p.muted)))
            .when(cut, |d| d.tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone(), 4.0)).into()))
            .key_focus_keeping(p.primary)
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.entry_menu(Some((entry.clone(), is_dir)), event.position, window, cx);
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if is_dir {
                    crate::motion::turned(&clicked);
                    if !is_expanded(&clicked) {
                        crate::motion::opened(&clicked);
                    }
                    set_expanded(&clicked, !is_expanded(&clicked), cx);
                    cx.notify();
                } else {
                    this.open_listed(&clicked, window, cx);
                }
            }));
        // Every row takes the same pitch, a pixel between grounds.
        crate::motion::arriving(path, div().w_full().h(px(37.0)).pb(px(1.0)).child(line))
    }
}

/// One shown row of the tree.
struct Listed {
    path: PathBuf,
    name: SharedString,
    dir: bool,
    depth: usize,
    open: bool,
    letters: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree(paths: &[&str]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for path in paths {
            let full = root.path().join(path);
            if path.ends_with('/') {
                fs::create_dir_all(&full).unwrap();
            } else {
                fs::create_dir_all(full.parent().unwrap()).unwrap();
                fs::write(&full, "x").unwrap();
            }
        }
        root
    }

    fn names(nodes: &[Node], query: &str, open: bool) -> Vec<String> {
        let mut shown = Vec::new();
        rows(nodes, query, &|_| open, 0, &mut shown);
        shown.into_iter().map(|row| row.node.name.clone()).collect()
    }

    #[test]
    fn keeps_empty_and_text_folders_and_hides_asset_trees() {
        let root = tree(&["top.md", "assets/a.png", "code/src/main.rs", "empty/", "text/only.TXT", "course/week1/n.reze", ".git/x.md"]);
        let found = scan(root.path(), MAX_WALK);
        assert_eq!(names(&found.nodes, "", false), ["course", "empty", "text", "top.md"]);
    }

    #[test]
    fn filtering_hides_folders_that_do_not_match() {
        let root = tree(&["signals/a.md", "other/signals.md", "sig.md"]);
        let found = scan(root.path(), MAX_WALK);
        let shown = names(&found.nodes, "sig", true);
        assert!(shown.contains(&"sig.md".to_owned()) && shown.contains(&"signals".to_owned()));
        assert!(!shown.contains(&"other".to_owned()));
    }

    #[test]
    fn a_note_shows_its_folder_inside_the_workspace_when_it_belongs() {
        let note = Path::new("/d/Anime/ECE.md");
        assert_eq!(location_for(Some(Path::new("/d")), note), Some(("/d".into(), "/d/Anime".into())));
        assert_eq!(location_for(Some(Path::new("/x")), note), Some(("/d/Anime".into(), "/d/Anime".into())));
        assert_eq!(location_for(None, note), Some(("/d/Anime".into(), "/d/Anime".into())));
    }

    #[test]
    fn matched_letters_become_joined_byte_ranges() {
        assert_eq!(marked("é-ab", &[0, 2, 3]), [0..2, 3..5]);
    }

    #[test]
    fn collapsing_forgets_only_what_is_under_the_folder() {
        let mut list = vec!["/a".to_owned(), "/a/b".to_owned(), "/ab".to_owned()];
        assert!(forget_under(&mut list, Path::new("/a")));
        assert_eq!(list, ["/ab"]);
        assert!(!forget_under(&mut list, Path::new("/a")));
    }

    #[test]
    fn expanded_folders_are_remembered_once() {
        let mut list = Vec::new();
        assert!(remember(&mut list, "/a".into(), true));
        assert!(!remember(&mut list, "/a".into(), true));
        assert!(remember(&mut list, "/a".into(), false));
        assert!(list.is_empty());
    }
}
