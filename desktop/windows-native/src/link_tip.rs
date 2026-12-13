//! Hover previews of links, as GTK's: a note link shows the note's name and
//! its opening text (or the linked heading's section, or the `^block`
//! line); a web link shows its address. One drawn popup for Read and the
//! editors, frosted and rounded like Reze's menus, never a stock tooltip.
use crate::chrome::Canvas;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

const CLASS: *const u16 = windows_sys::w!("Reze.LinkTip");
/// The widest the popup grows, in 96-DPI pixels.
const WIDTH: i32 = 420;

#[derive(Clone, Copy)]
pub struct Colors {
    pub surface: u32,
    pub ink: u32,
}

struct Tip {
    title: Vec<u16>,
    excerpt: Vec<u16>,
    colors: Colors,
    font: HFONT,
    bold: HFONT,
    /// Where the title and the excerpt go, in client pixels.
    title_rect: RECT,
    excerpt_rect: RECT,
    edge: Cell<Option<u32>>,
    canvas: Canvas,
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static MODEL: RefCell<Option<Tip>> = const { RefCell::new(None) };
    /// The bold cut of the interface font, per regular font handle.
    static BOLD: Cell<(HFONT, HFONT)> = const { Cell::new((null_mut(), null_mut())) };
}

/// Shows `title` over `excerpt` below the screen point `at` (above it when
/// there is no room), on the monitor `owner` is on.
pub unsafe fn show(owner: HWND, at: POINT, title: &str, excerpt: &str, colors: Colors, font: HFONT) {
    hide();
    if title.is_empty() {
        return;
    }
    let dpi = GetDpiForWindow(owner).max(96) as i32;
    let px = |value: i32| value * dpi / 96;
    let bold = bold(font);
    let title_wide: Vec<u16> = title.encode_utf16().collect();
    let excerpt_wide: Vec<u16> = excerpt.encode_utf16().collect();
    // Measure both parts at the widest the popup may be.
    let (pad_x, pad_y, gap) = (px(14), px(10), px(4));
    let inner = px(WIDTH) - pad_x * 2;
    let dc = GetDC(owner);
    let measure = |text: &[u16], face: HFONT| -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        let old = SelectObject(dc, face);
        let mut rect = RECT { left: 0, top: 0, right: inner, bottom: 0 };
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
        SelectObject(dc, old);
        (rect.right - rect.left, rect.bottom - rect.top)
    };
    let (title_w, title_h) = measure(&title_wide, bold);
    let (excerpt_w, excerpt_h) = measure(&excerpt_wide, font);
    ReleaseDC(owner, dc);
    let width = title_w.max(excerpt_w).min(inner) + pad_x * 2;
    let height = pad_y * 2 + title_h + if excerpt_h > 0 { gap + excerpt_h } else { 0 };
    // Below the pointer, or above it at the bottom of the screen.
    let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(monitor, &mut info);
    let work = info.rcWork;
    let x = (at.x - px(12)).clamp(work.left, (work.right - width).max(work.left));
    let below = at.y + px(24);
    let y = if below + height <= work.bottom { below } else { (at.y - px(10) - height).max(work.top) };
    let title_rect = RECT { left: pad_x, top: pad_y, right: width - pad_x, bottom: pad_y + title_h };
    let excerpt_rect = RECT { left: pad_x, top: title_rect.bottom + gap, right: width - pad_x, bottom: height - pad_y };
    let canvas = Canvas::default();
    // GTK's frosted surface: the page under it, blurred, through the tint.
    canvas.set_backdrop(crate::chrome::frosted(x, y, width, height), 214);
    MODEL.with(|model| {
        *model.borrow_mut() = Some(Tip {
            title: title_wide,
            excerpt: excerpt_wide,
            colors,
            font,
            bold,
            title_rect,
            excerpt_rect,
            edge: Cell::new(None),
            canvas,
        });
    });
    let instance = GetWindowLongPtrW(owner, GWLP_HINSTANCE) as HINSTANCE;
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: CLASS,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        CLASS,
        windows_sys::w!("Link preview"),
        WS_POPUP,
        x,
        y,
        width,
        height,
        owner,
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        MODEL.with(|model| model.borrow_mut().take());
        return;
    }
    // Windows 11 rounds it and draws the hairline, as Reze's menus.
    let corners = DWMWCP_ROUND;
    let rounded = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&corners as *const i32).cast(), 4);
    let border = crate::platform::mix(colors.surface, colors.ink, 18);
    if rounded != 0 {
        MODEL.with(|model| {
            if let Some(model) = model.borrow().as_ref() {
                model.edge.set(Some(border));
            }
        });
    }
    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&border as *const u32).cast(), 4);
    WINDOW.with(|window| window.set(hwnd));
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
}

pub unsafe fn hide() {
    let hwnd = WINDOW.with(|window| window.replace(null_mut()));
    if !hwnd.is_null() {
        DestroyWindow(hwnd);
    }
    MODEL.with(|model| model.borrow_mut().take());
}

pub fn shown() -> bool {
    WINDOW.with(|window| !window.get().is_null())
}

/// The interface font in bold, made once per font.
unsafe fn bold(font: HFONT) -> HFONT {
    let (regular, cached) = BOLD.with(Cell::get);
    if regular == font && !cached.is_null() {
        return cached;
    }
    let mut face = LOGFONTW::default();
    if GetObjectW(font, std::mem::size_of::<LOGFONTW>() as i32, (&mut face as *mut LOGFONTW).cast()) == 0 {
        return font;
    }
    face.lfWeight = 700;
    let made = CreateFontIndirectW(&face);
    if made.is_null() {
        return font;
    }
    if !cached.is_null() {
        DeleteObject(cached);
    }
    BOLD.with(|bold| bold.set((font, made)));
    made
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            MODEL.with(|model| {
                let model = model.borrow();
                let Some(tip) = model.as_ref() else { return };
                let painted = tip
                    .canvas
                    .paint(hdc, area, tip.colors.surface, |canvas| {
                        if let Some(edge) = tip.edge.get() {
                            canvas.rounded(area, 0.0, tip.colors.surface, Some(edge));
                        }
                    })
                    .is_ok();
                if !painted {
                    let brush = CreateSolidBrush(tip.colors.surface);
                    FillRect(hdc, &area, brush);
                    DeleteObject(brush);
                }
                SetBkMode(hdc, TRANSPARENT as i32);
                let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | DT_END_ELLIPSIS;
                let old = SelectObject(hdc, tip.bold);
                SetTextColor(hdc, tip.colors.ink);
                let mut rect = tip.title_rect;
                DrawTextW(hdc, tip.title.as_ptr(), tip.title.len() as i32, &mut rect, flags);
                if !tip.excerpt.is_empty() {
                    SelectObject(hdc, tip.font);
                    // The excerpt is quieter than the name, as GTK's.
                    SetTextColor(hdc, crate::platform::mix(tip.colors.surface, tip.colors.ink, 78));
                    let mut rect = tip.excerpt_rect;
                    DrawTextW(hdc, tip.excerpt.as_ptr(), tip.excerpt.len() as i32, &mut rect, flags);
                }
                SelectObject(hdc, old);
            });
            EndPaint(hwnd, &paint);
            0
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}
