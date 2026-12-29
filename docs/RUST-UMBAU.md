# Soryn – Plan für den Rust-Umbau

Soryns Bedienkonzept steckt in Rust. Chromium stellt Webseiten dar.
Die heutige Chromium-Leiste ist eine Übergangslösung. Der Umbau soll die
Leertaste, die nummerierten Links, die verzweigte Spur, die Tab-Suche mit
@ und die Lesezeichen mit # in einer nativen Oberfläche zusammenführen.

| Reihenfolge | Arbeit | Abnahme |
| --- | --- | --- |
| 1 · Befehle und Suche in Rust | Eingaben in Aktionen übersetzen, Treffer für Tabs und Lesezeichen ermitteln, ältere Vorschläge verwerfen. JavaScript zeichnet Treffer und meldet Eingaben. | Rust-Tests prüfen die Zuordnung und Treffer. Im Fenster bleiben Leertaste, Zahlen, Spur, @ und # bedienbar. |
| 2 · Browserzustand bündeln | Tabwechsel, Bestätigung bei Medien oder Eingaben, Speichern, Fehler und ausstehende Aktionen als Rust-Zustand halten. Oberfläche erhält eine kompakte Ansicht dieses Zustands. | Schnell aufeinanderfolgende Aktionen wirken nur auf den richtigen Tab. Ein Neustart stellt Sitzung, Leseposition und Lesezeichen wieder her. |
| 3 · Native Rust-Leiste erproben | Eine kleine Windows-Leiste mit Eingabefeld, Tabliste und Tastaturfokus direkt in Rust bauen. Die vorhandene WebView2-Ansicht bleibt für den Seiteninhalt. | Gleiche Tastaturabläufe, sichtbarer Fokus und korrekte Darstellung bei hoher Windows-Skalierung. Lokaler Vergleich mit 1, 21 und 50 Tabs über denselben Prozessbaum. |
| 4 · Leisten-WebView ablösen | Wenn Bedienung und Messung stimmen, die HTML-Leiste samt zugehöriger IPC-Anbindung aus dem Standardbuild entfernen. | Soryn benötigt keine eigene Chromium-Ansicht mehr für die Leiste. Drei Vergleichsläufe erfassen privaten RAM, CPU-Zeit und die Zeit bis zur Benutzbarkeit. |

## Aufgabe von JavaScript in Webseiten

Seiteninterne Tastendrücke, sichtbare Links, Scrollposition und editierte
DOM-Felder lassen sich über die Webansicht beobachten. Dafür bleibt ein
kleines Skript pro aktiver Seite sinnvoll. Es meldet eng begrenzte Ereignisse.
Rust entscheidet über Tabwechsel, Navigation, lokale Daten und sämtliche
Aktionen der Browseroberfläche. Eine Webseite erhält keinen Zugriff auf
Lesezeichen oder Browserbefehle.

Der lokale Windows-Test deckt JavaScript auf Webseiten, Leertaste im Inhalt
und in Eingabefeldern, nummerierte Links, Tabwechsel, Lesezeichen nach
Neustart und den Schutz von Medien und Formularen ab. Die frühere WebView-Leiste bleibt per `--web-ui` für Vergleiche verfügbar.

## Stand der nativen Leiste

Der Standardstart verwendet native Windows-Steuerelemente. Das Seitenfenster
bleibt WebView2. Bei der Abnahme wechselte dasselbe Fenster zwischen Monitoren
mit 100 %, 125 % und 150 % Skalierung. Die Leiste passt Feldgröße und Schrift
an und zeichnet die frei gewordenen Flächen neu.

Die ausgelieferte WebView2-Runtime wird von Microsoft gebaut und aktualisiert.
Für Änderungen im Chromium-Kern wäre ein eigener Chromium-Build mit eigener
Einbettung und Updatepflege nötig. Ein sinnvoller erster Versuch wäre ein klar
begrenztes, gemessenes Modul mit wenigen Abhängigkeiten. Chromium dokumentiert
die [Rust-Integration](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/docs/rust/README.md)
und die [C++-Anbindung](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/docs/rust/cxx.md).
