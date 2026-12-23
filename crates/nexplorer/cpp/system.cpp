#include "system.h"

#include <algorithm>
#include <atomic>

#include <QtCore/QBuffer>
#include <QtCore/QCoreApplication>
#include <QtCore/QDateTime>
#include <QtCore/QList>
#include <QtCore/QMimeData>
#include <QtCore/QMimeDatabase>
#include <QtCore/QMimeType>
#include <QtCore/QScopeGuard>
#include <QtCore/QSysInfo>
#include <QtCore/QUrl>
#include <QtGui/QClipboard>
#include <QtGui/QDesktopServices>
#include <QtGui/QDrag>
#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtGui/QImage>
#include <QtGui/QImageReader>
#include <QtGui/QWindow>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QAbstractItemModel>
#include <QtCore/QFileInfo>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlNetworkAccessManagerFactory>

#ifdef NEX_KCOLORSCHEME
#include <KColorSchemeManager>
#include <KColorSchemeModel>
#endif

#ifdef NEX_KWINDOWSYSTEM
#include <KWindowSystem>
#endif

namespace {

std::atomic<bool> fensterVorn{false};

const QString KDE_AUSSCHNITT = QStringLiteral("application/x-kde-cutselection");
const QString GNOME_DATEIEN = QStringLiteral("x-special/gnome-copied-files");

QMimeData *dateien(const QStringList &uris, bool ausschneiden = false)
{
    QList<QUrl> urls;
    QStringList pfade;
    QByteArray gnome(ausschneiden ? "cut" : "copy");
    for (const QString &uri : uris) {
        const QUrl url(uri);
        urls << url;
        pfade << url.toLocalFile();
        gnome += '\n';
        gnome += url.toEncoded();
    }
    auto *daten = new QMimeData;
    daten->setUrls(urls); // text/uri-list
    daten->setData(GNOME_DATEIEN, gnome);
    if (ausschneiden) {
        daten->setData(KDE_AUSSCHNITT, QByteArrayLiteral("1"));
    }
    daten->setText(pfade.join(QLatin1Char('\n')));
    return daten;
}

// Was gezeigt wird, stammt oft aus fremden Dateien (Musiktitel, Ordnersymbole, Markdown), und Qt lädt Bilder darin von
// selbst nach. Wer die Datei gebaut hat, erführe so, wer sie wann ansieht. Die Oberfläche braucht das Netz nie: nextrans
// und die Netzlaufwerke laufen in Rust und KIO, Links öffnet der Browser.
class NurLokal : public QNetworkAccessManager
{
public:
    using QNetworkAccessManager::QNetworkAccessManager;

protected:
    QNetworkReply *createRequest(Operation art, const QNetworkRequest &anfrage, QIODevice *daten) override
    {
        const QString schema = anfrage.url().scheme();
        if (schema == QLatin1String("file") || schema == QLatin1String("qrc") || schema == QLatin1String("data"))
            return QNetworkAccessManager::createRequest(art, anfrage, daten);
        // Ohne Adresse antwortet Qt selbst mit einem Fehler, ohne etwas zu öffnen
        return QNetworkAccessManager::createRequest(art, QNetworkRequest(), daten);
    }
};

class NurLokalFabrik : public QQmlNetworkAccessManagerFactory
{
public:
    // Auch aus den Fäden, die Bilder laden
    QNetworkAccessManager *create(QObject *eltern) override { return new NurLokal(eltern); }
};

} // namespace

void nex_netz_sperren(QQmlApplicationEngine &engine)
{
    static NurLokalFabrik fabrik;
    engine.setNetworkAccessManagerFactory(&fabrik);
}

bool nex_svg_zu_dicht(const QString &pfad)
{
    // Gepackt schrumpft ein SVG bis auf ein Tausendstel, und Qt packt es zum Lesen ganz aus
    const QFileInfo info(pfad);
    if (info.size() <= 256 * 1024)
        return false;
    QFile datei(pfad);
    if (!info.isFile() || !datei.open(QIODevice::ReadOnly))
        return false;
    // Nach dem Inhalt, nicht nach dem Namen: Qt erkennt es auch so
    return datei.read(2) == QByteArrayLiteral("\x1f\x8b");
}

QString nex_mime(const QString &pfad, bool ordner)
{
    static const QMimeDatabase db; // laut Qt aus jedem Thread nutzbar
    QMimeType art = ordner ? db.mimeTypeForName(QStringLiteral("inode/directory")) : db.mimeTypeForFile(pfad);
    // Nur der Name (ordnermodell.rs, nur_nach_dem_namen): Kämen mehrere Arten infrage, nähme Qt die erste nach dem
    // Alphabet, bei „.png“ also das seltene bewegte PNG. Richtig ist die, von der die anderen abstammen.
    if (!ordner && pfad.startsWith(QLatin1String("/dev/null/"))) {
        const QList<QMimeType> alle = db.mimeTypesForFileName(pfad);
        for (const QMimeType &a : alle) {
            if (alle.size() > 1 && std::all_of(alle.begin(), alle.end(), [&](const QMimeType &b) { return b.inherits(a.name()); }))
                art = a;
        }
    }
    return art.iconName() + QLatin1Char('\n') + art.genericIconName() + QLatin1Char('\n') + art.comment()
        + QLatin1Char('\n') + art.name();
}

bool nex_mime_erbt(const QString &typ, const QString &eltern)
{
    static const QMimeDatabase db;
    const QMimeType art = db.mimeTypeForName(typ);
    return art.isValid() && art.inherits(eltern);
}

bool nex_endung_bekannt(const QString &name)
{
    static const QMimeDatabase db;
    return !db.suffixForFileName(name).isEmpty();
}

bool nex_fenster_unterordnen(const QString &name, const QString &eltern)
{
    const auto fenster = QGuiApplication::topLevelWindows();
    for (QWindow *w : fenster) {
        if (w->objectName() != name)
            continue;
#ifdef NEX_KWINDOWSYSTEM
        // Wie xdg-desktop-portal-kde: unter Wayland ein Kennzeichen aus xdg-foreign, unter X11 die Fensternummer
        if (eltern.startsWith(QLatin1String("wayland:"))) {
            KWindowSystem::setMainWindow(w, eltern.mid(8));
            return true;
        }
        if (eltern.startsWith(QLatin1String("x11:"))) {
            bool ok = false;
            const WId id = eltern.mid(4).toULongLong(&ok, 16);
            if (ok && id != 0) {
                KWindowSystem::setMainWindow(w, id);
                return true;
            }
        }
#else
        Q_UNUSED(eltern);
#endif
        return false;
    }
    return false;
}

bool nex_oeffnen(const QString &uri)
{
    return QDesktopServices::openUrl(QUrl(uri));
}

void nex_kopieren(const QStringList &uris, bool ausschneiden)
{
    QGuiApplication::clipboard()->setMimeData(dateien(uris, ausschneiden));
}

void nex_text_kopieren(const QString &text)
{
    QGuiApplication::clipboard()->setText(text);
}

QStringList nex_einfuegen()
{
    const QMimeData *daten = QGuiApplication::clipboard()->mimeData();
    if (!daten || !daten->hasUrls()) {
        return {};
    }
    const bool ausschneiden = daten->data(KDE_AUSSCHNITT) == "1" || daten->data(GNOME_DATEIEN).startsWith("cut\n");
    QStringList liste{ausschneiden ? QStringLiteral("cut") : QStringLiteral("copy")};
    for (const QUrl &url : daten->urls()) {
        liste << url.toString(QUrl::FullyEncoded);
    }
    return liste;
}

QString nex_ablage_art()
{
    const QMimeData *daten = QGuiApplication::clipboard()->mimeData();
    if (!daten)
        return {};
    // Diesen Vermerk setzen KeePassXC, Bitwarden und andere, damit niemand das Passwort aufhebt
    if (daten->data(QStringLiteral("x-kde-passwordManagerHint")) == "secret")
        return QStringLiteral("geheim");
    // Tabellen und Textprogramme legen zum Text ein Bild davon dazu: gemeint ist der Text. Ein Bild aus dem Browser
    // oder ein Bildschirmfoto kommt ohne Text.
    if (daten->hasFormat(QStringLiteral("text/plain")))
        return QStringLiteral("text");
    return daten->hasImage() ? QStringLiteral("bild") : QString();
}

// Bietet das andere Programm das Bild nur als JPEG an, bleibt es eines
static bool nurJpeg()
{
    const QMimeData *daten = QGuiApplication::clipboard()->mimeData();
    return daten && !daten->hasFormat(QStringLiteral("image/png")) && daten->hasFormat(QStringLiteral("image/jpeg"));
}

QString nex_ablage_name()
{
    // Kein Doppelpunkt in der Uhrzeit: Den nimmt Windows in Namen nicht an
    const QString wann = QDateTime::currentDateTime().toString(QStringLiteral("yyyy-MM-dd HH.mm"));
    if (nex_ablage_art() == QLatin1String("text"))
        return QCoreApplication::translate("", "Text %1.txt").arg(wann);
    const QString endung = nurJpeg() ? QStringLiteral("jpg") : QStringLiteral("png");
    return QCoreApplication::translate("", "Bild %1.%2").arg(wann, endung);
}

QByteArray nex_ablage_inhalt()
{
    const QMimeData *daten = QGuiApplication::clipboard()->mimeData();
    const QString art = nex_ablage_art();
    if (art == QLatin1String("text"))
        return daten->text().toUtf8();
    if (art != QLatin1String("bild"))
        return {};
    // Wie es angeboten wird, ohne es neu zu packen
    const QByteArray fertig = daten->data(nurJpeg() ? QStringLiteral("image/jpeg") : QStringLiteral("image/png"));
    if (!fertig.isEmpty())
        return fertig;
    QByteArray bytes;
    QBuffer puffer(&bytes);
    const QImage bild = qvariant_cast<QImage>(daten->imageData());
    if (bild.isNull() || !puffer.open(QIODevice::WriteOnly) || !bild.save(&puffer, "PNG"))
        return {};
    return bytes;
}

bool nex_zwischenablage_eigen()
{
    return QGuiApplication::clipboard()->ownsClipboard();
}

void nex_zwischenablage_leeren()
{
    QGuiApplication::clipboard()->clear();
}

bool nex_fenster_vorn()
{
    return fensterVorn.load(std::memory_order_relaxed);
}

static int ziehende = 0;

bool nex_zieht()
{
    return ziehende > 0;
}

int nex_ziehen(const QStringList &uris, bool nurKopieren)
{
    // `exec` kehrt erst nach dem Loslassen zurück
    ++ziehende;
    const auto fertig = qScopeGuard([] { --ziehende; });
    auto *ziehen = new QDrag(QGuiApplication::instance());
    ziehen->setMimeData(dateien(uris));
    // Liegt die Datei nur vorübergehend da, gäbe eine Verknüpfung bald ins Leere
    if (nurKopieren)
        return int(ziehen->exec(Qt::CopyAction, Qt::CopyAction));
    // Kopieren und Verschieben anbieten, Kopieren als Vorschlag (Ziel entscheidet, Dolphin fragt nach)
    return int(ziehen->exec(Qt::CopyAction | Qt::MoveAction | Qt::LinkAction, Qt::CopyAction));
}

void nex_einrichten()
{
    QGuiApplication::setDesktopFileName(QStringLiteral("dev.nexapps.nexplorer"));
    // Das helle Zeichen kommt mit dem Programm und geht als Bild an die Fenster (unter Wayland über xdg-toplevel-icon).
    // Nur über den Namen hielte KWin an dem Bild fest, das es beim ersten Start geladen hat.
    QIcon zeichen(QStringLiteral(":/symbole/zeichen.svg"));
    QGuiApplication::setWindowIcon(zeichen.isNull() ? QIcon::fromTheme(QStringLiteral("dev.nexapps.nexplorer")) : zeichen);
    // Einstellungen landen in ~/.config/nexplorer/nexplorer.conf
    QCoreApplication::setOrganizationName(QStringLiteral("nexplorer"));
    // Wann Schluss ist, entscheidet Hauptfenster.qml: erst wenn kein Fenster mehr offen ist und kein Auftrag mehr läuft
    QGuiApplication::setQuitOnLastWindowClosed(false);
    QObject::connect(qGuiApp, &QGuiApplication::focusWindowChanged, qGuiApp,
                     [](QWindow *fenster) { fensterVorn.store(fenster != nullptr, std::memory_order_relaxed); });
    // Sonst beendet Qt das Programm auch, wenn die letzte QEventLoopLocker-Sperre fällt, etwa als Dienst vor dem ersten
    // Fenster
    QCoreApplication::setQuitLockEnabled(false);
#ifdef NEX_KCOLORSCHEME
    // Holt ein früher gewähltes eigenes Farbschema zurück (wie Dolphin)
    KColorSchemeManager::instance();
#endif
}

QString nex_farbschemata()
{
    QJsonObject aus;
    QJsonArray liste;
#ifdef NEX_KCOLORSCHEME
    auto *verwalter = KColorSchemeManager::instance();
    const QAbstractItemModel *modell = verwalter->model();
    for (int i = 0; i < modell->rowCount(); ++i) {
        const QModelIndex stelle = modell->index(i, 0);
        QJsonObject schema;
        schema.insert(QStringLiteral("id"), stelle.data(KColorSchemeModel::IdRole).toString());
        schema.insert(QStringLiteral("name"), stelle.data(KColorSchemeModel::NameRole).toString());
        liste.append(schema);
    }
    aus.insert(QStringLiteral("aktiv"), verwalter->activeSchemeId());
#endif
    aus.insert(QStringLiteral("liste"), liste);
    return QString::fromUtf8(QJsonDocument(aus).toJson(QJsonDocument::Compact));
}

bool nex_farbschema_setzen(const QString &id)
{
#ifdef NEX_KCOLORSCHEME
    KColorSchemeManager::instance()->activateSchemeId(id);
    return true;
#else
    Q_UNUSED(id)
    return false;
#endif
}

void nex_aktivierung_vorbereiten(const QString &token)
{
    if (!token.isEmpty()) {
        qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
    }
}

QString nex_ordnerfarbe()
{
    const QImage bild = QIcon::fromTheme(QStringLiteral("folder")).pixmap(QSize(64, 64)).toImage();
    if (bild.isNull())
        return QStringLiteral("#3daee9");
    // Unten in der Mitte liegt bei allen üblichen Themen die Vorderseite des Ordners
    const QColor farbe = bild.pixelColor(bild.width() / 2, bild.height() * 7 / 10);
    return farbe.alpha() < 128 ? QStringLiteral("#3daee9") : farbe.name();
}

QString nex_abmessungen(const QString &pfad)
{
    // Auch Maße nennt Qt erst, wenn es das ganze SVG gelesen hat
    if (nex_svg_zu_dicht(pfad) || nex_svg_verdaechtig(QFile::encodeName(pfad).constData()))
        return {};
    QImageReader leser(pfad);
    // Wie die Datei gedreht gezeigt wird (Fotos vom Telefon), so zählen Breite und Höhe
    leser.setAutoTransform(true);
    QSize groesse = leser.size();
    if (!groesse.isValid())
        return {};
    if (leser.transformation() & QImageIOHandler::TransformationRotate90)
        groesse.transpose();
    return QString::number(groesse.width()) + QLatin1Char(' ') + QString::number(groesse.height());
}

QString nex_umgebung()
{
    const QString plattform = QGuiApplication::platformName();
    const QString sitzung = plattform.startsWith(QLatin1String("wayland")) ? QStringLiteral("Wayland")
        : plattform == QLatin1String("xcb")                                ? QStringLiteral("X11")
                                                                           : plattform;
    return QStringList{QStringLiteral("Qt: ") + QString::fromLatin1(qVersion()),
                       QStringLiteral("System: ") + QSysInfo::prettyProductName(),
                       QStringLiteral("Kernel: ") + QSysInfo::kernelVersion(),
                       QStringLiteral("Sitzung: ") + sitzung}
        .join(QLatin1Char('\n'));
}
