//! Hover tooltips in Reze's style: a small inverse-surface pill.

use gpui::prelude::*;
use gpui::{div, px, Context, SharedString, Window};

/// The words, and how far below the pointer they stand (negative: above).
pub struct Tooltip(pub SharedString, pub f32);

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

/// The pill's ink and ground, the theme's text and surface swapped; kept
/// for the tips, which are built far from any palette.
pub struct Colors {
    pub ground: gpui::Hsla,
    pub ink: gpui::Hsla,
}

impl gpui::Global for Colors {}

/// `"Save note (Ctrl+S)"` as the words and the keys.
fn split_keys(text: &str) -> (&str, Option<&str>) {
    let keys = text.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")).filter(|(_, keys)| {
        keys.contains('+') || keys.contains('⌘') || matches!(*keys, "Enter" | "Esc") || keys.strip_prefix('F').is_some_and(|number| number.parse::<u8>().is_ok())
    });
    match keys {
        Some((words, keys)) => (words, Some(keys)),
        None => (text, None),
    }
}

#[test]
fn a_tip_keeps_its_keys_apart() {
    assert_eq!(split_keys("Save note (Ctrl+S)"), ("Save note", Some("Ctrl+S")));
    assert_eq!(split_keys("Study fullscreen (F11)"), ("Study fullscreen", Some("F11")));
    assert_eq!(split_keys("Clear recent notes (pinned notes stay)"), ("Clear recent notes (pinned notes stay)", None));
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        let (ground, ink) = cx.try_global::<Colors>().map_or((gpui::hsla(0.0, 0.0, 0.9, 1.0), gpui::hsla(0.0, 0.0, 0.18, 1.0)), |colors| (colors.ground, colors.ink));
        let text = home_short(&self.0, &home);
        let (words, keys) = split_keys(&text);
        div()
            // Clear of the pointer.
            .mt(px(self.1))
            .min_h(px(38.0))
            .px(px(14.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(10.0))
            .bg(ground)
            .text_color(ink)
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .font(crate::fonts::interface())
            .font_weight(gpui::FontWeight(600.0))
            .child(div().child(SharedString::from(words.to_owned())))
            .children(keys.map(|keys| div().opacity(0.65).child(SharedString::from(keys.to_owned()))))
    }
}
