// Regeln für einen Ordner: welche Dateien (Bedingungen.qml) und was mit ihnen geschehen soll. nexplorer macht daraus nur
// Vorschläge (Regelbalken.qml, Vorschlagsfenster.qml). Die erste Regel, die passt, gilt; darum lassen sie sich
// umsortieren. Das Fenster zeigt entweder die Liste oder eine Regel zum Bearbeiten.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var seite: null
    property string ordner: ""
    property var regeln: []
    property var beispiele: []
    property bool abgelehnte: false
    // Welche Regel offen ist: -1 keine, `regeln.length` eine neue
    property int offen: -1
    readonly property bool bearbeitet: offen >= 0
    property string fehler: ""
    // Eine Regel braucht mehr Platz als die Liste, und die Liste wächst
    onOffenChanged: {
        fehler = ""
        messen.restart()
    }
    onRegelnChanged: messen.restart()
    onFehlerChanged: messen.restart()

    title: (!bearbeitet ? qsTr("Regeln für „%1“") : offen < regeln.length ? qsTr("Regel bearbeiten für „%1“")
                                                                          : qsTr("Neue Regel für „%1“"))
           .arg(ordner.slice(ordner.lastIndexOf("/") + 1))
    preferredWidth: Kirigami.Units.gridUnit * 38
    padding: Kirigami.Units.largeSpacing

    function zeigen(o) {
        ordner = o
        offen = -1
        fehler = ""
        lesen()
        open()
    }
    function lesen() {
        regeln = JSON.parse(Ordnerregeln.regeln(ordner))
        beispiele = JSON.parse(Ordnerregeln.beispiele(ordner))
        abgelehnte = Ordnerregeln.hatAbgelehnte(ordner)
    }
    function sichern(neu) {
        fehler = Ordnerregeln.setzen(ordner, JSON.stringify(neu))
        lesen()
        return fehler === ""
    }
    function aendern(i, felder) {
        sichern(regeln.map((r, j) => j === i ? Object.assign({}, r, felder) : r))
    }
    function verschieben(i, nach) {
        const neu = regeln.slice()
        neu.splice(nach, 0, neu.splice(i, 1)[0])
        sichern(neu)
    }

    function oeffnenZum(i) {
        const r = regeln[i] || { name: "", text: "art:bilder", papierkorb: false, ziel: "", muster: "", schlagworte: [] }
        fehler = ""
        name.text = r.name
        bedingungen.laden(r.text)
        was.currentIndex = r.papierkorb ? 1 : 0
        ziel.text = r.ziel
        muster.text = r.muster
        marken.gewaehlt = r.schlagworte
        offen = i
        name.forceActiveFocus()
    }
    function entwurf() {
        const alt = regeln[offen] || { kennung: "", an: true }
        const weg = was.currentIndex === 1
        return {
            kennung: alt.kennung, an: alt.an, text: bedingungen.text, papierkorb: weg,
            name: name.text.trim() || seite.beschreibung(bedingungen.text),
            ziel: weg ? "" : ziel.text.trim(), muster: weg ? "" : muster.text.trim(), schlagworte: weg ? [] : marken.gewaehlt
        }
    }
    function fertig() {
        if (was.currentIndex === 0 && !marken.uebernehmen())
            return
        if (!bedingungen.vollstaendig) {
            fehler = qsTr("Einer Bedingung fehlt noch der Wert.")
            return
        }
        const r = entwurf()
        fehler = Ordnerregeln.problem(JSON.stringify(r))
        if (fehler)
            return
        const neu = regeln.slice()
        neu[offen] = r
        if (sichern(neu))
            offen = -1
    }

    function aktionText(r) {
        if (r.papierkorb)
            return qsTr("in den Papierkorb")
        const t = []
        if (r.ziel)
            t.push(qsTr("nach %1").arg(r.ziel))
        if (r.muster)
            t.push(qsTr("umbenennen in „%1“").arg(r.muster))
        if (r.schlagworte.length > 0)
            t.push(qsTr("Schlagwort %1").arg(r.schlagworte.join(", ")))
        return t.join(" · ")
    }

    // Erst muss das Layout die neue Höhe kennen
    Timer {
        id: messen
        interval: 50
        onTriggered: dialog.hoeheAnpassen()
    }

    QD.FolderDialog {
        id: ordnerwahl
        title: qsTr("Wohin mit den Dateien?")
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            const heim = dialog.seite.modell.heim
            if (p)
                ziel.text = p === heim ? "~" : p.startsWith(heim + "/") ? "~" + p.slice(heim.length) : p
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Speichern")
            icon.source: "image://symbol/check"
            visible: dialog.bearbeitet
            onTriggered: dialog.fertig()
        },
        Kirigami.Action {
            text: qsTr("Zurück")
            icon.source: "image://symbol/arrow-left"
            visible: dialog.bearbeitet
            onTriggered: dialog.offen = -1
        },
        Kirigami.Action {
            text: qsTr("Schließen")
            icon.source: "image://symbol/x"
            visible: !dialog.bearbeitet
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        // Esc in einer Regel führt zur Liste zurück, erst dort schließt es das Fenster
        Keys.onShortcutOverride: e => e.accepted = dialog.bearbeitet && e.key === Qt.Key_Escape
        Keys.onEscapePressed: e => {
            if (dialog.bearbeitet)
                dialog.offen = -1
            else
                e.accepted = false
        }

        // ── Die Liste ──
        QQC2.Label {
            Layout.fillWidth: true
            visible: !dialog.bearbeitet
            wrapMode: Text.Wrap
            opacity: 0.7
            text: qsTr("Liegt hier eine Datei, auf die eine Regel passt, macht nexplorer über der Liste einen "
                + "Vorschlag. Es geschieht nichts, bevor du ihn bestätigst. Passen mehrere Regeln, gilt die oberste.")
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !dialog.bearbeitet && Ordnerregeln.kaputt
            type: Kirigami.MessageType.Warning
            text: qsTr("Ein Teil der gespeicherten Regeln lässt sich nicht lesen. Sobald du hier etwas änderst, legt "
                + "nexplorer die alte Datei als „ordnerregeln.json.kaputt“ daneben.")
        }
        Gruppe {
            visible: !dialog.bearbeitet && dialog.regeln.length > 0
            linien: dialog.regeln.length > 1
            Repeater {
                model: dialog.regeln
                delegate: RowLayout {
                    id: zeile
                    required property var modelData
                    required property int index
                    readonly property string problem: Ordnerregeln.problem(JSON.stringify(modelData))
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    spacing: Kirigami.Units.smallSpacing
                    QQC2.Switch {
                        checked: zeile.modelData.an
                        Accessible.name: zeile.modelData.name
                        onToggled: dialog.aendern(zeile.index, { an: checked })
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        opacity: zeile.modelData.an ? 1 : 0.6
                        TapHandler {
                            onTapped: dialog.oeffnenZum(zeile.index)
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            text: zeile.modelData.name
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                            text: dialog.seite.beschreibung(zeile.modelData.text) + " → " + dialog.aktionText(zeile.modelData)
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            visible: text !== ""
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            font: Kirigami.Theme.smallFont
                            color: Kirigami.Theme.negativeTextColor
                            text: zeile.problem
                        }
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/chevron-up"
                        beschriftung: qsTr("Nach oben", "Reihenfolge")
                        enabled: zeile.index > 0
                        onClicked: dialog.verschieben(zeile.index, zeile.index - 1)
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/chevron-down"
                        beschriftung: qsTr("Nach unten", "Reihenfolge")
                        enabled: zeile.index < dialog.regeln.length - 1
                        onClicked: dialog.verschieben(zeile.index, zeile.index + 1)
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/pencil"
                        beschriftung: qsTr("Bearbeiten")
                        onClicked: dialog.oeffnenZum(zeile.index)
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/x"
                        beschriftung: qsTr("Regel entfernen")
                        onClicked: dialog.sichern(dialog.regeln.filter((_, i) => i !== zeile.index))
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !dialog.bearbeitet
            spacing: Kirigami.Units.smallSpacing
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/plus"
                beschriftung: qsTr("Neue Regel …")
                onClicked: dialog.oeffnenZum(dialog.regeln.length)
            }
            Item { Layout.fillWidth: true }
            Symbolknopf {
                visible: dialog.abgelehnte
                mitText: true
                icon.source: "image://symbol/rotate-ccw"
                beschriftung: qsTr("Abgelehntes wieder vorschlagen")
                onClicked: {
                    Ordnerregeln.wiederVorschlagen(dialog.ordner)
                    dialog.lesen()
                }
            }
        }
        Gruppe {
            titel: qsTr("Beispiele")
            visible: !dialog.bearbeitet && dialog.beispiele.length > 0
            Repeater {
                model: dialog.beispiele
                delegate: RowLayout {
                    id: beispiel
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    spacing: Kirigami.Units.largeSpacing
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            text: beispiel.modelData.name
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                            text: dialog.seite.beschreibung(beispiel.modelData.text) + " → " + dialog.aktionText(beispiel.modelData)
                        }
                    }
                    QQC2.Button {
                        text: qsTr("Einschalten")
                        Accessible.name: qsTr("%1 einschalten").arg(beispiel.modelData.name)
                        onClicked: dialog.sichern(dialog.regeln.concat([Object.assign({}, beispiel.modelData, { an: true })]))
                    }
                }
            }
        }

        // ── Eine Regel ──
        RowLayout {
            Layout.fillWidth: true
            visible: dialog.bearbeitet
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                text: qsTr("Name")
            }
            QQC2.TextField {
                id: name
                Layout.fillWidth: true
                placeholderText: qsTr("etwa „Bilder einsortieren“, leer: nach den Bedingungen")
                onAccepted: dialog.fertig()
            }
        }
        Bedingungen {
            id: bedingungen
            visible: dialog.bearbeitet
            Layout.fillWidth: true
            ueberschrift: qsTr("Für Dateien, auf die das passt")
            wort: "Bedingung"
            nurDateien: true
        }
        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.bearbeitet && bedingungen.liste.some(r => r.m === "inhalt")
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            text: qsTr("Text in Bildern und gescannten PDFs findet nexplorer nur, wenn dafür die Texterkennung läuft "
                + "(Einstellungen › Suche). Auf Netzlaufwerken liest es den Inhalt nicht.")
        }
        Kirigami.Heading {
            visible: dialog.bearbeitet
            level: 4
            text: qsTr("Was damit geschehen soll")
        }
        Gruppe {
            visible: dialog.bearbeitet
            Angabe {
                Segmente {
                    id: was
                    Layout.fillWidth: true
                    namen: [qsTr("Einsortieren"), qsTr("In den Papierkorb")]
                }
            }
            Angabe {
                visible: was.currentIndex === 0
                beschriftung: qsTr("Verschieben nach")
                QQC2.TextField {
                    id: ziel
                    Layout.fillWidth: true
                    placeholderText: qsTr("leer: bleibt in diesem Ordner")
                    onAccepted: dialog.fertig()
                }
                Repeater {
                    model: [[qsTr("Jahr"), "{" + qsTr("jahr", "Platzhalter") + "}"],
                            [qsTr("Monat"), "{" + qsTr("monat", "Platzhalter") + "}"]]
                    delegate: Einsetzknopf {
                        required property var modelData
                        text: modelData[0]
                        stueck: modelData[1]
                        feld: ziel
                    }
                }
                Symbolknopf {
                    icon.source: "image://symbol/folder-open"
                    beschriftung: qsTr("Ordner wählen …")
                    onClicked: {
                        ordnerwahl.currentFolder = "file://" + dialog.ordner.split("/").map(encodeURIComponent).join("/")
                        ordnerwahl.open()
                    }
                }
            }
            Angabe {
                visible: was.currentIndex === 0
                beschriftung: qsTr("Umbenennen in")
                QQC2.TextField {
                    id: muster
                    Layout.fillWidth: true
                    placeholderText: qsTr("leer: behält ihren Namen")
                    onAccepted: dialog.fertig()
                }
                Repeater {
                    model: [[qsTr("Name"), "{name}"], [qsTr("Datum"), "{" + qsTr("datum", "Platzhalter") + "}"],
                            [qsTr("Nummer"), "{n}"]]
                    delegate: Einsetzknopf {
                        required property var modelData
                        text: modelData[0]
                        stueck: modelData[1]
                        feld: muster
                    }
                }
            }
            Angabe {
                visible: was.currentIndex === 0
                beschriftung: qsTr("Schlagworte")
                Schlagwortwahl {
                    id: marken
                    Layout.fillWidth: true
                    onZu: dialog.offen = -1
                    onFehler: text => dialog.fehler = text
                    onWeiter: dialog.fertig()
                }
            }
            QQC2.Label {
                visible: was.currentIndex === 0
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: qsTr("Jahr, Monat und Datum sind die, an denen die Datei zuletzt geändert wurde. Fehlende "
                    + "Ordner legt nexplorer an, die Dateiendung bleibt. Überschrieben wird nie: Gibt es den Namen "
                    + "schon, kommt eine Nummer dahinter.")
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            visible: text !== ""
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: Kirigami.Theme.negativeTextColor
            text: dialog.fehler
        }
        // Ist das Fenster höher als der Inhalt, bleibt der oben
        Item {
            Layout.fillHeight: true
        }
    }

    // Setzt einen Platzhalter dort ein, wo der Textcursor steht
    component Einsetzknopf: QQC2.ToolButton {
        property string stueck: ""
        property var feld: null
        QQC2.ToolTip.text: qsTr("%1 einsetzen").arg(stueck)
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        onClicked: {
            feld.insert(feld.cursorPosition, stueck)
            feld.forceActiveFocus()
        }
    }
}
