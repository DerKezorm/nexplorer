//! Duplikate nach Inhalt für das Aufräumen-Fenster. Drei Stufen, damit möglichst wenig gelesen wird: erst nach Größe
//! gruppieren (kostet nichts, die Größe steht schon fest), dann die Prüfsumme der ersten 64 KiB, und nur, wer dann noch
//! gleich ist, wird ganz gelesen. Gerechnet wird mit SHA-256.
//!
//! Leere Dateien sind keine Duplikate (da ist nichts zu gewinnen), und dieselbe Datei unter mehreren Namen (harte
//! Verknüpfung, gleiches Gerät und gleicher Inode) zählt einmal: sie wegzuwerfen machte keinen Platz frei.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::t;

/// So viel liest die zweite Stufe vom Anfang jeder Datei
pub const ANFANG: u64 = 64 * 1024;

/// Eine Datei, die ein Duplikat sein könnte
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kandidat {
    pub pfad: PathBuf,
    pub bytes: u64,
    pub geraet: u64,
    pub inode: u64,
    /// Zuletzt geändert, Sekunden seit 1970
    pub geaendert: i64,
}

/// Dateien mit gleichem Inhalt, nach Pfad geordnet
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gruppe {
    pub bytes: u64,
    pub dateien: Vec<Kandidat>,
}

impl Gruppe {
    /// Was frei würde, wenn nur eine bliebe
    pub fn verschwendet(&self) -> u64 {
        self.bytes * (self.dateien.len() as u64).saturating_sub(1)
    }
}

/// Welche Datei einer Gruppe die Vorauswahl behält
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behalten {
    Neueste,
    Aelteste,
    KuerzesterPfad,
}

impl Behalten {
    pub const ALLE: [Behalten; 3] = [Behalten::Neueste, Behalten::Aelteste, Behalten::KuerzesterPfad];
}

/// Die Stelle der Datei, die nach `regel` bleibt; bei Gleichstand der kürzere Pfad, dann der alphabetisch erste
pub fn behalten(dateien: &[Kandidat], regel: Behalten) -> usize {
    let laenge = |k: &Kandidat| k.pfad.as_os_str().len();
    (0..dateien.len())
        .min_by(|&a, &b| {
            let (x, y) = (&dateien[a], &dateien[b]);
            let zuerst = match regel {
                Behalten::Neueste => y.geaendert.cmp(&x.geaendert),
                Behalten::Aelteste => x.geaendert.cmp(&y.geaendert),
                Behalten::KuerzesterPfad => laenge(x).cmp(&laenge(y)).then(x.geaendert.cmp(&y.geaendert)),
            };
            zuerst.then(laenge(x).cmp(&laenge(y))).then(x.pfad.cmp(&y.pfad))
        })
        .unwrap_or(0)
}

/// SHA-256 der ersten `hoechstens` Bytes (oder der ganzen Datei); `None`, wenn sie sich nicht lesen ließ, sich
/// unterwegs geändert hat oder abgebrochen wurde
fn pruefsumme(k: &Kandidat, hoechstens: u64, abbruch: &AtomicBool, gelesen: &mut dyn FnMut(u64)) -> Option<[u8; 32]> {
    let mut datei = File::open(&k.pfad).ok()?;
    let mut summe = Sha256::new();
    let mut puffer = vec![0u8; 256 * 1024];
    let mut rest = hoechstens.min(k.bytes);
    let mut gesamt = 0u64;
    while rest > 0 {
        if abbruch.load(Ordering::Relaxed) {
            return None;
        }
        let stueck = (puffer.len() as u64).min(rest) as usize;
        let n = datei.read(&mut puffer[..stueck]).ok()?;
        if n == 0 {
            // Kürzer geworden als gedacht: dann ist es kein Duplikat mehr, über das sich etwas sagen ließe
            return None;
        }
        summe.update(&puffer[..n]);
        rest -= n as u64;
        gesamt += n as u64;
        gelesen(n as u64);
    }
    (gesamt == hoechstens.min(k.bytes)).then(|| summe.finalize().into())
}

/// Teilt jede Gruppe nach der Prüfsumme (über `hoechstens` Bytes); was allein bleibt, fällt weg
fn aufteilen(
    gruppen: Vec<Vec<Kandidat>>,
    hoechstens: u64,
    abbruch: &AtomicBool,
    gelesen: &mut dyn FnMut(u64),
) -> Result<Vec<Vec<Kandidat>>, String> {
    let mut aus = Vec::new();
    for gruppe in gruppen {
        let mut nach_summe: HashMap<[u8; 32], Vec<Kandidat>> = HashMap::new();
        for k in gruppe {
            if abbruch.load(Ordering::Relaxed) {
                return Err(t!("Abgebrochen.").into());
            }
            if let Some(s) = pruefsumme(&k, hoechstens, abbruch, gelesen) {
                nach_summe.entry(s).or_default().push(k);
            }
        }
        aus.extend(nach_summe.into_values().filter(|g| g.len() > 1));
    }
    if abbruch.load(Ordering::Relaxed) {
        return Err(t!("Abgebrochen.").into());
    }
    Ok(aus)
}

/// Ist die Datei nicht mehr die, die verglichen wurde (weg, andere Größe oder Zeit)?
pub fn veraendert(pfad: &Path, bytes: u64, geaendert: i64) -> bool {
    use std::os::unix::fs::MetadataExt;
    !std::fs::symlink_metadata(pfad).is_ok_and(|m| m.is_file() && m.len() == bytes && m.mtime() == geaendert)
}

/// Sucht unter `kandidaten` Dateien mit gleichem Inhalt. `melden` bekommt alle Viertelsekunde (gelesen, zu lesen) in
/// Bytes; „zu lesen“ wächst, sobald feststeht, welche Dateien ganz gelesen werden müssen. Die Gruppen kommen mit dem
/// meisten verschwendeten Platz zuerst.
pub fn finden(kandidaten: Vec<Kandidat>, abbruch: &AtomicBool, mut melden: impl FnMut(u64, u64)) -> Result<Vec<Gruppe>, String> {
    // Jede Datei einmal (harte Verknüpfungen), keine leeren
    let mut kandidaten: Vec<Kandidat> = kandidaten.into_iter().filter(|k| k.bytes > 0).collect();
    kandidaten.sort_by(|a, b| a.pfad.cmp(&b.pfad));
    let mut inodes = HashSet::new();
    kandidaten.retain(|k| inodes.insert((k.geraet, k.inode)));

    // 1. Nach Größe
    let mut nach_groesse: HashMap<u64, Vec<Kandidat>> = HashMap::new();
    for k in kandidaten {
        nach_groesse.entry(k.bytes).or_default().push(k);
    }
    let gruppen: Vec<Vec<Kandidat>> = nach_groesse.into_values().filter(|g| g.len() > 1).collect();

    let mut zu_lesen: u64 = gruppen.iter().flatten().map(|k| k.bytes.min(ANFANG)).sum();
    let mut gelesen = 0u64;
    let mut zuletzt = Instant::now();
    let mut zaehlen = |n: u64, zu_lesen: u64| {
        gelesen += n;
        if zuletzt.elapsed() > Duration::from_millis(250) {
            zuletzt = Instant::now();
            melden(gelesen, zu_lesen);
        }
    };

    // 2. Nach dem Anfang
    let gruppen = aufteilen(gruppen, ANFANG, abbruch, &mut |n| zaehlen(n, zu_lesen))?;

    // 3. Ganz, aber nur, was länger ist als der Anfang (sonst ist schon alles verglichen)
    let (kurz, lang): (Vec<_>, Vec<_>) = gruppen.into_iter().partition(|g| g[0].bytes <= ANFANG);
    zu_lesen += lang.iter().flatten().map(|k| k.bytes).sum::<u64>();
    let lang = aufteilen(lang, u64::MAX, abbruch, &mut |n| zaehlen(n, zu_lesen))?;

    let mut aus: Vec<Gruppe> = kurz
        .into_iter()
        .chain(lang)
        .map(|mut dateien| {
            dateien.sort_by(|a, b| a.pfad.cmp(&b.pfad));
            Gruppe { bytes: dateien[0].bytes, dateien }
        })
        .collect();
    aus.sort_by(|a, b| b.verschwendet().cmp(&a.verschwendet()).then_with(|| a.dateien[0].pfad.cmp(&b.dateien[0].pfad)));
    Ok(aus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    fn kandidat(p: &Path) -> Kandidat {
        let m = fs::metadata(p).unwrap();
        Kandidat { pfad: p.to_path_buf(), bytes: m.len(), geraet: m.dev(), inode: m.ino(), geaendert: m.mtime() }
    }

    fn k(pfad: &str, geaendert: i64) -> Kandidat {
        Kandidat { pfad: pfad.into(), bytes: 1, geraet: 0, inode: 0, geaendert }
    }

    #[test]
    fn merkt_was_sich_seit_der_suche_geaendert_hat() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a");
        fs::write(&p, "eins").unwrap();
        let k = kandidat(&p);
        assert!(!veraendert(&p, k.bytes, k.geaendert));
        assert!(veraendert(&p, k.bytes + 1, k.geaendert) && veraendert(&p, k.bytes, k.geaendert + 1));
        // Eine Verknüpfung am selben Platz ist nicht mehr die Datei
        fs::rename(&p, t.path().join("b")).unwrap();
        assert!(veraendert(&p, k.bytes, k.geaendert));
        std::os::unix::fs::symlink("vier", &p).unwrap();
        assert!(veraendert(&p, 4, fs::symlink_metadata(&p).unwrap().mtime()));
    }

    #[test]
    fn findet_gleiche_inhalte_in_drei_stufen() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        let gross: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut anders_hinten = gross.clone();
        *anders_hinten.last_mut().unwrap() ^= 1;
        fs::write(w.join("a.bin"), &gross).unwrap();
        fs::write(w.join("b.bin"), &gross).unwrap();
        // Gleiche Größe, gleicher Anfang, anderes Ende: erst die dritte Stufe trennt sie
        fs::write(w.join("c.bin"), &anders_hinten).unwrap();
        // Klein und gleich
        fs::write(w.join("x.txt"), b"hallo").unwrap();
        fs::write(w.join("y.txt"), b"hallo").unwrap();
        // Gleich groß, anderer Inhalt
        fs::write(w.join("z.txt"), b"welt!").unwrap();
        // Leer: nie ein Duplikat
        fs::write(w.join("leer1"), b"").unwrap();
        fs::write(w.join("leer2"), b"").unwrap();
        // Harte Verknüpfung von a: dieselbe Datei, kein zusätzliches Duplikat
        fs::hard_link(w.join("a.bin"), w.join("a-link.bin")).unwrap();

        let namen = ["a.bin", "b.bin", "c.bin", "x.txt", "y.txt", "z.txt", "leer1", "leer2", "a-link.bin"];
        let kandidaten: Vec<Kandidat> = namen.iter().map(|n| kandidat(&w.join(n))).collect();
        let g = finden(kandidaten.clone(), &AtomicBool::new(false), |_, _| {}).unwrap();
        assert_eq!(g.len(), 2, "{g:?}");
        // Die große Gruppe zuerst (mehr verschwendet); a.bin und a-link.bin sind dieselbe Datei und zählen einmal
        let pfade = |i: usize| g[i].dateien.iter().map(|k| k.pfad.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(pfade(0), ["a-link.bin", "b.bin"]);
        assert_eq!(g[0].bytes, 200_000);
        assert_eq!(g[0].verschwendet(), 200_000);
        assert_eq!(pfade(1), ["x.txt", "y.txt"]);
        assert_eq!(g[1].verschwendet(), 5);

        // Abgebrochen gibt es nichts
        assert!(finden(kandidaten, &AtomicBool::new(true), |_, _| {}).is_err());
    }

    #[test]
    fn vorauswahl_behaelt_neueste_aelteste_oder_kuerzesten_pfad() {
        let d = [k("/h/Bilder/Urlaub/foto.jpg", 300), k("/h/foto.jpg", 100), k("/h/Kopie/foto (2).jpg", 200)];
        assert_eq!(behalten(&d, Behalten::Neueste), 0);
        assert_eq!(behalten(&d, Behalten::Aelteste), 1);
        assert_eq!(behalten(&d, Behalten::KuerzesterPfad), 1);
        // Gleich alt: der kürzere Pfad bleibt
        let gleich = [k("/h/lang/lang/a", 5), k("/h/a", 5)];
        assert_eq!(behalten(&gleich, Behalten::Neueste), 1);
        assert_eq!(behalten(&gleich, Behalten::Aelteste), 1);
        assert_eq!(behalten(&[], Behalten::Neueste), 0);
    }
}
