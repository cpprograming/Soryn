#!/usr/bin/env python3
"""Vergleicht Soryn und Chromium ohne Fenster: Zeit und Arbeitsspeicher (nur Linux).

Aufruf: bench/vergleich.py [PFAD_ZU_CHROMIUM] [WEITERE_SEITE.html ...]
Soryn berechnet hier wie Chromium die ganze Seite.
Speicher = Summe des PSS aller Prozesse, alle 2 ms abgetastet (Näherungswert).
"""
import os, pathlib, statistics, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAGE = ROOT / "bench" / "testseite.html"
CHROMIUM = sys.argv[1] if len(sys.argv) > 1 else "chromium"


def pss_kib(group):
    total = 0
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            if os.getpgid(int(pid)) != group:
                continue
            with open(f"/proc/{pid}/smaps_rollup") as f:
                total += next(int(l.split()[1]) for l in f if l.startswith("Pss:"))
        except (OSError, StopIteration):
            pass
    return total


def run(command):
    start = time.perf_counter()
    process = subprocess.Popen(command, start_new_session=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    peak = 0
    while process.poll() is None:
        peak = max(peak, pss_kib(process.pid))
        time.sleep(0.002)
    if process.returncode:
        sys.exit(f"Fehlgeschlagen ({process.returncode}): {command}")
    return time.perf_counter() - start, peak / 1024


with tempfile.TemporaryDirectory() as tmp:
    # Große Seite (ca. 6 MB): viele Absätze mit Links, jedes Mal gleich erzeugt.
    large = pathlib.Path(tmp) / "gross.html"
    large.write_text("<!doctype html><meta charset=utf-8><title>Groß</title>" + "".join(
        f"<h2>Abschnitt {i}</h2><p>Dies ist ein Absatz mit einigem Text, einem "
        f"<a href='/seite/{i}'>Link {i}</a> und noch mehr Wörtern, damit die Zeile umbricht.</p>"
        f"<ul><li><a href='/a/{i}'>erster</a></li><li><b>zweiter</b></li></ul>"
        for i in range(25000)), encoding="utf-8")
    pages = {"kleine Seite": PAGE, "große Seite": large}
    pages.update({p: pathlib.Path(p).resolve() for p in sys.argv[2:]})
    commands = lambda page: {
        "Soryn": [str(ROOT / "target/release/soryn"), "--screenshot-ganz", f"{tmp}/s.png", str(page)],
        "Chromium": [CHROMIUM, "--headless", "--no-sandbox", "--disable-gpu",
                     "--disable-background-networking", "--disable-component-update",
                     f"--user-data-dir={tmp}/profil", "--window-size=1000,700",
                     f"--screenshot={tmp}/c.png", page.as_uri()],
    }
    for label, page in pages.items():
        print(label)
        for name, command in commands(page).items():
            results = [run(command) for _ in range(5)]
            seconds = statistics.median(r[0] for r in results)
            memory = statistics.median(r[1] for r in results)
            print(f"  {name:10} {seconds * 1000:7.0f} ms {memory:7.0f} MB")
