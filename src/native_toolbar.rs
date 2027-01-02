use crate::trail::Trail;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    ptr::null_mut,
};
use tao::{platform::windows::WindowExtWindows, window::Window};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateFontW, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
        GetStockObject, InvalidateRect, PolyBezier, Polygon, RoundRect, SelectObject, SetBkMode,
        SetDCBrushColor, SetDCPenColor, SetTextColor, DC_BRUSH, DC_PEN, DEFAULT_GUI_FONT,
        DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HDC, HFONT, NULL_PEN,
        PAINTSTRUCT, TRANSPARENT,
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
const STATIC_OWNERDRAW: u32 = 13;
const FIELD_FRAME: u16 = 116;
const HEADER_FRAME: u16 = 115;
const BRAND_MARK: u16 = 114;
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
    brand_font: Cell<HFONT>,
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
    start_rail: HWND,
    brand: HWND,
    header: HWND,
    home: HWND,
    tab_button: HWND,
    panel: HWND,
    parent: HWND,
    dpi: Cell<f64>,
    field_open: Cell<bool>,
    trail: RefCell<Vec<TrailCard>>,
    tab_details: RefCell<Vec<(usize, String, String, u32)>>,
    group_names: RefCell<BTreeMap<u32, String>>,
    collapsed_groups: RefCell<BTreeSet<u32>>,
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

        let backdrop = create("STATIC", "", FIELD_FRAME, STATIC_OWNERDRAW)?;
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

        let start_rail = create("STATIC", "", 0, 0)?;
        let brand = create("STATIC", "Soryn", BRAND_MARK, STATIC_OWNERDRAW)?;
        let header = create("STATIC", "", HEADER_FRAME, STATIC_OWNERDRAW)?;
        let state = Box::new(State {
            edit,
            list,
            status,
            backdrop,
            start_actions: [handles.0[7], handles.0[9], handles.0[10], handles.0[3]],
            start_rail,
            brand,
            header,
            home,
            tab_button,
            panel,
            parent,
            dpi: Cell::new(1.0),
            field_open: Cell::new(false),
            trail: RefCell::new(Vec::new()),
            tab_details: RefCell::new(Vec::new()),
            group_names: RefCell::new(BTreeMap::new()),
            collapsed_groups: RefCell::new(BTreeSet::new()),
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
            brand_font: Cell::new(null_mut()),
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
        let brand_font = unsafe {
            CreateFontW(
                -height * 7 / 2,
                0,
                0,
                0,
                700,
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
        if !brand_font.is_null() {
            unsafe { SendMessageW(self.state.brand, WM_SETFONT, brand_font as usize, 1) };
            let previous = self.brand_font.replace(brand_font);
            if !previous.is_null() {
                unsafe { DeleteObject(previous as _) };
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

    pub fn tab_query(&self) -> Option<String> {
        (self.state.mode.get() == Some('@')).then(|| edit_text(self.state.edit))
    }

    pub fn set_group_names(&self, names: &BTreeMap<u32, String>) {
        if *self.state.group_names.borrow() != *names {
            self.state.group_names.borrow_mut().clone_from(names);
            unsafe { InvalidateRect(self.state.panel, std::ptr::null(), 0) };
        }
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
            self.state.keep_selection_visible();
        }
        let notice = if prefix == "tab" && input.trim() == "@" {
            format!("Tabs · {} offen", hits.len())
        } else if hits.is_empty() {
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
    fn group_is_collapsed(&self, group: u32) -> bool {
        group != 0 && self.collapsed_groups.borrow().contains(&group)
    }

    fn full_tab_overview(&self) -> bool {
        self.mode.get() == Some('@') && edit_text(self.edit).trim() == "@"
    }

    fn keep_selection_visible(&self) {
        let rows = self.tab_details.borrow();
        let selected = self.selected_row();
        if rows
            .get(selected)
            .is_some_and(|row| !self.group_is_collapsed(row.3))
        {
            return;
        }
        let next = (selected..rows.len())
            .chain((0..selected.min(rows.len())).rev())
            .find(|&index| !self.group_is_collapsed(rows[index].3));
        if let Some(index) = next {
            select(self.list, index);
        } else {
            unsafe { SendMessageW(self.list, CB_SETCURSEL, usize::MAX, 0) };
        }
    }

    fn open_tabs(&self) {
        self.field_open.set(true);
        self.set_edit("@");
        self.preview_input("@");
        unsafe {
            SetFocus(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 1, 1);
        }
    }

    fn is_start(&self) -> bool {
        let address = self.address.borrow();
        self.field_open.get()
            && self.mode.get().is_none()
            && (address.is_empty() || address.as_str() == "about:blank")
            && edit_text(self.edit).is_empty()
    }

    fn update_field(&self, client: RECT) {
        let start = self.is_start();
        let px = |value| physical(value, self.dpi.get());
        let rail = self.navigation_width(client.right, start);
        unsafe {
            if !start && rail == 0 {
                for control in self
                    .start_actions
                    .into_iter()
                    .chain([self.start_rail, self.brand])
                {
                    if IsWindowVisible(control) != 0 {
                        ShowWindow(control, SW_HIDE);
                    }
                }
            }
            if !self.field_open.get() {
                for control in [self.edit, self.status, self.backdrop, self.header] {
                    if IsWindowVisible(control) != 0 {
                        ShowWindow(control, SW_HIDE);
                    }
                }
                return;
            }
            let width = (client.right - rail - px(52))
                .min(px(if start { 690 } else { 760 }))
                .max(1);
            let left = rail + (client.right - rail - width) / 2;
            let top = if start {
                (client.bottom * 2 / 5).clamp(px(105), px(275))
            } else {
                (client.bottom / 9).clamp(px(45), px(90))
            };
            let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE;
            let header = if self.mode.get() == Some('@') {
                "Tabs"
            } else if start {
                "Startseite"
            } else {
                "Suche"
            };
            if edit_text(self.header) != header {
                set_text(self.header, header);
            }
            SetWindowPos(self.header, HWND_TOP, 0, 0, client.right, px(44), flags);
            SetWindowPos(
                self.backdrop,
                HWND_TOP,
                left,
                top,
                width,
                px(FIELD_HEIGHT),
                flags,
            );
            SetWindowPos(
                self.edit,
                HWND_TOP,
                left + px(47),
                top + px(12),
                (width - px(62)).max(1),
                px(29),
                flags,
            );
            SetWindowPos(
                self.status,
                HWND_TOP,
                left + px(47),
                top + px(43),
                (width - px(62)).max(1),
                px(22),
                flags,
            );
            if start {
                if self.browser_status.borrow().is_empty() {
                    self.show_status("Adresse oder Suche");
                }
                SetWindowPos(
                    self.brand,
                    HWND_TOP,
                    left,
                    top - px(72),
                    width,
                    px(55),
                    flags,
                );
            } else {
                ShowWindow(self.brand, SW_HIDE);
            }
            if start || rail > 0 {
                if rail > 0 {
                    SetWindowPos(
                        self.start_rail,
                        HWND_TOP,
                        0,
                        px(44),
                        rail,
                        (client.bottom - px(44)).max(1),
                        flags,
                    );
                } else {
                    ShowWindow(self.start_rail, SW_HIDE);
                }
                let cell = (width - px(36)) / self.start_actions.len() as i32;
                for (index, control) in self.start_actions.into_iter().enumerate() {
                    let (x, y, button_width) = if rail > 0 {
                        (px(12), px(57 + index as i32 * 39), rail - px(24))
                    } else {
                        (
                            left + px(18) + index as i32 * cell,
                            top + px(84),
                            (cell - px(6)).max(1),
                        )
                    };
                    SetWindowPos(control, HWND_TOP, x, y, button_width, px(29), flags);
                }
            }
        }
    }

    fn navigation_width(&self, width: i32, start: bool) -> i32 {
        let px = |value| physical(value, self.dpi.get());
        if self.field_open.get() && (start || self.mode.get() == Some('@')) && width >= px(700) {
            px(182)
        } else {
            0
        }
    }

    fn update_panel(&self) {
        let tabs = self.mode.get().is_some();
        let visible = tabs
            || (self.field_open.get()
                && !self.is_start()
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
                client.right - self.navigation_width(client.right, false)
            } else {
                (client.right - px(36)).max(1).min(px(920))
            };
            SetWindowPos(
                self.panel,
                HWND_TOP,
                if tabs {
                    client.right - width
                } else {
                    (client.right - width) / 2
                },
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
        let grouped = state.mode.get() == Some('@');
        let collapsible = grouped && state.full_tab_overview();
        let heading_width = if grouped {
            px(160).min(area.right / 4)
        } else {
            0
        };
        let card_space = area.right - heading_width;
        let columns = (card_space / px(if grouped { 175 } else { 235 }).max(1)).max(1) as usize;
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
            if collapsible && state.group_is_collapsed(group) {
                rows.push((start, start, Some(group)));
            } else {
                for offset in (0..run).step_by(columns) {
                    rows.push((
                        start + offset,
                        (start + offset + columns).min(start + run),
                        grouped.then_some(group),
                    ));
                }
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
                58
            } else if tabs {
                96
            } else {
                104
            },
        );
        let cell_width = card_space / columns as i32;
        let trail_first = selected
            .saturating_sub(columns / 2)
            .min(count.saturating_sub(columns));
        let stations = &trail[trail_first.min(trail.len())..];
        let stations = &stations[..stations.len().min(columns)];
        let mut positions = Vec::<(usize, usize)>::with_capacity(stations.len());
        for (index, station) in stations.iter().enumerate() {
            let parent = stations[..index]
                .iter()
                .position(|node| Some(node.id) == station.parent);
            let (mut level, lane) = parent.map_or((index, 0), |parent| {
                let (level, lane) = positions[parent];
                let siblings = stations[..index]
                    .iter()
                    .filter(|node| node.parent == station.parent)
                    .count();
                (level + 1, (lane + siblings).min(1))
            });
            while positions.contains(&(level, lane)) {
                level += 1;
            }
            positions.push((level, lane));
        }
        let trail_card = |column: usize| {
            let (level, lane) = positions[column];
            let left = level as i32 * cell_width + px(13);
            let top = px(9 + lane as i32 * 39);
            RECT {
                left,
                top,
                right: left + cell_width - px(29),
                bottom: top + px(33),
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
                            let card = trail_card(column);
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
            let x = lp as i16 as i32 - heading_width;
            if collapsible && x < 0 && row < visible {
                if let Some(&(_, _, Some(group))) = rows.get(first + row) {
                    if group != 0 {
                        drop(tab_rows);
                        drop(trail);
                        let mut collapsed = state.collapsed_groups.borrow_mut();
                        if !collapsed.remove(&group) {
                            collapsed.insert(group);
                        }
                        drop(collapsed);
                        state.keep_selection_visible();
                        state.update_panel();
                        return 0;
                    }
                }
            }
            let column = (x / cell_width.max(1)).max(0) as usize;
            let command = rows.get(first + row).and_then(|&(start, end, _)| {
                let y = (lp >> 16) as i16 as i32 % height;
                let within_cell = x % cell_width.max(1);
                let index = start + column;
                (row < visible
                    && index < end
                    && x >= 0
                    && within_cell >= px(8)
                    && within_cell < cell_width - px(8)
                    && y >= px(8)
                    && y < height - px(8))
                .then(|| {
                    if grouped && within_cell >= cell_width - px(36) {
                        Some(format!("close-tab:{}", tab_rows[index].0))
                    } else {
                        state.choices.borrow().get(index).cloned()
                    }
                })
                .flatten()
            });
            drop(tab_rows);
            drop(trail);
            if let Some(command) = command {
                if command.starts_with("close-tab:") {
                    (state.send)(command);
                    return 0;
                }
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
            let previous_brush = SelectObject(dc, brush);
            let previous_pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let fill = |rect: &RECT, color| {
                SetDCBrushColor(dc, color);
                FillRect(dc, rect, brush);
            };
            let round = |rect: RECT, color| {
                SetDCBrushColor(dc, color);
                let radius = px(15);
                RoundRect(
                    dc,
                    rect.left,
                    rect.top,
                    rect.right,
                    rect.bottom,
                    radius,
                    radius,
                );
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
                let mut previous_group = None;
                for (row, &(start, end, heading)) in
                    rows.iter().skip(first).take(visible).enumerate()
                {
                    let row_top = row as i32 * height;
                    if let Some(group) = heading {
                        round(
                            RECT {
                                left: px(8),
                                top: row_top + px(3),
                                right: area.right - px(8),
                                bottom: row_top + height - px(3),
                            },
                            0x00391a33,
                        );
                        if previous_group != heading {
                            let mut label = if group == 0 {
                                "Einzelne Tabs".into()
                            } else {
                                state
                                    .group_names
                                    .borrow()
                                    .get(&group)
                                    .cloned()
                                    .unwrap_or_else(|| format!("Gruppe {group}"))
                            };
                            if collapsible && group != 0 {
                                label.insert_str(
                                    0,
                                    if state.group_is_collapsed(group) {
                                        "▸  "
                                    } else {
                                        "▾  "
                                    },
                                );
                            }
                            text(
                                &label,
                                px(20),
                                heading_width - px(6),
                                row_top,
                                row_top + height,
                                0x00c5aacd,
                            );
                        }
                        previous_group = heading;
                    }
                    for index in start..end {
                        let top = row_top + px(8);
                        let left = heading_width + (index - start) as i32 * cell_width + px(8);
                        let right = left + cell_width - px(16);
                        let card = RECT {
                            left,
                            top,
                            right,
                            bottom: row_top + height - px(8),
                        };
                        let (tab, title, url, group) = &tab_rows[index];
                        let is_tab = state.mode.get() == Some('@');
                        let active = is_tab && *tab == state.active.get();
                        round(
                            card,
                            if index == selected {
                                0x00686adc
                            } else {
                                0x00452640
                            },
                        );
                        let accent = 0x007e87ff;
                        let group_color = [0x00a979d7, 0x00ffb43d, accent, 0x00708bff];
                        if *group != 0 && !grouped {
                            fill(
                                &RECT {
                                    right: left + px(4),
                                    ..card
                                },
                                group_color[(*group as usize - 1) % group_color.len()],
                            );
                        }
                        if active && index != selected {
                            fill(
                                &RECT {
                                    bottom: top + px(3),
                                    ..card
                                },
                                accent,
                            );
                        }
                        if is_tab && !grouped {
                            let label = if *group != 0 && !grouped {
                                format!(
                                    "Gruppe {group}  ·  {}",
                                    if active { "Aktiv" } else { "Schläft" }
                                )
                            } else if active {
                                "Aktiv".into()
                            } else {
                                "Schläft".into()
                            };
                            let color = if index == selected {
                                0x00f5efff
                            } else if active {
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
                                top + px(20),
                                color,
                            );
                        }
                        text(
                            title,
                            left + px(if grouped { 28 } else { 12 }),
                            right - px(if grouped { 28 } else { 8 }),
                            top + px(if grouped { 0 } else { 9 }),
                            if grouped { card.bottom } else { top + px(42) },
                            0x00f5efff,
                        );
                        if grouped {
                            text(
                                if active { "▣" } else { "▤" },
                                left + px(10),
                                left + px(26),
                                top,
                                card.bottom,
                                0x00f5efff,
                            );
                            text(
                                "×",
                                right - px(23),
                                right - px(3),
                                top,
                                card.bottom,
                                0x00f5efff,
                            );
                            continue;
                        }
                        text(
                            url,
                            left + px(12),
                            right - px(8),
                            top + px(if is_tab { 38 } else { 42 }),
                            card.bottom,
                            if index == selected {
                                0x00f5efff
                            } else {
                                0x00c5aacd
                            },
                        );
                    }
                }
            } else {
                let previous_pen = SelectObject(dc, GetStockObject(DC_PEN));
                for (column, station) in stations.iter().enumerate() {
                    if let Some(parent) = stations
                        .iter()
                        .position(|entry| Some(entry.id) == station.parent)
                    {
                        let from = trail_card(parent);
                        let to = trail_card(column);
                        let from_y = (from.top + from.bottom) / 2;
                        let to_y = (to.top + to.bottom) / 2;
                        let mid = (from.right + to.left) / 2;
                        SetDCPenColor(
                            dc,
                            if station.current {
                                0x007e87ff
                            } else {
                                0x00a979d7
                            },
                        );
                        let curve = [
                            POINT {
                                x: from.right,
                                y: from_y,
                            },
                            POINT { x: mid, y: from_y },
                            POINT { x: mid, y: to_y },
                            POINT {
                                x: to.left,
                                y: to_y,
                            },
                        ];
                        PolyBezier(dc, curve.as_ptr(), curve.len() as u32);
                    }
                }
                SelectObject(dc, previous_pen);
                for (column, station) in stations.iter().enumerate() {
                    let card = trail_card(column);
                    round(
                        card,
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
            SelectObject(dc, previous_pen);
            SelectObject(dc, previous_brush);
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
            if state.is_start() {
                let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
                let pen = SelectObject(dc, GetStockObject(NULL_PEN));
                SetDCBrushColor(dc, 0x00471d48);
                Ellipse(
                    dc,
                    area.right * 2 / 3,
                    area.bottom * 2 / 5,
                    area.right * 7 / 5,
                    area.bottom * 7 / 5,
                );
                SetDCBrushColor(dc, 0x00472c72);
                Ellipse(
                    dc,
                    area.right * 4 / 5,
                    area.bottom * 3 / 5,
                    area.right * 8 / 5,
                    area.bottom * 8 / 5,
                );
                SetDCBrushColor(dc, 0x00391a33);
                Ellipse(
                    dc,
                    -area.right / 3,
                    area.bottom * 3 / 4,
                    area.right * 2 / 3,
                    area.bottom * 7 / 5,
                );
                SelectObject(dc, pen);
                SelectObject(dc, brush);
            }
        }
        return 1;
    }
    if msg == WM_DRAWITEM && lp != 0 && wp as u16 == BRAND_MARK {
        let item = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
        let dc = item.hDC;
        let px = |value| physical(value, state.dpi.get());
        let mut area = item.rcItem;
        let left = (area.right - px(208)) / 2;
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, 0x00290e25);
            FillRect(dc, &area, brush);
            let old_brush = SelectObject(dc, brush);
            let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let mark = [
                (0, 38),
                (3, 26),
                (10, 15),
                (21, 7),
                (33, 5),
                (30, 17),
                (24, 28),
                (14, 38),
                (5, 41),
            ];
            SetDCBrushColor(dc, 0x007e87ff);
            for offset in [0, 27] {
                let points = mark.map(|(x, y)| POINT {
                    x: left + px(x + offset),
                    y: px(y),
                });
                Polygon(dc, points.as_ptr(), points.len() as i32);
            }
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
            let previous = SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00f5efff);
            area.left = left + px(73);
            DrawTextW(
                dc,
                wide("Soryn").as_ptr(),
                5,
                &mut area,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
        }
        return 1;
    }
    if msg == WM_DRAWITEM && lp != 0 && matches!(wp as u16, HEADER_FRAME | FIELD_FRAME) {
        let item = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
        let px = |value| physical(value, state.dpi.get());
        let dc = item.hDC;
        let area = item.rcItem;
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, 0x00290e25);
            FillRect(dc, &area, brush);
            if wp as u16 == HEADER_FRAME {
                SetDCBrushColor(dc, 0x004b2954);
                FillRect(
                    dc,
                    &RECT {
                        top: area.bottom - 1,
                        ..area
                    },
                    brush,
                );
            } else {
                let old_brush = SelectObject(dc, brush);
                let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
                SetDCBrushColor(dc, 0x007e5585);
                RoundRect(dc, 0, 0, area.right, area.bottom, px(16), px(16));
                SetDCBrushColor(dc, 0x00452640);
                RoundRect(dc, 1, 1, area.right - 1, area.bottom - 1, px(15), px(15));
                SelectObject(dc, old_pen);
                SelectObject(dc, old_brush);
            }
            let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
            let previous = SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            let label = |value: &str, left, right, bottom, color| {
                let mut rect = RECT {
                    left,
                    right,
                    bottom,
                    ..area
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
            if wp as u16 == HEADER_FRAME {
                label("◒", px(16), px(40), area.bottom, 0x007e87ff);
                label("Soryn", px(40), px(105), area.bottom, 0x00f5efff);
                label(
                    &edit_text(state.header),
                    px(119),
                    (area.right - px(208)).max(px(120)),
                    area.bottom,
                    0x00c5aacd,
                );
            } else {
                label("⌕", px(18), px(42), px(54), 0x00c5aacd);
            }
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
        }
        return 1;
    }
    if msg == WM_DRAWITEM
        && lp != 0
        && matches!(wp as u16, HOME | TAB_BUTTON | 103 | 107 | 109 | 110)
    {
        let item = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
        let id = wp as u16;
        let tabs = id == TAB_BUTTON;
        let current = match id {
            HOME => state.is_start(),
            TAB_BUTTON | 109 => state.mode.get() == Some('@'),
            110 => state.mode.get() == Some('#'),
            103 => state.mode.get() == Some('~') && edit_text(state.edit) == "/suche",
            _ => false,
        };
        let highlighted = item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0 || current;
        let label = if tabs {
            format!("▣  Tabs · {}", state.labels.borrow().len())
        } else {
            match wp as u16 {
                103 => "⌕  Suchmaschine",
                107 => "◷  Letzter Tab",
                109 => "▣  Alle Tabs",
                110 => "◇  Lesezeichen",
                _ => "⌂  Startseite",
            }
            .to_owned()
        };
        let label = wide(&label);
        let mut rect = item.rcItem;
        unsafe {
            let dc = item.hDC;
            let rail_action = matches!(wp as u16, 103 | 107 | 109 | 110);
            let background = if rail_action && item.rcItem.right > physical(126, state.dpi.get()) {
                0x00391a33
            } else {
                0x00290e25
            };
            SetDCBrushColor(dc, background);
            FillRect(dc, &rect, GetStockObject(DC_BRUSH));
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
            let wide_rail = rail_action && item.rcItem.right > physical(126, state.dpi.get());
            if wide_rail {
                rect.left += physical(13, state.dpi.get());
            }
            DrawTextW(
                dc,
                label.as_ptr(),
                label.len() as i32 - 1,
                &mut rect,
                (if wide_rail { 0 } else { DT_CENTER }) | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
        }
        return 1;
    }
    if msg == WM_CTLCOLORSTATIC && lp as HWND == state.header {
        unsafe {
            let dc = wp as HDC;
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00f5efff);
            SetDCBrushColor(dc, 0x00290e25);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
    }
    if msg == WM_CTLCOLORSTATIC && [state.brand, state.start_rail].contains(&(lp as HWND)) {
        unsafe {
            let dc = wp as HDC;
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x007e87ff);
            SetDCBrushColor(
                dc,
                if lp as HWND == state.brand {
                    0x00290e25
                } else {
                    0x00391a33
                },
            );
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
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
            if state.full_tab_overview() && choice.is_none() {
                return 0;
            }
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
            if state.full_tab_overview() {
                let rows = state.tab_details.borrow();
                let current = state.selected_row();
                let next = if matches!(key, VK_UP | VK_LEFT) {
                    (0..current)
                        .rev()
                        .find(|&index| !state.group_is_collapsed(rows[index].3))
                } else {
                    (current + 1..rows.len())
                        .find(|&index| !state.group_is_collapsed(rows[index].3))
                };
                if let Some(index) = next {
                    select(state.list, index);
                    state.update_panel();
                }
                return 0;
            }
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
        let brand_font = self.brand_font.get();
        if !brand_font.is_null() {
            unsafe { DeleteObject(brand_font as _) };
        }
    }
}

fn physical(value: i32, scale: f64) -> i32 {
    (f64::from(value) * scale).round() as i32
}
