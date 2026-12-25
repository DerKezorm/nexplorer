// Hält beim Ziehen einer Kante den Doppelpfeil. Qt nimmt den Mauszeiger immer von dem, was gerade unter der Maus liegt,
// auch bei gedrückter Taste: Ist die Maus schneller als die Kante oder über dem Anschlag, spränge er sonst auf den
// normalen Pfeil um. Deshalb liegt beim Ziehen diese Fläche über dem ganzen Fenster; sie nimmt selbst keine Maus an.

import QtQuick

MouseArea {
    required property Item griff
    property bool aktiv: griff.pressed

    parent: griff.Window.contentItem
    anchors.fill: parent
    // Mit gedrückter Taste kommt die Maus auch aus dem Fenster heraus
    anchors.margins: -10000
    z: 10000
    visible: aktiv
    acceptedButtons: Qt.NoButton
    cursorShape: Qt.SplitHCursor
}
