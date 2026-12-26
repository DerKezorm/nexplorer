// Wurzel des Programms: hält die Einstellungen, nimmt „Im Ordner anzeigen“ über D-Bus entgegen und öffnet Fenster.
// Ist das letzte Fenster zu, endet nexplorer, sobald keine Dateiaufträge mehr laufen.

import QtQuick
import dev.nexapps.nexplorer

QtObject {
    id: app

    // Per D-Bus gestartet: erst ein Fenster, wenn ein Aufruf kommt
    readonly property bool alsDienst: Qt.application.arguments.indexOf("--dienst") > 0
    // Nur der Öffnen- und Speichern-Dialog (Dateidialog.qml): `nexplorer --dialog speichern --name Brief.odt …`
    // schreibt die gewählten Adressen auf die Standardausgabe; abgebrochen endet es mit 1
    readonly property bool alsDialog: Qt.application.arguments.indexOf("--dialog") > 0
    // Öffnen und Speichern für andere Programme (portal.rs): ohne eigenes Fenster im Hintergrund
    readonly property bool alsPortal: Qt.application.arguments.indexOf("--portal") > 0

    readonly property Einstellungen einstellungen: Einstellungen {}

    // Die Texterkennung läuft für alle Fenster einmal im Hintergrund, mit den Ordnern aus den Einstellungen
    readonly property Connections texterkennung: Connections {
        target: app.einstellungen
        function onTexterkennungChanged() {
            Suchen.texterkennungEinstellen(JSON.stringify(app.einstellungen.texterkennung || []))
        }
    }

    // Der Öffnen- und Speichern-Dialog (ein eigener Prozess) ändert dieselben Listen: nachlesen, wenn man zurückkommt
    readonly property Connections schlagworte: Connections {
        target: Qt.application
        function onStateChanged() {
            if (Qt.application.state !== Qt.ApplicationActive)
                return
            Schlagworte.auffrischen()
            Favoriten.neuLesen()
            Suchen.neuLesen()
            Ansichten.neuLesen()
            Netzwerk.neuLesen()
        }
    }

    // Die offenen Fenster. Die Liste hält sie fest: Ein mit createObject angelegtes Objekt, auf das nichts mehr
    // zeigt, räumt JavaScript beim nächsten Aufräumen des Speichers weg, samt offenem Fenster.
    property var fenster: []
    // Das zuletzt benutzte Fenster: seine Anordnung kommt beim nächsten Start wieder (Einstellungen „sitzung“)
    property var letztesFenster: null
    // Was die Fenster zeigen, das zuletzt benutzte zuerst: Der Öffnen- und Speichern-Dialog (ein eigener Prozess)
    // fragt danach und bietet es an (dienst.rs, OffeneOrdner)
    readonly property string offeneOrdner: {
        const vorn = fenster.filter(f => f === letztesFenster).concat(fenster.filter(f => f !== letztesFenster))
        return JSON.stringify(vorn.reduce((alle, f) => alle.concat(f.offeneOrte()), []))
    }
    onOffeneOrdnerChanged: Dateiwahl.ordnerMelden(offeneOrdner)
    // Strg+Q: alle Fenster gehen zu, gemerkt wird nur das zuletzt benutzte
    property bool beendet: false

    function fensterZu(f) {
        fenster = fenster.filter(x => x !== f)
        if (letztesFenster === f)
            letztesFenster = fenster.length > 0 ? fenster[fenster.length - 1] : null
        beendenWennFertig()
    }

    // Alle Fenster zu (Strg+Q); laufende Aufträge machen weiter, bis sie fertig sind
    function beenden() {
        const zuletzt = letztesFenster || fenster[fenster.length - 1]
        if (zuletzt)
            zuletzt.sitzungMerken()
        beendet = true
        for (const f of fenster.concat(pdfFenster))
            f.close()
    }

    // Was Dolphin oder ein früherer Lauf an Schlagworten vergeben hat, kommt grau in die Seitenleiste. Dafür geht es
    // durch den ganzen Persönlichen Ordner, also nicht beim Start; Schlagworte.entdecken() sucht höchstens einmal am Tag.
    readonly property Timer schlagwortsuche: Timer {
        running: !app.alsDialog && !app.alsPortal
        repeat: true
        interval: 10000
        onTriggered: {
            interval = 3600000
            Schlagworte.entdecken()
        }
    }

    // Das Portal endet nach zehn Minuten ohne Dialog; beim nächsten startet D-Bus es neu. Erst gibt es seinen Namen ab
    // (ab da geht jeder Aufruf an ein neues), und wenn dann nichts mehr offen ist, hört es auf. Es bleibt, solange sich
    // noch etwas zurücknehmen lässt, eine gespeicherte Datei auf ihre Schlagworte wartet (nachtrag.rs) oder in der Zwischenablage liegt, was aus einem Dialog kopiert wurde.
    readonly property Timer portalRuhe: Timer {
        property bool abgemeldet: false
        running: app.alsPortal && app.dialoge.length === 0 && app.fenster.length === 0 && app.pdfFenster.length === 0 && Auftragsliste.aktiv === 0
        repeat: true
        interval: abgemeldet ? 2000 : app.portal.ruhezeit()
        onTriggered: {
            if (app.portal.wartet())
                return
            if (abgemeldet)
                Qt.quit()
            else if (!Auftragsliste.kannRueckgaengig && !app.portal.ablageGehoertUns())
                app.portal.abmelden()
        }
    }

    function beendenWennFertig() {
        // Das Portal endet von selbst, wenn es lange nichts zu tun hat (portalRuhe)
        if (alsPortal)
            return
        // `--dialog`: erst wenn gewählt (oder abgebrochen) ist und nichts mehr läuft
        if (alsDialog) {
            if (dialogEnde >= 0 && Auftragsliste.aktiv === 0)
                Qt.exit(dialogEnde)
            return
        }
        if (fenster.length === 0 && pdfFenster.length === 0 && Auftragsliste.aktiv === 0)
            Qt.quit()
    }

    readonly property Connections auftraege: Connections {
        target: Auftragsliste
        function onAktivChanged() {
            app.beendenWennFertig()
        }
    }

    // Eine Rückfrage für alle Fenster, über dem Fenster, das den Auftrag gab
    readonly property Konfliktfenster konflikt: Konfliktfenster {
        app: app
    }

    // Das Passwort eines Archivs fragt das Fenster, das es braucht (Archivfrage.qml); ist es zu, fragt niemand mehr
    readonly property int archivfrage: Archivpasswort.frageNummer
    readonly property bool archivfrageVerwaist: archivfrage > 0
        && !fenster.concat(dialoge).some(f => f.gehoert(Archivpasswort.frageFenster))
    onArchivfrageVerwaistChanged: if (archivfrageVerwaist) Archivpasswort.abbrechen(archivfrage)

    readonly property Component vorlage: Component {
        Fenster {}
    }

    // Öffnet ein neues Fenster mit `ordner`; `markieren` wird darin ausgewählt
    function neuesFenster(ordner, markieren) {
        // Nach Strg+Q kann noch ein PDF-Fenster offen sein, das erst gespeichert werden will
        beendet = false
        const neu = vorlage.createObject(app, { app: app, start: ordner, markieren: markieren || [] })
        fenster = fenster.concat([neu])
        neu.show()
        neu.raise()
        neu.requestActivate()
        return neu
    }

    // PDF-Seiten (PdfFenster.qml), je Datei ein Fenster; ist sie schon offen, kommt ihres nach vorn. Sie gehören dem
    // Programm, nicht einem Fenster: Wer das Hauptfenster schließt, verliert nichts Ungespeichertes.
    property var pdfFenster: []
    readonly property Component pdfVorlage: Component {
        PdfFenster {
            id: pdfeines
            onVisibleChanged: {
                if (visible)
                    return
                app.pdfFenster = app.pdfFenster.filter(w => w !== pdfeines)
                Qt.callLater(destroy)
                app.beendenWennFertig()
            }
        }
    }
    function pdfBearbeiten(pfade, alsNeue) {
        const offen = alsNeue ? null : pdfFenster.find(w => w.original === pfade[0])
        if (offen) {
            offen.raise()
            offen.requestActivate()
            return
        }
        const w = pdfVorlage.createObject(app)
        pdfFenster = pdfFenster.concat([w])
        w.bearbeiten(pfade, alsNeue)
    }

    // Die Rückmeldung der Anmeldung bei nextrans oder nexpaper aus dem Browser (nextrans://connected?…): kein Ordner, sondern ans
    // Singleton, und die Einstellungen zeigen, wie es ausging
    function anmeldungAnnehmen(adresse) {
        if (adresse && adresse.startsWith("nextrans:"))
            Nextrans.rueckmeldung(adresse)
        else if (adresse && adresse.startsWith("nexpaper:"))
            Nexpaper.rueckmeldung(adresse)
        else
            return false
        const f = fenster.length > 0 ? fenster[fenster.length - 1] : neuesFenster(einstellungen.startordner)
        f.raise()
        f.requestActivate()
        f.einstellungenZeigen("Verbindungen")
        return true
    }

    readonly property Connections nextrans: Connections {
        target: Nextrans
        function onBrowser(adresse) {
            Qt.openUrlExternally(adresse)
        }
    }

    readonly property Connections nexpaper: Connections {
        target: Nexpaper
        function onBrowser(adresse) {
            Qt.openUrlExternally(adresse)
        }
    }

    readonly property Dienst dienst: Dienst {
        onZeigen: (ordner, markieren) => {
            if (!app.anmeldungAnnehmen(ordner))
                app.neuesFenster(ordner || app.einstellungen.startordner, markieren)
        }
    }

    readonly property Component dialogVorlage: Component {
        Dateidialog {}
    }

    // Die offenen Dialoge des Portals nach ihrer Nummer
    property var portalDialoge: ({})
    // Alle offenen Dialoge: Rückfragen ihrer Aufträge erscheinen über ihnen (Konfliktfenster.qml)
    property var dialoge: []
    // `--dialog`: womit das Programm endet, sobald der Dialog zu ist (-1: noch offen)
    property int dialogEnde: -1

    readonly property Portal portal: Portal {
        onAnfrage: (nummer, auftrag, eltern) => app.portalFragen(nummer, auftrag, eltern)
        onAbgemeldet: app.portalRuhe.abgemeldet = true
        onSchliessen: nummer => {
            const d = app.portalDialoge[nummer]
            if (d)
                d.abbrechen()
        }
    }

    function portalFragen(nummer, text, eltern) {
        const name = "nexplorer-dateiwahl-" + nummer
        const d = dialogVorlage.createObject(app, { app: app, auftrag: JSON.parse(text), objectName: name })
        portalDialoge[nummer] = d
        dialoge = dialoge.concat([d])
        d.fertig.connect(e => {
            delete app.portalDialoge[nummer]
            app.dialoge = app.dialoge.filter(x => x !== d)
            app.portal.antworten(nummer, e ? JSON.stringify(e) : "")
        })
        // Vor das Programm, das fragt; das geht nur, bevor das Fenster zu sehen ist
        if (eltern)
            portal.unterordnen(name, eltern)
        d.show()
        d.raise()
        d.requestActivate()
        // Zu spät: Der Dialog des Desktops hat schon übernommen (portal.rs, WARTEN)
        if (!portal.zeigen(nummer))
            d.abbrechen()
    }

    function dialogZeigen() {
        const auftrag = JSON.parse(Dateiwahl.befehlszeile())
        if (auftrag.fehler) {
            console.error(auftrag.fehler)
            Qt.exit(2)
            return
        }
        const d = dialogVorlage.createObject(app, { app: app, auftrag: auftrag })
        dialoge = [d]
        d.fertig.connect(e => {
            if (e)
                Dateiwahl.fertig(JSON.stringify(e))
            // Was im Dialog kopiert oder verschoben wurde, läuft erst zu Ende
            app.dialoge = []
            app.dialogEnde = e ? 0 : 1
            app.beendenWennFertig()
        })
        d.show()
        d.raise()
        d.requestActivate()
    }

    Component.onCompleted: {
        if (alsDialog) {
            dialogZeigen()
            return
        }
        if (alsPortal) {
            portal.starten()
            return
        }
        dienst.starten()
        Suchen.texterkennungEinstellen(JSON.stringify(einstellungen.texterkennung || []))
        const ort = dienst.startort()
        if (!alsDienst && !anmeldungAnnehmen(ort)) {
            const f = neuesFenster(ort || einstellungen.startordner)
            if (!einstellungen.standardGefragt)
                f.standardFragen()
        }
    }
}
