//! The custom theme colour picker (Settings › Appearance), as GTK's
//! `seed_picker.rs` and Android's `SeedColorPicker`: a live light and dark
//! preview, hue, chroma and tone sliders over their own gradients with
//! springy thumbs, suggested swatches, a hex field and Reset. The maths is
//! `seed.rs`, shared with GTK and AppKit.
//!
//! Dragging only moves the preview, sliders and hex field; the app's
//! colours change once a slider is let go, a swatch is picked, or typing in
//! the hex field pauses, as in GTK.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px, relative, rgb, svg, Bounds, ClickEvent, Context,
    Entity, EventEmitter, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Task, Window,
};

use crate::i18n::tr;
use crate::palette::Palette;
use crate::seed::{self, Hct, Rgb};
use crate::text_field::{FieldEvent, TextField};

const TRACK: f32 = 14.0;
const THUMB: f32 = 28.0;
const GROWN: f32 = 1.35;
const SPRING: Duration = Duration::from_millis(320);

/// Hue, chroma and tone: (title, max).
const SLIDERS: [(&str, f64); 3] = [("Hue", 359.0), ("Chroma", 120.0), ("Tone", 100.0)];

pub enum SeedEvent {
    /// Save this seed as the accent.
    Apply(Rgb),
    /// Back to Reze red.
    Reset,
}

pub struct SeedPicker {
    pub palette: Palette,
    /// The requested values: chroma beyond sRGB stays where it was put.
    hct: Hct,
    /// The saved seed.
    seed: Rgb,
    dragging: Option<usize>,
    /// When each thumb last started to grow or shrink, from what scale to
    /// what.
    springs: [Option<(Instant, f32, f32)>; 3],
    tracks: [Rc<Cell<Bounds<Pixels>>>; 3],
    hex: Entity<TextField>,
    hex_error: bool,
    settle: Option<Task<()>>,
    syncing: bool,
    _hex_events: gpui::Subscription,
}

impl EventEmitter<SeedEvent> for SeedPicker {}

/// Six hex digits, with or without `#`.
pub fn parse(text: &str) -> Option<Rgb> {
    let text = text.trim().to_ascii_lowercase();
    let hex = if text.starts_with('#') { text } else { format!("#{text}") };
    seed::seed_of(&hex)
}

fn color(rgb_value: Rgb) -> Hsla {
    rgb(rgb_value).into()
}

impl SeedPicker {
    pub fn new(palette: Palette, start: Rgb, cx: &mut Context<Self>) -> Self {
        let hex = cx.new(|cx| TextField::new("#386aaf", cx));
        hex.update(cx, |field, cx| {
            field.set_colors(palette.text, palette.muted, palette.primary);
            field.show_text(&seed::hex(start), cx);
        });
        let events = cx.subscribe(&hex, |this: &mut Self, field, event: &FieldEvent, cx| match event {
            FieldEvent::Changed(text) => this.typed(text.clone(), cx),
            FieldEvent::Submit { .. } => {
                this.settle = None;
                let text = field.read(cx).text.clone();
                match parse(&text) {
                    Some(rgb_value) => this.adopt(rgb_value, true, cx),
                    None => this.sync_hex(cx),
                }
            }
            _ => {}
        });
        Self {
            palette,
            hct: Hct::of(start),
            seed: start,
            dragging: None,
            springs: [None; 3],
            tracks: Default::default(),
            hex,
            hex_error: false,
            settle: None,
            syncing: false,
            _hex_events: events,
        }
    }

    /// The seed now chosen outside the picker (Settings reopened, a reset).
    pub fn show(&mut self, rgb_value: Rgb, cx: &mut Context<Self>) {
        if rgb_value != self.seed && self.dragging.is_none() && self.settle.is_none() {
            self.seed = rgb_value;
            self.hct = Hct::of(rgb_value);
            self.sync_hex(cx);
        }
    }

    fn shown(&self) -> Rgb {
        self.hct.rgb()
    }

    fn value(&self, part: usize) -> f64 {
        match part {
            0 => self.hct.hue,
            1 => self.hct.chroma,
            _ => self.hct.tone,
        }
    }

    fn set_value(&mut self, part: usize, value: f64) {
        let value = value.clamp(0.0, SLIDERS[part].1).round();
        match part {
            0 => self.hct.hue = value,
            1 => self.hct.chroma = value,
            _ => self.hct.tone = value,
        }
    }

    fn sync_hex(&mut self, cx: &mut Context<Self>) {
        let text = seed::hex(self.shown());
        self.syncing = true;
        self.hex.update(cx, |field, cx| field.show_text(&text, cx));
        self.syncing = false;
        self.hex_error = false;
        cx.notify();
    }

    /// A seed from outside the sliders (swatch, hex field).
    fn adopt(&mut self, rgb_value: Rgb, entry: bool, cx: &mut Context<Self>) {
        self.hct = Hct::of(rgb_value);
        if self.seed != rgb_value {
            self.seed = rgb_value;
            cx.emit(SeedEvent::Apply(rgb_value));
        }
        if entry {
            self.sync_hex(cx);
        }
        cx.notify();
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown();
        if shown != self.seed {
            self.seed = shown;
            cx.emit(SeedEvent::Apply(shown));
        }
        self.sync_hex(cx);
    }

    /// Typing in the hex field: preview at once, recolour the app when
    /// typing pauses (or on Enter), not on every keystroke.
    fn typed(&mut self, text: String, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        match parse(&text) {
            Some(rgb_value) => {
                self.hex_error = false;
                self.settle = None;
                if rgb_value != self.seed {
                    self.hct = Hct::of(rgb_value);
                    self.settle = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(600)).await;
                        let _ = this.update(cx, |picker, cx| {
                            picker.settle = None;
                            picker.adopt(rgb_value, false, cx);
                        });
                    }));
                }
            }
            // Only complain once the field could be complete.
            None => self.hex_error = text.trim().trim_start_matches('#').len() >= 6,
        }
        cx.notify();
    }

    fn press(&mut self, part: usize, x: Pixels, cx: &mut Context<Self>) {
        self.dragging = Some(part);
        // A press or release in mid-spring turns round from where the thumb
        // is, as GTK's oscillator does, not from the far end.
        self.springs[part] = Some((Instant::now(), self.scale(part).0, GROWN));
        self.drag(x, cx);
    }

    fn drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(part) = self.dragging else { return };
        let bounds = self.tracks[part].get();
        let inner = (f32::from(bounds.size.width) - THUMB).max(1.0);
        let fraction = ((f32::from(x) - f32::from(bounds.origin.x) - THUMB / 2.0) / inner).clamp(0.0, 1.0);
        let fraction = if crate::i18n::rtl() { 1.0 - fraction } else { fraction };
        self.set_value(part, f64::from(fraction) * SLIDERS[part].1);
        let text = seed::hex(self.shown());
        self.syncing = true;
        self.hex.update(cx, |field, cx| field.show_text(&text, cx));
        self.syncing = false;
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(part) = self.dragging.take() {
            self.springs[part] = Some((Instant::now(), self.scale(part).0, 1.0));
            self.commit(cx);
        }
    }

    /// The thumb's scale, sprung towards 1 or `GROWN`; `true` while moving.
    fn scale(&self, part: usize) -> (f32, bool) {
        match self.springs[part] {
            None => (1.0, false),
            Some((since, from, to)) => {
                let t = (since.elapsed().as_secs_f32() / SPRING.as_secs_f32()).min(1.0);
                (from + (to - from) * crate::motion::spring(t), t < 1.0)
            }
        }
    }

    /// The gradient a slider sits on, from the current colour.
    fn stops(&self, part: usize) -> Vec<Rgb> {
        let hct = self.hct;
        let tone = hct.tone.clamp(35.0, 75.0);
        let chroma = hct.chroma.max(30.0);
        match part {
            0 => (0..13).map(|i| seed::solve(f64::from(i) * 30.0, chroma, tone)).collect(),
            1 => (0..9).map(|i| seed::solve(hct.hue, f64::from(i) * 15.0, tone)).collect(),
            _ => (0..11).map(|i| seed::solve(hct.hue, hct.chroma, f64::from(i) * 10.0)).collect(),
        }
    }

    fn label(&self, part: usize) -> String {
        match part {
            0 => format!("{}°", self.hct.hue.round()),
            1 => format!("{}", Hct::of(self.shown()).chroma.round()),
            _ => format!("{}", self.hct.tone.round()),
        }
    }

    fn slider(&self, part: usize, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.palette;
        let stops = self.stops(part);
        let mut track = div().absolute().left_0().right_0().top(px((36.0 - TRACK) / 2.0)).h(px(TRACK)).rounded_full().overflow_hidden().ui_row();
        // The thumb stops half its width short of each end, so the colours
        // do too: the one under the thumb is the one it picks.
        let cap = |stop: u32| div().flex_none().w(px(THUMB / 2.0)).h_full().bg(color(stop));
        let rtl = crate::i18n::rtl();
        track = track.child(cap(stops[0]).map(|d| if rtl { d.rounded_r_full() } else { d.rounded_l_full() }));
        for pair in stops.windows(2) {
            // Right to left, the row is reversed and each gradient with it.
            let segment = div().flex_1().h_full().bg(linear_gradient(if rtl { 270.0 } else { 90.0 }, linear_color_stop(color(pair[0]), 0.0), linear_color_stop(color(pair[1]), 1.0)));
            track = track.child(segment);
        }
        // Content isn't clipped to the rounded track, so the ends round themselves.
        track = track.child(cap(stops[stops.len() - 1]).map(|d| if rtl { d.rounded_l_full() } else { d.rounded_r_full() }));
        let fraction = (self.value(part) / SLIDERS[part].1).clamp(0.0, 1.0) as f32;
        let (scale, moving) = self.scale(part);
        if moving {
            window.request_animation_frame();
        }
        let size = THUMB * scale;
        let thumb = div()
            .absolute()
            .when(!rtl, |d| d.left(relative(fraction)).ml(px(-size / 2.0)))
            .when(rtl, |d| d.right(relative(fraction)).mr(px(-size / 2.0)))
            .top(px(18.0 - size / 2.0))
            .size(px(size))
            .rounded_full()
            .bg(color(self.shown()))
            .border(px(3.0))
            .border_color(p.surface)
            .shadow_sm();
        let bounds = self.tracks[part].clone();
        let weak = cx.entity().downgrade();
        let recorder = canvas(
            move |area, _, _| bounds.set(area),
            move |_, _, window, _| {
                let (moved, up) = (weak.clone(), weak.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = moved.update(cx, |picker, cx| {
                            if picker.dragging == Some(part) {
                                picker.drag(event.position.x, cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = up.update(cx, |picker, cx| {
                            if picker.dragging == Some(part) {
                                picker.release(cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        // A screen reader's step up or down.
        let stepper = cx.entity().downgrade();
        let step = |by: f64| {
            let picker = stepper.clone();
            move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                let _ = picker.update(cx, |picker, cx| {
                    picker.set_value(part, picker.value(part) + by);
                    picker.commit(cx);
                });
            }
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .ui_row()
                    .justify_between()
                    .text_size(crate::theme::ui(crate::theme::LABEL))
                    .child(div().text_color(p.text).child(tr(SLIDERS[part].0)))
                    .child(div().text_color(p.muted).child(self.label(part))),
            )
            .child(
                div()
                    .id(("seed-slider", part))
                    .named(gpui::Role::Slider, tr(SLIDERS[part].0))
                    .aria_numeric_value(self.value(part))
                    .aria_min_numeric_value(0.0)
                    .aria_max_numeric_value(SLIDERS[part].1)
                    .aria_numeric_value_step(1.0)
                    .on_a11y_action(gpui::AccessibleAction::Increment, step(1.0))
                    .on_a11y_action(gpui::AccessibleAction::Decrement, step(-1.0))
                    .relative()
                    .w_full()
                    .h(px(36.0))
                    .cursor_pointer()
                    .child(recorder)
                    .child(track)
                    .child(div().absolute().top_0().bottom_0().left(px(THUMB / 2.0)).right(px(THUMB / 2.0)).child(thumb))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| this.press(part, event.position.x, cx))),
            )
    }

    /// A light and a dark card in the seed's colours, as GTK and Android.
    fn preview(&self) -> impl IntoElement {
        let shown = self.shown();
        let card = |dark: bool| {
            let s = seed::colors(shown, dark);
            let pill = |fill: Rgb, ink: Rgb| {
                div().w(px(52.0)).h(px(30.0)).rounded_full().bg(color(fill)).ui_row().items_center().justify_center().text_size(px(16.0)).font_weight(FontWeight(600.0)).text_color(color(ink)).child("Aa")
            };
            div()
                .flex_1()
                .min_h(px(112.0))
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .rounded(px(20.0))
                .bg(color(s.surface))
                .border_1()
                .border_color(color(s.outline_variant))
                .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).text_color(color(s.on_surface)).child(tr(if dark { "Dark" } else { "Light" })))
                .child(
                    div()
                        .ui_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(pill(s.primary, s.on_primary))
                        .child(pill(s.secondary_container, s.on_secondary_container))
                        .child(div().ml(px(2.0)).size(px(16.0)).rounded_full().bg(color(s.tertiary))),
                )
                .child(div().text_size(px(18.0)).font_weight(FontWeight(600.0)).text_color(color(s.primary)).child("Aa"))
        };
        div().ui_row().gap(px(8.0)).child(card(false)).child(card(true))
    }
}

impl Render for SeedPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let adjusted = seed::primary_tone(self.hct.tone, p.dark);
        let moved = (adjusted - self.hct.tone).abs() >= 1.0;
        let mut swatches = div().ui_row().flex_wrap().gap(px(6.0));
        for (index, hex) in seed::SUGGESTED.iter().enumerate() {
            let value = seed::seed_of(hex).unwrap_or(0);
            let ink = if seed::contrast(0xffffff, value) >= 4.5 { gpui::white() } else { gpui::black() };
            let on = value == self.seed;
            swatches = swatches.child(
                div()
                    .id(("seed-swatch", index))
                    .named(gpui::Role::RadioButton, seed::hex(value))
                    .aria_toggled(gpui::Toggled::from(on))
                    .size(px(40.0))
                    .rounded_full()
                    .bg(color(value))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.88))
                    .when(on, |d| d.child(svg().path("icons/Check.svg").size(px(18.0)).text_color(ink)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.adopt(value, true, cx))),
            );
        }
        let reset = div()
            .id("seed-reset")
            .named(gpui::Role::Button, tr("Reset"))
            .h(px(40.0))
            .px(px(18.0))
            .ui_row()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(p.outline)
            .text_color(p.primary)
            .font_weight(FontWeight(600.0))
            .cursor_pointer()
            .hover(|style| style.bg(Palette::alpha(p.primary, 0.08)))
            .child(tr("Reset"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SeedEvent::Reset)));
        let sliders: Vec<_> = (0..3).map(|part| self.slider(part, window, cx).into_any_element()).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pt(px(6.0))
            .child(self.preview())
            .children(sliders)
            .when(moved, |d| {
                d.child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::trf(
                    "Primary uses tone {tone} so text stays readable.",
                    &[("tone", &format!("{}", adjusted.round()))],
                )))
            })
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).child(tr("Suggested colors")))
            .child(swatches)
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).child(tr("Hex color")))
                    .child(
                        div()
                            .flex_1()
                            .h(px(40.0))
                            .px(px(14.0))
                            .ui_row()
                            .items_center()
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(if self.hex_error { gpui::Hsla::from(rgb(0xed5c5c)) } else { p.outline })
                            .relative()
                            .child(self.hex.clone())
                            .child(crate::focus_ring::field(&self.hex, 12.0, cx)),
                    )
                    .child(reset),
            )
            .when(self.hex_error, |d| d.child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(rgb(0xed5c5c)).child(tr("Use six hex digits, like #386aaf"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_field_accepts_six_digits_with_or_without_hash() {
        let blue = parse("#386aaf").expect("hex");
        assert_eq!(parse("386AAF"), Some(blue));
        assert_eq!(parse("  #386aaf  "), Some(blue));
        for bad in ["", "#", "#38", "#386aa", "#386aafx", "zzzzzz", "#38 6aaf"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn sliders_round_trip_through_hct() {
        for hex in seed::SUGGESTED {
            let rgb_value = parse(hex).unwrap();
            let back = Hct::of(rgb_value).rgb();
            let diff = |shift: u32| ((rgb_value >> shift) & 0xff).abs_diff((back >> shift) & 0xff);
            assert!(diff(16) <= 1 && diff(8) <= 1 && diff(0) <= 1, "{hex}");
        }
    }
}
