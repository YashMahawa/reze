//! Hover tooltips in Reze's style: a small inverse-surface pill.

use gpui::prelude::*;
use gpui::{div, px, Context, SharedString, Window};

pub struct Tooltip(pub SharedString);

/// A path under the home folder written from `~` (GTK's `shown_tip`); any
/// other text as it is.
fn home_short(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if !home.is_empty() {
        if let Some(rest) = text.strip_prefix(home) {
            if rest.is_empty() || rest.starts_with(std::path::is_separator) {
                return format!("~{rest}");
            }
        }
    }
    text.to_owned()
}

#[test]
fn tips_write_the_home_folder_as_a_tilde() {
    assert_eq!(home_short("/home/a/n.md", "/home/a"), "~/n.md");
    assert_eq!(home_short("/home/a", "/home/a/"), "~");
    assert_eq!(home_short("/home/ab/n.md", "/home/a"), "/home/ab/n.md");
    assert_eq!(home_short("Open note", "/"), "Open note");
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        let pill = div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .text_color(gpui::hsla(0.0, 0.0, 0.96, 1.0))
            .text_size(crate::theme::ui(13.0))
            .font_family(crate::fonts::READING)
            .child(home_short(&self.0, &home));
        crate::glass::frosted(pill, 8.0, gpui::hsla(0.0, 0.0, 0.18, 0.96), crate::glass::panel_alpha(true))
    }
}
