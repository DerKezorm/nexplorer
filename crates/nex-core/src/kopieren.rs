//! Der Kopierkern: legt eine Kopie an und merkt sich dabei Datei für Datei, was genau kopiert wurde. Nur das wird beim
//! Verschieben auf ein anderes Laufwerk danach aus der Quelle gelöscht ([`quelle_entfernen`]), und nur, wenn es noch
//! genauso daliegt. Was währenddessen dazukam oder geändert wurde, bleibt, wo es ist.
//!
//! Eine Problemdatei (nicht lesbar, FIFO, Name am Ziel nicht möglich) wird übersprungen und gemeldet; Abbruch und ein
//! volles Ziel beenden die Kopie und räumen sie weg.
//!
//! Ist ein Laufwerk weg, wartet die Kopie ([`crate::verbindung`]) und macht dort weiter, wo sie war. Eine große Datei
//! geht weiter, wenn die Quelle Größe und Änderungszeit behalten hat, und zwar ab der letzten Stelle, bis zu der das
//! Ziel alles festgeschrieben hatte ([`SICHERN`]). Was danach kam, wird neu geschrieben: Es kann überall Lücken haben,
//! nicht nur am Ende. Anfang und Ende des sicheren Teils werden mit der Quelle verglichen; den ganzen zurückzulesen
//! dauerte im Netz so lange, wie ihn neu zu schreiben. Stimmt etwas nicht, beginnt die Datei von vorn.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::{symlink, DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::dateiop::{entfernen, fehlertext, gleicher_inhalt, umbenennen_sicher, Melder};
use crate::verbindung::{nicht_da, stoerung, Unbestaetigt};
use crate::{t, tf};

/// Stücke für copy_file_range: groß genug für Tempo, klein genug, dass Pause und Abbruch sofort greifen
const STUECK: u64 = 8 << 20;

/// Nach jeweils so viel schreibt eine Datei auf Stick oder Netzlaufwerk fest: Bis hierhin geht sie nach einem Ausfall
/// weiter
const SICHERN: u64 = if cfg!(test) { 16 << 20 } else { 256 << 20 };

/// Über eine langsame Leitung schon nach einem Achtel davon, wenn so viel Zeit vergangen ist
const SICHERN_SPAETESTENS: Duration = Duration::from_secs(15);

/// So viel vom Ende des sicheren Teils wird vor dem Weitermachen verglichen (und ein Achtel davon am Anfang)
const PROBE: u64 = 8 << 20;

/// So viele Ein-/Ausgabefehler hintereinander heißen: Da ist das Laufwerk weg, nicht eine Datei kaputt
const FEHLER_IN_FOLGE: u32 = 20;

/// Woran sich erkennen lässt, ob eine Datei noch dieselbe ist und niemand hineingeschrieben hat
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Merkmal {
    dev: u64,
    ino: u64,
    groesse: u64,
    geaendert: (i64, i64),
    ctime: (i64, i64),
    namen: u64,
}

impl Merkmal {
    fn von(d: &fs::Metadata) -> Merkmal {
        Merkmal {
            dev: d.dev(),
            ino: d.ino(),
            groesse: d.len(),
            geaendert: (d.mtime(), d.mtime_nsec()),
            ctime: (d.ctime(), d.ctime_nsec()),
            namen: d.nlink(),
        }
    }

    /// `genau`: Nummer und ctime zählen mit (siehe [`genaues_dateisystem`])
    fn noch_so(&self, jetzt: &Merkmal, genau: bool) -> bool {
        self.groesse == jetzt.groesse
            && self.geaendert == jetzt.geaendert
            && (!genau
                || (self.dev == jetzt.dev
                    && self.ino == jetzt.ino
                    // Bei harten Verknüpfungen ändert schon das Löschen des anderen Namens die ctime
                    && (self.namen > 1 || self.ctime == jetzt.ctime)))
    }

    /// Eben erst geschrieben: Eine weitere Änderung könnte dieselbe Zeit tragen, dann zählt der Inhalt. Ohne
    /// Nanosekunden (FAT rechnet in Schritten von 2 s) dauert „eben“ entsprechend länger.
    fn eben_geschrieben(&self) -> bool {
        let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as i128;
        let grenze = if self.geaendert.1 == 0 { Duration::from_secs(3) } else { Duration::from_millis(20) };
        [self.geaendert, self.ctime]
            .iter()
            .any(|(s, ns)| (jetzt - (*s as i128 * 1_000_000_000 + *ns as i128)).unsigned_abs() < grenze.as_nanos())
    }
}

/// Hat das Dateisystem feste Dateinummern und eine echte ctime? FAT, exFAT und Netzlaufwerke denken sich beides beim
/// Einlesen aus; dort zählen nur Größe und Änderungszeit.
pub(crate) fn genaues_dateisystem(art: &str) -> bool {
    matches!(art, "btrfs" | "ext2" | "ext3" | "ext4" | "xfs" | "f2fs" | "bcachefs" | "zfs" | "tmpfs")
}

/// Was kopiert wurde
#[derive(Debug)]
pub(crate) enum Knoten {
    /// Datei oder Verknüpfung; `eben`: beim Kopieren gerade erst geschrieben
    Blatt { name: OsString, merkmal: Merkmal, eben: bool },
    /// Ein Ordner; `uebersprungen`: was darin nicht kopiert werden konnte
    Ordner { name: OsString, kinder: Vec<Knoten>, uebersprungen: Vec<OsString> },
}

impl Knoten {
    fn name(&self) -> &OsString {
        match self {
            Knoten::Blatt { name, .. } | Knoten::Ordner { name, .. } => name,
        }
    }

    /// Wie viele Einträge, mit den Ordnern
    pub(crate) fn anzahl(&self) -> usize {
        match self {
            Knoten::Blatt { .. } => 1,
            Knoten::Ordner { kinder, .. } => 1 + kinder.iter().map(Knoten::anzahl).sum::<usize>(),
        }
    }
}

impl Knoten {
    /// Wie viele Bytes in den Dateien stecken
    pub(crate) fn bytes(&self) -> u64 {
        match self {
            Knoten::Blatt { merkmal, .. } => merkmal.groesse,
            Knoten::Ordner { kinder, .. } => kinder.iter().map(Knoten::bytes).sum(),
        }
    }
}

/// Eine fertige Kopie: was sie enthält, und je übersprungenem Eintrag ein Satz
#[derive(Debug)]
pub(crate) struct Kopie {
    pub knoten: Knoten,
    pub fehler: Vec<String>,
    /// Übersprungenes, bei dem ein neuer Versuch helfen kann
    pub gescheitert: Vec<PathBuf>,
}

/// Kann es beim nächsten Mal klappen? Eigene Sätze („FIFOs kopiert nexplorer nicht“) gelten immer.
pub(crate) fn lohnt_noch_einmal(e: &io::Error) -> bool {
    e.raw_os_error().is_some() || e.kind() == io::ErrorKind::InvalidData
}

/// Ein Pfad für Meldungen: ab dem Ordner `oben`, in dem das Übertragene liegt
pub(crate) fn kurz(pfad: &Path, oben: &Path) -> String {
    pfad.strip_prefix(oben).unwrap_or(pfad).to_string_lossy().into_owned()
}

enum Fehlschlag {
    /// Nur dieser eine Eintrag: überspringen, weiter
    Dieser(io::Error),
    /// Beendet die ganze Kopie
    Alles(io::Error),
}

/// Wie kopiert wird
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Wie {
    /// Jeden kopierten Eintrag merken, um ihn danach aus der Quelle zu löschen (Verschieben)
    pub merken: bool,
    /// Jede Datei gleich festschreiben (Netz: dort meldet erst das den Fehler)
    pub einzeln_fest: bool,
    /// Auf Stick oder Karte: gleich beim Kopieren hinausschreiben. Sonst wäre der Balken in Sekunden voll und danach
    /// käme lange nichts.
    pub stetig: bool,
}

/// So viel darf bei [`Wie::stetig`] noch unterwegs sein
const UNTERWEGS: u64 = 64 << 20;

struct Kopierer<'k, 'm> {
    melder: &'k mut Melder<'m>,
    wie: Wie,
    oben: &'k Path,
    fehler: Vec<String>,
    gescheitert: Vec<PathBuf>,
    /// Auf Stick oder Netzlaufwerk: in großen Dateien zwischendurch festschreiben ([`SICHERN`])
    sichern: bool,
    /// Die Datei, die gerade entsteht
    halb: Option<Halb>,
    /// Ist der oberste Ordner der Kopie angelegt? Und seine Nummer: Steckt er in der Quelle, darf die Kopie nicht
    /// hineinlaufen
    angelegt: bool,
    eigen: Option<(u64, u64)>,
    /// Dateien mit mehreren Namen: wo die Kopie des ersten liegt
    mehrfach: HashMap<(u64, u64), (PathBuf, Merkmal)>,
    in_folge: u32,
    /// Bei [`Wie::stetig`]: kleine Dateien seit dem letzten Hinausschreiben
    unterwegs: u64,
}

/// Eine angefangene Datei am Ziel
#[derive(Clone, Copy)]
struct Halb {
    merkmal: Merkmal,
    /// So weit ist geschrieben
    stelle: u64,
    /// So weit ist es fest auf dem Datenträger
    sicher: u64,
    sicher_seit: Instant,
    /// Wie oft das Ziel weg war, als sie zuletzt offen war
    runde: u32,
}

/// Wartet, wenn `e` heißt, dass ein Laufwerk weg ist; `true`: Es ist zurück, noch einmal versuchen. Was am Ziel dabei
/// verloren ging, ist dann nachgeholt.
pub(crate) fn nochmal(melder: &mut Melder, e: &io::Error, quelle: Option<&Path>, ziel: Option<&Path>) -> io::Result<bool> {
    let runde = melder.ziel_war_weg();
    if !melder.abwarten(e, quelle, ziel)? {
        return Ok(false);
    }
    if melder.ziel_war_weg() != runde {
        if let (Some(w), Some(z)) = (&mut melder.wacht, ziel) {
            w.fest_oeffnen(z);
        }
        klaeren(melder)?;
    }
    Ok(true)
}

/// Nach einem Ausfall: sieht nach, ob das zuletzt Kopierte wirklich am Ziel ist, und holt nach, was fehlt. Was sich
/// nicht nachholen lässt, steht in `Wacht::verloren`. `Err`: abgebrochen.
fn klaeren(melder: &mut Melder) -> io::Result<()> {
    let Some(w) = &mut melder.wacht else { return Ok(()) };
    // Ein Ausfall beim Nachsehen selbst: Die Schleife unten nimmt die neuen Zweifel mit
    if std::mem::replace(&mut w.klaert, true) {
        return Ok(());
    }
    let stand = melder.stand.clone();
    let r = alles_klaeren(melder);
    melder.stand = stand;
    if let Some(w) = &mut melder.wacht {
        w.klaert = false;
    }
    r
}

fn alles_klaeren(melder: &mut Melder) -> io::Result<()> {
    let mut runde = None;
    loop {
        let jetzt = melder.ziel_war_weg();
        let Some(w) = &mut melder.wacht else { return Ok(()) };
        if runde != Some(jetzt) {
            runde = Some(jetzt);
            // Auch ein Umbenennen kann verloren gehen
            for (teil, nach) in &w.umbenennungen {
                if fs::symlink_metadata(nach).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) && teil.symlink_metadata().is_ok() {
                    let _ = umbenennen_sicher(teil, nach);
                }
            }
        }
        let Some(u) = w.unbestaetigt.iter().find(|u| u.zweifel).cloned() else { return Ok(()) };
        let r = eines_klaeren(melder, &u);
        if let Err(e) = &r {
            if e.kind() == io::ErrorKind::Interrupted {
                return r;
            }
            if melder.abwarten(e, Some(&u.quelle), Some(&u.ziel))? {
                continue;
            }
        }
        // Die Quelle ist schon gelöscht (Verschieben): Dann war die Kopie fest geschrieben, es genügt, dass sie da ist
        let r = r.or_else(|e| {
            let weg = u.quelle.symlink_metadata().is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
            if weg && u.ziel.symlink_metadata().is_ok() { Ok(()) } else { Err(e) }
        });
        let Some(w) = &mut melder.wacht else { return Ok(()) };
        // Kam währenddessen noch ein Ausfall, ist der Eintrag wieder im Zweifel
        if r.is_ok() && w.ziel_war_weg != jetzt {
            continue;
        }
        let Some(i) = w.unbestaetigt.iter().position(|a| a.ziel == u.ziel) else { continue };
        match r {
            Ok(()) => w.unbestaetigt[i].zweifel = false,
            Err(e) => {
                w.unbestaetigt.remove(i);
                w.verloren.push((u.quelle, u.ziel, fehlertext(&e)));
            }
        }
    }
}

fn eines_klaeren(melder: &mut Melder, u: &Unbestaetigt) -> io::Result<()> {
    melder.steuerung.weiter()?;
    if let Some(fertig) = u.ordner {
        match fs::symlink_metadata(&u.ziel) {
            Ok(d) if d.is_dir() => return Ok(()),
            Ok(_) => return Err(satz(t!("am Ziel liegt dort jetzt etwas anderes"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        ordner_anlegen(melder, &u.ziel)?;
        if fertig {
            // Zeit und Rechte sind hier nicht so wichtig wie der Inhalt
            let _ = fs::symlink_metadata(&u.quelle).and_then(|d| ordner_abschluss(&u.quelle, &u.ziel, &d));
        }
        return Ok(());
    }
    if vergleichen(&u.quelle, &u.ziel, melder)? {
        return Ok(());
    }
    let wie = Wie { einzeln_fest: true, ..Default::default() };
    let am_ziel = match fs::symlink_metadata(&u.ziel) {
        Ok(d) => Some(d),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let dorthin = u.teil.as_ref().unwrap_or(&u.ziel);
    if let (Some(_), Some(d)) = (&u.teil, &am_ziel) {
        // Unter dem richtigen Namen: nur ersetzen, was sicher unser beschädigter Rest ist, nichts, das inzwischen
        // jemand geändert hat
        let zeit = fs::symlink_metadata(&u.quelle)?.mtime();
        if !d.is_file() || (d.len() > 0 && (d.mtime() - zeit).abs() > 2) {
            return Err(satz(t!("liegt am Ziel anders, als es kopiert wurde")));
        }
    }
    if dorthin.symlink_metadata().is_ok() {
        entfernen(dorthin)?;
    }
    let kopie = kopieren(&u.quelle, dorthin, wie, melder);
    if let Some(w) = &mut melder.wacht {
        // Den Eintrag dafür gibt es schon
        if let Some(i) = w.unbestaetigt.iter().rposition(|a| a.ziel == *dorthin && a.quelle == u.quelle) {
            if u.teil.is_some() || w.unbestaetigt.iter().position(|a| a.ziel == *dorthin) != Some(i) {
                w.unbestaetigt.remove(i);
            }
        }
    }
    kopie?;
    if u.teil.is_some() {
        if am_ziel.is_some() { fs::rename(dorthin, &u.ziel)? } else { umbenennen_sicher(dorthin, &u.ziel)? }
    }
    Ok(())
}

/// Ein neuer Ordner, nur für den Benutzer. Nie in den leeren Ordner unter einem verschwundenen Laufwerk.
fn ordner_anlegen(melder: &mut Melder, ziel: &Path) -> io::Result<()> {
    stoerung("anlegen", ziel, 0)?;
    DirBuilder::new().mode(0o700).create(ziel)?;
    let dort = fs::symlink_metadata(ziel)?.dev();
    if melder.fremd(ziel.parent().unwrap_or(ziel), dort) {
        let _ = fs::remove_dir(ziel);
        return Err(nicht_da());
    }
    Ok(())
}

/// Liegt am Ziel dasselbe wie in der Quelle? Liest vom Datenträger, nicht aus dem Zwischenspeicher.
fn vergleichen(quelle: &Path, ziel: &Path, melder: &Melder) -> io::Result<bool> {
    let da = match fs::symlink_metadata(ziel) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        d => d?,
    };
    let original = fs::symlink_metadata(quelle)?;
    if original.is_symlink() {
        return Ok(da.is_symlink() && fs::read_link(quelle)? == fs::read_link(ziel)?);
    }
    if !da.is_file() || da.len() != original.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (File::open(quelle)?, File::open(ziel)?);
    // SAFETY: gültige Nummer
    unsafe { libc::posix_fadvise(b.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    let (mut pa, mut pb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        melder.steuerung.weiter()?;
        let n = lesen_voll(&mut a, &mut pa)?;
        if lesen_voll(&mut b, &mut pb)? != n || pa[..n] != pb[..n] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

/// Steht der Eintrag genau so (Groß- und Kleinschreibung) in seinem Ordner?
fn genau_da(ziel: &Path) -> bool {
    let (Some(ordner), Some(name)) = (ziel.parent(), ziel.file_name()) else { return false };
    fs::read_dir(ordner).is_ok_and(|l| l.flatten().any(|e| e.file_name() == name))
}

/// Kopiert eine Datei, Verknüpfung oder einen ganzen Ordner nach `ziel` (gibt es noch nicht). Inhalt, Rechte samt ACLs,
/// Attribute und Änderungszeit gehen mit, ebenso Löcher und harte Verknüpfungen darin. `Err`: Es ist nichts entstanden.
pub(crate) fn kopieren(quelle: &Path, ziel: &Path, wie: Wie, melder: &mut Melder) -> io::Result<Kopie> {
    let oben = quelle.parent().unwrap_or(Path::new("/"));
    let sichern = melder.wacht.as_ref().is_some_and(|w| !w.auf_fester_platte(ziel));
    let mut k = Kopierer {
        sichern,
        melder,
        wie,
        oben,
        fehler: Vec::new(),
        gescheitert: Vec::new(),
        halb: None,
        angelegt: false,
        eigen: None,
        mehrfach: HashMap::new(),
        in_folge: 0,
        unterwegs: 0,
    };
    match k.eintrag(quelle, ziel) {
        Ok(knoten) => Ok(Kopie { knoten, fehler: k.fehler, gescheitert: k.gescheitert }),
        Err(Fehlschlag::Dieser(e)) => Err(e),
        Err(Fehlschlag::Alles(e)) => {
            // Nur was wir angelegt haben; Fremdes unter dem Namen bleibt
            // (auf einem Laufwerk, das weg ist, räumt das der nächste Start)
            if k.angelegt && !k.melder.wacht.as_ref().is_some_and(|w| w.rest_liegt) && entfernen(ziel).is_err() {
                if let Some(w) = &mut k.melder.wacht {
                    w.rest_liegt = true;
                }
            }
            Err(e)
        }
    }
}

pub(crate) fn nummer(pfad: &Path) -> Option<(u64, u64)> {
    fs::symlink_metadata(pfad).ok().map(|d| (d.dev(), d.ino()))
}

fn satz(text: &str) -> io::Error {
    io::Error::other(text.to_string())
}

/// Beim nächsten Versuch kann es gehen
fn halb_gelesen() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, t!("ließ sich nicht ganz lesen"))
}

/// Ein Eintrag, von dem noch nichts am Ziel liegt; nur ein Abbruch beendet alles
fn nur_dieser(e: io::Error) -> Fehlschlag {
    if e.kind() == io::ErrorKind::Interrupted { Fehlschlag::Alles(e) } else { Fehlschlag::Dieser(e) }
}

/// Fehler beim Anlegen, die sonst niemand versteht
fn anlegen_fehler(e: io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(libc::EEXIST) => satz(t!("gibt es am Ziel schon (vielleicht nur anders groß geschrieben)")),
        Some(libc::EINVAL | libc::EILSEQ) => satz(t!("diesen Namen nimmt das Laufwerk nicht an")),
        _ => e,
    }
}

/// Was das Ziel nicht speichern kann (Rechte auf FAT, Zeiten im Netz), lässt die Kopie nicht scheitern
fn wenn_moeglich(r: io::Result<()>) -> io::Result<()> {
    match r {
        Err(e) if matches!(e.raw_os_error(), Some(libc::EPERM | libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL)) => Ok(()),
        r => r,
    }
}

impl Kopierer<'_, '_> {
    /// Ordnet einen Fehler ein, der beim Schreiben nach `ziel` kam
    fn einordnen(&mut self, e: io::Error, ziel: &Path) -> Fehlschlag {
        use io::ErrorKind::{Interrupted, QuotaExceeded, ReadOnlyFilesystem, StorageFull};
        let ende = matches!(e.kind(), Interrupted | StorageFull | QuotaExceeded | ReadOnlyFilesystem)
            || matches!(e.raw_os_error(), Some(libc::ENODEV | libc::ENXIO | libc::ENOTCONN | libc::ESHUTDOWN | libc::ENOMEDIUM));
        if e.raw_os_error() == Some(libc::EIO) {
            self.in_folge += 1;
        }
        if ende || self.in_folge >= FEHLER_IN_FOLGE || ziel.parent().is_some_and(|o| fs::symlink_metadata(o).is_err()) {
            Fehlschlag::Alles(e)
        } else {
            Fehlschlag::Dieser(e)
        }
    }

    fn eintrag(&mut self, quelle: &Path, ziel: &Path) -> Result<Knoten, Fehlschlag> {
        self.melder.steuerung.weiter().map_err(Fehlschlag::Alles)?;
        let daten = self.wiederholt(quelle, None, |k| {
            let d = stoerung("lesen", quelle, 0).and_then(|()| fs::symlink_metadata(quelle))?;
            let ort = if d.is_dir() { quelle } else { quelle.parent().unwrap_or(quelle) };
            if k.melder.fremd(ort, d.dev()) { Err(nicht_da()) } else { Ok(d) }
        });
        let daten = daten.map_err(nur_dieser)?;
        let typ = daten.file_type();
        if typ.is_dir() {
            return self.ordner(quelle, ziel, &daten);
        }
        // Was scheitert, zählt trotzdem als erledigt, sonst kommt der Balken nie ans Ende
        let vorher = self.melder.stand.bytes;
        let ergebnis = if typ.is_symlink() {
            self.verknuepfung(quelle, ziel, &daten)
        } else if typ.is_file() {
            self.datei(quelle, ziel)
        } else {
            Err(satz(t!("Gerätedateien, Sockets und FIFOs kopiert nexplorer nicht")))
        };
        match ergebnis {
            Ok(knoten) => {
                self.in_folge = 0;
                Ok(knoten)
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Err(Fehlschlag::Alles(e)),
            Err(e) => {
                self.melder.stand.bytes = vorher + daten.len() * self.melder.steuerung.faktor();
                self.melder.stand.dateien += 1;
                Err(self.einordnen(e, ziel))
            }
        }
    }

    /// Tut etwas, und nach einem Ausfall noch einmal
    fn wiederholt<T>(&mut self, quelle: &Path, ziel: Option<&Path>, mut tun: impl FnMut(&mut Self) -> io::Result<T>) -> io::Result<T> {
        loop {
            match tun(self) {
                Err(e) if nochmal(self.melder, &e, Some(quelle), ziel)? => {}
                r => return r,
            }
        }
    }

    fn verknuepfung(&mut self, quelle: &Path, ziel: &Path, daten: &fs::Metadata) -> io::Result<Knoten> {
        let mut erneut = false;
        let angelegt = self.wiederholt(quelle, Some(ziel), |k| {
            let wohin = fs::read_link(quelle)?;
            stoerung("anlegen", ziel, 0)?;
            match symlink(&wohin, ziel) {
                // Kam beim ersten Mal an, nur die Antwort nicht mehr
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && erneut && fs::read_link(ziel).is_ok_and(|w| w == wohin) && genau_da(ziel) => {}
                r => {
                    erneut = true;
                    r?;
                }
            }
            if k.melder.fremd(ziel.parent().unwrap_or(ziel), fs::symlink_metadata(ziel)?.dev()) {
                let _ = fs::remove_file(ziel);
                return Err(nicht_da());
            }
            Ok(())
        });
        angelegt.map_err(|e| match e.raw_os_error() {
            Some(libc::EPERM | libc::EOPNOTSUPP | libc::ENOSYS) => {
                satz(t!("Dieses Laufwerk kann keine Verknüpfungen speichern"))
            }
            _ => anlegen_fehler(e),
        })?;
        self.melder.stand.dateien += 1;
        let r = self.melder.bytes(daten.len() * self.melder.steuerung.faktor());
        if let Err(e) = r {
            let _ = fs::remove_file(ziel);
            return Err(e);
        }
        self.fertig(quelle, ziel, None);
        Ok(blatt(quelle, Merkmal::von(daten)))
    }

    fn ordner(&mut self, quelle: &Path, ziel: &Path, daten: &fs::Metadata) -> Result<Knoten, Fehlschlag> {
        if self.eigen == Some((daten.dev(), daten.ino())) {
            return Err(Fehlschlag::Dieser(satz(t!("ein Ordner kann nicht in sich selbst landen"))));
        }
        // Erst nachsehen, ob er sich lesen lässt: sonst entstünde ein leerer Ordner, der wie eine Kopie aussieht
        // Gleich ganz: Fällt das Laufwerk später weg, endete die Liste sonst mittendrin
        let mut unvollstaendig = None;
        let liste = self.wiederholt(quelle, None, |k| {
            stoerung("lesen", quelle, 0)?;
            let mut namen = Vec::new();
            unvollstaendig = None;
            for e in fs::read_dir(quelle)? {
                match e {
                    Ok(e) => namen.push(e.file_name()),
                    Err(e) if nochmal(k.melder, &e, Some(quelle), None)? => return Err(io::Error::from_raw_os_error(libc::ESTALE)),
                    Err(e) => {
                        unvollstaendig = Some(e);
                        break;
                    }
                }
            }
            Ok(namen)
        });
        let liste = liste.map_err(nur_dieser)?;
        // Bis alles da ist, gehört er nur dem Benutzer; die Rechte der Quelle kommen am Schluss
        let mut erneut = false;
        let angelegt = self.wiederholt(quelle, Some(ziel), |k| match ordner_anlegen(k.melder, ziel) {
            Err(e) if e.raw_os_error() == Some(libc::EEXIST) && erneut && ziel.is_dir() && genau_da(ziel) => Ok(()),
            r => {
                erneut = true;
                r
            }
        });
        angelegt.map_err(|e| self.einordnen(anlegen_fehler(e), ziel))?;
        self.fertig(quelle, ziel, Some(false));
        if !self.angelegt {
            self.angelegt = true;
            self.eigen = nummer(ziel);
        }
        let mut kinder = Vec::new();
        let mut uebersprungen = Vec::new();
        for name in liste {
            let pfad = quelle.join(&name);
            match self.eintrag(&pfad, &ziel.join(&name)) {
                Ok(k) => {
                    if self.wie.merken {
                        kinder.push(k);
                    }
                }
                Err(Fehlschlag::Dieser(f)) => {
                    self.fehler.push(tf!("„{}“: {}", kurz(&pfad, self.oben), fehlertext(&f)));
                    if lohnt_noch_einmal(&f) {
                        self.gescheitert.push(pfad);
                    }
                    uebersprungen.push(name);
                }
                Err(alles) => return Err(alles),
            }
        }
        if let Some(f) = unvollstaendig {
            self.fehler.push(tf!("„{}“ ließ sich nicht ganz lesen: {}", kurz(quelle, self.oben), fehlertext(&f)));
        }
        // Der Inhalt ist da: Scheitern nur noch Zeit oder Rechte, bleibt die Kopie und das steht dabei
        if let Err(e) = self.wiederholt(quelle, Some(ziel), |_| ordner_abschluss(quelle, ziel, daten)) {
            match self.einordnen(e, ziel) {
                Fehlschlag::Dieser(e) => self.fehler.push(tf!(
                    "„{}“ ist kopiert, Änderungszeit oder Rechte des Ordners ließen sich aber nicht übernehmen: {}",
                    kurz(quelle, self.oben),
                    fehlertext(&e)
                )),
                alles => return Err(alles),
            }
        }
        if let Some(w) = &mut self.melder.wacht {
            w.ordner_fertig(ziel);
        }
        kinder.shrink_to_fit();
        Ok(Knoten::Ordner { name: quelle.file_name().unwrap_or_default().to_os_string(), kinder, uebersprungen })
    }

    /// Hier liegt jetzt etwas Fertiges, das ein Ausfall noch mitnehmen könnte
    fn fertig(&mut self, quelle: &Path, ziel: &Path, ordner: Option<bool>) {
        if let Some(w) = &mut self.melder.wacht {
            w.merken(quelle, ziel, ordner);
        }
    }

    fn datei(&mut self, quelle: &Path, ziel: &Path) -> io::Result<Knoten> {
        let anfang = self.melder.stand.bytes;
        self.halb = None;
        let mut erneut = false;
        let r = self.wiederholt(quelle, Some(ziel), |k| {
            k.melder.stand.bytes = anfang;
            k.datei_versuch(quelle, ziel, std::mem::replace(&mut erneut, true))
        });
        match r {
            Ok(knoten) => {
                self.melder.stand.dateien += 1;
                self.fertig(quelle, ziel, None);
                self.sammeln(knoten.bytes())?;
                Ok(knoten)
            }
            Err(e) => {
                // Was am Ziel angefangen ist, ist unseres
                if self.halb.is_some() && !self.melder.wacht.as_ref().is_some_and(|w| w.rest_liegt) {
                    let _ = fs::remove_file(ziel);
                }
                Err(e)
            }
        }
    }

    /// `erneut`: Ein Versuch davor scheiterte, weil ein Laufwerk weg war
    fn datei_versuch(&mut self, quelle: &Path, ziel: &Path, erneut: bool) -> io::Result<Knoten> {
        stoerung("oeffnen", quelle, 0)?;
        let mut ein = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(quelle)?;
        // Vor dem ersten Byte: Wird die Datei beim Kopieren geändert, passt das Merkmal danach nicht mehr
        let daten = ein.metadata()?;
        let merkmal = Merkmal::von(&daten);
        let knoten = blatt(quelle, merkmal);
        self.melder.stand.aktuell = quelle.to_path_buf();
        if merkmal.namen > 1 && self.halb.is_none() {
            if let Some((erste, m)) = self.mehrfach.get(&(merkmal.dev, merkmal.ino)) {
                if *m == merkmal && fs::hard_link(erste, ziel).is_ok() {
                    self.melder.bytes(0)?;
                    return Ok(knoten);
                }
            }
        }
        let (mut aus, ab) = match self.fortsetzen(&mut ein, ziel, &merkmal)? {
            Some(weiter) => weiter,
            None => (self.neu_anlegen(ziel, erneut)?, 0),
        };
        self.halb = Some(Halb { merkmal, stelle: ab, sicher: ab, sicher_seit: Instant::now(), runde: self.melder.ziel_war_weg() });
        self.melder.stand.bytes += ab;
        self.inhalt(quelle, ziel, &mut ein, &mut aus, &daten, ab)?;
        stoerung("schliessen", ziel, 0)?;
        schliessen(aus)?;
        if merkmal.namen > 1 {
            self.mehrfach.insert((merkmal.dev, merkmal.ino), (ziel.to_path_buf(), merkmal));
        }
        Ok(knoten)
    }

    fn neu_anlegen(&mut self, ziel: &Path, erneut: bool) -> io::Result<File> {
        // Der Rest vom vorigen Versuch ist unserer. Hieß „gibt es schon“ dagegen eine andere Datei („a“ neben „A“),
        // bleibt die.
        if erneut && ziel.symlink_metadata().is_ok() && genau_da(ziel) {
            fs::remove_file(ziel)?;
        }
        self.halb = None;
        stoerung("anlegen", ziel, 0)?;
        let aus = OpenOptions::new().write(true).create_new(true).mode(0o600).open(ziel).map_err(anlegen_fehler)?;
        if self.melder.fremd(ziel.parent().unwrap_or(ziel), aus.metadata()?.dev()) {
            let _ = fs::remove_file(ziel);
            return Err(nicht_da());
        }
        Ok(aus)
    }

    /// Die angefangene Datei wieder öffnen, mit der Stelle, ab der es weitergeht; `None`: von vorn
    fn fortsetzen(&mut self, ein: &mut File, ziel: &Path, merkmal: &Merkmal) -> io::Result<Option<(File, u64)>> {
        let Some(h) = self.halb else { return Ok(None) };
        // War nur die Quelle weg, fehlt am Ziel nichts
        let ab = if h.runde == self.melder.ziel_war_weg() { h.stelle } else { h.sicher };
        if ab == 0 || !h.merkmal.noch_so(merkmal, false) {
            return Ok(None);
        }
        let oeffnen = || OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(ziel);
        let mut aus = match oeffnen() {
            // Die Rechte der Quelle gelten schon
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                fs::set_permissions(ziel, fs::Permissions::from_mode(0o600))?;
                oeffnen()?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            r => r?,
        };
        let dort = aus.metadata()?;
        if self.melder.fremd(ziel.parent().unwrap_or(ziel), dort.dev()) {
            return Err(nicht_da());
        }
        if !dort.is_file() || dort.len() < ab {
            return Ok(None);
        }
        // SAFETY: gültige Nummer
        unsafe { libc::posix_fadvise(aus.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
        for (von, bis) in [(0, ab.min(PROBE / 8)), (ab.saturating_sub(PROBE), ab)] {
            let (mut a, mut b) = (vec![0u8; (bis - von) as usize], vec![0u8; (bis - von) as usize]);
            ein.seek(SeekFrom::Start(von))?;
            aus.seek(SeekFrom::Start(von))?;
            if lesen_voll(ein, &mut a)? != a.len() || lesen_voll(&mut aus, &mut b)? != b.len() || a != b {
                return Ok(None);
            }
        }
        aus.set_len(ab)?;
        Ok(Some((aus, ab)))
    }

    /// Auf Stick oder Karte: Viele kleine Dateien sammeln sich im Arbeitsspeicher; alle paar Dutzend MB geht alles
    /// zusammen hinaus, denn jede einzeln wäre dort sehr langsam. Den Rest holt der Schluss des Auftrags.
    fn sammeln(&mut self, bytes: u64) -> io::Result<()> {
        if !self.wie.stetig || self.wie.einzeln_fest || self.melder.steuerung.pruefen() {
            return Ok(());
        }
        self.unterwegs += bytes.min(UNTERWEGS) + 4096;
        if self.unterwegs <= UNTERWEGS {
            return Ok(());
        }
        self.unterwegs = 0;
        loop {
            let Some(w) = &mut self.melder.wacht else { return Ok(()) };
            match w.festschreiben() {
                Ok(()) => return Ok(()),
                Err((e, wo)) => {
                    if !nochmal(self.melder, &e, None, Some(&wo))? {
                        return Err(e);
                    }
                }
            }
        }
    }

    /// Eine Datei: erst als Reflink (btrfs, XFS: sofort fertig, teilt die Blöcke), sonst mit copy_file_range in
    /// Stücken, sonst lesen und schreiben. Löcher bleiben Löcher. `ab`: Bis dahin ist sie schon da.
    fn inhalt(&mut self, quelle: &Path, ziel: &Path, ein: &mut File, aus: &mut File, daten: &fs::Metadata, ab: u64) -> io::Result<()> {
        let laenge = daten.len();
        #[cfg(test)]
        let laenge_klon = if OHNE_REFLINK.with(|o| o.get()) { 0 } else { laenge };
        #[cfg(not(test))]
        let laenge_klon = laenge;
        // SAFETY: beide Dateien sind offen; FICLONE liest nur die Nummern
        let geklont = laenge_klon > 0 && ab == 0 && unsafe { libc::ioctl(aus.as_raw_fd(), libc::FICLONE, ein.as_raw_fd()) } == 0;
        if geklont {
            // Ein Reflink teilt die Blöcke des Originals: da gibt es nichts nachzuprüfen
            self.melder.bytes(laenge * self.melder.steuerung.faktor())?;
        } else if daten.blocks() * 512 < laenge && self.mit_loechern(ein, aus, laenge, ab)? {
        } else {
            ein.seek(SeekFrom::Start(ab))?;
            aus.seek(SeekFrom::Start(ab))?;
            let kopiert = ab + self.stuecke(ein, aus, None, ab)?;
            // Hier käme sonst eine halbe Datei als ganze an (und beim Verschieben ginge das Original)
            if kopiert < laenge && ein.metadata()?.len() >= laenge {
                return Err(halb_gelesen());
            }
        }
        // Schlagworte, Rechte und andere Attribute gehen mit (copy_file_range und Reflink nehmen nur den Inhalt)
        crate::schlagworte::alles_uebertragen(ein, aus, daten.permissions().mode())?;
        wenn_moeglich(daten.modified().and_then(|t| aus.set_modified(t)))?;
        if self.melder.steuerung.pruefen() && !geklont {
            nachpruefen(quelle, ziel, aus, self.melder)?;
        } else if self.wie.einzeln_fest {
            stoerung("festschreiben", ziel, laenge)?;
            aus.sync_all()?;
        }
        Ok(())
    }

    /// Kopiert ab der aktuellen Stelle beider Dateien, höchstens `hoechstens` Bytes (sonst bis zum Ende). `ab`: diese
    /// Stelle.
    fn stuecke(&mut self, ein: &mut File, aus: &mut File, hoechstens: Option<u64>, ab: u64) -> io::Result<u64> {
        let mut kernel = true;
        let mut kopiert = 0u64;
        let mut puffer = Vec::new();
        let (quelle, sichern) = (self.melder.stand.aktuell.clone(), self.sichern);
        let mut draussen = 0u64;
        loop {
            let stueck = hoechstens.map_or(STUECK, |h| STUECK.min(h - kopiert));
            if stueck == 0 {
                return Ok(kopiert);
            }
            stoerung("stueck", &quelle, ab + kopiert)?;
            let n = if kernel {
                // SAFETY: gültige Nummern, Versatz null = aktuelle Position, die der Kern weiterschiebt
                let n = unsafe {
                    libc::copy_file_range(
                        ein.as_raw_fd(),
                        std::ptr::null_mut(),
                        aus.as_raw_fd(),
                        std::ptr::null_mut(),
                        stueck as usize,
                        0,
                    )
                };
                if n < 0 {
                    let e = io::Error::last_os_error();
                    match e.raw_os_error() {
                        Some(libc::EINTR) => continue,
                        Some(libc::EXDEV | libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL | libc::EPERM) if kopiert == 0 => {
                            kernel = false;
                            continue;
                        }
                        _ => return Err(e),
                    }
                }
                if n == 0 && kopiert == 0 {
                    // Manche Dateisysteme sagen hier „fertig“, obwohl etwas da ist: gewöhnlich lesen
                    kernel = false;
                    continue;
                }
                n as usize
            } else {
                puffer.resize(1 << 20, 0);
                let n = ein.read(&mut puffer[..stueck.min(1 << 20) as usize])?;
                aus.write_all(&puffer[..n])?;
                n
            };
            if n == 0 {
                return Ok(kopiert);
            }
            kopiert += n as u64;
            if let Some(h) = &mut self.halb {
                h.stelle = ab + kopiert;
                let neu = h.stelle - h.sicher;
                if sichern && (neu >= SICHERN || neu >= SICHERN / 8 && h.sicher_seit.elapsed() >= SICHERN_SPAETESTENS) {
                    aus.sync_data()?;
                    h.sicher = h.stelle;
                    h.sicher_seit = Instant::now();
                }
            }
            if self.wie.stetig && kopiert - draussen >= STUECK {
                // Das neue Stück auf den Weg bringen und warten, bis alles vor den letzten UNTERWEGS da ist
                hinaus(aus, ab + draussen, kopiert - draussen, false)?;
                draussen = kopiert;
                if let Some(alt) = kopiert.checked_sub(UNTERWEGS) {
                    let von = alt.saturating_sub(2 * STUECK);
                    hinaus(aus, ab + von, alt - von, true)?;
                }
            }
            self.melder.bytes(n as u64)?;
        }
    }

    /// Kopiert nur, wo etwas steht (Abbilder virtueller Maschinen); `false`, wenn das Dateisystem keine Löcher nennt
    fn mit_loechern(&mut self, ein: &mut File, aus: &mut File, laenge: u64, ab: u64) -> io::Result<bool> {
        let suchen = |f: &File, ab: u64, was: libc::c_int| -> io::Result<Option<u64>> {
            // SAFETY: gültige Nummer
            let r = unsafe { libc::lseek(f.as_raw_fd(), ab as libc::off_t, was) };
            if r >= 0 {
                return Ok(Some(r as u64));
            }
            match io::Error::last_os_error() {
                e if e.raw_os_error() == Some(libc::ENXIO) => Ok(None),
                e => Err(e),
            }
        };
        let mut stelle = ab;
        while stelle < laenge {
            let da = match suchen(ein, stelle, libc::SEEK_DATA) {
                Ok(d) => d.unwrap_or(laenge).min(laenge),
                Err(_) if stelle == ab => {
                    return Ok(false);
                }
                Err(e) => return Err(e),
            };
            self.melder.bytes(da - stelle)?;
            if da == laenge {
                break;
            }
            let ende = suchen(ein, da, libc::SEEK_HOLE)?.unwrap_or(laenge).min(laenge);
            ein.seek(SeekFrom::Start(da))?;
            aus.seek(SeekFrom::Start(da))?;
            if self.stuecke(ein, aus, Some(ende - da), da)? < ende - da {
                // Mitten im Kopieren gekürzt
                return Err(halb_gelesen());
            }
            stelle = ende;
        }
        aus.set_len(laenge)?;
        Ok(true)
    }
}

/// Zeit, Schlagworte und Rechte eines fertig kopierten Ordners
fn ordner_abschluss(quelle: &Path, ziel: &Path, daten: &fs::Metadata) -> io::Result<()> {
    // Offen, bevor die Rechte der Quelle gelten: Die verbieten vielleicht das Lesen
    let z = File::open(ziel)?;
    let zeit = wenn_moeglich(daten.modified().and_then(|t| z.set_modified(t)));
    #[cfg(test)]
    let zeit = match ABSCHLUSS_SCHEITERT.with(|f| f.take()) {
        0 => zeit,
        nr => Err(io::Error::from_raw_os_error(nr)),
    };
    let rechte = match File::open(quelle) {
        Ok(q) => crate::schlagworte::alles_uebertragen(&q, &z, daten.permissions().mode()),
        Err(_) => z.set_permissions(daten.permissions()),
    };
    zeit.and(wenn_moeglich(rechte))
}

fn blatt(quelle: &Path, merkmal: Merkmal) -> Knoten {
    Knoten::Blatt { name: quelle.file_name().unwrap_or_default().to_os_string(), merkmal, eben: merkmal.eben_geschrieben() }
}

/// Schreibt einen Teil der Datei aus dem Zwischenspeicher auf den Datenträger; `warten`: bis er dort ist
fn hinaus(f: &File, ab: u64, laenge: u64, warten: bool) -> io::Result<()> {
    if laenge == 0 {
        return Ok(());
    }
    let wie = if warten {
        libc::SYNC_FILE_RANGE_WAIT_BEFORE | libc::SYNC_FILE_RANGE_WRITE | libc::SYNC_FILE_RANGE_WAIT_AFTER
    } else {
        libc::SYNC_FILE_RANGE_WRITE
    };
    #[cfg(test)]
    HINAUS.with_borrow_mut(|h| h.push((ab, laenge, warten)));
    // SAFETY: gültige Nummer
    if unsafe { libc::sync_file_range(f.as_raw_fd(), ab as libc::off64_t, laenge as libc::off64_t, wie) } == 0 {
        return Ok(());
    }
    match io::Error::last_os_error() {
        // Kann das Dateisystem nicht: Am Ende kommt ohnehin alles hinaus
        e if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::ESPIPE | libc::EOPNOTSUPP | libc::EINTR)) => Ok(()),
        e => Err(e),
    }
}

/// Schließt die Kopie und sieht nach, ob das geklappt hat: Im Netz kommt ein Schreibfehler oft erst hier
fn schliessen(f: File) -> io::Result<()> {
    // SAFETY: die Nummer gehört nach into_raw_fd niemandem sonst
    if unsafe { libc::close(f.into_raw_fd()) } == 0 {
        return Ok(());
    }
    match io::Error::last_os_error() {
        e if e.kind() == io::ErrorKind::Interrupted => Ok(()),
        e => Err(e),
    }
}

/// Schreibt die Kopie fest auf den Datenträger, wirft sie aus dem Zwischenspeicher (sonst käme beim Lesen nur zurück,
/// was eben geschrieben wurde) und vergleicht sie Byte für Byte mit dem Original. Weicht etwas ab, ist das ein Fehler:
/// Die Kopie geht weg, beim Verschieben bleibt das Original.
pub(crate) fn nachpruefen(quelle: &Path, ziel: &Path, aus: &File, melder: &mut Melder) -> io::Result<()> {
    aus.sync_all()?;
    // SAFETY: gültige Nummer; DONTNEED gibt nur saubere Seiten des Zwischenspeichers frei
    unsafe { libc::posix_fadvise(aus.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    let mut a = File::open(quelle)?;
    let mut b = File::open(ziel)?;
    let (mut pa, mut pb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let n = lesen_voll(&mut a, &mut pa)?;
        let m = lesen_voll(&mut b, &mut pb)?;
        if n != m || pa[..n] != pb[..m] {
            let name = quelle.file_name().unwrap_or_default().to_string_lossy();
            return Err(io::Error::new(io::ErrorKind::InvalidData, tf!(
                "Die Kopie von „{name}“ stimmt nicht mit dem Original überein (beim Nachprüfen zurückgelesen).", name
            )));
        }
        if n == 0 {
            return Ok(());
        }
        melder.bytes(n as u64)?;
    }
}

/// Füllt den Puffer so weit es geht (read liefert auch mitten in der Datei weniger)
fn lesen_voll(f: &mut File, puffer: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < puffer.len() {
        match f.read(&mut puffer[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Schreibt alles auf dem Laufwerk von `ordner` fest. Vor dem Kopieren öffnen: `syncfs` meldet Schreibfehler, die seit
/// dem Öffnen auftraten.
#[derive(Debug)]
pub(crate) struct Festschreiber(File);

impl Festschreiber {
    pub(crate) fn oeffnen(ordner: &Path) -> io::Result<Festschreiber> {
        File::open(ordner).map(Festschreiber)
    }

    pub(crate) fn festschreiben(&self) -> io::Result<()> {
        #[cfg(test)]
        if FESTSCHREIBEN_SCHEITERT.with(|f| f.get()) {
            return Err(io::Error::from_raw_os_error(libc::EIO));
        }
        // SAFETY: gültige Nummer
        match unsafe { libc::syncfs(self.0.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static FESTSCHREIBEN_SCHEITERT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static OHNE_REFLINK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Was [`hinaus`] tat: Anfang, Länge, gewartet
    pub(crate) static HINAUS: std::cell::RefCell<Vec<(u64, u64, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Mit dieser Fehlernummer scheitert der nächste [`ordner_abschluss`]
    static ABSCHLUSS_SCHEITERT: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// Was nach dem Löschen der Quelle zu sagen ist
#[derive(Debug, Default)]
pub(crate) struct Entfernt {
    /// Alles weg: ganz verschoben
    pub ganz: bool,
    /// Sonst: was davon verschoben ist, in möglichst großen Teilen (alter Ort, neuer Ort)
    pub teile: Vec<(PathBuf, PathBuf)>,
    /// Je Eintrag, der am alten Ort blieb, ein Satz
    pub fehler: Vec<String>,
}

/// Löscht aus der Quelle, was wirklich kopiert wurde und noch genauso daliegt; Ordner nur, wenn sie leer sind.
/// `genau`: siehe [`genaues_dateisystem`].
pub(crate) fn quelle_entfernen(quelle: &Path, ziel: &Path, knoten: &Knoten, genau: bool, melder: &mut Melder) -> Entfernt {
    let oben = quelle.parent().unwrap_or(Path::new("/"));
    let mut aus = Entfernt::default();
    aus.ganz = weg(quelle, ziel, knoten, genau, oben, None, &mut aus, melder);
    aus
}

/// Gibt einem eigenen Ordner Schreibrecht, wenn sich sonst nichts darin löschen lässt; bleibt er stehen, bekommt er
/// seine Rechte zurück
struct Schreibrecht<'a> {
    ordner: &'a Path,
    vorher: Option<fs::Permissions>,
}

impl Schreibrecht<'_> {
    fn versuchen(&mut self, tun: impl Fn() -> io::Result<()>) -> io::Result<()> {
        match tun() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && self.vorher.is_none() => {
                let rechte = fs::symlink_metadata(self.ordner)?.permissions();
                if fs::set_permissions(self.ordner, fs::Permissions::from_mode(rechte.mode() | 0o700)).is_err() {
                    return Err(e);
                }
                self.vorher = Some(rechte);
                tun()
            }
            r => r,
        }
    }
}

/// War das Ziel zwischendurch weg: Warum die Quelle bleiben muss, wenn ihre Kopie dort fehlt oder nicht ganz ist
fn nicht_angekommen(q: &Path, z: &Path, merkmal: &Merkmal, melder: &mut Melder) -> Option<String> {
    let w = melder.wacht.as_ref().filter(|w| w.ziel_war_weg > 0)?;
    if let Some((_, _, grund)) = w.verloren.iter().find(|(v, _, _)| v == q) {
        return Some(grund.clone());
    }
    loop {
        match fs::symlink_metadata(z) {
            Ok(d) if d.is_symlink() || d.len() == merkmal.groesse => return None,
            Ok(_) => return Some(t!("am Ziel ist es nicht ganz angekommen").into()),
            Err(e) if nochmal(melder, &e, None, Some(z)).unwrap_or(false) => {}
            Err(_) => return Some(t!("am Ziel ist es nicht angekommen").into()),
        }
    }
}

/// Nach einem neuen Einhängen kann das Laufwerk der Quelle eine andere Nummer haben
fn wieder_eingehaengt(jetzt: Merkmal, vorher: &Merkmal, melder: &Melder) -> Merkmal {
    let war_weg = melder.wacht.as_ref().is_some_and(|w| w.quelle_war_weg);
    Merkmal { dev: if war_weg { vorher.dev } else { jetzt.dev }, ..jetzt }
}

/// Entfernt einen Knoten; `true`, wenn er ganz weg ist. `darueber`: der Ordner, in dem er liegt, wenn der zur Kopie
/// gehört.
#[allow(clippy::too_many_arguments)]
fn weg(
    q: &Path,
    z: &Path,
    knoten: &Knoten,
    genau: bool,
    oben: &Path,
    mut darueber: Option<&mut Schreibrecht>,
    aus: &mut Entfernt,
    melder: &mut Melder,
) -> bool {
    let loeschen = |r: Option<&mut Schreibrecht>, tun: &dyn Fn() -> io::Result<()>| match r {
        Some(r) => r.versuchen(tun),
        None => tun(),
    };
    let ergebnis = match knoten {
        Knoten::Blatt { merkmal, eben, .. } => loop {
            if let Some(grund) = nicht_angekommen(q, z, merkmal, melder) {
                aus.fehler.push(tf!("„{}“ bleibt am alten Ort: {grund}", kurz(q, oben), grund));
                return false;
            }
            // Erst der Inhalt, dann das Merkmal, dann gleich löschen: So bleibt dazwischen kaum Zeit
            let gleich = !eben || derselbe_inhalt(q, z);
            let r = match stoerung("loeschen", q, 0).and_then(|()| fs::symlink_metadata(q)) {
                Err(e) => Err(e),
                Ok(d) if !gleich || !merkmal.noch_so(&wieder_eingehaengt(Merkmal::von(&d), merkmal, melder), genau) => {
                    aus.fehler.push(tf!(
                        "„{}“ wurde währenddessen geändert und bleibt am alten Ort (am Ziel liegt der Stand davor).",
                        kurz(q, oben)
                    ));
                    return false;
                }
                Ok(_) => loeschen(darueber.as_deref_mut(), &|| fs::remove_file(q)),
            };
            match r {
                Err(e) if nochmal(melder, &e, Some(q), Some(z)).unwrap_or(false) => {}
                // Hat schon jemand anders gelöscht
                Err(e) if e.kind() == io::ErrorKind::NotFound => return true,
                r => break r,
            }
        },
        Knoten::Ordner { kinder, uebersprungen, .. } => {
            let mut recht = Schreibrecht { ordner: q, vorher: None };
            let mut verschoben = Vec::new();
            let mut geblieben: Vec<&OsString> = uebersprungen.iter().collect();
            for k in kinder {
                let (kq, kz) = (q.join(k.name()), z.join(k.name()));
                if weg(&kq, &kz, k, genau, oben, Some(&mut recht), aus, melder) {
                    verschoben.push((kq, kz));
                } else {
                    geblieben.push(k.name());
                }
            }
            let r = if geblieben.is_empty() { loeschen(darueber.as_deref_mut(), &|| fs::remove_dir(q)) } else { Err(io::ErrorKind::DirectoryNotEmpty.into()) };
            match r {
                Ok(()) => return true,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return true,
                Err(e) => {
                    aus.teile.append(&mut verschoben);
                    if let Some(vorher) = recht.vorher {
                        let _ = fs::set_permissions(q, vorher);
                    }
                    if e.kind() != io::ErrorKind::DirectoryNotEmpty {
                        Err(e)
                    } else {
                        for name in fs::read_dir(q).into_iter().flatten().flatten().map(|e| e.file_name()) {
                            if !geblieben.contains(&&name) {
                                aus.fehler.push(tf!(
                                    "„{}“ kam währenddessen dazu und bleibt am alten Ort.",
                                    kurz(&q.join(&name), oben)
                                ));
                            }
                        }
                        return false;
                    }
                }
            }
        }
    };
    match ergebnis {
        Ok(()) => true,
        Err(e) => {
            aus.fehler.push(tf!(
                "„{}“ ist kopiert, ließ sich am alten Ort aber nicht löschen: {}",
                kurz(q, oben),
                fehlertext(&e)
            ));
            false
        }
    }
}

fn derselbe_inhalt(a: &Path, b: &Path) -> bool {
    match (fs::read_link(a), fs::read_link(b)) {
        (Ok(a), Ok(b)) => a == b,
        (Err(_), Err(_)) => gleicher_inhalt(a, b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateiop::{Stand, Steuerung};

    #[test]
    fn eben_geschrieben_entscheidet_der_inhalt() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z) = (tmp.path().join("q"), tmp.path().join("z"));
        // Volle Sekunden wie auf FAT: Zwei Änderungen kurz nacheinander tragen dort dieselbe Zeit
        let zeit = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let schreiben = |text: &str| {
            fs::write(&q, text).unwrap();
            let zeit = UNIX_EPOCH + Duration::from_secs(zeit);
            File::options().write(true).open(&q).unwrap().set_modified(zeit).unwrap();
        };
        schreiben("alt");
        let (steuerung, mut nichts) = (Steuerung::default(), |_: &Stand| {});
        let mut melder = Melder::neu(&steuerung, &Default::default(), &mut nichts);
        let kopie = kopieren(&q, &z, Wie { merken: true, ..Default::default() }, &mut melder).unwrap();
        schreiben("neu");
        let e = quelle_entfernen(&q, &z, &kopie.knoten, false, &mut melder);
        assert!(!e.ganz && e.fehler.len() == 1, "{:?}", e.fehler);
        assert_eq!(fs::read_to_string(&q).unwrap(), "neu");
        schreiben("alt");
        assert!(quelle_entfernen(&q, &z, &kopie.knoten, false, &mut melder).ganz);
        assert!(!q.exists() && z.exists());
    }

    #[test]
    fn ordner_ohne_zeit_oder_rechte_ist_trotzdem_kopiert() {
        let tmp = tempfile::tempdir().unwrap();
        let q = tmp.path().join("q");
        fs::create_dir_all(q.join("tief")).unwrap();
        fs::write(q.join("tief/a"), "a").unwrap();
        fs::set_permissions(q.join("tief"), fs::Permissions::from_mode(0o750)).unwrap();
        let kopiere = |z: &Path, nr: i32| {
            let (steuerung, mut nichts) = (Steuerung::default(), |_: &Stand| {});
            let mut melder = Melder::neu(&steuerung, &Default::default(), &mut nichts);
            ABSCHLUSS_SCHEITERT.with(|f| f.set(nr));
            kopieren(&q, z, Wie { merken: true, ..Default::default() }, &mut melder)
        };
        // Der innerste Ordner wird zuerst fertig
        let z = tmp.path().join("z");
        let kopie = kopiere(&z, libc::EACCES).unwrap();
        assert!(kopie.fehler.len() == 1 && kopie.fehler[0].starts_with("„q/tief“ ist kopiert, "), "{:?}", kopie.fehler);
        assert_eq!(fs::read_to_string(z.join("tief/a")).unwrap(), "a");
        assert_eq!(fs::metadata(z.join("tief")).unwrap().permissions().mode() & 0o777, 0o750, "die Rechte gingen ja");
        assert_eq!(kopie.knoten.anzahl(), 3);
        // Volles Ziel: gar nichts bleibt liegen
        let voll = tmp.path().join("voll");
        assert_eq!(kopiere(&voll, libc::ENOSPC).unwrap_err().raw_os_error(), Some(libc::ENOSPC));
        assert!(!voll.exists());
    }
}
