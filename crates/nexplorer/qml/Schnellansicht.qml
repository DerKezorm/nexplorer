// Schnellansicht (Leertaste): zeigt den Eintrag unter dem Fokus, ohne ein Programm zu öffnen. Bilder, PDFs, Videos,
// Ton, Text, Markdown, Tabellen und der Text aus Word und Ähnlichem; alles andere mit Symbol und Eckdaten. Pfeiltasten blättern durch den Ordner und nehmen die
// Auswahl mit, Leertaste oder Escape schließt, Enter öffnet mit dem Standardprogramm. Ein eigenes Fenster über dem, aus
// dem es kommt: verschieben, größer ziehen, und klickt man dahinter eine andere Datei an, zeigt es die.
// Strg+Mausrad (oder Strg + und −) zoomt Bilder und PDFs, Strg+0 passt sie wieder ein.
// Unter Fotos steht, womit und wann sie aufgenommen sind (I blendet es aus und ein); L und R drehen sie.
// Aussortieren beim Durchblättern: 1 bis 5 gibt Sterne (0 keine), M merkt vor, Entf wirft weg und zeigt das nächste.
// Was vorgemerkt ist, lässt sich unten gemeinsam kopieren, verschieben oder wegwerfen; beim Schließen ist es ausgewählt.

import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtMultimedia
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: blick

    // Die Dateiliste, aus der geblättert wird
    required property Item liste

    property int zeile: -1
    // [pfad, uri, name, mime, symbol, ersatz, typname, ordner, groesse, geaendert, fotozeichen, fotodateien]
    property var daten: []
    readonly property string pfad: daten[0] || ""
    readonly property string uri: daten[1] || ""
    readonly property string name: daten[2] || ""
    readonly property string mime: daten[3] || ""
    readonly property bool istOrdner: daten[7] === "1"
    readonly property real groesse: Number(daten[8] || 0)
    readonly property real geaendert: Number(daten[9] || 0)
    // Ein Foto aus mehreren Dateien: „RAW+JPG“ und wie viele es sind; was man hier tut, gilt für alle
    readonly property string fotozeichen: daten[10] || ""
    readonly property int fotodateien: Number(daten[11] || 1)
    // Der Ordner hat sich unter der Ansicht geändert: Sie bleibt bei ihrer Datei, auch wenn die jetzt in einer anderen
    // Zeile steht, und geht zu, wenn es sie nicht mehr gibt. Erst nach dem Ereignis, wenn alle Zeilen stimmen.
    function nachziehen() {
        if (!opened || pfad === "")
            return
        if (vorgemerkt.length > 0 && vorgemerkt.some(p => liste.modell.zeileVon(p) < 0))
            vorgemerkt = vorgemerkt.filter(p => liste.modell.zeileVon(p) >= 0)
        const z = liste.modell.zeileVon(pfad)
        if (z >= 0) {
            zeile = z
            neuLesen(z)
            return
        }
        if (beimDrehen.running)
            return
        // Hier gelöscht (mit Rückfrage, etwa im Netz): weiter mit dem Nachbarn
        const n = weg === pfad ? nachbarn.map(p => liste.modell.zeileVon(p)).find(z => z >= 0) : undefined
        if (n === undefined)
            close()
        else
            hin(n)
    }

    // Ein anderes Programm (oder „PDF-Seiten bearbeiten“) hat die Datei geändert. Gedrehte Bilder kommen über `fassung`,
    // und Filme fingen von vorn an.
    function neuLesen(z) {
        if (beimDrehen.running || art === "video" || art === "ton" || istOrdner)
            return
        const d = liste.modell.vorschauDaten(z)
        if (d.length > 0 && (d[8] !== daten[8] || d[9] !== daten[9]))
            zeigen(z)
    }
    // Im Fenster dahinter eine andere Datei angeklickt: Sie kommt hierher. Mehrere ausgewählt: bleibt, wie es ist.
    function folgen() {
        const p = liste.aktuellerPfad || ""
        if (!opened || p === "" || p === pfad || liste.auswahlAnzahl > 1)
            return
        const z = liste.modell.zeileVon(p)
        if (z >= 0)
            zeigen(z)
    }
    Connections {
        target: blick.liste
        // Die feste Liste im Aufräumen-Fenster hat keinen
        ignoreUnknownSignals: true
        function onAktuellerPfadChanged() { Qt.callLater(blick.folgen) }
        // Anderer Tab, oder das Fenster dahinter ist zu
        function onVisibleChanged() { if (!blick.liste.visible) blick.close() }
    }

    // ── Aussortieren ──
    // Nur, wo sich etwas ändern lässt; die feste Liste im Aufräumen-Fenster kennt `schreibbar` nicht
    readonly property bool sortierbar: liste.schreibbar === true && liste.dialog !== true
    property var vorgemerkt: []
    readonly property bool markiert: vorgemerkt.indexOf(pfad) >= 0
    property int sterne: 0
    // Was zuletzt gelöscht werden sollte, und was davor und danach stand
    property string weg: ""
    property var nachbarn: []
    // Beim Schließen soll die Auswahl der Liste bleiben, wie sie ist
    property bool ohneAuswahl: false

    onPfadChanged: {
        beimDrehen.stop()
        sterne = pfad !== "" && sortierbar ? Metadaten.bewertung(pfad) : 0
    }

    function bewerten(wert) {
        if (!sortierbar || pfad === "")
            return
        for (const p of liste.mitBeidateien([pfad])) {
            const f = Metadaten.bewertungSetzen(p, wert)
            if (f)
                liste.gescheitert(f)
        }
        sterne = Metadaten.bewertung(pfad)
    }
    // „2 Fotos, 5 Dateien“, wenn Fotos aus mehreren Dateien dabei sind, sonst ""
    function fotozahl(pfade) {
        return pfade.length > 0 && liste.modell.fotos_da === true && liste.modell.fotosUnter(pfade) > 0
            ? liste.umfang(pfade) : ""
    }
    function vormerken() {
        if (sortierbar && pfad !== "")
            vorgemerkt = markiert ? vorgemerkt.filter(p => p !== pfad) : vorgemerkt.concat([pfad])
    }
    function wegwerfen() {
        // Noch einmal Entf, während die Datei schon auf dem Weg ist
        if (!sortierbar || pfad === "" || liste.modell.zeileVon(pfad) < 0)
            return
        const pfadVon = z => liste.modell.vorschauDaten(z)[0] || ""
        const alt = pfad
        let nach = "", vor = ""
        for (let z = zeile + 1; z < liste.ansicht.count && nach === ""; z++)
            nach = pfadVon(z)
        for (let z = zeile - 1; z >= 0 && vor === ""; z--)
            vor = pfadVon(z)
        nachbarn = [nach, vor].filter(p => p !== "")
        weg = alt
        if (!liste.pfadeWegwerfen([alt]))
            return
        vorgemerkt = vorgemerkt.filter(p => p !== alt)
        if (nachbarn.length === 0)
            close()
        else
            hin(liste.modell.zeileVon(nachbarn[0]))
    }
    // Schließt und tut es dann mit allem Vorgemerkten
    function mitVorgemerkten(tun) {
        close()
        Qt.callLater(tun)
    }
    function hin(z) {
        liste.gehe(z, false, false)
        zeigen(z)
    }

    // ── Aufnahmedaten unter Fotos ──
    readonly property bool istBild: mime.startsWith("image/")
    // Gemerkt für alle Fenster; gelesen beim Öffnen, damit es überall gilt, was zuletzt gewählt war
    property bool aufnahmedaten: true
    Settings {
        id: merker
        category: "Schnellansicht"
    }
    function aufnahmedatenUmschalten() {
        aufnahmedaten = !aufnahmedaten
        merker.setValue("aufnahmedaten", aufnahmedaten)
    }
    // Die Datei, wie sie auf der Platte liegt (aus einem Archiv: die herausgeholte); im Netz nichts, das läse zu lange
    readonly property string fotoPfad: aufnahmedaten && istBild && inhalt.adresse.startsWith("file://") && liste.modell.netz !== true
        ? decodeURIComponent(inhalt.adresse.replace(/^file:\/\//, "")) : ""
    onFotoPfadChanged: {
        angaben.abbrechen()
        verzoegert.restart()
    }
    Eigenschaften {
        id: angaben
    }
    // Erst wenn man einen Augenblick stehen bleibt: Wer durchblättert, soll nicht auf jede Datei warten
    Timer {
        id: verzoegert
        interval: 150
        onTriggered: if (blick.fotoPfad !== "") angaben.zeigen([blick.fotoPfad])
    }
    readonly property string aufnahmezeile: {
        if (fotoPfad === "" || angaben.pfade.length !== 1 || angaben.pfade[0] !== fotoPfad || angaben.details === "")
            return ""
        const w = {}
        for (const [name, wert] of JSON.parse(angaben.details))
            w[name] = wert
        const iso = w[qsTr("ISO")]
        return [w[qsTr("Kamera")], w[qsTr("Objektiv")], w[qsTr("Belichtung")], w[qsTr("Blende")],
                iso ? "ISO " + iso : "", w[qsTr("Brennweite")], w[qsTr("Aufgenommen")],
                w[qsTr("Abmessungen")]].filter(t => t).join("  ·  ")
    }

    // ── PDF ──
    // Die Seiten links, gemerkt für alle Fenster
    property bool seitenleiste: true
    readonly property int seitenzahl: ansichtLader.item && ansichtLader.item.seitenzahl || 0
    function seitenleisteUmschalten() {
        seitenleiste = !seitenleiste
        merker.setValue("seitenleiste", seitenleiste)
    }
    // „PDF-Seiten bearbeiten“ geht auf: Hier stünde sonst die alte Fassung davor
    readonly property bool seitenBearbeitbar: mime === "application/pdf" && opened && !!liste.pdfSeitenMoeglich
        && liste.pdfSeitenMoeglich(pfad)
    function seitenBearbeiten() {
        const p = pfad
        close()
        liste.pdfBearbeiten([p], false)
    }

    // ── Zoomen ──
    function zoomen(mal) {
        if (ansichtLader.item && ansichtLader.item.zoomen)
            ansichtLader.item.zoomen(mal)
    }

    // ── Drehen ──
    readonly property bool drehbar: sortierbar && istBild && liste.modell.netz !== true && mime !== "image/svg+xml"
    // Neu, sobald die Datei gedreht ist: andere Adresse für das Bild, und die Abmessungen darunter
    readonly property int fassung: Bildwandler.fassung(fotoPfad || pfad, Bildwandler.stand)
    onFassungChanged: verzoegert.restart()
    function drehen(viertel) {
        if (!drehbar || pfad === "")
            return
        beimDrehen.restart()
        liste.bilderDrehen(viertel, [pfad])
    }
    // Dabei kann die Datei einen Augenblick fehlen; deshalb nicht gleich schließen
    Timer {
        id: beimDrehen
        interval: 3000
        onTriggered: blick.nachziehen()
    }

    // Bild oder PDF ließ sich nicht lesen: dann wie „sonst“
    property bool fehlschlag: false

    function zeigen(z) {
        const d = liste.modell.vorschauDaten(z)
        if (d.length === 0) {
            close()
            return
        }
        // Erst die Art zurücksetzen (lädt), dann die neue Adresse: sonst bekäme die alte Ansicht kurz die neue Datei
        inhalt.zeigen(d[0], d[3], d[7] === "1", liste.modell.nummer || 0)
        zeile = z
        fehlschlag = false
        daten = d
        if (!opened)
            open()
    }
    // Leertaste im Fenster dahinter: auf derselben Datei geht es zu, auf einer anderen zeigt es die
    function umschalten(z) {
        if (opened && liste.modell.vorschauDaten(z)[0] === pfad) {
            close()
            return
        }
        zeigen(z)
        raise()
        requestActivate()
    }

    function blaettern(schritt) {
        let neu = zeile + schritt
        // Über Gruppenköpfe hinweg
        while (neu >= 0 && neu < liste.ansicht.count && liste.modell.vorschauDaten(neu).length === 0)
            neu += schritt
        if (neu >= 0 && neu < liste.ansicht.count)
            hin(neu)
    }

    Schnellinhalt {
        id: inhalt
        onAdresseChanged: blick.scanSchliessen()
        onTextGelesen: (text, fehler) => {
            blick.scanLaeuft = false
            blick.scanText = text
            blick.scanFehler = fehler !== "" ? fehler : text === "" ? qsTr("In dieser Datei steht kein lesbarer Text.") : ""
        }
    }

    // Der Text aus einem Bild oder Scan, zum Markieren und Kopieren (Taste T)
    readonly property bool scanMoeglich: (inhalt.art === "bild" || inhalt.art === "pdf") && inhalt.textMoeglich(name)
    property bool scanOffen: false
    property bool scanLaeuft: false
    property string scanText: ""
    property string scanFehler: ""
    function scanSchliessen() {
        scanOffen = false
        scanLaeuft = false
        scanText = ""
        scanFehler = ""
    }
    function scanUmschalten() {
        if (scanOffen) {
            scanSchliessen()
            return
        }
        scanOffen = true
        scanLaeuft = true
        inhalt.textLesen(pfad)
    }

    readonly property string art: fehlschlag && (inhalt.art === "bild" || inhalt.art === "pdf") ? "sonst" : inhalt.art

    // In kleinen Fenstern bleiben von den Knöpfen nur die Symbole; der Name und das × gehen vor
    readonly property bool schmal: width < Kirigami.Units.gridUnit * 47
    readonly property bool sehrSchmal: width < Kirigami.Units.gridUnit * 37

    readonly property bool opened: visible
    signal closed()
    minimumWidth: Kirigami.Units.gridUnit * 20
    minimumHeight: Kirigami.Units.gridUnit * 14
    color: Kirigami.Theme.backgroundColor
    title: name

    // Beim ersten Mal so groß wie das meiste vom Fenster dahinter, danach so, wie man es zuletzt hatte
    property bool gemessen: false
    function open() {
        aufnahmedaten = String(merker.value("aufnahmedaten", true)) === "true"
        seitenleiste = String(merker.value("seitenleiste", true)) === "true"
        if (!gemessen) {
            gemessen = true
            const hinten = liste.Window.window
            const mass = (name, sonst, platz, mindestens) =>
                Math.round(Math.max(mindestens, Math.min(Number(merker.value(name, 0)) || sonst, platz * 0.95)))
            width = mass("breite", (hinten ? hinten.width : 1000) * 0.86, Screen.desktopAvailableWidth, minimumWidth)
            height = mass("hoehe", (hinten ? hinten.height : 700) * 0.86, Screen.desktopAvailableHeight, minimumHeight)
        }
        show()
        raise()
        requestActivate()
        rahmen.forceActiveFocus()
    }
    onClosing: {
        if (visibility === Window.Windowed) {
            merker.setValue("breite", width)
            merker.setValue("hoehe", height)
        }
    }
    onVisibleChanged: if (!visible) closed()
    Shortcut {
        sequences: [StandardKey.Close]
        onActivated: blick.close()
    }

    onClosed: {
        inhalt.beenden()
        const marken = ohneAuswahl ? [] : vorgemerkt.filter(p => liste.modell.zeileVon(p) >= 0)
        ohneAuswahl = false
        vorgemerkt = []
        weg = ""
        daten = []
        zeile = -1
        if (marken.length > 0) {
            liste.auswaehlen(marken, false)
            const fotos = fotozahl(marken)
            liste.meldung(fotos === "" || marken.length === 1
                ? qsTr("Das Vorgemerkte ist ausgewählt.|%Ln Vorgemerkte sind ausgewählt.", "", marken.length)
                : qsTr("Das Vorgemerkte ist ausgewählt (%1).|%Ln Vorgemerkte sind ausgewählt (%1).", "", marken.length)
                    .arg(fotos))
        }
        liste.ansicht.forceActiveFocus()
    }

    Connections {
        target: blick.liste.modell
        function onOrdnerChanged() {
            blick.ohneAuswahl = blick.visible
            blick.close()
        }
    }
    Connections {
        target: blick.liste.modell
        // Die feste Liste im Aufräumen-Fenster ändert sich nicht und meldet nichts davon
        ignoreUnknownSignals: true
        function onModelReset() { Qt.callLater(blick.nachziehen) }
        function onRowsInserted() { Qt.callLater(blick.nachziehen) }
        function onRowsRemoved() { Qt.callLater(blick.nachziehen) }
        function onRowsMoved() { Qt.callLater(blick.nachziehen) }
        function onLayoutChanged() { Qt.callLater(blick.nachziehen) }
        function onDataChanged() { Qt.callLater(blick.nachziehen) }
    }

    ColumnLayout {
        id: rahmen
        anchors.fill: parent
        spacing: 0
        focus: true

        Keys.onPressed: ereignis => {
            if (ereignis.modifiers & Qt.ControlModifier) {
                const plus = ereignis.key === Qt.Key_Plus || ereignis.key === Qt.Key_Equal
                if (plus || ereignis.key === Qt.Key_Minus)
                    blick.zoomen(plus ? 1.25 : 0.8)
                else if (ereignis.key === Qt.Key_0 && ansichtLader.item && ansichtLader.item.zoomZurueck)
                    ansichtLader.item.zoomZurueck()
                if (plus || ereignis.key === Qt.Key_Minus || ereignis.key === Qt.Key_0) {
                    ereignis.accepted = true
                    return
                }
            }
            switch (ereignis.key) {
            case Qt.Key_Space:
            case Qt.Key_Escape:
                blick.close()
                break
            case Qt.Key_Left:
            case Qt.Key_Up:
                blick.blaettern(-1)
                break
            case Qt.Key_Right:
            case Qt.Key_Down:
                blick.blaettern(1)
                break
            // Rollen, wo es etwas zu rollen gibt (Text, Tabelle, PDF)
            case Qt.Key_PageUp:
            case Qt.Key_PageDown:
            case Qt.Key_Home:
            case Qt.Key_End:
                if (!ansichtLader.item || !ansichtLader.item.rollen)
                    return
                ansichtLader.item.rollen(ereignis.key)
                break
            case Qt.Key_Return:
            case Qt.Key_Enter:
                oeffnen.trigger()
                break
            case Qt.Key_Delete:
                blick.wegwerfen()
                break
            case Qt.Key_M:
                blick.vormerken()
                break
            case Qt.Key_I:
                if (!blick.istBild)
                    return
                blick.aufnahmedatenUmschalten()
                break
            case Qt.Key_T:
                if (!blick.scanMoeglich || (ereignis.modifiers & ~Qt.ShiftModifier))
                    return
                blick.scanUmschalten()
                break
            case Qt.Key_S:
                if (blick.seitenzahl < 2 || (ereignis.modifiers & ~Qt.ShiftModifier))
                    return
                blick.seitenleisteUmschalten()
                break
            case Qt.Key_L:
            case Qt.Key_R:
                if (!blick.drehbar || (ereignis.modifiers & ~Qt.ControlModifier))
                    return
                blick.drehen(ereignis.key === Qt.Key_L ? 3 : 1)
                break
            default:
                if (ereignis.key < Qt.Key_0 || ereignis.key > Qt.Key_5 || (ereignis.modifiers & ~Qt.KeypadModifier))
                    return
                blick.bewerten(2 * (ereignis.key - Qt.Key_0))
            }
            ereignis.accepted = true
        }

        QQC2.Action {
            id: oeffnen
            // Im Öffnen- und Speichern-Dialog wählt es die Datei, statt sie zu öffnen
            readonly property bool nehmen: blick.liste.dialog === true && !blick.istOrdner
            text: blick.istOrdner ? qsTr("Öffnen") : nehmen ? qsTr("Diese nehmen") : qsTr("Mit Standardprogramm öffnen")
            icon.source: nehmen ? "image://symbol/check" : "image://symbol/external-link"
            onTriggered: {
                // Nach dem Pfad, nicht nach der Zeile: Die kann inzwischen eine andere Datei zeigen
                const m = blick.liste.modell
                const z = m.zeileVon ? m.zeileVon(blick.pfad) : blick.zeile
                blick.close()
                if (z >= 0)
                    m.aktivieren(z)
            }
        }

        // Neue Stelle einer rollenden Fläche nach Bild auf/ab, Pos1 oder Ende
        function rollstelle(flaeche, taste) {
            const oben = flaeche.originY, unten = Math.max(oben, oben + flaeche.contentHeight - flaeche.height)
            const seite = flaeche.height * 0.9
            flaeche.contentY = taste === Qt.Key_Home ? oben : taste === Qt.Key_End ? unten
                : Math.max(oben, Math.min(unten, flaeche.contentY + (taste === Qt.Key_PageUp ? -seite : seite)))
        }

        // Kopfzeile: Stelle im Ordner, was sich mit der Datei tun lässt, Öffnen; der Name steht im Fenstertitel
        QQC2.ToolBar {
            Layout.fillWidth: true
            position: QQC2.ToolBar.Header

            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing
                Symbolknopf {
                    visible: blick.seitenzahl > 1
                    icon.source: "image://symbol/panel-left"
                    beschriftung: qsTr("Alle Seiten")
                    kuerzel: "S"
                    checked: blick.seitenleiste
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.seitenleisteUmschalten()
                }
                QQC2.Label {
                    Layout.leftMargin: Kirigami.Units.smallSpacing
                    opacity: 0.7
                    visible: !blick.sehrSchmal
                    text: qsTr("%1 von %2").arg(blick.zeile + 1).arg(blick.liste.ansicht.count)
                }
                Item {
                    Layout.fillWidth: true
                }
                QQC2.Label {
                    opacity: 0.7
                    visible: blick.fotozeichen !== "" && !blick.schmal
                    text: qsTr("1 Datei|%Ln Dateien", "", blick.fotodateien)
                }
                Fotozeichen {
                    visible: zeichen !== "" && !blick.sehrSchmal
                    zeichen: blick.fotozeichen
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                }
                Sterne {
                    Layout.leftMargin: Kirigami.Units.largeSpacing
                    Layout.rightMargin: Kirigami.Units.smallSpacing
                    visible: blick.sortierbar && !blick.sehrSchmal
                    wert: blick.sterne
                    groesse: Kirigami.Units.iconSizes.small
                    onGewaehlt: wert => blick.bewerten(wert)
                    HoverHandler { id: ueberSternen }
                    QQC2.ToolTip.text: qsTr("Bewerten (Tasten 1 bis 5, 0 nimmt sie weg)")
                    QQC2.ToolTip.visible: ueberSternen.hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }
                Symbolknopf {
                    visible: blick.sortierbar
                    icon.source: blick.markiert ? "image://symbol/bookmark-check" : "image://symbol/bookmark"
                    beschriftung: blick.markiert ? qsTr("Vorgemerkt") : qsTr("Vormerken")
                    kuerzel: "M"
                    mitText: !blick.schmal
                    checked: blick.markiert
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.vormerken()
                }
                Symbolknopf {
                    visible: blick.drehbar
                    icon.source: "image://symbol/rotate-ccw"
                    beschriftung: qsTr("Nach links drehen")
                    kuerzel: "L"
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.drehen(3)
                }
                Symbolknopf {
                    visible: blick.drehbar
                    icon.source: "image://symbol/rotate-cw"
                    beschriftung: qsTr("Nach rechts drehen")
                    kuerzel: "R"
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.drehen(1)
                }
                Symbolknopf {
                    visible: blick.seitenBearbeitbar
                    icon.source: "image://symbol/file-pen"
                    beschriftung: qsTr("PDF-Seiten bearbeiten …")
                    mitText: !blick.schmal
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.seitenBearbeiten()
                }
                Symbolknopf {
                    visible: blick.scanMoeglich
                    icon.source: "image://symbol/scan-text"
                    beschriftung: qsTr("Text herauslesen")
                    kuerzel: "T"
                    checked: blick.scanOffen
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.scanUmschalten()
                }
                Symbolknopf {
                    visible: blick.istBild
                    icon.source: "image://symbol/info"
                    beschriftung: qsTr("Aufnahmedaten")
                    kuerzel: "I"
                    checked: blick.aufnahmedaten
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.aufnahmedatenUmschalten()
                }
                Symbolknopf {
                    visible: blick.sortierbar
                    icon.source: "image://symbol/trash-2"
                    beschriftung: blick.liste.modell.netz === true ? qsTr("Endgültig löschen …")
                                                                         : qsTr("In den Papierkorb werfen")
                    kuerzel: "Entf"
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.wegwerfen()
                }
                Symbolknopf {
                    action: oeffnen
                    mitText: !blick.schmal
                    focusPolicy: Qt.NoFocus
                }
            }
        }

        Loader {
            id: ansichtLader
            clip: true
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: blick.opened
            sourceComponent: {
                switch (blick.art) {
                // Was sich bewegen kann, spielt; das kann aber nicht drehen, wie es im Foto steht
                case "bild": return /^image\/(gif|webp|avif|jxl|apng|.*-sequence)$/.test(blick.mime) ? bewegtAnsicht : bildAnsicht
                case "pdf": return pdfAnsicht
                case "video": return videoAnsicht
                case "ton": return tonAnsicht
                case "text":
                case "dokument":
                case "markdown": return textAnsicht
                case "tabelle": return tabellenAnsicht
                case "": return laedtAnsicht
                default: return eckdatenAnsicht
                }
            }
        }

        // Der herausgelesene Text unter dem Bild
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: false
            Layout.preferredHeight: Math.round(blick.height * 0.35)
            Layout.margins: Kirigami.Units.largeSpacing
            visible: blick.scanOffen
            spacing: Kirigami.Units.smallSpacing
            RowLayout {
                Layout.fillWidth: true
                QQC2.BusyIndicator {
                    visible: blick.scanLaeuft
                    running: visible
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: blick.scanLaeuft ? qsTr("Der Text wird gelesen …")
                        : blick.scanFehler || qsTr("Text aus der Datei. Bitte prüfen, die Erkennung irrt sich manchmal.")
                }
                Symbolknopf {
                    visible: blick.scanText !== ""
                    mitText: true
                    icon.source: "image://symbol/copy"
                    beschriftung: qsTr("Alles kopieren")
                    focusPolicy: Qt.NoFocus
                    onClicked: {
                        scanFeld.selectAll()
                        scanFeld.copy()
                        scanFeld.deselect()
                    }
                }
            }
            QQC2.ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                visible: blick.scanText !== ""
                QQC2.TextArea {
                    id: scanFeld
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    text: blick.scanText
                    // Leertaste, Esc und Pfeile gelten weiter der Ansicht
                    activeFocusOnPress: false
                }
            }
        }

        // Womit und wann aufgenommen; die Zeile bleibt auch leer stehen, damit das Bild beim Blättern nicht springt
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            visible: blick.aufnahmedaten && blick.istBild
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            opacity: 0.7
            // Kamera und Objektiv kommen aus der Datei
            textFormat: Text.PlainText
            text: blick.aufnahmezeile || " "
        }

        // Was mit dem Vorgemerkten geschehen soll
        QQC2.ToolBar {
            Layout.fillWidth: true
            visible: blick.vorgemerkt.length > 0
            position: QQC2.ToolBar.Footer
            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing
                QQC2.Label {
                    Layout.leftMargin: Kirigami.Units.smallSpacing
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    readonly property string fotos: blick.fotozahl(blick.vorgemerkt)
                    text: fotos === "" ? qsTr("1 vorgemerkt|%Ln vorgemerkt", "", blick.vorgemerkt.length)
                        : qsTr("1 vorgemerkt (%1)|%Ln vorgemerkt (%1)", "", blick.vorgemerkt.length).arg(fotos)
                    font.bold: true
                }
                Symbolknopf {
                    icon.source: "image://symbol/folder-output"
                    beschriftung: qsTr("Kopieren nach …")
                    mitText: !blick.schmal
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.mitVorgemerkten(() => blick.liste.nachOrt(false))
                }
                Symbolknopf {
                    icon.source: "image://symbol/folder-symlink"
                    beschriftung: qsTr("Verschieben nach …")
                    mitText: !blick.schmal
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.mitVorgemerkten(() => blick.liste.nachOrt(true))
                }
                Symbolknopf {
                    icon.source: "image://symbol/trash-2"
                    beschriftung: blick.liste.modell.netz === true ? qsTr("Endgültig löschen …")
                                                                         : qsTr("In den Papierkorb")
                    mitText: !blick.schmal
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.mitVorgemerkten(() => blick.liste.wegwerfen())
                }
                Symbolknopf {
                    icon.source: "image://symbol/x"
                    beschriftung: qsTr("Vormerkungen aufheben")
                    focusPolicy: Qt.NoFocus
                    onClicked: blick.vorgemerkt = []
                }
            }
        }
    }

    Component {
        id: laedtAnsicht
        Item {
            QQC2.BusyIndicator {
                anchors.centerIn: parent
            }
        }
    }

    // Der Anhang macht ein gedrehtes Bild zu einer neuen Adresse
    readonly property string bildAdresse: inhalt.adresse === "" || fassung === 0 ? inhalt.adresse : inhalt.adresse + "#" + fassung

    Component {
        id: bildAnsicht
        Zoomflaeche {
            id: fotoflaeche
            Image {
                id: foto
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                // Hochkant aufgenommene Fotos liegen oft quer in der Datei und sagen nur, wie herum sie gehören
                autoTransform: true
                smooth: true
                mipmap: true
                retainWhileLoading: true
                // Mehr, als auf den Bildschirm passt, muss nicht gelesen werden
                // Vergrößert in Stufen mehr; ist die Datei kleiner, bleibt es bei ihr
                readonly property int stufe: Math.pow(2, Math.min(2, Math.ceil(Math.log2(fotoflaeche.zoom))))
                sourceSize: Qt.size(Screen.width * Screen.devicePixelRatio * stufe, Screen.height * Screen.devicePixelRatio * stufe)
                source: blick.bildAdresse
                // Das nächste Bild beginnt wieder ganz
                onSourceChanged: fotoflaeche.zoomZurueck()
                // Ein SVG, das nicht fertig wurde, kommt als ein einzelner durchsichtiger Punkt (cpp/vorschau.cpp)
                onStatusChanged: if (status === Image.Error
                                     || status === Image.Ready && implicitWidth <= 1 && source.toString().startsWith("image://"))
                                     blick.fehlschlag = true
            }
            QQC2.BusyIndicator {
                anchors.centerIn: parent
                running: foto.status === Image.Loading
            }
        }
    }

    Component {
        id: bewegtAnsicht
        Zoomflaeche {
            id: bewegtflaeche
            AnimatedImage {
                id: bild
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
                mipmap: true
                // Animiert nur, was es kann (GIF, WebP); sonst ein Bild
                playing: frameCount > 1
                source: blick.bildAdresse
                onSourceChanged: bewegtflaeche.zoomZurueck()
                onStatusChanged: if (status === Image.Error) blick.fehlschlag = true
            }
            QQC2.BusyIndicator {
                anchors.centerIn: parent
                running: bild.status === Image.Loading
            }
        }
    }

    Component {
        id: pdfAnsicht
        PdfAnsicht {
            // Der Anhang, weil Qt sich Seitenbilder unter der Adresse merkt: Sonst sähe man eine geänderte PDF noch alt
            adresse: inhalt.adresse + "#" + Date.now()
            seitenleiste: blick.seitenleiste && !blick.sehrSchmal
            onFehlgeschlagen: blick.fehlschlag = true
        }
    }

    // Abspielen, Spulen, Zeit; für Video und Ton
    component Wiedergabe: RowLayout {
        id: wiedergabe
        required property MediaPlayer spieler
        spacing: Kirigami.Units.smallSpacing

        function zeit(ms) {
            const s = Math.floor(ms / 1000)
            const m = Math.floor(s / 60)
            return m + ":" + String(s % 60).padStart(2, "0")
        }

        Symbolknopf {
            focusPolicy: Qt.NoFocus
            icon.source: wiedergabe.spieler.playbackState === MediaPlayer.PlayingState ? "image://symbol/pause" : "image://symbol/play"
            onClicked: wiedergabe.spieler.playbackState === MediaPlayer.PlayingState ? wiedergabe.spieler.pause() : wiedergabe.spieler.play()
        }
        QQC2.Slider {
            Layout.fillWidth: true
            focusPolicy: Qt.NoFocus
            from: 0
            to: Math.max(1, wiedergabe.spieler.duration)
            value: wiedergabe.spieler.position
            enabled: wiedergabe.spieler.seekable
            onMoved: wiedergabe.spieler.setPosition(value)
        }
        QQC2.Label {
            text: wiedergabe.zeit(wiedergabe.spieler.position) + " / " + wiedergabe.zeit(wiedergabe.spieler.duration)
            font.features: { "tnum": 1 }
        }
    }

    Component {
        id: videoAnsicht
        ColumnLayout {
            spacing: 0
            MediaPlayer {
                id: spieler
                source: inhalt.adresse
                videoOutput: bildschirm
                audioOutput: AudioOutput {}
                onSourceChanged: play()
                Component.onCompleted: play()
            }
            VideoOutput {
                id: bildschirm
                Layout.fillWidth: true
                Layout.fillHeight: true
                TapHandler {
                    onTapped: spieler.playbackState === MediaPlayer.PlayingState ? spieler.pause() : spieler.play()
                }
            }
            Wiedergabe {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                spieler: spieler
            }
        }
    }

    Component {
        id: tonAnsicht
        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing
            MediaPlayer {
                id: spieler
                source: inhalt.adresse
                audioOutput: AudioOutput {}
                onSourceChanged: play()
                Component.onCompleted: play()
            }
            Item {
                Layout.fillHeight: true
            }
            Symbol {
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: Kirigami.Units.iconSizes.enormous
                implicitHeight: Kirigami.Units.iconSizes.enormous
                source: blick.daten[4] || ""
                fallback: blick.daten[5] || "audio-x-generic"
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideMiddle
                text: spieler.metaData.stringValue(MediaMetaData.Title) || blick.name
                // Der Titel kommt aus der Datei: als HTML lüde er Bilder nach
                textFormat: Text.PlainText
            }
            Item {
                Layout.fillHeight: true
            }
            Wiedergabe {
                Layout.fillWidth: true
                Layout.maximumWidth: Kirigami.Units.gridUnit * 30
                Layout.alignment: Qt.AlignHCenter
                Layout.margins: Kirigami.Units.largeSpacing
                spieler: spieler
            }
        }
    }

    Component {
        id: textAnsicht
        ColumnLayout {
            spacing: 0
            function rollen(taste) { rahmen.rollstelle(textRahmen.contentItem, taste) }
            QQC2.ScrollView {
                id: textRahmen
                Layout.fillWidth: true
                Layout.fillHeight: true
                QQC2.TextArea {
                    readOnly: true
                    // Der Fokus bleibt beim Blättern; markieren und kopieren geht trotzdem
                    activeFocusOnPress: false
                    selectByMouse: true
                    wrapMode: TextEdit.Wrap
                    leftPadding: Kirigami.Units.gridUnit
                    rightPadding: Kirigami.Units.gridUnit
                    topPadding: Kirigami.Units.largeSpacing
                    textFormat: blick.art === "markdown" ? TextEdit.MarkdownText : TextEdit.PlainText
                    font: blick.art === "markdown" || blick.art === "dokument" ? Kirigami.Theme.defaultFont : Kirigami.Theme.fixedWidthFont
                    // Erst mit seiner Breite: Schmal wie ein Zeichen gesetzt, hielten lange Zeilen alles auf
                    text: width > Kirigami.Units.gridUnit * 5 ? inhalt.inhalt : ""
                    background: null
                    // Quelltext und Einstellungsdateien farbig, passend zu Hell oder Dunkel. Das Färben meldet sich auch
                    // als Änderung des Texts, deshalb zählt nur, ob einer da ist.
                    readonly property bool voll: length > 0
                    readonly property bool dunkel: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
                    function faerben() {
                        if (voll && blick.art === "text")
                            inhalt.faerben(textDocument, blick.name, blick.mime, dunkel)
                    }
                    onVollChanged: Qt.callLater(faerben)
                    onDunkelChanged: Qt.callLater(faerben)
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                visible: inhalt.abgeschnitten
                horizontalAlignment: Text.AlignHCenter
                opacity: 0.7
                font: Kirigami.Theme.smallFont
                text: blick.art === "dokument" ? qsTr("Nur der Anfang des Textes. Ganz: mit Enter öffnen.")
                                               : qsTr("Nur der Anfang (512 KiB). Ganz: mit Enter öffnen.")
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                visible: inhalt.umbrochen && !inhalt.abgeschnitten
                horizontalAlignment: Text.AlignHCenter
                opacity: 0.7
                font: Kirigami.Theme.smallFont
                text: qsTr("Sehr lange Zeilen sind hier umbrochen.")
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                visible: blick.art === "dokument" && !inhalt.abgeschnitten
                horizontalAlignment: Text.AlignHCenter
                opacity: 0.7
                font: Kirigami.Theme.smallFont
                text: qsTr("Nur der Text, ohne Bilder und Gestaltung.")
            }
        }
    }

    // Excel, OpenDocument, CSV: Zeilen und Spalten, unten die Blätter
    Component {
        id: tabellenAnsicht
        ColumnLayout {
            id: tabelle
            function rollen(taste) { rahmen.rollstelle(zeilenListe, taste) }
            readonly property var daten: {
                try {
                    return JSON.parse(inhalt.inhalt)
                } catch (e) {
                    return { blaetter: [] }
                }
            }
            onDatenChanged: blatt = Math.max(0, daten.blaetter.findIndex(b => b.zeilen.length > 0))
            property int blatt: 0
            readonly property var gezeigt: daten.blaetter[blatt] || { zeilen: [], breiten: [] }
            readonly property real zeichen: masse.averageCharacterWidth
            readonly property real nummern: Math.ceil(zeichen * 5 + 2 * Kirigami.Units.smallSpacing)
            readonly property var breiten: gezeigt.breiten.map(b => Math.ceil(b * zeichen * 1.15 + 2 * Kirigami.Units.largeSpacing))
            spacing: 0

            FontMetrics {
                id: masse
                font: Kirigami.Theme.defaultFont
            }
            QQC2.ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                ListView {
                    id: zeilenListe
                    clip: true
                    model: tabelle.gezeigt.zeilen
                    contentWidth: Math.max(width, tabelle.nummern + tabelle.breiten.reduce((a, b) => a + b, 0))
                    flickableDirection: Flickable.AutoFlickIfNeeded
                    boundsBehavior: Flickable.StopAtBounds
                    reuseItems: true
                    delegate: Rectangle {
                        id: tabellenzeile
                        required property int index
                        required property var modelData
                        width: zeilenListe.contentWidth
                        height: Math.ceil(masse.height + 2 * Kirigami.Units.smallSpacing)
                        color: index % 2 ? Kirigami.Theme.alternateBackgroundColor : "transparent"
                        Row {
                            height: parent.height
                            QQC2.Label {
                                width: tabelle.nummern
                                height: parent.height
                                horizontalAlignment: Text.AlignRight
                                verticalAlignment: Text.AlignVCenter
                                rightPadding: Kirigami.Units.smallSpacing
                                opacity: 0.5
                                font: Kirigami.Theme.smallFont
                                text: tabellenzeile.index + 1
                            }
                            Repeater {
                                model: tabellenzeile.modelData
                                delegate: QQC2.Label {
                                    required property int index
                                    required property string modelData
                                    width: tabelle.breiten[index] || 0
                                    height: tabellenzeile.height
                                    leftPadding: Kirigami.Units.largeSpacing
                                    rightPadding: Kirigami.Units.largeSpacing
                                    verticalAlignment: Text.AlignVCenter
                                    // Zahlen und Beträge rechts, wie in der Tabellenkalkulation
                                    horizontalAlignment: /^-?[\d.,]+( [%€])?$/.test(modelData) ? Text.AlignRight : Text.AlignLeft
                                    textFormat: Text.PlainText
                                    elide: Text.ElideRight
                                    text: modelData
                                }
                            }
                        }
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                visible: tabelle.daten.blaetter.length > 1 || inhalt.abgeschnitten
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: tabelle.daten.blaetter.length > 1 ? tabelle.daten.blaetter : []
                    delegate: Symbolknopf {
                        required property int index
                        required property var modelData
                        beschriftung: modelData.name
                        mitText: true
                        checked: index === tabelle.blatt
                        focusPolicy: Qt.NoFocus
                        Layout.maximumWidth: Kirigami.Units.gridUnit * 10
                        onClicked: tabelle.blatt = index
                    }
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignRight
                    opacity: 0.7
                    font: Kirigami.Theme.smallFont
                    elide: Text.ElideRight
                    text: inhalt.abgeschnitten ? qsTr("Nur der Anfang. Ganz: mit Enter öffnen.") : ""
                }
            }
        }
    }

    Component {
        id: eckdatenAnsicht
        Item {
            ColumnLayout {
                anchors.centerIn: parent
                width: Math.min(parent.width - 2 * Kirigami.Units.gridUnit, Kirigami.Units.gridUnit * 30)
                spacing: Kirigami.Units.smallSpacing
                Symbol {
                    Layout.alignment: Qt.AlignHCenter
                    implicitWidth: Kirigami.Units.iconSizes.enormous
                    implicitHeight: Kirigami.Units.iconSizes.enormous
                    source: blick.daten[4] || ""
                    fallback: blick.daten[5] || "unknown"
                }
                Kirigami.Heading {
                    Layout.fillWidth: true
                    level: 3
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: blick.name
                    textFormat: Text.PlainText
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    opacity: 0.7
                    text: {
                        const teile = [blick.daten[6] || ""]
                        if (blick.istOrdner && inhalt.anzahl >= 0)
                            teile.push(qsTr("1 Element|%Ln Elemente", "", inhalt.anzahl))
                        else if (!blick.istOrdner)
                            teile.push(Qt.locale().formattedDataSize(blick.groesse, 1))
                        if (blick.geaendert > 0)
                            teile.push(Qt.locale().toString(new Date(blick.geaendert), Locale.ShortFormat))
                        return teile.filter(t => t.length > 0).join(" · ")
                    }
                }
                // Warum es nichts zu sehen gibt (Archiv mit Passwort)
                QQC2.Label {
                    visible: text !== ""
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.largeSpacing
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: inhalt.hinweis
                }
            }
        }
    }
}
