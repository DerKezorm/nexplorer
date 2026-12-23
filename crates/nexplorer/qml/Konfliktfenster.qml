// Rückfrage, wenn es am Ziel schon einen Eintrag mit dem Namen gibt: ersetzen, zusammenführen, beide behalten,
// überspringen oder abbrechen. Dasselbe Fenster fragt, wenn beim Verschieben Schlagworte verloren gingen oder am Ziel
// der Platz nicht reicht. Eine für alle Fenster; sie erscheint über dem Fenster, das den Auftrag gab, und bleibt auch ohne Fenster, damit ein Auftrag nach dem Schließen nicht für immer wartet.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Window {
    id: dialog

    required property QtObject app

    readonly property int nummer: Auftragsliste.frageNummer
    readonly property bool ordner: Auftragsliste.frageBeideOrdner
    // Die andere Frage: Am Ziel gibt es keine Schlagworte, Sterne und Kommentare
    readonly property bool schlagworte: Auftragsliste.frageSchlagworte > 0
    // Und noch eine: Am Ziel ist zu wenig Platz
    readonly property bool platz: Auftragsliste.frageGebraucht > 0
    // Es geht um den ganzen Auftrag, nicht um eine Datei
    readonly property bool vorab: schlagworte || platz
    // Das Fenster (oder der Öffnen- und Speichern-Dialog), das den Auftrag gab, wenn es noch offen ist
    readonly property var besitzer: app.fenster.concat(app.dialoge).find(f => f.gehoert(Auftragsliste.frageFenster)) || null

    // 0 ersetzen, 1 zusammenführen, 2 beide behalten, 3 überspringen, 4 abbrechen; Regeln für alle weiteren Dateien:
    // 5 neuere behalten, 6 größere behalten, 7 gleiche überspringen
    function antworten(entscheidung) {
        Auftragsliste.antworten(nummer, entscheidung, fuerAlle.visible && fuerAlle.checked)
    }

    title: platz ? qsTr("Zu wenig Platz")
         : schlagworte ? qsTr("Schlagworte gehen verloren")
         : ordner ? qsTr("Ordner gibt es schon") : qsTr("Datei gibt es schon")
    flags: Qt.Dialog
    modality: Qt.WindowModal
    transientParent: besitzer
    visible: nummer > 0
    color: Kirigami.Theme.backgroundColor
    // Feste Größe nach dem Inhalt; die Grenzen lesen nicht width/height selbst, sonst gibt es eine Bindungsschleife
    readonly property real breite: Kirigami.Units.gridUnit * 32
    readonly property real hoehe: inhalt.implicitHeight + 2 * Kirigami.Units.gridUnit
    width: breite
    height: hoehe
    minimumWidth: breite
    maximumWidth: breite
    minimumHeight: hoehe
    maximumHeight: hoehe

    onNummerChanged: {
        fuerAlle.checked = false
        if (nummer > 0) {
            requestActivate()
            bereitmachen()
        }
    }
    // Das Fenster geht von selbst auf, oft mitten im Tippen. Darum gilt am Anfang der Knopf, der nichts kostet: „Beide
    // behalten“ (nicht „Überspringen“, sonst fehlte die Datei am Ziel, ohne dass es jemand merkt), bei Ordnern
    // „Zusammenführen“, das wegen jeder Datei wieder fragt, bei Schlagworten „Nur kopieren“, bei zu wenig Platz
    // „Abbrechen“. Und Tasten zählen erst einen Augenblick später.
    readonly property bool gesperrt: sperre.running
    function bereitmachen() {
        sperre.restart()
        ;(platz ? abbruchKnopf : ordner ? hauptknopf : beideKnopf).forceActiveFocus(Qt.TabFocusReason)
    }
    onActiveChanged: if (active) sperre.restart()
    Timer {
        id: sperre
        interval: 600
    }

    // Schließen heißt abbrechen; die Frage selbst bestimmt, ob das Fenster da ist
    onClosing: schliessen => {
        schliessen.accepted = false
        antworten(4)
    }

    function wann(ms) {
        return ms > 0 ? Qt.locale().toString(new Date(ms), Locale.ShortFormat) : ""
    }

    function beschreibung(groesse, zeit) {
        const teile = [groesse < 0 ? qsTr("Ordner") : Qt.locale().formattedDataSize(groesse, 1), wann(zeit)]
        return teile.filter(t => t.length > 0).join(" · ")
    }

    // Mehr als eine Sekunde Unterschied: Dateisysteme speichern die Zeit unterschiedlich genau
    readonly property int vergleich: {
        const d = Auftragsliste.frageQuelleZeit - Auftragsliste.frageZielZeit
        return Math.abs(d) < 1000 ? 0 : (d > 0 ? 1 : -1)
    }

    // Eingabe betätigt den Knopf, der den Fokus hat, und nur ihn (von Haus aus täte es nur die Leertaste)
    component Knopf: QQC2.Button {
        id: knopf
        // Genau der ist hervorgehoben, den die Eingabetaste betätigt
        highlighted: activeFocus
        Keys.onPressed: e => {
            const eingabe = e.key === Qt.Key_Return || e.key === Qt.Key_Enter
            e.accepted = eingabe || (dialog.gesperrt && e.key === Qt.Key_Space)
            if (eingabe && !e.isAutoRepeat && !dialog.gesperrt)
                knopf.clicked()
        }
    }

    ColumnLayout {
        id: inhalt
        x: Kirigami.Units.gridUnit
        y: Kirigami.Units.gridUnit
        width: dialog.breite - 2 * Kirigami.Units.gridUnit
        spacing: Kirigami.Units.largeSpacing

        Keys.onEscapePressed: if (!dialog.gesperrt) dialog.antworten(4)

        Kirigami.Heading {
            Layout.fillWidth: true
            level: 3
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: dialog.platz
                ? Sprache.fuellen(qsTr("In „%1“ fehlen %2 Platz."),
                                  [Auftragsliste.frageName || "/",
                                   Qt.locale().formattedDataSize(Auftragsliste.frageGebraucht - Auftragsliste.frageFrei, 1)])
                : dialog.schlagworte
                ? qsTr("„%1“ kann keine Schlagworte, Sterne und Kommentare speichern.").arg(Auftragsliste.frageName)
                : Sprache.fuellen(dialog.ordner ? qsTr("Den Ordner „%1“ gibt es in „%2“ schon.")
                                                : qsTr("„%1“ gibt es in „%2“ schon."),
                                  [Auftragsliste.frageName, Auftragsliste.frageOrdner])
        }
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            opacity: 0.7
            textFormat: Text.PlainText
            text: Auftragsliste.frageTitel
        }
        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.schlagworte
            wrapMode: Text.Wrap
            text: qsTr("1 Element trägt welche. Beim Verschieben gehen sie verloren.|"
                       + "%Ln Elemente tragen welche. Beim Verschieben gehen sie verloren.", "", Auftragsliste.frageSchlagworte)
                  + " " + qsTr("Beim Kopieren bleiben die Originale damit, wo sie sind.")
        }
        QQC2.Label {
            Layout.fillWidth: true
            visible: dialog.platz
            wrapMode: Text.Wrap
            text: Sprache.fuellen(qsTr("Gebraucht werden etwa %1, frei sind %2."),
                                  [Qt.locale().formattedDataSize(Auftragsliste.frageGebraucht, 1),
                                   Qt.locale().formattedDataSize(Auftragsliste.frageFrei, 1)])
                  + " " + qsTr("Was nicht mehr hineinpasst, bleibt, wo es ist.")
        }
        // RAW und JPEG zusammen: die Antwort gilt für alle Dateien des Fotos
        QQC2.Label {
            Layout.fillWidth: true
            visible: Auftragsliste.frageDateien > 1
            wrapMode: Text.Wrap
            font.weight: Font.DemiBold
            text: qsTr("Das Foto besteht aus %1 Dateien. Die Antwort gilt für alle zusammen.")
                .arg(Auftragsliste.frageDateien)
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: Auftragsliste.frageVerschieden
            type: Kirigami.MessageType.Information
            text: qsTr("Der Inhalt ist anders als am Ziel. Dateien mit gleichem Inhalt werden still übersprungen.")
        }

        GridLayout {
            visible: !dialog.vorab
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            columns: 2
            columnSpacing: Kirigami.Units.largeSpacing
            rowSpacing: Kirigami.Units.largeSpacing

            Repeater {
                model: [
                    { titel: qsTr("Neu"), pfad: Auftragsliste.frageQuelle, symbol: Auftragsliste.frageQuelleSymbol,
                      groesse: Auftragsliste.frageQuelleGroesse, zeit: Auftragsliste.frageQuelleZeit,
                      neuer: dialog.vergleich > 0 && !dialog.ordner },
                    { titel: qsTr("Vorhanden"), pfad: Auftragsliste.frageZiel, symbol: Auftragsliste.frageZielSymbol,
                      groesse: Auftragsliste.frageZielGroesse, zeit: Auftragsliste.frageZielZeit,
                      neuer: dialog.vergleich < 0 && !dialog.ordner }
                ]

                delegate: RowLayout {
                    id: seite
                    required property var modelData
                    Layout.columnSpan: 2
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing

                    Item {
                        Layout.preferredWidth: Kirigami.Units.iconSizes.huge
                        Layout.preferredHeight: Kirigami.Units.iconSizes.huge

                        Image {
                            id: bild
                            anchors.fill: parent
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            source: seite.modelData.groesse < 0 || dialog.nummer === 0 ? ""
                                : "image://vorschau/ganz" + Math.floor(seite.modelData.zeit) + "/"
                                    + encodeURIComponent(seite.modelData.pfad)
                            sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
                            sourceSize.height: Math.ceil(height * Screen.devicePixelRatio)
                            readonly property bool da: status === Image.Ready && implicitWidth > 1
                            visible: da
                        }
                        Symbol {
                            anchors.fill: parent
                            visible: !bild.da
                            source: seite.modelData.symbol.split("\n")[0]
                            fallback: seite.modelData.symbol.split("\n")[1] || "unknown"
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        RowLayout {
                            spacing: Kirigami.Units.smallSpacing
                            QQC2.Label {
                                textFormat: Text.PlainText
                                text: seite.modelData.titel
                                font.bold: true
                            }
                            QQC2.Label {
                                visible: seite.modelData.neuer
                                text: qsTr("neuer")
                                color: Kirigami.Theme.positiveTextColor
                                font: Kirigami.Theme.smallFont
                            }
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            text: dialog.beschreibung(seite.modelData.groesse, seite.modelData.zeit)
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            elide: Text.ElideMiddle
                            opacity: 0.7
                            font: Kirigami.Theme.smallFont
                            textFormat: Text.PlainText
                            text: seite.modelData.pfad
                        }
                    }
                }
            }
        }

        QQC2.CheckBox {
            id: fuerAlle
            visible: Auftragsliste.frageMehr
            text: dialog.ordner ? qsTr("Für alle weiteren Ordner in diesem Auftrag")
                                : qsTr("Für alle weiteren Dateien in diesem Auftrag")
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: !dialog.vorab
            wrapMode: Text.Wrap
            opacity: 0.7
            font: Kirigami.Theme.smallFont
            text: dialog.ordner
                ? qsTr("Zusammenführen legt den Inhalt in den vorhandenen Ordner; was es darin schon gibt, wird "
                    + "wieder gefragt.")
                : qsTr("Ersetztes kommt in den Papierkorb und lässt sich mit Strg+Z zurückholen.")
                  + (regelKnopf.visible ? " " + qsTr("Eine Regel gilt für diese und alle weiteren Dateien im Auftrag.")
                                        : "")
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing

            Knopf {
                id: abbruchKnopf
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onClicked: dialog.antworten(4)
            }
            Knopf {
                id: regelKnopf
                visible: !dialog.ordner && Auftragsliste.frageMehr
                text: qsTr("Regel …")
                onClicked: regelMenue.popup(regelKnopf, 0, regelKnopf.height)
            }
            Menue {
                id: regelMenue
                Menuepunkt {
                    text: qsTr("Neuere behalten, ältere überspringen")
                    onTriggered: dialog.antworten(5)
                }
                Menuepunkt {
                    text: qsTr("Größere behalten, kleinere überspringen")
                    onTriggered: dialog.antworten(6)
                }
                Menuepunkt {
                    visible: !Auftragsliste.frageVerschieden
                    text: qsTr("Gleiche überspringen, bei anderen fragen")
                    onTriggered: dialog.antworten(7)
                }
            }
            Item {
                Layout.fillWidth: true
            }
            Knopf {
                visible: !dialog.vorab
                text: qsTr("Überspringen")
                onClicked: dialog.antworten(3)
            }
            Knopf {
                id: beideKnopf
                visible: !dialog.platz
                text: dialog.schlagworte ? qsTr("Nur kopieren") : qsTr("Beide behalten")
                onClicked: dialog.antworten(2)
            }
            Knopf {
                id: hauptknopf
                text: dialog.platz ? qsTr("Trotzdem übertragen")
                    : dialog.schlagworte ? qsTr("Trotzdem verschieben")
                    : dialog.ordner ? qsTr("Zusammenführen") : qsTr("Ersetzen")
                onClicked: dialog.antworten(dialog.ordner ? 1 : 0)
            }
        }
    }
}
