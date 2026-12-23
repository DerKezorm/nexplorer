// Bilder umwandeln (Rechtsklick › Bilder umwandeln …): Format, Größe (längste Seite, Breite × Höhe mit oder ohne
// Seitenverhältnis, Prozent), Qualität, als Kopie daneben oder anstelle des Originals. Läuft als Auftrag mit
// Fortschritt; Strg+Z nimmt es zurück. Maß und Namen stehen in nex-core (bildwandel.rs), die Pixel schreibt Qt.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var modell: null
    property var pfade: []
    property var formate: []
    property string vorschauText: ""
    property bool bewegt: false

    readonly property var formatListe: [{ kennung: "", name: qsTr("Wie bisher"), verlust: true }].concat(formate)
    readonly property var format: formatListe[Math.min(formatWahl.currentIndex, formatListe.length - 1)]
    readonly property var groessen: ["original", "laengste", "rahmen", "prozent"]
    readonly property string groesse: groessen[groesseWahl.currentIndex]

    title: qsTr("Bilder umwandeln")
    preferredWidth: Kirigami.Units.gridUnit * 32
    padding: Kirigami.Units.largeSpacing

    function zeigen(m, p) {
        modell = m
        pfade = p
        formate = JSON.parse(Bildwandler.formate())
        bewegt = Bildwandler.bewegtes(p)
        open()
        neuRechnen()
    }

    function wunsch() {
        return JSON.stringify({
            format: format.kennung, groesse: groesse, laengste: laengste.value, breite: breite.value, hoehe: hoehe.value,
            verhaeltnis: verhaeltnis.checked, prozent: prozent.value, vergroessern: vergroessern.checked,
            qualitaet: Math.round(qualitaet.value), ersetzen: zielWahl.currentIndex === 1, metadaten: metadaten.checked
        })
    }

    function neuRechnen() {
        vorschauText = pfade.length > 0 ? Bildwandler.vorschau(pfade[0], wunsch()) : ""
    }

    Timer {
        id: spaeter
        interval: 120
        onTriggered: dialog.neuRechnen()
    }
    function aendern() {
        spaeter.restart()
    }

    function fertig() {
        modell.bilderUmwandeln(pfade, wunsch())
        close()
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.pfade.length === 1 ? qsTr("Umwandeln")
                                            : qsTr("1 Bild umwandeln|%Ln Bilder umwandeln", "", dialog.pfade.length)
            icon.source: "image://symbol/image"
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

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: dialog.bewegt
            type: Kirigami.MessageType.Warning
            text: dialog.pfade.length === 1
                ? qsTr("Das Bild ist bewegt. Umgewandelt bleibt davon nur das erste Einzelbild.")
                : qsTr("Darunter sind bewegte Bilder. Umgewandelt bleibt von ihnen nur das erste Einzelbild.")
        }

        Gruppe {
            titel: qsTr("Format")
            linien: false
            Segmente {
                id: formatWahl
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                namen: dialog.formatListe.map(f => f.name)
                onCurrentIndexChanged: dialog.aendern()
            }
        }

        Gruppe {
            titel: qsTr("Größe")
            Angabe {
                Segmente {
                    id: groesseWahl
                    Layout.fillWidth: true
                    namen: [qsTr("Wie bisher"), qsTr("Längste Seite"), qsTr("Breite × Höhe"), qsTr("Prozent")]
                    onCurrentIndexChanged: dialog.aendern()
                }
            }
            Angabe {
                visible: dialog.groesse === "laengste"
                beschriftung: qsTr("Längste Seite")
                QQC2.SpinBox {
                    id: laengste
                    from: 16
                    to: 20000
                    stepSize: 100
                    value: 1600
                    editable: true
                    onValueChanged: dialog.aendern()
                }
                QQC2.Label { text: qsTr("Pixel") }
                Item { Layout.fillWidth: true }
            }
            Angabe {
                visible: dialog.groesse === "rahmen"
                beschriftung: qsTr("Breite × Höhe")
                QQC2.SpinBox {
                    id: breite
                    from: 1
                    to: 20000
                    stepSize: 100
                    value: 1920
                    editable: true
                    onValueChanged: dialog.aendern()
                }
                QQC2.Label { text: "×" }
                QQC2.SpinBox {
                    id: hoehe
                    from: 1
                    to: 20000
                    stepSize: 100
                    value: 1080
                    editable: true
                    onValueChanged: dialog.aendern()
                }
                QQC2.Label { text: qsTr("Pixel") }
                Item { Layout.fillWidth: true }
            }
            Angabe {
                visible: dialog.groesse === "rahmen"
                QQC2.CheckBox {
                    id: verhaeltnis
                    Layout.fillWidth: true
                    checked: true
                    text: checked ? qsTr("Seitenverhältnis behalten (passt in den Rahmen)")
                                  : qsTr("Seitenverhältnis behalten (aus: genau dieses Maß, verzerrt)")
                    onToggled: dialog.aendern()
                }
            }
            Angabe {
                visible: dialog.groesse === "prozent"
                beschriftung: qsTr("Prozent")
                QQC2.SpinBox {
                    id: prozent
                    from: 1
                    to: 1000
                    stepSize: 5
                    value: 50
                    editable: true
                    onValueChanged: dialog.aendern()
                }
                QQC2.Label { text: "%" }
                Item { Layout.fillWidth: true }
            }
            Angabe {
                visible: dialog.groesse !== "original"
                QQC2.CheckBox {
                    id: vergroessern
                    Layout.fillWidth: true
                    text: qsTr("Kleinere Bilder auch vergrößern")
                    onToggled: dialog.aendern()
                }
            }
        }

        Gruppe {
            titel: qsTr("Qualität")
            visible: dialog.format.verlust
            Angabe {
                QQC2.Slider {
                    id: qualitaet
                    Layout.fillWidth: true
                    from: 10
                    to: 100
                    // Ohne Schrittweite zeichnet der KDE-Stil keine Striche; gerundet wird beim Schicken
                    stepSize: 0
                    value: 85
                }
                QQC2.Label {
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 2
                    horizontalAlignment: Text.AlignRight
                    text: Math.round(qualitaet.value)
                }
            }
        }

        Gruppe {
            titel: qsTr("Ablegen")
            linien: false
            Segmente {
                id: zielWahl
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                namen: [qsTr("Als Kopie daneben"), qsTr("Original ersetzen")]
                onCurrentIndexChanged: dialog.aendern()
            }
            QQC2.CheckBox {
                id: metadaten
                Layout.margins: Kirigami.Units.smallSpacing
                visible: Bildwandler.metadatenGehen()
                checked: true
                text: qsTr("Aufnahmedatum, Ort und Kamera übernehmen")
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: (zielWahl.currentIndex === 1
                       ? qsTr("Das Original kommt in den Papierkorb; Strg+Z holt es zurück.")
                       : qsTr("Das Original bleibt, wie es ist."))
                      + " " + qsTr("Das Änderungsdatum bleibt erhalten.")
                      + (metadaten.visible ? ""
                         : " " + qsTr("Ohne exiv2 gehen Aufnahmedatum, Ort und Kamera verloren."))
            }
        }

        // Am ersten Bild: was daraus wird
        RowLayout {
            Layout.fillWidth: true
            visible: dialog.vorschauText !== ""
            spacing: Kirigami.Units.largeSpacing
            Symbol {
                source: "image://symbol/image"
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                opacity: 0.7
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    font.weight: Font.DemiBold
                    text: dialog.vorschauText.split("\n")[1] || ""
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    opacity: 0.7
                    text: qsTr("%1 Pixel").arg(dialog.vorschauText.split("\n")[0] || "")
                          + (dialog.pfade.length > 1
                             ? " · " + qsTr("und 1 weitere|und %Ln weitere", "", dialog.pfade.length - 1) : "")
                }
            }
        }
    }
}
