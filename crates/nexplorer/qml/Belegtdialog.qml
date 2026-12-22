// „Wer blockiert?“: Auswerfen oder Aushängen ging nicht, weil Programme auf dem Gerät noch etwas offen haben. Zeigt,
// welche (aus /proc, nex-core nutzer.rs) und was sie festhalten; je Programm „Beenden“ (bittet es höflich, wie das
// Schließen über die Leiste), unten „Noch einmal“. Nach dem Beenden sieht das Fenster selbst nach, ob es frei ist.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Das Gerät aus der Seitenleiste ({geraet, name, …}) und ob es ausgeworfen werden sollte
    property var geraet: ({})
    property bool auswerfen: true
    property var nutzer: []
    property string heim: ""
    property string fehler: ""

    signal nochmal(var geraet, bool auswerfen)

    title: geraet.name ? qsTr("„%1“ wird noch benutzt").arg(geraet.name) : qsTr("Das Gerät wird noch benutzt")
    preferredWidth: Kirigami.Units.gridUnit * 30

    function zeigen(g, aus, liste, h) {
        geraet = g
        auswerfen = aus
        nutzer = liste
        heim = h
        fehler = ""
        open()
        hoeheAnpassen()
    }

    function kurz(p) {
        return heim && (p === heim || p.startsWith(heim + "/")) ? "~" + p.slice(heim.length) : p
    }

    function auffrischen() {
        nutzer = JSON.parse(Geraete.nutzerVon(geraet.geraet))
        hoeheAnpassen()
    }

    // Programme brauchen einen Moment, bis sie zu sind
    Timer {
        id: nachsehen
        interval: 700
        onTriggered: dialog.auffrischen()
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.auswerfen ? qsTr("Noch einmal auswerfen") : qsTr("Noch einmal aushängen")
            icon.source: "image://symbol/" + (dialog.auswerfen ? "eject" : "circle-stop")
            onTriggered: {
                dialog.close()
                dialog.nochmal(dialog.geraet, dialog.auswerfen)
            }
        },
        Kirigami.Action {
            text: qsTr("Schließen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        width: parent.width
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: dialog.nutzer.length === 0
                  ? qsTr("Gerade hält kein Programm dieses Kontos mehr etwas darauf fest. Versuch es noch einmal; "
                         + "bleibt es dabei, benutzt es ein Dienst des Systems oder ein anderes Konto.")
                  : dialog.nutzer.length === 1
                  ? qsTr("Dieses Programm hat darauf noch etwas offen. Schließ dort, was zum Gerät gehört, "
                         + "oder beende es.")
                  : qsTr("Diese Programme haben darauf noch etwas offen. Schließ dort, was zum Gerät gehört, "
                         + "oder beende sie.")
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: dialog.fehler !== ""
            type: Kirigami.MessageType.Error
            text: Darstellung.klartext(dialog.fehler)
        }

        Gruppe {
            visible: dialog.nutzer.length > 0
            Repeater {
                model: dialog.nutzer
                delegate: Angabe {
                    id: zeile
                    required property var modelData
                    Symbol {
                        source: "image://symbol/" + (zeile.modelData.arbeitetDort ? "square-terminal" : "app-window")
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        Layout.alignment: Qt.AlignTop
                        Layout.topMargin: 2
                        opacity: 0.7
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            text: zeile.modelData.selbst ? qsTr("nexplorer (dieses Programm)")
                                                          : zeile.modelData.programm
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                            wrapMode: Text.Wrap
                            maximumLineCount: 4
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            text: {
                                const was = zeile.modelData.was.map(p => dialog.kurz(p))
                                const zeigen = was.slice(0, 3).join("\n")
                                const pid = zeile.modelData.pid
                                return (zeile.modelData.arbeitetDort ? qsTr("arbeitet im Ordner · Prozess %1").arg(pid)
                                                                     : qsTr("Prozess %1").arg(pid))
                                       + "\n" + zeigen
                                       + (was.length <= 3 ? ""
                                          : "\n" + qsTr("und 1 weitere|und %Ln weitere", "", was.length - 3))
                            }
                        }
                    }
                    Symbolknopf {
                        mitText: true
                        visible: !zeile.modelData.selbst
                        Layout.alignment: Qt.AlignTop
                        icon.source: "image://symbol/circle-x"
                        beschriftung: qsTr("Beenden")
                        QQC2.ToolTip.text: qsTr("Bittet das Programm, sich zu beenden. Was darin nicht gesichert ist, "
                                                + "kann verloren gehen.")
                        QQC2.ToolTip.visible: hovered
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        onClicked: {
                            dialog.fehler = Geraete.programmBeenden(zeile.modelData.pid)
                            nachsehen.restart()
                        }
                    }
                }
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.nutzer.some(n => n.selbst)
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            text: qsTr("nexplorer selbst hält etwas offen: eine Vorschau oder ein laufender Auftrag. Schließ die "
                       + "Vorschau oder warte, bis der Auftrag fertig ist.")
        }
    }
}
