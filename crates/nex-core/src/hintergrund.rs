//! „Als Hintergrundbild festlegen“ wie Plasmas eigene Aktion in Dolphin: für den Schreibtisch über
//! `plasma-apply-wallpaperimage` (alle Bildschirme), für den Sperrbildschirm `Image` und `PreviewImage` des Bild-Moduls in
//! `kscreenlockerrc`. Welches Modul der Sperrbildschirm nutzt, bleibt, wie es ist (wie bei Plasma).

use std::path::Path;
use std::process::{Command, Stdio};

use crate::adresse;
use crate::programme;
use crate::{t, tf};

/// Die Bildarten, die Plasma als Hintergrund nimmt (wie in Plasmas Aktion)
pub const ARTEN: [&str; 12] = [
    "image/avif",
    "image/gif",
    "image/heif",
    "image/jpeg",
    "image/jxl",
    "image/png",
    "image/svg+xml",
    "image/svg+xml-compressed",
    "image/bmp",
    "image/webp",
    "image/tiff",
    "image/x-portable-pixmap",
];

const SCHREIBTISCH: &str = "plasma-apply-wallpaperimage";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wo {
    Schreibtisch,
    Sperrbildschirm,
    Beides,
}

impl Wo {
    pub fn von(text: &str) -> Option<Self> {
        match text {
            "schreibtisch" => Some(Self::Schreibtisch),
            "sperrbildschirm" => Some(Self::Sperrbildschirm),
            "beides" => Some(Self::Beides),
            _ => None,
        }
    }
}

/// Geht es für diese Art hier (Plasma da)?
pub fn moeglich(art: &str) -> bool {
    ARTEN.contains(&art) && programme::ausfuehrbar(SCHREIBTISCH)
}

/// Die Befehle, der Reihe nach
pub fn befehle(bild: &Path, wo: Wo) -> Vec<Vec<String>> {
    let mut aus = Vec::new();
    if wo != Wo::Sperrbildschirm {
        aus.push(vec![SCHREIBTISCH.into(), bild.to_string_lossy().into_owned()]);
    }
    if wo != Wo::Schreibtisch {
        let url = adresse::zu_uri(bild);
        for schluessel in ["Image", "PreviewImage"] {
            let mut b: Vec<String> = vec!["kwriteconfig6".into(), "--file".into(), "kscreenlockerrc".into()];
            for g in ["Greeter", "Wallpaper", "org.kde.image", "General"] {
                b.push("--group".into());
                b.push(g.into());
            }
            b.extend(["--key".into(), schluessel.into(), url.clone()]);
            aus.push(b);
        }
    }
    aus
}

/// Setzt das Bild; der Fehler als Satz
pub fn setzen(bild: &Path, wo: Wo) -> Result<(), String> {
    if !bild.is_file() {
        return Err(t!("Das Bild gibt es nicht mehr.").into());
    }
    for b in befehle(bild, wo) {
        let aus = Command::new(&b[0])
            .args(&b[1..])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| tf!("{} ließ sich nicht starten: {e}", b[0], crate::dateiop::fehlertext(&e)))?;
        if !aus.status.success() {
            let text = String::from_utf8_lossy(&aus.stderr);
            return Err(tf!("Das Hintergrundbild ließ sich nicht setzen: {}", text.trim()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn befehle_wie_plasma() {
        let bild = Path::new("/bilder/Urlaub am Meer.jpg");
        let s = befehle(bild, Wo::Schreibtisch);
        assert_eq!(s, [vec!["plasma-apply-wallpaperimage", "/bilder/Urlaub am Meer.jpg"]]);
        let l = befehle(bild, Wo::Sperrbildschirm);
        assert_eq!(l.len(), 2);
        assert_eq!(
            l[0].join(" "),
            "kwriteconfig6 --file kscreenlockerrc --group Greeter --group Wallpaper --group org.kde.image --group General \
             --key Image file:///bilder/Urlaub%20am%20Meer.jpg"
        );
        assert_eq!(l[1][l[1].len() - 2], "PreviewImage");
        assert_eq!(befehle(bild, Wo::Beides).len(), 3);
        // Das Modul des Sperrbildschirms bleibt unberührt
        assert!(!l.concat().iter().any(|w| w == "WallpaperPlugin"));
        assert_eq!(Wo::von("beides"), Some(Wo::Beides));
        assert!(setzen(Path::new("/gibt/es/nicht.png"), Wo::Schreibtisch).is_err());
    }
}
