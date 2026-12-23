// Ein Symbol aus dem ganzen Lucide-Satz wählen: Suchfeld (englisch und mit den gängigen deutschen Wörtern) und ein
// Raster der Treffer. Der erste Eintrag ohne Suche ist „ohne“ (leerer Name), mit eigenem Symbol und eigener Beschriftung.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

ColumnLayout {
    id: wahl

    property string symbol: ""
    // Farbe der Symbole im Raster (#rrggbb ohne #), leer: Textfarbe
    property string ton: ""
    property string ohneSymbol: "circle-off"
    property string ohneText: qsTr("Ohne Symbol")
    property real rasterhoehe: Kirigami.Units.gridUnit * 13
    signal gewaehlt(string symbol)

    spacing: Kirigami.Units.largeSpacing

    function zuruecksetzen() {
        suchfeld.text = ""
        suchfeld.forceActiveFocus()
        const stelle = raster.model.indexOf(symbol)
        raster.positionViewAtIndex(Math.max(0, stelle), GridView.Center)
    }

    Kirigami.SearchField {
        id: suchfeld
        Layout.fillWidth: true
        placeholderText: qsTr("Symbol suchen, etwa Musik, Kamera, Geld, code …")
        onTextChanged: raster.positionViewAtBeginning()
        Keys.onDownPressed: raster.forceActiveFocus()
    }

    GridView {
        id: raster
        Layout.fillWidth: true
        Layout.preferredHeight: wahl.rasterhoehe
        clip: true
        cellWidth: Kirigami.Units.iconSizes.smallMedium + Kirigami.Units.largeSpacing * 3
        cellHeight: cellWidth
        keyNavigationEnabled: true
        QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
        model: {
            const treffer = JSON.parse(Lucide.suchen(suchfeld.text))
            return suchfeld.text.trim() === "" ? [""].concat(treffer) : treffer
        }
        delegate: QQC2.ToolButton {
            id: zelle
            required property string modelData
            width: raster.cellWidth
            height: raster.cellHeight
            hoverEnabled: true
            QQC2.ToolTip.visible: hovered
            QQC2.ToolTip.text: modelData === "" ? wahl.ohneText : modelData
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            background: Rectangle {
                radius: Kirigami.Units.cornerRadius
                readonly property bool an: wahl.symbol === zelle.modelData
                color: an ? Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
                     : zelle.hovered ? Qt.alpha(Kirigami.Theme.textColor, 0.1) : "transparent"
                // Wo die Pfeiltasten gerade stehen
                readonly property bool hier: raster.activeFocus && zelle.GridView.isCurrentItem
                border.width: hier ? 2 : an ? 1 : 0
                border.color: Kirigami.Theme.highlightColor
            }
            contentItem: Item {
                Symbol {
                    anchors.centerIn: parent
                    width: Kirigami.Units.iconSizes.smallMedium
                    height: width
                    source: "image://symbol/" + (zelle.modelData === "" ? wahl.ohneSymbol : zelle.modelData)
                            + (wahl.ton ? "/" + wahl.ton : "")
                }
            }
            // `symbol` ist von außen gebunden; die Wahl geht nur als Signal hinaus
            onClicked: wahl.gewaehlt(modelData)
            Keys.onReturnPressed: clicked()
            Keys.onEnterPressed: clicked()
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: raster.count === 0
            text: qsTr("Kein Symbol für „%1“").arg(suchfeld.text)
            explanation: qsTr("Lucide benennt seine Symbole englisch; deutsch kennt die Suche nur die gängigen Wörter.")
        }
    }
}
