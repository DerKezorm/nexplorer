// Bedingungen für Dateien und Ordner als Zeilen „Merkmal · Bedingung · Wert“, dazu Wörter im Namen und ob alle oder nur
// eine zutreffen muss: für intelligente Ordner (Suchbedingungen.qml) und Regeln für Ordner (Regelfenster.qml). Zwischen Zeilen
// und Suchtext übersetzt Suchen.regeln/textAus (nex-core suchregeln.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

ColumnLayout {
    id: bedingungen

    property string ueberschrift: "Regeln"
    // Wie eine Zeile heißt, für die Tooltips
    property string wort: "Regel"
    property string woerter: ""
    property bool oder: false
    // Regeln für Ordner gelten nur für Dateien
    property bool nurDateien: false
    // Orte im Suchtext (nur intelligente Ordner)
    property var orte: []
    // Zählt jede Änderung an den Zeilen, damit der Suchtext neu entsteht
    property int stand: 0
    readonly property int anzahl: zeilen.count
    readonly property var liste: {
        stand
        const r = []
        for (let i = 0; i < zeilen.count; i++) {
            const z = zeilen.get(i)
            r.push({ m: z.m, b: z.b, w: z.w, e: z.e })
        }
        return r
    }
    readonly property string text: Suchen.textAus(JSON.stringify({ woerter: woerter, orte: orte, oder: oder, regeln: liste }))
    // Eine Zeile, der noch der Wert fehlt, fiele aus dem Suchtext einfach heraus
    readonly property bool vollstaendig: liste.every(r => Suchen.textAus(JSON.stringify({ woerter: "", orte: [], oder: false, regeln: [r] })) !== "")

    readonly property var marken: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()).map(m => m.name) }
    readonly property var zeiten: [["heute", "heute"], ["gestern", "gestern"], ["letzte", "in den letzten"],
                                   ["aelter", "vor mehr als"], ["nach", "nach dem"], ["vor", "vor dem"]]
    readonly property var merkmale: [
        { id: "name", name: "Name", bedingungen: [["enthaelt", "enthält"], ["beginnt", "beginnt mit"]], eingabe: "text",
          hinweis: "Text", neu: { b: "enthaelt", w: "", e: "" } },
        { id: "inhalt", name: "Inhalt", bedingungen: [["enthaelt", "enthält"]], eingabe: "text",
          hinweis: "Wörter im Text (alle müssen vorkommen)", neu: { b: "enthaelt", w: "", e: "" } },
        { id: "art", name: "Art", bedingungen: [["ist", "ist"]], eingabe: "art", neu: { b: "ist", w: "bilder", e: "" } },
        { id: "endung", name: "Dateiendung", bedingungen: [["ist", "ist eine von"]], eingabe: "text",
          hinweis: "etwa pdf, docx", neu: { b: "ist", w: "", e: "" } },
        { id: "bewertung", name: "Bewertung", bedingungen: [["ab", "mindestens"], ["bis", "höchstens"], ["genau", "genau"]],
          eingabe: "sterne", neu: { b: "ab", w: "3", e: "" } },
        { id: "groesse", name: "Größe", bedingungen: [["groesser", "größer als"], ["kleiner", "kleiner als"]],
          eingabe: "groesse", neu: { b: "groesser", w: "10", e: "MB" } },
        { id: "geaendert", name: "Geändert", bedingungen: zeiten, eingabe: "zeit", neu: { b: "letzte", w: "7", e: "t" } },
        { id: "erstellt", name: "Erstellt", bedingungen: zeiten, eingabe: "zeit", neu: { b: "letzte", w: "30", e: "t" } },
        { id: "geoeffnet", name: "Zuletzt geöffnet", bedingungen: zeiten, eingabe: "zeit", neu: { b: "letzte", w: "7", e: "t" } },
        { id: "schlagwort", name: "Schlagwort", bedingungen: [["hat", "ist gesetzt"], ["hatnicht", "ist nicht gesetzt"]],
          eingabe: "schlagwort", neu: { b: "hat", w: "", e: "" } }
    ]
    readonly property var arten: [["bilder", "Bilder"], ["videos", "Videos"], ["musik", "Musik"], ["dokumente", "Dokumente"],
                                  ["pdf", "PDF"], ["tabellen", "Tabellen"], ["praesentationen", "Präsentationen"],
                                  ["archive", "Archive"], ["code", "Code"]]
        .concat(nurDateien ? [] : [["dateien", "Dateien"], ["ordner", "Ordner"]])
    readonly property var einheiten: [["t", "Tagen"], ["w", "Wochen"], ["m", "Monaten"], ["j", "Jahren"], ["h", "Stunden"]]
    readonly property var groessen: ["B", "KB", "MB", "GB", "TB"]

    function merkmal(id) {
        return merkmale.find(m => m.id === id) || merkmale[0]
    }

    ListModel {
        id: zeilen
    }

    // „2026-01-31“ aus dem Suchtext lesbar als „31.01.2026“
    function datumLesbar(d) {
        const m = d.match(/^(\d{4})-(\d{2})-(\d{2})$/)
        return m ? m[3] + "." + m[2] + "." + m[1] : d
    }

    // Die Zeilen aus einem Suchtext; gibt ihn zerlegt zurück
    function laden(t) {
        const z = JSON.parse(Suchen.regeln(t || ""))
        woerter = z.woerter
        oder = z.oder
        zeilen.clear()
        for (const r of z.regeln) {
            const w = r.b === "nach" || r.b === "vor" ? datumLesbar(r.w) : r.w
            zeilen.append({ m: r.m, b: r.b, w: w, e: r.e })
        }
        stand++
        return z
    }

    function aendern(i, felder) {
        for (const k in felder)
            zeilen.setProperty(i, k, felder[k])
        stand++
    }
    function hinzufuegen(nach) {
        // Ein Merkmal, das noch nicht vorkommt, sonst wieder der Name
        const frei = merkmale.find(m => { for (let i = 0; i < zeilen.count; i++) if (zeilen.get(i).m === m.id) return false; return true })
        const m = frei || merkmale[0]
        zeilen.insert(nach + 1, { m: m.id, b: m.neu.b, w: m.neu.w, e: m.neu.e })
        stand++
    }
    function entfernen(i) {
        zeilen.remove(i)
        stand++
    }

    spacing: Kirigami.Units.largeSpacing

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing
        Kirigami.Heading {
            Layout.fillWidth: true
            level: 4
            text: bedingungen.ueberschrift
        }
        QQC2.Label {
            visible: zeilen.count > 1
            text: "Passt, wenn"
            opacity: 0.7
        }
        QQC2.ComboBox {
            visible: zeilen.count > 1
            model: ["alle " + bedingungen.wort + (bedingungen.wort === "Regel" ? "n" : "en"), "mindestens eine " + bedingungen.wort]
            currentIndex: bedingungen.oder ? 1 : 0
            onActivated: i => bedingungen.oder = i === 1
        }
        QQC2.Label {
            visible: zeilen.count > 1
            text: "zutreffen"
            opacity: 0.7
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing
        QQC2.Label {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 8
            text: "Suchbegriff"
        }
        QQC2.TextField {
            id: begriff
            Layout.fillWidth: true
            text: bedingungen.woerter
            placeholderText: "Wörter im Namen (alle müssen vorkommen), leer: egal"
            onTextEdited: bedingungen.woerter = text
        }
    }

    Repeater {
        model: zeilen
        delegate: RowLayout {
            id: zeile
            required property int index
            required property string m
            required property string b
            required property string w
            required property string e
            readonly property var mm: bedingungen.merkmal(m)
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing

            QQC2.ComboBox {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                model: bedingungen.merkmale.map(x => x.name)
                currentIndex: bedingungen.merkmale.findIndex(x => x.id === zeile.m)
                onActivated: i => {
                    const x = bedingungen.merkmale[i]
                    if (x.id === zeile.m)
                        return
                    // Zeiten behalten ihre Bedingung, wenn das neue Merkmal auch eine Zeit ist
                    const zeit = x.eingabe === "zeit" && zeile.mm.eingabe === "zeit"
                    bedingungen.aendern(zeile.index, zeit ? { m: x.id } : { m: x.id, b: x.neu.b, w: x.neu.w, e: x.neu.e })
                }
            }
            QQC2.ComboBox {
                visible: zeile.mm.bedingungen.length > 1
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                model: zeile.mm.bedingungen.map(x => x[1])
                currentIndex: Math.max(0, zeile.mm.bedingungen.findIndex(x => x[0] === zeile.b))
                onActivated: i => {
                    const nb = zeile.mm.bedingungen[i][0]
                    const war = zeile.b
                    const felder = { b: nb }
                    // Von einer Dauer zu einem Datum und zurück passt der Wert nicht mehr
                    const datum = x => x === "nach" || x === "vor"
                    const dauer = x => x === "letzte" || x === "aelter"
                    if (datum(nb) && !datum(war))
                        felder.w = Qt.formatDate(new Date(), "dd.MM.yyyy")
                    else if (dauer(nb) && !dauer(war)) {
                        felder.w = "7"
                        felder.e = "t"
                    }
                    bedingungen.aendern(zeile.index, felder)
                }
            }
            QQC2.Label {
                visible: zeile.mm.bedingungen.length === 1
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                textFormat: Text.PlainText
                text: zeile.mm.bedingungen[0][1]
                opacity: 0.7
            }

            // Der Wert, je nach Merkmal
            QQC2.TextField {
                visible: zeile.mm.eingabe === "text" || zeile.mm.eingabe === "zeit" && (zeile.b === "nach" || zeile.b === "vor")
                Layout.fillWidth: true
                text: zeile.w
                placeholderText: zeile.mm.eingabe === "zeit" ? "TT.MM.JJJJ" : zeile.mm.hinweis || ""
                onTextEdited: bedingungen.aendern(zeile.index, { w: text })
            }
            QQC2.ComboBox {
                visible: zeile.mm.eingabe === "art"
                Layout.fillWidth: true
                model: bedingungen.arten.map(a => a[1])
                currentIndex: Math.max(0, bedingungen.arten.findIndex(a => a[0] === zeile.w))
                onActivated: i => bedingungen.aendern(zeile.index, { w: bedingungen.arten[i][0] })
            }
            Sterne {
                visible: zeile.mm.eingabe === "sterne"
                wert: Math.round(parseFloat((zeile.w || "0").replace(",", ".")) * 2) || 0
                onGewaehlt: x => bedingungen.aendern(zeile.index, { w: String(x / 2).replace(".", ",") })
            }
            Item {
                visible: zeile.mm.eingabe === "sterne"
                Layout.fillWidth: true
            }
            QQC2.SpinBox {
                visible: zeile.mm.eingabe === "zeit" && (zeile.b === "letzte" || zeile.b === "aelter")
                from: 1
                to: 9999
                editable: true
                value: parseInt(zeile.w) || 1
                onValueModified: bedingungen.aendern(zeile.index, { w: String(value) })
            }
            QQC2.ComboBox {
                visible: zeile.mm.eingabe === "zeit" && (zeile.b === "letzte" || zeile.b === "aelter")
                Layout.fillWidth: true
                model: bedingungen.einheiten.map(x => x[1])
                currentIndex: Math.max(0, bedingungen.einheiten.findIndex(x => x[0] === zeile.e))
                onActivated: i => bedingungen.aendern(zeile.index, { e: bedingungen.einheiten[i][0] })
            }
            Item {
                visible: zeile.mm.eingabe === "zeit" && (zeile.b === "heute" || zeile.b === "gestern")
                Layout.fillWidth: true
            }
            QQC2.TextField {
                visible: zeile.mm.eingabe === "groesse"
                Layout.fillWidth: true
                text: zeile.w
                inputMethodHints: Qt.ImhFormattedNumbersOnly
                validator: RegularExpressionValidator { regularExpression: /[0-9]{0,9}([.,][0-9]{0,3})?/ }
                onTextEdited: bedingungen.aendern(zeile.index, { w: text })
            }
            QQC2.ComboBox {
                visible: zeile.mm.eingabe === "groesse"
                Layout.preferredWidth: Kirigami.Units.gridUnit * 5
                model: bedingungen.groessen
                currentIndex: Math.max(0, bedingungen.groessen.indexOf(zeile.e))
                onActivated: i => bedingungen.aendern(zeile.index, { e: bedingungen.groessen[i] })
            }
            QQC2.ComboBox {
                visible: zeile.mm.eingabe === "schlagwort"
                Layout.fillWidth: true
                editable: true
                model: bedingungen.marken
                Component.onCompleted: editText = zeile.w
                onActivated: i => bedingungen.aendern(zeile.index, { w: bedingungen.marken[i] })
                onEditTextChanged: if (visible && editText !== zeile.w) bedingungen.aendern(zeile.index, { w: editText })
            }

            Symbolknopf {
                icon.source: "image://symbol/minus"
                beschriftung: bedingungen.wort + " entfernen"
                onClicked: bedingungen.entfernen(zeile.index)
            }
            Symbolknopf {
                icon.source: "image://symbol/plus"
                beschriftung: bedingungen.wort + " hinzufügen"
                onClicked: bedingungen.hinzufuegen(zeile.index)
            }
        }
    }
    Symbolknopf {
        visible: zeilen.count === 0
        mitText: true
        icon.source: "image://symbol/plus"
        beschriftung: bedingungen.wort + " hinzufügen"
        onClicked: bedingungen.hinzufuegen(-1)
    }
}
