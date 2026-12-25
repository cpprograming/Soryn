//! Passwörter als CSV-Datei, wie Chrome, Brave, Edge und Firefox sie schreiben.
//! Solche Dateien sind unverschlüsselt.

use crate::vault::Entry;
use zeroize::Zeroizing;

/// Zerlegt CSV mit Anführungszeichen (auch Kommas und Umbrüche in Feldern).
fn rows(text: &str) -> Vec<Vec<Zeroizing<String>>> {
    let mut rows = Vec::new();
    let mut row: Vec<Zeroizing<String>> = Vec::new();
    let mut field = Zeroizing::new(String::new());
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Aus einer Web-Adresse wird der Rechnername, anderes bleibt ganz.
fn site(address: &str) -> String {
    match url::Url::parse(address) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => {
            u.host_str().unwrap_or(address).to_string()
        }
        _ => address.to_string(),
    }
}

/// Liest die Einträge; Zeilen ohne Passwort werden ausgelassen.
pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let rows = rows(text);
    let header = rows.first().ok_or("Die Datei ist leer.")?;
    let column = |names: &[&str]| {
        header
            .iter()
            .position(|h| names.iter().any(|n| h.trim().eq_ignore_ascii_case(n)))
    };
    let password = column(&["password", "login_password", "passwort"])
        .ok_or("Keine Spalte „password“ gefunden.")?;
    let user = column(&["username", "login_username", "benutzername"]);
    let address = column(&["url", "login_uri", "website"]);
    let name = column(&["name", "title"]);
    let mut entries = Vec::new();
    for row in &rows[1..] {
        let get = |i: Option<usize>| i.and_then(|i| row.get(i)).map_or("", |s| s.as_str());
        if get(Some(password)).is_empty() {
            continue;
        }
        let from = match get(address) {
            "" => get(name),
            address => address,
        };
        entries.push(Entry {
            site: site(from),
            user: get(user).to_string(),
            password: Zeroizing::new(get(Some(password)).to_string()),
        });
    }
    Ok(entries)
}

/// Schreibt im Format von Chrome, das auch die anderen verstehen.
pub fn write(entries: &[Entry]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::from("name,url,username,password\n"));
    for entry in entries {
        let address = if entry.site.contains("://") {
            entry.site.clone()
        } else {
            format!("https://{}/", entry.site)
        };
        for (i, field) in [&entry.site, &address, &entry.user, &*entry.password]
            .into_iter()
            .enumerate()
        {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            for c in field.chars() {
                if c == '"' {
                    out.push('"');
                }
                out.push(c);
            }
            out.push('"');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_and_firefox_files_are_read() {
        let chrome = "\u{feff}name,url,username,password,note\r\n\
            Beispiel,https://www.beispiel.de/login,ich,\"a,\"\"b\"\"\",x\r\n\
            leer,https://leer.de/,ich,,\r\n";
        let list = parse(chrome).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].site, "www.beispiel.de");
        assert_eq!(&*list[0].password, "a,\"b\"");

        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\"\n\
            \"https://f.test\",\"du\",\"zwei\nzeilen\",\"\"";
        assert_eq!(&*parse(firefox).unwrap()[0].password, "zwei\nzeilen");
        assert!(parse("a,b\n1,2").is_err());

        let again = parse(&write(&list)).unwrap();
        assert_eq!(again[0].site, list[0].site);
        assert_eq!(again[0].user, list[0].user);
        assert_eq!(again[0].password, list[0].password);
    }
}
