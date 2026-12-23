//! Vergleichen für das Vergleichsfenster: zwei Dateien oder zwei Ordner, im Hintergrund (nex-core/src/vergleich.rs).
//! Das Ergebnis geht als JSON an QML.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::eintrag::aus_kennung;
use nex_core::t;
use nex_core::vergleich::{self, Dateivergleich, Stand, Zeilenart};
use serde_json::{json, Value};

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
        #[qproperty(QString, links)]
        #[qproperty(QString, rechts)]
        #[qproperty(bool, laeuft)]
        /// Bisher verglichene Einträge (Ordner)
        #[qproperty(i32, gezaehlt)]
        /// JSON: {art: "text", zeilen: [[nrL, textL, nrR, textR, art]], stellen} | {art: "binaer", gleich, ab, links,
        /// rechts} | {art: "ordner", eintraege: [{pfad, ordner, stand, gl, gr, zl, zr, i, nr, nl}], zahlen: {…}}; leer solange es läuft
        #[qproperty(QString, ergebnis)]
        #[qproperty(QString, fehler)]
        type Vergleich = super::VergleichRust;
    }

    impl cxx_qt::Threading for Vergleich {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Zwei Dateien oder zwei Ordner vergleichen
        #[qinvokable]
        fn starten(self: Pin<&mut Vergleich>, links: &QString, rechts: &QString);
        /// Bringt die Einträge mit diesen Nummern (`i`, JSON-Liste) auf die andere Seite, ohne dort etwas zu löschen
        /// (nex-core/src/angleichen.rs). `nr` und `nl` im Ergebnis sagen je Richtung: 1 empfohlen, 0 möglich, -1 nicht.
        #[qinvokable]
        fn angleichen(self: Pin<&mut Vergleich>, nummern: &QString, nach_rechts: bool);
        /// Der Auftrag dazu ist zu Ende (auch abgebrochen)
        #[qsignal]
        fn angeglichen(self: Pin<&mut Vergleich>);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Vergleich>);
    }
}

#[derive(Default)]
pub struct VergleichRust {
    links: QString,
    rechts: QString,
    laeuft: bool,
    gezaehlt: i32,
    ergebnis: QString,
    fehler: QString,
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
    /// Zum Abgleichen: was der Ordnervergleich ergab
    eintraege: Vec<vergleich::Eintrag>,
}

fn ms(t: Option<SystemTime>) -> Value {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(Value::Null, |d| json!(d.as_millis() as f64))
}

fn als_json(v: &Dateivergleich) -> Value {
    match v {
        Dateivergleich::Text { zeilen, stellen } => {
            let art = |a: Zeilenart| match a {
                Zeilenart::Gleich => 0,
                Zeilenart::Geaendert => 1,
                Zeilenart::NurLinks => 2,
                Zeilenart::NurRechts => 3,
            };
            let zeilen: Vec<Value> = zeilen
                .iter()
                .map(|z| {
                    let (nl, tl) = z.links.as_ref().map_or((0, ""), |(n, t)| (*n, t.as_str()));
                    let (nr, tr) = z.rechts.as_ref().map_or((0, ""), |(n, t)| (*n, t.as_str()));
                    json!([nl, tl, nr, tr, art(z.art)])
                })
                .collect();
            json!({ "art": "text", "zeilen": zeilen, "stellen": stellen })
        }
        Dateivergleich::Binaer { gleich, ab, links, rechts } => {
            json!({ "art": "binaer", "gleich": gleich, "ab": ab, "links": *links as f64, "rechts": *rechts as f64 })
        }
    }
}

impl qobject::Vergleich {
    pub fn starten(mut self: Pin<&mut Self>, links: &QString, rechts: &QString) {
        self.as_mut().abbrechen();
        let (l, r) = (aus_kennung(&links.to_string()), aus_kennung(&rechts.to_string()));
        let generation = self.generation + 1;
        let abbruch = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.as_mut().rust_mut();
            s.generation = generation;
            s.abbruch = Some(abbruch.clone());
            s.eintraege = Vec::new();
        }
        self.as_mut().set_links(links.clone());
        self.as_mut().set_rechts(rechts.clone());
        self.as_mut().set_ergebnis(QString::default());
        self.as_mut().set_fehler(QString::default());
        self.as_mut().set_gezaehlt(0);
        self.as_mut().set_laeuft(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ordner = l.is_dir() && r.is_dir();
            let mut gemerkt = Vec::new();
            let ergebnis = if ordner {
                let zaehler = faden.clone();
                let mut melden = move |n: usize| {
                    let _ = zaehler.queue(move |mut v| {
                        if v.generation == generation {
                            v.as_mut().set_gezaehlt(n as i32);
                        }
                    });
                };
                vergleich::ordner(&l, &r, &abbruch, &mut melden).map(|eintraege| {
                    let mut zahlen = [0usize; 5];
                    let liste: Vec<Value> = eintraege
                        .iter()
                        .enumerate()
                        .map(|(i, e)| {
                            let hin = |r| nex_core::angleichen::vorschlag(e, r).map_or(-1, i32::from);
                            let stand = match e.stand {
                                Stand::Gleich => 0,
                                Stand::Anders => 1,
                                Stand::NurLinks => 2,
                                Stand::NurRechts => 3,
                                Stand::Unlesbar => 4,
                            };
                            // Gezählt werden Dateien; Ordner nur, wenn sie allein auf einer Seite stehen
                            if !e.ordner || stand >= 2 {
                                zahlen[stand] += 1;
                            }
                            json!({
                                "i": i, "nr": hin(true), "nl": hin(false),
                                "pfad": nex_core::eintrag::kennung(&e.pfad), "ordner": e.ordner, "stand": stand,
                                "gl": e.groesse.0.map(|g| g as f64), "gr": e.groesse.1.map(|g| g as f64),
                                "zl": ms(e.geaendert.0), "zr": ms(e.geaendert.1),
                                "vl": e.verknuepft.0, "vr": e.verknuepft.1,
                            })
                        })
                        .collect();
                    gemerkt = eintraege;
                    json!({ "art": "ordner", "eintraege": liste,
                            "zahlen": { "gleich": zahlen[0], "anders": zahlen[1], "links": zahlen[2], "rechts": zahlen[3],
                                        "unlesbar": zahlen[4] } })
                })
            } else if l.is_dir() || r.is_dir() {
                Err(t!(
                    "Eine Datei lässt sich nur mit einer Datei vergleichen, ein Ordner nur mit einem Ordner."
                )
                .into())
            } else {
                vergleich::dateien(&l, &r, &abbruch).map(|v| als_json(&v))
            };
            let _ = faden.queue(move |mut v| {
                if v.generation != generation {
                    return;
                }
                v.as_mut().rust_mut().eintraege = gemerkt;
                match ergebnis {
                    Ok(e) => v.as_mut().set_ergebnis(QString::from(e.to_string().as_str())),
                    Err(f) => v.as_mut().set_fehler(QString::from(f.as_str())),
                }
                v.as_mut().set_laeuft(false);
            });
        });
    }

    pub fn angleichen(self: Pin<&mut Self>, nummern: &QString, nach_rechts: bool) {
        let nummern: Vec<usize> = serde_json::from_str(&nummern.to_string()).unwrap_or_default();
        let posten: Vec<_> =
            nummern.iter().filter_map(|i| nex_core::angleichen::posten(self.eintraege.get(*i)?, nach_rechts)).collect();
        if posten.is_empty() {
            return self.angeglichen();
        }
        let (l, r) = (aus_kennung(&self.links.to_string()), aus_kennung(&self.rechts.to_string()));
        let (von, nach) = if nach_rechts { (l, r) } else { (r, l) };
        let faden = self.qt_thread();
        let fertig = Fertig::neu(move |_| {
            let _ = faden.queue(|v| v.angeglichen());
        });
        auftraege::einreihen(Arbeit::Angleichen { von, nach, posten, fertig }, None, false);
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
