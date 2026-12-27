//! Fenster, Eingaben und Ausgabe (winit + softbuffer, ohne GPU).

use crate::bookmarks;
use crate::browser::{Browser, Edit, BAR, TAB_BUTTONS};
use crate::cache;
use crate::fetch;
use crate::filter::{self, Blocker};
use crate::finder::{self, Target};
use crate::history::{self, Visit};
use crate::later;
use crate::load::{self, Loaded, Post};
use crate::output;
use crate::passwords::Passwords;
use crate::tabs::Tabs;
use crate::trail::{Step, Trail};
use crate::vault::Cost;
use crate::wheel::{Way, Wheel};
use crate::youtube;
use noryx::dom::ScriptSource;
use noryx::js::{Request, Response};
use noryx::layout::Image;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Icon, Window, WindowId};
use zeroize::{Zeroize, Zeroizing};

/// Was aus dem Hintergrund zurückkommt.
enum Message {
    Loaded(Box<Done>),
    /// Antwort auf eine Anfrage der Seite mit dieser Nummer.
    Answer(u64, u32, Result<Response, String>),
    /// Die Skripte der gezeigten Seite und wie viele blockiert wurden.
    Scripts(u64, Vec<String>, usize),
    Image(u64, String, Option<Image>),
}

/// So viele Anfragen einer Seite laufen höchstens gleichzeitig.
const PARALLEL: usize = 6;
/// Bilder gleichzeitig; mehr würde nur die Speicherspitze heben.
const PARALLEL_IMAGES: usize = 4;

struct Done {
    request: u64,
    url: Url,
    /// Neue Station in der Spur (nicht beim Gehen oder Neuladen).
    visit: bool,
    result: Result<Loaded, String>,
}

struct Screen {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    browser: Browser,
    screen: Option<Screen>,
    proxy: EventLoopProxy<Message>,
    /// Wird im Hintergrund eingelesen, damit das Fenster sofort erscheint.
    blocker: Arc<OnceLock<Blocker>>,
    start: String,
    /// Nummer der neuesten Anfrage; ältere Antworten werden verworfen.
    request: u64,
    /// Ziel einer noch ladenden, neuen Station.
    pending: Option<Url>,
    /// Wozu die Vorschläge gerade berechnet sind.
    query: String,
    /// Meldung, die das nächste Laden überdauern soll.
    notice: Option<String>,
    /// Nur während einer Suche im Speicher.
    visits: Option<Vec<Visit>>,
    /// Anfragen der Seite, die noch warten, und wie viele gerade laufen.
    queue: std::collections::VecDeque<(u64, Request)>,
    running: usize,
    images_running: usize,
    /// Die Seite wartet noch auf Skripte und ist noch nicht gemerkt.
    remember: bool,
    /// Formulardaten für das nächste Laden.
    post: Option<Post>,
    /// `js aus` schaltet JavaScript ab.
    js: bool,
    /// Hilfe durch Halten der Leertaste.
    holding: bool,
    /// Das offene YouTube-Fenster (ein eigener Prozess).
    video: Option<std::process::Child>,
    passwords: Option<Passwords>,
    clipboard: Option<arboard::Clipboard>,
    /// Wann die Zwischenablage wieder geleert wird und was darin liegen soll.
    clear_clipboard: Option<(Instant, Zeroizing<String>)>,
    mouse: (f32, f32),
    modifiers: ModifiersState,
    error: Option<String>,
}

pub fn run(start: &str) -> Result<(), String> {
    let event_loop = EventLoop::<Message>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    // Nur arbeiten, wenn etwas passiert: keine CPU-Last im Leerlauf.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        browser: Browser::new(),
        screen: None,
        proxy: event_loop.create_proxy(),
        blocker: Arc::default(),
        start: start.to_string(),
        request: 0,
        pending: None,
        query: String::new(),
        notice: None,
        visits: None,
        holding: false,
        post: None,
        queue: Default::default(),
        running: 0,
        images_running: 0,
        remember: false,
        js: filter::data_directory().is_none_or(|d| !d.join("js.aus").exists()),
        video: None,
        passwords: filter::data_directory().map(|d| Passwords::new(&d, Cost::default())),
        clipboard: None,
        clear_clipboard: None,
        mouse: (0.0, 0.0),
        modifiers: ModifiersState::empty(),
        error: None,
    };
    if let Some(tabs) = session_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|text| Tabs::restore(&text))
    {
        app.browser.tabs = tabs;
    }
    app.tidy();
    let blocker = app.blocker.clone();
    std::thread::spawn(move || {
        blocker.get_or_init(Blocker::load);
    });
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    // Beim Beenden kein Passwort in der Zwischenablage zurücklassen.
    app.wipe_clipboard();
    app.close_video();
    app.browser.remember_scroll();
    app.save_session();
    app.error.map_or(Ok(()), Err)
}

/// So lange bleibt ein nicht angesehener Tab offen.
const KEEP: u64 = 3 * 24 * 60 * 60;

/// Hier stehen die offenen Tabs für den nächsten Start.
fn session_file() -> Option<std::path::PathBuf> {
    Some(filter::data_directory()?.join("tabs.txt"))
}

impl App {
    /// Lange nicht Angesehenes wandert nach „Später“.
    fn tidy(&mut self) {
        let Some(folder) = filter::data_directory() else {
            return;
        };
        let old = self.browser.tabs.tidy(KEEP);
        if old.is_empty() {
            return;
        }
        let count = old.len();
        // Ohne Speicherplatz für die Liste bleibt nur die Meldung.
        let message = match later::add(&folder, old) {
            Ok(()) if count == 1 => "Ein alter Tab liegt unter „später“.".into(),
            Ok(()) => format!("{count} alte Tabs liegen unter „später“."),
            Err(e) => format!("„Später“ nicht gespeichert: {e}"),
        };
        self.browser.message = Some(message.clone());
        self.notice = Some(message);
        self.save_session();
    }

    /// Passt die Vorschläge an das Getippte an.
    fn suggest(&mut self) {
        let browser = &self.browser;
        let searching = !browser.secret && browser.prompt.is_none() && browser.picker.is_none();
        let query = match &browser.input {
            Some(input) if searching => input.clone(),
            _ => String::new(),
        };
        if browser.input.is_none() {
            self.visits = None;
        }
        if query == self.query && browser.input.is_some() {
            return;
        }
        self.browser.choice = None;
        self.browser.suggestions.clear();
        if let (Some(folder), true) = (filter::data_directory(), query.trim().len() >= 2) {
            let visits = self.visits.get_or_insert_with(|| history::load(&folder));
            self.browser.suggestions = finder::find(
                &query,
                &self.browser.tabs,
                &crate::bookmarks::all(&folder),
                &later::load(&folder),
                visits,
            );
        }
        self.query = query;
    }

    /// Führt einen gewählten Vorschlag aus.
    fn choose(&mut self, index: usize) {
        if index >= self.browser.suggestions.len() {
            return;
        }
        let suggestion = self.browser.suggestions.swap_remove(index);
        self.browser.suggestions.clear();
        match suggestion.target {
            Target::Tab(tab) => {
                self.browser.input = None;
                self.switch_tab(tab);
            }
            Target::Url(url) => match Url::parse(&url) {
                Ok(url) => self.navigate(url),
                Err(e) => self.browser.message = Some(e.to_string()),
            },
            Target::Command(command) => {
                self.browser.input = Some(command.to_string());
                // Fehlt noch eine Angabe, bleibt das Feld offen.
                if !command.ends_with(' ') {
                    self.submit();
                }
            }
        }
    }

    /// `hilfe`, `später`, `vergessen` und `merken`.
    fn own_command(&mut self, command: &str) -> bool {
        let folder = filter::data_directory();
        match command {
            "hilfe" | "?" => self.browser.help = true,
            "js aus" | "js an" => {
                self.js = command == "js an";
                if let Some(folder) = &folder {
                    let marker = folder.join("js.aus");
                    if self.js {
                        let _ = std::fs::remove_file(marker);
                    } else if let Err(e) = crate::vault::write_private(&marker, b"") {
                        self.browser.message = Some(e);
                    }
                }
                self.browser.input = None;
                self.reload();
                self.notice = Some(if self.js {
                    "JavaScript ist an.".into()
                } else {
                    "JavaScript ist aus.".into()
                });
            }
            "später" => {
                if let Some(folder) = &folder {
                    self.browser
                        .show_internal(&later::overview(&later::load(folder)));
                }
            }
            "speicher aus" | "speicher an" | "speicher leeren" => {
                let result = folder
                    .ok_or("Kein Ordner gefunden.".to_string())
                    .and_then(|f| match command {
                        "speicher leeren" => cache::clear(&f),
                        _ => cache::set_enabled(&f, command == "speicher an"),
                    });
                self.browser.message = Some(match (result, command) {
                    (Ok(()), "speicher leeren") => "Zwischenspeicher geleert.".into(),
                    (Ok(()), "speicher an") => "Zwischenspeicher ist an.".into(),
                    (Ok(()), _) => "Zwischenspeicher ist aus und geleert.".into(),
                    (Err(e), _) => e,
                });
            }
            "vergessen" => {
                self.browser.message =
                    Some("Löscht Gelesenes, „Später“ und den Zwischenspeicher. Zum Bestätigen: vergessen ja".into());
            }
            "vergessen ja" | "merken aus" | "merken an" => {
                let result = folder
                    .ok_or("Kein Ordner gefunden.".to_string())
                    .and_then(|f| match command {
                        "vergessen ja" => {
                            load::forget_cookies();
                            history::forget(&f)
                                .and_then(|()| later::clear(&f))
                                .and_then(|()| cache::clear(&f))
                        }
                        _ => history::remember(&f, command == "merken an"),
                    });
                self.visits = None;
                self.browser.message = Some(match result {
                    Ok(()) if command == "vergessen ja" => "Vergessen.".into(),
                    Ok(()) if command == "merken an" => "Gelesenes wird wieder gemerkt.".into(),
                    Ok(()) => "Gelesenes wird nicht mehr gemerkt.".into(),
                    Err(e) => e,
                });
            }
            _ => return false,
        }
        self.browser.input = None;
        self.redraw();
        true
    }

    fn save_session(&self) {
        if let Some(file) = session_file() {
            // Ohne gespeicherte Tabs läuft der Browser trotzdem.
            let _ = crate::vault::write_private(&file, self.browser.tabs.save().as_bytes());
        }
    }

    /// Vor dem Verlassen eines Tabs: Lesestelle und Ladeziel festhalten.
    fn leave_tab(&mut self) {
        self.browser.remember_scroll();
        if let Some(url) = self.pending.take() {
            self.browser.tabs.trail_mut().visit(url);
        }
        self.request += 1;
        self.browser.loading = false;
    }

    /// Lädt, was im aktiven Tab zuletzt zu sehen war.
    fn show_tab(&mut self) {
        match self.browser.tabs.trail().current_url().cloned() {
            Some(url) => {
                self.browser.clear(url.clone());
                if youtube::is_youtube(&url) {
                    self.open_video(&url);
                } else {
                    self.open(url, false);
                }
            }
            None => {
                let url = Url::parse("about:start").expect("feste Adresse");
                self.browser.clear(url.clone());
                self.open(url, true);
            }
        }
        self.save_session();
    }

    fn switch_tab(&mut self, index: usize) {
        if index < self.browser.tabs.len() && index != self.browser.tabs.active() {
            self.leave_tab();
            self.browser.tabs.switch(index);
            self.show_tab();
        }
    }

    fn new_tab(&mut self) {
        self.close_picker();
        self.leave_tab();
        self.browser.tabs.add(Trail::default());
        self.show_tab();
        self.browser.input = Some(String::new());
    }

    fn open_wheel(&mut self) {
        let (width, height, _) = self.size();
        let (x, y) = self.mouse;
        // Nicht über der Leiste, der Tab-Liste oder einer Passwortfrage.
        if y < BAR || self.browser.secret || self.browser.picker.is_some() {
            return;
        }
        let link = self
            .browser
            .link_at(x, y, width.floor())
            .and_then(|h| h.url);
        self.close_field();
        self.browser.help = false;
        self.browser.wheel = Some(Wheel::new((x, y), link, (0.0, BAR, width, height)));
        self.redraw();
    }

    /// Rechte Taste losgelassen: gezogen heißt gewählt, sonst bleibt das Rad.
    fn release_wheel(&mut self) {
        let (x, y) = self.mouse;
        let Some(wheel) = &mut self.browser.wheel else {
            return;
        };
        if wheel.stays {
            return;
        }
        match wheel.dragged(x, y) {
            Some(way) => self.use_wheel(Some(way)),
            None => wheel.stays = true,
        }
    }

    /// Schließt das Rad und tut, was gewählt wurde.
    fn use_wheel(&mut self, way: Option<Way>) {
        let Some(wheel) = self.browser.wheel.take() else {
            return;
        };
        match (way, wheel.link) {
            (None, _) => {}
            (Some(Way::Left), _) => self.step(Step::Back),
            (Some(Way::Right), None) => self.step(Step::Forward),
            (Some(Way::Up), None) => self.open_picker(),
            (Some(Way::Down), None) => self.browser.input = Some(String::new()),
            (Some(Way::Up), Some(url)) => self.open_behind(url),
            (Some(Way::Right), Some(url)) => self.keep_for_later(&url),
            (Some(Way::Down), Some(url)) => self.copy_link(&url),
        }
        self.redraw();
    }

    fn keep_for_later(&mut self, url: &Url) {
        let entry = (url.to_string(), crate::tabs::address(url).to_string());
        let kept = filter::data_directory().map(|folder| later::add(&folder, vec![entry]));
        self.browser.message = Some(match kept {
            Some(Ok(())) => "Unter „später“ gemerkt.".into(),
            _ => "Nicht gespeichert.".into(),
        });
    }

    fn copy_link(&mut self, url: &Url) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let clipboard = self.clipboard.as_mut();
        let copied = clipboard.is_some_and(|c| c.set_text(url.as_str()).is_ok());
        self.browser.message = Some(if copied {
            "Link kopiert.".into()
        } else {
            "Keine Zwischenablage verfügbar.".into()
        });
    }

    /// Ein Tab im Hintergrund lädt erst, wenn man ihn ansieht.
    fn open_behind(&mut self, url: Url) {
        let mut trail = Trail::default();
        trail.visit(url);
        self.browser.tabs.add_behind(trail);
        self.browser.message = Some("In neuem Tab gemerkt.".into());
        self.save_session();
        self.redraw();
    }

    fn close_tab(&mut self, index: usize) {
        if index == self.browser.tabs.active() {
            self.leave_tab();
        }
        if self.browser.tabs.close(index) {
            self.show_tab();
        }
        self.save_session();
        self.redraw();
    }

    fn open_picker(&mut self) {
        self.close_field();
        self.tidy();
        self.browser.picker = Some(self.browser.tabs.active());
        self.browser.prompt = Some("Tab suchen: Name oder Nummer");
        self.browser.input = Some(String::new());
        self.redraw();
    }

    fn close_picker(&mut self) {
        if self.browser.picker.take().is_some() {
            self.close_field();
        }
    }

    /// Tasten, solange die Tab-Liste offen ist.
    fn picker_key(&mut self, key: Key<&str>, text: Option<&str>) {
        let selected = self.browser.picker.unwrap_or(0);
        let count = self
            .browser
            .tabs
            .matches(self.browser.input.as_deref().unwrap_or(""))
            .len();
        match key {
            Key::Named(NamedKey::Escape | NamedKey::Tab) => self.close_picker(),
            Key::Named(NamedKey::Enter) => {
                let tab = self.browser.picked();
                self.close_picker();
                if let Some(tab) = tab {
                    self.switch_tab(tab);
                }
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.browser.picker = Some(selected.saturating_sub(1));
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.browser.picker = Some((selected + 1).min(count.saturating_sub(1)));
            }
            Key::Named(NamedKey::Delete) => {
                if let Some(tab) = self.browser.picked() {
                    self.close_tab(tab);
                }
            }
            other => {
                if let Some(input) = &mut self.browser.input {
                    if other == Key::Named(NamedKey::Backspace) {
                        input.pop();
                    } else if let Some(text) = text {
                        input.extend(text.chars().filter(|c| !c.is_control()));
                    }
                    self.browser.picker = Some(0);
                }
            }
        }
    }

    /// `foto`, `foto ganz`, `drucken` und `drucken DATEI.pdf`.
    fn output_command(&mut self, command: &str) {
        let (width, height, _) = self.size();
        // Für die ganze Seite und den Druck fehlen noch die Bilder weiter unten.
        if command != "foto" {
            let blocker = self.browser.blocking.then(|| self.blocker.clone());
            let blocker = blocker.as_deref().map(|b| b.get_or_init(Blocker::load));
            self.browser
                .load_images_now(width, output::MAX_HEIGHT, blocker);
        }
        let result = match command {
            "foto" | "foto ganz" => output::screenshot(
                &mut self.browser,
                width as usize,
                height as usize,
                command == "foto ganz",
            )
            .map(|path| format!("Foto: {}", path.display())),
            _ => output::print_document(&mut self.browser).and_then(|pdf| {
                match command.strip_prefix("drucken ") {
                    Some(target) => {
                        let target = crate::files::user_path(target);
                        crate::files::write_new(&target, &pdf)?;
                        Ok(format!("PDF: {}", target.display()))
                    }
                    None => {
                        let folder = filter::data_directory().ok_or("Kein Ordner gefunden.")?;
                        output::send_to_printer(&pdf, &folder)
                    }
                }
            }),
        };
        self.browser.message = Some(result.unwrap_or_else(|message| message));
        self.redraw();
    }

    /// Lädt im Hintergrund, damit das Fenster bedienbar bleibt.
    fn open(&mut self, url: Url, visit: bool) {
        self.request += 1;
        self.browser.loading = true;
        self.pending = visit.then(|| url.clone());
        let (request, proxy) = (self.request, self.proxy.clone());
        let js = self.js;
        let post = self.post.take();
        let blocker = self.browser.blocking.then(|| self.blocker.clone());
        std::thread::spawn(move || {
            let blocker = blocker.as_deref().map(|b| b.get_or_init(Blocker::load));
            let result = load::load(&url, blocker, js, post.as_ref());
            // Schlägt nur fehl, wenn das Fenster schon zu ist.
            let _ = proxy.send_event(Message::Loaded(Box::new(Done {
                request,
                url,
                visit,
                result,
            })));
        });
        self.redraw();
    }

    /// Höchstens ein Videofenster, damit der Speicher begrenzt bleibt.
    fn open_video(&mut self, url: &Url) {
        self.close_video();
        // Das Videoprogramm liegt neben dem Browser.
        let name = format!("soryn-video{}", std::env::consts::EXE_SUFFIX);
        let child = std::env::current_exe().and_then(|program| {
            let mut command = std::process::Command::new(program.with_file_name(name));
            command.arg(url.as_str());
            if let Some(folder) = filter::data_directory() {
                command.env("SORYN_VIDEO_DATA", folder.join("youtube"));
            }
            command.spawn()
        });
        self.browser.message = Some(match child {
            Ok(child) => {
                self.video = Some(child);
                "YouTube läuft in einem eigenen Fenster.".into()
            }
            Err(e) => format!("Videofenster startet nicht: {e}"),
        });
        self.redraw();
    }

    fn close_video(&mut self) {
        if let Some(mut child) = self.video.take() {
            // Schlägt nur fehl, wenn das Fenster schon zu ist.
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn navigate(&mut self, url: Url) {
        self.browser.input = None;
        if youtube::is_youtube(&url) {
            // Formulardaten dürfen nicht beim nächsten Ziel landen.
            self.post = None;
            self.open_video(&url);
            return;
        }
        self.browser.remember_scroll();
        self.open(url, true);
    }

    /// Nach Skripten: Titel nachziehen und gewünschte Wechsel ausführen.
    fn after_script(&mut self) {
        let number = self.browser.page_number();
        let requests = self.browser.take_requests();
        self.queue.extend(requests.into_iter().map(|r| (number, r)));
        self.send_requests();
        if let Some(screen) = &self.screen {
            screen.window.set_title(&self.browser.title());
        }
        if let Some((url, post)) = self.browser.take_navigation() {
            self.post = post;
            self.navigate(url);
        }
        self.redraw();
    }

    fn fetch_scripts(&mut self, later: Vec<ScriptSource>) {
        let number = self.browser.page_number();
        let (page, proxy) = (self.browser.url.clone(), self.proxy.clone());
        let blocker = self.browser.blocking.then(|| self.blocker.clone());
        std::thread::spawn(move || {
            let blocker = blocker.as_deref().map(|b| b.get_or_init(Blocker::load));
            let (scripts, blocked) = load::scripts(&page, later, blocker);
            let _ = proxy.send_event(Message::Scripts(number, scripts, blocked));
        });
    }

    /// Merkt sich die Seite, um sie später wiederzufinden.
    fn remember_page(&mut self) {
        let Some(folder) = filter::data_directory() else {
            return;
        };
        let url = self.browser.url.to_string();
        let title = self.browser.page_title().unwrap_or_default();
        let text = self.browser.page_text(history::TEXT);
        // Die Seite ist wichtiger als der Eintrag zum Wiederfinden.
        let _ = history::record(&folder, &url, &title, &text)
            .and_then(|()| later::remove(&folder, &url));
    }

    /// Holt die Bilder, die gerade zu sehen sind.
    fn fetch_images(&mut self, width: f32, height: f32) {
        let free = PARALLEL_IMAGES.saturating_sub(self.images_running);
        if free == 0 || self.browser.loading {
            return;
        }
        let number = self.browser.page_number();
        for src in self.browser.wanted_images(width, height, free) {
            self.images_running += 1;
            let (page, proxy) = (self.browser.url.clone(), self.proxy.clone());
            let blocker = self.browser.blocking.then(|| self.blocker.clone());
            std::thread::spawn(move || {
                let blocker = blocker.as_deref().map(|b| b.get_or_init(Blocker::load));
                let image = load::image(&page, &src, blocker);
                let _ = proxy.send_event(Message::Image(number, src, image));
            });
        }
    }

    fn send_requests(&mut self) {
        let current = self.browser.page_number();
        self.queue.retain(|(number, _)| *number == current);
        while self.running < PARALLEL {
            let Some((number, request)) = self.queue.pop_front() else {
                break;
            };
            self.running += 1;
            let (page, proxy) = (self.browser.url.clone(), self.proxy.clone());
            let blocker = self.browser.blocking.then(|| self.blocker.clone());
            std::thread::spawn(move || {
                let blocker = blocker.as_deref().map(|b| b.get_or_init(Blocker::load));
                let id = request.id;
                let answer = fetch::request(&page, request, blocker);
                let _ = proxy.send_event(Message::Answer(number, id, answer));
            });
        }
    }

    fn step(&mut self, step: Step) {
        self.browser.remember_scroll();
        if let Some(url) = self.browser.tabs.trail_mut().step(step) {
            self.open(url, false);
        }
    }

    fn reload(&mut self) {
        self.browser.remember_scroll();
        self.open(self.browser.url.clone(), false);
    }

    fn submit(&mut self) {
        self.browser.message = None;
        let input = Zeroizing::new(self.browser.input.clone().unwrap_or_default());
        if self.passwords.as_ref().is_some_and(|p| p.wants(&input)) {
            self.password_input(&input);
            return;
        }
        if bookmarks::wants(&input) {
            self.browser.input = None;
            self.bookmark(&input);
            return;
        }
        let command = input.trim();
        if self.own_command(command) {
            return;
        }
        let prints =
            command == "drucken" || command.starts_with("drucken ") && command.ends_with(".pdf");
        if command == "foto" || command == "foto ganz" || prints {
            self.browser.input = None;
            self.output_command(command);
            return;
        }
        let (width, height, _) = self.size();
        match self.browser.submit(width.floor(), height) {
            Some(Ok(hit)) => {
                if let Some(url) = self.browser.activate(hit) {
                    self.navigate(url);
                }
                self.after_script();
            }
            Some(Err(message)) => {
                let url = self.browser.url.clone();
                self.browser.show_error(url, &message);
            }
            None => {}
        }
    }

    fn bookmark(&mut self, command: &str) {
        let Some(folder) = filter::data_directory() else {
            self.browser.message = Some("Kein Ordner zum Speichern gefunden.".into());
            return;
        };
        let title = self
            .browser
            .tabs
            .trail()
            .current_title()
            .unwrap_or_default();
        match bookmarks::command(&folder, command, (self.browser.url.as_str(), title)) {
            Ok(reply) => {
                if let Some(html) = &reply.page {
                    self.browser.show_internal(html);
                }
                self.browser.message = reply.message;
            }
            Err(message) => self.browser.message = Some(message),
        }
        self.redraw();
    }

    fn password_input(&mut self, input: &str) {
        let Some(passwords) = &mut self.passwords else {
            return;
        };
        match passwords.submit(input) {
            Ok(outcome) => {
                if let Some(html) = &outcome.page {
                    self.browser.show_internal(html);
                }
                self.browser.message = outcome.message;
                if outcome.close && self.browser.internal {
                    self.reload();
                }
                if let Some(secret) = outcome.copy {
                    self.copy(secret);
                }
            }
            Err(message) => self.browser.message = Some(message),
        }
        self.sync_field();
    }

    /// Das Feld bleibt offen, solange der Passwort-Manager etwas fragt.
    fn sync_field(&mut self) {
        self.browser.picker = None;
        let Some(passwords) = &self.passwords else {
            return;
        };
        self.browser.prompt = passwords.prompt();
        self.browser.secret = passwords.secret();
        if let Some(input) = &mut self.browser.input {
            input.zeroize();
        }
        self.browser.input = passwords.secret().then(String::new);
    }

    fn close_field(&mut self) {
        if let Some(passwords) = &mut self.passwords {
            passwords.cancel();
        }
        self.sync_field();
    }

    fn copy(&mut self, secret: Zeroizing<String>) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let copied = self
            .clipboard
            .as_mut()
            .is_some_and(|c| c.set_text(secret.as_str()).is_ok());
        self.browser.message = Some(if copied {
            self.clear_clipboard = Some((Instant::now() + Duration::from_secs(30), secret));
            "Kopiert, wird in 30 Sekunden gelöscht.".into()
        } else {
            "Keine Zwischenablage verfügbar.".into()
        });
    }

    /// Leert die Zwischenablage, falls dort noch unser Passwort liegt.
    fn wipe_clipboard(&mut self) {
        let Some((_, secret)) = self.clear_clipboard.take() else {
            return;
        };
        if let Some(clipboard) = &mut self.clipboard {
            if clipboard.get_text().is_ok_and(|t| t == *secret) {
                let _ = clipboard.clear();
            }
        }
    }

    fn redraw(&self) {
        if let Some(screen) = &self.screen {
            screen.window.request_redraw();
        }
    }

    /// Fenstergröße in logischen Pixeln und Skalierungsfaktor.
    fn size(&self) -> (f32, f32, f32) {
        let Some(screen) = &self.screen else {
            return (1.0, 1.0, 1.0);
        };
        let scale = screen.window.scale_factor();
        let size = screen.window.inner_size().to_logical::<f32>(scale);
        (size.width.max(1.0), size.height.max(1.0), scale as f32)
    }

    fn scroll(&mut self, delta: f32) {
        let (width, height, _) = self.size();
        self.browser.scroll_by(delta, width.floor(), height);
        self.redraw();
    }

    fn draw(&mut self) -> Result<(), softbuffer::SoftBufferError> {
        let (width, height, scale) = self.size();
        let Some(screen) = &mut self.screen else {
            return Ok(());
        };
        let physical = screen.window.inner_size();
        let (Some(w), Some(h)) = (
            NonZeroU32::new(physical.width),
            NonZeroU32::new(physical.height),
        ) else {
            return Ok(());
        };
        screen.surface.resize(w, h)?;
        let mut buffer = screen.surface.buffer_mut()?;
        let (lw, lh) = (width as usize, height as usize);
        if scale == 1.0 && lw * lh == buffer.len() {
            self.browser.draw(&mut noryx::Canvas {
                pixels: &mut buffer,
                width: lw,
                height: lh,
            });
        } else {
            // Hochauflösende Bildschirme: vorerst hochskalieren.
            let mut pixels = vec![0u32; lw * lh];
            self.browser.draw(&mut noryx::Canvas {
                pixels: &mut pixels,
                width: lw,
                height: lh,
            });
            for (y, row) in buffer.chunks_mut(w.get() as usize).enumerate() {
                let sy = ((y as f32 / scale) as usize).min(lh - 1);
                for (x, pixel) in row.iter_mut().enumerate() {
                    let sx = ((x as f32 / scale) as usize).min(lw - 1);
                    *pixel = pixels[sy * lw + sx];
                }
            }
        }
        buffer.present()
    }

    fn paste(&mut self) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let text = self.clipboard.as_mut().and_then(|c| c.get_text().ok());
        if let (Some(text), Some(input)) = (text.map(Zeroizing::new), &mut self.browser.input) {
            input.extend(text.chars().filter(|c| !c.is_control()));
        }
    }

    /// Tasten für ein Eingabefeld der Seite. `false`: nicht dafür bestimmt.
    fn field_key(&mut self, key: Key<&str>, text: Option<&str>) -> bool {
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        let free = self.browser.input.is_none() && self.browser.picker.is_none();
        if !free || self.modifiers.alt_key() || self.browser.focused().is_none() {
            return false;
        }
        match key {
            Key::Character("v") if command => {
                if self.clipboard.is_none() {
                    self.clipboard = arboard::Clipboard::new().ok();
                }
                let text = self.clipboard.as_mut().and_then(|c| c.get_text().ok());
                if let Some(text) = text.map(Zeroizing::new) {
                    self.browser.edit(Edit::Type(&text));
                }
            }
            _ if command => return false,
            Key::Named(NamedKey::Escape) => self.browser.edit(Edit::Leave),
            Key::Named(NamedKey::Enter) => self.browser.edit(Edit::Enter),
            Key::Named(NamedKey::Backspace) => self.browser.edit(Edit::Backspace),
            Key::Named(NamedKey::Tab) => {
                let back = self.modifiers.shift_key();
                self.browser.edit(Edit::Tab(back));
            }
            _ => match text {
                Some(text) => self.browser.edit(Edit::Type(text)),
                // Blättern geht weiterhin.
                None => return false,
            },
        }
        self.after_script();
        true
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: Key, text: Option<&str>) {
        if self.field_key(key.as_ref(), text) {
            return;
        }
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        let (_, height, _) = self.size();
        // Während einer Passwortfrage keine Tab-Befehle.
        if !self.browser.secret {
            let (active, count) = (self.browser.tabs.active(), self.browser.tabs.len());
            let shift = self.modifiers.shift_key();
            let handled = match key.as_ref() {
                Key::Character("t") if command => {
                    self.new_tab();
                    true
                }
                Key::Character("w") if command => {
                    self.close_picker();
                    self.close_tab(active);
                    true
                }
                Key::Named(NamedKey::Tab) if command => {
                    self.close_picker();
                    let step = if shift { count - 1 } else { 1 };
                    self.switch_tab((active + step) % count);
                    true
                }
                Key::Character(digit) if command => digit
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .map(|n| self.switch_tab(n))
                    .is_some(),
                _ if self.browser.picker.is_some() && !command => {
                    self.picker_key(key.as_ref(), text);
                    true
                }
                Key::Named(NamedKey::Tab) => {
                    self.open_picker();
                    true
                }
                _ => false,
            };
            if handled {
                self.redraw();
                return;
            }
        }
        match key.as_ref() {
            Key::Character("s") if command && !self.browser.secret => self.output_command("foto"),
            // Erst noch Enter, damit nichts versehentlich gedruckt wird.
            Key::Character("p") if command && !self.browser.secret => {
                self.close_picker();
                self.browser.input = Some("drucken".into());
            }
            Key::Character("l") if command => {
                self.browser.blur();
                self.close_picker();
                self.browser.input = Some(String::new());
            }
            Key::Character("r") if command => self.reload(),
            // Blocker aus- und einschalten, falls eine Seite kaputt aussieht.
            Key::Character("b") if command => {
                self.browser.blocking = !self.browser.blocking;
                self.reload();
            }
            Key::Character("d") if command && !self.browser.secret => self.bookmark("lz +"),
            Key::Character("q") if command => event_loop.exit(),
            Key::Named(NamedKey::F5) => self.reload(),
            _ if self.browser.input.is_some() => match key.as_ref() {
                Key::Named(NamedKey::Escape) => self.close_field(),
                Key::Named(NamedKey::Enter) => match self.browser.choice {
                    Some(index) => self.choose(index),
                    None => self.submit(),
                },
                // Mit Vorschlägen wählen die Pfeile darin aus.
                Key::Named(NamedKey::ArrowDown) if !self.browser.suggestions.is_empty() => {
                    let last = self.browser.suggestions.len() - 1;
                    self.browser.choice =
                        Some(self.browser.choice.map_or(0, |c| (c + 1).min(last)));
                }
                Key::Named(NamedKey::ArrowUp) if !self.browser.suggestions.is_empty() => {
                    self.browser.choice = self.browser.choice.and_then(|c| c.checked_sub(1));
                }
                Key::Character("v") if command => self.paste(),
                // Während einer Passwortfrage keine Spur-Sprünge.
                Key::Named(
                    NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown,
                ) if self.browser.secret => {}
                // Bei offenem Feld führen die Pfeile durch die Spur.
                Key::Named(NamedKey::ArrowLeft) => self.step(Step::Back),
                Key::Named(NamedKey::ArrowRight) => self.step(Step::Forward),
                Key::Named(NamedKey::ArrowUp) => self.step(Step::PreviousBranch),
                Key::Named(NamedKey::ArrowDown) => self.step(Step::NextBranch),
                other => {
                    if let Some(input) = &mut self.browser.input {
                        if other == Key::Named(NamedKey::Backspace) {
                            input.pop();
                        } else if let Some(text) = text.filter(|_| !command) {
                            input.extend(text.chars().filter(|c| !c.is_control()));
                        }
                    }
                }
            },
            Key::Named(NamedKey::Space) => self.browser.input = Some(String::new()),
            Key::Character("+") => self.browser.zoom(1.2),
            Key::Character("-") => self.browser.zoom(1.0 / 1.2),
            Key::Named(NamedKey::ArrowLeft) if self.modifiers.alt_key() => self.step(Step::Back),
            Key::Named(NamedKey::ArrowRight) if self.modifiers.alt_key() => {
                self.step(Step::Forward)
            }
            Key::Named(NamedKey::ArrowDown) => self.scroll(40.0),
            Key::Named(NamedKey::ArrowUp) => self.scroll(-40.0),
            Key::Named(NamedKey::PageDown) => self.scroll(height - BAR - 40.0),
            Key::Named(NamedKey::PageUp) => self.scroll(-(height - BAR - 40.0)),
            Key::Named(NamedKey::Home) => self.scroll(f32::MIN),
            Key::Named(NamedKey::End) => self.scroll(f32::MAX),
            _ => {}
        }
        self.redraw();
    }
}

/// Das Fenstersymbol (Windows und Linux/X11).
fn icon() -> Option<Icon> {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?;
    let (width, height) = (image.width(), image.height());
    Icon::from_rgba(image.into_rgba8().into_raw(), width, height).ok()
}

impl ApplicationHandler<Message> for App {
    /// Zwischenablage leeren und Tresor sperren, wenn es Zeit ist.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.clear_clipboard.as_ref().is_some_and(|c| c.0 <= now) {
            self.wipe_clipboard();
        }
        let lock = self.passwords.as_ref().and_then(Passwords::deadline);
        if lock.is_some_and(|d| d <= now) {
            if let Some(passwords) = &mut self.passwords {
                passwords.lock();
            }
            self.sync_field();
            if self.browser.internal {
                self.reload();
            }
            self.redraw();
        }
        if self.browser.script_deadline().is_some_and(|d| d <= now) {
            self.browser.tick();
            self.after_script();
        }
        let next = [
            self.browser.script_deadline(),
            self.clear_clipboard.as_ref().map(|c| c.0),
            self.passwords.as_ref().and_then(Passwords::deadline),
        ];
        event_loop.set_control_flow(match next.into_iter().flatten().min() {
            Some(time) => ControlFlow::WaitUntil(time),
            None => ControlFlow::Wait,
        });
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Soryn")
            .with_window_icon(icon())
            .with_inner_size(LogicalSize::new(1000.0, 700.0));
        let screen = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())
            .and_then(|window| {
                let window = Rc::new(window);
                let context =
                    softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
                let surface = softbuffer::Surface::new(&context, window.clone())
                    .map_err(|e| e.to_string())?;
                Ok(Screen { window, surface })
            });
        match screen {
            Ok(screen) => {
                self.screen = Some(screen);
                let start = std::mem::take(&mut self.start);
                let restored = self.browser.tabs.trail().current_url().is_some();
                if restored {
                    if start == "about:start" {
                        self.show_tab();
                        return;
                    }
                    // Eine mitgegebene Adresse kommt in einen neuen Tab.
                    self.browser.tabs.add(Trail::default());
                }
                match load::parse_input(&start) {
                    Ok(url) => self.navigate(url),
                    Err(message) => {
                        let url = self.browser.url.clone();
                        self.browser.show_error(url, &message);
                    }
                }
            }
            Err(message) => {
                self.error = Some(message);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, message: Message) {
        let done = match message {
            Message::Loaded(done) => *done,
            Message::Scripts(number, scripts, blocked) => {
                if number == self.browser.page_number() {
                    self.browser.blocked += blocked;
                    self.browser.run_scripts(&scripts);
                    self.after_script();
                    // Erst jetzt steht alles da, was man wiederfinden will.
                    if std::mem::take(&mut self.remember) {
                        let title = self.browser.page_title();
                        self.browser.tabs.trail_mut().set_title(title);
                        self.remember_page();
                    }
                }
                return;
            }
            Message::Image(number, src, image) => {
                self.images_running = self.images_running.saturating_sub(1);
                self.browser.image_arrived(number, src, image);
                self.redraw();
                return;
            }
            Message::Answer(number, id, answer) => {
                self.running = self.running.saturating_sub(1);
                self.browser.respond(number, id, answer);
                self.after_script();
                return;
            }
        };
        if done.request != self.request {
            return;
        }
        self.pending = None;
        self.browser.wheel = None;
        let loaded_new = done.visit && done.result.is_ok();
        if done.visit {
            let url = done.result.as_ref().map_or(&done.url, |l| &l.url);
            self.browser.tabs.trail_mut().visit(url.clone());
        }
        // Während fremder Code läuft, soll kein offener Tresor im Speicher sein.
        if done.result.as_ref().is_ok_and(|l| l.scripted) {
            if let Some(passwords) = &mut self.passwords {
                passwords.lock();
            }
        }
        // Beim Zurückkehren dort weiterlesen, wo man war.
        let resume = (!done.visit).then(|| self.browser.tabs.trail().scroll());
        let mut waits = false;
        match done.result {
            Ok(mut loaded) => {
                let later = std::mem::take(&mut loaded.later);
                self.browser.show(loaded);
                waits = !later.is_empty();
                if waits {
                    self.fetch_scripts(later);
                }
            }
            Err(message) => self.browser.show_error(done.url, &message),
        }
        self.browser.message = self.notice.take();
        let title = self.browser.page_title();
        self.browser.tabs.trail_mut().set_title(title);
        if let Some(scroll) = resume {
            self.browser.scroll = scroll;
            self.scroll(0.0);
        }
        self.remember = loaded_new && waits;
        if loaded_new && !waits {
            self.remember_page();
        }
        self.save_session();
        self.after_script();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.browser.wheel = None;
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.error = Some(error.to_string());
                    event_loop.exit();
                }
                // Erst zeigen, dann die sichtbaren Bilder holen.
                let (width, height, _) = self.size();
                self.fetch_images(width.floor(), height);
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::MouseWheel { delta, .. } => {
                self.browser.wheel = None;
                let scale = self.size().2;
                if self.browser.picker.is_some() {
                    // Die Liste folgt der Auswahl.
                    let down = match delta {
                        MouseScrollDelta::LineDelta(_, lines) => lines < 0.0,
                        MouseScrollDelta::PixelDelta(p) => p.y < 0.0,
                    };
                    let key = if down {
                        NamedKey::ArrowDown
                    } else {
                        NamedKey::ArrowUp
                    };
                    self.picker_key(Key::Named(key), None);
                    self.redraw();
                    return;
                }
                self.scroll(match delta {
                    MouseScrollDelta::LineDelta(_, lines) => -lines * 48.0,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / scale,
                });
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (width, _, scale) = self.size();
                self.mouse = (position.x as f32 / scale, position.y as f32 / scale);
                let (x, y) = self.mouse;
                if let Some(wheel) = &mut self.browser.wheel {
                    if wheel.moved(x, y) {
                        self.redraw();
                    }
                    return;
                }
                let link = self.browser.link_at(x, y, width.floor()).is_some();
                if let Some(screen) = &self.screen {
                    screen.window.set_cursor(if link {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    });
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => match state {
                ElementState::Pressed if self.browser.wheel.is_none() => self.open_wheel(),
                // Nochmal rechts schließt ein stehendes Rad.
                ElementState::Pressed => self.use_wheel(None),
                ElementState::Released => self.release_wheel(),
            },
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: button @ (MouseButton::Left | MouseButton::Middle),
                ..
            } => {
                let (width, height, _) = self.size();
                let (x, y) = self.mouse;
                let behind = button == MouseButton::Middle || self.modifiers.control_key();
                self.browser.help = false;
                if let Some(wheel) = &self.browser.wheel {
                    let way = wheel.at(x, y);
                    self.use_wheel(way);
                    return;
                }
                if let Some(index) = self.browser.suggestion_at(y) {
                    self.choose(index);
                    self.suggest();
                    self.redraw();
                } else if y >= BAR && self.browser.picker.is_some() {
                    match self.browser.picker_hit(x, y, width.floor(), height) {
                        Some((tab, true)) => self.close_tab(tab),
                        Some((tab, false)) => {
                            self.close_picker();
                            self.switch_tab(tab);
                        }
                        None => {}
                    }
                    self.redraw();
                } else if y < BAR && x >= width - 30.0 && !self.browser.secret {
                    self.new_tab();
                } else if y < BAR && x >= width - TAB_BUTTONS && !self.browser.secret {
                    if self.browser.picker.is_some() {
                        self.close_picker();
                    } else {
                        self.open_picker();
                    }
                    self.redraw();
                } else if y < BAR {
                    self.close_picker();
                    self.browser.blur();
                    if x < 40.0 {
                        self.step(Step::Back);
                    } else if !self.browser.secret {
                        self.browser.input = Some(String::new());
                        self.redraw();
                    }
                } else if let Some(hit) = self.browser.link_at(x, y, width.floor()) {
                    match hit.url.clone() {
                        Some(url) if behind => self.open_behind(url),
                        _ => {
                            if let Some(url) = self.browser.activate(hit) {
                                self.navigate(url);
                            }
                            self.after_script();
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let escape = event.logical_key == Key::Named(NamedKey::Escape);
                if self.browser.wheel.take().is_some() && escape {
                    self.redraw();
                    return;
                }
                let space = event.logical_key == Key::Named(NamedKey::Space);
                let empty = self
                    .browser
                    .input
                    .as_ref()
                    .is_some_and(|i| i.trim().is_empty());
                if space && event.repeat && empty {
                    // Lange gehalten: Hilfe statt Leerzeichen.
                    self.holding = !self.browser.secret && self.browser.picker.is_none();
                    self.browser.help = self.holding;
                } else {
                    self.browser.help = false;
                    self.key(event_loop, event.logical_key, event.text.as_deref());
                    self.suggest();
                }
                self.redraw();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == Key::Named(NamedKey::Space) && self.holding =>
            {
                self.holding = false;
                self.browser.help = false;
                self.redraw();
            }
            _ => {}
        }
    }
}
