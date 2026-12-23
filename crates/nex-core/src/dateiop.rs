//! Kopieren, Verschieben, Umbenennen und endgültiges Löschen. Läuft in einem Hintergrund-Thread der Oberfläche;
//! Übertragungen melden ihren Stand und lassen sich anhalten und abbrechen ([`Steuerung`]).
//!
//! Gibt es am Ziel schon einen Eintrag mit dem Namen, entscheidet eine Rückfrage ([`Entscheidung`]); ohne sie bekommt
//! der neue eine Nummer („Bericht (2).txt“). Überschrieben wird nie: Ersetztes geht in den Papierkorb.

use std::ffi::{CString, OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::fotogruppe;
use crate::kopieren::{self, kopieren, lohnt_noch_einmal, nochmal, nummer, Entfernt, Festschreiber, Knoten, Kopie, Wie};
use crate::papierkorb::Weggelegt;
use crate::teile::{kuerzen, Teile};
use crate::verbindung::{nicht_da, stoerung, Wacht, Weg};
use crate::{t, tf};

/// Anhalten und Abbrechen eines laufenden Auftrags, von außen gesetzt
#[derive(Debug, Default)]
pub struct Steuerung {
    pub abbruch: AtomicBool,
    pub pause: AtomicBool,
    /// Jede kopierte Datei nach dem Schreiben vom Datenträger zurücklesen und mit dem Original vergleichen
    pub nachpruefen: AtomicBool,
    /// RAW und JPEG als ein Foto (fotogruppe.rs): Sie bekommen am Ziel dieselbe Antwort und dieselbe Nummer
    pub fotos: AtomicBool,
    /// Wartet der Auftrag auf ein Laufwerk: gleich nachsehen
    pub versuchen: AtomicBool,
    /// Was eingehängt war, als der Auftrag gegeben wurde ([`crate::verbindung::einhaengungen_jetzt`]). Bis er drankommt,
    /// kann ein Laufwerk schon fehlen.
    pub einhaengungen: std::sync::OnceLock<String>,
}

impl Steuerung {
    pub(crate) fn pruefen(&self) -> bool {
        self.nachpruefen.load(Ordering::Relaxed)
    }

    /// Mit Nachprüfung wird jedes Byte zweimal gezählt: geschrieben und zurückgelesen
    pub(crate) fn faktor(&self) -> u64 {
        if self.pruefen() { 2 } else { 1 }
    }

    /// Wartet, solange angehalten ist. Fehler der Art `Interrupted`, wenn abgebrochen wurde.
    pub fn weiter(&self) -> io::Result<()> {
        while self.pause.load(Ordering::Relaxed) && !self.abgebrochen() {
            std::thread::sleep(Duration::from_millis(50));
        }
        if self.abgebrochen() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "abgebrochen"));
        }
        Ok(())
    }

    pub fn abgebrochen(&self) -> bool {
        self.abbruch.load(Ordering::Relaxed)
    }
}

/// Zwischenstand einer Übertragung
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stand {
    pub bytes: u64,
    pub gesamt: u64,
    pub dateien: u64,
    pub dateien_gesamt: u64,
    /// Die Datei, die gerade dran ist
    pub aktuell: PathBuf,
    pub phase: Phase,
    /// Ein Laufwerk ist weg; der Auftrag wartet darauf
    pub weg: Option<Weg>,
}

/// Was ein Auftrag gerade tut. Beim Verschieben auf ein anderes Laufwerk folgen nach dem Kopieren noch zwei Schritte.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Kopieren,
    /// Das Ziel wird fest auf den Datenträger geschrieben, bevor die Quelle gelöscht wird
    Festschreiben,
    /// Die Quelle wird gelöscht
    Aufraeumen,
}

/// So oft geht der Stand an die Anzeige (in Tests jedes Mal)
const TAKT: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 100 });

/// Zählt mit und gibt den Stand höchstens alle 100 ms weiter; prüft dabei Pause und Abbruch.
pub(crate) struct Melder<'a> {
    pub stand: Stand,
    zuletzt: Option<Instant>,
    melden: &'a mut dyn FnMut(&Stand),
    pub steuerung: &'a Steuerung,
    /// Sieht nach, ob die Laufwerke noch da sind; ohne sie ist jeder Fehler ein Fehler
    pub(crate) wacht: Option<Wacht>,
}

impl<'a> Melder<'a> {
    pub fn neu(steuerung: &'a Steuerung, umfang: &crate::eigenschaften::Umfang, melden: &'a mut dyn FnMut(&Stand)) -> Melder<'a> {
        let stand = Stand { gesamt: umfang.bytes * steuerung.faktor(), dateien_gesamt: umfang.dateien, ..Default::default() };
        Melder { stand, zuletzt: None, melden, steuerung, wacht: None }
    }

    pub fn bytes(&mut self, n: u64) -> io::Result<()> {
        self.stand.bytes += n;
        if self.zuletzt.is_none_or(|z| z.elapsed() >= TAKT) {
            (self.melden)(&self.stand);
            self.zuletzt = Some(Instant::now());
        }
        self.steuerung.weiter()
    }

    /// Der Stand vor dem ersten Byte, damit die Anzeige gleich weiß, wie viel es wird
    fn anfang(&mut self) {
        (self.melden)(&self.stand);
        self.zuletzt = Some(Instant::now());
    }

    pub(crate) fn melden_jetzt(&mut self) {
        (self.melden)(&self.stand);
    }

    fn umfang(&mut self, umfang: &crate::eigenschaften::Umfang) {
        self.stand.gesamt = umfang.bytes * self.steuerung.faktor();
        self.stand.dateien_gesamt = umfang.dateien;
    }

    fn schluss(&mut self) {
        (self.melden)(&self.stand);
    }

    fn phase(&mut self, phase: Phase) {
        self.stand.phase = phase;
        (self.melden)(&self.stand);
    }
}

/// So viel darf auf einmal auf das Festschreiben warten; danach wird zwischendurch festgeschrieben und die Quelle
/// gelöscht
const HOECHSTENS_OFFEN: (usize, u64) = (20_000, 4 << 30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Kopieren,
    Verschieben,
}

/// Ergebnis einer Operation über mehrere Einträge: was entstanden ist und was nicht ging.
#[derive(Debug, Default)]
pub struct Bericht {
    /// neue Pfade am Ziel (bei Löschen leer)
    pub ziele: Vec<PathBuf>,
    /// je Fehler ein Satz für die Statuszeile
    pub fehler: Vec<String>,
    /// Einträge, die geklappt haben
    pub erledigt: usize,
    /// Einträge, die nichts zu tun hatten (Verschieben in den eigenen Ordner)
    pub uebersprungen: usize,
    /// Einträge, die es am Ziel schon gab und die auf Wunsch übersprungen wurden
    pub nicht_ersetzt: usize,
    /// Und welche das waren
    pub uebergangen: Vec<PathBuf>,
    /// Zu jedem Eintrag in `ziele` die Quelle (Übertragen, Umbenennen)
    pub quellen: Vec<PathBuf>,
    /// Was im Papierkorb gelandet ist (Wegwerfen)
    pub weggelegt: Vec<Weggelegt>,
    /// Was beim Übertragen ersetzt wurde und dafür in den Papierkorb ging
    pub ersetzt: Vec<Weggelegt>,
    /// Zu jedem davon, wie viele Einträge aus `ziele` da schon angekommen waren (fehlt einer: noch keiner)
    pub ersetzt_nach: Vec<usize>,
    /// Verschieben auf ein anderes Laufwerk: Kopien am Ziel, von denen etwas am alten Ort blieb. Was davon wirklich
    /// verschoben ist, steht in `quellen` und `ziele`.
    pub geblieben: Vec<PathBuf>,
    /// Verschieben, bei dem die Originale auf Wunsch blieben ([`Konflikt::schlagworte`]): Es war nur ein Kopieren
    pub nur_kopiert: bool,
    /// Abgebrochen, bevor alles erledigt war
    pub abgebrochen: bool,
    /// Was nicht ging und beim nächsten Mal gehen kann ([`noch_einmal`])
    pub gescheitert: Vec<Gescheitert>,
    /// Ordner, die beim Zusammenführen leer wurden und wegfielen, die inneren zuerst
    pub aufgeloest: Vec<Aufgeloest>,
}

/// Ein Ordner, der im gleichnamigen am Ziel aufging
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aufgeloest {
    pub pfad: PathBuf,
    /// Rechte (die unteren 12 Bits)
    pub modus: u32,
    /// Auf welchem Gerät der Ordner darüber lag: Fehlt es, wird er nicht anderswo neu angelegt
    pub geraet: u64,
}

/// Ein Eintrag, der sich nicht übertragen ließ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gescheitert {
    pub quelle: PathBuf,
    /// Wo er hingehört
    pub ziel: PathBuf,
    /// Der Eintrag, der übertragen werden sollte und in dem er liegt (oder er selbst)
    pub oben: PathBuf,
}

impl Bericht {
    /// Nimmt einen weiteren Bericht dazu
    pub fn anhaengen(&mut self, b: Bericht) {
        self.ersetzt_nach.resize(self.ersetzt.len(), 0);
        let nach = (0..b.ersetzt.len()).map(|i| self.ziele.len() + b.ersetzt_nach.get(i).copied().unwrap_or(0));
        self.ersetzt_nach.extend(nach);
        self.ziele.extend(b.ziele);
        self.fehler.extend(b.fehler);
        self.erledigt += b.erledigt;
        self.uebersprungen += b.uebersprungen;
        self.nicht_ersetzt += b.nicht_ersetzt;
        self.uebergangen.extend(b.uebergangen);
        self.quellen.extend(b.quellen);
        self.weggelegt.extend(b.weggelegt);
        self.ersetzt.extend(b.ersetzt);
        self.geblieben.extend(b.geblieben);
        self.nur_kopiert |= b.nur_kopiert;
        self.abgebrochen |= b.abgebrochen;
        self.gescheitert.extend(b.gescheitert);
        self.aufgeloest.extend(b.aufgeloest);
    }

    fn geschafft(&mut self, quelle: &Path, ziel: PathBuf) {
        self.quellen.push(quelle.to_path_buf());
        self.ziele.push(ziel);
        self.erledigt += 1;
    }
}

/// Was mit einem Eintrag geschehen soll, den es am Ziel schon gibt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entscheidung {
    /// Das Vorhandene geht in den Papierkorb, das Neue an seinen Platz
    Ersetzen,
    /// Nur bei zwei Ordnern: den Inhalt hineinlegen; was es darin schon gibt, wird wieder gefragt
    Zusammenfuehren,
    /// Das Neue bekommt eine Nummer („Bericht (2).txt“)
    BeideBehalten,
    Ueberspringen,
    /// Den ganzen Auftrag beenden
    Abbrechen,
    /// Regeln für Dateien, gelten ab da für alle weiteren: ersetzen, wenn die neue später geändert wurde, sonst
    /// überspringen
    NeuereBehalten,
    /// Ersetzen, wenn die neue größer ist, sonst überspringen
    GroessereBehalten,
    /// Bei gleichem Inhalt überspringen; bei anderem wird gefragt ([`Konflikt::verschieden`])
    GleicheUeberspringen,
}

impl Entscheidung {
    /// Eine Regel, die je Datei erst entscheidet; gilt immer für alle weiteren
    pub fn ist_regel(self) -> bool {
        matches!(self, Entscheidung::NeuereBehalten | Entscheidung::GroessereBehalten | Entscheidung::GleicheUeberspringen)
    }
}

/// Ein Eintrag, den es am Ziel schon gibt
#[derive(Debug)]
pub struct Konflikt<'a> {
    pub quelle: &'a Path,
    /// Das Vorhandene
    pub ziel: &'a Path,
    /// Beides Ordner: dann lässt sich zusammenführen
    pub beide_ordner: bool,
    /// Es können weitere Fragen kommen: dann lohnt „für alle“
    pub noch_mehr: bool,
    /// Gefragt, weil unter „Gleiche überspringen“ der Inhalt anders ist
    pub verschieden: bool,
    /// So viele Dateien hat das Foto, für das die Antwort gilt; 1 bei einer gewöhnlichen Datei
    pub dateien: usize,
    /// Größer als 0: eine andere Frage, einmal vor dem Verschieben. So viele Einträge tragen Schlagworte, Sterne oder
    /// Kommentare, die der Ordner `ziel` nicht speichern kann; `quelle` ist der erste. „Ersetzen“ heißt hier trotzdem
    /// verschieben, „Beide behalten“ nur kopieren, alles andere abbrechen.
    pub schlagworte: usize,
    /// Noch eine andere Frage, einmal vor dem Übertragen: Im Ordner `ziel` ist zu wenig Platz (gebraucht, frei). Nur
    /// „Abbrechen“ und „Überspringen“ brechen ab; geschätzt ist geschätzt.
    pub platz: Option<(u64, u64)>,
}

/// Auf diesen Dateisystemen belegt eine Kopie auf demselben Laufwerk erst einmal nichts
fn teilt_bloecke(dateisystem: &str) -> bool {
    matches!(dateisystem, "btrfs" | "xfs" | "bcachefs")
}

#[cfg(test)]
thread_local! {
    /// In Tests: so viel ist am Ziel frei, und Kopien teilen sich nichts
    static FREI: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Wie viel am Ziel frei ist und wie viel die `quellen` dort brauchen, wenn es nicht reicht. `None`: es reicht, oder
/// das Laufwerk sagt nichts Brauchbares (manche Netzlaufwerke melden 0).
fn platz_fehlt(quellen: &[PathBuf], ziel: &Path, umfang: &crate::eigenschaften::Umfang, abbruch: &AtomicBool) -> Option<(u64, u64)> {
    // Lücken in Dateien brauchen nichts; Netzlaufwerke nennen oft gar keine Blöcke
    let brauchen = |u: &crate::eigenschaften::Umfang| if u.belegt == 0 { u.bytes } else { u.bytes.min(u.belegt) };
    #[cfg(test)]
    if let Some(frei) = FREI.get() {
        return (frei < u64::MAX && umfang.bytes > frei).then_some((umfang.bytes, frei));
    }
    let l = crate::laufwerk::von(ziel).filter(|l| l.gesamt > 0)?;
    if brauchen(umfang) <= l.frei {
        return None;
    }
    if !teilt_bloecke(&l.dateisystem) {
        return Some((brauchen(umfang), l.frei));
    }
    let fremd: Vec<PathBuf> = quellen
        .iter()
        .filter(|q| crate::laufwerk::von(q).is_none_or(|q| q.geraet != l.geraet || q.dateisystem != l.dateisystem))
        .cloned()
        .collect();
    let gebraucht = match fremd.len() {
        0 => 0,
        n if n == quellen.len() => brauchen(umfang),
        _ => brauchen(&crate::eigenschaften::messen(&fremd, abbruch, |_| {})),
    };
    (gebraucht > l.frei).then_some((gebraucht, l.frei))
}

/// Fragt, wenn der Platz am Ziel nicht reicht. Falsch: lieber nicht anfangen.
fn trotz_platzmangel(quellen: &[PathBuf], ziel: &Path, umfang: &crate::eigenschaften::Umfang, steuerung: &Steuerung, fragen: &mut Fragen) -> bool {
    let (Some(quelle), Some(platz)) = (quellen.first(), platz_fehlt(quellen, ziel, umfang, &steuerung.abbruch)) else { return true };
    if steuerung.abgebrochen() {
        return true;
    }
    let k = Konflikt { quelle, ziel, beide_ordner: false, noch_mehr: false, verschieden: false, dateien: 1, schlagworte: 0, platz: Some(platz) };
    !matches!(fragen(&k).0, Entscheidung::Abbrechen | Entscheidung::Ueberspringen)
}

/// Vor dem Verschieben auf ein anderes Laufwerk (`quellen`): Gehen dort Schlagworte verloren, entscheidet, wer den
/// Auftrag gab. `None`: abgebrochen.
fn trotz_schlagworten(quellen: &[PathBuf], ziel: &Path, steuerung: &Steuerung, fragen: &mut Fragen) -> Option<Art> {
    if quellen.is_empty() || crate::schlagworte::moeglich(ziel) {
        return Some(Art::Verschieben);
    }
    let (schlagworte, erster) = crate::schlagworte::von_hand_versehen(quellen, &steuerung.abbruch);
    let Some(quelle) = erster else { return Some(Art::Verschieben) };
    let k = Konflikt { quelle: &quelle, ziel, beide_ordner: false, noch_mehr: false, verschieden: false, dateien: 1, schlagworte, platz: None };
    match fragen(&k).0 {
        Entscheidung::Ersetzen => Some(Art::Verschieben),
        Entscheidung::BeideBehalten => Some(Art::Kopieren),
        _ => None,
    }
}

/// Fragt nach einem [`Konflikt`]; antwortet mit der Entscheidung und ob sie für alle weiteren gleicher Art gilt.
pub type Fragen<'a> = dyn FnMut(&Konflikt) -> (Entscheidung, bool) + 'a;

/// Zwei gewöhnliche Dateien mit gleichem Inhalt (erst die Größe, dann Byte für Byte)
pub fn gleicher_inhalt(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(da), Ok(db)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else { return false };
    if !da.is_file() || !db.is_file() || da.len() != db.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut pa, mut pb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = match fa.read(&mut pa) {
            Ok(0) => return fb.read(&mut pb).is_ok_and(|m| m == 0),
            Ok(n) => n,
            Err(_) => return false,
        };
        if fb.read_exact(&mut pb[..n]).is_err() || pa[..n] != pb[..n] {
            return false;
        }
    }
}

/// Kopiert oder verschiebt `quellen` in den Ordner `ziel`. Was es dort schon gibt, bekommt eine Nummer.
pub fn uebertragen(quellen: &[PathBuf], ziel: &Path, art: Art) -> Bericht {
    uebertragen_mit(quellen, ziel, art, &Steuerung::default(), &mut |_| {}, &mut |_| (Entscheidung::BeideBehalten, true))
}

/// Wie [`uebertragen`], mit Zwischenständen an `melden`, Pause/Abbruch über `steuerung` und einer Rückfrage an
/// `fragen`, wenn es einen Eintrag am Ziel schon gibt. Ersetztes geht in den Papierkorb (`Bericht::ersetzt`).
pub fn uebertragen_mit(
    quellen: &[PathBuf],
    ziel: &Path,
    art: Art,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
    fragen: &mut Fragen,
) -> Bericht {
    uebertragen_voll(quellen, ziel, art, steuerung, melden, fragen, None)
}

pub(crate) fn uebertragen_voll(
    quellen: &[PathBuf],
    ziel: &Path,
    art: Art,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
    fragen: &mut Fragen,
    heim: Option<&Path>,
) -> Bericht {
    let mut bericht = Bericht::default();
    // Bevor nach etwas gesehen wird: Fehlt ein Laufwerk schon, sähe alles nach „gibt es nicht“ aus
    let ordner = quellen.iter().filter_map(|q| q.parent()).chain([ziel]);
    let mut melder = Melder::neu(steuerung, &Default::default(), melden);
    melder.wacht = Some(Wacht::neu(ordner, steuerung.einhaengungen.get().map(String::as_str)));
    match melder.erreichbar(ziel) {
        Ok(Ok(())) if ziel.is_dir() => {}
        Ok(_) => {
            bericht.fehler.push(tf!("„{}“ ist kein Ordner.", ziel.display()));
            return bericht;
        }
        Err(_) => {
            bericht.abgebrochen = true;
            return bericht;
        }
    }
    // Der Ordner und alles darüber, nach Nummern: Ein Ordner lässt sich auch über eine Verknüpfung oder ein zweites
    // Einhängen in sich selbst ziehen, da vergleicht der Pfad falsch
    let darueber: Vec<_> = fs::canonicalize(ziel).iter().flat_map(|z| z.ancestors()).filter_map(nummer).collect();
    let mut eintraege = Vec::new();
    for quelle in quellen {
        let Some(name) = quelle.file_name() else {
            bericht.fehler.push(tf!("„{}“ lässt sich nicht übertragen.", quelle.display()));
            continue;
        };
        let eigene = loop {
            match fs::symlink_metadata(quelle) {
                Ok(d) => break Some((d.dev(), d.ino())),
                Err(e) => match nochmal(&mut melder, &e, Some(quelle), None) {
                    Ok(true) => {}
                    Ok(false) => break None,
                    Err(_) => {
                        bericht.abgebrochen = true;
                        return bericht;
                    }
                },
            }
        };
        let Some(eigene) = eigene else {
            bericht.fehler.push(tf!("„{}“ gibt es nicht mehr.", quelle.display()));
            continue;
        };
        if art == Art::Verschieben && liegt_in(quelle, ziel) {
            bericht.uebersprungen += 1;
            continue;
        }
        if ziel.starts_with(quelle) || darueber.contains(&eigene) {
            bericht.fehler.push(tf!("„{}“ kann nicht in sich selbst landen.", name.to_string_lossy()));
            continue;
        }
        eintraege.push((quelle.clone(), name.to_os_string()));
    }

    // Gezählt wird, was wirklich Bytes bewegt: alles beim Kopieren, beim Verschieben nur über Laufwerksgrenzen
    let ziel_geraet = geraet(ziel);
    let zu_zaehlen: Vec<PathBuf> = eintraege
        .iter()
        .filter(|(q, _)| art == Art::Kopieren || geraet(q) != ziel_geraet)
        .map(|(q, _)| q.clone())
        .collect();
    let gewollt = art;
    let art = match art {
        Art::Verschieben => trotz_schlagworten(&zu_zaehlen, ziel, steuerung, fragen),
        Art::Kopieren => Some(art),
    };
    let Some(art) = art else {
        bericht.abgebrochen = true;
        return bericht;
    };
    bericht.nur_kopiert = art != gewollt;
    let umfang = crate::eigenschaften::messen(&zu_zaehlen, &steuerung.abbruch, |_| {});
    if !trotz_platzmangel(&zu_zaehlen, ziel, &umfang, steuerung, fragen) {
        bericht.abgebrochen = true;
        return bericht;
    }
    let gruppen: Vec<Vec<PathBuf>> = {
        let quellen: Vec<PathBuf> = eintraege.iter().map(|(q, _)| q.clone()).collect();
        if steuerung.fotos.load(Ordering::Relaxed) { fotogruppe::aufteilen(&quellen) } else { quellen.into_iter().map(|q| vec![q]).collect() }
    };
    melder.umfang(&umfang);
    let mut lauf = Lauf {
        art,
        melder,
        fragen,
        fuer_dateien: None,
        fuer_ordner: None,
        fuer_verschiedene: None,
        mehrere: gruppen.len() > 1,
        dateien: 1,
        foto_fehler: 0,
        bericht,
        oben: PathBuf::new(),
        heim,
        nur_genau: false,
        ueber: Ueber::default(),
    };
    if !zu_zaehlen.is_empty() {
        lauf.melder.anfang();
    }
    for dateien in &gruppen {
        let mut weiter = || match dateien.as_slice() {
            [quelle] => {
                lauf.oben.clone_from(quelle);
                lauf.eintrag(quelle, ziel, quelle.file_name().unwrap_or_default())
            }
            foto => lauf.foto(foto, ziel),
        };
        if steuerung.abgebrochen() || weiter().is_err() {
            lauf.bericht.abgebrochen = true;
            break;
        }
    }
    lauf.beenden()
}

/// Versucht noch einmal, was in einem Auftrag nicht ging ([`Bericht::gescheitert`]), jedes an seinen Platz. Beim
/// Verschieben verschwinden danach auch die Ordner am alten Ort, die dadurch leer sind.
pub fn noch_einmal(
    posten: &[Gescheitert],
    art: Art,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
    fragen: &mut Fragen,
) -> Bericht {
    let mut melder = Melder::neu(steuerung, &Default::default(), melden);
    let ordner = posten.iter().flat_map(|p| [p.quelle.parent(), p.ziel.parent()]).flatten();
    melder.wacht = Some(Wacht::neu(ordner, steuerung.einhaengungen.get().map(String::as_str)));
    let zu_zaehlen: Vec<PathBuf> = posten
        .iter()
        .filter(|p| art == Art::Kopieren || geraet(&p.quelle) != p.ziel.parent().and_then(geraet))
        .map(|p| p.quelle.clone())
        .collect();
    melder.umfang(&crate::eigenschaften::messen(&zu_zaehlen, &steuerung.abbruch, |_| {}));
    let mut lauf = Lauf {
        art,
        melder,
        fragen,
        fuer_dateien: None,
        fuer_ordner: None,
        fuer_verschiedene: None,
        mehrere: posten.len() > 1,
        dateien: 1,
        foto_fehler: 0,
        bericht: Bericht::default(),
        oben: PathBuf::new(),
        heim: None,
        nur_genau: false,
        ueber: Ueber::default(),
    };
    lauf.melder.anfang();
    for p in posten {
        lauf.oben.clone_from(&p.oben);
        let (Some(ordner), Some(name)) = (p.ziel.parent(), p.ziel.file_name()) else { continue };
        if steuerung.abgebrochen() || lauf.eintrag(&p.quelle, ordner, name).is_err() {
            lauf.bericht.abgebrochen = true;
            break;
        }
    }
    if art == Art::Verschieben {
        for p in posten {
            let leer = p.quelle.ancestors().skip(1).take_while(|o| o.starts_with(&p.oben));
            lauf.ueber.offen.extend(leer.map(|o| Offen::Ordner(o.to_path_buf())));
        }
    }
    lauf.beenden()
}

fn geraet(pfad: &Path) -> Option<u64> {
    nummer(pfad).map(|(geraet, _)| geraet)
}

/// Liegt `eintrag` in `ordner`? Auch, wenn beide auf verschiedenen Wegen dorthin führen.
fn liegt_in(eintrag: &Path, ordner: &Path) -> bool {
    let nummer = |p: &Path| fs::metadata(p).ok().map(|d| (d.dev(), d.ino()));
    eintrag.parent().is_some_and(|p| p == ordner || nummer(p).is_some_and(|n| nummer(ordner) == Some(n)))
}

/// Beim Verschieben auf ein anderes Laufwerk: Die Kopie liegt am Ziel, die Quelle ist noch da
enum Offen {
    Kopie { quelle: PathBuf, ziel: PathBuf, knoten: Knoten },
    /// Ein zusammengeführter Ordner: geht weg, wenn er leer ist
    Ordner(PathBuf),
}

/// Was ein Lauf braucht, sobald es über Laufwerksgrenzen geht
#[derive(Default)]
struct Ueber {
    teile: Option<Teile>,
    offen: Vec<Offen>,
    /// Das zuletzt Kopierte darin
    offen_nach: Option<PathBuf>,
    /// Umfang von `offen`: Einträge und Bytes
    wartet: (usize, u64),
    /// Je Laufwerk am Ziel; `None`: dort wird gleich jede Datei einzeln festgeschrieben
    fest: Vec<(u64, Option<Festschreiber>)>,
    /// Je Laufwerk der Quelle: siehe [`kopieren::genaues_dateisystem`]
    genau: Vec<(u64, bool)>,
    /// Je Laufwerk am Ziel: wie dorthin zu kopieren ist
    kopierweise: Vec<(u64, Wie)>,
    mountinfo: Option<String>,
    /// Wie oft das Ziel weg war, als das alles galt
    runde: u32,
}

impl Ueber {
    /// War das Ziel weg, gehören die gemerkten Nummern vielleicht zu etwas anderem
    fn auffrischen(&mut self, runde: u32) {
        if self.runde != runde {
            *self = Ueber { teile: self.teile.take(), offen: std::mem::take(&mut self.offen), wartet: self.wartet, offen_nach: self.offen_nach.take(), runde, ..Default::default() };
        }
    }

    /// Das Dateisystem, auf dem `ordner` liegt
    fn dateisystem(&mut self, ordner: &Path) -> String {
        let text = self.mountinfo.get_or_insert_with(|| fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
        let ordner = fs::canonicalize(ordner).unwrap_or_else(|_| ordner.to_path_buf());
        crate::laufwerk::einhaengung(text, &ordner).map(|(_, art, _)| art).unwrap_or_default()
    }

    /// Vor dem Kopieren nach `ordner`; `true`, wenn jede Datei einzeln festzuschreiben ist
    fn vorbereiten(&mut self, ordner: &Path) -> bool {
        let g = geraet(ordner).unwrap_or(0);
        if let Some((_, f)) = self.fest.iter().find(|(d, _)| *d == g) {
            return f.is_none();
        }
        let art = self.dateisystem(ordner);
        // Im Netz (und über FUSE) erfährt nur das Festschreiben der Datei selbst, ob sie angekommen ist
        let auf_der_platte = crate::eigenschaften::AUF_DER_PLATTE.contains(&art.as_str()) || art == "tmpfs";
        let f = if auf_der_platte { Festschreiber::oeffnen(ordner).ok() } else { None };
        let einzeln = f.is_none();
        self.fest.push((g, f));
        einzeln
    }

    /// Beim Kopieren bleibt das Original, deshalb reicht es meist, dass die Kopie im Zwischenspeicher liegt. Nicht auf
    /// Sticks und Karten (`stetig`), und nicht über FUSE: Dort erfährt nur das Festschreiben der Datei, ob sie
    /// angekommen ist (SMB und NFS des Kernels sagen es schon beim Schließen).
    fn kopierweise(&mut self, ordner: &Path) -> Wie {
        let g = geraet(ordner).unwrap_or(0);
        if let Some((_, wie)) = self.kopierweise.iter().find(|(d, _)| *d == g) {
            return *wie;
        }
        let art = self.dateisystem(ordner);
        let einzeln_fest = art.starts_with("fuse") && !crate::eigenschaften::AUF_DER_PLATTE.contains(&art.as_str());
        let wie = Wie { merken: false, einzeln_fest, stetig: !einzeln_fest && crate::wechsel::abziehbar(ordner) };
        self.kopierweise.push((g, wie));
        wie
    }

    fn genau(&mut self, quelle: &Path) -> bool {
        let g = geraet(quelle).unwrap_or(0);
        if let Some((_, genau)) = self.genau.iter().find(|(d, _)| *d == g) {
            return *genau;
        }
        let genau = kopieren::genaues_dateisystem(&self.dateisystem(quelle.parent().unwrap_or(Path::new("/"))));
        self.genau.push((g, genau));
        genau
    }
}

/// Eine Übertragung in Arbeit
struct Lauf<'a, 'b> {
    art: Art,
    melder: Melder<'a>,
    fragen: &'b mut Fragen<'b>,
    fuer_dateien: Option<Entscheidung>,
    fuer_ordner: Option<Entscheidung>,
    /// Unter „Gleiche überspringen“: was mit verschiedenen geschieht, wenn das für alle gilt
    fuer_verschiedene: Option<Entscheidung>,
    mehrere: bool,
    /// Bei einem Foto aus mehreren Dateien ihre Zahl, sonst 1; solange das so ist, geht keine Quelle weg
    dateien: usize,
    /// Zahl der Fehler, als dieses Foto begann
    foto_fehler: usize,
    bericht: Bericht,
    /// Der Eintrag des Auftrags, der gerade dran ist
    oben: PathBuf,
    heim: Option<&'b Path>,
    /// Ist der Name am Ziel inzwischen vergeben, ist das ein Fehler (Rückgängig), sonst bekommt der neue eine Nummer
    nur_genau: bool,
    ueber: Ueber,
}

/// Fehler, der den ganzen Auftrag beendet (abgebrochen)
struct Ende;

impl Lauf<'_, '_> {
    /// Überträgt `quelle` als `name` in `ordner`; fragt, wenn es den Namen dort schon gibt. Fehler einzelner Einträge
    /// landen im Bericht; `Err` heißt abgebrochen.
    fn eintrag(&mut self, quelle: &Path, ordner: &Path, name: &OsStr) -> Result<(), Ende> {
        self.melder.steuerung.weiter().map_err(|_| Ende)?;
        let ziel = ordner.join(name);
        if let Err(e) = self.melder.erreichbar(ordner).map_err(|_| Ende)? {
            return self.gescheitert(quelle, &ziel, e);
        }
        let Ok(vorhanden) = fs::symlink_metadata(&ziel) else {
            return self.einfach(quelle, &ziel);
        };
        // Kopie in denselben Ordner: das ist ein Duplikat, keine Frage wert
        if self.art == Art::Kopieren && liegt_in(quelle, ordner) {
            return self.einfach(quelle, &freier_name(ordner, name));
        }
        let quelle_ordner = fs::symlink_metadata(quelle).is_ok_and(|d| d.is_dir());
        let beide = quelle_ordner && vorhanden.is_dir();
        match self.entscheiden(quelle, &ziel, beide) {
            Entscheidung::Abbrechen => Err(Ende),
            // Regeln löst `entscheiden` schon auf; falls nicht, lieber nichts überschreiben
            Entscheidung::Ueberspringen
            | Entscheidung::NeuereBehalten
            | Entscheidung::GroessereBehalten
            | Entscheidung::GleicheUeberspringen => {
                self.uebergehen(quelle, ordner);
                Ok(())
            }
            Entscheidung::BeideBehalten => self.einfach(quelle, &freier_name(ordner, name)),
            Entscheidung::Zusammenfuehren if beide => self.zusammenfuehren(quelle, &ziel),
            Entscheidung::Zusammenfuehren | Entscheidung::Ersetzen => self.ersetzen(quelle, &ziel),
        }
    }

    /// `quelle` wird nicht übertragen; sie zählt trotzdem als erledigt, sonst kommt der Balken nie ans Ende
    fn uebergehen(&mut self, quelle: &Path, ordner: &Path) {
        self.bericht.nicht_ersetzt += 1;
        self.bericht.uebergangen.push(quelle.to_path_buf());
        let umfang = crate::eigenschaften::messen(&[quelle.to_path_buf()], &AtomicBool::new(false), |_| {});
        if self.art == Art::Kopieren || geraet(quelle) != geraet(ordner) {
            self.melder.stand.bytes += umfang.bytes * self.melder.steuerung.faktor();
            self.melder.stand.dateien += umfang.dateien;
        }
    }

    /// Ein Foto aus mehreren Dateien (die gezeigte zuerst). Es bleibt zusammen: Gibt es eine davon am Ziel schon, gilt
    /// eine Antwort für alle, und eine Nummer bekommen alle dieselbe. Geht beim Verschieben eine nicht mit, bleiben am
    /// alten Ort alle.
    fn foto(&mut self, dateien: &[PathBuf], ordner: &Path) -> Result<(), Ende> {
        self.melder.steuerung.weiter().map_err(|_| Ende)?;
        // Fehlt das Laufwerk, sähe am Ziel jeder Name frei aus
        if let Err(e) = self.melder.erreichbar(ordner).map_err(|_| Ende)? {
            let art = e.kind();
            for d in dateien {
                self.oben.clone_from(d);
                let name = d.file_name().unwrap_or_default();
                self.gescheitert(d, &ordner.join(name), e.raw_os_error().map_or_else(|| art.into(), io::Error::from_raw_os_error))?;
            }
            return Ok(());
        }
        for d in dateien {
            self.reihenfolge_wahren(&ordner.join(d.file_name().unwrap_or_default()));
        }
        let (offen, geschafft) = (self.ueber.offen.len(), self.bericht.ziele.len());
        let nochmal_ab = self.bericht.gescheitert.len();
        self.dateien = dateien.len();
        self.foto_fehler = self.bericht.fehler.len();
        let ergebnis = self.foto_dateien(dateien, ordner);
        self.dateien = 1;
        if self.art == Art::Verschieben && (ergebnis.is_err() || self.foto_gescheitert()) {
            // Auf dem anderen Laufwerk liegen schon Kopien: Sie bleiben dort (Rückgängig nimmt sie weg), das Original auch
            let mut unvollstaendig = false;
            // „Noch einmal versuchen“ nähme nur die eine Datei mit und risse das Foto doch noch auseinander
            self.bericht.gescheitert.truncate(nochmal_ab);
            for o in self.ueber.offen.split_off(offen) {
                if let Offen::Kopie { ziel, .. } = o {
                    self.bericht.geblieben.push(ziel);
                    unvollstaendig = true;
                }
            }
            // Auf demselben Laufwerk ging es ohne Kopie: zurück
            let mut zurueck = true;
            while self.bericht.ziele.len() > geschafft {
                let (Some(z), Some(q)) = (self.bericht.ziele.last(), self.bericht.quellen.last()) else { break };
                if umbenennen_sicher(z, q).is_err() {
                    zurueck = false;
                    break;
                }
                self.bericht.ziele.pop();
                self.bericht.quellen.pop();
                self.bericht.erledigt -= 1;
                unvollstaendig = true;
            }
            let name = dateien[0].file_name().unwrap_or_default().to_string_lossy();
            if !zurueck {
                let text = tf!("Vom Foto „{name}“ liegt ein Teil am neuen, der Rest noch am alten Ort.", name);
                self.bericht.fehler.push(text);
            } else if unvollstaendig {
                let text = tf!("Vom Foto „{name}“ ging nicht alles mit. Am alten Ort ist es noch vollständig.", name);
                self.bericht.fehler.push(text);
            }
        }
        self.vielleicht_abschliessen();
        ergebnis
    }

    fn foto_gescheitert(&self) -> bool {
        self.bericht.fehler.len() > self.foto_fehler
    }

    /// Eine Datei eines Fotos; beim Verschieben nicht mehr, wenn schon eine davor nicht ging
    fn foto_datei(&mut self, quelle: &Path, ziel: &Path, ersetzen: bool) -> Result<(), Ende> {
        if self.art == Art::Verschieben && self.foto_gescheitert() {
            return Ok(());
        }
        self.oben = quelle.to_path_buf();
        if ersetzen { self.ersetzen(quelle, ziel) } else { self.einfach(quelle, ziel) }
    }

    fn foto_dateien(&mut self, dateien: &[PathBuf], ordner: &Path) -> Result<(), Ende> {
        let dort = |d: &Path| ordner.join(d.file_name().unwrap_or_default());
        let belegt: Vec<&PathBuf> = dateien.iter().filter(|d| fs::symlink_metadata(dort(d)).is_ok()).collect();
        let Some(&erste) = belegt.first() else {
            return dateien.iter().try_for_each(|d| self.foto_datei(d, &dort(d), false));
        };
        // Kopie in denselben Ordner: das ist ein Duplikat, keine Frage wert
        let duplikat = self.art == Art::Kopieren && liegt_in(erste, ordner);
        let gleich = |d: &Path| gleicher_inhalt(d, &dort(d));
        let mut e = if duplikat { Entscheidung::BeideBehalten } else { self.entscheiden(erste, &dort(erste), false) };
        // „Gleiche überspringen“ meint alle seine Dateien
        if e == Entscheidung::Ueberspringen && self.fuer_dateien == Some(Entscheidung::GleicheUeberspringen) && gleich(erste) {
            if let Some(andere) = belegt.iter().find(|d| !gleich(d)) {
                e = self.entscheiden(andere, &dort(andere), false);
            }
        }
        match e {
            Entscheidung::Abbrechen => Err(Ende),
            Entscheidung::BeideBehalten => {
                let stamm = fotogruppe::freier_stamm(ordner, fotogruppe::stamm(dateien).unwrap_or_default());
                let Some(paare) = fotogruppe::mit_stamm(dateien, &stamm) else { return Ok(()) };
                paare.iter().try_for_each(|(d, neu)| self.foto_datei(d, &dort(neu), false))
            }
            Entscheidung::Ersetzen | Entscheidung::Zusammenfuehren => {
                dateien.iter().try_for_each(|d| self.foto_datei(d, &dort(d), belegt.contains(&d)))
            }
            _ => {
                // Liegt dort schon ein Teil desselben Fotos, kommt dazu, was fehlt; neben ein anderes kommt nichts
                let dasselbe = belegt.len() < dateien.len() && belegt.iter().all(|d| gleich(d));
                dateien.iter().try_for_each(|d| {
                    if dasselbe && !belegt.contains(&d) {
                        return self.foto_datei(d, &dort(d), false);
                    }
                    self.uebergehen(d, ordner);
                    Ok(())
                })
            }
        }
    }

    fn entscheiden(&mut self, quelle: &Path, ziel: &Path, beide: bool) -> Entscheidung {
        let ordner = |p: &Path| fs::symlink_metadata(p).is_ok_and(|d| d.is_dir());
        // Eine Datei anstelle eines Ordners (oder umgekehrt): „für alle weiteren Dateien“ meint das nicht. Überspringen
        // und beide behalten kosten nichts und gelten weiter.
        if !beide && ordner(quelle) != ordner(ziel) {
            return match self.fuer_dateien {
                Some(e @ (Entscheidung::Ueberspringen | Entscheidung::BeideBehalten)) => e,
                _ => {
                    let k = Konflikt { quelle, ziel, beide_ordner: false, noch_mehr: false, verschieden: false, dateien: self.dateien, schlagworte: 0, platz: None };
                    (self.fragen)(&k).0
                }
            };
        }
        let gemerkt = if beide { self.fuer_ordner } else { self.fuer_dateien };
        if let Some(e) = gemerkt {
            return self.regel_anwenden(e, quelle, ziel, beide);
        }
        let k = Konflikt { quelle, ziel, beide_ordner: beide, noch_mehr: self.mehrere, verschieden: false, dateien: self.dateien, schlagworte: 0, platz: None };
        let (e, fuer_alle) = (self.fragen)(&k);
        if (fuer_alle || e.ist_regel()) && e != Entscheidung::Abbrechen {
            if beide {
                self.fuer_ordner = Some(e);
            } else {
                self.fuer_dateien = Some(e);
            }
        }
        self.regel_anwenden(e, quelle, ziel, beide)
    }

    /// Macht aus einer Regel die Entscheidung für dieses eine Paar
    fn regel_anwenden(&mut self, e: Entscheidung, quelle: &Path, ziel: &Path, beide: bool) -> Entscheidung {
        // Zwei Ordner: Regeln gelten für Dateien; zusammenführen, dann entscheidet sie Datei für Datei
        if beide && e.ist_regel() {
            return Entscheidung::Zusammenfuehren;
        }
        let behalten = |neu_besser: bool| if neu_besser { Entscheidung::Ersetzen } else { Entscheidung::Ueberspringen };
        match e {
            Entscheidung::NeuereBehalten => {
                let zeit = |p: &Path| fs::symlink_metadata(p).and_then(|d| d.modified()).ok();
                behalten(match (zeit(quelle), zeit(ziel)) {
                    (Some(q), Some(z)) => neuer(q, z),
                    (q, z) => q > z,
                })
            }
            Entscheidung::GroessereBehalten => {
                let groesse = |p: &Path| fs::symlink_metadata(p).map(|d| d.len()).unwrap_or(0);
                behalten(groesse(quelle) > groesse(ziel))
            }
            Entscheidung::GleicheUeberspringen => {
                if gleicher_inhalt(quelle, ziel) {
                    return Entscheidung::Ueberspringen;
                }
                let e = match self.fuer_verschiedene {
                    Some(e) => e,
                    None => {
                        let k = Konflikt { quelle, ziel, beide_ordner: false, noch_mehr: self.mehrere, verschieden: true, dateien: self.dateien, schlagworte: 0, platz: None };
                        let (e, fuer_alle) = (self.fragen)(&k);
                        if fuer_alle && e != Entscheidung::Abbrechen {
                            self.fuer_verschiedene = Some(e);
                        }
                        e
                    }
                };
                match e {
                    Entscheidung::GleicheUeberspringen => Entscheidung::Ueberspringen,
                    Entscheidung::NeuereBehalten | Entscheidung::GroessereBehalten => self.regel_anwenden(e, quelle, ziel, false),
                    e => e,
                }
            }
            e => e,
        }
    }

    /// Fehler eines Eintrags in den Bericht; nur Abbruch beendet den Lauf
    fn fehler(&mut self, pfad: &Path, ergebnis: io::Result<()>) -> Result<(), Ende> {
        match ergebnis {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Err(Ende),
            Err(e) => {
                let name = pfad.file_name().unwrap_or(pfad.as_os_str()).to_string_lossy();
                // [`schon_da`] nennt den Namen selbst
                let satz = e.kind() == io::ErrorKind::AlreadyExists && e.raw_os_error().is_none();
                self.bericht.fehler.push(if satz { e.to_string() } else { tf!("„{}“: {}", name, fehlertext(&e)) });
                Ok(())
            }
        }
    }

    /// Wie [`Lauf::fehler`], für einen Eintrag, der nicht nach `ziel` kam: Den bietet nexplorer noch einmal an
    fn gescheitert(&mut self, quelle: &Path, ziel: &Path, e: io::Error) -> Result<(), Ende> {
        if lohnt_noch_einmal(&e) && !self.nur_genau {
            let (quelle, ziel, oben) = (quelle.to_path_buf(), ziel.to_path_buf(), self.oben.clone());
            self.bericht.gescheitert.push(Gescheitert { quelle, ziel, oben });
        }
        self.fehler(quelle, Err(e))
    }

    /// Überträgt an einen freien Ort: umbenennen, wo es geht, sonst kopieren. Beim Verschieben geht die Quelle erst in
    /// [`Lauf::abschliessen`] weg.
    fn einfach(&mut self, quelle: &Path, ziel: &Path) -> Result<(), Ende> {
        if self.art == Art::Verschieben {
            match self.an_platz(quelle, ziel) {
                Ok(ziel) => {
                    self.reihenfolge_wahren(&ziel);
                    self.bericht.geschafft(quelle, ziel);
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
                Err(e) => return self.gescheitert(quelle, ziel, e),
            }
        }
        let r = self.daneben(quelle, ziel).and_then(|(teil, kopie)| match self.an_platz(&teil, ziel) {
            Ok(ziel) => Ok((ziel, kopie)),
            Err(e) => {
                self.teil_weg(&teil);
                Err(e)
            }
        });
        match r {
            Ok((ziel, kopie)) => {
                self.kopiert(quelle, ziel, kopie);
                Ok(())
            }
            Err(e) => self.gescheitert(quelle, ziel, e),
        }
    }

    /// Eine Kopie, die doch nicht gebraucht wird. Ist ihr Laufwerk weg, räumt sie der nächste Start weg.
    fn teil_weg(&mut self, teil: &Path) {
        let weg = self.melder.wacht.as_ref().is_some_and(|w| w.rest_liegt) || entfernen(teil).is_err();
        if let (true, Some(w)) = (weg, &mut self.melder.wacht) {
            w.rest_liegt = true;
        }
    }

    /// Kopiert `quelle` unter einem vorläufigen Namen neben `ziel`: Eine halbe Kopie sieht nie aus wie eine ganze, auch
    /// nicht nach einem Absturz.
    fn daneben(&mut self, quelle: &Path, ziel: &Path) -> io::Result<(PathBuf, Kopie)> {
        let ordner = ziel.parent().unwrap_or(Path::new("/"));
        self.ueber.auffrischen(self.melder.ziel_war_weg());
        if let Some(w) = &mut self.melder.wacht {
            w.fest_oeffnen(ordner);
        }
        let mut wie = self.ueber.kopierweise(ordner);
        if self.art == Art::Verschieben {
            wie = Wie { merken: true, einzeln_fest: self.ueber.vorbereiten(ordner), ..wie };
        }
        let teil = self.ueber.teile.get_or_insert_with(Teile::neu).neben(ziel);
        let kopie = kopieren(quelle, &teil, wie, &mut self.melder)?;
        Ok((teil, kopie))
    }

    /// Benennt um, ohne zu überschreiben. Hat inzwischen jemand anders den Namen belegt, bekommt der Eintrag eine Nummer.
    fn an_platz(&mut self, von: &Path, ziel: &Path) -> io::Result<PathBuf> {
        let mut dort = ziel.to_path_buf();
        let ordner = ziel.parent().unwrap_or(Path::new("/"));
        let mut erneut = false;
        let mut versuche = 0;
        while versuche < 10 {
            let r = stoerung("umbenennen", von, 0).and_then(|()| umbenennen_sicher(von, &dort)).and_then(|()| {
                // Nie in den leeren Ordner unter einem verschwundenen Laufwerk
                if geraet(&dort).is_some_and(|g| self.melder.fremd(ordner, g)) {
                    umbenennen_sicher(&dort, von)?;
                    return Err(nicht_da());
                }
                stoerung("umbenannt", von, 0)
            });
            versuche += 1;
            match r {
                Ok(()) => {
                    if let Some(w) = &mut self.melder.wacht {
                        w.umbenannt(von, &dort);
                    }
                    return Ok(dort);
                }
                // Hatte schon geklappt, nur die Antwort kam nicht mehr an
                Err(e) if erneut && e.kind() == io::ErrorKind::NotFound && nummer(von).is_none() && nummer(&dort).is_some() => {
                    if let Some(w) = &mut self.melder.wacht {
                        w.umbenannt(von, &dort);
                    }
                    return Ok(dort);
                }
                Err(e) if e.kind() != io::ErrorKind::CrossesDevices && nochmal(&mut self.melder, &e, Some(von), Some(&dort))? => {
                    erneut = true;
                    versuche = 0;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && !self.nur_genau => {
                    dort = freier_name(ziel.parent().unwrap_or(Path::new("/")), ziel.file_name().unwrap_or_default());
                }
                Err(e) => return Err(e),
            }
        }
        Err(schon_da(ziel))
    }

    /// Die Kopie liegt an ihrem Platz
    fn kopiert(&mut self, quelle: &Path, ziel: PathBuf, kopie: Kopie) {
        self.bericht.fehler.extend(kopie.fehler);
        if !self.nur_genau {
            self.bericht.gescheitert.extend(kopie.gescheitert.into_iter().map(|q| {
                let ziel = q.strip_prefix(quelle).map_or_else(|_| ziel.clone(), |rest| ziel.join(rest));
                Gescheitert { quelle: q, ziel, oben: self.oben.clone() }
            }));
        }
        if self.art == Art::Kopieren {
            self.bericht.geschafft(quelle, ziel);
            return;
        }
        self.ueber.offen_nach = Some(ziel.clone());
        self.ueber.wartet.0 += kopie.knoten.anzahl();
        self.ueber.wartet.1 += kopie.knoten.bytes();
        self.ueber.offen.push(Offen::Kopie { quelle: quelle.to_path_buf(), ziel, knoten: kopie.knoten });
        if self.dateien == 1 {
            self.vielleicht_abschliessen();
        }
    }

    /// Liegt an `ziel`, darin oder darüber schon eine Kopie, deren Quelle noch weg muss, geht die jetzt: Im Bericht steht
    /// sonst zuerst, was erst danach geschah, und Rückgängig gäbe jedem Namen den Inhalt des anderen.
    fn reihenfolge_wahren(&mut self, ziel: &Path) {
        let dort = |o: &Offen| matches!(o, Offen::Kopie { ziel: z, .. } if z.starts_with(ziel) || ziel.starts_with(z));
        if self.dateien == 1 && self.ueber.offen.iter().any(dort) {
            self.abschliessen();
        }
    }

    fn vielleicht_abschliessen(&mut self) {
        if self.ueber.wartet.0 > HOECHSTENS_OFFEN.0 || self.ueber.wartet.1 > HOECHSTENS_OFFEN.1 {
            self.abschliessen();
        }
    }

    /// Alles fest auf die Datenträger am Ziel. War eines zwischendurch weg, ist danach nachgesehen, was ankam.
    fn festschreiben(&mut self) -> io::Result<()> {
        loop {
            let runde = self.melder.ziel_war_weg();
            let wohin = self.ueber.offen_nach.clone().unwrap_or_default();
            if self.ueber.runde != runde {
                // Was vor dem Ausfall auf einen Stick oder ins Netz ging, hat `nochmal` geprüft
                self.ueber.auffrischen(runde);
                let platte = self.melder.wacht.as_ref().is_some_and(|w| w.auf_fester_platte(&wohin));
                if let (true, Some(o)) = (platte, wohin.parent()) {
                    self.ueber.vorbereiten(o);
                }
            }
            let mut r = stoerung("festschreiben", &wohin, 0);
            for (_, f) in &self.ueber.fest {
                if let Some(f) = f {
                    r = r.and(f.festschreiben());
                }
            }
            let r = match (r, &mut self.melder.wacht) {
                (Ok(()), Some(w)) => w.festschreiben(),
                (r, _) => r.map_err(|e| (e, wohin)),
            };
            match r {
                Ok(()) => return Ok(()),
                Err((e, wo)) => {
                    if !nochmal(&mut self.melder, &e, None, Some(&wo))? {
                        return Err(e);
                    }
                }
            }
        }
    }

    /// Der Schluss des Auftrags
    fn beenden(mut self) -> Bericht {
        self.abschliessen();
        // Beim Kopieren auf einen Stick: noch hier, damit ein Ausfall jetzt auch nur ein Warten ist. Einen anderen
        // Fehler meldet [`crate::wechsel::abschluss`].
        let unterwegs = self.melder.wacht.as_ref().is_some_and(|w| w.auf_stick_unterwegs());
        if unterwegs && !self.bericht.abgebrochen {
            self.melder.phase(Phase::Festschreiben);
            if self.festschreiben().is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {
                self.bericht.abgebrochen = true;
            }
            self.melder.phase(Phase::Kopieren);
        }
        if let Some(w) = self.melder.wacht.take() {
            for (quelle, ziel, grund) in w.verloren {
                let name = quelle.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.bericht.fehler.push(tf!(
                    "„{}“ ist vielleicht nicht heil angekommen, als die Verbindung weg war: {grund}",
                    name,
                    grund
                ));
                if !self.nur_genau {
                    self.bericht.gescheitert.push(Gescheitert { oben: quelle.clone(), quelle, ziel });
                }
            }
            if let (true, Some(t)) = (w.rest_liegt, &mut self.ueber.teile) {
                t.rest_liegt = true;
            }
        }
        self.melder.schluss();
        self.bericht
    }

    /// Der zweite Teil des Verschiebens auf ein anderes Laufwerk: die Kopien fest auf den Datenträger schreiben, dann
    /// aus der Quelle löschen, was wirklich kopiert wurde. Klappt das Festschreiben nicht, bleibt die Quelle ganz.
    fn abschliessen(&mut self) {
        let offen = std::mem::take(&mut self.ueber.offen);
        self.ueber.wartet = (0, 0);
        let kopien = offen.iter().filter(|o| matches!(o, Offen::Kopie { .. })).count();
        let mut fest = Ok(());
        if kopien > 0 {
            self.melder.phase(Phase::Festschreiben);
            fest = self.festschreiben();
            self.melder.phase(Phase::Aufraeumen);
        }
        let abgebrochen = fest.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Interrupted);
        self.bericht.abgebrochen |= abgebrochen;
        if let (Err(e), false) = (&fest, abgebrochen) {
            self.bericht.fehler.push(tf!(
                "Die Kopien ließen sich nicht fest auf den Datenträger schreiben ({}). Am alten Ort ist noch alles da.",
                fehlertext(e)
            ));
        }
        for o in offen {
            match o {
                Offen::Kopie { ziel, .. } if fest.is_err() => self.bericht.geblieben.push(ziel),
                // Abgebrochen: was noch nicht gelöscht ist, bleibt
                Offen::Kopie { ziel, .. } if self.melder.steuerung.abgebrochen() && self.melder.ziel_war_weg() > 0 => {
                    self.bericht.geblieben.push(ziel)
                }
                Offen::Kopie { quelle, ziel, knoten } => {
                    let genau = self.ueber.genau(&quelle);
                    let Entfernt { ganz, teile, fehler } =
                        kopieren::quelle_entfernen(&quelle, &ziel, &knoten, genau, &mut self.melder);
                    self.bericht.fehler.extend(fehler);
                    if ganz {
                        self.bericht.geschafft(&quelle, ziel);
                    } else {
                        self.bericht.erledigt += 1;
                        self.bericht.geblieben.push(ziel);
                        for (von, nach) in teile {
                            self.bericht.quellen.push(von);
                            self.bericht.ziele.push(nach);
                        }
                    }
                }
                Offen::Ordner(ordner) => {
                    let vorher = fs::symlink_metadata(&ordner).ok();
                    let oben = ordner.parent().and_then(geraet);
                    if let (Ok(()), Some(m), Some(geraet)) = (fs::remove_dir(&ordner), vorher, oben) {
                        self.bericht.aufgeloest.push(Aufgeloest { pfad: ordner, modus: m.mode() & 0o7777, geraet });
                    }
                }
            }
        }
        if kopien > 0 {
            self.melder.phase(Phase::Kopieren);
        }
    }

    /// Das Neue erst daneben, dann das Alte in den Papierkorb, dann das Neue an seinen Platz: So geht nie beides
    /// verloren, auch nicht bei Abbruch oder vollem Laufwerk.
    fn ersetzen(&mut self, quelle: &Path, ziel: &Path) -> Result<(), Ende> {
        let vorhanden = nummer(ziel);
        let oben = quelle.parent().and_then(|p| fs::canonicalize(p).ok()).unwrap_or_default();
        if quelle.starts_with(ziel) || oben.ancestors().any(|o| nummer(o) == vorhanden) {
            let name = quelle.file_name().unwrap_or_default().to_string_lossy();
            self.bericht.fehler.push(tf!("„{}“ liegt in dem, was es ersetzen soll.", name));
            return Ok(());
        }
        if verweist_auf(quelle, ziel) {
            let name = quelle.file_name().unwrap_or_default().to_string_lossy();
            self.bericht.fehler.push(tf!("„{}“ ist eine Verknüpfung auf das, was sie ersetzen soll.", name));
            return Ok(());
        }
        let ordner = ziel.parent().unwrap_or(Path::new("/"));
        // Auf demselben Laufwerk nur eine Probe, ob es geht: Bis das Alte im Papierkorb liegt (ohne eigenen Papierkorb
        // dauert das), bleibt das Original unter seinem Namen, wo es ist
        let mut neuname = OsString::from(".");
        neuname.push(kuerzen(ziel.file_name().unwrap_or_default(), 120));
        neuname.push(".nexplorer-neu");
        let neu = freier_name(ordner, &neuname);
        self.reihenfolge_wahren(ziel);
        let umbenannt = match self.art {
            Art::Kopieren => Err(io::ErrorKind::CrossesDevices.into()),
            Art::Verschieben => self.an_platz(quelle, &neu),
        };
        let (teil, kopie) = match umbenannt {
            Ok(neu) => {
                if let Err(e) = self.an_platz(&neu, quelle) {
                    let name = quelle.file_name().unwrap_or_default().to_string_lossy();
                    self.bericht.fehler.push(tf!("„{}“ liegt noch als „{}“ da.", quelle.display(), neu.display()));
                    self.bericht.fehler.push(tf!("„{}“: {}", name, fehlertext(&e)));
                    return Ok(());
                }
                (quelle.to_path_buf(), None)
            }
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => match self.daneben(quelle, ziel) {
                Ok((teil, kopie)) => (teil, Some(kopie)),
                Err(e) => return self.gescheitert(quelle, ziel, e),
            },
            Err(e) => return self.gescheitert(quelle, ziel, e),
        };
        let zurueck = || match &kopie {
            None => Ok(()),
            Some(_) => entfernen(&teil),
        };
        // Wo es keinen Papierkorb gibt, wird das Alte in den im Heimverzeichnis kopiert; der Balken bleibt, wo er ist
        let mut erneut = false;
        let weg = loop {
            let melder = &mut self.melder;
            let r = crate::papierkorb::weglegen(ziel, self.heim, melder.steuerung, &mut |s| {
                melder.stand.aktuell = s.aktuell.clone();
                melder.stand.weg = s.weg.clone();
                (melder.melden)(&melder.stand);
            });
            self.melder.stand.weg = None;
            match r {
                // Ging schon beim ersten Mal weg
                Err(e) if erneut && e.kind() == io::ErrorKind::NotFound && self.da_und_frei(ziel) => break Ok(None),
                Err(e) => match nochmal(&mut self.melder, &e, None, Some(ziel)) {
                    Ok(true) => erneut = true,
                    Ok(false) => break Err(e),
                    Err(e) => break Err(e),
                },
                Ok(w) => break Ok(Some(w)),
            }
        };
        let weg = match weg {
            Ok(w) => w,
            Err(e) => {
                let _ = zurueck();
                if e.kind() == io::ErrorKind::Interrupted {
                    return Err(Ende);
                }
                let name = ziel.file_name().unwrap_or_default().to_string_lossy();
                self.bericht.fehler.push(tf!("„{}“ ließ sich nicht in den Papierkorb legen: {}", name, fehlertext(&e)));
                return Ok(());
            }
        };
        if let Some(w) = weg {
            self.bericht.ersetzt.push(w);
            self.bericht.ersetzt_nach.push(self.bericht.ziele.len());
        }
        let ziel = match self.an_platz(&teil, ziel) {
            Ok(z) => z,
            Err(e) => {
                let _ = zurueck();
                return self.gescheitert(quelle, ziel, e);
            }
        };
        match kopie {
            None => self.bericht.geschafft(quelle, ziel),
            Some(k) => self.kopiert(quelle, ziel, k),
        }
        Ok(())
    }

    /// Legt an, was von `ordner` fehlt, wenn es `von` gibt; nie in den leeren Ordner unter einem fehlenden Laufwerk
    fn ordner_bereit(&mut self, von: &Path, ordner: &Path) -> io::Result<()> {
        loop {
            let da = ordner.ancestors().find(|o| fs::symlink_metadata(o).is_ok()).unwrap_or(Path::new("/"));
            let fremd = !ordner.is_dir() && !self.melder.wacht.as_ref().is_none_or(|w| w.eingehaengt(ordner))
                || geraet(da).is_some_and(|g| self.melder.fremd(ordner, g));
            let r = if fremd { Err(nicht_da()) } else { fs::symlink_metadata(von).and_then(|_| fs::create_dir_all(ordner)) };
            match r {
                Ok(()) => return Ok(()),
                Err(e) if nochmal(&mut self.melder, &e, Some(von), Some(&ordner.join("x")))? => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Ist der Ordner erreichbar und der Name darin frei?
    fn da_und_frei(&mut self, ziel: &Path) -> bool {
        ziel.parent().is_some_and(|o| matches!(self.melder.erreichbar(o), Ok(Ok(())))) && nummer(ziel).is_none()
    }

    /// Legt den Inhalt von `quelle` in den vorhandenen Ordner `ziel`; beim Verschieben verschwindet `quelle` danach,
    /// wenn sie leer ist.
    fn zusammenfuehren(&mut self, quelle: &Path, ziel: &Path) -> Result<(), Ende> {
        self.mehrere = true;
        let mut namen = loop {
            let r = fs::read_dir(quelle).and_then(|l| l.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>());
            match r {
                Ok(namen) => break namen,
                Err(e) => match nochmal(&mut self.melder, &e, Some(quelle), None) {
                    Ok(true) => {}
                    Ok(false) => return self.gescheitert(quelle, ziel, e),
                    Err(_) => return Err(Ende),
                },
            }
        };
        namen.sort();
        for name in namen {
            self.eintrag(&quelle.join(&name), ziel, &name)?;
        }
        if self.art == Art::Verschieben {
            // Was auf ein anderes Laufwerk ging, liegt noch darin: erst mit ihm zusammen
            self.ueber.offen.push(Offen::Ordner(quelle.to_path_buf()));
        }
        Ok(())
    }
}

/// Verschiebt je Paar (von, nach) genau dorthin (für Rückgängig): legt fehlende Ordner an, überschreibt nie, kopiert
/// über Laufwerksgrenzen. Was nicht ging, fehlt in `Bericht::quellen`.
pub fn verschieben_genau(paare: &[(PathBuf, PathBuf)], steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand)) -> Bericht {
    let mut melder = Melder::neu(steuerung, &Default::default(), melden);
    let ordner = paare.iter().flat_map(|(von, nach)| [von.parent(), nach.parent()]).flatten();
    melder.wacht = Some(Wacht::neu(ordner, steuerung.einhaengungen.get().map(String::as_str)));
    let ueber: Vec<PathBuf> = paare
        .iter()
        .filter(|(von, nach)| {
            let ordner = nach.ancestors().skip(1).find(|o| fs::symlink_metadata(o).is_ok());
            ordner.and_then(geraet) != geraet(von)
        })
        .map(|(von, _)| von.clone())
        .collect();
    let umfang = crate::eigenschaften::messen(&ueber, &steuerung.abbruch, |_| {});
    melder.umfang(&umfang);
    let mut lauf = Lauf {
        art: Art::Verschieben,
        melder,
        fragen: &mut |_| (Entscheidung::Ueberspringen, false),
        fuer_dateien: None,
        fuer_ordner: None,
        fuer_verschiedene: None,
        mehrere: false,
        dateien: 1,
        foto_fehler: 0,
        bericht: Bericht::default(),
        oben: PathBuf::new(),
        heim: None,
        nur_genau: true,
        ueber: Ueber::default(),
    };
    if !ueber.is_empty() {
        lauf.melder.anfang();
    }
    for (von, nach) in paare {
        if steuerung.abgebrochen() {
            lauf.bericht.abgebrochen = true;
            break;
        }
        let ordner = nach.parent().unwrap_or(Path::new("/"));
        let ergebnis = if fs::symlink_metadata(nach).is_ok() {
            lauf.fehler(von, Err(schon_da(nach)))
        } else {
            match lauf.ordner_bereit(von, ordner) {
                Ok(()) => lauf.einfach(von, nach),
                Err(e) => lauf.fehler(von, Err(e)),
            }
        };
        if ergebnis.is_err() {
            lauf.bericht.abgebrochen = true;
            break;
        }
    }
    lauf.beenden()
}

/// Wie [`verschieben_genau`], für einen Eintrag. `Err`, wenn auch nur ein Teil davon am alten Ort blieb.
pub fn verschieben_nach(quelle: &Path, ziel: &Path, steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand)) -> io::Result<()> {
    if fs::symlink_metadata(ziel).is_ok() {
        return Err(schon_da(ziel));
    }
    if let Some(ordner) = ziel.parent() {
        fs::create_dir_all(ordner)?;
    }
    match umbenennen_sicher(quelle, ziel) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        r => return r,
    }
    let bericht = verschieben_genau(&[(quelle.to_path_buf(), ziel.to_path_buf())], steuerung, melden);
    if bericht.geblieben.is_empty() && !bericht.quellen.is_empty() {
        return Ok(());
    }
    // Wer hier fragt, nennt den Eintrag selbst
    let name = tf!("„{}“: ", quelle.file_name().unwrap_or_default().to_string_lossy());
    Err(match bericht.fehler.into_iter().next() {
        Some(f) => io::Error::other(f.strip_prefix(&name).unwrap_or(&f).to_string()),
        None => io::Error::new(io::ErrorKind::Interrupted, "abgebrochen"),
    })
}

/// Benennt um, ohne je etwas zu überschreiben (renameat2 mit RENAME_NOREPLACE). Fehler `AlreadyExists`, wenn es das
/// Ziel schon gibt, `CrossesDevices` über Laufwerksgrenzen.
pub fn umbenennen_sicher(von: &Path, nach: &Path) -> io::Result<()> {
    match umbenennen_roh(von, nach) {
        // Ein Ordner ohne Schreibrecht lässt sich nicht in einen anderen Ordner verschieben (sein „..“ ändert sich)
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied && von.parent() != nach.parent() => {
            let Ok(d) = fs::symlink_metadata(von) else { return Err(e) };
            let rechte = d.permissions();
            if !d.is_dir() || rechte.mode() & 0o200 != 0 {
                return Err(e);
            }
            fs::set_permissions(von, fs::Permissions::from_mode(rechte.mode() | 0o200)).map_err(|_| e)?;
            let r = umbenennen_roh(von, nach);
            let _ = fs::set_permissions(if r.is_ok() { nach } else { von }, rechte);
            r
        }
        r => r,
    }
}

fn umbenennen_roh(von: &Path, nach: &Path) -> io::Result<()> {
    let a = CString::new(von.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let b = CString::new(nach.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: zwei gültige, nullterminierte Pfade
    let r = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        // Manche Dateisysteme (FUSE, ältere Netzlaufwerke) kennen RENAME_NOREPLACE nicht
        Some(libc::EINVAL) | Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP) => {
            if fs::symlink_metadata(nach).is_ok() {
                return Err(schon_da(nach));
            }
            fs::rename(von, nach)
        }
        Some(libc::EEXIST) => Err(schon_da(nach)),
        _ => Err(e),
    }
}

/// Ist `quelle` eine Verknüpfung, die auf `ziel` (oder etwas darin) zeigt? An dessen Stelle zeigte sie auf sich selbst.
fn verweist_auf(quelle: &Path, ziel: &Path) -> bool {
    let verknuepfung = |p: &Path| fs::symlink_metadata(p).is_ok_and(|d| d.file_type().is_symlink());
    verknuepfung(quelle)
        && !verknuepfung(ziel)
        && matches!((fs::canonicalize(quelle), fs::canonicalize(ziel)), (Ok(q), Ok(z)) if q.starts_with(&z))
}

/// Ist `a` neuer als `b`? FAT und manche Netzlaufwerke merken sich nur ganze Sekunden (FAT jede zweite), andere etwas
/// gröber als Linux: So viel darf eine unveränderte Kopie abweichen.
pub(crate) fn neuer(a: SystemTime, b: SystemTime) -> bool {
    let ganze = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).is_ok_and(|d| d.subsec_nanos() == 0);
    let spielraum = if ganze(a) || ganze(b) { crate::angleichen::UNGENAU } else { Duration::from_millis(10) };
    a.duration_since(b).is_ok_and(|v| v > spielraum)
}

fn schon_da(pfad: &Path) -> io::Error {
    let name = pfad.file_name().unwrap_or(pfad.as_os_str()).to_string_lossy();
    io::Error::new(io::ErrorKind::AlreadyExists, tf!("„{}“ gibt es dort schon", name))
}

/// Löscht eine Datei, eine Verknüpfung oder einen Ordner mit allem darin. Eigene Ordner ohne Schreibrecht (Go legt so
/// seinen Zwischenspeicher an) bekommen es vorher, sonst würde man sie nie los.
pub(crate) fn entfernen(pfad: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(pfad)?.is_dir() {
        return fs::remove_file(pfad);
    }
    match fs::remove_dir_all(pfad) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            freigeben(pfad);
            fs::remove_dir_all(pfad)
        }
        r => r,
    }
}

/// Gibt einem Ordner und allen darin Lese- und Schreibrecht für den Besitzer; Dateien und Verknüpfungen bleiben, wie
/// sie sind.
pub(crate) fn freigeben(ordner: &Path) {
    let Ok(d) = fs::symlink_metadata(ordner) else { return };
    if !d.is_dir() {
        return;
    }
    let modus = d.permissions().mode();
    if modus & 0o700 != 0o700 {
        let _ = fs::set_permissions(ordner, fs::Permissions::from_mode(modus | 0o700));
    }
    for e in fs::read_dir(ordner).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            freigeben(&e.path());
        }
    }
}

/// Löscht endgültig, ohne Papierkorb.
pub fn loeschen(pfade: &[PathBuf]) -> Bericht {
    let mut bericht = Bericht::default();
    for p in pfade {
        match entfernen(p) {
            Ok(()) => bericht.erledigt += 1,
            Err(e) => bericht.fehler.push(tf!("„{}“: {}", p.display(), fehlertext(&e))),
        }
    }
    bericht
}

/// Legt in den Papierkorb (siehe [`crate::papierkorb`]).
pub fn wegwerfen(pfade: &[PathBuf]) -> Bericht {
    wegwerfen_in(pfade, None)
}

/// Wie [`wegwerfen`]; mit `heim` statt des echten Heim-Papierkorbs (für Tests).
pub fn wegwerfen_in(pfade: &[PathBuf], heim: Option<&Path>) -> Bericht {
    let mut bericht = Bericht::default();
    for p in pfade {
        let ergebnis = match heim {
            Some(h) => crate::papierkorb::wegwerfen_mit(p, h),
            None => crate::papierkorb::wegwerfen(p),
        };
        match ergebnis {
            Ok(w) => {
                bericht.weggelegt.push(w);
                bericht.erledigt += 1;
            }
            Err(e) => bericht.fehler.push(tf!("„{}“: {}", p.display(), fehlertext(&e))),
        }
    }
    bericht
}

/// Legt weg, was beim Rückgängigmachen übrig ist (siehe [`crate::papierkorb::weglegen`])
pub(crate) fn weglegen_in(
    pfade: &[PathBuf],
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Bericht {
    let mut bericht = Bericht::default();
    for p in pfade {
        match crate::papierkorb::weglegen(p, heim, steuerung, melden) {
            Ok(w) => {
                bericht.weggelegt.push(w);
                bericht.erledigt += 1;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                bericht.abgebrochen = true;
                break;
            }
            Err(e) => bericht.fehler.push(tf!("„{}“: {}", p.display(), fehlertext(&e))),
        }
    }
    bericht
}

/// Prüft einen Namen, den jemand eingetippt hat. Gibt den bereinigten Namen zurück oder einen Satz, warum nicht.
const NAME_HOECHSTENS: usize = 255;

pub fn name_pruefen(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(t!("Der Name darf nicht leer sein.").into());
    }
    if name == "." || name == ".." {
        return Err(t!("„.“ und „..“ gehen nicht als Name.").into());
    }
    if name.contains('/') || name.contains('\0') {
        return Err(t!("Ein Name darf keinen Schrägstrich enthalten.").into());
    }
    if name.len() > NAME_HOECHSTENS {
        return Err(t!("Der Name ist zu lang.").into());
    }
    Ok(name.to_string())
}

/// Ist `nach` derselbe Eintrag wie `von`, nur anders geschrieben („bericht“ → „Bericht“ auf Laufwerken, die Groß und
/// klein nicht unterscheiden)? Steht `nach` genau so im Ordner, sind es zwei Namen derselben Datei (harte Verknüpfung):
/// rename täte dann nichts und meldete trotzdem Erfolg.
pub(crate) fn nur_schreibweise(von: &Path, nach: &Path) -> bool {
    let Some(ordner) = nach.parent() else { return false };
    nummer(nach).is_some_and(|n| nummer(von) == Some(n))
        && !fs::read_dir(ordner).is_ok_and(|l| l.flatten().any(|e| Some(e.file_name().as_os_str()) == nach.file_name()))
}

/// Wie [`umbenennen_sicher`], auch wenn sich nur die Schreibweise ändert: Unterscheidet das Laufwerk Groß und klein
/// nicht, täte rename dann nichts und meldete Erfolg, deshalb über einen Zwischennamen.
pub(crate) fn umbenennen_genau(von: &Path, nach: &Path) -> io::Result<()> {
    if !nur_schreibweise(von, nach) {
        return umbenennen_sicher(von, nach);
    }
    let mut name = OsString::from(".");
    name.push(kuerzen(nach.file_name().unwrap_or_default(), 120));
    name.push(".nexplorer-neu");
    let zwischen = freier_name(nach.parent().unwrap_or(Path::new("/")), &name);
    umbenennen_sicher(von, &zwischen)?;
    umbenennen_sicher(&zwischen, nach).or_else(|e| match umbenennen_sicher(&zwischen, von) {
        Ok(()) => Err(e),
        Err(_) => Err(io::Error::other(tf!("„{}“ liegt noch als „{}“ da.", von.display(), zwischen.display()))),
    })
}

/// Benennt einen Eintrag um, im selben Ordner. Gibt es den neuen Namen schon, passiert nichts (Fehler).
pub fn umbenennen(pfad: &Path, neuer_name: &str) -> Bericht {
    let mut bericht = Bericht::default();
    let name = match name_pruefen(neuer_name) {
        Ok(n) => n,
        Err(f) => {
            bericht.fehler.push(f);
            return bericht;
        }
    };
    let Some(ordner) = pfad.parent() else {
        bericht.fehler.push(t!("Root (/) lässt sich nicht umbenennen.").into());
        return bericht;
    };
    let ziel = ordner.join(&name);
    if ziel == pfad {
        bericht.uebersprungen += 1;
        return bericht;
    }
    let gleicher = nur_schreibweise(pfad, &ziel);
    if fs::symlink_metadata(&ziel).is_ok() && !gleicher {
        bericht.fehler.push(tf!("„{}“ gibt es hier schon.", name));
        return bericht;
    }
    match umbenennen_genau(pfad, &ziel) {
        Ok(()) => bericht.geschafft(pfad, ziel),
        Err(e) => bericht.fehler.push(tf!("„{}“: {}", pfad.display(), fehlertext(&e))),
    }
    bericht
}

/// Legt in `ordner` einen neuen Ordner an. Gibt es den Namen schon, bekommt er eine Nummer.
pub fn neuer_ordner(ordner: &Path, name: &str) -> Bericht {
    let mut bericht = Bericht::default();
    let name = match name_pruefen(name) {
        Ok(n) => n,
        Err(f) => {
            bericht.fehler.push(f);
            return bericht;
        }
    };
    let ziel = freier_name(ordner, name.as_ref());
    match fs::create_dir(&ziel) {
        Ok(()) => {
            bericht.ziele.push(ziel);
            bericht.erledigt += 1;
        }
        Err(e) => bericht.fehler.push(tf!("Neuer Ordner: {}", fehlertext(&e))),
    }
    bericht
}

/// Legt in `ordner` eine neue Datei an: leer oder als Kopie von `vorlage`. Gibt es den Namen schon, bekommt sie eine
/// Nummer.
pub fn neue_datei(ordner: &Path, name: &str, vorlage: Option<&Path>) -> Bericht {
    let mut bericht = Bericht::default();
    let name = match name_pruefen(name) {
        Ok(n) => n,
        Err(f) => {
            bericht.fehler.push(f);
            return bericht;
        }
    };
    let ziel = freier_name(ordner, name.as_ref());
    let ergebnis = match vorlage {
        // Inhalt der Vorlage, aber als neue Datei: eigene Zeiten, Rechte zum Schreiben
        Some(v) => fs::read(v).and_then(|inhalt| {
            let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&ziel)?;
            io::Write::write_all(&mut f, &inhalt)
        }),
        None => fs::OpenOptions::new().write(true).create_new(true).open(&ziel).map(|_| ()),
    };
    match ergebnis {
        Ok(()) => {
            bericht.ziele.push(ziel);
            bericht.erledigt += 1;
        }
        Err(e) => {
            // Halb geschrieben ist schlimmer als gar nicht
            if vorlage.is_some() {
                let _ = fs::remove_file(&ziel);
            }
            bericht.fehler.push(tf!("Neue Datei: {}", fehlertext(&e)))
        }
    }
    bericht
}

/// Legt in `ordner` eine Datei mit diesem Inhalt an (Text oder Bild aus der Zwischenablage). Gibt es den Namen schon,
/// bekommt sie eine Nummer.
pub fn datei_mit_inhalt(ordner: &Path, name: &str, inhalt: &[u8]) -> Bericht {
    let mut bericht = Bericht::default();
    let name = match name_pruefen(name) {
        Ok(n) => n,
        Err(f) => {
            bericht.fehler.push(f);
            return bericht;
        }
    };
    let ziel = freier_name(ordner, name.as_ref());
    let ergebnis = fs::OpenOptions::new().write(true).create_new(true).open(&ziel).and_then(|mut f| {
        io::Write::write_all(&mut f, inhalt).inspect_err(|_| {
            // Halb geschrieben ist schlimmer als gar nicht
            let _ = fs::remove_file(&ziel);
        })
    });
    match ergebnis {
        Ok(()) => {
            bericht.ziele.push(ziel);
            bericht.erledigt += 1;
        }
        Err(e) => bericht.fehler.push(tf!("„{}“: {}", name, fehlertext(&e))),
    }
    bericht
}

/// Legt in `ziel` Verknüpfungen auf die Quellen an, mit deren Namen; gibt es einen schon, bekommt er eine Nummer.
/// Der Weg darin ist der ganze Pfad, wie bei Dolphin: Die Verknüpfung lässt sich verschieben, ohne ins Leere zu zeigen.
pub fn verknuepfen(quellen: &[PathBuf], ziel: &Path) -> Bericht {
    let mut bericht = Bericht::default();
    for quelle in quellen {
        let Some(name) = quelle.file_name() else {
            bericht.fehler.push(tf!("„{}“ lässt sich nicht verknüpfen.", quelle.display()));
            continue;
        };
        if fs::symlink_metadata(quelle).is_err() {
            bericht.fehler.push(tf!("„{}“ gibt es nicht mehr.", quelle.display()));
            continue;
        }
        let neu = freier_name(ziel, name);
        match std::os::unix::fs::symlink(quelle, &neu) {
            Ok(()) => {
                bericht.ziele.push(neu);
                bericht.erledigt += 1;
            }
            // FAT und exFAT kennen keine Verknüpfungen und sagen nur „nicht erlaubt“
            Err(e) if e.raw_os_error() == Some(libc::EPERM) || e.raw_os_error() == Some(libc::EOPNOTSUPP) => {
                let name = name.to_string_lossy();
                bericht.fehler.push(tf!("„{}“: Auf diesem Laufwerk gibt es keine Verknüpfungen.", name));
            }
            Err(e) => bericht.fehler.push(tf!("„{}“: {}", name.to_string_lossy(), fehlertext(&e))),
        }
    }
    bericht
}

/// Ein Name in `ordner`, den es noch nicht gibt: `name`, sonst „stamm (2).endung“, „stamm (3).endung“ …; „a.tar.gz“
/// behält seine ganze Endung
pub fn freier_name(ordner: &Path, name: &OsStr) -> PathBuf {
    freier_name_ohne(ordner, name, |p| fs::symlink_metadata(p).is_ok())
}

/// Wie [`freier_name`]; was vergeben ist, sagt `belegt`. Ein langer Name wird gekürzt, bis die Nummer noch hineinpasst.
pub(crate) fn freier_name_ohne(ordner: &Path, name: &OsStr, belegt: impl Fn(&Path) -> bool) -> PathBuf {
    let erst = ordner.join(name);
    if !belegt(&erst) {
        return erst;
    }
    let schnitt = match name.to_str() {
        Some(n) => crate::serienname::stamm_und_endung(n, false).0.len(),
        None => Path::new(name).file_stem().unwrap_or(name).len(),
    };
    let (stamm, endung) = name.as_bytes().split_at(schnitt);
    for n in 2.. {
        let nummer = format!(" ({n})");
        let platz = NAME_HOECHSTENS.saturating_sub(nummer.len() + endung.len());
        let mut kandidat = kuerzen(OsStr::from_bytes(stamm), platz).to_os_string();
        kandidat.push(nummer);
        kandidat.push(OsStr::from_bytes(endung));
        let pfad = ordner.join(&kandidat);
        if !belegt(&pfad) {
            return pfad;
        }
    }
    unreachable!()
}

pub fn fehlertext(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => t!("keine Berechtigung").into(),
        io::ErrorKind::NotFound => t!("nicht gefunden").into(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => t!("kein Platz mehr").into(),
        io::ErrorKind::ReadOnlyFilesystem => t!("Laufwerk ist schreibgeschützt").into(),
        _ => match e.raw_os_error() {
            Some(libc::EIO) => t!("Lese- oder Schreibfehler").into(),
            Some(libc::ENODEV | libc::ENXIO | libc::ENOMEDIUM) => t!("das Gerät ist nicht mehr da").into(),
            Some(libc::EFBIG) => t!("zu groß für dieses Laufwerk").into(),
            Some(libc::EBUSY | libc::ETXTBSY) => t!("wird gerade benutzt").into(),
            Some(libc::ENAMETOOLONG) => t!("der Name ist zu lang").into(),
            Some(libc::ELOOP) => t!("die Verknüpfung führt im Kreis").into(),
            Some(libc::ETIMEDOUT | libc::ENOTCONN | libc::EHOSTDOWN | libc::EHOSTUNREACH | libc::ENETUNREACH | libc::ECONNRESET) => {
                t!("keine Verbindung").into()
            }
            // Die Nummer sagt niemandem etwas
            Some(n) => e.to_string().replace(&format!(" (os error {n})"), ""),
            None => e.to_string(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::kopieren::nachpruefen;
    use std::fs::File;
    use std::os::unix::fs::symlink;
    use std::time::UNIX_EPOCH;

    fn nummer(_: &Konflikt) -> (Entscheidung, bool) {
        (Entscheidung::BeideBehalten, true)
    }

    /// Übertragen mit festen Antworten der Reihe nach; gibt Bericht und die gestellten Fragen (Name, beide Ordner)
    fn mit_antworten(
        quellen: &[PathBuf],
        ziel: &Path,
        art: Art,
        heim: &Path,
        antworten: &[(Entscheidung, bool)],
    ) -> (Bericht, Vec<(String, bool)>) {
        let mut gefragt = Vec::new();
        let mut rest = antworten.iter();
        let b = uebertragen_voll(quellen, ziel, art, &Steuerung::default(), &mut |_| {}, &mut |k| {
            gefragt.push((k.ziel.file_name().unwrap().to_string_lossy().into_owned(), k.beide_ordner));
            *rest.next().expect("mehr Fragen als Antworten")
        }, Some(heim));
        (b, gefragt)
    }

    #[test]
    fn beim_ersetzen_bleibt_das_original_bis_das_alte_weg_ist() {
        // Das Alte muss auf ein anderes Laufwerk: Das dauert, und so lange heißt das Original, wie es heißt
        let Some((korb, speicher)) = zwei_laufwerke() else { return };
        let (q, z) = (speicher.path().join("q"), speicher.path().join("z"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        fs::write(q.join("a.bin"), "neu").unwrap();
        fs::write(z.join("a.bin"), vec![7u8; 9 << 20]).unwrap();
        let mut gesehen = Vec::new();
        let b = uebertragen_voll(&[q.join("a.bin")], &z, Art::Verschieben, &Steuerung::default(), &mut |_| {
            // Solange das Alte noch nicht im Papierkorb ist
            if fs::metadata(z.join("a.bin")).is_ok_and(|d| d.len() == 9 << 20) {
                let reste = fs::read_dir(&z).unwrap().flatten().filter(|e| e.file_name() != "a.bin").count();
                gesehen.push((q.join("a.bin").exists(), reste));
            }
        }, &mut |_| (Entscheidung::Ersetzen, false), Some(&korb.path().join("Trash")));
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(!gesehen.is_empty() && gesehen.iter().all(|g| *g == (true, 0)), "{gesehen:?}");
        assert_eq!((fs::read(z.join("a.bin")).unwrap(), q.join("a.bin").exists()), (b"neu".to_vec(), false));
    }

    #[test]
    fn verknuepfung_ersetzt_nicht_ihr_ziel() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        fs::write(z.join("foto.jpg"), "echt").unwrap();
        symlink("../z/foto.jpg", q.join("foto.jpg")).unwrap();
        for art in [Art::Kopieren, Art::Verschieben] {
            let (b, _) = mit_antworten(&[q.join("foto.jpg")], &z, art, &heim, &[(Entscheidung::Ersetzen, false)]);
            assert_eq!(b.fehler, ["„foto.jpg“ ist eine Verknüpfung auf das, was sie ersetzen soll."]);
            assert_eq!(fs::read_to_string(z.join("foto.jpg")).unwrap(), "echt");
            assert!(!fs::symlink_metadata(z.join("foto.jpg")).unwrap().is_symlink() && b.ersetzt.is_empty());
            assert!(fs::symlink_metadata(q.join("foto.jpg")).is_ok());
        }
        // Eine Verknüpfung woandershin darf
        fs::write(tmp.path().join("andere"), "x").unwrap();
        fs::remove_file(q.join("foto.jpg")).unwrap();
        symlink("../andere", q.join("foto.jpg")).unwrap();
        let (b, _) = mit_antworten(&[q.join("foto.jpg")], &z, Art::Kopieren, &heim, &[(Entscheidung::Ersetzen, false)]);
        assert_eq!((b.fehler.len(), b.ersetzt.len()), (0, 1));
    }

    #[test]
    fn neuer_mit_spielraum() {
        let t = |s: u64, n: u32| UNIX_EPOCH + Duration::new(1_800_000_000 + s, n);
        // Die Kopie auf dem Stick hat nur (jede zweite) ganze Sekunde
        assert!(!neuer(t(11, 700_000_000), t(10, 0)) && !neuer(t(12, 0), t(11, 200_000_000)));
        assert!(neuer(t(13, 0), t(10, 0)));
        // Beide genau: Eine Sekunde zählt, Rundung auf 100 ns nicht
        assert!(neuer(t(11, 5), t(10, 5)));
        assert!(!neuer(t(10, 123_456_789), t(10, 123_456_700)));
        assert!(!neuer(t(9, 5), t(10, 5)));
    }

    #[test]
    fn systemfehler_ohne_nummer() {
        let text = |n: i32| fehlertext(&io::Error::from_raw_os_error(n));
        assert_eq!([text(libc::EIO), text(libc::ENODEV), text(libc::EFBIG)],
            ["Lese- oder Schreibfehler", "das Gerät ist nicht mehr da", "zu groß für dieses Laufwerk"]);
        assert!(!text(libc::EMLINK).contains("os error") && !text(libc::EMLINK).is_empty());
        assert_eq!(fehlertext(&io::Error::other("Satz")), "Satz");
    }

    #[test]
    fn ersetzen_legt_das_alte_in_den_papierkorb() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        fs::write(q.join("a.txt"), "neu").unwrap();
        fs::write(z.join("a.txt"), "alt").unwrap();
        for art in [Art::Kopieren, Art::Verschieben] {
            let (b, gefragt) = mit_antworten(&[q.join("a.txt")], &z, art, &heim, &[(Entscheidung::Ersetzen, false)]);
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            assert_eq!(gefragt, [("a.txt".to_string(), false)]);
            assert_eq!(fs::read_to_string(z.join("a.txt")).unwrap(), "neu");
            assert_eq!(b.ersetzt.len(), 1);
            assert_eq!(fs::read_to_string(&b.ersetzt[0].im_papierkorb).unwrap(), "alt");
            assert_eq!(q.join("a.txt").exists(), art == Art::Kopieren);
            // Keine Reste vom Zwischenschritt
            assert_eq!(fs::read_dir(&z).unwrap().count(), 1);
            fs::write(q.join("a.txt"), "neu").unwrap();
            fs::write(z.join("a.txt"), "alt").unwrap();
        }
    }

    #[test]
    fn regeln_fuer_alle_weiteren_dateien() {
        use std::time::{Duration, SystemTime};
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        let alt = SystemTime::now() - Duration::from_secs(3600);
        let anlegen = || {
            let _ = fs::remove_dir_all(&q);
            let _ = fs::remove_dir_all(&z);
            fs::create_dir_all(&q).unwrap();
            fs::create_dir_all(&z).unwrap();
            // a: neu ist neuer und kürzer; b: neu ist älter und länger; c: gleich; d: gleich lang, anderer Inhalt
            for (n, qi, zi, q_alt) in [("a", "neu", "alt alt", false), ("b", "neu neu", "alt", true),
                                       ("c", "same", "same", false), ("d", "abcd", "wxyz", false)] {
                fs::write(q.join(n), qi).unwrap();
                fs::write(z.join(n), zi).unwrap();
                let (aelter, juenger) = if q_alt { (q.join(n), z.join(n)) } else { (z.join(n), q.join(n)) };
                fs::File::options().write(true).open(aelter).unwrap().set_modified(alt).unwrap();
                fs::File::options().write(true).open(juenger).unwrap().set_modified(SystemTime::now()).unwrap();
            }
        };
        let inhalt = |n: &str| fs::read_to_string(z.join(n)).unwrap();
        let alle: Vec<PathBuf> = ["a", "b", "c", "d"].iter().map(|n| q.join(n)).collect();

        anlegen();
        let (b, gefragt) = mit_antworten(&alle, &z, Art::Kopieren, &heim, &[(Entscheidung::NeuereBehalten, false)]);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(gefragt.len(), 1, "eine Regel gilt ohne Haken für alle weiteren");
        assert_eq!([inhalt("a"), inhalt("b"), inhalt("d")], ["neu", "alt", "abcd"]);
        assert_eq!(b.ersetzt.len(), 3, "a, c und d sind neuer");

        anlegen();
        let (_, gefragt) = mit_antworten(&alle, &z, Art::Kopieren, &heim, &[(Entscheidung::GroessereBehalten, false)]);
        assert_eq!(gefragt.len(), 1);
        assert_eq!([inhalt("a"), inhalt("b"), inhalt("d")], ["alt alt", "neu neu", "wxyz"]);

        // Gleiche überspringen: a ist anders, also gleich noch einmal gefragt (überspringen); b auch, dort „ersetzen“
        // für alle weiteren verschiedenen; c geht still vorbei, d wird ohne Frage ersetzt
        anlegen();
        let (b, gefragt) = mit_antworten(&alle, &z, Art::Kopieren, &heim, &[
            (Entscheidung::GleicheUeberspringen, false),
            (Entscheidung::Ueberspringen, false),
            (Entscheidung::Ersetzen, true),
        ]);
        assert_eq!(gefragt.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["a", "a", "b"]);
        assert_eq!([inhalt("a"), inhalt("b"), inhalt("c"), inhalt("d")], ["alt alt", "neu neu", "same", "abcd"]);
        assert_eq!(b.nicht_ersetzt, 2);
    }

    #[test]
    fn nachpruefen_liest_zurueck_und_merkt_abweichungen() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("Ziel"));
        fs::create_dir(&z).unwrap();
        let inhalt: Vec<u8> = (0..3_000_017u32).map(|i| (i * 7 % 251) as u8).collect();
        fs::write(&q, &inhalt).unwrap();
        let steuerung = Steuerung::default();
        steuerung.nachpruefen.store(true, Ordering::Relaxed);
        let mut letzter = Stand::default();
        let b = uebertragen_mit(std::slice::from_ref(&q), &z, Art::Kopieren, &steuerung, &mut |s| letzter = s.clone(), &mut |_| {
            (Entscheidung::Abbrechen, false)
        });
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read(z.join("q")).unwrap(), inhalt);
        // Geschrieben und zurückgelesen: jedes Byte zählt zweimal, die Anzeige endet bei voll
        assert_eq!(letzter.gesamt, 2 * inhalt.len() as u64);
        assert_eq!(letzter.bytes, letzter.gesamt);

        // Ein Byte in der Kopie verdorben: das merkt die Prüfung (Länge gleich, Inhalt nicht)
        let mut kaputt = inhalt.clone();
        kaputt[2_500_000] ^= 1;
        fs::write(z.join("q"), &kaputt).unwrap();
        let mut melden = |_: &Stand| {};
        let mut melder = Melder { stand: Stand::default(), zuletzt: None, melden: &mut melden, steuerung: &steuerung, wacht: None };
        let e = nachpruefen(&q, &z.join("q"), &File::open(z.join("q")).unwrap(), &mut melder).unwrap_err();
        assert!(e.to_string().contains("stimmt nicht mit dem Original überein"), "{e}");
        // Kürzer ist auch falsch
        fs::write(z.join("q"), &inhalt[..1000]).unwrap();
        assert!(nachpruefen(&q, &z.join("q"), &File::open(z.join("q")).unwrap(), &mut melder).is_err());
        fs::write(z.join("q"), &inhalt).unwrap();
        assert!(nachpruefen(&q, &z.join("q"), &File::open(z.join("q")).unwrap(), &mut melder).is_ok());
    }

    #[test]
    fn gleicher_inhalt_byte_fuer_byte() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        let gross: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut anders = gross.clone();
        anders[150_000] ^= 1;
        fs::write(p("a"), &gross).unwrap();
        fs::write(p("b"), &gross).unwrap();
        fs::write(p("c"), &anders).unwrap();
        fs::write(p("leer1"), b"").unwrap();
        fs::write(p("leer2"), b"").unwrap();
        assert!(gleicher_inhalt(&p("a"), &p("b")));
        assert!(!gleicher_inhalt(&p("a"), &p("c")), "Unterschied hinter dem ersten Stück");
        assert!(gleicher_inhalt(&p("leer1"), &p("leer2")));
        assert!(!gleicher_inhalt(&p("a"), &p("leer1")));
        fs::create_dir(p("ordner")).unwrap();
        assert!(!gleicher_inhalt(&p("ordner"), &p("ordner")));
    }

    #[test]
    fn ueberspringen_und_beide_behalten_fuer_alle() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        for n in ["a", "b", "c"] {
            fs::write(q.join(n), "neu").unwrap();
        }
        fs::write(z.join("a"), "alt").unwrap();
        fs::write(z.join("b"), "alt").unwrap();
        let quellen = [q.join("a"), q.join("b"), q.join("c")];
        // „Für alle“: eine Frage für zwei Konflikte
        let (b, gefragt) = mit_antworten(&quellen, &z, Art::Kopieren, &heim, &[(Entscheidung::Ueberspringen, true)]);
        assert_eq!(gefragt.len(), 1);
        assert_eq!((b.erledigt, b.nicht_ersetzt), (1, 2));
        assert_eq!(fs::read_to_string(z.join("a")).unwrap(), "alt");
        fs::remove_file(z.join("c")).unwrap();
        // Ohne „für alle“ wird jedes Mal gefragt
        let antworten = [(Entscheidung::BeideBehalten, false), (Entscheidung::Ueberspringen, false)];
        let (b, gefragt) = mit_antworten(&quellen, &z, Art::Kopieren, &heim, &antworten);
        assert_eq!(gefragt.len(), 2);
        assert_eq!(b.ziele, [z.join("a (2)"), z.join("c")]);
        // Kopie in denselben Ordner fragt nicht
        let (b, gefragt) = mit_antworten(&[z.join("a")], &z, Art::Kopieren, &heim, &[]);
        assert!(gefragt.is_empty());
        assert_eq!(b.ziele, [z.join("a (3)")]);
    }

    #[test]
    fn datei_gegen_ordner_wird_immer_einzeln_gefragt() {
        let tmp = tempfile::tempdir().unwrap();
        let lauf = |antworten: &[(Entscheidung, bool)]| {
            let (q, z, korb) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
            for o in [&q, &z, &korb] {
                let _ = fs::remove_dir_all(o);
            }
            // a und d: Datei auf Datei; b: Datei auf Ordner; c: Ordner auf Datei
            fs::create_dir_all(q.join("c")).unwrap();
            fs::create_dir_all(z.join("b")).unwrap();
            fs::write(z.join("b/wichtig"), "w").unwrap();
            for p in [q.join("a"), q.join("b"), q.join("d"), z.join("a"), z.join("c"), z.join("d")] {
                fs::write(p, "x").unwrap();
            }
            let mut gefragt = Vec::new();
            let quellen = ["a", "b", "c", "d"].map(|n| q.join(n));
            let mut antworten = antworten.iter();
            let b = uebertragen_voll(&quellen, &z, Art::Verschieben, &Steuerung::default(), &mut |_| {}, &mut |k| {
                gefragt.push((k.quelle.file_name().unwrap().to_string_lossy().into_owned(), k.noch_mehr));
                *antworten.next().unwrap()
            }, Some(&korb));
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            (gefragt, b.ersetzt.len(), z.join("b/wichtig").exists() && z.join("c").is_file() == (b.ersetzt.len() < 3))
        };
        let namen = |g: &[(String, bool)]| g.iter().map(|(n, m)| format!("{n}{}", if *m { "+" } else { "" })).collect::<Vec<_>>();
        // „Für alle weiteren ersetzen“ gilt für d, nicht für b und c
        let ueberspringen = (Entscheidung::Ueberspringen, true);
        let (g, ersetzt, da) = lauf(&[(Entscheidung::Ersetzen, true), ueberspringen, (Entscheidung::Ersetzen, false)]);
        assert_eq!((namen(&g), ersetzt, da), (vec!["a+".to_string(), "b".into(), "c".into()], 3, true));
        // Auch Regeln entscheiden darüber nicht
        let (g, _, da) = lauf(&[(Entscheidung::NeuereBehalten, true), ueberspringen, (Entscheidung::GroessereBehalten, true)]);
        assert_eq!((g.len(), da), (3, true));
        let (g, ersetzt, da) = lauf(&[(Entscheidung::Ueberspringen, false), (Entscheidung::GroessereBehalten, true),
            (Entscheidung::NeuereBehalten, true), (Entscheidung::Ueberspringen, false)]);
        assert_eq!((g.len(), ersetzt, da), (4, 0, true));
        // Was nichts kostet, gilt für alle
        let (g, ersetzt, da) = lauf(&[(Entscheidung::BeideBehalten, true)]);
        assert_eq!((g.len(), ersetzt, da), (1, 0, true));
    }

    #[test]
    fn fragt_wenn_der_platz_nicht_reicht() {
        let (q, z) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(q.path().join("a"), vec![7u8; 5000]).unwrap();
        let lauf = |frei: u64, antwort: Entscheidung| {
            FREI.set(Some(frei));
            let mut gefragt = Vec::new();
            let b = uebertragen_mit(&[q.path().join("a")], z.path(), Art::Kopieren, &Steuerung::default(), &mut |_| {}, &mut |k| {
                gefragt.push((k.platz, k.ziel == z.path()));
                (antwort, false)
            });
            FREI.set(None);
            let da = z.path().join("a").exists();
            let _ = fs::remove_file(z.path().join("a"));
            (b.abgebrochen, da, gefragt)
        };
        assert_eq!(lauf(5000, Entscheidung::Abbrechen), (false, true, vec![]));
        assert_eq!(lauf(4999, Entscheidung::Abbrechen), (true, false, vec![(Some((5000, 4999)), true)]));
        assert_eq!(lauf(0, Entscheidung::Ersetzen), (false, true, vec![(Some((5000, 0)), true)]));
    }

    #[test]
    fn verschieben_fragt_bevor_schlagworte_verloren_gehen() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let lauf = |art, antwort, ohne: bool| {
            let _ = fs::remove_dir_all(q.path().join("Fotos"));
            let _ = fs::remove_dir_all(z.path().join("Fotos"));
            fs::create_dir_all(q.path().join("Fotos/tief")).unwrap();
            for n in ["a", "b", "tief/c"] {
                fs::write(q.path().join("Fotos").join(n), n).unwrap();
            }
            crate::schlagworte::setzen(&q.path().join("Fotos/tief/c"), &["Familie".into()]).ok()?;
            crate::schlagworte::attribut_setzen(&q.path().join("Fotos/a"), "user.baloo.rating", Some(b"0"), "").unwrap();
            crate::schlagworte::attribut_setzen(&q.path().join("Fotos/b"), "user.baloo.rating", Some(b"6"), "").unwrap();
            crate::schlagworte::OHNE.with(|o| *o.borrow_mut() = ohne.then(|| z.path().to_path_buf()));
            let mut gefragt = Vec::new();
            let b = uebertragen_mit(&[q.path().join("Fotos")], z.path(), art, &Steuerung::default(), &mut |_| {}, &mut |k| {
                gefragt.push((k.schlagworte, k.ziel == z.path()));
                (antwort, false)
            });
            crate::schlagworte::OHNE.with(|o| *o.borrow_mut() = None);
            Some((b, gefragt, q.path().join("Fotos/a").exists(), z.path().join("Fotos/tief/c").exists()))
        };
        // „0 Sterne“ ist keine Bewertung
        let Some((b, gefragt, hier, dort)) = lauf(Art::Verschieben, Entscheidung::Ersetzen, true) else { return };
        assert_eq!((gefragt, hier, dort, b.nur_kopiert), (vec![(2, true)], false, true, false), "trotzdem");
        let (b, _, hier, dort) = lauf(Art::Verschieben, Entscheidung::BeideBehalten, true).unwrap();
        assert_eq!((hier, dort, b.nur_kopiert, b.erledigt), (true, true, true, 1), "nur kopieren");
        // Rückgängig nimmt dann nur die Kopie weg
        let schritt = crate::rueckgaengig::Schritt::aus_uebertragung(&b, Art::Verschieben);
        assert_eq!(schritt, Some(crate::rueckgaengig::Schritt::Kopiert(vec![z.path().join("Fotos")])));
        let (b, _, hier, dort) = lauf(Art::Verschieben, Entscheidung::Abbrechen, true).unwrap();
        assert_eq!((hier, dort, b.abgebrochen, b.erledigt), (true, false, true, 0), "abbrechen");
        // Wo sie mitgehen und beim Kopieren gibt es nichts zu fragen
        assert!(lauf(Art::Verschieben, Entscheidung::Abbrechen, false).unwrap().1.is_empty());
        assert!(lauf(Art::Kopieren, Entscheidung::Abbrechen, true).unwrap().1.is_empty());
    }

    #[test]
    fn eine_kopie_mit_langem_namen_wird_gekuerzt() {
        let t = tempfile::tempdir().unwrap();
        let name = format!("{}.txt", "ä".repeat(125));
        fs::write(t.path().join(&name), "x").unwrap();
        let b = uebertragen(&[t.path().join(&name)], t.path(), Art::Kopieren);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(b.ziele, [t.path().join(format!("{} (2).txt", "ä".repeat(123)))]);
    }

    #[test]
    fn zusammengefuehrte_ordner_kommen_mit_ihren_rechten_wieder() {
        let t = tempfile::tempdir().unwrap();
        let (q, z, heim) = (t.path().join("q"), t.path().join("z"), t.path().join("korb"));
        fs::create_dir_all(q.join("Privat/leer/tief")).unwrap();
        fs::create_dir_all(z.join("Privat/leer/tief")).unwrap();
        fs::write(q.join("Privat/neu.txt"), "geheim").unwrap();
        for (o, m) in [("Privat/leer", 0o750), ("Privat", 0o700)] {
            fs::set_permissions(q.join(o), fs::Permissions::from_mode(m)).unwrap();
        }
        let modus = |o: &str| fs::metadata(q.join(o)).map(|m| m.mode() & 0o777).ok();
        let (b, _) = mit_antworten(&[q.join("Privat")], &z, Art::Verschieben, &heim, &[(Entscheidung::Zusammenfuehren, true)]);
        assert!(modus("Privat").is_none());
        let mut schritt = crate::rueckgaengig::Schritt::aus_uebertragung(&b, Art::Verschieben).unwrap();
        assert_eq!(schritt.beschreibung(), "Verschieben von „neu.txt“");
        // Hin und her, auch beim zweiten Mal
        for _ in 0..2 {
            let u = schritt.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
            assert!(u.bericht.fehler.is_empty(), "{:?}", u.bericht.fehler);
            assert_eq!((modus("Privat"), modus("Privat/leer")), (Some(0o700), Some(0o750)));
            assert!(q.join("Privat/leer/tief").is_dir() && q.join("Privat/neu.txt").exists());
            let u = u.gegen.unwrap().umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
            assert!(modus("Privat").is_none() && z.join("Privat/neu.txt").exists());
            schritt = u.gegen.unwrap();
        }
        // Nur leere Ordner: auch das lässt sich zurücknehmen
        fs::create_dir_all(q.join("L")).unwrap();
        fs::create_dir_all(z.join("L")).unwrap();
        let (b, _) = mit_antworten(&[q.join("L")], &z, Art::Verschieben, &heim, &[(Entscheidung::Zusammenfuehren, true)]);
        let schritt = crate::rueckgaengig::Schritt::aus_uebertragung(&b, Art::Verschieben).unwrap();
        assert_eq!(schritt.beschreibung(), "Zusammenführen von „L“");
        schritt.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(q.join("L").is_dir());
    }

    #[test]
    fn abbrechen_auf_die_frage_beendet_alles() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        for n in ["a", "b"] {
            fs::write(q.join(n), "neu").unwrap();
        }
        fs::write(z.join("a"), "alt").unwrap();
        let (b, _) = mit_antworten(&[q.join("a"), q.join("b")], &z, Art::Kopieren, &heim, &[(Entscheidung::Abbrechen, false)]);
        assert!(b.abgebrochen && b.ziele.is_empty());
        assert!(!z.join("b").exists());
    }

    #[test]
    fn ordner_zusammenfuehren() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(q.join("Fotos/Urlaub")).unwrap();
        fs::create_dir_all(z.join("Fotos/Urlaub")).unwrap();
        fs::write(q.join("Fotos/neu.jpg"), "n").unwrap();
        fs::write(q.join("Fotos/Urlaub/1.jpg"), "neu").unwrap();
        fs::write(q.join("Fotos/Urlaub/2.jpg"), "zwei").unwrap();
        fs::write(z.join("Fotos/Urlaub/1.jpg"), "alt").unwrap();
        fs::write(z.join("Fotos/alt.jpg"), "a").unwrap();
        let antworten = [(Entscheidung::Zusammenfuehren, true), (Entscheidung::Ersetzen, false)];
        let (b, gefragt) = mit_antworten(&[q.join("Fotos")], &z, Art::Verschieben, &heim, &antworten);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        // Der Unterordner Urlaub wird dank „für alle“ nicht mehr gefragt, die Datei darin schon
        assert_eq!(gefragt, [("Fotos".to_string(), true), ("1.jpg".to_string(), false)]);
        assert_eq!(fs::read_to_string(z.join("Fotos/Urlaub/1.jpg")).unwrap(), "neu");
        for n in ["Fotos/neu.jpg", "Fotos/alt.jpg", "Fotos/Urlaub/2.jpg"] {
            assert!(z.join(n).exists(), "{n}");
        }
        // Nur, was wirklich hinkam, steht im Bericht; der leere Quellordner ist weg
        let mut ziele = b.ziele.clone();
        ziele.sort();
        assert_eq!(ziele, [z.join("Fotos/Urlaub/1.jpg"), z.join("Fotos/Urlaub/2.jpg"), z.join("Fotos/neu.jpg")]);
        assert!(!q.join("Fotos").exists());
    }

    fn baum(wurzel: &Path) {
        fs::create_dir_all(wurzel.join("Projekt/tief")).unwrap();
        fs::write(wurzel.join("Projekt/tief/a.txt"), "aaa").unwrap();
        fs::write(wurzel.join("Projekt/skript.sh"), "#!/bin/sh").unwrap();
        fs::set_permissions(wurzel.join("Projekt/skript.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("tief/a.txt", wurzel.join("Projekt/verweis")).unwrap();
        fs::write(wurzel.join("Bericht.txt"), "bericht").unwrap();
        File::open(wurzel.join("Bericht.txt"))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .unwrap();
    }

    #[test]
    fn kopiert_baum_mit_rechten_zeit_und_verknuepfung() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z) = (tmp.path().join("q"), tmp.path().join("z"));
        fs::create_dir_all(&z).unwrap();
        baum(&q);
        let b = uebertragen(&[q.join("Projekt"), q.join("Bericht.txt")], &z, Art::Kopieren);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(b.ziele, [z.join("Projekt"), z.join("Bericht.txt")]);
        assert_eq!(fs::read_to_string(z.join("Projekt/tief/a.txt")).unwrap(), "aaa");
        assert_eq!(fs::read_link(z.join("Projekt/verweis")).unwrap(), Path::new("tief/a.txt"));
        assert_eq!(fs::metadata(z.join("Projekt/skript.sh")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(
            fs::metadata(z.join("Bericht.txt")).unwrap().modified().unwrap(),
            UNIX_EPOCH + Duration::from_secs(1_000_000_000)
        );
        assert!(q.join("Projekt/tief/a.txt").exists(), "Quelle bleibt beim Kopieren");
    }

    #[test]
    fn kopie_in_denselben_ordner_bekommt_nummer() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        let d = tmp.path();
        let b1 = uebertragen(&[d.join("Bericht.txt"), d.join("Projekt")], d, Art::Kopieren);
        let b2 = uebertragen(&[d.join("Bericht.txt")], d, Art::Kopieren);
        assert_eq!(b1.ziele, [d.join("Bericht (2).txt"), d.join("Projekt (2)")]);
        assert_eq!(b2.ziele, [d.join("Bericht (3).txt")]);
    }

    #[test]
    fn verschiebt_und_ueberspringt_eigenen_ordner() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z) = (tmp.path().join("q"), tmp.path().join("z"));
        fs::create_dir_all(&z).unwrap();
        baum(&q);
        let b = uebertragen(&[q.join("Projekt")], &z, Art::Verschieben);
        assert!(b.fehler.is_empty());
        assert!(!q.join("Projekt").exists() && z.join("Projekt/tief/a.txt").exists());

        let b = uebertragen(&[q.join("Bericht.txt")], &q, Art::Verschieben);
        assert_eq!((b.uebersprungen, b.ziele.len()), (1, 0));
        assert!(q.join("Bericht.txt").exists());
    }

    #[test]
    fn ordner_nicht_in_sich_selbst() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        let p = tmp.path().join("Projekt");
        for art in [Art::Kopieren, Art::Verschieben] {
            let b = uebertragen(std::slice::from_ref(&p), &p.join("tief"), art);
            assert_eq!(b.fehler.len(), 1);
            assert!(b.ziele.is_empty());
        }
        assert!(!p.join("tief/Projekt").exists());
    }

    #[test]
    fn problemdatei_wird_uebersprungen_und_genannt() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        let geheim = tmp.path().join("Projekt/tief/a.txt");
        fs::set_permissions(&geheim, fs::Permissions::from_mode(0o000)).unwrap();
        let z = tmp.path().join("z");
        fs::create_dir(&z).unwrap();
        let b = uebertragen(&[tmp.path().join("Projekt")], &z, Art::Kopieren);
        fs::set_permissions(&geheim, fs::Permissions::from_mode(0o644)).unwrap();
        // Als root ließe sich die Datei trotzdem lesen; dann gibt es nichts zu prüfen
        if unsafe { libc::getuid() } != 0 {
            assert_eq!(b.fehler, ["„Projekt/tief/a.txt“: keine Berechtigung"]);
            assert_eq!(b.ziele, [z.join("Projekt")]);
            assert!(z.join("Projekt/skript.sh").exists() && !z.join("Projekt/tief/a.txt").exists());
            // Eine einzelne Datei, die nicht geht, hinterlässt gar nichts
            fs::set_permissions(&geheim, fs::Permissions::from_mode(0o000)).unwrap();
            let b = uebertragen(std::slice::from_ref(&geheim), &z, Art::Kopieren);
            assert_eq!((b.fehler.len(), b.ziele.len()), (1, 0));
            assert_eq!(fs::read_dir(&z).unwrap().count(), 1);
        }
    }

    #[test]
    fn loeschen_endgueltig() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        let b = loeschen(&[tmp.path().join("Projekt"), tmp.path().join("Bericht.txt"), tmp.path().join("fehlt")]);
        assert_eq!((b.erledigt, b.fehler.len()), (2, 1));
        assert!(!tmp.path().join("Projekt").exists() && !tmp.path().join("Bericht.txt").exists());
    }

    #[test]
    fn umbenennen_prueft_namen_und_ueberschreibt_nie() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        let d = tmp.path();
        let b = umbenennen(&d.join("Bericht.txt"), "  Bericht 2026.txt ");
        assert_eq!(b.ziele, [d.join("Bericht 2026.txt")]);
        assert_eq!(fs::read_to_string(d.join("Bericht 2026.txt")).unwrap(), "bericht");

        let b = umbenennen(&d.join("Bericht 2026.txt"), "Projekt");
        assert_eq!(b.fehler.len(), 1);
        assert!(d.join("Bericht 2026.txt").exists() && d.join("Projekt/tief").exists());

        for falsch in ["", "  ", ".", "..", "a/b"] {
            assert_eq!(umbenennen(&d.join("Bericht 2026.txt"), falsch).fehler.len(), 1, "{falsch:?}");
        }
        assert_eq!(umbenennen(&d.join("Bericht 2026.txt"), "Bericht 2026.txt").uebersprungen, 1);
    }

    #[test]
    fn umbenennen_auf_den_zweiten_namen_derselben_datei() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("a"), "x").unwrap();
        fs::hard_link(d.join("a"), d.join("b")).unwrap();
        let b = umbenennen(&d.join("a"), "b");
        assert_eq!((b.erledigt, b.fehler), (0, vec!["„b“ gibt es hier schon.".to_string()]));
        assert!(d.join("a").exists() && d.join("b").exists());
    }

    #[test]
    fn neue_ordner_bekommen_nummern() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        assert_eq!(neuer_ordner(d, "Neuer Ordner").ziele, [d.join("Neuer Ordner")]);
        assert_eq!(neuer_ordner(d, "Neuer Ordner").ziele, [d.join("Neuer Ordner (2)")]);
        assert!(d.join("Neuer Ordner (2)").is_dir());
        assert_eq!(neuer_ordner(d, "x/y").fehler.len(), 1);
        // Neue Dateien: leer, aus einer Vorlage, mit Nummer, wenn es den Namen schon gibt
        assert_eq!(neue_datei(d, "Neu.txt", None).ziele, [d.join("Neu.txt")]);
        fs::write(d.join("vorlage.md"), "# Titel\n").unwrap();
        assert_eq!(neue_datei(d, "Neu.txt", Some(&d.join("vorlage.md"))).ziele, [d.join("Neu (2).txt")]);
        assert_eq!(fs::read_to_string(d.join("Neu (2).txt")).unwrap(), "# Titel\n");
        assert_eq!(fs::read(d.join("Neu.txt")).unwrap().len(), 0);
        assert_eq!(neue_datei(d, "x", Some(&d.join("fehlt"))).fehler.len(), 1);
        assert!(!d.join("x").exists());
    }

    #[test]
    fn stand_und_abbruch() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z) = (tmp.path().join("q"), tmp.path().join("z"));
        fs::create_dir_all(q.join("Fotos/tief")).unwrap();
        fs::create_dir(&z).unwrap();
        for (n, groesse) in [("Fotos/a", 300_000), ("Fotos/tief/b", 70_000), ("Fotos/c", 1)] {
            fs::write(q.join(n), vec![7u8; groesse]).unwrap();
        }
        let mut staende = Vec::new();
        let b = uebertragen_mit(&[q.join("Fotos")], &z, Art::Kopieren, &Steuerung::default(), &mut |s| {
            staende.push(s.clone())
        }, &mut nummer);
        assert!(b.fehler.is_empty() && !b.abgebrochen);
        let ende = staende.last().unwrap();
        assert_eq!((ende.bytes, ende.gesamt, ende.dateien, ende.dateien_gesamt), (370_001, 370_001, 3, 3));
        assert_eq!(fs::read(z.join("Fotos/tief/b")).unwrap(), vec![7u8; 70_000]);

        // Abbruch nach dem ersten Zwischenstand: nichts Halbes bleibt, die Quelle auch beim Verschieben nicht
        let st = Steuerung::default();
        let anderswo = tempfile::tempdir_in(dirs::cache_dir().unwrap_or_else(std::env::temp_dir)).unwrap();
        for art in [Art::Kopieren, Art::Verschieben] {
            st.abbruch.store(false, Ordering::Relaxed);
            let b = uebertragen_mit(&[q.join("Fotos")], &z, art, &st, &mut |_| st.abbruch.store(true, Ordering::Relaxed), &mut nummer);
            if art == Art::Verschieben {
                // Auf demselben Laufwerk ist Verschieben ein Umbenennen und sofort fertig; dann zurück und anderswohin
                assert!(b.ziele.len() == 1 && !b.abgebrochen);
                fs::rename(&b.ziele[0], q.join("Fotos")).unwrap();
                st.abbruch.store(false, Ordering::Relaxed);
                let b = uebertragen_mit(&[q.join("Fotos")], anderswo.path(), art, &st, &mut |_| {
                    st.abbruch.store(true, Ordering::Relaxed)
                }, &mut nummer);
                let gleiches = fs::metadata(anderswo.path()).unwrap().dev() == fs::metadata(&q).unwrap().dev();
                if !gleiches {
                    assert!(b.abgebrochen && b.ziele.is_empty());
                    assert!(!anderswo.path().join("Fotos").exists());
                } else {
                    // Zwischenspeicher und /tmp auf einem Laufwerk: wieder ein Umbenennen
                    assert!(b.ziele.len() == 1 && !b.abgebrochen);
                    fs::rename(&b.ziele[0], q.join("Fotos")).unwrap();
                }
            } else {
                assert!(b.abgebrochen && b.ziele.is_empty());
                assert!(!z.join("Fotos (2)").exists(), "halbe Kopie muss weg");
            }
            assert!(q.join("Fotos/tief/b").exists());
        }
    }

    #[test]
    fn angehalten_wartet_und_abbruch_beendet_das_warten() {
        let st = std::sync::Arc::new(Steuerung::default());
        st.pause.store(true, Ordering::Relaxed);
        let s2 = st.clone();
        let faden = std::thread::spawn(move || s2.weiter());
        std::thread::sleep(Duration::from_millis(150));
        assert!(!faden.is_finished(), "angehalten heißt warten");
        st.abbruch.store(true, Ordering::Relaxed);
        assert_eq!(faden.join().unwrap().unwrap_err().kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn sicheres_umbenennen_ueberschreibt_nicht() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("a"), "a").unwrap();
        fs::write(d.join("b"), "b").unwrap();
        assert_eq!(umbenennen_sicher(&d.join("a"), &d.join("b")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(d.join("b")).unwrap(), "b");
        umbenennen_sicher(&d.join("a"), &d.join("c")).unwrap();
        assert!(!d.join("a").exists() && d.join("c").exists());
    }

    #[test]
    fn kopieren_nimmt_schlagworte_mit() {
        let t = tempfile::tempdir().unwrap();
        let quelle = t.path().join("q");
        fs::create_dir_all(quelle.join("Ordner")).unwrap();
        fs::write(quelle.join("Ordner/a.txt"), b"x").unwrap();
        let ziel = t.path().join("z");
        fs::create_dir(&ziel).unwrap();
        if crate::schlagworte::setzen(&quelle.join("Ordner/a.txt"), &["Rot".into()]).is_err() {
            return;
        }
        crate::schlagworte::setzen(&quelle.join("Ordner"), &["Blau".into()]).unwrap();
        let b = uebertragen(&[quelle.join("Ordner")], &ziel, Art::Kopieren);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(crate::schlagworte::lesen(&ziel.join("Ordner/a.txt")), ["Rot"]);
        assert_eq!(crate::schlagworte::lesen(&ziel.join("Ordner")), ["Blau"]);
    }

    /// Zwei Ordner auf verschiedenen Laufwerken: neben dem Testprogramm und im Speicher
    pub(crate) fn zwei_laufwerke() -> Option<(tempfile::TempDir, tempfile::TempDir)> {
        let a = tempfile::tempdir_in(std::env::current_exe().ok()?.parent()?).ok()?;
        for ort in [std::env::temp_dir(), "/dev/shm".into()] {
            let Ok(b) = tempfile::tempdir_in(ort) else { continue };
            if geraet(a.path()) != geraet(b.path()) {
                return Some((a, b));
            }
        }
        eprintln!("Nur ein Laufwerk, Test übersprungen");
        None
    }

    /// Ein Foto (JPG, CR3, CR3.xmp) in `q`, und wie eine Übertragung mit „RAW und JPEG zusammenfassen“ endet
    fn foto_uebertragen(q: &Path, z: &Path, art: Art, antwort: Entscheidung) -> (Bericht, Vec<(PathBuf, usize, bool)>) {
        let quellen: Vec<PathBuf> = ["a.JPG", "a.CR3", "a.CR3.xmp"].iter().map(|n| q.join(n)).filter(|p| p.exists()).collect();
        let steuerung = Steuerung { fotos: AtomicBool::new(true), ..Default::default() };
        let mut gefragt = Vec::new();
        let mut fragen = |k: &Konflikt| {
            gefragt.push((k.ziel.to_path_buf(), k.dateien, k.noch_mehr));
            (antwort, false)
        };
        let heim = z.parent().unwrap().join("korb");
        let b = uebertragen_voll(&quellen, z, art, &steuerung, &mut |_| {}, &mut fragen, Some(&heim));
        (b, gefragt)
    }

    fn foto_ordner(vorhanden: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        for n in ["a.JPG", "a.CR3", "a.CR3.xmp"] {
            fs::write(q.join(n), n).unwrap();
        }
        for (n, inhalt) in vorhanden {
            fs::write(z.join(n), inhalt).unwrap();
        }
        (t, q, z)
    }

    #[test]
    fn foto_bekommt_eine_nummer() {
        // Nur das JPEG ist vergeben, gefragt wird einmal, und alle Dateien heißen danach gleich
        for art in [Art::Kopieren, Art::Verschieben] {
            let (_t, q, z) = foto_ordner(&[("a.JPG", "fremd")]);
            let (b, gefragt) = foto_uebertragen(&q, &z, art, Entscheidung::BeideBehalten);
            assert_eq!(gefragt, [(z.join("a.JPG"), 3, false)]);
            assert_eq!((b.erledigt, b.fehler.len()), (3, 0));
            assert_eq!(alles(&z), ["a (2).CR3", "a (2).CR3.xmp", "a (2).JPG", "a.JPG"]);
            assert_eq!(fs::read(z.join("a.JPG")).unwrap(), b"fremd");
            assert_eq!(alles(&q).len(), if art == Art::Kopieren { 3 } else { 0 });
        }
        // Duplizieren fragt nicht
        let (_t, q, _) = foto_ordner(&[]);
        let (b, gefragt) = foto_uebertragen(&q, &q, Art::Kopieren, Entscheidung::Abbrechen);
        assert_eq!((b.erledigt, gefragt.len()), (3, 0));
        assert_eq!(alles(&q), ["a (2).CR3", "a (2).CR3.xmp", "a (2).JPG", "a.CR3", "a.CR3.xmp", "a.JPG"]);
    }

    #[test]
    fn foto_ersetzen_ueberspringen_abbrechen() {
        let (_t, q, z) = foto_ordner(&[("a.JPG", "fremd")]);
        let (b, _) = foto_uebertragen(&q, &z, Art::Verschieben, Entscheidung::Ersetzen);
        assert_eq!((b.erledigt, b.ersetzt.len(), alles(&z).len(), alles(&q).len()), (3, 1, 3, 0));
        assert_eq!(fs::read(z.join("a.JPG")).unwrap(), b"a.JPG");
        // Übersprungen: neben ein anderes Foto kommt kein RAW
        let (_t, q, z) = foto_ordner(&[("a.JPG", "fremd")]);
        let (b, _) = foto_uebertragen(&q, &z, Art::Verschieben, Entscheidung::Ueberspringen);
        assert_eq!((b.erledigt, b.nicht_ersetzt, alles(&z).len(), alles(&q).len()), (0, 3, 1, 3));
        // Es ist dasselbe Foto, nur unvollständig: dazu kommt, was fehlt
        for antwort in [Entscheidung::Ueberspringen, Entscheidung::GleicheUeberspringen] {
            let (_t, q, z) = foto_ordner(&[("a.JPG", "a.JPG")]);
            let (b, gefragt) = foto_uebertragen(&q, &z, Art::Kopieren, antwort);
            assert_eq!((b.erledigt, b.nicht_ersetzt, alles(&z).len(), gefragt.len()), (2, 1, 3, 1));
        }
        // „Gleiche überspringen“, aber das RAW ist ein anderes: noch einmal gefragt
        let (_t, q, z) = foto_ordner(&[("a.JPG", "a.JPG"), ("a.CR3", "fremd")]);
        let (_, gefragt) = foto_uebertragen(&q, &z, Art::Kopieren, Entscheidung::GleicheUeberspringen);
        assert_eq!(gefragt.iter().map(|g| g.0.clone()).collect::<Vec<_>>(), [z.join("a.JPG"), z.join("a.CR3")]);
        assert_eq!(fs::read(z.join("a.CR3")).unwrap(), b"fremd");
        let (_t, q, z) = foto_ordner(&[("a.CR3", "fremd")]);
        let (b, _) = foto_uebertragen(&q, &z, Art::Verschieben, Entscheidung::Abbrechen);
        assert_eq!((b.abgebrochen, alles(&z).len(), alles(&q).len()), (true, 1, 3));
    }

    #[test]
    fn ohne_schalter_jede_datei_fuer_sich() {
        let (_t, q, z) = foto_ordner(&[("a.JPG", "fremd")]);
        let quellen = [q.join("a.JPG"), q.join("a.CR3")];
        uebertragen(&quellen, &z, Art::Kopieren);
        assert_eq!(alles(&z), ["a (2).JPG", "a.CR3", "a.JPG"]);
    }

    #[test]
    fn foto_geht_ganz_oder_bleibt() {
        // Das RAW lässt sich nicht lesen: Auf dem anderen Laufwerk scheitert es, am alten Ort bleibt alles
        let Some((q, z)) = zwei_laufwerke() else { return };
        let (q, z) = (q.path().join("q"), z.path().join("z"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        for n in ["a.JPG", "a.CR3", "a.CR3.xmp"] {
            fs::write(q.join(n), n).unwrap();
        }
        fs::set_permissions(q.join("a.CR3"), fs::Permissions::from_mode(0)).unwrap();
        let (b, _) = foto_uebertragen(&q, &z, Art::Verschieben, Entscheidung::Abbrechen);
        assert_eq!(alles(&q), ["a.CR3", "a.CR3.xmp", "a.JPG"]);
        assert_eq!((b.erledigt, b.geblieben.clone()), (0, vec![z.join("a.JPG")]));
        assert!(b.fehler.last().unwrap().contains("noch vollständig"), "{:?}", b.fehler);
        // Kein „Noch einmal versuchen“ für die eine Datei: Danach läge das RAW dort und das JPEG hier
        assert!(b.gescheitert.is_empty(), "{:?}", b.gescheitert);
        // Beim Kopieren geht nichts auseinander, da darf die fehlende noch einmal, und nur sie
        let (b, _) = foto_uebertragen(&q, &z, Art::Kopieren, Entscheidung::Ueberspringen);
        assert_eq!(b.gescheitert.iter().map(|g| (g.quelle.clone(), g.oben.clone())).collect::<Vec<_>>(), [(q.join("a.CR3"), q.join("a.CR3"))]);
        fs::remove_file(z.join("a.CR3.xmp")).unwrap();
        // Jetzt geht es, und die Quelle ist leer
        fs::remove_file(z.join("a.JPG")).unwrap();
        fs::set_permissions(q.join("a.CR3"), fs::Permissions::from_mode(0o644)).unwrap();
        let (b, _) = foto_uebertragen(&q, &z, Art::Verschieben, Entscheidung::Abbrechen);
        assert_eq!((b.erledigt, alles(&q).len(), alles(&z).len()), (3, 0, 3));
    }

    /// Alles unter `ordner`, mit Schrägstrich hinter Ordnern
    fn alles(ordner: &Path) -> Vec<String> {
        fn sammeln(o: &Path, wurzel: &Path, aus: &mut Vec<String>) {
            for e in fs::read_dir(o).unwrap().flatten() {
                let dir = e.file_type().unwrap().is_dir();
                aus.push(format!("{}{}", e.path().strip_prefix(wurzel).unwrap().display(), if dir { "/" } else { "" }));
                if dir {
                    sammeln(&e.path(), wurzel, aus);
                }
            }
        }
        let mut aus = Vec::new();
        sammeln(ordner, ordner, &mut aus);
        aus.sort();
        aus
    }

    fn fotos(q: &Path) {
        fs::create_dir_all(q.join("Fotos/tief/ganz")).unwrap();
        for n in ["a", "b", "c", "d", "tief/e", "tief/ganz/f"] {
            fs::write(q.join("Fotos").join(n), format!("Inhalt {n}")).unwrap();
        }
        // Nicht mehr „eben geschrieben“: Dann entscheidet das Merkmal, nicht der Inhalt
        std::thread::sleep(Duration::from_millis(30));
    }

    /// Was jemand anders tut, während nexplorer verschiebt
    fn dazwischen(q: &Path) {
        let f = q.join("Fotos");
        // Neu, länger, gleich lang mit alter Zeit, ausgetauscht, gelöscht
        fs::write(f.join("neu"), "neu").unwrap();
        fs::write(f.join("a"), "Inhalt a und mehr").unwrap();
        let zeit = fs::metadata(f.join("b")).unwrap().modified().unwrap();
        fs::write(f.join("b"), "INHALT b").unwrap();
        File::options().write(true).open(f.join("b")).unwrap().set_modified(zeit).unwrap();
        fs::write(f.join("neues c"), "Inhalt c").unwrap();
        fs::rename(f.join("neues c"), f.join("c")).unwrap();
        fs::remove_file(f.join("d")).unwrap();
    }

    const GEBLIEBEN: [&str; 5] = ["Fotos/", "Fotos/a", "Fotos/b", "Fotos/c", "Fotos/neu"];

    fn geblieben_pruefen(b: &Bericht, q: &Path) {
        assert_eq!(alles(q), GEBLIEBEN);
        assert_eq!(fs::read_to_string(q.join("Fotos/a")).unwrap(), "Inhalt a und mehr");
        assert_eq!(fs::read_to_string(q.join("Fotos/b")).unwrap(), "INHALT b");
        let mut namen: Vec<_> = b.fehler.iter().map(|f| f.split('“').next().unwrap().trim_start_matches('„')).collect();
        namen.sort();
        assert_eq!(namen, ["Fotos/a", "Fotos/b", "Fotos/c", "Fotos/neu"], "{:?}", b.fehler);
    }

    #[test]
    fn verschieben_loescht_nur_was_unveraendert_kopiert_wurde() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        for (q, z) in [(q.path(), z.path()), (z.path(), q.path())] {
            let (q, z) = (q.join("q"), z.join("z"));
            fs::create_dir(&z).unwrap();
            // Beim Festschreiben ist alles kopiert, aber noch nichts gelöscht
            for beim in [Phase::Festschreiben, Phase::Aufraeumen] {
                fotos(&q);
                let mut einmal = true;
                let b = uebertragen_mit(&[q.join("Fotos")], &z, Art::Verschieben, &Steuerung::default(), &mut |s| {
                    if s.phase == beim && std::mem::take(&mut einmal) {
                        dazwischen(&q);
                    }
                }, &mut nummer);
                assert!(!einmal);
                geblieben_pruefen(&b, &q);
                // Am Ziel liegt alles, wie es beim Kopieren war
                assert_eq!(fs::read_to_string(z.join("Fotos/b")).unwrap(), "Inhalt b");
                assert_eq!(b.geblieben, [z.join("Fotos")]);
                // Verschoben ist nur, was am alten Ort weg ist, in möglichst großen Teilen
                let mut quellen = b.quellen.clone();
                quellen.sort();
                assert_eq!(quellen, [q.join("Fotos/d"), q.join("Fotos/tief")]);
                fs::remove_dir_all(&q).unwrap();
                fs::remove_dir_all(z.join("Fotos")).unwrap();
            }
        }
    }

    #[test]
    fn waehrend_des_kopierens_geaendert_bleibt_liegen() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let datei = q.path().join("film");
        fs::write(&datei, vec![1u8; 20 << 20]).unwrap();
        let mut einmal = true;
        let b = uebertragen_mit(std::slice::from_ref(&datei), z.path(), Art::Verschieben, &Steuerung::default(), &mut |s| {
            if s.bytes > 0 && std::mem::take(&mut einmal) {
                // Ein Teil ist kopiert, der liegt aber noch nicht unter dem richtigen Namen da
                assert!(!z.path().join("film").exists());
                let teil = alles(z.path());
                assert!(teil.len() == 1 && teil[0].starts_with(".film.nexplorer-teil-"), "{teil:?}");
                use std::io::{Seek, Write};
                let mut f = File::options().write(true).open(&datei).unwrap();
                f.seek(io::SeekFrom::Start(5)).unwrap();
                f.write_all(b"neu").unwrap();
            }
        }, &mut nummer);
        assert_eq!((b.fehler.len(), b.quellen.len()), (1, 0));
        assert_eq!(b.geblieben, [z.path().join("film")]);
        assert_eq!(&fs::read(&datei).unwrap()[4..9], [1, b'n', b'e', b'u', 1]);
    }

    #[test]
    fn ersetzen_und_zusammenfuehren_loeschen_auch_nur_kopiertes() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let (q, z, heim) = (q.path().join("q"), z.path().join("z"), z.path().join("korb"));
        for (antwort, bleibt_altes) in [(Entscheidung::Ersetzen, false), (Entscheidung::Zusammenfuehren, true)] {
            fotos(&q);
            fs::create_dir_all(z.join("Fotos")).unwrap();
            fs::write(z.join("Fotos/altes"), "alt").unwrap();
            let mut einmal = true;
            let b = uebertragen_voll(&[q.join("Fotos")], &z, Art::Verschieben, &Steuerung::default(), &mut |s| {
                if s.phase == Phase::Festschreiben && std::mem::take(&mut einmal) {
                    dazwischen(&q);
                }
            }, &mut |_| (antwort, true), Some(&heim));
            assert_eq!(z.join("Fotos/altes").exists(), bleibt_altes);
            for (n, inhalt) in [("a", "Inhalt a und mehr"), ("b", "INHALT b"), ("c", "Inhalt c"), ("neu", "neu")] {
                assert_eq!(fs::read_to_string(q.join("Fotos").join(n)).unwrap(), inhalt);
            }
            assert_eq!(alles(&q), GEBLIEBEN);
            assert!(b.fehler.len() >= 3, "{:?}", b.fehler);
            assert_eq!(fs::read_to_string(z.join("Fotos/tief/ganz/f")).unwrap(), "Inhalt tief/ganz/f");
            fs::remove_dir_all(&q).unwrap();
            fs::remove_dir_all(&z).unwrap();
        }
    }

    #[test]
    fn genau_dorthin_verschieben_loescht_auch_nur_kopiertes() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let (q, z) = (q.path().join("q"), z.path().join("neu/z"));
        fotos(&q);
        let mut einmal = true;
        let paar = (q.join("Fotos"), z.join("Fotos"));
        let b = verschieben_genau(std::slice::from_ref(&paar), &Steuerung::default(), &mut |s| {
            if s.phase == Phase::Festschreiben && std::mem::take(&mut einmal) {
                dazwischen(&q);
            }
        });
        geblieben_pruefen(&b, &q);
        // Ist der Platz besetzt, geschieht nichts; ohne Zwischenfall geht der ganze Ordner
        let b = verschieben_genau(std::slice::from_ref(&paar), &Steuerung::default(), &mut |_| {});
        assert_eq!((b.fehler.len(), b.quellen.len()), (1, 0));
        let mut nichts = |_: &Stand| {};
        verschieben_nach(&q.join("Fotos"), &z.join("anders"), &Steuerung::default(), &mut nichts).unwrap();
        assert!(!q.join("Fotos").exists() && z.join("anders/neu").exists());
    }

    #[test]
    fn auf_sticks_geht_es_beim_kopieren_hinaus() {
        use std::io::{Seek, SeekFrom, Write};
        // Neben dem Testprogramm, also auf einer echten Platte
        let ort = tempfile::tempdir_in(std::env::current_exe().unwrap().parent().unwrap()).unwrap();
        let (q, z) = (ort.path().join("q"), ort.path().join("z"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        let inhalt: Vec<u8> = (0..100u32 << 18).flat_map(|i| i.to_le_bytes()).collect();
        fs::write(q.join("gross"), &inhalt).unwrap();
        // Eine Datei mit Loch: der Anfang der Stücke zählt ab der Stelle in der Datei
        let mut loch = fs::File::create(q.join("loch")).unwrap();
        loch.seek(SeekFrom::Start(50 << 20)).unwrap();
        loch.write_all(&inhalt[..20 << 20]).unwrap();
        drop(loch);
        let kopieren = || {
            kopieren::HINAUS.with_borrow_mut(Vec::clear);
            let b = uebertragen(&[q.join("gross"), q.join("loch")], &z, Art::Kopieren);
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            for (quelle, ziel) in b.quellen.iter().zip(&b.ziele) {
                assert!(fs::read(quelle).unwrap() == fs::read(ziel).unwrap(), "{ziel:?}");
            }
            kopieren::HINAUS.with_borrow(Vec::clone)
        };
        assert!(kopieren().is_empty(), "auf der eigenen Platte nicht");
        crate::wechsel::ALLES_ABZIEHBAR.with(|a| a.set(true));
        kopieren::OHNE_REFLINK.with(|a| a.set(true));
        let hinaus = kopieren();
        crate::wechsel::ALLES_ABZIEHBAR.with(|a| a.set(false));
        kopieren::OHNE_REFLINK.with(|a| a.set(false));
        // Die große Datei lückenlos, und gewartet wurde bis 64 MB vor dem Ende
        let mb = |i: u64| i << 20;
        let gross: Vec<_> = hinaus.iter().filter(|h| !h.2).take(12).map(|h| (h.0, h.1)).collect();
        assert_eq!(gross, (0..12).map(|i| (mb(8 * i), mb(8))).collect::<Vec<_>>());
        assert_eq!(hinaus.iter().filter(|h| h.2).map(|h| h.0 + h.1).max(), Some(mb(96 - 64)));
        assert!(hinaus.contains(&(mb(50), mb(8), false)), "{hinaus:?}");
    }

    #[test]
    fn ohne_festschreiben_bleibt_die_quelle() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let (q, z) = (q.path().join("q"), z.path().to_path_buf());
        fotos(&q);
        let vorher = alles(&q);
        kopieren::FESTSCHREIBEN_SCHEITERT.with(|f| f.set(true));
        let b = uebertragen(&[q.join("Fotos")], &z, Art::Verschieben);
        kopieren::FESTSCHREIBEN_SCHEITERT.with(|f| f.set(false));
        assert_eq!(alles(&q), vorher);
        assert!(b.quellen.is_empty() && b.geblieben == [z.join("Fotos")]);
        assert!(b.fehler.len() == 1 && b.fehler[0].contains("Am alten Ort ist noch alles da"), "{:?}", b.fehler);
    }

    #[test]
    fn abbruch_beim_verschieben_laesst_fertiges_fertig() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        fs::write(q.path().join("eins"), "1").unwrap();
        fs::write(q.path().join("zwei"), vec![2u8; 20 << 20]).unwrap();
        let st = Steuerung::default();
        let b = uebertragen_mit(&[q.path().join("eins"), q.path().join("zwei")], z.path(), Art::Verschieben, &st, &mut |s| {
            if s.bytes > 1 {
                st.abbruch.store(true, Ordering::Relaxed);
            }
        }, &mut nummer);
        assert!(b.abgebrochen && b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!((b.ziele, alles(z.path()), alles(q.path())), (vec![z.path().join("eins")], vec!["eins".into()], vec!["zwei".into()]));
    }

    #[test]
    fn uebersprungenes_bleibt_beim_verschieben_an_seinem_ort() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let q = q.path().join("q");
        fotos(&q);
        let c = CString::new(q.join("Fotos/tief/rohr").as_os_str().as_bytes()).unwrap();
        // SAFETY: gültiger Pfad
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let b = uebertragen(&[q.join("Fotos")], z.path(), Art::Verschieben);
        assert_eq!(b.fehler, ["„Fotos/tief/rohr“: Gerätedateien, Sockets und FIFOs kopiert nexplorer nicht"]);
        assert_eq!(alles(&q), ["Fotos/", "Fotos/tief/", "Fotos/tief/rohr"]);
        assert!(z.path().join("Fotos/tief/ganz/f").exists() && !b.abgebrochen);
    }

    #[test]
    fn zwischendurch_belegter_name_wird_nicht_ueberschrieben() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        fs::write(q.path().join("a"), "unser").unwrap();
        let ziel = z.path().join("a");
        let b = uebertragen_mit(&[q.path().join("a")], z.path(), Art::Verschieben, &Steuerung::default(), &mut |s| {
            if s.bytes > 0 && !ziel.exists() {
                fs::write(&ziel, "fremd").unwrap();
            }
        }, &mut nummer);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(&ziel).unwrap(), "fremd");
        assert_eq!(b.ziele, [z.path().join("a (2)")]);
        assert_eq!(alles(z.path()), ["a", "a (2)"]);
        assert!(!q.path().join("a").exists());
    }

    #[test]
    fn schreibgeschuetzte_ordner_verschieben_und_loeschen() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let modus = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let anlegen = |q: &Path| {
            fotos(q);
            for o in ["Fotos/tief/ganz", "Fotos/tief", "Fotos"] {
                fs::set_permissions(q.join(o), fs::Permissions::from_mode(0o555)).unwrap();
            }
        };
        // Auf ein anderes Laufwerk
        let q = q.path();
        anlegen(q);
        let b = uebertragen(&[q.join("Fotos")], z.path(), Art::Verschieben);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(!q.join("Fotos").exists());
        assert_eq!(modus(&z.path().join("Fotos/tief")), 0o555);
        // Auf demselben in einen anderen Ordner
        fs::create_dir(z.path().join("dort")).unwrap();
        let b = uebertragen(&[z.path().join("Fotos")], &z.path().join("dort"), Art::Verschieben);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(modus(&z.path().join("dort/Fotos")), 0o555);
        // Endgültig löschen
        let b = loeschen(&[z.path().join("dort/Fotos")]);
        assert_eq!((b.erledigt, alles(z.path())), (1, vec!["dort/".to_string()]), "{:?}", b.fehler);
        // Bleibt etwas darin, bekommt der Ordner seine Rechte zurück
        anlegen(q);
        let b = uebertragen_mit(&[q.join("Fotos")], z.path(), Art::Verschieben, &Steuerung::default(), &mut |s| {
            if s.phase == Phase::Festschreiben {
                fs::write(q.join("Fotos/a"), "geändert").unwrap();
            }
        }, &mut nummer);
        assert_eq!(b.fehler.len(), 1, "{:?}", b.fehler);
        assert_eq!((alles(q), modus(&q.join("Fotos"))), (vec!["Fotos/".to_string(), "Fotos/a".into()], 0o555));
        freigeben(q);
        freigeben(z.path());
    }

    #[test]
    fn loecher_verknuepfte_namen_und_rechte_bleiben() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        for (q, z) in [(q.path(), z.path()), (z.path(), q.path())] {
            let o = q.join("Ordner");
            fs::create_dir(&o).unwrap();
            // 64 MB, darin 3 Bytes und am Ende nichts
            let f = File::create(o.join("abbild")).unwrap();
            f.set_len(64 << 20).unwrap();
            std::os::unix::fs::FileExt::write_all_at(&f, b"da!", 30 << 20).unwrap();
            fs::write(o.join("x"), "eins").unwrap();
            fs::hard_link(o.join("x"), o.join("y")).unwrap();
            let acl = crate::schlagworte::tests::acl_mit_maske();
            let mit_acl = crate::schlagworte::attribut_setzen(&o.join("x"), "system.posix_acl_access", Some(&acl), "ACLs").is_ok();
            let mut letzter = Stand::default();
            let b = uebertragen_mit(std::slice::from_ref(&o), z, Art::Verschieben, &Steuerung::default(), &mut |s| {
                letzter = s.clone()
            }, &mut nummer);
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            assert!(!o.exists());
            let dort = |n: &str| fs::metadata(z.join("Ordner").join(n)).unwrap();
            assert_eq!(dort("abbild").len(), 64 << 20);
            assert!(dort("abbild").blocks() * 512 < 1 << 20, "Löcher bleiben: {} Blöcke", dort("abbild").blocks());
            let inhalt = fs::read(z.join("Ordner/abbild")).unwrap();
            assert_eq!(&inhalt[(30 << 20) - 1..(30 << 20) + 4], b"\0da!\0");
            assert_eq!(inhalt.iter().filter(|&&b| b != 0).count(), 3);
            assert_eq!((dort("x").ino(), dort("x").nlink()), (dort("y").ino(), 2));
            if mit_acl {
                let acl = |p: &Path| crate::schlagworte::attribut(p, "system.posix_acl_access", true);
                assert!(acl(&z.join("Ordner/x")).is_some());
            }
            assert!(letzter.bytes >= letzter.gesamt - 4, "{letzter:?}");
            fs::remove_dir_all(z.join("Ordner")).unwrap();
        }
    }

    #[test]
    fn in_sich_selbst_auch_ueber_eine_verknuepfung() {
        let tmp = tempfile::tempdir().unwrap();
        baum(tmp.path());
        symlink("Projekt/tief", tmp.path().join("abkuerzung")).unwrap();
        symlink(tmp.path(), tmp.path().join("Projekt/zurueck")).unwrap();
        let ziel = tmp.path().join("abkuerzung");
        for art in [Art::Kopieren, Art::Verschieben] {
            let b = uebertragen(&[tmp.path().join("Projekt")], &ziel, art);
            assert_eq!((b.fehler.len(), b.ziele.len()), (1, 0), "{:?}", b.fehler);
        }
        // Derselbe Ordner auf einem Umweg: Verschieben hat nichts zu tun, Kopieren gibt ein Duplikat
        let umweg = tmp.path().join("Projekt/zurueck");
        assert_eq!(uebertragen(&[tmp.path().join("Bericht.txt")], &umweg, Art::Verschieben).uebersprungen, 1);
        let b = uebertragen_mit(&[tmp.path().join("Bericht.txt")], &umweg, Art::Kopieren, &Steuerung::default(), &mut |_| {}, &mut |_| {
            panic!("keine Frage")
        });
        assert_eq!(b.ziele, [umweg.join("Bericht (2).txt")]);
    }

    #[test]
    fn lange_namen_gehen() {
        let Some((q, z)) = zwei_laufwerke() else { return };
        let name = "ü".repeat(127) + "x";
        fs::write(q.path().join(&name), "neu").unwrap();
        fs::write(z.path().join(&name), "alt").unwrap();
        for art in [Art::Kopieren, Art::Verschieben] {
            let heim = z.path().join(format!("korb{art:?}"));
            let (b, _) = mit_antworten(&[q.path().join(&name)], z.path(), art, &heim, &[(Entscheidung::Ersetzen, false)]);
            // Der Papierkorb braucht den Namen plus „.trashinfo“
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            assert_eq!(fs::read_to_string(z.path().join(&name)).unwrap(), "neu");
        }
    }

    #[test]
    fn freie_namen() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join(".bashrc"), "").unwrap();
        fs::write(d.join("a.tar.gz"), "").unwrap();
        assert_eq!(freier_name(d, ".bashrc".as_ref()), d.join(".bashrc (2)"));
        assert_eq!(freier_name(d, "a.tar.gz".as_ref()), d.join("a (2).tar.gz"));
        fs::write(d.join("a (2).tar.gz"), "").unwrap();
        assert_eq!(freier_name(d, "a.tar.gz".as_ref()), d.join("a (3).tar.gz"));
        // Auch, was kein UTF-8 ist
        let roh = OsStr::from_bytes(b"\xff.txt");
        fs::write(d.join(roh), "").unwrap();
        assert_eq!(freier_name(d, roh), d.join(OsStr::from_bytes(b"\xff (2).txt")));
        assert_eq!(freier_name(d, "neu".as_ref()), d.join("neu"));
    }
}
