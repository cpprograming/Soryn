#!/usr/bin/env python3
"""Vergleicht Soryn und Chromium ohne Fenster: Zeit und Arbeitsspeicher (nur Linux).

Aufruf: bench/vergleich.py [PFAD_ZU_CHROMIUM]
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
    browsers = {
        "Soryn": [str(ROOT / "target/release/soryn"), "--screenshot", f"{tmp}/s.png", str(PAGE)],
        "Chromium": [CHROMIUM, "--headless", "--no-sandbox", "--disable-gpu",
                     "--disable-background-networking", "--disable-component-update",
                     f"--user-data-dir={tmp}/profil", "--window-size=1000,700",
                     f"--screenshot={tmp}/c.png", PAGE.as_uri()],
    }
    for name, command in browsers.items():
        results = [run(command) for _ in range(10)]
        seconds = statistics.median(r[0] for r in results)
        memory = statistics.median(r[1] for r in results)
        print(f"{name:10} {seconds * 1000:7.0f} ms {memory:7.0f} MB")
