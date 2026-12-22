// Ein Foto aus mehreren Dateien („RAW+JPG“, nex-core fotogruppe.rs): Zeile und Symbol stehen für alle zusammen, und
// dieses Schild sagt es. Unter der Maus stehen die Namen der Dateien. Mit `plakette` deckend, auf einem Bild.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Rectangle {
    id: schild

    property string zeichen: ""
    // Ein Name je Zeile
    property string dateien: ""
    property bool ausgewaehlt: false
    property bool plakette: false

    readonly property color farbe: ausgewaehlt && !plakette ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor

    visible: zeichen !== ""
    implicitWidth: schrift.implicitWidth + 2 * Kirigami.Units.smallSpacing
    implicitHeight: schrift.implicitHeight + 1
    width: implicitWidth
    height: implicitHeight
    radius: Kirigami.Units.cornerRadius
    color: plakette ? Kirigami.Theme.backgroundColor : Qt.alpha(farbe, 0.08)
    border.width: 1
    border.color: Qt.alpha(farbe, 0.35)

    QQC2.Label {
        id: schrift
        anchors.centerIn: parent
        text: schild.zeichen
        textFormat: Text.PlainText
        font.weight: Font.DemiBold
        font.pointSize: Kirigami.Theme.smallFont.pointSize * 0.9
        color: schild.farbe
    }

    HoverHandler {
        id: maus
    }
    // Als eigenes Element, weil der gemeinsame Hinweis von Qt Dateinamen als HTML läse
    QQC2.ToolTip {
        id: hinweis
        visible: maus.hovered && schild.dateien !== ""
        delay: Kirigami.Units.toolTipDelay
        contentItem: QQC2.Label {
            text: qsTr("Ein Foto, eine Datei:|Ein Foto, %Ln Dateien:", "", schild.dateien.split("\n").length)
                  + "\n" + schild.dateien
            textFormat: Text.PlainText
        }
    }
}
