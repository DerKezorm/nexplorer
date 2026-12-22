//! Gemerkte Dateinamen eines Netzlaufwerks („Dateinamen merken“, ab Werk aus): Pfad, Größe und Datum von allem, was dort
//! liegt, in einer Datei auf der eigenen Platte. Damit antwortet die Suche sofort und auch, wenn das NAS aus ist.
//!
//! Alles liegt nur für den Nutzer lesbar in `~/.local/state/nexplorer/namen/`: `liste.json` nennt die Laufwerke, dazu je
//! Laufwerk eine Datei. Ein Verzeichnis ersetzt das alte erst, wenn es ganz gelesen ist; bricht das Lesen ab oder ist
//! die Verbindung weg, bleibt das alte. Gelesen wird mit nur zwei Anfragen zugleich.
//!
//! Zum Suchen wird die Datei jedes Mal ganz gelesen und danach wieder vergessen: Das kostet bei 500.000 Einträgen
//! rund eine Zehntelsekunde, sie im Speicher zu halten dagegen dauerhaft rund 40 MB.
//!
//! Aufbau: Kennung, Zeitpunkt (u64), Zahl der Einträge (u32), die Einträge, SHA-256 über alles davor. Ein Eintrag:
//! Merkmale (ein Byte), Abstand zum Elternteil des Eintrags davor, Länge des Namens, Name, bei Dateien die Größe, der
//! Abstand zur Änderungszeit davor. Zahlen stehen in so wenigen Bytes, wie sie brauchen. Ein Ordner steht immer vor
//! seinem Inhalt; Elternteil 0 ist das Laufwerk selbst.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::eintrag::{aus_kennung, kennung, Art, Eintrag};
use crate::suche::Anfrage;
use crate::{t, tf};

const ANFANG: &[u8; 10] = b"nexnamen1\n";
/// Kennung, Zeitpunkt und Zahl
const KOPF: usize = 10 + 8 + 4;
const PRUEFSUMME: usize = 32;

/// Mehr merkt sich nexplorer nicht (rund 200 MB)
const HOECHSTENS: usize = 5_000_000;
/// Größer ist keine Datei, die hier entstand
const HOECHSTE_GROESSE: u64 = 2 << 30;
const HOECHSTE_TIEFE: u16 = 250;
/// So viele Ordner dürfen sich ohne erkennbaren Grund nicht lesen lassen; bei mehr stimmt etwas mit dem Laufwerk nicht
const UNLESBAR: usize = 20;
/// Gleichzeitige Anfragen an das Laufwerk
const FAEDEN: usize = 2;
/// Von selbst höchstens einmal am Tag
const TAG: u64 = 24 * 3600;

/// Ordner, in denen das NAS seine eigenen Sachen hat
const NAS_EIGENES: [&[u8]; 3] = [b"@eaDir", b"#recycle", b"#snapshot"];

const ORDNER: u8 = 1;
const VERKNUEPFUNG: u8 = 2;
const OHNE_ZEIT: u8 = 4;

fn jetzt() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---- Schreiben und Lesen der Datei ----

fn zahl_dazu(aus: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        aus.push(n as u8 | 0x80);
        n >>= 7;
    }
    aus.push(n as u8);
}

/// Kleine negative Zahlen sollen auch kurz sein
fn zickzack(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}

fn zackzick(n: u64) -> i64 {
    (n >> 1) as i64 ^ -((n & 1) as i64)
}

struct Schreiber {
    aus: Vec<u8>,
    zahl: u32,
    eltern: u32,
    zeit: i64,
}

impl Schreiber {
    fn neu(erstellt: u64) -> Schreiber {
        let mut aus = ANFANG.to_vec();
        aus.extend(erstellt.to_le_bytes());
        aus.extend([0; 4]);
        Schreiber { aus, zahl: 0, eltern: 0, zeit: 0 }
    }

    /// Die Nummer des neuen Eintrags
    fn dazu(&mut self, eltern: u32, name: &[u8], merkmale: u8, groesse: u64, zeit: Option<i64>) -> u32 {
        let merkmale = if zeit.is_none() { merkmale | OHNE_ZEIT } else { merkmale };
        self.aus.push(merkmale);
        zahl_dazu(&mut self.aus, zickzack(eltern as i64 - self.eltern as i64));
        zahl_dazu(&mut self.aus, name.len() as u64);
        self.aus.extend_from_slice(name);
        if merkmale & ORDNER == 0 {
            zahl_dazu(&mut self.aus, groesse);
        }
        if let Some(z) = zeit {
            zahl_dazu(&mut self.aus, zickzack(z.wrapping_sub(self.zeit)));
            self.zeit = z;
        }
        self.eltern = eltern;
        self.zahl += 1;
        self.zahl
    }

    fn fertig(mut self) -> Vec<u8> {
        self.aus[KOPF - 4..KOPF].copy_from_slice(&self.zahl.to_le_bytes());
        let summe = Sha256::digest(&self.aus);
        self.aus.extend_from_slice(&summe);
        self.aus
    }
}

struct Stelle {
    groesse: u64,
    zeit: i64,
    eltern: u32,
    name: u32,
    laenge: u16,
    merkmale: u8,
    /// Der Name oder ein Ordner darüber beginnt mit einem Punkt
    versteckt: bool,
}

/// Ein gelesenes Verzeichnis, nur für eine Suche
struct Buch {
    bytes: Vec<u8>,
    erstellt: u64,
    /// Stelle 0 ist das Laufwerk selbst
    stellen: Vec<Stelle>,
}

fn kopf_lesen(b: &[u8]) -> Option<(u64, u32)> {
    let b = b.get(..KOPF)?.strip_prefix(ANFANG)?;
    Some((u64::from_le_bytes(b[..8].try_into().ok()?), u32::from_le_bytes(b[8..].try_into().ok()?)))
}

impl Buch {
    /// `None`, wenn irgendetwas nicht stimmt: Dann zählt die Datei nicht
    fn lesen(bytes: Vec<u8>) -> Option<Buch> {
        let ende = bytes.len().checked_sub(PRUEFSUMME)?;
        let (erstellt, zahl) = kopf_lesen(&bytes[..ende])?;
        if Sha256::digest(&bytes[..ende])[..] != bytes[ende..] || zahl as usize > HOECHSTENS {
            return None;
        }
        let mut stellen = Vec::with_capacity(zahl as usize + 1);
        stellen.push(Stelle { groesse: 0, zeit: 0, eltern: 0, name: 0, laenge: 0, merkmale: ORDNER, versteckt: false });
        let mut an = KOPF;
        let zahl_lesen = |an: &mut usize| -> Option<u64> {
            let mut n = 0u64;
            for schritt in 0..10 {
                let b = *bytes[..ende].get(*an)?;
                *an += 1;
                n |= ((b & 0x7F) as u64).checked_shl(7 * schritt)?;
                if b & 0x80 == 0 {
                    return Some(n);
                }
            }
            None
        };
        let (mut eltern, mut zeit) = (0i64, 0i64);
        for nummer in 1..=zahl as i64 {
            let merkmale = *bytes[..ende].get(an)?;
            an += 1;
            eltern = eltern.checked_add(zackzick(zahl_lesen(&mut an)?))?;
            let laenge = usize::try_from(zahl_lesen(&mut an)?).ok()?;
            let name = an;
            let text = bytes[..ende].get(an..an.checked_add(laenge)?)?;
            an += laenge;
            // Ein Name mit / oder .. führte aus dem Laufwerk hinaus
            if !(0..nummer).contains(&eltern) || !name_gilt(text) {
                return None;
            }
            let oben = &stellen[eltern as usize];
            if oben.merkmale & ORDNER == 0 {
                return None;
            }
            let versteckt = oben.versteckt || text[0] == b'.';
            let groesse = if merkmale & ORDNER == 0 { zahl_lesen(&mut an)? } else { 0 };
            if merkmale & OHNE_ZEIT == 0 {
                zeit = zeit.wrapping_add(zackzick(zahl_lesen(&mut an)?));
            }
            stellen.push(Stelle { groesse, zeit, eltern: eltern as u32, name: name as u32, laenge: laenge as u16, merkmale, versteckt });
        }
        (an == ende).then_some(Buch { bytes, erstellt, stellen })
    }

    fn name(&self, s: &Stelle) -> &[u8] {
        &self.bytes[s.name as usize..s.name as usize + s.laenge as usize]
    }

    /// Die Nummern von ganz oben bis zu diesem Eintrag
    fn weg(&self, mut nummer: u32) -> Vec<u32> {
        let mut weg = Vec::new();
        while nummer != 0 {
            weg.push(nummer);
            nummer = self.stellen[nummer as usize].eltern;
        }
        weg.reverse();
        weg
    }

    fn finden(&self, innen: &Path) -> Option<u32> {
        let mut nummer = 0u32;
        for teil in innen.iter() {
            nummer = (nummer as usize + 1..self.stellen.len()).find(|&i| {
                let s = &self.stellen[i];
                s.eltern == nummer && s.merkmale & ORDNER != 0 && self.name(s) == teil.as_bytes()
            })? as u32;
        }
        Some(nummer)
    }

    fn eintrag(&self, wurzel: &Path, weg: &[u32]) -> Eintrag {
        let s = &self.stellen[weg[weg.len() - 1] as usize];
        let mut pfad = wurzel.to_path_buf();
        pfad.extend(weg.iter().map(|&n| OsStr::from_bytes(self.name(&self.stellen[n as usize]))));
        let ordner = s.merkmale & ORDNER != 0;
        Eintrag {
            name: String::from_utf8_lossy(self.name(s)).into_owned(),
            pfad,
            art: if ordner { Art::Ordner } else { Art::Datei },
            groesse: s.groesse,
            geaendert: zeit_aus(s),
            verknuepfung: s.merkmale & VERKNUEPFUNG != 0,
            ziel_fehlt: false,
            erstellt: None,
            zugriff: None,
            modus: 0,
            uid: 0,
            gid: 0,
            ziel: None,
        }
    }

    fn suchen(&self, anfrage: &Anfrage, wurzel: &Path, innen: &Path, versteckte: bool, grenze: usize, abbruch: &AtomicBool) -> Vec<Eintrag> {
        let Some(oben) = self.finden(innen) else { return Vec::new() };
        let neueste = anfrage.neueste_zuerst();
        // Neueste zuerst oder Rang, dann Tiefe, Länge und Name, wie bei der Suche ohne Verzeichnis
        let mut funde: Vec<(i64, u32, usize, u16, &[u8], Vec<u32>)> = Vec::new();
        for (nummer, s) in self.stellen.iter().enumerate().skip(oben as usize + 1) {
            if nummer % 4096 == 0 && abbruch.load(Ordering::Relaxed) {
                return Vec::new();
            }
            if s.versteckt && !versteckte {
                continue;
            }
            let name = self.name(s);
            let Some(rang) = anfrage.rang_ohne_datei(&String::from_utf8_lossy(name), s.merkmale & ORDNER != 0, s.groesse, zeit_aus(s)) else {
                continue;
            };
            let weg = self.weg(nummer as u32);
            if oben != 0 && !weg.contains(&oben) {
                continue;
            }
            let neu = if neueste { s.zeit.saturating_neg() } else { 0 };
            funde.push((neu, rang, weg.len(), s.laenge, name, weg));
        }
        funde.sort_unstable();
        funde.truncate(grenze);
        funde.into_iter().map(|(.., weg)| self.eintrag(wurzel, &weg)).collect()
    }
}

fn name_gilt(name: &[u8]) -> bool {
    !name.is_empty() && name.len() <= u16::MAX as usize && name != b"." && name != b".." && !name.contains(&b'/') && !name.contains(&0)
}

fn zeit_aus(s: &Stelle) -> Option<SystemTime> {
    if s.merkmale & OHNE_ZEIT != 0 {
        return None;
    }
    let abstand = Duration::from_secs(s.zeit.unsigned_abs());
    if s.zeit >= 0 { UNIX_EPOCH.checked_add(abstand) } else { UNIX_EPOCH.checked_sub(abstand) }
}

/// Lässt sich das mit Namen, Größe und Änderungszeit beantworten? Schlagworte, Bewertungen, der Inhalt und andere Zeiten
/// stehen nicht im Verzeichnis.
fn beantwortbar(a: &Anfrage) -> bool {
    let k = &a.kriterien;
    !a.braucht_schlagworte()
        && !k.braucht_inhalt()
        && k.erstellt.is_none()
        && k.geoeffnet.is_none()
        && k.bewertung_ab.is_none()
        && k.bewertung_bis.is_none()
}

// ---- Einlesen ----

#[derive(Debug, PartialEq, Eq)]
pub enum Fehler {
    Abgebrochen,
    /// Ein Satz für die Oberfläche
    Grund(String),
}

/// Wie ein Ordner gelesen wird; Tests lassen es scheitern
type Lesen<'a> = dyn Fn(&Path) -> io::Result<fs::ReadDir> + Sync + 'a;

/// Liest das ganze Laufwerk. `da`: Ist es noch da? (Wird gefragt, wenn etwas nicht stimmt, und am Ende.)
/// Ein Verzeichnis mit Lücken gibt es nicht: Was sich aus anderen Gründen als fehlendem Recht nicht lesen lässt, beendet
/// das Lesen, außer es sind nur wenige Ordner und das Laufwerk antwortet sonst.
fn einlesen(wurzel: &Path, erstellt: u64, abbruch: &AtomicBool, gelesen: &AtomicUsize, da: &(dyn Fn() -> bool + Sync), lesen: &Lesen<'_>) -> Result<Vec<u8>, Fehler> {
    let weg = || Fehler::Grund(t!("Die Verbindung war währenddessen weg. Die Namen von vorher gelten weiter.").into());
    if !da() {
        return Err(Fehler::Grund(t!("Das Netzlaufwerk ist nicht verbunden.").into()));
    }
    // Schon der erste Ordner muss gehen
    fs::read_dir(wurzel).map_err(|e| {
        Fehler::Grund(tf!("Das Netzlaufwerk lässt sich nicht lesen: {}", crate::dateiop::fehlertext(&e)))
    })?;
    let auslassen = crate::suche::nicht_durchsuchen();
    // Ordner, die noch zu lesen sind (Pfad, Nummer, Tiefe), und wie viele gerade gelesen werden
    let schlange = Mutex::new((vec![(wurzel.to_path_buf(), 0u32, 0u16)], 0usize));
    let wecker = Condvar::new();
    let schreiber = Mutex::new(Schreiber::neu(erstellt));
    let unlesbar = AtomicUsize::new(0);
    let ende: Mutex<Option<Fehler>> = Mutex::new(None);
    let beenden = |f: Fehler| {
        ende.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(f);
        wecker.notify_all();
    };
    let vorbei = || ende.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    // Etwas ließ sich nicht lesen: geht es trotzdem weiter?
    let weiter_trotz = |e: &io::Error| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            return true;
        }
        if unlesbar.fetch_add(1, Ordering::Relaxed) >= UNLESBAR || !da() {
            beenden(weg());
            return false;
        }
        true
    };
    let ein_ordner = |ordner: &Path, nummer: u32, tiefe: u16| {
        let liste = match lesen(ordner) {
            Ok(l) => l,
            Err(e) => {
                weiter_trotz(&e);
                return Vec::new();
            }
        };
        let mut gefunden = Vec::new();
        for e in liste {
            if abbruch.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let e = match e {
                Ok(e) => e,
                Err(e) if weiter_trotz(&e) => break,
                Err(_) => return Vec::new(),
            };
            let name = e.file_name();
            let Ok(typ) = e.file_type() else { continue };
            if (typ.is_dir() && NAS_EIGENES.contains(&name.as_bytes())) || !name_gilt(name.as_bytes()) {
                continue;
            }
            let daten = match e.metadata() {
                Ok(d) => Some(d),
                // Eben gelöscht
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) if weiter_trotz(&e) => None,
                Err(_) => return Vec::new(),
            };
            gefunden.push((name, typ, daten.map(|d| (d.len(), d.mtime()))));
        }
        // Caches zählen wie bei der Suche auf der eigenen Platte nicht
        let cache = nummer != 0 && gefunden.iter().any(|(n, ..)| n.as_bytes() == b"CACHEDIR.TAG");
        if cache {
            return Vec::new();
        }
        let mut unterordner = Vec::new();
        let mut s = schreiber.lock().unwrap_or_else(|e| e.into_inner());
        for (name, typ, daten) in gefunden {
            let merkmale = if typ.is_dir() { ORDNER } else if typ.is_symlink() { VERKNUEPFUNG } else { 0 };
            let groesse = daten.filter(|_| typ.is_file()).map_or(0, |(g, _)| g);
            let n = s.dazu(nummer, name.as_bytes(), merkmale, groesse, daten.map(|(_, z)| z));
            if typ.is_dir() && tiefe < HOECHSTE_TIEFE {
                let pfad = ordner.join(&name);
                if !crate::suche::name_nicht_betreten(name.as_bytes()) && !auslassen.contains(&pfad) {
                    unterordner.push((pfad, n, tiefe + 1));
                }
            }
        }
        gelesen.store(s.zahl as usize, Ordering::Relaxed);
        if s.zahl as usize > HOECHSTENS {
            let millionen = HOECHSTENS / 1_000_000;
            let text = tf!("Dort liegen mehr als {} Millionen Dateien, das ist zu viel zum Merken.", millionen);
            beenden(Fehler::Grund(text));
        }
        unterordner
    };
    std::thread::scope(|s| {
        for _ in 0..FAEDEN {
            s.spawn(|| loop {
                let (ordner, nummer, tiefe) = {
                    let mut q = schlange.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if abbruch.load(Ordering::Relaxed) || vorbei() {
                            wecker.notify_all();
                            return;
                        }
                        if let Some(o) = q.0.pop() {
                            q.1 += 1;
                            break o;
                        }
                        if q.1 == 0 {
                            wecker.notify_all();
                            return;
                        }
                        q = wecker.wait_timeout(q, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
                    }
                };
                let unterordner = ein_ordner(&ordner, nummer, tiefe);
                let mut q = schlange.lock().unwrap_or_else(|e| e.into_inner());
                q.0.extend(unterordner);
                q.1 -= 1;
                wecker.notify_all();
            });
        }
    });
    if abbruch.load(Ordering::Relaxed) {
        return Err(Fehler::Abgebrochen);
    }
    if let Some(f) = ende.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(f);
    }
    if !da() || fs::read_dir(wurzel).is_err() {
        return Err(weg());
    }
    Ok(schreiber.into_inner().unwrap_or_else(|e| e.into_inner()).fertig())
}

// ---- Die Laufwerke, deren Namen gemerkt werden ----

/// Ein Netzlaufwerk mit eingeschaltetem „Dateinamen merken“
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Laufwerk {
    pub id: String,
    pub name: String,
    /// Wo es zuletzt lag (als Kennung, siehe `eintrag::kennung`); leer, solange es noch nie verbunden war
    #[serde(default)]
    ort: String,
    /// Wann zuletzt mit dem Einlesen begonnen wurde
    #[serde(default)]
    versucht: u64,
}

impl Laufwerk {
    pub fn wurzel(&self) -> Option<PathBuf> {
        (!self.ort.is_empty()).then(|| aus_kennung(&self.ort))
    }
}

/// Treffer aus gemerkten Namen
pub struct Fund {
    pub treffer: Vec<Eintrag>,
    pub erstellt: u64,
    /// Name des Laufwerks
    pub laufwerk: String,
}

/// Der Ordner mit den Verzeichnissen
pub struct Ablage(PathBuf);

/// In diesem Programm schreibt nur einer an der Liste
static LISTE: Mutex<()> = Mutex::new(());

impl Ablage {
    pub fn meine() -> Option<Ablage> {
        dirs::state_dir().or_else(dirs::data_dir).map(|d| Ablage(d.join("nexplorer/namen")))
    }

    fn datei(&self, id: &str) -> PathBuf {
        let summe = Sha256::digest(id.as_bytes());
        self.0.join(summe[..12].iter().map(|b| format!("{b:02x}")).collect::<String>() + ".namen")
    }

    pub fn liste(&self) -> Vec<Laufwerk> {
        fs::read(self.0.join("liste.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
    }

    fn anlegen(&self) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(&self.0)?;
        fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700))
    }

    /// Ändert die Liste; auch ein zweites nexplorer kommt nicht dazwischen
    fn aendern<T>(&self, tun: impl FnOnce(&mut Vec<Laufwerk>) -> T) -> io::Result<T> {
        let _allein = LISTE.lock().unwrap_or_else(|e| e.into_inner());
        self.anlegen()?;
        let sperre = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(self.0.join("sperre"))?;
        // SAFETY: gültige Nummer; die Sperre endet mit dem Schließen
        if unsafe { libc::flock(sperre.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let alt = self.liste();
        let mut liste = alt.clone();
        let ergebnis = tun(&mut liste);
        if liste != alt {
            let neu = self.0.join("liste.neu");
            let mut f = OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&neu)?;
            f.write_all(&serde_json::to_vec_pretty(&liste)?)?;
            f.sync_all()?;
            fs::rename(&neu, self.0.join("liste.json"))?;
        }
        Ok(ergebnis)
    }

    pub fn einschalten(&self, id: &str, name: &str, wurzel: Option<&Path>) -> io::Result<()> {
        self.aendern(|l| {
            let i = l.iter().position(|e| e.id == id).unwrap_or_else(|| {
                l.push(Laufwerk { id: id.into(), name: String::new(), ort: String::new(), versucht: 0 });
                l.len() - 1
            });
            l[i].name = name.into();
            if let Some(w) = wurzel {
                l[i].ort = kennung(w);
            }
        })
    }

    /// Schaltet aus und löscht, was gemerkt war
    pub fn ausschalten(&self, id: &str) -> io::Result<()> {
        if !self.0.exists() {
            return Ok(());
        }
        self.aendern(|l| {
            l.retain(|e| e.id != id);
            self.loeschen(id)
        })?
    }

    /// Das Laufwerk zeigt jetzt woandershin: Was gemerkt war, gilt nicht mehr, der Schalter bleibt an
    pub fn leeren(&self, id: &str) -> io::Result<()> {
        if !self.0.exists() {
            return Ok(());
        }
        self.aendern(|l| {
            if let Some(e) = l.iter_mut().find(|e| e.id == id) {
                (e.ort, e.versucht) = (String::new(), 0);
            }
            self.loeschen(id)
        })?
    }

    fn loeschen(&self, id: &str) -> io::Result<()> {
        let datei = self.datei(id);
        for d in [datei.with_extension("neu"), datei] {
            match fs::remove_file(d) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    /// Verbunden: Hier liegt es jetzt (kio-fuse nimmt nach jeder Anmeldung einen anderen Ordner). Ist es eines mit
    /// Schalter, sagt die Antwort, ob es noch gar kein Verzeichnis hat.
    pub fn liegt_jetzt(&self, id: &str, wurzel: &Path) -> Option<bool> {
        let e = self.liste().into_iter().find(|e| e.id == id)?;
        if e.wurzel().as_deref() != Some(wurzel) {
            self.aendern(|l| l.iter_mut().filter(|e| e.id == id).for_each(|e| e.ort = kennung(wurzel))).ok()?;
        }
        Some(self.stand(id).is_none())
    }

    /// Wann das Verzeichnis entstand und wie viele Einträge es hat
    pub fn stand(&self, id: &str) -> Option<(u64, u32)> {
        let mut kopf = [0u8; KOPF];
        io::Read::read_exact(&mut File::open(self.datei(id)).ok()?, &mut kopf).ok()?;
        kopf_lesen(&kopf)
    }

    /// Was von selbst wieder an der Reihe ist: Der letzte Versuch ist einen Tag her (oder liegt in der Zukunft, weil die
    /// Uhr falsch ging)
    pub fn faellig(&self) -> Vec<Laufwerk> {
        let nun = jetzt();
        self.liste().into_iter().filter(|e| e.versucht > nun || nun - e.versucht >= TAG).collect()
    }

    /// Liest das Laufwerk ganz ein und ersetzt dann das alte Verzeichnis
    pub fn auffrischen(&self, id: &str, abbruch: &AtomicBool, gelesen: &AtomicUsize) -> Result<(), Fehler> {
        self.auffrischen_mit(id, abbruch, gelesen, &crate::verbindung::laufwerk_da, &|p| fs::read_dir(p))
    }

    fn auffrischen_mit(&self, id: &str, abbruch: &AtomicBool, gelesen: &AtomicUsize, da: &(dyn Fn(&Path) -> bool + Sync), lesen: &Lesen<'_>) -> Result<(), Fehler> {
        let platte = |e: io::Error| {
            Fehler::Grund(tf!("Die Namen ließen sich nicht speichern: {}", crate::dateiop::fehlertext(&e)))
        };
        let erstellt = jetzt();
        let wurzel = self
            .aendern(|l| {
                let e = l.iter_mut().find(|e| e.id == id)?;
                e.versucht = erstellt;
                e.wurzel()
            })
            .map_err(platte)?
            .ok_or_else(|| Fehler::Grund(t!("Das Netzlaufwerk ist nicht verbunden.").into()))?;
        let ziel = self.datei(id);
        let teil = ziel.with_extension("neu");
        let mut f = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(&teil).map_err(platte)?;
        // SAFETY: gültige Nummer; die Sperre endet mit dem Schließen
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Fehler::Grund(t!("Die Namen werden gerade schon eingelesen.").into()));
        }
        let ergebnis = einlesen(&wurzel, erstellt, abbruch, gelesen, &|| da(&wurzel), lesen).and_then(|bytes| {
            f.set_len(0).and_then(|()| f.write_all(&bytes)).and_then(|()| f.sync_all()).map_err(platte)?;
            // Inzwischen ausgeschaltet, woandershin gezeigt oder abgebrochen: dann nicht mehr hinlegen
            self.aendern(|l| {
                let gilt = l.iter().any(|e| e.id == id && e.wurzel().as_ref() == Some(&wurzel));
                if !gilt || abbruch.load(Ordering::Relaxed) {
                    return Err(Fehler::Abgebrochen);
                }
                fs::rename(&teil, &ziel).map_err(platte)
            })
            .map_err(platte)?
        });
        if ergebnis.is_err() {
            let _ = fs::remove_file(&teil);
        }
        ergebnis
    }

    /// Das Laufwerk, unter dem `pfad` liegt. Fasst nur die eigene Platte an.
    pub fn fuer(&self, pfad: &Path) -> Option<(Laufwerk, PathBuf)> {
        self.liste()
            .into_iter()
            .filter_map(|e| e.wurzel().map(|w| (e, w)))
            .filter(|(_, w)| w.is_absolute() && pfad.starts_with(w))
            .max_by_key(|(_, w)| w.components().count())
    }

    /// Sucht in den gemerkten Namen unter `unter`. `None`, wenn es dort keine gibt oder die Frage mehr braucht als
    /// Namen, Größe und Datum; dann hilft nur die Suche auf dem Laufwerk selbst.
    pub fn suchen(&self, anfrage: &Anfrage, unter: &Path, versteckte: bool, grenze: usize, abbruch: &AtomicBool) -> Option<Fund> {
        if !beantwortbar(anfrage) {
            return None;
        }
        let (laufwerk, wurzel) = self.fuer(unter)?;
        let datei = self.datei(&laufwerk.id);
        if fs::metadata(&datei).ok()?.len() > HOECHSTE_GROESSE {
            return None;
        }
        let buch = Buch::lesen(fs::read(&datei).ok()?)?;
        let treffer = buch.suchen(anfrage, &wurzel, unter.strip_prefix(&wurzel).ok()?, versteckte, grenze, abbruch);
        Some(Fund { treffer, erstellt: buch.erstellt, laufwerk: laufwerk.name })
    }
}

/// Was aus einem gemerkten Treffer geworden ist
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nachgesehen {
    Da,
    /// Das Laufwerk antwortet, die Datei gibt es dort nicht mehr
    Fehlt,
    NichtErreichbar,
}

/// Gibt es diesen Treffer noch? Dauert höchstens einige Sekunden, auch wenn das Laufwerk hängt.
pub fn nachsehen(pfad: &Path) -> Nachgesehen {
    nachsehen_mit(pfad, crate::verbindung::laufwerk_da)
}

fn nachsehen_mit(pfad: &Path, da: impl FnOnce(&Path) -> bool) -> Nachgesehen {
    let (sagen, hoeren) = std::sync::mpsc::channel();
    let p = pfad.to_path_buf();
    std::thread::spawn(move || sagen.send(fs::symlink_metadata(p).map(drop)));
    match hoeren.recv_timeout(Duration::from_secs(8)) {
        Ok(Ok(())) => Nachgesehen::Da,
        // Auch ein ausgehängtes Laufwerk sagt „gibt es nicht“
        Ok(Err(e)) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            if da(pfad.parent().unwrap_or(pfad)) { Nachgesehen::Fehlt } else { Nachgesehen::NichtErreichbar }
        }
        _ => Nachgesehen::NichtErreichbar,
    }
}

/// „heute 14:20“, „gestern 14:20“ oder „20.12.2026 14:20“
pub fn stand_text(sekunden: u64) -> String {
    let ortszeit = |s: u64| {
        let s = s as libc::time_t;
        // SAFETY: localtime_r bekommt gültige Zeiger auf eigene Werte
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&s, &mut tm);
            tm
        }
    };
    let (d, heute) = (ortszeit(sekunden), ortszeit(jetzt()));
    // Mittags gestern: auch bei der Zeitumstellung der Tag davor
    let gestern = ortszeit((jetzt() + 12 * 3600).saturating_sub((heute.tm_hour as u64 + 24) * 3600));
    let tag = |t: &libc::tm| (t.tm_year, t.tm_yday);
    let uhr = format!("{:02}:{:02}", d.tm_hour, d.tm_min);
    if tag(&d) == tag(&heute) {
        tf!("heute {uhr}", uhr)
    } else if tag(&d) == tag(&gestern) {
        tf!("gestern {uhr}", uhr)
    } else {
        let (tag, monat, jahr) = (format!("{:02}", d.tm_mday), format!("{:02}", d.tm_mon + 1), d.tm_year + 1900);
        tf!("{tag}.{monat}.{jahr}", tag, monat, jahr) + " " + &uhr
    }
}

/// Läuft der Rechner gerade auf Akku?
pub fn akkubetrieb() -> bool {
    akkubetrieb_in(Path::new("/sys/class/power_supply"))
}

fn akkubetrieb_in(ordner: &Path) -> bool {
    let liste: Vec<PathBuf> = fs::read_dir(ordner).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let wert = |p: &Path, was: &str| fs::read_to_string(p.join(was)).map(|t| t.trim().to_string()).unwrap_or_default();
    // Netzteile und USB-C; Akkus von Maus und Tastatur zählen nicht
    if liste.iter().any(|p| wert(p, "type") != "Battery" && wert(p, "online") == "1") {
        return false;
    }
    liste.iter().any(|p| wert(p, "type") == "Battery" && wert(p, "scope") != "Device" && wert(p, "status") == "Discharging")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GANZ: fn(&Path) -> io::Result<fs::ReadDir> = |p| fs::read_dir(p);
    const AN: AtomicBool = AtomicBool::new(false);

    fn da(_: &Path) -> bool {
        true
    }

    /// Ein Laufwerk (Ordner) mit etwas darin und eine Ablage daneben
    fn probe() -> (tempfile::TempDir, Ablage, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let w = t.path().join("nas");
        for o in ["Fotos/2025", "Fotos/2026/Urlaub", "@eaDir", "#recycle", "Fotos/#snapshot", "node_modules/paket", ".still/tief", "Cache"] {
            fs::create_dir_all(w.join(o)).unwrap();
        }
        for (d, n) in [
            ("Fotos/2025/Haus.jpg", 10), ("Fotos/2026/Urlaub/Strandhaus.jpg", 2000), ("Fotos/2026/Größe.txt", 3),
            ("@eaDir/haus.thumb", 1), ("#recycle/haus.alt", 1), ("Fotos/#snapshot/haus.alt", 1), ("node_modules/paket/haus.js", 1),
            (".still/tief/haus.geheim", 1), ("Cache/CACHEDIR.TAG", 1), ("Cache/haus.cache", 1),
        ] {
            fs::write(w.join(d), vec![b'x'; n]).unwrap();
        }
        fs::write(w.join(OsStr::from_bytes(b"H\xE4user.txt")), "x").unwrap();
        std::os::unix::fs::symlink("Fotos", w.join("Hausverweis")).unwrap();
        let a = Ablage(t.path().join("state/namen"));
        a.einschalten("eins", "Mein NAS", Some(&w)).unwrap();
        (t, a, w)
    }

    fn lesen(a: &Ablage, id: &str) -> Result<(), Fehler> {
        a.auffrischen_mit(id, &AN, &AtomicUsize::new(0), &da, &GANZ)
    }

    fn namen(a: &Ablage, frage: &str, unter: &Path, versteckte: bool) -> Vec<String> {
        let f = a.suchen(&Anfrage::neu(frage).unwrap(), unter, versteckte, 100, &AN).unwrap();
        f.treffer.iter().map(|e| e.pfad.strip_prefix(unter).unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn findet_dasselbe_wie_die_suche_auf_dem_laufwerk() {
        let (_t, a, w) = probe();
        lesen(&a, "eins").unwrap();
        let live = crate::suche::live_suchen(&w, &Anfrage::neu("haus").unwrap(), false, 100, 10_000, false, &AN);
        let live: Vec<String> = live.iter().map(|t| t.pfad.strip_prefix(&w).unwrap().to_string_lossy().into_owned()).filter(|p| !p.contains('#') && !p.contains('@')).collect();
        assert_eq!(namen(&a, "haus", &w, false), live);
        assert_eq!(live.len(), 3, "{live:?}");
        assert!(namen(&a, "haus", &w, true).contains(&".still/tief/haus.geheim".to_string()));
        assert_eq!(namen(&a, "haus", &w.join("Fotos/2026"), false), ["Urlaub/Strandhaus.jpg"]);
        assert_eq!(namen(&a, "groesse", &w, false), ["Fotos/2026/Größe.txt"]);
        assert_eq!(namen(&a, "haus groesse:>1kb", &w, false), ["Fotos/2026/Urlaub/Strandhaus.jpg"]);
        for frage in ["haus", "fotos", "2026", "txt", "art:ordner", "paket", "cache"] {
            for versteckte in [false, true] {
                let anfrage = Anfrage::neu(frage).unwrap();
                let mut live: Vec<PathBuf> = crate::suche::live_suchen(&w, &anfrage, versteckte, 100, 10_000, false, &AN)
                    .into_iter().map(|t| t.pfad).filter(|p| !p.iter().any(|t| NAS_EIGENES.contains(&t.as_bytes()))).collect();
                let mut buch: Vec<PathBuf> = a.suchen(&anfrage, &w, versteckte, 100, &AN).unwrap().treffer.into_iter().map(|e| e.pfad).collect();
                live.sort();
                buch.sort();
                assert_eq!(buch, live, "{frage} {versteckte}");
            }
        }
    }

    #[test]
    fn eintraege_haben_groesse_datum_und_den_echten_pfad() {
        let (_t, a, w) = probe();
        let alt = UNIX_EPOCH - Duration::from_secs(86_400 * 365);
        File::open(w.join("Fotos/2025/Haus.jpg")).unwrap().set_modified(alt).unwrap();
        lesen(&a, "eins").unwrap();
        let suchen = |f: &str| a.suchen(&Anfrage::neu(f).unwrap(), &w, false, 100, &AN).unwrap();
        let f = suchen("Haus.jpg");
        assert_eq!((f.treffer[0].groesse, f.treffer[0].geaendert, f.laufwerk.as_str()), (10, Some(alt), "Mein NAS"));
        assert!(f.erstellt.abs_diff(jetzt()) < 60);
        assert_eq!(suchen("user.txt").treffer[0].pfad, w.join(OsStr::from_bytes(b"H\xE4user.txt")));
        assert!(suchen("hausverweis").treffer[0].verknuepfung);
        assert!(suchen("urlaub").treffer[0].ist_ordner());
    }

    #[test]
    fn auch_ohne_laufwerk_und_nicht_woanders() {
        let (t, a, w) = probe();
        lesen(&a, "eins").unwrap();
        fs::rename(&w, t.path().join("weg")).unwrap();
        assert_eq!(namen(&a, "strandhaus", &w, false), ["Fotos/2026/Urlaub/Strandhaus.jpg"]);
        let frage = Anfrage::neu("haus").unwrap();
        assert!(a.suchen(&frage, t.path(), false, 100, &AN).is_none());
        assert!(a.suchen(&frage, &t.path().join("nas2"), false, 100, &AN).is_none());
        // Was nicht im Verzeichnis steht, beantwortet es nicht falsch
        for f in ["#rot", "inhalt:haus", "erstellt:heute"] {
            assert!(a.suchen(&Anfrage::neu(f).unwrap(), &w, false, 100, &AN).is_none(), "{f}");
        }
    }

    #[test]
    fn abgebrochenes_einlesen_laesst_das_alte() {
        let (t, a, w) = probe();
        lesen(&a, "eins").unwrap();
        let vorher = fs::read(a.datei("eins")).unwrap();
        let gleich = || {
            assert_eq!(fs::read(a.datei("eins")).unwrap(), vorher);
            assert!(!a.datei("eins").with_extension("neu").exists());
        };
        fs::write(w.join("Fotos/neu.txt"), "x").unwrap();
        let ab = AtomicBool::new(true);
        assert_eq!(a.auffrischen_mit("eins", &ab, &AtomicUsize::new(0), &da, &GANZ), Err(Fehler::Abgebrochen));
        gleich();
        // Mitten darin ist die Verbindung weg, und zwar in jedem einzelnen Ordner
        for ordner in ["Fotos", "2026", "Urlaub", ".still"] {
            let weg = AtomicBool::new(false);
            let lesen = |p: &Path| {
                if p.ends_with(ordner) {
                    weg.store(true, Ordering::Relaxed);
                    return Err(io::Error::from_raw_os_error(libc::EIO));
                }
                fs::read_dir(p)
            };
            let e = a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| !weg.load(Ordering::Relaxed), &lesen);
            assert!(matches!(e, Err(Fehler::Grund(_))), "{ordner}: {e:?}");
            gleich();
        }
        // Nur kurz weg und am Ende wieder da: Es fehlte trotzdem ein Ordner
        let weg = AtomicBool::new(false);
        let kurz = |p: &Path| {
            if p.ends_with("2026") {
                weg.store(true, Ordering::Relaxed);
                return Err(io::Error::from_raw_os_error(libc::EIO));
            }
            // Der zweite Faden liest solange hier; danach ist es wieder da
            if p.ends_with("tief") {
                for _ in 0..100 {
                    std::thread::sleep(Duration::from_millis(20));
                    if weg.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(200));
                        weg.store(false, Ordering::Relaxed);
                        break;
                    }
                }
            }
            fs::read_dir(p)
        };
        let e = a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| !weg.load(Ordering::Relaxed), &kurz);
        assert!(matches!(e, Err(Fehler::Grund(_))), "{e:?}");
        gleich();
        // Mitten darin ausgehängt: Was darunter liegt, liest sich ohne Fehler, nur leer
        let (weg, leer) = (AtomicBool::new(false), t.path().join("leer"));
        fs::create_dir(&leer).unwrap();
        let darunter = |p: &Path| {
            weg.fetch_or(p.ends_with("Fotos"), Ordering::Relaxed);
            fs::read_dir(if weg.load(Ordering::Relaxed) { &leer } else { p })
        };
        let e = a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| !weg.load(Ordering::Relaxed), &darunter);
        assert!(matches!(e, Err(Fehler::Grund(_))), "{e:?}");
        gleich();
        // Ausgehängt: Der leere Ordner darunter ist kein Laufwerk ohne Dateien
        fs::rename(&w, t.path().join("weg")).unwrap();
        fs::create_dir(&w).unwrap();
        assert!(matches!(a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| false, &GANZ), Err(Fehler::Grund(_))));
        gleich();
        fs::remove_dir(&w).unwrap();
        assert!(matches!(lesen(&a, "eins"), Err(Fehler::Grund(_))));
        gleich();
    }

    #[test]
    fn verbotene_ordner_stoeren_nicht() {
        let (_t, a, w) = probe();
        fs::set_permissions(w.join("Fotos/2025"), fs::Permissions::from_mode(0)).unwrap();
        let r = lesen(&a, "eins");
        fs::set_permissions(w.join("Fotos/2025"), fs::Permissions::from_mode(0o755)).unwrap();
        r.unwrap();
        assert_eq!(namen(&a, "2025", &w, false), ["Fotos/2025"]);
        assert!(!namen(&a, "haus", &w, false).contains(&"Fotos/2025/Haus.jpg".to_string()));
        // Auch viele nicht (Ordner anderer Leute auf dem NAS)
        for i in 0..UNLESBAR + 5 {
            fs::create_dir(w.join(format!("fremd{i}"))).unwrap();
        }
        let verboten = |p: &Path| match p.file_name().is_some_and(|n| n.as_bytes().starts_with(b"fremd")) {
            true => Err(io::Error::from_raw_os_error(libc::EACCES)),
            false => fs::read_dir(p),
        };
        a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &da, &verboten).unwrap();
    }

    #[test]
    fn nur_fuer_den_nutzer_und_beim_ausschalten_weg() {
        let (_t, a, w) = probe();
        lesen(&a, "eins").unwrap();
        a.einschalten("zwei", "Anderes", None).unwrap();
        let rechte = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(rechte(&a.0), 0o700);
        for e in fs::read_dir(&a.0).unwrap() {
            assert_eq!(rechte(&e.unwrap().path()), 0o600);
        }
        assert!(a.stand("eins").unwrap().1 > 5);
        a.ausschalten("eins").unwrap();
        assert!(!a.datei("eins").exists() && a.stand("eins").is_none() && a.fuer(&w).is_none());
        assert_eq!(a.liste().iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["zwei"]);
        // Wer nie etwas eingeschaltet hat, bekommt auch keinen Ordner
        let leer = Ablage(a.0.join("gibt/es/nicht"));
        leer.ausschalten("eins").unwrap();
        assert!(!leer.0.exists());
    }

    #[test]
    fn ausgeschaltet_waehrend_des_einlesens_bleibt_aus() {
        let (_t, a, _w) = probe();
        let ordner = a.0.clone();
        let r = a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| Ablage(ordner.clone()).ausschalten("eins").is_ok(), &GANZ);
        assert_eq!(r, Err(Fehler::Abgebrochen));
        assert!(!a.datei("eins").exists() && !a.datei("eins").with_extension("neu").exists());
    }

    #[test]
    fn liegt_nach_dem_verbinden_woanders() {
        let (t, a, w) = probe();
        assert_eq!(a.liegt_jetzt("eins", &w), Some(true));
        lesen(&a, "eins").unwrap();
        let neu = t.path().join("kio-fuse-XY/nas");
        assert_eq!(a.liegt_jetzt("eins", &neu), Some(false));
        assert_eq!(a.liegt_jetzt("fremd", &neu), None);
        assert_eq!(namen(&a, "strandhaus", &neu, false), ["Fotos/2026/Urlaub/Strandhaus.jpg"]);
        a.leeren("eins").unwrap();
        assert!(a.stand("eins").is_none() && a.fuer(&neu).is_none() && a.liste().len() == 1);
    }

    #[test]
    fn hoechstens_einmal_am_tag() {
        let (_t, a, _w) = probe();
        assert_eq!(a.faellig().len(), 1);
        // Auch ein misslungener Versuch zählt
        let _ = a.auffrischen_mit("eins", &AN, &AtomicUsize::new(0), &|_| false, &GANZ);
        assert_eq!(a.faellig().len(), 0);
        let setzen = |v: u64| a.aendern(|l| l[0].versucht = v).unwrap();
        setzen(jetzt() - TAG + 60);
        assert_eq!(a.faellig().len(), 0);
        setzen(jetzt() - TAG);
        assert_eq!(a.faellig().len(), 1);
        setzen(jetzt() + 1000);
        assert_eq!(a.faellig().len(), 1);
    }

    #[test]
    fn beschaedigte_datei_zaehlt_nicht() {
        let (_t, a, w) = probe();
        lesen(&a, "eins").unwrap();
        let gut = fs::read(a.datei("eins")).unwrap();
        for i in (0..gut.len()).step_by(7) {
            let mut b = gut.clone();
            b[i] ^= 0x20;
            assert!(Buch::lesen(b).is_none(), "Stelle {i}");
            assert!(Buch::lesen(gut[..i].to_vec()).is_none());
        }
        // Mit passender Prüfsumme, aber Namen, die hinausführen, oder Eltern, die es nicht gibt
        for (eltern, name) in [(0, &b".."[..]), (0, b"a/b"), (0, b""), (1, b"x"), (7, b"x")] {
            let mut s = Schreiber::neu(1);
            s.dazu(eltern, name, 0, 1, None);
            assert!(Buch::lesen(s.fertig()).is_none(), "{eltern} {name:?}");
        }
        fs::write(a.datei("eins"), &gut[..gut.len() - 1]).unwrap();
        assert!(a.suchen(&Anfrage::neu("haus").unwrap(), &w, false, 10, &AN).is_none());
    }

    #[test]
    fn akku_oder_netzteil() {
        let t = tempfile::tempdir().unwrap();
        let geraet = |name: &str, werte: &[(&str, &str)]| {
            fs::create_dir_all(t.path().join(name)).unwrap();
            for (k, v) in werte {
                fs::write(t.path().join(name).join(k), format!("{v}\n")).unwrap();
            }
        };
        assert!(!akkubetrieb_in(t.path()));
        geraet("maus", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")]);
        assert!(!akkubetrieb_in(t.path()));
        geraet("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
        geraet("AC", &[("type", "Mains"), ("online", "0")]);
        assert!(akkubetrieb_in(t.path()));
        geraet("AC", &[("online", "1")]);
        assert!(!akkubetrieb_in(t.path()));
    }

    #[test]
    fn treffer_von_gestern() {
        let (_t, _a, w) = probe();
        assert_eq!(nachsehen_mit(&w.join("Fotos/2025/Haus.jpg"), |_| panic!("ist da")), Nachgesehen::Da);
        assert_eq!(nachsehen_mit(&w.join("Fotos/weg.jpg"), |_| true), Nachgesehen::Fehlt);
        assert_eq!(nachsehen_mit(&w.join("Fotos/weg.jpg"), |_| false), Nachgesehen::NichtErreichbar);
    }

    #[test]
    fn stand_in_worten() {
        let nun = jetzt();
        assert!(stand_text(nun).starts_with("heute "));
        assert!(stand_text(nun - 86_400).starts_with("gestern ") || stand_text(nun - 86_400).starts_with("heute "));
        assert!(stand_text(nun - 10 * 86_400).contains(".20"));
    }

    /// `cargo test --release -p nex-core messen_namensbuch -- --ignored --nocapture`
    #[test]
    #[ignore = "misst nur"]
    fn messen_namensbuch() {
        crate::speicher::einrichten();
        let speicher = || {
            let s = fs::read_to_string("/proc/self/status").unwrap();
            let z = |k: &str| s.lines().find(|l| l.starts_with(k)).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024;
            (z("VmRSS"), z("VmHWM"))
        };
        let t = tempfile::tempdir().unwrap();
        let a = Ablage(t.path().join("namen"));
        a.einschalten("eins", "NAS", Some(Path::new("/nas"))).unwrap();
        let mut s = Schreiber::neu(jetzt());
        let woerter = ["Rechnung", "Urlaub", "Vertrag", "IMG", "Haus", "Protokoll", "Film", "Notizen", "Sicherung", "Musik"];
        let mut eltern = vec![0u32];
        let mut z = 7u64;
        while s.zahl < 500_000 {
            let mut wuerfel = |n: u64| { z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (z >> 33) % n };
            let e = eltern[wuerfel(eltern.len() as u64) as usize];
            for i in 0..25 {
                let name = format!("{} {} {:04}.{}", woerter[wuerfel(10) as usize], 2000 + wuerfel(27), wuerfel(10_000), ["pdf", "jpg", "docx", "mp4"][wuerfel(4) as usize]);
                let zeit = Some(1_500_000_000 + wuerfel(290_000_000) as i64);
                if i == 0 { eltern.push(s.dazu(e, name.as_bytes(), ORDNER, 0, zeit)); } else { s.dazu(e, name.as_bytes(), 0, wuerfel(50_000_000), zeit); }
            }
        }
        let zahl = s.zahl;
        fs::write(a.datei("eins"), s.fertig()).unwrap();
        println!("{zahl} Einträge, Datei {:.1} MB", fs::metadata(a.datei("eins")).unwrap().len() as f64 / 1e6);
        println!("Speicher vorher (jetzt, Spitze) {:?} MB", speicher());
        for frage in ["rechnung 2019", "haus", "art:bilder groesse:>40mb", "xyzgibtesnicht", "rechnung 2019"] {
            let beginn = std::time::Instant::now();
            let n = a.suchen(&Anfrage::neu(frage).unwrap(), Path::new("/nas"), false, 1000, &AN).unwrap().treffer.len();
            println!("„{frage}“: {n} Treffer in {:?}, danach Speicher {:?} MB", beginn.elapsed(), speicher());
        }
    }
}
