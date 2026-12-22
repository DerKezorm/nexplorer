// In der Statuszeile: laufende Dateiaufträge aller Fenster mit Fortschritt. Ein Klick zeigt die Liste, in der sich
// jeder Auftrag anhalten und abbrechen lässt. Ging bei einem fertigen etwas nicht, steht hier, was, bis es jemand
// weggeklickt hat.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtQuick.Shapes
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Symbolknopf {
    id: knopf

    readonly property var fehler: Auftragsliste.fehler === "" ? [] : JSON.parse(Auftragsliste.fehler)
    readonly property int fehlerzahl: fehler.reduce((n, a) => n + a.fehler.length + a.mehr, 0)

    visible: Auftragsliste.aktiv > 0 || fehlerzahl > 0
    down: liste.visible
    Layout.rightMargin: Kirigami.Units.smallSpacing
    rightPadding: Kirigami.Units.largeSpacing
    onClicked: liste.visible ? liste.close() : liste.open()
    onVisibleChanged: if (!visible) liste.close()


    contentItem: RowLayout {
        spacing: Kirigami.Units.smallSpacing
        Kirigami.Icon {
            visible: knopf.fehlerzahl > 0
            source: "dialog-warning"
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.preferredWidth: Layout.preferredHeight
        }
        QQC2.Label {
            visible: knopf.fehlerzahl > 0
            text: qsTr("1 Fehler|%Ln Fehler", "", knopf.fehlerzahl)
        }
        // Ein Laufwerk ist weg: Das soll man auch sehen, ohne die Liste zu öffnen
        Symbol {
            visible: Auftragsliste.getrennt > 0
            source: "image://symbol/plug"
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.preferredWidth: Layout.preferredHeight
        }
        QQC2.Label {
            visible: Auftragsliste.getrennt > 0
            text: qsTr("Verbindung weg")
        }
        QQC2.BusyIndicator {
            visible: Auftragsliste.aktiv > 0 && Auftragsliste.anteil < 0
            running: visible
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.preferredWidth: Layout.preferredHeight
        }
        QQC2.ProgressBar {
            visible: Auftragsliste.aktiv > 0 && Auftragsliste.anteil >= 0
            from: 0
            to: 1
            value: Auftragsliste.anteil
            Layout.preferredWidth: Kirigami.Units.gridUnit * 6
        }
        QQC2.Label {
            visible: Auftragsliste.aktiv > 0
            text: qsTr("1 Auftrag|%Ln Aufträge", "", Auftragsliste.aktiv)
        }
    }

    // „noch 3 Min.“
    function restzeit(sekunden) {
        if (sekunden < 0)
            return ""
        if (sekunden < 60)
            return qsTr("noch %1 Sek.").arg(Math.max(1, Math.round(sekunden)))
        if (sekunden < 3600)
            return qsTr("noch %1 Min.").arg(Math.round(sekunden / 60))
        const h = Math.floor(sekunden / 3600)
        return qsTr("noch %1 Std. %2 Min.").arg(h).arg(Math.round((sekunden - h * 3600) / 60))
    }

    function groesse(b) {
        return Qt.locale().formattedDataSize(b, 1)
    }

    QQC2.Popup {
        id: liste
        width: Kirigami.Units.gridUnit * 28
        x: knopf.width - width
        y: -height - Kirigami.Units.smallSpacing
        padding: Kirigami.Units.largeSpacing

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            // Was nicht ging, mit vollem Weg ab dem übertragenen Ordner
            ColumnLayout {
                visible: knopf.fehlerzahl > 0
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                QQC2.ScrollView {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.min(fehlertext.implicitHeight, Kirigami.Units.gridUnit * 14)
                    contentWidth: availableWidth
                    QQC2.TextArea {
                        id: fehlertext
                        readOnly: true
                        wrapMode: Text.Wrap
                        textFormat: TextEdit.PlainText
                        background: null
                        text: knopf.fehler.map(a => a.titel + "\n" + a.fehler.map(f => "•  " + f).join("\n")
                                                    + (a.mehr <= 0 ? "" : "\n"
                                                       + qsTr("… und 1 weitere|… und %Ln weitere", "", a.mehr)))
                              .join("\n\n")
                    }
                }
                Repeater {
                    model: knopf.fehler.filter(a => a.nochmal > 0)
                    delegate: RowLayout {
                        id: nochmal
                        required property var modelData
                        Layout.fillWidth: true
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            text: qsTr("1 Datei ging nicht.|%Ln Dateien gingen nicht.", "", nochmal.modelData.nochmal)
                        }
                        Symbolknopf {
                            mitText: true
                            beschriftung: qsTr("Noch einmal versuchen")
                            icon.source: "image://symbol/rotate-cw"
                            onClicked: Auftragsliste.nochEinmal(nochmal.modelData.nummer)
                        }
                    }
                }
                Symbolknopf {
                    Layout.alignment: Qt.AlignRight
                    mitText: true
                    beschriftung: qsTr("Gelesen")
                    icon.source: "image://symbol/check"
                    onClicked: Auftragsliste.fehlerGelesen()
                }
            }

            ListView {
                id: auftraege
                visible: Auftragsliste.aktiv > 0
                Layout.fillWidth: true
                implicitHeight: Math.min(contentHeight, Kirigami.Units.gridUnit * 20)
                clip: true
                spacing: Kirigami.Units.gridUnit
                model: Auftragsliste

                delegate: ColumnLayout {
                    id: auftrag
                    required property int kennung
                    required property string titel
                    required property bool laeuft
                    required property bool angehalten
                    required property bool fragt
                    required property real bytes
                    required property real gesamt
                    required property real dateien
                    required property real dateienGesamt
                    required property real sekunden
                    required property string datei
                    required property real tempo
                    required property string verlauf
                    required property bool abbruch
                    required property int phase
                    required property string weg
                    readonly property bool getrennt: weg !== "" && !abbruch

                    width: ListView.view.width
                    spacing: Kirigami.Units.smallSpacing

                    RowLayout {
                        Layout.fillWidth: true
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: auftrag.titel
                            elide: Text.ElideMiddle
                            font.bold: true
                        }
                        // Symbolknopf: der KDE-Stil zeichnet image://-Symbole nicht und schriebe den Text in den Knopf
                        Symbolknopf {
                            visible: auftrag.laeuft && auftrag.gesamt > 0 && !auftrag.abbruch && !auftrag.getrennt
                            icon.source: auftrag.angehalten ? "image://symbol/play" : "image://symbol/pause"
                            beschriftung: auftrag.angehalten ? qsTr("Fortsetzen") : qsTr("Anhalten")
                            onClicked: Auftragsliste.anhalten(auftrag.kennung, !auftrag.angehalten)
                        }
                        Symbolknopf {
                            visible: !auftrag.laeuft && !auftrag.abbruch
                            icon.source: "image://symbol/play"
                            beschriftung: qsTr("Sofort starten, ohne zu warten")
                            onClicked: Auftragsliste.sofort(auftrag.kennung)
                        }
                        Symbolknopf {
                            visible: !auftrag.getrennt
                            icon.source: "image://symbol/circle-stop"
                            beschriftung: qsTr("Abbrechen")
                            onClicked: Auftragsliste.abbrechen(auftrag.kennung)
                        }
                    }
                    // Fortschritt. Sobald die Geschwindigkeit zweimal gemessen ist, wie im Explorer: die Fläche zeigt, wie
                    // weit es ist, die Kurve darüber, wie schnell es dabei lief.
                    Item {
                        id: bild
                        Layout.fillWidth: true
                        readonly property real anteil: auftrag.gesamt > 0 ? Math.min(1, auftrag.bytes / auftrag.gesamt) : 0
                        // Die erste Messung gilt auch für den Anfang, damit die Kurve links beginnt
                        readonly property var punkte: {
                            const p = auftrag.gesamt > 0 ? JSON.parse(auftrag.verlauf || "[]") : []
                            return p.length > 0 && p[0][0] > 0 ? [[0, p[0][1]]].concat(p) : p
                        }
                        readonly property bool mitVerlauf: punkte.length >= 3
                        readonly property real hoechstes: Math.max(1, ...punkte.map(p => p[1])) * 1.15
                        readonly property var linie: punkte.map(p => Qt.point(p[0] * width, height - (height - 1) * p[1] / hoechstes))
                        implicitHeight: mitVerlauf ? Kirigami.Units.gridUnit * 3 : balken.implicitHeight
                        Behavior on implicitHeight {
                            NumberAnimation { duration: Kirigami.Units.longDuration; easing.type: Easing.OutCubic }
                        }

                        QQC2.ProgressBar {
                            id: balken
                            visible: !bild.mitVerlauf
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            from: 0
                            to: 1
                            value: bild.anteil
                            indeterminate: auftrag.laeuft && auftrag.gesamt <= 0 && !auftrag.angehalten
                        }

                        Rectangle {
                            visible: bild.mitVerlauf
                            anchors.fill: parent
                            radius: Kirigami.Units.cornerRadius
                            color: Qt.alpha(Kirigami.Theme.textColor, 0.05)
                            clip: true

                            // Wie weit es ist
                            Rectangle {
                                width: parent.width * bild.anteil
                                height: parent.height
                                color: Qt.alpha(Kirigami.Theme.highlightColor, 0.12)
                            }
                            Shape {
                                anchors.fill: parent
                                preferredRendererType: Shape.CurveRenderer
                                ShapePath {
                                    strokeColor: "transparent"
                                    fillColor: Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
                                    PathPolyline {
                                        path: bild.linie.length < 2 ? [] : [Qt.point(bild.linie[0].x, bild.height)]
                                            .concat(bild.linie, [Qt.point(bild.linie[bild.linie.length - 1].x, bild.height)])
                                    }
                                }
                                ShapePath {
                                    strokeColor: Kirigami.Theme.highlightColor
                                    strokeWidth: 1.5
                                    fillColor: "transparent"
                                    joinStyle: ShapePath.RoundJoin
                                    PathPolyline {
                                        path: bild.linie
                                    }
                                }
                            }
                        }
                    }
                    // Die Zahlen auf eine eigene Zeile, die nie gekürzt wird; der Dateiname darunter darf es
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        opacity: 0.7
                        font: Kirigami.Theme.smallFont
                        textFormat: Text.PlainText
                        text: {
                            if (auftrag.abbruch)
                                return qsTr("Wird abgebrochen, räumt auf …")
                            if (auftrag.fragt)
                                return qsTr("Wartet auf deine Antwort")
                            if (auftrag.getrennt)
                                return qsTr("Verbindung zu „%1“ weg. Es geht weiter, sobald sie zurück ist.")
                                    .arg(auftrag.weg)
                            if (!auftrag.laeuft)
                                return qsTr("Wartet, bis die Übertragung davor fertig oder angehalten ist")
                            // Sticks und Karten: fertig ist erst, was dort liegt. Verschieben auf ein anderes Laufwerk:
                            // gelöscht wird erst, wenn die Kopie sicher liegt
                            if (auftrag.phase === 1)
                                return qsTr("Wird fest auf den Datenträger geschrieben, bitte nicht abziehen …")
                            if (auftrag.phase === 2)
                                return qsTr("Löscht am alten Ort, was verschoben ist …")
                            if (auftrag.gesamt <= 0)
                                return qsTr("Läuft …")
                            let teile = [qsTr("%1 von %2").arg(knopf.groesse(auftrag.bytes))
                                         .arg(knopf.groesse(auftrag.gesamt))]
                            if (auftrag.angehalten)
                                teile.unshift(qsTr("Angehalten"))
                            else {
                                if (auftrag.tempo >= 0)
                                    teile.push(knopf.groesse(auftrag.tempo) + "/s")
                                if (auftrag.sekunden >= 0)
                                    teile.push(knopf.restzeit(auftrag.sekunden))
                            }
                            return teile.join(" · ")
                        }
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        Layout.topMargin: -Kirigami.Units.smallSpacing
                        visible: auftrag.laeuft && !auftrag.getrennt && !auftrag.angehalten && !auftrag.fragt && !auftrag.abbruch && auftrag.phase === 0 && auftrag.datei !== ""
                        elide: Text.ElideMiddle
                        opacity: 0.7
                        font: Kirigami.Theme.smallFont
                        textFormat: Text.PlainText
                        text: auftrag.datei
                    }
                    RowLayout {
                        visible: auftrag.getrennt
                        Layout.alignment: Qt.AlignRight
                        Symbolknopf {
                            mitText: true
                            beschriftung: qsTr("Jetzt versuchen")
                            icon.source: "image://symbol/rotate-cw"
                            onClicked: Auftragsliste.jetztVersuchen(auftrag.kennung)
                        }
                        Symbolknopf {
                            mitText: true
                            beschriftung: qsTr("Abbrechen")
                            icon.source: "image://symbol/circle-stop"
                            onClicked: Auftragsliste.abbrechen(auftrag.kennung)
                        }
                    }
                }
            }

            Symbolknopf {
                Layout.alignment: Qt.AlignRight
                visible: Auftragsliste.aktiv > 1
                mitText: true
                beschriftung: qsTr("Alle abbrechen")
                icon.source: "image://symbol/circle-stop"
                onClicked: Auftragsliste.alleAbbrechen()
            }
        }
    }
}
