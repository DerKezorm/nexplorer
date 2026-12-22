// Im Öffnen- und Speichern-Dialog: „Für Kate immer hier beginnen“. Die Nadel ist leise gedrückt, solange es für dieses
// Programm einen festen Ordner gibt (nex-core dialogordner.rs), getrennt für Öffnen und Speichern. Ein Programm, das
// nicht sagt, wer es ist, bekommt sie nicht: Sein fester Ordner gälte für alle anderen Namenlosen mit.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import dev.nexapps.nexplorer

Symbolknopf {
    id: knopf

    // Der Dialog (Dateidialog.qml)
    required property var dialog
    readonly property string programm: dialog.auftrag.programm || ""
    readonly property string name: programm ? Dateiwahl.programmname(programm) : ""
    readonly property bool sichert: dialog.speichern || dialog.mehrere
    property string fest: Dateiwahl.festerOrdner(programm, sichert)
    // Wo man gerade ist: beim Speichern der Ort, der unten steht
    readonly property string hier: dialog.speichern ? dialog.speicherOrt : dialog.mehrere ? dialog.ordnerZiel[0]
                                                                                          : dialog.seite.modell.ordner
    readonly property bool geht: hier.startsWith("/") && dialog.seite.modell.archiv === "" && !dialog.seite.netzwerkOffen

    function ortsname(ordner) {
        return ordner === dialog.seite.modell.heim ? "Persönlicher Ordner" : ordner.split("/").pop() || "/"
    }
    function setzen(ordner) {
        const f = Dateiwahl.festSetzen(programm, sichert, ordner)
        if (f) {
            dialog.melden(f, false, true)
            return
        }
        fest = ordner
        dialog.melden(ordner ? name + " beginnt beim " + (sichert ? "Speichern" : "Öffnen") + " ab jetzt immer in „" + ortsname(ordner) + "“."
                             : name + " beginnt wieder dort, wo du zuletzt warst.", true)
    }

    visible: programm !== ""
    icon.source: "image://symbol/pin"
    // Solange das Menü offen ist, läge der Hinweis darüber
    QQC2.ToolTip.visible: hovered && !menue.visible
    beschriftung: fest ? name + " beginnt immer in „" + ortsname(fest) + "“" : "Hier beginnen …"
    focusPolicy: Qt.TabFocus
    checked: fest !== "" || menue.visible
    onClicked: menue.popup(knopf, 0, knopf.height)

    Menue {
        id: menue
        Menuepunkt {
            text: "Für " + knopf.name + " immer hier beginnen" + (knopf.sichert ? " (Speichern)" : " (Öffnen)")
            checkable: true
            enabled: knopf.geht || checked
            checked: knopf.fest !== "" && knopf.fest === knopf.hier
            onTriggered: {
                knopf.setzen(knopf.fest !== "" && knopf.fest === knopf.hier ? "" : knopf.hier)
                checked = Qt.binding(() => knopf.fest !== "" && knopf.fest === knopf.hier)
            }
        }
        Menuetrenner {
            visible: knopf.fest !== "" && knopf.fest !== knopf.hier
            height: visible ? implicitHeight : 0
        }
        Menuepunkt {
            visible: knopf.fest !== "" && knopf.fest !== knopf.hier
            text: "Zu „" + knopf.ortsname(knopf.fest) + "“ gehen"
            icon.source: "image://symbol/folder-open"
            onTriggered: knopf.dialog.seite.modell.oeffnen(knopf.fest)
        }
        Menuepunkt {
            visible: knopf.fest !== "" && knopf.fest !== knopf.hier
            text: "Nicht mehr immer in „" + knopf.ortsname(knopf.fest) + "“ beginnen"
            icon.source: "image://symbol/pin-off"
            onTriggered: knopf.setzen("")
        }
    }
}
