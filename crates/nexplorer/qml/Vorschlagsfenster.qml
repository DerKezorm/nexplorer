// Was die Regeln eines Ordners täten, Datei für Datei: jede Zeile abwählbar, der Zielordner änderbar. Erst „Ausführen“
// tut es, als ein Auftrag und ein Schritt für Strg+Z. Was abgewählt bleibt, gilt als abgelehnt und kommt für diese
// Datei nicht wieder (nex-core ordnerregeln.rs).

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as QD
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Dialogfenster {
    id: dialog

    property var seite: null
    property string ordner: ""
    property var vorschlaege: []
    // Zählt jede Änderung an den Zeilen
    property int stand: 0
    readonly property int gewaehlt: {
        stand
        let n = 0
        for (let i = 0; i < zeilen.count; i++)
            if (zeilen.get(i).an)
                n++
        return n
    }
    readonly property int moeglich: vorschlaege.filter(v => !v.problem).length

    signal erledigt()
    signal regelnZeigen(string ordner)

    title: qsTr("Vorschläge für „%1“").arg(ordner.slice(ordner.lastIndexOf("/") + 1))
    preferredWidth: Kirigami.Units.gridUnit * 42
    padding: Kirigami.Units.largeSpacing

    function zeigen(o, liste) {
        ordner = o
        vorschlaege = liste
        zeilen.clear()
        for (const v of liste)
            zeilen.append({ an: !v.problem, ziel: v.ziel, ort: v.ort })
        stand++
        open()
        ansicht.positionViewAtBeginning()
        ansicht.forceActiveFocus()
    }
    function setzen(i, an) {
        if (!vorschlaege[i].problem)
            zeilen.setProperty(i, "an", an)
        stand++
    }
    function alle(an) {
        for (let i = 0; i < zeilen.count; i++)
            setzen(i, an)
    }
    function kurz(pfad) {
        const heim = seite.modell.heim
        return pfad === heim ? "~" : pfad.startsWith(heim + "/") ? "~" + pfad.slice(heim.length) : pfad
    }
    function zielSetzen(i, ort) {
        const v = vorschlaege[i]
        const alt = zeilen.get(i).ziel || v.pfad
        const neu = (ort === "/" ? "" : ort) + alt.slice(alt.lastIndexOf("/"))
        // Wo sie schon liegt: nichts zu tun
        if (neu === v.pfad) {
            setzen(i, false)
            return
        }
        zeilen.setProperty(i, "ziel", neu)
        zeilen.setProperty(i, "ort", kurz(ort))
        setzen(i, true)
    }

    function ausfuehren() {
        const ja = [], nein = []
        for (let i = 0; i < zeilen.count; i++) {
            const v = Object.assign({}, vorschlaege[i])
            const z = zeilen.get(i)
            if (z.an) {
                v.ziel = z.ziel
                ja.push(v)
            } else {
                nein.push(v.merkwort)
            }
        }
        erledigt()
        if (ja.length > 0)
            seite.modell.regelnAusfuehren(ordner, JSON.stringify(ja))
        if (nein.length > 0)
            Ordnerregeln.ablehnen(ordner, JSON.stringify(nein))
        close()
    }

    ListModel {
        id: zeilen
    }

    QD.FolderDialog {
        id: ordnerwahl
        property int zeile: -1
        title: qsTr("Wohin mit der Datei?")
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")).replace(/(.)\/$/, "$1")
            if (p && zeile >= 0 && zeile < zeilen.count)
                dialog.zielSetzen(zeile, p)
        }
    }

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Regeln …")
            icon.source: "image://symbol/list-filter"
            onTriggered: {
                dialog.close()
                dialog.regelnZeigen(dialog.ordner)
            }
        },
        Kirigami.Action {
            text: dialog.gewaehlt > 0 ? qsTr("Für 1 Datei ausführen|Für %Ln Dateien ausführen", "", dialog.gewaehlt)
                : dialog.vorschlaege.length === 1 ? qsTr("Ablehnen") : qsTr("Alle ablehnen")
            icon.source: "image://symbol/check"
            enabled: dialog.vorschlaege.length > 0
            onTriggered: dialog.ausfuehren()
        },
        Kirigami.Action {
            text: qsTr("Abbrechen")
            icon.source: "image://symbol/x"
            onTriggered: dialog.close()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        QQC2.CheckBox {
            visible: dialog.moeglich > 1
            text: qsTr("Alle")
            Layout.leftMargin: Kirigami.Units.largeSpacing * 1.5
            checkState: dialog.gewaehlt === 0 ? Qt.Unchecked : dialog.gewaehlt === dialog.moeglich ? Qt.Checked : Qt.PartiallyChecked
            nextCheckState: () => dialog.gewaehlt === dialog.moeglich ? Qt.Unchecked : Qt.Checked
            onClicked: {
                dialog.alle(dialog.gewaehlt < dialog.moeglich)
                checkState = Qt.binding(() => dialog.gewaehlt === 0 ? Qt.Unchecked : dialog.gewaehlt === dialog.moeglich ? Qt.Checked : Qt.PartiallyChecked)
            }
        }

        Gruppe {
            linien: false
            ListView {
                id: ansicht
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(contentHeight, Kirigami.Units.gridUnit * 24)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                keyNavigationEnabled: true
                model: zeilen
                QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
                Keys.onSpacePressed: if (currentIndex >= 0) dialog.setzen(currentIndex, !zeilen.get(currentIndex).an)
                Keys.onReturnPressed: dialog.ausfuehren()
                Keys.onEnterPressed: dialog.ausfuehren()
                delegate: Item {
                    id: zeile
                    required property int index
                    required property bool an
                    required property string ziel
                    required property string ort
                    readonly property var v: dialog.vorschlaege[index] || ({ pfad: "", schlagworte: [], problem: "", hinweis: "" })
                    readonly property string name: v.pfad.slice(v.pfad.lastIndexOf("/") + 1)
                    readonly property string neuerName: ziel.slice(ziel.lastIndexOf("/") + 1)
                    // Umbenannt im selben Ordner: der Ort sagt dann nichts
                    readonly property bool hier: ziel !== "" && ziel.slice(0, ziel.lastIndexOf("/")) === dialog.ordner
                    width: ListView.view.width
                    height: reihe.implicitHeight + 2 * Kirigami.Units.smallSpacing

                    Rectangle {
                        anchors.fill: parent
                        radius: Kirigami.Units.cornerRadius
                        color: Qt.alpha(Kirigami.Theme.highlightColor, 0.15)
                        visible: zeile.ListView.isCurrentItem && ansicht.activeFocus
                    }
                    TapHandler {
                        onTapped: {
                            ansicht.currentIndex = zeile.index
                            ansicht.forceActiveFocus()
                            dialog.setzen(zeile.index, !zeile.an)
                        }
                    }
                    RowLayout {
                        id: reihe
                        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter }
                        anchors.rightMargin: Kirigami.Units.largeSpacing
                        spacing: Kirigami.Units.largeSpacing
                        opacity: zeile.an || zeile.v.problem ? 1 : 0.5

                        QQC2.CheckBox {
                            focusPolicy: Qt.NoFocus
                            enabled: !zeile.v.problem
                            checked: zeile.an
                            Accessible.name: zeile.name
                            onToggled: {
                                dialog.setzen(zeile.index, checked)
                                checked = Qt.binding(() => zeile.an)
                            }
                        }
                        ColumnLayout {
                            Layout.preferredWidth: (reihe.width - Kirigami.Units.gridUnit * 6) / 2
                            Layout.maximumWidth: Layout.preferredWidth
                            spacing: 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideMiddle
                                textFormat: Text.PlainText
                                text: zeile.name
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                font: Kirigami.Theme.smallFont
                                opacity: 0.7
                                text: Qt.locale().formattedDataSize(zeile.v.groesse || 0, 1)
                                      + (zeile.v.regelname ? " · " + zeile.v.regelname : "")
                            }
                        }
                        Symbol {
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            source: "image://symbol/" + (zeile.v.problem ? "circle-alert" : zeile.v.papierkorb ? "trash"
                                    : zeile.hier ? "pencil" : zeile.ziel ? "arrow-right" : "tag")
                            color: zeile.v.problem ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label {
                                Layout.fillWidth: true
                                elide: Text.ElideMiddle
                                textFormat: Text.PlainText
                                color: zeile.v.problem ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                                text: zeile.v.problem || (zeile.v.papierkorb ? qsTr("In den Papierkorb")
                                      : zeile.hier ? zeile.neuerName : zeile.ziel ? zeile.ort
                                      : qsTr("Schlagwort %1").arg(zeile.v.schlagworte.join(", ")))
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                visible: text !== ""
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                font: Kirigami.Theme.smallFont
                                opacity: 0.7
                                text: {
                                    if (zeile.v.problem || zeile.v.papierkorb || !zeile.ziel)
                                        return ""
                                    const t = []
                                    if (!zeile.hier && zeile.neuerName !== zeile.name)
                                        t.push(qsTr("als „%1“").arg(zeile.neuerName))
                                    // Mit einem anderen Ordner stimmt der Hinweis nicht mehr
                                    if (zeile.v.hinweis && zeile.ziel === zeile.v.ziel)
                                        t.push(zeile.v.hinweis)
                                    if (zeile.v.schlagworte.length > 0)
                                        t.push(qsTr("Schlagwort %1").arg(zeile.v.schlagworte.join(", ")))
                                    return t.join(" · ")
                                }
                            }
                        }
                        Symbolknopf {
                            visible: !zeile.v.papierkorb && zeile.ziel !== ""
                            focusPolicy: Qt.NoFocus
                            icon.source: "image://symbol/folder-pen"
                            beschriftung: qsTr("Anderer Zielordner …")
                            onClicked: {
                                ordnerwahl.zeile = zeile.index
                                ordnerwahl.currentFolder = "file://" + dialog.ordner.split("/").map(encodeURIComponent).join("/")
                                ordnerwahl.open()
                            }
                        }
                    }
                }
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            opacity: 0.7
            text: qsTr("Was du abwählst, schlägt nexplorer für diese Datei nicht wieder vor. Strg+Z nimmt alles in "
                + "einem Schritt zurück.")
        }
    }
}
