// In den gemerkten Dateinamen eines Netzlaufwerks suchen, auch wenn es gerade nicht verbunden ist („Dateinamen merken“).
// Die Treffer erscheinen im Fenster wie bei jeder Suche.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Frage {
    id: frage

    property var laufwerk: ({})
    property var angaben: ({})
    signal gesucht(string ort, string text)

    zeichen: "search"
    titel: qsTr("In „%1“ suchen").arg(laufwerk.name || "")
    text: qsTr("Aus den gemerkten Dateinamen, auch ohne Verbindung. Stand: %1.").arg(angaben.stand || "")

    function zeigen(e) {
        laufwerk = e
        angaben = JSON.parse(Namen.angaben(e.id))
        feld.text = ""
        open()
    }
    function los() {
        if (feld.text.trim() === "")
            return
        close()
        gesucht(angaben.ort, feld.text.trim())
    }
    onOpened: feld.forceActiveFocus()

    QQC2.TextField {
        id: feld
        Layout.fillWidth: true
        placeholderText: qsTr("Name oder ein Teil davon")
        onAccepted: frage.los()
    }
    knoepfe: [
        Kirigami.Action {
            text: qsTr("Suchen")
            icon.source: "image://symbol/search"
            enabled: feld.text.trim() !== ""
            onTriggered: frage.los()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: frage.close()
        }
    ]
}
