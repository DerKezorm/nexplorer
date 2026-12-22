//! Prüfsummen für den Reiter „Prüfsummen“ der Eigenschaften (nex-core/src/pruefsumme.rs), je Art auf Knopfdruck im
//! Hintergrund, wie bei Dolphin.

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::{pruefsumme, t};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, pfad)]
        /// JSON {md5: "…", sha1: "…", …}: was schon gerechnet ist
        #[qproperty(QString, summen)]
        /// JSON [Kennungen], die gerade laufen
        #[qproperty(QString, laufend)]
        #[qproperty(QString, fehler)]
        type Pruefsummen = super::PruefsummenRust;
    }

    impl cxx_qt::Threading for Pruefsummen {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Für diese Datei; vergisst, was für eine andere gerechnet war
        #[qinvokable]
        fn fuer(self: Pin<&mut Pruefsummen>, pfad: &QString);
        /// Rechnet eine Art („md5“, „sha1“, „sha256“, „sha512“)
        #[qinvokable]
        fn berechnen(self: Pin<&mut Pruefsummen>, art: &QString);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Pruefsummen>);
        /// Zu welcher Art eine eingefügte Summe gehört („“: keine)
        #[qinvokable]
        fn art_von(self: &Pruefsummen, erwartet: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct PruefsummenRust {
    pfad: QString,
    summen: QString,
    laufend: QString,
    fehler: QString,
    fertig: HashMap<String, String>,
    laeuft: Vec<String>,
    generation: u64,
    abbruch: Arc<AtomicBool>,
}

impl qobject::Pruefsummen {
    fn veroeffentlichen(mut self: Pin<&mut Self>) {
        let s = serde_json::to_string(&self.fertig).unwrap_or_default();
        let l = serde_json::to_string(&self.laeuft).unwrap_or_default();
        self.as_mut().set_summen(QString::from(s.as_str()));
        self.as_mut().set_laufend(QString::from(l.as_str()));
    }

    pub fn fuer(mut self: Pin<&mut Self>, pfad: &QString) {
        self.as_mut().abbrechen();
        {
            let mut r = self.as_mut().rust_mut();
            r.generation += 1;
            r.fertig.clear();
        }
        self.as_mut().set_pfad(pfad.clone());
        self.as_mut().set_fehler(QString::default());
        self.veroeffentlichen();
    }

    pub fn berechnen(mut self: Pin<&mut Self>, art: &QString) {
        let art = art.to_string();
        if self.laeuft.contains(&art) || self.fertig.contains_key(&art) {
            return;
        }
        let pfad = PathBuf::from(self.pfad.to_string());
        let generation = self.generation;
        let abbruch = self.abbruch.clone();
        self.as_mut().rust_mut().laeuft.push(art.clone());
        self.as_mut().set_fehler(QString::default());
        self.as_mut().veroeffentlichen();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = pruefsumme::berechnen(&pfad, &art, &abbruch);
            let _ = faden.queue(move |mut p| {
                if p.generation != generation {
                    return;
                }
                p.as_mut().rust_mut().laeuft.retain(|a| *a != art);
                match ergebnis {
                    Ok(s) => {
                        p.as_mut().rust_mut().fertig.insert(art, s);
                    }
                    Err(f) if f != t!("Abgebrochen.") => p.as_mut().set_fehler(QString::from(f.as_str())),
                    Err(_) => {}
                }
                p.veroeffentlichen();
            });
        });
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        self.abbruch.store(true, Ordering::Relaxed);
        {
            let mut r = self.as_mut().rust_mut();
            r.abbruch = Arc::new(AtomicBool::new(false));
            r.laeuft.clear();
            r.generation += 1;
        }
        self.veroeffentlichen();
    }

    pub fn art_von(&self, erwartet: &QString) -> QString {
        QString::from(pruefsumme::art_von(&erwartet.to_string()).unwrap_or(""))
    }
}
