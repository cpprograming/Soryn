use std::path::PathBuf;
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use url::Url;
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

use crate::{
    tabs::Tabs,
    trail::{Step, Trail},
};

const BAR: f64 = 82.0;
const TOOLBAR_URL: &str = "http://soryn-ui.localhost/";

enum Message {
    Command(String),
    Ready,
    Loaded(u64, String),
    Popup(u64, String),
}

struct Browser {
    window: Window,
    toolbar: WebView,
    page: Option<WebView>,
    context: WebContext,
    proxy: EventLoopProxy<Message>,
    tabs: Tabs,
    session: PathBuf,
    generation: u64,
    status: String,
}

pub fn run(address: Option<&str>) -> Result<(), String> {
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    let proxy = events.create_proxy();
    let directory = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or("Kein Soryn-Datenordner")?
        .join("Soryn");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let session = directory.join("chromium-tabs.txt");
    let tabs = std::fs::read_to_string(&session)
        .ok()
        .and_then(|text| Tabs::restore(&text))
        .unwrap_or_default();
    let window = WindowBuilder::new()
        .with_title("Soryn")
        .with_inner_size(LogicalSize::new(1100.0, 760.0))
        .build(&events)
        .map_err(|error| error.to_string())?;
    let (toolbar_bounds, _) = bounds(&window);
    let mut context = WebContext::new(Some(directory.join("chromium")));
    let commands = proxy.clone();
    let toolbar = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("soryn-ui".into(), |_, _| {
            let html = include_bytes!("chromium-toolbar.html");
            let mut response = wry::http::Response::new(std::borrow::Cow::Borrowed(&html[..]));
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
        .map_err(|error| error.to_string())?;

    let mut browser = Browser {
        window,
        toolbar,
        page: None,
        context,
        proxy,
        tabs,
        session,
        generation: 0,
        status: String::new(),
    };
    if let Some(address) = address {
        browser.visit(parse_input(address)?);
    }
    browser.show()?;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let result = match event {
            Event::UserEvent(Message::Command(command)) => browser.command(&command),
            Event::UserEvent(Message::Ready) => {
                let _ = browser.toolbar.focus();
                browser.refresh()
            }
            Event::UserEvent(Message::Loaded(generation, address))
                if generation == browser.generation =>
            {
                if let Ok(url) = Url::parse(&address) {
                    browser.visit(url);
                }
                browser.save().and_then(|()| browser.refresh())
            }
            Event::UserEvent(Message::Popup(generation, address))
                if generation == browser.generation =>
            {
                match Url::parse(&address) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => {
                        browser.new_tab(Some(url))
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
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => browser.resize(),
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
    fn visit(&mut self, url: Url) {
        if allowed(&url) && self.tabs.trail().current_url() != Some(&url) {
            self.tabs.trail_mut().visit(url);
        }
    }

    fn new_tab(&mut self, url: Option<Url>) -> Result<(), String> {
        let mut trail = Trail::default();
        if let Some(url) = url.filter(allowed) {
            trail.visit(url);
        }
        self.tabs.add(trail);
        self.show()
    }

    fn show(&mut self) -> Result<(), String> {
        self.page = None;
        self.generation += 1;
        self.status.clear();
        let generation = self.generation;
        let url = self.tabs.trail().current_url().filter(|url| allowed(url));
        if let Some(url) = url.filter(|url| url.as_str() != "about:blank") {
            let initial_url = url.clone();
            let load = self.proxy.clone();
            let popup = self.proxy.clone();
            let view = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(url.as_str())
                .with_bounds(bounds(&self.window).1)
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
            self.page = Some(view);
        } else {
            let _ = self.toolbar.focus();
        }
        self.save()?;
        self.refresh()
    }

    fn command(&mut self, command: &str) -> Result<(), String> {
        if let Some(input) = command.strip_prefix("open:") {
            if input.trim().is_empty() {
                return Ok(());
            }
            let url = parse_input(input)?;
            if !allowed(&url) {
                return Err("Diese Adresse kann Soryn nicht öffnen.".into());
            }
            self.visit(url);
        } else if let Some(index) = command.strip_prefix("tab:") {
            if !index.parse().is_ok_and(|index| self.tabs.switch(index)) {
                return Ok(());
            }
        } else {
            match command {
                "new" => return self.new_tab(None),
                "close" => {
                    self.tabs.close(self.tabs.active());
                }
                "back" => {
                    if self.tabs.trail_mut().step(Step::Back).is_none() {
                        return Ok(());
                    }
                }
                "forward" => {
                    if self.tabs.trail_mut().step(Step::Forward).is_none() {
                        return Ok(());
                    }
                }
                "reload" => {
                    if let Some(view) = &self.page {
                        return view
                            .evaluate_script("location.reload()")
                            .map_err(|error| error.to_string());
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        self.show()
    }

    fn refresh(&self) -> Result<(), String> {
        let mut state = url::form_urlencoded::Serializer::new(String::new());
        state
            .append_pair("active", &self.tabs.active().to_string())
            .append_pair("status", &self.status);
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
                if index == self.tabs.active() {
                    state.append_pair("url", url);
                }
            }
        }
        // Form-URL-Encoding keeps the argument ASCII and escapes quotes.
        let encoded = state.finish();
        self.toolbar
            .evaluate_script(&format!("window.update?.('{encoded}')"))
            .map_err(|error| error.to_string())
    }

    fn resize(&self) -> Result<(), String> {
        let (bar, page) = bounds(&self.window);
        self.toolbar
            .set_bounds(bar)
            .map_err(|error| error.to_string())?;
        if let Some(view) = &self.page {
            view.set_bounds(page).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let temporary = self
            .session
            .with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temporary, self.tabs.save())
            .and_then(|()| std::fs::rename(temporary, &self.session))
            .map_err(|error| error.to_string())
    }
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
