# Soryn

Ein schlanker, schneller Webbrowser mit möglichst wenig Arbeitsspeicher.
Die Engine heißt [Noryx](https://github.com/cpprograming/noryx).

## Bauen

Rust installieren (<https://rustup.rs>) und beide Repositories
**nebeneinander** klonen:

    git clone https://github.com/cpprograming/noryx.git
    git clone https://github.com/cpprograming/Soryn.git
    cd Soryn
    cargo build --release      # baut auch das YouTube-Fenster
    cargo run --release

Unter Linux braucht es eine laufende X11- oder Wayland-Sitzung und unter X11
das Paket `libxkbcommon-x11-0`. Unter Windows und macOS braucht Rust die
üblichen Build-Werkzeuge (Visual Studio Build Tools bzw. Xcode-Kommandozeile).

## Bedienung

**Eine Taste:** Die **Leertaste** öffnet das Feld. Tippe eine Adresse, eine
Suche (DuckDuckGo) oder die Zahl eines Links, dann Enter.

**Eine Maustaste:** Die **rechte** öffnet an der Stelle ein Rad. Halten, in
eine Richtung ziehen, loslassen. Wer nicht ziehen mag, lässt gleich los und
klickt.

| Gezogen nach | Auf der Seite | Über einem Link |
| --- | --- | --- |
| links | Zurück | Zurück |
| oben | Alle Tabs | Neuer Tab |
| rechts | Vor | Für später |
| unten | Suchen | Link kopieren |

| Bei offenem Feld | Taste |
| --- | --- |
| In der Spur zurück / vor | Pfeil links / rechts |
| Anderer Abzweig | Pfeil hoch / runter |
| Schließen | Esc |

| Sonst | Taste |
| --- | --- |
| Zurück / vor | Alt+Pfeil links / rechts |
| Neu laden | F5 oder Strg+R |
| Werbeblocker aus/ein | Strg+B |
| Scrollen | Mausrad, Pfeiltasten, Bild auf/ab, Pos1/Ende |
| Beenden | Strg+Q |

## Passwörter

Leertaste, dann `pw`. Beim ersten Mal legst du ein Master-Passwort fest
(`pw mit-schlüsseldatei` legt zusätzlich eine Schlüsseldatei an). Die Übersicht
zeigt alle Befehle: neu, kopieren, zeigen, löschen, ändern, speichern, sperren.

Die Einträge liegen verschlüsselt (Argon2id, XChaCha20-Poly1305) in
`passwoerter.vault` im Soryn-Ordner. **Ohne Master-Passwort (und gegebenenfalls
Schlüsseldatei) sind sie verloren.** Der Code wurde noch nicht von Dritten
geprüft. Gegen Schadprogramme auf deinem Rechner hilft keine Verschlüsselung.

## YouTube

YouTube-Adressen und `yt suchwort` öffnen ein eigenes Fenster mit der
Web-Ansicht des Systems und YouTubes eigenem Player (mit Werbung). Es ist immer
höchstens eines offen; beim Schließen wird sein Speicher ganz frei. Google
lehnt Anmeldungen in eingebetteten Browsern manchmal ab.

Unter Linux braucht der Bau `libwebkit2gtk-4.1-dev`, unter Windows ist
WebView2 nötig (bei Windows 11 dabei). Ohne Videofenster bauen:
`cargo build --release --no-default-features`.

**Schlafmodus:** Ist das Videofenster eine Minute minimiert und läuft nichts,
wird die Web-Ansicht entfernt. Beim Zurückholen lädt sie an derselben Stelle
neu (Kommentar-Position und Eingaben gehen dabei verloren).

## Ein Feld für alles

Leertaste, dann tippen: Soryn schlägt offene Tabs, Lesezeichen, Besuchtes,
Text früher gelesener Seiten und Befehle vor. `↓` wählt, `Enter` öffnet; ohne
Auswahl gilt das Getippte wie gehabt. **Leertaste halten** (oder `hilfe`) zeigt
alle Möglichkeiten.

Gelesenes wird nur auf diesem Rechner gespeichert (`verlauf.txt` im
Soryn-Ordner, **unverschlüsselt**, höchstens 8 MB). `vergessen` löscht es,
`merken aus` schaltet das Speichern ab.

## JavaScript

Erste Fassung mit QuickJS. Geht: Inhalt ändern, Klicks, Timer, `alert`, Wechsel
zu anderen Seiten, Daten nachladen (`fetch`, `XMLHttpRequest`, nur Text und JSON,
höchstens 4 MB). Eigene Daten holt eine Seite frei; von fremden Seiten nur, wenn
diese es erlauben (CORS), und ohne Cookies. Ins Heimnetz darf eine Seite aus dem
Netz nicht (geprüft wird die Adresse, nicht wohin ein Name aufgelöst wird).
Geht **noch nicht**: Module, `document.cookie`, WebSockets, neue Bilder per Skript, vieles aus dem
Web-Standard. Viele große Webseiten funktionieren deshalb noch nicht.

`js aus` schaltet es ab, `js an` wieder ein. Grenzen je Aufruf: 2 Sekunden und
64 MB. Skripte laufen in einem eigenen Prozess. Vor einer Seite mit Skripten
sperrt Soryn den Passwort-Tresor. Für sensible Anmeldungen ist Soryn
noch nicht geeignet.

## Eingabefelder und Anmelden

Feld anklicken (oder `Leertaste`, Nummer, `Enter`) und tippen. `Tab` springt ins
nächste Feld, `Enter` sendet, `Esc` verlässt es. Häkchen und Auswahllisten
schalten beim Anklicken weiter. Cookies gelten, bis Soryn geschlossen wird;
`vergessen` löscht sie sofort. Ein Passwort wird nie in einer Adresse und nie
von einer verschlüsselten an eine unverschlüsselte Seite gesendet.

Achtung: Der Verlauf speichert auch den Text von Seiten hinter einer Anmeldung
unverschlüsselt auf deinem Rechner. `merken aus` schaltet das ab.

Noch nicht: Dateien hochladen, Text in einem Feld markieren oder den
Schreibzeiger verschieben.

## Bilder

Die Seite erscheint, sobald HTML und Stylesheets da sind; Skripte werden
danach geholt und gestartet.

Bilder werden erst geholt, wenn man in ihre Nähe blättert, und wieder
aus dem Arbeitsspeicher entfernt, wenn sie weit weg sind. Beim
Zurückblättern nutzt Soryn den Festplatten-Cache, soweit verfügbar.

## Zwischenspeicher

Stylesheets, Skripte und Bilder liegen nach dem ersten Besuch auf der
Festplatte (höchstens 100 MB, Ordner `zwischenspeicher`), soweit der Server
es erlaubt. Die Seiten selbst werden nie gespeichert, und jede besuchte Seite
hat ihr eigenes Fach. Befehle: `speicher aus`, `speicher an`,
`speicher leeren`; `vergessen` leert ihn mit.

## Abgeschottete Skripte

JavaScript läuft in einem eigenen Prozess (rund 11 MB). Er bekommt nur eine
Kopie der Seite; Passwort-Tresor und Cookies sind nicht in seinem Speicher,
und der Browser prüft alles, was er zurückschickt. Unter **Linux** kann er
außerdem weder Dateien öffnen noch ins Netz oder Programme starten (seccomp).
Unter **Windows** soll ein AppContainer den Skriptprozess ohne
zusätzliche Berechtigungen ausführen. Unter **macOS** gibt es bisher nur die
Prozesstrennung.

## Tabs

| Taste | Wirkung |
|---|---|
| `Strg+T` / `+` oben rechts | neuer Tab |
| `Strg+W` | Tab schließen |
| `Tab` / Zahl oben rechts | Liste aller Tabs: tippen zum Suchen, `Enter`, `Entf` schließt |
| `Strg+Tab`, `Strg+1`…`9` | wechseln |
| `Strg+Klick` / mittlere Maustaste | Link in neuem Tab |

Tabs, die drei Tage nicht angesehen wurden, wandern nach `später`. Links, die
man in neuen Tabs öffnet, bilden mit ihrer Ausgangsseite eine Gruppe. Die Liste
zeigt je Tab auch die Zeile, an der man zuletzt war.

Nur der sichtbare Tab hat eine geladene Seite. Beim Zurückkehren wird sie neu
geladen und an die alte Lesestelle gescrollt. Die Tabs bleiben über einen
Neustart erhalten (`tabs.txt` im Soryn-Ordner, mit Adressen im Klartext).

## Foto und Drucken

`Strg+S` oder `foto` speichert den sichtbaren Teil, `foto ganz` die ganze Seite
(PNG im Bilder-Ordner). `Strg+P`, dann `Enter`, druckt auf den Standarddrucker
(Linux/macOS über `lp`; Windows öffnet das PDF im PDF-Programm).
`drucken datei.pdf` speichert stattdessen ein PDF. Gedruckte Seiten sind Bilder,
der Text darin ist nicht markierbar.

## Lesezeichen und Umzug von anderen Browsern

`Strg+D` merkt die offene Seite, `lz` zeigt alle. `lz import DATEI` und
`lz export DATEI` benutzen das HTML-Format von Chrome, Brave, Edge und Firefox.

`pw import DATEI` liest deren Passwort-CSV (Notizen werden nicht übernommen),
`pw export DATEI` schreibt eine solche Datei. **CSV-Dateien sind
unverschlüsselt** – nach dem Gebrauch löschen. `pw speichern DATEI` macht
dagegen eine verschlüsselte Kopie.

## PDF

PDF-Dateien öffnen sich wie Webseiten (Datei oder Adresse). `+`/`-` vergrößert,
Leertaste und eine Zahl springt zur Seite. Text markieren, suchen, Formulare
und verschlüsselte Dateien gehen noch nicht.

## Werbeblocker

Ein paar Regeln sind eingebaut. Die großen offenen Listen EasyList und
EasyPrivacy lädt dieser Befehl (gelegentlich wiederholen):

    cargo run --release -- --filter-aktualisieren

Eigene Regeln im selben Format kommen als `.txt`-Datei in denselben Ordner
(Linux: `~/.config/soryn/filter`, Windows: `%APPDATA%\Soryn\filter`, macOS:
`~/Library/Application Support/Soryn/filter`).

Ohne Fenster in ein Bild rendern:

    cargo run --release -- --screenshot seite.png https://example.com

Der Plan steht in [ROADMAP.md](ROADMAP.md).

## Stand

Früh in der Entwicklung. Externe Stylesheets, Bilder, Tabellen, einfaches
Flexbox und grundlegendes Grid-Layout werden unterstützt. JavaScript und
Formulare sind teilweise umgesetzt, Cookies gelten für die laufende Sitzung.
Floats und SVG werden noch nicht vollständig unterstützt.
