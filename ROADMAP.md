# Roadmap: Soryn (Browser) und Noryx (Engine)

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

## Steuerung: „Eine Taste“ (Vorschlag, noch nicht entschieden)

- **Leertaste** öffnet ein einziges Feld für alles: Adresse, Suche, Befehle.
- Gleichzeitig bekommt jedes Ziel auf der Seite einen Buchstaben: tippen = öffnen.
- **Keine Tabs, sondern eine Spur:** Jede besuchte Seite ist eine Station, ein
  Abzweig bildet einen Ast. Links/rechts geht zurück und vor, hoch/runter
  wechselt den Ast. Nichts muss geschlossen werden; alte Stationen behalten
  nur die Adresse und kosten fast keinen Speicher.
- Maus und Touchpad funktionieren weiter wie gewohnt.

Buchstaben-Links (z. B. Vimium) und Befehlsfelder gibt es schon. Neu wäre die
Verbindung aus einer Taste und der Spur als Ersatz für Tabs.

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

### 5. Sicherheit
Webinhalte in einem eingeschränkten Prozess, Fuzzing der Parser, Grenzen für
Speicher und Rechenzeit, Updates.
**Fertig, wenn:** vor diesem Punkt gilt: nicht für sensible Anmeldungen nutzen.

### 6. JavaScript
Zuerst eine kleine vorhandene Engine (z. B. QuickJS), dann DOM-Schnittstellen.
Spart Speicher, rechnet aber deutlich langsamer als die JS-Engine von Chrome.
**Fertig, wenn:** einfache interaktive Seiten funktionieren.

### 7. Grid, weitere Schriften, Video und Barrierefreiheit
Nach Bedarf und gemessenem Nutzen.
