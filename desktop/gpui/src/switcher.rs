//! Quick switcher (Ctrl/Cmd+P): jump to any note by name, or type `>` for
//! commands, as the GTK build's (`linux-gtk/src/quick_switcher.rs`). The
//! ranking and the folder walk are reze-document's, shared by every desktop.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{
    div, prelude::*, px, svg, Animation, AnimationExt, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, MouseButton, ScrollHandle, SharedString, Subscription, Window,
};
use reze_document::switcher::{rank, walk_with, Candidate, MAX_RESULTS};

use crate::motion;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

pub enum Choice {
    Note(PathBuf),
    Command(String),
}

pub enum SwitcherEvent {
    Chosen(Choice),
    Dismissed,
}

pub struct QuickSwitcher {
    field: Entity<TextField>,
    items: Vec<Candidate>,
    shown: Vec<(usize, Vec<usize>)>,
    selected: usize,
    palette: Palette,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<SwitcherEvent> for QuickSwitcher {}

pub fn is_note(path: &Path) -> bool {
    crate::workspace_tree::note_path(path)
}

/// Commands for the `>` list: the shared shortcut table's actions this app
/// answers, with their keys.
pub fn commands() -> Vec<Candidate> {
    let mut commands = vec![
        Candidate::command(crate::i18n::tr("Export PDF…"), "export_pdf", String::new()),
        Candidate::command(crate::i18n::tr("Share note"), "share", String::new()),
        Candidate::command(crate::i18n::tr("Review LaTeX repairs"), "review_repairs", String::new()),
        Candidate::command(crate::i18n::tr("Toggle light and dark theme"), "toggle_theme", String::new()),
        Candidate::command(crate::i18n::tr("Show or hide formatting buttons"), "format_buttons", crate::note_view::dock::toggle_keys().to_owned()),
        Candidate::command(crate::i18n::tr("Move to new window"), "detach_tab", String::new()),
        Candidate::command(crate::i18n::tr("Insert image or file…"), "insert_media", String::new()),
        Candidate::command(crate::i18n::tr("Open folder…"), "open_folder", String::new()),
        Candidate::command(crate::i18n::tr("Show or hide the sidebar"), "toggle_sidebar", String::new()),
    ];
    commands.extend(reze_services::shortcuts::SHORTCUTS
        .iter()
        .filter(|shortcut| {
            !matches!(shortcut.id, "quick_switcher" | "find_next" | "find_previous" | "undo" | "redo")
                && !shortcut.id.starts_with("tab_")
                && crate::actions::app_action(shortcut.id).is_some()
        })
        .map(|shortcut| Candidate::command(crate::i18n::tr(shortcut.label), shortcut.id, crate::actions::keys(shortcut.id))));
    commands
}

impl QuickSwitcher {
    pub fn new(known: Vec<Candidate>, folder: Option<PathBuf>, palette: Palette, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = TextField::new(crate::i18n::tr("Go to note… (> for commands)"), cx);
            field.set_colors(palette.text, palette.muted, palette.primary);
            field.size = 17.5;
            field
        });
        let subscription = cx.subscribe_in(&field, window, Self::field_event);
        // Open tabs and recent notes come first; the folder walk joins them.
        let mut known = known;
        known.sort_by_key(|item| !item.open);
        let mut items: Vec<Candidate> = Vec::new();
        for item in known {
            match items.iter_mut().find(|other| other.path == item.path) {
                Some(other) => {
                    other.open |= item.open;
                    other.active |= item.active;
                    other.recent = other.recent.or(item.recent);
                }
                None => items.push(item),
            }
        }
        items.extend(commands());
        if let Some(folder) = folder {
            cx.spawn(async move |this, cx| {
                let root = folder.clone();
                let walked = cx
                    .background_executor()
                    .spawn(async move {
                        walk_with(&root, is_note, |_| {}).into_iter().map(|path| path.canonicalize().unwrap_or(path)).collect::<Vec<_>>()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    for path in walked {
                        if !this.items.iter().any(|item| item.action.is_none() && item.path == path) {
                            this.items.push(Candidate::new(path, Some(&folder)));
                        }
                    }
                    this.refresh(cx);
                });
            })
            .detach();
        }
        let mut this = Self { field, items, shown: Vec::new(), selected: 0, palette, scroll: ScrollHandle::new(), _subscription: subscription };
        this.refresh(cx);
        window.focus(&this.field.focus_handle(cx), cx);
        this
    }

    fn query(&self, cx: &App) -> String {
        self.field.read(cx).text.clone()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        self.shown = rank(&self.items, &query);
        self.selected = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn field_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed(_) => self.refresh(cx),
            FieldEvent::Submit { .. } => self.choose(self.selected, cx),
            FieldEvent::Escape => cx.emit(SwitcherEvent::Dismissed),
            FieldEvent::Up => self.step(-1, cx),
            FieldEvent::Down => self.step(1, cx),
            // GTK moves eight rows.
            FieldEvent::PageUp => self.step(-8, cx),
            FieldEvent::PageDown => self.step(8, cx),
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = stepped(self.selected, by, self.shown.len());
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(item) = self.shown.get(row).and_then(|(index, _)| self.items.get(*index)) else { return };
        let choice = match &item.action {
            Some(action) => Choice::Command(action.clone()),
            None => Choice::Note(item.path.clone()),
        };
        cx.emit(SwitcherEvent::Chosen(choice));
    }

    fn status(&self, cx: &App) -> String {
        let query = self.query(cx);
        let rows = self.shown.len();
        if query.trim_start().starts_with('>') {
            return match rows {
                0 => crate::i18n::tr("No command matches.").into(),
                1 => crate::i18n::tr("1 command").into(),
                count => crate::i18n::trf("{count} commands", &[("count", &count.to_string())]),
            };
        }
        let total = self.items.iter().filter(|item| item.action.is_none()).count();
        match (query.trim().is_empty(), rows) {
            (true, _) if total == 1 => crate::i18n::tr("1 note · open and recent first").into(),
            (true, _) => crate::i18n::trf("{total} notes · open and recent first", &[("total", &total.to_string())]),
            // GTK names its own shortcut; this computer's goes in its place.
            (false, 0) => crate::i18n::tr("No note name matches. Ctrl+Shift+F searches inside notes.").replace("Ctrl+Shift+F", &search_keys()),
            (false, 1) => crate::i18n::tr("1 note").into(),
            (false, count) if count >= MAX_RESULTS => crate::i18n::trf("Best {count} of many", &[("count", &MAX_RESULTS.to_string())]),
            (false, count) => crate::i18n::trf("{count} notes", &[("count", &count.to_string())]),
        }
    }
}

/// The row `by` rows from `selected` among `rows`, stopping at the ends.
fn stepped(selected: usize, by: isize, rows: usize) -> usize {
    selected.saturating_add_signed(by).min(rows.saturating_sub(1))
}

#[test]
fn paging_stops_at_the_ends() {
    assert_eq!(stepped(0, 8, 20), 8);
    assert_eq!(stepped(15, 8, 20), 19);
    assert_eq!(stepped(3, -8, 20), 0);
    assert_eq!(stepped(0, 1, 1), 0);
}

fn search_keys() -> String {
    crate::actions::keys("search_folder")
}

/// The name with matched letters in bold and underlined.
fn marked_name(name: &str, letters: &[usize], p: &Palette) -> impl IntoElement {
    let mut row = div().ui_row().min_w(px(0.0)).overflow_hidden().whitespace_nowrap();
    let mut run = String::new();
    let mut bold = false;
    let flush = |row: gpui::Div, run: &mut String, bold: bool| {
        if run.is_empty() {
            return row;
        }
        let text = std::mem::take(run);
        let piece = div().child(text);
        row.child(if bold { piece.font_weight(FontWeight(800.0)).underline() } else { piece })
    };
    for (index, letter) in name.chars().enumerate() {
        let hit = letters.contains(&index);
        if hit != bold {
            row = flush(row, &mut run, bold);
            bold = hit;
        }
        run.push(letter);
    }
    row = flush(row, &mut run, bold);
    row.text_color(p.text).text_size(crate::theme::ui(crate::theme::MENU))
}

impl Render for QuickSwitcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        // Said only when the list has nothing to show for itself.
        let status = self.shown.is_empty().then(|| self.status(cx));
        // Ten rows, or what a short window leaves.
        let room = (f32::from(window.viewport_size().height) - 260.0).clamp(132.0, 10.0 * 44.0);
        let mut list = div().id("switcher-list").role(gpui::Role::ListBox).track_scroll(&self.scroll).flex().flex_col().gap(px(1.0)).max_h(px(room)).overflow_y_scroll();
        for (row, (index, letters)) in self.shown.iter().enumerate() {
            let Some(item) = self.items.get(*index) else { continue };
            let selected = row == self.selected;
            let note = item.action.is_none();
            let (icon, name, folder, trailing) = if note {
                let trailing = if item.active {
                    crate::i18n::tr("Current")
                } else if item.open {
                    crate::i18n::tr("Open")
                } else {
                    ""
                };
                ("File", item.name.strip_suffix(".md").unwrap_or(&item.name), item.parent.clone(), trailing.to_owned())
            } else {
                ("Keyboard", item.name.as_str(), String::new(), item.hint.clone())
            };
            let ink = if selected { p.on_secondary_container } else { p.muted };
            let entry = div()
                .id(("switcher-row", row))
                .named(gpui::Role::ListBoxOption, item.name.clone())
                .aria_description(if note { folder.clone() } else { trailing.clone() })
                .aria_selected(selected)
                .flex_none()
                .ui_row()
                .items_center()
                .gap(px(12.0))
                .h(px(43.0))
                .px(px(16.0))
                .rounded(px(if selected { 21.0 } else { 12.0 }))
                .cursor_pointer()
                .when(selected, |d| d.bg(p.secondary_container).font_weight(FontWeight(600.0)))
                .when(!selected, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                .child(svg().path(SharedString::from(format!("icons/{icon}.svg"))).size(px(22.0)).flex_none().text_color(ink))
                .child(
                    div()
                        .ui_row()
                        .items_center()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(12.0))
                        .child(marked_name(name, letters, &p))
                        .when(!folder.is_empty(), |d| {
                            d.child(div().min_w(px(0.0)).text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight::NORMAL).text_color(p.muted).truncate().child(folder.clone()))
                        }),
                )
                .when(!trailing.is_empty(), |d| {
                    d.child(div().flex_none().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).text_color(ink).child(trailing.clone()))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(row, cx)));
            // A note's full path on hover, as GTK.
            let entry = entry.when(note, |entry| {
                let path = SharedString::from(item.path.display().to_string());
                entry.tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(path.clone(), 4.0)).into())
            });
            list = list.child(entry);
        }
        let hint = format!("↑↓ choose, Enter opens, {} searches inside notes", search_keys());
        let card = div()
            .id("quick-switcher")
            .dialog(crate::i18n::tr("Quick switcher"))
            .w(px(640.0))
            .max_w(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pt(px(16.0))
            .px(px(14.0))
            .pb(px(14.0))
            .rounded(px(28.0))
            .border_1()
            .border_color(p.outline)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(12.0))
                    .flex_none()
                    .h(px(54.0))
                    .px(px(18.0))
                    .rounded_full()
                    .bg(p.surface)
                    .relative()
                    .child(svg().path("icons/MagnifyingGlass.svg").size(px(24.0)).text_color(p.muted))
                    .child(div().flex_1().child(self.field.clone()))
                    .child(crate::focus_ring::field(&self.field, 26.0, cx)),
            )
            .children(status.map(|status| div().px(px(8.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(status)))
            .child(list)
            .child(div().px(px(8.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(hint))
            .with_animation(
                "switcher-in",
                Animation::new(Duration::from_millis(motion::MEDIUM)).with_easing(motion::emphasized_decelerate),
                |el, delta| el.opacity(delta).mt(px(-18.0 * (1.0 - delta))),
            );
        let card = crate::glass::frosted(card, 28.0, p.surface_mid(), crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(10.0, 30.0, 0.3));
        let scrimmed = div()
            .id("switcher-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .justify_center()
            .items_start()
            .pt(px(110.0))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(SwitcherEvent::Dismissed)))
            .child(card);
        crate::glass::frosted(scrimmed, 0.0, Palette::alpha(gpui::black(), 0.28), 1.0)
    }
}

impl Focusable for QuickSwitcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}
