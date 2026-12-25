//! Lesezeichen. Gespeichert wird gleich im HTML-Format, das alle großen Browser
//! ein- und auslesen (Netscape-Format), samt Ordnern.

use crate::files::{self, escape, unescape};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    /// Ordner von außen nach innen.
    pub folder: Vec<String>,
    pub title: String,
    pub url: String,
}

/// Was der Browser nach einem Befehl anzeigen soll.
#[derive(Default)]
pub struct Reply {
    pub page: Option<String>,
    pub message: Option<String>,
}

pub fn wants(input: &str) -> bool {
    input.split_whitespace().next() == Some("lz")
}

/// Führt einen `lz`-Befehl aus. `current` ist die offene Seite (Adresse, Titel).
pub fn command(data: &Path, input: &str, current: (&str, &str)) -> Result<Reply, String> {
    let path = data.join("lesezeichen.html");
    let input = input.trim().strip_prefix("lz").unwrap_or("").trim();
    let (verb, rest) = input.split_once(' ').unwrap_or((input, ""));
    let rest = rest.trim();
    let mut list = load(&path)?;
    let message = match verb {
        "" => None,
        "+" => {
            let (url, title) = current;
            if !["http://", "https://", "file://"]
                .iter()
                .any(|s| url.starts_with(s))
            {
                return Err("Diese Seite lässt sich nicht merken.".into());
            }
            if list.iter().any(|b| b.url == url) {
                return Ok(Reply {
                    message: Some("Schon gemerkt.".into()),
                    ..Reply::default()
                });
            }
            list.push(Bookmark {
                folder: Vec::new(),
                title: title.to_string(),
                url: url.to_string(),
            });
            save(&path, &list)?;
            return Ok(Reply {
                message: Some("Lesezeichen gemerkt.".into()),
                ..Reply::default()
            });
        }
        "löschen" => {
            let number = rest.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let i = number
                .filter(|&i| i < list.len())
                .ok_or("Diese Nummer gibt es nicht.")?;
            list.remove(i);
            save(&path, &list)?;
            None
        }
        "import" if !rest.is_empty() => {
            let found = parse(&files::read_text(&files::user_path(rest))?);
            if found.is_empty() {
                return Err("In der Datei stehen keine Lesezeichen.".into());
            }
            let (mut new, mut known) = (0, 0);
            for bookmark in found {
                if list.contains(&bookmark) {
                    known += 1;
                } else {
                    list.push(bookmark);
                    new += 1;
                }
            }
            save(&path, &list)?;
            Some(format!("{new} übernommen, {known} schon vorhanden."))
        }
        "export" if !rest.is_empty() => {
            let target = files::user_path(rest);
            files::write_new(&target, export(&list).as_bytes())?;
            Some(format!("{} Lesezeichen gespeichert.", list.len()))
        }
        _ => return Err("So: lz, lz +, lz löschen 1, lz import DATEI, lz export DATEI".into()),
    };
    Ok(Reply {
        page: Some(overview(&list)),
        message,
    })
}

/// Alle Lesezeichen im Soryn-Ordner, für die Suche.
pub fn all(data: &Path) -> Vec<Bookmark> {
    load(&data.join("lesezeichen.html")).unwrap_or_default()
}

fn load(path: &Path) -> Result<Vec<Bookmark>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(parse(&files::read_text(path)?))
}

fn save(path: &Path, list: &[Bookmark]) -> Result<(), String> {
    crate::vault::write_private(path, export(list).as_bytes())
}

/// Liest das Netscape-Format: `<H3>` benennt den folgenden `<DL>`-Ordner.
pub fn parse(html: &str) -> Vec<Bookmark> {
    // Gleiche Länge wie das Original, deshalb gelten die Stellen für beide.
    let lower = html.to_ascii_lowercase();
    let mut list = Vec::new();
    let mut folders: Vec<Option<String>> = Vec::new();
    let mut heading = None;
    let mut at = 0;
    while let Some(start) = lower[at..].find('<').map(|i| at + i) {
        let Some(end) = lower[start..].find('>').map(|i| start + i + 1) else {
            break;
        };
        let tag = &lower[start + 1..end - 1];
        at = end;
        let name = tag.split_ascii_whitespace().next().unwrap_or("");
        let text_until = |close: &str| {
            let stop = lower[end..].find(close).map_or(html.len(), |i| end + i);
            (unescape(html[end..stop].trim()), stop)
        };
        match name {
            "h3" => {
                let (text, stop) = text_until("</h3");
                heading = Some(text);
                at = stop;
            }
            "dl" => folders.push(heading.take()),
            "/dl" => {
                folders.pop();
            }
            "a" => {
                let Some(url) = attribute(&html[start..end], "href") else {
                    continue;
                };
                let (title, stop) = text_until("</a");
                at = stop;
                list.push(Bookmark {
                    folder: folders.iter().flatten().cloned().collect(),
                    title,
                    url,
                });
            }
            _ => {}
        }
    }
    list
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.to_ascii_lowercase().find(&format!(" {name}="))? + name.len() + 2;
    let rest = &tag[start..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'');
    let value = match quote {
        Some(q) => rest[1..].split(q).next()?,
        None => rest.split([' ', '>']).next()?,
    };
    Some(unescape(value))
}

fn export(list: &[Bookmark]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    let mut open: Vec<&str> = Vec::new();
    for bookmark in list {
        let common = open
            .iter()
            .zip(&bookmark.folder)
            .take_while(|(a, b)| **a == b.as_str())
            .count();
        for _ in common..open.len() {
            out.push_str("</DL><p>\n");
        }
        open.truncate(common);
        for folder in &bookmark.folder[common..] {
            out.push_str(&format!("<DT><H3>{}</H3>\n<DL><p>\n", escape(folder)));
            open.push(folder);
        }
        out.push_str(&format!(
            "<DT><A HREF=\"{}\">{}</A>\n",
            escape(&bookmark.url),
            escape(&bookmark.title)
        ));
    }
    out.push_str(&"</DL><p>\n".repeat(open.len() + 1));
    out
}

fn overview(list: &[Bookmark]) -> String {
    let mut html = String::from(
        "<title>Lesezeichen</title><style>body{max-width:760px;margin:24px auto}\
         small{color:#777}</style><h1>Lesezeichen</h1>",
    );
    let mut folder: &[String] = &[];
    for (i, bookmark) in list.iter().enumerate() {
        if bookmark.folder != folder {
            folder = &bookmark.folder;
            html.push_str(&format!("<h3>{}</h3>", escape(&folder.join(" / "))));
        }
        let title = if bookmark.title.is_empty() {
            &bookmark.url
        } else {
            &bookmark.title
        };
        html.push_str(&format!(
            "<p><small>{}</small> <a href=\"{}\">{}</a></p>",
            i + 1,
            escape(&bookmark.url),
            escape(title)
        ));
    }
    html.push_str(
        "<p>Leertaste, dann:</p><ul><li><b>lz +</b> (oder Strg+D): offene Seite merken</li>\
         <li><b>lz löschen 1</b></li><li><b>lz import /pfad/lesezeichen.html</b></li>\
         <li><b>lz export /pfad/lesezeichen.html</b></li></ul>",
    );
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1">Lesezeichenleiste</H3>
    <DL><p>
        <DT><A HREF="https://a.test/?x=1&amp;y=2" ADD_DATE="2">Ärger &amp; &lt;mehr&gt;</A>
        <DT><H3>Unter</H3>
        <DL><p>
            <DT><A HREF="https://b.test/">B</A>
        </DL><p>
    </DL><p>
    <DT><A HREF="https://c.test/">C</A>
</DL><p>"#;

    #[test]
    fn folders_and_special_characters_survive_a_round_trip() {
        let list = parse(CHROME);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].url, "https://a.test/?x=1&y=2");
        assert_eq!(list[0].title, "Ärger & <mehr>");
        assert_eq!(list[1].folder, ["Lesezeichenleiste", "Unter"]);
        assert!(list[2].folder.is_empty());
        assert_eq!(parse(&export(&list)), list);
    }

    #[test]
    fn commands_store_import_and_export() {
        let dir = std::env::temp_dir().join(format!("soryn-lz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |input: &str| command(&dir, input, ("https://a.test/", "A"));
        run("lz +").unwrap();
        assert_eq!(run("lz +").unwrap().message.unwrap(), "Schon gemerkt.");
        let source = dir.join("von chrome.html");
        std::fs::write(&source, CHROME).unwrap();
        let import = format!("lz import \"{}\"", source.display());
        assert_eq!(
            run(&import).unwrap().message.unwrap(),
            "3 übernommen, 0 schon vorhanden."
        );
        let target = dir.join("raus.html");
        let export = format!("lz export {}", target.display());
        run(&export).unwrap();
        assert!(run(&export).is_err(), "nichts überschreiben");
        assert_eq!(parse(&std::fs::read_to_string(target).unwrap()).len(), 4);
        run("lz löschen 1").unwrap();
        assert!(run("lz löschen 9").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
