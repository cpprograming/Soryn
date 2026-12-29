# Soryn – Roadmap

Soryn verwendet unter Windows Chromium über WebView2. Seine eigene
Oberfläche soll Lesen, Nachschlagen und das Wechseln zwischen vielen
Quellen mit wenig Aufwand ermöglichen.

1. **Das gemeinsame Feld ausbauen.** Leertaste für Navigation, Suche und
   Befehle. Pfeiltasten für die verzweigte Spur. Offene Tabs lassen sich mit `@` durchsuchen.
   Sichtbare Links sind nummeriert. Lesezeichen lassen sich mit ``#`` durchsuchen.
2. **Tabwechsel verbessern.** Hintergrundtabs bleiben entladen. Beim
   Wiederöffnen stellt Soryn die letzte Scrollposition wieder her. Vor dem
   Entladen schützt eine Bestätigung erkannte Medien und Eingaben der Hauptseite.
   Der Schutz für eingebettete Inhalte und Anrufe bleibt offen.
3. **Ressourcenverbrauch lokal messen.** Seitenlauf, Tabwechsel und
   Minimieren mit 1, 21 und 50 Tabs vergleichen. Physischen privaten RAM,
   CPU-Zeit und Zeit bis zur Bedienbarkeit getrennt erfassen.
4. **Eine stabile Windows-Testversion vorbereiten.** JavaScript,
   Tastaturfokus, Sitzungswiederherstellung und echte Webseiten vor
   jedem Build lokal prüfen.

Der Noryx-Plan ist in der [Git-Historie](https://github.com/cpprograming/Soryn/blob/28dc17f/ROADMAP.md) verfügbar.

Der [Rust-Umbauplan](docs/RUST-UMBAU.md) beschreibt den Weg zur nativen Soryn-Leiste.
