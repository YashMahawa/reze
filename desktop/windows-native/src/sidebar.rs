use crate::{chrome::Canvas, workspace::Entry};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashSet,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetFocus, SetFocus},
        WindowsAndMessaging::*,
    },
};

#[path = "sidebar_access.rs"]
mod a11y;

const CLASS: *const u16 = windows_sys::w!("SuperMD.Workspace");

#[derive(Clone, Copy)]
pub struct Colors {
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub accent: u32,
    pub secondary: u32,
    pub on_secondary: u32,
    /// Folder chevrons, as GTK paints folder icons.
    pub tertiary: u32,
}

struct Row {
    path: PathBuf,
    /// A heading's anchor (Contents only).
    id: Option<String>,
    /// What the row shows: the file name, or the heading's title.
    title: String,
    depth: i32,
    end: usize,
    folder: bool,
}

/// The drawer's two pages, as GTK's Folder / Contents switch.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Folder,
    Contents,
}

/// The page not shown: its rows, open sections, scroll and selection.
#[derive(Default)]
struct Page {
    rows: Vec<Row>,
    open: HashSet<usize>,
    offset: usize,
    selected: usize,
}

/// "Your files" and the Folder / Contents switch above the rows.
fn header(dpi: i32) -> i32 {
    100 * dpi / 96
}

struct Drawer {
    colors: Colors,
    font: HFONT,
    canvas: OnceCell<Option<Canvas>>,
    rows: Vec<Row>,
    open: HashSet<usize>,
    visible: Vec<usize>,
    offset: usize,
    selected: usize,
    hover: Option<usize>,
    /// Rows drawn cut short: position, full name and where it sits, so
    /// the tooltip shows only for names that do not fit, as GTK's.
    truncated: std::cell::RefCell<Vec<(usize, Vec<u16>, RECT)>>,
    tip: HWND,
    tab: Tab,
    other: Page,
    /// "Your files" (19 px, 650) and the switch's labels (15 px, 650).
    fonts: std::cell::Cell<(HFONT, HFONT)>,
    hover_tab: Option<Tab>,
}

impl Drawer {
    fn install(&mut self, root: Entry) {
        fn append(rows: &mut Vec<Row>, entry: Entry, depth: i32) {
            let start = rows.len();
            let title = entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy().into_owned();
            rows.push(Row {
                path: entry.path,
                id: None,
                title,
                depth,
                end: start + 1,
                folder: depth == 0 || !entry.children.is_empty(),
            });
            for child in entry.children {
                append(rows, child, depth + 1);
            }
            rows[start].end = rows.len();
        }
        let mut rows = Vec::new();
        append(&mut rows, root, 0);
        let page = Page { rows, open: HashSet::from([0]), offset: 0, selected: 0 };
        if self.tab == Tab::Folder {
            self.restore(page);
        } else {
            self.other = page;
        }
    }

    /// Show `page`, keeping the one it replaces.
    fn restore(&mut self, page: Page) -> Page {
        let old = Page {
            rows: std::mem::replace(&mut self.rows, page.rows),
            open: std::mem::replace(&mut self.open, page.open),
            offset: std::mem::replace(&mut self.offset, page.offset),
            selected: std::mem::replace(&mut self.selected, page.selected),
        };
        let (offset, selected) = (self.offset, self.selected);
        self.rebuild();
        self.offset = offset.min(self.visible.len().saturating_sub(1));
        self.selected = selected.min(self.visible.len().saturating_sub(1));
        old
    }

    fn switch(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            let page = std::mem::take(&mut self.other);
            self.other = self.restore(page);
        }
    }

    /// The folder's rows, whichever page is shown.
    fn files(&self) -> &[Row] {
        if self.tab == Tab::Folder { &self.rows } else { &self.other.rows }
    }

    /// The note's headings as Contents rows; sections stay open or closed
    /// as they were, and as GTK a lone top heading starts open.
    fn outline(&mut self, headings: Vec<(u8, String, String)>, note_changed: bool) {
        let (old_rows, old_open) = if self.tab == Tab::Contents {
            (&self.rows, &self.open)
        } else {
            (&self.other.rows, &self.other.open)
        };
        // A new note starts with only a lone top heading open; the same
        // note keeps the sections the reader opened.
        let was_open: HashSet<&str> = if note_changed {
            HashSet::new()
        } else {
            old_open.iter().filter_map(|&i| old_rows.get(i)?.id.as_deref()).collect()
        };
        let fresh = note_changed || old_rows.is_empty();
        let top = headings.iter().map(|h| h.0).min().unwrap_or(1);
        let mut rows: Vec<Row> = headings
            .iter()
            .map(|(level, title, id)| Row {
                path: PathBuf::new(),
                id: Some(id.clone()),
                title: title.clone(),
                depth: i32::from(level - top),
                end: 0,
                folder: false,
            })
            .collect();
        for index in 0..rows.len() {
            let depth = rows[index].depth;
            let end = (index + 1..rows.len()).find(|&j| rows[j].depth <= depth).unwrap_or(rows.len());
            rows[index].end = end;
            rows[index].folder = end > index + 1;
        }
        let mut open: HashSet<usize> =
            rows.iter().enumerate().filter(|(_, row)| was_open.contains(row.id.as_deref().unwrap_or(""))).map(|(i, _)| i).collect();
        if fresh && rows.iter().filter(|row| row.depth == 0).count() == 1 {
            open.insert(0);
        }
        if self.tab == Tab::Contents {
            let (offset, selected) = (self.offset, self.selected);
            self.restore(Page { rows, open, offset, selected });
        } else {
            self.other = Page { rows, open, offset: 0, selected: 0 };
        }
    }

    /// Open or close the selected folder or section.
    fn toggle(&mut self) {
        let Some(&index) = self.visible.get(self.selected) else {
            return;
        };
        if self.rows[index].folder {
            if !self.open.remove(&index) {
                self.open.insert(index);
            }
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        let mut index = 0;
        while index < self.rows.len() {
            self.visible.push(index);
            index = if self.open.contains(&index) {
                index + 1
            } else {
                self.rows[index].end
            };
        }
        self.selected = self.selected.min(self.visible.len().saturating_sub(1));
        self.offset = self.offset.min(self.selected);
        self.hover = None;
    }

    fn select(&mut self, position: usize, page: usize) {
        self.selected = position.min(self.visible.len().saturating_sub(1));
        self.offset = self.offset.clamp(
            self.selected.saturating_sub(page.saturating_sub(1)),
            self.selected,
        );
    }

    unsafe fn activate(&mut self, hwnd: HWND) {
        let Some(&index) = self.visible.get(self.selected) else {
            return;
        };
        if self.tab == Tab::Contents {
            PostMessageW(GetParent(hwnd), crate::platform::WORKSPACE_HEADING, index, 0);
        } else if self.rows[index].folder {
            self.toggle();
        } else {
            PostMessageW(GetParent(hwnd), crate::platform::WORKSPACE_OPEN, index, 0);
        }
    }
}

pub unsafe fn create(
    parent: HWND,
    instance: HINSTANCE,
    id: usize,
    colors: Colors,
    font: HFONT,
) -> HWND {
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: CLASS,
        // Width-dependent pills: redraw whole on every resize.
        style: CS_DBLCLKS | windows_sys::Win32::UI::WindowsAndMessaging::CS_HREDRAW | windows_sys::Win32::UI::WindowsAndMessaging::CS_VREDRAW,
        ..Default::default()
    });
    let data = (colors, font);
    let hwnd = CreateWindowExW(
        0,
        CLASS,
        windows_sys::w!("Workspace folders"),
        WS_CHILD | WS_TABSTOP,
        0,
        0,
        0,
        0,
        parent,
        id as HMENU,
        instance,
        (&data as *const (Colors, HFONT)).cast(),
    );
    a11y::attach(hwnd);
    hwnd
}

pub unsafe fn install(hwnd: HWND, root: Entry) {
    if let Some(model) = state(hwnd) {
        model.borrow_mut().install(root);
    }
    InvalidateRect(hwnd, null(), 0);
}

pub unsafe fn theme(hwnd: HWND, colors: Colors, font: HFONT) {
    if let Some(model) = state(hwnd) {
        let mut model = model.borrow_mut();
        model.colors = colors;
        model.font = font;
        let (title, label) = model.fonts.replace((null_mut(), null_mut()));
        if !title.is_null() {
            DeleteObject(title);
            DeleteObject(label);
        }
    }
    InvalidateRect(hwnd, null(), 0);
}

pub unsafe fn path(hwnd: HWND, row: usize) -> Option<PathBuf> {
    state(hwnd)?
        .borrow()
        .files()
        .get(row)
        .map(|row| row.path.clone())
}

/// The anchor of Contents row `row`.
pub unsafe fn heading(hwnd: HWND, row: usize) -> Option<String> {
    let model = state(hwnd)?.borrow();
    (model.tab == Tab::Contents).then(|| model.rows.get(row)?.id.clone())?
}

/// Show the note's headings (level, title, anchor) under Contents.
pub unsafe fn outline(hwnd: HWND, headings: Vec<(u8, String, String)>, note_changed: bool) {
    if let Some(model) = state(hwnd) {
        model.borrow_mut().outline(headings, note_changed);
    }
    InvalidateRect(hwnd, null(), 0);
}

/// Without a folder the drawer opens on Contents.
pub unsafe fn prefer_contents(hwnd: HWND) {
    if let Some(model) = state(hwnd) {
        let mut model = model.borrow_mut();
        if model.files().is_empty() {
            model.switch(Tab::Contents);
        }
    }
    InvalidateRect(hwnd, null(), 0);
}

pub unsafe fn notes(hwnd: HWND) -> Vec<PathBuf> {
    state(hwnd).map_or_else(Vec::new, |state| {
        state
            .borrow()
            .files()
            .iter()
            .filter(|row| !row.folder)
            .map(|row| row.path.clone())
            .collect()
    })
}

/// Where a visible row is drawn, `offset` rows scrolled away.
fn row_rect(area: RECT, row_height: i32, position: usize, offset: usize) -> RECT {
    let top = area.top + (position as i32 - offset as i32) * row_height;
    RECT {
        left: 1,
        top,
        right: area.right - 1,
        bottom: top + row_height - 2,
    }
}

unsafe fn state(hwnd: HWND) -> Option<&'static RefCell<Drawer>> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Drawer>).as_ref()
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CREATE {
        let init = &*(l as *const CREATESTRUCTW);
        let (colors, font) = *(init.lpCreateParams as *const (Colors, HFONT));
        let drawer = Drawer {
            colors,
            font,
            canvas: OnceCell::new(),
            rows: Vec::new(),
            open: HashSet::new(),
            visible: Vec::new(),
            offset: 0,
            selected: 0,
            hover: None,
            truncated: Default::default(),
            tip: null_mut(),
            tab: Tab::Folder,
            other: Page::default(),
            fonts: std::cell::Cell::new((null_mut(), null_mut())),
            hover_tab: None,
        };
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            Box::into_raw(Box::new(RefCell::new(drawer))) as isize,
        );
        return 0;
    }
    if msg == WM_NCDESTROY {
        let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut RefCell<Drawer>;
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
        }
        return DefWindowProcW(hwnd, msg, w, l);
    }
    let Some(model) = state(hwnd) else {
        return DefWindowProcW(hwnd, msg, w, l);
    };
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client);
    // The rows sit under "Your files" and the switch.
    let area = RECT { top: header(dpi), ..client };
    let row_height = 36 * dpi / 96;
    let page = ((area.bottom - area.top) / row_height).max(1) as usize;
    let row_rect = |position: usize, offset: usize| row_rect(area, row_height, position, offset);
    match msg {
        WM_ERASEBKGND => return 1,
        WM_GETDLGCODE => return DLGC_WANTARROWS as isize,
        WM_PAINT => {
            let model = model.borrow();
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let (title_font, label_font) = fonts(&model, dpi);
            let tabs = tab_rects(dc, label_font, dpi, client.right);
            let end = (model.offset + page + 1).min(model.visible.len());
            model.truncated.borrow_mut().clear();
            let focus = GetFocus() == hwnd;
            let painted = model
                .canvas
                .get_or_init(|| Canvas::new().ok())
                .as_ref()
                .is_some_and(|canvas| {
                    canvas
                        .paint(dc, client, model.colors.background, |canvas| {
                            let (_, _, track) = tabs;
                            canvas.pill(track, model.colors.surface, None);
                            for (tab, rect) in [(Tab::Folder, tabs.0), (Tab::Contents, tabs.1)] {
                                if tab == model.tab {
                                    canvas.pill(rect, model.colors.secondary, None);
                                } else if model.hover_tab == Some(tab) {
                                    canvas.pill(rect, crate::platform::mix(model.colors.surface, model.colors.text, 9), None);
                                }
                            }
                            for position in model.offset..end {
                                if position == model.selected || Some(position) == model.hover {
                                    canvas.pill(
                                        row_rect(position, model.offset),
                                        if position == model.selected {
                                            model.colors.secondary
                                        } else {
                                            model.colors.surface
                                        },
                                        (focus && position == model.selected)
                                            .then_some(model.colors.accent),
                                    );
                                }
                            }
                            // GTK's outline guides: a hairline under each
                            // open heading, down the rows it holds.
                            if model.tab == Tab::Contents {
                                let guide = crate::platform::mix(model.colors.background, model.colors.text, 18);
                                let width = (dpi / 96).max(1);
                                for position in model.offset..end {
                                    let row = &model.rows[model.visible[position]];
                                    let rect = row_rect(position, model.offset);
                                    for level in 0..row.depth.min(6) {
                                        let x = (12 + level * 12) * dpi / 96 + 6 * dpi / 96;
                                        canvas.rounded(RECT { left: x, top: rect.top, right: x + width, bottom: rect.bottom }, 0.0, guide, None);
                                    }
                                }
                            }
                            // GTK's chevrons, drawn as the gutter's fold arrows.
                            let scale = dpi as f32 / 96.0;
                            for position in model.offset..end {
                                let index = model.visible[position];
                                let row = &model.rows[index];
                                if !row.folder {
                                    continue;
                                }
                                let rect = row_rect(position, model.offset);
                                let cx = ((12 + row.depth.min(6) * 12) * dpi / 96) as f32 + 6.0 * scale;
                                let cy = (rect.top + rect.bottom) as f32 / 2.0;
                                let ink = if position == model.selected {
                                    model.colors.on_secondary
                                } else {
                                    model.colors.tertiary
                                };
                                canvas.chevron(cx, cy, scale, !model.open.contains(&index), ink);
                            }
                        })
                        .is_ok()
                });
            if !painted {
                let brush = CreateSolidBrush(model.colors.background);
                FillRect(dc, &client, brush);
                DeleteObject(brush);
            }
            SetBkMode(dc, TRANSPARENT as i32);
            let font = SelectObject(dc, title_font);
            SetTextColor(dc, model.colors.text);
            let title = crate::platform::wide(crate::i18n::tr("Your files"));
            let mut place = RECT { left: 9 * dpi / 96, top: 0, right: client.right, bottom: 34 * dpi / 96 };
            DrawTextW(dc, title.as_ptr(), -1, &mut place, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(dc, label_font);
            for (tab, mut rect, name) in [(Tab::Folder, tabs.0, "Folder"), (Tab::Contents, tabs.1, "Contents")] {
                SetTextColor(dc, if tab == model.tab { model.colors.on_secondary } else { model.colors.text });
                let name = crate::platform::wide(crate::i18n::tr(name));
                DrawTextW(dc, name.as_ptr(), -1, &mut rect, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
            }
            SelectObject(dc, model.font);
            // Rows scrolled above the list stay under the header.
            IntersectClipRect(dc, 0, area.top, area.right, area.bottom);
            SetTextColor(dc, model.colors.text);
            SetTextColor(dc, model.colors.text);
            for position in model.offset..end {
                let index = model.visible[position];
                let row = &model.rows[index];
                let mut rect = row_rect(position, model.offset);
                rect.left = (12 + row.depth.min(6) * 12) * dpi / 96;
                rect.right -= 6 * dpi / 96;
                let name = &row.title;
                // Room for the chevron, drawn above; labels line up either way.
                let prefix = if painted { "" } else if !row.folder {
                    "  "
                } else if model.open.contains(&index) {
                    "˅  "
                } else {
                    "›  "
                };
                if painted {
                    rect.left += 20 * dpi / 96;
                }
                let ink = if position == model.selected {
                    model.colors.on_secondary
                } else {
                    model.colors.text
                };
                // DrawTextW reads its text even when told it is empty, and
                // an empty Vec's pointer is dangling: draw only real text.
                let prefix: Vec<u16> = prefix.encode_utf16().collect();
                if !prefix.is_empty() {
                    let mut size = SIZE::default();
                    GetTextExtentPoint32W(dc, prefix.as_ptr(), prefix.len() as i32, &mut size);
                    SetTextColor(
                        dc,
                        if row.folder && position != model.selected {
                            model.colors.tertiary
                        } else {
                            ink
                        },
                    );
                    DrawTextW(
                        dc,
                        prefix.as_ptr(),
                        prefix.len() as i32,
                        &mut rect.clone(),
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );
                    rect.left += size.cx;
                }
                if name.is_empty() {
                    continue;
                }
                let units: Vec<u16> = name.encode_utf16().collect();
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(dc, units.as_ptr(), units.len() as i32, &mut extent);
                if extent.cx > rect.right - rect.left {
                    model
                        .truncated
                        .borrow_mut()
                        .push((position, units.clone(), rect));
                }
                SetTextColor(dc, ink);
                DrawTextW(
                    dc,
                    units.as_ptr(),
                    units.len() as i32,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(dc, font);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let mut model = model.borrow_mut();
            let delta = -((w >> 16) as i16 as i32) / 40;
            model.offset = model
                .offset
                .saturating_add_signed(delta as isize)
                .min(model.visible.len().saturating_sub(page));
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if msg != WM_MOUSEMOVE {
                SetFocus(hwnd);
            }
            let mut model = model.borrow_mut();
            let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
            if y < area.top {
                let dc = GetDC(hwnd);
                let (_, label_font) = fonts(&model, dpi);
                let (folder, contents, _) = tab_rects(dc, label_font, dpi, client.right);
                ReleaseDC(hwnd, dc);
                let point = POINT { x, y };
                let tab = if PtInRect(&folder, point) != 0 {
                    Some(Tab::Folder)
                } else if PtInRect(&contents, point) != 0 {
                    Some(Tab::Contents)
                } else {
                    None
                };
                if msg == WM_MOUSEMOVE {
                    if model.hover_tab == tab && model.hover.is_none() {
                        return 0;
                    }
                    model.hover_tab = tab;
                    model.hover = None;
                    track_leave(hwnd);
                } else if let Some(tab) = tab {
                    if tab == Tab::Folder && model.files().is_empty() {
                        // No folder yet: Folder asks for one.
                        PostMessageW(GetParent(hwnd), crate::platform::WORKSPACE_CHOOSE, 0, 0);
                    }
                    model.switch(tab);
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            if model.hover_tab.take().is_some() {
                InvalidateRect(hwnd, null(), 0);
            }
            let position = model.offset + ((y - area.top).max(0) / row_height) as usize;
            if msg == WM_MOUSEMOVE {
                track_leave(hwnd);
                let hit = (position < model.visible.len()).then_some(position);
                if model.hover == hit {
                    return 0;
                }
                model.hover = hit;
                show_full_name(hwnd, &mut model, hit);
            } else if position < model.visible.len() {
                model.select(position, page);
                let index = model.visible[position];
                if model.tab == Tab::Contents {
                    // The chevron opens a section; the title goes there.
                    let chevron = (12 + model.rows[index].depth.min(6) * 12 + 18) * dpi / 96;
                    if model.rows[index].folder && x < chevron {
                        model.toggle();
                    } else if msg == WM_LBUTTONDOWN {
                        model.activate(hwnd);
                    }
                } else if msg == WM_LBUTTONDBLCLK || model.rows[index].folder {
                    // A folder switches on the first click.
                    if msg != WM_LBUTTONDBLCLK || !model.rows[index].folder {
                        model.activate(hwnd);
                    }
                }
            }
        }
        WM_KEYDOWN if crate::platform::modifiers() == crate::editor::Modifiers::Plain && matches!(w, 0x25 | 0x27) => {
            // Left and Right open, close and climb folders, as tree views.
            let mut model = model.borrow_mut();
            let rows: Vec<(i32, bool, bool)> = model
                .visible
                .iter()
                .map(|&index| (model.rows[index].depth, model.rows[index].folder, model.open.contains(&index)))
                .collect();
            let selected = model.selected;
            match crate::access::tree_arrow(&rows, selected, w == 0x27) {
                crate::access::TreeStep::Expand | crate::access::TreeStep::Collapse => model.toggle(),
                crate::access::TreeStep::Move(position) => model.select(position, page),
                crate::access::TreeStep::Stay => {}
            }
        }
        WM_KEYDOWN if crate::platform::modifiers() == crate::editor::Modifiers::Plain && matches!(w, 0x0d | 0x20 | 0x24 | 0x23 | 0x26 | 0x28) => {
            let mut model = model.borrow_mut();
            let position = match w {
                0x0d | 0x20 => {
                    model.activate(hwnd);
                    model.selected
                }
                0x24 => 0,
                0x23 => model.visible.len().saturating_sub(1),
                0x26 => model.selected.saturating_sub(1),
                _ => model.selected + 1,
            };
            model.select(position, page);
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            let mut model = model.borrow_mut();
            model.hover_tab = None;
            model.hover = None;
            show_full_name(hwnd, &mut model, None);
        }
        WM_SETFOCUS | WM_KILLFOCUS | WM_SIZE => {}
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    InvalidateRect(hwnd, null(), 0);
    0
}

unsafe fn track_leave(hwnd: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    let mut track = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut track);
}

/// "Your files" and the switch's labels, made from the drawer's font.
unsafe fn fonts(model: &Drawer, dpi: i32) -> (HFONT, HFONT) {
    let (title, label) = model.fonts.get();
    if !title.is_null() {
        return (title, label);
    }
    let mut base = LOGFONTW::default();
    GetObjectW(model.font, std::mem::size_of::<LOGFONTW>() as i32, (&mut base as *mut LOGFONTW).cast());
    let make = |px: i32| {
        let mut font = base;
        font.lfHeight = -px * dpi / 96;
        font.lfWeight = 650;
        CreateFontIndirectW(&font)
    };
    let made = (make(19), make(15));
    model.fonts.set(made);
    made
}

/// Folder, Contents and the track around them: GTK's mode switcher, 4 px
/// inside a 48 px pill, each label padded 19 px a side.
/// GTK's two-way switch: a track across the sidebar's width (as wide as
/// both labels need, if more), split into two equal pills.
unsafe fn tab_rects(dc: HDC, font: HFONT, dpi: i32, width: i32) -> (RECT, RECT, RECT) {
    let previous = SelectObject(dc, font);
    let need = |text: &str| {
        let text = crate::platform::wide(crate::i18n::tr(text));
        let mut size = SIZE::default();
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
        size.cx + 28 * dpi / 96
    };
    let half = need("Folder").max(need("Contents"));
    SelectObject(dc, previous);
    let (left, top, pad) = (4 * dpi / 96, 40 * dpi / 96, 4 * dpi / 96);
    let height = 48 * dpi / 96;
    let inner = (width - 2 * left - 2 * pad).max(2 * half);
    let track = RECT { left, top, right: left + inner + pad * 2, bottom: top + height };
    let first = RECT { left: left + pad, top: top + pad, right: left + pad + inner / 2, bottom: top + height - pad };
    let second = RECT { left: first.right, right: left + pad + inner, ..first };
    (first, second, track)
}

/// A tooltip with the full name, only over a name drawn cut short.
unsafe fn show_full_name(hwnd: HWND, model: &mut Drawer, hover: Option<usize>) {
    use windows_sys::Win32::UI::Controls::*;
    let mut tip = model.tip;
    if tip.is_null() {
        tip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
            0,
            0,
            0,
            0,
            hwnd,
            null_mut(),
            null_mut(),
            null(),
        );
        if tip.is_null() {
            return;
        }
        let mut tool = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_TRACK | TTF_ABSOLUTE,
            hwnd,
            ..Default::default()
        };
        SendMessageW(
            tip,
            TTM_ADDTOOLW,
            0,
            (&mut tool as *mut TTTOOLINFOW) as isize,
        );
        SendMessageW(tip, WM_SETFONT, model.font as usize, 0);
        model.tip = tip;
    }
    let mut tool = TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_TRACK | TTF_ABSOLUTE,
        hwnd,
        ..Default::default()
    };
    let found = hover.and_then(|position| {
        model
            .truncated
            .borrow()
            .iter()
            .find(|(row, _, _)| *row == position)
            .map(|(_, name, rect)| (name.clone(), *rect))
    });
    let Some((mut name, rect)) = found else {
        SendMessageW(
            tip,
            TTM_TRACKACTIVATE,
            0,
            (&mut tool as *mut TTTOOLINFOW) as isize,
        );
        return;
    };
    name.push(0);
    tool.lpszText = name.as_mut_ptr();
    SendMessageW(
        tip,
        TTM_UPDATETIPTEXTW,
        0,
        (&mut tool as *mut TTTOOLINFOW) as isize,
    );
    let mut point = POINT {
        x: rect.left,
        y: rect.bottom,
    };
    ClientToScreen(hwnd, &mut point);
    SendMessageW(
        tip,
        TTM_TRACKPOSITION,
        0,
        ((point.y as isize & 0xffff) << 16) | (point.x as isize & 0xffff),
    );
    SendMessageW(
        tip,
        TTM_TRACKACTIVATE,
        1,
        (&mut tool as *mut TTTOOLINFOW) as isize,
    );
}
