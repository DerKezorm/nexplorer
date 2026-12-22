// Nach Muster auswählen (Strg+S wie in Dolphin): ein Feld für `*.jpg` oder mehrere mit Semikolon, darunter live, wie
// viele Einträge passen. Eingabe wählt sie aus; daneben: zur Auswahl dazunehmen oder abwählen. Es zählt nur, was die
// Liste gerade zeigt.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Frage {
    id: frage

    // Die Dateiliste, in der ausgewählt wird
    required property var liste
    // Wie viele passen; -1: das Muster stimmt nicht
    property int treffer: 0
    // Wie viele davon schon ausgewählt sind
    property int davonGewaehlt: 0

    titel: qsTr("Nach Muster auswählen")
    text: qsTr("* steht für beliebig viele Zeichen, ? für eines. Ohne sie zählt, was im Namen vorkommt. "
               + "Mehrere trennst du mit Semikolon.")
    zeichen: "list-checks"
    // Vier Knöpfe brauchen mehr Platz als sonst
    width: Math.min(Kirigami.Units.gridUnit * 29, parent ? parent.width - 2 * Kirigami.Units.gridUnit : Kirigami.Units.gridUnit * 29)

    function zeigen() {
        open()
        feld.selectAll()
        zaehlen()
    }
    function zaehlen() {
        uhr.stop()
        if (!opened)
            return
        const passt = liste.modell.musterTreffer(feld.text)
        const gueltig = liste.modell.musterFehler(feld.text) === ""
        treffer = gueltig ? passt.length : -1
        const gewaehlt = liste.auswahl
        davonGewaehlt = liste.auswahlAnzahl > 0 ? Array.from(passt).filter(p => gewaehlt[p]).length : 0
    }
    // 0: genau diese, 1: dazu, 2: abwählen
    function anwenden(art) {
        zaehlen()
        if (treffer <= 0 || (art === 2 && davonGewaehlt === 0))
            return
        liste.musterAnwenden(feld.text, art)
        close()
    }

    onOpened: {
        feld.forceActiveFocus()
        zaehlen()
    }
    onClosed: liste.ansicht.forceActiveFocus()

    // Beim Tippen in riesigen Ordnern nicht für jeden Buchstaben zählen
    readonly property Timer uhr: Timer {
        interval: 80
        onTriggered: frage.zaehlen()
    }
    // Der Ordner kann sich ändern, solange das Fenster offen ist
    readonly property Connections aenderungen: Connections {
        target: frage.opened ? frage.liste.ansicht : null
        function onCountChanged() {
            frage.uhr.restart()
        }
    }

    QQC2.TextField {
        id: feld
        Layout.fillWidth: true
        placeholderText: "*.jpg; *.png"
        Accessible.name: qsTr("Muster")
        onTextChanged: frage.uhr.restart()
        onAccepted: frage.anwenden(0)
    }
    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        color: frage.treffer < 0 ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
        opacity: frage.treffer < 0 ? 1 : 0.75
        text: frage.treffer < 0 ? frage.liste.modell.musterFehler(feld.text)
            : feld.text.trim() === "" ? " "
            : frage.treffer === 0 ? qsTr("Nichts in dieser Liste passt.")
            : frage.davonGewaehlt === 0 ? qsTr("1 Eintrag passt.|%Ln Einträge passen.", "", frage.treffer)
            : qsTr("1 Eintrag passt, %1 davon ausgewählt.|%Ln Einträge passen, %1 davon ausgewählt.", "", frage.treffer)
                .arg(frage.davonGewaehlt.toLocaleString(Qt.locale(), "f", 0))
    }

    knoepfe: [
        Kirigami.Action {
            text: qsTr("Auswählen")
            enabled: frage.treffer > 0
            onTriggered: frage.anwenden(0)
        },
        Kirigami.Action {
            text: qsTr("Zur Auswahl dazu")
            enabled: frage.treffer > frage.davonGewaehlt
            onTriggered: frage.anwenden(1)
        },
        Kirigami.Action {
            text: qsTr("Abwählen")
            enabled: frage.davonGewaehlt > 0
            onTriggered: frage.anwenden(2)
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            onTriggered: frage.close()
        }
    ]
}
