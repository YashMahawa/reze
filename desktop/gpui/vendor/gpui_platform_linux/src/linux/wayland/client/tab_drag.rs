//! Reze: a tab dragged between this app's own windows, as a real Wayland
//! drag-and-drop. GPUI's drags stay inside the window that began them; this
//! one has a drag icon the compositor draws over everything, and tells each
//! window of ours that the pointer is over it.

use std::cell::{Cell, RefCell};
use std::io::Write as _;
use std::os::fd::{AsFd, FromRawFd};

use futures::channel::mpsc;
use gpui::{AnyWindowHandle, Pixels, Point};
use wayland_client::Proxy as _;
use wayland_client::protocol::{wl_buffer, wl_data_offer, wl_data_source, wl_shm, wl_surface};
use wayland_client::protocol::wl_data_device_manager::DndAction;

use super::{DataSourceKind, WaylandClientState, WaylandClientStatePtr, WaylandWindowStatePtr};
use crate::linux::wayland::serial::SerialKind;

/// What follows the pointer: premultiplied BGRA rows, `width * height`
/// pixels, both multiples of `scale`.
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub pixels: Vec<u8>,
}

/// What became of the drag, window by window.
pub enum Event {
    /// The pointer is over `window`, at `position` in it.
    Over { window: AnyWindowHandle, position: Point<Pixels> },
    /// It left the last window it was over.
    Left,
    /// Let go over `window`.
    Drop { window: AnyWindowHandle, position: Point<Pixels> },
    /// The drag is over. `taken` is false when it was let go over no window.
    End { taken: bool },
}

pub(super) struct Drag {
    source: wl_data_source::WlDataSource,
    icon: wl_surface::WlSurface,
    buffer: wl_buffer::WlBuffer,
    events: mpsc::UnboundedSender<Event>,
    over: Option<(wl_data_offer::WlDataOffer, WaylandWindowStatePtr, Point<Pixels>)>,
    dropped: bool,
}

/// Names this process: another Reze's windows cannot take the tab.
fn mime() -> String {
    format!("application/x-reze-tab-{}", std::process::id())
}

thread_local! {
    static CLIENT: RefCell<Option<WaylandClientStatePtr>> = const { RefCell::new(None) };
    static CALLED_OFF: Cell<bool> = const { Cell::new(false) };
}

/// Whether the last drag was called off with Escape, not let go. Wayland
/// ends both with the same `cancelled`. Some compositors leave the key to us
/// (Hyprland); others take it (GNOME, KDE) and only show it still held once
/// the keyboard is ours again, so ask a moment after the end. Sway neither
/// acts on the key nor passes it on.
pub fn called_off() -> bool {
    CALLED_OFF.get()
}

/// The keys down as a window takes the keyboard: evdev codes, native-endian.
pub(super) fn keys_held(keys: &[u8]) {
    const KEY_ESC: u32 = 1;
    if keys.chunks_exact(4).any(|key| u32::from_ne_bytes([key[0], key[1], key[2], key[3]]) == KEY_ESC) {
        CALLED_OFF.set(true);
    }
}

/// Escape went down or up. True when it ended a drag, and is used up.
pub(super) fn escape(state: &mut WaylandClientState, pressed: bool) -> bool {
    CALLED_OFF.set(true);
    if !pressed || state.tab_drag.as_ref().is_none_or(|drag| drag.dropped) {
        return false;
    }
    end(state, false);
    true
}

/// The button came up here, not in the drag: the compositor never began it.
/// The tab stays where it was.
pub(super) fn refused(state: &mut WaylandClientState) -> bool {
    if state.tab_drag.as_ref().is_none_or(|drag| drag.dropped) {
        return false;
    }
    log::warn!("the compositor refused a tab's drag");
    CALLED_OFF.set(true);
    end(state, false);
    true
}

fn end(state: &mut WaylandClientState, taken: bool) {
    let Some(drag) = state.tab_drag.take() else { return };
    if let Some((offer, ..)) = drag.over {
        offer.destroy();
    }
    let _ = drag.events.unbounded_send(Event::End { taken });
    // Hyprland ends a drag still going on when its icon goes, and tidies up
    // after it only while the source is there.
    drag.icon.destroy();
    drag.source.destroy();
    drag.buffer.destroy();
}

pub(super) fn register(client: WaylandClientStatePtr) {
    CLIENT.with(|slot| slot.replace(Some(client)));
}

/// Start dragging from `origin`, while the button pressed there is still
/// down. `None` leaves everything as it was.
pub fn start(origin: AnyWindowHandle, icon: Icon) -> Option<mpsc::UnboundedReceiver<Event>> {
    let client = CLIENT.with(|slot| slot.borrow().clone())?.try_get_client()?;
    let mut state = client.try_borrow_mut().ok()?;
    if state.tab_drag.is_some() {
        return None;
    }
    let surface = state.windows.values().find(|window| window.handle() == origin)?.surface();
    let manager = state.globals.data_device_manager.clone()?;
    let device = state.data_device.clone()?;
    let buffer = buffer(&state, &icon)?;
    let serial = state.serial_tracker.get(SerialKind::MousePress);

    let source = manager.create_data_source(&state.globals.qh, DataSourceKind::Tab);
    source.offer(mime());
    source.set_actions(DndAction::Move);
    let shown = state.globals.compositor.create_surface(&state.globals.qh, ());
    device.start_drag(Some(&source), &surface, Some(&shown), serial.as_raw());

    let scale = icon.scale.max(1) as i32;
    let (dx, dy) = (-(icon.width as i32 / scale) / 2, -(icon.height as i32 / scale) / 2);
    shown.set_buffer_scale(scale);
    if shown.version() >= 5 {
        shown.offset(dx, dy);
        shown.attach(Some(&buffer), 0, 0);
    } else {
        shown.attach(Some(&buffer), dx, dy);
    }
    shown.damage(0, 0, i32::MAX, i32::MAX);
    shown.commit();

    // The compositor keeps the release, so no button is down for us.
    state.button_pressed = None;
    CALLED_OFF.set(false);
    let (events, receiver) = mpsc::unbounded();
    state.tab_drag = Some(Drag { source, icon: shown, buffer, events, over: None, dropped: false });
    Some(receiver)
}

fn buffer(state: &WaylandClientState, icon: &Icon) -> Option<wl_buffer::WlBuffer> {
    let size = icon.width.checked_mul(icon.height)?.checked_mul(4)?;
    if size == 0 || icon.pixels.len() != size as usize {
        return None;
    }
    // SAFETY: a fresh descriptor, owned by the file from here on.
    let mut file = unsafe {
        let fd = libc::memfd_create(c"reze-tab-drag".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return None;
        }
        std::fs::File::from_raw_fd(fd)
    };
    file.write_all(&icon.pixels).ok()?;
    let pool = state.globals.shm.create_pool(file.as_fd(), size as i32, &state.globals.qh, ());
    let buffer = pool.create_buffer(
        0,
        icon.width as i32,
        icon.height as i32,
        icon.width as i32 * 4,
        wl_shm::Format::Argb8888,
        &state.globals.qh,
        (),
    );
    pool.destroy();
    Some(buffer)
}

/// A drag entered `window`. True when it is our tab, now accepted.
pub(super) fn enter(
    state: &mut WaylandClientState,
    offer: &wl_data_offer::WlDataOffer,
    serial: u32,
    window: WaylandWindowStatePtr,
    position: Point<Pixels>,
) -> bool {
    let mime = mime();
    let ours = state
        .data_offers
        .iter()
        .any(|known| known.inner.id() == offer.id() && known.has_mime_type(&mime));
    let Some(drag) = state.tab_drag.as_mut().filter(|_| ours) else {
        return false;
    };
    offer.accept(serial, Some(mime));
    offer.set_actions(DndAction::Move, DndAction::Move);
    let _ = drag.events.unbounded_send(Event::Over { window: window.handle(), position });
    drag.over = Some((offer.clone(), window, position));
    true
}

pub(super) fn motion(state: &mut WaylandClientState, at: Point<Pixels>) -> bool {
    let Some(drag) = state.tab_drag.as_mut() else { return false };
    let Some((_, window, position)) = drag.over.as_mut() else { return false };
    *position = at;
    let _ = drag.events.unbounded_send(Event::Over { window: window.handle(), position: at });
    true
}

pub(super) fn leave(state: &mut WaylandClientState) -> bool {
    let Some(drag) = state.tab_drag.as_mut() else { return false };
    let Some((offer, ..)) = drag.over.take() else { return false };
    offer.destroy();
    let _ = drag.events.unbounded_send(Event::Left);
    true
}

pub(super) fn drop_here(state: &mut WaylandClientState) -> bool {
    let Some(drag) = state.tab_drag.as_mut() else { return false };
    let Some((offer, window, position)) = drag.over.take() else { return false };
    drag.dropped = true;
    offer.finish();
    offer.destroy();
    let _ = drag.events.unbounded_send(Event::Drop { window: window.handle(), position });
    true
}

pub(super) fn ended(state: &mut WaylandClientState, source: &wl_data_source::WlDataSource, taken: bool) {
    if state.tab_drag.as_ref().is_none_or(|drag| drag.source != *source) {
        source.destroy();
        return;
    }
    end(state, taken);
}
