//! Prüfsummen einer Datei (MD5, SHA-1, SHA-256, SHA-512) für den Reiter „Prüfsummen“ der Eigenschaften, wie Dolphin.
//! Gerechnet wird mit den Werkzeugen aus coreutils (`md5sum` usw.), die es auf jedem Linux gibt; ein Abbruch beendet
//! sie.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::{t, tf};

/// Die Arten, in der Reihenfolge des Reiters: (Kennung, Anzeige, Werkzeug, Länge in Hexziffern)
pub const ARTEN: [(&str, &str, &str, usize); 4] = [
    ("md5", "MD5", "md5sum", 32),
    ("sha1", "SHA-1", "sha1sum", 40),
    ("sha256", "SHA-256", "sha256sum", 64),
    ("sha512", "SHA-512", "sha512sum", 128),
];

/// Rechnet die Prüfsumme `art` (siehe `ARTEN`) von `pfad`, klein in Hex
pub fn berechnen(pfad: &Path, art: &str, abbruch: &AtomicBool) -> Result<String, String> {
    let (_, name, werkzeug, laenge) =
        ARTEN.iter().find(|a| a.0 == art).ok_or_else(|| tf!("Unbekannte Prüfsumme „{art}“", art))?;
    if !pfad.is_file() {
        return Err(t!("Prüfsummen gibt es nur für Dateien.").into());
    }
    let mut kind = Command::new(werkzeug)
        .arg("--")
        .arg(pfad)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| tf!("{werkzeug} ließ sich nicht starten: {e}", werkzeug, crate::dateiop::fehlertext(&e)))?;
    loop {
        if abbruch.load(Ordering::Relaxed) {
            let _ = kind.kill();
            let _ = kind.wait();
            return Err(t!("Abgebrochen.").into());
        }
        match kind.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(crate::dateiop::fehlertext(&e)),
        }
    }
    let mut aus = String::new();
    kind.stdout.take().map(|mut s| s.read_to_string(&mut aus));
    // Ausgabe: „<summe>  <name>“; bei Namen mit \ oder Zeilenumbruch steht ein \ davor
    let summe = aus.trim_start_matches('\\').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if summe.len() != *laenge || !summe.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut fehler = String::new();
        kind.stderr.take().map(|mut s| s.read_to_string(&mut fehler));
        return Err(tf!("{name} ging nicht: {}", name, fehler.trim().rsplit(": ").next().unwrap_or_default()));
    }
    Ok(summe)
}

/// Zu welcher Art eine eingefügte Prüfsumme gehört (nach ihrer Länge); `None`, wenn sie keine sein kann
pub fn art_von(erwartet: &str) -> Option<&'static str> {
    let e = erwartet.trim();
    if !e.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    ARTEN.iter().find(|a| a.3 == e.len()).map(|a| a.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summen_wie_coreutils() {
        let t = tempfile::tempdir().unwrap();
        // Ein Name mit Zeilenumbruch: coreutils setzt dann \ vor die Zeile
        let d = t.path().join("ab\nc.txt");
        std::fs::write(&d, b"abc").unwrap();
        let nein = AtomicBool::new(false);
        assert_eq!(berechnen(&d, "md5", &nein).unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(berechnen(&d, "sha1", &nein).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            berechnen(&d, "sha256", &nein).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(berechnen(&d, "sha512", &nein).unwrap().len(), 128);
        assert!(berechnen(t.path(), "md5", &nein).is_err(), "Ordner");
        assert!(berechnen(&d, "crc", &nein).is_err());
        assert!(berechnen(&d, "md5", &AtomicBool::new(true)).is_err(), "abgebrochen");
        assert_eq!(art_von(" 900150983CD24FB0D6963F7D28E17F72 "), Some("md5"));
        assert_eq!(art_von(&"a".repeat(64)), Some("sha256"));
        assert_eq!(art_von("xyz"), None);
    }
}
