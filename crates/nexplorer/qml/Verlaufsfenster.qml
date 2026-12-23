// Verlauf aller Dateiaktionen dieser Sitzung (Bearbeiten › Verlauf …, Strg+Alt+Z): was sich rückgängig machen lässt,
// das Neueste oben, und was schon zurückgenommen ist. Jeder Schritt lässt sich einzeln umkehren, auch ein älterer.
// Haben spätere Schritte dieselben Dateien berührt, sagt das Fenster es vorher; überschrieben wird beim Umkehren nie
// (nex-core rueckgaengig.rs), was nicht geht, meldet die Statuszeile.
// Der zweite Reiter, das Protokoll, reicht über den Neustart hinaus und ist nur zum Nachsehen (nex-core protokoll.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    // Das Ordnermodell des Fensters, das es öffnete (für Meldungen und die Auswahl danach)
    property var modell: null
    property string heim: ""
    required property var einstellungen
    // Ein älterer Schritt, für den erst gefragt wird: {nummer, rueckgaengig, text, spaeter: [texte]}
    property var frage: null

    readonly property var daten: JSON.parse(Auftragsliste.journal || '{"rueck":[],"vor":[]}')

    // ── Protokoll ──
    property var protokoll: []
    // Zeit des aufgeklappten Eintrags
    property real offen: -1
    property bool leerenFragen: false
    function protokollLesen() {
        protokoll = JSON.parse(Auftragsliste.protokoll(protokollSuche.text))
    }
    function tag(ms) {
        const d = new Date(ms), heute = new Date()
        const mitternacht = t => new Date(t.getFullYear(), t.getMonth(), t.getDate()).getTime()
        const tage = Math.round((mitternacht(heute) - mitternacht(d)) / 86400000)
        return tage === 0 ? qsTr("Heute") : tage === 1 ? qsTr("Gestern")
            : Qt.locale().toString(d, qsTr("dddd, d. MMMM yyyy"))
    }
    function ordnerVon(p) {
        return p.slice(0, p.lastIndexOf("/")) || "/"
    }
    // Wohin es ging, sonst woher es kam: der Ordner, wenn es bei allen derselbe ist
    function wohin(e) {
        const orte = seite => {
            const alle = e.dateien.map(d => d[seite]).filter(p => p).map(ordnerVon)
            return alle.length === 0 ? "" : alle.every(o => o === alle[0]) ? kurz(alle[0]) : qsTr("mehrere Ordner")
        }
        const von = orte(0), nach = e.papierkorb ? qsTr("Papierkorb") : orte(1)
        return von && nach && von !== nach ? von + " → " + nach : nach || von
    }
    function zeigen(pfad) {
        if (!modell)
            return
        modell.zeigen(ordnerVon(pfad), [pfad])
        if (transientParent)
            transientParent.requestActivate()
    }
    onVisibleChanged: if (visible) protokollLesen()
    Connections {
        target: Auftragsliste
        function onJournalChanged() {
            if (reiter.currentIndex === 1)
                lesenGleich.restart()
        }
    }
    Timer {
        id: lesenGleich
        interval: 200
        onTriggered: fenster.protokollLesen()
    }

    width: Kirigami.Units.gridUnit * 34
    height: Kirigami.Units.gridUnit * 30
    minimumWidth: Kirigami.Units.gridUnit * 24
    minimumHeight: Kirigami.Units.gridUnit * 14
    color: Kirigami.Theme.backgroundColor
    title: qsTr("Verlauf")

    function kurz(p) {
        return heim && (p === heim || p.startsWith(heim + "/")) ? "~" + p.slice(heim.length) : p
    }

    function wann(ms) {
        const sekunden = (Date.now() - ms) / 1000
        if (sekunden < 60)
            return qsTr("gerade eben")
        if (sekunden < 3600)
            return qsTr("vor 1 Min.|vor %Ln Min.", "", Math.round(sekunden / 60))
        return new Date(ms).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }

    // Der neueste Schritt geht ohne Frage; bei älteren erst sagen, was danach noch dieselben Dateien berührt hat
    function umkehren(eintrag, rueckgaengig, neuester) {
        const spaeter = neuester ? [] : JSON.parse(Auftragsliste.spaeterBeruehrt(eintrag.nummer, rueckgaengig))
        if (spaeter.length > 0) {
            frage = { nummer: eintrag.nummer, rueckgaengig: rueckgaengig, text: eintrag.text, spaeter: spaeter }
            return
        }
        frage = null
        modell.zuruecknehmen(eintrag.nummer, rueckgaengig)
    }

    // Damit „vor 3 Min.“ weiterzählt
    property int takt: 0
    Timer {
        interval: 30000
        running: fenster.visible
        repeat: true
        onTriggered: fenster.takt++
    }

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: fenster.frage ? fenster.frage = null : fenster.leerenFragen ? fenster.leerenFragen = false : fenster.close()
    }

    component Abschnitt: ColumnLayout {
        id: abschnitt
        property string titel
        property var eintraege: []
        property bool rueckgaengig: true
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing
        visible: eintraege.length > 0
        QQC2.Label {
            text: abschnitt.titel
            font: Kirigami.Theme.smallFont
            opacity: 0.7
        }
        Gruppe {
            Repeater {
                model: abschnitt.eintraege
                delegate: Angabe {
                    id: zeile
                    required property var modelData
                    required property int index
                    Symbol {
                        source: "image://symbol/" + (abschnitt.rueckgaengig ? "clock" : "rotate-ccw-clock")
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        opacity: 0.6
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            text: zeile.modelData.text
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideMiddle
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                            textFormat: Text.PlainText
                            text: {
                                fenster.takt
                                return fenster.wann(zeile.modelData.zeit)
                                       + (zeile.modelData.ort ? " · " + fenster.kurz(zeile.modelData.ort) : "")
                            }
                        }
                    }
                    Symbolknopf {
                        mitText: true
                        icon.source: "image://symbol/" + (abschnitt.rueckgaengig ? "undo-2" : "redo-2")
                        beschriftung: abschnitt.rueckgaengig ? qsTr("Rückgängig") : qsTr("Wiederholen")
                        onClicked: fenster.umkehren(zeile.modelData, abschnitt.rueckgaengig, zeile.index === 0)
                    }
                }
            }
        }
    }

    header: Item {
        implicitHeight: reiter.implicitHeight + 2 * Kirigami.Units.largeSpacing
        Segmente {
            id: reiter
            anchors { fill: parent; margins: Kirigami.Units.largeSpacing }
            namen: [qsTr("Rückgängig machen"), qsTr("Protokoll")]
            onCurrentIndexChanged: {
                if (currentIndex === 1) {
                    fenster.protokollLesen()
                    protokollSuche.forceActiveFocus()
                }
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        visible: reiter.currentIndex === 1
        spacing: Kirigami.Units.smallSpacing

        Kirigami.SearchField {
            id: protokollSuche
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            placeholderText: qsTr("Datei, Ordner oder Aktion suchen …")
            onTextChanged: lesenGleich.restart()
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            visible: fenster.leerenFragen
            type: Kirigami.MessageType.Warning
            text: qsTr("Das ganze Protokoll löschen? Deine Dateien betrifft das nicht.")
            actions: [
                Kirigami.Action {
                    text: qsTr("Protokoll löschen")
                    onTriggered: {
                        Auftragsliste.protokollLeeren()
                        fenster.leerenFragen = false
                        fenster.protokollLesen()
                    }
                },
                Kirigami.Action {
                    text: qsTr("Abbrechen")
                    onTriggered: fenster.leerenFragen = false
                }
            ]
        }
        QQC2.ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            ListView {
                id: protokollListe
                clip: true
                model: fenster.protokoll
                boundsBehavior: Flickable.StopAtBounds
                delegate: ColumnLayout {
                    id: eintrag
                    required property var modelData
                    required property int index
                    readonly property bool auf: fenster.offen === modelData.zeit
                    readonly property string tag: fenster.tag(modelData.zeit)
                    readonly property bool neuerTag: index === 0 || fenster.tag(fenster.protokoll[index - 1].zeit) !== tag
                    width: ListView.view.width
                    spacing: 0

                    QQC2.Label {
                        visible: eintrag.neuerTag
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.topMargin: Kirigami.Units.largeSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        text: eintrag.tag
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                    }
                    QQC2.ItemDelegate {
                        Layout.fillWidth: true
                        enabled: eintrag.modelData.dateien.length > 0
                        onClicked: fenster.offen = eintrag.auf ? -1 : eintrag.modelData.zeit
                        contentItem: RowLayout {
                            spacing: Kirigami.Units.largeSpacing
                            QQC2.Label {
                                text: new Date(eintrag.modelData.zeit).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
                                opacity: 0.7
                                font.features: { "tnum": 1 }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideMiddle
                                    textFormat: Text.PlainText
                                    text: eintrag.modelData.text
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideMiddle
                                    font: Kirigami.Theme.smallFont
                                    opacity: 0.7
                                    textFormat: Text.PlainText
                                    text: [fenster.wohin(eintrag.modelData),
                                           eintrag.modelData.abgebrochen ? qsTr("abgebrochen") : "",
                                           eintrag.modelData.fehler > 0
                                           ? qsTr("1 Fehler|%Ln Fehler", "", eintrag.modelData.fehler) : ""]
                                          .filter(t => t).join(" · ")
                                }
                            }
                            Symbol {
                                source: "image://symbol/" + (eintrag.auf ? "chevron-down" : "chevron-right")
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: implicitWidth
                                opacity: 0.6
                            }
                        }
                    }
                    Repeater {
                        model: eintrag.auf ? eintrag.modelData.dateien : []
                        delegate: RowLayout {
                            id: dateizeile
                            required property var modelData
                            // Wo sie danach lag; Weggeworfenes und Gelöschtes: wo sie war
                            readonly property string pfad: modelData[1] || modelData[0]
                            Layout.fillWidth: true
                            Layout.leftMargin: Kirigami.Units.gridUnit * 3
                            Layout.rightMargin: Kirigami.Units.largeSpacing
                            spacing: Kirigami.Units.smallSpacing
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideMiddle
                                font: Kirigami.Theme.smallFont
                                textFormat: Text.PlainText
                                text: {
                                    const von = dateizeile.modelData[0], nach = dateizeile.modelData[1]
                                    return von && nach && von !== nach ? fenster.kurz(von) + "  →  " + fenster.kurz(nach) : fenster.kurz(nach || von)
                                }
                            }
                            Symbolknopf {
                                icon.source: "image://symbol/folder-open"
                                beschriftung: qsTr("Im Ordner zeigen")
                                onClicked: fenster.zeigen(dateizeile.pfad)
                            }
                        }
                    }
                    QQC2.Label {
                        visible: eintrag.auf && eintrag.modelData.anzahl > eintrag.modelData.dateien.length
                        Layout.leftMargin: Kirigami.Units.gridUnit * 3
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                        text: visible ? qsTr("und 1 weitere|und %Ln weitere", "",
                                             eintrag.modelData.anzahl - eintrag.modelData.dateien.length) : ""
                    }
                }
                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - 4 * Kirigami.Units.gridUnit
                    visible: protokollListe.count === 0
                    icon.source: "image://symbol/file-clock"
                    text: protokollSuche.text !== "" ? qsTr("Nichts gefunden") : qsTr("Noch nichts aufgeschrieben")
                    explanation: fenster.einstellungen.protokoll ? "" : qsTr("Das Protokoll ist in den Einstellungen "
                        + "unter „Allgemein“ ausgeschaltet.")
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            Layout.leftMargin: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: qsTr("Nur zum Nachsehen, nur auf diesem Rechner. Nach 90 Tagen fällt ein Eintrag weg.")
                      + (protokollListe.count === 500 ? " " + qsTr("Gezeigt sind die neuesten 500.") : "")
            }
            Symbolknopf {
                icon.source: "image://symbol/trash-2"
                beschriftung: qsTr("Protokoll löschen …")
                enabled: protokollListe.count > 0
                onClicked: fenster.leerenFragen = true
            }
        }
    }

    QQC2.ScrollView {
        anchors.fill: parent
        visible: reiter.currentIndex === 0
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            width: parent.width - 2 * Kirigami.Units.largeSpacing
            x: Kirigami.Units.largeSpacing
            y: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.largeSpacing

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: fenster.frage !== null
                type: Kirigami.MessageType.Warning
                text: Darstellung.klartext(fenster.frage
                      ? Sprache.fuellen(qsTr("Nach %1 hat ein späterer Schritt dieselben Dateien berührt: %2.|"
                                             + "Nach %1 haben %Ln spätere Schritte dieselben Dateien berührt: %2.", "",
                                             fenster.frage.spaeter.length),
                                        [fenster.frage.text, fenster.frage.spaeter.join(", ")])
                        + " " + qsTr("Rückgängig macht nur, was noch geht, und überschreibt nichts.")
                      : "")
                actions: [
                    Kirigami.Action {
                        text: fenster.frage && fenster.frage.rueckgaengig ? qsTr("Trotzdem rückgängig")
                                                                          : qsTr("Trotzdem wiederholen")
                        onTriggered: {
                            const f = fenster.frage
                            fenster.frage = null
                            fenster.modell.zuruecknehmen(f.nummer, f.rueckgaengig)
                        }
                    },
                    Kirigami.Action {
                        text: qsTr("Abbrechen")
                        onTriggered: fenster.frage = null
                    }
                ]
            }

            Abschnitt {
                titel: qsTr("Lässt sich rückgängig machen")
                eintraege: fenster.daten.rueck
                rueckgaengig: true
            }
            Abschnitt {
                titel: qsTr("Zurückgenommen")
                eintraege: fenster.daten.vor
                rueckgaengig: false
            }

            Kirigami.PlaceholderMessage {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.gridUnit * 4
                visible: fenster.daten.rueck.length === 0 && fenster.daten.vor.length === 0
                icon.source: "image://symbol/rotate-ccw-clock"
                text: qsTr("Noch nichts geschehen")
                explanation: qsTr("Kopieren, Verschieben, Umbenennen, Wegwerfen und alles andere, was sich "
                    + "zurücknehmen lässt, steht hier, solange nexplorer läuft.")
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.bottomMargin: Kirigami.Units.largeSpacing
                visible: fenster.daten.rueck.length + fenster.daten.vor.length > 0
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                text: qsTr("Die letzten 100 Schritte dieser Sitzung. Endgültig Gelöschtes kommt nicht wieder und "
                    + "steht nur im Protokoll.")
            }
        }
    }
}
