// Statistik eines Ordners in einem eigenen Fenster: wie groß, woraus (nach Art und Endung), was darin am meisten Platz
// braucht, die größten Dateien und wie alt das ist. Ein Klick auf einen Unterordner zeigt dessen Statistik („Zurück“
// führt wieder hinauf), „Im Ordner zeigen“ deckt eine Datei im Hauptfenster auf.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    property string heim: ""
    // Frühere Ordner (für „Zurück“)
    property var stapel: []
    // Im Hauptfenster: eine Datei ausgewählt in ihrem Ordner zeigen, einen Ordner öffnen
    signal zeigen(string pfad)
    signal oeffnen(string ordner)

    readonly property var daten: statistik.ergebnis ? JSON.parse(statistik.ergebnis) : null
    readonly property var artNamen: [qsTr("Bilder"), qsTr("Videos"), qsTr("Musik"), qsTr("Dokumente"), qsTr("Archive"),
        qsTr("Code"), qsTr("Andere")]
    readonly property var artSymbole: ["image", "film", "music", "file-text", "file-archive", "file-code", "file"]
    // Feste Farben, die hell wie dunkel zu unterscheiden sind; „Andere“ grau
    readonly property var artFarben: ["#e5a50a", "#e5484d", "#9b5de5", "#3e8ed0", "#a1785c", "#12a594",
                                      Qt.alpha(Kirigami.Theme.textColor, 0.35)]
    readonly property var alterNamen: [qsTr("Letzte 7 Tage"), qsTr("Letzte 30 Tage"), qsTr("Letztes Jahr"),
        qsTr("Letzte 5 Jahre"), qsTr("Älter")]

    width: Kirigami.Units.gridUnit * 46
    height: Kirigami.Units.gridUnit * 44
    minimumWidth: Kirigami.Units.gridUnit * 30
    minimumHeight: Kirigami.Units.gridUnit * 20
    color: Kirigami.Theme.backgroundColor
    title: qsTr("Statistik: %1").arg(name(statistik.ordner))

    function name(p) {
        return p ? (p.split("/").pop() || "/") : ""
    }
    function kurz(p) {
        return heim && (p === heim || p.startsWith(heim + "/")) ? "~" + p.slice(heim.length) : p
    }
    function groesse(b) {
        return Qt.locale().formattedDataSize(b, 1)
    }
    function anteil(b) {
        const g = daten ? daten.bytes : 0
        if (!g)
            return ""
        const p = b * 100 / g
        return p > 0 && p < 1 ? qsTr("< 1 %") : qsTr("%1 %").arg(Math.round(p))
    }
    function dateienText(n) {
        return qsTr("1 Datei|%Ln Dateien", "", n)
    }

    function erheben(ordner) {
        stapel = []
        statistik.starten(ordner)
        show()
        raise()
        requestActivate()
    }
    function hinein(ordner) {
        stapel = stapel.concat([statistik.ordner])
        statistik.starten(ordner)
    }
    function zurueck() {
        const o = stapel[stapel.length - 1]
        stapel = stapel.slice(0, -1)
        statistik.starten(o)
    }

    Statistik {
        id: statistik
    }
    onClosing: statistik.abbrechen()

    Shortcut {
        sequences: [StandardKey.Close, "Escape"]
        onActivated: fenster.close()
    }
    Shortcut {
        sequences: ["Alt+Left", "Backspace"]
        enabled: fenster.stapel.length > 0
        onActivated: fenster.zurueck()
    }
    Shortcut {
        sequences: [StandardKey.Refresh]
        onActivated: statistik.starten(statistik.ordner)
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
            Symbol {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
                source: "image://symbol/folder"
            }
            QQC2.Label {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                text: fenster.kurz(statistik.ordner)
                font.weight: Font.DemiBold
                elide: Text.ElideMiddle
            }
            Symbolknopf {
                icon.source: "image://symbol/folder-open"
                beschriftung: qsTr("Im Hauptfenster öffnen")
                onClicked: fenster.oeffnen(statistik.ordner)
            }
            Symbolknopf {
                icon.source: "image://symbol/refresh-cw"
                beschriftung: qsTr("Neu zählen")
                kuerzel: "F5"
                onClicked: statistik.starten(statistik.ordner)
            }
        }
    }

    // Läuft noch
    ColumnLayout {
        anchors.centerIn: parent
        visible: statistik.laeuft
        spacing: Kirigami.Units.largeSpacing
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: statistik.laeuft
        }
        QQC2.Label {
            Layout.alignment: Qt.AlignHCenter
            text: statistik.dateien > 0
                ? qsTr("%1, %2 …").arg(fenster.dateienText(statistik.dateien)).arg(fenster.groesse(statistik.bytes))
                : qsTr("Zähle …")
            font.features: { "tnum": 1 }
        }
        QQC2.Button {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("Abbrechen")
            onClicked: statistik.abbrechen()
        }
    }

    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.gridUnit * 4
        visible: !statistik.laeuft && statistik.fehler !== ""
        icon.source: "image://symbol/circle-alert"
        text: qsTr("Keine Statistik")
        explanation: Darstellung.klartext(statistik.fehler)
    }

    QQC2.ScrollView {
        id: rollen
        anchors.fill: parent
        visible: !statistik.laeuft && fenster.daten !== null
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            id: spalte
            width: rollen.availableWidth
            spacing: Kirigami.Units.gridUnit
            readonly property real rand: Kirigami.Units.gridUnit
            readonly property var d: fenster.daten

            Item { implicitHeight: Kirigami.Units.smallSpacing }

            // Gesamt
            ColumnLayout {
                Layout.leftMargin: spalte.rand
                Layout.rightMargin: spalte.rand
                spacing: 0
                QQC2.Label {
                    text: spalte.d ? fenster.groesse(spalte.d.bytes) : ""
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 2
                    font.weight: Font.DemiBold
                }
                QQC2.Label {
                    text: !spalte.d ? "" : qsTr("%1 in %2").arg(fenster.dateienText(spalte.d.dateien))
                        .arg(qsTr("1 Ordner|%Ln Ordnern", "", spalte.d.ordner))
                    opacity: 0.7
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    visible: text !== ""
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.neutralTextColor
                    text: {
                        const d = spalte.d
                        if (!d)
                            return ""
                        const teile = []
                        if (d.unlesbar)
                            teile.push(qsTr("1 Element war nicht lesbar|%Ln Elemente waren nicht lesbar", "",
                                            d.unlesbar))
                        if (d.uebersprungen)
                            teile.push(qsTr("1 Netzfreigabe oder Systembereich nicht mitgezählt|"
                                            + "%Ln Netzfreigaben oder Systembereiche nicht mitgezählt", "",
                                            d.uebersprungen))
                        return teile.join(" · ")
                    }
                }
            }

            // Nach Art: ein Balken, darunter die Legende
            ColumnLayout {
                Layout.leftMargin: spalte.rand
                Layout.rightMargin: spalte.rand
                visible: spalte.d && spalte.d.bytes > 0
                spacing: Kirigami.Units.smallSpacing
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
                                width: spalte.d.bytes ? parent.width * modelData[0] / spalte.d.bytes : 0
                                height: parent.height
                                color: fenster.artFarben[index]
                            }
                        }
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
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
                                text: fenster.groesse(modelData[0]) + " · " + fenster.anteil(modelData[0])
                                opacity: 0.7
                                QQC2.ToolTip.text: fenster.dateienText(modelData[1])
                                QQC2.ToolTip.visible: artHover.hovered
                                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                HoverHandler { id: artHover }
                            }
                        }
                    }
                }
            }

            // Was am meisten Platz braucht
            Abschnitt {
                titel: qsTr("Am größten darin")
                visible: spalte.d && spalte.d.inhalt.length > 0
                Repeater {
                    model: spalte.d ? spalte.d.inhalt.slice(0, 20) : []
                    delegate: Balkenzeile {
                        required property var modelData
                        symbol: modelData[1] ? "folder" : "file"
                        name: modelData[0]
                        bytes: modelData[2]
                        nebenbei: modelData[1] ? fenster.dateienText(modelData[3]) : ""
                        hinweis: modelData[1] ? qsTr("Statistik dieses Ordners") : qsTr("Im Ordner zeigen")
                        onGewaehlt: {
                            const pfad = statistik.ordner.replace(/\/$/, "") + "/" + modelData[0]
                            if (modelData[1])
                                fenster.hinein(pfad)
                            else
                                fenster.zeigen(pfad)
                        }
                    }
                }
                QQC2.Label {
                    visible: spalte.d && spalte.d.inhalt.length > 20
                    text: visible ? qsTr("und 1 weitere|und %Ln weitere", "", spalte.d.inhalt.length - 20) : ""
                    opacity: 0.7
                }
            }

            // Die größten Dateien, auch tief darin
            Abschnitt {
                titel: qsTr("Größte Dateien")
                visible: spalte.d && spalte.d.groesste.length > 0
                Repeater {
                    model: spalte.d ? spalte.d.groesste.slice(0, 15) : []
                    delegate: Balkenzeile {
                        required property var modelData
                        readonly property string rel: modelData[0].slice(statistik.ordner.replace(/\/$/, "").length + 1)
                        symbol: "file"
                        name: rel.split("/").pop()
                        nebenbei: rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : ""
                        bytes: modelData[1]
                        bezug: spalte.d.groesste[0][1]
                        hinweis: qsTr("Im Ordner zeigen")
                        onGewaehlt: fenster.zeigen(modelData[0])
                    }
                }
            }

            // Alter und Endungen nebeneinander, schmal untereinander
            GridLayout {
                Layout.fillWidth: true
                columns: spalte.width > Kirigami.Units.gridUnit * 36 ? 2 : 1
                columnSpacing: 0
                rowSpacing: Kirigami.Units.gridUnit
                Abschnitt {
                    titel: qsTr("Zuletzt geändert")
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    visible: spalte.d && spalte.d.dateien > 0
                    Repeater {
                        model: spalte.d ? spalte.d.alter : []
                        delegate: Balkenzeile {
                            required property var modelData
                            required property int index
                            name: fenster.alterNamen[index]
                            bytes: modelData[0]
                            bezug: spalte.d.bytes
                            nebenbei: fenster.dateienText(modelData[1])
                            enabled: modelData[1] > 0
                        }
                    }
                }
                Abschnitt {
                    titel: qsTr("Nach Endung")
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    visible: spalte.d && spalte.d.endungen.length > 0
                    Repeater {
                        model: spalte.d ? spalte.d.endungen : []
                        delegate: Balkenzeile {
                            required property var modelData
                            name: modelData[0] ? "." + modelData[0] : qsTr("ohne Endung")
                            bytes: modelData[1]
                            bezug: spalte.d.bytes
                            nebenbei: fenster.dateienText(modelData[2])
                        }
                    }
                }
            }

            Item { implicitHeight: Kirigami.Units.largeSpacing }
        }
    }

    // Überschrift mit Zeilen darunter
    component Abschnitt: ColumnLayout {
        property string titel
        default property alias inhalt: zeilen.data
        Layout.fillWidth: true
        Layout.leftMargin: Kirigami.Units.gridUnit
        Layout.rightMargin: Kirigami.Units.gridUnit
        spacing: Kirigami.Units.smallSpacing
        QQC2.Label {
            text: parent.titel
            font.weight: Font.DemiBold
            opacity: 0.75
        }
        ColumnLayout {
            id: zeilen
            Layout.fillWidth: true
            spacing: 0
        }
    }

    // Eine Zeile mit Name, Größe und einem Balken im Verhältnis zum Größten (oder zu `bezug`)
    component Balkenzeile: QQC2.ItemDelegate {
        id: zeile
        property string symbol: ""
        property string name
        property string nebenbei: ""
        property real bytes
        property real bezug: fenster.daten && fenster.daten.inhalt.length ? Math.max(1, fenster.daten.inhalt[0][2]) : 1
        property string hinweis: ""
        signal gewaehlt()
        Layout.fillWidth: true
        hoverEnabled: hinweis !== ""
        down: false
        topPadding: Kirigami.Units.smallSpacing
        bottomPadding: Kirigami.Units.smallSpacing
        leftPadding: Kirigami.Units.smallSpacing
        rightPadding: Kirigami.Units.smallSpacing
        onClicked: if (hinweis) gewaehlt()
        QQC2.ToolTip.text: hinweis
        QQC2.ToolTip.visible: hovered && hinweis !== ""
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay * 2
        contentItem: ColumnLayout {
            spacing: Kirigami.Units.smallSpacing / 2
            RowLayout {
                spacing: Kirigami.Units.smallSpacing
                Symbol {
                    visible: zeile.symbol !== ""
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                    source: zeile.symbol ? "image://symbol/" + zeile.symbol : ""
                }
                // Der Name geht vor, der Nebentext (Ort, Zahl der Dateien) nimmt den Rest
                QQC2.Label {
                    textFormat: Text.PlainText
                    text: zeile.name
                    elide: Text.ElideMiddle
                    Layout.maximumWidth: zeile.availableWidth * 0.55
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    text: zeile.nebenbei
                    elide: Text.ElideMiddle
                    opacity: 0.7
                }
                QQC2.Label {
                    text: fenster.groesse(zeile.bytes)
                    font.features: { "tnum": 1 }
                }
                QQC2.Label {
                    Layout.preferredWidth: anteilMass.advanceWidth
                    horizontalAlignment: Text.AlignRight
                    text: fenster.anteil(zeile.bytes)
                    opacity: 0.7
                    font.features: { "tnum": 1 }
                    TextMetrics { id: anteilMass; text: "< 100 %" }
                }
            }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: Math.max(2, Kirigami.Units.smallSpacing * 0.75)
                radius: height / 2
                color: Qt.alpha(Kirigami.Theme.textColor, 0.07)
                Rectangle {
                    width: zeile.bezug > 0 ? Math.max(zeile.bytes > 0 ? height : 0, parent.width * Math.min(1, zeile.bytes / zeile.bezug)) : 0
                    height: parent.height
                    radius: parent.radius
                    color: Kirigami.Theme.highlightColor
                    opacity: zeile.enabled ? 0.85 : 0.3
                }
            }
        }
    }
}
