// Eine Spalte der Spaltenansicht (wie im Finder): ein Ordner mit eigenem Ordnermodell, das nur hineinschaut. Steht
// links der aktiven Spalte (dann ist `markiert` der Ordner, in dem es weitergeht) oder rechts als Vorschau des
// ausgewählten Ordners. Was hier passiert, entscheidet die Dateiliste: die Spalte meldet nur Klicks.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Item {
    id: spalte

    required property string ort
    // Wie die eigentliche Liste: versteckte Dateien, Ordner zuerst, Sortierung
    required property var vorbild
    property string markiert: ""
    // Endungen an Dateinamen zeigen (Einstellung)
    property bool endungen: true

    signal gewaehlt(string pfad, bool rechts)
    signal geoeffnet(string pfad, bool istOrdner)
    signal breiteZiehen(real px)
    signal breiteFertig()
    // Siehe Spaltengriff.teiler
    property real griffTeiler: 1
    // Die Breite, von der das Ziehen ausgeht (die Spalte selbst kann am Fensterrand schmaler sein)
    property real griffBreite: width

    Ordnermodell {
        id: inhalt
        nebenbei: true
        onLaedtChanged: if (!laedt) Qt.callLater(spalte.zeigeMarkiert)
    }

    Component.onCompleted: {
        inhalt.versteckteZeigen(vorbild.versteckte)
        inhalt.ordnerZuerstSetzen(vorbild.ordner_zuerst)
        inhalt.sortierungSetzen(vorbild.spalte, vorbild.absteigend)
        inhalt.fotosSetzen(vorbild.fotos)
        if (ort)
            inhalt.zeigen(ort, [])
    }
    onOrtChanged: if (ort) inhalt.zeigen(ort, [])
    onMarkiertChanged: zeigeMarkiert()
    Connections {
        target: spalte.vorbild
        function onVersteckteChanged() { inhalt.versteckteZeigen(spalte.vorbild.versteckte) }
        function onOrdner_zuerstChanged() { inhalt.ordnerZuerstSetzen(spalte.vorbild.ordner_zuerst) }
        function onFotosChanged() { inhalt.fotosSetzen(spalte.vorbild.fotos) }
        function onSpalteChanged() { inhalt.sortierungSetzen(spalte.vorbild.spalte, spalte.vorbild.absteigend) }
        function onAbsteigendChanged() { inhalt.sortierungSetzen(spalte.vorbild.spalte, spalte.vorbild.absteigend) }
    }

    function zeigeMarkiert() {
        const i = markiert ? inhalt.zeileVon(markiert) : -1
        if (i >= 0)
            zeilen.positionViewAtIndex(i, ListView.Contain)
    }

    QQC2.ScrollView {
        anchors.fill: parent
        anchors.rightMargin: 1
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ListView {
            id: zeilen
            model: inhalt
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true

            delegate: Item {
                id: zeile
                required property string name
                required property string pfad
                required property bool istOrdner
                required property string symbol
                required property string ersatz
                required property bool versteckt
                required property string git
                required property string fotozeichen
                required property string fotodateien

                readonly property bool drin: pfad === spalte.markiert

                Accessible.role: Accessible.ListItem
                Accessible.name: istOrdner ? qsTr("%1, Ordner").arg(name) : name
                Accessible.selectable: true
                Accessible.selected: drin
                Accessible.onPressAction: spalte.gewaehlt(pfad, false)

                width: ListView.view.width
                height: Math.round(Kirigami.Units.gridUnit * 1.6)

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 2
                    anchors.rightMargin: 2
                    radius: Kirigami.Units.cornerRadius
                    color: zeile.drin ? Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
                         : maus.containsMouse ? Qt.alpha(Kirigami.Theme.textColor, 0.06) : "transparent"
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: Kirigami.Units.largeSpacing
                    anchors.rightMargin: Kirigami.Units.smallSpacing
                    spacing: Kirigami.Units.smallSpacing
                    opacity: zeile.versteckt ? 0.6 : 1

                    Symbol {
                        source: zeile.symbol
                        fallback: zeile.ersatz || "unknown"
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: implicitWidth
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        text: spalte.endungen || zeile.istOrdner || zeile.name.lastIndexOf(".") <= 0 ? zeile.name
                            : zeile.name.slice(0, zeile.name.lastIndexOf("."))
                        elide: Text.ElideMiddle
                        opacity: zeile.git === "I" ? 0.55 : 1
                    }
                    Gitzeichen {
                        zeichen: zeile.git
                    }
                    Fotozeichen {
                        zeichen: zeile.fotozeichen
                        dateien: zeile.fotodateien
                    }
                    Symbol {
                        visible: zeile.istOrdner
                        source: "image://symbol/chevron-right"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        opacity: 0.55
                    }
                }

                MouseArea {
                    id: maus
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: m => spalte.gewaehlt(zeile.pfad, m.button === Qt.RightButton)
                    onDoubleClicked: m => {
                        if (m.button === Qt.LeftButton)
                            spalte.geoeffnet(zeile.pfad, zeile.istOrdner)
                    }
                }
            }

            QQC2.Label {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.largeSpacing * 2
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                visible: !inhalt.laedt && zeilen.count === 0
                textFormat: Text.PlainText
                text: inhalt.fehler || qsTr("Leer")
                opacity: 0.7
            }
        }
    }

    Spaltengriff {
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        breite: spalte.griffBreite
        teiler: spalte.griffTeiler
        onGezogen: px => spalte.breiteZiehen(px)
        onLosgelassen: spalte.breiteFertig()
    }
}
