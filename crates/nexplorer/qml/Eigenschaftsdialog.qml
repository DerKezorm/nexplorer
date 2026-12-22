// Eigenschaften wie in Dolphin, in drei Reitern: Allgemein (Name, Art, Programm, Größe, Zeiten, Laufwerk),
// Berechtigungen (Rechte je Besitzer, Gruppe und Andere, auf Wunsch für alles darin), Details (EXIF, Musik, Video,
// Bewertung und Kommentar wie in Dolphin) und Prüfsummen (MD5 bis SHA-512, mit Vergleich gegen eine eingefügte).
// Änderungen gelten mit „OK“ und lassen sich mit Strg+Z zurücknehmen.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    // Das Ordnermodell des Fensters: Umbenennen und Rechte laufen über seine Aufträge
    required property var modell
    // Kürzt Pfade unter ~ ab
    property var kurzerOrt: o => o
    // Öffnet die Wahl von Symbol und Farbe für Ordner (aus der Dateiliste); null: gibt es nicht
    property var symbolWaehlen: null
    // Ob die Wahl gerade offen ist: kommt das Fenster danach wieder nach vorn, zeigt es das neue Symbol
    property bool symbolOffen: false
    onActiveChanged: if (active && symbolOffen) {
        symbolOffen = false
        eigenschaften.auffrischen()
    }

    title: eigenschaften.anzahl === 1 ? qsTr("Eigenschaften von „%1“").arg(eigenschaften.titel) : qsTr("Eigenschaften")
    preferredWidth: Kirigami.Units.gridUnit * 32
    // Wie in Dolphin: Eigenschaften halten das Hauptfenster nicht auf
    modality: Qt.NonModal
    padding: Kirigami.Units.largeSpacing
    standardButtons: Kirigami.Dialog.NoButton

    // Ein Foto aus mehreren Dateien (RAW und JPEG): Gezeigt wird eine, was man hier ändert, gilt für alle. Sonst leer.
    property var fotodateien: []
    readonly property var betroffen: fotodateien.length > 0 ? fotodateien : eigenschaften.pfade

    function zeigen(pfade, alle) {
        fotodateien = pfade.length === 1 && alle && alle.length > 1 ? alle : []
        reiter.currentIndex = 0
        eigenschaften.zeigen(pfade)
        name.text = eigenschaften.titel
        rechte.laden()
        // Bewertung und Kommentar (Details), Prüfsummen: nur für einen Eintrag
        const p = pfade.length === 1 ? pfade[0] : ""
        bewertung = bewertungAlt = p ? Metadaten.bewertung(p) : 0
        kommentarAlt = p ? Metadaten.kommentar(p) : ""
        kommentar.text = kommentarAlt
        metaFehler = ""
        pruefsummen.fuer(p)
        erwartet.text = ""
        open()
    }

    onClosed: {
        eigenschaften.abbrechen()
        pruefsummen.abbrechen()
    }

    property int bewertung: 0
    property int bewertungAlt: 0
    property string kommentarAlt: ""
    property string metaFehler: ""

    function zeit(ms) {
        return ms > 0 ? new Date(ms).toLocaleString(Qt.locale(), Locale.ShortFormat) : ""
    }

    function groesse(b) {
        const genau = Number(b).toLocaleString(Qt.locale(), "f", 0)
        return b >= 1024 ? qsTr("%1 (%2 Bytes)").arg(Qt.locale().formattedDataSize(b, 1)).arg(genau)
                         : qsTr("%1 Bytes").arg(genau)
    }

    readonly property bool einzeln: eigenschaften.anzahl === 1
    readonly property bool umbenennbar: einzeln && eigenschaften.darfAendern && !modell.papierkorb
    readonly property string namensFehler: umbenennbar && name.text !== eigenschaften.titel ? modell.namePruefen(name.text) : ""
    readonly property var laufwerk: eigenschaften.laufwerk ? JSON.parse(eigenschaften.laufwerk) : null
    readonly property var details: eigenschaften.details ? JSON.parse(eigenschaften.details) : []

    // Name und Rechte übernehmen
    function anwenden() {
        if (namensFehler)
            return
        const w = rechte.wunsch()
        if (w)
            modell.rechteSetzen(betroffen, JSON.stringify(w))
        // Bewertung und Kommentar vor dem Umbenennen, solange der Pfad noch stimmt
        if (einzeln) {
            let f = ""
            for (const p of betroffen) {
                if (!f && bewertung !== bewertungAlt)
                    f = Metadaten.bewertungSetzen(p, bewertung)
                if (!f && kommentar.text.trim() !== kommentarAlt.trim())
                    f = Metadaten.kommentarSetzen(p, kommentar.text)
            }
            if (f) {
                metaFehler = f
                reiter.currentIndex = 2
                return
            }
        }
        if (umbenennbar && name.text.trim() !== eigenschaften.titel && name.text.trim() !== "")
            modell.umbenennen(eigenschaften.pfade[0], name.text.trim())
        close()
    }

    Pruefsummen {
        id: pruefsummen
    }
    readonly property var summen: JSON.parse(pruefsummen.summen || "{}")
    readonly property var laufend: JSON.parse(pruefsummen.laufend || "[]")
    // Eine eingefügte Summe: welche Art, und stimmt sie?
    readonly property string erwarteteArt: pruefsummen.artVon(erwartet.text)
    readonly property string vergleich: !erwartet.text.trim() ? ""
        : !erwarteteArt ? "keine"
        : summen[erwarteteArt] === undefined ? "laeuft"
        : summen[erwarteteArt] === erwartet.text.trim().toLowerCase() ? "gleich" : "anders"
    onErwarteteArtChanged: if (erwarteteArt) pruefsummen.berechnen(erwarteteArt)

    Eigenschaften {
        id: eigenschaften
        onModusZahlChanged: rechte.laden()
        onGidChanged: rechte.laden()
        onTitelChanged: name.text = titel
    }

    // „Öffnen mit … Ändern“: nur den Standard setzen, nichts öffnen
    Programmwahl {
        id: programmwahl
        transientParent: dialog
        nurStandard: true
        onStandardGesetzt: eigenschaften.auffrischen()
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing * 1.5

        // Kopf: Symbol, Name (zum Umbenennen), darunter Art und Ort
        RowLayout {
            spacing: Kirigami.Units.largeSpacing * 1.5
            // Bei Ordnern lässt sich das Symbol hier ändern (Farbe, Lucide-Symbol), wie über das Rechtsklickmenü
            QQC2.AbstractButton {
                id: symbolKnopf
                readonly property bool aenderbar: eigenschaften.istOrdner && dialog.symbolWaehlen !== null
                                                  && eigenschaften.darfAendern && !dialog.modell.papierkorb
                enabled: aenderbar
                hoverEnabled: true
                implicitWidth: Kirigami.Units.iconSizes.large + 2 * Kirigami.Units.smallSpacing
                implicitHeight: implicitWidth
                Accessible.name: qsTr("Symbol ändern")
                QQC2.ToolTip.visible: hovered && aenderbar
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                QQC2.ToolTip.text: qsTr("Symbol und Farbe ändern …")
                onClicked: {
                    dialog.symbolOffen = true
                    dialog.symbolWaehlen(eigenschaften.pfade, dialog)
                }
                background: Rectangle {
                    radius: Kirigami.Units.cornerRadius * 2
                    color: Qt.alpha(Kirigami.Theme.textColor, symbolKnopf.down ? 0.12 : symbolKnopf.hovered && symbolKnopf.aenderbar ? 0.07 : 0)
                }
                contentItem: Item {
                    Symbol {
                        anchors.centerIn: parent
                        // Ein eigenes Ordnerbild (aus .directory) hat Vorrang
                        source: {
                            eigenschaften.symbol
                            const eigen = eigenschaften.istOrdner && dialog.einzeln && eigenschaften.pfade.length > 0
                                ? dialog.modell.ordnersymbolVon(eigenschaften.pfade[0]) : ""
                            return eigen ? (eigen.startsWith("/") ? "file://" + eigen : eigen) : eigenschaften.symbol
                        }
                        fallback: eigenschaften.ersatz || "unknown"
                        width: Kirigami.Units.iconSizes.large
                        height: width
                    }
                    // Kleiner Stift unten rechts, solange man darüber ist
                    Rectangle {
                        visible: symbolKnopf.aenderbar && symbolKnopf.hovered
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        width: Kirigami.Units.iconSizes.small + 6
                        height: width
                        radius: width / 2
                        color: Kirigami.Theme.highlightColor
                        Symbol {
                            anchors.centerIn: parent
                            source: "image://symbol/pencil/ffffff"
                            width: Kirigami.Units.iconSizes.small - 2
                            height: width
                        }
                    }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                // Ein einzelner Eintrag lässt sich hier umbenennen
                QQC2.TextField {
                    id: name
                    Layout.fillWidth: true
                    visible: dialog.umbenennbar
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.2
                    onAccepted: dialog.anwenden()
                }
                QQC2.Label {
                    visible: dialog.namensFehler.length > 0
                    textFormat: Text.PlainText
                    text: dialog.namensFehler
                    color: Kirigami.Theme.negativeTextColor
                }
                Kirigami.Heading {
                    Layout.fillWidth: true
                    visible: !dialog.umbenennbar
                    level: 2
                    textFormat: Text.PlainText
                    text: eigenschaften.titel
                    wrapMode: Text.Wrap
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    text: [eigenschaften.typname, dialog.einzeln ? dialog.kurzerOrt(eigenschaften.ort) : ""].filter(t => t).join(" · ")
                    opacity: 0.7
                    elide: Text.ElideMiddle
                }
            }
        }

        Segmente {
            id: reiter
            namen: [qsTr("Allgemein"), qsTr("Berechtigungen"),
                    dialog.einzeln || dialog.details.length > 0 ? qsTr("Details") : "",
                    dialog.einzeln && !eigenschaften.istOrdner ? qsTr("Prüfsummen") : ""]
        }

        StackLayout {
            Layout.fillWidth: true
            // Der längste Reiter gibt die Höhe vor, damit das Fenster beim Wechseln nicht springt
            Layout.minimumHeight: allgemein.implicitHeight
            currentIndex: reiter.currentIndex

            // ---- Allgemein ----
            ColumnLayout {
                id: allgemein
                spacing: Kirigami.Units.largeSpacing

                Gruppe {
                    titel: qsTr("Ein Foto, 1 Datei|Ein Foto, %Ln Dateien", "", dialog.fotodateien.length)
                    visible: dialog.fotodateien.length > 0
                    Angabe {
                        beschriftung: qsTr("Dateien")
                        text: dialog.fotodateien.map(p => p.split("/").pop()).join("\n")
                        umbruch: Text.WrapAnywhere
                    }
                    Angabe {
                        beschriftung: qsTr("Zusammen")
                        text: dialog.fotodateien.length > 0 ? dialog.groesse(dialog.modell.groesseVon(dialog.fotodateien)) : ""
                    }
                    Angabe {
                        beschriftung: qsTr("Ändern", "Eigenschaften")
                        text: qsTr("Name, Berechtigungen, Bewertung und Kommentar gelten für alle Dateien des Fotos.")
                    }
                }

                Gruppe {
                    Angabe {
                        id: art
                        beschriftung: qsTr("Art")
                        text: eigenschaften.typname + (eigenschaften.mime ? " (" + eigenschaften.mime + ")" : "")
                    }
                    Angabe {
                        id: mitWas
                        beschriftung: qsTr("Öffnen mit")
                        visible: dialog.einzeln && eigenschaften.mime.length > 0
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: eigenschaften.programm || qsTr("kein Programm")
                            opacity: eigenschaften.programm ? 1 : 0.7
                            elide: Text.ElideRight
                        }
                        QQC2.Button {
                            text: qsTr("Ändern …")
                            flat: true
                            onClicked: programmwahl.zeigen(eigenschaften.pfade, [{ mime: eigenschaften.mime, typ: eigenschaften.typname }])
                        }
                    }
                    Angabe {
                        id: ortZeile
                        beschriftung: qsTr("Ort")
                        text: dialog.kurzerOrt(eigenschaften.ort)
                        umbruch: Text.WrapAnywhere
                    }
                    Angabe {
                        id: zielZeile
                        beschriftung: qsTr("Verweist auf")
                        text: eigenschaften.ziel
                        umbruch: Text.WrapAnywhere
                    }
                }

                Gruppe {
                    titel: qsTr("Größe")
                    Angabe {
                        beschriftung: qsTr("Größe")
                        text: dialog.groesse(eigenschaften.groesse)
                    }
                    Angabe {
                        beschriftung: qsTr("Belegt", "Eigenschaften")
                        text: dialog.groesse(eigenschaften.belegt)
                    }
                    Angabe {
                        beschriftung: qsTr("Inhalt", "Eigenschaften")
                        visible: eigenschaften.istOrdner || eigenschaften.anzahl > 1
                        QQC2.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            text: {
                                const d = eigenschaften.dateien, o = eigenschaften.ordner, u = eigenschaften.unlesbar
                                let t = qsTr("1 Datei|%Ln Dateien", "", d) + ", " + qsTr("1 Ordner|%Ln Ordner", "", o)
                                if (u > 0)
                                    t += "\n" + qsTr("1 nicht lesbar|%Ln nicht lesbar", "", u)
                                if (eigenschaften.uebersprungen > 0)
                                    t += "\n" + qsTr("Ohne 1 eingehängten Bereich (Netz, System)|Ohne %Ln eingehängte "
                                                     + "Bereiche (Netz, System)", "", eigenschaften.uebersprungen)
                                return t
                            }
                        }
                        // Messen anhalten oder neu beginnen
                        QQC2.BusyIndicator {
                            running: eigenschaften.misst
                            visible: running
                            Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                            Layout.preferredWidth: Layout.preferredHeight
                            Layout.alignment: Qt.AlignTop
                        }
                        Symbolknopf {
                            Layout.alignment: Qt.AlignTop
                            icon.source: "image://symbol/" + (eigenschaften.misst ? "pause" : "refresh-cw")
                            beschriftung: eigenschaften.misst ? qsTr("Messen anhalten") : qsTr("Neu messen")
                            onClicked: eigenschaften.misst ? eigenschaften.abbrechen() : eigenschaften.auffrischen()
                        }
                    }
                }

                Gruppe {
                    titel: qsTr("Zeiten")
                    visible: dialog.einzeln
                    Angabe {
                        beschriftung: qsTr("Geändert")
                        text: dialog.zeit(eigenschaften.geaendert)
                    }
                    Angabe {
                        beschriftung: qsTr("Zuletzt geöffnet")
                        text: dialog.zeit(eigenschaften.zugriff)
                    }
                    Angabe {
                        beschriftung: qsTr("Erstellt")
                        text: dialog.zeit(eigenschaften.erstellt)
                    }
                }

                Gruppe {
                    titel: qsTr("Laufwerk")
                    visible: dialog.laufwerk !== null
                    Angabe {
                        beschriftung: qsTr("Frei")
                        visible: dialog.laufwerk !== null && dialog.laufwerk.gesamt > 0
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.topMargin: Kirigami.Units.smallSpacing
                            Layout.bottomMargin: Kirigami.Units.smallSpacing
                            spacing: Kirigami.Units.smallSpacing
                            QQC2.Label {
                                text: {
                                    const l = dialog.laufwerk
                                    if (!l || l.gesamt <= 0)
                                        return ""
                                    const belegt = Math.round(100 * (1 - l.frei / l.gesamt))
                                    return qsTr("%1 von %2 frei (%3 % belegt)")
                                        .arg(Qt.locale().formattedDataSize(l.frei, 1))
                                        .arg(Qt.locale().formattedDataSize(l.gesamt, 1)).arg(belegt)
                                }
                            }
                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: Math.round(Kirigami.Units.smallSpacing * 1.5)
                                radius: height / 2
                                color: Qt.alpha(Kirigami.Theme.textColor, 0.13)
                                Rectangle {
                                    readonly property real belegt: dialog.laufwerk && dialog.laufwerk.gesamt > 0
                                        ? 1 - dialog.laufwerk.frei / dialog.laufwerk.gesamt : 0
                                    width: Math.round(parent.width * Math.max(0, Math.min(1, belegt)))
                                    height: parent.height
                                    radius: parent.radius
                                    color: belegt > 0.9 ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.highlightColor
                                }
                            }
                        }
                    }
                    Angabe {
                        beschriftung: qsTr("Dateisystem")
                        text: dialog.laufwerk ? dialog.laufwerk.dateisystem : ""
                    }
                    Angabe {
                        beschriftung: qsTr("Eingehängt in")
                        text: dialog.laufwerk ? dialog.kurzerOrt(dialog.laufwerk.einhaengepunkt) : ""
                        umbruch: Text.WrapAnywhere
                    }
                    Angabe {
                        beschriftung: qsTr("Gerät")
                        text: dialog.laufwerk ? dialog.laufwerk.geraet : ""
                        umbruch: Text.WrapAnywhere
                    }
                }
            }

            // ---- Berechtigungen ----
            ColumnLayout {
                id: rechte
                spacing: Kirigami.Units.largeSpacing

                readonly property bool ordner: eigenschaften.istOrdner
                readonly property var arten: ordner
                    ? [qsTr("Kein Zugriff"), qsTr("Inhalt anzeigen"), qsTr("Inhalt anzeigen und ändern")]
                    : [qsTr("Kein Zugriff"), qsTr("Nur lesen"), qsTr("Lesen und schreiben")]
                readonly property var namen: ["keiner", "lesen", "schreiben"]
                // Was beim Öffnen galt, um nur Geändertes zu schreiben
                property var vorher: [-1, -1, -1]
                property bool xVorher: false
                property int gidVorher: -1
                property var gruppenListe: []

                // Zugriff einer Klasse aus ihren drei Bits
                function zugriff(bits) {
                    return (bits & 4) && (bits & 2) ? 2 : (bits & 4) ? 1 : 0
                }

                function laden() {
                    const m = eigenschaften.modusZahl
                    if (m < 0) {
                        vorher = [-1, -1, -1]
                        return
                    }
                    vorher = [zugriff(m >> 6), zugriff(m >> 3), zugriff(m)]
                    besitzerWahl.currentIndex = vorher[0]
                    gruppeWahl.currentIndex = vorher[1]
                    andereWahl.currentIndex = vorher[2]
                    xVorher = (m & 0o111) !== 0
                    ausfuehrbar.checked = xVorher
                    darin.checked = false
                    // Gruppen: die eigenen, dazu die jetzige, falls sie keine davon ist
                    const liste = JSON.parse(eigenschaften.gruppen || "[]")
                    gidVorher = eigenschaften.gid
                    if (gidVorher >= 0 && !liste.some(g => g.gid === gidVorher))
                        liste.unshift({ gid: gidVorher, name: eigenschaften.gruppe || String(gidVorher) })
                    gruppenListe = liste
                    gruppeName.currentIndex = liste.findIndex(g => g.gid === gidVorher)
                }

                // Was sich geändert hat, für Ordnermodell.rechteSetzen; null, wenn nichts
                function wunsch() {
                    if (vorher[0] < 0 || !eigenschaften.darfAendern)
                        return null
                    const wahl = [besitzerWahl.currentIndex, gruppeWahl.currentIndex, andereWahl.currentIndex]
                    // „Für alles darin“ überträgt alle drei, auch unveränderte
                    const w = {
                        besitzer: darin.checked || wahl[0] !== vorher[0] ? namen[wahl[0]] : null,
                        gruppe: darin.checked || wahl[1] !== vorher[1] ? namen[wahl[1]] : null,
                        andere: darin.checked || wahl[2] !== vorher[2] ? namen[wahl[2]] : null,
                        ausfuehrbar: !ordner && ausfuehrbar.checked !== xVorher ? ausfuehrbar.checked : null,
                        gid: gruppeName.currentIndex >= 0 && gruppenListe[gruppeName.currentIndex].gid !== gidVorher
                             ? gruppenListe[gruppeName.currentIndex].gid : null,
                        darin: darin.checked
                    }
                    const etwas = w.besitzer || w.gruppe || w.andere || w.ausfuehrbar !== null || w.gid !== null
                    return etwas ? w : null
                }

                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: !eigenschaften.darfAendern
                    type: Kirigami.MessageType.Information
                    text: eigenschaften.besitzer
                          ? qsTr("Nur der Besitzer („%1“) kann die Rechte ändern.").arg(eigenschaften.besitzer)
                          : qsTr("Nur der Besitzer kann die Rechte ändern.")
                }

                Gruppe {
                    titel: qsTr("Zugriff", "Rechte")
                    beschriftungsBreite: Kirigami.Units.gridUnit * 6
                    Angabe {
                        beschriftung: qsTr("Besitzer")
                        QQC2.ComboBox {
                            id: besitzerWahl
                            Layout.fillWidth: true
                            model: rechte.arten
                            enabled: eigenschaften.darfAendern
                        }
                    }
                    Angabe {
                        beschriftung: qsTr("Gruppe")
                        QQC2.ComboBox {
                            id: gruppeWahl
                            Layout.fillWidth: true
                            model: rechte.arten
                            enabled: eigenschaften.darfAendern
                        }
                    }
                    Angabe {
                        beschriftung: qsTr("Andere", "Rechte")
                        QQC2.ComboBox {
                            id: andereWahl
                            Layout.fillWidth: true
                            model: rechte.arten
                            enabled: eigenschaften.darfAendern
                        }
                    }
                    Angabe {
                        visible: !rechte.ordner
                        QQC2.Switch {
                            id: ausfuehrbar
                            Layout.fillWidth: true
                            text: qsTr("Als Programm ausführbar")
                            enabled: eigenschaften.darfAendern
                        }
                    }
                    Angabe {
                        visible: rechte.ordner
                        QQC2.Switch {
                            id: darin
                            Layout.fillWidth: true
                            text: qsTr("Auch für alles darin")
                            enabled: eigenschaften.darfAendern
                        }
                    }
                }

                Gruppe {
                    titel: qsTr("Besitz")
                    beschriftungsBreite: Kirigami.Units.gridUnit * 6
                    Angabe {
                        beschriftung: qsTr("Besitzer")
                        text: eigenschaften.besitzer
                    }
                    Angabe {
                        beschriftung: qsTr("Gruppe")
                        QQC2.ComboBox {
                            id: gruppeName
                            Layout.fillWidth: true
                            model: rechte.gruppenListe.map(g => g.name)
                            enabled: eigenschaften.darfAendern && rechte.gruppenListe.length > 1
                        }
                    }
                    Angabe {
                        beschriftung: qsTr("Jetzt", "Rechte")
                        text: eigenschaften.rechte ? eigenschaften.rechte + "  (" + eigenschaften.modus + ")" : ""
                        fest: true
                    }
                }
                Item {
                    Layout.fillHeight: true
                }
            }

            // ---- Details ----
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing
                Gruppe {
                    visible: dialog.details.length > 0
                    Repeater {
                        model: dialog.details
                        delegate: Angabe {
                            required property var modelData
                            beschriftung: modelData[0]
                            text: modelData[1]
                        }
                    }
                }
                // Wie in Dolphin, als Attribute an der Datei (Dolphin sieht sie auch)
                Gruppe {
                    visible: dialog.einzeln
                    Angabe {
                        beschriftung: qsTr("Bewertung")
                        Sterne {
                            wert: dialog.bewertung
                            aenderbar: !dialog.modell.papierkorb
                            onGewaehlt: w => dialog.bewertung = w
                        }
                        Item { Layout.fillWidth: true }
                    }
                    Angabe {
                        beschriftung: qsTr("Kommentar")
                        QQC2.TextArea {
                            id: kommentar
                            Layout.fillWidth: true
                            Layout.minimumHeight: Kirigami.Units.gridUnit * 3.5
                            readOnly: dialog.modell.papierkorb
                            wrapMode: TextEdit.Wrap
                            placeholderText: qsTr("Ein paar Worte zu dieser Datei …")
                        }
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: dialog.metaFehler !== ""
                        textFormat: Text.PlainText
                        text: dialog.metaFehler
                        color: Kirigami.Theme.negativeTextColor
                        wrapMode: Text.Wrap
                    }
                }
                Item {
                    Layout.fillHeight: true
                }
            }

            // ---- Prüfsummen ----
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    text: qsTr("Eine Prüfsumme steht meist auf der Seite, von der die Datei kommt. Hier eingefügt, "
                               + "rechnet nexplorer die passende aus und sagt, ob die Datei unverändert ist.")
                }
                RowLayout {
                    Layout.fillWidth: true
                    QQC2.TextField {
                        id: erwartet
                        Layout.fillWidth: true
                        placeholderText: qsTr("Erwartete Prüfsumme (MD5, SHA-1, SHA-256 oder SHA-512)")
                        font.family: Kirigami.Theme.fixedWidthFont.family
                    }
                    QQC2.Button {
                        text: qsTr("Einfügen")
                        onClicked: {
                            erwartet.selectAll()
                            erwartet.paste()
                        }
                    }
                }
                // Ergebnis des Vergleichs
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: dialog.vergleich === "gleich" || dialog.vergleich === "anders" || dialog.vergleich === "keine"
                    type: dialog.vergleich === "gleich" ? Kirigami.MessageType.Positive
                        : dialog.vergleich === "anders" ? Kirigami.MessageType.Error : Kirigami.MessageType.Warning
                    text: dialog.vergleich === "gleich" ? qsTr("Stimmt überein: Die Datei ist unverändert.")
                        : dialog.vergleich === "anders" ? qsTr("Stimmt nicht überein: Die Datei ist eine andere oder "
                                                               + "beschädigt.")
                        : qsTr("Das sieht nicht nach einer Prüfsumme aus (erwartet: 32, 40, 64 oder 128 Zeichen aus "
                               + "0–9 und a–f).")
                }
                Gruppe {
                    Repeater {
                        model: [["md5", "MD5"], ["sha1", "SHA-1"], ["sha256", "SHA-256"], ["sha512", "SHA-512"]]
                        delegate: Angabe {
                            id: summe
                            required property var modelData
                            readonly property string wert: dialog.summen[modelData[0]] || ""
                            readonly property bool rechnet: dialog.laufend.indexOf(modelData[0]) >= 0
                            beschriftung: modelData[1]
                            QQC2.Button {
                                visible: !summe.wert && !summe.rechnet
                                text: qsTr("Berechnen")
                                onClicked: pruefsummen.berechnen(summe.modelData[0])
                            }
                            QQC2.BusyIndicator {
                                visible: summe.rechnet
                                running: visible
                                implicitWidth: Kirigami.Units.iconSizes.smallMedium
                                implicitHeight: implicitWidth
                            }
                            TextEdit {
                                Layout.fillWidth: true
                                visible: summe.wert !== ""
                                text: summe.wert
                                readOnly: true
                                selectByMouse: true
                                wrapMode: TextEdit.WrapAnywhere
                                font: Kirigami.Theme.fixedWidthFont
                                color: dialog.erwarteteArt === summe.modelData[0] && dialog.vergleich === "gleich"
                                       ? Kirigami.Theme.positiveTextColor
                                       : dialog.erwarteteArt === summe.modelData[0] && dialog.vergleich === "anders"
                                       ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                            }
                            Symbolknopf {
                                visible: summe.wert !== ""
                                icon.source: "image://symbol/copy"
                                beschriftung: qsTr("Kopieren")
                                onClicked: {
                                    kopierHelfer.text = summe.wert
                                    kopierHelfer.selectAll()
                                    kopierHelfer.copy()
                                }
                            }
                            Item {
                                Layout.fillWidth: true
                                visible: summe.wert === ""
                            }
                        }
                    }
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    visible: pruefsummen.fehler !== ""
                    textFormat: Text.PlainText
                    text: pruefsummen.fehler
                    color: Kirigami.Theme.negativeTextColor
                    wrapMode: Text.Wrap
                }
                // Nur zum Kopieren in die Zwischenablage
                TextEdit {
                    id: kopierHelfer
                    visible: false
                }
                Item {
                    Layout.fillHeight: true
                }
            }
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("OK")
            icon.source: "image://symbol/check"
            enabled: dialog.namensFehler.length === 0
            onTriggered: dialog.anwenden()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]
}
