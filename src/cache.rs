//! Zwischenspeicher auf der Festplatte für Stylesheets, Skripte und Bilder.
//!
//! Gespeichert wird nur, was ohne Cookies geholt wurde; die Seiten selbst
//! nie. Jede besuchte Seite hat ihr eigenes Fach, damit keine Seite an der
//! Ladezeit ablesen kann, wo man sonst schon war. Die Regeln der Server
//! (`Cache-Control`, `ETag`) gelten.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// So groß darf der Ordner werden.
const LIMIT: u64 = 100 * 1024 * 1024;
/// Größeres wird jedes Mal neu geholt.
const MAX_ENTRY: usize = 16 * 1024 * 1024;
/// Länger gilt nichts ungeprüft.
const MAX_AGE: u64 = 30 * 24 * 3600;
/// Nach so vielen neuen Bytes wird wieder aufgeräumt.
const SWEEP_EVERY: u64 = 8 * 1024 * 1024;
const MARK: &str = "SORYN-CACHE 1";

pub fn folder(data: &Path) -> PathBuf {
    data.join("zwischenspeicher")
}

fn switch_off(data: &Path) -> PathBuf {
    data.join("zwischenspeicher.aus")
}

pub fn enabled(data: &Path) -> bool {
    !switch_off(data).exists()
}

/// Ausschalten löscht auch, was schon da ist.
pub fn set_enabled(data: &Path, on: bool) -> Result<(), String> {
    if on {
        let _ = std::fs::remove_file(switch_off(data));
        Ok(())
    } else {
        crate::vault::write_private(&switch_off(data), b"")?;
        clear(data)
    }
}

pub fn clear(data: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(folder(data)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Was der Server zum Aufheben sagt.
#[derive(Debug, Default, PartialEq)]
pub struct Rules {
    /// Bis dahin gilt die Kopie ohne Nachfrage (Sekunden seit 1970).
    pub expires: u64,
    pub etag: String,
    pub modified: String,
}

impl Rules {
    /// `None`, wenn nichts gespeichert werden soll. `header` liefert den Wert
    /// eines Kopffelds.
    pub fn from<'a>(header: impl Fn(&str) -> Option<&'a str>) -> Option<Rules> {
        if header("set-cookie").is_some() {
            return None;
        }
        // Antworten, die von anderen Angaben abhängen, sind nicht wiederholbar.
        // `Origin` schicken wir bei diesen Abrufen nie, das ist also immer gleich.
        let varies = header("vary").is_some_and(|v| {
            v.split(',').map(str::trim).any(|f| {
                !f.is_empty()
                    && !f.eq_ignore_ascii_case("accept-encoding")
                    && !f.eq_ignore_ascii_case("origin")
            })
        });
        if varies {
            return None;
        }
        let control = header("cache-control").unwrap_or("").to_ascii_lowercase();
        let mut age = None;
        let mut check = false;
        for part in control.split(',').map(str::trim) {
            match part.split_once('=') {
                Some(("max-age", value)) => age = value.trim_matches('"').parse::<u64>().ok(),
                _ if part == "no-store" => return None,
                _ if part == "no-cache" => check = true,
                _ => {}
            }
        }
        let used: u64 = header("age").and_then(|a| a.parse().ok()).unwrap_or(0);
        let fresh = age.map_or(0, |a| a.min(MAX_AGE).saturating_sub(used));
        let plain = |name: &str| {
            header(name)
                .filter(|v| v.len() < 500 && !v.contains(['\r', '\n']))
                .unwrap_or("")
                .to_string()
        };
        let rules = Rules {
            expires: if check || fresh == 0 {
                0
            } else {
                now() + fresh
            },
            etag: plain("etag"),
            modified: plain("last-modified"),
        };
        // Ohne Frist und ohne Prüfmerkmal wäre die Kopie wertlos.
        let useful = rules.expires > 0 || !rules.etag.is_empty() || !rules.modified.is_empty();
        useful.then_some(rules)
    }
}

#[derive(Debug)]
pub struct Entry {
    pub rules: Rules,
    pub body: Vec<u8>,
}

impl Entry {
    pub fn fresh(&self) -> bool {
        self.rules.expires > now()
    }
}

fn path(data: &Path, site: &str, url: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (site, url).hash(&mut hasher);
    folder(data).join(format!("{:016x}", hasher.finish()))
}

pub fn get(data: &Path, site: &str, url: &str) -> Option<Entry> {
    let file = std::fs::read(path(data, site, url)).ok()?;
    let mut rest = &file[..];
    let mut line = || {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let text = std::str::from_utf8(&rest[..end]).ok()?;
        rest = &rest[end + 1..];
        Some(text.to_string())
    };
    // Der Schlüssel steht mit drin: gleiche Prüfsumme heißt nicht gleich.
    if line()? != MARK || line()? != format!("{site} {url}") {
        return None;
    }
    let rules = Rules {
        expires: line()?.parse().ok()?,
        etag: line()?,
        modified: line()?,
    };
    Some(Entry {
        rules,
        body: rest.to_vec(),
    })
}

pub fn put(data: &Path, site: &str, url: &str, rules: &Rules, body: &[u8]) {
    if body.len() > MAX_ENTRY || url.contains(['\r', '\n']) {
        return;
    }
    // Ein fehlgeschlagener Schreibversuch heißt nur: nächstes Mal neu holen.
    if write(&path(data, site, url), site, url, rules, body).is_ok() {
        static ADDED: AtomicU64 = AtomicU64::new(SWEEP_EVERY);
        if ADDED.fetch_add(body.len() as u64, Ordering::Relaxed) >= SWEEP_EVERY {
            ADDED.store(0, Ordering::Relaxed);
            sweep(&folder(data), LIMIT);
        }
    }
}

fn write(path: &Path, site: &str, url: &str, rules: &Rules, body: &[u8]) -> std::io::Result<()> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or(std::io::ErrorKind::NotFound)?;
    let mut folders = std::fs::DirBuilder::new();
    folders.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.create(parent)?;
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let half = parent.join(format!("neu-{}-{number}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&half)?;
    let head = format!(
        "{MARK}\n{site} {url}\n{}\n{}\n{}\n",
        rules.expires, rules.etag, rules.modified
    );
    let done = file
        .write_all(head.as_bytes())
        .and_then(|()| file.write_all(body))
        .and_then(|()| std::fs::rename(&half, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&half);
    }
    done
}

/// Löscht die ältesten Einträge, bis der Ordner wieder klein genug ist.
fn sweep(folder: &Path, limit: u64) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|e| {
            let e = e.ok()?;
            let meta = e.metadata().ok()?;
            let time = meta.modified().unwrap_or(UNIX_EPOCH + Duration::ZERO);
            meta.is_file().then(|| (time, meta.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= limit {
        return;
    }
    files.sort();
    for (_, size, path) in files {
        if total <= limit / 5 * 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(fields: &[(&str, &str)]) -> Option<Rules> {
        Rules::from(|name| fields.iter().find(|f| f.0 == name).map(|f| f.1))
    }

    #[test]
    fn the_servers_wishes_count() {
        assert!(
            rules(&[("cache-control", "public, max-age=60")])
                .unwrap()
                .expires
                > now()
        );
        assert_eq!(rules(&[]), None);
        assert_eq!(rules(&[("cache-control", "no-store, max-age=60")]), None);
        assert_eq!(
            rules(&[("cache-control", "max-age=60"), ("set-cookie", "a=1")]),
            None
        );
        assert_eq!(
            rules(&[("cache-control", "max-age=60"), ("vary", "User-Agent")]),
            None
        );
        for harmless in ["", "Accept-Encoding, Origin"] {
            assert!(rules(&[("cache-control", "max-age=60"), ("vary", harmless)]).is_some());
        }
        let check = rules(&[("cache-control", "no-cache"), ("etag", "\"x\"")]).unwrap();
        assert_eq!((check.expires, check.etag.as_str()), (0, "\"x\""));
    }

    #[test]
    fn entries_stay_in_their_site_and_can_be_removed() {
        let data = std::env::temp_dir().join(format!("soryn-cache-{}", std::process::id()));
        let kept = rules(&[("cache-control", "max-age=60"), ("etag", "\"1\"")]).unwrap();
        put(&data, "a.de", "https://x.de/s.css", &kept, b"p{}\n\0ende");
        let found = get(&data, "a.de", "https://x.de/s.css").unwrap();
        assert!(found.fresh());
        assert_eq!((found.body, found.rules), (b"p{}\n\0ende".to_vec(), kept));
        assert!(get(&data, "b.de", "https://x.de/s.css").is_none());

        sweep(&folder(&data), 0);
        assert!(get(&data, "a.de", "https://x.de/s.css").is_none());
        set_enabled(&data, false).unwrap();
        assert!(!enabled(&data) && !folder(&data).exists());
        set_enabled(&data, true).unwrap();
        assert!(enabled(&data));
        let _ = std::fs::remove_dir_all(data);
    }
}
