#include "bild.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QFile>
#include <QtCore/QMarginsF>
#include <QtGui/QColorSpace>
#include <QtGui/QImage>
#include <QtGui/QImageReader>
#include <QtGui/QImageWriter>
#include <QtGui/QPageSize>
#include <QtGui/QPainter>
#include <QtGui/QPdfWriter>
#include <QtGui/QTransform>

QString nex_bild_umwandeln(const QString &quelle, const QString &ziel, const QString &format, int breite, int hoehe,
                           int qualitaet)
{
    QImageReader leser(quelle);
    leser.setAutoTransform(true);
    // Große Fotos nicht erst ganz entpacken, wenn sie kleiner werden sollen: das kann der Leser (JPEG) selbst. Nur
    // ungedreht, sonst gälte das Maß vor dem Drehen.
    if (breite > 0 && hoehe > 0 && !(leser.transformation() & QImageIOHandler::TransformationRotate90)) {
        const QSize roh = leser.size();
        if (roh.isValid() && roh.width() >= breite && roh.height() >= hoehe)
            leser.setScaledSize(QSize(breite, hoehe));
    }
    QImage bild = leser.read();
    if (bild.isNull())
        return QCoreApplication::translate("", "Das Bild lässt sich nicht lesen (%1).").arg(leser.errorString());
    if (breite > 0 && hoehe > 0 && bild.size() != QSize(breite, hoehe))
        bild = bild.scaled(breite, hoehe, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    // JPEG kennt keine Transparenz: auf Weiß legen statt auf Schwarz
    const QByteArray art = format.toLatin1();
    if ((art == "jpeg" || art == "jpg") && bild.hasAlphaChannel()) {
        QImage weiss(bild.size(), QImage::Format_RGB32);
        weiss.fill(Qt::white);
        QPainter maler(&weiss);
        maler.drawImage(0, 0, bild);
        maler.end();
        bild = weiss;
    }
    QImageWriter schreiber(ziel, art);
    if (qualitaet > 0)
        schreiber.setQuality(qualitaet);
    if (!schreiber.write(bild)) {
        QFile::remove(ziel);
        return QCoreApplication::translate("", "Das Bild lässt sich nicht schreiben (%1).")
            .arg(schreiber.errorString());
    }
    return {};
}

// Das Bild, wie es gezeigt wird, weitergedreht
static QImage weitergedreht(const QString &quelle, int viertel, QString *fehler = nullptr)
{
    QImageReader leser(quelle);
    leser.setAutoTransform(true);
    const QImage bild = leser.read();
    if (bild.isNull()) {
        if (fehler)
            *fehler = QCoreApplication::translate("", "Das Bild lässt sich nicht lesen (%1).").arg(leser.errorString());
        return {};
    }
    return bild.transformed(QTransform().rotate(90 * viertel));
}

QString nex_bild_drehen(const QString &quelle, const QString &ziel, const QString &format, int viertel)
{
    QString fehler;
    const QImage bild = weitergedreht(quelle, viertel, &fehler);
    if (bild.isNull())
        return fehler.isEmpty() ? QCoreApplication::translate("", "Das Bild ist zu groß.") : fehler;
    QImageWriter schreiber(ziel, format.toLatin1());
    // WebP schreibt mit 100 ohne Verlust
    if (format == QLatin1String("webp"))
        schreiber.setQuality(100);
    if (!schreiber.write(bild))
        return QCoreApplication::translate("", "Das Bild lässt sich nicht schreiben (%1).")
            .arg(schreiber.errorString());
    return {};
}

bool nex_bild_gedreht(const QString &quelle, const QString &ziel, int viertel)
{
    QImage soll = weitergedreht(quelle, viertel);
    QImageReader leser(ziel);
    leser.setAutoTransform(true);
    QImage ist = leser.read();
    if (soll.isNull() || ist.isNull() || soll.size() != ist.size())
        return false;
    // Dieselben Pixel können anders abgelegt sein (Palette, mit oder ohne Deckkraft): beide auf die genauere Art bringen
    if (soll.format() != ist.format()) {
        const auto art = soll.depth() > 32 || ist.depth() > 32 || soll.format() == QImage::Format_Grayscale16
                || ist.format() == QImage::Format_Grayscale16
            ? QImage::Format_RGBA64
            : QImage::Format_ARGB32;
        soll.convertTo(art);
        ist.convertTo(art);
    }
    return soll == ist && soll.colorSpace() == ist.colorSpace();
}

bool nex_bild_bewegt(const QString &pfad)
{
    QImageReader leser(pfad);
    // Ein GIF kann bewegt sein, muss es aber nicht; 0 heißt: Der Leser weiß es erst am Ende
    return leser.canRead() && leser.supportsAnimation() && leser.imageCount() != 1;
}

QStringList nex_bild_schreibformate()
{
    QStringList formate;
    for (const QByteArray &f : QImageWriter::supportedImageFormats())
        formate << QString::fromLatin1(f).toLower();
    return formate;
}

QString nex_bild_als_pdf(const QString &quelle, const QString &ziel, double breite, double hoehe)
{
    QImageReader leser(quelle);
    leser.setAutoTransform(true);
    // Bildschirmfotos und Zeichnungen bleiben genau; Fotos legt Qt als JPEG hinein, sonst würden sie riesig
    const QByteArray art = leser.format();
    const bool genau = art == "png" || art == "bmp" || art == "gif" || art == "tiff";
    QImage bild = leser.read();
    if (bild.isNull())
        return QCoreApplication::translate("", "Das Bild lässt sich nicht lesen (%1).").arg(leser.errorString());
    if (bild.colorSpace().isValid() && bild.colorSpace() != QColorSpace(QColorSpace::SRgb))
        bild.convertToColorSpace(QColorSpace(QColorSpace::SRgb), QImage::Format_RGB32);
    QPdfWriter schreiber(ziel);
    schreiber.setPageSize(QPageSize(QSizeF(breite, hoehe), QPageSize::Point, QString(), QPageSize::ExactMatch));
    schreiber.setPageMargins(QMarginsF());
    schreiber.setResolution(1200);
    QPainter maler;
    if (!maler.begin(&schreiber))
        return QCoreApplication::translate("", "Die Seite lässt sich nicht schreiben.");
    const QRect blatt(0, 0, schreiber.width(), schreiber.height());
    maler.setRenderHint(QPainter::LosslessImageRendering, genau);
    maler.fillRect(blatt, Qt::white);
    maler.drawImage(blatt, bild);
    return maler.end() ? QString() : QCoreApplication::translate("", "Die Seite lässt sich nicht schreiben.");
}
