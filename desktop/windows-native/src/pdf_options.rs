//! PDF options before export, as GTK's and Android's PDF sheet: paper,
//! margins, text size, line spacing and page numbers. Kept for next time.
use crate::picker;
use serde_json::{json, Value};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetCapture, GetFocus, ReleaseCapture, SetCapture, SetFocus},
        WindowsAndMessaging::*,
    },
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
    /// GTK's entry fill, for the value chips.
    field: u32,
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
        options,
        background,
        text,
        pills: [accent, (surface, text)],
        brush: CreateSolidBrush(background),
        canvas: crate::chrome::Canvas::new().ok(),
    };
    let result = picker::dialog(owner, crate::i18n::tr("PDF options"), (250, 196), 0, Some(proc_), (&mut state as *mut State) as isize);
    DeleteObject(state.brush);
    (result == IDOK as isize).then_some(state.options)
}

/// A slider's range in hundredths: lowest, highest, step (GTK's sheet).
fn range(id: i32) -> (i32, i32, i32) {
    match id {
        MARGIN => (400, 6000, 100),
        SIZE => (500, 2400, 50),
        _ => (90, 220, 5),
    }
}

/// A slider's value, as the options keep it.
unsafe fn value(dialog: HWND, id: i32) -> f64 {
    GetWindowLongPtrW(GetDlgItem(dialog, id), GWLP_USERDATA) as f64 / 100.0
}

/// The chip after a slider: its value and unit, as GTK's.
fn chip_text(id: i32, value: f64) -> String {
    match id {
        MARGIN => format!("{value:.0} mm"),
        SIZE => format!("{value} pt"),
        _ => format!("{value:.2}×"),
    }
}

/// Where a slider's value chip sits: just after the slider.
unsafe fn chip_rect(dialog: HWND, id: i32) -> windows_sys::Win32::Foundation::RECT {
    let mut rect = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
    GetWindowRect(GetDlgItem(dialog, id), &mut rect);
    MapWindowPoints(std::ptr::null_mut(), dialog, (&mut rect as *mut windows_sys::Win32::Foundation::RECT).cast(), 2);
    let dpi = GetDpiForWindow(dialog).max(96) as i32;
    let middle = (rect.top + rect.bottom) / 2;
    windows_sys::Win32::Foundation::RECT {
        left: rect.right + 8 * dpi / 96,
        top: middle - 15 * dpi / 96,
        right: rect.right + 84 * dpi / 96,
        bottom: middle + 15 * dpi / 96,
    }
}

unsafe fn slider_set(hwnd: HWND, value: i32) {
    let (low, high, step) = range(GetDlgCtrlID(hwnd));
    let value = (low + ((value - low) as f32 / step as f32).round() as i32 * step).clamp(low, high);
    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != value as isize {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, value as isize);
        InvalidateRect(hwnd, null(), 0);
        let dialog = GetParent(hwnd);
        let chip = chip_rect(dialog, GetDlgCtrlID(hwnd));
        InvalidateRect(dialog, &chip, 0);
    }
}

unsafe fn slider_at(hwnd: HWND, x: i32) -> i32 {
    let mut area = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
    GetClientRect(hwnd, &mut area);
    let pad = 6 * GetDpiForWindow(hwnd).max(96) as i32 / 96;
    let (low, high, _) = range(GetDlgCtrlID(hwnd));
    let fraction = (x - pad) as f32 / (area.right - 2 * pad).max(1) as f32;
    low + (fraction.clamp(0.0, 1.0) * (high - low) as f32).round() as i32
}

/// GTK's slider, as Settings › Reading's: a thick accent track, a bar
/// handle, arrows and Home/End.
unsafe extern "system" fn slider_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    let x = (l & 0xffff) as i16 as i32;
    match message {
        WM_GETDLGCODE => return DLGC_WANTARROWS as isize,
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            slider_set(hwnd, slider_at(hwnd, x));
            return 0;
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => {
            slider_set(hwnd, slider_at(hwnd, x));
            return 0;
        }
        WM_LBUTTONUP if GetCapture() == hwnd => {
            ReleaseCapture();
            return 0;
        }
        WM_KEYDOWN => {
            let (low, high, step) = range(GetDlgCtrlID(hwnd));
            let value = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as i32;
            let next = match w as u16 {
                0x25 | 0x28 => value - step,
                0x27 | 0x26 => value + step,
                0x24 => low,
                0x23 => high,
                _ => return DefWindowProcW(hwnd, message, w, l),
            };
            slider_set(hwnd, next);
            return 0;
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            InvalidateRect(hwnd, null(), 0);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            if let Some(state) = (GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *const State).as_ref() {
                let mut area = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
                GetClientRect(hwnd, &mut area);
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                let px = |value: i32| value * dpi / 96;
                let (low, high, _) = range(GetDlgCtrlID(hwnd));
                let value = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as i32;
                let pad = px(6);
                let span = (area.right - 2 * pad).max(1);
                let at = pad + span * (value - low) / (high - low).max(1);
                let middle = area.bottom / 2;
                let track = px(14) / 2;
                let gap = px(6);
                let accent = state.pills[0].0;
                let focus = GetFocus() == hwnd;
                if let Some(canvas) = &state.canvas {
                    let _ = canvas.paint(dc, area, state.background, |canvas| {
                        use windows_sys::Win32::Foundation::RECT;
                        if at - gap > pad {
                            canvas.pill(RECT { left: pad, top: middle - track, right: at - gap, bottom: middle + track }, accent, None);
                        }
                        if at + gap < area.right - pad {
                            canvas.pill(
                                RECT { left: at + gap, top: middle - track, right: area.right - pad, bottom: middle + track },
                                crate::platform::mix(state.background, state.text, 12),
                                None,
                            );
                        }
                        let half = px(2);
                        canvas.pill(
                            RECT { left: at - half, top: middle - px(15), right: at + half, bottom: middle + px(15) },
                            if focus { state.text } else { accent },
                            None,
                        );
                    });
                }
            }
            EndPaint(hwnd, &paint);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, w, l)
}

unsafe fn slider(dialog: HWND, id: i32, value: f64, x: i32, y: i32, w: i32, h: i32) -> HWND {
    static CLASS: std::sync::Once = std::sync::Once::new();
    let instance = GetModuleHandleW(null());
    CLASS.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(slider_proc),
            hInstance: instance,
            lpszClassName: windows_sys::w!("RezePdfSlider"),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_HAND),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    });
    let control = CreateWindowExW(
        0, windows_sys::w!("RezePdfSlider"), null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        x, y, w, h, dialog, id as isize as HMENU, instance, null(),
    );
    let (low, high, step) = range(id);
    let hundredths = (value * 100.0).round() as i32;
    let snapped = (low + ((hundredths - low) as f32 / step as f32).round() as i32 * step).clamp(low, high);
    SetWindowLongPtrW(control, GWLP_USERDATA, snapped as isize);
    control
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
            let rows: [(&str, i32); 4] = [("Paper", PAPER), ("Margins", MARGIN), ("Text size", SIZE), ("Line spacing", SPACING)];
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
                    // GTK's drawn slider; its value chip is painted after it.
                    slider(dialog, *id, value, scale(196), scale(y - 2), scale(106), scale(36));
                }
            }
            // GTK's switch row: the title, the switch at the row's end.
            add("BUTTON", "Page numbers", NUMBERS, BS_OWNERDRAW as u32 | WS_TABSTOP, 24, 256, 362, 34);
            // GTK's order: Cancel, then the accent default at the end.
            add("BUTTON", "Cancel", IDCANCEL, BS_OWNERDRAW as u32 | WS_TABSTOP, 136, 314, 100, 36);
            add("BUTTON", "Export PDF…", IDOK, BS_OWNERDRAW as u32 | WS_TABSTOP, 246, 314, 140, 36);
            1
        }
        // GTK's value chips: each slider's value in a rounded, filled well.
        WM_PAINT if !state.is_null() => {
            let state = &*state;
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(dialog, &mut paint);
            let mut client = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
            GetClientRect(dialog, &mut client);
            let wells: Vec<_> = [MARGIN, SIZE, SPACING].iter().map(|id| (*id, chip_rect(dialog, *id))).collect();
            if let Some(canvas) = &state.canvas {
                let radius = 12.0 * GetDpiForWindow(dialog).max(96) as f32 / 96.0;
                let edge = crate::platform::mix(state.background, state.text, 16);
                let sheet = picker::sheet_radius(dialog) as f32;
                let _ = canvas.paint(dc, client, state.background, |canvas| {
                    // The hairline the rounded window region would cut off.
                    canvas.rounded(windows_sys::Win32::Foundation::RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, sheet, state.background, Some(edge));
                    for (_, well) in &wells {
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
            SelectObject(dc, crate::platform::ui_font(dialog) as HGDIOBJ);
            for (id, mut well) in wells {
                let label = wide(&chip_text(id, value(dialog, id)));
                DrawTextW(dc, label.as_ptr(), label.len() as i32 - 1, &mut well, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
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
                let paper = state.paper.min(SIZES.len() - 1);
                state.options = json!({
                    "pageSize": SIZES[paper].0,
                    "margin": value(dialog, MARGIN),
                    "fontSize": value(dialog, SIZE),
                    "lineHeight": value(dialog, SPACING),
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
