// Ein Menü wie im Finder: gerundet, mit weichem Schatten und etwas Luft am Rand; Menuepunkt ist die Vorlage auch für
// Untermenüs. Beim Aufgehen so breit wie sein breitester sichtbarer Punkt: Der KDE-Stil misst die Breite nur einmal,
// bevor die Punkte ihre Texte haben, und kürzte sie dann ab. Passt es nicht ins Fenster, rollt es, und die Rollleiste
// bekommt rechts ihren eigenen Platz, statt über den Kürzeln zu liegen.

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

QQC2.Menu {
    id: menue

    // Hat ein sichtbarer Punkt ein Häkchen, rücken alle Texte dahinter in eine Flucht
    property bool mitHaken: false
    // Breite des breitesten Punkts, beim Aufgehen gemessen
    property real inhaltBreite: 0
    readonly property var rollleiste: contentItem ? contentItem.QQC2.ScrollBar.vertical : null

    delegate: Menuepunkt {}

    // Im KDE-Stil fängt die Liste darin die Pfeiltasten ab und hält auf Trennlinien und Gesperrtem; das Menü selbst
    // überspringt beides
    Component.onCompleted: if (contentItem) contentItem.keyNavigationEnabled = false

    // Im Fenster gezeichnet, damit Ecken und Schatten überall gleich aussehen
    popupType: QQC2.Popup.Item
    topPadding: Kirigami.Units.smallSpacing + 1
    bottomPadding: Kirigami.Units.smallSpacing + 1
    leftPadding: 0
    rightPadding: rollleiste && rollleiste.visible ? rollleiste.width : 0

    background: Kirigami.ShadowedRectangle {
        implicitWidth: Kirigami.Units.gridUnit * 12
        radius: Kirigami.Units.cornerRadius * 3
        color: Kirigami.Theme.backgroundColor
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.14)
        shadow.size: Kirigami.Units.gridUnit
        shadow.yOffset: 3
        shadow.color: Qt.rgba(0, 0, 0, 0.28)
    }

    onAboutToShow: {
        let breit = 0, haken = false
        for (let i = 0; i < count; i++) {
            const punkt = itemAt(i)
            if (punkt && punkt.visible && punkt.checkable)
                haken = true
        }
        mitHaken = haken
        for (let i = 0; i < count; i++) {
            const punkt = itemAt(i)
            if (!punkt || !punkt.visible)
                continue
            // Die Zeile rechnet ihre Breite erst mit dem nächsten Bild neu. Hat sich ein Text geändert, während das Menü
            // zu war („Rückgängig: …“), oder kam eben die Spalte für die Häkchen dazu, gälte hier noch die alte.
            if (punkt.contentItem && punkt.contentItem.ensurePolished)
                punkt.contentItem.ensurePolished()
            breit = Math.max(breit, punkt.implicitWidth)
        }
        if (breit > 0) {
            inhaltBreite = breit
            width = Qt.binding(() => menue.inhaltBreite + menue.leftPadding + menue.rightPadding)
        }
    }
}
