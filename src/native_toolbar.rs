use crate::trail::Trail;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::null_mut,
};
use tao::{platform::windows::WindowExtWindows, window::Window};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateFontW, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
        InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetDCBrushColor,
        SetDCPenColor, SetTextColor, DC_BRUSH, DC_PEN, DEFAULT_GUI_FONT, DT_CENTER,
        DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HDC, HFONT, NULL_PEN, PAINTSTRUCT,
        TRANSPARENT,
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETSEL, ODS_FOCUS, ODS_SELECTED},
        Input::KeyboardAndMouse::{
            GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F6, VK_LEFT,
            VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const EDIT: u16 = 101;
const TABS: u16 = 102;
const MARK: u16 = 106;
const HOME: u16 = 112;
const TAB_BUTTON: u16 = 113;
const FIELD_HEIGHT: i32 = 72;
const BUTTONS: &[(u16, &str, &str)] = &[
    (103, "Suchmaschine", "search-picker"),
    (104, "→", "forward"),
    (105, "↻", "reload"),
    (MARK, "☆", "mark"),
    (107, "Letzter Tab", "recent"),
    (108, "×", "close"),
    (109, "Alle Tabs", "@"),
    (110, "Lesezeichen", "#"),
];

pub struct NativeToolbar {
    parent: HWND,
    state: Box<State>,
    controls: Vec<HWND>,
    font: Cell<HFONT>,
    font_height: Cell<i32>,
    layout: Cell<Option<(u32, u64)>>,
    marked: Cell<bool>,
}

struct State {
    edit: HWND,
    list: HWND,
    status: HWND,
    backdrop: HWND,
    start_actions: [HWND; 4],
    home: HWND,
    tab_button: HWND,
    panel: HWND,
    parent: HWND,
    dpi: Cell<f64>,
    field_open: Cell<bool>,
    trail: RefCell<Vec<TrailCard>>,
    tab_details: RefCell<Vec<(usize, String, String, u32)>>,
    send: Box<dyn Fn(String)>,
    updating: Cell<bool>,
    focus_order: Vec<HWND>,
    address: RefCell<String>,
    shown_status: RefCell<String>,
    browser_status: RefCell<String>,
    mode: Cell<Option<char>>,
    labels: RefCell<Vec<String>>,
    active: Cell<usize>,
    choices: RefCell<Vec<String>>,
}

struct TrailCard {
    id: usize,
    parent: Option<usize>,
    depth: usize,
    current: bool,
    title: String,
}

impl NativeToolbar {
    pub fn new(window: &Window, send: impl Fn(String) + 'static) -> Result<Self, String> {
        let parent = window.hwnd() as HWND;
        // Own each HWND immediately, including when a later creation fails.
        let mut handles = Controls(Vec::new());
        let mut create = |class: &str, name: &str, id: u16, style: u32| {
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(name).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style,
                    0,
                    0,
                    1,
                    1,
                    parent,
                    usize::from(id) as *mut c_void,
                    null_mut(),
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            handles.0.push(hwnd);
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as usize,
                    0,
                )
            };
            Ok(hwnd)
        };
        let edit = create("EDIT", "", EDIT, WS_TABSTOP | ES_AUTOHSCROLL as u32)?;
        let list = create(
            "COMBOBOX",
            "",
            TABS,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        )?;
        let status = create("STATIC", "", 0, 0)?;
        for &(id, label, _) in BUTTONS {
            let style = if matches!(id, 103 | 107 | 109 | 110) {
                BS_OWNERDRAW
            } else {
                BS_FLAT
            };
            create("BUTTON", label, id, WS_TABSTOP | style as u32)?;
        }

        let backdrop = create("STATIC", "", 0, 0)?;
        let panel = create("STATIC", "", 111, 0)?;
        let home = create(
            "BUTTON",
            "Startseite",
            HOME,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        let tab_button = create(
            "BUTTON",
            "Tabs",
            TAB_BUTTON,
            WS_TABSTOP | BS_OWNERDRAW as u32,
        )?;
        unsafe { ShowWindow(panel, SW_HIDE) };
        unsafe {
            SetWindowPos(
                backdrop,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }

        let state = Box::new(State {
            edit,
            list,
            status,
            backdrop,
            start_actions: [handles.0[7], handles.0[9], handles.0[10], handles.0[3]],
            home,
            tab_button,
            panel,
            parent,
            dpi: Cell::new(1.0),
            field_open: Cell::new(false),
            trail: RefCell::new(Vec::new()),
            tab_details: RefCell::new(Vec::new()),
            send: Box::new(send),
            updating: Cell::new(false),
            focus_order: [0_usize, 1, 9, 10, 7, 8, 3, 4, 5, 6, 13, 14]
                .map(|index| handles.0[index])
                .to_vec(),
            address: RefCell::new(String::new()),
            shown_status: RefCell::new(String::new()),
            browser_status: RefCell::new(String::new()),
            mode: Cell::new(None),
            labels: RefCell::new(Vec::new()),
            active: Cell::new(0),
            choices: RefCell::new(Vec::new()),
        });
        let ptr = (&*state as *const State) as usize;
        unsafe {
            if SetWindowSubclass(parent, Some(parent_proc), 1, ptr) == 0 {
                return Err("Fenster für Soryns Leiste konnte nicht verbunden werden.".into());
            }
            if SetWindowSubclass(panel, Some(panel_proc), 1, ptr) == 0 {
                RemoveWindowSubclass(parent, Some(parent_proc), 1);
                return Err("Soryns Ansichten konnten nicht verbunden werden.".into());
            }
            for (index, &control) in state.focus_order.iter().enumerate() {
                if SetWindowSubclass(control, Some(control_proc), 1, ptr) == 0 {
                    for &registered in &state.focus_order[..index] {
                        RemoveWindowSubclass(registered, Some(control_proc), 1);
                    }
                    RemoveWindowSubclass(parent, Some(parent_proc), 1);
                    RemoveWindowSubclass(panel, Some(panel_proc), 1);
                    return Err("Tastatur für Soryns Leiste konnte nicht verbunden werden.".into());
                }
            }
            SendMessageW(
                edit,
                EM_SETCUEBANNER,
                1,
                wide("Adresse, Suche, @Tabs oder #Lesezeichen").as_ptr() as isize,
            );
        }
        let toolbar = Self {
            parent,
            state,
            controls: std::mem::take(&mut handles.0),
            font: Cell::new(null_mut()),
            font_height: Cell::new(0),
            layout: Cell::new(None),
            marked: Cell::new(false),
        };
        for &control in &toolbar.controls {
            unsafe { ShowWindow(control, SW_HIDE) };
        }
        toolbar.resize(window);
        Ok(toolbar)
    }

    pub fn resize(&self, window: &Window) {
        let dpi = window.scale_factor();
        self.state.dpi.set(dpi);
        self.state.update_panel();
        let size = window.inner_size();
        let layout = Some((size.width, dpi.to_bits()));
        if self.layout.replace(layout) == layout {
            return;
        }
        let px = |value| physical(value, dpi);
        self.update_font(px(15));
    }

    fn update_font(&self, height: i32) {
        if self.font_height.get() == height {
            return;
        }
        let font = unsafe {
            CreateFontW(
                -height,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        if font.is_null() {
            return;
        }
        for &control in &self.controls {
            unsafe {
                SendMessageW(control, WM_SETFONT, font as usize, 1);
            }
        }
        let previous = self.font.replace(font);
        self.font_height.set(height);
        if !previous.is_null() {
            unsafe {
                DeleteObject(previous as _);
            }
        }
    }

    pub fn open_field(&self) {
        self.state.open_field();
    }

    pub fn open_tabs(&self) {
        self.state.open_tabs();
    }

    pub fn raise(&self) {
        self.state.update_panel();
    }

    pub fn is_editing(&self) -> bool {
        self.state.field_open.get() && unsafe { GetFocus() == self.state.edit }
    }

    pub fn close_field(&self) {
        self.state.field_open.set(false);
        self.state.show_tabs();
        self.state.update_panel();
    }

    pub fn render_trail(&self, trail: &Trail) {
        if self.state.field_open.get() && self.state.mode.get().is_none() {
            *self.state.trail.borrow_mut() = trail
                .lines()
                .into_iter()
                .map(|line| TrailCard {
                    id: line.id,
                    parent: line.parent,
                    depth: line.depth,
                    current: line.current,
                    title: line.title.unwrap_or(line.url.as_str()).to_owned(),
                })
                .collect();
            self.state.update_panel();
        }
    }

    pub fn render(
        &self,
        labels: &[&str],
        active: usize,
        address: &str,
        status: &str,
        marked: bool,
    ) {
        if self.state.browser_status.borrow().as_str() != status {
            *self.state.browser_status.borrow_mut() = status.to_owned();
        }
        if self.state.mode.get().is_none() {
            self.state.show_status(status);
        }
        if self.marked.replace(marked) != marked {
            set_text(self.controls[6], if marked { "★" } else { "☆" });
        }
        let address_changed = *self.state.address.borrow() != address;
        if address_changed {
            *self.state.address.borrow_mut() = address.to_owned();
        }
        self.state.active.set(active);
        self.state.update_labels(labels);
        unsafe { InvalidateRect(self.state.tab_button, std::ptr::null(), 0) };
        if self.state.mode.get().is_none() {
            select(self.state.list, active);
        }
        if self.state.mode.get().is_none()
            && unsafe { GetFocus() != self.state.edit }
            && edit_text(self.state.edit) != address
        {
            self.state.set_edit(address);
        }
        if address_changed {
            self.state.update_panel();
            unsafe { InvalidateRect(self.parent, std::ptr::null(), 1) };
        }
    }

    pub fn preview(
        &self,
        input: &str,
        prefix: &str,
        hits: &[(usize, &str)],
        detail: impl Fn(usize) -> (String, u32),
    ) {
        if input != edit_text(self.state.edit) {
            return;
        }
        self.state.replace_list(
            hits.iter().map(|(_, title)| *title),
            hits.iter().map(|(index, _)| format!("{prefix}:{index}")),
        );
        *self.state.tab_details.borrow_mut() = hits
            .iter()
            .map(|(index, title)| {
                let (url, group) = detail(*index);
                (*index, (*title).to_owned(), url, group)
            })
            .collect();
        if prefix == "tab" && input.trim() == "@" {
            if let Some(index) = hits
                .iter()
                .position(|(id, _)| *id == self.state.active.get())
            {
                select(self.state.list, index);
            }
        }
        let notice = if hits.is_empty() {
            "Keine Treffer".into()
        } else {
            format!("{} Treffer", hits.len())
        };
        self.state.show_status(&notice);
        self.state.update_panel();
    }

    pub fn search_picker(&self, active: &str) {
        self.state.field_open.set(true);
        self.state.mode.set(Some('~'));
        self.state.set_edit("/suche");
        let rows = [
            ("search-duckduckgo", "DuckDuckGo"),
            ("search-yahoo", "Yahoo"),
        ];
        self.preview_combined(
            "/suche",
            rows.iter()
                .map(|(command, name)| {
                    (
                        (*command).into(),
                        (*name).into(),
                        if *name == active {
                            "Aktuell ausgewählt".into()
                        } else {
                            "Als Suchmaschine verwenden".into()
                        },
                    )
                })
                .collect(),
        );
        select(self.state.list, usize::from(active == "Yahoo"));
        self.state.update_panel();
        unsafe { SetFocus(self.state.edit) };
    }

    pub fn preview_combined(&self, input: &str, rows: Vec<(String, String, String)>) {
        if self.state.mode.get() != Some('~') || input != edit_text(self.state.edit) {
            return;
        }
        self.state.replace_list(
            rows.iter().map(|(_, title, _)| title.as_str()),
            rows.iter().map(|(command, _, _)| command.clone()),
        );
        *self.state.tab_details.borrow_mut() = rows
            .into_iter()
            .map(|(_, title, detail)| (0, title, detail, 0))
            .collect();
        self.state
            .show_status("↑ ↓ wählen  ·  Enter öffnen  ·  Esc zurück");
        self.state.update_panel();
    }
}

impl State {
    fn open_tabs(&self) {
        self.field_open.set(true);
        self.set_edit("@");
        self.preview_input("@");
        unsafe {
            SetFocus(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 1, 1);
        }
    }

    fn update_field(&self, client: RECT) {
        let address = self.address.borrow();
        let start = self.field_open.get()
            && self.mode.get().is_none()
            && (address.is_empty() || address.as_str() == "about:blank")
            && edit_text(self.edit).is_empty();
        drop(address);
        unsafe {
            if !start {
                for control in self.start_actions {
                    if IsWindowVisible(control) != 0 {
                        ShowWindow(control, SW_HIDE);
                    }
                }
            }
            if !self.field_open.get() {
                for control in [self.edit, self.status, self.backdrop] {
                    if IsWindowVisible(control) != 0 {
                        ShowWindow(control, SW_HIDE);
                    }
                }
                return;
            }
            let px = |value| physical(value, self.dpi.get());
            let width = (client.right - px(36)).min(px(760)).max(1);
            let left = (client.right - width) / 2;
            let top = (client.bottom / 9).clamp(px(45), px(90));
            let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE;
            SetWindowPos(
                self.backdrop,
                HWND_TOP,
                left,
                top,
                width,
                px(if start { 112 } else { FIELD_HEIGHT }),
                flags,
            );
            SetWindowPos(
                self.edit,
                HWND_TOP,
                left + px(18),
                top + px(12),
                (width - px(36)).max(1),
                px(29),
                flags,
            );
            SetWindowPos(
                self.status,
                HWND_TOP,
                left + px(18),
                top + px(43),
                (width - px(36)).max(1),
                px(22),
                flags,
            );
            if start {
                let cell = (width - px(36)) / self.start_actions.len() as i32;
                for (index, control) in self.start_actions.into_iter().enumerate() {
                    SetWindowPos(
                        control,
                        HWND_TOP,
                        left + px(18) + index as i32 * cell,
                        top + px(72),
                        (cell - px(6)).max(1),
                        px(29),
                        flags,
                    );
                }
            }
        }
    }

    fn update_panel(&self) {
        let tabs = self.mode.get().is_some();
        let visible = tabs
            || (self.field_open.get()
                && self.mode.get().is_none()
                && self.trail.borrow().len() > 1);
        unsafe {
            let mut client = RECT::default();
            GetClientRect(self.parent, &mut client);
            let position_buttons = || {
                if !self.field_open.get() {
                    for button in [self.home, self.tab_button] {
                        if IsWindowVisible(button) != 0 {
                            ShowWindow(button, SW_HIDE);
                        }
                    }
                    return;
                }
                let px = |value| physical(value, self.dpi.get());
                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                SetWindowPos(
                    self.home,
                    HWND_TOP,
                    client.right - px(202),
                    px(7),
                    px(98),
                    px(32),
                    flags,
                );
                SetWindowPos(
                    self.tab_button,
                    HWND_TOP,
                    client.right - px(98),
                    px(7),
                    px(90),
                    px(32),
                    flags,
                );
            };
            if !visible {
                if IsWindowVisible(self.panel) != 0 {
                    ShowWindow(self.panel, SW_HIDE);
                }
                self.update_field(client);
                position_buttons();
                return;
            }
            let px = |value| physical(value, self.dpi.get());
            let height = if tabs {
                (client.bottom - px(170)).max(client.bottom / 3)
            } else {
                px(118).min(client.bottom)
            };
            let top = client.bottom - height;
            let width = if tabs {
                client.right
            } else {
                (client.right - px(36)).max(1).min(px(920))
            };
            SetWindowPos(
                self.panel,
                HWND_TOP,
                (client.right - width) / 2,
                top,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.panel, std::ptr::null(), 0);
            self.update_field(client);
            position_buttons();
        }
    }

    fn panel_rows(
        &self,
        height: i32,
        count: usize,
        selected: usize,
        logical_height: i32,
    ) -> (i32, usize, usize) {
        let row_height = physical(logical_height, self.dpi.get()).max(1);
        let visible = (height / row_height).max(1) as usize;
        let first = selected
            .saturating_sub(visible / 2)
            .min(count.saturating_sub(visible));
        (row_height, first, visible)
    }

    fn selected_row(&self) -> usize {
        unsafe { SendMessageW(self.list, CB_GETCURSEL, 0, 0) }.max(0) as usize
    }

    fn preview_input(&self, text: &str) {
        let mode = text
            .trim_start()
            .chars()
            .next()
            .filter(|prefix| matches!(prefix, '@' | '#'))
            .or_else(|| {
                let input = text.trim();
                (input.chars().count() >= 2
                    && !input.starts_with('/')
                    && input.chars().any(char::is_alphabetic))
                .then_some('~')
            });
        if let Some(prefix) = mode {
            self.mode.set(Some(prefix));
            self.tab_details.borrow_mut().clear();
            self.replace_list([], []);
            self.show_status(if prefix == '@' {
                "Tabs suchen …"
            } else if prefix == '#' {
                "Lesezeichen suchen …"
            } else {
                "Verlauf durchsuchen …"
            });
            (self.send)(format!("preview:{text}"));
        } else if self.mode.get().is_some() {
            self.show_tabs();
        }
        self.update_panel();
    }

    fn open_field(&self) {
        self.field_open.set(true);
        if self.mode.get().is_some() {
            self.show_tabs();
        }
        self.set_edit("");
        self.update_panel();
        unsafe {
            SetFocus(self.edit);
        }
        (self.send)("hints".into());
    }

    fn set_edit(&self, text: &str) {
        self.updating.set(true);
        set_text(self.edit, text);
        self.updating.set(false);
    }

    fn show_status(&self, text: &str) {
        if *self.shown_status.borrow() != text {
            *self.shown_status.borrow_mut() = text.to_owned();
            set_text(self.status, text);
        }
    }

    fn update_labels(&self, labels: &[&str]) {
        let (start, end_old, end_new) = {
            let previous = self.labels.borrow();
            let start = previous
                .iter()
                .zip(labels)
                .take_while(|(a, b)| a.as_str() == **b)
                .count();
            if start == previous.len() && start == labels.len() {
                return;
            }
            let end = previous[start..]
                .iter()
                .rev()
                .zip(labels[start..].iter().rev())
                .take_while(|(a, b)| a.as_str() == **b)
                .count();
            (start, previous.len() - end, labels.len() - end)
        };
        self.labels.borrow_mut().splice(
            start..end_old,
            labels[start..end_new].iter().map(|s| (*s).to_owned()),
        );
        if self.mode.get().is_some() {
            return;
        }
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            for _ in start..end_old {
                SendMessageW(self.list, CB_DELETESTRING, start, 0);
            }
            for (index, label) in labels[start..end_new].iter().enumerate() {
                SendMessageW(
                    self.list,
                    CB_INSERTSTRING,
                    start + index,
                    wide(label).as_ptr() as isize,
                );
            }
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.list, std::ptr::null(), 1);
        }
    }

    fn replace_list<'a>(
        &self,
        labels: impl IntoIterator<Item = &'a str>,
        choices: impl IntoIterator<Item = String>,
    ) {
        *self.choices.borrow_mut() = choices.into_iter().collect();
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.list, CB_RESETCONTENT, 0, 0);
            for label in labels {
                SendMessageW(self.list, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
            }
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.list, std::ptr::null(), 1);
        }
        select(self.list, 0);
    }

    fn show_tabs(&self) {
        if self.mode.replace(None).is_some() {
            let labels = self.labels.borrow();
            self.replace_list(labels.iter().map(String::as_str), []);
            self.show_status(&self.browser_status.borrow());
        }
        select(self.list, self.active.get());
        self.update_panel();
    }

    fn selected(&self) -> Option<String> {
        let index = usize::try_from(unsafe { SendMessageW(self.list, CB_GETCURSEL, 0, 0) }).ok()?;
        if self.mode.get().is_none() {
            Some(format!("tab:{index}"))
        } else {
            self.choices.borrow().get(index).cloned()
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16()
        .filter(|&unit| unit != 0)
        .chain([0])
        .collect()
}

unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let state = unsafe { &*(data as *const State) };
    let tabs = state.mode.get().is_some();
    let px = |value| physical(value, state.dpi.get());
    if msg == WM_NCHITTEST {
        return HTCLIENT as LRESULT;
    }
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    if msg == WM_PAINT || msg == WM_LBUTTONUP {
        let mut area = RECT::default();
        unsafe { GetClientRect(hwnd, &mut area) };
        let tab_rows = state.tab_details.borrow();
        let trail = state.trail.borrow();
        let selected = if tabs {
            state.selected_row()
        } else {
            trail.iter().position(|row| row.current).unwrap_or(0)
        };
        let count = if tabs { tab_rows.len() } else { trail.len() };
        let columns = (area.right / px(235).max(1)).max(1) as usize;
        let grouped = state.mode.get() == Some('@');
        let mut rows = Vec::new();
        let mut start = 0;
        while tabs && start < count {
            let group = tab_rows[start].3;
            let run = if grouped {
                tab_rows[start..]
                    .iter()
                    .take_while(|entry| entry.3 == group)
                    .count()
            } else {
                count - start
            };
            for offset in (0..run).step_by(columns) {
                rows.push((
                    start + offset,
                    (start + offset + columns).min(start + run),
                    (grouped && offset == 0).then_some(group),
                ));
            }
            start += run;
        }
        let selected_row = rows
            .iter()
            .position(|&(start, end, _)| (start..end).contains(&selected))
            .unwrap_or(0);
        let (height, first, visible) = state.panel_rows(
            area.bottom,
            rows.len(),
            selected_row,
            if grouped {
                118
            } else if tabs {
                96
            } else {
                104
            },
        );
        let cell_width = area.right / columns as i32;
        let trail_first = selected
            .saturating_sub(columns / 2)
            .min(count.saturating_sub(columns));
        let stations = &trail[trail_first.min(trail.len())..];
        let trail_card = |column: usize, depth: usize| {
            let left = column as i32 * cell_width + px(8);
            let top = px(15 + (depth.min(3) * 12) as i32);
            RECT {
                left,
                top,
                right: left + cell_width - px(16),
                bottom: top + px(47),
            }
        };
        if msg == WM_LBUTTONUP {
            if !tabs {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let target =
                    stations
                        .iter()
                        .take(columns)
                        .enumerate()
                        .find_map(|(column, entry)| {
                            let card = trail_card(column, entry.depth);
                            (!entry.current
                                && x >= card.left
                                && x < card.right
                                && y >= card.top
                                && y < card.bottom)
                                .then_some(entry.id)
                        });
                drop(trail);
                if let Some(id) = target {
                    (state.send)(format!("history:{id}"));
                }
                return 0;
            }
            let row = ((lp >> 16) as i16 as i32 / height).max(0) as usize;
            let column = ((lp as i16 as i32) / cell_width.max(1)).max(0) as usize;
            let command = rows.get(first + row).and_then(|&(start, end, heading)| {
                let y = (lp >> 16) as i16 as i32 % height;
                let index = start + column;
                (row < visible && index < end && (heading.is_none() || y >= px(25)))
                    .then(|| state.choices.borrow().get(index).cloned())
                    .flatten()
            });
            drop(tab_rows);
            drop(trail);
            if let Some(command) = command {
                state.field_open.set(false);
                state.show_tabs();
                (state.send)(command);
                (state.send)("page-focus".into());
            }
            return 0;
        }

        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = GetStockObject(DC_BRUSH);
            let fill = |rect: &RECT, color| {
                SetDCBrushColor(dc, color);
                FillRect(dc, rect, brush);
            };
            let font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
            let old = SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            let text = |value: &str, x, right, top, bottom, color| {
                let mut rect = RECT {
                    left: x,
                    top,
                    right,
                    bottom,
                };
                let value = wide(value);
                SetTextColor(dc, color);
                DrawTextW(
                    dc,
                    value.as_ptr(),
                    value.len() as i32 - 1,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            };
            fill(&area, 0x00290e25);
            if tabs && count == 0 {
                text(
                    "Keine Treffer",
                    px(14),
                    area.right - px(10),
                    0,
                    px(40),
                    0x00c5aacd,
                );
            }
            if tabs {
                for (row, &(start, end, heading)) in
                    rows.iter().skip(first).take(visible).enumerate()
                {
                    let row_top = row as i32 * height;
                    if let Some(group) = heading {
                        let label = if group == 0 {
                            "Einzelne Tabs".into()
                        } else {
                            format!("Gruppe {group}")
                        };
                        text(
                            &label,
                            px(12),
                            area.right - px(12),
                            row_top,
                            row_top + px(25),
                            0x00c5aacd,
                        );
                    }
                    for index in start..end {
                        let top = row_top + px(if grouped { 27 } else { 8 });
                        let left = (index - start) as i32 * cell_width + px(8);
                        let right = left + cell_width - px(16);
                        let card = RECT {
                            left,
                            top,
                            right,
                            bottom: row_top + height - px(8),
                        };
                        fill(
                            &card,
                            if index == selected {
                                0x00513973
                            } else {
                                0x00452640
                            },
                        );
                        let (tab, title, url, group) = &tab_rows[index];
                        let is_tab = state.mode.get() == Some('@');
                        let active = is_tab && *tab == state.active.get();
                        let accent = 0x007e87ff;
                        let group_color = [0x00a979d7, 0x00ffb43d, accent, 0x00708bff];
                        if *group != 0 {
                            fill(
                                &RECT {
                                    right: left + px(4),
                                    ..card
                                },
                                group_color[(*group as usize - 1) % group_color.len()],
                            );
                        }
                        if active {
                            fill(
                                &RECT {
                                    bottom: top + px(3),
                                    ..card
                                },
                                accent,
                            );
                        }
                        if is_tab {
                            let label = if *group != 0 {
                                format!(
                                    "Gruppe {group}  ·  {}",
                                    if active { "Aktiv" } else { "Schläft" }
                                )
                            } else if active {
                                "Aktiv".into()
                            } else {
                                "Schläft".into()
                            };
                            let color = if active {
                                accent
                            } else if *group != 0 {
                                group_color[(*group as usize - 1) % group_color.len()]
                            } else {
                                0x00c5aacd
                            };
                            text(
                                &label,
                                left + px(12),
                                right - px(8),
                                top + px(5),
                                top + px(25),
                                color,
                            );
                        }
                        text(
                            title,
                            left + px(12),
                            right - px(8),
                            top + px(if is_tab { 26 } else { 9 }),
                            top + px(if is_tab { 52 } else { 42 }),
                            0x00f5efff,
                        );
                        text(
                            url,
                            left + px(12),
                            right - px(8),
                            top + px(if is_tab { 52 } else { 42 }),
                            card.bottom,
                            0x00c5aacd,
                        );
                    }
                }
            } else {
                let stations = &stations[..stations.len().min(columns)];
                let previous_pen = SelectObject(dc, GetStockObject(DC_PEN));
                for (column, station) in stations.iter().enumerate() {
                    if let Some(parent) = stations
                        .iter()
                        .position(|entry| Some(entry.id) == station.parent)
                    {
                        let from = trail_card(parent, stations[parent].depth);
                        let to = trail_card(column, station.depth);
                        let from_x = (from.left + from.right) / 2;
                        let to_x = (to.left + to.right) / 2;
                        let lane = px(5 + (station.depth.min(3) * 3) as i32);
                        SetDCPenColor(
                            dc,
                            if station.current {
                                0x007e87ff
                            } else {
                                0x00a979d7
                            },
                        );
                        MoveToEx(dc, from_x, from.top, null_mut());
                        LineTo(dc, from_x, lane);
                        LineTo(dc, to_x, lane);
                        LineTo(dc, to_x, to.top);
                    }
                }
                SelectObject(dc, previous_pen);
                for (column, station) in stations.iter().enumerate() {
                    let card = trail_card(column, station.depth);
                    fill(
                        &card,
                        if station.current {
                            0x00513973
                        } else {
                            0x00452640
                        },
                    );
                    text(
                        &station.title,
                        card.left + px(9),
                        card.right - px(6),
                        card.top,
                        card.bottom,
                        0x00f5efff,
                    );
                }
                text(
                    "Station anklicken    ← → Verlauf    ↑ ↓ Abzweig",
                    px(12),
                    area.right - px(12),
                    px(91),
                    area.bottom,
                    0x00c5aacd,
                );
            }
            if !old.is_null() {
                SelectObject(dc, old);
            }
            EndPaint(hwnd, &paint);
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn set_text(hwnd: HWND, text: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(text).as_ptr());
    }
}

fn edit_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) }.clamp(0, 8192) as usize;
    let mut buffer = vec![0; len + 1];
    let actual = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..actual.max(0) as usize])
}

fn select(hwnd: HWND, index: usize) {
    unsafe {
        if SendMessageW(hwnd, CB_GETCURSEL, 0, 0) != index as isize {
            SendMessageW(hwnd, CB_SETCURSEL, index, 0);
        }
    }
}

unsafe extern "system" fn parent_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let state = unsafe { &*(data as *const State) };
    if msg == WM_ERASEBKGND && matches!(state.address.borrow().as_str(), "" | "about:blank") {
        unsafe {
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let dc = wp as HDC;
            SetDCBrushColor(dc, 0x00290e25);
            FillRect(dc, &area, GetStockObject(DC_BRUSH));
        }
        return 1;
    }
    if msg == WM_DRAWITEM
        && lp != 0
        && matches!(wp as u16, HOME | TAB_BUTTON | 103 | 107 | 109 | 110)
    {
        let item = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
        let tabs = wp as u16 == TAB_BUTTON;
        let highlighted = item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0
            || (tabs && state.mode.get() == Some('@'));
        let label = if tabs {
            format!("▣  Tabs · {}", state.labels.borrow().len())
        } else {
            match wp as u16 {
                103 => "Suchmaschine",
                107 => "Letzter Tab",
                109 => "Alle Tabs",
                110 => "Lesezeichen",
                _ => "⌂  Startseite",
            }
            .to_owned()
        };
        let label = wide(&label);
        let mut rect = item.rcItem;
        unsafe {
            let dc = item.hDC;
            let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(dc, if highlighted { 0x007e87ff } else { 0x00452640 });
            let radius = physical(12, state.dpi.get());
            RoundRect(
                dc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                radius,
                radius,
            );
            SelectObject(dc, brush);
            SelectObject(dc, pen);
            let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
            let previous = SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, if highlighted { 0x00290e25 } else { 0x00f5efff });
            DrawTextW(
                dc,
                label.as_ptr(),
                label.len() as i32 - 1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
        }
        return 1;
    }
    if (msg == WM_CTLCOLORSTATIC && (lp as HWND == state.backdrop || lp as HWND == state.status))
        || (msg == WM_CTLCOLOREDIT && lp as HWND == state.edit)
    {
        unsafe {
            let dc = wp as HDC;
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00f5efff);
            SetDCBrushColor(dc, 0x00452640);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
    }
    if msg == WM_COMMAND && lp != 0 {
        let id = wp as u16;
        let event = (wp >> 16) as u16;
        if id == EDIT && event == EN_CHANGE as u16 && lp as HWND == state.edit {
            if !state.updating.get() {
                let text = edit_text(state.edit);
                state.preview_input(&text);
            }
            return 0;
        }
        if id == TABS && event == CBN_SELENDOK as u16 && lp as HWND == state.list {
            if let Some(command) = state.selected() {
                state.show_tabs();
                (state.send)(command);
            }
            return 0;
        }
        if event == BN_CLICKED as u16 {
            if id == TAB_BUTTON && lp as HWND == state.tab_button {
                if state.mode.get() == Some('@') {
                    if state.address.borrow().is_empty() {
                        state.open_field();
                    } else {
                        (state.send)("page-focus".into());
                    }
                } else {
                    state.open_tabs();
                }
                return 0;
            }
            if id == HOME && lp as HWND == state.home {
                (state.send)("home".into());
                return 0;
            }
            if let Some(&(_, _, command)) = BUTTONS.iter().find(|&&(button, _, _)| id == button) {
                if matches!(command, "@" | "#") {
                    state.set_edit(command);
                    unsafe {
                        SetFocus(state.edit);
                        SendMessageW(state.edit, EM_SETSEL, 1, 1);
                    }
                    state.preview_input(command);
                } else {
                    (state.send)(command.into());
                }
                return 0;
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

unsafe extern "system" fn control_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let state = unsafe { &*(data as *const State) };
    if msg == WM_KEYDOWN {
        let key = wp as u16;
        if key == VK_TAB {
            if unsafe { IsWindowVisible(state.start_actions[0]) != 0 } {
                let order = [
                    state.edit,
                    state.start_actions[0],
                    state.start_actions[1],
                    state.start_actions[2],
                    state.start_actions[3],
                ];
                if let Some(index) = order.iter().position(|&control| control == hwnd) {
                    let offset = if unsafe { GetKeyState(VK_SHIFT.into()) < 0 } {
                        order.len() - 1
                    } else {
                        1
                    };
                    unsafe {
                        SetFocus(order[(index + offset) % order.len()]);
                    }
                    return 0;
                }
            }
            if state.mode.get() != Some('@') {
                state.open_tabs();
            }
            return 0;
        }
        if key == VK_F6 {
            (state.send)("hide-hints".into());
            (state.send)("page-focus".into());
            return 0;
        }
        if key == 0x54
            && unsafe { GetKeyState(VK_CONTROL.into()) < 0 && GetKeyState(VK_SHIFT.into()) < 0 }
        {
            if lp & (1 << 30) == 0 {
                (state.send)("reopen".into());
            }
            return 0;
        }
        if unsafe { GetKeyState(VK_CONTROL.into()) < 0 && GetKeyState(VK_SHIFT.into()) >= 0 } {
            match key {
                0x4c => {
                    state.open_field();
                    return 0;
                }
                0x54 => {
                    if lp & (1 << 30) == 0 {
                        (state.send)("new".into());
                    }
                    return 0;
                }
                0x57 => {
                    if lp & (1 << 30) == 0 {
                        (state.send)("close".into());
                    }
                    return 0;
                }
                _ => {}
            }
        }
        if hwnd != state.edit {
            return unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        }
        if key == VK_ESCAPE {
            state.show_tabs();
            let address = state.address.borrow().clone();
            state.set_edit(&address);
            (state.send)("hide-hints".into());
            (state.send)("page-focus".into());
            return 0;
        }
        if key == VK_RETURN {
            let input = edit_text(state.edit);
            let choice = state.mode.get().and_then(|_| state.selected());
            state.show_tabs();
            if !input.trim().starts_with('/') {
                unsafe {
                    SetFocus(GetParent(hwnd));
                }
            }
            (state.send)(choice.unwrap_or_else(|| format!("field:{input}")));
            if !input.trim().starts_with('/') {
                (state.send)("page-focus".into());
            }
            return 0;
        }
        let grid_direction = matches!(key, VK_UP | VK_DOWN)
            || (matches!(key, VK_LEFT | VK_RIGHT)
                && matches!(edit_text(state.edit).trim(), "@" | "#"));
        if grid_direction && state.mode.get().is_some() {
            let n = state.choices.borrow().len();
            if n > 0 {
                let mut area = RECT::default();
                unsafe { GetClientRect(state.panel, &mut area) };
                let columns = if matches!(state.mode.get(), Some('~' | '@')) {
                    1
                } else {
                    (area.right / physical(235, state.dpi.get()).max(1)).max(1) as usize
                };
                let current =
                    unsafe { SendMessageW(state.list, CB_GETCURSEL, 0, 0) }.max(0) as usize;
                let target = match key {
                    VK_UP => current.saturating_sub(columns),
                    VK_DOWN => (current + columns).min(n - 1),
                    VK_LEFT => current.saturating_sub(1),
                    _ => (current + 1).min(n - 1),
                };
                select(state.list, target);
                state.update_panel();
            }
            return 0;
        }
        if edit_text(state.edit).is_empty() {
            if let Some(command) = match key {
                VK_LEFT => Some("back"),
                VK_RIGHT => Some("forward"),
                VK_UP => Some("branch-prev"),
                VK_DOWN => Some("branch-next"),
                _ => None,
            } {
                (state.send)(command.into());
                return 0;
            }
        }
    }
    let key = wp as u16;
    if msg == WM_CHAR
        && (key == VK_TAB
            || (hwnd == state.edit && matches!(key, VK_RETURN | VK_ESCAPE))
            || (unsafe { GetKeyState(VK_CONTROL.into()) < 0 } && matches!(key, 0x0c | 0x14 | 0x17)))
    {
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Controls(Vec<HWND>);
impl Drop for Controls {
    fn drop(&mut self) {
        for hwnd in self.0.drain(..) {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    }
}

impl Drop for NativeToolbar {
    fn drop(&mut self) {
        unsafe {
            for &control in &self.state.focus_order {
                RemoveWindowSubclass(control, Some(control_proc), 1);
            }
            RemoveWindowSubclass(self.parent, Some(parent_proc), 1);
            RemoveWindowSubclass(self.state.panel, Some(panel_proc), 1);
        }
        drop(Controls(std::mem::take(&mut self.controls)));
        let font = self.font.get();
        if !font.is_null() {
            unsafe {
                DeleteObject(font as _);
            }
        }
    }
}

fn physical(value: i32, scale: f64) -> i32 {
    (f64::from(value) * scale).round() as i32
}
