// Werkzeugleiste anpassen, wie im Finder: oben die Leiste, wie sie ist, darunter alles, was hineinkann. Hineinziehen,
// darin verschieben, zum Entfernen herausziehen; ein Klick auf ein Teil unten nimmt es auf oder heraus. Jede Änderung
// gilt sofort, in allen Fenstern. Abstände gibt es beliebig oft, alles andere einmal.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    required property Einstellungen einstellungen
    required property var katalog
    required property var standard

    title: qsTr("Werkzeugleiste anpassen")
    preferredWidth: Kirigami.Units.gridUnit * 44

    readonly property var reihe: {
        const r = einstellungen.werkzeugleiste
        return (r && r.length > 0 ? r : standard).filter(k => eintrag(k) !== null)
    }

    function eintrag(kennung) {
        for (const e of katalog)
            if (e.kennung === kennung)
                return e
        return null
    }

    function setzen(r) {
        einstellungen.werkzeugleiste = r
    }

    // Ein Teil unten angeklickt: hinein (ans Ende) oder heraus
    function umschalten(kennung) {
        const e = eintrag(kennung)
        const r = reihe.slice()
        const da = r.indexOf(kennung)
        if (da >= 0 && !e.mehrfach)
            r.splice(da, 1)
        else
            r.push(kennung)
        setzen(r)
    }

    // ---- Ziehen: `zug` ist, was gezogen wird ({kennung, von}: von ist die Stelle in der Leiste, -1 von unten)
    property var zug: null
    property point zugPunkt
    // Wohin es in der Leiste käme; -1, solange es nicht über ihr ist
    property int ziel: -1

    function ziehen(kennung, von, szene) {
        zug = { kennung: kennung, von: von }
        bewegen(szene)
    }

    function bewegen(szene) {
        zugPunkt = flaeche.mapFromItem(null, szene.x, szene.y)
        const imRahmen = rahmen.mapFromItem(null, szene.x, szene.y)
        const drin = imRahmen.x >= -Kirigami.Units.gridUnit && imRahmen.x <= rahmen.width + Kirigami.Units.gridUnit
            && imRahmen.y >= -Kirigami.Units.gridUnit && imRahmen.y <= rahmen.height + Kirigami.Units.gridUnit
        ziel = drin ? stelle(reiheFluss.mapFromItem(null, szene.x, szene.y)) : -1
    }

    // Die Stelle im Fluss der Leiste, vor der ein Punkt liegt
    function stelle(p) {
        for (let i = 0; i < teileOben.count; i++) {
            const c = teileOben.itemAt(i)
            if (!c)
                continue
            if (p.y < c.y + c.height && (p.y < c.y || p.x < c.x + c.width / 2))
                return i
        }
        return teileOben.count
    }

    function loslassen() {
        if (!zug)
            return
        const r = reihe.slice()
        const e = eintrag(zug.kennung)
        let von = zug.von
        // Von unten etwas, das schon oben steht: dann wird es verschoben
        if (von < 0 && !e.mehrfach)
            von = r.indexOf(zug.kennung)
        let wohin = ziel
        if (wohin >= 0) {
            if (von >= 0) {
                r.splice(von, 1)
                if (wohin > von)
                    wohin--
            }
            r.splice(wohin, 0, zug.kennung)
            setzen(r)
        } else if (zug.von >= 0) {
            // Aus der Leiste herausgezogen
            r.splice(zug.von, 1)
            setzen(r)
        }
        zug = null
        ziel = -1
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Fertig")
            icon.source: "image://symbol/check"
            onTriggered: dialog.close()
        }
    ]

    readonly property bool mitText: einstellungen.werkzeugText

    Item {
        id: flaeche
        // Die Leiste oben und die Knöpfe unten stehen fest; nur die Auswahl dazwischen rollt. Erst so hoch, dass ein
        // guter Teil der Auswahl zu sehen ist; ein größeres Fenster gibt ihr den Rest.
        implicitWidth: spalte.implicitWidth
        implicitHeight: kopf.implicitHeight + fuss.implicitHeight + Math.min(auswahl.implicitHeight, Kirigami.Units.gridUnit * 22)
                        + 2 * spalte.spacing

        ColumnLayout {
            id: spalte
            anchors.fill: parent
            spacing: Kirigami.Units.largeSpacing

            ColumnLayout {
                id: kopf
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    text: qsTr("Zieh, was du brauchst, in die Leiste und verschieb es dort. Zum Entfernen zieh "
                               + "es heraus oder klick es unten noch einmal an.")
                }

                // Die Leiste, wie sie im Fenster aussieht
                Rectangle {
                    id: rahmen
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    implicitHeight: reiheFluss.implicitHeight + 2 * Kirigami.Units.smallSpacing
                    radius: Kirigami.Units.cornerRadius * 2
                    Kirigami.Theme.colorSet: Kirigami.Theme.Header
                    Kirigami.Theme.inherit: false
                    color: Kirigami.Theme.backgroundColor
                    border.width: dialog.zug && dialog.ziel >= 0 ? 2 : 1
                    border.color: dialog.zug && dialog.ziel >= 0 ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.12)
                    Behavior on border.color { ColorAnimation { duration: Kirigami.Units.shortDuration } }

                    Flow {
                        id: reiheFluss
                        x: Kirigami.Units.smallSpacing
                        y: Kirigami.Units.smallSpacing
                        width: rahmen.width - 2 * Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.smallSpacing

                        Repeater {
                            id: teileOben
                            model: dialog.reihe
                            delegate: Oben {
                                required property string modelData
                                required property int index
                                e: dialog.eintrag(modelData)
                                stelle: index
                                // Was gerade gezogen wird, tritt zurück
                                opacity: dialog.zug && dialog.zug.von === index ? 0.25 : 1
                            }
                        }
                    }

                    // Wo es hinkäme
                    Rectangle {
                        readonly property Item vor: dialog.ziel >= 0 && dialog.ziel < teileOben.count ? teileOben.itemAt(dialog.ziel) : null
                        readonly property Item letztes: teileOben.count > 0 ? teileOben.itemAt(teileOben.count - 1) : null
                        visible: dialog.zug !== null && dialog.ziel >= 0
                        width: 3
                        radius: 1.5
                        height: (vor || letztes) ? (vor || letztes).height : Kirigami.Units.gridUnit * 2
                        x: reiheFluss.x + (vor ? vor.x - 3 : letztes ? letztes.x + letztes.width + 1 : 0)
                        y: reiheFluss.y + (vor ? vor.y : letztes ? letztes.y : 0)
                        color: Kirigami.Theme.highlightColor
                    }
                }
            }

            // Alles, was hineinkann: je Gruppe eine Karte
            QQC2.ScrollView {
                id: rollen
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff
                // Die Maus zieht Teile, statt die Fläche zu schieben; gerollt wird mit dem Rad oder der Leiste
                Component.onCompleted: contentItem.acceptedButtons = Qt.NoButton

                ColumnLayout {
                    id: auswahl
                    width: rollen.availableWidth
                    spacing: Kirigami.Units.largeSpacing

                    Repeater {
                        // `gruppe` wie in Fenster.werkzeugKatalog()
                        model: [
                            { gruppe: "Gehen", name: qsTr("Gehen") },
                            { gruppe: "Ansicht", name: qsTr("Ansicht") },
                            { gruppe: "Bearbeiten", name: qsTr("Bearbeiten") },
                            { gruppe: "Datei", name: qsTr("Datei") },
                            { gruppe: "Platz", name: qsTr("Suche und Abstände") }
                        ]
                        delegate: ColumnLayout {
                            id: gruppe
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: Kirigami.Units.smallSpacing
                            QQC2.Label {
                                Layout.leftMargin: Kirigami.Units.largeSpacing
                                text: gruppe.modelData.name
                                font.weight: Font.DemiBold
                                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 0.85
                                opacity: 0.7
                            }
                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: kacheln.implicitHeight + 2 * Kirigami.Units.smallSpacing
                                radius: Kirigami.Units.cornerRadius * 2.5
                                color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.05))
                                border.width: 1
                                border.color: Qt.alpha(Kirigami.Theme.textColor, 0.06)
                                Flow {
                                    id: kacheln
                                    x: Kirigami.Units.smallSpacing
                                    y: Kirigami.Units.smallSpacing
                                    width: parent.width - 2 * Kirigami.Units.smallSpacing
                                    spacing: 2
                                    Repeater {
                                        model: dialog.katalog.filter(e => e.gruppe === gruppe.modelData.gruppe)
                                        delegate: Kachel {
                                            required property var modelData
                                            e: modelData
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            RowLayout {
                id: fuss
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    text: qsTr("Zeigen")
                }
                Segmente {
                    id: anzeige
                    Layout.fillWidth: false
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                    namen: [qsTr("Nur Symbole"), qsTr("Symbole und Text")]
                    currentIndex: dialog.einstellungen.werkzeugText ? 1 : 0
                    onCurrentIndexChanged: dialog.einstellungen.werkzeugText = currentIndex === 1
                    Connections {
                        target: dialog.einstellungen
                        function onWerkzeugTextChanged() {
                            anzeige.currentIndex = dialog.einstellungen.werkzeugText ? 1 : 0
                        }
                    }
                }
                Item {
                    Layout.fillWidth: true
                }
                QQC2.Button {
                    text: qsTr("Standard wiederherstellen")
                    icon.source: "image://symbol/undo-2"
                    enabled: dialog.einstellungen.werkzeugleiste.length > 0
                    onClicked: dialog.setzen([])
                }
            }
        }

        // Was gezogen wird, unter der Maus
        Rectangle {
            visible: dialog.zug !== null
            z: 10
            x: dialog.zugPunkt.x - width / 2
            y: dialog.zugPunkt.y - height / 2
            width: geistReihe.implicitWidth + 2 * Kirigami.Units.largeSpacing
            height: Kirigami.Units.gridUnit * 2
            radius: height / 2
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: dialog.ziel < 0 && dialog.zug && dialog.zug.von >= 0 ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.highlightColor
            RowLayout {
                id: geistReihe
                anchors.centerIn: parent
                readonly property var e: dialog.zug ? dialog.eintrag(dialog.zug.kennung) : null
                readonly property bool weg: dialog.ziel < 0 && dialog.zug !== null && dialog.zug.von >= 0
                Symbol {
                    source: !geistReihe.e ? "" : "image://symbol/" + (geistReihe.weg ? "minus" : geistReihe.e.symbol)
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                QQC2.Label {
                    text: !geistReihe.e ? "" : geistReihe.weg ? qsTr("Entfernen") : geistReihe.e.text
                }
            }
        }
    }

    // Ziehen an einem Teil, oben wie unten
    component Zieher: DragHandler {
        required property var e
        required property int von
        target: null
        grabPermissions: PointerHandler.CanTakeOverFromAnything
        cursorShape: active ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onActiveChanged: {
            if (active)
                dialog.ziehen(e.kennung, von, centroid.scenePosition)
            else
                dialog.loslassen()
        }
        onCentroidChanged: if (active) dialog.bewegen(centroid.scenePosition)
    }

    // Ein Teil oben, so wie es in der Werkzeugleiste aussieht; beim Darüberfahren mit × zum Entfernen
    component Oben: QQC2.AbstractButton {
        id: teil
        required property var e
        required property int stelle
        readonly property bool feld: e.art === "pfad" || e.art === "suche"
        readonly property bool platz: e.art === "abstand" || e.art === "dehnbar"

        hoverEnabled: true
        implicitHeight: Math.round(Kirigami.Units.gridUnit * 1.9)
        implicitWidth: e.art === "pfad" ? Kirigami.Units.gridUnit * 10
            : e.art === "suche" ? Kirigami.Units.gridUnit * 7
            : e.art === "dehnbar" ? Kirigami.Units.gridUnit * 4
            : e.art === "abstand" ? Kirigami.Units.gridUnit * 1.5
            : inhalt.implicitWidth + 2 * Kirigami.Units.smallSpacing + (e.art === "ansicht" ? 4 : 0)
        Accessible.name: e.text
        QQC2.ToolTip.text: e.text
        QQC2.ToolTip.visible: hovered && !dialog.zug
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay

        Zieher {
            e: teil.e
            von: teil.stelle
        }

        background: Rectangle {
            radius: Kirigami.Units.cornerRadius + 2
            color: teil.feld ? Kirigami.Theme.alternateBackgroundColor
                : teil.e.art === "ansicht" ? Qt.alpha(Kirigami.Theme.textColor, teil.hovered ? 0.1 : 0.05)
                : Qt.alpha(Kirigami.Theme.textColor, teil.hovered ? 0.08 : 0)
            border.width: teil.feld || teil.platz ? 1 : 0
            border.color: Qt.alpha(Kirigami.Theme.textColor, teil.platz ? 0.25 : 0.15)
        }

        contentItem: Item {
            RowLayout {
                id: inhalt
                anchors.verticalCenter: parent.verticalCenter
                x: teil.feld ? Kirigami.Units.smallSpacing * 2 : (parent.width - width) / 2
                spacing: teil.e.teile ? 0 : Kirigami.Units.smallSpacing
                Repeater {
                    model: teil.e.teile ? teil.e.teile : [teil.e]
                    delegate: Item {
                        required property var modelData
                        implicitWidth: teil.e.teile ? Math.round(Kirigami.Units.gridUnit * 1.6) : Kirigami.Units.iconSizes.small
                        implicitHeight: Kirigami.Units.iconSizes.small
                        Symbol {
                            anchors.centerIn: parent
                            source: "image://symbol/" + (teil.e.art === "pfad" ? "folder" : modelData.symbol)
                            width: Kirigami.Units.iconSizes.small
                            height: width
                            opacity: teil.platz || teil.feld ? 0.5 : 1
                        }
                    }
                }
                QQC2.Label {
                    visible: teil.feld || (dialog.mitText && teil.e.art !== "ansicht" && teil.e.art !== "zurueckvor" && !teil.platz)
                    text: teil.e.art === "pfad" ? qsTr("Pfad") : teil.e.art === "suche" ? qsTr("Suchen …") : teil.e.text
                    opacity: teil.feld ? 0.5 : 1
                }
            }
        }

        Rectangle {
            visible: teil.hovered && !dialog.zug
            anchors { right: parent.right; top: parent.top; margins: -5 }
            width: Kirigami.Units.iconSizes.small
            height: width
            radius: width / 2
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.3)
            Symbol {
                anchors.centerIn: parent
                source: "image://symbol/x"
                width: parent.width * 0.7
                height: width
            }
            TapHandler {
                onTapped: {
                    const r = dialog.reihe.slice()
                    r.splice(teil.stelle, 1)
                    dialog.setzen(r)
                }
            }
        }
    }

    // Eine Kachel unten: Symbol über dem Namen. Steht es schon in der Leiste, trägt es ein Abzeichen.
    component Kachel: QQC2.AbstractButton {
        id: kachel
        required property var e
        readonly property bool drin: !e.mehrfach && dialog.reihe.indexOf(e.kennung) >= 0

        hoverEnabled: true
        implicitWidth: Kirigami.Units.gridUnit * 6.2
        implicitHeight: spalteK.implicitHeight + 2 * Kirigami.Units.smallSpacing
        Accessible.name: e.text
        QQC2.ToolTip.text: drin ? qsTr("Steht schon in der Leiste; ein Klick nimmt es heraus")
                                : qsTr("Ein Klick nimmt es in die Leiste")
        QQC2.ToolTip.visible: hovered && !dialog.zug
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay * 2

        onClicked: dialog.umschalten(e.kennung)

        Zieher {
            e: kachel.e
            von: -1
        }

        background: Rectangle {
            radius: Kirigami.Units.cornerRadius * 2
            color: Qt.alpha(Kirigami.Theme.textColor, kachel.down ? 0.12 : kachel.hovered ? 0.07 : 0)
            Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
        }

        contentItem: Item {
            ColumnLayout {
                id: spalteK
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                spacing: Kirigami.Units.smallSpacing

                Rectangle {
                    Layout.alignment: Qt.AlignHCenter
                    implicitWidth: Math.max(Kirigami.Units.gridUnit * 2.2, kachelReihe.implicitWidth + 2 * Kirigami.Units.smallSpacing)
                    implicitHeight: Kirigami.Units.gridUnit * 2.2
                    radius: Kirigami.Units.cornerRadius * 2
                    color: kachel.drin ? Qt.alpha(Kirigami.Theme.highlightColor, 0.18) : Qt.alpha(Kirigami.Theme.textColor, 0.08)
                    border.width: kachel.drin ? 1 : 0
                    border.color: Qt.alpha(Kirigami.Theme.highlightColor, 0.5)
                    RowLayout {
                        id: kachelReihe
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: kachel.e.teile ? kachel.e.teile : [kachel.e]
                            delegate: Symbol {
                                required property var modelData
                                source: "image://symbol/" + modelData.symbol
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                            }
                        }
                    }
                    // Abzeichen: steht schon in der Leiste
                    Rectangle {
                        visible: kachel.drin
                        anchors { right: parent.right; top: parent.top; margins: -5 }
                        width: Math.round(Kirigami.Units.iconSizes.small * 0.9)
                        height: width
                        radius: width / 2
                        color: Kirigami.Theme.highlightColor
                        Symbol {
                            anchors.centerIn: parent
                            source: "image://symbol/check/" + Kirigami.Theme.highlightedTextColor.toString().slice(-6)
                            width: parent.width * 0.7
                            height: width
                        }
                    }
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: 2
                    Layout.rightMargin: 2
                    horizontalAlignment: Text.AlignHCenter
                    text: kachel.e.text
                    wrapMode: Text.WordWrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 0.85
                }
            }
        }
    }
}
