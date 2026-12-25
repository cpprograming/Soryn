//! Was gelesen wurde, für die Suche. Bleibt auf diesem Rechner, unverschlüsselt.
//! Gelesen wird die Datei nur, während gesucht wird.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Darüber wird die Datei auf die neuere Hälfte gekürzt.
const LIMIT: u64 = 8 * 1024 * 1024;
/// So viel Text je Seite wird gemerkt.
pub const TEXT: usize = 4000;

pub struct Visit {
    pub url: String,
    pub title: String,
    pub text: String,
}

fn file(data: &Path) -> PathBuf {
    data.join("verlauf.txt")
}

fn switch_off(data: &Path) -> PathBuf {
    data.join("verlauf.aus")
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

pub fn record(data: &Path, url: &str, title: &str, text: &str) -> Result<(), String> {
    let web = url.starts_with("http://") || url.starts_with("https://");
    if !web || switch_off(data).exists() {
        return Ok(());
    }
    let fail = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(data).map_err(fail)?;
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let line = format!("{url}\t{}\t{}\n", clean(title), clean(text));
    let mut out = options.open(file(data)).map_err(fail)?;
    out.write_all(line.as_bytes()).map_err(fail)?;
    if out.metadata().map_err(fail)?.len() > LIMIT {
        let all = std::fs::read_to_string(file(data)).map_err(fail)?;
        let mut half = all.len() / 2;
        while !all.is_char_boundary(half) {
            half += 1;
        }
        let rest = all[half..].split_once('\n').map_or("", |(_, rest)| rest);
        crate::vault::write_private(&file(data), rest.as_bytes())?;
    }
    Ok(())
}

/// Neueste zuerst, jede Adresse einmal.
pub fn load(data: &Path) -> Vec<Visit> {
    let all = std::fs::read_to_string(file(data)).unwrap_or_default();
    let mut seen = HashSet::new();
    all.lines()
        .rev()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let url = parts.next()?;
            let (title, text) = (parts.next()?, parts.next()?);
            seen.insert(url).then(|| Visit {
                url: url.to_string(),
                title: title.to_string(),
                text: text.to_string(),
            })
        })
        .collect()
}

pub fn remember(data: &Path, on: bool) -> Result<(), String> {
    if on {
        let _ = std::fs::remove_file(switch_off(data));
        Ok(())
    } else {
        crate::vault::write_private(&switch_off(data), b"")
    }
}

pub fn forget(data: &Path) -> Result<(), String> {
    match std::fs::remove_file(file(data)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_are_kept_once_and_can_be_forgotten() {
        let dir = std::env::temp_dir().join(format!("soryn-verlauf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        record(&dir, "https://a.test/", "Alt", "eins").unwrap();
        record(&dir, "about:start", "Start", "nie").unwrap();
        record(&dir, "https://b.test/", "B\tmit Tab", "zwei\nzeilen").unwrap();
        record(&dir, "https://a.test/", "Neu", "drei").unwrap();
        let all = load(&dir);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].title.as_str(), all[1].title.as_str()),
            ("Neu", "B mit Tab")
        );
        remember(&dir, false).unwrap();
        record(&dir, "https://c.test/", "C", "x").unwrap();
        assert_eq!(load(&dir).len(), 2);
        forget(&dir).unwrap();
        assert!(load(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
