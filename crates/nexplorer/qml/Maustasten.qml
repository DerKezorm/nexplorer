// Zurück und Vor auf der Maus, für die ganze Fläche darunter. Keine MouseArea: Sie gäbe überall den Pfeil als
// Mauszeiger vor, auch auf Ziehkanten, Verweisen und Textfeldern.

import QtQuick

Item {
    id: tasten

    signal zurueck()
    signal vor()

    TapHandler {
        acceptedButtons: Qt.BackButton
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onPressedChanged: if (pressed) tasten.zurueck()
    }
    TapHandler {
        acceptedButtons: Qt.ForwardButton
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onPressedChanged: if (pressed) tasten.vor()
    }
}
