// Trennlinie rechts an einer Spalte der Spaltenansicht; daran gezogen ändert sie die Breite dieser Spalte
// (Doppelklick: wieder die übliche).

import QtQuick
import org.kde.kirigami as Kirigami

MouseArea {
    id: griff

    required property real breite
    signal gezogen(real px)
    signal losgelassen()

    width: Kirigami.Units.smallSpacing * 2
    hoverEnabled: true
    cursorShape: Qt.SplitHCursor
    preventStealing: true

    property real start
    property real anfang

    onPressed: m => {
        start = mapToItem(null, m.x, 0).x
        anfang = breite
    }
    onPositionChanged: m => {
        if (pressed)
            gezogen(Math.max(1, anfang + mapToItem(null, m.x, 0).x - start))
    }
    onReleased: losgelassen()
    onCanceled: losgelassen()
    onDoubleClicked: m => {
        const x = mapToItem(null, m.x, 0).x
        gezogen(0)
        losgelassen()
        // Zittert die Maus dabei noch, zieht sie von der neuen Breite aus
        start = x
        anfang = breite
    }

    Ziehzeiger { griff: griff }

    Rectangle {
        anchors.right: parent.right
        width: 1
        height: parent.height
        color: Kirigami.Theme.textColor
        opacity: griff.containsMouse || griff.pressed ? 0.3 : 0.1
    }
}
