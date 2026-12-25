// Strg+Mausrad als Faktor. Liegt über dem, was gezoomt wird: Eine rollende Fläche darunter nähme das Rad sonst zuerst
// und rollte. Alles andere geht hindurch.
//
// Eine Raste sind 120; feine Mausräder und Touchpads melden viele kleine Stücke davon, und die zählen auch nur so viel.

import QtQuick

Item {
    id: rad

    property real stufe: 1.2
    signal gedreht(real mal, real x, real y)

    WheelHandler {
        acceptedModifiers: Qt.ControlModifier
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: e => {
            if (e.angleDelta.y !== 0)
                rad.gedreht(Math.pow(rad.stufe, e.angleDelta.y / 120), e.x, e.y)
        }
    }
}
