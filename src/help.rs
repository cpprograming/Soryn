//! Die Übersicht, die beim langen Drücken der Leertaste erscheint.

pub const LINES: &[(&str, &str)] = &[
    (
        "Leertaste",
        "Feld öffnen: Adresse, Suche, Tab, Lesezeichen, Gelesenes, Befehl",
    ),
    (
        "Rechte Maustaste",
        "Rad: halten, ziehen, loslassen (oder loslassen und klicken)",
    ),
    ("Zahl + Enter", "Link mit dieser Nummer öffnen"),
    (
        "Pfeile im Feld",
        "durch die Spur (leer) oder die Vorschläge",
    ),
    ("yt Suchwort", "auf YouTube suchen"),
    ("Tab", "alle Tabs ansehen und suchen"),
    ("Strg+T  Strg+W", "Tab öffnen, schließen"),
    (
        "Feld anklicken",
        "tippen, Tab springt weiter, Enter sendet, Esc verlässt",
    ),
    ("Strg+Klick", "Link in neuem Tab (gleiche Gruppe)"),
    ("Strg+D", "Seite als Lesezeichen merken"),
    ("Strg+S  Strg+P", "Foto, Drucken"),
    ("Strg+B", "Werbeblocker aus und an"),
    ("lz   pw", "Lesezeichen, Passwörter"),
    ("später", "weggeräumte Tabs"),
    ("js aus / an", "JavaScript abschalten, einschalten"),
    ("vergessen", "Gelesenes löschen"),
    ("speicher aus / leeren", "Zwischenspeicher"),
    ("merken aus / an", "Gelesenes nicht mehr speichern"),
];
