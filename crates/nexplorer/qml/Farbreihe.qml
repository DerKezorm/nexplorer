// Eine Reihe Farbkreise zum Anklicken und am Ende die freie Farbauswahl des Systems. `farbe` ist die gewählte
// (#rrggbb, von außen gebunden; die Reihe meldet eine Wahl nur über `gewaehlt`); eine eigene Farbe, die in der Reihe
// fehlt, steht als zusätzlicher Kreis vor dem Farbwähler.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import org.kde.kirigami as Kirigami

Flow {
    id: reihe

    // [[#rrggbb, Name], …]
    property var farben: []
    property string farbe: ""
    property string titel: qsTr("Farbe")
    signal gewaehlt(string farbe)

    spacing: Kirigami.Units.smallSpacing

    readonly property bool eigene: farbe !== "" && !farben.some(f => f[0].toLowerCase() === farbe.toLowerCase())

    component Kreis: Rectangle {
        id: kreis
        property string ton
        property string tipp
        readonly property bool an: reihe.farbe.toLowerCase() === ton.toLowerCase()
        width: Kirigami.Units.iconSizes.smallMedium + Kirigami.Units.smallSpacing
        height: width
        radius: width / 2
        color: "transparent"
        border.width: an ? 2 : 0
        border.color: ton
        Rectangle {
            anchors.centerIn: parent
            width: parent.width - 6
            height: width
            radius: width / 2
            color: kreis.ton
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)
        }
        HoverHandler {
            id: zeiger
            cursorShape: Qt.PointingHandCursor
        }
        QQC2.ToolTip.visible: zeiger.hovered && tipp !== ""
        QQC2.ToolTip.text: tipp
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        TapHandler {
            onTapped: reihe.gewaehlt(kreis.ton)
        }
    }

    Repeater {
        model: reihe.farben
        delegate: Kreis {
            required property var modelData
            ton: modelData[0]
            tipp: modelData[1]
        }
    }
    Kreis {
        visible: reihe.eigene
        ton: reihe.eigene ? reihe.farbe : "#000000"
        tipp: qsTr("Eigene Farbe")
    }
    Symbolknopf {
        icon.source: "image://symbol/palette"
        beschriftung: qsTr("Eigene Farbe …")
        onClicked: {
            wahl.selectedColor = reihe.farbe || "#3daee9"
            wahl.open()
        }
    }

    QD.ColorDialog {
        id: wahl
        title: reihe.titel
        onAccepted: {
            const c = selectedColor
            const hex = v => Math.round(v * 255).toString(16).padStart(2, "0")
            reihe.gewaehlt("#" + hex(c.r) + hex(c.g) + hex(c.b))
        }
    }
}
