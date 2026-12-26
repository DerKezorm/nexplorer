// Rechte Spalte der Spaltenansicht für eine ausgewählte Datei, wie im Finder: großes Vorschaubild, Name und Art,
// Informationen (mit „Mehr anzeigen“), Schlagworte und Knöpfe zum Öffnen, Ansehen und für die Eigenschaften.
// Die genauen Angaben (Erstellt, Abmessungen, Dauer, Kamera …) liest `Eigenschaften` im Hintergrund, auf
// Netzlaufwerken nicht: dort könnte jeder Zugriff hängen.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtQuick.Window
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

QQC2.ScrollView {
    id: spalte

    // {pfad, name, symbol, ersatz, typname, groesse, geaendert, erstellt, zugriff, schlagworte}
    required property var eintrag
    property bool vorschauen: true
    property bool netz: false
    // Solange die Schnellansicht offen ist, spielt nur sie
    property bool still: false
    onStillChanged: if (still) bildflaeche.schluss()
    property var schlagwortFarben: ({})
    // Alle Angaben statt der wichtigsten (bleibt über die Auswahl hinweg)
    property bool mehr: false

    signal oeffnen()
    signal ansehen()
    signal eigenschaftenZeigen()
    signal schlagwortSetzen(string name, bool an)
    signal schlagwortNeu()
    // Woher die Schlagworte kommen (frisch nach jeder Änderung, nicht nur beim Auswählen)
    property var modell: null

    readonly property string pfad: eintrag.pfad || ""
    // Was sich hier abspielen lässt. Wiedergabelisten nicht: Sie könnten Adressen im Netz aufrufen.
    readonly property bool istVideo: /^video\//.test(eintrag.mime || "")
    readonly property bool abspielbar: !!pfad && !eintrag.istOrdner
        && (istVideo || (/^audio\//.test(eintrag.mime || "") && !/mpegurl|scpls|playlist/.test(eintrag.mime)))
    property bool stumm: false
    // Eine andere Datei, ein anderer Tab oder die Schnellansicht: Hier läuft nichts mehr weiter
    onVisibleChanged: if (!visible) bildflaeche.schluss()
    // Bei einem Foto aus mehreren Dateien (RAW und JPEG) alle: [{pfad, name, groesse}]
    readonly property var fotodateien: eintrag.dateien || []

    QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff
    contentWidth: availableWidth

    Eigenschaften {
        id: angaben
    }
    // Erst wenn die Auswahl einen Augenblick steht: beim Durchlaufen mit den Pfeiltasten nicht jede Datei lesen
    Timer {
        id: verzoegert
        interval: 150
        onTriggered: if (!spalte.netz && spalte.pfad) angaben.zeigen([spalte.pfad])
    }
    onPfadChanged: verzoegert.restart()
    Component.onCompleted: verzoegert.restart()
    Component.onDestruction: angaben.abbrechen()

    readonly property bool angabenDa: angaben.pfade.length === 1 && angaben.pfade[0] === pfad
    readonly property var details: angabenDa && angaben.details ? JSON.parse(angaben.details) : []

    function lang(ms) {
        if (!ms)
            return ""
        const d = new Date(ms)
        return d.toLocaleDateString(Qt.locale(), Locale.LongFormat) + ", "
            + d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }

    // Was unter „Informationen“ steht: die Zeiten, dann was die Datei selbst erzählt; mit „Mehr“ alles
    readonly property var zeilen: {
        const e = eintrag
        const z = []
        const zeit = (name, wert) => { if (wert) z.push([name, lang(wert)]) }
        // Bis die genauen Angaben gelesen sind, die aus der Liste (sonst verschwänden die Zeilen kurz, und alles darunter
        // spränge hoch und wieder herunter)
        zeit(qsTr("Erstellt"), angabenDa && angaben.erstellt ? angaben.erstellt : e.erstellt)
        zeit(qsTr("Geändert"), angabenDa && angaben.geaendert ? angaben.geaendert : e.geaendert)
        zeit(qsTr("Zuletzt geöffnet"), angabenDa && angaben.zugriff ? angaben.zugriff : e.zugriff)
        const d = mehr ? details : details.slice(0, 4)
        for (const zeile of d)
            z.push(zeile)
        if (mehr && angabenDa) {
            if (angaben.programm)
                z.push([qsTr("Öffnet mit"), angaben.programm])
            if (angaben.ort)
                z.push([qsTr("Ort"), angaben.ort])
            if (angaben.ziel)
                z.push([qsTr("Verweist auf"), angaben.ziel])
            if (angaben.rechte)
                z.push([qsTr("Rechte"), angaben.rechte])
            if (angaben.besitzer)
                z.push([qsTr("Besitzer"), angaben.besitzer + (angaben.gruppe ? " · " + angaben.gruppe : "")])
        }
        return z
    }
    readonly property bool gibtMehr: angabenDa && (details.length > 4 || angaben.programm || angaben.ort || angaben.rechte)
    property int modellStand: 0
    Connections {
        target: spalte.modell
        function onDataChanged() { spalte.modellStand++ }
        function onModelReset() { spalte.modellStand++ }
    }
    readonly property var schlagworte: {
        modellStand
        if (!modell || !pfad || netz)
            return []
        return Object.keys(JSON.parse(modell.schlagworteVon([pfad])))
    }

    Menue {
        id: schlagwortWahl
        Instantiator {
            model: { Schlagworte.stand; return JSON.parse(Schlagworte.liste()) }
            delegate: Menuepunkt {
                required property var modelData
                text: modelData.name
                icon.source: "image://symbol/" + (modelData.symbol || "tag") + "/" + modelData.farbe.slice(1)
                checkable: true
                checked: spalte.schlagworte.indexOf(modelData.name) >= 0
                onTriggered: spalte.schlagwortSetzen(modelData.name, checked)
            }
            onObjectAdded: (i, o) => schlagwortWahl.insertItem(i, o)
            onObjectRemoved: (i, o) => schlagwortWahl.removeItem(o)
        }
        Menuetrenner {}
        Menuepunkt {
            text: qsTr("Neues Schlagwort …")
            icon.source: "image://symbol/plus"
            onTriggered: spalte.schlagwortNeu()
        }
    }

    ColumnLayout {
        width: spalte.availableWidth
        spacing: 0

        // Das Bild, so groß, wie die Spalte es zulässt
        Item {
            id: bildflaeche
            // Zählt mit, wenn das Bild gedreht wurde
            readonly property int fassung: Bildwandler.fassung(spalte.pfad, Bildwandler.stand)
            onFassungChanged: verzoegert.restart()
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            Layout.topMargin: Kirigami.Units.gridUnit
            // Ohne Vorschaubild liefert der Anbieter ein einzelnes Pixel: dann das Symbol der Dateiart. Während ein
            // größeres nachlädt, bleibt das bisherige stehen (retainWhileLoading), statt kurz dem Symbol zu weichen.
            readonly property bool mitBild: bild.status !== Image.Error && bild.status !== Image.Null && bild.implicitWidth > 1
            // Angefragte Breite in Gerätepixeln: in Stufen von 256, nur größer werdend und erst, wenn das Ziehen an der
            // Breite kurz ruht; sonst lud jedes Pixel beim Ziehen ein neues Bild und es flackerte
            readonly property real stufe: Math.ceil(width * Screen.devicePixelRatio / 256) * 256
            property real anfrage: 0
            onStufeChanged: if (anfrage === 0) anfrage = stufe; else stufenTakt.restart()
            Timer {
                id: stufenTakt
                interval: 300
                onTriggered: bildflaeche.anfrage = Math.max(bildflaeche.anfrage, bildflaeche.stufe)
            }
            // Für eine andere Datei wieder passend zur jetzigen Breite
            Connections {
                target: spalte
                function onPfadChanged() {
                    bildflaeche.anfrage = bildflaeche.stufe
                }
            }
            readonly property real hoechstens: Kirigami.Units.gridUnit * 20
            // Kleine Bilddateien in ihrer eigenen Größe (aufgeblasen sähen sie verwaschen aus); Vektorgrafiken und
            // Vorschaubilder von Videos, PDFs usw. dürfen die ganze Breite nutzen
            // (Qt vergrößert Rasterbilder bis zur sourceSize, die echte Breite kommt deshalb aus den Angaben)
            readonly property real echteBreite: {
                // Aus dem Netz kommt nur ein kleines Bild
                if (spalte.netz)
                    return bild.implicitWidth * 2
                if (!/\.(png|jpe?g|gif|webp|bmp|avif|tiff?)$/i.test(spalte.pfad))
                    return 0
                const a = spalte.details.find(z => z[0] === qsTr("Abmessungen"))
                const m = a ? /(\d+)\s*×\s*(\d+)/.exec(a[1]) : null
                return m ? Number(m[1]) : 0
            }
            readonly property real bildBreite: echteBreite > 0 ? Math.min(width, echteBreite) : width
            Layout.preferredHeight: mitBild
                ? Math.min(hoechstens, bildBreite * bild.implicitHeight / Math.max(1, bild.implicitWidth))
                : Math.min(width, Kirigami.Units.gridUnit * 9)

            // Abspielen gleich hier, statt nur das Vorschaubild zu zeigen
            property bool spielt: false
            property bool gehtNicht: false
            function abspielen() {
                gehtNicht = false
                spielt = true
            }
            function schluss() {
                spielt = false
                gehtNicht = false
            }
            Connections {
                target: spalte
                function onPfadChanged() { bildflaeche.schluss() }
            }

            Image {
                id: bild
                anchors.centerIn: parent
                width: bildflaeche.bildBreite
                height: parent.height
                visible: bildflaeche.mitBild
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                retainWhileLoading: true
                // Fotos vom Telefon liegen oft quer in der Datei und sagen nur, wie herum sie gehören
                autoTransform: true
                // Die Breite bestimmt die Größe; die Höhe folgt dem Seitenverhältnis (sonst schaukelt es sich auf)
                sourceSize.width: Math.max(256, bildflaeche.anfrage)
                sourceSize.height: bildflaeche.hoechstens * Screen.devicePixelRatio
                // Bilder selbst (scharf, auch SVG), alles andere als Vorschaubild, im Netz das kleine aus der Datei
                source: !spalte.vorschauen || !spalte.pfad ? ""
                    : !spalte.netz && /\.(png|jpe?g|gif|webp|svg|bmp|avif|tiff?)$/i.test(spalte.pfad) && Bildwandler.harmlos(spalte.pfad)
                    ? "file://" + spalte.pfad.split("/").map(encodeURIComponent).join("/") + (bildflaeche.fassung ? "#" + bildflaeche.fassung : "")
                    : "image://vorschau/netz" + Math.floor(spalte.eintrag.geaendert || 0) + "-" + bildflaeche.fassung + "/" + encodeURIComponent(spalte.pfad)
            }
            Symbol {
                anchors.centerIn: parent
                visible: !bildflaeche.mitBild
                width: Math.min(parent.width * 0.7, Kirigami.Units.gridUnit * 8)
                height: width
                source: spalte.eintrag.symbol || ""
                fallback: spalte.eintrag.ersatz || "unknown"
            }

            HoverHandler {
                id: bildMaus
                enabled: spalte.abspielbar
            }
            // Ohne Maus (Tippen auf dem Bildschirm) genügt ein Tippen auf das Bild
            TapHandler {
                enabled: spalte.abspielbar && !bildflaeche.spielt
                onTapped: bildflaeche.abspielen()
            }
            QQC2.AbstractButton {
                id: abspielknopf
                anchors.centerIn: parent
                z: 1
                width: Math.round(Kirigami.Units.gridUnit * 3)
                height: width
                focusPolicy: Qt.NoFocus
                visible: spalte.abspielbar && !bildflaeche.spielt && opacity > 0
                opacity: bildMaus.hovered ? 1 : 0
                Behavior on opacity {
                    NumberAnimation { duration: Kirigami.Units.shortDuration }
                }
                Accessible.name: qsTr("Abspielen")
                onClicked: bildflaeche.abspielen()
                background: Rectangle {
                    radius: width / 2
                    color: Qt.rgba(0, 0, 0, abspielknopf.down ? 0.8 : abspielknopf.hovered ? 0.7 : 0.55)
                    border.color: Qt.rgba(1, 1, 1, 0.6)
                }
                contentItem: Item {
                    Symbol {
                        anchors.centerIn: parent
                        width: Kirigami.Units.iconSizes.medium
                        height: width
                        source: "image://symbol/play/ffffff"
                    }
                }
            }
            Loader {
                id: spielerLader
                anchors.centerIn: parent
                // So breit wie das Bild davor, damit keine schwarzen Balken danebenstehen; die Leiste braucht aber Platz
                width: spalte.istVideo && bildflaeche.mitBild
                    ? Math.min(parent.width, Math.max(bild.paintedWidth, Kirigami.Units.gridUnit * 12)) : parent.width
                height: parent.height
                z: 2
                active: bildflaeche.spielt
                // Erst jetzt: Die Wiedergabe von Qt lädt niemand, der nur blättert
                onActiveChanged: if (active) setSource(Qt.resolvedUrl("Vorschauspieler.qml"), {
                    adresse: spalte.eintrag.uri,
                    mitBild: spalte.istVideo,
                    stumm: spalte.stumm
                })
                Connections {
                    target: spielerLader.item
                    function onFertig() { bildflaeche.schluss() }
                    function onGescheitert() {
                        bildflaeche.spielt = false
                        bildflaeche.gehtNicht = true
                    }
                    function onStummChanged() { spalte.stumm = spielerLader.item.stumm }
                }
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            visible: bildflaeche.gehtNicht
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            opacity: 0.7
            text: qsTr("Lässt sich hier nicht abspielen.")
        }

        // Name und Art
        Kirigami.Heading {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.gridUnit
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            level: 3
            text: spalte.eintrag.name || ""
            // Was aus Dateien kommt, ist hier und unten immer reiner Text: HTML darin lüde sonst Bilder nach
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            maximumLineCount: 4
            elide: Text.ElideMiddle
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            textFormat: Text.PlainText
            text: (spalte.eintrag.typname || "")
                + (spalte.eintrag.groesse !== undefined && !spalte.eintrag.istOrdner
                   ? " · " + Qt.locale().formattedDataSize(spalte.eintrag.groesse, 1) : "")
            opacity: 0.7
            wrapMode: Text.Wrap
        }
        // Ein Foto aus mehreren Dateien: welche es sind
        RowLayout {
            visible: spalte.fotodateien.length > 0
            Layout.topMargin: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing
            Fotozeichen {
                zeichen: spalte.eintrag.fotozeichen || ""
            }
            QQC2.Label {
                text: qsTr("1 Foto, eine Datei|1 Foto, %Ln Dateien", "", spalte.fotodateien.length)
                font.weight: Font.DemiBold
            }
        }
        Repeater {
            model: spalte.fotodateien
            delegate: RowLayout {
                required property var modelData
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    Layout.fillWidth: true
                    text: modelData.name
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                }
                QQC2.Label {
                    text: Qt.locale().formattedDataSize(modelData.groesse, 1)
                    opacity: 0.7
                }
            }
        }
        // Bei einer Suche im Inhalt: wo das Gesuchte steht
        Rectangle {
            visible: (spalte.eintrag.fundstelle || "") !== ""
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            implicitHeight: fund.implicitHeight + 2 * Kirigami.Units.smallSpacing
            radius: Kirigami.Units.cornerRadius
            color: Qt.alpha(Kirigami.Theme.highlightColor, 0.12)
            border.color: Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
            RowLayout {
                id: fund
                anchors { fill: parent; margins: Kirigami.Units.smallSpacing }
                spacing: Kirigami.Units.smallSpacing
                Symbol {
                    Layout.alignment: Qt.AlignTop
                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                    Layout.preferredHeight: Layout.preferredWidth
                    source: "image://symbol/file-search"
                    opacity: 0.7
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    text: spalte.eintrag.fundstelle || ""
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    maximumLineCount: 5
                    elide: Text.ElideRight
                    font: Kirigami.Theme.smallFont
                }
            }
        }

        Kirigami.Separator {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.largeSpacing * 2
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            opacity: 0.5
        }

        // Informationen
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            QQC2.Label {
                Layout.fillWidth: true
                text: qsTr("Informationen")
                font.weight: Font.DemiBold
            }
            QQC2.Label {
                // Der Platz bleibt, auch solange noch nicht feststeht, ob es mehr gibt: sonst rückt die Zeile nach
                opacity: spalte.gibtMehr || spalte.mehr ? 1 : 0
                enabled: spalte.gibtMehr || spalte.mehr
                text: spalte.mehr ? qsTr("Weniger anzeigen") : qsTr("Mehr anzeigen")
                color: Kirigami.Theme.linkColor
                font.underline: mehrMaus.containsMouse
                MouseArea {
                    id: mehrMaus
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: spalte.mehr = !spalte.mehr
                }
            }
        }
        Repeater {
            model: spalte.zeilen
            delegate: RowLayout {
                required property var modelData
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.leftMargin: Kirigami.Units.gridUnit
                Layout.rightMargin: Kirigami.Units.gridUnit
                spacing: Kirigami.Units.largeSpacing
                QQC2.Label {
                    Layout.alignment: Qt.AlignTop
                    Layout.maximumWidth: spalte.availableWidth * 0.4
                    text: modelData[0]
                    textFormat: Text.PlainText
                    opacity: 0.7
                    elide: Text.ElideRight
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignTop
                    horizontalAlignment: Text.AlignRight
                    text: modelData[1]
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                }
            }
        }

        // Schlagworte (auf Netzlaufwerken liest nexplorer sie nicht)
        Kirigami.Separator {
            visible: !spalte.netz
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.largeSpacing * 2
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            opacity: 0.5
        }
        QQC2.Label {
            visible: !spalte.netz
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            text: qsTr("Schlagworte")
            font.weight: Font.DemiBold
        }
        Flow {
            visible: !spalte.netz
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: spalte.schlagworte
                delegate: Rectangle {
                    required property string modelData
                    readonly property color farbe: spalte.schlagwortFarben[modelData] || "#7f8c8d"
                    width: reihe.implicitWidth + Kirigami.Units.largeSpacing * 2
                    height: Math.round(Kirigami.Units.gridUnit * 1.3)
                    radius: height / 2
                    color: Qt.alpha(farbe, 0.18)
                    Row {
                        id: reihe
                        anchors.centerIn: parent
                        spacing: Kirigami.Units.smallSpacing
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.round(Kirigami.Units.gridUnit * 0.5)
                            height: width
                            radius: width / 2
                            color: parent.parent.farbe
                        }
                        QQC2.Label {
                            text: parent.parent.modelData
                            textFormat: Text.PlainText
                        }
                    }
                }
            }
            QQC2.Label {
                id: schlagwortLink
                height: Math.round(Kirigami.Units.gridUnit * 1.3)
                verticalAlignment: Text.AlignVCenter
                text: spalte.schlagworte.length ? qsTr("Ändern …") : qsTr("Schlagworte hinzufügen …")
                color: Kirigami.Theme.linkColor
                font.underline: schlagwortMaus.containsMouse
                MouseArea {
                    id: schlagwortMaus
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: schlagwortWahl.popup(schlagwortLink, 0, schlagwortLink.height)
                }
            }
        }

        // Bewertung (wie Dolphins Informationsleiste), ein Klick setzt sie gleich
        RowLayout {
            visible: !spalte.netz
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                text: qsTr("Bewertung")
                font.weight: Font.DemiBold
            }
            Sterne {
                id: sternchen
                property int stand: 0
                wert: { stand; spalte.modellStand; return spalte.pfad && !spalte.netz ? Metadaten.bewertung(spalte.pfad) : 0 }
                onGewaehlt: w => {
                    // Ein Foto wird mit allen seinen Dateien bewertet
                    for (const p of spalte.fotodateien.length > 0 ? spalte.fotodateien.map(d => d.pfad) : [spalte.pfad]) {
                        const f = Metadaten.bewertungSetzen(p, w)
                        if (f)
                            bewertungsFehler.text = f
                    }
                    stand++
                }
            }
            Item { Layout.fillWidth: true }
        }
        // Kommentar (aus den Eigenschaften oder Dolphin), nur wenn es einen gibt
        QQC2.Label {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            text: { sternchen.stand; spalte.modellStand; return spalte.pfad && !spalte.netz ? Metadaten.kommentar(spalte.pfad) : "" }
            textFormat: Text.PlainText
            visible: text !== ""
            wrapMode: Text.Wrap
            maximumLineCount: 6
            elide: Text.ElideRight
            font.italic: true
            opacity: 0.8
        }
        QQC2.Label {
            id: bewertungsFehler
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit
            Layout.rightMargin: Kirigami.Units.gridUnit
            visible: text !== ""
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.Wrap
            Connections {
                target: spalte
                function onPfadChanged() { bewertungsFehler.text = "" }
            }
        }

        // Schnell etwas damit tun
        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Kirigami.Units.gridUnit * 1.5
            Layout.bottomMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing
            Repeater {
                model: [
                    { name: qsTr("Öffnen"), symbol: "square-arrow-out-up-right",
                      tip: angaben.programm && spalte.angabenDa ? qsTr("Mit %1 öffnen").arg(angaben.programm) : "" },
                    { name: qsTr("Ansehen"), symbol: "eye", tip: qsTr("Schnellansicht (Leertaste)") },
                    { name: qsTr("Mehr …"), symbol: "info", tip: qsTr("Eigenschaften (Alt+Eingabe)") },
                ]
                delegate: QQC2.AbstractButton {
                    id: aktion
                    required property var modelData
                    required property int index
                    implicitWidth: Kirigami.Units.gridUnit * 4
                    implicitHeight: inhalt.implicitHeight
                    hoverEnabled: true
                    Accessible.name: modelData.name
                    QQC2.ToolTip.text: modelData.tip
                    QQC2.ToolTip.visible: hovered && modelData.tip !== ""
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onClicked: index === 0 ? spalte.oeffnen() : index === 1 ? spalte.ansehen() : spalte.eigenschaftenZeigen()
                    contentItem: Column {
                        id: inhalt
                        spacing: Kirigami.Units.smallSpacing
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            width: Math.round(Kirigami.Units.gridUnit * 2.2)
                            height: width
                            radius: width / 2
                            color: Qt.alpha(Kirigami.Theme.textColor, aktion.down ? 0.18 : aktion.hovered ? 0.12 : 0.07)
                            Symbol {
                                anchors.centerIn: parent
                                width: Kirigami.Units.iconSizes.small
                                height: width
                                source: "image://symbol/" + aktion.modelData.symbol
                            }
                        }
                        QQC2.Label {
                            anchors.horizontalCenter: parent.horizontalCenter
                            textFormat: Text.PlainText
                            text: aktion.modelData.name
                            font: Kirigami.Theme.smallFont
                            opacity: 0.8
                        }
                    }
                }
            }
        }
    }
}
