//! Pfade und file://-Adressen. Alles, was nach außen geht (Ziehen, Zwischenablage, D-Bus), braucht volle Pfade.

use std::path::{Component, Path, PathBuf};

use url::Url;

/// file://-Adresse eines Pfads, Sonderzeichen kodiert. Relative Pfade werden vorher voll gemacht.
pub fn zu_uri(pfad: &Path) -> String {
    Url::from_file_path(voll(pfad, None)).map(String::from).unwrap_or_default()
}

/// Pfad aus einer file://-Adresse. Andere Schemata (smb, sftp …) gibt es erst mit Stufe 3.
pub fn aus_uri(uri: &str) -> Option<PathBuf> {
    Url::parse(uri).ok().filter(|u| u.scheme() == "file")?.to_file_path().ok()
}

/// Pfad aus einer Eingabe in der Pfadleiste oder auf der Befehlszeile: file://-Adresse, `~`, absolut oder relativ zu
/// `basis` (sonst zum aktuellen Verzeichnis). Ergebnis ist voll und ohne `.` und `..`; Verknüpfungen bleiben, wie sie
/// sind, damit der Pfad dem entspricht, den man gegangen ist.
pub fn aus_eingabe(text: &str, basis: Option<&Path>) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("://") {
        return aus_uri(text);
    }
    let pfad = if text == "~" {
        dirs::home_dir()?
    } else if let Some(rest) = text.strip_prefix("~/") {
        dirs::home_dir()?.join(rest)
    } else {
        PathBuf::from(text)
    };
    Some(voll(&pfad, basis))
}

/// Macht einen Pfad absolut und entfernt `.` und `..` rein nach dem Text (ohne Verknüpfungen aufzulösen).
pub fn voll(pfad: &Path, basis: Option<&Path>) -> PathBuf {
    let absolut = if pfad.is_absolute() {
        pfad.to_path_buf()
    } else {
        let basis = basis.map(Path::to_path_buf).or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| "/".into());
        basis.join(pfad)
    };
    let mut aus = PathBuf::from("/");
    for teil in absolut.components() {
        match teil {
            Component::ParentDir => {
                aus.pop();
            }
            Component::Normal(n) => aus.push(n),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresse_hin_und_zurueck() {
        let p = Path::new("/home/test/Übersicht – Ä Ö Ü/50% #1?.txt");
        let u = zu_uri(p);
        assert_eq!(u, "file:///home/test/%C3%9Cbersicht%20%E2%80%93%20%C3%84%20%C3%96%20%C3%9C/50%25%20%231%3F.txt");
        assert_eq!(aus_uri(&u).unwrap(), p);
    }

    #[test]
    fn relative_pfade_werden_voll() {
        assert_eq!(voll(Path::new("spike/./x/../testordner"), Some(Path::new("/home/a/b"))), Path::new("/home/a/b/spike/testordner"));
        assert_eq!(voll(Path::new("/../.."), None), Path::new("/"));
        assert!(zu_uri(Path::new("relativ")).starts_with("file:///"));
    }

    #[test]
    fn eingaben() {
        let heim = dirs::home_dir().unwrap();
        assert_eq!(aus_eingabe("~", None).unwrap(), heim);
        assert_eq!(aus_eingabe(" ~/Dokumente ", None).unwrap(), heim.join("Dokumente"));
        assert_eq!(aus_eingabe("..", Some(Path::new("/usr/share"))).unwrap(), Path::new("/usr"));
        assert_eq!(aus_eingabe("file:///tmp/a%20b", None).unwrap(), Path::new("/tmp/a b"));
        assert_eq!(aus_eingabe("smb://nas/freigabe", None), None);
        assert_eq!(aus_eingabe("   ", None), None);
    }
}
