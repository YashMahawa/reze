//! "Review LaTeX repairs", as the GTK build's (`linux-gtk/src/repair_panel.rs`):
//! reze-document's validated formula, delimiter and Markdown fixes listed
//! for review, each with its line, the repaired source and the original on
//! request. Nothing changes until they're applied, and applying is one
//! undo step.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, Animation, AnimationExt, ClickEvent, Context, EventEmitter, FontWeight, IntoElement,
    MouseButton, SharedString, Window,
};
use gpui_material_components::{Checkbox, CheckboxState};
use reze_document::repair::Repair;

use crate::focus_ring::KeyFocus;
use crate::motion;
use crate::palette::Palette;

/// Whether the wrench has anything to offer (GTK's `watch_button`).
pub fn fixable(text: &str) -> bool {
    !reze_document::repair::suggest_repairs(text).is_empty()
}

#[test]
fn the_wrench_greys_out_for_a_clean_note() {
    assert!(!fixable("# A note\n\nPlain words and $x^2$.\n"));
}

pub const NOTHING_TO_FIX: &str = "Nothing to fix: the formulas and Markdown in this note look fine.";

pub enum RepairEvent {
    /// Apply these repairs (indices into `repairs`), made against `text`.
    Apply,
    Dismissed,
}

pub struct RepairPanel {
    pub text: String,
    pub repairs: Vec<Repair>,
    pub chosen: Vec<bool>,
    originals: HashSet<usize>,
    palette: Palette,
}

impl EventEmitter<RepairEvent> for RepairPanel {}

impl RepairPanel {
    pub fn new(text: String, repairs: Vec<Repair>, palette: Palette) -> Self {
        let chosen = vec![true; repairs.len()];
        Self { text, repairs, chosen, originals: HashSet::new(), palette }
    }

    pub fn selected(&self) -> Vec<&Repair> {
        self.repairs.iter().zip(&self.chosen).filter_map(|(repair, &on)| on.then_some(repair)).collect()
    }

    fn code(&self, text: &str) -> impl IntoElement {
        let p = &self.palette;
        div()
            .px(px(14.0))
            .py(px(10.0))
            .rounded(px(12.0))
            .bg(p.code_bg)
            .text_color(p.code_text)
            .font_family(crate::fonts::MONO)
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .child(text.to_owned())
    }

    fn pill(&self, id: &'static str, label: &'static str, cx: &mut Context<Self>, on: bool) -> impl IntoElement {
        let p = &self.palette;
        div()
            .id(id)
            .named(gpui::Role::Button, label)
            .h(px(36.0))
            .px(px(16.0))
            .ui_row()
            .items_center()
            .rounded_full()
            .bg(p.secondary_container)
            .text_color(p.on_secondary_container)
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(label)
            .key_focus(p.primary)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.chosen.iter_mut().for_each(|value| *value = on);
                cx.notify();
            }))
    }
}

impl Render for RepairPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let total = self.repairs.len();
        let selected = self.chosen.iter().filter(|&&on| on).count();
        let mut list = div().id("repair-list").flex().flex_col().gap(px(10.0)).max_h(px(520.0)).overflow_y_scroll();
        for (index, repair) in self.repairs.iter().enumerate() {
            let line = self.text[..repair.from.min(self.text.len())].matches('\n').count() + 1;
            let state = if self.chosen[index] { CheckboxState::Checked } else { CheckboxState::Unchecked };
            let weak = cx.entity().downgrade();
            let open = self.originals.contains(&index);
            let item = div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(14.0))
                .rounded(px(18.0))
                .bg(p.surface)
                .border_1()
                .border_color(if self.chosen[index] { Palette::alpha(p.primary, 0.45) } else { p.outline })
                .child(
                    div()
                        .ui_row()
                        .items_start()
                        .gap(px(10.0))
                        .child(
                            Checkbox::new(("repair-check", index), SharedString::from(crate::i18n::trf("Apply repair {number}", &[("number", &(index + 1).to_string())])), state)
                                .show_label(false)
                                .on_change(move |next, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.chosen[index] = next == CheckboxState::Checked;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().font_weight(FontWeight(650.0)).text_size(crate::theme::ui(crate::theme::LABEL)).child(crate::i18n::tr(repair.reason)))
                                .child(div().text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(p.muted).child(crate::i18n::trf("Line {line}", &[("line", &line.to_string())]))),
                        ),
                )
                .child(self.code(&repair.after))
                .child(
                    div()
                        .id(("repair-original", index))
                        .named(gpui::Role::Button, if open { crate::i18n::tr("Hide original") } else { crate::i18n::tr("Original source") })
                        .text_size(crate::theme::ui(crate::theme::LABEL))
                        .text_color(p.primary)
                        .font_weight(FontWeight(650.0))
                        .cursor_pointer()
                        .child(if open { crate::i18n::tr("Hide original") } else { crate::i18n::tr("Original source") })
                        .key_focus(p.primary)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if !this.originals.remove(&index) {
                                this.originals.insert(index);
                            }
                            cx.notify();
                        })),
                )
                .when(open, |d| {
                    d.child(
                        div().child(self.code(&repair.before)).with_animation(
                            ("repair-reveal", index),
                            Animation::new(Duration::from_millis(motion::SHORT)).with_easing(motion::emphasized_decelerate),
                            |el, delta| el.opacity(delta),
                        ),
                    )
                });
            list = list.child(item);
        }
        let apply_label = if selected == 1 { crate::i18n::tr("Apply 1 repair").to_owned() } else { crate::i18n::trf("Apply {count} repairs", &[("count", &selected.to_string())]) };
        let card = div()
            .id("repair-panel")
            .dialog(crate::i18n::tr("Review LaTeX repairs"))
            .w(px(760.0))
            .max_w(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(24.0))
            .rounded(px(28.0))
            .border_1()
            .border_color(p.outline)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_size(crate::theme::ui(crate::theme::TITLE)).font_weight(FontWeight(700.0)).child(crate::i18n::tr("Review LaTeX repairs")))
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::trf("{selected} of {total} selected", &[("selected", &selected.to_string()), ("total", &total.to_string())])))
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).child(
                crate::i18n::tr("Review validated formula, delimiter and Markdown changes before applying. Code, links and currency are protected."),
            ))
            .child(div().ui_row().gap(px(8.0)).child(self.pill("repair-all", crate::i18n::tr("Select all"), cx, true)).child(self.pill("repair-none", crate::i18n::tr("Select none"), cx, false)))
            .child(list)
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().flex_1().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr("No changes until you apply")))
                    .child(
                        div()
                            .id("repair-cancel")
                            .named(gpui::Role::Button, crate::i18n::tr("Cancel"))
                            .h(px(44.0))
                            .px(px(20.0))
                            .ui_row()
                            .items_center()
                            .rounded_full()
                            .text_color(p.primary)
                            .cursor_pointer()
                            .child(crate::i18n::tr("Cancel"))
                            .key_focus(p.primary)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RepairEvent::Dismissed))),
                    )
                    .child(
                        div()
                            .id("repair-apply")
                            .named(gpui::Role::Button, apply_label.clone())
                            .h(px(44.0))
                            .px(px(22.0))
                            .ui_row()
                            .items_center()
                            .rounded_full()
                            .bg(if selected > 0 { p.primary } else { Palette::alpha(p.text, 0.12) })
                            .text_color(if selected > 0 { p.on_primary } else { Palette::alpha(p.text, 0.38) })
                            .font_weight(FontWeight(650.0))
                            .when(selected > 0, |d| {
                                d.cursor_pointer().hover(|s| s.opacity(0.92)).key_focus(p.primary).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RepairEvent::Apply)))
                            })
                            .child(apply_label),
                    ),
            )
            .with_animation(
                "repair-in",
                Animation::new(Duration::from_millis(motion::MEDIUM)).with_easing(motion::emphasized_decelerate),
                |el, delta| el.opacity(delta).mt(px(-18.0 * (1.0 - delta))),
            );
        let card = crate::glass::frosted(card, 28.0, p.surface_high, crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(10.0, 30.0, 0.3));
        let scrimmed = div()
            .id("repair-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .justify_center()
            .items_start()
            .pt(px(80.0))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(RepairEvent::Dismissed)))
            .child(card);
        crate::glass::frosted(scrimmed, 0.0, Palette::alpha(gpui::black(), 0.32), 1.0)
    }
}
