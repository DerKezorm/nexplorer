// Die Einstellungen als eigenes Fenster: links die Bereiche (wie die Seitenleiste), rechts deren Gruppen mit Schaltern.
// Alles gilt sofort und für alle Fenster (Einstellungen.qml).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Das Fenster, aus dem es kam (für „Aktueller Ordner“)
    required property var quelle
    readonly property Einstellungen einstellungen: quelle.einstellungen

    title: qsTr("Einstellungen")
    preferredWidth: Kirigami.Units.gridUnit * 36
    padding: 0
    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Schließen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    // Wie die Abschnitte der Seitenleiste heißen
    readonly property Seitenleiste.Bereichsnamen bereichsnamen: Seitenleiste.Bereichsnamen {}
    // [{kuerzel, name}], voran die des Systems
    readonly property var sprachen: [{ kuerzel: "", name: qsTr("Wie das System") }].concat(JSON.parse(Sprache.alle()))

    // Öffnet gleich einen Bereich (seine Kennung), etwa „Seitenleiste“ aus deren Rechtsklickmenü
    function zeigenBei(bereich) {
        const i = bereiche.findIndex(b => b.kennung === bereich)
        if (i >= 0)
            wahl.currentIndex = i
        open()
    }

    readonly property var bereiche: [
        { kennung: "Allgemein", name: qsTr("Allgemein"), symbol: "settings" },
        { kennung: "Ansicht", name: qsTr("Ansicht"), symbol: "layout-grid" },
        { kennung: "Seitenleiste", name: qsTr("Seitenleiste"), symbol: "panel-left" },
        { kennung: "Suche", name: qsTr("Suche"), symbol: "search" },
        { kennung: "Verbindungen", name: qsTr("Verbindungen"), symbol: "plug" }
    ]

    RowLayout {
        spacing: 0

        // Bereiche
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 10
            color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.045))

            ListView {
                id: wahl
                anchors.fill: parent
                anchors.topMargin: Kirigami.Units.largeSpacing
                model: dialog.bereiche
                // Mit der Tastatur: Tab hierher, dann Hoch und Runter
                activeFocusOnTab: true
                Keys.onUpPressed: currentIndex = Math.max(0, currentIndex - 1)
                Keys.onDownPressed: currentIndex = Math.min(count - 1, currentIndex + 1)
                currentIndex: 0
                interactive: false
                delegate: QQC2.ItemDelegate {
                    id: bereich
                    focusPolicy: Qt.NoFocus
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    leftInset: Kirigami.Units.largeSpacing
                    rightInset: Kirigami.Units.largeSpacing
                    topInset: 1
                    bottomInset: 1
                    leftPadding: leftInset + Kirigami.Units.largeSpacing
                    topPadding: Kirigami.Units.smallSpacing + 2
                    bottomPadding: Kirigami.Units.smallSpacing + 2
                    onClicked: wahl.currentIndex = index
                    background: Rectangle {
                        radius: Kirigami.Units.cornerRadius * 2
                        color: bereich.ListView.isCurrentItem ? Qt.alpha(Kirigami.Theme.highlightColor, 0.32)
                             : Qt.alpha(Kirigami.Theme.textColor, bereich.hovered ? 0.06 : 0)
                        border.width: wahl.activeFocus && bereich.ListView.isCurrentItem ? 2 : 0
                        border.color: Kirigami.Theme.highlightColor
                    }
                    contentItem: RowLayout {
                        spacing: Kirigami.Units.smallSpacing * 2
                        Symbol {
                            source: "image://symbol/" + bereich.modelData.symbol
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: bereich.modelData.name
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
        Kirigami.Separator {
            Layout.fillHeight: true
        }

        // Inhalt des gewählten Bereichs; rollt für sich, die Bereiche links bleiben stehen
        QQC2.ScrollView {
            id: rollen
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 30
            contentWidth: availableWidth
            // Nur so hoch wie die gewählte Seite (der StackLayout nähme die höchste)
            contentHeight: seiten.children[seiten.currentIndex].implicitHeight + 4 * Kirigami.Units.largeSpacing
            QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

            StackLayout {
                id: seiten
                x: Kirigami.Units.largeSpacing * 2
                y: Kirigami.Units.largeSpacing * 2
                width: rollen.availableWidth - 4 * Kirigami.Units.largeSpacing
                currentIndex: wahl.currentIndex

                // ---- Allgemein ----
                Seitenspalte {
                    Kirigami.Heading {
                        level: 2
                        text: qsTr("Allgemein")
                    }
                    Gruppe {
                        titel: qsTr("Sprache")
                        Angabe {
                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.topMargin: Kirigami.Units.smallSpacing
                                Layout.bottomMargin: Kirigami.Units.smallSpacing
                                spacing: 2
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    text: qsTr("Sprache der Oberfläche")
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    text: qsTr("Gilt, sobald nexplorer neu startet: alle Fenster schließen und "
                                               + "nexplorer wieder öffnen.")
                                    wrapMode: Text.Wrap
                                    font: Kirigami.Theme.smallFont
                                    opacity: 0.7
                                }
                            }
                            QQC2.ComboBox {
                                Layout.alignment: Qt.AlignVCenter
                                model: dialog.sprachen
                                textRole: "name"
                                currentIndex: Math.max(0, dialog.sprachen.findIndex(
                                                               s => s.kuerzel === dialog.einstellungen.sprache))
                                onActivated: i => dialog.einstellungen.sprache = dialog.sprachen[i].kuerzel
                                Accessible.name: qsTr("Sprache der Oberfläche")
                            }
                        }
                    }
                    Gruppe {
                        titel: qsTr("Dateien und Ordner öffnen")
                        QQC2.ButtonGroup {
                            id: klickGruppe
                        }
                        Angabe {
                            QQC2.RadioButton {
                                Layout.fillWidth: true
                                text: qsTr("Mit Doppelklick")
                                checked: !dialog.einstellungen.einfacherKlick
                                QQC2.ButtonGroup.group: klickGruppe
                                onToggled: dialog.einstellungen.einfacherKlick = !checked
                            }
                        }
                        Angabe {
                            QQC2.RadioButton {
                                Layout.fillWidth: true
                                text: qsTr("Mit einfachem Klick (auswählen mit Strg)")
                                checked: dialog.einstellungen.einfacherKlick
                                QQC2.ButtonGroup.group: klickGruppe
                                onToggled: dialog.einstellungen.einfacherKlick = checked
                            }
                        }
                        Angabe {
                            QQC2.CheckBox {
                                Layout.fillWidth: true
                                text: qsTr("Ordner beim Ziehen öffnen, wenn man kurz darauf wartet")
                                checked: dialog.einstellungen.aufspringen
                                onToggled: dialog.einstellungen.aufspringen = checked
                            }
                        }
                    }
                    QQC2.ButtonGroup { id: startGruppe }
                    Gruppe {
                        id: startwahl
                        titel: qsTr("Neue Fenster beginnen in")
                        readonly property string wert: dialog.einstellungen.startordner
                        Angabe {
                            QQC2.RadioButton {
                                Layout.fillWidth: true
                                text: qsTr("Wie beim letzten Mal (alle Bereiche und Tabs)")
                                checked: startwahl.wert === "sitzung"
                                QQC2.ButtonGroup.group: startGruppe
                                onToggled: if (checked) dialog.einstellungen.startordner = "sitzung"
                            }
                        }
                        Angabe {
                            QQC2.RadioButton {
                                Layout.fillWidth: true
                                text: qsTr("Persönlicher Ordner")
                                checked: startwahl.wert === "~" || startwahl.wert === ""
                                QQC2.ButtonGroup.group: startGruppe
                                onToggled: if (checked) dialog.einstellungen.startordner = "~"
                            }
                        }
                        Angabe {
                            QQC2.RadioButton {
                                Layout.fillWidth: true
                                text: qsTr("Zuletzt geöffneter Ordner")
                                checked: startwahl.wert === "zuletzt"
                                QQC2.ButtonGroup.group: startGruppe
                                onToggled: if (checked) dialog.einstellungen.startordner = "zuletzt"
                            }
                        }
                        Angabe {
                            QQC2.RadioButton {
                                id: festerStart
                                text: qsTr("Dieser Ordner:")
                                checked: startwahl.wert !== "~" && startwahl.wert !== "" && startwahl.wert !== "zuletzt"
                                         && startwahl.wert !== "sitzung"
                                QQC2.ButtonGroup.group: startGruppe
                                onToggled: if (checked) dialog.einstellungen.startordner = startFeld.text.trim() || "~/Downloads"
                            }
                            QQC2.TextField {
                                id: startFeld
                                Layout.fillWidth: true
                                enabled: festerStart.checked
                                text: festerStart.checked ? startwahl.wert : ""
                                placeholderText: "~/Downloads"
                                onEditingFinished: if (festerStart.checked) dialog.einstellungen.startordner = text.trim() || "~"
                                readonly property bool fehlt: enabled && text.trim() !== "" && Favoriten.ordnerFehlt(text.trim())
                                color: fehlt ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                                QQC2.ToolTip.text: qsTr("Diesen Ordner gibt es nicht.")
                                QQC2.ToolTip.visible: fehlt && (hovered || activeFocus)
                            }
                            QQC2.Button {
                                text: qsTr("Aktueller Ordner")
                                flat: true
                                enabled: !dialog.quelle.seite.modell.papierkorb
                                onClicked: {
                                    const ordner = dialog.quelle.seite.modell.ordner
                                    const heim = dialog.quelle.seite.modell.heim
                                    dialog.einstellungen.startordner = ordner === heim ? "~"
                                        : ordner.startsWith(heim + "/") ? "~" + ordner.slice(heim.length) : ordner
                                }
                            }
                        }
                    }
                    Gruppe {
                        titel: qsTr("Kopieren und Verschieben")
                        Schalter {
                            name: qsTr("Kopien nachprüfen")
                            hinweis: qsTr("Jede kopierte Datei wird vom Datenträger zurückgelesen und Byte für Byte "
                                          + "mit dem Original verglichen; beim Verschieben auf ein anderes Laufwerk, "
                                          + "bevor das Original geht. Dauert etwa doppelt so lange, merkt aber "
                                          + "fehlerhafte Sticks und Karten.")
                            an: dialog.einstellungen.nachpruefen
                            onUmgeschaltet: wert => dialog.einstellungen.nachpruefen = wert
                        }
                        Schalter {
                            name: qsTr("Protokoll führen")
                            hinweis: qsTr("Schreibt auf, was wann wohin kopiert, verschoben, umbenannt oder gelöscht "
                                          + "wurde, zum Nachsehen unter Bearbeiten › Verlauf. Nur auf diesem Rechner, "
                                          + "90 Tage lang.")
                            an: dialog.einstellungen.protokoll
                            onUmgeschaltet: wert => dialog.einstellungen.protokoll = wert
                        }
                    }
                    Gruppe {
                        id: portalwahl
                        titel: qsTr("Andere Programme")
                        property bool an: Dateiwahl.portalAn()
                        property bool kdeWartet: Dateiwahl.kdeWartet()
                        property string fehler: ""
                        readonly property bool da: Dateiwahl.portalDa()
                        property bool verwaltung: Dateiwahl.verwaltungAn()
                        property string verwaltungFehler: ""
                        property int taste: Dateiwahl.kuerzelStand()
                        property string tasteFehler: ""
                        Schalter {
                            name: qsTr("nexplorer als Dateiverwaltung")
                            hinweis: portalwahl.verwaltungFehler !== "" ? portalwahl.verwaltungFehler
                                   : qsTr("Ordner öffnen sich in nexplorer, auch „Im Ordner anzeigen“ aus Firefox und "
                                          + "anderen Programmen. Ausgeschaltet gilt wieder die Dateiverwaltung von "
                                          + "vorher; ohne Oberfläche mit „nexplorer --standard-an“ und "
                                          + "„--standard-aus“.")
                            an: portalwahl.verwaltung
                            onUmgeschaltet: wert => {
                                portalwahl.verwaltungFehler = Dateiwahl.verwaltungSetzen(wert)
                                portalwahl.verwaltung = Dateiwahl.verwaltungAn()
                            }
                        }
                        Schalter {
                            name: qsTr("Super+E öffnet nexplorer")
                            // Nur unter Plasma, dort führt kglobalaccel die Tasten
                            visible: portalwahl.taste >= 0
                            hinweis: portalwahl.tasteFehler !== "" ? portalwahl.tasteFehler
                                   : qsTr("Ausgeschaltet geht die Taste zurück an Dolphin, wenn es ihn gibt.")
                            an: portalwahl.taste === 1
                            onUmgeschaltet: wert => {
                                portalwahl.tasteFehler = Dateiwahl.kuerzelSetzen(wert)
                                portalwahl.taste = Dateiwahl.kuerzelStand()
                            }
                        }
                        Schalter {
                            name: qsTr("Öffnen und Speichern mit nexplorer")
                            enabled: portalwahl.da || portalwahl.an
                            hinweis: portalwahl.fehler !== "" ? portalwahl.fehler
                                   : !portalwahl.da && !portalwahl.an ? qsTr("Dafür fehlt nexplorer.portal; es kommt "
                                                                             + "mit dem Paket von nexplorer.")
                                   : (portalwahl.an && portalwahl.kdeWartet
                                      ? qsTr("Programme von KDE (Kate, KWrite …) folgen ab dem nächsten "
                                             + "Anmelden.") + " " : "")
                                     + qsTr("Programme wie Firefox, Chrome, Flatpaks, die mit GTK 4 und die von KDE "
                                            + "zeigen zum Öffnen und Speichern den Dialog von nexplorer. Reagiert er "
                                            + "nicht, kommt nach 5 Sekunden der des Desktops. Zurück geht es auch ohne "
                                            + "Oberfläche mit „nexplorer --portal-aus“.")
                            an: portalwahl.an
                            onUmgeschaltet: wert => {
                                portalwahl.fehler = Dateiwahl.portalSetzen(wert)
                                portalwahl.an = Dateiwahl.portalAn()
                                portalwahl.kdeWartet = Dateiwahl.kdeWartet()
                            }
                        }
                    }
                    Startordnerliste {}
                    Ordnerregelliste { seite: dialog.quelle.seite }
                }

                // ---- Ansicht ----
                Seitenspalte {
                    Kirigami.Heading {
                        level: 2
                        text: qsTr("Ansicht")
                    }
                    Gruppe {
                        Schalter {
                            name: qsTr("Ordner vor den Dateien")
                            an: dialog.einstellungen.ordnerZuerst
                            onUmgeschaltet: wert => dialog.einstellungen.ordnerZuerst = wert
                        }
                        Schalter {
                            name: qsTr("Versteckte Dateien zeigen")
                            kuerzel: "Strg+H"
                            an: dialog.einstellungen.versteckte
                            onUmgeschaltet: wert => dialog.einstellungen.versteckte = wert
                        }
                        Schalter {
                            name: qsTr("Vorschaubilder in der Symbolansicht")
                            an: dialog.einstellungen.vorschauen
                            onUmgeschaltet: wert => dialog.einstellungen.vorschauen = wert
                        }
                        Schalter {
                            name: qsTr("Vorschaubilder auch auf Netzlaufwerken")
                            hinweis: qsTr("nexplorer holt dort nur das kleine Bild, das Kameras und Telefone in ihre "
                                          + "Fotos legen, nicht das ganze Foto. Videos, PDFs und große Bilder ohne "
                                          + "kleines Bild behalten ihr Symbol. Die Vorschau rechts zeigt das Bild "
                                          + "der ausgewählten Datei auch ohne diesen Schalter.")
                            enabled: dialog.einstellungen.vorschauen
                            an: dialog.einstellungen.vorschauenNetz
                            onUmgeschaltet: wert => dialog.einstellungen.vorschauenNetz = wert
                        }
                        Schalter {
                            name: qsTr("Zeilen abwechselnd einfärben")
                            hinweis: qsTr("In den Details jede zweite Zeile leicht abgesetzt, in den Farben des "
                                          + "Farbschemas.")
                            an: dialog.einstellungen.streifen
                            onUmgeschaltet: wert => dialog.einstellungen.streifen = wert
                        }
                    }
                    Gruppe {
                        titel: qsTr("Größe von Ordnern")
                        Angabe {
                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.topMargin: Kirigami.Units.smallSpacing
                                Layout.bottomMargin: Kirigami.Units.smallSpacing
                                spacing: 2
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    text: qsTr("In der Spalte „Größe“")
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    text: qsTr("Gezählt wird nur, was gerade zu sehen ist, im Hintergrund. "
                                               + "Netzlaufwerke bleiben ungezählt (–), weil schon ein Blick hinein "
                                               + "hängen kann.")
                                    wrapMode: Text.Wrap
                                    font: Kirigami.Theme.smallFont
                                    opacity: 0.7
                                }
                            }
                            QQC2.ComboBox {
                                Layout.alignment: Qt.AlignVCenter
                                model: [qsTr("Anzahl der Elemente"), qsTr("Gesamtgröße"), qsTr("Nichts zeigen")]
                                currentIndex: dialog.einstellungen.ordnergroesse
                                onActivated: i => dialog.einstellungen.ordnergroesse = i
                                Accessible.name: qsTr("Größe von Ordnern")
                            }
                        }
                    }
                    Gruppe {
                        titel: qsTr("Ansicht je Ordner")
                        Schalter {
                            name: qsTr("Ansicht für jeden Ordner merken")
                            hinweis: qsTr("Symbole, Details oder Baum, Spalten und Sortierung gelten für den Ordner, "
                                          + "in dem man sie ändert. Aus: eine Ansicht für alle.")
                            an: dialog.einstellungen.ansichtJeOrdner
                            onUmgeschaltet: wert => dialog.einstellungen.ansichtJeOrdner = wert
                        }
                    }
                }

                // ---- Seitenleiste ----
                Seitenspalte {
                    Kirigami.Heading {
                        level: 2
                        text: qsTr("Seitenleiste")
                    }
                    Gruppe {
                        Schalter {
                            name: qsTr("Seitenleiste zeigen")
                            kuerzel: "F9"
                            an: dialog.einstellungen.seitenleiste
                            onUmgeschaltet: wert => dialog.einstellungen.seitenleiste = wert
                        }
                    }
                    // Wie im Finder: was unter „Favoriten“ steht; die Reihenfolge ändert man durch Ziehen in der Leiste
                    Gruppe {
                        titel: qsTr("Favoriten")
                        Repeater {
                            model: { Favoriten.stand; return JSON.parse(Favoriten.alle()) }
                            delegate: Schalter {
                                required property var modelData
                                name: modelData.name
                                an: modelData.an
                                // Eigene Ordner verschwinden ganz (wieder hineinziehen bringt sie zurück), Standardorte
                                // nur aus
                                onUmgeschaltet: wert => modelData.eigen && !wert ? Favoriten.entfernen(modelData.pfad)
                                                                                 : Favoriten.zeigen(modelData.pfad, wert)
                            }
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: qsTr("Ordner zieht man in die Favoriten oder wählt im Rechtsklickmenü „Zu den "
                                       + "Favoriten“; die Reihenfolge ändert man durch Ziehen. Eigene Ordner "
                                       + "verschwinden ausgeschaltet ganz.")
                            wrapMode: Text.Wrap
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                        }
                        QQC2.Button {
                            text: qsTr("Zurücksetzen")
                            icon.source: "image://symbol/undo-2"
                            flat: true
                            onClicked: Favoriten.zuruecksetzen()
                        }
                    }
                    Gruppe {
                        titel: qsTr("Bereiche", "Seitenleiste")
                        Repeater {
                            model: ["Zuletzt verwendet", "Cloud", "Geräte", "Wechselmedien", "Netzwerk", "Suchen", "Schlagworte", "Ablage", "nextrans"]
                            delegate: Schalter {
                                required property string modelData
                                name: dialog.bereichsnamen.anzeige(modelData)
                                an: dialog.einstellungen.ausgeblendet.indexOf(modelData) < 0
                                onUmgeschaltet: wert => {
                                    const aus = dialog.einstellungen.ausgeblendet.filter(n => n !== modelData)
                                    if (!wert)
                                        aus.push(modelData)
                                    dialog.einstellungen.ausgeblendet = aus
                                }
                            }
                        }
                    }
                    Gruppe {
                        id: versteckteGeraete
                        readonly property int versteckt: dialog.einstellungen.ausgeblendet.filter(a => a.startsWith("geraet:")).length
                        visible: versteckt > 0
                        titel: qsTr("Ausgeblendete Geräte")
                        Angabe {
                            QQC2.Label {
                                Layout.fillWidth: true
                                text: qsTr("Ein Gerät ist ausgeblendet.|%Ln Geräte sind ausgeblendet.", "",
                                           versteckteGeraete.versteckt)
                            }
                            QQC2.Button {
                                text: qsTr("Wieder zeigen")
                                flat: true
                                onClicked: dialog.einstellungen.ausgeblendet =
                                    dialog.einstellungen.ausgeblendet.filter(a => !a.startsWith("geraet:"))
                            }
                        }
                    }
                }

                // ---- Suche ----
                Seitenspalte {
                    id: suchseite
                    // Stand der Texterkennung (nex-core inhalt.rs), alle zwei Sekunden gefragt, solange die Seite offen ist
                    property var stand: ({})
                    readonly property var ordner: dialog.einstellungen.texterkennung || []
                    function auffrischen() {
                        stand = JSON.parse(Suchen.inhaltStand())
                    }
                    Timer {
                        interval: 2000
                        repeat: true
                        triggeredOnStart: true
                        running: dialog.visible && seiten.currentIndex === 3
                        onTriggered: suchseite.auffrischen()
                    }
                    QD.FolderDialog {
                        id: ocrWahl
                        title: qsTr("Ordner für die Texterkennung")
                        currentFolder: "file://" + dialog.quelle.seite.modell.heim
                        onAccepted: {
                            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
                            if (p && suchseite.ordner.indexOf(p) < 0)
                                dialog.einstellungen.texterkennung = suchseite.ordner.concat([p])
                        }
                    }

                    Kirigami.Heading {
                        level: 2
                        text: qsTr("Suche")
                    }
                    Gruppe {
                        titel: qsTr("Im Inhalt suchen")
                        Schalter {
                            name: qsTr("„Name / Inhalt“ über den Treffern anbieten")
                            hinweis: qsTr("Sucht die Wörter im Text von Textdateien, PDFs und Office-Dokumenten statt "
                                          + "im Namen. Als Regel „Inhalt enthält“ auch in intelligenten Ordnern. "
                                          + "Netzlaufwerke werden nie gelesen.")
                            an: dialog.einstellungen.inhaltssuche
                            onUmgeschaltet: wert => dialog.einstellungen.inhaltssuche = wert
                        }
                        Angabe {
                            beschriftung: qsTr("PDFs")
                            text: suchseite.stand.pdf === false
                                  ? qsTr("Werden nicht gelesen: pdftotext fehlt (Paket poppler).")
                                  : qsTr("Werden gelesen (pdftotext)")
                        }
                    }
                    Gruppe {
                        titel: qsTr("Texterkennung in Bildern und Scans")
                        Angabe {
                            visible: suchseite.ordner.length === 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                text: qsTr("Noch kein Ordner. Bilder und gescannte PDFs in den Ordnern hier werden im "
                                           + "Hintergrund gelesen, dann findet „Inhalt“ auch ihren Text.")
                                wrapMode: Text.Wrap
                                opacity: 0.7
                            }
                        }
                        Repeater {
                            model: suchseite.ordner
                            delegate: Angabe {
                                id: ocrOrdner
                                required property string modelData
                                Symbol {
                                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                                    Layout.preferredHeight: Layout.preferredWidth
                                    source: "image://symbol/folder"
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideMiddle
                                    textFormat: Text.PlainText
                                    text: {
                                        const heim = dialog.quelle.seite.modell.heim
                                        return ocrOrdner.modelData.startsWith(heim + "/") ? "~" + ocrOrdner.modelData.slice(heim.length)
                                                                                         : ocrOrdner.modelData
                                    }
                                }
                                Symbolknopf {
                                    icon.source: "image://symbol/minus"
                                    beschriftung: qsTr("Ordner entfernen")
                                    onClicked: dialog.einstellungen.texterkennung = suchseite.ordner.filter(o => o !== ocrOrdner.modelData)
                                }
                            }
                        }
                        Angabe {
                            Symbolknopf {
                                mitText: true
                                enabled: suchseite.stand.ocr !== false
                                icon.source: "image://symbol/folder-plus"
                                beschriftung: qsTr("Ordner hinzufügen …")
                                onClicked: ocrWahl.open()
                            }
                            Item { Layout.fillWidth: true }
                        }
                        Angabe {
                            visible: suchseite.ordner.length > 0 || suchseite.stand.ocr === false
                            beschriftung: qsTr("Stand", "Texterkennung")
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: Kirigami.Units.smallSpacing
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: {
                                        const s = suchseite.stand
                                        if (s.ocr === false)
                                            return qsTr("Texterkennung fehlt: tesseract ist nicht installiert (Pakete "
                                                        + "tesseract und tesseract-data-deu).")
                                        if (!s.gesamt)
                                            return s.laeuft ? qsTr("Ordner werden durchgesehen …")
                                                            : qsTr("Nichts zu erkennen.")
                                        if (s.fehlgeschlagen)
                                            return qsTr("%1 von %2 erkannt, %3 nicht lesbar").arg(s.erledigt)
                                                .arg(s.gesamt).arg(s.fehlgeschlagen)
                                        return qsTr("%1 von %2 erkannt").arg(s.erledigt).arg(s.gesamt)
                                    }
                                }
                                QQC2.ProgressBar {
                                    Layout.fillWidth: true
                                    visible: (suchseite.stand.gesamt || 0) > 0
                                    from: 0
                                    to: suchseite.stand.gesamt || 1
                                    value: suchseite.stand.erledigt || 0
                                }
                                QQC2.Label {
                                    Layout.fillWidth: true
                                    visible: (suchseite.stand.aktuell || "") !== ""
                                    elide: Text.ElideMiddle
                                    textFormat: Text.PlainText
                                    text: qsTr("Gerade: %1").arg((suchseite.stand.aktuell || "").split("/").pop())
                                    font: Kirigami.Theme.smallFont
                                    opacity: 0.7
                                }
                            }
                        }
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: suchseite.stand.sprachen
                              ? qsTr("Die Erkennung läuft im Hintergrund mit niedrigster Priorität, eine Datei nach "
                                     + "der anderen (Sprachen: %1). Erkannte Texte liegen in "
                                     + "~/.cache/nexplorer/inhalt; Netzlaufwerke werden "
                                     + "ausgelassen.").arg(suchseite.stand.sprachen)
                              : qsTr("Die Erkennung läuft im Hintergrund mit niedrigster Priorität, eine Datei nach "
                                     + "der anderen. Erkannte Texte liegen in ~/.cache/nexplorer/inhalt; Netzlaufwerke "
                                     + "werden ausgelassen.")
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                    }
                }

                // ---- Verbindungen ----
                Seitenspalte {
                    id: verbindungen
                    property string fehler: ""
                    // Wartet auf den Browser oder prüft einen Schlüssel
                    property bool wartet: false
                    property bool mitSchluessel: false
                    property bool npWartet: false
                    property string npFehler: ""
                    Kirigami.Heading {
                        level: 2
                        text: qsTr("Verbindungen")
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        opacity: 0.7
                        text: qsTr("Eigene Dienste, an die nexplorer über Rechtsklick › Teilen etwas schicken kann. "
                                   + "Die Schubladen von nextrans stehen dazu in der Seitenleiste.")
                    }
                    // Kopf mit dem Zeichen der App
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.largeSpacing
                        Image {
                            source: "qrc:/symbole/nextrans.svg"
                            sourceSize.width: Kirigami.Units.iconSizes.large
                            sourceSize.height: Kirigami.Units.iconSizes.large
                            Layout.preferredWidth: Kirigami.Units.iconSizes.large
                            Layout.preferredHeight: Kirigami.Units.iconSizes.large
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label {
                                text: "nextrans"
                                font.weight: Font.DemiBold
                                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.15
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                wrapMode: Text.Wrap
                                opacity: 0.7
                                text: Nextrans.verbunden ? qsTr("Verbunden")
                                                         : qsTr("Dateien in Schubladen auf Zeit legen und weitergeben")
                            }
                        }
                    }
                    Gruppe {
                        Angabe {
                            visible: Nextrans.verbunden
                            beschriftung: qsTr("Konto")
                            text: Nextrans.konto || "–"
                        }
                        Angabe {
                            visible: Nextrans.verbunden
                            beschriftung: qsTr("Server")
                            text: Nextrans.adresse.replace(/^https?:\/\//, "")
                        }
                        Angabe {
                            visible: !Nextrans.verbunden
                            beschriftung: qsTr("Adresse")
                            QQC2.TextField {
                                id: ntAdresse
                                Layout.fillWidth: true
                                placeholderText: "nextrans.example.org"
                                text: Nextrans.adresse
                                enabled: !verbindungen.wartet
                                onAccepted: ntVerbinden.clicked()
                            }
                        }
                        Angabe {
                            visible: !Nextrans.verbunden && verbindungen.mitSchluessel
                            beschriftung: qsTr("API-Schlüssel")
                            Kirigami.PasswordField {
                                id: ntSchluessel
                                Layout.fillWidth: true
                                placeholderText: "ntr_…"
                                enabled: !verbindungen.wartet
                                onAccepted: ntVerbinden.clicked()
                            }
                        }
                        Angabe {
                            Symbolknopf {
                                visible: !Nextrans.verbunden && !verbindungen.wartet
                                mitText: true
                                icon.source: "image://symbol/" + (verbindungen.mitSchluessel ? "globe" : "key-round")
                                beschriftung: verbindungen.mitSchluessel ? qsTr("Im Browser anmelden")
                                                                         : qsTr("Mit API-Schlüssel")
                                onClicked: {
                                    verbindungen.mitSchluessel = !verbindungen.mitSchluessel
                                    verbindungen.fehler = ""
                                }
                            }
                            Item { Layout.fillWidth: true }
                            Symbolknopf {
                                visible: verbindungen.wartet && !verbindungen.mitSchluessel
                                mitText: true
                                icon.source: "image://symbol/x"
                                beschriftung: qsTr("Abbrechen")
                                onClicked: verbindungen.wartet = false
                            }
                            Symbolknopf {
                                id: ntVerbinden
                                visible: !Nextrans.verbunden
                                mitText: true
                                icon.source: "image://symbol/plug"
                                beschriftung: !verbindungen.wartet ? qsTr("Verbinden")
                                              : verbindungen.mitSchluessel ? qsTr("Prüft …")
                                                                           : qsTr("Wartet auf den Browser …")
                                enabled: !verbindungen.wartet && ntAdresse.text.trim() !== ""
                                         && (!verbindungen.mitSchluessel || ntSchluessel.text.trim() !== "")
                                onClicked: {
                                    verbindungen.fehler = ""
                                    verbindungen.wartet = true
                                    if (verbindungen.mitSchluessel)
                                        Nextrans.verbinden(ntAdresse.text, ntSchluessel.text)
                                    else
                                        Nextrans.anmelden(ntAdresse.text)
                                }
                            }
                            Symbolknopf {
                                visible: Nextrans.verbunden
                                mitText: true
                                icon.source: "image://symbol/unplug"
                                beschriftung: qsTr("Trennen")
                                onClicked: {
                                    ntSchluessel.text = ""
                                    verbindungen.mitSchluessel = false
                                    Nextrans.trennen()
                                }
                            }
                        }
                    }
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        visible: /^\s*http:\/\//i.test(Nextrans.verbunden ? Nextrans.adresse : ntAdresse.text)
                        type: Kirigami.MessageType.Warning
                        text: qsTr("Ohne Verschlüsselung (http://): Schlüssel und Dateien kann jeder im selben Netz "
                                   + "mitlesen. Nimm das nur im eigenen Netz, sonst https://.")
                    }
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        visible: verbindungen.fehler !== ""
                        type: Kirigami.MessageType.Error
                        text: verbindungen.fehler
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                        text: Nextrans.verbunden
                              ? qsTr("Im Teilen-Menü steht jetzt „In nextrans-Schublade legen …“. Nach der Anmeldung "
                                     + "im Browser steht nexplorer in nextrans unter deinen Geräten; „Trennen“ meldet "
                                     + "es dort ab.")
                              : verbindungen.mitSchluessel
                              ? qsTr("Den Schlüssel legst du in nextrans unter Mein Konto › Verbindungen › "
                                     + "API-Schlüssel an, mit „Lesen und hochladen“ oder „Lesen und schreiben“ (dann "
                                     + "auch für neue Schubladen).")
                              : verbindungen.wartet
                              ? qsTr("Melde dich im Browser bei nextrans an und klick dort auf „Verbinden“. Fragt der "
                                     + "Browser, ob er nexplorer öffnen darf, erlaube es.")
                              : qsTr("„Verbinden“ öffnet nextrans im Browser. Dort meldest du dich an und bestätigst; "
                                     + "nexplorer bekommt dann einen eigenen Schlüssel und merkt ihn sich im "
                                     + "Schlüsselbund des Systems.")
                    }
                    // ---- nexpaper ----
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.largeSpacing
                        spacing: Kirigami.Units.largeSpacing
                        Image {
                            source: "qrc:/symbole/nexpaper.svg"
                            sourceSize.width: Kirigami.Units.iconSizes.large
                            sourceSize.height: Kirigami.Units.iconSizes.large
                            Layout.preferredWidth: Kirigami.Units.iconSizes.large
                            Layout.preferredHeight: Kirigami.Units.iconSizes.large
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label {
                                text: "nexpaper"
                                font.weight: Font.DemiBold
                                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.15
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                wrapMode: Text.Wrap
                                opacity: 0.7
                                text: Nexpaper.verbunden ? qsTr("Verbunden")
                                                         : qsTr("Rechnungen und Briefe in den Eingang schicken")
                            }
                        }
                    }
                    Gruppe {
                        Angabe {
                            visible: Nexpaper.verbunden
                            beschriftung: qsTr("Konto")
                            text: Nexpaper.konto || "–"
                        }
                        Angabe {
                            visible: Nexpaper.verbunden
                            beschriftung: qsTr("Server")
                            text: Nexpaper.adresse.replace(/^https?:\/\//, "")
                        }
                        Angabe {
                            visible: Nexpaper.verbunden
                            beschriftung: qsTr("Tresor")
                            QQC2.ComboBox {
                                id: npTresor
                                Layout.fillWidth: true
                                property var liste: []
                                textRole: "name"
                                valueRole: "id"
                                model: [{ id: 0, name: qsTr("Mein eigener") }].concat(liste)
                                enabled: liste.length > 0
                                // Der Eintrag folgt der Wahl, auch wenn die Liste erst nachkommt
                                currentIndex: Math.max(0, model.findIndex(t => t.id === Nexpaper.tresor))
                                onActivated: {
                                    Nexpaper.tresorWaehlen(currentValue)
                                    currentIndex = Qt.binding(() => Math.max(0, model.findIndex(t => t.id === Nexpaper.tresor)))
                                }
                                Component.onCompleted: if (Nexpaper.verbunden) Nexpaper.tresoreLaden()
                            }
                        }
                        Angabe {
                            visible: !Nexpaper.verbunden
                            beschriftung: qsTr("Adresse")
                            QQC2.TextField {
                                id: npAdresse
                                Layout.fillWidth: true
                                placeholderText: "nexpaper.example.org"
                                text: Nexpaper.adresse
                                enabled: !verbindungen.npWartet
                                onAccepted: npVerbinden.clicked()
                            }
                        }
                        Angabe {
                            Item { Layout.fillWidth: true }
                            Symbolknopf {
                                visible: verbindungen.npWartet
                                mitText: true
                                icon.source: "image://symbol/x"
                                beschriftung: qsTr("Abbrechen")
                                onClicked: verbindungen.npWartet = false
                            }
                            Symbolknopf {
                                id: npVerbinden
                                visible: !Nexpaper.verbunden
                                mitText: true
                                icon.source: "image://symbol/plug"
                                beschriftung: verbindungen.npWartet ? qsTr("Wartet auf den Browser …")
                                                                    : qsTr("Verbinden")
                                enabled: !verbindungen.npWartet && npAdresse.text.trim() !== ""
                                onClicked: {
                                    verbindungen.npFehler = ""
                                    verbindungen.npWartet = true
                                    Nexpaper.anmelden(npAdresse.text)
                                }
                            }
                            Symbolknopf {
                                visible: Nexpaper.verbunden
                                mitText: true
                                icon.source: "image://symbol/unplug"
                                beschriftung: qsTr("Trennen")
                                onClicked: Nexpaper.trennen()
                            }
                        }
                    }
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        visible: /^\s*http:\/\//i.test(Nexpaper.verbunden ? Nexpaper.adresse : npAdresse.text)
                        type: Kirigami.MessageType.Warning
                        text: qsTr("Ohne Verschlüsselung (http://): Schlüssel und Dateien kann jeder im selben Netz "
                                   + "mitlesen. Nimm das nur im eigenen Netz, sonst https://.")
                    }
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        visible: verbindungen.npFehler !== ""
                        type: Kirigami.MessageType.Error
                        text: verbindungen.npFehler
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                        text: Nexpaper.verbunden
                              ? qsTr("Rechtsklick auf eine Datei › Teilen › „In den Eingang von nexpaper“ schickt "
                                     + "PDFs, Bilder und E-Rechnungen (XML) in den gewählten Tresor. Die Datei bleibt "
                                     + "hier liegen.")
                              : qsTr("„Verbinden“ öffnet nexpaper im Browser, wie bei nextrans.")
                    }
                    Connections {
                        target: Nexpaper
                        function onVerbindung(fehler) {
                            verbindungen.npWartet = false
                            verbindungen.npFehler = fehler
                            if (!fehler)
                                Nexpaper.tresoreLaden()
                        }
                        function onTresore(liste) {
                            npTresor.liste = JSON.parse(liste)
                        }
                    }
                    Connections {
                        target: Nextrans
                        function onVerbindung(fehler) {
                            verbindungen.wartet = false
                            verbindungen.fehler = fehler
                            if (!fehler) {
                                ntSchluessel.text = ""
                                verbindungen.mitSchluessel = false
                            }
                        }
                    }
                }
            }
        }
    }

    // Eine Seite der Einstellungen: untereinander, mit Rand
    component Seitenspalte: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing * 1.5
    }

    // Eine Zeile mit Schalter rechts, wie in den nex-Apps; darunter auf Wunsch ein kleiner Hinweis
    component Schalter: Angabe {
        id: zeile
        property string name: ""
        property string kuerzel: ""
        property string hinweis: ""
        property bool an: false
        signal umgeschaltet(bool wert)
        ColumnLayout {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: 2
            RowLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    Layout.fillWidth: true
                    text: zeile.name
                    wrapMode: Text.Wrap
                }
                QQC2.Label {
                    visible: zeile.kuerzel !== ""
                    text: qsTr(zeile.kuerzel)
                    opacity: 0.7
                    font: Kirigami.Theme.smallFont
                }
            }
            QQC2.Label {
                visible: zeile.hinweis !== ""
                Layout.fillWidth: true
                text: zeile.hinweis
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                opacity: 0.7
            }
        }
        QQC2.Switch {
            Layout.alignment: Qt.AlignVCenter
            checked: zeile.an
            onToggled: {
                zeile.umgeschaltet(checked)
                checked = Qt.binding(() => zeile.an)
            }
            Accessible.name: zeile.name
        }
    }
}
