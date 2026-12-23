//! Settings › Reading font: GTK's `choice::FontField`, a searchable list of
//! the installed families, each shown in its own typeface.
use std::ops::Range;

use gpui::prelude::*;
use gpui::{div, px, uniform_list, Context, Entity, Focusable as _, FontWeight, ScrollStrategy, SharedString, UniformListScrollHandle, WeakEntity, Window};
use gpui_material_components::{button_composition::ButtonPart, ButtonVariant};

use crate::a11y::Named;
use crate::i18n::UiLayout;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};
use crate::workspace::Workspace;

const ROW: f32 = 40.0;
const VISIBLE: f32 = 8.0;

pub struct FontPicker {
    workspace: WeakEntity<Workspace>,
    /// The window's colours, handed over by each Settings render.
    pub palette: Palette,
    query: Entity<TextField>,
    families: Vec<SharedString>,
    shown: Vec<SharedString>,
    /// The row Up, Down and Enter act on.
    marked: usize,
    open: bool,
    scroll: UniformListScrollHandle,
}

/// The families whose name contains `query`, without regard to case.
fn matching(families: &[SharedString], query: &str) -> Vec<SharedString> {
    let query = query.to_lowercase();
    families.iter().filter(|name| name.to_lowercase().contains(&query)).cloned().collect()
}

impl FontPicker {
    pub fn new(workspace: WeakEntity<Workspace>, palette: Palette, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| TextField::new(crate::i18n::tr("Search fonts"), cx));
        cx.subscribe_in(&query, window, Self::query_event).detach();
        Self { workspace, palette, query, families: Vec::new(), shown: Vec::new(), marked: 0, open: false, scroll: UniformListScrollHandle::new() }
    }

    fn query_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed(text) => {
                self.shown = matching(&self.families, text);
                self.marked = 0;
                self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            FieldEvent::Up => self.mark(self.marked.saturating_sub(1)),
            FieldEvent::Down => self.mark(self.marked + 1),
            FieldEvent::PageUp => self.mark(self.marked.saturating_sub(VISIBLE as usize)),
            FieldEvent::PageDown => self.mark(self.marked + VISIBLE as usize),
            FieldEvent::Submit { .. } => {
                if let Some(name) = self.shown.get(self.marked).cloned() {
                    self.choose(&name, window, cx);
                }
            }
            FieldEvent::Escape => self.open = false,
        }
        cx.notify();
    }

    fn mark(&mut self, row: usize) {
        self.marked = row.min(self.shown.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.marked, ScrollStrategy::Nearest);
    }

    fn toggle(&mut self, current: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open = !self.open;
        if self.open {
            let mut families = cx.text_system().all_font_names();
            families.retain(|name| !name.starts_with('.'));
            families.sort_by_key(|name| name.to_lowercase());
            families.dedup();
            self.families = std::iter::once(SharedString::default()).chain(families.into_iter().map(SharedString::from)).collect();
            self.shown = self.families.clone();
            self.marked = self.shown.iter().position(|name| name.eq_ignore_ascii_case(current)).unwrap_or(0);
            self.scroll.scroll_to_item(self.marked, ScrollStrategy::Center);
            self.query.update(cx, |query, cx| query.set_text("", cx));
            let focus = self.query.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn choose(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        let _ = crate::theme::save("readingFont", serde_json::json!(name));
        let _ = self.workspace.update(cx, |workspace, cx| workspace.settings_changed(window, cx));
        cx.notify();
    }

    fn rows(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let p = self.palette.clone();
        let current = crate::reading::family(&crate::theme::load()).unwrap_or_default();
        range
            .filter_map(|row| {
                let name = self.shown.get(row)?.clone();
                let chosen = name.eq_ignore_ascii_case(&current);
                let label: SharedString = if name.is_empty() { crate::i18n::tr("Use default font").into() } else { name.clone() };
                let choice = name.clone();
                Some(
                    div()
                        .id(("font-family", row))
                        .named(gpui::Role::ListBoxOption, label.clone())
                        .h(px(ROW))
                        .w_full()
                        .flex()
                        .items_center()
                        .px(px(14.0))
                        .rounded(px(12.0))
                        .cursor_pointer()
                        .when(row == self.marked, |d| d.bg(Palette::alpha(p.text, 0.08)))
                        .when(chosen, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container).font_weight(FontWeight::SEMIBOLD))
                        .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
                        .when(!name.is_empty(), |d| d.font_family(name.clone()))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| this.choose(&choice, window, cx)))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

impl Render for FontPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let current = crate::reading::family(&crate::theme::load()).unwrap_or_default();
        let label: SharedString = if current.is_empty() { crate::i18n::tr("Use default font").into() } else { current.clone().into() };
        let button = ButtonPart::intrinsic("reading-font", label)
            .height(px(44.0))
            .variant(ButtonVariant::FilledTonal)
            .on_activate(crate::chrome::act(cx, move |this, window, cx| this.toggle(&current, window, cx)));
        let list = self.open.then(|| {
            self.query.update(cx, |query, _| query.set_colors(p.text, p.muted, p.primary));
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(div().h(px(42.0)).w_full().flex().items_center().px(px(16.0)).rounded_full().bg(p.surface_high).child(self.query.clone()))
                .child(uniform_list("font-families", self.shown.len(), cx.processor(Self::rows)).track_scroll(&self.scroll).h(px(ROW * VISIBLE)).w_full())
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(20.0))
            .py(px(14.0))
            .text_color(p.text)
            // The choice at the row's end, as Settings' other choices.
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(div().flex_1().min_w(px(0.0)).text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(600.0)).child(crate::i18n::tr("Reading font")))
                    .child(div().flex_none().child(button)),
            )
            .children(list)
    }
}

#[test]
fn font_search_ignores_case() {
    let families: Vec<SharedString> = ["", "Noto Sans", "Inter"].into_iter().map(SharedString::from).collect();
    assert_eq!(matching(&families, "noto"), vec![SharedString::from("Noto Sans")]);
    assert_eq!(matching(&families, "").len(), 3);
}
