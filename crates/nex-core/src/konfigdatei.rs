//! Eigene JSON-Dateien unter `~/.config/nexplorer`: mit Grenze lesen, über eine Zwischendatei schreiben. Eine Datei, die
//! sich nicht lesen lässt, wird nie überschrieben: Vor dem nächsten Schreiben kommt sie als `….kaputt` zur Seite, und
//! was darin noch zu retten ist, bleibt da.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::tf;

/// Mehr hat keine dieser Dateien
const GRENZE: u64 = 16 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum Gelesen {
    Fehlt,
    Da(Value),
    /// Kein JSON, zu groß oder nicht lesbar
    Kaputt,
}

/// `~/.config/nexplorer/<name>`
pub fn ort(name: &str) -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("nexplorer").join(name))
}

pub fn lesen(datei: &Path) -> Gelesen {
    match crate::begrenzt::datei(datei, GRENZE) {
        Ok(daten) => serde_json::from_slice(&daten).map_or(Gelesen::Kaputt, Gelesen::Da),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Gelesen::Fehlt,
        Err(_) => Gelesen::Kaputt,
    }
}

/// Lässt sich mit der alten Datei nichts anfangen: kein JSON oder nicht die Art (Liste, Objekt), die jetzt hineinsoll?
/// Dann kommt sie als `….kaputt` zur Seite.
pub fn unlesbares_beiseite(datei: &Path, wert: &Value) -> io::Result<()> {
    let art = std::mem::discriminant::<Value>;
    match lesen(datei) {
        Gelesen::Fehlt => Ok(()),
        Gelesen::Da(alt) if art(&alt) == art(wert) => Ok(()),
        _ => beiseite(datei),
    }
}

/// Schreibt `wert` nach `datei`: erst daneben, dann an ihre Stelle, damit nie eine halbe Datei dasteht. War die alte
/// unlesbar, bleibt sie als `….kaputt` liegen; geht das nicht, wird nichts geschrieben.
pub fn sichern(datei: &Path, wert: &Value) -> io::Result<()> {
    // Liegt an der Stelle eine Verknüpfung (Einstellungen aus einem Repo), gilt ihr Ziel
    let datei = datei.canonicalize().unwrap_or_else(|_| datei.to_path_buf());
    if let Some(ordner) = datei.parent() {
        fs::create_dir_all(ordner)?;
    }
    unlesbares_beiseite(&datei, wert)?;
    let neben = neben(&datei, &format!(".{}.neu", std::process::id()));
    let _ = fs::remove_file(&neben);
    let schreiben = || {
        let mut d = fs::File::options().write(true).create_new(true).mode(0o600).open(&neben)?;
        d.write_all(serde_json::to_string_pretty(wert)?.as_bytes())?;
        d.write_all(b"\n")?;
        d.sync_all()?;
        fs::rename(&neben, &datei)
    };
    schreiben().inspect_err(|_| {
        let _ = fs::remove_file(&neben);
    })
}

/// Eine Textdatei, die auch andere Programme schreiben (mimeapps.list …); `None`: Es gibt sie nicht. Steht darin etwas,
/// das kein Text ist, ist das ein Fehler, denn wer sie dann für leer hält, wirft beim Schreiben alles weg.
pub fn text_lesen(datei: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(datei) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            Err(io::Error::other(tf!("„{}“ enthält unlesbare Zeichen und bleibt deshalb, wie es ist.", datei.display())))
        }
        Err(e) => Err(e),
    }
}

/// Schreibt sie über eine Zwischendatei; ist sie eine Verknüpfung (Einstellungen aus einem Repo), gilt ihr Ziel
pub fn text_schreiben(datei: &Path, text: &str) -> io::Result<()> {
    let datei = datei.canonicalize().unwrap_or_else(|_| datei.to_path_buf());
    if let Some(ordner) = datei.parent() {
        fs::create_dir_all(ordner)?;
    }
    let tmp = neben(&datei, &format!(".nexplorer-{}.neu", std::process::id()));
    let schreiben = || {
        fs::write(&tmp, text)?;
        if let Ok(alt) = fs::metadata(&datei) {
            fs::set_permissions(&tmp, alt.permissions())?;
        }
        fs::rename(&tmp, &datei)
    };
    schreiben().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

fn neben(datei: &Path, dazu: &str) -> PathBuf {
    let mut name = OsString::from(datei.file_name().unwrap_or_default());
    name.push(dazu);
    datei.with_file_name(name)
}

/// Legt `datei` als `….kaputt` daneben, damit nichts darin verloren geht
pub fn beiseite(datei: &Path) -> io::Result<()> {
    let frei = (1..1000)
        .map(|i| neben(datei, &if i == 1 { ".kaputt".to_string() } else { format!(".kaputt-{i}") }))
        .find(|p| p.symlink_metadata().is_err())
        .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
    fs::rename(datei, frei)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn schreiben_und_lesen() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("a/b.json");
        assert_eq!(lesen(&datei), Gelesen::Fehlt);
        sichern(&datei, &json!({ "x": 1 })).unwrap();
        sichern(&datei, &json!({ "x": 2 })).unwrap();
        assert_eq!(lesen(&datei), Gelesen::Da(json!({ "x": 2 })));
        // Nichts Halbes bleibt daneben liegen
        assert_eq!(fs::read_dir(t.path().join("a")).unwrap().count(), 1);
    }

    #[test]
    fn fremde_textdateien() {
        let t = tempfile::tempdir().unwrap();
        let (echt, datei) = (t.path().join("repo.list"), t.path().join("mimeapps.list"));
        assert_eq!(text_lesen(&datei).unwrap(), None);
        // Eine Verknüpfung bleibt eine
        fs::write(&echt, "alt").unwrap();
        std::os::unix::fs::symlink(&echt, &datei).unwrap();
        text_schreiben(&datei, "neu").unwrap();
        assert!(datei.symlink_metadata().unwrap().is_symlink());
        assert_eq!((fs::read_to_string(&echt).unwrap(), fs::read_dir(t.path()).unwrap().count()), ("neu".into(), 2));
        // Ein Byte, das kein Text ist: ein Fehler, nicht „leer“
        fs::write(&echt, b"[Default Applications]\ntext/plain=\xe4.desktop\n").unwrap();
        assert!(text_lesen(&datei).unwrap_err().to_string().contains("unlesbare Zeichen"));
    }

    #[test]
    fn kaputtes_bleibt_erhalten() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("b.json");
        for i in 0..2 {
            fs::write(&datei, format!("{{ halb {i}")).unwrap();
            assert_eq!(lesen(&datei), Gelesen::Kaputt);
            sichern(&datei, &json!([])).unwrap();
            assert_eq!(lesen(&datei), Gelesen::Da(json!([])));
        }
        assert_eq!(fs::read_to_string(t.path().join("b.json.kaputt")).unwrap(), "{ halb 0");
        assert_eq!(fs::read_to_string(t.path().join("b.json.kaputt-2")).unwrap(), "{ halb 1");
    }

    #[test]
    fn falsche_art_bleibt_erhalten() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("b.json");
        for (i, alt) in ["{\"a\": 1}", "null", ""].into_iter().enumerate() {
            fs::write(&datei, alt).unwrap();
            sichern(&datei, &json!([1])).unwrap();
            assert_eq!(lesen(&datei), Gelesen::Da(json!([1])));
            assert_eq!(fs::read_dir(t.path()).unwrap().count(), i + 2);
        }
        assert_eq!(fs::read_to_string(t.path().join("b.json.kaputt")).unwrap(), "{\"a\": 1}");
    }

    #[test]
    fn verknuepfung_bleibt_eine() {
        let t = tempfile::tempdir().unwrap();
        let (echt, link) = (t.path().join("echt.json"), t.path().join("link.json"));
        fs::write(&echt, "[]").unwrap();
        std::os::unix::fs::symlink(&echt, &link).unwrap();
        sichern(&link, &json!([1])).unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(lesen(&echt), Gelesen::Da(json!([1])));
    }
}
