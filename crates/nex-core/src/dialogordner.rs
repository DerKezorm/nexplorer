//! Fester Ordner je Programm im Öffnen- und Speichern-Dialog („Für Kate immer hier beginnen“), getrennt für Öffnen und
//! Speichern. Eigene Datei (`dialogordner.json`), weil der Dialog in einem anderen Prozess läuft als die Einstellungen:
//! Beide lesen sie jedes Mal frisch. Was im Zweifel vorgeht, sagt `dateiwahl::Auftrag::startordner`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::konfigdatei::{self, Gelesen};
use crate::{t, tf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fest {
    /// Kennung des Programms, wie das Portal sie nennt
    pub programm: String,
    pub speichern: bool,
    pub ordner: String,
}

pub fn speicherort() -> Option<PathBuf> {
    konfigdatei::ort("dialogordner.json")
}

fn feld(speichern: bool) -> &'static str {
    if speichern { "speichern" } else { "oeffnen" }
}

/// Alle festen Ordner, nach Programm; Öffnen vor Speichern. Was nicht stimmt, fehlt.
pub fn liste(datei: &Path) -> Vec<Fest> {
    let Gelesen::Da(Value::Object(karte)) = konfigdatei::lesen(datei) else { return Vec::new() };
    let mut aus = Vec::new();
    for (programm, werte) in karte.iter().filter(|(p, _)| !p.is_empty()) {
        for speichern in [false, true] {
            if let Some(o) = werte.get(feld(speichern)).and_then(Value::as_str).filter(|o| o.starts_with('/')) {
                aus.push(Fest { programm: programm.clone(), speichern, ordner: o.to_string() });
            }
        }
    }
    aus
}

/// Der feste Ordner dieses Programms; leer, wenn es keinen gibt. Programme ohne Kennung haben nie einen.
pub fn fuer(datei: &Path, programm: &str, speichern: bool) -> String {
    let gleich = |f: &Fest| f.programm == programm && f.speichern == speichern;
    liste(datei).into_iter().find(gleich).map(|f| f.ordner).unwrap_or_default()
}

/// Legt den Ordner fest; leer hebt ihn wieder auf
pub fn setzen(datei: &Path, programm: &str, speichern: bool, ordner: &str) -> Result<(), String> {
    if programm.is_empty() {
        return Err(t!("Das Programm sagt nicht, wer es ist.").into());
    }
    if !ordner.is_empty() && !ordner.starts_with('/') {
        return Err(t!("Hier kann der Dialog nicht beginnen.").into());
    }
    let mut alle = liste(datei);
    alle.retain(|f| f.programm != programm || f.speichern != speichern);
    if !ordner.is_empty() {
        alle.push(Fest { programm: programm.into(), speichern, ordner: ordner.into() });
    }
    let mut karte: BTreeMap<String, Value> = BTreeMap::new();
    for f in alle {
        karte.entry(f.programm).or_insert_with(|| json!({}))[feld(f.speichern)] = json!(f.ordner);
    }
    konfigdatei::sichern(datei, &json!(karte))
        .map_err(|e| tf!("Das ließ sich nicht merken: {}", crate::dateiop::fehlertext(&e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oeffnen_und_speichern_getrennt() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("k/dialogordner.json");
        assert_eq!(fuer(&d, "org.kde.kate", false), "");
        setzen(&d, "org.kde.kate", false, "/a").unwrap();
        setzen(&d, "org.kde.kate", true, "/b").unwrap();
        setzen(&d, "firefox", true, "/c").unwrap();
        setzen(&d, "org.kde.kate", true, "/b2").unwrap();
        assert_eq!((fuer(&d, "org.kde.kate", false), fuer(&d, "org.kde.kate", true)), ("/a".into(), "/b2".into()));
        assert_eq!(fuer(&d, "firefox", false), "");
        let kurz: Vec<_> = liste(&d).into_iter().map(|f| (f.programm, f.speichern, f.ordner)).collect();
        let e = |p: &str, s, o: &str| (p.to_string(), s, o.to_string());
        assert_eq!(kurz, [e("firefox", true, "/c"), e("org.kde.kate", false, "/a"), e("org.kde.kate", true, "/b2")]);
        // Aufheben nimmt nur das eine
        setzen(&d, "org.kde.kate", true, "").unwrap();
        assert_eq!((fuer(&d, "org.kde.kate", false), fuer(&d, "org.kde.kate", true)), ("/a".into(), String::new()));
        // Ohne Kennung und ohne ganzen Pfad nicht
        assert!(setzen(&d, "", true, "/x").is_err());
        assert!(setzen(&d, "firefox", true, "trash:/").is_err());
        assert_eq!(fuer(&d, "firefox", true), "/c");
    }

    #[test]
    fn unsinn_in_der_datei() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("dialogordner.json");
        std::fs::write(&d, r#"{"a":{"oeffnen":"kein/pfad","speichern":"/gut"},"b":7,"":{"oeffnen":"/x"}}"#).unwrap();
        assert_eq!(liste(&d), [Fest { programm: "a".into(), speichern: true, ordner: "/gut".into() }]);
        // Kaputt: gilt nicht, geht aber beim nächsten Merken nicht verloren
        std::fs::write(&d, "{ halb").unwrap();
        assert!(liste(&d).is_empty());
        setzen(&d, "a", false, "/neu").unwrap();
        assert_eq!(fuer(&d, "a", false), "/neu");
        assert_eq!(std::fs::read_to_string(t.path().join("dialogordner.json.kaputt")).unwrap(), "{ halb");
    }
}
