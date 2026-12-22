// Umbenennen in Serie wie im Finder (F2 bei mehreren ausgewählten Einträgen): Text ersetzen, Text hinzufügen, ein
// Format mit Nummer und Datum oder die Schreibweise ändern. Die Vorschau ist der Probelauf: alt → neu für jeden Eintrag,
// und was nicht geht, steht rot daneben und bleibt beim Umbenennen unberührt. Strg+Z nimmt alles in einem Schritt
// zurück. Die Regeln selbst stehen in nex-core (serienname.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var modell: null
    property var pfade: []
    property var zeilen: []
    property string fehler: ""

    readonly property var arten: ["ersetzen", "hinzufuegen", "format", "schreibweise"]
    readonly property string art: arten[artWahl.currentIndex]
    readonly property int anzahlNeu: zeilen.filter(z => !z.problem && z.alt !== z.neu).length
    readonly property int anzahlProbleme: zeilen.filter(z => z.problem).length
    readonly property int anzahlGleich: zeilen.length - anzahlNeu - anzahlProbleme

    title: qsTr("Umbenennen")
    preferredWidth: Kirigami.Units.gridUnit * 34
    padding: Kirigami.Units.largeSpacing

    function zeigen(m, p) {
        modell = m
        // In der Reihenfolge der Liste, denn so zählen die Nummern
        pfade = p.slice().sort((a, b) => m.zeileVon(a) - m.zeileVon(b))
        suchen.text = ""
        durch.text = ""
        zusatz.text = ""
        muster.text = "{name} {n}"
        zeilen = []
        open()
        neuRechnen()
        const feld = art === "ersetzen" ? suchen : art === "hinzufuegen" ? zusatz : muster
        feld.forceActiveFocus()
    }

    function auftrag() {
        return JSON.stringify({
            art: art, suchen: suchen.text, durch: durch.text, grossKlein: grossKlein.checked, regex: regex.checked,
            text: zusatz.text, davor: wo.currentIndex === 0, muster: muster.text, start: start.value,
            stellen: stellen.value, wie: ["klein", "gross", "woerter"][schreibweise.currentIndex],
            mitEndung: mitEndung.checked
        })
    }

    function neuRechnen() {
        if (!modell || pfade.length === 0)
            return
        const antwort = JSON.parse(modell.serieVorschau(pfade, auftrag()))
        zeilen = antwort.zeilen
        fehler = antwort.fehler
    }

    // Tippen rechnet nicht bei jedem Buchstaben neu, sondern kurz danach
    Timer {
        id: spaeter
        interval: 120
        onTriggered: dialog.neuRechnen()
    }
    function aendern() {
        spaeter.restart()
    }

    function fertig() {
        if (anzahlNeu === 0)
            return
        modell.serieUmbenennen(pfade, auftrag())
        close()
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("1 Element umbenennen|%Ln Elemente umbenennen", "", dialog.anzahlNeu)
            icon.source: "image://symbol/pencil"
            enabled: dialog.anzahlNeu > 0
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

        Segmente {
            id: artWahl
            Layout.fillWidth: true
            namen: [qsTr("Text ersetzen"), qsTr("Text hinzufügen"), qsTr("Format"), qsTr("Schreibweise")]
            onCurrentIndexChanged: dialog.aendern()
        }

        Gruppe {
            visible: dialog.art === "ersetzen"
            Angabe {
                beschriftung: qsTr("Suchen", "Umbenennen")
                QQC2.TextField {
                    id: suchen
                    Layout.fillWidth: true
                    onTextChanged: dialog.aendern()
                    onAccepted: dialog.fertig()
                }
            }
            Angabe {
                beschriftung: qsTr("Ersetzen durch")
                QQC2.TextField {
                    id: durch
                    Layout.fillWidth: true
                    placeholderText: dialog.art === "ersetzen" && regex.checked ? qsTr("$1 für die erste Gruppe") : ""
                    onTextChanged: dialog.aendern()
                    onAccepted: dialog.fertig()
                }
            }
            Angabe {
                QQC2.CheckBox {
                    id: grossKlein
                    text: qsTr("Groß- und Kleinschreibung beachten")
                    onToggled: dialog.aendern()
                }
                Item { Layout.fillWidth: true }
                QQC2.CheckBox {
                    id: regex
                    text: qsTr("Regulärer Ausdruck")
                    onToggled: dialog.aendern()
                }
            }
        }

        Gruppe {
            visible: dialog.art === "hinzufuegen"
            Angabe {
                beschriftung: qsTr("Text")
                QQC2.TextField {
                    id: zusatz
                    Layout.fillWidth: true
                    onTextChanged: dialog.aendern()
                    onAccepted: dialog.fertig()
                }
            }
            Angabe {
                beschriftung: qsTr("Wohin", "Umbenennen")
                Segmente {
                    id: wo
                    Layout.fillWidth: true
                    namen: [qsTr("Vor den Namen"), qsTr("Hinter den Namen")]
                    currentIndex: 1
                    onCurrentIndexChanged: dialog.aendern()
                }
            }
        }

        Gruppe {
            visible: dialog.art === "format"
            Angabe {
                beschriftung: qsTr("Muster")
                QQC2.TextField {
                    id: muster
                    Layout.fillWidth: true
                    onTextChanged: dialog.aendern()
                    onAccepted: dialog.fertig()
                }
            }
            Angabe {
                beschriftung: qsTr("Einsetzen")
                Flow {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing
                    Repeater {
                        model: [
                            { text: qsTr("Nummer"), stueck: "{n}" }, { text: qsTr("Alter Name"), stueck: "{name}" },
                            { text: qsTr("Datum"), stueck: "{" + qsTr("datum", "Platzhalter") + "}" },
                            { text: qsTr("Aufnahmedatum"), stueck: "{" + qsTr("aufnahme", "Platzhalter") + "}" },
                            { text: qsTr("Ordner"), stueck: "{" + qsTr("ordner", "Platzhalter") + "}" }
                        ]
                        delegate: Kirigami.Chip {
                            required property var modelData
                            text: modelData.text
                            icon.source: "image://symbol/plus"
                            closable: false
                            checkable: false
                            QQC2.ToolTip.visible: hovered
                            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                            QQC2.ToolTip.text: modelData.stueck
                            onClicked: {
                                muster.insert(muster.cursorPosition, modelData.stueck)
                                muster.forceActiveFocus()
                            }
                        }
                    }
                }
            }
            Angabe {
                beschriftung: qsTr("Nummern ab")
                QQC2.SpinBox {
                    id: start
                    from: 0
                    to: 999999
                    value: 1
                    editable: true
                    onValueChanged: dialog.aendern()
                }
                QQC2.Label {
                    Layout.leftMargin: Kirigami.Units.largeSpacing
                    text: qsTr("Stellen")
                }
                QQC2.SpinBox {
                    id: stellen
                    from: 1
                    to: 9
                    value: Math.max(1, String(dialog.pfade.length).length)
                    onValueChanged: dialog.aendern()
                }
                Item { Layout.fillWidth: true }
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: qsTr("Datum ist das Änderungsdatum, Aufnahmedatum das eines Fotos (ohne Foto ebenfalls das "
                    + "Änderungsdatum). Die Nummern zählen in der Reihenfolge der Liste.")
            }
        }

        Gruppe {
            visible: dialog.art === "schreibweise"
            Angabe {
                Segmente {
                    id: schreibweise
                    Layout.fillWidth: true
                    namen: [qsTr("kleinbuchstaben"), qsTr("GROSSBUCHSTABEN"), qsTr("Wörter Groß")]
                    onCurrentIndexChanged: dialog.aendern()
                }
            }
        }

        QQC2.CheckBox {
            id: mitEndung
            text: qsTr("Endung einbeziehen")
            onToggled: dialog.aendern()
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: dialog.fehler !== ""
            type: Kirigami.MessageType.Error
            text: Darstellung.klartext(dialog.fehler)
        }

        // Der Probelauf: jede Zeile alt → neu
        Gruppe {
            titel: qsTr("Vorschau")
            linien: false
            ListView {
                id: vorschau
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(contentHeight, Kirigami.Units.gridUnit * 14)
                Layout.margins: Kirigami.Units.smallSpacing
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: dialog.zeilen
                QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
                delegate: RowLayout {
                    id: zeile
                    required property var modelData
                    readonly property bool gleich: modelData.alt === modelData.neu && !modelData.problem
                    width: ListView.view.width - Kirigami.Units.largeSpacing
                    spacing: Kirigami.Units.smallSpacing
                    QQC2.Label {
                        Layout.preferredWidth: (zeile.width - pfeil.width) / 2
                        elide: Text.ElideMiddle
                        opacity: 0.7
                        textFormat: Text.PlainText
                        text: zeile.modelData.alt
                    }
                    Symbol {
                        id: pfeil
                        source: zeile.modelData.problem ? "image://symbol/circle-alert" : "image://symbol/arrow-right"
                        color: zeile.modelData.problem ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                        opacity: zeile.gleich ? 0.3 : 0.8
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        color: zeile.modelData.problem ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                        opacity: zeile.gleich ? 0.7 : 1
                        font.weight: zeile.gleich || zeile.modelData.problem ? Font.Normal : Font.DemiBold
                        textFormat: Text.PlainText
                        text: zeile.modelData.problem || (zeile.gleich ? qsTr("bleibt", "Umbenennen")
                                                                          : zeile.modelData.neu)
                    }
                }
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            opacity: 0.7
            text: {
                const teile = [qsTr("1 Element wird umbenannt|%Ln Elemente werden umbenannt", "", dialog.anzahlNeu)]
                if (dialog.anzahlGleich > 0)
                    teile.push(qsTr("1 bleibt, wie es ist|%Ln bleiben, wie sie sind", "", dialog.anzahlGleich))
                if (dialog.anzahlProbleme > 0)
                    teile.push(qsTr("1 geht nicht und wird ausgelassen|%Ln gehen nicht und werden ausgelassen", "",
                                    dialog.anzahlProbleme))
                return teile.join(", ") + ". " + qsTr("Strg+Z nimmt alles in einem Schritt zurück.")
            }
        }
    }
}
