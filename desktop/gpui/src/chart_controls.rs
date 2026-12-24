//! The sliders under a `reze-chart` in Read, one row for each parameter the
//! chart names, as Android's: moving one draws the curves again. The note
//! never changes; the values last as long as its view does.
//!
//! The chart itself stays the picture every figure is. A slider asks for a
//! new one off the main thread, one at a time and always at the newest
//! values, and the last picture stays until the next is ready.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{div, prelude::*, px, AnyElement, Entity, FontWeight, Hsla, MouseButton, RenderImage, SharedString, Subscription};
use gpui_material_components::{Slider, SliderState};
use serde_json::Value;

use crate::i18n::UiLayout;

/// The most sliders a chart shows (Android's limit).
const MOST: usize = 16;

/// One parameter, as the chart's JSON gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its place in the chart's `sliders`.
    pub at: usize,
    pub label: SharedString,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub value: f64,
    digits: usize,
}

impl Row {
    /// `value` on the slider's steps and inside its range.
    pub fn settle(&self, value: f64) -> f64 {
        let value = self.min + ((value - self.min) / self.step).round() * self.step;
        // Steps such as 0.1 add up a hair off.
        ((value * 1e9).round() / 1e9).clamp(self.min, self.max)
    }

    pub fn shown(&self, value: f64) -> String {
        format!("{value:.*}", self.digits)
    }
}

/// How many decimals tell `step`'s values apart.
fn digits(step: f64) -> usize {
    (0..6).find(|&digits| {
        let scaled = step * 10f64.powi(digits);
        (scaled - scaled.round()).abs() < 1e-6 && scaled.round() >= 1.0
    }).unwrap_or(6) as usize
}

/// The sliders of a chart's JSON: those with a name, a value and a range.
pub fn rows(source: &str) -> Vec<Row> {
    let Ok(spec) = serde_json::from_str::<Value>(source) else { return Vec::new() };
    let sliders = spec.get("sliders").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    sliders.iter().take(MOST).enumerate().filter_map(|(at, slider)| {
        let number = |key: &str| slider.get(key).and_then(Value::as_f64).filter(|value| value.is_finite());
        let name = slider.get("name").and_then(Value::as_str)?;
        let label = slider.get("label").and_then(Value::as_str).filter(|label| !label.trim().is_empty()).unwrap_or(name);
        let (min, max) = (number("min")?, number("max")?);
        if max <= min {
            return None;
        }
        let step = number("step").filter(|step| *step > 0.0 && *step <= max - min);
        let value = number("value")?.clamp(min, max);
        let step = step.unwrap_or((max - min) / 100.0);
        // A value written between two steps shows as written.
        let digits = digits(step).max(digits_of(value)).min(4);
        Some(Row { at, label: label.trim().to_owned().into(), min, max, step, value, digits })
    }).collect()
}

fn digits_of(value: f64) -> usize {
    (0..4).find(|&digits| {
        let scaled = value * 10f64.powi(digits);
        (scaled - scaled.round()).abs() < 1e-6
    }).unwrap_or(4) as usize
}

/// The chart's JSON with its sliders at `values`, and without the line that
/// names them: the rows below say it.
pub fn at_values(source: &str, rows: &[Row], values: &[f64]) -> Option<String> {
    let mut spec: Value = serde_json::from_str(source).ok()?;
    for (row, value) in rows.iter().zip(values) {
        *spec.get_mut("sliders")?.get_mut(row.at)?.get_mut("value")? = Value::from(*value);
    }
    spec.as_object_mut()?.insert("sliderNote".into(), Value::Bool(false));
    Some(spec.to_string())
}

/// The rows' key context (`actions::bind`).
pub const KEYS: &str = "ChartSliders";

/// What a page holds of a chart's sliders.
#[derive(Clone)]
pub struct Controls {
    /// The chart, by what is written: the same chart twice moves together.
    pub key: u64,
    pub language: SharedString,
    /// What the viewer calls it.
    pub title: SharedString,
    pub source: SharedString,
    pub rows: Arc<[Row]>,
    pub look: crate::visual::Look,
    /// How large the chart is drawn, in points.
    pub natural: (f32, f32),
    pub em: f32,
    pub text: Hsla,
    pub muted: Hsla,
}

pub fn key(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

impl Controls {
    fn row_height(&self) -> f32 {
        (2.1 * self.em).max(44.0)
    }

    pub fn height(&self) -> f32 {
        self.row_height() * self.rows.len() as f32
    }

    /// The rows in a card `card` wide: about as wide as the chart above.
    pub fn element(&self, id: usize, card: f32, moved: &Moved) -> AnyElement {
        let size = 0.88 * self.em;
        let width = card.min(self.natural.0.max(28.0 * self.em));
        // Names line up, and never take more than a third of the row.
        let longest = self.rows.iter().map(|row| row.label.chars().count()).max().unwrap_or(0) as f32;
        let names = (longest * size * 0.62 + 4.0).min(width / 3.0);
        let widest = self.rows.iter().map(|row| row.shown(row.min).len().max(row.shown(row.max).len())).max().unwrap_or(1) as f32;
        let numbers = widest * size * 0.64 + 4.0;
        div()
            .id(("chart-controls", id))
            .key_context(KEYS)
            .mx(px((card - width) / 2.0))
            .flex()
            .flex_col()
            .w(px(width))
            .h(px(self.height()))
            .font_family(crate::fonts::READING)
            .text_size(px(size))
            .cursor_default()
            // A press here neither selects the page's text nor opens the chart.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(self.rows.iter().zip(&moved.states).zip(&moved.values).enumerate().map(|(index, ((row, state), value))| {
                let format = row.clone();
                div()
                    .ui_row()
                    .items_center()
                    .h(px(self.row_height()))
                    .gap(px(0.5 * self.em))
                    .child(div().flex_none().w(px(names)).truncate().text_color(self.text).child(row.label.clone()))
                    .child(div().flex_1().min_w(px(0.0)).child(
                        Slider::new(SharedString::from(format!("chart-{id}-{index}")), row.label.clone(), state)
                            .show_stop_indicators(false)
                            .format_value(move |value| format.shown(format.settle(f64::from(value))).into()),
                    ))
                    .child(div().flex_none().w(px(numbers)).text_right().font_weight(FontWeight(600.0)).text_color(self.muted).child(row.shown(*value)))
            }))
            .into_any_element()
    }
}

/// A chart's sliders in one view.
pub struct Moved {
    pub states: Vec<Entity<SliderState>>,
    pub values: Vec<f64>,
    /// Being drawn now.
    pub drawing: bool,
    pub _subscriptions: Vec<Subscription>,
}

/// A chart as last drawn at values other than those written.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    pub view: Arc<crate::page::Viewable>,
    pub look: crate::visual::Look,
}

pub type Charts = HashMap<u64, Drawn>;

/// Draw a chart `size` device pixels large. Slow: off the main thread.
pub fn draw(language: &str, title: SharedString, source: String, look: crate::visual::Look, size: (f64, f64)) -> Option<Drawn> {
    let svg = crate::render_cache::draw_block(language, source, look)?;
    let pass = Some(crate::media::Look::new(look, true));
    let raster = crate::crisp::plan(size, [0.0, 0.0, 1.0, 1.0])?;
    let image = crate::crisp::render(&svg.text, raster, pass)?;
    let view = crate::page::Viewable { title, svg: Some(Arc::new(svg)), pass, path: None, target: None, source: None };
    Some(Drawn { image, view: Arc::new(view), look })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHART: &str = r#"{"x":{"min":0,"max":6},"series":[{"expression":"a*sin(k*x)"}],"sliders":[
        {"name":"a","label":"Swell","min":0.2,"max":3,"step":0.1,"value":1.6},
        {"name":"broken","value":2},
        {"name":"k","min":0,"max":10,"value":1}]}"#;

    #[test]
    fn a_charts_sliders_are_read_and_settle_on_their_steps() {
        let rows = rows(CHART);
        assert_eq!(rows.iter().map(|row| (row.at, row.label.as_ref())).collect::<Vec<_>>(), [(0, "Swell"), (2, "k")]);
        assert_eq!(rows[0].settle(1.7400001), 1.7);
        assert_eq!(rows[0].settle(99.0), 3.0);
        assert_eq!((rows[0].shown(1.6), rows[1].shown(1.0)), ("1.6".to_owned(), "1.0".to_owned()));
        assert!(super::rows("not json").is_empty());
    }

    #[test]
    fn moving_a_slider_draws_another_curve() {
        let rows = rows(CHART);
        let source = r#"{"x":{"min":0,"max":6},"y":{"min":-3,"max":3},"series":[{"expression":"a*sin(x)"}],"sliders":[{"name":"a","min":0,"max":3,"step":0.5,"value":1}]}"#;
        let own = super::rows(source);
        let drawn = |value: f64| reze_core::render_visual_block("reze-chart", &at_values(source, &own, &[value]).unwrap()).unwrap();
        assert_ne!(drawn(1.0), drawn(2.5));
        assert!(!drawn(1.0).contains("a = 1"), "the rows name the values");
        assert!(reze_core::render_visual_block("reze-chart", source).unwrap().contains("a = 1"), "a still picture does");
        assert!(at_values(CHART, &rows, &[1.0, 2.0]).unwrap().contains("\"value\":2.0"));
    }
}
