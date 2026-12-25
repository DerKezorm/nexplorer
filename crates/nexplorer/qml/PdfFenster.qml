// PDF-Seiten bearbeiten, wie in „Vorschau“ auf dem Mac: alle Seiten als Bilder, umsortieren durch Ziehen, drehen,
// löschen, Seiten aus anderen PDFs und Fotos dazunehmen, einzelne als eigene PDF herausziehen. Bis zum Speichern ändert
// sich keine Datei; dann geht das Original in den Papierkorb, und Strg+Z im Hauptfenster holt es zurück.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import QtQuick.Pdf
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ApplicationWindow {
    id: fenster

    // Die PDF, die hier umgestellt wird; leer: Es entsteht eine neue im Ordner `ordner`
    property string original: ""
    property string ordner: ""
    // Aufgemachte Dateien: [{pfad, name, seiten, signiert, passwort, stempel, dok}]. Bleibt bis zum Schließen, damit
    // Rückgängig jede Seite wiederfindet.
    property var quellen: []
    // Der Stand: [{id, q: Quelle, s: Seite ab 0, d: Drehung}], dazu das Modell für die Anzeige
    property var stand: []
    property var vorher: []
    property var nachher: []
    // Was zuletzt gespeichert war, zum Vergleichen
    property string gesichert: "[]"
    property var auswahl: ({})
    property int anker: -1
    property int naechsteId: 1
    property int laden: 0
    property bool speichert: false
    property bool danachSchliessen: false
    property string meldung: ""
    property bool meldungIstFehler: false
    // Datei, für die ein Passwort fehlt, und wohin ihre Seiten sollen
    property var gesperrt: []
    property real kachel: Kirigami.Units.gridUnit * 9

    readonly property bool geaendert: stand.length > 0 && kurz(stand) !== gesichert
    readonly property var gewaehlte: stand.filter(s => auswahl[s.id])
    // Welche Quelle das Original ist: nicht immer die erste, wenn es ein Passwort braucht. -1: (noch) nicht offen, dann
    // stehen seine Seiten nicht hier, und Speichern überschriebe es ohne sie.
    readonly property int originalquelle: original === "" ? -1 : quellen.findIndex(q => q.pfad === original)
    readonly property bool ohneOriginal: original !== "" && originalquelle < 0
    readonly property bool bereit: stand.length > 0 && !speichert && !ohneOriginal
    readonly property bool signiert: originalquelle >= 0 && quellen[originalquelle].signiert

    width: Kirigami.Units.gridUnit * 54
    height: Kirigami.Units.gridUnit * 42
    minimumWidth: Kirigami.Units.gridUnit * 34
    minimumHeight: Kirigami.Units.gridUnit * 20
    color: Kirigami.Theme.backgroundColor
    title: (geaendert ? "● " : "") + qsTr("%1 — Seiten bearbeiten").arg(original ? name(original) : qsTr("Neue PDF"))

    function name(p) {
        return p.split("/").pop()
    }
    function menge(seiten) {
        const m = {}
        seiten.forEach(e => m[e.id] = true)
        return m
    }
    function kurz(s) {
        return JSON.stringify(s.map(e => [e.q, e.s, e.d]))
    }
    function sagen(text, fehler) {
        meldung = text
        meldungIstFehler = fehler === true
    }

    // ---- Öffnen ----

    function bearbeiten(pfade, alsNeue) {
        ordner = werk.ordner(pfade[0])
        original = alsNeue ? "" : pfade[0]
        namensfeld.text = alsNeue
            ? (pfade.length === 1 ? name(pfade[0]).replace(/\.[^.]+$/, "") : qsTr("Zusammengefügt")) : ""
        gesichert = "[]"
        einfuegen(pfade, 0)
        show()
        raise()
        requestActivate()
    }
    // `stelle`: vor welche Seite; -1: ans Ende
    property var auftraege: ({})
    property int auftragsnummer: 0
    function einfuegen(dateien, stelle, passwort) {
        if (ohneOriginal && dateien.indexOf(original) < 0) {
            sagen(qsTr("Erst muss „%1“ selbst offen sein, dann lassen sich Seiten einfügen.").arg(name(original)), true)
            return
        }
        auftragsnummer++
        auftraege[auftragsnummer] = stelle
        laden++
        sagen("")
        werk.aufmachen(dateien, passwort || "", auftragsnummer)
    }
    function angekommen(nummer, dateien) {
        let stelle = auftraege[nummer]
        delete auftraege[nummer]
        laden--
        if (stelle < 0 || stelle > stand.length)
            stelle = stand.length
        const neu = [], fehler = [], zu = []
        const q = quellen.slice()
        for (const d of dateien) {
            if (d.brauchtPasswort) {
                zu.push({ pfad: d.pfad, name: d.name, stelle: stelle + neu.length, fehler: d.fehler })
                continue
            }
            if (d.fehler) {
                fehler.push(Sprache.fuellen(qsTr("„%1“: %2"), [d.name, d.fehler]))
                continue
            }
            // Qt merkt sich Seitenbilder unter der Adresse: Ohne den Anhang stünden nach dem Speichern die alten da
            d.dok = dokumentVorlage.createObject(fenster, { password: d.passwort, source: d.adresse + "#" + d.stempel.join("-"),
                                                            erwartet: d.seiten, datei: d.name })
            q.push(d)
            for (let i = 0; i < d.seiten; i++)
                neu.push({ id: naechsteId++, q: q.length - 1, s: i, d: 0 })
        }
        quellen = q
        if (zu.length)
            gesperrt = gesperrt.concat(zu)
        if (neu.length) {
            const erste = stand.length === 0 && vorher.length === 0
            const s = stand.slice()
            s.splice(stelle, 0, ...neu)
            setzen(s, erste ? {} : menge(neu), !erste)
            if (erste && original)
                gesichert = kurz(s)
        }
        if (fehler.length)
            sagen(fehler.join("  "), true)
        if (gesperrt.length)
            passwortfeld.forceActiveFocus()
        else
            raster.forceActiveFocus()
    }

    Component {
        id: dokumentVorlage
        PdfDocument {
            id: dokument
            property int erwartet
            property string datei
            onStatusChanged: {
                // Anzeige und qpdf sind sich uneins: Dann wäre „Seite 3“ nicht dieselbe Seite. Lieber gar nicht speichern.
                if (dokument.status === PdfDocument.Error || (dokument.status === PdfDocument.Ready && dokument.pageCount !== dokument.erwartet)) {
                    fenster.kaputt = true
                    fenster.sagen(qsTr("„%1“ ist beschädigt oder ungewöhnlich aufgebaut und lässt sich hier nicht "
                        + "bearbeiten.").arg(dokument.datei), true)
                }
            }
        }
    }
    property bool kaputt: false

    Pdfwerk {
        id: werk
        onAufgemacht: (nummer, dateien) => fenster.angekommen(nummer, JSON.parse(dateien))
        onGespeichert: (pfad, fehler) => fenster.nachDemSpeichern(pfad, fehler)
    }

    // ---- Ändern, mit Rückgängig ----

    ListModel {
        id: modell
    }

    function setzen(neu, wahl, merken) {
        if (merken !== false) {
            vorher = vorher.concat([stand])
            nachher = []
            sagen("")
        }
        zeigen(neu, wahl)
    }
    // Bringt das Modell Schritt für Schritt auf den neuen Stand, damit die Ansicht nicht springt
    function zeigen(neu, wahl) {
        const bleibt = new Set(neu.map(e => e.id))
        const da = stand.map(e => e.id)
        for (let i = da.length - 1; i >= 0; i--) {
            if (!bleibt.has(da[i])) {
                modell.remove(i)
                da.splice(i, 1)
            }
        }
        for (let i = 0; i < neu.length; i++) {
            const e = neu[i]
            if (da[i] !== e.id) {
                const wo = da.indexOf(e.id, i + 1)
                if (wo > 0) {
                    modell.move(wo, i, 1)
                    da.splice(wo, 1)
                } else {
                    modell.insert(i, { nummer: e.id, quelle: e.q, seite: e.s, drehung: e.d })
                }
                da.splice(i, 0, e.id)
            }
            if (modell.get(i).drehung !== e.d)
                modell.setProperty(i, "drehung", e.d)
        }
        stand = neu
        auswahl = wahl || {}
    }
    function rueckgaengig() {
        if (!vorher.length)
            return
        nachher = nachher.concat([stand])
        const s = vorher[vorher.length - 1]
        vorher = vorher.slice(0, -1)
        zeigen(s, {})
    }
    function wiederholen() {
        if (!nachher.length)
            return
        vorher = vorher.concat([stand])
        const s = nachher[nachher.length - 1]
        nachher = nachher.slice(0, -1)
        zeigen(s, {})
    }
    function drehen(grad) {
        if (gewaehlte.length)
            setzen(stand.map(e => auswahl[e.id] ? Object.assign({}, e, { d: (e.d + grad + 360) % 360 }) : e), auswahl)
    }
    function loeschen() {
        if (!gewaehlte.length)
            return
        if (gewaehlte.length === stand.length) {
            sagen(qsTr("Eine PDF braucht mindestens eine Seite."), true)
            return
        }
        const stelle = stand.findIndex(e => auswahl[e.id])
        const neu = stand.filter(e => !auswahl[e.id])
        const naechste = Math.min(stelle, neu.length - 1)
        setzen(neu, { [neu[naechste].id]: true })
        anker = raster.currentIndex = naechste
    }
    // Die ausgewählten Seiten vor die Seite an `stelle` (nach der jetzigen Zählung)
    function verschieben(stelle) {
        const mit = gewaehlte
        const vor = stand.slice(0, stelle).filter(e => !auswahl[e.id])
        const neu = vor.concat(mit, stand.slice(stelle).filter(e => !auswahl[e.id]))
        if (mit.length && kurz(neu) !== kurz(stand))
            setzen(neu, auswahl)
        raster.currentIndex = vor.length
    }
    function schieben(richtung) {
        const stellen = stand.map((e, i) => auswahl[e.id] ? i : -1).filter(i => i >= 0)
        if (!stellen.length)
            return
        const z = richtung < 0 ? stellen[0] - 1 : stellen[stellen.length - 1] + 2
        if (z >= 0 && z <= stand.length)
            verschieben(z)
    }
    function alles() {
        auswahl = menge(stand)
    }
    function waehlen(i, tasten) {
        const id = stand[i].id
        if (tasten & Qt.ShiftModifier && anker >= 0) {
            const [a, b] = [Math.min(anker, i), Math.max(anker, i)]
            const neu = tasten & Qt.ControlModifier ? Object.assign({}, auswahl) : {}
            for (let k = a; k <= b && k < stand.length; k++)
                neu[stand[k].id] = true
            auswahl = neu
        } else if (tasten & Qt.ControlModifier) {
            const neu = Object.assign({}, auswahl)
            if (neu[id])
                delete neu[id]
            else
                neu[id] = true
            auswahl = neu
            anker = i
        } else {
            auswahl = { [id]: true }
            anker = i
        }
        raster.currentIndex = i
    }

    // ---- Speichern ----

    // Nur die Quellen, die vorkommen; das Original bleibt vorn, von ihm kommen Titel, Lesezeichen und Passwortschutz
    function plan(seiten, erbt) {
        const nummern = {}, q = []
        const dazu = i => {
            if (nummern[i] === undefined) {
                nummern[i] = q.length
                q.push({ pfad: quellen[i].pfad, passwort: quellen[i].passwort, stempel: quellen[i].stempel })
            }
            return nummern[i]
        }
        if (erbt && originalquelle >= 0)
            dazu(originalquelle)
        return JSON.stringify({ quellen: q, seiten: seiten.map(e => [dazu(e.q), e.s + 1, e.d]), erbt: erbt })
    }
    function dateiname(text) {
        return text.trim().replace(/\//g, "-").replace(/\.pdf$/i, "") + ".pdf"
    }
    property bool speichertOriginal: false
    function losSpeichern(seiten, erbt, ziel, ersetzen, haupt) {
        speichert = true
        speichertOriginal = haupt
        sagen(qsTr("Wird gespeichert …"))
        werk.speichern(plan(seiten, erbt), ziel, ersetzen)
    }
    function speichern() {
        if (!bereit || kaputt || laden > 0)
            return false
        if (original) {
            if (!geaendert)
                return false
            losSpeichern(stand, true, original, true, true)
        } else {
            if (!namensfeld.text.trim()) {
                sagen(qsTr("Die neue PDF braucht einen Namen."), true)
                namensfeld.forceActiveFocus()
                return false
            }
            losSpeichern(stand, false, ordner + "/" + dateiname(namensfeld.text), false, true)
        }
        return true
    }
    // Alles so, wie es hier steht, als zweite Datei daneben
    function alsKopie() {
        const kopie = qsTr("%1 (Kopie)").arg(name(original).replace(/\.pdf$/i, ""))
        losSpeichern(stand, true, ordner + "/" + dateiname(kopie), false, false)
    }
    function auszugsname() {
        const einzig = gewaehlte.every(e => e.q === gewaehlte[0].q)
        // Die Nummern, wie sie hier stehen
        const nummern = stand.map((e, i) => auswahl[e.id] ? i + 1 : 0).filter(n => n > 0).join(",")
        return werk.auszugsname(original || (einzig ? quellen[gewaehlte[0].q].name
                                                    : dateiname(namensfeld.text || qsTr("Neue PDF"))), nummern)
    }
    function auszugSpeichern() {
        if (gewaehlte.length && !kaputt && !speichert)
            losSpeichern(gewaehlte, false, ordner + "/" + auszugsname(), false, false)
    }
    function nachDemSpeichern(pfad, fehler) {
        speichert = false
        if (fehler) {
            danachSchliessen = false
            sagen(fehler, true)
            return
        }
        if (!speichertOriginal) {
            sagen(Sprache.fuellen(qsTr("„%1“ liegt jetzt in „%2“."), [name(pfad), name(werk.ordner(pfad)) || "/"]))
            return
        }
        // Weiter mit der Datei, wie sie jetzt auf der Platte steht
        const passwort = originalquelle >= 0 ? quellen[originalquelle].passwort : ""
        gesichert = kurz(stand)
        if (danachSchliessen) {
            close()
            return
        }
        original = pfad
        ordner = werk.ordner(pfad)
        const alte = quellen
        zeigen([], {})
        vorher = []
        nachher = []
        quellen = []
        gesichert = "[]"
        alte.forEach(q => q.dok.destroy())
        einfuegen([pfad], 0, passwort)
        sagen(qsTr("Gespeichert."))
    }

    onClosing: ereignis => {
        if (speichert) {
            ereignis.accepted = false
            danachSchliessen = speichertOriginal
        } else if (geaendert) {
            ereignis.accepted = false
            frage.open()
        }
    }
    Dialogfenster {
        id: frage
        transientParent: fenster
        title: qsTr("Änderungen speichern?")
        preferredWidth: Kirigami.Units.gridUnit * 24
        vorgabe: fenster.kaputt ? frageAbbrechen : frageSpeichern
        customFooterActions: [
            Kirigami.Action {
                id: frageAbbrechen
                text: qsTr("Abbrechen")
                onTriggered: frage.close()
            },
            Kirigami.Action {
                text: qsTr("Verwerfen")
                onTriggered: {
                    frage.close()
                    fenster.gesichert = fenster.kurz(fenster.stand)
                    fenster.close()
                }
            },
            Kirigami.Action {
                id: frageSpeichern
                text: qsTr("Speichern")
                enabled: !fenster.kaputt
                onTriggered: {
                    frage.close()
                    fenster.danachSchliessen = fenster.speichern()
                }
            }
        ]
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: fenster.original ? qsTr("Die Seiten von „%1“ sind geändert, aber noch nicht gespeichert.")
                                        .arg(fenster.name(fenster.original))
                                   : qsTr("Die neue PDF ist noch nicht gespeichert.")
        }
    }

    QD.FileDialog {
        id: dateiwahl
        title: qsTr("PDFs oder Bilder einfügen")
        fileMode: QD.FileDialog.OpenFiles
        nameFilters: [qsTr("PDFs und Bilder")
                      + " (*.pdf *.jpg *.jpeg *.png *.heic *.heif *.webp *.tif *.tiff *.avif *.jxl *.bmp *.gif)"]
        onAccepted: fenster.einfuegen(selectedFiles.map(u => u.toString()), fenster.einfuegestelle())
    }
    // Hinter der letzten ausgewählten Seite, sonst am Ende
    function einfuegestelle() {
        const letzte = stand.map(e => !!auswahl[e.id]).lastIndexOf(true)
        return letzte < 0 ? stand.length : letzte + 1
    }

    // ---- Tasten ----

    readonly property bool tippt: activeFocusItem === namensfeld || activeFocusItem === passwortfeld
    Shortcut { sequence: "Ctrl+S"; onActivated: fenster.speichern() }
    Shortcut { sequences: [StandardKey.Close]; onActivated: fenster.close() }
    Shortcut { sequence: "Ctrl+Z"; enabled: !fenster.tippt; onActivated: fenster.rueckgaengig() }
    Shortcut { sequences: ["Ctrl+Shift+Z", "Ctrl+Y"]; enabled: !fenster.tippt; onActivated: fenster.wiederholen() }
    Shortcut { sequence: "Ctrl+A"; enabled: !fenster.tippt; onActivated: fenster.alles() }
    Shortcut { sequence: "Ctrl+L"; onActivated: fenster.drehen(-90) }
    Shortcut { sequence: "Ctrl+R"; onActivated: fenster.drehen(90) }
    Shortcut { sequences: [StandardKey.ZoomIn, "Ctrl+="]; enabled: !gross.visible; onActivated: fenster.groesse(1.25) }
    Shortcut { sequences: [StandardKey.ZoomOut]; enabled: !gross.visible; onActivated: fenster.groesse(0.8) }
    function groesse(mal) {
        kachel = Math.max(Kirigami.Units.gridUnit * 5, Math.min(Kirigami.Units.gridUnit * 28, kachel * mal))
    }

    header: QQC2.ToolBar {
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/file-plus"
                beschriftung: qsTr("Einfügen …", "Seiten")
                enabled: !fenster.speichert
                onClicked: dateiwahl.open()
            }
            Kirigami.Separator { Layout.fillHeight: true }
            Symbolknopf {
                icon.source: "image://symbol/rotate-ccw"
                beschriftung: qsTr("Nach links drehen")
                kuerzel: "Strg+L"
                enabled: fenster.gewaehlte.length > 0
                onClicked: fenster.drehen(-90)
            }
            Symbolknopf {
                icon.source: "image://symbol/rotate-cw"
                beschriftung: qsTr("Nach rechts drehen")
                kuerzel: "Strg+R"
                enabled: fenster.gewaehlte.length > 0
                onClicked: fenster.drehen(90)
            }
            Symbolknopf {
                icon.source: "image://symbol/trash"
                beschriftung: qsTr("Seiten löschen")
                kuerzel: "Entf"
                enabled: fenster.gewaehlte.length > 0
                onClicked: fenster.loeschen()
            }
            Symbolknopf {
                icon.source: "image://symbol/file-output"
                beschriftung: qsTr("Auswahl als eigene PDF speichern")
                enabled: fenster.gewaehlte.length > 0 && fenster.bereit && !fenster.kaputt
                onClicked: fenster.auszugSpeichern()
            }
            Kirigami.Separator { Layout.fillHeight: true }
            Symbolknopf {
                icon.source: "image://symbol/undo-2"
                beschriftung: qsTr("Rückgängig")
                kuerzel: "Strg+Z"
                enabled: fenster.vorher.length > 0 && !fenster.speichert
                onClicked: fenster.rueckgaengig()
            }
            Symbolknopf {
                icon.source: "image://symbol/redo-2"
                beschriftung: qsTr("Wiederholen")
                kuerzel: "Strg+Umschalt+Z"
                enabled: fenster.nachher.length > 0 && !fenster.speichert
                onClicked: fenster.wiederholen()
            }
            Item { Layout.fillWidth: true }
            QQC2.Label {
                visible: !fenster.original
                text: qsTr("Name:")
            }
            QQC2.TextField {
                id: namensfeld
                visible: !fenster.original
                Layout.preferredWidth: Kirigami.Units.gridUnit * 13
                onAccepted: fenster.speichern()
            }
            Symbolknopf {
                visible: fenster.original !== ""
                mitText: true
                icon.source: "image://symbol/copy-plus"
                beschriftung: qsTr("Als Kopie")
                enabled: fenster.bereit && !fenster.kaputt
                onClicked: fenster.alsKopie()
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/save"
                beschriftung: qsTr("Speichern")
                kuerzel: "Strg+S"
                enabled: fenster.bereit && !fenster.kaputt && fenster.laden === 0 && (!fenster.original || fenster.geaendert)
                onClicked: fenster.speichern()
            }
        }
    }

    // ---- Seiten ----

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: fenster.signiert && fenster.geaendert
            type: Kirigami.MessageType.Warning
            text: qsTr("Diese PDF ist digital unterschrieben. Mit dem Speichern wird die Unterschrift ungültig; „Als "
                + "Kopie“ lässt das Original, wie es ist.")
        }
        // Geschützte Dateien, eine nach der anderen
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: fenster.gesperrt.length > 0
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                Layout.fillWidth: true
                elide: Text.ElideMiddle
                textFormat: Text.PlainText
                text: fenster.gesperrt.length ? (fenster.gesperrt[0].fehler ? fenster.gesperrt[0].fehler + " " : "")
                                                + qsTr("Passwort für „%1“:").arg(fenster.gesperrt[0].name) : ""
            }
            QQC2.TextField {
                id: passwortfeld
                echoMode: TextInput.Password
                Layout.preferredWidth: Kirigami.Units.gridUnit * 14
                onAccepted: {
                    const g = fenster.gesperrt[0]
                    fenster.gesperrt = fenster.gesperrt.slice(1)
                    fenster.einfuegen([g.pfad], g.stelle, text)
                    text = ""
                }
            }
            Symbolknopf {
                mitText: true
                icon.source: "image://symbol/lock-open"
                beschriftung: qsTr("Öffnen")
                enabled: passwortfeld.text !== ""
                onClicked: passwortfeld.accepted()
            }
            Symbolknopf {
                icon.source: "image://symbol/x"
                beschriftung: qsTr("Diese Datei weglassen")
                onClicked: {
                    fenster.gesperrt = fenster.gesperrt.slice(1)
                    passwortfeld.text = ""
                }
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            QQC2.ScrollView {
                anchors.fill: parent
                QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

                GridView {
                    id: raster
                    readonly property int spalten: Math.max(1, Math.floor((width - 2 * rand) / (fenster.kachel + rand)))
                    readonly property real rand: Kirigami.Units.largeSpacing * 2
                    clip: true
                    focus: true
                    model: modell
                    topMargin: rand / 2
                    leftMargin: rand / 2
                    rightMargin: rand / 2
                    bottomMargin: rand
                    cellWidth: Math.floor((width - rand) / spalten)
                    cellHeight: Math.round(fenster.kachel * 1.3 + Kirigami.Units.gridUnit * 2.6)
                    boundsBehavior: Flickable.StopAtBounds
                    keyNavigationEnabled: false
                    // Vorauslesen, damit beim Rollen nicht alles erst leer ist
                    cacheBuffer: height

                    displaced: Transition {
                        NumberAnimation { properties: "x,y"; duration: Kirigami.Units.shortDuration; easing.type: Easing.OutCubic }
                    }
                    move: displaced

                    Keys.onPressed: ereignis => {
                        const i = Math.max(0, currentIndex)
                        const gehe = n => {
                            const z = Math.max(0, Math.min(count - 1, n))
                            if (count > 0)
                                fenster.waehlen(z, ereignis.modifiers & Qt.ShiftModifier)
                            positionViewAtIndex(z, GridView.Contain)
                        }
                        const alt = ereignis.modifiers & Qt.AltModifier
                        switch (ereignis.key) {
                        case Qt.Key_Left: alt ? fenster.schieben(-1) : gehe(i - 1); break
                        case Qt.Key_Right: alt ? fenster.schieben(1) : gehe(i + 1); break
                        case Qt.Key_Up: gehe(i - spalten); break
                        case Qt.Key_Down: gehe(i + spalten); break
                        case Qt.Key_Home: gehe(0); break
                        case Qt.Key_End: gehe(count - 1); break
                        case Qt.Key_Delete:
                        case Qt.Key_Backspace: fenster.loeschen(); break
                        case Qt.Key_Space:
                        case Qt.Key_Return:
                        case Qt.Key_Enter: if (count > 0) gross.zeigen(i); break
                        case Qt.Key_Escape: fenster.gewaehlte.length ? fenster.auswahl = {} : fenster.close(); break
                        default: return
                        }
                        ereignis.accepted = true
                    }

                    // Neben die Seiten geklickt
                    TapHandler {
                        onTapped: punkt => {
                            raster.forceActiveFocus()
                            if (raster.indexAt(punkt.position.x + raster.contentX, punkt.position.y + raster.contentY) < 0)
                                fenster.auswahl = {}
                        }
                    }
                    delegate: Item {
                        id: zelle
                        required property int index
                        required property int nummer
                        required property int quelle
                        required property int seite
                        required property int drehung
                        readonly property bool gewaehlt: !!fenster.auswahl[nummer]
                        readonly property var datei: fenster.quellen[quelle]
                        width: raster.cellWidth
                        height: raster.cellHeight
                        Accessible.role: Accessible.ListItem
                        Accessible.name: qsTr("Seite %1").arg(index + 1)

                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: Kirigami.Units.smallSpacing
                            radius: Kirigami.Units.cornerRadius
                            color: zelle.gewaehlt ? Qt.alpha(Kirigami.Theme.highlightColor, 0.3)
                                 : maus.containsMouse ? Qt.alpha(Kirigami.Theme.textColor, 0.05) : "transparent"
                        }
                        Pdfblatt {
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: Kirigami.Units.largeSpacing
                            width: fenster.kachel
                            height: fenster.kachel * 1.3
                            dokument: zelle.datei ? zelle.datei.dok : null
                            seite: zelle.seite
                            drehung: zelle.drehung
                        }
                        ColumnLayout {
                            anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: Kirigami.Units.largeSpacing }
                            spacing: 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: zelle.index + 1
                            }
                            // Woher, wenn Seiten aus mehreren Dateien beisammen sind
                            QQC2.Label {
                                Layout.fillWidth: true
                                visible: fenster.quellen.length > 1
                                horizontalAlignment: Text.AlignHCenter
                                elide: Text.ElideMiddle
                                textFormat: Text.PlainText
                                font: Kirigami.Theme.smallFont
                                opacity: 0.7
                                text: zelle.datei ? zelle.datei.name : ""
                            }
                        }
                        MouseArea {
                            id: maus
                            property point start
                            property bool zieht: false
                            property bool spaeter: false
                            anchors.fill: parent
                            hoverEnabled: true
                            preventStealing: true
                            onPressed: m => {
                                raster.forceActiveFocus()
                                start = Qt.point(m.x, m.y)
                                zieht = false
                                // Schon ausgewählt: erst beim Loslassen, sonst ließen sich mehrere nicht ziehen
                                spaeter = zelle.gewaehlt && !(m.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                                if (!spaeter)
                                    fenster.waehlen(zelle.index, m.modifiers)
                            }
                            onPositionChanged: m => {
                                if (!pressed || zieht || !zelle.gewaehlt || fenster.kaputt || fenster.speichert
                                        || Math.hypot(m.x - start.x, m.y - start.y) < Qt.styleHints.startDragDistance)
                                    return
                                zieht = true
                                // Das Ziehen dauert bis zum Loslassen; bis dahin kann es diese Zelle nicht mehr geben
                                Qt.callLater(fenster.ziehen)
                            }
                            onReleased: if (spaeter && !zieht) fenster.waehlen(zelle.index, 0)
                            onDoubleClicked: gross.zeigen(zelle.index)
                        }
                    }
                }
            }

            // Die Seite unter der Maus bleibt im Bild, auch wenn sich die Spalten ändern
            Zoomrad {
                anchors.fill: parent
                stufe: 1.15
                onGedreht: (mal, x, y) => {
                    const hier = raster.indexAt(x + raster.contentX, y + raster.contentY)
                    fenster.groesse(mal)
                    raster.forceLayout()
                    if (hier >= 0)
                        raster.positionViewAtIndex(hier, GridView.Contain)
                }
            }

            // Wohin es käme: ein Strich zwischen den Seiten
            Rectangle {
                visible: ziel.stelle >= 0
                readonly property int spalte: ziel.amEnde ? raster.spalten : ziel.stelle % raster.spalten
                readonly property int zeile: ziel.amEnde ? Math.floor((ziel.stelle - 1) / raster.spalten) : Math.floor(ziel.stelle / raster.spalten)
                x: spalte * raster.cellWidth - raster.contentX - width / 2
                y: zeile * raster.cellHeight - raster.contentY + Kirigami.Units.largeSpacing
                width: 3
                height: raster.cellHeight - 2 * Kirigami.Units.largeSpacing
                radius: 1.5
                color: Kirigami.Theme.highlightColor
            }
            DropArea {
                id: ziel
                // Vor welche Seite; -1: gerade nichts
                property int stelle: -1
                // Hinter der letzten Seite einer Zeile statt vor der ersten der nächsten
                property bool amEnde: false
                property real hoehe: 0
                anchors.fill: parent
                keys: ["text/uri-list"]
                function rechnen(x, y) {
                    hoehe = y
                    const s = Math.max(0, Math.min(raster.spalten, Math.round((x + raster.contentX) / raster.cellWidth)))
                    const z = Math.max(0, Math.floor((y + raster.contentY) / raster.cellHeight))
                    stelle = Math.min(raster.count, z * raster.spalten + s)
                    amEnde = s === raster.spalten && stelle > 0 && stelle % raster.spalten === 0
                }
                onEntered: e => {
                    if (fenster.speichert)
                        e.accepted = false
                    else
                        rechnen(e.x, e.y)
                }
                onPositionChanged: e => rechnen(e.x, e.y)
                onExited: stelle = -1
                onDropped: e => {
                    const wohin = stelle
                    stelle = -1
                    // Immer kopieren: Wer die Datei brachte, soll sie nicht löschen
                    e.accept(Qt.CopyAction)
                    if (fenster.eigeneZiehen)
                        fenster.verschieben(wohin)
                    else
                        fenster.einfuegen(e.urls.map(u => u.toString()), wohin)
                }
                // Am oberen oder unteren Rand rollt es weiter
                Timer {
                    running: ziel.stelle >= 0
                    repeat: true
                    interval: 16
                    onTriggered: {
                        const rand = Kirigami.Units.gridUnit * 3
                        const schritt = ziel.hoehe < rand ? -12 : ziel.hoehe > ziel.height - rand ? 12 : 0
                        const oben = -raster.topMargin, unten = Math.max(oben, raster.contentHeight + raster.bottomMargin - raster.height)
                        raster.contentY = Math.max(oben, Math.min(unten, raster.contentY + schritt))
                    }
                }
            }
            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 4
                visible: fenster.stand.length === 0 && fenster.laden === 0 && !fenster.speichert
                icon.source: "image://symbol/file-text"
                text: fenster.gesperrt.length ? qsTr("Geschützte PDF") : qsTr("Keine Seiten")
                explanation: fenster.gesperrt.length ? qsTr("Mit dem Passwort oben geht sie auf.")
                                                     : qsTr("PDFs oder Bilder hierher ziehen.")
            }
            QQC2.BusyIndicator {
                anchors.centerIn: parent
                running: fenster.laden > 0 || fenster.speichert
            }
        }
    }

    // Die ausgewählten Seiten ziehen: hier drin verschiebt es sie, woanders kommt eine eigene PDF an
    property bool eigeneZiehen: false
    function ziehen() {
        if (!gewaehlte.length || eigeneZiehen)
            return
        eigeneZiehen = true
        werk.ziehen(plan(gewaehlte, false), auszugsname())
        eigeneZiehen = false
    }

    // Eine Seite groß, zum Lesen
    QQC2.Popup {
        id: gross
        property int stelle: 0
        readonly property var eintrag: fenster.stand[stelle] || null
        parent: QQC2.Overlay.overlay
        anchors.centerIn: parent
        width: parent ? parent.width * 0.94 : 0
        height: parent ? parent.height * 0.94 : 0
        modal: true
        dim: true
        focus: true
        onStelleChanged: lupe.zoomZurueck()
        onAboutToShow: lupe.zoomZurueck()
        function zeigen(i) {
            stelle = i
            open()
        }
        function blaettern(n) {
            stelle = Math.max(0, Math.min(fenster.stand.length - 1, stelle + n))
            fenster.waehlen(stelle, 0)
            raster.positionViewAtIndex(stelle, GridView.Contain)
        }
        onClosed: raster.forceActiveFocus()
        contentItem: ColumnLayout {
            focus: true
            Keys.onPressed: e => {
                switch (e.key) {
                case Qt.Key_Plus: case Qt.Key_Equal: lupe.zoomen(1.25); break
                case Qt.Key_Minus: lupe.zoomen(0.8); break
                case Qt.Key_0: lupe.zoomZurueck(); break
                case Qt.Key_Left: case Qt.Key_Up: case Qt.Key_PageUp: gross.blaettern(-1); break
                case Qt.Key_Right: case Qt.Key_Down: case Qt.Key_PageDown: gross.blaettern(1); break
                case Qt.Key_Space: case Qt.Key_Return: case Qt.Key_Enter: gross.close(); break
                default: return
                }
                e.accepted = true
            }
            Zoomflaeche {
                id: lupe
                Layout.fillWidth: true
                Layout.fillHeight: true
                Pdfblatt {
                    anchors.fill: parent
                    dokument: gross.eintrag && gross.visible ? fenster.quellen[gross.eintrag.q].dok : null
                    seite: gross.eintrag ? gross.eintrag.s : 0
                    drehung: gross.eintrag ? gross.eintrag.d : 0
                    // Vergrößert wird mit der Maus geschoben, da soll ein Klick nichts zumachen
                    TapHandler { enabled: lupe.zoom === 1; onTapped: gross.close() }
                }
            }
            QQC2.Label {
                Layout.alignment: Qt.AlignHCenter
                text: qsTr("Seite %1 von %2").arg(gross.stelle + 1).arg(fenster.stand.length)
            }
        }
    }

    footer: QQC2.ToolBar {
        position: QQC2.ToolBar.Footer
        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                text: {
                    const n = fenster.stand.length, g = fenster.gewaehlte.length
                    return qsTr("1 Seite|%Ln Seiten", "", n)
                        + (g ? ", " + qsTr("1 ausgewählt|%Ln ausgewählt", "", g) : "")
                }
            }
            QQC2.Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                textFormat: Text.PlainText
                color: fenster.meldungIstFehler ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                opacity: fenster.meldungIstFehler ? 1 : 0.7
                text: fenster.meldung || (fenster.gewaehlte.length
                      ? qsTr("Ziehen: umsortieren, oder aus dem Fenster als eigene PDF. Leertaste: groß ansehen.") : "")
                HoverHandler { id: darueber }
                QQC2.ToolTip.text: text
                QQC2.ToolTip.visible: darueber.hovered && truncated
            }
            QQC2.Slider {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                focusPolicy: Qt.NoFocus
                from: Kirigami.Units.gridUnit * 5
                to: Kirigami.Units.gridUnit * 28
                value: fenster.kachel
                onMoved: fenster.kachel = value
                Accessible.name: qsTr("Größe der Seiten")
            }
        }
    }
}
