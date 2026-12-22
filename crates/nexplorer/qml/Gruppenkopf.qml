// Kopf einer Gruppe beim Gruppieren (Details und Symbole): Pfeil, Name, Anzahl, darunter eine feine Linie.
// Ein Klick klappt die Gruppe ein oder aus.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Item {
    id: kopf

    property string name: ""
    property int anzahl: 0
    property bool zu: false
    signal umschalten()

    implicitHeight: Math.round(Kirigami.Units.gridUnit * 2)

    RowLayout {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: linie.top
        anchors.leftMargin: Kirigami.Units.largeSpacing
        anchors.rightMargin: Kirigami.Units.largeSpacing
        anchors.bottomMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.smallSpacing

        Symbol {
            source: "image://symbol/" + (kopf.zu ? "chevron-right" : "chevron-down")
            implicitWidth: Kirigami.Units.iconSizes.small
            implicitHeight: implicitWidth
            opacity: maus.containsMouse ? 1 : 0.6
        }
        QQC2.Label {
            textFormat: Text.PlainText
            text: kopf.name
            font.weight: Font.DemiBold
            elide: Text.ElideRight
            Layout.maximumWidth: kopf.width * 0.7
        }
        QQC2.Label {
            text: kopf.anzahl
            opacity: 0.7
        }
        Item { Layout.fillWidth: true }
    }
    Rectangle {
        id: linie
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: Kirigami.Units.largeSpacing
        anchors.rightMargin: Kirigami.Units.largeSpacing
        height: 1
        color: Kirigami.Theme.textColor
        opacity: 0.15
    }
    MouseArea {
        id: maus
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: kopf.umschalten()
    }
    Accessible.role: Accessible.Button
    Accessible.name: (zu ? qsTr("%2, %1, eingeklappt") : "%2, %1").arg(anzahl).arg(name)
}
