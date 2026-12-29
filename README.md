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

Der Windows-Build braucht keinen separaten Engine-Checkout.

## Bedienung

Das obere Feld nimmt Adressen und Suchbegriffe an. Links daneben stehen
Zurück, Vor und Neu laden. Mit **+** kommt ein Tab hinzu, mit **×** wird
der aktuelle Tab geschlossen. Im oberen Bedienbereich funktionieren
auch Strg+L, Strg+T und Strg+W.

Soryn hält höchstens eine Webseite geladen. Beim Wechsel wird die alte
Webansicht geschlossen. Beim Zurückwechseln lädt Soryn die URL neu.
Laufende Medien und Formulareingaben können dabei verloren gehen.
Tabs werden an ihren zuletzt bekannten Adressen wiederhergestellt.
Die Tab-Datei und das WebView2-Profil liegen unter %APPDATA%\Soryn.

## Stand der Umstellung

Diese Version umfasst Navigation, Tabs, Sitzung und die normale
Chromium-Webansicht. Die Noryx-Befehle für Screenshots, Werbefilter,
Passworttresor und Lesezeichen gehören zur früheren Oberfläche.
Die neuen Tabs haben ein eigenes Sitzungsformat und verwenden ein
eigenes WebView2-Profil. Der alte Soryn-Datenbestand wird nicht migriert.

Der frühere Noryx-Browser ist im [Legacy-Build](legacy/README.md)
archiviert. Den lokalen Ressourcenvergleich beschreibt
[der Chromium-Benchmark](bench/chromium/README.md).
