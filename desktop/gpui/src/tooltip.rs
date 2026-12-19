//! Hover tooltips in Reze's style: a small inverse-surface pill.

use gpui::prelude::*;
use gpui::{div, px, Context, SharedString, Window};

pub struct Tooltip(pub SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(gpui::hsla(0.0, 0.0, 0.18, 0.96))
            .text_color(gpui::hsla(0.0, 0.0, 0.96, 1.0))
            .text_size(crate::theme::ui(13.0))
            .font_family(crate::fonts::READING)
            .child(self.0.clone())
    }
}
