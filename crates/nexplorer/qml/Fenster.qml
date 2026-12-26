// Ein Fenster: Werkzeugleiste mit Pfadleiste, Orte links, rechts die Anordnung aus Bereichen mit je eigenen Tabs
// (Anordnung.qml), Statuszeile unter dem aktiven Bereich. Es kann beliebig viele geben. Werkzeugleiste, Orte und
// Statuszeile gelten der aktiven Seite: dem aktiven Tab des aktiven Bereichs.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import QtQuick.Dialogs as QD
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    // Die Wurzel (Hauptfenster.qml): Einstellungen und neue Fenster
    required property var app
    // Womit das Fenster beginnt, und was darin ausgewählt sein soll
    property string start: "~"
    property var markieren: []
    readonly property Einstellungen einstellungen: app.einstellungen

    // Die aktive Seite und ihr Gegenüber (der zuletzt aktive andere Bereich, wohin „hinüber“ geht); geteilt, sobald
    // es mehr als einen Bereich gibt
    readonly property Seite seite: anordnung.seite
    readonly property Seite andere: anordnung.gegenueber
    readonly property bool geteilt: anordnung.anzahl > 1
    // Geschlossene Tabs zum Wiederholen (Strg+Umschalt+T): je Tab sein Ort
    property var geschlossen: []

    // Vergleichen (Vergleichsfenster.qml): was gerade zu vergleichen wäre, [links, rechts] oder null. Zwei Einträge der
    // Auswahl; in der geteilten Ansicht je einer auf jeder Seite, oder einer hier und der gleichnamige drüben; ohne
    // Auswahl die beiden gezeigten Ordner.
    function vergleichsPaar() {
        const hier = seite.liste.gezeigteListe()
        if (hier.length === 2)
            return hier
        if (!geteilt || !andere || seite.modell.suche || andere.modell.suche)
            return null
        const drueben = andere.liste.gezeigteListe()
        // Was weiter links (oder oben) steht, kommt zuerst
        const links_zuerst = anordnung.reihe.indexOf(anordnung.aktiv) < anordnung.reihe.indexOf(anordnung.gegenueberId)
        const paar = (a, b) => links_zuerst ? [a, b] : [b, a]
        if (hier.length === 1 && drueben.length === 1)
            return paar(hier[0], drueben[0])
        if (hier.length === 1 && drueben.length === 0) {
            const gleich = andere.modell.ordner.replace(/\/$/, "") + "/" + hier[0].split("/").pop()
            return andere.modell.zeileVon(gleich) >= 0 ? paar(hier[0], gleich) : null
        }
        if (hier.length === 0 && drueben.length === 0 && seite.modell.ordner !== andere.modell.ordner)
            return paar(seite.modell.ordner, andere.modell.ordner)
        return null
    }
    readonly property bool vergleichbar: {
        seite.liste.auswahlStand
        if (andere)
            andere.liste.auswahlStand
        seite.modell.ordner
        if (andere)
            andere.modell.ordner
        return vergleichsPaar() !== null
    }
    function vergleichen(a, b, namen) {
        const w = vergleichsVorlage.createObject(fenster, { heim: seite.modell.heim })
        w.vergleichen(a, b, namen)
        return w
    }
    function vergleichenAuswahl() {
        const p = vergleichsPaar()
        if (p)
            vergleichen(p[0], p[1])
        else
            melden(geteilt ? qsTr("Zum Vergleichen zwei Elemente auswählen, oder je eines hier und im anderen Bereich.")
                           : qsTr("Zum Vergleichen zwei Elemente auswählen."))
    }
    // Dasselbe Fenster, gleich beim Abgleichen: zwei ausgewählte Ordner, sonst die beiden gezeigten (von hier nach drüben)
    readonly property bool abgleichbar: {
        const zwei = seite.liste.auswahlAnzahl === 2 && seite.modell.ordnerUnter(seite.liste.gezeigteListe()) === 2
        const ordner = m => !m.papierkorb && m.suche === "" && m.ordner.startsWith("/")
        return zwei || (geteilt && andere !== null && ordner(seite.modell) && ordner(andere.modell) && seite.modell.ordner !== andere.modell.ordner)
    }
    function abgleichenAuswahl() {
        const auswahl = seite.liste.gezeigteListe()
        const zwei = auswahl.length === 2 && seite.modell.ordnerUnter(auswahl) === 2
        const zuerst = zwei || anordnung.reihe.indexOf(anordnung.aktiv) < anordnung.reihe.indexOf(anordnung.gegenueberId)
        const p = zwei ? auswahl : zuerst ? [seite.modell.ordner, andere.modell.ordner] : [andere.modell.ordner, seite.modell.ordner]
        const w = vergleichen(p[0], p[1])
        w.nachRechts = zuerst
        w.abgleich = true
    }
    // Statistik eines Ordners (Statistikfenster.qml), je Ordner ein Fenster
    // Verlauf aller Dateiaktionen; eines je Fenster genügt, ein zweiter Aufruf holt es nach vorn
    property var verlaufsfenster: null
    function verlaufZeigen() {
        if (!verlaufsfenster)
            verlaufsfenster = verlaufVorlage.createObject(fenster, { heim: seite.modell.heim, einstellungen: einstellungen })
        verlaufsfenster.modell = Qt.binding(() => fenster.seite.modell)
        verlaufsfenster.show()
        verlaufsfenster.raise()
        verlaufsfenster.requestActivate()
    }
    Component {
        id: verlaufVorlage
        Verlaufsfenster {
            onClosing: {
                fenster.verlaufsfenster = null
                Qt.callLater(destroy)
            }
        }
    }

    // Frühere Fassungen (Fassungenfenster.qml), je Datei oder Ordner ein Fenster
    function fassungen(pfad) {
        fassungenVorlage.createObject(fenster).zeigen(pfad)
    }
    Component {
        id: fassungenVorlage
        Fassungenfenster {
            onClosing: Qt.callLater(destroy)
            onOeffnen: pfad => fenster.seite.modell.oeffnen(pfad)
            onOrdnerZeigen: pfad => {
                anordnung.neuerTab(pfad, "", true)
                fenster.raise()
                fenster.requestActivate()
            }
            onVergleichen: (frueher, heute, wann) =>
                fenster.vergleichen(frueher, heute, [wann, qsTr("Heutige Fassung")])
            onZurueckholen: (adressen, ziel) => fenster.seite.modell.ablegen(adressen, ziel, false)
        }
    }

    function statistik(ordner) {
        const w = statistikVorlage.createObject(fenster, { heim: seite.modell.heim })
        w.erheben(ordner)
        return w
    }
    Component {
        id: statistikVorlage
        Statistikfenster {
            onClosing: Qt.callLater(destroy)
            onOeffnen: ordner => {
                fenster.seite.modell.oeffnen(ordner)
                fenster.raise()
                fenster.requestActivate()
            }
            onZeigen: pfad => {
                const ordner = pfad.slice(0, pfad.lastIndexOf("/")) || "/"
                fenster.seite.modell.zeigen(ordner, [pfad])
                fenster.raise()
                fenster.requestActivate()
            }
        }
    }
    // Aufräumen (Aufraeumenfenster.qml): eines je Fenster; es behält sein Ergebnis, bis man neu durchsucht
    property var aufraeumenFenster: null
    function aufraeumen() {
        if (!aufraeumenFenster)
            aufraeumenFenster = aufraeumenVorlage.createObject(fenster, { heim: seite.modell.heim, einstellungen: fenster.einstellungen })
        aufraeumenFenster.aufraeumenZeigen()
    }
    Component {
        id: aufraeumenVorlage
        Aufraeumenfenster {
            onZeigen: pfad => {
                const ordner = pfad.slice(0, pfad.lastIndexOf("/")) || "/"
                fenster.seite.modell.zeigen(ordner, [pfad])
                fenster.raise()
                fenster.requestActivate()
            }
            onOeffnen: (pfad, ordner) => {
                fenster.seite.modell.oeffnen(pfad)
                if (ordner) {
                    fenster.raise()
                    fenster.requestActivate()
                }
            }
            onWegwerfen: pfade => fenster.seite.modell.wegwerfen(pfade)
            onRueckgaengig: nummer => fenster.seite.modell.zuruecknehmen(nummer, true)
        }
    }
    Component {
        id: vergleichsVorlage
        Vergleichsfenster {
            onClosing: Qt.callLater(destroy)
        }
    }

    // Alle Seiten aller Tabs
    function alleSeiten() {
        return anordnung.alleSeiten()
    }

    // Rückfragen der Aufträge dieses Fensters erscheinen über ihm (Konfliktfenster.qml)
    function gehoert(nummer) {
        return alleSeiten().some(s => s.modell.nummer === nummer)
    }

    // `fehler`: bleibt stehen, bis man ihn schließt
    function melden(text, fehler) {
        statuszeile.melden(text, fehler)
    }

    // Was eine Seite zeigt, als Name (Fenstertitel, Tabs)
    function ortsName(s) {
        return s.liste.zuletzt ? s.liste.zuletzt
            : s.liste.flach ? qsTr("Alles in „%1“").arg(s.modell.ordner.split("/").pop() || "/")
            : s.modell.suche ? qsTr("Suche nach „%1“").arg(Suchen.anzeige(s.modell.suche))
            : s.modell.papierkorb ? qsTr("Papierkorb")
            : s.modell.ordner === "/" ? "/"
            : netzWurzelName(s.modell.ordner) || s.modell.ordner.split("/").pop()
    }

    // Ein neuer Tab hinter dem Tab `nach` (sonst hinter dem aktiven), in `pfad` (leer: wo `nach` gerade ist).
    // `zeigen` wechselt gleich hinein; sonst entsteht er im Hintergrund wie ein Link mit der mittleren Maustaste.
    function neuerTab(pfad, nach, zeigen) {
        const t = anordnung.neuerTab(pfad, nach || "", zeigen)
        if (!zeigen)
            melden(qsTr("„%1“ in neuem Tab geöffnet").arg(anordnung.tabTitel(t)))
        return t
    }

    // Tab Nummer i (ab 0) im aktiven Bereich, oder der nächste/vorige
    function reiterNummer(i) {
        const liste = anordnung.tabsVon(anordnung.aktiv)
        if (i >= 0 && i < liste.length)
            anordnung.tabZeigen(liste[i])
    }

    function reiterWeiter(schritt) {
        const liste = anordnung.tabsVon(anordnung.aktiv)
        const n = liste.length
        if (n > 1)
            anordnung.tabZeigen(liste[(liste.indexOf(anordnung.aktiverTab) + schritt + n) % n])
    }

    // Schließt einen Tab; der letzte Tab des Fensters schließt das Fenster
    function tabSchliessen(t) {
        if (anordnung.tabAnzahl <= 1) {
            fenster.close()
            return
        }
        const ort = anordnung.tabSchliessen(t)
        if (ort)
            geschlossen = geschlossen.concat([ort]).slice(-20)
    }

    // Die anderen Tabs im Bereich dieses Tabs
    function andereTabsSchliessen(t) {
        for (const anderer of anordnung.tabsVon(anordnung.bereichVon(t)).slice())
            if (anderer !== t)
                tabSchliessen(anderer)
    }

    function tabWiederOeffnen() {
        if (geschlossen.length === 0)
            return
        const o = geschlossen[geschlossen.length - 1]
        geschlossen = geschlossen.slice(0, -1)
        neuerTab(o, null, true)
    }

    function tabDuplizieren(t) {
        neuerTab(anordnung.ortVon(t), t, true)
    }

    // Ein Tab geht in ein eigenes Fenster
    function tabAbtrennen(t) {
        app.neuesFenster(anordnung.ortVon(t))
        tabSchliessen(t)
    }

    // Selten gebrauchte Dialoge entstehen erst beim ersten Öffnen
    function holen(lader) {
        lader.active = true
        return lader.item
    }

    // F3: einen Bereich rechts teilen, bei mehreren den aktiven auflösen (Anordnung.qml)
    function teilen() {
        anordnung.teilen()
    }

    // Wohin eine Seite gerade schaut, so, dass `oeffnen` es wieder versteht
    // Die Ordner aller Tabs, der sichtbare zuerst; aus einem Archiv der Ordner, in dem es liegt
    function offeneOrte() {
        const a = anordnung
        const ort = t => {
            const s = a.seiteVon(t)
            return s && s.modell.archiv ? s.modell.archiv.slice(0, s.modell.archiv.lastIndexOf("/")) || "/" : a.ortVon(t)
        }
        return [a.aktiverTab].concat(Object.keys(a.tabs).filter(t => t !== a.aktiverTab)).map(ort)
    }

    function ort(modell) {
        return modell.papierkorb ? "trash:/" : modell.ordner
    }

    // Die vier Richtungen für Strg+Alt(+Umschalt)+Pfeil
    readonly property var richtungen: [
        { seite: "l", taste: "Links", pfeil: "arrow-left", feld: "panel-left", key: "Left",
          zum: qsTr("Zum Bereich links"), andocken: qsTr("Tab links andocken") },
        { seite: "r", taste: "Rechts", pfeil: "arrow-right", feld: "panel-right", key: "Right",
          zum: qsTr("Zum Bereich rechts"), andocken: qsTr("Tab rechts andocken") },
        { seite: "t", taste: "Hoch", pfeil: "arrow-up", feld: "panel-top", key: "Up",
          zum: qsTr("Zum Bereich oben"), andocken: qsTr("Tab oben andocken") },
        { seite: "b", taste: "Runter", pfeil: "arrow-down", feld: "panel-bottom", key: "Down",
          zum: qsTr("Zum Bereich unten"), andocken: qsTr("Tab unten andocken") }
    ]
    function bereichRichtung(seite) {
        anordnung.fokusRichtung(seite)
    }
    function andockenRichtung(seite) {
        const fehler = anordnung.andockenRichtung(seite)
        if (fehler)
            melden(fehler)
    }

    // Wohin „hinüber“ geht, beim Namen: der Ordner im Gegenüber
    function hinueberText(verschieben) {
        const g = andere && seite.gegenueber !== "" ? ortsName(andere) : ""
        return g ? (verschieben ? qsTr("Verschieben nach „%1“") : qsTr("Kopieren nach „%1“")).arg(g)
                 : verschieben ? qsTr("In den anderen Bereich verschieben") : qsTr("In den anderen Bereich kopieren")
    }

    // ── Sitzung: die Anordnung des zuletzt benutzten Fensters für den nächsten Start ──
    function sitzungMerken() {
        einstellungen.sitzung = JSON.stringify(anordnung.sitzung())
    }
    Timer {
        id: sitzungUhr
        interval: 1500
        onTriggered: if (app.letztesFenster === fenster && !app.beendet) fenster.sitzungMerken()
    }
    Connections {
        target: anordnung
        function onGeaendert() { sitzungUhr.restart() }
    }
    onActiveChanged: if (active) app.letztesFenster = fenster

    function hinueber(verschieben) {
        seite.liste.hinueber(verschieben)
        seite.fokus()
    }

    function angleichen() {
        if (!geteilt)
            return
        andere.modell.oeffnen(ort(seite.modell))
        seite.fokus()
    }

    // ── Zwei Bereiche gehen gemeinsam: Wer in einem einen Ordner öffnet, öffnet drüben den entsprechenden ──
    // {a, b: die beiden Seiten, basisA, basisB: die Ordner, die sich entsprechen} oder null
    property var paar: null
    readonly property bool gemeinsam: paar !== null && geteilt && (paar.a === seite && paar.b === andere || paar.b === seite && paar.a === andere)
    function gemeinsamUmschalten() {
        if (gemeinsam) {
            paar = null
            melden(qsTr("Die Bereiche gehen wieder getrennt."))
            return
        }
        if (!geteilt || !andere)
            return
        if (seite.modell.papierkorb || andere.modell.papierkorb || seite.modell.suche || andere.modell.suche) {
            melden(qsTr("Gemeinsam gehen nur zwei Ordner."))
            return
        }
        paar = { a: seite, b: andere, basisA: seite.modell.ordner, basisB: andere.modell.ordner }
        melden(qsTr("Die beiden Bereiche gehen jetzt gemeinsam."))
    }
    function mitgehen() {
        if (!gemeinsam)
            return
        const hier = seite.modell.ordner, istA = paar.a === seite
        let basis = istA ? paar.basisA : paar.basisB, dort = istA ? paar.basisB : paar.basisA
        const oben = p => p.slice(0, p.lastIndexOf("/")) || "/"
        const drin = (p, o) => p === o || p.startsWith(o === "/" ? "/" : o + "/")
        // Über den Anfang hinaus nach oben: drüben ebenso viele Schritte
        while (!drin(hier, basis) && drin(basis, hier) && basis !== "/" && dort !== "/") {
            basis = oben(basis)
            dort = oben(dort)
        }
        if (seite.modell.papierkorb || !drin(hier, basis)) {
            paar = null
            melden(qsTr("Dieser Ordner hat drüben keinen Gegenpart; die Bereiche gehen wieder getrennt."))
            return
        }
        paar = istA ? { a: paar.a, b: paar.b, basisA: basis, basisB: dort } : { a: paar.a, b: paar.b, basisA: dort, basisB: basis }
        const rest = hier.slice(basis === "/" ? 0 : basis.length)
        const ziel = rest === "" || rest === "/" ? dort : (dort === "/" ? "" : dort) + rest
        if (andere.modell.ordner === ziel)
            return
        if (andere.modell.gibtOrdner(ziel))
            andere.modell.oeffnen(ziel)
        else
            melden(qsTr("Diesen Ordner gibt es drüben nicht, der andere Bereich bleibt, wo er ist."))
    }

    // Was hier und im Gegenüber zu sehen ist, tauscht die Plätze
    function tauschen() {
        if (!geteilt || !andere)
            return
        paar = null
        const hier = ort(seite.modell), drueben = ort(andere.modell)
        seite.modell.oeffnen(drueben)
        andere.modell.oeffnen(hier)
        seite.fokus()
    }

    // Alles für die Befehlspalette, so wie es gerade ist: nur, was jetzt geht
    function befehle() {
        const s = seite, l = s.liste, m = s.modell
        const auswahl = l.auswahlAnzahl > 0
        const gr = {
            gehen: qsTr("Gehen"), datei: qsTr("Datei"), bearbeiten: qsTr("Bearbeiten"),
            geteilt: qsTr("Geteilte Ansicht"), ansicht: qsTr("Ansicht"), geheZu: qsTr("Gehe zu"),
            fenster: qsTr("Fenster"), arbeitsbereiche: qsTr("Arbeitsbereiche")
        }
        const aus = (aktion, kuerzel, gruppe, stichworte) => ({
            text: aktion.text, symbol: aktion.icon.source.toString().replace("image://symbol/", ""),
            kuerzel: kuerzel, gruppe: gruppe, stichworte: stichworte || "",
            an: aktion.checkable ? aktion.checked : undefined, tun: () => aktion.trigger(), geht: aktion.enabled
        })
        const b = (text, symbol, kuerzel, gruppe, tun, geht, stichworte) => ({
            text: text, symbol: symbol, kuerzel: kuerzel, gruppe: gruppe, tun: tun,
            geht: geht === undefined ? true : geht, stichworte: stichworte || ""
        })
        const liste = [
            aus(aktionZurueck, "Alt+Links", gr.gehen),
            aus(aktionVor, "Alt+Rechts", gr.gehen),
            aus(aktionHoch, "Alt+Hoch", gr.gehen, qsTr("hoch eltern")),
            aus(aktionSpringen, "Strg+G", gr.gehen, qsTr("gehe zu oft besucht häufig orte")),
            b(qsTr("Pfad eingeben"), "text-cursor-input", "Strg+L", gr.gehen, () => pfadBearbeiten(), true,
              qsTr("adresse ort")),
            b(qsTr("Pfad kopieren"), "copy", "", gr.gehen, () => pfadKopieren(), !m.papierkorb,
              qsTr("adresse ort zwischenablage")),
            b(qsTr("Neu laden"), "rotate-cw", "F5", gr.gehen, () => m.neuLaden(), true, qsTr("aktualisieren")),
            b(qsTr("Suche als intelligenten Ordner sichern …"), "folder-search", "", gr.gehen,
              () => sucheSpeichern(), m.suche !== "", qsTr("merken seitenleiste speichern")),
            aus(aktionIntelligent, "Strg+Alt+N", gr.datei, qsTr("smart folder gespeicherte suche kriterien")),
            b(qsTr("Regeln für diesen Ordner …"), "wand-sparkles", "", gr.datei, () => l.ordnerregelnZeigen(m.ordner),
              !m.papierkorb && !l.imArchiv && !l.zuletzt && m.suche === "",
              qsTr("aufräumen downloads vorschläge automatisch sortieren")),

            b(qsTr("Neuer Ordner …"), "folder-plus", "Strg+Umschalt+N", gr.bearbeiten, () => l.neuerOrdner(),
              l.schreibbar || l.schubladeSchreibbar, qsTr("anlegen erstellen")),
            b(qsTr("Neue Textdatei …"), "file-plus", "", gr.bearbeiten, () => l.neueDatei(null), l.schreibbar,
              qsTr("anlegen erstellen neu datei")),
            b(qsTr("Hier duplizieren"), "copy-plus", "Strg+D", gr.bearbeiten, () => l.duplizieren(),
              auswahl && l.schreibbar, qsTr("kopie doppeln")),
            aus(aktionInNeuenOrdner, "Strg+Alt+M", gr.bearbeiten,
              qsTr("ordner mit auswahl neu gruppieren zusammenfassen")),
            aus(aktionZip, "Strg+Alt+K", gr.bearbeiten, qsTr("komprimieren archiv zip")),
            aus(aktionPacken, "Strg+Umschalt+K", gr.bearbeiten, qsTr("komprimieren archiv zip tar 7z")),
            aus(aktionEntpacken, "Strg+Alt+E", gr.bearbeiten, qsTr("auspacken extrahieren archiv")),
            aus(aktionEntpackenHinueber, "", gr.geteilt, qsTr("auspacken extrahieren archiv")),
            b(qsTr("Adresse kopieren"), "clipboard-copy", "Strg+Alt+C", gr.bearbeiten, () => l.adresseKopieren(),
              auswahl && l.schreibbar, qsTr("pfad zwischenablage")),
            b(qsTr("Öffnen mit …"), "app-window", "", gr.bearbeiten, () => l.anderesProgramm(),
              auswahl && l.schreibbar, qsTr("programm anwendung")),
            b(({ text: qsTr("Text als Datei einfügen"), bild: qsTr("Bild als Datei einfügen") })[m.einfuegeArt()]
              || qsTr("Einfügen"), "clipboard-paste", "Strg+V", gr.bearbeiten, () => m.einfuegen(),
              (l.schreibbar || l.schubladeSchreibbar) && m.kannEinfuegen()),
            b(qsTr("Alles auswählen"), "list-checks", "Strg+A", gr.bearbeiten, () => l.allesAuswaehlen(), true,
              qsTr("markieren")),
            aus(aktionMuster, "Strg+S", gr.bearbeiten, qsTr("markieren wildcard platzhalter endung filter")),
            b(qsTr("Kopieren"), "copy", "Strg+C", gr.bearbeiten, () => l.kopieren(), auswahl),
            b(qsTr("Ausschneiden"), "scissors", "Strg+X", gr.bearbeiten, () => l.ausschneiden(), auswahl),
            b(qsTr("Umbenennen"), "pencil", "F2", gr.bearbeiten, () => l.umbenennen(),
              auswahl && (l.schreibbar || l.schubladeAendern), qsTr("name")),
            b(qsTr("In den Papierkorb werfen"), "trash-2", "Entf", gr.bearbeiten, () => l.wegwerfen(),
              auswahl && l.schreibbar, qsTr("löschen entfernen")),
            b(qsTr("Endgültig löschen …"), "circle-x", "Umschalt+Entf", gr.bearbeiten, () => l.loeschenFragen(),
              auswahl, qsTr("entfernen")),
            b(qsTr("Schnellansicht"), "eye", "Leertaste", gr.bearbeiten, () => l.schnellansichtZeigen(),
              l.ansicht.currentIndex >= 0, qsTr("vorschau ansehen")),
            b(auswahl ? qsTr("Eigenschaften") : qsTr("Eigenschaften dieses Ordners"), "info", "Alt+Eingabe",
              gr.bearbeiten, () => l.eigenschaftenZeigen(), auswahl || !m.papierkorb, qsTr("größe details")),
            b(qsTr("Bilder nach links drehen"), "rotate-ccw", "", gr.bearbeiten, () => l.bilderDrehen(3),
              auswahl && l.schreibbar && !m.netz, qsTr("foto rotieren")),
            b(qsTr("Bilder nach rechts drehen"), "rotate-cw", "", gr.bearbeiten, () => l.bilderDrehen(1),
              auswahl && l.schreibbar && !m.netz, qsTr("foto rotieren")),
            aus(aktionRueckgaengig, "Strg+Z", gr.bearbeiten),
            aus(aktionWiederholen, "Strg+Umschalt+Z", gr.bearbeiten),
            aus(aktionVerlauf, "Strg+Alt+Z", gr.bearbeiten,
              qsTr("verlauf rückgängig ältere schritte journal geschichte protokoll wohin wann")),
            aus(aktionKopierenNach, "Strg+Umschalt+C", gr.bearbeiten, qsTr("ziel ordner ablegen")),
            aus(aktionVerschiebenNach, "Strg+Umschalt+X", gr.bearbeiten, qsTr("ziel ordner einsortieren")),
            b(qsTr("Papierkorb leeren …"), "trash-2", "", gr.bearbeiten, () => l.papierkorbLeeren(),
              m.papierkorb && m.ordneranzahl + m.dateianzahl > 0),

            b(hinueberText(false), "copy", "Umschalt+F5", gr.geteilt, () => hinueber(false),
              auswahl && s.gegenueber !== "", qsTr("andere seite bereich gegenüber hinüber")),
            b(hinueberText(true), "scissors", "Umschalt+F6", gr.geteilt, () => hinueber(true),
              auswahl && s.gegenueber !== "" && l.schreibbar, qsTr("andere seite bereich gegenüber hinüber")),
            b(qsTr("Diesen Ordner auch im anderen Bereich öffnen"), "folder-open", "Strg+Umschalt+O", gr.geteilt,
              () => angleichen(), geteilt),
            b(gemeinsam ? qsTr("Bereiche wieder getrennt gehen lassen") : qsTr("Gemeinsam durch die Ordner gehen"),
              gemeinsam ? "unlink" : "link", "",
              gr.geteilt, () => gemeinsamUmschalten(), geteilt, qsTr("koppeln verbinden synchron beide bereiche")),
            b(qsTr("Bereiche tauschen"), "arrow-left-right", "Strg+U", gr.geteilt, () => tauschen(), geteilt,
              qsTr("seiten")),
            b(qsTr("Zum nächsten Bereich wechseln"), "arrow-right", "Tab", gr.geteilt,
              () => anordnung.naechsterBereich(), geteilt),
            ...richtungen.map(r => b(r.zum, r.pfeil, "Strg+Alt+" + r.taste, gr.geteilt,
                                     () => bereichRichtung(r.seite), anordnung.nachbar(r.seite) !== "",
                                     qsTr("fokus nachbar"))),
            ...richtungen.map(r => b(r.andocken, r.feld, "Strg+Alt+Umschalt+" + r.taste,
                                     gr.geteilt, () => andockenRichtung(r.seite),
                                     anordnung.anzahl > 1 || anordnung.tabsVon(anordnung.aktiv).length > 1,
                                     qsTr("verschieben bereich teilen nachbar"))),

            aus(aktionSymbole, "Strg+1", gr.ansicht),
            aus(aktionDetails, "Strg+2", gr.ansicht, qsTr("liste")),
            aus(aktionBaum, "Strg+4", gr.ansicht, qsTr("baum aufklappen erweiterbare ordner tree")),
            aus(aktionSpalten, "Strg+5", gr.ansicht, qsTr("spalten finder miller columns")),
            aus(aktionFlach, "Strg+6", gr.ansicht, qsTr("flach alle unterordner dateien liste flat view")),
            aus(aktionTeilen, "F3", gr.ansicht, qsTr("zwei teilen")),
            aus(aktionSeitenleiste, "F9", gr.ansicht, qsTr("orte leiste links ausblenden einblenden")),
            b(qsTr("In den Eingang von nexpaper"), "file-up", "", gr.datei,
              () => l.anNexpaper(JSON.stringify(l.gezeigteListe())), l.nexpaperGeht,
              qsTr("rechnung schicken teilen hochladen dokument")),
            aus(aktionNetzkorb, "", gr.geheZu, qsTr("synology nas recycle gelöschtes wiederherstellen")),
            aus(aktionAbgleichen, "", gr.datei, qsTr("synchronisieren abgleich sync ordner sicherung neuere")),
            aus(aktionVergleichen, "Strg+Alt+V", gr.datei, qsTr("diff unterschiede vergleich ordner dateien")),
            aus(aktionPdf, "", gr.datei, qsTr("pdf seiten zusammenfügen drehen löschen sortieren trennen foto scan")),
            aus(aktionFassungen, "", gr.datei,
              qsTr("schnappschuss snapshot vorgängerversionen älter gestern "
                   + "wiederherstellen zurückholen gelöscht")),
            ...JSON.parse(Geraete.liste()).filter(g => g.fotos && (g.ort || g.apfel)).map(g => {
                const karte = Object.assign(g, { name: seitenleiste.geraetName(g) })
                return b(qsTr("Fotos importieren von „%1“ …").arg(karte.name), "import", "", gr.datei,
                         () => fotosImportieren(karte), true,
                         qsTr("kamera karte sd iphone bilder holen dcim übertragen"))
            }),
            aus(aktionStatistik, "Strg+Alt+S", gr.datei, qsTr("statistik größe platz speicher belegt analyse")),
            aus(aktionAufraeumen, "Strg+Alt+A", gr.datei,
              qsTr("aufräumen platz schaffen speicher frei duplikate doppelt "
                   + "groß alt downloads node_modules cache")),
            aus(aktionInfoleiste, "F11", gr.ansicht,
              qsTr("vorschau informationen rechts leiste ausblenden einblenden")),
            aus(aktionVersteckte, "Strg+H", gr.ansicht, qsTr("punkt dateien")),
            aus(aktionFotos, "", gr.ansicht, qsTr("raw jpeg jpg heic xmp foto kamera zusammen ein eintrag gruppe")),
            aus(aktionFuerAlle, "", gr.ansicht, qsTr("ansicht übernehmen standard alle ordner")),
            aus(aktionUeblich, "", gr.ansicht, qsTr("ansicht zurücksetzen standard ordner")),
            b(qsTr("Symbole größer"), "zoom-in", "Strg++", gr.ansicht, () => l.zoomen(1), l.symbole, qsTr("zoom")),
            b(qsTr("Symbole kleiner"), "zoom-out", "Strg+-", gr.ansicht, () => l.zoomen(-1), l.symbole, qsTr("zoom"))
        ]
        const spalten = [qsTr("Sortieren nach Name"), qsTr("Sortieren nach Größe"), qsTr("Sortieren nach Datum"),
                         qsTr("Sortieren nach Art")]
        for (let i = 0; i < spalten.length; i++) {
            const nr = i
            liste.push(Object.assign(b(spalten[i], "arrow-up-down", "", gr.ansicht,
                                       () => { if (m.spalte !== nr) m.sortierenNach(nr) }, true), { an: m.spalte === nr }))
        }
        liste.push(Object.assign(b(qsTr("Absteigend sortieren"), "arrow-down-wide-narrow", "", gr.ansicht,
                                   () => m.sortierenNach(m.spalte), true, qsTr("umgekehrt reihenfolge")),
                                 { an: m.absteigend }))
        liste.push(aus(aktionNeuesFenster, "Strg+N", gr.fenster),
                   aus(aktionNeuerTab, "Strg+T", gr.fenster, qsTr("reiter")),
                   aus(aktionTabSchliessen, "Strg+W", gr.fenster, qsTr("reiter")),
                   aus(aktionTabWieder, "Strg+Umschalt+T", gr.fenster, qsTr("reiter zurück rückgängig")),
                   aus(aktionTabAbtrennen, "", gr.fenster, qsTr("reiter abtrennen lösen")),
                   aus(aktionInNeuemTab, "", gr.fenster, qsTr("reiter ordner")),
                   aus(aktionEinstellungen, "Strg+Umschalt+,", gr.fenster, qsTr("optionen")),
                   aus(aktionUeber, "", gr.fenster, qsTr("about version info hilfe lizenz github")),
                   b(qsTr("Fenster schließen"), "x", "Strg+Umschalt+W", gr.fenster, () => fenster.close(), true,
                     qsTr("beenden")))
        const tabs = anordnung.tabsVon(anordnung.aktiv)
        for (let i = 0; i < tabs.length; i++) {
            const t = tabs[i]
            if (t !== anordnung.aktiverTab)
                liste.push(b(qsTr("Zu Tab „%1“").arg(anordnung.tabTitel(t)), anordnung.tabSymbol(t),
                             i < 8 ? "Alt+" + (i + 1) : "", gr.fenster, () => anordnung.tabZeigen(t), true,
                             qsTr("reiter wechseln")))
        }
        for (const a of arbeitsbereiche)
            liste.push(b(a.name, "layout-panel-left", "", gr.arbeitsbereiche, () => arbeitsbereichOeffnen(a.name), true,
                         qsTr("arbeitsbereich öffnen aufteilung")))
        liste.push(aus(aktionBereichSichern, "", gr.arbeitsbereiche, qsTr("arbeitsbereich speichern layout sitzung")),
                   aus(aktionBereicheVerwalten, "", gr.arbeitsbereiche, qsTr("umbenennen löschen")),
                   aus(aktionBereichZurueck, "", gr.arbeitsbereiche, qsTr("arbeitsbereich")))
        liste.push(...orte())
        liste.push(b(qsTr("Netzlaufwerk hinzufügen …"), "plus", "", qsTr("Netzwerk"),
                     () => holen(netzLader).neu(), true,
                     qsTr("smb sftp webdav nas server freigabe verbinden")))
        return liste.filter(e => e.geht)
    }

    // Alle Ordner zum Springen (Strg+G, und in der Befehlspalette): Favoriten, Netzlaufwerke und was man oft und
    // kürzlich besucht hat, das Häufigste vorn. Der gezeigte Ordner fehlt, dort ist man schon.
    function orte() {
        const m = seite.modell
        const kurz = pfad => pfad === m.heim ? "~" : pfad.startsWith(m.heim + "/") ? "~" + pfad.slice(m.heim.length) : pfad
        const ort = (name, symbol, gruppe, hinweis, tun, stichworte, pfad) => ({
            text: name, symbol: symbol, gruppe: gruppe, hinweis: hinweis, tun: tun, ort: true, geht: true, stichworte: stichworte,
            pfad: pfad
        })
        const favoriten = JSON.parse(Favoriten.liste())
        const oft = JSON.parse(Favoriten.haeufige())
            .filter(o => o.pfad !== m.ordner && !favoriten.some(f => f.pfad === o.pfad))
            .map(o => ort(o.name, "folder", qsTr("Oft besucht"), kurz(o.pfad), () => m.oeffnen(o.pfad), "", o.pfad))
        return oft.concat(
            favoriten.map(o => ort(o.name, o.symbol, qsTr("Favoriten"), o.pfad === "trash:/" ? "" : kurz(o.pfad),
                                   () => m.oeffnen(o.pfad), qsTr("orte gehe zu öffnen"), o.pfad)),
            JSON.parse(Netzwerk.liste()).map(e => ort(e.name, e.symbol, qsTr("Netzwerk"), e.adresse,
                                                      () => netzOeffnen(e),
                                                      qsTr("netz laufwerk server öffnen verbinden"),
                                                      e.system || e.zustand === "verbunden" ? e.pfad : "")))
    }

    // ── „Kopieren/Verschieben nach …“: Ziel suchen statt hinnavigieren ──
    // Was gemeint ist und wessen Auswahl es war; gilt auch dann noch, wenn sich dahinter etwas ändert
    property var nachPfade: []
    property bool nachVerschieben: false
    property var nachSeite: null

    function nachOrt(verschieben) {
        const l = seite.liste
        const pfade = l.auswahlListe()
        if (pfade.length === 0 || seite.modell.papierkorb || seite.netzwerkOffen || (verschieben && !l.schreibbar))
            return
        nachPfade = pfade
        nachVerschieben = verschieben
        nachSeite = seite
        zielwahl.open()
    }
    function nachDahin(pfad) {
        if (!nachSeite)
            return
        const heim = nachSeite.modell.heim
        nachSeite.modell.hinueber(nachPfade, pfad === "~" ? heim : pfad.startsWith("~/") ? heim + pfad.slice(1) : pfad,
                                  nachVerschieben)
        nachSeite.fokus()
    }
    // Zuerst die letzten Ziele, dann alles aus orte(), was ein Ordner ist; wo die Dateien schon liegen, fehlt
    function ziele() {
        const m = seite.modell
        const kurz = pfad => pfad === m.heim ? "~" : pfad.startsWith(m.heim + "/") ? "~" + pfad.slice(m.heim.length) : pfad
        const hier = nachPfade.map(p => p.slice(0, p.lastIndexOf("/")) || "/")
        const geht = pfad => pfad && pfad !== "trash:/" && !hier.every(h => h === pfad) && nachPfade.indexOf(pfad) < 0
        const gesehen = []
        const dazu = (liste) => liste.filter(e => {
            if (!geht(e.pfad) || gesehen.indexOf(e.pfad) >= 0)
                return false
            gesehen.push(e.pfad)
            return true
        }).map(e => ({ text: e.text, symbol: e.symbol, gruppe: e.gruppe, hinweis: e.hinweis || kurz(e.pfad), ort: true,
                       stichworte: "", tun: () => nachDahin(e.pfad) }))
        const drueben = seite.gegenueber
        const zuletzt = JSON.parse(Favoriten.ziele())
            .map(z => ({ text: z.name, symbol: "folder-clock", gruppe: qsTr("Letzte Ziele"), pfad: z.pfad }))
        const bereich = drueben ? [{ text: drueben.split("/").pop() || "/", symbol: "columns-2",
                                     gruppe: qsTr("Anderer Bereich"), pfad: drueben }] : []
        return dazu(zuletzt).concat(dazu(bereich), dazu(orte()), [{
            text: qsTr("Anderen Ordner auswählen …"), symbol: "folder-search", gruppe: qsTr("Sonst"), immer: true,
            tun: () => zielordner.open()
        }])
    }

    // ── Arbeitsbereiche: Aufteilungen mit Namen (Arbeitsbereichdialog.qml) ──
    readonly property var arbeitsbereiche: {
        try {
            const l = JSON.parse(einstellungen.arbeitsbereiche)
            return Array.isArray(l) ? l.filter(a => a && typeof a.name === "string" && a.sitzung) : []
        } catch (e) {
            return []
        }
    }
    // Was das Fenster zeigte, bevor ein Arbeitsbereich es ersetzte, als JSON
    property string vorigeAufteilung: ""

    function arbeitsbereicheSetzen(liste) {
        einstellungen.arbeitsbereiche = JSON.stringify(liste)
    }
    // Unter einem vorhandenen Namen ersetzt es den alten an seiner Stelle
    function arbeitsbereichSichern(name) {
        const neu = { name: name, sitzung: anordnung.sitzung() }
        const da = arbeitsbereiche.some(a => a.name === name)
        arbeitsbereicheSetzen(da ? arbeitsbereiche.map(a => a.name === name ? neu : a) : arbeitsbereiche.concat([neu]))
        melden(qsTr("Arbeitsbereich „%1“ gesichert.").arg(name))
    }
    function arbeitsbereichUmbenennen(alt, neu) {
        arbeitsbereicheSetzen(arbeitsbereiche.filter(a => a.name !== neu)
                              .map(a => a.name === alt ? { name: neu, sitzung: a.sitzung } : a))
    }
    function aufteilungZeigen(text) {
        const vorher = JSON.stringify(anordnung.sitzung())
        if (!anordnung.wiederherstellen(text))
            return false
        vorigeAufteilung = vorher
        // Gehen die alten Seiten zu, wandert der Fokus auf irgendeine neue und macht ihren Bereich zum aktiven. Danach
        // gilt wieder, was gesichert war.
        const ziel = anordnung.aktiv
        Qt.callLater(() => {
            anordnung.aktivieren(ziel)
            seite.fokus()
        })
        return true
    }
    function arbeitsbereichOeffnen(name) {
        const a = arbeitsbereiche.find(a => a.name === name)
        // Erst melden, dann öffnen: Fehlt ein Ordner, steht das danach da
        melden(qsTr("Arbeitsbereich „%1“ geöffnet.").arg(name))
        if (!a || !aufteilungZeigen(JSON.stringify(a.sitzung)))
            melden(qsTr("Der Arbeitsbereich „%1“ lässt sich nicht öffnen.").arg(name), true)
    }

    // Den Pfad des Ordners der aktiven Seite als Text in die Zwischenablage
    function pfadKopieren() {
        oberePfadleiste().pfadKopieren()
        statuszeile.melden(qsTr("Pfad kopiert: %1").arg(seite.modell.ordner))
    }

















    function pfadBearbeiten() {
        oberePfadleiste().bearbeiten()
    }

    // Die Pfadleiste der aktiven Seite: oben in der Werkzeugleiste, geteilt (oder ohne Pfad in der Werkzeugleiste)
    // über der Seite
    function oberePfadleiste() {
        return geteilt || !werkzeugleiste.pfadleiste ? seite.pfadleiste : werkzeugleiste.pfadleiste
    }

    width: Kirigami.Units.gridUnit * 64
    height: Kirigami.Units.gridUnit * 40
    title: fenster.ortsName(fenster.seite) + " — nexplorer"

    // Die Titelleiste zeichnet nexplorer selbst: Symbol, Menüs und Fensterknöpfe teilen sich die oberste Zeile, ohne
    // Menüleiste stehen die Knöpfe rechts in der Werkzeugleiste
    flags: Qt.Window | Qt.FramelessWindowHint
    // So schmal, dass alle Menüs, die Fensterknöpfe und eine Lücke zum Anfassen gerade noch hineinpassen
    minimumWidth: einstellungen.menueleiste ? menueleiste.x + menueleiste.implicitWidth + kopfknoepfe.width + Kirigami.Units.gridUnit * 3
                                            : Kirigami.Units.gridUnit * 24
    minimumHeight: Kirigami.Units.gridUnit * 14
    Fensterrand {
        parent: fenster.contentItem.parent
        fenster: fenster
    }
    Menue {
        id: fenstermenue
        readonly property bool gross: fenster.visibility === Window.Maximized || fenster.visibility === Window.FullScreen
        Menuepunkt {
            text: qsTr("Minimieren")
            icon.source: "image://symbol/chevron-down"
            onTriggered: fenster.showMinimized()
        }
        Menuepunkt {
            text: fenstermenue.gross ? qsTr("Wiederherstellen") : qsTr("Maximieren")
            icon.source: "image://symbol/" + (fenstermenue.gross ? "diamond" : "chevron-up")
            onTriggered: fenstermenue.gross ? fenster.showNormal() : fenster.showMaximized()
        }
        Menuetrenner {}
        Menuepunkt { action: aktionMenueleiste; kuerzel: "Strg+M" }
        Menuetrenner {}
        Menuepunkt { action: aktionFensterSchliessen; kuerzel: anordnung.tabAnzahl > 1 ? "Strg+Umschalt+W" : "Strg+W" }
    }

    // Netzlaufwerke: Verbindungen, die dieses Fenster gerade öffnen will (id → Seite)
    property var wartet: ({})

    // Name eines Netzlaufwerks, wenn `ordner` genau seine Wurzel ist
    function netzWurzelName(ordner) {
        Netzwerk.stand
        const w = JSON.parse(Netzwerk.wurzeln()).find(w => w.pfad === ordner)
        if (w)
            return w.name
        // Eine nextrans-Schublade heißt wie sie, nicht wie ihre Nummer
        if (!ordner.startsWith("nextrans:/"))
            return ""
        Nextrans.stand
        const s = JSON.parse(Nextrans.liste()).find(s => s.pfad === ordner)
        return s ? s.name : /^nextrans:\/\d+$/.test(ordner) ? qsTr("Schublade %1").arg(ordner.slice(10)) : ""
    }

    // Die Einstellungen bei einem Bereich öffnen (etwa „Verbindungen“ nach der Anmeldung bei nextrans)
    function einstellungenZeigen(bereich) {
        holen(einstellungsLader).zeigenBei(bereich)
    }

    // Was die Menüs der Seitenleiste (Seitenleiste.qml) im Fenster öffnen
    function netzNeu() {
        holen(netzLader).neu()
    }
    function netzBearbeiten(id) {
        holen(netzLader).bearbeiten(id)
    }
    function netzEntfernenFragen(e) {
        netzEntfernen.eintrag = e
        netzEntfernen.open()
    }
    function favoritBearbeiten(e) {
        holen(favoritLader).bearbeiten(e)
    }
    function markeBearbeiten(name) {
        holen(markenLader).bearbeiten(fenster.seite.modell, name)
    }
    function markeEntfernenFragen(name) {
        markenEntfernen.name = name
        markenEntfernen.open()
    }
    function intelligentBearbeiten(e) {
        const d = holen(suchLader)
        d.seite = fenster.seite
        d.bearbeiten(e.gesucht, e.text, e.ordner)
    }
    function korbLeeren() {
        aktionKorbLeeren.trigger()
    }

    // Ein in „Netzwerk“ gefundener Server: als Netzlaufwerk einrichten, mit seinen Angaben vorausgefüllt
    function serverEinrichten(f) {
        const d = holen(netzLader)
        d.neu()
        d.setzen({ art: f.art, server: f.server, port: f.port, ordner: f.ordner, name: f.name })
    }

    // Ein Eintrag aus Netzwerk.liste(): öffnen, wenn verbunden, sonst erst verbinden
    function namenSuchen(e) {
        holen(namenLader).zeigen(e)
    }
    function netzOeffnen(e) {
        // Vom System nicht eingehängt, aber mit gemerkten Namen
        if (e.system && !e.pfad) {
            if (JSON.parse(Namen.angaben(e.id)).stand)
                namenSuchen(e)
            else
                statuszeile.melden(qsTr("„%1“ ist gerade nicht eingehängt.").arg(e.name), true)
            return
        }
        if (e.pfad && (e.system || e.zustand === "verbunden")) {
            seite.modell.oeffnen(e.pfad)
            seite.fokus()
            return
        }
        wartet[e.id] = seite
        Netzwerk.verbinden(e.id, "", false)
    }
    // Ein schlafendes NAS aufwecken und dann verbinden (nur auf Wunsch, nie von selbst)
    function netzWecken(e) {
        wartet[e.id] = seite
        statuszeile.fehlerSchliessen()
        statuszeile.melden(qsTr("„%1“ wird aufgeweckt. Das kann bis zu zwei Minuten dauern.").arg(e.name))
        Netzwerk.aufwecken(e.id)
    }

    Connections {
        target: Netzwerk
        function onVerbunden(id, pfad) {
            const s = fenster.wartet[id]
            if (!s)
                return
            delete fenster.wartet[id]
            s.modell.oeffnen(pfad)
            s.fokus()
        }
        function onAnmelden(id, hinweis) {
            if (fenster.wartet[id])
                holen(anmeldeLader).fragen(id, hinweis)
        }
        function onFehlgeschlagen(id, text) {
            if (!fenster.wartet[id])
                return
            delete fenster.wartet[id]
            statuszeile.melden(text, true)
            const e = JSON.parse(Netzwerk.liste()).find(e => e.id === id)
            if (e && e.weckbar)
                statuszeile.anbieten(qsTr("Aufwecken"), () => fenster.netzWecken(e))
            // Mit gemerkten Namen geht Suchen trotzdem
            const n = e ? JSON.parse(Namen.angaben(id)) : ({})
            if (n.stand && n.ort)
                fenster.namenSuchen(e)
        }
    }
    Connections {
        target: Namen
        enabled: fenster.active
        function onMeldung(text, fehler) {
            statuszeile.melden(text, fehler)
        }
    }
    Loader {
        id: namenLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Namenssuche {
                onGesucht: (ort, text) => {
                    fenster.seite.modell.gemerktSuchen(ort, text)
                    fenster.seite.fokus()
                }
            }
        }
    }

    Loader {
        id: netzLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Netzlaufwerkdialog {
                transientParent: fenster
                onGespeichert: (vid, neu) => {
                    if (neu)
                        fenster.netzOeffnen({ id: vid })
                }
                onClosed: fenster.seite.fokus()
            }
        }
    }
    Loader {
        id: anmeldeLader
        active: false
        sourceComponent: Component {
            Anmeldedialog {
                transientParent: fenster
                onAbgebrochen: vid => delete fenster.wartet[vid]
            }
        }
    }
    Archivfrage {
        fenster: fenster
    }
    // Bringt ein Repository Einstellungen mit, die Programme starten können, fragt nexplorer nicht nach seinem Stand
    // Beim ersten Start: Soll nexplorer Ordner und Super+E übernehmen? Gefragt wird einmal, und nur nach dem, was noch
    // nicht so ist; danach geht es in den Einstellungen.
    function standardFragen() {
        standardUhr.start()
    }
    Timer {
        // Erst das Fenster, dann die Frage
        id: standardUhr
        interval: 400
        onTriggered: {
            standardfrage.ordner = !Dateiwahl.verwaltungAn()
            standardfrage.taste = Dateiwahl.kuerzelStand() === 0
            fenster.einstellungen.standardGefragt = true
            if (standardfrage.ordner || standardfrage.taste)
                standardfrage.open()
        }
    }
    Frage {
        id: standardfrage
        property bool ordner: false
        property bool taste: false
        zeichen: "folder"
        titel: qsTr("nexplorer als Standard verwenden?")
        text: qsTr("Das lässt sich später unter Einstellungen › Allgemein ändern.")
        QQC2.CheckBox {
            id: standardOrdner
            visible: standardfrage.ordner
            checked: true
            text: qsTr("Ordner immer in nexplorer öffnen")
        }
        QQC2.CheckBox {
            id: standardTaste
            visible: standardfrage.taste
            checked: true
            text: qsTr("nexplorer mit Super+E starten")
        }
        onClosed: fenster.seite.fokus()
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Übernehmen")
                icon.source: "image://symbol/check"
                enabled: standardfrage.ordner && standardOrdner.checked || standardfrage.taste && standardTaste.checked
                onTriggered: {
                    standardfrage.close()
                    const fehler = [standardfrage.ordner && standardOrdner.checked ? Dateiwahl.verwaltungSetzen(true) : "",
                                    standardfrage.taste && standardTaste.checked ? Dateiwahl.kuerzelSetzen(true) : ""].filter(f => f !== "")
                    if (fehler.length > 0)
                        fehler.forEach(f => fenster.melden(f, true))
                    else
                        fenster.melden(qsTr("Übernommen. Ändern lässt es sich unter Einstellungen › Allgemein."))
                }
            },
            Kirigami.Action {
                text: qsTr("Nein, danke")
                icon.source: "image://symbol/x"
                onTriggered: standardfrage.close()
            }
        ]
    }

    Frage {
        id: gitVertrauen
        zeichen: "git-branch"
        // Vertrauen erlaubt fremde Programme: nicht mit einer unbedachten Eingabetaste
        gefahr: true
        property string ordner: ""
        property string gruende: ""
        function fragen(modell) {
            ordner = modell.git_fraglich
            gruende = modell.git_gruende
            open()
        }
        titel: qsTr("Diesem Git-Ordner vertrauen?")
        text: Sprache.fuellen(qsTr("Die Git-Einstellungen in „%1“ können beim Anzeigen Programme starten (%2). "
                                   + "Deshalb zeigt nexplorer hier keine Git-Zeichen.\n\nVertraue dem Ordner nur, wenn "
                                   + "er von dir ist oder du weißt, woher er kommt. Ändern sich die Einstellungen, "
                                   + "fragt nexplorer neu."),
                              [gitVertrauen.ordner, gitVertrauen.gruende])
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Vertrauen")
                icon.source: "image://symbol/check"
                onTriggered: {
                    const fehler = fenster.seite.modell.gitVertrauen(gitVertrauen.ordner)
                    if (fehler)
                        statuszeile.melden(fehler, true)
                    gitVertrauen.close()
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: gitVertrauen.close()
            }
        ]
    }
    Frage {
        id: netzEntfernen
        zeichen: "trash-2"
        gefahr: true
        property var eintrag: ({})
        titel: qsTr("Netzlaufwerk entfernen?")
        text: qsTr("„%1“ verschwindet aus der Seitenleiste, ein gemerktes Passwort aus dem Schlüsselbund. "
                   + "Auf dem Server bleibt alles, wie es ist.").arg(eintrag.name || "")
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Entfernen")
                icon.source: "image://symbol/trash-2"
                onTriggered: {
                    Netzwerk.entfernen(netzEntfernen.eintrag.id)
                    netzEntfernen.close()
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: netzEntfernen.close()
            }
        ]
    }

    Loader {
        id: markenLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Schlagwortdialog {
                transientParent: fenster
            }
        }
    }

    Frage {
        id: markenEntfernen
        zeichen: "tag"
        gefahr: true
        property string name: ""
        titel: qsTr("Schlagwort entfernen?")
        text: qsTr("„%1“ verschwindet aus der Seitenleiste und von allen Dateien im Persönlichen Ordner. "
                   + "Die Dateien selbst bleiben. Mit Strg+Z kommt es an die Dateien zurück.").arg(name)
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Entfernen")
                icon.source: "image://symbol/trash-2"
                onTriggered: {
                    fenster.seite.modell.schlagwortUeberall(markenEntfernen.name, "")
                    Schlagworte.entfernen(markenEntfernen.name)
                    markenEntfernen.close()
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: markenEntfernen.close()
            }
        ]
    }

    // Die laufende Suche speichern, oder die schon gespeicherte bearbeiten: im Fenster „Intelligenter Ordner“
    // (Suchdialog.qml), mit allen Regeln, Orten, Name und Aussehen
    function sucheSpeichern() {
        const s = fenster.seite, m = s.modell
        if (!m.suche || /^(zuletzt|flach):/.test(m.suche))
            return
        const name = s.intelligent || Suchen.nameVon(m.suche, m.ordner)
        const d = holen(suchLader)
        d.seite = s
        if (name)
            d.bearbeiten(name, m.suche, m.ordner)
        else
            d.neu(m.suche, m.ordner)
    }
    // „Neuer intelligenter Ordner“: das Fenster dafür, mit einer ersten Regel
    function intelligentNeu() {
        const d = holen(suchLader)
        d.seite = fenster.seite
        d.leer()
    }

    // Geräte. Gerätedateien, an denen dieses Fenster gerade etwas tut (→ Name), damit nur es meldet, was daraus wurde
    property var geraetAuftraege: ({})

    function geraetMerken(g) {
        const a = geraetAuftraege
        a[g.geraet] = g.name
        geraetAuftraege = a
    }

    function geraetOeffnen(g) {
        if (g.arbeitet)
            return
        // Auch, wenn es schon offen war: Seitdem kann es gesperrt sein
        if (g.apfel) {
            const s = fenster.seite
            holen(apfelLader).verbinden(g, ort => {
                s.modell.oeffnen(ort)
                s.fokus()
            })
            return
        }
        if (g.ort) {
            fenster.seite.modell.oeffnen(g.ort)
            fenster.seite.fokus()
            return
        }
        geraetEinhaengen(g, true)
    }

    function geraetEinhaengen(g, oeffnen) {
        geraetMerken(g)
        if (oeffnen)
            fenster.geraetOeffnenNach = g.geraet
        Geraete.einhaengen(g.geraet)
    }
    property string geraetOeffnenNach: ""

    // Fragt das Gerät nach seinem Passwort (Laufwerkfrage.qml): Hat es dieses Fenster geöffnet?
    function geraetErwartet(geraet) {
        return geraet in geraetAuftraege
    }
    function geraetAufgeben(geraet) {
        delete geraetAuftraege[geraet]
        if (geraetOeffnenNach === geraet)
            geraetOeffnenNach = ""
    }
    Laufwerkfrage {
        fenster: fenster
    }

    // Seiten dieses Fensters, die auf dem Gerät stehen, gehen vorher in den Persönlichen Ordner
    function geraetVerlassen(g) {
        if (!g.ort || g.ort === "/")
            return
        for (const s of alleSeiten()) {
            if (s && (s.modell.ordner === g.ort || s.modell.ordner.startsWith(g.ort + "/")))
                s.modell.oeffnen(s.modell.heim)
        }
    }

    function geraetAushaengen(g) {
        geraetMerken(g)
        geraetVerlassen(g)
        Geraete.aushaengen(g.geraet)
    }

    function geraetAuswerfen(g) {
        geraetMerken(g)
        geraetVerlassen(g)
        Geraete.auswerfen(g.geraet)
    }

    // Fotos von Karte, Kamera oder iPhone: das Gerät, in dessen Wurzel oder DCIM `ordner` steht
    function fotoGeraet(ordner) {
        for (const g of JSON.parse(Geraete.liste()))
            if (g.fotos && g.ort && (ordner === g.ort || ordner.startsWith(g.ort + "/")
                                     && /^\/DCIM(\/|$)/i.test(ordner.slice(g.ort.length))))
                return Object.assign(g, { name: seitenleiste.geraetName(g) })
        return null
    }
    function fotosImportieren(g) {
        if (g && g.apfel)
            holen(apfelLader).verbinden(g, ort => holen(importLader).zeigen(Object.assign(g, { ort: ort })))
        else if (g)
            holen(importLader).zeigen(g)
    }

    // Verschoben oder gelöscht: Die Sammelablage vergisst, was nicht mehr dort liegt
    Connections {
        target: Auftragsliste
        function onAktivChanged() {
            if (Auftragsliste.aktiv === 0 && Ablage.anzahl > 0)
                Ablage.aufraeumen()
        }
    }

    // Die Einstellung gilt für die Aufträge, die danach kommen (gemeinsam für alle Fenster)
    Connections {
        target: fenster.einstellungen
        function onNachpruefenChanged() {
            Auftragsliste.nachpruefenSetzen(fenster.einstellungen.nachpruefen)
        }
        function onProtokollChanged() {
            Auftragsliste.protokollSetzen(fenster.einstellungen.protokoll)
        }
        function onFotosZusammenChanged() {
            Auftragsliste.fotosSetzen(fenster.einstellungen.fotosZusammen)
        }
    }

    Connections {
        target: Geraete
        function onAbgezogen(ort, name) {
            for (const s of alleSeiten())
                if (s && (s.modell.ordner === ort || s.modell.ordner.startsWith(ort + "/"))) {
                    s.modell.oeffnen(s.modell.heim)
                    statuszeile.melden(qsTr("„%1“ wurde abgezogen.").arg(name))
                }
        }
        function onEingehaengt(geraet, ort) {
            if (!(geraet in fenster.geraetAuftraege))
                return
            delete fenster.geraetAuftraege[geraet]
            if (fenster.geraetOeffnenNach === geraet) {
                fenster.geraetOeffnenNach = ""
                fenster.seite.modell.oeffnen(ort)
                fenster.seite.fokus()
            }
        }
        function onAusgehaengt(geraet, ausgeworfen) {
            if (!(geraet in fenster.geraetAuftraege))
                return
            const name = fenster.geraetAuftraege[geraet] || qsTr("Das Gerät")
            delete fenster.geraetAuftraege[geraet]
            statuszeile.melden((ausgeworfen ? qsTr("„%1“ kann jetzt abgezogen werden.")
                                           : qsTr("„%1“ ist ausgehängt.")).arg(name))
        }
        // Programme halten noch etwas darauf fest: zeigen, welche
        function onBlockiert(geraet, ausgeworfen, nutzer) {
            if (!(geraet in fenster.geraetAuftraege))
                return
            const name = fenster.geraetAuftraege[geraet]
            delete fenster.geraetAuftraege[geraet]
            const g = JSON.parse(Geraete.liste()).find(x => x.geraet === geraet) || { geraet: geraet }
            g.name = name || seitenleiste.geraetName(g)
            holen(belegtLader).zeigen(g, ausgeworfen, JSON.parse(nutzer), fenster.seite.modell.heim)
        }
        function onFehler(geraet, text) {
            if (!(geraet in fenster.geraetAuftraege))
                return
            delete fenster.geraetAuftraege[geraet]
            if (fenster.geraetOeffnenNach === geraet)
                fenster.geraetOeffnenNach = ""
            statuszeile.melden(text, true)
        }
    }

    function bereichAusblenden(name) {
        if (!name || einstellungen.ausgeblendet.indexOf(name) >= 0)
            return
        const a = einstellungen.ausgeblendet.slice()
        a.push(name)
        einstellungen.ausgeblendet = a
        statuszeile.melden(qsTr("„%1“ ist ausgeblendet. Zurückholen: Einstellungen, Seitenleiste.")
                           .arg(seitenleiste.bereichName(name)))
    }

    // Die Seitenleiste (F9). In einem sehr schmalen Fenster tritt sie von selbst zur Seite, bis man sie dort mit F9
    // ausdrücklich holt.
    readonly property bool schmal: width < Kirigami.Units.gridUnit * 30
    property bool schmalTrotzdem: false
    readonly property bool leisteZeigen: einstellungen.seitenleiste && (!schmal || schmalTrotzdem)
    onSchmalChanged: schmalTrotzdem = false
    function leisteUmschalten() {
        if (schmal && einstellungen.seitenleiste)
            schmalTrotzdem = !schmalTrotzdem
        else
            einstellungen.seitenleiste = !einstellungen.seitenleiste
    }

    Loader {
        id: favoritLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Favoritdialog {
                transientParent: fenster
                onClosed: fenster.seite.fokus()
            }
        }
    }

    Loader {
        id: arbeitsbereichLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Arbeitsbereichdialog {
                hauptfenster: fenster
                transientParent: fenster
                onClosed: fenster.seite.fokus()
            }
        }
    }

    Loader {
        id: suchLader
        active: false
        // Dialoge richten sich nach ihrem Elternteil: ohne Fläche gingen sie klein oben links auf
        anchors.fill: parent
        sourceComponent: Component {
            Suchdialog {
                transientParent: fenster
                onClosed: fenster.seite.fokus()
                // Gesichert: die Seite zeigt ab jetzt diesen intelligenten Ordner, so wie er jetzt sucht
                onGesichert: (name, text, ordner) => seitenleiste.gesuchtZeigen({ gesucht: name, text: text, ordner: ordner })
            }
        }
    }

    // Für „Neue Fenster beginnen im zuletzt geöffneten Ordner“: nur lokale Ordner, keine Suchen, kein Papierkorb
    Connections {
        target: fenster.seite.modell
        function onOrdnerChanged() {
            const m = fenster.seite.modell
            fenster.mitgehen()
            if (m.ordner.startsWith("/") && !m.papierkorb && !m.netz && m.suche === "")
                fenster.einstellungen.letzterOrdner = m.ordner
        }
    }

    Component.onCompleted: {
        Auftragsliste.nachpruefenSetzen(einstellungen.nachpruefen)
        Auftragsliste.protokollSetzen(einstellungen.protokoll)
        Auftragsliste.fotosSetzen(einstellungen.fotosZusammen)
        if (markieren.length > 0)
            fenster.seite.modell.zeigen(start, markieren)
        else if (start === "zuletzt")
            fenster.seite.modell.ankommen(fenster.einstellungen.letzterOrdner)
        // Wie beim letzten Mal: nur das erste Fenster beim Start, sonst der Persönliche Ordner
        else if (start === "sitzung")
            (app.fenster.length === 0 && anordnung.wiederherstellen(fenster.einstellungen.sitzung))
                || fenster.seite.modell.oeffnen("~")
        else
            startOeffnen(start)
        fenster.seite.fokus()
    }
    // Gibt es den eingestellten Startordner nicht (mehr), beginnt das Fenster im Persönlichen Ordner und sagt es
    function startOeffnen(ordner) {
        const fehlt = ordner === einstellungen.startordner && Favoriten.ordnerFehlt(ordner)
        seite.modell.oeffnen(fehlt ? "~" : ordner)
        if (fehlt)
            Qt.callLater(() => seite.meldung(qsTr("Den Startordner „%1“ gibt es nicht.").arg(ordner)))
    }

    // Geschlossene Fenster ganz abbauen, damit Beobachter und Modell mit ihnen gehen. Laufende Aufträge machen weiter;
    // nexplorer endet erst, wenn sie fertig sind (Hauptfenster.qml).
    onClosing: {
        // Das letzte Fenster merkt sich seine Anordnung (beim Beenden mit Strg+Q tut es das zuletzt benutzte)
        if (!app.beendet && app.fenster.length <= 1)
            sitzungMerken()
        Qt.callLater(destroy)
    }
    Component.onDestruction: app.fensterZu(fenster)

    function neuesFenster() {
        app.neuesFenster(fenster.seite.modell.papierkorb ? "trash:/" : fenster.seite.modell.ordner)
    }

    header: Werkzeugleiste {
        id: werkzeugleiste
        fenster: fenster
        katalog: fenster.werkzeugKatalog()
        onAnpassen: holen(anpassenLader).open()
    }

    QQC2.Action {
        id: aktionZurueck
        text: qsTr("Zurück")
        icon.source: "image://symbol/chevron-left"
        enabled: fenster.seite.modell.vorher
        shortcut: StandardKey.Back
        onTriggered: fenster.seite.modell.zurueck()
    }
    QQC2.Action {
        id: aktionVor
        text: qsTr("Vor")
        icon.source: "image://symbol/chevron-right"
        enabled: fenster.seite.modell.nachher
        shortcut: StandardKey.Forward
        onTriggered: fenster.seite.modell.vor()
    }
    QQC2.Action {
        id: aktionHoch
        text: qsTr("Übergeordneter Ordner")
        icon.source: "image://symbol/arrow-up"
        enabled: fenster.seite.modell.ordner !== "/" && !fenster.seite.modell.papierkorb
        shortcut: "Alt+Up"
        onTriggered: fenster.seite.modell.hoch()
    }
    QQC2.ActionGroup {
        id: ansichtsGruppe
    }
    QQC2.Action {
        id: aktionFuerAlle
        text: qsTr("Diese Ansicht für alle Ordner")
        icon.source: "image://symbol/copy-check"
        enabled: fenster.seite.liste.ansichtOrt !== ""
        onTriggered: {
            fenster.seite.liste.ansichtFuerAlle()
            for (const s of fenster.alleSeiten())
                if (s !== fenster.seite)
                    s.liste.ansichtLaden()
            statuszeile.melden(fenster.einstellungen.ansichtJeOrdner
                ? qsTr("Alle Ordner zeigen jetzt diese Ansicht, bis du sie in einem änderst.")
                : qsTr("Alle Ordner zeigen jetzt diese Ansicht."))
        }
    }
    QQC2.Action {
        id: aktionUeblich
        text: qsTr("Übliche Ansicht für diesen Ordner")
        icon.source: "image://symbol/undo-2"
        enabled: fenster.seite.liste.eigeneAnsicht && fenster.einstellungen.ansichtJeOrdner
        onTriggered: fenster.seite.liste.ansichtVergessen()
    }
    QQC2.Action {
        id: aktionSymbole
        text: qsTr("Symbole")
        icon.source: "image://symbol/layout-grid"
        checkable: true
        checked: fenster.seite.liste.symbole
        QQC2.ActionGroup.group: ansichtsGruppe
        shortcut: "Ctrl+1"
        onTriggered: {
            fenster.seite.liste.spaltenansicht = false
            fenster.seite.liste.symbole = true
        }
    }
    QQC2.Action {
        id: aktionDetails
        text: qsTr("Details")
        icon.source: "image://symbol/rows-3"
        checkable: true
        checked: !fenster.seite.liste.symbole && !fenster.seite.liste.baum && !fenster.seite.liste.spaltenansicht
        QQC2.ActionGroup.group: ansichtsGruppe
        shortcut: "Ctrl+2"
        onTriggered: fenster.detailsZeigen(false)
    }
    QQC2.Action {
        id: aktionSeitenleiste
        text: qsTr("Seitenleiste")
        icon.source: "image://symbol/panel-left"
        checkable: true
        checked: fenster.leisteZeigen
        shortcut: "F9"
        onTriggered: {
            fenster.leisteUmschalten()
            checked = Qt.binding(() => fenster.leisteZeigen)
        }
    }

    // Details mit aufklappbaren Ordnern (in Dolphin „Erweiterbare Ordner“)
    QQC2.Action {
        id: aktionBaum
        text: qsTr("Baum")
        icon.source: "image://symbol/list-tree"
        checkable: true
        checked: !fenster.seite.liste.symbole && fenster.seite.liste.baum && !fenster.seite.liste.spaltenansicht
        QQC2.ActionGroup.group: ansichtsGruppe
        shortcut: "Ctrl+4"
        onTriggered: fenster.detailsZeigen(true)
    }
    // Alle Dateien aus allen Unterordnern in einer Liste, zum Sortieren, Filtern und Auswählen über Ordnergrenzen hinweg
    QQC2.Action {
        id: aktionFlach
        text: qsTr("Alle Unterordner in einer Liste")
        icon.source: "image://symbol/layers"
        checkable: true
        checked: fenster.seite.liste.flach
        enabled: fenster.seite.liste.flach || fenster.seite.liste.flachGeht
        shortcut: "Ctrl+6"
        onTriggered: {
            const s = fenster.seite, an = !s.liste.flach
            if (an && s.modell.suche !== "")
                s.regelnBeenden()
            s.modell.suchen(an ? "flach:dateien" : "")
            s.fokus()
            checked = Qt.binding(() => fenster.seite.liste.flach)
        }
    }
    // Spalten wie im Finder: jeder Ordner eine Spalte, rechts der Inhalt oder die Vorschau des ausgewählten
    QQC2.Action {
        id: aktionSpalten
        text: qsTr("Spalten")
        icon.source: "image://symbol/columns-3"
        checkable: true
        checked: !fenster.seite.liste.symbole && fenster.seite.liste.spaltenansicht
        QQC2.ActionGroup.group: ansichtsGruppe
        shortcut: "Ctrl+5"
        onTriggered: {
            const l = fenster.seite.liste
            l.symbole = false
            l.spaltenansicht = true
        }
    }
    Shortcut {
        // Wie in Dolphin, wo Strg+3 die Details sind
        sequences: ["Ctrl+3"]
        onActivated: fenster.detailsZeigen(false)
    }

    function detailsZeigen(baum) {
        const l = fenster.seite.liste
        // Beides auf einmal: sonst sicherte die Ansicht je Ordner einen Zwischenstand
        l.baum = baum
        l.symbole = false
        l.spaltenansicht = false
    }

    QQC2.Action {
        id: aktionTeilen
        text: qsTr("Geteilte Ansicht")
        icon.source: "image://symbol/columns-2"
        checkable: true
        checked: fenster.geteilt
        shortcut: "F3"
        onTriggered: fenster.teilen()
    }

    QQC2.Action {
        id: aktionVersteckte
        text: qsTr("Versteckte Dateien anzeigen")
        icon.source: "image://symbol/eye"
        checkable: true
        checked: fenster.seite.modell.versteckte
        shortcut: "Ctrl+H"
        onTriggered: fenster.einstellungen.versteckte = checked
    }
    QQC2.Action {
        id: aktionRueckgaengig
        text: Auftragsliste.kannRueckgaengig ? qsTr("Rückgängig: %1").arg(Auftragsliste.rueckgaengigText)
                                             : qsTr("Rückgängig")
        icon.source: "image://symbol/undo-2"
        enabled: Auftragsliste.kannRueckgaengig
        shortcut: StandardKey.Undo
        onTriggered: fenster.seite.modell.rueckgaengig()
    }
    QQC2.Action {
        id: aktionVerlauf
        text: qsTr("Verlauf …")
        icon.source: "image://symbol/rotate-ccw-clock"
        shortcut: "Ctrl+Alt+Z"
        onTriggered: fenster.verlaufZeigen()
    }
    QQC2.Action {
        id: aktionWiederholen
        text: Auftragsliste.kannWiederholen ? qsTr("Wiederholen: %1").arg(Auftragsliste.wiederholenText)
                                            : qsTr("Wiederholen")
        icon.source: "image://symbol/redo-2"
        enabled: Auftragsliste.kannWiederholen
        shortcut: StandardKey.Redo
        onTriggered: fenster.seite.modell.wiederholen()
    }
    QQC2.Action {
        id: aktionNeuesFenster
        text: qsTr("Neues Fenster")
        icon.source: "image://symbol/app-window"
        shortcut: StandardKey.New
        onTriggered: fenster.neuesFenster()
    }
    QQC2.Action {
        id: aktionPalette
        text: qsTr("Befehle …")
        icon.source: "image://symbol/command"
        shortcut: "Ctrl+Shift+P"
        onTriggered: palette.open()
    }
    Befehlspalette {
        id: palette
        quelle: () => fenster.befehle()
        pfadOeffnen: pfad => fenster.seite.modell.oeffnen(pfad)
        onClosed: fenster.seite.fokus()
    }
    QQC2.Action {
        id: aktionSpringen
        text: qsTr("Zu einem Ordner springen …")
        icon.source: "image://symbol/folder-search"
        shortcut: "Ctrl+G"
        onTriggered: springen.open()
    }
    Befehlspalette {
        id: springen
        aufforderung: qsTr("Ordner, auch in Stücken: „rech 26“ findet Rechnungen/2026")
        quelle: () => fenster.orte()
        pfadOeffnen: pfad => fenster.seite.modell.oeffnen(pfad)
        onClosed: fenster.seite.fokus()
    }
    Befehlspalette {
        id: zielwahl
        titel: fenster.nachPfade.length === 1
               ? (fenster.nachVerschieben ? qsTr("Verschieben nach: „%1“") : qsTr("Kopieren nach: „%1“"))
                 .arg(fenster.nachPfade[0].split("/").pop())
               : (fenster.nachVerschieben ? qsTr("Verschieben nach: %1", "Auswahl")
                                          : qsTr("Kopieren nach: %1", "Auswahl"))
                 .arg(fenster.nachSeite ? fenster.nachSeite.liste.umfang(fenster.nachPfade) : "")
        aufforderung: qsTr("Zielordner suchen, oder ein Pfad mit / oder ~")
        pfadText: fenster.nachVerschieben ? qsTr("Verschieben nach: %1") : qsTr("Kopieren nach: %1")
        quelle: () => fenster.ziele()
        pfadOeffnen: pfad => fenster.nachDahin(pfad)
        onClosed: fenster.seite.fokus()
    }
    QD.FolderDialog {
        id: zielordner
        title: fenster.nachVerschieben ? qsTr("Verschieben nach") : qsTr("Kopieren nach")
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            if (p)
                fenster.nachDahin(p)
        }
    }
    QQC2.Action {
        id: aktionKopierenNach
        text: qsTr("Kopieren nach …")
        icon.source: "image://symbol/folder-output"
        shortcut: "Ctrl+Shift+C"
        enabled: fenster.hatAuswahl && !fenster.seite.modell.papierkorb
        onTriggered: fenster.nachOrt(false)
    }
    QQC2.Action {
        id: aktionVerschiebenNach
        text: qsTr("Verschieben nach …")
        icon.source: "image://symbol/folder-symlink"
        shortcut: "Ctrl+Shift+X"
        enabled: fenster.hatAuswahl && !fenster.seite.modell.papierkorb && fenster.seite.liste.schreibbar
        onTriggered: fenster.nachOrt(true)
    }
    QQC2.Action {
        id: aktionBereichSichern
        text: qsTr("Diese Aufteilung sichern …")
        icon.source: "image://symbol/save"
        onTriggered: holen(arbeitsbereichLader).zeigen(true)
    }
    QQC2.Action {
        id: aktionBereicheVerwalten
        text: qsTr("Arbeitsbereiche verwalten …")
        icon.source: "image://symbol/pencil"
        enabled: fenster.arbeitsbereiche.length > 0
        onTriggered: holen(arbeitsbereichLader).zeigen(false)
    }
    QQC2.Action {
        id: aktionBereichZurueck
        text: qsTr("Zurück zur vorigen Aufteilung")
        icon.source: "image://symbol/undo-2"
        enabled: fenster.vorigeAufteilung !== ""
        onTriggered: fenster.aufteilungZeigen(fenster.vorigeAufteilung)
    }
    QQC2.Action {
        id: aktionEinstellungen
        text: qsTr("Einstellungen …")
        icon.source: "image://symbol/settings"
        // Wie in Dolphin
        shortcut: "Ctrl+Shift+,"
        onTriggered: holen(einstellungsLader).open()
    }

    // ---- Weitere Aktionen: für Menüleiste, Werkzeugleiste und Menü. Tasten, die die Dateiliste selbst fängt (Entf, F2,
    // Strg+C …), stehen nur als Text im Menü (Menuepunkt.kuerzel), sonst nähme die Aktion sie ihr weg.

    readonly property bool hatAuswahl: seite.liste.auswahlAnzahl > 0
    readonly property bool schreibbar: seite.liste.schreibbar

    QQC2.Action {
        id: aktionNeuLaden
        text: qsTr("Neu laden")
        icon.source: "image://symbol/rotate-cw"
        onTriggered: fenster.seite.modell.neuLaden()
    }
    QQC2.Action {
        id: aktionPfadKopieren
        text: qsTr("Pfad kopieren")
        icon.source: "image://symbol/copy"
        enabled: !fenster.seite.modell.papierkorb
        onTriggered: fenster.pfadKopieren()
    }
    QQC2.Action {
        id: aktionStartseite
        text: qsTr("Startordner")
        icon.source: "image://symbol/house"
        shortcut: "Alt+Home"
        onTriggered: {
            const s = fenster.einstellungen.startordner
            fenster.startOeffnen(s && s !== "zuletzt" && s !== "sitzung" ? s : "~")
            fenster.seite.fokus()
        }
    }
    QQC2.Action {
        id: aktionNeuerOrdner
        text: qsTr("Neuer Ordner …")
        icon.source: "image://symbol/folder-plus"
        enabled: fenster.schreibbar || fenster.seite.liste.schubladeSchreibbar
        onTriggered: fenster.seite.liste.neuerOrdner()
    }
    QQC2.Action {
        id: aktionIntelligent
        text: qsTr("Neuer intelligenter Ordner …")
        icon.source: "image://symbol/folder-search"
        shortcut: "Ctrl+Alt+N"
        onTriggered: fenster.intelligentNeu()
    }
    QQC2.Action {
        id: aktionNeueDatei
        text: qsTr("Neue Textdatei …")
        icon.source: "image://symbol/file-plus"
        enabled: fenster.schreibbar
        onTriggered: fenster.seite.liste.neueDatei(null)
    }
    QQC2.Action {
        id: aktionAusschneiden
        text: qsTr("Ausschneiden")
        icon.source: "image://symbol/scissors"
        enabled: fenster.hatAuswahl && fenster.schreibbar
        onTriggered: fenster.seite.liste.ausschneiden()
    }
    QQC2.Action {
        id: aktionKopieren
        text: qsTr("Kopieren")
        icon.source: "image://symbol/copy"
        enabled: fenster.hatAuswahl
        onTriggered: fenster.seite.liste.kopieren()
    }
    QQC2.Action {
        id: aktionAdresseKopieren
        text: qsTr("Adresse kopieren")
        icon.source: "image://symbol/clipboard-copy"
        enabled: fenster.hatAuswahl && fenster.schreibbar
        onTriggered: fenster.seite.liste.adresseKopieren()
    }
    QQC2.Action {
        id: aktionEinfuegen
        text: qsTr("Einfügen")
        icon.source: "image://symbol/clipboard-paste"
        enabled: fenster.schreibbar || fenster.seite.liste.schubladeSchreibbar
        // Liegt nichts Passendes in der Zwischenablage, sagt das Modell, was fehlt
        onTriggered: fenster.seite.modell.einfuegen()
    }
    QQC2.Action {
        id: aktionUmbenennen
        text: qsTr("Umbenennen …")
        icon.source: "image://symbol/pencil"
        enabled: fenster.hatAuswahl && (fenster.schreibbar || fenster.seite.liste.schubladeAendern)
        onTriggered: fenster.seite.liste.umbenennen()
    }
    QQC2.Action {
        id: aktionInNeuenOrdner
        text: qsTr("In neuen Ordner verschieben …")
        icon.source: "image://symbol/folder-input"
        shortcut: "Ctrl+Alt+M"
        enabled: fenster.hatAuswahl && fenster.schreibbar && !fenster.seite.modell.papierkorb && fenster.seite.modell.suche === ""
        onTriggered: fenster.seite.liste.inNeuenOrdner()
    }
    QQC2.Action {
        id: aktionDuplizieren
        text: qsTr("Hier duplizieren")
        icon.source: "image://symbol/copy-plus"
        enabled: fenster.hatAuswahl && fenster.schreibbar
        onTriggered: fenster.seite.liste.duplizieren()
    }
    QQC2.Action {
        id: aktionZip
        shortcut: "Ctrl+Alt+K"
        text: qsTr("Komprimieren (ZIP)")
        icon.source: "image://symbol/file-archive"
        enabled: fenster.hatAuswahl && fenster.schreibbar && fenster.seite.liste.packenGeht && !fenster.seite.modell.netz
        onTriggered: fenster.seite.liste.packenZip()
    }
    QQC2.Action {
        id: aktionPacken
        shortcut: "Ctrl+Shift+K"
        text: qsTr("Komprimieren als …")
        icon.source: "image://symbol/package"
        enabled: aktionZip.enabled
        onTriggered: fenster.seite.liste.packenFragen()
    }
    QQC2.Action {
        id: aktionEntpacken
        shortcut: "Ctrl+Alt+E"
        text: qsTr("Entpacken")
        icon.source: "image://symbol/package-open"
        enabled: fenster.schreibbar && fenster.seite.liste.packenGeht && fenster.seite.liste.archiveInAuswahl() > 0
        onTriggered: fenster.seite.liste.entpacken(false)
    }
    QQC2.Action {
        id: aktionEntpackenHinueber
        text: qsTr("In den anderen Bereich entpacken")
        icon.source: "image://symbol/package-open"
        enabled: fenster.seite.gegenueber !== "" && fenster.seite.liste.packenGeht && fenster.seite.liste.archiveInAuswahl() > 0
        onTriggered: fenster.seite.liste.entpacken(true)
    }
    QQC2.Action {
        id: aktionWegwerfen
        text: qsTr("In den Papierkorb werfen")
        icon.source: "image://symbol/trash-2"
        enabled: fenster.hatAuswahl && fenster.schreibbar && !fenster.seite.modell.netz
        onTriggered: fenster.seite.liste.wegwerfen()
    }
    QQC2.Action {
        id: aktionLoeschen
        text: qsTr("Endgültig löschen …")
        icon.source: "image://symbol/circle-x"
        enabled: fenster.hatAuswahl
        onTriggered: fenster.seite.liste.loeschenFragen()
    }
    // Leeren geht von überall, nicht nur aus dem Papierkorb heraus; die Rückfrage kommt von der Liste
    QQC2.Action {
        id: aktionKorbLeeren
        text: qsTr("Papierkorb leeren …")
        icon.source: "image://symbol/trash"
        onTriggered: fenster.seite.liste.papierkorbLeeren()
    }
    QQC2.Action {
        id: aktionEigenschaften
        text: fenster.hatAuswahl ? qsTr("Eigenschaften") : qsTr("Eigenschaften dieses Ordners")
        icon.source: "image://symbol/info"
        enabled: fenster.hatAuswahl || !fenster.seite.modell.papierkorb
        onTriggered: fenster.seite.liste.eigenschaftenZeigen()
    }
    QQC2.Action {
        id: aktionSchnellansicht
        text: qsTr("Schnellansicht")
        icon.source: "image://symbol/scan-eye"
        enabled: fenster.seite.liste.ansicht.currentIndex >= 0
        onTriggered: fenster.seite.liste.schnellansichtZeigen()
    }
    QQC2.Action {
        id: aktionOeffnenMit
        text: qsTr("Öffnen mit …")
        icon.source: "image://symbol/app-window"
        enabled: fenster.hatAuswahl && fenster.schreibbar
        onTriggered: fenster.seite.liste.anderesProgramm()
    }
    // Im ausgewählten Ordner, sonst in dem, der gezeigt wird
    QQC2.Action {
        id: aktionVergleichen
        shortcut: "Ctrl+Alt+V"
        text: fenster.seite.liste.auswahlAnzahl === 0 && fenster.geteilt ? qsTr("Ordner vergleichen")
                                                                         : qsTr("Vergleichen")
        icon.source: "image://symbol/git-compare"
        enabled: fenster.vergleichbar
        onTriggered: fenster.vergleichenAuswahl()
    }
    // Nur auf Netzlaufwerken, die einen eigenen Papierkorb zeigen (Synology)
    QQC2.Action {
        id: aktionNetzkorb
        text: qsTr("Papierkorb dieses Netzlaufwerks")
        icon.source: "image://symbol/trash-2"
        enabled: fenster.seite.modell.netzkorb !== "" && fenster.seite.modell.netzkorb_von === ""
        onTriggered: fenster.seite.modell.netzkorbOeffnen()
    }
    QQC2.Action {
        id: aktionAbgleichen
        text: qsTr("Ordner abgleichen …")
        icon.source: "image://symbol/folder-sync"
        enabled: fenster.abgleichbar
        onTriggered: fenster.abgleichenAuswahl()
    }
    QQC2.Action {
        id: aktionGemeinsam
        text: qsTr("Gemeinsam durch die Ordner gehen")
        icon.source: "image://symbol/link"
        checkable: true
        checked: fenster.gemeinsam
        enabled: fenster.geteilt
        onTriggered: {
            fenster.gemeinsamUmschalten()
            checked = Qt.binding(() => fenster.gemeinsam)
        }
    }
    QQC2.Action {
        id: aktionPdf
        text: qsTr("PDF-Seiten bearbeiten oder zusammenfügen …")
        icon.source: "image://symbol/file-pen"
        enabled: fenster.seite.liste.auswahlAnzahl > 0 && !fenster.seite.modell.netz && !fenster.seite.modell.papierkorb
                 && !fenster.seite.liste.imArchiv && !fenster.seite.netzwerkOffen
        onTriggered: {
            const liste = fenster.seite.liste.gezeigteListe()
            const art = fenster.seite.liste.pdfArt(liste)
            if (!pdfauskunft.da())
                fenster.melden(qsTr("Dafür fehlt das Paket qpdf."), true)
            else if (!art)
                fenster.melden(qsTr("Dafür nur PDFs und Bilder auswählen."), true)
            else
                app.pdfBearbeiten(liste, art !== "pdf")
        }
    }
    Pdfwerk {
        id: pdfauskunft
    }
    QQC2.Action {
        id: aktionFassungen
        text: fenster.seite.liste.auswahlAnzahl === 0 ? qsTr("Frühere Fassungen dieses Ordners …")
                                                      : qsTr("Frühere Fassungen …")
        icon.source: "image://symbol/file-clock"
        enabled: fenster.seite.liste.auswahlAnzahl <= 1 && !fenster.seite.modell.netz && !fenster.seite.modell.papierkorb
                 && !fenster.seite.liste.imArchiv && !fenster.seite.netzwerkOffen
                 && (fenster.seite.liste.auswahlAnzahl === 1 || (fenster.seite.modell.suche === "" && fenster.seite.modell.ordner.startsWith("/")))
        onTriggered: fenster.fassungen(fenster.seite.liste.auswahlAnzahl === 1 ? fenster.seite.liste.gezeigteListe()[0]
                                                                               : fenster.seite.modell.ordner)
    }
    QQC2.Action {
        id: aktionStatistik
        shortcut: "Ctrl+Alt+S"
        text: fenster.seite.liste.auswahlAnzahl === 1 ? qsTr("Statistik") : qsTr("Statistik dieses Ordners")
        icon.source: "image://symbol/chart-pie"
        enabled: { fenster.seite.liste.auswahlStand; fenster.seite.modell.ordner; return fenster.seite.liste.statistikZiel() !== "" }
        onTriggered: {
            const ziel = fenster.seite.liste.statistikZiel()
            if (ziel)
                fenster.statistik(ziel)
        }
    }
    QQC2.Action {
        id: aktionAufraeumen
        shortcut: "Ctrl+Alt+A"
        text: qsTr("Aufräumen …")
        icon.source: "image://symbol/brush-cleaning"
        onTriggered: fenster.aufraeumen()
    }
    QQC2.Action {
        id: aktionTerminal
        text: qsTr("Terminal hier öffnen")
        icon.source: "image://symbol/square-terminal"
        enabled: !fenster.seite.modell.papierkorb && !fenster.seite.modell.suche
        shortcut: "Shift+F4"
        onTriggered: {
            const l = fenster.seite.liste
            const auswahl = l.gezeigteListe()
            const ordner = auswahl.length === 1 && fenster.seite.modell.ordnerUnter(auswahl) > 0
                ? auswahl[0] : fenster.seite.modell.ordner
            const fehler = Programme.terminal(ordner)
            if (fehler)
                statuszeile.melden(fehler, true)
        }
    }
    QQC2.Action {
        id: aktionFiltern
        text: qsTr("Filtern …")
        icon.source: "image://symbol/funnel"
        checkable: true
        checked: fenster.seite.filterOffen
        enabled: !fenster.seite.modell.suche || fenster.seite.liste.flach
        shortcut: "Ctrl+I"
        onTriggered: {
            fenster.seite.filterUmschalten()
            checked = Qt.binding(() => fenster.seite.filterOffen)
        }
    }
    QQC2.Action {
        id: aktionSuchen
        text: qsTr("Suchen …")
        icon.source: "image://symbol/search"
        enabled: !fenster.seite.modell.papierkorb
        onTriggered: fenster.suchen()
    }
    QQC2.Action {
        id: aktionAllesAuswaehlen
        text: qsTr("Alles auswählen")
        icon.source: "image://symbol/list-checks"
        onTriggered: fenster.seite.liste.allesAuswaehlen()
    }
    QQC2.Action {
        id: aktionMuster
        text: qsTr("Nach Muster auswählen …")
        icon.source: "image://symbol/list-checks"
        shortcut: "Ctrl+S"
        onTriggered: fenster.seite.liste.musterZeigen()
    }
    QQC2.Action {
        id: aktionAuswahlUmkehren
        text: qsTr("Auswahl umkehren")
        icon.source: "image://symbol/list-x"
        shortcut: "Ctrl+Shift+A"
        onTriggered: fenster.seite.liste.auswahlUmkehren()
    }
    QQC2.Action {
        id: aktionHinueberKopieren
        text: fenster.hinueberText(false)
        icon.source: "image://symbol/copy"
        enabled: fenster.hatAuswahl && fenster.seite.gegenueber !== ""
        onTriggered: fenster.hinueber(false)
    }
    QQC2.Action {
        id: aktionHinueberVerschieben
        text: fenster.hinueberText(true)
        icon.source: "image://symbol/scissors"
        // Aus einem Archiv oder einer Schublade lässt sich nur kopieren
        enabled: fenster.hatAuswahl && fenster.seite.gegenueber !== "" && fenster.seite.liste.schreibbar
        onTriggered: fenster.hinueber(true)
    }
    QQC2.Action {
        id: aktionTauschen
        text: qsTr("Bereiche tauschen")
        icon.source: "image://symbol/arrow-left-right"
        enabled: fenster.geteilt
        onTriggered: fenster.tauschen()
    }
    QQC2.Action {
        id: aktionAngleichen
        text: qsTr("Diesen Ordner auch im anderen Bereich öffnen")
        icon.source: "image://symbol/folder-open"
        enabled: fenster.geteilt
        onTriggered: fenster.angleichen()
    }
    QQC2.Action {
        id: aktionGroesser
        text: qsTr("Vergrößern")
        icon.source: "image://symbol/zoom-in"
        enabled: fenster.seite.liste.symbole
        onTriggered: fenster.seite.liste.zoomen(1)
    }
    QQC2.Action {
        id: aktionKleiner
        text: qsTr("Verkleinern")
        icon.source: "image://symbol/zoom-out"
        enabled: fenster.seite.liste.symbole
        onTriggered: fenster.seite.liste.zoomen(-1)
    }
    QQC2.Action {
        id: aktionNormalgross
        text: qsTr("Normale Größe")
        icon.source: "image://symbol/search"
        enabled: fenster.seite.liste.symbole
        shortcut: "Ctrl+0"
        onTriggered: fenster.seite.liste.zoomZuruecksetzen()
    }
    QQC2.Action {
        id: aktionEndungen
        text: qsTr("Dateiendungen anzeigen")
        icon.source: "image://symbol/file-type"
        checkable: true
        checked: fenster.einstellungen.endungen
        onTriggered: fenster.einstellungen.endungen = checked
    }
    QQC2.Action {
        id: aktionFotos
        text: qsTr("RAW und JPEG zusammenfassen")
        icon.source: "image://symbol/file-stack"
        checkable: true
        checked: fenster.einstellungen.fotosZusammen
        onTriggered: fenster.einstellungen.fotosZusammen = checked
    }
    QQC2.Action {
        id: aktionInfoleiste
        text: qsTr("Informationsleiste")
        icon.source: "image://symbol/panel-right"
        checkable: true
        checked: fenster.einstellungen.infoleiste
        shortcut: "F11"
        onTriggered: fenster.einstellungen.infoleiste = checked
    }
    QQC2.Action {
        id: aktionVorschauen
        text: qsTr("Vorschaubilder anzeigen")
        icon.source: "image://symbol/image"
        checkable: true
        checked: fenster.einstellungen.vorschauen
        onTriggered: fenster.einstellungen.vorschauen = checked
    }
    QQC2.Action {
        id: aktionMenueleiste
        text: qsTr("Menüleiste anzeigen")
        icon.source: "image://symbol/panel-top"
        checkable: true
        checked: fenster.einstellungen.menueleiste
        shortcut: "Ctrl+M"
        onTriggered: fenster.einstellungen.menueleiste = checked
    }
    QQC2.Action {
        id: aktionAnpassen
        text: qsTr("Werkzeugleiste anpassen …")
        icon.source: "image://symbol/settings-2"
        onTriggered: holen(anpassenLader).open()
    }
    QQC2.Action {
        id: aktionFavorit
        readonly property bool schonDa: {
            Favoriten.stand
            return JSON.parse(Favoriten.liste()).some(f => f.pfad === fenster.seite.modell.ordner)
        }
        text: qsTr("Zu den Favoriten")
        icon.source: "image://symbol/star"
        enabled: !fenster.seite.modell.papierkorb && !fenster.seite.modell.suche && !schonDa
        onTriggered: seitenleiste.zuFavoriten([fenster.seite.modell.ordner], "")
    }
    QQC2.Action {
        id: aktionNetz
        text: qsTr("Netzlaufwerk hinzufügen …")
        icon.source: "image://symbol/server"
        onTriggered: holen(netzLader).neu()
    }
    // Das Wechselmedium, auf dem der gezeigte Ordner liegt
    QQC2.Action {
        id: aktionAuswerfen
        readonly property var geraet: {
            Geraete.stand
            const o = fenster.seite.modell.ordner
            return JSON.parse(Geraete.liste()).find(g => g.wechselbar && g.ort && g.ort !== "/"
                                                         && (o === g.ort || o.startsWith(g.ort + "/"))) || null
        }
        text: geraet ? qsTr("„%1“ auswerfen").arg(seitenleiste.geraetName(geraet)) : qsTr("Auswerfen")
        icon.source: "image://symbol/eject"
        enabled: geraet !== null
        onTriggered: fenster.geraetAuswerfen(geraet)
    }
    QQC2.Action {
        id: aktionFensterSchliessen
        text: qsTr("Fenster schließen")
        icon.source: "image://symbol/x"
        onTriggered: fenster.close()
    }
    QQC2.Action {
        id: aktionNeuerTab
        text: qsTr("Neuer Tab")
        icon.source: "image://symbol/square-plus"
        onTriggered: fenster.neuerTab("", null, true)
    }
    QQC2.Action {
        id: aktionTabSchliessen
        text: qsTr("Tab schließen")
        icon.source: "image://symbol/x"
        enabled: anordnung.tabAnzahl > 1
        onTriggered: fenster.tabSchliessen(anordnung.aktiverTab)
    }
    QQC2.Action {
        id: aktionTabWieder
        text: qsTr("Geschlossenen Tab wieder öffnen")
        icon.source: "image://symbol/rotate-ccw"
        enabled: fenster.geschlossen.length > 0
        onTriggered: fenster.tabWiederOeffnen()
    }
    QQC2.Action {
        id: aktionTabAbtrennen
        text: qsTr("Tab in neues Fenster verschieben")
        icon.source: "image://symbol/app-window"
        enabled: anordnung.tabAnzahl > 1
        onTriggered: fenster.tabAbtrennen(anordnung.aktiverTab)
    }
    // Ausgewählte Ordner in neuen Tabs, im Hintergrund
    QQC2.Action {
        id: aktionInNeuemTab
        text: qsTr("In neuem Tab öffnen")
        icon.source: "image://symbol/square-plus"
        enabled: fenster.seite.liste.ordnerInAuswahl().length > 0
        onTriggered: { for (const p of fenster.seite.liste.ordnerInAuswahl()) fenster.neuerTab(p, null, false) }
    }
    QQC2.Action {
        id: aktionBeenden
        text: qsTr("Beenden")
        icon.source: "image://symbol/log-out"
        shortcut: StandardKey.Quit
        onTriggered: app.beenden()
    }
    QQC2.Action {
        id: aktionUeber
        text: qsTr("Über nexplorer")
        icon.source: "image://symbol/info"
        onTriggered: {
            ueberLader.active = true
            ueberLader.item.open()
        }
    }

    // Strg+F, wenn das Suchfeld nicht in der Werkzeugleiste steht: ein kleines Feld unter ihr
    function suchen() {
        if (werkzeugleiste.suchfeld && werkzeugleiste.suchfeld.visible)
            werkzeugleiste.suchfeld.fokus()
        else
            suchKlappe.open()
    }
    Shortcut {
        sequences: [StandardKey.Find]
        enabled: !werkzeugleiste.suchfeld
        onActivated: fenster.suchen()
    }
    QQC2.Popup {
        id: suchKlappe
        x: fenster.width - width - Kirigami.Units.largeSpacing
        y: Kirigami.Units.smallSpacing
        padding: Kirigami.Units.smallSpacing
        onOpened: klappenFeld.fokus()
        onClosed: fenster.seite.fokus()
        Suchfeld {
            id: klappenFeld
            fenster: fenster
            mitKuerzel: false
            Keys.onEscapePressed: suchKlappe.close()
        }
        Connections {
            target: fenster.seite.modell
            function onSucheChanged() {
                if (!fenster.seite.modell.suche)
                    suchKlappe.close()
            }
        }
    }

    // ---- Menüs, die in Menüleiste, Werkzeugleiste und Menü gleich sind (je Ort ein eigenes, weil ein Menü nur an
    // einer Stelle hängen kann)

    // Neu erstellen: Ordner und die Vorlagen des Systems
    component NeuMenue: Menue {
        id: neu
        title: qsTr("Neu erstellen")
        icon.source: "image://symbol/plus"
        enabled: fenster.schreibbar
        property var vorlagen: []
        onAboutToShow: vorlagen = JSON.parse(fenster.seite.modell.vorlagen())
        Menuepunkt {
            text: qsTr("Ordner …")
            icon.source: "image://symbol/folder-plus"
            kuerzel: "Strg+Umschalt+N"
            onTriggered: fenster.seite.liste.neuerOrdner()
        }
        Menuetrenner {}
        Instantiator {
            model: neu.vorlagen
            delegate: Menuepunkt {
                required property var modelData
                text: qsTr("%1 …").arg(modelData.name)
                icon.name: modelData.symbol
                onTriggered: fenster.seite.liste.neueDatei(modelData)
            }
            onObjectAdded: (i, o) => neu.insertItem(i + 2, o)
            onObjectRemoved: (i, o) => neu.removeItem(o)
        }
    }

    // Sortieren nach: die Spalten, absteigend, Ordner zuerst
    component SortierMenue: Menue {
        id: sortieren
        title: qsTr("Sortieren nach")
        icon.source: "image://symbol/arrow-up-down"
        Instantiator {
            model: [qsTr("Name"), qsTr("Größe"), qsTr("Datum"), qsTr("Art")]
            delegate: Menuepunkt {
                required property string modelData
                required property int index
                text: modelData
                checkable: true
                checked: fenster.seite.modell.spalte === index
                onTriggered: {
                    if (fenster.seite.modell.spalte !== index)
                        fenster.seite.modell.sortierenNach(index)
                    checked = Qt.binding(() => fenster.seite.modell.spalte === index)
                }
            }
            onObjectAdded: (i, o) => sortieren.insertItem(i, o)
            onObjectRemoved: (i, o) => sortieren.removeItem(o)
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("Absteigend")
            checkable: true
            checked: fenster.seite.modell.absteigend
            onTriggered: {
                fenster.seite.modell.sortierenNach(fenster.seite.modell.spalte)
                checked = Qt.binding(() => fenster.seite.modell.absteigend)
            }
        }
        Menuepunkt {
            text: qsTr("Ordner zuerst")
            checkable: true
            checked: fenster.einstellungen.ordnerZuerst
            onTriggered: fenster.einstellungen.ordnerZuerst = checked
        }
    }

    // Gruppieren wie in Dolphin und im Finder; gemerkt wie die Ansicht des Ordners. Im Baum und in den Spalten nicht.
    component GruppierMenue: Menue {
        id: gruppieren
        title: qsTr("Gruppieren nach")
        icon.source: "image://symbol/group"
        enabled: !fenster.seite.liste.spaltenZeigen && !fenster.seite.liste.baumAn
        readonly property var arten: [
            ["name", qsTr("Name")], ["art", qsTr("Art")], ["groesse", qsTr("Größe")], ["geaendert", qsTr("Geändert")],
            ["erstellt", qsTr("Erstellt")], ["zugriff", qsTr("Zuletzt geöffnet")], ["bewertung", qsTr("Bewertung")],
            ["schlagworte", qsTr("Schlagworte")], ["kommentar", qsTr("Kommentar")]
        ]
        function waehlen(punkt, schluessel) {
            fenster.seite.liste.gruppeNach = schluessel
            punkt.checked = Qt.binding(() => fenster.seite.liste.gruppeNach === schluessel)
        }
        Menuepunkt {
            id: keineGruppen
            text: qsTr("Nicht gruppieren")
            checkable: true
            checked: fenster.seite.liste.gruppeNach === ""
            onTriggered: gruppieren.waehlen(keineGruppen, "")
        }
        Menuepunkt {
            id: wieSortiert
            text: qsTr("Wie sortiert")
            checkable: true
            checked: fenster.seite.liste.gruppeNach === "sortierung"
            onTriggered: gruppieren.waehlen(wieSortiert, "sortierung")
        }
        Menuetrenner {}
        Instantiator {
            model: gruppieren.arten
            delegate: Menuepunkt {
                id: art
                required property var modelData
                text: modelData[1]
                checkable: true
                checked: fenster.seite.liste.gruppeNach === modelData[0]
                onTriggered: gruppieren.waehlen(art, modelData[0])
            }
            onObjectAdded: (i, o) => gruppieren.insertItem(i + 3, o)
            onObjectRemoved: (i, o) => gruppieren.removeItem(o)
        }
    }

    // Skalierung wie in Dolphin: eine Zeile mit kleiner, übliche Größe, größer; die Knöpfe lassen das Menü offen
    component SkalierungsZeile: QQC2.MenuItem {
        id: skalierung
        implicitHeight: Math.round(Kirigami.Units.gridUnit * 1.8)
        leftPadding: Kirigami.Units.smallSpacing * 3
        rightPadding: Kirigami.Units.smallSpacing * 2
        hoverEnabled: false
        background: Item {}
        indicator: Item {}
        arrow: Item {}
        // In der Flucht der Menüpunkte (Menuepunkt.qml): Hakenspalte, Symbol, Text
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing * 2
            Item {
                visible: skalierung.menu && skalierung.menu.mitHaken === true
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
            }
            Symbol {
                source: "image://symbol/zoom-in"
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Kirigami.Units.iconSizes.small
            }
            QQC2.Label {
                text: qsTr("Skalierung")
                Layout.fillWidth: true
            }
            Symbolknopf {
                icon.source: "image://symbol/minus"
                beschriftung: qsTr("Kleiner")
                kuerzel: "Strg+-"
                focusPolicy: Qt.NoFocus
                onClicked: aktionKleiner.trigger()
            }
            Symbolknopf {
                icon.source: "image://symbol/rotate-ccw"
                beschriftung: qsTr("Übliche Größe")
                kuerzel: "Strg+0"
                focusPolicy: Qt.NoFocus
                onClicked: aktionNormalgross.trigger()
            }
            Symbolknopf {
                icon.source: "image://symbol/plus"
                beschriftung: qsTr("Größer")
                kuerzel: "Strg++"
                focusPolicy: Qt.NoFocus
                onClicked: aktionGroesser.trigger()
            }
        }
    }

    // Schlagworte der Auswahl: Haken, wenn alle es tragen; klicken nimmt es allen oder gibt es allen
    component SchlagwortMenue: Menue {
        id: marken
        title: qsTr("Schlagworte")
        icon.source: "image://symbol/tag"
        enabled: fenster.hatAuswahl && !fenster.seite.modell.netz && fenster.schreibbar
        property var zahl: ({})
        property int anzahl: 0
        onAboutToShow: {
            const liste = fenster.seite.liste.auswahlListe()
            anzahl = liste.length
            zahl = JSON.parse(fenster.seite.modell.schlagworteVon(liste))
        }
        Instantiator {
            model: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()) }
            delegate: Menuepunkt {
                required property var modelData
                text: modelData.name
                icon.source: "image://symbol/" + (modelData.symbol || "tag") + "/" + modelData.farbe.slice(1)
                checkable: true
                checked: marken.anzahl > 0 && (marken.zahl[modelData.name] || 0) === marken.anzahl
                onTriggered: fenster.seite.modell.schlagwort(fenster.seite.liste.auswahlListe(), modelData.name, checked)
            }
            onObjectAdded: (i, o) => marken.insertItem(i, o)
            onObjectRemoved: (i, o) => marken.removeItem(o)
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("Neues Schlagwort …")
            icon.source: "image://symbol/plus"
            onTriggered: fenster.seite.liste.schlagwortNeu()
        }
    }

    component ArbeitsbereichMenue: Menue {
        id: bereichMenue
        title: qsTr("Arbeitsbereiche")
        icon.source: "image://symbol/layout-panel-left"
        Instantiator {
            model: fenster.arbeitsbereiche
            delegate: Menuepunkt {
                required property var modelData
                text: modelData.name
                icon.source: "image://symbol/layout-panel-left"
                onTriggered: fenster.arbeitsbereichOeffnen(modelData.name)
            }
            onObjectAdded: (i, o) => bereichMenue.insertItem(i, o)
            onObjectRemoved: (i, o) => bereichMenue.removeItem(o)
        }
        Menuetrenner {}
        Menuepunkt { action: aktionBereichSichern }
        Menuepunkt { action: aktionBereicheVerwalten }
        Menuepunkt { action: aktionBereichZurueck }
    }

    // Die Menüs der Werkzeugleiste (aufgeklappt unter ihrem Knopf)
    NeuMenue { id: neuOben }
    SortierMenue { id: sortierenOben }
    SchlagwortMenue { id: markenOben }

    // Alles, was in die Werkzeugleiste kann, in der Reihenfolge der Auswahl beim Anpassen
    function werkzeugKatalog() {
        const k = (kennung, aktion, symbol, gruppe, mehr) => Object.assign(
            { kennung: kennung, text: aktion.text.replace(/ ?…$/, ""), symbol: symbol, art: "knopf", aktion: aktion,
              gruppe: gruppe }, mehr || {})
        const ansicht = (aktion, symbol, kuerzel) => ({ text: aktion.text, symbol: symbol, aktion: aktion, kuerzel: kuerzel })
        const menue = (kennung, text, symbol, gruppe, objekt, geht) => ({
            kennung: kennung, text: text, symbol: symbol, art: "menue", gruppe: gruppe, geht: geht,
            zeigen: knopf => objekt.popup(knopf, 0, knopf.height) })
        return [
            k("seitenleiste", aktionSeitenleiste, "panel-left", "Gehen", {
                ohneHaken: true, kuerzel: "F9",
                beschriftung: () => fenster.leisteZeigen ? qsTr("Seitenleiste ausblenden")
                                                         : qsTr("Seitenleiste einblenden") }),
            k("infoleiste", aktionInfoleiste, "panel-right", "Ansicht", {
                ohneHaken: true, kuerzel: "F11",
                beschriftung: () => fenster.einstellungen.infoleiste ? qsTr("Informationsleiste ausblenden")
                                                                     : qsTr("Informationsleiste einblenden") }),
            { kennung: "zurueckvor", text: qsTr("Zurück und Vor"), symbol: "chevron-left", art: "zurueckvor",
              gruppe: "Gehen",
              teile: [ansicht(aktionZurueck, "chevron-left", "Alt+Links"), ansicht(aktionVor, "chevron-right", "Alt+Rechts")] },
            k("hoch", aktionHoch, "arrow-up", "Gehen", { kuerzel: "Alt+Hoch", text: qsTr("Nach oben") }),
            k("startordner", aktionStartseite, "house", "Gehen", { kuerzel: "Alt+Pos1" }),
            { kennung: "pfad", text: qsTr("Pfad"), symbol: "text-cursor-input", art: "pfad", gruppe: "Gehen" },
            k("pfadKopieren", aktionPfadKopieren, "copy", "Gehen"),
            k("neuLaden", aktionNeuLaden, "rotate-cw", "Gehen", { kuerzel: "F5" }),
            k("favorit", aktionFavorit, "star", "Gehen"),

            { kennung: "ansicht", text: qsTr("Ansicht"), symbol: "layout-grid", art: "ansicht", gruppe: "Ansicht",
              teile: [ansicht(aktionSymbole, "layout-grid", "Strg+1"), ansicht(aktionDetails, "rows-3", "Strg+2"),
                      ansicht(aktionBaum, "list-tree", "Strg+4"), ansicht(aktionSpalten, "columns-3", "Strg+5")] },
            menue("sortieren", qsTr("Sortieren"), "arrow-up-down", "Ansicht", sortierenOben),
            k("flach", aktionFlach, "layers", "Ansicht", { kuerzel: "Strg+6", text: qsTr("Alle Unterordner") }),
            k("teilen", aktionTeilen, "columns-2", "Ansicht", { kuerzel: "F3" }),
            k("tauschen", aktionTauschen, "arrow-left-right", "Ansicht", { kuerzel: "Strg+U" }),
            k("versteckte", aktionVersteckte, "eye", "Ansicht",
                { kuerzel: "Strg+H", text: qsTr("Versteckte Dateien") }),
            k("endungen", aktionEndungen, "file-type", "Ansicht", { text: qsTr("Dateiendungen") }),
            k("fotos", aktionFotos, "file-stack", "Ansicht"),
            k("vorschauen", aktionVorschauen, "image", "Ansicht", { text: qsTr("Vorschaubilder") }),
            k("filtern", aktionFiltern, "funnel", "Ansicht", { kuerzel: "Strg+I", text: qsTr("Filtern") }),

            menue("neu", qsTr("Neu erstellen"), "plus", "Bearbeiten", neuOben, () => fenster.schreibbar),
            k("neuerOrdner", aktionNeuerOrdner, "folder-plus", "Bearbeiten", { kuerzel: "Strg+Umschalt+N" }),
            k("intelligent", aktionIntelligent, "folder-search", "Datei",
                { kuerzel: "Strg+Alt+N", text: qsTr("Intelligenter Ordner") }),
            k("neueDatei", aktionNeueDatei, "file-plus", "Bearbeiten"),
            k("ausschneiden", aktionAusschneiden, "scissors", "Bearbeiten", { kuerzel: "Strg+X" }),
            k("kopieren", aktionKopieren, "copy", "Bearbeiten", { kuerzel: "Strg+C" }),
            k("einfuegen", aktionEinfuegen, "clipboard-paste", "Bearbeiten", { kuerzel: "Strg+V" }),
            k("kopierenNach", aktionKopierenNach, "folder-output", "Bearbeiten",
                { kuerzel: "Strg+Umschalt+C", text: qsTr("Kopieren nach") }),
            k("verschiebenNach", aktionVerschiebenNach, "folder-symlink", "Bearbeiten",
                { kuerzel: "Strg+Umschalt+X", text: qsTr("Verschieben nach") }),
            k("umbenennen", aktionUmbenennen, "pencil", "Bearbeiten", { kuerzel: "F2" }),
            k("duplizieren", aktionDuplizieren, "copy-plus", "Bearbeiten", { kuerzel: "Strg+D" }),
            k("inNeuenOrdner", aktionInNeuenOrdner, "folder-input", "Bearbeiten",
                { kuerzel: "Strg+Alt+M", text: qsTr("In neuen Ordner") }),
            k("packen", aktionPacken, "package", "Datei", { kuerzel: "Strg+Umschalt+K" }),
            k("zip", aktionZip, "file-archive", "Datei", { kuerzel: "Strg+Alt+K" }),
            k("entpacken", aktionEntpacken, "package-open", "Datei", { kuerzel: "Strg+Alt+E" }),
            k("papierkorb", aktionWegwerfen, "trash-2", "Bearbeiten",
                { kuerzel: "Entf", text: qsTr("In den Papierkorb") }),
            k("loeschen", aktionLoeschen, "circle-x", "Bearbeiten", { kuerzel: "Umschalt+Entf" }),
            k("korbLeeren", aktionKorbLeeren, "trash", "Bearbeiten"),
            k("rueckgaengig", aktionRueckgaengig, "undo-2", "Bearbeiten",
                { kuerzel: "Strg+Z", text: qsTr("Rückgängig") }),
            k("wiederholen", aktionWiederholen, "redo-2", "Bearbeiten",
                { kuerzel: "Strg+Umschalt+Z", text: qsTr("Wiederholen") }),
            k("verlauf", aktionVerlauf, "rotate-ccw-clock", "Bearbeiten",
                { kuerzel: "Strg+Alt+Z", text: qsTr("Verlauf") }),
            k("allesAuswaehlen", aktionAllesAuswaehlen, "list-checks", "Bearbeiten", { kuerzel: "Strg+A" }),

            menue("aktion", qsTr("Aktionen"), "circle-ellipsis", "Datei", null),
            menue("schlagworte", qsTr("Schlagworte"), "tag", "Datei", markenOben, () => markenOben.enabled),
            k("eigenschaften", aktionEigenschaften, "info", "Datei",
                { kuerzel: "Alt+Eingabe", text: qsTr("Eigenschaften") }),
            k("schnellansicht", aktionSchnellansicht, "scan-eye", "Datei", { kuerzel: "Leertaste" }),
            k("oeffnenMit", aktionOeffnenMit, "app-window", "Datei"),
            k("terminal", aktionTerminal, "square-terminal", "Datei",
                { kuerzel: "Umschalt+F4", text: qsTr("Terminal") }),
            k("vergleichen", aktionVergleichen, "git-compare", "Datei",
                { kuerzel: "Strg+Alt+V", text: qsTr("Vergleichen") }),
            k("statistik", aktionStatistik, "chart-pie", "Datei", { kuerzel: "Strg+Alt+S", text: qsTr("Statistik") }),
            k("aufraeumen", aktionAufraeumen, "brush-cleaning", "Datei",
                { kuerzel: "Strg+Alt+A", text: qsTr("Aufräumen") }),
            k("auswerfen", aktionAuswerfen, "eject", "Datei", { text: qsTr("Auswerfen") }),
            k("netzlaufwerk", aktionNetz, "server", "Datei"),
            k("neuesFenster", aktionNeuesFenster, "app-window", "Datei", { kuerzel: "Strg+N" }),
            k("neuerTab", aktionNeuerTab, "square-plus", "Datei", { kuerzel: "Strg+T" }),
            k("befehle", aktionPalette, "command", "Datei", { kuerzel: "Strg+Umschalt+P", text: qsTr("Befehle") }),
            k("einstellungen", aktionEinstellungen, "settings", "Datei", { text: qsTr("Einstellungen") }),

            { kennung: "suche", text: qsTr("Suche"), symbol: "search", art: "suche", gruppe: "Platz" },
            { kennung: "abstand", text: qsTr("Abstand"), symbol: "space", art: "abstand", gruppe: "Platz",
              mehrfach: true },
            { kennung: "dehnbar", text: qsTr("Dehnbarer Abstand"), symbol: "move-horizontal", art: "dehnbar",
              gruppe: "Platz", mehrfach: true }
        ].map(e => e.kennung === "aktion"
              ? Object.assign(e, { zeigen: knopf => fenster.seite.liste.menueZeigen(knopf) }) : e)
    }

    Loader {
        id: anpassenLader
        active: false
        anchors.fill: parent
        sourceComponent: Component {
            Werkzeugleistendialog {
                transientParent: fenster
                einstellungen: fenster.einstellungen
                katalog: werkzeugleiste.katalog
                standard: werkzeugleiste.standard
                onClosed: fenster.seite.fokus()
            }
        }
    }

    // Erst beim ersten Öffnen gebaut
    Loader {
        id: ueberLader
        active: false
        sourceComponent: Component {
            Ueberfenster {
                transientParent: fenster
                onClosed: fenster.seite.fokus()
            }
        }
    }

    // ---- Das Menü: als Knopf rechts in der Werkzeugleiste, solange die Menüleiste aus ist
    readonly property Menue hauptmenue: menue
    Menue {
        id: menue
        NeuMenue {}
        Menuepunkt { action: aktionNeuesFenster; kuerzel: "Strg+N" }
        Menuepunkt { action: aktionNeuerTab; kuerzel: "Strg+T" }
        Menuetrenner {}
        Menuepunkt { action: aktionRueckgaengig; kuerzel: "Strg+Z" }
        Menuepunkt { action: aktionWiederholen; kuerzel: "Strg+Umschalt+Z" }
        Menuetrenner {}
        Menuepunkt { action: aktionSymbole; kuerzel: "Strg+1" }
        Menuepunkt { action: aktionDetails; kuerzel: "Strg+2" }
        Menuepunkt { action: aktionBaum; kuerzel: "Strg+4" }
        Menuepunkt { action: aktionSpalten; kuerzel: "Strg+5" }
        Menuepunkt { action: aktionFlach; kuerzel: "Strg+6" }
        SortierMenue {}
        GruppierMenue {}
        Menuepunkt { action: aktionFuerAlle }
        Menuepunkt {
            action: aktionUeblich
            visible: aktionUeblich.enabled
        }
        Menuetrenner {}
        Menuepunkt { action: aktionTeilen; kuerzel: "F3" }
        Menuepunkt { action: aktionSeitenleiste; kuerzel: "F9" }
        Menuepunkt { action: aktionInfoleiste; kuerzel: "F11" }
        Menuepunkt { action: aktionVersteckte; kuerzel: "Strg+H" }
        Menuepunkt { action: aktionEndungen }
        Menuepunkt { action: aktionFotos }
        Menuepunkt { action: aktionFiltern; kuerzel: "Strg+I" }
        Menuetrenner {}
        Menuepunkt { action: aktionKorbLeeren }
        Menuepunkt { action: aktionTerminal; kuerzel: "Umschalt+F4" }
        Menuepunkt { action: aktionSpringen; kuerzel: "Strg+G" }
        Menuepunkt { action: aktionPalette; kuerzel: "Strg+Umschalt+P" }
        ArbeitsbereichMenue {}
        Menuetrenner {}
        Menuepunkt { action: aktionMenueleiste; kuerzel: "Strg+M" }
        Menuepunkt { action: aktionAnpassen }
        Menuepunkt { action: aktionEinstellungen; kuerzel: "Strg+Umschalt+," }
        Menuepunkt { action: aktionUeber }
    }

    // Alt kurz allein antippen: das erste Menü der Leiste, oder das Menü der Werkzeugleiste. Danach geht es mit den
    // Pfeiltasten weiter. (F10 ist hier wie in Dolphin „Neuer Ordner“.)
    function menueOeffnen() {
        if (menueleiste.visible)
            menueleiste.itemAt(0).triggered()
        else
            werkzeugleiste.menueZeigen()
    }

    // ---- Die Menüleiste wie in Dolphin (Strg+M blendet sie aus und ein); Alt mit dem unterstrichenen Buchstaben öffnet
    menuBar: Rectangle {
        id: kopfzeile
        visible: fenster.einstellungen.menueleiste
        implicitHeight: visible ? Math.max(menueleiste.implicitHeight, kopfknoepfe.implicitHeight) + Kirigami.Units.smallSpacing * 2 : 0
        implicitWidth: 0
        // Dieselbe Fläche wie die Werkzeugleiste darunter
        Kirigami.Theme.colorSet: Kirigami.Theme.Header
        Kirigami.Theme.inherit: false
        color: Kirigami.Theme.backgroundColor

        Fensterzug {
            anchors.fill: parent
            fenster: fenster
            onRechtsklick: fenstermenue.popup()
        }
        Image {
            id: kopfsymbol
            anchors { left: parent.left; leftMargin: Kirigami.Units.largeSpacing; verticalCenter: parent.verticalCenter }
            source: "qrc:/symbole/zeichen.svg"
            width: Kirigami.Units.iconSizes.smallMedium
            height: width
            sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        }
        Fensterknoepfe {
            id: kopfknoepfe
            anchors { right: parent.right; rightMargin: Kirigami.Units.smallSpacing * 2; verticalCenter: parent.verticalCenter }
            fenster: fenster
        }

        QQC2.MenuBar {
            id: menueleiste
            anchors { left: kopfsymbol.right; leftMargin: Kirigami.Units.smallSpacing; verticalCenter: parent.verticalCenter }
            // Im schmalen Fenster gehen die Fensterknöpfe vor
            width: Math.min(implicitWidth, kopfknoepfe.x - x)
            clip: true
            background: null

            // Mit ‹ › ins Menü daneben: Das vorige gibt beim Ausblenden den Fokus an die Liste zurück, und das offene hörte
            // nicht mehr auf Pfeiltasten und Esc
            Component.onCompleted: {
                for (let i = 0; i < count; i++)
                    menuAt(i).closed.connect(() => {
                        for (let k = 0; k < count; k++)
                            if (menuAt(k).visible)
                                menuAt(k).forceActiveFocus()
                    })
            }

            Menue {
                title: qsTr("&Datei")
                NeuMenue {}
                Menuepunkt { action: aktionNeuesFenster; kuerzel: "Strg+N" }
                Menuepunkt { action: aktionNeuerTab; kuerzel: "Strg+T" }
                Menuepunkt { action: aktionInNeuemTab; visible: enabled }
                Menuetrenner {}
                Menuepunkt { action: aktionIntelligent; kuerzel: "Strg+Alt+N" }
                Menuepunkt { action: aktionFavorit }
                Menuetrenner {}
                Menuepunkt { action: aktionUmbenennen; kuerzel: "F2" }
                Menuepunkt { action: aktionDuplizieren; kuerzel: "Strg+D" }
                Menuepunkt { action: aktionInNeuenOrdner; kuerzel: "Strg+Alt+M" }
                Menuepunkt { action: aktionZip; kuerzel: "Strg+Alt+K" }
                Menuepunkt { action: aktionPacken; kuerzel: "Strg+Umschalt+K" }
                Menuepunkt { action: aktionEntpacken; kuerzel: "Strg+Alt+E"; visible: enabled }
                Menuepunkt { action: aktionEntpackenHinueber; visible: enabled }
                Menuepunkt { action: aktionWegwerfen; kuerzel: "Entf" }
                Menuepunkt { action: aktionLoeschen; kuerzel: "Umschalt+Entf" }
                Menuepunkt { action: aktionKorbLeeren }
                Menuetrenner {}
                SchlagwortMenue {}
                Menuepunkt { action: aktionOeffnenMit }
                Menuepunkt { action: aktionEigenschaften; kuerzel: "Alt+Eingabe" }
                Menuetrenner {}
                Menuepunkt { action: aktionAuswerfen; visible: aktionAuswerfen.enabled }
                Menuepunkt { action: aktionTabWieder; kuerzel: "Strg+Umschalt+T" }
                Menuepunkt { action: aktionTabAbtrennen; visible: enabled }
                Menuepunkt { action: aktionTabSchliessen; kuerzel: "Strg+W"; visible: enabled }
                Menuepunkt { action: aktionFensterSchliessen; kuerzel: anordnung.tabAnzahl > 1 ? "Strg+Umschalt+W" : "Strg+W" }
                Menuepunkt { action: aktionBeenden; kuerzel: "Strg+Q" }
            }
            Menue {
                title: qsTr("&Bearbeiten")
                Menuepunkt { action: aktionRueckgaengig; kuerzel: "Strg+Z" }
                Menuepunkt { action: aktionWiederholen; kuerzel: "Strg+Umschalt+Z" }
                Menuepunkt { action: aktionVerlauf; kuerzel: "Strg+Alt+Z" }
                Menuetrenner {}
                Menuepunkt { action: aktionAusschneiden; kuerzel: "Strg+X" }
                Menuepunkt { action: aktionKopieren; kuerzel: "Strg+C" }
                Menuepunkt { action: aktionAdresseKopieren; kuerzel: "Strg+Alt+C" }
                Menuepunkt { action: aktionEinfuegen; kuerzel: "Strg+V" }
                Menuepunkt { action: aktionKopierenNach; kuerzel: "Strg+Umschalt+C" }
                Menuepunkt { action: aktionVerschiebenNach; kuerzel: "Strg+Umschalt+X" }
                Menuetrenner {}
                Menuepunkt { action: aktionFiltern; kuerzel: "Strg+I" }
                Menuepunkt { action: aktionSuchen; kuerzel: "Strg+F" }
                Menuetrenner {}
                Menuepunkt { action: aktionAllesAuswaehlen; kuerzel: "Strg+A" }
                Menuepunkt { action: aktionMuster; kuerzel: "Strg+S" }
                Menuepunkt { action: aktionAuswahlUmkehren; kuerzel: "Strg+Umschalt+A" }
                Menuetrenner {
                    visible: fenster.geteilt
                    height: visible ? implicitHeight : 0
                }
                Menuepunkt { action: aktionHinueberKopieren; kuerzel: "Umschalt+F5"; visible: fenster.geteilt }
                Menuepunkt { action: aktionHinueberVerschieben; kuerzel: "Umschalt+F6"; visible: fenster.geteilt }
            }
            Menue {
                title: qsTr("&Ansicht")
                Menuepunkt { action: aktionNeuLaden; kuerzel: "F5" }
                Menuetrenner {}
                Menuepunkt { action: aktionSymbole; kuerzel: "Strg+1" }
                Menuepunkt { action: aktionDetails; kuerzel: "Strg+2" }
                Menuepunkt { action: aktionBaum; kuerzel: "Strg+4" }
                Menuepunkt { action: aktionSpalten; kuerzel: "Strg+5" }
                Menuepunkt { action: aktionFlach; kuerzel: "Strg+6" }
                SortierMenue {}
                GruppierMenue {}
                Menuetrenner {}
                SkalierungsZeile {}
                Menuetrenner {}
                Menuepunkt { action: aktionVorschauen }
                Menuepunkt { action: aktionVersteckte; kuerzel: "Strg+H" }
                Menuepunkt { action: aktionEndungen }
                Menuepunkt { action: aktionFotos }
                Menuetrenner {}
                Menuepunkt { action: aktionFuerAlle }
                Menuepunkt { action: aktionUeblich; visible: aktionUeblich.enabled }
                Menuetrenner {}
                Menuepunkt { action: aktionTeilen; kuerzel: "F3" }
                Menuepunkt { action: aktionTauschen; kuerzel: "Strg+U"; visible: fenster.geteilt }
                Menuepunkt { action: aktionAngleichen; kuerzel: "Strg+Umschalt+O"; visible: fenster.geteilt }
                Menuepunkt { action: aktionGemeinsam; visible: fenster.geteilt }
                Menuetrenner {}
                Menuepunkt { action: aktionSeitenleiste; kuerzel: "F9" }
                Menuepunkt { action: aktionInfoleiste; kuerzel: "F11" }
                Menuepunkt { action: aktionMenueleiste; kuerzel: "Strg+M" }
                Menuepunkt { action: aktionAnpassen }
            }
            Menue {
                id: geheZu
                title: qsTr("&Gehe zu")
                property var favoriten: []
                onAboutToShow: favoriten = JSON.parse(Favoriten.liste())
                Menuepunkt { action: aktionHoch; kuerzel: "Alt+Hoch" }
                Menuepunkt { action: aktionZurueck; kuerzel: "Alt+Links" }
                Menuepunkt { action: aktionVor; kuerzel: "Alt+Rechts" }
                Menuepunkt { action: aktionStartseite; kuerzel: "Alt+Pos1" }
                Menuepunkt {
                    text: qsTr("Netzwerk")
                    icon.source: "image://symbol/network"
                    onTriggered: fenster.seite.netzwerkZeigen()
                }
                Menuepunkt {
                    text: qsTr("Ort eingeben …")
                    icon.source: "image://symbol/text-cursor-input"
                    kuerzel: "Strg+L"
                    onTriggered: fenster.pfadBearbeiten()
                }
                Menuepunkt { action: aktionSpringen; kuerzel: "Strg+G" }
                Menuepunkt { action: aktionNetzkorb; visible: aktionNetzkorb.enabled }
                Menuetrenner {}
                ArbeitsbereichMenue {}
                Menue {
                    id: favoritenMenue
                    title: qsTr("Favoriten")
                    icon.source: "image://symbol/star"
                    Instantiator {
                        model: geheZu.favoriten
                        delegate: Menuepunkt {
                            required property var modelData
                            text: modelData.name
                            icon.source: "image://symbol/" + modelData.symbol + (modelData.farbe ? "/" + modelData.farbe.slice(1) : "")
                            onTriggered: {
                                fenster.seite.modell.oeffnen(modelData.pfad)
                                fenster.seite.fokus()
                            }
                        }
                        onObjectAdded: (i, o) => favoritenMenue.insertItem(i, o)
                        onObjectRemoved: (i, o) => favoritenMenue.removeItem(o)
                    }
                }
                Menuepunkt {
                    text: qsTr("Zuletzt geöffnete Dateien")
                    icon.source: "image://symbol/file-clock"
                    onTriggered: seitenleiste.zuletztZeigen("zuletzt:dateien")
                }
                Menuepunkt {
                    text: qsTr("Zuletzt besuchte Orte")
                    icon.source: "image://symbol/folder-clock"
                    onTriggered: seitenleiste.zuletztZeigen("zuletzt:orte")
                }
                Menuepunkt {
                    text: qsTr("Papierkorb")
                    icon.source: "image://symbol/trash-2"
                    onTriggered: {
                        fenster.seite.modell.oeffnen("trash:/")
                        fenster.seite.fokus()
                    }
                }
            }
            Menue {
                title: qsTr("E&xtras")
                Menuepunkt { action: aktionVergleichen; kuerzel: "Strg+Alt+V" }
                Menuepunkt { action: aktionAbgleichen }
                Menuepunkt { action: aktionPdf }
                Menuepunkt { action: aktionFassungen }
                Menuepunkt { action: aktionStatistik; kuerzel: "Strg+Alt+S" }
                Menuepunkt { action: aktionAufraeumen; kuerzel: "Strg+Alt+A" }
                Menuepunkt { action: aktionTerminal; kuerzel: "Umschalt+F4" }
                Menuepunkt { action: aktionSchnellansicht; kuerzel: "Leertaste" }
                Menuepunkt { action: aktionPfadKopieren }
                Menuepunkt {
                    text: qsTr("Als intelligenten Ordner sichern …")
                    icon.source: "image://symbol/folder-search"
                    enabled: fenster.seite.modell.suche !== "" && !fenster.seite.liste.zuletzt && !fenster.seite.liste.flach
                    onTriggered: fenster.sucheSpeichern()
                }
                Menuetrenner {}
                Menuepunkt { action: aktionNetz }
                Menuepunkt { action: aktionAuswerfen }
            }
            Menue {
                title: qsTr("&Einstellungen")
                Menuepunkt { action: aktionMenueleiste; kuerzel: "Strg+M" }
                Menuepunkt { action: aktionAnpassen }
                Menuepunkt { action: aktionSeitenleiste; kuerzel: "F9" }
                Menuepunkt { action: aktionInfoleiste; kuerzel: "F11" }
                Menuetrenner {}
                // Wie in Dolphin: ein Farbschema nur für nexplorer, ab Werk wie das System
                Menue {
                    id: farbschemaMenue
                    title: qsTr("Farbschema")
                    icon.source: "image://symbol/palette"
                    property var stand: ({ liste: [], aktiv: "" })
                    onAboutToShow: stand = JSON.parse(Darstellung.farbschemata())
                    Component.onCompleted: stand = JSON.parse(Darstellung.farbschemata())
                    enabled: stand.liste.length > 0
                    Instantiator {
                        model: farbschemaMenue.stand.liste
                        delegate: Menuepunkt {
                            required property var modelData
                            required property int index
                            // Die erste Zeile folgt dem System; KDE nennt sie „Standard“
                            text: modelData.id === "" ? qsTr("Wie das System") : modelData.name
                            checkable: true
                            checked: farbschemaMenue.stand.aktiv === modelData.id
                            onTriggered: {
                                Darstellung.farbschemaSetzen(modelData.id)
                                farbschemaMenue.stand = JSON.parse(Darstellung.farbschemata())
                            }
                        }
                        onObjectAdded: (i, o) => farbschemaMenue.insertItem(i, o)
                        onObjectRemoved: (i, o) => farbschemaMenue.removeItem(o)
                    }
                }
                Menuetrenner {}
                Menuepunkt {
                    action: aktionEinstellungen
                    text: qsTr("nexplorer einrichten …")
                    kuerzel: "Strg+Umschalt+,"
                }
            }
            Menue {
                title: qsTr("&Hilfe")
                Menuepunkt {
                    action: aktionPalette
                    text: qsTr("Befehl suchen …")
                    kuerzel: "Strg+Umschalt+P"
                }
                Menuetrenner {}
                Menuepunkt { action: aktionUeber }
            }
        }
    }

    // ⚠️ Jede Taste nur einmal: Eine Taste aus StandardKey bringt je nach Desktop mehrere mit (unter KDE ist Refresh auch
    // F5, AddTab auch Strg+Umschalt+N, das hier „Neuer Ordner“ ist). Was doppelt angemeldet ist, löst Qt gar nicht aus.
    // Darum stehen die Tasten unten beim Namen.

    // Strg+Alt+Pfeil: in den Nachbarbereich; mit Umschalt den aktiven Tab dorthin (oder den Bereich dort teilen)
    Instantiator {
        model: fenster.richtungen
        delegate: Shortcut {
            required property var modelData
            sequences: ["Ctrl+Alt+" + modelData.key]
            enabled: anordnung.anzahl > 1
            onActivated: fenster.bereichRichtung(modelData.seite)
        }
    }
    Instantiator {
        model: fenster.richtungen
        delegate: Shortcut {
            required property var modelData
            sequences: ["Ctrl+Alt+Shift+" + modelData.key]
            onActivated: fenster.andockenRichtung(modelData.seite)
        }
    }
    Shortcut {
        sequences: ["Ctrl+U"]
        enabled: fenster.geteilt
        onActivated: fenster.tauschen()
    }
    Shortcut {
        sequences: ["Ctrl+Shift+O"]
        enabled: fenster.geteilt
        onActivated: fenster.angleichen()
    }
    Shortcut {
        sequences: ["Backspace"]
        onActivated: fenster.seite.modell.zurueck()
    }
    Shortcut {
        sequences: ["F5"]
        onActivated: fenster.seite.modell.neuLaden()
    }
    Shortcut {
        sequences: ["Ctrl+L", "F6"]
        onActivated: fenster.pfadBearbeiten()
    }
    Shortcut {
        // Wie in Dolphin und im Finder: Strg+W schließt den Tab, der letzte das Fenster
        sequences: ["Ctrl+W"]
        onActivated: fenster.tabSchliessen(anordnung.aktiverTab)
    }
    Shortcut {
        sequences: ["Ctrl+Shift+W"]
        onActivated: fenster.close()
    }
    Shortcut {
        sequences: ["Ctrl+T"]
        onActivated: aktionNeuerTab.trigger()
    }
    Shortcut {
        sequences: ["Ctrl+Shift+T"]
        onActivated: fenster.tabWiederOeffnen()
    }
    Shortcut {
        sequences: ["Ctrl+Tab", "Ctrl+PgDown", "Ctrl+]"]
        enabled: anordnung.tabsVon(anordnung.aktiv).length > 1
        onActivated: fenster.reiterWeiter(1)
    }
    Shortcut {
        sequences: ["Ctrl+Shift+Tab", "Ctrl+Shift+Backtab", "Ctrl+PgUp", "Ctrl+["]
        enabled: anordnung.tabsVon(anordnung.aktiv).length > 1
        onActivated: fenster.reiterWeiter(-1)
    }
    // Alt+1 bis Alt+9: der Tab an dieser Stelle im aktiven Bereich (Alt+9 der letzte)
    Instantiator {
        model: 9
        delegate: Shortcut {
            required property int index
            sequences: ["Alt+" + (index + 1)]
            enabled: anordnung.tabsVon(anordnung.aktiv).length > 1
            onActivated: fenster.reiterNummer(index === 8 ? anordnung.tabsVon(anordnung.aktiv).length - 1 : index)
        }
    }

    Shortcut {
        // Neben Strg+Umschalt+, (aktionEinstellungen, wie in Dolphin) die Taste vieler anderer Programme
        sequences: ["Ctrl+,"]
        onActivated: aktionEinstellungen.trigger()
    }

    // Auswerfen ging nicht: wer hält das Gerät noch fest?
    Loader {
        id: apfelLader
        active: false
        sourceComponent: Component {
            Apfelfrage {}
        }
    }
    Loader {
        id: importLader
        active: false
        sourceComponent: Component {
            Importfenster {
                transientParent: fenster
                onGeholt: (geraet, ziel, auswerfen, heil, text) => {
                    statuszeile.melden(text, !heil)
                    if (auswerfen)
                        fenster.geraetAuswerfen(geraet)
                }
                onClosed: fenster.seite.fokus()
            }
        }
    }
    Loader {
        id: belegtLader
        active: false
        sourceComponent: Component {
            Belegtdialog {
                transientParent: fenster
                onNochmal: (g, auswerfen) => auswerfen ? fenster.geraetAuswerfen(g) : fenster.geraetAushaengen(g)
                onClosed: fenster.seite.fokus()
            }
        }
    }

    // Einstellungen: gelten sofort und für alle Fenster
    Loader {
        id: einstellungsLader
        active: false
        sourceComponent: Component {
            Einstellungsfenster {
                transientParent: fenster
                quelle: fenster
                onClosed: fenster.seite.fokus()
            }
        }
    }

    Ziehzeiger { griff: teilung; aktiv: teilung.resizing }

    QQC2.SplitView {
        id: teilung
        anchors.fill: parent

        // Alt ohne eine andere Taste dazwischen (menueOeffnen). ShortcutOverride kommt vor jedem Tastenkürzel, sieht
        // also auch Alt+1 oder Alt+Links.
        property real altSeit: 0
        Keys.onShortcutOverride: e => {
            altSeit = e.key === Qt.Key_Alt ? Date.now() : 0
            e.accepted = false
        }
        Keys.onReleased: e => {
            const kurz = e.key === Qt.Key_Alt && Date.now() - altSeit < 400
            altSeit = 0
            if (kurz && fenster.active)
                fenster.menueOeffnen()
        }

        // Orte: die Seitenleiste (Seitenleiste.qml). F9 blendet sie aus.
        Seitenleiste {
            id: seitenleiste
            fenster: fenster
            visible: fenster.leisteZeigen
            QQC2.SplitView.preferredWidth: Kirigami.Units.gridUnit * 12
            QQC2.SplitView.minimumWidth: Kirigami.Units.gridUnit * 7
        }

        // Die Bereiche mit ihren Tabs (Anordnung.qml), darin die Statuszeile unter dem aktiven Bereich (die
        // Seitenleiste reicht wie im Finder bis unten)
        Anordnung {
            id: anordnung
            QQC2.SplitView.fillWidth: true
            fenster: fenster
            statusHoehe: statuszeile.implicitHeight

            QQC2.ToolBar {
                id: statuszeile
                position: QQC2.ToolBar.Footer
                z: 3
                x: anordnung.statusFlaeche.x
                y: anordnung.statusFlaeche.y
                width: anordnung.statusFlaeche.w

                property string meldung: ""
                // Fehler seit dem letzten Schließen, neueste zuletzt: [{ zeit, text }]. Der letzte steht in der Zeile,
                // bis man ihn schließt; eine andere Meldung verdeckt ihn nur kurz.
                property var fehler: []
                readonly property string letzterFehler: fehler.length > 0 ? fehler[fehler.length - 1].text : ""

                function melden(text, istFehler) {
                    if (istFehler === true) {
                        meldungsUhr.stop()
                        meldung = ""
                        angebot = null
                        fehler = fehler.concat([{ zeit: new Date(), text: text }]).slice(-20)
                        return
                    }
                    meldung = text
                    // Lange Sätze brauchen länger
                    meldungsUhr.interval = Math.max(5000, text.length * 80)
                    meldungsUhr.restart()
                }
                // Was zum letzten Fehler hilft: { text, tun }; ein Knopf daneben
                property var angebot: null
                function anbieten(text, tun) {
                    angebot = { text: text, tun: tun }
                }
                function fehlerSchliessen() {
                    angebot = null
                    fehlerBlatt.close()
                    fehler = []
                }

                Timer {
                    id: meldungsUhr
                    onTriggered: statuszeile.meldung = ""
                }

                // Die Fehler im Ganzen, zum Lesen und Kopieren
                QQC2.Popup {
                    id: fehlerBlatt
                    y: -height - Kirigami.Units.smallSpacing
                    x: Kirigami.Units.smallSpacing
                    width: Math.min(statuszeile.width - 2 * x, Kirigami.Units.gridUnit * 34)
                    padding: Kirigami.Units.largeSpacing
                    onClosed: fenster.seite.fokus()
                    contentItem: QQC2.ScrollView {
                        id: fehlerRollen
                        implicitHeight: Math.min(fehlerTexte.implicitHeight, Kirigami.Units.gridUnit * 16)
                        contentWidth: availableWidth
                        ColumnLayout {
                            id: fehlerTexte
                            width: fehlerRollen.availableWidth
                            spacing: Kirigami.Units.largeSpacing
                            Repeater {
                                model: fehlerBlatt.visible ? statuszeile.fehler.slice().reverse() : []
                                delegate: Kirigami.SelectableLabel {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    textFormat: TextEdit.PlainText
                                    text: modelData.zeit.toLocaleTimeString(Qt.locale(), Locale.ShortFormat) + "  " + modelData.text
                                }
                            }
                        }
                    }
                }

                RowLayout {
                    anchors.fill: parent
                    Symbolknopf {
                        visible: statuszeile.fehler.length > 0
                        icon.source: "image://symbol/circle-alert"
                        beschriftung: qsTr("Fehler ganz lesen|%Ln Fehler lesen", "", statuszeile.fehler.length)
                        focusPolicy: Qt.NoFocus
                        onClicked: fehlerBlatt.visible ? fehlerBlatt.close() : fehlerBlatt.open()
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                        color: !statuszeile.meldung && statuszeile.letzterFehler ? Kirigami.Theme.negativeTextColor
                                                                                 : Kirigami.Theme.textColor
                        TapHandler {
                            enabled: statuszeile.fehler.length > 0
                            onTapped: fehlerBlatt.open()
                        }
                        textFormat: Text.PlainText
                        text: {
                            if (statuszeile.meldung)
                                return statuszeile.meldung
                            if (statuszeile.letzterFehler)
                                return statuszeile.letzterFehler
                            if (fenster.seite.netzwerkOffen)
                                return qsTr("Server im Netz, Geräte und Dienste")
                            if (fenster.seite.liste.auswahlAnzahl > 0) {
                                const groesse = fenster.seite.liste.auswahlGroesse > 0
                                    ? " (" + Qt.locale().formattedDataSize(fenster.seite.liste.auswahlGroesse, 1) + ")" : ""
                                return fenster.seite.liste.auswahlText + groesse
                            }
                            const o = fenster.seite.modell.ordneranzahl, d = fenster.seite.modell.dateianzahl
                            if (fenster.seite.liste.zuletzt) {
                                const z = o + d
                                return fenster.seite.modell.sucht ? qsTr("Liest …")
                                    : fenster.seite.modell.suche === "zuletzt:orte"
                                    ? qsTr("1 Ort, neueste zuerst|%Ln Orte, neueste zuerst", "", z)
                                    : qsTr("1 Datei, neueste zuerst|%Ln Dateien, neueste zuerst", "", z)
                            }
                            // „im Persönlichen Ordner“, „in /usr“, „in 3 Ordnern“
                            const wo = !fenster.seite.liste.flach && fenster.seite.orte.length > 1
                                ? qsTr("in %1 Ordnern").arg(fenster.seite.orte.length)
                                : fenster.seite.liste.imOrt(fenster.seite.modell.ordner)
                            if (fenster.seite.liste.flach) {
                                if (fenster.seite.modell.sucht)
                                    return qsTr("Liest alle Unterordner …")
                                return (fenster.seite.modell.abgeschnitten
                                        ? qsTr("Nur 1 Datei gezeigt, es gibt mehr, %1 und allen Ordnern darin"
                                          + "|Nur %Ln Dateien gezeigt, es gibt mehr, %1 und allen Ordnern darin", "", d)
                                        : qsTr("1 Datei %1 und allen Ordnern darin"
                                          + "|%Ln Dateien %1 und allen Ordnern darin", "", d))
                                    .arg(wo)
                            }
                            if (fenster.seite.modell.suche) {
                                if (fenster.seite.modell.sucht)
                                    return qsTr("Sucht …")
                                const n = o + d
                                return (n === 0 ? qsTr("Keine Treffer %1 und allen Ordnern darin")
                                        : fenster.seite.modell.abgeschnitten
                                        ? qsTr("1 Treffer (die besten, es gibt mehr) %1 und allen Ordnern darin"
                                          + "|%Ln Treffer (die besten, es gibt mehr) %1 und allen Ordnern darin", "", n)
                                        : qsTr("1 Treffer %1 und allen Ordnern darin"
                                          + "|%Ln Treffer %1 und allen Ordnern darin", "", n))
                                    .arg(wo)
                            }
                            if (fenster.seite.modell.papierkorb)
                                return o + d === 0 ? qsTr("Der Papierkorb ist leer")
                                    : qsTr("1 Element im Papierkorb|%Ln Elemente im Papierkorb", "", o + d)
                            return qsTr("1 Ordner|%Ln Ordner", "", o) + ", " + qsTr("1 Datei|%Ln Dateien", "", d)
                        }
                    }
                    QQC2.Button {
                        visible: statuszeile.angebot !== null
                        text: statuszeile.angebot ? statuszeile.angebot.text : ""
                        focusPolicy: Qt.TabFocus
                        onClicked: statuszeile.angebot.tun()
                    }
                    Symbolknopf {
                        visible: statuszeile.fehler.length > 0
                        icon.source: "image://symbol/x"
                        beschriftung: qsTr("Fehler schließen")
                        focusPolicy: Qt.NoFocus
                        onClicked: statuszeile.fehlerSchliessen()
                    }
                    // Im Git-Arbeitsverzeichnis: der Zweig, wie in einem Editor
                    RowLayout {
                        visible: fenster.seite.modell.git_zweig !== "" && !fenster.seite.netzwerkOffen
                        spacing: Kirigami.Units.smallSpacing
                        Layout.rightMargin: Kirigami.Units.largeSpacing
                        opacity: 0.7
                        QQC2.ToolTip.text: qsTr("Git-Zweig dieses Ordners")
                        QQC2.ToolTip.visible: zweigMaus.containsMouse
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        Symbol {
                            source: "image://symbol/git-branch"
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                        }
                        QQC2.Label {
                            text: fenster.seite.modell.git_zweig
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            Layout.maximumWidth: Kirigami.Units.gridUnit * 12
                        }
                        HoverHandler {
                            id: zweigMaus
                            readonly property bool containsMouse: hovered
                        }
                    }
                    Symbolknopf {
                        visible: fenster.seite.modell.git_fraglich !== "" && !fenster.seite.netzwerkOffen
                        icon.source: "image://symbol/git-branch"
                        mitText: true
                        beschriftung: qsTr("Git-Zeichen aus")
                        onClicked: gitVertrauen.fragen(fenster.seite.modell)
                    }
                    Auftragsanzeige {
                        id: auftragsanzeige
                    }
                }
            }
        }
    }
}
