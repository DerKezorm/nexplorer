//! Woran man erkennt, dass eine Datei noch nicht fertig ist: Browser und Downloadprogramme schreiben erst unter einem
//! anderen Namen (`.part`, `.crdownload` …) oder legen eine leere Datei als Platzhalter an und eine Teildatei daneben,
//! und manches Programm schreibt noch, während man schon nachsieht.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Endungen von Teildateien (klein): Firefox, Chrome, Safari, Edge, Opera, aria2, Torrent-Programme, KDE, WinSCP
const TEILE: [&str; 13] = [
    "part", "crdownload", "download", "partial", "opdownload", "aria2", "!ut", "!qb", "bc!", "filepart", "tmp", "temp", "unfinished",
];

/// Ist das der Name einer Teildatei?
pub fn ist_teildatei(name: &str) -> bool {
    // Sperrdateien von LibreOffice und Word gehören zu einem offenen Dokument
    if name.starts_with(".~lock.") || name.starts_with("~$") {
        return true;
    }
    name.rsplit_once('.').is_some_and(|(_, e)| TEILE.contains(&e.to_lowercase().as_str()))
}

/// Gehört zu `name` noch eine Teildatei im selben Ordner (`film.mkv` neben `film.mkv.part`)? `geschwister` sind die Namen
/// aller Einträge dort.
pub fn hat_teildatei(name: &str, geschwister: &HashSet<String>) -> bool {
    TEILE.iter().any(|t| geschwister.contains(&format!("{name}.{t}")))
        || geschwister.contains(&format!(".~lock.{name}#"))
        // Firefox: „Rechnung.pdf“ (leer) neben „Rechnung.xK3a_9Zq.pdf.part“
        || name.rsplit_once('.').is_some_and(|(stamm, endung)| {
            let (vorn, hinten) = (format!("{stamm}."), format!(".{endung}.part"));
            geschwister.iter().any(|g| {
                g.len() > vorn.len() + hinten.len() && g.starts_with(&vorn) && g.ends_with(&hinten)
            })
        })
}

/// Welche dieser Dateien gerade ein Programm (des angemeldeten Benutzers) zum Schreiben offen hat. Geht `/proc` durch,
/// also nur für wenige Dateien auf einmal und nie im Thread der Oberfläche.
pub fn offen_zum_schreiben(pfade: &HashSet<PathBuf>) -> HashSet<PathBuf> {
    let mut offen = HashSet::new();
    if pfade.is_empty() {
        return offen;
    }
    for prozess in fs::read_dir("/proc").into_iter().flatten().flatten() {
        if !prozess.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        for fd in fs::read_dir(prozess.path().join("fd")).into_iter().flatten().flatten() {
            let Ok(ziel) = fs::read_link(fd.path()) else { continue };
            if pfade.contains(&ziel) && !offen.contains(&ziel) && schreibt(&prozess.path().join("fdinfo").join(fd.file_name())) {
                offen.insert(ziel);
            }
        }
    }
    offen
}

/// `flags:` in fdinfo ist oktal; die unteren zwei Bits sagen, ob gelesen (0), geschrieben (1) oder beides (2) wird
fn schreibt(fdinfo: &Path) -> bool {
    let Ok(text) = fs::read_to_string(fdinfo) else { return false };
    text.lines()
        .find_map(|z| z.strip_prefix("flags:"))
        .and_then(|f| i64::from_str_radix(f.trim(), 8).ok())
        .is_some_and(|f| f & 3 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teildateien_am_namen() {
        for ja in ["a.part", "Film.mkv.CRDOWNLOAD", "x.download", "y.iso.aria2", "z.!qB", ".~lock.Brief.odt#", "~$Brief.docx"] {
            assert!(ist_teildatei(ja), "{ja}");
        }
        for nein in ["part", "a.pdf", "Download", "a.part.pdf", "partitur.pdf"] {
            assert!(!ist_teildatei(nein), "{nein}");
        }
    }

    #[test]
    fn begleiter_daneben() {
        let g = |l: &[&str]| -> HashSet<String> { l.iter().map(|s| s.to_string()).collect() };
        assert!(hat_teildatei("film.mkv", &g(&["film.mkv", "film.mkv.part"])));
        assert!(hat_teildatei("Rechnung.pdf", &g(&["Rechnung.xK3a_9Zq.pdf.part"])));
        assert!(hat_teildatei("Brief.odt", &g(&[".~lock.Brief.odt#"])));
        assert!(!hat_teildatei("film.mkv", &g(&["film.mkv", "anderer.mkv.part", "film.mkv.txt"])));
        assert!(!hat_teildatei("Rechnung.pdf", &g(&["Rechnungen.a.pdf.part", "Rechnung.pdf"])));
    }

    #[test]
    fn wer_schreibt() {
        let t = tempfile::tempdir().unwrap();
        let ort = t.path().canonicalize().unwrap();
        let (a, b, c) = (ort.join("a"), ort.join("b"), ort.join("c"));
        let alle: HashSet<PathBuf> = [a.clone(), b.clone(), c.clone()].into();
        let schreiber = fs::File::create(&a).unwrap();
        fs::write(&b, "x").unwrap();
        let leser = fs::File::open(&b).unwrap();
        fs::write(&c, "x").unwrap();
        assert_eq!(offen_zum_schreiben(&alle), [a.clone()].into());
        drop(schreiber);
        assert!(!offen_zum_schreiben(&alle).contains(&a));
        drop(leser);
    }
}
