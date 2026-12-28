// Informationsleiste rechts neben Liste und Symbolen (F11), wie die Vorschau der Spaltenansicht und wie Finders
// „Vorschau einblenden“: bei genau einem ausgewählten Eintrag dessen Vorschau mit Informationen und Schlagworten,
// sonst was im Ordner liegt oder wie viel ausgewählt ist. Die Breite lässt sich am linken Rand ziehen.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Rectangle {
    id: leiste

    required property var liste
    property int breite: 0
    signal breiteGezogen(int px)

    readonly property int ueblich: Kirigami.Units.gridUnit * 18
    // Schmaler passen Bewertung und Knöpfe nicht mehr hinein
    readonly property int schmalste: Kirigami.Units.gridUnit * 14
    implicitWidth: breite > 0 ? Math.max(schmalste, breite) : ueblich
    color: Kirigami.Theme.backgroundColor

    Kirigami.Separator {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
    }

    // Ziehen am linken Rand; doppelt klicken setzt zurück
    MouseArea {
        id: kante
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: Kirigami.Units.smallSpacing * 2
        z: 2
        cursorShape: Qt.SplitHCursor
        property real start: 0
        property real anfang: 0
        onPressed: maus => {
            start = mapToItem(null, maus.x, 0).x
            anfang = leiste.width
        }
        onPositionChanged: maus => {
            if (!pressed)
                return
            const weg = start - mapToItem(null, maus.x, 0).x
            const hoechstens = leiste.parent ? leiste.parent.width * 0.6 : 2000
            leiste.breiteGezogen(Math.round(Math.max(leiste.schmalste, Math.min(hoechstens, anfang + weg))))
        }
        onDoubleClicked: leiste.breiteGezogen(0)

        Ziehzeiger { griff: kante }
    }

    Loader {
        anchors.fill: parent
        anchors.leftMargin: 1
        active: leiste.visible && leiste.liste.einzelEintrag !== null
        sourceComponent: Vorschauspalte {
            // Die Größe kommt vom Loader; eigene Wunschmaße liefen sonst über den Inhalt im Kreis
            implicitWidth: 0
            implicitHeight: 0
            eintrag: leiste.liste.einzelEintrag || ({})
            vorschauen: leiste.liste.vorschauRechts
            netz: leiste.liste.modell.netz
            still: leiste.liste.schnellansichtOffen
            schlagwortFarben: leiste.liste.schlagwortFarben
            mehr: leiste.liste.vorschauMehr
            onMehrChanged: leiste.liste.vorschauMehr = mehr
            onOeffnen: leiste.liste.modell.oeffnen(eintrag.pfad)
            onAnsehen: leiste.liste.schnellansichtZeigen()
            onEigenschaftenZeigen: leiste.liste.eigenschaftenVon(eintrag.pfad)
            modell: leiste.liste.modell
            onSchlagwortSetzen: (name, an) => leiste.liste.modell.schlagwort(leiste.liste.mitBeidateien([eintrag.pfad]), name, an)
            onSchlagwortNeu: leiste.liste.schlagwortNeu()
        }
    }

    // Nichts oder mehreres ausgewählt
    ColumnLayout {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.gridUnit * 2
        visible: leiste.liste.einzelEintrag === null
        spacing: Kirigami.Units.largeSpacing

        readonly property var m: leiste.liste.modell
        readonly property int anzahl: leiste.liste.auswahlAnzahl

        Symbol {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: Kirigami.Units.gridUnit * 5
            implicitHeight: implicitWidth
            source: parent.anzahl > 1 ? "image://symbol/files" : parent.m.suche ? "image://symbol/search" : "folder"
            opacity: parent.anzahl > 1 || parent.m.suche ? 0.5 : 1
        }
        QQC2.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            font.weight: Font.DemiBold
            textFormat: Text.PlainText
            text: parent.anzahl > 1 ? leiste.liste.auswahlText
                : parent.m.suche ? qsTr("Suche") : (parent.m.ordner.split("/").pop() || "root")
        }
        QQC2.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            opacity: 0.7
            visible: parent.anzahl <= 1
            textFormat: Text.PlainText
            text: {
                const o = parent.m.ordneranzahl, d = parent.m.dateianzahl
                const teile = []
                if (o)
                    teile.push(qsTr("1 Ordner|%Ln Ordner", "", o))
                if (d)
                    teile.push(qsTr("1 Datei|%Ln Dateien", "", d))
                return teile.length ? teile.join(", ") : qsTr("Leer")
            }
        }
    }
}
