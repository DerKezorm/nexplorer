// Die Leiste über der Liste, solange gesucht wird, wie im Finder: oben, wo gesucht wird, und Sichern; darunter je Regel
// eine Zeile („Art ist Bilder“, „Zuletzt geändert in den letzten 7 Tagen“), mit + eine weitere, mit − weg. Die Wörter
// kommen aus dem Suchfeld. Alles zusammen ist der Suchtext der Seite (Seite.qml), den ein intelligenter Ordner speichert.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Rectangle {
    id: leiste

    required property var seite
    readonly property var modell: seite.modell
    readonly property bool gesucht: modell.suche !== ""
    // Der gezeigte intelligente Ordner, wie er gespeichert ist
    readonly property var gespeichert: {
        Suchen.stand
        return seite.intelligent ? JSON.parse(Suchen.liste()).find(s => s.name === seite.intelligent) || null : null
    }
    readonly property bool unveraendert: gespeichert !== null && gespeichert.text === modell.suche
                                         && gespeichert.ordner === modell.ordner
    // Regelarten, die noch keine Zeile haben (jede höchstens einmal)
    readonly property var frei: seite.regelArten.filter(a => a.werte.length > 0 && !seite.regeln.some(r => r.art === a.id))

    // In der geteilten Ansicht: Die Orte kürzen ihre Namen und „Sichern“ zeigt nur sein Symbol, damit + und × immer da sind
    readonly property bool eng: width < Kirigami.Units.gridUnit * 42
    // Was neben Name/Inhalt und den Knöpfen für jeden Ort bleibt
    readonly property real ortBreite: Math.max(Kirigami.Units.gridUnit * 3,
        (width - Kirigami.Units.gridUnit * ((nameInhalt.visible ? (eng ? 9.5 : 11) : 5) + (eng ? 8.5 : 16))) / Math.max(2, orte.count))

    implicitHeight: spalte.implicitHeight + 2 * Kirigami.Units.smallSpacing
    color: Kirigami.Theme.backgroundColor
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false

    function hinzufuegen(nach) {
        const a = frei[0]
        if (!a)
            return
        const neu = seite.regeln.slice()
        neu.splice(nach + 1, 0, { art: a.id, wert: a.werte[a.id === "geaendert" || a.id === "erstellt" ? 2 : 0][0] })
        seite.regelnSetzen(neu)
    }
    function entfernen(i) {
        const neu = seite.regeln.slice()
        neu.splice(i, 1)
        seite.regelnSetzen(neu)
    }
    function aendern(i, art, wert) {
        const neu = seite.regeln.slice()
        neu[i] = { art: art, wert: wert }
        seite.regelnSetzen(neu)
    }

    ColumnLayout {
        id: spalte
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: Kirigami.Units.smallSpacing }
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            // Wie im Finder: die Wörter im Namen oder im Inhalt suchen
            Segmente {
                id: nameInhalt
                visible: leiste.seite.einstellungen.inhaltssuche || leiste.seite.imInhalt
                Layout.fillWidth: false
                Layout.preferredWidth: Kirigami.Units.gridUnit * (leiste.eng ? 7.5 : 9)
                namen: [qsTr("Name"), qsTr("Inhalt")]
                currentIndex: leiste.seite.imInhalt ? 1 : 0
                onCurrentIndexChanged: {
                    leiste.seite.inhaltUmschalten(currentIndex === 1)
                    currentIndex = Qt.binding(() => leiste.seite.imInhalt ? 1 : 0)
                }
                QQC2.ToolTip.text: qsTr("Name: die Wörter im Namen. "
                                         + "Inhalt: im Text von Dokumenten, PDFs und erkannten Scans.")
                QQC2.ToolTip.visible: nameMaus.hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                HoverHandler { id: nameMaus }
            }
            QQC2.Label {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                text: nameInhalt.visible ? qsTr("in:") : qsTr("Suchen in:")
                opacity: 0.7
            }
            // Mehrere Orte aus dem Fenster „Intelligenter Ordner“: nur genannt
            QQC2.Label {
                visible: leiste.seite.orte.length > 0
                Layout.maximumWidth: Math.min(Kirigami.Units.gridUnit * 24, 2 * leiste.ortBreite)
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: leiste.seite.orte.map(o => qsTr("„%1“").arg(leiste.seite.ortsName(o))).join(", ")
            }
            // Persönlicher Ordner oder der Ordner, in dem die Suche begann
            Repeater {
                id: orte
                model: {
                    if (leiste.seite.orte.length > 0)
                        return []
                    const heim = leiste.modell.heim
                    const orte = [heim]
                    const u = leiste.seite.ursprung
                    if (u && u !== heim)
                        orte.push(u)
                    if (leiste.seite.suchortJetzt !== heim && orte.indexOf(leiste.seite.suchortJetzt) < 0)
                        orte.push(leiste.seite.suchortJetzt)
                    return orte
                }
                delegate: QQC2.AbstractButton {
                    id: ort
                    required property string modelData
                    readonly property bool an: leiste.seite.suchortJetzt === modelData
                    Layout.maximumWidth: leiste.ortBreite
                    hoverEnabled: true
                    leftPadding: Kirigami.Units.largeSpacing
                    rightPadding: Kirigami.Units.largeSpacing
                    topPadding: Kirigami.Units.smallSpacing
                    bottomPadding: Kirigami.Units.smallSpacing
                    onClicked: leiste.seite.suchortSetzen(modelData)
                    QQC2.ToolTip.text: modelData
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    background: Rectangle {
                        radius: height / 2
                        color: ort.an ? Kirigami.Theme.highlightColor
                             : Qt.alpha(Kirigami.Theme.textColor, ort.hovered ? 0.12 : 0.06)
                    }
                    contentItem: QQC2.Label {
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        text: ort.modelData === leiste.modell.heim ? qsTr("Persönlicher Ordner")
                            : qsTr("„%1“").arg(leiste.seite.ortsName(ort.modelData))
                        color: ort.an ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                    }
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                elide: Text.ElideRight
                opacity: 0.7
                textFormat: Text.PlainText
                text: leiste.seite.intelligent ? qsTr("Intelligenter Ordner „%1“").arg(leiste.seite.intelligent)
                    : !leiste.gesucht ? qsTr("Wörter ins Suchfeld oder mit + eine Regel, etwa „Art: Bilder“") : ""
            }
            // Im Öffnen- und Speichern-Dialog wird nur gesucht, nicht gesichert
            Symbolknopf {
                visible: !leiste.unveraendert && !leiste.seite.dialog
                enabled: leiste.gesucht
                mitText: !leiste.eng
                icon.source: "image://symbol/bookmark-plus"
                beschriftung: leiste.gespeichert ? qsTr("Änderungen speichern") : qsTr("Speichern …")
                onClicked: {
                    const g = leiste.gespeichert
                    if (g)
                        Suchen.aendern(g.name, g.name, leiste.modell.suche, leiste.modell.ordner, g.symbol, g.farbe)
                    else
                        leiste.seite.sichern()
                }
            }
            Symbolknopf {
                visible: leiste.gespeichert !== null && !leiste.seite.dialog
                icon.source: "image://symbol/pencil"
                beschriftung: qsTr("Bearbeiten …")
                onClicked: leiste.seite.sichern()
            }
            Symbolknopf {
                icon.source: "image://symbol/plus"
                beschriftung: qsTr("Regel hinzufügen")
                enabled: leiste.frei.length > 0
                onClicked: leiste.hinzufuegen(leiste.seite.regeln.length - 1)
            }
            Symbolknopf {
                icon.source: "image://symbol/x"
                beschriftung: qsTr("Suche beenden")
                onClicked: leiste.seite.regelnBeenden()
            }
        }

        // Eine Zeile je Regel
        Repeater {
            model: leiste.seite.regeln
            delegate: RowLayout {
                id: regel
                required property var modelData
                required property int index
                readonly property var art: leiste.seite.regelArt(modelData.art)
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.smallSpacing

                // Was: die eigene Art und die freien
                QQC2.ComboBox {
                    readonly property var arten: leiste.seite.regelArten.filter(a => a.id === regel.modelData.art
                                                                               || leiste.frei.indexOf(a) >= 0)
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 10
                    model: arten.map(a => a.name)
                    currentIndex: arten.findIndex(a => a.id === regel.modelData.art)
                    onActivated: i => {
                        const a = arten[i]
                        if (a.id !== regel.modelData.art)
                            leiste.aendern(regel.index, a.id, a.werte[a.id === "geaendert" || a.id === "erstellt" ? 2 : 0][0])
                    }
                }
                QQC2.Label {
                    text: regel.modelData.art === "art" || regel.modelData.art === "schlagwort" ? qsTr("ist") : ""
                    visible: text !== ""
                    opacity: 0.7
                }
                QQC2.ComboBox {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 13
                    model: regel.art.werte.map(w => w[1])
                    currentIndex: regel.art.werte.findIndex(w => w[0] === regel.modelData.wert)
                    onActivated: i => leiste.aendern(regel.index, regel.modelData.art, regel.art.werte[i][0])
                }
                Item { Layout.fillWidth: true }
                Symbolknopf {
                    icon.source: "image://symbol/minus"
                    beschriftung: qsTr("Regel entfernen")
                    onClicked: leiste.entfernen(regel.index)
                }
                Symbolknopf {
                    icon.source: "image://symbol/plus"
                    beschriftung: qsTr("Regel hinzufügen")
                    enabled: leiste.frei.length > 0
                    onClicked: leiste.hinzufuegen(regel.index)
                }
            }
        }

        // Was die Leiste nicht als Auswahl zeigt: in Worten, bearbeitet wird es im Fenster
        RowLayout {
            visible: leiste.seite.weitere.length > 0 || leiste.seite.oder
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: (leiste.seite.oder ? [qsTr("Eine Regel genügt")] : [])
                    .concat(leiste.seite.weitere.map(r => leiste.seite.regelText(r))).join(" · ")
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/pencil"
                beschriftung: qsTr("Bearbeiten …")
                onClicked: leiste.seite.sichern()
            }
        }
    }
}
