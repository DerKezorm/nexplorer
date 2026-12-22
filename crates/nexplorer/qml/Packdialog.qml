// Packen mit Namen und Format: ZIP für alle, tar.gz/tar.xz/tar.zst unter Linux üblich, 7z packt am dichtesten. Der Name
// folgt dem Format, solange man ihn nicht selbst geändert hat. Das Archiv entsteht im gezeigten Ordner. ZIP und 7z
// bekommen auf Wunsch ein Passwort.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var modell: null
    property var pfade: []
    // Hat man den Namen selbst angefasst, bleibt er beim Formatwechsel (nur die Endung wechselt)
    property bool eigenerName: false

    readonly property var formate: [
        { kennung: "zip", name: "ZIP", text: qsTr("Öffnet überall, auch unter Windows und macOS.") },
        { kennung: "tar.gz", name: "tar.gz", text: qsTr("Unter Linux üblich; behält Rechte und Verknüpfungen.") },
        { kennung: "tar.xz", name: "tar.xz", text: qsTr("Wie tar.gz, kleiner, braucht länger.") },
        { kennung: "tar.zst", name: "tar.zst",
          text: qsTr("Wie tar.gz, schnell und klein; braucht ein neueres System.") },
        { kennung: "7z", name: "7z", text: qsTr("Packt am dichtesten; zum Öffnen braucht man 7-Zip oder Ähnliches.") }
    ]
    readonly property var format: formate[wahl.currentIndex]

    title: qsTr("Komprimieren")
    preferredWidth: Kirigami.Units.gridUnit * 30
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    function zeigen(m, p) {
        modell = m
        pfade = p
        eigenerName = false
        wahl.currentIndex = 0
        feld.text = modell.packenVorschlag(pfade, "zip")
        passwort.text = ""
        nochmal.text = ""
        namenAuch.checked = false
        open()
        feld.forceActiveFocus()
        markieren()
    }

    // Den Namen ohne Endung markieren
    function markieren() {
        const e = "." + format.kennung
        feld.select(0, feld.text.endsWith(e) ? feld.text.length - e.length : feld.text.length)
    }

    function endungTauschen(alt, neu) {
        let t = feld.text
        if (t.endsWith("." + alt))
            t = t.slice(0, t.length - alt.length - 1)
        feld.text = t + "." + neu
    }

    readonly property string fehler: modell && feld.text.trim() !== "" ? modell.namePruefen(feld.text.trim()) : ""

    readonly property bool mitPasswort: format.kennung === "zip" || format.kennung === "7z"
    readonly property bool geschuetzt: mitPasswort && passwort.text !== ""
    readonly property string passwortFehler: !geschuetzt ? ""
        : Archivpasswort.pruefen(passwort.text)
          || (nochmal.text !== "" && !passwort.text.startsWith(nochmal.text)
              ? qsTr("Die beiden Passwörter sind verschieden.") : "")
    readonly property bool bereit: feld.text.trim() !== "" && fehler === ""
        && (!geschuetzt || (passwortFehler === "" && nochmal.text === passwort.text))

    function fertig() {
        if (!bereit)
            return
        if (geschuetzt)
            modell.packenGeheim(pfade, feld.text.trim(), format.kennung, passwort.text, format.kennung === "7z" && namenAuch.checked)
        else
            modell.packen(pfade, feld.text.trim(), format.kennung)
        close()
    }
    // Mit einem Passwort kommen Zeilen dazu: Das Fenster wächst mit, sobald sie angeordnet sind
    onGeschuetztChanged: wachsen.restart()
    onFormatChanged: wachsen.restart()
    Timer {
        id: wachsen
        interval: 30
        onTriggered: if (dialog.opened) dialog.hoeheAnpassen()
    }
    onClosed: {
        passwort.text = ""
        nochmal.text = ""
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Komprimieren")
            icon.source: "image://symbol/package"
            enabled: dialog.bereit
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

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            opacity: 0.7
            textFormat: Text.PlainText
            text: dialog.pfade.length === 1
                ? qsTr("„%1“ wird in ein Archiv gepackt, das daneben entsteht.").arg(dialog.pfade[0].split("/").pop())
                : qsTr("1 Element wird in ein Archiv gepackt, das hier entsteht.|"
                    + "%Ln Elemente werden in ein Archiv gepackt, das hier entsteht.", "", dialog.pfade.length)
        }

        Gruppe {
            titel: qsTr("Name")
            linien: false
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                onTextEdited: dialog.eigenerName = true
                onAccepted: dialog.fertig()
                Keys.onEscapePressed: dialog.close()
            }
            QQC2.Label {
                visible: dialog.fehler !== ""
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                textFormat: Text.PlainText
                text: dialog.fehler
            }
        }

        Gruppe {
            titel: qsTr("Format")
            linien: false
            Segmente {
                id: wahl
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                namen: dialog.formate.map(f => f.name)
                property int vorher: 0
                onCurrentIndexChanged: {
                    const alt = dialog.formate[vorher].kennung, neu = dialog.formate[currentIndex].kennung
                    vorher = currentIndex
                    if (!dialog.modell)
                        return
                    if (dialog.eigenerName)
                        dialog.endungTauschen(alt, neu)
                    else
                        feld.text = dialog.modell.packenVorschlag(dialog.pfade, neu)
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                opacity: 0.7
                text: dialog.format.text
            }
        }

        Gruppe {
            titel: qsTr("Passwort (wenn du willst)")
            linien: false
            visible: dialog.mitPasswort
            Kirigami.PasswordField {
                id: passwort
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                placeholderText: qsTr("Ohne Passwort kann es jeder öffnen")
                Accessible.name: qsTr("Passwort")
                onAccepted: dialog.geschuetzt ? nochmal.forceActiveFocus() : dialog.fertig()
                Keys.onEscapePressed: dialog.close()
            }
            Kirigami.PasswordField {
                id: nochmal
                visible: dialog.geschuetzt
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                Layout.topMargin: 0
                placeholderText: qsTr("Passwort wiederholen")
                Accessible.name: qsTr("Passwort wiederholen")
                onAccepted: dialog.fertig()
                Keys.onEscapePressed: dialog.close()
            }
            QQC2.CheckBox {
                id: namenAuch
                visible: dialog.geschuetzt && dialog.format.kennung === "7z"
                Layout.leftMargin: Kirigami.Units.smallSpacing
                text: qsTr("Auch die Dateinamen verstecken")
                Keys.onReturnPressed: dialog.fertig()
                Keys.onEnterPressed: dialog.fertig()
            }
            QQC2.Label {
                visible: dialog.geschuetzt
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.bottomMargin: Kirigami.Units.smallSpacing
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                opacity: dialog.passwortFehler ? 1 : 0.7
                color: dialog.passwortFehler ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                text: dialog.passwortFehler
                      || (dialog.format.kennung === "zip"
                          ? qsTr("Die Namen der Dateien bleiben sichtbar. Der Explorer von Windows kann so ein ZIP "
                              + "nicht öffnen, 7-Zip schon.") + " "
                          : "") + qsTr("Vergisst du das Passwort, kommt niemand mehr an den Inhalt.")
            }
        }
    }
}
