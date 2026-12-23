//! Statistik eines Ordners: wie groß, woraus (nach Art und Endung), welche Unterordner und Dateien am meisten Platz
//! brauchen und wie alt das ist. Geht wie die Größenmessung der Eigenschaften durch alles darin, ohne Verknüpfungen zu
//! folgen und ohne in Netzfreigaben oder Systembereiche hinabzusteigen; harte Verknüpfungen zählen einmal.

use std::collections::{BinaryHeap, HashMap, HashSet};
use std::cmp::Reverse;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::eigenschaften::{einhaengungen, AUF_DER_PLATTE};
use crate::suche::{falten, Art};
use crate::{t, tf};

/// So viele der größten Dateien werden genannt
pub const GROESSTE: usize = 30;

/// Die Arten der Statistik, in dieser Reihenfolge; was keine ist, zählt als „andere“
pub const ARTEN: [Art; 6] = [Art::Bilder, Art::Videos, Art::Musik, Art::Dokumente, Art::Archive, Art::Code];

/// Wie alt (zuletzt geändert): bis 7 Tage, 30 Tage, 1 Jahr, 5 Jahre, älter
pub const ALTER_TAGE: [u64; 4] = [7, 30, 365, 5 * 365];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posten {
    pub bytes: u64,
    pub dateien: usize,
}

impl Posten {
    pub fn dazu(&mut self, bytes: u64) {
        self.bytes += bytes;
        self.dateien += 1;
    }
}

/// Die Stelle der Art eines (gefalteten) Dateinamens in `ARTEN`; `ARTEN.len()` für „andere“
pub fn art_von(klein: &str) -> usize {
    ARTEN.iter().position(|a| a.passt(klein, false)).unwrap_or(ARTEN.len())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Statistik {
    pub bytes: u64,
    pub dateien: usize,
    pub ordner: usize,
    pub unlesbar: usize,
    /// Netzfreigaben und Systembereiche darunter, die nicht mitgezählt wurden
    pub uebersprungen: usize,
    /// Je Art aus `ARTEN`, dann „andere“
    pub arten: Vec<Posten>,
    /// Was direkt im Ordner liegt (Name, Ordner?, Posten), das Größte zuerst
    pub inhalt: Vec<(String, bool, Posten)>,
    /// Die größten Dateien (Pfad, Bytes), die größte zuerst
    pub groesste: Vec<(PathBuf, u64)>,
    /// Je Stufe aus `ALTER_TAGE`, dann älter
    pub alter: Vec<Posten>,
    /// Endungen (klein, ohne Punkt; leer für keine), die größten zuerst, höchstens 12
    pub endungen: Vec<(String, Posten)>,
}

/// Geht durch `ordner`; `melden` bekommt alle Viertelsekunde (Bytes, Dateien) bis dahin
pub fn erheben(ordner: &Path, abbruch: &AtomicBool, mut melden: impl FnMut(u64, usize)) -> Result<Statistik, String> {
    let orte = einhaengungen(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
    erheben_mit(ordner, abbruch, &orte, SystemTime::now(), &mut melden)
}

fn erheben_mit(
    ordner: &Path,
    abbruch: &AtomicBool,
    orte: &HashMap<PathBuf, String>,
    jetzt: SystemTime,
    melden: &mut dyn FnMut(u64, usize),
) -> Result<Statistik, String> {
    let oben = fs::metadata(ordner).map_err(|e| tf!("„{}“ ließ sich nicht lesen: {e}", ordner.display(), crate::dateiop::fehlertext(&e)))?;
    if !oben.is_dir() {
        return Err(tf!("„{}“ ist kein Ordner.", ordner.display()));
    }
    let mut s = Statistik {
        arten: vec![Posten::default(); ARTEN.len() + 1],
        alter: vec![Posten::default(); ALTER_TAGE.len() + 1],
        ..Default::default()
    };
    let mut inhalt: HashMap<String, (bool, Posten)> = HashMap::new();
    let mut endungen: HashMap<String, Posten> = HashMap::new();
    let mut groesste: BinaryHeap<Reverse<(u64, PathBuf)>> = BinaryHeap::new();
    let mut gesehen = HashSet::new();
    let mut zuletzt = Instant::now();
    // Pfad, Name des obersten Eintrags darüber (leer für den Ordner selbst), Gerät des Ordners darüber
    let mut stapel: Vec<(PathBuf, String, u64)> = vec![(ordner.to_path_buf(), String::new(), oben.dev())];
    while let Some((pfad, oberster, geraet)) = stapel.pop() {
        if abbruch.load(Ordering::Relaxed) {
            return Err(t!("Abgebrochen.").into());
        }
        let Ok(m) = fs::symlink_metadata(&pfad) else {
            s.unlesbar += 1;
            continue;
        };
        let selbst = oberster.is_empty();
        if m.is_dir() {
            if !selbst && m.dev() != geraet {
                if let Some(art) = orte.get(&pfad) {
                    if !AUF_DER_PLATTE.contains(&art.as_str()) {
                        s.uebersprungen += 1;
                        continue;
                    }
                }
            }
            if !selbst {
                s.ordner += 1;
                inhalt.entry(oberster.clone()).or_insert((true, Posten::default()));
            }
            match fs::read_dir(&pfad) {
                Ok(liste) => {
                    for e in liste.flatten() {
                        let o = if selbst { e.file_name().to_string_lossy().into_owned() } else { oberster.clone() };
                        stapel.push((e.path(), o, m.dev()));
                    }
                }
                Err(_) => s.unlesbar += 1,
            }
            continue;
        }
        // Eine Datei (oder Verknüpfung, die selbst kaum Platz braucht)
        let bytes = if m.nlink() < 2 || gesehen.insert((m.dev(), m.ino())) { m.len() } else { 0 };
        s.bytes += bytes;
        s.dateien += 1;
        inhalt.entry(oberster).or_insert((false, Posten::default())).1.dazu(bytes);
        let name = falten(&pfad.file_name().unwrap_or_default().to_string_lossy());
        s.arten[art_von(&name)].dazu(bytes);
        let endung = name.rsplit_once('.').filter(|(stamm, e)| !stamm.is_empty() && e.len() <= 10).map_or("", |(_, e)| e);
        endungen.entry(endung.to_string()).or_default().dazu(bytes);
        let tage = m.modified().ok().and_then(|z| jetzt.duration_since(z).ok()).unwrap_or(Duration::ZERO).as_secs() / 86_400;
        let stufe = ALTER_TAGE.iter().position(|&t| tage < t).unwrap_or(ALTER_TAGE.len());
        s.alter[stufe].dazu(bytes);
        if m.is_file() {
            groesste.push(Reverse((bytes, pfad)));
            if groesste.len() > GROESSTE {
                groesste.pop();
            }
        }
        if zuletzt.elapsed() > Duration::from_millis(250) {
            zuletzt = Instant::now();
            melden(s.bytes, s.dateien);
        }
    }
    let mut inhalt: Vec<(String, bool, Posten)> = inhalt.into_iter().map(|(n, (o, p))| (n, o, p)).collect();
    inhalt.sort_by(|a, b| b.2.bytes.cmp(&a.2.bytes).then_with(|| a.0.cmp(&b.0)));
    s.inhalt = inhalt;
    let mut g: Vec<(PathBuf, u64)> = groesste.into_iter().map(|Reverse((b, p))| (p, b)).collect();
    g.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    s.groesste = g;
    let mut e: Vec<(String, Posten)> = endungen.into_iter().collect();
    e.sort_by(|a, b| b.1.bytes.cmp(&a.1.bytes).then_with(|| a.0.cmp(&b.0)));
    e.truncate(12);
    s.endungen = e;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn zaehlt_nach_art_inhalt_alter_und_groesse() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::create_dir_all(w.join("Fotos/Urlaub")).unwrap();
        fs::create_dir_all(w.join("Leer")).unwrap();
        fs::write(w.join("Fotos/Urlaub/a.jpg"), vec![0u8; 3000]).unwrap();
        fs::write(w.join("Fotos/b.PNG"), vec![0u8; 1000]).unwrap();
        fs::write(w.join("brief.pdf"), vec![0u8; 500]).unwrap();
        fs::write(w.join("notiz"), vec![0u8; 10]).unwrap();
        // Harte Verknüpfung zählt nicht doppelt, eine weiche nichts
        fs::hard_link(w.join("brief.pdf"), w.join("brief-kopie.pdf")).unwrap();
        std::os::unix::fs::symlink(w.join("Fotos"), w.join("verweis")).unwrap();
        // Alt: vor drei Jahren
        File::options().write(true).open(w.join("notiz")).unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3 * 365 * 86_400)).unwrap();
        let s = erheben_mit(w, &AtomicBool::new(false), &HashMap::new(), SystemTime::now(), &mut |_, _| {}).unwrap();
        assert_eq!(s.bytes, 4510 + std::fs::symlink_metadata(w.join("verweis")).unwrap().len());
        assert_eq!((s.dateien, s.ordner), (6, 3));
        assert_eq!(s.arten[0], Posten { bytes: 4000, dateien: 2 }, "Bilder");
        assert_eq!(s.arten[3], Posten { bytes: 500, dateien: 2 }, "Dokumente: das PDF einmal gezählt");
        // Inhalt: Fotos vor brief.pdf vor notiz, der leere Ordner steht mit 0 da
        assert_eq!(s.inhalt[0], ("Fotos".into(), true, Posten { bytes: 4000, dateien: 2 }));
        assert_eq!(s.inhalt[1].2.bytes, 500, "eine der beiden PDF-Verknüpfungen");
        assert!(s.inhalt.iter().any(|(n, o, p)| n == "Leer" && *o && p.dateien == 0));
        assert_eq!(s.groesste[0], (w.join("Fotos/Urlaub/a.jpg"), 3000));
        assert_eq!(s.alter[3], Posten { bytes: 10, dateien: 1 }, "bis fünf Jahre");
        assert_eq!(s.endungen[0].0, "jpg");
        assert!(s.endungen.iter().any(|(e, p)| e.is_empty() && p.dateien == 2), "ohne Endung: notiz und verweis");
        // Eine Datei ist kein Ordner; abgebrochen gibt es nichts
        assert!(erheben(&w.join("notiz"), &AtomicBool::new(false), |_, _| {}).is_err());
        assert!(erheben(w, &AtomicBool::new(true), |_, _| {}).is_err());
    }
}
