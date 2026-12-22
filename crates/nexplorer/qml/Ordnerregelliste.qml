// Einstellungen › Allgemein: alle Ordner mit Regeln (Regelfenster.qml), zum Bearbeiten und Anlegen

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import QtQuick.Window
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Gruppe {
    id: gruppe

    required property var seite
    readonly property var liste: { Ordnerregeln.stand; return JSON.parse(Ordnerregeln.ordner()) }
    readonly property string downloads: Ordnerregeln.downloads()

    function zeigen(ordner) {
        lader.active = true
        lader.item.transientParent = gruppe.Window.window
        lader.item.zeigen(ordner)
    }

    titel: qsTr("Regeln für Ordner")

    QQC2.Label {
        Layout.fillWidth: true
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        wrapMode: Text.Wrap
        font: Kirigami.Theme.smallFont
        opacity: 0.7
        text: qsTr("Etwa um Downloads aufzuräumen: nexplorer schlägt vor, was mit neuen Dateien geschehen soll, und "
                   + "tut es erst, wenn du es bestätigst. Regeln gibt es auch mit einem Rechtsklick auf den Ordner.")
    }
    Repeater {
        model: gruppe.liste
        delegate: RowLayout {
            id: zeile
            required property var modelData
            Layout.fillWidth: true
            Layout.minimumHeight: Kirigami.Units.gridUnit * 2.2
            spacing: Kirigami.Units.smallSpacing
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    textFormat: Text.PlainText
                    text: zeile.modelData.kurz
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    font: Kirigami.Theme.smallFont
                    opacity: 0.7
                    text: zeile.modelData.an === zeile.modelData.anzahl
                          ? qsTr("1 Regel|%Ln Regeln", "", zeile.modelData.anzahl)
                          : qsTr("1 Regel, davon %1 eingeschaltet|%Ln Regeln, davon %1 eingeschaltet", "",
                                 zeile.modelData.anzahl).arg(zeile.modelData.an)
                }
            }
            Symbolknopf {
                icon.source: "image://symbol/pencil"
                beschriftung: qsTr("Regeln bearbeiten")
                onClicked: gruppe.zeigen(zeile.modelData.ordner)
            }
            Symbolknopf {
                icon.source: "image://symbol/x"
                beschriftung: qsTr("Alle Regeln dieses Ordners entfernen")
                onClicked: Ordnerregeln.setzen(zeile.modelData.ordner, "[]")
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        spacing: Kirigami.Units.smallSpacing
        QQC2.Button {
            visible: gruppe.downloads !== "" && !gruppe.liste.some(o => o.ordner === gruppe.downloads)
            text: qsTr("Downloads aufräumen …")
            icon.source: "image://symbol/wand-sparkles"
            onClicked: gruppe.zeigen(gruppe.downloads)
        }
        QQC2.Button {
            text: qsTr("Anderer Ordner …")
            icon.source: "image://symbol/folder-plus"
            onClicked: ordnerwahl.open()
        }
        Item { Layout.fillWidth: true }
    }

    QD.FolderDialog {
        id: ordnerwahl
        title: qsTr("Regeln für welchen Ordner?")
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            if (p)
                gruppe.zeigen(p)
        }
    }
    Loader {
        id: lader
        active: false
        sourceComponent: Component {
            Regelfenster {
                seite: gruppe.seite
            }
        }
    }
}
