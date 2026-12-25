// Eine PDF in der Schnellansicht: alle Seiten untereinander, links auf Wunsch die Seiten klein zum Hinspringen.
// Strg+Mausrad zoomt; bis dahin passt immer eine ganze Seite ins Fenster.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtQuick.Pdf
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

RowLayout {
    id: ansicht

    property url adresse
    // Die Seiten links zeigen (bei einer einzelnen Seite nie)
    property bool seitenleiste: true
    readonly property int seitenzahl: datei.status === PdfDocument.Ready ? datei.pageCount : 0
    // Die Seite in der Mitte des Fensters, ab 0
    property int seite: 0
    signal fehlgeschlagen()

    spacing: 0

    // Von Hand gezoomt: Dann bleibt die Größe, auch wenn sich das Fenster ändert
    property bool gezoomt: false

    function rollen(taste) {
        const z = taste === Qt.Key_Home ? 0 : taste === Qt.Key_End ? seitenzahl - 1
                : Math.max(0, Math.min(seitenzahl - 1, seite + (taste === Qt.Key_PageUp ? -1 : 1)))
        if (seitenzahl > 0 && (z !== seite || taste === Qt.Key_Home))
            springen(z)
    }
    // Es gilt, wohin man wollte, bis man selbst rollt: Die letzte Seite kommt vielleicht nicht bis nach oben
    // Die Tabelle rückt erst nach dem nächsten Zeichnen an ihren Platz, deshalb zählt bis dahin nicht, was die Mitte zeigt.
    property bool springt: false
    Timer {
        id: gelandet
        interval: 150
        onTriggered: ansicht.springt = false
    }
    function springen(z) {
        springt = true
        gelandet.restart()
        // Qts goToPage landet rückwärts eine halbe Seite zu tief
        if (pdf.tafel) {
            pdf.tafel.cancelFlick()
            pdf.tafel.positionViewAtRow(z, TableView.AlignTop)
        } else {
            pdf.goToPage(z)
        }
        seite = z
    }
    function einpassen() {
        if (seitenzahl === 0 || gezoomt || pdf.width <= 0 || pdf.height <= 0)
            return
        const z = seite, t = pdf.tafel || pdf
        springt = true
        pdf.scaleToPage(t.width, t.height)
        springen(z)
    }
    function zoomZurueck() {
        gezoomt = false
        einpassen()
    }
    // Die Stelle unter der Maus bleibt; ohne Angabe die Mitte
    function zoomen(mal, x, y) {
        const neu = Math.max(0.1, Math.min(5, pdf.renderScale * mal))
        if (seitenzahl === 0 || neu === pdf.renderScale)
            return
        gezoomt = true
        const t = pdf.tafel
        if (!t) {
            pdf.renderScale = neu
            return
        }
        const mx = x === undefined ? t.width / 2 : x, my = y === undefined ? t.height / 2 : y
        const zelle = t.cellAtPos(mx, my, true), vorher = t.itemAtCell(zelle)
        const r = neu / pdf.renderScale
        const dx = vorher ? t.contentX + mx - vorher.x - vorher.width / 2 : 0
        const dy = vorher ? (t.contentY + my - vorher.y) / vorher.height : 0
        t.cancelFlick()
        pdf.renderScale = neu
        t.forceLayout()
        const jetzt = t.itemAtCell(zelle)
        if (vorher && jetzt) {
            t.contentX = jetzt.x + jetzt.width / 2 + dx * r - mx
            t.contentY = jetzt.y + dy * jetzt.height - my
            t.returnToBounds()
        }
    }

    QQC2.ScrollView {
        id: leiste
        Layout.fillHeight: true
        Layout.preferredWidth: Kirigami.Units.gridUnit * 9
        visible: ansicht.seitenleiste && ansicht.seitenzahl > 1
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ListView {
            id: seiten
            clip: true
            model: leiste.visible ? ansicht.seitenzahl : 0
            boundsBehavior: Flickable.StopAtBounds
            activeFocusOnTab: false
            topMargin: Kirigami.Units.smallSpacing
            bottomMargin: Kirigami.Units.smallSpacing
            // Mitgehen, wenn man rechts rollt
            readonly property int seite: ansicht.seite
            onSeiteChanged: positionViewAtIndex(seite, ListView.Contain)
            onCountChanged: Qt.callLater(() => positionViewAtIndex(ansicht.seite, ListView.Contain))

            delegate: Item {
                id: eintrag
                required property int index
                readonly property bool hier: index === ansicht.seite
                width: seiten.width
                height: blatt.height + nummer.height + 3 * Kirigami.Units.smallSpacing
                Accessible.role: Accessible.ListItem
                Accessible.name: qsTr("Seite %1").arg(index + 1)
                Accessible.onPressAction: ansicht.springen(index)

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.smallSpacing
                    anchors.rightMargin: Kirigami.Units.smallSpacing
                    radius: Kirigami.Units.cornerRadius
                    color: eintrag.hier ? Qt.alpha(Kirigami.Theme.highlightColor, 0.3)
                         : maus.containsMouse ? Qt.alpha(Kirigami.Theme.textColor, 0.07) : "transparent"
                }
                Pdfblatt {
                    id: blatt
                    anchors.horizontalCenter: parent.horizontalCenter
                    y: Kirigami.Units.smallSpacing * 1.5
                    width: Math.min(parent.width - 4 * Kirigami.Units.smallSpacing, Kirigami.Units.gridUnit * 6.5)
                    // So hoch wie die Seite, damit quer liegende keinen leeren Platz lassen; sehr lange nicht endlos
                    height: Math.round(Math.min(width * 1.5, width * mass.height / Math.max(1, mass.width)))
                    dokument: datei
                    seite: eintrag.index
                }
                QQC2.Label {
                    id: nummer
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: blatt.bottom
                    anchors.topMargin: Kirigami.Units.smallSpacing / 2
                    font: Kirigami.Theme.smallFont
                    text: eintrag.index + 1
                }
                MouseArea {
                    id: maus
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: ansicht.springen(eintrag.index)
                }
            }
        }
    }
    Kirigami.Separator {
        Layout.fillHeight: true
        visible: leiste.visible
    }

    Item {
        Layout.fillWidth: true
        Layout.fillHeight: true

        PdfMultiPageView {
            id: pdf
            anchors.fill: parent
            clip: true
            // Die Tabelle, in der Qt die Seiten zeigt; Qt gibt sie nicht heraus. Fehlt sie einmal, zoomt es ohne die Stelle
            // unter der Maus, und die Seite links folgt erst, wenn das Rollen endet.
            readonly property var tafel: Array.from(children).find(k => k.jumpLocationMargin !== undefined) || null
            onCurrentPageChanged: if (!tafel) ansicht.seite = currentPage
            onWidthChanged: Qt.callLater(ansicht.einpassen)
            onHeightChanged: Qt.callLater(ansicht.einpassen)
            // Qt rechnet die Breite des Rollbalkens dazu, dann rollte auch eine ganze Seite immer ein Stück waagerecht
            // Ohne Anlauf: Weich gerollt, zählte beim schnellen Blättern jede Taste ab einer Stelle unterwegs
            Component.onCompleted: {
                if (!tafel)
                    return
                tafel.animate = false
                tafel.columnWidthProvider = () => Math.max(tafel.width, Math.floor((datei.maxPageWidth || 0) * pdf.renderScale))
            }

            document: PdfDocument {
                id: datei
                source: ansicht.adresse
                onStatusChanged: {
                    if (datei.status === PdfDocument.Error)
                        ansicht.fehlgeschlagen()
                    // Ganze Seite im Blick, wie ein Blatt auf dem Tisch
                    else if (datei.status === PdfDocument.Ready)
                        Qt.callLater(ansicht.einpassen)
                }
            }
        }
        Connections {
            target: pdf.tafel
            function onContentYChanged() { nachsehen.start() }
        }
        // Nicht im selben Augenblick: Nach einem weiten Sprung am Rollbalken kennt die Tabelle ihre neuen Zeilen noch nicht
        Timer {
            id: nachsehen
            interval: 40
            onTriggered: {
                const t = pdf.tafel
                const z = ansicht.springt || !t ? -1 : t.cellAtPos(t.width / 2, t.height / 2, true).y
                if (z >= 0)
                    ansicht.seite = z
            }
        }
        Zoomrad {
            anchors.fill: parent
            onGedreht: (mal, x, y) => ansicht.zoomen(mal, x, y)
        }
    }
}
