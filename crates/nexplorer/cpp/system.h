#pragma once

// Was nexplorer vom System über Qt braucht: Dateiarten, Öffnen, Zwischenablage, Ziehen.

#include <QtCore/QByteArray>
#include <QtCore/QString>
#include <QtCore/QStringList>

class QQmlApplicationEngine;

// Dateiart nach freedesktop shared-mime-info, wie in Dolphin. Gibt drei Zeilen zurück: Symbolname, Ersatzsymbol
// (allgemeiner), Beschreibung in der Systemsprache. Darf aus jedem Thread gerufen werden.
// "Symbol\nErsatzsymbol\nBeschreibung\nMIME-Name"
QString nex_mime(const QString &pfad, bool ordner);
// Ist `typ` von `eltern` abgeleitet (text/x-csrc von text/plain)? Für die Typfilter des Dateidialogs
bool nex_mime_erbt(const QString &typ, const QString &eltern);
// Endet dieser Name auf eine Endung, die das System kennt („Brief.odt“, nicht „15.01.2021“)?
bool nex_endung_bekannt(const QString &name);
// Den Dialog mit diesem objectName vor das Fenster eines anderen Programms legen (Portal: x11:… oder wayland:…)
bool nex_fenster_unterordnen(const QString &name, const QString &eltern);

// Öffnet eine Adresse mit dem Standardprogramm des Systems.
bool nex_oeffnen(const QString &uri);

// Legt Dateien in die Zwischenablage, in den Formaten, die Dolphin und Nautilus verstehen. Mit `ausschneiden`
// werden sie beim Einfügen verschoben statt kopiert.
void nex_kopieren(const QStringList &uris, bool ausschneiden);

// Legt Text in die Zwischenablage (Pfade, Adressen).
void nex_text_kopieren(const QString &text);

// Dateien aus der Zwischenablage: erstes Element "cut" oder "copy", danach die Adressen. Leer, wenn keine darin sind.
QStringList nex_einfuegen();

// Was sonst in der Zwischenablage liegt und eine Datei werden kann: "text", "bild", "geheim" (ein Passwort aus einem
// Passwortprogramm; das gehört in keine Datei) oder leer. Dateien meldet nex_einfuegen.
QString nex_ablage_art();
// Der Text (UTF-8) oder das Bild daraus, leer, wenn nichts da ist; und der Name für die Datei
// („Bild 2026-12-22 14.30.png“).
QByteArray nex_ablage_inhalt();
QString nex_ablage_name();

// Liegt darin, was nexplorer hineingelegt hat? Ohne Zwischenablage-Verwaltung ginge es mit dem Programm verloren.
bool nex_zwischenablage_eigen();

// Leert die Zwischenablage (nach dem Einfügen ausgeschnittener Dateien, wie Dolphin).
void nex_zwischenablage_leeren();

// Ist gerade ein Fenster von nexplorer vorn? Aus jedem Thread.
bool nex_fenster_vorn();

// Startet das Ziehen dieser Dateien (wie Dolphin, über QDrag). 0 = vom Ziel abgelehnt, sonst die Aktion des Ziels.
int nex_ziehen(const QStringList &uris, bool nurKopieren);
// Zieht gerade jemand etwas aus diesem Programm (und nicht aus einem anderen)?
bool nex_zieht();

// Einmal beim Start, nach dem Anlegen der QApplication: Name der .desktop-Datei (Symbol und Gruppierung unter Wayland).
void nex_einrichten();

// Sperrt der Oberfläche den Weg ins Netz: Bilder, Schriften und QML lädt sie nur von diesem Rechner. Vor dem Laden der
// Oberfläche rufen.
void nex_netz_sperren(QQmlApplicationEngine &engine);

// Ist das ein gepacktes SVG, das beim Lesen riesig werden kann? Dann weder Vorschau noch Abmessungen.
bool nex_svg_zu_dicht(const QString &pfad);
// Könnte das ein SVG sein, an dem Qt hängen bleibt (src/bild.rs)?
extern "C" bool nex_svg_verdaechtig(const char *pfad);

// Das kleine Bild aus einem Foto auf einem Netzlaufwerk (src/bild.rs, nex-core/src/kleinbild.rs)
struct NexKleinbild {
    // 0: nicht lesbar, 1: das kleine Bild aus dem Kopf, 2: die ganze Datei, 3: hat keines
    int art;
    int ausrichtung;
    int breite;
    int hoehe;
    bool roh;
    long long groesse;
    long long zeit;
};
extern "C" void nex_kleinbild(const char *pfad, NexKleinbild *aus, void *ziel, void (*nimm)(void *ziel, const char *daten, size_t laenge));
// Liegt der Pfad im Netz? Fasst ihn nicht an
extern "C" bool nex_ist_netz(const char *pfad);
// Schema, Herkunft und Pfad einer Datei unter kio-fuse, je durch ein 0-Zeichen getrennt; sonst kommt nichts
extern "C" void nex_herkunft(const char *pfad, void *ziel, void (*nimm)(void *ziel, const char *daten, size_t laenge));

// Merkt sich das Aktivierungs-Kennzeichen eines Aufrufers (XDG-Aktivierung unter Wayland), damit das Fenster sich
// beim nächsten requestActivate nach vorn holen darf.
void nex_aktivierung_vorbereiten(const QString &token);

// Farbschemata wie in Dolphin (Einstellungen › Farbschema, KColorSchemeManager): JSON-Liste [{id, name}], das
// erste mit leerer id heißt „wie das System“, dazu {aktiv: id}. Ohne KColorScheme beim Bauen leer.
QString nex_farbschemata();
// Wechselt das Farbschema nur für nexplorer (leer: wie das System) und merkt es sich in ~/.config/nexplorerrc
bool nex_farbschema_setzen(const QString &id);

// Die Farbe der Ordner im Symbolthema (Breeze nimmt die Akzentfarbe), als #rrggbb; aus der Mitte des Symbols gelesen.
QString nex_ordnerfarbe();

// Breite und Höhe eines Bildes aus dem Kopf der Datei („4032 3024“), leer, wenn Qt das Format nicht kennt.
// Darf aus jedem Thread gerufen werden.
QString nex_abmessungen(const QString &pfad);
// Womit nexplorer gerade läuft, je eine Zeile „Name: Wert“ (Qt, System, Kernel, Sitzung)
QString nex_umgebung();
