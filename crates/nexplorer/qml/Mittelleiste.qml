// Die Leiste zwischen den beiden Seiten der geteilten Ansicht: Auswahl hinüber kopieren oder verschieben, denselben
// Ordner drüben öffnen, Seiten tauschen, Teilung aufheben. Die Pfeile zeigen von der aktiven Seite weg. An der Leiste
// selbst zieht man die Seiten breiter oder schmaler, ein Doppelklick macht sie gleich breit. Es gibt sie nur, wenn genau
// zwei Bereiche nebeneinander stehen (Anordnung.qml).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Rectangle {
    id: mitte

    required property var fenster
    // Die aktive Seite ist die linke: Pfeile nach rechts
    required property bool nachRechts
    // Darf die Auswahl hinüber? (Etwas ausgewählt, keine Seite im Papierkorb)
    required property bool kannHinueber
    // Und verschieben? (Nicht aus einem Archiv oder einer Schublade)
    required property bool kannVerschieben
    // Ziehen: neue Breite der linken Seite
    signal gezogen(real linkeBreite)
    // Doppelklick: beide Seiten gleich breit
    signal gleich()

    implicitWidth: Math.round(Kirigami.Units.gridUnit * 2.25)
    color: Kirigami.Theme.backgroundColor
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false

    Kirigami.Separator {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
    }
    Kirigami.Separator {
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
    }

    MouseArea {
        id: kante
        anchors.fill: parent
        cursorShape: Qt.SplitHCursor
        property real griff: 0
        onPressed: maus => griff = maus.x
        onPositionChanged: maus => mitte.gezogen(mitte.x + maus.x - griff)
        onDoubleClicked: mitte.gleich()

        Ziehzeiger { griff: kante }
    }

    // Ein Knopf mit Hauptsymbol und kleinem Pfeil in der Ecke; der Tooltip nennt das Tastenkürzel
    component Knopf: Symbolknopf {
        id: knopf
        property string pfeil: ""

        Layout.alignment: Qt.AlignHCenter
        focusPolicy: Qt.NoFocus

        contentItem: Item {
            implicitWidth: Kirigami.Units.iconSizes.small
            implicitHeight: Kirigami.Units.iconSizes.small
            opacity: knopf.enabled ? 1 : 0.4

            Symbol {
                anchors.centerIn: parent
                width: Kirigami.Units.iconSizes.small
                height: width
                source: knopf.icon.source
            }
            // Kleiner Pfeil in der Akzentfarbe unten rechts: wohin es geht
            Symbol {
                visible: knopf.pfeil !== ""
                width: Math.round(Kirigami.Units.iconSizes.small * 0.7)
                height: width
                x: parent.width / 2 + Kirigami.Units.iconSizes.small / 2 - width / 3
                y: parent.height / 2 + Kirigami.Units.iconSizes.small / 2 - width / 2
                source: "image://symbol/" + knopf.pfeil
                color: Kirigami.Theme.highlightColor
                isMask: true
            }
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        spacing: Kirigami.Units.smallSpacing

        Knopf {
            icon.source: "image://symbol/copy"
            pfeil: mitte.nachRechts ? "arrow-right" : "arrow-left"
            beschriftung: mitte.nachRechts ? qsTr("Auswahl nach rechts kopieren") : qsTr("Auswahl nach links kopieren")
            kuerzel: "Umschalt+F5"
            enabled: mitte.kannHinueber
            onClicked: mitte.fenster.hinueber(false)
        }
        Knopf {
            icon.source: "image://symbol/scissors"
            pfeil: mitte.nachRechts ? "arrow-right" : "arrow-left"
            beschriftung: mitte.nachRechts ? qsTr("Auswahl nach rechts verschieben")
                                           : qsTr("Auswahl nach links verschieben")
            kuerzel: "Umschalt+F6"
            enabled: mitte.kannVerschieben
            onClicked: mitte.fenster.hinueber(true)
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
        }

        Knopf {
            icon.source: "image://symbol/folder-open"
            pfeil: mitte.nachRechts ? "arrow-right" : "arrow-left"
            beschriftung: mitte.nachRechts ? qsTr("Diesen Ordner auch rechts öffnen")
                                           : qsTr("Diesen Ordner auch links öffnen")
            kuerzel: "Strg+Umschalt+O"
            onClicked: mitte.fenster.angleichen()
        }
        Knopf {
            icon.source: "image://symbol/arrow-left-right"
            beschriftung: qsTr("Bereiche tauschen")
            kuerzel: "Strg+U"
            onClicked: mitte.fenster.tauschen()
        }
        Knopf {
            icon.source: "image://symbol/" + (mitte.fenster.gemeinsam ? "link" : "unlink")
            beschriftung: mitte.fenster.gemeinsam ? qsTr("Gehen gemeinsam (Klick: wieder getrennt)")
                                                  : qsTr("Gemeinsam durch die Ordner gehen")
            checked: mitte.fenster.gemeinsam
            onClicked: mitte.fenster.gemeinsamUmschalten()
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
        }

        Knopf {
            icon.source: "image://symbol/panel-right-close"
            beschriftung: qsTr("Teilung aufheben")
            kuerzel: "F3"
            onClicked: mitte.fenster.teilen()
        }
    }
}
