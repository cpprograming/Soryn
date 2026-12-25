//! Prüft an einem echten Prozess, was nach der Sperre noch geht.

use std::io::{Read, Write};
use std::path::Path;

/// Eine Datei des Nutzers und ein offener Port.
fn bait(name: &str) -> (std::path::PathBuf, std::net::TcpListener, String) {
    let file = std::env::temp_dir().join(format!("soryn-{name}-{}", std::process::id()));
    std::fs::write(&file, b"geheim").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let line = format!("{}|{port}\n", file.display());
    (file, listener, line)
}

fn probe() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_probe"))
}

/// Gegenprobe: ohne Sperre gelingt alles, sonst bewiese der Test nichts.
#[test]
fn without_the_lock_everything_works() {
    use std::process::{Command, Stdio};
    let (_file, _listener, line) = bait("frei");
    let mut child = Command::new(probe())
        .arg("frei")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "lesen=true schreiben=true netz=true programm=true fehler="
    );
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn a_confined_process_cannot_reach_the_system() {
    let (file, _listener, line) = bait("gesperrt");
    let mut child = soryn_sandbox::spawn(probe(), &[]).unwrap();
    child.input.write_all(line.as_bytes()).unwrap();
    child.input.flush().unwrap();
    let mut answer = String::new();
    child.output.read_to_string(&mut answer).unwrap();
    assert!(child.process.wait(), "{answer}");
    assert_eq!(
        answer.trim(),
        "lesen=false schreiben=false netz=false programm=false fehler="
    );
    assert_eq!(std::fs::read(file).unwrap(), b"geheim");
}
