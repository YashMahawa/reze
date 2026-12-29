//! Search across notes (Ctrl/Cmd+Shift+F), as the GTK build's
//! (`linux-gtk/src/workspace_search.rs`): every note under the workspace
//! folder and the open tabs (their unsaved text first), match case and
//! diagram source options, results grouped by note with the line and a
//! snippet cleaned of Markdown, at most 500 matches and 50 a note. The
//! scan runs in the background; a newer query cancels an older one.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui::{
    div, prelude::*, px, svg, Animation, AnimationExt, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, MouseButton, ScrollHandle, SharedString, Subscription, Window,
};
use regex::Regex;
use reze_document::note_search;

use crate::motion;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

const MAX_RESULTS: usize = 500;
const MAX_PER_NOTE: usize = 50;
const MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub line: usize,
    /// Byte range of the match in the note's text.
    pub span: Range<usize>,
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub skipped: usize,
    pub limited: bool,
}

pub struct Query {
    pub text: String,
    pub case: bool,
    pub diagrams: bool,
}

pub fn scan(snapshots: &[(PathBuf, String)], root: Option<&Path>, query: &Query, cancelled: impl Fn() -> bool) -> Results {
    let mut results = Results::default();
    let pattern = note_search::Query::new(&query.text, query.case, query.diagrams);
    let mut open = HashSet::new();
    for (path, markdown) in snapshots {
        if cancelled() || results.hits.len() >= MAX_RESULTS {
            return results;
        }
        if open.insert(path.as_path()) {
            matches_in(path, markdown, &pattern, query.diagrams, &mut results);
        }
    }
    let mut folders = root.into_iter().map(|root| (root.to_path_buf(), 0)).collect::<Vec<_>>();
    let mut examined = 0;
    while let Some((folder, depth)) = folders.pop() {
        if cancelled() {
            break;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            results.skipped += 1;
            continue;
        };
        for entry in entries {
            if cancelled() {
                return results;
            }
            if examined == MAX_ENTRIES || results.hits.len() >= MAX_RESULTS {
                results.limited = true;
                return results;
            }
            examined += 1;
            let Ok(entry) = entry else {
                results.skipped += 1;
                continue;
            };
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() && depth < 32 {
                folders.push((path, depth + 1));
            } else if kind.is_file() && crate::workspace_tree::note_path(&path) && !open.contains(path.as_path()) {
                match note_text(&path) {
                    Some(markdown) => matches_in(&path, &markdown, &pattern, query.diagrams, &mut results),
                    None => results.skipped += 1,
                }
            }
        }
    }
    results
}

fn note_text(path: &Path) -> Option<String> {
    use reze_portable::{Note, MAX_FILE};
    let file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).ok()?;
    let suffix = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    Note::searchable_text(bytes, suffix).ok()
}

fn matches_in(path: &Path, markdown: &str, query: &note_search::Query, diagrams: bool, results: &mut Results) {
    let limit = MAX_PER_NOTE.min(MAX_RESULTS.saturating_sub(results.hits.len()));
    let (found, more) = query.matches_outside(markdown, limit, |markdown| if diagrams { Vec::new() } else { diagram_lines(markdown) });
    results.limited |= more;
    for hit in found {
        let span = hit.span;
        let start = markdown[..span.start].rfind('\n').map_or(0, |at| at + 1);
        let end = markdown[span.end..].find('\n').map_or(markdown.len(), |at| at + span.end);
        let prefix = &markdown[start..span.start];
        let suffix = markdown[span.end..end].trim_end_matches('\r');
        let left = prefix.char_indices().rev().nth(75).map_or(0, |(index, _)| index);
        let right = suffix.char_indices().nth(95).map_or(suffix.len(), |(index, _)| index);
        results.hits.push(Hit {
            path: path.to_path_buf(),
            line: hit.line,
            before: prefix[left..].into(),
            matched: markdown[span.clone()].into(),
            after: suffix[..right].into(),
            span,
        });
    }
}

/// A snippet without Markdown's syntax: emphasis and code marks, a line's
/// heading, quote or list marker, and links reduced to their text.
pub fn clean_snippet(text: &str, line_start: bool) -> String {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static MARKER: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
    let marker = MARKER.get_or_init(|| Regex::new(r"^\s*(?:(?:#{1,6}|>|[-*+](?:\s+\[[ xX]\])?|\d+[.)])\s+)+").unwrap());
    let text = if line_start { marker.replace(text, "") } else { text.into() };
    let text = link.replace_all(&text, "$1");
    text.replace("**", "").replace("__", "").replace("~~", "").replace('`', "")
}

/// The lines of `markdown` that are a diagram's source.
fn diagram_lines(markdown: &str) -> Vec<Range<usize>> {
    let (mut lines, mut fence, mut offset) = (Vec::new(), None, 0);
    for line in markdown.split_inclusive('\n') {
        let end = offset + line.len();
        if in_diagram(line, &mut fence) {
            lines.push(offset..end);
        }
        offset = end;
    }
    lines
}

fn in_diagram(line: &str, fence: &mut Option<(char, usize, bool)>) -> bool {
    let line = line.trim_start();
    if let Some((delimiter, width, diagram)) = *fence {
        let closing = line.chars().take_while(|&symbol| symbol == delimiter).count();
        if closing >= width && line[closing..].trim().is_empty() {
            *fence = None;
        }
        return diagram;
    }
    if let Some(delimiter @ ('`' | '~')) = line.chars().next() {
        let width = line.chars().take_while(|&symbol| symbol == delimiter).count();
        if width >= 3 {
            let name = line[width..].split_whitespace().next().unwrap_or_default();
            let diagram = ["svg", "mermaid"].iter().any(|&kind| kind.eq_ignore_ascii_case(name));
            *fence = Some((delimiter, width, diagram));
            return diagram;
        }
    }
    false
}

// ---- The panel ----------------------------------------------------------------

pub enum SearchEvent {
    Open(Hit),
    Dismissed,
}

pub struct FolderSearch {
    field: Entity<TextField>,
    root: Option<PathBuf>,
    snapshots: Arc<Vec<(PathBuf, String)>>,
    case: bool,
    diagrams: bool,
    generation: Arc<AtomicU64>,
    searching: bool,
    results: Results,
    palette: Palette,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<SearchEvent> for FolderSearch {}

impl FolderSearch {
    pub fn new(
        root: Option<PathBuf>,
        snapshots: Vec<(PathBuf, String)>,
        initial: String,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            let mut field = TextField::new(crate::i18n::tr("Find text in notes"), cx);
            field.set_colors(palette.text, palette.muted, palette.primary);
            field.size = 17.0;
            field.set_text(&initial, cx);
            field
        });
        let subscription = cx.subscribe_in(&field, window, Self::field_event);
        window.focus(&field.focus_handle(cx), cx);
        let mut this = Self {
            field,
            root,
            snapshots: Arc::new(snapshots),
            case: false,
            diagrams: false,
            generation: Arc::new(AtomicU64::new(0)),
            searching: false,
            results: Results::default(),
            palette,
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        };
        this.search(cx);
        this
    }

    fn field_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed(_) => self.search(cx),
            FieldEvent::Submit { .. } => {
                if let Some(hit) = self.results.hits.first().cloned() {
                    cx.emit(SearchEvent::Open(hit));
                }
            }
            FieldEvent::Escape => cx.emit(SearchEvent::Dismissed),
            _ => {}
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text.clone();
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if text.trim().is_empty() || text.len() > 1000 {
            self.results = Results::default();
            self.searching = false;
            cx.notify();
            return;
        }
        self.searching = true;
        cx.notify();
        let query = Query { text, case: self.case, diagrams: self.diagrams };
        let (snapshots, root, counter) = (self.snapshots.clone(), self.root.clone(), self.generation.clone());
        cx.spawn(async move |this, cx| {
            // A short pause, so typing doesn't start a scan per letter.
            cx.background_executor().timer(Duration::from_millis(120)).await;
            if counter.load(Ordering::SeqCst) != generation {
                return;
            }
            let check = counter.clone();
            let results = cx
                .background_executor()
                .spawn(async move { scan(&snapshots, root.as_deref(), &query, || check.load(Ordering::SeqCst) != generation) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation.load(Ordering::SeqCst) == generation {
                    this.results = results;
                    this.searching = false;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn status(&self, cx: &App) -> String {
        if self.field.read(cx).text.len() > 1000 {
            return crate::i18n::tr("Search text is too long.").into();
        }
        if self.searching {
            return crate::i18n::tr("Searching…").into();
        }
        if self.field.read(cx).text.trim().is_empty() {
            return match &self.root {
                Some(_) => crate::i18n::tr("Searches every note in the workspace folder and the open tabs.").into(),
                None => crate::i18n::tr("Searches the open notes. Open a folder to search it too.").into(),
            };
        }
        let mut message = match self.results.hits.len() {
            0 => crate::i18n::tr("No matches").to_owned(),
            1 => crate::i18n::tr("1 match").to_owned(),
            count => crate::i18n::trf("{count} matches", &[("count", &count.to_string())]),
        };
        if self.results.limited {
            message.push_str(" · ");
            message.push_str(crate::i18n::tr("Refine the search for more specific results"));
        }
        if self.results.skipped > 0 {
            message.push_str(" · ");
            message.push_str(&crate::i18n::trf("{count} files or folders could not be read", &[("count", &self.results.skipped.to_string())]));
        }
        message
    }

    fn chip(&self, id: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>, toggle: fn(&mut Self)) -> impl IntoElement {
        let p = &self.palette;
        div()
            .id(id)
            .named(gpui::Role::CheckBox, label)
            .aria_toggled(gpui::Toggled::from(on))
            .ui_row()
            .items_center()
            .gap(px(6.0))
            .h(px(36.0))
            .px(px(14.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(if on { p.secondary_container } else { p.outline })
            .when(on, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .cursor_pointer()
            .when(on, |d| d.child(svg().path("icons/Check.svg").size(px(16.0)).text_color(p.on_secondary_container)))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                toggle(this);
                this.search(cx);
            }))
    }
}

impl Render for FolderSearch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let status = self.status(cx);
        let mut list = div().id("search-list").track_scroll(&self.scroll).flex().flex_col().max_h(px(440.0)).overflow_y_scroll();
        let hits = &self.results.hits;
        for (index, hit) in hits.iter().enumerate() {
            if index == 0 || hits[index - 1].path != hit.path {
                let name = self
                    .root
                    .as_ref()
                    .and_then(|root| hit.path.strip_prefix(root).ok())
                    .unwrap_or_else(|| Path::new(hit.path.file_name().unwrap_or_default()))
                    .to_string_lossy()
                    .into_owned();
                let count = hits[index..].iter().take_while(|other| other.path == hit.path).count();
                let count = if count == 1 { crate::i18n::tr("1 match").to_owned() } else { crate::i18n::trf("{count} matches", &[("count", &count.to_string())]) };
                let first = hit.clone();
                list = list.child(
                    div()
                        .id(("search-note", index))
                        .named(gpui::Role::Button, name.clone())
                        .ui_row()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(12.0))
                        .pt(px(if index == 0 { 4.0 } else { 14.0 }))
                        .pb(px(6.0))
                        .cursor_pointer()
                        .child(svg().path("icons/File.svg").size(px(22.0)).text_color(p.primary))
                        .child(div().font_weight(FontWeight(700.0)).text_size(crate::theme::ui(crate::theme::LABEL)).child(name))
                        .child(div().text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(p.muted).child(count))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SearchEvent::Open(first.clone())))),
                );
            }
            let target = hit.clone();
            let before = clean_snippet(&hit.before, true).trim_start().to_owned();
            let after = clean_snippet(&hit.after, false);
            list = list.child(
                div()
                    .id(("search-hit", index))
                    .named(gpui::Role::Button, format!("{}: {}{}{}", hit.line, before, hit.matched, after))
                    .ui_row()
                    .items_center()
                    .gap(px(14.0))
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(14.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                    .child(div().w(crate::theme::ui(40.0)).flex_none().text_right().text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(p.muted).child(hit.line.to_string()))
                    .child(
                        div()
                            .ui_row()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(crate::theme::ui(crate::theme::LABEL))
                            .child(div().text_color(p.muted).child(before))
                            .child(
                                div()
                                    .px(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(Palette::alpha(p.primary, 0.22))
                                    .font_weight(FontWeight(700.0))
                                    .child(hit.matched.clone()),
                            )
                            .child(div().text_color(p.muted).child(after)),
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SearchEvent::Open(target.clone())))),
            );
        }
        let card = div()
            .id("folder-search")
            .dialog(crate::i18n::tr("Search across notes"))
            .w(px(700.0))
            .max_w(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .rounded(px(28.0))
            .border_1()
            .border_color(p.outline)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().px(px(6.0)).text_size(crate::theme::ui(crate::theme::TITLE)).font_weight(FontWeight(700.0)).child(crate::i18n::tr("Search across notes")))
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(52.0))
                    .px(px(16.0))
                    .rounded_full()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.primary)
                    .relative()
                    .child(svg().path("icons/MagnifyingGlass.svg").size(px(20.0)).text_color(p.muted))
                    .child(div().flex_1().child(self.field.clone()))
                    .child(crate::focus_ring::field(&self.field, 26.0, cx)),
            )
            .child(
                div()
                    .ui_row()
                    .gap(px(8.0))
                    .child(self.chip("search-case", crate::i18n::tr("Match case"), self.case, cx, |this| this.case = !this.case))
                    .child(self.chip("search-diagrams", crate::i18n::tr("Diagram source"), self.diagrams, cx, |this| this.diagrams = !this.diagrams)),
            )
            .child(div().px(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(SharedString::from(status)))
            .child(list)
            .with_animation(
                "search-in",
                Animation::new(Duration::from_millis(motion::MEDIUM)).with_easing(motion::emphasized_decelerate),
                |el, delta| el.opacity(delta).mt(px(-18.0 * (1.0 - delta))),
            );
        let card = crate::glass::frosted(card, 28.0, p.surface_high, crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(10.0, 30.0, 0.3));
        let scrimmed = div()
            .id("search-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .justify_center()
            .items_start()
            .pt(px(96.0))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(SearchEvent::Dismissed)))
            .child(card);
        crate::glass::frosted(scrimmed, 0.0, Palette::alpha(gpui::black(), 0.28), 1.0)
    }
}

impl Focusable for FolderSearch {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_drop_markdown_syntax() {
        assert_eq!(clean_snippet("## The **bold** and `code` of ", true), "The bold and code of ");
        assert_eq!(clean_snippet("> - [x] see [the docs](https://x.y) and ![a cat](cat.png)", true), "see the docs and a cat");
        assert_eq!(clean_snippet(" - not a marker mid-line", false), " - not a marker mid-line");
    }

    #[test]
    fn hits_carry_byte_spans_and_skip_diagram_source() {
        let query = note_search::Query::new("cat", false, false);
        let mut results = Results::default();
        let text = "é cat\n```mermaid\ncat\n```\nCat";
        matches_in(Path::new("a.md"), text, &query, false, &mut results);
        let spans: Vec<_> = results.hits.iter().map(|hit| (hit.line, &text[hit.span.clone()])).collect();
        assert_eq!(spans, vec![(1, "cat"), (5, "Cat")]);
        // A chart's words and an inline drawing's are the note's own.
        let mut results = Results::default();
        matches_in(Path::new("a.md"), "```reze-chart\ncat\n```\n<svg>cat</svg>\n```svg\ncat\n```", &query, false, &mut results);
        assert_eq!(results.hits.iter().map(|hit| hit.line).collect::<Vec<_>>(), vec![2, 4]);
    }
}
