#include "farben.h"

#ifdef NEX_KSYNTAXHIGHLIGHTING

#include <algorithm>
#include <atomic>
#include <cmath>
#include <memory>
#include <mutex>

#include <QtCore/QCoreApplication>
#include <QtCore/QElapsedTimer>
#include <QtCore/QHash>
#include <QtCore/QList>
#include <QtCore/QPointer>
#include <QtCore/QThread>
#include <QtCore/QTimer>
#include <QtGui/QColor>
#include <QtGui/QTextBlock>
#include <QtGui/QTextCursor>
#include <QtGui/QTextDocument>
#include <QtGui/QTextLayout>
#include <QtQuick/QQuickTextDocument>

#include <KSyntaxHighlighting/AbstractHighlighter>
#include <KSyntaxHighlighting/Definition>
#include <KSyntaxHighlighting/Format>
#include <KSyntaxHighlighting/Repository>
#include <KSyntaxHighlighting/State>
#include <KSyntaxHighlighting/Theme>

namespace {

using Zeilenfarben = QList<QTextLayout::FormatRange>;

// So lange rechnet es höchstens; was dann noch fehlt, bleibt einfarbig
constexpr qint64 ZEITGRENZE = 2000;
// Eine einzelne Zeile lässt sich nicht abbrechen: sehr lange bleiben einfarbig
constexpr qsizetype ZEILENGRENZE = 20000;
// So viele Zeichen bekommen ihre Farben auf einmal, dann ist das Fenster wieder dran
constexpr int SCHRITT = 24000;

double helligkeit(const QColor &f)
{
    const auto k = [](double w) { return w <= 0.04045 ? w / 12.92 : std::pow((w + 0.055) / 1.055, 2.4); };
    return 0.2126 * k(f.redF()) + 0.7152 * k(f.greenF()) + 0.0722 * k(f.blueF());
}

// Manche Farbe des Themas (Kommentare, Satzzeichen) hebt sich kaum ab: so weit Richtung Schrift, bis sie lesbar ist
QColor lesbar(QColor farbe, bool dunkel)
{
    const double grund = dunkel ? 0.02 : 0.86;
    const int ziel = dunkel ? 255 : 0;
    for (int i = 0; i < 20; i++) {
        const double h = helligkeit(farbe);
        if ((std::max(h, grund) + 0.05) / (std::min(h, grund) + 0.05) >= 4.5)
            break;
        farbe = QColor(farbe.red() + (ziel - farbe.red()) / 10, farbe.green() + (ziel - farbe.green()) / 10,
                       farbe.blue() + (ziel - farbe.blue()) / 10);
    }
    return farbe;
}

class Rechner : public KSyntaxHighlighting::AbstractHighlighter
{
public:
    explicit Rechner(bool dunkel) : dunkel(dunkel) {}

    Zeilenfarben zeile(QStringView text)
    {
        farben.clear();
        if (text.size() < ZEILENGRENZE)
            stand = highlightLine(text, stand);
        return farben;
    }

protected:
    void applyFormat(int anfang, int laenge, const KSyntaxHighlighting::Format &format) override
    {
        const auto thema = theme();
        if (laenge <= 0 || format.isDefaultTextStyle(thema))
            return;
        // Der Hintergrund bleibt der des Fensters, nur Schriftfarbe und Schnitt kommen aus dem Thema
        QTextCharFormat f;
        if (format.hasTextColor(thema))
            f.setForeground(schrift(format.textColor(thema)));
        if (format.isBold(thema))
            f.setFontWeight(QFont::Bold);
        if (format.isItalic(thema))
            f.setFontItalic(true);
        if (format.isUnderline(thema))
            f.setFontUnderline(true);
        farben.append({anfang, laenge, f});
    }

private:
    QColor schrift(const QColor &farbe)
    {
        auto da = gewandelt.constFind(farbe.rgb());
        return da != gewandelt.constEnd() ? *da : *gewandelt.insert(farbe.rgb(), lesbar(farbe, dunkel));
    }

    const bool dunkel;
    QHash<QRgb, QColor> gewandelt;
    KSyntaxHighlighting::State stand;
    Zeilenfarben farben;
};

QList<Zeilenfarben> rechnen(const QString &text, const QString &name, const QString &mime, bool dunkel,
                            const std::atomic_bool &abbruch)
{
    using KSyntaxHighlighting::Repository;
    // Die Sammlung der Sprachen liest beim ersten Mal ihr Verzeichnis und ist nicht für mehrere Threads gemacht. Sie
    // lebt bis zum Ende des Programms: Beim Beenden kann noch ein Thread rechnen.
    static std::mutex riegel;
    const std::lock_guard sperre(riegel);
    if (abbruch)
        return {};
    static auto *sammlung = new Repository;
    auto sprache = sammlung->definitionForFileName(name);
    if (!sprache.isValid())
        sprache = sammlung->definitionForMimeType(mime);
    if (!sprache.isValid())
        return {};
    Rechner rechner(dunkel);
    rechner.setDefinition(sprache);
    rechner.setTheme(sammlung->defaultTheme(dunkel ? Repository::DarkTheme : Repository::LightTheme));
    QList<Zeilenfarben> alle;
    QElapsedTimer uhr;
    uhr.start();
    for (const QStringView zeile : QStringView(text).split(QChar::ParagraphSeparator)) {
        if (abbruch || uhr.elapsed() > ZEITGRENZE)
            break;
        alle.append(rechner.zeile(zeile));
    }
    return alle;
}

// Trägt die Farben von oben nach unten ein, je Schritt nur einen Augenblick: Jede Zeile wird dabei neu gesetzt
class Maler : public QObject
{
public:
    explicit Maler(QTextDocument *dokument) : QObject(dokument), dokument(dokument)
    {
        takt.setInterval(0);
        connect(&takt, &QTimer::timeout, this, [this] { schritt(); });
    }
    ~Maler() override { *abbruch = true; }

    void anfangen(QList<Zeilenfarben> neu)
    {
        farben = std::move(neu);
        block = dokument->begin();
        takt.start();
    }

    const std::shared_ptr<std::atomic_bool> abbruch = std::make_shared<std::atomic_bool>(false);

private:
    void schritt()
    {
        // Geklammert wie eine Änderung am Text: So setzt und zeichnet das Feld den Schritt einmal neu statt je Zeile
        QTextCursor klammer(dokument);
        klammer.beginEditBlock();
        for (int zeichen = 0; block.isValid() && nummer < farben.size() && zeichen < SCHRITT; block = block.next()) {
            block.layout()->setFormats(farben.at(nummer++));
            zeichen += block.length() + 40;
        }
        klammer.endEditBlock();
        if (!block.isValid() || nummer >= farben.size()) {
            takt.stop();
            farben.clear();
        }
    }

    QTextDocument *dokument;
    QTextBlock block;
    QList<Zeilenfarben> farben;
    qsizetype nummer = 0;
    QTimer takt;
};

} // namespace

void nex_text_faerben(QObject *feld, const QString &name, const QString &mime, bool dunkel)
{
    auto *quick = qobject_cast<QQuickTextDocument *>(feld);
    QTextDocument *dokument = quick ? quick->textDocument() : nullptr;
    if (!dokument || dokument->isEmpty())
        return;
    const auto kinder = dokument->children();
    for (QObject *kind : kinder)
        if (auto *alt = dynamic_cast<Maler *>(kind))
            delete alt;
    auto *maler = new Maler(dokument);
    // Der Text, wie ihn das Feld in Zeilen geteilt hat
    auto *faden = QThread::create([text = dokument->toRawText(), name, mime, dunkel, abbruch = maler->abbruch,
                                   maler = QPointer<QObject>(maler)] {
        QList<Zeilenfarben> farben = rechnen(text, name, mime, dunkel, *abbruch);
        if (*abbruch || farben.isEmpty() || !qApp)
            return;
        QMetaObject::invokeMethod(qApp, [maler, farben = std::move(farben)]() mutable {
            if (maler)
                static_cast<Maler *>(maler.data())->anfangen(std::move(farben));
        }, Qt::QueuedConnection);
    });
    QObject::connect(faden, &QThread::finished, faden, &QObject::deleteLater);
    faden->start(QThread::LowPriority);
}

#else

void nex_text_faerben(QObject *, const QString &, const QString &, bool) {}

#endif
