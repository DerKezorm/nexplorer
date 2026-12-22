// Einen Favoriten der Seitenleiste bearbeiten: eigener Name und eigenes Symbol samt Farbe, nur für die Seitenleiste
// (der Ordner selbst bleibt, wie er ist). Leer heißt jeweils: wie üblich.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property string pfad: ""
    property string ueblicherName: ""
    property string ueblichesSymbol: "folder"
    property string symbol: ""
    property string farbe: ""

    readonly property var farben: JSON.parse(Schlagworte.farben()).map(f => [f.farbe, f.name])

    title: "Favorit bearbeiten"
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    function bearbeiten(e) {
        pfad = e.pfad
        ueblicherName = e.ueblicherName || e.name
        ueblichesSymbol = e.ueblichesSymbol || "folder"
        symbol = e.eigenesSymbol || ""
        farbe = e.eigeneFarbe || ""
        feld.text = e.name !== ueblicherName ? e.name : ""
        open()
        symbolwahl.zuruecksetzen()
        feld.forceActiveFocus()
        feld.selectAll()
    }

    function fertig() {
        // Eine Farbe ohne eigenes Symbol gilt für das übliche Symbol
        const s = symbol || (farbe ? ueblichesSymbol : "")
        Favoriten.gestalten(pfad, feld.text.trim() === ueblicherName ? "" : feld.text.trim(), s, s ? farbe : "")
        close()
    }

    customFooterActions: [
        Kirigami.Action {
            text: "Wie üblich"
            icon.source: "image://symbol/undo-2"
            enabled: feld.text !== "" || dialog.symbol !== "" || dialog.farbe !== ""
            onTriggered: {
                feld.text = ""
                dialog.symbol = ""
                dialog.farbe = ""
            }
        },
        Kirigami.Action {
            text: "Übernehmen"
            icon.source: "image://symbol/check"
            onTriggered: dialog.fertig()
        },
        Kirigami.Action {
            text: "Abbrechen"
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
                source: "image://symbol/" + (dialog.symbol || dialog.ueblichesSymbol)
                        + (dialog.farbe ? "/" + dialog.farbe.slice(1) : "")
            }
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                placeholderText: dialog.ueblicherName
                onAccepted: dialog.fertig()
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 22
            textFormat: Text.PlainText
            text: "Name und Symbol gelten nur hier in der Seitenleiste; „" + dialog.pfad + "“ selbst bleibt, wie er ist."
            wrapMode: Text.Wrap
            opacity: 0.7
            font.pointSize: Kirigami.Theme.smallFont.pointSize
        }

        Farbreihe {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 22
            titel: "Farbe des Symbols"
            farben: dialog.farben
            farbe: dialog.farbe
            onGewaehlt: f => dialog.farbe = f
        }

        Symbolwahl {
            id: symbolwahl
            Layout.fillWidth: true
            rasterhoehe: Kirigami.Units.gridUnit * 9
            symbol: dialog.symbol
            ton: dialog.farbe ? dialog.farbe.slice(1) : ""
            ohneSymbol: dialog.ueblichesSymbol
            ohneText: "Wie üblich"
            onGewaehlt: s => dialog.symbol = s
        }
    }
}
