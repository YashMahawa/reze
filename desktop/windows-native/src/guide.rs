//! Settings › AI agents' Step-by-step guide, as GTK's popover: a drawn
//! sheet with numbered accent circles, each step's text and its commands in
//! a tinted mono well, and Close. The steps are the shared
//! `reze_services::agent_setup` guides, so every desktop says the same.
use crate::{chrome::Canvas, i18n::tr, picker, repair::Style};
use reze_services::agent_setup::Guide;
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::SetFocus,
        WindowsAndMessaging::*,
    },
};

/// The sheet's width in 96-DPI pixels, and its tallest.
const WIDTH: i32 = 600;
const MAX_HEIGHT: i32 = 720;

struct Sheet {
    title: String,
    steps: Vec<(String, Vec<String>)>,
    style: Style,
    background: HBRUSH,
    canvas: Option<Canvas>,
    /// Title, step number and command fonts, made for the sheet's DPI.
    fonts: std::cell::Cell<(HFONT, HFONT, HFONT)>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.background);
            let (a, b, c) = self.fonts.get();
            for font in [a, b, c] {
                if !font.is_null() {
                    DeleteObject(font as HGDIOBJ);
                }
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Show `guide` over `owner` until Close or Escape.
pub unsafe fn show(owner: HWND, guide: &Guide, style: Style) {
    let (title, steps) = guide.localized(&|text| tr(text).to_owned());
    let sheet = Sheet {
        title,
        steps,
        background: CreateSolidBrush(style.background),
        canvas: Canvas::new().ok(),
        style,
        fonts: std::cell::Cell::new((std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())),
    };
    picker::dialog(owner, &sheet.title.clone(), (300, 300), 0, Some(dialog_proc), (&sheet as *const Sheet) as isize);
}

unsafe fn derived(font: HFONT, height: i32, weight: i32, face: Option<&str>) -> HFONT {
    let mut log = std::mem::zeroed::<LOGFONTW>();
    GetObjectW(font as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, (&mut log as *mut LOGFONTW).cast());
    log.lfHeight = -height;
    log.lfWeight = weight;
    if let Some(face) = face {
        log.lfFaceName = [0; 32];
        for (slot, unit) in log.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
            *slot = unit;
        }
    }
    CreateFontIndirectW(&log)
}

/// One step's places: the number's circle, its text, its command wells.
struct Placed {
    circle: RECT,
    text: RECT,
    wells: Vec<RECT>,
}

/// Lay the steps out from the top for a client `width` wide; returns them
/// and the bottom of the last.
unsafe fn layout(dc: HDC, sheet: &Sheet, dpi: i32, width: i32) -> (Vec<Placed>, i32) {
    let scale = |value: i32| value * dpi / 96;
    let (_, _, mono) = sheet.fonts.get();
    let margin = scale(24);
    let indent = margin + scale(38);
    let right = width - margin;
    let mut y = scale(72);
    let mut placed = Vec::new();
    let measure = |font: HGDIOBJ, text: &str, left: i32, right: i32| {
        let old = SelectObject(dc, font);
        let text = wide(text);
        let mut rect = RECT { left, top: 0, right, bottom: 0 };
        DrawTextW(dc, text.as_ptr(), text.len() as i32 - 1, &mut rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
        SelectObject(dc, old);
        rect.bottom - rect.top
    };
    for (text, commands) in &sheet.steps {
        let circle = RECT { left: margin, top: y, right: margin + scale(26), bottom: y + scale(26) };
        let height = measure(sheet.style.font as HGDIOBJ, text, indent, right);
        let text_rect = RECT { left: indent, top: y + scale(3), right, bottom: y + scale(3) + height };
        let mut bottom = text_rect.bottom;
        let mut wells = Vec::new();
        for command in commands {
            let tall = measure(mono as HGDIOBJ, command, indent + scale(10), right - scale(10));
            let well = RECT { left: indent, top: bottom + scale(6), right, bottom: bottom + scale(6) + tall + scale(12) };
            bottom = well.bottom;
            wells.push(well);
        }
        y = bottom.max(circle.bottom) + scale(14);
        placed.push(Placed { circle, text: text_rect, wells });
    }
    (placed, y)
}

unsafe fn init(dialog: HWND, sheet: &Sheet) -> bool {
    let dpi = GetDpiForWindow(dialog).max(96) as i32;
    let scale = |value: i32| value * dpi / 96;
    sheet.fonts.set((
        derived(sheet.style.font, scale(19), 600, None),
        derived(sheet.style.font, scale(15), 700, None),
        derived(sheet.style.font, scale(14), 400, Some("JetBrains Mono")),
    ));
    let width = scale(WIDTH);
    let dc = GetDC(dialog);
    let (_, bottom) = layout(dc, sheet, dpi, width);
    ReleaseDC(dialog, dc);
    let height = (bottom + scale(10) + scale(36) + scale(24)).min(scale(MAX_HEIGHT));
    // GTK's sheet: no Win32 caption; the title is painted inside.
    picker::sheet_frame(dialog, width, height);
    let close = CreateWindowExW(
        0,
        wide("BUTTON").as_ptr(),
        wide(tr("Close")).as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        width - scale(24) - scale(100),
        height - scale(24) - scale(36),
        scale(100),
        scale(36),
        dialog,
        IDCANCEL as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    if close.is_null() {
        return false;
    }
    SendMessageW(close, WM_SETFONT, sheet.style.font as usize, 1);
    SendMessageW(dialog, DM_SETDEFID, IDCANCEL as usize, 0);
    SetFocus(close);
    true
}

unsafe fn paint(dialog: HWND, sheet: &Sheet) {
    let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
    let dc = BeginPaint(dialog, &mut ps);
    let mut client = RECT::default();
    GetClientRect(dialog, &mut client);
    let dpi = GetDpiForWindow(dialog).max(96) as i32;
    let scale = |value: i32| value * dpi / 96;
    let style = &sheet.style;
    let (placed, _) = layout(dc, sheet, dpi, client.right);
    // Steps past the sheet's foot (a very long translation) are cut at the
    // Close button rather than drawn over it.
    let foot = client.bottom - scale(70);
    let well = crate::platform::mix(style.background, style.text, 7);
    if let Some(canvas) = &sheet.canvas {
        let edge = crate::platform::mix(style.background, style.text, 16);
        let radius = picker::sheet_radius(dialog) as f32;
        let _ = canvas.paint(dc, client, style.background, |canvas| {
            canvas.rounded(RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, radius, style.background, Some(edge));
            for step in placed.iter().filter(|step| step.circle.top < foot) {
                canvas.pill(step.circle, style.accent, None);
                for rect in step.wells.iter().filter(|rect| rect.bottom <= foot) {
                    canvas.rounded(*rect, scale(9) as f32, well, None);
                }
            }
        });
    }
    let (title_font, number_font, mono) = sheet.fonts.get();
    SetBkMode(dc, TRANSPARENT as i32);
    let draw = |font: HFONT, color: u32, text: &str, mut rect: RECT, flags: u32| {
        let old = SelectObject(dc, font as HGDIOBJ);
        SetTextColor(dc, color);
        let text = wide(text);
        DrawTextW(dc, text.as_ptr(), text.len() as i32 - 1, &mut rect, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    };
    draw(
        title_font,
        style.text,
        &sheet.title,
        RECT { left: scale(24), top: scale(20), right: client.right - scale(24), bottom: scale(56) },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    for (index, (step, (text, commands))) in placed.iter().zip(&sheet.steps).enumerate() {
        if step.circle.top >= foot {
            break;
        }
        draw(number_font, style.on_accent, &(index + 1).to_string(), step.circle, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        draw(style.font, style.text, text, step.text, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL);
        for (rect, command) in step.wells.iter().zip(commands).filter(|(rect, _)| rect.bottom <= foot) {
            let inner = RECT { left: rect.left + scale(10), top: rect.top + scale(6), right: rect.right - scale(10), bottom: rect.bottom - scale(6) };
            draw(mono, style.text, command, inner, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL);
        }
    }
    EndPaint(dialog, &ps);
}

/// Close: a tonal pill, as the repair sheet's Cancel.
unsafe fn draw_button(sheet: &Sheet, item: &DRAWITEMSTRUCT) {
    let style = &sheet.style;
    let area = item.rcItem;
    let focused = item.itemState & ODS_FOCUS != 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let fill = crate::platform::mix(style.background, style.text, if pressed { 16 } else { 9 });
    if let Some(canvas) = &sheet.canvas {
        let _ = canvas.paint(item.hDC, area, style.background, |canvas| {
            let rect = RECT { left: 1, top: 1, right: area.right - area.left - 1, bottom: area.bottom - area.top - 1 };
            canvas.pill(rect, fill, focused.then_some(style.accent));
        });
    }
    let old = SelectObject(item.hDC, style.font as HGDIOBJ);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    SetTextColor(item.hDC, style.text);
    let label = wide(tr("Close"));
    let mut rect = area;
    DrawTextW(item.hDC, label.as_ptr(), label.len() as i32 - 1, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(item.hDC, old);
}

unsafe extern "system" fn dialog_proc(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(dialog, GWLP_USERDATA, l);
        if !init(dialog, &*(l as *const Sheet)) {
            EndDialog(dialog, 0);
        }
        return 0;
    }
    let Some(sheet) = (GetWindowLongPtrW(dialog, GWLP_USERDATA) as *const Sheet).as_ref() else {
        return 0;
    };
    match msg {
        WM_PAINT => paint(dialog, sheet),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLORDLG | WM_CTLCOLORBTN => {
            SetBkColor(w as HDC, sheet.style.background);
            return sheet.background as isize;
        }
        WM_DRAWITEM if l != 0 => draw_button(sheet, &*(l as *const DRAWITEMSTRUCT)),
        WM_COMMAND if matches!((w & 0xffff) as i32, IDOK | IDCANCEL) => {
            EndDialog(dialog, 0);
        }
        WM_CLOSE => {
            EndDialog(dialog, 0);
        }
        _ => return 0,
    }
    1
}
