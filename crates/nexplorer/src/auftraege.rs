//! Die Dateiaufträge aller Fenster an einer Stelle: eine Warteschlange und das Journal für Rückgängig.
//!
//! Was kopieren muss (Kopieren, Verschieben auf ein anderes Laufwerk), läuft nacheinander, damit sich große
//! Übertragungen nicht gegenseitig ausbremsen; es lässt sich anhalten und abbrechen. Eine angehaltene Übertragung
//! gibt den Platz frei: dann läuft die nächste los. Eine wartende lässt sich auch sofort starten, neben der laufenden. Alles Schnelle
//! (Umbenennen, Papierkorb, Verschieben auf demselben Laufwerk) beginnt sofort. Ist ein Auftrag fertig, erfährt es das
//! Fenster, das ihn gegeben hat (Meldung, Auswahl), und das Journal bekommt einen Schritt.
//!
//! Gibt es am Ziel schon einen Eintrag mit dem Namen, wartet der Auftrag auf eine Antwort: Die Frage steht in
//! `Auftragsliste` (`frage…`), das Fenster des Auftrags zeigt sie, `antworten` gibt die Antwort zurück.
//!
//! Ist ein Laufwerk weg, wartet der Auftrag (nex-core/src/verbindung.rs). Er behält dabei seinen Platz, sonst liefen
//! alle weiteren in denselben Ausfall und danach gleichzeitig los; „Sofort starten“ geht trotzdem. Was am Ende nicht
//! ging, lässt sich noch einmal versuchen.
//!
//! `Auftragsliste` ist die Anzeige dazu: ein QML-Singleton, das jedes Fenster sieht.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant};
use nex_core::dateiop::{self, Art, Bericht, Entscheidung, Fragen, Gescheitert, Konflikt, Phase, Stand, Steuerung};
use nex_core::{archiv, archivordner, merk, sprache, t, teile, tf, tn};
use nex_core::papierkorb::{self, ImPapierkorb};
use nex_core::rueckgaengig::{Eintrag, Journal, Schritt};
use nex_core::{ordnersymbol, schlagworte, suche};

fn dirs_heim() -> PathBuf {
    nex_core::adresse::aus_eingabe("~", None).unwrap_or_else(|| "/".into())
}
use nex_core::tempo::Tempomesser;

use crate::ordnermodell::qobject::Ordnermodell;
use crate::wach;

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
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;

        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("system.h");
        fn nex_fenster_vorn() -> bool;
    }

    // Eigenschaften in QML in camelCase („kannRueckgaengig“)
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        /// Aufträge, die noch nicht fertig sind
        #[qproperty(i32, aktiv)]
        /// Wie weit alles zusammen ist (0 bis 1), -1 wenn das niemand sagen kann
        #[qproperty(f64, anteil)]
        #[qproperty(bool, kann_rueckgaengig)]
        #[qproperty(QString, rueckgaengig_text)]
        /// Wie viele Aufträge auf ein Laufwerk warten, das gerade weg ist
        #[qproperty(i32, getrennt)]
        /// Der Verlauf für das Fenster „Verlauf“: JSON `{rueck: [...], vor: [...]}`, je `{nummer, text, zeit, ort}`,
        /// das Neueste zuerst
        #[qproperty(QString, journal)]
        /// Was bei fertigen Aufträgen nicht ging, bis es jemand wegklickt: JSON `[{nummer, titel, fehler: [...],
        /// mehr, nochmal}]` (`nochmal`: so viele Dateien lassen sich noch einmal versuchen) oder leer
        #[qproperty(QString, fehler)]
        #[qproperty(bool, kann_wiederholen)]
        #[qproperty(QString, wiederholen_text)]
        /// Die Rückfrage, die gerade dran ist (0: keine), und das Fenster, über dem sie erscheint
        #[qproperty(i32, frage_nummer)]
        #[qproperty(i32, frage_fenster)]
        /// Der Auftrag, der fragt („„a.txt“ nach „Fotos“ kopieren“)
        #[qproperty(QString, frage_titel)]
        #[qproperty(QString, frage_name)]
        #[qproperty(QString, frage_ordner)]
        #[qproperty(QString, frage_quelle)]
        #[qproperty(QString, frage_ziel)]
        #[qproperty(bool, frage_beide_ordner)]
        /// Unter der Regel „Gleiche überspringen“ gefragt, weil der Inhalt anders ist
        #[qproperty(bool, frage_verschieden)]
        /// Es können weitere Fragen kommen: „Für alle“ anbieten
        #[qproperty(bool, frage_mehr)]
        /// So viele Dateien hat das Foto, für das die Antwort gilt; 1 bei einer gewöhnlichen Datei
        #[qproperty(i32, frage_dateien)]
        /// Größer als 0: So viele Einträge verlören beim Verschieben Schlagworte, Sterne oder Kommentare
        #[qproperty(i32, frage_schlagworte)]
        /// Größer als 0: Am Ziel ist zu wenig Platz; so viele Bytes werden gebraucht, so viele sind frei
        #[qproperty(f64, frage_gebraucht)]
        #[qproperty(f64, frage_frei)]
        /// Größe in Bytes (-1 bei Ordnern) und Änderungszeit in ms seit 1970
        #[qproperty(f64, frage_quelle_groesse)]
        #[qproperty(f64, frage_quelle_zeit)]
        #[qproperty(f64, frage_ziel_groesse)]
        #[qproperty(f64, frage_ziel_zeit)]
        /// Symbol und Ersatzsymbol, durch Zeilenumbruch getrennt
        #[qproperty(QString, frage_quelle_symbol)]
        #[qproperty(QString, frage_ziel_symbol)]
        type Auftragsliste = super::AuftragslisteRust;
    }

    impl cxx_qt::Threading for Auftragsliste {}
    impl cxx_qt::Initialize for Auftragsliste {}

    #[auto_cxx_name]
    extern "RustQt" {
        #[qinvokable]
        fn anhalten(self: Pin<&mut Auftragsliste>, kennung: i32, angehalten: bool);
        /// Ein Laufwerk ist weg: nicht bis zum nächsten Mal warten
        #[qinvokable]
        fn jetzt_versuchen(self: &Auftragsliste, kennung: i32);
        /// Was bei einem fertigen Auftrag nicht ging, noch einmal (`nummer` aus `fehler`)
        #[qinvokable]
        fn noch_einmal(self: Pin<&mut Auftragsliste>, nummer: i32);
        /// Einen wartenden Auftrag gleich starten, ohne auf die Übertragung davor zu warten
        #[qinvokable]
        fn sofort(self: Pin<&mut Auftragsliste>, kennung: i32);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Auftragsliste>, kennung: i32);
        #[qinvokable]
        fn alle_abbrechen(self: Pin<&mut Auftragsliste>);
        /// Die Liste dessen, was nicht ging, ist gelesen
        #[qinvokable]
        fn fehler_gelesen(self: Pin<&mut Auftragsliste>);
        /// Einstellung „Nach dem Kopieren nachprüfen“ (gilt für alle Aufträge, die danach kommen)
        #[qinvokable]
        fn nachpruefen_setzen(self: &Auftragsliste, an: bool);
        /// Einstellung „RAW und JPEG zusammenfassen“: Beim Kopieren und Verschieben bleiben sie beisammen
        #[qinvokable]
        fn fotos_setzen(self: &Auftragsliste, an: bool);
        /// Einstellung „Protokoll führen“
        #[qinvokable]
        fn protokoll_setzen(self: &Auftragsliste, an: bool);
        /// Das Protokoll, das Neueste zuerst (höchstens 500 Einträge, die zu `suche` passen), als JSON
        /// [{zeit, text, anzahl, papierkorb, abgebrochen, fehler, dateien: [[von, nach]]}]
        #[qinvokable]
        fn protokoll(self: &Auftragsliste, suche: &QString) -> QString;
        #[qinvokable]
        fn protokoll_leeren(self: &Auftragsliste);
        /// Gibt es für keinen dieser Einträge einen Papierkorb (Arbeitsspeicher, Netz)? Dann fragt „Löschen“ gleich nach
        /// dem endgültigen Löschen.
        #[qinvokable]
        fn papierkorb_fehlt(self: &Auftragsliste, pfade: &QStringList) -> bool;
        /// Die Nummer des Schritts, der diese Einträge in den Papierkorb gelegt hat, für `zuruecknehmen`. 0: Den gibt es
        /// nicht (mehr), -1: ebenso, und mindestens einer liegt wieder an seinem alten Ort.
        #[qinvokable]
        fn wurf_nummer(self: &Auftragsliste, pfade: &QStringList) -> i32;
        /// Die späteren Schritte, die dieselben Dateien berührt haben wie Schritt `nummer` (Texte, JSON-Liste)
        #[qinvokable]
        fn spaeter_beruehrt(self: &Auftragsliste, nummer: i32, rueckgaengig: bool) -> QString;
        /// `entscheidung`: 0 ersetzen, 1 zusammenführen, 2 beide behalten, 3 überspringen, 4 abbrechen
        #[qinvokable]
        fn antworten(self: Pin<&mut Auftragsliste>, nummer: i32, entscheidung: i32, fuer_alle: bool);
    }

    extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &Auftragsliste, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Auftragsliste) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Auftragsliste, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut Auftragsliste>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut Auftragsliste>);
        #[inherit]
        fn index(self: &Auftragsliste, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(self: Pin<&mut Auftragsliste>, top_left: &QModelIndex, bottom_right: &QModelIndex, roles: &QList_i32);
    }
}

// ---- Was zu tun ist ----

/// Ein Auftrag, wie ihn ein Fenster gibt
pub enum Arbeit {
    Uebertragen { quellen: Vec<PathBuf>, ziel: PathBuf, art: Art },
    /// Nur das, was in einem Auftrag davor nicht ging
    NochEinmal { posten: Vec<Gescheitert>, art: Art },
    Umbenennen { pfad: PathBuf, name: String },
    /// Bilder umwandeln (Format, Größe), als Kopie oder anstelle des Originals
    Bilder { quellen: Vec<PathBuf>, wunsch: nex_core::bildwandel::Wunsch },
    /// Bilder um `viertel` Vierteldrehungen im Uhrzeigersinn drehen
    Drehen { quellen: Vec<PathBuf>, viertel: u8 },
    /// Eine umgestellte PDF speichern, anstelle des Originals oder als neue Datei
    Pdf { plan: nex_core::pdf::Plan, ziel: PathBuf, ersetzen: bool, fertig: Fertig },
    /// Neues und Neueres aus dem Ordner `von` nach `nach` (Vergleichsfenster), ohne zu löschen
    Angleichen { von: PathBuf, nach: PathBuf, posten: Vec<nex_core::angleichen::Posten>, fertig: Fertig },
    /// Fotos und Filme von einer Karte oder einem Telefon (`wurzel`) nach Aufnahmedatum in Ordner unter `ziel` holen
    Importieren { wurzel: PathBuf, ziel: PathBuf, posten: Vec<nex_core::fotoimport::Posten>, fertig: Fertig },
    /// Umbenennen in Serie: (vorher, nachher) im selben Ordner, aus der Vorschau
    Serie(Vec<(PathBuf, PathBuf)>),
    /// Ebenso mit Fotos aus mehreren Dateien (nex-core fotogruppe.rs), je Eintrag alle seine Dateien: ganz oder gar nicht
    Fotonamen(Vec<Vec<(PathBuf, PathBuf)>>),
    /// Bestätigte Vorschläge aus den Regeln eines Ordners (nex-core ordnerregeln.rs)
    Regeln { ordner: PathBuf, vorschlaege: Vec<nex_core::ordnerregeln::Vorschlag> },
    NeuerOrdner { ordner: PathBuf, name: String },
    /// Einen Ordner `name` in `ordner` anlegen und die Einträge hineinlegen (ein Schritt für Strg+Z)
    InNeuenOrdner { quellen: Vec<PathBuf>, ordner: PathBuf, name: String },
    NeueDatei { ordner: PathBuf, name: String, vorlage: Option<PathBuf> },
    /// Text oder Bild aus der Zwischenablage als Datei
    AusAblage { ordner: PathBuf, name: String, inhalt: Vec<u8> },
    /// Verknüpfungen auf die Quellen in `ziel`
    Verknuepfen { quellen: Vec<PathBuf>, ziel: PathBuf },
    Wegwerfen(Vec<PathBuf>),
    Loeschen(Vec<PathBuf>),
    /// Einträge des Papierkorbs zurücklegen oder endgültig löschen
    Korb { eintraege: Vec<ImPapierkorb>, zurueck: bool },
    KorbLeeren,
    /// Aus dem Papierkorb eines NAS an den alten Platz (nex-core/src/netzkorb.rs)
    Netzkorb(Vec<PathBuf>),
    /// Strg+Z (`rueckgaengig`) oder Strg+Umschalt+Z
    Umkehren { eintrag: Eintrag, rueckgaengig: bool },
    /// Ein Schlagwort vergeben (`dazu`) oder abnehmen
    Schlagwort { pfade: Vec<PathBuf>, name: String, dazu: bool },
    /// Ein Schlagwort überall im Persönlichen Ordner umbenennen (`neu`) oder entfernen
    SchlagwortUeberall { alt: String, neu: Option<String> },
    /// Ordnern ein eigenes Symbol geben (`None`: wieder das übliche)
    Ordnersymbol { ordner: Vec<PathBuf>, symbol: Option<String> },
    /// Rechte und Gruppe ändern (Eigenschaften, Reiter „Berechtigungen“)
    Rechte { pfade: Vec<PathBuf>, wunsch: nex_core::rechte::Wunsch },
    /// Einträge in ein Archiv `name` im Ordner `ordner` packen
    Packen { quellen: Vec<PathBuf>, ordner: PathBuf, name: String, format: archiv::Format, schutz: Option<archiv::Schutz> },
    /// Archive nach `ordner` entpacken
    Entpacken { archive: Vec<PathBuf>, ordner: PathBuf },
    /// Einträge aus einem Archiv (Pfade durch das Archiv) nach `ziel` kopieren; ohne Ziel nur herausholen, für die
    /// Zwischenablage
    Herausholen { quellen: Vec<PathBuf>, ziel: Option<PathBuf> },
}

/// Womit ein Auftrag beschäftigt ist ([`Arbeit::orte`])
#[derive(Default)]
struct Orte {
    quellen: Vec<PathBuf>,
    ziele: Vec<PathBuf>,
}

impl Orte {
    /// Fehlte dem Auftrag etwas, wenn diese Pfade verschwinden? Ein Ziel darin (der neue Ordner, in den gerade
    /// kopiert wird) oder etwas von dem, was er liest. Dass beide nur im selben Ordner arbeiten, stört nicht.
    fn stoert(&self, pfade: &[PathBuf]) -> bool {
        pfade.iter().any(|p| {
            self.ziele.iter().any(|z| z.starts_with(p))
                || self.quellen.iter().any(|q| q.starts_with(p) || p.starts_with(q))
        })
    }
}

/// Sagt dem Fenster, was aus dem Auftrag wurde; auch dann, wenn er abgebrochen wurde, bevor er drankam
pub struct Fertig(Option<Box<dyn FnOnce(Result<PathBuf, String>) + Send>>);

impl Fertig {
    pub fn neu(f: impl FnOnce(Result<PathBuf, String>) + Send + 'static) -> Self {
        Fertig(Some(Box::new(f)))
    }

    fn melden(mut self, ergebnis: Result<PathBuf, String>) {
        if let Some(f) = self.0.take() {
            f(ergebnis);
        }
    }
}

impl Drop for Fertig {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f(Err(t!("Abgebrochen.").into()));
        }
    }
}

/// Neues an seinem Platz, Ersetztes im Papierkorb: ein Schritt für Strg+Z
fn ersetzt(weg: Vec<nex_core::papierkorb::Weggelegt>, ziele: &[PathBuf]) -> Fuers {
    let mut teile = Vec::new();
    if !weg.is_empty() {
        teile.push(Schritt::Weggeworfen(weg));
    }
    if !ziele.is_empty() {
        teile.push(Schritt::Kopiert(ziele.to_vec()));
    }
    match teile.len() {
        0 => Fuers::Nichts,
        1 => Fuers::Neu(teile.remove(0)),
        _ => Fuers::Neu(Schritt::Folge(teile)),
    }
}

/// Was das Journal nach einem Auftrag bekommt
enum Fuers {
    Nichts,
    Neu(Schritt),
    /// Mit eigenem Text für „Rückgängig: …“
    NeuAls(String, Schritt),
    /// `gegen` hebt auf, was geklappt hat; `rest` ging nicht und bleibt im Verlauf
    Umgekehrt { eintrag: Eintrag, gegen: Option<Schritt>, rest: Option<Schritt>, rueckgaengig: bool },
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn elemente(n: usize, erster: Option<&PathBuf>) -> String {
    match (n, erster) {
        (1, Some(p)) => tf!("„{}“", name(p)),
        (n, _) => tn!(n, "1 Element|{n} Elemente"),
    }
}

impl Arbeit {
    /// Für die Liste der Aufträge
    fn titel(&self) -> String {
        match self {
            Arbeit::Uebertragen { quellen, ziel, art } => {
                let was = elemente(quellen.len(), quellen.first());
                match art {
                    Art::Kopieren => tf!("{was} nach „{}“ kopieren", was, name(ziel)),
                    Art::Verschieben => tf!("{was} nach „{}“ verschieben", was, name(ziel)),
                }
            }
            Arbeit::NochEinmal { posten, art } => {
                let was = elemente(posten.len(), posten.first().map(|p| &p.quelle));
                match art {
                    Art::Kopieren => tf!("{was} noch einmal kopieren", was),
                    Art::Verschieben => tf!("{was} noch einmal verschieben", was),
                }
            }
            Arbeit::Umbenennen { pfad, name: neu } => tf!("„{}“ in „{neu}“ umbenennen", name(pfad), neu),
            Arbeit::Bilder { quellen, .. } => {
                let n = quellen.len();
                match quellen.as_slice() {
                    [eins] => tf!("„{}“ umwandeln", name(eins)),
                    _ => tn!(n, "1 Bild umwandeln|{n} Bilder umwandeln"),
                }
            }
            Arbeit::Drehen { quellen, .. } => tf!("{} drehen", elemente(quellen.len(), quellen.first())),
            Arbeit::Pdf { ziel, .. } => tf!("„{}“ speichern", name(ziel)),
            Arbeit::Angleichen { nach, posten, .. } => {
                let was = elemente(posten.len(), posten.first().map(|p| &p.pfad));
                tf!("{was} beim Abgleichen nach „{}“ kopieren", was, name(nach))
            }
            Arbeit::Importieren { ziel, posten, .. } => {
                let ziel = name(ziel);
                tn!(posten.len(), "1 Datei nach „{ziel}“ importieren|{n} Dateien nach „{ziel}“ importieren", ziel)
            }
            Arbeit::Serie(paare) => {
                let erste = paare.first().map(|(v, _)| v.clone());
                tf!("{} umbenennen", elemente(paare.len(), erste.as_ref()))
            }
            Arbeit::Fotonamen(gruppen) => {
                let erste = gruppen.first().and_then(|g| g.first()).map(|(v, _)| v.clone());
                tf!("{} umbenennen", elemente(gruppen.len(), erste.as_ref()))
            }
            Arbeit::Regeln { ordner, .. } => tf!("„{}“ nach Regeln aufräumen", name(ordner)),
            Arbeit::NeuerOrdner { name, .. } | Arbeit::NeueDatei { name, .. } | Arbeit::AusAblage { name, .. } => {
                tf!("„{name}“ anlegen", name)
            }
            Arbeit::Verknuepfen { quellen, ziel } => {
                tf!("{} in „{}“ verknüpfen", elemente(quellen.len(), quellen.first()), name(ziel))
            }
            Arbeit::InNeuenOrdner { quellen, name, .. } => {
                tf!("{} in den neuen Ordner „{name}“ verschieben", elemente(quellen.len(), quellen.first()), name)
            }
            Arbeit::Wegwerfen(p) => tf!("{} in den Papierkorb legen", elemente(p.len(), p.first())),
            Arbeit::Loeschen(p) => tf!("{} endgültig löschen", elemente(p.len(), p.first())),
            Arbeit::Netzkorb(p) => tf!("{} zurücklegen", elemente(p.len(), p.first())),
            Arbeit::Korb { eintraege, zurueck } => {
                let n = eintraege.len();
                let was = if n == 1 { tf!("„{}“", eintraege[0].name.to_string_lossy()) } else { elemente(n, None) };
                if *zurueck {
                    tf!("{} zurücklegen", was)
                } else {
                    tf!("{} endgültig löschen", was)
                }
            }
            Arbeit::KorbLeeren => t!("Papierkorb leeren").into(),
            Arbeit::Umkehren { eintrag, rueckgaengig: true } => tf!("Rückgängig: {}", eintrag.text),
            Arbeit::Umkehren { eintrag, rueckgaengig: false } => tf!("Wiederholen: {}", eintrag.text),
            Arbeit::Schlagwort { pfade, name, dazu: true } => {
                tf!("{} das Schlagwort „{name}“ geben", elemente(pfade.len(), pfade.first()), name)
            }
            Arbeit::Schlagwort { pfade, name, dazu: false } => {
                tf!("{} das Schlagwort „{name}“ nehmen", elemente(pfade.len(), pfade.first()), name)
            }
            Arbeit::SchlagwortUeberall { alt, neu: Some(neu) } => {
                tf!("Schlagwort „{alt}“ in „{neu}“ umbenennen", alt, neu)
            }
            Arbeit::SchlagwortUeberall { alt, neu: None } => tf!("Schlagwort „{alt}“ überall entfernen", alt),
            Arbeit::Ordnersymbol { ordner, .. } => tf!("Symbol von {} ändern", elemente(ordner.len(), ordner.first())),
            Arbeit::Rechte { pfade, .. } => tf!("Rechte von {} ändern", elemente(pfade.len(), pfade.first())),
            Arbeit::Packen { quellen, name, .. } => {
                tf!("{} zu „{name}“ komprimieren", elemente(quellen.len(), quellen.first()), name)
            }
            Arbeit::Entpacken { archive, ordner } => {
                tf!("{} nach „{}“ entpacken", elemente(archive.len(), archive.first()), name(ordner))
            }
            Arbeit::Herausholen { quellen, ziel: Some(ziel) } => {
                tf!("{} aus dem Archiv nach „{}“ kopieren", elemente(quellen.len(), quellen.first()), name(ziel))
            }
            Arbeit::Herausholen { quellen, ziel: None } => {
                tf!("{} aus dem Archiv holen", elemente(quellen.len(), quellen.first()))
            }
        }
    }

    /// Bringt es Dateien von einem Ort an einen anderen?
    fn uebertraegt(&self) -> bool {
        matches!(
            self,
            Arbeit::Uebertragen { .. } | Arbeit::NochEinmal { .. } | Arbeit::Angleichen { .. } | Arbeit::Importieren { .. } | Arbeit::InNeuenOrdner { .. } | Arbeit::Herausholen { .. } | Arbeit::Umkehren { .. } | Arbeit::Regeln { .. }
        )
    }

    /// Wie das, was dabei nicht ging, noch einmal zu versuchen ist. Aus Archiven nicht: Was herauskam, ist dann weg.
    fn art(&self) -> Option<Art> {
        match self {
            Arbeit::Uebertragen { art, .. } | Arbeit::NochEinmal { art, .. } => Some(*art),
            Arbeit::Angleichen { .. } => Some(Art::Kopieren),
            Arbeit::InNeuenOrdner { .. } => Some(Art::Verschieben),
            _ => None,
        }
    }

    /// Woraus es nimmt und wohin es schreibt, damit ihm Strg+Z nicht dazwischenkommt. Das Umkehren selbst steht nicht dabei,
    /// das wartet ohnehin aufeinander.
    fn orte(&self) -> Orte {
        let paare = |p: &[(PathBuf, PathBuf)]| p.iter().flat_map(|(v, n)| [v.clone(), n.clone()]).collect::<Vec<_>>();
        let (quellen, ziele) = match self {
            Arbeit::Uebertragen { quellen, ziel, .. }
            | Arbeit::Verknuepfen { quellen, ziel }
            | Arbeit::Packen { quellen, ordner: ziel, .. }
            | Arbeit::Entpacken { archive: quellen, ordner: ziel }
            | Arbeit::InNeuenOrdner { quellen, ordner: ziel, .. } => (quellen.clone(), vec![ziel.clone()]),
            Arbeit::NochEinmal { posten, .. } => {
                (posten.iter().map(|p| p.quelle.clone()).collect(), posten.iter().map(|p| p.ziel.clone()).collect())
            }
            Arbeit::Angleichen { von, nach, .. } => (vec![von.clone()], vec![nach.clone()]),
            Arbeit::Importieren { ziel, .. } | Arbeit::Pdf { ziel, .. } => (Vec::new(), vec![ziel.clone()]),
            Arbeit::Herausholen { ziel, .. } => (Vec::new(), ziel.iter().cloned().collect()),
            Arbeit::NeuerOrdner { ordner, .. } | Arbeit::NeueDatei { ordner, .. } | Arbeit::AusAblage { ordner, .. } => {
                (Vec::new(), vec![ordner.clone()])
            }
            Arbeit::Regeln { ordner, vorschlaege } => {
                (vec![ordner.clone()], vorschlaege.iter().filter(|v| !v.ziel.is_empty()).map(|v| PathBuf::from(&v.ziel)).collect())
            }
            Arbeit::Bilder { quellen: p, .. }
            | Arbeit::Drehen { quellen: p, .. }
            | Arbeit::Wegwerfen(p)
            | Arbeit::Loeschen(p)
            | Arbeit::Ordnersymbol { ordner: p, .. }
            | Arbeit::Schlagwort { pfade: p, .. }
            | Arbeit::Rechte { pfade: p, .. } => (p.clone(), Vec::new()),
            Arbeit::Umbenennen { pfad, .. } => (vec![pfad.clone()], Vec::new()),
            Arbeit::Serie(p) => (paare(p), Vec::new()),
            Arbeit::Fotonamen(g) => (g.iter().flat_map(|p| paare(p)).collect(), Vec::new()),
            Arbeit::Korb { .. }
            | Arbeit::KorbLeeren
            | Arbeit::Netzkorb(_)
            | Arbeit::Umkehren { .. }
            | Arbeit::SchlagwortUeberall { .. } => Default::default(),
        };
        Orte { quellen, ziele }
    }

    /// Muss es kopieren? Dann wartet es, bis die Übertragungen davor fertig sind.
    fn schwer(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let geraet = |p: &Path| std::fs::symlink_metadata(p).ok().map(|d| d.dev());
        match self {
            Arbeit::Uebertragen { art: Art::Kopieren, .. }
            | Arbeit::Packen { .. }
            | Arbeit::Entpacken { .. }
            | Arbeit::Herausholen { .. } => true,
            Arbeit::Bilder { .. } | Arbeit::Angleichen { .. } | Arbeit::Importieren { .. } | Arbeit::NochEinmal { .. } => true,
            // Wer im PDF-Fenster speichert, wartet nicht auf eine große Kopie davor
            Arbeit::Pdf { .. } => false,
            Arbeit::Uebertragen { quellen, ziel, art: Art::Verschieben } => {
                let ziel = geraet(ziel);
                quellen.iter().any(|q| geraet(q) != ziel)
            }
            Arbeit::Umkehren { eintrag, .. } => eintrag.schritt.schwer(),
            Arbeit::Regeln { ordner, vorschlaege } => {
                let hier = geraet(ordner);
                vorschlaege.iter().filter(|v| !v.ziel.is_empty()).any(|v| {
                    Path::new(&v.ziel).ancestors().skip(1).find(|o| o.exists()).and_then(geraet) != hier
                })
            }
            _ => false,
        }
    }

    fn ausfuehren(mut self, steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand), fragen: &mut Fragen) -> (Bericht, Fuers) {
        if crate::apfel::verboten(&mut self) {
            let fehler = vec![sprache::t(nex_core::apfel::NUR_LESEN).into()];
            return (Bericht { fehler, ..Default::default() }, Fuers::Nichts);
        }
        match self {
            Arbeit::Uebertragen { quellen, ziel, art } => {
                let b = dateiop::uebertragen_mit(&quellen, &ziel, art, steuerung, melden, fragen);
                let fuers = Schritt::aus_uebertragung(&b, art).map_or(Fuers::Nichts, Fuers::Neu);
                (b, fuers)
            }
            Arbeit::NochEinmal { posten, art } => {
                let b = dateiop::noch_einmal(&posten, art, steuerung, melden, fragen);
                let fuers = Schritt::aus_uebertragung(&b, art).map_or(Fuers::Nichts, Fuers::Neu);
                (b, fuers)
            }
            Arbeit::Bilder { quellen, wunsch } => {
                let werkzeug = nex_core::bildwandel::Werkzeug {
                    abmessen: &crate::bild::abmessen,
                    wandeln: &crate::bild::wandeln,
                    schreibbar: crate::bild::schreibbar(),
                };
                let (b, weg) = nex_core::bildwandel::umwandeln(&quellen, &wunsch, &werkzeug, None, steuerung, melden);
                let fuers = ersetzt(weg, &b.ziele);
                (b, fuers)
            }
            Arbeit::Drehen { quellen, viertel } => {
                let werkzeug = nex_core::drehen::Werkzeug { schreiben: &crate::bild::drehen, gleich: &crate::bild::gedreht };
                let (b, gedreht, neu) = nex_core::drehen::drehen(&quellen, viertel, &werkzeug, None, steuerung, melden);
                crate::bild::erneuern(&b.ziele, false);
                let (weg, ziele): (Vec<_>, Vec<_>) = neu.into_iter().unzip();
                let mut teile = Vec::new();
                if !weg.is_empty() {
                    teile.extend([Schritt::Weggeworfen(weg), Schritt::Kopiert(ziele)]);
                }
                if !gedreht.is_empty() {
                    teile.push(Schritt::Gedreht(gedreht));
                }
                (b, Schritt::folge(teile).map_or(Fuers::Nichts, Fuers::Neu))
            }
            Arbeit::Pdf { plan, ziel, ersetzen, fertig } => {
                let (b, weg) = nex_core::pdf::speichern(&plan, &ziel, ersetzen, None, steuerung);
                let fuers = ersetzt(weg, &b.ziele);
                fertig.melden(match (b.ziele.first(), b.fehler.first()) {
                    (Some(p), _) => Ok(p.clone()),
                    (None, Some(f)) => Err(f.clone()),
                    (None, None) => Err(t!("Abgebrochen.").into()),
                });
                (b, fuers)
            }
            Arbeit::Angleichen { von, nach, posten, fertig } => {
                let b = nex_core::angleichen::ausfuehren(&von, &nach, &posten, steuerung, melden);
                let fuers = Schritt::aus_uebertragung(&b, Art::Kopieren).map_or(Fuers::Nichts, Fuers::Neu);
                fertig.melden(Ok(nach));
                (b, fuers)
            }
            Arbeit::Importieren { wurzel, ziel, posten, fertig } => {
                let merkdatei = nex_core::fotoimport::merkdatei();
                let (b, geholt) = nex_core::fotoimport::ausfuehren(&wurzel, &ziel, &posten, merkdatei.as_deref(), steuerung, melden);
                fertig.melden(match b.fehler.as_slice() {
                    [] if b.abgebrochen => {
                        let da = sprache::zahl(geholt.kopien.len() as u64);
                        let alle = sprache::zahl(posten.len() as u64);
                        Err(tf!("Abgebrochen, {} von {} Dateien sind da.", da, alle))
                    }
                    [] => Ok(ziel),
                    [fehler] => Err(fehler.clone()),
                    [fehler, rest @ ..] => Err(tf!("{fehler} (und {} weitere)", fehler, rest.len())),
                });
                let fuers = if geholt.kopien.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Importiert(geholt)) };
                (b, fuers)
            }
            Arbeit::Serie(paare) => {
                let b = nex_core::serienname::ausfuehren(&paare);
                let geklappt: Vec<_> = b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).collect();
                let fuers = if geklappt.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Serie(geklappt)) };
                (b, fuers)
            }
            Arbeit::Fotonamen(gruppen) => {
                let b = nex_core::fotogruppe::umbenennen(&gruppen);
                let geklappt: Vec<_> = b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).collect();
                let fuers = if geklappt.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Serie(geklappt)) };
                (b, fuers)
            }
            Arbeit::Umbenennen { pfad, name } => {
                let b = dateiop::umbenennen(&pfad, &name);
                let fuers = match (b.quellen.first(), b.ziele.first()) {
                    (Some(v), Some(n)) => Fuers::Neu(Schritt::Umbenannt { vorher: v.clone(), nachher: n.clone() }),
                    _ => Fuers::Nichts,
                };
                (b, fuers)
            }
            Arbeit::Regeln { ordner, vorschlaege } => {
                let e = nex_core::ordnerregeln::ausfuehren(&vorschlaege, None, steuerung, melden);
                crate::ordnerregeln::merken(&ordner.to_string_lossy(), e.erledigt);
                let text = tf!("Aufräumen von „{}“", name(&ordner));
                (e.bericht, e.schritt.map_or(Fuers::Nichts, |s| Fuers::NeuAls(text, s)))
            }
            Arbeit::NeuerOrdner { ordner, name } => {
                let b = dateiop::neuer_ordner(&ordner, &name);
                let fuers = b.ziele.first().map_or(Fuers::Nichts, |o| Fuers::Neu(Schritt::Angelegt(o.clone())));
                (b, fuers)
            }
            Arbeit::InNeuenOrdner { quellen, ordner, name } => {
                let mut b = dateiop::neuer_ordner(&ordner, &name);
                let Some(neu) = b.ziele.first().cloned() else { return (b, Fuers::Nichts) };
                let v = dateiop::uebertragen_mit(&quellen, &neu, Art::Verschieben, steuerung, melden, fragen);
                // Zurück heißt: erst die Einträge zurück, dann den leeren Ordner weg (Folge kehrt rückwärts um)
                let mut teile = vec![Schritt::Angelegt(neu.clone())];
                teile.extend(Schritt::aus_uebertragung(&v, Art::Verschieben));
                // Ausgewählt wird danach der neue Ordner, nicht was darin liegt
                b.anhaengen(v);
                b.ziele = vec![neu];
                (b, Fuers::Neu(Schritt::Folge(teile)))
            }
            Arbeit::NeueDatei { ordner, name, vorlage } => {
                let b = dateiop::neue_datei(&ordner, &name, vorlage.as_deref());
                let fuers = b.ziele.first().map_or(Fuers::Nichts, |o| Fuers::Neu(Schritt::Angelegt(o.clone())));
                (b, fuers)
            }
            Arbeit::AusAblage { ordner, name, inhalt } => {
                let b = dateiop::datei_mit_inhalt(&ordner, &name, &inhalt);
                let fuers = b.ziele.first().map_or(Fuers::Nichts, |o| Fuers::Neu(Schritt::Angelegt(o.clone())));
                (b, fuers)
            }
            Arbeit::Verknuepfen { quellen, ziel } => {
                let b = dateiop::verknuepfen(&quellen, &ziel);
                let fuers = if b.ziele.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Verknuepft(b.ziele.clone())) };
                (b, fuers)
            }
            Arbeit::Wegwerfen(pfade) => {
                let b = dateiop::wegwerfen(&pfade);
                let fuers = if b.weggelegt.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Weggeworfen(b.weggelegt.clone())) };
                (b, fuers)
            }
            Arbeit::Loeschen(pfade) => (dateiop::loeschen(&pfade), Fuers::Nichts),
            Arbeit::Korb { eintraege, zurueck } => {
                let b = papierkorb_arbeit(&eintraege, zurueck);
                let fuers = if zurueck && !b.ziele.is_empty() { Fuers::Neu(Schritt::Zurueckgelegt(b.ziele.clone())) } else { Fuers::Nichts };
                (b, fuers)
            }
            Arbeit::Netzkorb(pfade) => {
                let b = nex_core::netzkorb::zuruecklegen(&pfade, steuerung, melden);
                let fuers = Schritt::aus_uebertragung(&b, Art::Verschieben).map_or(Fuers::Nichts, Fuers::Neu);
                (b, fuers)
            }
            Arbeit::KorbLeeren => (papierkorb_arbeit(&papierkorb::inhalt(), false), Fuers::Nichts),
            Arbeit::Umkehren { eintrag, rueckgaengig } => {
                let u = eintrag.schritt.umkehren(None, steuerung, melden);
                crate::bild::erneuern(&eintrag.schritt.pfade(), true);
                (u.bericht, Fuers::Umgekehrt { eintrag, gegen: u.gegen, rest: u.rest, rueckgaengig })
            }
            Arbeit::Schlagwort { pfade, name, dazu } => {
                let (b, aenderungen) = schlagworte::vergeben(&pfade, &name, dazu);
                let fuers = if aenderungen.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Beschlagwortet(aenderungen)) };
                (b, fuers)
            }
            Arbeit::Rechte { pfade, wunsch } => {
                let (plan, fehler) = nex_core::rechte::planen(&pfade, &wunsch);
                let (mut b, geklappt) = nex_core::rechte::anwenden(&plan, false);
                b.fehler.splice(0..0, fehler);
                let fuers = if geklappt.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Rechte(geklappt)) };
                (b, fuers)
            }
            Arbeit::Ordnersymbol { ordner, symbol } => {
                let (mut b, hin) = ordnersymbol::setzen_alle(&ordner, symbol.as_deref());
                b.ziele = ordner;
                let fuers = if hin.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Symbol(hin)) };
                (b, fuers)
            }
            Arbeit::Packen { quellen, ordner, name, format, schutz } => {
                let b = archiv::packen(&quellen, &ordner, &name, format, schutz.as_ref(), steuerung, melden);
                let fuers = b.ziele.first().map_or(Fuers::Nichts, |a| Fuers::Neu(Schritt::Gepackt(a.clone())));
                (b, fuers)
            }
            Arbeit::Entpacken { archive, ordner } => {
                let mut b = Bericht::default();
                for a in &archive {
                    if b.abgebrochen {
                        break;
                    }
                    b.anhaengen(archiv::entpacken(a, &ordner, steuerung, melden));
                }
                let fuers = if b.ziele.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Entpackt(b.ziele.clone())) };
                (b, fuers)
            }
            Arbeit::Herausholen { quellen, ziel } => {
                let echte = match archivordner::bereitstellen(&quellen, archivordner::Zweck::Kopie, steuerung, melden) {
                    Ok(e) => e,
                    Err(f) => {
                        let abgebrochen = steuerung.abgebrochen();
                        let fehler = if abgebrochen { Vec::new() } else { vec![f] };
                        return (Bericht { abgebrochen, fehler, ..Default::default() }, Fuers::Nichts);
                    }
                };
                let Some(ziel) = ziel else {
                    let b = Bericht { erledigt: echte.len(), ziele: echte, ..Default::default() };
                    return (b, Fuers::Nichts);
                };
                // Weiter wie beim Kopieren, mit Rückfragen und Rückgängig
                Arbeit::Uebertragen { quellen: echte, ziel, art: Art::Kopieren }.ausfuehren(steuerung, melden, fragen)
            }
            Arbeit::SchlagwortUeberall { alt, neu } => {
                // Alles, was es trägt, frisch aus dem Persönlichen Ordner (auch Verstecktes)
                let heim = dirs_heim();
                let anfrage = suche::Anfrage::neu(&format!("#\"{alt}\"")).expect("nicht leer");
                let pfade: Vec<PathBuf> = suche::verzeichnis(&heim, std::time::Duration::ZERO)
                    .suchen(&anfrage, &heim, true, usize::MAX)
                    .into_iter()
                    .map(|t| t.pfad)
                    .collect();
                let (mut b, aenderungen) = schlagworte::bearbeiten(&pfade, |vorher| {
                    let mut nachher: Vec<String> = Vec::new();
                    for s in vorher {
                        let s = if *s == alt { neu.clone() } else { Some(s.clone()) };
                        if let Some(s) = s.filter(|s| !nachher.contains(s)) {
                            nachher.push(s);
                        }
                    }
                    nachher
                });
                // Nichts davon soll im offenen Ordner ausgewählt werden
                b.ziele.clear();
                let fuers = if aenderungen.is_empty() { Fuers::Nichts } else { Fuers::Neu(Schritt::Beschlagwortet(aenderungen)) };
                (b, fuers)
            }
        }
    }
}

/// Zurücklegen oder endgültig löschen, als Bericht wie bei den anderen Dateioperationen
fn papierkorb_arbeit(eintraege: &[ImPapierkorb], zurueck: bool) -> Bericht {
    let mut bericht = Bericht::default();
    for e in eintraege {
        let ergebnis = if zurueck { papierkorb::zuruecklegen(e).map(Some) } else { papierkorb::endgueltig(e).map(|_| None) };
        match ergebnis {
            Ok(ziel) => {
                bericht.erledigt += 1;
                bericht.ziele.extend(ziel);
            }
            Err(f) if f.kind() == std::io::ErrorKind::AlreadyExists => bericht.fehler.push(f.to_string()),
            Err(f) => bericht.fehler.push(tf!("„{}“: {}", e.name.to_string_lossy(), dateiop::fehlertext(&f))),
        }
    }
    bericht
}

/// Ein Satz für die Statuszeile: was geklappt hat, ob abgebrochen wurde, und der erste Fehler.
fn berichtstext(b: &Bericht, erfolg: String) -> String {
    let ok = if b.erledigt > 0 || b.nicht_ersetzt > 0 { erfolg } else { String::new() };
    let halt = if b.abgebrochen { t!("Abgebrochen.") } else { "" };
    let fehler = match b.fehler.as_slice() {
        [] => String::new(),
        [f] => tf!("Fehler: {f}", f),
        [f, rest @ ..] => tf!("Fehler: {f} (und {} weitere)", f, rest.len()),
    };
    let text = [halt, ok.as_str(), fehler.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        t!("Nichts zu tun.").into()
    } else {
        text
    }
}

// ---- Die Schlange ----

struct Auftrag {
    kennung: i32,
    titel: String,
    steuerung: Arc<Steuerung>,
    stand: Stand,
    laeuft: bool,
    /// Übertragung: läuft nacheinander mit den anderen
    schwer: bool,
    orte: Orte,
    /// Getan, nur noch nicht aus der Liste genommen
    fertig: bool,
    gestartet: Option<Instant>,
    /// Geschwindigkeit und ihr Verlauf
    messer: Tempomesser,
}

/// Wartet in der Schlange: der Auftrag und wem es danach zu melden ist
struct Wartend {
    kennung: i32,
    arbeit: Arbeit,
    steuerung: Arc<Steuerung>,
    fenster: Option<Besitzer>,
    ablage_leeren: bool,
}

/// Strg+Z, während noch ein Schritt umgekehrt wird. Erst wenn der ganz fertig ist, darf der nächste beginnen: Sonst
/// verschwände etwa der neue Ordner, aus dem die Dateien gerade erst zurückwandern.
struct Umkehrwunsch {
    /// Welcher Schritt; ohne: der jüngste, der dann da ist
    nummer: Option<u64>,
    rueckgaengig: bool,
    fenster: Option<Besitzer>,
}

/// Was aus Strg+Z oder Strg+Umschalt+Z wird
#[derive(Debug, PartialEq, Eq)]
pub enum Umkehrbar {
    /// Läuft oder kommt gleich dran
    Ja,
    /// Es gibt keinen Schritt (mehr)
    Nichts,
    /// Ein laufender Auftrag braucht noch, was der Schritt wegnähme; der Satz sagt, welcher
    Gesperrt(String),
}

/// Wie es nach dem Umkehren eines Schritts weitergeht
enum Danach {
    Nichts,
    Umkehren(Eintrag, Umkehrwunsch),
    Gesperrt(Option<Besitzer>, String),
}

/// Das Fenster, das einen Auftrag gab, seine Nummer und der Stand der Auswahl dabei (Ordnermodell::beruehrt)
pub type Besitzer = (CxxQtThread<Ordnermodell>, i32, i32);

/// Eine offene Rückfrage; der fragende Thread wartet, bis `antwort` da ist
struct Frage {
    nummer: i32,
    kennung: i32,
    fenster: i32,
    titel: String,
    quelle: PathBuf,
    ziel: PathBuf,
    beide_ordner: bool,
    verschieden: bool,
    mehr: bool,
    dateien: usize,
    schlagworte: usize,
    platz: Option<(u64, u64)>,
    antwort: Option<(Entscheidung, bool)>,
}

/// Was bei einem fertigen Auftrag nicht ging
struct Misslungen {
    kennung: i32,
    titel: String,
    /// Je Eintrag ein Satz
    fehler: Vec<String>,
    /// Was sich davon noch einmal versuchen lässt
    posten: Vec<Gescheitert>,
    art: Art,
    fenster: Option<Besitzer>,
}

#[derive(Default)]
struct Zustand {
    auftraege: Vec<Auftrag>,
    wartend: VecDeque<Wartend>,
    journal: Journal,
    /// Ein Schritt wird gerade umgekehrt (`true`: rückgängig, `false`: wiederholt); was danach kommt, wartet in
    /// `umkehrungen`
    kehrt_um: Option<bool>,
    umkehrungen: VecDeque<Umkehrwunsch>,
    naechste: i32,
    anzeige: Option<CxxQtThread<qobject::Auftragsliste>>,
    fragen: Vec<Frage>,
    naechste_frage: i32,
    /// Je Auftrag, bei dem etwas nicht ging, bis jemand es wegklickt
    fehler: Vec<Misslungen>,
    /// Langes, das fertig ist und noch nicht gemeldet
    bescheide: Vec<wach::Fertig>,
}

static ZUSTAND: LazyLock<(Mutex<Zustand>, Condvar)> = LazyLock::new(Default::default);

/// Kopien zurücklesen und vergleichen (Einstellung)
static NACHPRUEFEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// RAW und JPEG als ein Foto (Einstellung)
static FOTOS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn zustand() -> std::sync::MutexGuard<'static, Zustand> {
    ZUSTAND.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Gibt einen Auftrag. `fenster` bekommt danach Meldung und Auswahl; `ablage_leeren` leert die Zwischenablage, wenn
/// alles geklappt hat (nach Ausschneiden und Einfügen).
pub fn einreihen(arbeit: Arbeit, fenster: Option<Besitzer>, ablage_leeren: bool) {
    let schwer = arbeit.schwer();
    let steuerung = Arc::new(Steuerung::default());
    // Bis der Auftrag drankommt, kann ein Laufwerk schon weg sein
    let _ = steuerung.einhaengungen.set(nex_core::verbindung::einhaengungen_jetzt());
    steuerung.nachpruefen.store(NACHPRUEFEN.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
    steuerung.fotos.store(FOTOS.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
    let mut z = zustand();
    z.naechste += 1;
    let kennung = z.naechste;
    z.auftraege.push(Auftrag {
        kennung,
        titel: arbeit.titel(),
        steuerung: steuerung.clone(),
        stand: Stand::default(),
        laeuft: !schwer,
        schwer,
        orte: arbeit.orte(),
        fertig: false,
        gestartet: (!schwer).then(Instant::now),
        messer: Tempomesser::default(),
    });
    let wartend = Wartend { kennung, arbeit, steuerung, fenster, ablage_leeren };
    if schwer {
        z.wartend.push_back(wartend);
        weiterreichen(&mut z);
    } else {
        thread::spawn(move || erledigen(wartend));
    }
    anzeigen(&z);
}

/// Strg+Z (`rueckgaengig`) oder Strg+Umschalt+Z
pub fn umkehren(rueckgaengig: bool, fenster: Besitzer) -> Umkehrbar {
    umkehren_wunsch(Umkehrwunsch { nummer: None, rueckgaengig, fenster: Some(fenster) })
}

/// Kehrt gleich um oder, solange noch ein anderer Schritt dabei ist, danach. Braucht ein laufender Auftrag noch, was der
/// Schritt wegnähme, geschieht nichts.
fn umkehren_wunsch(mut w: Umkehrwunsch) -> Umkehrbar {
    let eintrag = {
        let mut z = zustand();
        let danach = z.kehrt_um.is_some();
        if danach {
            let Some(nummer) = z.spaeter_umkehren(w.nummer, w.rueckgaengig) else { return Umkehrbar::Nichts };
            w.nummer = nummer;
        }
        // Gibt es den Schritt erst nach dem Umkehren davor, wird dann geprüft
        if let Some(satz) = z.gesperrt(&w).filter(|_| !danach || w.nummer.is_some()) {
            return Umkehrbar::Gesperrt(satz);
        }
        if danach {
            z.umkehrungen.push_back(w);
            return Umkehrbar::Ja;
        }
        let Some(e) = z.umkehrung_nehmen(&w) else { return Umkehrbar::Nichts };
        z.kehrt_um = Some(w.rueckgaengig);
        anzeigen(&z);
        e
    };
    einreihen(Arbeit::Umkehren { eintrag, rueckgaengig: w.rueckgaengig }, w.fenster, false);
    Umkehrbar::Ja
}

impl Zustand {
    fn umkehrung_nehmen(&mut self, w: &Umkehrwunsch) -> Option<Eintrag> {
        match w.nummer {
            Some(n) => self.journal.nehmen(n, w.rueckgaengig),
            None if w.rueckgaengig => self.journal.rueckgaengig_nehmen(),
            None => self.journal.wiederholen_nehmen(),
        }
    }

    /// Kopiert etwa noch jemand in den Ordner, den dieser Schritt wegnähme? Dann der Satz dazu.
    fn gesperrt(&self, w: &Umkehrwunsch) -> Option<String> {
        let stapel = self.journal.stapel(w.rueckgaengig);
        let eintrag = match w.nummer {
            Some(n) => stapel.iter().find(|e| e.nummer == n),
            None => stapel.last(),
        }?;
        let pfade = eintrag.schritt.nimmt_weg(w.rueckgaengig);
        let a = self.auftraege.iter().find(|a| !a.fertig && a.orte.stoert(&pfade))?;
        let titel = &a.titel;
        Some(tf!("Das geht erst, wenn dieser Auftrag fertig ist: {titel}", titel))
    }

    /// Welcher Schritt dran ist, wenn alle Wünsche davor erfüllt sind. Schon jetzt festgelegt, damit nicht etwas
    /// dazwischenkommt, das erst nach dem Tastendruck geschah. `Some(None)`: Es gibt ihn erst nach dem Umkehren davor
    /// (Wiederholen gleich nach Rückgängig). `None`: Es gibt keinen.
    fn spaeter_umkehren(&self, nummer: Option<u64>, rueckgaengig: bool) -> Option<Option<u64>> {
        let vergeben = |n: u64| self.umkehrungen.iter().any(|u| u.nummer == Some(n));
        let mut frei = self.journal.stapel(rueckgaengig).iter().rev().map(|e| e.nummer).filter(|n| !vergeben(*n));
        if let Some(n) = nummer {
            return frei.any(|f| f == n).then_some(nummer);
        }
        // Was gerade in die andere Richtung geht oder gehen soll, legt hier noch einen Schritt obenauf
        let kommt = usize::from(self.kehrt_um == Some(!rueckgaengig))
            + self.umkehrungen.iter().filter(|u| u.rueckgaengig != rueckgaengig).count();
        let darauf = self.umkehrungen.iter().filter(|u| u.rueckgaengig == rueckgaengig && u.nummer.is_none()).count();
        if kommt > darauf {
            return Some(None);
        }
        frei.next().map(Some)
    }

    /// Ein Schritt ist umgekehrt: der nächste gewünschte. Ging es nicht `glatt`, verfallen die übrigen, denn sie zählten
    /// darauf.
    fn naechste_umkehrung(&mut self, glatt: bool) -> Danach {
        if !glatt {
            self.umkehrungen.clear();
        }
        while let Some(w) = self.umkehrungen.pop_front() {
            // Seit dem Tastendruck kann ein Auftrag dazugekommen sein
            if let Some(satz) = self.gesperrt(&w) {
                self.umkehrungen.clear();
                self.kehrt_um = None;
                return Danach::Gesperrt(w.fenster, satz);
            }
            if let Some(e) = self.umkehrung_nehmen(&w) {
                self.kehrt_um = Some(w.rueckgaengig);
                return Danach::Umkehren(e, w);
            }
        }
        self.kehrt_um = None;
        Danach::Nichts
    }
}

/// Startet die nächste wartende Übertragung, wenn gerade keine andere arbeitet; eine angehaltene zählt nicht.
/// Unter der Sperre aufrufen, nach allem, was den Platz frei machen kann.
fn weiterreichen(z: &mut Zustand) {
    let belegt = z
        .auftraege
        .iter()
        .any(|a| a.schwer && a.laeuft && !a.steuerung.pause.load(std::sync::atomic::Ordering::Relaxed));
    if !belegt {
        if let Some(w) = z.wartend.pop_front() {
            starten(z, w);
        }
    }
}

/// Lässt einen wartenden Auftrag laufen, in einem eigenen Thread
fn starten(z: &mut Zustand, w: Wartend) {
    if let Some(a) = z.auftraege.iter_mut().find(|a| a.kennung == w.kennung) {
        a.laeuft = true;
        a.gestartet = Some(Instant::now());
    }
    anzeigen(z);
    thread::spawn(move || erledigen(w));
}

/// Nimmt einen Auftrag aus der Schlange und startet ihn gleich (auch, damit ein abgebrochener nicht wartet)
fn vorziehen(z: &mut Zustand, kennung: i32) {
    if let Some(i) = z.wartend.iter().position(|w| w.kennung == kennung) {
        if let Some(w) = z.wartend.remove(i) {
            starten(z, w);
        }
    }
}

fn erledigen(w: Wartend) {
    let Wartend { kennung, arbeit, steuerung, fenster, ablage_leeren } = w;
    let titel = arbeit.titel();
    // Was danach nicht mehr ausgeschnitten sein soll
    let ausgeschnitten = match &arbeit {
        Arbeit::Uebertragen { quellen, .. } if ablage_leeren => quellen.clone(),
        _ => Vec::new(),
    };
    // Aus dem Archiv für die Zwischenablage: was herauskam, kommt dorthin
    let zur_ablage = matches!(arbeit, Arbeit::Herausholen { ziel: None, .. });
    let am_korb = matches!(arbeit, Arbeit::Korb { .. } | Arbeit::KorbLeeren);
    // Beim Übertragen zählt jede einzelne Datei, die nicht mitkam; sonst reicht für eine die Statuszeile
    let ab = if arbeit.uebertraegt() { 1 } else { 2 };
    let art = arbeit.art();
    let (mut bericht, erfolg, fuers) = if steuerung.abgebrochen() {
        // Abgebrochen, bevor es losging
        let b = Bericht { abgebrochen: true, ..Default::default() };
        let fuers = match arbeit {
            Arbeit::Umkehren { eintrag, rueckgaengig } => {
                let rest = Some(eintrag.schritt.clone());
                Fuers::Umgekehrt { eintrag, gegen: None, rest, rueckgaengig }
            }
            _ => Fuers::Nichts,
        };
        (b, String::new(), fuers)
    } else {
        let melden = |s: &Stand| {
            let mut z = zustand();
            if let Some(a) = z.auftraege.iter_mut().find(|a| a.kennung == kennung) {
                // Die Zeit ohne Laufwerk soll nicht als Einbruch im Verlauf stehen
                if a.stand.weg.is_some() != s.weg.is_some() {
                    a.messer.neu_ansetzen();
                }
                a.stand = s.clone();
                if let Some(t) = a.gestartet.filter(|_| s.weg.is_none()) {
                    a.messer.messen(t.elapsed().as_secs_f64(), s.bytes, s.gesamt);
                }
            }
            anzeigen(&z);
        };
        let fenster_nummer = fenster.as_ref().map_or(0, |f| f.1);
        let mut fragen = |k: &Konflikt| fragen_und_warten(kennung, fenster_nummer, &titel, &steuerung, k);
        let probe = Probe::von(&arbeit);
        let wohin = match &arbeit {
            Arbeit::Uebertragen { quellen, ziel, .. } if quellen.iter().any(|q| q.parent() != Some(ziel)) => Some(ziel.clone()),
            Arbeit::Herausholen { ziel, .. } => ziel.clone(),
            _ => None,
        };
        // Was endgültig weg soll, steht nicht im Bericht
        let geloescht = match &arbeit {
            Arbeit::Loeschen(p) => p.clone(),
            Arbeit::Korb { eintraege, zurueck: false } => eintraege.iter().map(|e| e.datei.clone()).collect(),
            _ => Vec::new(),
        };
        let mut letzter = Stand::default();
        let orte = arbeit.orte();
        for ort in [orte.quellen.first(), orte.ziele.first()].into_iter().flatten() {
            crate::netzwerk::anmeldung_sichern(ort);
        }
        // Wer die Frage nach dem Passwort eines Archivs abbricht, bricht den Auftrag ab
        let abbruch = steuerung.clone();
        let will_nicht = move || abbruch.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        let (mut b, fuers) = crate::archivpasswort::fragend(fenster_nummer, || false, will_nicht, || {
            arbeit.ausfuehren(&steuerung, &mut |s| { letzter = s.clone(); melden(s) }, &mut fragen)
        });
        // Auf Sticks und Karten ist erst fertig, was wirklich dort liegt
        nex_core::wechsel::abschluss(&mut b, &mut || {
            letzter.phase = Phase::Festschreiben;
            melden(&letzter);
        });
        if let Some(ziel) = wohin.filter(|_| !b.ziele.is_empty()) {
            nex_core::zuletzt::ziel_merken(&ziel);
        }
        if !zur_ablage {
            let kopiert = b.nur_kopiert.then(|| tf!("{titel} (nur kopiert)", titel));
            if let Some(e) = nex_core::protokoll::aus_bericht(kopiert.as_deref().unwrap_or(&titel), &b, &geloescht) {
                nex_core::protokoll::schreiben(&e);
            }
        }
        let erfolg = probe.satz(&b, &titel);
        (b, erfolg, fuers)
    };
    bescheid_geben(kennung, &titel, &bericht);
    let naechste = {
        let mut z = zustand();
        z.auftraege.retain(|a| a.kennung != kennung);
        if bericht.fehler.len() >= ab {
            let posten = std::mem::take(&mut bericht.gescheitert);
            z.fehler.push(Misslungen {
                kennung,
                titel: titel.clone(),
                fehler: bericht.fehler.clone(),
                posten: if art.is_some() { posten } else { Vec::new() },
                art: art.filter(|_| !bericht.nur_kopiert).unwrap_or(Art::Kopieren),
                fenster: fenster.clone(),
            });
        }
        weiterreichen(&mut z);
        // Namen oder Schlagworte können sich geändert haben: die nächste Suche liest neu ein
        suche::vergessen();
        let mut naechste = Danach::Nichts;
        match fuers {
            Fuers::Nichts => {}
            Fuers::Neu(s) => z.journal.eintragen(s),
            Fuers::NeuAls(text, s) => z.journal.eintragen_als(text, s),
            Fuers::Umgekehrt { eintrag, gegen, rest, rueckgaengig } => {
                let ganz = gegen.is_none();
                let glatt = rest.is_none() && bericht.fehler.is_empty() && !bericht.abgebrochen;
                if let Some(gegen) = gegen {
                    z.journal.umgekehrt(eintrag.text.clone(), gegen, rueckgaengig);
                }
                if let Some(rest) = rest {
                    z.journal.zuruecklegen(eintrag, rest, ganz, rueckgaengig);
                }
                naechste = z.naechste_umkehrung(glatt);
            }
        }
        if am_korb {
            z.journal.geleertes_streichen();
        }
        anzeigen(&z);
        naechste
    };
    let gesperrt = match naechste {
        Danach::Umkehren(eintrag, w) => {
            einreihen(Arbeit::Umkehren { eintrag, rueckgaengig: w.rueckgaengig }, w.fenster, false);
            None
        }
        Danach::Gesperrt(fenster, satz) => fenster.map(|f| (f.0, satz)),
        Danach::Nichts => None,
    };
    if let Some((fenster, _, beruehrt)) = fenster {
        let text = berichtstext(&bericht, erfolg);
        let heil = bericht.fehler.is_empty();
        let leeren = if heil && !bericht.abgebrochen { ausgeschnitten } else { Vec::new() };
        let mut ziele = bericht.ziele;
        ziele.extend(bericht.geblieben);
        let _ = fenster.queue(move |mut m| {
            if zur_ablage {
                m.as_mut().ablage_fuellen(&ziele);
                m.auftrag_fertig(text, heil, Vec::new(), leeren, beruehrt)
            } else {
                m.auftrag_fertig(text, heil, ziele, leeren, beruehrt)
            }
        });
    }
    // Zuletzt, sonst stünde gleich wieder die Meldung des Auftrags da
    if let Some((fenster, satz)) = gesperrt {
        let _ = fenster.queue(move |m| m.meldung(QString::from(satz.as_str())));
    }
}

/// Stellt die Rückfrage und wartet auf die Antwort; ein Abbruch des Auftrags beendet das Warten.
fn fragen_und_warten(kennung: i32, fenster: i32, titel: &str, steuerung: &Steuerung, k: &Konflikt) -> (Entscheidung, bool) {
    let mut z = zustand();
    z.naechste_frage += 1;
    let nummer = z.naechste_frage;
    z.fragen.push(Frage {
        nummer,
        kennung,
        fenster,
        titel: titel.to_string(),
        quelle: k.quelle.to_path_buf(),
        ziel: k.ziel.to_path_buf(),
        beide_ordner: k.beide_ordner,
        verschieden: k.verschieden,
        mehr: k.noch_mehr,
        dateien: k.dateien,
        schlagworte: k.schlagworte,
        platz: k.platz,
        antwort: None,
    });
    anzeigen(&z);
    loop {
        let Some(i) = z.fragen.iter().position(|f| f.nummer == nummer) else {
            return (Entscheidung::Abbrechen, false);
        };
        let antwort = z.fragen[i].antwort.or_else(|| steuerung.abgebrochen().then_some((Entscheidung::Abbrechen, false)));
        if let Some(a) = antwort {
            z.fragen.remove(i);
            anzeigen(&z);
            return a;
        }
        z = ZUSTAND.1.wait_timeout(z, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Was vom Auftrag für den Erfolgssatz nötig ist
enum Probe {
    /// „1 Element kopiert.|{n} Elemente kopiert.“, vorgemerkt mit `merk!`
    Zahl(&'static str),
    Titel,
    /// Ein fester Satz, wenn etwas geklappt hat
    Satz(String),
    /// Nennt die neue Datei (ihr Name kann eine Nummer bekommen haben)
    Angelegt,
    /// Nennt das neue Archiv
    Gepackt,
    /// Nennt, was beim Entpacken entstand
    Entpackt,
    /// Schlagwort vergeben (`dazu`), abgenommen, umbenannt (`neu`) oder überall entfernt
    Schlagwort { name: String, dazu: bool, neu: Option<String>, ueberall: bool },
}

impl Probe {
    fn von(arbeit: &Arbeit) -> Probe {
        match arbeit {
            Arbeit::Uebertragen { art: Art::Kopieren, .. }
            | Arbeit::NochEinmal { art: Art::Kopieren, .. } => {
                Probe::Zahl(merk!("1 Element kopiert.|{n} Elemente kopiert."))
            }
            Arbeit::Uebertragen { art: Art::Verschieben, .. }
            | Arbeit::NochEinmal { art: Art::Verschieben, .. } => {
                Probe::Zahl(merk!("1 Element verschoben.|{n} Elemente verschoben."))
            }
            Arbeit::Umbenennen { .. } | Arbeit::Serie(_) | Arbeit::Fotonamen(_) => {
                Probe::Zahl(merk!("1 Element umbenannt.|{n} Elemente umbenannt."))
            }
            Arbeit::Bilder { .. } => Probe::Zahl(merk!("1 Element umgewandelt.|{n} Elemente umgewandelt.")),
            Arbeit::Drehen { .. } => Probe::Zahl(merk!("1 Element gedreht.|{n} Elemente gedreht.")),
            Arbeit::Pdf { .. } => Probe::Zahl(merk!("1 Element gespeichert.|{n} Elemente gespeichert.")),
            Arbeit::Regeln { .. } => {
                Probe::Zahl(merk!(
                    "1 Element nach deinen Regeln aufgeräumt.|\
                     {n} Elemente nach deinen Regeln aufgeräumt."
                ))
            }
            Arbeit::Angleichen { .. } => Probe::Zahl(merk!("1 Element abgeglichen.|{n} Elemente abgeglichen.")),
            Arbeit::Importieren { .. } => Probe::Zahl(merk!("1 Element importiert.|{n} Elemente importiert.")),
            Arbeit::NeuerOrdner { .. } | Arbeit::NeueDatei { .. } => {
                Probe::Zahl(merk!("1 Element angelegt.|{n} Elemente angelegt."))
            }
            Arbeit::AusAblage { .. } => Probe::Angelegt,
            Arbeit::Verknuepfen { .. } => Probe::Zahl(merk!("1 Element verknüpft.|{n} Elemente verknüpft.")),
            Arbeit::InNeuenOrdner { quellen, name, .. } => {
                let was = elemente(quellen.len(), quellen.first());
                Probe::Satz(tf!("{} in den neuen Ordner „{name}“ verschoben.", was, name))
            }
            Arbeit::Wegwerfen(_) => {
                Probe::Zahl(merk!("1 Element in den Papierkorb gelegt.|{n} Elemente in den Papierkorb gelegt."))
            }
            Arbeit::Loeschen(_) | Arbeit::KorbLeeren | Arbeit::Korb { zurueck: false, .. } => {
                Probe::Zahl(merk!("1 Element endgültig gelöscht.|{n} Elemente endgültig gelöscht."))
            }
            Arbeit::Korb { zurueck: true, .. } | Arbeit::Netzkorb(_) => {
                Probe::Zahl(merk!("1 Element zurückgelegt.|{n} Elemente zurückgelegt."))
            }
            Arbeit::Umkehren { .. } => Probe::Titel,
            Arbeit::Schlagwort { name, dazu, .. } => {
                Probe::Schlagwort { name: name.clone(), dazu: *dazu, neu: None, ueberall: false }
            }
            Arbeit::SchlagwortUeberall { alt, neu } => {
                Probe::Schlagwort { name: alt.clone(), dazu: false, neu: neu.clone(), ueberall: true }
            }
            Arbeit::Rechte { pfade, wunsch } => {
                let wer = elemente(pfade.len(), pfade.first());
                Probe::Satz(if wunsch.darin {
                    tf!("Rechte von {wer} und allem darin geändert.", wer)
                } else {
                    tf!("Rechte von {wer} geändert.", wer)
                })
            }
            Arbeit::Packen { .. } => Probe::Gepackt,
            Arbeit::Entpacken { .. } => Probe::Entpackt,
            Arbeit::Herausholen { ziel: Some(_), .. } => {
                Probe::Zahl(merk!("1 Element aus dem Archiv kopiert.|{n} Elemente aus dem Archiv kopiert."))
            }
            Arbeit::Herausholen { ziel: None, .. } => {
                Probe::Zahl(merk!("1 Element in die Zwischenablage gelegt.|{n} Elemente in die Zwischenablage gelegt."))
            }
            Arbeit::Ordnersymbol { ordner, symbol } => {
                let wer = elemente(ordner.len(), ordner.first());
                Probe::Satz(match symbol {
                    Some(_) => tf!("{wer}: neues Symbol.", wer),
                    None => tf!("{wer}: wieder das übliche Symbol.", wer),
                })
            }
        }
    }

    fn satz(&self, b: &Bericht, titel: &str) -> String {
        match self {
            Probe::Zahl(quelle) => {
                let n = b.erledigt as u64;
                let quelle = if b.nur_kopiert { merk!("1 Element kopiert.|{n} Elemente kopiert.") } else { *quelle };
                let satz = match n {
                    0 => String::new(),
                    n => sprache::fuellen(sprache::tn(quelle, n), &[("n", &sprache::zahl(n))]),
                };
                if b.nicht_ersetzt == 0 {
                    return satz;
                }
                let rest = tn!(b.nicht_ersetzt, "1 vorhandenes übersprungen.|{n} vorhandene übersprungen.");
                format!("{satz} {rest}").trim().to_string()
            }
            Probe::Titel => format!("{titel}."),
            Probe::Satz(satz) => if b.erledigt > 0 { satz.clone() } else { String::new() },
            Probe::Angelegt => b.ziele.first().map_or(String::new(), |a| tf!("„{}“ angelegt.", name(a))),
            Probe::Gepackt => b.ziele.first().map_or(String::new(), |a| tf!("„{}“ erstellt.", name(a))),
            Probe::Entpackt => match b.ziele.as_slice() {
                [] => String::new(),
                [eins] => tf!("Entpackt nach „{}“.", name(eins)),
                viele => tn!(viele.len(), "1 Archiv entpackt.|{n} Archive entpackt."),
            },
            Probe::Schlagwort { name, dazu, neu, ueberall } => {
                let n = b.erledigt;
                match (neu, dazu) {
                    _ if n == 0 => String::new(),
                    (Some(neu), _) => tn!(
                        n,
                        "Schlagwort „{name}“ an 1 Element in „{neu}“ umbenannt.|\
                         Schlagwort „{name}“ an {n} Elementen in „{neu}“ umbenannt.",
                        name,
                        neu
                    ),
                    (None, true) => tn!(
                        n,
                        "Schlagwort „{name}“ vergeben.|Schlagwort „{name}“ an {n} Elementen vergeben.",
                        name
                    ),
                    (None, false) if *ueberall => tn!(
                        n,
                        "Schlagwort „{name}“ an 1 Element entfernt.|Schlagwort „{name}“ an {n} Elementen entfernt.",
                        name
                    ),
                    (None, false) => tn!(
                        n,
                        "Schlagwort „{name}“ entfernt.|Schlagwort „{name}“ an {n} Elementen entfernt.",
                        name
                    ),
                }
            }
        }
    }
}

// ---- Anzeige ----

#[derive(Clone, Default, PartialEq)]
struct Zeile {
    kennung: i32,
    titel: String,
    laeuft: bool,
    angehalten: bool,
    stand: Stand,
    /// geschätzte Restzeit, -1 unbekannt
    sekunden: f64,
    /// Bytes je Sekunde, -1 unbekannt
    tempo: f64,
    /// Verlauf als JSON: [[Anteil, Bytes je Sekunde], …]
    verlauf: String,
    /// wartet auf eine Antwort
    fragt: bool,
    /// abgebrochen, räumt noch auf
    abbruch: bool,
}

/// Die Rückfrage für die Anzeige
#[derive(Clone, Default)]
struct Fragebild {
    nummer: i32,
    fenster: i32,
    titel: String,
    quelle: PathBuf,
    ziel: PathBuf,
    beide_ordner: bool,
    verschieden: bool,
    mehr: bool,
    dateien: usize,
    schlagworte: usize,
    platz: Option<(u64, u64)>,
}

#[derive(Clone, Default)]
struct Bild {
    zeilen: Vec<Zeile>,
    journal: String,
    rueckgaengig: Option<String>,
    wiederholen: Option<String>,
    frage: Fragebild,
    fehler: String,
}

/// Ist gerade ein Fenster von nexplorer vorn?
pub fn fenster_vorn() -> bool {
    qobject::nex_fenster_vorn()
}

/// Tut ein Auftrag gerade etwas? Nicht, solange er wartet (auch auf ein Laufwerk), angehalten ist oder fragt.
fn arbeitet(z: &Zustand, a: &Auftrag) -> bool {
    a.laeuft
        && !a.fertig
        && a.stand.weg.is_none()
        && !a.steuerung.pause.load(std::sync::atomic::Ordering::Relaxed)
        && !z.fragen.iter().any(|f| f.kennung == a.kennung)
}

/// Ein Auftrag ist getan: Hat er lang gedauert, gehört er in die Mitteilung. Die gibt es erst, wenn kein anderer mehr
/// arbeitet, für alle zusammen; ist nexplorer dann vorn, sieht man es ohnehin.
fn bescheid_geben(kennung: i32, titel: &str, bericht: &Bericht) {
    let bescheide = {
        let mut z = zustand();
        let Some(a) = z.auftraege.iter_mut().find(|a| a.kennung == kennung) else { return };
        a.fertig = true;
        let lang = a.gestartet.is_some_and(|t| t.elapsed() >= wach::LANG);
        if lang && !bericht.abgebrochen {
            z.bescheide.push(wach::Fertig { titel: titel.to_string(), fehler: bericht.fehler.clone() });
        }
        if z.auftraege.iter().any(|a| arbeitet(&z, a)) || !z.wartend.is_empty() {
            return;
        }
        std::mem::take(&mut z.bescheide)
    };
    if !fenster_vorn() {
        wach::bescheid(&bescheide);
    }
}

/// Schickt der Anzeige den aktuellen Stand (unter der Sperre aufrufen)
fn anzeigen(z: &Zustand) {
    wach::halten(wach::Wer::Auftraege, z.auftraege.iter().any(|a| arbeitet(z, a)));
    let (bytes, gesamt) = z
        .auftraege
        .iter()
        .filter(|a| a.laeuft && !a.fertig && a.stand.gesamt > 0)
        .fold((0u64, 0u64), |(b, g), a| (b + a.stand.bytes.min(a.stand.gesamt), g + a.stand.gesamt));
    crate::fensterleiste::zeigen((gesamt > 0).then(|| bytes as f64 / gesamt as f64));
    let Some(anzeige) = &z.anzeige else { return };
    let zeilen = z
        .auftraege
        .iter()
        .map(|a| {
            let s = &a.stand;
            // Nach dem aktuellen Tempo, sonst nach dem Schnitt seit dem Start
            let sekunden = match a.gestartet {
                Some(t) if a.laeuft && s.weg.is_none() && s.bytes > 0 && s.gesamt > s.bytes && t.elapsed().as_secs_f64() > 1.0 => {
                    a.messer.restzeit(s.bytes, s.gesamt).unwrap_or_else(|| {
                        let tempo = s.bytes as f64 / t.elapsed().as_secs_f64();
                        (s.gesamt - s.bytes) as f64 / tempo
                    })
                }
                _ => -1.0,
            };
            let verlauf: Vec<String> =
                a.messer.verlauf().iter().map(|(x, y)| format!("[{x:.4},{}]", y.round())).collect();
            Zeile {
                kennung: a.kennung,
                titel: a.titel.clone(),
                laeuft: a.laeuft,
                angehalten: a.steuerung.pause.load(std::sync::atomic::Ordering::Relaxed),
                stand: s.clone(),
                sekunden,
                tempo: a.messer.tempo().unwrap_or(-1.0),
                verlauf: format!("[{}]", verlauf.join(",")),
                fragt: z.fragen.iter().any(|f| f.kennung == a.kennung),
                abbruch: a.steuerung.abgebrochen(),
            }
        })
        .collect();
    let bild = Bild {
        zeilen,
        journal: journal_json(&z.journal),
        rueckgaengig: z.journal.rueckgaengig_text().map(str::to_string),
        wiederholen: z.journal.wiederholen_text().map(str::to_string),
        fehler: fehler_json(&z.fehler),
        frage: z.fragen.first().map_or_else(Fragebild::default, |f| Fragebild {
            nummer: f.nummer,
            fenster: f.fenster,
            titel: f.titel.clone(),
            quelle: f.quelle.clone(),
            ziel: f.ziel.clone(),
            beide_ordner: f.beide_ordner,
            verschieden: f.verschieden,
            mehr: f.mehr,
            dateien: f.dateien,
            schlagworte: f.schlagworte,
            platz: f.platz,
        }),
    };
    let _ = anzeige.queue(move |liste| liste.uebernehmen(bild));
}

/// Etwas, das außerhalb der Aufträge nicht ging, in dieselbe Liste
pub fn fehler_melden(titel: String, satz: String) {
    let mut z = zustand();
    z.naechste += 1;
    let kennung = z.naechste;
    z.fehler.push(Misslungen { kennung, titel, fehler: vec![satz], posten: Vec::new(), art: Art::Kopieren, fenster: None });
    anzeigen(&z);
}

/// Was nicht ging, als JSON für die Anzeige: `[{nummer, titel, fehler: [...], mehr, nochmal}]`, das Neueste zuerst; leer,
/// wenn nichts da ist
fn fehler_json(fehler: &[Misslungen]) -> String {
    const HOECHSTENS: usize = 200;
    if fehler.is_empty() {
        return String::new();
    }
    let liste: Vec<_> = fehler
        .iter()
        .rev()
        .map(|m| {
            let gezeigt = &m.fehler[..m.fehler.len().min(HOECHSTENS)];
            serde_json::json!({
                "nummer": m.kennung, "titel": m.titel, "fehler": gezeigt, "mehr": m.fehler.len() - gezeigt.len(),
                "nochmal": m.posten.len(),
            })
        })
        .collect();
    serde_json::json!(liste).to_string()
}

#[derive(Default)]
pub struct AuftragslisteRust {
    fehler: QString,
    getrennt: i32,
    aktiv: i32,
    anteil: f64,
    kann_rueckgaengig: bool,
    rueckgaengig_text: QString,
    journal: QString,
    kann_wiederholen: bool,
    wiederholen_text: QString,
    frage_nummer: i32,
    frage_fenster: i32,
    frage_titel: QString,
    frage_name: QString,
    frage_ordner: QString,
    frage_quelle: QString,
    frage_ziel: QString,
    frage_beide_ordner: bool,
    frage_verschieden: bool,
    frage_mehr: bool,
    frage_dateien: i32,
    frage_schlagworte: i32,
    frage_gebraucht: f64,
    frage_frei: f64,
    frage_quelle_groesse: f64,
    frage_quelle_zeit: f64,
    frage_ziel_groesse: f64,
    frage_ziel_zeit: f64,
    frage_quelle_symbol: QString,
    frage_ziel_symbol: QString,
    zeilen: Vec<Zeile>,
}

/// Der Verlauf als JSON für die Anzeige; der Ort ist der Ordner des ersten berührten Eintrags
fn journal_json(j: &Journal) -> String {
    let liste = |rueckgaengig: bool| -> Vec<serde_json::Value> {
        j.stapel(rueckgaengig)
            .iter()
            .rev()
            .map(|e| {
                let pfade = e.schritt.pfade();
                let ort = pfade.last().and_then(|p| p.parent()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let zeit = e.zeit.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
                serde_json::json!({ "nummer": e.nummer, "text": e.text, "zeit": zeit, "ort": ort })
            })
            .collect()
    };
    serde_json::json!({ "rueck": liste(true), "vor": liste(false) }).to_string()
}

/// Ein bestimmter Schritt aus dem Verlauf, auch ein älterer (Fenster „Verlauf“)
pub fn umkehren_nummer(nummer: u64, rueckgaengig: bool, fenster: Besitzer) -> Umkehrbar {
    umkehren_wunsch(Umkehrwunsch { nummer: Some(nummer), rueckgaengig, fenster: Some(fenster) })
}

/// Größe (-1 bei Ordnern) und Änderungszeit in ms
fn eckdaten(p: &Path) -> (f64, f64) {
    match std::fs::metadata(p) {
        Ok(d) => {
            let zeit = d.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |t| t.as_millis() as f64);
            (if d.is_dir() { -1.0 } else { d.len() as f64 }, zeit)
        }
        Err(_) => (-1.0, 0.0),
    }
}

const ROLLEN: [&str; 16] = [
    "kennung", "titel", "laeuft", "angehalten", "bytes", "gesamt", "dateien", "dateienGesamt", "datei", "sekunden", "fragt",
    "tempo", "verlauf", "abbruch", "phase", "weg",
];
const ERSTE_ROLLE: i32 = 256;

impl cxx_qt::Initialize for qobject::Auftragsliste {
    fn initialize(self: Pin<&mut Self>) {
        // Halbe Kopien, die ein Absturz oder das Herunterfahren hinterlassen hat, nebenbei wegräumen
        if let Some(buch) = teile::standardort() {
            teile::buch_fuehren(buch.clone());
            thread::spawn(move || teile::aufraeumen(&buch));
        }
        let mut z = zustand();
        z.anzeige = Some(self.qt_thread());
        anzeigen(&z);
    }
}

impl qobject::Auftragsliste {
    fn steuerung(kennung: i32) -> Option<Arc<Steuerung>> {
        zustand().auftraege.iter().find(|a| a.kennung == kennung).map(|a| a.steuerung.clone())
    }

    pub fn anhalten(self: Pin<&mut Self>, kennung: i32, angehalten: bool) {
        if let Some(s) = Self::steuerung(kennung) {
            s.pause.store(angehalten, std::sync::atomic::Ordering::Relaxed);
        }
        let mut z = zustand();
        // Die Pause soll nicht als Einbruch im Verlauf stehen
        if let Some(a) = z.auftraege.iter_mut().find(|a| a.kennung == kennung) {
            a.messer.neu_ansetzen();
        }
        // Angehalten: die nächste Übertragung darf los
        weiterreichen(&mut z);
        anzeigen(&z);
    }

    pub fn jetzt_versuchen(&self, kennung: i32) {
        if let Some(s) = Self::steuerung(kennung) {
            s.versuchen.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn noch_einmal(self: Pin<&mut Self>, nummer: i32) {
        let m = {
            let mut z = zustand();
            let i = z.fehler.iter().position(|m| m.kennung == nummer && !m.posten.is_empty());
            i.map(|i| z.fehler.remove(i))
        };
        if let Some(m) = m {
            einreihen(Arbeit::NochEinmal { posten: m.posten, art: m.art }, m.fenster, false);
        }
    }

    pub fn sofort(self: Pin<&mut Self>, kennung: i32) {
        vorziehen(&mut zustand(), kennung);
    }

    pub fn abbrechen(self: Pin<&mut Self>, kennung: i32) {
        if let Some(s) = Self::steuerung(kennung) {
            s.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // Ein wartender soll nicht erst warten, um dann abgebrochen zu enden
        let mut z = zustand();
        vorziehen(&mut z, kennung);
        anzeigen(&z);
    }

    pub fn alle_abbrechen(self: Pin<&mut Self>) {
        let mut z = zustand();
        for a in &z.auftraege {
            a.steuerung.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        while let Some(w) = z.wartend.pop_front() {
            starten(&mut z, w);
        }
        anzeigen(&z);
    }

    pub fn fehler_gelesen(self: Pin<&mut Self>) {
        let mut z = zustand();
        z.fehler.clear();
        anzeigen(&z);
    }

    pub fn nachpruefen_setzen(&self, an: bool) {
        NACHPRUEFEN.store(an, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn fotos_setzen(&self, an: bool) {
        FOTOS.store(an, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn protokoll_setzen(&self, an: bool) {
        nex_core::protokoll::einschalten(an);
    }

    pub fn protokoll(&self, suche: &QString) -> QString {
        let k = |p: &Option<PathBuf>| p.as_deref().map(nex_core::eintrag::kennung).unwrap_or_default();
        let liste: Vec<_> = nex_core::protokoll::lesen(&suche.to_string(), 500)
            .iter()
            .map(|e| {
                let dateien: Vec<_> = e.dateien.iter().map(|(von, nach)| [k(von), k(nach)]).collect();
                serde_json::json!({
                    "zeit": e.zeit as f64, "text": e.text, "anzahl": e.anzahl, "papierkorb": e.papierkorb,
                    "abgebrochen": e.abgebrochen, "fehler": e.fehler, "dateien": dateien,
                })
            })
            .collect();
        QString::from(serde_json::Value::Array(liste).to_string().as_str())
    }

    pub fn protokoll_leeren(&self) {
        nex_core::protokoll::leeren();
    }

    pub fn papierkorb_fehlt(&self, pfade: &QStringList) -> bool {
        let pfade: Vec<PathBuf> = pfade.iter().map(|p| PathBuf::from(p.to_string())).collect();
        !pfade.is_empty() && papierkorb::fehlt_je_ordner(&pfade).all(|f| f)
    }

    pub fn wurf_nummer(&self, pfade: &QStringList) -> i32 {
        let pfade: Vec<String> = pfade.iter().map(|p| p.to_string()).collect();
        match zustand().journal.wurf(&pfade) {
            Some(nummer) => nummer as i32,
            None if pfade.iter().any(|p| std::fs::symlink_metadata(p).is_ok()) => -1,
            None => 0,
        }
    }

    pub fn spaeter_beruehrt(&self, nummer: i32, rueckgaengig: bool) -> QString {
        let z = zustand();
        let texte: Vec<&str> = z.journal.spaeter_beruehrt(nummer as u64, rueckgaengig).iter().map(|e| e.text.as_str()).collect();
        QString::from(serde_json::json!(texte).to_string().as_str())
    }

    pub fn antworten(self: Pin<&mut Self>, nummer: i32, entscheidung: i32, fuer_alle: bool) {
        let e = match entscheidung {
            0 => Entscheidung::Ersetzen,
            1 => Entscheidung::Zusammenfuehren,
            2 => Entscheidung::BeideBehalten,
            3 => Entscheidung::Ueberspringen,
            5 => Entscheidung::NeuereBehalten,
            6 => Entscheidung::GroessereBehalten,
            7 => Entscheidung::GleicheUeberspringen,
            _ => Entscheidung::Abbrechen,
        };
        let mut z = zustand();
        if let Some(f) = z.fragen.iter_mut().find(|f| f.nummer == nummer) {
            f.antwort = Some((e, fuer_alle));
        }
        ZUSTAND.1.notify_all();
    }

    fn frage_zeigen(mut self: Pin<&mut Self>, f: Fragebild) {
        let text = |p: &Path| QString::from(p.to_string_lossy().as_ref());
        let name = f.ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ordner = f.ziel.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or("/".into());
        let (qg, qz) = eckdaten(&f.quelle);
        let (zg, zz) = eckdaten(&f.ziel);
        self.as_mut().set_frage_titel(QString::from(f.titel.as_str()));
        self.as_mut().set_frage_name(QString::from(name.as_str()));
        self.as_mut().set_frage_ordner(QString::from(ordner.as_str()));
        self.as_mut().set_frage_quelle(text(&f.quelle));
        self.as_mut().set_frage_ziel(text(&f.ziel));
        self.as_mut().set_frage_beide_ordner(f.beide_ordner);
        self.as_mut().set_frage_verschieden(f.verschieden);
        self.as_mut().set_frage_mehr(f.mehr);
        self.as_mut().set_frage_dateien(f.dateien as i32);
        self.as_mut().set_frage_schlagworte(f.schlagworte as i32);
        let (gebraucht, frei) = f.platz.unwrap_or_default();
        self.as_mut().set_frage_gebraucht(gebraucht as f64);
        self.as_mut().set_frage_frei(frei as f64);
        self.as_mut().set_frage_quelle_groesse(qg);
        self.as_mut().set_frage_quelle_zeit(qz);
        self.as_mut().set_frage_ziel_groesse(zg);
        self.as_mut().set_frage_ziel_zeit(zz);
        let symbol = |p: &Path, g: f64| {
            let mime = crate::ordnermodell::qobject::nex_mime(&text(p), g < 0.0).to_string();
            let mut teile = mime.split('\n');
            let (s, e) = (teile.next().unwrap_or_default(), teile.next().unwrap_or_default());
            QString::from(format!("{s}\n{e}").as_str())
        };
        self.as_mut().set_frage_quelle_symbol(symbol(&f.quelle, qg));
        self.as_mut().set_frage_ziel_symbol(symbol(&f.ziel, zg));
        self.as_mut().set_frage_fenster(f.fenster);
        // Zuletzt: Darauf hört die Oberfläche, dann stimmt alles andere schon
        self.as_mut().set_frage_nummer(f.nummer);
    }

    fn uebernehmen(mut self: Pin<&mut Self>, bild: Bild) {
        if bild.frage.nummer != self.frage_nummer {
            self.as_mut().frage_zeigen(bild.frage.clone());
        }
        let gleich = bild.zeilen.len() == self.zeilen.len()
            && bild.zeilen.iter().zip(&self.zeilen).all(|(a, b)| a.kennung == b.kennung);
        let (bytes, gesamt) = bild
            .zeilen
            .iter()
            .filter(|z| z.stand.gesamt > 0)
            .fold((0u64, 0u64), |(b, g), z| (b + z.stand.bytes.min(z.stand.gesamt), g + z.stand.gesamt));
        if gleich {
            let n = bild.zeilen.len() as i32;
            self.as_mut().rust_mut().zeilen = bild.zeilen;
            if n > 0 {
                let (oben, unten) = (self.index(0, 0, &QModelIndex::default()), self.index(n - 1, 0, &QModelIndex::default()));
                self.as_mut().data_changed(&oben, &unten, &QList::default());
            }
        } else {
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().zeilen = bild.zeilen;
            unsafe { self.as_mut().end_reset_model() };
        }
        let aktiv = self.zeilen.len() as i32;
        let getrennt = self.zeilen.iter().filter(|z| z.stand.weg.is_some() && !z.abbruch).count() as i32;
        self.as_mut().set_getrennt(getrennt);
        self.as_mut().set_aktiv(aktiv);
        self.as_mut().set_anteil(if gesamt > 0 { bytes as f64 / gesamt as f64 } else { -1.0 });
        self.as_mut().set_kann_rueckgaengig(bild.rueckgaengig.is_some());
        self.as_mut().set_rueckgaengig_text(QString::from(bild.rueckgaengig.unwrap_or_default().as_str()));
        let journal = QString::from(bild.journal.as_str());
        if self.journal != journal {
            self.as_mut().set_journal(journal);
        }
        self.as_mut().set_fehler(QString::from(bild.fehler.as_str()));
        self.as_mut().set_kann_wiederholen(bild.wiederholen.is_some());
        self.as_mut().set_wiederholen_text(QString::from(bild.wiederholen.unwrap_or_default().as_str()));
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(z) = usize::try_from(index.row()).ok().and_then(|i| self.zeilen.get(i)) else {
            return QVariant::default();
        };
        let s = &z.stand;
        match role - ERSTE_ROLLE {
            0 => QVariant::from(&z.kennung),
            1 => QVariant::from(&QString::from(z.titel.as_str())),
            2 => QVariant::from(&z.laeuft),
            3 => QVariant::from(&z.angehalten),
            4 => QVariant::from(&(s.bytes as f64)),
            5 => QVariant::from(&(s.gesamt as f64)),
            6 => QVariant::from(&(s.dateien as f64)),
            7 => QVariant::from(&(s.dateien_gesamt as f64)),
            8 => QVariant::from(&QString::from(s.aktuell.file_name().map(|n| n.to_string_lossy()).unwrap_or_default().as_ref())),
            9 => QVariant::from(&z.sekunden),
            10 => QVariant::from(&z.fragt),
            11 => QVariant::from(&z.tempo),
            12 => QVariant::from(&QString::from(z.verlauf.as_str())),
            13 => QVariant::from(&z.abbruch),
            14 => QVariant::from(&match s.phase {
                Phase::Kopieren => 0,
                Phase::Festschreiben => 1,
                Phase::Aufraeumen => 2,
            }),
            15 => QVariant::from(&QString::from(s.weg.as_ref().map_or("", |w| w.laufwerk.as_str()))),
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
        self.zeilen.len() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saetze_fuer_die_statuszeile() {
        let b = Bericht { erledigt: 2, ..Default::default() };
        assert_eq!(berichtstext(&b, "2 Elemente kopiert.".into()), "2 Elemente kopiert.");
        let b = Bericht { erledigt: 1, abgebrochen: true, fehler: vec!["„x“: kein Platz mehr".into()], ..Default::default() };
        assert_eq!(berichtstext(&b, "1 Element kopiert.".into()), "Abgebrochen. 1 Element kopiert. Fehler: „x“: kein Platz mehr");
        assert_eq!(berichtstext(&Bericht::default(), String::new()), "Nichts zu tun.");
    }

    #[test]
    fn fehlerliste_fuer_die_anzeige() {
        assert_eq!(fehler_json(&[]), "");
        let viele: Vec<String> = (0..205).map(|i| format!("„{i}“: keine Berechtigung")).collect();
        let m = |kennung, titel: &str, fehler, posten| Misslungen { kennung, titel: titel.into(), fehler, posten, art: Art::Kopieren, fenster: None };
        let posten = Gescheitert { quelle: "/a".into(), ziel: "/b".into(), oben: "/a".into() };
        let alle = [m(1, "alt", vec!["x".into()], vec![posten]), m(2, "neu", viele, Vec::new())];
        let j: serde_json::Value = serde_json::from_str(&fehler_json(&alle)).unwrap();
        assert_eq!((&j[1]["nummer"], &j[1]["nochmal"], &j[0]["nochmal"]), (&1.into(), &1.into(), &0.into()));
        assert_eq!((&j[0]["titel"], &j[0]["mehr"], &j[1]["titel"]), (&"neu".into(), &5.into(), &"alt".into()));
        assert_eq!(j[0]["fehler"].as_array().unwrap().len(), 200);
    }

    #[test]
    fn was_dem_auftrag_in_die_quere_kommt() {
        let schritt = Schritt::Folge(vec![
            Schritt::Angelegt("/neu".into()),
            Schritt::Umbenannt { vorher: "/v".into(), nachher: "/n".into() },
            Schritt::Rechte(Vec::new()),
        ]);
        assert_eq!(schritt.nimmt_weg(true), [PathBuf::from("/neu"), "/n".into()]);
        assert_eq!(schritt.nimmt_weg(false), [PathBuf::from("/v")]);
        let pfade = |p: &[&str]| p.iter().map(PathBuf::from).collect::<Vec<_>>();
        let orte = Arbeit::Uebertragen { quellen: pfade(&["/a/film", "/b"]), ziel: "/z/urlaub/1".into(), art: Art::Verschieben }.orte();
        for stoert in ["/z/urlaub/1", "/z/urlaub", "/a/film", "/a", "/b/darin"] {
            assert!(orte.stoert(&pfade(&["/ganz/woanders", stoert])), "{stoert}");
        }
        for egal in ["/z/urlaub/1/brief", "/z/urlaub 2", "/a/foto", "/c"] {
            assert!(!orte.stoert(&pfade(&[egal])), "{egal}");
        }
    }

    /// Alles über `ZUSTAND`, den alle Tests teilen: deshalb in einem
    #[test]
    fn umkehren_nacheinander() {
        let t = tempfile::tempdir().unwrap();
        let o = |n: &str| t.path().join(n);
        let wunsch = |nummer, rueckgaengig| umkehren_wunsch(Umkehrwunsch { nummer, rueckgaengig, fenster: None });
        let ruhe = || {
            let seit = Instant::now();
            loop {
                let z = zustand();
                if z.kehrt_um.is_none() && z.auftraege.is_empty() {
                    return;
                }
                drop(z);
                assert!(seit.elapsed() < Duration::from_secs(20), "dauert zu lang");
                thread::sleep(Duration::from_millis(2));
            }
        };
        let umbenannt = |vorher: &str, nachher: &str| Schritt::Umbenannt { vorher: o(vorher), nachher: o(nachher) };

        // a → b → c → d; drei Mal Strg+Z, bevor das erste fertig ist: der Reihe nach, bis wieder a dasteht
        std::fs::write(o("d"), "x").unwrap();
        let laufend = {
            let mut z = zustand();
            for (v, n) in [("a", "b"), ("b", "c"), ("c", "d")] {
                z.journal.eintragen(umbenannt(v, n));
            }
            z.kehrt_um = Some(true);
            z.journal.rueckgaengig_nehmen().unwrap()
        };
        assert_eq!([wunsch(None, true), wunsch(None, true)], [Umkehrbar::Ja, Umkehrbar::Ja]);
        assert_eq!(wunsch(None, true), Umkehrbar::Nichts);
        assert!(o("d").exists() && !o("c").exists(), "wartet auf das erste");
        // Was erst nach dem Tastendruck geschieht, ist nicht gemeint
        std::fs::write(o("neu"), "").unwrap();
        zustand().journal.eintragen(umbenannt("alt", "neu"));
        einreihen(Arbeit::Umkehren { eintrag: laufend, rueckgaengig: true }, None, false);
        ruhe();
        assert!(o("a").exists() && o("neu").exists() && !o("alt").exists());
        assert_eq!(zustand().journal.stapel(true).len(), 1);

        // Rückgängig und gleich Wiederholen: Den Schritt dafür gibt es erst danach
        let laufend = {
            let mut z = zustand();
            while z.journal.wiederholen_nehmen().is_some() {}
            z.kehrt_um = Some(true);
            z.journal.rueckgaengig_nehmen().unwrap()
        };
        assert_eq!(wunsch(None, false), Umkehrbar::Ja);
        assert_eq!(wunsch(None, false), Umkehrbar::Nichts, "nur der eine kommt dazu");
        einreihen(Arbeit::Umkehren { eintrag: laufend, rueckgaengig: true }, None, false);
        ruhe();
        assert!(o("neu").exists() && !o("alt").exists());

        // Geht das erste nicht, bleibt der Ordner, in dem noch etwas liegt
        std::fs::create_dir(o("ordner")).unwrap();
        for p in ["ordner/film", "film"] {
            std::fs::write(o(p), p).unwrap();
        }
        let laufend = {
            let mut z = zustand();
            z.journal.eintragen(Schritt::Angelegt(o("ordner")));
            z.journal.eintragen(Schritt::Verschoben(vec![(o("film"), o("ordner/film"))]));
            z.kehrt_um = Some(true);
            z.journal.rueckgaengig_nehmen().unwrap()
        };
        assert_eq!(wunsch(None, true), Umkehrbar::Ja);
        einreihen(Arbeit::Umkehren { eintrag: laufend, rueckgaengig: true }, None, false);
        ruhe();
        assert_eq!(std::fs::read_to_string(o("ordner/film")).unwrap(), "ordner/film");
        assert_eq!(std::fs::read_to_string(o("film")).unwrap(), "film");
        assert_eq!(zustand().journal.stapel(true).len(), 3, "beide Schritte sind noch da");

        // Solange etwas in den neuen Ordner unterwegs ist, bleibt er; danach geht es
        std::fs::create_dir(o("urlaub")).unwrap();
        let unterwegs = |orte| Auftrag {
            kennung: -1,
            titel: "Film kopieren".into(),
            steuerung: Default::default(),
            stand: Stand::default(),
            laeuft: true,
            schwer: true,
            orte,
            fertig: false,
            gestartet: None,
            messer: Tempomesser::default(),
        };
        let kopie = |ziel: PathBuf| unterwegs(Arbeit::Uebertragen { quellen: vec!["/stick/film".into()], ziel, art: Art::Kopieren }.orte());
        {
            let mut z = zustand();
            z.journal.eintragen(Schritt::Angelegt(o("urlaub")));
            z.auftraege.push(kopie(o("urlaub/tag 1")));
        }
        let satz = "Das geht erst, wenn dieser Auftrag fertig ist: Film kopieren";
        assert_eq!(wunsch(None, true), Umkehrbar::Gesperrt(satz.into()));
        let nummer = zustand().journal.stapel(true).last().unwrap().nummer;
        assert_eq!(wunsch(Some(nummer), true), Umkehrbar::Gesperrt(satz.into()));
        assert!(o("urlaub").is_dir() && zustand().kehrt_um.is_none());
        // Kam die Kopie erst nach dem zweiten Strg+Z dazu, hält sie den wartenden Schritt auf
        std::fs::write(o("y"), "").unwrap();
        let laufend = {
            let mut z = zustand();
            z.auftraege.clear();
            z.journal.eintragen(umbenannt("x", "y"));
            z.kehrt_um = Some(true);
            z.journal.rueckgaengig_nehmen().unwrap()
        };
        assert_eq!(wunsch(None, true), Umkehrbar::Ja);
        zustand().auftraege.push(kopie(o("urlaub")));
        einreihen(Arbeit::Umkehren { eintrag: laufend, rueckgaengig: true }, None, false);
        let seit = Instant::now();
        while zustand().kehrt_um.is_some() {
            assert!(seit.elapsed() < Duration::from_secs(20), "dauert zu lang");
            thread::sleep(Duration::from_millis(2));
        }
        assert!(o("x").exists() && o("urlaub").is_dir());
        // Eine Kopie nur nebenan stört nicht
        {
            let mut z = zustand();
            z.auftraege.clear();
            z.auftraege.push(kopie(t.path().to_path_buf()));
            assert_eq!(z.gesperrt(&Umkehrwunsch { nummer: None, rueckgaengig: true, fenster: None }), None);
            z.auftraege.clear();
        }
    }

    /// Braucht nachgestellte Dienste am Sitzungsbus: `python3 werkzeuge/wach-probe.py <Testprogramm>` startet ihn
    #[test]
    #[ignore]
    fn wach_bleiben_und_bescheid_am_bus() {
        let t = tempfile::tempdir().unwrap();
        let kurz = t.path().join("kurz");
        std::fs::write(&kurz, "x").unwrap();
        let lang = t.path().join("lang <b>&");
        // Lässt sich nicht zusammendrücken, damit das Packen eine Weile dauert
        let mut z = 1u64;
        let wirr: Vec<u8> = (0..16 << 20).map(|_| { z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (z >> 56) as u8 }).collect();
        std::fs::write(&lang, wirr).unwrap();
        let ziel = t.path().join("Ziel");
        std::fs::create_dir(&ziel).unwrap();
        let warten = |bis: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !bis() {
                assert!(t.elapsed() < Duration::from_secs(30), "dauert zu lang");
                thread::sleep(Duration::from_millis(5));
            }
        };
        // Kurzes: weder Sperre noch Mitteilung
        einreihen(Arbeit::Uebertragen { quellen: vec![kurz], ziel: ziel.clone(), art: Art::Kopieren }, None, false);
        warten(&|| zustand().auftraege.is_empty());
        thread::sleep(Duration::from_millis(400));
        // Langes: Packen; die Uhr des Auftrags wird vorgestellt, damit die Probe nicht wartet
        let arbeit = Arbeit::Packen { quellen: vec![lang], ordner: ziel, name: "lang <b>&.tar.xz".into(), format: archiv::Format::TarXz, schutz: None };
        einreihen(arbeit, None, false);
        warten(&|| zustand().auftraege.iter().any(|a| a.laeuft));
        zustand().auftraege[0].gestartet = Instant::now().checked_sub(Duration::from_secs(60));
        warten(&|| zustand().auftraege.is_empty());
        thread::sleep(Duration::from_millis(400));
    }
}
