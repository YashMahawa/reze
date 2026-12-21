//! The side pane's Contents (GTK's `outline.rs`): a tree that opens and
//! closes like Android's (everything closed but a note's single top
//! heading), with guide marks, weight stepping down, the full heading on
//! hover when cut short, the section in view marked, and jumps by the
//! heading's place in the Markdown.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use gpui::prelude::*;
use gpui::{div, px, svg, AnyElement, ClickEvent, Context, Entity, EntityId, FontWeight, Pixels, ScrollHandle, SharedString, Window};

use super::{SidebarTab, Workspace};
use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use crate::note_view::NoteView;
use crate::palette::Palette;

#[derive(Debug, PartialEq)]
struct Heading {
    level: u8,
    title: String,
    /// Where it starts in the Markdown.
    offset: usize,
    /// Its `#fragment` id, so an opened section stays open across edits.
    id: String,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Fold {
    /// No sub-sections, or the note's one top heading (always open).
    Plain,
    Open,
    Closed,
}

#[derive(Debug, PartialEq)]
struct Row {
    heading: usize,
    depth: usize,
    fold: Fold,
}

#[derive(Default)]
pub(super) struct OutlineState {
    /// The note and text the headings were read from.
    key: Option<(EntityId, u64)>,
    headings: Vec<Heading>,
    /// The opened sections, per note.
    open: HashMap<EntityId, HashSet<String>>,
    /// The heading of the section in view.
    active: Option<usize>,
    scroll: ScrollHandle,
    /// The marked row should be scrolled into view.
    reveal: bool,
}

fn headings(markdown: &str) -> Vec<Heading> {
    let mut ids = smd_document::anchors::HeadingIds::default();
    smd_document::rich_presentation_html(markdown)
        .iter()
        .filter(|block| block.kind == smd_document::BlockKind::Heading)
        .map(|block| {
            let title: String = block.runs.iter().map(|run| run.text.as_str()).collect::<String>().replace('\n', " ");
            let id = ids.next(&title);
            Heading { level: block.level, offset: block.source_start.or(block.heading_source).unwrap_or(0), title, id }
        })
        .collect()
}

/// GTK's `refresh_rows`: the headings whose parents are all open.
fn rows(headings: &[Heading], open: &HashSet<String>) -> Vec<Row> {
    let top = headings.iter().map(|h| h.level).min().unwrap_or(1);
    let mut tops = headings.iter().enumerate().filter(|(_, h)| h.level == top);
    let root = match (tops.next(), tops.next()) {
        (Some((index, _)), None) => Some(index),
        _ => None,
    };
    let mut parents: Vec<(u8, bool)> = Vec::new();
    let mut shown = Vec::new();
    for (index, heading) in headings.iter().enumerate() {
        while parents.last().is_some_and(|(level, _)| *level >= heading.level) {
            parents.pop();
        }
        let visible = parents.iter().all(|(_, open)| *open);
        let children = headings.get(index + 1).is_some_and(|next| next.level > heading.level);
        let always = root == Some(index);
        let is_open = always || open.contains(&heading.id);
        if visible {
            let fold = if !children || always { Fold::Plain } else if is_open { Fold::Open } else { Fold::Closed };
            shown.push(Row { heading: index, depth: parents.len(), fold });
        }
        parents.push((heading.level, visible && is_open));
    }
    shown
}

/// The last heading at or before `offset`.
fn section_at(headings: &[Heading], offset: usize) -> Option<usize> {
    headings.iter().rposition(|heading| heading.offset <= offset)
}

/// The row of heading `index`, or of its nearest shown parent.
fn row_of(rows: &[Row], index: usize) -> Option<usize> {
    rows.iter().rposition(|row| row.heading <= index)
}

/// Whether `text` in the chrome's font is wider than `available` px, for a
/// tooltip only where a row cuts it short (GTK's `tip_when_truncated`).
pub(super) fn truncated(window: &Window, text: &str, size: Pixels, weight: f32, available: f32) -> bool {
    let mut font = gpui::font(crate::fonts::SANS);
    font.weight = FontWeight(weight);
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(SharedString::from(text.to_owned()), size, &[run], None).width) > available
}

impl Workspace {
    /// A note moved or changed: mark the section now in view.
    pub(super) fn follow_section(&mut self, view: &Entity<NoteView>, cx: &mut Context<Self>) {
        if !self.sidebar || self.sidebar_tab != SidebarTab::Contents || self.current() != Some(view) {
            return;
        }
        let active = section_at(&self.outline.headings, view.read(cx).section_top());
        if active != self.outline.active {
            self.outline.active = active;
            self.outline.reveal = true;
            cx.notify();
        }
    }

    pub(super) fn contents_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let Some(view) = self.current().cloned() else { return div().into_any_element() };
        let note = view.entity_id();
        let (key, top) = {
            let view = view.read(cx);
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            view.text.hash(&mut hasher);
            ((note, hasher.finish()), view.section_top())
        };
        if self.outline.key != Some(key) {
            self.outline.headings = headings(&view.read(cx).text);
            self.outline.reveal |= self.outline.key.map(|(known, _)| known) != Some(note);
            self.outline.key = Some(key);
        }
        self.outline.active = section_at(&self.outline.headings, top);
        let open = self.outline.open.entry(note).or_default();
        let shown = rows(&self.outline.headings, open);
        let marked = self.outline.active.and_then(|index| row_of(&shown, index));
        if std::mem::take(&mut self.outline.reveal) {
            if let Some(row) = marked {
                self.outline.scroll.scroll_to_item(row);
            }
        }
        // The pane less its padding, the chevron and the pill's end.
        let width = f32::from(self.pane_width()) - 24.0 - 10.0 - 34.0 - 10.0;
        let list: Vec<_> = shown
            .into_iter()
            .enumerate()
            .map(|(row, Row { heading: index, depth, fold })| {
                let heading = &self.outline.headings[index];
                let (offset, id) = (heading.offset, heading.id.clone());
                let title = SharedString::from(heading.title.clone());
                let level = heading.level.min(3);
                let here = marked == Some(row);
                let weight = if here { 650.0 } else if level == 1 { 700.0 } else { 450.0 };
                let size = crate::theme::ui(15.0);
                let indent = 16.0 * depth.min(5) as f32;
                let guide = if depth > 0 { 6.0 } else { 0.0 };
                let cut = truncated(window, &title, size, weight, width - indent - guide);
                let tip = title.clone();
                let chevron_tip = crate::i18n::trf(if fold == Fold::Closed { "Expand {title}" } else { "Collapse {title}" }, &[("title", &title)]);
                let toggle = div()
                    .id(("outline-fold", index))
                    .size(px(32.0))
                    .flex_none()
                    .mr(px(2.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(fold != Fold::Plain, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(Palette::alpha(p.text, 0.09)))
                            .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(chevron_tip.clone().into())).into())
                            .child(svg().path("icons/CaretDown.svg").size(px(14.0)).text_color(Palette::alpha(p.text, 0.7)).when(fold == Fold::Closed, |s| {
                                s.with_transformation(gpui::Transformation::rotate(gpui::radians(if crate::i18n::rtl() { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 })))
                            }))
                            .key_focus_keeping(p.primary)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let open = this.outline.open.entry(note).or_default();
                                if !open.remove(&id) {
                                    open.insert(id.clone());
                                }
                                cx.notify();
                            }))
                    });
                let view = view.clone();
                div()
                    .id(("heading", index))
                    .named(gpui::Role::TreeItem, title.clone())
                    .aria_level(usize::from(heading.level))
                    .flex_none()
                    .h(px(36.0))
                    .ui_padding(px(2.0 + indent), px(10.0))
                    .ui_row()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(size)
                    .font_weight(FontWeight(weight))
                    .text_color(if here { p.on_secondary_container } else if level >= 3 { p.muted } else { p.text })
                    .when(here, |d| d.bg(p.secondary_container))
                    .when(!here, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.07))))
                    .when(depth > 0, |d| d.child(div().flex_none().w(px(2.0)).h(px(18.0)).mx(px(2.0)).rounded(px(1.0)).bg(Palette::alpha(p.text, 0.18))))
                    .child(toggle)
                    .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(title))
                    .when(cut, |d| d.tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone())).into()))
                    .key_focus_keeping(p.primary)
                    .on_click(move |_, _, cx| view.update(cx, |view, cx| view.jump_to_offset(offset, cx)))
            })
            .collect();
        div().id("contents").named(gpui::Role::Tree, crate::i18n::tr("Contents")).track_scroll(&self.outline.scroll).size_full().overflow_y_scroll().flex().flex_col().gap(px(2.0)).children(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(markdown: &str, open: &[&str]) -> Vec<(String, usize, Fold)> {
        let headings = headings(markdown);
        let open = open.iter().map(|id| id.to_string()).collect();
        rows(&headings, &open).into_iter().map(|row| (headings[row.heading].title.clone(), row.depth, row.fold)).collect()
    }

    #[test]
    fn sections_start_closed_but_the_single_top_heading() {
        let note = "# Top\n\n## A\n\n### A1\n\n## B\n";
        assert_eq!(shown(note, &[]), [("Top".into(), 0, Fold::Plain), ("A".into(), 1, Fold::Closed), ("B".into(), 1, Fold::Plain)]);
        assert_eq!(shown(note, &["a"])[2], ("A1".into(), 2, Fold::Plain));
    }

    #[test]
    fn the_section_in_view_marks_its_nearest_shown_parent() {
        let note = "# Top\n\n## A\n\n### A1\n\ntext\n";
        let headings = headings(note);
        let at = section_at(&headings, note.len());
        assert_eq!(at, Some(2));
        assert_eq!(row_of(&rows(&headings, &HashSet::new()), 2), Some(1));
    }

    #[test]
    fn repeated_titles_get_their_own_ids() {
        let headings = headings("## Same\n\n## Same\n");
        assert_ne!(headings[0].id, headings[1].id);
        assert_ne!(headings[0].offset, headings[1].offset);
    }
}
