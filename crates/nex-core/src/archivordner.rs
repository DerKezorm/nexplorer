//! Archive wie Ordner: ZIP, TAR (auch .gz, .xz, .zst, .bz2), 7z, RAR und was libarchive sonst liest, lassen sich
//! betreten, durchblättern und durchsuchen, ohne sie zu entpacken. Nur lesen: Ändern heißt erst entpacken.
//!
//! Ein Ort im Archiv ist ein gewöhnlicher Pfad durch die Archivdatei hindurch: `/home/a/Paket.zip/Fotos/b.jpg`.
//! So zeigt die Pfadleiste „Paket.zip › Fotos“, und Zurück, Vor und Hoch gehen wie sonst. Ein Archiv im Archiv geht
//! genauso (`Paket.zip/innen.tar.gz/x`): es wird dafür herausgeholt.
//!
//! Die Liste liest libarchive selbst (die Bibliothek hinter bsdtar): Namen genau so, wie sie im Archiv stehen,
//! Größe, Zeit, Art, und ob ein Eintrag verschlüsselt ist. Bei ZIP und 7z steht das im Verzeichnis am Ende, also
//! auch bei Gigabytes in Millisekunden; TAR muss einmal ganz durchgelesen werden. Gelesenes bleibt im Speicher, bis
//! sich die Datei ändert.
//!
//! Was ein Programm braucht, holt bsdtar gezielt nach `~/.cache/nexplorer/archive/<Archiv>/…`: zum Ansehen
//! (Öffnen, Schnellansicht) nach `ansehen/`, schreibgeschützt, damit ein Programm warnt, dass Änderungen nicht ins
//! Archiv zurückgehen; zum Kopieren und Herausziehen nach `kopie/`, wie es im Archiv steht (sonst wären auch die
//! Kopien schreibgeschützt). Ältere Ablagen räumt `aufraeumen` nach einem Tag weg.

use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::archiv;
use crate::archivpasswort::{self, Geheim, PASSWORT};
use crate::siebenzip;
use crate::dateiop::{self, Stand, Steuerung};
use crate::eintrag::{self, Eintrag};
use crate::suche::Anfrage;
use crate::{sprache, t, tf};

/// Was libarchive für das Lesen der Liste bietet (nur der kleine Teil, der hier gebraucht wird)
mod ffi {
    use std::ffi::{c_char, c_int, c_long, c_void};

    pub const OK: c_int = 0;
    pub const EOF: c_int = 1;
    pub const RETRY: c_int = -10;
    pub const WARN: c_int = -20;
    pub const FAILED: c_int = -25;

    pub const FORMAT_MASKE: c_int = 0xff0000;
    pub const FORMAT_ZIP: c_int = 0x50000;

    pub const AE_IFMT: u32 = 0o170000;
    pub const AE_IFDIR: u32 = 0o040000;
    pub const AE_IFLNK: u32 = 0o120000;

    #[link(name = "archive")]
    extern "C" {
        pub fn archive_read_new() -> *mut c_void;
        pub fn archive_read_support_filter_all(a: *mut c_void) -> c_int;
        pub fn archive_read_support_format_all(a: *mut c_void) -> c_int;
        pub fn archive_read_set_options(a: *mut c_void, optionen: *const c_char) -> c_int;
        pub fn archive_read_add_passphrase(a: *mut c_void, passwort: *const c_char) -> c_int;
        pub fn archive_read_data(a: *mut c_void, puffer: *mut c_void, groesse: usize) -> isize;
        pub fn archive_read_open_filename(a: *mut c_void, name: *const c_char, block: usize) -> c_int;
        pub fn archive_read_next_header(a: *mut c_void, eintrag: *mut *mut c_void) -> c_int;
        pub fn archive_read_free(a: *mut c_void) -> c_int;
        pub fn archive_format(a: *mut c_void) -> c_int;
        pub fn archive_error_string(a: *mut c_void) -> *const c_char;
        pub fn archive_entry_pathname(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_pathname_utf8(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_symlink(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_hardlink(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_hardlink_utf8(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_symlink_utf8(e: *mut c_void) -> *const c_char;
        pub fn archive_entry_filetype(e: *mut c_void) -> u32;
        pub fn archive_entry_perm(e: *mut c_void) -> u32;
        pub fn archive_entry_size(e: *mut c_void) -> i64;
        pub fn archive_entry_size_is_set(e: *mut c_void) -> c_int;
        pub fn archive_entry_mtime(e: *mut c_void) -> libc::time_t;
        pub fn archive_entry_mtime_nsec(e: *mut c_void) -> c_long;
        pub fn archive_entry_mtime_is_set(e: *mut c_void) -> c_int;
        pub fn archive_entry_is_encrypted(e: *mut c_void) -> c_int;
    }
}

/// Mehr Einträge liest nexplorer nicht: jeder kostet Speicher, und ein winziges Archiv kann Milliarden nennen
pub(crate) const EINTRAEGE_HOECHSTENS: usize = 2_000_000;

/// Ein Eintrag, wie er im Archiv steht
#[derive(Clone, Debug, PartialEq)]
pub struct Archiveintrag {
    /// Der Ort im Archiv ohne „./“ vorn und Schrägstrich hinten: „Fotos/Urlaub/b.txt“
    pub pfad: String,
    pub ordner: bool,
    /// Bei Verknüpfungen, wohin sie zeigen
    pub verknuepfung: Option<String>,
    /// Bei harten Verknüpfungen (TAR) der Ort im Archiv, an dem der Inhalt steht
    pub hart: Option<String>,
    /// Steht mit „/“ vorn im Archiv (`pfad` hat es nicht); wer es herausholt, muss es so nennen
    pub absolut: bool,
    pub groesse: u64,
    pub geaendert: Option<SystemTime>,
    /// Rechte (die unteren 12 Bits)
    pub modus: u32,
    pub verschluesselt: bool,
}

impl Archiveintrag {
    pub fn name(&self) -> &str {
        self.pfad.rsplit('/').next().unwrap_or(&self.pfad)
    }

    /// Der Ordner im Archiv, in dem er steht („“ ganz oben)
    fn oben(&self) -> &str {
        self.pfad.rsplit_once('/').map_or("", |(o, _)| o)
    }

    fn ordner_ohne_angaben(pfad: String) -> Archiveintrag {
        Archiveintrag {
            pfad,
            ordner: true,
            verknuepfung: None,
            hart: None,
            absolut: false,
            groesse: 0,
            geaendert: None,
            modus: 0o755,
            verschluesselt: false,
        }
    }
}

/// Der ganze Inhalt eines Archivs, nach Orten sortiert, mit allen Ordnern (auch denen, die nur in den Pfaden stehen)
#[derive(Debug, Default)]
pub struct Inhalt {
    pub eintraege: Vec<Archiveintrag>,
    /// Auch die Namen sind verschlüsselt (7z, RAR): ohne Passwort ist nicht einmal die Liste zu sehen
    pub namen_geheim: bool,
    /// Ein ZIP aus einem alten Windows: Die Namen stehen in dessen Zeichensatz darin, und wer es liest, muss ihn nennen
    /// ([`ALTE_NAMEN`])
    pub alte_namen: bool,
    /// Ordner („“ ganz oben) → Stellen seiner Einträge in `eintraege`
    kinder: HashMap<String, Vec<usize>>,
}

impl Inhalt {
    fn bauen(roh: Vec<Archiveintrag>) -> Inhalt {
        // Doppelte: der letzte gilt (wie beim Entpacken)
        let mut nach_ort: HashMap<String, Archiveintrag> = HashMap::new();
        for e in roh {
            nach_ort.insert(e.pfad.clone(), e);
        }
        // Ordner, die nur in den Pfaden vorkommen (ZIPs ohne eigene Ordnereinträge); was Ordner enthält, ist einer
        let orte: Vec<String> = nach_ort.keys().cloned().collect();
        for ort in orte {
            let mut o = ort.as_str();
            while let Some((oben, _)) = o.rsplit_once('/') {
                nach_ort
                    .entry(oben.to_string())
                    .and_modify(|e| e.ordner = true)
                    .or_insert_with(|| Archiveintrag::ordner_ohne_angaben(oben.to_string()));
                o = oben;
            }
        }
        // Eine harte Verknüpfung steht mit 0 Bytes da; so groß wie ihr Inhalt ist sie trotzdem
        let groessen: Vec<(String, u64)> = nach_ort
            .values()
            .filter(|e| e.groesse == 0)
            .filter_map(|e| Some((e.pfad.clone(), nach_ort.get(e.hart.as_ref()?)?.groesse)))
            .collect();
        for (pfad, groesse) in groessen {
            nach_ort.entry(pfad).and_modify(|e| e.groesse = groesse);
        }
        let mut eintraege: Vec<Archiveintrag> = nach_ort.into_values().collect();
        eintraege.sort_by(|a, b| a.pfad.cmp(&b.pfad));
        let mut kinder: HashMap<String, Vec<usize>> = HashMap::new();
        kinder.insert(String::new(), Vec::new());
        for (i, e) in eintraege.iter().enumerate() {
            kinder.entry(e.oben().to_string()).or_default().push(i);
            if e.ordner {
                kinder.entry(e.pfad.clone()).or_default();
            }
        }
        Inhalt { eintraege, namen_geheim: false, alte_namen: false, kinder }
    }

    pub fn finden(&self, innen: &str) -> Option<&Archiveintrag> {
        self.eintraege.binary_search_by(|e| e.pfad.as_str().cmp(innen)).ok().map(|i| &self.eintraege[i])
    }

    /// Was direkt im Ordner `innen` steht; `None`, wenn es den Ordner nicht gibt
    pub fn kinder(&self, innen: &str) -> Option<impl Iterator<Item = &Archiveintrag>> {
        self.kinder.get(innen).map(|liste| liste.iter().map(|&i| &self.eintraege[i]))
    }

    /// Alles unter `innen` (ohne ihn selbst), in jeder Tiefe
    pub fn darunter<'a>(&'a self, innen: &'a str) -> impl Iterator<Item = &'a Archiveintrag> + 'a {
        let anfang = if innen.is_empty() { String::new() } else { format!("{innen}/") };
        let start = self.eintraege.partition_point(|e| e.pfad.as_str() < anfang.as_str());
        self.eintraege[start..].iter().take_while(move |e| e.pfad.starts_with(&anfang)).filter(move |e| e.pfad != innen)
    }

    pub fn verschluesselt(&self) -> bool {
        self.namen_geheim || self.eintraege.iter().any(|e| e.verschluesselt)
    }
}

/// „./a//b/“ → „a/b“; `None` für das Archiv selbst („.“) und für Namen, die hinausführen („..“)
pub(crate) fn ort_von(roh: &str) -> Option<String> {
    let mut teile = Vec::new();
    for t in roh.split('/') {
        match t {
            "" | "." => {}
            ".." => return None,
            t => teile.push(t),
        }
    }
    (!teile.is_empty()).then(|| teile.join("/"))
}

/// Windows hat Namen in ZIPs lange in der Codepage der Eingabeaufforderung geschrieben, hierzulande 850, ohne es
/// dazuzusagen. Was im Archiv als UTF-8 gekennzeichnet ist, liest libarchive auch hiermit so.
pub(crate) const ALTE_NAMEN: &str = "zip:hdrcharset=CP850";

/// Die Angabe für bsdtar, wenn ein Archiv solche Namen hat
pub(crate) fn namensschalter(alte_namen: bool) -> &'static [&'static str] {
    if alte_namen { &["--options", ALTE_NAMEN] } else { &[] }
}

/// Text von libarchive: erst als UTF-8, sonst wie er dasteht
fn text(utf8: *const c_char, roh: *const c_char) -> Option<String> {
    // SAFETY: libarchive gibt NULL oder eine Zeichenkette mit Null am Ende, gültig bis zum nächsten Eintrag
    unsafe {
        if !utf8.is_null() {
            return Some(CStr::from_ptr(utf8).to_string_lossy().into_owned());
        }
        (!roh.is_null()).then(|| CStr::from_ptr(roh).to_string_lossy().into_owned())
    }
}

/// Gibt den Leser von libarchive wieder frei
struct Leser(*mut c_void);

impl Drop for Leser {
    fn drop(&mut self) {
        // SAFETY: der Zeiger kam von archive_read_new und wird nur hier freigegeben
        unsafe { ffi::archive_read_free(self.0) };
    }
}

impl Leser {
    fn fehler(&self) -> String {
        // SAFETY: wie bei `text`
        let roh = unsafe { ffi::archive_error_string(self.0) };
        let zeile = text(std::ptr::null(), roh).unwrap_or_default();
        archiv::fehler_aus(&[zeile])
    }
}

/// Stellt den Faden auf C.UTF-8 und beim Ende wieder zurück
struct Utf8Faden(Option<(libc::locale_t, libc::locale_t)>);

impl Utf8Faden {
    fn an() -> Utf8Faden {
        // SAFETY: newlocale/uselocale nach POSIX; das neue Gebietsschema gilt nur in diesem Faden
        unsafe {
            let neu = libc::newlocale(libc::LC_CTYPE_MASK, c"C.UTF-8".as_ptr(), std::ptr::null_mut());
            if neu.is_null() {
                return Utf8Faden(None);
            }
            let alt = libc::uselocale(neu);
            Utf8Faden(Some((alt, neu)))
        }
    }
}

impl Drop for Utf8Faden {
    fn drop(&mut self) {
        if let Some((alt, neu)) = self.0 {
            // SAFETY: wie oben; erst zurückstellen, dann freigeben
            unsafe {
                libc::uselocale(alt);
                libc::freelocale(neu);
            }
        }
    }
}

/// Liest die Liste eines Archivs mit libarchive; das zweite Feld ist [`Inhalt::alte_namen`]
fn liste_lesen(archiv: &Path) -> Result<(Vec<Archiveintrag>, bool), String> {
    let (liste, unlesbar) = liste_lesen_mit(archiv, false)?;
    if unlesbar {
        if let Ok((liste, false)) = liste_lesen_mit(archiv, true) {
            return Ok((liste, true));
        }
    }
    Ok((liste, false))
}

/// Das zweite Feld sagt, ob in einem ZIP Namen stehen, die kein UTF-8 sind
fn liste_lesen_mit(archiv: &Path, alte_namen: bool) -> Result<(Vec<Archiveintrag>, bool), String> {
    let name = CString::new(archiv.as_os_str().as_bytes())
        .map_err(|_| t!("Der Name des Archivs ist ungültig.").to_string())?;
    // Namen kommen als UTF-8 nur heraus, wenn der Faden UTF-8 spricht: unter „C“ (Tests, manche Dienste) fielen
    // Einträge mit Umlauten sonst weg. Nur für diesen Faden und nur bis zum Ende.
    let _utf8 = Utf8Faden::an();
    // SAFETY: Aufrufe der C-Schnittstelle von libarchive nach ihrer Beschreibung; der Leser lebt bis zum Ende der
    // Funktion, Einträge werden nur bis zum nächsten `next_header` benutzt
    unsafe {
        let a = ffi::archive_read_new();
        if a.is_null() {
            return Err(t!("libarchive ließ sich nicht starten.").into());
        }
        let leser = Leser(a);
        ffi::archive_read_support_filter_all(a);
        ffi::archive_read_support_format_all(a);
        if alte_namen {
            namen_einstellen(a);
        }
        if ffi::archive_read_open_filename(a, name.as_ptr(), 64 * 1024) != ffi::OK {
            return Err(leser.fehler());
        }
        let mut liste = Vec::new();
        let mut unlesbar = false;
        loop {
            if liste.len() >= EINTRAEGE_HOECHSTENS {
                return Err(t!("Es nennt mehr Einträge, als nexplorer verarbeiten kann.").into());
            }
            let mut e: *mut c_void = std::ptr::null_mut();
            match ffi::archive_read_next_header(a, &mut e) {
                ffi::EOF => break,
                // `FAILED`: etwas daran ging nicht (bei verschlüsselten Verknüpfungen in 7z das Ziel), der Name steht da
                ffi::OK | ffi::WARN | ffi::FAILED => {}
                ffi::RETRY => continue,
                // Kaputt oder abgeschnitten: was bis hier lesbar war, ist zu sehen
                _ if !liste.is_empty() => break,
                _ => return Err(leser.fehler()),
            }
            if e.is_null() {
                continue;
            }
            let (utf8, wie_es_dasteht) = (ffi::archive_entry_pathname_utf8(e), ffi::archive_entry_pathname(e));
            unlesbar |= !wie_es_dasteht.is_null()
                && CStr::from_ptr(wie_es_dasteht).to_str().is_err()
                && ffi::archive_format(a) & ffi::FORMAT_MASKE == ffi::FORMAT_ZIP;
            let Some(roh) = text(utf8, wie_es_dasteht) else { continue };
            let Some(pfad) = ort_von(&roh) else { continue };
            let art = ffi::archive_entry_filetype(e) & ffi::AE_IFMT;
            let ordner = art == ffi::AE_IFDIR || roh.ends_with('/');
            let verknuepfung = (art == ffi::AE_IFLNK)
                .then(|| text(ffi::archive_entry_symlink_utf8(e), ffi::archive_entry_symlink(e)).unwrap_or_default());
            let hart = text(ffi::archive_entry_hardlink_utf8(e), ffi::archive_entry_hardlink(e)).and_then(|h| ort_von(&h));
            let groesse =
                if ordner || ffi::archive_entry_size_is_set(e) == 0 { 0 } else { ffi::archive_entry_size(e).max(0) as u64 };
            let geaendert = (ffi::archive_entry_mtime_is_set(e) != 0).then(|| {
                let s = ffi::archive_entry_mtime(e);
                let ns = ffi::archive_entry_mtime_nsec(e).clamp(0, 999_999_999) as u32;
                if s >= 0 {
                    UNIX_EPOCH + Duration::new(s as u64, ns)
                } else {
                    UNIX_EPOCH - Duration::from_secs(s.unsigned_abs())
                }
            });
            liste.push(Archiveintrag {
                pfad,
                ordner,
                verknuepfung,
                hart,
                absolut: roh.starts_with('/'),
                groesse,
                geaendert,
                modus: ffi::archive_entry_perm(e) & 0o7777,
                verschluesselt: ffi::archive_entry_is_encrypted(e) != 0,
            });
        }
        drop(leser);
        Ok((liste, unlesbar))
    }
}

/// Stellt einen Leser auf [`ALTE_NAMEN`]; vor dem Öffnen
///
/// # Safety
/// `a` kommt von `archive_read_new` und ist noch nicht freigegeben.
unsafe fn namen_einstellen(a: *mut c_void) {
    if let Ok(o) = CString::new(ALTE_NAMEN) {
        ffi::archive_read_set_options(a, o.as_ptr());
    }
}

/// Ist jede Datei darin, in der etwas steht, verschlüsselt? (Zum Nachsehen nach dem Packen.)
pub(crate) fn ist_geheim(archiv: &Path) -> bool {
    match liste_lesen(archiv) {
        Ok((liste, _)) => liste.iter().all(|e| e.verschluesselt || e.ordner || e.verknuepfung.is_some() || e.groesse == 0),
        Err(f) => f == sprache::t(PASSWORT),
    }
}

/// Passt das Passwort für ein Archiv, das libarchive entschlüsselt (ZIP)? Probiert an den kleinsten verschlüsselten
/// Dateien, und zwar in diesem Prozess, ohne dass es ihn verlässt.
pub(crate) fn passt(archiv: &Path, inhalt: &Inhalt, passwort: &Geheim) -> bool {
    let mut proben: Vec<&Archiveintrag> =
        inhalt.eintraege.iter().filter(|e| e.verschluesselt && !e.ordner && e.groesse > 0).collect();
    proben.sort_by_key(|e| e.groesse);
    proben.truncate(3);
    if proben.is_empty() {
        return true;
    }
    // Das alte Verfahren von ZIP merkt ein falsches Passwort nur in 255 von 256 Fällen gleich; sonst kommt Unsinn heraus,
    // und erst die Prüfsumme stimmt nicht. Das kann aber auch eine beschädigte Datei sein: dann entscheidet die nächste.
    for p in &proben {
        match probelesen(archiv, &p.pfad, passwort, inhalt.alte_namen) {
            Probe::Gut => return true,
            Probe::Falsch => return false,
            Probe::Beschaedigt => {}
        }
    }
    proben.len() > 1
}

enum Probe {
    Gut,
    Falsch,
    Beschaedigt,
}

/// Liest eine Datei des Archivs bis zum Ende (dort prüft libarchive sie), höchstens 64 MB
fn probelesen(archiv: &Path, innen: &str, passwort: &Geheim, alte_namen: bool) -> Probe {
    let (Ok(name), Ok(pw)) = (CString::new(archiv.as_os_str().as_bytes()), CString::new(passwort.text())) else {
        return Probe::Falsch;
    };
    let _utf8 = Utf8Faden::an();
    // SAFETY: wie in `liste_lesen`; der Puffer lebt über den Aufruf hinaus und ist so groß wie angegeben
    unsafe {
        let a = ffi::archive_read_new();
        if a.is_null() {
            return Probe::Beschaedigt;
        }
        let leser = Leser(a);
        ffi::archive_read_support_filter_all(a);
        ffi::archive_read_support_format_all(a);
        ffi::archive_read_add_passphrase(a, pw.as_ptr());
        if alte_namen {
            namen_einstellen(a);
        }
        if ffi::archive_read_open_filename(a, name.as_ptr(), 64 * 1024) != ffi::OK {
            return Probe::Beschaedigt;
        }
        loop {
            let mut e: *mut c_void = std::ptr::null_mut();
            match ffi::archive_read_next_header(a, &mut e) {
                ffi::OK | ffi::WARN => {}
                ffi::RETRY | ffi::FAILED => continue,
                _ => return Probe::Beschaedigt,
            }
            let ort = text(ffi::archive_entry_pathname_utf8(e), ffi::archive_entry_pathname(e)).and_then(|r| ort_von(&r));
            if ort.as_deref() != Some(innen) {
                continue;
            }
            let mut puffer = vec![0u8; 64 * 1024];
            let mut gelesen = 0;
            while gelesen < 64 * 1024 * 1024 {
                match ffi::archive_read_data(a, puffer.as_mut_ptr().cast(), puffer.len()) {
                    0 => break,
                    n if n > 0 => gelesen += n,
                    _ => return if leser.fehler() == sprache::t(PASSWORT) { Probe::Falsch } else { Probe::Beschaedigt },
                }
            }
            return Probe::Gut;
        }
    }
}

pub(crate) type Kennung = (PathBuf, Option<SystemTime>, u64, u64);

/// Zuletzt gelesene Archive: Pfad, Zeit, Größe und Inode → Inhalt
static GELESEN: Mutex<Vec<(Kennung, Arc<Inhalt>)>> = Mutex::new(Vec::new());
const BEHALTEN: usize = 8;

pub(crate) fn kennung(archiv: &Path) -> io::Result<Kennung> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(archiv)?;
    Ok((archiv.to_path_buf(), m.modified().ok(), m.len(), m.ino()))
}

/// Der Inhalt eines Archivs (eine echte Datei); bleibt gemerkt, bis sich die Datei ändert. Sind auch die Namen
/// verschlüsselt, braucht es das Passwort (`archivpasswort`).
pub fn inhalt(archiv: &Path) -> Result<Arc<Inhalt>, String> {
    inhalt_mit(archiv, &Steuerung::default())
}

pub(crate) fn inhalt_mit(archiv: &Path, steuerung: &Steuerung) -> Result<Arc<Inhalt>, String> {
    let k = kennung(archiv).map_err(|e| dateiop::fehlertext(&e))?;
    if let Some((_, i)) = GELESEN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(g, _)| *g == k) {
        return Ok(i.clone());
    }
    let i = Arc::new(match liste_lesen(archiv) {
        Ok((liste, alte_namen)) => Inhalt { alte_namen, ..Inhalt::bauen(liste) },
        Err(f) if f == sprache::t(PASSWORT) && siebenzip::art(archiv).is_some() => geheime_liste(archiv, steuerung)?,
        Err(f) => return Err(f),
    });
    let mut g = GELESEN.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(alt, _)| alt.0 != k.0);
    g.insert(0, (k, i.clone()));
    g.truncate(BEHALTEN);
    Ok(i)
}

/// Die Liste eines Archivs, das auch die Namen verschlüsselt
fn geheime_liste(archiv: &Path, steuerung: &Steuerung) -> Result<Inhalt, String> {
    siebenzip::programm()?;
    let mut gelesen = std::cell::RefCell::new(None);
    let passwort = archivpasswort::holen_mit(archiv, steuerung, &|p| {
        *gelesen.borrow_mut() = siebenzip::liste(archiv, p)?;
        Ok(gelesen.borrow().is_some())
    })?;
    // War das Passwort schon bekannt, ist noch nichts gelesen
    let liste = match gelesen.get_mut().take() {
        Some(l) => Some(l),
        None => siebenzip::liste(archiv, &passwort)?,
    };
    let liste = liste.ok_or_else(|| {
        archivpasswort::vergessen(archiv);
        sprache::t(PASSWORT)
    })?;
    Ok(Inhalt { namen_geheim: true, ..Inhalt::bauen(liste.into_iter().map(|f| f.eintrag).filter(|e| !e.pfad.is_empty()).collect()) })
}

/// Führt der Pfad durch eine Archivdatei? Dann die Datei und der Ort darin („“ für ganz oben). Geprüft wird nur, was
/// dem Namen nach ein Archiv ist; ein Ordner, der „x.zip“ heißt, bleibt ein Ordner.
pub fn zerlegen(pfad: &Path) -> Option<(PathBuf, String)> {
    let mut bisher = PathBuf::new();
    let mut teile = pfad.components();
    while let Some(c) = teile.next() {
        bisher.push(c);
        let Component::Normal(n) = c else { continue };
        if archiv::endung_von(&n.to_string_lossy()).is_some() && fs::metadata(&bisher).is_ok_and(|m| m.is_file()) {
            let rest: Vec<String> = teile.map(|t| t.as_os_str().to_string_lossy().into_owned()).collect();
            return Some((bisher, rest.join("/")));
        }
    }
    None
}

/// Liegt der Pfad in einem Archiv (oder ist er eines, als Ordner betreten)?
pub fn ist_drin(pfad: &Path) -> bool {
    zerlegen(pfad).is_some()
}

/// Wie `zerlegen`, aber ein Archiv im Archiv wird herausgeholt: dann die herausgeholte Datei und der Ort darin.
/// Liefert auch den Inhalt des Archivs, in dem der Ort liegt. `hinein`: endet der Pfad bei einem Archiv im Archiv,
/// dessen Inneres (zum Zeigen); sonst bleibt es ein Eintrag des äußeren (zum Herausholen als Datei).
pub fn aufloesen(pfad: &Path, hinein: bool) -> Result<Option<(PathBuf, String, Arc<Inhalt>)>, String> {
    let Some((mut archiv, mut innen)) = zerlegen(pfad) else { return Ok(None) };
    loop {
        let inhalt = inhalt(&archiv)?;
        let teile: Vec<&str> = innen.split('/').filter(|t| !t.is_empty()).collect();
        let mut drin = None;
        for i in 0..teile.len() {
            let bis = teile[..=i].join("/");
            match inhalt.finden(&bis) {
                Some(e) if !e.ordner && archiv::endung_von(e.name()).is_some() && (hinein || i + 1 < teile.len()) => {
                    drin = Some((bis, teile[i + 1..].join("/")));
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        let Some((bis, rest)) = drin else { return Ok(Some((archiv, innen, inhalt))) };
        let geholt = herausholen(&archiv, &inhalt, &[bis], &ablage_wurzel(), Zweck::Ansehen, &Steuerung::default(), &mut |_| {})?;
        archiv = geholt.into_iter().next().ok_or(t!("Das Archiv im Archiv ließ sich nicht herausholen."))?;
        innen = rest;
    }
}

/// Ein Eintrag im Archiv als Eintrag der Liste, unter seinem Pfad durch das Archiv
fn als_eintrag(e: &Archiveintrag, pfad: PathBuf) -> Eintrag {
    Eintrag {
        name: e.name().to_string(),
        pfad,
        art: if e.ordner { eintrag::Art::Ordner } else { eintrag::Art::Datei },
        groesse: e.groesse,
        geaendert: e.geaendert,
        verknuepfung: e.verknuepfung.is_some(),
        ziel_fehlt: false,
        erstellt: None,
        zugriff: None,
        modus: e.modus | if e.ordner { 0o040000 } else { 0o100000 },
        uid: 0,
        gid: 0,
        ziel: e.verknuepfung.as_ref().filter(|z| !z.is_empty()).map(PathBuf::from),
    }
}

/// Was im Ordner `pfad` eines Archivs steht, wie `eintrag::ordner_lesen`
pub fn ordner_lesen(pfad: &Path) -> Result<Vec<Eintrag>, String> {
    let (_, innen, inhalt) = aufloesen(pfad, true)?.ok_or(t!("Das ist kein Archiv."))?;
    let kinder = inhalt.kinder(&innen).ok_or_else(|| tf!("„{}“ gibt es im Archiv nicht.", innen))?;
    Ok(kinder.map(|e| als_eintrag(e, pfad.join(e.name()))).collect())
}

/// Ein einzelner Eintrag eines Archivs (für die Eigenschaften und nach dem Suchen)
pub fn eintrag_lesen(pfad: &Path) -> Option<Eintrag> {
    let (_, innen, inhalt) = aufloesen(pfad, false).ok()??;
    inhalt.finden(&innen).map(|e| als_eintrag(e, pfad.to_path_buf()))
}

/// Sucht im Archiv unter `ordner` wie die Suche sonst nach Namen, Art, Größe und Änderungszeit. Die besten zuerst
/// (wie `suche::live_suchen`), höchstens `grenze`.
pub fn suchen(ordner: &Path, anfrage: &Anfrage, versteckte: bool, grenze: usize) -> Result<Vec<Eintrag>, String> {
    let (_, innen, inhalt) = aufloesen(ordner, true)?.ok_or(t!("Das ist kein Archiv."))?;
    let laenge = if innen.is_empty() { 0 } else { innen.len() + 1 };
    let mut funde: Vec<(u32, usize, usize, &Archiveintrag)> = inhalt
        .darunter(&innen)
        .filter(|e| versteckte || !e.pfad[laenge..].split('/').any(|t| t.starts_with('.')))
        .filter_map(|e| {
            let rang = anfrage.rang_ohne_datei(e.name(), e.ordner, e.groesse, e.geaendert)?;
            Some((rang, e.pfad[laenge..].matches('/').count(), e.name().len(), e))
        })
        .collect();
    if anfrage.neueste_zuerst() {
        funde.sort_by(|a, b| b.3.geaendert.cmp(&a.3.geaendert).then_with(|| a.3.pfad.cmp(&b.3.pfad)));
    } else {
        funde.sort_by(|a, b| (a.0, a.1, a.2, &a.3.pfad).cmp(&(b.0, b.1, b.2, &b.3.pfad)));
    }
    funde.truncate(grenze);
    Ok(funde.into_iter().map(|(_, _, _, e)| als_eintrag(e, ordner.join(&e.pfad[laenge..]))).collect())
}

/// Wo Herausgeholtes liegt: `~/.cache/nexplorer/archive`
pub fn ablage_wurzel() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nexplorer/archive")
}

/// Was aus Archiven mit Passwort kommt, liegt getrennt: nur für den Benutzer lesbar, und nur, solange dieses nexplorer
/// läuft (`geheimes_wegraeumen`).
fn geheime_ablage(wurzel: &Path) -> PathBuf {
    wurzel.join(format!("{GEHEIM}{}", std::process::id()))
}

const GEHEIM: &str = "geheim-";

/// Räumt weg, was dieses nexplorer aus Archiven mit Passwort geholt hat (beim Beenden), und was eines hinterließ, das
/// nicht mehr läuft (beim Start). Das wartet eine Stunde: Aus dem Öffnen-Dialog kann es ein anderes Programm noch lesen.
pub fn geheimes_wegraeumen(beim_beenden: bool) {
    geheimes_wegraeumen_in(&ablage_wurzel(), beim_beenden, Duration::from_secs(3600));
}

fn geheimes_wegraeumen_in(wurzel: &Path, beim_beenden: bool, warten: Duration) {
    for e in fs::read_dir(wurzel).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(GEHEIM).and_then(|p| p.parse::<u32>().ok()) else { continue };
        let eigenes = pid == std::process::id();
        let alt = || e.metadata().and_then(|m| m.modified()).ok().and_then(|z| z.elapsed().ok()).is_some_and(|d| d >= warten);
        if (eigenes && beim_beenden) || (!eigenes && alt() && !Path::new(&format!("/proc/{pid}")).exists()) {
            freigeben(&e.path());
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// Der Ordner für ein Archiv in der Ablage: Name des Archivs und eine Prüfzahl aus Pfad, Zeit und Größe. Ändert sich
/// das Archiv, bekommt es einen neuen Ordner, Veraltetes kann also nie herauskommen.
fn ablage_fuer(archiv: &Path, wurzel: &Path) -> io::Result<PathBuf> {
    let k = kennung(archiv)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    let name = archiv.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Ein sehr langer Name passte mit der Kennzahl nicht mehr
    let name = crate::teile::kuerzen(name.as_ref(), 120).to_string_lossy();
    Ok(wurzel.join(format!("{name}-{:016x}", h.finish())))
}

/// Ein Ort im Archiv als Muster für bsdtar: `*`, `?`, `[` und `\` gelten dort als Platzhalter, ein `-` vorn als
/// Schalter; beides entschärft ein Rückstrich.
fn muster(innen: &str) -> String {
    let mut m = String::with_capacity(innen.len() + 2);
    for (i, c) in innen.chars().enumerate() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') || (i == 0 && c == '-') {
            m.push('\\');
        }
        m.push(c);
    }
    m
}

/// Nimmt Herausgeholtem das Schreibrecht (Ordner bleiben beschreibbar, damit es sich wieder herausholen lässt)
fn schreibschutz(pfad: &Path) {
    let Ok(m) = fs::symlink_metadata(pfad) else { return };
    if m.is_dir() {
        for e in fs::read_dir(pfad).into_iter().flatten().flatten() {
            schreibschutz(&e.path());
        }
    } else if m.is_file() {
        let modus = m.permissions().mode() & !0o222;
        let _ = fs::set_permissions(pfad, fs::Permissions::from_mode(modus));
    }
}

static NAECHSTE: AtomicU64 = AtomicU64::new(0);

/// Wofür etwas herausgeholt wird
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zweck {
    /// Öffnen, Schnellansicht: schreibgeschützt
    Ansehen,
    /// Kopieren, Herausziehen: wie im Archiv
    Kopie,
}

/// Liegt auf dem Weg von `ziel` nach `innen` keine Verknüpfung? (Was es noch nicht gibt, ist in Ordnung.)
fn gerader_weg(ziel: &Path, innen: &str) -> bool {
    let mut pfad = ziel.to_path_buf();
    let teile: Vec<&str> = innen.split('/').collect();
    teile[..teile.len() - 1].iter().all(|t| {
        pfad.push(t);
        fs::symlink_metadata(&pfad).map_or(true, |m| m.is_dir())
    })
}

/// Der Fehler beim Herausholen; ist eine Datei beschädigt, mit ihrem Namen
fn fehler_nennen(inhalt: &Inhalt, zeilen: Vec<String>) -> String {
    let bekannt = |n: &str| ort_von(&archiv::entziffern(n).to_string_lossy()).is_some_and(|o| inhalt.finden(&o).is_some());
    let kaputt = zeilen.iter().find_map(|z| archiv::zeile_lesen(z, &bekannt).filter(|(_, f)| f.is_some()));
    let text = archiv::fehler_aus(&zeilen);
    match kaputt {
        // Allgemeines (Platz, Passwort) steht schon ganz da; sonst nennt der Text nur, was libarchive störte
        Some((name, Some(fehler))) if text.contains(fehler.trim_end_matches(": Unknown error -1")) => {
            tf!("„{}“ ist im Archiv beschädigt.", archiv::entziffern(name).to_string_lossy())
        }
        _ => text,
    }
}

/// Holt mit bsdtar heraus, was auf die Muster passt; Fehler als dessen Zeilen
fn mit_bsdtar_holen(
    archiv: &Path,
    alte_namen: bool,
    passwort: Option<&Geheim>,
    muster: &[String],
    ziel: &Path,
    stand: &mut Stand,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<(), Vec<String>> {
    // Die Muster in eine Datei (beliebig viele, ohne Grenze der Befehlszeile), durch Nullbytes getrennt
    let liste = ziel.join(format!(".nexplorer-muster-{}-{}", std::process::id(), NAECHSTE.fetch_add(1, Ordering::Relaxed)));
    let geschrieben = fs::File::create(&liste).and_then(|mut f| {
        for m in muster {
            f.write_all(m.as_bytes())?;
            f.write_all(b"\0")?;
        }
        Ok(())
    });
    if let Err(e) = geschrieben {
        let _ = fs::remove_file(&liste);
        return Err(vec![dateiop::fehlertext(&e)]);
    }
    let mut befehl = Command::new("bsdtar");
    // Namen als UTF-8, wie libarchive sie oben geliefert hat
    befehl.env("LC_ALL", "C.UTF-8");
    befehl.arg("-x").arg("-v").args(namensschalter(alte_namen)).args(archiv::passwortschalter(passwort)).arg("--null").arg("-T").arg(&liste);
    befehl.arg("-f").arg(archiv).arg("-C").arg(ziel);
    let ergebnis = archiv::laufen_mit(&mut befehl, passwort, &mut archiv::ohne_nachfrage(), ziel, stand, steuerung, melden);
    let _ = fs::remove_file(&liste);
    ergebnis
}

/// Holt die Einträge `innen` (Dateien oder ganze Ordner) aus `archiv` in dessen Ordner unter `wurzel`. Was schon
/// vollständig dort liegt, wird nicht noch einmal geholt. Liefert die Pfade in der Ablage, in derselben Reihenfolge.
pub fn herausholen(
    archiv: &Path,
    inhalt: &Inhalt,
    innen: &[String],
    wurzel: &Path,
    zweck: Zweck,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<Vec<PathBuf>, String> {
    // Was davon verschlüsselt ist, braucht das Passwort (hier wird danach gefragt)
    let geheim = inhalt.namen_geheim
        || innen.iter().filter_map(|i| inhalt.finden(i)).any(|e| e.verschluesselt)
        || innen.iter().any(|i| inhalt.darunter(i).any(|d| d.verschluesselt));
    let passwort = if geheim { Some(archivpasswort::holen(archiv, inhalt, steuerung)?) } else { None };
    let eigene = geheime_ablage(wurzel);
    let wurzel = if geheim { &eigene } else { wurzel };
    let fuer_archiv = ablage_fuer(archiv, wurzel).map_err(|e| dateiop::fehlertext(&e))?;
    let ziel = fuer_archiv.join(if zweck == Zweck::Ansehen { "ansehen" } else { "kopie" });
    let mut muster_liste: Vec<String> = Vec::new();
    let mut holen: Vec<&String> = Vec::new();
    let mut gesamt = 0u64;
    let mut anzahl = 0u64;
    for i in innen {
        let e = inhalt.finden(i).ok_or_else(|| tf!("„{}“ gibt es im Archiv nicht (mehr).", i))?;
        let darunter: Vec<&Archiveintrag> = std::iter::once(e).chain(inhalt.darunter(i)).collect();
        // Führt eine Verknüpfung aus dem Archiv auf dem Weg dorthin hinaus, wäre „ziel/i“ eine fremde Datei
        if !gerader_weg(&ziel, i) {
            return Err(tf!(
                "„{}“ liegt im Archiv hinter einer Verknüpfung; nexplorer holt es deshalb nicht heraus.",
                i
            ));
        }
        let da = !e.ordner && fs::symlink_metadata(ziel.join(i)).is_ok_and(|m| m.is_file() && m.len() == e.groesse);
        if !da {
            holen.push(i);
            // Wie es im Archiv steht, mit „/“ vorn oder ohne; von Ordnern sagen es die Dateien darin
            let echte = || darunter.iter().filter(|d| !d.ordner || darunter.len() == 1);
            if echte().any(|d| d.absolut) {
                muster_liste.push(muster(&format!("/{i}")));
            }
            if echte().any(|d| !d.absolut) || echte().next().is_none() {
                muster_liste.push(muster(i));
            }
            // Eine harte Verknüpfung entsteht nur, wenn ihr Inhalt mitkommt
            for ziel in darunter.iter().filter_map(|d| inhalt.finden(d.hart.as_ref()?)) {
                let ort = if ziel.absolut { format!("/{}", ziel.pfad) } else { ziel.pfad.clone() };
                let m = muster(&ort);
                if !muster_liste.contains(&m) {
                    muster_liste.push(m);
                }
            }
            gesamt += darunter.iter().map(|d| d.groesse).sum::<u64>();
            anzahl += darunter.len() as u64;
        }
    }
    if !muster_liste.is_empty() {
        let angelegt = if geheim { siebenzip::privater_ordner(&ziel) } else { fs::create_dir_all(&ziel) };
        angelegt.map_err(|e| dateiop::fehlertext(&e))?;
        let mut stand = Stand { gesamt, dateien_gesamt: anzahl, ..Stand::default() };
        melden(&stand);
        let ergebnis = match &passwort {
            Some(p) if siebenzip::art(archiv).is_some() => siebenzip::liste(archiv, p)
                .and_then(|l| l.ok_or_else(|| sprache::t(PASSWORT).to_string()))
                .map_err(|e| vec![e])
                .and_then(|l| siebenzip::entpacken(archiv, p, &l, Some(&holen), &ziel, &mut stand, steuerung, melden)),
            _ => mit_bsdtar_holen(archiv, inhalt.alte_namen, passwort.as_deref(), &muster_liste, &ziel, &mut stand, steuerung, melden),
        };
        if let Err(zeilen) = ergebnis {
            // Halbes und Beschädigtes nicht liegen lassen: es gälte beim nächsten Mal als schon geholt
            for i in holen.iter().filter(|i| gerader_weg(&ziel, i)) {
                freigeben(&ziel.join(i));
                let _ = fs::remove_dir_all(ziel.join(i)).or_else(|_| fs::remove_file(ziel.join(i)));
            }
            let fehler = fehler_nennen(inhalt, zeilen);
            if fehler == sprache::t(PASSWORT) {
                archivpasswort::vergessen(archiv);
            }
            return Err(fehler);
        }
    }
    let pfade: Vec<PathBuf> = innen.iter().map(|i| ziel.join(i)).collect();
    if zweck == Zweck::Ansehen {
        for p in &pfade {
            schreibschutz(p);
        }
    }
    // Wer zuletzt geholt hat, bleibt beim Aufräumen
    let _ = fs::File::open(&fuer_archiv).and_then(|d| d.set_modified(SystemTime::now()));
    Ok(pfade)
}

/// Holt Einträge aus Archiven (Pfade durch Archive hindurch) in die Ablage und gibt die echten Pfade dort zurück, in
/// derselben Reihenfolge. Was in keinem Archiv liegt, bleibt, wie es ist.
pub fn bereitstellen(
    pfade: &[PathBuf],
    zweck: Zweck,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<Vec<PathBuf>, String> {
    bereitstellen_in(pfade, &ablage_wurzel(), zweck, steuerung, melden)
}

/// Ein Archiv mit den Einträgen, die daraus gebraucht werden (Stelle in `pfade`, Ort im Archiv)
type Gruppe = (PathBuf, Arc<Inhalt>, Vec<(usize, String)>);

pub fn bereitstellen_in(
    pfade: &[PathBuf],
    wurzel: &Path,
    zweck: Zweck,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<Vec<PathBuf>, String> {
    static AUFGERAEUMT: Once = Once::new();
    AUFGERAEUMT.call_once(|| aufraeumen(wurzel, Duration::from_secs(24 * 3600)));
    // Je Archiv einmal bsdtar, die Reihenfolge bleibt
    let mut gruppen: Vec<Gruppe> = Vec::new();
    let mut aus: Vec<Option<PathBuf>> = vec![None; pfade.len()];
    for (n, p) in pfade.iter().enumerate() {
        match aufloesen(p, false)? {
            None => aus[n] = Some(p.clone()),
            Some((archiv, innen, _)) if innen.is_empty() => aus[n] = Some(archiv),
            Some((archiv, innen, inhalt)) => match gruppen.iter_mut().find(|g| g.0 == archiv) {
                Some(g) => g.2.push((n, innen)),
                None => gruppen.push((archiv, inhalt, vec![(n, innen)])),
            },
        }
    }
    for (archiv, inhalt, orte) in gruppen {
        let innen: Vec<String> = orte.iter().map(|(_, i)| i.clone()).collect();
        let geholt = herausholen(&archiv, &inhalt, &innen, wurzel, zweck, steuerung, melden)?;
        for ((n, _), g) in orte.into_iter().zip(geholt) {
            aus[n] = Some(g);
        }
    }
    Ok(aus.into_iter().flatten().collect())
}

/// Entfernt Ablagen, die länger als `alter` nicht gebraucht wurden
pub fn aufraeumen(wurzel: &Path, alter: Duration) {
    let Ok(liste) = fs::read_dir(wurzel) else { return };
    for e in liste.flatten() {
        let alt = e.metadata().and_then(|m| m.modified()).ok().and_then(|z| z.elapsed().ok()).is_some_and(|d| d > alter);
        if alt {
            let p = e.path();
            freigeben(&p);
            let _ = fs::remove_dir_all(&p);
        }
    }
}

/// Gibt Schreibrechte zurück, damit sich alles löschen lässt
pub(crate) fn freigeben(pfad: &Path) {
    let Ok(m) = fs::symlink_metadata(pfad) else { return };
    if m.is_dir() {
        let _ = fs::set_permissions(pfad, fs::Permissions::from_mode(m.permissions().mode() | 0o700));
        for e in fs::read_dir(pfad).into_iter().flatten().flatten() {
            freigeben(&e.path());
        }
    }
}

/// Ist der Pfad etwas in der Ablage, also aus einem Archiv geholt?
pub fn in_ablage(pfad: &Path) -> bool {
    pfad.starts_with(ablage_wurzel())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ohne(_: &Stand) {}

    /// Ein Ordner mit allem, was schwierig ist, als Archiv in jedem Format
    fn testbaum(wurzel: &Path) -> PathBuf {
        let q = wurzel.join("quelle");
        fs::create_dir_all(q.join("Fotos/Urlaub")).unwrap();
        fs::create_dir_all(q.join("leer")).unwrap();
        fs::create_dir_all(q.join("we[ir]d*")).unwrap();
        fs::write(q.join("Fotos/ä ö.txt"), "umlaut").unwrap();
        fs::write(q.join("Fotos/Urlaub/b.txt"), "bb").unwrap();
        fs::write(q.join("we[ir]d*/a?.txt"), "glob").unwrap();
        fs::write(q.join("-v"), "minus").unwrap();
        fs::write(q.join(".versteckt"), "x").unwrap();
        fs::write(q.join("brief.txt"), "brief").unwrap();
        std::os::unix::fs::symlink("b.txt", q.join("Fotos/Urlaub/link")).unwrap();
        q
    }

    fn packen(q: &Path, ziel: &Path, schalter: &[&str]) {
        let s = Command::new("bsdtar").arg("-c").args(schalter).arg("-f").arg(ziel).arg("-C").arg(q).arg(".").status().unwrap();
        assert!(s.success());
    }

    fn namen(e: &[Eintrag]) -> Vec<String> {
        let mut v: Vec<String> = e.iter().map(|e| e.name.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn harte_verknuepfung_und_ganzer_pfad_im_tar() {
        let t = tempfile::tempdir().unwrap();
        let q = t.path().join("q");
        fs::create_dir_all(q.join("o")).unwrap();
        fs::write(q.join("a.txt"), "inhalt").unwrap();
        fs::hard_link(q.join("a.txt"), q.join("o/b.txt")).unwrap();
        let (hart, ganz) = (t.path().join("hart.tar"), t.path().join("ganz.tar"));
        assert!(Command::new("bsdtar").arg("-cf").arg(&hart).arg("-C").arg(&q).args(["a.txt", "o"]).status().unwrap().success());
        assert!(Command::new("bsdtar").arg("-cPf").arg(&ganz).arg(&q).status().unwrap().success());
        let holen = |p: PathBuf| {
            let echt = bereitstellen_in(&[p], &t.path().join("ablage"), Zweck::Ansehen, &Steuerung::default(), &mut ohne);
            echt.map(|e| fs::read_to_string(&e[0]).unwrap_or_else(|_| fs::read_to_string(e[0].join("b.txt")).unwrap()))
        };
        assert_eq!(inhalt(&hart).unwrap().finden("o/b.txt").unwrap().groesse, 6);
        for innen in ["o/b.txt", "o", "a.txt"] {
            assert_eq!(holen(hart.join(innen)).as_deref(), Ok("inhalt"), "hart {innen}");
            let _ = fs::remove_dir_all(t.path().join("ablage"));
        }
        let drin = q.strip_prefix("/").unwrap();
        for innen in ["o/b.txt", "o", "a.txt"] {
            assert_eq!(holen(ganz.join(drin).join(innen)).as_deref(), Ok("inhalt"), "ganz {innen}");
            let _ = fs::remove_dir_all(t.path().join("ablage"));
        }
    }

    #[test]
    fn orte_und_muster() {
        assert_eq!(ort_von("./a//b/"), Some("a/b".into()));
        assert_eq!(ort_von("/abs/x"), Some("abs/x".into()));
        assert_eq!(ort_von("./"), None);
        assert_eq!(ort_von("a/../../x"), None);
        assert_eq!(muster("we[ir]d*/a?.txt"), r"we\[ir\]d\*/a\?.txt");
        assert_eq!(muster("-v"), r"\-v");
        assert_eq!(muster("a-b"), "a-b");
    }

    #[test]
    fn inhalt_ergaenzt_ordner_und_nimmt_doppelte_einmal() {
        let e = |p: &str, ordner| Archiveintrag { ordner, ..Archiveintrag::ordner_ohne_angaben(p.into()) };
        let i = Inhalt::bauen(vec![e("a/b/c.txt", false), e("x", false), e("x", false), e("a", true)]);
        let orte: Vec<&str> = i.eintraege.iter().map(|e| e.pfad.as_str()).collect();
        assert_eq!(orte, ["a", "a/b", "a/b/c.txt", "x"]);
        assert!(i.finden("a/b").unwrap().ordner);
        assert_eq!(i.kinder("").unwrap().map(|e| e.name()).collect::<Vec<_>>(), ["a", "x"]);
        assert_eq!(i.kinder("a/b").unwrap().count(), 1);
        assert!(i.kinder("x").is_none());
        assert_eq!(i.darunter("a").count(), 2);
        assert_eq!(i.darunter("").count(), 4);
    }

    #[test]
    fn jedes_format_wie_ein_ordner() {
        let t = tempfile::tempdir().unwrap();
        let q = testbaum(t.path());
        for (name, schalter) in [
            ("p.zip", &["--format", "zip"][..]),
            ("p.tar.gz", &["-z"][..]),
            ("p.tar.xz", &["-J"][..]),
            ("p.tar.zst", &["--zstd"][..]),
            ("p.7z", &["--format", "7zip"][..]),
        ] {
            let a = t.path().join(name);
            packen(&q, &a, schalter);
            assert_eq!(zerlegen(&a), Some((a.clone(), String::new())));
            assert_eq!(zerlegen(&a.join("Fotos/Urlaub")), Some((a.clone(), "Fotos/Urlaub".into())));
            assert!(zerlegen(&q.join("Fotos")).is_none());

            let oben = ordner_lesen(&a).unwrap();
            assert_eq!(namen(&oben), ["-v", ".versteckt", "Fotos", "brief.txt", "leer", "we[ir]d*"], "{name}");
            let brief = oben.iter().find(|e| e.name == "brief.txt").unwrap();
            assert_eq!((brief.groesse, brief.ist_ordner(), brief.pfad.clone()), (5, false, a.join("brief.txt")));
            assert!(brief.geaendert.is_some_and(|z| z.elapsed().unwrap() < Duration::from_secs(3600)), "{name}");
            let fotos = ordner_lesen(&a.join("Fotos")).unwrap();
            assert_eq!(namen(&fotos), ["Urlaub", "ä ö.txt"], "{name}");
            let urlaub = ordner_lesen(&a.join("Fotos/Urlaub")).unwrap();
            let link = urlaub.iter().find(|e| e.name == "link").unwrap();
            assert!(link.verknuepfung && link.ziel == Some(PathBuf::from("b.txt")), "{name}: {link:?}");
            assert!(ordner_lesen(&a.join("leer")).unwrap().is_empty());
            assert!(ordner_lesen(&a.join("gibt-es-nicht")).is_err());

            // Herausholen: Dateien mit Platzhaltern im Namen, mit „-“ vorn, mit Umlauten, ganze Ordner
            let ablage = t.path().join(format!("ablage-{name}"));
            let wollen = [a.join("we[ir]d*/a?.txt"), a.join("-v"), a.join("Fotos/ä ö.txt"), a.join("Fotos/Urlaub"), q.join("brief.txt")];
            let echt = bereitstellen_in(&wollen, &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap();
            assert_eq!(echt.len(), 5);
            assert_eq!(fs::read_to_string(&echt[0]).unwrap(), "glob", "{name}");
            assert_eq!(fs::read_to_string(&echt[1]).unwrap(), "minus");
            assert_eq!(fs::read_to_string(&echt[2]).unwrap(), "umlaut");
            assert_eq!(fs::read_to_string(echt[3].join("b.txt")).unwrap(), "bb");
            assert_eq!(echt[4], q.join("brief.txt"), "was in keinem Archiv liegt, bleibt");
            assert!(echt[2].starts_with(&ablage) && echt[2].ends_with("Fotos/ä ö.txt"));
            assert!(fs::metadata(&echt[2]).unwrap().permissions().readonly(), "Herausgeholtes ist schreibgeschützt");
            // Nur das Verlangte kam heraus
            assert!(!echt[2].parent().unwrap().parent().unwrap().join("brief.txt").exists());
            // Noch einmal: geht auch über Schreibgeschütztes hinweg
            let wieder = bereitstellen_in(&wollen[2..4], &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap();
            assert_eq!(wieder, echt[2..4]);
            // Zum Kopieren woanders hin und beschreibbar, damit es die Kopien auch sind
            let kopie = bereitstellen_in(&wollen[2..3], &ablage, Zweck::Kopie, &Steuerung::default(), &mut ohne).unwrap();
            assert_ne!(kopie[0], echt[2]);
            assert!(!fs::metadata(&kopie[0]).unwrap().permissions().readonly());
            assert_eq!(fs::read_to_string(&kopie[0]).unwrap(), "umlaut");
        }
    }

    /// Ein ZIP ohne Verdichtung, wie es ein altes Windows schreibt: Namen als Bytes in dessen Zeichensatz, ungekennzeichnet
    fn altes_windows_zip(ziel: &Path, dateien: &[(&[u8], &[u8])]) {
        let (mut vorn, mut hinten) = (Vec::new(), Vec::new());
        for (name, inhalt) in dateien {
            let pruef = !inhalt.iter().fold(!0u32, |c, b| {
                (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 })
            });
            // Fassung, Merkmale, Verfahren, Zeit, Datum (1.1.2000), Prüfsumme, Größen, Namenslänge, Zusatz
            let mut kopf = [20u16, 0, 0, 0, 0x2821].iter().flat_map(|z| z.to_le_bytes()).collect::<Vec<u8>>();
            kopf.extend(pruef.to_le_bytes());
            kopf.extend((inhalt.len() as u32).to_le_bytes().repeat(2));
            kopf.extend((name.len() as u16).to_le_bytes());
            kopf.extend([0, 0]);
            hinten.extend([b"PK\x01\x02".as_slice(), &[20, 0], &kopf, &[0; 10], &(vorn.len() as u32).to_le_bytes(), name].concat());
            vorn.extend([b"PK\x03\x04".as_slice(), &kopf, name, inhalt].concat());
        }
        let anzahl = (dateien.len() as u16).to_le_bytes().repeat(2);
        let ende = [b"PK\x05\x06".as_slice(), &[0; 4], &anzahl, &(hinten.len() as u32).to_le_bytes(),
            &(vorn.len() as u32).to_le_bytes(), &[0, 0]].concat();
        fs::write(ziel, [vorn, hinten, ende].concat()).unwrap();
    }

    #[test]
    fn umlaute_aus_altem_windows() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("alt.zip");
        // „Größe.txt“, „Gräße.txt“ und „Übung/ä.txt“ in Codepage 850
        altes_windows_zip(&a, &[(b"Gr\x94\xe1e.txt", b"oe"), (b"Gr\x84\xe1e.txt", b"ae"), (b"\x9abung/\x84.txt", b"tief")]);
        assert_eq!(namen(&ordner_lesen(&a).unwrap()), ["Gräße.txt", "Größe.txt", "Übung"]);
        // Öffnen
        let wollen = [a.join("Größe.txt"), a.join("Gräße.txt"), a.join("Übung")];
        let echt = bereitstellen_in(&wollen, &t.path().join("ablage"), Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap();
        assert_eq!(fs::read_to_string(&echt[0]).unwrap(), "oe");
        assert_eq!(fs::read_to_string(&echt[1]).unwrap(), "ae");
        assert_eq!(fs::read_to_string(echt[2].join("ä.txt")).unwrap(), "tief");
        // Entpacken
        let ziel = t.path().join("ziel");
        fs::create_dir(&ziel).unwrap();
        let b = archiv::entpacken(&a, &ziel, &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        for (n, inhalt) in [("Größe.txt", "oe"), ("Gräße.txt", "ae"), ("Übung/ä.txt", "tief")] {
            assert_eq!(fs::read_to_string(ziel.join("alt").join(n)).unwrap(), inhalt);
        }
        // Was UTF-8 ist, auch ungekennzeichnet, bleibt es
        altes_windows_zip(&a, &[("Größe.txt".as_bytes(), b"oe")]);
        assert_eq!(namen(&ordner_lesen(&a).unwrap()), ["Größe.txt"]);
        assert!(!inhalt(&a).unwrap().alte_namen);
    }

    #[test]
    fn archiv_im_archiv_und_kaputtes() {
        let t = tempfile::tempdir().unwrap();
        let q = testbaum(t.path());
        packen(&q, &t.path().join("innen.tar.gz"), &["-z"]);
        let aussen_q = t.path().join("aussen");
        fs::create_dir_all(aussen_q.join("Ordner")).unwrap();
        fs::rename(t.path().join("innen.tar.gz"), aussen_q.join("Ordner/innen.tar.gz")).unwrap();
        let a = t.path().join("aussen.zip");
        packen(&aussen_q, &a, &["--format", "zip"]);
        let tief = a.join("Ordner/innen.tar.gz/Fotos");
        assert_eq!(namen(&ordner_lesen(&tief).unwrap()), ["Urlaub", "ä ö.txt"]);
        // Auch an seiner Wurzel, und als Datei herausgeholt bleibt es eine (beschreibbar zum Kopieren)
        assert!(namen(&ordner_lesen(&a.join("Ordner/innen.tar.gz")).unwrap()).contains(&"Fotos".to_string()));
        assert!(!eintrag_lesen(&a.join("Ordner/innen.tar.gz")).unwrap().ist_ordner());
        let ablage = t.path().join("ablage");
        let geholt = bereitstellen_in(&[a.join("Ordner/innen.tar.gz")], &ablage, Zweck::Kopie, &Steuerung::default(), &mut ohne).unwrap();
        assert!(geholt[0].starts_with(&ablage) && geholt[0].ends_with("kopie/Ordner/innen.tar.gz"), "{geholt:?}");
        assert!(!fs::metadata(&geholt[0]).unwrap().permissions().readonly());
        assert_eq!(eintrag_lesen(&tief.join("Urlaub/b.txt")).unwrap().groesse, 2);

        fs::write(t.path().join("kaputt.zip"), "kein zip").unwrap();
        let f = ordner_lesen(&t.path().join("kaputt.zip")).unwrap_err();
        assert!(f.contains("kein Archiv"), "{f}");
    }

    #[test]
    fn suchen_im_archiv() {
        let t = tempfile::tempdir().unwrap();
        let q = testbaum(t.path());
        let a = t.path().join("p.zip");
        packen(&q, &a, &["--format", "zip"]);
        let finde = |wo: &Path, text: &str, versteckte| {
            let mut v: Vec<String> = suchen(wo, &Anfrage::neu(text).unwrap(), versteckte, 100)
                .unwrap()
                .into_iter()
                .map(|e| e.pfad.strip_prefix(&a).unwrap().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(finde(&a, "b", false), ["Fotos/Urlaub", "Fotos/Urlaub/b.txt", "brief.txt"]);
        assert_eq!(finde(&a.join("Fotos"), "b.txt", false), ["Fotos/Urlaub/b.txt"]);
        assert_eq!(finde(&a, "versteckt", false), Vec::<String>::new());
        assert_eq!(finde(&a, "versteckt", true), [".versteckt"]);
        assert_eq!(finde(&a, "\"a o\"", false), ["Fotos/ä ö.txt"], "gefaltet wie die Suche sonst");
        assert_eq!(finde(&a, "groesse:>6", false), ["Fotos/ä ö.txt"]);
        assert_eq!(finde(&a, "art:ordner", false), ["Fotos", "Fotos/Urlaub", "leer", "we[ir]d*"]);
    }

    #[test]
    fn passwort_wird_verstaendlich() {
        let t = tempfile::tempdir().unwrap();
        let q = testbaum(t.path());
        let a = t.path().join("geheim.zip");
        packen(&q, &a, &["--format", "zip", "--options", "zip:encryption=zipcrypt", "--passphrase", "abc"]);
        // Die Liste steht bei ZIP offen da, die Inhalte nicht
        assert!(namen(&ordner_lesen(&a).unwrap()).contains(&"brief.txt".to_string()));
        assert!(inhalt(&a).unwrap().verschluesselt());
        let f = bereitstellen_in(&[a.join("brief.txt")], &t.path().join("ablage"), Zweck::Kopie, &Steuerung::default(), &mut ohne)
            .unwrap_err();
        assert_eq!(f, PASSWORT);
        assert!(!t.path().join("ablage").exists());
        // Und Entpacken bricht ab, statt am Terminal nach dem Passwort zu fragen
        let ziel = t.path().join("ziel");
        fs::create_dir(&ziel).unwrap();
        let b = archiv::entpacken(&a, &ziel, &Steuerung::default(), &mut ohne);
        assert!(b.fehler.first().is_some_and(|f| f.contains("Passwort")), "{:?}", b.fehler);
    }

    #[test]
    fn aufraeumen_nimmt_nur_altes() {
        let t = tempfile::tempdir().unwrap();
        let alt = t.path().join("alt");
        let neu = t.path().join("neu");
        fs::create_dir_all(alt.join("x")).unwrap();
        fs::write(alt.join("x/datei"), "d").unwrap();
        schreibschutz(&alt);
        fs::create_dir(&neu).unwrap();
        let vor_zwei_tagen = SystemTime::now() - Duration::from_secs(48 * 3600);
        fs::File::open(&alt).unwrap().set_modified(vor_zwei_tagen).unwrap();
        aufraeumen(t.path(), Duration::from_secs(24 * 3600));
        assert!(!alt.exists() && neu.exists());
    }

    #[test]
    fn beschaedigtes_bleibt_nicht_in_der_ablage() {
        let t = tempfile::tempdir().unwrap();
        let q = t.path().join("q");
        fs::create_dir_all(q.join("o")).unwrap();
        fs::write(q.join("o/kaputt"), "das-hier-wird-gestoert").unwrap();
        fs::write(q.join("o/heil"), "heil").unwrap();
        let a = t.path().join("p.zip");
        packen(&q, &a, &["--format", "zip", "--options", "zip:compression=store"]);
        let mut d = fs::read(&a).unwrap();
        let i = d.windows(9).position(|f| f == b"das-hier-").unwrap();
        d[i] = b'X';
        fs::write(&a, d).unwrap();
        let ablage = t.path().join("ablage");
        // Auch beim zweiten Mal: vorher galt die Datei mit der richtigen Größe dann als heil
        for wollen in ["o/kaputt", "o/kaputt", "o"] {
            let f = bereitstellen_in(&[a.join(wollen)], &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap_err();
            assert!(f.contains("o/kaputt“ ist im Archiv beschädigt"), "{f}");
        }
        let heil = bereitstellen_in(&[a.join("o/heil")], &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap();
        assert_eq!(fs::read_to_string(&heil[0]).unwrap(), "heil");
    }

    #[test]
    fn nichts_hinter_verknuepfungen_hinaus() {
        let t = tempfile::tempdir().unwrap();
        let fremd = t.path().join("fremd");
        fs::create_dir_all(t.path().join("q")).unwrap();
        fs::create_dir(&fremd).unwrap();
        // So groß wie der Eintrag im Archiv: Sie sähe aus wie schon geholt
        fs::write(fremd.join("f"), "meins").unwrap();
        std::os::unix::fs::symlink(&fremd, t.path().join("q/v")).unwrap();
        let sh = "cd \"$1\"; bsdtar -cf l1.tar -C q v; printf xxxxx >f; bsdtar -cf l2.tar -s ',^f$,v/f,' f; bsdtar -cf p.tar @l1.tar @l2.tar";
        assert!(Command::new("sh").args(["-ec", sh, "sh"]).arg(t.path()).status().unwrap().success());
        let a = t.path().join("p.tar");
        let ablage = t.path().join("ablage");
        // Erst die Verknüpfung selbst in die Ablage, dann etwas „darin“
        for wollen in [&["v"][..], &["v/f"], &["v", "v/f"]] {
            let pfade: Vec<PathBuf> = wollen.iter().map(|w| a.join(w)).collect();
            let _ = bereitstellen_in(&pfade, &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne);
            let m = fs::metadata(fremd.join("f")).unwrap();
            assert!(!m.permissions().readonly(), "{wollen:?}: fremde Datei verändert");
            assert_eq!(fs::read_to_string(fremd.join("f")).unwrap(), "meins", "{wollen:?}");
        }
        // Liegt die Verknüpfung doch schon in der Ablage, gilt die fremde Datei nicht als geholt
        let ziel = ablage_fuer(&a, &ablage).unwrap().join("ansehen");
        freigeben(&ziel);
        let _ = fs::remove_dir_all(ziel.join("v"));
        fs::create_dir_all(&ziel).unwrap();
        std::os::unix::fs::symlink(&fremd, ziel.join("v")).unwrap();
        let f = bereitstellen_in(&[a.join("v/f")], &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap_err();
        assert!(f.contains("hinter einer Verknüpfung"), "{f}");
        assert!(!fs::metadata(fremd.join("f")).unwrap().permissions().readonly());
    }

    #[test]
    fn geheimes_verschwindet_mit_nexplorer() {
        let t = tempfile::tempdir().unwrap();
        let eigene = geheime_ablage(t.path());
        // Größer als jede Prozessnummer: die gibt es nicht
        let fremde = t.path().join("geheim-4194999");
        let lebende = t.path().join("geheim-1");
        for o in [&eigene, &fremde, &lebende, &t.path().join("Paket.zip-1234")] {
            fs::create_dir_all(o.join("x")).unwrap();
            fs::write(o.join("x/f"), "f").unwrap();
            schreibschutz(o);
        }
        geheimes_wegraeumen_in(t.path(), false, Duration::from_secs(3600));
        assert!(fremde.exists());
        geheimes_wegraeumen_in(t.path(), false, Duration::ZERO);
        assert!(eigene.exists() && lebende.exists() && !fremde.exists());
        geheimes_wegraeumen_in(t.path(), true, Duration::ZERO);
        assert!(!eigene.exists() && lebende.exists() && t.path().join("Paket.zip-1234").exists());
    }
}
