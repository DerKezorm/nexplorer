//! Regeln für Ordner („Downloads aufräumen“): Bedingungen wie bei den intelligenten Ordnern (`suche.rs`) und was mit
//! einer passenden Datei geschehen soll: verschieben, umbenennen, Schlagworte geben oder in den Papierkorb. Hier
//! entstehen daraus nur Vorschläge; ausgeführt wird, was jemand im Fenster bestätigt hat, und jede Datei wird davor noch
//! einmal geprüft. Endgültig gelöscht und überschrieben wird nie.
//!
//! Eine Datei gehört der ersten eingeschalteten Regel, die passt. Halbe Downloads (`halbfertig.rs`), Verstecktes, Ordner
//! und Verknüpfungen bleiben außen vor. Die Regeln stehen in `~/.config/nexplorer/ordnerregeln.json`, was jemand schon
//! abgelehnt oder ausgeführt hat, in `~/.local/state/nexplorer/regelvorschlaege.json`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::dateiop::{self, Art, Bericht, Stand, Steuerung};
use crate::fotogruppe;
use crate::halbfertig;
use crate::konfigdatei::{self, Gelesen};
use crate::rueckgaengig::Schritt;
use crate::schlagworte;
use crate::serienname;
use crate::suche::Anfrage;
use crate::{t, tf, tk};

/// So lange muss eine Datei unverändert sein, bevor sie vorgeschlagen wird; im Netz länger, denn dort sieht man nicht,
/// ob ein anderer Rechner noch schreibt, und die Uhren gehen verschieden
const RUHE: Duration = Duration::from_secs(5);
const RUHE_NETZ: Duration = Duration::from_secs(60);
/// Eine leere Datei ist oft der Platzhalter eines Downloads
const RUHE_LEER: Duration = Duration::from_secs(600);
/// Mehr Einträge sieht sich das je Ordner nicht an
const HOECHSTENS: usize = 50_000;
/// Mehr Abgelehntes merkt es sich je Ordner nicht; das Älteste fällt heraus
const GEMERKT: usize = 5_000;

const PLATZHALTER: [&str; 8] = ["name", "n", "datum", "aufnahme", "jahr", "monat", "tag", "ordner"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Regel {
    /// Neu, sobald sich Bedingung oder Aktion ändert: dann gilt früher Abgelehntes nicht mehr
    pub kennung: String,
    pub an: bool,
    pub name: String,
    /// Die Bedingungen als Suchtext
    pub text: String,
    /// In den Papierkorb; die übrigen Aktionen zählen dann nicht
    pub papierkorb: bool,
    /// Wohin: `~/Bilder/{jahr}`, absolut oder ein Unterordner des Ordners; leer: bleibt da
    pub ziel: String,
    /// Neuer Name ohne Endung, mit Platzhaltern (`serienname.rs`); leer: behält ihren Namen
    pub muster: String,
    pub schlagworte: Vec<String>,
}

impl Regel {
    fn dasselbe(&self, r: &Regel) -> bool {
        (&self.text, self.papierkorb, &self.ziel, &self.muster, &self.schlagworte)
            == (&r.text, r.papierkorb, &r.ziel, &r.muster, &r.schlagworte)
    }

    /// Lässt sie sich anwenden? Sonst ein Satz, was fehlt.
    pub fn pruefen(&self) -> Result<(), String> {
        if Anfrage::neu(&self.text).is_none() {
            return Err(t!("Es fehlt noch, für welche Dateien die Regel gilt.").into());
        }
        if self.papierkorb {
            return Ok(());
        }
        let (ziel, muster) = (self.ziel.trim(), self.muster.trim());
        if ziel.is_empty() && muster.is_empty() && self.schlagworte.is_empty() {
            return Err(t!("Es fehlt noch, was mit den Dateien geschehen soll.").into());
        }
        platzhalter_pruefen(ziel)?;
        platzhalter_pruefen(muster)?;
        if ziel.split('/').any(|t| t == "." || t == "..") {
            return Err(t!("„.“ und „..“ gehen im Zielordner nicht.").into());
        }
        if ziel.starts_with('~') && ziel != "~" && !ziel.starts_with("~/") {
            return Err(t!("Der Zielordner beginnt mit ~/, mit / oder mit dem Namen eines Unterordners.").into());
        }
        if !muster.is_empty() {
            dateiop::name_pruefen(muster)?;
        }
        match self.schlagworte.iter().find(|s| !schlagworte::gueltig(s)) {
            Some(s) => Err(tf!("„{}“ geht nicht als Schlagwort.", s)),
            None => Ok(()),
        }
    }
}

fn platzhalter_pruefen(muster: &str) -> Result<(), String> {
    let mut rest = muster;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { return Err(t!("Eine Klammer { ist nicht geschlossen.").into()) };
        let wort = &rest[i + 1..i + j];
        if !PLATZHALTER.contains(&wort) && !serienname::ENGLISCH.iter().any(|(e, _)| *e == wort) {
            return Err(tf!("Den Platzhalter „{{{wort}}}“ gibt es nicht.", wort));
        }
        rest = &rest[i + j + 1..];
    }
    Ok(())
}

// ---- Die Regeln aller Ordner ----

#[derive(Clone, Debug, PartialEq)]
pub struct Bestand {
    pub ordner: BTreeMap<String, Vec<Regel>>,
    /// Es stand etwas in der Datei, das sich nicht lesen ließ; vor dem nächsten Schreiben kommt sie zur Seite
    pub heil: bool,
}

impl Default for Bestand {
    fn default() -> Self {
        Bestand { ordner: BTreeMap::new(), heil: true }
    }
}

pub fn speicherort() -> Option<PathBuf> {
    konfigdatei::ort("ordnerregeln.json")
}

pub fn laden(datei: &Path) -> Bestand {
    let mut b = Bestand::default();
    let v = match konfigdatei::lesen(datei) {
        Gelesen::Fehlt => return b,
        Gelesen::Kaputt => return Bestand { heil: false, ..b },
        Gelesen::Da(v) => v,
    };
    let Some(alle) = v.get("ordner").and_then(Value::as_object) else { return Bestand { heil: false, ..b } };
    for (ordner, liste) in alle {
        let Some(liste) = liste.as_array().filter(|_| ordner.starts_with('/')) else {
            b.heil = false;
            continue;
        };
        let mut regeln: Vec<Regel> = Vec::new();
        for r in liste {
            match serde_json::from_value::<Regel>(r.clone()) {
                Ok(mut r) => {
                    // Von Hand geschrieben: Ohne eigene Kennung gälte das Abgelehnte einer anderen; aus dem Inhalt, damit
                    // sie beim nächsten Lesen dieselbe ist
                    if r.kennung.is_empty() || regeln.iter().any(|x| x.kennung == r.kennung) {
                        r.kennung = format!("{}:{}>{}>{}", regeln.len(), r.text, r.ziel, r.muster);
                    }
                    regeln.push(r);
                }
                Err(_) => b.heil = false,
            }
        }
        b.ordner.insert(ordner.clone(), regeln);
    }
    b
}

pub fn sichern(datei: &Path, b: &mut Bestand) -> io::Result<()> {
    if !b.heil && datei.exists() {
        konfigdatei::beiseite(&datei.canonicalize()?)?;
    }
    konfigdatei::sichern(datei, &json!({ "ordner": b.ordner }))?;
    b.heil = true;
    Ok(())
}

fn neue_kennung() -> String {
    static ZAEHLER: AtomicU64 = AtomicU64::new(0);
    let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    format!("{jetzt:x}-{:x}", ZAEHLER.fetch_add(1, Ordering::Relaxed))
}

impl Bestand {
    /// Die Regeln eines Ordners in ihrer Reihenfolge; keine: Der Ordner fällt heraus
    pub fn setzen(&mut self, ordner: &str, mut regeln: Vec<Regel>) {
        let alt = self.ordner.remove(ordner).unwrap_or_default();
        for r in &mut regeln {
            if !alt.iter().any(|a| a.kennung == r.kennung && a.dasselbe(r)) {
                r.kennung = neue_kennung();
            }
        }
        if !regeln.is_empty() {
            self.ordner.insert(ordner.to_string(), regeln);
        }
    }

    /// Eingeschaltete Regeln, die sich anwenden lassen
    pub fn gueltige(&self, ordner: &str) -> Vec<Regel> {
        let alle = self.ordner.get(ordner).map(Vec::as_slice).unwrap_or_default();
        alle.iter().filter(|r| r.an && r.pruefen().is_ok()).cloned().collect()
    }
}

/// Fertige Regeln für den Ordner mit den Downloads, ausgeschaltet
pub fn beispiele(bilder: &str, dokumente: &str) -> Vec<Regel> {
    let regel = |name: &str, text: &str| Regel { name: name.into(), text: text.into(), ..Default::default() };
    let rechnung = format!("endung:pdf inhalt:{}", t!("rechnung"));
    let jahr = format!("{{{}}}", tk!("Platzhalter", "jahr"));
    vec![
        Regel { ziel: format!("{bilder}/{jahr}"), ..regel(t!("Bilder einsortieren"), "art:bilder") },
        Regel {
            ziel: format!("{dokumente}/{}/{jahr}", t!("Rechnungen")),
            ..regel(t!("Rechnungen als PDF"), &rechnung)
        },
        // „Erstellt“ heißt: seit wann sie hier liegt. Das Änderungsdatum bringt mancher Download vom Server mit.
        Regel {
            papierkorb: true,
            ..regel(
                t!("Installationsdateien, älter als 30 Tage"),
                "endung:deb,rpm,exe,msi,dmg,appimage,flatpakref,run erstellt:>30t",
            )
        },
    ]
}

// ---- Abgelehnt ----

/// Was für welche Datei nicht noch einmal vorgeschlagen wird: je Ordner `<Kennung der Regel>:<Datei>`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Abgelehnt(BTreeMap<String, Vec<String>>);

pub fn speicherort_abgelehnt() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer/regelvorschlaege.json"))
}

impl Abgelehnt {
    pub fn laden(datei: &Path) -> Self {
        match konfigdatei::lesen(datei) {
            Gelesen::Da(v) => Abgelehnt(serde_json::from_value(v).unwrap_or_default()),
            _ => Abgelehnt::default(),
        }
    }

    pub fn sichern(&self, datei: &Path) -> io::Result<()> {
        konfigdatei::sichern(datei, &json!(self.0))
    }

    pub fn von(&self, ordner: &str) -> HashSet<String> {
        self.0.get(ordner).into_iter().flatten().cloned().collect()
    }

    pub fn dazu(&mut self, ordner: &str, neue: impl IntoIterator<Item = String>) {
        let liste = self.0.entry(ordner.to_string()).or_default();
        for n in neue {
            if !liste.contains(&n) {
                liste.push(n);
            }
        }
        let zuviel = liste.len().saturating_sub(GEMERKT);
        liste.drain(..zuviel);
    }

    pub fn vergessen(&mut self, ordner: &str) {
        self.0.remove(ordner);
    }
}

// ---- Vorschlagen ----

/// Was mit einer Datei geschähe
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vorschlag {
    pub pfad: String,
    pub groesse: u64,
    /// Kennung der Regel und ihr Name
    pub regel: String,
    pub regelname: String,
    /// Erkennt die Datei wieder, auch wenn sie anders heißt
    pub datei: String,
    /// Größe und Zeit, als der Vorschlag entstand; hat sich etwas geändert, geschieht nichts
    pub stempel: String,
    pub papierkorb: bool,
    /// Der ganze neue Pfad; leer: bleibt, wo sie ist
    pub ziel: String,
    /// Kommen dazu
    pub schlagworte: Vec<String>,
    /// Etwa, dass es den Namen dort schon gibt
    pub hinweis: String,
    /// Warum es nicht geht
    pub problem: String,
}

impl Vorschlag {
    /// Für [`Abgelehnt`]
    pub fn merkwort(&self) -> String {
        format!("{}:{}", self.regel, self.datei)
    }
}

#[derive(Debug, Default)]
pub struct Vorschlaege {
    pub liste: Vec<Vorschlag>,
    /// Etwas ist noch nicht fertig geschrieben: später noch einmal nachsehen
    pub spaeter: Option<Duration>,
}

fn stempel(m: &Metadata) -> String {
    format!("{:x}-{:x}-{}.{}", m.ino(), m.len(), m.mtime(), m.mtime_nsec())
}

/// Nummer und Geburtszeit bleiben beim Umbenennen. Ohne Geburtszeit (Netz, ältere Dateisysteme) könnte die Nummer
/// längst einer anderen Datei gehören, dann zählt der Name.
fn wiedererkennen(name: &str, m: &Metadata) -> String {
    match m.created().ok().and_then(|z| z.duration_since(UNIX_EPOCH).ok()) {
        Some(z) => format!("{:x}-{:x}", m.ino(), z.as_nanos()),
        None => format!("n:{name}"),
    }
}

/// Wie lange noch, bis eine Datei als fertig gilt; `None`: ist es
fn wartet(m: &Metadata, jetzt: SystemTime, netz: bool) -> Option<Duration> {
    // Die Statusänderung, nicht die Änderungszeit: Die setzen Browser auf die des Servers
    let geaendert = UNIX_EPOCH + Duration::new(m.ctime().max(0) as u64, m.ctime_nsec().clamp(0, 999_999_999) as u32);
    let ruhe = if m.len() == 0 { RUHE_LEER } else if netz { RUHE_NETZ } else { RUHE };
    // Liegt sie in der Zukunft, geht eine Uhr falsch; das darf die Datei nicht für immer ausnehmen
    ruhe.checked_sub(jetzt.duration_since(geaendert).unwrap_or(ruhe)).filter(|r| !r.is_zero())
}

/// Der Zielordner einer Datei nach der Regel, mit eingesetzten Platzhaltern
fn zielordner(regel: &Regel, ordner: &Path, pfad: &Path, stamm: &str) -> Result<PathBuf, String> {
    let ziel = regel.ziel.trim();
    let (mut aus, rest) = if ziel == "~" || ziel.starts_with("~/") {
        (dirs::home_dir().ok_or(t!("Den Persönlichen Ordner gibt es nicht."))?, &ziel[1..])
    } else if ziel.starts_with('/') {
        (PathBuf::from("/"), ziel)
    } else {
        (ordner.to_path_buf(), ziel)
    };
    // Teil für Teil: Ein Dateiname kann so nie ein „..“ in den Pfad bringen
    for teil in rest.split('/').filter(|t| !t.trim().is_empty()) {
        aus.push(dateiop::name_pruefen(&serienname::einsetzen(teil, stamm, pfad, 1))?);
    }
    Ok(aus)
}

fn frei(ordner: &Path, name: &str, vergeben: &HashSet<PathBuf>) -> PathBuf {
    let belegt = |p: &Path| vergeben.contains(p) || fs::symlink_metadata(p).is_ok();
    let erst = ordner.join(name);
    if !belegt(&erst) {
        return erst;
    }
    let (stamm, endung) = serienname::stamm_und_endung(name, false);
    (2u64..).map(|n| ordner.join(format!("{stamm} ({n}){endung}"))).find(|p| !belegt(p)).expect("endlos viele Namen")
}

/// Sieht einen Ordner durch und gibt, was die Regeln täten. `netz`: Der Ordner liegt im Netz, dann bleibt der Inhalt
/// ungelesen. Liest von der Platte, also nie im Thread der Oberfläche.
pub fn vorschlagen(
    ordner: &Path,
    regeln: &[Regel],
    abgelehnt: &HashSet<String>,
    netz: bool,
    jetzt: SystemTime,
    abbruch: &AtomicBool,
) -> io::Result<Vorschlaege> {
    let mut aus = Vorschlaege::default();
    let spaeter = |aus: &mut Vorschlaege, d: Duration| aus.spaeter = Some(aus.spaeter.map_or(d, |s| s.min(d)));
    // Namen, die kein UTF-8 sind, kann die Oberfläche nicht zurückgeben
    let namen: HashSet<String> =
        fs::read_dir(ordner)?.flatten().take(HOECHSTENS).filter_map(|e| e.file_name().into_string().ok()).collect();
    let mut offen: Vec<(PathBuf, Metadata)> = Vec::new();
    for name in &namen {
        if name.starts_with('.') || halbfertig::ist_teildatei(name) {
            continue;
        }
        let pfad = ordner.join(name);
        let Ok(m) = fs::symlink_metadata(&pfad) else { continue };
        if !m.is_file() {
            continue;
        }
        if let Some(noch) = wartet(&m, jetzt, netz) {
            spaeter(&mut aus, noch);
        } else {
            offen.push((pfad, m));
        }
    }
    offen.sort_by(|a, b| a.0.cmp(&b.0));

    // Jede Datei gehört der ersten Regel, die passt, auch wenn deren Vorschlag schon abgelehnt ist
    let mut zugeordnet: Vec<(PathBuf, Metadata, &Regel)> = Vec::new();
    for regel in regeln.iter().filter(|r| r.an && r.pruefen().is_ok()) {
        let Some(anfrage) = Anfrage::neu(&regel.text) else { continue };
        let pfade: Vec<PathBuf> = offen.iter().map(|(p, _)| p.clone()).collect();
        let passende = anfrage.passende(&pfade, !netz, abbruch);
        if abbruch.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let (ja, nein) = offen.into_iter().partition(|(p, _)| passende.contains(p));
        offen = nein;
        zugeordnet.extend(<Vec<(PathBuf, Metadata)>>::into_iter(ja).map(|(p, m)| (p, m, regel)));
    }
    zugeordnet.retain(|(p, m, r)| !abgelehnt.contains(&format!("{}:{}", r.kennung, wiedererkennen(&name_von(p), m))));

    // Erst jetzt, für die wenigen übrigen, sehen, ob noch jemand schreibt
    let schreibt = if netz {
        HashSet::new()
    } else {
        // In /proc stehen die Pfade ohne Verknüpfungen
        let echt = ordner.canonicalize().unwrap_or_else(|_| ordner.to_path_buf());
        halbfertig::offen_zum_schreiben(&zugeordnet.iter().map(|(p, _, _)| echt.join(name_von(p))).collect())
            .iter()
            .map(|p| name_von(p))
            .collect()
    };
    let mut vergeben = HashSet::new();
    let mut nummern: HashMap<PathBuf, u64> = HashMap::new();
    for (pfad, m, regel) in zugeordnet {
        let name = name_von(&pfad);
        if schreibt.contains(&name) || halbfertig::hat_teildatei(&name, &namen) {
            spaeter(&mut aus, RUHE);
            continue;
        }
        let mut v = Vorschlag {
            pfad: pfad.to_string_lossy().into_owned(),
            groesse: m.len(),
            regel: regel.kennung.clone(),
            regelname: regel.name.clone(),
            datei: wiedererkennen(&name, &m),
            stempel: stempel(&m),
            papierkorb: regel.papierkorb,
            ..Default::default()
        };
        if !regel.papierkorb {
            match neuer_ort(regel, ordner, &pfad, &vergeben, &mut nummern) {
                Ok(Some((ziel, gewuenscht))) => {
                    if name_von(&ziel) != gewuenscht {
                        v.hinweis = tf!("„{}“ gibt es dort schon.", gewuenscht);
                    }
                    v.ziel = ziel.to_string_lossy().into_owned();
                    vergeben.insert(ziel);
                }
                Ok(None) => {}
                Err(f) => v.problem = f,
            }
            let hat = schlagworte::lesen(&pfad);
            v.schlagworte = regel.schlagworte.iter().filter(|s| !hat.contains(s)).cloned().collect();
        }
        if v.papierkorb || !v.ziel.is_empty() || !v.schlagworte.is_empty() || !v.problem.is_empty() {
            aus.liste.push(v);
        }
    }
    beidateien_dazu(&mut aus, &offen, abgelehnt, &mut vergeben);
    aus.liste.sort_by_cached_key(|v| (v.pfad.to_lowercase(), v.pfad.clone()));
    Ok(aus)
}

fn name_von(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Der neue Pfad und der Name, den die Datei dort haben sollte; `None`: Sie ist schon, wo sie hingehört
/// Eine Beidatei („IMG_1.xmp“, „IMG_1.CR3.xmp“), die selbst keine Regel trifft, geht mit ihrem Foto: Darin stehen dessen
/// Bearbeitungen. Schlagworte bekommt sie keine.
fn beidateien_dazu(
    aus: &mut Vorschlaege,
    offen: &[(PathBuf, Metadata)],
    abgelehnt: &HashSet<String>,
    vergeben: &mut HashSet<PathBuf>,
) {
    let fotos: HashMap<String, usize> = aus
        .liste
        .iter()
        .enumerate()
        .filter(|(_, v)| v.papierkorb || !v.ziel.is_empty())
        .flat_map(|(i, v)| {
            let name = name_von(Path::new(&v.pfad));
            let stamm = fotogruppe::ist_foto(&name).then(|| serienname::stamm_und_endung(&name, false).0.to_string());
            stamm.into_iter().flat_map(move |s| [(name.clone(), i), (s, i)])
        })
        .collect();
    for (pfad, m) in offen {
        let name = name_von(pfad);
        let (stamm, endung) = serienname::stamm_und_endung(&name, false);
        if !fotogruppe::ist_beidatei(&name) {
            continue;
        }
        let Some(foto) = fotos.get(stamm).map(|&i| aus.liste[i].clone()) else { continue };
        let mut v = Vorschlag {
            pfad: pfad.to_string_lossy().into_owned(),
            groesse: m.len(),
            datei: wiedererkennen(&name, m),
            stempel: stempel(m),
            schlagworte: Vec::new(),
            hinweis: String::new(),
            ..foto.clone()
        };
        if abgelehnt.contains(&v.merkwort()) {
            continue;
        }
        if !v.papierkorb {
            let ziel = Path::new(&foto.ziel);
            let neu = name_von(ziel);
            // „IMG_1.CR3.xmp“ hängt am ganzen Namen, „IMG_1.xmp“ nur am Stamm
            let ganz = stamm == name_von(Path::new(&foto.pfad));
            let vorn = if ganz { neu.as_str() } else { serienname::stamm_und_endung(&neu, false).0 };
            let ziel = ziel.with_file_name(format!("{vorn}{endung}"));
            if vergeben.contains(&ziel) || fs::symlink_metadata(&ziel).is_ok() {
                continue;
            }
            v.ziel = ziel.to_string_lossy().into_owned();
            vergeben.insert(ziel);
        }
        aus.liste.push(v);
    }
}

fn neuer_ort(
    regel: &Regel,
    ordner: &Path,
    pfad: &Path,
    vergeben: &HashSet<PathBuf>,
    nummern: &mut HashMap<PathBuf, u64>,
) -> Result<Option<(PathBuf, String)>, String> {
    let name = name_von(pfad);
    let (stamm, endung) = serienname::stamm_und_endung(&name, false);
    let ziel = zielordner(regel, ordner, pfad, stamm)?;
    let muster = regel.muster.trim();
    let mit = |n: u64| dateiop::name_pruefen(&format!("{}{endung}", serienname::einsetzen(muster, stamm, pfad, n)));
    let neu = if muster.is_empty() {
        name.clone()
    } else if muster.contains("{n}") {
        // Die nächste Nummer, die es dort noch nicht gibt
        let n = nummern.entry(ziel.clone()).or_insert(1);
        loop {
            let neu = mit(*n)?;
            *n += 1;
            let p = ziel.join(&neu);
            if p == pfad || !vergeben.contains(&p) && fs::symlink_metadata(&p).is_err() {
                break neu;
            }
        }
    } else {
        mit(1)?
    };
    if ziel.join(&neu) == pfad {
        return Ok(None);
    }
    Ok(Some((frei(&ziel, &neu, vergeben), neu)))
}

// ---- Ausführen ----

#[derive(Debug, Default)]
pub struct Ausgefuehrt {
    pub bericht: Bericht,
    /// Macht alles zusammen rückgängig
    pub schritt: Option<Schritt>,
    /// Merkworte dessen, was geklappt hat, für [`Abgelehnt`]: Nach Umbenennen oder Strg+Z käme es sonst gleich wieder
    pub erledigt: Vec<String>,
}

/// Führt bestätigte Vorschläge aus. Was sich seither geändert hat, wieder geschrieben wird oder fehlt, bleibt liegen und
/// steht im Bericht. `heim` ersetzt den Heim-Papierkorb (für Tests).
pub fn ausfuehren(
    vorschlaege: &[Vorschlag],
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Ausgefuehrt {
    let mut bericht = Bericht::default();
    let schreibt = halbfertig::offen_zum_schreiben(
        &vorschlaege.iter().filter_map(|v| Path::new(&v.pfad).canonicalize().ok()).collect(),
    );
    let (mut marken, mut paare, mut weg) = (Vec::new(), Vec::new(), Vec::new());
    let mut vergeben = HashSet::new();
    for v in vorschlaege.iter().filter(|v| v.problem.is_empty()) {
        let pfad = PathBuf::from(&v.pfad);
        let m = fs::symlink_metadata(&pfad);
        let grund = match &m {
            Err(_) => Some(tf!("„{}“ ist nicht mehr da.", name_von(&pfad))),
            Ok(m) if !m.is_file() || stempel(m) != v.stempel => {
                Some(tf!("„{}“ hat sich inzwischen geändert und bleibt liegen.", name_von(&pfad)))
            }
            Ok(_) if pfad.canonicalize().is_ok_and(|p| schreibt.contains(&p)) => {
                Some(tf!("„{}“ wird gerade geschrieben und bleibt liegen.", name_von(&pfad)))
            }
            Ok(_) => None,
        };
        if let Some(grund) = grund {
            bericht.fehler.push(grund);
            continue;
        }
        if v.papierkorb {
            weg.push(pfad);
            continue;
        }
        if !v.schlagworte.is_empty() {
            marken.push((pfad.clone(), &v.schlagworte));
        }
        if v.ziel.is_empty() {
            continue;
        }
        let ziel = PathBuf::from(&v.ziel);
        // Im Fenster auf ihren eigenen Ordner gestellt: Sonst hieße sie danach „… (2)“
        if ziel == pfad {
            continue;
        }
        let (Some(ort), Some(name)) = (ziel.parent().filter(|_| sauber(&ziel)), ziel.file_name()) else {
            bericht.fehler.push(tf!("„{}“: Der Zielordner geht nicht.", name_von(&pfad)));
            continue;
        };
        // Im Fenster geändert oder seither belegt
        let ziel = frei(ort, &name.to_string_lossy(), &vergeben);
        vergeben.insert(ziel.clone());
        paare.push((pfad, ziel));
    }

    let mut teile = Vec::new();
    let mut geschafft: HashSet<PathBuf> = HashSet::new();
    let neue_ordner = fehlende_ordner(&paare);

    // Die Schlagworte zuerst: Sie ziehen mit um, und beim Rückgängigmachen liegt die Datei dann wieder hier
    let mut aenderungen = Vec::new();
    for (pfad, dazu) in &marken {
        let (b, a) = schlagworte::bearbeiten(std::slice::from_ref(pfad), |alt| {
            let mut neu = alt.to_vec();
            neu.extend(dazu.iter().filter(|s| !alt.contains(s)).cloned());
            neu
        });
        geschafft.extend(b.ziele);
        bericht.fehler.extend(b.fehler);
        aenderungen.extend(a);
    }
    if !aenderungen.is_empty() {
        teile.push(Schritt::Beschlagwortet(aenderungen));
    }
    if !paare.is_empty() {
        let b = dateiop::verschieben_genau(&paare, steuerung, melden);
        geschafft.extend(b.quellen.iter().cloned());
        teile.extend(Schritt::aus_uebertragung(&b, Art::Verschieben));
        bericht.anhaengen(b);
    }
    let neue_ordner: Vec<PathBuf> = neue_ordner.into_iter().filter(|o| o.is_dir()).collect();
    if !neue_ordner.is_empty() {
        teile.insert(0, Schritt::Leerordner(neue_ordner));
    }
    if !weg.is_empty() && !bericht.abgebrochen && !steuerung.abgebrochen() {
        let b = dateiop::wegwerfen_in(&weg, heim);
        if !b.weggelegt.is_empty() {
            geschafft.extend(b.weggelegt.iter().map(|w| w.herkunft.clone()));
            teile.push(Schritt::Weggeworfen(b.weggelegt.clone()));
        }
        bericht.anhaengen(b);
    }
    // Eine Datei mit Schlagwort und neuem Platz ist trotzdem eine
    bericht.erledigt = geschafft.len();
    let erledigt = vorschlaege.iter().filter(|v| geschafft.contains(Path::new(&v.pfad))).map(Vorschlag::merkwort).collect();
    Ausgefuehrt { bericht, schritt: Schritt::folge(teile), erledigt }
}

/// Absolut und ohne „..“
fn sauber(p: &Path) -> bool {
    p.is_absolute() && p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

/// Ordner, die beim Verschieben erst entstehen, die äußeren zuerst
fn fehlende_ordner(paare: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    let mut fehlen: Vec<PathBuf> = Vec::new();
    for (_, nach) in paare {
        for o in nach.ancestors().skip(1).take_while(|o| fs::symlink_metadata(o).is_err()) {
            if !fehlen.iter().any(|f| f == o) {
                fehlen.push(o.to_path_buf());
            }
        }
    }
    fehlen.sort();
    fehlen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regel(text: &str) -> Regel {
        Regel { kennung: "r".into(), an: true, name: "Regel".into(), text: text.into(), ..Default::default() }
    }

    fn nach(text: &str, ziel: &str) -> Regel {
        Regel { ziel: ziel.into(), ..regel(text) }
    }

    /// In zwei Minuten gilt eine eben geschriebene Datei als fertig
    fn bald() -> SystemTime {
        SystemTime::now() + Duration::from_secs(120)
    }

    fn sehen_mit(ordner: &Path, regeln: &[Regel], weg: &HashSet<String>, netz: bool, jetzt: SystemTime) -> Vorschlaege {
        vorschlagen(ordner, regeln, weg, netz, jetzt, &AtomicBool::new(false)).unwrap()
    }

    fn sehen(ordner: &Path, regeln: &[Regel]) -> Vec<Vorschlag> {
        sehen_mit(ordner, regeln, &HashSet::new(), false, bald()).liste
    }

    fn namen(l: &[Vorschlag]) -> Vec<String> {
        l.iter().map(|v| name_von(Path::new(&v.pfad))).collect()
    }

    fn ziele(l: &[Vorschlag], ordner: &Path) -> Vec<String> {
        l.iter().map(|v| Path::new(&v.ziel).strip_prefix(ordner).unwrap().to_string_lossy().into_owned()).collect()
    }

    fn ordner(dateien: &[&str]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for d in dateien {
            fs::write(t.path().join(d), format!("Inhalt von {d}")).unwrap();
        }
        t
    }

    fn los(l: &[Vorschlag], heim: &Path) -> Ausgefuehrt {
        ausfuehren(l, Some(heim), &Steuerung::default(), &mut |_| {})
    }

    fn umkehren(s: &Schritt, heim: &Path) -> crate::rueckgaengig::Umkehrung {
        s.umkehren(Some(heim), &Steuerung::default(), &mut |_| {})
    }

    #[test]
    fn was_einer_regel_fehlt() {
        assert!(nach("endung:pdf", "PDF").pruefen().is_ok());
        assert!(Regel { papierkorb: true, ..regel("endung:deb") }.pruefen().is_ok());
        assert!(nach("", "PDF").pruefen().is_err(), "ohne Bedingung träfe sie alles");
        assert!(nach("modus:oder", "PDF").pruefen().is_err());
        assert!(nach("in:/Bilder", "PDF").pruefen().is_err());
        assert!(regel("endung:pdf").pruefen().is_err(), "ohne Aktion");
        for ziel in ["../raus", "a/../../b", "~anna/x", "{jahr", "{unsinn}"] {
            assert!(nach("endung:pdf", ziel).pruefen().is_err(), "{ziel}");
        }
        assert!(Regel { muster: "a/b".into(), ..regel("endung:pdf") }.pruefen().is_err());
        assert!(Regel { schlagworte: vec!["a,b".into()], ..regel("endung:pdf") }.pruefen().is_err());
    }

    #[test]
    fn beidateien_gehen_mit_ihrem_foto() {
        let t = ordner(&["IMG_1.CR3", "IMG_1.CR3.xmp", "IMG_2.JPG", "IMG_2.xmp", "allein.xmp", "Text.txt", "Text.xmp"]);
        let l = sehen(t.path(), &[nach("art:bilder", "Fotos")]);
        assert_eq!(ziele(&l, t.path()), ["Fotos/IMG_1.CR3", "Fotos/IMG_1.CR3.xmp", "Fotos/IMG_2.JPG", "Fotos/IMG_2.xmp"]);
        let um = Regel { muster: "Urlaub {n}".into(), ..nach("art:bilder", "Fotos") };
        let l = sehen(t.path(), &[um]);
        assert_eq!(ziele(&l, t.path()), ["Fotos/Urlaub 1.CR3", "Fotos/Urlaub 1.CR3.xmp", "Fotos/Urlaub 2.JPG", "Fotos/Urlaub 2.xmp"]);
        assert!(los(&l, t.path()).bericht.fehler.is_empty());
    }

    #[test]
    fn die_erste_passende_regel_gilt() {
        let t = ordner(&["Rechnung.pdf", "Buch.pdf", "bild.png"]);
        let mut a = nach("rechnung", "Rechnungen");
        a.kennung = "a".into();
        let mut b = nach("endung:pdf", "PDF");
        b.kennung = "b".into();
        let l = sehen(t.path(), &[a.clone(), b.clone()]);
        assert_eq!(ziele(&l, t.path()), ["PDF/Buch.pdf", "Rechnungen/Rechnung.pdf"]);
        // Andersherum bekommt die zweite nichts mehr
        assert_eq!(ziele(&sehen(t.path(), &[b.clone(), a.clone()]), t.path()), ["PDF/Buch.pdf", "PDF/Rechnung.pdf"]);
        // Ausgeschaltet zählt sie nicht
        a.an = false;
        assert_eq!(ziele(&sehen(t.path(), &[a.clone(), b.clone()]), t.path()), ["PDF/Buch.pdf", "PDF/Rechnung.pdf"]);
        // Abgelehnt heißt nicht, dass die nächste Regel sie bekommt
        a.an = true;
        let weg = HashSet::from([l[1].merkwort()]);
        assert_eq!(namen(&sehen_mit(t.path(), &[a, b], &weg, false, bald()).liste), ["Buch.pdf"]);
    }

    #[test]
    fn halbe_downloads_und_anderes_bleiben_draussen() {
        let t = ordner(&["fertig.pdf", "a.pdf.part", "b.crdownload", "c.download", "film.pdf", "film.pdf.part", ".geheim.pdf"]);
        fs::create_dir(t.path().join("ordner.pdf")).unwrap();
        std::os::unix::fs::symlink(t.path().join("fertig.pdf"), t.path().join("verknuepft.pdf")).unwrap();
        let v = sehen_mit(t.path(), &[nach("pdf modus:oder", "PDF")], &HashSet::new(), false, bald());
        assert_eq!(namen(&v.liste), ["fertig.pdf"]);
        assert!(v.spaeter.is_some(), "film.pdf wird noch fertig");
    }

    #[test]
    fn eben_geschrieben_wartet() {
        let t = ordner(&["neu.pdf"]);
        fs::write(t.path().join("leer.pdf"), "").unwrap();
        let r = [nach("endung:pdf", "PDF")];
        let v = sehen_mit(t.path(), &r, &HashSet::new(), false, SystemTime::now());
        assert!(v.liste.is_empty());
        assert!(v.spaeter.unwrap() <= RUHE);
        // Die leere ist auch nach zwei Minuten noch ein Platzhalter
        assert_eq!(namen(&sehen(t.path(), &r)), ["neu.pdf"]);
        assert_eq!(sehen_mit(t.path(), &r, &HashSet::new(), false, SystemTime::now() + RUHE_LEER * 2).liste.len(), 2);
        // Ein altes Änderungsdatum vom Server täuscht nicht
        fs::File::options().write(true).open(t.path().join("neu.pdf")).unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(90_000)).unwrap();
        assert!(sehen_mit(t.path(), &r, &HashSet::new(), false, SystemTime::now()).liste.is_empty());
        // Im Netz länger
        let zehn = SystemTime::now() + Duration::from_secs(10);
        assert_eq!(sehen_mit(t.path(), &r, &HashSet::new(), false, zehn).liste.len(), 1);
        assert!(sehen_mit(t.path(), &r, &HashSet::new(), true, zehn).liste.is_empty());
    }

    #[test]
    fn wer_noch_schreibt_wird_nicht_gestoert() {
        let t = ordner(&["a.pdf"]);
        let r = [nach("endung:pdf", "PDF")];
        let offen = fs::File::options().append(true).open(t.path().join("a.pdf")).unwrap();
        let v = sehen_mit(t.path(), &r, &HashSet::new(), false, bald());
        assert!(v.liste.is_empty() && v.spaeter.is_some());
        drop(offen);
        let l = sehen(t.path(), &r);
        assert_eq!(l.len(), 1);
        // Auch beim Ausführen noch einmal
        let _offen = fs::File::options().append(true).open(t.path().join("a.pdf")).unwrap();
        let e = los(&l, t.path());
        assert_eq!(e.bericht.fehler.len(), 1);
        assert!(e.schritt.is_none() && t.path().join("a.pdf").exists());
    }

    #[test]
    fn platzhalter_im_ziel_und_im_namen() {
        let t = ordner(&["Foto.jpg", "..jpg", "a..b.jpg"]);
        for n in ["Foto.jpg", "a..b.jpg"] {
            // 15.03.2024 mittags
            fs::File::options().write(true).open(t.path().join(n)).unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(1_710_500_400)).unwrap();
        }
        let r = Regel { muster: "{datum} {name}".into(), ..nach("endung:jpg", "Bilder/{jahr}/{monat}") };
        let l = sehen(t.path(), &[r]);
        assert_eq!(ziele(&l, t.path()), ["Bilder/2024/03/2024-03-15 a..b.jpg", "Bilder/2024/03/2024-03-15 Foto.jpg"]);
        let r = Regel { muster: "{date} {taken} {day} {name}".into(), ..nach("endung:jpg", "Bilder/{year}/{month}") };
        let d = nach("endung:jpg", "Bilder/{jahr}/{monat}");
        let d = Regel { muster: "{datum} {aufnahme} {tag} {name}".into(), ..d };
        assert_eq!(ziele(&sehen(t.path(), &[r]), t.path()), ziele(&sehen(t.path(), &[d]), t.path()));
        assert!(platzhalter_pruefen("{folder} {ordner}").is_ok() && platzhalter_pruefen("{jear}").is_err());
        // Ein Name, der „..“ ergäbe, kommt nicht als Pfad durch
        fs::write(t.path().join("...jpg.jpg"), "x").unwrap();
        fs::write(t.path().join("x.jpg"), "x").unwrap();
        for v in sehen(t.path(), &[nach("endung:jpg", "Z/{name}")]) {
            assert!(!v.problem.is_empty() || sauber(Path::new(&v.ziel)), "{v:?}");
        }
        assert!(zielordner(&nach("a", "Z/{name}"), t.path(), &t.path().join("x"), "..").is_err());
    }

    #[test]
    fn schon_am_platz_ist_kein_vorschlag() {
        let t = ordner(&["a.pdf"]);
        assert!(sehen(t.path(), &[Regel { muster: "{name}".into(), ..regel("endung:pdf") }]).is_empty());
        assert!(sehen(t.path(), &[nach("endung:pdf", &t.path().to_string_lossy())]).is_empty());
    }

    #[test]
    fn belegte_namen_bekommen_eine_nummer() {
        let t = ordner(&["a.pdf", "b.pdf"]);
        fs::create_dir(t.path().join("PDF")).unwrap();
        fs::write(t.path().join("PDF/a.pdf"), "alt").unwrap();
        let l = sehen(t.path(), &[nach("endung:pdf", "PDF")]);
        assert_eq!(ziele(&l, t.path()), ["PDF/a (2).pdf", "PDF/b.pdf"]);
        assert!(l[0].hinweis.contains("a.pdf") && l[1].hinweis.is_empty());
        // Zwei aus demselben Lauf nehmen sich den Namen nicht weg
        let l = sehen(t.path(), &[Regel { muster: "Beleg".into(), ..nach("endung:pdf", "Neu") }]);
        assert_eq!(ziele(&l, t.path()), ["Neu/Beleg.pdf", "Neu/Beleg (2).pdf"]);
        // Auch nicht, wenn erst im Fenster beide dasselbe Ziel bekommen
        let mut l = sehen(t.path(), &[nach("endung:pdf", "Neu")]);
        l[1].ziel = l[0].ziel.clone();
        let e = los(&l, t.path());
        assert!(e.bericht.fehler.is_empty(), "{:?}", e.bericht.fehler);
        assert_eq!(fs::read(t.path().join("Neu/a.pdf")).unwrap(), b"Inhalt von a.pdf");
        assert_eq!(fs::read(t.path().join("Neu/a (2).pdf")).unwrap(), b"Inhalt von b.pdf");
        assert_eq!(fs::read(t.path().join("PDF/a.pdf")).unwrap(), b"alt");
    }

    #[test]
    fn die_nummer_zaehlt_weiter() {
        let t = ordner(&["x.pdf", "y.pdf"]);
        fs::create_dir(t.path().join("PDF")).unwrap();
        fs::write(t.path().join("PDF/Beleg 1.pdf"), "alt").unwrap();
        let l = sehen(t.path(), &[Regel { muster: "Beleg {n}".into(), ..nach("endung:pdf", "PDF") }]);
        assert_eq!(ziele(&l, t.path()), ["PDF/Beleg 2.pdf", "PDF/Beleg 3.pdf"]);
        assert!(l.iter().all(|v| v.hinweis.is_empty()));
    }

    #[test]
    fn inhalt_nur_ausserhalb_des_netzes() {
        let t = ordner(&[]);
        fs::write(t.path().join("a.txt"), "Hier steht Rechnung Nummer 5").unwrap();
        fs::write(t.path().join("b.txt"), "Hier steht nichts").unwrap();
        let r = [nach("inhalt:rechnung", "R")];
        assert_eq!(namen(&sehen(t.path(), &r)), ["a.txt"]);
        assert!(sehen_mit(t.path(), &r, &HashSet::new(), true, bald()).liste.is_empty());
    }

    #[test]
    fn ausfuehren_rueckgaengig_wiederholen() {
        let t = ordner(&["a.pdf", "b.deb"]);
        let heim = tempfile::tempdir().unwrap();
        let mit_marken = schlagworte::setzen(&t.path().join("a.pdf"), &["alt".to_string()]).is_ok();
        let mut r = Regel { muster: "Beleg".into(), ..nach("endung:pdf", "Ablage/{jahr}") };
        if mit_marken {
            r.schlagworte = vec!["Steuer".into()];
        }
        let l = sehen(t.path(), &[r, Regel { papierkorb: true, kennung: "p".into(), ..regel("endung:deb") }]);
        assert_eq!(l.len(), 2);
        assert!(t.path().join("a.pdf").exists() && !t.path().join("Ablage").exists(), "Vorschlagen ändert nichts");
        let neu = PathBuf::from(&l[0].ziel);
        let e = los(&l, heim.path());
        assert!(e.bericht.fehler.is_empty(), "{:?}", e.bericht.fehler);
        assert_eq!((e.bericht.erledigt, e.erledigt.len()), (2, 2));
        assert!(neu.exists() && !t.path().join("a.pdf").exists() && !t.path().join("b.deb").exists());
        if mit_marken {
            assert_eq!(schlagworte::lesen(&neu), ["alt", "Steuer"]);
        }
        // Ein Schritt nimmt alles zurück, auch die angelegten Ordner; und wieder hin und zurück
        let mut schritt = e.schritt.unwrap();
        for _ in 0..2 {
            let u = umkehren(&schritt, heim.path());
            assert!(u.bericht.fehler.is_empty() && u.rest.is_none(), "{:?}", u.bericht.fehler);
            assert_eq!(fs::read(t.path().join("a.pdf")).unwrap(), b"Inhalt von a.pdf");
            assert!(t.path().join("b.deb").exists() && !t.path().join("Ablage").exists());
            if mit_marken {
                assert_eq!(schlagworte::lesen(&t.path().join("a.pdf")), ["alt"]);
            }
            let w = umkehren(&u.gegen.unwrap(), heim.path());
            assert!(w.bericht.fehler.is_empty(), "{:?}", w.bericht.fehler);
            assert!(neu.exists() && !t.path().join("a.pdf").exists() && !t.path().join("b.deb").exists());
            schritt = w.gegen.unwrap();
        }
        // Was ausgeführt war, wird nach dem Rückgängigmachen nicht gleich wieder vorgeschlagen
        umkehren(&schritt, heim.path());
        let weg: HashSet<String> = e.erledigt.into_iter().collect();
        let r2 = Regel { muster: "Beleg".into(), ..nach("endung:pdf", "Ablage/{jahr}") };
        assert!(sehen_mit(t.path(), &[r2], &weg, false, bald()).liste.is_empty());
    }

    #[test]
    fn angelegte_ordner_mit_anderem_darin_bleiben() {
        let t = ordner(&["a.pdf"]);
        let e = los(&sehen(t.path(), &[nach("endung:pdf", "X/Y")]), t.path());
        fs::write(t.path().join("X/fremd.txt"), "x").unwrap();
        umkehren(&e.schritt.unwrap(), t.path());
        assert!(t.path().join("a.pdf").exists() && !t.path().join("X/Y").exists() && t.path().join("X/fremd.txt").exists());
    }

    #[test]
    fn geaendertes_bleibt_liegen() {
        let t = ordner(&["a.pdf", "b.pdf", "c.pdf"]);
        let l = sehen(t.path(), &[nach("endung:pdf", "PDF")]);
        fs::write(t.path().join("a.pdf"), "länger als vorher, ganz anderer Inhalt").unwrap();
        fs::remove_file(t.path().join("b.pdf")).unwrap();
        let e = los(&l, t.path());
        assert_eq!(e.bericht.fehler.len(), 2, "{:?}", e.bericht.fehler);
        assert_eq!((e.bericht.erledigt, e.erledigt), (1, vec![l[2].merkwort()]));
        assert!(t.path().join("a.pdf").exists() && t.path().join("PDF/c.pdf").exists());
    }

    #[test]
    fn in_den_eigenen_ordner_aendert_nichts() {
        let t = ordner(&["a.pdf"]);
        let mut l = sehen(t.path(), &[nach("endung:pdf", "PDF")]);
        l[0].ziel = l[0].pfad.clone();
        let e = los(&l, t.path());
        assert!(e.schritt.is_none() && e.bericht.fehler.is_empty() && t.path().join("a.pdf").exists());
    }

    #[test]
    fn unsaubere_ziele_gehen_nicht() {
        let t = ordner(&["a.pdf"]);
        let mut l = sehen(t.path(), &[nach("endung:pdf", "PDF")]);
        for ziel in [format!("{}/PDF/../../raus.pdf", t.path().display()), "PDF/a.pdf".into()] {
            l[0].ziel = ziel;
            let e = los(&l, t.path());
            assert!(e.schritt.is_none() && e.bericht.fehler.len() == 1);
            assert!(t.path().join("a.pdf").exists());
        }
    }

    #[test]
    fn umbenannt_bleibt_es_dieselbe_datei() {
        let t = ordner(&["a.pdf"]);
        let r = [Regel { muster: "Beleg".into(), ..regel("endung:pdf") }];
        let vorher = sehen(t.path(), &r)[0].merkwort();
        if vorher.contains(":n:") {
            return; // Dateisystem ohne Geburtszeit
        }
        fs::rename(t.path().join("a.pdf"), t.path().join("z.pdf")).unwrap();
        assert_eq!(sehen(t.path(), &r)[0].merkwort(), vorher);
    }

    #[test]
    fn bestand_schreiben_und_lesen() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("tief/ordnerregeln.json");
        assert_eq!(laden(&datei), Bestand::default());
        let mut b = Bestand::default();
        b.setzen("/a", vec![nach("endung:pdf", "PDF"), nach("art:bilder", "Bilder")]);
        sichern(&datei, &mut b).unwrap();
        assert_eq!(laden(&datei), b);
        let (eins, zwei) = (b.ordner["/a"][0].clone(), b.ordner["/a"][1].clone());
        assert_ne!(eins.kennung, zwei.kennung);
        // Umsortiert, umbenannt oder ausgeschaltet bleibt es dieselbe Regel, mit anderer Aktion nicht
        let andere = Regel { ziel: "Sonst".into(), ..eins.clone() };
        b.setzen("/a", vec![Regel { name: "Neu".into(), an: false, ..zwei.clone() }, andere]);
        assert_eq!(b.ordner["/a"][0].kennung, zwei.kennung);
        assert_ne!(b.ordner["/a"][1].kennung, eins.kennung);
        assert_eq!(b.gueltige("/a").len(), 1);
        b.setzen("/a", Vec::new());
        assert!(b.ordner.is_empty());
    }

    #[test]
    fn kaputte_datei_geht_nicht_verloren() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("ordnerregeln.json");
        let kaputt = || fs::read_dir(t.path()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("kaputt"));
        fs::write(&datei, r#"{"ordner":{"/a":[{"text":"endung:pdf","ziel":"PDF","an":true},{"text":5}],"b":[]}}"#).unwrap();
        let mut b = laden(&datei);
        assert!(!b.heil);
        assert_eq!(b.gueltige("/a").len(), 1, "das Lesbare gilt");
        assert_eq!(b, laden(&datei), "auch ohne Kennung bleibt es dieselbe Regel");
        assert!(kaputt().is_none(), "Lesen ändert nichts");
        sichern(&datei, &mut b).unwrap();
        assert!(fs::read_to_string(kaputt().unwrap().path()).unwrap().contains(r#"{"text":5}"#));
        assert!(laden(&datei).heil);
        fs::write(&datei, "{ halb").unwrap();
        let b = laden(&datei);
        assert!(!b.heil && b.ordner.is_empty());
    }

    #[test]
    fn abgelehntes_merken() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("weg.json");
        let mut a = Abgelehnt::laden(&datei);
        a.dazu("/a", ["r:1".to_string(), "r:1".to_string(), "r:2".to_string()]);
        a.sichern(&datei).unwrap();
        let mut a = Abgelehnt::laden(&datei);
        assert_eq!(a.von("/a").len(), 2);
        assert!(a.von("/b").is_empty());
        a.dazu("/a", (0..GEMERKT).map(|n| format!("x:{n}")));
        assert_eq!(a.von("/a").len(), GEMERKT);
        assert!(!a.von("/a").contains("r:1"), "das Älteste fällt heraus");
        a.vergessen("/a");
        assert!(a.von("/a").is_empty());
        fs::write(&datei, "Unsinn").unwrap();
        assert_eq!(Abgelehnt::laden(&datei), Abgelehnt::default());
    }

    #[test]
    fn die_beispiele_gehen() {
        let l = beispiele("~/Bilder", "~/Dokumente");
        assert_eq!(l.len(), 3);
        assert!(l.iter().all(|r| !r.an && r.pruefen().is_ok()));
        // Eine frische Installationsdatei bleibt
        let t = ordner(&["paket.deb"]);
        assert!(sehen(t.path(), &[Regel { an: true, ..l[2].clone() }]).is_empty());
    }
}
