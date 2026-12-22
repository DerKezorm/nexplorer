//! Aufräumen: hilft, Platz zu schaffen. Ein Gang durch den Persönlichen Ordner (und selbst gewählte Ordner) sammelt
//! die größten Dateien, was lange nicht benutzt wurde, alte Downloads, Erzeugbares (`node_modules`, `target` …), eine
//! Statistik nach Art und die Kandidaten für Duplikate (die prüft `duplikate.rs` erst auf Wunsch).
//!
//! **Was nicht angeschaut wird**, damit nie etwas vorgeschlagen wird, das Programme oder das System brauchen:
//! - nie `/` als Ganzes und keine Systemordner (`/usr`, `/etc`, `/var` …), nur der Persönliche Ordner, Ordner darin
//!   und Ordner auf eigenen Laufwerken;
//! - versteckte Ordner und Dateien (`.config`, `.local`, `.mozilla`, `.ssh`, `.gnupg`, `.git` …), außer denen, die als
//!   Erzeugbares erkannt sind (`.cache`, `.venv` mit `pyvenv.cfg`, Python-Caches);
//! - Ordner, die einem Programm gehören (Steam-Bibliothek, Mailordner, Snap, virtuelle Maschinen): die werden nur mit
//!   ihrer Größe genannt, nie zum Löschen vorgeschlagen; ebenso Abbilder virtueller Maschinen (`.qcow2`, `.vdi` …);
//! - andere Dateisysteme, die darin eingehängt sind, und Netzlaufwerke samt kio-fuse: Netzpfade werden nicht einmal
//!   angefasst (siehe `netz.rs`), ein gewählter Ordner im Netz wird abgelehnt.
//!
//! Verknüpfungen wird nie gefolgt, harte Verknüpfungen zählen einmal.
//!
//! „Lange nicht benutzt“ nimmt das jüngere von Zugriff (atime) und Änderung (mtime) und dazu die Liste „Zuletzt
//! verwendet“ (`recently-used.xbel`). Die Zugriffszeit allein taugt nicht: mit `relatime` (Standard unter Linux) wird
//! sie höchstens einmal am Tag und nur nach einer Änderung nachgeführt, mit `noatime` gar nicht.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::duplikate::Kandidat;
use crate::netz::{self, Einhaengung};
use crate::statistik::{art_von, Posten, ARTEN};
use crate::suche::falten;
use crate::{t, tf};

/// Wie lange nicht benutzt: etwa ein halbes Jahr, ein Jahr, zwei Jahre (in Tagen)
pub const SCHWELLEN_TAGE: [u64; 3] = [182, 365, 730];
/// Downloads gelten nach so vielen Tagen ohne Benutzung als alt
pub const DOWNLOADS_TAGE: u64 = 90;
/// So viele Dateien nennt jede Liste höchstens (die größten)
pub const LISTE: usize = 300;
/// Kleinere Dateien kommen für Duplikate nicht in Frage: da ist kaum etwas zu gewinnen, aber viel zu lesen
pub const DUPLIKATE_AB: u64 = 64 * 1024;

/// Ordner des Systems; darin wird nicht gesucht (außer der Persönliche Ordner liegt darin, wie /var/home)
const SYSTEMORDNER: [&str; 18] = [
    "/bin", "/boot", "/dev", "/efi", "/etc", "/lib", "/lib32", "/lib64", "/opt", "/proc", "/root", "/run", "/sbin",
    "/srv", "/sys", "/tmp", "/usr", "/var",
];
/// Darin hängen Laufwerke ein, die einem selbst gehören (USB-Platten, zweite Platte)
const EIGENE_LAUFWERKE: [&str; 3] = ["/run/media", "/media", "/mnt"];

/// Daneben steht ein Projekt, dessen `build` oder `dist` erzeugt ist
const PROJEKTDATEIEN: [&str; 12] = [
    "package.json", "pyproject.toml", "setup.py", "setup.cfg", "CMakeLists.txt", "meson.build", "build.gradle",
    "build.gradle.kts", "settings.gradle", "settings.gradle.kts", "pom.xml", "Cargo.toml",
];

/// Abbilder virtueller Maschinen: nur nennen
const VM_ENDUNGEN: [&str; 6] = ["qcow2", "qcow", "vdi", "vmdk", "vhd", "vhdx"];

/// Was sich neu erzeugen lässt
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Erzeugbar {
    NodeModules,
    RustTarget,
    PythonCache,
    Zwischenspeicher,
    PythonUmgebung,
    Ausgabe,
}

impl Erzeugbar {
    /// Für die Oberfläche
    pub fn name(self) -> &'static str {
        match self {
            Erzeugbar::NodeModules => t!("Node.js-Pakete"),
            Erzeugbar::RustTarget => t!("Rust-Build"),
            Erzeugbar::PythonCache => t!("Python-Cache"),
            Erzeugbar::Zwischenspeicher => t!("Zwischenspeicher"),
            Erzeugbar::PythonUmgebung => t!("Python-Umgebung"),
            Erzeugbar::Ausgabe => t!("Build-Ausgabe"),
        }
    }

    /// Wie es wieder entsteht
    pub fn wie_neu(self) -> &'static str {
        match self {
            Erzeugbar::NodeModules => t!("npm install (oder pnpm, yarn) legt es wieder an"),
            Erzeugbar::RustTarget => t!("cargo build legt es wieder an"),
            Erzeugbar::PythonCache => t!("Python legt es beim nächsten Lauf wieder an"),
            Erzeugbar::Zwischenspeicher => t!("das Programm legt es bei Bedarf wieder an; vorher am besten schließen"),
            Erzeugbar::PythonUmgebung => t!("neu anlegen, etwa mit uv sync oder pip install -r requirements.txt"),
            Erzeugbar::Ausgabe => t!("entsteht beim nächsten Bauen wieder"),
        }
    }

    pub fn kennung(self) -> &'static str {
        match self {
            Erzeugbar::NodeModules => "node",
            Erzeugbar::RustTarget => "rust",
            Erzeugbar::PythonCache => "pycache",
            Erzeugbar::Zwischenspeicher => "cache",
            Erzeugbar::PythonUmgebung => "venv",
            Erzeugbar::Ausgabe => "build",
        }
    }
}

/// Eine Datei in einer der Listen. Zeiten in Sekunden seit 1970; `benutzt` ist das Jüngste aus Zugriff, Änderung
/// und „Zuletzt verwendet“.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Datei {
    pub bytes: u64,
    pub pfad: PathBuf,
    pub geaendert: i64,
    pub benutzt: i64,
}

/// Eine Liste: alle, die dazugehören (Bytes, Anzahl), und davon die größten
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Auswahl {
    pub bytes: u64,
    pub dateien: usize,
    /// Die größten, die größte zuerst, höchstens `LISTE`
    pub liste: Vec<Datei>,
}

/// Sammelt eine `Auswahl`, ohne mehr als `LISTE` Dateien zu halten
#[derive(Default)]
struct Bestenliste {
    bytes: u64,
    dateien: usize,
    haufen: BinaryHeap<Reverse<Datei>>,
}

impl Bestenliste {
    fn dazu(&mut self, d: &Datei) {
        self.bytes += d.bytes;
        self.dateien += 1;
        if self.haufen.len() < LISTE {
            self.haufen.push(Reverse(d.clone()));
        } else if self.haufen.peek().is_some_and(|Reverse(kleinste)| d > kleinste) {
            self.haufen.pop();
            self.haufen.push(Reverse(d.clone()));
        }
    }

    fn fertig(self) -> Auswahl {
        let mut liste: Vec<Datei> = self.haufen.into_iter().map(|Reverse(d)| d).collect();
        liste.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.pfad.cmp(&b.pfad)));
        Auswahl { bytes: self.bytes, dateien: self.dateien, liste }
    }
}

/// Ein erzeugbarer Ordner, als Ganzes zu löschen
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fund {
    pub pfad: PathBuf,
    pub art: Erzeugbar,
    pub bytes: u64,
    pub dateien: usize,
    /// Die jüngste Änderung einer Datei darin (Sekunden seit 1970): zeigt, wann zuletzt gebaut wurde
    pub geaendert: i64,
}

/// Was einem Programm gehört: nur genannt, nie vorgeschlagen
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Genannt {
    pub pfad: PathBuf,
    pub was: &'static str,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ergebnis {
    /// Was durchsucht wurde (ohne Ordner, die in einem anderen liegen)
    pub orte: Vec<PathBuf>,
    /// Alles zusammen, auch Erzeugbares und Genanntes
    pub bytes: u64,
    pub dateien: usize,
    pub ordner: usize,
    pub unlesbar: usize,
    /// Versteckte Ordner und Dateien, die nicht angeschaut wurden
    pub versteckt: usize,
    /// Darin eingehängte andere Laufwerke und Netzfreigaben, die nicht durchlaufen wurden
    pub andere_laufwerke: usize,
    /// Dateien in Git-Projekten, die groß genug wären, aber nicht an der Duplikatsuche teilnehmen: eine davon zu löschen
    /// änderte das Projekt (Kopien zwischen Projekten oder in einer Sicherung als Repo sind gewollt)
    pub in_projekten: usize,
    /// Die gewöhnlichen Dateien nach Art (wie in der Statistik: je Art aus `statistik::ARTEN`, dann „andere“)
    pub arten: Vec<Posten>,
    /// Alle gewöhnlichen Dateien, die größten in der Liste
    pub groesste: Auswahl,
    /// Je Schwelle aus `SCHWELLEN_TAGE`
    pub unbenutzt: Vec<Auswahl>,
    /// Im Download-Ordner und `DOWNLOADS_TAGE` nicht benutzt
    pub downloads: Auswahl,
    /// Die größten zuerst
    pub erzeugbar: Vec<Fund>,
    /// Die größten zuerst
    pub genannt: Vec<Genannt>,
    /// Gewöhnliche Dateien ab `DUPLIKATE_AB`
    pub kandidaten: Vec<Kandidat>,
}

/// Was der Gang von außen braucht (für Tests von Hand gefüllt)
#[derive(Clone, Debug, Default)]
pub struct Rahmen {
    pub heim: PathBuf,
    pub downloads: Option<PathBuf>,
    /// Aus „Zuletzt verwendet“: Pfad → Sekunden seit 1970
    pub benutzt: HashMap<PathBuf, i64>,
    /// Aus /proc/self/mountinfo: Ort → Dateisystem
    pub einhaengungen: HashMap<PathBuf, String>,
    /// Sekunden seit 1970
    pub jetzt: i64,
}

impl Rahmen {
    /// Liest alles vom System; fasst kein Netz an
    pub fn lesen() -> Rahmen {
        let mut benutzt: HashMap<PathBuf, i64> = HashMap::new();
        for b in crate::zuletzt::alle_eintraege() {
            let w = benutzt.entry(b.pfad).or_insert(b.wann);
            *w = (*w).max(b.wann);
        }
        Rahmen {
            heim: dirs::home_dir().unwrap_or_else(|| "/".into()),
            downloads: dirs::download_dir(),
            benutzt,
            einhaengungen: crate::eigenschaften::einhaengungen(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()),
            jetzt: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
        }
    }
}

/// Zwischenstand für die Anzeige
#[derive(Clone, Debug, Default)]
pub struct Stand {
    pub bytes: u64,
    pub dateien: usize,
    /// Der Ordner, der gerade dran ist
    pub ort: PathBuf,
}

/// Darf `pfad` durchsucht werden? Fasst einen Pfad im Netz nicht an (nur nach dem Text und `einhaengungen`).
pub fn ort_pruefen(pfad: &Path, heim: &Path, einhaengungen: &[Einhaengung]) -> Result<PathBuf, String> {
    let zeigen = pfad.display();
    if !pfad.is_absolute() {
        return Err(tf!("„{}“ ist kein vollständiger Pfad.", zeigen));
    }
    if pfad == Path::new("/") {
        return Err(t!("Die ganze Platte („/“) wird nie durchsucht: nur der Persönliche Ordner, Ordner darin und \
                       Ordner auf eigenen Laufwerken.")
        .into());
    }
    if netz::ist_netz_in(pfad, einhaengungen) {
        return Err(tf!("„{}“ liegt im Netz. Netzlaufwerke durchsucht das Aufräumen nicht.", zeigen));
    }
    let im_heim = pfad.starts_with(heim);
    let eigenes = EIGENE_LAUFWERKE.iter().any(|o| pfad.starts_with(o) && pfad != Path::new(o));
    if !im_heim && !eigenes && SYSTEMORDNER.iter().any(|o| pfad.starts_with(o)) {
        return Err(tf!("„{}“ gehört dem System. Dort schlägt das Aufräumen nichts vor.", zeigen));
    }
    if !fs::metadata(pfad).is_ok_and(|m| m.is_dir()) {
        return Err(tf!("„{}“ ist kein Ordner, den es gibt.", zeigen));
    }
    Ok(pfad.to_path_buf())
}

/// Jeder Ort einmal, und keiner, der in einem anderen liegt
pub fn orte_zusammenfassen(mut orte: Vec<PathBuf>) -> Vec<PathBuf> {
    orte.sort();
    orte.dedup();
    let mut aus: Vec<PathBuf> = Vec::new();
    for o in orte {
        if !aus.iter().any(|a| o.starts_with(a)) {
            aus.push(o);
        }
    }
    aus
}

/// Steht `name` in der `.gitignore` des Projekts (als `name`, `/name`, `name/`, `name/*` …)?
fn ignoriert(gitignore: &str, name: &str) -> bool {
    gitignore.lines().map(str::trim).filter(|z| !z.starts_with('#') && !z.starts_with('!')).any(|z| {
        let z = z.trim_start_matches('/');
        let z = z.trim_end_matches("/**").trim_end_matches("/*").trim_end_matches('/');
        z == name
    })
}

/// Trägt der Ordner die genormte Marke für Zwischenspeicher (bford.info/cachedir: `CACHEDIR.TAG`, das Cargo, pip,
/// pytest und andere in ihre Ordner legen)? Dann darf er weg, auch wenn sonst nichts verrät, wem er gehört.
fn markiert_als_zwischenspeicher(pfad: &Path) -> bool {
    const MARKE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    crate::begrenzt::datei(&pfad.join("CACHEDIR.TAG"), 64 * 1024).is_ok_and(|d| d.starts_with(MARKE))
}

/// Ist der Ordner `pfad` (Name `name`) erzeugbar? `geschwister` sind die Namen neben ihm.
fn erzeugbar(pfad: &Path, name: &str, geschwister: &HashSet<String>) -> Option<Erzeugbar> {
    let projekt = || PROJEKTDATEIEN.iter().any(|d| geschwister.contains(*d));
    match name {
        "node_modules" => Some(Erzeugbar::NodeModules),
        "target" if geschwister.contains("Cargo.toml") || markiert_als_zwischenspeicher(pfad) => Some(Erzeugbar::RustTarget),
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => Some(Erzeugbar::PythonCache),
        ".cache" => Some(Erzeugbar::Zwischenspeicher),
        ".venv" | "venv" if pfad.join("pyvenv.cfg").is_file() => Some(Erzeugbar::PythonUmgebung),
        "build" | "dist" if projekt() => {
            // In einem Git-Projekt nur, was es selbst ausnimmt: sonst könnte `build` Quelltext sein
            let oben = pfad.parent().unwrap_or(pfad);
            match crate::begrenzt::datei(&oben.join(".gitignore"), 1024 * 1024) {
                Ok(text) => ignoriert(&String::from_utf8_lossy(&text), name).then_some(Erzeugbar::Ausgabe),
                Err(_) if geschwister.contains(".git") => None,
                Err(_) => Some(Erzeugbar::Ausgabe),
            }
        }
        _ if markiert_als_zwischenspeicher(pfad) => Some(Erzeugbar::Zwischenspeicher),
        _ => None,
    }
}

/// Gehört der Ordner einem Programm? `inhalt` sind die Namen darin.
fn programmordner(ordner: &Path, inhalt: &HashSet<String>, heim: &Path) -> Option<&'static str> {
    let name = ordner.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let direkt_im_heim = ordner.parent() == Some(heim);
    if name == "steamapps" || inhalt.contains("steamapps") || inhalt.contains("libraryfolders.vdf") {
        Some(t!("Steam-Bibliothek"))
    } else if (direkt_im_heim && matches!(name.as_ref(), "Mail" | "Maildir" | "mail"))
        || ["cur", "new", "tmp"].iter().all(|u| inhalt.contains(*u))
    {
        Some(t!("Mailordner"))
    } else if direkt_im_heim && name == "snap" {
        Some(t!("Snap-Programme"))
    } else if name == "VirtualBox VMs" || inhalt.iter().any(|n| n.ends_with(".vbox")) {
        Some(t!("Virtuelle Maschinen"))
    } else {
        None
    }
}

fn vm_abbild(klein: &str) -> bool {
    klein.rsplit_once('.').is_some_and(|(stamm, e)| !stamm.is_empty() && VM_ENDUNGEN.contains(&e))
}

/// Zählt mit und meldet alle Viertelsekunde
struct Zaehler<'a> {
    stand: Stand,
    zuletzt: Instant,
    melden: &'a mut dyn FnMut(&Stand),
    abbruch: &'a AtomicBool,
    gesehen: HashSet<(u64, u64)>,
}

impl Zaehler<'_> {
    fn abgebrochen(&self) -> bool {
        self.abbruch.load(Ordering::Relaxed)
    }

    /// Eine Datei; `false`, wenn dieselbe (harte Verknüpfung) schon gezählt ist
    fn datei(&mut self, m: &fs::Metadata) -> bool {
        if m.nlink() > 1 && !self.gesehen.insert((m.dev(), m.ino())) {
            return false;
        }
        self.stand.bytes += m.len();
        self.stand.dateien += 1;
        true
    }

    fn ordner(&mut self, pfad: &Path) {
        if self.zuletzt.elapsed() > Duration::from_millis(250) {
            self.zuletzt = Instant::now();
            self.stand.ort = pfad.to_path_buf();
            (self.melden)(&self.stand);
        }
    }
}

/// Größe von allem unter `pfad` (Bytes, Dateien, jüngste Änderung); folgt keiner Verknüpfung und keiner Einhängung
fn messen(pfad: &Path, rahmen: &Rahmen, z: &mut Zaehler) -> (u64, usize, i64) {
    let (mut bytes, mut dateien, mut juengste) = (0u64, 0usize, 0i64);
    let mut stapel = vec![pfad.to_path_buf()];
    while let Some(p) = stapel.pop() {
        if z.abgebrochen() {
            break;
        }
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            if p != pfad && rahmen.einhaengungen.contains_key(&p) {
                continue;
            }
            z.ordner(&p);
            if let Ok(liste) = fs::read_dir(&p) {
                stapel.extend(liste.flatten().map(|e| e.path()));
            }
        } else if z.datei(&m) {
            bytes += m.len();
            dateien += 1;
            juengste = juengste.max(m.mtime());
        }
    }
    (bytes, dateien, juengste)
}

/// Geht durch `orte` (vorher mit `ort_pruefen` geprüft). `melden` bekommt alle Viertelsekunde den Stand.
pub fn durchsuchen(orte: &[PathBuf], rahmen: &Rahmen, abbruch: &AtomicBool, mut melden: impl FnMut(&Stand)) -> Result<Ergebnis, String> {
    let orte = orte_zusammenfassen(orte.to_vec());
    let mut z = Zaehler { stand: Stand::default(), zuletzt: Instant::now(), melden: &mut melden, abbruch, gesehen: HashSet::new() };
    let mut e = Ergebnis { arten: vec![Posten::default(); ARTEN.len() + 1], ..Default::default() };
    let mut groesste = Bestenliste::default();
    let mut unbenutzt: Vec<Bestenliste> = SCHWELLEN_TAGE.iter().map(|_| Bestenliste::default()).collect();
    let mut downloads = Bestenliste::default();

    // Je Ordner, ob er in einem Git-Arbeitsverzeichnis liegt
    let mut stapel: Vec<(PathBuf, bool)> = orte.iter().rev().map(|o| (o.clone(), crate::git::wurzel(o).is_some())).collect();
    while let Some((ordner, im_projekt)) = stapel.pop() {
        if z.abgebrochen() {
            return Err(t!("Abgebrochen.").into());
        }
        z.ordner(&ordner);
        let eintraege: Vec<(OsString, fs::FileType)> = match fs::read_dir(&ordner) {
            Ok(l) => l.flatten().filter_map(|e| Some((e.file_name(), e.file_type().ok()?))).collect(),
            Err(_) => {
                e.unlesbar += 1;
                continue;
            }
        };
        let namen: HashSet<String> = eintraege.iter().map(|(n, _)| n.to_string_lossy().into_owned()).collect();
        // `.git` als Ordner oder (in Worktrees und Submodulen) als Datei
        let im_projekt = im_projekt || namen.contains(".git");
        if let Some(was) = programmordner(&ordner, &namen, &rahmen.heim) {
            let (bytes, _, _) = messen(&ordner, rahmen, &mut z);
            e.genannt.push(Genannt { pfad: ordner, was, bytes });
            continue;
        }
        if !orte.contains(&ordner) {
            e.ordner += 1;
        }
        for (name, typ) in eintraege {
            // Verknüpfungen nie folgen (und auch nicht vorschlagen: sie brauchen keinen Platz)
            if typ.is_symlink() {
                continue;
            }
            let pfad = ordner.join(&name);
            let name = name.to_string_lossy();
            if typ.is_dir() {
                // Ein anderes Laufwerk oder eine Netzfreigabe, hier eingehängt
                if rahmen.einhaengungen.contains_key(&pfad) {
                    e.andere_laufwerke += 1;
                    continue;
                }
                if let Some(art) = erzeugbar(&pfad, &name, &namen) {
                    // Der Zwischenspeicher im Persönlichen Ordner gehört vielen Programmen: jedes für sich
                    let teile: Vec<PathBuf> = if art == Erzeugbar::Zwischenspeicher && ordner == rahmen.heim {
                        fs::read_dir(&pfad).map(|l| l.flatten().map(|e| e.path()).collect()).unwrap_or_default()
                    } else {
                        vec![pfad]
                    };
                    for teil in teile {
                        if fs::symlink_metadata(&teil).is_ok_and(|m| m.file_type().is_symlink()) {
                            continue;
                        }
                        let (bytes, dateien, geaendert) = messen(&teil, rahmen, &mut z);
                        e.erzeugbar.push(Fund { pfad: teil, art, bytes, dateien, geaendert });
                    }
                    continue;
                }
                if name.starts_with('.') {
                    e.versteckt += 1;
                    continue;
                }
                stapel.push((pfad, im_projekt));
            } else if typ.is_file() {
                if name.starts_with('.') {
                    e.versteckt += 1;
                    continue;
                }
                let Ok(m) = fs::symlink_metadata(&pfad) else {
                    e.unlesbar += 1;
                    continue;
                };
                if !z.datei(&m) {
                    continue;
                }
                let klein = falten(&name);
                if vm_abbild(&klein) {
                    e.genannt.push(Genannt { pfad, was: t!("Abbild einer virtuellen Maschine"), bytes: m.len() });
                    continue;
                }
                e.arten[art_von(&klein)].dazu(m.len());
                let benutzt = m.mtime().max(m.atime()).max(rahmen.benutzt.get(&pfad).copied().unwrap_or(0));
                let unbenutzt_seit = (rahmen.jetzt - benutzt).max(0) as u64;
                if m.len() >= DUPLIKATE_AB && im_projekt {
                    e.in_projekten += 1;
                } else if m.len() >= DUPLIKATE_AB {
                    e.kandidaten.push(Kandidat { pfad: pfad.clone(), bytes: m.len(), geraet: m.dev(), inode: m.ino(), geaendert: m.mtime() });
                }
                let d = Datei { bytes: m.len(), pfad, geaendert: m.mtime(), benutzt };
                groesste.dazu(&d);
                for (liste, tage) in unbenutzt.iter_mut().zip(SCHWELLEN_TAGE) {
                    if unbenutzt_seit > tage * 86_400 {
                        liste.dazu(&d);
                    }
                }
                if rahmen.downloads.as_ref().is_some_and(|o| d.pfad.starts_with(o)) && unbenutzt_seit > DOWNLOADS_TAGE * 86_400 {
                    downloads.dazu(&d);
                }
            }
        }
    }
    if z.abgebrochen() {
        return Err(t!("Abgebrochen.").into());
    }
    e.orte = orte;
    e.bytes = z.stand.bytes;
    e.dateien = z.stand.dateien;
    e.groesste = groesste.fertig();
    e.unbenutzt = unbenutzt.into_iter().map(Bestenliste::fertig).collect();
    e.downloads = downloads.fertig();
    e.erzeugbar.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.pfad.cmp(&b.pfad)));
    e.genannt.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.pfad.cmp(&b.pfad)));
    Ok(e)
}

/// Wie viel im Papierkorb des Persönlichen Ordners liegt: (Bytes, Einträge)
pub fn papierkorb() -> (u64, usize) {
    let Some(korb) = crate::papierkorb::heim_info_ordner().and_then(|i| i.parent().map(|o| o.join("files"))) else {
        return (0, 0);
    };
    let eintraege: Vec<PathBuf> = fs::read_dir(&korb).map(|l| l.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let umfang = crate::eigenschaften::messen(&eintraege, &AtomicBool::new(false), |_| {});
    (umfang.bytes, eintraege.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{File, FileTimes};

    const TAG: i64 = 86_400;

    fn alt_machen(p: &Path, jetzt: i64, tage: i64) {
        let t = UNIX_EPOCH + Duration::from_secs((jetzt - tage * TAG) as u64);
        File::options().write(true).open(p).unwrap().set_times(FileTimes::new().set_accessed(t).set_modified(t)).unwrap();
    }

    fn schreiben(p: &Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![7u8; bytes]).unwrap();
    }

    fn namen(liste: &[Datei], heim: &Path) -> Vec<String> {
        liste.iter().map(|d| d.pfad.strip_prefix(heim).unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn findet_was_weg_kann_und_laesst_programme_und_system_in_ruhe() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path().join("heim");
        let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;

        schreiben(&h.join("Dokumente/gross.bin"), 300_000);
        schreiben(&h.join("Dokumente/alt.pdf"), 2000);
        alt_machen(&h.join("Dokumente/alt.pdf"), jetzt, 3 * 365);
        // Alt nach Zeitstempel, aber kürzlich geöffnet (laut „Zuletzt verwendet“)
        schreiben(&h.join("Dokumente/benutzt.txt"), 1000);
        alt_machen(&h.join("Dokumente/benutzt.txt"), jetzt, 3 * 365);
        // Ein Jahr und ein bisschen: unter zwei Jahren
        schreiben(&h.join("Bilder/mittel.jpg"), 500);
        alt_machen(&h.join("Bilder/mittel.jpg"), jetzt, 400);

        // Erzeugbares
        schreiben(&h.join("Projekt/Cargo.toml"), 10);
        schreiben(&h.join("Projekt/target/debug/prog"), 5000);
        alt_machen(&h.join("Projekt/target/debug/prog"), jetzt, 50);
        schreiben(&h.join("Ohne/target/wichtig.txt"), 100);
        // Ohne Cargo.toml, aber von Cargo markiert; und ein markierter Ordner mit beliebigem Namen
        schreiben(&h.join("Rest/target/release/prog"), 4000);
        fs::write(h.join("Rest/target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55\n# von cargo\n").unwrap();
        schreiben(&h.join("Werkzeug/puffer/teil"), 600);
        fs::write(h.join("Werkzeug/puffer/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        schreiben(&h.join("Falsch/target/x"), 100);
        fs::write(h.join("Falsch/target/CACHEDIR.TAG"), "Signature: 0123456789abcdef0123456789abcdef\n").unwrap();
        // Ein Git-Projekt: seine Dateien sind keine Kandidaten für Duplikate
        schreiben(&h.join("Repo/.git/HEAD"), 10);
        schreiben(&h.join("Repo/unter/c.dat"), 70_000);
        schreiben(&h.join("web/package.json"), 10);
        schreiben(&h.join("web/node_modules/a/index.js"), 4000);
        schreiben(&h.join("web/node_modules/a/node_modules/b/index.js"), 1000);
        fs::write(h.join("web/.gitignore"), "# Ausgaben\n/dist/\nnode_modules\n").unwrap();
        schreiben(&h.join("web/dist/app.js"), 3000);
        schreiben(&h.join("web/build/quelle.js"), 50);
        schreiben(&h.join("py/__pycache__/m.pyc"), 700);
        schreiben(&h.join("py/.venv/pyvenv.cfg"), 20);
        schreiben(&h.join("py/.venv/lib/x.py"), 900);
        schreiben(&h.join("py/.nur-versteckt/y"), 50);
        schreiben(&h.join(".cache/mozilla/a"), 1500);
        schreiben(&h.join(".cache/yay/b"), 2500);

        // Versteckt, Programmen gehörig, eingehängt, verknüpft
        schreiben(&h.join(".config/geheim.txt"), 99_999);
        schreiben(&h.join(".bashrc"), 10);
        schreiben(&h.join("Spiele/steamapps/common/spiel.bin"), 8000);
        schreiben(&h.join("Mail/Posteingang/cur/1"), 300);
        schreiben(&h.join("vm.qcow2"), 6000);
        schreiben(&h.join("Platte/fremd.bin"), 777_777);
        std::os::unix::fs::symlink("/etc", h.join("verweis")).unwrap();
        fs::hard_link(h.join("Dokumente/gross.bin"), h.join("Dokumente/gross-link.bin")).unwrap();

        // Downloads: eine alte und eine neue
        schreiben(&h.join("Downloads/alt.zip"), 1200);
        alt_machen(&h.join("Downloads/alt.zip"), jetzt, 100);
        schreiben(&h.join("Downloads/neu.zip"), 1300);
        // Zwei gleiche große Dateien für die Duplikate
        schreiben(&h.join("Bilder/a.dat"), 70_000);
        schreiben(&h.join("Bilder/b.dat"), 70_000);

        let rahmen = Rahmen {
            heim: h.clone(),
            downloads: Some(h.join("Downloads")),
            benutzt: HashMap::from([(h.join("Dokumente/benutzt.txt"), jetzt - TAG)]),
            einhaengungen: HashMap::from([(h.join("Platte"), "ext4".to_string())]),
            jetzt,
        };
        // Dokumente liegt in heim: nur einmal durchsucht
        let e = durchsuchen(&[h.join("Dokumente"), h.clone()], &rahmen, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(e.orte, std::slice::from_ref(&h));

        // Erzeugbares: je Fund einmal, verschachteltes node_modules gehört zum äußeren
        let mut erz: Vec<(String, Erzeugbar, u64)> = e.erzeugbar.iter()
            .map(|f| (f.pfad.strip_prefix(&h).unwrap().to_string_lossy().into_owned(), f.art, f.bytes)).collect();
        erz.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(erz, [
            (".cache/mozilla".into(), Erzeugbar::Zwischenspeicher, 1500),
            (".cache/yay".into(), Erzeugbar::Zwischenspeicher, 2500),
            ("Projekt/target".into(), Erzeugbar::RustTarget, 5000),
            ("Rest/target".into(), Erzeugbar::RustTarget, 4000 + 56),
            ("Werkzeug/puffer".into(), Erzeugbar::Zwischenspeicher, 600 + 43),
            ("py/.venv".into(), Erzeugbar::PythonUmgebung, 920),
            ("py/__pycache__".into(), Erzeugbar::PythonCache, 700),
            ("web/dist".into(), Erzeugbar::Ausgabe, 3000),
            ("web/node_modules".into(), Erzeugbar::NodeModules, 5000),
        ]);
        assert_eq!(e.erzeugbar[0].bytes, 5000, "die größten zuerst");
        // Wann zuletzt gebaut: nach den Dateien darin, nicht nach den Ordnern (die sind gerade erst angelegt)
        let rust = e.erzeugbar.iter().find(|f| f.art == Erzeugbar::RustTarget).unwrap();
        assert_eq!(rust.geaendert, jetzt - 50 * TAG);

        // Nur genannt: Steam, Mail, das VM-Abbild
        let mut genannt: Vec<(String, &str)> = e.genannt.iter()
            .map(|g| (g.pfad.strip_prefix(&h).unwrap().to_string_lossy().into_owned(), g.was)).collect();
        genannt.sort();
        assert_eq!(genannt, [
            ("Mail".into(), "Mailordner"),
            ("Spiele".into(), "Steam-Bibliothek"),
            ("vm.qcow2".into(), "Abbild einer virtuellen Maschine"),
        ]);
        assert_eq!(e.andere_laufwerke, 1);
        assert_eq!(e.versteckt, 5, ".config, .bashrc, py/.nur-versteckt, web/.gitignore, Repo/.git");

        // Größte: Ohne/target ist kein Rust-Projekt und zählt mit; nichts Verstecktes, Eingehängtes, Erzeugbares
        let groesste = namen(&e.groesste.liste, &h);
        assert!(groesste[0].starts_with("Dokumente/gross"), "{groesste:?}");
        assert!(groesste.contains(&"Ohne/target/wichtig.txt".into()));
        assert!(groesste.contains(&"Falsch/target/x".into()), "eine falsche Marke zählt nicht");
        assert!(groesste.contains(&"web/build/quelle.js".into()), "build ohne Eintrag in .gitignore bleibt");
        for weg in ["geheim", "fremd", "spiel", "prog", "index.js", "vm.qcow2", ".bashrc", "app.js"] {
            assert!(!groesste.iter().any(|g| g.contains(weg)), "{weg} gehört nicht in die Liste: {groesste:?}");
        }
        assert_eq!(groesste.iter().filter(|g| g.starts_with("Dokumente/gross")).count(), 1, "harte Verknüpfung einmal");

        // Lange nicht benutzt
        assert_eq!(namen(&e.unbenutzt[0].liste, &h), ["Dokumente/alt.pdf", "Bilder/mittel.jpg"]);
        assert_eq!(namen(&e.unbenutzt[2].liste, &h), ["Dokumente/alt.pdf"]);
        assert_eq!((e.unbenutzt[1].bytes, e.unbenutzt[1].dateien), (2500, 2));
        // Alte Downloads
        assert_eq!(namen(&e.downloads.liste, &h), ["Downloads/alt.zip"]);
        // Kandidaten für Duplikate: nur, was groß genug ist
        let mut k: Vec<String> = e.kandidaten.iter().map(|k| k.pfad.file_name().unwrap().to_string_lossy().into_owned()).collect();
        k.sort();
        assert_eq!(k.len(), 3, "gross und die beiden dat, nicht c.dat im Git-Projekt: {k:?}");
        assert_eq!(e.in_projekten, 1);
        assert!(k.contains(&"a.dat".into()) && k.contains(&"b.dat".into()));
        // Statistik nach Art: Bilder sind mittel.jpg; dat zählt als andere
        assert_eq!(e.arten[0], Posten { bytes: 500, dateien: 1 });

        // Abgebrochen gibt es nichts
        assert!(durchsuchen(std::slice::from_ref(&h), &rahmen, &AtomicBool::new(true), |_| {}).is_err());
    }

    #[test]
    fn nur_eigene_orte() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path().join("heim");
        fs::create_dir_all(h.join("Netz")).unwrap();
        fs::create_dir_all(h.join("Fotos")).unwrap();
        let netz = [Einhaengung { quelle: "kio".into(), ziel: h.join("Netz"), typ: "fuse.kio-fuse".into() }];
        assert!(ort_pruefen(Path::new("/"), &h, &netz).is_err());
        assert!(ort_pruefen(Path::new("/usr"), &h, &netz).is_err());
        assert!(ort_pruefen(Path::new("/etc/x"), &h, &netz).is_err());
        assert!(ort_pruefen(Path::new("relativ"), &h, &netz).is_err());
        assert!(ort_pruefen(&h.join("Netz"), &h, &netz).unwrap_err().contains("Netz"));
        assert!(ort_pruefen(&h.join("fehlt"), &h, &netz).is_err());
        assert_eq!(ort_pruefen(&h.join("Fotos"), &h, &netz).unwrap(), h.join("Fotos"));
        // Ein Persönlicher Ordner unter /var (wie /var/home) ist erlaubt, /var selbst nicht
        assert!(ort_pruefen(Path::new("/var"), Path::new("/var/home/ich"), &[]).is_err());

        assert_eq!(
            orte_zusammenfassen(vec!["/h/a/b".into(), "/h".into(), "/x".into(), "/h".into(), "/hx".into()]),
            [PathBuf::from("/h"), "/hx".into(), "/x".into()]
        );
        assert!(ignoriert("build/\n", "build"));
        assert!(ignoriert("/dist/**\n", "dist"));
        assert!(!ignoriert("# build\n!build\nbuilder\n", "build"));
    }
}
