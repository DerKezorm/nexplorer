//! Die Sammelablage: Dateien aus verschiedenen Ordnern sammeln und gemeinsam woanders hinbringen (wie Dropover oder
//! Yoink). Gemeinsam für alle Fenster und über einen Neustart hinweg gemerkt (`~/.local/state/nexplorer/ablage.json`);
//! gesammelt wird nur der Verweis, die Dateien bleiben, wo sie sind, bis man sie kopiert oder verschiebt.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};
use nex_core::adresse;
use nex_core::eintrag::{aus_kennung, kennung};
use serde_json::{json, Value};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Zählt hoch, wenn sich etwas ändert
        #[qproperty(i32, stand)]
        /// Wie viele Einträge darin liegen
        #[qproperty(i32, anzahl)]
        type Ablage = super::AblageRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// JSON-Liste mit pfad, name, ordner, ordnerZeile (Ordner?), fehlt und themenname (Symbol der Dateiart), in
        /// der Reihenfolge des Sammelns
        #[qinvokable]
        fn liste(self: &Ablage) -> QString;
        /// Nur die Pfade, die es noch gibt (zum Kopieren, Verschieben, Ziehen)
        #[qinvokable]
        fn pfade(self: &Ablage) -> QStringList;
        /// Legt dazu, was noch nicht darin liegt; gibt zurück, wie viele neu sind
        #[qinvokable]
        fn hinzufuegen(self: Pin<&mut Ablage>, pfade: &QStringList) -> i32;
        #[qinvokable]
        fn entfernen(self: Pin<&mut Ablage>, pfade: &QStringList);
        #[qinvokable]
        fn leeren(self: Pin<&mut Ablage>);
        /// Pfade der Dateiliste als file://-Adressen, zum Ziehen und Ablegen. Nur hier bilden: `encodeURI` in QML ließe
        /// „#“ und „?“ stehen, und „Projekt#2“ wäre dann „Projekt“.
        #[qinvokable]
        fn adressen(self: &Ablage, pfade: &QStringList) -> QStringList;
        /// Der Weg zurück: die Pfade zu Adressen lokaler Dateien, alles andere fällt weg
        #[qinvokable]
        fn aus_adressen(self: &Ablage, uris: &QStringList) -> QStringList;
        /// Was verschwunden ist (verschoben, gelöscht), fällt heraus
        #[qinvokable]
        fn aufraeumen(self: Pin<&mut Ablage>);
    }
}

pub struct AblageRust {
    stand: i32,
    anzahl: i32,
    pfade: Vec<PathBuf>,
    datei: Option<PathBuf>,
}

impl Default for AblageRust {
    fn default() -> Self {
        let datei = dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer").join("ablage.json"));
        // Was es nicht mehr gibt, kommt beim Start gar nicht erst wieder
        let pfade: Vec<PathBuf> = datei.as_deref().map(laden).unwrap_or_default().into_iter().filter(|p| da(p)).collect();
        AblageRust { stand: 0, anzahl: pfade.len() as i32, pfade, datei }
    }
}

fn da(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn laden(datei: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(datei) else { return Vec::new() };
    let Ok(Value::Array(liste)) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    liste.iter().filter_map(|v| v.as_str()).map(aus_kennung).filter(|p| p.is_absolute()).collect()
}

/// Legt neue Pfade dazu (nur absolute, jeden einmal); gibt zurück, wie viele neu sind
fn dazulegen(reihe: &mut Vec<PathBuf>, neu: impl IntoIterator<Item = PathBuf>) -> usize {
    let vorher = reihe.len();
    for p in neu {
        if p.is_absolute() && !reihe.contains(&p) {
            reihe.push(p);
        }
    }
    reihe.len() - vorher
}

impl qobject::Ablage {
    fn geaendert(mut self: Pin<&mut Self>) {
        if let Some(datei) = self.datei.clone() {
            let text = Value::Array(self.pfade.iter().map(|p| json!(kennung(p))).collect()).to_string();
            if let Some(ordner) = datei.parent() {
                let _ = std::fs::create_dir_all(ordner);
            }
            let _ = std::fs::write(&datei, text);
        }
        let n = self.pfade.len() as i32;
        self.as_mut().set_anzahl(n);
        let s = self.stand + 1;
        self.set_stand(s);
    }

    pub fn liste(&self) -> QString {
        let liste: Vec<Value> = self
            .pfade
            .iter()
            .map(|p| {
                let daten = std::fs::metadata(p);
                let ordner = daten.as_ref().is_ok_and(|d| d.is_dir());
                let art = if ordner || daten.is_err() { String::new() } else { crate::ordnermodell::qobject::nex_mime(&QString::from(p.to_string_lossy().as_ref()), false).to_string() };
                json!({
                    "themenname": art.lines().next().unwrap_or_default(),
                    "pfad": kennung(p),
                    "name": p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    "ordner": p.parent().map(kennung).unwrap_or_default(),
                    "ordnerZeile": ordner,
                    "fehlt": !da(p),
                })
            })
            .collect();
        QString::from(Value::Array(liste).to_string().as_str())
    }

    pub fn pfade(&self) -> QStringList {
        let mut l = QStringList::default();
        for p in self.pfade.iter().filter(|p| da(p)) {
            l.append(QString::from(kennung(p).as_str()));
        }
        l
    }

    pub fn hinzufuegen(mut self: Pin<&mut Self>, pfade: &QStringList) -> i32 {
        let neu: Vec<PathBuf> = pfade.iter().map(|p| aus_kennung(&p.to_string())).filter(|p| da(p)).collect();
        let n = dazulegen(&mut self.as_mut().rust_mut().pfade, neu);
        if n > 0 {
            self.geaendert();
        }
        n as i32
    }

    pub fn entfernen(mut self: Pin<&mut Self>, pfade: &QStringList) {
        let weg: Vec<PathBuf> = pfade.iter().map(|p| aus_kennung(&p.to_string())).collect();
        let vorher = self.pfade.len();
        self.as_mut().rust_mut().pfade.retain(|p| !weg.contains(p));
        if self.pfade.len() != vorher {
            self.geaendert();
        }
    }

    pub fn adressen(&self, pfade: &QStringList) -> QStringList {
        pfade.iter().map(|p| QString::from(adresse::zu_uri(&aus_kennung(&p.to_string())).as_str())).collect()
    }

    pub fn aus_adressen(&self, uris: &QStringList) -> QStringList {
        uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).map(|p| QString::from(kennung(&p).as_str())).collect()
    }

    pub fn leeren(mut self: Pin<&mut Self>) {
        if !self.pfade.is_empty() {
            self.as_mut().rust_mut().pfade.clear();
            self.geaendert();
        }
    }

    pub fn aufraeumen(mut self: Pin<&mut Self>) {
        let vorher = self.pfade.len();
        self.as_mut().rust_mut().pfade.retain(|p| da(p));
        if self.pfade.len() != vorher {
            self.geaendert();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_pfad_einmal_und_nur_absolute() {
        let mut reihe = vec![PathBuf::from("/a/x")];
        let n = dazulegen(&mut reihe, ["/a/x", "/b/y", "relativ", "/b/y", "/c/z"].map(PathBuf::from));
        assert_eq!(n, 2);
        assert_eq!(reihe, ["/a/x", "/b/y", "/c/z"].map(PathBuf::from));
    }

    #[test]
    fn laden_nimmt_nur_absolute_pfade() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("ablage.json");
        std::fs::write(&datei, r#"["/a/x", 3, "rel/y", "/b/z"]"#).unwrap();
        assert_eq!(laden(&datei), ["/a/x", "/b/z"].map(PathBuf::from));
        std::fs::write(&datei, "kaputt").unwrap();
        assert!(laden(&datei).is_empty());
    }
}
