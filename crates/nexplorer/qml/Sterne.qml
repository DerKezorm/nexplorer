// Bewertung mit fünf Sternen und halben Sternen (0 bis 10), wie Dolphin sie speichert. Ein Klick auf die linke
// Hälfte eines Sterns gibt einen halben, auf die rechte einen ganzen; ein Klick auf den jetzigen Wert nimmt ihn zurück.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Row {
    id: sterne

    property int wert: 0
    property bool aenderbar: true
    property real groesse: Kirigami.Units.iconSizes.smallMedium
    // Unter der Maus: so würde es nach dem Klick aussehen (-1: keine Maus)
    property int vorschau: -1
    readonly property color farbe: "#f0b400"

    signal gewaehlt(int wert)

    spacing: 2
    Accessible.role: Accessible.Slider
    Accessible.name: qsTr("Bewertung")
    Accessible.description: wert === 0 ? qsTr("keine", "Sterne")
        : qsTr("%1 von 5 Sternen").arg((wert / 2).toLocaleString(Qt.locale(), "f", wert % 2))

    Repeater {
        model: 5
        delegate: Item {
            id: stern
            required property int index
            readonly property int zeigt: sterne.vorschau >= 0 ? sterne.vorschau : sterne.wert
            // 0, halb oder ganz gefüllt
            readonly property real fuellung: Math.max(0, Math.min(2, stern.zeigt - 2 * index)) / 2
            width: sterne.groesse
            height: sterne.groesse

            Text {
                anchors.centerIn: parent
                text: "★"
                font.pixelSize: sterne.groesse
                color: Qt.alpha(Kirigami.Theme.textColor, 0.18)
            }
            Item {
                anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                width: parent.width * stern.fuellung
                clip: true
                Text {
                    x: (stern.width - width) / 2
                    anchors.verticalCenter: parent.verticalCenter
                    text: "★"
                    font.pixelSize: sterne.groesse
                    color: sterne.farbe
                    opacity: sterne.vorschau >= 0 ? 0.7 : 1
                }
            }
            MouseArea {
                anchors.fill: parent
                enabled: sterne.aenderbar
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                function wertBei(x) {
                    return 2 * stern.index + (x < width / 2 ? 1 : 2)
                }
                onPositionChanged: m => sterne.vorschau = wertBei(m.x)
                onExited: sterne.vorschau = -1
                onClicked: m => {
                    const w = wertBei(m.x)
                    sterne.vorschau = -1
                    sterne.gewaehlt(w === sterne.wert ? 0 : w)
                }
            }
        }
    }
}
