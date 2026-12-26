// Minimieren, Maximieren und Schließen, rechts außen in der obersten Zeile des Fensters.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Row {
    id: reihe

    required property Window fenster
    readonly property bool gross: fenster.visibility === Window.Maximized || fenster.visibility === Window.FullScreen

    spacing: 2

    component Knopf: QQC2.AbstractButton {
        id: knopf
        property string zeichen: ""
        // Schließen wird beim Darüberfahren rot
        property bool rot: false

        implicitWidth: Math.round(Kirigami.Units.gridUnit * 1.75)
        implicitHeight: implicitWidth
        hoverEnabled: true
        // Die Tastatur bleibt in der Liste; dafür gibt es die Kürzel des Desktops
        focusPolicy: Qt.NoFocus
        Accessible.name: text
        QQC2.ToolTip.text: text
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay

        background: Rectangle {
            radius: Kirigami.Units.cornerRadius
            color: knopf.rot && (knopf.hovered || knopf.down) ? Qt.darker("#d9363e", knopf.down ? 1.15 : 1)
                 : Qt.alpha(Kirigami.Theme.textColor, knopf.down ? 0.16 : knopf.hovered ? 0.07 : 0)
        }
        contentItem: Item {
            Symbol {
                anchors.centerIn: parent
                width: Kirigami.Units.iconSizes.small
                height: width
                source: "image://symbol/" + knopf.zeichen
                color: knopf.rot && (knopf.hovered || knopf.down) ? "white" : Kirigami.Theme.textColor
            }
        }
    }

    Knopf {
        text: qsTr("Minimieren")
        zeichen: "chevron-down"
        onClicked: reihe.fenster.showMinimized()
    }
    Knopf {
        text: reihe.gross ? qsTr("Wiederherstellen") : qsTr("Maximieren")
        zeichen: reihe.gross ? "diamond" : "chevron-up"
        onClicked: reihe.gross ? reihe.fenster.showNormal() : reihe.fenster.showMaximized()
    }
    Knopf {
        text: qsTr("Fenster schließen")
        zeichen: "x"
        rot: true
        onClicked: reihe.fenster.close()
    }
}
