// Arbeitsbereiche: die Aufteilung eines Fensters (alle Bereiche und Tabs) unter einem Namen sichern, öffnen,
// umbenennen, auf den jetzigen Stand bringen und löschen. Gespeichert stehen sie in den Einstellungen als JSON:
// [{name, sitzung}], `sitzung` wie in Anordnung.qml.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Dialogfenster {
    id: dialog

    // Das Fenster (Fenster.qml), dessen Aufteilung gemeint ist
    required property var hauptfenster
    readonly property var liste: hauptfenster.arbeitsbereiche
    // Der zuletzt gelöschte und seine Stelle, zum Zurückholen
    property var geloescht: null

    title: qsTr("Arbeitsbereiche")
    preferredWidth: Kirigami.Units.gridUnit * 30

    function zeigen(sichern) {
        geloescht = null
        feld.text = ""
        open()
        // Seit dem letzten Öffnen können welche dazugekommen sein
        nachmessenListe.restart()
        if (sichern || liste.length === 0)
            feld.forceActiveFocus()
    }

    Timer {
        id: nachmessenListe
        interval: 50
        onTriggered: dialog.hoeheAnpassen()
    }

    readonly property bool vorhanden: liste.some(a => a.name === feld.text.trim())

    function sichern() {
        const name = feld.text.trim()
        if (!name)
            return
        hauptfenster.arbeitsbereichSichern(name)
        close()
    }

    // „3 Tabs in 2 Bereichen“
    function beschreibung(sitzung) {
        const bereiche = k => !k ? [] : k.t === "p" ? [k] : [].concat(...(k.k || []).map(bereiche))
        const b = bereiche(sitzung.baum)
        const tabs = b.reduce((n, p) => n + p.tabs.length, 0)
        return b.length === 1 ? qsTr("1 Tab|%Ln Tabs", "", tabs)
                              : qsTr("1 Tab in %1 Bereichen|%Ln Tabs in %1 Bereichen", "", tabs).arg(b.length)
    }

    function zurueckholen() {
        const neu = liste.filter(a => a.name !== geloescht.eintrag.name)
        neu.splice(geloescht.stelle, 0, geloescht.eintrag)
        geloescht = null
        hauptfenster.arbeitsbereicheSetzen(neu)
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Schließen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            Layout.fillWidth: true
            text: qsTr("Die jetzige Aufteilung dieses Fensters mit allen Bereichen und Tabs sichern:")
            wrapMode: Text.Wrap
        }
        RowLayout {
            spacing: Kirigami.Units.smallSpacing
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                placeholderText: qsTr("Name, etwa „Steuer“")
                maximumLength: 60
                onAccepted: dialog.sichern()
            }
            QQC2.Button {
                text: dialog.vorhanden ? qsTr("Ersetzen") : qsTr("Speichern")
                enabled: feld.text.trim() !== ""
                onClicked: dialog.sichern()
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            visible: dialog.liste.length > 0
        }

        Repeater {
            model: dialog.liste
            delegate: RowLayout {
                id: zeile
                required property var modelData
                required property int index
                property bool benennen: false
                // Ein anderer heißt schon so; der ginge sonst still verloren
                readonly property bool vergeben: neuerName.text.trim() !== modelData.name
                                                 && dialog.liste.some(a => a.name === neuerName.text.trim())
                spacing: Kirigami.Units.smallSpacing
                Layout.fillWidth: true

                function umbenennen() {
                    const name = neuerName.text.trim()
                    if (vergeben)
                        return
                    benennen = false
                    if (name && name !== modelData.name)
                        dialog.hauptfenster.arbeitsbereichUmbenennen(modelData.name, name)
                }

                Symbol {
                    source: "image://symbol/layout-panel-left"
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                ColumnLayout {
                    visible: !zeile.benennen
                    spacing: 0
                    Layout.fillWidth: true
                    QQC2.Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        text: zeile.modelData.name
                        elide: Text.ElideRight
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: dialog.beschreibung(zeile.modelData.sitzung)
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                        elide: Text.ElideRight
                    }
                }
                QQC2.TextField {
                    id: neuerName
                    visible: zeile.benennen
                    Layout.fillWidth: true
                    maximumLength: 60
                    onAccepted: zeile.umbenennen()
                    // Esc bricht nur das Umbenennen ab; sonst schlösse es den ganzen Dialog
                    Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
                    Keys.onEscapePressed: zeile.benennen = false
                }
                QQC2.Label {
                    visible: zeile.benennen && zeile.vergeben
                    text: qsTr("Den Namen gibt es schon")
                    color: Kirigami.Theme.negativeTextColor
                }
                Symbolknopf {
                    icon.source: "image://symbol/check"
                    enabled: !zeile.vergeben
                    beschriftung: qsTr("Namen übernehmen")
                    visible: zeile.benennen
                    onClicked: zeile.umbenennen()
                }
                QQC2.Button {
                    text: qsTr("Öffnen")
                    visible: !zeile.benennen
                    onClicked: {
                        const name = zeile.modelData.name
                        dialog.close()
                        dialog.hauptfenster.arbeitsbereichOeffnen(name)
                    }
                }
                Symbolknopf {
                    icon.source: "image://symbol/pencil"
                    beschriftung: qsTr("Umbenennen")
                    visible: !zeile.benennen
                    onClicked: {
                        neuerName.text = zeile.modelData.name
                        zeile.benennen = true
                        neuerName.forceActiveFocus()
                        neuerName.selectAll()
                    }
                }
                Symbolknopf {
                    icon.source: "image://symbol/trash-2"
                    beschriftung: qsTr("Löschen (die Ordner selbst bleiben)")
                    visible: !zeile.benennen
                    onClicked: {
                        const stelle = zeile.index, eintrag = zeile.modelData
                        dialog.geloescht = { stelle: stelle, eintrag: eintrag }
                        dialog.hauptfenster.arbeitsbereicheSetzen(dialog.liste.filter(a => a.name !== eintrag.name))
                    }
                }
            }
        }

        RowLayout {
            visible: dialog.geloescht !== null
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                text: dialog.geloescht ? qsTr("„%1“ gelöscht.").arg(dialog.geloescht.eintrag.name) : ""
                elide: Text.ElideRight
                opacity: 0.7
            }
            QQC2.Button {
                text: qsTr("Zurückholen")
                icon.source: "image://symbol/undo-2"
                onClicked: dialog.zurueckholen()
            }
        }
    }
}
