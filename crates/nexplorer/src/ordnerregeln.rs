//! Regeln für Ordner für die Oberfläche (nex-core/src/ordnerregeln.rs): bearbeiten, im Hintergrund nachsehen, was sie
//! täten, und merken, was jemand abgelehnt hat. Ausgeführt wird über die gemeinsamen Aufträge
//! (`Ordnermodell::regeln_ausfuehren`), nur auf Bestätigung.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::thread;
use std::time::SystemTime;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::netz;
use nex_core::ordnerregeln::{self, Abgelehnt, Bestand, Regel, Vorschlaege};
use nex_core::{t, tf};
use serde_json::{json, Value};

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
        /// Zählt hoch, wenn sich an den Regeln oder am Abgelehnten etwas ändert
        #[qproperty(i32, stand)]
        /// In der Datei mit den Regeln steht etwas, das sich nicht lesen lässt
        #[qproperty(bool, kaputt)]
        type Ordnerregeln = super::OrdnerregelnRust;
    }

    impl cxx_qt::Threading for Ordnerregeln {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Alle Ordner mit Regeln, als JSON [{ordner, kurz, anzahl, an}]
        #[qinvokable]
        fn ordner(self: &Ordnerregeln) -> QString;
        /// Der Ordner mit den Downloads; leer, wenn es keinen gibt
        #[qinvokable]
        fn downloads(self: &Ordnerregeln) -> QString;
        /// Die Regeln eines Ordners als JSON-Liste (kennung, an, name, text, papierkorb, ziel, muster, schlagworte)
        #[qinvokable]
        fn regeln(self: &Ordnerregeln, ordner: &QString) -> QString;
        /// Schreibt die Regeln eines Ordners; leer, sonst was nicht ging
        #[qinvokable]
        fn setzen(self: Pin<&mut Ordnerregeln>, ordner: &QString, regeln: &QString) -> QString;
        /// Fertige Regeln für den Ordner mit den Downloads, soweit sie dort noch nicht stehen; sonst eine leere Liste
        #[qinvokable]
        fn beispiele(self: &Ordnerregeln, ordner: &QString) -> QString;
        /// Was einer Regel (JSON) noch fehlt; leer, wenn sie sich anwenden lässt
        #[qinvokable]
        fn problem(self: &Ordnerregeln, regel: &QString) -> QString;
        /// Gibt es für diesen Ordner etwas nachzusehen?
        #[qinvokable]
        fn hat(self: &Ordnerregeln, ordner: &QString) -> bool;
        /// Sieht im Hintergrund nach, was die Regeln täten; dann kommt `vorgeschlagen`
        #[qinvokable]
        fn nachsehen(self: Pin<&mut Ordnerregeln>, ordner: &QString);
        /// `merkworte` (JSON-Liste, je Vorschlag „regel:datei“) in diesem Ordner nicht wieder vorschlagen
        #[qinvokable]
        fn ablehnen(self: Pin<&mut Ordnerregeln>, ordner: &QString, merkworte: &QString);
        /// Gibt es in diesem Ordner Abgelehntes?
        #[qinvokable]
        fn hat_abgelehnte(self: &Ordnerregeln, ordner: &QString) -> bool;
        /// Alles Abgelehnte in diesem Ordner darf wieder vorgeschlagen werden
        #[qinvokable]
        fn wieder_vorschlagen(self: Pin<&mut Ordnerregeln>, ordner: &QString);

        /// JSON-Liste der Vorschläge; `spaeter`: in so vielen Millisekunden noch einmal nachsehen, weil etwas noch nicht
        /// fertig geschrieben ist (0: nicht nötig)
        #[qsignal]
        fn vorgeschlagen(self: Pin<&mut Ordnerregeln>, ordner: QString, vorschlaege: QString, spaeter: i32);
    }
}

pub struct OrdnerregelnRust {
    stand: i32,
    kaputt: bool,
    bestand: Bestand,
    /// Ordner, die gerade ein Thread durchsieht; `true`: danach gleich noch einmal
    laufend: HashMap<String, bool>,
}

fn laden() -> Bestand {
    ordnerregeln::speicherort().map(|d| ordnerregeln::laden(&d)).unwrap_or_default()
}

impl Default for OrdnerregelnRust {
    fn default() -> Self {
        let bestand = laden();
        Self { stand: 0, kaputt: !bestand.heil, bestand, laufend: HashMap::new() }
    }
}

/// Lesen, ändern, schreiben in einem: Das Ausführen merkt sich Erledigtes aus einem anderen Thread
static ABGELEHNT: Mutex<()> = Mutex::new(());

fn abgelehnt() -> Abgelehnt {
    ordnerregeln::speicherort_abgelehnt().map(|d| Abgelehnt::laden(&d)).unwrap_or_default()
}

fn abgelehnt_aendern(aendern: impl FnOnce(&mut Abgelehnt)) {
    let Some(datei) = ordnerregeln::speicherort_abgelehnt() else { return };
    let _sperre = ABGELEHNT.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = Abgelehnt::laden(&datei);
    aendern(&mut a);
    if let Err(f) = a.sichern(&datei) {
        eprintln!("nexplorer: Abgelehntes lässt sich nicht merken ({f})");
    }
}

/// Diese Vorschläge sind ausgeführt oder abgelehnt und kommen nicht wieder
pub fn merken(ordner: &str, merkworte: Vec<String>) {
    abgelehnt_aendern(|a| a.dazu(ordner, merkworte));
}

fn qs(t: &str) -> QString {
    QString::from(t)
}

fn kurz(ordner: &str) -> String {
    dirs::home_dir().map_or_else(|| ordner.to_string(), |h| crate::dateiwahl::kurzer_ort(ordner, &h))
}

fn vorschlagen(ordner: &str, regeln: &[Regel]) -> Vorschlaege {
    let pfad = Path::new(ordner);
    let netz = netz::ist_netz(pfad);
    let weg = abgelehnt().von(ordner);
    ordnerregeln::vorschlagen(pfad, regeln, &weg, netz, SystemTime::now(), &AtomicBool::new(false)).unwrap_or_default()
}

impl qobject::Ordnerregeln {
    fn geaendert(mut self: Pin<&mut Self>) {
        let (stand, kaputt) = (self.stand + 1, !self.bestand.heil);
        self.as_mut().set_kaputt(kaputt);
        self.as_mut().set_stand(stand);
    }

    pub fn ordner(&self) -> QString {
        let liste: Vec<Value> = self
            .bestand
            .ordner
            .iter()
            .map(|(o, r)| json!({ "ordner": o, "kurz": kurz(o), "anzahl": r.len(), "an": r.iter().filter(|r| r.an).count() }))
            .collect();
        qs(&json!(liste).to_string())
    }

    pub fn downloads(&self) -> QString {
        qs(&dirs::download_dir().filter(|d| d.is_dir()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default())
    }

    pub fn regeln(&self, ordner: &QString) -> QString {
        qs(&json!(self.bestand.ordner.get(&ordner.to_string()).cloned().unwrap_or_default()).to_string())
    }

    pub fn setzen(mut self: Pin<&mut Self>, ordner: &QString, regeln: &QString) -> QString {
        let Ok(regeln) = serde_json::from_str::<Vec<Regel>>(&regeln.to_string()) else {
            return qs(t!("Das ging nicht."));
        };
        let Some(datei) = ordnerregeln::speicherort() else {
            return qs(t!("Es gibt keinen Ordner für Einstellungen."));
        };
        // Ein anderes nexplorer kann sie inzwischen geändert haben
        let mut bestand = ordnerregeln::laden(&datei);
        bestand.setzen(&ordner.to_string(), regeln);
        if let Err(f) = ordnerregeln::sichern(&datei, &mut bestand) {
            return qs(&tf!("Die Regeln lassen sich nicht speichern: {}", nex_core::dateiop::fehlertext(&f)));
        }
        self.as_mut().rust_mut().bestand = bestand;
        self.geaendert();
        QString::default()
    }

    pub fn beispiele(&self, ordner: &QString) -> QString {
        let ordner = ordner.to_string();
        let mut liste = Vec::new();
        if dirs::download_dir().is_some_and(|d| d == Path::new(&ordner)) {
            let ort = |d: Option<PathBuf>, sonst: &str| d.map_or(sonst.to_string(), |d| kurz(&d.to_string_lossy()));
            liste = ordnerregeln::beispiele(&ort(dirs::picture_dir(), "~/Bilder"), &ort(dirs::document_dir(), "~/Dokumente"));
            let da = self.bestand.ordner.get(&ordner).cloned().unwrap_or_default();
            liste.retain(|b| !da.iter().any(|r| r.name == b.name || r.text == b.text));
        }
        qs(&json!(liste).to_string())
    }

    pub fn problem(&self, regel: &QString) -> QString {
        match serde_json::from_str::<Regel>(&regel.to_string()) {
            Ok(r) => qs(&r.pruefen().err().unwrap_or_default()),
            Err(_) => qs(t!("Diese Regel lässt sich nicht lesen.")),
        }
    }

    pub fn hat(&self, ordner: &QString) -> bool {
        !self.bestand.gueltige(&ordner.to_string()).is_empty()
    }

    pub fn nachsehen(mut self: Pin<&mut Self>, ordner: &QString) {
        let ordner = ordner.to_string();
        let regeln = self.bestand.gueltige(&ordner);
        if regeln.is_empty() {
            self.vorgeschlagen(qs(&ordner), qs("[]"), 0);
            return;
        }
        if let Some(nochmal) = self.as_mut().rust_mut().laufend.get_mut(&ordner) {
            *nochmal = true;
            return;
        }
        self.as_mut().rust_mut().laufend.insert(ordner.clone(), false);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let v = vorschlagen(&ordner, &regeln);
            // Knapp über der Grenze, damit es dann wirklich so weit ist
            let spaeter = v.spaeter.map_or(0, |d| d.as_millis().min(3_600_000) as i32 + 300);
            let liste: Vec<Value> = v
                .liste
                .iter()
                .map(|v| {
                    let mut j = json!(v);
                    j["merkwort"] = json!(v.merkwort());
                    j["ort"] = json!(Path::new(&v.ziel).parent().map(|o| kurz(&o.to_string_lossy())).unwrap_or_default());
                    j
                })
                .collect();
            let liste = json!(liste).to_string();
            let _ = faden.queue(move |mut m| {
                let nochmal = m.as_mut().rust_mut().laufend.remove(&ordner).unwrap_or_default();
                if nochmal {
                    m.nachsehen(&qs(&ordner));
                } else {
                    m.vorgeschlagen(qs(&ordner), qs(&liste), spaeter);
                }
            });
        });
    }

    pub fn ablehnen(self: Pin<&mut Self>, ordner: &QString, merkworte: &QString) {
        merken(&ordner.to_string(), serde_json::from_str(&merkworte.to_string()).unwrap_or_default());
        self.geaendert();
    }

    pub fn hat_abgelehnte(&self, ordner: &QString) -> bool {
        !abgelehnt().von(&ordner.to_string()).is_empty()
    }

    pub fn wieder_vorschlagen(self: Pin<&mut Self>, ordner: &QString) {
        abgelehnt_aendern(|a| a.vergessen(&ordner.to_string()));
        self.geaendert();
    }
}
