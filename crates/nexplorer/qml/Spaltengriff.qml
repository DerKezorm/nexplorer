// Trennlinie rechts an einer Spalte der Spaltenansicht; daran gezogen ändert sie die Breite aller Spalten
// (Doppelklick: wieder die übliche). `teiler`: wie viele gleich breite Spalten links der Linie mitwachsen, damit die
// Linie unter dem Mauszeiger bleibt.

import QtQuick
import org.kde.kirigami as Kirigami

MouseArea {
    id: griff

    required property real breite
    property real teiler: 1
    signal gezogen(real px)
    signal losgelassen()

    width: Kirigami.Units.smallSpacing * 2
    hoverEnabled: true
    cursorShape: Qt.SplitHCursor
    preventStealing: true

    property real start
    property real anfang
    property real anfangsTeiler: 1

    onPressed: m => {
        start = mapToItem(null, m.x, 0).x
        anfang = breite
        anfangsTeiler = Math.max(1, teiler)
    }
    onPositionChanged: m => {
        if (pressed)
            gezogen(Math.max(Kirigami.Units.gridUnit * 8, anfang + (mapToItem(null, m.x, 0).x - start) / anfangsTeiler))
    }
    onReleased: losgelassen()
    onCanceled: losgelassen()
    onDoubleClicked: { gezogen(0); losgelassen() }

    Rectangle {
        anchors.right: parent.right
        width: 1
        height: parent.height
        color: Kirigami.Theme.textColor
        opacity: griff.containsMouse || griff.pressed ? 0.3 : 0.1
    }
}
