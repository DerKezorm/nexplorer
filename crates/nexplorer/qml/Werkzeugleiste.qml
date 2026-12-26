// Die Werkzeugleiste oben, wie im Finder selbst zusammengestellt (Werkzeugleistendialog.qml): Was darin steht und in
// welcher Reihenfolge, steht in den Einstellungen als Liste von Kennungen. Was nicht mehr hineinpasst, wandert von
// rechts her in ein Menü hinter »; Pfad und Suche bleiben immer da. Rechts außen das Menü, solange die Menüleiste
// ausgeblendet ist.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ToolBar {
    id: leiste

    // Eigener Hintergrund aus dem Farbschema: den des KDE-Stils malt Qt beim Wechsel des Farbschemas nicht neu
    Kirigami.Theme.colorSet: Kirigami.Theme.Header
    Kirigami.Theme.inherit: false
    background: Rectangle {
        color: Kirigami.Theme.backgroundColor
        Kirigami.Separator {
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        }
    }

    required property var fenster
    // Alles, was in die Leiste kann (aus Fenster.werkzeugKatalog()): {kennung, text, symbol, art, aktion, …}
    required property var katalog

    readonly property Einstellungen einstellungen: fenster.einstellungen
    readonly property var standard: ["seitenleiste", "zurueckvor", "hoch", "pfad", "suche", "ansicht", "teilen", "versteckte"]
    // Was gezeigt wird: die eigene Reihe oder der Standardsatz, ohne Unbekanntes
    readonly property var reihe: {
        const r = einstellungen.werkzeugleiste
        return (r && r.length > 0 ? r : standard).filter(k => leiste.eintrag(k) !== null)
    }
    readonly property bool mitText: einstellungen.werkzeugText

    // Nach einem Klick hier gehen Pfeile, F2 und Leertaste gleich wieder in der Liste. Wer gerade umbenennt, übernimmt
    // damit den Namen.
    function zurListe() {
        fenster.seite.liste.umbenennenBeenden(true, false)
        fenster.seite.fokus()
    }

    // Die Pfadleiste und das Suchfeld, solange sie in der Leiste stehen
    property Pfadleiste pfadleiste: null
    property Suchfeld suchfeld: null

    // Wie viele Teile vorne sichtbar sind; die übrigen (außer Pfad und Suche) stehen im Menü hinter »
    property int bis: reihe.length

    signal anpassen()

    // Mit der Tabulatortaste hierher gekommen: Esc führt zurück
    Keys.onEscapePressed: fenster.seite.fokus()

    // Das Menü unter seinem Knopf (Klick oder Alt)
    function menueZeigen() {
        fenster.hauptmenue.popup(menueKnopf, 0, menueKnopf.height)
    }

    function eintrag(kennung) {
        for (const e of katalog)
            if (e.kennung === kennung)
                return e
        return null
    }

    // Pfad und Suche verschwinden nie im Menü
    function bleibt(kennung) {
        return kennung === "pfad" || kennung === "suche"
    }

    // Was in das Menü hinter » wandert, als einzelne Menüpunkte
    readonly property var versteckt: {
        const liste = []
        for (let i = bis; i < reihe.length; i++) {
            const e = eintrag(reihe[i])
            if (!e || bleibt(e.kennung))
                continue
            if (e.teile)
                liste.push(...e.teile)
            else if (e.art !== "abstand" && e.art !== "dehnbar")
                liste.push(e)
        }
        return liste
    }

    // Misst, wie viel hineinpasst. Die natürlichen Breiten hängen nicht daran, was sichtbar ist, also keine Schleife.
    function messen() {
        const abstand = reihen.spacing
        const rechts = menueKnopf.visible ? menueKnopf.implicitWidth + abstand : 0
        const fensterteil = fensterknoepfe.visible ? fensterknoepfe.implicitWidth + fensterknoepfe.griff + abstand : 0
        const korb = korbKnopf.visible ? korbKnopf.implicitWidth + abstand : 0
        const frei = leiste.availableWidth - rechts - korb - fensterteil
        let fest = 0
        const breiten = []
        for (let i = 0; i < reihe.length; i++) {
            const t = teile.itemAt(i)
            const w = (t ? t.natuerlich : 0) + abstand
            breiten.push(w)
            if (bleibt(reihe[i]))
                fest += w
        }
        const summe = breiten.reduce((a, b) => a + b, 0)
        if (summe <= frei) {
            bis = reihe.length
            return
        }
        const platz = frei - fest - mehrKnopf.implicitWidth - abstand
        let genutzt = 0
        let i = 0
        for (; i < reihe.length; i++) {
            if (bleibt(reihe[i]))
                continue
            if (genutzt + breiten[i] > platz)
                break
            genutzt += breiten[i]
        }
        bis = i
    }
    onWidthChanged: Qt.callLater(messen)
    onReiheChanged: Qt.callLater(messen)
    onMitTextChanged: Qt.callLater(messen)

    // Ein Rechtsklick auf die Leiste: anpassen, Beschriftung, Menüleiste; auf einem Teil auch „entfernen“
    TapHandler {
        acceptedButtons: Qt.RightButton
        onTapped: punkt => {
            let wo = -1
            for (let i = 0; i < teile.count; i++) {
                const t = teile.itemAt(i)
                if (!t || !t.visible)
                    continue
                const p = t.mapFromItem(leiste, punkt.position.x, punkt.position.y)
                if (p.x >= 0 && p.x < t.width && p.y >= 0 && p.y < t.height)
                    wo = i
            }
            leistenMenue.stelle = wo
            leistenMenue.popup()
        }
    }

    Menue {
        id: leistenMenue
        property int stelle: -1
        readonly property var teil: stelle >= 0 ? leiste.eintrag(leiste.reihe[stelle]) : null
        Menuepunkt {
            text: leistenMenue.teil ? qsTr("„%1“ entfernen").arg(leistenMenue.teil.text) : ""
            icon.source: "image://symbol/minus"
            visible: leistenMenue.teil !== null
            onTriggered: {
                const r = leiste.reihe.slice()
                r.splice(leistenMenue.stelle, 1)
                leiste.einstellungen.werkzeugleiste = r
            }
        }
        Menuetrenner {
            visible: leistenMenue.teil !== null
            height: visible ? implicitHeight : 0
        }
        Menuepunkt {
            text: qsTr("Werkzeugleiste anpassen …")
            icon.source: "image://symbol/settings-2"
            onTriggered: leiste.anpassen()
        }
        Menuepunkt {
            text: qsTr("Nur Symbole")
            checkable: true
            checked: !leiste.mitText
            onTriggered: leiste.einstellungen.werkzeugText = false
        }
        Menuepunkt {
            text: qsTr("Symbole und Text")
            checkable: true
            checked: leiste.mitText
            onTriggered: leiste.einstellungen.werkzeugText = true
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("Menüleiste")
            kuerzel: "Strg+M"
            checkable: true
            checked: leiste.einstellungen.menueleiste
            onTriggered: leiste.einstellungen.menueleiste = checked
        }
    }

    // Mit mehr als einem Kind nimmt die ToolBar ihre Größe nicht mehr von selbst
    contentWidth: reihen.implicitWidth
    contentHeight: reihen.implicitHeight

    // Zwischen den Knöpfen lässt sich das Fenster anfassen; der Rechtsklick gehört dem Menü der Leiste. (Nicht im
    // Hintergrund: Dort kommt keine Maus an, die nimmt vorher die ToolBar.)
    Fensterzug {
        anchors.fill: parent
        anchors { topMargin: -leiste.topPadding; bottomMargin: -leiste.bottomPadding; leftMargin: -leiste.leftPadding; rightMargin: -leiste.rightPadding }
        fenster: leiste.fenster
    }

    RowLayout {
        id: reihen
        anchors.fill: parent
        spacing: Kirigami.Units.smallSpacing

        Repeater {
            id: teile
            model: leiste.reihe
            delegate: Loader {
                id: teil
                required property string modelData
                required property int index
                readonly property var e: leiste.eintrag(modelData)
                // Wie breit es sein möchte; Pfad und Suche brauchen mindestens so viel
                readonly property real natuerlich: modelData === "pfad" ? Kirigami.Units.gridUnit * 16
                    : modelData === "dehnbar" ? 0 : implicitWidth
                visible: index < leiste.bis || leiste.bleibt(modelData)
                Layout.fillWidth: modelData === "pfad" || modelData === "dehnbar"
                Layout.minimumWidth: modelData === "pfad" ? Kirigami.Units.gridUnit * 8 : -1
                onImplicitWidthChanged: Qt.callLater(leiste.messen)
                sourceComponent: !e ? null
                    : e.art === "pfad" ? pfadTeil
                    : e.art === "suche" ? suchTeil
                    : e.art === "ansicht" ? ansichtTeil
                    : e.art === "zurueckvor" ? zurueckVorTeil
                    : e.art === "menue" ? menueTeil
                    : e.art === "abstand" ? abstandTeil
                    : e.art === "dehnbar" ? dehnbarTeil
                    : knopfTeil
                Component {
                    id: knopfTeil
                    Symbolknopf {
                        zurueckgeben: leiste.zurListe
                        // Umschalter zeigen ihren Zustand; „Seitenleiste“ nicht (sonst stünde sie immer gedrückt da)
                        action: teil.e.ohneHaken ? null : teil.e.aktion
                        icon.source: "image://symbol/" + teil.e.symbol
                        beschriftung: teil.e.beschriftung ? teil.e.beschriftung() : teil.e.text
                        enabled: teil.e.aktion.enabled
                        kuerzel: teil.e.kuerzel || ""
                        mitText: leiste.mitText
                        onClicked: if (teil.e.ohneHaken) teil.e.aktion.trigger()
                    }
                }
                Component {
                    id: menueTeil
                    Symbolknopf {
                        zurueckgeben: leiste.zurListe
                        id: mk
                        icon.source: "image://symbol/" + teil.e.symbol
                        beschriftung: teil.e.text
                        mitText: leiste.mitText
                        enabled: teil.e.geht ? teil.e.geht() : true
                        onPressed: teil.e.zeigen(mk)
                    }
                }
                Component {
                    id: abstandTeil
                    Item {
                        implicitWidth: Kirigami.Units.gridUnit
                        implicitHeight: 1
                    }
                }
                Component {
                    id: dehnbarTeil
                    Item {
                        implicitWidth: 0
                        implicitHeight: 1
                    }
                }
                Component {
                    id: pfadTeil
                    Pfadleiste {
                        // Geteilt hat jede Seite ihre eigene Pfadleiste
                        opacity: leiste.fenster.geteilt ? 0 : 1
                        enabled: !leiste.fenster.geteilt
                        modell: leiste.fenster.seite.modell
                        netzwerk: leiste.fenster.seite.netzwerkOffen
                        onFertig: leiste.fenster.seite.fokus()
                        Component.onCompleted: leiste.pfadleiste = this
                        Component.onDestruction: if (leiste.pfadleiste === this) leiste.pfadleiste = null
                    }
                }
                Component {
                    id: suchTeil
                    Suchfeld {
                        fenster: leiste.fenster
                        Component.onCompleted: leiste.suchfeld = this
                        Component.onDestruction: if (leiste.suchfeld === this) leiste.suchfeld = null
                    }
                }
                Component {
                    id: zurueckVorTeil
                    Row {
                        Symbolknopf {
                            zurueckgeben: leiste.zurListe
                            action: teil.e.teile[0].aktion
                            icon.source: "image://symbol/chevron-left"
                            kuerzel: "Alt+Links"
                        }
                        Symbolknopf {
                            zurueckgeben: leiste.zurListe
                            action: teil.e.teile[1].aktion
                            icon.source: "image://symbol/chevron-right"
                            kuerzel: "Alt+Rechts"
                        }
                    }
                }
                // Ansicht als Umschalter mit vier Feldern
                Component {
                    id: ansichtTeil
                    Rectangle {
                        implicitWidth: ansichtReihe.implicitWidth + 4
                        implicitHeight: ansichtReihe.implicitHeight + 4
                        radius: Kirigami.Units.cornerRadius + 2
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.05)
                        Row {
                            id: ansichtReihe
                            anchors.centerIn: parent
                            Repeater {
                                model: teil.e.teile
                                delegate: Symbolknopf {
                                    zurueckgeben: leiste.zurListe
                                    required property var modelData
                                    action: modelData.aktion
                                    icon.source: "image://symbol/" + modelData.symbol
                                    kuerzel: modelData.kuerzel
                                }
                            }
                        }
                    }
                }
            }
        }

        // Was nicht mehr hineinpasst
        Symbolknopf {
            zurueckgeben: leiste.zurListe
            id: mehrKnopf
            visible: leiste.versteckt.length > 0
            icon.source: "image://symbol/chevrons-right"
            beschriftung: qsTr("Weitere Werkzeuge")
            down: mehrMenue.visible
            onPressed: mehrMenue.visible ? mehrMenue.close() : mehrMenue.popup(mehrKnopf, 0, mehrKnopf.height)
            Menue {
                id: mehrMenue
                Instantiator {
                    model: leiste.versteckt
                    delegate: Menuepunkt {
                        required property var modelData
                        text: modelData.text
                        icon.source: "image://symbol/" + modelData.symbol
                        kuerzel: modelData.kuerzel || ""
                        checkable: modelData.aktion ? modelData.aktion.checkable : false
                        checked: modelData.aktion ? modelData.aktion.checked : false
                        enabled: modelData.aktion ? modelData.aktion.enabled : true
                        onTriggered: {
                            if (modelData.aktion)
                                modelData.aktion.trigger()
                            else if (modelData.zeigen)
                                Qt.callLater(() => modelData.zeigen(mehrKnopf))
                        }
                    }
                    onObjectAdded: (i, o) => mehrMenue.insertItem(i, o)
                    onObjectRemoved: (i, o) => mehrMenue.removeItem(o)
                }
            }
        }

        // Im Papierkorb gehört „leeren“ immer dazu, auch ohne eigenen Platz in der Leiste
        Symbolknopf {
            zurueckgeben: leiste.zurListe
            id: korbKnopf
            visible: leiste.fenster.seite.modell.papierkorb && leiste.reihe.indexOf("korbLeeren") < 0
            onVisibleChanged: Qt.callLater(leiste.messen)
            enabled: leiste.fenster.seite.modell.ordneranzahl + leiste.fenster.seite.modell.dateianzahl > 0
            icon.source: "image://symbol/trash-2"
            beschriftung: qsTr("Papierkorb leeren")
            mitText: true
            onClicked: leiste.fenster.seite.liste.papierkorbLeeren()
        }

        // Das Menü, wie bei Dolphin rechts außen, solange die Menüleiste aus ist
        Symbolknopf {
            zurueckgeben: leiste.zurListe
            id: menueKnopf
            visible: !leiste.einstellungen.menueleiste
            onVisibleChanged: Qt.callLater(leiste.messen)
            icon.source: "image://symbol/menu"
            beschriftung: qsTr("Menü")
            down: leiste.fenster.hauptmenue.visible
            onPressed: leiste.fenster.hauptmenue.visible ? leiste.fenster.hauptmenue.close() : leiste.menueZeigen()
        }

        // Ohne Menüleiste ist das hier die oberste Zeile; die Lücke davor ist zum Anfassen
        Fensterknoepfe {
            id: fensterknoepfe
            visible: !leiste.einstellungen.menueleiste
            Layout.leftMargin: griff
            readonly property real griff: Kirigami.Units.gridUnit * 2
            fenster: leiste.fenster
        }
    }
}
