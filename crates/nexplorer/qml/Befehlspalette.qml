// Befehlspalette (Strg+Umschalt+P): alles, was nexplorer kann, und alle Orte, zum Eintippen. Ein Pfad, der mit / oder ~
// beginnt, wird geöffnet (als letzter Eintrag, ein passender Ort geht vor). Die Einträge liefert das Fenster beim Öffnen (`quelle`); jeder hat text, symbol, kuerzel,
// gruppe, auf Wunsch immer (bleibt beim Tippen am Ende stehen), ort (ein Ordner: die Wörter treffen auch Teile seines Pfads, „rech 26“ findet Rechnungen/2026), hinweis (etwa der Pfad eines Ortes), an (eingeschaltet) und tun.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.Popup {
    id: palette

    // Liefert die Einträge, so wie es gerade ist
    property var quelle: () => []
    // Öffnet einen eingetippten Pfad
    property var pfadOeffnen: pfad => {}

    property string aufforderung: qsTr("Befehl, Ort oder Pfad …")
    // Der Eintrag für einen eingetippten Pfad, %1 ist der Pfad
    property string pfadText: qsTr("Öffnen: %1")
    // Überschrift über dem Feld, leer: keine
    property string titel: ""

    property var alle: []
    property var treffer: []

    parent: QQC2.Overlay.overlay
    modal: true
    focus: true
    closePolicy: QQC2.Popup.CloseOnEscape | QQC2.Popup.CloseOnPressOutside
    width: Math.min(Kirigami.Units.gridUnit * 34, parent ? parent.width - Kirigami.Units.gridUnit * 2 : 0)
    x: parent ? Math.round((parent.width - width) / 2) : 0
    y: Kirigami.Units.gridUnit * 3
    padding: 0

    QQC2.Overlay.modal: Rectangle {
        color: Qt.alpha("black", 0.25)
    }

    background: Kirigami.ShadowedRectangle {
        Kirigami.Theme.colorSet: Kirigami.Theme.View
        Kirigami.Theme.inherit: false
        color: Kirigami.Theme.backgroundColor
        radius: Kirigami.Units.cornerRadius * 2
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.15)
        shadow.size: Kirigami.Units.gridUnit
        shadow.yOffset: 2
        shadow.color: Qt.alpha("black", 0.35)
    }

    onAboutToShow: {
        ansicht.zuletzt = Qt.point(-1, -1)
        alle = quelle()
        feld.text = ""
        filtern()
    }
    onOpened: feld.forceActiveFocus()

    // Kleinbuchstaben, Umlaute als ae/oe/ue und ß als ss; Zeichen mit Akzent ohne ihn
    function einfach(text) {
        return text.toLowerCase().replace(/ä/g, "ae").replace(/ö/g, "oe").replace(/ü/g, "ue").replace(/ß/g, "ss")
            .normalize("NFD").replace(/[\u0300-\u036f]/g, "")
    }
    // Dasselbe mit Umlauten als Grundbuchstaben, damit auch „grosse“ die „Größe“ findet
    function schlicht(text) {
        return text.toLowerCase().replace(/ß/g, "ss").normalize("NFD").replace(/[\u0300-\u036f]/g, "")
    }

    // Beginnt ein Teil des Pfads (oder ein Wort darin) mit `w`?
    function pfadanfang(heu, w) {
        for (let i = heu.indexOf(w); i >= 0; i = heu.indexOf(w, i + 1))
            if (i === 0 || /[\s\/_.-]/.test(heu[i - 1]))
                return true
        return false
    }

    // Jedes eingetippte Wort muss vorkommen; Treffer am Wortanfang stehen vorn
    function filtern() {
        const worte = einfach(feld.text).split(/\s+/).filter(w => w.length > 0)
        let liste = []
        for (let i = 0; i < alle.length; i++) {
            const e = alle[i]
            if (e.immer)
                continue
            const roh = e.text + " " + (e.gruppe || "") + " " + (e.stichworte || "") + " " + (e.hinweis || "")
            const heu = einfach(roh) + " " + schlicht(roh)
            const titel = einfach(e.text) + " " + schlicht(e.text)
            let wert = 0, passt = true
            for (const w of worte) {
                const stelle = heu.indexOf(w)
                if (stelle < 0) {
                    passt = false
                    break
                }
                const imTitel = titel.indexOf(w)
                const imPfad = e.ort && imTitel < 0 ? pfadanfang(heu, w) : false
                wert += imTitel === 0 ? 0 : imTitel > 0 && /\s/.test(titel[imTitel - 1]) || imPfad ? 1 : imTitel > 0 ? 2 : 3
            }
            if (passt)
                liste.push({ e: e, wert: wert, nr: i })
        }
        liste.sort((a, b) => a.wert - b.wert || a.nr - b.nr)
        let neu = liste.map(t => t.e)
        const pfad = feld.text.trim()
        if (pfad.startsWith("/") || pfad.startsWith("~"))
            neu.push({ text: pfadText.arg(pfad), symbol: "corner-down-left", gruppe: qsTr("Pfad"),
                       tun: () => pfadOeffnen(pfad) })
        treffer = neu.concat(alle.filter(e => e.immer))
        ansicht.currentIndex = treffer.length > 0 ? 0 : -1
    }

    function ausfuehren(zeile) {
        const e = treffer[zeile]
        if (!e)
            return
        danach = e.tun
        close()
    }
    // Erst wenn die Palette ganz zu ist (auch ausgeblendet) und den Fokus zurückgegeben hat, damit Dialoge und Fokus
    // dorthin gehen, wo sie hingehören
    property var danach: null
    onClosed: {
        const tun = danach
        danach = null
        if (tun)
            Qt.callLater(tun)
    }

    contentItem: ColumnLayout {
        spacing: 0

        QQC2.Label {
            visible: palette.titel !== ""
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            Layout.bottomMargin: 0
            text: palette.titel
            textFormat: Text.PlainText
            font.bold: true
            elide: Text.ElideMiddle
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.largeSpacing

            Symbol {
                source: "image://symbol/search"
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
                opacity: 0.6
            }
            QQC2.TextField {
                id: feld
                Layout.fillWidth: true
                placeholderText: palette.aufforderung
                background: null
                leftPadding: 0
                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.15
                onTextEdited: palette.filtern()
                Keys.onPressed: ereignis => {
                    const n = palette.treffer.length
                    const seite = Math.max(1, Math.floor(ansicht.height / Kirigami.Units.gridUnit / 2))
                    switch (ereignis.key) {
                    case Qt.Key_Down: ansicht.currentIndex = Math.min(n - 1, ansicht.currentIndex + 1); break
                    case Qt.Key_Up: ansicht.currentIndex = Math.max(0, ansicht.currentIndex - 1); break
                    case Qt.Key_PageDown: ansicht.currentIndex = Math.min(n - 1, ansicht.currentIndex + seite); break
                    case Qt.Key_PageUp: ansicht.currentIndex = Math.max(0, ansicht.currentIndex - seite); break
                    case Qt.Key_Return:
                    case Qt.Key_Enter: palette.ausfuehren(ansicht.currentIndex); break
                    default: return
                    }
                    ereignis.accepted = true
                }
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
        }

        ListView {
            id: ansicht
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(contentHeight, Kirigami.Units.gridUnit * 22) + (count > 0 ? topMargin + bottomMargin : 0)
            topMargin: Kirigami.Units.smallSpacing
            bottomMargin: Kirigami.Units.smallSpacing
            clip: true
            model: palette.treffer
            highlightMoveDuration: 0
            boundsBehavior: Flickable.StopAtBounds
            QQC2.ScrollBar.vertical: QQC2.ScrollBar {}

            // Die Maus wählt erst, wenn sie sich bewegt, nicht schon, weil sie beim Öffnen zufällig über der Liste steht
            property point zuletzt: Qt.point(-1, -1)
            HoverHandler {
                onPointChanged: {
                    const p = point.position
                    if (ansicht.zuletzt.x >= 0 && (Math.abs(p.x - ansicht.zuletzt.x) > 1 || Math.abs(p.y - ansicht.zuletzt.y) > 1)) {
                        const zeile = ansicht.indexAt(p.x + ansicht.contentX, p.y + ansicht.contentY)
                        if (zeile >= 0)
                            ansicht.currentIndex = zeile
                    }
                    ansicht.zuletzt = p
                }
            }

            // Gruppenname über dem ersten Eintrag jeder Gruppe, solange nichts eingetippt ist
            section.property: feld.text === "" ? "gruppe" : ""
            section.delegate: QQC2.Label {
                required property string section
                text: section
                leftPadding: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                topPadding: Kirigami.Units.smallSpacing
                bottomPadding: Kirigami.Units.smallSpacing / 2
                font: Kirigami.Theme.smallFont
                opacity: 0.7
            }

            delegate: QQC2.ItemDelegate {
                id: eintrag
                required property var modelData
                required property int index
                width: ListView.view.width
                leftPadding: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                rightPadding: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                highlighted: ListView.isCurrentItem
                onClicked: palette.ausfuehren(index)

                background: Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.smallSpacing
                    anchors.rightMargin: Kirigami.Units.smallSpacing
                    radius: Kirigami.Units.cornerRadius
                    color: eintrag.highlighted ? Qt.alpha(Kirigami.Theme.highlightColor, 0.25) : "transparent"
                }

                contentItem: RowLayout {
                    spacing: Kirigami.Units.largeSpacing
                    Symbol {
                        source: "image://symbol/" + (eintrag.modelData.symbol || "command")
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    QQC2.Label {
                        textFormat: Text.PlainText
                        text: eintrag.modelData.text
                        elide: Text.ElideRight
                        Layout.maximumWidth: Math.ceil(implicitWidth)
                    }
                    QQC2.Label {
                        textFormat: Text.PlainText
                        text: eintrag.modelData.hinweis || ""
                        visible: text !== ""
                        elide: Text.ElideMiddle
                        opacity: 0.7
                        Layout.fillWidth: true
                    }
                    Item {
                        Layout.fillWidth: true
                        visible: !eintrag.modelData.hinweis
                    }
                    Symbol {
                        visible: eintrag.modelData.an === true
                        source: "image://symbol/check"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        opacity: 0.7
                    }
                    QQC2.Label {
                        text: eintrag.modelData.kuerzel ? qsTr(eintrag.modelData.kuerzel) : ""
                        visible: text !== ""
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                    }
                }
            }
        }

        QQC2.Label {
            visible: palette.treffer.length === 0
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("Nichts gefunden")
            opacity: 0.7
        }
    }
}
