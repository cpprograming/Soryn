//! Soryn: ein schlanker Webbrowser auf Basis der Noryx-Engine.

mod bookmarks;
mod browser;
mod cache;
mod csv;
mod fetch;
mod files;
mod filter;
mod finder;
mod help;
mod history;
mod later;
mod load;
mod output;
mod passwords;
mod pdf;
mod tabs;
mod trail;
mod vault;
mod wheel;
mod window;
mod worker;
mod youtube;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => window::run("about:start"),
        // Nur für den Browser selbst: Skripte laufen als eigener Prozess.
        ["--skript-prozess"] => worker::run_process(),
        ["--skript-probe"] => {
            println!("{}", worker::probe());
            Ok(())
        }
        ["--screenshot", file, address] => screenshot(file, address, false),
        ["--screenshot-ganz", file, address] => screenshot(file, address, true),
        ["--filter-aktualisieren"] => filter::update(),
        [address] if !address.starts_with('-') => window::run(address),
        _ => Err("Aufruf: soryn [ADRESSE] | soryn --screenshot[-ganz] BILD.png ADRESSE | soryn --filter-aktualisieren".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("soryn: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Rendert eine Seite ohne Fenster in eine PNG-Datei.
fn screenshot(file: &str, address: &str, all: bool) -> Result<(), String> {
    const WIDTH: usize = 1000;
    const HEIGHT: usize = 700;
    let mut browser = browser::Browser::new();
    let blocker = filter::Blocker::load();
    let mut loaded = load::load(&load::parse_input(address)?, Some(&blocker), true, None)?;
    if !loaded.later.is_empty() {
        let later = std::mem::take(&mut loaded.later);
        let (scripts, blocked) = load::scripts(&loaded.url, later, Some(&blocker));
        (loaded.scripts, loaded.blocked) = (scripts, loaded.blocked + blocked);
    }
    browser.show(loaded);
    // Ohne Fenster wird nachgeladen, bis die Seite nichts mehr will.
    for _ in 0..20 {
        let requests = browser.take_requests();
        if requests.is_empty() {
            break;
        }
        for request in requests {
            let id = request.id;
            let answer = fetch::request(&browser.url, request, Some(&blocker));
            browser.respond(browser.page_number(), id, answer);
        }
    }
    browser.load_images_now(WIDTH as f32, HEIGHT as f32, Some(&blocker));
    if all {
        browser.layout_all(WIDTH as f32);
    }
    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    browser.draw(&mut noryx::Canvas {
        scale: 1.0,
        pixels: &mut pixels,
        width: WIDTH,
        height: HEIGHT,
    });

    output::save_png(std::path::Path::new(file), &pixels, WIDTH, HEIGHT)
}
