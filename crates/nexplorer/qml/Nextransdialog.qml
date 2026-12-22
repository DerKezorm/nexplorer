// „In nextrans-Schublade legen …“ aus dem Teilen-Menü: fragt nach der Schublade (eigene und geteilte mit „Bearbeiten“,
// oben eine neue mit 1, 7 oder 30 Tagen, wenn der Schlüssel das darf), lädt hoch und zeigt am Ende die Schublade und
// auf Wunsch den Link für Gäste. Das Hochladen läuft weiter, wenn das Fenster zugeht; das Ende meldet die Statuszeile.
// Die Verbindung selbst steht unter Einstellungen › Verbindungen (nextrans.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var pfade: []
    // wahl, senden, fertig
    property string stufe: "wahl"
    property bool laedt: false
    property string fehler: ""
    property var eigene: []
    property var geteilte: []
    property int laengste: 90
    property var ziel: null
    property int angekommen: 0
    property string gastlink: ""
    property bool holtLink: false
    // Eine neue Schublade ist angefragt
    property bool legtAn: false
    onStufeChanged: Qt.callLater(hoeheAnpassen)

    signal meldung(string text)
    signal gescheitert(string text)

    title: stufe === "wahl" ? qsTr("In welche Schublade?") : ziel ? qsTr("In „%1“").arg(ziel.name) : "nextrans"
    preferredWidth: Kirigami.Units.gridUnit * 26

    function zeigen(liste) {
        pfade = liste
        stufe = Nextrans.laeuft ? "senden" : "wahl"
        fehler = ""
        gastlink = ""
        neuName.text = ""
        if (stufe === "wahl") {
            laedt = true
            Nextrans.schubladenLaden()
        }
        open()
    }

    function waehlen(s) {
        ziel = s
        stufe = "senden"
        fehler = ""
        angekommen = 0
        Nextrans.senden(s.id, JSON.stringify(pfade))
    }

    // „Noch 6 Tage“ wie die App; ∞ bei einer Schublade ohne Ende
    function restzeit(s) {
        if (!s.expires_at)
            return "∞"
        const stunden = (Date.parse(s.expires_at) - Date.now()) / 3600000
        if (stunden < 1)
            return qsTr("Läuft gleich ab")
        if (stunden < 24)
            return qsTr("Noch 1 Stunde|Noch %Ln Stunden", "", Math.round(stunden))
        return qsTr("Noch 1 Tag|Noch %Ln Tage", "", Math.round(stunden / 24))
    }

    // Was wohin geht, oben neben dem Zeichen
    readonly property string kopfzeile: {
        const n = pfade.length, konto = Nextrans.konto
        const name = n === 1 ? pfade[0].split("/").pop() : ""
        if (stufe === "wahl" && n === 1)
            return konto ? Sprache.fuellen(qsTr("„%1“ nach nextrans (%2)"), [name, konto])
                         : qsTr("„%1“ nach nextrans").arg(name)
        if (stufe === "wahl")
            return konto ? qsTr("1 Element nach nextrans (%1)|%Ln Elemente nach nextrans (%1)", "", n).arg(konto)
                         : qsTr("1 Element nach nextrans|%Ln Elemente nach nextrans", "", n)
        if (stufe === "senden")
            return n === 1 ? qsTr("„%1“ geht nach nextrans …").arg(name)
                           : qsTr("1 Element geht nach nextrans …|%Ln Elemente gehen nach nextrans …", "", n)
        return konto ? "nextrans · " + konto : "nextrans"
    }

    Connections {
        target: Nextrans
        function onSchubladen(antwort) {
            const a = JSON.parse(antwort)
            dialog.laedt = false
            dialog.fehler = a.fehler || ""
            dialog.eigene = a.own || []
            dialog.geteilte = a.shared || []
            dialog.laengste = a.longest_days || 90
            Qt.callLater(dialog.hoeheAnpassen)
        }
        function onAngelegt(antwort) {
            // Nur die eigene Anfrage (die Seitenleiste legt auch Schubladen an)
            if (!dialog.legtAn)
                return
            dialog.legtAn = false
            const a = JSON.parse(antwort)
            dialog.laedt = false
            if (a.fehler)
                dialog.fehler = a.fehler
            else
                dialog.waehlen(a)
        }
        function onFertig(fehler, anzahl) {
            // Aus der Dateiliste hochgeladen: das meldet die Seite
            if (Nextrans.aus_liste)
                return
            dialog.angekommen = anzahl
            dialog.fehler = fehler
            dialog.stufe = "fertig"
            if (dialog.visible)
                return
            if (fehler)
                dialog.gescheitert("nextrans: " + fehler)
            else
                dialog.meldung(qsTr("Eine Datei in „%1“ gelegt.|%Ln Dateien in „%1“ gelegt.", "", anzahl)
                               .arg(dialog.ziel ? dialog.ziel.name : ""))
        }
        function onGastlink(adresse, fehler) {
            dialog.holtLink = false
            dialog.gastlink = adresse
            if (fehler)
                dialog.fehler = fehler
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing
            Image {
                source: "qrc:/symbole/nextrans.svg"
                sourceSize.width: Kirigami.Units.iconSizes.medium
                sourceSize.height: Kirigami.Units.iconSizes.medium
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Kirigami.Units.iconSizes.medium
            }
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.7
                textFormat: Text.PlainText
                text: dialog.kopfzeile
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: dialog.fehler !== ""
            type: dialog.stufe === "fertig" && dialog.fehler === qsTr("Abgebrochen.") ? Kirigami.MessageType.Information
                                                                                     : Kirigami.MessageType.Error
            text: Darstellung.klartext(dialog.fehler)
        }

        // ---- Neue Schublade ----
        Gruppe {
            visible: dialog.stufe === "wahl" && Nextrans.darf_anlegen
            titel: qsTr("Neue Schublade")
            Angabe {
                QQC2.TextField {
                    id: neuName
                    Layout.fillWidth: true
                    placeholderText: qsTr("Name")
                    onAccepted: if (text.trim()) neuKnopf.clicked()
                }
                QQC2.ComboBox {
                    id: neuDauer
                    readonly property var tage: [1, 7, 30].filter(t => t <= dialog.laengste)
                    model: tage.map(t => qsTr("1 Tag|%Ln Tage", "", t))
                    currentIndex: Math.min(1, tage.length - 1)
                }
                Symbolknopf {
                    id: neuKnopf
                    mitText: true
                    icon.source: "image://symbol/plus"
                    beschriftung: qsTr("Anlegen und hinein")
                    enabled: neuName.text.trim() !== "" && !dialog.laedt
                    onClicked: {
                        dialog.laedt = true
                        dialog.fehler = ""
                        dialog.legtAn = true
                        Nextrans.neueSchublade(neuName.text, neuDauer.tage[neuDauer.currentIndex] || 7)
                    }
                }
            }
        }

        // ---- Vorhandene ----
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: dialog.stufe === "wahl" && dialog.laedt
            running: visible
        }
        Repeater {
            model: dialog.stufe === "wahl" && !dialog.laedt
                   ? [{ titel: qsTr("Meine Schubladen"), liste: dialog.eigene },
                      { titel: qsTr("Mit mir geteilt"), liste: dialog.geteilte }]
                     .filter(g => g.liste.length > 0) : []
            delegate: Gruppe {
                id: gruppe
                required property var modelData
                titel: modelData.titel
                Repeater {
                    model: gruppe.modelData.liste
                    delegate: QQC2.ItemDelegate {
                        id: zeile
                        required property var modelData
                        Layout.fillWidth: true
                        onClicked: dialog.waehlen(modelData)
                        contentItem: RowLayout {
                            spacing: Kirigami.Units.largeSpacing
                            Rectangle {
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                                radius: Kirigami.Units.cornerRadius
                                color: zeile.modelData.color || Qt.alpha(Kirigami.Theme.textColor, 0.25)
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    textFormat: Text.PlainText
                                    text: zeile.modelData.name
                                    elide: Text.ElideRight
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    font: Kirigami.Theme.smallFont
                                    opacity: 0.7
                                    elide: Text.ElideRight
                                    textFormat: Text.PlainText
                                    text: qsTr("1 Datei|%Ln Dateien", "", zeile.modelData.files || 0)
                                          + (zeile.modelData.level !== "owner" && zeile.modelData.owner
                                             ? " · " + qsTr("von %1", "Besitzer").arg(zeile.modelData.owner.name) : "")
                                }
                            }
                            QQC2.Label {
                                text: dialog.restzeit(zeile.modelData)
                                font: Kirigami.Theme.smallFont
                                color: zeile.modelData.expires_at && Date.parse(zeile.modelData.expires_at) - Date.now() < 3 * 86400000
                                       ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.textColor
                                opacity: 0.8
                            }
                        }
                    }
                }
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.stufe === "wahl" && !dialog.laedt && !dialog.fehler
                     && dialog.eigene.length + dialog.geteilte.length === 0
            wrapMode: Text.Wrap
            opacity: 0.7
            text: Nextrans.darf_anlegen ? qsTr("Noch keine Schublade. Leg oben eine an.")
                                        : qsTr("Keine Schublade, in die du etwas legen darfst. Leg sie in nextrans an.")
        }

        // ---- Hochladen ----
        ColumnLayout {
            visible: dialog.stufe === "senden"
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                Layout.fillWidth: true
                elide: Text.ElideMiddle
                textFormat: Text.PlainText
                text: Nextrans.datei ? Nextrans.datei : qsTr("Bereitet vor …")
            }
            QQC2.ProgressBar {
                Layout.fillWidth: true
                from: 0
                to: Math.max(1, Nextrans.gesamt)
                value: Nextrans.gesendet
                indeterminate: Nextrans.gesamt <= 0
            }
            QQC2.Label {
                Layout.fillWidth: true
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: Nextrans.gesamt > 0 ? qsTr("%1 von %2")
                                            .arg(Qt.locale().formattedDataSize(Nextrans.gesendet, 1))
                                            .arg(Qt.locale().formattedDataSize(Nextrans.gesamt, 1)) : ""
            }
        }

        // ---- Fertig ----
        ColumnLayout {
            visible: dialog.stufe === "fertig"
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                visible: dialog.angekommen > 0 || !dialog.fehler
                textFormat: Text.PlainText
                text: qsTr("Eine Datei liegt jetzt in „%1“.|%Ln Dateien liegen jetzt in „%1“.", "", dialog.angekommen)
                      .arg(dialog.ziel ? dialog.ziel.name : "")
            }
            RowLayout {
                Layout.fillWidth: true
                visible: dialog.gastlink !== ""
                QQC2.TextField {
                    id: linkfeld
                    Layout.fillWidth: true
                    text: dialog.gastlink
                    readOnly: true
                    selectByMouse: true
                }
                Symbolknopf {
                    mitText: true
                    icon.source: "image://symbol/copy"
                    beschriftung: qsTr("Kopieren")
                    onClicked: {
                        linkfeld.selectAll()
                        linkfeld.copy()
                        dialog.meldung(qsTr("Link für Gäste kopiert."))
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: dialog.ziel !== null
                Symbolknopf {
                    mitText: true
                    icon.source: "image://symbol/external-link"
                    beschriftung: qsTr("Schublade öffnen")
                    onClicked: Qt.openUrlExternally(Nextrans.schubladeAdresse(dialog.ziel.id))
                }
                Symbolknopf {
                    visible: dialog.gastlink === "" && dialog.ziel !== null && dialog.ziel.level === "owner"
                    mitText: true
                    icon.source: "image://symbol/link"
                    beschriftung: dialog.holtLink ? qsTr("Holt den Link …") : qsTr("Link für Gäste")
                    enabled: !dialog.holtLink
                    onClicked: {
                        dialog.holtLink = true
                        dialog.fehler = ""
                        Nextrans.gastlinkHolen(dialog.ziel.id)
                    }
                }
                Item { Layout.fillWidth: true }
            }
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            visible: dialog.stufe === "senden"
            onTriggered: Nextrans.abbrechen()
        },
        Kirigami.Action {
            text: dialog.stufe === "senden" ? qsTr("Im Hintergrund") : qsTr("Schließen")
            icon.source: dialog.stufe === "senden" ? "image://symbol/minimize-2" : "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]
}
