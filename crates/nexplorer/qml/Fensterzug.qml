// Die freie Fläche der Kopfzeile, wie eine Titelleiste: ziehen verschiebt das Fenster, ein Doppelklick maximiert es
// oder stellt es wieder her, ein Rechtsklick bietet das Fenstermenü. Liegt hinter den Knöpfen; was sie annehmen, kommt
// hier nicht an. (nexplorer zeichnet seine Titelleiste selbst, siehe Fenster.qml.)

import QtQuick

Item {
    id: zug

    property Window fenster: null
    signal rechtsklick()

    function umschalten() {
        if (fenster.visibility === Window.Maximized || fenster.visibility === Window.FullScreen)
            fenster.showNormal()
        else
            fenster.showMaximized()
    }

    DragHandler {
        target: null
        // Nie einem Knopf oder Feld die Maus wegnehmen
        grabPermissions: PointerHandler.ApprovesTakeOverByAnything
        onActiveChanged: if (active) zug.fenster.startSystemMove()
    }
    TapHandler {
        acceptedButtons: Qt.LeftButton
        onDoubleTapped: zug.umschalten()
    }
    TapHandler {
        acceptedButtons: Qt.RightButton
        onTapped: zug.rechtsklick()
    }
}
