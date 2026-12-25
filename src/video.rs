//! YouTube über die Web-Ansicht des Betriebssystems, mit YouTubes eigenem
//! Player samt Werbung.
//!
//! Das läuft in einem eigenen Prozess: Nur so wird beim Schließen des Fensters
//! der gesamte Speicher der Web-Ansicht sicher frei.

use url::Url;

/// Gehört diese Adresse zu YouTube?
pub fn is_youtube(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    url.scheme() == "https"
        && (host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com"))
}

#[cfg(not(feature = "video"))]
pub fn run(_address: &str) -> Result<(), String> {
    Err("Soryn wurde ohne Videofenster gebaut (Funktion 'video').".into())
}

#[cfg(feature = "video")]
pub fn run(address: &str) -> Result<(), String> {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    let url = Url::parse(address).map_err(|e| e.to_string())?;
    if !is_youtube(&url) {
        return Err("Das Videofenster öffnet nur YouTube.".into());
    }
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("YouTube – Soryn")
        .with_inner_size(LogicalSize::new(1100.0, 720.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;

    // Anmeldung und Einstellungen bleiben im Soryn-Ordner erhalten.
    let folder = crate::filter::data_directory().map(|d| d.join("youtube"));
    let mut context = WebContext::new(folder);
    let proxy = event_loop.create_proxy();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url.as_str())
        .with_navigation_handler(|to| to.starts_with("https://") || to.starts_with("about:"))
        // Keine zusätzlichen Fenster: jedes kostet Speicher.
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_document_title_changed_handler(move |title| {
            let _ = proxy.send_event(title);
        });

    #[cfg(any(windows, target_os = "macos"))]
    let webview = builder.build(&window);
    #[cfg(not(any(windows, target_os = "macos")))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let area = window.default_vbox().ok_or("kein GTK-Fenster")?;
        builder.build_gtk(area)
    };
    let webview = webview.map_err(|e| format!("Keine Web-Ansicht verfügbar: {e}"))?;

    event_loop.run(move |event, _, control_flow| {
        // Die Web-Ansicht muss so lange leben wie das Fenster.
        let _ = &webview;
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(title) => window.set_title(&format!("{title} – Soryn")),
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
    fn only_youtube_opens_in_the_video_window() {
        let yes = |s: &str| is_youtube(&Url::parse(s).unwrap());
        assert!(yes("https://www.youtube.com/watch?v=x"));
        assert!(yes("https://youtu.be/x"));
        assert!(!yes("https://youtube.com.evil.test/"));
        assert!(!yes("https://notyoutube.com/"));
        assert!(!yes("http://www.youtube.com/"));
    }
}
