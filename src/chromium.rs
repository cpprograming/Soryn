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
    FocusTabs(u64),
    NativeCommand(u64, &'static str),
    PageTitle(u64, Url, String),
    CheckTab(u64, u64, String, bool, Option<f32>),
    Scrolled(u64, f32),
    WindowChanged,
    Loaded(u64, String),
    Popup(u64, String),
    SaveLink(u64, String),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchEngine {
    DuckDuckGo,
    Yahoo,
}

impl SearchEngine {
    fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Yahoo => "Yahoo",
        }
    }
}

struct Browser {
    search_engine: SearchEngine,
    search_engine_path: PathBuf,
    window: Window,
    toolbar: Toolbar,
    page: Option<WebView>,
    context: WebContext,
    proxy: EventLoopProxy<Message>,
    tabs: Tabs,
    session: PathBuf,
    bookmarks_path: PathBuf,
    search_metrics_path: PathBuf,
    bookmarks: Vec<Bookmark>,
    generation: u64,
    status: String,
    minimized: bool,
    page_bounds: Option<Rect>,
    confirm_tab: Option<(String, Instant)>,
    queued_tab: Option<(usize, Instant)>,
    tab_check: u64,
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
    let search_metrics_path = directory.join("search-metrics-v1.txt");
    let search_engine_path = directory.join("search-engine.txt");
    let search_engine = match std::fs::read_to_string(&search_engine_path)
        .as_deref()
        .map(str::trim)
    {
        Ok("Yahoo") => SearchEngine::Yahoo,
        _ => SearchEngine::DuckDuckGo,
    };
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
    let (toolbar_bounds, _) = bounds(&window, native);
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
        search_metrics_path,
        search_engine,
        search_engine_path,
        bookmarks,
        generation: 0,
        status: String::new(),
        minimized: false,
        page_bounds: None,
        confirm_tab: None,
        queued_tab: None,
        tab_check: 0,
        restore_scroll: None,
    };
    if let Some(address) = address {
        browser.visit(parse_input(address, browser.search_engine)?.0);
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
            Event::UserEvent(Message::CheckTab(generation, check, command, safe, scroll))
                if generation == browser.generation && check == browser.tab_check =>
            {
                if let Some(y) = scroll {
                    browser.tabs.trail_mut().set_scroll(y);
                }
                if browser.queued_tab.is_some() {
                    Ok(())
                } else if safe {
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
            Event::UserEvent(Message::FocusTabs(generation))
                if generation == browser.generation =>
            {
                if let Toolbar::Native(toolbar) = &browser.toolbar {
                    toolbar.open_tabs();
                }
                Ok(())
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
            Event::UserEvent(Message::SaveLink(generation, address))
                if generation == browser.generation =>
            {
                match Url::parse(&address) {
                    Ok(url)
                        if bookmark_url(&url)
                            && !browser.bookmarks.iter().any(|mark| mark.url == url) =>
                    {
                        let title = url.host_str().unwrap_or("Lesezeichen").to_owned();
                        browser.update_bookmark(url, &title)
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
        let result = result.and_then(|()| {
            if matches!(*flow, ControlFlow::ExitWithCode(_)) {
                return Ok(());
            }
            if let Some((index, deadline)) = browser.queued_tab {
                if Instant::now() >= deadline {
                    browser.queued_tab = None;
                    browser.check_command(&format!("tab:{index}"))?;
                } else {
                    *flow = ControlFlow::WaitUntil(deadline);
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            eprintln!("soryn: {error}");
            browser.status = error;
            let _ = browser.refresh();
        }
    });
}

fn bounds(window: &Window, native: bool) -> (Rect, Rect) {
    let size = window.inner_size();
    let height = if native { 0.0 } else { BAR };
    let bar = ((height * window.scale_factor()).round() as u32).min(size.height);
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
        self.page_bounds = None;
        self.generation += 1;
        self.queued_tab = None;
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
            let page_bounds = bounds(&self.window, matches!(self.toolbar, Toolbar::Native(_))).1;
            let view = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(url.as_str())
                .with_bounds(page_bounds)
                .with_focused(
                    !matches!(&self.toolbar, Toolbar::Native(toolbar) if toolbar.is_editing()),
                )
                .with_initialization_script(if matches!(self.toolbar, Toolbar::Native(_)) {
                    "window.sorynNative = true;"
                } else {
                    ""
                })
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
            self.page_bounds = Some(page_bounds);
            if let Toolbar::Native(toolbar) = &self.toolbar {
                toolbar.raise();
            }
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
        if let Some(index) = command
            .strip_prefix("close-tab:")
            .and_then(|index| index.parse::<usize>().ok())
        {
            if index == self.tabs.active() {
                return self.request_command("close");
            }
            if index < self.tabs.len() {
                self.queued_tab = None;
                self.tab_check += 1;
                self.tabs.close(index);
                self.save()?;
                self.refresh()?;
                if let Toolbar::Native(toolbar) = &self.toolbar {
                    if let Some(input) = toolbar.tab_query() {
                        return self.preview_field(&input);
                    }
                }
            }
            return Ok(());
        }
        if command == "reopen" && !self.tabs.can_reopen() {
            return Ok(());
        }
        if command == "recent" {
            let recent = (0..self.tabs.len())
                .filter(|&index| index != self.tabs.active())
                .filter_map(|index| self.tabs.get(index).map(|tab| (index, tab)))
                .filter(|(_, tab)| {
                    tab.trail
                        .current_url()
                        .is_some_and(|url| url.as_str() != "about:blank")
                })
                .max_by_key(|(_, tab)| tab.seen);
            if let Some((index, _)) = recent {
                return self.request_command(&format!("tab:{index}"));
            }
            self.status = "Kein anderer besuchter Tab".into();
            return self.refresh();
        }
        if let Some(input) = command.strip_prefix("field:") {
            return self.submit_field(input);
        }
        if let Some(input) = command.strip_prefix("preview:") {
            return self.preview_field(input);
        }
        if let Some(index) = command
            .strip_prefix("tab:")
            .and_then(|value| value.parse::<usize>().ok())
        {
            if index < self.tabs.len() {
                self.tab_check += 1;
                self.queued_tab = (index != self.tabs.active())
                    .then(|| (index, Instant::now() + Duration::from_millis(65)));
            }
            return Ok(());
        }
        if matches!(
            command,
            "new"
                | "close"
                | "reopen"
                | "home"
                | "back"
                | "forward"
                | "branch-prev"
                | "branch-next"
        ) || command.starts_with("open:")
            || command.starts_with("bookmark:")
            || command.starts_with("history:")
            || command.starts_with("link:")
        {
            self.queued_tab = None;
            self.tab_check += 1;
        }
        self.check_command(command)
    }

    fn check_command(&mut self, command: &str) -> Result<(), String> {
        let changes_tab = match command {
            "new" | "close" | "reopen" | "home" => true,
            _ => command
                .strip_prefix("tab:")
                .and_then(|index| index.parse::<usize>().ok())
                .is_some_and(|index| index < self.tabs.len() && index != self.tabs.active()),
        };
        if let Some(view) = self
            .page
            .as_ref()
            .filter(|_| changes_tab || command.starts_with("history:"))
        {
            let confirmed = self.confirm_tab.take().is_some_and(|(previous, time)| {
                previous == command && time.elapsed() < Duration::from_secs(8)
            });
            if !confirmed {
                let proxy = self.proxy.clone();
                let generation = self.generation;
                let check = self.tab_check;
                let command = command.to_owned();
                return view
                    .evaluate_script_with_callback(
                        "String(window.sorynAccess?.('safe-to-leave') === true) + ',' + Math.max(0, Math.round(window.scrollY))",
                        move |answer| {
                            let (safe, scroll) = answer.trim_matches('"').split_once(',').unwrap_or(("", ""));
                            let scroll = scroll.parse::<f32>().ok().filter(|y| (0.0..=100_000_000.0).contains(y));
                            let _ = proxy.send_event(Message::CheckTab(
                                generation,
                                check,
                                command.clone(),
                                safe == "true",
                                scroll,
                            ));
                        },
                    )
                    .map_err(|error| error.to_string());
            }
        }
        self.command(command)
    }

    fn command(&mut self, command: &str) -> Result<(), String> {
        if let Some(id) = command
            .strip_prefix("history:")
            .and_then(|id| id.parse().ok())
        {
            return if self.tabs.trail_mut().jump(id) {
                self.show()
            } else {
                Ok(())
            };
        }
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
            let (url, _) = parse_input(input, self.search_engine)?;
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
                "home" => {
                    if self.visit(Url::parse("about:blank").map_err(|error| error.to_string())?) {
                        return self.show();
                    }
                    return self.toolbar.open_field();
                }
                "close" => {
                    self.tabs.close(self.tabs.active());
                    if let Toolbar::Native(toolbar) = &self.toolbar {
                        toolbar.close_field();
                    }
                }
                "reopen" => {
                    if !self.tabs.reopen() {
                        return Ok(());
                    }
                    if let Toolbar::Native(toolbar) = &self.toolbar {
                        toolbar.close_field();
                    }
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
                    if let Toolbar::Native(toolbar) = &self.toolbar {
                        if command == "hints" {
                            toolbar.render_trail(self.tabs.trail());
                        } else {
                            toolbar.close_field();
                        }
                    }
                    if let Some(view) = &self.page {
                        let action = if command == "hints" { "show" } else { "hide" };
                        view.evaluate_script(&format!("window.sorynAccess?.('{action}')"))
                            .map_err(|error| error.to_string())?;
                    }
                    return Ok(());
                }
                "page-focus" => {
                    if let Toolbar::Native(toolbar) = &self.toolbar {
                        if self.page.is_some() {
                            toolbar.close_field();
                        } else {
                            toolbar.open_field();
                        }
                    }
                    if let Some(view) = &self.page {
                        view.focus().map_err(|error| error.to_string())?;
                    }
                    return Ok(());
                }
                "mark" => return self.toggle_bookmark(),
                "search-picker" => {
                    if let Toolbar::Native(toolbar) = &self.toolbar {
                        toolbar.search_picker(self.search_engine.name());
                    }
                    return Ok(());
                }
                "search-yahoo" | "search-duckduckgo" => {
                    let engine = if command == "search-yahoo" {
                        SearchEngine::Yahoo
                    } else {
                        SearchEngine::DuckDuckGo
                    };
                    write_profile(&self.search_engine_path, engine.name())?;
                    self.search_engine = engine;
                    self.status = format!("Suchmaschine: {}", engine.name());
                    return self.refresh();
                }
                "stats" | "stats-on" | "stats-off" => return self.search_metrics(command),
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

    fn read_search_metrics(&self) -> Result<Option<[u64; 3]>, String> {
        let text = match std::fs::read_to_string(&self.search_metrics_path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let mut lines = text.lines();
        let mut count = |provider: &str| {
            lines
                .next()
                .and_then(|line| line.strip_prefix(provider))
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(|| "Suchstatistik konnte nicht gelesen werden".to_owned())
        };
        let duck = count("DuckDuckGo\t")?;
        let video = count("YouTube\t")?;
        let yahoo = lines
            .next()
            .map(|line| {
                line.strip_prefix("Yahoo\t")
                    .and_then(|value| value.parse::<u64>().ok())
                    .ok_or_else(|| "Suchstatistik konnte nicht gelesen werden".to_owned())
            })
            .transpose()?
            .unwrap_or(0);
        Ok(Some([duck, video, yahoo]))
    }

    fn write_search_metrics(&self, counts: [u64; 3]) -> Result<(), String> {
        write_profile(
            &self.search_metrics_path,
            format!(
                "DuckDuckGo\t{}\nYouTube\t{}\nYahoo\t{}\n",
                counts[0], counts[1], counts[2]
            ),
        )
    }

    fn search_metrics(&mut self, command: &str) -> Result<(), String> {
        if command == "stats-off" {
            match std::fs::remove_file(&self.search_metrics_path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
        } else if command == "stats-on" && self.read_search_metrics()?.is_none() {
            self.write_search_metrics([0, 0, 0])?;
        }
        self.status = match self.read_search_metrics()? {
            Some([web, video, yahoo]) => {
                format!("Suchstatistik · DuckDuckGo {web} · Yahoo {yahoo} · YouTube {video}")
            }
            None => "Suchstatistik aus · /statistik-an aktiviert sie lokal".into(),
        };
        self.refresh()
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
        let title = self
            .tabs
            .trail()
            .current_title()
            .or_else(|| url.host_str())
            .unwrap_or("Lesezeichen");
        let title = title.to_owned();
        self.update_bookmark(url, &title)
    }

    fn update_bookmark(&mut self, url: Url, title: &str) -> Result<(), String> {
        let existing = self.bookmarks.iter().position(|mark| mark.url == url);
        if existing.is_none() && self.bookmarks.len() >= 1000 {
            return Err("Es sind bereits 1.000 Lesezeichen gespeichert.".into());
        }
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
                    let address = url.map_or("", Url::as_str);
                    let searchable = self.tabs.group_names().get(&tab.group).map_or_else(
                        || std::borrow::Cow::Borrowed(address),
                        |group| std::borrow::Cow::Owned(format!("{address} {group}")),
                    );
                    query
                        .matches(index, label, &searchable)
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
            if let Toolbar::Native(toolbar) = &self.toolbar {
                let original_input = input;
                let input = input.trim();
                let (_, provider) = parse_input(input, self.search_engine)?;
                let search = provider.is_some();
                let action = (
                    format!("field:{input}"),
                    match provider {
                        Some(1) => "Mit YouTube suchen".into(),
                        Some(_) => format!("Mit {} suchen", self.search_engine.name()),
                        None => "Adresse öffnen".into(),
                    },
                    input.to_owned(),
                );
                let mut rows = Vec::new();
                if !search {
                    rows.push(action.clone());
                }
                for (id, title) in self
                    .search_field(SearchMode::Tabs, input)
                    .into_iter()
                    .take(6)
                {
                    let url = self.tabs.get(id).and_then(|tab| tab.trail.current_url());
                    rows.push((
                        format!("tab:{id}"),
                        format!("Tab · {title}"),
                        url.map_or_else(String::new, Url::to_string),
                    ));
                }
                for (id, title) in self
                    .search_field(SearchMode::Bookmarks, input)
                    .into_iter()
                    .take(6)
                {
                    rows.push((
                        format!("bookmark:{id}"),
                        format!("Lesezeichen · {title}"),
                        self.bookmarks[id].url.to_string(),
                    ));
                }
                let query = Query::new(SearchMode::Bookmarks, input);
                rows.extend(
                    self.tabs
                        .trail()
                        .lines()
                        .into_iter()
                        .rev()
                        .filter_map(|line| {
                            let url = line.url.as_str();
                            let title = line.title.unwrap_or(url);
                            query.matches(line.id, title, url).then(|| {
                                (
                                    format!("history:{}", line.id),
                                    format!("Verlauf · {title}"),
                                    url.to_owned(),
                                )
                            })
                        })
                        .take(8),
                );
                if search {
                    rows.push(action);
                }
                toolbar.preview_combined(original_input, rows);
            }
            return Ok(());
        };
        let hits = self.search_field(mode, query);
        if let Toolbar::Native(toolbar) = &self.toolbar {
            let prefix = if mode == SearchMode::Tabs {
                "tab"
            } else {
                "bookmark"
            };
            toolbar.preview(input, prefix, &hits, |index| {
                if prefix == "tab" {
                    self.tabs.get(index).map_or((String::new(), 0), |tab| {
                        (
                            tab.trail
                                .current_url()
                                .map_or_else(String::new, Url::to_string),
                            tab.group,
                        )
                    })
                } else {
                    (
                        self.bookmarks
                            .get(index)
                            .map_or_else(String::new, |mark| mark.url.to_string()),
                        0,
                    )
                }
            });
            return Ok(());
        }
        let mut state = url::form_urlencoded::Serializer::new(String::new());
        state.append_pair("input", input);
        for (index, title) in hits {
            state
                .append_pair("index", &index.to_string())
                .append_pair("title", title);
        }
        if let Toolbar::Web(view) = &self.toolbar {
            view.evaluate_script(&format!("window.showFieldResults?.('{}')", state.finish()))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn submit_field(&mut self, input: &str) -> Result<(), String> {
        match field::parse(input) {
            Action::GroupName(name) => {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                if name.is_empty() || name.chars().count() > 40 {
                    self.status = "Gruppenname eingeben: /gruppe Name (max. 40 Zeichen)".into();
                } else {
                    self.tabs.rename_active_group(name.clone());
                    self.save()?;
                    self.status = format!("Tabgruppe: {name}");
                }
                self.refresh()
            }
            Action::Nothing => Ok(()),
            Action::Help => {
                self.status = "← → Spur · ↑ ↓ Abzweig · @ Tabs · # Lesezeichen · /merken".into();
                self.refresh()
            }
            Action::Command(command) => self.request_command(command),
            Action::Link(number) => self.command(&format!("link:{number}")),
            Action::Address(address) => {
                self.command("hide-hints")?;
                let (destination, provider) = parse_input(address, self.search_engine)?;
                if !allowed(&destination) {
                    return Err("Diese Adresse kann Soryn nicht öffnen.".into());
                }
                if self.visit(destination) {
                    self.show()?;
                } else {
                    self.reload()?;
                }
                if let Some(provider) = provider {
                    if let Ok(Some(mut counts)) = self.read_search_metrics() {
                        counts[provider] = counts[provider].saturating_add(1);
                        let _ = self.write_search_metrics(counts);
                    }
                }
                Ok(())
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
        let label = |index| {
            self.tabs.get(index).map(|tab| {
                let url = tab
                    .trail
                    .current_url()
                    .filter(|url| allowed(url))
                    .map_or("", Url::as_str);
                let name = tab
                    .trail
                    .current_title()
                    .or_else(|| tab.trail.current_url().and_then(Url::host_str))
                    .filter(|text| !text.is_empty())
                    .unwrap_or("Neuer Tab");
                (name, url)
            })
        };
        let active = self.tabs.active();
        let address = label(active).map_or("", |(_, url)| url);
        let marked = self
            .bookmarks
            .iter()
            .any(|mark| Some(&mark.url) == self.tabs.trail().current_url());
        match &self.toolbar {
            Toolbar::Native(toolbar) => {
                let labels: Vec<_> = (0..self.tabs.len())
                    .filter_map(|index| label(index).map(|(name, _)| name))
                    .collect();
                toolbar.render(&labels, active, address, &self.status, marked);
                toolbar.set_group_names(self.tabs.group_names());
                toolbar.render_trail(self.tabs.trail());
                Ok(())
            }
            Toolbar::Web(view) => {
                let mut state = url::form_urlencoded::Serializer::new(String::new());
                state
                    .append_pair("active", &active.to_string())
                    .append_pair("status", &self.status)
                    .append_pair("marked", if marked { "true" } else { "false" })
                    .append_pair("url", address);
                for (title, url) in (0..self.tabs.len()).filter_map(label) {
                    state.append_pair("tab", title).append_pair("tab-url", url);
                }
                // Encode before interpolating the state into a script literal.
                view.evaluate_script(&format!("window.update?.('{}')", state.finish()))
                    .map_err(|error| error.to_string())
            }
        }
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
        let (bar, page) = bounds(&self.window, matches!(self.toolbar, Toolbar::Native(_)));
        self.toolbar.resize(&self.window, bar)?;
        if let Some(view) = self
            .page
            .as_ref()
            .filter(|_| self.page_bounds != Some(page))
        {
            view.set_bounds(page).map_err(|error| error.to_string())?;
            self.page_bounds = Some(page);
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

fn parse_input(input: &str, engine: SearchEngine) -> Result<(Url, Option<usize>), String> {
    let input = input.trim();
    let path = std::path::Path::new(input);
    if path.is_file() {
        let full = path.canonicalize().map_err(|e| e.to_string())?;
        return Url::from_file_path(full)
            .map(|url| (url, None))
            .map_err(|()| "ungültiger Dateipfad".into());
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
        .map(|url| (url, Some(1)))
        .map_err(|e| e.to_string());
    }
    // Ohne Punkt oder mit Leerzeichen ist es eine Suche.
    let host = input.split(['/', ':']).next().unwrap_or("");
    let is_address =
        !input.contains(char::is_whitespace) && (host.contains('.') || host == "localhost");
    if !has_scheme && !is_address {
        let (endpoint, key, index) = match engine {
            SearchEngine::DuckDuckGo => ("https://html.duckduckgo.com/html/", "q", 0),
            SearchEngine::Yahoo => ("https://search.yahoo.com/search", "p", 2),
        };
        return Url::parse_with_params(endpoint, [(key, input)])
            .map(|url| (url, Some(index)))
            .map_err(|e| e.to_string());
    }
    let full = if has_scheme {
        input.to_string()
    } else {
        format!("https://{input}")
    };
    Url::parse(&full)
        .map(|url| (url, None))
        .map_err(|e| format!("ungültige Adresse: {e}"))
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
                        } else if text == "focus-tabs" {
                            Some(Message::FocusTabs(generation))
                        } else if text == "reopen-tab" {
                            Some(Message::NativeCommand(generation, "reopen"))
                        } else if text == "close-tab" {
                            Some(Message::NativeCommand(generation, "close"))
                        } else if text == "dismiss-field" {
                            Some(Message::NativeCommand(generation, "hide-hints"))
                        } else if text == "back" {
                            Some(Message::NativeCommand(generation, "back"))
                        } else if text == "forward" {
                            Some(Message::NativeCommand(generation, "forward"))
                        } else if let Some(url) = text.strip_prefix("wheel-tab:") {
                            Some(Message::Popup(generation, url.to_owned()))
                        } else if let Some(url) = text.strip_prefix("wheel-save:") {
                            Some(Message::SaveLink(generation, url.to_owned()))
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
                (0x54, true, true) => Message::NativeCommand(generation, "reopen"),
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
