// „Anderes Programm …“: ein Programm aus allen wählen, mit Suche; auf Wunsch wird es zum Standard für die Dateiart.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Das gewählte Programm soll die Dateien öffnen
    signal gewaehlt(string kennung)
    signal fehler(string text)
    // Mit `nurStandard` wird das gewählte Programm nur zum Standard (Eigenschaften „Ändern …“), nichts öffnet sich
    property bool nurStandard: false
    signal standardGesetzt()

    property var pfade: []
    // [{mime, typ}]
    property var arten: []
    // [{kennung, name, symbol, empfohlen}]
    property var programme: []

    title: nurStandard && arten.length === 1 ? qsTr("Standardprogramm für „%1“").arg(arten[0].typ || arten[0].mime)
                                              : qsTr("Öffnen mit")
    preferredWidth: Kirigami.Units.gridUnit * 26
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    function zeigen(p, a) {
        pfade = p
        arten = a
        // Erst was zur Art passt, dann alle übrigen
        const empfohlen = JSON.parse(Programme.fuer(a.map(x => x.mime))).map(x => Object.assign(x, { empfohlen: true }))
        const da = new Set(empfohlen.map(x => x.kennung))
        programme = empfohlen.concat(JSON.parse(Programme.alle()).filter(x => !da.has(x.kennung))
                                         .map(x => Object.assign(x, { empfohlen: false })))
        suche.text = ""
        merken.checked = false
        liste.currentIndex = 0
        open()
        suche.forceActiveFocus()
    }

    readonly property var gefiltert: {
        const t = suche.text.trim().toLowerCase()
        return t ? programme.filter(x => x.name.toLowerCase().includes(t) || x.kennung.toLowerCase().includes(t)) : programme
    }

    function oeffnen() {
        const p = gefiltert[liste.currentIndex]
        if (!p)
            return
        if (merken.checked || nurStandard) {
            const f = Programme.standardSetzen(p.kennung, arten.map(x => x.mime))
            if (f)
                fehler(f)
            else if (nurStandard)
                standardGesetzt()
        }
        if (!nurStandard)
            gewaehlt(p.kennung)
        close()
    }

    ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        Kirigami.SearchField {
            id: suche
            Layout.fillWidth: true
            placeholderText: qsTr("Programm suchen …")
            onTextChanged: liste.currentIndex = 0
            onAccepted: dialog.oeffnen()
            Keys.onDownPressed: liste.incrementCurrentIndex()
            Keys.onUpPressed: liste.decrementCurrentIndex()
        }

        QQC2.ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 16
            ListView {
                id: liste
                clip: true
                model: dialog.gefiltert
                section.property: "empfohlen"
                section.delegate: Kirigami.ListSectionHeader {
                    required property string section
                    width: ListView.view.width
                    text: section === "true" ? qsTr("Passend") : qsTr("Alle Programme")
                }
                delegate: QQC2.ItemDelegate {
                    id: zeile
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    highlighted: ListView.isCurrentItem
                    text: modelData.standard ? qsTr("%1 (Standard)").arg(modelData.name) : modelData.name
                    icon.name: modelData.symbol.startsWith("/") ? "" : modelData.symbol
                    icon.source: modelData.symbol.startsWith("/") ? "file://" + modelData.symbol : ""
                    onClicked: liste.currentIndex = index
                    onDoubleClicked: {
                        liste.currentIndex = index
                        dialog.oeffnen()
                    }
                }
            }
        }

        QQC2.CheckBox {
            id: merken
            visible: dialog.arten.length === 1 && !dialog.nurStandard
            text: dialog.arten.length === 1
                ? qsTr("Immer damit öffnen: %1").arg(dialog.arten[0].typ || dialog.arten[0].mime) : ""
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.nurStandard ? qsTr("Als Standard") : qsTr("Öffnen")
            icon.source: "image://symbol/" + (dialog.nurStandard ? "check" : "external-link")
            enabled: dialog.gefiltert.length > 0
            onTriggered: dialog.oeffnen()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]
}
