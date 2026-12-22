// Die Schlagworte eines Eintrags als farbige Punkte, leicht übereinander wie Karten; der Name steht im Tooltip.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Row {
    id: punkte

    // Durch Kommas getrennt, wie im Attribut
    property string namen: ""
    // Name → Farbe, aus Schlagworte.liste()
    property var farben: ({})
    // Ring um jeden Punkt in der Farbe dahinter, damit sie sich voneinander abheben
    property color rand: Kirigami.Theme.backgroundColor
    property real groesse: Math.round(Kirigami.Units.gridUnit * 0.6)

    readonly property var liste: namen ? namen.split(",") : []

    visible: liste.length > 0
    spacing: -Math.round(groesse / 3)

    Repeater {
        model: punkte.liste
        delegate: Rectangle {
            required property string modelData
            width: punkte.groesse
            height: width
            radius: width / 2
            color: punkte.farben[modelData] || "#7f8c8d"
            border.width: Math.max(1, Math.round(punkte.groesse / 6))
            border.color: punkte.rand
        }
    }

    HoverHandler {
        id: zeiger
    }
    QQC2.ToolTip.visible: zeiger.hovered
    QQC2.ToolTip.text: liste.join(", ")
    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
}
