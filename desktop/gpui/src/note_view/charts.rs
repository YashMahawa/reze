//! Read's chart sliders (`chart_controls`): the rows on screen, and the
//! chart drawn again as one moves.

use super::*;
use crate::chart_controls::{draw, Controls, Moved};
use crate::page::ItemKind;
use crate::richtext::BoxContent;
use gpui_material_components::{SliderEvent, SliderState, SliderValue};

/// Charts whose sliders are remembered in one view.
const KEPT: usize = 64;

impl NoteView {
    /// The slider rows in view, each with its place in the window.
    pub(super) fn chart_rows(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) -> Vec<(gpui::AnyElement, Bounds<Pixels>)> {
        let pane = &self.reader;
        let (page, layout, scroll) = match &pane.preview {
            Some(preview) => (&preview.page, &preview.layout, preview.scroll),
            None => (&pane.page, &pane.layout, pane.scroll),
        };
        let top = f32::from(bounds.top() - pane.origin.y) + scroll;
        let mut found: Vec<(usize, Controls, Bounds<Pixels>)> = Vec::new();
        for index in layout.visible_items(top, top + f32::from(bounds.size.height)) {
            let (Some(item), Some(placed)) = (page.items.get(index), layout.items.get(index)) else { continue };
            let ItemKind::ChartControls(controls) = &item.kind else { continue };
            // A sliding step is a picture until it rests.
            if self.deck_slide.is_some() && in_deck(page, item.card) {
                continue;
            }
            let at = point(pane.origin.x + px(placed.x), pane.origin.y + px(placed.y - scroll));
            found.push((index, controls.clone(), Bounds::new(at, size(px(placed.width), px(placed.height)))));
        }
        if self.chart_sliders.len() > KEPT {
            self.chart_sliders.retain(|key, moved| moved.drawing || found.iter().any(|(_, controls, _)| controls.key == *key));
            let kept = &self.chart_sliders;
            std::rc::Rc::make_mut(&mut self.charts).retain(|key, _| kept.contains_key(key));
        }
        found.into_iter().map(|(index, controls, at)| {
            self.hold_sliders(&controls, cx);
            // A new theme draws a moved chart again in its colours.
            if self.charts.get(&controls.key).is_some_and(|drawn| drawn.look != controls.look) {
                self.draw_chart(controls.clone(), cx);
            }
            (controls.element(index, f32::from(at.size.width), &self.chart_sliders[&controls.key]), at)
        }).collect()
    }

    fn hold_sliders(&mut self, controls: &Controls, cx: &mut Context<Self>) {
        let key = controls.key;
        if self.chart_sliders.contains_key(&key) {
            return;
        }
        let mut states = Vec::new();
        let mut subscriptions = Vec::new();
        for (index, row) in controls.rows.iter().enumerate() {
            let state = cx.new(|_| SliderState::new().min(row.min as f32).max(row.max as f32).step(row.step as f32).default_value(row.value as f32));
            subscriptions.push(cx.subscribe(&state, move |view: &mut Self, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let (SliderValue::Single(value) | SliderValue::Range(_, value)) = value;
                view.move_chart(key, index, f64::from(*value), cx);
            }));
            states.push(state);
        }
        let values = controls.rows.iter().map(|row| row.value).collect();
        self.chart_sliders.insert(key, Moved { states, values, drawing: false, _subscriptions: subscriptions });
    }

    fn move_chart(&mut self, key: u64, index: usize, value: f64, cx: &mut Context<Self>) {
        let Some(controls) = self.reader.page.items.iter().find_map(|item| match &item.kind {
            ItemKind::ChartControls(controls) if controls.key == key => Some(controls.clone()),
            _ => None,
        }) else { return };
        let (Some(moved), Some(row)) = (self.chart_sliders.get_mut(&key), controls.rows.get(index)) else { return };
        let value = row.settle(value);
        if moved.values[index] == value {
            return;
        }
        moved.values[index] = value;
        self.draw_chart(controls, cx);
        cx.notify();
    }

    /// Draw the chart at its sliders' values, and again until it is at the
    /// newest ones.
    fn draw_chart(&mut self, controls: Controls, cx: &mut Context<Self>) {
        let key = controls.key;
        let Some(moved) = self.chart_sliders.get_mut(&key) else { return };
        if std::mem::replace(&mut moved.drawing, true) {
            return;
        }
        let scale = f64::from(self.reader.built.as_ref().map_or(1.0, |built| f32::from_bits(built.scale)));
        let size = (f64::from(controls.natural.0) * scale, f64::from(controls.natural.1) * scale);
        cx.spawn(async move |this, cx| loop {
            let Ok(Some(values)) = this.update(cx, |view, _| view.chart_sliders.get(&key).map(|moved| moved.values.clone())) else { return };
            let source = crate::chart_controls::at_values(&controls.source, &controls.rows, &values);
            let (language, title, look) = (controls.language.clone(), controls.title.clone(), controls.look);
            let drawn = cx.background_executor().spawn(async move { draw(&language, title, source?, look, size) }).await;
            let more = this.update(cx, |view, cx| {
                if let Some(drawn) = drawn {
                    view.show_chart(key, drawn);
                    cx.notify();
                }
                let Some(moved) = view.chart_sliders.get_mut(&key) else { return false };
                moved.drawing = moved.values != values;
                moved.drawing
            });
            if !matches!(more, Ok(true)) {
                return;
            }
        }).detach();
    }

    /// Put `drawn` in its chart's place on the page as it is: nothing moves,
    /// so nothing is built or laid out again.
    fn show_chart(&mut self, key: u64, drawn: crate::chart_controls::Drawn) {
        let pane = &mut self.reader;
        for index in 1..pane.page.items.len() {
            if !matches!(&pane.page.items[index].kind, ItemKind::ChartControls(controls) if controls.key == key) {
                continue;
            }
            if let ItemKind::Figure { content, view, .. } = &mut pane.page.items[index - 1].kind {
                *content = BoxContent::Image(Some(drawn.image.clone()));
                *view = Some(drawn.view.clone());
                pane.details.remove(&(index - 1));
            }
        }
        std::rc::Rc::make_mut(&mut self.charts).insert(key, drawn);
    }
}

fn in_deck(page: &Page, card: Option<usize>) -> bool {
    std::iter::successors(card, |&card| page.cards.get(card).and_then(|card| card.parent))
        .any(|card| page.cards.get(card).is_some_and(|card| matches!(card.kind, crate::page::CardKind::StepDeck { .. })))
}
