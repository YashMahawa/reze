//! A picture under the pointer above every window, for a tab dragged out of
//! its own (Reze). GPUI draws a drag only inside the window that began it.

use std::cell::Cell;

use windows::Win32::{Foundation::*, Graphics::Gdi::*, UI::Input::KeyboardAndMouse::*, UI::WindowsAndMessaging::*};
use windows::core::w;

use crate::get_module_handle;

/// Premultiplied BGRA rows, and where in them the pointer holds it.
pub struct Ghost {
    pub width: i32,
    pub height: i32,
    pub grab: (i32, i32),
    pub pixels: Vec<u8>,
}

thread_local! {
    static SHOWN: Cell<Option<(HWND, (i32, i32))>> = const { Cell::new(None) };
}

fn pointer() -> Option<POINT> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok().map(|_| at)
}

/// Whether the pointer is over a window that is not the one in use, which
/// holds the drag: another's in front of it, or beside it.
pub fn pointer_elsewhere() -> bool {
    let Some(at) = pointer() else { return false };
    unsafe {
        let under = WindowFromPoint(at);
        let mine = GetActiveWindow();
        !under.is_invalid() && !mine.is_invalid() && GetAncestor(under, GA_ROOT) != mine
    }
}

/// Whether the main mouse button is still down.
pub fn held() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(button.0)) < 0
    }
}

/// Follow the pointer, drawing with `make` the first time. False when there
/// is no picture.
pub fn show(make: impl FnOnce() -> Option<Ghost>) -> bool {
    let Some(at) = pointer() else { return SHOWN.get().is_some() };
    if let Some((window, grab)) = SHOWN.get() {
        unsafe {
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), at.x - grab.0, at.y - grab.1, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        return true;
    }
    let Some(ghost) = make() else { return false };
    if ghost.width <= 0 || ghost.height <= 0 || ghost.pixels.len() != (ghost.width * ghost.height * 4) as usize {
        return false;
    }
    unsafe {
        // Clicks and drops pass through it, and it never takes the focus.
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let Ok(window) = CreateWindowExW(style, w!("STATIC"), w!(""), WS_POPUP, 0, 0, ghost.width, ghost.height, None, None, Some(get_module_handle().into()), None) else {
            return false;
        };
        let origin = POINT { x: at.x - ghost.grab.0, y: at.y - ghost.grab.1 };
        if paint(window, &ghost, origin) {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            SHOWN.set(Some((window, ghost.grab)));
        } else {
            let _ = DestroyWindow(window);
        }
    }
    SHOWN.get().is_some()
}

unsafe fn paint(window: HWND, ghost: &Ghost, origin: POINT) -> bool {
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ghost.width,
                // Rows from the top.
                biHeight: -ghost.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let mut painted = false;
        if let Ok(bitmap) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(ghost.pixels.as_ptr(), bits.cast::<u8>(), ghost.pixels.len());
                let old = SelectObject(memory, bitmap.into());
                let size = SIZE { cx: ghost.width, cy: ghost.height };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                painted = UpdateLayeredWindow(window, Some(screen), Some(&origin), Some(&size), Some(memory), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA).is_ok();
                SelectObject(memory, old);
            }
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        painted
    }
}

pub fn hide() {
    if let Some((window, _)) = SHOWN.take() {
        unsafe {
            let _ = DestroyWindow(window);
        }
    }
}
