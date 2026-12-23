// Vorschaubilder nach der freedesktop-Spezifikation „Thumbnail Managing Standard“.
//
// Name im Zwischenspeicher: MD5 der Adresse, wie QUrl sie kodiert (so machen es KIO und Dolphin). Gültig ist ein
// Bild nur, solange Thumb::MTime zur Datei passt. Bilder, die Qt lesen kann, verkleinert nexplorer selbst (HEIC vom iPhone
// braucht kimageformats und libheif); den Rest machen Hilfsprogramme, siehe unten.

#include "system.h"
#include "vorschau.h"

#include <QtCore/QAtomicInteger>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDateTime>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QHash>
#include <QtCore/QFileInfo>
#include <QtCore/QMimeDatabase>
#include <QtCore/QProcess>
#include <QtCore/QRunnable>
#include <QtCore/QSaveFile>
#include <QtCore/QScopeGuard>
#include <QtCore/QSemaphore>
#include <QtCore/QStandardPaths>
#include <QtCore/QTemporaryDir>
#include <QtCore/QThread>
#include <QtCore/QThreadPool>
#include <QtCore/QUrl>
#include <QtGui/QImage>
#include <QtGui/QGuiApplication>
#include <QtGui/QImageReader>
#include <QtGui/QPainter>
#include <QtGui/QPalette>
#include <QtGui/QScreen>
#include <QtQuick/QQuickImageProvider>
#include <QtSvg/QSvgRenderer>
#include <QtQuick/QQuickAsyncImageProvider>
#include <QtQuick/QQuickImageResponse>
#include <QtQuick/QQuickTextureFactory>

#include <sys/resource.h>

namespace {

// Größere Bilder lesen wir nicht selbst: das dauert und lohnt sich für ein Vorschaubild nicht
constexpr qint64 GROESSTE_DATEI = 100 * 1024 * 1024;

// Was sich nicht verkleinert lesen lässt (PNG, WebP; JPEG kann es), liegt beim Lesen ganz im Speicher: 24 Megapixel sind
// rund 90 MB. Davon höchstens zwei zugleich, sonst kostet ein Ordner voll davon kurz über ein halbes Gigabyte.
constexpr qint64 GROSSES_BILD = 10 * 1000 * 1000;
QSemaphore grosseBilder(2);

struct Stufe {
    const char *ordner;
    int kante;
};
constexpr Stufe STUFEN[] = {{"normal", 128}, {"large", 256}, {"x-large", 512}, {"xx-large", 1024}};

QString zwischenspeicher()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) + QStringLiteral("/thumbnails/");
}

// Ein gespeichertes Vorschaubild, wenn es zur Datei passt
QImage gespeichert(const QString &datei, qint64 mtime)
{
    QImage bild;
    if (!bild.load(datei, "PNG"))
        return {};
    if (bild.text(QStringLiteral("Thumb::MTime")).toLongLong() != mtime)
        return {};
    return bild;
}

// Ablegen wie die Spezifikation es will: Ordner nur für uns, Datei atomar
void ablegen(const QString &ordner, const QString &name, QImage bild, const QFileInfo &info, qint64 mtime, const QString &art)
{
    if (!QDir().mkpath(ordner))
        return;
    QFile::setPermissions(ordner, QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner);
    bild.setText(QStringLiteral("Thumb::URI"), QString::fromLatin1(QUrl::fromLocalFile(info.absoluteFilePath()).toEncoded()));
    bild.setText(QStringLiteral("Thumb::MTime"), QString::number(mtime));
    bild.setText(QStringLiteral("Thumb::Size"), QString::number(info.size()));
    bild.setText(QStringLiteral("Thumb::Mimetype"), art);
    bild.setText(QStringLiteral("Software"), QStringLiteral("nexplorer"));
    QSaveFile datei(ordner + QLatin1Char('/') + name);
    if (datei.open(QIODevice::WriteOnly) && bild.save(&datei, "PNG")) {
        datei.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner);
        datei.commit();
    }
}

// ---- Vorschaubilder, die ein Hilfsprogramm macht (Videos, PDFs und was sonst installiert ist) ----
//
// Welches Programm welche Dateien kann, steht in /usr/share/thumbnailers (dieselben Einträge nimmt GNOME); PDFs macht
// pdftoppm aus poppler. Fremde Dateien sind nicht harmlos: Das Programm läuft, wenn es geht, in einer Sandbox
// (bubblewrap) ohne Netz und ohne den Rest der Platte, mit wenig Vorrang und begrenzter Zeit.

constexpr int HOECHSTENS_MS = 15000;
// So lange muss eine Datei ruhen: Eine, die gerade geladen wird, ist noch nicht lesbar
constexpr int RUHE_S = 3;
// Danach versucht nexplorer es noch einmal (vielleicht ist inzwischen ein besseres Programm da)
constexpr int FEHLSCHLAG_TAGE = 7;

// Das Programm schließt gerade: nichts mehr anfangen und nichts mehr abwarten
QAtomicInteger<int> schluss = 0;

struct Helfer {
    QString programm;
    // Mit den Platzhaltern %i (Datei), %u (Adresse), %o (Ergebnis, PNG), %s (Kantenlänge)
    QStringList angaben;
};

const QHash<QString, Helfer> &helfer()
{
    static const QHash<QString, Helfer> alle = [] {
        QHash<QString, Helfer> h;
        const QMimeDatabase db;
        const QStringList orte = QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("thumbnailers"),
                                                           QStandardPaths::LocateDirectory);
        for (const QString &ort : orte) {
            const QDir ordner(ort);
            for (const QString &name : ordner.entryList({QStringLiteral("*.thumbnailer")}, QDir::Files, QDir::Name)) {
                QFile datei(ordner.filePath(name));
                if (!datei.open(QIODevice::ReadOnly))
                    continue;
                QString versuch, befehl;
                QStringList arten;
                for (const QByteArray &roh : datei.readAll().split('\n')) {
                    const QString zeile = QString::fromUtf8(roh).trimmed();
                    if (zeile.startsWith(QLatin1String("TryExec=")))
                        versuch = zeile.mid(8);
                    else if (zeile.startsWith(QLatin1String("Exec=")))
                        befehl = zeile.mid(5);
                    else if (zeile.startsWith(QLatin1String("MimeType=")))
                        arten = zeile.mid(9).split(QLatin1Char(';'), Qt::SkipEmptyParts);
                }
                QStringList teile = QProcess::splitCommand(befehl);
                if (teile.isEmpty() || (!versuch.isEmpty() && QStandardPaths::findExecutable(versuch).isEmpty()))
                    continue;
                const QString programm = QStandardPaths::findExecutable(teile.takeFirst());
                if (programm.isEmpty())
                    continue;
                for (const QString &art : arten) {
                    // Manche nennen einen Zweitnamen der Art; was zuerst kommt (eigene Einträge), gilt
                    const QMimeType echt = db.mimeTypeForName(art);
                    const QString schluessel = echt.isValid() ? echt.name() : art;
                    if (!h.contains(schluessel))
                        h.insert(schluessel, {programm, teile});
                }
            }
        }
        const QString pdf = QStandardPaths::findExecutable(QStringLiteral("pdftoppm"));
        if (!pdf.isEmpty())
            h.insert(QStringLiteral("application/pdf"),
                     {pdf, {QStringLiteral("-png"), QStringLiteral("-singlefile"), QStringLiteral("-f"), QStringLiteral("1"),
                            QStringLiteral("-l"), QStringLiteral("1"), QStringLiteral("-scale-to"), QStringLiteral("%s"),
                            QStringLiteral("%i"), QStringLiteral("%o")}});
        return h;
    }();
    return alle;
}

// Nach dem Inhalt: Qt liest ein SVG auch, wenn es „.png“ heißt
bool svgVerdaechtig(const QString &pfad)
{
    return nex_svg_verdaechtig(QFile::encodeName(pfad).constData());
}

// nexplorer selbst als Hilfsprogramm für SVGs, die beim Zeichnen hängen könnten
const Helfer &svgHelfer()
{
    static const Helfer selbst{QCoreApplication::applicationFilePath(),
                               {QStringLiteral("--svg-zeichnen"), QStringLiteral("%i"), QStringLiteral("%o"), QStringLiteral("%s")}};
    return selbst;
}

const Helfer *helferFuer(const QMimeType &art)
{
    const auto &alle = helfer();
    for (const QString &name : QStringList{art.name()} + art.allAncestors()) {
        const auto treffer = alle.constFind(name);
        if (treffer != alle.constEnd())
            return &*treffer;
    }
    return nullptr;
}

// Der Anfang des Aufrufs für die Sandbox; leer, wenn es hier keine gibt
const QStringList &sandbox()
{
    static const QStringList aufruf = [] {
        const QString bwrap = QStandardPaths::findExecutable(QStringLiteral("bwrap"));
        if (bwrap.isEmpty())
            return QStringList();
        QStringList a{bwrap, QStringLiteral("--unshare-all"), QStringLiteral("--die-with-parent"), QStringLiteral("--new-session"),
                      QStringLiteral("--clearenv"), QStringLiteral("--setenv"), QStringLiteral("PATH"), QStringLiteral("/usr/bin"),
                      QStringLiteral("--setenv"), QStringLiteral("HOME"), QStringLiteral("/tmp"),
                      QStringLiteral("--setenv"), QStringLiteral("LANG"), QStringLiteral("C.UTF-8"),
                      QStringLiteral("--ro-bind"), QStringLiteral("/usr"), QStringLiteral("/usr")};
        for (const char *ort : {"/bin", "/sbin", "/lib", "/lib64"}) {
            const QString o = QString::fromLatin1(ort);
            const QFileInfo i(o);
            if (i.isSymLink())
                a << QStringLiteral("--symlink") << i.readSymLink() << o;
            else if (i.exists())
                a << QStringLiteral("--ro-bind") << o << o;
        }
        for (const char *ort : {"/etc/ld.so.cache", "/etc/fonts", "/etc/alternatives", "/var/cache/fontconfig"})
            a << QStringLiteral("--ro-bind-try") << QString::fromLatin1(ort) << QString::fromLatin1(ort);
        a << QStringLiteral("--proc") << QStringLiteral("/proc") << QStringLiteral("--dev") << QStringLiteral("/dev")
          << QStringLiteral("--tmpfs") << QStringLiteral("/tmp");
        // Manche Systeme verbieten sie; dann ohne, wie es auch Dolphin macht
        QProcess probe;
        probe.start(a.first(), a.mid(1) + QStringList{QStringLiteral("/usr/bin/true")});
        if (!probe.waitForFinished(5000) || probe.exitStatus() != QProcess::NormalExit || probe.exitCode() != 0)
            return QStringList();
        return a;
    }();
    return aufruf;
}

enum class Ausgang { Fertig, Gescheitert, Abgebrochen };

Ausgang helferLaufen(const Helfer &h, const QString &pfad, int kante, const QAtomicInteger<int> &abbruch, QImage &bild)
{
    const QTemporaryDir ablage;
    if (!ablage.isValid())
        return Ausgang::Abgebrochen;
    const bool drinnen = h.programm.startsWith(QLatin1String("/usr/")) && !sandbox().isEmpty();
    // In der Sandbox heißt die Datei immer gleich; ihr Name und ihr Ordner gehen das Programm nichts an
    const QString endung = QFileInfo(pfad).suffix();
    const QString ein = drinnen ? QStringLiteral("/ein/datei") + (endung.isEmpty() ? QString() : QLatin1Char('.') + endung) : pfad;
    const QString aus = (drinnen ? QStringLiteral("/aus") : ablage.path()) + QStringLiteral("/bild.png");
    const bool pdf = h.programm.endsWith(QLatin1String("/pdftoppm"));
    QStringList angaben;
    for (QString a : h.angaben) {
        if (a == QLatin1String("%i"))
            a = ein;
        else if (a == QLatin1String("%u"))
            a = QString::fromLatin1(QUrl::fromLocalFile(ein).toEncoded());
        else if (a == QLatin1String("%o"))
            a = pdf ? aus.chopped(4) : aus; // pdftoppm hängt die Endung selbst an
        else if (a == QLatin1String("%s"))
            a = QString::number(kante);
        angaben << a;
    }
    QStringList befehl;
    if (drinnen)
        befehl = sandbox() + QStringList{QStringLiteral("--ro-bind"), pfad, ein, QStringLiteral("--bind"), ablage.path(), QStringLiteral("/aus"),
                                         QStringLiteral("--chdir"), QStringLiteral("/tmp")};
    befehl << h.programm << angaben;

    QProcess lauf;
    lauf.setStandardInputFile(QProcess::nullDevice());
    lauf.setStandardOutputFile(QProcess::nullDevice());
    lauf.setStandardErrorFile(QProcess::nullDevice());
    lauf.setChildProcessModifier([] {
        ::setpriority(PRIO_PROCESS, 0, 15);
        const rlimit zeit{HOECHSTENS_MS / 1000 * 2, HOECHSTENS_MS / 1000 * 2};
        ::setrlimit(RLIMIT_CPU, &zeit);
        const rlimit speicher{6ULL << 30, 6ULL << 30};
        ::setrlimit(RLIMIT_AS, &speicher);
        const rlimit kern{0, 0};
        ::setrlimit(RLIMIT_CORE, &kern);
    });
    lauf.start(befehl.first(), befehl.mid(1));
    if (!lauf.waitForStarted())
        return Ausgang::Abgebrochen;
    QElapsedTimer uhr;
    uhr.start();
    while (!lauf.waitForFinished(100) && lauf.state() != QProcess::NotRunning) {
        const bool weg = abbruch.loadRelaxed() || schluss.loadRelaxed();
        if (weg || uhr.elapsed() > HOECHSTENS_MS) {
            lauf.kill();
            lauf.waitForFinished(2000);
            return weg ? Ausgang::Abgebrochen : Ausgang::Gescheitert;
        }
    }
    if (lauf.exitStatus() != QProcess::NormalExit || lauf.exitCode() != 0 || !bild.load(ablage.path() + QStringLiteral("/bild.png"), "PNG"))
        return Ausgang::Gescheitert;
    return Ausgang::Fertig;
}

// Eine Datei, ihr Name im Zwischenspeicher und die Stufe, die für den Wunsch reicht
struct Gesuch {
    QFileInfo info;
    QString name;
    qint64 mtime;
    // Ändert sich auch, wenn das Änderungsdatum bleibt (Drehen)
    QDateTime angefasst;
    int stufe = 0;

    Gesuch(const QString &pfad, int wunsch)
        : info(pfad), mtime(info.lastModified().toSecsSinceEpoch()), angefasst(info.metadataChangeTime())
    {
        const QByteArray adresse = QUrl::fromLocalFile(info.absoluteFilePath()).toEncoded();
        name = QString::fromLatin1(QCryptographicHash::hash(adresse, QCryptographicHash::Md5).toHex()) + QStringLiteral(".png");
        while (stufe < 3 && STUFEN[stufe].kante < wunsch)
            ++stufe;
    }
    int kante() const { return STUFEN[stufe].kante; }
    void merken(QImage &bild, const QString &art) const
    {
        // Während des Lesens ersetzt: Dieses Bild zeigt noch das alte
        if (QFileInfo(info.filePath()).metadataChangeTime() != angefasst)
            return;
        if (bild.width() > kante() || bild.height() > kante())
            bild = bild.scaled(kante(), kante(), Qt::KeepAspectRatio, Qt::SmoothTransformation);
        ablegen(zwischenspeicher() + QLatin1String(STUFEN[stufe].ordner), name,
                bild.convertToFormat(bild.hasAlphaChannel() ? QImage::Format_ARGB32 : QImage::Format_RGB32), info, mtime, art);
    }
    // Wo steht, dass es mit dieser Datei schon einmal nicht ging
    static QString fehlschlaege() { return zwischenspeicher() + QStringLiteral("fail/nexplorer-1"); }
    bool gescheitert() const
    {
        const QFileInfo merk(fehlschlaege() + QLatin1Char('/') + name);
        return merk.exists() && merk.lastModified().daysTo(QDateTime::currentDateTime()) < FEHLSCHLAG_TAGE
            && !gespeichert(merk.filePath(), mtime).isNull();
    }
};

// Aus dem Zwischenspeicher oder selbst gelesen. Bleibt es leer, sagt `helfen`, ob ein Hilfsprogramm es könnte.
QImage vorschau(const QString &pfad, int wunsch, bool &helfen)
{
    const Gesuch g(pfad, wunsch);
    if (!g.info.isFile())
        return {};
    const QString speicher = zwischenspeicher();
    // Dateien im Zwischenspeicher selbst bekommen keine Vorschau (sonst wächst er endlos)
    if (g.info.absoluteFilePath().startsWith(speicher))
        return QImage(pfad);

    // Kleinste Stufe, die reicht; sonst eine größere, zur Not auch eine kleinere (besser unscharf als keins)
    const int erste = g.stufe;
    const int reihenfolge[] = {erste, erste + 1, erste + 2, erste + 3, erste - 1, erste - 2, erste - 3};
    for (int i : reihenfolge) {
        if (i < 0 || i > 3)
            continue;
        const QImage bild = gespeichert(speicher + QLatin1String(STUFEN[i].ordner) + QLatin1Char('/') + g.name, g.mtime);
        if (!bild.isNull())
            return bild;
    }

    const QMimeType art = QMimeDatabase().mimeTypeForFile(g.info, QMimeDatabase::MatchExtension);
    if (!art.name().startsWith(QLatin1String("image/"))) {
        helfen = g.info.size() > 0 && helferFuer(art) && !g.gescheitert();
        return {};
    }
    if (g.info.size() > GROESSTE_DATEI || nex_svg_zu_dicht(pfad))
        return {};
    if (svgVerdaechtig(pfad)) {
        helfen = !g.gescheitert();
        return {};
    }
    QImageReader leser(pfad);
    leser.setAutoTransform(true);
    if (!leser.canRead()) {
        helfen = g.info.size() > 0 && helferFuer(art) && !g.gescheitert();
        return {};
    }
    const QSize original = leser.size();
    const int kante = g.kante();
    if (original.isValid() && (original.width() > kante || original.height() > kante))
        leser.setScaledSize(original.scaled(kante, kante, Qt::KeepAspectRatio));
    // Ohne Größe im Kopf der Datei gilt es als groß
    const bool gross = !leser.supportsOption(QImageIOHandler::ScaledSize)
        && (!original.isValid() || qint64(original.width()) * original.height() > GROSSES_BILD);
    if (gross)
        grosseBilder.acquire();
    const auto frei = qScopeGuard([gross] {
        if (gross)
            grosseBilder.release();
    });
    QImage bild = leser.read();
    if (!bild.isNull())
        g.merken(bild, art.name());
    return bild;
}

// Dasselbe mit einem Hilfsprogramm
QImage mitHelfer(const QString &pfad, int wunsch, const QAtomicInteger<int> &abbruch)
{
    const Gesuch g(pfad, wunsch);
    for (;;) {
        const qint64 alter = QDateTime::currentSecsSinceEpoch() - g.mtime;
        if (alter < 0 || alter >= RUHE_S)
            break;
        if (abbruch.loadRelaxed() || schluss.loadRelaxed())
            return {};
        QThread::msleep(100);
    }
    const auto geaendert = [&] { return QFileInfo(pfad).lastModified().toSecsSinceEpoch() != g.mtime; };
    // Jetzt zählt auch der Inhalt: „.ts“ ist ein Video oder ein Programmtext
    const QMimeType art = QMimeDatabase().mimeTypeForFile(g.info);
    const Helfer *h = svgVerdaechtig(pfad) ? &svgHelfer() : helferFuer(art);
    if (!h || geaendert())
        return {};
    QImage bild;
    const Ausgang ausgang = helferLaufen(*h, g.info.absoluteFilePath(), g.kante(), abbruch, bild);
    // Inzwischen geändert: Die Liste fragt mit der neuen Zeit noch einmal
    if (ausgang == Ausgang::Abgebrochen || geaendert())
        return {};
    if (ausgang == Ausgang::Fertig) {
        g.merken(bild, art.name());
        return bild;
    }
    QImage leer(1, 1, QImage::Format_ARGB32);
    leer.fill(Qt::transparent);
    ablegen(Gesuch::fehlschlaege(), g.name, leer, g.info, g.mtime, art.name());
    return {};
}

class Antwort : public QQuickImageResponse, public QRunnable
{
public:
    Antwort(QString pfad, int kante, QThreadPool *helfer, bool gross)
        : m_pfad(std::move(pfad)), m_kante(kante), m_helfer(helfer), m_gross(gross)
    {
        // Die Antwort gehört der Engine; der Pool darf sie nicht löschen
        setAutoDelete(false);
    }

    void run() override
    {
        if (!m_abgebrochen.loadRelaxed() && !schluss.loadRelaxed()) {
            if (m_gross) {
                helferLaufen(svgHelfer(), m_pfad, qMin(m_kante, 4096), m_abgebrochen, m_bild);
            } else if (m_beimHelfer) {
                m_bild = mitHelfer(m_pfad, m_kante, m_abgebrochen);
            } else {
                m_bild = vorschau(m_pfad, m_kante, m_beimHelfer);
                if (m_beimHelfer) {
                    // In die Schlange der Hilfsprogramme; ab hier kann es diese Antwort schon nicht mehr geben
                    m_helfer->start(this);
                    return;
                }
            }
        }
        emit finished();
    }

    void cancel() override { m_abgebrochen.storeRelaxed(1); }

    // Ohne Vorschau ein durchsichtiges Pixel statt eines Fehlers: Qt schriebe sonst für jede Datei eine Warnung.
    // QML zeigt dann das Symbol (Bildbreite 1).
    QQuickTextureFactory *textureFactory() const override
    {
        if (m_bild.isNull()) {
            QImage leer(1, 1, QImage::Format_ARGB32_Premultiplied);
            leer.fill(Qt::transparent);
            return QQuickTextureFactory::textureFactoryForImage(leer);
        }
        return QQuickTextureFactory::textureFactoryForImage(m_bild);
    }

    QString errorString() const override { return {}; }

private:
    QString m_pfad;
    int m_kante;
    QThreadPool *m_helfer;
    // Ein SVG für die Schnellansicht: in voller Größe und nicht in den Zwischenspeicher
    bool m_gross;
    bool m_beimHelfer = false;
    QImage m_bild;
    QAtomicInteger<int> m_abgebrochen = 0;
};

class Lieferant : public QQuickAsyncImageProvider
{
public:
    Lieferant()
    {
        m_pool.setMaxThreadCount(qBound(2, QThread::idealThreadCount() / 2, 6));
        // Für sich, damit ein Ordner voller Videos die Bilder daneben nicht aufhält
        m_helfer.setMaxThreadCount(2);
    }
    ~Lieferant() override
    {
        schluss.storeRelaxed(1);
        // Erst der eine: Er reicht noch an den anderen weiter
        m_pool.waitForDone();
        m_helfer.waitForDone();
    }

    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &groesse) override
    {
        // id: „<Änderungszeit>/<Pfad mit encodeURIComponent>“; die Zeit sorgt nur dafür, dass Qt nach einer
        // Änderung nicht das alte Bild aus seinem eigenen Speicher nimmt
        const QString pfad = QUrl::fromPercentEncoding(id.section(QLatin1Char('/'), 1).toUtf8());
        const int kante = qMax(64, qMax(groesse.width(), groesse.height()));
        // „svg…“ statt der Zeit: So fragt die Schnellansicht nach einem, das hängen könnte (src/schnellansicht.rs)
        const bool gross = id.startsWith(QLatin1String("svg"));
        auto *antwort = new Antwort(pfad, kante, &m_helfer, gross);
        // Darauf wartet jemand: vor allen Vorschaubildern
        if (gross)
            m_helfer.start(antwort, 1);
        else
            m_pool.start(antwort);
        return antwort;
    }

private:
    QThreadPool m_pool;
    QThreadPool m_helfer;
};

} // namespace

// Symbole der Oberfläche: Lucide wie in den nex-Apps (symbole/), schwarz gezeichnet und hier in eine Farbe gesetzt.
// „image://symbol/<name>“ nimmt die Textfarbe des Systems, „image://symbol/<name>/<rrggbb>“ eine eigene.
class Symbole : public QQuickImageProvider
{
public:
    Symbole()
        : QQuickImageProvider(QQuickImageProvider::Image)
    {
    }

    // Der ganze Lucide-Satz (symbole/lucide.txt: Name, Suchwörter, Knoten), beim ersten Bedarf gelesen
    static const QHash<QString, QByteArray> &alle()
    {
        static const QHash<QString, QByteArray> satz = [] {
            QHash<QString, QByteArray> h;
            QFile datei(QStringLiteral(":/symbole/lucide.txt"));
            if (datei.open(QIODevice::ReadOnly)) {
                for (const QByteArray &zeile : datei.readAll().split('\n')) {
                    const QList<QByteArray> teile = zeile.split('\t');
                    if (teile.size() == 3)
                        h.insert(QString::fromUtf8(teile[0]), teile[2]);
                }
            }
            return h;
        }();
        return satz;
    }

    QImage requestImage(const QString &id, QSize *groesse, const QSize &wunsch) override
    {
        const QString name = id.section(QLatin1Char('/'), 0, 0);
        const QString farbe = id.section(QLatin1Char('/'), 1, 1);
        QByteArray svg;
        QFile datei(QStringLiteral(":/symbole/") + name + QStringLiteral(".svg"));
        if (datei.open(QIODevice::ReadOnly)) {
            svg = datei.readAll();
        } else {
            const auto knoten = alle().constFind(name);
            if (knoten == alle().constEnd())
                return {};
            svg = QByteArrayLiteral("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" "
                                    "fill=\"none\" stroke=\"#000000\" stroke-width=\"1.5\" stroke-linecap=\"round\" "
                                    "stroke-linejoin=\"round\">")
                + *knoten + QByteArrayLiteral("</svg>");
        }
        const QColor ton = farbe.isEmpty() ? QGuiApplication::palette().color(QPalette::WindowText)
                                           : QColor(QLatin1Char('#') + farbe);
        svg.replace("#000000", ton.name().toLatin1());

        // Qt Quick fragt die logische Größe an; bei Bildschirmskalierung (etwa 1,75) in echten Pixeln zeichnen,
        // sonst wird das Symbol hochgezogen und unscharf
        qreal faktor = 1;
        for (const QScreen *schirm : QGuiApplication::screens())
            faktor = qMax(faktor, schirm->devicePixelRatio());
        const int breite = qRound((wunsch.width() > 0 ? wunsch.width() : 64) * faktor);
        const int hoehe = wunsch.height() > 0 ? qRound(wunsch.height() * faktor) : breite;
        QImage bild(breite, hoehe, QImage::Format_ARGB32_Premultiplied);
        bild.fill(Qt::transparent);
        QSvgRenderer zeichner(svg);
        QPainter maler(&bild);
        maler.setRenderHint(QPainter::Antialiasing);
        zeichner.render(&maler);
        maler.end();
        bild.setDevicePixelRatio(faktor);
        if (groesse)
            *groesse = bild.size();
        return bild;
    }
};

bool nex_svg_zeichnen(const QString &quelle, const QString &ziel, int kante)
{
    QImageReader leser(quelle);
    const QSize gross(qBound(16, kante, 4096), qBound(16, kante, 4096));
    const QSize original = leser.size();
    leser.setScaledSize(original.isEmpty() ? gross : original.scaled(gross, Qt::KeepAspectRatio).expandedTo(QSize(1, 1)));
    const QImage bild = leser.read();
    return !bild.isNull() && bild.save(ziel, "PNG");
}

void nex_vorschau_vergessen(const QString &pfad)
{
    const Gesuch g(pfad, 0);
    for (const Stufe &s : STUFEN)
        QFile::remove(zwischenspeicher() + QLatin1String(s.ordner) + QLatin1Char('/') + g.name);
}

void nex_vorschau_anmelden(QQmlApplicationEngine &engine)
{
    engine.addImageProvider(QStringLiteral("symbol"), new Symbole);
    engine.addImageProvider(QStringLiteral("vorschau"), new Lieferant);
}
