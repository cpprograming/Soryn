//! Adressen auflösen und Seiten laden.

use std::io::Read;
use url::Url;

/// Mehr liest Soryn nicht ein, damit eine Seite den Speicher nicht sprengt.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

const START_PAGE: &str = "<title>Soryn</title>
<style>body { max-width: 640px; margin: 40px auto; color: #222 }</style>
<h1>Soryn</h1>
<p><b>Leertaste</b> drücken: Adresse oder Suche tippen, oder die Zahl eines Links.</p>
<ul>
<li><a href='https://example.com/'>example.com</a></li>
</ul>
<p><small>Bei offenem Feld führen die Pfeiltasten durch deine Spur. Esc schließt.</small></p>";

pub struct Loaded {
    pub url: Url,
    pub source: String,
}

/// Macht aus einer Eingabe der Adresszeile eine vollständige Adresse.
pub fn parse_input(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let path = std::path::Path::new(input);
    if path.is_file() {
        let full = path.canonicalize().map_err(|e| e.to_string())?;
        return Url::from_file_path(full).map_err(|()| "ungültiger Dateipfad".into());
    }
    let has_scheme = ["http://", "https://", "file://", "about:"]
        .iter()
        .any(|s| input.starts_with(s));
    // Ohne Punkt oder mit Leerzeichen ist es eine Suche.
    let host = input.split(['/', ':']).next().unwrap_or("");
    let is_address =
        !input.contains(char::is_whitespace) && (host.contains('.') || host == "localhost");
    if !has_scheme && !is_address {
        return Url::parse_with_params("https://html.duckduckgo.com/html/", [("q", input)])
            .map_err(|e| e.to_string());
    }
    let full = if has_scheme {
        input.to_string()
    } else {
        format!("https://{input}")
    };
    Url::parse(&full).map_err(|e| format!("ungültige Adresse: {e}"))
}

/// Darf ein Link auf der Seite `from` zu `to` führen? Seiten aus dem Netz
/// dürfen nie lokale Dateien öffnen.
pub fn may_follow(from: &Url, to: &Url) -> bool {
    match to.scheme() {
        "http" | "https" | "about" => true,
        "file" => from.scheme() == "file",
        _ => false,
    }
}

pub fn load(url: &Url) -> Result<Loaded, String> {
    let (url, bytes) = match url.scheme() {
        "about" => (url.clone(), START_PAGE.as_bytes().to_vec()),
        "file" => {
            let path = url.to_file_path().map_err(|()| "ungültiger Dateipfad")?;
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            (url.clone(), read_limited(file)?)
        }
        "http" | "https" => fetch(url)?,
        other => return Err(format!("Schema '{other}' wird nicht unterstützt")),
    };
    Ok(Loaded {
        url,
        source: decode(bytes),
    })
}

fn fetch(url: &Url) -> Result<(Url, Vec<u8>), String> {
    use ureq::ResponseExt;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        // Fehlerseiten (404 usw.) sollen angezeigt werden.
        .http_status_as_error(false)
        // Dem Zertifikatsspeicher des Betriebssystems vertrauen.
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent(concat!("Soryn/", env!("CARGO_PKG_VERSION"), " Noryx"))
        .build()
        .into();
    let mut response = agent.get(url.as_str()).call().map_err(|e| e.to_string())?;
    let final_url = Url::parse(&response.get_uri().to_string()).unwrap_or_else(|_| url.clone());
    let bytes = read_limited(response.body_mut().as_reader())?;
    Ok((final_url, bytes))
}

fn read_limited(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// UTF-8, sonst Latin-1 (der häufigste Fall bei alten Seiten).
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect())
}

pub fn error_page(message: &str) -> String {
    let safe = message.replace('&', "&amp;").replace('<', "&lt;");
    format!("<title>Fehler</title><h2>Seite konnte nicht geladen werden</h2><p>{safe}</p>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_without_scheme_gets_https() {
        assert_eq!(
            parse_input("example.com").unwrap().as_str(),
            "https://example.com/"
        );
    }

    #[test]
    fn words_become_a_search() {
        let url = parse_input("rust speicher sparen").unwrap();
        assert_eq!(url.host_str(), Some("html.duckduckgo.com"));
        assert_eq!(
            parse_input("localhost:8000").unwrap().host_str(),
            Some("localhost")
        );
    }

    #[test]
    fn web_pages_cannot_open_local_files() {
        let web = Url::parse("https://example.com/").unwrap();
        let file = Url::parse("file:///etc/passwd").unwrap();
        assert!(!may_follow(&web, &file));
        assert!(may_follow(&file, &file));
    }
}
