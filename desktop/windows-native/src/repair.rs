use crate::{chrome::Canvas, picker};
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// The repair sheet's colours (COLORREF) and font.
pub struct Style {
    pub background: u32,
    /// The agents guide's wells (the repair sheet tints its own).
    #[allow(dead_code)]
    pub surface: u32,
    pub text: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub font: HFONT,
}
use smd_document::repair::Repair;
use std::{
    cell::{Cell, RefCell},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const LIST: i32 = 2421;
const CLOSE: i32 = 2422;
const SELECT_ALL: i32 = 2423;
const SELECT_NONE: i32 = 2424;
const TOGGLE: usize = 2425;
/// A card's "Original source" link: shows what the repair replaces.
const ORIGINAL: usize = 2426;

// GTK's repair card, in DIPs: the checkbox and heading, the line, the code
// well, then the Original source link; cards stand 10 apart.
const CARD: i32 = 168;
const GAP: i32 = 10;

struct Review<'a> {
    repairs: &'a [Repair],
    lines: Vec<usize>,
    style: Style,
    background: HBRUSH,
    canvas: Option<Canvas>,
    checked: RefCell<Vec<bool>>,
    /// Cards showing their original source instead of the change.
    originals: RefCell<Vec<bool>>,
    mono: Cell<HFONT>,
    icons: RefCell<crate::icons::Icons>,
}

impl Drop for Review<'_> {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.background);
            if !self.mono.get().is_null() {
                DeleteObject(self.mono.get() as HGDIOBJ);
            }
        }
    }
}

pub unsafe fn choose(
    owner: HWND,
    source: &str,
    repairs: &[Repair],
    style: Style,
) -> Option<Vec<Repair>> {
    let line_ends: Vec<_> = source
        .match_indices('\n')
        .map(|(offset, _)| offset)
        .collect();
    let state = Review {
        repairs,
        lines: repairs
            .iter()
            .map(|repair| line_ends.partition_point(|&offset| offset < repair.from) + 1)
            .collect(),
        background: CreateSolidBrush(style.background),
        canvas: Canvas::new().ok(),
        style,
        checked: RefCell::new(vec![true; repairs.len()]),
        originals: RefCell::new(vec![false; repairs.len()]),
        mono: Cell::new(std::ptr::null_mut()),
        icons: RefCell::new(crate::icons::Icons::default()),
    };
    let result = picker::sheet(
        owner,
        "Review LaTeX repairs",
        (335, 250),
        0,
        Some(dialog_proc),
        (&state as *const Review<'_>) as isize,
    );
    (result == IDOK as isize).then(|| {
        repairs
            .iter()
            .zip(state.checked.borrow().iter())
            .filter_map(|(repair, &checked)| checked.then(|| repair.clone()))
            .collect()
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn selected(review: &Review<'_>) -> usize {
    review.checked.borrow().iter().filter(|&&checked| checked).count()
}

unsafe fn refresh(dialog: HWND, review: &Review<'_>) {
    let count = selected(review);
    let apply = GetDlgItem(dialog, IDOK);
    let label = if count == 1 {
        crate::i18n::tr("Apply 1 repair").to_owned()
    } else {
        crate::i18n::tr("Apply {count} repairs").replace("{count}", &count.to_string())
    };
    SetWindowTextW(apply, wide(&label).as_ptr());
    EnableWindow(apply, i32::from(count > 0));
    InvalidateRect(GetDlgItem(dialog, LIST), null(), 0);
    InvalidateRect(apply, null(), 0);
    // "N of N selected" is the sheet's own paint.
    InvalidateRect(dialog, null(), 0);
}

unsafe fn init(dialog: HWND, review: &Review<'_>) -> bool {
    let scale = |value| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
    // GTK's sheet: as tall as its cards, within reason.
    let cards = (review.repairs.len().clamp(1, 3) as i32) * CARD;
    picker::sheet_frame(dialog, scale(640), scale(190 + cards + 72));
    let mut rect = RECT::default();
    GetClientRect(dialog, &mut rect);
    let margin = scale(22);
    let width = rect.right - 2 * margin;
    let bottom = rect.bottom - scale(58);
    let instance = GetModuleHandleW(null());
    let mono = CreateFontW(-scale(16), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, windows_sys::w!("Cascadia Mono"));
    review.mono.set(mono);
    for (id, class, title, style, x, y, w, h) in [
        (CLOSE, "BUTTON", "Close", BS_OWNERDRAW as u32, rect.right - scale(56), scale(14), scale(36), scale(36)),
        (SELECT_ALL, "BUTTON", "Select all", BS_OWNERDRAW as u32, margin, scale(136), scale(100), scale(40)),
        (SELECT_NONE, "BUTTON", "Select none", BS_OWNERDRAW as u32, margin + scale(108), scale(136), scale(120), scale(40)),
        (
            LIST,
            "LISTBOX",
            "",
            (LBS_NOTIFY | LBS_HASSTRINGS | LBS_OWNERDRAWFIXED | LBS_NOINTEGRALHEIGHT) as u32,
            margin,
            scale(188),
            width,
            bottom - scale(188) - scale(10),
        ),
        (IDOK, "BUTTON", "Apply repairs", BS_OWNERDRAW as u32, rect.right - margin - scale(150), bottom, scale(150), scale(40)),
    ] {
        let control = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(crate::i18n::tr(title)).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            x,
            y,
            w,
            h,
            dialog,
            id as HMENU,
            instance,
            null(),
        );
        if control.is_null() {
            return false;
        }
        SendMessageW(control, WM_SETFONT, review.style.font as usize, 1);
    }
    let list = GetDlgItem(dialog, LIST);
    SendMessageW(list, LB_SETITEMHEIGHT, 0, scale(CARD) as isize);
    SetWindowSubclass(list, Some(picker::list_proc), 1, 0);
    SetWindowSubclass(list, Some(list_proc), 2, 0);
    for repair in review.repairs {
        if SendMessageW(list, LB_ADDSTRING, 0, wide(repair.reason).as_ptr() as isize) < 0 {
            return false;
        }
    }
    SendMessageW(list, LB_SETCURSEL, 0, 0);
    refresh(dialog, review);
    SendMessageW(dialog, DM_SETDEFID, IDOK as usize, 0);
    SetFocus(list);
    true
}

/// A card's checkbox and Original source link, in the card's own pixels.
fn card_parts(scale: impl Fn(i32) -> i32) -> (RECT, RECT) {
    let check = RECT { left: scale(16), top: scale(20), right: scale(16 + 28), bottom: scale(20 + 28) };
    let link = RECT { left: scale(16), top: scale(CARD - GAP - 44), right: scale(220), bottom: scale(CARD - GAP - 14) };
    (check, link)
}

unsafe extern "system" fn list_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(list_proc), id);
    }
    // One card a notch: GTK scrolls the cards smoothly; whole cards here.
    if msg == WM_MOUSEWHEEL {
        let top = SendMessageW(hwnd, LB_GETTOPINDEX, 0, 0);
        let count = SendMessageW(hwnd, LB_GETCOUNT, 0, 0);
        let notches = -((w >> 16) as i16 as isize) / 120;
        if count > 0 {
            SendMessageW(hwnd, LB_SETTOPINDEX, (top + notches.signum()).clamp(0, count - 1) as usize, 0);
        }
        return 0;
    }
    let scale = |value: i32| value * GetDpiForWindow(hwnd).max(96) as i32 / 96;
    let (command, index) = if msg == WM_KEYDOWN && crate::platform::modifiers() == crate::editor::Modifiers::Plain && w == 32 {
        (TOGGLE, SendMessageW(hwnd, LB_GETCURSEL, 0, 0))
    } else if msg == WM_LBUTTONUP {
        let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, l);
        let index = if hit >> 16 == 0 { hit & 0xffff } else { -1 };
        let mut row = RECT::default();
        SendMessageW(hwnd, LB_GETITEMRECT, index.max(0) as usize, &mut row as *mut RECT as isize);
        let point = windows_sys::Win32::Foundation::POINT { x: (l as i16) as i32 - row.left, y: ((l >> 16) as i16) as i32 - row.top };
        let (check, link) = card_parts(scale);
        // The checkbox, or the heading beside it, toggles; the link swaps.
        let heading = RECT { right: scale(560), ..check };
        if index >= 0 && PtInRect(&link, point) != 0 {
            (ORIGINAL, index)
        } else if index >= 0 && PtInRect(&heading, point) != 0 {
            (TOGGLE, index)
        } else {
            (0, -1)
        }
    } else {
        (0, -1)
    };
    if index >= 0 && command != 0 {
        PostMessageW(GetParent(hwnd), WM_COMMAND, command, index);
    }
    DefSubclassProc(hwnd, msg, w, l)
}

unsafe fn text(dc: HDC, font: HFONT, ink: u32, label: &str, mut rect: RECT, format: u32) {
    let old = SelectObject(dc, font as HGDIOBJ);
    SetTextColor(dc, ink);
    let label = wide(label);
    DrawTextW(dc, label.as_ptr(), label.len() as i32 - 1, &mut rect, format | DT_NOPREFIX);
    SelectObject(dc, old);
}

unsafe fn bold(font: HFONT, scale: impl Fn(i32) -> i32, size: i32) -> HFONT {
    let mut face = std::mem::zeroed::<LOGFONTW>();
    GetObjectW(font as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, (&mut face as *mut LOGFONTW).cast());
    face.lfHeight = -scale(size);
    face.lfWeight = 600;
    CreateFontIndirectW(&face)
}

unsafe fn draw(review: &Review<'_>, item: &DRAWITEMSTRUCT) {
    let style = &review.style;
    let scale = |value| value * GetDpiForWindow(item.hwndItem).max(96) as i32 / 96;
    let area = item.rcItem;
    let focused = item.itemState & ODS_FOCUS != 0;
    SetBkMode(item.hDC, TRANSPARENT as i32);
    if item.CtlID as i32 == CLOSE {
        let fill = crate::platform::mix(style.background, style.text, 8);
        if let Some(canvas) = &review.canvas {
            let _ = canvas.paint(item.hDC, area, style.background, |canvas| {
                canvas.pill(RECT { left: 0, top: 0, right: area.right - area.left, bottom: area.bottom - area.top }, fill, focused.then_some(style.accent));
            });
        }
        let size = scale(18);
        let _ = review.icons.borrow_mut().draw(crate::icons::Icon::Close, item.hDC, (area.left + area.right - size) / 2, (area.top + area.bottom - size) / 2, size, style.text, fill);
        return;
    }
    if item.CtlID as i32 != LIST {
        let active = item.itemState & ODS_DISABLED == 0;
        let primary = item.CtlID as i32 == IDOK;
        // GTK: the accent Apply, tonal Select all and Select none.
        let tonal = crate::platform::mix(style.background, style.accent, 18);
        let (fill, ink) = match (primary, active) {
            (true, true) => (style.accent, style.on_accent),
            (true, false) => (crate::platform::mix(style.background, style.text, 10), crate::platform::mix(style.text, style.background, 45)),
            _ => (tonal, style.text),
        };
        if let Some(canvas) = &review.canvas {
            let _ = canvas.paint(item.hDC, area, style.background, |canvas| {
                canvas.pill(RECT { left: 0, top: 0, right: area.right - area.left, bottom: area.bottom - area.top }, fill, focused.then_some(style.text));
            });
        }
        let mut label = [0u16; 60];
        let count = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32).max(0) as usize;
        let label = String::from_utf16_lossy(&label[..count]);
        text(item.hDC, style.font, ink, &label, area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        return;
    }
    if item.itemID == u32::MAX {
        return;
    }
    let index = item.itemID as usize;
    let Some(repair) = review.repairs.get(index) else { return };
    let checked = review.checked.borrow().get(index).copied().unwrap_or(false);
    let original = review.originals.borrow().get(index).copied().unwrap_or(false);
    // GTK's card: an accent-tinted surface, the code in a lighter well.
    let card = crate::platform::mix(style.background, style.accent, 11);
    let width = area.right - area.left;
    let (check, link) = card_parts(scale);
    let well = RECT { left: scale(16), top: scale(76), right: width - scale(16), bottom: scale(76 + 40) };
    // The canvas takes the list's own coordinates.
    let shift = |rect: RECT| RECT { left: rect.left + area.left, top: rect.top + area.top, right: rect.right + area.left, bottom: rect.bottom + area.top };
    if let Some(canvas) = &review.canvas {
        let _ = canvas.paint(item.hDC, area, style.background, |canvas| {
            let body = RECT { left: 0, top: 0, right: width, bottom: area.bottom - area.top - scale(GAP) };
            canvas.rounded(shift(body), scale(20) as f32, card, (focused && item.itemState & ODS_SELECTED != 0).then_some(style.accent));
            canvas.rounded(shift(check), scale(6) as f32, if checked { style.accent } else { card }, Some(style.accent));
            canvas.rounded(shift(well), scale(12) as f32, style.background, None);
        });
    }
    if checked {
        let size = scale(18);
        let box_ = shift(check);
        let _ = review.icons.borrow_mut().draw(crate::icons::Icon::SelectAll, item.hDC, (box_.left + box_.right - size) / 2, (box_.top + box_.bottom - size) / 2, size, style.on_accent, style.accent);
    }
    let heading = bold(style.font, scale, 16);
    let left = area.left + scale(16 + 28 + 16);
    text(item.hDC, heading, style.text, crate::i18n::tr(repair.reason), RECT { left, top: area.top + scale(14), right: area.right - scale(16), bottom: area.top + scale(38) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    DeleteObject(heading as HGDIOBJ);
    let line = crate::i18n::tr("Line {line}").replace("{line}", &review.lines[index].to_string());
    text(item.hDC, style.font, crate::platform::mix(style.text, card, 30), &line, RECT { left, top: area.top + scale(38), right: area.right - scale(16), bottom: area.top + scale(60) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    let code = if original { &repair.before } else { &repair.after };
    let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut inside = shift(well);
    inside.left += scale(12);
    inside.right -= scale(12);
    let mono = if review.mono.get().is_null() { style.font } else { review.mono.get() };
    text(item.hDC, mono, style.text, &code, inside, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    let link_font = bold(style.font, scale, 15);
    let label = crate::i18n::tr(if original { "Proposed change" } else { "Original source" });
    text(item.hDC, link_font, style.accent, label, shift(link), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    DeleteObject(link_font as HGDIOBJ);
}

unsafe extern "system" fn dialog_proc(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        let review = &*(l as *const Review<'_>);
        SetWindowLongPtrW(dialog, GWLP_USERDATA, l);
        if !init(dialog, review) {
            EndDialog(dialog, 0);
        }
        return 0;
    }
    let Some(review) = (GetWindowLongPtrW(dialog, GWLP_USERDATA) as *const Review<'_>).as_ref()
    else {
        return 0;
    };
    match (msg, (w & 0xffff) as i32) {
        (WM_ERASEBKGND, _) => return 1,
        (WM_PAINT, _) => {
            let mut paint = std::mem::zeroed::<PAINTSTRUCT>();
            let dc = BeginPaint(dialog, &mut paint);
            let mut client = RECT::default();
            GetClientRect(dialog, &mut client);
            let dpi = GetDpiForWindow(dialog).max(96) as i32;
            let scale = |value: i32| value * dpi / 96;
            let style = &review.style;
            if let Some(canvas) = &review.canvas {
                let edge = crate::platform::mix(style.background, style.text, 16);
                let sheet = picker::sheet_radius(dialog) as f32;
                let _ = canvas.paint(dc, client, style.background, |canvas| {
                    // The hairline the rounded window region would cut off.
                    canvas.rounded(RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, sheet, style.background, Some(edge));
                });
            }
            SetBkMode(dc, TRANSPARENT as i32);
            // The title, centred as GTK's sheet heading (19 px, semibold).
            let heading = bold(style.font, scale, 19);
            text(dc, heading, style.text, crate::i18n::tr("Review LaTeX repairs"), RECT { left: scale(64), top: scale(14), right: client.right - scale(64), bottom: scale(50) }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            DeleteObject(heading as HGDIOBJ);
            let muted = crate::platform::mix(style.text, style.background, 30);
            let count = crate::i18n::tr("{selected} of {total} selected")
                .replace("{selected}", &selected(review).to_string())
                .replace("{total}", &review.repairs.len().to_string());
            text(dc, style.font, muted, &count, RECT { left: scale(22), top: scale(58), right: client.right - scale(22), bottom: scale(80) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            text(
                dc,
                style.font,
                style.text,
                crate::i18n::tr("Review validated formula, delimiter and Markdown changes before applying. Code, links and currency are protected."),
                RECT { left: scale(22), top: scale(84), right: client.right - scale(22), bottom: scale(130) },
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            );
            text(dc, style.font, muted, crate::i18n::tr("No changes until you apply"), RECT { left: scale(22), top: client.bottom - scale(58), right: client.right - scale(200), bottom: client.bottom - scale(18) }, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            EndPaint(dialog, &paint);
        }
        (WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX, _) => {
            SetBkColor(w as HDC, review.style.background);
            SetTextColor(w as HDC, review.style.text);
            return review.background as isize;
        }
        (WM_DRAWITEM, _) if l != 0 => draw(review, &*(l as *const DRAWITEMSTRUCT)),
        (WM_COMMAND, LIST) => {
            InvalidateRect(GetDlgItem(dialog, LIST), null(), 0);
        }
        (WM_COMMAND, id @ (SELECT_ALL | SELECT_NONE)) => {
            review.checked.borrow_mut().fill(id == SELECT_ALL);
            refresh(dialog, review);
        }
        (WM_COMMAND, id) if id as usize == TOGGLE => {
            if let Some(checked) = review.checked.borrow_mut().get_mut(l as usize) {
                *checked = !*checked;
            }
            refresh(dialog, review);
        }
        (WM_COMMAND, id) if id as usize == ORIGINAL => {
            if let Some(original) = review.originals.borrow_mut().get_mut(l as usize) {
                *original = !*original;
            }
            InvalidateRect(GetDlgItem(dialog, LIST), null(), 0);
        }
        (WM_COMMAND, IDOK) if review.checked.borrow().iter().any(|checked| *checked) => {
            EndDialog(dialog, IDOK as isize);
        }
        (WM_COMMAND, IDCANCEL | CLOSE) | (WM_CLOSE, _) => {
            EndDialog(dialog, 0);
        }
        _ => return 0,
    }
    1
}
