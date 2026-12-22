// Trennlinie in Menüs: fein und eingerückt wie im Finder. Unsichtbar nimmt sie keinen Platz.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

QQC2.MenuSeparator {
    height: visible ? implicitHeight : 0
    leftPadding: Kirigami.Units.smallSpacing * 3
    rightPadding: Kirigami.Units.smallSpacing * 3
    topPadding: Kirigami.Units.smallSpacing
    bottomPadding: Kirigami.Units.smallSpacing
    contentItem: Rectangle {
        implicitHeight: 1
        color: Qt.alpha(Kirigami.Theme.textColor, 0.12)
    }
}
