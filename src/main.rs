#[cfg(windows)]
mod chromium;
#[cfg(windows)]
mod tabs;
#[cfg(windows)]
mod trail;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let address = args.next();
    if args.next().is_some() || address.as_deref().is_some_and(|s| s.starts_with('-')) {
        eprintln!("Aufruf: soryn [ADRESSE]");
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    let result = chromium::run(address.as_deref());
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
