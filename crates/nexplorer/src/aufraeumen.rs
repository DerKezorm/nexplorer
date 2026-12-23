//! Das Aufräumen-Fenster (Extras › Aufräumen): durchsucht im Hintergrund den Persönlichen Ordner und selbst gewählte
//! Ordner (nex-core/src/aufraeumen.rs), auf Wunsch danach die Duplikate (nex-core/src/duplikate.rs). Ergebnisse gehen
//! als JSON an QML; die Kandidaten für Duplikate bleiben hier, damit die Suche danach nicht noch einmal durchgehen muss.
//! Was weg soll, wirft das Hauptfenster über die gemeinsamen Aufträge in den Papierkorb (Rückgängig, Fortschritt).

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use nex_core::aufraeumen::{self, Auswahl, Ergebnis, Rahmen};
use nex_core::duplikate::{self, Behalten, Kandidat};
use nex_core::{adresse, netz, t};
use serde_json::{json, Value};

/// So viele Gruppen von Duplikaten gehen höchstens an die Oberfläche (die mit dem meisten verschwendeten Platz)
const GRUPPEN: usize = 500;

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
        #[qproperty(bool, laeuft)]
        /// Bisher gezählt und der Ordner, der gerade dran ist, solange es läuft
        #[qproperty(f64, bytes)]
        #[qproperty(i32, dateien)]
        #[qproperty(QString, ort)]
        /// JSON, siehe `als_json`
        #[qproperty(QString, ergebnis)]
        #[qproperty(QString, fehler)]
        /// Der Papierkorb: JSON {bytes, eintraege}
        #[qproperty(QString, korb)]
        #[qproperty(bool, duplikate_laeuft)]
        /// Wie weit die Suche nach Duplikaten ist (0 bis 1)
        #[qproperty(f64, duplikate_anteil)]
        /// JSON [{bytes, verschwendet, dateien: [[pfad, geaendert ms]], behalten: [neueste, älteste, kürzester Pfad]}]
        #[qproperty(QString, duplikate)]
        #[qproperty(QString, duplikate_fehler)]
        type Aufraeumen = super::AufraeumenRust;
    }

    impl cxx_qt::Threading for Aufraeumen {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Durchsucht den Persönlichen Ordner und `orte` (JSON-Liste von Pfaden)
        #[qinvokable]
        fn starten(self: Pin<&mut Aufraeumen>, orte: &QString);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Aufraeumen>);
        /// Prüft die Kandidaten des letzten Durchgangs auf gleichen Inhalt
        #[qinvokable]
        fn duplikate_suchen(self: Pin<&mut Aufraeumen>);
        #[qinvokable]
        fn duplikate_abbrechen(self: Pin<&mut Aufraeumen>);
        /// Welche der Dateien (JSON: [[pfad, bytes, ms], …]) seit dem Vergleich weg oder anders sind (JSON-Liste)
        #[qinvokable]
        fn veraendert(self: &Aufraeumen, dateien: &QString) -> QString;
        /// Misst den Papierkorb neu (nach dem Wegwerfen)
        #[qinvokable]
        fn korb_messen(self: Pin<&mut Aufraeumen>);
        /// Für die Schnellansicht: [pfad, uri, name, mime, symbol, ersatz, typname, ordner, groesse, geaendert]
        #[qinvokable]
        fn vorschau_daten(self: &Aufraeumen, pfad: &QString) -> QStringList;
    }
}

#[derive(Default)]
pub struct AufraeumenRust {
    laeuft: bool,
    bytes: f64,
    dateien: i32,
    ort: QString,
    ergebnis: QString,
    fehler: QString,
    korb: QString,
    duplikate_laeuft: bool,
    duplikate_anteil: f64,
    duplikate: QString,
    duplikate_fehler: QString,
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
    duplikate_generation: u64,
    duplikate_abbruch: Option<Arc<AtomicBool>>,
    kandidaten: Arc<Vec<Kandidat>>,
}

fn ms(sekunden: i64) -> f64 {
    sekunden as f64 * 1000.0
}

fn auswahl(a: &Auswahl) -> Value {
    json!({
        "bytes": a.bytes as f64, "dateien": a.dateien,
        "liste": a.liste.iter().map(|d| json!([d.pfad.to_string_lossy(), d.bytes as f64, ms(d.geaendert), ms(d.benutzt)])).collect::<Vec<_>>(),
    })
}

fn als_json(e: &Ergebnis, abgelehnt: &[(PathBuf, String)]) -> Value {
    // Wie viele Kandidaten überhaupt eine gleich große Datei neben sich haben: nur die muss die Suche lesen
    let mut groessen: HashMap<u64, usize> = HashMap::new();
    for k in &e.kandidaten {
        *groessen.entry(k.bytes).or_default() += 1;
    }
    let gleich_gross: Vec<&Kandidat> = e.kandidaten.iter().filter(|k| groessen[&k.bytes] > 1).collect();
    json!({
        "orte": e.orte.iter().map(|o| o.to_string_lossy()).collect::<Vec<_>>(),
        "abgelehnt": abgelehnt.iter().map(|(p, g)| json!([p.to_string_lossy(), g])).collect::<Vec<_>>(),
        "bytes": e.bytes as f64, "dateien": e.dateien, "ordner": e.ordner, "unlesbar": e.unlesbar,
        "versteckt": e.versteckt, "andereLaufwerke": e.andere_laufwerke, "inProjekten": e.in_projekten,
        "arten": e.arten.iter().map(|p| json!([p.bytes as f64, p.dateien])).collect::<Vec<_>>(),
        "groesste": auswahl(&e.groesste),
        "schwellen": aufraeumen::SCHWELLEN_TAGE,
        "unbenutzt": e.unbenutzt.iter().map(auswahl).collect::<Vec<_>>(),
        "downloadsTage": aufraeumen::DOWNLOADS_TAGE,
        "downloads": auswahl(&e.downloads),
        "erzeugbar": e.erzeugbar.iter().map(|f| json!([
            f.pfad.to_string_lossy(), f.art.kennung(), f.art.name(), f.art.wie_neu(), f.bytes as f64, f.dateien, ms(f.geaendert)
        ])).collect::<Vec<_>>(),
        "genannt": e.genannt.iter().map(|g| json!([g.pfad.to_string_lossy(), g.was, g.bytes as f64])).collect::<Vec<_>>(),
        "duplikateAb": aufraeumen::DUPLIKATE_AB as f64,
        "gleichGross": gleich_gross.len(),
        "gleichGrossBytes": gleich_gross.iter().map(|k| k.bytes).sum::<u64>() as f64,
    })
}

fn duplikate_json(gruppen: &[duplikate::Gruppe]) -> Value {
    Value::Array(
        gruppen
            .iter()
            .take(GRUPPEN)
            .map(|g| {
                json!({
                    "bytes": g.bytes as f64, "verschwendet": g.verschwendet() as f64,
                    "dateien": g.dateien.iter().map(|k| json!([k.pfad.to_string_lossy(), ms(k.geaendert)])).collect::<Vec<_>>(),
                    "behalten": Behalten::ALLE.map(|r| duplikate::behalten(&g.dateien, r)),
                })
            })
            .collect(),
    )
}

fn korb_json() -> String {
    let (bytes, eintraege) = aufraeumen::papierkorb();
    let jetzt = std::time::SystemTime::now();
    let alt = nex_core::papierkorb::inhalt().iter().filter(|e| nex_core::papierkorb::ist_alt(e.geloescht, jetzt)).count();
    json!({ "bytes": bytes as f64, "eintraege": eintraege, "alt": alt }).to_string()
}

impl qobject::Aufraeumen {
    pub fn veraendert(&self, dateien: &QString) -> QString {
        let liste: Vec<(String, f64, f64)> = serde_json::from_str(&dateien.to_string()).unwrap_or_default();
        let anders: Vec<&String> = liste
            .iter()
            .filter(|(p, bytes, ms)| duplikate::veraendert(&PathBuf::from(p), *bytes as u64, (*ms / 1000.0) as i64))
            .map(|(p, _, _)| p)
            .collect();
        QString::from(json!(anders).to_string().as_str())
    }

    pub fn starten(mut self: Pin<&mut Self>, orte: &QString) {
        self.as_mut().abbrechen();
        let gewaehlt: Vec<PathBuf> = serde_json::from_str::<Vec<String>>(&orte.to_string())
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let generation = self.generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.as_mut().rust_mut();
            s.generation = generation;
            s.abbruch = Some(abbruch.clone());
            s.kandidaten = Arc::new(Vec::new());
        }
        self.as_mut().set_ergebnis(QString::default());
        self.as_mut().set_fehler(QString::default());
        self.as_mut().set_duplikate(QString::default());
        self.as_mut().set_duplikate_fehler(QString::default());
        self.as_mut().set_bytes(0.0);
        self.as_mut().set_dateien(0);
        self.as_mut().set_ort(QString::default());
        self.as_mut().set_laeuft(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let rahmen = Rahmen::lesen();
            // Was im Netz liegt, wird nur nach dem Text erkannt und nie angefasst
            let netz = netz::einhaengungen_lesen(&std::fs::read_to_string("/proc/self/mounts").unwrap_or_default());
            let mut orte = vec![rahmen.heim.clone()];
            let mut abgelehnt = Vec::new();
            for o in gewaehlt {
                match aufraeumen::ort_pruefen(&o, &rahmen.heim, &netz) {
                    Ok(o) => orte.push(o),
                    Err(grund) => abgelehnt.push((o, grund)),
                }
            }
            let zaehler = faden.clone();
            let melden = move |s: &aufraeumen::Stand| {
                let (b, n, ort) = (s.bytes as f64, s.dateien as i32, QString::from(s.ort.to_string_lossy().as_ref()));
                let _ = zaehler.queue(move |mut v| {
                    if v.generation == generation {
                        v.as_mut().set_bytes(b);
                        v.as_mut().set_dateien(n);
                        v.as_mut().set_ort(ort);
                    }
                });
            };
            let ergebnis = aufraeumen::durchsuchen(&orte, &rahmen, &abbruch, melden);
            let korb = korb_json();
            let _ = faden.queue(move |mut v| {
                if v.generation != generation {
                    return;
                }
                match ergebnis {
                    Ok(mut e) => {
                        let text = als_json(&e, &abgelehnt).to_string();
                        v.as_mut().rust_mut().kandidaten = Arc::new(std::mem::take(&mut e.kandidaten));
                        v.as_mut().set_ergebnis(QString::from(text.as_str()));
                    }
                    Err(f) => v.as_mut().set_fehler(QString::from(f.as_str())),
                }
                v.as_mut().set_korb(QString::from(korb.as_str()));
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
            if self.ergebnis.is_empty() {
                self.as_mut().set_fehler(QString::from(t!("Abgebrochen.")));
            }
        }
        self.duplikate_abbrechen();
    }

    pub fn duplikate_suchen(mut self: Pin<&mut Self>) {
        self.as_mut().duplikate_abbrechen();
        let kandidaten = self.kandidaten.clone();
        let generation = self.duplikate_generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.as_mut().rust_mut();
            s.duplikate_generation = generation;
            s.duplikate_abbruch = Some(abbruch.clone());
        }
        self.as_mut().set_duplikate(QString::default());
        self.as_mut().set_duplikate_fehler(QString::default());
        self.as_mut().set_duplikate_anteil(0.0);
        self.as_mut().set_duplikate_laeuft(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let zaehler = faden.clone();
            let melden = move |gelesen: u64, zu_lesen: u64| {
                let anteil = if zu_lesen > 0 { (gelesen as f64 / zu_lesen as f64).min(1.0) } else { 0.0 };
                let _ = zaehler.queue(move |mut v| {
                    if v.duplikate_generation == generation {
                        v.as_mut().set_duplikate_anteil(anteil);
                    }
                });
            };
            let ergebnis = duplikate::finden(kandidaten.as_ref().clone(), &abbruch, melden);
            let _ = faden.queue(move |mut v| {
                if v.duplikate_generation != generation {
                    return;
                }
                match ergebnis {
                    Ok(g) => v.as_mut().set_duplikate(QString::from(duplikate_json(&g).to_string().as_str())),
                    Err(f) => v.as_mut().set_duplikate_fehler(QString::from(f.as_str())),
                }
                v.as_mut().set_duplikate_laeuft(false);
            });
        });
    }

    pub fn duplikate_abbrechen(mut self: Pin<&mut Self>) {
        if let Some(a) = self.as_mut().rust_mut().duplikate_abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
        if self.duplikate_laeuft {
            self.as_mut().set_duplikate_laeuft(false);
            self.as_mut().set_duplikate_fehler(QString::from(t!("Abgebrochen.")));
        }
    }

    pub fn korb_messen(self: Pin<&mut Self>) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let korb = korb_json();
            let _ = faden.queue(move |mut v| v.as_mut().set_korb(QString::from(korb.as_str())));
        });
    }

    pub fn vorschau_daten(&self, pfad: &QString) -> QStringList {
        let text = pfad.to_string();
        let p = PathBuf::from(&text);
        let mut liste = QStringList::default();
        // Nur, was es (lokal) noch gibt; die Listen enthalten nie etwas im Netz
        let Ok(m) = std::fs::symlink_metadata(&p) else { return liste };
        let art = crate::ordnermodell::qobject::nex_mime(pfad, m.is_dir()).to_string();
        let mut teile = art.split('\n');
        let mut symbol = teile.next().unwrap_or_default().to_string();
        let ersatz = teile.next().unwrap_or_default().to_string();
        let typname = teile.next().unwrap_or_default().to_string();
        let mime = teile.next().unwrap_or_default().to_string();
        if m.is_dir() {
            symbol = "folder".into();
        }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for teil in [
            text.clone(),
            adresse::zu_uri(&p),
            name,
            mime,
            symbol,
            ersatz,
            typname,
            if m.is_dir() { "1".into() } else { "0".into() },
            m.len().to_string(),
            (m.mtime() * 1000).to_string(),
        ] {
            liste.append(QString::from(teil.as_str()));
        }
        liste
    }
}
