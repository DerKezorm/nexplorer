// Netzlaufwerk hinzufügen oder bearbeiten: Art, Server, Freigabe oder Ordner, Benutzer, Name. Oben, was sich im Netz
// meldet (Avahi), zum Übernehmen mit einem Klick. Eine eingefügte Adresse wie smb://nas/Fotos füllt alle Felder.
// Das Passwort fragt erst das Verbinden (Anmeldedialog.qml), damit es nur im Schlüsselbund landet.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Gesetzt beim Bearbeiten
    property string vid: ""
    property var funde: []
    property bool gesucht: false
    property string fehler: ""

    // Gespeichert; beim Hinzufügen wird danach gleich verbunden
    signal gespeichert(string vid, bool neu)

    title: vid ? qsTr("Netzlaufwerk bearbeiten") : qsTr("Netzlaufwerk hinzufügen")
    preferredWidth: Kirigami.Units.gridUnit * 30
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    readonly property var arten: [
        { text: qsTr("SMB (Windows-Freigabe, NAS)"), art: "smb", port: 445 },
        { text: "SFTP (SSH)", art: "sftp", port: 22 },
        { text: "WebDAV", art: "webdav", port: 80 },
        { text: qsTr("WebDAV über HTTPS"), art: "webdavs", port: 443 }
    ]
    readonly property string art: arten[artWahl.currentIndex].art

    function angaben() {
        return { id: vid, art: art, server: server.text, port: port.text, ordner: ordner.text, benutzer: benutzer.text,
                 name: name.text }
    }
    readonly property var vorschau: {
        art; server.text; port.text; ordner.text; benutzer.text; name.text
        return JSON.parse(Netzwerk.vorschau(JSON.stringify(angaben())))
    }

    function setzen(a) {
        artWahl.currentIndex = Math.max(0, arten.findIndex(x => x.art === a.art))
        server.text = a.server || ""
        port.text = a.port ? String(a.port) : ""
        ordner.text = a.ordner || ""
        benutzer.text = a.benutzer || ""
        name.text = a.name || ""
    }

    function neu() {
        vid = ""
        namenMerken.checked = false
        fehler = ""
        setzen({ art: "smb" })
        funde = []
        gesucht = false
        open()
        server.forceActiveFocus()
        Netzwerk.suchen()
    }

    function bearbeiten(id) {
        vid = id
        fehler = ""
        setzen(JSON.parse(Netzwerk.angaben(id)))
        namenMerken.checked = JSON.parse(Namen.angaben(id)).an
        funde = []
        gesucht = true
        open()
        server.forceActiveFocus()
    }

    function fertig() {
        const antwort = JSON.parse(Netzwerk.speichern(JSON.stringify(angaben())))
        if (antwort.fehler) {
            fehler = antwort.fehler
            return
        }
        const warNeu = vid === ""
        if (JSON.parse(Namen.angaben(antwort.id)).an !== namenMerken.checked) {
            const e = JSON.parse(Netzwerk.liste()).find(e => e.id === antwort.id) || {}
            Namen.schalten(antwort.id, e.name || "", e.zustand === "verbunden" ? e.pfad : "", namenMerken.checked)
        }
        close()
        gespeichert(antwort.id, warNeu)
    }

    Connections {
        target: Netzwerk
        function onGefunden(text) {
            dialog.funde = JSON.parse(text)
            dialog.gesucht = true
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: dialog.vid ? qsTr("Speichern") : qsTr("Verbinden")
            icon.source: dialog.vid ? "image://symbol/check" : "image://symbol/plug"
            enabled: dialog.vorschau.fehler === ""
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

        // Was sich im Netz meldet
        ColumnLayout {
            Layout.fillWidth: true
            visible: !dialog.vid
            spacing: Kirigami.Units.smallSpacing

            RowLayout {
                QQC2.Label {
                    text: qsTr("Im Netzwerk")
                    font.bold: true
                    Layout.fillWidth: true
                }
                QQC2.BusyIndicator {
                    visible: Netzwerk.sucht
                    running: visible
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                QQC2.ToolButton {
                    visible: !Netzwerk.sucht
                    text: qsTr("Neu suchen")
                    onClicked: Netzwerk.suchen()
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 20
                visible: dialog.funde.length === 0
                wrapMode: Text.WordWrap
                opacity: 0.7
                text: Netzwerk.sucht ? qsTr("Suche nach Geräten mit SMB, SFTP oder WebDAV …")
                    : qsTr("Kein Gerät hat sich gemeldet. Viele NAS kündigen sich nicht an; dann unten den Namen oder "
                           + "die IP-Adresse eintragen, oder eine Adresse wie smb://nas/Fotos einfügen.")
            }
            Repeater {
                model: dialog.funde
                delegate: QQC2.ItemDelegate {
                    required property var modelData
                    Layout.fillWidth: true
                    icon.source: "image://symbol/" + (modelData.art.startsWith("webdav") ? "cloud" : "server")
                    icon.width: Kirigami.Units.iconSizes.small
                    icon.height: Kirigami.Units.iconSizes.small
                    text: Darstellung.klartext(modelData.name + "  ·  " + modelData.art.toUpperCase() + "  ·  " + modelData.server)
                    onClicked: {
                        dialog.setzen(Object.assign({}, modelData, { name: "" }))
                        dialog.fehler = ""
                        // Bei SMB fehlt noch die Freigabe
                        (dialog.art === "smb" && !ordner.text ? ordner : benutzer).forceActiveFocus()
                    }
                }
            }
            Kirigami.Separator {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
            }
        }

        Kirigami.FormLayout {
            Layout.fillWidth: true

            QQC2.ComboBox {
                id: artWahl
                Kirigami.FormData.label: qsTr("Art:")
                model: dialog.arten
                textRole: "text"
            }
            QQC2.TextField {
                id: server
                onAccepted: if (dialog.vorschau.fehler === "") dialog.fertig()
                Kirigami.FormData.label: qsTr("Server:")
                placeholderText: qsTr("nas.local oder 192.168.1.10")
                // Eine ganze Adresse eingefügt: auf die Felder verteilen
                onTextEdited: {
                    if (text.indexOf("://") < 0)
                        return
                    const a = Netzwerk.ausAdresse(text)
                    if (a)
                        dialog.setzen(Object.assign(JSON.parse(a), { name: name.text }))
                }
            }
            QQC2.TextField {
                id: port
                onAccepted: if (dialog.vorschau.fehler === "") dialog.fertig()
                Kirigami.FormData.label: qsTr("Port:")
                placeholderText: qsTr("%1 (Standard)").arg(dialog.arten[artWahl.currentIndex].port)
                validator: IntValidator { bottom: 1; top: 65535 }
                implicitWidth: Kirigami.Units.gridUnit * 8
            }
            QQC2.TextField {
                id: ordner
                onAccepted: if (dialog.vorschau.fehler === "") dialog.fertig()
                Kirigami.FormData.label: dialog.art === "smb" ? qsTr("Freigabe:") : qsTr("Ordner:")
                placeholderText: dialog.art === "smb" ? qsTr("z. B. Fotos oder Fotos/2026") : qsTr("leer: ganz oben")
            }
            QQC2.TextField {
                id: benutzer
                onAccepted: if (dialog.vorschau.fehler === "") dialog.fertig()
                Kirigami.FormData.label: qsTr("Benutzer:")
                placeholderText: dialog.art === "sftp" ? qsTr("leer: wie hier angemeldet")
                                                       : qsTr("leer: ohne Anmeldung oder gefragt")
            }
            QQC2.TextField {
                id: name
                Kirigami.FormData.label: qsTr("Name:")
                placeholderText: dialog.vorschau.name || qsTr("so heißt es in der Seitenleiste")
                onAccepted: if (dialog.vorschau.fehler === "") dialog.fertig()
            }
            QQC2.CheckBox {
                id: namenMerken
                Kirigami.FormData.label: qsTr("Suche:")
                text: qsTr("Dateinamen merken")
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 20
            wrapMode: Text.WordWrap
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            text: qsTr("Dann findet die Suche hier sofort etwas, auch wenn das Gerät aus ist. nexplorer merkt sich "
                       + "dafür Namen, Größe und Datum auf diesem Computer und frischt sie höchstens einmal am Tag "
                       + "auf.")
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 20
            wrapMode: Text.WrapAnywhere
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            visible: dialog.vorschau.adresse !== ""
            textFormat: Text.PlainText
            text: qsTr("Adresse: %1").arg(dialog.vorschau.adresse)
        }
        // Kein Verbot: im eigenen Heimnetz ist das oft gewollt
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 20
            type: Kirigami.MessageType.Warning
            visible: dialog.art === "webdav"
            text: qsTr("Ohne Verschlüsselung: Passwort und Dateien kann jeder im selben Netz mitlesen. Nimm das nur im "
                       + "eigenen Netz, sonst „WebDAV über HTTPS“.")
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 20
            type: Kirigami.MessageType.Error
            visible: text !== ""
            onVisibleChanged: dialog.nachkommen()
            onTextChanged: dialog.nachkommen()
            text: Darstellung.klartext(dialog.fehler || (server.text.trim() !== "" ? dialog.vorschau.fehler : ""))
        }
    }
}
