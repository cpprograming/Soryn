//! „Später“: Tabs, die lange nicht angesehen wurden. Nichts geht verloren.

use crate::files::escape;
use std::path::Path;

const MOST: usize = 1000;

/// (Adresse, Titel), neueste zuerst.
pub fn load(data: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(data.join("spaeter.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(url, title)| (url.to_string(), title.to_string()))
        .collect()
}

fn save(data: &Path, list: &[(String, String)]) -> Result<(), String> {
    let text: String = list
        .iter()
        .take(MOST)
        .map(|(url, title)| format!("{url}\t{}\n", title.replace(['\t', '\n', '\r'], " ")))
        .collect();
    crate::vault::write_private(&data.join("spaeter.txt"), text.as_bytes())
}

pub fn add(data: &Path, mut new: Vec<(String, String)>) -> Result<(), String> {
    for old in load(data) {
        if !new.iter().any(|n| n.0 == old.0) {
            new.push(old);
        }
    }
    save(data, &new)
}

/// Wurde die Seite wieder geöffnet, gehört sie nicht mehr hierher.
pub fn remove(data: &Path, url: &str) -> Result<(), String> {
    let mut list = load(data);
    let before = list.len();
    list.retain(|entry| entry.0 != url);
    if list.len() == before {
        return Ok(());
    }
    save(data, &list)
}

pub fn clear(data: &Path) -> Result<(), String> {
    save(data, &[])
}

pub fn overview(list: &[(String, String)]) -> String {
    let mut html = String::from(
        "<title>Später</title><style>body{max-width:760px;margin:24px auto}</style>\
         <h1>Später</h1><p>Tabs, die drei Tage nicht angesehen wurden.</p>",
    );
    for (url, title) in list {
        let shown = if title.is_empty() { url } else { title };
        html.push_str(&format!(
            "<p><a href=\"{}\">{}</a></p>",
            escape(url),
            escape(shown)
        ));
    }
    html
}
