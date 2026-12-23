// Zwei Dateien oder zwei Ordner vergleichen, in einem eigenen Fenster. Texte stehen nebeneinander (links rot, was
// wegfiel, rechts grün, was dazukam), andere Dateien Byte für Byte, Ordner als Liste mit allem darin. Ein Doppelklick
// auf eine geänderte Datei im Ordnervergleich zeigt deren Unterschiede; „Zurück“ führt wieder zum Ordner.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    // Frühere Vergleiche (für „Zurück“): [{links, rechts, filter, oben}]
    property var stapel: []
    // Nur die Unterschiede zeigen (Texte und Ordner)
    property bool nurUnterschiede: true
    property string heim: ""

    // ── Abgleichen: Neues und Neueres auf die andere Seite, nur in eine Richtung, gelöscht wird nie ──
    property bool abgleich: false
    property bool nachRechts: true
    // Der Auftrag dazu läuft
    property bool gleichtAb: false
    // Nummer des Eintrags → angehakt; was fehlt, folgt dem Vorschlag
    property var haken: ({})
    readonly property bool gleicht: abgleich && art === "ordner"
    readonly property var moeglich: gleicht ? daten.eintraege.filter(e => hin(e) >= 0) : []
    readonly property var gewaehlt: moeglich.filter(e => an(e))
    function hin(e) {
        return nachRechts ? e.nr : e.nl
    }
    function an(e) {
        return e.i in haken ? haken[e.i] : hin(e) === 1
    }
    function setzen(e, wert) {
        const h = Object.assign({}, haken)
        h[e.i] = wert
        haken = h
    }
    function alleSetzen(wert) {
        const h = {}
        moeglich.forEach(e => h[e.i] = wert)
        haken = h
    }
    onNachRechtsChanged: haken = {}
    onDatenChanged: haken = {}

    readonly property var daten: vergleich.ergebnis ? JSON.parse(vergleich.ergebnis) : null
    readonly property string art: daten ? daten.art : ""

    width: Kirigami.Units.gridUnit * 60
    height: Kirigami.Units.gridUnit * 40
    minimumWidth: Kirigami.Units.gridUnit * 34
    // Größe und Zeit je Seite; im schmalen Fenster weniger, damit vom Namen etwas übrig bleibt
    readonly property real spalte: Math.max(Kirigami.Units.gridUnit * 5,
                                            Math.min(Kirigami.Units.gridUnit * 13, (width - Kirigami.Units.gridUnit * 22) / 2))
    minimumHeight: Kirigami.Units.gridUnit * 16
    color: Kirigami.Theme.backgroundColor
    // Wie die beiden Seiten heißen, wenn ihre Namen nichts sagen (zwei Fassungen derselben Datei); sonst leer
    property var namen: []
    title: qsTr("Vergleich: %1").arg(namen.length ? name(vergleich.rechts) + ", " + namen.join(" ↔ ")
                                                 : name(vergleich.links) + " ↔ " + name(vergleich.rechts))

    function name(p) {
        return p ? (p.split("/").pop() || "/") : ""
    }
    function kurz(p) {
        return heim && p.startsWith(heim + "/") ? "~" + p.slice(heim.length) : p
    }
    function groesse(b) {
        return b === null || b === undefined ? "" : Qt.locale().formattedDataSize(b, 1)
    }
    function zeit(ms) {
        return ms ? new Date(ms).toLocaleString(Qt.locale(), Locale.ShortFormat) : ""
    }

    function vergleichen(links, rechts, seiten) {
        stapel = []
        namen = seiten || []
        abgleich = false
        vergleich.starten(links, rechts)
        show()
        raise()
        requestActivate()
    }
    function hinein(links, rechts) {
        stapel = stapel.concat([{ links: vergleich.links, rechts: vergleich.rechts, oben: ordnerListe.contentY }])
        vergleich.starten(links, rechts)
    }
    function zurueck() {
        const s = stapel[stapel.length - 1]
        stapel = stapel.slice(0, -1)
        nachLaden = s.oben
        vergleich.starten(s.links, s.rechts)
    }
    property real nachLaden: -1
    function tauschen() {
        const st = stapel
        namen = namen.slice().reverse()
        vergleich.starten(vergleich.rechts, vergleich.links)
        stapel = st
    }

    Vergleich {
        id: vergleich
        // Fertig oder abgebrochen: neu vergleichen zeigt, was jetzt noch anders ist
        onAngeglichen: {
            fenster.gleichtAb = false
            fenster.abgleich = false
            vergleich.starten(vergleich.links, vergleich.rechts)
        }
        onErgebnisChanged: {
            if (fenster.nachLaden >= 0) {
                const y = fenster.nachLaden
                fenster.nachLaden = -1
                Qt.callLater(() => ordnerListe.contentY = y)
            }
        }
    }
    onClosing: vergleich.abbrechen()

    Shortcut {
        sequences: [StandardKey.Close, "Escape"]
        onActivated: fenster.close()
    }
    Shortcut {
        sequence: "Alt+Down"
        enabled: fenster.art === "text"
        onActivated: textAnsicht.springen(1)
    }
    Shortcut {
        sequence: "Alt+Up"
        enabled: fenster.art === "text"
        onActivated: textAnsicht.springen(-1)
    }
    Shortcut {
        sequence: "Alt+Left"
        enabled: fenster.stapel.length > 0
        onActivated: fenster.zurueck()
    }

    header: QQC2.ToolBar {
        RowLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.smallSpacing
            Symbolknopf {
                visible: fenster.stapel.length > 0
                icon.source: "image://symbol/chevron-left"
                beschriftung: qsTr("Zurück")
                kuerzel: "Alt+Links"
                mitText: true
                onClicked: fenster.zurueck()
            }
            // Beide Seiten mit Pfad, wie die Spalten darunter
            Repeater {
                model: [vergleich.links, vergleich.rechts]
                delegate: RowLayout {
                    required property string modelData
                    required property int index
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    spacing: Kirigami.Units.smallSpacing
                    Symbol {
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: "image://symbol/" + (fenster.art === "ordner" ? "folder" : "file")
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        text: fenster.namen[index] || fenster.name(modelData)
                        font.weight: Font.DemiBold
                        elide: Text.ElideMiddle
                        QQC2.ToolTip.text: modelData
                        QQC2.ToolTip.visible: kopfHover.hovered
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        HoverHandler { id: kopfHover }
                    }
                }
            }
            Symbolknopf {
                enabled: !fenster.gleichtAb
                icon.source: "image://symbol/arrow-left-right"
                beschriftung: qsTr("Seiten tauschen")
                onClicked: fenster.tauschen()
            }
            Symbolknopf {
                enabled: !fenster.gleichtAb
                icon.source: "image://symbol/refresh-cw"
                beschriftung: qsTr("Neu vergleichen")
                onClicked: {
                    const st = fenster.stapel
                    vergleich.starten(vergleich.links, vergleich.rechts)
                    fenster.stapel = st
                }
            }
        }
    }

    footer: QQC2.ToolBar {
        visible: fenster.art === "text" || fenster.art === "ordner"
        contentHeight: fenster.gleicht ? abgleichZeile.implicitHeight + Kirigami.Units.largeSpacing : fussZeile.implicitHeight
        RowLayout {
            id: abgleichZeile
            anchors.fill: parent
            visible: fenster.gleicht
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                text: {
                    if (fenster.gleichtAb)
                        return qsTr("Kopiert … Den Fortschritt zeigt das Hauptfenster.")
                    const n = fenster.gewaehlt.length, alt = fenster.gewaehlt.filter(e => e.stand === 1).length
                    if (n === 0)
                        return fenster.moeglich.length === 0 ? qsTr("In diese Richtung gibt es nichts zu kopieren.")
                                                             : qsTr("Nichts angehakt.")
                    const kopiert = fenster.nachRechts
                        ? qsTr("1 Element wird nach rechts kopiert|%Ln Elemente werden nach rechts kopiert", "", n)
                        : qsTr("1 Element wird nach links kopiert|%Ln Elemente werden nach links kopiert", "", n)
                    const ersetzt = alt === 0 ? ""
                        : ", " + qsTr("1 ersetzt eine andere Fassung (sie kommt in den Papierkorb)|"
                                      + "%Ln ersetzen eine andere Fassung (sie kommt in den Papierkorb)", "", alt)
                    return kopiert + ersetzt + ". " + qsTr("Gelöscht wird nichts.")
                }
            }
            QQC2.Button {
                text: qsTr("Zurück zum Vergleich")
                visible: !fenster.gleichtAb
                onClicked: fenster.abgleich = false
            }
            QQC2.Button {
                text: qsTr("Abgleichen")
                icon.source: "image://symbol/folder-sync"
                highlighted: true
                enabled: !fenster.gleichtAb && fenster.gewaehlt.length > 0
                onClicked: {
                    const nummern = fenster.gewaehlt.map(e => e.i)
                    fenster.gleichtAb = true
                    vergleich.angleichen(JSON.stringify(nummern), fenster.nachRechts)
                }
            }
        }
        RowLayout {
            id: fussZeile
            anchors.fill: parent
            visible: !fenster.gleicht
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                elide: Text.ElideRight
                text: {
                    const d = fenster.daten
                    if (!d || (d.art !== "text" && d.art !== "ordner"))
                        return ""
                    if (d.art === "text")
                        return d.stellen === 0 ? qsTr("Inhaltlich gleich")
                            : qsTr("1 Unterschied|%Ln Unterschiede", "", d.stellen)
                    const z = d.zahlen, teile = []
                    if (z.anders) teile.push(qsTr("1 anders|%Ln anders", "", z.anders))
                    if (z.links) teile.push(qsTr("1 nur links|%Ln nur links", "", z.links))
                    if (z.rechts) teile.push(qsTr("1 nur rechts|%Ln nur rechts", "", z.rechts))
                    if (z.unlesbar) teile.push(qsTr("1 nicht lesbar|%Ln nicht lesbar", "", z.unlesbar))
                    teile.push(qsTr("1 gleich|%Ln gleich", "", z.gleich))
                    return teile.join(" · ")
                }
            }
            Symbolknopf {
                visible: fenster.art === "text"
                icon.source: "image://symbol/chevron-up"
                beschriftung: qsTr("Voriger Unterschied")
                kuerzel: "Alt+Hoch"
                onClicked: textAnsicht.springen(-1)
            }
            Symbolknopf {
                visible: fenster.art === "text"
                icon.source: "image://symbol/chevron-down"
                beschriftung: qsTr("Nächster Unterschied")
                kuerzel: "Alt+Runter"
                onClicked: textAnsicht.springen(1)
            }
            Symbolknopf {
                visible: fenster.art === "ordner"
                enabled: fenster.art === "ordner" && fenster.daten.eintraege.some(e => e.nr >= 0 || e.nl >= 0)
                icon.source: "image://symbol/folder-sync"
                beschriftung: qsTr("Abgleichen …")
                mitText: true
                onClicked: fenster.abgleich = true
            }
            QQC2.CheckBox {
                text: qsTr("Nur Unterschiede")
                checked: fenster.nurUnterschiede
                onToggled: fenster.nurUnterschiede = checked
            }
        }
    }

    // Läuft noch
    ColumnLayout {
        anchors.centerIn: parent
        visible: vergleich.laeuft
        spacing: Kirigami.Units.largeSpacing
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: vergleich.laeuft
        }
        QQC2.Label {
            Layout.alignment: Qt.AlignHCenter
            text: vergleich.gezaehlt > 0
                ? qsTr("1 Element verglichen …|%Ln Elemente verglichen …", "", vergleich.gezaehlt)
                : qsTr("Vergleiche …")
        }
        QQC2.Button {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("Abbrechen")
            onClicked: vergleich.abbrechen()
        }
    }

    // Fehler
    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.gridUnit * 4
        visible: !vergleich.laeuft && vergleich.fehler !== ""
        icon.source: "image://symbol/circle-alert"
        text: qsTr("Vergleichen ging nicht")
        explanation: Darstellung.klartext(vergleich.fehler)
    }

    // Andere Dateien: nur gleich oder nicht
    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.gridUnit * 4
        visible: !vergleich.laeuft && fenster.art === "binaer"
        icon.source: "image://symbol/" + (fenster.daten && fenster.daten.gleich ? "circle-check" : "file-diff")
        text: !fenster.daten || fenster.art !== "binaer" ? ""
            : fenster.daten.gleich ? qsTr("Die Dateien sind gleich") : qsTr("Die Dateien sind verschieden")
        explanation: {
            const d = fenster.daten
            if (!d || d.art !== "binaer")
                return ""
            if (d.gleich)
                return qsTr("Byte für Byte gleich, %1.").arg(fenster.groesse(d.links))
            const ab = Number(d.ab).toLocaleString(Qt.locale(), "f", 0)
            const stelle = d.links === d.rechts
                ? qsTr("Beide %1; der erste Unterschied steht bei Byte %2.").arg(fenster.groesse(d.links)).arg(ab)
                : qsTr("Links %1, rechts %2; der erste Unterschied steht bei Byte %3.")
                    .arg(fenster.groesse(d.links)).arg(fenster.groesse(d.rechts)).arg(ab)
            return stelle + " "
                + qsTr("Keine Textdateien (oder größer als 4 MiB): Zeilen vergleicht nexplorer nur bei Text.")
        }
    }

    // Texte nebeneinander
    ListView {
        id: textAnsicht
        anchors.fill: parent
        visible: !vergleich.laeuft && fenster.art === "text"
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
        readonly property var alle: fenster.art === "text" ? fenster.daten.zeilen : []
        // Bei „Nur Unterschiede“ bleiben drei Zeilen davor und danach stehen, dazwischen ein Hinweis auf das Ausgelassene
        model: {
            if (!fenster.nurUnterschiede)
                return alle
            const behalten = new Array(alle.length).fill(false)
            for (let i = 0; i < alle.length; i++)
                if (alle[i][4] !== 0)
                    for (let k = Math.max(0, i - 3); k <= Math.min(alle.length - 1, i + 3); k++)
                        behalten[k] = true
            const aus = []
            let ausgelassen = 0
            for (let i = 0; i < alle.length; i++) {
                if (behalten[i]) {
                    if (ausgelassen)
                        aus.push([0, "", 0, "", -ausgelassen])
                    ausgelassen = 0
                    aus.push(alle[i])
                } else {
                    ausgelassen++
                }
            }
            if (ausgelassen && aus.length)
                aus.push([0, "", 0, "", -ausgelassen])
            return aus
        }
        readonly property real zifferBreite: ziffernMass.advanceWidth * Math.max(3, String(alle.length).length + 1)
        TextMetrics {
            id: ziffernMass
            font: Kirigami.Theme.fixedWidthFont
            text: "0"
        }

        // Zum nächsten (oder vorigen) Block, der anders ist
        function springen(richtung) {
            const m = model
            let i = Math.max(0, indexAt(0, contentY + 1))
            // Erst aus dem Block heraus, in dem man steht
            while (i >= 0 && i < m.length && m[i][4] > 0)
                i += richtung
            while (i >= 0 && i < m.length && !(m[i][4] > 0))
                i += richtung
            if (i < 0 || i >= m.length)
                return
            // Rückwärts an den Anfang des Blocks
            while (richtung < 0 && i > 0 && m[i - 1][4] > 0)
                i--
            positionViewAtIndex(Math.max(0, i - 2), ListView.Beginning)
        }

        delegate: Item {
            id: zeile
            required property var modelData
            readonly property int art: modelData[4]
            width: ListView.view.width
            height: Math.round(ziffernMass.height * 1.35)

            // Ausgelassene gleiche Zeilen
            QQC2.Label {
                anchors.centerIn: parent
                visible: zeile.art < 0
                text: zeile.art < 0 ? qsTr("1 gleiche Zeile|%Ln gleiche Zeilen", "", -zeile.art) : ""
                opacity: 0.7
                font: Kirigami.Theme.smallFont
            }
            Kirigami.Separator {
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter }
                visible: zeile.art < 0
                opacity: 0.4
                z: -1
            }

            Row {
                visible: zeile.art >= 0
                anchors.fill: parent
                Repeater {
                    // Links Nummer und Text der linken Datei, rechts der rechten
                    model: [[zeile.modelData[0], zeile.modelData[1], zeile.art === 1 || zeile.art === 2, Kirigami.Theme.negativeBackgroundColor],
                            [zeile.modelData[2], zeile.modelData[3], zeile.art === 1 || zeile.art === 3, Kirigami.Theme.positiveBackgroundColor]]
                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        width: zeile.width / 2
                        height: zeile.height
                        // Wo eine Seite keine Zeile hat, bleibt ein schraffiert-grauer Platz
                        color: modelData[2] ? modelData[3]
                             : zeile.art > 0 ? Qt.alpha(Kirigami.Theme.textColor, 0.04) : "transparent"
                        border.width: 0
                        Kirigami.Separator {
                            anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
                            visible: index === 0
                        }
                        QQC2.Label {
                            id: nummer
                            x: Kirigami.Units.smallSpacing
                            width: textAnsicht.zifferBreite
                            anchors.verticalCenter: parent.verticalCenter
                            horizontalAlignment: Text.AlignRight
                            text: modelData[0] > 0 ? modelData[0] : ""
                            font: Kirigami.Theme.fixedWidthFont
                            opacity: 0.7
                        }
                        QQC2.Label {
                            anchors { left: nummer.right; leftMargin: Kirigami.Units.largeSpacing; right: parent.right
                                      rightMargin: Kirigami.Units.smallSpacing; verticalCenter: parent.verticalCenter }
                            text: modelData[1].replace(/\t/g, "    ")
                            textFormat: Text.PlainText
                            font: Kirigami.Theme.fixedWidthFont
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            visible: parent.count === 0
            icon.source: "image://symbol/circle-check"
            text: qsTr("Inhaltlich gleich")
            explanation: qsTr("Die Texte unterscheiden sich höchstens in den Zeilenenden.")
        }
    }

    // Ordner: alle Einträge, eingerückt nach Tiefe
    ListView {
        id: ordnerListe
        anchors.fill: parent
        visible: !vergleich.laeuft && fenster.art === "ordner"
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        // Nur was man angeklickt hat, ist markiert (ListView setzte sonst die erste Zeile)
        property int markiert: -1
        onModelChanged: markiert = -1
        QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
        model: fenster.art !== "ordner" ? [] : fenster.gleicht ? fenster.moeglich : fenster.nurUnterschiede
            ? fenster.daten.eintraege.filter(e => e.stand !== 0) : fenster.daten.eintraege
        readonly property var standText: [qsTr("Gleich"), qsTr("Anders"), qsTr("Nur links"), qsTr("Nur rechts"),
                                         qsTr("Nicht lesbar")]
        readonly property var standFarbe: [Kirigami.Theme.disabledTextColor, Kirigami.Theme.neutralTextColor,
                                           Kirigami.Theme.negativeTextColor, Kirigami.Theme.positiveTextColor,
                                           Kirigami.Theme.negativeTextColor]

        header: Rectangle {
            width: ordnerListe.width
            height: kopfSpalte.implicitHeight + Kirigami.Units.smallSpacing * 2
            color: Kirigami.Theme.alternateBackgroundColor
            ColumnLayout {
            id: kopfSpalte
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter
                      leftMargin: Kirigami.Units.largeSpacing; rightMargin: Kirigami.Units.largeSpacing }
            Segmente {
                visible: fenster.gleicht
                enabled: !fenster.gleichtAb
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                namen: [qsTr("Von links nach rechts"), qsTr("Von rechts nach links")]
                currentIndex: fenster.nachRechts ? 0 : 1
                onCurrentIndexChanged: fenster.nachRechts = currentIndex === 0
            }
            RowLayout {
                id: kopfZeile
                Layout.fillWidth: true
                QQC2.CheckBox {
                    visible: fenster.gleicht
                    enabled: !fenster.gleichtAb && fenster.moeglich.length > 0
                    tristate: false
                    checkState: fenster.gewaehlt.length === 0 ? Qt.Unchecked
                              : fenster.gewaehlt.length === fenster.moeglich.length ? Qt.Checked : Qt.PartiallyChecked
                    nextCheckState: () => {
                        const alle = fenster.gewaehlt.length < fenster.moeglich.length
                        Qt.callLater(fenster.alleSetzen, alle)
                        return alle ? Qt.Checked : Qt.Unchecked
                    }
                    Accessible.name: qsTr("Alle")
                }
                QQC2.Label { Layout.fillWidth: true; text: qsTr("Name"); opacity: 0.7 }
                QQC2.Label { Layout.preferredWidth: Kirigami.Units.gridUnit * 6; text: qsTr("Stand"); opacity: 0.7 }
                QQC2.Label { Layout.preferredWidth: fenster.spalte; text: qsTr("Links"); opacity: 0.7 }
                QQC2.Label { Layout.preferredWidth: fenster.spalte; text: qsTr("Rechts"); opacity: 0.7 }
            }
            }
        }

        delegate: QQC2.ItemDelegate {
            id: eintrag
            required property var modelData
            required property int index
            readonly property int tiefe: modelData.pfad.split("/").length - 1
            readonly property bool oeffenbar: modelData.stand === 1 && !modelData.ordner
            width: ListView.view.width
            highlighted: ordnerListe.markiert === index
            onClicked: ordnerListe.markiert = index
            onDoubleClicked: if (oeffenbar) fenster.hinein(vergleich.links + "/" + modelData.pfad, vergleich.rechts + "/" + modelData.pfad)
            QQC2.ToolTip.text: modelData.stand === 4 ? qsTr("Ließ sich nicht lesen und ist deshalb nicht verglichen")
                               : fenster.gleicht && modelData.vl !== modelData.vr && modelData.stand === 1
                               ? qsTr("Auf einer Seite eine Verknüpfung, auf der anderen eine Datei. Nur anhaken, wenn du "
                                   + "das eine durch das andere ersetzen willst")
                               : fenster.gleicht && modelData.stand === 1 && fenster.hin(modelData) === 0
                               ? qsTr("Verschieden, aber drüben neuer oder gleich alt. Doppelklick zeigt die "
                                   + "Unterschiede")
                               : oeffenbar ? qsTr("Doppelklick zeigt die Unterschiede") : modelData.pfad
            QQC2.ToolTip.visible: hovered
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay * 2
            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing
                QQC2.CheckBox {
                    visible: fenster.gleicht
                    enabled: !fenster.gleichtAb
                    checked: fenster.an(eintrag.modelData)
                    Accessible.name: eintrag.modelData.pfad
                    onToggled: {
                        fenster.setzen(eintrag.modelData, checked)
                        checked = Qt.binding(() => fenster.an(eintrag.modelData))
                    }
                }
                Item { visible: !fenster.gleicht; implicitWidth: eintrag.tiefe * Kirigami.Units.gridUnit }
                Symbol {
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                    source: "image://symbol/" + (eintrag.modelData.ordner ? "folder" : "file")
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    // Beim Abgleichen fehlen die Ordner darüber: der ganze Weg
                    text: fenster.gleicht ? eintrag.modelData.pfad : eintrag.modelData.pfad.split("/").pop()
                    elide: Text.ElideMiddle
                }
                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 6
                    text: !fenster.gleicht ? ordnerListe.standText[eintrag.modelData.stand]
                        : eintrag.modelData.stand !== 1 ? qsTr("Neu")
                        : fenster.hin(eintrag.modelData) === 1 ? qsTr("Neuer") : qsTr("Prüfen", "Abgleichen")
                    color: eintrag.highlighted ? Kirigami.Theme.highlightedTextColor
                         : fenster.gleicht ? (fenster.hin(eintrag.modelData) === 1 ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.neutralTextColor)
                         : ordnerListe.standFarbe[eintrag.modelData.stand]
                    font.weight: eintrag.modelData.stand === 0 ? Font.Normal : Font.DemiBold
                }
                Repeater {
                    model: [[eintrag.modelData.gl, eintrag.modelData.zl, eintrag.modelData.stand !== 3, eintrag.modelData.vl],
                            [eintrag.modelData.gr, eintrag.modelData.zr, eintrag.modelData.stand !== 2, eintrag.modelData.vr]]
                    delegate: QQC2.Label {
                        required property var modelData
                        Layout.preferredWidth: fenster.spalte
                        elide: Text.ElideRight
                        opacity: 0.7
                        text: !modelData[2] ? "—" : [modelData[3] ? qsTr("Verknüpfung") : fenster.groesse(modelData[0]), fenster.zeit(modelData[1])].filter(t => t).join(" · ")
                    }
                }
            }
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            visible: parent.count === 0
            icon.source: "image://symbol/circle-check"
            text: fenster.gleicht ? qsTr("Nichts zu kopieren") : qsTr("Die Ordner sind gleich")
            explanation: fenster.gleicht ? qsTr("Was es nur drüben gibt, bleibt dort.")
                                         : qsTr("Alles darin gibt es auf beiden Seiten, Byte für Byte gleich.")
        }
    }
}
