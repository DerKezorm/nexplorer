//! „Dateinamen merken“ für Netzlaufwerke (nex-core/src/namensbuch.rs): Schalter, Einlesen im Hintergrund und der tägliche
//! Blick, ob etwas aufzufrischen ist. Jedes Laufwerk wird höchstens einmal zugleich gelesen.
//!
//! Von selbst geschieht das höchstens einmal am Tag, nur wenn das Laufwerk verbunden ist und der Rechner am Netzteil
//! hängt; zieht man es ab, hört es auf. Wer auf „Namen neu einlesen“ klickt, bekommt es sofort.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nex_core::eintrag::{aus_kennung, kennung};
use nex_core::namensbuch::{akkubetrieb, stand_text, Ablage, Fehler};
use nex_core::verbindung::laufwerk_da;
use serde_json::json;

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
        /// Zählt hoch, wenn sich an einem Schalter, einem Stand oder beim Einlesen etwas ändert
        #[qproperty(i32, stand)]
        type Namen = super::NamenRust;
    }

    impl cxx_qt::Threading for Namen {}
    impl cxx_qt::Initialize for Namen {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Zu einem Netzlaufwerk als JSON: an, ort (wo es zuletzt lag), stand („heute 14:20“ oder leer), anzahl, liest,
        /// gelesen
        #[qinvokable]
        fn angaben(self: &Namen, id: &QString) -> QString;

        /// Schaltet „Dateinamen merken“ ein oder aus; aus löscht, was gemerkt war. `pfad`: wo das Laufwerk gerade liegt,
        /// leer, wenn es nicht verbunden ist (dann wird es nach dem Verbinden eingelesen)
        #[qinvokable]
        fn schalten(self: &Namen, id: &QString, name: &QString, pfad: &QString, an: bool);

        /// Liest die Namen jetzt neu ein
        #[qinvokable]
        fn einlesen(self: &Namen, id: &QString);

        #[qinvokable]
        fn abbrechen(self: &Namen, id: &QString);

        /// Etwas für die Statuszeile
        #[qsignal]
        fn meldung(self: Pin<&mut Namen>, text: QString, fehler: bool);
    }
}

#[derive(Default)]
pub struct NamenRust {
    stand: i32,
}

struct Lauf {
    abbruch: Arc<AtomicBool>,
    gelesen: Arc<AtomicUsize>,
}

static LAEUFE: Mutex<Option<HashMap<String, Lauf>>> = Mutex::new(None);
static ANZEIGE: Mutex<Option<CxxQtThread<qobject::Namen>>> = Mutex::new(None);

fn laeufe<T>(tun: impl FnOnce(&mut HashMap<String, Lauf>) -> T) -> T {
    tun(LAEUFE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Die Oberfläche neu fragen lassen und ihr, wenn es etwas zu sagen gibt, einen Satz geben
fn melden(satz: Option<(String, bool)>) {
    let Some(faden) = ANZEIGE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let _ = faden.queue(move |mut n: Pin<&mut qobject::Namen>| {
        let stand = n.stand() + 1;
        n.as_mut().set_stand(stand);
        if let Some((text, fehler)) = satz {
            n.meldung(QString::from(text.as_str()), fehler);
        }
    });
}

/// Liest im Hintergrund ein, wenn es nicht schon läuft. `von_hand`: jemand wartet darauf
fn starten(id: &str, von_hand: bool) {
    let Some(ablage) = Ablage::meine() else { return };
    let (abbruch, gelesen) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let neu = laeufe(|l| {
        if l.contains_key(id) {
            return false;
        }
        l.insert(id.to_string(), Lauf { abbruch: abbruch.clone(), gelesen: gelesen.clone() });
        true
    });
    if !neu {
        return;
    }
    melden(None);
    let id = id.to_string();
    thread::spawn(move || {
        let (sagen, hoeren) = mpsc::channel();
        let (kennung, ab) = (id.clone(), abbruch.clone());
        thread::spawn(move || {
            let r = ablage.auffrischen(&kennung, &ab, &gelesen);
            let satz = match (&r, ablage.liste().into_iter().find(|l| l.id == kennung)) {
                (Ok(()), Some(l)) => {
                    let zahl = ablage.stand(&kennung).map_or(0, |(_, n)| n);
                    Some((format!("Namen von „{}“ gemerkt: {} Einträge.", l.name, mit_punkten(zahl)), false))
                }
                (Err(Fehler::Grund(g)), Some(l)) => Some((format!("„{}“: {g}", l.name), true)),
                _ => None,
            };
            let _ = sagen.send(satz);
        });
        let satz = loop {
            match hoeren.recv_timeout(Duration::from_secs(1)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !von_hand && akkubetrieb() {
                        abbruch.store(true, Ordering::Relaxed);
                    }
                    melden(None);
                }
                r => break r.ok().flatten(),
            }
        };
        laeufe(|l| l.remove(&id));
        nex_core::speicher::aufraeumen();
        melden(satz.filter(|_| von_hand));
    });
}

fn mit_punkten(n: u32) -> String {
    let ziffern = n.to_string();
    let mut aus = String::new();
    for (i, z) in ziffern.chars().enumerate() {
        if i > 0 && (ziffern.len() - i) % 3 == 0 {
            aus.push('.');
        }
        aus.push(z);
    }
    aus
}

fn aufhoeren(id: &str) {
    laeufe(|l| l.get(id).inspect(|l| l.abbruch.store(true, Ordering::Relaxed)).is_some());
}

/// Ein Netzlaufwerk ist entfernt oder sein Schalter aus: Was gemerkt war, verschwindet
pub fn ausschalten(id: &str) {
    aufhoeren(id);
    if let Some(Err(e)) = Ablage::meine().map(|a| a.ausschalten(id)) {
        melden(Some((format!("Die gemerkten Namen ließen sich nicht löschen: {e}"), true)));
    }
    melden(None);
}

/// Die Angaben eines Netzlaufwerks sind geändert. `woanders`: Es zeigt jetzt auf einen anderen Ordner oder Server
pub fn geaendert(id: &str, name: &str, woanders: bool) {
    let Some(ablage) = Ablage::meine() else { return };
    if !ablage.liste().iter().any(|l| l.id == id) {
        return;
    }
    if woanders {
        aufhoeren(id);
        let _ = ablage.leeren(id);
    }
    let _ = ablage.einschalten(id, name, None);
    melden(None);
}

/// Ein Netzlaufwerk ist verbunden und liegt jetzt hier; hat es noch kein Verzeichnis, wird es eingelesen
pub fn verbunden(id: &str, pfad: &Path) {
    let (id, pfad) = (id.to_string(), pfad.to_path_buf());
    thread::spawn(move || {
        if Ablage::meine().and_then(|a| a.liegt_jetzt(&id, &pfad)) == Some(true) {
            starten(&id, false);
        }
    });
}

/// Vom System eingehängte Laufwerke mit Schalter, die gerade nicht eingehängt sind: Name und Kennung
pub fn fehlende(da: &[PathBuf]) -> Vec<(String, String)> {
    let liste = Ablage::meine().map(|a| a.liste()).unwrap_or_default();
    liste
        .into_iter()
        .filter(|l| l.id.strip_prefix("system:").is_some_and(|p| !da.iter().any(|d| d.to_string_lossy() == p)))
        .map(|l| (l.id, l.name))
        .collect()
}

/// Wo die Laufwerke mit gemerkten Namen zuletzt lagen, und wie sie heißen
pub fn orte() -> Vec<(String, String)> {
    let liste = Ablage::meine().map(|a| a.liste()).unwrap_or_default();
    liste.into_iter().filter_map(|l| l.wurzel().map(|w| (w.to_string_lossy().into_owned(), l.name))).collect()
}

/// Sieht alle Viertelstunde nach, ob etwas an der Reihe ist
fn taeglich() {
    thread::sleep(Duration::from_secs(180));
    loop {
        if let Some(ablage) = Ablage::meine().filter(|_| !akkubetrieb()) {
            for l in ablage.faellig() {
                if l.wurzel().is_some_and(|w| laufwerk_da(&w)) {
                    starten(&l.id, false);
                }
            }
        }
        thread::sleep(Duration::from_secs(900));
    }
}

impl cxx_qt::Initialize for qobject::Namen {
    fn initialize(self: Pin<&mut Self>) {
        *ANZEIGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.qt_thread());
        // Ein Dateidialog ist gleich wieder zu
        static EINMAL: std::sync::Once = std::sync::Once::new();
        if crate::dateiwahl::argumente().is_none() {
            EINMAL.call_once(|| drop(thread::spawn(taeglich)));
        }
    }
}

impl qobject::Namen {
    pub fn angaben(&self, id: &QString) -> QString {
        let id = id.to_string();
        let ablage = Ablage::meine();
        let eintrag = ablage.as_ref().and_then(|a| a.liste().into_iter().find(|l| l.id == id));
        let stand = ablage.as_ref().filter(|_| eintrag.is_some()).and_then(|a| a.stand(&id));
        let gelesen = laeufe(|l| l.get(&id).map(|l| l.gelesen.load(Ordering::Relaxed)));
        let antwort = json!({
            "an": eintrag.is_some(),
            "ort": eintrag.and_then(|l| l.wurzel()).map(|w| kennung(&w)).unwrap_or_default(),
            "stand": stand.map(|(wann, _)| stand_text(wann)).unwrap_or_default(),
            "anzahl": stand.map_or(0, |(_, n)| n),
            "liest": gelesen.is_some(),
            "gelesen": gelesen.unwrap_or(0),
        });
        QString::from(antwort.to_string().as_str())
    }

    pub fn schalten(&self, id: &QString, name: &QString, pfad: &QString, an: bool) {
        let id = id.to_string();
        if !an {
            ausschalten(&id);
            return;
        }
        let pfad = Some(pfad.to_string()).filter(|p| !p.is_empty()).map(|p| aus_kennung(&p));
        let Some(ablage) = Ablage::meine() else { return };
        if let Err(e) = ablage.einschalten(&id, &name.to_string(), pfad.as_deref()) {
            melden(Some((format!("Dateinamen merken geht hier nicht: {e}"), true)));
            return;
        }
        if pfad.is_some() {
            starten(&id, true);
        }
        melden(None);
    }

    pub fn einlesen(&self, id: &QString) {
        starten(&id.to_string(), true);
    }

    pub fn abbrechen(&self, id: &QString) {
        aufhoeren(&id.to_string());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn zahlen_mit_punkten() {
        assert_eq!([0, 999, 1000, 1234567].map(super::mit_punkten), ["0", "999", "1.000", "1.234.567"]);
    }
}
