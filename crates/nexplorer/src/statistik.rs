//! Statistik eines Ordners für das Statistikfenster, im Hintergrund (nex-core/src/statistik.rs). Das Ergebnis geht als
//! JSON an QML.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::statistik::{self, Posten};
use serde_json::{json, Value};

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
        #[qproperty(QString, ordner)]
        #[qproperty(bool, laeuft)]
        /// Bisher gezählt, solange es läuft
        #[qproperty(f64, bytes)]
        #[qproperty(i32, dateien)]
        /// JSON: {bytes, dateien, ordner, unlesbar, uebersprungen, arten: [[bytes, dateien]], alter: [[bytes, dateien]],
        /// inhalt: [[name, ordner, bytes, dateien]], groesste: [[pfad, bytes]], endungen: [[endung, bytes, dateien]]}
        #[qproperty(QString, ergebnis)]
        #[qproperty(QString, fehler)]
        type Statistik = super::StatistikRust;
    }

    impl cxx_qt::Threading for Statistik {}

    #[auto_cxx_name]
    extern "RustQt" {
        #[qinvokable]
        fn starten(self: Pin<&mut Statistik>, ordner: &QString);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Statistik>);
    }
}

#[derive(Default)]
pub struct StatistikRust {
    ordner: QString,
    laeuft: bool,
    bytes: f64,
    dateien: i32,
    ergebnis: QString,
    fehler: QString,
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
}

fn posten(p: &Posten) -> Value {
    json!([p.bytes as f64, p.dateien])
}

fn als_json(s: &statistik::Statistik) -> Value {
    json!({
        "bytes": s.bytes as f64, "dateien": s.dateien, "ordner": s.ordner,
        "unlesbar": s.unlesbar, "uebersprungen": s.uebersprungen,
        "arten": s.arten.iter().map(posten).collect::<Vec<_>>(),
        "alter": s.alter.iter().map(posten).collect::<Vec<_>>(),
        "inhalt": s.inhalt.iter().map(|(n, o, p)| json!([n, o, p.bytes as f64, p.dateien])).collect::<Vec<_>>(),
        "groesste": s.groesste.iter().map(|(p, b)| json!([p.to_string_lossy(), *b as f64])).collect::<Vec<_>>(),
        "endungen": s.endungen.iter().map(|(e, p)| json!([e, p.bytes as f64, p.dateien])).collect::<Vec<_>>(),
    })
}

impl qobject::Statistik {
    pub fn starten(mut self: Pin<&mut Self>, ordner: &QString) {
        self.as_mut().abbrechen();
        let pfad = PathBuf::from(ordner.to_string());
        let generation = self.generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.as_mut().rust_mut();
            s.generation = generation;
            s.abbruch = Some(abbruch.clone());
        }
        self.as_mut().set_ordner(ordner.clone());
        self.as_mut().set_ergebnis(QString::default());
        self.as_mut().set_fehler(QString::default());
        self.as_mut().set_bytes(0.0);
        self.as_mut().set_dateien(0);
        self.as_mut().set_laeuft(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let zaehler = faden.clone();
            let melden = move |b: u64, n: usize| {
                let _ = zaehler.queue(move |mut v| {
                    if v.generation == generation {
                        v.as_mut().set_bytes(b as f64);
                        v.as_mut().set_dateien(n as i32);
                    }
                });
            };
            let ergebnis = statistik::erheben(&pfad, &abbruch, melden).map(|s| als_json(&s));
            let _ = faden.queue(move |mut v| {
                if v.generation != generation {
                    return;
                }
                match ergebnis {
                    Ok(e) => v.as_mut().set_ergebnis(QString::from(e.to_string().as_str())),
                    Err(f) => v.as_mut().set_fehler(QString::from(f.as_str())),
                }
                v.as_mut().set_laeuft(false);
            });
        });
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        if let Some(a) = self.as_mut().rust_mut().abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
        if self.laeuft {
            self.as_mut().set_laeuft(false);
        }
    }
}
