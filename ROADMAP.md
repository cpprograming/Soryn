# Roadmap: Soryn (Browser) und Noryx (Engine)

> Archivierter Plan für die Noryx-Fassung. Der Windows-Standardbuild nutzt Chromium über WebView2. Der frühere Build liegt unter [legacy](legacy/README.md).

## Ziel

Der schnellste und sparsamste Browser für das Lesen und Nachschlagen im Web,
mit einer Steuerung, die man in einer Minute lernt. Windows, Linux, macOS.

Chrome und Brave sind der Maßstab. Besser sein wollen wir bei Startzeit,
Arbeitsspeicher, leichten Seiten, Privatsphäre und Bedienung. Bei
Web-Kompatibilität, JavaScript-Tempo und Sicherheit haben sie einen Vorsprung
von vielen Jahren; dort versprechen wir nichts, was wir nicht messen können.

## Regeln

1. **Erst messen, dann behaupten.** Jede Phase endet mit `bench/vergleich.py`.
2. **Speicher- und Tempobudget.** Wird ein Wert deutlich schlechter, wird das
   vor dem Weiterbauen geklärt.
3. **Nur was Seiten wirklich brauchen.** Reihenfolge nach Nutzen auf echten Seiten.

## Ausgangswert (24.12.2026)

Kleine Testseite, ohne Fenster, Median aus 10 Läufen, Linux mit 4 Kernen:

| | Zeit bis zum fertigen Bild | Arbeitsspeicher |
| --- | --- | --- |
| Soryn | 9 ms | 8 MB |
| Chromium 159 (headless) | ca. 600 ms | ca. 315 MB |

**Das ist kein fairer Endvergleich:** Soryn kann nur einen Bruchteil dessen,
was Chromium kann. Die Zahlen sind der Vorsprung, den wir beim Ausbau halten
wollen. Brave ist noch nicht gemessen. Eine sehr große Linkliste (auf 8 MB
gekürzt) brauchte bis zu 149 MB; das ist die erste Baustelle.

## Vergleich mit ganzer Seite (24.12.2026)

Beide berechnen die ganze Seite, ohne Fenster, Median aus 5 Läufen. „Echte
Seite“ ist eine lokale Kopie von pypi.org/project/requests (`bench/spiegeln.py`).

| Seite | Soryn | Chromium 159 |
| --- | --- | --- |
| klein | 12 ms, 10 MB | 679 ms, 313 MB |
| groß (ca. 6 MB) | 713 ms, 73 MB | 10,9 s, 1751 MB |
| echt | 59 ms, 17 MB | 1,6 s, 408 MB |

Soryn leistet dabei noch weniger: keine SVG-Symbole, keine Festbreitenschrift,
die Reiter stehen untereinander, kein JavaScript. Die Zeiten enthalten den
Programmstart, und der ist bei Chromium ein großer Teil.

## Experimente

Jede Idee wird gemessen und nur behalten, wenn sie etwas bringt.

| Idee | Ergebnis auf großer Seite (ca. 6 MB) |
| --- | --- |
| Nur den Anfang der Seite berechnen, Rest beim Scrollen; kompakterer Dokumentbaum; Wörter zu Läufen verbinden (zusammen gemessen) | 726 → 113 ms, 118 → 45 MB |

Diese Techniken sind nicht neu, andere Browser kennen Verwandtes. Chromium
berechnet im Vergleich die ganze Seite, der Abstand ist also teils so erklärt.
Die PyPI-Linkliste sank von 149 auf 77 MB und liegt noch über dem Ziel.

## Steuerung: „Eine Taste“ (erste Fassung gebaut)

- **Leertaste** öffnet ein Feld für alles: Adresse, Suche oder die **Nummer**
  eines Links. Zahlen statt Buchstaben, damit nichts mit Adressen verwechselt wird.
- **Eine Spur pro Tab:** Jede besuchte Seite ist eine Station, ein
  Abzweig bildet einen Ast. Bei offenem Feld führen die Pfeile hindurch.
  Stationen speichern nur Adresse und Titel.
- Maus und Touchpad funktionieren wie gewohnt.

Offen: Stationen mit der Maus anklicken, Spur über Neustarts behalten,
Befehle im Feld, Test mit echten Menschen.

## Phasen

Jede Phase ist fertig, wenn ihr Kriterium erfüllt ist.

### 0. Grundgerüst ✅
Fenster, HTTPS, HTML, einfaches CSS, Links, Zurück.

### 1. Fundament für Tempo
Benchmark-Sammlung mit kleinen, großen und echten Seiten; Speicher bei großen
Seiten senken; nur Sichtbares berechnen; CI für alle drei Plattformen.
**Fertig, wenn:** die große Linkliste unter 50 MB bleibt.

### 2. Die Steuerung
„Eine Taste“, Spur, Suche, Lesezeichen, Verlauf; scharfe Schrift auf HiDPI.
**Fertig, wenn:** jemand ohne Erklärung in einer Minute damit zurechtkommt.

### 3. Seiten sehen richtig aus
Externe Stylesheets, mehr Selektoren, `@media`, Bilder, Tabellen, Flexbox.
**Fertig, wenn:** Wikipedia-Artikel und typische Doku-Seiten gut lesbar sind.

### 4. Web benutzen
Formulare, Cookies, Cache, Downloads, HTTP/2, eingebauter Werbe- und
Tracker-Blocker.
**Fertig, wenn:** Suchen und einfache Anmeldungen funktionieren.

### 4a. Werbeblocker, der möglichst nicht auffällt
Werbung und Tracker anhand offener Filterlisten gar nicht erst laden, Lücken
schließen, der Seite nichts davon mitteilen. Völlig unerkennbar ist kein
Blocker: Ein Server sieht, dass eine Datei nie abgerufen wurde.
**Erste Fassung gebaut** (EasyList und EasyPrivacy, Teilmenge der Regelarten).
Gemessen: Listen einlesen ca. 130 ms einmalig im Hintergrund, pro Seite ca.
30–50 ms, rund 30 MB zusätzlicher Speicher. Offen: an vielen echten Seiten
prüfen, Weiterleitungen filtern, Aufwand weiter senken.
**Fertig, wenn:** bekannte Werbung fehlt und die Seite heil bleibt.

### 4b. Passwort-Manager
Lokale, verschlüsselte Datei, geöffnet mit einem eigenen Master-Passwort.
Argon2id für den Schlüssel, XChaCha20-Poly1305 für die Daten, nur geprüfte
Bibliotheken. Die Sicherheit kommt aus dem Passwort, nicht aus dem Programm.
Wahlweise zusätzlich eine Schlüsseldatei auf dem Gerät (ohne sie ist alles
verloren). **Fertig, wenn:** speichern, sperren, öffnen und Ändern des
Master-Passworts getestet sind. Automatisches Ausfüllen erst mit Formularen.
**Erste Fassung gebaut** (Befehl `pw`). Offen: Prüfung durch Dritte, Ausfüllen.

### 4c. PDF-Reader
PDFs direkt in Soryn lesen, Seite für Seite berechnet, mit geringem Speicher.
**Erste Fassung gebaut** (Bibliothek `hayro`): 20-seitige Test-PDF in 36 ms bei
21 MB. Das Programm wuchs dadurch von 8 auf 17 MB. Offen: Suchen, Markieren,
Drucken, verschlüsselte Dateien.

### 4d. YouTube
**Gebaut:** eigenes Programm `soryn-video` mit der Web-Ansicht des Systems
(nicht Noryx), YouTubes Player samt Werbung. Pausiert und minimiert schläft es:
in der Cloud-Testumgebung mit einer Ersatzseite 441 MB → 44 MB.

**Offen (später):** mit echtem YouTube auf allen drei Plattformen testen und
messen; Sparmodus der Web-Ansicht; Anmeldung prüfen.

## Reihenfolge ab jetzt
1. ✔ Import und Export von Lesezeichen und Passwörtern.
2. ✔ Sehr viele Tabs: nur der sichtbare belegt viel Speicher, schlafende merken
   sich Adresse, Titel und Scrollposition; übersichtliche Liste mit Suche,
   kinderleicht zu bedienen.
3. JavaScript (erste Fassung gebaut), danach ehrlicher Vergleich mit Chrome. Erst damit können
   Webseiten Webcam und Mikrofon benutzen (mit Erlaubnisfrage).
4. Viel später: Chrome-Erweiterungen (ohne Chrome), erst einfache, dann die
   beliebtesten. Alle werden nicht laufen.

### 5. Sicherheit
Webinhalte in einem eingeschränkten Prozess, Fuzzing der Parser, Grenzen für
Speicher und Rechenzeit, Updates.
**Fertig, wenn:** vor diesem Punkt gilt: nicht für sensible Anmeldungen nutzen.

### 6. JavaScript
Zuerst eine kleine vorhandene Engine (z. B. QuickJS), dann DOM-Schnittstellen.
Spart Speicher, rechnet aber deutlich langsamer als die JS-Engine von Chrome.
Der Werbeblocker ersetzt Werbeskripte dann durch leere lokale Attrappen, damit
die Seite weiterläuft. Werbenetzwerken wird nie eine Anzeige vorgetäuscht.
**Fertig, wenn:** einfache interaktive Seiten funktionieren.

**Erste Fassung gebaut** (QuickJS): Dokumentbaum, Ereignisse, Timer. Gemessen
mit `bench/js.html` unter Linux: Rechenschleife 132 ms (Chromium 159: 30–39 ms),
2000 Listeneinträge 5 ms (Chromium 2–6 ms). Seite mit Skript: rund 1,5 MB mehr
Speicher. Eingabefelder, Formulare (GET und POST) und
Sitzungs-Cookies gebaut. `fetch` und `XMLHttpRequest` mit Herkunftsregeln
gebaut. Skripte laufen in einem eigenen Prozess. Unter Linux schränkt seccomp
den Prozess ein. Für Windows ist ein AppContainer implementiert.
Offen: Abschottung unter macOS, weitere Schnittstellen.

### 7. Grid, weitere Schriften, Video und Barrierefreiheit
Grid: erste Fassung gebaut (Spalten, benannte Bereiche, `grid-column`;
Elemente über mehrere Zeilen sind vereinfacht). Test mit echten Seiten:
Wikipedia, Hacker News und die DuckDuckGo-Ergebnisse sind lesbar; heise ist
lesbar, aber ohne Bilder und weitgehend ohne Spalten.
Nach Bedarf und gemessenem Nutzen.
