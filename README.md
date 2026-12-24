# Soryn

Ein schlanker, schneller Webbrowser mit möglichst wenig Arbeitsspeicher.
Die Engine heißt [Noryx](https://github.com/cpprograming/noryx).

## Bauen

Rust installieren (<https://rustup.rs>) und beide Repositories
**nebeneinander** klonen:

    git clone https://github.com/cpprograming/noryx.git
    git clone https://github.com/cpprograming/Soryn.git
    cd Soryn
    cargo run --release

Unter Linux braucht es eine laufende X11- oder Wayland-Sitzung und unter X11
das Paket `libxkbcommon-x11-0`. Unter Windows und macOS braucht Rust die
üblichen Build-Werkzeuge (Visual Studio Build Tools bzw. Xcode-Kommandozeile).

## Bedienung

**Eine Taste:** Die **Leertaste** öffnet das Feld. Tippe eine Adresse, eine
Suche (DuckDuckGo) oder die Zahl eines Links, dann Enter.

| Bei offenem Feld | Taste |
| --- | --- |
| In der Spur zurück / vor | Pfeil links / rechts |
| Anderer Abzweig | Pfeil hoch / runter |
| Schließen | Esc |

| Sonst | Taste |
| --- | --- |
| Zurück / vor | Alt+Pfeil links / rechts |
| Neu laden | F5 oder Strg+R |
| Scrollen | Mausrad, Pfeiltasten, Bild auf/ab, Pos1/Ende |
| Beenden | Strg+Q |

Ohne Fenster in ein Bild rendern:

    cargo run --release -- --screenshot seite.png https://example.com

Der Plan steht in [ROADMAP.md](ROADMAP.md).

## Stand

Erstes Grundgerüst. Einfache Textseiten sind lesbar; JavaScript, Bilder,
Formulare, externe Stylesheets, Cookies und Tabs fehlen noch. Nicht für
sensible Anmeldungen benutzen.
