//! Fotos und Filme von Karte, Kamera oder Telefon holen: Was im Ordner `DCIM` liegt, kommt nach Aufnahmedatum sortiert in
//! einen Zielordner. Auf der Karte wird nur gelesen, nie etwas geändert oder gelöscht.
//!
//! Welche Dateien schon geholt sind, steht in `~/.local/state/nexplorer/importiert`, eine Zeile je Datei: Größe, Tab,
//! Änderungszeit (Sekunden), Tab, Name (kodiert). Dazu zählt, was am Ziel mit gleichem Namen, gleicher Größe und Zeit
//! schon liegt.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use percent_encoding::{percent_encode, AsciiSet, CONTROLS};

use crate::aufnahme::Tag;
use crate::dateiop::{self, Art, Bericht, Entscheidung, Stand, Steuerung};
use crate::{sprache, t, tf, tn};

const FOTOS: [&str; 18] = [
    "jpg", "jpeg", "jpe", "heic", "heif", "hif", "avif", "png", "tif", "tiff", "webp", "gif", "jxl", "insp", "dng", "gpr", "bmp", "jp2",
];
/// Rohdaten der Kameras (DNG steht bei den Fotos, das nehmen auch Telefone)
const RAW: [&str; 24] = [
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "raw", "rwl", "pef", "srw", "x3f", "3fr", "fff",
    "iiq", "erf", "kdc", "dcr", "mos", "mrw",
];
const FILME: [&str; 13] = ["mov", "mp4", "m4v", "avi", "mts", "m2ts", "mxf", "3gp", "mpg", "insv", "360", "wmv", "crm"];
/// Gehört zu einem Foto oder Film gleichen Namens: Bearbeitungen vom iPhone, Entwicklungseinstellungen, Tonnotizen
const BEGLEITER: [&str; 5] = ["aae", "xmp", "thm", "wav", "srt"];
/// Wo neben DCIM noch Filme liegen (Sony, AVCHD)
const FILMORDNER: [&str; 2] = ["PRIVATE/M4ROOT/CLIP", "PRIVATE/AVCHD/BDMV/STREAM"];
/// Tiefer verschachtelt keine Kamera
const TIEFE: usize = 6;
/// So viele Zeilen behält die Merkliste, die ältesten fallen weg
const MERKZEILEN: usize = 300_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sorte {
    Foto,
    Film,
    Begleiter,
}

fn sorte(name: &OsStr) -> Option<Sorte> {
    let endung = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    let e = endung.as_str();
    if FOTOS.contains(&e) || RAW.contains(&e) {
        Some(Sorte::Foto)
    } else if FILME.contains(&e) {
        Some(Sorte::Film)
    } else {
        BEGLEITER.contains(&e).then_some(Sorte::Begleiter)
    }
}

/// Eine Datei auf der Karte
#[derive(Debug, Clone, PartialEq)]
pub struct Fund {
    pub pfad: PathBuf,
    pub groesse: u64,
    pub zeit: SystemTime,
    sorte: Sorte,
    /// Der Tag, unter dem sie einsortiert wird, und ob er aus der Aufnahme kommt (sonst: das Dateidatum)
    pub tag: Tag,
    pub aus_aufnahme: bool,
}

/// Der Ordner DCIM direkt unter `ordner`, wie auch immer geschrieben. Liest den Ordner: nicht im Oberflächenthread.
pub fn dcim(ordner: &Path) -> Option<PathBuf> {
    fs::read_dir(ordner)
        .ok()?
        .flatten()
        .find(|e| e.file_name().eq_ignore_ascii_case("DCIM") && e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

/// Sucht alles, was sich importieren lässt, und sein Datum. `melden(angesehen, gefunden)` kommt zwischendurch; `None`
/// nach einem Abbruch.
pub fn suchen(wurzel: &Path, abbruch: &AtomicBool, melden: &mut dyn FnMut(usize, usize)) -> Result<Option<Vec<Fund>>, String> {
    let haupt = dcim(wurzel).ok_or(t!("Dort gibt es keinen Ordner „DCIM“ mit Fotos."))?;
    let mut funde = Vec::new();
    sammeln(&haupt, TIEFE, abbruch, &mut funde).map_err(|e| dateiop::fehlertext(&e))?;
    for o in FILMORDNER {
        let _ = sammeln(&wurzel.join(o), 1, abbruch, &mut funde);
    }
    // Gleicher Ordner, gleicher Name bis auf die Endung: ein Foto (RAW und JPEG, Live Photo samt Film, Begleiter)
    let mut zusammen: BTreeMap<(PathBuf, String), Vec<usize>> = BTreeMap::new();
    for (i, f) in funde.iter().enumerate() {
        let stamm = f.pfad.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        zusammen.entry((f.pfad.parent().unwrap_or(wurzel).to_path_buf(), stamm)).or_default().push(i);
    }
    let gesamt = funde.len();
    let mut angesehen = 0;
    let mut allein = HashSet::new();
    for mut gruppe in zusammen.into_values() {
        if abbruch.load(Ordering::Relaxed) {
            return Ok(None);
        }
        gruppe.sort_by_key(|&i| rang(&funde[i]));
        let erster = &funde[gruppe[0]];
        if erster.sorte == Sorte::Begleiter {
            // Eine Tonnotiz oder Einstellung ohne ihr Foto ist kein Foto
            allein.extend(gruppe.iter().filter(|&&i| !funde[i].pfad.extension().is_some_and(|e| e.eq_ignore_ascii_case("aae"))).copied());
        }
        let aus_datei = gruppe.iter().find_map(|&i| crate::aufnahme::datum(&funde[i].pfad, funde[i].zeit));
        let tag = aus_datei.unwrap_or_else(|| crate::serienname::ortsdatum(erster.zeit));
        for &i in &gruppe {
            funde[i].tag = tag;
            funde[i].aus_aufnahme = aus_datei.is_some();
        }
        angesehen += gruppe.len();
        melden(angesehen, gesamt);
    }
    let mut i = 0;
    funde.retain(|_| {
        i += 1;
        !allein.contains(&(i - 1))
    });
    funde.sort_by(|a, b| (a.tag, &a.pfad).cmp(&(b.tag, &b.pfad)));
    Ok(Some(funde))
}

/// In welcher Reihenfolge nach dem Datum gesehen wird: fertiges Bild, Rohdaten, Film
fn rang(f: &Fund) -> u8 {
    let raw = f.pfad.extension().and_then(OsStr::to_str).is_some_and(|e| RAW.contains(&e.to_ascii_lowercase().as_str()));
    match f.sorte {
        Sorte::Foto if !raw => 0,
        Sorte::Foto => 1,
        Sorte::Film => 2,
        Sorte::Begleiter => 3,
    }
}

fn sammeln(ordner: &Path, tiefe: usize, abbruch: &AtomicBool, aus: &mut Vec<Fund>) -> io::Result<()> {
    for e in fs::read_dir(ordner)? {
        if abbruch.load(Ordering::Relaxed) {
            return Ok(());
        }
        let e = e?;
        let name = e.file_name();
        // „._IMG_1.JPG“ legt macOS dazu, „.Trashes“ und Ähnliches geht niemanden etwas an
        if name.as_bytes().starts_with(b".") {
            continue;
        }
        let art = e.file_type()?;
        if art.is_dir() {
            if tiefe > 1 {
                sammeln(&e.path(), tiefe - 1, abbruch, aus)?;
            }
        } else if art.is_file() {
            let Some(sorte) = sorte(&name) else { continue };
            let m = e.metadata()?;
            // Leere Dateien hinterlassen Kameras nach einem leeren Akku
            if m.len() > 0 {
                let zeit = m.modified().unwrap_or(UNIX_EPOCH);
                aus.push(Fund { pfad: e.path(), groesse: m.len(), zeit, sorte, tag: (1970, 1, 1), aus_aufnahme: false });
            }
        }
    }
    Ok(())
}

// ---- Wohin ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ordnung {
    /// „2026/2026-12-22“
    #[default]
    TagImJahr,
    /// „2026-12-22“
    Tag,
    /// „2026/2026-12“
    Monat,
    /// Alles direkt in den Zielordner
    Keine,
}

impl Ordnung {
    pub fn aus(kennung: &str) -> Ordnung {
        match kennung {
            "tag" => Ordnung::Tag,
            "monat" => Ordnung::Monat,
            "keine" => Ordnung::Keine,
            _ => Ordnung::TagImJahr,
        }
    }

    /// Der Ordner unter dem Ziel; leer: das Ziel selbst
    pub fn ordner(self, (j, m, t): Tag) -> PathBuf {
        PathBuf::from(match self {
            Ordnung::TagImJahr => format!("{j:04}/{j:04}-{m:02}-{t:02}"),
            Ordnung::Tag => format!("{j:04}-{m:02}-{t:02}"),
            Ordnung::Monat => format!("{j:04}/{j:04}-{m:02}"),
            Ordnung::Keine => String::new(),
        })
    }
}

/// Eine Datei auf dem Weg: `ordner` unter dem Ziel
#[derive(Debug, Clone, PartialEq)]
pub struct Posten {
    pub quelle: PathBuf,
    pub ordner: PathBuf,
    pub merk: Merk,
}

/// Was der Import tun wird
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub posten: Vec<Posten>,
    pub bytes: u64,
    pub fotos: usize,
    pub filme: usize,
    /// Schon einmal geholt oder am Ziel schon da
    pub bekannt: usize,
    /// Davon ohne Aufnahmedatum: einsortiert nach dem Datum der Datei
    pub ohne_datum: usize,
    /// Je Ordner unter dem Ziel, wie viele Dateien
    pub ordner: Vec<(PathBuf, usize)>,
}

/// Stellt zusammen, was zu holen ist. `nur_neues`: was in der Merkliste steht oder am Ziel schon liegt, bleibt weg.
/// Liest am Ziel: nicht im Oberflächenthread.
pub fn planen(funde: &[Fund], ziel: &Path, ordnung: Ordnung, nur_neues: bool, liste: &Merkliste) -> Plan {
    let mut plan = Plan::default();
    let mut ordner: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for f in funde {
        let merk = Merk::von(f);
        let unter = ordnung.ordner(f.tag);
        if nur_neues && (liste.kennt(&merk) || schon_da(&ziel.join(&unter), &merk)) {
            plan.bekannt += 1;
            continue;
        }
        match f.sorte {
            Sorte::Foto => plan.fotos += 1,
            Sorte::Film => plan.filme += 1,
            Sorte::Begleiter => {}
        }
        plan.bytes += f.groesse;
        plan.ohne_datum += usize::from(!f.aus_aufnahme);
        *ordner.entry(unter.clone()).or_default() += 1;
        plan.posten.push(Posten { quelle: f.pfad.clone(), ordner: unter, merk });
    }
    plan.ordner = ordner.into_iter().collect();
    plan
}

fn schon_da(ordner: &Path, merk: &Merk) -> bool {
    fs::symlink_metadata(ordner.join(OsStr::from_bytes(&merk.name)))
        .is_ok_and(|m| m.is_file() && m.len() == merk.groesse && m.modified().is_ok_and(|z| gleiche_zeit(sekunden(z), merk.zeit)))
}

// ---- Die Merkliste ----

/// Woran sich eine Datei wiedererkennen lässt, auch wenn die Karte inzwischen neu formatiert ist
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Merk {
    name: Vec<u8>,
    groesse: u64,
    zeit: i64,
}

fn sekunden(zeit: SystemTime) -> i64 {
    match zeit.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

/// FAT merkt sich zwei Sekunden genau und Ortszeit: Nach der Zeitumstellung oder in einer anderen Zeitzone ist dieselbe
/// Datei um ganze Viertelstunden verschoben
fn gleiche_zeit(a: i64, b: i64) -> bool {
    let d = (a - b).abs();
    d <= 14 * 3600 + 2 && (d % 900 <= 2 || d % 900 >= 898)
}

impl Merk {
    fn von(f: &Fund) -> Merk {
        Merk { name: f.pfad.file_name().unwrap_or_default().as_bytes().to_vec(), groesse: f.groesse, zeit: sekunden(f.zeit) }
    }

    fn zeile(&self) -> String {
        // Nur, was die Zeile stört
        const STOERT: &AsciiSet = &CONTROLS.add(b'%');
        format!("{}\t{}\t{}\n", self.groesse, self.zeit, percent_encode(&self.name, STOERT))
    }

    fn aus_zeile(zeile: &str) -> Option<Merk> {
        let mut t = zeile.splitn(3, '\t');
        let (groesse, zeit) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
        Some(Merk { name: percent_encoding::percent_decode_str(t.next()?).collect(), groesse, zeit })
    }
}

#[derive(Debug, Default)]
pub struct Merkliste(HashMap<(Vec<u8>, u64), Vec<i64>>);

impl Merkliste {
    pub fn lesen(datei: &Path) -> Merkliste {
        let mut liste = Merkliste::default();
        for m in fs::read(datei).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default().lines().filter_map(Merk::aus_zeile) {
            liste.0.entry((m.name, m.groesse)).or_default().push(m.zeit);
        }
        liste
    }

    fn kennt(&self, m: &Merk) -> bool {
        self.0.get(&(m.name.clone(), m.groesse)).is_some_and(|z| z.iter().any(|&z| gleiche_zeit(z, m.zeit)))
    }
}

/// Wo die Merkliste liegt
pub fn merkdatei() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer").join("importiert"))
}

/// Zwei Fenster zugleich sollen sich nicht gegenseitig überschreiben
static LISTE: Mutex<()> = Mutex::new(());

/// Trägt `dazu` ein und streicht `weg`
fn merken(datei: &Path, dazu: &[Merk], weg: &[Merk]) -> io::Result<()> {
    if dazu.is_empty() && weg.is_empty() {
        return Ok(());
    }
    let _allein = LISTE.lock().unwrap_or_else(|e| e.into_inner());
    let weg: HashSet<&Merk> = weg.iter().collect();
    let alt = match fs::read(datei) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut alle: Vec<Merk> = alt.lines().filter_map(Merk::aus_zeile).filter(|m| !weg.contains(m)).collect();
    let da: HashSet<Merk> = alle.iter().cloned().collect();
    alle.extend(dazu.iter().filter(|m| !da.contains(m)).cloned());
    let ab = alle.len().saturating_sub(MERKZEILEN);
    let text: String = alle[ab..].iter().map(Merk::zeile).collect();
    fs::create_dir_all(datei.parent().unwrap_or(Path::new("/")))?;
    let neu = datei.with_extension("neu");
    fs::write(&neu, text)?;
    fs::rename(&neu, datei)
}

// ---- Holen ----

/// Was geschehen ist, zum Rückgängigmachen
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Geholt {
    /// Je Kopie ihr Ort und was dafür in der Merkliste steht
    pub kopien: Vec<(PathBuf, Merk)>,
    /// Ordner, die dafür entstanden, die äußeren zuerst
    pub ordner: Vec<PathBuf>,
}

/// Holt alles aus `posten` nach `ziel`, jede Kopie zurückgelesen und verglichen. `wurzel`: die Karte.
pub fn ausfuehren(
    wurzel: &Path,
    ziel: &Path,
    posten: &[Posten],
    merkdatei: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> (Bericht, Geholt) {
    steuerung.nachpruefen.store(true, Ordering::Relaxed);
    // RAW und JPEG bekommen dieselbe Nummer, auch wenn nur eines auf einen vergebenen Namen trifft
    steuerung.fotos.store(true, Ordering::Relaxed);
    let mut bericht = Bericht::default();
    let mut geholt = Geholt::default();
    let scheitern = |mut b: Bericht, text: String| {
        b.fehler.push(text);
        b
    };
    if auf_der_karte(ziel, wurzel) {
        let text = t!("Der Zielordner liegt auf dem Gerät selbst. Bitte einen anderen wählen.");
        return (scheitern(bericht, text.into()), geholt);
    }
    if let Err(e) = ordner_anlegen(ziel, &mut geholt.ordner) {
        let text = tf!("Der Zielordner lässt sich nicht anlegen: {}", dateiop::fehlertext(&e));
        return (scheitern(bericht, text), geholt);
    }
    let bytes: u64 = posten.iter().map(|p| p.merk.groesse).sum();
    if let Some(l) = crate::laufwerk::von(ziel).filter(|l| l.gesamt > 0 && l.frei < bytes) {
        aufraeumen(&mut geholt);
        let text = tf!("Am Ziel ist zu wenig Platz: Gebraucht werden {}, frei sind {}.",
                           groesse_text(bytes), groesse_text(l.frei));
        return (scheitern(bericht, text), geholt);
    }

    let mut je_ordner: BTreeMap<&Path, Vec<&Posten>> = BTreeMap::new();
    for p in posten {
        je_ordner.entry(&p.ordner).or_default().push(p);
    }
    let gesamt = bytes * steuerung.faktor();
    let (mut bytes, mut dateien) = (0, 0);
    let mut offen = posten.len();
    for (unter, gruppe) in je_ordner {
        if bericht.abgebrochen {
            break;
        }
        let ordner = ziel.join(unter);
        if let Err(e) = ordner_anlegen(&ordner, &mut geholt.ordner) {
            let grund = dateiop::fehlertext(&e);
            bericht.fehler.push(tf!("Der Ordner „{}“ lässt sich nicht anlegen: {}", unter.display(), grund));
            offen -= gruppe.len();
            continue;
        }
        let quellen: Vec<PathBuf> = gruppe.iter().map(|p| p.quelle.clone()).collect();
        let merke: HashMap<&Path, &Merk> = gruppe.iter().map(|p| (p.quelle.as_path(), &p.merk)).collect();
        let mut letzter = (0, 0);
        let b = dateiop::uebertragen_mit(&quellen, &ordner, Art::Kopieren, steuerung, &mut |s| {
            letzter = (s.bytes, s.dateien);
            melden(&Stand { bytes: bytes + s.bytes, dateien: dateien + s.dateien, gesamt, dateien_gesamt: posten.len() as u64, ..s.clone() });
        }, &mut |k| {
            // Derselbe Name am selben Tag: dasselbe Foto bleibt einmal da, ein anderes bekommt eine Nummer
            if !k.verschieden {
                (Entscheidung::GleicheUeberspringen, false)
            } else if zum_foto(&quellen, k.quelle).all(|q| mit_nummer_da(q, &ordner.join(q.file_name().unwrap_or_default()))) {
                (Entscheidung::Ueberspringen, false)
            } else {
                (Entscheidung::BeideBehalten, false)
            }
        });
        bytes += letzter.0;
        dateien += letzter.1;
        let neu: Vec<(PathBuf, Merk)> = b
            .quellen
            .iter()
            .zip(&b.ziele)
            .filter_map(|(q, z)| Some((z.clone(), (*merke.get(q.as_path())?).clone())))
            .collect();
        offen -= neu.len() + b.uebergangen.len();
        // Gleich nach jedem Ordner, damit nach einem Absturz nichts doppelt kommt
        let dazu: Vec<Merk> = neu.iter().map(|n| n.1.clone()).chain(b.uebergangen.iter().filter_map(|q| merke.get(q.as_path()).map(|m| (*m).clone()))).collect();
        if let Some(e) = merkdatei.and_then(|d| merken(d, &dazu, &[]).err()) {
            eprintln!("Merkliste für importierte Fotos: {e}");
        }
        geholt.kopien.extend(neu);
        // Karte gezogen, Kabel ab: ein Satz statt einer Meldung je Datei
        let weg = !b.fehler.is_empty() && dcim(wurzel).is_none();
        if weg {
            bericht.anhaengen(Bericht { fehler: Vec::new(), ..b });
            bericht.fehler.push(tn!(
                offen,
                "Das Gerät ist nicht mehr da, 1 Datei fehlt noch. Beim nächsten Mal holt nexplorer nur diese.|\
                 Das Gerät ist nicht mehr da, {n} Dateien fehlen noch. Beim nächsten Mal holt nexplorer nur diese."
            ));
            break;
        }
        bericht.anhaengen(b);
    }
    aufraeumen(&mut geholt);
    (bericht, geholt)
}

/// `datei` und was in `quellen` zum selben Foto gehört
fn zum_foto<'a>(quellen: &'a [PathBuf], datei: &'a Path) -> impl Iterator<Item = &'a PathBuf> {
    quellen.iter().filter(move |q| q.parent() == datei.parent() && q.file_stem() == datei.file_stem())
}

/// Liegt dasselbe Foto schon mit einer Nummer da („IMG_1 (2).JPG“), weil es neben einem anderen gleichen Namens steht?
fn mit_nummer_da(quelle: &Path, ziel: &Path) -> bool {
    let (stamm, endung) = (ziel.file_stem().unwrap_or_default(), ziel.extension());
    (2..100)
        .map(|n| {
            let mut name = stamm.to_os_string();
            name.push(format!(" ({n})"));
            if let Some(e) = endung {
                name.push(".");
                name.push(e);
            }
            ziel.with_file_name(name)
        })
        .take_while(|p| p.exists())
        .any(|p| dateiop::gleicher_inhalt(quelle, &p))
}

/// „3,2 GiB“
fn groesse_text(bytes: u64) -> String {
    let (wert, einheit) = match bytes {
        b if b >= 1 << 30 => (b as f64 / (1u64 << 30) as f64, "GiB"),
        b => (b as f64 / (1 << 20) as f64, "MiB"),
    };
    format!("{} {einheit}", sprache::dezimal(wert, 1))
}

/// Liegt `ziel` auf der Karte? Auch über eine Verknüpfung, und auch, wenn es den Ordner noch nicht gibt
pub fn auf_der_karte(ziel: &Path, wurzel: &Path) -> bool {
    let echt = ziel.ancestors().find_map(|o| fs::canonicalize(o).ok());
    ziel.starts_with(wurzel) || fs::canonicalize(wurzel).is_ok_and(|w| echt.is_some_and(|z| z.starts_with(w)))
}

/// Legt `ordner` samt fehlenden darüber an und merkt sich, welche entstanden
fn ordner_anlegen(ordner: &Path, neu: &mut Vec<PathBuf>) -> io::Result<()> {
    let fehlend: Vec<&Path> = ordner.ancestors().take_while(|o| !o.exists()).collect();
    for o in fehlend.into_iter().rev() {
        match fs::create_dir(o) {
            Ok(()) => neu.push(o.to_path_buf()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Selbst angelegte Ordner, die leer blieben, wieder weg (`remove_dir` nimmt nur leere)
fn aufraeumen(g: &mut Geholt) {
    let mut da = std::mem::take(&mut g.ordner);
    while let Some(o) = da.pop() {
        if fs::remove_dir(&o).is_err() && o.exists() {
            g.ordner.insert(0, o);
        }
    }
}

/// Nimmt einen Import zurück: die Kopien in den Papierkorb, leere neue Ordner weg, aus der Merkliste gestrichen. Gibt den
/// Bericht und zurück, was nicht ging.
pub fn zurueck(
    geholt: &Geholt,
    merkdatei: Option<&Path>,
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> (Bericht, Option<Geholt>) {
    let da = |p: &Path| fs::symlink_metadata(p).is_ok();
    // Was inzwischen gelöscht oder verschoben ist, gilt als geholt: Es stehen zu lassen ist Sache dessen, der es tat
    let pfade: Vec<PathBuf> = geholt.kopien.iter().map(|k| k.0.clone()).filter(|p| da(p)).collect();
    let bericht = dateiop::weglegen_in(&pfade, heim, steuerung, melden);
    let (rest, weg): (Vec<_>, Vec<_>) = geholt.kopien.iter().filter(|k| pfade.contains(&k.0)).cloned().partition(|k| da(&k.0));
    if let Some(d) = merkdatei {
        let _ = merken(d, &[], &weg.into_iter().map(|k| k.1).collect::<Vec<_>>());
    }
    let mut uebrig = Geholt { kopien: rest, ordner: geholt.ordner.clone() };
    aufraeumen(&mut uebrig);
    let rest = (!uebrig.kopien.is_empty()).then_some(uebrig);
    (bericht, rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aufnahme::tests::{film, jpeg, tiff};
    use std::time::Duration;

    const MITTAG: u64 = 1_717_243_200; // 01.06.2024 12:00 Weltzeit

    fn legen(p: &Path, inhalt: &[u8], zeit: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, inhalt).unwrap();
        fs::File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(zeit)).unwrap();
    }

    /// Eine Karte, wie sie Kamera und iPhone füllen
    fn karte(k: &Path) {
        let jahre_spaeter = MITTAG + 700 * 86400;
        legen(&k.join("DCIM/100CANON/IMG_0001.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), MITTAG);
        legen(&k.join("DCIM/100CANON/IMG_0001.CR2"), b"Rohdaten ohne lesbares Datum", jahre_spaeter);
        legen(&k.join("DCIM/100CANON/IMG_0001.xmp"), b"Einstellungen", jahre_spaeter);
        legen(&k.join("DCIM/100CANON/IMG_0002.JPG"), b"kein Datum", MITTAG);
        legen(&k.join("DCIM/100CANON/WAV_9.WAV"), b"Ton ohne Foto", MITTAG);
        legen(&k.join("DCIM/100CANON/leer.JPG"), b"", MITTAG);
        legen(&k.join("DCIM/100CANON/._IMG_0001.JPG"), b"macOS", MITTAG);
        legen(&k.join("DCIM/100CANON/INDEX.CTG"), b"Verzeichnis", MITTAG);
        // Anderer Ordner, gleicher Name, anderes Foto am selben Tag
        legen(&k.join("DCIM/101APPLE/IMG_0001.JPG"), &jpeg("2024:05:31 18:00:00", b"zwei"), MITTAG);
        // Live Photo: der Film gehört zum Foto, auch wenn er ein anderes Datum nennt
        legen(&k.join("DCIM/101APPLE/IMG_7.JPG"), &jpeg("2024:06:01 23:59:00", b"live"), MITTAG);
        legen(&k.join("DCIM/101APPLE/IMG_7.MOV"), &film(MITTAG + 5 * 86400, true), MITTAG);
        legen(&k.join("DCIM/101APPLE/IMG_7.AAE"), b"<plist/>", jahre_spaeter);
        legen(&k.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), &film(MITTAG, false), jahre_spaeter);
        legen(&k.join("MISC/AUTPRINT.JPG"), b"nicht in DCIM", MITTAG);
    }

    fn alle(o: &Path) -> Vec<String> {
        fn hinein(o: &Path, oben: &Path, aus: &mut Vec<String>) {
            for e in fs::read_dir(o).unwrap().flatten() {
                if e.path().is_dir() {
                    hinein(&e.path(), oben, aus);
                } else {
                    aus.push(e.path().strip_prefix(oben).unwrap().display().to_string());
                }
            }
        }
        let mut aus = Vec::new();
        if o.exists() {
            hinein(o, o, &mut aus);
        }
        aus.sort();
        aus
    }

    fn finden(k: &Path) -> Vec<Fund> {
        suchen(k, &AtomicBool::new(false), &mut |_, _| {}).unwrap().unwrap()
    }

    fn still(_: &Stand) {}

    #[test]
    fn raw_und_jpeg_bekommen_den_tag_des_jpeg() {
        let t = tempfile::tempdir().unwrap();
        legen(&t.path().join("DCIM/A.CR2"), &tiff("2023:01:02 10:00:00", true, b"*\0"), MITTAG);
        legen(&t.path().join("DCIM/A.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), MITTAG);
        legen(&t.path().join("DCIM/B.CR2"), &tiff("2023:01:02 10:00:00", true, b"*\0"), MITTAG);
        let tage: Vec<i32> = finden(t.path()).iter().map(|f| f.tag.0).collect();
        assert_eq!(tage, [2023, 2024, 2024]);
    }

    #[test]
    fn importieren_und_zurueck() {
        let t = tempfile::tempdir().unwrap();
        let (k, z, liste, heim) = (t.path().join("karte"), t.path().join("Bilder/Kamera"), t.path().join("s/importiert"), t.path().join("korb"));
        karte(&k);
        let vorher = alle(&k);
        let funde = finden(&k);
        assert_eq!(funde.len(), 9);
        let plan = planen(&funde, &z, Ordnung::TagImJahr, true, &Merkliste::lesen(&liste));
        assert_eq!((plan.fotos, plan.filme, plan.bekannt, plan.ohne_datum), (5, 2, 0, 1));
        assert_eq!(plan.bytes, funde.iter().map(|f| f.groesse).sum::<u64>());

        let st = Steuerung::default();
        let mut letzter = Stand::default();
        let (b, geholt) = ausfuehren(&k, &z, &plan.posten, Some(&liste), &st, &mut |s| letzter = s.clone());
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(st.pruefen(), "jede Kopie wird nachgeprüft");
        assert_eq!((letzter.bytes, letzter.dateien_gesamt), (letzter.gesamt, 9));
        let soll = [
            "2024/2024-05-31/IMG_0001 (2).JPG", "2024/2024-05-31/IMG_0001.CR2", "2024/2024-05-31/IMG_0001.JPG",
            "2024/2024-05-31/IMG_0001.xmp", "2024/2024-06-01/C0001.MP4", "2024/2024-06-01/IMG_0002.JPG",
            "2024/2024-06-01/IMG_7.AAE", "2024/2024-06-01/IMG_7.JPG", "2024/2024-06-01/IMG_7.MOV",
        ];
        assert_eq!(alle(&z), soll);
        assert_eq!(fs::metadata(z.join("2024/2024-06-01/IMG_7.JPG")).unwrap().modified().unwrap(), UNIX_EPOCH + Duration::from_secs(MITTAG));
        assert_eq!(alle(&k), vorher, "auf der Karte ändert sich nichts");

        // Noch einmal: nichts Neues, auch wenn die Bilder längst woanders liegen
        let plan = |ziel: &Path, neu| planen(&funde, ziel, Ordnung::TagImJahr, neu, &Merkliste::lesen(&liste));
        assert_eq!((plan(&t.path().join("anderswo"), true).bekannt, plan(&z, true).posten.len()), (9, 0));
        // Auf Wunsch alles: Gleiches am Ziel kommt trotzdem nicht doppelt
        let (b, nichts) = ausfuehren(&k, &z, &plan(&z, false).posten, Some(&liste), &Steuerung::default(), &mut still);
        assert_eq!((b.fehler.len(), nichts), (0, Geholt::default()));

        // Rückgängig: weg, auch die neuen Ordner, und beim nächsten Mal wieder neu; eigenes daneben bleibt
        fs::write(z.join("2024/eigenes.txt"), "bleibt").unwrap();
        let (b, rest) = zurueck(&geholt, Some(&liste), Some(&heim), &Steuerung::default(), &mut still);
        assert!(b.fehler.is_empty() && rest.is_none());
        assert_eq!(b.weggelegt.len(), 9);
        assert_eq!(alle(&z), ["2024/eigenes.txt"]);
        assert!(!z.join("2024/2024-05-31").exists());
        assert_eq!(plan(&z, true).posten.len(), 9);
    }

    /// Zwei Kameras, am selben Tag dieselbe Nummer: Das RAW der zweiten darf nicht neben dem JPEG der ersten landen
    #[test]
    fn raw_bekommt_die_nummer_seines_jpeg() {
        let t = tempfile::tempdir().unwrap();
        let (k, z) = (t.path().join("karte"), t.path().join("z"));
        legen(&k.join("DCIM/100A/IMG_1.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), MITTAG);
        legen(&k.join("DCIM/101B/IMG_1.JPG"), &jpeg("2024:05:31 11:00:00", b"zwei"), MITTAG);
        legen(&k.join("DCIM/101B/IMG_1.CR2"), b"Rohdaten", MITTAG);
        let holen = || {
            let plan = planen(&finden(&k), &z, Ordnung::Keine, false, &Merkliste::default());
            let (b, geholt) = ausfuehren(&k, &z, &plan.posten, None, &Steuerung::default(), &mut still);
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            geholt.kopien.len()
        };
        assert_eq!((holen(), alle(&z)), (3, ["IMG_1 (2).CR2", "IMG_1 (2).JPG", "IMG_1.JPG"].map(String::from).to_vec()));
        assert_eq!((holen(), alle(&z).len()), (0, 3), "nichts doppelt");
        // Fehlt das RAW, gilt das Foto nicht als geholt
        fs::remove_file(z.join("IMG_1 (2).CR2")).unwrap();
        assert!(holen() > 0 && alle(&z).iter().any(|n| n.ends_with("CR2")), "{:?}", alle(&z));
    }

    #[test]
    fn ohne_merkliste_zaehlt_das_ziel() {
        let t = tempfile::tempdir().unwrap();
        let (k, z) = (t.path().join("karte"), t.path().join("z"));
        legen(&k.join("dcim/A.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), MITTAG);
        // Eine Stunde verschoben: nach der Zeitumstellung liest sich FAT so
        legen(&z.join("2024-05-31/A.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), MITTAG + 3601);
        let funde = finden(&k);
        let bekannt = |zeit| {
            legen(&z.join("2024-05-31/A.JPG"), &jpeg("2024:05:31 10:00:00", b"eins"), zeit);
            planen(&funde, &z, Ordnung::Tag, true, &Merkliste::default()).bekannt
        };
        assert_eq!([bekannt(MITTAG + 3601), bekannt(MITTAG + 60), bekannt(MITTAG + 86400)], [1, 0, 0]);
        assert_eq!(planen(&funde, &z, Ordnung::Keine, true, &Merkliste::default()).ordner, [(PathBuf::new(), 1)]);
        assert_eq!(Ordnung::Monat.ordner((2024, 5, 1)), Path::new("2024/2024-05"));
    }

    #[test]
    fn karte_weg_und_falsches_ziel() {
        let t = tempfile::tempdir().unwrap();
        let (k, z, liste) = (t.path().join("karte"), t.path().join("z"), t.path().join("importiert"));
        karte(&k);
        let plan = planen(&finden(&k), &z, Ordnung::Tag, true, &Merkliste::default());
        for falsch in [k.join("DCIM/neu"), k.join("Import")] {
            let (b, g) = ausfuehren(&k, &falsch, &plan.posten, Some(&liste), &Steuerung::default(), &mut still);
            assert!(b.fehler.len() == 1 && g == Geholt::default() && !falsch.exists());
        }
        std::os::unix::fs::symlink(&k, t.path().join("link")).unwrap();
        let (b, _) = ausfuehren(&k, &t.path().join("link/Import"), &plan.posten, None, &Steuerung::default(), &mut still);
        assert!(b.fehler.len() == 1 && !k.join("Import").exists());

        // Mitten im Import abgezogen: ein Satz, das Geholte zählt, der Rest kommt beim nächsten Mal
        let weg = t.path().join("abgezogen");
        let mut einmal = true;
        let (b, g) = ausfuehren(&k, &z, &plan.posten, Some(&liste), &Steuerung::default(), &mut |s| {
            if s.dateien >= 5 && std::mem::take(&mut einmal) {
                fs::rename(&k, &weg).unwrap();
            }
        });
        assert_eq!(b.fehler.len(), 1, "{:?}", b.fehler);
        assert!(b.fehler[0].contains("nicht mehr da") && b.fehler[0].contains(&format!("{} Datei", 9 - g.kopien.len())), "{:?}", b.fehler);
        assert_eq!(alle(&z).len(), g.kopien.len(), "keine halben Dateien");
        fs::rename(&weg, &k).unwrap();
        let rest = planen(&finden(&k), &z, Ordnung::Tag, true, &Merkliste::lesen(&liste));
        assert_eq!(rest.posten.len(), 9 - g.kopien.len());
    }

    #[test]
    fn merkliste_mit_seltsamen_namen() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("neu/importiert");
        let m = |name: &[u8]| Merk { name: name.to_vec(), groesse: 5, zeit: 100 };
        let namen: [&[u8]; 4] = [b"a\tb.jpg", b"zwei\nZeilen", b"100%25.jpg", b"\xff\xfe.jpg"];
        merken(&d, &namen.map(m), &[]).unwrap();
        merken(&d, &[m(namen[0])], &[m(namen[1])]).unwrap();
        let l = Merkliste::lesen(&d);
        assert_eq!(namen.map(|n| l.kennt(&m(n))), [true, false, true, true]);
        assert_eq!(fs::read_to_string(&d).unwrap().lines().count(), 3);
        fs::write(&d, b"Unsinn\n5\tx\ty\n\xff\n5\t100\ta.jpg\n").unwrap();
        assert!(Merkliste::lesen(&d).kennt(&m(b"a.jpg")));
    }
}
