use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::null_mut,
};
use tao::{platform::windows::WindowExtWindows, window::Window};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{CreateFontW, DeleteObject, GetStockObject, DEFAULT_GUI_FONT, HFONT},
    UI::{
        Controls::EM_SETCUEBANNER,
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
const BUTTONS: &[(u16, &str, &str)] = &[
    (103, "←", "back"),
    (104, "→", "forward"),
    (105, "↻", "reload"),
    (MARK, "☆", "mark"),
    (107, "+", "new"),
    (108, "×", "close"),
];

pub struct NativeToolbar {
    parent: HWND,
    state: Box<State>,
    controls: Vec<HWND>,
    font: Cell<HFONT>,
    font_height: Cell<i32>,
}

struct State {
    edit: HWND,
    list: HWND,
    status: HWND,
    send: Box<dyn Fn(String)>,
    updating: Cell<bool>,
    focus_order: Vec<HWND>,
    address: RefCell<String>,
    mode: Cell<Option<char>>,
    labels: RefCell<Vec<String>>,
    active: Cell<usize>,
    choices: RefCell<Vec<String>>,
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
        let edit = create(
            "EDIT",
            "",
            EDIT,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        )?;
        let list = create(
            "COMBOBOX",
            "",
            TABS,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        )?;
        let status = create("STATIC", "", 0, 0)?;
        for &(id, label, _) in BUTTONS {
            create("BUTTON", label, id, WS_TABSTOP)?;
        }

        let backdrop = create("STATIC", "", 0, 0)?;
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
            send: Box::new(send),
            updating: Cell::new(false),
            focus_order: [0_usize, 1, 7, 8, 3, 4, 5, 6]
                .map(|index| handles.0[index])
                .to_vec(),
            address: RefCell::new(String::new()),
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
            for (index, &control) in state.focus_order.iter().enumerate() {
                if SetWindowSubclass(control, Some(control_proc), 1, ptr) == 0 {
                    for &registered in &state.focus_order[..index] {
                        RemoveWindowSubclass(registered, Some(control_proc), 1);
                    }
                    RemoveWindowSubclass(parent, Some(parent_proc), 1);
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
        };
        toolbar.resize(window);
        Ok(toolbar)
    }

    pub fn resize(&self, window: &Window) {
        let dpi = window.scale_factor();
        let size = window.inner_size();
        let px = |value| physical(value, dpi);
        self.update_font(px(15));
        let width = i32::try_from(size.width).unwrap_or(i32::MAX);
        let move_to = |handle, x, y, w: i32, h| unsafe {
            MoveWindow(handle, x, px(y), w.max(1), px(h), 1);
        };
        // Paint vacated control positions after a monitor DPI change.
        move_to(self.controls[9], 0, 0, width, 82);
        let button = px(36);
        move_to(self.state.list, px(8), 6, width - px(16) - button * 2, 300);
        let bottom = 39;
        for (index, &handle) in self.controls[3..9].iter().enumerate() {
            if index < 4 {
                move_to(
                    handle,
                    px(8) + index as i32 * button,
                    bottom,
                    button - px(2),
                    28,
                );
            } else {
                let x = width - px(8) - (6 - index as i32) * button;
                move_to(handle, x.max(0), 6, button - px(2), 27);
            }
        }
        let left = px(8) + button * 4;
        let notice = px(215).min(width / 3);
        move_to(
            self.state.edit,
            left,
            bottom,
            width - left - notice - px(10),
            28,
        );
        move_to(
            self.state.status,
            (width - notice - px(6)).max(0),
            bottom + 3,
            notice,
            38,
        );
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

    pub fn render(&self, encoded: &str) {
        let mut labels = Vec::new();
        let mut active = 0;
        for (key, value) in url::form_urlencoded::parse(encoded.as_bytes()) {
            match key.as_ref() {
                "tab" => labels.push(value.into_owned()),
                "active" => active = value.parse().unwrap_or(0),
                "status" => set_text(self.state.status, &value),
                "url" => *self.state.address.borrow_mut() = value.into_owned(),
                "marked" => set_text(self.controls[6], if value == "true" { "★" } else { "☆" }),
                _ => {}
            }
        }
        self.state.active.set(active);
        let changed = *self.state.labels.borrow() != labels;
        if changed {
            *self.state.labels.borrow_mut() = labels;
        }
        if self.state.mode.get().is_none() {
            if changed {
                self.state.show_tabs();
            } else {
                select(self.state.list, active);
            }
        }
        let editing = unsafe { GetFocus() == self.state.edit };
        if !editing {
            let address = self.state.address.borrow().clone();
            self.state.set_edit(&address);
        }
    }

    pub fn preview(&self, encoded: &str) {
        let mut prefix = "tab";
        let mut indices = Vec::new();
        let mut labels = Vec::new();
        for (key, value) in url::form_urlencoded::parse(encoded.as_bytes()) {
            match key.as_ref() {
                "input" if value != edit_text(self.state.edit) => return,
                "input" if value.trim_start().starts_with('#') => prefix = "bookmark",
                "index" => indices.push(value.into_owned()),
                "title" => labels.push(value.into_owned()),
                _ => {}
            }
        }
        let count = labels.len();
        self.state.replace_list(
            labels,
            indices.into_iter().map(|index| format!("{prefix}:{index}")),
        );
        if count == 0 {
            set_text(self.state.status, "Keine Treffer");
        } else {
            set_text(self.state.status, &format!("{count} Treffer"));
        }
    }
}

impl State {
    fn open_field(&self) {
        if self.mode.get().is_some() {
            self.show_tabs();
        }
        self.set_edit("");
        unsafe {
            SetFocus(self.edit);
        }
        (self.send)("hints".into());
    }

    fn next_control(&self, current: HWND, backwards: bool) {
        if let Some(position) = self
            .focus_order
            .iter()
            .position(|&control| control == current)
        {
            let count = self.focus_order.len();
            let next = if backwards {
                (position + count - 1) % count
            } else {
                (position + 1) % count
            };
            unsafe {
                SetFocus(self.focus_order[next]);
            }
        }
    }

    fn set_edit(&self, text: &str) {
        self.updating.set(true);
        set_text(self.edit, text);
        self.updating.set(false);
    }

    fn replace_list(&self, labels: Vec<String>, choices: impl IntoIterator<Item = String>) {
        *self.choices.borrow_mut() = choices.into_iter().collect();
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.list, CB_RESETCONTENT, 0, 0);
            for label in labels {
                SendMessageW(self.list, CB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
            }
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
        }
        select(self.list, 0);
    }

    fn show_tabs(&self) {
        self.mode.set(None);
        let labels = self.labels.borrow().clone();
        let count = labels.len();
        self.replace_list(labels, (0..count).map(|i| format!("tab:{i}")));
        select(self.list, self.active.get());
    }

    fn selected(&self) -> Option<String> {
        let index = unsafe { SendMessageW(self.list, CB_GETCURSEL, 0, 0) };
        self.choices
            .borrow()
            .get(usize::try_from(index).ok()?)
            .cloned()
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16()
        .filter(|&unit| unit != 0)
        .chain([0])
        .collect()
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
        SendMessageW(hwnd, CB_SETCURSEL, index, 0);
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
    if msg == WM_COMMAND && lp != 0 {
        let id = wp as u16;
        let event = (wp >> 16) as u16;
        if id == EDIT && event == EN_CHANGE as u16 && lp as HWND == state.edit {
            if !state.updating.get() {
                let text = edit_text(state.edit);
                let mode = text
                    .trim_start()
                    .chars()
                    .next()
                    .filter(|prefix| matches!(prefix, '@' | '#'));
                if mode.is_some() {
                    state.mode.set(mode);
                    state.replace_list(Vec::new(), []);
                    (state.send)(format!("preview:{text}"));
                } else if state.mode.get().is_some() {
                    state.show_tabs();
                    set_text(state.status, "");
                }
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
            if let Some(&(_, _, command)) = BUTTONS.iter().find(|&&(button, _, _)| id == button) {
                (state.send)(command.into());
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
            state.next_control(hwnd, unsafe { GetKeyState(VK_SHIFT.into()) < 0 });
            return 0;
        }
        if key == VK_F6 {
            (state.send)("hide-hints".into());
            (state.send)("page-focus".into());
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
        if matches!(key, VK_UP | VK_DOWN) && state.mode.get().is_some() {
            let n = state.choices.borrow().len();
            if n > 0 {
                let current =
                    unsafe { SendMessageW(state.list, CB_GETCURSEL, 0, 0) }.max(0) as usize;
                select(
                    state.list,
                    if key == VK_UP {
                        current.saturating_sub(1)
                    } else {
                        (current + 1).min(n - 1)
                    },
                );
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
