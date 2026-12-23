#pragma once

// Bilder umwandeln über die Bildformate von Qt und KDE (kimageformats): lesen, nach EXIF drehen, verkleinern oder
// vergrößern, in einem anderen Format schreiben. Darf aus jedem Thread gerufen werden.

#include <QtCore/QString>
#include <QtCore/QStringList>

// Schreibt `quelle` als `ziel` im Format `format` („jpeg“, „png“, „webp“, „avif“, „jxl“, „tiff“). `breite` und `hoehe`
// sind das genaue Zielmaß; 0 heißt: wie das Bild. `qualitaet` 1 bis 100, -1 der Standard des Formats. Leer bei Erfolg,
// sonst ein Satz, was nicht ging.
QString nex_bild_umwandeln(const QString &quelle, const QString &ziel, const QString &format, int breite, int hoehe,
                           int qualitaet);

// Schreibt die Pixel von `quelle` um `viertel` Vierteldrehungen im Uhrzeigersinn gedreht als `ziel`, in einem Format ohne
// Verlust („png“, „webp“, „bmp“). Leer bei Erfolg, sonst ein Satz.
QString nex_bild_drehen(const QString &quelle, const QString &ziel, const QString &format, int viertel);
// Zeigt `ziel` genau die Pixel von `quelle`, um `viertel` gedreht?
bool nex_bild_gedreht(const QString &quelle, const QString &ziel, int viertel);

// Hat das Bild mehr als eines hintereinander (GIF, WebP …)?
bool nex_bild_bewegt(const QString &pfad);

// Die Formate, die sich schreiben lassen (kleingeschrieben, wie QImageWriter sie nennt)
QStringList nex_bild_schreibformate();

// Schreibt das Bild als PDF mit einer Seite, `breite` × `hoehe` Punkt groß. Leer bei Erfolg, sonst ein Satz.
QString nex_bild_als_pdf(const QString &quelle, const QString &ziel, double breite, double hoehe);
