//! Edge and corner resizing for a window that draws its own frame (Linux
//! compositors such as GNOME's give a client-decorated window none). Where
//! the system decorates the window, as on Windows and macOS, this is nothing.

use gpui::{div, prelude::*, px, CursorStyle, Decorations, Div, MouseButton, ResizeEdge, Tiling, Window};

const SIDE: f32 = 5.0;
const CORNER: f32 = 12.0;

/// The edges that may be dragged: none of a tiled side's.
fn open_edges(tiling: Tiling) -> Vec<ResizeEdge> {
    use ResizeEdge::*;
    let (top, right, bottom, left) = (!tiling.top, !tiling.right, !tiling.bottom, !tiling.left);
    [(Top, top), (Right, right), (Bottom, bottom), (Left, left), (TopLeft, top && left), (TopRight, top && right),
        (BottomRight, bottom && right), (BottomLeft, bottom && left)]
        .into_iter().filter_map(|(edge, open)| open.then_some(edge)).collect()
}

/// The zones, to be laid over the window's content (last child of its root).
pub fn zones(window: &Window) -> Vec<Div> {
    if !cfg!(any(target_os = "linux", target_os = "freebsd")) || window.is_maximized() || window.is_fullscreen() {
        return Vec::new();
    }
    let Decorations::Client { tiling } = window.window_decorations() else { return Vec::new() };
    open_edges(tiling).into_iter().map(|edge| {
        use ResizeEdge::*;
        let (side, corner) = (px(SIDE), px(CORNER));
        let zone = div().absolute().occlude();
        let zone = match edge {
            Top => zone.top_0().left(corner).right(corner).h(side).cursor(CursorStyle::ResizeUpDown),
            Bottom => zone.bottom_0().left(corner).right(corner).h(side).cursor(CursorStyle::ResizeUpDown),
            Left => zone.left_0().top(corner).bottom(corner).w(side).cursor(CursorStyle::ResizeLeftRight),
            Right => zone.right_0().top(corner).bottom(corner).w(side).cursor(CursorStyle::ResizeLeftRight),
            TopLeft => zone.top_0().left_0().size(corner).cursor(CursorStyle::ResizeUpLeftDownRight),
            BottomRight => zone.bottom_0().right_0().size(corner).cursor(CursorStyle::ResizeUpLeftDownRight),
            TopRight => zone.top_0().right_0().size(corner).cursor(CursorStyle::ResizeUpRightDownLeft),
            BottomLeft => zone.bottom_0().left_0().size(corner).cursor(CursorStyle::ResizeUpRightDownLeft),
        };
        zone.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    }).collect()
}

#[test]
fn a_tiled_side_is_not_resized() {
    assert_eq!(open_edges(Tiling::default()).len(), 8);
    assert!(open_edges(Tiling::tiled()).is_empty());
    let left = open_edges(Tiling { left: true, ..Tiling::default() });
    assert_eq!(left.len(), 5);
    assert!(left.iter().all(|edge| !matches!(edge, ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft)));
}
