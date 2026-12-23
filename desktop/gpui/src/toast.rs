//! Toasts drawn as GTK's `.status-toast`: a small centred pill with a close
//! button, in place of Material's full-width inverse bar.
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{div, px, App, FontWeight, Hsla, SharedString, Window};
use gpui_material_components::{Snackbar, SnackbarColors, SnackbarHost, SnackbarParts};

use crate::i18n::UiLayout;
use crate::palette::Palette;

/// GTK's toast timeout.
const SHOWN: Duration = Duration::from_secs(5);
/// GTK's `brief_toast`, for "Copied".
pub const BRIEF: Duration = Duration::from_millis(1500);

/// The pill's fill, border and text, kept current by the window.
pub type Paint = Rc<Cell<[Hsla; 3]>>;

/// A message in the pill's colours, with a close button.
pub fn snackbar(p: &Palette, message: impl Into<SharedString>) -> Snackbar {
    Snackbar::new(message).timeout(Some(SHOWN)).colors(SnackbarColors {
        container: Some(p.surface_high),
        content: Some(p.text),
        action: Some(p.text),
        dismiss: Some(p.text),
    })
}

pub fn host(paint: Paint) -> SnackbarHost {
    SnackbarHost::default().renderer(move |_: &Snackbar, parts: SnackbarParts, _: &mut Window, _: &mut App| {
        let [fill, line, text] = paint.get();
        let wash = Palette::alpha(text, 0.12);
        let action = parts.action.map(|action| {
            div()
                .relative()
                .flex_none()
                .child(div().absolute().top(px(6.0)).bottom(px(6.0)).left_0().right_0().rounded_full().bg(wash))
                .child(action)
        });
        let dismiss = parts.dismiss.map(|dismiss| {
            div()
                .relative()
                .flex_none()
                .child(div().absolute().top(px(7.0)).left(px(3.0)).size(px(34.0)).rounded_full().bg(wash))
                .child(dismiss)
        });
        let trailing = action.is_some() || dismiss.is_some();
        div().w_full().flex().justify_center().child(
            div()
                .ui_row()
                .items_center()
                .gap(px(12.0))
                .max_w_full()
                .py(px(4.0))
                .px(px(17.0))
                .when(trailing && !crate::i18n::rtl(), |d| d.pr(px(14.0)))
                .when(trailing && crate::i18n::rtl(), |d| d.pl(px(14.0)))
                .rounded(px(24.0))
                .border_1()
                .border_color(line)
                .bg(fill)
                .shadow(Palette::drop_shadow(7.0, 26.0, 0.36))
                .text_size(crate::theme::ui(crate::theme::LABEL))
                .font_weight(FontWeight(650.0))
                .child(div().min_w(px(0.0)).max_w(px(520.0)).child(parts.message))
                .children(action)
                .children(dismiss),
        )
    })
}
