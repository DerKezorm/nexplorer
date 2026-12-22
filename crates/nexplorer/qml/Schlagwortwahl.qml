// Schlagworte gleich beim Speichern, im Speichern-Dialog aufgeklappt unter Name und Ort: ein Klick wählt sie an oder ab,
// ein neues tippt man ins Feld. Die Datei bekommt sie, sobald das Programm sie geschrieben hat (nex-core nachtragen.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

RowLayout {
    id: leiste

    // Namen in der Reihenfolge, in der sie gewählt wurden
    property var gewaehlt: []
    readonly property var alle: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()) }

    // Esc im Feld: wieder zuklappen
    signal zu()
    signal fehler(string text)
    // Enter im leeren Feld: fertig gewählt
    signal weiter()

    function umschalten(name) {
        gewaehlt = gewaehlt.indexOf(name) >= 0 ? gewaehlt.filter(n => n !== name) : gewaehlt.concat([name])
    }
    // Was im Feld steht, zählt auch ohne Enter; `false`, wenn es kein Schlagwort sein kann
    function uebernehmen() {
        const text = feld.text.trim()
        if (!text)
            return true
        const da = alle.find(s => s.name.toLowerCase() === text.toLowerCase())
        const f = da ? "" : Schlagworte.anlegen(text, "", "")
        if (f) {
            fehler(f)
            feld.forceActiveFocus()
            return false
        }
        const name = da ? da.name : text
        if (gewaehlt.indexOf(name) < 0)
            gewaehlt = gewaehlt.concat([name])
        feld.clear()
        return true
    }
    function fokus() {
        feld.forceActiveFocus()
    }

    spacing: Kirigami.Units.largeSpacing

    QQC2.ScrollView {
        id: rahmen
        visible: leiste.alle.length > 0
        Layout.fillWidth: true
        // Höchstens gut drei Reihen, dann rollt es
        Layout.preferredHeight: Math.min(fluss.implicitHeight, Kirigami.Units.gridUnit * 6)
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff
        contentWidth: availableWidth

        Flow {
            id: fluss
            width: rahmen.availableWidth
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: leiste.alle
                delegate: QQC2.AbstractButton {
                    id: marke
                    required property var modelData
                    readonly property bool an: leiste.gewaehlt.indexOf(modelData.name) >= 0
                    readonly property color ton: modelData.farbe
                    hoverEnabled: true
                    focusPolicy: Qt.TabFocus
                    leftPadding: Kirigami.Units.largeSpacing
                    rightPadding: Kirigami.Units.largeSpacing
                    topPadding: Kirigami.Units.smallSpacing
                    bottomPadding: Kirigami.Units.smallSpacing
                    Accessible.name: modelData.name
                    Accessible.role: Accessible.CheckBox
                    Accessible.checked: an
                    onClicked: leiste.umschalten(modelData.name)
                    background: Rectangle {
                        radius: height / 2
                        color: Qt.alpha(marke.an ? marke.ton : Kirigami.Theme.textColor, marke.an ? 0.28 : marke.hovered ? 0.12 : 0.06)
                        border.width: marke.visualFocus ? 2 : 1
                        border.color: marke.visualFocus ? Kirigami.Theme.focusColor : marke.an ? marke.ton : "transparent"
                    }
                    contentItem: RowLayout {
                        spacing: Kirigami.Units.smallSpacing
                        Symbol {
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            source: marke.an ? "image://symbol/check"
                                             : "image://symbol/" + (marke.modelData.symbol || "tag") + "/" + marke.modelData.farbe.slice(1)
                        }
                        QQC2.Label {
                            Layout.maximumWidth: Kirigami.Units.gridUnit * 12
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            text: marke.modelData.name
                        }
                    }
                }
            }
        }
    }
    QQC2.TextField {
        id: feld
        Layout.fillWidth: leiste.alle.length === 0
        Layout.preferredWidth: Kirigami.Units.gridUnit * 10
        Layout.alignment: Qt.AlignTop
        placeholderText: qsTr("Neues Schlagwort")
        onAccepted: text.trim() ? leiste.uebernehmen() : leiste.weiter()
        // Sonst schlösse Esc gleich den ganzen Dialog
        Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
        Keys.onEscapePressed: {
            clear()
            leiste.zu()
        }
    }
}
