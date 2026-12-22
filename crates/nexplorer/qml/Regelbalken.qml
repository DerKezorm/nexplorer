// „5 Dateien passen zu deinen Regeln · Vorschläge ansehen“ über der Liste: Hat der gezeigte Ordner Regeln
// (Regelfenster.qml), sieht nexplorer beim Öffnen und bei jeder Änderung im Hintergrund nach, was sie täten. Geschehen
// tut nichts, bevor es jemand im Fenster bestätigt (Vorschlagsfenster.qml).

import QtQuick
import QtQuick.Window
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Kirigami.InlineMessage {
    id: balken

    required property var seite
    readonly property var modell: seite.modell
    // Nur, wo wirklich ein Ordner zu sehen ist
    readonly property string ordner: !seite.dialog && seite.visible && !seite.netzwerkOffen && modell.suche === ""
        && !modell.papierkorb && modell.archiv === "" && modell.schublade <= 0 && !modell.admin ? modell.ordner : ""
    property var vorschlaege: []
    // Was hier schon weggeklickt wurde: kommt erst wieder, wenn etwas Neues dazukommt oder der Ordner neu aufgeht
    property var gesehen: ({})
    // Wie oft hintereinander nur wegen halber Dateien nachgesehen wurde
    property int male: 0

    visible: ordner !== "" && vorschlaege.some(v => !gesehen[v.merkwort])
    type: Kirigami.MessageType.Information
    icon.source: "image://symbol/wand-sparkles"
    text: vorschlaege.length === 1 ? "1 Datei passt zu deinen Regeln" : vorschlaege.length + " Dateien passen zu deinen Regeln"
    actions: [
        Kirigami.Action {
            text: "Vorschläge ansehen"
            icon.source: "image://symbol/list-checks"
            onTriggered: balken.ansehen()
        },
        Kirigami.Action {
            text: "Nicht jetzt"
            icon.source: "image://symbol/x"
            onTriggered: balken.wegklicken()
        }
    ]

    function wegklicken() {
        const g = {}
        for (const v of vorschlaege)
            g[v.merkwort] = true
        gesehen = g
    }
    function ansehen() {
        fensterLader.active = true
        fensterLader.item.transientParent = seite.Window.window
        fensterLader.item.zeigen(ordner, vorschlaege)
    }
    function regelnZeigen(pfad) {
        regelLader.active = true
        regelLader.item.transientParent = seite.Window.window
        regelLader.item.zeigen(pfad)
    }

    function nachsehen(gleich) {
        spaeter.stop()
        if (ordner === "" || !Ordnerregeln.hat(ordner)) {
            bald.stop()
            vorschlaege = []
        } else if (!bald.running) {
            // Läuft schon: nicht neu beginnen, sonst käme es neben einem laufenden Download nie dran
            bald.interval = gleich ? 300 : 3000
            bald.start()
        }
    }
    onOrdnerChanged: {
        bald.stop()
        vorschlaege = []
        gesehen = {}
        male = 0
        nachsehen(true)
    }
    Component.onCompleted: nachsehen(true)

    Timer {
        id: bald
        onTriggered: if (balken.ordner !== "") Ordnerregeln.nachsehen(balken.ordner)
    }
    Timer {
        id: spaeter
        onTriggered: {
            balken.male++
            if (balken.ordner !== "")
                Ordnerregeln.nachsehen(balken.ordner)
        }
    }
    Connections {
        target: balken.modell
        function onListeGesetzt() {
            balken.male = 0
            balken.nachsehen(false)
        }
    }
    Connections {
        target: Ordnerregeln
        function onStandChanged() {
            balken.nachsehen(true)
        }
        function onVorgeschlagen(ordner, liste, warten) {
            if (ordner !== balken.ordner)
                return
            balken.vorschlaege = JSON.parse(liste)
            // Etwas wird noch geschrieben: wieder nachsehen, mit der Zeit seltener
            if (warten > 0) {
                spaeter.interval = Math.min(warten * Math.pow(2, Math.min(balken.male, 6)), Math.max(warten, 300000))
                spaeter.restart()
            }
        }
    }

    Loader {
        id: fensterLader
        active: false
        sourceComponent: Component {
            Vorschlagsfenster {
                seite: balken.seite
                onErledigt: balken.wegklicken()
                onRegelnZeigen: ordner => balken.regelnZeigen(ordner)
            }
        }
    }
    Loader {
        id: regelLader
        active: false
        sourceComponent: Component {
            Regelfenster {
                seite: balken.seite
            }
        }
    }
}
