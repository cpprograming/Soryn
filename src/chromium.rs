use std::path::PathBuf;
use std::time::{Duration, Instant};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use url::Url;
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

use crate::{
    field::{self, Action, Query, SearchMode},
    native_toolbar::NativeToolbar,
    tabs::Tabs,
    trail::{Step, Trail},
};

const BAR: f64 = 82.0;
const TOOLBAR_URL: &str = "http://soryn-ui.localhost/";

enum Message {
    Command(String),
    Ready,
    FocusField(u64),
    NativeCommand(u64, &'static str),
    PageTitle(u64, Url, String),
    CheckTab(u64, String, bool),
    Scrolled(u64, f32),
    WindowChanged,
    Loaded(u64, String),
    Popup(u64, String),
}

struct Bookmark {
    url: Url,
    title: String,
}

enum Toolbar {
    Native(NativeToolbar),
    Web(WebView),
}

impl Toolbar {
    fn focus(&self) -> Result<(), String> {
        match self {
            Self::Native(toolbar) => {
                toolbar.open_field();
                Ok(())
            }
            Self::Web(view) => view.focus().map_err(|error| error.to_string()),
        }
    }

    fn open_field(&self) -> Result<(), String> {
        match self {
            Self::Native(toolbar) => {
                toolbar.open_field();
                Ok(())
            }
            Self::Web(view) => view
                .focus()
                .and_then(|()| view.evaluate_script("window.openField?.()"))
                .map_err(|error| error.to_string()),
        }
    }

    fn render(&self, encoded: &str) -> Result<(), String> {
        match self {
            Self::Native(toolbar) => {
                toolbar.render(encoded);
                Ok(())
            }
            Self::Web(view) => view
                .evaluate_script(&format!("window.update?.('{encoded}')"))
                .map_err(|error| error.to_string()),
        }
    }

    fn preview(&self, encoded: &str) -> Result<(), String> {
        match self {
            Self::Native(toolbar) => {
                toolbar.preview(encoded);
                Ok(())
            }
            Self::Web(view) => view
                .evaluate_script(&format!("window.showFieldResults?.('{encoded}')"))
                .map_err(|error| error.to_string()),
        }
    }

    fn resize(&self, window: &Window, bounds: Rect) -> Result<(), String> {
        match self {
            Self::Native(toolbar) => {
                toolbar.resize(window);
                Ok(())
            }
            Self::Web(view) => view.set_bounds(bounds).map_err(|error| error.to_string()),
        }
    }

    fn memory_target(&self, minimized: bool) {
        if let Self::Web(view) = self {
            memory_target(view, minimized);
        }
    }
}

struct Browser {
    window: Window,
    toolbar: Toolbar,
    page: Option<WebView>,
    context: WebContext,
    proxy: EventLoopProxy<Message>,
    tabs: Tabs,
    session: PathBuf,
    bookmarks_path: PathBuf,
    bookmarks: Vec<Bookmark>,
    generation: u64,
    status: String,
    minimized: bool,
    confirm_tab: Option<(String, Instant)>,
    restore_scroll: Option<(Url, f32)>,
}

pub fn run(address: Option<&str>, native: bool) -> Result<(), String> {
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    let proxy = events.create_proxy();
    let directory = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or("Kein Soryn-Datenordner")?
        .join("Soryn");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let session = directory.join("chromium-tabs.txt");
    let bookmarks_path = directory.join("chromium-bookmarks.txt");
    let bookmarks = std::fs::read_to_string(&bookmarks_path)
        .map(|text| read_bookmarks(&text))
        .unwrap_or_default();
    let tabs = std::fs::read_to_string(&session)
        .ok()
        .and_then(|text| Tabs::restore(&text))
        .unwrap_or_default();
    let window = WindowBuilder::new()
        .with_title("Soryn")
        .with_min_inner_size(LogicalSize::new(450.0, 240.0))
        .with_inner_size(LogicalSize::new(1100.0, 760.0))
        .build(&events)
        .map_err(|error| error.to_string())?;
    let (toolbar_bounds, _) = bounds(&window);
    let mut context = WebContext::new(Some(directory.join("chromium")));
    let toolbar = if native {
        let proxy = proxy.clone();
        Toolbar::Native(NativeToolbar::new(&window, move |command| {
            let _ = proxy.send_event(Message::Command(command));
        })?)
    } else {
        let commands = proxy.clone();
        Toolbar::Web(
            WebViewBuilder::new_with_web_context(&mut context)
                .with_custom_protocol("soryn-ui".into(), |_, _| {
                    let html = include_bytes!("chromium-toolbar.html");
                    let mut response =
                        wry::http::Response::new(std::borrow::Cow::Borrowed(&html[..]));
                    response.headers_mut().insert(
                        wry::http::header::CONTENT_TYPE,
                        wry::http::HeaderValue::from_static("text/html; charset=utf-8"),
                    );
                    response
                })
                .with_url("soryn-ui://localhost/")
                .with_bounds(toolbar_bounds)
                .with_devtools(false)
                .with_navigation_handler(|url| url == TOOLBAR_URL)
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_ipc_handler(move |request| {
                    let text = request.body();
                    if request.uri().to_string() == TOOLBAR_URL && text.len() <= 8192 {
                        let _ = commands.send_event(Message::Command(text.clone()));
                    }
                })
                .with_on_page_load_handler({
                    let proxy = proxy.clone();
                    move |event, _| {
                        if matches!(event, PageLoadEvent::Finished) {
                            let _ = proxy.send_event(Message::Ready);
                        }
                    }
                })
                .build_as_child(&window)
                .map_err(|error| error.to_string())?,
        )
    };

    let mut browser = Browser {
        window,
        toolbar,
        page: None,
        context,
        proxy,
        tabs,
        session,
        bookmarks_path,
        bookmarks,
        generation: 0,
        status: String::new(),
        minimized: false,
        confirm_tab: None,
        restore_scroll: None,
    };
    if let Some(address) = address {
        browser.visit(parse_input(address)?);
    }
    browser.show()?;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let result = match event {
            Event::UserEvent(Message::Command(command)) => browser.request_command(&command),
            Event::UserEvent(Message::NativeCommand(generation, command))
                if generation == browser.generation =>
            {
                browser.request_command(command)
            }
            Event::UserEvent(Message::CheckTab(generation, command, safe))
                if generation == browser.generation =>
            {
                if safe {
                    browser.command(&command)
                } else {
                    browser.confirm_tab = Some((command, Instant::now()));
                    browser.status =
                        "Medien oder Eingaben möglich. Zum Wechsel Aktion wiederholen.".into();
                    browser.refresh()
                }
            }
            Event::UserEvent(Message::WindowChanged) => browser.resize(),
            Event::UserEvent(Message::PageTitle(generation, url, title))
                if generation == browser.generation
                    && browser.tabs.trail().current_url() == Some(&url) =>
            {
                if browser.tabs.trail().current_title() != Some(&title) {
                    browser.tabs.trail_mut().set_title(Some(title));
                    browser.refresh()
                } else {
                    Ok(())
                }
            }
            Event::UserEvent(Message::Scrolled(generation, y))
                if generation == browser.generation =>
            {
                if browser.restore_scroll.is_none() {
                    browser.tabs.trail_mut().set_scroll(y);
                }
                Ok(())
            }
            Event::UserEvent(Message::FocusField(generation))
                if generation == browser.generation =>
            {
                browser.toolbar.open_field()
            }
            Event::UserEvent(Message::Ready) => {
                let _ = browser.toolbar.focus();
                browser.refresh()
            }
            Event::UserEvent(Message::Loaded(generation, address))
                if generation == browser.generation =>
            {
                browser.loaded(&address)
            }
            Event::UserEvent(Message::Popup(generation, address))
                if generation == browser.generation =>
            {
                match Url::parse(&address) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => {
                        let mut trail = Trail::default();
                        trail.visit(url);
                        browser.tabs.add_behind(trail);
                        browser.save().and_then(|()| browser.refresh())
                    }
                    _ => Ok(()),
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *flow = ControlFlow::Exit;
                browser.page = None;
                browser.save()
            }
            Event::WindowEvent {
                event:
                    WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::Focused(_),
                ..
            } => {
                // Query IsIconic after Windows finishes the current window message.
                let _ = browser.proxy.send_event(Message::WindowChanged);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            eprintln!("soryn: {error}");
            browser.status = error;
            let _ = browser.refresh();
        }
    });
}

fn bounds(window: &Window) -> (Rect, Rect) {
    let size = window.inner_size();
    let bar = ((BAR * window.scale_factor()).round() as u32).min(size.height);
    let rect = |top: i32, height: u32| Rect {
        position: PhysicalPosition::new(0, top).into(),
        size: PhysicalSize::new(size.width.max(1), height.max(1)).into(),
    };
    (rect(0_i32, bar), rect(bar as i32, size.height - bar))
}

fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "file") || url.as_str() == "about:blank"
}

impl Browser {
    fn visit(&mut self, url: Url) -> bool {
        if allowed(&url) && self.tabs.trail().current_url() != Some(&url) {
            self.tabs.trail_mut().visit(url);
            return true;
        }
        false
    }

    fn new_tab(&mut self) -> Result<(), String> {
        self.tabs.add(Trail::default());
        self.show()
    }

    fn show(&mut self) -> Result<(), String> {
        self.page = None;
        self.generation += 1;
        self.confirm_tab = None;
        self.restore_scroll = None;
        self.status.clear();
        let generation = self.generation;
        let url = self.tabs.trail().current_url().filter(|url| allowed(url));
        if let Some(url) = url.filter(|url| url.as_str() != "about:blank") {
            let initial_url = url.clone();
            let y = self.tabs.trail().scroll();
            if y.is_finite() && y > 0.0 {
                self.restore_scroll = Some((url.clone(), y));
            }
            let load = self.proxy.clone();
            let popup = self.proxy.clone();
            let view = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(url.as_str())
                .with_bounds(bounds(&self.window).1)
                .with_initialization_script(include_str!("chromium-shortcuts.js"))
                .with_navigation_handler(move |url| {
                    Url::parse(&url).is_ok_and(|url| {
                        allowed(&url) && (url.scheme() != "file" || url == initial_url)
                    })
                })
                .with_new_window_req_handler(move |url, _| {
                    let _ = popup.send_event(Message::Popup(generation, url));
                    NewWindowResponse::Deny
                })
                .with_on_page_load_handler(move |event, url| {
                    if matches!(event, PageLoadEvent::Finished) {
                        let _ = load.send_event(Message::Loaded(generation, url));
                    }
                })
                .build_as_child(&self.window)
                .map_err(|error| error.to_string())?;
            if self.minimized {
                memory_target(&view, true);
            }
            attach_page_shortcut(&view, self.proxy.clone(), generation)?;
            if matches!(self.toolbar, Toolbar::Native(_)) {
                attach_native_accelerators(&view, self.proxy.clone(), generation)?;
            }
            self.page = Some(view);
        } else {
            let _ = self.toolbar.focus();
        }
        self.save()?;
        self.refresh()
    }

    fn loaded(&mut self, address: &str) -> Result<(), String> {
        let Ok(url) = Url::parse(address) else {
            return Ok(());
        };
        if let Some((expected, y)) = self.restore_scroll.take() {
            if expected == url {
                if let Some(view) = &self.page {
                    view.evaluate_script(&format!(
                        "window.scrollTo({{top:{y},behavior:'instant'}})"
                    ))
                    .map_err(|error| error.to_string())?;
                }
            }
        }
        if let Some(view) = &self.page {
            if self.tabs.trail().current_url() != Some(&url)
                || self.tabs.trail().current_title().is_none()
            {
                let proxy = self.proxy.clone();
                let generation = self.generation;
                let source = url.clone();
                view.evaluate_script_with_callback(
                    "encodeURIComponent(document.title.slice(0, 256))",
                    move |result| {
                        let Some(encoded) = result
                            .strip_prefix('"')
                            .and_then(|text| text.strip_suffix('"'))
                        else {
                            return;
                        };
                        let query = format!("title={encoded}");
                        if let Some((_, title)) =
                            url::form_urlencoded::parse(query.as_bytes()).next()
                        {
                            let title = clean_title(&title);
                            if !title.is_empty() {
                                let _ = proxy.send_event(Message::PageTitle(
                                    generation,
                                    source.clone(),
                                    title,
                                ));
                            }
                        }
                    },
                )
                .map_err(|error| error.to_string())?;
            }
        }
        if self.visit(url) {
            self.save()?;
            self.refresh()?;
        }
        Ok(())
    }

    fn request_command(&mut self, command: &str) -> Result<(), String> {
        if let Some(input) = command.strip_prefix("field:") {
            return self.submit_field(input);
        }
        if let Some(input) = command.strip_prefix("preview:") {
            return self.preview_field(input);
        }
        let changes_tab = match command {
            "new" | "close" => true,
            _ => command
                .strip_prefix("tab:")
                .and_then(|index| index.parse::<usize>().ok())
                .is_some_and(|index| index < self.tabs.len() && index != self.tabs.active()),
        };
        if let Some(view) = self.page.as_ref().filter(|_| changes_tab) {
            let confirmed = self.confirm_tab.take().is_some_and(|(previous, time)| {
                previous == command && time.elapsed() < Duration::from_secs(8)
            });
            if !confirmed {
                let proxy = self.proxy.clone();
                let generation = self.generation;
                let command = command.to_owned();
                return view
                    .evaluate_script_with_callback(
                        "window.sorynAccess?.('safe-to-leave') === true",
                        move |answer| {
                            let _ = proxy.send_event(Message::CheckTab(
                                generation,
                                command.clone(),
                                answer == "true",
                            ));
                        },
                    )
                    .map_err(|error| error.to_string());
            }
        }
        self.command(command)
    }

    fn command(&mut self, command: &str) -> Result<(), String> {
        if let Some(index) = command
            .strip_prefix("bookmark:")
            .and_then(|value| value.parse::<usize>().ok())
        {
            if let Some(bookmark) = self.bookmarks.get(index) {
                let url = bookmark.url.clone();
                if self.visit(url) {
                    return self.show();
                }
            }
            return Ok(());
        }
        if let Some(number) = command
            .strip_prefix("link:")
            .and_then(|value| value.parse::<u8>().ok())
        {
            if let Some(view) = self.page.as_ref().filter(|_| (1..=30).contains(&number)) {
                view.evaluate_script(&format!("window.sorynAccess?.({number})"))
                    .and_then(|()| view.focus())
                    .map_err(|error| error.to_string())?;
            }
            return Ok(());
        }
        if let Some(input) = command.strip_prefix("open:") {
            if input.trim().is_empty() {
                return Ok(());
            }
            let url = parse_input(input)?;
            if !allowed(&url) {
                return Err("Diese Adresse kann Soryn nicht öffnen.".into());
            }
            if self.visit(url) {
                return self.show();
            }
            return self.reload();
        } else if let Some(index) = command.strip_prefix("tab:") {
            if !index.parse().is_ok_and(|index| self.tabs.switch(index)) {
                return Ok(());
            }
        } else {
            match command {
                "new" => return self.new_tab(),
                "close" => {
                    self.tabs.close(self.tabs.active());
                }
                "back" => {
                    if self.tabs.trail_mut().step(Step::Back).is_none() {
                        return Ok(());
                    }
                    return self.show();
                }
                "forward" => {
                    if self.tabs.trail_mut().step(Step::Forward).is_none() {
                        return Ok(());
                    }
                    return self.show();
                }
                "branch-prev" | "branch-next" => {
                    let step = if command == "branch-prev" {
                        Step::PreviousBranch
                    } else {
                        Step::NextBranch
                    };
                    if self.tabs.trail_mut().step(step).is_none() {
                        return Ok(());
                    }
                    return self.show();
                }
                "hints" | "hide-hints" => {
                    if let Some(view) = &self.page {
                        let action = if command == "hints" { "show" } else { "hide" };
                        view.evaluate_script(&format!("window.sorynAccess?.('{action}')"))
                            .map_err(|error| error.to_string())?;
                    }
                    return Ok(());
                }
                "page-focus" => {
                    if let Some(view) = &self.page {
                        view.focus().map_err(|error| error.to_string())?;
                    }
                    return Ok(());
                }
                "mark" => return self.toggle_bookmark(),
                "reload" => return self.reload(),
                _ => return Ok(()),
            }
        }
        self.show()
    }

    fn reload(&self) -> Result<(), String> {
        self.page.as_ref().map_or(Ok(()), |view| {
            view.evaluate_script("location.reload()")
                .map_err(|error| error.to_string())
        })
    }

    fn toggle_bookmark(&mut self) -> Result<(), String> {
        let Some(url) = self
            .tabs
            .trail()
            .current_url()
            .filter(|url| bookmark_url(url))
            .cloned()
        else {
            return Ok(());
        };
        let existing = self.bookmarks.iter().position(|mark| mark.url == url);
        if existing.is_none() && self.bookmarks.len() >= 1000 {
            return Err("Es sind bereits 1.000 Lesezeichen gespeichert.".into());
        }
        let title = self
            .tabs
            .trail()
            .current_title()
            .or_else(|| url.host_str())
            .unwrap_or("Lesezeichen");
        let title = clean_title(title);
        // Persist before applying the change to the live list.
        let mut text = String::new();
        if existing.is_none() {
            text.push_str(&format!("{url}\t{title}\n"));
        }
        for (index, bookmark) in self.bookmarks.iter().enumerate() {
            if Some(index) != existing {
                text.push_str(&format!("{}\t{}\n", bookmark.url, bookmark.title));
            }
        }
        write_profile(&self.bookmarks_path, &text)?;
        self.bookmarks = read_bookmarks(&text);
        self.status = if existing.is_none() {
            "Lesezeichen gespeichert"
        } else {
            "Lesezeichen entfernt"
        }
        .into();
        self.refresh()
    }

    fn search_field(&self, mode: SearchMode, query: &str) -> Vec<(usize, &str)> {
        let query = Query::new(mode, query);
        match mode {
            SearchMode::Tabs => (0..self.tabs.len())
                .filter_map(|index| {
                    let tab = self.tabs.get(index)?;
                    let url = tab.trail.current_url();
                    let label = tab
                        .trail
                        .current_title()
                        .or_else(|| url.and_then(Url::host_str))
                        .unwrap_or("Neuer Tab");
                    query
                        .matches(index, label, url.map_or("", Url::as_str))
                        .then_some((index, label))
                })
                .take(50)
                .collect(),
            SearchMode::Bookmarks => self
                .bookmarks
                .iter()
                .enumerate()
                .filter(|(index, mark)| query.matches(*index, &mark.title, mark.url.as_str()))
                .map(|(index, mark)| (index, mark.title.as_str()))
                .take(50)
                .collect(),
        }
    }

    fn preview_field(&self, input: &str) -> Result<(), String> {
        let Some((mode, query)) = field::search_input(input) else {
            return Ok(());
        };
        let mut state = url::form_urlencoded::Serializer::new(String::new());
        state.append_pair("input", input);
        for (index, title) in self.search_field(mode, query) {
            state
                .append_pair("index", &index.to_string())
                .append_pair("title", title);
        }
        self.toolbar.preview(&state.finish())
    }

    fn submit_field(&mut self, input: &str) -> Result<(), String> {
        match field::parse(input) {
            Action::Nothing => Ok(()),
            Action::Help => {
                self.status = "← → Spur · ↑ ↓ Abzweig · @ Tabs · # Lesezeichen · /merken".into();
                self.refresh()
            }
            Action::Command(command) => self.request_command(command),
            Action::Link(number) => self.command(&format!("link:{number}")),
            Action::Address(address) => {
                self.command("hide-hints")?;
                self.command(&format!("open:{address}"))
            }
            Action::Search(mode, query) => {
                let Some((index, _)) = self.search_field(mode, query).into_iter().next() else {
                    return Ok(());
                };
                let prefix = if mode == SearchMode::Tabs {
                    "tab"
                } else {
                    "bookmark"
                };
                self.request_command(&format!("{prefix}:{index}"))
            }
        }
    }

    fn refresh(&self) -> Result<(), String> {
        let mut state = url::form_urlencoded::Serializer::new(String::new());
        state
            .append_pair("active", &self.tabs.active().to_string())
            .append_pair("status", &self.status)
            .append_pair(
                "marked",
                if self
                    .bookmarks
                    .iter()
                    .any(|mark| Some(&mark.url) == self.tabs.trail().current_url())
                {
                    "true"
                } else {
                    "false"
                },
            );
        for index in 0..self.tabs.len() {
            if let Some(tab) = self.tabs.get(index) {
                let url = tab
                    .trail
                    .current_url()
                    .filter(|url| allowed(url))
                    .map_or("", Url::as_str);
                let label = tab
                    .trail
                    .current_title()
                    .or_else(|| tab.trail.current_url().and_then(Url::host_str))
                    .filter(|text| !text.is_empty())
                    .unwrap_or("Neuer Tab");
                state.append_pair("tab", label);
                state.append_pair("tab-url", url);
                if index == self.tabs.active() {
                    state.append_pair("url", url);
                }
            }
        }
        // Form-URL-Encoding keeps the argument ASCII and escapes quotes.
        let encoded = state.finish();
        self.toolbar.render(&encoded)
    }

    fn resize(&mut self) -> Result<(), String> {
        let minimized = self.window.is_minimized();
        if self.minimized != minimized {
            self.toolbar.memory_target(minimized);
            if let Some(view) = &self.page {
                memory_target(view, minimized);
            }
            self.minimized = minimized;
        }
        if minimized {
            return Ok(());
        }
        let (bar, page) = bounds(&self.window);
        self.toolbar.resize(&self.window, bar)?;
        if let Some(view) = &self.page {
            view.set_bounds(page).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        write_profile(&self.session, self.tabs.save())
    }
}

fn write_profile(path: &std::path::Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(temporary, path))
        .map_err(|error| error.to_string())
}

fn clean_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(256)
        .collect()
}

fn bookmark_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "file") && url.as_str().len() <= 8192
}

fn read_bookmarks(text: &str) -> Vec<Bookmark> {
    let mut seen = std::collections::HashSet::new();
    text.lines()
        .filter_map(|line| {
            let (address, title) = line.split_once('\t')?;
            let url = Url::parse(address).ok()?;
            (bookmark_url(&url) && seen.insert(url.clone())).then(|| Bookmark {
                url,
                title: clean_title(title),
            })
        })
        .take(1000)
        .collect()
}

pub fn parse_input(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let path = std::path::Path::new(input);
    if path.is_file() {
        let full = path.canonicalize().map_err(|e| e.to_string())?;
        return Url::from_file_path(full).map_err(|()| "ungültiger Dateipfad".into());
    }
    let has_scheme = ["http://", "https://", "file://", "about:"]
        .iter()
        .any(|s| input.starts_with(s));
    // „yt katzen“ sucht auf YouTube.
    if let Some(query) = input.strip_prefix("yt ") {
        return Url::parse_with_params(
            "https://www.youtube.com/results",
            [("search_query", query.trim())],
        )
        .map_err(|e| e.to_string());
    }
    // Ohne Punkt oder mit Leerzeichen ist es eine Suche.
    let host = input.split(['/', ':']).next().unwrap_or("");
    let is_address =
        !input.contains(char::is_whitespace) && (host.contains('.') || host == "localhost");
    if !has_scheme && !is_address {
        return Url::parse_with_params("https://html.duckduckgo.com/html/", [("q", input)])
            .map_err(|e| e.to_string());
    }
    let full = if has_scheme {
        input.to_string()
    } else {
        format!("https://{input}")
    };
    Url::parse(&full).map_err(|e| format!("ungültige Adresse: {e}"))
}

fn memory_target(view: &WebView, minimized: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let level = if minimized {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // These are optional hints. Older WebView2 runtimes keep normal behavior.
    unsafe {
        if let Ok(browser) = view.controller().CoreWebView2() {
            if let Ok(browser) = browser.cast::<ICoreWebView2_19>() {
                let _ = browser.SetMemoryUsageTargetLevel(level);
            }
        }
    }
}

fn attach_page_shortcut(
    view: &WebView,
    proxy: EventLoopProxy<Message>,
    generation: u64,
) -> Result<(), String> {
    use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
    use windows_core::PWSTR;
    use wry::WebViewExtWindows;

    // Wry's HTTP request adapter drops file: messages. Read page events
    // directly and keep them separate from the toolbar's command channel.
    unsafe {
        view.controller().CoreWebView2().and_then(|browser| {
            let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut text = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut text).is_ok() {
                        let text = take_pwstr(text);
                        let message = if text == "focus-field" {
                            Some(Message::FocusField(generation))
                        } else {
                            text.strip_prefix("scroll:").and_then(|value| {
                                let y = value.parse::<f32>().ok()?;
                                (0.0..=100_000_000.0)
                                    .contains(&y)
                                    .then_some(Message::Scrolled(generation, y))
                            })
                        };
                        if let Some(message) = message {
                            let _ = proxy.send_event(message);
                        }
                    }
                }
                Ok(())
            }));
            browser.add_WebMessageReceived(&handler, &mut 0)
        })
    }
    .map_err(|error| error.to_string())
}

fn attach_native_accelerators(
    view: &WebView,
    proxy: EventLoopProxy<Message>,
    generation: u64,
) -> Result<(), String> {
    use webview2_com::{
        AcceleratorKeyPressedEventHandler,
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_F6, VK_SHIFT,
    };
    use wry::WebViewExtWindows;

    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = Default::default();
        let mut key = 0;
        unsafe {
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                return Ok(());
            }
            args.VirtualKey(&mut key)?;
            let ctrl = GetKeyState(VK_CONTROL.into()) < 0;
            let shift = GetKeyState(VK_SHIFT.into()) < 0;
            let message = match (key, ctrl, shift) {
                (0x4c, true, false) => Message::FocusField(generation),
                (0x54, true, false) => Message::NativeCommand(generation, "new"),
                (0x57, true, false) => Message::NativeCommand(generation, "close"),
                (key, false, false) if key == u32::from(VK_F6) => Message::FocusField(generation),
                _ => return Ok(()),
            };
            args.SetHandled(true)?;
            let mut physical = Default::default();
            args.PhysicalKeyStatus(&mut physical)?;
            if !physical.WasKeyDown.as_bool() {
                let _ = proxy.send_event(message);
            }
        }
        Ok(())
    }));
    unsafe {
        view.controller()
            .add_AcceleratorKeyPressed(&handler, &mut 0)
    }
    .map_err(|error| error.to_string())
}
