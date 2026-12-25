//! Das YouTube-Fenster, ein eigenes Programm: So lädt der Browser selbst nie
//! die große Web-Ansicht des Systems.
//!
//! Aufruf durch Soryn: `soryn-video ADRESSE`.

#[path = "../youtube.rs"]
mod youtube;

use std::process::ExitCode;
use url::Url;
use youtube::is_youtube;

/// Ordner für Anmeldung und Einstellungen, von Soryn vorgegeben.
const DATA: &str = "SORYN_VIDEO_DATA";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--fenster", address] => window(address),
        ["--schlaf", address] => sleeping(address),
        [address] => supervise(address),
        _ => Err("Aufruf: soryn-video ADRESSE".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("soryn-video: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Der Aufpasser: startet abwechselnd das Videofenster und, solange es
/// schläft, ein leeres Platzhalterfenster. Nur ein beendeter Prozess gibt den
/// Speicher der Web-Ansicht wirklich frei.
fn supervise(address: &str) -> Result<(), String> {
    let mut address = address.to_string();
    loop {
        let Some(next) = start("--fenster", &address)? else {
            return Ok(());
        };
        address = next;
        if start("--schlaf", &address)?.is_none() {
            return Ok(());
        }
    }
}

/// Startet einen Teilprozess und wartet. `Some(adresse)` heißt: weitermachen.
fn start(mode: &str, address: &str) -> Result<Option<String>, String> {
    use std::process::{Command, Stdio};
    let mut child = std::env::current_exe()
        .and_then(|program| {
            Command::new(program)
                .args([mode, address])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
        })
        .map_err(|e| e.to_string())?;
    // Bleibt offen, solange der Aufpasser lebt (siehe `watch_parent`).
    let _pipe = child.stdin.take();
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .find_map(|line| line.strip_prefix(NEXT))
        .map(str::to_string))
}

const NEXT: &str = "WEITER ";

/// Beendet den Teilprozess, wenn der Aufpasser verschwindet.
fn watch_parent() {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
}

fn hand_over(url: &Url) {
    use std::io::Write;
    let mut out = std::io::stdout();
    // Schlägt nur fehl, wenn der Aufpasser schon weg ist.
    let _ = writeln!(out, "{NEXT}{url}").and_then(|()| out.flush());
}

/// Das leere, minimierte Fenster; holt man es hoch, geht das Video weiter.
fn sleeping(address: &str) -> Result<(), String> {
    use std::time::{Duration, Instant};
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;

    let url = Url::parse(address).map_err(|e| e.to_string())?;
    watch_parent();
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Video schläft – Soryn")
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    window.set_minimized(true);
    let mut was_minimized = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        if window.is_minimized() {
            was_minimized = true;
        } else if was_minimized {
            hand_over(&url);
            *control_flow = ControlFlow::Exit;
        }
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    })
}

/// Adresse, die ein Video an derselben Stelle wieder öffnet.
fn resume_at(mut url: Url, seconds: u64) -> Url {
    if seconds > 0 && url.path() == "/watch" {
        let others: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(name, _)| name != "t")
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(others)
            .append_pair("t", &format!("{seconds}s"));
    }
    url
}

enum Signal {
    Title(String),
    /// Antwort der Seite: Abspielstelle in Sekunden, `-1` wenn etwas läuft.
    Position(String),
}

fn view(
    context: &mut wry::WebContext,
    window: &tao::window::Window,
    url: &Url,
    proxy: tao::event_loop::EventLoopProxy<Signal>,
) -> Result<wry::WebView, String> {
    use wry::{NewWindowResponse, WebViewBuilder};

    let builder = WebViewBuilder::new_with_web_context(context)
        .with_url(url.as_str())
        .with_navigation_handler(|to| to.starts_with("https://") || to.starts_with("about:"))
        // Keine zusätzlichen Fenster: jedes kostet Speicher.
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_document_title_changed_handler(move |title| {
            let _ = proxy.send_event(Signal::Title(title));
        });

    #[cfg(any(windows, target_os = "macos"))]
    let webview = builder.build(window);
    #[cfg(not(any(windows, target_os = "macos")))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let area = window.default_vbox().ok_or("kein GTK-Fenster")?;
        builder.build_gtk(area)
    };
    webview.map_err(|e| format!("Keine Web-Ansicht verfügbar: {e}"))
}

fn window(address: &str) -> Result<(), String> {
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;

    let url = Url::parse(address).map_err(|e| e.to_string())?;
    if !is_youtube(&url) {
        return Err("Das Videofenster öffnet nur YouTube.".into());
    }
    let event_loop = EventLoopBuilder::<Signal>::with_user_event().build();
    watch_parent();
    let window = WindowBuilder::new()
        .with_title("YouTube – Soryn")
        .with_inner_size(LogicalSize::new(1100.0, 720.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;

    // Anmeldung und Einstellungen bleiben im Soryn-Ordner erhalten.
    let folder = std::env::var_os(DATA).map(std::path::PathBuf::from);
    let mut context = wry::WebContext::new(folder);
    let proxy = event_loop.create_proxy();
    let webview = view(&mut context, &window, &url, proxy.clone())?;

    // Schlafmodus: so lange minimiert, bis die Web-Ansicht entfernt wird.
    let patience = std::env::var("SORYN_VIDEO_SLEEP")
        .ok()
        .and_then(|v| v.parse().ok())
        .map_or(Duration::from_secs(60), Duration::from_secs);
    let check = (patience / 4).max(Duration::from_millis(500));
    let mut minimized_since: Option<Instant> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + check);
        if !window.is_minimized() {
            minimized_since = None;
        } else if minimized_since.get_or_insert_with(Instant::now).elapsed() >= patience {
            let answer = proxy.clone();
            // Nur schlafen, wenn nichts abgespielt wird.
            let _ = webview.evaluate_script_with_callback(
                "(()=>{const v=document.querySelector('video');\
                 return !v?0:v.paused?Math.floor(v.currentTime):-1})()",
                move |value| {
                    let _ = answer.send_event(Signal::Position(value));
                },
            );
            minimized_since = Some(Instant::now());
        }
        match event {
            Event::UserEvent(Signal::Title(title)) => window.set_title(&format!("{title} – Soryn")),
            Event::UserEvent(Signal::Position(value)) => {
                let position = value.trim().parse::<u64>();
                if let (Ok(seconds), true) = (position, window.is_minimized()) {
                    let current = webview.url().ok().and_then(|u| Url::parse(&u).ok());
                    if let Some(current) = current.filter(is_youtube) {
                        hand_over(&resume_at(current, seconds));
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuming_keeps_the_video_and_sets_the_time() {
        let url = Url::parse("https://www.youtube.com/watch?v=abc&t=5s").unwrap();
        assert_eq!(
            resume_at(url.clone(), 90).as_str(),
            "https://www.youtube.com/watch?v=abc&t=90s"
        );
        assert_eq!(resume_at(url.clone(), 0), url);
    }
}
