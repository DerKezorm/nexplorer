//! Ansicht je Ordner wie in Dolphin: Symbole oder Details, Symbolgröße, Spalten samt Breiten und Sortierung, für
//! jeden Ordner, in dem man sie geändert hat. Gespeichert in `~/.config/nexplorer/ansichten.json` als
//! { Pfad: { … } }; was darin steht, bestimmt die Oberfläche (Dateiliste.qml), hier wird es nur aufbewahrt.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use nex_core::konfigdatei;
use serde_json::Value;

use crate::einstellungen;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Wie viele Ordner eine eigene Ansicht haben
        #[qproperty(i32, anzahl)]
        type Ansichten = super::AnsichtenRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// Die Ansicht des Ordners als JSON-Objekt, leer, wenn er keine eigene hat
        #[qinvokable]
        fn holen(self: &Ansichten, ordner: &QString) -> QString;
        #[qinvokable]
        fn merken(self: Pin<&mut Ansichten>, ordner: &QString, ansicht: &QString);
        /// Der Ordner zeigt wieder die übliche Ansicht
        #[qinvokable]
        fn vergessen(self: Pin<&mut Ansichten>, ordner: &QString);
        /// Kein Ordner hat mehr eine eigene
        #[qinvokable]
        fn alle_vergessen(self: Pin<&mut Ansichten>);
        /// Liest, was der Öffnen- und Speichern-Dialog oder ein anderes nexplorer inzwischen gemerkt hat
        #[qinvokable]
        fn neu_lesen(self: Pin<&mut Ansichten>);
    }
}

/// Mehr Ordner merkt sich nexplorer nicht; darüber fallen zuerst die weg, die es nicht mehr gibt
const HOECHSTENS: usize = 5000;

fn speicherort() -> Option<PathBuf> {
    nex_core::netz::speicherort().and_then(|p| p.parent().map(|o| o.join("ansichten.json")))
}

/// `None`: Es gibt sie nicht, oder sie ist beschädigt
fn gelesen(datei: &Path) -> Option<BTreeMap<String, Value>> {
    Some(einstellungen::objekt(datei)?.into_iter().filter(|(_, v)| v.is_object()).collect())
}

fn laden(datei: &Path) -> BTreeMap<String, Value> {
    gelesen(datei).unwrap_or_default()
}

fn sichern(datei: &Path, alle: &BTreeMap<String, Value>) {
    let wert = serde_json::json!(alle);
    if let Some(ordner) = datei.parent() {
        let _ = std::fs::create_dir_all(ordner);
    }
    if konfigdatei::unlesbares_beiseite(datei, &wert).is_err() {
        return;
    }
    // Erst daneben schreiben, dann umbenennen: ein Absturz mittendrin lässt die alte Datei ganz. Ohne auf die Platte zu
    // warten, denn das hier geschieht bei jeder Änderung der Ansicht.
    let neu = datei.with_extension("json.neu");
    if std::fs::write(&neu, wert.to_string() + "\n").is_ok() {
        let _ = std::fs::rename(&neu, datei);
    }
}

/// Hält die Liste klein: erst Ordner, die es nicht mehr gibt (nur lokale prüfen, Netzpfade könnten hängen), dann
/// beliebige
fn kuerzen(alle: &mut BTreeMap<String, Value>) {
    if alle.len() <= HOECHSTENS {
        return;
    }
    alle.retain(|p, _| !p.starts_with('/') || nex_core::netz::ist_netz(Path::new(p)) || Path::new(p).is_dir());
    while alle.len() > HOECHSTENS {
        let Some(erster) = alle.keys().next().cloned() else { break };
        alle.remove(&erster);
    }
}

pub struct AnsichtenRust {
    anzahl: i32,
    alle: BTreeMap<String, Value>,
}

impl Default for AnsichtenRust {
    fn default() -> Self {
        let alle = speicherort().map(|d| laden(&d)).unwrap_or_default();
        Self { anzahl: alle.len() as i32, alle }
    }
}

impl qobject::Ansichten {
    pub fn neu_lesen(mut self: Pin<&mut Self>) {
        let Some(neu) = speicherort().and_then(|d| gelesen(&d)).filter(|n| *n != self.alle) else { return };
        let n = neu.len() as i32;
        self.as_mut().rust_mut().alle = neu;
        self.set_anzahl(n);
    }

    /// Ändert nur, was `tun` ändert: Der Dialog und das Hauptprogramm sind zwei Prozesse mit derselben Datei
    fn aendern(mut self: Pin<&mut Self>, tun: impl FnOnce(&mut BTreeMap<String, Value>)) {
        self.as_mut().neu_lesen();
        tun(&mut self.as_mut().rust_mut().alle);
        kuerzen(&mut self.as_mut().rust_mut().alle);
        if let Some(datei) = speicherort() {
            sichern(&datei, &self.alle);
        }
        let n = self.alle.len() as i32;
        self.set_anzahl(n);
    }

    pub fn holen(&self, ordner: &QString) -> QString {
        self.alle.get(&ordner.to_string()).map(|v| QString::from(v.to_string().as_str())).unwrap_or_default()
    }

    pub fn merken(self: Pin<&mut Self>, ordner: &QString, ansicht: &QString) {
        let ordner = ordner.to_string();
        let Ok(wert @ Value::Object(_)) = serde_json::from_str::<Value>(&ansicht.to_string()) else { return };
        if ordner.is_empty() || self.alle.get(&ordner) == Some(&wert) {
            return;
        }
        self.aendern(|a| {
            a.insert(ordner, wert);
        });
    }

    pub fn vergessen(mut self: Pin<&mut Self>, ordner: &QString) {
        let ordner = ordner.to_string();
        self.as_mut().neu_lesen();
        if !self.alle.contains_key(&ordner) {
            return;
        }
        self.aendern(|a| {
            a.remove(&ordner);
        });
    }

    pub fn alle_vergessen(self: Pin<&mut Self>) {
        self.aendern(BTreeMap::clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speichern_laden_kuerzen() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("nexplorer/ansichten.json");
        let mut alle = BTreeMap::new();
        alle.insert("/h/Bilder".to_string(), serde_json::json!({ "symbole": true, "symbolgroesse": 96 }));
        alle.insert("trash:/".to_string(), serde_json::json!({ "spalte": 2, "absteigend": true }));
        sichern(&datei, &alle);
        assert_eq!(laden(&datei), alle);
        assert!(gelesen(&t.path().join("fehlt.json")).is_none());
        // Kaputtes und Unbrauchbares fallen weg
        std::fs::write(&datei, r#"{"/a":{"symbole":false},"/b":3}"#).unwrap();
        assert_eq!(laden(&datei).len(), 1);
        std::fs::write(&datei, "kaputt").unwrap();
        assert!(laden(&datei).is_empty());
        sichern(&datei, &alle);
        assert_eq!(laden(&datei), alle);
        assert_eq!(std::fs::read_to_string(datei.with_file_name("ansichten.json.kaputt")).unwrap(), "kaputt");

        // Zu viele: erst die verschwundenen Ordner, dann von vorn
        let echt = t.path().to_string_lossy().into_owned();
        let mut viele: BTreeMap<String, Value> =
            (0..HOECHSTENS + 10).map(|i| (format!("/gibt/es/nicht/{i:05}"), serde_json::json!({}))).collect();
        viele.insert(echt.clone(), serde_json::json!({}));
        kuerzen(&mut viele);
        assert_eq!(viele.len(), 1);
        assert!(viele.contains_key(&echt));
    }
}
