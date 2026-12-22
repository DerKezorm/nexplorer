//! Frühere Fassungen aus den Schnappschüssen, die snapper auf btrfs anlegt: `<Laufwerk>/.snapshots/<Nr>/snapshot/…`,
//! daneben `info.xml` mit der Zeit (UTC). Hier wird nur gelesen; die Schnappschüsse selbst sind schreibgeschützt.
//!
//! Lesen darf sie nur, wem snapper es erlaubt (`ALLOW_USERS`, `SYNC_ACL`). Sonst gibt es hier einfach nichts.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::netz;

const ORDNER: &str = ".snapshots";

/// Eine Fassung einer Datei oder eines Ordners. Zeiten in Sekunden seit 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fassung {
    /// Der Ort im Schnappschuss (dem neuesten, der diese Fassung enthält)
    pub pfad: PathBuf,
    /// Wann der Schnappschuss entstand
    pub gesichert: i64,
    /// Datei: wann sie zuletzt geändert war
    pub geaendert: i64,
    pub groesse: u64,
    /// Ordner: Namen, die es heute darin nicht mehr gibt (ohne versteckte), sortiert
    pub fehlt: Vec<OsString>,
}

/// Der Ordner mit den Schnappschüssen und der Weg darin zu `pfad`. Gesucht wird nur auf demselben Laufwerk (und
/// demselben Untervolumen): Was tiefer eingehängt ist, steckt nicht in den Schnappschüssen darüber.
fn quelle(pfad: &Path) -> Option<(PathBuf, PathBuf)> {
    if !pfad.is_absolute() || pfad.components().any(|c| c.as_os_str() == ORDNER) || netz::ist_netz(pfad) {
        return None;
    }
    // Der Weg kann über eine Verknüpfung führen; der letzte Teil bleibt, wie er ist
    let echt = match (pfad.parent(), pfad.file_name()) {
        (Some(o), Some(n)) => fs::canonicalize(o).ok()?.join(n),
        _ => pfad.to_path_buf(),
    };
    let ordner = if fs::symlink_metadata(&echt).ok()?.is_dir() { echt.as_path() } else { echt.parent()? };
    let laufwerk = fs::metadata(ordner).ok()?.dev();
    for oben in ordner.ancestors() {
        if fs::metadata(oben).ok()?.dev() != laufwerk {
            return None;
        }
        let dort = oben.join(ORDNER);
        if fs::read_dir(&dort).is_ok_and(|mut l| l.any(|e| e.is_ok_and(|e| e.path().join("snapshot").is_dir()))) {
            return Some((dort, echt.strip_prefix(oben).ok()?.to_path_buf()));
        }
    }
    None
}

/// Ob es für diesen Ort Schnappschüsse gibt, die man lesen darf
pub fn moeglich(pfad: &Path) -> bool {
    quelle(pfad).is_some()
}

/// „2026-12-22 16:00:02“ (UTC) aus `info.xml`
fn zeit_aus_info(text: &str) -> Option<i64> {
    let datum = text.split_once("<date>")?.1.split_once("</date>")?.0.trim();
    let mut zahlen = datum.split(['-', ' ', ':']).map(|z| z.parse::<i32>().ok());
    let mut naechste = || zahlen.next().flatten();
    // SAFETY: tm ist eine einfache C-Struktur, Nullen sind gültig
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = naechste()? - 1900;
    tm.tm_mon = naechste()? - 1;
    tm.tm_mday = naechste()?;
    tm.tm_hour = naechste()?;
    tm.tm_min = naechste()?;
    tm.tm_sec = naechste()?;
    // SAFETY: timegm bekommt einen gültigen Zeiger auf einen eigenen Wert
    Some(unsafe { libc::timegm(&mut tm) } as i64)
}

/// Alle Schnappschüsse, der neueste zuerst
fn schnappschuesse(dort: &Path) -> Vec<(i64, PathBuf)> {
    let mut alle: Vec<(i64, u64, PathBuf)> = fs::read_dir(dort)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            let nummer: u64 = e.file_name().to_str()?.parse().ok()?;
            let info = e.path().join("info.xml");
            let zeit = fs::read_to_string(&info).ok().and_then(|t| zeit_aus_info(&t)).or_else(|| Some(fs::metadata(&info).ok()?.mtime()))?;
            Some((zeit, nummer, e.path().join("snapshot")))
        })
        .collect();
    alle.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    alle.into_iter().map(|(zeit, _, pfad)| (zeit, pfad)).collect()
}

fn namen(ordner: &Path) -> Option<HashSet<OsString>> {
    Some(fs::read_dir(ordner).ok()?.filter_map(|e| Some(e.ok()?.file_name())).collect())
}

/// Die früheren Fassungen, die neueste zuerst.
///
/// Datei: jede Fassung einmal, die sich von der heutigen unterscheidet (Änderungszeit oder Größe). Ordner: jeder
/// Schnappschuss, denn was tief darin anders war, sieht man dem Ordner nicht an.
pub fn lesen(pfad: &Path, abbruch: &AtomicBool) -> Vec<Fassung> {
    let Some((dort, weg)) = quelle(pfad) else { return Vec::new() };
    let Ok(heute) = fs::symlink_metadata(pfad) else { return Vec::new() };
    let stand = |m: &fs::Metadata| (m.mtime(), m.mtime_nsec(), m.len());
    let da = if heute.is_dir() { namen(pfad) } else { None };
    let mut gesehen = HashSet::from([stand(&heute)]);
    let mut aus = Vec::new();
    for (gesichert, wurzel) in schnappschuesse(&dort) {
        if abbruch.load(Ordering::Relaxed) {
            break;
        }
        let frueher = wurzel.join(&weg);
        let Ok(m) = fs::symlink_metadata(&frueher) else { continue };
        // Hieß ein Ordner früher wie heute eine Datei, ist das etwas anderes
        if m.file_type() != heute.file_type() {
            continue;
        }
        let mut fehlt = Vec::new();
        if heute.is_dir() {
            if let (Some(damals), Some(da)) = (namen(&frueher), &da) {
                fehlt = damals.difference(da).filter(|n| !n.as_encoded_bytes().starts_with(b".")).cloned().collect();
                fehlt.sort();
            }
        } else if !gesehen.insert(stand(&m)) {
            continue;
        }
        aus.push(Fassung { pfad: frueher, gesichert, geaendert: m.mtime(), groesse: m.len(), fehlt });
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn schreiben(p: &Path, text: &str, zeit: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
        fs::File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(zeit)).unwrap();
    }

    fn schuss(wurzel: &Path, nr: u32, datum: &str) -> PathBuf {
        let s = wurzel.join(ORDNER).join(nr.to_string());
        fs::create_dir_all(s.join("snapshot")).unwrap();
        fs::write(s.join("info.xml"), format!("<snapshot>\n <num>{nr}</num>\n <date>{datum}</date>\n</snapshot>")).unwrap();
        s.join("snapshot")
    }

    fn alle(p: &Path) -> Vec<Fassung> {
        lesen(p, &AtomicBool::new(false))
    }

    #[test]
    fn zeit_ist_weltzeit() {
        assert_eq!(zeit_aus_info("<date>1970-01-02 00:00:05</date>"), Some(86405));
        assert_eq!(zeit_aus_info("<date>2026-12-22 16:00:02</date>"), Some(1797955202));
        assert_eq!(zeit_aus_info("<date>gestern</date>"), None);
        assert_eq!(zeit_aus_info(""), None);
    }

    #[test]
    fn jede_fassung_einer_datei_einmal() {
        let t = tempfile::tempdir().unwrap();
        let w = fs::canonicalize(t.path()).unwrap();
        let datei = w.join("ich/Tabelle.ods");
        schreiben(&datei, "heute", 500);
        // 9 und 10: Reihenfolge nach Zeit, nicht nach Namen
        schreiben(&schuss(&w, 8, "2026-12-20 10:00:00").join("ich/Tabelle.ods"), "alt", 100);
        schreiben(&schuss(&w, 9, "2026-12-21 10:00:00").join("ich/Tabelle.ods"), "mittel", 200);
        schreiben(&schuss(&w, 10, "2026-12-21 11:00:00").join("ich/Tabelle.ods"), "mittel", 200);
        schreiben(&schuss(&w, 11, "2026-12-21 12:00:00").join("ich/Tabelle.ods"), "heute", 500);
        fs::create_dir_all(schuss(&w, 12, "2026-12-21 13:00:00").join("ich/Tabelle.ods")).unwrap();
        schuss(&w, 13, "2026-12-21 14:00:00");
        assert!(moeglich(&datei));
        let f = alle(&datei);
        assert_eq!(f.iter().map(|f| (f.geaendert, f.groesse)).collect::<Vec<_>>(), [(200, 6), (100, 3)]);
        assert_eq!(f[0].pfad, w.join(".snapshots/10/snapshot/ich/Tabelle.ods"), "der neueste, der sie enthält");
        assert_eq!(fs::read_to_string(&f[1].pfad).unwrap(), "alt");
        // Auf dem Umweg über eine Verknüpfung dasselbe
        std::os::unix::fs::symlink(w.join("ich"), w.join("umweg")).unwrap();
        assert_eq!(alle(&w.join("umweg/Tabelle.ods")), f);
        // Eine Fassung hat selbst keine Fassungen
        assert!(!moeglich(&f[0].pfad));
        assert!(!moeglich(Path::new("relativ")));
    }

    #[test]
    fn ordner_nennt_was_heute_fehlt() {
        let t = tempfile::tempdir().unwrap();
        let w = fs::canonicalize(t.path()).unwrap();
        schreiben(&w.join("ich/bleibt.txt"), "b", 1);
        for (nr, namen) in [(1, vec!["weg.txt", "bleibt.txt", ".heimlich", "Alt/x"]), (2, vec!["bleibt.txt"])] {
            let s = schuss(&w, nr, &format!("2026-12-2{nr} 10:00:00"));
            for n in namen {
                schreiben(&s.join("ich").join(n), "x", 1);
            }
        }
        let f = alle(&w.join("ich"));
        assert_eq!(f.len(), 2, "jeder Schnappschuss, auch ohne Unterschied");
        assert_eq!((f[0].fehlt.len(), &f[1].fehlt), (0, &vec![OsString::from("Alt"), OsString::from("weg.txt")]));
        // Der Ordner, in dem die Schnappschüsse liegen, geht auch
        assert_eq!(alle(&w).len(), 2);
        // Abgebrochen: nichts mehr lesen
        assert!(lesen(&w.join("ich"), &AtomicBool::new(true)).is_empty());
    }

    #[test]
    fn ohne_schnappschuesse_nichts() {
        let t = tempfile::tempdir().unwrap();
        schreiben(&t.path().join("a"), "a", 1);
        assert!(!moeglich(&t.path().join("a")));
        // Ein leerer oder fremder Ordner dieses Namens zählt nicht
        fs::create_dir_all(t.path().join(".snapshots/1/anderes")).unwrap();
        assert!(!moeglich(&t.path().join("a")));
        assert!(alle(&t.path().join("a")).is_empty());
    }
}
