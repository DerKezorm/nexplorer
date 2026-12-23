// Das Fenster „Intelligenter Ordner“: wo gesucht wird (mehrere Ordner, leer: der Persönliche Ordner), ein Suchbegriff,
// Regeln als Zeilen „Merkmal · Bedingung · Wert“ (alle oder mindestens eine muss passen), dazu Name, Symbol und Farbe
// für die Seitenleiste. Unten steht laufend, auf wie viele Einträge das passt. Gespeichert wird der Suchtext
// (nex-core suche.rs); zwischen Text und Zeilen übersetzt Suchen.regeln/textAus (nex-core suchregeln.rs), so versteht
// die Leiste über der Liste dasselbe.

import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Die Seite, aus der heraus es geöffnet wurde (für den Ordner der Ordnerwahl)
    property var seite: null
    // Gesetzt: dieser intelligente Ordner wird geändert
    property string alt: ""
    property var orte: []
    property string symbol: ""
    property string farbe: "#3daee9"
    property string fehler: ""
    onFehlerChanged: nachkommen()
    property bool aussehenOffen: false

    signal gesichert(string name, string text, string ordner)

    readonly property var farben: JSON.parse(Schlagworte.farben()).map(f => [f.farbe, f.name])
    readonly property string heim: StandardPaths.writableLocation(StandardPaths.HomeLocation).toString().replace(/^file:\/\//, "")

    // Ein Ort wird zum Ordner des intelligenten Ordners, mehrere stehen als `in:` im Text
    readonly property string ordner: orte.length ? orte[0] : heim
    readonly property string text: bedingungen.text

    title: alt ? qsTr("Intelligenter Ordner „%1“").arg(alt) : qsTr("Neuer intelligenter Ordner")
    preferredWidth: Kirigami.Units.gridUnit * 38
    padding: Kirigami.Units.largeSpacing

    function ortsName(o) {
        return o === heim ? qsTr("Persönlicher Ordner") : o === "/" ? "root"
            : o.startsWith(heim + "/") ? "~" + o.slice(heim.length) : o
    }
    // Aus einem Suchtext (und dem Ordner, in dem er sucht) die Zeilen
    function laden(t, o) {
        const z = bedingungen.laden(t)
        orte = z.orte.length ? z.orte : (o && o !== heim ? [o] : [])
    }

    // Aus der laufenden Suche einer Seite
    function neu(t, o) {
        alt = ""
        laden(t, o)
        // Bei einem Schlagwort dessen Aussehen als Vorschlag
        const marke = JSON.parse(Schlagworte.liste()).find(s => t === "#" + s.name || t === "#\"" + s.name + "\"")
        symbol = marke ? (marke.symbol || "tag") : ""
        farbe = marke ? marke.farbe : "#3daee9"
        oeffnen(seite ? seite.namensVorschlag(t) : "")
    }

    // Leer, für „Neuer intelligenter Ordner“
    function leer() {
        alt = ""
        laden("art:bilder", "")
        symbol = ""
        farbe = "#3daee9"
        oeffnen("")
    }

    // Einen gespeicherten bearbeiten; `t` und `o`: wie er gerade gezeigt wird (vielleicht in der Leiste geändert)
    function bearbeiten(name, t, o) {
        const s = JSON.parse(Suchen.liste()).find(x => x.name === name)
        if (!s)
            return
        alt = name
        laden(t || s.text, o || s.ordner)
        symbol = s.symbol === "search" || s.symbol === "folder-search" ? "" : s.symbol
        farbe = s.farbe
        oeffnen(name)
    }

    function oeffnen(name) {
        aussehenOffen = false
        feld.text = name
        fehler = name ? Suchen.pruefen(name, alt) : ""
        open()
        symbolwahl.zuruecksetzen()
        zaehlen.restart()
        if (name)
            feld.forceActiveFocus()
    }

    function fertig() {
        const name = feld.text.trim()
        if (!name) {
            fehler = qsTr("Bitte einen Namen eingeben.")
            feld.forceActiveFocus()
            return
        }
        if (!text)
            return
        const f = alt ? Suchen.aendern(alt, name, text, ordner, symbol, farbe)
                      : Suchen.anlegen(name, text, ordner, symbol, farbe)
        if (f) {
            fehler = f
            return
        }
        gesichert(name, text, ordner)
        close()
    }

    // Laufend zählen, was passt: eine eigene Suche im Hintergrund, kurz nachdem sich etwas geändert hat
    Ordnermodell {
        id: probe
    }
    onTextChanged: zaehlen.restart()
    onOrdnerChanged: zaehlen.restart()
    Timer {
        id: zaehlen
        interval: 400
        onTriggered: {
            if (!dialog.visible)
                return
            if (probe.ordner !== dialog.ordner) {
                probe.suchen("")
                probe.oeffnen(dialog.ordner)
            }
            probe.suchen(dialog.text)
        }
    }
    onClosed: probe.suchen("")

    QD.FolderDialog {
        id: ordnerwahl
        title: qsTr("Ordner zum Durchsuchen")
        currentFolder: "file://" + (dialog.seite && !dialog.seite.modell.netz ? dialog.seite.modell.ordner : dialog.heim)
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            if (p && dialog.orte.indexOf(p) < 0)
                dialog.orte = dialog.orte.concat([p])
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Speichern")
            icon.source: "image://symbol/check"
            enabled: dialog.text !== "" && dialog.fehler === ""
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

        // ── Wo ──
        Kirigami.Heading {
            level: 4
            text: qsTr("Suchen in")
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Repeater {
                model: dialog.orte.length ? dialog.orte : [""]
                delegate: RowLayout {
                    id: ort
                    required property string modelData
                    required property int index
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing
                    Symbol {
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Layout.preferredWidth
                        source: "image://symbol/" + (ort.modelData === "" || ort.modelData === dialog.heim ? "house" : "folder")
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        textFormat: Text.PlainText
                        text: ort.modelData === "" ? qsTr("Persönlicher Ordner") : dialog.ortsName(ort.modelData)
                        opacity: ort.modelData === "" ? 0.7 : 1
                    }
                    QQC2.Label {
                        visible: ort.modelData === ""
                        text: qsTr("(ohne eigene Wahl)")
                        opacity: 0.7
                    }
                    Symbolknopf {
                        visible: ort.modelData !== ""
                        icon.source: "image://symbol/minus"
                        beschriftung: qsTr("Ordner entfernen")
                        onClicked: dialog.orte = dialog.orte.filter((_, i) => i !== ort.index)
                    }
                }
            }
            Symbolknopf {
                Layout.topMargin: Kirigami.Units.smallSpacing
                mitText: true
                icon.source: "image://symbol/folder-plus"
                beschriftung: qsTr("Ordner hinzufügen …")
                onClicked: ordnerwahl.open()
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                opacity: 0.7
                font: Kirigami.Theme.smallFont
                text: qsTr("Gesucht wird auch in allen Ordnern darin. Netzlaufwerke und Ordner außerhalb des "
                           + "Persönlichen Ordners werden bei jeder Suche gelesen, das dauert länger.")
            }
        }

        Kirigami.Separator { Layout.fillWidth: true }

        // ── Was ──
        Bedingungen {
            id: bedingungen
            Layout.fillWidth: true
            orte: dialog.orte.length > 1 ? dialog.orte : []
        }

        // Laufend: wie viel passt
        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            QQC2.BusyIndicator {
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Layout.preferredWidth
                running: probe.sucht
                visible: running
            }
            QQC2.Label {
                id: zahl
                Layout.fillWidth: true
                opacity: 0.8
                readonly property int anzahl: probe.ordneranzahl + probe.dateianzahl
                text: dialog.text === "" ? qsTr("Noch keine Regel: ohne Regel passt nichts.")
                    : probe.sucht ? qsTr("Sucht …")
                    : probe.suche !== dialog.text ? ""
                    : probe.abgeschnitten ? qsTr("Passt auf mehr als 1 Element"
                                                 + "|Passt auf mehr als %Ln Elemente", "", anzahl)
                    : anzahl === 0 ? qsTr("Passt zurzeit auf nichts")
                    : qsTr("Passt zurzeit auf ein Element|Passt zurzeit auf %Ln Elemente", "", anzahl)
            }
        }

        Kirigami.Separator { Layout.fillWidth: true }

        // ── Wie es heißt und aussieht ──
        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            // So sieht es in der Seitenleiste aus; ein Klick zeigt Symbol und Farbe zur Wahl
            QQC2.AbstractButton {
                id: aussehen
                implicitWidth: Kirigami.Units.iconSizes.medium + Kirigami.Units.smallSpacing * 2
                implicitHeight: implicitWidth
                hoverEnabled: true
                onClicked: dialog.aussehenOffen = !dialog.aussehenOffen
                QQC2.ToolTip.text: qsTr("Symbol und Farbe")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                background: Rectangle {
                    radius: Kirigami.Units.cornerRadius
                    color: Qt.alpha(Kirigami.Theme.textColor, aussehen.hovered || dialog.aussehenOffen ? 0.1 : 0)
                }
                contentItem: Symbol {
                    source: "image://symbol/" + (dialog.symbol || "folder-search") + "/" + dialog.farbe.slice(1)
                }
            }
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                placeholderText: qsTr("Name in der Seitenleiste")
                onTextEdited: dialog.fehler = text.trim() ? Suchen.pruefen(text, dialog.alt) : ""
                onAccepted: dialog.fertig()
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/" + (dialog.aussehenOffen ? "chevron-up" : "palette")
                beschriftung: qsTr("Symbol und Farbe")
                onClicked: dialog.aussehenOffen = !dialog.aussehenOffen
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
            visible: dialog.aussehenOffen
            Layout.fillWidth: true
            titel: qsTr("Farbe des Symbols")
            farben: dialog.farben
            farbe: dialog.farbe
            onGewaehlt: f => dialog.farbe = f
        }

        Symbolwahl {
            id: symbolwahl
            visible: dialog.aussehenOffen
            Layout.fillWidth: true
            rasterhoehe: Kirigami.Units.gridUnit * 9
            symbol: dialog.symbol
            ton: dialog.farbe.slice(1)
            ohneSymbol: "folder-search"
            ohneText: qsTr("Ordner mit Lupe (wie üblich)")
            onGewaehlt: s => dialog.symbol = s
        }
    }
    onAussehenOffenChanged: if (aussehenOffen) Qt.callLater(hoeheAnpassen)
}
