# Soryn · Chromium-Prototyp für Windows

Dieser unabhängige Versuch verwendet Tao und Wry mit Microsoft Edge WebView2.
Die Messwerte dieses Versuchs stammen aus einem separaten Testprogramm. Der aktuelle Windows-Browser nutzt ebenfalls WebView2. Für den Versuch sind
Rust mit MSVC, die WebView2-Runtime und eine Windows-Desktopsitzung nötig.

Vom Verzeichnis `bench/chromium` aus in PowerShell starten:

```powershell
cargo build --release --locked
./measure.ps1 -Executable ./target/release/soryn-chromium-probe.exe -RunDirectory ./target/measurement
```

Der optionale Parameter `-ChromeExecutable` nimmt den Pfad zur installierten
`chrome.exe`. Der Vergleich startet Chrome mit einem frischen, getrennten
Profil und aktiviert darin den Speichersparmodus. Die Messung erfolgt kurz
nach dem Start; Chrome kann die Tabs zu diesem Zeitpunkt noch geladen halten.
Die Profile und Logs landen im angegebenen Arbeitsverzeichnis. Während der
Messung die Testfenster in Ruhe lassen.

| Fall | Kontrollierter Aufbau |
| --- | --- |
| single | Eine geladene WebView2-Ansicht. |
| loaded | 21 geladene Ansichten, davon eine sichtbar. |
| sleeping | 21 Testtabs, nur der aktive Tab bekommt eine WebView2-Ansicht. |
| minimized | Wie sleeping, danach wird das Fenster minimiert. |
| switch | Aktive Ansicht schließen, Tab 2 öffnen und bis zum ersten JavaScript-Tick messen. |
| chrome-21 | Dieselbe Testseite in 21 Chrome-Tabs, mit aktiviertem Speichersparmodus. |

Die lokale Testseite legt je geladenem Tab 8 MiB JavaScript-Daten an und
führt einen Timer aus. `PrivateMiB` ist die Summe der privaten Bytes des
Hosts und seiner Kindprozesse beim zweiten Messpunkt. `CpuMsPerSecond`
entspricht der CPU-Zeit pro realer Sekunde über alle erfassten Prozesse.
Kurzlebige Prozesse, die zwischen beiden Messpunkten enden, fehlen in der
CPU-Differenz. `SwitchMs` misst den ersten JavaScript-Tick und enthält den
100-ms-Timer der Testseite. Die Werte hängen von Windows, der WebView2-Version,
der Hardware und sichtbaren Hintergrundfenstern ab.

Der Versuch deckt zunächst das Vorhalten und Freigeben von Webansichten ab.
Tab-Fokus in Soryns Oberfläche, das Einfrieren ohne Neuladen und der Schutz
laufender Medien oder ungespeicherter Formulare gehören zur Integration.
