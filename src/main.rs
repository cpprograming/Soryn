//! Soryn: ein schlanker Webbrowser auf Basis der Noryx-Engine.

mod browser;
mod filter;
mod load;
mod passwords;
mod pdf;
mod trail;
mod vault;
mod video;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => window::run("about:start"),
        ["--screenshot", file, address] => screenshot(file, address, false),
        ["--screenshot-ganz", file, address] => screenshot(file, address, true),
        ["--filter-aktualisieren"] => filter::update(),
        // Wird von Soryn selbst als eigener Prozess gestartet.
        ["--video", address] => video::run(address),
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
    browser.show(load::load(&load::parse_input(address)?, Some(&blocker))?);
    if all {
        browser.layout_all(WIDTH as f32);
    }
    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    browser.draw(&mut noryx::Canvas {
        pixels: &mut pixels,
        width: WIDTH,
        height: HEIGHT,
    });

    let out = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(out), WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .map_err(|e| e.to_string())
}
