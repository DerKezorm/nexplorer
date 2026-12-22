//! Fotos von Karte, Kamera oder Telefon holen, für das Fenster „Fotos importieren“ (nex-core/src/fotoimport.rs). Suchen
//! und Rechnen laufen im Hintergrund, das Holen selbst als Auftrag.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::fotoimport::{self, Fund, Merkliste, Ordnung, Plan};
use serde_json::json;

use crate::auftraege::{self, Arbeit, Fertig};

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
        /// Das Gerät: der Ordner, in dem DCIM liegt
        #[qproperty(QString, quelle)]
        /// Es sucht noch; dabei schon angesehen und gefunden
        #[qproperty(bool, sucht)]
        #[qproperty(i32, angesehen)]
        #[qproperty(i32, gefunden)]
        #[qproperty(QString, fehler)]
        /// JSON: {dateien, fotos, filme, bytes, bekannt, ohneDatum, ordner: [[name, dateien]], frei, aufGeraet}; leer,
        /// solange noch nichts feststeht
        #[qproperty(QString, plan)]
        type Fotoimport = super::FotoimportRust;
    }

    impl cxx_qt::Threading for Fotoimport {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Sieht nach, was auf dem Gerät liegt
        #[qinvokable]
        fn suchen(self: Pin<&mut Fotoimport>, quelle: &QString);
        /// Rechnet aus, was wohin käme. `ordnung`: jahr, tag, monat, keine
        #[qinvokable]
        fn planen(self: Pin<&mut Fotoimport>, ziel: &QString, ordnung: &QString, nur_neues: bool);
        /// Gibt den Auftrag nach dem letzten Plan; danach kommt `geholt`. false: er wird gerade neu gerechnet
        #[qinvokable]
        fn holen(self: Pin<&mut Fotoimport>) -> bool;
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Fotoimport>);
        /// Der Ordner „Bilder“
        #[qinvokable]
        fn bilderordner(self: &Fotoimport) -> QString;

        /// Der Auftrag ist zu Ende; `text` sagt, was daraus wurde
        #[qsignal]
        fn geholt(self: Pin<&mut Fotoimport>, quelle: QString, ziel: QString, heil: bool, text: QString);
    }
}

#[derive(Default)]
pub struct FotoimportRust {
    quelle: QString,
    sucht: bool,
    angesehen: i32,
    gefunden: i32,
    fehler: QString,
    plan: QString,
    funde: Arc<Vec<Fund>>,
    fertig: Option<(PathBuf, Plan)>,
    suche: u64,
    rechnung: u64,
    abbruch: Option<Arc<AtomicBool>>,
}

fn als_json(p: &Plan, wurzel: &Path, ziel: &Path) -> String {
    // Den Zielordner gibt es vielleicht noch nicht
    let frei = ziel.ancestors().find(|o| o.is_dir()).and_then(nex_core::laufwerk::von).map_or(-1.0, |l| l.frei as f64);
    json!({
        "dateien": p.posten.len(), "fotos": p.fotos, "filme": p.filme, "bytes": p.bytes as f64, "bekannt": p.bekannt,
        "ohneDatum": p.ohne_datum, "frei": frei, "aufGeraet": fotoimport::auf_der_karte(ziel, wurzel),
        "ordner": p.ordner.iter().map(|(o, n)| json!([o.to_string_lossy(), n])).collect::<Vec<_>>(),
    })
    .to_string()
}

impl qobject::Fotoimport {
    pub fn suchen(mut self: Pin<&mut Self>, quelle: &QString) {
        self.as_mut().abbrechen();
        let wurzel = PathBuf::from(quelle.to_string());
        let abbruch = Arc::new(AtomicBool::new(false));
        let nummer = self.suche + 1;
        {
            let mut s = self.as_mut().rust_mut();
            s.suche = nummer;
            s.abbruch = Some(abbruch.clone());
            s.funde = Arc::default();
            s.fertig = None;
        }
        self.as_mut().set_quelle(quelle.clone());
        self.as_mut().set_fehler(QString::default());
        self.as_mut().set_plan(QString::default());
        self.as_mut().set_angesehen(0);
        self.as_mut().set_gefunden(0);
        self.as_mut().set_sucht(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let zaehler = faden.clone();
            let mut zuletzt = std::time::Instant::now();
            let ergebnis = fotoimport::suchen(&wurzel, &abbruch, &mut |angesehen, gefunden| {
                if angesehen < gefunden && zuletzt.elapsed().as_millis() < 100 {
                    return;
                }
                zuletzt = std::time::Instant::now();
                let _ = zaehler.queue(move |mut f| {
                    if f.suche == nummer {
                        f.as_mut().set_angesehen(angesehen as i32);
                        f.as_mut().set_gefunden(gefunden as i32);
                    }
                });
            });
            let _ = faden.queue(move |mut f| {
                if f.suche != nummer {
                    return;
                }
                match ergebnis {
                    Ok(Some(funde)) => f.as_mut().rust_mut().funde = Arc::new(funde),
                    Ok(None) => {}
                    Err(text) => f.as_mut().set_fehler(QString::from(text.as_str())),
                }
                f.as_mut().set_sucht(false);
            });
        });
    }

    pub fn planen(mut self: Pin<&mut Self>, ziel: &QString, ordnung: &QString, nur_neues: bool) {
        let nummer = self.rechnung + 1;
        self.as_mut().rust_mut().rechnung = nummer;
        if self.sucht || !self.fehler.is_empty() || ziel.is_empty() {
            return;
        }
        // Bis die neue Rechnung da ist, gilt die alte nicht mehr
        self.as_mut().rust_mut().fertig = None;
        let (funde, wurzel) = (self.funde.clone(), PathBuf::from(self.quelle.to_string()));
        let (ziel, ordnung) = (PathBuf::from(ziel.to_string()), Ordnung::aus(&ordnung.to_string()));
        let faden = self.qt_thread();
        thread::spawn(move || {
            let liste = fotoimport::merkdatei().map(|d| Merkliste::lesen(&d)).unwrap_or_default();
            let plan = fotoimport::planen(&funde, &ziel, ordnung, nur_neues, &liste);
            let text = als_json(&plan, &wurzel, &ziel);
            let _ = faden.queue(move |mut f| {
                if f.rechnung == nummer {
                    f.as_mut().rust_mut().fertig = Some((ziel, plan));
                    f.set_plan(QString::from(text.as_str()));
                }
            });
        });
    }

    pub fn holen(mut self: Pin<&mut Self>) -> bool {
        let Some((ziel, plan)) = self.as_mut().rust_mut().fertig.take() else { return false };
        let quelle = self.quelle.clone();
        let (anzahl, wohin) = (plan.posten.len(), ziel.clone());
        let faden = self.qt_thread();
        let zurueck = quelle.clone();
        let fertig = Fertig::neu(move |ergebnis| {
            let heil = ergebnis.is_ok();
            let text = match ergebnis {
                Ok(_) if anzahl == 1 => "1 Datei importiert.".to_string(),
                Ok(_) => format!("{anzahl} Dateien importiert."),
                Err(text) => text,
            };
            let _ = faden.queue(move |f| {
                f.geholt(zurueck, QString::from(wohin.to_string_lossy().as_ref()), heil, QString::from(text.as_str()))
            });
        });
        let wurzel = PathBuf::from(quelle.to_string());
        auftraege::einreihen(Arbeit::Importieren { wurzel, ziel, posten: plan.posten, fertig }, None, false);
        true
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        let mut s = self.as_mut().rust_mut();
        s.suche += 1;
        s.rechnung += 1;
        if let Some(a) = s.abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
        if self.sucht {
            self.as_mut().set_sucht(false);
        }
    }

    pub fn bilderordner(&self) -> QString {
        let ordner = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default();
        QString::from(ordner.to_string_lossy().as_ref())
    }
}
