// Ein Dialog als eigenes Fenster wie in Dolphin: verschieben, in der Größe ändern, das System legt es über das Fenster,
// zu dem es gehört (`transientParent`). Die Schnittstelle ist die von Kirigami.Dialog, soweit nexplorer sie nutzt:
// `title`, `preferredWidth`, `padding`, `customFooterActions`, `open()`, `close()` und `closed`. Der Inhalt bekommt
// die ganze Breite und, wenn das Fenster größer gezogen wird, auch die Höhe; passt er nicht hinein, rollt er.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.ApplicationWindow {
    id: dialog

    property real padding: Kirigami.Units.largeSpacing
    // Breite des Inhalts beim ersten Öffnen; ohne Angabe so breit, wie er es möchte
    property real preferredWidth: -1
    // Knöpfe unten rechts (Kirigami.Action, unsichtbare fallen weg)
    property list<QtObject> customFooterActions
    // Der Knopf, der beim Öffnen den Fokus bekommt und hervorgehoben ist
    property QtObject vorgabe: null
    // Nur der Verträglichkeit halber; Knöpfe kommen aus customFooterActions
    property int standardButtons: 0
    readonly property bool opened: visible
    signal closed()

    default property alias inhalt: platz.data

    flags: Qt.Dialog
    modality: Qt.WindowModal
    minimumWidth: Kirigami.Units.gridUnit * 16
    minimumHeight: Kirigami.Units.gridUnit * 8
    color: Kirigami.Theme.backgroundColor

    property bool gemessen: false

    // So hoch wie der Inhalt, höchstens fast der ganze Bildschirm; nie kleiner, als es schon ist
    function hoeheAnpassen() {
        const hoehe = platz.implicitHeight + 2 * padding + fuss.implicitHeight
        height = Math.max(height, minimumHeight, Math.min(hoehe, Screen.desktopAvailableHeight * 0.85))
    }

    function open() {
        // Beim ersten Öffnen so groß wie der Inhalt; danach behält das Fenster die Größe, die man ihm gegeben hat
        if (!gemessen) {
            gemessen = true
            const breite = (preferredWidth > 0 ? preferredWidth : platz.implicitWidth) + 2 * padding
            width = Math.max(minimumWidth, Math.min(breite, Screen.desktopAvailableWidth * 0.9))
            height = minimumHeight
            hoeheAnpassen()
            // Was gleich nach dem Öffnen nachkommt (etwa das Laufwerk in den Eigenschaften), soll auch hineinpassen
            nachmessen.restart()
        }
        show()
        raise()
        requestActivate()
        for (let i = 0; vorgabe && i < knoepfe.count; i++)
            if (knoepfe.itemAt(i).modelData === vorgabe)
                knoepfe.itemAt(i).forceActiveFocus(Qt.TabFocusReason)
    }

    // Etwas im Inhalt kam dazu (eine Fehlermeldung): Es soll nicht unter dem Rand stehen
    function nachkommen() {
        if (visible)
            nachmessen.restart()
    }

    Timer {
        id: nachmessen
        interval: 400
        onTriggered: dialog.hoeheAnpassen()
    }

    onVisibleChanged: if (!visible) closed()

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: dialog.close()
    }

    QQC2.ScrollView {
        id: rollen
        anchors.fill: parent
        contentWidth: availableWidth
        // Nach dem, was der Inhalt braucht; ist das Fenster höher, füllt er es, ohne zu rollen
        contentHeight: platz.implicitHeight + 2 * dialog.padding
        // Nur senkrecht rollen; die Höhe hängt am ganzen Fenster, nicht an der Rollfläche (sonst eine Schleife)
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        // Ein Layout, damit Breite und Höhe des Inhalts ohne eigene Bindungen folgen (die gäben Schleifen)
        ColumnLayout {
            id: platz
            x: dialog.padding
            y: dialog.padding
            width: rollen.availableWidth - 2 * dialog.padding
            height: Math.max(implicitHeight, rollen.height - 2 * dialog.padding)
            spacing: 0
            readonly property Item kind: children.length > 0 ? children[0] : null
            onKindChanged: {
                if (!kind)
                    return
                kind.Layout.fillWidth = true
                kind.Layout.fillHeight = true
            }
        }
    }

    footer: QQC2.Control {
        id: fuss
        visible: knoepfe.count > 0
        padding: dialog.padding
        topPadding: Kirigami.Units.smallSpacing * 2
        background: Item {
            Kirigami.Separator {
                anchors { left: parent.left; right: parent.right; top: parent.top }
            }
        }
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing
            Item {
                Layout.fillWidth: true
            }
            Repeater {
                id: knoepfe
                model: dialog.customFooterActions
                delegate: QQC2.Button {
                    required property QtObject modelData
                    action: modelData
                    visible: modelData.visible !== false
                    highlighted: modelData === dialog.vorgabe
                    // Mit Tab hierher, dann Eingabe: von Haus aus täte es nur die Leertaste
                    Keys.onReturnPressed: e => { if (!e.isAutoRepeat) modelData.trigger() }
                    Keys.onEnterPressed: e => { if (!e.isAutoRepeat) modelData.trigger() }
                }
            }
        }
    }
}
