//! "Export note", as GTK's export dialog: PDF, Portable, Markdown and ZIP
//! as a connected button group, and for PDF the Page, Text and Extras
//! cards (paper, margins, document font, text size, line and paragraph
//! spacing, page numbers, the light Material theme). Kept for next time.
use crate::picker;
use serde_json::{json, Value};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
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
const FONT: i32 = 1806;
const PARAGRAPH: i32 = 1807;
const THEMED: i32 = 1808;
const CLOSE: i32 = 1809;
const TAB: i32 = 1810;
const SIZES: [(&str, &str); 11] = [
    ("a4", "A4"), ("a3", "A3"), ("a5", "A5"), ("a6", "A6"), ("iso-b4", "B4 (ISO)"),
    ("iso-b5", "B5 (ISO)"), ("iso-b6", "B6 (ISO)"), ("letter", "Letter"), ("legal", "Legal"),
    ("tabloid", "Tabloid"), ("executive", "Executive"),
];
/// The formats, as GTK's button group: label and icon.
const TABS: [(&str, crate::icons::Icon); 4] = [
    ("PDF", crate::icons::Icon::OpenNote),
    ("Portable", crate::icons::Icon::Share),
    ("Markdown", crate::icons::Icon::OpenNote),
    ("ZIP", crate::icons::Icon::OpenFolder),
];
/// The PDF form's controls, shown only on the PDF tab.
const PDF_CONTROLS: [i32; 8] = [PAPER, MARGIN, FONT, SIZE, SPACING, PARAGRAPH, NUMBERS, THEMED];

// The dialog's layout, in DIPs (GTK's export dialog).
const WIDTH: i32 = 520;
const HEIGHT: i32 = 784;
const PAGE: (i32, i32) = (164, 150);
const TEXT: (i32, i32) = (326, 270);
const EXTRAS: (i32, i32) = (608, 100);

/// What to export.
pub enum Choice {
    Pdf { options: Value, themed: bool },
    Portable,
    Markdown,
    Zip,
}

pub struct Colors {
    pub background: u32,
    pub text: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub surface: u32,
}

struct State {
    options: Value,
    background: u32,
    text: u32,
    /// GTK's export cards: a step tonal from the sheet.
    card: u32,
    tab: usize,
    paper: usize,
    font: String,
    fonts: Vec<String>,
    numbers: bool,
    themed: bool,
    /// GTK's entry fill, for the value chips and dropdowns.
    field: u32,
    /// Export (accent) and Cancel (surface) pills, as Reze's prompts.
    pills: [(u32, u32); 2],
    brush: HBRUSH,
    card_brush: HBRUSH,
    canvas: Option<crate::chrome::Canvas>,
    icons: std::cell::RefCell<crate::icons::Icons>,
}

fn wide(text: &str) -> Vec<u16> {
    crate::i18n::tr(text).encode_utf16().chain([0]).collect()
}

/// The installed font families, Reze's Manrope first (GTK's font field).
unsafe fn font_families(dc: HDC) -> Vec<String> {
    unsafe extern "system" fn each(face: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, list: LPARAM) -> i32 {
        let list = &mut *(list as *mut Vec<String>);
        let name = &(*face).lfFaceName;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..end]);
        if !name.starts_with('@') && !name.is_empty() {
            list.push(name);
        }
        1
    }
    let mut list: Vec<String> = Vec::new();
    let mut query: LOGFONTW = std::mem::zeroed();
    query.lfCharSet = DEFAULT_CHARSET as u8;
    EnumFontFamiliesExW(dc, &query, Some(each), &mut list as *mut Vec<String> as LPARAM, 0);
    list.sort_by_key(|name| name.to_lowercase());
    list.dedup();
    list.retain(|name| name != "Manrope");
    list.insert(0, "Manrope".into());
    list
}

/// The format to export and, for PDF, its options; None when cancelled.
/// `start`: the tab shown first (0 PDF, 1 Portable, 2 Markdown, 3 ZIP).
pub unsafe fn ask(owner: HWND, saved: Option<&Value>, colors: Colors, start: usize) -> Option<Choice> {
    let options = saved.cloned().unwrap_or_else(|| json!({}));
    let current = options["pageSize"].as_str().unwrap_or("a4").to_owned();
    let card = crate::platform::mix(colors.background, colors.text, 5);
    let field = crate::platform::mix(card, colors.text, 8);
    let dc = GetDC(owner);
    let fonts = font_families(dc);
    ReleaseDC(owner, dc);
    let mut state = State {
        paper: SIZES.iter().position(|(code, _)| *code == current).unwrap_or(0),
        font: options["fontFamily"].as_str().unwrap_or("Manrope").to_owned(),
        fonts,
        numbers: options["pageNumbers"].as_bool().unwrap_or(true),
        themed: options["themed"].as_bool().unwrap_or(false),
        tab: start.min(TABS.len() - 1),
        field,
        card,
        options,
        background: colors.background,
        text: colors.text,
        pills: [(colors.accent, colors.on_accent), (colors.surface, colors.text)],
        brush: CreateSolidBrush(colors.background),
        card_brush: CreateSolidBrush(card),
        canvas: crate::chrome::Canvas::new().ok(),
        icons: std::cell::RefCell::new(crate::icons::Icons::default()),
    };
    let result = picker::sheet(owner, crate::i18n::tr("Export note"), (250, 196), 0, Some(proc_), (&mut state as *mut State) as isize);
    DeleteObject(state.brush);
    DeleteObject(state.card_brush);
    if result != IDOK as isize {
        return None;
    }
    Some(match state.tab {
        1 => Choice::Portable,
        2 => Choice::Markdown,
        3 => Choice::Zip,
        _ => Choice::Pdf { themed: state.themed, options: state.options },
    })
}

/// A slider's range in hundredths: lowest, highest, step (GTK's sheet).
fn range(id: i32) -> (i32, i32, i32) {
    match id {
        MARGIN => (400, 6000, 100),
        SIZE => (500, 2400, 50),
        PARAGRAPH => (0, 300, 10),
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
        PARAGRAPH => format!("{value:.2} em"),
        _ => format!("{value:.2}×"),
    }
}

/// Where a slider's value chip sits: at the end of its label row, above
/// the slider (GTK's export card).
unsafe fn chip_rect(dialog: HWND, id: i32) -> windows_sys::Win32::Foundation::RECT {
    let mut rect = std::mem::zeroed::<windows_sys::Win32::Foundation::RECT>();
    GetWindowRect(GetDlgItem(dialog, id), &mut rect);
    MapWindowPoints(std::ptr::null_mut(), dialog, (&mut rect as *mut windows_sys::Win32::Foundation::RECT).cast(), 2);
    let dpi = GetDpiForWindow(dialog).max(96) as i32;
    let px = |value: i32| value * dpi / 96;
    windows_sys::Win32::Foundation::RECT { left: rect.right - px(84), top: rect.top - px(30), right: rect.right, bottom: rect.top - px(4) }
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
                    let _ = canvas.paint(dc, area, state.card, |canvas| {
                        use windows_sys::Win32::Foundation::RECT;
                        if at - gap > pad {
                            canvas.pill(RECT { left: pad, top: middle - track, right: at - gap, bottom: middle + track }, accent, None);
                        }
                        if at + gap < area.right - pad {
                            canvas.pill(
                                RECT { left: at + gap, top: middle - track, right: area.right - pad, bottom: middle + track },
                                crate::platform::mix(state.card, state.pills[0].0, 22),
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

unsafe fn px(dialog: HWND, value: i32) -> i32 {
    value * GetDpiForWindow(dialog).max(96) as i32 / 96
}

/// The description and action for each tab (GTK's).
fn tab_text(tab: usize) -> (&'static str, &'static str) {
    match tab {
        1 => ("Editable Markdown and its images in one .reze file.", "Export Reze…"),
        2 => ("Editable Markdown with an accompanying assets folder.", "Export Markdown…"),
        3 => ("Markdown, images and SVG diagrams in one archive.", "Export ZIP…"),
        _ => ("A print-ready PDF with vector maths and diagrams.", "Export PDF…"),
    }
}

/// The sheet's height: the PDF form, or just the description (GTK's
/// dialog shrinks to its content).
fn height(tab: usize) -> i32 {
    if tab == 0 { HEIGHT } else { 236 }
}

unsafe fn show_tab(dialog: HWND, state: &State) {
    let tall = height(state.tab);
    let mut frame = std::mem::zeroed::<RECT>();
    GetClientRect(dialog, &mut frame);
    if frame.bottom != px(dialog, tall) {
        picker::sheet_frame(dialog, px(dialog, WIDTH), px(dialog, tall));
        for (id, left, width) in [(IDCANCEL, WIDTH - 24 - 150 - 8 - 100, 100), (IDOK, WIDTH - 24 - 150, 150)] {
            MoveWindow(GetDlgItem(dialog, id), px(dialog, left), px(dialog, tall - 64), px(dialog, width), px(dialog, 44), 1);
        }
    }
    for id in PDF_CONTROLS {
        ShowWindow(GetDlgItem(dialog, id), if state.tab == 0 { SW_SHOW } else { SW_HIDE });
    }
    for index in 0..TABS.len() {
        InvalidateRect(GetDlgItem(dialog, TAB + index as i32), null(), 0);
    }
    SetWindowTextW(GetDlgItem(dialog, IDOK), wide(tab_text(state.tab).1).as_ptr());
    InvalidateRect(dialog, null(), 1);
}

/// A semibold face `px` tall from the dialog's UI font.
unsafe fn face(dialog: HWND, size: i32, weight: i32) -> HFONT {
    let mut face = std::mem::zeroed::<LOGFONTW>();
    GetObjectW(crate::platform::ui_font(dialog) as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, (&mut face as *mut LOGFONTW).cast());
    face.lfHeight = -px(dialog, size);
    face.lfWeight = weight;
    CreateFontIndirectW(&face)
}

unsafe fn text_at(dc: HDC, text: &str, mut rect: RECT, format: u32) {
    let label = wide(text);
    DrawTextW(dc, label.as_ptr(), label.len() as i32 - 1, &mut rect, format | DT_NOPREFIX);
}

unsafe extern "system" fn proc_(dialog: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    let state = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut State;
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(dialog, GWLP_USERDATA, lparam);
            let state = &*(lparam as *const State);
            let scale = |value: i32| px(dialog, value);
            let font = crate::platform::ui_font(dialog);
            let instance = GetModuleHandleW(null());
            let add = |title: &str, id: i32, x: i32, y: i32, w: i32, h: i32| {
                let control = CreateWindowExW(
                    0, wide("BUTTON").as_ptr(), wide(title).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32, scale(x), scale(y), scale(w), scale(h),
                    dialog, id as isize as HMENU, instance, null(),
                );
                SendMessageW(control, WM_SETFONT, font as usize, 1);
                control
            };
            let o = &state.options;
            // GTK's sheet: no Win32 caption; the title is painted inside.
            picker::sheet_frame(dialog, scale(WIDTH), scale(height(state.tab)));
            add("Close", CLOSE, WIDTH - 60, 16, 36, 36);
            let tab_width = (WIDTH - 48 - 8) / TABS.len() as i32;
            for (index, (label, _)) in TABS.iter().enumerate() {
                add(label, TAB + index as i32, 28 + index as i32 * tab_width, 72, tab_width, 44);
            }
            // Page: the paper dropdown, then margins.
            add(SIZES[state.paper].1, PAPER, 220, PAGE.0 + 38, 260, 40);
            slider(dialog, MARGIN, o["margin"].as_f64().unwrap_or(14.0), scale(40), scale(PAGE.0 + 112), scale(440), scale(28));
            // Text: the document font, then three sliders.
            add(&state.font, FONT, 220, TEXT.0 + 38, 260, 40);
            for (row, (id, value)) in [
                (SIZE, o["fontSize"].as_f64().unwrap_or(10.5)),
                (SPACING, o["lineHeight"].as_f64().unwrap_or(1.5)),
                (PARAGRAPH, o["paragraphSpacing"].as_f64().unwrap_or(0.65)),
            ]
            .into_iter()
            .enumerate()
            {
                slider(dialog, id, value, scale(40), scale(TEXT.0 + 112 + row as i32 * 58), scale(440), scale(28));
            }
            // Extras: GTK's switch rows.
            add("Page numbers", NUMBERS, 40, EXTRAS.0 + 10, 440, 40);
            add("Light Material theme", THEMED, 40, EXTRAS.0 + 54, 440, 40);
            // GTK's order: Cancel, then the accent default at the end.
            add("Cancel", IDCANCEL, WIDTH - 24 - 150 - 8 - 100, height(state.tab) - 64, 100, 44);
            add(tab_text(state.tab).1, IDOK, WIDTH - 24 - 150, height(state.tab) - 64, 150, 44);
            show_tab(dialog, state);
            SetFocus(GetDlgItem(dialog, IDOK));
            0
        }
        WM_PAINT if !state.is_null() => {
            let state = &*state;
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(dialog, &mut paint);
            let mut client = std::mem::zeroed::<RECT>();
            GetClientRect(dialog, &mut client);
            let p = |value: i32| px(dialog, value);
            let card = |(top, height): (i32, i32)| RECT { left: p(24), top: p(top), right: p(WIDTH - 24), bottom: p(top + height) };
            let pdf = state.tab == 0;
            let wells: Vec<_> = if pdf { [MARGIN, SIZE, SPACING, PARAGRAPH].iter().map(|id| (*id, chip_rect(dialog, *id))).collect() } else { Vec::new() };
            if let Some(canvas) = &state.canvas {
                let edge = crate::platform::mix(state.background, state.text, 16);
                let sheet = picker::sheet_radius(dialog) as f32;
                let _ = canvas.paint(dc, client, state.background, |canvas| {
                    // The hairline the rounded window region would cut off.
                    canvas.rounded(RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, sheet, state.background, Some(edge));
                    // The button group's track.
                    canvas.pill(RECT { left: p(24), top: p(68), right: p(WIDTH - 24), bottom: p(120) }, state.card, None);
                    if pdf {
                        for area in [PAGE, TEXT, EXTRAS] {
                            canvas.rounded(card(area), p(24) as f32, state.card, None);
                        }
                        for (_, well) in &wells {
                            canvas.pill(*well, crate::platform::mix(state.card, state.pills[0].0, 16), None);
                        }
                    }
                });
            }
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, state.text);
            // The title, centred as GTK's (19 px, semibold).
            let heading = face(dialog, 19, 600);
            let old = SelectObject(dc, heading as HGDIOBJ);
            text_at(dc, "Export note", RECT { left: 0, top: p(16), right: client.right, bottom: p(52) }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(dc, crate::platform::ui_font(dialog) as HGDIOBJ);
            SetTextColor(dc, crate::platform::mix(state.text, state.background, 22));
            text_at(dc, tab_text(state.tab).0, RECT { left: p(28), top: p(126), right: p(WIDTH - 28), bottom: p(156) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            if pdf {
                // Card titles in the accent, as GTK's.
                let titles = face(dialog, 15, 700);
                SelectObject(dc, titles as HGDIOBJ);
                SetTextColor(dc, state.pills[0].0);
                for (title, (top, _)) in [("Page", PAGE), ("Text", TEXT)] {
                    text_at(dc, title, RECT { left: p(40), top: p(top + 10), right: p(WIDTH - 40), bottom: p(top + 34) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                }
                SelectObject(dc, crate::platform::ui_font(dialog) as HGDIOBJ);
                SetTextColor(dc, state.text);
                let labels = [
                    ("Page size", PAGE.0 + 38, 40),
                    ("Margins", PAGE.0 + 82, 26),
                    ("Document font", TEXT.0 + 38, 40),
                    ("Text size", TEXT.0 + 82, 26),
                    ("Line spacing", TEXT.0 + 140, 26),
                    ("Paragraph spacing", TEXT.0 + 198, 26),
                ];
                for (label, top, height) in labels {
                    text_at(dc, label, RECT { left: p(40), top: p(top), right: p(220), bottom: p(top + height) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                }
                let chips = face(dialog, 15, 600);
                SelectObject(dc, chips as HGDIOBJ);
                for (id, well) in wells {
                    text_at(dc, &chip_text(id, value(dialog, id)), well, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                SelectObject(dc, crate::platform::ui_font(dialog) as HGDIOBJ);
                DeleteObject(titles as HGDIOBJ);
                DeleteObject(chips as HGDIOBJ);
            }
            SelectObject(dc, old);
            DeleteObject(heading as HGDIOBJ);
            EndPaint(dialog, &paint);
            1
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN if !state.is_null() => {
            let state = &*state;
            SetBkColor(wparam as HDC, state.background);
            SetTextColor(wparam as HDC, state.text);
            state.brush as isize
        }
        WM_DRAWITEM if lparam != 0 && !state.is_null() => {
            let state = &*state;
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            let id = item.CtlID as i32;
            if id == NUMBERS || id == THEMED {
                draw_switch_row(state, item, if id == NUMBERS { state.numbers } else { state.themed });
                return 1;
            }
            let focus = item.itemState & ODS_FOCUS != 0;
            let r = item.rcItem;
            let dpi = GetDpiForWindow(dialog).max(96) as i32;
            let p = |value: i32| value * dpi / 96;
            let tab = (TAB..TAB + TABS.len() as i32).contains(&id).then(|| (id - TAB) as usize);
            let dropdown = id == PAPER || id == FONT;
            let behind = if dropdown || tab.is_some() { state.card } else { state.background };
            let (fill, ink) = match tab {
                Some(index) if index == state.tab => state.pills[0],
                Some(_) => (state.card, state.text),
                None if dropdown => (if id == FONT { crate::platform::mix(state.card, state.pills[0].0, 18) } else { state.field }, state.text),
                None if id == CLOSE => (crate::platform::mix(state.background, state.text, 8), state.text),
                None if id == IDCANCEL => (state.background, state.text),
                None => state.pills[usize::from(id != IDOK)],
            };
            if let Some(canvas) = &state.canvas {
                let _ = canvas.paint(item.hDC, r, behind, |canvas| {
                    canvas.pill(r, fill, focus.then_some(ink));
                    if dropdown {
                        let size = p(20);
                        canvas.chevron((r.right - p(22)) as f32, ((r.top + r.bottom) / 2) as f32, dpi as f32 / 96.0, false, ink);
                        let _ = size;
                    }
                });
            }
            let mut label = [0u16; 128];
            let count = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
            if id == CLOSE {
                let size = p(18);
                let _ = state.icons.borrow_mut().draw(crate::icons::Icon::Close, item.hDC, (r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2, size, ink, fill);
                return 1;
            }
            let old = SelectObject(item.hDC, SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HFONT);
            SetBkMode(item.hDC, TRANSPARENT as i32);
            SetTextColor(item.hDC, ink);
            let mut rect = r;
            if dropdown {
                rect.left += p(16);
                rect.right -= p(40);
                DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            } else if let Some(index) = tab {
                // The icon, then the label, centred together.
                let size = p(16);
                let mut measure = rect;
                DrawTextW(item.hDC, label.as_ptr(), count, &mut measure, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                let width = size + p(8) + (measure.right - measure.left);
                let left = (r.left + r.right - width) / 2;
                let _ = state.icons.borrow_mut().draw(TABS[index].1, item.hDC, left, (r.top + r.bottom - size) / 2, size, ink, fill);
                rect.left = left + size + p(8);
                DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            } else {
                DrawTextW(item.hDC, label.as_ptr(), count, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            SelectObject(item.hDC, old);
            1
        }
        WM_COMMAND => match (wparam & 0xffff) as i32 {
            id @ (PAPER | FONT) if !state.is_null() => {
                let state = &mut *state;
                let button = GetDlgItem(dialog, id);
                let mut anchor = std::mem::zeroed::<RECT>();
                GetWindowRect(button, &mut anchor);
                let names: Vec<String> = if id == PAPER {
                    SIZES.iter().map(|(_, name)| (*name).to_owned()).collect()
                } else {
                    state.fonts.clone()
                };
                let chosen_now = if id == PAPER { state.paper } else { names.iter().position(|name| *name == state.font).unwrap_or(0) };
                let items: Vec<crate::menu::Item> = names
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        let mut item = crate::menu::Item::new(index + 1, name.clone());
                        item.checked = index == chosen_now;
                        item.highlighted = index == chosen_now;
                        item
                    })
                    .collect();
                let style = crate::menu::Style {
                    background: state.background,
                    selected: crate::platform::mix(state.background, state.pills[0].0, 18),
                    ink: state.text,
                    font: SendMessageW(button, WM_GETFONT, 0, 0) as HFONT,
                };
                let chosen = crate::menu::show(dialog, anchor, &items, style);
                if chosen > 0 {
                    if id == PAPER {
                        state.paper = chosen - 1;
                    } else {
                        state.font = names[chosen - 1].clone();
                    }
                    SetWindowTextW(button, wide(&names[chosen - 1]).as_ptr());
                    InvalidateRect(button, null(), 0);
                }
                1
            }
            id if (TAB..TAB + TABS.len() as i32).contains(&id) && !state.is_null() => {
                let state = &mut *state;
                state.tab = (id - TAB) as usize;
                show_tab(dialog, state);
                1
            }
            id @ (NUMBERS | THEMED) if !state.is_null() => {
                let state = &mut *state;
                if id == NUMBERS {
                    state.numbers = !state.numbers;
                } else {
                    state.themed = !state.themed;
                }
                InvalidateRect(GetDlgItem(dialog, id), null(), 0);
                1
            }
            IDOK if !state.is_null() => {
                let state = &mut *state;
                let paper = state.paper.min(SIZES.len() - 1);
                state.options = json!({
                    "pageSize": SIZES[paper].0,
                    "fontFamily": state.font,
                    "margin": value(dialog, MARGIN),
                    "fontSize": value(dialog, SIZE),
                    "lineHeight": value(dialog, SPACING),
                    "paragraphSpacing": value(dialog, PARAGRAPH),
                    "pageNumbers": state.numbers,
                    "themed": state.themed,
                });
                EndDialog(dialog, IDOK as isize);
                1
            }
            IDCANCEL | CLOSE => {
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
unsafe fn draw_switch_row(state: &State, item: &DRAWITEMSTRUCT, on: bool) {
    let r = item.rcItem;
    let dpi = GetDpiForWindow(item.hwndItem).max(96) as i32;
    let height = 26 * dpi / 96;
    let track = windows_sys::Win32::Foundation::RECT { left: r.right - height * 18 / 10, top: (r.top + r.bottom - height) / 2, right: r.right, bottom: (r.top + r.bottom + height) / 2 };
    let focus = item.itemState & ODS_FOCUS != 0;
    let outline = crate::platform::mix(state.background, state.text, 45);
    let (accent, on_accent) = state.pills[0];
    if let Some(canvas) = &state.canvas {
        let _ = canvas.paint(item.hDC, r, state.card, |canvas| {
            if on {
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
