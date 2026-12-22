// Eine Gruppe in Dialogen und Einstellungen: kleine graue Überschrift, darunter eine abgerundete, leicht abgesetzte
// Karte (derselbe Ton wie die Seitenleiste). Der Inhalt steht untereinander; zwischen den Zeilen zieht die Karte eine
// feine Linie, wenn `linien` an ist.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: gruppe

    property string titel: ""
    // Breite der Bezeichnungen links (für Angabe), damit die Werte in einer Flucht stehen
    property real beschriftungsBreite: Kirigami.Units.gridUnit * 8
    property bool linien: true
    default property alias inhalt: zeilen.data

    Layout.fillWidth: true
    spacing: Kirigami.Units.smallSpacing

    QQC2.Label {
        visible: gruppe.titel !== ""
        Layout.leftMargin: Kirigami.Units.largeSpacing
        text: gruppe.titel
        font.weight: Font.DemiBold
        font.pointSize: Kirigami.Theme.defaultFont.pointSize * 0.85
        opacity: 0.7
    }

    Rectangle {
        Layout.fillWidth: true
        implicitHeight: zeilen.implicitHeight + 2 * Kirigami.Units.smallSpacing
        radius: Kirigami.Units.cornerRadius * 2.5
        color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.05))
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.06)

        ColumnLayout {
            id: zeilen
            anchors.fill: parent
            anchors.topMargin: Kirigami.Units.smallSpacing
            anchors.bottomMargin: Kirigami.Units.smallSpacing
            anchors.leftMargin: Kirigami.Units.largeSpacing * 1.5
            anchors.rightMargin: Kirigami.Units.largeSpacing * 1.5
            spacing: 0
        }

        // Feine Linien zwischen sichtbaren Zeilen
        Repeater {
            model: gruppe.linien ? zeilen.children.length : 0
            delegate: Rectangle {
                required property int index
                readonly property Item zeile: zeilen.children[index]
                // Ein Repeater ist auch ein Kind, aber ohne Höhe: zählt nicht als Zeile
                readonly property bool vorher: {
                    for (let i = 0; i < index; i++)
                        if (zeilen.children[i].visible && zeilen.children[i].height > 0)
                            return true
                    return false
                }
                visible: zeile !== null && zeile.visible && zeile.height > 0 && vorher
                x: zeilen.x
                y: zeilen.y + (zeile ? zeile.y : 0)
                width: zeilen.width
                height: 1
                color: Qt.alpha(Kirigami.Theme.textColor, 0.08)
            }
        }
    }
}
