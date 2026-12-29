#[cfg(windows)]
mod chromium;
#[cfg(windows)]
mod field;
#[cfg(windows)]
mod native_toolbar;
#[cfg(windows)]
mod tabs;
#[cfg(windows)]
mod trail;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let (native, address) = match first.as_deref() {
        Some("--web-ui") => (false, args.next()),
        Some("--native-ui") => (true, args.next()),
        _ => (true, first),
    };
    if args.next().is_some() || address.as_deref().is_some_and(|s| s.starts_with('-')) {
        eprintln!("Aufruf: soryn [--web-ui] [ADRESSE]");
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    let result = chromium::run(address.as_deref(), native);
    #[cfg(not(windows))]
    let result: Result<(), String> =
        Err("Soryn mit Chromium ist derzeit für Windows verfügbar.".into());

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("soryn: {error}");
            ExitCode::FAILURE
        }
    }
}
