// Einstellungen für alle Fenster, gespeichert in ~/.config/nexplorer/nexplorer.conf. Änderungen gelten sofort.

import QtCore

Settings {
    category: "Allgemein"

    // Sprache der Oberfläche als Kürzel („de“, „en“), leer wie das System; gelesen beim Start (nex-core sprache.rs)
    property string sprache: ""

    // Beim ersten Start gefragt, ob nexplorer Ordner und Super+E übernehmen soll (Fenster.qml, standardfrage)
    property bool standardGefragt: false

    // Mit einem Klick öffnen statt mit Doppelklick
    property bool einfacherKlick: false
    // Womit ein neues Fenster ohne Ordnerangabe beginnt; „sitzung“ heißt beim Start alle Bereiche und Tabs wie beim
    // letzten Mal, „zuletzt“ der zuletzt gezeigte Ordner
    property string startordner: "sitzung"
    // Die Anordnung des zuletzt benutzten Fensters (Anordnung.qml, sitzung) als JSON
    property string sitzung: ""
    // Arbeitsbereiche: Anordnungen mit Namen, als JSON [{name, sitzung}] (Arbeitsbereichdialog.qml)
    property string arbeitsbereiche: "[]"
    // Der zuletzt in einem Fenster gezeigte lokale Ordner (für startordner „zuletzt“)
    property string letzterOrdner: ""
    property bool versteckte: false
    property bool ordnerZuerst: true
    property bool vorschauen: true
    // Auch auf Netzlaufwerken, dort nur das kleine Bild aus dem Kopf der Fotos (cpp/vorschau.cpp, vomNetz)
    property bool vorschauenNetz: false
    // Ansicht, Spalten und Sortierung für jeden Ordner merken (wie Dolphin); aus: eine für alle
    property bool ansichtJeOrdner: true
    // Eingeklappte Bereiche der Seitenleiste (Favoriten, Zuletzt verwendet, Geräte, Wechselmedien, Netzwerk, Suchen,
    // Schlagworte)
    property var zugeklappt: []
    // Bereiche, die gar nicht in der Seitenleiste stehen (alle außer Favoriten), dazu einzelne Geräte als
    // „geraet:<UUID>“
    property var ausgeblendet: []
    // Ob die Seitenleiste zu sehen ist (F9)
    property bool seitenleiste: true
    // Menüleiste oben wie in Dolphin (Strg+M); ohne sie steht das Menü als Knopf rechts in der Werkzeugleiste
    property bool menueleiste: true
    // Endungen wie „.jpg“ an Dateinamen zeigen
    property bool endungen: true
    // RAW, JPEG und Beidateien eines Fotos als ein Eintrag (nex-core fotogruppe.rs)
    property bool fotosZusammen: false
    // Was in der Werkzeugleiste steht, in dieser Reihenfolge (Kennungen aus Werkzeugleiste.qml); leer heißt der
    // Standardsatz
    property var werkzeugleiste: []
    // Beschriftung neben den Symbolen der Werkzeugleiste
    property bool werkzeugText: false
    // Informationsleiste rechts neben Liste und Symbolen (F11), wie die Vorschau der Spaltenansicht; und ihre Breite
    property bool infoleiste: false
    property int infobreite: 0
    // Filterleiste wie in Dolphin: 0 einfacher Text, 1 Globbing, 2 regulärer Ausdruck; Groß/Klein beachten
    property int filterArt: 0
    property bool filterGross: false
    // Beim Ziehen kurz über einem Ordner halten: Er geht auf
    property bool aufspringen: true
    // Zeilen der Details abwechselnd einfärben
    property bool streifen: true
    // Kopien vom Datenträger zurücklesen und vergleichen
    property bool nachpruefen: false
    // Aufschreiben, was wann wohin ging (Bearbeiten › Verlauf …, nex-core protokoll.rs)
    property bool protokoll: true
    // Bei Ordnern in der Spalte „Größe“: 0 Anzahl der Einträge, 1 Gesamtgröße (im Hintergrund gezählt), 2 nichts
    property int ordnergroesse: 0
    // Aufräumen: Ordner, die es außer dem Persönlichen Ordner durchsucht
    property var aufraeumenOrte: []
    // In der Leiste über den Treffern „Name / Inhalt“ anbieten (Suche im Text von Dateien, nex-core inhalt.rs)
    property bool inhaltssuche: true
    // Ordner, deren Bilder und Scans die Texterkennung im Hintergrund liest (absolute Pfade)
    property var texterkennung: []
    // Der Öffnen- und Speichern-Dialog (Dateidialog.qml): Größe und je Programm der zuletzt gezeigte Ordner (JSON)
    property int dialogBreite: 0
    property int dialogHoehe: 0
    property string dialogOrte: "{}"
    // Wohin zuletzt über den Dialog gespeichert wurde, das Neueste zuerst (JSON-Liste von Pfaden)
    property string dialogSpeicherorte: "[]"
}
