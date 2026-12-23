// Die Seitenleiste mit den Orten: Favoriten, Zuletzt verwendet, Cloud, Geräte, Netzwerk, intelligente Ordner,
// Schlagworte und die Sammelablage. Wie im Finder eine eigene, leicht abgesetzte Fläche (aus den Farben des Schemas: im
// dunklen etwas heller, im hellen etwas grauer). Gehört zu einem Fenster (Fenster.qml) oder zum Öffnen- und
// Speichern-Dialog (Dateidialog.qml); dort ohne Menüs, Ziehen und Ablegen, nur zum Hingehen.
//
// Was sie vom Fenster braucht: seite, einstellungen, app, geteilt, andere, melden(), geraetOeffnen(), netzOeffnen();
// im Fenster dazu, was die Menüs auslösen (einstellungenZeigen, netzNeu, netzBearbeiten, favoritBearbeiten,
// markeBearbeiten, intelligentBearbeiten, markeEntfernenFragen, netzEntfernenFragen, korbLeeren, neuerTab,
// geraetEinhaengen, geraetAushaengen, geraetAuswerfen, bereichAusblenden).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Rectangle {
    id: leiste

    required property var fenster
    // Im Dialog: keine Menüs, kein Ziehen und Ablegen
    property bool dialog: false

    color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.045))

    // Die Abschnitte sind Kennungen, so stehen sie auch in den Einstellungen (zugeklappt, ausgeblendet); wie sie in der
    // Oberfläche heißen, steht nur hier (auch für Einstellungsfenster.qml)
    component Bereichsnamen: QtObject {
        function anzeige(kennung) {
            switch (kennung) {
            case "Favoriten": return qsTr("Favoriten")
            case "Zuletzt verwendet": return qsTr("Zuletzt verwendet")
            case "Cloud": return qsTr("Cloud")
            case "Geräte": return qsTr("Geräte")
            case "Wechselmedien": return qsTr("Wechselmedien")
            case "Netzwerk": return qsTr("Netzwerk")
            case "Suchen": return qsTr("Intelligente Ordner")
            case "Schlagworte": return qsTr("Schlagworte")
            case "Ablage": return qsTr("Sammelablage")
            case "Offen in nexplorer": return qsTr("Offen in nexplorer")
            case "Letzte Speicherorte": return qsTr("Letzte Speicherorte")
            }
            return kennung || ""
        }
    }
    readonly property Bereichsnamen bereichsnamen: Bereichsnamen {}

    function bereichName(kennung) {
        return bereichsnamen.anzeige(kennung)
    }

    // ---- nextrans: die Schubladen des verbundenen Kontos (nextrans.rs) ----

    // Die Zeilen des Abschnitts: ohne Verbindung „Verbinden …“, sonst die Schubladen; fehlt die Liste, warum
    function nextransZeilen() {
        if (!Nextrans.verbunden)
            return [{ gruppe: "nextrans", ntVerbinden: true, name: qsTr("Verbinden …"),
                      bild: "qrc:/symbole/nextrans.svg", pfad: "" }]
        const liste = JSON.parse(Nextrans.liste()).map(s => Object.assign(s, {
            gruppe: "nextrans", schublade: s.nummer,
            unterzeile: s.eigen ? s.ablauf : Sprache.fuellen(s.recht === "read" ? qsTr("von %1, nur lesen · %2")
                                                                                : qsTr("von %1 · %2"),
                                                             [s.besitzer || "?", s.ablauf]) }))
        if (Nextrans.liste_fehler !== "")
            return [{ gruppe: "nextrans", ntFehler: true, name: liste.length > 0 ? qsTr("Nicht aktuell")
                                                                                 : qsTr("Nicht erreichbar"),
                      symbol: "cloud-off", fehler: Nextrans.liste_fehler, pfad: "" }].concat(liste)
        if (liste.length === 0)
            return [{ gruppe: "nextrans", ntLeer: true,
                      name: Nextrans.liste_laedt || Nextrans.stand === 0 ? qsTr("Wird geladen …")
                                                                         : qsTr("Keine Schubladen"),
                      symbol: Nextrans.darf_anlegen ? "plus" : "archive", pfad: "" }]
        return liste
    }

    // Die Liste nach einer Weile neu holen (Ablauf, Neues von anderen); und gleich beim Verbinden
    Timer {
        interval: 120000
        repeat: true
        running: !leiste.dialog && Nextrans.verbunden && fenster.einstellungen.ausgeblendet.indexOf("nextrans") < 0
        triggeredOnStart: true
        onTriggered: Nextrans.listeLaden()
    }
    Connections {
        target: Nextrans
        enabled: !leiste.dialog
        function onVerbundenChanged() {
            Nextrans.listeLaden()
        }
        // Etwas kam an: die Zahlen in der Liste stimmen nicht mehr
        function onFertig(fehler, anzahl) {
            Nextrans.listeLaden()
        }
        function onAngelegt(antwort) {
            if (!schubladeDialog.wartet)
                return
            schubladeDialog.wartet = false
            const a = JSON.parse(antwort)
            if (a.fehler) {
                fenster.melden(a.fehler, true)
                return
            }
            Nextrans.listeLaden()
            fenster.seite.modell.oeffnen("nextrans:/" + a.id)
            fenster.melden(qsTr("Schublade „%1“ angelegt.").arg(a.name || ""))
        }
        function onGeaendert(fehler, schublade) {
            if (!schubladeDialog.wartet)
                return
            schubladeDialog.wartet = false
            fenster.melden(fehler || schubladeDialog.erledigt, fehler !== "")
            // Eine gelöschte Schublade zeigt die Liste nicht weiter
            if (fehler === "" && schubladeDialog.art === "loeschen" && fenster.seite.modell.schublade === schublade)
                fenster.seite.modell.oeffnen("~")
            else if (fenster.seite.modell.schublade === schublade)
                fenster.seite.modell.neuLaden()
        }
        function onGastlink(adresse, fehler) {
            if (!schubladenMenue.holtLink)
                return
            schubladenMenue.holtLink = false
            if (fehler !== "") {
                fenster.melden(fehler, true)
                return
            }
            fenster.seite.modell.textKopieren(adresse)
            fenster.melden(qsTr("Link für Gäste kopiert: %1").arg(adresse))
        }
    }

    // Wem sie gehört, wie lange noch, was drin ist
    function schubladeBeschreibung(s) {
        const teile = [s.eigen ? qsTr("Meine Schublade")
                       : (s.recht === "read" ? qsTr("Von %1, nur zum Lesen")
                                             : qsTr("Von %1, zum Bearbeiten")).arg(s.besitzer || "?"),
                       s.ablauf, qsTr("1 Datei|%Ln Dateien", "", s.dateien)]
        if (s.neu > 0)
            teile.push(qsTr("1 neue|%Ln neue", "", s.neu))
        return teile.join(" · ")
    }

    function bereichUmschalten(name) {
        const e = fenster.einstellungen
        const zu = e.zugeklappt.filter(n => n !== name)
        if (zu.length === e.zugeklappt.length)
            zu.push(name)
        e.zugeklappt = zu
    }

    // Die Suche nach einem Schlagwort, wie man sie tippen würde: #Arbeit, #"Urlaub 2024"
    function schlagwortSuche(name) {
        return "#" + (/\s/.test(name) ? "\"" + name + "\"" : name)
    }

    // Alle Dateien mit diesem Schlagwort im Persönlichen Ordner
    function schlagwortZeigen(name) {
        const m = fenster.seite.modell
        if (m.ordner !== m.heim)
            m.oeffnen(m.heim)
        m.suchen(schlagwortSuche(name))
        fenster.seite.fokus()
    }

    // Eine gespeicherte Suche: in ihren Ordner und dort neu suchen
    function gesuchtZeigen(e) {
        const s = fenster.seite, m = s.modell
        if (m.ordner !== e.ordner || m.papierkorb)
            m.oeffnen(e.ordner)
        m.suchen(e.text)
        s.ursprung = e.ordner
        s.intelligent = e.gesucht || e.name || ""
        s.fokus()
    }

    // „Zuletzt verwendet“: eine besondere Suche (Ordnermodell), unabhängig vom Ordner
    function zuletztZeigen(art) {
        const m = fenster.seite.modell
        if (m.papierkorb)
            m.oeffnen(m.heim)
        m.suchen(art)
        fenster.seite.fokus()
    }

    function suchStelle(name) {
        return JSON.parse(Suchen.liste()).findIndex(s => s.name === name)
    }

    function markenStelle(name) {
        return JSON.parse(Schlagworte.liste()).findIndex(s => s.name === name)
    }

    function geraetName(g) {
        if (g.system)
            return qsTr("Systemlaufwerk")
        if (g.name)
            return g.name
        if (g.verschlossen)
            return qsTr("Verschlüsselt")
        return g.optisch ? qsTr("Disc") : g.wechselbar ? qsTr("Wechseldatenträger") : qsTr("Laufwerk")
    }

    // Die zweite Zeile eines Geräts: wie viel frei ist, sonst wie groß es ist
    function geraetPlatz(g) {
        if (g.apfel)
            return g.ort ? qsTr("Verbunden") : g.apfel === g.name ? qsTr("Zum Verbinden anklicken") : g.apfel
        const groesse = x => Qt.locale().formattedDataSize(x, x >= 1e11 && x < 1099511627776 ? 0 : 1)
        if (g.ort && g.gesamt > 0)
            return qsTr("%1 frei von %2").arg(groesse(g.frei)).arg(groesse(g.gesamt))
        return (g.ort ? "%1" : g.verschlossen ? qsTr("%1, gesperrt") : qsTr("%1, nicht eingehängt"))
            .arg(groesse(g.groesse))
    }

    function geraetBeschreibung(g) {
        if (g.apfel)
            return g.ort ? qsTr("Verbunden. nexplorer liest dort nur und ändert nichts.")
                         : qsTr("Ein Klick verbindet. nexplorer liest dort nur und ändert nichts.")
        const teile = []
        if (g.ort && g.gesamt > 0)
            teile.push(qsTr("%1 frei von %2").arg(Qt.locale().formattedDataSize(g.frei, 1))
                                              .arg(Qt.locale().formattedDataSize(g.gesamt, 1)))
        else if (g.verschlossen)
            teile.push(qsTr("Verschlüsselt und gesperrt, ein Klick fragt nach dem Passwort"))
        else if (!g.ort)
            teile.push(qsTr("Nicht eingehängt, ein Klick hängt es ein"))
        if (g.verschluesselt && !g.verschlossen)
            teile.push(qsTr("Verschlüsselt, gerade entsperrt"))
        teile.push([g.dateisystem === "crypto_LUKS" ? "LUKS" : g.dateisystem, g.geraet].filter(t => t).join(", "))
        return teile.join("\n")
    }

    // Wohin ein Ordner beim Ziehen in die Favoriten käme: vor diesen Pfad, "" ans Ende; null, solange nichts gezogen wird
    property var einfuegenVor: null

    // Pfade aus einer Ablage: Favoriten, die in der Leiste gezogen werden, sonst lokale Adressen
    function abgelegtePfade(ablage) {
        if (ablage.formats.indexOf("application/x-nexplorer-favorit") >= 0)
            return [ablage.getDataAsString("application/x-nexplorer-favorit")]
        return Array.from(Ablage.ausAdressen(Array.from(ablage.urls, u => u.toString())))
    }

    // In die Sammelablage gezogen: nur der Verweis, nichts wird bewegt (die Quelle soll nichts löschen)
    function zurAblage(ablage) {
        const pfade = abgelegtePfade(ablage).filter(p => p.startsWith("/"))
        if (pfade.length === 0) {
            ablage.accept(Qt.IgnoreAction)
            return
        }
        ablage.accept(Qt.LinkAction)
        const neu = Ablage.hinzufuegen(pfade)
        fenster.melden(neu === 0 ? qsTr("Schon in der Sammelablage.")
                       : qsTr("1 Element in der Sammelablage; zusammen %1.|%Ln Elemente in der Sammelablage; "
                              + "zusammen %1.", "", neu).arg(Ablage.anzahl))
    }

    // Ordner an die Stelle `vor` der Favoriten; Dateien gehen nicht
    function zuFavoriten(pfade, vor) {
        let dazu = 0
        for (const p of pfade)
            if (Favoriten.einreihen(p, vor || ""))
                dazu++
        if (dazu === 0)
            fenster.melden(qsTr("Nur Ordner können zu den Favoriten."))
        return dazu > 0
    }

    QQC2.ScrollView {
        anchors.fill: parent

        ListView {
            id: ortListe
            // Mit der Tabulatortaste: Pfeile wählen, Eingabe öffnet, Esc führt zur Liste zurück
            activeFocusOnTab: true
            keyNavigationEnabled: false
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Orte")
            property int gemerkt: 0
            // Eingeklappte Bereiche haben Zeilen ohne Höhe
            function gehe(von, schritt) {
                for (let i = von; i >= 0 && i < count; i += schritt) {
                    const z = model[i]
                    if (z.platzhalter !== true && fenster.einstellungen.zugeklappt.indexOf(z.gruppe) < 0) {
                        currentIndex = gemerkt = i
                        positionViewAtIndex(i, ListView.Contain)
                        return true
                    }
                }
                return false
            }
            onActiveFocusChanged: if (activeFocus && !gehe(Math.min(gemerkt, count - 1), 1)) gehe(count - 1, -1)
            onModelChanged: if (activeFocus) Qt.callLater(() => gehe(Math.min(gemerkt, count - 1), -1))
            // Esc gilt erst der Leiste, nicht dem Dialog drumherum (Dateidialog.qml, Tastenkürzel gehen sonst vor)
            Keys.onShortcutOverride: e => e.accepted = e.key === Qt.Key_Escape
            Keys.onPressed: e => {
                switch (e.key) {
                case Qt.Key_Down: gehe(currentIndex + 1, 1); break
                case Qt.Key_Up: gehe(currentIndex - 1, -1); break
                case Qt.Key_Home: gehe(0, 1); break
                case Qt.Key_End: gehe(count - 1, -1); break
                case Qt.Key_Escape: fenster.seite.fokus(); break
                case Qt.Key_Return:
                case Qt.Key_Enter:
                case Qt.Key_Space:
                    if (currentItem)
                        currentItem.clicked()
                    break
                default: return
                }
                e.accepted = true
            }
            // Favoriten, Zuletzt verwendet, Geräte und Wechselmedien, dann die Netzlaufwerke samt „hinzufügen“, die
            // gespeicherten Suchen und die Schlagworte
            model: {
                Geraete.stand
                Geraete.beschaeftigt
                Netzwerk.stand
                Schlagworte.stand
                Suchen.stand
                Favoriten.stand
                Ablage.stand
                Nextrans.stand
                Nextrans.verbunden
                Nextrans.liste_fehler
                Nextrans.darf_anlegen
                const feste = JSON.parse(Favoriten.liste()).map(o => Object.assign(o, { gruppe: "Favoriten", favorit: true }))
                const netz = JSON.parse(Netzwerk.liste()).map(n => Object.assign(n, { gruppe: "Netzwerk", netz: true }))
                const gesucht = JSON.parse(Suchen.liste()).map(s => ({ gruppe: "Suchen", gesucht: s.name,
                                                                      name: s.name, text: s.text, ordner: s.ordner,
                                                                      farbe: s.farbe, marke: s.symbol, pfad: "" }))
                const marken = JSON.parse(Schlagworte.liste()).map(s => ({ gruppe: "Schlagworte", schlagwort: s.name,
                                                                             name: s.name, farbe: s.farbe,
                                                                             marke: s.symbol || "tag", pfad: "" }))
                const zuletzt = [{ gruppe: "Zuletzt verwendet", zuletzt: "zuletzt:dateien", name: qsTr("Dateien"),
                                   symbol: "file-clock", pfad: "" },
                                 { gruppe: "Zuletzt verwendet", zuletzt: "zuletzt:orte", name: qsTr("Orte"),
                                   symbol: "folder-clock", pfad: "" }]
                // Die Ordner der Cloud-Dienste (Nextcloud, Synology Drive, Dropbox, OneDrive, rclone …), wie im Explorer
                const wolken = JSON.parse(Favoriten.cloud()).map(w => Object.assign(w, { gruppe: "Cloud", wolke: true,
                                                                                        symbol: "cloud" }))
                // Die Sammelablage; leer eine Zeile zum Hineinziehen
                const gesammelt = JSON.parse(Ablage.liste()).map(a => Object.assign(a, { gruppe: "Ablage", ablage: true,
                    symbol: a.ordnerZeile ? "folder" : "file" }))
                // Im Dialog ohne die leere Zeile: hineinziehen geht dort nicht
                const ablage = gesammelt.length > 0 || leiste.dialog ? gesammelt
                    : [{ gruppe: "Ablage", ablageLeer: true, name: qsTr("Hierher ziehen"), symbol: "inbox", pfad: "" }]
                const beschaeftigt = Geraete.beschaeftigt.split(",")
                const geraete = JSON.parse(Geraete.liste()).map(g => Object.assign(g, {
                    gruppe: g.wechselbar ? "Wechselmedien" : "Geräte", geraetZeile: true, pfad: g.ort,
                    name: leiste.geraetName(g),
                    symbol: g.apfel ? (g.apfel === "iPad" ? "tablet" : "smartphone") : g.verschlossen ? "lock-keyhole" : g.verschluesselt ? "lock-keyhole-open" : g.optisch ? "disc-3" : g.wechselbar ? "usb" : "hard-drive",
                    arbeitet: beschaeftigt.indexOf(g.geraet) >= 0 }))
                const aus = fenster.einstellungen.ausgeblendet
                const zeigen = (name, liste) => aus.indexOf(name) >= 0 ? [] : liste
                const sichtbar = geraete.filter(g => aus.indexOf("geraet:" + g.kennung) < 0)
                // Im Dialog: was nexplorer gerade zeigt, und wohin zuletzt gespeichert wurde
                const sprung = !leiste.dialog ? []
                    : fenster.offeneOrdner.map(o => ({ gruppe: "Offen in nexplorer", sprung: true, name: o.name, pfad: o.pfad,
                                                       symbol: "app-window" }))
                    .concat(fenster.letzteOrte.map(p => ({ gruppe: "Letzte Speicherorte", sprung: true,
                                                           name: p.split("/").pop() || "/", pfad: p, symbol: "folder-clock" })))
                return feste.concat(sprung, zeigen("Zuletzt verwendet", zuletzt), zeigen("Cloud", wolken),
                                    zeigen("Geräte", sichtbar.filter(g => !g.wechselbar)),
                                    zeigen("Wechselmedien", sichtbar.filter(g => g.wechselbar)),
                                    // Zuerst „Netzwerk“ zum Durchstöbern (wie Dolphins remote:/), dann die
                                    // Laufwerke; Hinzufügen steht als + in der Überschrift
                                    zeigen("Netzwerk", [{ gruppe: "Netzwerk", umgebung: true, name: qsTr("Netzwerk"),
                                                          symbol: "network", pfad: "" }].concat(netz)),
                                    zeigen("Suchen", gesucht), zeigen("Schlagworte", marken), zeigen("Ablage", ablage),
                                    // Die Schubladen von nextrans; im Dialog nicht (dort gäbe es nichts zu wählen)
                                    leiste.dialog ? [] : zeigen("nextrans", leiste.nextransZeilen()))
            }
            clip: true
            topMargin: Kirigami.Units.smallSpacing
            section.property: "gruppe"
            // Jeder Bereich mit einer kleinen grauen Überschrift, getrennt nur durch Abstand (wie im Finder); ein Klick
            // klappt ihn ein oder aus (gemerkt in den Einstellungen)
            section.delegate: QQC2.ItemDelegate {
                id: bereich
                required property string section
                readonly property bool erster: section === "Favoriten"
                readonly property bool zu: fenster.einstellungen.zugeklappt.indexOf(section) >= 0
                width: ListView.view.width
                topInset: erster ? 0 : Kirigami.Units.largeSpacing * 2
                topPadding: topInset + Kirigami.Units.smallSpacing
                bottomPadding: Math.round(Kirigami.Units.smallSpacing / 2)
                leftPadding: Kirigami.Units.largeSpacing * 2
                rightPadding: Kirigami.Units.largeSpacing * 2
                background: Item {}
                onClicked: leiste.bereichUmschalten(section)

                TapHandler {
                    enabled: !leiste.dialog
                    acceptedButtons: Qt.RightButton
                    onTapped: bereichMenue.zeigen(bereich.section)
                }
                DropArea {
                    anchors.fill: parent
                    enabled: !leiste.dialog && (bereich.section === "Ablage")
                    keys: ["text/uri-list"]
                    onEntered: ziehen => ziehen.accept(Qt.LinkAction)
                    onDropped: ablage => leiste.zurAblage(ablage)
                }
                DropArea {
                    anchors.fill: parent
                    enabled: !leiste.dialog && (bereich.erster)
                    keys: ["text/uri-list", "application/x-nexplorer-favorit"]
                    onEntered: ziehen => {
                        leiste.einfuegenVor = JSON.parse(Favoriten.liste()).map(f => f.pfad)[0] || ""
                        ziehen.accept(Qt.LinkAction)
                    }
                    onExited: leiste.einfuegenVor = null
                    onDropped: ablage => {
                        const vor = leiste.einfuegenVor
                        leiste.einfuegenVor = null
                        ablage.accept(leiste.zuFavoriten(leiste.abgelegtePfade(ablage), vor) ? Qt.LinkAction : Qt.IgnoreAction)
                    }
                }

                contentItem: RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    // Das Zeichen von nextrans vor dem Namen, wie im Teilen-Menü
                    Image {
                        visible: bereich.section === "nextrans"
                        source: visible ? "qrc:/symbole/nextrans.svg" : ""
                        sourceSize.width: Kirigami.Units.iconSizes.small
                        sourceSize.height: Kirigami.Units.iconSizes.small
                        Layout.preferredWidth: Math.round(Kirigami.Units.iconSizes.small * 0.85)
                        Layout.preferredHeight: Layout.preferredWidth
                        opacity: 0.8
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        text: leiste.bereichName(bereich.section)
                        elide: Text.ElideRight
                        font.weight: Font.DemiBold
                        font.pointSize: Kirigami.Theme.defaultFont.pointSize * 0.85
                        opacity: 0.7
                    }
                    // Sammelablage: alles auf einmal hierher bringen oder leeren
                    Symbolknopf {
                        visible: !leiste.dialog && bereich.section === "Ablage" && Ablage.anzahl > 0
                        icon.source: "image://symbol/ellipsis"
                        beschriftung: qsTr("Sammelablage")
                        implicitWidth: Kirigami.Units.iconSizes.small + Kirigami.Units.smallSpacing * 2
                        implicitHeight: implicitWidth
                        padding: Kirigami.Units.smallSpacing
                        focusPolicy: Qt.NoFocus
                        opacity: hovered ? 1 : 0.6
                        onClicked: ablageMenue.zeigen(null)
                    }
                    // nextrans: eine neue Schublade
                    Symbolknopf {
                        visible: !leiste.dialog && bereich.section === "nextrans" && Nextrans.verbunden && Nextrans.darf_anlegen
                        icon.source: "image://symbol/plus"
                        beschriftung: qsTr("Neue Schublade …")
                        implicitWidth: Kirigami.Units.iconSizes.small + Kirigami.Units.smallSpacing * 2
                        implicitHeight: implicitWidth
                        padding: Kirigami.Units.smallSpacing
                        focusPolicy: Qt.NoFocus
                        opacity: hovered ? 1 : 0.6
                        onClicked: schubladeDialog.zeigen("neu", null)
                    }
                    // Netzwerk: ein Laufwerk hinzufügen, gleich neben dem Pfeil
                    Symbolknopf {
                        visible: !leiste.dialog && bereich.section === "Netzwerk"
                        icon.source: "image://symbol/plus"
                        beschriftung: qsTr("Netzlaufwerk hinzufügen …")
                        implicitWidth: Kirigami.Units.iconSizes.small + Kirigami.Units.smallSpacing * 2
                        implicitHeight: implicitWidth
                        padding: Kirigami.Units.smallSpacing
                        focusPolicy: Qt.NoFocus
                        opacity: hovered ? 1 : 0.6
                        onClicked: fenster.netzNeu()
                    }
                    Symbol {
                        source: "image://symbol/" + (bereich.zu ? "chevron-right" : "chevron-down")
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        opacity: bereich.hovered || bereich.zu ? 0.6 : 0
                        Behavior on opacity { NumberAnimation { duration: Kirigami.Units.shortDuration } }
                    }
                }
            }
            delegate: QQC2.ItemDelegate {
                id: ort
                required property var modelData
                readonly property bool istPapierkorb: modelData.pfad === "trash:/"
                readonly property string ordner: fenster.seite.modell.ordner
                // Netzlaufwerke: auch Unterordner gehören dazu
                readonly property bool zu: fenster.einstellungen.zugeklappt.indexOf(modelData.gruppe) >= 0
                                           || modelData.platzhalter === true
                visible: !zu
                height: zu ? 0 : implicitHeight
                readonly property bool drin: modelData.umgebung ? fenster.seite.netzwerkOffen
                                             : fenster.seite.netzwerkOffen ? false
                                             : modelData.zuletzt ? fenster.seite.modell.suche === modelData.zuletzt
                                             : modelData.geraetZeile ? modelData.ort !== "" && !fenster.seite.modell.suche
                                               && (ordner === modelData.ort || (modelData.ort !== "/" && ordner.startsWith(modelData.ort + "/")))
                                             : modelData.gesucht
                                             ? fenster.seite.modell.suche === modelData.text
                                               && fenster.seite.modell.ordner === modelData.ordner
                                             : modelData.schlagwort
                                             ? fenster.seite.modell.suche === leiste.schlagwortSuche(modelData.schlagwort)
                                             : modelData.schublade ? ordner === modelData.pfad || ordner.startsWith(modelData.pfad + "/")
                                             : modelData.netz || modelData.wolke ? modelData.pfad !== ""
                                                              && (ordner === modelData.pfad || ordner.startsWith(modelData.pfad + "/"))
                                             : ordner === modelData.pfad && !fenster.seite.modell.suche
                readonly property bool haengt: drin && fenster.seite.modell.langsam
                // Der Favorit dahinter (für „unter mir einfügen“), "" beim letzten
                readonly property string naechster: {
                    if (!modelData.favorit)
                        return ""
                    const reihe = JSON.parse(Favoriten.liste()).map(f => f.pfad)
                    return reihe[reihe.indexOf(modelData.pfad) + 1] || ""
                }
                width: ListView.view.width
                leftInset: Kirigami.Units.largeSpacing
                rightInset: Kirigami.Units.largeSpacing
                topInset: 1
                bottomInset: 1
                leftPadding: leftInset + Kirigami.Units.largeSpacing
                topPadding: Kirigami.Units.smallSpacing + 2
                bottomPadding: Kirigami.Units.smallSpacing + 2
                background: Rectangle {
                    radius: Kirigami.Units.cornerRadius * 2
                    border.width: ort.ListView.isCurrentItem && ortListe.activeFocus ? 2 : 0
                    border.color: Kirigami.Theme.highlightColor
                    color: favAblage.hinein || markenAblage.containsDrag || schubladenAblage.containsDrag
                           ? Qt.alpha(Kirigami.Theme.highlightColor, 0.55)
                         : ort.drin ? Qt.alpha(Kirigami.Theme.highlightColor, ort.down ? 0.45 : 0.32)
                         : Qt.alpha(Kirigami.Theme.textColor, ort.down ? 0.12 : ort.hovered ? 0.06 : 0)
                    Behavior on color {
                        ColorAnimation { duration: Kirigami.Units.shortDuration }
                    }
                }
                contentItem: RowLayout {
                    spacing: Kirigami.Units.smallSpacing * 2
                    Symbol {
                        source: ort.icon.name || ort.icon.source
                        Layout.alignment: ort.modelData.geraetZeile || ort.modelData.unterzeile ? Qt.AlignTop : Qt.AlignVCenter
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        QQC2.Label {
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: ort.text
                            elide: Text.ElideRight
                        }
                        QQC2.Label {
                            visible: ort.modelData.geraetZeile === true || !!ort.modelData.unterzeile
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            text: !visible ? "" : ort.modelData.geraetZeile ? leiste.geraetPlatz(ort.modelData) : ort.modelData.unterzeile
                            elide: Text.ElideRight
                            font.pointSize: Kirigami.Theme.defaultFont.pointSize * 0.82
                            // Eine Schublade, die bald abläuft, sagt es in Rot
                            color: ort.modelData.bald === true ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                            opacity: ort.modelData.bald === true ? 0.9 : 0.7
                        }
                        // Wie voll
                        Rectangle {
                            visible: ort.modelData.geraetZeile === true && ort.modelData.ort !== "" && ort.modelData.gesamt > 0
                            Layout.fillWidth: true
                            Layout.topMargin: 2
                            implicitHeight: Math.max(3, Math.round(Kirigami.Units.smallSpacing * 0.75))
                            radius: height / 2
                            color: Qt.alpha(Kirigami.Theme.textColor, 0.13)
                            Rectangle {
                                readonly property real belegt: ort.modelData.gesamt > 0
                                    ? 1 - ort.modelData.frei / ort.modelData.gesamt : 0
                                width: Math.round(parent.width * Math.max(0, Math.min(1, belegt)))
                                height: parent.height
                                radius: parent.radius
                                color: belegt > 0.9 ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.highlightColor
                            }
                        }
                    }
                }
                // Favoriten mit eigenem Ordnersymbol: dessen Lucide-Symbol in der Ordnerfarbe, sonst das Bild selbst
                icon.source: modelData.schlagwort || modelData.gesucht ? "image://symbol/" + modelData.marke + "/" + modelData.farbe.slice(1)
                           : modelData.bild ? modelData.bild
                           : modelData.themenname ? ""
                           : "image://symbol/" + modelData.symbol + (modelData.farbe ? "/" + modelData.farbe.slice(1) : "")
                icon.name: modelData.themenname || ""
                icon.width: Kirigami.Units.iconSizes.small
                icon.height: Kirigami.Units.iconSizes.small
                text: modelData.name
                opacity: modelData.fehlt || modelData.ablageLeer || modelData.ntLeer || modelData.ntFehler ? 0.7
                       : favZiehen.active ? 0.5
                       : modelData.geraetZeile && !modelData.ort ? 0.75 : 1
                rightPadding: rightInset + (auswerfenKnopf.visible || geraetArbeitet.visible
                              ? auswerfenKnopf.width + Kirigami.Units.smallSpacing : ort.modelData.netz ? Kirigami.Units.largeSpacing * 2
                              : Kirigami.Units.largeSpacing)

                // Favoriten an eine andere Stelle ziehen (eigene Daten, damit sie nichts in Ordnern auslösen)
                DragHandler {
                    id: favZiehen
                    enabled: !leiste.dialog && (ort.modelData.favorit === true)
                    target: null
                    onActiveChanged: if (!active) leiste.einfuegenVor = null
                }
                Drag.active: favZiehen.active
                Drag.dragType: Drag.Automatic
                Drag.supportedActions: Qt.MoveAction
                Drag.mimeData: ({ "application/x-nexplorer-favorit": ort.modelData.pfad || "" })
                Drag.imageSource: "image://symbol/" + (ort.modelData.symbol || "folder")
                Drag.imageSourceSize: Qt.size(Kirigami.Units.iconSizes.medium, Kirigami.Units.iconSizes.medium)

                // Wo ein Ordner landet: an den Rändern zwischen die Favoriten, in der Mitte in den Ordner hinein
                // (beim Papierkorb: hineinwerfen)
                DropArea {
                    id: favAblage
                    property bool hinein: false
                    anchors.fill: parent
                    enabled: ort.modelData.favorit === true
                    keys: ["text/uri-list", "application/x-nexplorer-favorit"]
                    function stelle(ziehen) {
                        // Im Dialog bleiben die Favoriten, wie sie sind: Dateien kommen nur in den Ordner hinein
                        if (leiste.dialog) {
                            hinein = !ort.modelData.fehlt && ziehen.formats.indexOf("text/uri-list") >= 0
                            leiste.einfuegenVor = null
                            return
                        }
                        const favorit = ziehen.formats.indexOf("application/x-nexplorer-favorit") >= 0
                        const rand = favorit || ort.modelData.fehlt ? height / 2 : height / 4
                        hinein = ziehen.y >= rand && ziehen.y <= height - rand
                        leiste.einfuegenVor = hinein ? null : ziehen.y < rand ? ort.modelData.pfad : ort.naechster
                    }
                    onEntered: ziehen => {
                        stelle(ziehen)
                        if (leiste.dialog && !hinein)
                            ziehen.accepted = false
                        else
                            ziehen.accept(hinein ? Qt.CopyAction : Qt.LinkAction)
                    }
                    onPositionChanged: ziehen => stelle(ziehen)
                    onExited: {
                        hinein = false
                        leiste.einfuegenVor = null
                    }
                    onDropped: ablage => {
                        const vor = leiste.einfuegenVor
                        const rein = hinein
                        hinein = false
                        leiste.einfuegenVor = null
                        if (!rein && leiste.dialog) {
                            ablage.accept(Qt.IgnoreAction)
                            return
                        }
                        if (!rein) {
                            ablage.accept(leiste.zuFavoriten(leiste.abgelegtePfade(ablage), vor) ? Qt.LinkAction : Qt.IgnoreAction)
                            return
                        }
                        const uris = Array.from(ablage.urls, u => u.toString()).filter(u => u.startsWith("file:"))
                        if (uris.length === 0) {
                            ablage.accept(Qt.IgnoreAction)
                            return
                        }
                        // „kopiert“ an die Quelle, damit sie nichts selbst löscht; die Arbeit machen wir
                        ablage.accept(Qt.CopyAction)
                        if (ort.istPapierkorb)
                            fenster.seite.modell.wegwerfenAdressen(uris)
                        else
                            fenster.seite.liste.ablegenFragen(uris, ort.modelData.pfad)
                    }
                }
                // Die Stelle, an die ein gezogener Ordner käme
                Rectangle {
                    readonly property bool oben: leiste.einfuegenVor !== null && ort.modelData.favorit === true
                                                 && leiste.einfuegenVor === ort.modelData.pfad
                    readonly property bool unten: leiste.einfuegenVor === "" && ort.modelData.favorit === true
                                                  && ort.naechster === ""
                    visible: oben || unten
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.leftMargin: Kirigami.Units.largeSpacing
                    anchors.rightMargin: Kirigami.Units.largeSpacing
                    y: oben ? -height / 2 : parent.height - height / 2
                    height: 2
                    radius: 1
                    color: Kirigami.Theme.highlightColor
                    z: 2
                }
                onClicked: {
                    if (!modelData.umgebung)
                        fenster.seite.netzwerkOffen = false
                    if (modelData.umgebung)
                        fenster.seite.netzwerkZeigen()
                    else if (modelData.zuletzt)
                        leiste.zuletztZeigen(modelData.zuletzt)
                    else if (modelData.geraetZeile)
                        fenster.geraetOeffnen(modelData)
                    else if (modelData.gesucht)
                        leiste.gesuchtZeigen(modelData)
                    else if (modelData.schlagwort)
                        leiste.schlagwortZeigen(modelData.schlagwort)
                    else if (modelData.netz)
                        fenster.netzOeffnen(modelData)
                    else if (modelData.ntVerbinden)
                        fenster.einstellungenZeigen("Verbindungen")
                    else if (modelData.ntFehler) {
                        fenster.melden("nextrans: " + modelData.fehler)
                        Nextrans.listeLaden()
                    }
                    else if (modelData.ntLeer) {
                        if (Nextrans.darf_anlegen)
                            schubladeDialog.zeigen("neu", null)
                    }
                    else if (modelData.ablageLeer)
                        fenster.melden(qsTr("Dateien und Ordner hierher ziehen oder über Rechtsklick › Zur "
                                            + "Sammelablage: Sie bleiben, wo sie sind, bis man sie gesammelt woanders "
                                            + "hinbringt."))
                    else if (modelData.ablage) {
                        if (modelData.fehlt)
                            fenster.melden(qsTr("„%1“ gibt es dort nicht mehr.").arg(modelData.name))
                        else
                            fenster.seite.modell.zeigen(modelData.ordner, [modelData.pfad])
                    }
                    else if (modelData.fehlt)
                        fenster.melden(qsTr("„%1“ gibt es nicht (mehr). Rechtsklick entfernt den "
                                            + "Favoriten.").arg(modelData.pfad))
                    else {
                        fenster.seite.modell.oeffnen(modelData.pfad)
                        fenster.seite.fokus()
                    }
                }

                QQC2.ToolTip.visible: hovered && (modelData.netz === true || modelData.geraetZeile === true
                                                  || modelData.wolke === true || modelData.ablage === true
                                                  || modelData.sprung === true
                                                  || modelData.schublade !== undefined || modelData.ntFehler === true
                                                  || modelData.ntVerbinden === true)
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                QQC2.ToolTip.text: modelData.schublade !== undefined ? leiste.schubladeBeschreibung(modelData)
                                 : modelData.ntFehler ? qsTr("%1 Klick versucht es noch einmal.").arg(modelData.fehler)
                                 : modelData.ntVerbinden ? qsTr("nextrans unter Einstellungen › Verbindungen verbinden")
                                 : modelData.ablage || modelData.sprung ? modelData.pfad
                                 : modelData.wolke ? modelData.dienst + " · " + modelData.pfad
                                 : modelData.geraetZeile ? leiste.geraetBeschreibung(modelData)
                                 : ort.haengt ? qsTr("Antwortet nicht") : modelData.fehler || modelData.adresse || ""

                // Geräte: auswerfen, und ob gerade daran gearbeitet wird (Symbolknopf: der KDE-Stil fände das eigene
                // Symbol in einem gewöhnlichen Werkzeugknopf nicht)
                Symbolknopf {
                    id: auswerfenKnopf
                    zurueckgeben: () => fenster.seite.fokus()
                    visible: !leiste.dialog && ort.modelData.geraetZeile === true && ort.modelData.wechselbar
                             && !ort.modelData.arbeitet
                    anchors.right: parent.right
                    anchors.rightMargin: ort.rightInset + Kirigami.Units.smallSpacing
                    anchors.verticalCenter: parent.verticalCenter
                    icon.source: "image://symbol/eject"
                    beschriftung: qsTr("Auswerfen (danach kann man es abziehen)")
                    opacity: ort.hovered || hovered ? 1 : 0.7
                    onClicked: fenster.geraetAuswerfen(ort.modelData)
                }
                QQC2.BusyIndicator {
                    id: geraetArbeitet
                    visible: ort.modelData.arbeitet === true
                    running: visible
                    anchors.right: parent.right
                    anchors.rightMargin: ort.rightInset + Kirigami.Units.smallSpacing
                    anchors.verticalCenter: parent.verticalCenter
                    width: auswerfenKnopf.width
                    height: width
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.geraetZeile === true)
                    onTapped: geraetMenue.zeigen(ort.modelData)
                }

                // Ampel: grün verbunden, gelb verbindet, rot Fehler oder hängt
                Rectangle {
                    visible: ort.modelData.netz === true && (ort.haengt || ort.modelData.zustand !== "getrennt")
                    width: Math.round(Kirigami.Units.smallSpacing * 1.75)
                    height: width
                    radius: width / 2
                    anchors.right: parent.right
                    anchors.rightMargin: ort.rightInset + Kirigami.Units.largeSpacing
                    anchors.verticalCenter: parent.verticalCenter
                    color: ort.haengt || ort.modelData.zustand === "fehler" ? Kirigami.Theme.negativeTextColor
                         : ort.modelData.zustand === "verbindet" ? Kirigami.Theme.neutralTextColor
                         : Kirigami.Theme.positiveTextColor
                    SequentialAnimation on opacity {
                        running: ort.modelData.zustand === "verbindet"
                        loops: Animation.Infinite
                        NumberAnimation { to: 0.25; duration: 500 }
                        NumberAnimation { to: 1; duration: 500 }
                        onRunningChanged: if (!running) parent.opacity = 1
                    }
                }

                // Rechtsklick auf ein eingerichtetes Netzlaufwerk
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && ort.modelData.netz === true
                    onTapped: netzMenue.zeigen(ort.modelData)
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.schlagwort !== undefined)
                    onTapped: markenMenue.zeigen(ort.modelData)
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.gesucht !== undefined)
                    onTapped: suchMenue.zeigen(ort.modelData)
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.favorit === true || ort.modelData.wolke === true)
                    onTapped: favMenue.zeigen(ort.modelData)
                }
                // Mittlere Maustaste: Favorit oder Gerät in einem neuen Tab
                TapHandler {
                    acceptedButtons: Qt.MiddleButton
                    enabled: !leiste.dialog && ((ort.modelData.favorit === true && !ort.modelData.fehlt)
                                                || ort.modelData.wolke === true || !!ort.modelData.ort
                                                || ort.modelData.schublade !== undefined)
                    onTapped: fenster.neuerTab(ort.modelData.favorit === true || ort.modelData.wolke === true
                                               || ort.modelData.schublade !== undefined
                                               ? ort.modelData.pfad : ort.modelData.ort, null, false)
                }

                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.ablage === true)
                    onTapped: ablageMenue.zeigen(ort.modelData)
                }
                TapHandler {
                    acceptedButtons: Qt.RightButton
                    enabled: !leiste.dialog && (ort.modelData.schublade !== undefined)
                    onTapped: schubladenMenue.zeigen(ort.modelData)
                }
                // Auf eine Schublade gezogen: hineinlegen (hochladen), wenn man darf
                DropArea {
                    id: schubladenAblage
                    anchors.fill: parent
                    enabled: !leiste.dialog && ort.modelData.schublade !== undefined && ort.modelData.recht !== "read"
                    keys: ["text/uri-list"]
                    onEntered: ziehen => ziehen.accept(Qt.CopyAction)
                    onDropped: ablegen => {
                        const uris = Array.from(ablegen.urls, u => u.toString()).filter(u => u.startsWith("file:"))
                        if (uris.length === 0) {
                            ablegen.accept(Qt.IgnoreAction)
                            return
                        }
                        // „kopiert“: Die Quelle behält alles
                        ablegen.accept(Qt.CopyAction)
                        fenster.seite.modell.ablegen(uris, ort.modelData.pfad, false)
                    }
                }
                // Aus der Sammelablage herausziehen: dieser Eintrag (wie aus der Dateiliste, mit allen Zielen)
                DragHandler {
                    enabled: !leiste.dialog && (ort.modelData.ablage === true && !ort.modelData.fehlt)
                    target: null
                    onActiveChanged: if (active) {
                        const aktion = fenster.seite.modell.ziehen([ort.modelData.pfad])
                        // Verschoben: Er liegt nicht mehr dort, wo die Ablage ihn kennt
                        if (aktion === Qt.MoveAction)
                            Ablage.aufraeumen()
                    }
                }
                DropArea {
                    anchors.fill: parent
                    enabled: !leiste.dialog && (ort.modelData.ablage === true || ort.modelData.ablageLeer === true)
                    keys: ["text/uri-list"]
                    onEntered: ziehen => ziehen.accept(Qt.LinkAction)
                    onDropped: ablage => leiste.zurAblage(ablage)
                }

                // Auf ein Schlagwort gezogen: die Dateien bekommen es
                DropArea {
                    id: markenAblage
                    anchors.fill: parent
                    enabled: !leiste.dialog && (ort.modelData.schlagwort !== undefined)
                    keys: ["text/uri-list"]
                    onEntered: ziehen => ziehen.accept(Qt.LinkAction)
                    onDropped: ablegen => {
                        const pfade = Ablage.ausAdressen(Array.from(ablegen.urls, u => u.toString()))
                        if (pfade.length === 0) {
                            ablegen.accept(Qt.IgnoreAction)
                            return
                        }
                        // Nichts wird bewegt; die Quelle soll nichts löschen
                        ablegen.accept(Qt.LinkAction)
                        fenster.seite.modell.schlagwort(pfade, ort.modelData.schlagwort, true)
                    }
                }

            }

            // Ein Eintrag der Sammelablage (`eintrag`) oder, ohne, alle zusammen
            Menue {
                id: ablageMenue
                property var eintrag: null
                readonly property string ziel: fenster.seite.modell.ordner
                readonly property bool hierher: ziel.startsWith("/") && !fenster.seite.modell.papierkorb
                                                && fenster.seite.modell.archiv === ""
                                               && !fenster.seite.modell.suche
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                function pfade() {
                    return eintrag ? [eintrag.pfad] : Array.from(Ablage.pfade())
                }
                function bringen(verschieben) {
                    const p = pfade()
                    // Was danach nicht mehr dort liegt, nimmt die Ablage heraus, wenn die Aufträge fertig sind
                    fenster.seite.modell.ablegen(Ablage.adressen(p), ziel, verschieben)
                }
                Menuepunkt {
                    text: qsTr("Im Ordner zeigen")
                    icon.source: "image://symbol/folder-open"
                    visible: ablageMenue.eintrag !== null
                    height: visible ? implicitHeight : 0
                    enabled: ablageMenue.eintrag !== null && !ablageMenue.eintrag.fehlt
                    onTriggered: fenster.seite.modell.zeigen(ablageMenue.eintrag.ordner, [ablageMenue.eintrag.pfad])
                }
                Menuepunkt {
                    text: ablageMenue.eintrag ? qsTr("Hierher kopieren")
                                              : qsTr("Alle %1 hierher kopieren").arg(Ablage.anzahl)
                    icon.source: "image://symbol/copy"
                    enabled: ablageMenue.hierher && (ablageMenue.eintrag === null || !ablageMenue.eintrag.fehlt)
                    onTriggered: ablageMenue.bringen(false)
                }
                Menuepunkt {
                    text: ablageMenue.eintrag ? qsTr("Hierher verschieben")
                                              : qsTr("Alle %1 hierher verschieben").arg(Ablage.anzahl)
                    icon.source: "image://symbol/folder-input"
                    enabled: ablageMenue.hierher && (ablageMenue.eintrag === null || !ablageMenue.eintrag.fehlt)
                    onTriggered: ablageMenue.bringen(true)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: ablageMenue.eintrag ? qsTr("Aus der Sammelablage nehmen") : qsTr("Sammelablage leeren")
                    icon.source: "image://symbol/x"
                    onTriggered: ablageMenue.eintrag ? Ablage.entfernen([ablageMenue.eintrag.pfad]) : Ablage.leeren()
                }
            }

            // Rechtsklick auf eine Schublade
            Menue {
                id: schubladenMenue
                property var eintrag: ({})
                property bool holtLink: false
                readonly property bool eigen: eintrag.eigen === true
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: qsTr("Öffnen")
                    icon.source: "image://symbol/folder-open"
                    onTriggered: fenster.seite.modell.oeffnen(schubladenMenue.eintrag.pfad)
                }
                Menuepunkt {
                    text: qsTr("In neuem Tab öffnen")
                    icon.source: "image://symbol/plus"
                    onTriggered: fenster.neuerTab(schubladenMenue.eintrag.pfad, null, false)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Link für Gäste kopieren")
                    icon.source: "image://symbol/link"
                    visible: schubladenMenue.eigen
                    onTriggered: {
                        schubladenMenue.holtLink = true
                        Nextrans.gastlinkHolen(schubladenMenue.eintrag.nummer)
                    }
                }
                Menuepunkt {
                    text: qsTr("In nextrans öffnen")
                    icon.source: "qrc:/symbole/nextrans.svg"
                    onTriggered: Qt.openUrlExternally(Nextrans.schubladeAdresse(schubladenMenue.eintrag.nummer))
                }
                Menuetrenner {
                    visible: schubladenMenue.eigen
                }
                Menuepunkt {
                    text: qsTr("Umbenennen …")
                    icon.source: "image://symbol/pencil"
                    visible: schubladenMenue.eigen
                    enabled: Nextrans.darf_anlegen
                    onTriggered: schubladeDialog.zeigen("umbenennen", schubladenMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Verlängern …")
                    icon.source: "image://symbol/calendar-clock"
                    visible: schubladenMenue.eigen && schubladenMenue.eintrag.dauerhaft !== true
                    enabled: Nextrans.darf_anlegen
                    onTriggered: schubladeDialog.zeigen("verlaengern", schubladenMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Schublade löschen …")
                    icon.source: "image://symbol/circle-x"
                    visible: schubladenMenue.eigen
                    enabled: Nextrans.darf_anlegen
                    onTriggered: schubladeDialog.zeigen("loeschen", schubladenMenue.eintrag)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Liste neu laden")
                    icon.source: "image://symbol/refresh-cw"
                    onTriggered: Nextrans.listeLaden()
                }
            }

            // Neue Schublade, umbenennen, verlängern, löschen
            Frage {
                id: schubladeDialog
                zeichen: art === "loeschen" ? "trash-2" : art === "umbenennen" ? "pencil" : art === "verlaengern" ? "clock" : "archive"
                gefahr: art === "loeschen"
                // neu, umbenennen, verlaengern, loeschen
                property string art: "neu"
                property var eintrag: null
                // Eine Antwort von nextrans steht aus (angelegt, geaendert)
                property bool wartet: false
                // Was die Statuszeile danach sagt
                property string erledigt: ""
                readonly property var dauern: [1, 7, 30, 90]
                function zeigen(a, e) {
                    art = a
                    eintrag = e
                    schubladeName.text = a === "umbenennen" ? e.name : ""
                    schubladeDauer.currentIndex = 1
                    open()
                }
                titel: art === "neu" ? qsTr("Neue Schublade") : art === "umbenennen" ? qsTr("Schublade umbenennen")
                     : art === "verlaengern" ? qsTr("„%1“ verlängern").arg(eintrag ? eintrag.name : "")
                     : qsTr("Schublade löschen?")
                text: (art === "loeschen" && eintrag
                          ? qsTr("„%1“ wird samt einer Datei gelöscht, für alle, mit denen sie geteilt ist. Das lässt "
                                 + "sich nicht rückgängig machen.|„%1“ wird samt %Ln Dateien gelöscht, für alle, mit "
                                 + "denen sie geteilt ist. Das lässt sich nicht rückgängig "
                                 + "machen.", "", eintrag.dateien).arg(eintrag.name)
                          : art === "verlaengern" && eintrag
                          ? qsTr("Jetzt: %1. Die neue Zeit zählt ab jetzt.").arg(eintrag.ablauf) : "")
                onOpened: {
                    if (schubladeName.visible) {
                        schubladeName.forceActiveFocus()
                        schubladeName.selectAll()
                    }
                }
                function ausfuehren() {
                    const name = schubladeName.text.trim()
                    if (schubladeName.visible && name === "")
                        return
                    const tage = dauern[schubladeDauer.currentIndex] || 7
                    wartet = true
                    if (art === "neu")
                        Nextrans.neueSchublade(name, tage)
                    else if (art === "umbenennen") {
                        erledigt = qsTr("Schublade heißt jetzt „%1“.").arg(name)
                        Nextrans.schubladeUmbenennen(eintrag.nummer, name)
                    } else if (art === "verlaengern") {
                        erledigt = qsTr("„%1“ läuft jetzt in einem Tag ab.|„%1“ läuft jetzt in %Ln Tagen ab.", "", tage)
                                   .arg(eintrag.name)
                        Nextrans.verlaengern(eintrag.nummer, tage)
                    } else {
                        erledigt = qsTr("„%1“ ist gelöscht.").arg(eintrag.name)
                        Nextrans.schubladeLoeschen(eintrag.nummer)
                    }
                    close()
                }
                ColumnLayout {
                    visible: schubladeDialog.art !== "loeschen"
                    QQC2.TextField {
                        id: schubladeName
                        visible: schubladeDialog.art === "neu" || schubladeDialog.art === "umbenennen"
                        Layout.fillWidth: true
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 18
                        placeholderText: qsTr("Name")
                        onAccepted: schubladeDialog.ausfuehren()
                    }
                    RowLayout {
                        visible: schubladeDialog.art === "neu" || schubladeDialog.art === "verlaengern"
                        QQC2.Label {
                            text: schubladeDialog.art === "neu" ? qsTr("Läuft ab nach") : qsTr("Läuft ab in")
                        }
                        QQC2.ComboBox {
                            id: schubladeDauer
                            model: schubladeDialog.dauern.map(t => qsTr("1 Tag|%Ln Tagen", "", t))
                        }
                    }
                }
                knoepfe: [
                    Kirigami.Action {
                        text: schubladeDialog.art === "neu" ? qsTr("Anlegen")
                            : schubladeDialog.art === "umbenennen" ? qsTr("Umbenennen")
                            : schubladeDialog.art === "verlaengern" ? qsTr("Verlängern") : qsTr("Endgültig löschen")
                        icon.source: "image://symbol/" + (schubladeDialog.art === "loeschen" ? "circle-x" : "check")
                        enabled: !schubladeName.visible || schubladeName.text.trim() !== ""
                        onTriggered: schubladeDialog.ausfuehren()
                    },
                    Kirigami.Action {
                        text: qsTr("Abbrechen")
                        icon.source: "image://symbol/x"
                        onTriggered: schubladeDialog.close()
                    }
                ]
            }

            Menue {
                id: bereichMenue
                property string bereich: ""
                // Ausgeblendete Geräte (Kennungen), die wieder erscheinen können
                property var versteckt: []
                function zeigen(name) {
                    bereich = name
                    versteckt = name === "Geräte" || name === "Wechselmedien"
                        ? fenster.einstellungen.ausgeblendet.filter(a => a.startsWith("geraet:")) : []
                    popup()
                }
                Menuepunkt {
                    text: qsTr("Ausgeblendete Geräte wieder zeigen (%1)").arg(bereichMenue.versteckt.length)
                    icon.source: "image://symbol/eye"
                    visible: bereichMenue.versteckt.length > 0
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.einstellungen.ausgeblendet =
                        fenster.einstellungen.ausgeblendet.filter(a => !a.startsWith("geraet:"))
                }
                Menuepunkt {
                    text: qsTr("Abschnitt „%1“ ausblenden").arg(leiste.bereichName(bereichMenue.bereich))
                    icon.source: "image://symbol/eye-off"
                    visible: bereichMenue.bereich !== "Favoriten"
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.bereichAusblenden(bereichMenue.bereich)
                }
                Menuepunkt {
                    text: qsTr("Seitenleiste einrichten …")
                    icon.source: "image://symbol/settings"
                    onTriggered: fenster.einstellungenZeigen("Seitenleiste")
                }
            }

            Menue {
                id: favMenue
                property var eintrag: ({})
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: qsTr("Öffnen")
                    icon.source: "image://symbol/folder-open"
                    enabled: !favMenue.eintrag.fehlt
                    onTriggered: {
                        fenster.seite.modell.oeffnen(favMenue.eintrag.pfad)
                        fenster.seite.fokus()
                    }
                }
                Menuepunkt {
                    text: qsTr("In neuem Tab öffnen")
                    icon.source: "image://symbol/square-plus"
                    enabled: !favMenue.eintrag.fehlt
                    onTriggered: fenster.neuerTab(favMenue.eintrag.pfad, null, false)
                }
                Menuepunkt {
                    text: qsTr("In neuem Fenster öffnen")
                    icon.source: "image://symbol/app-window"
                    enabled: !favMenue.eintrag.fehlt
                    onTriggered: fenster.app.neuesFenster(favMenue.eintrag.pfad)
                }
                Menuepunkt {
                    text: qsTr("Im anderen Bereich öffnen")
                    icon.source: "image://symbol/columns-2"
                    visible: fenster.geteilt
                    height: visible ? implicitHeight : 0
                    enabled: !favMenue.eintrag.fehlt
                    onTriggered: fenster.andere.modell.oeffnen(favMenue.eintrag.pfad)
                }
                // Wie in Dolphin und im Finder: den Papierkorb gleich hier leeren
                Menuepunkt {
                    text: qsTr("Papierkorb leeren …")
                    icon.source: "image://symbol/trash"
                    visible: favMenue.eintrag.pfad === "trash:/"
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.korbLeeren()
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Bearbeiten …")
                    icon.source: "image://symbol/pencil"
                    visible: !favMenue.eintrag.wolke
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.favoritBearbeiten(favMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Aus den Favoriten entfernen")
                    icon.source: "image://symbol/star-off"
                    visible: !favMenue.eintrag.wolke
                    height: visible ? implicitHeight : 0
                    onTriggered: Favoriten.entfernen(favMenue.eintrag.pfad)
                }
                // Cloud-Ordner stehen von selbst da; als Favorit lassen sie sich umbenennen und umsortieren
                Menuepunkt {
                    text: qsTr("Zu den Favoriten hinzufügen")
                    icon.source: "image://symbol/star"
                    visible: favMenue.eintrag.wolke === true
                    height: visible ? implicitHeight : 0
                    onTriggered: leiste.zuFavoriten([favMenue.eintrag.pfad], "")
                }
                Menuepunkt {
                    text: qsTr("Seitenleiste einrichten …")
                    icon.source: "image://symbol/settings"
                    onTriggered: fenster.einstellungenZeigen("Seitenleiste")
                }
            }

            Menue {
                id: geraetMenue
                property var eintrag: ({})
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: geraetMenue.eintrag.ort ? qsTr("Öffnen")
                        : geraetMenue.eintrag.apfel ? qsTr("Verbinden und öffnen")
                        : geraetMenue.eintrag.verschlossen ? qsTr("Entsperren und öffnen")
                        : qsTr("Einhängen und öffnen")
                    icon.source: "image://symbol/folder-open"
                    enabled: !geraetMenue.eintrag.arbeitet
                    onTriggered: fenster.geraetOeffnen(geraetMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("In neuem Tab öffnen")
                    icon.source: "image://symbol/square-plus"
                    visible: !!geraetMenue.eintrag.ort
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.neuerTab(geraetMenue.eintrag.ort, null, false)
                }
                Menuepunkt {
                    text: qsTr("In neuem Fenster öffnen")
                    icon.source: "image://symbol/app-window"
                    visible: !!geraetMenue.eintrag.ort
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.app.neuesFenster(geraetMenue.eintrag.ort)
                }
                Menuepunkt {
                    text: qsTr("Im anderen Bereich öffnen")
                    icon.source: "image://symbol/columns-2"
                    visible: fenster.geteilt && !!geraetMenue.eintrag.ort
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.andere.modell.oeffnen(geraetMenue.eintrag.ort)
                }
                Menuepunkt {
                    text: qsTr("Fotos importieren …")
                    icon.source: "image://symbol/import"
                    visible: !!geraetMenue.eintrag.fotos
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.fotosImportieren(geraetMenue.eintrag)
                }
                Menuetrenner {
                    visible: !geraetMenue.eintrag.system && !geraetMenue.eintrag.apfel
                    height: visible ? implicitHeight : 0
                }
                Menuepunkt {
                    text: geraetMenue.eintrag.ort ? (geraetMenue.eintrag.verschluesselt ? qsTr("Aushängen und sperren")
                                                                                        : qsTr("Aushängen"))
                          : geraetMenue.eintrag.verschlossen ? qsTr("Entsperren") : qsTr("Einhängen")
                    icon.source: "image://symbol/" + (geraetMenue.eintrag.ort ? "circle-stop" : "hard-drive-download")
                    visible: !geraetMenue.eintrag.system && !geraetMenue.eintrag.apfel
                    height: visible ? implicitHeight : 0
                    enabled: !geraetMenue.eintrag.arbeitet
                    onTriggered: geraetMenue.eintrag.ort ? fenster.geraetAushaengen(geraetMenue.eintrag)
                                                         : fenster.geraetEinhaengen(geraetMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Auswerfen")
                    icon.source: "image://symbol/eject"
                    visible: !!geraetMenue.eintrag.wechselbar
                    height: visible ? implicitHeight : 0
                    enabled: !geraetMenue.eintrag.arbeitet
                    onTriggered: fenster.geraetAuswerfen(geraetMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Gemerktes Passwort löschen")
                    icon.source: "image://symbol/key-round"
                    visible: !!geraetMenue.eintrag.verschluesselt && Geraete.kannMerken()
                    height: visible ? implicitHeight : 0
                    onTriggered: {
                        Geraete.passwortVergessen(geraetMenue.eintrag.kennung)
                        fenster.melden(qsTr("Im Schlüsselbund steht kein Passwort mehr für „%1“.")
                                       .arg(geraetMenue.eintrag.name))
                    }
                }
                Menuepunkt {
                    text: qsTr("Mit der Partitionsverwaltung bearbeiten …")
                    icon.source: "image://symbol/hard-drive"
                    visible: Geraete.kannPartitionieren() && !!geraetMenue.eintrag.platte
                    height: visible ? implicitHeight : 0
                    onTriggered: {
                        const fehler = Geraete.partitionieren(geraetMenue.eintrag.platte)
                        if (fehler)
                            fenster.melden(fehler, true)
                    }
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Eigenschaften")
                    icon.source: "image://symbol/info"
                    visible: !!geraetMenue.eintrag.ort
                    height: visible ? implicitHeight : 0
                    onTriggered: fenster.seite.liste.eigenschaftenVon(geraetMenue.eintrag.ort)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Ausblenden")
                    icon.source: "image://symbol/eye-off"
                    onTriggered: {
                        const a = fenster.einstellungen.ausgeblendet.slice()
                        a.push("geraet:" + geraetMenue.eintrag.kennung)
                        fenster.einstellungen.ausgeblendet = a
                    }
                }
                Menuepunkt {
                    text: qsTr("Abschnitt „%1“ ausblenden").arg(leiste.bereichName(geraetMenue.eintrag.gruppe))
                    icon.source: "image://symbol/eye-off"
                    onTriggered: fenster.bereichAusblenden(geraetMenue.eintrag.gruppe)
                }
                Menuepunkt {
                    text: qsTr("Seitenleiste einrichten …")
                    icon.source: "image://symbol/settings"
                    onTriggered: fenster.einstellungenZeigen("Seitenleiste")
                }
            }

            Menue {
                id: suchMenue
                property var eintrag: ({})
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: qsTr("Öffnen")
                    icon.source: "image://symbol/folder-search"
                    onTriggered: leiste.gesuchtZeigen(suchMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("In neuem Tab öffnen")
                    icon.source: "image://symbol/square-plus"
                    onTriggered: {
                        const e = suchMenue.eintrag
                        fenster.neuerTab(e.ordner, null, true)
                        leiste.gesuchtZeigen(e)
                    }
                }
                Menuepunkt {
                    text: qsTr("Bearbeiten …")
                    icon.source: "image://symbol/pencil"
                    onTriggered: fenster.intelligentBearbeiten(suchMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Nach oben", "verschieben")
                    icon.source: "image://symbol/chevron-up"
                    onTriggered: Suchen.verschieben(suchMenue.eintrag.gesucht, leiste.suchStelle(suchMenue.eintrag.gesucht) - 1)
                }
                Menuepunkt {
                    text: qsTr("Nach unten", "verschieben")
                    icon.source: "image://symbol/chevron-down"
                    onTriggered: Suchen.verschieben(suchMenue.eintrag.gesucht, leiste.suchStelle(suchMenue.eintrag.gesucht) + 1)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Entfernen")
                    icon.source: "image://symbol/trash-2"
                    onTriggered: Suchen.entfernen(suchMenue.eintrag.gesucht)
                }
            }

            Menue {
                id: markenMenue
                property var eintrag: ({})
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: qsTr("Alle zeigen")
                    icon.source: "image://symbol/search"
                    onTriggered: leiste.schlagwortZeigen(markenMenue.eintrag.schlagwort)
                }
                Menuepunkt {
                    text: qsTr("Bearbeiten …")
                    icon.source: "image://symbol/pencil"
                    onTriggered: fenster.markeBearbeiten(markenMenue.eintrag.schlagwort)
                }
                Menuepunkt {
                    text: qsTr("Nach oben", "verschieben")
                    icon.source: "image://symbol/chevron-up"
                    onTriggered: Schlagworte.verschieben(markenMenue.eintrag.schlagwort, leiste.markenStelle(markenMenue.eintrag.schlagwort) - 1)
                }
                Menuepunkt {
                    text: qsTr("Nach unten", "verschieben")
                    icon.source: "image://symbol/chevron-down"
                    onTriggered: Schlagworte.verschieben(markenMenue.eintrag.schlagwort, leiste.markenStelle(markenMenue.eintrag.schlagwort) + 1)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Entfernen …")
                    icon.source: "image://symbol/trash-2"
                    onTriggered: fenster.markeEntfernenFragen(markenMenue.eintrag.schlagwort)
                }
            }

            Menue {
                id: netzMenue
                property var eintrag: ({})
                // „Dateinamen merken“ (namen.rs)
                readonly property var namen: { Namen.stand; return JSON.parse(Namen.angaben(eintrag.id || "")) }
                readonly property bool da: eintrag.zustand === "verbunden"
                function zeigen(e) {
                    eintrag = e
                    popup()
                }
                Menuepunkt {
                    text: netzMenue.da ? qsTr("Öffnen") : qsTr("Verbinden")
                    icon.source: "image://symbol/plug"
                    visible: netzMenue.da || !netzMenue.eintrag.system
                    onTriggered: fenster.netzOeffnen(netzMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Aufwecken und verbinden")
                    icon.source: "image://symbol/power"
                    visible: netzMenue.eintrag.weckbar === true && !netzMenue.da && netzMenue.eintrag.zustand !== "verbindet"
                    onTriggered: fenster.netzWecken(netzMenue.eintrag)
                }
                Menuepunkt {
                    text: qsTr("Bearbeiten …")
                    icon.source: "image://symbol/pencil"
                    visible: !netzMenue.eintrag.system
                    onTriggered: fenster.netzBearbeiten(netzMenue.eintrag.id)
                }
                Menuetrenner {}
                Menuepunkt {
                    text: qsTr("Dateinamen merken")
                    checkable: true
                    checked: netzMenue.namen.an
                    onTriggered: {
                        const e = netzMenue.eintrag
                        Namen.schalten(e.id, e.name, e.pfad || "", !netzMenue.namen.an)
                        checked = Qt.binding(() => netzMenue.namen.an)
                    }
                }
                Menuepunkt {
                    text: qsTr("In gemerkten Namen suchen …")
                    icon.source: "image://symbol/search"
                    visible: netzMenue.namen.stand !== "" && netzMenue.namen.ort !== ""
                    onTriggered: fenster.namenSuchen(netzMenue.eintrag)
                }
                Menuepunkt {
                    text: netzMenue.namen.stand ? qsTr("Namen neu einlesen (Stand: %1)").arg(netzMenue.namen.stand)
                                                : qsTr("Namen neu einlesen")
                    icon.source: "image://symbol/refresh-cw"
                    visible: netzMenue.namen.an && !netzMenue.namen.liest
                    enabled: netzMenue.da
                    onTriggered: Namen.einlesen(netzMenue.eintrag.id)
                }
                Menuepunkt {
                    text: qsTr("Einlesen abbrechen (1 Name bisher)|Einlesen abbrechen (%Ln Namen bisher)", "",
                               netzMenue.namen.gelesen)
                    icon.source: "image://symbol/circle-stop"
                    visible: netzMenue.namen.liest
                    onTriggered: Namen.abbrechen(netzMenue.eintrag.id)
                }
                Menuetrenner {
                    visible: !netzMenue.eintrag.system
                }
                Menuepunkt {
                    text: qsTr("Entfernen …")
                    icon.source: "image://symbol/trash-2"
                    visible: !netzMenue.eintrag.system
                    onTriggered: fenster.netzEntfernenFragen(netzMenue.eintrag)
                }
            }
        }
    }
}
