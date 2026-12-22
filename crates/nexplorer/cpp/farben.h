#pragma once

// Farbiger Quelltext in der Schnellansicht über KSyntaxHighlighting (KDE Frameworks, die Farben von Kate). Gerechnet
// wird im Hintergrund, eingetragen in kleinen Schritten; ohne die Bibliothek tut es nichts und der Text bleibt schlicht.

#include <QtCore/QObject>
#include <QtCore/QString>

// Färbt den Text eines QML-Textfelds (`dokument` ist sein `textDocument`) nach Dateiname oder MIME-Typ. Ein neuer
// Aufruf für dasselbe Feld löst den alten ab (Wechsel zwischen Hell und Dunkel).
void nex_text_faerben(QObject *dokument, const QString &name, const QString &mime, bool dunkel);
