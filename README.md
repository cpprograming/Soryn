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

In der nativen Leiste wechselt Tab oder Umschalt+Tab zwischen den
Steuerelementen. F6 wechselt zwischen Leiste und Seite. Strg+L öffnet das
Feld, Strg+T einen neuen Tab und Strg+W schließt den aktiven Tab.

## Bedienung

Die **Leertaste** öffnet Soryns gemeinsames Feld zum Navigieren, Suchen
und Ausführen von Befehlen. In Eingabefeldern auf Webseiten bleibt sie
ein Leerzeichen. Das Feld ist auch per Klick oder mit **Strg+L** erreichbar.

Bei leerem Feld gehen **← / →** in der Verlaufsspur zurück oder vor.
**↑ / ↓** wechseln zwischen Abzweigungen. **Esc** kehrt zur Seite zurück.
`/hilfe` zeigt die Kurzbefehle. Mit **+** kommt ein Tab hinzu, mit **×** wird
der aktuelle Tab geschlossen.
Mit `@Suchbegriff` filtert das Feld offene Tabs nach Titel oder Adresse.
Mit ↑ und ↓ wird ein Treffer gewählt, mit Enter geöffnet.
Beim Öffnen des Felds markiert Soryn bis zu 30 sichtbare Links.
Eine Linknummer und Enter öffnen das Ziel.
Mit dem Stern oder `/merken` lässt sich die Seite als Lesezeichen
speichern oder entfernen. `#Suchbegriff` sucht in Titeln und Adressen
der Lesezeichen. ↑, ↓ und Enter bedienen die Treffer wie bei Tabs.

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