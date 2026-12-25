//! `fetch` und `XMLHttpRequest`: was eine Seite nachladen darf.
//!
//! Eigene Daten darf eine Seite frei holen. Von einer fremden Seite bekommt sie
//! die Antwort nur, wenn diese es erlaubt (CORS), und Cookies gehen dabei nie
//! mit. Umleitungen werden Schritt für Schritt geprüft.

use std::io::Read;
use std::net::IpAddr;

use noryx::js::{Request, Response};
use ureq::http;
use url::{Host, Url};

use crate::filter::{Blocker, Kind};
use crate::load;

/// Größer darf eine Antwort nicht sein.
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;

type Headers = Vec<(String, String)>;

/// Kopfzeilen, die nur der Browser selbst setzen darf.
fn forbidden(name: &str) -> bool {
    matches!(
        name,
        "accept-charset"
            | "accept-encoding"
            | "connection"
            | "content-length"
            | "cookie"
            | "cookie2"
            | "date"
            | "dnt"
            | "expect"
            | "host"
            | "keep-alive"
            | "origin"
            | "referer"
            | "set-cookie"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "user-agent"
            | "via"
    ) || ["proxy-", "sec-", "access-control-"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Ohne Nachfrage an fremde Seiten erlaubt, wie bei einem Formular.
fn simple(name: &str, value: &str) -> bool {
    match name {
        "accept" | "accept-language" | "content-language" => value.len() <= 128,
        "content-type" => {
            let kind = value.split(';').next().unwrap_or("").trim();
            [
                "application/x-www-form-urlencoded",
                "multipart/form-data",
                "text/plain",
            ]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
        }
        _ => false,
    }
}

/// Liegt die Adresse auf diesem Rechner oder im Heimnetz?
fn local(url: &Url) -> bool {
    let ip = match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            return name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local");
        }
        Some(Host::Ipv4(ip)) => IpAddr::V4(ip),
        Some(Host::Ipv6(ip)) => ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4),
        None => return false,
    };
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                // fc00::/7 und fe80::/10
                || ip.segments()[0] & 0xfe00 == 0xfc00
                || ip.segments()[0] & 0xffc0 == 0xfe80
        }
    }
}

/// Die Regeln, die schon vor dem Senden gelten.
fn may_request(page: &Url, target: &Url) -> Result<(), String> {
    if !matches!(target.scheme(), "http" | "https") {
        return Err("Nur Adressen im Netz".into());
    }
    if page.scheme() == "https" && target.scheme() != "https" {
        return Err("Unverschlüsseltes Ziel".into());
    }
    if local(target) && !local(page) && page.scheme() != "file" {
        return Err("Seiten aus dem Netz dürfen nicht ins Heimnetz".into());
    }
    Ok(())
}

fn header<'a>(headers: &'a http::HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect()
}

fn allows(headers: &http::HeaderMap, origin: &str) -> bool {
    let allowed = header(headers, "access-control-allow-origin");
    allowed == "*" || allowed == origin
}

/// Ein einzelner Schritt, ohne Umleitungen zu folgen.
fn exchange(
    agent: &ureq::Agent,
    method: &str,
    url: &Url,
    headers: &Headers,
    body: &str,
) -> Result<http::Response<ureq::Body>, String> {
    let mut request = http::Request::builder().method(method).uri(url.as_str());
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let fail = |e: &dyn std::fmt::Display| e.to_string();
    macro_rules! run {
        ($body:expr) => {{
            let request = request.body($body).map_err(|e| fail(&e))?;
            let request = agent
                .configure_request(request)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .allow_non_standard_methods(true)
                .build();
            agent.run(request).map_err(|e| fail(&e))
        }};
    }
    if matches!(method, "GET" | "HEAD" | "OPTIONS") || (method == "DELETE" && body.is_empty()) {
        run!(())
    } else {
        run!(body)
    }
}

/// Fragt eine fremde Seite, ob die Anfrage kommen darf.
fn preflight(url: &Url, origin: &str, method: &str, unusual: &[String]) -> Result<(), String> {
    let mut headers = vec![
        ("origin".to_string(), origin.to_string()),
        (
            "access-control-request-method".to_string(),
            method.to_string(),
        ),
    ];
    if !unusual.is_empty() {
        headers.push(("access-control-request-headers".into(), unusual.join(",")));
    }
    let answer = exchange(&load::new_agent(), "OPTIONS", url, &headers, "")?;
    let got = answer.headers();
    let methods = list(header(got, "access-control-allow-methods"));
    let names = list(header(got, "access-control-allow-headers"));
    let method_ok = matches!(method, "GET" | "HEAD" | "POST")
        || methods
            .iter()
            .any(|m| m == "*" || m.eq_ignore_ascii_case(method));
    let headers_ok = unusual
        .iter()
        .all(|h| names.contains(h) || (h != "authorization" && names.iter().any(|n| n == "*")));
    (answer.status().is_success() && allows(got, origin) && method_ok && headers_ok)
        .then_some(())
        .ok_or_else(|| "Die fremde Seite erlaubt das nicht".to_string())
}

pub fn request(page: &Url, wanted: Request, blocker: Option<&Blocker>) -> Result<Response, String> {
    let mut url = page.join(&wanted.url).map_err(|e| e.to_string())?;
    let mut method = wanted.method;
    if !matches!(
        method.as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) {
        return Err("Unbekannte Methode".into());
    }
    let mut body = wanted.body;
    let mut headers: Headers = wanted
        .headers
        .into_iter()
        .map(|(n, v)| (n.to_ascii_lowercase(), v))
        .filter(|(n, _)| !forbidden(n))
        .collect();
    let origin = page.origin().ascii_serialization();
    let mut foreign = false;

    for _ in 0..=MAX_REDIRECTS {
        may_request(page, &url)?;
        if blocker.is_some_and(|b| b.blocks(page, &url, Kind::Request)) {
            return Err("Blockiert".into());
        }
        // Einmal fremd, immer fremd: auch nach einer Umleitung zurück.
        foreign |= url.origin() != page.origin();
        let mut sent = headers.clone();
        if foreign || !matches!(method.as_str(), "GET" | "HEAD") {
            sent.push(("origin".into(), origin.clone()));
        }
        let answer = if foreign {
            let unusual: Vec<String> = headers
                .iter()
                .filter(|(n, v)| !simple(n, v))
                .map(|(n, _)| n.clone())
                .collect();
            if !unusual.is_empty() || !matches!(method.as_str(), "GET" | "HEAD" | "POST") {
                preflight(&url, &origin, &method, &unusual)?;
            }
            // Ohne Cookies.
            let answer = exchange(&load::new_agent(), &method, &url, &sent, &body)?;
            if !allows(answer.headers(), &origin) {
                return Err("Die fremde Seite erlaubt das nicht".into());
            }
            answer
        } else {
            exchange(load::page_agent(), &method, &url, &sent, &body)?
        };

        let status = answer.status().as_u16();
        let location = header(answer.headers(), "location");
        if matches!(status, 301 | 302 | 303 | 307 | 308) && !location.is_empty() {
            url = url.join(location).map_err(|e| e.to_string())?;
            if status == 303 || (matches!(status, 301 | 302) && method == "POST") {
                if method != "HEAD" {
                    method = "GET".into();
                }
                body.clear();
                headers.retain(|(n, _)| n != "content-type");
            }
            if url.origin() != page.origin() {
                headers.retain(|(n, _)| n != "authorization");
            }
            continue;
        }

        let exposed = list(header(answer.headers(), "access-control-expose-headers"));
        let visible = |name: &str| {
            name != "set-cookie"
                && name != "set-cookie2"
                && (!foreign
                    || matches!(
                        name,
                        "cache-control"
                            | "content-language"
                            | "content-length"
                            | "content-type"
                            | "expires"
                            | "last-modified"
                            | "pragma"
                    )
                    || exposed.iter().any(|e| e == name || e == "*"))
        };
        let shown = answer
            .headers()
            .iter()
            .filter(|(name, _)| visible(name.as_str()))
            .filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_string())))
            .collect();
        let mut bytes = Vec::new();
        answer
            .into_body()
            .into_reader()
            .take(MAX_ANSWER + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_ANSWER {
            return Err("Antwort zu groß".into());
        }
        return Ok(Response {
            status,
            url: url.to_string(),
            headers: shown,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        });
    }
    Err("Zu viele Umleitungen".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn web_pages_stay_out_of_files_and_home_networks() {
        let page = url("https://a.test/");
        for bad in [
            "file:///etc/passwd",
            "http://a.test/",
            "https://localhost/",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://192.168.1.1/",
            "https://[::1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://drucker.local/",
        ] {
            assert!(may_request(&page, &url(bad)).is_err(), "{bad}");
        }
        assert!(may_request(&page, &url("https://b.test/")).is_ok());
        assert!(may_request(&url("http://127.0.0.1:1/"), &url("http://127.0.0.1:2/")).is_ok());
        assert!(forbidden("cookie") && forbidden("sec-fetch-site") && !forbidden("x-a"));
    }
}
