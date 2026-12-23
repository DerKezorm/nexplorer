//! Ein eigenes Symbol je Ordner, wie bei Dolphin: Es steht in der versteckten Datei `.directory` im Ordner unter
//! `[Desktop Entry]` als `Icon=`, entweder ein Name aus dem Symbolthema (`folder-red`) oder der Pfad zu einem Bild.
//! Was sonst in der Datei steht (Ansicht von Dolphin, Sortierung …), bleibt unberührt; wird sie leer, verschwindet sie.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::begrenzt;
use crate::dateiop::{self, Bericht};
use crate::tf;

const DATEI: &str = ".directory";
const GRUPPE: &str = "[Desktop Entry]";
/// Größer ist keine echte `.directory`. Sie wird für jeden gezeigten Ordner gelesen, auch für fremde.
const GRENZE: u64 = 64 * 1024;
/// Größer wird kein Bild als Ordnersymbol gezeigt
const BILD_GRENZE: u64 = 20 * 1024 * 1024;

/// Das eigene Symbol eines Ordners, falls er eines hat, so wie es in der Datei steht
pub fn lesen(ordner: &Path) -> Option<String> {
    let text = String::from_utf8(begrenzt::datei(&ordner.join(DATEI), GRENZE).ok()?).ok()?;
    let mut in_gruppe = false;
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.starts_with('[') {
            in_gruppe = zeile == GRUPPE;
        } else if let Some(wert) = zeile.strip_prefix("Icon=").filter(|_| in_gruppe) {
            let wert = wert.trim();
            return (!wert.is_empty()).then(|| wert.to_string());
        }
    }
    None
}

/// Das eigene Symbol zum Zeigen: ein Name aus dem Symbolthema oder ein Bild auf diesem Rechner. Adressen (`http://…`)
/// und alles, was kein gewöhnliches Bild sein kann, zählen nicht: die Datei hat vielleicht jemand anders geschrieben.
pub fn zum_zeigen(ordner: &Path) -> Option<String> {
    lesen(ordner).filter(|s| zeigbar(s))
}

fn zeigbar(symbol: &str) -> bool {
    if !symbol.starts_with('/') {
        return !symbol.contains(['/', ':', '\\']);
    }
    let bild = Path::new(symbol);
    // Gepackte und manche andere SVGs können beliebig lange brauchen; im Netz könnte jeder Zugriff hängen
    !symbol.to_lowercase().ends_with(".svgz")
        && !crate::netz::ist_netz(bild)
        && fs::metadata(bild).is_ok_and(|m| m.is_file() && m.len() <= BILD_GRENZE)
        && !crate::svg::verdaechtig(bild)
}

/// Setzt das Symbol (`None`: wieder das übliche) und lässt den Rest der Datei stehen.
pub fn setzen(ordner: &Path, symbol: Option<&str>) -> io::Result<()> {
    let datei = ordner.join(DATEI);
    let alt = match fs::symlink_metadata(&datei) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
        // Durch eine Verknüpfung hindurch schriebe man in eine fremde Datei
        Ok(m) if !m.is_file() => {
            return Err(io::Error::new(io::ErrorKind::InvalidData, tf!("{DATEI} ist keine gewöhnliche Datei", DATEI)));
        }
        Ok(_) => String::from_utf8(begrenzt::datei(&datei, GRENZE)?)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, tf!("{DATEI} ist kein Text", DATEI)))?,
    };
    let neu = einsetzen(&alt, symbol);
    if neu.trim().is_empty() {
        return match fs::remove_file(&datei) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::write(&datei, neu)
}

/// Der neue Inhalt der Datei: `Icon=` in `[Desktop Entry]` ersetzt, angefügt oder entfernt; leere Gruppen fallen weg.
fn einsetzen(alt: &str, symbol: Option<&str>) -> String {
    // In Gruppen zerlegen: (Kopfzeile oder leer für Zeilen davor, Zeilen)
    let mut gruppen: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for zeile in alt.lines() {
        if zeile.trim().starts_with('[') {
            gruppen.push((zeile.trim().to_string(), Vec::new()));
        } else if let Some(g) = gruppen.last_mut() {
            g.1.push(zeile.to_string());
        }
    }
    let stelle = match gruppen.iter().position(|(kopf, _)| kopf == GRUPPE) {
        Some(i) => i,
        None => {
            gruppen.push((GRUPPE.to_string(), Vec::new()));
            gruppen.len() - 1
        }
    };
    let zeilen = &mut gruppen[stelle].1;
    zeilen.retain(|z| !z.trim().starts_with("Icon="));
    if let Some(s) = symbol {
        // Gleich nach dem Kopf, wie Dolphin es schreibt
        zeilen.insert(0, format!("Icon={s}"));
    }
    let mut aus = String::new();
    for (kopf, zeilen) in gruppen {
        let inhalt: Vec<&String> = zeilen.iter().filter(|z| !z.trim().is_empty()).collect();
        if inhalt.is_empty() {
            continue;
        }
        if !aus.is_empty() {
            aus.push('\n');
        }
        if !kopf.is_empty() {
            aus.push_str(&kopf);
            aus.push('\n');
        }
        for z in inhalt {
            aus.push_str(z);
            aus.push('\n');
        }
    }
    aus
}

/// Was sich an einem Ordner geändert hat: Pfad, vorher, nachher
pub type Aenderung = (PathBuf, Option<String>, Option<String>);

/// Gibt mehreren Ordnern dasselbe Symbol; gibt den Bericht und, was sich wirklich geändert hat (für Rückgängig)
pub fn setzen_alle(ordner: &[PathBuf], symbol: Option<&str>) -> (Bericht, Vec<Aenderung>) {
    let aenderungen: Vec<Aenderung> =
        ordner.iter().map(|o| (o.clone(), lesen(o), symbol.map(str::to_string))).collect();
    let (bericht, gegen) = anwenden(&aenderungen);
    (bericht, gegen.into_iter().map(|(o, nachher, vorher)| (o, vorher, nachher)).collect())
}

/// Setzt je Ordner den Stand `nachher`; gibt die Gegenrichtung für das, was geklappt hat
pub fn anwenden(aenderungen: &[Aenderung]) -> (Bericht, Vec<Aenderung>) {
    let mut bericht = Bericht::default();
    let mut gegen = Vec::new();
    for (ordner, vorher, nachher) in aenderungen {
        if vorher == nachher {
            bericht.erledigt += 1;
            continue;
        }
        match setzen(ordner, nachher.as_deref()) {
            Ok(()) => {
                bericht.erledigt += 1;
                gegen.push((ordner.clone(), nachher.clone(), vorher.clone()));
            }
            Err(e) => {
                let name = ordner.file_name().unwrap_or(ordner.as_os_str()).to_string_lossy();
                bericht.fehler.push(tf!("„{}“: {}", name, dateiop::fehlertext(&e)));
            }
        }
    }
    (bericht, gegen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn einsetzen_laesst_den_rest_stehen() {
        let dolphin = "[Dolphin]\nViewMode=1\nTimestamp=2024,1,1\n\n[Settings]\nHiddenFilesShown=true\n";
        let mit = einsetzen(dolphin, Some("folder-red"));
        assert_eq!(mit, "[Dolphin]\nViewMode=1\nTimestamp=2024,1,1\n\n[Settings]\nHiddenFilesShown=true\n\n[Desktop Entry]\nIcon=folder-red\n");
        // Ersetzen statt doppelt
        let anders = einsetzen(&mit, Some("folder-blue"));
        assert_eq!(anders.matches("Icon=").count(), 1);
        assert!(anders.contains("Icon=folder-blue"));
        // Entfernen räumt die leere Gruppe weg, der Rest bleibt
        assert_eq!(einsetzen(&anders, None), "[Dolphin]\nViewMode=1\nTimestamp=2024,1,1\n\n[Settings]\nHiddenFilesShown=true\n");
        // Andere Schlüssel in derselben Gruppe bleiben
        let eigen = einsetzen("[Desktop Entry]\nComment=Hallo\nIcon=folder-red\n", Some("folder-green"));
        assert_eq!(eigen, "[Desktop Entry]\nIcon=folder-green\nComment=Hallo\n");
    }

    #[test]
    fn setzen_lesen_und_aufraeumen() {
        let t = tempfile::tempdir().unwrap();
        let o = t.path();
        assert_eq!(lesen(o), None);
        setzen(o, Some("folder-red")).unwrap();
        assert_eq!(lesen(o).as_deref(), Some("folder-red"));
        setzen(o, None).unwrap();
        assert_eq!(lesen(o), None);
        assert!(!o.join(DATEI).exists(), "leere .directory bleibt nicht liegen");
        // Mit fremdem Inhalt bleibt die Datei
        fs::write(o.join(DATEI), "[Dolphin]\nViewMode=1\n").unwrap();
        setzen(o, Some("/home/x/bild.png")).unwrap();
        assert_eq!(lesen(o).as_deref(), Some("/home/x/bild.png"));
        setzen(o, None).unwrap();
        assert_eq!(fs::read_to_string(o.join(DATEI)).unwrap(), "[Dolphin]\nViewMode=1\n");
    }

    #[test]
    fn rueckgaengig_ueber_die_gegenrichtung() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        setzen(&a, Some("folder-green")).unwrap();
        let (bericht, hin) = setzen_alle(&[a.clone(), b.clone()], Some("folder-red"));
        assert_eq!(bericht.erledigt, 2);
        assert_eq!((lesen(&a).as_deref(), lesen(&b).as_deref()), (Some("folder-red"), Some("folder-red")));
        assert_eq!(hin[1], (b.clone(), None, Some("folder-red".to_string())));
        let zurueck: Vec<Aenderung> = hin.into_iter().map(|(o, v, n)| (o, n, v)).collect();
        anwenden(&zurueck);
        assert_eq!((lesen(&a).as_deref(), lesen(&b)), (Some("folder-green"), None));
    }

    #[test]
    fn nur_gewoehnliche_kleine_dateien() {
        let t = tempfile::tempdir().unwrap();
        let ordner = |n: &str| {
            let o = t.path().join(n);
            fs::create_dir(&o).unwrap();
            o
        };
        let (null, pipe, gross, link) = (ordner("null"), ordner("pipe"), ordner("gross"), ordner("link"));
        std::os::unix::fs::symlink("/dev/zero", null.join(DATEI)).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(pipe.join(DATEI)).status().unwrap().success());
        fs::write(gross.join(DATEI), format!("[Desktop Entry]\nIcon=folder-red\n{}", "#\n".repeat(40_000))).unwrap();
        let (sagen, hoeren) = std::sync::mpsc::channel();
        let alle = [pipe.clone(), null.clone(), gross.clone()];
        std::thread::spawn(move || sagen.send(alle.iter().map(|o| lesen(o)).collect::<Vec<_>>()));
        let gelesen = hoeren.recv_timeout(std::time::Duration::from_secs(5)).expect("das Lesen hängt");
        assert_eq!(gelesen, [None, None, None]);
        // Durch eine Verknüpfung wird gelesen, aber nie geschrieben
        fs::write(t.path().join("fremd"), "[Desktop Entry]\nIcon=folder-red\n").unwrap();
        std::os::unix::fs::symlink("../fremd", link.join(DATEI)).unwrap();
        assert_eq!(lesen(&link).as_deref(), Some("folder-red"));
        for o in [&null, &pipe, &gross, &link] {
            assert!(setzen(o, Some("folder-blue")).is_err(), "{o:?}");
        }
        assert_eq!(fs::read_to_string(t.path().join("fremd")).unwrap(), "[Desktop Entry]\nIcon=folder-red\n");
    }

    #[test]
    fn gezeigt_werden_nur_namen_und_eigene_bilder() {
        let t = tempfile::tempdir().unwrap();
        let o = t.path();
        let bild = o.join("bild.png");
        fs::write(&bild, "x").unwrap();
        std::os::unix::fs::symlink("/dev/zero", o.join("endlos.svg")).unwrap();
        let zeigt = |s: &str| {
            fs::write(o.join(DATEI), format!("[Desktop Entry]\nIcon={s}\n")).unwrap();
            zum_zeigen(o)
        };
        let pfad = |n: &str| o.join(n).to_string_lossy().into_owned();
        assert_eq!(zeigt("folder-red").as_deref(), Some("folder-red"));
        assert_eq!(zeigt("user-desktop").as_deref(), Some("user-desktop"));
        assert_eq!(zeigt(&pfad("bild.png")), Some(pfad("bild.png")));
        for s in ["http://127.0.0.1/x.png", "HTTPS://x/y", "//server/x.png", "file:///etc/x.png", "image://symbol/x", "data:x", "../x.png"] {
            assert_eq!(zeigt(s), None, "{s}");
        }
        for n in ["fehlt.png", "endlos.svg", ""] {
            assert_eq!(zeigt(&pfad(n)), None, "{n}");
        }
        fs::write(o.join("b.svgz"), "x").unwrap();
        assert_eq!(zeigt(&pfad("b.svgz")), None);
    }
}
