#!/usr/bin/env python3
"""Speichert eine Seite mit Stylesheets und Bildern vom selben Server lokal.

Aufruf: bench/spiegeln.py ADRESSE ZIELORDNER
Skripte und Verweise auf andere Server werden entfernt, damit alle Browser
beim Vergleich genau dieselben Dateien bekommen.
"""
import pathlib, re, sys, urllib.parse, urllib.request

url, target = sys.argv[1], pathlib.Path(sys.argv[2])
target.mkdir(parents=True, exist_ok=True)
host = urllib.parse.urlparse(url).netloc


def get(address):
    request = urllib.request.Request(address, headers={"User-Agent": "Soryn-Benchmark"})
    with urllib.request.urlopen(request, timeout=20) as response:
        return response.read(8_000_000)


def local(reference, suffix):
    """Lädt eine Datei vom selben Server; sonst leer."""
    address = urllib.parse.urljoin(url, reference.replace("&amp;", "&"))
    if urllib.parse.urlparse(address).netloc != host:
        return ""
    name = f"datei{len(list(target.iterdir()))}{suffix}"
    try:
        (target / name).write_bytes(get(address))
    except OSError:
        return ""
    return name


def rewrite(match):
    tag = match.group(0)
    lower = tag.lower()
    if lower.startswith("<link"):
        if "stylesheet" not in lower:
            return ""
        attribute, suffix = "href", ".css"
    else:
        attribute, suffix = "src", pathlib.Path(
            urllib.parse.urlparse(re.search(r'src="([^"]*)"', tag + 'src=""')[1]).path).suffix
    tag = re.sub(r'\s(srcset|integrity|crossorigin)="[^"]*"', "", tag)
    return re.sub(rf'\b{attribute}="([^"]*)"',
                  lambda m: f'{attribute}="{local(m[1], suffix)}"', tag)


html = get(url).decode("utf-8", "replace")
html = re.sub(r"(?is)<script\b.*?</script>|<iframe\b.*?</iframe>|<source\b[^>]*>", "", html)
html = re.sub(r"(?i)<(link|img)\b[^>]*>", rewrite, html)
(target / "seite.html").write_text(html, encoding="utf-8")
files = list(target.iterdir())
print(f"{len(files)} Dateien, {sum(f.stat().st_size for f in files) // 1024} KiB")
