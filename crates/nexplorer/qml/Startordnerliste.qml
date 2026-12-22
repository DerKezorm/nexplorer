// Einstellungen › Allgemein: die festen Ordner anderer Programme im Öffnen- und Speichern-Dialog, zum Ansehen und
// Entfernen. Festgelegt werden sie im Dialog selbst (Startordnerknopf.qml).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Gruppe {
    id: gruppe

    property var liste: []
    property string fehler: ""

    // Der Dialog ist ein eigener Prozess: jedes Mal frisch nachsehen
    function auffrischen() {
        liste = JSON.parse(Dateiwahl.festeOrdner())
    }
    Component.onCompleted: auffrischen()
    onVisibleChanged: if (visible) auffrischen()

    titel: qsTr("Feste Ordner beim Öffnen und Speichern")

    QQC2.Label {
        Layout.fillWidth: true
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        font: gruppe.liste.length > 0 ? Kirigami.Theme.smallFont : Kirigami.Theme.defaultFont
        opacity: 0.7
        text: gruppe.fehler || (gruppe.liste.length > 0
              ? qsTr("Hier beginnt der Dialog dieser Programme immer. Speichern sie eine schon offene Datei, beginnt "
                     + "er neben ihr.")
              : qsTr("Noch keine. Die Nadel oben im Öffnen- und Speichern-Dialog legt für das Programm, das ihn zeigt, "
                     + "einen Ordner fest."))
    }
    Repeater {
        model: gruppe.liste
        delegate: RowLayout {
            id: zeile
            required property var modelData
            Layout.fillWidth: true
            Layout.minimumHeight: Kirigami.Units.gridUnit * 2.2
            spacing: Kirigami.Units.largeSpacing
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    textFormat: Text.PlainText
                    text: (zeile.modelData.speichern ? qsTr("%1 · Speichern")
                                                     : qsTr("%1 · Öffnen")).arg(zeile.modelData.name)
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    textFormat: Text.PlainText
                    font: Kirigami.Theme.smallFont
                    opacity: 0.7
                    text: zeile.modelData.kurz
                }
            }
            Symbolknopf {
                icon.source: "image://symbol/x"
                beschriftung: qsTr("Entfernen")
                onClicked: {
                    gruppe.fehler = Dateiwahl.festSetzen(zeile.modelData.programm, zeile.modelData.speichern, "")
                    gruppe.auffrischen()
                }
            }
        }
    }
}
