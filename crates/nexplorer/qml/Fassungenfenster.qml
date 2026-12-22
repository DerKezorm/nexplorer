// Frühere Fassungen einer Datei oder eines Ordners (Rechtsklick › Frühere Fassungen …) aus den Schnappschüssen des
// Systems. Eine Datei zeigt jede Fassung einmal; bei einem Ordner steht jeder Schnappschuss da und was heute darin
// fehlt. Zurückholen ist ein gewöhnlicher Kopierauftrag: Steht die Datei noch da, fragt nexplorer wie immer, was mit
// ihr geschehen soll, und Strg+Z nimmt es zurück.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    // Eine Datei öffnen, einen früheren Ordner zeigen, zwei Dateien vergleichen, Adressen in einen Ordner kopieren
    signal oeffnen(string pfad)
    signal ordnerZeigen(string pfad)
    signal vergleichen(string frueher, string heute, string wann)
    signal zurueckholen(var adressen, string ziel)

    readonly property var zeilen: fassungen.liste ? JSON.parse(fassungen.liste) : []

    width: Kirigami.Units.gridUnit * 38
    height: Kirigami.Units.gridUnit * 28
    minimumWidth: Kirigami.Units.gridUnit * 28
    minimumHeight: Kirigami.Units.gridUnit * 14
    color: Kirigami.Theme.backgroundColor
    title: "Frühere Fassungen: " + (fassungen.pfad.split("/").pop() || "/")

    function zeigen(pfad) {
        fassungen.lesen(pfad)
        show()
        raise()
        requestActivate()
    }
    // Nach dem Zurückholen oder einer Änderung in einem anderen Programm stimmt die Liste nicht mehr
    onActiveChanged: if (active && fassungen.pfad !== "" && !fassungen.laeuft) fassungen.lesen(fassungen.pfad)
    onClosing: fassungen.abbrechen()

    function zeit(ms) {
        const tag = d => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
        const d = new Date(ms), her = Math.round((tag(new Date()) - tag(d)) / 86400000)
        const uhr = Qt.locale().toString(d, "HH:mm")
        return (her === 0 ? "Heute" : her === 1 ? "Gestern" : Qt.locale().toString(d, "ddd, d. MMMM yyyy")) + ", " + uhr
    }
    function fehltText(z) {
        if (z.fehlt === 0)
            return "Heute ist noch alles da"
        const mehr = z.fehlt - z.namen.length
        return (z.fehlt === 1 ? "Fehlt heute: " : z.fehlt + " fehlen heute: ") + z.namen.join(", ") + (mehr > 0 ? " und " + mehr + " mehr" : "")
    }

    Fassungen {
        id: fassungen
    }

    Shortcut {
        sequences: [StandardKey.Cancel, StandardKey.Close]
        onActivated: fenster.close()
    }

    QQC2.ScrollView {
        anchors.fill: parent
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            width: parent.width - 2 * Kirigami.Units.largeSpacing
            x: Kirigami.Units.largeSpacing
            y: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.largeSpacing

            Gruppe {
                visible: fenster.zeilen.length > 0
                Repeater {
                    model: fenster.zeilen
                    delegate: Angabe {
                        id: zeile
                        required property var modelData
                        required property int index
                        Symbol {
                            source: "image://symbol/" + (fassungen.ordner ? "folder-clock" : "file-clock")
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                            opacity: 0.6
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                text: fenster.zeit(fassungen.ordner ? zeile.modelData.gesichert : zeile.modelData.geaendert)
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                font: Kirigami.Theme.smallFont
                                opacity: 0.7
                                textFormat: Text.PlainText
                                text: fassungen.ordner ? fenster.fehltText(zeile.modelData)
                                    : Qt.locale().formattedDataSize(zeile.modelData.groesse, 1)
                                      + " · gesichert: " + fenster.zeit(zeile.modelData.gesichert)
                            }
                        }
                        Symbolknopf {
                            mitText: true
                            icon.source: "image://symbol/eye"
                            beschriftung: "Ansehen"
                            onClicked: {
                                if (!fassungen.ordner)
                                    return fenster.oeffnen(zeile.modelData.pfad)
                                // Der frühere Ordner geht im Fenster dahinter auf
                                fenster.ordnerZeigen(zeile.modelData.pfad)
                                fenster.close()
                            }
                        }
                        Symbolknopf {
                            visible: !fassungen.ordner
                            icon.source: "image://symbol/git-compare"
                            beschriftung: "Mit der heutigen vergleichen"
                            onClicked: fenster.vergleichen(zeile.modelData.pfad, fassungen.pfad, fenster.zeit(zeile.modelData.geaendert))
                        }
                        Symbolknopf {
                            visible: !fassungen.ordner || zeile.modelData.fehlt > 0
                            mitText: true
                            icon.source: "image://symbol/undo-2"
                            beschriftung: fassungen.ordner ? "Fehlendes zurückholen" : "Zurückholen"
                            onClicked: fenster.zurueckholen(fassungen.holbar(zeile.index), fassungen.ziel())
                        }
                    }
                }
            }

            Kirigami.PlaceholderMessage {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.gridUnit * 4
                visible: fenster.zeilen.length === 0 && !fassungen.laeuft
                readonly property bool da: fassungen.pfad !== "" && fassungen.moeglich(fassungen.pfad)
                icon.source: "image://symbol/file-clock"
                text: da ? "Keine andere Fassung" : "Keine Schnappschüsse"
                explanation: da ? "In allen Schnappschüssen steht dieselbe Fassung wie heute, oder es gab sie damals noch nicht."
                                : "Für diesen Ort legt das System keine Schnappschüsse an, oder du darfst sie nicht lesen."
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.bottomMargin: Kirigami.Units.largeSpacing
                visible: fenster.zeilen.length > 0
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: "Aus den Schnappschüssen des Systems. Sie liegen auf derselben Festplatte und ersetzen keine Sicherung."
            }
        }
    }
}
