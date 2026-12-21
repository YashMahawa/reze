//! The side pane's "Recent notes" (GTK's `recent.rs` `panel` and
//! `row_menu`): at most twelve, pinned first, the folder after each name,
//! pin and remove on hover, Clear for the unpinned ones, the full path on
//! hover and a right-click menu.

use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{div, px, svg, AnyElement, ClickEvent, Context, FontWeight, HighlightStyle, MouseButton, MouseDownEvent, Pixels, Point, SharedString, StyledText, Window};

use super::popup::Item;
use super::Workspace;
use crate::i18n::UiLayout;
use crate::palette::Palette;

/// A row's pitch in GTK; the list shows six whole ones.
const ROW: f32 = 40.0;

/// The row's text, and where its quieter folder part lies.
fn row_line(name: &str, folder: &str) -> (String, std::ops::Range<usize>) {
    let line = format!("{name}  {folder}");
    let end = line.len();
    (line, name.len()..end)
}

/// The list as last read, and `crate::recent::changes()` then.
#[derive(Default)]
pub(super) struct RecentList {
    read_at: Option<u64>,
    notes: Vec<(PathBuf, bool)>,
}

/// A note's file name and its folder's, to tell same-named notes apart.
fn labels(note: &Path) -> (String, String) {
    let name = |path: Option<&Path>| path.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (name(Some(note)), name(note.parent()))
}

impl Workspace {
    /// After a change here: every window's panel shows it.
    fn recent_changed(&mut self, cx: &mut Context<Self>) {
        cx.refresh_windows();
        cx.notify();
    }

    fn recent_menu(&mut self, note: PathBuf, pinned: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::i18n::tr;
        let (open, pin, remove) = (note.clone(), note.clone(), note);
        let items = vec![
            Item::new("recent-open", tr("Open note"), move |this, window, cx| this.open_within(&open, window, cx)),
            Item::new("recent-pin-item", if pinned { tr("Unpin note") } else { tr("Pin note") }, move |this, _, cx| {
                crate::recent::toggle_pin(&pin);
                this.recent_changed(cx);
            }),
            Item::new("recent-remove-item", tr("Remove from recent"), move |this, _, cx| {
                crate::recent::forget(&remove);
                this.recent_changed(cx);
            })
            .section(),
            Item::new("recent-clear-item", tr("Clear recent notes"), |this, _, cx| {
                crate::recent::clear();
                this.recent_changed(cx);
            }),
        ];
        self.open_menu(at, items, window, cx);
    }

    /// The panel, or nothing while the list is empty.
    pub(super) fn recent_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::i18n::tr;
        let changes = crate::recent::changes();
        if self.recent.read_at != Some(changes) {
            self.recent.notes = crate::recent::entries();
            self.recent.read_at = Some(changes);
        }
        if self.recent.notes.is_empty() {
            return None;
        }
        let p = self.palette.clone();
        let clearable = self.recent.notes.iter().any(|(_, pinned)| !pinned);
        let tooltip = |text: SharedString| {
            move |_: &mut Window, cx: &mut gpui::App| -> gpui::AnyView { cx.new(|_| crate::tooltip::Tooltip(text.clone())).into() }
        };
        let header = div()
            .ui_row()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().ui_padding(px(6.0), px(0.0)).font_weight(FontWeight(660.0)).text_color(p.text).child(tr("Recent notes")))
            // Only unpinned notes clear; with none left the button goes.
            .when(clearable, |d| {
                d.child(
                    div()
                        .id("recent-clear")
                        .h(px(28.0))
                        .px(px(10.0))
                        .ui_row()
                        .items_center()
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .text_size(crate::theme::ui(15.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(Palette::alpha(p.text, 0.72))
                        .hover(|s| s.bg(p.surface_high))
                        .tab_index(0)
                        .focus_visible(|s| s.bg(p.surface_high))
                        .tooltip(tooltip(tr("Clear recent notes (pinned notes stay)").into()))
                        .child(tr("Clear"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            crate::recent::clear();
                            this.recent_changed(cx);
                        })),
                )
            });
        let rows: Vec<_> = self
            .recent
            .notes
            .iter()
            .enumerate()
            .map(|(index, (note, pinned))| {
                let pinned = *pinned;
                let (name, folder) = labels(note);
                let group = SharedString::from(format!("recent-row-{index}"));
                let (open, pin, remove, menu) = (note.clone(), note.clone(), note.clone(), note.clone());
                let action = |id: &'static str, icon: &'static str, shown: bool, ink: gpui::Hsla, label: SharedString| {
                    div()
                        .id((id, index))
                        .size(px(32.0))
                        .flex_none()
                        .ui_row()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .when(!shown, |d| d.invisible().group_hover(group.clone(), |s| s.visible()))
                        .hover(|s| s.bg(p.surface_high))
                        .tab_index(0)
                        .focus_visible(|s| s.visible().bg(p.surface_high))
                        .tooltip(tooltip(label))
                        .child(svg().path(icon).size(px(16.0)).text_color(ink))
                };
                div()
                    .id(("recent-row", index))
                    .group(group.clone())
                    .ui_row()
                    .flex_none()
                    .h(px(ROW))
                    .items_center()
                    .gap(px(2.0))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.recent_menu(menu.clone(), pinned, event.position, window, cx);
                    }))
                    .child(
                        div()
                            .id(("recent-file", index))
                            .flex_1()
                            .min_w(px(0.0))
                            .h(px(36.0))
                            .px(px(8.0))
                            .ui_row()
                            .items_center()
                            .gap(px(8.0))
                            .rounded(px(12.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.surface_high))
                            .tab_index(0)
                            .focus_visible(|s| s.bg(p.surface_high))
                            .tooltip(tooltip(note.display().to_string().into()))
                            .child({
                                // One line cut once at its end, as GTK's label.
                                let (line, quiet) = row_line(&name, &folder);
                                let faint = HighlightStyle { color: Some(Palette::alpha(p.text, 0.55)), ..Default::default() };
                                div().flex_1().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text)
                                    .child(StyledText::new(line).with_highlights([(quiet, faint)]))
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_within(&open, window, cx))),
                    )
                    .child(
                        action("recent-pin", "icons/PushPin.svg", pinned, if pinned { p.primary } else { p.text }, if pinned { tr("Unpin note") } else { tr("Pin note") }.into())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                crate::recent::toggle_pin(&pin);
                                this.recent_changed(cx);
                            })),
                    )
                    .child(
                        action("recent-remove", "icons/X.svg", false, p.text, tr("Remove from recent").into()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            crate::recent::forget(&remove);
                            this.recent_changed(cx);
                        })),
                    )
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.0))
                .pt(px(10.0))
                .border_t_1()
                .border_color(Palette::alpha(p.outline, 0.6))
                .child(header)
                .child(div().id("recent-list").flex().flex_col().max_h(px(ROW * 6.0)).overflow_y_scroll().children(rows))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_follows_the_name_quietly() {
        let (line, quiet) = row_line("é.md", "Sem 3");
        assert_eq!(&line[quiet], "  Sem 3");
    }

    #[test]
    fn a_row_names_the_note_and_its_folder() {
        assert_eq!(labels(Path::new("/a/Sem 3/DC.md")), ("DC.md".into(), "Sem 3".into()));
    }
}
