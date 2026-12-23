// Reiter als Segmente über die ganze Breite (wie die Ansichtsknöpfe): eine abgerundete Leiste, das gewählte Segment als
// helle Pille. `namen` sind die Beschriftungen; ein leerer Name blendet sein Segment aus.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Rectangle {
    id: segmente

    property var namen: []
    property int currentIndex: 0
    readonly property int sichtbar: namen.filter(n => n).length

    Layout.fillWidth: true
    implicitHeight: Math.round(Kirigami.Units.gridUnit * 1.9)
    radius: Kirigami.Units.cornerRadius * 2.5
    color: Qt.alpha(Kirigami.Theme.textColor, 0.07)

    RowLayout {
        anchors.fill: parent
        anchors.margins: 3
        spacing: 3
        Repeater {
            model: segmente.namen
            delegate: QQC2.AbstractButton {
                id: knopf
                required property string modelData
                required property int index
                readonly property bool an: segmente.currentIndex === index
                visible: modelData !== ""
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 1
                hoverEnabled: true
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData
                onClicked: segmente.currentIndex = index
                background: Rectangle {
                    radius: segmente.radius - 2
                    color: knopf.an ? Kirigami.Theme.backgroundColor
                         : Qt.alpha(Kirigami.Theme.textColor, knopf.hovered ? 0.05 : 0)
                    border.width: knopf.visualFocus ? 2 : knopf.an ? 1 : 0
                    border.color: knopf.visualFocus ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.1)
                    Behavior on color {
                        ColorAnimation { duration: Kirigami.Units.shortDuration }
                    }
                }
                contentItem: QQC2.Label {
                    text: knopf.modelData
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    font.weight: knopf.an ? Font.DemiBold : Font.Normal
                    opacity: knopf.an ? 1 : 0.7
                    elide: Text.ElideRight
                }
            }
        }
    }
}
