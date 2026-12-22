// Ein Symbol wie Kirigami.Icon. Lucide-Symbole ohne eigene Farbe (image://symbol/<name>) färbt es in der Textfarbe
// seiner Umgebung ein, also auch in einer dunklen Kopfleiste eines hellen Schemas, und sofort neu, wenn das Farbschema
// wechselt. (Der Bildlieferant kennt nur die Textfarbe des Fensters.) Mit eigener Farbe in der Adresse bleibt sie.

import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.Icon {
    readonly property bool lucideOhneFarbe: {
        const s = source ? source.toString() : ""
        return s.startsWith("image://symbol/") && s.slice(15).indexOf("/") < 0
    }
    isMask: lucideOhneFarbe
    color: lucideOhneFarbe ? Kirigami.Theme.textColor : "transparent"
}
