// Der Git-Zustand eines Eintrags als ein Buchstabe, wie in den üblichen Editoren: M geändert, A neu im Index,
// U nicht verfolgt, ! Konflikt (nex-core git.rs). Ignoriertes hat kein Zeichen, es steht blasser da. Mit `plakette` als
// kleines Schild mit Rand (auf einem Symbol), sonst nur der Buchstabe in seiner Farbe (hinter dem Namen).

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Rectangle {
    id: zeichenFeld

    property string zeichen: ""
    property bool ausgewaehlt: false
    property bool plakette: false

    readonly property color farbe: zeichen === "M" ? Kirigami.Theme.neutralTextColor
                                 : zeichen === "!" ? Kirigami.Theme.negativeTextColor
                                 : Kirigami.Theme.positiveTextColor
    readonly property string erklaerung: zeichen === "M" ? qsTr("Geändert (Git)")
                                       : zeichen === "A" ? qsTr("Neu, zum Commit vorgemerkt (Git)")
                                       : zeichen === "U" ? qsTr("Nicht verfolgt (Git)")
                                       : zeichen === "!" ? qsTr("Konflikt beim Zusammenführen (Git)") : ""

    visible: zeichen !== "" && zeichen !== "I"
    implicitWidth: plakette ? Math.max(implicitHeight, buchstabe.implicitWidth + 4) : buchstabe.implicitWidth
    implicitHeight: plakette ? buchstabe.implicitHeight + 1 : buchstabe.implicitHeight
    width: implicitWidth
    height: implicitHeight
    radius: plakette ? height / 2 : 0
    color: plakette ? farbe : "transparent"
    border.width: plakette ? 1 : 0
    border.color: ausgewaehlt ? Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor

    QQC2.Label {
        id: buchstabe
        anchors.centerIn: parent
        text: zeichenFeld.zeichen
        font.weight: Font.Bold
        font.pointSize: Kirigami.Theme.smallFont.pointSize
        color: zeichenFeld.plakette ? Kirigami.Theme.backgroundColor
             : zeichenFeld.ausgewaehlt ? Kirigami.Theme.highlightedTextColor : zeichenFeld.farbe
    }

    HoverHandler {
        id: zeichenMaus
    }
    QQC2.ToolTip.text: erklaerung
    QQC2.ToolTip.visible: zeichenMaus.hovered && erklaerung !== ""
    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
}
