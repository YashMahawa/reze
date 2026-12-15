use crate::chrome::Canvas;
use crate::icons::{Icon, Icons};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus},
        WindowsAndMessaging::*,
    },
};

const CLASS: *const u16 = windows_sys::w!("SuperMD.Menu");
const RECLAIM: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindow, PostMessageW, GW_OWNER};

pub struct Item {
    pub command: usize,
    pub highlighted: bool,
    pub label: String,
    pub checked: bool,
    pub icon: Option<Icon>,
    pub shortcut: Option<std::borrow::Cow<'static, str>>,
    pub enabled: bool,
    /// A thin rule above this item starts a new group.
    pub group: bool,
    /// A line of information at the menu's foot (GTK's word count), not a
    /// command: muted, never chosen.
    pub footer: bool,
}

impl Item {
    pub fn new(command: usize, label: impl Into<String>) -> Self {
        Self {
            command,
            highlighted: false,
            label: label.into(),
            checked: false,
            icon: None,
            shortcut: None,
            enabled: command != 0,
            group: false,
            footer: false,
        }
    }

    /// GTK's footer line: information under a rule, never chosen.
    pub fn footer(label: impl Into<String>) -> Self {
        Self { enabled: false, group: true, footer: true, ..Self::new(0, label) }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, keys: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        let keys = keys.into();
        // A disabled shortcut shows no keys.
        self.shortcut = (!keys.is_empty()).then_some(keys);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled && self.command != 0;
        self
    }

    pub fn group(mut self) -> Self {
        self.group = true;
        self
    }
}

pub struct Style {
    pub background: u32,
    pub selected: u32,
    pub ink: u32,
    pub font: HFONT,
}

struct Menu<'a> {
    items: &'a [Item],
    style: Style,
    canvas: Option<Canvas>,
    icons: RefCell<Icons>,
    selected: Cell<Option<usize>>,
    result: Cell<Option<usize>>,
    rows: Vec<RECT>,
    scroll: Cell<i32>,
    max_scroll: i32,
    rules: Vec<i32>,
    dpi: i32,
    /// No system frame (Windows 10, Wine): draw a hairline ourselves.
    edge: Cell<Option<u32>>,
    /// Times the menu took activation back from its owner.
    reclaims: Cell<u8>,
}

impl Menu<'_> {
    fn px(&self, value: i32) -> i32 {
        value * self.dpi / 96
    }

    fn row(&self, index: usize) -> RECT {
        let mut row = self.rows[index];
        row.top -= self.scroll.get();
        row.bottom -= self.scroll.get();
        row
    }

    fn hit(&self, mut point: POINT) -> Option<usize> {
        point.y += self.scroll.get();
        self.rows
            .iter()
            .position(|row| unsafe { PtInRect(row, point) } != 0)
            .filter(|&index| self.items[index].enabled)
    }

    fn step(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        let len = self.items.len();
        let start = from.unwrap_or(if forward { len - 1 } else { 0 });
        (1..=len)
            .map(|step| {
                if forward {
                    (start + step) % len
                } else {
                    (start + len * 2 - step) % len
                }
            })
            .find(|&index| self.items[index].enabled)
    }
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        let a = (a >> shift) & 255;
        let b = (b >> shift) & 255;
        ((a * (100 - percent) + b * percent) / 100) << shift
    };
    channel(0) | channel(8) | channel(16)
}

unsafe fn text_width(hdc: HDC, text: &str) -> i32 {
    let text: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    GetTextExtentPoint32W(hdc, text.as_ptr(), text.len() as i32, &mut size);
    size.cx
}

pub unsafe fn show(owner: HWND, anchor: RECT, items: &[Item], style: Style) -> usize {
    show_at(owner, anchor, items, style, None)
}

pub unsafe fn show_at(
    owner: HWND, anchor: RECT, items: &[Item], style: Style,
    typing: Option<&mut Option<MSG>>,
) -> usize {
    if items.is_empty() {
        return 0;
    }
    let dpi = GetDpiForWindow(owner).max(96) as i32;
    let mut model = Menu {
        items,
        style,
        canvas: Canvas::new().ok(),
        icons: RefCell::new(Icons::default()),
        selected: Cell::new(items.iter().position(|item| item.highlighted && item.enabled)),
        result: Cell::new(None),
        rows: Vec::new(),
        scroll: Cell::new(0),
        max_scroll: 0,
        rules: Vec::new(),
        dpi,
        edge: Cell::new(None),
        reclaims: Cell::new(0),
    };
    let with_icons = items.iter().any(|item| item.icon.is_some());
    // Measure: the widest label and shortcut set the width, as Windows 11
    // context menus do, within sensible bounds.
    let screen = GetDC(null_mut());
    let previous = SelectObject(screen, model.style.font);
    let label = items
        .iter()
        .map(|item| text_width(screen, &item.label))
        .max()
        .unwrap_or(0);
    let keys = items
        .iter()
        .filter_map(|item| item.shortcut.as_deref())
        .map(|keys| text_width(screen, keys))
        .max()
        .map_or(0, |width| width + model.px(32));
    SelectObject(screen, previous);
    ReleaseDC(null_mut(), screen);
    let lead = model.px(if with_icons { 44 } else { 16 });
    let width = (lead + label + keys + model.px(36)).clamp(model.px(200), model.px(380));
    let pad = model.px(6);
    let row = model.px(36);
    let mut y = pad;
    for (index, item) in items.iter().enumerate() {
        if item.group && index > 0 {
            model.rules.push(y + model.px(4));
            y += model.px(9);
        }
        model.rows.push(RECT {
            left: pad,
            top: y,
            right: width - pad,
            bottom: y + row,
        });
        y += row;
    }
    let height = y + pad;
    let instance = GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW {
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: CLASS,
        ..Default::default()
    });
    let monitor = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return 0;
    }
    let work = info.rcWork;
    let width = width.min(work.right - work.left);
    // Keep large note lists compact and scroll the selection into view.
    let mut viewport = height.min(work.bottom - work.top);
    if model.selected.get().is_some() {
        viewport = viewport.min(13 * row + 2 * pad);
    }
    model.max_scroll = height - viewport;
    let height = viewport;
    // Open at the pointer (or under the button), flipping left or up when
    // the screen edge is near, like the system's own menus.
    let x = if anchor.left + width <= work.right {
        anchor.left
    } else {
        anchor.right - width
    }
    .clamp(work.left, work.right - width);
    let gap = if anchor.bottom > anchor.top {
        model.px(4)
    } else {
        0
    };
    let preferred_y = if anchor.bottom + gap + height <= work.bottom {
        anchor.bottom + gap
    } else {
        anchor.top - gap - height
    };
    let y = preferred_y.clamp(work.top, work.bottom - height);
    // GTK's frosted menu: the page under it, blurred, through the tint.
    if let Some(canvas) = model.canvas.as_ref() {
        // GTK's menu is mostly tint: the page only hints through.
        canvas.set_backdrop(crate::chrome::frosted(x, y, width, height), 236);
    }
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        CLASS,
        windows_sys::w!("Reze menu"),
        WS_POPUP,
        x,
        y,
        width,
        height,
        owner,
        null_mut(),
        instance,
        (&model as *const Menu<'_>).cast(),
    );
    if hwnd.is_null() {
        return 0;
    }
    // Windows 11 rounds the menu and draws its hairline; older systems keep
    // the square edge and the class shadow.
    let corners = DWMWCP_ROUNDSMALL;
    let rounded = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&corners as *const i32).cast(),
        4,
    );
    let border = mix(model.style.background, model.style.ink, 28);
    if rounded != 0 {
        model.edge.set(Some(border));
    }
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR as u32,
        (&border as *const u32).cast(),
        4,
    );
    if typing.is_some() {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(hwnd);
    }
    SetCapture(hwnd);
    let mut event = MSG::default();
    while model.result.get().is_none() {
        let status = GetMessageW(&mut event, null_mut(), 0, 0);
        if status <= 0 {
            if status == 0 {
                PostQuitMessage(event.wParam as i32);
            }
            break;
        }
        // Completion leaves focus and text input (including IME) in RichEdit.
        // Return the first editing event to the outer loop, in queue order.
        if typing.is_some() && matches!(event.message, WM_KEYDOWN | WM_CHAR | WM_SYSKEYDOWN | WM_IME_STARTCOMPOSITION) {
            if event.message == WM_KEYDOWN && crate::platform::modifiers() == crate::editor::Modifiers::Plain
                && matches!(event.wParam, 9 | 13 | 27 | 38 | 40)
            {
                let key = if event.wParam == 9 { 13 } else { event.wParam };
                SendMessageW(hwnd, WM_KEYDOWN, key, event.lParam);
                continue;
            }
            if let Some(next) = typing {
                *next = Some(event);
            }
            break;
        }
        TranslateMessage(&event);
        DispatchMessageW(&event);
    }
    ReleaseCapture();
    DestroyWindow(hwnd);
    model.result.get().unwrap_or_default()
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let Some(menu) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Menu<'_>).as_ref() else {
        return DefWindowProcW(hwnd, msg, w, l);
    };
    let select = |index: Option<usize>| {
        if let Some(i) = index {
            let row = menu.row(i);
            let pad = menu.px(6);
            let bottom = menu.rows.last().unwrap().bottom - menu.max_scroll;
            let delta = (row.top - pad).min(0) + (row.bottom - bottom).max(0);
            menu.scroll.set((menu.scroll.get() + delta).clamp(0, menu.max_scroll));
        }
        if menu.selected.get() != index {
            menu.selected.set(index);
            InvalidateRect(hwnd, null(), 0);
        }
    };
    let command = |index: Option<usize>| {
        index
            .filter(|&i| menu.items[i].enabled)
            .map_or(0, |i| menu.items[i].command)
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let style = &menu.style;
            let rule = mix(style.background, style.ink, 14);
            let painted = menu.canvas.as_ref().is_some_and(|canvas| {
                canvas
                    .paint(hdc, area, style.background, |canvas| {
                        if let Some(edge) = menu.edge.get() {
                            canvas.rounded(area, 0.0, style.background, Some(edge));
                        }
                        if let Some(index) = menu.selected.get() {
                            canvas.rounded(
                                menu.row(index),
                                menu.px(6) as f32,
                                style.selected,
                                None,
                            );
                        }
                        for &y in &menu.rules {
                            let y = y - menu.scroll.get();
                            canvas.rounded(
                                RECT {
                                    left: menu.px(12),
                                    top: y,
                                    right: area.right - menu.px(12),
                                    bottom: y + menu.px(1).max(1),
                                },
                                0.0,
                                rule,
                                None,
                            );
                        }
                    })
                    .is_ok()
            });
            if !painted {
                let brush = CreateSolidBrush(style.background);
                FillRect(hdc, &area, brush);
                DeleteObject(brush);
            }
            let with_icons = menu.items.iter().any(|item| item.icon.is_some());
            let previous = SelectObject(hdc, style.font);
            SetBkMode(hdc, TRANSPARENT as i32);
            for (index, item) in menu.items.iter().enumerate() {
                let row = menu.row(index);
                if row.bottom <= 0 || row.top >= area.bottom {
                    continue;
                }
                let behind = if menu.selected.get() == Some(index) {
                    style.selected
                } else {
                    style.background
                };
                if item.footer {
                    let label: Vec<_> = item.label.encode_utf16().collect();
                    let mut rect = row;
                    rect.left += menu.px(12);
                    rect.right -= menu.px(12);
                    SetTextColor(hdc, mix(style.ink, style.background, 32));
                    DrawTextW(hdc, label.as_ptr(), label.len() as i32, &mut rect, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
                    continue;
                }
                let ink = if item.enabled {
                    style.ink
                } else {
                    mix(style.ink, style.background, 55)
                };
                if let Some(icon) = item.icon {
                    let size = menu.px(18);
                    menu.icons.borrow_mut().draw(
                        icon,
                        hdc,
                        row.left + menu.px(12),
                        (row.top + row.bottom - size) / 2,
                        size,
                        ink,
                        behind,
                    );
                }
                let label: Vec<_> = item.label.encode_utf16().collect();
                let mut rect = row;
                rect.left += menu.px(if with_icons { 42 } else { 12 });
                rect.right -= menu.px(12);
                SetTextColor(hdc, ink);
                DrawTextW(
                    hdc,
                    label.as_ptr(),
                    label.len() as i32,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                let trailing = if item.checked {
                    Some("\u{2713}")
                } else {
                    item.shortcut.as_deref()
                };
                if let Some(trailing) = trailing {
                    let text: Vec<_> = trailing.encode_utf16().collect();
                    SetTextColor(
                        hdc,
                        if item.checked {
                            ink
                        } else {
                            mix(ink, behind, 40)
                        },
                    );
                    DrawTextW(
                        hdc,
                        text.as_ptr(),
                        text.len() as i32,
                        &mut rect,
                        DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX,
                    );
                }
            }
            SelectObject(hdc, previous);
            EndPaint(hwnd, &paint);
        }
        WM_MOUSEWHEEL if menu.max_scroll > 0 => {
            let direction = ((w >> 16) as i16).signum() as i32;
            let offset = menu.scroll.get() - direction * 3 * menu.px(36);
            menu.scroll.set(offset.clamp(0, menu.max_scroll));
            menu.selected.set(None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
            let point = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let inside = PtInRect(&area, point) != 0;
            let hit = inside.then(|| menu.hit(point)).flatten();
            match msg {
                WM_LBUTTONUP | WM_RBUTTONUP if hit.is_some() => menu.result.set(Some(command(hit))),
                WM_LBUTTONDOWN if !inside => menu.result.set(Some(0)),
                // The pointer outside keeps the keyboard's choice.
                _ if hit.is_some() => select(hit),
                _ => {}
            }
        }
        WM_RBUTTONDOWN => {
            let point = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            if PtInRect(&area, point) == 0 {
                menu.result.set(Some(0));
            }
        }
        WM_KEYDOWN if crate::platform::modifiers() == crate::editor::Modifiers::Plain => match w {
            0x1b => menu.result.set(Some(0)),
            0x0d | 0x20 => {
                if menu.selected.get().is_some() {
                    menu.result.set(Some(command(menu.selected.get())));
                }
            }
            0x26 | 0x28 => select(menu.step(menu.selected.get(), w == 0x28)),
            0x24 => select(menu.step(None, true)),
            0x23 => select(menu.step(None, false)),
            _ => {}
        },
        WM_CHAR if matches!(crate::platform::modifiers(), crate::editor::Modifiers::Plain | crate::editor::Modifiers::Shift) => {
            if let Some(key) = char::from_u32(w as u32).filter(|ch| ch.is_alphanumeric()) {
                let key = key.to_lowercase().to_string();
                let start = menu.selected.get().map_or(0, |index| index + 1);
                let len = menu.items.len();
                select((start..start + len).map(|i| i % len).find(|&i| {
                    menu.items[i].enabled && menu.items[i].label.to_lowercase().starts_with(&key)
                }));
            }
        }
        // On real Windows the owner is activated again just after the menu
        // opens (the toolbar click finishing); that is not a click away, so
        // take activation back. Clicks outside still close the menu through
        // the capture, and switching apps activates another window.
        WM_ACTIVATE if w & 0xffff == WA_INACTIVE as usize => {
            if l as HWND == GetWindow(hwnd, GW_OWNER) && menu.reclaims.get() < 4 {
                menu.reclaims.set(menu.reclaims.get() + 1);
                PostMessageW(hwnd, RECLAIM, 0, 0);
            } else {
                menu.result.set(Some(0));
            }
        }
        RECLAIM => {
            SetActiveWindow(hwnd);
            SetFocus(hwnd);
            SetCapture(hwnd);
        }
        WM_CAPTURECHANGED | WM_CLOSE | WM_NCDESTROY => {
            if menu.result.get().is_none() {
                menu.result.set(Some(0));
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
