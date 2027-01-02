# Soryn

Soryn ist ein schlanker Browser für Windows. Webseiten, JavaScript und PDFs
laufen über die Chromium-basierte Microsoft Edge WebView2 Runtime.

## Starten

Benötigt werden Rust mit MSVC-Buildwerkzeugen und die WebView2 Runtime.

```powershell
cargo build --release --locked
cargo run --release --locked
cargo run --release --locked -- https://example.com
```

Der Windows-Build braucht keinen separaten Engine-Checkout. Soryn startet
standardmäßig mit der nativen Rust-Leiste. Mit `--web-ui` lässt sich für
Vergleichstests weiterhin die bisherige WebView-Leiste starten.

## Bedienung

Beim Lesen nutzt die Webseite den gesamten Fensterinhalt. Die Knöpfe
erscheinen erst beim Öffnen des gemeinsamen Felds oder der Tabübersicht. Oben rechts
öffnet **Startseite** das zentrale Soryn-Feld mit **Letzter Tab**, **Alle Tabs**,
**Lesezeichen** und **Suchmaschine** im aktiven Tab. Bei breitem Fenster
liegen diese Aktionen links, bei schmalem Fenster unter dem Feld.
**Tab** wechselt auf der Startansicht
zwischen dem Feld und diesen Schaltflächen. Der Knopf
**Tabs** zeigt die Anzahl offener Tabs und öffnet die Kartenansicht. Mit
**Leertaste**, **Strg+L** oder **F6** öffnet sich das gemeinsame Feld
für Adressen, Suchen, Linknummern und Befehle. In Eingabefeldern auf
Webseiten behält die Leertaste ihre normale Funktion. **Esc** oder
**F6** kehrt von Soryns Feld zur Webseite zurück.

**Tab** von der Lesefläche öffnet die Kartenansicht der Tabs. In
Webformularen und auf fokussierten Bedienelementen bleibt Tab für
die Webseite verfügbar. **Strg+T** öffnet einen neuen Tab,
**Strg+W** schließt den aktiven Tab und **Strg+Umschalt+T** öffnet
den zuletzt geschlossenen Tab dieser Sitzung erneut. Die Kartenansicht
beginnt beim aktiven Tab. Zusammengehörige Karten stehen in
horizontalen Reihen mit der Gruppenüberschrift links.
Mit `/gruppe Recherche` benennst du die Gruppe des aktiven Tabs oder
legst für einen einzelnen Tab eine Gruppe an. Der Name bleibt beim
Neustart erhalten und lässt sich mit `@Recherche` suchen.
Ein Klick auf die Gruppenüberschrift klappt die Karten ein oder aus.
Die Suche zeigt auch Treffer aus eingeklappten Gruppen.
Bei breitem Fenster bleibt die Navigation daneben sichtbar.
Im Feld filtert `@Suchbegriff`
die Tabs nach Titel oder Adresse. Die Pfeiltasten wählen eine Karte,
Enter oder ein Klick öffnet sie.

Sobald der aktive Tab mehrere Stationen hat, erscheint bei offenem
Feld unten die Verlaufsspur. Linien verbinden die Stationen mit ihrem
jeweiligen Ursprung. Ein Klick springt zur Station und stellt deren
letzte Scrollposition wieder her. Bei leerem Feld navigieren **← / →**
in der Spur und **↑ / ↓** zwischen Abzweigungen. Die Leertaste
nummeriert auch sichtbare Links. Eine Linknummer und Enter öffnen
das Ziel. `/hilfe` zeigt die Kurzbefehle. `/merken` schaltet das
Lesezeichen der aktuellen Seite um, `#Suchbegriff` sucht Lesezeichen.

Die rechte Maustaste kurz halten, dann in Richtung einer Aktion ziehen
und loslassen. Das Mausrad bietet Zurück, Vor, Alle Tabs und Suchen.
Über einem Link bietet es oben einen neuen Hintergrundtab, rechts
„Für später“ in den Lesezeichen und unten eine Vorschau mit Linktitel
und Zieladresse. Hintergrundtabs aus Links erhalten die Gruppenfarbe
ihres Ursprungstabs. Auf den Karten stehen die Gruppennummer und der
Zustand „Aktiv“ oder „Schläft“. Eingaben im gemeinsamen Feld zeigen passende
Tabs, Lesezeichen und Verlaufsstationen des aktiven Tabs als beschriftete
Treffer an. Eine eingegebene Adresse steht an erster Stelle. Bei einem
Suchbegriff steht „Im Web suchen“ unter den Treffern. **↑ / ↓** wählen
einen Treffer, **Enter** oder ein Klick öffnet ihn.

## Lokale Suchstatistik

Über **Suchmaschine** auf der Startseite oder mit `/suche` lässt sich
zwischen DuckDuckGo und Yahoo wählen. DuckDuckGo ist anfangs ausgewählt.
Soryn merkt sich die Auswahl und zeigt den Anbieter beim Suchtreffer an.
Yahoo öffnet die öffentliche Suche ohne Partnerkennung.

`/statistik-an` aktiviert lokale Zähler für aus Soryns Feld
gestartete DuckDuckGo-, Yahoo- und YouTube-Suchen. `/statistik` zeigt die
Summen. `/statistik-aus` deaktiviert die Messung und löscht die Zähler.
Die Statistik ist standardmäßig aus. In
`%APPDATA%\Soryn\search-metrics-v1.txt` stehen ausschließlich Anbieter
und Anzahl. Soryn lädt die Statistik nicht hoch. Normale Suchen gehen
weiterhin an die ausgewählte Suchmaschine.

Soryn hält höchstens eine Webseite geladen. Beim Wechsel wird die alte
Webansicht geschlossen. Beim Zurückwechseln lädt Soryn die URL neu.
Soryn merkt sich die letzte Scrollposition und stellt sie nach dem
Neuladen wieder her, sofern die URL gleich bleibt. Erkennt Soryn laufende
Audio- oder Videoelemente oder bearbeitete Eingaben in der Hauptseite,
fragt es vor dem Öffnen, Wechseln oder Schließen eines Tabs nach: Dieselbe
Aktion innerhalb von acht Sekunden wiederholen, um fortzufahren. Ein
angefordertes neues Fenster landet als Tab im Hintergrund.
Tabs werden an ihren zuletzt bekannten Adressen wiederhergestellt.
Beim Minimieren fordert Soryn bei WebView2 einen niedrigeren
Speicherverbrauch an. Die aktive Seite bleibt geladen.
Tabs, Lesezeichen und das WebView2-Profil liegen unter %APPDATA%\Soryn.

## Stand der Umstellung

Diese Version umfasst Navigation, Tabs, Lesezeichen, Sitzung und die normale
Chromium-Webansicht. Die Noryx-Befehle für Screenshots, Werbefilter
und Passworttresor gehören zur früheren Oberfläche.
Die neuen Tabs haben ein eigenes Sitzungsformat und verwenden ein
eigenes WebView2-Profil. Der alte Soryn-Datenbestand wird nicht migriert.

Der frühere Noryx-Browser bleibt in der Git-Historie erhalten
([Stand vor dem Chromium-Umbau](https://github.com/cpprograming/Soryn/tree/28dc17f)).
Den lokalen Ressourcenvergleich beschreibt
[der Chromium-Benchmark](bench/chromium/README.md).

## Lizenz

Der offizielle Build darf kostenlos genutzt werden. Die [Nutzungs- und Vertriebsbedingungen](LICENSE.md) regeln die unveränderte Weitergabe durch freigegebene Kanäle und die Nutzung von UI-Code, Design, Name und Logo.
