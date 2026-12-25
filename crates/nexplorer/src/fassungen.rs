//! Frühere Fassungen für das Fassungenfenster: Schnappschüsse und Papierkorb im Hintergrund lesen (nex-core/src/fassungen.rs).

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use nex_core::eintrag::{aus_kennung, kennung};
use nex_core::fassungen::{self, Fassung};
use nex_core::adresse;
use serde_json::{json, Value};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// Wessen Fassungen
        #[qproperty(QString, pfad)]
        #[qproperty(bool, ordner)]
        #[qproperty(bool, laeuft)]
        /// JSON, die neueste zuerst: [{pfad, papierkorb, gesichert, geaendert (ms), groesse, fehlt: Zahl, namen: die ersten davon}]
        #[qproperty(QString, liste)]
        type Fassungen = super::FassungenRust;
    }

    impl cxx_qt::Threading for Fassungen {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Liest die Fassungen; was da ist, bleibt stehen, bis das Neue kommt
        #[qinvokable]
        fn lesen(self: Pin<&mut Fassungen>, pfad: &QString);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Fassungen>);
        /// Zum Zurückholen, als Adressen: die Datei selbst, bei einem Ordner alles, was heute darin fehlt
        #[qinvokable]
        fn holbar(self: &Fassungen, zeile: i32) -> QStringList;
        /// Wohin es zurückkommt
        #[qinvokable]
        fn ziel(self: &Fassungen) -> QString;
        /// Ob es für diesen Ort Schnappschüsse gibt, die man lesen darf, oder etwas von hier im Papierkorb liegt
        #[qinvokable]
        fn moeglich(self: &Fassungen, pfad: &QString) -> bool;
    }
}

#[derive(Default)]
pub struct FassungenRust {
    pfad: QString,
    ordner: bool,
    laeuft: bool,
    liste: QString,
    alle: Vec<Fassung>,
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
}

/// So viele Namen nennt eine Zeile
const NAMEN: usize = 5;

fn als_json(alle: &[Fassung]) -> Value {
    alle.iter()
        .map(|f| {
            let namen: Vec<_> = f.fehlt.iter().take(NAMEN).map(|n| n.to_string_lossy()).collect();
            json!({ "pfad": kennung(&f.pfad), "papierkorb": f.papierkorb, "gesichert": f.gesichert as f64 * 1000.0, "geaendert": f.geaendert as f64 * 1000.0,
                    "groesse": f.groesse as f64, "fehlt": f.fehlt.len(), "namen": namen })
        })
        .collect()
}

fn holbar(f: &Fassung, ordner: bool) -> Vec<PathBuf> {
    if ordner { f.fehlt.iter().map(|n| f.pfad.join(n)).collect() } else { vec![f.pfad.clone()] }
}

/// Dieselbe Datei unter dem Namen `name`, in einem Ordner nur für heute. Geht nur auf demselben Laufwerk, dort ohne Kopie;
/// sonst behält sie den Namen aus dem Papierkorb.
fn unter_namen(datei: &Path, name: &OsStr) -> std::io::Result<PathBuf> {
    let ziel = crate::pdf::ablage()?.join(name);
    fs::hard_link(datei, &ziel)?;
    Ok(ziel)
}

impl qobject::Fassungen {
    pub fn lesen(mut self: Pin<&mut Self>, pfad: &QString) {
        self.as_mut().abbrechen();
        let generation = self.generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        let ort = aus_kennung(&pfad.to_string());
        if self.pfad != *pfad {
            self.as_mut().rust_mut().alle.clear();
            self.as_mut().set_liste(QString::default());
        }
        {
            let mut s = self.as_mut().rust_mut();
            s.generation = generation;
            s.abbruch = Some(abbruch.clone());
        }
        self.as_mut().set_pfad(pfad.clone());
        self.as_mut().set_ordner(ort.is_dir() && !ort.is_symlink());
        self.as_mut().set_laeuft(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let alle = fassungen::lesen(&ort, &abbruch);
            let _ = faden.queue(move |mut f| {
                if f.generation != generation {
                    return;
                }
                let text = als_json(&alle).to_string();
                f.as_mut().rust_mut().alle = alle;
                f.as_mut().set_liste(QString::from(text.as_str()));
                f.as_mut().set_laeuft(false);
            });
        });
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        if let Some(a) = self.as_mut().rust_mut().abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
        // Was noch unterwegs ist, zählt nicht mehr
        self.as_mut().rust_mut().generation += 1;
        self.as_mut().set_laeuft(false);
    }

    pub fn holbar(&self, zeile: i32) -> QStringList {
        let mut aus = QStringList::default();
        if let Some(f) = usize::try_from(zeile).ok().and_then(|z| self.alle.get(z)) {
            let name = aus_kennung(&self.pfad.to_string()).file_name().map(|n| n.to_os_string());
            for p in holbar(f, self.ordner) {
                // Im Papierkorb kann sie „Brief 2.pdf“ heißen; zurück kommt sie als „Brief.pdf“
                let p = match &name {
                    Some(n) if f.papierkorb && p.file_name() != Some(n) => unter_namen(&p, n).unwrap_or(p),
                    _ => p,
                };
                aus.append(QString::from(adresse::zu_uri(&p).as_str()));
            }
        }
        aus
    }

    pub fn ziel(&self) -> QString {
        let pfad = aus_kennung(&self.pfad.to_string());
        let ziel = if self.ordner { pfad.as_path() } else { pfad.parent().unwrap_or(Path::new("/")) };
        QString::from(kennung(ziel).as_str())
    }

    pub fn moeglich(&self, pfad: &QString) -> bool {
        fassungen::moeglich(&aus_kennung(&pfad.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeilen_und_was_zurueckkommt() {
        let f = Fassung {
            pfad: "/w/.snapshots/3/snapshot/o".into(),
            papierkorb: false,
            gesichert: 10,
            geaendert: 5,
            groesse: 7,
            fehlt: (0..8).map(|i| format!("n{i}").into()).collect(),
        };
        let j = als_json(std::slice::from_ref(&f));
        assert_eq!((j[0]["gesichert"].as_f64(), j[0]["fehlt"].as_u64(), j[0]["namen"].as_array().unwrap().len()), (Some(10000.0), Some(8), NAMEN));
        assert_eq!(holbar(&f, true).len(), 8, "alles, nicht nur die genannten");
        assert_eq!(holbar(&f, true)[7], Path::new("/w/.snapshots/3/snapshot/o/n7"));
        assert_eq!(holbar(&f, false), [f.pfad.clone()]);
    }
}
