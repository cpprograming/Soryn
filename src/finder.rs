//! „Ein Feld für alles“: sucht zur Eingabe offene Tabs, Lesezeichen,
//! Weggeräumtes, Gelesenes und Befehle.

use crate::bookmarks::Bookmark;
use crate::history::Visit;
use crate::tabs::{self, Tabs};

const MOST: usize = 9;

/// Befehl und Wörter, unter denen man ihn findet.
pub const COMMANDS: &[(&str, &str)] = &[
    ("foto", "Bildschirmfoto screenshot"),
    ("foto ganz", "Screenshot der ganzen Seite"),
    ("drucken", "Seite drucken print"),
    ("lz", "Lesezeichen anzeigen"),
    ("lz +", "Diese Seite als Lesezeichen merken"),
    ("lz import ", "Lesezeichen importieren"),
    ("pw", "Passwörter anzeigen Tresor"),
    ("pw import ", "Passwörter importieren"),
    ("später", "Weggeräumte Tabs"),
    ("hilfe", "Alle Möglichkeiten und Tasten"),
    ("js aus", "JavaScript abschalten"),
    ("js an", "JavaScript einschalten"),
    ("vergessen", "Gelesenes und Später löschen"),
];

#[derive(Debug, PartialEq)]
pub enum Target {
    Tab(usize),
    Url(String),
    Command(&'static str),
}

#[derive(Debug)]
pub struct Suggestion {
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub target: Target,
}

/// Die Stelle im Text, an der das erste Wort steht.
fn snippet(text: &str, lower: &str, word: &str) -> String {
    let before = lower.find(word).map_or(0, |at| lower[..at].chars().count());
    let part: String = text
        .chars()
        .skip(before.saturating_sub(25))
        .take(90)
        .collect();
    format!("…{part}…")
}

pub fn find(
    query: &str,
    tabs: &Tabs,
    marks: &[Bookmark],
    later: &[(String, String)],
    history: &[Visit],
) -> Vec<Suggestion> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if query.chars().count() < 2 || query.parse::<usize>().is_ok() {
        return Vec::new();
    }
    let all = |text: &str| words.iter().all(|w| text.contains(w));
    let mut found: Vec<Suggestion> = Vec::new();
    let mut urls: Vec<String> = Vec::new();

    let commands = COMMANDS
        .iter()
        .filter(|(command, words)| command.starts_with(&query) || all(&words.to_lowercase()));
    for (command, words) in commands.take(3) {
        found.push(Suggestion {
            kind: "Befehl",
            title: command.trim_end().to_string(),
            detail: words.to_string(),
            target: Target::Command(command),
        });
    }
    for i in (0..tabs.len()).filter(|&i| i != tabs.active()) {
        let Some(tab) = tabs.get(i) else { continue };
        let url = tab.trail.current_url().map_or("", url::Url::as_str);
        let title = tabs::label(&tab.trail);
        if all(&format!("{title} {url}").to_lowercase()) {
            urls.push(url.to_string());
            found.push(Suggestion {
                kind: "Tab",
                title: title.to_string(),
                detail: url.to_string(),
                target: Target::Tab(i),
            });
            if urls.len() == 4 {
                break;
            }
        }
    }
    let mut add = |kind: &'static str, title: &str, url: &str, detail: String| {
        if !urls.iter().any(|u| u == url) && found.len() < MOST {
            urls.push(url.to_string());
            found.push(Suggestion {
                kind,
                title: if title.is_empty() { url } else { title }.to_string(),
                detail,
                target: Target::Url(url.to_string()),
            });
        }
    };
    let matches = |title: &str, url: &str| all(&format!("{title} {url}").to_lowercase());
    for mark in marks.iter().filter(|m| matches(&m.title, &m.url)).take(3) {
        add("Lesezeichen", &mark.title, &mark.url, mark.url.clone());
    }
    for (url, title) in later.iter().filter(|(u, t)| matches(t, u)).take(2) {
        add("Später", title, url, url.clone());
    }
    for visit in history.iter().filter(|v| matches(&v.title, &v.url)).take(3) {
        add("Besucht", &visit.title, &visit.url, visit.url.clone());
    }
    // Im Text erst ab drei Zeichen, sonst passt fast alles.
    if query.chars().count() >= 3 {
        let texts = history.iter().filter_map(|v| {
            let lower = v.text.to_lowercase();
            all(&lower).then(|| (v, snippet(&v.text, &lower, words[0])))
        });
        for (visit, part) in texts.take(3) {
            add("Gelesen", &visit.title, &visit.url, part);
        }
    }
    found.truncate(MOST);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trail::Trail;

    #[test]
    fn one_query_finds_everything() {
        let mut tabs = Tabs::default();
        let mut trail = Trail::default();
        trail.visit(url::Url::parse("https://kochen.test/").unwrap());
        trail.set_title(Some("Kuchen backen".into()));
        tabs.add(trail);
        tabs.switch(0);
        let marks = [Bookmark {
            folder: Vec::new(),
            title: "Kuchenforum".into(),
            url: "https://forum.test/".into(),
        }];
        let history = [Visit {
            url: "https://blog.test/".into(),
            title: "Tagebuch".into(),
            text: "Gestern gab es Äpfel und dann einen Kuchen mit Zimt".into(),
        }];
        let found = find("kuchen", &tabs, &marks, &[], &history);
        let kinds: Vec<_> = found.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, ["Tab", "Lesezeichen", "Gelesen"]);
        assert!(found[2].detail.contains("Zimt"));
        assert_eq!(
            find("screenshot", &tabs, &[], &[], &[])[0].target,
            Target::Command("foto")
        );
        assert!(find("k", &tabs, &marks, &[], &history).is_empty());
    }
}
