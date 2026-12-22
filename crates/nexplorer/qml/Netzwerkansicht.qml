// „Netzwerk“ wie in Dolphin (remote:/), als Kacheln an der Stelle der Liste: oben, was im Netz gefunden wurde (Server
// mit SMB, SFTP, WebDAV; ein Klick richtet sie als Netzlaufwerk ein), darunter Geräte von KDE Connect und was KIO sonst
// erreicht (Freigaben) samt iPhone und iPad am Kabel. Geöffnet wird über kio-fuse oder KDE Connects eigenes sshfs; danach
// steht der Ordner ganz normal in der Liste.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ScrollView {
    id: ansicht

    required property var seite
    property var funde: []
    property var geraete: []
    property bool gesucht: false
    property bool geraeteGesucht: false
    // Was gerade geöffnet wird (Adresse oder kdeconnect:<id>) und was dabei schiefging
    property string wartet: ""
    property string fehler: ""

    signal serverEinrichten(var fund)
    // iPhone oder iPad, wie aus der Seitenleiste
    signal geraetOeffnen(var geraet)

    readonly property var quellen: JSON.parse(Netzwerk.quellen())
    readonly property var aepfel: Geraete.stand < 0 ? [] : JSON.parse(Geraete.liste()).filter(g => g.apfel)
    readonly property string keinApfel: qsTr("Kein iPhone oder iPad gefunden. Entsperr es, steck es neu ein und tippe "
                                             + "darauf auf „Vertrauen“.")
    onAepfelChanged: if (aepfel.length > 0 && fehler === keinApfel) fehler = ""

    function auffrischen() {
        fehler = ""
        gesucht = false
        geraeteGesucht = false
        Netzwerk.suchen()
        Netzwerk.geraeteSuchen()
    }

    // Die anderen Kacheln bleiben dabei bedienbar. Noch einmal auf dieselbe hört auf zu warten: Kommt die Antwort doch
    // noch, geht nichts mehr auf.
    function oeffnen(id, los) {
        fehler = ""
        if (wartet === id) {
            wartet = ""
            return
        }
        wartet = id
        los()
    }

    Connections {
        target: Netzwerk
        function onGefunden(text) {
            ansicht.funde = JSON.parse(text)
            ansicht.gesucht = true
        }
        function onGeraete(text) {
            ansicht.geraete = JSON.parse(text)
            ansicht.geraeteGesucht = true
        }
        function onVerbunden(id, pfad) {
            if (id !== ansicht.wartet)
                return
            ansicht.wartet = ""
            // Inzwischen woanders: nicht dazwischenfunken
            if (!ansicht.visible)
                return
            ansicht.seite.modell.oeffnen(pfad)
            ansicht.seite.fokus()
        }
        function onFehlgeschlagen(id, text) {
            if (id !== ansicht.wartet)
                return
            ansicht.wartet = ""
            ansicht.fehler = text
        }
    }

    component Kachel: QQC2.AbstractButton {
        id: kachel
        property string symbol
        property string titel
        property string zeile
        property bool laeuft: false
        implicitWidth: Kirigami.Units.gridUnit * 13
        implicitHeight: Kirigami.Units.gridUnit * 4
        hoverEnabled: true
        QQC2.ToolTip.text: zeile
        QQC2.ToolTip.visible: hovered && zeile !== ""
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        background: Rectangle {
            radius: Kirigami.Units.cornerRadius * 2
            color: kachel.down ? Qt.alpha(Kirigami.Theme.highlightColor, 0.25)
                 : Qt.alpha(Kirigami.Theme.textColor, kachel.hovered ? 0.09 : 0.045)
            border.width: kachel.visualFocus ? 1 : 0
            border.color: Kirigami.Theme.highlightColor
        }
        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            Item {
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Layout.preferredWidth
                Symbol {
                    anchors.fill: parent
                    visible: !kachel.laeuft
                    source: "image://symbol/" + kachel.symbol
                }
                QQC2.BusyIndicator {
                    anchors.fill: parent
                    visible: kachel.laeuft
                    running: visible
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.rightMargin: Kirigami.Units.largeSpacing
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    text: kachel.titel
                    elide: Text.ElideRight
                    font.weight: Font.DemiBold
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    text: kachel.laeuft ? qsTr("Öffnet … (Klick bricht ab)") : kachel.zeile
                    elide: Text.ElideRight
                    maximumLineCount: 2
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    font: Kirigami.Theme.smallFont
                }
            }
        }
    }

    QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff
    contentWidth: availableWidth

    ColumnLayout {
        width: ansicht.availableWidth
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing * 2
            Layout.bottomMargin: 0
            spacing: Kirigami.Units.smallSpacing
            Symbol {
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Layout.preferredWidth
                source: "image://symbol/network"
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                level: 2
                text: qsTr("Netzwerk")
            }
            Symbolknopf {
                icon.source: "image://symbol/refresh-cw"
                beschriftung: qsTr("Neu suchen")
                enabled: !Netzwerk.sucht
                onClicked: ansicht.auffrischen()
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.rightMargin: Kirigami.Units.largeSpacing * 2
            visible: ansicht.fehler !== ""
            type: Kirigami.MessageType.Warning
            text: Darstellung.klartext(ansicht.fehler)
            showCloseButton: true
            onVisibleChanged: if (!visible) ansicht.fehler = ""
        }

        // ── Im Netz gefunden ──
        QQC2.Label {
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            text: qsTr("Im Netz gefunden")
            font.weight: Font.DemiBold
            opacity: 0.7
        }
        QQC2.Label {
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.fillWidth: true
            visible: ansicht.funde.length === 0
            wrapMode: Text.Wrap
            opacity: 0.7
            text: !ansicht.gesucht || Netzwerk.sucht ? qsTr("Sucht im Netz …")
                : qsTr("Kein Server hat sich gemeldet (gesucht wird über Avahi nach SMB, SFTP und WebDAV). Mit + bei "
                       + "„Netzwerk“ in der Seitenleiste lässt sich einer von Hand eintragen.")
        }
        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.rightMargin: Kirigami.Units.largeSpacing * 2
            spacing: Kirigami.Units.largeSpacing
            visible: ansicht.funde.length > 0
            Repeater {
                model: ansicht.funde
                delegate: Kachel {
                    required property var modelData
                    symbol: "server"
                    titel: modelData.name
                    zeile: modelData.art.toUpperCase() + " · " + modelData.server
                    onClicked: ansicht.serverEinrichten(modelData)
                }
            }
        }

        // ── Geräte und Dienste ──
        QQC2.Label {
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.topMargin: Kirigami.Units.largeSpacing
            text: qsTr("Geräte und Dienste")
            font.weight: Font.DemiBold
            opacity: 0.7
        }
        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.rightMargin: Kirigami.Units.largeSpacing * 2
            Layout.bottomMargin: Kirigami.Units.largeSpacing * 2
            spacing: Kirigami.Units.largeSpacing
            Repeater {
                model: ansicht.geraete
                delegate: Kachel {
                    required property var modelData
                    symbol: "smartphone"
                    titel: modelData.name
                    zeile: "KDE Connect"
                    laeuft: ansicht.wartet === "kdeconnect:" + modelData.id
                    onClicked: ansicht.oeffnen("kdeconnect:" + modelData.id, () => Netzwerk.geraetOeffnen(modelData.id))
                }
            }
            Repeater {
                model: ansicht.aepfel
                delegate: Kachel {
                    required property var modelData
                    symbol: modelData.apfel === "iPad" ? "tablet" : "smartphone"
                    titel: modelData.name
                    zeile: qsTr("%1 am USB-Kabel").arg(modelData.apfel)
                    onClicked: ansicht.geraetOeffnen(modelData)
                }
            }
            Kachel {
                visible: ansicht.aepfel.length === 0
                symbol: "smartphone"
                titel: qsTr("Apple-Geräte")
                zeile: qsTr("iPhone und iPad am USB-Kabel")
                onClicked: ansicht.fehler = ansicht.keinApfel
            }
            Repeater {
                model: ansicht.quellen
                delegate: Kachel {
                    required property var modelData
                    symbol: modelData.symbol
                    titel: modelData.name
                    zeile: modelData.text
                    laeuft: ansicht.wartet === modelData.adresse
                    onClicked: ansicht.oeffnen(modelData.adresse, () => Netzwerk.adresseOeffnen(modelData.adresse))
                }
            }
        }
        QQC2.Label {
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.rightMargin: Kirigami.Units.largeSpacing * 2
            Layout.fillWidth: true
            visible: ansicht.quellen.length === 0
            wrapMode: Text.Wrap
            opacity: 0.7
            text: qsTr("Für freigegebene Ordner im Netz fehlt das Paket „kio-extras“.")
        }
        Item { Layout.fillHeight: true }
    }
}
