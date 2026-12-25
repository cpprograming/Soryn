//! Kleine Helfer für Dateien, die der Benutzer selbst angibt.

use std::path::{Path, PathBuf};

/// Größer wird keine Import-Datei sein.
const MAX_IMPORT: u64 = 20 * 1024 * 1024;

/// Ein eingetippter Pfad: Anführungszeichen weg, `~` ist der eigene Ordner.
pub fn user_path(input: &str) -> PathBuf {
    let input = input.trim().trim_matches(['"', '\'']);
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match (input.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(input),
    }
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if std::fs::metadata(path).map_err(fail)?.len() > MAX_IMPORT {
        return Err("Die Datei ist zu groß.".into());
    }
    std::fs::read_to_string(path).map_err(fail)
}

/// Schreibt eine neue Datei, überschreibt nie etwas.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.exists() {
        return Err("Dort liegt schon eine Datei.".into());
    }
    crate::vault::write_private(path, bytes)
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
