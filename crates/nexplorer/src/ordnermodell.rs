//! Das Listenmodell für QML: zeigt einen Ordner, liest ihn im Hintergrund und hält ihn bei Änderungen aktuell.

use std::cell::OnceCell;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::cmp::Ordering as CmpOrdering;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant};
use nex_core::abgleich;
use nex_core::adresse;
use nex_core::archiv;
use nex_core::archivordner::{self, Zweck};
use nex_core::schublade;
use nex_core::beobachter::Beobachter;
use nex_core::dateiop;
use nex_core::eigenschaften;
use nex_core::netz;
use nex_core::namensbuch::{self, Nachgesehen};
use nex_core::ordnerinhalt;
use nex_core::gruppen;
use nex_core::fotogruppe;

use crate::auftraege::{self, Arbeit};
use nex_core::eintrag::{self, aus_kennung, kennung, Eintrag};
use nex_core::orte;
use nex_core::papierkorb::{self, ImPapierkorb};
use nex_core::ordnersymbol;
use nex_core::schlagworte;
use nex_core::sortierung::{self, Sortierung, Spalte};
use nex_core::suche;
use nex_core::verbindung::laufwerk_da;
use nex_core::{merk, sprache, t, tf};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;

        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("system.h");
        fn nex_mime(pfad: &QString, ordner: bool) -> QString;
        fn nex_mime_erbt(typ: &QString, eltern: &QString) -> bool;
        fn nex_oeffnen(uri: &QString) -> bool;
        fn nex_kopieren(uris: &QStringList, ausschneiden: bool);
        fn nex_einfuegen() -> QStringList;
        fn nex_ablage_art() -> QString;
        fn nex_ablage_inhalt() -> QByteArray;
        fn nex_ablage_name() -> QString;
        fn nex_zwischenablage_leeren();
        fn nex_ziehen(uris: &QStringList, nur_kopieren: bool) -> i32;
        fn nex_einrichten();
        fn nex_ordnerfarbe() -> QString;
        fn nex_abmessungen(pfad: &QString) -> QString;
        fn nex_text_kopieren(text: &QString);

        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("vorschau.h");
        fn nex_vorschau_anmelden(engine: Pin<&mut QQmlApplicationEngine>);
        fn nex_netz_sperren(engine: Pin<&mut QQmlApplicationEngine>);
    }

    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(QString, ordner)]
        #[qproperty(bool, laedt)]
        #[qproperty(QString, fehler)]
        #[qproperty(bool, versteckte)]
        /// Zeigt nur, was diesen Text im Namen trägt (Filtern, Strg+I); leer zeigt alles. Gilt bis zum nächsten Ordner.
        #[qproperty(QString, filter)]
        /// Wie der Filter liest (0 Text, 1 Globbing, 2 regulärer Ausdruck), wie in Dolphin; setzen über filter_einstellen
        #[qproperty(i32, filter_art)]
        /// Groß- und Kleinschreibung beachten
        #[qproperty(bool, filter_gross)]
        /// Gesperrt: der Filter bleibt beim Ordnerwechsel stehen
        #[qproperty(bool, filter_fest)]
        /// Warum ein Ausdruck nicht geht; dann filtert er nichts weg
        #[qproperty(QString, filter_fehler)]
        #[qproperty(i32, spalte)]
        #[qproperty(bool, absteigend)]
        #[qproperty(bool, vorher)]
        #[qproperty(bool, nachher)]
        #[qproperty(i32, ordneranzahl)]
        #[qproperty(i32, dateianzahl)]
        #[qproperty(QString, heim)]
        /// Zeigt gerade den Papierkorb (`trash:/`)
        #[qproperty(bool, papierkorb)]
        /// Ordner oben (Standard) oder zwischen den Dateien
        #[qproperty(bool, ordner_zuerst)]
        /// Kennt das Fenster, damit Rückfragen eines Auftrags über ihm erscheinen
        #[qproperty(i32, nummer)]
        /// Der Ordner liegt im Netz (kio-fuse, cifs, nfs, sshfs …): keine Vorschaubilder, keine Live-Beobachtung
        #[qproperty(bool, netz)]
        /// Einlesen dauert schon länger als ein paar Sekunden: Laufwerk antwortet nicht
        #[qproperty(bool, langsam)]
        /// Der Papierkorb des NAS, zu dem der Ordner gehört (Ordner `#recycle` der Freigabe); leer, wo keiner zu sehen ist
        #[qproperty(QString, netzkorb)]
        /// Der Ordner liegt selbst in so einem Papierkorb: Name der Freigabe, sonst leer
        #[qproperty(QString, netzkorb_von)]
        /// Gesuchter Text; leer, solange der Ordner selbst gezeigt wird. Dann zeigt die Liste die Treffer darunter.
        #[qproperty(QString, suche)]
        /// Eine Suche läuft gerade
        #[qproperty(bool, sucht)]
        /// Es gab mehr Treffer, als die Liste zeigt
        #[qproperty(bool, abgeschnitten)]
        /// Die Treffer kommen aus den gemerkten Namen eines Netzlaufwerks: von wann die sind („heute 14:20“), sonst leer
        #[qproperty(QString, namen_stand)]
        /// Die Treffer stehen nach Güte, bis eine Spalte zum Sortieren gewählt wird
        #[qproperty(bool, nach_rang)]
        /// Abmessungen von Bildern mitlesen (nur, wenn die Spalte zu sehen ist: es heißt, jede Datei zu öffnen)
        #[qproperty(bool, mit_abmessungen)]
        /// Liegt der Ordner in einem Git-Arbeitsverzeichnis: der Zweig (sonst leer), und ob Git gefragt wird
        #[qproperty(QString, git_zweig)]
        #[qproperty(QString, git_fraglich)]
        #[qproperty(QString, git_gruende)]
        #[qproperty(bool, mit_git)]
        /// Schaut nur hinein (Spalten neben der eigentlichen Seite): merkt sich keine besuchten Orte
        #[qproperty(bool, nebenbei)]
        /// Der Ordner ließ sich mangels Rechten nicht lesen (dann bietet die Liste „Als Administrator öffnen“ an)
        #[qproperty(bool, kein_zugriff)]
        /// Dieser Ordner und alles darunter wird über den Helfer als Administrator gelesen, nur zum Ansehen
        #[qproperty(bool, admin)]
        /// Was bei Ordnern in der Spalte „Größe“ steht: 0 Anzahl der Einträge, 1 Gesamtgröße, 2 nichts
        #[qproperty(i32, inhalt_art)]
        /// Gruppieren nach: "" nicht, "sortierung" wie sortiert, sonst ein Schlüssel aus nex-core gruppen::Nach
        #[qproperty(QString, gruppe_nach)]
        /// Die Liste ist gerade gruppiert (nicht im Baum, nicht nach Güte)
        #[qproperty(bool, gruppiert)]
        /// Zeigt den Inhalt eines Archivs, nur zum Lesen: die Archivdatei (die äußerste), sonst leer
        #[qproperty(QString, archiv)]
        /// Zeigt eine Schublade von nextrans (`nextrans:/12/…`): ihre Nummer, sonst 0. Dann ist auch `netz` gesetzt
        /// (nichts Lokales lesen, nicht beobachten).
        #[qproperty(i32, schublade)]
        /// Ihr Name (für die Pfadleiste) und was man darin darf: owner, edit, read
        #[qproperty(QString, schublade_name)]
        #[qproperty(QString, schublade_recht)]
        /// Im Öffnen- und Speichern-Dialog: 0 nicht, 1 Dateien wählen (Doppelklick wählt, statt zu öffnen), 2 nur
        /// Ordner zeigen. Setzen über wahl_einstellen.
        #[qproperty(i32, waehlen)]
        /// Wie viele Einträge der Dialog hier ausblendet, weil sie keine Ordner sind oder nicht zum Typ passen
        #[qproperty(i32, verborgen)]
        /// Zählt hoch, wenn der Mensch selbst etwas auswählt oder umbenennt (setzt die Dateiliste); siehe
        /// `auswahl_nur_bei`
        #[qproperty(i32, beruehrt)]
        /// RAW und JPEG als ein Foto (nex-core fotogruppe.rs), setzen über `fotos_setzen`; und ob hier gerade welche stehen
        #[qproperty(bool, fotos)]
        #[qproperty(bool, fotos_da)]
        type Ordnermodell = super::OrdnermodellRust;
    }

    impl cxx_qt::Threading for Ordnermodell {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Geht zu einem Ordner (Pfad, file://-Adresse, `~`, relativ zum aktuellen). Eine Datei wird geöffnet.
        #[qinvokable]
        fn oeffnen(self: Pin<&mut Ordnermodell>, eingabe: &QString);
        /// Geht zum zuletzt gezeigten Ordner; gibt es ihn nicht mehr, zum nächsten darüber, der noch da ist
        #[qinvokable]
        fn ankommen(self: Pin<&mut Ordnermodell>, ordner: &QString);
        /// Geht dorthin, wo ein Tab zuletzt stand. Ist der Ordner weg, zum nächsten darüber, mit Bescheid; eine Datei an
        /// seiner Stelle wird nicht geöffnet.
        #[qinvokable]
        fn wiederkommen(self: Pin<&mut Ordnermodell>, ordner: &QString);
        /// Ein Archiv wie einen Ordner betreten (Rechtsklick „Als Ordner öffnen“)
        #[qinvokable]
        fn als_ordner_oeffnen(self: Pin<&mut Ordnermodell>, pfad: &QString);
        /// Aus dem gezeigten Archiv in den Ordner, in dem es liegt
        #[qinvokable]
        fn archiv_verlassen(self: Pin<&mut Ordnermodell>);
        /// Doppelklick oder Enter auf einer Zeile
        #[qinvokable]
        fn aktivieren(self: Pin<&mut Ordnermodell>, zeile: i32);
        /// Dialog: `art` wie `waehlen`, dazu der Typfilter als JSON (nex_core::dateiwahl::Typfilter; leer: alle)
        #[qinvokable]
        fn wahl_einstellen(self: Pin<&mut Ordnermodell>, art: i32, typfilter: &QString);
        /// Dialog: Dateien aus einem Archiv herausholen, damit das fragende Programm echte Pfade bekommt; danach
        /// `wahl_geholt` (oder `gescheitert`)
        #[qinvokable]
        fn wahl_holen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Öffnet `ordner` und wählt danach `pfade` aus (für „Im Ordner anzeigen“)
        #[qinvokable]
        fn zeigen(self: Pin<&mut Ordnermodell>, ordner: &QString, pfade: &QStringList);
        /// Liest den gezeigten Ordner als Administrator (fragt über Polkit nach dem Passwort)
        #[qinvokable]
        fn als_admin(self: Pin<&mut Ordnermodell>);
        /// Zurück zu den eigenen Rechten: geht in den Ordner über dem, der als Administrator geöffnet wurde
        #[qinvokable]
        fn admin_beenden(self: Pin<&mut Ordnermodell>);
        #[qinvokable]
        fn zurueck(self: Pin<&mut Ordnermodell>);
        #[qinvokable]
        fn vor(self: Pin<&mut Ordnermodell>);
        #[qinvokable]
        fn hoch(self: Pin<&mut Ordnermodell>);
        #[qinvokable]
        fn neu_laden(self: Pin<&mut Ordnermodell>);
        /// Sucht nach Namen im Ordner und allen Unterordnern; leerer Text zeigt wieder den Ordner
        #[qinvokable]
        fn suchen(self: Pin<&mut Ordnermodell>, text: &QString);
        /// Dieselbe Suche noch einmal auf dem Laufwerk selbst statt in den gemerkten Namen
        #[qinvokable]
        fn genau_suchen(self: Pin<&mut Ordnermodell>);
        /// Sucht in den gemerkten Namen eines Netzlaufwerks, auch wenn es `ort` gerade nicht gibt
        #[qinvokable]
        fn gemerkt_suchen(self: Pin<&mut Ordnermodell>, ort: &QString, text: &QString);
        /// Klick auf eine Spaltenüberschrift: gleiche Spalte dreht die Richtung um
        #[qinvokable]
        fn sortieren_nach(self: Pin<&mut Ordnermodell>, spalte: i32);
        /// Sortierung genau so (Ansicht je Ordner), ohne Umschalten
        #[qinvokable]
        fn sortierung_setzen(self: Pin<&mut Ordnermodell>, spalte: i32, absteigend: bool);
        /// Details als Baum: Ordner lassen sich aufklappen; aus klappt alle zu
        #[qinvokable]
        fn baum_setzen(self: Pin<&mut Ordnermodell>, an: bool);
        /// Klappt einen Ordner im Baum auf oder zu (zu auch alles darin)
        #[qinvokable]
        fn aufklappen(self: Pin<&mut Ordnermodell>, pfad: &QString, auf: bool);
        /// Schaltet das Lesen der Abmessungen ein oder aus; eingeschaltet liest es den Ordner neu
        #[qinvokable]
        fn abmessungen_lesen(self: Pin<&mut Ordnermodell>, an: bool);
        #[qinvokable]
        fn versteckte_zeigen(self: Pin<&mut Ordnermodell>, zeigen: bool);
        /// Stellt ein, was bei Ordnern in der Spalte „Größe“ steht (siehe `inhalt_art`)
        #[qinvokable]
        fn inhalt_einstellen(self: Pin<&mut Ordnermodell>, art: i32);
        /// Zählt im Hintergrund die Ordner in den Zeilen `von` bis `bis` (die gerade zu sehen sind)
        #[qinvokable]
        fn inhalt_anfragen(self: Pin<&mut Ordnermodell>, von: i32, bis: i32);
        /// Gruppieren nach (siehe `gruppe_nach`)
        #[qinvokable]
        fn gruppieren(self: Pin<&mut Ordnermodell>, nach: &QString);
        /// Wie viele Symbole nebeneinander stehen (0 in Listen): Gruppen beginnen dann in einer neuen Reihe
        #[qinvokable]
        fn raster_setzen(self: Pin<&mut Ordnermodell>, spalten: i32);
        /// Klappt eine Gruppe ein oder aus
        #[qinvokable]
        fn gruppe_umschalten(self: Pin<&mut Ordnermodell>, name: &QString);
        /// Ob die Zeile ein Gruppenkopf oder ein Füller im Raster ist (keine Datei)
        #[qinvokable]
        fn ist_kopf(self: &Ordnermodell, zeile: i32) -> bool;
        #[qinvokable]
        fn filtern(self: Pin<&mut Ordnermodell>, text: &QString);
        #[qinvokable]
        fn filter_einstellen(self: Pin<&mut Ordnermodell>, art: i32, gross: bool);
        #[qinvokable]
        fn ordner_zuerst_setzen(self: Pin<&mut Ordnermodell>, zuerst: bool);
        /// Zeile eines Pfads, -1 wenn nicht (mehr) in der Liste
        #[qinvokable]
        fn zeile_von(self: &Ordnermodell, pfad: &QString) -> i32;
        /// Welche der Pfade nicht (mehr) zu sehen sind
        #[qinvokable]
        fn fehlende(self: &Ordnermodell, pfade: &QStringList) -> QStringList;
        /// Tippen springt zur Datei: die Zeile, deren Name mit `text` beginnt, gesucht ab der Zeile `ab`; -1 ohne
        /// Treffer
        #[qinvokable]
        fn getippt(self: &Ordnermodell, text: &QString, ab: i32) -> i32;
        /// Öffnet Dateien mit ihren Standardprogrammen, je Programm zusammen (Ordner überspringt es)
        #[qinvokable]
        fn dateien_oeffnen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Für die Schnellansicht: Pfad, Adresse, Name, MIME-Typ, Symbol, Ersatzsymbol, Typname, „1“ bei Ordnern,
        /// Größe, Änderungszeit (ms), Zeichen eines Fotos aus mehreren Dateien („RAW+JPG“) und Zahl seiner Dateien; leer,
        /// wenn es die Zeile nicht gibt
        #[qinvokable]
        fn vorschau_daten(self: &Ordnermodell, zeile: i32) -> QStringList;
        /// Für die Informationsleiste: alles, was die Vorschau einer Zeile braucht, als JSON (leer ohne Zeile)
        #[qinvokable]
        fn eintrag_daten(self: &Ordnermodell, zeile: i32) -> QString;
        /// Pfade der sichtbaren Zeilen von `von` bis `bis` (beide eingeschlossen, Reihenfolge egal)
        #[qinvokable]
        fn pfade_zwischen(self: &Ordnermodell, von: i32, bis: i32) -> QStringList;
        /// Die Pfade der sichtbaren Einträge, deren Name auf eines der Muster passt („*.jpg; *.png“)
        #[qinvokable]
        fn muster_treffer(self: &Ordnermodell, muster: &QString) -> QStringList;
        /// Was an den Mustern nicht stimmt, sonst ""
        #[qinvokable]
        fn muster_fehler(self: &Ordnermodell, muster: &QString) -> QString;
        /// Die Pfade der sichtbaren Einträge von derselben Art wie einer der `pfade`
        #[qinvokable]
        fn gleiche_art(self: &Ordnermodell, pfade: &QStringList) -> QStringList;
        /// Summe der Dateigrößen (Ordner zählen noch nicht mit)
        #[qinvokable]
        fn groesse_von(self: &Ordnermodell, pfade: &QStringList) -> f64;
        #[qinvokable]
        fn kopieren(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        #[qinvokable]
        fn ausschneiden(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Fügt Dateien aus der Zwischenablage in den aktuellen Ordner ein
        #[qinvokable]
        fn einfuegen(self: Pin<&mut Ordnermodell>);
        /// Abgelegte Adressen nach `ziel` kopieren oder verschieben
        #[qinvokable]
        fn ablegen(self: Pin<&mut Ordnermodell>, uris: &QStringList, ziel: &QString, verschieben: bool);
        /// Liegen alle diese Adressen schon direkt in `ziel`? (Dann ist Ablegen dort sinnlos.)
        #[qinvokable]
        fn schon_dort(self: &Ordnermodell, uris: &QStringList, ziel: &QString) -> bool;
        /// Ausgewählte Pfade nach `ziel` kopieren oder verschieben: zur anderen Seite der geteilten Ansicht
        #[qinvokable]
        fn hinueber(self: Pin<&mut Ordnermodell>, pfade: &QStringList, ziel: &QString, verschieben: bool);
        #[qinvokable]
        fn umbenennen(self: Pin<&mut Ordnermodell>, pfad: &QString, name: &QString);
        /// Warum `pfad` nicht so heißen kann; leer, wenn nichts dagegen spricht
        #[qinvokable]
        fn umbenennen_pruefen(self: &Ordnermodell, pfad: &QString, name: &QString) -> QString;
        /// Vorschau für Umbenennen in Serie: `auftrag` als JSON (serienname::Auftrag::aus_json); Antwort JSON
        /// `{zeilen: [{pfad, alt, neu, problem}], fehler}`
        #[qinvokable]
        fn serie_vorschau(self: &Ordnermodell, pfade: &QStringList, auftrag: &QString) -> QString;
        /// Wandelt Bilder um (`wunsch` als JSON, nex_core::bildwandel::Wunsch::aus_json)
        #[qinvokable]
        fn bilder_umwandeln(self: Pin<&mut Ordnermodell>, pfade: &QStringList, wunsch: &QString);
        /// Dreht Bilder um `viertel` Vierteldrehungen im Uhrzeigersinn (3: nach links)
        #[qinvokable]
        fn bilder_drehen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, viertel: i32);
        /// Benennt `pfade` nach `auftrag` um (alles, was in der Vorschau ohne Problem war), als ein Schritt für Strg+Z
        #[qinvokable]
        fn serie_umbenennen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, auftrag: &QString);
        /// Bestätigte Vorschläge aus den Regeln von `ordner` (JSON-Liste, Vorschlagsfenster.qml), ein Schritt für Strg+Z
        #[qinvokable]
        fn regeln_ausfuehren(self: Pin<&mut Ordnermodell>, ordner: &QString, vorschlaege: &QString);
        #[qinvokable]
        fn neuer_ordner(self: Pin<&mut Ordnermodell>, name: &QString);
        /// Neuer Ordner `name` im gezeigten Ordner, die Einträge kommen hinein (ein Schritt für Strg+Z)
        #[qinvokable]
        fn in_neuen_ordner(self: Pin<&mut Ordnermodell>, pfade: &QStringList, name: &QString);
        /// Neue Datei im Ordner: leer oder als Kopie von `vorlage` (Pfad, leer: leere Datei)
        #[qinvokable]
        fn neue_datei(self: Pin<&mut Ordnermodell>, name: &QString, vorlage: &QString);
        /// Was „Neu erstellen“ anbietet, als JSON [{name, dateiname, symbol, datei}]
        #[qinvokable]
        fn vorlagen(self: &Ordnermodell) -> QString;
        /// Kopien der Einträge neben ihnen, mit Nummer im Namen
        #[qinvokable]
        fn duplizieren(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Rechte ändern; `wunsch` als JSON {besitzer, gruppe, andere: "keiner"|"lesen"|"schreiben"|null,
        /// ausfuehrbar: bool|null, gid: Zahl|null, darin: bool}
        #[qinvokable]
        fn rechte_setzen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, wunsch: &QString);
        /// Liegen in der Zwischenablage Dateien, die sich hier einfügen lassen?
        #[qinvokable]
        fn kann_einfuegen(self: &Ordnermodell) -> bool;
        /// Was Einfügen hier täte: "dateien", "text" oder "bild" (werden zu einer Datei), leer: nichts
        #[qinvokable]
        fn einfuege_art(self: &Ordnermodell) -> QString;
        /// Verknüpfungen auf das Abgelegte in `ziel` anlegen
        #[qinvokable]
        fn verknuepfen(self: Pin<&mut Ordnermodell>, uris: &QStringList, ziel: &QString);
        /// Text in die Zwischenablage (Pfade, Adressen)
        #[qinvokable]
        fn text_kopieren(self: &Ordnermodell, text: &QString);
        /// Dateiarten der Einträge aus der Liste (ohne aufs Laufwerk zu schauen), als JSON [{mime, typ}], jede einmal
        #[qinvokable]
        fn arten_von(self: &Ordnermodell, pfade: &QStringList) -> QString;
        /// Leer, wenn der Name geht, sonst ein Satz, warum nicht (für die Eingabe, solange man tippt)
        #[qinvokable]
        fn name_pruefen(self: &Ordnermodell, name: &QString) -> QString;
        #[qinvokable]
        fn wegwerfen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Packt die Einträge in ein Archiv `name` im gezeigten Ordner (`format`: zip, tar.gz, tar.xz, tar.zst, 7z)
        #[qinvokable]
        fn packen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, name: &QString, format: &QString);
        /// Wie `packen`, mit Passwort (nur ZIP und 7z); `namen`: auch die Namen verschlüsseln (nur 7z)
        #[qinvokable]
        fn packen_geheim(self: Pin<&mut Ordnermodell>, pfade: &QStringList, name: &QString, format: &QString, passwort: &QString, namen: bool);
        /// Vorschlag für den Namen des Archivs
        #[qinvokable]
        fn packen_vorschlag(self: &Ordnermodell, pfade: &QStringList, format: &QString) -> QString;
        /// Entpackt Archive nach `ziel`; leer: jedes neben sich
        #[qinvokable]
        fn entpacken(self: Pin<&mut Ordnermodell>, pfade: &QStringList, ziel: &QString);
        #[qinvokable]
        #[cxx_name = "gitVertrauen"]
        fn git_vertrauen(self: Pin<&mut Ordnermodell>, wurzel: &QString) -> QString;
        /// Die Archive unter den Einträgen
        #[qinvokable]
        fn archive_unter(self: &Ordnermodell, pfade: &QStringList) -> QStringList;
        /// Gibt es bsdtar zum Packen und Entpacken?
        #[qinvokable]
        fn packen_geht(self: &Ordnermodell) -> bool;
        #[qinvokable]
        fn loeschen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        #[qinvokable]
        fn ziehen(self: Pin<&mut Ordnermodell>, pfade: &QStringList) -> i32;
        /// Einträge des Papierkorbs an ihren alten Platz zurücklegen
        #[qinvokable]
        fn zuruecklegen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        #[qinvokable]
        fn papierkorb_leeren(self: Pin<&mut Ordnermodell>);
        /// Was im gezeigten Papierkorb länger als 30 Tage liegt
        #[qinvokable]
        fn korb_altes(self: &Ordnermodell) -> QStringList;
        /// Zeigt im Papierkorb des NAS, was aus diesem Ordner gelöscht wurde
        #[qinvokable]
        fn netzkorb_oeffnen(self: Pin<&mut Ordnermodell>);
        /// Legt Einträge aus dem Papierkorb eines NAS an ihren alten Platz
        #[qinvokable]
        fn netzkorb_zuruecklegen(self: Pin<&mut Ordnermodell>, pfade: &QStringList);
        /// Auf den Papierkorb gezogene Adressen hineinlegen
        #[qinvokable]
        fn wegwerfen_adressen(self: Pin<&mut Ordnermodell>, uris: &QStringList);
        /// Gibt den Einträgen ein Schlagwort (`dazu`) oder nimmt es ihnen; lässt sich rückgängig machen
        #[qinvokable]
        fn schlagwort(self: Pin<&mut Ordnermodell>, pfade: &QStringList, name: &QString, dazu: bool);
        /// Benennt ein Schlagwort an allen Dateien im Persönlichen Ordner um; leeres `neu` entfernt es überall
        #[qinvokable]
        fn schlagwort_ueberall(self: Pin<&mut Ordnermodell>, alt: &QString, neu: &QString);
        /// Gibt Ordnern ein eigenes Symbol (Name aus dem Symbolthema oder Pfad zu einem Bild); leer: das übliche
        #[qinvokable]
        fn ordnersymbol_setzen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, symbol: &QString);
        /// Das eigene Symbol eines Ordners, sonst leer
        #[qinvokable]
        fn ordnersymbol_von(self: &Ordnermodell, pfad: &QString) -> QString;
        /// Ein Ordnerbild aus Farbe und Lucide-Symbol als data:-Adresse, für die Vorschau
        #[qinvokable]
        fn ordnerbild_vorschau(self: &Ordnermodell, symbol: &QString, farbe: &QString, symbolfarbe: &QString) -> QString;
        /// Gibt Ordnern ein selbst gezeichnetes Bild: Farbe, Lucide-Symbol (leer: ohne), Symbolfarbe (leer: passend)
        #[qinvokable]
        fn ordnerbild_setzen(
            self: Pin<&mut Ordnermodell>,
            pfade: &QStringList,
            symbol: &QString,
            farbe: &QString,
            symbolfarbe: &QString,
        );
        /// Was nexplorer einem Ordner gezeichnet hat, als JSON {symbol, farbe, symbolfarbe}; sonst {}
        #[qinvokable]
        fn ordnerbild_von(self: &Ordnermodell, pfad: &QString) -> QString;
        /// Die Farbe der Ordner im Symbolthema
        #[qinvokable]
        fn thema_ordnerfarbe(self: &Ordnermodell) -> QString;
        /// Gibt es den Ordner? Orte im Netz gelten als vorhanden (nachzusehen kann dauern).
        #[qinvokable]
        fn gibt_ordner(self: &Ordnermodell, pfad: &QString) -> bool;
        /// Wie viele der Einträge Ordner sind
        #[qinvokable]
        fn ordner_unter(self: &Ordnermodell, pfade: &QStringList) -> i32;
        /// Die Ordner unter den Einträgen, in der Reihenfolge der Liste
        #[qinvokable]
        fn nur_ordner(self: &Ordnermodell, pfade: &QStringList) -> QStringList;
        /// Wie viele der Einträge welches Schlagwort tragen, als JSON `{"Rot": 2}`
        #[qinvokable]
        fn schlagworte_von(self: &Ordnermodell, pfade: &QStringList) -> QString;
        /// Strg+Z: den letzten Dateiauftrag umkehren (gilt für alle Fenster)
        #[qinvokable]
        fn rueckgaengig(self: Pin<&mut Ordnermodell>);
        /// Einen bestimmten Schritt aus dem Verlauf umkehren (`rueckgaengig`) oder wiederholen
        #[qinvokable]
        fn zuruecknehmen(self: Pin<&mut Ordnermodell>, nummer: i32, rueckgaengig: bool);
        /// Strg+Umschalt+Z
        #[qinvokable]
        fn wiederholen(self: Pin<&mut Ordnermodell>);

        /// Schaltet „RAW und JPEG zusammenfassen“ um
        #[qinvokable]
        fn fotos_setzen(self: Pin<&mut Ordnermodell>, an: bool);
        /// Die Einträge mit allen Dateien ihrer Fotos, je Foto die gezeigte zuerst. Was etwas mit Dateien tut, bekommt
        /// diese Liste (Dateiliste.auswahlListe), nicht die gezeigten Pfade allein.
        #[qinvokable]
        fn mit_beidateien(self: &Ordnermodell, pfade: &QStringList) -> QStringList;
        /// Wie viel das wirklich ist: „3 Elemente“, „1 Foto, 3 Dateien“ (auch, wenn die Beidateien schon dabei sind)
        #[qinvokable]
        fn umfang(self: &Ordnermodell, pfade: &QStringList) -> QString;
        /// Wie viele der Einträge Fotos aus mehreren Dateien sind
        #[qinvokable]
        fn fotos_unter(self: &Ordnermodell, pfade: &QStringList) -> i32;
        /// Zeigt die Dateien dieser Fotos einzeln (`an`) oder wieder zusammen, bis zum nächsten Ordner
        #[qinvokable]
        fn einzeln_zeigen(self: Pin<&mut Ordnermodell>, pfade: &QStringList, an: bool);
        /// Gehört einer der Einträge zu einem Foto, das gerade einzeln gezeigt wird?
        #[qinvokable]
        fn einzeln_gezeigt(self: &Ordnermodell, pfade: &QStringList) -> bool;

        /// Nach dem Laden: diese Zeile auswählen (etwa den Ordner, aus dem man nach oben gegangen ist)
        #[qsignal]
        fn markieren(self: Pin<&mut Ordnermodell>, pfad: QString);
        /// Die Zeilen sind neu gesetzt, umsortiert oder abgeglichen und stehen fest: Auswahl, aktueller Eintrag und
        /// ein offenes Umbenennen richten sich jetzt danach
        #[qsignal]
        fn liste_gesetzt(self: Pin<&mut Ordnermodell>);
        /// Kurze Meldung für die Statuszeile
        #[qsignal]
        fn meldung(self: Pin<&mut Ordnermodell>, text: QString);
        /// Etwas ging schief: Das bleibt in der Statuszeile stehen, bis man es schließt
        #[qsignal]
        fn gescheitert(self: Pin<&mut Ordnermodell>, text: QString);
        /// Nach dem Laden: diese Pfade auswählen (etwa eben Eingefügtes)
        #[qsignal]
        fn auswahl_setzen(self: Pin<&mut Ordnermodell>, pfade: QStringList);
        /// Im Dialog: eine Datei wurde mit Doppelklick oder Enter gewählt
        #[qsignal]
        fn gewaehlt(self: Pin<&mut Ordnermodell>, pfad: QString);
        /// Im Dialog: was `wahl_holen` aus dem Archiv geholt hat, in derselben Reihenfolge
        #[qsignal]
        fn wahl_geholt(self: Pin<&mut Ordnermodell>, pfade: QStringList);
        /// In einer Schublade braucht es nextrans mit Fortschritt: `art` "oeffnen" (Orte der Schublade), "hochladen"
        /// (lokale Pfade nach `ort`) oder "herunterladen" (Orte der Schublade nach dem lokalen `ort`); `pfade` als JSON
        #[qsignal]
        fn schublade_auftrag(self: Pin<&mut Ordnermodell>, art: QString, ort: QString, pfade: QString);
    }

    extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &Ordnermodell, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Ordnermodell) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Ordnermodell, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut Ordnermodell>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut Ordnermodell>);
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut Ordnermodell>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut Ordnermodell>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut Ordnermodell>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut Ordnermodell>);
        #[inherit]
        fn index(self: &Ordnermodell, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(self: Pin<&mut Ordnermodell>, top_left: &QModelIndex, bottom_right: &QModelIndex, roles: &QList_i32);
    }
}

/// Rollen der Zeilen, so heißen sie in QML
const ROLLEN: [&str; 31] = [
    "name", "pfad", "uri", "istOrdner", "groesse", "geaendert", "symbol", "ersatz", "typname", "versteckt", "verknuepfung",
    "herkunft", "schlagworte", "erstellt", "zugriff", "rechte", "besitzer", "gruppe", "ziel", "abmessungen", "tiefe",
    "offen", "inhalt", "kopf", "gruppenname", "gruppenzahl", "gruppezu", "git", "fundstelle",
    "fotozeichen", "fotodateien",
];

/// So tief klappt der Baum höchstens auf (ein Ordner, der auf sich selbst verweist, endet hier)
const BAUM_TIEFE: u16 = 32;

/// Spalten, die nur die Oberfläche kennt (Nummern wie in Dateiliste.qml); die übrigen ordnet nex-core
const SPALTE_SCHLAGWORTE: i32 = 10;
const SPALTE_ABMESSUNGEN: i32 = 11;

/// Was im Archiv auf Ändern antwortet
/// Aus dem Browser kopierte Links stehen auch als Adressliste in der Zwischenablage
fn ist_webadresse(adresse: &str) -> bool {
    adresse.starts_with("https://") || adresse.starts_with("http://")
}

const AUS_SCHUBLADE: &str = merk!(
    "Aus einer Schublade erst herunterladen: Rechtsklick › Herunterladen, oder Umschalt+F5 in den anderen Bereich."
);

/// Pfade als JSON-Liste (für QML)
fn json_liste(pfade: &[PathBuf]) -> String {
    serde_json::to_string(&pfade.iter().map(|p| kennung(p)).collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into())
}

const NUR_LESEN: &str = merk!("Archive zeigt nexplorer nur zum Lesen. Zum Ändern erst entpacken.");

/// Adresse des Papierkorbs, wie Dolphin sie schreibt
const PAPIERKORB: &str = "trash:/";
const ERSTE_ROLLE: i32 = 256; // Qt::UserRole

/// Eine Zeile mit allem, was die Anzeige braucht; im Hintergrund vorbereitet.
#[derive(Clone)]
struct Zeile {
    eintrag: Eintrag,
    symbol: String,
    ersatz: String,
    typname: String,
    mime: String,
    /// Nur im Papierkorb: woher der Eintrag kam
    weggelegt: Option<ImPapierkorb>,
    /// Schlagworte (nicht im Netz und nicht im Papierkorb gelesen)
    schlagworte: Vec<String>,
    /// Breite und Höhe von Bildern, wenn die Spalte zu sehen ist
    abmessungen: Option<(u32, u32)>,
    /// Im Baum: 0 im Ordner selbst, 1 in einem aufgeklappten Ordner darin usw.
    tiefe: u16,
    /// Bei Ordnern, sobald gezählt: Einträge oder Bytes (je nach `inhalt_art`); `Some(None)`: wird nicht gezählt
    inhalt: Option<Option<u64>>,
    /// Bewertung (0 bis 10) und Kommentar, wie Dolphin sie ablegt (nur lokal gelesen)
    bewertung: u8,
    kommentar: String,
    /// Keine Datei, sondern 1 ein Gruppenkopf oder 2 ein Füller, der die Reihe im Raster auffüllt
    kopf: u8,
    /// Gruppiert: die Gruppe, in der die Zeile steht (eine Datei mit zwei Schlagworten steht zweimal da)
    gruppe: Option<gruppen::Gruppe>,
    /// Beim Kopf: wie viele Einträge die Gruppe hat, ob sie eingeklappt ist; bei Füllern ihre Nummer
    gruppenzahl: u32,
    gruppe_zu: bool,
    /// Bei einer Suche im Inhalt: die Zeile, in der es steht
    fundstelle: String,
    /// Gehört zu einem Foto aus mehreren Dateien; `beigelegt` ist, was davon nicht zu sehen ist
    foto: Option<Arc<Fotodateien>>,
    beigelegt: bool,
}

/// Ein Foto aus mehreren Dateien (RAW und JPEG, nex-core fotogruppe.rs)
struct Fotodateien {
    /// Alle Dateien, die gezeigte zuerst
    dateien: Vec<PathBuf>,
    /// „RAW+JPG“
    zeichen: String,
    /// Größe der gezeigten Datei allein (in ihrer Zeile steht die aller zusammen)
    eigene: u64,
}

impl Fotodateien {
    fn namen(&self) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
        self.dateien.iter().map(|d| d.file_name().unwrap_or_default().to_string_lossy())
    }
}

/// Woran sich nexplorer ein Foto merkt: der Pfad ohne Endung
fn fotostamm(pfad: &Path) -> PathBuf {
    pfad.with_extension("")
}

/// Sucht die Fotos unter den Zeilen (`an`; sonst löst es sie nur auf): Eine Zeile zeigt das Foto, mit der Größe aller
/// seiner Dateien, die anderen sind beigelegt. `einzeln`: Fotos, deren Dateien jemand einzeln sehen will. Sagt, ob sich
/// an den Größen etwas geändert haben kann.
fn fotos_bilden(zeilen: &mut [Zeile], an: bool, einzeln: &std::collections::HashSet<PathBuf>) -> bool {
    let mut geaendert = false;
    for z in zeilen.iter_mut().filter(|z| z.foto.is_some()) {
        if let Some(f) = z.foto.take().filter(|_| !std::mem::take(&mut z.beigelegt)) {
            z.eintrag.groesse = f.eigene;
        }
        geaendert = true;
    }
    if !an {
        return geaendert;
    }
    let dateien = zeilen.iter().enumerate().filter(|(_, z)| z.kopf == 0 && !z.eintrag.ist_ordner());
    let gefunden = fotogruppe::finden(dateien.map(|(i, z)| (i, z.eintrag.pfad.as_path())));
    for f in gefunden {
        let gezeigt = f.dateien[0];
        if !einzeln.is_empty() && einzeln.contains(&fotostamm(&zeilen[gezeigt].eintrag.pfad)) {
            continue;
        }
        let foto = Arc::new(Fotodateien {
            dateien: f.dateien.iter().map(|&i| zeilen[i].eintrag.pfad.clone()).collect(),
            zeichen: f.zeichen,
            eigene: zeilen[gezeigt].eintrag.groesse,
        });
        zeilen[gezeigt].eintrag.groesse = f.dateien.iter().map(|&i| zeilen[i].eintrag.groesse).sum();
        for i in f.dateien {
            zeilen[i].beigelegt = i != gezeigt;
            zeilen[i].foto = Some(foto.clone());
        }
        geaendert = true;
    }
    geaendert
}

impl Zeile {
    /// Kopf (art 1) oder Füller (art 2) einer Gruppe
    fn kopf(gruppe: &gruppen::Gruppe, art: u8, zahl: u32, zu: bool) -> Zeile {
        let eintrag = Eintrag {
            name: gruppe.name.clone(),
            pfad: PathBuf::new(),
            art: eintrag::Art::Sonstiges,
            groesse: 0,
            geaendert: None,
            verknuepfung: false,
            ziel_fehlt: false,
            erstellt: None,
            zugriff: None,
            modus: 0,
            uid: 0,
            gid: 0,
            ziel: None,
        };
        Zeile {
            eintrag,
            symbol: String::new(),
            ersatz: String::new(),
            typname: String::new(),
            mime: String::new(),
            weggelegt: None,
            schlagworte: Vec::new(),
            abmessungen: None,
            tiefe: 0,
            inhalt: None,
            bewertung: 0,
            kommentar: String::new(),
            kopf: art,
            gruppe: Some(gruppe.clone()),
            gruppenzahl: zahl,
            gruppe_zu: zu,
            fundstelle: String::new(),
            foto: None,
            beigelegt: false,
        }
    }

    /// Unterscheidet die Zeilen beim Abgleich (dieselbe Datei kann in zwei Gruppen stehen)
    fn schluessel(&self) -> (u8, &[u8], &str, u32) {
        let gruppe = self.gruppe.as_ref().map_or("", |g| g.name.as_str());
        match self.kopf {
            0 => (0, self.eintrag.pfad.as_os_str().as_bytes(), gruppe, 0),
            1 => (1, &[], gruppe, 0),
            _ => (2, &[], gruppe, self.gruppenzahl),
        }
    }
}

/// Zum Nachschlagen: wo ein Pfad steht. Entsteht beim ersten Fragen nach einer Änderung der Liste.
struct Tafel {
    /// Stellen in `alle`, nach Pfad geordnet (gleiche Pfade in der Reihenfolge der Liste)
    nach_pfad: Vec<u32>,
    /// Zu jeder Stelle in `alle` ihre Zeile; `Tafel::KEINE`, wenn sie nicht zu sehen ist
    zeilen: Vec<u32>,
}

impl Tafel {
    const KEINE: u32 = u32::MAX;

    fn neu(alle: &[Zeile], sichtbar: &[usize]) -> Tafel {
        let mut nach_pfad: Vec<u32> = (0..alle.len() as u32).filter(|&i| alle[i as usize].kopf == 0).collect();
        nach_pfad.sort_by_key(|&i| Tafel::bytes(alle, i));
        let mut zeilen = vec![Tafel::KEINE; alle.len()];
        for (j, &i) in sichtbar.iter().enumerate() {
            if let Some(z) = zeilen.get_mut(i) {
                *z = j as u32;
            }
        }
        Tafel { nach_pfad, zeilen }
    }

    fn bytes(alle: &[Zeile], i: u32) -> &[u8] {
        alle[i as usize].eintrag.pfad.as_os_str().as_bytes()
    }

    /// Alle Stellen eines Pfads (mehrere, wenn die Datei in mehreren Gruppen steht)
    fn stellen(&self, alle: &[Zeile], pfad: &Path) -> &[u32] {
        let gesucht = pfad.as_os_str().as_bytes();
        let von = self.nach_pfad.partition_point(|&i| Tafel::bytes(alle, i) < gesucht);
        let zahl = self.nach_pfad[von..].iter().take_while(|&&i| Tafel::bytes(alle, i) == gesucht).count();
        &self.nach_pfad[von..von + zahl]
    }
}

/// Aufeinanderfolgende Zahlen als Blöcke (erste, letzte); `zahlen` steigend
fn bloecke(zahlen: impl IntoIterator<Item = usize>) -> Vec<(usize, usize)> {
    let mut aus: Vec<(usize, usize)> = Vec::new();
    for n in zahlen {
        match aus.last_mut() {
            Some(b) if b.1 + 1 == n => b.1 = n,
            _ => aus.push((n, n)),
        }
    }
    aus
}

/// Ein laufendes Einlesen
struct Lauf {
    seit: Instant,
    /// Wie sortiert wird: Hat sich das inzwischen geändert, gilt das Neue
    ordnung: (Sortierung, i32),
}

/// Was nach dem laufenden Einlesen noch einmal zu lesen ist
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Nochmal {
    Nein,
    /// Es hat sich etwas geändert: mit Abstand
    Bald,
    /// Jemand wartet darauf (ein Auftrag ist fertig, F5): gleich danach
    Sofort,
}

/// Pause zwischen zwei Einlesen wegen Änderungen im Ordner. Große Ordner brauchen lange; eine Datei, die ständig
/// wächst, soll nicht den ganzen Rechner beschäftigen: höchstens ein Fünftel der Zeit wird gelesen.
fn pause_nach(dauer: Duration) -> Duration {
    if dauer < Duration::from_millis(50) { Duration::ZERO } else { (dauer * 4).min(Duration::from_secs(15)) }
}

/// Ab so vielen Zeilen lohnt es, danach Speicher zurückzugeben
const VIELE: usize = 2000;

impl Drop for OrdnermodellRust {
    fn drop(&mut self) {
        // Was noch liest, soll sein Ergebnis gleich wegwerfen
        self.gueltig.store(0, Ordering::Relaxed);
        if self.alle.len() >= VIELE {
            nex_core::speicher::aufraeumen();
        }
    }
}

/// Nur die Dateien und Ordner, jede einmal (ohne Köpfe, Füller und zweite Plätze in anderen Gruppen)
fn echte_zeilen(alle: Vec<Zeile>) -> Vec<Zeile> {
    let behalten: Vec<bool> = {
        let mut gesehen = std::collections::HashSet::with_capacity(alle.len());
        alle.iter().map(|z| z.kopf == 0 && gesehen.insert(z.eintrag.pfad.as_os_str())).collect()
    };
    alle.into_iter()
        .zip(behalten)
        .filter(|(_, ja)| *ja)
        .map(|(mut z, _)| {
            z.gruppe = None;
            z.gruppenzahl = 0;
            z
        })
        .collect()
}

/// Welche Zeilen zu sehen sind: ohne versteckte (wenn nicht gewünscht) und was der Filter nicht durchlässt. Im Baum
/// verschwindet mit einem versteckten Ordner auch, was aufgeklappt unter ihm steht; der Filter gilt nur für die oberste
/// Ebene (was in einem passenden Ordner aufgeklappt ist, bleibt).
/// Was der Dateidialog von den Dateien zeigt: nur Ordner, oder Dateien eines Typs (Ordner immer)
#[derive(Clone, Default)]
struct Wahlsicht {
    nur_ordner: bool,
    typ: Option<nex_core::dateiwahl::Typfilter>,
}

impl Wahlsicht {
    fn zeigt(&self, z: &Zeile) -> bool {
        if z.eintrag.ist_ordner() {
            return true;
        }
        if self.nur_ordner {
            return false;
        }
        let erbt = |typ: &str, eltern: &str| qobject::nex_mime_erbt(&QString::from(typ), &QString::from(eltern));
        self.typ.as_ref().is_none_or(|t| t.passt(&z.eintrag.name, &z.mime, &erbt))
    }
}

/// Was nur der Dialog ausblendet (`Wahlsicht`): Ohne ihn stünde es in der Liste. Auf der obersten Ebene.
fn verborgene<'a>(
    alle: &'a [Zeile],
    versteckte: bool,
    filter: &'a nex_core::namensfilter::Namensfilter,
    wahl: &'a Wahlsicht,
) -> impl Iterator<Item = &'a Zeile> {
    alle.iter().filter(move |z| {
        z.kopf == 0 && z.tiefe == 0 && (versteckte || !z.eintrag.versteckt()) && filter.passt(&z.eintrag.name) && !wahl.zeigt(z)
    })
}

/// Ein Foto bleibt auch, wenn der Filter nur eine seiner anderen Dateien trifft („cr3“)
fn beidatei_passt(z: &Zeile, filter: &nex_core::namensfilter::Namensfilter) -> bool {
    z.foto.as_ref().is_some_and(|f| f.namen().any(|n| filter.passt(&n)))
}

fn sichtbare(
    alle: &[Zeile],
    versteckte: bool,
    filter: &nex_core::namensfilter::Namensfilter,
    wahl: &Wahlsicht,
) -> Vec<usize> {
    let mut verborgen: Option<u16> = None;
    (0..alle.len())
        .filter(|&i| {
            let z = &alle[i];
            if z.beigelegt {
                return false;
            }
            if let Some(t) = verborgen {
                if z.tiefe > t {
                    return false;
                }
                verborgen = None;
            }
            if (!versteckte && z.eintrag.versteckt())
                || (z.tiefe == 0 && !filter.passt(&z.eintrag.name) && !beidatei_passt(z, filter))
                || !wahl.zeigt(z)
            {
                verborgen = Some(z.tiefe);
                return false;
            }
            true
        })
        .collect()
}

impl Zeile {
    /// Ein Eintrag des Papierkorbs: Name und Zeit aus der `.trashinfo`, alles andere von der Datei selbst
    fn aus_papierkorb(w: ImPapierkorb) -> Option<Zeile> {
        let mut eintrag = Eintrag::lesen(&w.datei).ok()?;
        eintrag.name = w.name.to_string_lossy().into_owned();
        eintrag.geaendert = w.geloescht;
        let mut zeile = Zeile::bilden(eintrag);
        zeile.weggelegt = Some(w);
        Some(zeile)
    }

    /// Im Netz: Bei manchen Endungen (PNG) sähe Qt sonst in jede Datei hinein, eine nach der anderen. Nur was keine
    /// bekannte Endung hat, zeigt erst sein Inhalt.
    fn aus_dem_netz(eintrag: Eintrag) -> Zeile {
        if !eintrag.ist_ordner() && crate::dateiwahl::qobject::nex_endung_bekannt(&qs(&eintrag.name)) {
            return Zeile::nur_nach_dem_namen(eintrag);
        }
        Zeile::bilden(eintrag)
    }

    /// Ohne die Datei anzufassen: Art und Symbol nur nach dem Namen (das Laufwerk kann aus sein)
    fn nur_nach_dem_namen(mut eintrag: Eintrag) -> Zeile {
        let pfad = std::mem::replace(&mut eintrag.pfad, Path::new("/dev/null").join(eintrag.name.replace('/', "_")));
        let mut z = Zeile::bilden(eintrag);
        z.eintrag.pfad = pfad;
        z
    }

    fn bilden(eintrag: Eintrag) -> Zeile {
        let mime = qobject::nex_mime(&QString::from(eintrag.pfad.to_string_lossy().as_ref()), eintrag.ist_ordner()).to_string();
        let mut teile = mime.split('\n');
        let mut symbol = teile.next().unwrap_or_default().to_string();
        let ersatz = teile.next().unwrap_or_default().to_string();
        let typname = teile.next().unwrap_or_default().to_string();
        let mime = teile.next().unwrap_or_default().to_string();
        if eintrag.ist_ordner() {
            symbol = orte::ordner_symbol(&eintrag.pfad).unwrap_or("folder").to_string();
        }
        Zeile {
            eintrag,
            symbol,
            ersatz,
            typname,
            mime,
            weggelegt: None,
            schlagworte: Vec::new(),
            abmessungen: None,
            tiefe: 0,
            inhalt: None,
            bewertung: 0,
            kommentar: String::new(),
            kopf: 0,
            gruppe: None,
            gruppenzahl: 0,
            gruppe_zu: false,
            fundstelle: String::new(),
            foto: None,
            beigelegt: false,
        }
    }
}

type Ergebnis = Result<Vec<Zeile>, String>;

/// Was nur lokal gelesen wird (im Netz könnte jeder Zugriff hängen): Schlagworte, eigene Ordnersymbole und, wenn
/// gewünscht, die Abmessungen von Bildern (aus dem Kopf der Datei, wie Qt sie liest)
fn zusaetze_lesen(zeilen: &mut [Zeile], mit_abmessungen: bool) {
    for z in zeilen {
        if mit_abmessungen && z.mime.starts_with("image/") {
            let text = qobject::nex_abmessungen(&pfad_qs(&z.eintrag.pfad)).to_string();
            let mut teile = text.split(' ').filter_map(|t| t.parse::<u32>().ok());
            z.abmessungen = teile.next().zip(teile.next());
        }
        z.schlagworte = schlagworte::lesen(&z.eintrag.pfad);
        z.bewertung = nex_core::metadaten::bewertung(&z.eintrag.pfad);
        z.kommentar = nex_core::metadaten::kommentar(&z.eintrag.pfad);
        if let Some(s) = Some(&z.eintrag).filter(|e| e.ist_ordner()).and_then(|e| ordnersymbol::zum_zeigen(&e.pfad)) {
            // Ein Bild statt eines Namens aus dem Symbolthema. KDE legt in den Schreibtisch selbst ein
            // `Icon=user-desktop` (ein Bildschirm); als Ordner soll er aussehen wie Dokumente, Bilder und die anderen.
            z.symbol = if s.starts_with('/') {
                adresse::zu_uri(Path::new(&s))
            } else if s == "user-desktop" {
                "folder-desktop".into()
            } else {
                s
            };
        }
    }
}

/// Sortiert Zeilen; im Papierkorb und bei Treffern einer Suche (`nach_ort`) ordnet die vierte Spalte nach dem Ort
/// statt nach der Art. Im Baum je Ebene: jeder Ordner behält seinen aufgeklappten Inhalt unter sich.
fn ordnen(zeilen: &mut Vec<Zeile>, o: (Sortierung, i32), nach_ort: bool) {
    if zeilen.iter().all(|z| z.tiefe == 0) {
        zeilen.sort_by(|a, b| vergleich(a, b, o, nach_ort));
    } else {
        let alle = std::mem::take(zeilen);
        *zeilen = baum_ordnen(alle, o, nach_ort);
    }
}

fn baum_ordnen(zeilen: Vec<Zeile>, o: (Sortierung, i32), nach_ort: bool) -> Vec<Zeile> {
    let Some(oben) = zeilen.iter().map(|z| z.tiefe).min() else { return zeilen };
    // Jede Zeile der obersten Ebene mit allem, was unter ihr steht
    let mut gruppen: Vec<(Zeile, Vec<Zeile>)> = Vec::new();
    for z in zeilen {
        match gruppen.last_mut() {
            Some(g) if z.tiefe > oben => g.1.push(z),
            _ => gruppen.push((z, Vec::new())),
        }
    }
    gruppen.sort_by(|a, b| vergleich(&a.0, &b.0, o, nach_ort));
    let mut aus = Vec::new();
    for (kopf, kinder) in gruppen {
        aus.push(kopf);
        aus.extend(baum_ordnen(kinder, o, nach_ort));
    }
    aus
}

/// Liest den Inhalt der aufgeklappten Ordner und setzt ihn unter sie, je Ebene sortiert
fn baum_lesen(
    zeilen: Vec<Zeile>,
    offen: &std::collections::HashSet<PathBuf>,
    o: (Sortierung, i32),
    mit_abmessungen: bool,
    im_netz: bool,
    im_archiv: bool,
) -> Vec<Zeile> {
    let mut aus = Vec::with_capacity(zeilen.len());
    for z in zeilen {
        let tiefe = z.tiefe;
        let pfad = (z.eintrag.ist_ordner() && tiefe < BAUM_TIEFE && offen.contains(&z.eintrag.pfad)).then(|| z.eintrag.pfad.clone());
        aus.push(z);
        let Some(pfad) = pfad else { continue };
        // In einer Schublade aus dem eben gelesenen Inhalt (keine Anfrage je Ordner)
        let liste = if let Some((n, weg)) = schublade::zerlegen(&pfad) {
            crate::nextrans::inhalt_gemerkt(n).and_then(|i| i.ordner_lesen(n, &weg).ok())
        } else if im_archiv {
            archivordner::ordner_lesen(&pfad).ok()
        } else {
            eintrag::ordner_lesen(&pfad).ok()
        };
        let Some(liste) = liste else { continue };
        let bilden = if im_netz { Zeile::aus_dem_netz } else { Zeile::bilden };
        let mut kinder: Vec<Zeile> = liste.into_iter().map(bilden).collect();
        if !im_netz && !im_archiv {
            zusaetze_lesen(&mut kinder, mit_abmessungen);
        }
        ordnen(&mut kinder, o, false);
        for k in &mut kinder {
            k.tiefe = tiefe + 1;
        }
        aus.extend(baum_lesen(kinder, offen, o, mit_abmessungen, im_netz, im_archiv));
    }
    aus
}

fn vergleich(a: &Zeile, b: &Zeile, (s, roh): (Sortierung, i32), nach_ort: bool) -> CmpOrdering {
    // Nach Größe: zwei Ordner nach dem, was in ihnen gezählt ist (Ungezähltes zuletzt), sonst wie immer
    if s.spalte == Spalte::Groesse && roh == Spalte::Groesse.zahl() && a.eintrag.ist_ordner() && b.eintrag.ist_ordner()
        && (a.inhalt.is_some() || b.inhalt.is_some())
    {
        let wert = |z: &Zeile| z.inhalt.flatten();
        let r = wert(a).is_none().cmp(&wert(b).is_none()).then_with(|| {
            let r = wert(a).cmp(&wert(b));
            if s.absteigend { r.reverse() } else { r }
        });
        let name = Sortierung { spalte: Spalte::Name, absteigend: false, ..s };
        return r.then_with(|| sortierung::vergleichen(&a.eintrag, &b.eintrag, name));
    }
    if roh == SPALTE_SCHLAGWORTE || roh == SPALTE_ABMESSUNGEN {
        // Ordner oben wie sonst, dann nach dem Wert der Spalte (ohne Wert ans Ende), sonst nach dem Namen
        {
            let ordner = if s.gemischt { CmpOrdering::Equal } else { b.eintrag.ist_ordner().cmp(&a.eintrag.ist_ordner()) };
            let haupt = if roh == SPALTE_SCHLAGWORTE {
                a.schlagworte.is_empty().cmp(&b.schlagworte.is_empty()).then_with(|| {
                    sortierung::natuerlich(&a.schlagworte.join(","), &b.schlagworte.join(","))
                })
            } else {
                let flaeche = |z: &Zeile| z.abmessungen.map(|(b, h)| u64::from(b) * u64::from(h));
                flaeche(a).is_none().cmp(&flaeche(b).is_none()).then_with(|| flaeche(a).cmp(&flaeche(b)))
            };
            let name = Sortierung { spalte: Spalte::Name, absteigend: false, ..s };
            let r = haupt.then_with(|| sortierung::vergleichen(&a.eintrag, &b.eintrag, name));
            return ordner.then(if s.absteigend { r.reverse() } else { r });
        }
    }
    {
        let ort = |z: &Zeile| match &z.weggelegt {
            Some(w) => w.herkunft.parent().map(Path::to_path_buf),
            None => z.eintrag.pfad.parent().map(Path::to_path_buf),
        };
        if s.spalte == Spalte::Art && nach_ort {
            let r = ort(a).cmp(&ort(b));
            let r = if s.absteigend { r.reverse() } else { r };
            r.then_with(|| sortierung::vergleichen(&a.eintrag, &b.eintrag, Sortierung { spalte: Spalte::Name, ..s }))
        } else {
            sortierung::vergleichen(&a.eintrag, &b.eintrag, s)
        }
    }
}

pub struct OrdnermodellRust {
    ordner: QString,
    laedt: bool,
    fehler: QString,
    versteckte: bool,
    filter: QString,
    filter_art: i32,
    filter_gross: bool,
    filter_fest: bool,
    filter_fehler: QString,
    namensfilter: nex_core::namensfilter::Namensfilter,
    wahlsicht: Wahlsicht,
    waehlen: i32,
    verborgen: i32,
    spalte: i32,
    absteigend: bool,
    vorher: bool,
    nachher: bool,
    ordneranzahl: i32,
    dateianzahl: i32,
    heim: QString,
    papierkorb: bool,
    ordner_zuerst: bool,
    nummer: i32,
    netz: bool,
    langsam: bool,
    netzkorb: QString,
    netzkorb_von: QString,
    suche: QString,
    sucht: bool,
    abgeschnitten: bool,
    namen_stand: QString,
    /// Diese Suche soll die gemerkten Namen übergehen
    genau: bool,
    nach_rang: bool,
    mit_abmessungen: bool,
    git_zweig: QString,
    /// Arbeitsverzeichnis, nach dessen Stand nexplorer nicht gefragt hat, weil seine Einstellungen Befehle starten
    /// könnten (leer: keines), und welche Einstellungen das sind
    git_fraglich: QString,
    git_gruende: QString,
    mit_git: bool,
    /// Der letzte `git status` des Arbeitsverzeichnisses, in dem der Ordner liegt
    git: Option<nex_core::git::Stand>,
    nebenbei: bool,
    /// Zählt die Ordnerwechsel (für „oft besucht“)
    besuch: Arc<AtomicU64>,
    kein_zugriff: bool,
    admin: bool,
    /// Wo das Ansehen als Administrator begann; verlässt man ihn, endet es
    admin_wurzel: Option<PathBuf>,
    /// Die Leitung zum Helfer; fallen gelassen endet er
    admin_leitung: Arc<std::sync::Mutex<Option<nex_core::admin::Verbindung>>>,

    pfad: PathBuf,
    /// Gesetzt, sobald eine neuere Suche die laufende überholt
    suche_abbruch: Arc<AtomicBool>,
    /// alle Einträge, sortiert
    alle: Vec<Zeile>,
    /// sichtbare Einträge als Stellen in `alle`
    sichtbar: Vec<usize>,
    verlauf_zurueck: Vec<PathBuf>,
    verlauf_vor: Vec<PathBuf>,
    /// zählt jedes Laden hoch; Ergebnisse älterer Ladevorgänge werden verworfen
    generation: u64,
    /// das zuletzt übernommene Laden
    fertig: u64,
    /// Wie `generation`, für die lesenden Threads: Was überholt ist, werfen sie gleich selbst weg
    gueltig: Arc<AtomicU64>,
    /// Das laufende Einlesen; je Ansicht höchstens eins für denselben Ordner
    lauf: Option<Lauf>,
    nochmal: Nochmal,
    /// Ein Einlesen mit Abstand steht schon an
    geplant: bool,
    /// Wann das letzte Einlesen fertig war und wie lange danach Pause ist
    zuletzt_fertig: Option<(Instant, Duration)>,
    /// Zum Nachschlagen von Pfaden (siehe `tafel`)
    tafel: OnceCell<Tafel>,
    beruehrt: i32,
    /// nach dem Laden auszuwählen
    markieren_nach_laden: Option<PathBuf>,
    /// nach dem Laden auszuwählen, sobald sie in der Liste sind
    auswahl_nach_laden: Vec<PathBuf>,
    /// Kommt die Auswahl von einem Auftrag: `beruehrt` bei seinem Beginn. Hat der Mensch seitdem selbst ausgewählt
    /// oder benennt gerade um, bleibt es dabei.
    auswahl_nur_bei: Option<i32>,
    beobachter: Option<Beobachter>,
    /// Details als Baum: aufgeklappte Ordner (auch tiefere) und ihre Beobachter
    baum: bool,
    offen: std::collections::HashSet<PathBuf>,
    baum_beobachter: Vec<Beobachter>,
    inhalt_art: i32,
    /// Was schon gezählt ist, für die ganze Sitzung: Ordner und Art → Änderungszeit des Ordners und Ergebnis.
    /// Ändert sich ein Ordner, ändert sich seine Zeit, und er wird neu gezählt.
    inhalt_gezaehlt: std::collections::HashMap<(PathBuf, ordnerinhalt::Art), (Option<std::time::SystemTime>, Option<u64>)>,
    /// Was gerade gezählt wird
    inhalt_laeuft: std::collections::HashSet<PathBuf>,
    /// Gesetzt, wenn das Zählen nicht mehr gebraucht wird (anderer Ordner, andere Art)
    inhalt_abbruch: Arc<AtomicBool>,
    gruppe_nach: QString,
    gruppiert: bool,
    archiv: QString,
    schublade: i32,
    schublade_name: QString,
    schublade_recht: QString,
    /// Symbole nebeneinander im Raster (0: Liste)
    raster_spalten: usize,
    /// Eingeklappte Gruppen (nach Namen; gilt für die Sitzung)
    gruppen_zu: std::collections::HashSet<String>,
    fotos: bool,
    fotos_da: bool,
    /// Fotos, deren Dateien gerade einzeln stehen (`fotostamm`); gilt bis zum nächsten Ordner
    fotos_einzeln: std::collections::HashSet<PathBuf>,
}

static NUMMERN: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

impl Default for OrdnermodellRust {
    fn default() -> Self {
        let heim = nex_core::adresse::aus_eingabe("~", None).unwrap_or_else(|| "/".into());
        Self {
            ordner: QString::default(),
            laedt: false,
            fehler: QString::default(),
            versteckte: false,
            filter: QString::default(),
            filter_art: 0,
            filter_gross: false,
            filter_fest: false,
            filter_fehler: QString::default(),
            namensfilter: nex_core::namensfilter::Namensfilter::Alles,
            wahlsicht: Wahlsicht::default(),
            waehlen: 0,
            verborgen: 0,
            spalte: Spalte::Name.zahl(),
            absteigend: false,
            vorher: false,
            nachher: false,
            ordneranzahl: 0,
            dateianzahl: 0,
            heim: pfad_qs(&heim),
            netz: false,
            langsam: false,
            netzkorb: QString::default(),
            netzkorb_von: QString::default(),
            suche: QString::default(),
            sucht: false,
            abgeschnitten: false,
            namen_stand: QString::default(),
            genau: false,
            nach_rang: false,
            mit_abmessungen: false,
            git_zweig: QString::default(),
            git_fraglich: QString::default(),
            git_gruende: QString::default(),
            mit_git: true,
            git: None,
            nebenbei: false,
            besuch: Arc::default(),
            kein_zugriff: false,
            admin: false,
            admin_wurzel: None,
            admin_leitung: Arc::default(),
            suche_abbruch: Arc::new(AtomicBool::new(false)),
            papierkorb: false,
            ordner_zuerst: true,
            nummer: NUMMERN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
            pfad: PathBuf::new(),
            alle: Vec::new(),
            sichtbar: Vec::new(),
            verlauf_zurueck: Vec::new(),
            verlauf_vor: Vec::new(),
            generation: 0,
            fertig: 0,
            gueltig: Arc::default(),
            lauf: None,
            nochmal: Nochmal::Nein,
            geplant: false,
            zuletzt_fertig: None,
            tafel: OnceCell::new(),
            beruehrt: 0,
            markieren_nach_laden: None,
            auswahl_nach_laden: Vec::new(),
            auswahl_nur_bei: None,
            beobachter: None,
            baum: false,
            offen: std::collections::HashSet::new(),
            baum_beobachter: Vec::new(),
            inhalt_art: 0,
            inhalt_gezaehlt: Default::default(),
            inhalt_laeuft: Default::default(),
            inhalt_abbruch: Arc::new(AtomicBool::new(false)),
            gruppe_nach: QString::default(),
            gruppiert: false,
            archiv: QString::default(),
            schublade: 0,
            schublade_name: QString::default(),
            schublade_recht: QString::default(),
            raster_spalten: 0,
            gruppen_zu: Default::default(),
            fotos: false,
            fotos_da: false,
            fotos_einzeln: Default::default(),
        }
    }
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

/// Ein Pfad für QML, als eindeutige Kennung (siehe `eintrag::kennung`); zurück mit `pfad_von`
fn pfad_qs(p: &Path) -> QString {
    QString::from(kennung(p).as_str())
}

fn pfad_von(p: &QString) -> PathBuf {
    aus_kennung(&p.to_string())
}

/// Der Ordner selbst oder der nächste darüber, den es noch gibt; Netzpfade nie (sie können hängen) und nur absolute
fn noch_da(pfad: &Path) -> Option<PathBuf> {
    if !pfad.is_absolute() || netz::ist_netz(pfad) {
        return None;
    }
    pfad.ancestors().find(|p| p.parent().is_some() && p.is_dir()).map(Path::to_path_buf)
}

/// Ein Pfad auf diesem Rechner, an dem kein Ordner mehr steht. Netzpfade werden nicht geprüft (können hängen), Archive
/// und Schubladen von nextrans sind keine echten Ordner.
fn fehlt(pfad: &Path) -> bool {
    pfad.is_absolute()
        && !netz::ist_netz(pfad)
        && schublade::zerlegen(pfad).is_none()
        && archivordner::zerlegen(pfad).is_none()
        && !pfad.is_dir()
}

/// Besondere Suchen für „Zuletzt verwendet“ in der Seitenleiste
pub const ZULETZT_DATEIEN: &str = "zuletzt:dateien";
pub const ZULETZT_ORTE: &str = "zuletzt:orte";
/// Ebenso die flache Ansicht: alle Dateien aus allen Unterordnern
pub const FLACH: &str = "flach:dateien";

impl qobject::Ordnermodell {
    // ---- Navigation ----

    pub fn oeffnen(self: Pin<&mut Self>, eingabe: &QString) {
        if matches!(eingabe.to_string().trim(), "trash:/" | "trash:" | "trash:///") {
            self.gehe_zu(PathBuf::from(PAPIERKORB), true, None);
            return;
        }
        // Eine Schublade von nextrans oder ein Ort darin; eine Datei darin wird geholt und geöffnet
        if let Some((n, weg)) = schublade::zerlegen(Path::new(eingabe.to_string().trim())) {
            let ziel = schublade::pfad(n, &weg);
            let datei = crate::nextrans::inhalt_gemerkt(n).and_then(|i| i.finden(&weg).map(|p| !p.ordner)).unwrap_or(false);
            if datei {
                self.schublade_auftrag(qs("oeffnen"), QString::default(), qs(&json_liste(&[ziel])));
            } else {
                self.gehe_zu(ziel, true, None);
            }
            return;
        }
        let basis = (!self.pfad.as_os_str().is_empty()).then(|| self.pfad.clone());
        let text = eingabe.to_string();
        let Some(ziel) = adresse::aus_eingabe(&text, basis.as_deref()) else {
            self.meldung(qs(t!("Diese Adresse kann nexplorer noch nicht öffnen.")));
            return;
        };
        // Pfade aus der Liste kommen als Kennung; Adressen (file://) nennen ihre Bytes schon selbst
        let ziel = if text.trim_start().starts_with("file:") { ziel } else { ziel.to_str().map(aus_kennung).unwrap_or(ziel) };
        // Ein Archiv oder ein Ort darin: wie ein Ordner; eine Datei darin wird herausgeholt und geöffnet
        if let Some((_, innen)) = archivordner::zerlegen(&ziel) {
            let datei = !innen.is_empty()
                && archivordner::eintrag_lesen(&ziel).is_some_and(|e| !e.ist_ordner() && archiv::endung_von(&e.name).is_none());
            // Im Dialog ist ein eingetipptes Archiv eine Datei wie jede andere; mit „/“ am Ende geht es hinein
            let gemeint = innen.is_empty() && self.archiv.is_empty() && !text.trim_end().ends_with('/');
            if self.waehlen != 0 && (datei || gemeint) {
                self.datei_zeigen(&ziel);
            } else if datei {
                self.archivdatei_oeffnen(ziel);
            } else {
                self.gehe_zu(ziel, true, None);
            }
            return;
        }
        if self.waehlen != 0 && netz::ist_netz(&ziel) {
            self.netzpfad_waehlen(ziel);
            return;
        }
        // Ein Netzpfad kann hängen: nicht hier prüfen, sondern gleich hingehen; ob es ihn gibt, zeigt das Einlesen
        if netz::ist_netz(&ziel) || ziel.is_dir() {
            self.gehe_zu(ziel, true, None);
        } else if ziel.exists() {
            if self.waehlen != 0 {
                self.datei_zeigen(&ziel);
            } else {
                self.datei_oeffnen(&ziel);
            }
        } else {
            self.meldung(qs(&tf!("„{}“ gibt es nicht.", ziel.display())));
        }
    }

    /// Dialog: in den Ordner dieser Datei gehen und sie dort auswählen. Zeigt die Liste sie nicht, sagt es warum.
    fn datei_zeigen(mut self: Pin<&mut Self>, datei: &Path) {
        let Some(ordner) = datei.parent() else { return };
        let marke: QStringList = std::iter::once(pfad_qs(datei)).collect();
        self.as_mut().zeigen(&pfad_qs(ordner), &marke);
        let Ok(eintrag) = Eintrag::lesen(datei) else { return };
        let name = eintrag.name.clone();
        if !self.versteckte && eintrag.versteckt() {
            self.meldung(qs(&tf!("„{name}“ ist versteckt; Strg+H zeigt versteckte Dateien.", name)));
        } else if !self.wahlsicht.nur_ordner && !self.wahlsicht.zeigt(&Zeile::bilden(eintrag)) {
            self.meldung(qs(&tf!("„{name}“ hat einen anderen Typ als den gewählten.", name)));
        }
    }

    /// Dialog: Ob ein Netzpfad eine Datei ist, sieht ein eigener Thread nach. Antwortet das Laufwerk nicht bald, geht es
    /// hin wie sonst auch; dann zeigt das Einlesen, woran es liegt.
    fn netzpfad_waehlen(self: Pin<&mut Self>, ziel: PathBuf) {
        let faden = self.qt_thread();
        let hier = self.pfad.clone();
        thread::spawn(move || {
            let (melden, hoeren) = std::sync::mpsc::channel();
            let frage = ziel.clone();
            thread::spawn(move || melden.send(frage.is_file()));
            let datei = hoeren.recv_timeout(Duration::from_millis(1500)).unwrap_or(false);
            let _ = faden.queue(move |m: Pin<&mut qobject::Ordnermodell>| {
                // Inzwischen woandershin gegangen
                if m.pfad != hier {
                    return;
                }
                if datei {
                    m.datei_zeigen(&ziel);
                } else {
                    m.gehe_zu(ziel, true, None);
                }
            });
        });
    }

    pub fn wahl_holen(self: Pin<&mut Self>, pfade: &QStringList) {
        let quellen = self.echte_pfade(pfade);
        self.bereitstellen_dann(quellen, Zweck::Ansehen, |m, echt| {
            m.wahl_geholt(echt.iter().map(|p| pfad_qs(p)).collect());
        });
    }

    pub fn ankommen(self: Pin<&mut Self>, ordner: &QString) {
        let heim = pfad_von(&self.heim);
        let ziel = noch_da(&pfad_von(ordner)).unwrap_or(heim);
        self.gehe_zu(ziel, true, None);
    }

    pub fn wiederkommen(mut self: Pin<&mut Self>, ordner: &QString) {
        let ziel = pfad_von(ordner);
        if fehlt(&ziel) {
            self.as_mut().ankommen(ordner);
            let name = ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.meldung(qs(&tf!("Den Ordner „{name}“ gibt es nicht mehr.", name)));
        } else {
            self.oeffnen(ordner);
        }
    }

    pub fn als_ordner_oeffnen(self: Pin<&mut Self>, pfad: &QString) {
        let Some(pfad) = self.echte_pfade(&QStringList::from(pfad)).pop() else { return };
        if archivordner::zerlegen(&pfad).is_some() {
            self.gehe_zu(pfad, true, None);
        } else {
            self.meldung(qs(t!("Das ist kein Archiv, das nexplorer öffnen kann.")));
        }
    }

    pub fn archiv_verlassen(self: Pin<&mut Self>) {
        let archiv = pfad_von(&self.archiv);
        if let Some(oben) = archiv.parent().filter(|_| !self.archiv.is_empty()) {
            self.gehe_zu(oben.to_path_buf(), true, Some(archiv.clone()));
        }
    }

    /// Eine Datei aus einem Archiv: erst herausholen (zum Ansehen, schreibgeschützt), dann öffnen wie sonst
    fn archivdatei_oeffnen(self: Pin<&mut Self>, pfad: PathBuf) {
        self.bereitstellen_dann(vec![pfad], Zweck::Ansehen, |m, echt| {
            if let Some(p) = echt.first() {
                m.datei_oeffnen(p);
            }
        });
    }

    /// Holt Einträge aus dem Archiv in die Ablage (im Hintergrund) und tut dann `danach` mit den echten Pfaden
    fn bereitstellen_dann(
        self: Pin<&mut Self>,
        pfade: Vec<PathBuf>,
        zweck: Zweck,
        danach: impl FnOnce(Pin<&mut qobject::Ordnermodell>, Vec<PathBuf>) + Send + 'static,
    ) {
        let (faden, nummer) = (self.qt_thread(), self.nummer);
        thread::spawn(move || {
            let steuerung = Arc::new(dateiop::Steuerung::default());
            let will_nicht = steuerung.clone();
            let holen = || archivordner::bereitstellen(&pfade, zweck, &steuerung, &mut |_| {});
            let ergebnis = crate::archivpasswort::fragend(
                nummer,
                || false,
                move || will_nicht.abbruch.store(true, Ordering::Relaxed),
                holen,
            );
            // Wer die Frage nach dem Passwort wegklickt, weiß, warum nichts kommt
            let gewollt = steuerung.abgebrochen();
            let _ = faden.queue(move |m| match ergebnis {
                Ok(echt) => danach(m, echt),
                Err(_) if gewollt => m.meldung(qs(t!("Abgebrochen."))),
                Err(f) => m.gescheitert(qs(&f)),
            });
        });
    }

    /// Im Archiv geht nur Lesen: dann sagen, wie es geht, und `true`
    fn nur_lesen(self: Pin<&mut Self>) -> bool {
        if nex_core::apfel::geschuetzt(&self.pfad) {
            self.meldung(qs(sprache::t(nex_core::apfel::NUR_LESEN)));
            return true;
        }
        if self.archiv.is_empty() {
            return false;
        }
        self.meldung(qs(sprache::t(NUR_LESEN)));
        true
    }

    /// Wie `nur_lesen`, für ein Ziel, das auch woanders liegen kann (Ablegen, andere Seite)
    fn ziel_nur_lesen(self: Pin<&mut Self>, ziel: &Path) -> bool {
        if nex_core::apfel::geschuetzt(ziel) {
            self.meldung(qs(sprache::t(nex_core::apfel::NUR_LESEN)));
            return true;
        }
        if !archivordner::ist_drin(ziel) {
            return false;
        }
        self.meldung(qs(sprache::t(NUR_LESEN)));
        true
    }

    /// Fürs Kopieren aus dem Archiv: die herausgeholten Dateien in die Zwischenablage
    pub fn ablage_fuellen(self: Pin<&mut Self>, pfade: &[PathBuf]) {
        if !pfade.is_empty() {
            let uris: QStringList = pfade.iter().map(|p| qs(&adresse::zu_uri(p))).collect();
            qobject::nex_kopieren(&uris, false);
        }
    }

    /// Lokale Dateien (Adressen) an einen Ort in einer Schublade: über nextrans mit Fortschritt
    fn hochladen(self: Pin<&mut Self>, uris: &QStringList, ort: &QString) {
        let quellen: Vec<PathBuf> = uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).collect();
        if quellen.iter().any(|q| schublade::ist_drin(q)) {
            self.meldung(qs(t!("Von Schublade zu Schublade geht nur in nextrans selbst.")));
        } else if quellen.is_empty() {
            self.meldung(qs(t!("Nur Dateien und Ordner dieses Rechners lassen sich in eine Schublade legen.")));
        } else {
            self.schublade_auftrag(qs("hochladen"), ort.clone(), qs(&json_liste(&quellen)));
        }
    }

    /// Eine Änderung in der Schublade `nummer` im Hintergrund (mit ihrem zuletzt gelesenen Inhalt); danach neu lesen
    /// und `markieren` auswählen, oder die Ablehnung melden
    fn in_schublade(
        self: Pin<&mut Self>,
        nummer: i64,
        markieren: Option<PathBuf>,
        tun: impl FnOnce(&schublade::Inhalt) -> Result<(), String> + Send + 'static,
    ) {
        let faden = self.qt_thread();
        let beruehrt = self.beruehrt;
        thread::spawn(move || {
            let ergebnis = match crate::nextrans::inhalt_gemerkt(nummer) {
                Some(i) => tun(&i),
                None => crate::nextrans::inhalt_holen(nummer).and_then(|i| tun(&i)),
            };
            let _ = faden.queue(move |mut m| {
                match ergebnis {
                    Ok(()) => {
                        if let Some(p) = markieren {
                            m.as_mut().nach_laden_auswaehlen(vec![p], Some(beruehrt));
                        }
                    }
                    Err(text) => m.as_mut().gescheitert(qs(&text)),
                }
                if m.schublade as i64 == nummer {
                    m.einlesen(false);
                }
            });
        });
    }

    pub fn als_admin(mut self: Pin<&mut Self>) {
        if self.papierkorb || self.netz || !self.archiv.is_empty() || self.pfad.as_os_str().is_empty() {
            return;
        }
        let wurzel = self.pfad.clone();
        self.as_mut().rust_mut().admin_wurzel = Some(wurzel);
        self.as_mut().set_admin(true);
        self.einlesen(true);
    }

    pub fn admin_beenden(mut self: Pin<&mut Self>) {
        let Some(wurzel) = self.admin_wurzel.clone() else { return };
        self.as_mut().admin_aus();
        let oben = wurzel.parent().map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
        self.gehe_zu(oben, true, Some(wurzel));
    }

    fn admin_aus(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().admin_wurzel = None;
        self.as_mut().set_admin(false);
        // Der Helfer endet, sobald seine Leitung zu ist; das Warten darauf dauert einen Augenblick
        let leitung = self.admin_leitung.clone();
        thread::spawn(move || {
            if let Ok(mut l) = leitung.lock() {
                l.take();
            }
        });
        self.as_mut().rust_mut().admin_leitung = Arc::default();
    }

    pub fn zeigen(mut self: Pin<&mut Self>, ordner: &QString, pfade: &QStringList) {
        let ziel = pfad_von(ordner);
        if !netz::ist_netz(&ziel) && !schublade::ist_drin(&ziel) && !ziel.is_dir() {
            self.meldung(qs(&tf!("„{}“ gibt es nicht.", ziel.display())));
            return;
        }
        let markieren: Vec<PathBuf> = pfade.iter().map(pfad_von).collect();
        if self.pfad == ziel {
            // Aus einer Suche heraus: der Ordner selbst, nicht wieder die Treffer
            let aus_suche = !self.suche.is_empty();
            if aus_suche {
                self.as_mut().set_suche(QString::default());
                self.as_mut().set_nach_rang(false);
                self.as_mut().set_abgeschnitten(false);
            }
            self.as_mut().nach_laden_auswaehlen(markieren, None);
            self.einlesen(aus_suche);
        } else {
            self.as_mut().gehe_zu(ziel, true, None);
            self.as_mut().nach_laden_auswaehlen(markieren, None);
        }
    }

    /// Stammt die Liste aus gemerkten Namen? Dann gibt es einen Treffer vielleicht nicht mehr.
    fn aus_gemerkten(&self) -> bool {
        !self.suche.is_empty() && !self.namen_stand.is_empty()
    }

    /// Sieht im Hintergrund nach, welche Treffer aus gemerkten Namen es noch gibt, sagt, welche nicht, und macht mit den
    /// übrigen weiter
    fn treffer_pruefen(self: Pin<&mut Self>, pfade: Vec<PathBuf>, dann: impl FnOnce(Pin<&mut Self>, Vec<PathBuf>) + Send + 'static) {
        let faden = self.qt_thread();
        let hier = self.generation;
        let stand = self.namen_stand.to_string();
        thread::spawn(move || {
            let mut da = Vec::new();
            let mut satz = None;
            for p in pfade {
                match namensbuch::nachsehen(&p) {
                    Nachgesehen::Da => da.push(p),
                    n => {
                        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        satz.get_or_insert(if n == Nachgesehen::Fehlt {
                            tf!("„{name}“ gibt es dort nicht mehr. Die gemerkten Namen sind von {stand}.", name, stand)
                        } else {
                            tf!("„{name}“ lässt sich gerade nicht öffnen: Das Netzlaufwerk ist nicht erreichbar.", name)
                        });
                        // Beim nächsten hieße es wieder warten
                        if n == Nachgesehen::NichtErreichbar {
                            break;
                        }
                    }
                }
            }
            let _ = faden.queue(move |mut m| {
                // Inzwischen woandershin gegangen
                if m.generation != hier {
                    return;
                }
                if let Some(s) = satz {
                    m.as_mut().meldung(qs(&s));
                }
                if !da.is_empty() {
                    dann(m, da);
                }
            });
        });
    }

    pub fn aktivieren(self: Pin<&mut Self>, zeile: i32) {
        if self.aus_gemerkten() {
            let Some(pfad) = self.zeile(zeile).map(|z| z.eintrag.pfad.clone()) else { return };
            self.treffer_pruefen(vec![pfad], move |m, da| {
                if m.zeile(zeile).is_some_and(|z| z.eintrag.pfad == da[0]) {
                    m.zeile_aktivieren(zeile);
                }
            });
        } else {
            self.zeile_aktivieren(zeile);
        }
    }

    fn zeile_aktivieren(self: Pin<&mut Self>, zeile: i32) {
        let Some(z) = self.zeile(zeile) else { return };
        let pfad = z.eintrag.pfad.clone();
        // Im Dialog wählt eine Datei (auch ein Archiv) aus, statt sich zu öffnen; Ordner betritt man weiter
        if self.waehlen != 0 && !z.eintrag.ist_ordner() {
            if z.kopf == 0 {
                self.gewaehlt(pfad_qs(&pfad));
            }
            return;
        }
        let im_archiv = !self.archiv.is_empty();
        // Ein Archiv betritt man wie einen Ordner (auch eines im Archiv); „Öffnen mit …“ führt zu Ark und Co.
        let archiv = archiv::endung_von(&z.eintrag.name).is_some() && z.weggelegt.is_none();
        if z.eintrag.ist_ordner() || (archiv && self.schublade == 0) {
            self.gehe_zu(pfad, true, None);
        } else if self.schublade != 0 {
            if z.eintrag.art == eintrag::Art::Sonstiges {
                self.gescheitert(qs(t!("Diese Datei fehlt auf dem Server von nextrans.")));
            } else {
                self.schublade_auftrag(qs("oeffnen"), QString::default(), qs(&json_liste(&[pfad])));
            }
        } else if im_archiv {
            self.archivdatei_oeffnen(pfad);
        } else {
            self.datei_oeffnen(&pfad);
        }
    }

    pub fn dateien_oeffnen(self: Pin<&mut Self>, pfade: &QStringList) {
        let dateien: Vec<PathBuf> = self.stellen_von(pfade).into_iter().map(|i| &self.alle[i].eintrag)
            .filter(|e| !e.ist_ordner()).map(|e| e.pfad.clone()).collect();
        if dateien.is_empty() {
            return;
        }
        if self.schublade != 0 {
            self.schublade_auftrag(qs("oeffnen"), QString::default(), qs(&json_liste(&dateien)));
            return;
        }
        if !self.archiv.is_empty() {
            self.bereitstellen_dann(dateien, Zweck::Ansehen, |mut m, echt| {
                for p in &echt {
                    m.as_mut().datei_oeffnen(p);
                }
            });
            return;
        }
        if self.aus_gemerkten() {
            self.treffer_pruefen(dateien, |m, da| m.zusammen_oeffnen(da));
        } else {
            self.zusammen_oeffnen(dateien);
        }
    }

    fn zusammen_oeffnen(mut self: Pin<&mut Self>, dateien: Vec<PathBuf>) {
        // Was dasselbe Programm öffnet, bekommt es auf einmal: zehn Bilder sind dann eine Bildersammlung, nicht zehn
        // Fenster (sofern das Programm mehrere nimmt)
        let u = nex_core::programme::Umgebung::system();
        let mut je_programm: Vec<(nex_core::programme::Programm, Vec<PathBuf>)> = Vec::new();
        for pfad in dateien {
            let art = qobject::nex_mime(&qs(&pfad.to_string_lossy()), false).to_string();
            let standard = nex_core::programme::fuer(mime_typ(&art), &u).into_iter().find(|(_, s)| *s).map(|(p, _)| p);
            match standard {
                Some(p) if !self.admin => match je_programm.iter_mut().find(|(q, _)| q.kennung == p.kennung) {
                    Some((_, l)) => l.push(pfad),
                    None => je_programm.push((p, vec![pfad])),
                },
                _ => self.as_mut().datei_oeffnen(&pfad),
            }
        }
        for (programm, pfade) in je_programm {
            crate::netzwerk::anmeldung_nebenbei(&pfade);
            if nex_core::programme::starten(&programm, &pfade).is_err() {
                for p in &pfade {
                    self.as_mut().datei_oeffnen(p);
                }
            }
        }
    }

    pub fn zurueck(mut self: Pin<&mut Self>) {
        // Aus einer Suche führt Zurück erst einmal in den Ordner
        if !self.suche.is_empty() {
            self.suchen(&QString::default());
            return;
        }
        let Some(ziel) = self.as_mut().rust_mut().verlauf_zurueck.pop() else { return };
        let hier = self.pfad.clone();
        self.as_mut().rust_mut().verlauf_vor.push(hier.clone());
        self.gehe_zu(ziel, false, Some(hier));
    }

    pub fn vor(mut self: Pin<&mut Self>) {
        let Some(ziel) = self.as_mut().rust_mut().verlauf_vor.pop() else { return };
        let hier = self.pfad.clone();
        self.as_mut().rust_mut().verlauf_zurueck.push(hier);
        self.gehe_zu(ziel, false, None);
    }

    pub fn hoch(self: Pin<&mut Self>) {
        if self.papierkorb {
            return;
        }
        let hier = self.pfad.clone();
        if let Some(oben) = hier.parent() {
            self.gehe_zu(oben.to_path_buf(), true, Some(hier.clone()));
        }
    }

    pub fn neu_laden(mut self: Pin<&mut Self>) {
        // Hängt das laufende Einlesen (Netzlaufwerk), beginnt F5 von vorn. Als Administrator wartet es womöglich auf
        // das Passwort; das soll nicht zweimal gefragt werden.
        if !self.admin && self.lauf.as_ref().is_some_and(|l| l.seit.elapsed() > Duration::from_secs(3)) {
            self.as_mut().rust_mut().lauf = None;
        }
        self.einlesen(false);
    }

    /// Mit dem Standardprogramm der Dateiart, wie Dolphin. Nicht über QDesktopServices: das geht unter Plasma ans
    /// Portal, und das fragt bei jeder Dateiart, die es noch nicht kennt, nach dem Programm. Nur ohne eingetragenes
    /// Programm bleibt es der Ausweg.
    fn datei_oeffnen(self: Pin<&mut Self>, pfad: &Path) {
        // Als Administrator geöffnete Ordner: die Programme laufen mit den eigenen Rechten
        if self.admin && std::fs::File::open(pfad).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
            let text = t!("Diese Datei kann nur der Administrator lesen; nexplorer öffnet sie mit deinen Rechten.");
            self.gescheitert(qs(text));
            return;
        }
        crate::netzwerk::anmeldung_nebenbei(&[pfad.to_path_buf()]);
        let art = qobject::nex_mime(&qs(&pfad.to_string_lossy()), false).to_string();
        let u = nex_core::programme::Umgebung::system();
        let standard = nex_core::programme::fuer(mime_typ(&art), &u).into_iter().find(|(_, s)| *s).map(|(p, _)| p);
        if let Some(p) = standard {
            if nex_core::programme::starten(&p, &[pfad.to_path_buf()]).is_ok() {
                return;
            }
        }
        if !qobject::nex_oeffnen(&qs(&adresse::zu_uri(pfad))) {
            self.gescheitert(qs(&tf!("Kein Programm zum Öffnen von „{}“ gefunden.", pfad.display())));
        }
    }

    /// Wechselt in einen Ordner. `verlauf`: der bisherige kommt in den Zurück-Verlauf (und Vor verfällt).
    fn gehe_zu(mut self: Pin<&mut Self>, ziel: PathBuf, verlauf: bool, markieren: Option<PathBuf>) {
        if verlauf && !self.pfad.as_os_str().is_empty() && self.pfad != ziel {
            let hier = self.pfad.clone();
            let mut r = self.as_mut().rust_mut();
            r.verlauf_zurueck.push(hier);
            r.verlauf_vor.clear();
        }
        {
            let mut r = self.as_mut().rust_mut();
            r.pfad = ziel.clone();
            r.markieren_nach_laden = markieren;
            r.auswahl_nach_laden.clear();
            r.nochmal = Nochmal::Nein;
            r.zuletzt_fertig = None;
            // Neuer Ordner, neuer Beobachter; der alte endet mit dem Drop. Der Baum beginnt zugeklappt.
            r.beobachter = None;
            r.offen.clear();
            r.baum_beobachter.clear();
            r.fotos_einzeln.clear();
        }
        self.as_mut().inhalt_abbrechen();
        if self.admin_wurzel.as_ref().is_some_and(|w| !ziel.starts_with(w)) {
            self.as_mut().admin_aus();
        }
        let vorher = !self.verlauf_zurueck.is_empty();
        let nachher = !self.verlauf_vor.is_empty();
        // Woanders hingehen beendet eine Suche und den Filter, außer er ist gesperrt
        self.as_mut().set_suche(QString::default());
        if !self.filter_fest {
            self.as_mut().set_filter(QString::default());
            self.as_mut().filter_bauen();
        }
        self.as_mut().set_abgeschnitten(false);
        self.as_mut().set_nach_rang(false);
        let im_papierkorb = ziel.as_os_str() == PAPIERKORB;
        let in_schublade = if im_papierkorb { None } else { schublade::zerlegen(&ziel) };
        // Eine Schublade ist wie ein Netzlaufwerk: nichts Lokales lesen, nicht beobachten
        let im_netz = !im_papierkorb && (in_schublade.is_some() || netz::ist_netz(&ziel));
        let nummer = in_schublade.as_ref().map_or(0, |(n, _)| *n as i32);
        if nummer != self.schublade {
            let gemerkt = in_schublade.as_ref().and_then(|(n, _)| crate::nextrans::inhalt_gemerkt(*n));
            let s = gemerkt.as_ref().and_then(|i| i.schublade.as_ref());
            self.as_mut().set_schublade_name(s.map(|s| qs(&s.anzeigename())).unwrap_or_default());
            self.as_mut().set_schublade_recht(s.map(|s| qs(s.recht.wort())).unwrap_or_default());
            self.as_mut().set_schublade(nummer);
        }
        // Ein Archiv (oder ein Ort darin) zeigt die Liste wie einen Ordner, nur zum Lesen
        let im_archiv = if im_papierkorb || in_schublade.is_some() { None } else { archivordner::zerlegen(&ziel).map(|(a, _)| a) };
        self.as_mut().set_archiv(im_archiv.as_deref().map(pfad_qs).unwrap_or_default());
        self.as_mut().set_netz(im_netz);
        self.as_mut().set_langsam(false);
        self.as_mut().netzkorb_suchen(&ziel, im_netz && in_schublade.is_none());
        self.as_mut().set_vorher(vorher);
        self.as_mut().set_nachher(nachher);
        self.as_mut().set_papierkorb(im_papierkorb);
        self.as_mut().set_ordner(pfad_qs(&ziel));
        if !im_papierkorb && !im_netz && im_archiv.is_none() && !self.nebenbei {
            let ort = ziel.clone();
            thread::spawn(move || nex_core::zuletzt::ort_merken(&ort));
        }
        // Als besucht zählt ein Ordner erst, wenn man dort bleibt; wer weiterklickt, war nur auf der Durchreise
        let besuch = self.besuch.clone();
        let nummer = besuch.fetch_add(1, Ordering::Relaxed) + 1;
        if !im_papierkorb && in_schublade.is_none() && im_archiv.is_none() && !self.nebenbei {
            let ort = ziel.clone();
            thread::spawn(move || {
                static ERSTER: std::sync::Once = std::sync::Once::new();
                ERSTER.call_once(nex_core::zuletzt::haeufige_auffrischen);
                thread::sleep(Duration::from_secs(3));
                if besuch.load(Ordering::Relaxed) == nummer {
                    nex_core::zuletzt::besuch_merken(&ort);
                }
            });
        }

        // Im Papierkorb ändert sich bei jedem Wegwerfen und Zurücklegen der Ordner mit den Infos. Im Netz meldet
        // inotify fremde Änderungen ohnehin nicht, und schon das Anmelden der Beobachtung könnte hängen.
        if !im_netz {
            // Bei einem Archiv sein Ordner: wird es ersetzt, liest die Liste es neu
            let beobachtet = match (&im_archiv, im_papierkorb) {
                (_, true) => papierkorb::heim_info_ordner().unwrap_or_default(),
                (Some(a), _) => a.parent().map_or_else(|| ziel.clone(), Path::to_path_buf),
                (None, _) => ziel.clone(),
            };
            let faden = self.qt_thread();
            let beobachter = Beobachter::starten(&beobachtet, move || {
                let _ = faden.queue(|m| m.geaendert());
            })
            .ok();
            self.as_mut().rust_mut().beobachter = beobachter;
        }
        self.einlesen(true);
    }

    // ---- Laden ----

    /// Im Ordner hat sich etwas geändert: neu einlesen, bei großen Ordnern mit Abstand zum letzten Mal
    fn geaendert(mut self: Pin<&mut Self>) {
        if self.lauf.is_some() {
            let mut r = self.as_mut().rust_mut();
            r.nochmal = r.nochmal.max(Nochmal::Bald);
            return;
        }
        let warten = self.zuletzt_fertig.map_or(Duration::ZERO, |(wann, pause)| pause.saturating_sub(wann.elapsed()));
        if warten.is_zero() {
            self.einlesen(false);
        } else if !self.geplant {
            self.as_mut().rust_mut().geplant = true;
            let faden = self.qt_thread();
            thread::spawn(move || {
                thread::sleep(warten);
                let _ = faden.queue(|mut m| {
                    m.as_mut().rust_mut().geplant = false;
                    m.geaendert();
                });
            });
        }
    }

    /// Nach dem nächsten Einlesen auswählen; `nur_bei`: siehe `auswahl_nur_bei`
    fn nach_laden_auswaehlen(self: Pin<&mut Self>, pfade: Vec<PathBuf>, nur_bei: Option<i32>) {
        let mut r = self.rust_mut();
        r.auswahl_nach_laden = pfade;
        r.auswahl_nur_bei = nur_bei;
    }

    /// Liest den aktuellen Ordner im Hintergrund. `neu`: anderer Ordner als bisher, Liste wird ersetzt. Für denselben
    /// Ordner läuft immer nur eins; ein neuer wartet nie auf den alten (der auf einem Netzlaufwerk hängen kann).
    fn einlesen(mut self: Pin<&mut Self>, neu: bool) {
        if !neu && self.lauf.is_some() {
            self.as_mut().rust_mut().nochmal = Nochmal::Sofort;
            return;
        }
        let generation = self.generation + 1;
        let ordnung = self.ordnung();
        {
            let mut r = self.as_mut().rust_mut();
            r.generation = generation;
            r.gueltig.store(generation, Ordering::Relaxed);
            r.lauf = Some(Lauf { seit: Instant::now(), ordnung });
            r.nochmal = Nochmal::Nein;
        }
        if !self.suche.is_empty() {
            self.suche_starten(generation, neu);
            return;
        }
        // Eine laufende Suche zählt nicht mehr
        self.suche_abbruch.store(true, Ordering::Relaxed);
        self.as_mut().set_sucht(false);
        if neu {
            self.as_mut().set_laedt(true);
        }
        let pfad = self.pfad.clone();
        let sortierung = self.ordnung();
        let mit_abmessungen = self.mit_abmessungen;
        let im_papierkorb = self.papierkorb;
        let im_netz = self.netz;
        let im_archiv = !self.archiv.is_empty();
        let offen = if self.baum { self.offen.clone() } else { Default::default() };
        let nummer = self.nummer;
        let faden = self.qt_thread();
        // Ist inzwischen ein anderer Ordner dran, wird das Ergebnis hier weggeworfen, nicht erst in der Oberfläche
        let gueltig = self.gueltig.clone();
        let gilt = move || gueltig.load(Ordering::Relaxed) == generation;
        // Eine Schublade: einmal ganz von nextrans holen, daraus den Ordner und die aufgeklappten darunter
        if let Some((n, weg)) = schublade::zerlegen(&pfad) {
            thread::spawn(move || {
                let gelesen = crate::nextrans::inhalt_holen(n);
                let kopf = gelesen.as_ref().ok().and_then(|i| i.schublade.clone());
                let ergebnis: Ergebnis = gelesen.and_then(|i| i.ordner_lesen(n, &weg)).map(|liste| {
                    let mut zeilen: Vec<Zeile> = liste.into_iter().map(Zeile::bilden).collect();
                    ordnen(&mut zeilen, sortierung, false);
                    if !offen.is_empty() {
                        zeilen = baum_lesen(zeilen, &offen, sortierung, false, true, false);
                    }
                    zeilen
                });
                let _ = faden.queue(move |mut m| {
                    if let Some(s) = kopf.filter(|s| s.nummer as i32 == m.schublade) {
                        m.as_mut().set_schublade_name(qs(&s.anzeigename()));
                        m.as_mut().set_schublade_recht(qs(s.recht.wort()));
                    }
                    m.uebernehmen(generation, neu, ergebnis)
                });
            });
            return;
        }
        let admin = self.admin.then(|| self.admin_leitung.clone());
        if let Some(leitung) = admin {
            let faden = self.qt_thread();
            thread::spawn(move || {
                let ergebnis: Ergebnis = (|| {
                    let mut l = leitung.lock().map_err(|_| t!("Der Helfer ist nicht mehr da.").to_string())?;
                    if l.is_none() {
                        // Wartet, bis das Passwort eingegeben oder die Abfrage abgebrochen ist
                        let v = nex_core::admin::Verbindung::als_admin();
                        *l = Some(v.map_err(|_| sprache::t(ADMIN_ABGEBROCHEN).to_string())?);
                    }
                    let liste = l.as_mut().map(|v| v.liste(&pfad)).transpose().map_err(|e| fehlertext(&e))?;
                    let mut zeilen: Vec<Zeile> = liste.unwrap_or_default().into_iter().map(Zeile::bilden).collect();
                    ordnen(&mut zeilen, sortierung, false);
                    Ok(zeilen)
                })();
                let _ = faden.queue(move |mut m| {
                    if matches!(&ergebnis, Err(f) if f == sprache::t(ADMIN_ABGEBROCHEN)) {
                        m.as_mut().admin_aus();
                    }
                    m.uebernehmen(generation, neu, ergebnis)
                });
            });
            return;
        }
        // Antwortet das Laufwerk nicht, steht das nach ein paar Sekunden da, statt dass es nur leer bleibt
        if neu || im_netz {
            let wecker = self.qt_thread();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(3));
                let _ = wecker.queue(move |mut m| {
                    // Wartet ein Archiv auf sein Passwort, liegt es nicht am Laufwerk
                    let fragt = im_archiv && crate::archivpasswort::fragt();
                    if m.generation == generation && m.fertig != generation && m.suche.is_empty() && !fragt {
                        m.as_mut().set_langsam(true);
                    }
                });
            });
        }
        thread::spawn(move || {
            if im_netz {
                crate::netzwerk::anmeldung_sichern(&pfad);
            }
            let ergebnis: Ergebnis = if im_papierkorb {
                let mut zeilen: Vec<Zeile> = papierkorb::inhalt().into_iter().filter_map(Zeile::aus_papierkorb).collect();
                ordnen(&mut zeilen, sortierung, im_papierkorb);
                Ok(zeilen)
            } else if im_archiv {
                let noch = gilt.clone();
                let lesen = || archivordner::ordner_lesen(&pfad);
                crate::archivpasswort::fragend(nummer, move || !noch(), || {}, lesen).map(|liste| {
                    let mut zeilen: Vec<Zeile> = liste.into_iter().map(Zeile::bilden).collect();
                    ordnen(&mut zeilen, sortierung, false);
                    if !offen.is_empty() {
                        zeilen = baum_lesen(zeilen, &offen, sortierung, false, im_netz, true);
                    }
                    zeilen
                })
            } else {
                match eintrag::ordner_lesen(&pfad) {
                    Ok(liste) => {
                        let bilden = if im_netz { Zeile::aus_dem_netz } else { Zeile::bilden };
                        let mut zeilen: Vec<Zeile> = liste.into_iter().take_while(|_| gilt()).map(bilden).collect();
                        if !gilt() {
                            return;
                        }
                        // Im Netz nicht: jeder Zugriff dort kann hängen, und kio-fuse kennt keine Attribute
                        if !im_netz {
                            zusaetze_lesen(&mut zeilen, mit_abmessungen);
                        }
                        ordnen(&mut zeilen, sortierung, im_papierkorb);
                        if !offen.is_empty() {
                            zeilen = baum_lesen(zeilen, &offen, sortierung, mit_abmessungen, im_netz, false);
                        }
                        Ok(zeilen)
                    }
                    Err(e) => Err(fehlertext(&e)),
                }
            };
            if gilt() {
                let _ = faden.queue(move |m| m.uebernehmen(generation, neu, ergebnis));
            }
        });
    }

    pub fn suchen(mut self: Pin<&mut Self>, text: &QString) {
        let text = QString::from(text.to_string().trim());
        if text == self.suche || self.papierkorb {
            return;
        }
        // Die alte Suche hört gleich auf, nicht erst nach dem Neuaufbau der Liste
        self.suche_abbruch.store(true, Ordering::Relaxed);
        self.as_mut().set_nach_rang(!text.is_empty() && text.to_string() != FLACH);
        self.as_mut().set_suche(text);
        self.as_mut().set_abgeschnitten(false);
        self.as_mut().rust_mut().genau = false;
        // Ein neuer Ergebnisstand ersetzt die Liste ganz, sonst wanderte die Auswahl auf fremde Treffer
        self.einlesen(true);
    }

    pub fn genau_suchen(mut self: Pin<&mut Self>) {
        if self.aus_gemerkten() {
            self.as_mut().rust_mut().genau = true;
            self.as_mut().set_namen_stand(QString::default());
            self.einlesen(true);
        }
    }

    pub fn gemerkt_suchen(mut self: Pin<&mut Self>, ort: &QString, text: &QString) {
        let ort = aus_kennung(&ort.to_string());
        if ort.is_absolute() {
            if self.pfad != ort {
                self.as_mut().gehe_zu(ort, true, None);
            }
            self.suchen(text);
        }
    }

    /// Sucht im Hintergrund: unter dem Persönlichen Ordner im Verzeichnis aller Namen, in einem Netzlaufwerk in den
    /// gemerkten Namen, wenn es welche hat, woanders live.
    fn suche_starten(mut self: Pin<&mut Self>, generation: u64, neu: bool) {
        const GRENZE: usize = 1000;
        const GRENZE_FLACH: usize = 50_000;
        self.suche_abbruch.store(true, Ordering::Relaxed);
        let abbruch = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().suche_abbruch = abbruch.clone();
        self.as_mut().set_sucht(true);
        // „Zuletzt verwendet“ aus der Seitenleiste: keine Suche, sondern die Liste, neueste zuerst, egal wo
        let zuletzt = match self.suche.to_string().as_str() {
            ZULETZT_DATEIEN => Some(false),
            ZULETZT_ORTE => Some(true),
            _ => None,
        };
        let flach = self.suche.to_string() == FLACH;
        let anfrage = match zuletzt {
            Some(_) => None,
            None if flach => None,
            None => match suche::Anfrage::neu(&self.suche.to_string()) {
                Some(a) => Some(a),
                None => {
                    // Es kommt kein Ergebnis mehr, auch nicht vom Einlesen davor: die Liste wieder freigeben
                    self.as_mut().rust_mut().lauf = None;
                    self.set_laedt(false);
                    return;
                }
            },
        };
        let unter = self.pfad.clone();
        let heim = pfad_von(&self.heim);
        let im_netz = self.netz;
        let im_archiv = !self.archiv.is_empty();
        let versteckte = self.versteckte;
        // Hat jemand eine Spalte gewählt, bleibt es dabei, auch wenn die Suche neu läuft
        let sortierung = (!self.nach_rang).then(|| self.ordnung());
        let mit_abmessungen = self.mit_abmessungen;
        let genau = self.genau;
        let faden = self.qt_thread();
        thread::spawn(move || {
            // Im Archiv: in seiner Liste (außer die Anfrage nennt andere Orte)
            let in_schublade = schublade::zerlegen(&unter).filter(|_| anfrage.as_ref().is_some_and(|a| a.orte.is_empty()));
            let im_archiv = (im_archiv || in_schublade.is_some()) && anfrage.as_ref().is_some_and(|a| a.orte.is_empty());
            let gefunden: Vec<Eintrag> = match (&anfrage, &in_schublade) {
                (Some(a), Some((n, weg))) => crate::nextrans::inhalt_gemerkt(*n)
                    .and_then(|i| i.suchen(*n, weg, a, versteckte, GRENZE).ok())
                    .unwrap_or_default(),
                (Some(a), None) if im_archiv => archivordner::suchen(&unter, a, versteckte, GRENZE).unwrap_or_default(),
                _ => Vec::new(),
            };
            let ort = anfrage.as_ref().filter(|_| !im_archiv).and_then(|a| match a.orte.as_slice() {
                [] => Some(&unter),
                [ort] => Some(ort),
                _ => None,
            });
            let namen = namensbuch::Ablage::meine();
            // Genau suchen geht nur, wenn das Laufwerk da ist; „0 Treffer“ hieße sonst: gibt es nicht
            let nicht_da = genau
                && ort.is_some_and(|o| namen.as_ref().is_some_and(|n| n.fuer(o).is_some()) && !laufwerk_da(o));
            let gemerkt = match (&anfrage, ort, &namen) {
                (Some(a), Some(o), Some(n)) if !genau || nicht_da => n.suchen(a, o, versteckte, GRENZE, &abbruch),
                _ => None,
            };
            let (gemerkt, stand) = match gemerkt {
                Some(f) => {
                    nex_core::speicher::aufraeumen();
                    (Some(f.treffer), namensbuch::stand_text(f.erstellt))
                }
                None => (None, String::new()),
            };
            let mut mehr = false;
            let treffer: Vec<(PathBuf, Option<String>)> = match (&anfrage, zuletzt) {
                _ if im_archiv || gemerkt.is_some() => Vec::new(),
                _ if flach => {
                    let (dateien, m) = suche::alle_dateien(&unter, versteckte, GRENZE_FLACH, &abbruch);
                    mehr = m;
                    dateien.into_iter().map(|p| (p, None)).collect()
                }
                (_, Some(true)) => nex_core::zuletzt::orte().into_iter().map(|p| (p, None)).collect(),
                (_, Some(false)) => nex_core::zuletzt::dateien().into_iter().map(|p| (p, None)).collect(),
                // An den Orten der Anfrage (`in:`) oder im geöffneten Ordner; im Netz immer live (und ohne Inhalt)
                (Some(anfrage), None) => {
                    suche::ueberall_suchen(anfrage, &unter, &heim, |o| (im_netz && o == unter) || netz::ist_netz(o), versteckte, GRENZE, &abbruch)
                        .into_iter()
                        .map(|t| (t.pfad, t.ausschnitt))
                        .collect()
                }
                (None, None) => Vec::new(),
            };
            if abbruch.load(Ordering::Relaxed) {
                return;
            }
            let aus_namen = gemerkt.is_some();
            let gemerkt = gemerkt.unwrap_or_default();
            let abgeschnitten = if flach { mehr } else { treffer.len().max(gefunden.len()).max(gemerkt.len()) >= GRENZE };
            let mut zeilen: Vec<Zeile> = treffer
                .into_iter()
                .filter_map(|(p, fund)| {
                    // Eine überholte Liste nicht zu Ende lesen
                    if abbruch.load(Ordering::Relaxed) {
                        return None;
                    }
                    let mut z = Zeile::bilden(Eintrag::lesen(&p).ok()?);
                    z.fundstelle = fund.unwrap_or_default();
                    Some(z)
                })
                .chain(gefunden.into_iter().map(Zeile::bilden))
                .chain(gemerkt.into_iter().map(Zeile::nur_nach_dem_namen))
                .collect();
            if abbruch.load(Ordering::Relaxed) {
                return;
            }
            if !im_netz && !im_archiv && !aus_namen {
                zusaetze_lesen(&mut zeilen, mit_abmessungen);
            }
            if let Some(s) = sortierung {
                ordnen(&mut zeilen, s, true);
            }
            let _ = faden.queue(move |mut m| {
                if m.generation == generation {
                    m.as_mut().set_sucht(false);
                    m.as_mut().set_abgeschnitten(abgeschnitten);
                    m.as_mut().set_namen_stand(qs(&stand));
                    if nicht_da {
                        m.as_mut().rust_mut().genau = false;
                        m.as_mut().meldung(qs(t!("Das Netzlaufwerk ist gerade nicht erreichbar.")));
                    }
                }
                m.uebernehmen(generation, neu, Ok(zeilen));
            });
        });
    }

    fn uebernehmen(mut self: Pin<&mut Self>, generation: u64, neu: bool, ergebnis: Ergebnis) {
        if generation != self.generation {
            return;
        }
        self.as_mut().rust_mut().fertig = generation;
        let lauf = self.as_mut().rust_mut().lauf.take();
        self.as_mut().set_laedt(false);
        self.as_mut().set_langsam(false);
        let (alle, fehler) = match ergebnis {
            Ok(alle) => (alle, String::new()),
            Err(f) => (Vec::new(), f),
        };
        let kein_zugriff = fehler == sprache::t(FEHLER_RECHTE) && !self.admin && !self.netz;
        self.as_mut().set_kein_zugriff(kein_zugriff);
        self.as_mut().set_fehler(qs(&fehler));
        let mut alle = alle;
        self.inhalt_eintragen(&mut alle);
        // Auch, wenn jemand während des Lesens anders sortiert hat
        let s = self.ordnung();
        if self.inhalt_sortiert() || (!self.nach_rang && lauf.as_ref().is_some_and(|l| l.ordnung != s)) {
            let nach_ort = self.papierkorb || !self.suche.is_empty();
            ordnen(&mut alle, s, nach_ort);
        }
        if self.alle.len().max(alle.len()) >= VIELE {
            nex_core::speicher::aufraeumen();
        }
        self.as_mut().zeilen_setzen(alle, neu);
        self.as_mut().git_fragen(generation);
        if let Some(p) = self.as_mut().rust_mut().markieren_nach_laden.take() {
            let p = self.gezeigt(&p);
            self.as_mut().markieren(pfad_qs(&p));
        }
        // Kommt gleich noch ein Einlesen, dann danach: Dieses hat vielleicht begonnen, bevor die Dateien da waren
        if !self.auswahl_nach_laden.is_empty() && self.nochmal != Nochmal::Sofort {
            let pfade = std::mem::take(&mut self.as_mut().rust_mut().auswahl_nach_laden);
            let gewollt = self.auswahl_nur_bei.is_none_or(|b| b == self.beruehrt);
            let mut gesehen = std::collections::HashSet::new();
            let da: QStringList = pfade
                .iter()
                .map(|p| self.gezeigt(p))
                .filter(|p| gewollt && self.zeile_zu(p).is_some() && gesehen.insert(p.clone()))
                .map(|p| pfad_qs(&p))
                .collect();
            if !da.is_empty() {
                self.as_mut().auswahl_setzen(da);
            }
        }
        let pause = lauf.map_or(Duration::ZERO, |l| pause_nach(l.seit.elapsed()));
        self.as_mut().rust_mut().zuletzt_fertig = Some((Instant::now(), pause));
        match std::mem::replace(&mut self.as_mut().rust_mut().nochmal, Nochmal::Nein) {
            Nochmal::Nein => {}
            Nochmal::Bald => self.geaendert(),
            Nochmal::Sofort => self.einlesen(false),
        }
    }

    /// Übernimmt eine neue sortierte Liste. Beim selben Ordner nur mit den nötigen Einfügungen und Entfernungen,
    /// damit Auswahl und Bildlauf bleiben.
    fn zeilen_setzen(mut self: Pin<&mut Self>, alle: Vec<Zeile>, ganz_neu: bool) {
        let nach = self.gruppen_art();
        // Kam die Liste gruppiert, steht sie in der Reihenfolge der Gruppen: erst wieder sortieren (auch, damit eine
        // Datei in zwei Gruppen ihren ersten Platz nach der Sortierung behält)
        let neu_ordnen = (nach.is_some() || alle.iter().any(|z| z.gruppe.is_some())) && !self.baum && !self.nach_rang;
        let mut alle = echte_zeilen(alle);
        // Mit Fotos zählt die Größe aller ihrer Dateien
        let fotos = self.fotos_aktiv();
        let neue_groessen = (fotos || self.fotos_da) && fotos_bilden(&mut alle, fotos, &self.fotos_einzeln);
        let fotos_da = fotos && alle.iter().any(|z| z.foto.is_some());
        if neu_ordnen || (neue_groessen && self.spalte == Spalte::Groesse.zahl() && !self.nach_rang) {
            let nach_ort = self.papierkorb || !self.suche.is_empty();
            ordnen(&mut alle, self.ordnung(), nach_ort);
        }
        if self.gruppiert != nach.is_some() {
            self.as_mut().set_gruppiert(nach.is_some());
        }
        let (alle, sichtbar) = match nach {
            Some(nach) => self.in_gruppen(alle, nach),
            None => {
                let sichtbar = sichtbare(&alle, self.versteckte, &self.namensfilter, &self.wahlsicht);
                (alle, sichtbar)
            }
        };
        let plan = if ganz_neu {
            None
        } else {
            let alt_schluessel: Vec<_> = self.sichtbar.iter().map(|&i| self.alle[i].schluessel()).collect();
            let neu_schluessel: Vec<_> = sichtbar.iter().map(|&i| alle[i].schluessel()).collect();
            abgleich::planen(&alt_schluessel, &neu_schluessel)
        };

        match plan {
            None => {
                // SAFETY: begin und end gehören zusammen und werden beide gerufen
                unsafe { self.as_mut().begin_reset_model() };
                let mut r = self.as_mut().rust_mut();
                r.alle = alle;
                r.sichtbar = sichtbar;
                r.tafel = OnceCell::new();
                unsafe { self.as_mut().end_reset_model() };
            }
            Some(plan) => {
                let wurzel = QModelIndex::default();
                // Zusammenhängendes auf einmal, von hinten nach vorn: tausend gelöschte Dateien sind oft ein Block
                for (von, bis) in bloecke(plan.entfernen.into_iter().rev()).into_iter().rev() {
                    unsafe { self.as_mut().begin_remove_rows(&wurzel, von as i32, bis as i32) };
                    let mut r = self.as_mut().rust_mut();
                    r.sichtbar.drain(von..=bis);
                    r.tafel = OnceCell::new();
                    unsafe { self.as_mut().end_remove_rows() };
                }
                // Ab hier zeigen die Stellen in `sichtbar` auf die neue Liste. Die gebliebenen Zeilen stehen dort an
                // denselben Plätzen wie in `neu_schluessel`, also lassen sie sich der Reihe nach umsetzen.
                let neue: std::collections::HashSet<usize> = plan.einfuegen.iter().copied().collect();
                let gebliebene: Vec<usize> =
                    (0..sichtbar.len()).filter(|j| !neue.contains(j)).map(|j| sichtbar[j]).collect();
                {
                    let mut r = self.as_mut().rust_mut();
                    r.alle = alle;
                    r.sichtbar = gebliebene;
                    r.tafel = OnceCell::new();
                }
                for (von, bis) in bloecke(plan.einfuegen) {
                    unsafe { self.as_mut().begin_insert_rows(&wurzel, von as i32, bis as i32) };
                    let mut r = self.as_mut().rust_mut();
                    r.sichtbar.splice(von..von, sichtbar[von..=bis].iter().copied());
                    r.tafel = OnceCell::new();
                    unsafe { self.as_mut().end_insert_rows() };
                }
                // Größe und Datum können sich bei allen geändert haben
                let n = self.sichtbar.len() as i32;
                if n > 0 {
                    let oben = self.index(0, 0, &wurzel);
                    let unten = self.index(n - 1, 0, &wurzel);
                    self.as_mut().data_changed(&oben, &unten, &QList::default());
                }
            }
        }
        if self.fotos_da != fotos_da {
            self.as_mut().set_fotos_da(fotos_da);
        }
        self.as_mut().zaehlen();
        self.liste_gesetzt();
    }

    // ---- RAW und JPEG als ein Foto ----

    /// Nicht im Dialog, im Papierkorb und in Schubladen, und bei Suchen nur in der flachen Ansicht, wenn sie alles
    /// zeigt: Woanders stünde womöglich nur ein Teil der Dateien in der Liste.
    fn fotos_aktiv(&self) -> bool {
        self.fotos
            && self.waehlen == 0
            && !self.papierkorb
            && self.schublade == 0
            && (self.suche.is_empty() || (!self.abgeschnitten && self.suche.to_string() == FLACH))
    }

    pub fn fotos_setzen(mut self: Pin<&mut Self>, an: bool) {
        if an == self.fotos {
            return;
        }
        self.as_mut().set_fotos(an);
        self.as_mut().rust_mut().fotos_einzeln.clear();
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, false);
    }

    /// Das Foto, zu dem eine Datei gehört, wenn es zusammengefasst dasteht
    fn foto_von(&self, pfad: &Path) -> Option<Arc<Fotodateien>> {
        if !self.fotos_da {
            return None;
        }
        self.finden(pfad)?.1.foto.clone()
    }

    /// Der Pfad, unter dem eine Datei in der Liste steht
    fn gezeigt(&self, pfad: &Path) -> PathBuf {
        self.foto_von(pfad).map_or_else(|| pfad.to_path_buf(), |f| f.dateien[0].clone())
    }

    /// Je Eintrag seine Dateien, jedes Foto einmal, auch wenn mehrere seiner Dateien genannt sind
    fn gruppen_zu(&self, pfade: &QStringList) -> Vec<Vec<PathBuf>> {
        let mut gesehen = std::collections::HashSet::new();
        pfade
            .iter()
            .map(pfad_von)
            .map(|p| self.foto_von(&p).map_or_else(|| vec![p], |f| f.dateien.clone()))
            .filter(|g| gesehen.insert(g[0].clone()))
            .collect()
    }

    pub fn mit_beidateien(&self, pfade: &QStringList) -> QStringList {
        if !self.fotos_da {
            return pfade.clone();
        }
        self.gruppen_zu(pfade).iter().flatten().map(|p| pfad_qs(p)).collect()
    }

    pub fn umfang(&self, pfade: &QStringList) -> QString {
        let gruppen = self.gruppen_zu(pfade);
        let fotos: Vec<usize> = gruppen.iter().map(Vec::len).filter(|&n| n > 1).collect();
        qs(&fotogruppe::umfang(gruppen.len(), fotos.len(), fotos.iter().sum()))
    }

    pub fn fotos_unter(&self, pfade: &QStringList) -> i32 {
        if !self.fotos_da { 0 } else { self.gruppen_zu(pfade).iter().filter(|g| g.len() > 1).count() as i32 }
    }

    pub fn einzeln_zeigen(mut self: Pin<&mut Self>, pfade: &QStringList, an: bool) {
        let mut betroffen: Vec<PathBuf> = Vec::new();
        for p in pfade.iter().map(pfad_von) {
            match self.foto_von(&p) {
                Some(f) if an && self.as_mut().rust_mut().fotos_einzeln.insert(fotostamm(&f.dateien[0])) => {
                    betroffen.extend(f.dateien.iter().cloned())
                }
                None if !an => {
                    if let Some(stamm) = self.einzeln_von(&p) {
                        self.as_mut().rust_mut().fotos_einzeln.remove(&stamm);
                        betroffen.push(p);
                    }
                }
                _ => {}
            }
        }
        if betroffen.is_empty() {
            return;
        }
        let alle = self.alle.clone();
        self.as_mut().zeilen_setzen(alle, false);
        // Danach ist ausgewählt, was es vorher war: alle Dateien, oder wieder das Foto
        let auswahl: QStringList = betroffen.iter().map(|p| pfad_qs(&self.gezeigt(p))).collect();
        self.as_mut().auswahl_setzen(auswahl);
    }

    pub fn einzeln_gezeigt(&self, pfade: &QStringList) -> bool {
        !self.fotos_einzeln.is_empty() && pfade.iter().any(|p| self.einzeln_von(&pfad_von(p)).is_some())
    }

    /// Das einzeln gezeigte Foto, zu dem eine Datei gehört („a.JPG“, auch „a.CR3.xmp“)
    fn einzeln_von(&self, pfad: &Path) -> Option<PathBuf> {
        let stamm = fotostamm(pfad);
        let darunter = fotostamm(&stamm);
        [stamm, darunter].into_iter().find(|s| self.fotos_einzeln.contains(s))
    }

    /// Umbenennen eines Fotos: Alle Dateien bekommen denselben neuen Namen, ihre Endungen bleiben
    fn foto_umbenennen(self: Pin<&mut Self>, foto: &Fotodateien, eingabe: &str) {
        let paare = dateiop::name_pruefen(fotogruppe::stamm_aus_eingabe(&foto.dateien, eingabe)).and_then(|stamm| {
            let paare = fotogruppe::mit_stamm(&foto.dateien, stamm.as_ref());
            let paare = paare.ok_or(t!("Die Dateien heißen nicht mehr gleich."))?;
            for (_, neu) in &paare {
                dateiop::name_pruefen(&neu.file_name().unwrap_or_default().to_string_lossy())?;
            }
            Ok(paare)
        });
        match paare {
            Ok(p) if p.iter().all(|(v, n)| v == n) => {}
            Ok(p) => self.auftrag(Arbeit::Fotonamen(vec![p]), false),
            Err(f) => self.gescheitert(qs(&f)),
        }
    }

    fn zaehlen(mut self: Pin<&mut Self>) {
        // Köpfe und Füller zählen nicht, eine Datei in zwei Gruppen nur einmal
        let mut gesehen = std::collections::HashSet::new();
        let echte: Vec<&Zeile> = self
            .sichtbar
            .iter()
            .map(|&i| &self.alle[i])
            .filter(|z| z.kopf == 0 && (!self.gruppiert || gesehen.insert(z.eintrag.pfad.as_os_str())))
            .collect();
        let ordner = echte.iter().filter(|z| z.eintrag.ist_ordner()).count() as i32;
        let beigelegt: usize = echte.iter().filter_map(|z| z.foto.as_ref()).map(|f| f.dateien.len() - 1).sum();
        let dateien = (echte.len() + beigelegt) as i32 - ordner;
        let verborgen = if self.waehlen == 0 {
            0
        } else {
            let mut gesehen = std::collections::HashSet::new();
            verborgene(&self.alle, self.versteckte, &self.namensfilter, &self.wahlsicht)
                .filter(|z| gesehen.insert(z.eintrag.pfad.as_os_str()))
                .count() as i32
        };
        self.as_mut().set_ordneranzahl(ordner);
        self.as_mut().set_dateianzahl(dateien);
        self.as_mut().set_verborgen(verborgen);
    }

    // ---- Ansicht ----

    pub fn sortieren_nach(mut self: Pin<&mut Self>, spalte: i32) {
        let absteigend = if spalte == self.spalte && !self.nach_rang { !self.absteigend } else { false };
        self.as_mut().set_nach_rang(false);
        let spalte = if spalte == SPALTE_SCHLAGWORTE || spalte == SPALTE_ABMESSUNGEN { spalte } else { Spalte::aus_zahl(spalte).zahl() };
        self.as_mut().set_spalte(spalte);
        self.as_mut().set_absteigend(absteigend);
        let s = self.ordnung();
        let mut alle = self.alle.clone();
        let nach_ort = self.papierkorb || !self.suche.is_empty();
        ordnen(&mut alle, s, nach_ort);
        self.zeilen_setzen(alle, true);
    }

    pub fn sortierung_setzen(mut self: Pin<&mut Self>, spalte: i32, absteigend: bool) {
        let spalte = if spalte == SPALTE_SCHLAGWORTE || spalte == SPALTE_ABMESSUNGEN { spalte } else { Spalte::aus_zahl(spalte).zahl() };
        if spalte == self.spalte && absteigend == self.absteigend && !self.nach_rang {
            return;
        }
        self.as_mut().set_nach_rang(false);
        self.as_mut().set_spalte(spalte);
        self.as_mut().set_absteigend(absteigend);
        if self.alle.is_empty() {
            return;
        }
        let s = self.ordnung();
        let mut alle = self.alle.clone();
        let nach_ort = self.papierkorb || !self.suche.is_empty();
        ordnen(&mut alle, s, nach_ort);
        self.zeilen_setzen(alle, true);
    }

    pub fn baum_setzen(mut self: Pin<&mut Self>, an: bool) {
        if an == self.baum {
            return;
        }
        self.as_mut().rust_mut().baum = an;
        if !an && !self.offen.is_empty() {
            self.as_mut().rust_mut().offen.clear();
            self.as_mut().rust_mut().baum_beobachter.clear();
            self.einlesen(false);
        }
    }

    pub fn aufklappen(mut self: Pin<&mut Self>, pfad: &QString, auf: bool) {
        if !self.baum || self.papierkorb || !self.suche.is_empty() {
            return;
        }
        let Some(pfad) = self.echte_pfade(&QStringList::from(&QList::from(&vec![pfad.clone()]))).pop() else { return };
        {
            let mut r = self.as_mut().rust_mut();
            if auf {
                if !r.offen.insert(pfad) {
                    return;
                }
            } else {
                let vorher = r.offen.len();
                r.offen.retain(|o| !o.starts_with(&pfad));
                if r.offen.len() == vorher {
                    return;
                }
            }
        }
        // Auch aufgeklappte Ordner melden, wenn sich darin etwas ändert (nicht im Netz: dort könnte das hängen)
        let neu: Vec<Beobachter> = if self.netz {
            Vec::new()
        } else {
            self.offen
                .iter()
                .filter_map(|o| {
                    let faden = self.qt_thread();
                    Beobachter::starten(o, move || {
                        let _ = faden.queue(|m| m.geaendert());
                    })
                    .ok()
                })
                .collect()
        };
        self.as_mut().rust_mut().baum_beobachter = neu;
        self.einlesen(false);
    }

    pub fn versteckte_zeigen(mut self: Pin<&mut Self>, zeigen: bool) {
        if zeigen == self.versteckte {
            return;
        }
        self.as_mut().set_versteckte(zeigen);
        // Die Anzahl der Einträge zählt versteckte nur mit, wenn sie zu sehen sind
        self.as_mut().inhalt_abbrechen();
        let mut alle = self.alle.clone();
        self.inhalt_eintragen(&mut alle);
        self.zeilen_setzen(alle, false);
    }

    // ---- Ordner in der Spalte „Größe“ ----

    fn inhalt_zaehlart(&self) -> Option<ordnerinhalt::Art> {
        match self.inhalt_art {
            0 => Some(ordnerinhalt::Art::Anzahl { versteckte: self.versteckte }),
            1 => Some(ordnerinhalt::Art::Gesamt),
            _ => None,
        }
    }

    /// Nach Größe sortiert und mit gezählten Ordnern: die Ordner stehen nach dem, was gezählt ist
    fn inhalt_sortiert(&self) -> bool {
        self.inhalt_art != 2 && self.spalte == Spalte::Groesse.zahl() && !self.nach_rang
    }

    fn inhalt_abbrechen(mut self: Pin<&mut Self>) {
        self.inhalt_abbruch.store(true, Ordering::Relaxed);
        let mut r = self.as_mut().rust_mut();
        r.inhalt_abbruch = Arc::new(AtomicBool::new(false));
        r.inhalt_laeuft.clear();
    }

    /// Trägt in die Zeilen ein, was für sie schon gezählt ist (und nimmt heraus, was nicht mehr stimmt)
    fn inhalt_eintragen(&self, zeilen: &mut [Zeile]) {
        let art = self.inhalt_zaehlart();
        for z in zeilen.iter_mut().filter(|z| z.eintrag.ist_ordner()) {
            z.inhalt = art.and_then(|art| {
                let (zeit, wert) = self.inhalt_gezaehlt.get(&(z.eintrag.pfad.clone(), art))?;
                (*zeit == z.eintrag.geaendert).then_some(*wert)
            });
        }
    }

    pub fn inhalt_einstellen(mut self: Pin<&mut Self>, art: i32) {
        if art == self.inhalt_art {
            return;
        }
        self.as_mut().set_inhalt_art(art);
        self.as_mut().inhalt_abbrechen();
        let mut alle = self.alle.clone();
        self.inhalt_eintragen(&mut alle);
        let s = self.ordnung();
        let nach_ort = self.papierkorb || !self.suche.is_empty();
        ordnen(&mut alle, s, nach_ort);
        self.as_mut().zeilen_setzen(alle, false);
        self.alle_geaendert();
    }

    /// Fragt im Hintergrund `git status`, wenn der Ordner in einem Arbeitsverzeichnis liegt (nicht im Netz, im
    /// Papierkorb oder bei Suchen über viele Orte); danach zeigen die Zeilen ihren Zustand
    fn git_fragen(mut self: Pin<&mut Self>, generation: u64) {
        let ordner = self.pfad.clone();
        let wurzel = (self.mit_git && !self.netz && !self.papierkorb && self.archiv.is_empty() && self.suche.is_empty()
            && ordner.is_absolute())
            .then(|| nex_core::git::wurzel(&ordner))
            .flatten();
        let Some(wurzel) = wurzel else {
            self.as_mut().set_git_fraglich(QString::default());
            if self.git.is_some() || !self.git_zweig.is_empty() {
                self.as_mut().rust_mut().git = None;
                self.as_mut().set_git_zweig(QString::default());
                self.as_mut().alle_geaendert();
            }
            return;
        };
        let faden = self.qt_thread();
        thread::spawn(move || {
            use nex_core::git::{self, Auskunft};
            let (stand, fraglich) = match git::fragen(&wurzel, git::vertraut_datei().as_deref()) {
                Auskunft::Stand(s) => (Some(s), Vec::new()),
                Auskunft::Fraglich(f) => (None, f),
                Auskunft::Nichts => (None, Vec::new()),
            };
            let _ = faden.queue(move |mut m| {
                if m.generation != generation {
                    return;
                }
                m.as_mut().set_git_gruende(qs(&fraglich.join(", ")));
                m.as_mut().set_git_fraglich(if fraglich.is_empty() { QString::default() } else { pfad_qs(&wurzel) });
                if m.git == stand {
                    return;
                }
                let name = |s: &git::Stand| match s.zweig.as_str() {
                    "" => t!("(losgelöst)").to_string(),
                    zweig => zweig.to_string(),
                };
                let zweig = stand.as_ref().map(name);
                m.as_mut().set_git_zweig(qs(&zweig.unwrap_or_default()));
                m.as_mut().rust_mut().git = stand;
                m.as_mut().alle_geaendert();
            });
        });
    }

    /// Vertraut dem fraglichen Arbeitsverzeichnis mit seinen jetzigen Einstellungen und fragt nach dem Stand. Leer,
    /// wenn es ging, sonst der Fehler.
    pub fn git_vertrauen(mut self: Pin<&mut Self>, wurzel: &QString) -> QString {
        let Some(datei) = nex_core::git::vertraut_datei() else {
            return qs(t!("Es gibt keinen Ort für Einstellungen."));
        };
        if let Err(e) = nex_core::git::vertrauen(Path::new(&wurzel.to_string()), &datei) {
            return qs(&dateiop::fehlertext(&e));
        }
        let generation = self.generation;
        self.as_mut().git_fragen(generation);
        QString::default()
    }

    fn alle_geaendert(mut self: Pin<&mut Self>) {
        let n = self.sichtbar.len() as i32;
        if n > 0 {
            let wurzel = QModelIndex::default();
            let oben = self.index(0, 0, &wurzel);
            let unten = self.index(n - 1, 0, &wurzel);
            self.as_mut().data_changed(&oben, &unten, &QList::default());
        }
    }

    pub fn inhalt_anfragen(mut self: Pin<&mut Self>, von: i32, bis: i32) {
        let Some(art) = self.inhalt_zaehlart() else { return };
        if self.papierkorb || self.admin || !self.archiv.is_empty() {
            return;
        }
        let von = von.max(0) as usize;
        let bis = (bis.max(0) as usize).min(self.sichtbar.len().saturating_sub(1));
        let mut auftrag: Vec<(PathBuf, Option<std::time::SystemTime>)> = Vec::new();
        for j in von..=bis {
            let Some(&i) = self.sichtbar.get(j) else { break };
            let z = &self.alle[i];
            if z.eintrag.ist_ordner() && z.inhalt.is_none() && !self.inhalt_laeuft.contains(&z.eintrag.pfad) {
                auftrag.push((z.eintrag.pfad.clone(), z.eintrag.geaendert));
            }
        }
        if auftrag.is_empty() {
            return;
        }
        // Im Netz nicht hineinschauen: jeder Zugriff dort kann hängen
        if self.netz {
            let mut r = self.as_mut().rust_mut();
            for (pfad, zeit) in auftrag {
                r.inhalt_gezaehlt.insert((pfad, art), (zeit, None));
            }
            let mut alle = self.alle.clone();
            self.inhalt_eintragen(&mut alle);
            self.as_mut().rust_mut().alle = alle;
            self.alle_geaendert();
            return;
        }
        {
            let mut r = self.as_mut().rust_mut();
            for (pfad, _) in &auftrag {
                r.inhalt_laeuft.insert(pfad.clone());
            }
        }
        let abbruch = self.inhalt_abbruch.clone();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let orte = eigenschaften::einhaengungen(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
            let mut fertig = Vec::new();
            let mut zuletzt = std::time::Instant::now();
            let n = auftrag.len();
            for (k, (pfad, zeit)) in auftrag.into_iter().enumerate() {
                if abbruch.load(Ordering::Relaxed) {
                    return;
                }
                let wert = ordnerinhalt::zaehlen(&pfad, art, &orte, &abbruch);
                if abbruch.load(Ordering::Relaxed) {
                    return;
                }
                fertig.push((pfad, zeit, wert));
                // Gesammelt zurück, damit die Liste nicht bei jedem Ordner neu zeichnet
                if k + 1 == n || zuletzt.elapsed() >= std::time::Duration::from_millis(150) {
                    let stapel = std::mem::take(&mut fertig);
                    let abbruch = abbruch.clone();
                    let letzter = k + 1 == n;
                    let _ = faden.queue(move |m| m.inhalt_gezaehlt_melden(&abbruch, art, stapel, letzter));
                    zuletzt = std::time::Instant::now();
                }
            }
        });
    }

    fn inhalt_gezaehlt_melden(
        mut self: Pin<&mut Self>,
        abbruch: &Arc<AtomicBool>,
        art: ordnerinhalt::Art,
        stapel: Vec<(PathBuf, Option<std::time::SystemTime>, Option<u64>)>,
        letzter: bool,
    ) {
        if !Arc::ptr_eq(abbruch, &self.inhalt_abbruch) || self.inhalt_zaehlart() != Some(art) {
            return;
        }
        let mut geaendert: Vec<usize> = Vec::new();
        for (pfad, zeit, wert) in stapel {
            let stellen: Vec<usize> = self.tafel().stellen(&self.alle, &pfad).iter().map(|&i| i as usize).collect();
            // Die Stellen bleiben dabei gleich, die Tafel gilt weiter
            let mut r = self.as_mut().rust_mut();
            r.inhalt_laeuft.remove(&pfad);
            for i in stellen {
                if r.alle[i].eintrag.geaendert == zeit {
                    r.alle[i].inhalt = Some(wert);
                    geaendert.push(i);
                }
            }
            r.inhalt_gezaehlt.insert((pfad, art), (zeit, wert));
        }
        if letzter && self.inhalt_sortiert() {
            let mut alle = self.alle.clone();
            let s = self.ordnung();
            let nach_ort = self.papierkorb || !self.suche.is_empty();
            ordnen(&mut alle, s, nach_ort);
            self.as_mut().zeilen_setzen(alle, false);
            self.alle_geaendert();
            return;
        }
        let wurzel = QModelIndex::default();
        for i in geaendert {
            let j = self.tafel().zeilen[i];
            if j != Tafel::KEINE {
                let stelle = self.index(j as i32, 0, &wurzel);
                self.as_mut().data_changed(&stelle, &stelle, &QList::default());
            }
        }
    }

    pub fn filtern(mut self: Pin<&mut Self>, text: &QString) {
        if *text == self.filter {
            return;
        }
        self.as_mut().set_filter(text.clone());
        self.as_mut().filter_bauen();
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, false);
    }

    pub fn wahl_einstellen(mut self: Pin<&mut Self>, art: i32, typfilter: &QString) {
        let text = typfilter.to_string();
        let typ = if text.trim().is_empty() { None } else { serde_json::from_str(&text).ok() };
        self.as_mut().set_waehlen(art);
        self.as_mut().rust_mut().wahlsicht = Wahlsicht { nur_ordner: art == 2, typ };
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, false);
    }

    pub fn filter_einstellen(mut self: Pin<&mut Self>, art: i32, gross: bool) {
        if art == self.filter_art && gross == self.filter_gross {
            return;
        }
        self.as_mut().set_filter_art(art);
        self.as_mut().set_filter_gross(gross);
        self.as_mut().filter_bauen();
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, false);
    }

    /// Macht aus Text, Art und Groß/Klein den Filter; ein ungültiger Ausdruck filtert nichts und sagt, warum
    fn filter_bauen(mut self: Pin<&mut Self>) {
        use nex_core::namensfilter::{Art, Namensfilter};
        let (filter, fehler) =
            match Namensfilter::neu(&self.filter.to_string(), Art::von(self.filter_art), self.filter_gross) {
                Ok(f) => (f, String::new()),
                Err(f) => (Namensfilter::Alles, f),
            };
        self.as_mut().rust_mut().namensfilter = filter;
        self.as_mut().set_filter_fehler(QString::from(&fehler));
    }

    pub fn ordner_zuerst_setzen(mut self: Pin<&mut Self>, zuerst: bool) {
        if zuerst == self.ordner_zuerst {
            return;
        }
        self.as_mut().set_ordner_zuerst(zuerst);
        let s = self.ordnung();
        let mut alle = self.alle.clone();
        let nach_ort = self.papierkorb || !self.suche.is_empty();
        ordnen(&mut alle, s, nach_ort);
        self.zeilen_setzen(alle, true);
    }

    fn sortierung(&self) -> Sortierung {
        Sortierung { spalte: Spalte::aus_zahl(self.spalte), absteigend: self.absteigend, gemischt: !self.ordner_zuerst }
    }

    /// Sortierung samt der Nummer der Spalte (für die Spalten, die nur die Oberfläche kennt)
    fn ordnung(&self) -> (Sortierung, i32) {
        (self.sortierung(), self.spalte)
    }

    pub fn abmessungen_lesen(mut self: Pin<&mut Self>, an: bool) {
        if an == self.mit_abmessungen {
            return;
        }
        self.as_mut().set_mit_abmessungen(an);
        if an && !self.netz {
            self.einlesen(false);
        }
    }

    fn zeile(&self, zeile: i32) -> Option<&Zeile> {
        let i = *self.sichtbar.get(usize::try_from(zeile).ok()?)?;
        self.alle.get(i)
    }

    fn tafel(&self) -> &Tafel {
        self.tafel.get_or_init(|| Tafel::neu(&self.alle, &self.sichtbar))
    }

    /// Die Stellen dieser Pfade in `alle`, in der Reihenfolge der Liste, jede Datei einmal; Fremde fehlen
    fn stellen_von(&self, pfade: &QStringList) -> Vec<usize> {
        let mut stellen: Vec<usize> =
            pfade.iter().filter_map(|p| self.finden(&pfad_von(p))).map(|(i, _)| i).collect();
        stellen.sort_unstable();
        stellen.dedup();
        stellen
    }

    fn finden(&self, pfad: &Path) -> Option<(usize, &Zeile)> {
        let i = *self.tafel().stellen(&self.alle, pfad).first()? as usize;
        Some((i, &self.alle[i]))
    }

    fn zeile_zu(&self, pfad: &Path) -> Option<u32> {
        let tafel = self.tafel();
        tafel.stellen(&self.alle, pfad).iter().map(|&i| tafel.zeilen[i as usize]).min().filter(|&j| j != Tafel::KEINE)
    }

    pub fn zeile_von(&self, pfad: &QString) -> i32 {
        self.zeile_zu(&pfad_von(pfad)).map_or(-1, |z| z as i32)
    }

    pub fn fehlende(&self, pfade: &QStringList) -> QStringList {
        let mut weg = QStringList::default();
        for p in pfade.iter().filter(|p| self.zeile_zu(&pfad_von(p)).is_none()) {
            weg.append(p.clone());
        }
        weg
    }

    pub fn getippt(&self, text: &QString, ab: i32) -> i32 {
        let namen: Vec<Option<&str>> = self
            .sichtbar
            .iter()
            .map(|&i| &self.alle[i])
            .map(|z| (z.kopf == 0).then_some(z.eintrag.name.as_str()))
            .collect();
        tippstelle(&namen, &text.to_string(), usize::try_from(ab).ok()).map_or(-1, |z| z as i32)
    }

    pub fn vorschau_daten(&self, zeile: i32) -> QStringList {
        let Some(z) = self.zeile(zeile) else { return QStringList::default() };
        let e = &z.eintrag;
        let geaendert = e.geaendert.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_millis());
        let mut liste = QStringList::default();
        for teil in [
            kennung(&e.pfad),
            adresse::zu_uri(&e.pfad),
            e.name.clone(),
            z.mime.clone(),
            z.symbol.clone(),
            z.ersatz.clone(),
            z.typname.clone(),
            if e.ist_ordner() { "1".into() } else { "0".into() },
            e.groesse.to_string(),
            geaendert.to_string(),
            z.foto.as_ref().map_or(String::new(), |f| f.zeichen.clone()),
            z.foto.as_ref().map_or(1, |f| f.dateien.len()).to_string(),
        ] {
            liste.append(QString::from(teil.as_str()));
        }
        liste
    }

    pub fn eintrag_daten(&self, zeile: i32) -> QString {
        let Some(z) = self.zeile(zeile) else { return QString::default() };
        let e = &z.eintrag;
        let ms = |t: Option<std::time::SystemTime>| {
            t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64)
        };
        // Bei einem Foto aus mehreren Dateien: jede mit ihrer Größe
        let dateien: Vec<_> = z.foto.iter().flat_map(|f| f.dateien.iter().zip(f.namen()).map(|(p, name)| {
            let groesse = if *p == e.pfad { f.eigene } else { self.finden(p).map_or(0, |(_, z)| z.eintrag.groesse) };
            serde_json::json!({ "pfad": kennung(p), "name": name, "groesse": groesse as f64 })
        })).collect();
        let wert = serde_json::json!({
            "dateien": dateien, "fotozeichen": z.foto.as_ref().map_or("", |f| f.zeichen.as_str()),
            "pfad": kennung(&e.pfad), "uri": adresse::zu_uri(&e.pfad), "mime": z.mime, "name": e.name,
            "istOrdner": e.ist_ordner(), "symbol": z.symbol,
            "ersatz": z.ersatz, "typname": z.typname, "groesse": e.groesse as f64, "geaendert": ms(e.geaendert),
            "erstellt": ms(e.erstellt), "zugriff": ms(e.zugriff), "schlagworte": z.schlagworte.join(","),
            "fundstelle": z.fundstelle,
        });
        qs(&wert.to_string())
    }

    pub fn pfade_zwischen(&self, von: i32, bis: i32) -> QStringList {
        let (a, b) = (von.min(bis).max(0) as usize, von.max(bis).max(0) as usize);
        let mut gesehen = std::collections::HashSet::new();
        self.sichtbar
            .iter()
            .skip(a)
            .take(b + 1 - a)
            .map(|&i| &self.alle[i])
            .filter(|z| z.kopf == 0 && gesehen.insert(&z.eintrag.pfad))
            .map(|z| pfad_qs(&z.eintrag.pfad))
            .collect()
    }

    /// Die sichtbaren Einträge, die `passt` nimmt; gruppiert steht mancher zweimal da und kommt doch nur einmal
    fn sichtbare_pfade(&self, passt: impl Fn(&Zeile) -> bool) -> QStringList {
        let mut gesehen = std::collections::HashSet::new();
        self.sichtbar
            .iter()
            .map(|&i| &self.alle[i])
            .filter(|z| z.kopf == 0 && passt(z) && gesehen.insert(&z.eintrag.pfad))
            .map(|z| pfad_qs(&z.eintrag.pfad))
            .collect()
    }

    pub fn muster_treffer(&self, muster: &QString) -> QStringList {
        let muster = nex_core::namensfilter::Muster::neu(&muster.to_string()).unwrap_or_default();
        self.sichtbare_pfade(|z| muster.passt(&z.eintrag.name))
    }

    pub fn muster_fehler(&self, muster: &QString) -> QString {
        qs(&nex_core::namensfilter::Muster::neu(&muster.to_string()).err().unwrap_or_default())
    }

    pub fn gleiche_art(&self, pfade: &QStringList) -> QStringList {
        let arten: std::collections::HashSet<&str> =
            self.stellen_von(pfade).into_iter().map(|i| self.alle[i].mime.as_str()).collect();
        self.sichtbare_pfade(|z| arten.contains(z.mime.as_str()))
    }

    pub fn ist_kopf(&self, zeile: i32) -> bool {
        self.zeile(zeile).is_some_and(|z| z.kopf != 0)
    }

    // ---- Gruppen ----

    /// Wonach gerade gruppiert wird; nicht im Baum und nicht, solange Treffer nach Güte stehen
    fn gruppen_art(&self) -> Option<gruppen::Nach> {
        let k = self.gruppe_nach.to_string();
        if self.baum || k.is_empty() {
            return None;
        }
        if k != "sortierung" {
            return gruppen::Nach::von(&k);
        }
        if self.nach_rang {
            return None;
        }
        Some(match self.spalte {
            0 => gruppen::Nach::Name,
            1 => gruppen::Nach::Groesse,
            2 => gruppen::Nach::Geaendert,
            3 => gruppen::Nach::Art,
            4 => gruppen::Nach::Erstellt,
            5 => gruppen::Nach::Zugriff,
            SPALTE_SCHLAGWORTE => gruppen::Nach::Schlagworte,
            _ => gruppen::Nach::Wert,
        })
    }

    fn gruppen_von(&self, z: &Zeile, nach: gruppen::Nach, heute: gruppen::Tag) -> Vec<gruppen::Gruppe> {
        let e = &z.eintrag;
        let wert = match self.spalte {
            6 if e.modus != 0 => eigenschaften::rechte_text(e.modus),
            7 => eigenschaften::benutzer(e.uid),
            8 => eigenschaften::gruppe(e.gid),
            9 => e.ziel.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            SPALTE_ABMESSUNGEN => z.abmessungen.map(|(b, h)| format!("{b} × {h}")).unwrap_or_default(),
            _ => String::new(),
        };
        let angaben = gruppen::Angaben {
            name: &e.name,
            ordner: e.ist_ordner(),
            mime: &z.mime,
            groesse: e.groesse,
            zeit: match nach {
                gruppen::Nach::Erstellt => e.erstellt,
                gruppen::Nach::Zugriff => e.zugriff,
                _ => e.geaendert,
            },
            bewertung: z.bewertung,
            schlagworte: &z.schlagworte,
            kommentar: &z.kommentar,
            wert: &wert,
        };
        gruppen::gruppen(nach, &angaben, heute)
    }

    /// Ordnet die (sortierten) Zeilen in Gruppen: je Gruppe ein Kopf, darunter ihre Einträge in der bisherigen
    /// Reihenfolge. Im Raster füllen Füller die Reihe des Kopfs und die letzte Reihe der Gruppe auf, damit jede
    /// Gruppe in einer neuen Reihe beginnt. Gibt die Zeilen und die sichtbaren Stellen zurück.
    fn in_gruppen(&self, alle: Vec<Zeile>, nach: gruppen::Nach) -> (Vec<Zeile>, Vec<usize>) {
        let heute = gruppen::tag(std::time::SystemTime::now());
        let zu_sehen: std::collections::HashSet<usize> =
            sichtbare(&alle, self.versteckte, &self.namensfilter, &self.wahlsicht).into_iter().collect();
        let mut paare: Vec<(gruppen::Gruppe, usize)> = Vec::new();
        for (i, z) in alle.iter().enumerate() {
            for g in self.gruppen_von(z, nach, heute) {
                paare.push((g, i));
            }
        }
        // Wie sortiert gruppiert, folgen die Gruppen der Richtung: absteigend nach Name Z vor A, aufsteigend nach
        // Datum das Älteste zuerst (die Gruppen selbst stehen das Neueste zuerst)
        let datum = matches!(nach, gruppen::Nach::Geaendert | gruppen::Nach::Erstellt | gruppen::Nach::Zugriff);
        let umkehren = self.gruppe_nach.to_string() == "sortierung" && (self.absteigend != datum);
        // Stabil: in einer Gruppe bleibt die Sortierung
        paare.sort_by(|a, b| {
            let r = a.0.vergleichen(&b.0);
            if umkehren { r.reverse() } else { r }
        });
        let spalten = self.raster_spalten;
        let mut aus: Vec<Zeile> = Vec::with_capacity(paare.len() + 16);
        let mut sichtbar: Vec<usize> = Vec::with_capacity(paare.len() + 16);
        let mut i = 0;
        while i < paare.len() {
            let g = paare[i].0.clone();
            let mut j = i;
            while j < paare.len() && paare[j].0 == g {
                j += 1;
            }
            let glieder: Vec<usize> = paare[i..j].iter().map(|p| p.1).collect();
            i = j;
            let anzahl = glieder.iter().filter(|k| zu_sehen.contains(k)).count();
            let zu = self.gruppen_zu.contains(&g.name);
            if anzahl > 0 {
                sichtbar.push(aus.len());
                aus.push(Zeile::kopf(&g, 1, anzahl as u32, zu));
                for k in 1..spalten {
                    sichtbar.push(aus.len());
                    aus.push(Zeile::kopf(&g, 2, k as u32, zu));
                }
            }
            // Die Stelle in der Gruppe (für die abwechselnd eingefärbten Zeilen, die je Gruppe neu beginnen)
            let mut stelle = 0;
            for k in glieder {
                let mut z = alle[k].clone();
                z.gruppe = Some(g.clone());
                if !zu && zu_sehen.contains(&k) {
                    z.gruppenzahl = stelle;
                    stelle += 1;
                    sichtbar.push(aus.len());
                }
                aus.push(z);
            }
            if anzahl > 0 && !zu && spalten > 1 && anzahl % spalten != 0 {
                for k in 0..spalten - anzahl % spalten {
                    sichtbar.push(aus.len());
                    aus.push(Zeile::kopf(&g, 2, (spalten + k) as u32, zu));
                }
            }
        }
        (aus, sichtbar)
    }

    pub fn gruppieren(mut self: Pin<&mut Self>, nach: &QString) {
        if *nach == self.gruppe_nach {
            return;
        }
        self.as_mut().set_gruppe_nach(nach.clone());
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, true);
    }

    pub fn raster_setzen(mut self: Pin<&mut Self>, spalten: i32) {
        let spalten = spalten.max(0) as usize;
        if spalten == self.raster_spalten {
            return;
        }
        self.as_mut().rust_mut().raster_spalten = spalten;
        if self.gruppiert {
            let alle = self.alle.clone();
            self.zeilen_setzen(alle, true);
        }
    }

    pub fn gruppe_umschalten(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        {
            let mut r = self.as_mut().rust_mut();
            if !r.gruppen_zu.remove(&name) {
                r.gruppen_zu.insert(name);
            }
        }
        let alle = self.alle.clone();
        self.zeilen_setzen(alle, false);
    }

    pub fn groesse_von(&self, pfade: &QStringList) -> f64 {
        // In der Zeile eines Fotos stehen seine anderen Dateien schon mit
        let stellen = self.stellen_von(pfade);
        let schon_dabei = |z: &Zeile| {
            let foto = z.foto.as_ref().filter(|_| z.beigelegt).and_then(|f| self.finden(&f.dateien[0]));
            foto.is_some_and(|(i, _)| stellen.binary_search(&i).is_ok())
        };
        stellen.iter().map(|&i| &self.alle[i]).filter(|z| !schon_dabei(z)).map(|z| z.eintrag.groesse as f64).sum()
    }

    // ---- Nach außen ----

    /// file://-Adressen zu den Pfaden aus QML
    fn uris(&self, pfade: &QStringList) -> QStringList {
        pfade.iter().map(|p| qs(&adresse::zu_uri(&pfad_von(p)))).collect()
    }

    pub fn kopieren(self: Pin<&mut Self>, pfade: &QStringList) {
        if pfade.is_empty() {
            return;
        }
        if self.schublade != 0 {
            self.meldung(qs(sprache::t(AUS_SCHUBLADE)));
            return;
        }
        if !self.archiv.is_empty() {
            // Aus dem Archiv: erst herausholen (mit Fortschritt), dann liegen die Dateien in der Zwischenablage
            let quellen = self.echte_pfade(pfade);
            self.auftrag(Arbeit::Herausholen { quellen, ziel: None }, false);
            return;
        }
        qobject::nex_kopieren(&self.uris(pfade), false);
    }

    pub fn ausschneiden(mut self: Pin<&mut Self>, pfade: &QStringList) {
        if pfade.is_empty() {
            return;
        }
        if self.schublade != 0 {
            self.meldung(qs(sprache::t(AUS_SCHUBLADE)));
            return;
        }
        if !self.archiv.is_empty() {
            self.as_mut().meldung(qs(t!("Aus einem Archiv lässt sich nur kopieren; es bleibt, wie es ist.")));
            self.kopieren(pfade);
            return;
        }
        qobject::nex_kopieren(&self.uris(pfade), true);
    }

    /// „Zuletzt verwendet“: Dateien von überall, der Ordner dahinter ist nicht zu sehen
    fn ist_zuletzt(&self) -> bool {
        matches!(self.suche.to_string().as_str(), ZULETZT_DATEIEN | ZULETZT_ORTE)
    }

    pub fn einfuegen(mut self: Pin<&mut Self>) {
        if self.as_mut().nur_lesen() {
            return;
        }
        if self.ist_zuletzt() {
            let text = t!("„Zuletzt verwendet“ ist eine Liste und kein Ordner. Öffne erst den Ordner, in den es soll.");
            self.meldung(qs(text));
            return;
        }
        let inhalt = qobject::nex_einfuegen();
        // Eine Webadresse ist keine Datei, sondern Text
        let dateien = inhalt.iter().skip(1).any(|u| !ist_webadresse(&u.to_string()));
        if !dateien {
            self.ablage_als_datei();
            return;
        }
        let mut teile = inhalt.iter().map(|t| t.to_string());
        let Some(art) = teile.next() else { return };
        let uris: QStringList = teile.map(|t| qs(&t)).collect();
        let ziel = pfad_qs(&self.pfad);
        // In eine Schublade: hochladen (Ausgeschnittenes bleibt, wo es ist)
        if self.schublade != 0 {
            self.hochladen(&uris, &ziel);
            return;
        }
        let verschieben = art == "cut";
        self.uebertragen(&uris, &ziel, verschieben, verschieben);
    }

    pub fn rechte_setzen(mut self: Pin<&mut Self>, pfade: &QStringList, wunsch: &QString) {
        if self.as_mut().nur_lesen() {
            return;
        }
        use nex_core::rechte::{Wunsch, Zugriff};
        let Ok(w) = serde_json::from_str::<serde_json::Value>(&wunsch.to_string()) else { return };
        let zugriff = |s: &str| match w[s].as_str() {
            Some("keiner") => Some(Zugriff::Keiner),
            Some("lesen") => Some(Zugriff::Lesen),
            Some("schreiben") => Some(Zugriff::Schreiben),
            _ => None,
        };
        let wunsch = Wunsch {
            besitzer: zugriff("besitzer"),
            gruppe: zugriff("gruppe"),
            andere: zugriff("andere"),
            ausfuehrbar: w["ausfuehrbar"].as_bool(),
            gid: w["gid"].as_u64().map(|g| g as u32),
            darin: w["darin"].as_bool().unwrap_or(false),
        };
        let pfade = self.echte_pfade(pfade);
        if pfade.is_empty() || (wunsch == Wunsch { darin: wunsch.darin, ..Default::default() }) {
            return;
        }
        self.auftrag(Arbeit::Rechte { pfade, wunsch }, false);
    }

    pub fn kann_einfuegen(&self) -> bool {
        !self.einfuege_art().is_empty()
    }

    pub fn einfuege_art(&self) -> QString {
        if self.pfad.as_os_str() == PAPIERKORB || !self.archiv.is_empty() || self.ist_zuletzt() || self.schublade_recht.to_string() == "read" {
            return QString::default();
        }
        let inhalt = qobject::nex_einfuegen();
        let mut adressen = inhalt.iter().skip(1).map(|u| u.to_string()).peekable();
        if adressen.peek().is_some_and(|u| !ist_webadresse(u)) {
            // Nur Dateien, die es als Pfad gibt (keine Adressen aus dem Netz, die nexplorer nicht kopieren kann)
            return qs(if adressen.any(|u| adresse::aus_uri(&u).is_some()) { "dateien" } else { "" });
        }
        let art = qobject::nex_ablage_art();
        // In eine Schublade geht nur, was es als Datei gibt
        if self.schublade != 0 || art == qs("geheim") { QString::default() } else { art }
    }

    /// Text oder Bild aus der Zwischenablage wird hier eine Datei
    fn ablage_als_datei(self: Pin<&mut Self>) {
        let art = qobject::nex_ablage_art().to_string();
        if art == "geheim" {
            self.meldung(qs(t!("In der Zwischenablage liegt ein Passwort. Das legt nexplorer nicht als Datei ab.")));
            return;
        }
        if self.schublade != 0 {
            self.meldung(qs(t!("In eine Schublade lassen sich nur Dateien einfügen.")));
            return;
        }
        let inhalt = qobject::nex_ablage_inhalt();
        if inhalt.is_empty() {
            self.meldung(qs(t!("In der Zwischenablage liegt nichts, was sich einfügen lässt.")));
            return;
        }
        let name = qobject::nex_ablage_name().to_string();
        let ordner = self.pfad.clone();
        self.auftrag(Arbeit::AusAblage { ordner, name, inhalt: inhalt.as_slice().to_vec() }, false);
    }

    pub fn verknuepfen(mut self: Pin<&mut Self>, uris: &QStringList, ziel: &QString) {
        let ziel = pfad_von(ziel);
        if self.as_mut().ziel_nur_lesen(&ziel) {
            return;
        }
        let quellen: Vec<PathBuf> = uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).collect();
        if quellen.len() < uris.len() as usize || schublade::ist_drin(&ziel) || quellen.iter().any(|q| archivordner::zerlegen(q).is_some()) {
            self.meldung(qs(t!("Verknüpfen geht nur mit Dateien und Ordnern, die auf diesem Rechner liegen.")));
            return;
        }
        self.auftrag(Arbeit::Verknuepfen { quellen, ziel }, false);
    }

    pub fn ablegen(mut self: Pin<&mut Self>, uris: &QStringList, ziel: &QString, verschieben: bool) {
        if schublade::ist_drin(&pfad_von(ziel)) {
            self.hochladen(uris, ziel);
            return;
        }
        if self.as_mut().ziel_nur_lesen(&pfad_von(ziel)) {
            return;
        }
        self.uebertragen(uris, ziel, verschieben, false);
    }

    pub fn schon_dort(&self, uris: &QStringList, ziel: &QString) -> bool {
        let ziel = pfad_von(ziel);
        let quellen: Vec<Option<PathBuf>> = uris.iter().map(|u| adresse::aus_uri(&u.to_string())).collect();
        // Ein Ordner auf sich selbst gezogen, oder alles liegt schon dort
        quellen.iter().any(|q| q.as_deref() == Some(ziel.as_path()))
            || quellen.iter().all(|q| q.as_deref().and_then(Path::parent) == Some(ziel.as_path()))
    }

    pub fn hinueber(mut self: Pin<&mut Self>, pfade: &QStringList, ziel: &QString, verschieben: bool) {
        let quellen = self.echte_pfade(pfade);
        // Aus einer Schublade auf die andere Seite: herunterladen; in eine Schublade: hochladen
        if self.schublade != 0 {
            if schublade::ist_drin(&pfad_von(ziel)) {
                self.meldung(qs(t!("Von Schublade zu Schublade geht nur in nextrans selbst.")));
            } else if !quellen.is_empty() {
                self.schublade_auftrag(qs("herunterladen"), ziel.clone(), qs(&json_liste(&quellen)));
            }
            return;
        }
        if schublade::ist_drin(&pfad_von(ziel)) {
            if !quellen.is_empty() {
                self.schublade_auftrag(qs("hochladen"), ziel.clone(), qs(&json_liste(&quellen)));
            }
            return;
        }
        let ziel = pfad_von(ziel);
        if quellen.is_empty() || self.as_mut().ziel_nur_lesen(&ziel) {
            return;
        }
        if !self.archiv.is_empty() {
            if verschieben {
                self.as_mut().meldung(qs(t!("Aus einem Archiv lässt sich nur kopieren; es bleibt, wie es ist.")));
            }
            self.auftrag(Arbeit::Herausholen { quellen, ziel: Some(ziel) }, false);
            return;
        }
        if quellen.iter().all(|q| q.parent() == Some(ziel.as_path())) {
            self.meldung(qs(t!("Beide Bereiche zeigen denselben Ordner.")));
            return;
        }
        let art = if verschieben { dateiop::Art::Verschieben } else { dateiop::Art::Kopieren };
        self.auftrag(Arbeit::Uebertragen { quellen, ziel, art }, false);
    }

    fn uebertragen(self: Pin<&mut Self>, uris: &QStringList, ziel: &QString, verschieben: bool, ablage_leeren: bool) {
        let quellen: Vec<PathBuf> = uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).collect();
        if quellen.len() < uris.len() as usize {
            self.meldung(qs(t!(
                "Von dieser Netzwerkadresse kann nexplorer nicht kopieren. \
                 Öffne den Server in nexplorer und kopiere von dort."
            )));
            return;
        }
        let ziel = pfad_von(ziel);
        let art = if verschieben { dateiop::Art::Verschieben } else { dateiop::Art::Kopieren };
        self.auftrag(Arbeit::Uebertragen { quellen, ziel, art }, ablage_leeren);
    }

    pub fn umbenennen_pruefen(&self, pfad: &QString, name: &QString) -> QString {
        let pfad = pfad_von(pfad);
        let name = match nex_core::dateiop::name_pruefen(&name.to_string()) {
            Ok(n) => n,
            Err(f) => return QString::from(f.as_str()),
        };
        // Ob es ihn schon gibt, zeigt hier nur ein lokaler Ordner sofort; sonst sagt es das Umbenennen selbst
        let neu = pfad.with_file_name(&name);
        let da = |p: &Path| std::fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino()));
        if pfad.is_absolute() && !nex_core::netz::ist_netz(&pfad) && self.foto_von(&pfad).is_none() {
            if let Some(d) = da(&neu) {
                if da(&pfad) != Some(d) {
                    return QString::from(tf!("„{}“ gibt es hier schon.", name).as_str());
                }
            }
        }
        QString::default()
    }

    pub fn umbenennen(mut self: Pin<&mut Self>, pfad: &QString, name: &QString) {
        if let Some((n, weg)) = schublade::zerlegen(&pfad_von(pfad)) {
            let name = name.to_string();
            let neu = schublade::pfad(n, &weg).with_file_name(&name);
            self.in_schublade(n, Some(neu), move |i| {
                let p = i.finden(&weg).ok_or(t!("Das gibt es in der Schublade nicht mehr."))?;
                if p.name == name {
                    return Ok(());
                }
                crate::nextrans::eintrag_umbenennen(n, p.nummer, &name)
            });
            return;
        }
        if self.as_mut().nur_lesen() {
            return;
        }
        let Some(pfad) = self.echte_pfade(&QStringList::from(pfad)).pop() else { return };
        let name = name.to_string();
        if let Some(foto) = self.foto_von(&pfad) {
            self.foto_umbenennen(&foto, &name);
            return;
        }
        self.auftrag(Arbeit::Umbenennen { pfad, name }, false);
    }

    pub fn serie_vorschau(&self, pfade: &QStringList, auftrag: &QString) -> QString {
        let antwort = match serde_json::from_str(&auftrag.to_string()).map_err(|e| e.to_string())
            .and_then(|v| nex_core::serienname::Auftrag::aus_json(&v))
        {
            Ok(a) => {
                let zeilen: Vec<_> = nex_core::serienname::vorschau_gruppen(&self.gruppen_zu(pfade), &a)
                    .into_iter()
                    .map(|z| serde_json::json!({ "pfad": kennung(&z.pfad), "alt": z.alt, "neu": z.neu,
                                                 "problem": z.problem.unwrap_or_default() }))
                    .collect();
                serde_json::json!({ "zeilen": zeilen, "fehler": "" })
            }
            Err(f) => serde_json::json!({ "zeilen": [], "fehler": f }),
        };
        QString::from(antwort.to_string().as_str())
    }

    pub fn bilder_umwandeln(mut self: Pin<&mut Self>, pfade: &QStringList, wunsch: &QString) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let quellen = self.echte_pfade(pfade);
        let wunsch = nex_core::bildwandel::Wunsch::aus_json(&serde_json::from_str(&wunsch.to_string()).unwrap_or_default());
        if !quellen.is_empty() && !self.papierkorb {
            self.auftrag(Arbeit::Bilder { quellen, wunsch }, false);
        }
    }

    pub fn bilder_drehen(mut self: Pin<&mut Self>, pfade: &QStringList, viertel: i32) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let quellen = self.echte_pfade(pfade);
        if !quellen.is_empty() && !self.papierkorb {
            self.auftrag(Arbeit::Drehen { quellen, viertel: viertel.rem_euclid(4) as u8 }, false);
        }
    }

    pub fn serie_umbenennen(mut self: Pin<&mut Self>, pfade: &QStringList, auftrag: &QString) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let Ok(a) = serde_json::from_str(&auftrag.to_string()).map_err(|e| e.to_string())
            .and_then(|v| nex_core::serienname::Auftrag::aus_json(&v))
        else {
            return;
        };
        // Die Vorschau gilt: was ein Problem hat oder gleich bleibt, bleibt unberührt
        let gruppen = self.gruppen_zu(pfade);
        let mut zeilen = nex_core::serienname::vorschau_gruppen(&gruppen, &a).into_iter();
        let paare: Vec<Vec<_>> = gruppen
            .iter()
            .map(|g| {
                let von_hier = zeilen.by_ref().take(g.len()).filter(|z| z.problem.is_none() && !z.gleich());
                von_hier.map(|z| (z.pfad.clone(), z.pfad.with_file_name(&z.neu))).collect()
            })
            .filter(|g: &Vec<_>| !g.is_empty())
            .collect();
        if paare.is_empty() {
            return;
        }
        if gruppen.iter().any(|g| g.len() > 1) {
            self.auftrag(Arbeit::Fotonamen(paare), false);
        } else {
            self.auftrag(Arbeit::Serie(paare.concat()), false);
        }
    }

    pub fn regeln_ausfuehren(self: Pin<&mut Self>, ordner: &QString, vorschlaege: &QString) {
        let Ok(vorschlaege) = serde_json::from_str(&vorschlaege.to_string()) else { return };
        self.auftrag(Arbeit::Regeln { ordner: PathBuf::from(ordner.to_string()), vorschlaege }, false);
    }

    pub fn neuer_ordner(mut self: Pin<&mut Self>, name: &QString) {
        if let Some((n, weg)) = schublade::zerlegen(&self.pfad) {
            let name = name.to_string().trim().to_string();
            let neu = self.pfad.join(&name);
            self.in_schublade(n, Some(neu), move |i| {
                let eltern = i.ordner(&weg).ok_or(t!("Den Ordner gibt es in der Schublade nicht mehr."))?;
                crate::nextrans::ordner_anlegen(n, eltern, &name)
            });
            return;
        }
        if self.as_mut().nur_lesen() {
            return;
        }
        let ordner = self.pfad.clone();
        let name = name.to_string();
        self.auftrag(Arbeit::NeuerOrdner { ordner, name }, false);
    }

    pub fn in_neuen_ordner(mut self: Pin<&mut Self>, pfade: &QStringList, name: &QString) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let quellen = self.echte_pfade(pfade);
        if quellen.is_empty() || self.papierkorb {
            return;
        }
        let ordner = self.pfad.clone();
        let name = name.to_string();
        self.auftrag(Arbeit::InNeuenOrdner { quellen, ordner, name }, false);
    }

    pub fn neue_datei(mut self: Pin<&mut Self>, name: &QString, vorlage: &QString) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let ordner = self.pfad.clone();
        let name = name.to_string();
        let vorlage = Some(vorlage.to_string()).filter(|v| !v.is_empty()).map(PathBuf::from);
        self.auftrag(Arbeit::NeueDatei { ordner, name, vorlage }, false);
    }

    pub fn vorlagen(&self) -> QString {
        let liste: Vec<_> = nex_core::vorlagen::alle()
            .into_iter()
            .map(|v| {
                // Ohne eigenes Symbol das der Dateiart (die Vorlage liegt lokal, das darf man lesen)
                let symbol = if v.symbol.is_empty() {
                    let art = qobject::nex_mime(&qs(&v.datei.as_deref().unwrap_or(Path::new(&v.dateiname)).to_string_lossy()), false).to_string();
                    art.lines().next().unwrap_or_default().to_string()
                } else {
                    v.symbol
                };
                let datei = v.datei.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                serde_json::json!({ "name": v.name, "dateiname": v.dateiname, "symbol": symbol, "datei": datei })
            })
            .collect();
        qs(&serde_json::Value::Array(liste).to_string())
    }

    pub fn duplizieren(mut self: Pin<&mut Self>, pfade: &QStringList) {
        if self.as_mut().nur_lesen() {
            return;
        }
        // Je Ordner ein Auftrag: Treffer einer Suche liegen in verschiedenen
        let mut je_ordner: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for q in self.echte_pfade(pfade) {
            let Some(ordner) = q.parent().map(Path::to_path_buf) else { continue };
            match je_ordner.iter_mut().find(|(o, _)| *o == ordner) {
                Some((_, l)) => l.push(q),
                None => je_ordner.push((ordner, vec![q])),
            }
        }
        for (ziel, quellen) in je_ordner {
            self.as_mut().auftrag(Arbeit::Uebertragen { quellen, ziel, art: dateiop::Art::Kopieren }, false);
        }
    }

    pub fn text_kopieren(&self, text: &QString) {
        qobject::nex_text_kopieren(text);
    }

    pub fn arten_von(&self, pfade: &QStringList) -> QString {
        let mut arten: Vec<serde_json::Value> = Vec::new();
        let mut gesehen = std::collections::HashSet::new();
        for z in pfade.iter().filter_map(|p| self.finden(&pfad_von(p))).map(|(_, z)| z) {
            if gesehen.insert(z.mime.as_str()) {
                arten.push(serde_json::json!({ "mime": z.mime, "typ": z.typname }));
            }
        }
        qs(&serde_json::Value::Array(arten).to_string())
    }

    pub fn name_pruefen(&self, name: &QString) -> QString {
        qs(&dateiop::name_pruefen(&name.to_string()).err().unwrap_or_default())
    }

    pub fn packen(self: Pin<&mut Self>, pfade: &QStringList, name: &QString, format: &QString) {
        self.packen_mit(pfade, name, format, None);
    }

    pub fn packen_geheim(self: Pin<&mut Self>, pfade: &QStringList, name: &QString, format: &QString, passwort: &QString, namen: bool) {
        match nex_core::archivpasswort::Geheim::neu(passwort.to_string()) {
            Some(passwort) => self.packen_mit(pfade, name, format, Some(archiv::Schutz { passwort, namen })),
            // Nie stillschweigend offen packen
            None => self.gescheitert(qs(t!("Dieses Passwort geht nicht. Es wurde nichts gepackt."))),
        }
    }

    fn packen_mit(mut self: Pin<&mut Self>, pfade: &QStringList, name: &QString, format: &QString, schutz: Option<archiv::Schutz>) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let quellen = self.echte_pfade(pfade);
        let Some(format) = archiv::Format::von(&format.to_string()) else { return };
        if quellen.is_empty() || self.papierkorb {
            return;
        }
        let ordner = self.pfad.clone();
        let name = name.to_string();
        self.auftrag(Arbeit::Packen { quellen, ordner, name, format, schutz }, false);
    }

    pub fn packen_vorschlag(&self, pfade: &QStringList, format: &QString) -> QString {
        let format = archiv::Format::von(&format.to_string()).unwrap_or(archiv::Format::Zip);
        qs(&archiv::vorschlag(&self.echte_pfade(pfade), format))
    }

    pub fn entpacken(mut self: Pin<&mut Self>, pfade: &QStringList, ziel: &QString) {
        let archive: Vec<PathBuf> = self.echte_pfade(pfade).into_iter().filter(|p| archiv::ist_archiv(p)).collect();
        let ziel = (!ziel.is_empty()).then(|| pfad_von(ziel));
        // Ein Archiv im Archiv oder ein Ziel darin geht nicht (das gezeigte Archiv selbst schon: neben sich)
        let drin = archive.iter().any(|a| archivordner::zerlegen(a).is_some_and(|(_, innen)| !innen.is_empty()));
        let ziel_drin = match &ziel {
            None => archive.iter().any(|a| a.parent().is_some_and(archivordner::ist_drin)),
            Some(z) => archivordner::ist_drin(z),
        };
        if drin || ziel_drin {
            self.meldung(qs(sprache::t(NUR_LESEN)));
            return;
        }
        if let Some(ordner) = ziel {
            if !archive.is_empty() {
                self.auftrag(Arbeit::Entpacken { archive, ordner }, false);
            }
            return;
        }
        // Neben sich: je Ordner ein Auftrag (Suchergebnisse liegen verstreut)
        let mut gruppen: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for a in archive {
            let ordner = a.parent().map(Path::to_path_buf).unwrap_or_default();
            match gruppen.iter_mut().find(|(o, _)| *o == ordner) {
                Some((_, liste)) => liste.push(a),
                None => gruppen.push((ordner, vec![a])),
            }
        }
        for (ordner, archive) in gruppen {
            self.as_mut().auftrag(Arbeit::Entpacken { archive, ordner }, false);
        }
    }

    pub fn archive_unter(&self, pfade: &QStringList) -> QStringList {
        // Ob es ein Ordner ist, weiß die Liste; aufs Laufwerk schaut es nur bei Pfaden von woanders
        pfade
            .iter()
            .filter(|p| {
                let pfad = pfad_von(p);
                match self.finden(&pfad) {
                    Some((_, z)) => !z.eintrag.ist_ordner() && archiv::endung_von(&z.eintrag.name).is_some(),
                    None => archiv::ist_archiv(&pfad),
                }
            })
            .cloned()
            .collect()
    }

    pub fn packen_geht(&self) -> bool {
        archiv::verfuegbar()
    }

    pub fn wegwerfen(mut self: Pin<&mut Self>, pfade: &QStringList) {
        if self.schublade != 0 {
            self.meldung(qs(t!("In nextrans gibt es keinen Papierkorb: Löschen fragt vorher und löscht endgültig.")));
            return;
        }
        if self.as_mut().nur_lesen() {
            return;
        }
        let pfade = self.echte_pfade(pfade);
        if !pfade.is_empty() {
            self.auftrag(Arbeit::Wegwerfen(pfade), false);
        }
    }

    pub fn loeschen(mut self: Pin<&mut Self>, pfade: &QStringList) {
        if let Some((n, _)) = schublade::zerlegen(&self.pfad) {
            let wege: Vec<Vec<String>> = self.echte_pfade(pfade).iter().filter_map(|p| schublade::zerlegen(p)).map(|(_, w)| w).collect();
            self.in_schublade(n, None, move |i| {
                let ids: Vec<i64> = wege.iter().filter_map(|w| i.finden(w)).map(|p| p.nummer).collect();
                if ids.is_empty() {
                    return Ok(());
                }
                crate::nextrans::eintraege_loeschen(n, &ids).map(|_| ())
            });
            return;
        }
        if self.as_mut().nur_lesen() {
            return;
        }
        if self.papierkorb {
            let eintraege = self.weggelegte(pfade);
            self.auftrag(Arbeit::Korb { eintraege, zurueck: false }, false);
            return;
        }
        let pfade = self.echte_pfade(pfade);
        if !pfade.is_empty() {
            self.auftrag(Arbeit::Loeschen(pfade), false);
        }
    }

    /// Gibt einen Dateiauftrag an die gemeinsame Warteschlange; das Ergebnis kommt über `auftrag_fertig`.
    fn auftrag(self: Pin<&mut Self>, arbeit: Arbeit, ablage_leeren: bool) {
        auftraege::einreihen(arbeit, Some(self.besitzer()), ablage_leeren);
    }

    fn besitzer(&self) -> auftraege::Besitzer {
        (self.qt_thread(), self.nummer, self.beruehrt)
    }

    /// Ein Auftrag dieses Fensters ist fertig: melden, und was hier entstanden ist, auswählen; außer, jemand hat seit
    /// seinem Beginn (`beruehrt`) selbst etwas ausgewählt. `heil`: nichts davon schlug fehl. `ausgeschnitten`: was er aus
    /// der Zwischenablage verschoben hat; sie leert sich nur, wenn es noch darin liegt, denn das Verschieben kann dauern.
    pub fn auftrag_fertig(mut self: Pin<&mut Self>, text: String, heil: bool, ziele: Vec<PathBuf>, ausgeschnitten: Vec<PathBuf>, beruehrt: i32) {
        if !ausgeschnitten.is_empty() {
            let inhalt: Vec<String> = qobject::nex_einfuegen().iter().map(|t| t.to_string()).collect();
            if noch_ausgeschnitten(&inhalt, &ausgeschnitten) {
                qobject::nex_zwischenablage_leeren();
            }
        }
        if heil {
            self.as_mut().meldung(qs(&text));
        } else {
            self.as_mut().gescheitert(qs(&text));
        }
        let hier = self.pfad.clone();
        // Im Baum gehören auch die aufgeklappten Ordner dazu
        let zu_sehen = |o: &Path| o == hier || (self.baum && self.offen.contains(o));
        let hier_entstanden: Vec<PathBuf> = ziele.into_iter().filter(|z| z.parent().is_some_and(zu_sehen)).collect();
        if !hier_entstanden.is_empty() {
            self.as_mut().nach_laden_auswaehlen(hier_entstanden, Some(beruehrt));
        }
        self.einlesen(false);
    }

    fn umkehren_melden(self: Pin<&mut Self>, wie: auftraege::Umkehrbar, nichts: &str) {
        match wie {
            auftraege::Umkehrbar::Ja => {}
            auftraege::Umkehrbar::Nichts => self.meldung(qs(nichts)),
            auftraege::Umkehrbar::Gesperrt(satz) => self.meldung(qs(&satz)),
        }
    }

    pub fn rueckgaengig(self: Pin<&mut Self>) {
        let wie = auftraege::umkehren(true, self.besitzer());
        self.umkehren_melden(wie, t!("Es gibt nichts rückgängig zu machen."));
    }

    pub fn zuruecknehmen(self: Pin<&mut Self>, nummer: i32, rueckgaengig: bool) {
        let wie = auftraege::umkehren_nummer(nummer as u64, rueckgaengig, self.besitzer());
        self.umkehren_melden(wie, t!("Diesen Schritt gibt es nicht mehr."));
    }

    pub fn wiederholen(self: Pin<&mut Self>) {
        let wie = auftraege::umkehren(false, self.besitzer());
        self.umkehren_melden(wie, t!("Es gibt nichts zu wiederholen."));
    }

    pub fn zuruecklegen(self: Pin<&mut Self>, pfade: &QStringList) {
        let eintraege = self.weggelegte(pfade);
        if !eintraege.is_empty() {
            self.auftrag(Arbeit::Korb { eintraege, zurueck: true }, false);
        }
    }

    pub fn schlagwort(mut self: Pin<&mut Self>, pfade: &QStringList, name: &QString, dazu: bool) {
        if self.as_mut().nur_lesen() {
            return;
        }
        let pfade = self.echte_pfade(pfade);
        let name = name.to_string().trim().to_string();
        if !pfade.is_empty() && schlagworte::gueltig(&name) {
            self.auftrag(Arbeit::Schlagwort { pfade, name, dazu }, false);
        }
    }

    pub fn schlagwort_ueberall(self: Pin<&mut Self>, alt: &QString, neu: &QString) {
        let neu = neu.to_string().trim().to_string();
        let neu = (!neu.is_empty()).then_some(neu).filter(|n| schlagworte::gueltig(n));
        self.auftrag(Arbeit::SchlagwortUeberall { alt: alt.to_string(), neu }, false);
    }

    pub fn ordnersymbol_setzen(self: Pin<&mut Self>, pfade: &QStringList, symbol: &QString) {
        let ordner: Vec<PathBuf> = self.echte_pfade(pfade).into_iter().filter(|p| p.is_dir()).collect();
        let symbol = symbol.to_string().trim().to_string();
        if !ordner.is_empty() {
            self.auftrag(Arbeit::Ordnersymbol { ordner, symbol: (!symbol.is_empty()).then_some(symbol) }, false);
        }
    }

    pub fn ordnerbild_vorschau(&self, symbol: &QString, farbe: &QString, symbolfarbe: &QString) -> QString {
        match crate::lucide::ordner_svg(&symbol.to_string(), &farbe.to_string(), &symbolfarbe.to_string()) {
            Some(svg) => qs(&format!("data:image/svg+xml;base64,{}", crate::lucide::base64(svg.as_bytes()))),
            None => QString::default(),
        }
    }

    pub fn ordnerbild_setzen(
        self: Pin<&mut Self>,
        pfade: &QStringList,
        symbol: &QString,
        farbe: &QString,
        symbolfarbe: &QString,
    ) {
        match crate::lucide::ablegen(&symbol.to_string(), &farbe.to_string(), &symbolfarbe.to_string()) {
            Ok(bild) => self.ordnersymbol_setzen(pfade, &qs(&bild.to_string_lossy())),
            Err(e) => self.gescheitert(qs(&tf!("Das Bild ließ sich nicht anlegen: {e}", e))),
        }
    }

    pub fn ordnerbild_von(&self, pfad: &QString) -> QString {
        let teile = ordnersymbol::lesen(&pfad_von(pfad)).and_then(|i| crate::lucide::erkennen(&i));
        qs(&match teile {
            Some((symbol, farbe, symbolfarbe)) => {
                serde_json::json!({ "symbol": symbol, "farbe": farbe, "symbolfarbe": symbolfarbe }).to_string()
            }
            None => "{}".to_string(),
        })
    }

    pub fn thema_ordnerfarbe(&self) -> QString {
        qobject::nex_ordnerfarbe()
    }

    pub fn ordnersymbol_von(&self, pfad: &QString) -> QString {
        qs(&ordnersymbol::zum_zeigen(&pfad_von(pfad)).unwrap_or_default())
    }

    pub fn gibt_ordner(&self, pfad: &QString) -> bool {
        let p = pfad_von(pfad);
        netz::ist_netz(&p) || p.is_dir()
    }

    pub fn ordner_unter(&self, pfade: &QStringList) -> i32 {
        pfade.iter().filter(|p| self.finden(&pfad_von(p)).is_some_and(|(_, z)| z.eintrag.ist_ordner())).count() as i32
    }

    pub fn nur_ordner(&self, pfade: &QStringList) -> QStringList {
        self.stellen_von(pfade)
            .into_iter()
            .map(|i| &self.alle[i].eintrag)
            .filter(|e| e.ist_ordner())
            .map(|e| pfad_qs(&e.pfad))
            .collect()
    }

    pub fn schlagworte_von(&self, pfade: &QStringList) -> QString {
        let mut zahl = serde_json::Map::new();
        for p in pfade.iter() {
            let liste = self.finden(&pfad_von(p)).map(|(_, z)| z.schlagworte.clone()).unwrap_or_default();
            for s in liste {
                let n = zahl.get(&s).and_then(serde_json::Value::as_u64).unwrap_or(0);
                zahl.insert(s, (n + 1).into());
            }
        }
        qs(&serde_json::Value::Object(zahl).to_string())
    }

    pub fn wegwerfen_adressen(self: Pin<&mut Self>, uris: &QStringList) {
        let pfade: Vec<PathBuf> = uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).collect();
        if !pfade.is_empty() {
            self.auftrag(Arbeit::Wegwerfen(pfade), false);
        }
    }

    /// Nachsehen, ob die Freigabe von `ziel` einen Papierkorb hat; kann dauern, deshalb nebenher
    fn netzkorb_suchen(mut self: Pin<&mut Self>, ziel: &Path, im_netz: bool) {
        let von = nex_core::netzkorb::freigabe(ziel).map(|f| qs(&f)).unwrap_or_default();
        self.as_mut().set_netzkorb_von(von);
        // In derselben Freigabe bleibt es dabei
        if im_netz && pfad_von(&self.netzkorb).parent().is_some_and(|f| ziel.starts_with(f)) {
            return;
        }
        self.as_mut().set_netzkorb(QString::default());
        if !im_netz {
            return;
        }
        let (faden, ziel) = (self.qt_thread(), ziel.to_path_buf());
        thread::spawn(move || {
            let Some(oben) = netz::einhaengepunkt(&ziel) else { return };
            let Some(korb) = nex_core::netzkorb::suchen(&ziel, &oben) else { return };
            let _ = faden.queue(move |mut m| {
                if m.netz && pfad_von(&m.ordner) == ziel {
                    m.as_mut().set_netzkorb(pfad_qs(&korb));
                }
            });
        });
    }

    pub fn netzkorb_oeffnen(self: Pin<&mut Self>) {
        if self.netzkorb.is_empty() {
            return;
        }
        let (korb, ordner, faden) = (pfad_von(&self.netzkorb), pfad_von(&self.ordner), self.qt_thread());
        thread::spawn(move || {
            let ort = nex_core::netzkorb::tiefster(&korb, &ordner);
            let _ = faden.queue(move |m| {
                if pfad_von(&m.ordner) == ordner {
                    m.oeffnen(&pfad_qs(&ort));
                }
            });
        });
    }

    pub fn netzkorb_zuruecklegen(self: Pin<&mut Self>, pfade: &QStringList) {
        let pfade = self.echte_pfade(pfade);
        if !pfade.is_empty() {
            self.auftrag(Arbeit::Netzkorb(pfade), false);
        }
    }

    pub fn korb_altes(&self) -> QStringList {
        let jetzt = std::time::SystemTime::now();
        let mut aus = QStringList::default();
        for z in &self.alle {
            if z.weggelegt.as_ref().is_some_and(|w| papierkorb::ist_alt(w.geloescht, jetzt)) {
                aus.append(qs(&kennung(&z.eintrag.pfad)));
            }
        }
        aus
    }

    pub fn papierkorb_leeren(self: Pin<&mut Self>) {
        self.auftrag(Arbeit::KorbLeeren, false);
    }

    /// Die Einträge des Papierkorbs zu Pfaden aus QML
    fn weggelegte(&self, pfade: &QStringList) -> Vec<ImPapierkorb> {
        self.stellen_von(pfade).into_iter().filter_map(|i| self.alle[i].weggelegt.clone()).collect()
    }

    /// Die Pfade zu den Kennungen aus QML
    fn echte_pfade(&self, pfade: &QStringList) -> Vec<PathBuf> {
        pfade.iter().map(pfad_von).collect()
    }

    pub fn ziehen(self: Pin<&mut Self>, pfade: &QStringList) -> i32 {
        if pfade.is_empty() {
            return 0;
        }
        if self.schublade != 0 {
            self.meldung(qs(sprache::t(AUS_SCHUBLADE)));
            return 0;
        }
        if !self.archiv.is_empty() {
            // Wohin es geht, braucht echte Dateien: erst herausholen. Das Ziehen beginnt erst danach (bei ZIP und 7z
            // sofort, bei großen TAR-Archiven kann es dauern).
            let quellen = self.echte_pfade(pfade);
            return match archivordner::bereitstellen(&quellen, Zweck::Kopie, &dateiop::Steuerung::default(), &mut |_| {}) {
                Ok(echt) => qobject::nex_ziehen(&echt.iter().map(|p| qs(&adresse::zu_uri(p))).collect(), true),
                // Mitten im Ziehen lässt sich nichts eingeben: erst das Passwort, dann noch einmal ziehen
                Err(f) if f == sprache::t(nex_core::archivpasswort::PASSWORT) => {
                    self.bereitstellen_dann(quellen, Zweck::Kopie, |m, _| {
                        m.meldung(qs(t!("Das Passwort stimmt. Jetzt kannst du die Dateien herausziehen.")));
                    });
                    0
                }
                Err(f) => {
                    self.gescheitert(qs(&f));
                    0
                }
            };
        }
        qobject::nex_ziehen(&self.uris(pfade), false)
    }

    // ---- Für QML ----

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(z) = self.zeile(index.row()) else { return QVariant::default() };
        let e = &z.eintrag;
        match role - ERSTE_ROLLE {
            0 => QVariant::from(&qs(&e.name)),
            1 => QVariant::from(&pfad_qs(&e.pfad)),
            2 => QVariant::from(&qs(&adresse::zu_uri(&e.pfad))),
            3 => QVariant::from(&e.ist_ordner()),
            4 => QVariant::from(&(e.groesse as f64)),
            5 => {
                let ms = e
                    .geaendert
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0.0, |d| d.as_millis() as f64);
                QVariant::from(&ms)
            }
            6 => QVariant::from(&qs(&z.symbol)),
            7 => QVariant::from(&qs(&z.ersatz)),
            8 => QVariant::from(&qs(&z.typname)),
            9 => QVariant::from(&e.versteckt()),
            10 => QVariant::from(&e.verknuepfung),
            11 => {
                // Im Papierkorb der alte Ort, bei Treffern einer Suche der Ordner, in dem sie liegen
                let ort = match &z.weggelegt {
                    Some(w) => w.herkunft.parent().map(pfad_qs).unwrap_or_default(),
                    None if !self.suche.is_empty() => e.pfad.parent().map(pfad_qs).unwrap_or_default(),
                    None => QString::default(),
                };
                QVariant::from(&ort)
            }
            12 => QVariant::from(&qs(&z.schlagworte.join(","))),
            13 | 14 => {
                let t = if role - ERSTE_ROLLE == 13 { e.erstellt } else { e.zugriff };
                QVariant::from(&t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64))
            }
            15 => QVariant::from(&qs(&if e.modus == 0 { String::new() } else { eigenschaften::rechte_text(e.modus) })),
            16 => QVariant::from(&qs(&eigenschaften::benutzer(e.uid))),
            17 => QVariant::from(&qs(&eigenschaften::gruppe(e.gid))),
            18 => QVariant::from(&e.ziel.as_deref().map(pfad_qs).unwrap_or_default()),
            19 => QVariant::from(&qs(&z.abmessungen.map(|(b, h)| format!("{b} × {h}")).unwrap_or_default())),
            20 => QVariant::from(&i32::from(z.tiefe)),
            21 => QVariant::from(&(self.baum && self.offen.contains(&e.pfad))),
            // Noch nicht gezählt: -1, wird nicht gezählt: -2
            22 => QVariant::from(&match z.inhalt {
                None => -1.0,
                Some(None) => -2.0,
                Some(Some(w)) => w as f64,
            }),
            23 => QVariant::from(&i32::from(z.kopf)),
            24 => QVariant::from(&qs(z.gruppe.as_ref().map_or("", |g| g.name.as_str()))),
            25 => QVariant::from(&(z.gruppenzahl as i32)),
            26 => QVariant::from(&z.gruppe_zu),
            27 => QVariant::from(&qs(self
                .git
                .as_ref()
                .and_then(|g| g.fuer(&e.pfad, e.ist_ordner()))
                .map_or("", |z| z.zeichen()))),
            28 => QVariant::from(&qs(&z.fundstelle)),
            29 => QVariant::from(&qs(z.foto.as_ref().map_or("", |f| f.zeichen.as_str()))),
            // Für den Hinweis unter der Maus: ein Name je Zeile
            30 => QVariant::from(&qs(&z.foto.as_ref().map_or(String::new(), |f| f.namen().collect::<Vec<_>>().join("\n")))),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut rollen = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLLEN.iter().enumerate() {
            rollen.insert_clone(&(ERSTE_ROLLE + i as i32), &QByteArray::from(*name));
        }
        rollen
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.sichtbar.len() as i32
    }
}

/// Liegt in der Zwischenablage (`nex_einfuegen`) noch genau das, ausgeschnitten?
fn noch_ausgeschnitten(inhalt: &[String], quellen: &[PathBuf]) -> bool {
    inhalt.split_first().is_some_and(|(art, uris)| {
        art == "cut" && uris.len() == quellen.len() && uris.iter().zip(quellen).all(|(u, q)| adresse::aus_uri(u).as_ref() == Some(q))
    })
}

const FEHLER_RECHTE: &str = merk!("Keine Berechtigung, diesen Ordner zu lesen.");
const ADMIN_ABGEBROCHEN: &str = merk!("Ohne Anmeldung als Administrator bleibt dieser Ordner zu.");

fn fehlertext(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => sprache::t(FEHLER_RECHTE).into(),
        std::io::ErrorKind::NotFound => t!("Diesen Ordner gibt es nicht mehr.").into(),
        _ => tf!("Ordner lässt sich nicht lesen: {e}", dateiop::fehlertext(e)),
    }
}

/// Wohin Tippen springt: wie in Dolphin zum nächsten Namen, der so beginnt. Der erste Buchstabe sucht ab der Zeile nach
/// `ab`, weitere bleiben, solange der Name passt; derselbe Buchstabe mehrmals geht die Namen damit der Reihe nach durch.
/// Erst genau (Umlaute unterscheiden), sonst „a“ auch für „Ä“. `None` in `namen`: keine Datei.
fn tippstelle(namen: &[Option<&str>], text: &str, ab: Option<usize>) -> Option<usize> {
    let suchen = |text: &str, von: usize| {
        let n = namen.len();
        [true, false].into_iter().find_map(|genau| {
            (0..n).map(|k| (von + k) % n).find(|&i| namen[i].is_some_and(|name| sortierung::beginnt_mit(name, text, genau)))
        })
    };
    let erster = text.chars().next()?;
    let danach = ab.map_or(0, |a| a + 1);
    if text.chars().nth(1).is_none() {
        return suchen(text, danach);
    }
    suchen(text, ab.unwrap_or(0)).or_else(|| {
        text.chars().all(|c| c == erster).then(|| suchen(&erster.to_string(), danach)).flatten()
    })
}

/// Der Mime-Typ aus der Antwort von `nex_mime` (Symbol, Ersatzsymbol, Name der Art, Mime-Typ; je eine Zeile)
fn mime_typ(art: &str) -> &str {
    art.split('\n').nth(3).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn mime_typ_ist_die_vierte_zeile() {
        assert_eq!(super::mime_typ("image-jpeg\nimage-x-generic\nJPEG-Bild\nimage/jpeg"), "image/jpeg");
        assert_eq!(super::mime_typ("nur-ein-symbol"), "");
    }
    use super::*;

    #[test]
    fn zwischenablage_nur_leeren_wenn_es_noch_dasselbe_ist() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let quellen = [PathBuf::from("/a/x y"), PathBuf::from("/a/z")];
        assert!(noch_ausgeschnitten(&v(&["cut", "file:///a/x%20y", "file:///a/z"]), &quellen));
        // Inzwischen nur kopiert, etwas anderes, mehr, weniger oder gar nichts
        for inhalt in [&["copy", "file:///a/x%20y", "file:///a/z"][..], &["cut", "file:///a/x%20y", "file:///b"],
            &["cut", "file:///a/x%20y"], &["cut", "file:///a/x%20y", "file:///a/z", "file:///b"], &[]] {
            assert!(!noch_ausgeschnitten(&v(inhalt), &quellen), "{inhalt:?}");
        }
    }

    #[test]
    fn zuletzt_oder_der_naechste_darueber() {
        let t = tempfile::tempdir().unwrap();
        let tief = t.path().join("a/b");
        std::fs::create_dir_all(&tief).unwrap();
        assert_eq!(noch_da(&tief), Some(tief.clone()));
        assert_eq!(noch_da(&tief.join("weg/auch weg")), Some(tief.clone()));
        std::fs::write(t.path().join("datei"), b"").unwrap();
        assert_eq!(noch_da(&t.path().join("datei")), Some(t.path().to_path_buf()), "eine Datei ist kein Ordner");
        assert_eq!(noch_da(Path::new("relativ/b")), None);
        assert_eq!(noch_da(Path::new("/gibt-es-nicht-9f3")), None, "nur / übrig heißt: nach Hause");
    }

    #[test]
    fn nur_ein_echter_ordner_kann_fehlen() {
        let t = tempfile::tempdir().unwrap();
        assert!(!fehlt(t.path()));
        assert!(fehlt(&t.path().join("weg")));
        std::fs::write(t.path().join("datei"), b"").unwrap();
        assert!(fehlt(&t.path().join("datei")), "eine Datei an seiner Stelle wird nicht geöffnet");
        std::fs::write(t.path().join("a.zip"), b"").unwrap();
        assert!(!fehlt(&t.path().join("a.zip")), "ein Archiv zeigt sich wie ein Ordner");
        for ort in ["trash:/", "~", "zuletzt:dateien", ""] {
            assert!(!fehlt(Path::new(ort)), "{ort} ist kein Pfad auf der Platte");
        }
    }

    #[test]
    fn dialog_zeigt_ordner_und_was_zum_typ_passt() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("o")).unwrap();
        std::fs::write(t.path().join("a.png"), b"").unwrap();
        std::fs::write(t.path().join("b.txt"), b"").unwrap();
        let alle: Vec<Zeile> = ["o", "a.png", "b.txt"].iter().map(|n| zeile(&t.path().join(n), 0)).collect();
        let alles = nex_core::namensfilter::Namensfilter::Alles;
        let namen = |w: &Wahlsicht| -> Vec<String> {
            sichtbare(&alle, false, &alles, w).into_iter().map(|i| alle[i].eintrag.name.clone()).collect()
        };
        assert_eq!(namen(&Wahlsicht::default()), ["o", "a.png", "b.txt"]);
        assert_eq!(namen(&Wahlsicht { nur_ordner: true, typ: None }), ["o"]);
        let bilder = Some(nex_core::dateiwahl::Typfilter::aus_text("Bilder|*.PNG"));
        let sicht = Wahlsicht { nur_ordner: false, typ: bilder };
        assert_eq!(namen(&sicht), ["o", "a.png"]);
        // Was nur deshalb fehlt, zählt der Dialog: Versteckte und Weggefilterte gehören nicht dazu
        std::fs::write(t.path().join(".c.txt"), b"").unwrap();
        let mehr: Vec<Zeile> = ["o", "a.png", "b.txt", ".c.txt"].iter().map(|n| zeile(&t.path().join(n), 0)).collect();
        let zahl = |w: &Wahlsicht, versteckte: bool| verborgene(&mehr, versteckte, &alles, w).count();
        assert_eq!(zahl(&Wahlsicht::default(), true), 0);
        assert_eq!(zahl(&sicht, false), 1);
        assert_eq!(zahl(&sicht, true), 2);
        assert_eq!(zahl(&Wahlsicht { nur_ordner: true, typ: None }, false), 2);
    }

    #[test]
    fn fotos_zeigen_eine_zeile() {
        let t = tempfile::tempdir().unwrap();
        for (n, l) in [("a.CR3", 100), ("a.JPG", 10), ("a.xmp", 1), ("b.JPG", 20), ("c.txt", 5)] {
            std::fs::write(t.path().join(n), vec![0; l]).unwrap();
        }
        std::fs::create_dir(t.path().join("b.CR3")).unwrap();
        let mut alle: Vec<Zeile> =
            ["b.CR3", "a.CR3", "a.JPG", "a.xmp", "b.JPG", "c.txt"].iter().map(|n| zeile(&t.path().join(n), 0)).collect();
        use nex_core::namensfilter::{Art, Namensfilter};
        let sicht = |alle: &[Zeile], filter: &str| -> Vec<(String, u64)> {
            let f = Namensfilter::neu(filter, Art::von(0), false).unwrap();
            let stellen = sichtbare(alle, false, &f, &Wahlsicht::default()).into_iter();
            stellen.map(|i| &alle[i].eintrag).filter(|e| !e.ist_ordner()).map(|e| (e.name.clone(), e.groesse)).collect()
        };
        let paar = |n: &str, g: u64| (n.to_string(), g);
        let mut einzeln = std::collections::HashSet::new();
        assert!(fotos_bilden(&mut alle, true, &einzeln));
        // Ein Ordner, der wie ein RAW heißt, macht aus b.JPG kein Foto
        assert_eq!(sicht(&alle, ""), [paar("a.JPG", 111), paar("b.JPG", 20), paar("c.txt", 5)]);
        assert_eq!(sicht(&alle, "cr3"), [paar("a.JPG", 111)], "der Filter trifft auch die anderen Dateien");
        assert_eq!(alle[1].foto.as_ref().unwrap().namen().collect::<Vec<_>>(), ["a.JPG", "a.CR3", "a.xmp"]);
        // Noch einmal gebildet zählt nichts doppelt
        fotos_bilden(&mut alle, true, &einzeln);
        assert_eq!(sicht(&alle, "a.")[0].1, 111);
        // Die Beidatei verschwindet: Größe und Zeichen stimmen danach wieder; ohne RAW ist es kein Foto mehr
        let ohne = |weg: &str| {
            let mut z: Vec<Zeile> = alle.iter().filter(|z| z.eintrag.name != weg).cloned().collect();
            fotos_bilden(&mut z, true, &Default::default());
            sicht(&z, "a.")
        };
        assert_eq!(ohne("a.xmp"), [paar("a.JPG", 110)]);
        assert_eq!(ohne("a.JPG"), [paar("a.CR3", 101)]);
        assert_eq!(ohne("a.CR3"), [paar("a.JPG", 10), paar("a.xmp", 1)]);
        // Einzeln gezeigt und wieder aus
        einzeln.insert(fotostamm(&t.path().join("a.JPG")));
        for (an, einzeln) in [(true, &einzeln), (false, &Default::default())] {
            let mut z = alle.clone();
            assert!(fotos_bilden(&mut z, an, einzeln));
            assert_eq!(sicht(&z, "a."), [paar("a.CR3", 100), paar("a.JPG", 10), paar("a.xmp", 1)]);
        }
    }

    /// cargo test --release -p nexplorer fotos_tempo -- --ignored --nocapture
    #[test]
    #[ignore = "misst nur"]
    fn fotos_tempo() {
        let t = tempfile::tempdir().unwrap();
        let mut alle: Vec<Zeile> = Vec::new();
        for i in 0..2500 {
            for endung in ["CR3", "JPG"] {
                let p = t.path().join(format!("IMG_{i:05}.{endung}"));
                std::fs::write(&p, "x").unwrap();
                alle.push(zeile(&p, 0));
            }
        }
        for (was, an) in [("aus", false), ("an", true)] {
            let mut bestes = std::time::Duration::MAX;
            for _ in 0..20 {
                let mut z = alle.clone();
                let start = std::time::Instant::now();
                std::hint::black_box(fotos_bilden(&mut z, an, &Default::default()));
                bestes = bestes.min(start.elapsed());
            }
            println!("5000 Einträge, Schalter {was}: {bestes:?}");
        }
    }

    #[test]
    fn nachschlagen_findet_jede_stelle() {
        use std::os::unix::ffi::OsStringExt;
        let t = tempfile::tempdir().unwrap();
        let namen: Vec<std::ffi::OsString> =
            [&b"c"[..], b"a", b"B\xE4r", b"B\xF6r", b"ab"].iter().map(|n| std::ffi::OsString::from_vec(n.to_vec())).collect();
        for n in &namen {
            std::fs::write(t.path().join(n), "").unwrap();
        }
        let mut alle: Vec<Zeile> = namen.iter().map(|n| zeile(&t.path().join(n), 0)).collect();
        // Gruppiert: ein Kopf davor, und „a“ steht ein zweites Mal da
        let g = gruppen::Gruppe { rang: 0, name: "G".into() };
        alle.insert(0, Zeile::kopf(&g, 1, 5, false));
        alle.push(alle[2].clone());
        // „c“ ist nicht zu sehen
        let tafel = Tafel::neu(&alle, &[0, 2, 3, 4, 5, 6]);
        let stellen = |n: &std::ffi::OsStr| tafel.stellen(&alle, &t.path().join(n)).to_vec();
        assert_eq!(stellen(&namen[0]), [1]);
        assert_eq!(stellen(&namen[1]), [2, 6]);
        // Zwei Namen, die mit Ersatzzeichen gleich aussehen, bleiben zwei Dateien, auch auf dem Weg über QML
        assert_eq!(stellen(aus_kennung(&kennung(Path::new(&namen[2]))).as_os_str()), [3]);
        assert_eq!(stellen(aus_kennung(&kennung(Path::new(&namen[3]))).as_os_str()), [4]);
        assert_eq!(stellen(std::ffi::OsStr::new("gibt es nicht")), Vec::<u32>::new());
        assert_eq!(tafel.stellen(&alle, Path::new("")), Vec::<u32>::new(), "Köpfe sind keine Dateien");
        assert_eq!(tafel.zeilen, [0, Tafel::KEINE, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn bloecke_fassen_zusammen() {
        assert_eq!(bloecke([0, 1, 2, 5, 7, 8]), [(0, 2), (5, 5), (7, 8)]);
        assert!(bloecke([]).is_empty());
    }

    #[test]
    fn tippen_springt_zum_namen() {
        let n = [None, Some("Alpha"), Some("Ärger"), Some("Bravo 1"), Some("Bravo 2"), Some("bbb"), Some("Zoo")];
        assert_eq!(tippstelle(&n, "b", None), Some(3));
        assert_eq!(tippstelle(&n, "b", Some(3)), Some(4), "nochmal getippt: der nächste");
        assert_eq!(tippstelle(&n, "br", Some(4)), Some(4), "weiter getippt: bleibt, solange er passt");
        assert_eq!(tippstelle(&n, "bravo 2", Some(3)), Some(4), "die Leertaste gehört dazu");
        assert_eq!(tippstelle(&n, "zz", Some(1)), Some(6), "derselbe Buchstabe geht weiter");
        assert_eq!(tippstelle(&n, "bbb", Some(3)), Some(5), "außer es heißt wirklich etwas so");
        assert_eq!(tippstelle(&n, "ä", None), Some(2));
        assert_eq!(tippstelle(&n, "ar", None), Some(2), "ohne Umlaut auf der Tastatur");
        assert_eq!(tippstelle(&n, "a", Some(1)), Some(1), "genau vor ungefähr: wieder Alpha");
        assert_eq!(tippstelle(&n, "q", Some(2)), None);
        assert_eq!(tippstelle(&[], "a", None), None);
    }

    #[test]
    fn grosse_ordner_bekommen_pausen() {
        assert_eq!(pause_nach(Duration::from_millis(20)), Duration::ZERO, "kleine Ordner folgen sofort");
        assert_eq!(pause_nach(Duration::from_millis(500)), Duration::from_secs(2));
        assert_eq!(pause_nach(Duration::from_secs(60)), Duration::from_secs(15));
    }

    fn zeile(pfad: &Path, tiefe: u16) -> Zeile {
        Zeile {
            eintrag: Eintrag::lesen(pfad).unwrap(),
            symbol: String::new(),
            ersatz: String::new(),
            typname: String::new(),
            mime: String::new(),
            weggelegt: None,
            schlagworte: Vec::new(),
            abmessungen: None,
            tiefe,
            inhalt: None,
            bewertung: 0,
            kommentar: String::new(),
            kopf: 0,
            gruppe: None,
            gruppenzahl: 0,
            gruppe_zu: false,
            fundstelle: String::new(),
            foto: None,
            beigelegt: false,
        }
    }

    #[test]
    fn ordner_nach_gezaehlter_groesse() {
        let t = tempfile::tempdir().unwrap();
        for n in ["a", "b", "c", "d"] {
            std::fs::create_dir(t.path().join(n)).unwrap();
        }
        let mut zeilen: Vec<Zeile> = ["a", "b", "c", "d"].iter().map(|n| zeile(&t.path().join(n), 0)).collect();
        // a ungezählt, b 30, c im Netz (nicht gezählt), d 5
        zeilen[1].inhalt = Some(Some(30));
        zeilen[2].inhalt = Some(None);
        zeilen[3].inhalt = Some(Some(5));
        let namen = |z: &[Zeile]| z.iter().map(|z| z.eintrag.name.clone()).collect::<Vec<_>>().join("");
        let mut s = Sortierung { spalte: Spalte::Groesse, ..Default::default() };
        ordnen(&mut zeilen, (s, Spalte::Groesse.zahl()), false);
        assert_eq!(namen(&zeilen), "dbac");
        s.absteigend = true;
        ordnen(&mut zeilen, (s, Spalte::Groesse.zahl()), false);
        assert_eq!(namen(&zeilen), "bdac");
    }

    #[test]
    fn baum_bleibt_beim_sortieren_beisammen() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        for o in ["a", "a/a1", "b"] {
            std::fs::create_dir(p.join(o)).unwrap();
        }
        for d in ["a/x.txt", "a/a1/tief.txt", "b/y.txt", "z.txt"] {
            std::fs::write(p.join(d), "1").unwrap();
        }
        // So, wie der Baum gelesen ankommt: a aufgeklappt, darin a1 aufgeklappt
        let mut zeilen = vec![
            zeile(&p.join("a"), 0),
            zeile(&p.join("a/a1"), 1),
            zeile(&p.join("a/a1/tief.txt"), 2),
            zeile(&p.join("a/x.txt"), 1),
            zeile(&p.join("b"), 0),
            zeile(&p.join("z.txt"), 0),
        ];
        let namen = |z: &[Zeile]| z.iter().map(|z| z.eintrag.name.clone()).collect::<Vec<_>>().join(" ");
        let ab = Sortierung { spalte: Spalte::Name, absteigend: true, gemischt: false };
        ordnen(&mut zeilen, (ab, ab.spalte.zahl()), false);
        assert_eq!(namen(&zeilen), "b a a1 tief.txt x.txt z.txt", "je Ebene absteigend, Inhalt bleibt unter seinem Ordner");
        assert_eq!(zeilen.iter().map(|z| z.tiefe).collect::<Vec<_>>(), [0, 0, 1, 2, 1, 0]);

        // Lesen setzt den Inhalt aufgeklappter Ordner darunter; ohne Aufgeklapptes bleibt es flach
        let auf = Sortierung { spalte: Spalte::Name, absteigend: false, gemischt: false };
        let oben = vec![zeile(&p.join("a"), 0), zeile(&p.join("b"), 0), zeile(&p.join("z.txt"), 0)];
        let offen: std::collections::HashSet<PathBuf> = [p.join("b")].into_iter().collect();
        let gelesen = baum_lesen(oben, &offen, (auf, auf.spalte.zahl()), false, true, false);
        assert_eq!(namen(&gelesen), "a b y.txt z.txt");
        assert_eq!(gelesen[2].tiefe, 1);
    }
}
