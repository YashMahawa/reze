//! Reze: a picture under the pointer above every window, for a tab dragged
//! out of its own. GPUI draws a drag only inside the window that began it.
//! X has no drag icons of its own: this is an unmanaged window that lets the
//! pointer through. The button stays with the window it was pressed in, so
//! GPUI's own drag goes on beneath it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::AnyWindowHandle;
use x11rb::connection::Connection as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::xcb_ffi::XCBConnection;

use super::client::has_compositing_manager;
use super::window::find_visuals;
use super::X11ClientStatePtr;

/// Premultiplied BGRA rows, and where in them the pointer holds it.
pub struct Ghost {
    pub width: u32,
    pub height: u32,
    pub grab: (i32, i32),
    pub pixels: Vec<u8>,
}

thread_local! {
    static CLIENT: RefCell<Option<X11ClientStatePtr>> = const { RefCell::new(None) };
    static SHOWN: Cell<Option<(xproto::Window, (i32, i32))>> = const { Cell::new(None) };
}

pub(super) fn register(client: X11ClientStatePtr) {
    CLIENT.with(|slot| slot.replace(Some(client)));
}

/// The connection and the screen in use; `None` when not on X11.
fn screen() -> Option<(Rc<XCBConnection>, usize, xproto::Window)> {
    let client = CLIENT.with(|slot| slot.borrow().clone())?.get_client()?;
    let state = client.0.try_borrow().ok()?;
    let xcb = state.xcb_connection.clone();
    let root = xcb.setup().roots.get(state.x_root_index)?.root;
    Some((xcb, state.x_root_index, root))
}

fn pointer(xcb: &XCBConnection, root: xproto::Window) -> Option<xproto::QueryPointerReply> {
    xcb.query_pointer(root).ok()?.reply().ok()
}

/// Whether the left button is down; `None` when not on X11.
pub fn held() -> Option<bool> {
    let (xcb, _, root) = screen()?;
    Some(pointer(&xcb, root)?.mask.contains(xproto::KeyButMask::BUTTON1))
}

/// Whether another window lies between the pointer and `source`.
pub fn pointer_elsewhere(source: AnyWindowHandle) -> bool {
    let above = || {
        let (xcb, _, root) = screen()?;
        let mut window = {
            let client = CLIENT.with(|slot| slot.borrow().clone())?.get_client()?;
            let state = client.0.try_borrow().ok()?;
            *state.windows.iter().find(|(_, window)| window.handle() == source)?.0
        };
        let under = pointer(&xcb, root)?.child;
        // The window manager's frame, if any, is what lies on the root.
        for _ in 0..16 {
            let parent = xcb.query_tree(window).ok()?.reply().ok()?.parent;
            if parent == root || parent == x11rb::NONE {
                break;
            }
            window = parent;
        }
        Some(under != x11rb::NONE && under != window)
    };
    above().unwrap_or(false)
}

/// Follow the pointer, drawing with `make` the first time. False when there
/// is no picture.
pub fn show(make: impl FnOnce() -> Option<Ghost>) -> bool {
    let Some((xcb, index, root)) = screen() else { return false };
    let Some(at) = pointer(&xcb, root) else { return SHOWN.get().is_some() };
    let at = (i32::from(at.root_x), i32::from(at.root_y));
    if let Some((window, grab)) = SHOWN.get() {
        let place = xproto::ConfigureWindowAux::new()
            .x(at.0 - grab.0)
            .y(at.1 - grab.1)
            .stack_mode(xproto::StackMode::ABOVE);
        let _ = xcb.configure_window(window, &place);
        let _ = xcb.flush();
        return true;
    }
    let Some(ghost) = make() else { return false };
    let whole = (ghost.width as usize) * (ghost.height as usize) * 4;
    if whole == 0 || ghost.width > 4096 || ghost.height > 4096 || ghost.pixels.len() != whole {
        return false;
    }
    match create(&xcb, index, &ghost, at) {
        Ok(window) => SHOWN.set(Some((window, ghost.grab))),
        Err(error) => log::warn!("no tab picture outside the window: {error}"),
    }
    SHOWN.get().is_some()
}

fn create(xcb: &XCBConnection, index: usize, ghost: &Ghost, at: (i32, i32)) -> anyhow::Result<xproto::Window> {
    let visuals = find_visuals(xcb, index);
    // Without a compositing manager nothing blends, so its corners are cut.
    let blended = has_compositing_manager(xcb, index);
    let visual = visuals.transparent.filter(|_| blended).or(visuals.opaque).unwrap_or(visuals.inherit);
    anyhow::ensure!(visual.depth == 24 || visual.depth == 32, "a screen of {} bits", visual.depth);
    let (width, height) = (ghost.width as u16, ghost.height as u16);

    let colormap = xcb.generate_id()?;
    xcb.create_colormap(xproto::ColormapAlloc::NONE, colormap, visuals.root, visual.id)?;
    let window = xcb.generate_id()?;
    let looks = xproto::CreateWindowAux::new()
        .border_pixel(visuals.black_pixel)
        .background_pixel(0)
        .colormap(colormap)
        .override_redirect(1);
    xcb.create_window(
        visual.depth,
        window,
        visuals.root,
        (at.0 - ghost.grab.0) as i16,
        (at.1 - ghost.grab.1) as i16,
        width,
        height,
        0,
        xproto::WindowClass::INPUT_OUTPUT,
        visual.id,
        &looks,
    )?
    .check()?;

    let painted = (|| -> anyhow::Result<()> {
        let pixmap = xcb.generate_id()?;
        xcb.create_pixmap(visual.depth, pixmap, window, width, height)?;
        let gc = xcb.generate_id()?;
        xcb.create_gc(gc, pixmap, &xproto::CreateGCAux::new())?;
        let row = ghost.width as usize * 4;
        // Well under the smallest request a server must take.
        let rows = (200_000 / row).max(1);
        for (i, part) in ghost.pixels.chunks(row * rows).enumerate() {
            xcb.put_image(
                xproto::ImageFormat::Z_PIXMAP,
                pixmap,
                gc,
                width,
                (part.len() / row) as u16,
                0,
                (i * rows) as i16,
                0,
                visual.depth,
                part,
            )?;
        }
        // As the background, the server repaints it by itself.
        let picture = xproto::ChangeWindowAttributesAux::new().background_pixmap(pixmap);
        xcb.change_window_attributes(window, &picture)?.check()?;
        xcb.free_gc(gc)?;
        xcb.free_pixmap(pixmap)?;
        let nothing: [xproto::Rectangle; 0] = [];
        xcb.shape_rectangles(shape::SO::SET, shape::SK::INPUT, xproto::ClipOrdering::UNSORTED, window, 0, 0, &nothing)?
            .check()?;
        if !blended {
            let solid = solid_rows(&ghost.pixels, ghost.width as usize);
            xcb.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING, xproto::ClipOrdering::UNSORTED, window, 0, 0, &solid)?;
        }
        xcb.map_window(window)?;
        xcb.configure_window(window, &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE))?;
        Ok(())
    })();
    // The window keeps the colormap for as long as it needs it.
    let _ = xcb.free_colormap(colormap);
    if painted.is_err() {
        let _ = xcb.destroy_window(window);
    }
    let _ = xcb.flush();
    painted.map(|()| window)
}

/// The mostly opaque stretch of each row; the picture is one solid shape.
fn solid_rows(pixels: &[u8], width: usize) -> Vec<xproto::Rectangle> {
    pixels
        .chunks_exact(width * 4)
        .enumerate()
        .filter_map(|(y, row)| {
            let solid = |x: &usize| row[x * 4 + 3] >= 128;
            let first = (0..width).find(solid)?;
            let last = (0..width).rev().find(solid)?;
            Some(xproto::Rectangle { x: first as i16, y: y as i16, width: (last - first + 1) as u16, height: 1 })
        })
        .collect()
}

pub fn hide() {
    let Some((window, _)) = SHOWN.take() else { return };
    if let Some((xcb, ..)) = screen() {
        let _ = xcb.destroy_window(window);
        let _ = xcb.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_cut_where_nothing_blends() {
        let row = |alphas: [u8; 4]| alphas.into_iter().flat_map(|a| [0, 0, 0, a]).collect::<Vec<u8>>();
        let pixels = [row([0, 255, 255, 0]), row([255; 4]), row([0; 4])].concat();
        let rows = solid_rows(&pixels, 4);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].x, rows[0].y, rows[0].width), (1, 0, 2));
        assert_eq!((rows[1].x, rows[1].y, rows[1].width), (0, 1, 4));
    }
}
