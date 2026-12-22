// iPhone oder iPad öffnen: geht alle Schritte selbst durch und zeigt immer nur, was gerade zu tun ist (entsperren, auf
// „Vertrauen“ tippen …). Sobald das erledigt ist, geht es von allein weiter (src/apfel.rs). Ist nichts zu tun, bleibt
// das Fenster zu.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Frage {
    id: frage

    // Das Gerät aus der Seitenleiste, und was danach geschehen soll (bekommt den Ort)
    property var geraet: ({})
    property var danach: null
    readonly property string schritt: zugang.schritt
    readonly property bool amEnde: schritt === "abgelehnt" || schritt === "keinZugriff"
    // „dein iPhone“, wenn es sich nicht vorgestellt hat, sonst sein Name
    readonly property string art: geraet.apfel || "iPhone"

    function verbinden(g, tun) {
        geraet = g
        danach = tun
        zugang.verbinden(g.geraet)
        gedulden.restart()
    }

    Apfelzugang {
        id: zugang
        onSchrittChanged: {
            if (schritt === "")
                frage.close()
            else if (schritt !== "verbindet")
                frage.open()
        }
        onOffen: (geraet, ort) => {
            const tun = frage.danach
            frage.danach = null
            if (tun)
                tun(ort)
        }
    }
    // Geht es schnell, blitzt kein Fenster auf
    Timer {
        id: gedulden
        interval: 700
        onTriggered: if (zugang.schritt !== "") frage.open()
    }
    // Esc oder „Abbrechen“; nach dem Verbinden gibt es nichts mehr abzubrechen. Nicht erst `closed`: Das kommt nach dem
    // Ausblenden und träfe schon den nächsten Versuch.
    onAboutToHide: if (zugang.schritt !== "") zugang.abbrechen()

    zeichen: schritt === "paket" ? "package" : schritt === "einstecken" || schritt === "weg" ? "usb"
           : schritt === "entsperren" ? "lock" : amEnde ? "circle-x" : "smartphone"
    titel: {
        switch (schritt) {
        case "paket": return "Es fehlt noch ein Programm"
        case "einstecken": return "Bitte " + art + " einmal abziehen und wieder einstecken"
        case "weg": return art + " wieder einstecken"
        case "entsperren": return "Entsperre das " + art
        case "vertrauen": return "Tippe auf dem " + art + " auf „Vertrauen“"
        case "abgelehnt": return "Das " + art + " hat abgelehnt"
        case "keinZugriff": return "Kein Zugriff auf das " + art
        }
        return "Verbindet mit „" + (geraet.name || art) + "“ …"
    }
    text: {
        switch (schritt) {
        case "paket": return "Für iPhone und iPad braucht nexplorer das Paket „" + zugang.paket
                             + "“. Installiere es mit deiner Softwareverwaltung."
        case "einstecken": return "Der Rechner sieht das " + art + ", bekommt aber keine Verbindung."
        case "weg": return "Es ist nicht mehr angeschlossen."
        case "entsperren": return "Gib dort deinen Code ein und lass den Bildschirm an."
        case "vertrauen": return "Dort steht die Frage „Diesem Computer vertrauen?“. Gib danach deinen Code ein."
        case "abgelehnt": return "Dort wurde „Nicht vertrauen“ gewählt. Bei „Noch einmal“ fragt es wieder."
        case "keinZugriff": return "Zieh es ab, steck es wieder ein und versuch es noch einmal."
        }
        return ""
    }
    knoepfe: amEnde ? [nochmal, abbrechen] : [abbrechen]

    Kirigami.Action {
        id: nochmal
        text: "Noch einmal"
        icon.source: "image://symbol/refresh-cw"
        onTriggered: zugang.verbinden(frage.geraet.geraet)
    }
    Kirigami.Action {
        id: abbrechen
        text: "Abbrechen"
        icon.source: "image://symbol/x"
        onTriggered: frage.close()
    }

    // Es wartet und geht von selbst weiter
    RowLayout {
        visible: !frage.amEnde
        spacing: Kirigami.Units.smallSpacing
        QQC2.BusyIndicator {
            running: frage.visible && !frage.amEnde
            Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
            Layout.preferredHeight: Layout.preferredWidth
        }
        QQC2.Label {
            Layout.fillWidth: true
            text: frage.schritt === "verbindet" ? "Einen Augenblick" : "Danach geht es von selbst weiter"
            opacity: 0.7
        }
    }
}
