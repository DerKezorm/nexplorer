//! Die Orte in der Seitenleiste und die Symbole der besonderen Ordner. Kommt aus den XDG-Benutzerordnern, also
//! passend zu Sprache und Einrichtung des jeweiligen Systems; nichts davon ist fest eingetragen.

use std::path::{Path, PathBuf};

use crate::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ort {
    pub name: String,
    pub pfad: PathBuf,
    /// Name des Symbols im Symbol-Thema
    pub symbol: &'static str,
}

fn besondere() -> Vec<(Option<PathBuf>, &'static str)> {
    vec![
        (dirs::home_dir(), "user-home"),
        (dirs::desktop_dir(), "folder-desktop"),
        (dirs::document_dir(), "folder-documents"),
        (dirs::download_dir(), "folder-download"),
        (dirs::picture_dir(), "folder-pictures"),
        (dirs::audio_dir(), "folder-music"),
        (dirs::video_dir(), "folder-videos"),
    ]
}

/// Die Standardorte, die es auf diesem System gibt, in fester Reihenfolge, dazu Root (/).
pub fn standard() -> Vec<Ort> {
    let heim = dirs::home_dir();
    let mut orte: Vec<Ort> = Vec::new();
    for (pfad, symbol) in besondere() {
        let Some(pfad) = pfad.filter(|p| p.is_dir()) else { continue };
        // Ohne eingerichtete Benutzerordner zeigen manche auf das Heimverzeichnis selbst
        if symbol != "user-home" && Some(&pfad) == heim.as_ref() {
            continue;
        }
        if orte.iter().any(|o| o.pfad == pfad) {
            continue;
        }
        let name = if symbol == "user-home" {
            t!("Persönlicher Ordner").to_string()
        } else {
            pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        };
        orte.push(Ort { name, pfad, symbol });
    }
    orte.push(Ort { name: t!("Root").into(), pfad: "/".into(), symbol: "folder-root" });
    // Kein echter Ordner: das Modell versteht die Adresse wie Dolphin
    orte.push(Ort { name: t!("Papierkorb").into(), pfad: "trash:/".into(), symbol: "user-trash" });
    orte
}

/// Eigenes Symbol für einen besonderen Ordner (Dokumente, Downloads …), sonst `None`.
pub fn ordner_symbol(pfad: &Path) -> Option<&'static str> {
    besondere().into_iter().find(|(p, _)| p.as_deref() == Some(pfad)).map(|(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heim_zuerst_dann_wurzel_und_papierkorb() {
        let orte = standard();
        assert_eq!(orte.first().unwrap().pfad, dirs::home_dir().unwrap());
        let n = orte.len();
        assert_eq!(orte[n - 2].pfad, Path::new("/"));
        assert_eq!(orte[n - 1].pfad, Path::new("trash:/"));
        let mut pfade: Vec<_> = orte.iter().map(|o| &o.pfad).collect();
        pfade.dedup();
        assert_eq!(pfade.len(), orte.len());
    }

    #[test]
    fn symbole_besonderer_ordner() {
        assert_eq!(ordner_symbol(&dirs::home_dir().unwrap()), Some("user-home"));
        assert_eq!(ordner_symbol(Path::new("/usr/share")), None);
    }
}
