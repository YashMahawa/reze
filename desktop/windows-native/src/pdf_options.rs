//! PDF options before export, as GTK's and Android's PDF sheet: paper,
//! margins, text size, line spacing and page numbers. Kept for next time.
use crate::picker;
use serde_json::{json, Value};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::{DRAWITEMSTRUCT, ODS_FOCUS}, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

const PAPER: i32 = 1801;
const MARGIN: i32 = 1802;
const SIZE: i32 = 1803;
const SPACING: i32 = 1804;
const NUMBERS: i32 = 1805;
const SIZES: [(&str, &str); 11] = [
    ("a4", "A4"), ("a3", "A3"), ("a5", "A5"), ("a6", "A6"), ("iso-b4", "B4 (ISO)"),
    ("iso-b5", "B5 (ISO)"), ("iso-b6", "B6 (ISO)"), ("letter", "Letter"), ("legal", "Legal"),
    ("tabloid", "Tabloid"), ("executive", "Executive"),
];

struct State {
    options: Value,
    background: u32,
    text: u32,
    /// The chosen paper (index into SIZES) and the page-numbers switch,
    /// drawn controls rather than Win32's combo box and checkbox.
    paper: usize,
    numbers: bool,
    /// GTK's entry fill, and its brush for the fields.
    field: u32,
    field_brush: HBRUSH,
    /// Export (accent) and Cancel (surface) pills, as Reze's prompts.
    pills: [(u32, u32); 2],
    brush: HBRUSH,
    canvas: Option<crate::chrome::Canvas>,
}

fn wide(text: &str) -> Vec<u16> {
    crate::i18n::tr(text).encode_utf16().chain([0]).collect()
}

/// The options to export with, or None when cancelled.
pub unsafe fn ask(owner: HWND, saved: Option<&Value>, background: u32, text: u32, accent: (u32, u32), surface: u32) -> Option<Value> {
    let options = saved.cloned().unwrap_or_else(|| json!({}));
    let current = options["pageSize"].as_str().unwrap_or("a4").to_owned();
    let field = crate::platform::mix(background, text, 8);
    let mut state = State {
        paper: SIZES.iter().position(|(code, _)| *code == current).unwrap_or(0),
        numbers: options["pageNumbers"].as_bool().unwrap_or(true),
        field,
        field_brush: CreateSolidBrush(field),
        options,
        background,
        text,
        pills: [accent, (surface, text)],
        brush: CreateSolidBrush(background),
        canvas: crate::chrome::Canvas::new().ok(),
    };
    let result = picker::dialog(owner, crate::i18n::tr("PDF options"), (250, 196), 0, Some(proc_), (&mut state as *mut State) as isize);
    DeleteObject(state.brush);
    DeleteObject(state.field_brush);
    (result == IDOK as isize).then_some(state.options)
}

unsafe fn field(dialog: HWND, id: i32) -> String {
    let mut buffer = [0u16; 32];
    let length = GetWindowTextW(GetDlgItem(dialog, id), buffer.as_mut_ptr(), 32).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

unsafe extern "system" fn proc_(dialog: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    let state = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut State;
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(dialog, GWLP_USERDATA, lparam);
            let state = &*(lparam as *const State);
            let scale = |value: i32| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
            let font = crate::platform::ui_font(dialog);
            let instance = GetModuleHandleW(null());
            let add = |class: &str, title: &str, id: i32, style: u32, x: i32, y: i32, w: i32, h: i32| {
                let control = CreateWindowExW(
                    0, wide(class).as_ptr(), wide(title).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style, scale(x), scale(y), scale(w), scale(h),
                    dialog, id as isize as HMENU, instance, null(),
                );
                SendMessageW(control, WM_SETFONT, font as usize, 1);
                control
            };
            let o = &state.options;
            // GTK's sheet: no Win32 caption; the title is painted inside.
            picker::sheet_frame(dialog, scale(410), scale(374));
            let rows: [(&str, i32); 4] = [("Paper", PAPER), ("Margins (mm)", MARGIN), ("Text size (pt)", SIZE), ("Line spacing", SPACING)];
            for (row, (label, id)) in rows.iter().enumerate() {
                let y = 72 + row as i32 * 46;
                add("STATIC", label, -1, 0, 24, y + 6, 170, 24);
                if *id == PAPER {
                    // GTK's dropdown: a tonal pill that opens Reze's menu.
                    add("BUTTON", SIZES[state.paper].1, PAPER, BS_OWNERDRAW as u32 | WS_TABSTOP, 204, y - 2, 182, 36);
                } else {
                    let value = match *id {
                        MARGIN => o["margin"].as_f64().unwrap_or(14.0),
                        SIZE => o["fontSize"].as_f64().unwrap_or(10.5),
                        _ => o["lineHeight"].as_f64().unwrap_or(1.5),
                    };
                    // Borderless, inside the rounded well WM_PAINT draws.
                    add("EDIT", &format!("{value}"), *id, WS_TABSTOP | ES_AUTOHSCROLL as u32, 216, y + 6, 96, 22);
                }
            }
            // GTK's switch row: the title, the switch at the row's end.
            add("BUTTON", "Page numbers", NUMBERS, BS_OWNERDRAW as u32 | WS_TABSTOP, 24, 256, 362, 34);
            // GTK's order: Cancel, then the accent default at the end.
            add("BUTTON", "Cancel", IDCANCEL, BS_OWNERDRAW as u32 | WS_TABSTOP, 136, 314, 100, 36);
            add("BUTTON", "Export PDF…", IDOK, BS_OWNERDRAW as u32 | WS_TABSTOP, 246, 314, 140, 36);
            1
        }
        WM_CTLCOLOREDIT if !state.is_null() => {
            let state = &*state;
            SetBkColor(wparam as HDC, state.field);
            SetTextColor(wparam as HDC, state.text);
            state.field_brush as isize
        }
        // GTK's entries: each field sits in a rounded, lightly filled well.
        WM_PAINT if !state.is_null() => {
            let state = &*state;
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(dialog, &mut paint);
            let mut client = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
            GetClientRect(dialog, &mut client);
            let wells: Vec<_> = [MARGIN, SIZE, SPACING]
                .iter()
                .map(|id| {
                    let mut rect = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
                    GetWindowRect(GetDlgItem(dialog, *id), &mut rect);
                    MapWindowPoints(std::ptr::null_mut(), dialog, (&mut rect as *mut windows_sys::Win32::Foundation::RECT).cast(), 2);
                    let pad = (rect.bottom - rect.top) / 2;
                    windows_sys::Win32::Foundation::RECT { left: rect.left - pad, top: rect.top - pad * 2 / 3, right: rect.right + pad, bottom: rect.bottom + pad * 2 / 3 }
                })
                .collect();
            if let Some(canvas) = &state.canvas {
                let radius = 12.0 * GetDpiForWindow(dialog).max(96) as f32 / 96.0;
                let edge = crate::platform::mix(state.background, state.text, 16);
                let sheet = picker::sheet_radius(dialog) as f32;
                let _ = canvas.paint(dc, client, state.background, |canvas| {
                    // The hairline the rounded window region would cut off.
                    canvas.rounded(windows_sys::Win32::Foundation::RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, sheet, state.background, Some(edge));
                    for well in &wells {
                        canvas.rounded(*well, radius, state.field, None);
                    }
                });
            }
            // The title, as GTK's sheet heading (19 px, semibold).
            let dpi = GetDpiForWindow(dialog).max(96) as i32;
            let mut face = std::mem::zeroed::<LOGFONTW>();
            GetObjectW(crate::platform::ui_font(dialog) as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, (&mut face as *mut LOGFONTW).cast());
            face.lfHeight = -(19 * dpi / 96);
            face.lfWeight = 600;
            let heading = CreateFontIndirectW(&face);
            let old = SelectObject(dc, heading as HGDIOBJ);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, state.text);
            let title = wide("PDF options");
            let mut at = windows_sys::Win32::Foundation::RECT { left: 24 * dpi / 96, top: 22 * dpi / 96, right: client.right, bottom: 56 * dpi / 96 };
            DrawTextW(dc, title.as_ptr(), title.len() as i32 - 1, &mut at, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
            DeleteObject(heading as HGDIOBJ);
            EndPaint(dialog, &paint);
            1
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN if !state.is_null() => {
            let state = &*state;
            SetBkColor(wparam as HDC, state.background);
            SetTextColor(wparam as HDC, state.text);
            state.brush as isize
        }
        WM_DRAWITEM if lparam != 0 && !state.is_null() => {
            let state = &*state;
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            if item.CtlID as i32 == NUMBERS {
                draw_switch_row(state, item);
                return 1;
            }
            let paper = item.CtlID as i32 == PAPER;
            let (fill, ink) = if paper {
                (crate::platform::mix(state.background, state.text, 10), state.text)
            } else {
                state.pills[usize::from(item.CtlID as i32 != IDOK)]
            };
            if let Some(canvas) = &state.canvas {
                let _ = canvas.paint(item.hDC, item.rcItem, state.background, |canvas| {
                    canvas.pill(item.rcItem, fill, (item.itemState & ODS_FOCUS != 0).then_some(ink));
                });
            }
            let old = SelectObject(item.hDC, SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HFONT);
            SetBkMode(item.hDC, TRANSPARENT as i32);
            SetTextColor(item.hDC, ink);
            let mut label = [0u16; 32];
            let count = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
            let mut rect = item.rcItem;
            if paper {
                // Left-aligned like GTK's dropdown, its chevron at the end.
                let dpi = GetDpiForWindow(dialog).max(96) as i32;
                rect.left += 16 * dpi / 96;
                rect.right -= 34 * dpi / 96;
                DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
                if let Some(canvas) = &state.canvas {
                    let r = item.rcItem;
                    let size = 20 * dpi / 96;
                    let at = windows_sys::Win32::Foundation::RECT { left: r.right - size - 12 * dpi / 96, top: (r.top + r.bottom - size) / 2, right: r.right - 12 * dpi / 96, bottom: (r.top + r.bottom + size) / 2 };
                    let _ = canvas.paint(item.hDC, at, fill, |canvas| {
                        canvas.chevron((at.left + at.right) as f32 / 2.0, (at.top + at.bottom) as f32 / 2.0, dpi as f32 / 96.0, false, ink);
                    });
                }
            } else {
                DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            SelectObject(item.hDC, old);
            1
        }
        WM_COMMAND => match (wparam & 0xffff) as i32 {
            PAPER if !state.is_null() => {
                let state = &mut *state;
                let button = GetDlgItem(dialog, PAPER);
                let mut anchor = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
                GetWindowRect(button, &mut anchor);
                let items: Vec<crate::menu::Item> = SIZES
                    .iter()
                    .enumerate()
                    .map(|(index, (_, name))| {
                        let mut item = crate::menu::Item::new(index + 1, *name);
                        item.checked = index == state.paper;
                        item.highlighted = index == state.paper;
                        item
                    })
                    .collect();
                let style = crate::menu::Style {
                    background: state.background,
                    selected: crate::platform::mix(state.background, state.text, 12),
                    ink: state.text,
                    font: SendMessageW(button, WM_GETFONT, 0, 0) as HFONT,
                };
                let chosen = crate::menu::show(dialog, anchor, &items, style);
                if chosen > 0 {
                    state.paper = chosen - 1;
                    SetWindowTextW(button, wide(SIZES[state.paper].1).as_ptr());
                    InvalidateRect(button, null(), 0);
                }
                1
            }
            NUMBERS if !state.is_null() => {
                let state = &mut *state;
                state.numbers = !state.numbers;
                InvalidateRect(GetDlgItem(dialog, NUMBERS), null(), 0);
                1
            }
            IDOK if !state.is_null() => {
                let state = &mut *state;
                let number = |id: i32, low: f64, high: f64, fallback: f64| {
                    field(dialog, id).trim().replace(',', ".").parse::<f64>().map_or(fallback, |value| value.clamp(low, high))
                };
                let paper = state.paper.min(SIZES.len() - 1);
                state.options = json!({
                    "pageSize": SIZES[paper].0,
                    "margin": number(MARGIN, 4.0, 60.0, 14.0),
                    "fontSize": (number(SIZE, 5.0, 24.0, 10.5) * 2.0).round() / 2.0,
                    "lineHeight": number(SPACING, 0.9, 2.2, 1.5),
                    "pageNumbers": state.numbers,
                });
                EndDialog(dialog, IDOK as isize);
                1
            }
            IDCANCEL => {
                EndDialog(dialog, IDCANCEL as isize);
                1
            }
            _ => 0,
        },
        WM_CLOSE => {
            EndDialog(dialog, IDCANCEL as isize);
            1
        }
        _ => 0,
    }
}

/// GTK's switch row: the title at the start, the switch at the end.
unsafe fn draw_switch_row(state: &State, item: &DRAWITEMSTRUCT) {
    let r = item.rcItem;
    let dpi = GetDpiForWindow(item.hwndItem).max(96) as i32;
    let height = 26 * dpi / 96;
    let track = windows_sys::Win32::Foundation::RECT { left: r.right - height * 18 / 10, top: (r.top + r.bottom - height) / 2, right: r.right, bottom: (r.top + r.bottom + height) / 2 };
    let focus = item.itemState & ODS_FOCUS != 0;
    let outline = crate::platform::mix(state.background, state.text, 45);
    let (accent, on_accent) = state.pills[0];
    if let Some(canvas) = &state.canvas {
        let _ = canvas.paint(item.hDC, r, state.background, |canvas| {
            if state.numbers {
                canvas.pill(track, accent, focus.then_some(state.text));
                let knob = height * 7 / 10;
                let gap = (height - knob) / 2;
                canvas.pill(windows_sys::Win32::Foundation::RECT { left: track.right - gap - knob, top: track.top + gap, right: track.right - gap, bottom: track.top + gap + knob }, on_accent, None);
            } else {
                canvas.pill(track, state.field, Some(if focus { state.text } else { outline }));
                let knob = height / 2;
                let gap = (height - knob) / 2;
                canvas.pill(windows_sys::Win32::Foundation::RECT { left: track.left + gap, top: track.top + gap, right: track.left + gap + knob, bottom: track.top + gap + knob }, outline, None);
            }
        });
    }
    let old = SelectObject(item.hDC, SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HFONT);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    SetTextColor(item.hDC, state.text);
    let mut label = [0u16; 64];
    let count = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
    let mut rect = windows_sys::Win32::Foundation::RECT { right: track.left - 12 * dpi / 96, ..r };
    DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(item.hDC, old);
}
