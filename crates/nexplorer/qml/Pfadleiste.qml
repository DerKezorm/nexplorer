// Pfadleiste: Abschnitte zum Anklicken, mit Strg+L oder Klick daneben zum Eintippen.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Item {
    id: leiste

    // Die Abschnitte stehen auf dem Feld, also in dessen Farben (auch wenn die Leiste drumherum dunkel ist)
    Kirigami.Theme.colorSet: Kirigami.Theme.View
    Kirigami.Theme.inherit: false

    required property var modell
    // Die Seite zeigt „Netzwerk“ statt eines Ordners
    property bool netzwerk: false
    signal fertig()

    implicitHeight: eingabe.implicitHeight

    function bearbeiten() {
        eingabe.text = modell.ordner
        eingabe.visible = true
        eingabe.forceActiveFocus()
        eingabe.selectAll()
    }

    // Den Pfad des Ordners als Text in die Zwischenablage
    function pfadKopieren() {
        modell.textKopieren(modell.ordner)
        kopiert.restart()
    }
    // Kurz einen Haken zeigen, dass es geklappt hat
    Timer {
        id: kopiert
        interval: 1500
    }

    function beenden() {
        eingabe.visible = false
        fertig()
    }

    // Wo Netzlaufwerke lokal liegen: statt /run/user/…/kio-fuse-…/smb/nas steht dann ihr Name
    readonly property var wurzeln: { Netzwerk.stand; return JSON.parse(Netzwerk.wurzeln()) }
    // Dasselbe für iPhone und iPad: Der Pfad beginnt mit dem Namen des Geräts
    readonly property string geraete: Netzwerk.geraeteordner()

    // Abschnitte: [{name, pfad, symbol}]
    readonly property var abschnitte: {
        const ordner = modell.ordner
        const heim = modell.heim
        if (netzwerk)
            return [{ name: qsTr("Netzwerk"), pfad: "", symbol: "network" }]
        if (!ordner)
            return []
        if (modell.papierkorb)
            return [{ name: qsTr("Papierkorb"), pfad: "trash:/", symbol: "trash-2" }]
        // Eine Schublade von nextrans: ihr Name statt der Nummer, dann die Ordner darin
        if (modell.schublade > 0) {
            let ort = "nextrans:/" + modell.schublade
            // Ohne Inhalt (nextrans nicht erreichbar) weiß die Liste der Seitenleiste den Namen noch
            const bekannt = Nextrans.stand >= 0 ? JSON.parse(Nextrans.liste()).find(s => s.nummer === modell.schublade) : null
            const titel = modell.schublade_name || (bekannt ? bekannt.name : "")
                          || qsTr("Schublade %1").arg(modell.schublade)
            const schublade = [{ name: titel, pfad: ort, symbol: "archive" }]
            for (const name of ordner.slice(ort.length).split("/").filter(t => t.length > 0)) {
                ort = ort + "/" + name
                schublade.push({ name: name, pfad: ort, symbol: "" })
            }
            return schublade
        }
        let teile = []
        let rest
        let basis
        const netz = wurzeln.find(w => ordner === w.pfad || ordner.startsWith(w.pfad + "/"))
        if (netz) {
            teile.push({ name: netz.name, pfad: netz.pfad, symbol: "server" })
            rest = ordner.slice(netz.pfad.length)
            basis = netz.pfad
        } else if (geraete && ordner.length > geraete.length && ordner.startsWith(geraete)) {
            const name = ordner.slice(geraete.length).split("/")[0]
            basis = geraete + name
            teile.push({ name: name, pfad: basis, symbol: "smartphone" })
            rest = ordner.slice(basis.length)
        } else if (ordner === heim || ordner.startsWith(heim + "/")) {
            teile.push({ name: qsTr("Persönlicher Ordner"), pfad: heim, symbol: "house" })
            rest = ordner.slice(heim.length)
            basis = heim
        } else {
            teile.push({ name: "", pfad: "/", symbol: "hard-drive" })
            rest = ordner
            basis = ""
        }
        for (const name of rest.split("/").filter(t => t.length > 0)) {
            basis = basis + "/" + name
            // Das Archiv, in dem man steht, mit seinem Zeichen
            teile.push({ name: name, pfad: basis, symbol: basis === modell.archiv ? "archive" : "" })
        }
        return teile
    }

    // Rahmen wie ein Eingabefeld, damit klar ist, dass man hineinklicken kann
    QQC2.TextField {
        id: rahmen
        anchors.fill: parent
        readOnly: true
        visible: !eingabe.visible
        focusPolicy: Qt.NoFocus
        activeFocusOnTab: false
    }

    // Klick neben die Abschnitte: Pfad eintippen
    MouseArea {
        anchors.fill: parent
        visible: !eingabe.visible
        onClicked: leiste.bearbeiten()
    }

    Item {
        anchors.fill: parent
        anchors.margins: 2
        anchors.rightMargin: kopierknopf.visible ? kopierknopf.width + 4 : 2
        visible: !eingabe.visible
        clip: true

        RowLayout {
            id: reihe
            height: parent.height
            // Ist der Pfad zu lang, bleibt sein Ende sichtbar
            x: Math.min(0, parent.width - width)
            spacing: 0

            Repeater {
                model: leiste.abschnitte
                delegate: RowLayout {
                    required property var modelData
                    required property int index
                    spacing: 0
                    Symbol {
                        visible: index > 0
                        source: "image://symbol/chevron-right"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        opacity: 0.6
                    }
                    Symbolknopf {
                        Layout.fillHeight: true
                        beschriftung: modelData.name
                        mitText: true
                        icon.source: modelData.symbol ? "image://symbol/" + modelData.symbol : ""
                        font.bold: index === leiste.abschnitte.length - 1
                        focusPolicy: Qt.NoFocus
                        onClicked: {
                            // Erst fertig, dann öffnen: Öffnen baut die Abschnitte neu, samt diesem Knopf
                            const l = leiste, pfad = modelData.pfad
                            l.fertig()
                            if (pfad)
                                l.modell.oeffnen(pfad)
                        }
                    }
                }
            }
        }
    }

    // Rechts im Feld: den Pfad kopieren
    Symbolknopf {
        id: kopierknopf
        anchors.right: parent.right
        anchors.rightMargin: 2
        anchors.verticalCenter: parent.verticalCenter
        visible: !eingabe.visible && !leiste.modell.papierkorb && leiste.modell.ordner !== ""
        focusPolicy: Qt.NoFocus
        icon.source: "image://symbol/" + (kopiert.running ? "check" : "copy")
        beschriftung: kopiert.running ? qsTr("Kopiert") : qsTr("Pfad kopieren")
        onClicked: leiste.pfadKopieren()
    }

    QQC2.TextField {
        id: eingabe
        anchors.fill: parent
        visible: false
        placeholderText: qsTr("Pfad eingeben, etwa ~/Dokumente")
        onAccepted: {
            leiste.modell.oeffnen(text)
            leiste.beenden()
        }
        // Esc gilt erst dem Feld, nicht dem Dialog drumherum (Dateidialog.qml, Tastenkürzel gehen sonst vor)
        Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
        Keys.onEscapePressed: leiste.beenden()
        onActiveFocusChanged: if (!activeFocus && visible) leiste.beenden()
    }
}
