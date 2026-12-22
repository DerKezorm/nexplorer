// Umbenennen direkt am Eintrag (F2): Enter übernimmt, Esc bricht ab, Wegklicken übernimmt.

import QtQuick
import QtQuick.Controls as QQC2

QQC2.TextField {
    id: feld

    required property var flaeche
    required property string name
    required property string pfad
    required property bool istOrdner

    // flaeche ist null, während das Feld abgebaut wird
    readonly property string hinweis: flaeche ? flaeche.modell.namePruefen(text) : ""

    text: name
    // Verliert das Feld kurz den Fokus, weil sich die Liste ändert, bleibt markiert, was markiert war
    persistentSelection: true

    // Den Stand hält die Dateiliste (umbenennEntwurf): Baut sie sich um, während jemand tippt (neue Dateien, anders
    // sortiert), geht das Feld an der neuen Stelle mit demselben Text wieder auf.
    property bool bereit: false
    function merken() {
        if (bereit && flaeche)
            flaeche.umbenennEntwurf = { name: name0, text: text, von: selectionStart, bis: selectionEnd, stelle: cursorPosition }
    }
    // Der Name, als das Umbenennen begann
    property string name0: ""
    onTextChanged: merken()
    onCursorPositionChanged: merken()

    Component.onCompleted: {
        flaeche.umbenennFeld = feld
        const alt = flaeche.umbenennEntwurf
        // Geht es nach einer Änderung der Liste wieder auf, nimmt es einem Dialog darüber nichts weg
        if (!alt || flaeche.ansicht.activeFocus)
            forceActiveFocus()
        name0 = alt ? alt.name : name
        if (alt) {
            text = alt.text
            cursorPosition = alt.stelle
            if (alt.von !== alt.bis)
                select(alt.stelle === alt.von ? alt.bis : alt.von, alt.stelle)
        } else {
            // Wie in Dolphin: nur der Name ohne Endung ist markiert
            const punkt = istOrdner ? -1 : text.lastIndexOf(".")
            select(0, punkt > 0 ? punkt : text.length)
        }
        bereit = true
        merken()
    }
    Component.onDestruction: {
        if (flaeche && flaeche.umbenennFeld === feld)
            flaeche.umbenennFeld = null
    }
    // Enter hier selbst abfangen: TextField reicht die Taste sonst an die Liste weiter, und die öffnet die Datei
    // unter dem alten Namen
    Keys.onReturnPressed: ereignis => {
        ereignis.accepted = true
        flaeche.umbenennenBeenden(true, true)
    }
    Keys.onEnterPressed: ereignis => {
        ereignis.accepted = true
        flaeche.umbenennenBeenden(true, true)
    }
    // Esc gilt erst dem Feld, nicht dem Dialog drumherum (Dateidialog.qml, Tastenkürzel gehen sonst vor)
    Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
    Keys.onEscapePressed: flaeche.umbenennenBeenden(false, true)
    // Wegklicken übernimmt; der Fokus bleibt, wo hingeklickt wurde. Ob es das war, zeigt sich erst nach dem laufenden
    // Ereignis: Auch beim Abbau verliert das Feld den Fokus.
    onActiveFocusChanged: if (!activeFocus && flaeche) Qt.callLater(flaeche.umbenennenVerlassen)

    QQC2.ToolTip.visible: hinweis.length > 0
    QQC2.ToolTip.text: hinweis
}
