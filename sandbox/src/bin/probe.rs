//! Nur für den Test: versucht, was ein Angreifer versuchen würde.

use std::io::BufRead;

fn main() {
    let free = std::env::args().any(|a| a == "frei");
    let locked = if free {
        Ok(false)
    } else {
        soryn_sandbox::lock_down()
    };
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let mut parts = line.trim_end().split('|');
    let (file, port) = (parts.next().unwrap_or(""), parts.next().unwrap_or("0"));
    let read = std::fs::read(file).is_ok();
    let write = std::fs::write(format!("{file}.neu"), b"x").is_ok();
    let network = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_ok();
    let program = if cfg!(windows) { "cmd.exe" } else { "true" };
    let program = std::process::Command::new(program)
        .args(cfg!(windows).then_some(["/c", "exit"]).iter().flatten())
        .status()
        .is_ok();
    println!(
        "lesen={read} schreiben={write} netz={network} programm={program} fehler={}",
        locked.err().unwrap_or_default()
    );
}
