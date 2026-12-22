// Die Anordnung eines Fensters: beliebig viele Bereiche nebeneinander und untereinander, jeder mit seinen eigenen Tabs
// (Bereich.qml, Tableiste.qml). Der Baum aus Teilungen und Bereichen ist ein einfaches Objekt (Form und Regeln in
// nex-core wurzel.rs, über das Singleton Anordnungsbaum), nach jeder Änderung neu zugewiesen; daraus rechnet Rust
// aus, wo jeder Bereich und jede Naht liegt.
//
// Jeder Tab ist genau eine Seite (Seite.qml). Die Seiten liegen flach in diesem Item und werden nur an das Rechteck
// ihres Bereichs gelegt, sichtbar ist je Bereich der aktive Tab. Zieht ein Tab um, ändern sich nur Daten, keine
// Objekte: Liste, Auswahl, Verlauf und Rollposition bleiben. Eine Seite entsteht erst, wenn ihr Tab zum ersten Mal
// gezeigt wird; die erste ist fest und wird nur wiederverwendet.
//
// Das Fenster arbeitet mit `seite` (aktiver Tab des aktiven Bereichs) und `gegenueber` (aktiver Tab des zuletzt
// aktiven anderen Bereichs: wohin „hinüber“ geht).
//
// Einen Tab zieht man mit der Maus (Tableiste.qml meldet Beginn, Bewegung, Ende hierher, kein Drag/QDrag: das bleibt
// den Dateien). Solange liegt über allem eine Ebene mit den Zielen: das Kreuz im Bereich unter dem Zeiger, die Nähte,
// die Ränder; dazu die Tab-Leisten. Welche Ziele es gibt und wo der Tab danach steht, rechnet Rust aus (ziele); die
// Vorschau ist genau dieses Rechteck. Strg kopiert, Esc oder ein Wechsel aus dem Fenster bricht ab.
//
// Strg+Alt+Pfeil wechselt in den Nachbarbereich, Strg+Alt+Umschalt+Pfeil dockt den aktiven Tab dort an (gibt es
// keinen, wird der eigene Bereich an dieser Seite geteilt). `sitzung` und `wiederherstellen` sind die ganze
// Anordnung als JSON für den nächsten Start; `geaendert` meldet, wenn sich daran etwas geändert hat.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Item {
    id: wurzel

    required property var fenster
    // Baum, aktiver Bereich oder ein Ordner eines Tabs haben sich geändert (für die Sitzung)
    signal geaendert()
    // Die Statuszeile des Fensters steht unter dem aktiven Bereich; so hoch ist sie
    property real statusHoehe: 0
    readonly property real tabHoehe: Math.round(Kirigami.Units.gridUnit * 1.9)

    property var baum: ({ t: "p", id: "b1", tabs: ["t1"], a: 0 })
    // Der aktive Bereich und die zuletzt aktiven davor (neueste zuerst): daraus das Gegenüber
    property string aktiv: "b1"
    property var verlauf: ["b1"]
    // Je Tab: wohin er schaut, solange er noch keine Seite hat, und seine Seite
    property var tabs: ({ t1: { ort: "", seite: ersteSeite } })
    property int zaehler: 1

    readonly property var masse: ({
        fuge: 1,
        mitte: mittelleiste.implicitWidth,
        mindestBreite: Kirigami.Units.gridUnit * 12,
        mindestHoehe: Kirigami.Units.gridUnit * 10
    })
    readonly property var flaechen: JSON.parse(Anordnungsbaum.flaechen(JSON.stringify(baum), JSON.stringify(masse),
                                                                       width, height))
    readonly property var reihe: flaechen.reihe || []
    readonly property int anzahl: reihe.length
    readonly property string gegenueberId: {
        const n = verlauf.find(b => b !== aktiv && reihe.indexOf(b) >= 0)
        return n || reihe.find(b => b !== aktiv) || ""
    }
    readonly property string aktiverTab: aktivTab(aktiv)
    readonly property Seite seite: seiteVon(aktiverTab) || ersteSeite
    readonly property Seite gegenueber: gegenueberId ? seiteVon(aktivTab(gegenueberId)) : null
    readonly property int tabAnzahl: Object.keys(tabs).length
    // Wo die Statuszeile steht: unter dem aktiven Bereich
    readonly property var statusFlaeche: {
        const r = flaechen.bereiche ? flaechen.bereiche[aktiv] : null
        return r ? { x: r.x, y: r.y + r.h - statusHoehe, w: r.w } : { x: 0, y: height - statusHoehe, w: width }
    }

    // ── Den Baum lesen ──
    function bereicheIn(k) {
        return k.t === "p" ? [k] : [].concat(...k.k.map(bereicheIn))
    }
    function knoten(bid) {
        return bereicheIn(baum).find(b => b.id === bid) || null
    }
    function bereichVon(tab) {
        const b = bereicheIn(baum).find(b => b.tabs.indexOf(tab) >= 0)
        return b ? b.id : ""
    }
    function aktivTab(bid) {
        const b = knoten(bid)
        return b ? b.tabs[b.a] : ""
    }
    function seiteVon(tab) {
        const e = tabs[tab]
        return e ? e.seite : null
    }
    function tabVon(s) {
        return Object.keys(tabs).find(t => tabs[t].seite === s) || ""
    }
    function tabsVon(bid) {
        const b = knoten(bid)
        return b ? b.tabs : []
    }
    // Wohin ein Tab schaut, so, dass `oeffnen` es wieder versteht
    function ortVon(tab) {
        const e = tabs[tab]
        return !e ? "" : e.seite ? fenster.ort(e.seite.modell) : e.ort
    }

    // Name, Pfad und Symbol eines Tabs
    function tabTitel(tab) {
        const e = tabs[tab]
        if (!e)
            return ""
        if (e.seite)
            return fenster.ortsName(e.seite)
        return e.ort === "trash:/" ? qsTr("Papierkorb") : e.ort === "/" ? "/"
            : fenster.netzWurzelName(e.ort) || e.ort.split("/").pop()
    }
    function tabPfad(tab) {
        const e = tabs[tab]
        if (!e)
            return ""
        const o = e.seite ? (e.seite.modell.papierkorb ? "trash:/" : e.seite.modell.ordner) : e.ort
        return o === "trash:/" ? qsTr("Papierkorb") : o
    }
    function tabSymbol(tab) {
        const s = seiteVon(tab)
        return !s ? (ortVon(tab) === "trash:/" ? "trash-2" : ortVon(tab).startsWith("nextrans:/") ? "archive" : "folder")
            : s.liste.zuletzt ? "clock" : s.liste.flach ? "layers" : s.modell.suche ? "search" : s.modell.papierkorb ? "trash-2"
            : s.modell.schublade > 0 ? "archive" : "folder"
    }

    // ── Seiten ──
    // Die Seite eines Tabs, notfalls jetzt gebaut und an den Ort geschickt, an dem der Tab steht
    function seiteFuer(tab) {
        const e = tabs[tab]
        if (!e)
            return null
        if (e.seite)
            return e.seite
        let s
        if (ersteSeite.tab === "") {
            s = ersteSeite
        } else {
            s = seitenVorlage.createObject(wurzel, { einstellungen: fenster.einstellungen })
        }
        s.tab = tab
        s.modell.wiederkommen(e.ort || s.modell.heim)
        const neu = Object.assign({}, tabs)
        neu[tab] = { ort: "", seite: s }
        tabs = neu
        return s
    }

    function neueId(art) {
        zaehler += 1
        return art + zaehler
    }

    // ── Ändern ──
    // Alles läuft hierüber: neuer Baum, aktiver Bereich; die Seiten der sichtbaren Tabs gibt es danach
    function setzen(neuerBaum, neuAktiv) {
        for (const b of bereicheIn(neuerBaum))
            seiteFuer(b.tabs[b.a])
        baum = neuerBaum
        if (neuAktiv)
            aktivieren(neuAktiv)
        else if (!knoten(aktiv))
            aktivieren(gegenueberId || reihe[0])
    }

    function aktivieren(bid) {
        if (!bid || !knoten(bid))
            return
        aktiv = bid
        verlauf = [bid].concat(verlauf.filter(b => b !== bid && knoten(b))).slice(0, 16)
    }

    // Eine Seite bekam den Fokus: ihr Bereich ist der aktive
    function seiteAktiv(s) {
        const t = tabVon(s)
        const b = bereichVon(t)
        if (b && aktivTab(b) === t)
            aktivieren(b)
    }

    // Den Tab in seinem Bereich zeigen und dorthin wechseln
    function tabZeigen(tab) {
        const b = bereichVon(tab)
        if (!b)
            return
        seiteFuer(tab)
        baum = JSON.parse(Anordnungsbaum.tabZeigen(JSON.stringify(baum), tab))
        aktivieren(b)
        seiteVon(tab).fokus()
    }

    // Ein neuer Tab hinter `nach` (sonst hinter dem aktiven Tab), in `pfad` (leer: wo `nach` gerade ist). `zeigen`
    // wechselt gleich hinein; sonst entsteht er im Hintergrund und bekommt seine Seite erst beim ersten Zeigen.
    function neuerTab(pfad, nach, zeigen) {
        const vor = nach || aktiverTab
        const ziel = pfad || ortVon(vor) || seite.modell.heim
        const tab = neueId("t")
        const neu = Object.assign({}, tabs)
        neu[tab] = { ort: ziel, seite: null }
        tabs = neu
        const b = bereichVon(vor) || aktiv
        const stelle = tabsVon(b).indexOf(vor)
        const vorher = aktivTab(b)
        let n = JSON.parse(Anordnungsbaum.tabEinfuegen(JSON.stringify(baum), b, stelle < 0 ? -1 : stelle + 1, tab))
        if (!zeigen)
            n = JSON.parse(Anordnungsbaum.tabZeigen(JSON.stringify(n), vorher))
        setzen(n)
        if (zeigen) {
            aktivieren(b)
            seiteFuer(tab).fokus()
        }
        return tab
    }

    // Schließt einen Tab. Der letzte eines Bereichs nimmt den Bereich mit, die Nachbarn rücken zusammen. Gibt den Ort
    // zurück, an dem er stand.
    function tabSchliessen(tab) {
        const e = tabs[tab]
        if (!e)
            return ""
        const ort = ortVon(tab)
        const warAktiv = bereichVon(tab) === aktiv
        const rest = Anordnungsbaum.tabEntfernen(JSON.stringify(baum), tab)
        if (rest === "")
            return ort
        const neu = Object.assign({}, tabs)
        delete neu[tab]
        tabs = neu
        setzen(JSON.parse(rest))
        if (e.seite === ersteSeite) {
            ersteSeite.tab = ""
        } else if (e.seite) {
            e.seite.visible = false
            e.seite.destroy()
        }
        if (warAktiv || !knoten(aktiv))
            seite.fokus()
        return ort
    }

    // F3: ein Bereich wird rechts geteilt, der neue zeigt denselben Ordner. Bei mehreren Bereichen löst sich der
    // aktive auf, seine Tabs gehen ans Ende des Gegenübers.
    function teilen() {
        if (anzahl <= 1) {
            const tab = neueId("t")
            const neu = Object.assign({}, tabs)
            neu[tab] = { ort: ortVon(aktiverTab), seite: null }
            tabs = neu
            const bereich = { t: "p", id: neueId("b"), tabs: [tab], a: 0 }
            setzen(JSON.parse(Anordnungsbaum.teilen(JSON.stringify(baum), aktiv, "r", JSON.stringify(bereich))))
            // Der bisherige bleibt aktiv, der neue wird sein Gegenüber
            verlauf = [aktiv, bereich.id].concat(verlauf.filter(b => b !== aktiv))
            seite.fokus()
            return
        }
        const ziel = gegenueberId
        const vorne = aktiverTab
        let n = JSON.stringify(baum)
        for (const t of tabsVon(aktiv).slice()) {
            n = Anordnungsbaum.tabEntfernen(n, t)
            n = Anordnungsbaum.tabEinfuegen(n, ziel, -1, t)
        }
        n = Anordnungsbaum.tabZeigen(n, vorne)
        setzen(JSON.parse(n), ziel)
        seite.fokus()
    }

    // Tab-Taste: zum nächsten Bereich in Lesereihenfolge
    function naechsterBereich() {
        if (anzahl < 2)
            return
        const b = reihe[(reihe.indexOf(aktiv) + 1) % anzahl]
        aktivieren(b)
        seite.fokus()
    }

    function nahtZiehen(teilung, i, pos) {
        const m = Object.assign({ breite: width, hoehe: height }, masse)
        baum = JSON.parse(Anordnungsbaum.nahtZiehen(JSON.stringify(baum), JSON.stringify(m), teilung, i, pos))
    }
    function gleichVerteilen(teilung) {
        baum = JSON.parse(Anordnungsbaum.gleichVerteilen(JSON.stringify(baum), teilung))
    }

    // Alle Seiten, die es gibt
    function alleSeiten() {
        const alle = Object.keys(tabs).map(t => tabs[t].seite).filter(s => !!s)
        return alle.indexOf(ersteSeite) < 0 ? alle.concat([ersteSeite]) : alle
    }

    // Wo die Seite eines Tabs liegt: im Rechteck ihres Bereichs unter dessen Tab-Leiste, im aktiven Bereich über der
    // Statuszeile
    function platz(tab) {
        const b = bereichVon(tab)
        const r = b && flaechen.bereiche ? flaechen.bereiche[b] : null
        if (!r || aktivTab(b) !== tab)
            return { x: 0, y: 0, w: 0, h: 0, sichtbar: false }
        const unten = b === aktiv ? statusHoehe : 0
        return { x: r.x, y: r.y + tabHoehe, w: r.w, h: Math.max(0, r.h - tabHoehe - unten), sichtbar: true }
    }

    // ── Einen Tab ziehen ──
    QtObject {
        id: zug
        property bool aktiv: false
        property string tab: ""
        property bool kopieren: false
        // Die Ziele aus Rust (ohne die Tab-Leisten)
        property var angebote: []
        property point zeiger
        // Der Bereich unter dem Zeiger, das Ziel dort (ein Angebot oder eine Stelle in einer Tab-Leiste) und, bei
        // einer Tab-Leiste, wo die Einfügemarke steht
        property string ueber: ""
        property var ziel: null
        property var marke: null
        property var vorherFokus: null
    }
    // Der Tab, der gerade gezogen wird (in seiner Leiste blass)
    readonly property string gezogen: zug.aktiv ? zug.tab : ""

    // Größen der Ziele
    readonly property real kreuzMitte: Math.round(Kirigami.Units.gridUnit * 2.6)
    readonly property real kreuzSeite: Math.round(Kirigami.Units.gridUnit * 1.5)
    readonly property real kreuzLuecke: Math.round(Kirigami.Units.gridUnit * 0.35)
    readonly property real zielLang: Math.round(Kirigami.Units.gridUnit * 2.5)
    readonly property real zielKurz: Math.round(Kirigami.Units.gridUnit * 1.8)
    readonly property real randAbstand: Math.round(Kirigami.Units.gridUnit * 0.5)

    function masseGanz() {
        return JSON.stringify(Object.assign({ breite: width, hoehe: height }, masse))
    }
    function angebote(tab, kopieren) {
        return JSON.parse(Anordnungsbaum.ziele(JSON.stringify(baum), masseGanz(), tab, kopieren))
    }
    function zieleRechnen() {
        zug.angebote = angebote(zug.tab, zug.kopieren)
    }

    // Wo das Feld eines Ziels liegt
    function knopf(a) {
        if (a.k === "rand") {
            const quer = a.seite === "l" || a.seite === "r"
            const w = quer ? zielKurz : zielLang, h = quer ? zielLang : zielKurz
            return {
                x: a.seite === "l" ? randAbstand : a.seite === "r" ? width - w - randAbstand : (width - w) / 2,
                // Oben unter den Tab-Leisten, damit es keinen Tab verdeckt
                y: a.seite === "t" ? tabHoehe + randAbstand : a.seite === "b" ? height - h - randAbstand : (height - h) / 2,
                w: w, h: h
            }
        }
        const mx = a.bei.x + a.bei.w / 2, my = a.bei.y + a.bei.h / 2
        if (a.k === "naht") {
            const senkrecht = a.bei.h >= a.bei.w
            const w = senkrecht ? zielKurz : zielLang, h = senkrecht ? zielLang : zielKurz
            return { x: mx - w / 2, y: my - h / 2, w: w, h: h }
        }
        const c = kreuzMitte, s = kreuzSeite, g = kreuzLuecke
        switch (a.seite) {
        case "l": return { x: mx - c / 2 - g - s, y: my - c / 2, w: s, h: c }
        case "r": return { x: mx + c / 2 + g, y: my - c / 2, w: s, h: c }
        case "t": return { x: mx - c / 2, y: my - c / 2 - g - s, w: c, h: s }
        case "b": return { x: mx - c / 2, y: my + c / 2 + g, w: c, h: s }
        default: return { x: mx - c / 2, y: my - c / 2, w: c, h: c }
        }
    }
    // Die Ziele, die gerade zu sehen sind: Nähte und Ränder immer, das Kreuz nur im Bereich unter dem Zeiger
    readonly property var sichtbareZiele: zug.aktiv
        ? zug.angebote.filter(a => a.k !== "kreuz" || a.bereich === zug.ueber) : []

    function bereichBei(p) {
        const b = flaechen.bereiche || {}
        return reihe.find(id => {
            const r = b[id]
            return p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h
        }) || ""
    }

    function treffer() {
        const p = zug.zeiger
        zug.ueber = bereichBei(p)
        for (const a of sichtbareZiele) {
            const r = knopf(a)
            if (p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h) {
                zug.ziel = a
                zug.marke = null
                return
            }
        }
        // Über einer Tab-Leiste: genau dort einreihen
        const r = zug.ueber ? flaechen.bereiche[zug.ueber] : null
        const obj = zug.ueber ? bereichObjekte[zug.ueber] : null
        if (r && obj && p.y < r.y + tabHoehe) {
            const s = obj.leiste.stelleBei(p)
            zug.ziel = { k: "leiste", bereich: zug.ueber, stelle: s.stelle }
            zug.marke = { x: s.x, y: r.y, h: tabHoehe }
            return
        }
        zug.ziel = null
        zug.marke = null
    }

    function kopierenSetzen(k) {
        if (!zug.aktiv || k === zug.kopieren)
            return
        zug.kopieren = k
        zieleRechnen()
        treffer()
    }

    function ziehenBeginnen(tab, p, strg) {
        zug.tab = tab
        zug.kopieren = strg
        zug.zeiger = p
        zug.vorherFokus = fenster.activeFocusItem
        zieleRechnen()
        zug.aktiv = true
        tasten.forceActiveFocus()
        treffer()
    }

    function ziehenBewegen(p, strg) {
        if (!zug.aktiv)
            return
        zug.zeiger = p
        if (strg !== zug.kopieren)
            kopierenSetzen(strg)
        else
            treffer()
    }

    function ziehenAbbrechen() {
        if (!zug.aktiv)
            return
        zug.aktiv = false
        zug.ziel = null
        zug.marke = null
        if (zug.vorherFokus)
            zug.vorherFokus.forceActiveFocus()
        else
            seite.fokus()
    }

    function ziehenEnde() {
        if (!zug.aktiv)
            return
        const ziel = zug.ziel
        const tab = zug.tab
        const kopieren = zug.kopieren
        ziehenAbbrechen()
        if (ziel)
            ablegen(tab, ziel, kopieren)
    }

    // Legt den Tab am Ziel ab (mit `kopieren` einen neuen Tab mit demselben Ordner). Sein Bereich wird aktiv.
    function ablegen(tab, ziel, kopieren) {
        let kopie = ""
        if (kopieren) {
            kopie = neueId("t")
            const neu = Object.assign({}, tabs)
            neu[kopie] = { ort: ortVon(tab), seite: null }
            tabs = neu
        }
        const z = Object.assign({}, ziel)
        delete z.bei
        delete z.vorschau
        const n = JSON.parse(Anordnungsbaum.ablegen(JSON.stringify(baum), tab, kopie, JSON.stringify(z), neueId("b")))
        const wandert = kopie || tab
        const wohin = bereicheIn(n).find(b => b.tabs.indexOf(wandert) >= 0)
        if (!wohin) {
            if (kopie) {
                const neu = Object.assign({}, tabs)
                delete neu[kopie]
                tabs = neu
            }
            return
        }
        setzen(n, wohin.id)
        seiteFuer(wandert).fokus()
    }

    // ── Dateien auf einen Tab ──
    // Wohin auf einem Tab abgelegte Dateien gehen: sein Ordner, "trash:/" beim Papierkorb, leer, wenn dort nichts
    // hingehört (Suche, Zuletzt verwendet, Archiv, …)
    function ablageZiel(tab) {
        const s = seiteVon(tab)
        if (s) {
            if (s.modell.papierkorb)
                return "trash:/"
            if (s.liste.inSchublade)
                return s.liste.schubladeSchreibbar && !s.modell.suche ? s.modell.ordner : ""
            return s.modell.suche || s.liste.zuletzt || !s.liste.schreibbar ? "" : s.modell.ordner
        }
        const o = tabs[tab] ? tabs[tab].ort : ""
        return o === "trash:/" || o.startsWith("/") ? o : ""
    }
    // Dateien (Adressen) auf einem Tab losgelassen: in seinen Ordner, mit der Frage „verschieben oder kopieren“
    function dateienAblegen(tab, uris) {
        const ziel = ablageZiel(tab)
        const dateien = uris.filter(u => u.startsWith("file:"))
        if (!ziel || dateien.length === 0)
            return false
        if (ziel === "trash:/") {
            seite.modell.wegwerfenAdressen(dateien)
            return true
        }
        // In eine Schublade: hochladen, ohne „verschieben oder kopieren“ (das Original bleibt)
        if (ziel.startsWith("nextrans:/")) {
            seite.modell.ablegen(dateien, ziel, false)
            return true
        }
        return seite.liste.ablegenFragen(dateien, ziel)
    }

    // ── Mit der Tastatur: Nachbarbereiche ──
    // l, r, t, b
    function nachbar(seite) {
        return Anordnungsbaum.nachbar(JSON.stringify(baum), masseGanz(), aktiv, seite)
    }

    // Strg+Alt+Pfeil: in den Nachbarbereich
    function fokusRichtung(seite) {
        const n = nachbar(seite)
        if (!n)
            return false
        aktivieren(n)
        seiteFuer(aktivTab(n)).fokus()
        return true
    }

    // Strg+Alt+Umschalt+Pfeil: den aktiven Tab in den Nachbarbereich, sonst den eigenen Bereich an dieser Seite teilen
    function andockenRichtung(seite) {
        const tab = aktiverTab
        const n = nachbar(seite)
        if (n) {
            ablegen(tab, { k: "kreuz", bereich: n }, false)
            return ""
        }
        if (tabsVon(aktiv).length < 2)
            return qsTr("Daneben ist kein Bereich.")
        const z = angebote(tab, false).find(a => a.k === "kreuz" && a.bereich === aktiv && a.seite === seite)
        if (!z)
            return qsTr("Für einen weiteren Bereich ist hier zu wenig Platz.")
        ablegen(tab, z, false)
        return ""
    }

    // ── Sitzung ──
    // Die ganze Anordnung zum Speichern: Baum, aktiver Bereich, die zuletzt aktiven davor und wohin jeder Tab schaut
    function sitzung() {
        const orte = {}
        for (const t of Object.keys(tabs))
            orte[t] = ortVon(t)
        return { v: 1, baum: baum, aktiv: aktiv, verlauf: verlauf, orte: orte }
    }

    // Holt eine gespeicherte Anordnung zurück; die Seiten entstehen erst, wenn ihr Tab zu sehen ist. Ist der Text
    // unbrauchbar, bleibt alles, wie es ist (false). Was das Fenster vorher zeigte, geht dabei zu.
    function wiederherstellen(text) {
        let d = null
        try {
            d = JSON.parse(text)
        } catch (e) {
            return false
        }
        if (!d || d.v !== 1 || !d.baum)
            return false
        const geprueft = Anordnungsbaum.pruefen(JSON.stringify(d.baum))
        if (!geprueft)
            return false
        const neuerBaum = JSON.parse(geprueft)
        const orte = d.orte || {}
        const bereiche = bereicheIn(neuerBaum)
        const neu = {}
        let hoechste = zaehler
        const zahl = id => {
            const n = parseInt(String(id).slice(1), 10)
            if (n > hoechste)
                hoechste = n
        }
        for (const b of bereiche) {
            zahl(b.id)
            for (const t of b.tabs) {
                zahl(t)
                neu[t] = { ort: typeof orte[t] === "string" ? orte[t] : "", seite: null }
            }
        }
        // Die bisherigen Seiten weg, bevor neue Tabs dieselben Kennungen bekommen
        for (const s of alleSeiten()) {
            s.tab = ""
            if (s !== ersteSeite) {
                s.visible = false
                s.destroy()
            }
        }
        tabs = neu
        zaehler = hoechste
        const da = id => bereiche.some(b => b.id === id)
        verlauf = (Array.isArray(d.verlauf) ? d.verlauf : []).filter(da)
        setzen(neuerBaum, da(d.aktiv) ? d.aktiv : bereiche[0].id)
        return true
    }
    onAktivChanged: geaendert()

    // Fängt während des Ziehens Esc und Strg
    Item {
        id: tasten
        Keys.onShortcutOverride: e => e.accepted = zug.aktiv && e.key === Qt.Key_Escape
        Keys.onPressed: e => {
            if (!zug.aktiv)
                return
            if (e.key === Qt.Key_Escape) {
                wurzel.ziehenAbbrechen()
                e.accepted = true
            } else if (e.key === Qt.Key_Control) {
                wurzel.kopierenSetzen(true)
            }
        }
        Keys.onReleased: e => {
            if (zug.aktiv && e.key === Qt.Key_Control)
                wurzel.kopierenSetzen(false)
        }
        onActiveFocusChanged: if (!activeFocus) wurzel.ziehenAbbrechen()
    }
    Connections {
        target: wurzel.fenster
        function onActiveChanged() {
            if (!wurzel.fenster.active)
                wurzel.ziehenAbbrechen()
        }
    }

    // Die Ebene mit den Zielen, der Vorschau und dem Schild am Zeiger
    Item {
        id: ebene
        anchors.fill: parent
        z: 20
        visible: zug.aktiv

        // Wo der Tab landet: genau der Bereich, den er danach hat
        Rectangle {
            readonly property var v: zug.ziel && zug.ziel.vorschau ? zug.ziel.vorschau : null
            visible: v !== null
            x: v ? v.x + 3 : 0
            y: v ? v.y + 3 : 0
            width: v ? v.w - 6 : 0
            height: v ? v.h - 6 : 0
            radius: Kirigami.Units.cornerRadius * 2
            readonly property bool mitte: zug.ziel !== null && zug.ziel.k === "kreuz" && !zug.ziel.seite
            color: Qt.alpha(Kirigami.Theme.highlightColor, mitte ? 0.11 : 0.25)
            border.width: 2
            border.color: Kirigami.Theme.highlightColor
        }

        Repeater {
            model: wurzel.sichtbareZiele
            delegate: Andockziel {
                required property var modelData
                readonly property var r: wurzel.knopf(modelData)
                x: r.x
                y: r.y
                width: r.w
                height: r.h
                art: modelData.k
                seite: modelData.seite || "c"
                senkrecht: modelData.k === "naht" && modelData.bei.h >= modelData.bei.w
                an: zug.ziel !== null && zug.ziel.k === modelData.k && JSON.stringify(zug.ziel) === JSON.stringify(modelData)
            }
        }

        // Einfügemarke in einer Tab-Leiste
        Rectangle {
            visible: zug.marke !== null
            x: zug.marke ? zug.marke.x - 1 : 0
            y: zug.marke ? zug.marke.y + 4 : 0
            width: 3
            height: zug.marke ? zug.marke.h - 8 : 0
            radius: 1.5
            color: Kirigami.Theme.highlightColor
        }

        // Das Schild am Zeiger: Ordner, Name, was beim Loslassen passiert
        Kirigami.ShadowedRectangle {
            id: schild
            x: Math.min(zug.zeiger.x + 14, wurzel.width - width - 2)
            y: Math.min(zug.zeiger.y + 12, wurzel.height - height - 2)
            width: Math.min(Kirigami.Units.gridUnit * 18, Math.max(zeile.implicitWidth, hinweis.implicitWidth))
            height: spalte.implicitHeight
            radius: Kirigami.Units.cornerRadius * 2
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)
            shadow.size: Kirigami.Units.gridUnit
            shadow.yOffset: 3
            shadow.color: Qt.rgba(0, 0, 0, 0.3)
            clip: true

            Column {
                id: spalte
                Row {
                    id: zeile
                    padding: Kirigami.Units.smallSpacing * 1.5
                    leftPadding: Kirigami.Units.largeSpacing
                    rightPadding: Kirigami.Units.largeSpacing * 1.5
                    spacing: Kirigami.Units.smallSpacing * 1.5
                    Symbol {
                        anchors.verticalCenter: parent.verticalCenter
                        source: zug.aktiv ? "image://symbol/" + wurzel.tabSymbol(zug.tab) : ""
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    QQC2.Label {
                        anchors.verticalCenter: parent.verticalCenter
                        textFormat: Text.PlainText
                        text: zug.aktiv ? wurzel.tabTitel(zug.tab) : ""
                        elide: Text.ElideMiddle
                        width: Math.min(implicitWidth, Kirigami.Units.gridUnit * 14)
                    }
                }
                Rectangle {
                    width: schild.width
                    height: hinweis.implicitHeight
                    color: zug.kopieren ? Kirigami.Theme.positiveBackgroundColor
                                        : Qt.alpha(Kirigami.Theme.textColor, 0.06)
                    Rectangle {
                        width: parent.width
                        height: 1
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.14)
                    }
                    QQC2.Label {
                        id: hinweis
                        padding: Kirigami.Units.smallSpacing * 1.5
                        leftPadding: Kirigami.Units.largeSpacing
                        rightPadding: Kirigami.Units.largeSpacing * 1.5
                        text: zug.kopieren ? qsTr("Kopieren (Strg los: verschieben)")
                                           : qsTr("Verschieben (Strg: kopieren)")
                        color: zug.kopieren ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.disabledTextColor
                        font: Kirigami.Theme.smallFont
                    }
                }
            }
        }
    }

    // ── Bereiche: je Bereich ein Bereich.qml, solange es ihn gibt ──
    property var bereichObjekte: ({})
    function abgleichen() {
        const da = bereicheIn(baum).map(b => b.id)
        const neu = {}
        for (const id of da)
            neu[id] = bereichObjekte[id] || bereichVorlage.createObject(wurzel, { bid: id })
        for (const id of Object.keys(bereichObjekte))
            if (!neu[id])
                bereichObjekte[id].destroy()
        bereichObjekte = neu
    }
    onBaumChanged: {
        abgleichen()
        geaendert()
    }
    Component.onCompleted: abgleichen()

    Component {
        id: bereichVorlage
        Bereich {
            anordnung: wurzel
            fenster: wurzel.fenster
        }
    }

    // Je Tab eine Seite; eine Seite weiß, zu welchem Tab sie gehört
    component TabSeite: Seite {
        id: s
        // Die Anordnung (ein Inline-Component sieht die ids der Datei nicht)
        required property var anordnung
        property string tab: ""
        readonly property var platzJetzt: anordnung.platz(tab)
        x: platzJetzt.x
        y: platzJetzt.y
        width: platzJetzt.w
        height: platzJetzt.h
        visible: tab !== "" && platzJetzt.sichtbar
        einstellungen: anordnung.fenster.einstellungen
        geteilt: anordnung.anzahl > 1
        pfadZeigen: geteilt || !anordnung.fenster.header || !anordnung.fenster.header.pfadleiste
        aktiv: anordnung.seite === s
        gegenueber: {
            // Wie beim Ablegen auf einem Tab: Zeigt das Gegenüber eine Suche, „Zuletzt“ oder etwas, in das man nicht
            // schreiben darf, gibt es kein Ziel; der Ordner dahinter ist nicht zu sehen
            const andere = anordnung.seite === s ? anordnung.gegenueber : anordnung.seite
            return andere && andere !== s && !modell.papierkorb && !andere.modell.papierkorb && !andere.netzwerkOffen
                ? anordnung.ablageZiel(andere.tab) : ""
        }
        onAktiviert: anordnung.seiteAktiv(s)
        onWechseln: anordnung.naechsterBereich()
        onMeldung: text => anordnung.fenster.melden(text)
        onGescheitert: text => anordnung.fenster.melden(text, true)
        onNeuerTab: pfad => anordnung.neuerTab(pfad, s.tab, false)
        onVergleichen: anordnung.fenster.vergleichenAuswahl()
        onStatistikZeigen: pfad => anordnung.fenster.statistik(pfad)
        onFassungenZeigen: pfad => anordnung.fenster.fassungen(pfad)
        onNachOrt: verschieben => anordnung.fenster.nachOrt(verschieben)
        onPdfBearbeiten: (pfade, alsNeue) => anordnung.fenster.app.pdfBearbeiten(pfade, alsNeue)
        onSichern: anordnung.fenster.sucheSpeichern()
        onServerEinrichten: f => anordnung.fenster.serverEinrichten(f)
        fotoGeraet: Geraete.stand < 0 ? null : anordnung.fenster.fotoGeraet(modell.ordner)
        onFotosImportieren: g => anordnung.fenster.fotosImportieren(g)
        onGeraetOeffnen: g => anordnung.fenster.geraetOeffnen(g)

        // Zurück und Vor auf der Maus gelten dem Bereich unter dem Zeiger, auch wenn ein anderer aktiv ist
        MouseArea {
            anchors.fill: parent
            z: 100
            acceptedButtons: Qt.BackButton | Qt.ForwardButton
            onPressed: maus => maus.button === Qt.BackButton ? s.modell.zurueck() : s.modell.vor()
        }

        // Ändert sich, was eine Seite zeigt (etwa nach „Symbol ändern“), schauen die Favoriten nach ihren
        // Ordnersymbolen
        Connections {
            target: s.modell
            function onOrdnerChanged() { s.anordnung.geaendert() }
            function onPapierkorbChanged() { s.anordnung.geaendert() }
            function onModelReset() { Favoriten.auffrischen() }
            function onDataChanged() { Favoriten.auffrischen() }
        }
    }

    TabSeite {
        id: ersteSeite
        anordnung: wurzel
        tab: "t1"
    }
    Component {
        id: seitenVorlage
        TabSeite {
            anordnung: wurzel
        }
    }

    // Nähte zwischen den Bereichen: eine feine Linie, zum Ziehen etwas breiter. Doppelklick teilt gleich auf.
    Repeater {
        model: wurzel.flaechen.naehte ? wurzel.flaechen.naehte.length : 0
        delegate: Item {
            id: naht
            required property int index
            readonly property var n: wurzel.flaechen.naehte[index] || { r: { x: 0, y: 0, w: 0, h: 0 }, d: "r" }
            readonly property bool quer: n.d === "r"
            readonly property real griff: Kirigami.Units.smallSpacing * 2 + 1
            z: 4
            x: quer ? n.r.x - (griff - n.r.w) / 2 : n.r.x
            y: quer ? n.r.y : n.r.y - (griff - n.r.h) / 2
            width: quer ? griff : n.r.w
            height: quer ? n.r.h : griff

            Rectangle {
                x: naht.quer ? (naht.griff - naht.n.r.w) / 2 : 0
                y: naht.quer ? 0 : (naht.griff - naht.n.r.h) / 2
                width: naht.n.r.w
                height: naht.n.r.h
                color: maus.pressed || maus.containsMouse ? Kirigami.Theme.highlightColor
                                                          : Qt.alpha(Kirigami.Theme.textColor, 0.2)
                Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
            }
            MouseArea {
                id: maus
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: naht.quer ? Qt.SplitHCursor : Qt.SplitVCursor
                property real versatz: 0
                onPressed: m => {
                    const p = mapToItem(wurzel, m.x, m.y)
                    versatz = (naht.quer ? p.x - naht.n.r.x : p.y - naht.n.r.y)
                }
                onPositionChanged: m => {
                    if (!pressed)
                        return
                    const p = mapToItem(wurzel, m.x, m.y)
                    wurzel.nahtZiehen(naht.n.teilung, naht.n.i, (naht.quer ? p.x : p.y) - versatz)
                }
                onDoubleClicked: wurzel.gleichVerteilen(naht.n.teilung)
            }
        }
    }

    // Stehen genau zwei Bereiche nebeneinander, steht die Mittelleiste zwischen ihnen
    Mittelleiste {
        id: mittelleiste
        z: 4
        visible: wurzel.flaechen.mitte !== null && wurzel.flaechen.mitte !== undefined
        x: visible ? wurzel.flaechen.mitte.x : 0
        y: visible ? wurzel.flaechen.mitte.y : 0
        height: visible ? wurzel.flaechen.mitte.h : 0
        width: implicitWidth
        fenster: wurzel.fenster
        nachRechts: wurzel.reihe[0] === wurzel.aktiv
        kannHinueber: wurzel.seite.gegenueber !== "" && wurzel.seite.liste.auswahlAnzahl > 0
        kannVerschieben: kannHinueber && wurzel.seite.liste.schreibbar
        onGezogen: breite => {
            if (wurzel.baum.t === "s")
                wurzel.nahtZiehen(wurzel.baum.id, 0, breite)
        }
        onGleich: if (wurzel.baum.t === "s") wurzel.gleichVerteilen(wurzel.baum.id)
    }
}
