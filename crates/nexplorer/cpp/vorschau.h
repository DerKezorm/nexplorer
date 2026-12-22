#pragma once

#include <QtQml/QQmlApplicationEngine>

// Meldet den Bildlieferanten „image://vorschau/<Pfad, mit encodeURIComponent>“ an. Er nimmt Vorschaubilder aus dem
// gemeinsamen Zwischenspeicher (~/.cache/thumbnails, wie Dolphin und Gwenview) und legt neue
// dort ab: Bilder liest er selbst, Videos und PDFs machen Hilfsprogramme.
void nex_vorschau_anmelden(QQmlApplicationEngine &engine);

// Wirft die gespeicherten Vorschaubilder einer Datei weg: Nach dem Drehen ist ihr Änderungsdatum dasselbe, das alte Bild
// gälte also weiter. Darf aus jedem Thread gerufen werden.
void nex_vorschau_vergessen(const QString &pfad);
