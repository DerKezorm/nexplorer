//! Papierkorb nach der freedesktop-Spezifikation (Trash 1.0), wie Dolphin und Nautilus ihn nutzen.
//!
//! Dateien im Heimverzeichnis-Laufwerk gehen nach `$XDG_DATA_HOME/Trash`, Dateien auf anderen Laufwerken in den
//! Papierkorb dieses Laufwerks (`$oben/.Trash/$uid` oder `$oben/.Trash-$uid`). Jede Datei bekommt eine `.trashinfo`
//! mit Herkunft und Zeit; damit lässt sie sich später zurücklegen (Rückgängig kommt mit Stufe 2).

use std::ffi::{CString, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::dateiop::{self, Stand, Steuerung};
use crate::{t, tf};
use percent_encoding::{percent_decode, percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Was in der .trashinfo unkodiert bleibt (RFC 2396 „unreserved“ und der Schrägstrich)
const UNKODIERT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// Wo eine Datei im Papierkorb gelandet ist
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weggelegt {
    pub herkunft: PathBuf,
    pub im_papierkorb: PathBuf,
    pub info: PathBuf,
    /// Der Text der Info. Steht darin inzwischen etwas anderes, ist der Papierkorb geleert und der Name neu vergeben.
    pub text: String,
}

impl Weggelegt {
    /// Liegt es noch im Papierkorb, und zwar genau dieses?
    pub fn noch_da(&self) -> bool {
        self.im_papierkorb.symlink_metadata().is_ok() && fs::read_to_string(&self.info).is_ok_and(|t| t == self.text)
    }
}

/// Legt eine Datei oder einen Ordner in den passenden Papierkorb.
pub fn wegwerfen(pfad: &Path) -> io::Result<Weggelegt> {
    let heim = heim_papierkorb().ok_or_else(|| io::Error::other(t!("Kein Heimverzeichnis")))?;
    wegwerfen_mit(pfad, &heim)
}

/// Wie [`wegwerfen`], mit vorgegebenem Heim-Papierkorb (für Tests).
pub fn wegwerfen_mit(pfad: &Path, heim_papierkorb: &Path) -> io::Result<Weggelegt> {
    let pfad = zum_wegwerfen(pfad)?;
    fs::create_dir_all(heim_papierkorb)?;
    let (steuerung, mut nichts) = (Steuerung::default(), |_: &Stand| {});
    match korb_von(&pfad, heim_papierkorb) {
        Korb::Heim => ablegen(&pfad, heim_papierkorb, &pfad, &steuerung, &mut nichts),
        Korb::Laufwerk(oben) => {
            let korb = laufwerks_papierkorb(&oben).map_err(|e| match e.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => kein_papierkorb(),
                _ => e,
            })?;
            ablegen(&pfad, &korb, &relativ_zu(&pfad, &oben), &steuerung, &mut nichts)
        }
        Korb::Keiner => Err(kein_papierkorb()),
    }
}

/// Wie [`wegwerfen`], für das, was nexplorer von sich aus weglegt (Ersetztes, rückgängig gemachte Kopien): Wo es keinen
/// Papierkorb gibt, kommt es in den im Heimverzeichnis, statt still zu verschwinden. Dafür muss es kopiert werden; bis
/// die Kopie sicher liegt, bleibt es an seinem Ort.
pub fn weglegen(
    pfad: &Path,
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> io::Result<Weggelegt> {
    let heim = match heim {
        Some(h) => h.to_path_buf(),
        None => heim_papierkorb().ok_or_else(|| io::Error::other(t!("Kein Heimverzeichnis")))?,
    };
    match wegwerfen_mit(pfad, &heim) {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {
            let pfad = zum_wegwerfen(pfad)?;
            ablegen(&pfad, &heim, &pfad, steuerung, melden)
        }
        r => r,
    }
}

/// Liegt `pfad` an einem Ort ohne Papierkorb (Netzlaufwerk, Arbeitsspeicher, oberster Ordner nicht beschreibbar)?
/// Legt nichts an.
pub fn fehlt(pfad: &Path) -> bool {
    let (Some(heim), Ok(pfad)) = (heim_papierkorb(), zum_wegwerfen(pfad)) else { return false };
    match korb_von(&pfad, &heim) {
        Korb::Heim => false,
        Korb::Laufwerk(oben) => {
            // SAFETY: getuid kann nicht fehlschlagen
            let uid = unsafe { libc::getuid() };
            let da = oben.join(format!(".Trash-{uid}")).is_dir() || oben.join(".Trash").join(uid.to_string()).is_dir();
            !da && !beschreibbar(&oben)
        }
        Korb::Keiner => true,
    }
}

/// [`fehlt`] für viele: von jedem Ordner fragt es nur den ersten Eintrag
pub fn fehlt_je_ordner(pfade: &[PathBuf]) -> impl Iterator<Item = bool> + '_ {
    let mut letzter = None;
    pfade.iter().filter(move |p| std::mem::replace(&mut letzter, p.parent()) != p.parent()).map(|p| fehlt(p))
}

fn beschreibbar(ordner: &Path) -> bool {
    // SAFETY: gültiger, nullterminierter Pfad
    CString::new(ordner.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0)
}

fn kein_papierkorb() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, t!("Hier gibt es keinen Papierkorb. Umschalt+Entf löscht endgültig."))
}

/// Der volle Pfad, wenn es den Eintrag gibt und er sich wegwerfen lässt
fn zum_wegwerfen(pfad: &Path) -> io::Result<PathBuf> {
    let pfad = crate::adresse::voll(pfad, None);
    fs::symlink_metadata(&pfad)?;
    if pfad.parent().is_none() {
        return Err(io::Error::other(t!("Root (/) lässt sich nicht wegwerfen")));
    }
    Ok(pfad)
}

/// Der Pfad ab dem obersten Ordner des Laufwerks, wie ihn dessen Papierkorb sich merkt
fn relativ_zu(pfad: &Path, oben: &Path) -> PathBuf {
    let echt = pfad.parent().and_then(|o| fs::canonicalize(o).ok()).zip(pfad.file_name()).map(|(o, n)| o.join(n));
    let echt = echt.as_deref().unwrap_or(pfad);
    echt.strip_prefix(oben).map_or_else(|_| pfad.to_path_buf(), Path::to_path_buf)
}

/// Der Papierkorb, in den etwas gehört
#[derive(Debug, PartialEq, Eq)]
enum Korb {
    Heim,
    /// Der im obersten Ordner dieses Laufwerks
    Laufwerk(PathBuf),
    Keiner,
}

fn korb_von(pfad: &Path, heim: &Path) -> Korb {
    // Der Heim-Papierkorb kann noch fehlen: dann zählt der nächste Ordner darüber, den es gibt
    let heim = heim.ancestors().find_map(|o| fs::canonicalize(o).ok()).unwrap_or_else(|| heim.to_path_buf());
    let geraet = |p: &Path| fs::symlink_metadata(p).ok().map(|d| d.dev());
    if geraet(pfad).is_some_and(|g| geraet(&heim) == Some(g)) {
        return Korb::Heim;
    }
    let ordner = pfad.parent().unwrap_or(Path::new("/"));
    let ordner = fs::canonicalize(ordner).unwrap_or_else(|_| ordner.to_path_buf());
    korb_waehlen(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(), &ordner, &heim)
}

/// Nach dem Einhängepunkt, nicht nach der Gerätenummer: Ein btrfs-Subvolume hat eine eigene Nummer, gehört aber zum
/// Laufwerk darüber. Ein Papierkorb in ihm wäre einer, den niemand findet.
fn korb_waehlen(mountinfo: &str, ordner: &Path, heim: &Path) -> Korb {
    let Some((punkt, art, quelle)) = crate::laufwerk::einhaengung(mountinfo, ordner) else { return Korb::Keiner };
    if crate::laufwerk::einhaengung(mountinfo, heim).is_some_and(|(p, _, _)| p == punkt) {
        Korb::Heim
    } else if echtes_laufwerk(&art, &quelle) {
        Korb::Laufwerk(punkt)
    } else {
        Korb::Keiner
    }
}

/// Nur auf echten Laufwerken gibt es einen Papierkorb: Den auf Netzlaufwerken und im Arbeitsspeicher würde nexplorer
/// weder zeigen noch leeren.
fn echtes_laufwerk(art: &str, quelle: &str) -> bool {
    crate::eigenschaften::AUF_DER_PLATTE.contains(&art) || (quelle.starts_with("/dev/") && quelle != "/dev/fuse")
}

/// Legt `pfad` in den Ordner `papierkorb`; `herkunft_im_info` steht als alter Ort in der `.trashinfo`
fn ablegen(
    pfad: &Path,
    papierkorb: &Path,
    herkunft_im_info: &Path,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> io::Result<Weggelegt> {
    let dateien = papierkorb.join("files");
    let infos = papierkorb.join("info");
    for o in [papierkorb, dateien.as_path(), infos.as_path()] {
        if !o.is_dir() {
            DirBuilder::new().recursive(true).mode(0o700).create(o)?;
        }
    }

    let name = pfad.file_name().ok_or_else(|| io::Error::other(t!("Pfad ohne Namen")))?;
    let name = platz_lassen(name);
    let datum = jetzt_lokal();
    let inhalt = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(herkunft_im_info.as_os_str().as_bytes(), UNKODIERT),
        datum
    );

    // Freien Namen über die .trashinfo belegen (create_new schließt Wettläufe mit anderen Programmen aus)
    for n in 1.. {
        let kandidat = if n == 1 { name.clone() } else { nummeriert(&name, n) };
        let mut info_name = kandidat.clone();
        info_name.push(".trashinfo");
        let info = infos.join(&info_name);
        let ziel = dateien.join(&kandidat);
        match OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut f) => {
                if ziel.symlink_metadata().is_ok() {
                    // Verwaiste Datei ohne Info: Namen nicht nehmen
                    drop(f);
                    let _ = fs::remove_file(&info);
                    continue;
                }
                f.write_all(inhalt.as_bytes())?;
                drop(f);
                let r = match dateiop::umbenennen_sicher(pfad, &ziel) {
                    // Ein Subvolume oder ein anderes Laufwerk: kopieren (auf btrfs ohne Daten zu bewegen)
                    Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                        dateiop::verschieben_nach(pfad, &ziel, steuerung, melden)
                    }
                    r => r,
                };
                if let Err(e) = r {
                    // Liegt schon etwas im Papierkorb, bleibt seine Info: sonst fände es niemand
                    if ziel.symlink_metadata().is_err() {
                        let _ = fs::remove_file(&info);
                    }
                    return Err(e);
                }
                return Ok(Weggelegt { herkunft: pfad.to_path_buf(), im_papierkorb: ziel, info, text: inhalt });
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Ein Eintrag im Papierkorb, so wie seine `.trashinfo` ihn beschreibt
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImPapierkorb {
    /// Der Name, den die Datei vorher hatte
    pub name: OsString,
    /// Wo sie vorher lag (immer ein voller Pfad)
    pub herkunft: PathBuf,
    pub geloescht: Option<SystemTime>,
    /// Die Datei selbst, unter `files/`
    pub datei: PathBuf,
    pub info: PathBuf,
}

/// Was so lange im Papierkorb liegt, schlägt nexplorer zum endgültigen Löschen vor
pub const ALT_TAGE: u64 = 30;

/// Liegt etwas, das zu `geloescht` hineinkam, schon länger als [`ALT_TAGE`] im Papierkorb? Ohne Datum: nein.
pub fn ist_alt(geloescht: Option<SystemTime>, jetzt: SystemTime) -> bool {
    geloescht.and_then(|g| jetzt.duration_since(g).ok()).is_some_and(|d| d.as_secs() > ALT_TAGE * 86400)
}

/// Alles aus allen Papierkörben dieses Benutzers: dem im Heimverzeichnis und denen der eingehängten Laufwerke.
pub fn inhalt() -> Vec<ImPapierkorb> {
    let mut alles = Vec::new();
    if let Some(heim) = heim_papierkorb() {
        alles.extend(inhalt_von(&heim, None));
    }
    for (korb, oben) in laufwerks_papierkoerbe() {
        alles.extend(inhalt_von(&korb, Some(&oben)));
    }
    alles
}

/// Was früher genau hier lag: Einträge der Papierkörbe mit der Herkunft `pfad` (ersetzt, gelöscht oder umgebaut).
pub fn von_hier(pfad: &Path) -> Vec<ImPapierkorb> {
    let mut aus = heim_papierkorb().map(|h| von_hier_in(&h, None, pfad)).unwrap_or_default();
    for (korb, oben) in laufwerks_papierkoerbe() {
        if pfad.starts_with(&oben) {
            aus.extend(von_hier_in(&korb, Some(&oben), pfad));
        }
    }
    aus
}

/// Wie [`von_hier`], aus einem Papierkorb. Gelesen werden nur Infos, deren Name so anfängt wie der von `pfad`: Jedes
/// Programm hängt seine Nummer dahinter („Brief 2.pdf“, „Brief.2.pdf“), und ein voller Papierkorb hielte sonst das Menü auf.
pub fn von_hier_in(korb: &Path, oben: Option<&Path>, pfad: &Path) -> Vec<ImPapierkorb> {
    let Some(name) = pfad.file_name().map(|n| n.as_bytes()) else { return Vec::new() };
    let punkt = name.iter().skip(1).position(|b| *b == b'.').map_or(name.len(), |i| i + 1);
    let anfang = &name[..punkt.min(100)];
    let mut aus = lesen(korb, oben, |n| n.starts_with(anfang));
    aus.retain(|e| e.herkunft == pfad);
    aus
}

/// Der Inhalt eines Papierkorbs. `oben`: der oberste Ordner seines Laufwerks, wenn die Pfade darin relativ sind.
/// Dateien ohne `.trashinfo` und Infos ohne Datei bleiben außen vor.
pub fn inhalt_von(korb: &Path, oben: Option<&Path>) -> Vec<ImPapierkorb> {
    lesen(korb, oben, |_| true)
}

/// `welche`: nach dem Namen im Papierkorb, bevor die Info gelesen wird
fn lesen(korb: &Path, oben: Option<&Path>, welche: impl Fn(&[u8]) -> bool) -> Vec<ImPapierkorb> {
    let Ok(infos) = fs::read_dir(korb.join("info")) else { return Vec::new() };
    let mut liste = Vec::new();
    for info in infos.flatten() {
        let info = info.path();
        let Some(stamm) = info.file_name().and_then(|n| n.as_bytes().strip_suffix(b".trashinfo")) else { continue };
        if !welche(stamm) {
            continue;
        }
        let datei = korb.join("files").join(std::ffi::OsStr::from_bytes(stamm));
        if datei.symlink_metadata().is_err() {
            continue;
        }
        // Auch der Papierkorb eines fremden Sticks: nur gewöhnliche kleine Dateien
        let Ok(text) = crate::begrenzt::datei(&info, 64 * 1024).map(|d| String::from_utf8_lossy(&d).into_owned()) else { continue };
        let Some((herkunft, geloescht)) = info_lesen(&text) else { continue };
        let herkunft = match oben {
            Some(o) if herkunft.is_relative() => o.join(herkunft),
            _ => herkunft,
        };
        let Some(name) = herkunft.file_name().map(|n| n.to_os_string()) else { continue };
        liste.push(ImPapierkorb { name, herkunft, geloescht, datei, info });
    }
    liste
}

/// Path und DeletionDate aus dem Text einer `.trashinfo`
fn info_lesen(text: &str) -> Option<(PathBuf, Option<SystemTime>)> {
    let mut im_abschnitt = false;
    let (mut pfad, mut datum) = (None, None);
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.starts_with('[') {
            im_abschnitt = zeile == "[Trash Info]";
        } else if im_abschnitt {
            if let Some(w) = zeile.strip_prefix("Path=") {
                pfad = Some(PathBuf::from(OsString::from_vec(percent_decode(w.as_bytes()).collect())));
            } else if let Some(w) = zeile.strip_prefix("DeletionDate=") {
                datum = zeit_lesen(w);
            }
        }
    }
    pfad.filter(|p| !p.as_os_str().is_empty()).map(|p| (p, datum))
}

/// `YYYY-MM-DDThh:mm:ss` in Ortszeit
fn zeit_lesen(text: &str) -> Option<SystemTime> {
    let zahl = |von: usize, bis: usize| text.get(von..bis)?.parse::<i32>().ok();
    if text.len() < 19 {
        return None;
    }
    // SAFETY: mktime mit einer eigenen, vollständig belegten Struktur
    let sekunden = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = zahl(0, 4)? - 1900;
        tm.tm_mon = zahl(5, 7)? - 1;
        tm.tm_mday = zahl(8, 10)?;
        tm.tm_hour = zahl(11, 13)?;
        tm.tm_min = zahl(14, 16)?;
        tm.tm_sec = zahl(17, 19)?;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm)
    };
    (sekunden >= 0).then(|| UNIX_EPOCH + Duration::from_secs(sekunden as u64))
}

/// Legt einen Eintrag an seinen alten Platz zurück. Fehlt der Ordner dort, wird er angelegt. Liegt dort schon etwas
/// mit dem Namen, bleibt alles, wie es ist.
pub fn zuruecklegen(eintrag: &ImPapierkorb) -> io::Result<PathBuf> {
    zuruecklegen_mit(eintrag, &Steuerung::default(), &mut |_| {})
}

/// Wie [`zuruecklegen`], mit Fortschritt und Abbruch: Aus dem Heim-Papierkorb auf ein anderes Laufwerk wird kopiert.
pub fn zuruecklegen_mit(
    eintrag: &ImPapierkorb,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> io::Result<PathBuf> {
    let ziel = &eintrag.herkunft;
    if ziel.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            tf!("„{}“ gibt es dort schon", ziel.display()),
        ));
    }
    // Legt fehlende Ordner an, überschreibt nie und kopiert, wenn die Herkunft auf einem anderen Laufwerk liegt
    dateiop::verschieben_nach(&eintrag.datei, ziel, steuerung, melden)?;
    let _ = fs::remove_file(&eintrag.info);
    Ok(ziel.clone())
}

/// Löscht einen Eintrag aus dem Papierkorb, ohne Rückweg.
pub fn endgueltig(eintrag: &ImPapierkorb) -> io::Result<()> {
    dateiop::entfernen(&eintrag.datei)?;
    let _ = fs::remove_file(&eintrag.info);
    Ok(())
}

/// Papierkörbe auf anderen Laufwerken, die es schon gibt, mit dem obersten Ordner ihres Laufwerks. Nur echte
/// Laufwerke, dieselben, auf denen [`wegwerfen`] einen anlegt: Netzlaufwerke können hängen.
fn laufwerks_papierkoerbe() -> Vec<(PathBuf, PathBuf)> {
    let heim_geraet = heim_papierkorb().and_then(|h| h.parent().and_then(|p| fs::metadata(p).ok())).map(|m| m.dev());
    // SAFETY: getuid kann nicht fehlschlagen
    let uid = unsafe { libc::getuid() };
    let Ok(text) = fs::read_to_string("/proc/self/mounts") else { return Vec::new() };
    let mut gesehen = std::collections::HashSet::new();
    let mut koerbe = Vec::new();
    for zeile in text.lines() {
        let mut felder = zeile.split(' ');
        let (Some(geraet), Some(ort), Some(art)) = (felder.next(), felder.next(), felder.next()) else { continue };
        if !echtes_laufwerk(art, geraet) {
            continue;
        }
        let oben = PathBuf::from(einhaengepunkt(ort));
        let Ok(m) = fs::metadata(&oben) else { continue };
        if Some(m.dev()) == heim_geraet || !gesehen.insert(m.dev()) {
            continue;
        }
        for korb in [oben.join(".Trash").join(uid.to_string()), oben.join(format!(".Trash-{uid}"))] {
            if korb.is_dir() {
                koerbe.push((korb, oben.clone()));
            }
        }
    }
    koerbe
}

/// /proc/mounts schreibt Leerzeichen und Ähnliches als `\040` (oktal)
fn einhaengepunkt(text: &str) -> OsString {
    let b = text.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            aus.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    OsString::from_vec(aus)
}

/// Der Heim-Papierkorb, angelegt, falls es ihn noch nicht gibt (zum Beobachten)
pub fn heim_info_ordner() -> Option<PathBuf> {
    let info = heim_papierkorb()?.join("info");
    if !info.is_dir() {
        DirBuilder::new().recursive(true).mode(0o700).create(&info).ok()?;
    }
    Some(info)
}

fn heim_papierkorb() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Trash"))
}

/// Der Name im Papierkorb braucht Platz für „ 2“ und „.trashinfo“; wie die Datei hieß, steht in der Info
fn platz_lassen(name: &std::ffi::OsStr) -> OsString {
    const HOECHSTENS: usize = 230;
    if name.len() <= HOECHSTENS {
        return name.to_os_string();
    }
    let endung = Path::new(name).extension().filter(|e| e.len() < 20);
    let mut kurz = crate::teile::kuerzen(name, HOECHSTENS - endung.map_or(0, |e| e.len() + 1)).to_os_string();
    if let Some(e) = endung {
        kurz.push(".");
        kurz.push(e);
    }
    kurz
}

/// „name 2.txt“, „Ordner 3“ …
fn nummeriert(name: &std::ffi::OsStr, n: usize) -> OsString {
    let p = Path::new(name);
    match (p.file_stem(), p.extension()) {
        (Some(stamm), Some(endung)) => {
            let mut s = stamm.to_os_string();
            s.push(format!(" {n}."));
            s.push(endung);
            s
        }
        _ => {
            let mut s = name.to_os_string();
            s.push(format!(" {n}"));
            s
        }
    }
}

/// Papierkorb eines Laufwerks: `.Trash/$uid`, wenn der Verwalter `.Trash` richtig angelegt hat (Ordner, keine
/// Verknüpfung, Sticky-Bit), sonst `.Trash-$uid`.
fn laufwerks_papierkorb(oben: &Path) -> io::Result<PathBuf> {
    // SAFETY: getuid kann nicht fehlschlagen
    let uid = unsafe { libc::getuid() };
    let gemeinsam = oben.join(".Trash");
    if let Ok(d) = fs::symlink_metadata(&gemeinsam) {
        if d.is_dir() && d.permissions().mode() & 0o1000 != 0 {
            let eigener = gemeinsam.join(uid.to_string());
            if eigener.is_dir() || DirBuilder::new().mode(0o700).create(&eigener).is_ok() {
                return Ok(eigener);
            }
        }
    }
    let eigener = oben.join(format!(".Trash-{uid}"));
    if !eigener.is_dir() {
        DirBuilder::new().mode(0o700).create(&eigener)?;
    }
    Ok(eigener)
}

/// Ortszeit als `YYYY-MM-DDThh:mm:ss`, wie die Spezifikation sie will.
fn jetzt_lokal() -> String {
    // SAFETY: time und localtime_r mit gültigen Zeigern auf eigene Variablen
    unsafe {
        let jetzt = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&jetzt, &mut tm);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_ist_was_laenger_als_dreissig_tage_liegt() {
        let jetzt = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100 * 86400);
        let vor = |sekunden: u64| Some(jetzt - std::time::Duration::from_secs(sekunden));
        assert!(ist_alt(vor(30 * 86400 + 1), jetzt));
        assert!(!ist_alt(vor(30 * 86400), jetzt));
        // Ohne Datum oder aus der Zukunft (falsch gehende Uhr) wird nichts vorgeschlagen
        assert!(!ist_alt(None, jetzt) && !ist_alt(Some(jetzt + std::time::Duration::from_secs(99 * 86400)), jetzt));
    }

    #[test]
    fn legt_datei_mit_info_in_den_papierkorb() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let datei = tmp.path().join("Übersicht – 50% #1.txt");
        fs::write(&datei, "inhalt").unwrap();

        let w = wegwerfen_mit(&datei, &korb).unwrap();
        assert!(!datei.exists());
        assert_eq!(w.im_papierkorb, korb.join("files/Übersicht – 50% #1.txt"));
        assert_eq!(fs::read_to_string(&w.im_papierkorb).unwrap(), "inhalt");

        let info = fs::read_to_string(&w.info).unwrap();
        let zeilen: Vec<_> = info.lines().collect();
        assert_eq!(zeilen[0], "[Trash Info]");
        let erwartet = format!(
            "Path={}/%C3%9Cbersicht%20%E2%80%93%2050%25%20%231.txt",
            tmp.path().display()
        );
        assert_eq!(zeilen[1], erwartet);
        let datum = zeilen[2].strip_prefix("DeletionDate=").unwrap();
        assert_eq!((datum.len(), &datum[10..11]), (19, "T"));
        assert!(w.noch_da());
        // Geleert, und derselbe Name wieder vergeben: nicht mehr dieses
        fs::write(&w.info, "[Trash Info]\nPath=/anderswo/Bericht.txt\nDeletionDate=2026-12-18T10:30:00\n").unwrap();
        assert!(!w.noch_da());
        assert_eq!(fs::metadata(korb.join("files")).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn gleiche_namen_werden_nummeriert() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let mut ziele = Vec::new();
        for _ in 0..3 {
            let d = tmp.path().join("bericht.txt");
            fs::write(&d, "x").unwrap();
            ziele.push(wegwerfen_mit(&d, &korb).unwrap().im_papierkorb);
        }
        let namen: Vec<_> = ziele.iter().map(|z| z.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(namen, ["bericht.txt", "bericht 2.txt", "bericht 3.txt"]);
        assert!(korb.join("info/bericht 3.txt.trashinfo").exists());
    }

    #[test]
    fn ordner_samt_inhalt() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let ordner = tmp.path().join("Projekt");
        fs::create_dir_all(ordner.join("tief/drin")).unwrap();
        fs::write(ordner.join("tief/drin/a"), "a").unwrap();
        let w = wegwerfen_mit(&ordner, &korb).unwrap();
        assert!(!ordner.exists());
        assert!(w.im_papierkorb.join("tief/drin/a").exists());
    }

    #[test]
    fn fehlende_datei_ist_ein_fehler_ohne_reste() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        assert!(wegwerfen_mit(&tmp.path().join("gibt es nicht"), &korb).is_err());
        assert!(!korb.join("info").exists() || fs::read_dir(korb.join("info")).unwrap().next().is_none());
    }

    #[test]
    fn auflisten_und_zuruecklegen() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let ordner = tmp.path().join("Arbeit/Projekt");
        fs::create_dir_all(&ordner).unwrap();
        for _ in 0..2 {
            fs::write(ordner.join("Übersicht 50%.txt"), "x").unwrap();
            wegwerfen_mit(&ordner.join("Übersicht 50%.txt"), &korb).unwrap();
        }
        let mut liste = inhalt_von(&korb, None);
        liste.sort_by(|a, b| a.datei.cmp(&b.datei));
        assert_eq!(liste.len(), 2);
        assert!(liste.iter().all(|e| e.name == "Übersicht 50%.txt" && e.herkunft == ordner.join("Übersicht 50%.txt")));
        let vor_kurzem = SystemTime::now() - Duration::from_secs(60);
        assert!(liste[0].geloescht.is_some_and(|t| t > vor_kurzem));

        // Ordner ist inzwischen weg: wird wieder angelegt
        fs::remove_dir_all(tmp.path().join("Arbeit")).unwrap();
        assert_eq!(zuruecklegen(&liste[0]).unwrap(), ordner.join("Übersicht 50%.txt"));
        assert!(!liste[0].info.exists() && !liste[0].datei.exists());
        // Der zweite fände seinen Platz besetzt
        assert_eq!(zuruecklegen(&liste[1]).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(liste[1].datei.exists() && liste[1].info.exists());

        endgueltig(&liste[1]).unwrap();
        assert!(inhalt_von(&korb, None).is_empty());
    }

    #[test]
    fn info_mit_relativem_pfad_und_kaputte() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join(".Trash-1000");
        fs::create_dir_all(korb.join("files/Ordner")).unwrap();
        fs::create_dir_all(korb.join("info")).unwrap();
        fs::write(korb.join("info/Ordner.trashinfo"), "[Trash Info]\nPath=Fotos/Ordner\nDeletionDate=2026-12-18T10:30:00\n").unwrap();
        // ohne Datei, ohne Pfad, Datei ohne Info
        fs::write(korb.join("info/weg.trashinfo"), "[Trash Info]\nPath=/a/weg\n").unwrap();
        fs::write(korb.join("files/kaputt"), "").unwrap();
        fs::write(korb.join("info/kaputt.trashinfo"), "[Trash Info]\nDeletionDate=2026-12-18T10:30:00\n").unwrap();
        fs::write(korb.join("files/ohne-info"), "").unwrap();

        let liste = inhalt_von(&korb, Some(Path::new("/media/stick")));
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].herkunft, Path::new("/media/stick/Fotos/Ordner"));
        assert_eq!(liste[0].name, "Ordner");
        assert!(liste[0].geloescht.is_some());
    }

    #[test]
    fn zeiten_und_einhaengepunkte() {
        let jetzt = jetzt_lokal();
        let gelesen = zeit_lesen(&jetzt).unwrap();
        let abstand = SystemTime::now().duration_since(gelesen).unwrap_or_default();
        assert!(abstand < Duration::from_secs(5), "{jetzt}");
        assert_eq!(zeit_lesen("Unsinn"), None);
        assert_eq!(einhaengepunkt("/run/media/m/Mein\\040Stick"), "/run/media/m/Mein Stick");
    }

    #[test]
    fn sehr_lange_namen_passen_hinein() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let datei = tmp.path().join("ü".repeat(125) + ".txt");
        for _ in 0..2 {
            fs::write(&datei, "x").unwrap();
            let w = wegwerfen_mit(&datei, &korb).unwrap();
            assert!(w.im_papierkorb.to_str().is_some_and(|n| n.ends_with(".txt")));
        }
        let liste = inhalt_von(&korb, None);
        assert_eq!(liste.len(), 2);
        assert!(liste.iter().all(|e| e.herkunft == datei));
        zuruecklegen(&liste[0]).unwrap();
        assert!(datei.exists());
    }

    #[test]
    fn papierkorb_nur_auf_echten_laufwerken() {
        let info = "\
22 1 0:20 /@ / rw - btrfs /dev/nvme0n1p2 rw,subvol=/@
23 22 0:20 /@home /home rw - btrfs /dev/nvme0n1p2 rw,subvol=/@home
24 22 0:30 / /tmp rw - tmpfs tmpfs rw
25 23 0:31 / /home/m/nas rw - cifs //nas/daten rw
26 23 0:32 / /home/m/cloud rw - fuse.rclone wolke: rw
27 22 8:17 / /run/media/m/Mein\\040Stick rw - vfat /dev/sdb1 rw
28 22 0:33 / /tank rw - zfs tank/daten rw
29 22 0:34 / /run/portal rw - fuse.portal /dev/fuse rw
";
        let heim = Path::new("/home/m/.local/share/Trash");
        let wahl = |p: &str| korb_waehlen(info, Path::new(p), heim);
        assert_eq!(wahl("/home/m/Bilder"), Korb::Heim);
        // Ein Subvolume steht nicht in der Liste: es gehört zum Laufwerk darüber
        assert_eq!(wahl("/home/m/projekte/subvolume/tief"), Korb::Heim);
        assert_eq!(wahl("/srv/subvolume"), Korb::Laufwerk("/".into()));
        assert_eq!(wahl("/run/media/m/Mein Stick/Fotos"), Korb::Laufwerk("/run/media/m/Mein Stick".into()));
        assert_eq!(wahl("/tank/x"), Korb::Laufwerk("/tank".into()));
        for ohne in ["/tmp/x", "/home/m/nas/x", "/home/m/cloud", "/run/portal/doc"] {
            assert_eq!(wahl(ohne), Korb::Keiner, "{ohne}");
        }
        // So fragt es die Oberfläche vor dem Löschen
        assert!(fehlt(Path::new("/proc/version")));
        let daheim = heim_papierkorb().unwrap().ancestors().find(|o| o.exists()).unwrap().to_path_buf();
        assert!(!fehlt(&daheim), "{daheim:?}");
    }

    #[test]
    fn ohne_papierkorb_bleibt_es_liegen_oder_kommt_ins_heim() {
        // Neben dem Testprogramm der „Heim-Papierkorb“, im Arbeitsspeicher die Datei
        let Some((heim, speicher)) = dateiop::tests::zwei_laufwerke() else { return };
        let korb = heim.path().join("Trash");
        let art = crate::laufwerk::einhaengung(&fs::read_to_string("/proc/self/mountinfo").unwrap(), speicher.path());
        if art.is_none_or(|(_, art, _)| art != "tmpfs") {
            return;
        }
        let ordner = speicher.path().join("Ordner");
        fs::create_dir(&ordner).unwrap();
        fs::write(ordner.join("a"), "a").unwrap();
        let e = wegwerfen_mit(&ordner, &korb).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
        assert!(ordner.join("a").exists());
        // Was nexplorer selbst weglegt, kommt in den Heim-Papierkorb, mit seinem vollen alten Ort
        let w = weglegen(&ordner, Some(&korb), &Steuerung::default(), &mut |_| {}).unwrap();
        assert!(!ordner.exists());
        assert_eq!(fs::read_to_string(w.im_papierkorb.join("a")).unwrap(), "a");
        let liste = inhalt_von(&korb, None);
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].herkunft, ordner);
        zuruecklegen(&liste[0]).unwrap();
        assert_eq!(fs::read_to_string(ordner.join("a")).unwrap(), "a");
        assert!(inhalt_von(&korb, None).is_empty());
        // Abgebrochen: alles bleibt, wo es war
        let st = Steuerung::default();
        st.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(weglegen(&ordner, Some(&korb), &st, &mut |_| {}).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(ordner.join("a").exists() && fs::read_dir(korb.join("info")).unwrap().next().is_none());
    }

    #[test]
    fn schreibgeschuetzter_ordner_geht_endgueltig_weg() {
        let tmp = tempfile::tempdir().unwrap();
        let korb = tmp.path().join("Trash");
        let ordner = tmp.path().join("cache");
        fs::create_dir_all(ordner.join("tief")).unwrap();
        fs::write(ordner.join("tief/a"), "a").unwrap();
        for o in [ordner.join("tief"), ordner.clone()] {
            fs::set_permissions(o, fs::Permissions::from_mode(0o555)).unwrap();
        }
        wegwerfen_mit(&ordner, &korb).unwrap();
        endgueltig(&inhalt_von(&korb, None)[0]).unwrap();
        assert!(fs::read_dir(korb.join("files")).unwrap().next().is_none());
    }

    #[test]
    fn nummern_vor_der_endung() {
        assert_eq!(nummeriert("a.tar.gz".as_ref(), 2), "a.tar 2.gz");
        assert_eq!(nummeriert("Ordner".as_ref(), 3), "Ordner 3");
        assert_eq!(nummeriert(".bashrc".as_ref(), 2), ".bashrc 2");
    }
}
