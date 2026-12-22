// Das Suchfeld der Werkzeugleiste: sucht im Ordner der aktiven Seite und allen Ordnern darin, schon beim Tippen
// (Strg+F). Die Regeln und das Sichern als intelligenter Ordner stehen
// in der Leiste über der Liste (Suchregeln.qml).

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

RowLayout {
    id: suche

    required property var fenster
    readonly property alias feld: feld
    // Strg+F holt es; nur eines im Fenster darf das
    property bool mitKuerzel: true

    spacing: Kirigami.Units.smallSpacing

    function fokus() {
        feld.forceActiveFocus()
        feld.selectAll()
    }

    Kirigami.SearchField {
        id: feld
        Layout.preferredWidth: Kirigami.Units.gridUnit * 12
        enabled: !suche.fenster.seite.modell.papierkorb
        placeholderText: suche.fenster.seite.imInhalt ? qsTr("Im Inhalt suchen …") : qsTr("Suchen …")
        focusSequences: suche.mitKuerzel ? [StandardKey.Find] : []
        // Neu in die Leiste gekommen: gleich mit der laufenden Suche, aber nur die Wörter; die Regeln (art:… usw.) stehen in der Leiste über der Liste (Suchregeln.qml)
        Component.onCompleted: text = suche.fenster.seite.woerter
        onAccepted: suche.fenster.seite.woerterSuchen(text)
        Keys.onReturnPressed: {
            suche.fenster.seite.woerterSuchen(text)
            suche.fenster.seite.fokus()
        }
        Keys.onEnterPressed: Keys.onReturnPressed(event)
        Keys.onDownPressed: suche.fenster.seite.fokus()
        // Esc gilt erst dem Feld, nicht dem Dialog drumherum (Dateidialog.qml, Tastenkürzel gehen sonst vor)
        Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
        Keys.onEscapePressed: {
            text = ""
            suche.fenster.seite.woerterSuchen("")
            suche.fenster.seite.fokus()
        }
    }
    // Das Feld zeigt die Suche der aktiven Seite; endet sie (anderer Ordner, Zurück), leert es sich
    Connections {
        target: suche.fenster.seite.modell
        function onSucheChanged() {
            const m = suche.fenster.seite.modell.suche
            const s = /^(zuletzt|flach):/.test(m) ? "" : suche.fenster.seite.zerlegen(m).woerter
            if (feld.text.trim() !== s)
                feld.text = s
        }
    }
    Connections {
        target: suche.fenster
        function onSeiteChanged() {
            feld.text = suche.fenster.seite.woerter
        }
    }
}
