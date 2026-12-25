// Eine Fläche, die ihren Inhalt mit Strg+Mausrad vergrößert; die Stelle unter der Maus bleibt, wo sie ist. Vergrößert
// lässt er sich mit der Maus schieben und mit dem Rad rollen. Kleiner als eingepasst wird er nicht.

import QtQuick
import QtQuick.Controls as QQC2

Item {
    id: flaeche

    property real zoom: 1
    property real hoechstens: 8
    default property alias inhalt: platz.data

    clip: true

    // Mitte: wo nichts anderes gesagt ist (Tasten)
    function zoomen(mal, x, y) {
        const neu = Math.max(1, Math.min(hoechstens, zoom * mal))
        if (neu === zoom)
            return
        const mx = x === undefined ? width / 2 : x, my = y === undefined ? height / 2 : y
        const wx = (rolle.contentX + mx) / zoom, wy = (rolle.contentY + my) / zoom
        rolle.cancelFlick()
        zoom = neu
        rolle.contentX = Math.max(0, Math.min(rolle.contentWidth - width, wx * neu - mx))
        rolle.contentY = Math.max(0, Math.min(rolle.contentHeight - height, wy * neu - my))
    }
    function zoomZurueck() {
        zoom = 1
        rolle.contentX = 0
        rolle.contentY = 0
    }

    Flickable {
        id: rolle
        anchors.fill: parent
        contentWidth: width * flaeche.zoom
        contentHeight: height * flaeche.zoom
        interactive: flaeche.zoom > 1
        boundsBehavior: Flickable.StopAtBounds
        // Das Fenster wird größer oder kleiner gezogen
        onWidthChanged: returnToBounds()
        onHeightChanged: returnToBounds()
        QQC2.ScrollBar.vertical: QQC2.ScrollBar { visible: flaeche.zoom > 1 }
        QQC2.ScrollBar.horizontal: QQC2.ScrollBar { visible: flaeche.zoom > 1 }
        Item {
            id: platz
            width: rolle.contentWidth
            height: rolle.contentHeight
        }
    }
    Zoomrad {
        anchors.fill: parent
        onGedreht: (mal, x, y) => flaeche.zoomen(mal, x, y)
    }
}
