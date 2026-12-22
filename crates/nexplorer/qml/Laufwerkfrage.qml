// Das Passwort eines verschlüsselten USB-Laufwerks (LUKS, BitLocker). In jedem Fenster und jedem Öffnen- und
// Speichern-Dialog eine; `fenster.geraetErwartet` sagt, ob es dieses war, das öffnen wollte.

import QtQuick
import dev.nexapps.nexplorer

Passwortfrage {
    id: frage

    required property var fenster
    property string geraet: ""
    property string name: ""

    titel: name ? qsTr("„%1“ entsperren").arg(name) : qsTr("Laufwerk entsperren")
    text: qsTr("Der Inhalt ist verschlüsselt. Beim Auswerfen sperrt nexplorer das Laufwerk wieder.")
    weiter: qsTr("Entsperren")
    merkbar: Geraete.kannMerken()

    readonly property Connections ereignisse: Connections {
        target: Geraete
        function onGesperrt(geraet, falsch) {
            if (!frage.fenster.geraetErwartet(geraet))
                return
            const g = JSON.parse(Geraete.liste()).find(x => x.geraet === geraet) || {}
            frage.geraet = geraet
            frage.name = g.name || ""
            if (!falsch)
                frage.merken = false
            frage.fragen(falsch)
        }
        function onEingehaengt(geraet, ort) {
            if (frage.opened && geraet === frage.geraet)
                frage.fertig()
        }
        function onFehler(geraet, text) {
            if (frage.opened && geraet === frage.geraet)
                frage.fertig()
        }
    }

    onAntwort: p => Geraete.entsperren(geraet, p, merken)
    onAbgebrochen: fenster.geraetAufgeben(geraet)
}
