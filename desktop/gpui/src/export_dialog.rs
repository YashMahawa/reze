//! The export sheet, as GTK's (`linux-gtk/src/exports.rs`): an M3
//! connected button group for the format (PDF, Portable, Markdown, ZIP),
//! what each gives, and for PDF its page and text options, kept in GTK's
//! PDF options file. Share opens it on Portable and offers the copy to
//! other apps when it's ready.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, Animation, AnimationExt, App, ClickEvent, Context, Entity, EventEmitter, FontWeight,
    IntoElement, MouseButton, SharedString, Subscription, UniformListScrollHandle, Window,
};
use gpui_material_components::{SliderEvent, Slider, SliderState, SliderValue};
use serde_json::{json, Value};

use crate::export::{Format, PAPER};
use crate::focus_ring::KeyFocus;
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
    /// The pill whose list is open.
    open: Option<&'static str>,
    scroll: UniformListScrollHandle,
    group: crate::connected::State,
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
            open: None,
            scroll: Default::default(),
            group: Default::default(),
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
            Format::Zip => ("ZIP", "FloppyDisk"),
        };
        let ink = if on { p.on_primary } else { p.text };
        let hover = Palette::alpha(p.text, 0.07);
        div()
            .id(("export-format", index))
            .named(gpui::Role::RadioButton, label)
            .aria_toggled(gpui::Toggled::from(on))
            .flex_1()
            .min_w(px(0.0))
            .h(px(46.0))
            .ui_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .map(|d| if on { d.rounded_full() } else { crate::connected::shaped(d, index, Format::ALL.len()) })
            .relative()
            .text_color(ink)
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .font_weight(FontWeight(600.0))
            .cursor_pointer()
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .child(crate::connected::place(&self.group, index))
            .child(crate::chrome::icon(icon, 20.0).flex_none().text_color(ink))
            .child(div().min_w(px(0.0)).truncate().child(label))
            .key_focus(p.primary)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.format = format;
                cx.notify();
            }))
    }

    fn section(&self, title: &'static str, rows: Vec<gpui::Div>) -> gpui::Div {
        let count = rows.len();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(3.0))
            .child(
                div()
                    .px(px(6.0))
                    .pt(px(4.0))
                    .pb(px(4.0))
                    .text_size(crate::theme::ui(crate::theme::LABEL))
                    .font_weight(FontWeight(700.0))
                    .text_color(self.palette.primary)
                    .child(title),
            )
            .children(rows.into_iter().enumerate().map(|(index, row)| crate::export_dialog::carded(row, index, count, 16.0, &self.palette)))
    }

    fn row(title: &'static str) -> gpui::Div {
        div()
            .flex_none()
            .ui_row()
            .items_center()
            .gap(px(14.0))
            .min_h(px(52.0))
            .ui_padding(px(18.0), px(16.0))
            .text_size(crate::theme::ui(crate::theme::MENU))
            .font_weight(FontWeight(600.0))
            .child(div().flex_1().min_w(px(0.0)).child(title))
    }

    fn dropdown(&self, id: &'static str, title: &'static str, options: Vec<(SharedString, SharedString)>, chosen: &str, pick: impl Fn(&mut Self, SharedString) + 'static, cx: &mut Context<Self>) -> gpui::Div {
        let weak = cx.entity().downgrade();
        let toggle: crate::dropdown::Toggle = std::rc::Rc::new(move |open, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open = open.then_some(id);
                cx.notify();
            });
        });
        let weak = cx.entity().downgrade();
        let pick: crate::dropdown::Pick = std::rc::Rc::new(move |value, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                pick(this, value);
                cx.notify();
            });
        });
        let pill = crate::dropdown::Dropdown { id, title: title.into(), options: std::rc::Rc::new(options), chosen: chosen.to_owned().into(), open: self.open == Some(id), scroll: &self.scroll, height: 38.0 }
            .element(&self.palette, toggle, pick);
        Self::row(title).child(pill)
    }

    fn slider(&self, number: &Number, cx: &App) -> gpui::Div {
        let (suffix, digits) = (number.suffix, number.digits);
        let value = Self::value(number, cx);
        Self::row(number.title)
            // The component pads its track 8 px a side.
            .child(div().flex_none().w(px(240.0)).child(div().w(px(256.0)).ml(px(-8.0)).child(
                Slider::new(SharedString::from(format!("export-{}", number.key)), number.title, &number.state)
                    .show_stop_indicators(false)
                    .format_value(move |value| SharedString::from(format!("{value:.digits$}{suffix}"))),
            )))
            .child(div().flex_none().w(crate::theme::ui(64.0)).text_right().text_size(crate::theme::ui(crate::theme::LABEL)).child(SharedString::from(format!("{value:.digits$}{suffix}"))))
    }

    /// A switch in its row; what it does is told on hover.
    fn switch(&self, id: &'static str, title: &'static str, about: &'static str, on: bool, set: impl Fn(&mut Self, bool) + 'static, cx: &mut Context<Self>) -> gpui::Div {
        let weak = cx.entity().downgrade();
        let control = gpui_material_components::Switch::new(id, title, on).show_label(false).on_change(move |next, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                set(this, next);
                cx.notify();
            });
        });
        Self::row(title).child(
            div()
                .id((id, 9usize))
                .flex_none()
                .child(control)
                .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(about.into(), 4.0)).into()),
        )
    }
}

/// Row `index` of `count` in a card stack: round at the stack's ends, tight
/// between.
pub(crate) fn carded(row: gpui::Div, index: usize, count: usize, outer: f32, p: &Palette) -> gpui::Div {
    let top = px(if index == 0 { outer } else { 5.0 });
    let bottom = px(if index + 1 == count { outer } else { 5.0 });
    row.bg(p.surface_high).rounded_t(top).rounded_b(bottom)
}

// The shell of GTK's `chrome::dialog`, shared by every centred dialog.

/// A dialog's width: the one asked for, 21 px clear of each side.
pub(crate) fn dialog_width(wanted: f32, window: f32) -> f32 {
    wanted.min((window - 42.0).max(260.0))
}

/// The dimming behind a dialog (`glass.rs` `Backdrop`).
pub(crate) fn scrim(p: &Palette) -> gpui::Hsla {
    gpui::Rgba { r: 0.03, g: 0.02, b: 0.02, a: if p.dark { 0.5 } else { 0.34 } }.into()
}

/// The card: `.modal-panel` on the frosted surface.
pub(crate) fn sheet(p: &Palette, width: f32) -> gpui::Div {
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .rounded(px(27.0))
        .overflow_hidden()
        .border_1()
        .border_color(p.outline)
        .text_color(p.text)
}

/// The surface under a [`sheet`], applied once the card is built.
pub(crate) fn frost_sheet(card: impl IntoElement, p: &Palette) -> crate::glass::Frosted {
    crate::glass::frosted(card, 27.0, p.glass_low(), crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(16.0, 45.0, 0.42))
}

/// `.modal-heading`: the title centred, the close button at its end.
pub(crate) fn heading(title: impl Into<SharedString>, close: impl IntoElement) -> gpui::Div {
    div()
        .ui_row()
        .items_center()
        .px(px(15.0))
        .py(px(10.0))
        .child(div().w(px(44.0)).flex_none())
        .child(div().flex_1().min_w(px(0.0)).text_center().truncate().text_size(crate::theme::ui(crate::theme::TITLE)).font_weight(FontWeight(650.0)).child(title.into()))
        .child(div().w(px(44.0)).flex_none().child(close))
}

/// GTK's entrance: the card springs up 34 px while fading in from 0.45.
/// Still with Expressive motion off.
pub(crate) fn enter(card: gpui::Stateful<gpui::Div>, id: &'static str) -> gpui::AnyElement {
    if !crate::theme::expressive() {
        return card.mt(px(14.0)).into_any_element();
    }
    let seconds = reze_document::motion::SPRING_SECONDS;
    card.with_animation(id, Animation::new(Duration::from_secs_f64(seconds)), move |el, delta| {
        let value = reze_document::motion::spring(f64::from(delta) * seconds) as f32;
        el.mt(px((14.0 + 34.0 * (1.0 - value)).max(0.0))).opacity((0.45 + value * 0.55).clamp(0.0, 1.0))
    })
    .into_any_element()
}

#[test]
fn a_dialog_stays_inside_a_narrow_window() {
    assert_eq!(dialog_width(640.0, 1280.0), 640.0);
    assert_eq!(dialog_width(640.0, 500.0), 458.0);
    assert_eq!(dialog_width(640.0, 200.0), 260.0);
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let viewport = window.viewport_size();
        let width = dialog_width(640.0, viewport.width.into());
        let options_height = (f32::from(viewport.height) - 250.0).clamp(200.0, 620.0);
        let (hint, action) = match self.format {
            Format::Portable => (crate::i18n::tr("Editable Markdown and its images in one .reze file."), if self.sharing { crate::i18n::tr("Prepare share copy") } else { crate::i18n::tr("Export Reze…") }),
            Format::Markdown => (crate::i18n::tr("Editable Markdown with an accompanying assets folder."), crate::i18n::tr("Export Markdown…")),
            Format::Zip => (crate::i18n::tr("Markdown, images and SVG diagrams in one archive."), crate::i18n::tr("Export ZIP…")),
            Format::Pdf => (crate::i18n::tr("A print-ready PDF with vector maths and diagrams."), crate::i18n::tr("Export PDF…")),
        };
        let chosen = Format::ALL.iter().position(|format| *format == self.format).unwrap_or(0);
        let mut formats = div()
            .flex_none()
            .ui_row()
            .gap(px(crate::connected::GAP))
            .child(crate::connected::ground(&self.group, (0..Format::ALL.len()).collect(), chosen, p.secondary_container, p.primary));
        for (index, format) in Format::ALL.into_iter().enumerate() {
            formats = formats.child(self.format_button(index, format, cx));
        }
        let pdf = (self.format == Format::Pdf).then(|| {
            let papers = PAPER.iter().map(|(key, name)| (SharedString::from(*key), SharedString::from(crate::i18n::tr(name)))).collect();
            let paper = self.dropdown("export-paper", crate::i18n::tr("Page size"), papers, &self.paper, |this, key| this.paper = key.to_string(), cx);
            let fonts = self.fonts.iter().map(|name| (SharedString::from(name.clone()), SharedString::from(name.clone()))).collect();
            let font = self.dropdown("export-font", crate::i18n::tr("Document font"), fonts, &self.family, |this, name| this.family = name.to_string(), cx);
            let numbers_on = self.switch("export-page-numbers", crate::i18n::tr("Page numbers"), crate::i18n::tr("Centred in the footer of every page."), self.page_numbers, |this, on| this.page_numbers = on, cx);
            let themed = self.switch("export-themed", crate::i18n::tr("Light Material theme"), crate::i18n::tr("Page, code and callouts tinted with the theme accent instead of plain white."), self.themed, |this, on| this.themed = on, cx);
            div()
                .id("export-options")
                .flex()
                .flex_col()
                .gap(px(9.0))
                .max_h(px(options_height))
                .overflow_y_scroll()
                .child(self.section(crate::i18n::tr("Page"), vec![paper, self.slider(&self.numbers[0], cx)]))
                .child(self.section(crate::i18n::tr("Text"), vec![font, self.slider(&self.numbers[1], cx), self.slider(&self.numbers[2], cx), self.slider(&self.numbers[3], cx)]))
                .child(self.section(crate::i18n::tr("Extras"), vec![numbers_on, themed]))
        });
        let title = if self.sharing { crate::i18n::tr("Share note") } else { crate::i18n::tr("Export note") };
        let close = crate::chrome::icon_button("export-close", "X", crate::i18n::tr("Close"), &p, crate::chrome::act(cx, |_, _, cx| cx.emit(ExportEvent::Dismissed)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(9.0))
            .px(px(24.0))
            .pt(px(16.0))
            .pb(px(18.0))
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .h(px(40.0))
                    .child(div().flex_1().min_w(px(0.0)).truncate().text_size(crate::theme::ui(crate::theme::HEADLINE)).font_weight(FontWeight(700.0)).child(title))
                    .child(close),
            )
            .child(formats)
            .child(div().px(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(hint))
            .children(pdf)
            .child(
                div()
                    .ui_row()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(4.0))
                    .text_size(crate::theme::ui(crate::theme::MENU))
                    .child(
                        div()
                            .id("export-cancel")
                            .named(gpui::Role::Button, crate::i18n::tr("Cancel"))
                            .h(px(44.0))
                            .px(px(16.0))
                            .ui_row()
                            .items_center()
                            .rounded_full()
                            .font_weight(FontWeight(700.0))
                            .cursor_pointer()
                            .hover({
                                let hover = Palette::alpha(p.text, 0.08);
                                move |s| s.bg(hover)
                            })
                            .child(crate::i18n::tr("Cancel"))
                            .key_focus(p.primary)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ExportEvent::Dismissed))),
                    )
                    .child(
                        div()
                            .id("export-go")
                            .h(px(48.0))
                            .px(px(25.0))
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
            );
        let card = sheet(&p, width)
            .id("export-dialog")
            .dialog(title)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body);
        let scrimmed = div()
            .id("export-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .justify_center()
            .items_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(ExportEvent::Dismissed)))
            .child(crate::glass::frosted(enter(card, "export-in"), 27.0, p.surface_mid(), crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(16.0, 45.0, 0.42)));
        crate::glass::frosted(scrimmed, 0.0, scrim(&p), 1.0)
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
