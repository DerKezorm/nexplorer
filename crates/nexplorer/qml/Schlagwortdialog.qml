// Ein neues Schlagwort anlegen (Name, Farbe, Symbol; die ausgewählten Einträge bekommen es gleich) oder eines
// bearbeiten (ein neuer Name gilt dann an allen Dateien im Persönlichen Ordner).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Das Ordnermodell, das die Dateien ändert
    property var modell: null
    // Neu: diese Einträge bekommen das Schlagwort
    property var pfade: []
    // Gesetzt: dieses Schlagwort wird bearbeitet
    property string alt: ""
    property string farbe: ""
    property string symbol: ""
    property string fehler: ""

    readonly property var farben: JSON.parse(Schlagworte.farben()).map(f => [f.farbe, f.name])

    title: alt ? qsTr("Schlagwort bearbeiten") : qsTr("Neues Schlagwort")
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    function neu(m, liste) {
        modell = m
        pfade = liste
        alt = ""
        // Vorschlag: die erste Farbe, die noch kein Schlagwort hat
        const vergeben = JSON.parse(Schlagworte.liste()).map(s => s.farbe)
        farbe = (farben.find(f => vergeben.indexOf(f[0]) < 0) || farben[0])[0]
        symbol = ""
        oeffnen("")
    }

    function bearbeiten(m, name) {
        const s = JSON.parse(Schlagworte.liste()).find(x => x.name === name)
        if (!s)
            return
        modell = m
        pfade = []
        alt = name
        farbe = s.farbe
        symbol = s.symbol || ""
        oeffnen(name)
    }

    function oeffnen(text) {
        feld.text = text
        fehler = ""
        open()
        symbolwahl.zuruecksetzen()
        feld.forceActiveFocus()
        feld.selectAll()
    }

    function fertig() {
        const name = feld.text.trim()
        if (!name)
            return
        if (alt) {
            if (name !== alt) {
                const f = Schlagworte.umbenennen(alt, name)
                if (f) {
                    fehler = f
                    return
                }
                modell.schlagwortUeberall(alt, name)
            }
            Schlagworte.farbeSetzen(name, farbe)
            Schlagworte.symbolSetzen(name, symbol)
        } else {
            const f = Schlagworte.anlegen(name, farbe, symbol)
            if (f) {
                fehler = f
                return
            }
            if (pfade.length > 0)
                modell.schlagwort(pfade, name, true)
        }
        close()
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.alt ? qsTr("Übernehmen") : qsTr("Anlegen")
            icon.source: "image://symbol/check"
            enabled: feld.text.trim() !== "" && dialog.fehler === ""
            onTriggered: dialog.fertig()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            spacing: Kirigami.Units.smallSpacing
            // So sieht es in der Seitenleiste aus
            Symbol {
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Layout.preferredWidth
                source: "image://symbol/" + (dialog.symbol || "tag") + "/" + dialog.farbe.slice(1)
            }
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                placeholderText: qsTr("Name, etwa Arbeit oder Urlaub 2024")
                onTextChanged: {
                    const name = text.trim()
                    // Beim Bearbeiten darf der alte Name bleiben, auch in anderer Schreibweise
                    dialog.fehler = dialog.alt && name.toLowerCase() === dialog.alt.toLowerCase() ? "" : Schlagworte.pruefen(text)
                }
                onAccepted: dialog.fertig()
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: text !== ""
            textFormat: Text.PlainText
            text: dialog.fehler
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.Wrap
        }

        Farbreihe {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 22
            titel: qsTr("Farbe des Schlagworts")
            farben: dialog.farben
            farbe: dialog.farbe
            onGewaehlt: f => dialog.farbe = f
        }

        Symbolwahl {
            id: symbolwahl
            Layout.fillWidth: true
            rasterhoehe: Kirigami.Units.gridUnit * 9
            symbol: dialog.symbol
            ton: dialog.farbe.slice(1)
            ohneSymbol: "tag"
            ohneText: qsTr("Etikett (wie üblich)")
            onGewaehlt: s => dialog.symbol = s
        }
    }
}
