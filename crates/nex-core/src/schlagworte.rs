//! Schlagworte an Dateien und Ordnern. Sie stehen wie bei KDE (Dolphin, Baloo) im erweiterten Attribut
//! `user.xdg.tags`, durch Kommas getrennt; so sieht Dolphin, was nexplorer vergibt, und umgekehrt. Farben kennt das
//! Attribut nicht, die verwaltet die Oberfläche.
//!
//! Erweiterte Attribute gibt es auf ext4, btrfs, XFS und tmpfs, nicht aber auf FAT, exFAT und den meisten
//! Netzlaufwerken; dort meldet `setzen` einen Fehler.

use std::ffi::CString;
use std::fs::{File, Permissions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::dateiop::{self, Bericht};
use crate::{t, tf};

pub const ATTRIBUT: &str = "user.xdg.tags";

/// Taugt der Text als Schlagwort? Kein Komma (das trennt im Attribut), nicht leer.
pub fn gueltig(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(',')
}

/// Zerlegt den Inhalt des Attributs; leere Teile fallen weg, doppelte auch
pub fn zerlegen(wert: &[u8]) -> Vec<String> {
    let mut aus: Vec<String> = Vec::new();
    for teil in String::from_utf8_lossy(wert).split(',') {
        let teil = teil.trim();
        if !teil.is_empty() && !aus.iter().any(|a| a == teil) {
            aus.push(teil.to_string());
        }
    }
    aus
}

fn c_pfad(pfad: &Path) -> io::Result<CString> {
    CString::new(pfad.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

/// Liest ein Attribut; `None`, wenn es fehlt oder das Dateisystem keine kennt. `folgen`: bei einer Verknüpfung das Ziel.
pub(crate) fn attribut(pfad: &Path, name: &str, folgen: bool) -> Option<Vec<u8>> {
    let p = c_pfad(pfad).ok()?;
    let n = CString::new(name).ok()?;
    let mut puffer = vec![0u8; 256];
    loop {
        // SAFETY: gültige C-Zeichenketten, Puffer mit der angegebenen Länge
        let r = unsafe {
            let f = if folgen { libc::getxattr } else { libc::lgetxattr };
            f(p.as_ptr(), n.as_ptr(), puffer.as_mut_ptr().cast(), puffer.len())
        };
        if r >= 0 {
            puffer.truncate(r as usize);
            return Some(puffer);
        }
        if io::Error::last_os_error().raw_os_error() != Some(libc::ERANGE) || puffer.len() > 1 << 16 {
            return None;
        }
        puffer.resize(puffer.len() * 4, 0);
    }
}

// Für Tests: ein Ordner, in dem es keine geben soll
#[cfg(test)]
thread_local!(pub(crate) static OHNE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) });

/// Kennt das Dateisystem hier Schlagworte?
pub fn moeglich(ordner: &Path) -> bool {
    #[cfg(test)]
    if OHNE.with(|o| o.borrow().as_deref() == Some(ordner)) {
        return false;
    }
    let (Ok(p), Ok(n)) = (c_pfad(ordner), CString::new(ATTRIBUT)) else { return false };
    // SAFETY: gültige C-Zeichenketten; ohne Puffer fragt der Aufruf nur nach der Länge
    let r = unsafe { libc::getxattr(p.as_ptr(), n.as_ptr(), std::ptr::null_mut(), 0) };
    r >= 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ENOTSUP)
}

/// Was jemand einem Eintrag selbst gegeben hat: Schlagworte, Sterne, Kommentar
const VON_HAND: [&str; 3] = [ATTRIBUT, "user.baloo.rating", "user.xdg.comment"];

/// Wie viele Einträge unter `pfade` Schlagworte, Sterne oder einen Kommentar tragen, und der erste davon
pub fn von_hand_versehen(pfade: &[PathBuf], abbruch: &AtomicBool) -> (usize, Option<PathBuf>) {
    let (mut anzahl, mut erster) = (0, None);
    let mut stapel: Vec<PathBuf> = pfade.iter().rev().cloned().collect();
    while let Some(p) = stapel.pop() {
        if abbruch.load(Ordering::Relaxed) {
            break;
        }
        let traegt = |n: &&str| attribut(&p, n, false).is_some_and(|w| !w.is_empty() && !(n.ends_with("rating") && w == b"0"));
        if VON_HAND.iter().any(|n| traegt(&n)) {
            anzahl += 1;
            erster.get_or_insert_with(|| p.clone());
        }
        if std::fs::symlink_metadata(&p).is_ok_and(|d| d.is_dir()) {
            stapel.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        }
    }
    (anzahl, erster)
}

/// Die Schlagworte eines Eintrags (bei Verknüpfungen die des Ziels)
pub fn lesen(pfad: &Path) -> Vec<String> {
    attribut(pfad, ATTRIBUT, true).map(|w| zerlegen(&w)).unwrap_or_default()
}

/// Wie `lesen`, ohne einer Verknüpfung zu folgen: für das Durchsuchen ganzer Bäume
pub fn lesen_ohne_folgen(pfad: &Path) -> Vec<String> {
    attribut(pfad, ATTRIBUT, false).map(|w| zerlegen(&w)).unwrap_or_default()
}

/// Setzt ein Attribut (bei Verknüpfungen am Ziel); `None` oder leer entfernt es. `geht_nicht` ist die Meldung, wenn
/// das Laufwerk es nicht speichern kann.
pub(crate) fn attribut_setzen(pfad: &Path, name: &str, wert: Option<&[u8]>, geht_nicht: &str) -> io::Result<()> {
    let p = c_pfad(pfad)?;
    let n = CString::new(name).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let wert = wert.filter(|w| !w.is_empty());
    // SAFETY: gültige C-Zeichenketten, Wert mit der angegebenen Länge
    let r = match wert {
        None => {
            let r = unsafe { libc::removexattr(p.as_ptr(), n.as_ptr()) };
            if r < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENODATA) { 0 } else { r }
        }
        Some(w) => unsafe { libc::setxattr(p.as_ptr(), n.as_ptr(), w.as_ptr().cast(), w.len(), 0) },
    };
    if r < 0 {
        let e = io::Error::last_os_error();
        return Err(match e.raw_os_error() {
            Some(libc::ENOTSUP) => io::Error::new(e.kind(), geht_nicht.to_string()),
            _ => e,
        });
    }
    Ok(())
}

/// Setzt die Schlagworte eines Eintrags; eine leere Liste entfernt das Attribut.
pub fn setzen(pfad: &Path, schlagworte: &[String]) -> io::Result<()> {
    let p = c_pfad(pfad)?;
    let n = CString::new(ATTRIBUT).expect("fester Name");
    // SAFETY: gültige C-Zeichenketten, Wert mit der angegebenen Länge
    let r = if schlagworte.is_empty() {
        let r = unsafe { libc::removexattr(p.as_ptr(), n.as_ptr()) };
        if r < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENODATA) { 0 } else { r }
    } else {
        let wert = schlagworte.join(",");
        unsafe { libc::setxattr(p.as_ptr(), n.as_ptr(), wert.as_ptr().cast(), wert.len(), 0) }
    };
    if r < 0 {
        let e = io::Error::last_os_error();
        return Err(match e.raw_os_error() {
            Some(libc::ENOTSUP) => io::Error::new(e.kind(), t!("Dieses Laufwerk kann keine Schlagworte speichern")),
            _ => e,
        });
    }
    Ok(())
}

/// Gibt einem Eintrag ein Schlagwort oder nimmt es ihm. Gibt zurück, was vorher galt (für Rückgängig).
pub fn aendern(pfad: &Path, name: &str, dazu: bool) -> io::Result<Vec<String>> {
    let vorher = lesen(pfad);
    let mut neu: Vec<String> = vorher.iter().filter(|s| *s != name).cloned().collect();
    if dazu {
        neu.push(name.to_string());
    }
    if neu != vorher {
        setzen(pfad, &neu)?;
    }
    Ok(vorher)
}

/// Was sich an einem Eintrag geändert hat: Pfad, vorher, nachher
pub type Aenderung = (PathBuf, Vec<String>, Vec<String>);

/// Ändert die Schlagworte mehrerer Einträge: `aendern` bekommt die bisherigen und gibt die neuen. Gibt den Bericht und
/// die Änderungen (für Rückgängig); Einträge ohne Änderung zählen als erledigt, kommen aber nicht ins Journal.
pub fn bearbeiten(pfade: &[PathBuf], mut aendern: impl FnMut(&[String]) -> Vec<String>) -> (Bericht, Vec<Aenderung>) {
    let mut bericht = Bericht::default();
    let mut aenderungen = Vec::new();
    for pfad in pfade {
        let vorher = lesen(pfad);
        let nachher = aendern(&vorher);
        if nachher != vorher {
            if let Err(e) = setzen(pfad, &nachher) {
                let name = pfad.file_name().unwrap_or(pfad.as_os_str()).to_string_lossy();
                bericht.fehler.push(tf!("„{}“: {}", name, dateiop::fehlertext(&e)));
                continue;
            }
            aenderungen.push((pfad.clone(), vorher, nachher));
        }
        bericht.ziele.push(pfad.clone());
        bericht.erledigt += 1;
    }
    (bericht, aenderungen)
}

/// Gibt einem Eintrag das Schlagwort `name` oder nimmt es ihm
pub fn vergeben(pfade: &[PathBuf], name: &str, dazu: bool) -> (Bericht, Vec<Aenderung>) {
    bearbeiten(pfade, |alt| {
        let mut neu: Vec<String> = alt.iter().filter(|s| *s != name).cloned().collect();
        if dazu {
            neu.push(name.to_string());
        }
        // Reihenfolge beibehalten, wenn es schon da war
        if dazu && alt.iter().any(|s| s == name) { alt.to_vec() } else { neu }
    })
}

/// Setzt den Stand von vorher wieder (Rückgängig); gibt die Gegenrichtung zurück
pub fn zuruecksetzen(aenderungen: &[Aenderung]) -> (Bericht, Vec<Aenderung>) {
    let mut bericht = Bericht::default();
    let mut gegen = Vec::new();
    for (pfad, vorher, nachher) in aenderungen {
        match setzen(pfad, vorher) {
            Ok(()) => {
                bericht.ziele.push(pfad.clone());
                bericht.erledigt += 1;
                gegen.push((pfad.clone(), nachher.clone(), vorher.clone()));
            }
            Err(e) => {
                let name = pfad.file_name().unwrap_or(pfad.as_os_str()).to_string_lossy();
                bericht.fehler.push(tf!("„{}“: {}", name, dateiop::fehlertext(&e)));
            }
        }
    }
    (bericht, gegen)
}

/// Rechte über Besitzer und Gruppe hinaus (POSIX-ACL), wie Linux sie als Attribut zeigt
const ACL: &[u8] = b"system.posix_acl_access";
/// Bei Ordnern: die ACL, die Neues darin bekommt
const ACL_VORGABE: &[u8] = b"system.posix_acl_default";

/// Die Namen aller Attribute einer offenen Datei, durch Nullbytes getrennt
fn namen(f: &impl AsRawFd) -> Vec<u8> {
    let f = f.as_raw_fd();
    // SAFETY: offene Dateinummer; Puffer mit der angegebenen Länge
    unsafe {
        let n = libc::flistxattr(f, std::ptr::null_mut(), 0);
        let mut puffer = vec![0u8; n.max(0) as usize];
        if n > 0 {
            let n = libc::flistxattr(f, puffer.as_mut_ptr().cast(), puffer.len());
            puffer.truncate(n.max(0) as usize);
        }
        puffer
    }
}

fn wert(f: &impl AsRawFd, name: &CString) -> Option<Vec<u8>> {
    // SAFETY: offene Dateinummer, gültige C-Zeichenkette, Puffer mit der angegebenen Länge
    unsafe {
        let n = libc::fgetxattr(f.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 0);
        let mut puffer = vec![0u8; usize::try_from(n).ok()?];
        let n = libc::fgetxattr(f.as_raw_fd(), name.as_ptr(), puffer.as_mut_ptr().cast(), puffer.len());
        puffer.truncate(usize::try_from(n).ok()?);
        Some(puffer)
    }
}

/// Überträgt ein Attribut; gibt `false` und den Wert zurück, wenn das Ziel es nicht annimmt
fn eines_uebertragen(quelle: &impl AsRawFd, ziel: &impl AsRawFd, name: &[u8]) -> Result<(), Vec<u8>> {
    let Ok(name) = CString::new(name) else { return Ok(()) };
    let Some(w) = wert(quelle, &name) else { return Ok(()) };
    // SAFETY: wie oben
    match unsafe { libc::fsetxattr(ziel.as_raw_fd(), name.as_ptr(), w.as_ptr().cast(), w.len(), 0) } {
        0 => Ok(()),
        _ => Err(w),
    }
}

/// Überträgt beim Kopieren alle `user.`-Attribute (Schlagworte, Herkunft aus dem Netz …) und die Rechte `modus` samt
/// ACLs. Was das Ziel nicht kann, fällt still weg: Eine Kopie auf einen USB-Stick soll nicht an den Schlagworten
/// scheitern. Fehlen ihm die ACLs, bekommt die Gruppe nur, was sie ohne sie hätte.
pub fn alles_uebertragen(quelle: &File, ziel: &File, modus: u32) -> io::Result<()> {
    let mut modus = modus & 0o7777;
    for name in namen(quelle).split(|&b| b == 0) {
        if name.starts_with(b"user.") || name == ACL_VORGABE {
            let _ = eines_uebertragen(quelle, ziel, name);
        } else if name == ACL {
            if let Err(acl) = eines_uebertragen(quelle, ziel, name) {
                modus = ohne_acl(modus, &acl);
            }
        }
    }
    match ziel.set_permissions(Permissions::from_mode(modus)) {
        Err(e) if !matches!(e.raw_os_error(), Some(libc::EPERM | libc::EOPNOTSUPP | libc::ENOSYS)) => Err(e),
        _ => Ok(()),
    }
}

/// Mit ACL steht in den Gruppenrechten die Obergrenze für alle, die darin genannt sind, nicht das Recht der Gruppe. Das
/// steht in der ACL selbst (`linux/posix_acl_xattr.h`: Fassung, dann je Eintrag Art, Rechte und Nummer).
fn ohne_acl(modus: u32, acl: &[u8]) -> u32 {
    const GRUPPE: [u8; 2] = 4u16.to_le_bytes();
    let gruppe = acl.get(4..).unwrap_or_default().chunks_exact(8).find(|e| e[..2] == GRUPPE).map_or(0, |e| u32::from(e[2]) & 7);
    modus & (!0o070 | gruppe << 3)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// Kann das Testverzeichnis überhaupt Attribute? (tmpfs ab Linux 6.6, btrfs, ext4 ja)
    fn kann(pfad: &Path) -> bool {
        setzen(pfad, &["probe".into()]).is_ok() && setzen(pfad, &[]).is_ok()
    }

    #[test]
    fn zerlegen_wie_kde() {
        assert_eq!(zerlegen(b"Arbeit,Urlaub 2024, ,Arbeit"), ["Arbeit", "Urlaub 2024"]);
        assert!(zerlegen(b"").is_empty());
        assert!(gueltig("Projekt A") && !gueltig("a,b") && !gueltig("  "));
    }

    #[test]
    fn setzen_lesen_aendern() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("a.txt");
        fs::write(&d, b"x").unwrap();
        if !kann(&d) {
            eprintln!("Dateisystem ohne Attribute, Test übersprungen");
            return;
        }
        assert!(lesen(&d).is_empty());
        assert!(aendern(&d, "Arbeit", true).unwrap().is_empty());
        assert_eq!(aendern(&d, "Urlaub", true).unwrap(), ["Arbeit"]);
        assert_eq!(lesen(&d), ["Arbeit", "Urlaub"]);
        aendern(&d, "Arbeit", false).unwrap();
        assert_eq!(lesen(&d), ["Urlaub"]);
        aendern(&d, "Urlaub", false).unwrap();
        assert!(lesen(&d).is_empty());
        // Ganz weg, nicht leer stehen gelassen
        assert!(attribut(&d, ATTRIBUT, true).is_none());
    }

    #[test]
    fn uebertragen_nimmt_schlagworte_mit() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::write(&q, b"x").unwrap();
        fs::write(&z, b"x").unwrap();
        if !kann(&q) {
            return;
        }
        setzen(&q, &["Rot".into(), "Blau".into()]).unwrap();
        alles_uebertragen(&fs::File::open(&q).unwrap(), &fs::File::options().write(true).open(&z).unwrap(), 0o640).unwrap();
        assert_eq!(lesen(&z), ["Rot", "Blau"]);
        assert_eq!(fs::metadata(&z).unwrap().permissions().mode() & 0o7777, 0o640);
    }

    /// `user::rw-, user:1234:rw-, group::r--, mask::rw-, other::---`
    pub(crate) fn acl_mit_maske() -> Vec<u8> {
        let mut acl = 2u32.to_le_bytes().to_vec();
        for (art, rechte, nummer) in [(1u16, 6u16, u32::MAX), (2, 6, 1234), (4, 4, u32::MAX), (16, 6, u32::MAX), (32, 0, u32::MAX)] {
            acl.extend(art.to_le_bytes());
            acl.extend(rechte.to_le_bytes());
            acl.extend(nummer.to_le_bytes());
        }
        acl
    }

    #[test]
    fn acl_geht_mit_oder_die_gruppe_bekommt_nicht_mehr() {
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q"), t.path().join("z"));
        fs::write(&q, b"x").unwrap();
        fs::write(&z, b"x").unwrap();
        // Ohne ACL am Ziel bliebe von rw- (der Obergrenze) nur r--, das Recht der Gruppe
        assert_eq!(ohne_acl(0o660, &acl_mit_maske()), 0o640);
        assert_eq!(ohne_acl(0o755, &[]), 0o705, "ohne Angabe nichts");
        let name = "system.posix_acl_access";
        if attribut_setzen(&q, name, Some(&acl_mit_maske()), "ACLs").is_err() {
            eprintln!("Dateisystem ohne ACLs, Rest übersprungen");
            return;
        }
        let modus = fs::metadata(&q).unwrap().permissions().mode() & 0o7777;
        assert_eq!(modus, 0o660);
        alles_uebertragen(&fs::File::open(&q).unwrap(), &fs::File::options().write(true).open(&z).unwrap(), modus).unwrap();
        assert_eq!(attribut(&z, name, true), attribut(&q, name, true));
        assert_eq!(fs::metadata(&z).unwrap().permissions().mode() & 0o7777, 0o660);
        // Ein Ziel, das keine ACLs annimmt (eine Pipe): Die Gruppe bekommt nur ihr eigenes Recht
        let ohne = fs::File::from(std::os::fd::OwnedFd::from(std::io::pipe().unwrap().1));
        alles_uebertragen(&fs::File::open(&q).unwrap(), &ohne, modus).unwrap();
        assert_eq!(ohne.metadata().unwrap().permissions().mode() & 0o7777, 0o640);
    }

    #[test]
    fn vergeben_und_zuruecksetzen() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::write(&a, b"x").unwrap();
        fs::write(&b, b"x").unwrap();
        if !kann(&a) {
            return;
        }
        setzen(&a, &["Rot".into(), "Blau".into()]).unwrap();
        let (bericht, aenderungen) = vergeben(&[a.clone(), b.clone()], "Rot", true);
        assert_eq!(bericht.erledigt, 2);
        // a hatte es schon: Reihenfolge bleibt, keine Änderung im Journal
        assert_eq!(lesen(&a), ["Rot", "Blau"]);
        assert_eq!(aenderungen, [(b.clone(), vec![], vec!["Rot".to_string()])]);
        let (_, gegen) = zuruecksetzen(&aenderungen);
        assert!(lesen(&b).is_empty());
        zuruecksetzen(&gegen);
        assert_eq!(lesen(&b), ["Rot"]);
        // Ein fehlender Eintrag ist ein Fehler, kein Abbruch
        let (bericht, _) = vergeben(&[t.path().join("fehlt"), a.clone()], "Grün", true);
        assert_eq!((bericht.erledigt, bericht.fehler.len()), (1, 1));
    }

    #[test]
    fn wo_es_schlagworte_gibt() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("a");
        std::fs::write(&datei, "").unwrap();
        assert_eq!(moeglich(t.path()), setzen(&datei, &["x".into()]).is_ok());
        assert!(!moeglich(Path::new("/proc")));
    }
}
