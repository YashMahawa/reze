use crate::chrome::Canvas;
use smd_document::editing::fuzzy_score;
use std::cell::RefCell;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const QUERY: i32 = 1001;
const RESULTS: i32 = 1002;

struct Model<'a> {
    /// Drawn as the sheet's heading (there is no Win32 caption).
    title: &'a str,
    choices: &'a [&'a str],
    initial: &'a str,
    command_start: Option<usize>,
    theme: Theme,
    chrome: Option<Canvas>,
    visible: RefCell<Vec<usize>>,
    workspace: Option<&'a Workspace<'a>>,
    /// The quick switcher's open note (GTK's "Current" badge).
    current: Option<usize>,
    /// The quick switcher's command icons, from `command_start` on.
    command_icons: &'a [crate::icons::Icon],
    icons: RefCell<crate::icons::Icons>,
    /// What the query last asked for: commands (`>`), and whether it is empty.
    commands: std::cell::Cell<bool>,
    empty_query: std::cell::Cell<bool>,
}

impl Model<'_> {
    /// The quick switcher (notes and commands), GTK's richer sheet.
    fn switcher(&self) -> bool {
        self.command_start.is_some()
    }
}

/// Where the sheet's parts sit, in client pixels.
struct Layout {
    close: RECT,
    well: RECT,
    count: RECT,
    list: RECT,
    footer: RECT,
}

unsafe fn layout(dialog: HWND, model: &Model<'_>) -> Layout {
    let scale = |value: i32| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
    let mut client = RECT::default();
    GetClientRect(dialog, &mut client);
    let pad = scale(20);
    let top = scale(TITLE_BAND);
    let close = RECT { left: client.right - pad - scale(36), top: scale(14), right: client.right - pad, bottom: scale(50) };
    let well = RECT { left: pad, top, right: client.right - pad, bottom: top + scale(38) };
    let switcher = model.switcher();
    let count = RECT { left: pad + scale(4), top: well.bottom + scale(8), right: client.right - pad, bottom: well.bottom + scale(34) };
    let footer = RECT { left: pad + scale(4), top: client.bottom - scale(44), right: client.right - pad, bottom: client.bottom - scale(14) };
    let list = RECT {
        left: pad,
        top: if switcher { count.bottom + scale(4) } else { well.bottom + scale(10) },
        right: client.right - pad,
        bottom: if switcher { footer.top - scale(6) } else { client.bottom - pad },
    };
    Layout { close, well, count, list, footer }
}

/// The interface face at `px` logical pixels and `weight`.
unsafe fn face(dialog: HWND, px: i32, weight: i32) -> HFONT {
    let mut face = std::mem::zeroed::<LOGFONTW>();
    GetObjectW(crate::platform::ui_font(dialog) as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, (&mut face as *mut LOGFONTW).cast());
    face.lfHeight = -(px * GetDpiForWindow(dialog).max(96) as i32 / 96);
    face.lfWeight = weight;
    CreateFontIndirectW(&face)
}

/// Draws `text` in `rect` with a fresh face; returns nothing.
unsafe fn text_in(dc: HDC, dialog: HWND, text: &str, rect: RECT, px: i32, weight: i32, color: u32, format: u32) {
    let font = face(dialog, px, weight);
    let old = SelectObject(dc, font as HGDIOBJ);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let wide = wide(text);
    let mut at = rect;
    DrawTextW(dc, wide.as_ptr(), wide.len() as i32 - 1, &mut at, format | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(font as HGDIOBJ);
}

/// A note row's label is `name\tfolder` (the quick switcher's two lines).
pub const ROW_SEPARATOR: char = '\t';

/// Whether sheets fade in (Expressive motion on, Reduce motion off); the
/// main window keeps it current.
pub static FADE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The fade's frame timer, and when the fade started.
const FADE_TIMER: usize = 0x7A01;
thread_local! {
    static FADE_START: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// The band above the query that holds the sheet's title.
const TITLE_BAND: i32 = 62;

struct Workspace<'a> {
    notes: &'a [(String, String)],
    hits: RefCell<Vec<crate::find::WorkspaceHit>>,
}

struct Theme {
    background: u32,
    text: u32,
    brush: HBRUSH,
    control: u32,
    control_brush: HBRUSH,
}

impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.brush);
            DeleteObject(self.control_brush);
        }
    }
}

impl Theme {
    unsafe fn new(background: u32, text: u32) -> Self {
        let tone = |shift: usize| {
            let base = (background >> shift) & 255;
            let ink = (text >> shift) & 255;
            ((base * 91 + ink * 9) / 100) << shift
        };
        let control = tone(0) | tone(8) | tone(16);
        Self {
            background,
            text,
            control,
            brush: CreateSolidBrush(background),
            control_brush: CreateSolidBrush(control),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub unsafe fn choose(owner: HWND, title: &str, initial: &str, choices: &[&str]) -> Option<usize> {
    let choices: Vec<&str> = choices.iter().map(|choice| crate::i18n::tr(choice)).collect();
    choose_model(owner, crate::i18n::tr(title), initial, &choices, None, None, None, None, &[])
}

pub unsafe fn search(
    owner: HWND,
    notes: &[(String, String)],
    background: u32,
    text: u32,
) -> Option<crate::find::WorkspaceHit> {
    let workspace = Workspace { notes, hits: RefCell::default() };
    let index = choose_model(
        owner, crate::i18n::tr("Search across notes"), "", &[], None,
        Some(Theme::new(background, text)), Some(&workspace), None, &[],
    )?;
    workspace.hits.into_inner().into_iter().nth(index)
}

pub unsafe fn quick_switcher(
    owner: HWND,
    choices: &[&str],
    command_start: usize,
    current: Option<usize>,
    command_icons: &[crate::icons::Icon],
    background: u32,
    text: u32,
) -> Option<usize> {
    let theme = Theme::new(background, text);
    choose_model(
        owner,
        "Quick switcher",
        "",
        choices,
        Some(command_start),
        Some(theme),
        None,
        current,
        command_icons,
    )
}

unsafe fn choose_model(
    owner: HWND,
    title: &str,
    initial: &str,
    choices: &[&str],
    command_start: Option<usize>,
    theme: Option<Theme>,
    workspace: Option<&Workspace<'_>>,
    current: Option<usize>,
    command_icons: &[crate::icons::Icon],
) -> Option<usize> {
    let model = Model {
        current,
        command_icons,
        icons: RefCell::new(crate::icons::Icons::default()),
        commands: std::cell::Cell::new(false),
        empty_query: std::cell::Cell::new(true),
        title,
        choices,
        initial,
        command_start,
        theme: theme.unwrap_or_else(|| Theme::new(0x00f5eef7, 0x00322834)),
        chrome: Canvas::new().ok(),
        visible: RefCell::new(Vec::new()),
        workspace,
    };
    let result = sheet(
        owner,
        title,
        (264, 192),
        0,
        Some(dialog_proc),
        (&model as *const Model<'_>) as isize,
    );
    (result > 0).then(|| result as usize - 1)
}

/// GTK's scrim behind a sheet: the window under it blurred and dimmed,
/// for as long as the sheet is open.
/// The canvas lives as long as the window that paints it.
pub struct Scrim(HWND, #[allow(dead_code)] Box<Canvas>);

impl Drop for Scrim {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn scrim_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => return HTTRANSPARENT as LRESULT,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            if let Some(canvas) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Canvas).as_ref() {
                let _ = canvas.paint(dc, area, 0x000000, |_| {});
            }
            EndPaint(hwnd, &paint);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, w, l)
}

/// Cover `owner` with the scrim until the returned guard drops.
pub unsafe fn scrim(owner: HWND) -> Option<Scrim> {
    if owner.is_null() || IsIconic(owner) != 0 {
        return None;
    }
    let mut frame = RECT::default();
    GetWindowRect(owner, &mut frame);
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let canvas = Box::new(Canvas::new().ok()?);
    // The page blurred, then about a third of the way to black, as GTK's.
    canvas.set_backdrop(crate::chrome::frosted(frame.left, frame.top, width, height), 92);
    static CLASS: std::sync::Once = std::sync::Once::new();
    let instance = GetModuleHandleW(null());
    CLASS.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(scrim_proc),
            hInstance: instance,
            lpszClassName: windows_sys::w!("RezeScrim"),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        windows_sys::w!("RezeScrim"),
        null(),
        WS_POPUP,
        frame.left,
        frame.top,
        width,
        height,
        owner,
        std::ptr::null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return None;
    }
    // Clipped to the window's own rounded corners on Windows 11.
    let corners = windows_sys::Win32::Graphics::Dwm::DWMWCP_ROUND;
    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
        hwnd,
        windows_sys::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&corners as *const i32).cast(),
        4,
    );
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*canvas as *const Canvas as isize);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    UpdateWindow(hwnd);
    Some(Scrim(hwnd, canvas))
}

/// `dialog` over GTK's scrim.
pub unsafe fn sheet(
    owner: HWND,
    title: &str,
    size: (u16, u16),
    extra_style: u32,
    procedure: DLGPROC,
    state: LPARAM,
) -> isize {
    let _scrim = scrim(owner);
    dialog(owner, title, size, extra_style, procedure, state)
}

pub unsafe fn dialog(
    owner: HWND,
    title: &str,
    size: (u16, u16),
    extra_style: u32,
    procedure: DLGPROC,
    state: LPARAM,
) -> isize {
    // The template is a standard Win32 dialog with no resource-defined controls.
    // DWORD-aligned storage keeps the variable UTF-16 title correctly aligned.
    let caption = wide(title);
    let mut storage = vec![0u32; (11 + caption.len()).div_ceil(2)];
    let words =
        std::slice::from_raw_parts_mut(storage.as_mut_ptr().cast::<u16>(), storage.len() * 2);
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32 | extra_style;
    words[0] = style as u16;
    words[1] = (style >> 16) as u16;
    words[7] = size.0; // Width and height are in dialog units.
    words[8] = size.1;
    words[11..11 + caption.len()].copy_from_slice(&caption);
    DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        storage.as_ptr().cast::<DLGTEMPLATE>(),
        owner,
        procedure,
        state,
    )
}

/// GTK's sheet on a `dialog` window: no Win32 caption or frame, `width`
/// by `height` physical pixels over its owner's middle, clipped to 28 px
/// corners (the window paints its own hairline edge and title).
pub unsafe fn sheet_frame(dialog: HWND, width: i32, height: i32) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let style = GetWindowLongW(dialog, GWL_STYLE) as u32;
    SetWindowLongW(dialog, GWL_STYLE, (style & !(WS_CAPTION | WS_SYSMENU | WS_BORDER | WS_DLGFRAME | WS_THICKFRAME | DS_MODALFRAME as u32)) as i32);
    let ex = GetWindowLongW(dialog, GWL_EXSTYLE) as u32;
    SetWindowLongW(dialog, GWL_EXSTYLE, (ex & !(WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE)) as i32);
    let owner = GetWindow(dialog, GW_OWNER);
    let mut frame = RECT::default();
    if owner.is_null() || GetWindowRect(owner, &mut frame) == 0 {
        frame = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
    }
    SetWindowPos(
        dialog,
        std::ptr::null_mut(),
        (frame.left + frame.right - width) / 2,
        (frame.top + frame.bottom - height) / 2,
        width,
        height,
        SWP_NOZORDER | SWP_FRAMECHANGED,
    );
    let corners = DWMWCP_DONOTROUND;
    DwmSetWindowAttribute(dialog, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&corners as *const i32).cast(), 4);
    let radius = sheet_radius(dialog) * 2;
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
    if !region.is_null() {
        SetWindowRgn(dialog, region, 1);
    }
}

/// The sheet's corner radius in physical pixels.
pub unsafe fn sheet_radius(dialog: HWND) -> i32 {
    28 * GetDpiForWindow(dialog).max(96) as i32 / 96
}

unsafe fn update(dialog: HWND, model: &Model<'_>) {
    let query = GetDlgItem(dialog, QUERY);
    let count = GetWindowTextLengthW(query).clamp(0, 200);
    let mut buffer = vec![0u16; count as usize + 1];
    let used = GetWindowTextW(query, buffer.as_mut_ptr(), buffer.len() as i32);
    let query = String::from_utf16_lossy(&buffer[..used.max(0) as usize]);
    let command = model
        .command_start
        .and_then(|_| query.trim_start().strip_prefix('>'));
    let query = command.unwrap_or(&query).trim();
    model.commands.set(command.is_some());
    model.empty_query.set(query.is_empty());
    let rows: Vec<_> = if let Some(workspace) = model.workspace {
        let hits = crate::find::workspace_hits(workspace.notes, query);
        let rows = hits.iter().enumerate().map(|(i, hit)| (i, wide(&hit.label))).collect();
        workspace.hits.replace(hits);
        rows
    } else {
        let choices = model.command_start.map_or(0..model.choices.len(), |start| {
            if command.is_some() { start..model.choices.len() } else { 0..start }
        });
        // A note at the workspace's root matches on its name, not on the
        // "Workspace folder" its second line reads.
        let root = format!("{ROW_SEPARATOR}{}", crate::i18n::tr("Workspace folder"));
        let mut ranked: Vec<_> = choices.filter_map(|index| {
            let choice = model.choices[index];
            let target = if command.is_some() {
                // A command matches on its name, not the shortcut under it.
                choice.split(ROW_SEPARATOR).next().unwrap_or(choice)
            } else {
                choice.strip_suffix(root.as_str()).unwrap_or(choice)
            };
            fuzzy_score(query, target).map(|score| (std::cmp::Reverse(score), index))
        }).collect();
        ranked.sort_unstable();
        ranked.into_iter().take(100).map(|(_, index)| (index, wide(model.choices[index]))).collect()
    };
    let list = GetDlgItem(dialog, RESULTS);
    SendMessageW(list, WM_SETREDRAW, 0, 0);
    SendMessageW(list, LB_RESETCONTENT, 0, 0);
    let mut visible = model.visible.borrow_mut();
    visible.clear();
    for (index, name) in rows {
        if SendMessageW(list, LB_ADDSTRING, 0, name.as_ptr() as isize) >= 0 {
            visible.push(index);
        }
    }
    if !visible.is_empty() {
        SendMessageW(list, LB_SETCURSEL, 0, 0);
    }
    SendMessageW(list, WM_SETREDRAW, 1, 0);
    InvalidateRect(list, null(), 1);
    // With nothing to show the sheet draws its own empty state there.
    ShowWindow(list, if visible.is_empty() { SW_HIDE } else { SW_SHOW });
    InvalidateRect(dialog, null(), 0);
}

unsafe extern "system" fn query_proc(
    query: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    list: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(query, Some(query_proc), id);
    }
    if matches!(wparam, 38 | 40) {
        if msg == WM_GETDLGCODE {
            return DLGC_WANTARROWS as isize;
        }
        if msg == WM_KEYDOWN && crate::platform::modifiers() == crate::editor::Modifiers::Plain {
            let list = list as HWND;
            let current = SendMessageW(list, LB_GETCURSEL, 0, 0);
            let count = SendMessageW(list, LB_GETCOUNT, 0, 0);
            if count > 0 {
                let next = if wparam == 38 {
                    current - 1
                } else {
                    current + 1
                };
                SendMessageW(list, LB_SETCURSEL, next.clamp(0, count - 1) as usize, 0);
            }
            return 0;
        }
    }
    DefSubclassProc(query, msg, wparam, lparam)
}

pub(crate) unsafe extern "system" fn list_proc(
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
    if msg == WM_MOUSEWHEEL {
        let top = SendMessageW(hwnd, LB_GETTOPINDEX, 0, 0);
        let count = SendMessageW(hwnd, LB_GETCOUNT, 0, 0);
        let delta = -((w >> 16) as i16 as isize) / 40;
        if count > 0 {
            SendMessageW(
                hwnd,
                LB_SETTOPINDEX,
                (top + delta).clamp(0, count - 1) as usize,
                0,
            );
        }
        return 0;
    }
    DefSubclassProc(hwnd, msg, w, l)
}

/// A row's height in logical pixels: the switcher's two-line note rows.
fn row_height(model: &Model<'_>) -> i32 {
    if model.switcher() { 54 } else { 38 }
}

unsafe fn draw(model: &Model<'_>, item: &DRAWITEMSTRUCT) {
    let rect = item.rcItem;
    let list = item.CtlID as i32 == RESULTS;
    let selected = item.itemState & ODS_SELECTED != 0;
    let theme = &model.theme;
    let dialog = GetParent(item.hwndItem);
    let scale = |value: i32| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
    let muted = crate::platform::mix(theme.background, theme.text, 62);
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if !list {
        // The round close button: a tinted disc on hover-free sheets, with X.
        let fill = crate::platform::mix(theme.background, theme.text, 8);
        let painted = model.chrome.as_ref().is_some_and(|canvas| {
            canvas.paint(item.hDC, rect, theme.background, |canvas| {
                canvas.pill(RECT { left: 0, top: 0, right: width, bottom: height }, fill, (item.itemState & ODS_FOCUS != 0).then_some(theme.text));
            }).is_ok()
        });
        if !painted {
            FillRect(item.hDC, &rect, theme.brush);
        }
        let size = scale(18);
        let _ = model.icons.borrow_mut().draw(
            crate::icons::Icon::Close, item.hDC, rect.left + (width - size) / 2, rect.top + (height - size) / 2, size, theme.text, fill,
        );
        return;
    }
    // GTK's chosen row: a soft accent wash with rounded ends, no outline.
    let accent = crate::text_field::accent_for(dialog).unwrap_or(theme.text);
    let wash = crate::platform::mix(theme.background, accent, 14);
    let ground = if selected { wash } else { theme.background };
    let painted = model.chrome.as_ref().is_some_and(|canvas| {
        canvas.paint(item.hDC, rect, theme.background, |canvas| {
            if selected {
                canvas.rounded(RECT { left: 0, top: scale(2), right: width, bottom: height - scale(2) }, scale(14) as f32, wash, None);
            }
        }).is_ok()
    });
    if !painted {
        FillRect(item.hDC, &rect, if selected { theme.control_brush } else { theme.brush });
    }
    let size = SendMessageW(item.hwndItem, LB_GETTEXTLEN, item.itemID as usize, 0);
    if size < 0 {
        return;
    }
    let mut buffer = vec![0u16; size as usize + 1];
    let length = SendMessageW(item.hwndItem, LB_GETTEXT, item.itemID as usize, buffer.as_mut_ptr() as isize).max(0) as usize;
    let label = String::from_utf16_lossy(&buffer[..length]);
    let index = model.visible.borrow().get(item.itemID as usize).copied();
    let note = model.command_start.is_some_and(|start| index.is_some_and(|index| index < start));
    let mut left = rect.left + scale(14);
    // Notes and commands lead with their icon, as GTK's rows.
    let command_icon = model.command_start.zip(index).and_then(|(start, index)| index.checked_sub(start)).map(|at| {
        model.command_icons.get(at).copied().unwrap_or(crate::icons::Icon::Keyboard)
    });
    if let Some(icon) = note.then_some(crate::icons::Icon::OpenNote).or(command_icon) {
        let glyph = scale(18);
        let _ = model.icons.borrow_mut().draw(icon, item.hDC, left, rect.top + (height - glyph) / 2, glyph, muted, ground);
        left += glyph + scale(12);
    }
    let mut right = rect.right - scale(12);
    // The open note's badge (GTK's "Current"), a filled accent pill.
    if note && index.is_some() && index == model.current {
        let text = crate::i18n::tr("Current");
        let font = face(dialog, 15, 600);
        let old = SelectObject(item.hDC, font as HGDIOBJ);
        let wide_text = wide(text);
        let mut measure = RECT::default();
        DrawTextW(item.hDC, wide_text.as_ptr(), wide_text.len() as i32 - 1, &mut measure, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(item.hDC, old);
        DeleteObject(font as HGDIOBJ);
        let badge_width = measure.right - measure.left + scale(24);
        let badge = RECT { left: right - badge_width, top: rect.top + (height - scale(30)) / 2, right, bottom: rect.top + (height + scale(30)) / 2 };
        let fill = crate::platform::mix(theme.background, accent, 40);
        if let Some(canvas) = &model.chrome {
            let _ = canvas.paint(item.hDC, badge, ground, |canvas| {
                canvas.pill(RECT { left: 0, top: 0, right: badge.right - badge.left, bottom: badge.bottom - badge.top }, fill, None);
            });
        }
        text_in(item.hDC, dialog, text, badge, 15, 600, theme.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        right = badge.left - scale(10);
    }
    let (name, folder) = match label.split_once(ROW_SEPARATOR) {
        Some((name, folder)) => (name, Some(folder)),
        None => (label.as_str(), None),
    };
    let ink = if item.itemState & ODS_DISABLED != 0 { muted } else { theme.text };
    match folder {
        Some(folder) => {
            let middle = rect.top + height / 2;
            text_in(item.hDC, dialog, name, RECT { left, top: middle - scale(23), right, bottom: middle }, 16, 600, ink, DT_LEFT | DT_BOTTOM | DT_SINGLELINE | DT_END_ELLIPSIS);
            text_in(item.hDC, dialog, folder, RECT { left, top: middle + scale(1), right, bottom: middle + scale(22) }, 15, 400, muted, DT_LEFT | DT_TOP | DT_SINGLELINE | DT_PATH_ELLIPSIS);
        }
        None => text_in(item.hDC, dialog, name, RECT { left, top: rect.top, right, bottom: rect.bottom }, 16, if note { 600 } else { 400 }, ink, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS),
    }
}

unsafe extern "system" fn dialog_proc(
    dialog: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    if msg == WM_INITDIALOG {
        let model = &*(lparam as *const Model<'_>);
        SetWindowLongPtrW(dialog, GWLP_USERDATA, lparam);
        let scale = |value: i32| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
        // GTK's sheet: no Win32 caption; the title is drawn (WM_PAINT).
        sheet_frame(dialog, scale(560), scale(500));
        // GTK's sheet fades in on the shared curve (at once with less motion).
        if FADE.load(std::sync::atomic::Ordering::Relaxed) {
            let ex = GetWindowLongW(dialog, GWL_EXSTYLE) as u32;
            SetWindowLongW(dialog, GWL_EXSTYLE, (ex | WS_EX_LAYERED) as i32);
            SetLayeredWindowAttributes(dialog, 0, 0, LWA_ALPHA);
            FADE_START.with(|start| start.set(Some(std::time::Instant::now())));
            SetTimer(dialog, FADE_TIMER, 8, None);
        }
        let places = layout(dialog, model);
        let instance = GetModuleHandleW(null());
        for (id, class, text, ex_style, style, x, y, width, height) in [
            (
                QUERY,
                "EDIT",
                model.initial,
                0,
                ES_AUTOHSCROLL as u32,
                // Borderless, inside the rounded well WM_PAINT draws,
                // after its search icon.
                places.well.left + scale(42),
                places.well.top + scale(2),
                places.well.right - places.well.left - scale(56),
                scale(34),
            ),
            (
                RESULTS,
                "LISTBOX",
                "",
                0,
                (LBS_NOTIFY | LBS_HASSTRINGS | LBS_OWNERDRAWFIXED) as u32,
                places.list.left,
                places.list.top,
                places.list.right - places.list.left,
                (places.list.bottom - places.list.top).max(1),
            ),
            // GTK's sheet closes from a round button by its title; Enter
            // picks and Esc closes, so there is no Select or Cancel row.
            (
                IDCANCEL,
                "BUTTON",
                "Close",
                0,
                BS_OWNERDRAW as u32,
                places.close.left,
                places.close.top,
                places.close.right - places.close.left,
                places.close.bottom - places.close.top,
            ),
        ] {
            // The query is Reze's drawn field, not a stock EDIT.
            let class_name = if class == "EDIT" { None } else { Some(wide(class)) };
            let control = CreateWindowExW(
                ex_style,
                class_name.as_ref().map_or_else(crate::text_field::class_name, |name| name.as_ptr()),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                x,
                y,
                width,
                height,
                dialog,
                id as HMENU,
                instance,
                null(),
            );
            if control.is_null() {
                EndDialog(dialog, 0);
                return 1;
            }
            SendMessageW(
                control,
                WM_SETFONT,
                crate::platform::ui_font(dialog) as usize,
                1,
            );
        }
        let list = GetDlgItem(dialog, RESULTS);
        SendMessageW(list, LB_SETITEMHEIGHT, 0, scale(row_height(model)) as isize);
        SetWindowSubclass(list, Some(list_proc), 1, 0);
        let query = GetDlgItem(dialog, QUERY);
        if model.command_start.is_some() {
            SendMessageW(
                query,
                0x1501, // EM_SETCUEBANNER
                1,
                wide(crate::i18n::tr("Go to note… (> for commands)")).as_ptr() as isize,
            );
        }
        SendMessageW(query, 0x00c5, 200, 0); // EM_LIMITTEXT
        SetWindowSubclass(
            query,
            Some(query_proc),
            1,
            GetDlgItem(dialog, RESULTS) as usize,
        );
        SendMessageW(dialog, DM_SETDEFID, IDOK as usize, 0);
        update(dialog, model);
        SetFocus(query);
        let end = model.initial.encode_utf16().count();
        SendMessageW(query, 0x00b1, end, end as isize); // EM_SETSEL
        return 0;
    }
    let Some(model) = (GetWindowLongPtrW(dialog, GWLP_USERDATA) as *const Model<'_>).as_ref()
    else {
        return 0;
    };
    if matches!(msg, WM_CTLCOLORDLG | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX) {
        let theme = &model.theme;
        let field = msg == WM_CTLCOLOREDIT;
        SetBkColor(
            wparam as HDC,
            if field {
                theme.control
            } else {
                theme.background
            },
        );
        SetTextColor(wparam as HDC, theme.text);
        return if field {
            theme.control_brush as isize
        } else {
            theme.brush as isize
        };
    }
    // GTK's search entry: a rounded, filled well; its outline darkens while
    // it has the caret (audit B11).
    if msg == WM_TIMER && wparam == FADE_TIMER {
        let elapsed = FADE_START.with(|start| start.get()).map_or(1.0, |start| start.elapsed().as_secs_f64());
        let done = smd_document::motion::settled(elapsed, false);
        let alpha = if done { 255.0 } else { smd_document::motion::progress(elapsed, false).clamp(0.0, 1.0) * 255.0 };
        SetLayeredWindowAttributes(dialog, 0, alpha.round() as u8, LWA_ALPHA);
        if done {
            KillTimer(dialog, FADE_TIMER);
            FADE_START.with(|start| start.set(None));
        }
        return 1;
    }
    if msg == WM_PAINT {
        let mut paint = std::mem::zeroed::<PAINTSTRUCT>();
        let dc = BeginPaint(dialog, &mut paint);
        let mut client = Default::default();
        GetClientRect(dialog, &mut client);
        let scale = |value: i32| value * GetDpiForWindow(dialog).max(96) as i32 / 96;
        let places = layout(dialog, model);
        let well = places.well;
        let theme = &model.theme;
        let muted = crate::platform::mix(theme.background, theme.text, 62);
        let focused = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == GetDlgItem(dialog, QUERY);
        // GTK's focused entry: an accent outline (the owner's accent).
        let outline = match crate::text_field::accent_for(dialog) {
            Some(accent) if focused => accent,
            _ => crate::platform::mix(theme.background, theme.text, if focused { 70 } else { 22 }),
        };
        let empty = model.visible.borrow().is_empty();
        if let Some(canvas) = &model.chrome {
            let edge = crate::platform::mix(theme.background, theme.text, 16);
            let sheet = sheet_radius(dialog) as f32;
            let _ = canvas.paint(dc, client, theme.background, |canvas| {
                // The hairline the rounded window region would cut off.
                canvas.rounded(RECT { right: client.right - 1, bottom: client.bottom - 1, ..client }, sheet, theme.background, Some(edge));
                canvas.rounded(well, scale(19) as f32, theme.control, Some(outline));
            });
        }
        // The search icon at the head of the well.
        let glass = scale(18);
        let _ = model.icons.borrow_mut().draw(
            crate::icons::Icon::Find, dc, well.left + scale(14), (well.top + well.bottom - glass) / 2, glass, muted, theme.control,
        );
        // The title, centred as GTK's sheet heading (19 px, semibold).
        let title = crate::i18n::tr(model.title);
        let band = RECT { left: scale(64), top: places.close.top, right: client.right - scale(64), bottom: places.close.bottom };
        text_in(dc, dialog, title, band, 19, 600, theme.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        if model.switcher() {
            let shown = model.visible.borrow().len();
            let count = if model.commands.get() {
                crate::i18n::tr("{count} commands").replace("{count}", &shown.to_string())
            } else if model.empty_query.get() && shown == 1 {
                crate::i18n::tr("1 note · open and recent first").to_owned()
            } else if model.empty_query.get() {
                crate::i18n::tr("{total} notes · open and recent first").replace("{total}", &shown.to_string())
            } else if shown == 1 {
                crate::i18n::tr("1 note").to_owned()
            } else {
                crate::i18n::tr("{count} notes").replace("{count}", &shown.to_string())
            };
            // Nothing matches: GTK's one line where the count sits.
            if empty && !model.empty_query.get() {
                let line = crate::i18n::tr(if model.commands.get() {
                    "No command matches."
                } else {
                    "No note name matches. Ctrl+Shift+F searches inside notes."
                });
                text_in(dc, dialog, line, places.count, 15, 400, theme.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            } else {
                text_in(dc, dialog, &count, places.count, 15, 400, muted, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            // GTK's sheet keeps one footer for notes and commands.
            let hint = crate::i18n::tr("↑↓ choose · Enter opens · Ctrl+Shift+F searches inside notes");
            text_in(dc, dialog, hint, places.footer, 15, 400, muted, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        // Nothing matches: say so where the list would be (as GTK and Mac).
        if empty && !model.empty_query.get() && !model.switcher() {
            let list = places.list;
            let middle = (list.top + list.bottom) / 2;
            let size = scale(36);
            let icon = if model.commands.get() { crate::icons::Icon::Keyboard } else { crate::icons::Icon::Find };
            let _ = model.icons.borrow_mut().draw(icon, dc, (list.left + list.right - size) / 2, middle - scale(54), size, muted, theme.background);
            let (line, second) = if model.commands.get() || !model.switcher() {
                (crate::i18n::tr(if model.commands.get() { "No command matches." } else { "Nothing matches." }), None)
            } else {
                (crate::i18n::tr("No note name matches."), Some(crate::i18n::tr("Ctrl+Shift+F searches inside notes.")))
            };
            text_in(dc, dialog, line, RECT { top: middle - scale(8), bottom: middle + scale(18), ..list }, 16, 600, theme.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            if let Some(second) = second {
                text_in(dc, dialog, second, RECT { top: middle + scale(20), bottom: middle + scale(44), ..list }, 15, 400, muted, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
        EndPaint(dialog, &paint);
        return 1;
    }
    if msg == WM_COMMAND && (wparam & 0xffff) as i32 == QUERY && matches!((wparam >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) {
        InvalidateRect(dialog, std::ptr::null(), 0);
        return 1;
    }
    if msg == WM_MEASUREITEM && lparam != 0 {
        let measure = &mut *(lparam as *mut MEASUREITEMSTRUCT);
        measure.itemHeight = row_height(model) as u32 * GetDpiForWindow(dialog).max(96) / 96;
        return 1;
    }
    if msg == WM_DRAWITEM && lparam != 0 {
        draw(model, &*(lparam as *const DRAWITEMSTRUCT));
        return 1;
    }
    match (msg, (wparam & 0xffff) as i32, (wparam >> 16) as u32) {
        (WM_COMMAND, QUERY, EN_CHANGE) => update(dialog, model),
        (WM_COMMAND, IDOK, _) | (WM_COMMAND, RESULTS, LBN_DBLCLK) => {
            let selected = SendMessageW(GetDlgItem(dialog, RESULTS), LB_GETCURSEL, 0, 0);
            if let Some(index) = model.visible.borrow().get(selected as usize) {
                EndDialog(dialog, (*index + 1) as isize);
            }
        }
        (WM_COMMAND, IDCANCEL, _) | (WM_CLOSE, _, _) => {
            EndDialog(dialog, 0);
        }
        _ => return 0,
    }
    1
}
