// Ein Bereich der Anordnung (Anordnung.qml): ein Rechteck mit seiner Tab-Leiste oben. Die Seite darunter legt die
// Anordnung selbst hinein, damit sie beim Umzug eines Tabs nicht neu entsteht.

import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: bereich

    required property var anordnung
    required property var fenster
    property string bid: ""

    readonly property var r: (anordnung.flaechen.bereiche && anordnung.flaechen.bereiche[bid]) || { x: 0, y: 0, w: 0, h: 0 }
    readonly property bool aktiv: anordnung.aktiv === bid
    // Für das Ziehen eines Tabs: wo in der Leiste er landet
    readonly property alias leiste: leiste

    x: r.x
    y: r.y
    width: r.w
    height: r.h
    z: 2

    Tableiste {
        id: leiste
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: bereich.anordnung.tabHoehe
        anordnung: bereich.anordnung
        fenster: bereich.fenster
        bid: bereich.bid
        aktiv: bereich.aktiv
    }
}
