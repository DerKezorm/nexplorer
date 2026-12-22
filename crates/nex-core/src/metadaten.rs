//! Bewertung und Kommentar eines Eintrags, wie Dolphin sie speichert: als erweiterte Attribute am Eintrag
//! (`user.baloo.rating` mit 0 bis 10, also halben Sternen; `user.xdg.comment`). So sieht Dolphin, was nexplorer
//! vergibt, und umgekehrt; sie wandern mit der Datei, solange das Laufwerk Attribute kennt.

use std::io;
use std::path::Path;

use crate::schlagworte::{attribut, attribut_setzen};
use crate::t;

pub const BEWERTUNG: &str = "user.baloo.rating";
pub const KOMMENTAR: &str = "user.xdg.comment";

/// Bewertung 0 bis 10 (0: keine)
pub fn bewertung(pfad: &Path) -> u8 {
    attribut(pfad, BEWERTUNG, true)
        .and_then(|w| String::from_utf8_lossy(&w).trim().parse::<u8>().ok())
        .map_or(0, |b| b.min(10))
}

pub fn bewertung_setzen(pfad: &Path, wert: u8) -> io::Result<()> {
    let w = wert.min(10).to_string();
    let geht_nicht = t!("Dieses Laufwerk kann keine Bewertungen speichern");
    attribut_setzen(pfad, BEWERTUNG, (wert > 0).then_some(w.as_bytes()), geht_nicht)
}

pub fn kommentar(pfad: &Path) -> String {
    attribut(pfad, KOMMENTAR, true).map(|w| String::from_utf8_lossy(&w).into_owned()).unwrap_or_default()
}

pub fn kommentar_setzen(pfad: &Path, text: &str) -> io::Result<()> {
    let t = text.trim();
    let geht_nicht = t!("Dieses Laufwerk kann keine Kommentare speichern");
    attribut_setzen(pfad, KOMMENTAR, (!t.is_empty()).then_some(t.as_bytes()), geht_nicht)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bewertung_und_kommentar_wie_dolphin() {
        // /tmp ist oft tmpfs, das user.-Attribute erst seit Linux 6.6 kennt: im Zielordner des Baus prüfen
        let t = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let d = t.path().join("bild.jpg");
        std::fs::write(&d, b"x").unwrap();
        assert_eq!((bewertung(&d), kommentar(&d).as_str()), (0, ""));
        bewertung_setzen(&d, 7).unwrap();
        kommentar_setzen(&d, "  Urlaub am Meer ").unwrap();
        assert_eq!((bewertung(&d), kommentar(&d).as_str()), (7, "Urlaub am Meer"));
        // Roh so, wie Dolphin es liest
        assert_eq!(attribut(&d, BEWERTUNG, true).unwrap(), b"7");
        // 0 und leer entfernen die Attribute ganz
        bewertung_setzen(&d, 0).unwrap();
        kommentar_setzen(&d, " ").unwrap();
        assert!(attribut(&d, BEWERTUNG, true).is_none() && attribut(&d, KOMMENTAR, true).is_none());
        bewertung_setzen(&d, 0).unwrap();
        // Mehr als 10 gibt es nicht
        bewertung_setzen(&d, 14).unwrap();
        assert_eq!(bewertung(&d), 10);
    }
}
