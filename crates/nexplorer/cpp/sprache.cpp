#include "sprache.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QLocale>
#include <QtCore/QTranslator>

#ifdef NEX_KI18N
#include <KLocalizedString>
#endif

// Aus src/sprache.rs: die Übersetzung (UTF-8, nicht mit 0 beendet, bleibt gültig) oder nullptr, wenn der Quelltext gilt
extern "C" const char *nex_text(const char *kontext, const char *quelle, int n, size_t *laenge);

namespace
{
class Uebersetzer : public QTranslator
{
public:
    using QTranslator::QTranslator;
    bool isEmpty() const override
    {
        return false;
    }
    QString translate(const char *, const char *quelle, const char *kontext, int n) const override
    {
        size_t laenge = 0;
        const char *text = nex_text(kontext ? kontext : "", quelle ? quelle : "", n, &laenge);
        return text ? QString::fromUtf8(text, qsizetype(laenge)) : QString();
    }
};
}

void nex_sprache_einrichten(const QString &kuerzel)
{
    QCoreApplication::installTranslator(new Uebersetzer(qApp));
    // Datum, Zahlen und Größen: die des Systems, wenn es dieselbe Sprache spricht. Sonst stünde „Dezember“ zwischen
    // englischen Texten; dann die Sprache der Oberfläche mit den Gewohnheiten des Landes, soweit Qt das kennt.
    const QLocale system = QLocale::system();
    const QLocale::Language sprache = QLocale(kuerzel).language();
    if (system.language() != sprache) {
        QLocale gemischt(sprache, system.territory());
        if (gemischt.territory() != system.territory())
            gemischt = sprache == QLocale::English ? QLocale(sprache, QLocale::UnitedKingdom) : QLocale(sprache);
        QLocale::setDefault(gemischt);
    }
#ifdef NEX_KI18N
    // Auch das, was KDE selbst beisteuert (OK, Abbrechen, Namen der Farbschemata)
    KLocalizedString::setLanguages({kuerzel});
#endif
}

QString nex_dezimalzeichen()
{
    return QLocale().decimalPoint();
}

QString nex_tausenderzeichen()
{
    return QLocale().groupSeparator();
}
