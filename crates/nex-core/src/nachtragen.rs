//! Schlagworte gleich beim Speichern: Der Dialog kennt nur den Pfad, die Datei schreibt das andere Programm erst danach,
//! oft unter anderem Namen mit Umbenennen am Schluss und manchmal in mehreren Schritten. Die Schlagworte stehen im
//! Attribut der Datei selbst (schlagworte.rs); eine neue Datei an derselben Stelle hat keine mehr.
//!
//! Darum merkt sich `Nachtrag::vorbereiten`, was vor dem Speichern dalag, und `ausfuehren` wartet, bis das Programm
//! geschrieben hat und kurz Ruhe ist, setzt die Schlagworte und bleibt noch einen Moment dabei: Kommt an derselben Stelle
//! eine neue Datei (Umbenennen darüber), bekommt auch sie sie. Wird nichts geschrieben, geschieht nichts.
//!
//! Ein Ordner im Netz kann hängen: nur in einem eigenen Thread aufrufen.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::beobachter::Beobachter;
use crate::{halbfertig, schlagworte};
use crate::tf;

#[derive(Clone, Copy, Debug)]
pub struct Zeiten {
    /// So lange muss die Datei unverändert sein
    pub ruhe: Duration,
    /// So lange bleibt der Nachtrag danach noch dabei
    pub nachlauf: Duration,
    /// Rührt sich so lange nichts, gibt er auf. Ein wachsender Download rührt sich.
    pub geduld: Duration,
    /// Länger wartet er nie
    pub hoechstens: Duration,
}

impl Default for Zeiten {
    fn default() -> Self {
        Zeiten {
            ruhe: Duration::from_millis(1500),
            nachlauf: Duration::from_secs(15),
            geduld: Duration::from_secs(600),
            hoechstens: Duration::from_secs(12 * 3600),
        }
    }
}

/// Woran man merkt, dass eine Datei neu ist oder sich geändert hat
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stand {
    geraet: u64,
    nummer: u64,
    groesse: u64,
    zeit: (i64, i64),
}

fn stand(pfad: &Path) -> Option<Stand> {
    let m = fs::metadata(pfad).ok().filter(|m| m.is_file())?;
    Some(Stand { geraet: m.dev(), nummer: m.ino(), groesse: m.len(), zeit: (m.mtime(), m.mtime_nsec()) })
}

struct Ziel {
    pfad: PathBuf,
    /// Was vor dem Speichern dalag
    vorher: Option<Stand>,
    /// Was die Datei bekommt: ihre alten Schlagworte und die gewählten
    worte: Vec<String>,
    zuletzt: Option<Stand>,
    geaendert: Instant,
    /// Welche Datei (Gerät, Nummer) sie schon hat, und seit wann
    gesetzt: Option<((u64, u64), Instant)>,
    /// Ging nicht, etwa auf einem Stick mit FAT
    aufgegeben: bool,
}

pub struct Nachtrag {
    ziele: Vec<Ziel>,
}

/// Wie es ausging
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ausgang {
    pub gesetzt: Vec<PathBuf>,
    pub fehler: Vec<String>,
}

impl Nachtrag {
    /// Bevor das Programm seine Antwort bekommt: festhalten, was an den Zielen schon liegt. `None`, wenn es nichts zu tun
    /// gibt (keine Schlagworte gewählt, und was ersetzt wird, hat auch keine).
    pub fn vorbereiten(pfade: &[PathBuf], neue: &[String]) -> Option<Nachtrag> {
        let jetzt = Instant::now();
        let ziele: Vec<Ziel> = pfade
            .iter()
            .filter_map(|pfad| {
                let vorher = stand(pfad);
                let mut worte = if vorher.is_some() { schlagworte::lesen(pfad) } else { Vec::new() };
                for n in neue.iter().map(|n| n.trim()).filter(|n| schlagworte::gueltig(n)) {
                    if !worte.iter().any(|w| w == n) {
                        worte.push(n.to_string());
                    }
                }
                (!worte.is_empty()).then(|| Ziel {
                    pfad: pfad.clone(),
                    vorher,
                    worte,
                    zuletzt: vorher,
                    geaendert: jetzt,
                    gesetzt: None,
                    aufgegeben: false,
                })
            })
            .collect();
        (!ziele.is_empty()).then_some(Nachtrag { ziele })
    }

    /// Wartet und setzt; kehrt zurück, wenn alles steht oder nichts mehr zu erwarten ist
    pub fn ausfuehren(mut self, zeiten: &Zeiten) -> Ausgang {
        let ordner: BTreeSet<PathBuf> = self.ziele.iter().filter_map(|z| z.pfad.parent().map(Path::to_path_buf)).collect();
        let (melden, hoeren) = mpsc::channel::<()>();
        let beobachter: Vec<_> = ordner
            .iter()
            .map(|o| {
                let melden = melden.clone();
                Beobachter::starten(o, move || {
                    let _ = melden.send(());
                })
            })
            .collect();
        // Lässt sich ein Ordner nicht beobachten, sieht der Nachtrag regelmäßig nach
        let takt = if beobachter.iter().all(Result::is_ok) { Duration::from_secs(30) } else { Duration::from_secs(2) };
        let beginn = Instant::now();
        let mut geruehrt = beginn;
        let mut teile = teildateien(&ordner);
        let mut ausgang = Ausgang::default();
        loop {
            let jetzt = Instant::now();
            // Teildateien, die sich ändern: da lädt noch etwas, vielleicht unsere Datei
            let teile_jetzt = teildateien(&ordner);
            if teile_jetzt != teile {
                geruehrt = jetzt;
                teile = teile_jetzt;
            }
            // Wann das nächste Mal nachzusehen ist, auch wenn sich nichts rührt
            let mut naechste = takt;
            let mut fertig = true;
            for z in self.ziele.iter_mut().filter(|z| !z.aufgegeben) {
                let s = stand(&z.pfad);
                if s != z.zuletzt {
                    z.zuletzt = s;
                    z.geaendert = jetzt;
                    geruehrt = jetzt;
                }
                let Some(s) = s.filter(|s| Some(*s) != z.vorher) else {
                    // Noch nichts geschrieben (oder gerade weggenommen, um ersetzt zu werden)
                    fertig = false;
                    continue;
                };
                let kennung = (s.geraet, s.nummer);
                if z.gesetzt.is_none_or(|(k, _)| k != kennung) {
                    fertig = false;
                    let ruhig = jetzt.duration_since(z.geaendert);
                    if ruhig < zeiten.ruhe {
                        naechste = naechste.min(zeiten.ruhe - ruhig);
                        continue;
                    }
                    match dazugeben(&z.pfad, &z.worte) {
                        Ok(()) => {
                            z.gesetzt = Some((kennung, jetzt));
                            if !ausgang.gesetzt.contains(&z.pfad) {
                                ausgang.gesetzt.push(z.pfad.clone());
                            }
                        }
                        Err(e) => {
                            z.aufgegeben = true;
                            let name = z.pfad.file_name().unwrap_or_default().to_string_lossy();
                            ausgang.fehler.push(tf!("„{}“: {}", name, crate::dateiop::fehlertext(&e)));
                            continue;
                        }
                    }
                }
                // Eine leere Datei ist meist ein Platzhalter; die richtige kommt an ihre Stelle
                if s.groesse == 0 {
                    fertig = false;
                    continue;
                }
                let seit = z.gesetzt.map_or(z.geaendert, |(_, t)| t.max(z.geaendert));
                let dabei = jetzt.duration_since(seit);
                if dabei < zeiten.nachlauf {
                    fertig = false;
                    naechste = naechste.min(zeiten.nachlauf - dabei);
                }
            }
            let still = jetzt.duration_since(geruehrt);
            if fertig || still >= zeiten.geduld || jetzt.duration_since(beginn) >= zeiten.hoechstens {
                return ausgang;
            }
            naechste = naechste.min(zeiten.geduld - still).max(Duration::from_millis(5));
            let _ = hoeren.recv_timeout(naechste);
            while hoeren.try_recv().is_ok() {}
        }
    }
}

/// Gibt der Datei die Schlagworte zu denen, die sie schon hat
fn dazugeben(pfad: &Path, worte: &[String]) -> std::io::Result<()> {
    let da = schlagworte::lesen(pfad);
    let mut alle = da.clone();
    alle.extend(worte.iter().filter(|w| !da.contains(w)).cloned());
    if alle == da { Ok(()) } else { schlagworte::setzen(pfad, &alle) }
}

/// Die Teildateien in diesen Ordnern mit ihrem Stand
fn teildateien(ordner: &BTreeSet<PathBuf>) -> BTreeMap<PathBuf, (u64, (i64, i64))> {
    ordner
        .iter()
        .filter_map(|o| fs::read_dir(o).ok())
        .flat_map(|e| e.flatten())
        .filter(|e| halbfertig::ist_teildatei(&e.file_name().to_string_lossy()))
        .filter_map(|e| stand(&e.path()).map(|s| (e.path(), (s.groesse, s.zeit))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    /// Alles um das Zehn- bis Tausendfache schneller
    const FLOTT: Zeiten = Zeiten {
        ruhe: Duration::from_millis(250),
        nachlauf: Duration::from_millis(700),
        geduld: Duration::from_millis(1800),
        hoechstens: Duration::from_secs(20),
    };

    fn ms(n: u64) {
        thread::sleep(Duration::from_millis(n));
    }

    fn worte(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    /// `None`, wenn das Dateisystem der Tests keine Schlagworte kennt
    fn ordner() -> Option<tempfile::TempDir> {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("probe");
        fs::write(&p, "").unwrap();
        schlagworte::setzen(&p, &worte(&["x"])).ok()?;
        fs::remove_file(&p).unwrap();
        Some(t)
    }

    #[test]
    fn nichts_zu_tun_ohne_schlagworte() {
        let t = tempfile::tempdir().unwrap();
        assert!(Nachtrag::vorbereiten(&[t.path().join("neu")], &[]).is_none());
        assert!(Nachtrag::vorbereiten(&[t.path().join("neu")], &worte(&["  ", "a,b"])).is_none());
        assert!(Nachtrag::vorbereiten(&[], &worte(&["a"])).is_none());
    }

    #[test]
    fn neue_datei_ueber_eine_zwischendatei() {
        let Some(t) = ordner() else { return };
        let ziel = t.path().join("Brief.odt");
        let n = Nachtrag::vorbereiten(&[ziel.clone()], &worte(&["Arbeit", "Wichtig"])).unwrap();
        let lauf = thread::spawn(move || n.ausfuehren(&FLOTT));
        ms(200);
        fs::write(t.path().join(".Brief.odt.x1"), "a").unwrap();
        ms(100);
        fs::rename(t.path().join(".Brief.odt.x1"), &ziel).unwrap();
        ms(500);
        assert_eq!(schlagworte::lesen(&ziel), ["Arbeit", "Wichtig"]);
        // Noch einmal gespeichert, wieder per Umbenennen darüber: auch die neue Datei bekommt sie
        fs::write(t.path().join(".Brief.odt.x2"), "ab").unwrap();
        fs::rename(t.path().join(".Brief.odt.x2"), &ziel).unwrap();
        assert!(schlagworte::lesen(&ziel).is_empty());
        let a = lauf.join().unwrap();
        assert_eq!(schlagworte::lesen(&ziel), ["Arbeit", "Wichtig"]);
        assert_eq!(a, Ausgang { gesetzt: vec![ziel], fehler: vec![] });
    }

    #[test]
    fn wartet_bis_ruhe_ist() {
        let Some(t) = ordner() else { return };
        let ziel = t.path().join("lang.bin");
        let n = Nachtrag::vorbereiten(&[ziel.clone()], &worte(&["A"])).unwrap();
        let lauf = thread::spawn(move || n.ausfuehren(&FLOTT));
        // Länger als die Geduld, aber es rührt sich immer etwas
        for i in 1..=22 {
            fs::write(&ziel, vec![b'x'; i]).unwrap();
            assert!(schlagworte::lesen(&ziel).is_empty(), "noch in Arbeit ({i})");
            ms(100);
        }
        assert_eq!(lauf.join().unwrap().gesetzt.len(), 1);
        assert_eq!(schlagworte::lesen(&ziel), ["A"]);
    }

    #[test]
    fn ersetzen_behaelt_die_alten() {
        let Some(t) = ordner() else { return };
        let ziel = t.path().join("Bild.png");
        fs::write(&ziel, "alt").unwrap();
        schlagworte::setzen(&ziel, &worte(&["Urlaub", "A"])).unwrap();
        // Auch ohne neue Wahl
        for (neue, danach) in [(&[][..], &["Urlaub", "A"][..]), (&["A", "B"][..], &["Urlaub", "A", "B"][..])] {
            let n = Nachtrag::vorbereiten(&[ziel.clone()], &worte(neue)).unwrap();
            let lauf = thread::spawn(move || n.ausfuehren(&FLOTT));
            ms(50);
            fs::write(t.path().join("z"), "neu").unwrap();
            fs::rename(t.path().join("z"), &ziel).unwrap();
            lauf.join().unwrap();
            assert_eq!(schlagworte::lesen(&ziel), danach);
        }
    }

    #[test]
    fn schreibt_das_programm_nicht_geschieht_nichts() {
        let Some(t) = ordner() else { return };
        let (da, weg) = (t.path().join("da.txt"), t.path().join("weg.txt"));
        fs::write(&da, "alt").unwrap();
        let start = Instant::now();
        let n = Nachtrag::vorbereiten(&[da.clone(), weg.clone()], &worte(&["A"])).unwrap();
        assert_eq!(n.ausfuehren(&FLOTT), Ausgang::default());
        assert!(start.elapsed() >= FLOTT.geduld && start.elapsed() < FLOTT.geduld * 3);
        assert!(schlagworte::lesen(&da).is_empty());
        assert!(!weg.exists());
    }

    #[test]
    fn download_mit_platzhalter_und_teildatei() {
        let Some(t) = ordner() else { return };
        let (ziel, teil) = (t.path().join("film.mkv"), t.path().join("film.a1b2.mkv.part"));
        let n = Nachtrag::vorbereiten(&[ziel.clone()], &worte(&["Film"])).unwrap();
        let lauf = thread::spawn(move || n.ausfuehren(&FLOTT));
        fs::write(&ziel, "").unwrap();
        // Lädt länger, als die Geduld ohne Teildatei reichte
        for i in 1..=24 {
            fs::write(&teil, vec![b'x'; i]).unwrap();
            ms(100);
        }
        fs::rename(&teil, &ziel).unwrap();
        assert!(schlagworte::lesen(&ziel).is_empty());
        lauf.join().unwrap();
        assert_eq!(schlagworte::lesen(&ziel), ["Film"]);
    }

    #[test]
    fn was_nicht_geht_steht_einmal_im_bericht() {
        use std::os::unix::fs::PermissionsExt;
        let Some(t) = ordner() else { return };
        let (fest, spaet) = (t.path().join("fest.txt"), t.path().join("spaet.txt"));
        let n = Nachtrag::vorbereiten(&[fest.clone(), spaet.clone()], &worte(&["Steuer"])).unwrap();
        fs::write(&fest, "x").unwrap();
        fs::set_permissions(&fest, fs::Permissions::from_mode(0o444)).unwrap();
        if fs::OpenOptions::new().write(true).open(&fest).is_ok() {
            return; // Als root geht alles
        }
        let ziel = spaet.clone();
        let schreiber = thread::spawn(move || {
            ms(700);
            fs::write(&ziel, "y").unwrap();
        });
        let a = n.ausfuehren(&FLOTT);
        schreiber.join().unwrap();
        assert_eq!(a.fehler.len(), 1, "{:?}", a.fehler);
        assert_eq!(a.gesetzt, [spaet]);
    }

    #[test]
    fn mehrere_dateien_und_zurueckgenommenes_bleibt_weg() {
        let Some(t) = ordner() else { return };
        let ziele: Vec<PathBuf> = ["a", "b"].iter().map(|n| t.path().join(n)).collect();
        let n = Nachtrag::vorbereiten(&ziele, &worte(&["A"])).unwrap();
        let lauf = thread::spawn(move || n.ausfuehren(&FLOTT));
        fs::write(&ziele[0], "1").unwrap();
        ms(500);
        // Nimmt man das Schlagwort gleich wieder weg, kommt es nicht zurück
        assert_eq!(schlagworte::lesen(&ziele[0]), ["A"]);
        schlagworte::setzen(&ziele[0], &[]).unwrap();
        fs::write(&ziele[1], "2").unwrap();
        lauf.join().unwrap();
        assert!(schlagworte::lesen(&ziele[0]).is_empty());
        assert_eq!(schlagworte::lesen(&ziele[1]), ["A"]);
    }
}
