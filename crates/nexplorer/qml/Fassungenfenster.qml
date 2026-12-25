// Frühere Fassungen einer Datei oder eines Ordners (Rechtsklick › Frühere Fassungen …) aus den Schnappschüssen des
// Systems, bei einer Datei auch aus dem Papierkorb. Eine Datei zeigt jede Fassung einmal; bei einem Ordner steht jeder Schnappschuss da und was heute darin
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
    title: qsTr("Frühere Fassungen: %1").arg(fassungen.pfad.split("/").pop() || "/")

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
        const uhr = d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
        return her === 0 ? qsTr("Heute, %1").arg(uhr) : her === 1 ? qsTr("Gestern, %1").arg(uhr)
            : Qt.locale().toString(d, qsTr("ddd, d. MMMM yyyy")) + ", " + uhr
    }
    function fehltText(z) {
        if (z.fehlt === 0)
            return qsTr("Heute ist noch alles da")
        const mehr = z.fehlt - z.namen.length, namen = z.namen.join(", ")
        return qsTr("Fehlt heute: %1|%Ln fehlen heute: %1", "", z.fehlt)
            .arg(mehr > 0 ? qsTr("%1 und 1 mehr|%1 und %Ln mehr", "", mehr).arg(namen) : namen)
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
                            source: "image://symbol/" + (fassungen.ordner ? "folder-clock" : zeile.modelData.papierkorb ? "trash-2" : "file-clock")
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
                                      + " · " + (!zeile.modelData.papierkorb ? qsTr("gesichert: %1").arg(fenster.zeit(zeile.modelData.gesichert))
                                               : zeile.modelData.gesichert > 0 ? qsTr("im Papierkorb: %1").arg(fenster.zeit(zeile.modelData.gesichert))
                                               : qsTr("im Papierkorb"))
                            }
                        }
                        Symbolknopf {
                            mitText: true
                            icon.source: "image://symbol/eye"
                            beschriftung: qsTr("Ansehen")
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
                            beschriftung: qsTr("Mit der heutigen vergleichen")
                            onClicked: fenster.vergleichen(zeile.modelData.pfad, fassungen.pfad, fenster.zeit(zeile.modelData.geaendert))
                        }
                        Symbolknopf {
                            visible: !fassungen.ordner || zeile.modelData.fehlt > 0
                            mitText: true
                            icon.source: "image://symbol/undo-2"
                            beschriftung: fassungen.ordner ? qsTr("Fehlendes zurückholen") : qsTr("Zurückholen")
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
                text: da ? qsTr("Keine andere Fassung") : qsTr("Keine Schnappschüsse")
                explanation: da ? qsTr("Schnappschüsse entstehen nur von Zeit zu Zeit. In allen steht dieselbe Fassung "
                    + "wie heute, oder es gab sie damals noch nicht. Auch im Papierkorb liegt keine andere.")
                                : qsTr("Für diesen Ort legt das System keine Schnappschüsse an, oder du darfst sie "
                                    + "nicht lesen.")
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.bottomMargin: Kirigami.Units.largeSpacing
                visible: fenster.zeilen.length > 0
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: fassungen.ordner
                    ? qsTr("Aus den Schnappschüssen des Systems. Sie liegen auf derselben Festplatte und ersetzen "
                        + "keine Sicherung.")
                    : qsTr("Aus den Schnappschüssen des Systems und dem Papierkorb. Beides liegt auf derselben Festplatte "
                        + "und ersetzt keine Sicherung.")
            }
        }
    }
}
