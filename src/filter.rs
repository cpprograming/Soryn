//! Werbe- und Trackerblocker für das Filterformat von EasyList (Teilmenge).
//!
//! Netzregeln verhindern das Laden, Kosmetikregeln (`##`) blenden Kästen aus.
//! Regeln mit unbekannten Optionen werden übergangen, damit nichts
//! versehentlich zu viel blockiert.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use url::Url;

/// Kleine eingebaute Liste, damit der Blocker auch ohne Download etwas tut.
const BUILT_IN: &str = "\
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||google-analytics.com^
||googletagmanager.com^
||adnxs.com^
||amazon-adsystem.com^
||taboola.com^$third-party
||outbrain.com^$third-party
||scorecardresearch.com^
||criteo.com^$third-party
||hotjar.com^$third-party
##ins.adsbygoogle
##.ad-banner
##.advertisement
##[id^=\"div-gpt-ad\"]
";

const LISTS: [&str; 2] = [
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Stylesheet,
    Image,
}

struct Rule {
    /// Muster mit `*` (beliebig) und `^` (Trennzeichen), kleingeschrieben.
    pattern: Box<str>,
    start: bool,
    end: bool,
    third_party: Option<bool>,
    stylesheet: bool,
    image: bool,
    domains: Vec<Box<str>>,
    not_domains: Vec<Box<str>>,
}

/// Regeln, so abgelegt, dass pro Adresse nur wenige geprüft werden.
#[derive(Default)]
struct Index {
    /// `||host…`: nach dem Rechnernamen.
    hosts: HashMap<Box<str>, Vec<Rule>>,
    /// Sonst nach einem Wort, das in der Adresse vorkommen muss.
    words: HashMap<Box<str>, Vec<Rule>>,
    rest: Vec<Rule>,
}

#[derive(Default)]
pub struct Blocker {
    block: Index,
    allow: Index,
    hide: Vec<Box<str>>,
    hide_on: HashMap<Box<str>, Vec<Box<str>>>,
    show_on: HashMap<Box<str>, HashSet<Box<str>>>,
}

impl Blocker {
    /// Eingebaute Regeln plus alle `.txt`-Dateien im Filterordner.
    pub fn load() -> Blocker {
        let mut blocker = Blocker::default();
        blocker.add(BUILT_IN);
        let files = directory().and_then(|d| std::fs::read_dir(d).ok());
        for entry in files.into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|e| e == "txt") {
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    blocker.add(&text);
                }
            }
        }
        blocker
    }

    pub fn add(&mut self, list: &str) {
        for line in list.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
                continue;
            }
            if let Some((domains, selector)) = line.split_once("#@#") {
                for domain in domains.split(',').filter(|d| !d.is_empty()) {
                    let set = self.show_on.entry(domain.into()).or_default();
                    set.insert(selector.into());
                }
            } else if let Some((domains, selector)) = line.split_once("##") {
                // Kein Zeichen, mit dem eine Liste eigenes CSS einschleusen kann.
                if selector.contains(['{', '}']) || selector.starts_with('+') {
                    continue;
                }
                if domains.is_empty() {
                    self.hide.push(selector.into());
                } else if !domains.contains('~') {
                    for domain in domains.split(',') {
                        let list = self.hide_on.entry(domain.into()).or_default();
                        list.push(selector.into());
                    }
                }
            } else if !line.contains("#?#") && !line.contains("#$#") {
                match line.strip_prefix("@@") {
                    Some(rule) => add_rule(&mut self.allow, rule),
                    None => add_rule(&mut self.block, line),
                }
            }
        }
    }

    /// Soll diese Datei auf der Seite `page` nicht geladen werden?
    pub fn blocks(&self, page: &Url, target: &Url, kind: Kind) -> bool {
        if !matches!(target.scheme(), "http" | "https") {
            return false;
        }
        let url = target.as_str().to_ascii_lowercase();
        let request = Request {
            url: &url,
            host: target.host_str().unwrap_or(""),
            page_host: page.host_str().unwrap_or(""),
            kind,
        };
        self.block.matches(&request) && !self.allow.matches(&request)
    }

    /// CSS, das die Werbekästen dieser Seite ausblendet.
    pub fn hide_css(&self, page: &Url) -> String {
        let host = page.host_str().unwrap_or("");
        let shown: HashSet<&str> = suffixes(host)
            .filter_map(|d| self.show_on.get(d))
            .flatten()
            .map(|s| &**s)
            .collect();
        let specific = suffixes(host).filter_map(|d| self.hide_on.get(d)).flatten();
        let mut css = String::new();
        for selector in self.hide.iter().chain(specific) {
            if !shown.contains(&**selector) {
                css.push_str(selector);
                css.push_str("{display:none!important}\n");
            }
        }
        css
    }
}

/// `a.b.de` -> `a.b.de`, `b.de`, `de`.
fn suffixes(host: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(host), |h| h.split_once('.').map(|(_, rest)| rest))
        .filter(|h| !h.is_empty())
}

/// Die „eigentliche“ Domain, ohne vollständige Liste öffentlicher Endungen.
fn site(host: &str) -> &str {
    let labels: Vec<&str> = host.rsplit('.').collect();
    let country = labels.first().is_some_and(|l| l.len() == 2);
    let second = labels
        .get(1)
        .is_some_and(|l| matches!(*l, "co" | "com" | "org" | "net" | "ac" | "gov"));
    let keep = if country && second { 3 } else { 2 };
    let length: usize = labels.iter().take(keep).map(|l| l.len() + 1).sum();
    &host[host.len().saturating_sub(length.saturating_sub(1))..]
}

struct Request<'a> {
    url: &'a str,
    host: &'a str,
    page_host: &'a str,
    kind: Kind,
}

fn add_rule(index: &mut Index, line: &str) {
    let (mut pattern, options) = match line.rsplit_once('$') {
        Some((p, o)) => (p, o),
        None => (line, ""),
    };
    let mut rule = Rule {
        pattern: "".into(),
        start: false,
        end: false,
        third_party: None,
        stylesheet: true,
        image: true,
        domains: Vec::new(),
        not_domains: Vec::new(),
    };
    let (mut wanted_css, mut wanted_image, mut typed) = (false, false, false);
    for option in options.split(',').filter(|o| !o.is_empty()) {
        match option {
            "third-party" | "3p" => rule.third_party = Some(true),
            "~third-party" | "1p" => rule.third_party = Some(false),
            "image" => (wanted_image, typed) = (true, true),
            "stylesheet" | "css" => (wanted_css, typed) = (true, true),
            // Diese Arten lädt Soryn noch nicht.
            "script" | "xmlhttprequest" | "subdocument" | "ping" | "media" | "font" | "object"
            | "websocket" | "other" => typed = true,
            _ => match option.strip_prefix("domain=") {
                Some(list) => {
                    for domain in list.split('|') {
                        match domain.strip_prefix('~') {
                            Some(d) => rule.not_domains.push(d.into()),
                            None => rule.domains.push(domain.into()),
                        }
                    }
                }
                None => return,
            },
        }
    }
    if typed {
        (rule.stylesheet, rule.image) = (wanted_css, wanted_image);
        if !wanted_css && !wanted_image {
            return;
        }
    }
    // Reguläre Ausdrücke werden nicht unterstützt.
    if pattern.len() > 1 && pattern.starts_with('/') && pattern.ends_with('/') {
        return;
    }
    let anchored = pattern.strip_prefix("||");
    if let Some(rest) = anchored {
        pattern = rest;
    } else if let Some(rest) = pattern.strip_prefix('|') {
        (pattern, rule.start) = (rest, true);
    }
    if let Some(rest) = pattern.strip_suffix('|') {
        (pattern, rule.end) = (rest, true);
    }
    let pattern = pattern.to_ascii_lowercase();
    if pattern.len() < 3 {
        return;
    }
    if anchored.is_some() {
        let end = pattern
            .find(['/', '^', '*', ':', '?'])
            .unwrap_or(pattern.len());
        // Nur vollständige Rechnernamen lassen sich nachschlagen.
        if end > 0 && !pattern[end..].starts_with('*') && pattern[..end].contains('.') {
            let host: Box<str> = pattern[..end].into();
            rule.pattern = pattern[end..].into();
            index.hosts.entry(host).or_default().push(rule);
        }
        return;
    }
    let word = best_word(&pattern, rule.start, rule.end).map(Box::from);
    rule.pattern = pattern.into();
    match word {
        Some(word) => index.words.entry(word).or_default().push(rule),
        None => index.rest.push(rule),
    }
}

/// Das längste Wort, das in jeder passenden Adresse als ganzes Wort steht.
fn best_word(pattern: &str, start: bool, end: bool) -> Option<&str> {
    let bytes = pattern.as_bytes();
    let mut best: Option<&str> = None;
    let mut from = 0;
    for i in 0..=bytes.len() {
        if i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
            continue;
        }
        let bounded_left = if from == 0 {
            start
        } else {
            bytes[from - 1] != b'*'
        };
        let bounded_right = if i == bytes.len() {
            end
        } else {
            bytes[i] != b'*'
        };
        if bounded_left && bounded_right && i - from >= 3 && best.is_none_or(|b| i - from > b.len())
        {
            best = Some(&pattern[from..i]);
        }
        from = i + 1;
    }
    best
}

impl Index {
    fn matches(&self, request: &Request) -> bool {
        let url = request.url;
        // Bei `||host` beginnt der Rest des Musters direkt hinter dem Namen.
        let after_host = url
            .find("://")
            .map(|i| i + 3 + request.host.len())
            .filter(|&i| url.is_char_boundary(i.min(url.len())));
        let by_host = after_host.is_some_and(|i| {
            let tail = url.get(i..).unwrap_or("");
            suffixes(request.host)
                .filter_map(|h| self.hosts.get(h))
                .flatten()
                .any(|r| r.applies(request) && glob(&r.pattern, tail, true, r.end))
        });
        by_host
            || url
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter_map(|w| self.words.get(w))
                .flatten()
                .chain(&self.rest)
                .any(|r| r.applies(request) && glob(&r.pattern, url, r.start, r.end))
    }
}

impl Rule {
    fn applies(&self, request: &Request) -> bool {
        let wanted = match request.kind {
            Kind::Stylesheet => self.stylesheet,
            Kind::Image => self.image,
        };
        let third = site(request.host) != site(request.page_host);
        let on =
            |list: &[Box<str>]| suffixes(request.page_host).any(|s| list.iter().any(|d| &**d == s));
        wanted
            && self.third_party.is_none_or(|t| t == third)
            && (self.domains.is_empty() || on(&self.domains))
            && !on(&self.not_domains)
    }
}

/// Vergleicht ein Muster mit `*` und `^`, ohne Rückverfolgungs-Explosion.
fn glob(pattern: &str, text: &str, start: bool, end: bool) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let separator = |c: u8| !(c.is_ascii_alphanumeric() || b"_-.%".contains(&c));
    let (mut i, mut j) = (0, 0);
    // Wohin nach einem Fehlschlag zurückgesprungen wird.
    let mut retry = (!start).then_some((0, 0));
    loop {
        if i == p.len() && (!end || j == t.len()) {
            return true;
        }
        if i < p.len() && p[i] == b'*' {
            i += 1;
            retry = Some((i, j));
            continue;
        }
        let fits = i < p.len()
            && match t.get(j) {
                Some(&c) => p[i] == c || (p[i] == b'^' && separator(c)),
                // `^` passt auch auf das Ende der Adresse.
                None => p[i] == b'^',
            };
        if fits {
            i += 1;
            j = (j + 1).min(t.len() + 1);
            continue;
        }
        match retry {
            Some((pi, tj)) if tj < t.len() => {
                retry = Some((pi, tj + 1));
                (i, j) = (pi, tj + 1);
            }
            _ => return false,
        }
    }
}

/// Der Ordner für Filterlisten auf diesem System.
pub fn directory() -> Option<PathBuf> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(windows) {
        env("APPDATA")?.join("Soryn")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support/Soryn")
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| Some(env("HOME")?.join(".config")))?
            .join("soryn")
    };
    Some(base.join("filter"))
}

/// Lädt EasyList und EasyPrivacy in den Filterordner.
pub fn update() -> Result<(), String> {
    let directory = directory().ok_or("kein Benutzerordner gefunden")?;
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    for address in LISTS {
        let url = Url::parse(address).map_err(|e| e.to_string())?;
        let bytes = crate::load::download(&url)?;
        if !bytes.starts_with(b"[Adblock") {
            return Err(format!("{address} ist keine Filterliste"));
        }
        let name = address.rsplit('/').next().unwrap_or("liste.txt");
        std::fs::write(directory.join(name), &bytes).map_err(|e| e.to_string())?;
        println!("{name}: {} KiB", bytes.len() / 1024);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn blocker(list: &str) -> Blocker {
        let mut b = Blocker::default();
        b.add(list);
        b
    }

    #[test]
    fn network_rules() {
        let b = blocker(
            "||ads.example^\n/banner/*.gif$image\n&ad_type=\n||cdn.test/promo$third-party\n\
             @@||ads.example/erlaubt.png\n||skript.test^$script\n||x.test^$unbekannt",
        );
        let page = url("https://news.test/");
        let blocked = |u: &str| b.blocks(&page, &url(u), Kind::Image);
        assert!(blocked("https://ads.example/a.png"));
        assert!(blocked("https://sub.ads.example/a.png"));
        assert!(!blocked("https://ads.example.org/a.png"));
        assert!(!blocked("https://ads.example/erlaubt.png"));
        assert!(blocked("https://img.test/banner/1.gif"));
        assert!(blocked("https://img.test/x?a=1&ad_type=2"));
        assert!(blocked("https://cdn.test/promo/1.png"));
        assert!(!b.blocks(
            &url("https://cdn.test/"),
            &url("https://cdn.test/promo/1.png"),
            Kind::Image
        ));
        assert!(!blocked("https://skript.test/a.png"));
        assert!(!blocked("https://x.test/a.png"));
    }

    #[test]
    fn cosmetic_rules_respect_domains_and_exceptions() {
        let b = blocker("##.werbung\nshop.test##.angebot\nok.test#@#.werbung\n##a{}");
        let css = |u: &str| b.hide_css(&url(u));
        assert!(css("https://www.shop.test/").contains(".angebot"));
        assert!(!css("https://other.test/").contains(".angebot"));
        assert!(!css("https://ok.test/").contains(".werbung"));
        assert!(!css("https://other.test/").contains("a{}"));
    }

    #[test]
    fn hostile_patterns_finish_quickly() {
        let pattern = "*a".repeat(50) + "b";
        assert!(!glob(&pattern, &"a".repeat(20_000), false, false));
    }
}
