// Der Rand eines Fensters ohne Rahmen vom System: eine feine Linie, und an Kanten und Ecken lässt sich die Größe
// ziehen. Maximiert ist beides weg.

import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: rand

    required property Window fenster
    // So breit ist die Kante zum Anfassen, und so weit reichen die Ecken
    readonly property int kante: 5
    readonly property int ecke: 14

    anchors.fill: parent
    // Über allem, auch über Menüs und Rückfragen
    z: 2000000
    visible: fenster.visibility === Window.Windowed

    Rectangle {
        anchors.fill: parent
        color: "transparent"
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.22)
    }

    component Griff: MouseArea {
        required property int seiten
        acceptedButtons: Qt.LeftButton
        onPressed: rand.fenster.startSystemResize(seiten)
    }

    Griff {
        seiten: Qt.TopEdge
        cursorShape: Qt.SizeVerCursor
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: rand.kante
    }
    Griff {
        seiten: Qt.BottomEdge
        cursorShape: Qt.SizeVerCursor
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: rand.kante
    }
    Griff {
        seiten: Qt.LeftEdge
        cursorShape: Qt.SizeHorCursor
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: rand.kante
    }
    Griff {
        seiten: Qt.RightEdge
        cursorShape: Qt.SizeHorCursor
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: rand.kante
    }
    // Ecken: zwei schmale Streifen je Ecke, damit sie weit reichen und trotzdem nichts dahinter verdecken
    Repeater {
        model: [
            { seiten: Qt.TopEdge | Qt.LeftEdge, links: true, oben: true, zeiger: Qt.SizeFDiagCursor },
            { seiten: Qt.TopEdge | Qt.RightEdge, links: false, oben: true, zeiger: Qt.SizeBDiagCursor },
            { seiten: Qt.BottomEdge | Qt.LeftEdge, links: true, oben: false, zeiger: Qt.SizeBDiagCursor },
            { seiten: Qt.BottomEdge | Qt.RightEdge, links: false, oben: false, zeiger: Qt.SizeFDiagCursor }
        ]
        delegate: Item {
            id: eck
            required property var modelData
            x: modelData.links ? 0 : rand.width - rand.ecke
            y: modelData.oben ? 0 : rand.height - rand.ecke
            width: rand.ecke
            height: rand.ecke
            Griff {
                seiten: eck.modelData.seiten
                cursorShape: eck.modelData.zeiger
                width: rand.ecke
                height: rand.kante
                y: eck.modelData.oben ? 0 : rand.ecke - rand.kante
            }
            Griff {
                seiten: eck.modelData.seiten
                cursorShape: eck.modelData.zeiger
                width: rand.kante
                height: rand.ecke
                x: eck.modelData.links ? 0 : rand.ecke - rand.kante
            }
        }
    }
}
