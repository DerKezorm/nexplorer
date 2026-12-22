// „Über nexplorer“ (Hilfe › Über nexplorer): oben Zeichen, Name und Fassung, darunter drei Reiter: die Angaben samt
// Adressen, die Bibliotheken und die Hilfsprogramme, je mit Zweck und Lizenz. Die Listen stehen in src/ueber.rs.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: fenster

    readonly property string quelltext: "https://github.com/DerKezorm/nexplorer"
    readonly property var teile: JSON.parse(Ueber.bausteine())

    title: qsTr("Über nexplorer")
    preferredWidth: Kirigami.Units.gridUnit * 34
    padding: Kirigami.Units.largeSpacing * 2

    // Ein Verweis nach draußen: anklicken oder mit Tab und Eingabe; der Hinweis nennt die Adresse
    component Verweis: QQC2.AbstractButton {
        id: verweis
        property string adresse: ""
        padding: 0
        focusPolicy: Qt.StrongFocus
        Accessible.role: Accessible.Link
        Accessible.name: text
        onClicked: Qt.openUrlExternally(adresse)
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()
        QQC2.ToolTip.text: adresse
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        HoverHandler {
            cursorShape: Qt.PointingHandCursor
        }
        contentItem: QQC2.Label {
            textFormat: Text.PlainText
            text: verweis.text
            color: Kirigami.Theme.linkColor
            font.underline: verweis.hovered || verweis.visualFocus
            elide: Text.ElideRight
        }
        background: null
    }

    // Bausteine in zwei Spalten: Name als Verweis, darunter Zweck und Lizenz
    component Bausteine: Gruppe {
        id: bausteine
        property var liste: []
        linien: false
        GridLayout {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            columns: 2
            uniformCellWidths: true
            columnSpacing: Kirigami.Units.gridUnit
            rowSpacing: Kirigami.Units.largeSpacing
            Repeater {
                model: bausteine.liste
                delegate: ColumnLayout {
                    id: teil
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignTop
                    spacing: 1
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing * 2
                        Verweis {
                            text: teil.modelData.name
                            adresse: teil.modelData.adresse
                        }
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: teil.modelData.lizenz
                            textFormat: Text.PlainText
                            font: Kirigami.Theme.smallFont
                            opacity: 0.6
                            elide: Text.ElideRight
                        }
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: teil.modelData.zweck
                        textFormat: Text.PlainText
                        font: Kirigami.Theme.smallFont
                        opacity: 0.8
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }

    // Der Inhalt eines Reiters; ist er höher als der Platz, rollt nur er
    component Blatt: QQC2.ScrollView {
        id: blatt
        default property alias inhalt: spalte.data
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff
        ColumnLayout {
            id: spalte
            width: blatt.availableWidth
            spacing: Kirigami.Units.largeSpacing
        }
    }

    component Hinweis: QQC2.Label {
        Layout.fillWidth: true
        Layout.leftMargin: Kirigami.Units.largeSpacing
        Layout.rightMargin: Kirigami.Units.largeSpacing
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        font: Kirigami.Theme.smallFont
        opacity: 0.7
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing * 1.5

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing * 2
            Image {
                source: "qrc:/symbole/zeichen.svg"
                Layout.preferredWidth: Kirigami.Units.gridUnit * 4.5
                Layout.preferredHeight: Layout.preferredWidth
                // In echten Bildpunkten, sonst wird es auf skalierten Bildschirmen unscharf
                sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Kirigami.Heading {
                    level: 1
                    text: "nexplorer"
                    font.weight: Font.Bold
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    text: qsTr("Dateimanager für KDE Plasma")
                    wrapMode: Text.Wrap
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    text: qsTr("Version %1").arg(Ueber.fassung())
                    textFormat: Text.PlainText
                    opacity: 0.7
                    elide: Text.ElideRight
                }
            }
        }

        Segmente {
            id: reiter
            namen: [qsTr("Über"), qsTr("Bibliotheken"), qsTr("Hilfsprogramme")]
        }

        // Feste Höhe, damit das Fenster beim Wechseln der Reiter ruhig stehen bleibt
        StackLayout {
            currentIndex: reiter.currentIndex
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 23
            Blatt {
                Gruppe {
                    Angabe {
                        beschriftung: qsTr("Quelltext")
                        Verweis {
                            text: "github.com/DerKezorm/nexplorer"
                            adresse: fenster.quelltext
                        }
                        Item { Layout.fillWidth: true }
                    }
                    Angabe {
                        beschriftung: qsTr("Fehler melden")
                        Verweis {
                            text: qsTr("Neues Issue schreiben")
                            adresse: fenster.quelltext + "/issues/new"
                        }
                        Item { Layout.fillWidth: true }
                    }
                    Angabe {
                        beschriftung: qsTr("Lizenz")
                        Verweis {
                            text: "GPL-3.0-or-later"
                            adresse: fenster.quelltext + "/blob/main/LICENSE"
                        }
                        Item { Layout.fillWidth: true }
                    }
                }
                Gruppe {
                    titel: qsTr("Dein System")
                    Repeater {
                        model: Ueber.umgebung().split("\n")
                        delegate: Angabe {
                            required property string modelData
                            readonly property string was: modelData.slice(0, modelData.indexOf(": "))
                            beschriftung: was === "Sitzung" ? qsTr("Sitzung") : was
                            text: modelData.slice(modelData.indexOf(": ") + 2)
                        }
                    }
                }
            }
            Blatt {
                Bausteine {
                    titel: qsTr("Oberfläche und System")
                    liste: fenster.teile.oberflaeche
                }
                Bausteine {
                    titel: "Rust"
                    liste: fenster.teile.bibliotheken
                }
                Hinweis {
                    text: qsTr("Diese Bibliotheken bringen selbst weitere mit, auch unter: "
                               + "%1.").arg(fenster.teile.weitere)
                }
            }
            Blatt {
                Bausteine {
                    liste: fenster.teile.programme
                }
                Hinweis {
                    text: qsTr("Eigenständige Programme, die nexplorer benutzt. Fehlt eines, fehlt nur die Funktion "
                               + "dazu.")
                }
            }
        }
    }

    Timer {
        id: kopiert
        interval: 2000
    }

    customFooterActions: [
        Kirigami.Action {
            text: kopiert.running ? qsTr("Kopiert") : qsTr("Angaben kopieren")
            icon.source: "image://symbol/" + (kopiert.running ? "check" : "copy")
            onTriggered: {
                Ueber.angabenKopieren()
                kopiert.restart()
            }
        },
        Kirigami.Action {
            text: qsTr("Schließen")
            onTriggered: fenster.close()
        }
    ]
}
