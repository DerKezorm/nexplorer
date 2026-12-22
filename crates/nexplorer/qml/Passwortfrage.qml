// Fragt nach einem Passwort: für Archive (Archivfrage.qml) und verschlüsselte Laufwerke (Laufwerkfrage.qml). Eingabe
// schickt es ab, Escape bricht ab. War es falsch, steht das unter dem Feld, und der Text darin ist markiert.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Frage {
    id: frage

    property bool falsch: false
    property string falschText: qsTr("Das Passwort stimmt nicht. Versuch es noch einmal.")
    property string weiter: qsTr("Öffnen")
    // Warum sich das Eingegebene nicht nehmen lässt (leer: geht)
    property string hindernis: ""
    // Mit Haken „Im Schlüsselbund merken“
    property bool merkbar: false
    property alias merken: haken.checked
    readonly property alias passwort: feld.text
    // Abgeschickt; das Fenster bleibt, bis `fertig` oder `nochmal` kommt
    property bool wartet: false

    signal antwort(string passwort)
    signal abgebrochen()

    zeichen: "lock-keyhole"

    function fragen(warFalsch) {
        const weiterhin = opened && wartet
        falsch = warFalsch
        wartet = false
        if (!weiterhin)
            feld.text = ""
        open()
        feld.forceActiveFocus()
        feld.selectAll()
    }
    function fertig() {
        wartet = true
        close()
    }
    function abschicken() {
        if (feld.text === "" || wartet || hindernis !== "")
            return
        wartet = true
        falsch = false
        antwort(feld.text)
    }

    onOpened: feld.forceActiveFocus()
    onClosed: {
        feld.text = ""
        if (!wartet)
            abgebrochen()
        wartet = false
    }

    Kirigami.PasswordField {
        id: feld
        Layout.fillWidth: true
        readOnly: frage.wartet
        placeholderText: qsTr("Passwort")
        Accessible.name: qsTr("Passwort")
        onAccepted: frage.abschicken()
        onTextEdited: frage.falsch = false
    }
    QQC2.Label {
        visible: text !== ""
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        color: Kirigami.Theme.negativeTextColor
        text: frage.falsch ? frage.falschText : frage.hindernis
    }
    QQC2.CheckBox {
        id: haken
        visible: frage.merkbar
        text: qsTr("Im Schlüsselbund merken")
        // Eingabe schickt auch von hier ab
        Keys.onReturnPressed: frage.abschicken()
        Keys.onEnterPressed: frage.abschicken()
    }

    knoepfe: [
        Kirigami.Action {
            text: frage.wartet ? qsTr("Prüft …") : frage.weiter
            enabled: feld.text !== "" && !frage.wartet && frage.hindernis === ""
            onTriggered: frage.abschicken()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            onTriggered: frage.close()
        }
    ]
}
