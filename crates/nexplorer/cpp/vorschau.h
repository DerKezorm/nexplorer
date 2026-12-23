#pragma once

#include <QtQml/QQmlApplicationEngine>

// Meldet den Bildlieferanten „image://vorschau/<Pfad, mit encodeURIComponent>“ an. Er nimmt Vorschaubilder aus dem
// gemeinsamen Zwischenspeicher (~/.cache/thumbnails, wie Dolphin und Gwenview) und legt neue
// dort ab: Bilder liest er selbst, Videos und PDFs machen Hilfsprogramme.
void nex_vorschau_anmelden(QQmlApplicationEngine &engine);

// Zeichnet ein SVG als PNG, so groß es in `kante` × `kante` passt. Läuft im eigenen Prozess (`src/bild.rs`), weil sich Qt
// dabei nicht unterbrechen lässt.
bool nex_svg_zeichnen(const QString &quelle, const QString &ziel, int kante);

// Wirft die gespeicherten Vorschaubilder einer Datei weg: Nach dem Drehen ist ihr Änderungsdatum dasselbe, das alte Bild
// gälte also weiter. Darf aus jedem Thread gerufen werden.
void nex_vorschau_vergessen(const QString &pfad);
