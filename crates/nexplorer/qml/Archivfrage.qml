// Das Passwort eines Archivs. In jedem Fenster und jedem Öffnen- und Speichern-Dialog eine; es erscheint die, zu deren
// Fenster die Frage gehört.

import QtQuick
import dev.nexapps.nexplorer

Passwortfrage {
    id: frage

    // Das Fenster darum: kennt mit `gehoert` seine Ordnermodelle
    required property var fenster
    readonly property int nummer: Archivpasswort.frageNummer
    property int gezeigt: 0

    titel: qsTr("Passwort für „%1“").arg(name)
    property string name: ""
    text: qsTr("Das Archiv ist geschützt. nexplorer merkt sich das Passwort, bis du es beendest.")
    hindernis: Archivpasswort.pruefen(passwort)

    onNummerChanged: {
        uhr.stop()
        if (nummer > 0 && fenster.gehoert(Archivpasswort.frageFenster)) {
            gezeigt = nummer
            name = Archivpasswort.frageName
            fragen(Archivpasswort.frageFalsch)
        } else if (gezeigt > 0) {
            // Beantwortet: Stimmt es nicht, kommt gleich die nächste Frage; so lange bleibt das Fenster stehen
            gezeigt = 0
            if (wartet)
                uhr.start()
            else
                fertig()
        }
    }
    onAntwort: p => Archivpasswort.antworten(gezeigt, p)
    onAbgebrochen: if (gezeigt > 0) Archivpasswort.abbrechen(gezeigt)

    readonly property Timer uhr: Timer {
        interval: 350
        onTriggered: frage.fertig()
    }
}
