// Spielt ein Video oder einen Ton gleich in der Vorschau ab, an der Stelle des Vorschaubilds. Entsteht erst beim Klick auf
// den Abspielknopf (`Vorschauspalte`) und geht mit dem Ende der Datei wieder. Unten liegen Anhalten, Spulen, Zeit und Ton
// über dem Bild: solange die Maus darüber steht, solange angehalten ist, und bei Ton immer.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import QtMultimedia
import org.kde.kirigami as Kirigami

Rectangle {
    id: flaeche

    required property url adresse
    required property bool mitBild
    property bool stumm: false
    readonly property bool laeuft: spieler.playbackState === MediaPlayer.PlayingState

    signal fertig()
    signal gescheitert()

    function anhalten() { spieler.pause() }
    function umschalten() { laeuft ? spieler.pause() : spieler.play() }
    function zeit(ms) {
        const s = Math.floor(ms / 1000), m = Math.floor(s / 60)
        return m + ":" + String(s % 60).padStart(2, "0")
    }

    // Das Vorschaubild bleibt sichtbar, bis das erste Bild des Videos da ist, sonst blitzte es schwarz auf
    color: mitBild && spieler.position > 0 ? "black" : "transparent"

    MediaPlayer {
        id: spieler
        source: flaeche.adresse
        videoOutput: flaeche.mitBild ? bildschirm : null
        audioOutput: AudioOutput { muted: flaeche.stumm }
        Component.onCompleted: play()
        onMediaStatusChanged: if (mediaStatus === MediaPlayer.EndOfMedia) Qt.callLater(flaeche.fertig)
        onErrorOccurred: Qt.callLater(flaeche.gescheitert)
    }
    VideoOutput {
        id: bildschirm
        anchors.fill: parent
        visible: flaeche.mitBild
    }
    HoverHandler {
        id: darueber
    }
    // Ein Klick auf das Bild hält an und lässt weiterlaufen, einer auf die Leiste neben Knopf und Regler nicht
    Item {
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: leiste.visible ? leiste.top : parent.bottom }
        TapHandler {
            onTapped: flaeche.umschalten()
        }
    }

    Rectangle {
        id: leiste
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: reihe.implicitHeight + Kirigami.Units.smallSpacing
        color: Qt.rgba(0, 0, 0, 0.6)
        opacity: darueber.hovered || !flaeche.laeuft || !flaeche.mitBild ? 1 : 0
        visible: opacity > 0
        Behavior on opacity {
            NumberAnimation { duration: Kirigami.Units.shortDuration }
        }
        // Auf dem dunklen Streifen immer helle Schrift und Symbole
        Kirigami.Theme.inherit: false
        Kirigami.Theme.colorSet: Kirigami.Theme.Complementary

        component Knopf: QQC2.AbstractButton {
            id: knopf
            property string symbol
            property string beschriftung
            focusPolicy: Qt.NoFocus
            implicitWidth: Math.round(Kirigami.Units.gridUnit * 1.6)
            implicitHeight: implicitWidth
            Accessible.name: beschriftung
            QQC2.ToolTip.text: beschriftung
            QQC2.ToolTip.visible: hovered
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            background: Rectangle {
                radius: Kirigami.Units.cornerRadius
                color: Qt.rgba(1, 1, 1, knopf.down ? 0.3 : knopf.hovered ? 0.18 : 0)
            }
            contentItem: Item {
                Symbol {
                    anchors.centerIn: parent
                    width: Kirigami.Units.iconSizes.small
                    height: width
                    source: "image://symbol/" + knopf.symbol + "/ffffff"
                }
            }
        }

        RowLayout {
            id: reihe
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Kirigami.Units.smallSpacing }
            spacing: Kirigami.Units.smallSpacing
            Knopf {
                symbol: flaeche.laeuft ? "pause" : "play"
                beschriftung: flaeche.laeuft ? qsTr("Anhalten") : qsTr("Abspielen")
                onClicked: flaeche.umschalten()
            }
            QQC2.Slider {
                Layout.fillWidth: true
                focusPolicy: Qt.NoFocus
                Accessible.name: qsTr("Stelle")
                from: 0
                to: Math.max(1, spieler.duration)
                value: spieler.position
                enabled: spieler.seekable
                onMoved: spieler.setPosition(value)
            }
            QQC2.Label {
                text: flaeche.zeit(spieler.position) + " / " + flaeche.zeit(spieler.duration)
                font.pointSize: Kirigami.Theme.smallFont.pointSize
                font.features: { "tnum": 1 }
                color: "white"
            }
            Knopf {
                symbol: flaeche.stumm ? "volume-x" : "volume-2"
                beschriftung: flaeche.stumm ? qsTr("Ton einschalten") : qsTr("Ton ausschalten")
                onClicked: flaeche.stumm = !flaeche.stumm
            }
        }
    }
}
