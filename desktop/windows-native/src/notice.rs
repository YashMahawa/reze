//! Reze's own message dialog, in place of the stock Windows message box: a
//! rounded sheet in the app's colors with pill buttons, as GTK's dialogs.

use crate::chrome::Canvas;
use std::cell::Cell;
use std::ptr::null;
use std::sync::Mutex;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::SetFocus,
        WindowsAndMessaging::*,
    },
};

/// The app's colors (COLORREF) and font, kept current by the main window.
#[derive(Clone, Copy)]
pub struct Colors {
    pub background: u32,
    pub text: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub button: u32,
    pub font: isize,
}

pub static COLORS: Mutex<Option<Colors>> = Mutex::new(None);

const FIRST: i32 = 3000;
const WIDTH: i32 = 440;

struct Model<'a> {
    /// A bold heading over the text (the unsaved-changes prompt's).
    title: Option<&'a str>,
    title_font: HFONT,
    text: &'a str,
    buttons: &'a [&'a str],
    /// The button Enter presses (focused first).
    default: usize,
    colors: Colors,
    chrome: Canvas,
    brush: Cell<HBRUSH>,
    icons: std::cell::RefCell<crate::icons::Icons>,
}

/// GTK's round close button on a titled prompt (it cancels).
const CLOSE: i32 = FIRST - 1;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe fn scale(hwnd: HWND, value: i32) -> i32 {
    value * GetDpiForWindow(hwnd).max(96) as i32 / 96
}

/// Tell the person something, with one OK button.
pub unsafe fn tell(owner: HWND, text: &str) {
    ask(owner, text, &[crate::i18n::tr("OK")]);
}

/// Ask with the given buttons, the last one primary; `None` when dismissed.
pub unsafe fn ask(owner: HWND, text: &str, buttons: &[&str]) -> Option<usize> {
    ask_default(owner, text, buttons, buttons.len().saturating_sub(1))
}

/// As `ask`, with Enter on button `default` (a question whose primary
/// answer discards something keeps the safe one under Enter).
pub unsafe fn ask_default(owner: HWND, text: &str, buttons: &[&str], default: usize) -> Option<usize> {
    ask_titled(owner, None, text, buttons, default)
}

/// As `ask_default`, under a heading in GTK's dialog title style.
pub unsafe fn ask_titled(owner: HWND, title: Option<&str>, text: &str, buttons: &[&str], default: usize) -> Option<usize> {
    let colors = COLORS.lock().ok().and_then(|colors| *colors).unwrap_or(Colors {
        background: 0x00f8f3fb,
        text: 0x001c1b1f,
        accent: 0x002a2ac0,
        on_accent: 0x00ffffff,
        button: 0x00e8e0ec,
        font: GetStockObject(DEFAULT_GUI_FONT) as isize,
    });
    let title_font = if title.is_some() {
        let mut font: LOGFONTW = std::mem::zeroed();
        GetObjectW(colors.font as HGDIOBJ, size_of::<LOGFONTW>() as i32, (&mut font as *mut LOGFONTW).cast());
        font.lfHeight = font.lfHeight * 5 / 4;
        font.lfWeight = 600;
        CreateFontIndirectW(&font)
    } else {
        std::ptr::null_mut()
    };
    let model = Model {
        title,
        title_font,
        text,
        buttons,
        default: default.min(buttons.len().saturating_sub(1)),
        colors,
        chrome: Canvas::default(),
        brush: Cell::new(CreateSolidBrush(colors.background)),
        icons: std::cell::RefCell::new(crate::icons::Icons::default()),
    };
    let mut storage = [0u32; 8];
    let words = std::slice::from_raw_parts_mut(storage.as_mut_ptr().cast::<u16>(), 16);
    let style = WS_POPUP;
    words[0] = style as u16;
    words[1] = (style >> 16) as u16;
    words[7] = 200;
    words[8] = 80;
    // GTK's scrim behind the prompt.
    let _scrim = crate::picker::scrim(owner);
    let result = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        storage.as_ptr().cast::<DLGTEMPLATE>(),
        owner,
        Some(proc),
        (&model as *const Model) as isize,
    );
    DeleteObject(model.brush.get());
    if !title_font.is_null() {
        DeleteObject(title_font as HGDIOBJ);
    }
    (result >= FIRST as isize).then(|| (result - FIRST as isize) as usize)
}

unsafe fn measure(hwnd: HWND, font: HFONT, text: &str, top: i32) -> RECT {
    measure_in(hwnd, font, text, top, WIDTH - 56)
}

unsafe fn measure_in(hwnd: HWND, font: HFONT, text: &str, top: i32, width: i32) -> RECT {
    let dc = GetDC(hwnd);
    let old = SelectObject(dc, font as HGDIOBJ);
    let mut rect = RECT { left: 0, top: 0, right: scale(hwnd, width), bottom: 0 };
    DrawTextW(dc, wide(text).as_ptr(), -1, &mut rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(dc, old);
    ReleaseDC(hwnd, dc);
    RECT { left: scale(hwnd, 28), top, right: scale(hwnd, 28) + rect.right, bottom: top + rect.bottom }
}

/// The heading's box; empty (at the top padding) without one.
unsafe fn title_rect(hwnd: HWND, model: &Model) -> RECT {
    match model.title {
        // Clear of the close button.
        Some(title) => measure_in(hwnd, model.title_font, title, scale(hwnd, 24), WIDTH - 56 - 48),
        None => RECT { left: scale(hwnd, 28), top: scale(hwnd, 26), right: scale(hwnd, 28), bottom: scale(hwnd, 26) },
    }
}

unsafe fn text_rect(hwnd: HWND, model: &Model) -> RECT {
    let top = if model.title.is_some() { title_rect(hwnd, model).bottom + scale(hwnd, 10) } else { scale(hwnd, 26) };
    measure(hwnd, model.colors.font as HFONT, model.text, top)
}

unsafe fn install(hwnd: HWND, model: &Model) {
    let text = text_rect(hwnd, model);
    let width = scale(hwnd, WIDTH);
    let height = text.bottom + scale(hwnd, 26 + 40 + 22);
    // GTK's sheet: centred on the window, rounded by its region (DWM's
    // corners are not drawn everywhere, a VM's included); the edge is painted.
    crate::picker::sheet_frame(hwnd, width, height);
    let mut right = width - scale(hwnd, 20);
    let mut focus: HWND = std::ptr::null_mut();
    for (index, title) in model.buttons.iter().enumerate().rev() {
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, model.colors.font as HFONT);
        let mut size = RECT::default();
        DrawTextW(dc, wide(title).as_ptr(), -1, &mut size, DT_CALCRECT | DT_SINGLELINE);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
        let button_width = (size.right + scale(hwnd, 40)).max(scale(hwnd, 96));
        right -= button_width;
        let button = CreateWindowExW(
            0,
            windows_sys::w!("BUTTON"),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            right,
            height - scale(hwnd, 22 + 40),
            button_width,
            scale(hwnd, 40),
            hwnd,
            (FIRST + index as i32) as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(button, WM_SETFONT, model.colors.font as usize, 1);
        right -= scale(hwnd, 8);
        if index == model.default {
            focus = button;
        }
    }
    if model.title.is_some() {
        let close = CreateWindowExW(
            0,
            windows_sys::w!("BUTTON"),
            wide(crate::i18n::tr("Close")).as_ptr(),
            WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
            width - scale(hwnd, 16 + 36),
            scale(hwnd, 16),
            scale(hwnd, 36),
            scale(hwnd, 36),
            hwnd,
            CLOSE as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(close, WM_SETFONT, model.colors.font as usize, 1);
    }
    SetFocus(focus);
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = ((a >> shift) & 255, (b >> shift) & 255);
        ((x * (100 - percent) + y * percent) / 100) << shift
    };
    channel(0) | channel(8) | channel(16)
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    if message == WM_INITDIALOG {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, l);
        install(hwnd, &*(l as *const Model));
        return 0;
    }
    let Some(model) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Model).as_ref() else {
        return 0;
    };
    let colors = model.colors;
    match message {
        WM_ERASEBKGND => return 1,
        WM_CTLCOLORDLG | WM_CTLCOLORBTN => return model.brush.get() as isize,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            FillRect(dc, &area, model.brush.get());
            let old = SelectObject(dc, colors.font as HFONT);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, colors.text);
            let mut text = text_rect(hwnd, model);
            DrawTextW(dc, wide(model.text).as_ptr(), -1, &mut text, DT_WORDBREAK | DT_NOPREFIX);
            if let Some(title) = model.title {
                SelectObject(dc, model.title_font as HGDIOBJ);
                let mut heading = title_rect(hwnd, model);
                DrawTextW(dc, wide(title).as_ptr(), -1, &mut heading, DT_WORDBREAK | DT_NOPREFIX);
            }
            SelectObject(dc, old);
            let pen = CreatePen(PS_SOLID, 1, mix(colors.background, colors.text, 16));
            let (old_pen, old_brush) = (SelectObject(dc, pen as HGDIOBJ), SelectObject(dc, GetStockObject(NULL_BRUSH)));
            let radius = crate::picker::sheet_radius(hwnd) * 2;
            RoundRect(dc, 0, 0, area.right, area.bottom, radius, radius);
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(pen as HGDIOBJ);
            EndPaint(hwnd, &paint);
            return 1;
        }
        WM_DRAWITEM if l != 0 && (*(l as *const DRAWITEMSTRUCT)).CtlID as i32 == CLOSE => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let fill = mix(colors.background, colors.text, 8);
            let r = item.rcItem;
            let _ = model.chrome.paint(item.hDC, r, colors.background, |canvas| {
                canvas.pill(r, fill, (item.itemState & ODS_FOCUS != 0).then_some(colors.text));
            });
            let size = scale(hwnd, 18);
            let _ = model.icons.borrow_mut().draw(crate::icons::Icon::Close, item.hDC, (r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2, size, colors.text, fill);
            return 1;
        }
        WM_DRAWITEM if l != 0 => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let primary = item.CtlID as usize + 1 == FIRST as usize + model.buttons.len();
            let (fill, ink) = if primary { (colors.accent, colors.on_accent) } else { (colors.button, colors.text) };
            let focus = item.itemState & ODS_FOCUS != 0;
            let _ = model.chrome.paint(item.hDC, item.rcItem, colors.background, |canvas| {
                canvas.pill(item.rcItem, fill, focus.then_some(colors.text));
            });
            let old = SelectObject(item.hDC, colors.font as HFONT);
            SetBkMode(item.hDC, TRANSPARENT as i32);
            SetTextColor(item.hDC, ink);
            let mut caption = [0u16; 64];
            let count = GetWindowTextW(item.hwndItem, caption.as_mut_ptr(), caption.len() as i32);
            let mut rect = item.rcItem;
            DrawTextW(item.hDC, caption.as_ptr(), count, &mut rect, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            SelectObject(item.hDC, old);
            return 1;
        }
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            if id >= FIRST {
                EndDialog(hwnd, id as isize);
            } else if id == IDCANCEL || id == CLOSE {
                EndDialog(hwnd, 0);
            } else if id == IDOK {
                // Enter presses the focused button, else the primary one.
                let focused = GetDlgCtrlID(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus());
                let chosen = if focused >= FIRST { focused } else { FIRST + model.buttons.len() as i32 - 1 };
                EndDialog(hwnd, chosen as isize);
            }
            return 1;
        }
        WM_CLOSE => {
            EndDialog(hwnd, 0);
            return 1;
        }
        _ => {}
    }
    0
}
