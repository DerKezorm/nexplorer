// Maus auf einem Eintrag, gleich für Liste und Symbole: Auswahl wie in Dolphin, Doppelklick öffnet, Ziehen nach
// außen, rechte Taste öffnet das Menü. Wer neben Namen und Symbol drückt (`frei`) und zieht, zieht einen
// Auswahlrahmen auf; in den Symbolen zählt diese Stelle ganz als freie Fläche.

import QtQuick

MouseArea {
    id: maus

    required property var flaeche
    required property int index
    required property string pfad
    required property bool ausgewaehlt

    property point start
    property bool gezogen: false
    property bool nurDieseBeimLoslassen: false
    // Ob ein Punkt des Eintrags neben Name und Symbol liegt; null: nirgends
    property var frei: null
    property bool rahmenMoeglich: false
    property bool rahmenAn: false

    hoverEnabled: true
    acceptedButtons: Qt.LeftButton | Qt.RightButton

    onPressed: m => {
        const ansicht = flaeche.ansicht
        // Wer beim Umbenennen woanders hinklickt, übernimmt damit den Namen
        flaeche.umbenennenBeenden(true, false)
        ansicht.forceActiveFocus()
        if (m.button === Qt.RightButton) {
            if (!ausgewaehlt) {
                flaeche.gehe(index, false, false)
            } else {
                flaeche.aktuellSetzen(index)
                flaeche.beruehren()
            }
            flaeche.eintragsmenue((m.modifiers & Qt.ShiftModifier) !== 0)
            return
        }
        start = Qt.point(m.x, m.y)
        gezogen = false
        nurDieseBeimLoslassen = false
        rahmenAn = false
        rahmenMoeglich = frei !== null && frei(m.x, m.y)
        const strg = m.modifiers & Qt.ControlModifier
        const umschalt = m.modifiers & Qt.ShiftModifier
        // In den Symbolen ist die Lücke um einen Eintrag freie Fläche: ein Klick hebt die Auswahl auf
        if (rahmenMoeglich && flaeche.symbole) {
            if (!strg && !umschalt)
                flaeche.leeren()
            return
        }
        if (umschalt) {
            flaeche.gehe(index, true, strg)
        } else if (strg) {
            flaeche.aktuellSetzen(index)
            flaeche.ankerPfad = pfad
            flaeche.umschalten(pfad)
        } else if (!ausgewaehlt) {
            flaeche.gehe(index, false, false)
        } else {
            // Bereits ausgewählt: Mehrfachauswahl fürs Ziehen behalten, beim Loslassen nur diesen
            flaeche.aktuellSetzen(index)
            flaeche.ankerPfad = pfad
            flaeche.beruehren()
            nurDieseBeimLoslassen = true
        }
    }
    onReleased: m => {
        if (m.button === Qt.RightButton)
            return
        if (rahmenAn) {
            rahmenAn = false
            flaeche.rahmenEnde()
            return
        }
        if (rahmenMoeglich && flaeche.symbole)
            return
        if (nurDieseBeimLoslassen && !gezogen)
            flaeche.gehe(index, false, false)
        // Einfacher Klick öffnet; mit Strg oder Umschalt wird nur ausgewählt
        if (flaeche.einfacherKlick && !gezogen && !(m.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)))
            flaeche.modell.aktivieren(index)
    }
    onDoubleClicked: m => {
        // In den Symbolen ist die Lücke um einen Eintrag freie Fläche, auch beim Doppelklick
        if (flaeche.einfacherKlick || (flaeche.symbole && frei !== null && frei(m.x, m.y)))
            return
        if (m.button === Qt.LeftButton && !(m.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)))
            flaeche.modell.aktivieren(index)
    }
    onCanceled: if (rahmenAn) {
        rahmenAn = false
        flaeche.rahmenEnde()
    }
    onPositionChanged: m => {
        if (!pressed)
            return
        const weit = Math.abs(m.x - start.x) + Math.abs(m.y - start.y) >= Qt.styleHints.startDragDistance
        if (rahmenAn) {
            const p = mapToItem(flaeche.ansicht, m.x, m.y)
            flaeche.rahmenZiehen(p.x, p.y)
            return
        }
        if (rahmenMoeglich) {
            if (!weit)
                return
            rahmenAn = true
            gezogen = true
            const s = mapToItem(flaeche.ansicht, start.x, start.y)
            flaeche.rahmenBeginnen(s.x, s.y, (m.modifiers & Qt.ControlModifier) !== 0)
            const p = mapToItem(flaeche.ansicht, m.x, m.y)
            flaeche.rahmenZiehen(p.x, p.y)
            return
        }
        if (gezogen || !ausgewaehlt || !weit)
            return
        gezogen = true
        flaeche.modell.ziehen(flaeche.auswahlListe())
    }
}
