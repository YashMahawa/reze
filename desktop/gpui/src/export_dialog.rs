//! The export sheet, as GTK's (`linux-gtk/src/exports.rs`): an M3
//! connected button group for the format (PDF, Portable, Markdown, ZIP),
//! what each gives, and for PDF its page and text options, kept in GTK's
//! PDF options file. Share opens it on Portable and offers the copy to
//! other apps when it's ready.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, svg, Animation, AnimationExt, App, ClickEvent, Context, Entity, EventEmitter, FontWeight,
    IntoElement, MouseButton, SharedString, Subscription, Window,
};
use gpui_material_components::{ChoiceOption, ChoiceTile, SliderEvent, SliderState, SliderTile, SliderValue, SwitchTile};
use serde_json::{json, Value};

use crate::export::{Format, PAPER};
use crate::focus_ring::KeyFocus;
use crate::motion;
use crate::palette::Palette;

pub enum ExportEvent {
    Export { format: Format, options: Value, sharing: bool },
    Dismissed,
}

struct Number {
    key: &'static str,
    title: &'static str,
    suffix: &'static str,
    digits: usize,
    state: Entity<SliderState>,
}

pub struct ExportDialog {
    pub format: Format,
    sharing: bool,
    paper: String,
    family: String,
    fonts: Vec<String>,
    numbers: Vec<Number>,
    page_numbers: bool,
    themed: bool,
    palette: Palette,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ExportEvent> for ExportDialog {}

impl ExportDialog {
    pub fn new(sharing: bool, palette: Palette, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = crate::export::saved_options();
        let family = pdf_family(&saved);
        let mut fonts = cx.text_system().all_font_names();
        fonts.retain(|name| !name.starts_with('.'));
        fonts.extend(["Manrope".to_owned(), family.clone()]);
        fonts.sort_unstable();
        fonts.dedup();
        let mut numbers = Vec::new();
        let mut subscriptions = Vec::new();
        for (key, title, suffix, digits, (min, max, step), default) in [
            ("margin", crate::i18n::tr("Margins"), " mm", 0, (4.0, 60.0, 1.0), 14.0),
            ("fontSize", crate::i18n::tr("Text size"), " pt", 1, (5.0, 24.0, 0.5), 10.5),
            ("lineHeight", crate::i18n::tr("Line spacing"), "×", 2, (0.9, 2.2, 0.05), 1.5),
            ("paragraphSpacing", crate::i18n::tr("Paragraph spacing"), " em", 2, (0.0, 3.0, 0.1), 0.65),
        ] {
            let value = saved[key].as_f64().filter(|v| (min..=max).contains(v)).unwrap_or(default) as f32;
            let state = cx.new(|_| SliderState::new().min(min as f32).max(max as f32).step(step as f32).default_value(value));
            subscriptions.push(cx.subscribe_in(&state, window, |_, _, _: &SliderEvent, _, cx| cx.notify()));
            numbers.push(Number { key, title, suffix, digits, state });
        }
        Self {
            format: if sharing { Format::Portable } else { Format::Pdf },
            sharing,
            paper: saved["pageSize"].as_str().filter(|key| PAPER.iter().any(|(k, _)| k == key)).unwrap_or("a4").to_owned(),
            family,
            fonts,
            numbers,
            page_numbers: saved["pageNumbers"].as_bool().unwrap_or(true),
            themed: saved["themed"].as_bool().unwrap_or(false),
            palette,
            _subscriptions: subscriptions,
        }
    }

    fn value(number: &Number, cx: &App) -> f32 {
        match number.state.read(cx).value() {
            SliderValue::Single(value) => value,
            SliderValue::Range(_, value) => value,
        }
    }

    pub fn options(&self, cx: &App) -> Value {
        let mut options = json!({
            "pageSize": self.paper,
            "fontFamily": self.family,
            "pageNumbers": self.page_numbers,
            "themed": self.themed,
            "themeAccent": pdf_accent(&self.palette),
        });
        for number in &self.numbers {
            let value = (Self::value(number, cx) as f64 * 1000.0).round() / 1000.0;
            options[number.key] = json!(value);
        }
        options
    }

    fn format_button(&self, index: usize, format: Format, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.palette;
        let on = format == self.format;
        let (label, icon) = match format {
            Format::Pdf => ("PDF", "File"),
            Format::Portable => (crate::i18n::tr("Portable"), "ShareNetwork"),
            Format::Markdown => ("Markdown", "File"),
            Format::Zip => ("ZIP", "Folder"),
        };
        // M3 connected button group: the ends round, the middles square
        // off, and the chosen one rounds fully.
        let outer = px(24.0);
        let inner = px(8.0);
        let (left, right) = if on { (outer, outer) } else { (if index == 0 { outer } else { inner }, if index == 3 { outer } else { inner }) };
        div()
            .id(("export-format", index))
            .named(gpui::Role::RadioButton, label)
            .aria_toggled(gpui::Toggled::from(on))
            .flex_1()
            .h(px(48.0))
            .ui_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .rounded_tl(left)
            .rounded_bl(left)
            .rounded_tr(right)
            .rounded_br(right)
            .bg(if on { p.primary } else { p.secondary_container })
            .text_color(if on { p.on_primary } else { p.on_secondary_container })
            .font_weight(FontWeight(if on { 700.0 } else { 550.0 }))
            .cursor_pointer()
            .hover(|s| s.opacity(0.92))
            .child(svg().path(SharedString::from(format!("icons/{icon}.svg"))).size(px(18.0)).text_color(if on { p.on_primary } else { p.on_secondary_container }))
            .child(label)
            .key_focus(p.primary)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.format = format;
                cx.notify();
            }))
    }

    fn card(&self, title: &'static str, rows: Vec<gpui::AnyElement>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(20.0))
            .overflow_hidden()
            .bg(self.palette.surface_low)
            .child(div().px(px(16.0)).pt(px(14.0)).pb(px(4.0)).text_size(crate::theme::ui(14.0)).font_weight(FontWeight(700.0)).text_color(self.palette.primary).child(title))
            .children(rows)
    }
}

/// The accent the PDF's Light Material theme uses: the palette's primary,
/// darkened until text on white stays readable (GTK's pdf_accent).
fn pdf_accent(p: &Palette) -> String {
    let rgba = gpui::Rgba::from(p.primary);
    let (r, g, b) = (rgba.r, rgba.g, rgba.b);
    let lightness = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let scale = if lightness > 0.45 { 0.45 / lightness } else { 1.0 };
    let byte = |value: f32| ((value * scale).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

impl Render for ExportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let (hint, action) = match self.format {
            Format::Portable => (crate::i18n::tr("Editable Markdown and its images in one .reze file."), if self.sharing { crate::i18n::tr("Prepare share copy") } else { crate::i18n::tr("Export Reze…") }),
            Format::Markdown => (crate::i18n::tr("Editable Markdown with an accompanying assets folder."), crate::i18n::tr("Export Markdown…")),
            Format::Zip => (crate::i18n::tr("Markdown, images and SVG diagrams in one archive."), crate::i18n::tr("Export ZIP…")),
            Format::Pdf => (crate::i18n::tr("A print-ready PDF with vector maths and diagrams."), crate::i18n::tr("Export PDF…")),
        };
        let mut formats = div().ui_row().gap(px(4.0));
        for (index, format) in Format::ALL.into_iter().enumerate() {
            formats = formats.child(self.format_button(index, format, cx));
        }
        let pdf = (self.format == Format::Pdf).then(|| {
            let weak = cx.entity().downgrade();
            let paper = ChoiceTile::new("export-paper", crate::i18n::tr("Page size"), PAPER.iter().map(|(key, name)| ChoiceOption::new(*key, crate::i18n::tr(name))), self.paper.clone())
                .on_select(move |key, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.paper = key.to_string();
                        cx.notify();
                    });
                })
                .into_any_element();
            let weak = cx.entity().downgrade();
            let font = ChoiceTile::new("export-font", crate::i18n::tr("Document font"),
                self.fonts.iter().map(|name| ChoiceOption::new(name.clone(), name.clone())), self.family.clone())
                .on_select(move |name, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.family = name.to_string();
                        cx.notify();
                    });
                })
                .into_any_element();
            let slider = |number: &Number, cx: &App| {
                let (suffix, digits) = (number.suffix, number.digits);
                let _ = cx;
                SliderTile::new(SharedString::from(format!("export-{}", number.key)), number.title, &number.state)
                    .format_value(move |value| SharedString::from(format!("{value:.digits$}{suffix}")))
                    .into_any_element()
            };
            let weak = cx.entity().downgrade();
            let numbers_on = SwitchTile::new("export-page-numbers", crate::i18n::tr("Page numbers"), self.page_numbers)
                .supporting(crate::i18n::tr("Centred in the footer of every page."))
                .on_change(move |on, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.page_numbers = on;
                        cx.notify();
                    });
                })
                .into_any_element();
            let weak = cx.entity().downgrade();
            let themed = SwitchTile::new("export-themed", crate::i18n::tr("Light Material theme"), self.themed)
                .supporting(crate::i18n::tr("Page, code and callouts tinted with the theme accent instead of plain white."))
                .on_change(move |on, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.themed = on;
                        cx.notify();
                    });
                })
                .into_any_element();
            div()
                .id("export-options")
                .flex()
                .flex_col()
                .gap(px(12.0))
                .max_h(px(420.0))
                .overflow_y_scroll()
                .child(self.card(crate::i18n::tr("Page"), vec![paper, slider(&self.numbers[0], cx)]))
                .child(self.card(crate::i18n::tr("Text"), vec![font, slider(&self.numbers[1], cx), slider(&self.numbers[2], cx), slider(&self.numbers[3], cx)]))
                .child(self.card(crate::i18n::tr("Extras"), vec![numbers_on, themed]))
        });
        let card = div()
            .id("export-dialog")
            .dialog(if self.sharing { crate::i18n::tr("Share note") } else { crate::i18n::tr("Export note") })
            .w(px(640.0))
            .max_w(gpui::relative(0.94))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(24.0))
            .rounded(px(28.0))
            .bg(p.surface_high)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_size(crate::theme::ui(22.0)).font_weight(FontWeight(700.0)).child(if self.sharing { crate::i18n::tr("Share note") } else { crate::i18n::tr("Export note") }))
            .child(formats)
            .child(div().text_size(crate::theme::ui(14.0)).text_color(p.muted).child(hint))
            .children(pdf)
            .child(
                div()
                    .ui_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("export-cancel")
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
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ExportEvent::Dismissed))),
                    )
                    .child(
                        div()
                            .id("export-go")
                            .h(px(44.0))
                            .px(px(22.0))
                            .ui_row()
                            .items_center()
                            .rounded_full()
                            .bg(p.primary)
                            .text_color(p.on_primary)
                            .font_weight(FontWeight(650.0))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.92))
                            .child(action)
                            .key_focus(p.primary)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let options = this.options(cx);
                                cx.emit(ExportEvent::Export { format: this.format, options, sharing: this.sharing });
                            })),
                    ),
            )
            .with_animation(
                "export-in",
                Animation::new(Duration::from_millis(motion::MEDIUM)).with_easing(motion::emphasized_decelerate),
                |el, delta| el.opacity(delta).mt(px(-18.0 * (1.0 - delta))),
            );
        div()
            .id("export-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .justify_center()
            .items_start()
            .pt(px(70.0))
            .bg(Palette::alpha(gpui::black(), 0.32))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(ExportEvent::Dismissed)))
            .child(card)
    }
}

fn pdf_family(options: &Value) -> String {
    options["fontFamily"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Manrope").to_owned()
}

#[test]
fn pdf_family_respects_the_saved_choice() {
    assert_eq!(pdf_family(&json!({"fontFamily": "Georgia"})), "Georgia");
    assert_eq!(pdf_family(&json!({"fontFamily": " "})), "Manrope");
}
