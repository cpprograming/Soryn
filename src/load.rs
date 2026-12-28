//! Adressen auflösen und Seiten laden.

use crate::cache;
use crate::filter::{Blocker, Kind};
use noryx::dom::{ScriptSource, StyleSource};
use noryx::{Image, Page};
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use url::Url;

/// Mehr liest Soryn nicht ein, damit eine Seite den Speicher nicht sprengt.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Von HTML wird weniger gelesen als von PDF-Dateien.
const MAX_TEXT: usize = 8 * 1024 * 1024;
const MAX_SCRIPTS: usize = 64;
/// So viel Skript-Text je Seite höchstens.
const MAX_SCRIPT_TEXT: usize = 4 * 1024 * 1024;
const MAX_SHEETS: usize = 32;
pub const MAX_PIXELS: usize = 16_000_000;
/// Breiter wird kein Bild behalten; so passen rund 40 Fotos ins Kontingent.
const MAX_IMAGE_WIDTH: u32 = 800;

pub const LOGO: &[u8] = include_bytes!("../assets/logo.png");

const START_PAGE: &str = "<title>Soryn</title>
<style>body { max-width: 640px; margin: 40px auto; color: #222 }</style>
<img src=logo width=128 alt=Soryn>
<h1>Soryn</h1>
<p><b>Leertaste</b> drücken: Adresse oder Suche tippen, oder die Zahl eines Links.</p>
<ul>
<li><a href='https://example.com/'>example.com</a></li>
<li><a href='https://www.youtube.com/'>YouTube</a> (suchen: <b>yt</b> und Suchwort)</li>
<li><b>Leertaste halten</b> zeigt alles</li>
<li><b>Tab</b> alle Tabs · <b>Strg+T</b> neu · <b>Strg+W</b> schließen</li>
<li><b>foto</b> und <b>drucken</b> (Strg+S, Strg+P)</li>
<li><b>lz</b> Lesezeichen (Strg+D merkt die Seite) · <b>pw</b> Passwörter</li>
</ul>
<p><small>Bei offenem Feld führen die Pfeiltasten durch deine Spur. Esc schließt.<br>Passwörter: Leertaste, dann <b>pw</b></small></p>";

pub struct Loaded {
    /// Quelltext der Skripte in ihrer Reihenfolge.
    pub scripts: Vec<String>,
    /// Skripte, die noch geholt werden müssen; die Seite wird schon vorher
    /// gezeigt. Dann ist `scripts` leer und `scripts()` liefert alle.
    pub later: Vec<ScriptSource>,
    /// Die Seite braucht JavaScript (Skripte oder `onclick`).
    pub scripted: bool,
    pub url: Url,
    pub page: Page,
    /// Bei PDF-Dateien der Dateiinhalt; `page` ist dann leer.
    pub pdf: Option<Vec<u8>>,
    /// Wie viele Dateien der Blocker nicht geladen hat.
    pub blocked: usize,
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
    // „yt katzen“ sucht auf YouTube.
    if let Some(query) = input.strip_prefix("yt ") {
        return Url::parse_with_params(
            "https://www.youtube.com/results",
            [("search_query", query.trim())],
        )
        .map_err(|e| e.to_string());
    }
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

/// Lädt eine einzelne Datei, etwa eine Filterliste.
pub fn download(url: &Url) -> Result<Vec<u8>, String> {
    let (_, bytes) = read(url, "")?;
    Ok(bytes)
}

/// `blocker` ist `None`, wenn das Blockieren ausgeschaltet ist.
pub fn load(
    url: &Url,
    blocker: Option<&Blocker>,
    js: bool,
    post: Option<&Post>,
) -> Result<Loaded, String> {
    let (url, bytes) = match url.scheme() {
        "http" | "https" => fetch_page(url, post)?,
        _ => read(url, "")?,
    };
    if bytes.starts_with(b"%PDF-") {
        return Ok(Loaded {
            url,
            page: Page::parse(""),
            pdf: Some(bytes),
            blocked: 0,
            scripts: Vec::new(),
            later: Vec::new(),
            scripted: false,
        });
    }
    let mut bytes = bytes;
    bytes.truncate(MAX_TEXT);
    let mut dom = noryx::html::parse(&decode(bytes));
    // Die eigene Startseite und Fehlerseiten brauchen keine Skripte.
    dom.scripting = js && url.scheme() != "about";

    let sheets: Vec<String> = dom
        .style_sources()
        .into_iter()
        .filter_map(|s| match s {
            StyleSource::Link { href, .. } => Some(href),
            StyleSource::Inline(_) => None,
        })
        .collect();
    let blocked = AtomicUsize::new(0);
    let allowed = |target: &Url, kind: Kind| {
        let stop = blocker.is_some_and(|b| b.blocks(&url, target, kind));
        if stop {
            blocked.fetch_add(1, Ordering::Relaxed);
        }
        !stop
    };
    // Blockierte Bilder sollen auch keinen Ersatztext hinterlassen.
    let hidden_images: String = dom
        .image_sources()
        .iter()
        .filter(|src| !src.contains(['"', '{', '}', '\\']))
        .filter(|src| {
            url.join(src)
                .is_ok_and(|target| blocker.is_some_and(|b| b.blocks(&url, &target, Kind::Image)))
        })
        .map(|src| format!("img[src=\"{src}\"]{{display:none!important}}\n"))
        .collect();
    let external: HashMap<String, String> = fetch_all(
        &url,
        sheets,
        MAX_SHEETS,
        |target| allowed(target, Kind::Stylesheet),
        |bytes| Some(decode(bytes)),
    );
    // Bilder aus dem Netz werden erst geholt, wenn man sie sieht.
    let mut images = HashMap::new();

    let sources = if dom.scripting {
        dom.script_sources()
    } else {
        Vec::new()
    };
    let scripted = dom.scripting
        && (!sources.is_empty() || dom.all_elements().any(|e| e.attr("onclick").is_some()));
    // Müssen Dateien geholt werden, geschieht das erst nach der ersten Anzeige.
    let (scripts, later) = if sources.iter().any(|s| matches!(s, ScriptSource::Src(_))) {
        (Vec::new(), sources)
    } else {
        let inline = sources.into_iter().filter_map(|s| match s {
            ScriptSource::Inline(code) => Some(code),
            ScriptSource::Src(_) => None,
        });
        (within_budget(inline), Vec::new())
    };

    if url.scheme() == "about" {
        let pixels = AtomicUsize::new(MAX_PIXELS);
        if let Some(logo) = decode_image(LOGO, &pixels) {
            images.insert("logo".to_string(), Arc::new(logo));
        }
    }
    let mut page = Page::new(dom, &external, images);
    if let Some(blocker) = blocker {
        let css = blocker.hide_css(&url, &page.dom) + &hidden_images;
        page.sheet.add(&css, true, None);
    }
    let blocked = blocked.into_inner() + hidden_images.lines().count();
    Ok(Loaded {
        url,
        page,
        pdf: None,
        blocked,
        scripts,
        later,
        scripted,
    })
}

/// Liest eine Adresse und liefert auch die Adresse nach Weiterleitungen.
/// `site` ist das Fach im Zwischenspeicher: der Name der besuchten Seite.
fn read(url: &Url, site: &str) -> Result<(Url, Vec<u8>), String> {
    Ok(match url.scheme() {
        "about" => (url.clone(), START_PAGE.as_bytes().to_vec()),
        "file" => {
            let path = url.to_file_path().map_err(|()| "ungültiger Dateipfad")?;
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            (url.clone(), read_limited(file)?)
        }
        "http" | "https" => fetch(url, site)?,
        other => return Err(format!("Schema '{other}' wird nicht unterstützt")),
    })
}

/// Lädt Stylesheets oder Bilder mit mehreren Verbindungen gleichzeitig.
/// Was fehlschlägt, fehlt einfach auf der Seite.
fn fetch_all<T: Send>(
    base: &Url,
    mut names: Vec<String>,
    limit: usize,
    allowed: impl Fn(&Url) -> bool + Sync,
    convert: impl Fn(Vec<u8>) -> Option<T> + Sync,
) -> HashMap<String, T> {
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names.truncate(limit);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(HashMap::new());
    std::thread::scope(|scope| {
        for _ in 0..names.len().min(6) {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let value = base
                        .join(name)
                        .ok()
                        .filter(|target| may_follow(base, target) && allowed(target))
                        .and_then(|target| read(&target, base.host_str().unwrap_or("")).ok())
                        .and_then(|(_, bytes)| convert(bytes));
                    if let (Some(value), Ok(mut results)) = (value, results.lock()) {
                        results.insert(name.clone(), value);
                    }
                }
            });
        }
    });
    results.into_inner().unwrap_or_default()
}

/// Holt die ausstehenden Skripte und liefert alle in ihrer Reihenfolge, dazu
/// die Zahl der blockierten.
pub fn scripts(
    page: &Url,
    sources: Vec<ScriptSource>,
    blocker: Option<&Blocker>,
) -> (Vec<String>, usize) {
    let names = sources
        .iter()
        .filter_map(|s| match s {
            ScriptSource::Src(src) => Some(src.clone()),
            ScriptSource::Inline(_) => None,
        })
        .collect();
    let blocked = AtomicUsize::new(0);
    let fetched = fetch_all(
        page,
        names,
        MAX_SCRIPTS,
        |target| {
            let stop = blocker.is_some_and(|b| b.blocks(page, target, Kind::Script));
            if stop {
                blocked.fetch_add(1, Ordering::Relaxed);
            }
            !stop
        },
        |bytes| Some(decode(bytes)),
    );
    let all = sources.into_iter().map(|source| match source {
        ScriptSource::Inline(code) => code,
        ScriptSource::Src(src) => fetched.get(&src).cloned().unwrap_or_default(),
    });
    (within_budget(all), blocked.into_inner())
}

/// Höchstens so viel Skripttext, wie erlaubt ist.
fn within_budget(codes: impl Iterator<Item = String>) -> Vec<String> {
    let mut left = MAX_SCRIPT_TEXT;
    codes
        .filter(|code| {
            let fits = !code.is_empty() && code.len() <= left;
            if fits {
                left -= code.len();
            }
            fits
        })
        .collect()
}

/// Ein einzelnes Bild der Seite holen, wenn es gebraucht wird.
pub fn image(page: &Url, src: &str, blocker: Option<&Blocker>) -> Option<Image> {
    let target = page.join(src).ok()?;
    if !may_follow(page, &target) || blocker.is_some_and(|b| b.blocks(page, &target, Kind::Image)) {
        return None;
    }
    let (_, bytes) = read(&target, page.host_str().unwrap_or("")).ok()?;
    decode_image(&bytes, &AtomicUsize::new(MAX_PIXELS))
}

/// Große JPEG-Bilder gleich verkleinert entpacken: ein Foto mit 6500 Punkten
/// Breite bräuchte sonst fast 100 MB, nur um danach verkleinert zu werden.
fn small_jpeg(bytes: &[u8]) -> Option<image::DynamicImage> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    decoder.set_max_decoding_buffer_size(32 * 1024 * 1024);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let width = u32::from(info.width);
    // Auch der Zwischenspeicher mancher JPEG-Arten wächst mit der Bildgröße.
    if width <= MAX_IMAGE_WIDTH || width * u32::from(info.height) > 40_000_000 {
        return None;
    }
    let wanted = u32::from(info.height) * MAX_IMAGE_WIDTH / width;
    let (width, height) = decoder
        .scale(MAX_IMAGE_WIDTH as u16, wanted.try_into().ok()?)
        .ok()?;
    let pixels = decoder.decode().ok()?;
    let (width, height) = (u32::from(width), u32::from(height));
    match decoder.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::RgbImage::from_raw(width, height, pixels).map(Into::into)
        }
        jpeg_decoder::PixelFormat::L8 => {
            image::GrayImage::from_raw(width, height, pixels).map(Into::into)
        }
        _ => None,
    }
}

/// Von dem freien Platz für Bildpunkte etwas nehmen.
fn charge(budget: &AtomicUsize, size: usize) -> Option<()> {
    let take = |left: usize| left.checked_sub(size);
    let taken = budget.fetch_update(Ordering::Relaxed, Ordering::Relaxed, take);
    taken.ok().map(|_| ())
}

fn is_svg(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(1000)];
    let text = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    text.trim_ascii_start().starts_with(b"<") && start.windows(4).any(|w| w == b"<svg")
}

pub fn decode_image(bytes: &[u8], budget: &AtomicUsize) -> Option<Image> {
    // Immer nur eines auf einmal: sonst wächst die Spitze mit jedem Kern.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // Ist nichts mehr frei, lohnt das Entpacken nicht.
    if budget.load(Ordering::Relaxed) == 0 {
        return None;
    }
    if is_svg(bytes) {
        let image = noryx::svg::render(std::str::from_utf8(bytes).ok()?, None)?;
        charge(budget, image.width as usize * image.height as usize)?;
        return Some(image);
    }
    let mut decoded = match small_jpeg(bytes) {
        Some(image) => image,
        None => {
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .ok()?;
            // Schutz vor winzigen Dateien, die riesig entpacken.
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(64 * 1024 * 1024);
            reader.limits(limits);
            reader.decode().ok()?
        }
    };
    if decoded.width() > MAX_IMAGE_WIDTH {
        decoded = decoded.thumbnail(MAX_IMAGE_WIDTH, u32::MAX);
    }
    let (width, height) = (decoded.width(), decoded.height());
    let size = width as usize * height as usize;
    charge(budget, size)?;
    let pixels = decoded
        .into_rgba8()
        .pixels()
        .map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]]))
        .collect();
    Some(Image {
        width,
        height,
        pixels,
    })
}

/// Die Daten eines abgeschickten Formulars.
#[derive(Debug, PartialEq)]
pub struct Post {
    pub body: String,
    /// An eine fremde Seite: dann gehen keine Cookies mit.
    pub cross_site: bool,
}

/// Ein gemeinsamer Client, damit Verbindungen wiederverwendet werden.
pub(crate) fn new_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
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
        .into()
}

/// Für Seiten: behält Cookies, solange Soryn läuft.
pub(crate) fn page_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(new_agent)
}

/// Für Stylesheets, Bilder, Skripte und Listen: ohne Cookies, damit Dritte
/// niemanden wiedererkennen.
fn file_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(new_agent)
}

pub fn forget_cookies() {
    page_agent().cookie_jar_lock().clear();
}

/// Eine Datei einer Seite holen, ohne Cookies, möglichst aus dem
/// Zwischenspeicher.
fn fetch(url: &Url, site: &str) -> Result<(Url, Vec<u8>), String> {
    let data = crate::filter::data_directory().filter(|d| cache::enabled(d));
    let kept = data
        .as_deref()
        .and_then(|d| cache::get(d, site, url.as_str()));
    if let Some(entry) = kept.as_ref().filter(|e| e.fresh()) {
        return Ok((url.clone(), entry.body.clone()));
    }
    let mut request = file_agent().get(url.as_str());
    if let Some(entry) = &kept {
        if !entry.rules.etag.is_empty() {
            request = request.header("if-none-match", entry.rules.etag.as_str());
        }
        if !entry.rules.modified.is_empty() {
            request = request.header("if-modified-since", entry.rules.modified.as_str());
        }
    }
    let response = request.call();
    file_agent().cookie_jar_lock().clear();
    let (status, rules) = match &response {
        Ok(r) => (
            r.status().as_u16(),
            cache::Rules::from(|name| r.headers().get(name)?.to_str().ok()),
        ),
        Err(_) => (0, None),
    };
    // Unverändert: die Kopie gilt weiter, mit neuer Frist.
    if let (304, Some(entry), Some(data)) = (status, &kept, &data) {
        if let Some(mut rules) = rules {
            if rules.etag.is_empty() {
                rules.etag.clone_from(&entry.rules.etag);
            }
            if rules.modified.is_empty() {
                rules.modified.clone_from(&entry.rules.modified);
            }
            cache::put(data, site, url.as_str(), &rules, &entry.body);
        }
        return Ok((url.clone(), entry.body.clone()));
    }
    let (end, body) = answer(url, response)?;
    if let (200, Some(rules), Some(data)) = (status, rules, &data) {
        cache::put(data, site, url.as_str(), &rules, &body);
    }
    Ok((end, body))
}

/// Eine Seite öffnen oder ein Formular senden.
fn fetch_page(url: &Url, post: Option<&Post>) -> Result<(Url, Vec<u8>), String> {
    let response = match post {
        None => page_agent().get(url.as_str()).call(),
        Some(post) => {
            let agent = if post.cross_site {
                new_agent()
            } else {
                page_agent().clone()
            };
            agent
                .post(url.as_str())
                .header("content-type", "application/x-www-form-urlencoded")
                .send(post.body.as_str())
        }
    };
    answer(url, response)
}

fn answer(
    url: &Url,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(Url, Vec<u8>), String> {
    use ureq::ResponseExt;
    let mut response = response.map_err(|e| e.to_string())?;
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

    #[test]
    fn huge_photos_are_scaled_while_decoding() {
        let mut jpeg = Vec::new();
        image::RgbImage::new(6500, 3656)
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        let image = decode_image(&jpeg, &AtomicUsize::new(MAX_PIXELS)).unwrap();
        assert_eq!(image.width, MAX_IMAGE_WIDTH);
    }
}
