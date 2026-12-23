// Werkzeugknopf mit Lucide-Symbol (image://symbol/…), schlicht wie in den nex-Apps: kein Rahmen, beim Darüberfahren,
// Drücken und Einschalten nur eine leise, abgerundete Fläche. (Der KDE-Stil zeichnet Knöpfe über QStyle und fände die
// eigenen Symbole nicht.) Der Tooltip nennt die Beschriftung und, wenn es eines gibt, das Tastenkürzel.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.ToolButton {
    id: knopf

    // Was der Knopf tut; mit `action` deren Text
    property string beschriftung: action ? action.text : ""
    property string kuerzel: ""
    // Text neben dem Symbol statt nur im Tooltip
    property bool mitText: false

    // Wohin die Tastatur nach einem Klick wieder soll (eine Funktion); mit der Tabulatortaste bleibt sie auf dem Knopf.
    // Der Klick nimmt sie zuerst dem Feld, in dem jemand tippt: Das übernimmt dann.
    property var zurueckgeben: null
    onActiveFocusChanged: if (activeFocus && zurueckgeben && focusReason === Qt.MouseFocusReason) zurueckgeben()

    // Kein Text für den Stil, sonst zeichnet er ihn anstelle des Symbols
    text: ""
    display: mitText ? QQC2.AbstractButton.TextBesideIcon : QQC2.AbstractButton.IconOnly
    Accessible.name: beschriftung

    QQC2.ToolTip.text: kuerzel ? beschriftung + " (" + qsTr(kuerzel) + ")" : beschriftung
    QQC2.ToolTip.visible: hovered && beschriftung !== "" && (!mitText || kuerzel !== "")
    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay

    padding: Kirigami.Units.smallSpacing
    leftPadding: mitText ? Kirigami.Units.largeSpacing : padding
    rightPadding: mitText ? Kirigami.Units.largeSpacing : padding

    background: Rectangle {
        implicitWidth: Math.round(Kirigami.Units.gridUnit * 1.75)
        implicitHeight: implicitWidth
        radius: Kirigami.Units.cornerRadius
        // Mit der Tabulatortaste angesprungen
        border.width: knopf.visualFocus ? 2 : 0
        border.color: Kirigami.Theme.highlightColor
        color: Qt.alpha(Kirigami.Theme.textColor,
                        knopf.down ? 0.16 : knopf.checked ? 0.12 : knopf.hovered && knopf.enabled ? 0.07 : 0)
        Behavior on color {
            ColorAnimation { duration: Kirigami.Units.shortDuration }
        }
    }

    contentItem: RowLayout {
        spacing: Kirigami.Units.smallSpacing
        opacity: knopf.enabled ? 1 : 0.4

        Symbol {
            visible: knopf.icon.source.toString() !== ""
            source: knopf.icon.source
            Layout.alignment: Qt.AlignCenter
            implicitWidth: Kirigami.Units.iconSizes.small
            implicitHeight: Kirigami.Units.iconSizes.small
        }
        QQC2.Label {
            visible: knopf.mitText && knopf.beschriftung !== ""
            textFormat: Text.PlainText
            text: knopf.beschriftung
            font: knopf.font
            elide: Text.ElideRight
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter
        }
    }
}
