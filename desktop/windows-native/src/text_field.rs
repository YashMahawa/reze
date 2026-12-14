//! A drawn single-line text field, as GTK's entry: no stock EDIT control.
//!
//! The window class speaks the EDIT messages Reze's dialogs already use
//! (WM_SETTEXT/WM_GETTEXT, EM_SETSEL/EM_GETSEL, EM_LIMITTEXT, the cue
//! banner, EM_REPLACESEL, WM_CUT/COPY/PASTE/CLEAR, EM_UNDO) and sends the
//! same EN_CHANGE/EN_SETFOCUS/EN_KILLFOCUS notifications, so a call site
//! swaps the class name and keeps its logic. The parent keeps drawing the
//! rounded well and its accent focus ring around the field; the field draws
//! its own text, placeholder, selection and caret in the well's colours,
//! which it asks the parent for with WM_CTLCOLOREDIT, as EDIT does.
//!
//! The editing model below is plain Rust and tested on every host.

/// The text, the selection and one level of undo, as EDIT keeps them.
#[derive(Default, Clone)]
pub struct Model {
    pub text: Vec<u16>,
    /// Where the selection started; `caret` is its moving end.
    pub anchor: usize,
    pub caret: usize,
    pub limit: usize,
    undo: Option<(Vec<u16>, usize, usize)>,
    /// Whether the last edit was typing, so a run of typing undoes at once.
    typing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Mark,
}

fn class(unit: u16) -> Class {
    match char::from_u32(u32::from(unit)) {
        Some(c) if c.is_whitespace() => Class::Space,
        Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
        // Surrogates (emoji, rare scripts) count as word characters.
        None => Class::Word,
        Some(_) => Class::Mark,
    }
}

fn is_low_surrogate(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

impl Model {
    pub fn new() -> Self {
        Self { limit: usize::MAX, ..Self::default() }
    }

    pub fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.caret), self.anchor.max(self.caret))
    }

    pub fn selected(&self) -> &[u16] {
        let (start, end) = self.selection();
        &self.text[start..end]
    }

    pub fn set_text(&mut self, text: &[u16]) {
        self.text = text[..text.len().min(self.limit)].to_vec();
        self.anchor = 0;
        self.caret = 0;
        self.undo = None;
        self.typing = false;
    }

    /// EM_SETSEL: -1 as the start drops the selection; -1 as the end means
    /// the end of the text.
    pub fn set_selection(&mut self, start: isize, end: isize) {
        let len = self.text.len();
        if start < 0 {
            self.anchor = self.caret;
            return;
        }
        let clamp = |value: isize| if value < 0 { len } else { (value as usize).min(len) };
        self.anchor = self.snap(clamp(start));
        self.caret = self.snap(clamp(end));
        self.typing = false;
    }

    /// Never leave an index between the halves of a surrogate pair.
    fn snap(&self, index: usize) -> usize {
        if index > 0 && index < self.text.len() && is_low_surrogate(self.text[index]) {
            index - 1
        } else {
            index
        }
    }

    fn previous(&self, index: usize) -> usize {
        let step = if index >= 2 && is_low_surrogate(self.text[index - 1]) { 2 } else { 1 };
        index.saturating_sub(step)
    }

    fn next(&self, index: usize) -> usize {
        let step = if index + 1 < self.text.len() && is_low_surrogate(self.text[index + 1]) { 2 } else { 1 };
        (index + step).min(self.text.len())
    }

    /// Ctrl+Left: back over spaces, then over one run of a kind.
    pub fn word_start(&self, from: usize) -> usize {
        let mut index = from;
        while index > 0 && class(self.text[index - 1]) == Class::Space {
            index -= 1;
        }
        if index > 0 {
            let kind = class(self.text[index - 1]);
            while index > 0 && class(self.text[index - 1]) == kind {
                index -= 1;
            }
        }
        index
    }

    /// Ctrl+Right: over one run of a kind, then the spaces after it.
    pub fn word_end(&self, from: usize) -> usize {
        let len = self.text.len();
        let mut index = from;
        if index < len {
            let kind = class(self.text[index]);
            if kind != Class::Space {
                while index < len && class(self.text[index]) == kind {
                    index += 1;
                }
            }
        }
        while index < len && class(self.text[index]) == Class::Space {
            index += 1;
        }
        index
    }

    /// The word (or run of spaces or marks) around `index`, for a double-click.
    pub fn word_at(&self, index: usize) -> (usize, usize) {
        let len = self.text.len();
        if len == 0 {
            return (0, 0);
        }
        let at = index.min(len - 1);
        let kind = class(self.text[at]);
        let (mut start, mut end) = (at, at + 1);
        while start > 0 && class(self.text[start - 1]) == kind {
            start -= 1;
        }
        while end < len && class(self.text[end]) == kind {
            end += 1;
        }
        (start, end)
    }

    /// Move the caret, extending the selection or collapsing it.
    pub fn move_to(&mut self, index: usize, extend: bool) {
        self.caret = self.snap(index.min(self.text.len()));
        if !extend {
            self.anchor = self.caret;
        }
        self.typing = false;
    }

    pub fn left(&mut self, word: bool, extend: bool) {
        let (start, end) = self.selection();
        let target = if !extend && !word && start != end {
            start
        } else if word {
            self.word_start(self.caret)
        } else {
            self.previous(self.caret)
        };
        self.move_to(target, extend);
    }

    pub fn right(&mut self, word: bool, extend: bool) {
        let (start, end) = self.selection();
        let target = if !extend && !word && start != end {
            end
        } else if word {
            self.word_end(self.caret)
        } else {
            self.next(self.caret)
        };
        self.move_to(target, extend);
    }

    fn remember(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.undo = Some((self.text.clone(), self.anchor, self.caret));
        }
        self.typing = typing;
    }

    /// Replace the selection with `with` (clipped to the limit). Whether
    /// anything changed.
    pub fn replace(&mut self, with: &[u16], typing: bool) -> bool {
        let (start, end) = self.selection();
        let room = self.limit.saturating_sub(self.text.len() - (end - start));
        let clipped = with.len() > room;
        let mut with = &with[..with.len().min(room)];
        // Don't split a surrogate pair at the limit.
        if clipped && with.last().is_some_and(|unit| (0xD800..0xDC00).contains(unit)) {
            with = &with[..with.len() - 1];
        }
        if start == end && with.is_empty() {
            return false;
        }
        self.remember(typing);
        self.text.splice(start..end, with.iter().copied());
        self.caret = start + with.len();
        self.anchor = self.caret;
        true
    }

    /// Backspace (or Ctrl+Backspace): the selection, else what is before.
    pub fn backspace(&mut self, word: bool) -> bool {
        let (start, end) = self.selection();
        if start == end {
            if self.caret == 0 {
                return false;
            }
            self.anchor = if word { self.word_start(self.caret) } else { self.previous(self.caret) };
        }
        self.replace(&[], false)
    }

    /// Delete (or Ctrl+Delete): the selection, else what follows.
    pub fn delete(&mut self, word: bool) -> bool {
        let (start, end) = self.selection();
        if start == end {
            if self.caret >= self.text.len() {
                return false;
            }
            self.anchor = if word { self.word_end(self.caret) } else { self.next(self.caret) };
        }
        self.replace(&[], false)
    }

    /// EM_UNDO: swap with the remembered text, so a second undo redoes.
    pub fn undo(&mut self) -> bool {
        let Some((text, anchor, caret)) = self.undo.take() else {
            return false;
        };
        self.undo = Some((std::mem::replace(&mut self.text, text), self.anchor, self.caret));
        self.anchor = anchor.min(self.text.len());
        self.caret = caret.min(self.text.len());
        self.typing = false;
        true
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }
}

/// Pasted text on one line, as a single-line EDIT takes it: line breaks
/// become spaces and a trailing break is dropped.
pub fn single_line(text: &str) -> Vec<u16> {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let mut out = String::with_capacity(trimmed.len());
    let mut last_break = false;
    for c in trimmed.chars() {
        if c == '\r' || c == '\n' {
            if !last_break {
                out.push(' ');
            }
            last_break = true;
        } else {
            out.push(if c == '\t' { ' ' } else { c });
            last_break = false;
        }
    }
    out.encode_utf16().collect()
}

#[cfg(windows)]
pub use win::{accent_for, accent_message, class_name};

#[cfg(windows)]
mod win {
    use super::Model;
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::*,
        UI::{
            Controls::{EM_GETSEL, EM_LIMITTEXT, EM_REPLACESEL, EM_SETSEL, EM_UNDO},
            HiDpi::GetDpiForWindow,
            Input::{
                Ime::{ImmGetContext, ImmReleaseContext, ImmSetCompositionFontW, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM},
                KeyboardAndMouse::{GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_MENU, VK_SHIFT},
            },
            WindowsAndMessaging::*,
        },
    };

    const EM_SETCUEBANNER: u32 = 0x1501;
    const EM_SETLIMITTEXT: u32 = EM_LIMITTEXT;
    const EM_CANUNDO: u32 = 0x00C6;
    const EM_EMPTYUNDOBUFFER: u32 = 0x00CD;
    const OBJID_CLIENT: i32 = -4;

    struct Field {
        model: Model,
        cue: Vec<u16>,
        font: HFONT,
        /// How far the text is scrolled left, in pixels.
        scroll: i32,
        focused: bool,
        dragging: bool,
    }

    /// The parent answers this registered message with its accent colour
    /// (0x00BBGGRR) plus 1 << 32, for the selection tint; without an
    /// answer the selection is a neutral tint of the text.
    pub fn accent_message() -> u32 {
        static MESSAGE: AtomicU32 = AtomicU32::new(0);
        let known = MESSAGE.load(Ordering::Relaxed);
        if known != 0 {
            return known;
        }
        let message = unsafe { RegisterWindowMessageW(windows_sys::w!("RezeFieldAccent")) };
        MESSAGE.store(message, Ordering::Relaxed);
        message
    }

    /// The accent `window` (or, for a dialog that has none, its owner)
    /// answers `accent_message` with.
    pub unsafe fn accent_for(window: HWND) -> Option<u32> {
        [window, GetWindow(window, GW_OWNER)].into_iter().filter(|hwnd| !hwnd.is_null()).find_map(|hwnd| {
            let answer = SendMessageW(hwnd, accent_message(), 0, 0) as i64;
            (answer >> 32 == 1).then_some((answer & 0xFF_FFFF) as u32)
        })
    }

    /// The window class, registered on first use.
    pub fn class_name() -> *const u16 {
        static REGISTERED: std::sync::Once = std::sync::Once::new();
        let name = windows_sys::w!("RezeField");
        REGISTERED.call_once(|| unsafe {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc),
                hInstance: windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_IBEAM),
                lpszClassName: name,
                ..std::mem::zeroed()
            };
            RegisterClassExW(&class);
        });
        name
    }

    unsafe fn field<'a>(hwnd: HWND) -> Option<&'a RefCell<Field>> {
        (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Field>).as_ref()
    }

    unsafe fn notify(hwnd: HWND, code: u32) {
        let id = GetDlgCtrlID(hwnd) as usize & 0xffff;
        SendMessageW(GetParent(hwnd), WM_COMMAND, id | ((code as usize) << 16), hwnd as LPARAM);
    }

    fn password(hwnd: HWND) -> bool {
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & ES_PASSWORD as u32 != 0 }
    }

    /// What the field shows: the text, or a dot per character for a password.
    fn shown(hwnd: HWND, text: &[u16]) -> Vec<u16> {
        if password(hwnd) {
            let count = text.iter().filter(|unit| !super::is_low_surrogate(**unit)).count();
            vec![0x25CF; count]
        } else {
            text.to_vec()
        }
    }

    /// Map a text index to the shown string's index (passwords show one
    /// dot per character, pairs included).
    fn shown_index(hwnd: HWND, text: &[u16], index: usize) -> usize {
        if password(hwnd) {
            text[..index].iter().filter(|unit| !super::is_low_surrogate(**unit)).count()
        } else {
            index
        }
    }

    /// The x of each boundary of the shown text, 0 first.
    unsafe fn offsets(dc: HDC, shown: &[u16]) -> Vec<i32> {
        let mut out = vec![0; shown.len() + 1];
        if !shown.is_empty() {
            let mut size = SIZE::default();
            GetTextExtentExPointW(dc, shown.as_ptr(), shown.len() as i32, i32::MAX, null_mut(), out[1..].as_mut_ptr(), &mut size);
        }
        out
    }

    /// The caret's x within the text (unscrolled), and the line height.
    unsafe fn measure(hwnd: HWND, state: &Field) -> (i32, i32, Vec<i32>) {
        let dc = GetDC(hwnd);
        let previous = SelectObject(dc, state.font);
        let shown = shown(hwnd, &state.model.text);
        let offsets = offsets(dc, &shown);
        let mut metrics: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut metrics);
        SelectObject(dc, previous);
        ReleaseDC(hwnd, dc);
        let caret = offsets[shown_index(hwnd, &state.model.text, state.model.caret)];
        (caret, metrics.tmHeight, offsets)
    }

    fn caret_width(hwnd: HWND) -> i32 {
        (unsafe { GetDpiForWindow(hwnd) }.max(96) as i32 * 3 / 2 + 48) / 96
    }

    /// Scroll so the caret shows, move the system caret (which screen
    /// readers and magnifiers follow) and the IME window, and repaint only
    /// this field.
    unsafe fn refresh(hwnd: HWND, state: &mut Field) {
        let (caret, height, offsets) = measure(hwnd, state);
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let width = (client.right - caret_width(hwnd)).max(1);
        let total = *offsets.last().unwrap_or(&0);
        if caret - state.scroll > width {
            state.scroll = caret - width;
        } else if caret < state.scroll {
            state.scroll = caret;
        }
        // Don't leave blank room at the right after deleting.
        state.scroll = state.scroll.min((total - width).max(0)).max(0);
        if state.focused {
            let top = (client.bottom - height) / 2;
            SetCaretPos(caret - state.scroll, top);
            let ime = ImmGetContext(hwnd);
            if !ime.is_null() {
                let form = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT { x: caret - state.scroll, y: top },
                    rcArea: RECT::default(),
                };
                ImmSetCompositionWindow(ime, &form);
                ImmReleaseContext(hwnd, ime);
            }
        }
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe fn index_at(hwnd: HWND, state: &Field, x: i32) -> usize {
        let (_, _, offsets) = measure(hwnd, state);
        let x = x + state.scroll;
        let mut best = 0;
        for (i, pair) in offsets.windows(2).enumerate() {
            if x >= (pair[0] + pair[1]) / 2 {
                best = i + 1;
            }
        }
        if password(hwnd) {
            // Back from dots to text units.
            let text = &state.model.text;
            let mut seen = 0;
            for (i, unit) in text.iter().enumerate() {
                if seen == best {
                    return i;
                }
                if !super::is_low_surrogate(*unit) {
                    seen += 1;
                }
            }
            return text.len();
        }
        best
    }

    fn mix(a: u32, b: u32, percent: u32) -> u32 {
        let channel = |shift: u32| (((a >> shift) & 255) * (100 - percent) + ((b >> shift) & 255) * percent + 50) / 100;
        channel(0) | (channel(8) << 8) | (channel(16) << 16)
    }

    unsafe fn paint(hwnd: HWND, state: &Field) {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let (w, h) = (client.right.max(1), client.bottom.max(1));
        // Off-screen first: one blit, no flicker while typing.
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old_bitmap = SelectObject(dc, bitmap);
        let old_font = SelectObject(dc, state.font);
        // The parent picks the well's fill and the ink, as for EDIT.
        SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT));
        SetBkColor(dc, GetSysColor(COLOR_WINDOW));
        let brush = SendMessageW(GetParent(hwnd), WM_CTLCOLOREDIT, dc as WPARAM, hwnd as LPARAM) as HBRUSH;
        let ink = GetTextColor(dc);
        let fill = GetBkColor(dc);
        if brush.is_null() {
            let own = CreateSolidBrush(fill);
            FillRect(dc, &client, own);
            DeleteObject(own);
        } else {
            FillRect(dc, &client, brush);
        }
        SetBkMode(dc, TRANSPARENT as i32);
        let mut metrics: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut metrics);
        let top = (h - metrics.tmHeight) / 2;
        let text = &state.model.text;
        if text.is_empty() {
            if !state.cue.is_empty() {
                // GTK keeps the placeholder while the field is focused.
                SetTextColor(dc, mix(ink, fill, 45));
                ExtTextOutW(dc, 0, top, ETO_CLIPPED, &client, state.cue.as_ptr(), state.cue.len() as u32, null());
            }
        } else {
            let shown = shown(hwnd, text);
            let offsets = offsets(dc, &shown);
            let (start, end) = state.model.selection();
            if start != end && state.focused {
                let tint = match accent_for(GetParent(hwnd)) {
                    Some(accent) => mix(fill, accent, 32),
                    None => mix(fill, ink, 20),
                };
                let band = CreateSolidBrush(tint);
                let (a, b) = (shown_index(hwnd, text, start), shown_index(hwnd, text, end));
                let rect = RECT {
                    left: offsets[a] - state.scroll,
                    top: top - 1,
                    right: offsets[b] - state.scroll,
                    bottom: top + metrics.tmHeight + 1,
                };
                FillRect(dc, &rect, band);
                DeleteObject(band);
            }
            SetTextColor(dc, ink);
            ExtTextOutW(dc, -state.scroll, top, ETO_CLIPPED, &client, shown.as_ptr(), shown.len() as u32, null());
        }
        BitBlt(screen, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }

    unsafe fn copy(hwnd: HWND, state: &Field) {
        if password(hwnd) || state.model.selected().is_empty() {
            return;
        }
        let text = String::from_utf16_lossy(state.model.selected());
        crate::clipboard::write_text(hwnd, &text);
    }

    unsafe fn paste(hwnd: HWND, state: &mut Field) -> bool {
        let text = crate::clipboard::read(hwnd).and_then(|clip| clip.text).unwrap_or_default();
        !text.is_empty() && state.model.replace(&super::single_line(&text), false)
    }

    /// After an edit: scroll, repaint and tell the parent, as EDIT does.
    unsafe fn changed(hwnd: HWND, cell: &RefCell<Field>, did: bool) {
        refresh(hwnd, &mut cell.borrow_mut());
        if did {
            windows_sys::Win32::UI::Accessibility::NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, hwnd, OBJID_CLIENT, CHILDID_SELF as i32);
            notify(hwnd, EN_CHANGE);
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_NCCREATE {
            let create = &*(l as *const CREATESTRUCTW);
            let mut model = Model::new();
            if !create.lpszName.is_null() {
                let len = (0..).take_while(|&i| *create.lpszName.add(i) != 0).count();
                model.set_text(std::slice::from_raw_parts(create.lpszName, len));
            }
            let state = Box::new(RefCell::new(Field {
                model,
                cue: Vec::new(),
                font: GetStockObject(DEFAULT_GUI_FONT) as HFONT,
                scroll: 0,
                focused: false,
                dragging: false,
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            return DefWindowProcW(hwnd, message, w, l);
        }
        if message == WM_NCDESTROY {
            let raw = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut RefCell<Field>;
            if !raw.is_null() {
                drop(Box::from_raw(raw));
            }
            return DefWindowProcW(hwnd, message, w, l);
        }
        let Some(cell) = field(hwnd) else {
            return DefWindowProcW(hwnd, message, w, l);
        };
        let ctrl = || GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0;
        let shift = || GetKeyState(VK_SHIFT as i32) < 0;
        match message {
            WM_SETTEXT => {
                let text = l as *const u16;
                let len = if text.is_null() { 0 } else { (0..).take_while(|&i| *text.add(i) != 0).count() };
                let units = if text.is_null() { &[][..] } else { std::slice::from_raw_parts(text, len) };
                {
                    let mut state = cell.borrow_mut();
                    state.model.set_text(units);
                    state.scroll = 0;
                }
                changed(hwnd, cell, true);
                1
            }
            WM_GETTEXT => {
                let state = cell.borrow();
                let room = w;
                if room == 0 || l == 0 {
                    return 0;
                }
                let count = state.model.text.len().min(room - 1);
                let out = l as *mut u16;
                std::ptr::copy_nonoverlapping(state.model.text.as_ptr(), out, count);
                *out.add(count) = 0;
                count as LRESULT
            }
            WM_GETTEXTLENGTH => cell.borrow().model.text.len() as LRESULT,
            WM_SETFONT => {
                let mut state = cell.borrow_mut();
                state.font = w as HFONT;
                if state.focused {
                    // A new size (DPI, interface size): a caret to match.
                    let (_, height, _) = measure(hwnd, &state);
                    DestroyCaret();
                    CreateCaret(hwnd, null_mut(), caret_width(hwnd), height);
                    ShowCaret(hwnd);
                }
                refresh(hwnd, &mut state);
                0
            }
            WM_GETFONT => cell.borrow().font as LRESULT,
            EM_SETCUEBANNER => {
                let text = l as *const u16;
                let cue = if text.is_null() {
                    Vec::new()
                } else {
                    let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                    std::slice::from_raw_parts(text, len).to_vec()
                };
                cell.borrow_mut().cue = cue;
                InvalidateRect(hwnd, null(), 0);
                1
            }
            EM_SETLIMITTEXT => {
                cell.borrow_mut().model.limit = if w == 0 { usize::MAX } else { w };
                0
            }
            EM_SETSEL => {
                cell.borrow_mut().model.set_selection(w as isize, l);
                refresh(hwnd, &mut cell.borrow_mut());
                0
            }
            EM_GETSEL => {
                let (start, end) = cell.borrow().model.selection();
                if w != 0 {
                    *(w as *mut u32) = start as u32;
                }
                if l != 0 {
                    *(l as *mut u32) = end as u32;
                }
                ((start.min(0xffff)) | (end.min(0xffff) << 16)) as LRESULT
            }
            EM_REPLACESEL => {
                let text = l as *const u16;
                let units = if text.is_null() {
                    Vec::new()
                } else {
                    let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                    std::slice::from_raw_parts(text, len).to_vec()
                };
                let did = cell.borrow_mut().model.replace(&units, false);
                changed(hwnd, cell, did);
                0
            }
            EM_UNDO | WM_UNDO => {
                let did = cell.borrow_mut().model.undo();
                changed(hwnd, cell, did);
                LRESULT::from(did)
            }
            EM_CANUNDO => LRESULT::from(cell.borrow().model.can_undo()),
            EM_EMPTYUNDOBUFFER => {
                cell.borrow_mut().model.undo = None;
                0
            }
            WM_COPY => {
                copy(hwnd, &cell.borrow());
                0
            }
            WM_CUT => {
                if password(hwnd) {
                    return 0;
                }
                copy(hwnd, &cell.borrow());
                let did = cell.borrow_mut().model.replace(&[], false);
                changed(hwnd, cell, did);
                0
            }
            WM_CLEAR => {
                let did = cell.borrow_mut().model.replace(&[], false);
                changed(hwnd, cell, did);
                0
            }
            WM_PASTE => {
                let did = paste(hwnd, &mut cell.borrow_mut());
                changed(hwnd, cell, did);
                0
            }
            // GTK's entry menu, drawn as Reze's other menus (no stock one).
            WM_CONTEXTMENU => {
                let Some(colors) = crate::notice::COLORS.lock().ok().and_then(|colors| *colors) else { return 0 };
                if GetFocus() != hwnd {
                    SetFocus(hwnd);
                }
                let mut point = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
                if l == -1 {
                    // From the keyboard (Shift+F10, the menu key): under the field.
                    let mut rect = RECT::default();
                    GetWindowRect(hwnd, &mut rect);
                    point = POINT { x: rect.left, y: rect.bottom };
                }
                let (has_selection, has_text, can_undo) = {
                    let state = cell.borrow();
                    (!state.model.selected().is_empty(), !state.model.text.is_empty(), state.model.can_undo())
                };
                let secret = password(hwnd);
                let pasteable = windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable(13) != 0;
                let tr = crate::i18n::tr;
                let items = [
                    crate::menu::Item::new(1, tr("Undo")).shortcut("Ctrl+Z").enabled(can_undo),
                    crate::menu::Item::new(2, tr("Cut")).shortcut("Ctrl+X").enabled(has_selection && !secret).group(),
                    crate::menu::Item::new(3, tr("Copy")).shortcut("Ctrl+C").enabled(has_selection && !secret),
                    crate::menu::Item::new(4, tr("Paste")).shortcut("Ctrl+V").enabled(pasteable),
                    crate::menu::Item::new(5, tr("Delete")).enabled(has_selection),
                    crate::menu::Item::new(6, tr("Select all")).shortcut("Ctrl+A").enabled(has_text).group(),
                ];
                let anchor = RECT { left: point.x, top: point.y, right: point.x, bottom: point.y };
                let style = crate::menu::Style { background: colors.background, selected: colors.button, ink: colors.text, font: colors.font as HFONT };
                let message = match crate::menu::show(hwnd, anchor, &items, style) {
                    1 => EM_UNDO,
                    2 => WM_CUT,
                    3 => WM_COPY,
                    4 => WM_PASTE,
                    5 => WM_CLEAR,
                    6 => {
                        SendMessageW(hwnd, EM_SETSEL, 0, -1);
                        return 0;
                    }
                    _ => return 0,
                };
                SendMessageW(hwnd, message, 0, 0);
                0
            }
            // As EDIT: chars and arrows come here; Tab, Enter and Escape go
            // to the dialog (its default button, Cancel, focus order).
            WM_GETDLGCODE => (DLGC_WANTCHARS | DLGC_HASSETSEL | DLGC_WANTARROWS) as LRESULT,
            WM_SETFOCUS => {
                {
                    let mut state = cell.borrow_mut();
                    state.focused = true;
                    let (_, height, _) = measure(hwnd, &state);
                    CreateCaret(hwnd, null_mut(), caret_width(hwnd), height);
                    ShowCaret(hwnd);
                    let ime = ImmGetContext(hwnd);
                    if !ime.is_null() {
                        let mut log: LOGFONTW = std::mem::zeroed();
                        GetObjectW(state.font, std::mem::size_of::<LOGFONTW>() as i32, (&mut log as *mut LOGFONTW).cast());
                        ImmSetCompositionFontW(ime, &log);
                        ImmReleaseContext(hwnd, ime);
                    }
                }
                refresh(hwnd, &mut cell.borrow_mut());
                notify(hwnd, EN_SETFOCUS);
                0
            }
            WM_KILLFOCUS => {
                {
                    let mut state = cell.borrow_mut();
                    state.focused = false;
                    state.dragging = false;
                }
                DestroyCaret();
                InvalidateRect(hwnd, null(), 0);
                notify(hwnd, EN_KILLFOCUS);
                0
            }
            WM_KEYDOWN => {
                let key = w as u16;
                let (ctrl, shift) = (ctrl(), shift());
                let did = {
                    let mut state = cell.borrow_mut();
                    let model = &mut state.model;
                    match key {
                        0x25 => {
                            model.left(ctrl, shift);
                            Some(false)
                        }
                        0x27 => {
                            model.right(ctrl, shift);
                            Some(false)
                        }
                        0x24 => {
                            model.move_to(0, shift);
                            Some(false)
                        }
                        0x23 => {
                            let end = model.text.len();
                            model.move_to(end, shift);
                            Some(false)
                        }
                        0x08 => Some(model.backspace(ctrl)),
                        0x2E if shift && !ctrl => None, // Shift+Delete: cut, below
                        0x2E => Some(model.delete(ctrl)),
                        0x41 if ctrl => {
                            model.set_selection(0, -1);
                            Some(false)
                        }
                        _ => None,
                    }
                };
                if let Some(did) = did {
                    changed(hwnd, cell, did);
                    return 0;
                }
                let command = match key {
                    0x43 if ctrl => WM_COPY,
                    0x2D if ctrl => WM_COPY,
                    0x58 if ctrl => WM_CUT,
                    0x2E if shift => WM_CUT,
                    0x56 if ctrl => WM_PASTE,
                    0x2D if shift => WM_PASTE,
                    0x5A if ctrl => WM_UNDO,
                    _ => return DefWindowProcW(hwnd, message, w, l),
                };
                SendMessageW(hwnd, command, 0, 0);
                0
            }
            WM_CHAR => {
                let unit = w as u16;
                // Control characters (Backspace, Enter, Tab, Escape, Ctrl+
                // letters) are handled as keys or left to the dialog.
                if unit < 0x20 || unit == 0x7F {
                    return 0;
                }
                let did = cell.borrow_mut().model.replace(&[unit], true);
                changed(hwnd, cell, did);
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if GetFocus() != hwnd {
                    SetFocus(hwnd);
                }
                let x = (l & 0xffff) as i16 as i32;
                {
                    let mut state = cell.borrow_mut();
                    let at = index_at(hwnd, &state, x);
                    if message == WM_LBUTTONDBLCLK && !password(hwnd) {
                        let (start, end) = state.model.word_at(at);
                        state.model.anchor = start;
                        state.model.caret = end;
                    } else {
                        state.model.move_to(at, shift());
                        state.dragging = true;
                        SetCapture(hwnd);
                    }
                }
                refresh(hwnd, &mut cell.borrow_mut());
                0
            }
            WM_MOUSEMOVE => {
                let mut state = cell.borrow_mut();
                if state.dragging {
                    let x = (l & 0xffff) as i16 as i32;
                    let at = index_at(hwnd, &state, x);
                    state.model.move_to(at, true);
                    refresh(hwnd, &mut state);
                }
                0
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let was = std::mem::replace(&mut cell.borrow_mut().dragging, false);
                if was && message == WM_LBUTTONUP {
                    ReleaseCapture();
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                paint(hwnd, &cell.borrow());
                0
            }
            WM_SIZE => {
                refresh(hwnd, &mut cell.borrow_mut());
                0
            }
            WM_ENABLE => {
                InvalidateRect(hwnd, null(), 0);
                0
            }
            // Screen readers get the standard edit object: it reads the
            // text, selection and password style through the EDIT messages
            // above.
            WM_GETOBJECT if l as i32 == OBJID_CLIENT => {
                use windows_sys::Win32::UI::Accessibility::{CreateStdAccessibleProxyW, LresultFromObject};
                const IID_IACCESSIBLE: windows_sys::core::GUID =
                    windows_sys::core::GUID::from_u128(0x618736e0_3c3d_11cf_810c_00aa00389b71);
                let mut proxy: *mut core::ffi::c_void = null_mut();
                if CreateStdAccessibleProxyW(hwnd, windows_sys::w!("EDIT"), OBJID_CLIENT, &IID_IACCESSIBLE, &mut proxy) >= 0
                    && !proxy.is_null()
                {
                    let result = LresultFromObject(&IID_IACCESSIBLE, w, proxy);
                    // LresultFromObject holds its own reference.
                    drop(<windows::core::IUnknown as windows::core::Interface>::from_raw(proxy));
                    return result;
                }
                DefWindowProcW(hwnd, message, w, l)
            }
            _ => DefWindowProcW(hwnd, message, w, l),
        }
    }

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(text: &str) -> Model {
        let mut model = Model::new();
        model.set_text(&text.encode_utf16().collect::<Vec<_>>());
        model
    }

    fn text(model: &Model) -> String {
        String::from_utf16_lossy(&model.text)
    }

    #[test]
    fn typing_then_one_undo_takes_the_whole_run() {
        let mut m = model("");
        for c in "abc".encode_utf16() {
            m.replace(&[c], true);
        }
        assert_eq!(text(&m), "abc");
        assert!(m.undo());
        assert_eq!(text(&m), "");
        // A second undo redoes, as EDIT.
        assert!(m.undo());
        assert_eq!(text(&m), "abc");
    }

    #[test]
    fn select_all_then_type_replaces() {
        let mut m = model("#FF0000");
        m.set_selection(0, -1);
        assert_eq!(m.selection(), (0, 7));
        m.replace(&['x' as u16], true);
        assert_eq!(text(&m), "x");
        assert_eq!(m.caret, 1);
    }

    #[test]
    fn limit_clips_typing_and_paste() {
        let mut m = model("");
        m.limit = 7;
        m.replace(&single_line("#12345678\n"), false);
        assert_eq!(text(&m), "#123456");
        assert!(!m.replace(&['9' as u16], true));
    }

    #[test]
    fn word_moves_and_deletes() {
        let mut m = model("numpy == 2.1 now");
        m.move_to(m.text.len(), false);
        m.left(true, false);
        assert_eq!(m.caret, 13);
        assert!(m.backspace(true));
        assert_eq!(text(&m), "numpy == 2.now");
        m.move_to(0, false);
        m.right(true, false);
        assert_eq!(m.caret, 6);
        assert!(m.delete(true));
        assert_eq!(text(&m), "numpy 2.now");
    }

    #[test]
    fn caret_never_splits_a_surrogate_pair() {
        let mut m = model("a😀b");
        m.move_to(1, false);
        m.right(false, false);
        assert_eq!(m.caret, 3);
        assert!(m.backspace(false));
        assert_eq!(text(&m), "ab");
        let mut m = model("a😀b");
        m.set_selection(2, 2);
        assert_eq!(m.caret, 1);
    }

    #[test]
    fn arrows_collapse_a_selection_to_its_edge() {
        let mut m = model("hello");
        m.set_selection(1, 4);
        m.left(false, false);
        assert_eq!((m.anchor, m.caret), (1, 1));
        m.set_selection(1, 4);
        m.right(false, false);
        assert_eq!((m.anchor, m.caret), (4, 4));
        m.left(false, true);
        assert_eq!((m.anchor, m.caret), (4, 3));
    }

    #[test]
    fn paste_flattens_lines() {
        assert_eq!(String::from_utf16_lossy(&single_line("a\r\nb\tc\n")), "a b c");
    }

    #[test]
    fn double_click_word() {
        let m = model("pip install rich");
        assert_eq!(m.word_at(5), (4, 11));
    }
}
