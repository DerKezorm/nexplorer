// Ein Ziel beim Ziehen eines Tabs (Anordnung.qml): ein kleines Feld mit einem Bild davon, wo der Tab landet. Im
// Kreuz eines Bereichs die Hälfte (`seite` l, r, t, b) oder alles (c), am Fensterrand ein Drittel ganz außen, auf
// einer Naht ein Streifen in der Mitte. Unter dem Zeiger in der Akzentfarbe.

import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.ShadowedRectangle {
    id: ziel

    // kreuz, rand oder naht
    property string art: "kreuz"
    // l, r, t, b; im Kreuz auch c (die Mitte)
    property string seite: "c"
    // Bei einer Naht: senkrecht (Bereiche nebeneinander) oder waagerecht
    property bool senkrecht: true
    property bool an: false

    readonly property color akzent: Kirigami.Theme.highlightColor
    readonly property color hell: Kirigami.Theme.highlightedTextColor

    radius: Kirigami.Units.cornerRadius * 2
    color: an ? akzent : Qt.alpha(Kirigami.Theme.backgroundColor, 0.94)
    border.width: 1
    border.color: an ? hell : Qt.alpha(akzent, 0.45)
    shadow.size: Kirigami.Units.largeSpacing
    shadow.yOffset: 2
    shadow.color: Qt.rgba(0, 0, 0, 0.3)

    Rectangle {
        id: bild
        anchors { fill: parent; margins: Math.max(3, Math.round(Kirigami.Units.smallSpacing * 1.2)) }
        radius: 2
        color: "transparent"
        border.width: 1
        border.color: ziel.an ? ziel.hell : Qt.alpha(ziel.akzent, 0.65)
        clip: true

        // Was der Tab bekommt
        Rectangle {
            readonly property real teil: ziel.art === "rand" ? 0.34 : 0.5
            color: ziel.an ? ziel.hell : Qt.alpha(ziel.akzent, 0.7)
            x: ziel.art === "naht" ? (ziel.senkrecht ? bild.width * 0.34 : 0)
               : ziel.seite === "r" ? bild.width * (1 - teil) : 0
            y: ziel.art === "naht" ? (ziel.senkrecht ? 0 : bild.height * 0.34)
               : ziel.seite === "b" ? bild.height * (1 - teil) : 0
            width: ziel.art === "naht" ? (ziel.senkrecht ? bild.width * 0.32 : bild.width)
                   : ziel.seite === "l" || ziel.seite === "r" ? bild.width * teil : bild.width
            height: ziel.art === "naht" ? (ziel.senkrecht ? bild.height : bild.height * 0.32)
                    : ziel.seite === "t" || ziel.seite === "b" ? bild.height * teil : bild.height
        }
    }

    Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
}
