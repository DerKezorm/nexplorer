//! Rechte ändern wie im Reiter „Berechtigungen“ von Dolphin: je Besitzer, Gruppe und Andere kein Zugriff, lesen oder
//! lesen und schreiben, dazu „ausführbar“ für Dateien und die Gruppe. Auf Wunsch für alles in einem Ordner.
//!
//! Geändert wird nur, was man auch angefasst hat: Eine Klasse ohne Wunsch behält ihre Bits genau, die Sonderbits
//! (setuid, setgid, sticky) bleiben immer. Jede Änderung merkt sich den Stand davor, damit Strg+Z sie zurücknimmt.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::dateiop::{fehlertext, Bericht};
use crate::tf;

/// Was eine Klasse (Besitzer, Gruppe, Andere) darf
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zugriff {
    Keiner,
    /// Dateien: lesen. Ordner: Inhalt anzeigen (r-x)
    Lesen,
    /// Dateien: lesen und schreiben. Ordner: Inhalt anzeigen und ändern (rwx)
    Schreiben,
}

impl Zugriff {
    /// Aus den drei Bits einer Klasse (rwx als 0..7)
    pub fn aus(bits: u32) -> Zugriff {
        match (bits & 4 != 0, bits & 2 != 0) {
            (true, true) => Zugriff::Schreiben,
            (true, false) => Zugriff::Lesen,
            _ => Zugriff::Keiner,
        }
    }
}

/// Was geändert werden soll; `None`: so lassen
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wunsch {
    pub besitzer: Option<Zugriff>,
    pub gruppe: Option<Zugriff>,
    pub andere: Option<Zugriff>,
    /// Nur Dateien: ausführbar für alle, die lesen dürfen
    pub ausfuehrbar: Option<bool>,
    /// Neue Gruppe (Nummer)
    pub gid: Option<u32>,
    /// Bei Ordnern auch alles darin
    pub darin: bool,
}

/// Eine Änderung an einem Eintrag: Rechte und Gruppe vorher und nachher
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aenderung {
    pub pfad: PathBuf,
    pub modus_vorher: u32,
    pub modus_nachher: u32,
    pub gid_vorher: u32,
    pub gid_nachher: u32,
}

/// Die neuen Rechte (ohne Dateiart-Bits) für einen Eintrag mit den Rechten `alt`
pub fn modus_fuer(alt: u32, ordner: bool, w: &Wunsch) -> u32 {
    let mut neu = alt & 0o7777;
    for (stelle, wunsch) in [(6, w.besitzer), (3, w.gruppe), (0, w.andere)] {
        let alt_bits = (alt >> stelle) & 7;
        let bits = match wunsch {
            None => alt_bits,
            Some(z) => {
                let rw = match z {
                    Zugriff::Keiner => 0,
                    Zugriff::Lesen => 4,
                    Zugriff::Schreiben => 6,
                };
                if ordner {
                    // Ohne x lässt sich ein Ordner nicht betreten: wer lesen darf, darf hinein
                    if rw != 0 {
                        rw | 1
                    } else {
                        0
                    }
                } else {
                    // Ausführbar bleibt, wie es war, solange man lesen darf
                    rw | if rw != 0 { alt_bits & 1 } else { 0 }
                }
            }
        };
        neu = (neu & !(7 << stelle)) | (bits << stelle);
    }
    if !ordner {
        if let Some(x) = w.ausfuehrbar {
            for stelle in [6, 3, 0] {
                let lesen = (neu >> stelle) & 4 != 0;
                if x && lesen {
                    neu |= 1 << stelle;
                } else if !x {
                    neu &= !(1 << stelle);
                }
            }
        }
    }
    neu
}

/// Was sich an `pfade` (und mit `darin` an allem darunter) ändern würde. Verknüpfungen bleiben, wie sie sind (chmod
/// träfe ihr Ziel). Einträge, an denen sich nichts ändert, fehlen in der Liste.
pub fn planen(pfade: &[PathBuf], w: &Wunsch) -> (Vec<Aenderung>, Vec<String>) {
    let mut aenderungen = Vec::new();
    let mut fehler = Vec::new();
    let mut stapel: Vec<(PathBuf, bool)> = pfade.iter().rev().map(|p| (p.clone(), true)).collect();
    while let Some((pfad, oben)) = stapel.pop() {
        let d = match fs::symlink_metadata(&pfad) {
            Ok(d) => d,
            Err(e) => {
                fehler.push(tf!("„{}“: {}", pfad.display(), fehlertext(&e)));
                continue;
            }
        };
        if d.file_type().is_symlink() {
            continue;
        }
        let ordner = d.is_dir();
        // Darin bekommen Dateien kein „ausführbar“ aufgezwungen: das gilt nur für die gewählten
        let wunsch = if oben { w.clone() } else { Wunsch { ausfuehrbar: None, ..w.clone() } };
        let modus_vorher = d.permissions().mode() & 0o7777;
        let modus_nachher = modus_fuer(modus_vorher, ordner, &wunsch);
        let gid_nachher = w.gid.unwrap_or(d.gid());
        if modus_nachher != modus_vorher || gid_nachher != d.gid() {
            aenderungen.push(Aenderung { pfad: pfad.clone(), modus_vorher, modus_nachher, gid_vorher: d.gid(), gid_nachher });
        }
        if ordner && w.darin {
            match fs::read_dir(&pfad) {
                Ok(eintraege) => {
                    let mut kinder: Vec<PathBuf> = eintraege.flatten().map(|e| e.path()).collect();
                    kinder.sort();
                    stapel.extend(kinder.into_iter().rev().map(|k| (k, false)));
                }
                Err(e) => fehler.push(tf!("„{}“: {}", pfad.display(), fehlertext(&e))),
            }
        }
    }
    (aenderungen, fehler)
}

/// Führt Änderungen aus (`zurueck`: nimmt sie zurück). Gibt den Bericht und die Änderungen, die geklappt haben.
pub fn anwenden(aenderungen: &[Aenderung], zurueck: bool) -> (Bericht, Vec<Aenderung>) {
    let mut bericht = Bericht::default();
    let mut geklappt = Vec::new();
    for a in aenderungen {
        let (modus, gid, gid_alt) =
            if zurueck { (a.modus_vorher, a.gid_vorher, a.gid_nachher) } else { (a.modus_nachher, a.gid_nachher, a.gid_vorher) };
        let mut ergebnis: io::Result<()> = Ok(());
        // Erst die Gruppe: chown löscht unter Umständen setgid, die Rechte danach stellen es wieder her
        if gid != gid_alt {
            ergebnis = std::os::unix::fs::lchown(&a.pfad, None, Some(gid));
        }
        if ergebnis.is_ok() {
            ergebnis = fs::set_permissions(&a.pfad, fs::Permissions::from_mode(modus));
        }
        match ergebnis {
            Ok(()) => {
                bericht.ziele.push(a.pfad.clone());
                bericht.erledigt += 1;
                geklappt.push(a.clone());
            }
            Err(e) => bericht.fehler.push(tf!("„{}“: {}", a.pfad.display(), fehlertext(&e))),
        }
    }
    (bericht, geklappt)
}

/// Die Gruppen, in denen der Benutzer ist (in die er eine eigene Datei geben darf): (Nummer, Name)
pub fn eigene_gruppen() -> Vec<(u32, String)> {
    // SAFETY: getgroups schreibt höchstens `n` Einträge in den Puffer
    let mut liste: Vec<u32> = unsafe {
        let n = libc::getgroups(0, std::ptr::null_mut());
        let mut puffer = vec![0 as libc::gid_t; n.max(0) as usize];
        let n = libc::getgroups(n, puffer.as_mut_ptr());
        puffer.truncate(n.max(0) as usize);
        puffer
    };
    // SAFETY: getegid hat keine Vorbedingungen
    liste.push(unsafe { libc::getegid() });
    liste.sort_unstable();
    liste.dedup();
    let mut gruppen: Vec<(u32, String)> = liste.into_iter().map(|g| (g, crate::eigenschaften::gruppe(g))).collect();
    gruppen.sort_by_key(|(_, n)| n.to_lowercase());
    gruppen
}

/// Darf der Benutzer die Rechte dieses Eintrags ändern? (Nur der Besitzer, oder root.)
pub fn darf_aendern(pfad: &Path) -> bool {
    // SAFETY: geteuid hat keine Vorbedingungen
    let ich = unsafe { libc::geteuid() };
    fs::symlink_metadata(pfad).is_ok_and(|d| ich == 0 || d.uid() == ich)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modus_je_klasse() {
        let w = |b, g, a| Wunsch { besitzer: b, gruppe: g, andere: a, ..Default::default() };
        use Zugriff::*;
        // Dateien: ausführbar bleibt, solange man lesen darf; Ordner bekommen x zu r
        assert_eq!(modus_fuer(0o755, false, &w(None, Some(Lesen), Some(Keiner))), 0o750);
        assert_eq!(modus_fuer(0o644, false, &w(Some(Schreiben), Some(Schreiben), None)), 0o664);
        assert_eq!(modus_fuer(0o700, true, &w(None, Some(Lesen), Some(Lesen))), 0o755);
        assert_eq!(modus_fuer(0o755, true, &w(None, None, Some(Keiner))), 0o750);
        // Unberührte Klassen behalten Seltsames, Sonderbits bleiben
        assert_eq!(modus_fuer(0o4712, false, &w(None, Some(Lesen), None)), 0o4752);
        // Ausführbar für alle, die lesen dürfen; aus nimmt es allen
        let x = |an| Wunsch { ausfuehrbar: Some(an), ..Default::default() };
        assert_eq!(modus_fuer(0o640, false, &x(true)), 0o750);
        assert_eq!(modus_fuer(0o755, false, &x(false)), 0o644);
        assert_eq!(modus_fuer(0o755, true, &x(false)), 0o755);
        assert_eq!(Zugriff::aus(7), Schreiben);
        assert_eq!(Zugriff::aus(5), Lesen);
        assert_eq!(Zugriff::aus(2), Keiner);
    }

    #[test]
    fn planen_anwenden_zuruecknehmen() {
        let t = tempfile::tempdir().unwrap();
        let o = t.path().join("Ordner");
        fs::create_dir_all(o.join("tief")).unwrap();
        fs::write(o.join("a.sh"), "x").unwrap();
        fs::write(o.join("tief/b.txt"), "x").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", o.join("verweis")).unwrap();
        for (p, m) in [(&o, 0o755), (&o.join("tief"), 0o755), (&o.join("a.sh"), 0o755), (&o.join("tief/b.txt"), 0o644)] {
            fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
        }
        let modus = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o7777;

        // Andere: kein Zugriff, für alles darin; „ausführbar“ betrifft nur das Gewählte (hier ein Ordner: nichts)
        let w = Wunsch { andere: Some(Zugriff::Keiner), ausfuehrbar: Some(false), darin: true, ..Default::default() };
        let (plan, fehler) = planen(std::slice::from_ref(&o), &w);
        assert!(fehler.is_empty());
        assert_eq!(plan.len(), 4, "Verknüpfung bleibt außen vor: {plan:?}");
        let (b, geklappt) = anwenden(&plan, false);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!((modus(&o), modus(&o.join("a.sh")), modus(&o.join("tief/b.txt"))), (0o750, 0o750, 0o640));

        // Ohne „darin“ nur der Ordner selbst
        let nur = Wunsch { gruppe: Some(Zugriff::Keiner), ..Default::default() };
        assert_eq!(planen(std::slice::from_ref(&o), &nur).0.len(), 1);

        // Zurück: alles wie vorher
        anwenden(&geklappt, true);
        assert_eq!((modus(&o), modus(&o.join("a.sh")), modus(&o.join("tief/b.txt"))), (0o755, 0o755, 0o644));
        // Nichts zu tun, nichts in der Liste
        assert!(planen(std::slice::from_ref(&o), &Wunsch::default()).0.is_empty());
    }
}
