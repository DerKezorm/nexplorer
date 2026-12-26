// Eine Rückfrage mitten im Fenster: rundes Zeichen, Titel, ein kurzer Satz, wenn es um eine Datei geht, die Datei als
// Karte, und unten rechts die Knöpfe. Der erste Eintrag von `knoepfe` ist der eigentliche: Er steht ganz rechts und ist
// farbig (rot, wenn dabei etwas verloren geht: `gefahr`); „Abbrechen“ steht links davon.
// Eigener Inhalt (Eingabefelder) kommt unter den Text. Die Eingabetaste drückt den Knopf mit dem Fokus: ab Werk den
// eigentlichen, bei Gefahr „Abbrechen“.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

QQC2.Popup {
    id: frage

    property string titel: ""
    property string text: ""
    // Name eines Lucide-Symbols
    property string zeichen: "info"
    property bool gefahr: false
    // {name, unterzeile, symbol: "Name\nErsatz", bild}: die Datei, um die es geht
    property var datei: null
    // Kirigami.Action; der letzte bricht ab
    property list<QtObject> knoepfe
    default property alias inhalt: eigenes.data

    readonly property color ton: gefahr ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.highlightColor

    parent: QQC2.Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    closePolicy: QQC2.Popup.CloseOnEscape
    padding: Kirigami.Units.gridUnit
    width: Math.min(Kirigami.Units.gridUnit * 25, parent ? parent.width - 2 * Kirigami.Units.gridUnit : Kirigami.Units.gridUnit * 25)

    // Die Abdunklung liegt auch über der eigenen Kopfzeile (Fenster.qml): Oben lässt sich das Fenster trotzdem anfassen
    readonly property Item griff: Fensterzug {
        parent: frage.parent ? frage.parent.parent : null
        fenster: frage.parent ? frage.parent.Window.window : null
        visible: frage.visible && fenster !== null && (fenster.flags & Qt.FramelessWindowHint) !== 0
        width: parent ? parent.width : 0
        height: Math.max(0, Math.min(Kirigami.Units.gridUnit * 2, frage.y))
        z: 1900000
    }

    // Wer ein Eingabefeld hat, holt sich den Fokus danach selbst (onOpened)
    onOpened: {
        const k = knopfReihe.itemAt(gefahr ? 0 : knopfReihe.count - 1)
        if (k)
            k.forceActiveFocus(Qt.TabFocusReason)
    }

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Kirigami.Units.shortDuration }
        NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Kirigami.Units.shortDuration; easing.type: Easing.OutCubic }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Kirigami.Units.shortDuration }
    }

    QQC2.Overlay.modal: Rectangle {
        color: Qt.rgba(0, 0, 0, 0.35)
        Behavior on opacity {
            NumberAnimation { duration: Kirigami.Units.shortDuration }
        }
    }

    background: Kirigami.ShadowedRectangle {
        radius: Kirigami.Units.cornerRadius * 3
        color: Kirigami.Theme.backgroundColor
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.12)
        shadow.size: Kirigami.Units.gridUnit * 1.5
        shadow.yOffset: Kirigami.Units.smallSpacing
        shadow.color: Qt.rgba(0, 0, 0, 0.35)
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.gridUnit

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.gridUnit

            Rectangle {
                Layout.alignment: Qt.AlignTop
                implicitWidth: Kirigami.Units.iconSizes.medium * 1.5
                implicitHeight: implicitWidth
                radius: width / 2
                color: Qt.alpha(frage.ton, 0.15)
                Symbol {
                    anchors.centerIn: parent
                    width: Kirigami.Units.iconSizes.smallMedium
                    height: width
                    source: "image://symbol/" + frage.zeichen
                    color: frage.ton
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                QQC2.Label {
                    Layout.fillWidth: true
                    // Einzeilig sitzt der Titel auf der Mitte des Zeichens, wenn sonst nichts dasteht
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: frage.titel
                    font.weight: Font.DemiBold
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.25
                }
                QQC2.Label {
                    visible: text !== ""
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: frage.text
                    opacity: 0.75
                    lineHeight: 1.1
                }

                Rectangle {
                    visible: frage.datei !== null
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.largeSpacing
                    implicitHeight: karte.implicitHeight + 2 * Kirigami.Units.largeSpacing
                    radius: Kirigami.Units.cornerRadius * 2
                    color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.05))
                    border.width: 1
                    border.color: Qt.alpha(Kirigami.Theme.textColor, 0.06)

                    RowLayout {
                        id: karte
                        anchors.fill: parent
                        anchors.margins: Kirigami.Units.largeSpacing
                        spacing: Kirigami.Units.largeSpacing

                        Item {
                            implicitWidth: Kirigami.Units.iconSizes.medium
                            implicitHeight: implicitWidth
                            Image {
                                id: bild
                                anchors.fill: parent
                                fillMode: Image.PreserveAspectFit
                                asynchronous: true
                                source: frage.datei && frage.opened ? frage.datei.bild || "" : ""
                                sourceSize.width: Math.ceil(width * Screen.devicePixelRatio)
                                sourceSize.height: Math.ceil(height * Screen.devicePixelRatio)
                                readonly property bool da: status === Image.Ready && implicitWidth > 1
                                visible: da
                            }
                            Symbol {
                                readonly property var namen: (frage.datei && frage.datei.symbol || "").split("\n")
                                anchors.fill: parent
                                visible: !bild.da
                                source: namen[0]
                                fallback: namen[1] || "unknown"
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideMiddle
                                textFormat: Text.PlainText
                                text: frage.datei ? frage.datei.name : ""
                                font.weight: Font.DemiBold
                            }
                            QQC2.Label {
                                visible: text !== ""
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                text: frage.datei ? frage.datei.unterzeile || "" : ""
                                font: Kirigami.Theme.smallFont
                                opacity: 0.7
                            }
                        }
                    }
                }

                ColumnLayout {
                    id: eigenes
                    visible: children.length > 0
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    spacing: Kirigami.Units.smallSpacing
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing * 2
            Item {
                Layout.fillWidth: true
            }
            Repeater {
                id: knopfReihe
                // Von hinten: „Abbrechen“ links, der eigentliche ganz rechts
                model: frage.knoepfe.length
                delegate: QQC2.AbstractButton {
                    id: knopf
                    required property int index
                    readonly property bool haupt: index === frage.knoepfe.length - 1 && frage.knoepfe.length > 1
                    readonly property color grund: frage.gefahr ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.highlightColor
                    action: frage.knoepfe[frage.knoepfe.length - 1 - index]
                    hoverEnabled: true
                    focusPolicy: Qt.StrongFocus
                    leftPadding: Kirigami.Units.gridUnit * 0.9
                    rightPadding: leftPadding
                    topPadding: Kirigami.Units.smallSpacing * 1.75
                    bottomPadding: topPadding
                    opacity: enabled ? 1 : 0.45
                    Keys.onReturnPressed: e => { if (!e.isAutoRepeat && enabled) click() }
                    Keys.onEnterPressed: e => { if (!e.isAutoRepeat && enabled) click() }
                    Keys.onLeftPressed: if (index > 0) knopfReihe.itemAt(index - 1).forceActiveFocus(Qt.TabFocusReason)
                    Keys.onRightPressed: if (index < knopfReihe.count - 1) knopfReihe.itemAt(index + 1).forceActiveFocus(Qt.TabFocusReason)
                    contentItem: QQC2.Label {
                        textFormat: Text.PlainText
                        text: knopf.text
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        font.weight: knopf.haupt ? Font.DemiBold : Font.Normal
                        color: !knopf.haupt ? Kirigami.Theme.textColor : frage.gefahr ? "white" : Kirigami.Theme.highlightedTextColor
                    }
                    background: Rectangle {
                        radius: Kirigami.Units.cornerRadius * 1.5
                        color: knopf.haupt ? Qt.darker(knopf.grund, knopf.down ? 1.2 : knopf.hovered ? 1.08 : 1)
                             : Qt.alpha(Kirigami.Theme.textColor, knopf.down ? 0.18 : knopf.hovered ? 0.12 : 0.07)
                        // Wo die Eingabetaste wirkt
                        Rectangle {
                            visible: knopf.activeFocus
                            anchors.fill: parent
                            anchors.margins: -3
                            radius: parent.radius + 3
                            color: "transparent"
                            border.width: 2
                            border.color: Qt.alpha(knopf.haupt ? knopf.grund : Kirigami.Theme.highlightColor, 0.55)
                        }
                    }
                }
            }
        }
    }
}
