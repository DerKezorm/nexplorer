// Ein Menüpunkt wie im Finder: Häkchen statt Kästchen, Symbol, Text, rechts leiser das Tastenkürzel, bei Untermenüs ein
// Pfeil; unter der Maus eine gerundete Fläche in der Akzentfarbe. Das Kürzel steht nur als Text (`kuerzel`): Viele
// Tasten fängt die Dateiliste selbst (Entf, F2, Strg+C …); hätte die Aktion sie als `shortcut`, nähme sie sie ihr weg.
// Unsichtbare Punkte nehmen keinen Platz.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.MenuItem {
    id: punkt

    property string kuerzel: ""
    readonly property bool hell: highlighted && enabled
    readonly property color farbe: hell ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
    // Hat das Menü Punkte mit Häkchen, stehen alle Texte in einer Flucht dahinter
    readonly property bool hakenSpalte: checkable || (menu && menu.mitHaken === true)

    // Eigene Lucide-Symbole in der Farbe des Texts, fremde (Programme) wie sie sind
    function eingefaerbt(quelle) {
        const s = quelle.toString()
        if (!s.startsWith("image://symbol/") || s.slice(15).indexOf("/") >= 0)
            return quelle
        return hell ? s + "/" + Kirigami.Theme.highlightedTextColor.toString().slice(-6) : s
    }

    height: visible ? implicitHeight : 0
    // Sonst blieben die Pfeiltasten auch auf Unsichtbarem stehen
    activeFocusOnTab: visible
    implicitWidth: leftPadding + rightPadding + inhalt.implicitWidth
    implicitHeight: Math.round(Kirigami.Units.gridUnit * 1.55)
    leftInset: Kirigami.Units.smallSpacing
    rightInset: Kirigami.Units.smallSpacing
    leftPadding: Kirigami.Units.smallSpacing * 3
    rightPadding: Kirigami.Units.smallSpacing * 3
    topPadding: 0
    bottomPadding: 0
    hoverEnabled: true

    indicator: Item {}
    arrow: Item {}

    background: Rectangle {
        radius: Kirigami.Units.cornerRadius * 1.5
        color: punkt.hell ? Kirigami.Theme.highlightColor : "transparent"
    }

    contentItem: RowLayout {
        id: inhalt
        spacing: Kirigami.Units.smallSpacing * 2
        // Was gerade nicht geht, tritt zurück
        opacity: punkt.enabled ? 1 : 0.4

        Item {
            visible: punkt.hakenSpalte
            Layout.preferredWidth: Kirigami.Units.iconSizes.small
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Symbol {
                anchors.fill: parent
                visible: punkt.checked
                source: punkt.eingefaerbt("image://symbol/check")
            }
        }
        Symbol {
            Layout.alignment: Qt.AlignVCenter
            visible: punkt.icon.source.toString() !== "" || punkt.icon.name !== ""
            source: punkt.icon.name !== "" ? punkt.icon.name : punkt.eingefaerbt(punkt.icon.source)
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.preferredWidth: Layout.preferredHeight
        }
        QQC2.Label {
            Layout.alignment: Qt.AlignVCenter
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: punkt.text
            font: punkt.font
            color: punkt.farbe
            elide: Text.ElideRight
            visible: punkt.text
            verticalAlignment: Text.AlignVCenter
        }
        QQC2.Label {
            Layout.alignment: Qt.AlignVCenter
            Layout.leftMargin: Kirigami.Units.gridUnit * 1.5
            visible: punkt.kuerzel !== ""
            text: qsTr(punkt.kuerzel)
            font: punkt.font
            color: punkt.farbe
            opacity: punkt.hell ? 0.85 : 0.7
            horizontalAlignment: Text.AlignRight
            verticalAlignment: Text.AlignVCenter
        }
        Symbol {
            visible: punkt.subMenu !== null
            Layout.alignment: Qt.AlignVCenter
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.preferredWidth: Layout.preferredHeight
            source: punkt.eingefaerbt("image://symbol/chevron-right")
            opacity: punkt.hell ? 1 : 0.6
        }
    }
}
