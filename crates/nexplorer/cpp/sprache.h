#pragma once

// Die Sprache der Oberfläche in Qt: qsTr() fragt den Bestand in Rust (nex-core sprache.rs).

#include <QtCore/QString>

// Nach dem Anlegen der QApplication, vor dem Laden der Oberfläche. `kuerzel` ist die Sprache, die gilt („de“, „en“).
void nex_sprache_einrichten(const QString &kuerzel);
// Dezimal- und Tausendertrennzeichen, die Qt nimmt
QString nex_dezimalzeichen();
QString nex_tausenderzeichen();
