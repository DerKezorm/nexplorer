// Die Tabs eines Bereichs. Die Leiste liegt etwas tiefer; der aktive Tab hat die Farbe der Ansicht darunter und geht
// ohne Linie in sie über. Den Strich in der Akzentfarbe oben trägt nur der aktive Tab des aktiven Bereichs, so sieht
// man sofort, welcher Bereich gemeint ist. × beim Darüberfahren (beim aktiven immer), + und ⌄ (alle Tabs dieses
// Bereichs) fest am rechten Rand. Passen die Tabs nicht, werden sie erst schmaler, dann erscheinen ‹ › zum Blättern;
// der aktive Tab rollt immer ins Bild, das Mausrad blättert waagerecht. Mittelklick schließt, Doppelklick auf die
// freie Fläche öffnet einen neuen Tab, Ziehen daran verschiebt das Fenster, Rechtsklick hat das Menü des Tabs. Zieht man Dateien über einen Tab, öffnet er
// sich nach einem Augenblick, lässt man sie auf ihm los, landen sie in seinem Ordner. Einen Tab selbst zieht man mit der Maus ab der Schwelle des Systems: woanders einreihen,
// andocken, mit Strg kopieren (die Ziele zeigt Anordnung.qml).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Rectangle {
    id: leiste

    required property var anordnung
    required property var fenster
    property string bid: ""
    property bool aktiv: false
    // Das Gegenüber (wohin „hinüber“ geht) trägt bei mehr als zwei Bereichen einen blassen Strich
    readonly property bool gegenueber: anordnung.anzahl > 2 && anordnung.gegenueberId === bid

    // Die Tabs nur neu setzen, wenn sie sich wirklich ändern: sonst baute die Liste bei jeder Änderung am Baum (etwa
    // beim Ziehen einer Naht) alle Tabs neu
    readonly property var knoten: anordnung.knoten(bid)
    readonly property string schluessel: knoten ? knoten.tabs.join("|") : ""
    readonly property int aktivIndex: knoten ? knoten.a : 0
    property var tabListe: []
    onSchluesselChanged: tabListe = knoten ? knoten.tabs.slice() : []
    Component.onCompleted: tabListe = knoten ? knoten.tabs.slice() : []

    readonly property real mindestBreite: Kirigami.Units.gridUnit * 6
    readonly property real hoechstBreite: Kirigami.Units.gridUnit * 15
    // Platz für die Tabs neben + und ⌄; passen sie auch mit der Mindestbreite nicht, kommen ‹ › dazu
    readonly property real frei: width - knoepfe.width - 2 * Kirigami.Units.smallSpacing
    readonly property bool ueberlauf: tabListe.length * mindestBreite > frei + 1
    readonly property real tabBreite: ueberlauf ? mindestBreite
        : Math.floor(Math.max(mindestBreite, Math.min(hoechstBreite, frei / Math.max(1, tabListe.length))))
    readonly property bool dunkel: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor)
                                   === Kirigami.ColorUtils.Dark

    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    Kirigami.Theme.inherit: false
    // Etwas tiefer als die Ansicht: im Dunkeln dunkler, im Hellen grauer
    color: Qt.tint(Kirigami.Theme.backgroundColor, dunkel ? Qt.rgba(0, 0, 0, 0.32) : Qt.rgba(0, 0, 0, 0.07))

    // Den aktiven Tab ins Bild holen
    function zeigeAktiven() {
        if (aktivIndex >= 0 && aktivIndex < tabListe.length)
            reihe.positionViewAtIndex(aktivIndex, ListView.Contain)
    }
    onAktivIndexChanged: Qt.callLater(zeigeAktiven)
    onTabListeChanged: Qt.callLater(zeigeAktiven)
    onTabBreiteChanged: Qt.callLater(zeigeAktiven)

    // Beim Ziehen eines Tabs über dieser Leiste: vor welchen Tab er käme und wo die Marke dafür steht (`p` und `x` in
    // der Fläche der Anordnung). Am Rand einer übervollen Leiste rollt sie dabei weiter.
    function stelleBei(p) {
        const q = reihe.mapFromItem(anordnung, p.x, p.y)
        const rand = Kirigami.Units.gridUnit * 1.5
        if (ueberlauf && q.x < rand)
            reihe.contentX = Math.max(0, reihe.contentX - tabBreite / 6)
        else if (ueberlauf && q.x > reihe.width - rand)
            reihe.contentX = Math.max(0, Math.min(reihe.contentWidth - reihe.width, reihe.contentX + tabBreite / 6))
        const n = tabListe.length
        const stelle = Math.max(0, Math.min(n, Math.floor((q.x + reihe.contentX) / tabBreite + 0.5)))
        const x = Math.max(0, Math.min(reihe.width, stelle * tabBreite - reihe.contentX))
        return { stelle: stelle, x: reihe.mapToItem(anordnung, x, 0).x }
    }

    function blaettern(schritt) {
        const ziel = Math.max(0, Math.min(reihe.contentWidth - reihe.width, reihe.contentX + schritt))
        rollen.to = ziel
        rollen.restart()
    }
    NumberAnimation {
        id: rollen
        target: reihe
        property: "contentX"
        duration: Kirigami.Units.shortDuration
        easing.type: Easing.OutCubic
    }

    // Linie unten, außer unter dem aktiven Tab (der geht in die Ansicht über)
    Rectangle {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: 1
        z: 1
        color: Qt.alpha(Kirigami.Theme.textColor, 0.14)
    }

    // Doppelklick auf die freie Fläche: neuer Tab in diesem Bereich
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton
        onPressed: m => {
            ab = Qt.point(m.x, m.y)
            leiste.anordnung.tabZeigen(leiste.anordnung.aktivTab(leiste.bid))
        }
        onDoubleClicked: leiste.anordnung.neuerTab("", leiste.anordnung.aktivTab(leiste.bid), true)
        // Ziehen verschiebt das Fenster, wie in Browsern (die Titelleiste ist unsere eigene, Fenster.qml)
        property point ab
        onPositionChanged: m => {
            if (Math.abs(m.x - ab.x) + Math.abs(m.y - ab.y) > Application.styleHints.startDragDistance)
                leiste.fenster.startSystemMove()
        }
    }

    // Das Mausrad blättert waagerecht
    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: ereignis => {
            if (!leiste.ueberlauf)
                return
            const d = ereignis.angleDelta.y !== 0 ? -ereignis.angleDelta.y : -ereignis.angleDelta.x
            reihe.contentX = Math.max(0, Math.min(reihe.contentWidth - reihe.width, reihe.contentX + d / 2))
        }
    }

    Row {
        id: links
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom; leftMargin: leiste.ueberlauf ? Kirigami.Units.smallSpacing : 0 }
        visible: leiste.ueberlauf
        width: visible ? implicitWidth : 0
        z: 2
        Symbolknopf {
            anchors.verticalCenter: parent.verticalCenter
            icon.source: "image://symbol/chevron-left"
            beschriftung: qsTr("Nach links blättern")
            enabled: reihe.contentX > 0
            focusPolicy: Qt.NoFocus
            onClicked: leiste.blaettern(-leiste.tabBreite)
        }
        Symbolknopf {
            anchors.verticalCenter: parent.verticalCenter
            icon.source: "image://symbol/chevron-right"
            beschriftung: qsTr("Nach rechts blättern")
            enabled: reihe.contentX < reihe.contentWidth - reihe.width - 1
            focusPolicy: Qt.NoFocus
            onClicked: leiste.blaettern(leiste.tabBreite)
        }
    }

    ListView {
        id: reihe
        anchors { left: links.right; top: parent.top; bottom: parent.bottom; right: knoepfe.left
                  leftMargin: leiste.ueberlauf ? Kirigami.Units.smallSpacing : 0; rightMargin: Kirigami.Units.smallSpacing }
        orientation: ListView.Horizontal
        // Geblättert wird mit ‹ › und dem Mausrad; Ziehen bleibt den Tabs
        interactive: false
        clip: true
        z: 2
        boundsBehavior: Flickable.StopAtBounds
        model: leiste.tabListe
        delegate: Tab {}
    }

    // Fest am Rand, nie zwischen den Tabs (QQC2.ToolButton zeigt im KDE-Stil keine eigenen Symbole)
    Row {
        id: knoepfe
        anchors { right: parent.right; rightMargin: Kirigami.Units.smallSpacing; verticalCenter: parent.verticalCenter }
        z: 2
        Symbolknopf {
            icon.source: "image://symbol/plus"
            beschriftung: qsTr("Neuer Tab")
            kuerzel: "Strg+T"
            focusPolicy: Qt.NoFocus
            onClicked: leiste.anordnung.neuerTab("", leiste.anordnung.aktivTab(leiste.bid), true)
        }
        Symbolknopf {
            id: alleKnopf
            icon.source: "image://symbol/chevron-down"
            beschriftung: qsTr("Alle Tabs dieses Bereichs")
            focusPolicy: Qt.NoFocus
            onClicked: {
                alleMenue.parent = alleKnopf
                alleMenue.x = alleKnopf.width - alleMenue.width
                alleMenue.y = alleKnopf.height
                alleMenue.open()
            }
        }
    }

    Menue {
        id: alleMenue
        Instantiator {
            model: leiste.tabListe
            delegate: Menuepunkt {
                required property string modelData
                required property int index
                text: leiste.anordnung.tabTitel(modelData)
                icon.source: "image://symbol/" + leiste.anordnung.tabSymbol(modelData)
                checkable: true
                checked: index === leiste.aktivIndex
                onTriggered: leiste.anordnung.tabZeigen(modelData)
            }
            onObjectAdded: (i, o) => alleMenue.insertItem(i, o)
            onObjectRemoved: (i, o) => alleMenue.removeItem(o)
        }
    }

    component Tab: QQC2.AbstractButton {
        id: tab
        required property string modelData
        required property int index
        readonly property string t: modelData
        // Vorne in diesem Bereich
        readonly property bool vorne: index === leiste.aktivIndex
        readonly property var seite: leiste.anordnung.seiteVon(t)

        width: leiste.tabBreite
        height: reihe.height
        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        // Wird gezogen: bleibt blass an seinem Platz
        opacity: leiste.anordnung.gezogen === t ? 0.35 : 1
        text: { seite; return leiste.anordnung.tabTitel(t) }
        Accessible.name: text
        readonly property string pfad: { seite; return leiste.anordnung.tabPfad(t) }
        readonly property bool ueber: hovered || maus.containsMouse
        QQC2.ToolTip.text: pfad + (vorne && leiste.gegenueber ? "\n" + qsTr("Hierhin geht „Kopieren nach …“") : "")
        QQC2.ToolTip.visible: ueber && !zu.hovered && leiste.anordnung.gezogen === ""
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay

        // Klicken zeigt den Tab, Ziehen ab der Schwelle des Systems zieht ihn (unter dem Inhalt, damit das × seinen
        // Klick behält)
        MouseArea {
            id: maus
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton
            hoverEnabled: true
            preventStealing: true
            property point start
            property bool zieht: false
            function punkt(m) {
                return mapToItem(leiste.anordnung, m.x, m.y)
            }
            onPressed: m => {
                start = Qt.point(m.x, m.y)
                zieht = false
                leiste.anordnung.tabZeigen(tab.t)
            }
            onPositionChanged: m => {
                if (!pressed)
                    return
                const strg = (m.modifiers & Qt.ControlModifier) !== 0
                if (!zieht && Math.hypot(m.x - start.x, m.y - start.y) >= Qt.styleHints.startDragDistance) {
                    zieht = true
                    leiste.anordnung.ziehenBeginnen(tab.t, punkt(m), strg)
                } else if (zieht) {
                    leiste.anordnung.ziehenBewegen(punkt(m), strg)
                }
            }
            onReleased: {
                if (zieht) {
                    zieht = false
                    // Erst danach umbauen: die Leiste kann dabei diesen Tab abgeben
                    Qt.callLater(leiste.anordnung.ziehenEnde)
                }
            }
            onCanceled: {
                if (zieht) {
                    zieht = false
                    leiste.anordnung.ziehenAbbrechen()
                }
            }
        }

        TapHandler {
            acceptedButtons: Qt.MiddleButton
            onTapped: leiste.fenster.tabSchliessen(tab.t)
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: {
                tabMenue.t = tab.t
                tabMenue.popup()
            }
        }
        // Dateien darüber halten: nach einem Augenblick zeigt der Bereich diesen Tab. Auf dem Tab loslassen: in seinen
        // Ordner, mit derselben Frage wie beim Ablegen in der Liste.
        DropArea {
            id: dateiAblage
            anchors.fill: parent
            keys: ["text/uri-list"]
            onEntered: ziehen => {
                ziehen.accept(Qt.CopyAction)
                if (!tab.vorne || !leiste.aktiv)
                    oeffnenUhr.start()
            }
            onExited: oeffnenUhr.stop()
            onDropped: ablage => {
                oeffnenUhr.stop()
                const uris = Array.from(ablage.urls, u => u.toString())
                // „kopiert“ an die Quelle, damit sie nichts selbst löscht; die Arbeit machen wir
                ablage.accept(leiste.anordnung.dateienAblegen(tab.t, uris) ? Qt.CopyAction : Qt.IgnoreAction)
            }
            Timer {
                id: oeffnenUhr
                interval: 700
                onTriggered: leiste.anordnung.tabZeigen(tab.t)
            }
        }

        background: Item {
            Rectangle {
                anchors.fill: parent
                // Der vordere deckt die Linie unten ab und geht so in die Ansicht über
                anchors.bottomMargin: tab.vorne ? -1 : 1
                color: dateiAblage.containsDrag ? Qt.alpha(Kirigami.Theme.highlightColor, 0.3)
                    : tab.vorne ? Kirigami.Theme.backgroundColor
                    : Qt.alpha(Kirigami.Theme.textColor, tab.ueber ? 0.06 : 0)
                Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
            }
            // Strich in der Akzentfarbe nur am vorderen Tab des aktiven Bereichs, blass am Gegenüber
            Rectangle {
                visible: tab.vorne && (leiste.aktiv || leiste.gegenueber)
                anchors { left: parent.left; right: parent.right; top: parent.top }
                height: 2
                color: leiste.aktiv ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
            }
            // Feine Trennlinie zwischen zwei Tabs, die beide nicht vorn sind
            Rectangle {
                visible: !tab.vorne && tab.index > 0 && tab.index - 1 !== leiste.aktivIndex
                x: 0
                width: 1
                anchors { top: parent.top; bottom: parent.bottom; margins: Kirigami.Units.smallSpacing + 1 }
                color: Qt.alpha(Kirigami.Theme.textColor, 0.15)
            }
            // Der vordere Tab hat seitlich eine Kante, wie ein Reiter
            Rectangle {
                visible: tab.vorne && tab.index > 0
                x: 0
                width: 1
                height: parent.height
                color: Qt.alpha(Kirigami.Theme.textColor, 0.14)
            }
            Rectangle {
                visible: tab.vorne
                x: parent.width - 1
                width: 1
                height: parent.height
                color: Qt.alpha(Kirigami.Theme.textColor, 0.14)
            }
        }

        contentItem: Item {
            // Über der Maus des Tabs
            z: 1
            Symbolknopf {
                id: zu
                anchors { left: parent.left; leftMargin: Kirigami.Units.smallSpacing; verticalCenter: parent.verticalCenter }
                // Beim Darüberfahren, beim vorderen immer, solange er breit genug ist, dass der Name daneben Platz hat
                visible: (tab.ueber || zu.hovered || (tab.vorne && tab.width > Kirigami.Units.gridUnit * 8))
                         && tab.width > Kirigami.Units.gridUnit * 4
                width: Math.round(Kirigami.Units.gridUnit * 1.25)
                height: width
                padding: 1
                focusPolicy: Qt.NoFocus
                icon.source: "image://symbol/x"
                icon.width: Math.round(Kirigami.Units.iconSizes.small * 0.8)
                icon.height: Math.round(Kirigami.Units.iconSizes.small * 0.8)
                beschriftung: qsTr("Tab schließen")
                kuerzel: "Strg+W"
                onClicked: leiste.fenster.tabSchliessen(tab.t)
            }
            RowLayout {
                anchors.centerIn: parent
                // Platz fürs × nur, wenn es zu sehen ist; der Name wird dann mit „…“ gekürzt statt zu verschwinden
                width: Math.max(0, Math.min(implicitWidth, parent.width - 2 * Kirigami.Units.smallSpacing
                                            - (zu.visible ? 2 * (zu.width + Kirigami.Units.smallSpacing) : 0)))
                spacing: Kirigami.Units.smallSpacing
                Symbol {
                    // In sehr schmalen Tabs zählt der Name mehr als das Symbol
                    visible: tab.width > Kirigami.Units.gridUnit * 5
                    source: { tab.seite; return "image://symbol/" + leiste.anordnung.tabSymbol(tab.t) }
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                    opacity: tab.vorne ? 1 : 0.55
                }
                QQC2.Label {
                    id: namen
                    Layout.fillWidth: true
                    textFormat: Text.PlainText
                    text: tab.text
                    elide: Text.ElideMiddle
                    opacity: tab.vorne ? 1 : 0.7
                    font.weight: tab.vorne && leiste.aktiv ? Font.Medium : Font.Normal
                }
            }
        }
    }

    Menue {
        id: tabMenue
        property string t: ""
        Menuepunkt {
            text: qsTr("Neuer Tab")
            icon.source: "image://symbol/plus"
            kuerzel: "Strg+T"
            onTriggered: leiste.anordnung.neuerTab("", tabMenue.t, true)
        }
        Menuepunkt {
            text: qsTr("Tab duplizieren")
            icon.source: "image://symbol/copy-plus"
            onTriggered: leiste.fenster.tabDuplizieren(tabMenue.t)
        }
        Menuepunkt {
            text: qsTr("In neues Fenster verschieben")
            icon.source: "image://symbol/app-window"
            onTriggered: leiste.fenster.tabAbtrennen(tabMenue.t)
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("Andere Tabs schließen")
            icon.source: "image://symbol/list-x"
            enabled: leiste.tabListe.length > 1
            onTriggered: leiste.fenster.andereTabsSchliessen(tabMenue.t)
        }
        Menuepunkt {
            text: qsTr("Tab schließen")
            icon.source: "image://symbol/x"
            kuerzel: "Strg+W"
            onTriggered: leiste.fenster.tabSchliessen(tabMenue.t)
        }
    }
}
