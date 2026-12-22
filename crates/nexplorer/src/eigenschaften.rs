//! Eigenschaften eines oder mehrerer Einträge für den Dialog. Die Gesamtgröße von Ordnern wird im Hintergrund
//! gemessen und läuft beim Zählen sichtbar hoch; Schließen des Dialogs bricht die Messung ab.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use nex_core::eigenschaften::{self, Umfang};
use nex_core::netz;
use nex_core::orte;
use nex_core::{t, tf, tn};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    // Eigenschaften in QML in camelCase („kannRueckgaengig“)
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, titel)]
        #[qproperty(i32, anzahl)]
        #[qproperty(bool, ist_ordner)]
        #[qproperty(QString, symbol)]
        #[qproperty(QString, ersatz)]
        #[qproperty(QString, typname)]
        #[qproperty(QString, mime)]
        #[qproperty(QString, programm)]
        #[qproperty(QString, ort)]
        #[qproperty(QString, ziel)]
        #[qproperty(f64, geaendert)]
        #[qproperty(f64, zugriff)]
        #[qproperty(f64, erstellt)]
        #[qproperty(QString, rechte)]
        #[qproperty(QString, modus)]
        #[qproperty(QString, besitzer)]
        #[qproperty(QString, gruppe)]
        #[qproperty(f64, groesse)]
        #[qproperty(i32, dateien)]
        #[qproperty(i32, ordner)]
        #[qproperty(i32, unlesbar)]
        /// Eingehängte Netzfreigaben und Systembereiche darunter, die nicht mitgezählt wurden
        #[qproperty(i32, uebersprungen)]
        #[qproperty(bool, misst)]
        /// Belegt auf dem Laufwerk (ganze Blöcke)
        #[qproperty(f64, belegt)]
        /// JSON {dateisystem, einhaengepunkt, geraet, gesamt, frei}, leer solange unbekannt
        #[qproperty(QString, laufwerk)]
        /// JSON [[Bezeichnung, Wert], …] für den Reiter „Details“
        #[qproperty(QString, details)]
        /// Rechte als Zahl (für die Auswahlfelder), -1 solange unbekannt
        #[qproperty(i32, modus_zahl)]
        #[qproperty(i32, gid)]
        /// Darf der Benutzer Rechte und Gruppe ändern (ist er Besitzer)?
        #[qproperty(bool, darf_aendern)]
        /// JSON [{gid, name}]: Gruppen, in die er eine eigene Datei geben darf
        #[qproperty(QString, gruppen)]
        /// Die Pfade, um die es geht
        #[qproperty(QStringList, pfade)]
        type Eigenschaften = super::EigenschaftenRust;
    }

    impl cxx_qt::Threading for Eigenschaften {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Liest die Angaben zu diesen Pfaden und misst ihre Größe
        #[qinvokable]
        fn zeigen(self: Pin<&mut Eigenschaften>, pfade: &QStringList);
        /// Laufende Messung beenden (Dialog zu, „Anhalten“)
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Eigenschaften>);
        /// Alles noch einmal lesen und messen (nach einer Änderung, „Neu messen“)
        #[qinvokable]
        fn auffrischen(self: Pin<&mut Eigenschaften>);
    }
}

#[derive(Default)]
pub struct EigenschaftenRust {
    titel: QString,
    anzahl: i32,
    ist_ordner: bool,
    symbol: QString,
    ersatz: QString,
    typname: QString,
    mime: QString,
    programm: QString,
    ort: QString,
    ziel: QString,
    geaendert: f64,
    zugriff: f64,
    erstellt: f64,
    rechte: QString,
    modus: QString,
    besitzer: QString,
    gruppe: QString,
    groesse: f64,
    dateien: i32,
    ordner: i32,
    unlesbar: i32,
    uebersprungen: i32,
    misst: bool,
    belegt: f64,
    laufwerk: QString,
    details: QString,
    modus_zahl: i32,
    gid: i32,
    darf_aendern: bool,
    gruppen: QString,
    pfade: QStringList,

    /// Ergebnisse älterer Aufrufe werden verworfen
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
}

/// Was ein Einzeleintrag im Hintergrund ergibt
struct Einzeln {
    angaben: Option<eigenschaften::Angaben>,
    programm: Option<String>,
    details: Vec<(String, String)>,
    gid: Option<u32>,
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

fn ms(t: Option<SystemTime>) -> f64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64)
}

impl qobject::Eigenschaften {
    pub fn auffrischen(self: Pin<&mut Self>) {
        let pfade = self.pfade.clone();
        self.zeigen(&pfade);
    }

    pub fn zeigen(mut self: Pin<&mut Self>, pfade_qt: &QStringList) {
        self.as_mut().set_pfade(pfade_qt.clone());
        let pfade = pfade_qt;
        self.as_mut().abbrechen();
        let pfade: Vec<PathBuf> = pfade.iter().map(|p| PathBuf::from(p.to_string())).collect();
        let Some(erster) = pfade.first().cloned() else { return };
        let generation = self.generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        {
            let mut r = self.as_mut().rust_mut();
            r.generation = generation;
            r.abbruch = Some(abbruch.clone());
        }

        // Was ohne Warten geht, sofort
        let einzeln = pfade.len() == 1;
        let ist_ordner = einzeln && erster.is_dir();
        let gemeinsamer_ort = pfade.iter().all(|p| p.parent() == erster.parent());
        let titel = if einzeln {
            erster.file_name().map_or_else(|| erster.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
        } else {
            tn!(pfade.len(), "1 Element|{n} Elemente")
        };
        let mime = crate::ordnermodell::qobject::nex_mime(&qs(&erster.to_string_lossy()), ist_ordner).to_string();
        let mut teile = mime.split('\n');
        let (mut symbol, ersatz, typname, mime) = (
            teile.next().unwrap_or_default().to_string(),
            teile.next().unwrap_or_default().to_string(),
            teile.next().unwrap_or_default().to_string(),
            teile.next().unwrap_or_default().to_string(),
        );
        if ist_ordner {
            symbol = orte::ordner_symbol(&erster).unwrap_or("folder").to_string();
        }
        if !einzeln {
            symbol = "document-multiple".into();
        }
        let ort = if gemeinsamer_ort { erster.parent().map(|o| o.to_string_lossy().into_owned()) } else { None };

        self.as_mut().set_titel(qs(&titel));
        self.as_mut().set_anzahl(pfade.len() as i32);
        self.as_mut().set_ist_ordner(ist_ordner);
        self.as_mut().set_symbol(qs(&symbol));
        self.as_mut().set_ersatz(qs(&ersatz));
        self.as_mut().set_typname(qs(if einzeln { &typname } else { "" }));
        self.as_mut().set_mime(qs(if einzeln && !ist_ordner { &mime } else { "" }));
        self.as_mut().set_ort(qs(&ort.unwrap_or_default()));
        for leer in [Self::set_programm, Self::set_ziel, Self::set_rechte, Self::set_modus, Self::set_besitzer, Self::set_gruppe] {
            leer(self.as_mut(), QString::default());
        }
        for null in [Self::set_geaendert, Self::set_zugriff, Self::set_erstellt, Self::set_groesse] {
            null(self.as_mut(), 0.0);
        }
        self.as_mut().set_dateien(0);
        self.as_mut().set_ordner(0);
        self.as_mut().set_unlesbar(0);
        self.as_mut().set_uebersprungen(0);
        self.as_mut().set_misst(true);
        self.as_mut().set_belegt(0.0);
        self.as_mut().set_laufwerk(QString::default());
        self.as_mut().set_details(QString::default());
        self.as_mut().set_modus_zahl(-1);
        self.as_mut().set_gid(-1);
        let darf = pfade.iter().all(|p| nex_core::rechte::darf_aendern(p));
        self.as_mut().set_darf_aendern(darf && !netz::ist_netz(&erster));
        let gruppen: Vec<_> = nex_core::rechte::eigene_gruppen()
            .into_iter()
            .map(|(gid, name)| serde_json::json!({ "gid": gid, "name": name }))
            .collect();
        self.as_mut().set_gruppen(qs(&serde_json::Value::Array(gruppen).to_string()));

        // Laufwerk im Hintergrund: statvfs hängt mit, wenn ein Netzlaufwerk nicht antwortet
        {
            let faden = self.qt_thread();
            let pfad = erster.clone();
            thread::spawn(move || {
                let l = nex_core::laufwerk::von(&pfad).map(|l| {
                    serde_json::json!({
                        "dateisystem": l.dateisystem, "einhaengepunkt": l.einhaengepunkt.to_string_lossy(),
                        "geraet": l.geraet, "gesamt": l.gesamt as f64, "frei": l.frei as f64,
                    })
                    .to_string()
                });
                let _ = faden.queue(move |e| {
                    if e.generation == generation {
                        e.set_laufwerk(qs(&l.unwrap_or_default()));
                    }
                });
            });
        }

        // Angaben und Programm (xdg-mime kann einen Augenblick dauern)
        {
            let faden = self.qt_thread();
            let pfad = erster.clone();
            let mime = (!ist_ordner).then_some(mime);
            let netz = netz::ist_netz(&erster);
            thread::spawn(move || {
                // Das Standardprogramm so, wie „Öffnen mit“ es nennt
                let programm = mime.as_deref().filter(|_| einzeln).and_then(|m| {
                    let u = nex_core::programme::Umgebung::system();
                    nex_core::programme::fuer(m, &u).into_iter().find(|(_, s)| *s).map(|(p, _)| p.name)
                });
                let details = match (&mime, einzeln && !netz) {
                    (Some(m), true) => {
                        let mut z = nex_core::details::lesen(&pfad, m);
                        // Abmessungen von Bildern kann Qt am besten (auch ohne EXIF)
                        if m.starts_with("image/") {
                            let a = crate::ordnermodell::qobject::nex_abmessungen(&qs(&pfad.to_string_lossy())).to_string();
                            if let Some((b, h)) = a.split_once(' ') {
                                z.insert(0, (t!("Abmessungen").into(), tf!("{b} × {h} Pixel", b, h)));
                            }
                        }
                        z
                    }
                    _ => Vec::new(),
                };
                let angaben = eigenschaften::lesen(&pfad).ok();
                let gid = std::fs::symlink_metadata(&pfad).ok().map(|d| std::os::unix::fs::MetadataExt::gid(&d));
                let ergebnis = Einzeln { angaben, programm, details, gid };
                let _ = faden.queue(move |e| e.angaben_uebernehmen(generation, ergebnis));
            });
        }

        // Größe messen, mit Zwischenständen
        let faden = self.qt_thread();
        thread::spawn(move || {
            let zwischen = faden.clone();
            let ende = eigenschaften::messen(&pfade, &abbruch, |u| {
                let _ = zwischen.queue(move |e| e.umfang_uebernehmen(generation, u, false));
            });
            let _ = faden.queue(move |e| e.umfang_uebernehmen(generation, ende, true));
        });
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        if let Some(a) = self.as_mut().rust_mut().abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
    }

    fn angaben_uebernehmen(mut self: Pin<&mut Self>, generation: u64, e: Einzeln) {
        if generation != self.generation {
            return;
        }
        if let Some(p) = e.programm {
            self.as_mut().set_programm(qs(&p));
        }
        if !e.details.is_empty() {
            let liste: Vec<_> = e.details.iter().map(|(k, w)| serde_json::json!([k, w])).collect();
            self.as_mut().set_details(qs(&serde_json::Value::Array(liste).to_string()));
        }
        self.as_mut().set_gid(e.gid.map_or(-1, |g| g as i32));
        let Some(a) = e.angaben else { return };
        self.as_mut().set_modus_zahl(a.modus as i32);
        self.as_mut().set_geaendert(ms(a.geaendert));
        self.as_mut().set_zugriff(ms(a.zugriff));
        self.as_mut().set_erstellt(ms(a.erstellt));
        self.as_mut().set_rechte(qs(&a.rechte));
        self.as_mut().set_modus(qs(&format!("{:o}", a.modus)));
        self.as_mut().set_besitzer(qs(&a.besitzer));
        self.as_mut().set_gruppe(qs(&a.gruppe));
        self.as_mut().set_ziel(qs(&a.ziel.as_deref().map(Path::to_string_lossy).unwrap_or_default()));
    }

    fn umfang_uebernehmen(mut self: Pin<&mut Self>, generation: u64, u: Umfang, fertig: bool) {
        if generation != self.generation {
            return;
        }
        self.as_mut().set_groesse(u.bytes as f64);
        self.as_mut().set_belegt(u.belegt as f64);
        self.as_mut().set_dateien(u.dateien.min(i32::MAX as u64) as i32);
        self.as_mut().set_ordner(u.ordner.min(i32::MAX as u64) as i32);
        self.as_mut().set_unlesbar(u.unlesbar.min(i32::MAX as u64) as i32);
        self.as_mut().set_uebersprungen(u.uebersprungen.min(i32::MAX as u64) as i32);
        if fertig {
            self.as_mut().set_misst(false);
            self.as_mut().rust_mut().abbruch = None;
        }
    }
}
