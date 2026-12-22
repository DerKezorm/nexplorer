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
        case "paket": return qsTr("Es fehlt noch ein Programm")
        case "einstecken": return qsTr("Bitte %1 einmal abziehen und wieder einstecken").arg(art)
        case "weg": return qsTr("%1 wieder einstecken").arg(art)
        case "entsperren": return qsTr("Entsperre das %1").arg(art)
        case "vertrauen": return qsTr("Tippe auf dem %1 auf „Vertrauen“").arg(art)
        case "abgelehnt": return qsTr("Das %1 hat abgelehnt").arg(art)
        case "keinZugriff": return qsTr("Kein Zugriff auf das %1").arg(art)
        }
        return qsTr("Verbindet mit „%1“ …").arg(geraet.name || art)
    }
    text: {
        switch (schritt) {
        case "paket": return qsTr("Für iPhone und iPad braucht nexplorer das Paket „%1“. Installiere es mit deiner "
                                  + "Softwareverwaltung.").arg(zugang.paket)
        case "einstecken": return qsTr("Der Rechner sieht das %1, bekommt aber keine Verbindung.").arg(art)
        case "weg": return qsTr("Es ist nicht mehr angeschlossen.")
        case "entsperren": return qsTr("Gib dort deinen Code ein und lass den Bildschirm an.")
        case "vertrauen": return qsTr("Dort steht die Frage „Diesem Computer vertrauen?“. Gib danach deinen Code ein.")
        case "abgelehnt": return qsTr("Dort wurde „Nicht vertrauen“ gewählt. Bei „Noch einmal“ fragt es wieder.")
        case "keinZugriff": return qsTr("Zieh es ab, steck es wieder ein und versuch es noch einmal.")
        }
        return ""
    }
    knoepfe: amEnde ? [nochmal, abbrechen] : [abbrechen]

    Kirigami.Action {
        id: nochmal
        text: qsTr("Noch einmal")
        icon.source: "image://symbol/refresh-cw"
        onTriggered: zugang.verbinden(frage.geraet.geraet)
    }
    Kirigami.Action {
        id: abbrechen
        text: qsTr("Abbrechen")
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
            text: frage.schritt === "verbindet" ? qsTr("Einen Augenblick") : qsTr("Danach geht es von selbst weiter")
            opacity: 0.7
        }
    }
}
