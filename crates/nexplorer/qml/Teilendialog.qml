// Teilen über KDE Purpose, wie Dolphin: An Gerät senden (KDE Connect), Nextcloud, Zwischenablage, E-Mail, Bluetooth,
// Imgur und was sonst als Purpose-Erweiterung installiert ist. Braucht ein Ziel Angaben (Konto, Gerät, Ordner), zeigt
// das Fenster die Seite der Erweiterung; danach den Fortschritt und am Ende das Ergebnis, etwa die Adresse eines
// hochgeladenen Bilds zum Kopieren. Geladen wird die Datei erst beim Teilen (siehe Dateiliste.teilen), damit nexplorer
// auch ohne Purpose startet.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.purpose
import org.kde.ki18n

Dialogfenster {
    id: dialog

    // {urls: [...], mimeType: "..."} wie für das Menü
    property var eingabe: ({})
    property string erweiterung: ""
    property string ziel: ""
    // Nach dem Ende: Adresse, die das Ziel zurückgab (Imgur, Nextcloud), sonst leer
    property string adresse: ""
    property string fehler: ""
    property bool fertig: false

    signal meldung(string text)

    title: ziel || qsTr("Teilen")
    preferredWidth: Kirigami.Units.gridUnit * 28
    padding: 0
    minimumHeight: Kirigami.Units.gridUnit * 10

    function zeigen(daten, kennung, name) {
        eingabe = daten
        erweiterung = kennung
        ziel = name
        adresse = ""
        fehler = ""
        fertig = false
        modell.inputData = daten
        // Die Zeile der Erweiterung im eigenen Modell suchen (das Menü hat sein eigenes)
        let zeile = -1
        for (let i = 0; i < modell.rowCount(); i++)
            if (modell.data(modell.index(i, 0), Qt.UserRole + 1) === kennung)
                zeile = i
        if (zeile < 0) {
            meldung(qsTr("„%1“ steht für diese Auswahl nicht zur Verfügung.").arg(name))
            return
        }
        auftrag.index = -1
        auftrag.index = zeile
        open()
        auftrag.start()
    }

    // Die Seiten der Erweiterungen rufen KDEs Übersetzungen als freie Funktionen (`i18nd(…)`); Dolphin setzt sie für
    // die ganze Oberfläche. Hier stehen sie am Fenster: Die Seite findet sie über die Kette der Kontexte, ohne dass
    // nexplorer dafür eine KDE-Bibliothek fest einbinden muss.
    KI18nContext {
        id: uebersetzung
    }
    function i18n(...a) { return uebersetzung.i18n(...a) }
    function i18nc(...a) { return uebersetzung.i18nc(...a) }
    function i18np(...a) { return uebersetzung.i18np(...a) }
    function i18ncp(...a) { return uebersetzung.i18ncp(...a) }
    function i18nd(...a) { return uebersetzung.i18nd(...a) }
    function i18ndc(...a) { return uebersetzung.i18ndc(...a) }
    function i18ndp(...a) { return uebersetzung.i18ndp(...a) }
    function i18ndcp(...a) { return uebersetzung.i18ndcp(...a) }

    PurposeAlternativesModel {
        id: modell
        pluginType: "Export"
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        JobView {
            id: auftrag
            visible: !dialog.fertig
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(implicitHeight, Kirigami.Units.gridUnit * 7)
            model: modell
            onJobStateChanged: {
                switch (jobState) {
                case PurposeJobController.Finished: {
                    const aus = job ? job.output : {}
                    dialog.adresse = aus && aus.url ? aus.url.toString() : ""
                    if (dialog.adresse) {
                        dialog.fertig = true
                    } else {
                        dialog.meldung(qsTr("„%1“: erledigt.").arg(dialog.ziel))
                        dialog.close()
                    }
                    break
                }
                case PurposeJobController.Error:
                    dialog.fehler = job && job.errorString ? job.errorString : qsTr("Das Teilen hat nicht geklappt.")
                    dialog.fertig = true
                    break
                case PurposeJobController.Cancelled:
                    dialog.close()
                    break
                }
            }
        }

        // Ergebnis: Adresse zum Kopieren oder der Fehler
        ColumnLayout {
            visible: dialog.fertig
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing
            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: true
                type: dialog.fehler ? Kirigami.MessageType.Error : Kirigami.MessageType.Positive
                text: Darstellung.klartext(dialog.fehler || qsTr("Geteilt. Die Adresse:"))
            }
            RowLayout {
                visible: dialog.adresse !== ""
                Layout.fillWidth: true
                QQC2.TextField {
                    id: adressfeld
                    Layout.fillWidth: true
                    text: dialog.adresse
                    readOnly: true
                    selectByMouse: true
                }
                QQC2.Button {
                    text: qsTr("Kopieren")
                    onClicked: {
                        adressfeld.selectAll()
                        adressfeld.copy()
                        dialog.meldung(qsTr("Adresse kopiert."))
                    }
                }
                QQC2.Button {
                    text: qsTr("Öffnen")
                    onClicked: Qt.openUrlExternally(dialog.adresse)
                }
            }
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Schließen")
            icon.source: "image://symbol/x"
            visible: dialog.fertig
            onTriggered: dialog.close()
        }
    ]
}
