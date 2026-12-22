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

    title: stufe === "wahl" ? "In welche Schublade?" : ziel ? "In „" + ziel.name + "“" : "nextrans"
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
            return "Läuft gleich ab"
        if (stunden < 24)
            return "Noch " + Math.round(stunden) + (Math.round(stunden) === 1 ? " Stunde" : " Stunden")
        const tage = Math.round(stunden / 24)
        return "Noch " + tage + (tage === 1 ? " Tag" : " Tage")
    }

    readonly property string umfang: {
        const n = pfade.length
        if (n === 0)
            return ""
        const name = pfade[0].split("/").pop()
        return n === 1 ? "„" + name + "“" : n + " Elemente"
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
                dialog.meldung((anzahl === 1 ? "Eine Datei" : anzahl + " Dateien") + " in „" + (dialog.ziel ? dialog.ziel.name : "") + "“ gelegt.")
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
                text: dialog.stufe === "wahl" ? dialog.umfang + " nach nextrans" + (Nextrans.konto ? " (" + Nextrans.konto + ")" : "")
                      : dialog.stufe === "senden" ? dialog.umfang + " geht nach nextrans …"
                      : "nextrans" + (Nextrans.konto ? " · " + Nextrans.konto : "")
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: dialog.fehler !== ""
            type: dialog.stufe === "fertig" && dialog.fehler === "Abgebrochen." ? Kirigami.MessageType.Information
                                                                               : Kirigami.MessageType.Error
            text: Darstellung.klartext(dialog.fehler)
        }

        // ---- Neue Schublade ----
        Gruppe {
            visible: dialog.stufe === "wahl" && Nextrans.darf_anlegen
            titel: "Neue Schublade"
            Angabe {
                QQC2.TextField {
                    id: neuName
                    Layout.fillWidth: true
                    placeholderText: "Name"
                    onAccepted: if (text.trim()) neuKnopf.clicked()
                }
                QQC2.ComboBox {
                    id: neuDauer
                    readonly property var tage: [1, 7, 30].filter(t => t <= dialog.laengste)
                    model: tage.map(t => t === 1 ? "1 Tag" : t + " Tage")
                    currentIndex: Math.min(1, tage.length - 1)
                }
                Symbolknopf {
                    id: neuKnopf
                    mitText: true
                    icon.source: "image://symbol/plus"
                    beschriftung: "Anlegen und hinein"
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
                   ? [{ titel: "Meine Schubladen", liste: dialog.eigene }, { titel: "Mit mir geteilt", liste: dialog.geteilte }]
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
                                    text: (zeile.modelData.files === 1 ? "1 Datei" : (zeile.modelData.files || 0) + " Dateien")
                                          + (zeile.modelData.level !== "owner" && zeile.modelData.owner
                                             ? " · von " + zeile.modelData.owner.name : "")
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
            text: Nextrans.darf_anlegen ? "Noch keine Schublade. Leg oben eine an."
                                        : "Keine Schublade, in die du etwas legen darfst. Leg sie in nextrans an."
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
                text: Nextrans.datei ? Nextrans.datei : "Bereitet vor …"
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
                text: Nextrans.gesamt > 0 ? Qt.locale().formattedDataSize(Nextrans.gesendet, 1) + " von "
                                            + Qt.locale().formattedDataSize(Nextrans.gesamt, 1) : ""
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
                text: (dialog.angekommen === 1 ? "Eine Datei liegt" : dialog.angekommen + " Dateien liegen")
                      + " jetzt in „" + (dialog.ziel ? dialog.ziel.name : "") + "“."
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
                    beschriftung: "Kopieren"
                    onClicked: {
                        linkfeld.selectAll()
                        linkfeld.copy()
                        dialog.meldung("Link für Gäste kopiert.")
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: dialog.ziel !== null
                Symbolknopf {
                    mitText: true
                    icon.source: "image://symbol/external-link"
                    beschriftung: "Schublade öffnen"
                    onClicked: Qt.openUrlExternally(Nextrans.schubladeAdresse(dialog.ziel.id))
                }
                Symbolknopf {
                    visible: dialog.gastlink === "" && dialog.ziel !== null && dialog.ziel.level === "owner"
                    mitText: true
                    icon.source: "image://symbol/link"
                    beschriftung: dialog.holtLink ? "Holt den Link …" : "Link für Gäste"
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
            text: "Abbrechen"
            icon.source: "image://symbol/x"
            visible: dialog.stufe === "senden"
            onTriggered: Nextrans.abbrechen()
        },
        Kirigami.Action {
            text: dialog.stufe === "senden" ? "Im Hintergrund" : "Schließen"
            icon.source: dialog.stufe === "senden" ? "image://symbol/minimize-2" : "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]
}
