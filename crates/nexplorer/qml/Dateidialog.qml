// Der Öffnen- und Speichern-Dialog: dieselbe Liste, Seitenleiste und Suche wie im Fenster, aber nur mit dem, was man
// zum Wählen braucht. Oben Zurück, Vor, Hoch, Pfad, Ansicht, Neuer Ordner und Suche; unten Name und Ort (beim
// Speichern), Dateityp, die Wahlen des Programms und die Knöpfe. Dateien lassen sich hier wie im Fenster ziehen,
// ausschneiden, kopieren, einfügen, umbenennen und löschen (Dateiliste.qml, `dialog`).
//
// Der Auftrag (nex_core::dateiwahl::Auftrag) sagt, was gewählt wird: `oeffnen` (Dateien), `ordner`, `speichern` (Ordner
// und Name) oder `mehrere` (ein Ordner für Dateien, deren Namen feststehen). `fertig` meldet das Ergebnis
// (nex_core::dateiwahl::Ergebnis) oder null, wenn abgebrochen wurde.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: dateidialog

    required property var app
    required property var auftrag
    readonly property Einstellungen einstellungen: app.einstellungen

    // Gewählt (Ergebnis) oder abgebrochen (null); danach geht das Fenster zu
    signal fertig(var ergebnis)

    readonly property string art: auftrag.art || "oeffnen"
    readonly property bool speichern: art === "speichern"
    readonly property bool mehrere: art === "mehrere"
    // Es wird ein Ordner gewählt (auch beim Speichern mehrerer)
    readonly property bool ordnerWahl: art === "ordner" || mehrere
    readonly property var filterListe: ordnerWahl ? [] : (auftrag.filter || [])
    property int filterNummer: auftrag.filter_aktiv !== null && auftrag.filter_aktiv !== undefined
                               ? auftrag.filter_aktiv : 0
    readonly property var filterJetzt: filterListe.length > 0 ? filterListe[filterNummer] : null
    // Kennung → Wert je Wahl des Programms
    property var wahlWerte: {
        const w = {}
        for (const x of (auftrag.wahl || []))
            w[x.id] = x.wert
        return w
    }
    property bool erledigt: false

    // Was die Seitenleiste (Seitenleiste.qml) und das Suchfeld vom Fenster brauchen
    readonly property Seite seite: seiteItem
    readonly property bool geteilt: false
    readonly property var andere: null

    // `hinweis`: keine Fehlermeldung, sondern was eben geschehen ist („1 Element kopiert“). Ein Fehler (`fehler`)
    // bleibt stehen, bis man ihn schließt oder etwas Neues kommt.
    function melden(text, hinweis, fehler) {
        meldung.bleibt = fehler === true
        meldung.hinweis = hinweis === true && !meldung.bleibt
        meldung.text = text
        if (meldung.bleibt)
            meldungsUhr.stop()
        else
            meldungsUhr.restart()
    }

    // Rückfragen der Aufträge dieses Dialogs erscheinen über ihm (Konfliktfenster.qml)
    function gehoert(nummer) {
        return seite.modell.nummer === nummer
    }

    title: auftrag.titel || ({ oeffnen: auftrag.mehrfach ? qsTr("Dateien öffnen") : qsTr("Datei öffnen"),
                               ordner: qsTr("Ordner wählen"), speichern: qsTr("Speichern unter"),
                               mehrere: qsTr("Dateien speichern") })[art]
    readonly property string knopfText: auftrag.knopf
        ? auftrag.knopf.replace(/__/g, "\u0001").replace(/_/g, "").replace(/\u0001/g, "_")
        : ({ oeffnen: qsTr("Öffnen"), ordner: qsTr("Auswählen"), speichern: qsTr("Speichern"),
             mehrere: qsTr("Speichern") })[art]

    flags: Qt.Dialog
    width: einstellungen.dialogBreite > 0 ? einstellungen.dialogBreite : Kirigami.Units.gridUnit * 52
    height: einstellungen.dialogHoehe > 0 ? einstellungen.dialogHoehe : Kirigami.Units.gridUnit * 34
    minimumWidth: Kirigami.Units.gridUnit * 30
    minimumHeight: Kirigami.Units.gridUnit * 20

    // ── Wählen ──

    // Pfade der Auswahl, getrennt in Ordner und Dateien. Wer nur „Hoch“ gedrückt hat, will nicht in den Ordner, aus dem
    // er kommt; der zählt erst, wenn man ihn selbst auswählt.
    function auswahlTeile() {
        const alle = seite.liste.auswahlListe().filter(p => art === "oeffnen" || p !== seite.liste.vonSelbst)
        const ordner = alle.length > 0 ? Array.from(seite.modell.nurOrdner(alle)) : []
        return { ordner: ordner, dateien: alle.filter(p => ordner.indexOf(p) < 0) }
    }

    // Wohin „Speichern“ schreibt: in den ausgewählten Ordner (im Baum und in den Spalten ist das nicht der, den die
    // Pfadleiste zeigt), sonst neben die ausgewählte Datei (Baum, Suche), sonst in den gezeigten Ordner
    readonly property string speicherOrt: {
        seite.liste.auswahlStand
        const t = auswahlTeile()
        if (t.ordner.length === 1 && t.dateien.length === 0)
            return t.ordner[0]
        if (t.dateien.length === 1 && t.ordner.length === 0)
            return seite.liste.elternVon(t.dateien[0])
        return seite.modell.ordner
    }

    function ergebnis(pfade) {
        const wahl = (auftrag.wahl || []).map(w => [w.id, String(wahlWerte[w.id])])
        return { pfade: pfade, wahl: wahl, filter: filterListe.length > 0 ? filterNummer : null,
                 // Ersetzt es etwas mit Schlagworten, behält die neue Datei sie auch ohne Wahl (nachtragen.rs)
                 schlagworte: speichern || mehrere ? (markenMoeglich ? markenwahl.gewaehlt : []) : null }
    }

    // Schlagworte für die Datei, die gleich entsteht (Schlagwortwahl.qml), ab Werk zugeklappt
    property bool markenOffen: false
    readonly property bool markenMoeglich: (speichern || mehrere)
                                           && Dateiwahl.schlagworteMoeglich(speichern ? speicherOrt : ordnerZiel[0])
    function markenZeigen(offen) {
        markenOffen = offen
        if (offen)
            markenwahl.fokus()
        else if (speichern)
            namensFeld.forceActiveFocus()
    }

    // Je Programm getrennt gemerkt: wo geöffnet und wo gespeichert wurde
    readonly property string merkname: (speichern || mehrere ? "speichern:" : "") + (auftrag.programm || "")
    // Die Seitenleiste bietet sie an: was nexplorer gerade zeigt ([{name, pfad}]) und wohin zuletzt gespeichert wurde
    property var offeneOrdner: []
    property var letzteOrte: speichern || mehrere ? JSON.parse(einstellungen.dialogSpeicherorte || "[]") : []
    Connections {
        target: Dateiwahl
        function onOffeneOrdner(liste) { dateidialog.offeneOrdner = JSON.parse(liste) }
    }

    // `ort`: wo gewählt wurde, wenn es nicht der Ordner der Datei ist (aus einem Archiv geholt)
    function beenden(e, ort) {
        if (erledigt)
            return
        erledigt = true
        // Wo man war, beginnt der Dialog dieses Programms das nächste Mal
        // (bei Dateien deren Ordner: im Baum und in der Suche ist das nicht der gezeigte)
        const dort = ort || (e && !ordnerWahl && e.pfade.length > 0 ? seite.liste.elternVon(e.pfade[0]) : seite.modell.ordner)
        if (e && dort.startsWith("/")) {
            const orte = JSON.parse(einstellungen.dialogOrte || "{}")
            orte[merkname] = dort
            einstellungen.dialogOrte = JSON.stringify(orte)
            if (speichern || mehrere) {
                const ziel = mehrere && e.pfade.length > 0 ? seite.liste.elternVon(e.pfade[0]) : dort
                const alte = JSON.parse(einstellungen.dialogSpeicherorte || "[]")
                einstellungen.dialogSpeicherorte = JSON.stringify([ziel].concat(alte.filter(p => p !== ziel)).slice(0, 5))
            }
        }
        einstellungen.dialogBreite = width
        einstellungen.dialogHoehe = height
        fertig(e)
        close()
    }

    function abbrechen() {
        beenden(null)
    }

    // Dateien zurückgeben; aus einem Archiv erst herausholen, denn mit einem Pfad hinein kann das Programm nichts anfangen
    property bool holt: false
    function dateienNehmen(pfade) {
        if (seite.modell.archiv === "") {
            beenden(ergebnis(pfade))
            return
        }
        if (holt)
            return
        holt = true
        melden(qsTr("Wird aus dem Archiv geholt …"), true)
        seite.modell.wahlHolen(pfade)
    }

    // Ordner wählen: die ausgewählten, sonst der gezeigte
    readonly property var ordnerZiel: {
        seite.liste.auswahlStand
        const o = ordnerWahl ? auswahlTeile().ordner : []
        return o.length === 0 ? [seite.modell.ordner] : auftrag.mehrfach && !mehrere ? o : [o[0]]
    }

    // Aus einem anderen Fenster hineingezogen: dorthin springen, beim Öffnen die Dateien gleich auswählen. Beim
    // Speichern bleibt der Name, wie er ist.
    function springen(uris) {
        const text = Dateiwahl.sprungziel(uris)
        if (!text) {
            melden(qsTr("Das liegt nicht auf diesem Rechner."))
            return
        }
        const z = JSON.parse(text)
        seite.netzwerkOffen = false
        if (art !== "oeffnen" || z.dateien.length === 0)
            seite.modell.oeffnen(z.ordner)
        else
            seite.modell.zeigen(z.ordner, auftrag.mehrfach ? z.dateien : [z.dateien[0]])
        if (speichern)
            namensFeld.forceActiveFocus()
        else
            seite.fokus()
    }
    // Leiste oben und Bereich unten nehmen Hineingezogenes auch; in der Liste macht es Dateiliste.qml
    component Sprungflaeche: DropArea {
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: ablage => {
            ablage.accept(Qt.CopyAction)
            dateidialog.springen(Array.from(ablage.urls, u => u.toString()))
        }
    }
    Sprungflaeche { parent: dateidialog.header }
    Sprungflaeche { parent: dateidialog.footer }
    Connections {
        target: dateidialog.seite.liste
        function onHineingezogen(uris) { dateidialog.springen(uris) }
    }

    // Geprüft wird im Hintergrund (Dateiwahl.pruefen), denn ein Ordner im Netz kann hängen. Bis die Antwort da ist, tut
    // „Speichern“ nichts; ein anderer Name oder Ort gibt das Warten auf.
    property int pruefung: 0
    property var danach: null
    function abwarten(nummer, tun) {
        pruefung = nummer
        danach = tun
        pruefUhr.restart()
    }
    function pruefungAufgeben() {
        if (pruefung === 0)
            return
        pruefung = 0
        danach = null
        pruefUhr.stop()
        if (meldung.text === pruefUhr.text)
            meldung.text = ""
    }
    onSpeicherOrtChanged: pruefungAufgeben()
    Timer {
        id: pruefUhr
        readonly property string text: qsTr("Der Ordner antwortet noch nicht …")
        interval: 500
        onTriggered: {
            dateidialog.melden(text, true)
            meldungsUhr.stop()
        }
    }
    Connections {
        target: Dateiwahl
        function onGeprueft(nummer, antwort) {
            if (dateidialog.erledigt || nummer !== dateidialog.pruefung)
                return
            const tun = dateidialog.danach
            dateidialog.pruefungAufgeben()
            tun(JSON.parse(antwort))
        }
    }

    // „Öffnen“, „Speichern“ …, Enter im Namensfeld, Doppelklick auf eine Datei (`gewaehlt`: deren Pfad)
    function annehmen(gewaehlt) {
        if (pruefung !== 0)
            return
        const m = seite.modell
        if (seite.netzwerkOffen) {
            melden(qsTr("Erst einen Ordner öffnen."))
            return
        }
        if (mehrere && markenOffen && !markenwahl.uebernehmen())
            return
        if (speichern) {
            namenAnnehmen(gewaehlt ? seite.liste.elternVon(gewaehlt) : "")
            return
        }
        const t = auswahlTeile()
        if (art === "oeffnen") {
            if (gewaehlt) {
                dateienNehmen(t.dateien.indexOf(gewaehlt) >= 0 ? t.dateien : [gewaehlt])
                return
            }
            // Ein einzelner Ordner: hineingehen, wie im Finder
            if (t.dateien.length === 0 && t.ordner.length === 1) {
                m.oeffnen(t.ordner[0])
                return
            }
            if (t.dateien.length === 0) {
                melden(auftrag.mehrfach ? qsTr("Bitte eine oder mehrere Dateien wählen.")
                                        : qsTr("Bitte eine Datei wählen."))
                return
            }
            dateienNehmen(t.dateien)
            return
        }
        const ordner = ordnerZiel
        if (!ordner[0].startsWith("/") || m.archiv !== "") {
            melden(m.archiv !== "" ? qsTr("In einem Archiv lässt sich kein Ordner wählen. Entpacke es erst.")
                                   : qsTr("Hier lässt sich kein Ordner wählen."))
            return
        }
        if (!mehrere) {
            beenden(ergebnis(ordner))
            return
        }
        abwarten(Dateiwahl.mehrerePruefen(ordner[0], JSON.stringify(auftrag.dateien || [])), a => {
            if (!a.schreibbar) {
                melden(qsTr("In diesen Ordner darfst du nicht schreiben."))
            } else if (a.da.length > 0) {
                mehrereFrage.ziele = a
                mehrereFrage.open()
            } else {
                beenden(ergebnis(a.daneben))
            }
        })
    }

    // Speichern: Was im Namensfeld steht, ist ein Name, ein Pfad zu einem Ordner (dorthin wechseln) oder zu einer Datei.
    // `neben`: der Ordner einer Datei, die per Doppelklick gewählt wurde; sonst gilt der Speicherort.
    function namenAnnehmen(neben) {
        if (pruefung !== 0)
            return
        if (markenOffen && !markenwahl.uebernehmen())
            return
        // Ein ganzer Pfad gilt überall, auch wenn die Liste gerade den Papierkorb oder ein Archiv zeigt
        const ganz = !neben && /^(\/|~(\/|$))/.test(namensFeld.text.trim())
        const ort = neben || speicherOrt
        if (!ganz && (!ort.startsWith("/") || !seite.liste.schreibbar)) {
            melden(qsTr("Hier lässt sich nichts speichern."))
            return
        }
        abwarten(Dateiwahl.pruefen(namensFeld.text, ort.startsWith("/") ? ort : "/", typText, offenerName), nameGeprueft)
    }
    function nameGeprueft(e) {
        if (e.fehlt) {
            anlegenFrage.ordner = e.fehlt
            anlegenFrage.open()
            return
        }
        if (e.fehler) {
            melden(e.fehler)
            namensFeld.forceActiveFocus()
            return
        }
        if (e.ordner) {
            seite.modell.oeffnen(e.ordner)
            namensFeld.text = dateidialog.vorschlag
            namensFeld.forceActiveFocus()
            namensFeld.select(0, Dateiwahl.stammLaenge(namensFeld.text))
            return
        }
        if (!e.schreibbar) {
            melden(qsTr("In diesen Ordner darfst du nicht schreiben."))
            return
        }
        if (e.angaben) {
            ersetzenFrage.angaben = e.angaben
            ersetzenFrage.pfad = e.datei
            ersetzenFrage.open()
            return
        }
        beenden(ergebnis([e.datei]))
    }

    // Der Name, der im Feld steht, wenn man über einen getippten Pfad in einen Ordner wechselt
    property string vorschlag: ""
    // Der gewählte Typ, wie Dateiwahl ihn liest, und der Name der Datei, die im Programm schon offen ist
    readonly property string typText: filterJetzt ? JSON.stringify(filterJetzt) : ""
    readonly property string offenerName: (auftrag.datei || "").split("/").pop()
    // Kommt beim Speichern die Endung des Typs dazu, steht der ganze Name neben dem Ort
    readonly property string endname: {
        const n = namensFeld.text.trim()
        const neu = speichern && n !== "" && n !== "~" && n.indexOf("/") < 0 ? Dateiwahl.mitEndung(n, typText, offenerName) : n
        return neu === n ? "" : neu
    }

    function filterWaehlen(i) {
        const alt = filterJetzt
        filterNummer = i
        seite.modell.wahlEinstellen(ordnerWahl ? 2 : 1, filterJetzt ? JSON.stringify(filterJetzt) : "")
        if (speichern && filterJetzt) {
            namensFeld.text = Dateiwahl.endungTauschen(namensFeld.text, alt ? JSON.stringify(alt) : "",
                                                       JSON.stringify(filterJetzt))
            vorschlag = namensFeld.text
        }
    }

    // ── Was die Seitenleiste auslöst ──

    property string geraetWartet: ""
    function geraetOeffnen(g) {
        if (g.arbeitet)
            return
        if (g.apfel) {
            apfelLader.active = true
            apfelLader.item.verbinden(g, ort => {
                seite.modell.oeffnen(ort)
                seite.fokus()
            })
            return
        }
        if (g.ort) {
            seite.modell.oeffnen(g.ort)
            seite.fokus()
            return
        }
        geraetWartet = g.geraet
        Geraete.einhaengen(g.geraet)
    }
    function geraetErwartet(geraet) {
        return geraet === geraetWartet
    }
    function geraetAufgeben(geraet) {
        geraetWartet = ""
    }
    Laufwerkfrage {
        fenster: dateidialog
    }
    Connections {
        target: Geraete
        function onEingehaengt(geraet, ort) {
            if (geraet !== dateidialog.geraetWartet)
                return
            dateidialog.geraetWartet = ""
            dateidialog.seite.modell.oeffnen(ort)
            dateidialog.seite.fokus()
        }
        function onFehler(geraet, text) {
            if (geraet !== dateidialog.geraetWartet)
                return
            dateidialog.geraetWartet = ""
            dateidialog.melden(text, false, true)
        }
    }

    Loader {
        id: apfelLader
        active: false
        sourceComponent: Component {
            Apfelfrage {}
        }
    }

    property string netzWartet: ""
    function netzOeffnen(e) {
        if (e.pfad && (e.system || e.zustand === "verbunden")) {
            seite.modell.oeffnen(e.pfad)
            seite.fokus()
            return
        }
        netzWartet = e.id
        Netzwerk.verbinden(e.id, "", false)
    }
    Connections {
        target: Netzwerk
        function onVerbunden(id, pfad) {
            if (id !== dateidialog.netzWartet)
                return
            dateidialog.netzWartet = ""
            dateidialog.seite.modell.oeffnen(pfad)
            dateidialog.seite.fokus()
        }
        function onAnmelden(id, hinweis) {
            if (id !== dateidialog.netzWartet)
                return
            anmeldeLader.active = true
            anmeldeLader.item.fragen(id, hinweis)
        }
        function onFehlgeschlagen(id, text) {
            if (id !== dateidialog.netzWartet)
                return
            dateidialog.netzWartet = ""
            dateidialog.melden(text, false, true)
        }
    }
    Loader {
        id: anmeldeLader
        active: false
        sourceComponent: Component {
            Anmeldedialog {
                transientParent: dateidialog
                onAbgebrochen: vid => dateidialog.netzWartet = ""
            }
        }
    }

    // ── Oben: Weg, Ansicht, Neuer Ordner, Suche ──

    header: QQC2.ToolBar {
        RowLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.smallSpacing
            Symbolknopf {
                icon.source: "image://symbol/chevron-left"
                beschriftung: qsTr("Zurück")
                kuerzel: "Alt+Links"
                focusPolicy: Qt.NoFocus
                enabled: dateidialog.seite.modell.vorher
                onClicked: dateidialog.seite.modell.zurueck()
            }
            Symbolknopf {
                icon.source: "image://symbol/chevron-right"
                beschriftung: qsTr("Vor")
                kuerzel: "Alt+Rechts"
                focusPolicy: Qt.NoFocus
                enabled: dateidialog.seite.modell.nachher
                onClicked: dateidialog.seite.modell.vor()
            }
            Symbolknopf {
                icon.source: "image://symbol/arrow-up"
                beschriftung: qsTr("Übergeordneter Ordner")
                kuerzel: "Alt+Hoch"
                focusPolicy: Qt.NoFocus
                enabled: dateidialog.seite.modell.ordner !== "/" && !dateidialog.seite.modell.papierkorb
                onClicked: dateidialog.seite.modell.hoch()
            }
            Pfadleiste {
                id: pfadleiste
                Layout.fillWidth: true
                modell: dateidialog.seite.modell
                netzwerk: dateidialog.seite.netzwerkOffen
                onFertig: dateidialog.seite.fokus()
            }
            Startordnerknopf {
                dialog: dateidialog
            }
            Symbolknopf {
                icon.source: "image://symbol/layout-grid"
                beschriftung: qsTr("Symbole")
                kuerzel: "Strg+1"
                focusPolicy: Qt.NoFocus
                checkable: true
                checked: dateidialog.seite.liste.symbole
                onClicked: dateidialog.ansicht("symbole")
            }
            Symbolknopf {
                icon.source: "image://symbol/rows-3"
                beschriftung: qsTr("Details")
                kuerzel: "Strg+2"
                focusPolicy: Qt.NoFocus
                checkable: true
                checked: !dateidialog.seite.liste.symbole && !dateidialog.seite.liste.spaltenansicht
                onClicked: dateidialog.ansicht("details")
            }
            Symbolknopf {
                icon.source: "image://symbol/columns-3"
                beschriftung: qsTr("Spalten")
                kuerzel: "Strg+5"
                focusPolicy: Qt.NoFocus
                checkable: true
                checked: !dateidialog.seite.liste.symbole && dateidialog.seite.liste.spaltenansicht
                onClicked: dateidialog.ansicht("spalten")
            }
            Symbolknopf {
                icon.source: "image://symbol/folder-plus"
                beschriftung: qsTr("Neuer Ordner")
                kuerzel: "F10"
                focusPolicy: Qt.NoFocus
                enabled: dateidialog.seite.liste.schreibbar && !dateidialog.seite.modell.suche
                onClicked: dateidialog.seite.liste.neuerOrdner()
            }
            Suchfeld {
                fenster: dateidialog
            }
        }
    }

    function ansicht(welche) {
        const l = seite.liste
        l.baum = false
        l.symbole = welche === "symbole"
        l.spaltenansicht = welche === "spalten"
        // Die Knöpfe zeigen wieder, was gilt (ein Klick hat sie selbst umgeschaltet)
        seite.fokus()
    }

    Shortcut { sequence: "Ctrl+1"; onActivated: dateidialog.ansicht("symbole") }
    Shortcut { sequence: "Ctrl+2"; onActivated: dateidialog.ansicht("details") }
    Shortcut { sequence: "Ctrl+5"; onActivated: dateidialog.ansicht("spalten") }
    Shortcut { sequences: ["Alt+Left", "Backspace"]; onActivated: dateidialog.seite.modell.zurueck() }
    Shortcut { sequence: "Alt+Right"; onActivated: dateidialog.seite.modell.vor() }
    Shortcut { sequence: "Alt+Up"; onActivated: dateidialog.seite.modell.hoch() }
    // Auch aus dem Namensfeld, in dem der Speichern-Dialog beginnt
    Shortcut {
        sequence: "F10"
        enabled: dateidialog.seite.liste.schreibbar && !dateidialog.seite.modell.suche
        onActivated: dateidialog.seite.liste.neuerOrdner()
    }
    Shortcut { sequence: "Ctrl+L"; onActivated: pfadleiste.bearbeiten() }
    Shortcut { sequence: "F9"; onActivated: dateidialog.einstellungen.seitenleiste = !dateidialog.einstellungen.seitenleiste }
    // Von innen nach außen: Umbenennen, Suchfeld und Pfad tippen fangen Esc selbst, ein offenes Menü auch; dann endet
    // die Suche, und erst danach geht der Dialog zu
    Shortcut {
        sequence: "Escape"
        onActivated: {
            const s = dateidialog.seite
            if (s.regelnZeigen)
                s.regelnBeenden()
            else
                dateidialog.abbrechen()
        }
    }
    // Dateien verschieben, kopieren, löschen geht hier wie im Fenster, also auch zurück (im Namensfeld gilt es dem Text)
    Shortcut { sequences: [StandardKey.Undo]; onActivated: dateidialog.seite.modell.rueckgaengig() }
    Shortcut { sequences: [StandardKey.Redo]; onActivated: dateidialog.seite.modell.wiederholen() }
    Shortcut { sequence: "Ctrl+Alt+M"; onActivated: dateidialog.seite.liste.inNeuenOrdner() }

    // ── Mitte: Orte und Liste ──

    QQC2.SplitView {
        anchors.fill: parent

        Seitenleiste {
            fenster: dateidialog
            dialog: true
            visible: dateidialog.einstellungen.seitenleiste
            QQC2.SplitView.preferredWidth: Kirigami.Units.gridUnit * 13
            QQC2.SplitView.minimumWidth: Kirigami.Units.gridUnit * 7
        }

        Seite {
            id: seiteItem
            QQC2.SplitView.fillWidth: true
            einstellungen: dateidialog.einstellungen
            dialog: true
            pfadZeigen: false
            aktiv: true
            // Speichern: nur ein Eintrag (sein Name kommt ins Feld); Ordner und Öffnen nach Wunsch des Programms
            einzeln: dateidialog.speichern || dateidialog.mehrere || !dateidialog.auftrag.mehrfach
            onMeldung: text => dateidialog.melden(text, true)
            onGescheitert: text => {
                dateidialog.holt = false
                dateidialog.melden(text, false, true)
            }

            // Zurück und Vor auf der Maus
            MouseArea {
                anchors.fill: parent
                z: 100
                acceptedButtons: Qt.BackButton | Qt.ForwardButton
                onPressed: maus => maus.button === Qt.BackButton ? seiteItem.modell.zurueck() : seiteItem.modell.vor()
            }
        }
    }

    Connections {
        target: dateidialog.seite.modell
        // Doppelklick oder Enter auf eine Datei
        function onGewaehlt(pfad) {
            if (dateidialog.speichern)
                namensFeld.text = pfad.slice(pfad.lastIndexOf("/") + 1)
            dateidialog.annehmen(pfad)
        }
        function onWahlGeholt(pfade) {
            if (dateidialog.holt)
                dateidialog.beenden(dateidialog.ergebnis(Array.from(pfade)),
                                    dateidialog.seite.liste.elternVon(dateidialog.seite.modell.archiv))
        }
    }

    // Beim Speichern kommt der Name einer angeklickten Datei ins Feld
    Connections {
        target: dateidialog.seite.liste
        enabled: dateidialog.speichern
        function onAuswahlStandChanged() {
            const t = dateidialog.auswahlTeile()
            if (t.dateien.length === 1 && t.ordner.length === 0) {
                namensFeld.text = t.dateien[0].slice(t.dateien[0].lastIndexOf("/") + 1)
                dateidialog.vorschlag = namensFeld.text
            }
        }
    }

    // ── Unten: Name, Typ, Wahlen, Knöpfe ──

    footer: QQC2.Pane {
        Kirigami.Theme.colorSet: Kirigami.Theme.Window
        Kirigami.Theme.inherit: false
        padding: Kirigami.Units.largeSpacing

        ColumnLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.largeSpacing

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Kirigami.Units.largeSpacing
                rowSpacing: Kirigami.Units.smallSpacing
                visible: dateidialog.speichern || dateidialog.ordnerWahl || dateidialog.filterListe.length > 0 || (dateidialog.auftrag.wahl || []).length > 0

                QQC2.Label {
                    visible: dateidialog.speichern
                    text: qsTr("Name:")
                    Layout.alignment: Qt.AlignRight
                }
                QQC2.TextField {
                    id: namensFeld
                    visible: dateidialog.speichern
                    Layout.fillWidth: true
                    placeholderText: qsTr("Name der Datei, oder ein Pfad")
                    onAccepted: dateidialog.namenAnnehmen()
                    onTextChanged: dateidialog.pruefungAufgeben()
                    Keys.onDownPressed: dateidialog.seite.fokus()
                }

                // Wohin es geht, oder welcher Ordner genommen wird: Ein ausgewählter zählt, auch wenn die Pfadleiste den
                // darüber zeigt
                QQC2.Label {
                    visible: dateidialog.speichern || dateidialog.ordnerWahl
                    text: dateidialog.art === "ordner" ? qsTr("Ordner:") : qsTr("Ort:")
                    Layout.alignment: Qt.AlignRight
                }
                RowLayout {
                    visible: dateidialog.speichern || dateidialog.ordnerWahl
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing
                    Symbol {
                        source: "image://symbol/folder"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    QQC2.Label {
                        readonly property var ziele: dateidialog.speichern ? [dateidialog.speicherOrt] : dateidialog.ordnerZiel
                        readonly property bool geht: ziele[0].startsWith("/") && dateidialog.seite.modell.archiv === ""
                        readonly property bool anderer: ziele[0] !== dateidialog.seite.modell.ordner
                        Layout.fillWidth: true
                        elide: Text.ElideLeft
                        textFormat: Text.PlainText
                        text: !geht ? (dateidialog.art === "ordner" ? qsTr("Hier lässt sich kein Ordner wählen")
                                                                    : qsTr("Hier lässt sich nichts speichern"))
                            : ziele.length === 1 ? dateidialog.seite.liste.kurzerOrt(ziele[0])
                            : qsTr("1 Ordner: %1|%Ln Ordner: %1", "", ziele.length)
                                .arg(ziele.map(z => z.split("/").pop()).join(", "))
                        opacity: anderer ? 1 : 0.7
                        font.bold: anderer
                    }
                    QQC2.Label {
                        visible: dateidialog.endname !== ""
                        Layout.maximumWidth: dateidialog.width / 2
                        elide: Text.ElideMiddle
                        textFormat: Text.PlainText
                        opacity: 0.7
                        text: qsTr("wird „%1“").arg(dateidialog.endname)
                    }
                    Symbolknopf {
                        visible: dateidialog.speichern || dateidialog.mehrere
                        enabled: dateidialog.markenMoeglich
                        Layout.maximumWidth: Kirigami.Units.gridUnit * 16
                        mitText: true
                        checked: dateidialog.markenOffen
                        icon.source: "image://symbol/tag"
                        beschriftung: markenwahl.gewaehlt.length > 0 ? markenwahl.gewaehlt.join(", ")
                                                                       : qsTr("Schlagworte")
                        onClicked: dateidialog.markenZeigen(!dateidialog.markenOffen)
                        // Ein gesperrter Knopf merkt die Maus nicht
                        HoverHandler {
                            id: markenMaus
                        }
                        QQC2.ToolTip.text: qsTr("Auf diesem Laufwerk gibt es keine Schlagworte")
                        QQC2.ToolTip.visible: markenMaus.hovered && !enabled
                    }
                }

                QQC2.Label {
                    visible: dateidialog.filterListe.length > 0
                    text: qsTr("Typ:")
                    Layout.alignment: Qt.AlignRight
                }
                QQC2.ComboBox {
                    visible: dateidialog.filterListe.length > 0
                    Layout.fillWidth: true
                    model: dateidialog.filterListe.map(f => f.name || f.muster.map(m => m.glob || m.mime).join(", "))
                    currentIndex: dateidialog.filterNummer
                    onActivated: i => dateidialog.filterWaehlen(i)
                }

                // Was das Programm sonst noch wissen will: Kästchen oder Auswahllisten
                Repeater {
                    model: dateidialog.auftrag.wahl || []
                    delegate: QQC2.Label {
                        required property var modelData
                        required property int index
                        Layout.row: 3 + index
                        Layout.column: 0
                        Layout.alignment: Qt.AlignRight
                        visible: modelData.werte.length > 0
                        textFormat: Text.PlainText
                        text: modelData.name + ":"
                    }
                }
                Repeater {
                    model: dateidialog.auftrag.wahl || []
                    delegate: Item {
                        id: wahlZeile
                        required property var modelData
                        required property int index
                        Layout.row: 3 + index
                        Layout.column: 1
                        Layout.fillWidth: true
                        implicitHeight: modelData.werte.length > 0 ? liste.implicitHeight : kaestchen.implicitHeight
                        QQC2.CheckBox {
                            id: kaestchen
                            visible: wahlZeile.modelData.werte.length === 0
                            text: wahlZeile.modelData.name
                            // Die Beschriftung kommt vom Programm, das fragt
                            Component.onCompleted: contentItem.textFormat = Text.PlainText
                            checked: dateidialog.wahlWerte[wahlZeile.modelData.id] === "true"
                            onToggled: {
                                const w = Object.assign({}, dateidialog.wahlWerte)
                                w[wahlZeile.modelData.id] = checked ? "true" : "false"
                                dateidialog.wahlWerte = w
                            }
                        }
                        QQC2.ComboBox {
                            id: liste
                            visible: wahlZeile.modelData.werte.length > 0
                            width: parent.width
                            model: wahlZeile.modelData.werte.map(w => w[1])
                            currentIndex: Math.max(0, wahlZeile.modelData.werte.findIndex(
                                w => w[0] === dateidialog.wahlWerte[wahlZeile.modelData.id]))
                            onActivated: i => {
                                const w = Object.assign({}, dateidialog.wahlWerte)
                                w[wahlZeile.modelData.id] = wahlZeile.modelData.werte[i][0]
                                dateidialog.wahlWerte = w
                            }
                        }
                    }
                }
            }

            Schlagwortwahl {
                id: markenwahl
                Layout.fillWidth: true
                visible: dateidialog.markenOffen && dateidialog.markenMoeglich
                onZu: dateidialog.markenZeigen(false)
                onWeiter: dateidialog.annehmen()
                onFehler: text => dateidialog.melden(text)
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    id: meldung
                    // Was die Liste meldet (kopiert, verschoben, umbenannt), steht in der Farbe des Texts
                    property bool hinweis: false
                    property bool bleibt: false
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    // Ein langer Fehler steht im Ganzen im Tooltip
                    QQC2.ToolTip.text: text
                    QQC2.ToolTip.visible: truncated && meldungsMaus.hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    HoverHandler {
                        id: meldungsMaus
                    }
                    color: hinweis ? Kirigami.Theme.textColor : Kirigami.Theme.negativeTextColor
                    Timer {
                        id: meldungsUhr
                        interval: 6000
                        onTriggered: meldung.text = ""
                    }
                }
                Symbolknopf {
                    visible: meldung.bleibt && meldung.text !== ""
                    icon.source: "image://symbol/x"
                    beschriftung: qsTr("Meldung schließen")
                    onClicked: meldung.text = ""
                }
                // Mehrere speichern: welche Dateien kommen
                QQC2.Label {
                    visible: dateidialog.mehrere && !meldung.text
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    opacity: 0.7
                    textFormat: Text.PlainText
                    text: {
                        const d = dateidialog.auftrag.dateien || []
                        return d.length === 1 ? qsTr("„%1“ kommt hierher").arg(d[0])
                             : qsTr("1 Datei kommt hierher: %1|%Ln Dateien kommen hierher: %1", "", d.length)
                                .arg(d.join(", "))
                    }
                }
                // Was hier kopiert oder verschoben wird, mit Fortschritt; es läuft weiter, wenn der Dialog zugeht
                Auftragsanzeige {}
                // Nur Text wie im Konfliktfenster; auf dem hervorgehobenen Knopf ginge ein Symbol unter
                Eingabeknopf {
                    text: qsTr("Abbrechen")
                    onClicked: dateidialog.abbrechen()
                }
                Eingabeknopf {
                    text: dateidialog.knopfText
                    highlighted: true
                    enabled: dateidialog.pruefung !== 0 ? false
                           : dateidialog.speichern ? namensFeld.text.trim() !== ""
                           : dateidialog.art === "oeffnen" ? dateidialog.seite.liste.auswahlAnzahl > 0 : true
                    onClicked: dateidialog.annehmen("")
                }
            }
        }
    }

    // ── Rückfragen ──

    Archivfrage {
        fenster: dateidialog
    }
    Frage {
        id: ersetzenFrage
        zeichen: "replace"
        gefahr: true
        property string pfad: ""
        // Größe und Zeit der Datei, die schon da ist, und ein freier Pfad daneben (Dateiwahl.pruefen)
        property var angaben: ({})
        titel: qsTr("Ersetzen?")
        text: qsTr("Diese Datei gibt es dort schon. „Ersetzen“ überschreibt sie, „Neuer Name“ speichert daneben als "
            + "„%1“.").arg((angaben.frei || "").split("/").pop())
        datei: ({ name: pfad.split("/").pop(), symbol: angaben.symbol || "",
                  unterzeile: dateidialog.app.konflikt.beschreibung(angaben.groesse || 0, angaben.zeit || 0),
                  bild: pfad ? "image://vorschau/ganz" + Math.floor(angaben.zeit || 0) + "/" + encodeURIComponent(pfad) : "" })
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Ersetzen")
                icon.source: "image://symbol/replace"
                onTriggered: {
                    ersetzenFrage.close()
                    dateidialog.beenden(dateidialog.ergebnis([ersetzenFrage.pfad]))
                }
            },
            Kirigami.Action {
                text: qsTr("Neuer Name")
                icon.source: "image://symbol/copy-plus"
                onTriggered: {
                    ersetzenFrage.close()
                    dateidialog.beenden(dateidialog.ergebnis([ersetzenFrage.angaben.frei]))
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: {
                    ersetzenFrage.close()
                    namensFeld.forceActiveFocus()
                }
            }
        ]
    }

    Frage {
        id: anlegenFrage
        zeichen: "folder-plus"
        property string ordner: ""
        titel: qsTr("Ordner anlegen?")
        text: qsTr("Den Ordner gibt es noch nicht. Danach geht das Speichern dort weiter.")
        datei: ({ name: dateidialog.seite.liste.kurzerOrt(ordner), symbol: "folder" })
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Anlegen")
                icon.source: "image://symbol/folder-plus"
                onTriggered: {
                    anlegenFrage.close()
                    dateidialog.abwarten(Dateiwahl.anlegen(anlegenFrage.ordner), a => {
                        if (a.fehler)
                            dateidialog.melden(a.fehler, false, true)
                        else
                            dateidialog.namenAnnehmen()
                    })
                }
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: {
                    anlegenFrage.close()
                    namensFeld.forceActiveFocus()
                }
            }
        ]
    }

    Frage {
        id: mehrereFrage
        zeichen: "replace"
        gefahr: true
        // Dateiwahl.mehrerePruefen
        property var ziele: ({})
        readonly property var da: ziele.da || []
        titel: da.length === 1 ? qsTr("Ersetzen?") : qsTr("1 Datei ersetzen?|%Ln Dateien ersetzen?", "", da.length)
        text: (da.length === 1 ? qsTr("„%1“ gibt es dort schon.").arg(da[0])
                               : qsTr("Diese gibt es dort schon: %1.").arg(da.join(", ")))
              + " " + qsTr("„Ersetzen“ überschreibt sie, „Neue Namen“ legt sie daneben (etwa „Name (2)“).")
        knoepfe: [
            Kirigami.Action {
                text: qsTr("Ersetzen")
                icon.source: "image://symbol/replace"
                onTriggered: dateidialog.mehrereFertig(true)
            },
            Kirigami.Action {
                text: qsTr("Neue Namen")
                icon.source: "image://symbol/copy-plus"
                onTriggered: dateidialog.mehrereFertig(false)
            },
            Kirigami.Action {
                text: qsTr("Abbrechen")
                icon.source: "image://symbol/x"
                onTriggered: mehrereFrage.close()
            }
        ]
    }

    function mehrereFertig(ersetzen) {
        mehrereFrage.close()
        beenden(ergebnis(ersetzen ? mehrereFrage.ziele.ersetzen : mehrereFrage.ziele.daneben))
    }

    onClosing: {
        if (!erledigt)
            abbrechen()
        Qt.callLater(destroy)
    }

    Component.onCompleted: {
        const orte = JSON.parse(einstellungen.dialogOrte || "{}")
        // Hat das Programm noch nie gespeichert (oder nie geöffnet), gilt der andere Ordner
        const programm = auftrag.programm || ""
        const zuletzt = orte[merkname] || orte[programm] || orte["speichern:" + programm] || ""
        const start = Dateiwahl.startordner(JSON.stringify(auftrag), zuletzt)
        Dateiwahl.offeneFragen()
        Schlagworte.auffrischen()
        Favoriten.neuLesen()
        Suchen.neuLesen()
        Ansichten.neuLesen()
        Netzwerk.neuLesen()
        seite.modell.wahlEinstellen(ordnerWahl ? 2 : 1, filterJetzt ? JSON.stringify(filterJetzt) : "")
        if (speichern) {
            namensFeld.text = Dateiwahl.startname(JSON.stringify(auftrag))
            vorschlag = namensFeld.text
        }
        // Speichern unter: die Datei, die schon da ist, steht ausgewählt
        if (auftrag.datei && auftrag.datei.startsWith(start + "/"))
            seite.modell.zeigen(start, [auftrag.datei])
        else
            seite.modell.oeffnen(start)
        if (speichern) {
            namensFeld.forceActiveFocus()
            namensFeld.select(0, Dateiwahl.stammLaenge(namensFeld.text))
        } else {
            seite.fokus()
        }
    }
}
