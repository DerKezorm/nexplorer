// Eine PDF-Seite als Blatt Papier, so groß es in den Platz passt, auf Wunsch gedreht.

import QtQuick
import QtQuick.Pdf
import org.kde.kirigami as Kirigami

Item {
    id: blatt

    property PdfDocument dokument: null
    property int seite: 0
    property int drehung: 0

    readonly property bool da: dokument !== null && dokument.status === PdfDocument.Ready && seite < dokument.pageCount
    readonly property size mass: da ? dokument.pagePointSize(seite) : Qt.size(210, 297)
    readonly property bool liegt: drehung % 180 !== 0
    readonly property real mal: Math.min(width / Math.max(1, liegt ? mass.height : mass.width),
                                         height / Math.max(1, liegt ? mass.width : mass.height))

    Item {
        anchors.centerIn: parent
        width: Math.round(blatt.mass.width * blatt.mal)
        height: Math.round(blatt.mass.height * blatt.mal)
        rotation: blatt.drehung
        Rectangle {
            anchors.fill: parent
            anchors.margins: -1
            color: "white"
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.25)
        }
        // Erst, wenn die Datei gelesen ist
        Loader {
            anchors.fill: parent
            active: blatt.da
            sourceComponent: PdfPageImage {
                document: blatt.dokument
                currentFrame: blatt.seite
                asynchronous: true
                fillMode: Image.PreserveAspectFit
                // Auf ganze Stufen, damit nicht jede Bewegung des Größenreglers alles neu zeichnet; stark vergrößert nicht
                // beliebig fein, sonst kostete eine Seite Hunderte MB
                sourceSize.width: Math.min(4096, Math.ceil(width * Screen.devicePixelRatio / 64) * 64)
                sourceSize.height: 0
            }
        }
    }
}
