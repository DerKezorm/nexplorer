// Passwort für ein Netzlaufwerk. Wer „merken“ lässt, findet es beim nächsten Mal im Schlüsselbund des Systems
// (KWallet oder GNOME-Schlüsselbund); nexplorer selbst speichert keine Passwörter.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property string vid: ""
    property var angaben: ({})
    property string hinweis: ""

    // Abgebrochen: das Fenster wartet nicht mehr auf diese Verbindung
    signal abgebrochen(string vid)

    title: qsTr("Anmelden bei „%1“").arg(angaben.name || "")
    preferredWidth: Kirigami.Units.gridUnit * 24
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    property bool angemeldet: false

    function fragen(id, text) {
        vid = id
        angaben = JSON.parse(Netzwerk.angaben(id))
        hinweis = text
        benutzer.text = angaben.benutzer || ""
        passwort.text = ""
        angemeldet = false
        open()
        ;(benutzer.text ? passwort : benutzer).forceActiveFocus()
    }

    function anmelden() {
        // Anderer Benutzer: das ist eine andere Adresse, also erst die Verbindung ändern
        if (benutzer.text.trim() !== (angaben.benutzer || ""))
            Netzwerk.speichern(JSON.stringify(Object.assign({}, angaben, { benutzer: benutzer.text.trim() })))
        Netzwerk.verbinden(vid, passwort.text, merken.checked)
        passwort.text = ""
        angemeldet = true
        close()
    }

    onClosed: {
        passwort.text = ""
        if (!angemeldet)
            abgebrochen(vid)
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Anmelden")
            icon.source: "image://symbol/key-round"
            enabled: passwort.text !== ""
            onTriggered: dialog.anmelden()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 18
            wrapMode: Text.WrapAnywhere
            opacity: 0.7
            textFormat: Text.PlainText
            text: Netzwerk.stand >= 0 && dialog.vid ? (JSON.parse(Netzwerk.liste()).find(e => e.id === dialog.vid) || {}).adresse || "" : ""
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 18
            type: Kirigami.MessageType.Warning
            visible: dialog.hinweis !== ""
            text: Darstellung.klartext(dialog.hinweis)
        }
        Kirigami.FormLayout {
            Layout.fillWidth: true
            QQC2.TextField {
                id: benutzer
                Kirigami.FormData.label: qsTr("Benutzer:")
                onAccepted: passwort.forceActiveFocus()
            }
            Kirigami.PasswordField {
                id: passwort
                Kirigami.FormData.label: qsTr("Passwort:")
                onAccepted: if (text !== "") dialog.anmelden()
            }
            QQC2.CheckBox {
                id: merken
                text: qsTr("Im Schlüsselbund merken")
                checked: true
            }
        }
    }
}
