// Die Dateiliste: Details mit Spaltenköpfen, Symbole mit Vorschaubildern oder Spalten wie im Finder. Alle teilen
// Auswahl, Tasten, Menüs und Ablegen; `ansicht` ist die gerade sichtbare (in den Spalten die aktive Spalte).

import QtCore
import QtQuick
import QtQuick.Window
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

FocusScope {
    id: wurzel

    required property var modell
    signal meldung(string text)
    signal gescheitert(string text)
    // Geteilte Ansicht: Ordner der anderen Seite (leer, wenn es keine gibt), Tab wechselt dorthin
    property string gegenueber: ""
    // Sein Name, für „Kopieren nach …“
    readonly property string gegenueberName: gegenueber === "/" ? "/" : gegenueber.split("/").pop()
    property bool wechselbar: false
    // Esc ohne Auswahl: zurück aus den Treffern in den Ordner
    signal sucheVerlassen()
    signal filterAufheben()
    signal wechseln()
    // Ein Ordner soll in einem neuen Tab aufgehen
    signal neuerTab(string pfad)
    // Vergleichen (Fenster.qml entscheidet, mit was: zwei Einträge hier oder einer hier und einer drüben)
    signal vergleichen()
    // Statistik eines Ordners (Statistikfenster.qml)
    signal statistikZeigen(string pfad)
    signal ordnerregelnZeigen(string pfad)
    // Frühere Fassungen einer Datei oder eines Ordners (Fassungenfenster.qml)
    signal fassungenZeigen(string pfad)
    Fassungen {
        id: fassungsauskunft
    }
    // PDF-Seiten bearbeiten (PdfFenster.qml); `alsNeue`: aus diesen Dateien wird eine neue PDF
    signal pdfBearbeiten(var pfade, bool alsNeue)
    Pdfwerk {
        id: pdfauskunft
    }

    // Im Öffnen- und Speichern-Dialog (Dateidialog.qml): ein eigenes, kürzeres Menü (`dialogMenue`). Ziehen, Ablegen,
    // Ausschneiden, Kopieren, Einfügen, Umbenennen und Löschen gehen wie im Fenster.
    property bool dialog: false
    // Nur ein Eintrag auf einmal (Dialog ohne Mehrfachauswahl)
    property bool einzeln: false
    // Die Versteckten zeigt der Dialog für sich, ohne die Einstellung der Fenster zu ändern
    // „Kopieren/Verschieben nach …“: das Fenster fragt nach dem Ziel
    signal nachOrt(bool verschieben)
    signal versteckteUmschalten()
    // Beim Ziehen geht ein Ordner auf, wenn man kurz darauf wartet
    property bool aufspringen: true
    // Im Dialog: aus einem anderen Fenster hineingezogen; der Dialog springt dorthin
    signal hineingezogen(var uris)

    // Aus den Einstellungen
    property bool einfacherKlick: false
    property bool vorschauen: true
    // Das Bild der einen ausgewählten Datei, in der Spalte rechts und in der Informationsleiste
    property bool vorschauRechts: vorschauen
    // Auch Dateien im Netz lesen; ohne das erscheint von dort nur, was schon gemerkt ist (cpp/vorschau.cpp)
    property bool vorschauenNetz: false
    // Endungen an Dateinamen zeigen (aus: „Urlaub“ statt „Urlaub.jpg“; Ordner behalten ihren ganzen Namen)
    property bool endungen: true
    // Zeilen der Details abwechselnd leicht eingefärbt, wie in Dolphin
    property bool streifen: true

    // Für Bildschirmleser: was der Eintrag ist
    function vorlesen(z) {
        return z.kopf === 1 ? qsTr("Gruppe %1, 1 Element|Gruppe %1, %Ln Elemente", "", z.gruppenzahl).arg(z.name)
             : z.istOrdner ? qsTr("%1, Ordner").arg(z.name)
             : z.fotozeichen ? qsTr("%1, Foto aus einer Datei|%1, Foto aus %Ln Dateien", "",
                                    z.fotodateien.split("\n").length).arg(z.name)
             : z.name
    }

    function anzeigeName(name, istOrdner) {
        if (endungen || istOrdner)
            return name
        const punkt = name.lastIndexOf(".")
        return punkt > 0 ? name.slice(0, punkt) : name
    }

    // Die Ansicht des gezeigten Ordners (siehe „Ansicht je Ordner“ unten): Symbole statt Details, in den Details
    // aufklappbare Ordner (Baum), Größe der Symbole in Pixeln
    property bool symbole: false
    property bool baum: false
    // Gruppieren nach (Ansicht › Gruppieren nach): "" nicht, "sortierung" wie sortiert, sonst name, art, groesse,
    // geaendert, erstellt, zugriff, bewertung, schlagworte, kommentar. Gilt wie die Ansicht je Ordner; in den Spalten
    // gibt es keine Gruppen.
    property string gruppeNach: ""
    readonly property string gruppeWirksam: spaltenZeigen ? "" : gruppeNach
    onGruppeWirksamChanged: modell.gruppieren(gruppeWirksam)
    onGruppeNachChanged: ansichtGeaendert()
    // Wie viele Symbole nebeneinander stehen: Gruppen beginnen im Raster in einer neuen Reihe
    readonly property int rasterSpalten: symbole ? raster.spalten : 0
    onRasterSpaltenChanged: modell.rasterSetzen(rasterSpalten)
    property int symbolgroesse: Kirigami.Units.iconSizes.huge + Kirigami.Units.iconSizes.small
    readonly property var ansicht: symbole ? raster : liste

    // Spalten wie im Finder: links die Ordner, durch die man gekommen ist (ab `kettenAnfang`, wo man von außen
    // hingesprungen ist), in der Mitte der gezeigte Ordner als `liste`, rechts der Inhalt des ausgewählten Ordners oder
    // die Vorschau der ausgewählten Datei. Wer in den Spalten tiefer geht, behält die Spalten, auch wenn der Ordner
    // sonst eine andere Ansicht hätte.
    property bool spaltenansicht: false
    readonly property int ueblicheSpaltenweite: Kirigami.Units.gridUnit * 14
    // Breite der Spalten, an denen niemand gezogen hat
    property int wunschweite: ueblicheSpaltenweite
    // Jede Spalte hat ihre eigene Breite, gemerkt nach der Tiefe des Ordners (Tiefe → Pixel): Wer links einen anderen
    // Ordner anklickt, behält die Breite daneben
    property var spaltenweiten: ({})
    readonly property int schmalsteSpalte: Kirigami.Units.gridUnit * 8
    readonly property int schmalsteVorschau: Kirigami.Units.gridUnit * 14
    function tiefe(ort) {
        return ort === "/" ? 0 : ort.split("/").length - 1
    }
    function weiteBei(t) {
        return Math.max(schmalsteSpalte, spaltenweiten[t] || wunschweite)
    }
    // Die Spalte des gezeigten Ordners; in einem schmalen Fenster ist sie schmaler, damit die Vorschau daneben ganz zu
    // sehen ist
    readonly property int spaltenweite: !spaltenZeigen || width <= 0 ? wunschweite
        : Math.max(schmalsteSpalte, Math.min(weiteBei(tiefe(modell.ordner)), width - schmalsteVorschau))
    property string kettenAnfang: ""
    readonly property bool spaltenZeigen: spaltenansicht && !symbole && !modell.suche && !modell.papierkorb
    readonly property var vorfahren: {
        const o = modell.ordner, a = kettenAnfang
        if (!spaltenZeigen || !a || !innerhalb(o, a) || o === a)
            return []
        const aus = [a]
        const rest = o.slice(a === "/" ? 1 : a.length + 1).split("/")
        let p = a
        for (let i = 0; i < rest.length - 1; i++) {
            p = (p === "/" ? "" : p) + "/" + rest[i]
            aus.push(p)
        }
        return aus
    }
    onVorfahrenChanged: kettenAbgleichen()
    // Was rechts der aktiven Spalte steht: genau ein ausgewählter Eintrag, mit allem, was die Vorschau braucht
    readonly property var vorschauEintrag: spaltenZeigen ? einzelEintrag : null
    // Genau ein ausgewählter Eintrag, mit allem, was die Informationsleiste braucht (in jeder Ansicht)
    // Zählt bei jeder Änderung im Modell hoch, damit der Eintrag nach Umbenennen oder Speichern frisch ist
    property int datenStand: 0
    readonly property var einzelEintrag: {
        auswahlStand
        datenStand
        const k = Object.keys(auswahl)
        if (k.length !== 1)
            return null
        const d = modell.eintragDaten(modell.zeileVon(k[0]))
        return d ? JSON.parse(d) : null
    }
    readonly property real vorschauweite: !vorschauEintrag ? 0 : vorschauEintrag.istOrdner
        ? Math.min(weiteBei(tiefe(vorschauEintrag.pfad)), Kirigami.Units.gridUnit * 18) : Kirigami.Units.gridUnit * 18
    // Die Spalten davor bekommen, was neben der aktiven und der Vorschau bleibt, in ganzen Spalten von rechts her (kein
    // Streifen am Rand); passen nicht alle, rollt man zu den übrigen
    readonly property real kettenBreite: {
        if (festeKette >= 0)
            return festeKette
        const platz = width - spaltenweite - vorschauweite, t = tiefe(modell.ordner)
        let summe = 0
        for (let i = 1; i <= kettenModell.count && summe + weiteBei(t - i) <= platz; i++)
            summe += weiteBei(t - i)
        return summe
    }
    // Unter „Informationen“ in der Vorschau alles (bleibt, wenn man weiterklickt)
    property bool vorschauMehr: false

    // Beim Ziehen ändert sich nur die Spalte links der Linie, was rechts davon steht, rückt mit. Solange bleiben alle
    // Spalten stehen, sonst sprängen sie unter der Maus weg: `festeKette` ist dann die Breite der Spalten davor.
    property real festeKette: -1
    property var ziehen: ({})
    function breiteZiehen(ort, px, jetzt) {
        const t = tiefe(ort), g = tiefe(modell.ordner), davor = t < g
        const neu = Object.assign({}, spaltenweiten)
        if (!px) {
            neu[t] = ueblicheSpaltenweite
            spaltenweiten = neu
            return
        }
        if (festeKette < 0) {
            ziehen = { kette: kettenBreite, weite: jetzt, x: kette.contentX, amEnde: kette.atXEnd }
            festeKette = kettenBreite
        }
        // Daneben bleibt Platz für die Vorschau; mit Spalten davor so viel, wie `kettenBreite` für sie rechnet, sonst
        // fiele beim Loslassen eine davon weg
        const vorschau = ziehen.kette > 0 ? Kirigami.Units.gridUnit * 18 : schmalsteVorschau
        const platz = davor ? width - vorschau - spaltenweite - ziehen.kette + ziehen.weite
                    : t === g ? width - vorschau - ziehen.kette : width - kettenBreite - spaltenweite
        const weite = Math.round(Math.max(schmalsteSpalte, Math.min(px, Math.max(platz, ziehen.weite))))
        neu[t] = weite
        spaltenweiten = neu
        if (davor) {
            festeKette = ziehen.kette + weite - ziehen.weite
            // Die Kette gleich mitrücken (nicht erst im nächsten Takt), sonst läuft die Linie der Maus davon
            kette.contentX = ziehen.x
        }
    }
    function breiteFertig() {
        if (festeKette < 0)
            return
        // Wer zu früheren Spalten zurückgerollt ist, bleibt dort; sonst steht die Kette am Ende
        const vorne = ziehen.amEnde ? -1 : kette.indexAt(kette.contentX + 1, 1)
        festeKette = -1
        Qt.callLater(() => vorne < 0 ? kette.positionViewAtEnd() : kette.positionViewAtIndex(vorne, ListView.Beginning))
    }
    property bool ersteNachLaden: false
    property bool menueNachAuswahl: false

    function innerhalb(ort, anfang) {
        return ort === anfang || ort.startsWith(anfang === "/" ? "/" : anfang + "/")
    }
    function elternVon(p) {
        return p.slice(0, p.lastIndexOf("/")) || "/"
    }

    // Die Spalten davor nur am Ende ändern: was gleich bleibt, liest nicht neu ein
    ListModel { id: kettenModell }
    function kettenAbgleichen() {
        const v = vorfahren
        let gleich = 0
        while (gleich < kettenModell.count && gleich < v.length && kettenModell.get(gleich).ort === v[gleich])
            gleich++
        if (kettenModell.count > gleich)
            kettenModell.remove(gleich, kettenModell.count - gleich)
        for (let i = gleich; i < v.length; i++)
            kettenModell.append({ ort: v[i] })
        Qt.callLater(() => kette.positionViewAtEnd())
    }

    // Klick in einer Spalte davor oder in der Vorschau-Spalte: dieser Ordner wird der gezeigte, der Eintrag ausgewählt
    function spalteGewaehlt(ordner, pfad, rechts) {
        menueNachAuswahl = rechts
        modell.zeigen(ordner, [pfad])
        ansicht.forceActiveFocus()
    }
    function spalteGeoeffnet(pfad, istOrdner) {
        if (istOrdner) {
            ersteNachLaden = true
            modell.zeigen(pfad, [])
        } else {
            modell.oeffnen(pfad)
        }
        ansicht.forceActiveFocus()
    }

    // Welche Spalten die Details zeigen (Rechtsklick auf die Spaltenköpfe; der Name ist immer da) und wie breit sie
    // gezogen wurden (Schlüssel → Pixel; fehlt einer, gilt die übliche Breite)
    property var spaltenAn: ["schlagworte", "groesse", "geaendert", "art"]
    property var spaltenBreiten: ({})

    // Ansicht je Ordner wie in Dolphin: Was man an Ansicht, Spalten und Sortierung ändert, gilt für diesen Ordner
    // (Ansichten, ~/.config/nexplorer/ansichten.json); Ordner ohne eigene zeigen die übliche (dort unter „*“). Aus,
    // gilt jede Änderung für alle Ordner.
    property bool jeOrdner: true
    property bool eigeneAnsicht: false
    readonly property string ansichtOrt: modell.suche ? "" : modell.papierkorb ? "trash:/" : modell.ordner
    // Den Baum gibt es nur in den Details eines Ordners (nicht in Suchen und im Papierkorb)
    readonly property bool baumAn: baum && !symbole && !spaltenansicht && !modell.suche && !modell.papierkorb
    onBaumAnChanged: modell.baumSetzen(baumAn)
    // Einrückung je Ebene und Platz für den Pfeil davor
    readonly property real einzug: Kirigami.Units.iconSizes.small + Kirigami.Units.smallSpacing
    readonly property real pfeilPlatz: baumAn ? einzug : 0
    property bool ansichtLaedt: false
    property string sichernFuer: ""

    // Bis Version 0.1 galt eine Ansicht für alle Ordner; sie ist der Ausgangspunkt der üblichen
    QtObject {
        id: frueher
        property bool symbole: false
        property int symbolgroesse: Kirigami.Units.iconSizes.huge + Kirigami.Units.iconSizes.small
        property var spaltenAn: ["schlagworte", "groesse", "geaendert", "art"]
        property var spaltenBreiten: ({})
    }
    Settings {
        category: "Ansicht"
        property alias symbole: frueher.symbole
        property alias symbolgroesse: frueher.symbolgroesse
        property alias spaltenAn: frueher.spaltenAn
        property alias spaltenBreiten: frueher.spaltenBreiten
    }

    function ueblicheAnsicht() {
        const text = Ansichten.holen("*")
        return Object.assign({ symbole: frueher.symbole, baum: false, spaltenansicht: false,
                               spaltenweite: ueblicheSpaltenweite, spaltenweiten: ({}), symbolgroesse: frueher.symbolgroesse,
                               spaltenAn: frueher.spaltenAn, spaltenBreiten: frueher.spaltenBreiten, spalte: 0,
                               absteigend: false, gruppe: "" }, text ? JSON.parse(text) : {})
    }

    function ansichtJetzt() {
        return { symbole: symbole, baum: baum, spaltenansicht: spaltenansicht, spaltenweite: wunschweite,
                 spaltenweiten: spaltenweiten,
                 symbolgroesse: symbolgroesse, spaltenAn: spaltenAn,
                 spaltenBreiten: spaltenBreiten, spalte: modell.spalte, absteigend: modell.absteigend,
                 gruppe: gruppeNach }
    }

    function ansichtLaden() {
        if (!ansichtOrt)
            return
        const eigen = jeOrdner ? Ansichten.holen(ansichtOrt) : ""
        const a = Object.assign(ueblicheAnsicht(), eigen ? JSON.parse(eigen) : {})
        ansichtLaedt = true
        symbole = a.symbole
        baum = a.baum
        spaltenansicht = a.spaltenansicht
        wunschweite = a.spaltenweite
        spaltenweiten = a.spaltenweiten
        symbolgroesse = a.symbolgroesse
        spaltenAn = a.spaltenAn
        spaltenBreiten = a.spaltenBreiten
        modell.sortierungSetzen(a.spalte, a.absteigend)
        gruppeNach = a.gruppe || ""
        ansichtLaedt = false
        eigeneAnsicht = eigen !== ""
    }

    // Nach einer Änderung kurz sammeln: Ziehen ändert eine Spaltenbreite mit jedem Pixel
    function ansichtGeaendert() {
        if (ansichtLaedt || !ansichtOrt)
            return
        // In den Spalten gehört die Ansicht dem Ordner, in dem sie begann
        sichernFuer = spaltenZeigen && kettenAnfang ? kettenAnfang : ansichtOrt
        sichernTakt.restart()
    }

    function ansichtSichern(ort) {
        const a = ansichtJetzt()
        if (jeOrdner) {
            Ansichten.merken(ort, JSON.stringify(a))
            eigeneAnsicht = true
        } else {
            Ansichten.merken("*", JSON.stringify(a))
        }
    }

    // Diese Ansicht wird die übliche, und kein Ordner behält eine eigene
    function ansichtFuerAlle() {
        sichernTakt.stop()
        const a = ansichtJetzt()
        Ansichten.alleVergessen()
        Ansichten.merken("*", JSON.stringify(a))
        eigeneAnsicht = false
    }

    // Dieser Ordner zeigt wieder die übliche
    function ansichtVergessen() {
        sichernTakt.stop()
        Ansichten.vergessen(ansichtOrt)
        ansichtLaden()
    }

    Timer {
        id: sichernTakt
        interval: 400
        onTriggered: wurzel.ansichtSichern(wurzel.sichernFuer)
    }

    // Ein anderer Ordner: erst das Ungesicherte des alten wegschreiben, dann dessen Ansicht zeigen
    onAnsichtOrtChanged: {
        if (sichernTakt.running) {
            sichernTakt.stop()
            ansichtSichern(sichernFuer)
        }
        // Tiefer in den Spalten: sie bleiben, auch wenn dieser Ordner eine andere Ansicht hätte
        if (spaltenZeigen && kettenAnfang && ansichtOrt && innerhalb(ansichtOrt, kettenAnfang))
            return
        kettenAnfang = ansichtOrt
        ansichtLaden()
    }
    onSpaltenansichtChanged: {
        if (ansichtLaedt)
            return
        kettenAnfang = ansichtOrt
        ansichtGeaendert()
        Qt.callLater(wurzel.ansichtZeigen)
    }
    onWunschweiteChanged: ansichtGeaendert()
    onSpaltenweitenChanged: ansichtGeaendert()
    onJeOrdnerChanged: ansichtLaden()
    onBaumChanged: ansichtGeaendert()
    onSymbolgroesseChanged: ansichtGeaendert()
    onSpaltenBreitenChanged: ansichtGeaendert()
    Connections {
        target: wurzel.modell
        function onSpalteChanged() { wurzel.ansichtGeaendert() }
        function onAbsteigendChanged() { wurzel.ansichtGeaendert() }
    }
    Component.onDestruction: if (sichernTakt.running) ansichtSichern(sichernFuer)

    // Alle Spalten außer dem Namen, in der Reihenfolge der Anzeige. `spalte`: Nummer fürs Sortieren im Ordnermodell,
    // `breite` in gridUnits
    readonly property var spaltenArten: [
        { key: "schlagworte", text: qsTr("Schlagworte"), spalte: 10, breite: 6 },
        { key: "groesse", text: qsTr("Größe"), spalte: 1, breite: 6, rechts: true },
        { key: "geaendert", text: modell.papierkorb ? qsTr("Gelöscht") : qsTr("Geändert"), spalte: 2, breite: 9 },
        { key: "erstellt", text: qsTr("Erstellt"), spalte: 4, breite: 9 },
        { key: "zugriff", text: qsTr("Zuletzt geöffnet"), spalte: 5, breite: 9 },
        { key: "art", text: modell.papierkorb ? qsTr("Ursprünglicher Ort")
                                           : modell.suche ? qsTr("Ort") : qsTr("Art"), spalte: 3,
          breite: modell.suche ? 18 : modell.papierkorb ? 14 : 10 },
        { key: "abmessungen", text: qsTr("Abmessungen"), spalte: 11, breite: 7, rechts: true },
        { key: "rechte", text: qsTr("Rechte"), spalte: 6, breite: 6 },
        { key: "besitzer", text: qsTr("Besitzer"), spalte: 7, breite: 6 },
        { key: "gruppe", text: qsTr("Gruppe"), spalte: 8, breite: 6 },
        { key: "ziel", text: qsTr("Verknüpfung zu"), spalte: 9, breite: 12 }
    ]
    function spaltenBreite(key) {
        const gezogen = spaltenBreiten[key]
        if (gezogen)
            return gezogen
        const art = spaltenArten.find(a => a.key === key)
        return art ? Math.round(art.breite * Kirigami.Units.gridUnit) : 0
    }

    // Breite des Namens, wenn sie gezogen wurde (dann nimmt die letzte Spalte den Rest), sonst 0: der Name nimmt den Rest
    readonly property real nameBreite: spaltenBreiten["name"] || 0
    // Was davon für den Text bleibt (ohne Symbol und Abstand davor)
    readonly property real nameTextBreite: nameBreite - Kirigami.Units.iconSizes.smallMedium - Kirigami.Units.smallSpacing

    readonly property string sichtbareKette: {
        if (spaltenZeigen)
            return ""
        return spaltenArten.filter(a => spaltenAn.indexOf(a.key) >= 0 && !(a.key === "schlagworte" && modell.netz))
            .map(a => a.key).join(",")
    }
    // Alle gewählten Spalten bleiben zu sehen; passen sie nicht neben den Namen, rollt die Liste waagerecht (der
    // Name behält mindestens zehn Rasterbreiten)
    readonly property real detailBreite: {
        let b = 2 * Kirigami.Units.largeSpacing + (nameBreite || Kirigami.Units.gridUnit * 10)
        for (const s of sichtbareSpalten)
            b += spaltenBreite(s.key)
        return Math.max(width, b)
    }
    // Die Spalten für Kopf und Zeilen. Hängt nur an der Kette oben, die sich nur meldet, wenn sich wirklich ändert,
    // welche Spalten zu sehen sind: sonst baute jedes Pixel Ziehen alle Köpfe neu, auch den, den man gerade hält
    readonly property var sichtbareSpalten: sichtbareKette ? sichtbareKette.split(",").map(k => spaltenArten.find(a => a.key === k)) : []

    function spalteUmschalten(key, an) {
        const neu = spaltenAn.filter(k => k !== key)
        if (an)
            neu.push(key)
        spaltenAn = neu
    }

    function breiteSetzen(key, px) {
        const neu = Object.assign({}, spaltenBreiten)
        if (px > 0)
            neu[key] = Math.round(px)
        else
            delete neu[key]
        spaltenBreiten = neu
    }

    // Was bei einem Ordner unter „Größe“ steht: Einträge oder Bytes, „–“ wo nicht gezählt wird (Netz), leer solange
    // gezählt wird
    function ordnerInhalt(wert) {
        if (wert === -2)
            return "–"
        if (wert < 0 || modell.inhalt_art === 2)
            return ""
        if (modell.inhalt_art === 1)
            return Qt.locale().formattedDataSize(wert, 1)
        return qsTr("1 Element|%Ln Elemente", "", wert)
    }

    // Ordner in den sichtbaren Zeilen zählen lassen, sobald die Liste still steht (nur, wo die Spalte zu sehen ist)
    readonly property bool inhaltGebraucht: !symbole && !spaltenZeigen && modell.inhalt_art !== 2
                                            && sichtbareKette.split(",").indexOf("groesse") >= 0
    function inhaltAnfragen() {
        if (!inhaltGebraucht || liste.count === 0)
            return
        const oben = liste.indexAt(0, liste.contentY + 1)
        let unten = liste.indexAt(0, liste.contentY + liste.height - 2)
        if (unten < 0)
            unten = liste.count - 1
        modell.inhaltAnfragen(Math.max(0, oben), unten)
    }
    Timer {
        id: inhaltWecker
        interval: 120
        onTriggered: wurzel.inhaltAnfragen()
    }
    onInhaltGebrauchtChanged: inhaltWecker.restart()

    // Was eine Zelle zeigt (außer den Schlagworten, die als Symbole kommen)
    function zellText(key, z) {
        switch (key) {
        case "groesse": return z.istOrdner ? ordnerInhalt(z.inhalt) : Qt.locale().formattedDataSize(z.groesse, 1)
        case "geaendert": return datum.kurz(z.geaendert)
        case "erstellt": return datum.kurz(z.erstellt)
        case "zugriff": return datum.kurz(z.zugriff)
        case "art": return mitOrt ? kurzerOrt(z.herkunft) : z.typname
        case "abmessungen": return z.abmessungen
        case "rechte": return z.rechte
        case "besitzer": return z.besitzer
        case "gruppe": return z.gruppe
        case "ziel": return z.ziel
        }
        return ""
    }

    // Abmessungen liest das Modell nur, solange die Spalte an ist: es muss dafür jedes Bild öffnen
    onSpaltenAnChanged: {
        modell.abmessungenLesen(spaltenAn.indexOf("abmessungen") >= 0)
        ansichtGeaendert()
    }
    Component.onCompleted: {
        ansichtLaden()
        modell.abmessungenLesen(spaltenAn.indexOf("abmessungen") >= 0)
        modell.rasterSetzen(rasterSpalten)
        modell.gruppieren(gruppeWirksam)
    }

    function zoomZuruecksetzen() {
        symbolgroesse = Kirigami.Units.iconSizes.huge + Kirigami.Units.iconSizes.small
    }

    function zoomen(schritt) {
        symbolgroesse = Math.max(Kirigami.Units.iconSizes.medium,
                                 Math.min(256, symbolgroesse + schritt * Kirigami.Units.iconSizes.small))
    }

    // Selbst umgeschaltet: die aktuelle Zeile bleibt im Blick und die Liste behält den Fokus (beim Laden der Ansicht
    // eines Ordners nicht, sonst holte sich die andere Seite den Fokus)
    onSymboleChanged: {
        if (ansichtLaedt)
            return
        ansichtGeaendert()
        Qt.callLater(wurzel.ansichtZeigen)
    }
    function ansichtZeigen() {
        aktuellesNachziehen()
        if (ansicht.currentIndex >= 0)
            ansicht.positionViewAtIndex(ansicht.currentIndex, GridView.Contain)
        ansicht.forceActiveFocus()
    }

    // Eigenschaften der Auswahl, ohne Auswahl die des Ordners
    function eigenschaftenZeigen() {
        if ((modell.papierkorb && auswahlAnzahl === 0) || imArchiv)
            return
        // Ein Foto aus mehreren Dateien zeigt eine davon und nennt die anderen
        const pfade = auswahlAnzahl === 1 ? gezeigteListe() : auswahlAnzahl > 0 ? auswahlListe() : [modell.ordner]
        holen(eigenschaftsLader).zeigen(pfade, mitBeidateien(pfade))
    }

    // Wessen Statistik: ein ausgewählter Ordner, ohne Auswahl der gezeigte; sonst ""
    function statistikZiel() {
        if (modell.netz || modell.papierkorb || zuletzt || imArchiv)
            return ""
        if (auswahlAnzahl === 0)
            return modell.suche ? "" : modell.ordner
        const p = gezeigteListe()
        return p.length === 1 && modell.ordnerUnter(p) > 0 ? p[0] : ""
    }

    function eigenschaftenVon(pfad) {
        holen(eigenschaftsLader).zeigen([pfad], mitBeidateien([pfad]))
    }

    readonly property bool schnellansichtOffen: schnellansichtLader.item !== null && schnellansichtLader.item.visible
    Loader {
        id: schnellansichtLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Schnellansicht {
                liste: wurzel
            }
        }
    }

    // Die Menüs entstehen erst beim ersten Öffnen; jedes Fenster und jeder Tab hätte sonst seine eigenen auf Vorrat
    function menueVon(lader) {
        lader.active = true
        return lader.item
    }
    function eintragsMenue() {
        return menueVon(dialog ? dialogMenueLader : modell.papierkorb ? korbLader : inSchublade ? schubladenLader : zeilenLader)
    }
    function ordnerMenue() {
        return menueVon(dialog ? dialogMenueLader : modell.papierkorb ? korbFlaechenLader
                        : inSchublade ? schubladenFlaechenLader : flaechenLader)
    }

    // Umschalttaste beim Öffnen: wie in Dolphin „Endgültig löschen“ statt „In den Papierkorb werfen“
    property bool menueUmschalt: false
    function eintragsmenue(umschalt) {
        menueUmschalt = umschalt === true
        eintragsMenue().popup(wurzel)
    }

    // Menü-Taste oder Umschalt+F10: das Menü der Auswahl am Eintrag, ohne Auswahl das des Ordners oben in der Liste
    function menueMitTaste() {
        menueUmschalt = false
        const z = auswahlAnzahl > 0 ? wirkzeile() : -1
        if (z < 0) {
            ordnerMenue().popup(ansicht, Kirigami.Units.gridUnit, Kirigami.Units.gridUnit)
            return
        }
        ansicht.positionViewAtIndex(z, ListView.Contain)
        ansicht.forceLayout()
        const menue = eintragsMenue()
        const eintrag = ansicht.itemAtIndex(z)
        if (eintrag)
            menue.popup(eintrag, Math.min(Kirigami.Units.gridUnit * 4, eintrag.width / 2), Math.round(eintrag.height * 0.7))
        else
            menue.popup(ansicht, Kirigami.Units.gridUnit, Kirigami.Units.gridUnit)
    }

    // Das Menü der Auswahl (sonst das des Ordners) unter einem Knopf der Werkzeugleiste
    function menueZeigen(knopf) {
        menueUmschalt = false
        const menue = auswahlAnzahl > 0 ? eintragsMenue() : ordnerMenue()
        menue.popup(knopf, 0, knopf.height)
    }

    // Klick auf freie Fläche hebt die Auswahl auf, rechts gibt es das Menü der Fläche
    function getippt(punkt, knopf) {
        const i = ansicht.indexAt(punkt.x + ansicht.contentX, punkt.y + ansicht.contentY)
        // Gruppenköpfe und Füller im Raster zählen als freie Fläche
        const frei = i < 0 || (modell.gruppiert && modell.istKopf(i))
        if (frei)
            leeren()
        ansicht.forceActiveFocus()
        if (frei && knopf === Qt.RightButton) {
            menueUmschalt = false
            ordnerMenue().popup(wurzel)
        }
    }

    // Tasten in beiden Ansichten; in den Symbolen gehen Hoch/Runter eine Reihe weiter
    function taste(ereignis) {
        const umschalt = ereignis.modifiers & Qt.ShiftModifier
        const strg = ereignis.modifiers & Qt.ControlModifier
        const spalten = symbole ? Math.max(1, Math.floor(raster.width / raster.cellWidth)) : 1
        const reihenhoehe = symbole ? raster.cellHeight : Kirigami.Units.gridUnit * 1.6
        const seite = Math.max(1, Math.floor(ansicht.height / reihenhoehe) - (symbole ? 0 : 1)) * spalten
        const jetzt = ansicht.currentIndex
        if (dialog && dialogSperrt(ereignis))
            return
        if (tippen(ereignis)) {
            ereignis.accepted = true
            return
        }
        switch (ereignis.key) {
        case Qt.Key_Down: gehe(jetzt < 0 ? 0 : jetzt + spalten, umschalt, strg); break
        case Qt.Key_Up: gehe(jetzt < 0 ? 0 : jetzt - spalten, umschalt, strg); break
        case Qt.Key_Right:
            if (spaltenZeigen) {
                // In den ausgewählten Ordner, dort auf den ersten Eintrag
                const z = ansicht.itemAtIndex(jetzt)
                if (!z || !z.istOrdner)
                    return
                ersteNachLaden = true
                modell.zeigen(z.pfad, [])
                break
            }
            if (baumAn) {
                // Wie in Dolphin: zugeklappten Ordner aufklappen, aufgeklappten betreten (erste Zeile darin)
                const z = ansicht.itemAtIndex(jetzt)
                if (!z || !z.istOrdner)
                    return
                if (!z.offen)
                    modell.aufklappen(z.pfad, true)
                else if (jetzt + 1 < ansicht.count)
                    gehe(jetzt + 1, false, false)
                break
            }
            if (!symbole)
                return
            gehe(jetzt + 1, umschalt, strg)
            break
        case Qt.Key_Left:
            if (spaltenZeigen) {
                // Eine Spalte zurück, dort ist der Ordner ausgewählt, aus dem man kommt
                if (modell.ordner === "/")
                    return
                modell.zeigen(elternVon(modell.ordner), [modell.ordner])
                break
            }
            if (baumAn) {
                // Aufgeklappten Ordner zuklappen, sonst zum Ordner darüber
                const z = ansicht.itemAtIndex(jetzt)
                if (!z)
                    return
                if (z.istOrdner && z.offen)
                    modell.aufklappen(z.pfad, false)
                else if (z.tiefe > 0)
                    gehe(modell.zeileVon(z.pfad.slice(0, z.pfad.lastIndexOf("/"))), false, false)
                else
                    return
                break
            }
            if (!symbole)
                return
            gehe(Math.max(0, jetzt - 1), umschalt, strg)
            break
        case Qt.Key_PageDown: gehe(jetzt + seite, umschalt, strg); break
        case Qt.Key_PageUp: gehe(jetzt - seite, umschalt, strg); break
        case Qt.Key_Home: gehe(0, umschalt, strg); break
        case Qt.Key_End: gehe(ansicht.count - 1, umschalt, strg); break
        case Qt.Key_Space:
            if (strg && jetzt >= 0)
                umschalten(modell.pfadeZwischen(jetzt, jetzt)[0])
            else if (wirkzeile() >= 0)
                schnellansichtZeigen()
            else
                return
            break
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (ereignis.modifiers & Qt.AltModifier)
                eigenschaftenZeigen()
            else
                auswahlOeffnen()
            break
        // Erst die Auswahl, dann die Suche
        case Qt.Key_Escape:
            if (auswahlAnzahl > 0)
                leeren()
            else
                sucheVerlassen()
            break
        case Qt.Key_F2: umbenennen(); break
        case Qt.Key_Tab:
            if (!wechselbar || ereignis.modifiers !== Qt.NoModifier)
                return
            wechseln()
            break
        // Wie Dolphin: Umschalt+F5 kopiert, Umschalt+F6 verschiebt in den anderen Bereich
        case Qt.Key_F5:
        case Qt.Key_F6:
            if (!umschalt || gegenueber === "")
                return
            hinueber(ereignis.key === Qt.Key_F6)
            break
        case Qt.Key_F10:
            if (umschalt)
                menueMitTaste()
            else
                neuerOrdner()
            break
        case Qt.Key_Menu: menueMitTaste(); break
        // Wie Dolphin: Strg+D dupliziert, Strg+Alt+C kopiert die Adresse
        case Qt.Key_D:
            if (!strg || umschalt)
                return
            duplizieren()
            break
        case Qt.Key_C:
            if (strg && (ereignis.modifiers & Qt.AltModifier))
                adresseKopieren()
            else if (ereignis.matches(StandardKey.Copy))
                kopieren()
            else
                return
            break
        case Qt.Key_N:
            if (strg && umschalt)
                neuerOrdner()
            else
                return
            break
        case Qt.Key_Delete:
            if (umschalt)
                loeschenFragen()
            else
                wegwerfen()
            break
        case Qt.Key_Plus:
        case Qt.Key_Equal:
            if (!strg || !symbole)
                return
            zoomen(1)
            break
        case Qt.Key_Minus:
            if (!strg || !symbole)
                return
            zoomen(-1)
            break
        default:
            if (ereignis.matches(StandardKey.SelectAll))
                allesAuswaehlen()
            else if (ereignis.matches(StandardKey.Copy))
                kopieren()
            else if (ereignis.matches(StandardKey.Cut))
                ausschneiden()
            else if (ereignis.matches(StandardKey.Paste) && (schreibbar || schubladeSchreibbar))
                modell.einfuegen()
            else if (ereignis.matches(StandardKey.Paste) && inSchublade)
                meldung(schubladeNurLesen())
            else
                return
        }
        ereignis.accepted = true
    }

    // Tippen springt zur Datei, wie in Dolphin: Was kurz hintereinander kommt, gehört zusammen, auch Leerzeichen (allein
    // öffnet die Leertaste die Schnellansicht). Welche Datei es wird, entscheidet das Modell (`tippstelle`).
    property string getippterText: ""
    Timer {
        id: tippUhr
        interval: 1000
        onTriggered: wurzel.getippterText = ""
    }
    function tippen(ereignis) {
        const text = ereignis.text
        if (ereignis.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier) || text === "" || text < " "
                || text === "\x7f" || (text === " " && getippterText === ""))
            return false
        getippterText += text
        tippUhr.restart()
        const zeile = modell.getippt(getippterText, ansicht.currentIndex)
        if (zeile >= 0)
            gehe(zeile, false, false)
        return true
    }

    // Was im Dialog anders ist: Strg+H schaltet nur die eigene Liste um, und die Eigenschaften (Alt+Eingabe) gibt es
    // dort nicht. Kopieren, Ausschneiden, Einfügen, Duplizieren und Löschen gehen wie im Fenster.
    function dialogSperrt(e) {
        const strg = e.modifiers & Qt.ControlModifier
        if (strg && e.key === Qt.Key_H) {
            versteckteUmschalten()
            e.accepted = true
            return true
        }
        return (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && (e.modifiers & Qt.AltModifier)
    }

    // Auswahl als Menge von Pfaden; so übersteht sie Sortieren und Änderungen im Ordner
    property var auswahl: ({})
    property int auswahlStand: 0
    // Von selbst ausgewählt, weil man gerade von dort kommt (Hoch, Zurück); leer, sobald jemand selbst etwas auswählt
    property string vonSelbst: ""
    // Auch der aktuelle Eintrag (Tastatur) und der Anker der Umschalt-Auswahl sind Pfade; `ansicht.currentIndex` folgt
    // nach jeder Änderung der Liste (listeGesetzt), damit F2, Eingabe und Co. nie auf einer Nachbardatei landen.
    property string aktuellerPfad: ""
    property string ankerPfad: ""
    // Die Zeilen sind gerade ausgetauscht worden, nicht nur ergänzt (bis listeGesetzt)
    property bool ganzNeu: false
    // Der Eintrag, dessen Name gerade direkt in der Liste bearbeitet wird (und seine Gruppe: gruppiert kann er zweimal
    // dastehen)
    property string umbenennPfad: ""
    property string umbenennGruppe: ""
    // Was im Feld steht (siehe Umbenennfeld.merken). Setzt die Liste sich neu, bekommt das neue Feld den Text zurück.
    property var umbenennEntwurf: null
    property Item umbenennFeld: null
    readonly property int auswahlAnzahl: { auswahlStand; return Object.keys(auswahl).length }
    // Nur einer: bleibt der, auf dem man steht (sonst der erste)
    onAuswahlStandChanged: {
        if (!einzeln || Object.keys(auswahl).length <= 1)
            return
        const bleibt = auswahl[aktuellerPfad] ? aktuellerPfad : Object.keys(auswahl)[0]
        const neu = {}
        neu[bleibt] = true
        auswahl = neu
        auswahlStand++
    }
    readonly property real auswahlGroesse: { auswahlStand; datenStand; return modell.groesseVon(gezeigteListe()) }
    readonly property string auswahlText: {
        auswahlStand; datenStand
        return qsTr("%1 ausgewählt").arg(umfangImSatz(gezeigteListe()))
    }


    // Farbe und Symbol je Schlagwort, für die Spalte der Details und die Plakette der Symbolansicht
    readonly property var schlagwortListe: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()) }
    readonly property var schlagwortFarben: {
        const farben = {}
        for (const s of schlagwortListe)
            farben[s.name] = s.farbe
        return farben
    }
    readonly property var schlagwortSymbole: {
        const symbole = {}
        for (const s of schlagwortListe)
            symbole[s.name] = s.symbol || "tag"
        return symbole
    }

    function schlagwortNeu() {
        holen(schlagwortLader).neu(modell, auswahlListe())
    }

    // Die vierte Spalte zeigt, wo ein Eintrag liegt: im Papierkorb der alte Ort, bei einer Suche der Ordner des Treffers
    readonly property bool mitOrt: modell.papierkorb || modell.suche !== ""
    // „Zuletzt verwendet“ aus der Seitenleiste ist im Modell eine besondere Suche; hier ihr Name, sonst ""
    readonly property string zuletzt: modell.suche === "zuletzt:dateien" ? qsTr("Zuletzt geöffnete Dateien")
                                    : modell.suche === "zuletzt:orte" ? qsTr("Zuletzt besuchte Orte") : ""

    // Ebenso die flache Ansicht: alle Dateien aus allen Unterordnern in einer Liste
    readonly property bool flach: modell.suche === "flach:dateien"
    readonly property bool flachGeht: !modell.papierkorb && !modell.admin && !imArchiv && !inSchublade && zuletzt === ""

    // Für Sätze: „im Persönlichen Ordner“ oder „in /usr“
    function imOrt(ort) {
        return ort === modell.heim ? qsTr("im Persönlichen Ordner") : qsTr("in %1").arg(kurzerOrt(ort))
    }

    // ~ statt des Heimverzeichnisses, wie in der Pfadleiste
    // Teilen über KDE Purpose (Menü „Teilen“): das Modell entsteht erst beim ersten Rechtsklick und nur, wenn Purpose
    // installiert ist; ohne bleibt das Menü gesperrt
    property var teilenModell: null
    property bool teilenGeht: true
    function teilenVorbereiten(liste, arten) {
        if (!teilenModell && teilenGeht) {
            try {
                teilenModell = Qt.createQmlObject('import org.kde.purpose; PurposeAlternativesModel { pluginType: "Export"; '
                    + 'disabledPlugins: ["saveasplugin"] }', wurzel, "teilen")
            } catch (e) {
                teilenGeht = false
                console.warn("Teilen ist nicht verfügbar (KDE Purpose fehlt):", e)
            }
        }
        if (teilenModell) {
            // Mit eigener Verbindung zu nextrans steht dessen Eintrag oben; die Purpose-Erweiterung des Widgets nicht doppelt
            teilenModell.disabledPlugins = Nextrans.verbunden ? ["saveasplugin", "nextransplugin"] : ["saveasplugin"]
            teilenModell.inputData = teilenEingabe(liste, arten)
        }
    }
    // „In nextrans-Schublade legen …“ (Einstellungen › Verbindungen)
    function nachNextrans() {
        nextransLader.active = true
        nextransLader.item.zeigen(auswahlListe())
    }
    // Gleich in den Eingang des Tresors, der in den Einstellungen gewählt ist; Fortschritt und Ende zeigt die Seite
    signal anNexpaper(string pfade)
    readonly property bool nexpaperGeht: Nexpaper.verbunden && schreibbar && !modell.netz && auswahlAnzahl > 0
    // Wie Dolphin: die Adressen und die gemeinsame Art (gleich, sonst „image/*“ bei gleicher Gruppe, sonst allgemein)
    function teilenEingabe(liste, arten) {
        const gruppen = [...new Set(arten.map(a => a.split("/")[0]))]
        const art = arten.length === 1 ? arten[0]
                  : gruppen.length === 1 && gruppen[0] !== "inode" ? gruppen[0] + "/*" : "application/octet-stream"
        return { urls: Array.from(Ablage.adressen(liste)), mimeType: art }
    }
    // KDE-Dienstmenüs (Konsole, Filelight, „Mit KDiff3 vergleichen“ …) für diese Auswahl, aufgeteilt wie in Dolphin:
    // {oben: [...], aktionen: [...], gruppen: [{titel, eintraege}]}. Wenige stehen direkt im Menü, mehr unter „Aktionen“.
    function dienstmenues(liste, arten) {
        const alle = JSON.parse(Dienstmenues.fuer(arten, liste.length))
        const ohne = alle.filter(a => !a.untermenue)
        const titel = [...new Set(alle.filter(a => a.untermenue).map(a => a.untermenue))]
        const gruppen = titel.map(t => ({ titel: t, eintraege: alle.filter(a => a.untermenue === t) }))
        const wenige = ohne.length <= 3 && gruppen.length === 0
        return {
            oben: ohne.filter(a => a.oben || wenige),
            aktionen: ohne.filter(a => !a.oben && !wenige),
            gruppen: gruppen
        }
    }
    function dienstAusfuehren(kennung, liste, arten) {
        const f = Dienstmenues.ausfuehren(kennung, liste, arten)
        if (f)
            gescheitert(f)
    }
    // Ein Untermenü ein- oder ausblenden (über den Punkt, der es im Menü vertritt)
    function untermenueZeigen(menue, unter, zeigen) {
        for (let k = 0; k < menue.count; k++) {
            const punkt = menue.itemAt(k)
            if (punkt && punkt.subMenu === unter)
                punkt.visible = zeigen
        }
    }
    // Symbole der Dienstmenüs: aus dem Thema oder als Datei
    function themaSymbol(punkt, symbol) {
        punkt.icon.name = symbol.startsWith("/") ? "" : symbol
        punkt.icon.source = symbol.startsWith("/") ? "file://" + symbol : ""
    }

    function teilen(kennung, name) {
        const liste = auswahlListe()
        const arten = JSON.parse(modell.artenVon(liste)).map(a => a.mime)
        teilenLader.active = true
        if (teilenLader.status !== Loader.Ready) {
            gescheitert(qsTr("Teilen geht nicht: KDE Purpose fehlt."))
            return
        }
        teilenLader.item.zeigen(teilenEingabe(liste, arten), kennung, name)
    }

    // Selten gebrauchte Dialoge entstehen erst beim ersten Öffnen (das spart beim Start Zeit)
    function holen(lader) {
        lader.active = true
        return lader.item
    }

    function kurzerOrt(ort) {
        const heim = modell.heim
        return ort === heim ? "~" : ort.startsWith(heim + "/") ? "~" + ort.slice(heim.length) : ort
    }

    // Auswahlrahmen: Anfang in Inhaltskoordinaten der Ansicht, die Auswahl davor (mit Strg bleibt sie), der letzte
    // Mauspunkt (für das Mitrollen am Rand) und das Rechteck, das gezeichnet wird
    property var rahmen: null
    property rect rahmenRechteck: Qt.rect(0, 0, 0, 0)
    property point rahmenPunkt: Qt.point(0, 0)

    function rahmenBeginnen(x, y, dazu) {
        rahmen = { sx: x + ansicht.contentX, sy: y + ansicht.contentY, basis: dazu ? Object.assign({}, auswahl) : {} }
        ansicht.forceActiveFocus()
        rahmenZiehen(x, y)
    }

    function rahmenZiehen(x, y) {
        if (!rahmen)
            return
        rahmenPunkt = Qt.point(x, y)
        const cx = x + ansicht.contentX, cy = y + ansicht.contentY
        const links = Math.min(rahmen.sx, cx), oben = Math.min(rahmen.sy, cy)
        rahmenRechteck = Qt.rect(links, oben, Math.abs(cx - rahmen.sx), Math.abs(cy - rahmen.sy))
        const unten = oben + rahmenRechteck.height, rechts = links + rahmenRechteck.width
        const neu = Object.assign({}, rahmen.basis)
        const n = ansicht.count
        let erste = -1
        if (symbole) {
            const sp = raster.spalten, cw = raster.cellWidth, ch = raster.cellHeight
            const c0 = Math.max(0, Math.floor(links / cw)), c1 = Math.min(sp - 1, Math.floor(rechts / cw))
            const r0 = Math.max(0, Math.floor(oben / ch)), r1 = Math.floor(unten / ch)
            for (let r = r0; r <= r1 && c0 <= c1; r++) {
                const a = r * sp + c0, b = Math.min(n - 1, r * sp + c1)
                if (a > b)
                    break
                for (const p of modell.pfadeZwischen(a, b))
                    neu[p] = true
                if (erste < 0)
                    erste = a
            }
        } else {
            const h = Math.round(Kirigami.Units.gridUnit * 1.6)
            const a = Math.max(0, Math.floor(oben / h)), b = Math.min(n - 1, Math.floor(unten / h))
            if (a <= b && rechts >= 0) {
                for (const p of modell.pfadeZwischen(a, b))
                    neu[p] = true
                erste = a
            }
        }
        auswahl = neu
        auswahlStand++
        if (erste >= 0) {
            aktuellSetzen(erste)
            ankerPfad = aktuellerPfad
        }
        beruehren()
    }

    function rahmenEnde() {
        rahmen = null
    }

    // Am Rand rollt die Ansicht mit, solange der Rahmen gezogen wird
    Timer {
        interval: 30
        repeat: true
        running: wurzel.rahmen !== null
        onTriggered: {
            const v = wurzel.ansicht, y = wurzel.rahmenPunkt.y, rand = Kirigami.Units.gridUnit * 1.5
            const schritt = y < rand ? -(rand - y) : y > v.height - rand ? y - (v.height - rand) : 0
            if (schritt === 0)
                return
            const ganz = v.contentHeight + v.topMargin + v.bottomMargin
            const oben = v.originY - v.topMargin, ganzUnten = Math.max(oben, oben + ganz - v.height)
            v.contentY = Math.max(oben, Math.min(ganzUnten, v.contentY + Math.max(-40, Math.min(40, schritt / 2))))
            wurzel.rahmenZiehen(wurzel.rahmenPunkt.x, wurzel.rahmenPunkt.y)
        }
    }

    // Was ausgewählt ist, mit allen Dateien der Fotos (RAW und JPEG als ein Eintrag): für alles, was mit den Dateien
    // etwas tut. Nur, wo eine Datei je Eintrag gemeint ist (öffnen, vergleichen, umwandeln), nimmt man `gezeigteListe`.
    function auswahlListe() {
        return mitBeidateien(gezeigteListe())
    }
    function gezeigteListe() {
        return Object.keys(auswahl)
    }
    function mitBeidateien(pfade) {
        return modell.fotos_da && pfade.length > 0 ? Array.from(modell.mitBeidateien(pfade)) : pfade
    }
    // „3 Elemente“, „1 Foto, 3 Dateien“ oder „5 Elemente, davon 2 Fotos mit 6 Dateien“
    function umfang(pfade) {
        return modell.fotos_da ? modell.umfang(pfade) : qsTr("1 Element|%Ln Elemente", "", pfade.length)
    }
    // Für einen Satz, der danach weitergeht: der Einschub „davon …“ (Fotos und anderes gemischt) endet mit einem Komma
    function umfangImSatz(pfade) {
        const gemischt = modell.fotos_da && modell.fotosUnter(pfade) > 0
                         && pfade.some(p => modell.fotosUnter([p]) === 0)
        return umfang(pfade) + (gemischt ? "," : "")
    }

    // Die ausgewählten Ordner (für „In neuem Tab öffnen“)
    function ordnerInAuswahl() {
        return auswahlAnzahl > 0 && !modell.papierkorb ? Array.from(modell.nurOrdner(auswahlListe())) : []
    }

    // Mittlere Maustaste auf einem Ordner: in einem neuen Tab
    function mittelklick(punkt) {
        const i = ansicht.indexAt(punkt.x + ansicht.contentX, punkt.y + ansicht.contentY)
        const z = i >= 0 ? ansicht.itemAtIndex(i) : null
        if (z && z.istOrdner && !modell.papierkorb)
            neuerTab(z.pfad)
    }

    // Der Mensch hat selbst etwas ausgewählt: Ein fertiger Auftrag reißt die Auswahl dann nicht mehr an sich
    function beruehren() {
        vonSelbst = ""
        modell.beruehrt++
    }

    function pfadIn(zeile) {
        return zeile >= 0 ? modell.pfadeZwischen(zeile, zeile)[0] || "" : ""
    }

    // Die Zeile, auf der die Tastatur steht
    function aktuellSetzen(zeile) {
        ansicht.currentIndex = zeile
        aktuellerPfad = pfadIn(zeile)
    }

    // Worauf Eingabe, Leertaste und das Menü wirken: der aktuelle Eintrag, wenn er ausgewählt ist, sonst der oberste
    // ausgewählte; ohne Auswahl der, den der Rahmen zeigt. -1: nichts
    function wirkzeile() {
        if (auswahlAnzahl === 0 || auswahl[aktuellerPfad])
            return aktuellerPfad !== "" ? ansicht.currentIndex : -1
        let oben = -1
        for (const p of gezeigteListe()) {
            const z = modell.zeileVon(p)
            if (z >= 0 && (oben < 0 || z < oben))
                oben = z
        }
        return oben
    }

    // „Öffnen“ und die Eingabetaste: alles Ausgewählte. Einen einzelnen Ordner betritt es, mehrere gehen in neuen Tabs
    // auf (wie in Dolphin); viele auf einmal nur nach Rückfrage.
    function auswahlOeffnen() {
        const pfade = gezeigteListe()
        if (dialog && pfade.length > 1) {
            // Im Dialog heißt Eingabe „Diese nehmen“; dafür braucht es eine der Dateien
            const ordner = new Set(modell.nurOrdner(pfade))
            const datei = pfade.find(p => !ordner.has(p))
            modell.aktivieren(datei ? modell.zeileVon(datei) : wirkzeile())
        } else if (pfade.length <= 1) {
            const z = wirkzeile()
            if (z >= 0)
                modell.aktivieren(z)
        } else if (pfade.length >= 10) {
            oeffnenDialog.pfade = pfade
            oeffnenDialog.open()
        } else {
            allesOeffnen(pfade)
        }
    }
    function allesOeffnen(pfade) {
        if (!modell.papierkorb) {
            // Jeder neue Tab kommt gleich neben diesen, also von hinten
            for (const p of Array.from(modell.nurOrdner(pfade)).reverse())
                neuerTab(p)
        }
        modell.dateienOeffnen(pfade)
    }

    function auswaehlen(pfade, dazu) {
        let neu = dazu ? Object.assign({}, auswahl) : {}
        for (const p of pfade)
            neu[p] = true
        auswahl = neu
        auswahlStand++
    }

    function umschalten(pfad) {
        umbenennenBeenden(true, false)
        let neu = Object.assign({}, auswahl)
        if (neu[pfad])
            delete neu[pfad]
        else
            neu[pfad] = true
        auswahl = neu
        auswahlStand++
        beruehren()
    }

    function leeren() {
        umbenennenBeenden(true, false)
        auswahl = {}
        auswahlStand++
        beruehren()
    }

    // Auswahl um Pfade bereinigen, die es nicht mehr gibt
    function bereinigen() {
        if (auswahlAnzahl === 0)
            return
        const weg = modell.fehlende(gezeigteListe())
        if (weg.length === 0)
            return
        const neu = Object.assign({}, auswahl)
        for (const p of weg)
            delete neu[p]
        auswahl = neu
        auswahlStand++
    }

    // Die Tastatur bleibt auf ihrem Eintrag, wo er jetzt auch steht. Gibt es ihn nicht mehr, rückt sie auf den Nachbarn;
    // der bekommt nur den Rahmen und ist nicht ausgewählt.
    function aktuellesNachziehen() {
        if (aktuellerPfad === "") {
            ansicht.currentIndex = -1
            return
        }
        if (pfadIn(ansicht.currentIndex) === aktuellerPfad)
            return
        const da = modell.zeileVon(aktuellerPfad)
        if (da >= 0) {
            ansicht.currentIndex = da
            return
        }
        // Nach dem Entfernen steht die Ansicht schon auf dem Nachbarn; Köpfe und Füller zählen nicht. Kam die Liste ganz
        // neu (Suche), gibt es keinen.
        let z = ganzNeu ? -1 : Math.min(ansicht.currentIndex, ansicht.count - 1)
        while (z >= 0 && modell.istKopf(z))
            z--
        aktuellSetzen(z)
    }

    // Was beim Umbenennen im Feld steht: bei einem Foto aus mehreren Dateien nur der gemeinsame Name, die Endungen bleiben
    function feldName(z) {
        return z.fotozeichen !== "" ? z.name.slice(0, z.name.lastIndexOf(".")) : z.name
    }

    // Umbenennen in der Zeile beenden: übernehmen oder verwerfen
    function umbenennenBeenden(uebernehmen, fokus) {
        const pfad = umbenennPfad, e = umbenennEntwurf
        if (pfad === "")
            return
        // Mit der Eingabetaste: Geht der Name nicht, bleibt das Feld offen, statt das Getippte zu verlieren
        const fehler = uebernehmen && fokus && e && e.text.trim() !== e.name && e.text.trim().length > 0
            ? modell.umbenennenPruefen(pfad, e.text) : ""
        if (fehler !== "") {
            meldung(fehler)
            return
        }
        umbenennPfad = ""
        umbenennEntwurf = null
        if (uebernehmen && e && e.text.trim() !== e.name && e.text.trim().length > 0) {
            modell.umbenennen(pfad, e.text)
            // Wer inzwischen etwas anderes ausgewählt hat, behält es
            if (!(auswahlAnzahl === 1 && auswahl[pfad]))
                beruehren()
        }
        if (fokus)
            ansicht.forceActiveFocus()
    }

    // Ein anderer Ordner oder Tab, vielleicht ganz von selbst (Stick abgezogen): Ein halb getippter Name gilt dann nicht
    function umbenennenVerwerfen() {
        const e = umbenennEntwurf
        const getippt = umbenennPfad !== "" && e && e.text !== e.name
        umbenennenBeenden(false, false)
        if (getippt)
            meldung(qsTr("Umbenennen abgebrochen: „%1“ heißt weiter so.").arg(e.name))
    }

    // Der Fokus ist nicht (mehr) im Feld. Nur wer im selben Ordner woanders hinklickt, übernimmt damit den Namen; nicht,
    // wenn ein Menü darüber aufgeht oder das Fenster in den Hintergrund kommt. In der Liste selbst übernimmt der Klick
    // (Auswahlmaus, leeren). Landet der Fokus sonst dort, war es niemand: Rückt eine Zeile nach, gibt Qt ihn der
    // aktuellen Zeile, und ein Dialog gibt ihn beim Schließen der Liste. Dann geht er zurück ins Feld.
    function umbenennenVerlassen() {
        const feld = umbenennFeld, fenster = Window.window
        if (umbenennPfad !== "" && !visible)
            umbenennenVerwerfen()
        if (umbenennPfad === "" || !feld || feld.activeFocus)
            return
        if (ansicht.activeFocus) {
            feld.forceActiveFocus()
            return
        }
        // Ohne Fokus im Fenster steht ein Menü in einem eigenen Fenster davor (Rechtsklick ins Feld)
        if (!fenster || !fenster.active || !fenster.activeFocusItem)
            return
        for (let p = fenster.activeFocusItem; p; p = p.parent)
            if (p === QQC2.Overlay.overlay)
                return
        umbenennenBeenden(true, false)
    }

    // Tastatur oder Klick auf Zeile `zeile`: mit Umschalt bis zum Anker, mit Strg nur Fokus, sonst nur diese
    function gehe(zeile, umschalt, strg) {
        // Solange ein anderer Ordner lädt, stehen hier noch die Zeilen des vorigen
        if (ansicht.count === 0 || modell.laedt)
            return
        // Wer woanders hingeht, ist mit dem Umbenennen fertig, auch wenn sein Feld gerade aus dem Bild gerollt ist
        umbenennenBeenden(true, false)
        zeile = Math.max(0, Math.min(ansicht.count - 1, zeile))
        // Gruppenköpfe und Füller überspringen, in der Richtung der Bewegung (am Ende zurück)
        if (modell.gruppiert) {
            const schritt = zeile >= ansicht.currentIndex ? 1 : -1
            let z = zeile
            while (z >= 0 && z < ansicht.count && modell.istKopf(z))
                z += schritt
            if (z < 0 || z >= ansicht.count) {
                z = zeile
                while (z >= 0 && z < ansicht.count && modell.istKopf(z))
                    z -= schritt
            }
            if (z < 0 || z >= ansicht.count)
                return
            zeile = z
        }
        const vorher = ansicht.currentIndex
        aktuellSetzen(zeile)
        ansicht.positionViewAtIndex(zeile, ListView.Contain)
        if (umschalt) {
            // Ohne Anker (oder wenn es seine Datei nicht mehr gibt) beginnt es, wo die Tastatur stand
            let anker = ankerPfad !== "" ? modell.zeileVon(ankerPfad) : -1
            if (anker < 0) {
                anker = vorher >= 0 && vorher < ansicht.count && !modell.istKopf(vorher) ? vorher : zeile
                ankerPfad = pfadIn(anker)
            }
            auswaehlen(modell.pfadeZwischen(anker, zeile), strg)
        } else if (!strg) {
            ankerPfad = aktuellerPfad
            auswaehlen([aktuellerPfad], false)
        }
        beruehren()
    }

    function ausschneiden() {
        const pfade = auswahlListe()
        if (pfade.length === 0 || !schreibbar)
            return
        modell.ausschneiden(pfade)
        meldung(qsTr("%1 ausgeschnitten").arg(umfangImSatz(pfade)))
    }

    function umbenennen() {
        // In einer Schublade: nur einzeln, wenn Schublade und Schlüssel es erlauben
        if (inSchublade) {
            if (!schubladeAendern)
                meldung(schubladeNurLesen())
            else
                umbenennenBeginnen()
            return
        }
        // Mehrere ausgewählt: Umbenennen in Serie wie im Finder
        if (schreibbar && auswahlAnzahl > 1 && !modell.papierkorb) {
            // Die Dateien der Fotos nimmt das Modell dazu
            holen(serienLader).zeigen(modell, gezeigteListe())
            return
        }
        if (schreibbar)
            umbenennenBeginnen()
    }

    // Nur, was ausgewählt ist: Der Rahmen der Tastatur allein (nach dem Löschen, nach Strg+Klick) genügt nicht
    function umbenennenBeginnen() {
        if (auswahlAnzahl !== 1) {
            meldung(auswahlAnzahl === 0 ? qsTr("Zum Umbenennen erst etwas auswählen.")
                                        : qsTr("Hier geht Umbenennen nur einzeln."))
            return
        }
        const pfad = gezeigteListe()[0]
        if (pfad !== aktuellerPfad)
            aktuellSetzen(modell.zeileVon(pfad))
        ansicht.positionViewAtIndex(ansicht.currentIndex, ListView.Contain)
        ansicht.forceLayout()
        const eintrag = ansicht.itemAtIndex(ansicht.currentIndex)
        umbenennEntwurf = null
        umbenennGruppe = eintrag ? eintrag.gruppenname : ""
        umbenennPfad = pfad
        beruehren()
    }

    // „Zuletzt verwendet“ zeigt Dateien von überall; der Ordner dahinter ist nicht zu sehen, also entsteht dort nichts
    function hierGehtNichts() {
        if (zuletzt === "")
            return false
        meldung(qsTr("„Zuletzt verwendet“ ist eine Liste und kein Ordner. Öffne erst den Ordner, in den es soll."))
        return true
    }

    function neuerOrdner() {
        if (hierGehtNichts())
            return
        if (inSchublade && !schubladeSchreibbar)
            meldung(schubladeNurLesen())
        if (schreibbar || schubladeSchreibbar) {
            ordnerDialog.vorlage = null
            ordnerDialog.hinein = []
            ordnerDialog.open()
        }
    }

    // Wie Dolphin und Finder („Neuer Ordner mit Auswahl“): Namen erfragen, Ordner anlegen, Auswahl hinein
    function inNeuenOrdner() {
        const pfade = auswahlListe()
        if (!schreibbar || pfade.length === 0 || modell.papierkorb || modell.suche !== "")
            return
        ordnerDialog.vorlage = null
        ordnerDialog.hinein = pfade
        ordnerDialog.open()
    }

    // Neue Datei aus einer Vorlage ({name, dateiname, symbol, datei}); ohne Angabe eine leere Textdatei
    function neueDatei(vorlage) {
        if (!schreibbar || hierGehtNichts())
            return
        ordnerDialog.vorlage = vorlage || JSON.parse(modell.vorlagen())[0]
        ordnerDialog.hinein = []
        ordnerDialog.open()
    }

    function duplizieren() {
        const pfade = auswahlListe()
        if (pfade.length === 0 || modell.papierkorb)
            return
        modell.duplizieren(pfade)
    }

    // Pfade der Auswahl als Text, einer je Zeile
    // Packen und Entpacken (bsdtar); ohne bsdtar stehen die Punkte nicht da
    readonly property bool packenGeht: modell.packenGeht()

    function packenZip() {
        const pfade = auswahlListe()
        if (pfade.length === 0 || !schreibbar || hierGehtNichts())
            return
        modell.packen(pfade, modell.packenVorschlag(gezeigteListe(), "zip"), "zip")
    }

    function packenFragen() {
        const pfade = auswahlListe()
        if (pfade.length === 0 || !schreibbar || hierGehtNichts())
            return
        holen(packLader).zeigen(modell, pfade)
    }

    // Die ausgewählten Archive: neben sich oder (`hinueber`) in den Ordner der anderen Seite
    function entpacken(hinueber) {
        const archive = Array.from(modell.archiveUnter(auswahlListe()))
        if (archive.length === 0 || (hinueber && gegenueber === ""))
            return
        modell.entpacken(archive, hinueber ? gegenueber : "")
    }

    // Bilder umwandeln (Format, Größe); ohne Angabe die Bilder in der Auswahl
    function pdfArt(pfade) {
        const arten = Array.from(pdfauskunft.arten(pfade))
        if (!arten.length || arten.indexOf("") >= 0)
            return ""
        return arten.indexOf("pdf") < 0 ? "bilder" : arten.length === 1 ? "pdf" : "pdfs"
    }
    // Ob „PDF-Seiten bearbeiten“ mit dieser Datei geht (für die Schnellansicht); im Dialog gibt es das nicht
    function pdfSeitenMoeglich(pfad) {
        return !dialog && !modell.netz && !modell.papierkorb && !imArchiv && !inSchublade && pdfauskunft.da()
            && pdfArt([pfad]) === "pdf"
    }
    function bilderUmwandeln(bilder) {
        const liste = bilder || Array.from(Bildwandler.bilderUnter(gezeigteListe()))
        if (liste.length > 0 && schreibbar && !modell.papierkorb && !modell.netz)
            holen(bildLader).zeigen(modell, liste.sort((a, b) => modell.zeileVon(a) - modell.zeileVon(b)))
    }

    // Bilder drehen, `viertel` im Uhrzeigersinn (3: nach links); ohne Angabe die Bilder in der Auswahl. Von RAW und JPEG
    // als einem Foto nur das gezeigte: RAW dreht nexplorer nicht.
    function bilderDrehen(viertel, bilder) {
        const liste = bilder || Array.from(Bildwandler.bilderUnter(gezeigteListe()))
        if (schreibbar && !modell.papierkorb && !modell.netz && liste.length > 0)
            modell.bilderDrehen(liste, viertel)
        else if (liste.length === 0)
            meldung(qsTr("Kein Bild ausgewählt."))
    }

    // In die Sammelablage (der Seitenleiste): nur der Verweis, die Dateien bleiben, wo sie sind
    function sammeln() {
        const pfade = auswahlListe().filter(p => p.startsWith("/"))
        if (pfade.length === 0 || modell.netz || modell.papierkorb)
            return
        const neu = Ablage.hinzufuegen(pfade)
        meldung(neu === 0 ? qsTr("Schon in der Sammelablage.")
                : qsTr("%1 in der Sammelablage; zusammen %2.")
                    .arg(neu === pfade.length ? umfang(pfade) : qsTr("1 Element|%Ln Elemente", "", neu))
                    .arg(Ablage.anzahl))
    }

    function archiveInAuswahl() {
        return auswahlAnzahl > 0 && !modell.papierkorb ? modell.archiveUnter(auswahlListe()).length : 0
    }

    function adresseKopieren() {
        const pfade = auswahlListe()
        if (pfade.length === 0 || modell.papierkorb)
            return
        modell.textKopieren(pfade.join("\n"))
        meldung(pfade.length === 1 ? qsTr("Adresse kopiert: %1").arg(pfade[0])
                : pfade.length > auswahlAnzahl
                ? qsTr("1 Adresse kopiert (%1)|%Ln Adressen kopiert (%1)", "", pfade.length).arg(umfang(pfade))
                : qsTr("1 Adresse kopiert|%Ln Adressen kopiert", "", pfade.length))
    }

    // Die ausgewählten Dateien mit einem bestimmten Programm öffnen
    function oeffnenMit(kennung) {
        const fehler = Programme.starten(kennung, gezeigteListe())
        if (fehler)
            gescheitert(fehler)
    }

    function anderesProgramm() {
        const pfade = gezeigteListe()
        if (pfade.length === 0 || modell.papierkorb)
            return
        holen(programmwahlLader).zeigen(pfade, JSON.parse(modell.artenVon(pfade)))
    }

    // Gibt zurück, ob sie ohne Rückfrage in den Papierkorb gehen
    function wegwerfen() {
        return pfadeWegwerfen(auswahlListe())
    }
    function pfadeWegwerfen(pfade) {
        pfade = mitBeidateien(pfade)
        if (pfade.length === 0)
            return false
        // Was schon im Papierkorb liegt, kann nur noch endgültig weg; Netzlaufwerke und der Arbeitsspeicher (/tmp) haben
        // keinen Papierkorb
        if (!aufApfel && (modell.papierkorb || modell.netz || Auftragsliste.papierkorbFehlt(pfade))) {
            pfadeLoeschenFragen(pfade)
            return false
        }
        modell.wegwerfen(pfade)
        return true
    }

    function zuruecklegen() {
        const pfade = auswahlListe()
        if (pfade.length === 0)
            return
        if (imNetzkorb)
            modell.netzkorbZuruecklegen(pfade)
        else
            modell.zuruecklegen(pfade)
    }
    // Im Papierkorb eines NAS (Ordner `#recycle`)
    readonly property bool imNetzkorb: modell.netzkorb_von !== ""

    // Im Papierkorb gibt es kein Einfügen, Umbenennen, Ausschneiden und keinen neuen Ordner
    // Als Administrator geöffnete Ordner und Archive sind nur zum Ansehen
    readonly property bool schreibbar: !modell.papierkorb && !modell.admin && !imArchiv && !inSchublade && !aufApfel
    // iPhone und iPad: dort ändert nexplorer nichts
    readonly property bool aufApfel: Geraete.nurLesen(modell.ordner)
    // Zeigt den Inhalt eines Archivs (nur lesen; Kopieren holt heraus)
    readonly property bool imArchiv: modell.archiv !== ""
    // Zeigt eine Schublade von nextrans. Hineinlegen und Ordner anlegen erlaubt das Recht an der Schublade;
    // Umbenennen und Löschen braucht dazu einen Schlüssel mit „Lesen und schreiben“ (oder die Anmeldung im Browser).
    readonly property bool inSchublade: modell.schublade > 0
    readonly property bool schubladeSchreibbar: inSchublade && Nextrans.verbunden && modell.schublade_recht !== ""
                                                && modell.schublade_recht !== "read"
    readonly property bool schubladeAendern: schubladeSchreibbar && Nextrans.darf_anlegen
    function schubladeNurLesen() {
        return !Nextrans.verbunden ? qsTr("Nicht mit nextrans verbunden.")
             : modell.schublade_recht === "read" ? qsTr("Diese Schublade ist mit dir nur zum Lesen geteilt.")
             : qsTr("Dafür braucht der Schlüssel „Lesen und schreiben“. Ändere sein Recht in nextrans.")
    }
    // Orte der Schublade herunterladen: nach `ziel` (leer: Downloads)
    // (über den Auftrag des Modells, damit die Seite Fortschritt und Ende zeigt)
    function herunterladen(ziel) {
        const pfade = auswahlListe()
        if (pfade.length > 0)
            modell.schubladeAuftrag("herunterladen", ziel || Nextrans.downloads(), JSON.stringify(pfade))
    }

    function loeschenFragen() {
        pfadeLoeschenFragen(auswahlListe())
    }
    function pfadeLoeschenFragen(pfade) {
        pfade = mitBeidateien(pfade)
        if (pfade.length === 0)
            return
        if (inSchublade && !schubladeAendern) {
            meldung(schubladeNurLesen())
            return
        }
        // Der Versuch sagt, warum es dort nicht geht
        if (aufApfel) {
            modell.wegwerfen(pfade)
            return
        }
        loeschDialog.pfade = pfade
        loeschDialog.wieViel = umfangImSatz(pfade)
        loeschDialog.open()
    }

    function hinueber(verschieben) {
        const pfade = auswahlListe()
        if (pfade.length === 0 || gegenueber === "" || (verschieben && !schreibbar))
            return
        modell.hinueber(pfade, gegenueber, verschieben)
    }

    function kopieren() {
        const pfade = auswahlListe()
        if (pfade.length === 0)
            return
        modell.kopieren(pfade)
        meldung(qsTr("%1 kopiert").arg(umfangImSatz(pfade)))
    }

    Connections {
        target: wurzel.modell
        function onOrdnerChanged() {
            wurzel.umbenennenVerwerfen()
            wurzel.leeren()
            wurzel.ankerPfad = ""
            wurzel.aktuellerPfad = ""
            wurzel.getippterText = ""
            liste.currentIndex = -1
            raster.currentIndex = -1
        }
        // Einmal, wenn die Liste fertig umgestellt ist, nicht je Zeile
        function onListeGesetzt() {
            wurzel.bereinigen()
            if (wurzel.umbenennPfad !== "" && wurzel.modell.zeileVon(wurzel.umbenennPfad) < 0) {
                wurzel.umbenennenBeenden(false, true)
                wurzel.meldung(qsTr("Umbenennen abgebrochen: Die Datei ist nicht mehr in der Liste."))
            }
            wurzel.aktuellesNachziehen()
            wurzel.ganzNeu = false
            // Ist das Feld dabei verschwunden, gleich wieder aufmachen, sonst gehen Tasten verloren
            if (wurzel.umbenennPfad !== "" && !wurzel.umbenennFeld) {
                ansicht.positionViewAtIndex(ansicht.currentIndex, ListView.Contain)
                ansicht.forceLayout()
            }
            wurzel.umbenennenVerlassen()
        }
        function onModelReset() {
            wurzel.ganzNeu = true
            wurzel.datenStand++
        }
        function onDataChanged() {
            wurzel.datenStand++
        }
        function onAuswahlSetzen(pfade) {
            // Wer gerade umbenennt, bleibt dabei
            if (wurzel.umbenennPfad !== "")
                return
            wurzel.auswaehlen(pfade, false)
            const zeile = wurzel.modell.zeileVon(pfade[0])
            if (zeile >= 0) {
                wurzel.aktuellSetzen(zeile)
                wurzel.ankerPfad = wurzel.aktuellerPfad
                ansicht.positionViewAtIndex(zeile, ListView.Contain)
            }
            if (wurzel.menueNachAuswahl) {
                wurzel.menueNachAuswahl = false
                if (zeile >= 0)
                    wurzel.eintragsmenue()
            }
        }
        function onLaedtChanged() {
            wurzel.blass = false
            if (wurzel.modell.laedt)
                blassUhr.restart()
            else
                blassUhr.stop()
            if (wurzel.modell.laedt || !wurzel.ersteNachLaden)
                return
            wurzel.ersteNachLaden = false
            // Die Zeilen kommen erst nach dem Ende des Ladens
            Qt.callLater(() => {
                if (ansicht.count > 0 && Object.keys(wurzel.auswahl).length === 0)
                    wurzel.gehe(0, false, false)
            })
        }
        function onMarkieren(pfad) {
            const zeile = wurzel.modell.zeileVon(pfad)
            // Kommt von selbst (zurück, „Im Ordner anzeigen“): stört niemanden, der gerade umbenennt
            if (zeile >= 0 && wurzel.umbenennPfad === "") {
                wurzel.gehe(zeile, false, false)
                wurzel.vonSelbst = pfad
            }
        }
    }

    // Spaltenköpfe
    Rectangle {
        id: kopf
        anchors { left: parent.left; right: parent.right; top: parent.top }
        visible: !wurzel.symbole && !wurzel.spaltenZeigen
        height: visible ? kopfReihe.implicitHeight : 0
        clip: true
        color: Kirigami.Theme.backgroundColor
        Kirigami.Theme.colorSet: Kirigami.Theme.Header
        Kirigami.Theme.inherit: false

        // Gleiche Ränder und Breiten wie die Zeilen, damit jede Überschrift über ihrer Spalte steht; rollt mit
        RowLayout {
            id: kopfReihe
            anchors { top: parent.top; bottom: parent.bottom }
            x: Kirigami.Units.largeSpacing - liste.contentX
            width: wurzel.detailBreite - 2 * Kirigami.Units.largeSpacing
            spacing: 0

            Spaltenkopf {
                Layout.fillWidth: wurzel.nameBreite === 0
                Layout.preferredWidth: wurzel.nameBreite
                daten: ({ key: "name", text: qsTr("Name"), spalte: 0, breite: -1 })
            }
            Repeater {
                model: wurzel.sichtbareSpalten
                delegate: Spaltenkopf {
                    required property var modelData
                    required property int index
                    daten: modelData
                    fuellt: wurzel.nameBreite > 0 && index === wurzel.sichtbareSpalten.length - 1
                    Layout.fillWidth: fuellt
                    Layout.preferredWidth: wurzel.spaltenBreite(modelData.key)
                }
            }
        }

        // Rechtsklick auf einen freien Teil des Kopfes
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: spaltenMenue.popup()
        }

        Kirigami.Separator {
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        }

        // Spalten ein- und ausblenden, wie bei Dolphin
        Menue {
            id: spaltenMenue
            Instantiator {
                model: wurzel.spaltenArten
                delegate: Menuepunkt {
                    required property var modelData
                    text: modelData.text
                    checkable: true
                    checked: wurzel.spaltenAn.indexOf(modelData.key) >= 0
                    onTriggered: wurzel.spalteUmschalten(modelData.key, checked)
                }
                onObjectAdded: (i, o) => spaltenMenue.insertItem(i, o)
                onObjectRemoved: (i, o) => spaltenMenue.removeItem(o)
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Übliche Breiten")
                icon.source: "image://symbol/undo-2"
                enabled: Object.keys(wurzel.spaltenBreiten).length > 0
                onTriggered: wurzel.spaltenBreiten = ({})
            }
        }
    }

    // Ein Spaltenkopf: Klick sortiert, Rechtsklick wählt Spalten, an der rechten Kante zieht man die Breite
    component Spaltenkopf: Item {
        id: spaltenkopf
        property var daten
        // Die letzte Spalte nimmt den Rest, wenn der Name eine feste Breite hat; ihre Kante zieht man nicht
        property bool fuellt: false
        // Treffer einer Suche stehen erst nach Güte, dann ist keine Spalte die sortierende
        readonly property bool aktiv: wurzel.modell.spalte === daten.spalte && !wurzel.modell.nach_rang
        implicitHeight: Math.round(Kirigami.Units.gridUnit * 1.6)

        Rectangle {
            anchors.fill: parent
            color: Kirigami.Theme.hoverColor
            opacity: kopfMaus.containsMouse ? 0.3 : 0
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: spaltenkopf.daten.key === "name" ? 0 : Kirigami.Units.largeSpacing
            anchors.rightMargin: spaltenkopf.daten.rechts ? Kirigami.Units.largeSpacing : 0
            spacing: Kirigami.Units.smallSpacing
            layoutDirection: spaltenkopf.daten.rechts ? Qt.RightToLeft : Qt.LeftToRight
            QQC2.Label {
                text: spaltenkopf.daten.text
                elide: Text.ElideRight
                font.bold: spaltenkopf.aktiv
                Layout.fillWidth: false
                Layout.maximumWidth: spaltenkopf.width - Kirigami.Units.gridUnit * 1.5
            }
            Symbol {
                visible: spaltenkopf.aktiv
                source: "image://symbol/" + (wurzel.modell.absteigend ? "chevron-down" : "chevron-up")
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
            }
            Item {
                Layout.fillWidth: true
            }
        }
        MouseArea {
            id: kopfMaus
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: maus => {
                if (maus.button === Qt.RightButton)
                    spaltenMenue.popup()
                else
                    wurzel.modell.sortierenNach(spaltenkopf.daten.spalte)
            }
        }
        // Griff an der rechten Kante, wie in Dolphin: nach rechts zieht die Spalte breiter, die übrigen rücken weiter;
        // Doppelklick: wieder die übliche Breite
        MouseArea {
            id: kopfgriff
            visible: !spaltenkopf.fuellt
            width: Kirigami.Units.smallSpacing * 3
            anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
            cursorShape: Qt.SplitHCursor
            hoverEnabled: true
            preventStealing: true
            property real start: 0
            property real anfang: 0
            onPressed: maus => {
                start = mapToItem(null, maus.x, 0).x
                anfang = spaltenkopf.width
            }
            onPositionChanged: maus => {
                if (!pressed)
                    return
                const x = mapToItem(null, maus.x, 0).x
                const kleinste = Kirigami.Units.gridUnit * (spaltenkopf.daten.key === "name" ? 8 : 3)
                wurzel.breiteSetzen(spaltenkopf.daten.key, Math.max(kleinste, anfang + x - start))
            }
            onDoubleClicked: wurzel.breiteSetzen(spaltenkopf.daten.key, 0)

            Ziehzeiger { griff: kopfgriff }
            Rectangle {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                width: 1
                height: parent.height * 0.6
                color: Kirigami.Theme.textColor
                opacity: parent.containsMouse || parent.pressed ? 0.4 : 0.12
            }
        }
    }

    // Spalten davor (nur in der Spaltenansicht)
    ListView {
        id: kette
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: wurzel.kettenBreite
        // Ohne Breite zeichnete sie sonst über den Rand hinaus
        visible: wurzel.spaltenZeigen && wurzel.kettenBreite > 0
        orientation: ListView.Horizontal
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        model: wurzel.spaltenZeigen ? kettenModell : null
        onWidthChanged: if (wurzel.festeKette < 0) Qt.callLater(positionViewAtEnd)
        // Nach dem Rollen auf ganze Spalten, damit keine halbe am Rand steht
        function einrasten() {
            const i = indexAt(contentX, 1), spalte = itemAtIndex(i)
            if (spalte)
                positionViewAtIndex(contentX - spalte.x > spalte.width / 2 ? i + 1 : i, ListView.Beginning)
        }
        onMovementEnded: einrasten()
        QQC2.ScrollBar.horizontal: QQC2.ScrollBar {
            onPressedChanged: if (!pressed) kette.einrasten()
        }

        delegate: Ordnerspalte {
            required property int index
            endungen: wurzel.endungen
            width: wurzel.weiteBei(wurzel.tiefe(ort))
            height: ListView.view.height
            vorbild: wurzel.modell
            // Hervorgehoben ist der Ordner, in dem es weitergeht
            markiert: {
                const naechste = index + 1 < kettenModell.count ? kettenModell.get(index + 1) : null
                return naechste ? naechste.ort : wurzel.modell.ordner
            }
            onGewaehlt: (pfad, rechts) => wurzel.spalteGewaehlt(ort, pfad, rechts)
            onGeoeffnet: (pfad, istOrdner) => wurzel.spalteGeoeffnet(pfad, istOrdner)
            onBreiteZiehen: (px, anfang) => wurzel.breiteZiehen(ort, px, anfang)
            onBreiteFertig: wurzel.breiteFertig()
        }
    }

    QQC2.ScrollView {
        id: listenRahmen
        activeFocusOnTab: false
        anchors { top: kopf.bottom; bottom: parent.bottom }
        x: wurzel.spaltenZeigen ? wurzel.kettenBreite : 0
        width: wurzel.spaltenZeigen ? Math.min(wurzel.spaltenweite, wurzel.width - wurzel.kettenBreite) : wurzel.width
        visible: !wurzel.symbole
        focus: !wurzel.symbole
        opacity: wurzel.blass ? 0.35 : 1

        ListView {
            id: liste
            model: wurzel.modell
            focus: true
            activeFocusOnTab: true
            clip: true
            currentIndex: -1
            keyNavigationEnabled: false
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            // Breiter als das Fenster, wenn die Spalten nicht hineinpassen
            contentWidth: wurzel.spaltenZeigen ? width : wurzel.detailBreite
            flickableDirection: Flickable.AutoFlickIfNeeded
            onContentYChanged: inhaltWecker.restart()
            onHeightChanged: inhaltWecker.restart()
            onCountChanged: inhaltWecker.restart()

            Keys.onPressed: ereignis => wurzel.taste(ereignis)
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Dateien")
            onActiveFocusChanged: if (activeFocus && wurzel.umbenennPfad !== "") Qt.callLater(wurzel.umbenennenVerlassen)

            // Klick auf freie Fläche hebt die Auswahl auf, rechts gibt es das Menü der Fläche
            TapHandler {
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onTapped: (punkt, knopf) => wurzel.getippt(punkt.position, knopf)
            }
            TapHandler {
                acceptedButtons: Qt.MiddleButton
                onTapped: punkt => wurzel.mittelklick(punkt.position)
            }
            // Auf freier Fläche ziehen: ein Auswahlrahmen (mit Strg zur Auswahl dazu)
            DragHandler {
                target: null
                acceptedButtons: Qt.LeftButton
                onActiveChanged: {
                    if (active)
                        wurzel.rahmenBeginnen(centroid.pressPosition.x, centroid.pressPosition.y,
                                              (centroid.modifiers & Qt.ControlModifier) !== 0)
                    else
                        wurzel.rahmenEnde()
                }
                onCentroidChanged: if (active) wurzel.rahmenZiehen(centroid.position.x, centroid.position.y)
            }
            Rectangle {
                visible: wurzel.rahmen !== null && wurzel.ansicht === liste
                x: wurzel.rahmenRechteck.x
                y: wurzel.rahmenRechteck.y
                width: wurzel.rahmenRechteck.width
                height: wurzel.rahmenRechteck.height
                z: 100
                radius: 2
                color: Qt.alpha(Kirigami.Theme.highlightColor, 0.18)
                border.width: 1
                border.color: Kirigami.Theme.highlightColor
            }

            delegate: Item {
                id: zeile

                required property int index
                required property string name
                required property string pfad
                required property bool istOrdner
                required property real groesse
                required property real geaendert
                required property string symbol
                required property string ersatz
                required property string typname
                required property bool versteckt
                required property string herkunft
                required property string schlagworte
                required property real erstellt
                required property real zugriff
                required property string rechte
                required property string besitzer
                required property string gruppe
                required property string ziel
                required property string abmessungen
                required property int tiefe
                required property bool offen
                required property real inhalt
                required property int kopf
                required property int gruppenzahl
                required property bool gruppezu
                required property string gruppenname
                required property string git
                required property string fotozeichen
                required property string fotodateien

                readonly property bool ausgewaehlt: { wurzel.auswahlStand; return wurzel.auswahl[pfad] === true }

                Accessible.role: kopf === 0 ? Accessible.ListItem : Accessible.Heading
                Accessible.name: wurzel.vorlesen(zeile)
                Accessible.selectable: kopf === 0
                Accessible.selected: ausgewaehlt
                Accessible.focusable: kopf === 0
                Accessible.focused: liste.activeFocus && liste.currentIndex === index
                Accessible.onPressAction: if (kopf === 0) wurzel.modell.aktivieren(index)

                width: wurzel.spaltenZeigen ? ListView.view.width : wurzel.detailBreite
                height: kopf === 1 ? kopfzeile.implicitHeight : Math.round(Kirigami.Units.gridUnit * 1.6)

                Gruppenkopf {
                    id: kopfzeile
                    anchors.fill: parent
                    visible: zeile.kopf === 1
                    name: zeile.name
                    anzahl: zeile.gruppenzahl
                    zu: zeile.gruppezu
                    onUmschalten: wurzel.modell.gruppeUmschalten(zeile.name)
                }

                // Nicht die Auswahlmaus fragen: über dem Namen bekäme sie kein Hover (der Inhalt liegt darüber)
                HoverHandler { id: zeilenHover }

                // Jede zweite Zeile leicht abgesetzt: ein Hauch der Textfarbe des Schemas, im Dunkeln heller, im Hellen
                // dunkler (so deutlich wie Dolphins zweite Hintergrundfarbe, egal worauf die Liste liegt)
                Rectangle {
                    anchors.fill: parent
                    visible: zeile.kopf === 0 && (wurzel.streifen && !wurzel.spaltenZeigen
                                                  && (wurzel.modell.gruppiert ? zeile.gruppenzahl : zeile.index) % 2 === 1)
                    color: Qt.alpha(Kirigami.Theme.textColor, 0.04)
                }

                // Ordner ohne gezählten Inhalt (neu zu sehen, geändert, andere Art): zählen lassen
                function inhaltFehlt() {
                    if (istOrdner && inhalt === -1 && wurzel.inhaltGebraucht)
                        inhaltWecker.restart()
                }
                onInhaltChanged: inhaltFehlt()
                Component.onCompleted: inhaltFehlt()
                ListView.onReused: inhaltFehlt()

                Rectangle {
                    visible: zeile.kopf === 0
                    anchors.fill: parent
                    anchors.leftMargin: 2
                    anchors.rightMargin: 2
                    radius: Kirigami.Units.cornerRadius
                    color: Kirigami.Theme.highlightColor
                    opacity: zeile.ausgewaehlt ? 1 : zeilenHover.hovered ? 0.25 : 0
                }
                // Hier steht die Tastatur, auch wenn der Eintrag nicht ausgewählt ist
                Rectangle {
                    visible: zeile.kopf === 0 && liste.currentIndex === zeile.index && liste.activeFocus
                    anchors.fill: parent
                    anchors.leftMargin: 2
                    anchors.rightMargin: 2
                    radius: Kirigami.Units.cornerRadius
                    color: "transparent"
                    border.width: 1
                    border.color: zeile.ausgewaehlt ? Qt.darker(Kirigami.Theme.highlightColor, 1.3)
                                                    : Kirigami.Theme.highlightColor
                }

                // Ordner, auf den gerade etwas abgelegt würde
                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 2
                    anchors.rightMargin: 2
                    radius: Kirigami.Units.cornerRadius
                    visible: zeile.kopf === 0 && (ablage.zeile === zeile.index)
                    color: "transparent"
                    border.width: 2
                    border.color: Kirigami.Theme.highlightColor
                }

                RowLayout {
                    visible: zeile.kopf === 0
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.largeSpacing
                    anchors.rightMargin: Kirigami.Units.largeSpacing
                    spacing: 0
                    opacity: zeile.versteckt ? 0.6 : 1
                    // Über der Auswahlmaus, damit die Schlagworte ihren Tooltip zeigen; Klicks gehen durch, weil hier
                    // nichts die Maus annimmt (außer dem Umbenennfeld, und dann ist die Auswahlmaus aus)
                    z: 1

                    // Baum: eingerückt, Ordner mit Pfeil zum Auf- und Zuklappen
                    Item {
                        visible: wurzel.baumAn
                        Layout.preferredWidth: zeile.tiefe * wurzel.einzug + wurzel.pfeilPlatz
                        Layout.fillHeight: true
                        Symbol {
                            visible: zeile.istOrdner
                            x: zeile.tiefe * wurzel.einzug
                            anchors.verticalCenter: parent.verticalCenter
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            source: "image://symbol/" + (zeile.offen ? "chevron-down" : "chevron-right")
                            opacity: pfeilMaus.containsMouse ? 1 : 0.6
                            MouseArea {
                                id: pfeilMaus
                                anchors.fill: parent
                                anchors.margins: -Kirigami.Units.smallSpacing
                                hoverEnabled: true
                                onClicked: wurzel.modell.aufklappen(zeile.pfad, !zeile.offen)
                            }
                        }
                    }

                    Symbol {
                        source: zeile.symbol
                        fallback: zeile.ersatz || "unknown"
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: implicitWidth
                        Layout.rightMargin: Kirigami.Units.smallSpacing
                    }
                    QQC2.Label {
                        id: nameText
                        Layout.fillWidth: wurzel.nameBreite === 0 || wurzel.spaltenZeigen
                        Layout.preferredWidth: wurzel.spaltenZeigen ? -1
                            : wurzel.nameTextBreite - (wurzel.baumAn ? zeile.tiefe * wurzel.einzug + wurzel.pfeilPlatz : 0)
                        visible: !umbenennFeld.active
                        textFormat: Text.PlainText
                        text: wurzel.anzeigeName(zeile.name, zeile.istOrdner)
                        elide: Text.ElideMiddle
                        color: zeile.ausgewaehlt ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                        // Git: ignoriert blasser, sonst ein Zeichen am Ende des Namens
                        opacity: zeile.git === "I" ? 0.55 : 1
                        rightPadding: (gitZeichen.visible ? gitZeichen.implicitWidth + Kirigami.Units.smallSpacing : 0)
                                    + (fotoZeichen.visible ? fotoZeichen.implicitWidth + Kirigami.Units.smallSpacing : 0)
                        Gitzeichen {
                            id: gitZeichen
                            // Gleich hinter dem Namen; ist er gekürzt, am Rand des Platzes, den rightPadding freihält
                            x: nameText.leftPadding + nameText.contentWidth + Kirigami.Units.smallSpacing
                            anchors.verticalCenter: parent.verticalCenter
                            zeichen: zeile.git
                            ausgewaehlt: zeile.ausgewaehlt
                        }
                        Fotozeichen {
                            id: fotoZeichen
                            x: gitZeichen.x + (gitZeichen.visible ? gitZeichen.width + Kirigami.Units.smallSpacing : 0)
                            anchors.verticalCenter: parent.verticalCenter
                            zeichen: zeile.fotozeichen
                            dateien: zeile.fotodateien
                            ausgewaehlt: zeile.ausgewaehlt
                        }
                    }
                    // Umbenennen direkt in der Zeile (F2): Enter übernimmt, Esc bricht ab, Wegklicken übernimmt
                    Loader {
                        id: umbenennFeld
                        Layout.fillWidth: wurzel.nameBreite === 0 || wurzel.spaltenZeigen
                        Layout.preferredWidth: wurzel.spaltenZeigen ? -1
                            : wurzel.nameTextBreite - (wurzel.baumAn ? zeile.tiefe * wurzel.einzug + wurzel.pfeilPlatz : 0)
                        visible: active
                        // Zeilen im Abbau haben index -1
                        active: zeile.index >= 0 && !wurzel.symbole && wurzel.umbenennPfad !== "" && wurzel.umbenennPfad === zeile.pfad
                                && wurzel.umbenennGruppe === zeile.gruppenname
                        sourceComponent: Umbenennfeld {
                            flaeche: wurzel
                            name: wurzel.feldName(zeile)
                            pfad: zeile.pfad
                            istOrdner: zeile.istOrdner || zeile.fotozeichen !== ""
                        }
                    }
                    Repeater {
                        model: wurzel.sichtbareSpalten
                        delegate: Item {
                            id: zelle
                            required property var modelData
                            required property int index
                            Layout.preferredWidth: wurzel.spaltenBreite(modelData.key)
                            Layout.fillWidth: wurzel.nameBreite > 0 && index === wurzel.sichtbareSpalten.length - 1
                            Layout.fillHeight: true
                            clip: true
                            // Schlagworte als Symbole in ihrer Farbe, der Name im Tooltip
                            Row {
                                visible: zelle.modelData.key === "schlagworte"
                                anchors.verticalCenter: parent.verticalCenter
                                x: Kirigami.Units.largeSpacing
                                spacing: Kirigami.Units.smallSpacing
                                Repeater {
                                    model: zelle.modelData.key === "schlagworte" && zeile.schlagworte
                                           ? zeile.schlagworte.split(",") : []
                                    delegate: Symbol {
                                        required property string modelData
                                        width: Kirigami.Units.iconSizes.small
                                        height: width
                                        source: "image://symbol/" + (wurzel.schlagwortSymbole[modelData] || "tag") + "/"
                                                + (wurzel.schlagwortFarben[modelData] || "#7f8c8d").slice(1)
                                        HoverHandler { id: markenZeiger }
                                        QQC2.ToolTip.visible: markenZeiger.hovered
                                        QQC2.ToolTip.text: modelData
                                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                    }
                                }
                            }
                            QQC2.Label {
                                visible: zelle.modelData.key !== "schlagworte"
                                anchors.fill: parent
                                verticalAlignment: Text.AlignVCenter
                                horizontalAlignment: zelle.modelData.rechts ? Text.AlignRight : Text.AlignLeft
                                leftPadding: Kirigami.Units.largeSpacing
                                rightPadding: zelle.modelData.rechts ? Kirigami.Units.largeSpacing : 0
                                textFormat: Text.PlainText
                                text: visible ? wurzel.zellText(zelle.modelData.key, zeile) : ""
                                font.family: zelle.modelData.key === "rechte" ? "monospace" : Kirigami.Theme.defaultFont.family
                                elide: zelle.modelData.key === "art" && wurzel.mitOrt || zelle.modelData.key === "ziel"
                                       ? Text.ElideMiddle : Text.ElideRight
                                color: zeile.ausgewaehlt ? Kirigami.Theme.highlightedTextColor : Qt.alpha(Kirigami.Theme.textColor, 0.7)
                            }
                        }
                    }
                    // In den Spalten: Ordner führen weiter
                    Symbol {
                        visible: wurzel.spaltenZeigen && zeile.istOrdner
                        source: "image://symbol/chevron-right"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        opacity: 0.55
                        color: zeile.ausgewaehlt ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                    }
                }

                Auswahlmaus {
                    visible: zeile.kopf === 0
                    id: maus
                    anchors.fill: parent
                    enabled: !umbenennFeld.active
                    flaeche: wurzel
                    // Rechts vom Namen beginnt beim Ziehen ein Auswahlrahmen (wie in Dolphin)
                    frei: (x, y) => x > nameText.mapToItem(zeile, Math.min(nameText.contentWidth, nameText.width), 0).x
                                        + Kirigami.Units.largeSpacing
                    index: zeile.index
                    pfad: zeile.pfad
                    ausgewaehlt: zeile.ausgewaehlt
                }
            }
        }
    }

    Spaltengriff {
        visible: wurzel.spaltenZeigen
        anchors { top: parent.top; bottom: parent.bottom }
        x: listenRahmen.x + listenRahmen.width - width
        breite: listenRahmen.width
        onGezogen: px => wurzel.breiteZiehen(wurzel.modell.ordner, px, anfang)
        onLosgelassen: wurzel.breiteFertig()
    }

    // Rechts der aktiven Spalte: Inhalt des ausgewählten Ordners …
    Loader {
        anchors { top: parent.top; bottom: parent.bottom }
        x: listenRahmen.x + listenRahmen.width
        width: !wurzel.vorschauEintrag ? 0
            : Math.max(0, Math.min(wurzel.weiteBei(wurzel.tiefe(wurzel.vorschauEintrag.pfad)), wurzel.width - x))
        active: wurzel.vorschauEintrag !== null && wurzel.vorschauEintrag.istOrdner
        sourceComponent: Ordnerspalte {
            endungen: wurzel.endungen
            ort: wurzel.vorschauEintrag ? wurzel.vorschauEintrag.pfad : ""
            vorbild: wurzel.modell
            onGewaehlt: (pfad, rechts) => wurzel.spalteGewaehlt(ort, pfad, rechts)
            onGeoeffnet: (pfad, istOrdner) => wurzel.spalteGeoeffnet(pfad, istOrdner)
            onBreiteZiehen: (px, anfang) => wurzel.breiteZiehen(ort, px, anfang)
            onBreiteFertig: wurzel.breiteFertig()
        }
    }

    // … oder die Vorschau der ausgewählten Datei, wie im Finder
    Loader {
        id: dateivorschau
        anchors { top: parent.top; bottom: parent.bottom }
        x: listenRahmen.x + listenRahmen.width
        // Der ganze Platz rechts der aktiven Spalte (die Kette rechnet nur mit dem kleinsten)
        width: Math.max(0, wurzel.width - x)
        active: wurzel.vorschauEintrag !== null && !wurzel.vorschauEintrag.istOrdner
        sourceComponent: Vorschauspalte {
            // Die Größe kommt vom Loader; eigene Wunschmaße liefen sonst über den Inhalt im Kreis
            implicitWidth: 0
            implicitHeight: 0
            eintrag: wurzel.vorschauEintrag || ({})
            vorschauen: wurzel.vorschauRechts
            netz: wurzel.modell.netz
            still: wurzel.schnellansichtOffen
            schlagwortFarben: wurzel.schlagwortFarben
            mehr: wurzel.vorschauMehr
            onMehrChanged: wurzel.vorschauMehr = mehr
            onOeffnen: wurzel.modell.oeffnen(eintrag.pfad)
            onAnsehen: wurzel.schnellansichtZeigen()
            onEigenschaftenZeigen: wurzel.eigenschaftenVon(eintrag.pfad)
            modell: wurzel.modell
            onSchlagwortSetzen: (name, an) => wurzel.modell.schlagwort(wurzel.mitBeidateien([eintrag.pfad]), name, an)
            onSchlagwortNeu: wurzel.schlagwortNeu()
        }
    }

    // Symbole mit Vorschaubildern
    QQC2.ScrollView {
        id: rasterRahmen
        activeFocusOnTab: false
        anchors { left: parent.left; right: parent.right; top: kopf.bottom; bottom: parent.bottom }
        visible: wurzel.symbole
        focus: wurzel.symbole
        opacity: wurzel.blass ? 0.35 : 1
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        GridView {
            id: raster
            model: wurzel.symbole ? wurzel.modell : null
            focus: true
            activeFocusOnTab: true
            clip: true
            currentIndex: -1
            keyNavigationEnabled: false
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            leftMargin: Kirigami.Units.smallSpacing
            // Gruppiert beginnt die Liste mit einer Reihe für den ersten Kopf; von ihr ist nur der Kopf (unten) zu sehen
            topMargin: wurzel.modell.gruppiert
                       ? Kirigami.Units.smallSpacing - (cellHeight - Math.round(Kirigami.Units.gridUnit * 2))
                       : Kirigami.Units.smallSpacing

            // Zellen gleichmäßig über die Breite verteilt, damit rechts kein Streifen frei bleibt
            readonly property real wunschbreite: wurzel.symbolgroesse + Kirigami.Units.gridUnit * 2.5
            readonly property real nutzbreite: width - leftMargin - Kirigami.Units.smallSpacing
            readonly property int spalten: Math.max(1, Math.floor(nutzbreite / wunschbreite))
            cellWidth: Math.floor(nutzbreite / spalten)
            cellHeight: wurzel.symbolgroesse + Kirigami.Units.gridUnit * 2.8 + Kirigami.Units.smallSpacing * 3

            Keys.onPressed: ereignis => wurzel.taste(ereignis)
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Dateien")
            onActiveFocusChanged: if (activeFocus && wurzel.umbenennPfad !== "") Qt.callLater(wurzel.umbenennenVerlassen)

            TapHandler {
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onTapped: (punkt, knopf) => wurzel.getippt(punkt.position, knopf)
            }
            TapHandler {
                acceptedButtons: Qt.MiddleButton
                onTapped: punkt => wurzel.mittelklick(punkt.position)
            }
            // Auf freier Fläche ziehen: ein Auswahlrahmen (mit Strg zur Auswahl dazu)
            DragHandler {
                target: null
                acceptedButtons: Qt.LeftButton
                onActiveChanged: {
                    if (active)
                        wurzel.rahmenBeginnen(centroid.pressPosition.x, centroid.pressPosition.y,
                                              (centroid.modifiers & Qt.ControlModifier) !== 0)
                    else
                        wurzel.rahmenEnde()
                }
                onCentroidChanged: if (active) wurzel.rahmenZiehen(centroid.position.x, centroid.position.y)
            }
            Rectangle {
                visible: wurzel.rahmen !== null && wurzel.ansicht === raster
                x: wurzel.rahmenRechteck.x
                y: wurzel.rahmenRechteck.y
                width: wurzel.rahmenRechteck.width
                height: wurzel.rahmenRechteck.height
                z: 100
                radius: 2
                color: Qt.alpha(Kirigami.Theme.highlightColor, 0.18)
                border.width: 1
                border.color: Kirigami.Theme.highlightColor
            }

            // Strg+Mausrad ändert die Größe, je Raste eine Stufe. Feine Mausräder und Touchpads melden viele kleine Stücke.
            WheelHandler {
                property real rest: 0
                acceptedModifiers: Qt.ControlModifier
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                onWheel: rad => {
                    const d = rad.angleDelta.y
                    rest = d * rest < 0 ? d : rest + d
                    const stufen = Math.trunc(rest / 120)
                    rest -= stufen * 120
                    if (stufen !== 0)
                        wurzel.zoomen(stufen)
                }
            }

            delegate: Item {
                id: zelle

                required property int index
                required property string name
                required property string pfad
                required property bool istOrdner
                required property real geaendert
                required property string symbol
                required property string ersatz
                required property bool versteckt
                required property string schlagworte
                required property int kopf
                required property int gruppenzahl
                required property bool gruppezu
                required property string gruppenname
                required property string git
                required property string fotozeichen
                required property string fotodateien

                readonly property bool ausgewaehlt: { wurzel.auswahlStand; return wurzel.auswahl[pfad] === true }

                Accessible.role: kopf === 0 ? Accessible.ListItem : Accessible.Heading
                Accessible.name: wurzel.vorlesen(zelle)
                Accessible.ignored: kopf === 2
                Accessible.selectable: kopf === 0
                Accessible.selected: ausgewaehlt
                Accessible.focusable: kopf === 0
                Accessible.focused: raster.activeFocus && raster.currentIndex === index
                Accessible.onPressAction: if (kopf === 0) wurzel.modell.aktivieren(index)

                HoverHandler { id: zellenHover }

                width: GridView.view.cellWidth
                height: GridView.view.cellHeight

                // Kopf einer Gruppe: steht in der ersten Zelle einer Reihe und reicht über die ganze Breite (die übrigen
                // Zellen der Reihe sind leere Füller), unten in der Zelle, nah an seiner Gruppe
                Gruppenkopf {
                    visible: zelle.kopf === 1
                    z: 3
                    anchors.bottom: parent.bottom
                    width: raster.width - raster.leftMargin - Kirigami.Units.smallSpacing
                    name: zelle.name
                    anzahl: zelle.gruppenzahl
                    zu: zelle.gruppezu
                    onUmschalten: wurzel.modell.gruppeUmschalten(zelle.name)
                }

                // Hintergrund nur so groß wie Symbol und Name, nicht die ganze Zelle
                Rectangle {
                    visible: zelle.kopf === 0
                    id: grund
                    anchors.fill: parent
                    anchors.margins: Kirigami.Units.smallSpacing / 2
                    radius: Kirigami.Units.cornerRadius
                    color: Kirigami.Theme.highlightColor
                    // Unter der Maus nur, wenn ein Klick dort auch auswählt (auf Bild oder Name; daneben ist frei)
                    opacity: zelle.ausgewaehlt ? 1
                             : zellenHover.hovered && !zellenMaus.frei(zellenHover.point.position.x,
                                                                        zellenHover.point.position.y) ? 0.25 : 0
                }
                // Hier steht die Tastatur, auch wenn der Eintrag nicht ausgewählt ist
                Rectangle {
                    anchors.fill: grund
                    radius: grund.radius
                    visible: zelle.kopf === 0 && raster.currentIndex === zelle.index && raster.activeFocus
                    color: "transparent"
                    border.width: 1
                    border.color: zelle.ausgewaehlt ? Qt.darker(Kirigami.Theme.highlightColor, 1.3)
                                                    : Kirigami.Theme.highlightColor
                }
                Rectangle {
                    anchors.fill: grund
                    radius: grund.radius
                    visible: zelle.kopf === 0 && (ablage.zeile === zelle.index)
                    color: "transparent"
                    border.width: 2
                    border.color: Kirigami.Theme.highlightColor
                }

                Item {
                    visible: zelle.kopf === 0
                    id: bildflaeche
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: parent.top
                    anchors.topMargin: Kirigami.Units.smallSpacing * 1.5
                    width: wurzel.symbolgroesse
                    height: wurzel.symbolgroesse
                    opacity: zelle.versteckt ? 0.6 : 1

                    Image {
                        id: vorschau
                        anchors.fill: parent
                        fillMode: Image.PreserveAspectFit
                        asynchronous: true
                        retainWhileLoading: true
                        // Die Zeit vorne macht ein geändertes Bild zu einer neuen Adresse
                        source: zelle.istOrdner || !wurzel.vorschauen ? ""
                            : "image://vorschau/" + (wurzel.vorschauenNetz ? "netz" : "") + Math.floor(zelle.geaendert) + "-" + Bildwandler.fassung(zelle.pfad, Bildwandler.stand)
                              + "/" + encodeURIComponent(zelle.pfad)
                        sourceSize.width: Math.ceil(wurzel.symbolgroesse * Screen.devicePixelRatio)
                        sourceSize.height: Math.ceil(wurzel.symbolgroesse * Screen.devicePixelRatio)
                        readonly property bool da: status === Image.Ready && implicitWidth > 1
                        visible: da
                    }
                    Symbol {
                        anchors.fill: parent
                        visible: !vorschau.da
                        source: zelle.symbol
                        fallback: zelle.ersatz || "unknown"
                    }
                    // Schlagworte als Plakette unten rechts am Symbol
                    Schlagwortpunkte {
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        namen: zelle.schlagworte
                        farben: wurzel.schlagwortFarben
                        groesse: Math.round(Kirigami.Units.gridUnit * 0.75)
                        rand: zelle.ausgewaehlt ? Kirigami.Theme.highlightColor : Kirigami.Theme.backgroundColor
                    }
                    // Git-Zustand oben rechts am Symbol
                    Gitzeichen {
                        anchors.right: parent.right
                        anchors.top: parent.top
                        plakette: true
                        zeichen: zelle.git
                        ausgewaehlt: zelle.ausgewaehlt
                    }
                    // Foto aus mehreren Dateien unten links
                    Fotozeichen {
                        anchors.left: parent.left
                        anchors.bottom: parent.bottom
                        plakette: true
                        zeichen: zelle.fotozeichen
                        dateien: zelle.fotodateien
                        ausgewaehlt: zelle.ausgewaehlt
                    }
                }

                QQC2.Label {
                    id: zellenName
                    anchors { left: parent.left; right: parent.right; top: bildflaeche.bottom }
                    anchors.margins: Kirigami.Units.smallSpacing
                    visible: zelle.kopf === 0 && (!zellenUmbenennen.active)
                    textFormat: Text.PlainText
                    text: wurzel.anzeigeName(zelle.name, zelle.istOrdner)
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideMiddle
                    opacity: zelle.versteckt || zelle.git === "I" ? 0.6 : 1
                    color: zelle.ausgewaehlt ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                }

                Auswahlmaus {
                    visible: zelle.kopf === 0
                    id: zellenMaus
                    anchors.fill: parent
                    enabled: !zellenUmbenennen.active
                    flaeche: wurzel
                    // Frei ist, was weder Bild noch Name ist
                    frei: (x, y) => {
                        const b = bildflaeche
                        if (x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height)
                            return false
                        const t = zellenName
                        const tb = Math.min(t.contentWidth, t.width)
                        const tx = t.x + (t.width - tb) / 2
                        return !(x >= tx - 4 && x <= tx + tb + 4 && y >= t.y - 2 && y <= t.y + t.contentHeight + 4)
                    }
                    index: zelle.index
                    pfad: zelle.pfad
                    ausgewaehlt: zelle.ausgewaehlt
                }

                Loader {
                    visible: zelle.kopf === 0
                    id: zellenUmbenennen
                    anchors { left: parent.left; right: parent.right; top: bildflaeche.bottom }
                    anchors.margins: Kirigami.Units.smallSpacing / 2
                    active: zelle.index >= 0 && wurzel.symbole && wurzel.umbenennPfad !== "" && wurzel.umbenennPfad === zelle.pfad
                            && wurzel.umbenennGruppe === zelle.gruppenname
                    z: 1
                    sourceComponent: Umbenennfeld {
                        flaeche: wurzel
                        name: wurzel.feldName(zelle)
                        pfad: zelle.pfad
                        istOrdner: zelle.istOrdner || zelle.fotozeichen !== ""
                        horizontalAlignment: Text.AlignHCenter
                    }
                }
            }
        }
    }

    // Solange ein anderer Ordner lädt, stehen noch die Zeilen des vorigen da. Sie nehmen nichts mehr an (sonst öffnet
    // oder löscht ein schneller Klick eine Datei von dort), und dauert es länger, werden sie blass.
    property bool blass: false
    Timer {
        id: blassUhr
        interval: 300
        onTriggered: wurzel.blass = wurzel.modell.laedt
    }
    MouseArea {
        anchors.fill: wurzel.symbole ? rasterRahmen : listenRahmen
        enabled: wurzel.modell.laedt
        visible: enabled
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        onWheel: rad => rad.accepted = true
    }

    // Dateien von außen (oder aus dieser Liste auf einen Ordner) ablegen; fragt wie Dolphin, ob kopieren oder verschieben
    DropArea {
        id: ablage
        anchors { left: parent.left; right: parent.right; top: kopf.bottom; bottom: parent.bottom }
        keys: ["text/uri-list"]
        enabled: wurzel.schreibbar || wurzel.schubladeSchreibbar || wurzel.dialog
        property int zeile: -1
        // Von außen in den Dialog gezogen: Er springt dorthin, statt etwas zu bewegen, egal, was darunter liegt
        property bool springt: false

        function ordnerZeile(x, y) {
            if (springt || (!wurzel.schreibbar && !wurzel.schubladeSchreibbar))
                return -1
            const p = mapToItem(wurzel.ansicht, x, y)
            const i = ansicht.indexAt(p.x + ansicht.contentX, p.y + ansicht.contentY)
            const element = i >= 0 ? ansicht.itemAtIndex(i) : null
            return element && element.istOrdner && !wurzel.modell.laedt ? i : -1
        }

        // Kurz über einem Ordner warten: Er geht auf, im Baum klappt er auf (wie im Finder)
        readonly property string wartetAuf: {
            const element = zeile >= 0 && containsDrag ? ansicht.itemAtIndex(zeile) : null
            return element ? element.pfad : ""
        }
        onWartetAufChanged: wartetAuf !== "" && wurzel.aufspringen ? aufspringUhr.restart() : aufspringUhr.stop()
        Timer {
            id: aufspringUhr
            interval: 1000
            onTriggered: {
                const pfad = ablage.wartetAuf
                if (pfad === "" || wurzel.modell.laedt)
                    return
                ablage.zeile = -1
                if (wurzel.baumAn)
                    wurzel.modell.aufklappen(pfad, true)
                else
                    wurzel.modell.oeffnen(pfad)
            }
        }

        onEntered: springt = wurzel.dialog && !Dateiwahl.ziehtSelbst()
        onPositionChanged: ziehen => {
            zeile = ordnerZeile(ziehen.x, ziehen.y)
            ziehen.accept(Qt.CopyAction)
        }
        onExited: zeile = -1
        onDropped: ablegen => {
            if (wurzel.spaltenZeigen && (ablegen.x < listenRahmen.x || ablegen.x > listenRahmen.x + listenRahmen.width)) {
                zeile = -1
                ablegen.accept(Qt.IgnoreAction)
                return
            }
            const i = ordnerZeile(ablegen.x, ablegen.y)
            zeile = -1
            const ziel = i >= 0 ? ansicht.itemAtIndex(i).pfad : wurzel.modell.ordner
            const uris = Array.from(ablegen.urls, u => u.toString())
            if (springt && uris.length > 0) {
                ablegen.accept(Qt.CopyAction)
                wurzel.hineingezogen(uris)
                return
            }
            if (uris.length === 0 || wurzel.modell.schonDort(uris, ziel) || (i < 0 && wurzel.hierGehtNichts())) {
                ablegen.accept(Qt.IgnoreAction)
                return
            }
            // Wir übernehmen die Arbeit selbst; der Quelle reicht „kopiert“, damit sie nichts löscht
            ablegen.accept(Qt.CopyAction)
            // In eine Schublade gibt es nur eins: hochladen. Und wer nur eine Kopie anbietet (Seiten aus dem PDF-Fenster,
            // Dateien aus einem Archiv), bekommt keine Frage
            if (wurzel.inSchublade || ablegen.supportedActions === Qt.CopyAction) {
                wurzel.modell.ablegen(uris, ziel, false)
                return
            }
            wurzel.ablageZeigen(uris, ziel)
        }
    }

    Loader {
        id: ablageLader
        active: false
        sourceComponent: Menue {
            id: ablageMenue
            property var uris: []
            property string ziel: ""
            Menuepunkt {
                text: qsTr("Hierher verschieben")
                icon.source: "image://symbol/move-right"
                onTriggered: wurzel.modell.ablegen(ablageMenue.uris, ablageMenue.ziel, true)
            }
            Menuepunkt {
                text: qsTr("Hierher kopieren")
                icon.source: "image://symbol/copy"
                onTriggered: wurzel.modell.ablegen(ablageMenue.uris, ablageMenue.ziel, false)
            }
            Menuepunkt {
                text: qsTr("Hierher verknüpfen")
                icon.source: "image://symbol/link"
                visible: !ablageMenue.ziel.startsWith("nextrans:")
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.verknuepfen(ablageMenue.uris, ablageMenue.ziel)
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
            }
        }
    }

    // In einer Schublade: was nextrans kann (die Dateien liegen auf dem Server)
    Loader {
        id: schubladenLader
        active: false
        sourceComponent: Menue {
            id: schubladenMenue
            Menuepunkt {
                text: qsTr("Öffnen")
                icon.source: "image://symbol/folder-open"
                onTriggered: wurzel.auswahlOeffnen()
            }
            Menuepunkt {
                text: qsTr("Herunterladen")
                icon.source: "image://symbol/download"
                onTriggered: wurzel.herunterladen("")
            }
            Menuepunkt {
                visible: wurzel.gegenueber !== "" && !wurzel.gegenueber.startsWith("nextrans:")
                text: qsTr("In den anderen Bereich herunterladen")
                kuerzel: "Umschalt+F5"
                icon.source: "image://symbol/move-right"
                onTriggered: wurzel.herunterladen(wurzel.gegenueber)
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Umbenennen …")
                kuerzel: "F2"
                icon.source: "image://symbol/pencil"
                enabled: wurzel.schubladeAendern && wurzel.auswahlAnzahl <= 1
                onTriggered: wurzel.umbenennen()
            }
            Menuepunkt {
                text: qsTr("Löschen …")
                kuerzel: "Entf"
                icon.source: "image://symbol/circle-x"
                enabled: wurzel.schubladeAendern
                onTriggered: wurzel.loeschenFragen()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Link für Gäste kopieren")
                icon.source: "image://symbol/link"
                visible: wurzel.modell.schublade_recht === "owner"
                onTriggered: wurzel.gastlinkKopieren()
            }
            Menuepunkt {
                text: qsTr("In nextrans öffnen")
                icon.source: "qrc:/symbole/nextrans.svg"
                onTriggered: Qt.openUrlExternally(Nextrans.schubladeAdresse(wurzel.modell.schublade))
            }
        }
    }

    Loader {
        id: schubladenFlaechenLader
        active: false
        sourceComponent: Menue {
            id: schubladenFlaeche
            property bool einfuegbar: false
            onAboutToShow: einfuegbar = wurzel.schubladeSchreibbar && wurzel.einfuegeArtLesen() !== ""
            Menuepunkt {
                text: qsTr("Neuer Ordner …")
                kuerzel: "Strg+Umschalt+N"
                icon.source: "image://symbol/folder-plus"
                enabled: wurzel.schubladeSchreibbar
                onTriggered: wurzel.neuerOrdner()
            }
            Menuepunkt {
                text: qsTr("Einfügen (hochladen)")
                kuerzel: "Strg+V"
                icon.source: "image://symbol/clipboard-paste"
                enabled: schubladenFlaeche.einfuegbar
                onTriggered: wurzel.modell.einfuegen()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Link für Gäste kopieren")
                icon.source: "image://symbol/link"
                visible: wurzel.modell.schublade_recht === "owner"
                onTriggered: wurzel.gastlinkKopieren()
            }
            Menuepunkt {
                text: qsTr("In nextrans öffnen")
                icon.source: "qrc:/symbole/nextrans.svg"
                onTriggered: Qt.openUrlExternally(Nextrans.schubladeAdresse(wurzel.modell.schublade))
            }
            Menuepunkt {
                text: qsTr("Neu laden")
                kuerzel: "F5"
                icon.source: "image://symbol/refresh-cw"
                onTriggered: wurzel.modell.neuLaden()
            }
        }
    }

    // Den Link für Gäste der gezeigten Schublade in die Zwischenablage (nextrans legt ihn an, wenn es keinen gibt)
    property bool gastlinkWartet: false
    function gastlinkKopieren() {
        gastlinkWartet = true
        Nextrans.gastlinkHolen(modell.schublade)
    }
    Connections {
        target: Nextrans
        enabled: wurzel.gastlinkWartet
        function onGastlink(adresse, fehler) {
            wurzel.gastlinkWartet = false
            if (fehler !== "") {
                wurzel.gescheitert(fehler)
                return
            }
            wurzel.modell.textKopieren(adresse)
            wurzel.meldung(qsTr("Link für Gäste kopiert: %1").arg(adresse))
        }
    }

    Loader {
        id: korbLader
        active: false
        sourceComponent: Menue {
            id: korbMenue
            Menuepunkt {
                text: qsTr("Zurücklegen")
                icon.source: "image://symbol/undo-2"
                onTriggered: wurzel.zuruecklegen()
            }
            Menuepunkt {
                text: qsTr("Kopieren")
                kuerzel: "Strg+C"
                icon.source: "image://symbol/copy"
                onTriggered: wurzel.kopieren()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Endgültig löschen …")
                kuerzel: "Umschalt+Entf"
                icon.source: "image://symbol/circle-x"
                onTriggered: wurzel.loeschenFragen()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Eigenschaften")
                kuerzel: "Alt+Eingabe"
                icon.source: "image://symbol/info"
                onTriggered: wurzel.eigenschaftenZeigen()
            }
        }
    }

    Loader {
        id: korbFlaechenLader
        active: false
        sourceComponent: Menue {
            id: korbFlaechenMenue
            Menuepunkt {
                text: qsTr("Papierkorb leeren …")
                icon.source: "image://symbol/trash-2"
                enabled: ansicht.count > 0
                onTriggered: leerenDialog.open()
            }
        }
    }

    Frage {
        id: leerenDialog
        zeichen: "trash-2"
        gefahr: true
        titel: qsTr("Papierkorb leeren?")
        text: qsTr("Alles im Papierkorb wird gelöscht. Das lässt sich nicht rückgängig machen.")
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Papierkorb leeren")
                icon.source: "image://symbol/trash-2"
                onTriggered: {
                    wurzel.modell.papierkorbLeeren()
                    leerenDialog.close()
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: leerenDialog.close()
            }
        ]
        onClosed: ansicht.forceActiveFocus()
    }

    function allesAuswaehlen() {
        if (modell.laedt)
            return
        auswaehlen(modell.pfadeZwischen(0, ansicht.count - 1), false)
        beruehren()
    }

    function auswahlUmkehren() {
        if (modell.laedt)
            return
        const vorher = auswahl
        auswaehlen(modell.pfadeZwischen(0, ansicht.count - 1).filter(p => !vorher[p]), false)
        beruehren()
    }

    // Nach Muster auswählen (Musterauswahl.qml). `art`: 0 genau diese, 1 zur Auswahl dazu, 2 abwählen
    function musterZeigen() {
        if (!modell.laedt && !einzeln)
            holen(musterLader).zeigen()
    }
    function musterAnwenden(muster, art) {
        const treffer = modell.musterTreffer(muster)
        if (art === 2) {
            const neu = Object.assign({}, auswahl)
            for (const p of treffer)
                delete neu[p]
            auswaehlen(Object.keys(neu), false)
        } else {
            auswaehlen(treffer, art === 1)
        }
        beruehren()
    }
    // Alles, was von derselben Art ist wie das Ausgewählte (Rechtsklick)
    function gleicheArtAuswaehlen() {
        auswaehlen(modell.gleicheArt(auswahlListe()), false)
        beruehren()
    }
    Loader {
        id: musterLader
        active: false
        sourceComponent: Component {
            Musterauswahl {
                liste: wurzel
            }
        }
    }

    function schnellansichtZeigen() {
        const z = wirkzeile()
        if (z < 0)
            return
        if (z !== ansicht.currentIndex)
            aktuellSetzen(z)
        holen(schnellansichtLader).umschalten(z)
    }

    function papierkorbLeeren() {
        leerenDialog.open()
    }

    // Das Menü im Dialog: was man beim Öffnen und Speichern braucht, und Dateien ordnen wie im Fenster (ohne Öffnen
    // mit, Teilen, Schlagworte, Packen und die Dienstmenüs)
    Loader {
        id: dialogMenueLader
        active: false
        sourceComponent: Menue {
            id: dialogMenue
            property bool einfuegbar: false
            readonly property bool mitAuswahl: wurzel.auswahlAnzahl > 0
            // Nicht im Papierkorb, in Archiven und in Schubladen
            readonly property bool ordnen: wurzel.schreibbar
            onAboutToShow: einfuegbar = wurzel.schreibbar && wurzel.einfuegeArtLesen() !== ""
            // Mit der Tastatur geöffnet, gäbe Qt den Fokus sonst dem Namensfeld zurück statt der Liste
            onClosed: {
                if (wurzel.umbenennPfad !== "")
                    return
                for (let p = wurzel.Window.activeFocusItem; p; p = p.parent)
                    if (p === QQC2.Overlay.overlay)
                        return
                ansicht.forceActiveFocus()
            }
            Menuepunkt {
                text: qsTr("Neuer Ordner …")
                kuerzel: "Strg+Umschalt+N"
                icon.source: "image://symbol/folder-plus"
                enabled: wurzel.schreibbar && !wurzel.modell.suche
                onTriggered: wurzel.neuerOrdner()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Ausschneiden")
                kuerzel: "Strg+X"
                icon.source: "image://symbol/scissors"
                enabled: dialogMenue.ordnen && dialogMenue.mitAuswahl
                onTriggered: wurzel.ausschneiden()
            }
            Menuepunkt {
                text: qsTr("Kopieren")
                kuerzel: "Strg+C"
                icon.source: "image://symbol/copy"
                enabled: dialogMenue.mitAuswahl
                onTriggered: wurzel.kopieren()
            }
            Menuepunkt {
                text: wurzel.einfuegeText
                kuerzel: "Strg+V"
                icon.source: "image://symbol/clipboard-paste"
                enabled: dialogMenue.einfuegbar
                onTriggered: wurzel.modell.einfuegen()
            }
            Menuepunkt {
                text: qsTr("Hier duplizieren")
                kuerzel: "Strg+D"
                icon.source: "image://symbol/copy-plus"
                enabled: dialogMenue.ordnen && dialogMenue.mitAuswahl
                onTriggered: wurzel.duplizieren()
            }
            Menuepunkt {
                text: qsTr("In neuen Ordner verschieben …")
                kuerzel: "Strg+Alt+M"
                icon.source: "image://symbol/folder-input"
                enabled: dialogMenue.ordnen && dialogMenue.mitAuswahl && wurzel.modell.suche === ""
                onTriggered: wurzel.inNeuenOrdner()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Umbenennen")
                kuerzel: "F2"
                icon.source: "image://symbol/pencil"
                enabled: wurzel.schreibbar && wurzel.auswahlAnzahl === 1
                onTriggered: wurzel.umbenennen()
            }
            Menuepunkt {
                text: qsTr("In den Papierkorb werfen")
                kuerzel: "Entf"
                icon.source: "image://symbol/trash-2"
                visible: !wurzel.modell.netz && !wurzel.menueUmschalt
                height: visible ? implicitHeight : 0
                enabled: wurzel.schreibbar && dialogMenue.mitAuswahl
                onTriggered: wurzel.wegwerfen()
            }
            Menuepunkt {
                text: qsTr("Endgültig löschen …")
                kuerzel: "Umschalt+Entf"
                icon.source: "image://symbol/circle-x"
                visible: wurzel.modell.netz || wurzel.menueUmschalt
                height: visible ? implicitHeight : 0
                enabled: wurzel.schreibbar && dialogMenue.mitAuswahl
                onTriggered: wurzel.loeschenFragen()
            }
            Menuetrenner {}
            Menuepunkt {
                text: Auftragsliste.kannRueckgaengig ? qsTr("Rückgängig: %1").arg(Auftragsliste.rueckgaengigText)
                                                     : qsTr("Rückgängig")
                kuerzel: "Strg+Z"
                icon.source: "image://symbol/undo-2"
                enabled: Auftragsliste.kannRueckgaengig
                onTriggered: wurzel.modell.rueckgaengig()
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Schnellansicht")
                kuerzel: "Leertaste"
                icon.source: "image://symbol/eye"
                enabled: wurzel.auswahlAnzahl > 0 || wurzel.aktuellerPfad !== ""
                onTriggered: wurzel.schnellansichtZeigen()
            }
            Menuepunkt {
                text: qsTr("Versteckte Dateien zeigen")
                icon.source: "image://symbol/eye-off"
                checkable: true
                checked: wurzel.modell.versteckte
                onTriggered: wurzel.versteckteUmschalten()
            }
        }
    }

    // Was Einfügen gerade täte (Ordnermodell::einfuegeArt); nachgesehen, wenn ein Menü aufgeht
    property string einfuegeArt: ""
    readonly property string einfuegeText: einfuegeArt === "text" ? qsTr("Text als Datei einfügen")
                                         : einfuegeArt === "bild" ? qsTr("Bild als Datei einfügen") : qsTr("Einfügen")
    function einfuegeArtLesen() {
        einfuegeArt = modell.einfuegeArt()
        return einfuegeArt
    }

    // Abgelegtes von außen (etwa auf einen Favoriten) nach `ziel`: fragt wie beim Ablegen auf einen Ordner
    function ablegenFragen(uris, ziel) {
        if (uris.length === 0 || modell.schonDort(uris, ziel))
            return false
        ablageZeigen(uris, ziel)
        return true
    }
    function ablageZeigen(uris, ziel) {
        const menue = menueVon(ablageLader)
        menue.uris = uris
        menue.ziel = ziel
        Qt.callLater(() => menue.popup(wurzel))
    }

    Loader {
        id: zeilenLader
        active: false
        sourceComponent: Menue {
            id: zeilenMenue
            // Wie viele der ausgewählten Einträge Ordner sind (für „Symbol ändern“)
            property int ordner: 0
            // Programme für „Öffnen mit“: [{kennung, name, symbol, standard}]
            property var programme: []
            property bool einfuegbar: false
            // Archive in der Auswahl (zum Entpacken)
            property int archive: 0
            // Fotos aus mehreren Dateien in der Auswahl, und ob dort gerade eines einzeln gezeigt wird
            property int fotos: 0
            property bool einzeln: false
            // Bilder in der Auswahl (zum Umwandeln)
            property var bilder: []
            // Für die Dienstmenüs: Arten der Auswahl und was passt
            property var arten: []
            property var dienste: ({ oben: [], aktionen: [], gruppen: [] })
            // Ein einzelnes Bild, das Plasma als Hintergrund nimmt
            property bool hintergrund: false
            // Ob es von dem einen ausgewählten Eintrag Schnappschüsse gibt
            property bool fassungen: false
            // Aus der Auswahl lässt sich eine PDF machen: "" nein, "pdf" eine PDF, "pdfs" mehrere, "bilder" nur Bilder
            property string pdf: ""
            onAboutToShow: {
                einfuegbar = wurzel.schreibbar && wurzel.einfuegeArtLesen() === "dateien"
                const liste = wurzel.gezeigteListe()
                fotos = wurzel.modell.fotosUnter(liste)
                einzeln = wurzel.modell.einzelnGezeigt(liste)
                archive = wurzel.modell.netz ? 0 : wurzel.modell.archiveUnter(liste).length
                bilder = wurzel.modell.netz || wurzel.modell.papierkorb ? [] : Array.from(Bildwandler.bilderUnter(liste))
                ordner = wurzel.modell.netz ? 0 : wurzel.modell.ordnerUnter(liste)
                const arten = JSON.parse(wurzel.modell.artenVon(liste)).map(a => a.mime)
                programme = JSON.parse(Programme.fuer(arten))
                zeilenMenue.arten = arten
                const lokal = !wurzel.modell.netz && !wurzel.modell.papierkorb && !wurzel.imArchiv
                if (lokal) {
                    // Geteilt wird ein Foto mit allen seinen Dateien
                    const alle = wurzel.auswahlListe()
                    wurzel.teilenVorbereiten(alle, fotos > 0 ? JSON.parse(wurzel.modell.artenVon(alle)).map(a => a.mime) : arten)
                }
                dienste = lokal ? wurzel.dienstmenues(liste, arten) : { oben: [], aktionen: [], gruppen: [] }
                fassungen = lokal && liste.length === 1 && fassungsauskunft.moeglich(liste[0])
                pdf = lokal && pdfauskunft.da() ? wurzel.pdfArt(liste) : ""
                hintergrund = lokal && liste.length === 1 && arten.length === 1 && Dienstmenues.hintergrundMoeglich(arten[0])
                wurzel.untermenueZeigen(zeilenMenue, hintergrundMenue, hintergrund)
                // Programme brauchen echte Dateien; aus dem Archiv öffnet „Öffnen“ eine herausgeholte Kopie
                wurzel.untermenueZeigen(zeilenMenue, oeffnenMitMenue, !wurzel.imArchiv)
                wurzel.untermenueZeigen(zeilenMenue, aktionenMenue, dienste.aktionen.length + dienste.gruppen.length > 0)
                const packbar = wurzel.packenGeht && wurzel.schreibbar && !wurzel.modell.netz && !wurzel.zuletzt
                wurzel.untermenueZeigen(zeilenMenue, komprimierenMenue, packbar)
            }
            Menuepunkt {
                text: qsTr("Öffnen")
                kuerzel: "Eingabe"
                icon.source: "image://symbol/external-link"
                onTriggered: wurzel.auswahlOeffnen()
            }
            // Ein Archiv wie einen Ordner betreten (Doppelklick tut dasselbe; zu Ark führt „Öffnen mit“)
            Menuepunkt {
                text: qsTr("Als Ordner öffnen")
                icon.source: "image://symbol/package-open"
                visible: zeilenMenue.archive === 1 && wurzel.auswahlAnzahl === 1 && !wurzel.modell.papierkorb
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.alsOrdnerOeffnen(wurzel.gezeigteListe()[0])
            }
            Menuepunkt {
                text: qsTr("In neuem Tab öffnen")
                icon.source: "image://symbol/square-plus"
                visible: zeilenMenue.ordner > 0 && !wurzel.modell.papierkorb
                height: visible ? implicitHeight : 0
                onTriggered: { for (const p of wurzel.ordnerInAuswahl()) wurzel.neuerTab(p) }
            }
            Menue {
                id: oeffnenMitMenue
                title: qsTr("Öffnen mit")
                icon.source: "image://symbol/app-window"
                Instantiator {
                    model: zeilenMenue.programme
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData.standard ? qsTr("%1 (Standard)").arg(modelData.name) : modelData.name
                        // Symbole der Programme kommen aus dem Thema oder als Datei
                        icon.name: modelData.symbol.startsWith("/") ? "" : modelData.symbol
                        icon.source: modelData.symbol.startsWith("/") ? "file://" + modelData.symbol : ""
                        onTriggered: wurzel.oeffnenMit(modelData.kennung)
                    }
                    onObjectAdded: (i, o) => oeffnenMitMenue.insertItem(i, o)
                    onObjectRemoved: (i, o) => oeffnenMitMenue.removeItem(o)
                }
                Menuetrenner {
                    visible: zeilenMenue.programme.length > 0
                    height: visible ? implicitHeight : 0
                }
                Menuepunkt {
                    text: qsTr("Anderes Programm …")
                    icon.source: "image://symbol/search"
                    onTriggered: wurzel.anderesProgramm()
                }
            }
            Menuepunkt {
                text: qsTr("Schnellansicht")
                kuerzel: "Leertaste"
                icon.source: "image://symbol/eye"
                onTriggered: wurzel.schnellansichtZeigen()
            }
            // Ein Foto aus mehreren Dateien (RAW und JPEG): an die einzelnen Dateien kommen und zurück
            Menuepunkt {
                text: qsTr("Dateien einzeln zeigen")
                icon.source: "image://symbol/files"
                visible: zeilenMenue.fotos > 0
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.einzelnZeigen(wurzel.gezeigteListe(), true)
            }
            Menuepunkt {
                text: qsTr("Wieder als ein Foto zeigen")
                icon.source: "image://symbol/file-stack"
                visible: zeilenMenue.einzeln
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.einzelnZeigen(wurzel.gezeigteListe(), false)
            }
            Menuepunkt {
                text: qsTr("Alle dieser Art auswählen")
                icon.source: "image://symbol/list-checks"
                visible: !wurzel.einzeln
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.gleicheArtAuswaehlen()
            }
            // Bei Treffern einer Suche: dorthin, wo sie liegen, und dort ausgewählt
            Menuepunkt {
                text: qsTr("Im Ordner zeigen")
                icon.source: "image://symbol/folder-open"
                visible: wurzel.modell.suche !== ""
                height: visible ? implicitHeight : 0
                onTriggered: {
                    const pfade = wurzel.auswahlListe()
                    if (pfade.length === 0)
                        return
                    const ordner = pfade[0].slice(0, pfade[0].lastIndexOf("/")) || "/"
                    wurzel.modell.zeigen(ordner, pfade.filter(p => (p.slice(0, p.lastIndexOf("/")) || "/") === ordner))
                }
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Ausschneiden")
                kuerzel: "Strg+X"
                icon.source: "image://symbol/scissors"
                visible: !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.ausschneiden()
            }
            Menuepunkt {
                text: qsTr("Kopieren")
                kuerzel: "Strg+C"
                icon.source: "image://symbol/copy"
                onTriggered: wurzel.kopieren()
            }
            Menuepunkt {
                text: wurzel.einfuegeText
                kuerzel: "Strg+V"
                icon.source: "image://symbol/clipboard-paste"
                // Wie im Finder: nur, wenn etwas Passendes in der Zwischenablage liegt
                visible: zeilenMenue.einfuegbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.einfuegen()
            }
            Menuepunkt {
                text: qsTr("Kopieren nach …")
                kuerzel: "Strg+Umschalt+C"
                icon.source: "image://symbol/folder-output"
                visible: !wurzel.dialog && !wurzel.modell.papierkorb
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.nachOrt(false)
            }
            Menuepunkt {
                text: qsTr("Verschieben nach …")
                kuerzel: "Strg+Umschalt+X"
                icon.source: "image://symbol/folder-symlink"
                visible: !wurzel.dialog && !wurzel.modell.papierkorb && !wurzel.imArchiv && wurzel.schreibbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.nachOrt(true)
            }
            Menuepunkt {
                text: qsTr("Hier duplizieren")
                kuerzel: "Strg+D"
                icon.source: "image://symbol/copy-plus"
                visible: !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.duplizieren()
            }
            Menuepunkt {
                text: qsTr("In neuen Ordner verschieben …")
                kuerzel: "Strg+Alt+M"
                icon.source: "image://symbol/folder-input"
                visible: wurzel.schreibbar && !wurzel.modell.papierkorb && wurzel.modell.suche === ""
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.inNeuenOrdner()
            }
            Menuepunkt {
                text: qsTr("Adresse kopieren")
                kuerzel: "Strg+Alt+C"
                icon.source: "image://symbol/clipboard-copy"
                onTriggered: wurzel.adresseKopieren()
            }
            Menuepunkt {
                text: wurzel.gegenueberName ? qsTr("Kopieren nach „%1“").arg(wurzel.gegenueberName)
                                            : qsTr("In den anderen Bereich kopieren")
                kuerzel: "Umschalt+F5"
                icon.source: "image://symbol/copy"
                visible: wurzel.gegenueber !== ""
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.hinueber(false)
            }
            Menuepunkt {
                text: wurzel.gegenueberName ? qsTr("Verschieben nach „%1“").arg(wurzel.gegenueberName)
                                            : qsTr("In den anderen Bereich verschieben")
                kuerzel: "Umschalt+F6"
                icon.source: "image://symbol/move-right"
                visible: wurzel.gegenueber !== "" && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.hinueber(true)
            }
            Menuetrenner {
                visible: !wurzel.imArchiv
                height: visible ? implicitHeight : 0
            }
            Menuepunkt {
                text: wurzel.auswahlAnzahl > 1 ? qsTr("Umbenennen …") : qsTr("Umbenennen")
                kuerzel: "F2"
                icon.source: "image://symbol/pencil"
                visible: !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.umbenennen()
            }
            Menuepunkt {
                text: qsTr("An den alten Platz zurücklegen")
                icon.source: "image://symbol/undo-2"
                visible: wurzel.imNetzkorb
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.zuruecklegen()
            }
            // Wie in Dolphin: Papierkorb, mit gedrückter Umschalttaste (oder ohne Papierkorb im Netz) endgültig löschen
            Menuepunkt {
                text: qsTr("In den Papierkorb werfen")
                kuerzel: "Entf"
                icon.source: "image://symbol/trash-2"
                visible: !wurzel.modell.netz && !wurzel.menueUmschalt && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.wegwerfen()
            }
            Menuepunkt {
                text: qsTr("Endgültig löschen …")
                kuerzel: "Umschalt+Entf"
                icon.source: "image://symbol/circle-x"
                visible: (wurzel.modell.netz || wurzel.menueUmschalt) && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.loeschenFragen()
            }
            Menuetrenner {}
            // Komprimieren in einem Untermenü, Entpacken direkt (nur bei Archiven)
            Menue {
                id: komprimierenMenue
                title: qsTr("Komprimieren")
                icon.source: "image://symbol/file-archive"
                Menuepunkt {
                    text: qsTr("Als ZIP")
                    kuerzel: "Strg+Alt+K"
                    icon.source: "image://symbol/file-archive"
                    onTriggered: wurzel.packenZip()
                }
                Menuepunkt {
                    text: qsTr("Komprimieren als …")
                    kuerzel: "Strg+Umschalt+K"
                    icon.source: "image://symbol/package"
                    onTriggered: wurzel.packenFragen()
                }
            }
            Menuepunkt {
                text: zeilenMenue.archive > 1
                    ? qsTr("1 Archiv entpacken|%Ln Archive entpacken", "", zeilenMenue.archive) : qsTr("Entpacken")
                kuerzel: "Strg+Alt+E"
                icon.source: "image://symbol/package-open"
                visible: wurzel.packenGeht && zeilenMenue.archive > 0 && wurzel.schreibbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.entpacken(false)
            }
            Menuepunkt {
                text: qsTr("In den anderen Bereich entpacken")
                icon.source: "image://symbol/package-open"
                visible: wurzel.packenGeht && zeilenMenue.archive > 0 && wurzel.gegenueber !== "" && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.entpacken(true)
            }
            Menuepunkt {
                text: qsTr("Nach links drehen")
                icon.source: "image://symbol/rotate-ccw"
                visible: zeilenMenue.bilder.length > 0 && wurzel.schreibbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.bilderDrehen(3, zeilenMenue.bilder)
            }
            Menuepunkt {
                text: qsTr("Nach rechts drehen")
                icon.source: "image://symbol/rotate-cw"
                visible: zeilenMenue.bilder.length > 0 && wurzel.schreibbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.bilderDrehen(1, zeilenMenue.bilder)
            }
            Menuepunkt {
                text: qsTr("Bild umwandeln …|%Ln Bilder umwandeln …", "", zeilenMenue.bilder.length)
                icon.source: "image://symbol/image"
                visible: zeilenMenue.bilder.length > 0 && wurzel.schreibbar
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.bilderUmwandeln(zeilenMenue.bilder)
            }
            Menuepunkt {
                text: wurzel.auswahlAnzahl === 2 ? qsTr("Vergleichen") : qsTr("Mit dem anderen Bereich vergleichen")
                kuerzel: "Strg+Alt+V"
                icon.source: "image://symbol/git-compare"
                visible: !wurzel.modell.netz && !wurzel.imArchiv && (wurzel.auswahlAnzahl === 2 || (wurzel.wechselbar && wurzel.auswahlAnzahl === 1))
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.vergleichen()
            }
            Menuepunkt {
                text: zeilenMenue.pdf === "pdf" ? qsTr("PDF-Seiten bearbeiten …")
                    : zeilenMenue.pdf === "pdfs" ? qsTr("Zu einer PDF zusammenfügen …")
                    : qsTr("PDF daraus machen …")
                icon.source: zeilenMenue.pdf === "pdfs" ? "image://symbol/file-stack" : "image://symbol/file-pen"
                visible: zeilenMenue.pdf !== ""
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.pdfBearbeiten(wurzel.gezeigteListe(), zeilenMenue.pdf !== "pdf")
            }
            Menuepunkt {
                text: qsTr("Frühere Fassungen …")
                icon.source: "image://symbol/file-clock"
                visible: zeilenMenue.fassungen
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.fassungenZeigen(wurzel.gezeigteListe()[0])
            }
            // Wie in Dolphin: KDE Connect, Nextcloud, Zwischenablage, E-Mail, Bluetooth, Imgur … (KDE Purpose)
            Menue {
                id: teilenMenue
                title: qsTr("Teilen")
                icon.source: "image://symbol/share-2"
                enabled: (wurzel.teilenModell !== null || Nextrans.verbunden || Nexpaper.verbunden) && !wurzel.modell.netz && !wurzel.modell.papierkorb
                         && !wurzel.imArchiv
                Menuepunkt {
                    visible: Nextrans.verbunden
                    text: qsTr("In nextrans-Schublade legen …")
                    icon.source: "qrc:/symbole/nextrans.svg"
                    onTriggered: wurzel.nachNextrans()
                }
                Menuepunkt {
                    visible: Nexpaper.verbunden
                    text: qsTr("In den Eingang von nexpaper")
                    icon.source: "qrc:/symbole/nexpaper.svg"
                    onTriggered: wurzel.anNexpaper(JSON.stringify(wurzel.gezeigteListe()))
                }
                Menuetrenner {
                    visible: (Nextrans.verbunden || Nexpaper.verbunden) && wurzel.teilenModell !== null
                }
                Instantiator {
                    model: wurzel.teilenModell
                    // „display“ ist bei Menüpunkten schon belegt (Text, Symbol oder beides): die Rollen über `model`
                    delegate: Menuepunkt {
                        required property var model
                        // Wie in Dolphin der Wortlaut fürs Menü („Per E-Mail senden …“), sonst der Name der Erweiterung
                        text: model.actionDisplay || model.display
                        icon.name: model.iconName
                        onTriggered: wurzel.teilen(model.pluginId, model.display)
                    }
                    // Hinter den Einträgen von nextrans und nexpaper und dem Trenner
                    onObjectAdded: (i, o) => teilenMenue.insertItem(i + 3, o)
                    onObjectRemoved: (i, o) => teilenMenue.removeItem(o)
                }
            }
            Menue {
                id: hintergrundMenue
                title: qsTr("Als Hintergrundbild festlegen")
                icon.source: "image://symbol/wallpaper"
                Repeater {
                    model: [["schreibtisch", qsTr("Für den Schreibtisch"), "monitor"],
                            ["sperrbildschirm", qsTr("Für den Sperrbildschirm"), "lock"],
                            ["beides", qsTr("Für beides"), "image"]]
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData[1]
                        icon.source: "image://symbol/" + modelData[2]
                        onTriggered: {
                            const f = Dienstmenues.hintergrundSetzen(wurzel.gezeigteListe()[0], modelData[0])
                            if (f)
                                wurzel.gescheitert(f)
                            else
                                wurzel.meldung(modelData[0] === "schreibtisch" ? qsTr("Hintergrundbild gesetzt.")
                                               : qsTr("Hintergrundbild gesetzt; "
                                                      + "der Sperrbildschirm zeigt es, wenn er das Bild-Modul nutzt."))
                        }
                    }
                }
            }
            // KDE-Dienstmenüs: einzelne gleich hier (hinter diesem Anker), mehr unter „Aktionen“
            Menuetrenner {
                id: dienstAnker
                visible: zeilenMenue.dienste.oben.length > 0
                height: visible ? implicitHeight : 0
            }
            Instantiator {
                model: zeilenMenue.dienste.oben
                delegate: Menuepunkt {
                    required property var modelData
                    text: modelData.name
                    Component.onCompleted: wurzel.themaSymbol(this, modelData.symbol)
                    onTriggered: wurzel.dienstAusfuehren(modelData.kennung, wurzel.gezeigteListe(), zeilenMenue.arten)
                }
                onObjectAdded: (i, o) => {
                    let anker = 0
                    for (let k = 0; k < zeilenMenue.count; k++)
                        if (zeilenMenue.itemAt(k) === dienstAnker)
                            anker = k
                    zeilenMenue.insertItem(anker + 1 + i, o)
                }
                onObjectRemoved: (i, o) => zeilenMenue.removeItem(o)
            }
            Menue {
                id: aktionenMenue
                title: qsTr("Aktionen")
                icon.source: "image://symbol/zap"
                enabled: zeilenMenue.dienste.aktionen.length + zeilenMenue.dienste.gruppen.length > 0
                Instantiator {
                    model: zeilenMenue.dienste.gruppen
                    delegate: Menue {
                        id: gruppe
                        required property var modelData
                        title: modelData.titel
                        Instantiator {
                            model: gruppe.modelData.eintraege
                            delegate: Menuepunkt {
                                required property var modelData
                                text: modelData.name
                                Component.onCompleted: wurzel.themaSymbol(this, modelData.symbol)
                                onTriggered: wurzel.dienstAusfuehren(modelData.kennung, wurzel.gezeigteListe(), zeilenMenue.arten)
                            }
                            onObjectAdded: (i, o) => gruppe.insertItem(i, o)
                            onObjectRemoved: (i, o) => gruppe.removeItem(o)
                        }
                    }
                    onObjectAdded: (i, o) => aktionenMenue.insertMenu(i, o)
                    onObjectRemoved: (i, o) => aktionenMenue.removeMenu(o)
                }
                Instantiator {
                    model: zeilenMenue.dienste.aktionen
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData.name
                        Component.onCompleted: wurzel.themaSymbol(this, modelData.symbol)
                        onTriggered: wurzel.dienstAusfuehren(modelData.kennung, wurzel.gezeigteListe(), zeilenMenue.arten)
                    }
                    onObjectAdded: (i, o) => aktionenMenue.addItem(o)
                    onObjectRemoved: (i, o) => aktionenMenue.removeItem(o)
                }
            }
            Menuetrenner {}
            Menue {
                id: schlagwortMenue
                title: qsTr("Schlagworte")
                icon.source: "image://symbol/tag"
                enabled: !wurzel.modell.netz && !wurzel.imArchiv
                // Wie viele der ausgewählten Einträge welches Schlagwort tragen
                property var zahl: ({})
                property int anzahl: 0
                onAboutToShow: {
                    const liste = wurzel.auswahlListe()
                    anzahl = liste.length
                    zahl = JSON.parse(wurzel.modell.schlagworteVon(liste))
                }
                Instantiator {
                    model: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()) }
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData.name
                        icon.source: "image://symbol/" + (modelData.symbol || "tag") + "/" + modelData.farbe.slice(1)
                        checkable: true
                        // Alle haben es: Haken, klicken nimmt es allen. Sonst bekommen es alle.
                        checked: schlagwortMenue.anzahl > 0 && (schlagwortMenue.zahl[modelData.name] || 0) === schlagwortMenue.anzahl
                        onTriggered: wurzel.modell.schlagwort(wurzel.auswahlListe(), modelData.name, checked)
                    }
                    onObjectAdded: (i, o) => schlagwortMenue.insertItem(i, o)
                    onObjectRemoved: (i, o) => schlagwortMenue.removeItem(o)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Neues Schlagwort …")
                    icon.source: "image://symbol/plus"
                    onTriggered: wurzel.schlagwortNeu()
                }
            }
            Menuepunkt {
                text: qsTr("Zur Sammelablage")
                icon.source: "image://symbol/inbox"
                visible: !wurzel.modell.netz && !wurzel.modell.papierkorb && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.sammeln()
            }
            Menuepunkt {
                text: qsTr("Zu den Favoriten")
                icon.source: "image://symbol/star"
                visible: zeilenMenue.ordner > 0
                height: visible ? implicitHeight : 0
                onTriggered: {
                    for (const p of wurzel.modell.nurOrdner(wurzel.auswahlListe()))
                        Favoriten.einreihen(p, "")
                }
            }
            Menuepunkt {
                text: qsTr("Symbol ändern …")
                icon.source: "image://symbol/folder"
                visible: zeilenMenue.ordner > 0
                height: visible ? implicitHeight : 0
                onTriggered: {
                    wurzel.ordnersymbolWaehlen(Array.from(wurzel.modell.nurOrdner(wurzel.auswahlListe())), null)
                }
            }
            Menuepunkt {
                text: qsTr("Regeln für diesen Ordner …")
                icon.source: "image://symbol/wand-sparkles"
                visible: !wurzel.dialog && zeilenMenue.ordner === 1 && wurzel.auswahlAnzahl === 1 && !wurzel.modell.papierkorb && !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.ordnerregelnZeigen(wurzel.auswahlListe()[0])
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Statistik")
                kuerzel: "Strg+Alt+S"
                icon.source: "image://symbol/chart-pie"
                visible: zeilenMenue.ordner === 1 && wurzel.auswahlAnzahl === 1 && !wurzel.modell.netz && !wurzel.modell.papierkorb
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.statistikZeigen(wurzel.gezeigteListe()[0])
            }
            Menuepunkt {
                text: qsTr("Eigenschaften")
                kuerzel: "Alt+Eingabe"
                icon.source: "image://symbol/info"
                visible: !wurzel.imArchiv
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.eigenschaftenZeigen()
            }
        }
    }

    Loader {
        id: schlagwortLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Schlagwortdialog {
                transientParent: wurzel.Window.window
            }
        }
    }

    // Erst beim Teilen geladen: ohne KDE Purpose fehlt die Datei nicht, sie lädt nur nicht
    Loader {
        id: teilenLader
        active: false
        anchors.fill: parent
        source: active ? Qt.resolvedUrl("Teilendialog.qml") : ""
        onLoaded: {
            item.transientParent = wurzel.Window.window
            item.meldung.connect(wurzel.meldung)
            item.closed.connect(() => wurzel.ansicht.forceActiveFocus())
        }
    }

    Loader {
        id: nextransLader
        active: false
        anchors.fill: parent
        source: active ? Qt.resolvedUrl("Nextransdialog.qml") : ""
        onLoaded: {
            item.transientParent = wurzel.Window.window
            item.meldung.connect(wurzel.meldung)
            item.gescheitert.connect(wurzel.gescheitert)
            item.closed.connect(() => wurzel.ansicht.forceActiveFocus())
        }
    }

    Loader {
        id: bildLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Bilddialog {
                transientParent: wurzel.Window.window
                onClosed: wurzel.ansicht.forceActiveFocus()
            }
        }
    }

    Loader {
        id: serienLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Seriendialog {
                transientParent: wurzel.Window.window
                onClosed: wurzel.ansicht.forceActiveFocus()
            }
        }
    }

    Loader {
        id: packLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Packdialog {
                transientParent: wurzel.Window.window
                onClosed: wurzel.ansicht.forceActiveFocus()
            }
        }
    }

    Loader {
        id: programmwahlLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Programmwahl {
                transientParent: wurzel.Window.window
                onGewaehlt: kennung => wurzel.oeffnenMit(kennung)
                onFehler: text => wurzel.gescheitert(text)
                onClosed: wurzel.ansicht.forceActiveFocus()
            }
        }
    }

    // Symbol und Farbe für Ordner wählen, über `ueber` (ein Fenster) oder dem eigenen
    function ordnersymbolWaehlen(pfade, ueber) {
        const d = holen(ordnersymbolLader)
        d.transientParent = ueber || wurzel.Window.window
        d.zeigen(wurzel.modell, pfade)
    }

    Loader {
        id: ordnersymbolLader
        // Über dem Fenster, aus dem es kommt (die Eigenschaften oder das Hauptfenster)
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Ordnersymboldialog {
                transientParent: wurzel.Window.window
            }
        }
    }

    Loader {
        id: flaechenLader
        active: false
        sourceComponent: Menue {
            id: flaechenMenue
            // Nur Dateien in der Zwischenablage lassen sich einfügen; nachgesehen, wenn das Menü aufgeht
            property bool einfuegbar: false
            // Dienstmenüs für den gezeigten Ordner (Filelight, „In Kate öffnen“ …), alle in einer Liste
            property var dienste: []
            readonly property bool ordnerDa: !wurzel.modell.netz && !wurzel.modell.papierkorb && !wurzel.zuletzt
                                             && wurzel.modell.suche === ""
            property bool fassungen: false
            onAboutToShow: {
                fassungen = ordnerDa && !wurzel.imArchiv && fassungsauskunft.moeglich(wurzel.modell.ordner)
                einfuegbar = wurzel.schreibbar && wurzel.einfuegeArtLesen() !== ""
                const d = ordnerDa ? wurzel.dienstmenues([wurzel.modell.ordner], ["inode/directory"]) : null
                dienste = d ? d.oben.concat(d.aktionen, ...d.gruppen.map(g => g.eintraege)) : []
                wurzel.untermenueZeigen(flaechenMenue, flaechenAktionen, dienste.length > 3)
            }
            Menuepunkt {
                text: Auftragsliste.kannRueckgaengig ? qsTr("Rückgängig: %1").arg(Auftragsliste.rueckgaengigText)
                                                     : qsTr("Rückgängig")
                kuerzel: "Strg+Z"
                icon.source: "image://symbol/undo-2"
                enabled: Auftragsliste.kannRueckgaengig
                onTriggered: wurzel.modell.rueckgaengig()
            }
            Menuepunkt {
                text: qsTr("Papierkorb dieses Netzlaufwerks")
                icon.source: "image://symbol/trash-2"
                visible: wurzel.modell.netzkorb !== "" && !wurzel.imNetzkorb
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.modell.netzkorbOeffnen()
            }
            Menuetrenner {}
            Menue {
                id: neuMenue
                title: qsTr("Neu erstellen")
                icon.source: "image://symbol/plus"
                enabled: wurzel.schreibbar && !wurzel.zuletzt
                property var vorlagen: []
                onAboutToShow: vorlagen = JSON.parse(wurzel.modell.vorlagen())
                Menuepunkt {
                    text: qsTr("Ordner …")
                    kuerzel: "Strg+Umschalt+N"
                    icon.source: "image://symbol/folder-plus"
                    onTriggered: wurzel.neuerOrdner()
                }
                Menuetrenner {}
                Instantiator {
                    model: neuMenue.vorlagen
                    delegate: Menuepunkt {
                        required property var modelData
                        text: qsTr("%1 …").arg(modelData.name)
                        icon.name: modelData.symbol
                        onTriggered: wurzel.neueDatei(modelData)
                    }
                    onObjectAdded: (i, o) => neuMenue.insertItem(i + 2, o)
                    onObjectRemoved: (i, o) => neuMenue.removeItem(o)
                }
            }
            Menuepunkt {
                text: wurzel.einfuegeText
                kuerzel: "Strg+V"
                icon.source: "image://symbol/clipboard-paste"
                enabled: flaechenMenue.einfuegbar
                onTriggered: wurzel.modell.einfuegen()
            }
            Menuetrenner {}
            Menue {
                id: sortierMenue
                title: qsTr("Sortieren nach")
                icon.source: "image://symbol/arrow-up-down"
                Repeater {
                    model: [qsTr("Name"), qsTr("Größe"), qsTr("Datum"), qsTr("Art")]
                    delegate: Menuepunkt {
                        required property int index
                        required property string modelData
                        text: modelData
                        checkable: true
                        checked: wurzel.modell.spalte === index
                        onTriggered: {
                            if (wurzel.modell.spalte !== index)
                                wurzel.modell.sortierenNach(index)
                            checked = Qt.binding(() => wurzel.modell.spalte === index)
                        }
                    }
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Absteigend")
                    checkable: true
                    checked: wurzel.modell.absteigend
                    onTriggered: {
                        wurzel.modell.sortierenNach(wurzel.modell.spalte)
                        checked = Qt.binding(() => wurzel.modell.absteigend)
                    }
                }
            }
            // Bis drei Dienstmenüs direkt, mehr unter „Aktionen“
            Menuetrenner {
                id: flaechenAnker
                visible: flaechenMenue.dienste.length > 0
                height: visible ? implicitHeight : 0
            }
            Instantiator {
                model: flaechenMenue.dienste.length <= 3 ? flaechenMenue.dienste : []
                delegate: Menuepunkt {
                    required property var modelData
                    text: modelData.name
                    Component.onCompleted: wurzel.themaSymbol(this, modelData.symbol)
                    onTriggered: wurzel.dienstAusfuehren(modelData.kennung, [wurzel.modell.ordner], ["inode/directory"])
                }
                onObjectAdded: (i, o) => {
                    let anker = 0
                    for (let k = 0; k < flaechenMenue.count; k++)
                        if (flaechenMenue.itemAt(k) === flaechenAnker)
                            anker = k
                    flaechenMenue.insertItem(anker + 1 + i, o)
                }
                onObjectRemoved: (i, o) => flaechenMenue.removeItem(o)
            }
            Menue {
                id: flaechenAktionen
                title: qsTr("Aktionen")
                icon.source: "image://symbol/zap"
                Instantiator {
                    model: flaechenMenue.dienste.length > 3 ? flaechenMenue.dienste : []
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData.name
                        Component.onCompleted: wurzel.themaSymbol(this, modelData.symbol)
                        onTriggered: wurzel.dienstAusfuehren(modelData.kennung, [wurzel.modell.ordner], ["inode/directory"])
                    }
                    onObjectAdded: (i, o) => flaechenAktionen.insertItem(i, o)
                    onObjectRemoved: (i, o) => flaechenAktionen.removeItem(o)
                }
            }
            Menuetrenner {}
            Menuepunkt {
                text: qsTr("Statistik dieses Ordners")
                kuerzel: "Strg+Alt+S"
                icon.source: "image://symbol/chart-pie"
                visible: !wurzel.modell.netz && !wurzel.modell.papierkorb && !wurzel.zuletzt && wurzel.modell.suche === ""
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.statistikZeigen(wurzel.modell.ordner)
            }
            Menuepunkt {
                text: qsTr("Regeln für diesen Ordner …")
                icon.source: "image://symbol/wand-sparkles"
                visible: !wurzel.dialog && !wurzel.modell.papierkorb && !wurzel.imArchiv && !wurzel.zuletzt && wurzel.modell.suche === ""
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.ordnerregelnZeigen(wurzel.modell.ordner)
            }
            Menuepunkt {
                text: qsTr("Frühere Fassungen dieses Ordners …")
                icon.source: "image://symbol/folder-clock"
                visible: flaechenMenue.fassungen
                height: visible ? implicitHeight : 0
                onTriggered: wurzel.fassungenZeigen(wurzel.modell.ordner)
            }
            Menuepunkt {
                text: qsTr("Eigenschaften dieses Ordners")
                kuerzel: "Alt+Eingabe"
                icon.source: "image://symbol/info"
                onTriggered: wurzel.eigenschaftenZeigen()
            }
        }
    }

    // Neuer Ordner oder, mit `vorlage`, neue Datei
    Frage {
        id: ordnerDialog
        zeichen: vorlage ? "file-plus" : hinein.length > 0 ? "folder-input" : "folder-plus"
        property var vorlage: null
        // Einträge, die gleich in den neuen Ordner kommen („In neuen Ordner verschieben“)
        property var hinein: []
        titel: vorlage ? qsTr("Neue Datei: %1").arg(vorlage.name)
             : hinein.length > 0 ? qsTr("In neuen Ordner verschieben") : qsTr("Neuer Ordner")
        readonly property string hinweis: wurzel.modell.namePruefen(ordnerName.text)
        onOpened: {
            ordnerName.text = vorlage ? vorlage.dateiname : qsTr("Neuer Ordner")
            ordnerName.forceActiveFocus()
            // Bei Dateien nur den Namen vor der Endung markieren
            const punkt = vorlage ? ordnerName.text.lastIndexOf(".") : -1
            if (punkt > 0)
                ordnerName.select(0, punkt)
            else
                ordnerName.selectAll()
        }
        onClosed: ansicht.forceActiveFocus()

        function anlegen() {
            if (hinweis.length > 0)
                return
            if (vorlage)
                wurzel.modell.neueDatei(ordnerName.text, vorlage.datei)
            else if (hinein.length > 0)
                wurzel.modell.inNeuenOrdner(hinein, ordnerName.text)
            else
                wurzel.modell.neuerOrdner(ordnerName.text)
            close()
        }

        ColumnLayout {
            QQC2.TextField {
                id: ordnerName
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 20
                onAccepted: ordnerDialog.anlegen()
            }
            QQC2.Label {
                visible: ordnerDialog.hinweis.length > 0
                textFormat: Text.PlainText
                text: ordnerDialog.hinweis
                color: Kirigami.Theme.negativeTextColor
            }
            QQC2.Label {
                visible: ordnerDialog.hinein.length > 0
                Layout.fillWidth: true
                opacity: 0.7
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: ordnerDialog.hinein.length === 1
                    ? qsTr("„%1“ kommt hinein.").arg(ordnerDialog.hinein[0].split("/").pop())
                    : qsTr("%1 kommen hinein.").arg(wurzel.umfangImSatz(ordnerDialog.hinein))
            }
        }
        knoepfe: [
            Kirigami.Action {
                text: ordnerDialog.hinein.length > 0 ? qsTr("Verschieben") : qsTr("Anlegen")
                icon.source: "image://symbol/" + (ordnerDialog.vorlage ? "file-plus" : "folder-plus")
                enabled: ordnerDialog.hinweis.length === 0
                onTriggered: ordnerDialog.anlegen()
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: ordnerDialog.close()
            }
        ]
    }

    Frage {
        id: oeffnenDialog
        zeichen: "external-link"
        property var pfade: []
        titel: qsTr("1 Element öffnen?|%Ln Elemente öffnen?", "", pfade.length)
        text: qsTr("Jede Datei öffnet sich in ihrem Programm, jeder Ordner in einem neuen Tab.")
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Alle öffnen")
                icon.source: "image://symbol/external-link"
                onTriggered: {
                    oeffnenDialog.close()
                    wurzel.allesOeffnen(oeffnenDialog.pfade)
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: oeffnenDialog.close()
            }
        ]
        onClosed: ansicht.forceActiveFocus()
    }

    Frage {
        id: loeschDialog
        zeichen: "trash-2"
        gefahr: true
        property var pfade: []
        property string wieViel: ""
        titel: qsTr("Endgültig löschen?")
        // Der erste Satz für eine Datei („%1“ ist ihr Name) und für mehrere (%1 sagt, wie viele)
        readonly property var saetze: wurzel.modell.papierkorb
            ? [qsTr("„%1“ wird aus dem Papierkorb gelöscht."), qsTr("%1 werden aus dem Papierkorb gelöscht.")]
            : wurzel.inSchublade
            ? [qsTr("„%1“ wird aus der Schublade gelöscht, für alle, die sie sehen. nextrans hat keinen Papierkorb."),
               qsTr("%1 werden aus der Schublade gelöscht, für alle, die sie sehen. nextrans hat keinen Papierkorb.")]
            : wurzel.imNetzkorb
            ? [qsTr("„%1“ wird aus dem Papierkorb des Netzlaufwerks gelöscht."),
               qsTr("%1 werden aus dem Papierkorb des Netzlaufwerks gelöscht.")]
            : wurzel.modell.netz ? [qsTr("„%1“ wird gelöscht."), qsTr("%1 werden gelöscht.")]
            : [qsTr("„%1“ wird gelöscht, ohne Papierkorb."), qsTr("%1 werden gelöscht, ohne Papierkorb.")]
        readonly property bool netzMitKorb: wurzel.modell.netz && wurzel.modell.netzkorb !== "" && !wurzel.imNetzkorb
                                            && !wurzel.inSchublade && !wurzel.modell.papierkorb
        text: [pfade.length === 1 ? saetze[0].arg(pfade[0].split("/").pop()) : saetze[1].arg(wieViel),
               netzMitKorb ? qsTr("Dieses Netzlaufwerk hat einen eigenen Papierkorb; meist landet Gelöschtes dort, "
                                  + "versprechen kann nexplorer es nicht. Strg+Z holt es nicht zurück.")
               : wurzel.modell.netz && !wurzel.imNetzkorb && !wurzel.inSchublade && !wurzel.modell.papierkorb
               ? qsTr("Auf diesem Netzlaufwerk ist kein Papierkorb zu sehen. Das lässt sich nicht rückgängig machen.")
               : qsTr("Das lässt sich nicht rückgängig machen.")].join(" ")
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Endgültig löschen")
                icon.source: "image://symbol/circle-x"
                onTriggered: {
                    wurzel.modell.loeschen(loeschDialog.pfade)
                    loeschDialog.close()
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: loeschDialog.close()
            }
        ]
        onClosed: ansicht.forceActiveFocus()
    }

    Loader {
        id: eigenschaftsLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Eigenschaftsdialog {
                transientParent: wurzel.Window.window
                modell: wurzel.modell
                symbolWaehlen: (p, ueber) => wurzel.ordnersymbolWaehlen(p, ueber)
                kurzerOrt: o => wurzel.kurzerOrt(o)
                onClosed: wurzel.ansicht.forceActiveFocus()
            }
        }
    }

    Kirigami.PlaceholderMessage {
        anchors.centerIn: wurzel.spaltenZeigen ? listenRahmen : parent
        width: (wurzel.spaltenZeigen ? listenRahmen.width : parent.width) - Kirigami.Units.gridUnit * 4
        visible: ansicht.count === 0 && !wurzel.modell.laedt && !wurzel.modell.sucht
        icon.source: wurzel.modell.kein_zugriff ? "image://symbol/shield-alert"
            : wurzel.modell.fehler ? "image://symbol/circle-alert"
            : wurzel.modell.filter !== "" ? "image://symbol/search"
            : wurzel.zuletzt ? "image://symbol/rotate-ccw-clock"
            : wurzel.flach ? "image://symbol/layers"
            : wurzel.modell.suche ? "image://symbol/search"
            : wurzel.modell.papierkorb ? "image://symbol/trash-2" : "image://symbol/folder-open"
        text: Darstellung.klartext(wurzel.modell.kein_zugriff ? qsTr("Kein Zugriff auf diesen Ordner")
            : wurzel.modell.fehler
            || (wurzel.modell.filter !== "" ? qsTr("Nichts passt zum Filter") : "")
            || (wurzel.modell.verborgen > 0 ? (wurzel.modell.waehlen === 2 ? qsTr("Hier sind keine Ordner")
                                                                          : qsTr("Hier ist nichts Passendes")) : "")
            || (wurzel.zuletzt ? qsTr("Noch nichts verwendet")
                : wurzel.flach ? qsTr("Hier und in den Unterordnern liegen keine Dateien")
                : wurzel.modell.suche ? qsTr("Keine Treffer für „%1“").arg(Suchen.anzeige(wurzel.modell.suche))
                : wurzel.modell.papierkorb ? qsTr("Der Papierkorb ist leer")
                : wurzel.inSchublade && wurzel.modell.ordner.split("/").length <= 2 ? qsTr("Diese Schublade ist leer")
                : qsTr("Dieser Ordner ist leer")))
        // Wie Dolphin: Systemordner wie /boot lassen sich als Administrator ansehen; das Passwort fragt das System ab
        helpfulAction: wurzel.modell.kein_zugriff ? alsAdminAktion
            : !wurzel.modell.fehler && wurzel.modell.filter !== "" ? filterAktion : null
        Kirigami.Action {
            id: filterAktion
            text: qsTr("Filter aufheben")
            icon.source: "image://symbol/x"
            onTriggered: wurzel.filterAufheben()
        }
        Kirigami.Action {
            id: alsAdminAktion
            text: qsTr("Als Administrator öffnen …")
            icon.source: "image://symbol/shield-user"
            onTriggered: wurzel.modell.alsAdmin()
        }
        explanation: Darstellung.klartext(wurzel.modell.kein_zugriff
            ? qsTr("Diesen Ordner dürfen nur Administratoren lesen. Als Administrator kannst du hineinsehen; "
                   + "das System fragt dafür nach deinem Passwort. Ändern lässt sich darin nichts.")
            : wurzel.modell.verborgen > 0 && !wurzel.modell.fehler
            ? (wurzel.modell.waehlen === 2
               ? qsTr("Eine Datei ist ausgeblendet, weil ein Ordner gewählt wird."
                      + "|%Ln Dateien sind ausgeblendet, weil ein Ordner gewählt wird.", "", wurzel.modell.verborgen)
               : qsTr("Eine Datei hat einen anderen Typ und ist ausgeblendet."
                      + "|%Ln Dateien haben einen anderen Typ und sind ausgeblendet.", "", wurzel.modell.verborgen))
            : wurzel.zuletzt && !wurzel.modell.fehler
            ? (wurzel.modell.suche === "zuletzt:orte"
               ? qsTr("Hier erscheint, was Programme zuletzt geöffnet haben und wo du warst.")
               : qsTr("Hier erscheint, was Programme zuletzt geöffnet haben."))
            : wurzel.flach && !wurzel.modell.fehler
            ? (wurzel.modell.versteckte ? "" : qsTr("Versteckte Dateien sind ausgeblendet."))
            : wurzel.modell.suche && !wurzel.modell.fehler
            ? [(sucheImInhalt
                ? qsTr("Gesucht wird im Text von Textdateien, PDFs, Office-Dokumenten und erkannten Scans, "
                       + "%1 und allen Ordnern darin.")
                : qsTr("Gesucht wird im Namen, %1 und allen Ordnern darin.")).arg(wurzel.imOrt(wurzel.modell.ordner)),
               wurzel.modell.netz && sucheImInhalt ? qsTr("Auf Netzlaufwerken liest nexplorer keinen Inhalt.") : "",
               wurzel.modell.versteckte ? "" : qsTr("Versteckte Dateien sind ausgeblendet.")].filter(t => t).join(" ")
            : "")
        readonly property bool sucheImInhalt: /(^|\s)(inhalt|content):/i.test(wurzel.modell.suche)
    }

    QQC2.BusyIndicator {
        anchors.centerIn: parent
        running: (wurzel.modell.laedt || wurzel.modell.sucht) && ansicht.count === 0
        visible: running
    }

    // Datumsanzeige wie in Dolphin: Heute und Gestern mit Uhrzeit, sonst Datum und Uhrzeit
    QtObject {
        id: datum

        function kurz(ms) {
            if (!ms)
                return ""
            const d = new Date(ms)
            const heute = new Date()
            const gestern = new Date(heute.getFullYear(), heute.getMonth(), heute.getDate() - 1)
            const zeit = d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
            if (d.toDateString() === heute.toDateString())
                return qsTr("Heute, %1").arg(zeit)
            if (d.toDateString() === gestern.toDateString())
                return qsTr("Gestern, %1").arg(zeit)
            return d.toLocaleString(Qt.locale(), Locale.ShortFormat)
        }
    }
}
