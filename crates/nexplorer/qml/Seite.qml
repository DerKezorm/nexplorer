// Eine Seite des Fensters, also ein Tab: ein Ordner mit eigener Geschichte und eigener Liste. Mit mehreren Bereichen
// (Anordnung.qml) hat jede sichtbare Seite ihre eigene Pfadleiste; die aktive ist die, in der zuletzt gearbeitet wurde.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

FocusScope {
    id: seite

    required property Einstellungen einstellungen
    // Mehrere Bereiche: dann hat jede Seite ihre Pfadleiste
    property bool geteilt: false
    // Eigene Pfadleiste über der Liste: geteilt, oder wenn der Pfad nicht in der Werkzeugleiste steht
    property bool pfadZeigen: geteilt
    property bool aktiv: false
    // Ordner des Gegenübers (Anordnung.qml), wenn man dorthin kopieren kann; sonst leer
    property string gegenueber: ""
    // Im Öffnen- und Speichern-Dialog (Dateidialog.qml): Liste ohne Kopieren und Ablegen, ohne Informationsleiste;
    // `einzeln`: nur ein Eintrag wählbar
    property bool dialog: false
    property bool einzeln: false

    readonly property alias modell: ordnermodell
    readonly property alias liste: liste
    readonly property alias pfadleiste: leiste

    signal aktiviert()
    signal meldung(string text)
    // Etwas ging schief; bleibt stehen, bis man es schließt
    signal gescheitert(string text)
    // Tab-Taste: zum nächsten Bereich
    signal wechseln()
    // Ein Ordner soll in einem neuen Tab aufgehen
    signal neuerTab(string pfad)
    signal vergleichen()
    signal statistikZeigen(string pfad)
    signal fassungenZeigen(string pfad)
    signal nachOrt(bool verschieben)
    signal pdfBearbeiten(var pfade, bool alsNeue)
    // Die laufende Suche als intelligenten Ordner sichern (Fenster.qml fragt nach Name und Aussehen)
    signal sichern()
    // Ein im Netz gefundener Server soll als Netzlaufwerk eingerichtet werden (Fenster.qml)
    signal serverEinrichten(var fund)
    signal fotosImportieren(var geraet)
    // Ein iPhone oder iPad aus „Netzwerk“
    signal geraetOeffnen(var geraet)
    // Karte, Kamera oder iPhone, auf dem diese Seite gerade bei den Fotos steht (Fenster.qml)
    property var fotoGeraet: null

    // „Netzwerk“ (Netzwerkansicht.qml) steht an der Stelle der Liste, bis ein Ordner geöffnet wird
    property bool netzwerkOffen: false
    // Hinweise zeigen Dateinamen: Alle teilen sich ein Feld, und das liest HTML, wenn es danach aussieht
    Component.onCompleted: {
        const feld = QQC2.ToolTip.toolTip.contentItem
        const text = feld.children[0] || feld
        if (text.textFormat !== undefined)
            text.textFormat = Text.PlainText
    }

    function netzwerkZeigen() {
        netzwerkOffen = true
        netzwerkLader.active = true
        netzwerkLader.item.auffrischen()
    }

    // ── Suchen mit Regeln, wie im Finder ──
    // Während einer Suche steht über der Liste, wo gesucht wird und mit welchen Regeln (Suchregeln.qml). Die Wörter kommen
    // aus dem Suchfeld, die Regeln stehen als Kriterien im Suchtext (`art:bilder geaendert:7t`, nex-core suche.rs), so
    // dass der Suchtext allein alles sagt und ein intelligenter Ordner nur ihn und den Ort speichert.
    readonly property var zeitWerte: [["heute", qsTr("heute")], ["gestern", qsTr("seit gestern")],
                                      ["7t", zeitraum("letzte", 7, "t")], ["30t", zeitraum("letzte", 30, "t")],
                                      ["1j", zeitraum("letzte", 1, "j")], [">1j", zeitraum("aelter", 1, "j")]]
    readonly property var regelArten: [
        { id: "art", name: qsTr("Art"), werte: [["bilder", qsTr("Bilder")], ["videos", qsTr("Videos")],
            ["musik", qsTr("Musik")], ["dokumente", qsTr("Dokumente")], ["pdf", "PDF"], ["tabellen", qsTr("Tabellen")],
            ["praesentationen", qsTr("Präsentationen")], ["archive", qsTr("Archive")], ["code", qsTr("Code")],
            ["ordner", qsTr("Ordner", "mehrere")]] },
        { id: "geaendert", name: qsTr("Zuletzt geändert"), werte: zeitWerte },
        { id: "erstellt", name: qsTr("Erstellt"), werte: zeitWerte },
        { id: "groesse", name: qsTr("Größe"), werte: [[">1mb", qsTr("größer als %1").arg("1 MiB")],
            [">10mb", qsTr("größer als %1").arg("10 MiB")], [">100mb", qsTr("größer als %1").arg("100 MiB")],
            [">1gb", qsTr("größer als %1").arg("1 GiB")], ["<100kb", qsTr("kleiner als %1").arg("100 KiB")],
            ["<1mb", qsTr("kleiner als %1").arg("1 MiB")]] },
        { id: "schlagwort", name: qsTr("Schlagwort"), werte: marken.map(m => [m, m]) }
    ]
    readonly property var marken: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()).map(m => m.name) }
    // Offen ohne Suche: „Neuer intelligenter Ordner“, noch ohne Regel
    property bool regelnOffen: false
    // Name des intelligenten Ordners, der gerade gezeigt wird (aus der Seitenleiste oder eben gesichert)
    property string intelligent: ""
    // Wo die Suche begann; mit dem Persönlichen Ordner die beiden Orte zur Wahl
    property string ursprung: ""
    // Gewählter Ort, solange noch nichts gesucht wird
    property string suchort: ""
    property bool ortWechsel: false
    readonly property bool regelnZeigen: !ordnermodell.papierkorb && (regelnOffen || (ordnermodell.suche !== ""
                                         && !besondere))
    // „Zuletzt verwendet“ und die flache Ansicht sind im Modell Suchen, aber keine mit Wörtern und Regeln
    readonly property bool besondere: /^(zuletzt|flach):/.test(ordnermodell.suche)
    readonly property var zerlegt: zerlegen(besondere ? "" : ordnermodell.suche)
    readonly property string woerter: zerlegt.woerter
    // Im Namen oder im Inhalt suchen („Name / Inhalt“ in der Leiste, wie im Finder): im Inhalt werden die Wörter des
    // Suchfelds zu `inhalt:"…"`. Was gilt, sagt der Suchtext; solange nichts gesucht wird, die Wahl in der Leiste.
    property bool inhaltGewaehlt: false
    readonly property bool imInhalt: zerlegt.woerter ? zerlegt.imInhalt : inhaltGewaehlt
    readonly property var regeln: zerlegt.regeln
    // Was die Leiste nicht als Auswahl zeigen kann (Endung, Bewertung, eigene Größen und Daten …), mehrere Orte und
    // „eine Regel genügt“: bleibt im Suchtext, steht in der Leiste als Text, bearbeitet wird es im Fenster
    readonly property var weitere: zerlegt.weitere
    readonly property var orte: zerlegt.orte
    readonly property bool oder: zerlegt.oder
    readonly property string suchortJetzt: ordnermodell.suche !== "" ? ordnermodell.ordner : (suchort || ordnermodell.ordner)

    function regelArt(id) {
        return regelArten.find(a => a.id === id)
    }
    function wertName(id, wert) {
        const w = regelArt(id).werte.find(x => x[0] === wert)
        return w ? w[1] : wert
    }
    // Suchtext → Wörter und Regeln (nex-core suchregeln.rs). Was sich als Auswahl der Leiste zeigen lässt, wird eine
    // Regel der Leiste (jede Art höchstens einmal), alles andere bleibt unter `weitere`.
    function zerlegen(text) {
        const z = JSON.parse(Suchen.regeln(text))
        const regeln = [], weitere = []
        for (const r of z.regeln) {
            const l = leistenRegel(r)
            if (l && !regeln.some(x => x.art === l.art))
                regeln.push(l)
            else if (r.t)
                weitere.push(r)
        }
        // Ohne Wörter steht die erste Regel zum Inhalt im Suchfeld
        let woerter = z.woerter, imInhalt = false
        const i = woerter ? -1 : weitere.findIndex(r => r.m === "inhalt")
        if (i >= 0) {
            woerter = weitere[i].w
            imInhalt = true
            weitere.splice(i, 1)
        }
        return { woerter: woerter, regeln: regeln, weitere: weitere, orte: z.orte, oder: z.oder, imInhalt: imInhalt }
    }
    function leistenRegel(r) {
        const wert = r.t.slice(r.t.indexOf(":") + 1)
        if ((r.m === "art" || r.m === "geaendert" || r.m === "erstellt" || r.m === "groesse")
                && regelArt(r.m).werte.some(w => w[0] === wert))
            return { art: r.m, wert: wert }
        if (r.m === "schlagwort" && r.b === "hat") {
            const marke = marken.find(x => x.toLowerCase() === r.w.toLowerCase())
            if (marke)
                return { art: "schlagwort", wert: marke }
        }
        return null
    }
    function zusammen(w, regeln, inhalt) {
        const roh = w.trim()
        const imText = inhalt === undefined ? imInhalt : inhalt
        const ohne = roh.replace(/["„“”]/g, "")
        const teile = !roh ? [] : !imText ? [roh] : [/\s/.test(ohne) ? "inhalt:\"" + ohne + "\"" : "inhalt:" + ohne]
        for (const r of regeln)
            teile.push(r.art === "schlagwort" ? "#" + (/\s/.test(r.wert) ? "\"" + r.wert + "\"" : r.wert) : r.art + ":" + r.wert)
        for (const r of weitere)
            teile.push(r.t)
        for (const o of orte)
            // Wie `wort` in suchregeln.rs: Anführungszeichen im Namen bekommen einen Rückstrich
            teile.push(/[\s"„“”]/.test(o) ? "in:\"" + o.replace(/["„“”]/g, "\\$&") + "\"" : "in:" + o)
        if (oder)
            teile.push("modus:oder")
        return teile.join(" ")
    }
    // „in den letzten 7 Tagen“ (`letzte`), „vor mehr als einem Jahr“ (`aelter`)
    function zeitraum(b, n, einheit) {
        if (b === "aelter") {
            switch (einheit) {
            case "h": return qsTr("vor mehr als einer Stunde|vor mehr als %Ln Stunden", "", n)
            case "w": return qsTr("vor mehr als einer Woche|vor mehr als %Ln Wochen", "", n)
            case "m": return qsTr("vor mehr als einem Monat|vor mehr als %Ln Monaten", "", n)
            case "j": return qsTr("vor mehr als einem Jahr|vor mehr als %Ln Jahren", "", n)
            }
            return qsTr("vor mehr als einem Tag|vor mehr als %Ln Tagen", "", n)
        }
        switch (einheit) {
        case "h": return qsTr("in der letzten Stunde|in den letzten %Ln Stunden", "", n)
        case "w": return qsTr("in der letzten Woche|in den letzten %Ln Wochen", "", n)
        case "m": return qsTr("im letzten Monat|in den letzten %Ln Monaten", "", n)
        case "j": return qsTr("im letzten Jahr|in den letzten %Ln Jahren", "", n)
        }
        return qsTr("im letzten Tag|in den letzten %Ln Tagen", "", n)
    }
    // Eine Regel in Worten: „Endung pdf, docx“, „mindestens 3 Sterne“, „geändert vor dem 31.01.2026“
    function regelText(r) {
        const zahl = r.w.replace(",", Qt.locale().decimalPoint)
        switch (r.m) {
        case "name": return (r.b === "beginnt" ? qsTr("Name beginnt mit „%1“") : qsTr("Name enthält „%1“")).arg(r.w)
        case "inhalt": return qsTr("Inhalt enthält „%1“").arg(r.w)
        case "art": return qsTr("Art %1").arg(wertName("art", r.w))
        case "endung": return qsTr("Endung %1").arg(r.w)
        case "bewertung":
            if (r.w === "1")
                return r.b === "ab" ? qsTr("mindestens 1 Stern") : r.b === "bis" ? qsTr("höchstens 1 Stern")
                                                                  : qsTr("1 Stern")
            return (r.b === "ab" ? qsTr("mindestens %1 Sterne") : r.b === "bis" ? qsTr("höchstens %1 Sterne")
                                                                                : qsTr("%1 Sterne")).arg(zahl)
        case "groesse":
            return (r.b === "kleiner" ? qsTr("kleiner als %1") : qsTr("größer als %1")).arg(zahl + " " + r.e.replace(/^(.)B$/, "$1iB"))
        case "schlagwort":
            return (r.b === "hatnicht" ? qsTr("ohne Schlagwort „%1“") : qsTr("Schlagwort „%1“")).arg(r.w)
        }
        const d = r.w.match(/^(\d{4})-(\d{2})-(\d{2})$/)
        const datum = d ? qsTr("dd.MM.yyyy").replace("yyyy", d[1]).replace("MM", d[2]).replace("dd", d[3]) : r.w
        const wann = r.b === "heute" ? qsTr("heute") : r.b === "gestern" ? qsTr("seit gestern")
                   : r.b === "letzte" || r.b === "aelter" ? zeitraum(r.b, Number(r.w), r.e)
                   : r.b === "nach" ? qsTr("nach dem %1").arg(datum)
                   : r.b === "vor" ? qsTr("vor dem %1").arg(datum) : ""
        const satz = { geaendert: qsTr("geändert %1"), erstellt: qsTr("erstellt %1"),
                       geoeffnet: qsTr("zuletzt geöffnet %1") }[r.m]
        return wann && satz ? satz.arg(wann) : r.t
    }
    // Lesbar: „Bilder · zuletzt geändert in den letzten 7 Tagen · Name enthält „Urlaub““
    function beschreibung(text) {
        const z = zerlegen(text)
        const teile = z.regeln.map(r => r.art === "art" ? wertName("art", r.wert)
                                       : r.art === "schlagwort" ? qsTr("Schlagwort „%1“").arg(r.wert)
                                       : r.art === "groesse" ? wertName("groesse", r.wert)
                                       : (r.art === "erstellt" ? qsTr("Erstellt %1") : qsTr("Zuletzt geändert %1"))
                                           .arg(wertName(r.art, r.wert)))
        for (const r of z.weitere)
            teile.push(regelText(r))
        if (z.woerter)
            teile.unshift((z.imInhalt ? qsTr("Inhalt enthält „%1“") : qsTr("Name enthält „%1“")).arg(z.woerter))
        return teile.join(" · ")
    }
    // Ein kurzer Name für einen neuen intelligenten Ordner
    function namensVorschlag(text) {
        const z = zerlegen(text)
        if (z.woerter)
            return z.woerter.replace(/^#"?|"$/g, "")
        const a = z.regeln.find(r => r.art === "art" || r.art === "schlagwort")
        if (a)
            return wertName(a.art, a.wert)
        return z.regeln.length || z.weitere.length ? beschreibung(text) : ""
    }
    function ortsName(o) {
        const heim = ordnermodell.heim
        return o === heim ? qsTr("Persönlicher Ordner") : o === "/" ? "root" : o.split("/").pop()
    }

    function suchenMit(w, regeln, inhalt) {
        const text = zusammen(w, regeln, inhalt)
        // Die erste Regel einer neuen Suche: dort suchen, wo es gewählt ist
        if (ordnermodell.suche === "" && text !== "" && suchort && suchort !== ordnermodell.ordner) {
            ortWechsel = true
            ordnermodell.oeffnen(suchort)
            ortWechsel = false
        }
        ordnermodell.suchen(text)
    }
    function regelnSetzen(neu) {
        suchenMit(woerter, neu)
    }
    // Aus dem Suchfeld: neue Wörter, die Regeln bleiben
    function woerterSuchen(w) {
        suchenMit(w, regeln)
    }
    // „Name / Inhalt“: die Wörter wandern zwischen Name und `inhalt:`
    function inhaltUmschalten(an) {
        inhaltGewaehlt = an
        if (ordnermodell.suche !== "" && woerter && an !== imInhalt)
            suchenMit(woerter, regeln, an)
    }
    function suchortSetzen(ziel) {
        if (ordnermodell.suche === "") {
            suchort = ziel
            return
        }
        const text = ordnermodell.suche
        ortWechsel = true
        ordnermodell.oeffnen(ziel)
        ortWechsel = false
        ordnermodell.suchen(text)
    }
    function regelnBeenden() {
        regelnOffen = false
        inhaltGewaehlt = false
        intelligent = ""
        if (ordnermodell.suche !== "")
            ordnermodell.suchen("")
        liste.forceActiveFocus()
    }

    // Bekommt irgendetwas in dieser Seite den Fokus, ist sie die aktive
    onActiveFocusChanged: if (activeFocus) aktiviert()

    Ordnermodell {
        id: ordnermodell
        onMeldung: text => seite.meldung(text)
        onGescheitert: text => seite.gescheitert(text)
        Component.onCompleted: {
            versteckteZeigen(seite.einstellungen.versteckte)
            ordnerZuerstSetzen(seite.einstellungen.ordnerZuerst)
            filterEinstellen(seite.einstellungen.filterArt, seite.einstellungen.filterGross)
            inhaltEinstellen(seite.einstellungen.ordnergroesse)
            fotosSetzen(seite.einstellungen.fotosZusammen)
        }
    }

    Connections {
        target: seite.einstellungen
        function onVersteckteChanged() {
            ordnermodell.versteckteZeigen(seite.einstellungen.versteckte)
        }
        function onOrdnerZuerstChanged() {
            ordnermodell.ordnerZuerstSetzen(seite.einstellungen.ordnerZuerst)
        }
        function onFilterArtChanged() {
            ordnermodell.filterEinstellen(seite.einstellungen.filterArt, seite.einstellungen.filterGross)
        }
        function onFilterGrossChanged() {
            ordnermodell.filterEinstellen(seite.einstellungen.filterArt, seite.einstellungen.filterGross)
        }
        function onOrdnergroesseChanged() {
            ordnermodell.inhaltEinstellen(seite.einstellungen.ordnergroesse)
        }
        function onFotosZusammenChanged() {
            ordnermodell.fotosSetzen(seite.einstellungen.fotosZusammen)
        }
    }

    function fokus() {
        liste.forceActiveFocus()
    }

    // Filtern (Strg+I): eine Leiste unter der Liste; was man tippt, lässt nur passende Namen stehen. Wie in Dolphin als
    // Text, Globbing oder regulärer Ausdruck, wahlweise mit Groß/Klein. Ein anderer Ordner hebt den Filter auf
    // (Ordnermodell), die Leiste geht dann mit; mit dem Schloss bleiben beide stehen.
    property bool filterOffen: false
    // Ein und aus wie ein Schalter (Knopf, Menü, Strg+I); ein Klick auf den Knopf nimmt dem Feld vorher den Fokus,
    // darum zählt nur, ob die Leiste offen ist
    function filterUmschalten() {
        filterOffen = !filterOffen
        if (filterOffen) {
            filterFeld.text = ordnermodell.filter
            filterFeld.forceActiveFocus()
        } else {
            ordnermodell.filter_fest = false
            ordnermodell.filtern("")
            liste.forceActiveFocus()
        }
    }
    // ---- nexpaper: Dateien in den Eingang (nexpaper.rs) ----
    property bool nexpaperWartet: false
    function anNexpaper(pfade) {
        if (Nexpaper.laeuft) {
            meldung(qsTr("Nach nexpaper läuft schon eine Übertragung. Warte, bis sie fertig ist."))
            return
        }
        nexpaperWartet = true
        Nexpaper.senden(pfade)
    }
    Connections {
        target: Nexpaper
        function onFertig(text, fehler) {
            if (!seite.nexpaperWartet)
                return
            seite.nexpaperWartet = false
            if (fehler)
                seite.gescheitert(qsTr("Nicht angekommen: %1").arg(text ? fehler + " " + text : fehler))
            else
                seite.meldung(text)
        }
    }

    // ---- nextrans: was in einer Schublade Fortschritt braucht (Öffnen, Hoch- und Herunterladen; nextrans.rs) ----

    // Diese Seite hat die laufende Übertragung begonnen (sie zeigt den Fortschritt und meldet das Ende)
    property bool nextransWartet: false
    // Die gezeigte Schublade, wie die Seitenleiste sie kennt (Ablauf, Recht); null, solange die Liste sie nicht hat
    readonly property var schubladeInfo: {
        Nextrans.stand
        const n = ordnermodell.schublade
        return n > 0 ? JSON.parse(Nextrans.liste()).find(s => s.nummer === n) || null : null
    }
    Connections {
        target: ordnermodell
        function onSchubladeAuftrag(art, ort, pfade) {
            if (Nextrans.laeuft) {
                seite.meldung(qsTr("Mit nextrans läuft schon eine Übertragung. Warte, bis sie fertig ist."))
                return
            }
            seite.nextransWartet = true
            if (art === "hochladen")
                Nextrans.sendenNach(ort, pfade)
            else
                Nextrans.holen(pfade, art === "oeffnen" ? "" : ort, art)
        }
    }
    Connections {
        target: Nextrans
        function onFertig(fehler, anzahl) {
            // Jede Seite, die die Schublade zeigt, liest sie neu
            if (Nextrans.aus_liste && ordnermodell.schublade === Nextrans.schublade_aktiv)
                ordnermodell.neuLaden()
            if (!seite.nextransWartet)
                return
            seite.nextransWartet = false
            if (fehler === "")
                seite.meldung(qsTr("Eine Datei in die Schublade gelegt."
                                   + "|%Ln Dateien in die Schublade gelegt.", "", anzahl))
            else
                seite.gescheitert("nextrans: " + fehler + (anzahl > 0
                    ? " " + qsTr("Eine Datei ist angekommen.|%Ln Dateien sind angekommen.", "", anzahl) : ""))
        }
        function onGeholt(fehler, zweck, pfade) {
            if (!seite.nextransWartet)
                return
            seite.nextransWartet = false
            const liste = JSON.parse(pfade)
            if (fehler !== "") {
                seite.gescheitert("nextrans: " + fehler)
                return
            }
            // Zum Öffnen geholt: wie eine Datei hier, mit dem Standardprogramm
            if (zweck === "oeffnen") {
                for (const p of liste)
                    ordnermodell.oeffnen(p)
                return
            }
            const ort = (liste.length > 0 ? liste[0].slice(0, liste[0].lastIndexOf("/")) : "")
                .replace(ordnermodell.heim, "~")
            seite.meldung(liste.length === 1
                ? Sprache.fuellen(qsTr("„%1“ heruntergeladen nach %2."), [liste[0].split("/").pop(), ort])
                : qsTr("1 Element heruntergeladen nach %1.|%Ln Elemente heruntergeladen nach %1.", "", liste.length)
                    .arg(ort))
        }
    }

    // Wer woandershin geht, beendet die Suche samt Leiste; ein Wechsel des Suchorts nicht
    property bool warSuche: false
    Connections {
        target: ordnermodell
        function onSucheChanged() {
            const s = ordnermodell.suche !== "" && !/^(zuletzt|flach):/.test(ordnermodell.suche)
            if (s && !seite.warSuche && !seite.ortWechsel && !seite.regelnOffen)
                seite.ursprung = ordnermodell.ordner
            seite.warSuche = s
        }
        function onOrdnerChanged() {
            seite.netzwerkOffen = false
            if (!seite.ortWechsel) {
                seite.regelnOffen = false
                seite.intelligent = ""
            }
        }
    }
    Connections {
        target: ordnermodell
        function onOrdnerChanged() {
            if (seite.filterOffen && !ordnermodell.filter_fest) {
                seite.filterOffen = false
                filterFeld.text = ""
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillWidth: true
            visible: seite.pfadZeigen
            implicitHeight: pfadzeile.implicitHeight + 2 * Kirigami.Units.smallSpacing
            color: Kirigami.Theme.backgroundColor
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.inherit: false

            RowLayout {
                id: pfadzeile
                anchors.fill: parent
                anchors.margins: Kirigami.Units.smallSpacing
                spacing: Kirigami.Units.smallSpacing

                // Mit mehreren Bereichen hat jeder sein eigenes Zurück, Vor und Hoch
                Row {
                    visible: seite.geteilt
                    Layout.alignment: Qt.AlignVCenter
                    opacity: seite.aktiv ? 1 : 0.55
                    Symbolknopf {
                        icon.source: "image://symbol/chevron-left"
                        beschriftung: qsTr("Zurück")
                        kuerzel: "Alt+Links"
                        focusPolicy: Qt.NoFocus
                        enabled: ordnermodell.vorher
                        onClicked: { ordnermodell.zurueck(); liste.forceActiveFocus() }
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/chevron-right"
                        beschriftung: qsTr("Vor")
                        kuerzel: "Alt+Rechts"
                        focusPolicy: Qt.NoFocus
                        enabled: ordnermodell.nachher
                        onClicked: { ordnermodell.vor(); liste.forceActiveFocus() }
                    }
                    Symbolknopf {
                        icon.source: "image://symbol/arrow-up"
                        beschriftung: qsTr("Übergeordneter Ordner")
                        kuerzel: "Alt+Hoch"
                        focusPolicy: Qt.NoFocus
                        enabled: ordnermodell.ordner !== "/" && !ordnermodell.papierkorb
                        onClicked: { ordnermodell.hoch(); liste.forceActiveFocus() }
                    }
                }
                Pfadleiste {
                    id: leiste
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignVCenter
                    modell: ordnermodell
                    netzwerk: seite.netzwerkOffen
                    // Die anderen Bereiche treten zurück, wie bei Dolphin
                    opacity: seite.aktiv ? 1 : 0.7
                    onFertig: liste.forceActiveFocus()
                }
            }
            // Klick auf die Leiste der anderen Seite macht sie zur aktiven, auch ohne den Fokus zu nehmen
            TapHandler {
                onTapped: seite.aktiviert()
            }
        }
        Kirigami.Separator {
            Layout.fillWidth: true
            visible: seite.pfadZeigen
        }

        Suchregeln {
            Layout.fillWidth: true
            visible: seite.regelnZeigen
            seite: seite
        }
        Kirigami.Separator {
            Layout.fillWidth: true
            visible: seite.regelnZeigen
        }

        // Treffer aus den gemerkten Namen eines Netzlaufwerks: von wann, und wie es genau geht
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: ordnermodell.suche !== "" && ordnermodell.namen_stand !== ""
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/file-clock"
            text: qsTr("Aus den gemerkten Dateinamen. Stand: %1").arg(ordnermodell.namen_stand)
            actions: [
                Kirigami.Action {
                    text: qsTr("Jetzt genau suchen")
                    icon.source: "image://symbol/search"
                    onTriggered: ordnermodell.genauSuchen()
                }
            ]
        }

        // Im Papierkorb: was lange liegt, zum Löschen vorschlagen (nie von selbst)
        Kirigami.InlineMessage {
            id: altesHinweis
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            readonly property var altes: {
                ordnermodell.ordneranzahl
                ordnermodell.dateianzahl
                return ordnermodell.papierkorb && !ordnermodell.laedt ? Array.from(ordnermodell.korbAltes()) : []
            }
            visible: altes.length > 0 && !seite.dialog
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/trash-2"
            text: qsTr("1 Element liegt länger als 30 Tage hier.|%Ln Elemente liegen länger als 30 Tage hier.", "", altes.length)
            actions: [
                Kirigami.Action {
                    text: qsTr("Endgültig löschen …")
                    icon.source: "image://symbol/circle-x"
                    onTriggered: liste.pfadeLoeschenFragen(altesHinweis.altes)
                }
            ]
        }

        // Als Administrator geöffnet: immer sichtbar sagen, und wie man herauskommt
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: ordnermodell.admin
            type: Kirigami.MessageType.Warning
            icon.source: "image://symbol/shield-user"
            text: qsTr("Als Administrator geöffnet, nur zum Ansehen. "
                       + "Dateien öffnen Programme hier mit deinen eigenen Rechten.")
            actions: [
                Kirigami.Action {
                    text: qsTr("Beenden", "Administrator")
                    icon.source: "image://symbol/log-out"
                    onTriggered: ordnermodell.adminBeenden()
                }
            ]
        }

        // In einer Schublade von nextrans: wessen, wie lange noch, und der Weg zum Link für Gäste
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            // Ohne Verbindung sagt die Liste selbst, was fehlt
            visible: ordnermodell.schublade > 0 && !seite.dialog && Nextrans.verbunden
            type: Kirigami.MessageType.Information
            icon.source: "qrc:/symbole/nextrans.svg"
            text: Darstellung.klartext(schubladenZeile)
            readonly property string schubladenZeile: {
                const i = seite.schubladeInfo
                const titel = ordnermodell.schublade_name || (i ? i.name : "")
                const nummer = ordnermodell.schublade
                const name = titel ? qsTr("Schublade „%1“").arg(titel) : qsTr("Schublade %1").arg(nummer)
                if (!i)
                    return ordnermodell.schublade_recht === "read" ? qsTr("%1, nur zum Lesen").arg(name) : name
                const wessen = i.eigen ? name
                    : titel ? Sprache.fuellen(qsTr("Schublade „%1“ von %2"), [titel, i.besitzer])
                    : qsTr("Schublade %1 von %2").arg(nummer).arg(i.besitzer)
                return [wessen, i.ablauf, i.recht === "read" ? qsTr("nur zum Lesen")
                                                             : qsTr("Hineinziehen oder Strg+V legt hinein")].join(" · ")
            }
            actions: [
                Kirigami.Action {
                    text: qsTr("Link für Gäste kopieren")
                    icon.source: "image://symbol/link"
                    visible: ordnermodell.schublade_recht === "owner"
                    onTriggered: liste.gastlinkKopieren()
                },
                Kirigami.Action {
                    text: qsTr("In nextrans öffnen")
                    icon.source: "image://symbol/external-link"
                    onTriggered: Qt.openUrlExternally(Nextrans.schubladeAdresse(ordnermodell.schublade))
                }
            ]
        }

        // Was mit nextrans gerade hinaus- oder hereingeht (von dieser Seite begonnen)
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: Nextrans.laeuft && seite.nextransWartet
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/" + (Nextrans.richtung === "hoch" ? "upload" : "download")
            readonly property string wieWeit: Nextrans.gesamt > 0
                ? " · " + qsTr("%1 % von %2").arg(Math.floor(100 * Nextrans.gesendet / Nextrans.gesamt))
                            .arg(Qt.locale().formattedDataSize(Nextrans.gesamt, 1)) : ""
            text: Darstellung.klartext((Nextrans.richtung === "hoch" ? qsTr("Lädt nach nextrans hoch: %1")
                                                                     : qsTr("Lädt von nextrans herunter: %1"))
                                       .arg((Nextrans.datei || "…") + wieWeit))
            actions: [
                Kirigami.Action {
                    text: qsTr("Abbrechen")
                    icon.source: "image://symbol/x"
                    onTriggered: Nextrans.abbrechen()
                }
            ]
        }

        // Auf einer Karte, Kamera oder dem iPhone: die Fotos anbieten
        Kirigami.InlineMessage {
            id: fotohinweis
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            readonly property var geraet: seite.netzwerkOffen ? null : seite.fotoGeraet
            // Weggeklickt gilt für dieses Gerät in diesem Tab
            property string still: ""
            visible: geraet !== null && still !== geraet.kennung
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/camera"
            text: qsTr("Hier liegen Fotos. nexplorer kann sie nach Aufnahmedatum sortiert importieren.")
            actions: [
                Kirigami.Action {
                    text: qsTr("Fotos importieren …")
                    icon.source: "image://symbol/import"
                    onTriggered: seite.fotosImportieren(fotohinweis.geraet)
                },
                Kirigami.Action {
                    text: qsTr("Ausblenden")
                    icon.source: "image://symbol/x"
                    onTriggered: fotohinweis.still = fotohinweis.geraet.kennung
                }
            ]
        }

        // Im Archiv: sagen, dass es nur zum Lesen ist, und wie man es ändert oder verlässt
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: ordnermodell.archiv !== ""
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/archive"
            text: Darstellung.klartext(qsTr("Archiv „%1“, nur zum Lesen. Kopieren und Herausziehen geht; "
                                            + "zum Ändern erst entpacken.")
                                       .arg(ordnermodell.archiv.slice(ordnermodell.archiv.lastIndexOf("/") + 1)))
            actions: [
                Kirigami.Action {
                    text: qsTr("Entpacken")
                    icon.source: "image://symbol/package-open"
                    onTriggered: ordnermodell.entpacken([ordnermodell.archiv], "")
                },
                Kirigami.Action {
                    text: qsTr("Schließen")
                    icon.source: "image://symbol/x"
                    onTriggered: ordnermodell.archivVerlassen()
                }
            ]
        }

        // Der Papierkorb eines NAS: gewöhnliche Ordner, aus denen sich Gelöschtes zurücklegen lässt
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: ordnermodell.netzkorb_von !== "" && !seite.netzwerkOffen
            type: Kirigami.MessageType.Information
            text: Darstellung.klartext(qsTr("Papierkorb von „%1“. Gelöschtes liegt hier im selben Ordner wie vorher.")
                                       .arg(ordnermodell.netzkorb_von))
            actions: [
                Kirigami.Action {
                    text: qsTr("Auswahl zurücklegen")
                    icon.source: "image://symbol/undo-2"
                    enabled: liste.auswahlAnzahl > 0
                    onTriggered: liste.zuruecklegen()
                }
            ]
        }

        // Was die Regeln dieses Ordners vorschlagen
        Regelbalken {
            id: regelbalken
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            seite: seite
        }

        // Was gerade zu nexpaper hinausgeht (von dieser Seite begonnen)
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: Nexpaper.laeuft && seite.nexpaperWartet
            type: Kirigami.MessageType.Information
            icon.source: "image://symbol/upload"
            text: qsTr("Schickt an nexpaper: %1 %").arg(Math.round(Nexpaper.anteil * 100))
            actions: [
                Kirigami.Action {
                    text: qsTr("Abbrechen")
                    icon.source: "image://symbol/x"
                    onTriggered: Nexpaper.abbrechen()
                }
            ]
        }

        // Ein Netzlaufwerk, das nicht antwortet: sagen, statt nur leer zu bleiben. Das Einlesen läuft weiter.
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: ordnermodell.langsam
            type: Kirigami.MessageType.Warning
            text: ordnermodell.schublade > 0
                  ? qsTr("nextrans antwortet nicht. nexplorer wartet bis zu 20 Sekunden; "
                         + "du kannst inzwischen woanders hingehen.")
                  : qsTr("Das Laufwerk antwortet nicht. nexplorer wartet weiter; "
                         + "du kannst inzwischen woanders hingehen.")
            actions: [
                Kirigami.Action {
                    text: qsTr("Zurück")
                    icon.source: "image://symbol/chevron-left"
                    enabled: ordnermodell.vorher
                    onTriggered: ordnermodell.zurueck()
                }
            ]
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            Loader {
                id: netzwerkLader
                active: false
                visible: seite.netzwerkOffen
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: Component {
                    Netzwerkansicht {
                        seite: seite
                        onServerEinrichten: f => seite.serverEinrichten(f)
                        onGeraetOeffnen: g => seite.geraetOeffnen(g)
                    }
                }
            }

            Dateiliste {
                id: liste
                visible: !seite.netzwerkOffen
                Layout.fillWidth: true
                Layout.fillHeight: true
                focus: true
                modell: ordnermodell
                dialog: seite.dialog
                einzeln: seite.einzeln
                onAnNexpaper: pfade => seite.anNexpaper(pfade)
                onVersteckteUmschalten: ordnermodell.versteckteZeigen(!ordnermodell.versteckte)
                einfacherKlick: seite.einstellungen.einfacherKlick
                aufspringen: seite.einstellungen.aufspringen
                endungen: seite.einstellungen.endungen
                streifen: seite.einstellungen.streifen
                jeOrdner: seite.einstellungen.ansichtJeOrdner
                // Im Netz nur auf Wunsch: Ganze Dateien zu lesen wäre dort zu langsam, es gibt nur kleine Bilder
                vorschauen: seite.einstellungen.vorschauen && ordnermodell.archiv === ""
                    && (!ordnermodell.netz || (vorschauenNetz && ordnermodell.schublade === 0))
                vorschauenNetz: seite.einstellungen.vorschauenNetz
                // Eine einzelne Datei auch im Netz ohne den Schalter: Er schont das Netz bei Ordnern voller Bilder
                vorschauRechts: seite.einstellungen.vorschauen && ordnermodell.archiv === "" && ordnermodell.schublade === 0
                gegenueber: seite.gegenueber
                wechselbar: seite.geteilt
                onMeldung: text => seite.meldung(text)
                onGescheitert: text => seite.gescheitert(text)
                onWechseln: seite.wechseln()
                onSucheVerlassen: if (seite.regelnZeigen) seite.regelnBeenden()
                onFilterAufheben: {
                    if (seite.filterOffen) {
                        seite.filterUmschalten()
                    } else {
                        ordnermodell.filtern("")
                        liste.forceActiveFocus()
                    }
                }
                onNeuerTab: pfad => seite.neuerTab(pfad)
                onVergleichen: seite.vergleichen()
                onStatistikZeigen: pfad => seite.statistikZeigen(pfad)
                onOrdnerregelnZeigen: pfad => regelbalken.regelnZeigen(pfad)
                onFassungenZeigen: pfad => seite.fassungenZeigen(pfad)
                onNachOrt: verschieben => seite.nachOrt(verschieben)
                onPdfBearbeiten: (pfade, alsNeue) => seite.pdfBearbeiten(pfade, alsNeue)
            }

            // Informationsleiste rechts (F11), außer in der Spaltenansicht, die ihre eigene Vorschau hat
            Infoleiste {
                Layout.fillHeight: true
                Layout.preferredWidth: implicitWidth
                visible: seite.einstellungen.infoleiste && !liste.spaltenZeigen && !seite.netzwerkOffen && !seite.dialog
                liste: liste
                breite: seite.einstellungen.infobreite
                onBreiteGezogen: px => seite.einstellungen.infobreite = px
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            visible: seite.filterOffen
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: seite.filterOffen
            spacing: Kirigami.Units.smallSpacing

            Symbolknopf {
                icon.source: ordnermodell.filter_fest ? "image://symbol/lock" : "image://symbol/lock-open"
                beschriftung: ordnermodell.filter_fest ? qsTr("Filter bleibt beim Ordnerwechsel stehen")
                                                       : qsTr("Filter beim Ordnerwechsel behalten")
                checkable: true
                checked: ordnermodell.filter_fest
                onToggled: ordnermodell.filter_fest = checked
            }
            Kirigami.SearchField {
                id: filterFeld
                Layout.fillWidth: true
                placeholderText: seite.einstellungen.filterArt === 1 ? qsTr("Filtern mit Muster, etwa *.pdf …")
                               : seite.einstellungen.filterArt === 2 ? qsTr("Filtern mit regulärem Ausdruck …")
                               : qsTr("Filtern nach Namen …")
                // Ein ungültiger Ausdruck: roter Rand, die Liste bleibt ungefiltert
                Rectangle {
                    anchors.fill: parent
                    visible: ordnermodell.filter_fehler !== ""
                    color: "transparent"
                    radius: Kirigami.Units.cornerRadius
                    border.width: 1
                    border.color: Kirigami.Theme.negativeTextColor
                }
                focusSequences: []
                // Schon beim Tippen, ohne die Wartezeit der Suche: es filtert nur, was schon da ist
                delaySearch: false
                onTextChanged: ordnermodell.filtern(text)
                Keys.onEscapePressed: seite.filterUmschalten()
                Keys.onDownPressed: liste.forceActiveFocus()
                Keys.onReturnPressed: liste.forceActiveFocus()
                Keys.onEnterPressed: liste.forceActiveFocus()
            }
            QQC2.Label {
                visible: ordnermodell.filter !== "" || ordnermodell.filter_fehler !== ""
                Layout.maximumWidth: Kirigami.Units.gridUnit * 18
                elide: Text.ElideRight
                text: ordnermodell.filter_fehler !== "" ? ordnermodell.filter_fehler
                    : ordnermodell.ordneranzahl + ordnermodell.dateianzahl === 0 ? qsTr("Nichts passt")
                    : qsTr("1 passend|%Ln passend", "", ordnermodell.ordneranzahl + ordnermodell.dateianzahl)
                color: ordnermodell.filter_fehler !== "" ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                opacity: ordnermodell.filter_fehler !== "" ? 1 : 0.7
            }
            Symbolknopf {
                icon.source: "image://symbol/case-sensitive"
                beschriftung: qsTr("Groß- und Kleinschreibung beachten")
                checkable: true
                checked: seite.einstellungen.filterGross
                onToggled: seite.einstellungen.filterGross = checked
            }
            QQC2.ComboBox {
                id: filterArt
                model: [qsTr("Einfacher Text"), qsTr("Muster mit * und ?"), qsTr("Regulärer Ausdruck")]
                currentIndex: seite.einstellungen.filterArt
                onActivated: i => seite.einstellungen.filterArt = i
                QQC2.ToolTip.text: currentIndex === 1 ? qsTr("* steht für beliebig viele Zeichen, ? für eines, "
                                                             + "[abc] für eines davon; "
                                                             + "das Muster gilt für den ganzen Namen")
                                 : currentIndex === 2 ? qsTr("Wird im Namen gesucht, etwa \\d{4} für vier Ziffern "
                                                             + "oder ^IMG für Namen, die so beginnen")
                                 : qsTr("Zeigt alle Namen, in denen der Text vorkommt")
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            }
            Symbolknopf {
                icon.source: "image://symbol/x"
                beschriftung: qsTr("Filter schließen")
                kuerzel: "Esc"
                onClicked: seite.filterUmschalten()
            }
        }
    }
}
