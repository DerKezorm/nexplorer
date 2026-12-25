// Aufräumen (Extras › Aufräumen, Strg+Alt+A): hilft, Platz zu schaffen. Durchsucht im Hintergrund den Persönlichen
// Ordner und selbst gewählte Ordner (src/aufraeumen.rs) und zeigt links die Rubriken: Überblick, größte Dateien, lange
// nicht Benutztes, Erzeugbares, Duplikate (auf Wunsch) und alte Downloads. Was ausgewählt ist, wirft das Hauptfenster in
// den Papierkorb (Rückgängig wie überall); Leertaste zeigt die Schnellansicht, „Im Ordner zeigen“ deckt es auf.
// Systemdateien, Versteckte, Programmordner und Netzlaufwerke schaut es gar nicht erst an (erklärt unter „Was wird nicht
// angeschaut?“).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    property string heim: ""
    // Wo die selbst gewählten Ordner bleiben (Einstellungen.aufraeumenOrte)
    property var einstellungen: null
    readonly property var extraOrte: einstellungen ? (einstellungen.aufraeumenOrte || []) : []

    // Im Hauptfenster: eine Datei ausgewählt in ihrem Ordner zeigen, etwas öffnen, in den Papierkorb, Strg+Z
    signal zeigen(string pfad)
    signal oeffnen(string pfad, bool ordner)
    signal wegwerfen(var pfade)
    // Nimmt genau diesen Schritt aus dem Verlauf zurück, nicht einfach den letzten
    signal rueckgaengig(int nummer)

    readonly property var daten: aufraeumen.ergebnis ? JSON.parse(aufraeumen.ergebnis) : null
    readonly property var gruppen: aufraeumen.duplikate ? JSON.parse(aufraeumen.duplikate) : null
    readonly property var korb: aufraeumen.korb ? JSON.parse(aufraeumen.korb) : null

    // Hier in den Papierkorb gelegt: Pfad → true; je Wurf die Pfade (für Rückgängig)
    property var weg: ({})
    property var wuerfe: []
    // Ausgewählt: Pfad → Bytes (über alle Rubriken; dieselbe Datei ist überall dieselbe)
    property var gewaehlt: ({})
    // Zählt bei jeder Änderung von `gewaehlt` hoch, `wegStand` bei jeder von `weg`, damit Bindungen neu rechnen. Getrennt,
    // damit ein Häkchen die Listen nicht neu aufbaut (sie sprängen sonst nach oben).
    property int stand: 0
    property int wegStand: 0
    // Duplikate: welche Datei je Gruppe bleibt (0 neueste, 1 älteste, 2 kürzester Pfad)
    property int behaltenRegel: 0
    // Lange nicht benutzt: welche Schwelle (Stelle in daten.schwellen)
    property int schwelle: 1
    property string meldung: ""
    property bool meldungMitRueckgaengig: false

    readonly property var rubriken: [
        { name: qsTr("Überblick"), symbol: "chart-pie" },
        { name: qsTr("Größte Dateien"), symbol: "file" },
        { name: qsTr("Lange nicht benutzt"), symbol: "hourglass" },
        { name: qsTr("Erzeugbares"), symbol: "package" },
        { name: qsTr("Duplikate"), symbol: "copy" },
        { name: qsTr("Alte Downloads"), symbol: "download" }
    ]
    readonly property var artNamen: [qsTr("Bilder"), qsTr("Videos"), qsTr("Musik"), qsTr("Dokumente"), qsTr("Archive"),
        qsTr("Code"), qsTr("Andere")]
    readonly property var artFarben: ["#e5a50a", "#e5484d", "#9b5de5", "#3e8ed0", "#a1785c", "#12a594",
                                      Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.35))]
    readonly property var schwellenNamen: [qsTr("Seit einem halben Jahr"), qsTr("Seit einem Jahr"),
        qsTr("Seit zwei Jahren")]
    readonly property var schwellenKurz: [qsTr("seit einem halben Jahr"), qsTr("seit einem Jahr"),
        qsTr("seit zwei Jahren")]
    readonly property var behaltenNamen: [qsTr("Neueste behalten"), qsTr("Älteste behalten"),
        qsTr("Kürzesten Pfad behalten")]

    width: Kirigami.Units.gridUnit * 54
    height: Kirigami.Units.gridUnit * 40
    minimumWidth: Kirigami.Units.gridUnit * 36
    minimumHeight: Kirigami.Units.gridUnit * 24
    color: Kirigami.Theme.backgroundColor
    title: qsTr("Aufräumen")

    // ---- Kleine Helfer ----
    function name(p) {
        return p ? (p.split("/").pop() || "/") : ""
    }
    function kurz(p) {
        return heim && (p === heim || p.startsWith(heim + "/")) ? "~" + p.slice(heim.length) : p
    }
    function ordnerVon(p) {
        return kurz(p.slice(0, p.lastIndexOf("/")) || "/")
    }
    function groesse(b) {
        return Qt.locale().formattedDataSize(b, 1)
    }
    function dateienText(n) {
        return qsTr("1 Datei|%Ln Dateien", "", n)
    }
    function uebergangen(n) {
        return qsTr("Diesmal 1 übergangen.|Diesmal %Ln übergangen.", "", n)
    }
    function wann(ms) {
        if (!ms || ms <= 0)
            return qsTr("unbekannt")
        const tage = Math.floor((Date.now() - ms) / 86400000)
        if (tage < 1)
            return qsTr("heute")
        if (tage < 2)
            return qsTr("gestern")
        if (tage < 31)
            return qsTr("vor 1 Tag|vor %Ln Tagen", "", tage)
        const monate = Math.floor(tage / 30.44)
        if (monate < 24)
            return qsTr("vor einem Monat|vor %Ln Monaten", "", monate)
        return qsTr("vor einem Jahr|vor %Ln Jahren", "", Math.floor(tage / 365.25))
    }
    function oeffnenPfad(p) {
        fenster.oeffnen(p, aufraeumen.vorschauDaten(p)[7] === "1")
    }
    function datum(ms) {
        return ms > 0 ? new Date(ms).toLocaleString(Qt.locale(), Locale.ShortFormat) : ""
    }

    // ---- Durchsuchen ----
    function starten() {
        meldung = ""
        weg = ({})
        wuerfe = []
        gewaehlt = ({})
        stand++
        wegStand++
        aufraeumen.starten(JSON.stringify(extraOrte))
    }
    function aufraeumenZeigen() {
        show()
        raise()
        requestActivate()
        if (!aufraeumen.laeuft && !daten)
            starten()
    }
    function ortDazu(pfad) {
        if (!einstellungen || !pfad || extraOrte.indexOf(pfad) >= 0 || pfad === heim)
            return
        einstellungen.aufraeumenOrte = extraOrte.concat([pfad])
        starten()
    }
    function ortWeg(pfad) {
        if (!einstellungen)
            return
        einstellungen.aufraeumenOrte = extraOrte.filter(o => o !== pfad)
        starten()
    }

    // ---- Auswahl ----
    function istGewaehlt(pfad) {
        return gewaehlt[pfad] !== undefined
    }
    function waehlen(pfad, bytes, an) {
        if (an)
            gewaehlt[pfad] = bytes
        else
            delete gewaehlt[pfad]
        stand++
    }
    function alleWaehlen(zeilen, an) {
        for (const z of zeilen) {
            if (an)
                gewaehlt[z.pfad] = z.bytes
            else
                delete gewaehlt[z.pfad]
        }
        stand++
    }
    // Was auf der gezeigten Rubrik steht (Pfad → true): nur dort wirkt die Auswahl, damit nie etwas von einer anderen
    // Seite mitgeht (etwa vorausgewählte Duplikate)
    readonly property var hier: {
        wegStand
        const d = daten
        const aus = {}
        if (!d)
            return aus
        let pfade = []
        switch (seiten.currentIndex) {
        case 1: pfade = d.groesste.liste.map(z => z[0]); break
        case 2: pfade = d.unbenutzt[schwelle].liste.map(z => z[0]); break
        case 3: pfade = d.erzeugbar.map(z => z[0]); break
        case 4: for (const g of gruppen || []) pfade = pfade.concat(g.dateien.map(z => z[0])); break
        case 5: pfade = d.downloads.liste.map(z => z[0]); break
        }
        for (const p of pfade)
            aus[p] = true
        return aus
    }
    readonly property var auswahl: {
        stand
        return Object.keys(gewaehlt).filter(p => !weg[p] && hier[p])
    }
    readonly property real auswahlBytes: {
        let s = 0
        for (const p of auswahl)
            s += gewaehlt[p]
        return s
    }

    // Duplikate: die Vorauswahl nimmt aus jeder Gruppe alle außer der, die nach der Regel bleibt
    function vorauswaehlen() {
        if (!gruppen)
            return
        for (const g of gruppen) {
            const behalten = g.behalten[behaltenRegel]
            for (let i = 0; i < g.dateien.length; i++) {
                if (i === behalten)
                    delete gewaehlt[g.dateien[i][0]]
                else
                    gewaehlt[g.dateien[i][0]] = g.bytes
            }
        }
        stand++
    }
    onGruppenChanged: vorauswaehlen()
    onBehaltenRegelChanged: vorauswaehlen()

    // ---- Wegwerfen ----
    // `groessen` (Pfad → Bytes) für Pfade, die nicht ausgewählt sind (aus dem Menü einer Zeile)
    function wegwerfenAuswahl(pfade, groessen) {
        pfade = (pfade || auswahl).filter(p => !weg[p])
        if (pfade.length === 0)
            return
        // Nie alle Kopien einer Datei: von jeder Gruppe muss eine bleiben
        let ausgelassen = ""
        if (gruppen) {
            const raus = {}
            for (const p of pfade)
                raus[p] = true
            // Hat sich seit der Suche etwas geändert, ist nicht mehr sicher, dass eine bleibt: solche Gruppen auslassen
            const betroffen = gruppen.filter(g => g.dateien.some(d => raus[d[0]]))
            const offen = g => g.dateien.filter(d => !weg[d[0]])
            const pruefen = []
            for (const g of betroffen)
                for (const d of offen(g))
                    pruefen.push([d[0], g.bytes, d[1]])
            const anders = new Set(JSON.parse(aufraeumen.veraendert(JSON.stringify(pruefen))))
            const lassen = betroffen.filter(g => offen(g).some(d => anders.has(d[0])))
            if (lassen.length > 0) {
                const bleibt = new Set()
                lassen.forEach(g => g.dateien.forEach(d => bleibt.add(d[0])))
                pfade = pfade.filter(p => !bleibt.has(p))
                bleibt.forEach(p => delete raus[p])
                ausgelassen = qsTr("1 Gruppe Duplikate blieb, weil sich seit der Suche etwas geändert hat. Durchsuche sie neu.|"
                                   + "%Ln Gruppen Duplikate blieben, weil sich seit der Suche etwas geändert hat. "
                                   + "Durchsuche sie neu.", "", lassen.length)
                if (pfade.length === 0) {
                    meldung = ausgelassen
                    meldungMitRueckgaengig = false
                    return
                }
            }
            for (const g of gruppen) {
                const da = g.dateien.filter(d => !weg[d[0]])
                if (da.length > 1 && da.every(d => raus[d[0]])) {
                    meldung = qsTr("Von „%1“ bliebe keine Kopie übrig. Wähle bei den Duplikaten eine zum Behalten ab.")
                        .arg(name(da[0][0]))
                    meldungMitRueckgaengig = false
                    seiten.currentIndex = 4
                    return
                }
            }
        }
        let bytes = 0
        for (const p of pfade) {
            bytes += gewaehlt[p] !== undefined ? gewaehlt[p] : groessen && groessen[p] ? groessen[p] : 0
            weg[p] = true
            delete gewaehlt[p]
        }
        wuerfe = wuerfe.concat([pfade])
        stand++
        wegStand++
        fenster.wegwerfen(pfade)
        const n = pfade.length
        const was = n === 1
            ? (bytes > 0 ? qsTr("„%2“ (%1) in den Papierkorb gelegt.").arg(groesse(bytes)).arg(name(pfade[0]))
                         : qsTr("„%1“ in den Papierkorb gelegt.").arg(name(pfade[0])))
            : bytes > 0 ? qsTr("1 Element (%1) in den Papierkorb gelegt.|"
                               + "%Ln Elemente (%1) in den Papierkorb gelegt.", "", n).arg(groesse(bytes))
                        : qsTr("1 Element in den Papierkorb gelegt.|%Ln Elemente in den Papierkorb gelegt.", "", n)
        meldung = was + " " + qsTr("Frei wird der Platz, wenn der Papierkorb geleert ist.")
            + (ausgelassen ? " " + ausgelassen : "")
        meldungMitRueckgaengig = true
        korbNachher.restart()
    }
    function zuruecknehmen() {
        if (wuerfe.length === 0)
            return
        const letzter = wuerfe[wuerfe.length - 1]
        const nummer = Auftragsliste.wurfNummer(letzter)
        if (nummer <= 0 && Auftragsliste.aktiv > 0) {
            meldung = qsTr("Das Wegwerfen läuft noch. Versuche es gleich noch einmal.")
            return
        }
        const n = letzter.length, erster = name(letzter[0])
        wuerfe = wuerfe.slice(0, -1)
        meldungMitRueckgaengig = false
        // Nicht mehr im Verlauf und nicht am alten Ort: Es bleibt weg
        if (nummer === 0) {
            meldung = (n === 1 ? qsTr("„%1“: nicht mehr im Verlauf.").arg(erster)
                               : qsTr("1 Element: nicht mehr im Verlauf.|%Ln Elemente: nicht mehr im Verlauf.", "", n))
                + " " + qsTr("Was noch im Papierkorb liegt, lässt sich dort zurücklegen.")
            return
        }
        for (const p of letzter)
            delete weg[p]
        stand++
        wegStand++
        if (nummer > 0) {
            fenster.rueckgaengig(nummer)
            meldung = n === 1 ? qsTr("„%1“ wird zurückgelegt.").arg(erster)
                              : qsTr("1 Element wird zurückgelegt.|%Ln Elemente werden zurückgelegt.", "", n)
        } else {
            meldung = n === 1 ? qsTr("„%1“: schon an anderer Stelle zurückgelegt.").arg(erster)
                              : qsTr("1 Element: schon an anderer Stelle zurückgelegt.|"
                                     + "%Ln Elemente: schon an anderer Stelle zurückgelegt.", "", n)
        }
        korbNachher.restart()
    }
    Timer {
        id: korbNachher
        interval: 1500
        onTriggered: aufraeumen.korbMessen()
    }

    // ---- Schnellansicht: dieselbe wie im Hauptfenster, mit einer Liste von Pfaden statt eines Ordners ----
    QtObject {
        id: blickModell
        signal ordnerChanged()
        function vorschauDaten(z) {
            return z >= 0 && z < blickliste.pfade.length ? aufraeumen.vorschauDaten(blickliste.pfade[z]) : []
        }
        function aktivieren(z) {
            if (z >= 0 && z < blickliste.pfade.length)
                fenster.oeffnenPfad(blickliste.pfade[z])
        }
    }
    QtObject {
        id: blickAnsicht
        readonly property int count: blickliste.pfade.length
        function forceActiveFocus() {
            if (blickliste.ziel)
                blickliste.ziel.forceActiveFocus()
        }
    }
    Item {
        id: blickliste
        property var pfade: []
        // Die Liste, aus der es kam (deren Zeile wandert mit)
        property var ziel: null
        readonly property QtObject modell: blickModell
        readonly property QtObject ansicht: blickAnsicht
        function gehe(n) {
            if (ziel && ziel.currentIndex !== undefined)
                ziel.currentIndex = n
        }
    }
    Loader {
        id: blickLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Schnellansicht {
                liste: blickliste
            }
        }
    }
    function ansehen(pfade, i, ziel) {
        if (i < 0 || i >= pfade.length)
            return
        blickliste.pfade = pfade
        blickliste.ziel = ziel
        blickLader.active = true
        blickLader.item.umschalten(i)
    }

    Aufraeumen {
        id: aufraeumen
    }
    onClosing: aufraeumen.abbrechen()

    QD.FolderDialog {
        id: ordnerwahl
        title: qsTr("Ordner zum Durchsuchen")
        currentFolder: "file://" + fenster.heim
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            fenster.ortDazu(p)
        }
    }

    Shortcut {
        sequences: [StandardKey.Close]
        onActivated: fenster.close()
    }
    Shortcut {
        sequences: ["Escape"]
        onActivated: {
            // Erst die Schnellansicht davor
            if (blickLader.item && blickLader.item.opened)
                blickLader.item.close()
            else if (aufraeumen.laeuft)
                aufraeumen.abbrechen()
            else
                fenster.close()
        }
    }
    Shortcut {
        sequences: [StandardKey.Refresh]
        enabled: !aufraeumen.laeuft
        onActivated: fenster.starten()
    }
    Shortcut {
        sequences: [StandardKey.Undo]
        enabled: fenster.wuerfe.length > 0
        onActivated: fenster.zuruecknehmen()
    }

    header: QQC2.ToolBar {
        RowLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.smallSpacing
            Symbol {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
                source: "image://symbol/house"
            }
            QQC2.Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: fenster.extraOrte.length === 0 ? qsTr("Persönlicher Ordner")
                    : qsTr("Persönlicher Ordner und %1").arg(fenster.extraOrte.map(o => fenster.kurz(o)).join(", "))
                font.weight: Font.DemiBold
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/folder-plus"
                beschriftung: qsTr("Ordner dazunehmen …")
                enabled: !aufraeumen.laeuft
                onClicked: ordnerwahl.open()
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/circle-question-mark"
                beschriftung: qsTr("Was wird nicht angeschaut?")
                onClicked: erklaerung.open()
            }
            Symbolknopf {
                icon.source: "image://symbol/refresh-cw"
                beschriftung: qsTr("Neu durchsuchen")
                kuerzel: "F5"
                enabled: !aufraeumen.laeuft
                onClicked: fenster.starten()
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ---- Rubriken ----
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 14
            color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.045))

            ListView {
                id: wahl
                anchors.fill: parent
                anchors.topMargin: Kirigami.Units.largeSpacing
                model: fenster.rubriken
                // Mit der Tastatur: Tab hierher, dann Hoch und Runter
                activeFocusOnTab: true
                Keys.onUpPressed: seiten.currentIndex = Math.max(0, seiten.currentIndex - 1)
                Keys.onDownPressed: seiten.currentIndex = Math.min(count - 1, seiten.currentIndex + 1)
                currentIndex: seiten.currentIndex
                interactive: false
                delegate: QQC2.ItemDelegate {
                    id: rubrik
                    focusPolicy: Qt.NoFocus
                    required property var modelData
                    required property int index
                    // Wie viel sich darin holen lässt
                    readonly property real menge: {
                        fenster.wegStand
                        const d = fenster.daten
                        if (!d)
                            return -1
                        switch (index) {
                        case 1: return fenster.summe(fenster.dateiZeilen(d.groesste.liste))
                        case 2: return fenster.summe(fenster.dateiZeilen(d.unbenutzt[fenster.schwelle].liste))
                        case 3: return fenster.summe(fenster.erzeugbarZeilen())
                        case 4: return fenster.gruppen ? fenster.dupFrei() : -1
                        case 5: return fenster.summe(fenster.dateiZeilen(d.downloads.liste))
                        }
                        return -1
                    }
                    width: ListView.view.width
                    leftInset: Kirigami.Units.largeSpacing
                    rightInset: Kirigami.Units.largeSpacing
                    topInset: 1
                    bottomInset: 1
                    leftPadding: leftInset + Kirigami.Units.largeSpacing
                    rightPadding: rightInset + Kirigami.Units.largeSpacing
                    topPadding: Kirigami.Units.smallSpacing + 2
                    bottomPadding: Kirigami.Units.smallSpacing + 2
                    onClicked: seiten.currentIndex = index
                    background: Rectangle {
                        radius: Kirigami.Units.cornerRadius * 2
                        color: rubrik.ListView.isCurrentItem ? Qt.alpha(Kirigami.Theme.highlightColor, 0.32)
                             : Qt.alpha(Kirigami.Theme.textColor, rubrik.hovered ? 0.06 : 0)
                        border.width: wahl.activeFocus && rubrik.ListView.isCurrentItem ? 2 : 0
                        border.color: Kirigami.Theme.highlightColor
                    }
                    contentItem: RowLayout {
                        spacing: Kirigami.Units.smallSpacing * 2
                        Symbol {
                            source: "image://symbol/" + rubrik.modelData.symbol
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: rubrik.modelData.name
                            elide: Text.ElideRight
                        }
                        QQC2.Label {
                            visible: rubrik.menge >= 0 && !aufraeumen.laeuft
                            text: fenster.groesse(rubrik.menge)
                            opacity: 0.7
                            font.features: { "tnum": 1 }
                        }
                    }
                }
            }
        }
        Kirigami.Separator {
            Layout.fillHeight: true
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            // Meldung nach dem Wegwerfen, mit Rückgängig
            Rectangle {
                Layout.fillWidth: true
                visible: fenster.meldung !== ""
                implicitHeight: meldungsZeile.implicitHeight + 2 * Kirigami.Units.smallSpacing
                color: Qt.alpha(fenster.meldungMitRueckgaengig ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.neutralTextColor, 0.12)
                RowLayout {
                    id: meldungsZeile
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.largeSpacing
                    anchors.rightMargin: Kirigami.Units.smallSpacing
                    spacing: Kirigami.Units.smallSpacing
                    Symbol {
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: fenster.meldungMitRueckgaengig ? "image://symbol/trash-2" : "image://symbol/info"
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: fenster.meldung
                        wrapMode: Text.WordWrap
                    }
                    Symbolknopf {
                        visible: fenster.meldungMitRueckgaengig && fenster.wuerfe.length > 0
                        mitText: true
                        icon.source: "image://symbol/undo-2"
                        beschriftung: qsTr("Rückgängig")
                        kuerzel: "Strg+Z"
                        onClicked: fenster.zuruecknehmen()
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/x"
                        beschriftung: qsTr("Ausblenden")
                        onClicked: fenster.meldung = ""
                    }
                }
            }

            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true

                // Läuft noch
                ColumnLayout {
                    anchors.centerIn: parent
                    width: Math.min(parent.width - Kirigami.Units.gridUnit * 4, Kirigami.Units.gridUnit * 26)
                    visible: aufraeumen.laeuft
                    spacing: Kirigami.Units.largeSpacing
                    QQC2.BusyIndicator {
                        Layout.alignment: Qt.AlignHCenter
                        running: aufraeumen.laeuft
                    }
                    QQC2.Label {
                        Layout.alignment: Qt.AlignHCenter
                        text: aufraeumen.dateien > 0
                            ? qsTr("%1, %2 …").arg(fenster.dateienText(aufraeumen.dateien))
                                .arg(fenster.groesse(aufraeumen.bytes))
                            : qsTr("Durchsuche …")
                        font.features: { "tnum": 1 }
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        textFormat: Text.PlainText
                        text: fenster.kurz(aufraeumen.ort)
                        elide: Text.ElideMiddle
                        opacity: 0.7
                    }
                    Symbolknopf {
                        Layout.alignment: Qt.AlignHCenter
                        mitText: true
                        icon.source: "image://symbol/x"
                        beschriftung: qsTr("Abbrechen")
                        kuerzel: "Esc"
                        onClicked: aufraeumen.abbrechen()
                    }
                }

                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 4
                    visible: !aufraeumen.laeuft && aufraeumen.fehler !== ""
                    icon.source: "image://symbol/circle-alert"
                    text: qsTr("Nicht durchsucht")
                    explanation: Darstellung.klartext(aufraeumen.fehler)
                }

                StackLayout {
                    id: seiten
                    anchors.fill: parent
                    visible: !aufraeumen.laeuft && fenster.daten !== null

                    Ueberblick {}

                    // ---- Größte Dateien ----
                    Rubrik {
                        titel: qsTr("Größte Dateien")
                        erklaerung: qsTr("Die größte Datei.|Die %Ln größten Dateien.", "",
                            fenster.daten ? fenster.daten.groesste.liste.length : 0)
                            + " " + qsTr("Erzeugbares, Programmordner und Versteckte stehen nicht hier.")
                        Trefferliste {
                            id: groessteListe
                            zeilen: fenster.daten ? fenster.dateiZeilen(fenster.daten.groesste.liste) : []
                            zeitTitel: qsTr("Geändert")
                        }
                    }

                    // ---- Lange nicht benutzt ----
                    Rubrik {
                        titel: qsTr("Lange nicht benutzt")
                        erklaerung: qsTr("Weder geöffnet noch geändert, und auch nicht unter „Zuletzt verwendet“. Ob "
                            + "eine Datei geöffnet wurde, merkt Linux nicht immer (die Zugriffszeit wird meist nur "
                            + "selten nachgeführt): die Liste ist ein Hinweis, keine Gewissheit.")
                        Segmente {
                            Layout.leftMargin: Kirigami.Units.gridUnit
                            Layout.rightMargin: Kirigami.Units.gridUnit
                            Layout.bottomMargin: Kirigami.Units.smallSpacing
                            namen: fenster.schwellenNamen
                            currentIndex: fenster.schwelle
                            onCurrentIndexChanged: fenster.schwelle = currentIndex
                        }
                        Trefferliste {
                            zeilen: fenster.daten ? fenster.dateiZeilen(fenster.daten.unbenutzt[fenster.schwelle].liste, true) : []
                            zeitTitel: qsTr("Zuletzt benutzt")
                            gesamt: fenster.daten ? fenster.daten.unbenutzt[fenster.schwelle] : null
                        }
                    }

                    // ---- Erzeugbares ----
                    Rubrik {
                        titel: qsTr("Erzeugbares")
                        erklaerung: qsTr("Ordner, die Werkzeuge selbst anlegen und bei Bedarf wieder erzeugen: "
                            + "Pakete, Build-Ordner, Zwischenspeicher. Sie gehen als Ganzes in den Papierkorb.")
                        Trefferliste {
                            zeilen: fenster.erzeugbarZeilen()
                            zeitTitel: qsTr("Zuletzt geändert")
                            ordner: true
                        }
                    }

                    // ---- Duplikate ----
                    Duplikatseite {}

                    // ---- Alte Downloads ----
                    Rubrik {
                        titel: qsTr("Alte Downloads")
                        erklaerung: qsTr("Im Download-Ordner und seit 1 Tag weder geöffnet noch geändert.|"
                            + "Im Download-Ordner und seit %Ln Tagen weder geöffnet noch geändert.", "",
                            fenster.daten ? fenster.daten.downloadsTage : 90)
                        Trefferliste {
                            zeilen: fenster.daten ? fenster.dateiZeilen(fenster.daten.downloads.liste, true) : []
                            zeitTitel: qsTr("Zuletzt benutzt")
                            gesamt: fenster.daten ? fenster.daten.downloads : null
                        }
                    }
                }
            }

            // ---- Auswahl und Aktionen ----
            Kirigami.Separator {
                Layout.fillWidth: true
                visible: fuss.visible
            }
            RowLayout {
                id: fuss
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                Layout.leftMargin: Kirigami.Units.largeSpacing
                visible: !aufraeumen.laeuft && fenster.daten !== null && seiten.currentIndex > 0
                spacing: Kirigami.Units.smallSpacing
                QQC2.Label {
                    Layout.fillWidth: true
                    text: fenster.auswahl.length === 0 ? qsTr("Nichts ausgewählt")
                        : qsTr("1 ausgewählt|%Ln ausgewählt", "", fenster.auswahl.length)
                          + " · " + fenster.groesse(fenster.auswahlBytes)
                    opacity: fenster.auswahl.length ? 1 : 0.6
                    font.features: { "tnum": 1 }
                    elide: Text.ElideRight
                }
                Symbolknopf {
                    mitText: true
                    visible: fenster.auswahl.length > 0
                    icon.source: "image://symbol/x"
                    beschriftung: qsTr("Auswahl aufheben")
                    onClicked: {
                        for (const p of fenster.auswahl)
                            delete fenster.gewaehlt[p]
                        fenster.stand++
                    }
                }
                Symbolknopf {
                    mitText: true
                    icon.source: "image://symbol/trash-2"
                    beschriftung: qsTr("In den Papierkorb")
                    kuerzel: "Entf"
                    enabled: fenster.auswahl.length > 0
                    onClicked: fenster.wegwerfenAuswahl()
                }
            }
        }
    }

    // ---- Zeilen für die Listen ----
    // Dateien: [pfad, bytes, geändert, benutzt] → {pfad, bytes, zeit}; was hier weggeworfen ist, fehlt
    function dateiZeilen(liste, benutzt) {
        wegStand
        return liste.filter(d => !weg[d[0]]).map(d => ({ pfad: d[0], bytes: d[1], zeit: benutzt ? d[3] : d[2] }))
    }
    function erzeugbarZeilen() {
        wegStand
        if (!daten)
            return []
        return daten.erzeugbar.filter(f => !weg[f[0]]).map(f => ({
            pfad: f[0], bytes: f[4], zeit: f[6], art: f[2], hinweis: f[3], dateien: f[5]
        }))
    }
    function summe(zeilen) {
        let s = 0
        for (const z of zeilen)
            s += z.bytes
        return s
    }
    // Was die Duplikate frei machen könnten (alle Kopien außer einer)
    function dupFrei() {
        wegStand
        let s = 0
        for (const g of gruppen || []) {
            const n = g.dateien.filter(d => !weg[d[0]]).length
            if (n > 1)
                s += g.bytes * (n - 1)
        }
        return s
    }

    // ---- Seiten ----

    // Überschrift, Erklärung, darunter der Inhalt (meist eine Trefferliste)
    component Rubrik: ColumnLayout {
        property string titel
        property string erklaerung
        default property alias inhalt: platz.data
        spacing: 0
        Kirigami.Heading {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            Layout.topMargin: Kirigami.Units.largeSpacing
            level: 2
            text: parent.titel
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            text: parent.erklaerung
            wrapMode: Text.WordWrap
            opacity: 0.7
        }
        ColumnLayout {
            id: platz
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
        }
    }

    // Eine sortierbare Liste mit Häkchen; Leertaste Schnellansicht, Eingabe öffnet, Entf wirft weg
    component Trefferliste: ColumnLayout {
        id: treffer
        property var zeilen: []
        property string zeitTitel: qsTr("Geändert")
        // Ordner (Erzeugbares): Art und Hinweis statt Ort
        property bool ordner: false
        // {bytes, dateien} aller, die dazugehören (die Liste zeigt nur die größten)
        property var gesamt: null
        // 0 Name, 1 Ort, 2 Zeit, 3 Größe
        property int spalte: 3
        property bool absteigend: true
        readonly property var sichtbar: {
            const z = zeilen.slice()
            const wert = [r => fenster.name(r.pfad).toLowerCase(), r => r.pfad.toLowerCase(), r => r.zeit, r => r.bytes][spalte]
            z.sort((a, b) => {
                const x = wert(a), y = wert(b)
                const v = x < y ? -1 : x > y ? 1 : 0
                return absteigend ? -v : v
            })
            return z
        }
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: 0

        function sortieren(s) {
            if (spalte === s)
                absteigend = !absteigend
            else {
                spalte = s
                absteigend = s >= 2
            }
        }
        function aktuelle() {
            return liste.currentIndex >= 0 && liste.currentIndex < sichtbar.length ? sichtbar[liste.currentIndex] : null
        }
        function ansehen() {
            fenster.ansehen(sichtbar.map(z => z.pfad), liste.currentIndex, liste)
        }

        // Kopf
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit - Kirigami.Units.smallSpacing
            Layout.rightMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.smallSpacing
            QQC2.CheckBox {
                readonly property int an: {
                    fenster.stand
                    return treffer.sichtbar.filter(z => fenster.istGewaehlt(z.pfad)).length
                }
                enabled: treffer.sichtbar.length > 0
                tristate: true
                checkState: an === 0 ? Qt.Unchecked : an === treffer.sichtbar.length ? Qt.Checked : Qt.PartiallyChecked
                nextCheckState: () => an === treffer.sichtbar.length ? Qt.Unchecked : Qt.Checked
                onClicked: fenster.alleWaehlen(treffer.sichtbar, checkState === Qt.Checked)
                QQC2.ToolTip.text: qsTr("Alle auswählen")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            }
            Item { implicitWidth: Kirigami.Units.iconSizes.smallMedium }
            Kopf { text: qsTr("Name"); nummer: 0; liste: treffer }
            QQC2.Label { text: "·"; opacity: 0.7 }
            Kopf { text: qsTr("Ort"); nummer: 1; liste: treffer }
            Item { Layout.fillWidth: true }
            Kopf { text: treffer.zeitTitel; nummer: 2; liste: treffer; Layout.preferredWidth: Kirigami.Units.gridUnit * 8 }
            Kopf {
                text: qsTr("Größe"); nummer: 3; liste: treffer
                Layout.preferredWidth: Kirigami.Units.gridUnit * 5
                horizontalAlignment: Text.AlignRight
            }
        }
        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
        }

        ListView {
            id: liste
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: treffer.sichtbar
            currentIndex: -1
            keyNavigationEnabled: true
            boundsBehavior: Flickable.StopAtBounds
            QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
            highlightMoveDuration: 0

            Keys.onPressed: ereignis => {
                const z = treffer.aktuelle()
                if (ereignis.key === Qt.Key_Space && z) {
                    treffer.ansehen()
                } else if ((ereignis.key === Qt.Key_Return || ereignis.key === Qt.Key_Enter) && z) {
                    fenster.oeffnenPfad(z.pfad)
                } else if (ereignis.key === Qt.Key_Delete) {
                    if (fenster.auswahl.length)
                        fenster.wegwerfenAuswahl()
                    else if (z)
                        fenster.wegwerfenAuswahl([z.pfad], { [z.pfad]: z.bytes })
                } else if (ereignis.key === Qt.Key_Insert && z) {
                    fenster.waehlen(z.pfad, z.bytes, !fenster.istGewaehlt(z.pfad))
                    liste.incrementCurrentIndex()
                } else {
                    return
                }
                ereignis.accepted = true
            }

            delegate: QQC2.ItemDelegate {
                id: zeile
                required property var modelData
                required property int index
                readonly property bool an: { fenster.stand; return fenster.istGewaehlt(modelData.pfad) }
                // Symbol und Art aus dem Mime-Typ, erst wenn die Zeile zu sehen ist
                readonly property var info: aufraeumen.vorschauDaten(modelData.pfad)
                width: ListView.view.width
                leftPadding: Kirigami.Units.gridUnit - Kirigami.Units.smallSpacing
                rightPadding: Kirigami.Units.gridUnit
                topPadding: Kirigami.Units.smallSpacing
                bottomPadding: Kirigami.Units.smallSpacing
                onClicked: {
                    liste.currentIndex = index
                    liste.forceActiveFocus()
                }
                onDoubleClicked: {
                    liste.currentIndex = index
                    treffer.ansehen()
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    onTapped: {
                        liste.currentIndex = zeile.index
                        zeilenMenue.zeile = zeile.modelData
                        zeilenMenue.liste = treffer
                        zeilenMenue.popup()
                    }
                }
                background: Rectangle {
                    x: Kirigami.Units.smallSpacing
                    width: parent.width - 2 * x
                    radius: Kirigami.Units.cornerRadius
                    color: zeile.ListView.isCurrentItem && liste.activeFocus ? Qt.alpha(Kirigami.Theme.highlightColor, 0.3)
                         : Qt.alpha(Kirigami.Theme.textColor, zeile.hovered ? 0.05 : 0)
                }
                QQC2.ToolTip.text: treffer.ordner ? zeile.modelData.art + ": " + zeile.modelData.hinweis + " · " + fenster.kurz(zeile.modelData.pfad)
                                                  : fenster.kurz(zeile.modelData.pfad)
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay * 3

                contentItem: RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    QQC2.CheckBox {
                        checked: zeile.an
                        onToggled: fenster.waehlen(zeile.modelData.pfad, zeile.modelData.bytes, checked)
                    }
                    Item {
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: implicitWidth
                        Image {
                            id: bild
                            anchors.fill: parent
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            source: treffer.ordner ? "" : "image://vorschau/" + Math.floor(zeile.modelData.zeit) + "/" + encodeURIComponent(zeile.modelData.pfad)
                            sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
                            sourceSize.height: Math.ceil(height * Screen.devicePixelRatio)
                            readonly property bool da: status === Image.Ready && implicitWidth > 1
                            visible: da
                        }
                        Symbol {
                            anchors.fill: parent
                            visible: !bild.da
                            source: treffer.ordner ? "image://symbol/package" : (zeile.info[4] || "")
                            fallback: zeile.info[5] || "unknown"
                        }
                    }
                    QQC2.Label {
                        Layout.maximumWidth: zeile.availableWidth * 0.4
                        textFormat: Text.PlainText
                        text: fenster.name(zeile.modelData.pfad)
                        elide: Text.ElideMiddle
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        text: treffer.ordner ? zeile.modelData.art + " · " + fenster.ordnerVon(zeile.modelData.pfad)
                                             : fenster.ordnerVon(zeile.modelData.pfad)
                        elide: Text.ElideMiddle
                        opacity: 0.7
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                        text: fenster.wann(zeile.modelData.zeit)
                        elide: Text.ElideRight
                        opacity: 0.7
                    }
                    QQC2.Label {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 5
                        horizontalAlignment: Text.AlignRight
                        text: fenster.groesse(zeile.modelData.bytes)
                        font.features: { "tnum": 1 }
                    }
                }
            }

            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 4
                visible: liste.count === 0
                icon.source: "image://symbol/circle-check"
                text: qsTr("Nichts gefunden")
                explanation: qsTr("Hier ist nichts, was sich aufräumen ließe.")
            }
        }

        // Wenn es mehr gibt, als die Liste zeigt
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: treffer.gesamt !== null && treffer.gesamt.dateien > 0
            text: !treffer.gesamt ? ""
                : (treffer.gesamt.dateien > treffer.zeilen.length ? qsTr("Insgesamt %1, %2; hier die größten")
                                                                  : qsTr("Insgesamt %1, %2"))
                    .arg(fenster.dateienText(treffer.gesamt.dateien)).arg(fenster.groesse(treffer.gesamt.bytes))
            opacity: 0.7
            elide: Text.ElideRight
        }
    }

    // Spaltenkopf zum Sortieren
    component Kopf: QQC2.Label {
        id: kopf
        property int nummer: -1
        property var liste: null
        readonly property bool aktiv: liste !== null && liste.spalte === nummer
        text: ""
        font.weight: Font.DemiBold
        opacity: aktiv ? 0.9 : 0.7
        elide: Text.ElideRight
        rightPadding: aktiv ? Kirigami.Units.iconSizes.small : 0
        Symbol {
            visible: kopf.aktiv
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            implicitWidth: Kirigami.Units.iconSizes.small * 0.8
            implicitHeight: implicitWidth
            source: kopf.liste && kopf.liste.absteigend ? "image://symbol/arrow-down" : "image://symbol/arrow-up"
        }
        TapHandler {
            enabled: kopf.nummer >= 0
            onTapped: kopf.liste.sortieren(kopf.nummer)
        }
        HoverHandler {
            enabled: kopf.nummer >= 0
            cursorShape: Qt.PointingHandCursor
        }
    }

    Menue {
        id: zeilenMenue
        property var zeile: null
        property var liste: null
        Menuepunkt {
            text: qsTr("Schnellansicht")
            icon.source: "image://symbol/scan-eye"
            kuerzel: "Leertaste"
            onTriggered: zeilenMenue.liste.ansehen()
        }
        Menuepunkt {
            text: qsTr("Öffnen")
            icon.source: "image://symbol/external-link"
            kuerzel: "Eingabe"
            onTriggered: fenster.oeffnenPfad(zeilenMenue.zeile.pfad)
        }
        Menuepunkt {
            text: qsTr("Im Ordner zeigen")
            icon.source: "image://symbol/folder-open"
            onTriggered: fenster.zeigen(zeilenMenue.zeile.pfad)
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("In den Papierkorb")
            icon.source: "image://symbol/trash-2"
            onTriggered: fenster.wegwerfenAuswahl([zeilenMenue.zeile.pfad], { [zeilenMenue.zeile.pfad]: zeilenMenue.zeile.bytes })
        }
    }

    // ---- Überblick ----
    component Ueberblick: QQC2.ScrollView {
        id: rollen
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            id: spalte
            width: rollen.availableWidth
            spacing: Kirigami.Units.gridUnit
            readonly property var d: fenster.daten

            Item { implicitHeight: Kirigami.Units.smallSpacing }

            // Gesamt
            ColumnLayout {
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                spacing: 0
                QQC2.Label {
                    text: spalte.d ? fenster.groesse(spalte.d.bytes) : ""
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 2
                    font.weight: Font.DemiBold
                }
                QQC2.Label {
                    text: !spalte.d ? "" : qsTr("%1 in %2 angeschaut").arg(fenster.dateienText(spalte.d.dateien))
                        .arg(qsTr("1 Ordner|%Ln Ordnern", "", spalte.d.ordner))
                    opacity: 0.7
                }
                Repeater {
                    model: spalte.d ? spalte.d.abgelehnt : []
                    delegate: QQC2.Label {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        text: modelData[1]
                        wrapMode: Text.WordWrap
                        color: Kirigami.Theme.neutralTextColor
                    }
                }
            }

            // Nach Art
            ColumnLayout {
                id: artSpalte
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                visible: spalte.d !== null && spalte.d.bytes > 0
                spacing: Kirigami.Units.smallSpacing
                readonly property real alle: {
                    let s = 0
                    for (const a of (spalte.d ? spalte.d.arten : []))
                        s += a[0]
                    return s
                }
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: Kirigami.Units.gridUnit * 0.9
                    radius: height / 2
                    color: Qt.alpha(Kirigami.Theme.textColor, 0.08)
                    clip: true
                    layer.enabled: true
                    Row {
                        anchors.fill: parent
                        Repeater {
                            model: spalte.d ? spalte.d.arten : []
                            delegate: Rectangle {
                                required property var modelData
                                required property int index
                                width: artSpalte.alle ? parent.width * modelData[0] / artSpalte.alle : 0
                                height: parent.height
                                color: fenster.artFarben[index]
                            }
                        }
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing * 2
                    Repeater {
                        model: spalte.d ? spalte.d.arten : []
                        delegate: RowLayout {
                            required property var modelData
                            required property int index
                            visible: modelData[1] > 0
                            spacing: Kirigami.Units.smallSpacing
                            Rectangle {
                                implicitWidth: Kirigami.Units.smallSpacing * 2.5
                                implicitHeight: implicitWidth
                                radius: width / 2
                                color: fenster.artFarben[index]
                            }
                            QQC2.Label {
                                text: fenster.artNamen[index]
                                font.weight: Font.DemiBold
                            }
                            QQC2.Label {
                                text: fenster.groesse(modelData[0])
                                opacity: 0.7
                            }
                        }
                    }
                }
            }

            // Was sich holen lässt
            Gruppe {
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                titel: qsTr("Was sich holen lässt")
                Repeater {
                    model: [
                        { seite: 1, text: qsTr("Größte Dateien"),
                          menge: spalte.d ? fenster.summe(fenster.dateiZeilen(spalte.d.groesste.liste)) : 0,
                          hinweis: qsTr("die größte|die %Ln größten", "",
                                        spalte.d ? spalte.d.groesste.liste.length : 0) },
                        { seite: 2, text: qsTr("Lange nicht benutzt"),
                          menge: spalte.d ? spalte.d.unbenutzt[fenster.schwelle].bytes : 0,
                          hinweis: fenster.schwellenKurz[fenster.schwelle] },
                        { seite: 3, text: qsTr("Erzeugbares"), menge: fenster.summe(fenster.erzeugbarZeilen()),
                          hinweis: qsTr("1 Ordner|%Ln Ordner", "", spalte.d ? spalte.d.erzeugbar.length : 0) },
                        { seite: 4, text: qsTr("Duplikate"),
                          menge: fenster.gruppen ? fenster.dupFrei() : spalte.d ? spalte.d.gleichGrossBytes : 0,
                          hinweis: fenster.gruppen ? qsTr("1 Gruppe|%Ln Gruppen", "", fenster.gruppen.length)
                              : qsTr("noch nicht gesucht") },
                        { seite: 5, text: qsTr("Alte Downloads"), menge: spalte.d ? spalte.d.downloads.bytes : 0,
                          hinweis: spalte.d ? fenster.dateienText(spalte.d.downloads.dateien) : "" }
                    ]
                    delegate: QQC2.ItemDelegate {
                        id: posten
                        required property var modelData
                        Layout.fillWidth: true
                        onClicked: seiten.currentIndex = modelData.seite
                        background: Rectangle {
                            color: Qt.alpha(Kirigami.Theme.textColor, posten.hovered ? 0.05 : 0)
                        }
                        contentItem: RowLayout {
                            spacing: Kirigami.Units.smallSpacing * 2
                            Symbol {
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                                source: "image://symbol/" + fenster.rubriken[posten.modelData.seite].symbol
                            }
                            QQC2.Label {
                                textFormat: Text.PlainText
                                text: posten.modelData.text
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                text: posten.modelData.hinweis
                                opacity: 0.7
                                elide: Text.ElideRight
                            }
                            QQC2.Label {
                                text: posten.modelData.seite === 4 && !fenster.gruppen
                                    ? qsTr("bis %1").arg(fenster.groesse(posten.modelData.menge))
                                    : fenster.groesse(posten.modelData.menge)
                                font.features: { "tnum": 1 }
                            }
                            Symbol {
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                                source: "image://symbol/chevron-right"
                                opacity: 0.5
                            }
                        }
                    }
                }
            }

            // Papierkorb
            Gruppe {
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                titel: qsTr("Papierkorb")
                RowLayout {
                    Layout.fillWidth: true
                    Layout.margins: Kirigami.Units.largeSpacing
                    spacing: Kirigami.Units.smallSpacing * 2
                    Symbol {
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: "image://symbol/trash-2"
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        text: !fenster.korb ? "" : fenster.korb.eintraege === 0 ? qsTr("Der Papierkorb ist leer.")
                            : qsTr("Im Papierkorb liegen %1 (1 Element). Frei wird der Platz erst, wenn er geleert "
                                + "ist.|Im Papierkorb liegen %1 (%Ln Elemente). Frei wird der Platz erst, wenn er "
                                + "geleert ist.", "", fenster.korb.eintraege).arg(fenster.groesse(fenster.korb.bytes))
                              + (fenster.korb.alt > 0 ? " " + qsTr("1 Element liegt dort länger als 30 Tage.|"
                                    + "%Ln Elemente liegen dort länger als 30 Tage.", "", fenster.korb.alt) : "")
                    }
                    Symbolknopf {
                        mitText: true
                        visible: fenster.korb !== null && fenster.korb.eintraege > 0
                        icon.source: "image://symbol/folder-open"
                        beschriftung: qsTr("Papierkorb öffnen")
                        onClicked: fenster.oeffnen("trash:/", true)
                    }
                }
            }

            // Nur genannt
            Gruppe {
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                visible: spalte.d !== null && spalte.d.genannt.length > 0
                titel: qsTr("Gehört Programmen (nur genannt, im Programm selbst aufräumen)")
                Repeater {
                    model: spalte.d ? spalte.d.genannt : []
                    delegate: QQC2.ItemDelegate {
                        id: genannt
                        required property var modelData
                        Layout.fillWidth: true
                        onClicked: fenster.zeigen(modelData[0])
                        QQC2.ToolTip.text: qsTr("Im Ordner zeigen")
                        QQC2.ToolTip.visible: hovered
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay * 2
                        background: Rectangle {
                            color: Qt.alpha(Kirigami.Theme.textColor, genannt.hovered ? 0.05 : 0)
                        }
                        contentItem: RowLayout {
                            spacing: Kirigami.Units.smallSpacing * 2
                            Symbol {
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                                source: genannt.modelData[1] === qsTr("Steam-Bibliothek") ? "image://symbol/gamepad-2"
                                    : genannt.modelData[1] === qsTr("Mailordner") ? "image://symbol/mail"
                                    : [qsTr("Virtuelle Maschinen"), qsTr("Abbild einer virtuellen Maschine")]
                                        .indexOf(genannt.modelData[1]) >= 0
                                        ? "image://symbol/monitor" : "image://symbol/box"
                            }
                            QQC2.Label {
                                text: genannt.modelData[1]
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                text: fenster.kurz(genannt.modelData[0])
                                elide: Text.ElideMiddle
                                opacity: 0.7
                            }
                            QQC2.Label {
                                text: fenster.groesse(genannt.modelData[2])
                                font.features: { "tnum": 1 }
                            }
                        }
                    }
                }
            }

            // Durchsuchte Orte
            Gruppe {
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                titel: qsTr("Durchsucht")
                RowLayout {
                    Layout.fillWidth: true
                    Layout.margins: Kirigami.Units.largeSpacing
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    Symbol {
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: "image://symbol/house"
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: qsTr("Persönlicher Ordner (~)")
                    }
                }
                Repeater {
                    model: fenster.extraOrte
                    delegate: RowLayout {
                        required property string modelData
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.rightMargin: Kirigami.Units.smallSpacing
                        Symbol {
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            source: "image://symbol/folder"
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: fenster.kurz(modelData)
                            elide: Text.ElideMiddle
                        }
                        Symbolknopf {
                            icon.source: "image://symbol/x"
                            beschriftung: qsTr("Nicht mehr durchsuchen")
                            onClicked: fenster.ortWeg(modelData)
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Layout.margins: Kirigami.Units.smallSpacing
                    Symbolknopf {
                        mitText: true
                        icon.source: "image://symbol/folder-plus"
                        beschriftung: qsTr("Ordner dazunehmen …")
                        onClicked: ordnerwahl.open()
                    }
                    Item { Layout.fillWidth: true }
                    Symbolknopf {
                        mitText: true
                        icon.source: "image://symbol/circle-question-mark"
                        beschriftung: qsTr("Was wird nicht angeschaut?")
                        onClicked: erklaerung.open()
                    }
                }
            }

            Item { implicitHeight: Kirigami.Units.largeSpacing }
        }
    }

    // ---- Duplikate ----
    component Duplikatseite: Rubrik {
        id: dupSeite
        titel: qsTr("Duplikate")
        erklaerung: qsTr("Dateien ab %1 mit genau gleichem Inhalt (verglichen wird erst die Größe, dann der Anfang, "
            + "dann die ganze Datei). Harte Verknüpfungen zählen nicht: sie brauchen nur einmal Platz. Ausgewählt "
            + "ist alles außer einer Datei je Gruppe.")
            .arg(fenster.groesse(fenster.daten ? fenster.daten.duplikateAb : 65536))

        // Noch nicht gesucht oder läuft
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !fenster.gruppen
            spacing: Kirigami.Units.largeSpacing
            Item { Layout.fillHeight: true }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.gridUnit * 2
                Layout.rightMargin: Kirigami.Units.gridUnit * 2
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                text: !fenster.daten ? "" : aufraeumen.duplikateLaeuft ? qsTr("Vergleiche Inhalte …")
                    : fenster.daten.gleichGross === 0
                    ? qsTr("Keine zwei Dateien sind gleich groß: es gibt keine Duplikate.")
                    : qsTr("1 Datei (%1) hat eine gleich große neben sich.|"
                        + "%Ln Dateien (%1) haben eine gleich große neben sich.",
                        "", fenster.daten.gleichGross).arg(fenster.groesse(fenster.daten.gleichGrossBytes))
                      + " " + qsTr("Ob auch der Inhalt gleich ist, zeigt die Suche; dafür werden sie gelesen.")
            }
            QQC2.ProgressBar {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: Kirigami.Units.gridUnit * 18
                visible: aufraeumen.duplikateLaeuft
                value: aufraeumen.duplikateAnteil
            }
            QQC2.Label {
                Layout.alignment: Qt.AlignHCenter
                visible: !aufraeumen.duplikateLaeuft && aufraeumen.duplikateFehler !== ""
                textFormat: Text.PlainText
                text: aufraeumen.duplikateFehler
                color: Kirigami.Theme.neutralTextColor
            }
            Symbolknopf {
                Layout.alignment: Qt.AlignHCenter
                mitText: true
                visible: fenster.daten !== null && fenster.daten.gleichGross > 0
                icon.source: aufraeumen.duplikateLaeuft ? "image://symbol/x" : "image://symbol/search"
                beschriftung: aufraeumen.duplikateLaeuft ? qsTr("Abbrechen") : qsTr("Duplikate suchen")
                onClicked: aufraeumen.duplikateLaeuft ? aufraeumen.duplikateAbbrechen() : aufraeumen.duplikateSuchen()
            }
            Item { Layout.fillHeight: true }
        }

        // Gefunden
        Segmente {
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            visible: fenster.gruppen !== null && gruppenListe.count > 0
            namen: fenster.behaltenNamen
            currentIndex: fenster.behaltenRegel
            onCurrentIndexChanged: fenster.behaltenRegel = currentIndex
        }
        ListView {
            id: gruppenListe
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: fenster.gruppen !== null
            clip: true
            spacing: Kirigami.Units.largeSpacing
            boundsBehavior: Flickable.StopAtBounds
            QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
            model: {
                fenster.wegStand
                return (fenster.gruppen || []).map(g => Object.assign({}, g, { da: g.dateien.filter(d => !fenster.weg[d[0]]) }))
                    .filter(g => g.da.length > 1)
            }
            delegate: ColumnLayout {
                id: gruppe
                required property var modelData
                required property int index
                readonly property string behalten: modelData.dateien[modelData.behalten[fenster.behaltenRegel]][0]
                // Vorne steht die, die bleibt (wenn sie noch da ist)
                readonly property var erste: modelData.da.find(d => d[0] === behalten) || modelData.da[0]
                width: ListView.view.width - Kirigami.Units.gridUnit * 2
                x: Kirigami.Units.gridUnit
                spacing: 0

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Item {
                        implicitWidth: Kirigami.Units.iconSizes.large
                        implicitHeight: implicitWidth
                        Image {
                            id: gruppenBild
                            anchors.fill: parent
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            source: "image://vorschau/" + Math.floor(gruppe.erste[1]) + "/" + encodeURIComponent(gruppe.erste[0])
                            sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
                            sourceSize.height: Math.ceil(height * Screen.devicePixelRatio)
                            readonly property bool da: status === Image.Ready && implicitWidth > 1
                            visible: da
                        }
                        Symbol {
                            readonly property var info: aufraeumen.vorschauDaten(gruppe.erste[0])
                            anchors.fill: parent
                            visible: !gruppenBild.da
                            source: info[4] || ""
                            fallback: info[5] || "unknown"
                        }
                        TapHandler {
                            onTapped: fenster.ansehen(gruppe.modelData.da.map(d => d[0]), gruppe.modelData.da.indexOf(gruppe.erste), null)
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: fenster.name(gruppe.erste[0])
                            font.weight: Font.DemiBold
                            elide: Text.ElideMiddle
                        }
                        QQC2.Label {
                            text: gruppe.modelData.da.length + " × " + fenster.groesse(gruppe.modelData.bytes) + " · "
                                + qsTr("%1 doppelt").arg(fenster.groesse(gruppe.modelData.bytes
                                                                         * (gruppe.modelData.da.length - 1)))
                            opacity: 0.7
                        }
                    }
                }
                Repeater {
                    model: gruppe.modelData.da
                    delegate: QQC2.ItemDelegate {
                        id: kopie
                        required property var modelData
                        required property int index
                        readonly property bool an: { fenster.stand; return fenster.istGewaehlt(modelData[0]) }
                        readonly property bool bleibt: modelData[0] === gruppe.behalten
                        Layout.fillWidth: true
                        leftPadding: Kirigami.Units.iconSizes.large + Kirigami.Units.largeSpacing - Kirigami.Units.smallSpacing
                        topPadding: 1
                        bottomPadding: 1
                        onDoubleClicked: fenster.ansehen(gruppe.modelData.da.map(d => d[0]), index, null)
                        TapHandler {
                            acceptedButtons: Qt.RightButton
                            onTapped: {
                                dupMenue.pfad = kopie.modelData[0]
                                dupMenue.pfade = gruppe.modelData.da.map(d => d[0])
                                dupMenue.stelle = kopie.index
                                dupMenue.popup()
                            }
                        }
                        background: Rectangle {
                            radius: Kirigami.Units.cornerRadius
                            color: Qt.alpha(Kirigami.Theme.textColor, kopie.hovered ? 0.05 : 0)
                        }
                        contentItem: RowLayout {
                            spacing: Kirigami.Units.smallSpacing
                            QQC2.CheckBox {
                                checked: kopie.an
                                onToggled: fenster.waehlen(kopie.modelData[0], gruppe.modelData.bytes, checked)
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                text: fenster.kurz(kopie.modelData[0])
                                elide: Text.ElideMiddle
                                opacity: kopie.an ? 0.6 : 1
                            }
                            Rectangle {
                                visible: !kopie.an
                                radius: height / 2
                                color: Qt.alpha(Kirigami.Theme.positiveTextColor, 0.18)
                                implicitHeight: bleibtText.implicitHeight + 2
                                implicitWidth: bleibtText.implicitWidth + Kirigami.Units.largeSpacing
                                QQC2.Label {
                                    id: bleibtText
                                    anchors.centerIn: parent
                                    text: qsTr("bleibt", "Duplikat")
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize
                                    color: Kirigami.Theme.positiveTextColor
                                }
                            }
                            QQC2.Label {
                                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                                text: fenster.wann(kopie.modelData[1])
                                opacity: 0.7
                                QQC2.ToolTip.text: qsTr("Geändert: %1").arg(fenster.datum(kopie.modelData[1]))
                                QQC2.ToolTip.visible: zeitHover.hovered
                                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                HoverHandler { id: zeitHover }
                            }
                        }
                    }
                }
            }

            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 4
                visible: fenster.gruppen !== null && gruppenListe.count === 0
                icon.source: "image://symbol/circle-check"
                text: qsTr("Keine Duplikate")
                explanation: qsTr("Keine zwei Dateien haben denselben Inhalt.")
            }
        }
    }

    Menue {
        id: dupMenue
        property string pfad: ""
        property var pfade: []
        property int stelle: 0
        Menuepunkt {
            text: qsTr("Schnellansicht")
            icon.source: "image://symbol/scan-eye"
            onTriggered: fenster.ansehen(dupMenue.pfade, dupMenue.stelle, null)
        }
        Menuepunkt {
            text: qsTr("Öffnen")
            icon.source: "image://symbol/external-link"
            onTriggered: fenster.oeffnenPfad(dupMenue.pfad)
        }
        Menuepunkt {
            text: qsTr("Im Ordner zeigen")
            icon.source: "image://symbol/folder-open"
            onTriggered: fenster.zeigen(dupMenue.pfad)
        }
    }

    // ---- Was wird nicht angeschaut? ----
    Dialogfenster {
        id: erklaerung
        transientParent: fenster
        title: qsTr("Was wird nicht angeschaut?")
        preferredWidth: Kirigami.Units.gridUnit * 30
        customFooterActions: [
            Kirigami.Action {
                text: qsTr("Schließen")
                icon.source: "image://symbol/x"
                onTriggered: erklaerung.close()
            }
        ]
        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                text: qsTr("Aufräumen schlägt nur vor, was dir gehört und was ohne Folgen weg kann. Durchsucht werden "
                    + "der Persönliche Ordner und Ordner, die du dazunimmst; nie die ganze Platte und keine "
                    + "Systemordner wie /usr, /etc oder /var.")
            }
            Repeater {
                model: [
                    ["eye-off", qsTr("Versteckte Ordner und Dateien"),
                        qsTr("Einstellungen und Daten von Programmen: .config, .local, .mozilla, .ssh, .gnupg, das "
                            + "Innere von .git. Ausnahme: was als Erzeugbares erkannt ist, etwa .cache oder eine "
                            + ".venv.")
                        + (fenster.daten ? " " + fenster.uebergangen(fenster.daten.versteckt) : "")],
                    ["box", qsTr("Ordner, die Programmen gehören"),
                        qsTr("Steam-Bibliotheken, Mailordner, Snap, virtuelle Maschinen und deren Abbilder (.qcow2, "
                            + ".vdi …). Sie stehen im Überblick mit ihrer Größe, werden aber nie zum Löschen "
                            + "vorgeschlagen: aufräumen besser im Programm selbst.")],
                    ["hard-drive", qsTr("Andere Laufwerke und das Netz"),
                        qsTr("Laufwerke und Netzfreigaben, die in einem durchsuchten Ordner eingehängt sind, "
                            + "Netzlaufwerke und kio-fuse werden nicht betreten.")
                        + (fenster.daten && fenster.daten.andereLaufwerke
                           ? " " + fenster.uebergangen(fenster.daten.andereLaufwerke) : "")],
                    ["git-branch", qsTr("Duplikate in Git-Projekten"),
                        qsTr("Dateien in einem Git-Projekt suchen nicht mit nach Duplikaten: Kopien zwischen "
                            + "Projekten oder in einer Sicherung als Repo sind gewollt, und eine davon zu löschen "
                            + "änderte das Projekt. Bei Größten und lange nicht Benutzten stehen sie weiter. "
                            + "Zwischenspeicher, die ihr Programm mit CACHEDIR.TAG markiert hat, stehen unter "
                            + "Erzeugbarem.")
                        + (fenster.daten && fenster.daten.inProjekten
                           ? " " + qsTr("Diesmal 1 Datei.|Diesmal %Ln Dateien.", "", fenster.daten.inProjekten) : "")],
                    ["link", qsTr("Verknüpfungen"),
                        qsTr("Ihnen wird nie gefolgt. Dieselbe Datei unter mehreren Namen (harte Verknüpfung) zählt "
                            + "einmal.")]
                ]
                delegate: RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Symbol {
                        Layout.alignment: Qt.AlignTop
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: "image://symbol/" + modelData[0]
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            text: modelData[1]
                            font.weight: Font.DemiBold
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: modelData[2]
                            wrapMode: Text.WordWrap
                            opacity: 0.75
                        }
                    }
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                opacity: 0.75
                text: qsTr("Alles geht in den Papierkorb und lässt sich mit Strg+Z zurückholen. Von Duplikaten bleibt "
                    + "immer mindestens eine Datei.")
            }
        }
    }
}
