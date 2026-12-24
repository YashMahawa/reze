//! The side pane's width (GTK's `chrome.rs` `resizable_sidebar`): a 6 px
//! drag edge, 220–560 px, kept as `[Window] SidebarWidth`.

use gpui::prelude::*;
use gpui::{div, px, Context, DragMoveEvent, Pixels, Stateful, Window};

use super::sidebar::RAIL;
use super::Workspace;
use crate::palette::Palette;

const MIN: f32 = 220.0;
const MAX: f32 = 560.0;
/// The list beside the rail. A saved width is only ever written by a drag, so it
/// is the person's own choice and is kept.
const DEFAULT: f32 = 268.0;
const KEY: &str = "sidebarWidth";

/// The drag's payload: the edge is being pulled.
pub(super) struct ResizeEdge;

fn clamp(width: f32) -> f32 {
    width.round().clamp(MIN, MAX)
}

/// The width a pointer at `x` asks for, in a window `window` wide.
fn width_at(x: f32, window: f32, rtl: bool) -> f32 {
    clamp(if rtl { window - x } else { x } - RAIL)
}

fn width_from(saved: Option<f64>) -> f32 {
    saved.map_or(DEFAULT, |width| clamp(width as f32))
}

pub(super) fn saved_width() -> f32 {
    width_from(crate::theme::load()[KEY].as_f64())
}

impl Workspace {
    pub(super) fn resize_dragged(&mut self, event: &DragMoveEvent<ResizeEdge>, window: &mut Window, cx: &mut Context<Self>) {
        let x = f32::from(event.event.position.x);
        let width = width_at(x, f32::from(window.viewport_size().width), crate::i18n::rtl());
        cx.set_active_drag_cursor_style(gpui::CursorStyle::ResizeColumn, window);
        self.resizing = true;
        if width != self.sidebar_width {
            self.sidebar_width = width;
            cx.notify();
        }
    }

    /// The pointer let go: keep the width.
    pub(super) fn resize_done(&mut self) {
        if std::mem::take(&mut self.resizing) {
            if let Err(error) = crate::theme::save(KEY, serde_json::json!(self.sidebar_width)) {
                log::warn!("could not keep the side panel's width: {error}");
            }
        }
    }

    /// The handle over the pane's inner edge.
    pub(super) fn resize_handle(&self) -> Stateful<gpui::Div> {
        let p = &self.palette;
        let tint = Palette::alpha(p.primary, 0.35);
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .when(crate::i18n::rtl(), |d| d.left_0())
            .when(!crate::i18n::rtl(), |d| d.right_0())
            .w(px(6.0))
            .cursor_col_resize()
            .hover(move |s| s.bg(tint))
            .tooltip(|_, cx| cx.new(|_| crate::tooltip::Tooltip(crate::i18n::tr("Drag to resize the side panel").into(), 4.0)).into())
            .on_drag(ResizeEdge, |_, _, _, cx| cx.new(|_| gpui::Empty))
    }

    /// The list's width now.
    pub(super) fn list_width(&self) -> Pixels {
        px(self.sidebar_width)
    }

    /// The whole pane's: the rail and the list.
    pub(super) fn pane_width(&self) -> Pixels {
        px(RAIL + self.sidebar_width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_undragged_pane_is_gtks_width_and_a_dragged_one_is_kept() {
        assert_eq!(width_from(None), 268.0);
        assert_eq!(width_from(Some(320.0)), 320.0);
    }

    #[test]
    fn the_edge_stays_between_gtks_limits() {
        assert_eq!(width_at(100.0, 1000.0, false), 220.0);
        assert_eq!(width_at(381.4, 1000.0, false), 301.0);
        assert_eq!(width_at(900.0, 1000.0, false), 560.0);
        assert_eq!(width_at(620.0, 1000.0, true), 300.0);
    }
}
