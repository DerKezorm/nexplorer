// Fotos importieren (Rechtsklick auf Karte, Kamera oder iPhone, Hinweis im Ordner): Ziel, Ordner nach Aufnahmedatum, nur
// Neues, und vorher sehen, was kommt. Läuft als Auftrag mit Fortschritt; Strg+Z nimmt es zurück. Auf dem Gerät wird nur
// gelesen (nex-core/src/fotoimport.rs).

import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Was auf dem Gerät liegt und wohin es geht; `geraet` wie in der Seitenleiste
    property var geraet: ({})
    property string ziel: ""
    readonly property var ordnungen: ["jahr", "tag", "monat", "keine"]
    readonly property var plan: importieren.plan === "" ? null : JSON.parse(importieren.plan)
    readonly property bool zuVoll: plan !== null && plan.frei >= 0 && plan.frei < plan.bytes
    readonly property bool geht: plan !== null && plan.dateien > 0 && !zuVoll && !plan.aufGeraet

    // Alles da: `auswerfen`, wenn gewünscht
    signal geholt(var geraet, string ziel, bool auswerfen, bool heil, string text)

    title: qsTr("Fotos importieren")
    preferredWidth: Kirigami.Units.gridUnit * 32

    // Gemerkt fürs nächste Mal
    Settings {
        id: merker
        category: "Fotoimport"
    }

    function zeigen(g) {
        geraet = g
        ziel = String(merker.value("ziel", "")) || importieren.bilderordner()
        ordnungWahl.currentIndex = Math.max(0, ordnungen.indexOf(String(merker.value("ordnung", "jahr"))))
        nurNeues.checked = String(merker.value("nurNeues", true)) === "true"
        auswerfen.checked = String(merker.value("auswerfen", false)) === "true"
        open()
        koerper.forceActiveFocus()
        importieren.suchen(g.ort)
    }

    function rechnen() {
        if (visible)
            importieren.planen(ziel, ordnungen[ordnungWahl.currentIndex], nurNeues.checked)
    }

    function fertig() {
        // Eben noch etwas geändert: erst zu Ende rechnen
        if (!importieren.holen())
            return
        merker.setValue("ziel", ziel)
        merker.setValue("ordnung", ordnungen[ordnungWahl.currentIndex])
        merker.setValue("nurNeues", nurNeues.checked)
        merker.setValue("auswerfen", auswerfen.checked)
        const g = geraet
        g.danachAuswerfen = auswerfen.visible && auswerfen.checked
        unterwegs[g.ort] = g
        close()
    }
    // Quelle → Gerät, solange der Auftrag läuft
    property var unterwegs: ({})

    onClosed: importieren.abbrechen()

    function groesse(b) {
        return Qt.locale().formattedDataSize(b, 1)
    }
    function dateienText(n) {
        return qsTr("1 Datei|%Ln Dateien", "", n)
    }

    Fotoimport {
        id: importieren
        onSuchtChanged: if (!sucht) dialog.rechnen()
        onPlanChanged: anpassen.restart()
        onGeholt: (quelle, wohin, heil, text) => {
            const g = dialog.unterwegs[quelle] || ({})
            delete dialog.unterwegs[quelle]
            dialog.geholt(g, wohin, heil && !!g.danachAuswerfen, heil, text)
        }
    }
    // Erst wenn der Text sich gesetzt hat
    Timer {
        id: anpassen
        interval: 50
        onTriggered: dialog.hoeheAnpassen()
    }

    QD.FolderDialog {
        id: zielwahl
        title: qsTr("Wohin mit den Fotos?")
        currentFolder: "file://" + encodeURI(dialog.ziel).replace(/#/g, "%23").replace(/\?/g, "%3F")
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            if (p) {
                dialog.ziel = p
                dialog.rechnen()
            }
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.geht ? qsTr("1 Datei importieren|%Ln Dateien importieren", "", dialog.plan.dateien)
                              : qsTr("Importieren")
            icon.source: "image://symbol/import"
            enabled: dialog.geht
            onTriggered: if (dialog.geht) dialog.fertig()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        id: koerper
        spacing: Kirigami.Units.largeSpacing
        focus: true
        // Knöpfe mit dem Fokus nehmen die Eingabetaste für sich
        Keys.onReturnPressed: e => { if (!e.isAutoRepeat && dialog.geht) dialog.fertig() }
        Keys.onEnterPressed: e => { if (!e.isAutoRepeat && dialog.geht) dialog.fertig() }

        // Was da ist und was davon kommt
        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing
            Item {
                Layout.preferredWidth: Kirigami.Units.iconSizes.large
                Layout.preferredHeight: Kirigami.Units.iconSizes.large
                Symbol {
                    anchors.fill: parent
                    visible: !warten.visible
                    source: "image://symbol/camera"
                    opacity: 0.8
                }
                QQC2.BusyIndicator {
                    id: warten
                    anchors.fill: parent
                    visible: importieren.fehler === "" && dialog.plan === null
                    running: visible && dialog.visible
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    font.weight: Font.DemiBold
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.2
                    text: {
                        const p = dialog.plan
                        if (importieren.fehler !== "")
                            return importieren.fehler
                        if (p === null)
                            return qsTr("Sieht nach, was auf „%1“ liegt …").arg(dialog.geraet.name || "")
                        if (p.dateien === 0)
                            return p.bekannt > 0 ? qsTr("Nichts Neues, alles ist schon importiert")
                                                 : qsTr("Keine Fotos gefunden")
                        const fotos = p.fotos > 0 ? qsTr("1 Foto|%Ln Fotos", "", p.fotos) : ""
                        const filme = p.filme > 0 ? qsTr("1 Film|%Ln Filme", "", p.filme) : ""
                        const was = fotos && filme ? qsTr("%1 und %2").arg(fotos).arg(filme)
                                                   : fotos || filme || dialog.dateienText(p.dateien)
                        return was + ", " + dialog.groesse(p.bytes)
                    }
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    text: {
                        const p = dialog.plan
                        if (p === null)
                            return importieren.gefunden > 0
                                ? qsTr("%1 von %2 angesehen").arg(importieren.angesehen).arg(importieren.gefunden) : " "
                        const teile = []
                        if (p.bekannt > 0 && p.dateien > 0)
                            teile.push(qsTr("1 schon importiert|%Ln schon importiert", "", p.bekannt))
                        teile.push(qsTr("auf dem Gerät wird nichts geändert oder gelöscht"))
                        const satz = teile.join(" · ")
                        return satz.charAt(0).toUpperCase() + satz.slice(1)
                    }
                }
            }
        }

        Gruppe {
            titel: qsTr("Wohin", "Import")
            Angabe {
                beschriftung: qsTr("Ordner")
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    text: dialog.ziel
                }
                QQC2.Button {
                    text: qsTr("Ändern …")
                    icon.source: "image://symbol/folder-open"
                    onClicked: zielwahl.open()
                    Keys.onReturnPressed: click()
                    Keys.onEnterPressed: click()
                }
            }
            Angabe {
                beschriftung: qsTr("Darin ordnen")
                Segmente {
                    id: ordnungWahl
                    Layout.fillWidth: true
                    namen: [qsTr("Jahr und Tag", "ordnen"), qsTr("Tag", "ordnen"), qsTr("Monat", "ordnen"),
                        qsTr("Gar nicht", "ordnen")]
                    onCurrentIndexChanged: dialog.rechnen()
                }
            }
            Angabe {
                visible: dialog.plan !== null && (dialog.plan.aufGeraet || dialog.zuVoll)
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.negativeTextColor
                    text: dialog.plan === null ? "" : dialog.plan.aufGeraet
                        ? qsTr("Dieser Ordner liegt auf dem Gerät selbst. Bitte einen anderen wählen.")
                        : qsTr("Dort ist zu wenig Platz: frei sind %1.").arg(dialog.groesse(dialog.plan.frei))
                }
            }
        }

        Gruppe {
            titel: qsTr("Was", "Import")
            linien: false
            QQC2.CheckBox {
                id: nurNeues
                Layout.fillWidth: true
                text: qsTr("Nur, was noch nicht importiert ist")
                onToggled: dialog.rechnen()
            }
            QQC2.CheckBox {
                id: auswerfen
                Layout.fillWidth: true
                visible: !!dialog.geraet.wechselbar
                text: qsTr("Danach auswerfen")
            }
        }

        // Je Tag eine Zeile, die neuesten zuerst
        Gruppe {
            titel: qsTr("Neue Ordner und wie viel hineinkommt")
            visible: dialog.plan !== null && dialog.plan.dateien > 0 && ordnungWahl.currentIndex < 3
            linien: false
            QQC2.ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(tage.contentHeight, Kirigami.Units.gridUnit * 7)
                ListView {
                    id: tage
                    clip: true
                    model: dialog.plan ? dialog.plan.ordner.slice().reverse() : []
                    delegate: RowLayout {
                        required property var modelData
                        width: ListView.view.width - Kirigami.Units.gridUnit
                        height: Kirigami.Units.gridUnit * 1.4
                        spacing: Kirigami.Units.smallSpacing
                        Symbol {
                            source: "image://symbol/folder"
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                            opacity: 0.7
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: modelData[0]
                        }
                        QQC2.Label {
                            opacity: 0.7
                            text: dialog.dateienText(modelData[1])
                        }
                    }
                }
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            visible: dialog.plan !== null && dialog.plan.ohneDatum > 0 && ordnungWahl.currentIndex < 3
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            text: dialog.plan === null ? ""
                : qsTr("Bei 1 Datei steht kein Aufnahmedatum; dort zählt, wann die Datei zuletzt geändert wurde.|"
                    + "Bei %Ln Dateien steht kein Aufnahmedatum; dort zählt, wann die Datei zuletzt geändert wurde.",
                    "", dialog.plan.ohneDatum)
        }
        Item {
            Layout.fillHeight: true
        }
    }
}
