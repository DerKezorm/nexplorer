// Ein eigenes Symbol für Ordner, wie im Finder: Farbe des Ordners, ein Symbol aus dem ganzen Lucide-Satz (mit Suche,
// englisch und deutsch) und seine Farbe; oder ein eigenes Bild. nexplorer zeichnet daraus ein Bild und hängt es wie
// Dolphin über `.directory` an den Ordner, Dolphin zeigt also dasselbe.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Dialogfenster {
    id: dialog

    property var modell: null
    property var pfade: []
    // Was gerade gewählt ist
    property string symbol: ""
    property string farbe: "#3daee9"
    property string symbolfarbe: ""
    property string themafarbe: "#3daee9"
    // Der Ordner hat schon etwas Eigenes (dann gibt es „Wie üblich“)
    property bool hatEigenes: false

    function zeigen(m, p) {
        modell = m
        pfade = p
        themafarbe = m.themaOrdnerfarbe()
        const jetzt = p.length > 0 ? JSON.parse(m.ordnerbildVon(p[0])) : {}
        hatEigenes = p.length > 0 && m.ordnersymbolVon(p[0]) !== ""
        symbol = jetzt.symbol || ""
        farbe = jetzt.farbe || themafarbe
        symbolfarbe = jetzt.symbolfarbe || ""
        open()
        symbolwahl.zuruecksetzen()
    }

    // Der Name des Ordners, leer bei mehreren
    readonly property string ordnername: pfade.length === 1 ? pfade[0].split("/").pop() : ""

    title: pfade.length === 1 ? qsTr("Symbol für „%1“").arg(ordnername)
                              : qsTr("Symbol für 1 Ordner|Symbol für %Ln Ordner", "", pfade.length)
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton
    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Eigenes Bild …")
            icon.source: "image://symbol/image"
            onTriggered: bildWahl.open()
        },
        Kirigami.Action {
            text: qsTr("Wie üblich")
            icon.source: "image://symbol/undo-2"
            enabled: dialog.hatEigenes
            onTriggered: {
                dialog.modell.ordnersymbolSetzen(dialog.pfade, "")
                dialog.close()
            }
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        },
        Kirigami.Action {
            text: qsTr("Übernehmen")
            icon.source: "image://symbol/check"
            onTriggered: {
                dialog.modell.ordnerbildSetzen(dialog.pfade, dialog.symbol, dialog.farbe, dialog.symbolfarbe)
                dialog.close()
            }
        }
    ]

    readonly property var farben: [
        ["#da4453", qsTr("Rot")], ["#f67400", qsTr("Orange")], ["#f4b400", qsTr("Gelb")], ["#27ae60", qsTr("Grün")],
        ["#1abc9c", qsTr("Türkis")], ["#3daee9", qsTr("Blau")], ["#2c62c4", qsTr("Dunkelblau")],
        ["#9b59b6", qsTr("Lila")], ["#e84393", qsTr("Pink")], ["#8d6e63", qsTr("Braun")], ["#95a5a6", qsTr("Grau")],
        ["#4d4d4d", qsTr("Dunkelgrau")]]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            spacing: Kirigami.Units.largeSpacing * 2

            Image {
                Layout.alignment: Qt.AlignTop
                readonly property real seite: Kirigami.Units.gridUnit * 6
                Layout.preferredWidth: seite
                Layout.preferredHeight: seite
                sourceSize.width: Math.ceil(seite * Screen.devicePixelRatio)
                sourceSize.height: Math.ceil(seite * Screen.devicePixelRatio)
                source: dialog.modell ? dialog.modell.ordnerbildVorschau(dialog.symbol, dialog.farbe, dialog.symbolfarbe) : ""
            }

            GridLayout {
                columns: 2
                columnSpacing: Kirigami.Units.largeSpacing
                rowSpacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    text: qsTr("Ordner")
                    Layout.alignment: Qt.AlignTop
                }
                Farbreihe {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 25
                    titel: qsTr("Farbe des Ordners")
                    farben: [[dialog.themafarbe, qsTr("Wie die anderen Ordner")]].concat(dialog.farben)
                    farbe: dialog.farbe
                    onGewaehlt: f => dialog.farbe = f
                }

                QQC2.Label {
                    text: qsTr("Symbol")
                    Layout.alignment: Qt.AlignTop
                }
                RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    enabled: dialog.symbol !== ""
                    opacity: enabled ? 1 : 0.4
                    // „Passend“: ein dunklerer Ton des Ordners
                    Rectangle {
                        Layout.alignment: Qt.AlignTop
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium + Kirigami.Units.smallSpacing
                        implicitHeight: implicitWidth
                        radius: width / 2
                        color: dialog.farbe
                        border.width: dialog.symbolfarbe === "" ? 2 : 0
                        border.color: Kirigami.Theme.highlightColor
                        Rectangle {
                            anchors.centerIn: parent
                            width: parent.width / 2.4
                            height: width
                            radius: width / 2
                            color: Qt.darker(dialog.farbe, 1.8)
                        }
                        HoverHandler { id: passendZeiger; cursorShape: Qt.PointingHandCursor }
                        QQC2.ToolTip.visible: passendZeiger.hovered
                        QQC2.ToolTip.text: qsTr("Passend zum Ordner")
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        TapHandler { onTapped: dialog.symbolfarbe = "" }
                    }
                    Farbreihe {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 23
                        titel: qsTr("Farbe des Symbols")
                        farben: [["#ffffff", qsTr("Weiß")], ["#232629", qsTr("Schwarz")]].concat(dialog.farben)
                        farbe: dialog.symbolfarbe
                        onGewaehlt: f => dialog.symbolfarbe = f
                    }
                }
            }
        }

        Symbolwahl {
            id: symbolwahl
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 32
            symbol: dialog.symbol
            onGewaehlt: s => dialog.symbol = s
        }
    }

    QD.FileDialog {
        id: bildWahl
        title: dialog.pfade.length === 1 ? qsTr("Bild für „%1“").arg(dialog.ordnername)
                                         : qsTr("Bild für 1 Ordner|Bild für %Ln Ordner", "", dialog.pfade.length)
        nameFilters: [qsTr("Bilder (*.png *.svg *.svgz *.jpg *.jpeg *.webp *.ico)")]
        onAccepted: {
            const u = selectedFile.toString()
            if (u.startsWith("file://")) {
                dialog.modell.ordnersymbolSetzen(dialog.pfade, decodeURIComponent(u.slice(7)))
                dialog.close()
            }
        }
    }
}
