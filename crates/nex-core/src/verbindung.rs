//! Fällt beim Kopieren ein Netzlaufwerk, das WLAN oder ein Stick weg, hält der Auftrag an und macht weiter, sobald das
//! Laufwerk zurück ist, statt für jede Datei einen Fehler zu sammeln.
//!
//! Was „weg“ heißt, sagt nicht allein die Fehlernummer: Sie macht nur misstrauisch, entscheiden tut ein Blick auf das
//! Laufwerk selbst (noch eingehängt, Gerät noch da, antwortet es). „Kein Platz“ und „keine Berechtigung“ sind nie ein
//! Ausfall, es sei denn, der Einhängepunkt ist verschwunden: Dann stammt die Antwort vom leeren Ordner darunter.
//!
//! In diesen Ordner darf nie etwas geraten. Deshalb merkt sich ein Auftrag gleich, wenn er gegeben wird, was wo
//! eingehängt ist, und jede angelegte Datei muss auf dem richtigen Laufwerk liegen, bevor das erste Byte hineingeht
//! ([`Wacht::fremd`]).

use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::dateiop::{Melder, Phase};
use crate::eigenschaften::AUF_DER_PLATTE;
use crate::kopieren::Festschreiber;

/// Fürs Warten in der Anzeige: welches Laufwerk fehlt und wie oft schon nachgesehen wurde
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Weg {
    pub laufwerk: String,
    pub versuche: u32,
}

/// So oft wird von selbst nachgesehen
const ABSTAND: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 3000 });
/// So lange darf das Laufwerk für die Antwort brauchen
const FRIST: Duration = Duration::from_secs(5);
/// Meldet das Laufwerk Verbindungsfehler, obwohl es antwortet: so oft wird es an derselben Stelle noch einmal versucht
const GLEICH_NOCHMAL: u32 = 5;
/// Im Netz gilt eine Kopie erst nach dieser Zeit als sicher angekommen: Ein Server, dem der Strom wegbleibt, verliert,
/// was er noch nicht auf seine Platte gebracht hat
const RUHE: Duration = Duration::from_secs(30);

/// Was eine Fehlernummer über das Laufwerk sagt
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdacht {
    /// Sagt nichts über die Verbindung (voll, abgebrochen, eigener Satz)
    Keiner,
    /// Kommt auch vor, wenn der Einhängepunkt verschwunden ist (nicht gefunden, keine Berechtigung …)
    Einhaengung,
    /// Kaputte Stelle oder Laufwerk weg: nachsehen
    Laufwerk,
    /// Verbindung verloren
    Verbindung,
}

fn verdacht(e: &io::Error) -> Verdacht {
    use io::ErrorKind::{Interrupted, NotFound, QuotaExceeded, StorageFull};
    if matches!(e.kind(), Interrupted | StorageFull | QuotaExceeded) {
        return Verdacht::Keiner;
    }
    match e.raw_os_error() {
        Some(
            libc::ENOTCONN | libc::ESTALE | libc::ETIMEDOUT | libc::EHOSTDOWN | libc::EHOSTUNREACH | libc::ENETDOWN
            | libc::ENETUNREACH | libc::ENETRESET | libc::ECONNABORTED | libc::ECONNRESET | libc::ECONNREFUSED
            | libc::ESHUTDOWN | libc::ENODEV | libc::ENXIO | libc::ENOMEDIUM | libc::ENOLINK | libc::ECOMM
            | libc::EREMOTEIO | libc::ENOKEY | libc::EPIPE,
        ) => Verdacht::Verbindung,
        // ext4 und FAT werden nach einem Gerätefehler schreibgeschützt
        Some(libc::EIO | libc::EROFS) => Verdacht::Laufwerk,
        Some(_) => Verdacht::Einhaengung,
        None if e.kind() == NotFound => Verdacht::Einhaengung,
        None => Verdacht::Keiner,
    }
}

/// Der Fehler für „hier liegt nicht das Laufwerk, das hier liegen soll“
pub(crate) fn nicht_da() -> io::Error {
    io::Error::from_raw_os_error(libc::ENODEV)
}

/// Was gerade wo eingehängt ist. Fasst kein Laufwerk an.
pub fn einhaengungen_jetzt() -> String {
    fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()
}

/// Ein Laufwerk, wie es bei Beginn des Auftrags eingehängt war
#[derive(Debug, Clone)]
struct Spur {
    punkt: PathBuf,
    art: String,
    /// Gerät oder Freigabe („/dev/sdb1“, „//nas/daten“)
    quelle: String,
    /// Bei Geräten die Kennung des Dateisystems: Der Stick kann beim nächsten Mal anders heißen
    uuid: Option<String>,
    /// Gerätenummer des Ordners unter dem Einhängepunkt. Liegt etwas dort, ist das Laufwerk weg.
    darunter: Option<u64>,
    /// Eine eingebaute Platte: Lesefehler sind dort kaputte Stellen, keine Ausfälle
    fest: bool,
    /// Ein Stick, eine Karte oder eine äußere Platte: Was dorthin geht, liegt erst einmal nur im Arbeitsspeicher
    stick: bool,
    /// Steht nur in der fstab: Dann zählt der Ort, denn dort heißen Gerät und Dateisystem oft anders
    nur_ort: bool,
    /// Verschlüsselt: Das Gerät selbst bleibt sichtbar, wenn der Stick darunter fehlt
    mit_geraet_darunter: bool,
}

impl Spur {
    fn neu((punkt, art, quelle): (PathBuf, String, String), nur_ort: bool, jetzt: &str) -> Spur {
        let auf_der_platte = AUF_DER_PLATTE.contains(&art.as_str());
        let abziehbar = crate::wechsel::abziehbar(&punkt);
        let nummer = |p: &Path| fs::metadata(p).ok().map(|d| d.dev());
        let kann_fehlen = punkt.parent().is_some();
        let mut spur = Spur {
            uuid: uuid(&quelle),
            darunter: None,
            fest: (auf_der_platte || art == "tmpfs") && !abziehbar,
            stick: auf_der_platte && abziehbar,
            nur_ort,
            mit_geraet_darunter: geraete_darunter(&quelle) == Some(true),
            punkt,
            art,
            quelle,
        };
        if kann_fehlen {
            let darunter = spur.punkt.parent().and_then(nummer);
            // Dieselbe Nummer, obwohl eingehängt: ein zweiter Weg auf dasselbe Laufwerk, da sagt die Nummer nichts
            if !spur.eingehaengt(jetzt) || nummer(&spur.punkt) != darunter {
                spur.darunter = darunter;
            }
        }
        spur
    }

    /// Ist genau dieses Laufwerk noch dort eingehängt? Nur nach dem Text, fasst es nicht an.
    fn eingehaengt(&self, jetzt: &str) -> bool {
        match crate::laufwerk::einhaengung(jetzt, &self.punkt) {
            Some((punkt, _, _)) if self.nur_ort => punkt == self.punkt,
            Some((punkt, art, quelle)) if punkt == self.punkt && art == self.art => {
                if self.uuid.is_some() { uuid(&quelle) == self.uuid } else { quelle == self.quelle }
            }
            _ => false,
        }
    }

    /// Gibt es das Gerät noch? Ein abgezogener Stick bleibt eine Weile eingehängt und antwortet aus dem Speicher.
    fn geraet_da(&self, jetzt: &str) -> bool {
        if !self.quelle.starts_with("/dev/") || self.quelle == "/dev/fuse" {
            return true;
        }
        let quelle = crate::laufwerk::einhaengung(jetzt, &self.punkt).map_or_else(|| self.quelle.clone(), |(_, _, q)| q);
        Path::new(&quelle).exists() && (!self.mit_geraet_darunter || geraete_darunter(&quelle) == Some(true))
    }

    /// Für die Anzeige: bei kio-fuse der Server, sonst der Name des Einhängepunkts
    fn name(&self, pfad: &Path) -> String {
        if let Some((server, _)) = server_von(&self.punkt, &self.art, pfad) {
            return server;
        }
        self.punkt.file_name().unwrap_or(self.punkt.as_os_str()).to_string_lossy().into_owned()
    }
}

fn uuid(quelle: &str) -> Option<String> {
    if !quelle.starts_with("/dev/") {
        return None;
    }
    let geraet = fs::canonicalize(quelle).ok()?;
    let mut liste = fs::read_dir("/dev/disk/by-uuid").ok()?.flatten();
    liste.find(|e| fs::canonicalize(e.path()).is_ok_and(|g| g == geraet)).map(|e| e.file_name().to_string_lossy().into_owned())
}

/// Bei einem zusammengesetzten Gerät (LUKS): sind die Geräte darunter alle noch da? `None`, wenn es keines ist
fn geraete_darunter(quelle: &str) -> Option<bool> {
    let geraet = fs::canonicalize(quelle).ok()?;
    let name = geraet.file_name()?.to_str()?.strip_prefix("dm-").map(|n| format!("dm-{n}"))?;
    let liste: Vec<_> = fs::read_dir(Path::new("/sys/class/block").join(name).join("slaves")).ok()?.flatten().collect();
    Some(!liste.is_empty() && liste.iter().all(|e| fs::canonicalize(e.path()).is_ok()))
}

/// Was laut fstab von selbst eingehängt sein soll, es aber nicht ist, und worin `pfad` läge
fn laut_fstab(fstab: &str, pfad: &Path, jetzt: &str) -> Option<(PathBuf, String, String)> {
    let da = crate::eigenschaften::einhaengungen(jetzt);
    fstab
        .lines()
        .filter(|z| !z.trim_start().starts_with('#'))
        .filter_map(|z| {
            let mut t = z.split_whitespace();
            let (quelle, punkt, art) = (t.next()?, t.next()?, t.next()?);
            let punkt = PathBuf::from(punkt.replace("\\040", " "));
            let von_selbst = !t.next().unwrap_or_default().split(',').any(|w| w == "noauto");
            (von_selbst && punkt.parent().is_some() && pfad.starts_with(&punkt) && !da.contains_key(&punkt))
                .then(|| (punkt, art.to_string(), quelle.to_string()))
        })
        .max_by_key(|(p, _, _)| p.as_os_str().len())
}

/// Bei kio-fuse der Server, der hinter `pfad` steht (`…/smb/anna@nas/Fotos` → `nas`, 445). kio-fuse selbst antwortet
/// auch dann aus dem Gedächtnis, wenn der Server aus ist.
fn server_von(punkt: &Path, art: &str, pfad: &Path) -> Option<(String, u16)> {
    if art != "fuse.kio-fuse" {
        return None;
    }
    let mut teile = pfad.strip_prefix(punkt).ok()?.iter().map(|t| t.to_string_lossy());
    let art = crate::netz::Art::aus_schema(&teile.next()?)?;
    let herkunft = teile.next()?.into_owned();
    let ort = herkunft.rsplit('@').next()?.to_string();
    Some(match ort.rsplit_once(':').and_then(|(s, p)| Some((s.to_string(), p.parse().ok()?))) {
        Some(mit_port) => mit_port,
        None => (ort, art.standardport()),
    })
}

fn server_antwortet(server: &str, port: u16) -> bool {
    (server, port)
        .to_socket_addrs()
        .is_ok_and(|mut ziele| ziele.any(|z| TcpStream::connect_timeout(&z, Duration::from_secs(3)).is_ok()))
}

/// Ist das Netzlaufwerk, auf dem `pfad` liegt, eingehängt, und antwortet es? Kann einige Sekunden dauern.
pub fn laufwerk_da(pfad: &Path) -> bool {
    crate::netz::einhaengepunkt(pfad).is_some() && Wacht::neu(std::iter::once(pfad), None).da(pfad)
}

/// Etwas Kopiertes, das bei einem Ausfall noch verloren gehen kann
#[derive(Debug, Clone)]
pub(crate) struct Unbestaetigt {
    pub quelle: PathBuf,
    pub ziel: PathBuf,
    /// Ein Ordner; `Some(true)`: schon fertig, mit Zeit und Rechten
    pub ordner: Option<bool>,
    /// Liegt schon unter dem richtigen Namen; der vorläufige, unter dem es (oder der Ordner darum) entstand
    pub teil: Option<PathBuf>,
    /// Seitdem war das Laufwerk weg: nachsehen, ob es angekommen ist
    pub zweifel: bool,
    seit: Instant,
}

/// Wacht während eines Auftrags über die Laufwerke, von denen und auf die kopiert wird
#[derive(Debug, Default)]
pub(crate) struct Wacht {
    spuren: Vec<Spur>,
    /// Ordner, die über eine Verknüpfung anders heißen, und wo sie wirklich liegen
    orte: Vec<(PathBuf, PathBuf)>,
    /// Zuletzt gefragter Ordner und die Nummer darunter: Das wird für jede Datei gebraucht
    zuletzt: Option<(PathBuf, Option<u64>)>,
    /// Wie oft an derselben Stelle gleich noch einmal versucht wurde
    gleich: Option<(PathBuf, u64, u32)>,
    /// Je Laufwerk ein Blick darauf, der noch hängt
    haengt: Vec<(PathBuf, Receiver<bool>)>,
    /// Die Quelle war weg und ist wieder da: Ihre Gerätenummer kann eine andere sein
    pub quelle_war_weg: bool,
    /// Zählt, wie oft das Ziel weg war
    pub ziel_war_weg: u32,
    /// Abgebrochen, während das Laufwerk weg war: Dort liegt noch etwas Halbes
    pub rest_liegt: bool,
    pub unbestaetigt: Vec<Unbestaetigt>,
    /// Vorläufige Namen, die zu richtigen wurden
    pub umbenennungen: Vec<(PathBuf, PathBuf)>,
    /// Was nach einem Ausfall nicht heil am Ziel liegt und sich nicht nachholen ließ: Quelle, Ziel, warum
    pub verloren: Vec<(PathBuf, PathBuf, String)>,
    /// Gerade wird nachgesehen, was angekommen ist
    pub klaert: bool,
    /// Je Stick, zum Festschreiben der Kopien in `unbestaetigt`
    fest: Vec<(PathBuf, Festschreiber)>,
}

impl Wacht {
    /// `ordner`: worin Quellen und Ziele liegen. `vorher`: was eingehängt war, als der Auftrag gegeben wurde
    /// ([`einhaengungen_jetzt`]). Seitdem kann ein Laufwerk schon verschwunden sein.
    pub(crate) fn neu<'p>(ordner: impl Iterator<Item = &'p Path>, vorher: Option<&str>) -> Wacht {
        let mut alle: Vec<&Path> = ordner.collect();
        alle.sort();
        alle.dedup();
        // Erst anfassen, dann nachsehen: Ein automatisch eingehängtes Laufwerk kommt erst dadurch
        let echt: Vec<PathBuf> = alle.iter().map(|o| fs::canonicalize(o).unwrap_or_else(|_| o.to_path_buf())).collect();
        let jetzt = einhaengungen_jetzt();
        let vorher = vorher.unwrap_or(&jetzt);
        let fstab = fs::read_to_string("/etc/fstab").unwrap_or_default();
        let mut w = Wacht::default();
        let innere: Vec<PathBuf> = crate::eigenschaften::einhaengungen(vorher).into_keys().collect();
        for (o, echt) in alle.into_iter().zip(echt) {
            if let Some(e) = laut_fstab(&fstab, &echt, &jetzt) {
                w.dazu(e, true, &jetzt);
            }
            // Was darin eingehängt ist, kann beim Zusammenführen und beim Lesen auch vorkommen
            for (punkt, darin) in std::iter::once((&echt, false)).chain(innere.iter().filter(|p| p.starts_with(&echt)).map(|p| (p, true))) {
                let e = crate::laufwerk::einhaengung(vorher, punkt).filter(|(_, art, _)| art != "autofs");
                let Some(e) = e.or_else(|| crate::laufwerk::einhaengung(&jetzt, punkt)) else { continue };
                if !darin || kann_fehlen(&e.1, &e.2) {
                    w.dazu(e, false, &jetzt);
                }
            }
            if o != echt {
                w.orte.push((o.to_path_buf(), echt));
            }
        }
        w
    }

    fn dazu(&mut self, e: (PathBuf, String, String), nur_ort: bool, jetzt: &str) {
        if !self.spuren.iter().any(|s| s.punkt == e.0) {
            self.spuren.push(Spur::neu(e, nur_ort, jetzt));
        }
    }

    /// Wo `pfad` wirklich liegt, ohne ihn anzufassen
    fn echt(&self, pfad: &Path) -> PathBuf {
        let passend = self.orte.iter().filter_map(|(o, e)| pfad.strip_prefix(o).ok().map(|rest| (o, e, rest)));
        match passend.max_by_key(|(o, _, _)| o.as_os_str().len()) {
            Some((_, e, rest)) => e.join(rest),
            None => pfad.to_path_buf(),
        }
    }

    fn ist_punkt(&self, pfad: &Path) -> bool {
        let echt = self.echt(pfad);
        self.spuren.iter().any(|s| s.punkt == echt)
    }

    fn spur(&self, pfad: &Path) -> Option<&Spur> {
        let echt = self.echt(pfad);
        self.spuren.iter().filter(|s| echt.starts_with(&s.punkt)).max_by_key(|s| s.punkt.as_os_str().len())
    }

    /// Liegt ein Eintrag in `ordner` mit dieser Gerätenummer auf dem Laufwerk darunter statt auf dem, das hier
    /// eingehängt sein soll? Dann ist es weg.
    pub(crate) fn fremd(&mut self, ordner: &Path, geraet: u64) -> bool {
        if self.zuletzt.as_ref().is_none_or(|(o, _)| o != ordner) {
            let darunter = self.spur(ordner).and_then(|s| s.darunter);
            self.zuletzt = Some((ordner.to_path_buf(), darunter));
        }
        self.zuletzt.as_ref().is_some_and(|(_, d)| *d == Some(geraet))
    }

    /// Ist das Laufwerk von `pfad` noch eingehängt? Fasst es nicht an.
    pub(crate) fn eingehaengt(&self, pfad: &Path) -> bool {
        #[cfg(test)]
        if tests::WEG.with(|w| w.get()) > 0 {
            return false;
        }
        self.spur(pfad).is_none_or(|s| s.eingehaengt(&einhaengungen_jetzt()))
    }

    /// Antwortet das Laufwerk von `pfad`? Kann bis zu [`FRIST`] dauern; ein hängendes hält nur einen Nebenfaden auf.
    fn da(&mut self, pfad: &Path) -> bool {
        #[cfg(test)]
        if let Some(n) = tests::WEG.with(|w| w.get().checked_sub(1)) {
            tests::WEG.with(|w| w.set(n));
            return false;
        }
        let Some(spur) = self.spur(pfad).cloned() else { return true };
        let i = match self.haengt.iter().position(|(p, _)| *p == spur.punkt) {
            Some(i) => i,
            None => {
                let (tx, rx) = mpsc::channel();
                let (punkt, echt) = (spur.punkt.clone(), self.echt(pfad));
                std::thread::spawn(move || {
                    let _ = tx.send(antwortet(&spur, &echt));
                });
                self.haengt.push((punkt, rx));
                self.haengt.len() - 1
            }
        };
        match self.haengt[i].1.recv_timeout(FRIST) {
            Err(RecvTimeoutError::Timeout) => false,
            antwort => {
                self.haengt.swap_remove(i);
                antwort == Ok(true)
            }
        }
    }

    /// Heißt dieser Fehler an `pfad`, dass sein Laufwerk weg ist? Zweiter Wert: Es antwortet, meldet aber
    /// Verbindungsfehler; dann lohnt ein neuer Versuch.
    fn beurteilen(&mut self, e: &io::Error, pfad: &Path) -> (bool, bool) {
        let v = verdacht(e);
        if v == Verdacht::Keiner {
            return (false, false);
        }
        if !self.eingehaengt(pfad) {
            return (true, false);
        }
        let Some(fest) = self.spur(pfad).map(|s| s.fest) else { return (false, false) };
        if fest || v == Verdacht::Einhaengung {
            // Nicht gefunden: Der Einhängepunkt ist da, also fehlt wirklich nur diese Datei
            return (false, false);
        }
        (!self.da(pfad), v == Verdacht::Verbindung)
    }
}

/// Kann sich dieses Laufwerk mitten im Auftrag verabschieden (und ist kein Teil des Kerns wie /proc)?
fn kann_fehlen(art: &str, quelle: &str) -> bool {
    quelle.starts_with("/dev/") || quelle.starts_with("//") || quelle.contains(":/") || art.starts_with("fuse.") || art == "davfs" || art == "9p"
}

/// Fragt das Laufwerk nach dem freien Platz; nur, ob es antwortet
fn platz_fragen(pfad: &Path) -> io::Result<()> {
    let c = CString::new(pfad.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: gültiger Pfad, das Ergebnis liest niemand
    if unsafe { libc::statvfs(c.as_ptr(), s.as_mut_ptr()) } == 0 {
        return Ok(());
    }
    match io::Error::last_os_error() {
        e if matches!(e.raw_os_error(), Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EPERM)) => Ok(()),
        e => Err(e),
    }
}

fn antwortet(spur: &Spur, pfad: &Path) -> bool {
    if let Some((server, port)) = server_von(&spur.punkt, &spur.art, pfad) {
        if !server_antwortet(&server, port) {
            return false;
        }
    }
    // Ordner und Angaben kommen im Netz auch aus dem Gedächtnis, der freie Platz nicht
    let angefasst = fs::metadata(pfad).and_then(|_| platz_fragen(pfad));
    let jetzt = einhaengungen_jetzt();
    if !spur.eingehaengt(&jetzt) || !spur.geraet_da(&jetzt) {
        return false;
    }
    match angefasst {
        Ok(()) => true,
        // Auch „gibt es nicht“ ist eine Antwort
        Err(e) => verdacht(&e) == Verdacht::Einhaengung,
    }
}

impl Melder<'_> {
    /// Ein Fehler beim Kopieren von `quelle` nach `ziel`: Ist das Laufwerk weg, wartet das hier, bis es zurück ist, und
    /// gibt `true` zurück: noch einmal versuchen. `false`: ein gewöhnlicher Fehler. `Err`: abgebrochen.
    pub(crate) fn abwarten(&mut self, e: &io::Error, quelle: Option<&Path>, ziel: Option<&Path>) -> io::Result<bool> {
        let Some(mut wacht) = self.wacht.take() else { return Ok(false) };
        let r = self.abwarten_mit(&mut wacht, e, quelle, ziel);
        self.wacht = Some(wacht);
        r
    }

    fn abwarten_mit(&mut self, wacht: &mut Wacht, e: &io::Error, quelle: Option<&Path>, ziel: Option<&Path>) -> io::Result<bool> {
        // Der Ordner steht für das Laufwerk: Die Datei selbst kann es noch nicht oder nicht mehr geben
        let ordner = |p: Option<&Path>| {
            p.map(|p| if wacht.ist_punkt(p) { p } else { p.parent().unwrap_or(p) }.to_path_buf())
        };
        let seiten = [ordner(quelle), ordner(ziel)];
        let mut weg = [false, false];
        let mut nochmal = false;
        for (i, seite) in seiten.iter().enumerate() {
            if let Some(p) = seite {
                let (fort, lohnt) = wacht.beurteilen(e, p);
                weg[i] = fort;
                nochmal |= lohnt;
            }
        }
        if weg == [false, false] {
            if !nochmal {
                return Ok(false);
            }
            // Es antwortet, verlor aber eben die Verbindung: ein paar Mal, solange es dabei nicht vorangeht
            let stelle = quelle.or(ziel).unwrap_or(Path::new("")).to_path_buf();
            let n = match &wacht.gleich {
                Some((p, bytes, n)) if *p == stelle && *bytes == self.stand.bytes => n + 1,
                _ => 1,
            };
            wacht.gleich = Some((stelle, self.stand.bytes, n));
            if n > GLEICH_NOCHMAL {
                return Ok(false);
            }
            self.schlafen(ABSTAND / 3 * n)?;
            // Welche Seite es war, steht nicht im Fehler
            wacht.quelle_war_weg = true;
            wacht.ziel_wieder_da();
            return Ok(true);
        }

        let fehlt = seiten.iter().zip(weg).find_map(|(s, w)| s.as_ref().filter(|_| w)).cloned().unwrap_or_default();
        let laufwerk = wacht.spur(&fehlt).map(|s| s.name(&wacht.echt(&fehlt))).unwrap_or_default();
        let phase = std::mem::replace(&mut self.stand.phase, Phase::Kopieren);
        self.stand.weg = Some(Weg { laufwerk, versuche: 0 });
        self.melden_jetzt();
        let ergebnis = loop {
            let von_hand = match self.schlafen(ABSTAND) {
                Ok(von_hand) => von_hand,
                Err(e) => {
                    wacht.rest_liegt |= weg[1];
                    break Err(e);
                }
            };
            // Beide müssen da sein, auch wenn erst nur eines fehlte. Von Hand genügt es, dass sie eingehängt sind: Der
            // Versuch selbst zeigt dann, ob es geht.
            if seiten.iter().flatten().all(|p| wacht.da(p) || (von_hand && wacht.eingehaengt(p))) {
                break Ok(true);
            }
            if let Some(w) = &mut self.stand.weg {
                w.versuche += 1;
            }
            self.melden_jetzt();
        };
        self.stand.weg = None;
        self.stand.phase = phase;
        self.melden_jetzt();
        wacht.quelle_war_weg |= weg[0];
        if weg[1] {
            wacht.ziel_wieder_da();
        }
        ergebnis
    }

    /// Wartet so lange, höchstens bis zu „Jetzt versuchen“ (dann `true`); `Err`, wenn abgebrochen wird
    fn schlafen(&mut self, dauer: Duration) -> io::Result<bool> {
        let bis = Instant::now() + dauer;
        loop {
            if self.steuerung.abgebrochen() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "abgebrochen"));
            }
            if self.steuerung.versuchen.swap(false, Ordering::Relaxed) {
                return Ok(true);
            }
            if Instant::now() >= bis {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 2 } else { 50 }));
        }
    }

    /// Ist `ordner` da und auf dem richtigen Laufwerk? Sonst warten; `Ok` mit dem Fehler, wenn das nichts nützt.
    pub(crate) fn erreichbar(&mut self, ordner: &Path) -> io::Result<io::Result<()>> {
        let darin = ordner.join("x");
        loop {
            let e = match fs::metadata(ordner) {
                Ok(d) if self.fremd(ordner, d.dev()) => nicht_da(),
                Ok(_) => return Ok(Ok(())),
                Err(e) => e,
            };
            if !self.abwarten(&e, None, Some(&darin))? {
                return Ok(Err(e));
            }
        }
    }

    /// Siehe [`Wacht::fremd`]
    pub(crate) fn fremd(&mut self, ordner: &Path, geraet: u64) -> bool {
        self.wacht.as_mut().is_some_and(|w| w.fremd(ordner, geraet))
    }

    pub(crate) fn ziel_war_weg(&self) -> u32 {
        self.wacht.as_ref().map_or(0, |w| w.ziel_war_weg)
    }
}

impl Wacht {
    /// Was auf dem Weg zum Datenträger war, kann verloren sein, auch wenn es schon fertig aussah
    fn ziel_wieder_da(&mut self) {
        self.ziel_war_weg += 1;
        self.fest.clear();
        for u in &mut self.unbestaetigt {
            u.zweifel = true;
        }
    }

    /// Eingebaute Platten: Von dort geht nichts verloren, solange der Rechner läuft
    pub(crate) fn auf_fester_platte(&self, pfad: &Path) -> bool {
        self.spur(pfad).is_none_or(|s| s.fest)
    }

    /// Hier liegt jetzt eine Kopie, die bei einem Ausfall noch verloren gehen kann
    pub(crate) fn merken(&mut self, quelle: &Path, ziel: &Path, ordner: Option<bool>) {
        let Some(stick) = self.spur(ziel).filter(|s| !s.fest).map(|s| s.stick) else { return };
        // Auf Sticks räumt das Festschreiben die Liste, im Netz die Zeit
        if !stick && self.unbestaetigt.first().is_some_and(|u| u.seit.elapsed() > 2 * RUHE) {
            let alt = self.unbestaetigt.iter().take_while(|u| !u.zweifel && u.seit.elapsed() > RUHE).count();
            if alt > 0 {
                self.unbestaetigt.drain(..alt);
                self.umbenennungen_kuerzen();
            }
        }
        let (quelle, ziel) = (quelle.to_path_buf(), ziel.to_path_buf());
        self.unbestaetigt.push(Unbestaetigt { quelle, ziel, ordner, teil: None, zweifel: false, seit: Instant::now() });
    }

    /// Der Ordner `ziel` hat jetzt alles, dazu Zeit und Rechte
    pub(crate) fn ordner_fertig(&mut self, ziel: &Path) {
        if let Some(u) = self.unbestaetigt.iter_mut().rev().find(|u| u.ziel == ziel) {
            u.ordner = Some(true);
        }
    }

    /// Ein vorläufiger Name wurde zum richtigen
    pub(crate) fn umbenannt(&mut self, teil: &Path, nach: &Path) {
        let mut eines = false;
        // Was dazugehört, steht am Ende der Liste
        for u in self.unbestaetigt.iter_mut().rev() {
            let Ok(rest) = u.ziel.strip_prefix(teil) else { break };
            u.ziel = if rest.as_os_str().is_empty() { nach.to_path_buf() } else { nach.join(rest) };
            u.teil = Some(teil.to_path_buf());
            eines = true;
        }
        if eines {
            self.umbenennungen.push((teil.to_path_buf(), nach.to_path_buf()));
        }
    }

    fn umbenennungen_kuerzen(&mut self) {
        let noch: HashSet<&PathBuf> = self.unbestaetigt.iter().filter_map(|u| u.teil.as_ref()).collect();
        self.umbenennungen.retain(|(teil, _)| noch.contains(teil));
    }

    /// Vor der ersten Kopie auf einen Stick: Nur dann erfährt [`Wacht::festschreiben`] jeden Schreibfehler seitdem
    pub(crate) fn fest_oeffnen(&mut self, ordner: &Path) {
        let Some(punkt) = self.spur(ordner).filter(|s| s.stick).map(|s| s.punkt.clone()) else { return };
        if !self.fest.iter().any(|(p, _)| *p == punkt) {
            if let Ok(f) = Festschreiber::oeffnen(&punkt) {
                self.fest.push((punkt, f));
            }
        }
    }

    pub(crate) fn auf_stick_unterwegs(&self) -> bool {
        self.unbestaetigt.iter().any(|u| self.spur(&u.ziel).is_some_and(|s| s.stick))
    }

    /// Schreibt fest, was auf Sticks noch unterwegs ist; bei einem Fehler auch, wo es war
    pub(crate) fn festschreiben(&mut self) -> Result<(), (io::Error, PathBuf)> {
        for i in 0..self.fest.len() {
            let punkt = self.fest[i].0.clone();
            if !self.unbestaetigt.iter().any(|u| u.ziel.starts_with(&punkt) || self.echt(&u.ziel).starts_with(&punkt)) {
                continue;
            }
            if let Err(e) = self.fest[i].1.festschreiben() {
                return Err((e, punkt.join("x")));
            }
            let mut liste = std::mem::take(&mut self.unbestaetigt);
            liste.retain(|u| u.zweifel || !self.echt(&u.ziel).starts_with(&punkt));
            self.unbestaetigt = liste;
        }
        self.umbenennungen_kuerzen();
        Ok(())
    }
}

/// Nur in Tests: ein eingespeister Fehler an dieser Stelle
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn stoerung(_was: &str, _pfad: &Path, _stelle: u64) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub(crate) use tests::stoerung;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dateiop::{uebertragen_voll, Art, Bericht, Entscheidung, Stand, Steuerung};
    use crate::kopieren::{FESTSCHREIBEN_SCHEITERT, OHNE_REFLINK};
    use crate::wechsel::ALLES_ABZIEHBAR;
    use std::cell::{Cell, RefCell};

    type Stoerer = Box<dyn FnMut(&str, &Path, u64) -> Option<i32>>;

    thread_local! {
        /// So oft ist das Laufwerk beim Nachsehen noch weg
        pub(super) static WEG: Cell<u32> = const { Cell::new(0) };
        /// Bekommt jede Stelle, an der etwas schiefgehen kann, und sagt, mit welcher Fehlernummer
        static STOERER: RefCell<Option<Stoerer>> = const { RefCell::new(None) };
    }

    pub(crate) fn stoerung(was: &str, pfad: &Path, stelle: u64) -> io::Result<()> {
        // Herausgenommen, solange er läuft: Er darf selbst Dateien anfassen
        let Some(mut s) = STOERER.take() else { return Ok(()) };
        let r = s(was, pfad, stelle);
        STOERER.set(Some(s));
        r.map_or(Ok(()), |nr| Err(io::Error::from_raw_os_error(nr)))
    }

    /// Quelle und Ziel als äußere Laufwerke, mit eingespeisten Fehlern
    fn mit_stoerung<T>(stoerer: impl FnMut(&str, &Path, u64) -> Option<i32> + 'static, tun: impl FnOnce() -> T) -> T {
        STOERER.set(Some(Box::new(stoerer)));
        ALLES_ABZIEHBAR.set(true);
        OHNE_REFLINK.set(true);
        let r = tun();
        ALLES_ABZIEHBAR.set(false);
        OHNE_REFLINK.set(false);
        STOERER.set(None);
        WEG.set(0);
        r
    }

    fn uebertragen(quellen: &[PathBuf], ziel: &Path, art: Art, st: &Steuerung, staende: &mut Vec<Stand>) -> Bericht {
        let korb = ziel.join("korb");
        uebertragen_voll(quellen, ziel, art, st, &mut |s| staende.push(s.clone()), &mut |_| (Entscheidung::Zusammenfuehren, true), Some(&korb))
    }

    fn zufall(laenge: usize, saat: u64) -> Vec<u8> {
        let mut x = saat | 1;
        let mut aus = Vec::with_capacity(laenge + 8);
        while aus.len() < laenge {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            aus.extend(x.to_le_bytes());
        }
        aus.truncate(laenge);
        aus
    }

    /// Einmal weg an dieser Stelle; `schaden` tut, was dabei am Ziel verloren geht
    fn einmal(was: &'static str, name: &'static str, ab: u64, nr: i32, mut schaden: impl FnMut() + 'static) -> impl FnMut(&str, &Path, u64) -> Option<i32> {
        let mut noch = true;
        move |w, p, stelle| {
            if noch && w == was && p.to_string_lossy().contains(name) && stelle >= ab {
                noch = false;
                WEG.set(3);
                schaden();
                return Some(nr);
            }
            None
        }
    }

    fn teil_in(z: &Path) -> Option<PathBuf> {
        fs::read_dir(z).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains(".nexplorer-teil-"))
    }

    fn nichts_halbes(z: &Path) {
        assert_eq!(teil_in(z), None);
    }

    const MB: u64 = 1 << 20;

    #[test]
    fn was_weg_heisst_und_was_nicht() {
        let v = |nr| verdacht(&io::Error::from_raw_os_error(nr));
        for nr in [libc::ENOTCONN, libc::ESTALE, libc::ETIMEDOUT, libc::EHOSTDOWN, libc::ENODEV, libc::EHOSTUNREACH, libc::ENXIO] {
            assert_eq!(v(nr), Verdacht::Verbindung);
        }
        assert_eq!((v(libc::EIO), v(libc::EROFS)), (Verdacht::Laufwerk, Verdacht::Laufwerk));
        assert_eq!((v(libc::ENOENT), v(libc::EACCES)), (Verdacht::Einhaengung, Verdacht::Einhaengung));
        assert_eq!((v(libc::ENOSPC), v(libc::EDQUOT)), (Verdacht::Keiner, Verdacht::Keiner));
        // Eigene Sätze und ein Abbruch sagen nichts über das Laufwerk
        assert_eq!(verdacht(&io::Error::other("anders")), Verdacht::Keiner);
        assert_eq!(verdacht(&io::Error::new(io::ErrorKind::Interrupted, "abgebrochen")), Verdacht::Keiner);
    }

    #[test]
    fn server_hinter_kio_fuse() {
        let p = Path::new("/run/user/1000/kio-fuse-AbC");
        let s = |rest: &str| server_von(p, "fuse.kio-fuse", &p.join(rest));
        assert_eq!(s("smb/anna@nas/Fotos/a"), Some(("nas".into(), 445)));
        assert_eq!(s("sftp/anna@nas:2222/home"), Some(("nas".into(), 2222)));
        assert_eq!((s("smb"), server_von(p, "cifs", &p.join("smb/nas/x"))), (None, None));
    }

    #[test]
    fn fstab_nennt_was_fehlt() {
        let fstab = "# x\nUUID=1 / btrfs defaults 0 0\n//nas/a /mnt/nas\\040eins cifs rw,_netdev 0 0\nnas:/b /mnt/b nfs noauto 0 0\n";
        let jetzt = "1 0 0:1 / / rw - btrfs /dev/a rw\n";
        let f = |p: &str, jetzt: &str| laut_fstab(fstab, Path::new(p), jetzt).map(|(p, _, _)| p);
        assert_eq!(f("/mnt/nas eins/Fotos", jetzt), Some("/mnt/nas eins".into()));
        assert_eq!((f("/home/x", jetzt), f("/mnt/b/x", jetzt)), (None, None));
        let da = format!("{jetzt}2 1 0:2 / /mnt/nas\\040eins rw - cifs //nas/a rw\n");
        assert_eq!(f("/mnt/nas eins/Fotos", &da), None);
    }

    /// Mitten in der großen Datei: weiter ab dem sicheren Stand, auch wenn danach alles verloren ging
    #[test]
    fn grosse_datei_geht_weiter_statt_von_vorn() {
        for art in [Art::Kopieren, Art::Verschieben] {
            let t = tempfile::tempdir().unwrap();
            let (q, z) = (t.path().join("q"), t.path().join("z"));
            fs::create_dir_all(&q).unwrap();
            fs::create_dir_all(&z).unwrap();
            let inhalt = zufall(60 * MB as usize + 123, 7);
            fs::write(q.join("film"), &inhalt).unwrap();
            let z2 = z.clone();
            let schaden = move || {
                // Der Stick wurde gezogen: Hinter dem Festgeschriebenen stehen Nullen
                let teil = teil_in(&z2).unwrap();
                let f = fs::File::options().write(true).open(teil).unwrap();
                f.set_len(33 * MB).unwrap();
                f.set_len(40 * MB).unwrap();
            };
            // Über die Grenze eines Laufwerks: Sonst wäre Verschieben ein Umbenennen
            let mut stoerer = einmal("stueck", "film", 40 * MB, libc::EIO, schaden);
            let gelesen = std::rc::Rc::new(RefCell::new(Vec::new()));
            let g = gelesen.clone();
            let mut st = Vec::new();
            let b = mit_stoerung(move |was, p, stelle| {
                if was == "umbenennen" && p.file_name().unwrap() == "film" {
                    return Some(libc::EXDEV);
                }
                if was == "stueck" {
                    g.borrow_mut().push(stelle);
                }
                stoerer(was, p, stelle)
            }, || uebertragen(&[q.join("film")], &z, art, &Steuerung::default(), &mut st));
            assert!(b.fehler.is_empty() && !b.abgebrochen, "{:?}", b.fehler);
            assert!(fs::read(z.join("film")).unwrap() == inhalt, "{art:?}: Byte für Byte");
            assert_eq!(q.join("film").exists(), art == Art::Kopieren);
            // Das Stück bei 40 MB scheiterte, weiter ging es bei 32 (fest nach je 16)
            let g = gelesen.borrow();
            let i = g.iter().position(|&s| s == 40 * MB).unwrap();
            assert_eq!(g[i + 1], 32 * MB, "{g:?}");
            assert_eq!(b.ziele, [z.join("film")]);
            nichts_halbes(&z);
            // Die Anzeige sagte es, und am Ende stimmt der Balken
            assert!(st.iter().any(|s| s.weg.as_ref().is_some_and(|w| w.versuche > 0)));
            let ende = st.last().unwrap();
            assert_eq!((ende.bytes, ende.dateien, ende.weg.clone()), (inhalt.len() as u64, 1, None));
        }
    }

    #[test]
    fn im_zweifel_von_vorn() {
        // 0: Quelle geändert; 1: sicherer Teil stimmt nicht mehr; 2: Datei am Ziel fehlt; 3: Quelle nur dort geändert,
        // wo niemand vergleicht
        for fall in 0..4 {
            let t = tempfile::tempdir().unwrap();
            let (q, z) = (t.path().join("q"), t.path().join("z"));
            fs::create_dir_all(&z).unwrap();
            let vorher = zufall(50 * MB as usize, 1);
            let mut nachher = if fall == 0 { zufall(50 * MB as usize, 2) } else { vorher.clone() };
            if fall == 3 {
                nachher[10 * MB as usize] ^= 1;
            }
            fs::write(&q, &vorher).unwrap();
            let (q2, z2, n2) = (q.clone(), z.clone(), nachher.clone());
            let schaden = move || {
                let teil = teil_in(&z2).unwrap();
                match fall {
                    0 | 3 => fs::write(&q2, &n2).unwrap(),
                    1 => {
                        use std::os::unix::fs::FileExt;
                        fs::File::options().write(true).open(teil).unwrap().write_all_at(b"kaputt", 31 * MB).unwrap();
                    }
                    _ => fs::remove_file(teil).unwrap(),
                }
            };
            let b = mit_stoerung(einmal("stueck", "q", 40 * MB, libc::ENODEV, schaden), || {
                uebertragen(std::slice::from_ref(&q), &z, Art::Kopieren, &Steuerung::default(), &mut Vec::new())
            });
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            assert!(fs::read(z.join("q")).unwrap() == nachher, "Fall {fall}");
            nichts_halbes(&z);
        }
    }

    #[test]
    fn quelle_weg_geht_genau_dort_weiter() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::create_dir_all(&z).unwrap();
        let inhalt = zufall(30 * MB as usize, 3);
        fs::write(&q, &inhalt).unwrap();
        for wo in ["oeffnen", "stueck", "schliessen", "lesen"] {
            let b = mit_stoerung(einmal(wo, "q", 0, libc::ETIMEDOUT, || {}), || {
                uebertragen(std::slice::from_ref(&q), &z, Art::Kopieren, &Steuerung::default(), &mut Vec::new())
            });
            assert!(b.fehler.is_empty() && b.ziele.len() == 1, "{wo}: {:?}", b.fehler);
            assert!(fs::read(&b.ziele[0]).unwrap() == inhalt);
            fs::remove_file(&b.ziele[0]).unwrap();
        }
    }

    #[test]
    fn luecken_in_dateien_bleiben_auch_nach_einem_ausfall() {
        use std::os::unix::fs::FileExt;
        let t = tempfile::tempdir_in(std::env::current_exe().unwrap().parent().unwrap()).unwrap();
        let (q, z) = (t.path().join("abbild"), t.path().join("z"));
        fs::create_dir_all(&z).unwrap();
        let f = fs::File::create(&q).unwrap();
        for ab in [10, 90, 150] {
            f.write_all_at(&zufall(30 * MB as usize, ab), ab * MB).unwrap();
        }
        f.set_len(200 * MB).unwrap();
        drop(f);
        let b = mit_stoerung(einmal("stueck", "abbild", 100 * MB, libc::EIO, || {}), || {
            uebertragen(std::slice::from_ref(&q), &z, Art::Kopieren, &Steuerung::default(), &mut Vec::new())
        });
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(fs::read(&q).unwrap() == fs::read(z.join("abbild")).unwrap());
        assert!(fs::metadata(z.join("abbild")).unwrap().blocks() * 512 < 150 * MB);
    }

    /// Ein Ordner mit vielen Dateien; jede Art von Schritt fällt einmal aus
    #[test]
    fn ordner_uebersteht_einen_ausfall_an_jeder_stelle() {
        let schritte = ["lesen", "oeffnen", "anlegen", "stueck", "schliessen", "umbenennen", "umbenannt", "festschreiben", "loeschen"];
        for art in [Art::Kopieren, Art::Verschieben] {
            for schritt in schritte {
                for tief in ["Fotos", "bild7", "link", "tief"] {
                    let t = tempfile::tempdir().unwrap();
                    let (q, z) = (t.path().join("q"), t.path().join("z"));
                    fs::create_dir_all(q.join("Fotos/tief")).unwrap();
                    fs::create_dir_all(&z).unwrap();
                    for i in 0..12u64 {
                        fs::write(q.join(format!("Fotos/bild{i}")), zufall(5000 + i as usize, i)).unwrap();
                        fs::write(q.join(format!("Fotos/tief/bild{i}")), zufall(3000 + i as usize, i + 50)).unwrap();
                    }
                    std::os::unix::fs::symlink("bild1", q.join("Fotos/link")).unwrap();
                    std::thread::sleep(Duration::from_millis(25));
                    let soll = t.path().join("soll");
                    assert!(std::process::Command::new("cp").arg("-a").arg(q.join("Fotos")).arg(&soll).status().unwrap().success());
                    let mut stoerer = einmal(schritt, tief, 0, libc::ENOTCONN, || {});
                    let q2 = q.join("Fotos");
                    let b = mit_stoerung(move |was, p, s| {
                        if was == "umbenennen" && p == q2 { Some(libc::EXDEV) } else { stoerer(was, p, s) }
                    }, || uebertragen(&[q.join("Fotos")], &z, art, &Steuerung::default(), &mut Vec::new()));
                    assert!(b.fehler.is_empty() && !b.abgebrochen, "{art:?} {schritt} {tief}: {:?}", b.fehler);
                    let gleich = std::process::Command::new("diff").args(["-r", "--no-dereference"]).arg(&soll).arg(z.join("Fotos")).output().unwrap();
                    assert!(gleich.status.success(), "{art:?} {schritt} {tief}: {}", String::from_utf8_lossy(&gleich.stdout));
                    assert_eq!(q.join("Fotos").exists(), art == Art::Kopieren);
                    nichts_halbes(&z);
                }
            }
        }
    }

    /// Der Stick wird gezogen, und was noch im Arbeitsspeicher war, ist weg: auch fertige Dateien
    #[test]
    fn verlorenes_wird_nachgeholt_bevor_die_quelle_geht() {
        for art in [Art::Kopieren, Art::Verschieben] {
            let t = tempfile::tempdir().unwrap();
            let (q, z) = (t.path().join("q"), t.path().join("z"));
            fs::create_dir_all(q.join("Fotos/tief")).unwrap();
            fs::create_dir_all(&z).unwrap();
            let mut soll = Vec::new();
            for i in 0..6u64 {
                for n in [format!("a{i}"), format!("Fotos/b{i}"), format!("Fotos/tief/c{i}")] {
                    let inhalt = zufall(9000, i * 3 + n.len() as u64);
                    fs::write(q.join(&n), &inhalt).unwrap();
                    soll.push((n, inhalt));
                }
            }
            let mut quellen: Vec<PathBuf> = (0..6).map(|i| q.join(format!("a{i}"))).collect();
            quellen.push(q.join("Fotos"));
            quellen.push(q.join("zuletzt"));
            fs::write(q.join("zuletzt"), zufall(9 * MB as usize, 99)).unwrap();
            soll.push(("zuletzt".into(), zufall(9 * MB as usize, 99)));
            std::thread::sleep(Duration::from_millis(25));
            let z2 = z.clone();
            let schaden = move || {
                fs::write(z2.join("a0"), "").unwrap();
                fs::remove_file(z2.join("a1")).unwrap();
                // Gleich lang und gleich alt, aber Nullen
                let zeit = fs::metadata(z2.join("a2")).unwrap().modified().unwrap();
                fs::write(z2.join("a2"), vec![0; 9000]).unwrap();
                fs::File::options().write(true).open(z2.join("a2")).unwrap().set_modified(zeit).unwrap();
                fs::remove_dir_all(z2.join("Fotos/tief")).unwrap();
                fs::write(z2.join("Fotos/b3"), "").unwrap();
            };
            let mut stoerer = einmal("stueck", "zuletzt", 8 * MB, libc::EIO, schaden);
            let q2 = q.clone();
            let b = mit_stoerung(move |was, p, s| {
                if was == "umbenennen" && p.starts_with(&q2) { Some(libc::EXDEV) } else { stoerer(was, p, s) }
            }, || uebertragen(&quellen, &z, art, &Steuerung::default(), &mut Vec::new()));
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            for (n, inhalt) in &soll {
                assert!(&fs::read(z.join(n)).unwrap() == inhalt, "{art:?} {n}");
                assert_eq!(q.join(n).exists(), art == Art::Kopieren);
            }
            nichts_halbes(&z);
        }
    }

    /// Jemand hat die Kopie auf dem Stick inzwischen bearbeitet: Die bleibt, und die Quelle auch
    #[test]
    fn fremde_aenderung_am_ziel_wird_nicht_ueberschrieben() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        for n in ["brief", "zweite"] {
            fs::write(q.join(n), zufall(5000, 5)).unwrap();
            fs::File::options().write(true).open(q.join(n)).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        }
        let z2 = z.clone();
        let mut stoerer = einmal("stueck", "zweite", 0, libc::EIO, move || fs::write(z2.join("brief"), "bearbeitet").unwrap());
        let q2 = q.clone();
        let b = mit_stoerung(move |was, p, s| {
            if was == "umbenennen" && p.starts_with(&q2) { Some(libc::EXDEV) } else { stoerer(was, p, s) }
        }, || uebertragen(&[q.join("brief"), q.join("zweite")], &z, Art::Verschieben, &Steuerung::default(), &mut Vec::new()));
        assert_eq!(fs::read_to_string(z.join("brief")).unwrap(), "bearbeitet");
        assert!(q.join("brief").exists() && !q.join("zweite").exists());
        assert!(b.fehler.iter().any(|f| f.contains("brief")), "{:?}", b.fehler);
        assert_eq!(b.gescheitert.iter().map(|g| &g.quelle).collect::<Vec<_>>(), [&q.join("brief")]);
    }

    #[test]
    fn voll_und_kein_recht_warten_nicht() {
        for nr in [libc::ENOSPC, libc::EACCES, libc::EDQUOT, libc::EIO] {
            let t = tempfile::tempdir().unwrap();
            let (q, z) = (t.path().join("q"), t.path().join("z"));
            fs::create_dir_all(&z).unwrap();
            fs::write(&q, "x").unwrap();
            let mut staende = Vec::new();
            let b = mit_stoerung(move |was, _, _| (was == "stueck").then_some(nr), || {
                uebertragen(std::slice::from_ref(&q), &z, Art::Verschieben, &Steuerung::default(), &mut staende);
                fs::write(&q, "x").unwrap();
                uebertragen(std::slice::from_ref(&q), &z, Art::Kopieren, &Steuerung::default(), &mut staende)
            });
            assert!(staende.iter().all(|s| s.weg.is_none()));
            assert_eq!((b.fehler.len(), b.gescheitert.len()), (1, 1), "{nr}: {:?}", b.fehler);
            assert_eq!(b.gescheitert[0].ziel, z.join("q"));
            nichts_halbes(&z);
        }
    }

    /// RAW und JPEG als ein Foto (fotogruppe.rs): übersteht einen Ausfall an jeder Stelle, und wenn eine Datei gar nicht
    /// geht, bleibt es am alten Ort ganz
    #[test]
    fn foto_bleibt_auch_nach_einem_ausfall_zusammen() {
        const NAMEN: [&str; 3] = ["a.JPG", "a.CR3", "a.CR3.xmp"];
        let lauf = |art, was: &'static str, name: &'static str, nr: i32, faellt_aus: bool| {
            let t = tempfile::tempdir().unwrap();
            let (q, z) = (t.path().join("q"), t.path().join("z"));
            fs::create_dir_all(&q).unwrap();
            fs::create_dir_all(&z).unwrap();
            let quellen: Vec<PathBuf> = NAMEN.iter().map(|n| q.join(n)).collect();
            for (i, d) in quellen.iter().enumerate() {
                fs::write(d, zufall(4000 + i, i as u64)).unwrap();
            }
            let mut ausfall = einmal(was, name, 0, nr, || {});
            let q2 = q.clone();
            let st = Steuerung { fotos: true.into(), ..Default::default() };
            let b = mit_stoerung(move |w, p, s| {
                if w == "umbenennen" && p.parent() == Some(&q2) {
                    Some(libc::EXDEV)
                } else if faellt_aus {
                    ausfall(w, p, s)
                } else {
                    (w == was && p.to_string_lossy().contains(name)).then_some(nr)
                }
            }, || uebertragen(&quellen, &z, art, &st, &mut Vec::new()));
            let da = |o: &Path| NAMEN.iter().enumerate().filter(|(i, n)| fs::read(o.join(n)).is_ok_and(|x| x == zufall(4000 + i, *i as u64))).count();
            let zahl = (da(&q), da(&z));
            nichts_halbes(&z);
            (b, zahl)
        };
        for was in ["oeffnen", "anlegen", "stueck", "schliessen", "umbenennen", "umbenannt", "loeschen"] {
            for art in [Art::Kopieren, Art::Verschieben] {
                let (b, zahl) = lauf(art, was, "a.CR3", libc::ENOTCONN, true);
                assert!(b.fehler.is_empty() && !b.abgebrochen, "{art:?} {was}: {:?}", b.fehler);
                assert_eq!(zahl, (if art == Art::Kopieren { 3 } else { 0 }, 3), "{art:?} {was}");
            }
        }
        let (b, zahl) = lauf(Art::Verschieben, "stueck", "a.CR3", libc::ENOSPC, false);
        assert_eq!((zahl.0, b.gescheitert.len()), (3, 0), "{:?}", b.fehler);
        assert!(b.fehler.last().unwrap().contains("noch vollständig"), "{:?}", b.fehler);
    }

    #[test]
    fn abbrechen_beendet_das_warten() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::create_dir_all(&z).unwrap();
        fs::write(&q, "x").unwrap();
        // `einmal` setzt WEG vor dem Schaden: So kommt das Laufwerk nie zurück
        let b = mit_stoerung(einmal("stueck", "q", 0, libc::ENOTCONN, || WEG.set(u32::MAX)), || {
            let st = Steuerung::default();
            let mut n = 0;
            uebertragen_voll(std::slice::from_ref(&q), &z, Art::Kopieren, &st, &mut |s| {
                n += u32::from(s.weg.is_some());
                if n == 5 {
                    st.abbruch.store(true, Ordering::Relaxed);
                }
            }, &mut |_| (Entscheidung::BeideBehalten, true), None)
        });
        assert!(b.abgebrochen && b.fehler.is_empty() && b.gescheitert.is_empty(), "{:?}", b.fehler);
        assert!(q.exists() && !z.join("q").exists());
        // Das Laufwerk hängt vielleicht: Den Rest räumt der nächste Start weg, nicht das Abbrechen
        assert!(teil_in(&z).is_some());
    }

    #[test]
    fn jetzt_versuchen_wartet_nicht() {
        let st = Steuerung::default();
        let mut nichts = |_: &Stand| {};
        let mut melder = Melder::neu(&st, &Default::default(), &mut nichts);
        assert!(!melder.schlafen(Duration::from_millis(5)).unwrap());
        st.versuchen.store(true, Ordering::Relaxed);
        let beginn = Instant::now();
        assert!(melder.schlafen(Duration::from_secs(60)).unwrap() && beginn.elapsed() < Duration::from_secs(5));
        assert!(!st.versuchen.load(Ordering::Relaxed), "gilt nur einmal");
        st.abbruch.store(true, Ordering::Relaxed);
        assert!(melder.schlafen(Duration::from_secs(60)).is_err());
    }

    #[test]
    fn nur_die_gescheiterten_noch_einmal() {
        for art in [Art::Kopieren, Art::Verschieben] {
            let (a, b2) = crate::dateiop::tests::zwei_laufwerke().unwrap();
            let (q, z) = (a.path().to_path_buf(), b2.path().to_path_buf());
            fs::create_dir_all(q.join("Fotos/tief")).unwrap();
            for n in ["Fotos/gut", "Fotos/tief/x", "Fotos/tief/y", "einzeln"] {
                fs::write(q.join(n), n).unwrap();
            }
            std::thread::sleep(Duration::from_millis(25));
            let quellen = [q.join("Fotos"), q.join("einzeln")];
            let kein_recht = |was: &str, p: &Path, _| {
                (was == "oeffnen" && ["x", "y", "einzeln"].iter().any(|n| p.file_name().unwrap() == *n)).then_some(libc::EACCES)
            };
            let b = mit_stoerung(kein_recht, || uebertragen(&quellen, &z, art, &Steuerung::default(), &mut Vec::new()));
            assert_eq!((b.fehler.len(), b.gescheitert.len()), (3, 3), "{:?}", b.fehler);
            assert!(z.join("Fotos/gut").exists() && !z.join("Fotos/tief/x").exists());
            // Ging es wieder nicht, bleibt alles für den dritten Versuch
            let b = mit_stoerung(kein_recht, || {
                crate::dateiop::noch_einmal(&b.gescheitert, art, &Steuerung::default(), &mut |_| {}, &mut |_| panic!("fragt nicht"))
            });
            assert_eq!(b.gescheitert.len(), 3, "{:?}", b.fehler);
            let mut gefragt = 0;
            let b = crate::dateiop::noch_einmal(&b.gescheitert, art, &Steuerung::default(), &mut |_| {}, &mut |_| {
                gefragt += 1;
                (Entscheidung::Ueberspringen, true)
            });
            assert!(b.fehler.is_empty() && b.erledigt == 3 && gefragt == 0, "{:?}", b.fehler);
            for n in ["Fotos/gut", "Fotos/tief/x", "Fotos/tief/y", "einzeln"] {
                assert_eq!(fs::read_to_string(z.join(n)).unwrap(), n);
            }
            // Verschoben: Auch die leeren Ordner am alten Ort sind weg
            assert_eq!(fs::read_dir(&q).unwrap().count() == 0, art == Art::Verschieben);
        }
    }

    #[test]
    fn festschreiben_scheitert_ohne_ausfall_quelle_bleibt() {
        let (a, b2) = crate::dateiop::tests::zwei_laufwerke().unwrap();
        fs::write(a.path().join("x"), "x").unwrap();
        FESTSCHREIBEN_SCHEITERT.set(true);
        let b = mit_stoerung(|_, _, _| None, || uebertragen(&[a.path().join("x")], b2.path(), Art::Verschieben, &Steuerung::default(), &mut Vec::new()));
        FESTSCHREIBEN_SCHEITERT.set(false);
        assert!(a.path().join("x").exists() && !b.fehler.is_empty());
    }

    /// Mit einem echten Einhängen, in einem eigenen Namensraum: Der leere Ordner darunter bekommt nie etwas
    #[test]
    fn nie_in_den_leeren_ordner_darunter() {
        const DRIN: &str = "NEXPLORER_TEST_EINHAENGEN";
        if std::env::var_os(DRIN).is_none() {
            let r = std::process::Command::new("unshare")
                .args(["-Urm", "--"])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "verbindung::tests::nie_in_den_leeren_ordner_darunter", "--nocapture"])
                .env(DRIN, "1")
                .output();
            match r {
                Ok(r) if String::from_utf8_lossy(&r.stdout).contains("1 passed") => {}
                Ok(r) if String::from_utf8_lossy(&r.stderr).starts_with("unshare:") => eprintln!("Kein eigener Namensraum, Test übersprungen"),
                Err(_) => eprintln!("Kein unshare, Test übersprungen"),
                Ok(r) => panic!("{}\n{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr)),
            }
            return;
        }
        let befehl = |name: &str, args: &[&std::ffi::OsStr]| {
            assert!(std::process::Command::new(name).args(args).status().unwrap().success(), "{name} {args:?}");
        };
        for art in [Art::Kopieren, Art::Verschieben] {
            let t = tempfile::tempdir().unwrap();
            let (q, lager, nas) = (t.path().join("q"), t.path().join("lager"), t.path().join("nas"));
            for o in [&q, &lager, &nas] {
                fs::create_dir_all(o).unwrap();
            }
            befehl("mount", &["-t".as_ref(), "tmpfs".as_ref(), "nas".as_ref(), lager.as_os_str()]);
            befehl("mount", &["--bind".as_ref(), lager.as_os_str(), nas.as_os_str()]);
            let vorher = einhaengungen_jetzt();
            let mut namen = Vec::new();
            for i in 0..5u64 {
                fs::write(q.join(format!("datei{i}")), zufall(20 * MB as usize, i + 1)).unwrap();
                namen.push(q.join(format!("datei{i}")));
            }
            std::thread::sleep(Duration::from_millis(25));
            // Das NAS verschwindet mitten in der dritten Datei und kommt nach einer Weile wieder
            let (mut weg, nas2, lager2) = (false, nas.clone(), lager.clone());
            let mut st = Vec::new();
            let mut geschrieben = false;
            let steuerung = Steuerung::default();
            steuerung.einhaengungen.set(vorher.clone()).unwrap();
            let stoerer = move |was: &str, p: &Path, stelle: u64| {
                if was == "stueck" && p.ends_with("datei2") && stelle >= 8 * MB && !std::mem::replace(&mut weg, true) {
                    befehl("umount", &["-l".as_ref(), nas2.as_os_str()]);
                    return Some(libc::EHOSTDOWN);
                }
                None
            };
            let mut gewartet = 0;
            STOERER.set(Some(Box::new(stoerer)));
            let b = uebertragen_voll(&namen, &nas, art, &steuerung, &mut |s| {
                if s.weg.is_some() {
                    gewartet += 1;
                    geschrieben |= fs::read_dir(&nas).unwrap().count() > 0;
                    if gewartet == 10 {
                        befehl("mount", &["--bind".as_ref(), lager2.as_os_str(), nas.as_os_str()]);
                    }
                }
                st.push(s.clone());
            }, &mut |_| (Entscheidung::BeideBehalten, true), None);
            STOERER.set(None);
            assert!(b.fehler.is_empty() && b.ziele.len() == 5 && gewartet >= 10, "{:?}", b.fehler);
            assert!(!geschrieben, "Der Ordner darunter blieb leer");
            for i in 0..5u64 {
                assert!(fs::read(lager.join(format!("datei{i}"))).unwrap() == zufall(20 * MB as usize, i + 1));
            }
            nichts_halbes(&lager);

            // Schon weg, bevor der Auftrag drankommt: nichts landet darunter, auch kein Ordner
            befehl("umount", &["-l".as_ref(), nas.as_os_str()]);
            fs::create_dir_all(q.join("Ordner")).unwrap();
            fs::write(q.join("Ordner/a"), "a").unwrap();
            for wie in 0..3 {
                let steuerung = Steuerung::default();
                steuerung.einhaengungen.set(vorher.clone()).unwrap();
                let mut n = 0;
                let mut melden = |s: &Stand| {
                    n += u32::from(s.weg.is_some());
                    if n > 3 {
                        steuerung.abbruch.store(true, Ordering::Relaxed);
                    }
                };
                let b = match wie {
                    0 => uebertragen_voll(&[q.join("Ordner")], &nas, art, &steuerung, &mut melden, &mut |_| (Entscheidung::BeideBehalten, true), None),
                    1 => crate::dateiop::verschieben_genau(&[(q.join("Ordner"), nas.join("neu/Ordner"))], &steuerung, &mut melden),
                    _ => crate::dateiop::verschieben_genau(&[(q.join("Ordner"), nas.join("Ordner"))], &steuerung, &mut melden),
                };
                assert!(b.abgebrochen && b.ziele.is_empty(), "{wie}: {:?}", b.fehler);
                assert_eq!(fs::read_dir(&nas).unwrap().count(), 0, "{wie}");
                assert_eq!(fs::read_to_string(q.join("Ordner/a")).unwrap(), "a");
            }
            // Kommt es wieder, bevor etwas kopiert ist, gilt die Frage nach vorhandenen Namen wie sonst
            fs::write(q.join("datei0"), "anders").unwrap();
            let steuerung = Steuerung::default();
            steuerung.einhaengungen.set(vorher.clone()).unwrap();
            let (mut n, mut gefragt) = (0, 0);
            let b = uebertragen_voll(&[q.join("datei0")], &nas, art, &steuerung, &mut |s| {
                n += u32::from(s.weg.is_some());
                if s.weg.is_some() && n == 3 {
                    befehl("mount", &["--bind".as_ref(), lager.as_os_str(), nas.as_os_str()]);
                }
            }, &mut |_| {
                gefragt += 1;
                (Entscheidung::Ueberspringen, false)
            }, None);
            assert!(b.fehler.is_empty() && n >= 3 && gefragt == 1, "{n} {gefragt} {:?}", b.fehler);
            assert_eq!(fs::read_dir(&lager).unwrap().count(), 5);
            befehl("umount", &["-l".as_ref(), nas.as_os_str()]);
            befehl("umount", &["-l".as_ref(), lager.as_os_str()]);
        }
    }
}
