// Eine Zeile in einer Gruppe: Bezeichnung links (grau), rechts der Wert als Text oder ein eigenes Bedienelement
// (`inhalt`). Ohne Text und ohne Inhalt bleibt sie verborgen.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

RowLayout {
    id: angabe

    property string beschriftung: ""
    property string text: ""
    property int umbruch: Text.Wrap
    property bool fest: false
    default property alias inhalt: rechts.data

    readonly property real breite: {
        let p = parent
        while (p && p.beschriftungsBreite === undefined)
            p = p.parent
        return p ? p.beschriftungsBreite : Kirigami.Units.gridUnit * 8
    }

    visible: text !== "" || rechts.children.length > 0
    Layout.fillWidth: true
    Layout.minimumHeight: Kirigami.Units.gridUnit * 1.9
    spacing: Kirigami.Units.largeSpacing

    QQC2.Label {
        visible: angabe.beschriftung !== ""
        Layout.preferredWidth: angabe.breite
        // Neben Text oben in einer Flucht, neben Knöpfen und Feldern mittig
        Layout.alignment: angabe.text !== "" ? Qt.AlignTop : Qt.AlignVCenter
        Layout.topMargin: angabe.text !== "" ? Kirigami.Units.smallSpacing + 1 : 0
        textFormat: Text.PlainText
        text: angabe.beschriftung
        opacity: 0.7
        elide: Text.ElideRight
    }
    QQC2.Label {
        visible: angabe.text !== ""
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        Layout.topMargin: Kirigami.Units.smallSpacing + 1
        Layout.bottomMargin: Kirigami.Units.smallSpacing + 1
        text: angabe.text
        wrapMode: angabe.umbruch
        font.family: angabe.fest ? "monospace" : Kirigami.Theme.defaultFont.family
        textFormat: Text.PlainText
    }
    RowLayout {
        id: rechts
        visible: children.length > 0
        Layout.fillWidth: true
        Layout.topMargin: Kirigami.Units.smallSpacing / 2
        Layout.bottomMargin: Kirigami.Units.smallSpacing / 2
        spacing: Kirigami.Units.smallSpacing
    }
}
