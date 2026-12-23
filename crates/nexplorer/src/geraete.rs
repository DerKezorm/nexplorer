//! Die Geräte der Seitenleiste für QML (`nex_core::geraete`): gemeinsam für alle Fenster, im Hintergrund beobachtet.
//! Jede Sekunde ein billiger Blick auf Blockgeräte und Einhängungen; nur wenn sich daran etwas ändert, fragt nexplorer
//! `lsblk`. Den freien Platz eingehängter Geräte liest es alle paar Sekunden nach, für den Balken.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::archivpasswort::Geheim;
use nex_core::geraete::{self, Geraet, Zu};
use nex_core::{sprache, t};
use serde_json::json;

use crate::netzwerk::schluessel;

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
        /// Zählt hoch, wenn sich etwas ändert
        #[qproperty(i32, stand)]
        /// Gerätedateien, an denen gerade gearbeitet wird (eingehängt, ausgeworfen), durch Komma getrennt
        #[qproperty(QString, beschaeftigt)]
        type Geraete = super::GeraeteRust;
    }

    impl cxx_qt::Threading for Geraete {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// JSON-Liste: geraet, name, groesse, dateisystem, ort (leer: nicht eingehängt), gesamt, frei, wechselbar,
        /// optisch, system, kennung (bleibt beim Wiedereinstecken), platte, verschlossen, verschluesselt, fotos (es gibt einen Ordner DCIM). Dazu
        /// angesteckte iPhones und iPads mit apfel (iPhone, iPad); verbunden wird dort mit `Apfelzugang`.
        #[qinvokable]
        fn liste(self: &Geraete) -> QString;
        /// Ob es eine Partitionsverwaltung gibt (KDE oder GNOME)
        #[qinvokable]
        fn kann_partitionieren(self: &Geraete) -> bool;
        /// Öffnet die Platte darin; "" bei Erfolg, sonst warum nicht
        #[qinvokable]
        fn partitionieren(self: &Geraete, platte: &QString) -> QString;
        /// Hängt ein; meldet sich mit `eingehaengt` oder `fehler`. Ein verschlossenes entsperrt es dafür mit dem Passwort
        /// aus dem Schlüsselbund; passt keins, kommt `gesperrt`.
        #[qinvokable]
        fn einhaengen(self: Pin<&mut Geraete>, geraet: &QString);
        #[qinvokable]
        fn aushaengen(self: Pin<&mut Geraete>, geraet: &QString);
        /// Aushängen und ausschalten, damit man es abziehen kann
        #[qinvokable]
        fn auswerfen(self: Pin<&mut Geraete>, geraet: &QString);
        /// Entsperrt ein verschlossenes Gerät und hängt es ein; `merken`: danach steht das Passwort im Schlüsselbund.
        /// Meldet sich wie `einhaengen`.
        #[qinvokable]
        fn entsperren(self: Pin<&mut Geraete>, geraet: &QString, passwort: &QString, merken: bool);
        /// Gibt es einen Schlüsselbund, in dem sich Passwörter merken lassen?
        #[qinvokable]
        fn kann_merken(self: &Geraete) -> bool;
        /// Nimmt das Passwort des Geräts aus dem Schlüsselbund
        #[qinvokable]
        fn passwort_vergessen(self: &Geraete, kennung: &QString);
        /// Bittet ein Programm, das das Gerät festhält, sich zu beenden; "" bei Erfolg, sonst warum nicht
        #[qinvokable]
        fn programm_beenden(self: &Geraete, pid: i32) -> QString;
        /// Wer hält das Gerät jetzt fest? (wie bei `blockiert`, zum Nachsehen nach dem Beenden)
        #[qinvokable]
        fn nutzer_von(self: &Geraete, geraet: &QString) -> QString;

        /// Aushängen ging nicht, weil Programme etwas darauf offen haben: JSON-Liste mit pid, programm, was (Pfade),
        /// arbeitetDort
        #[qsignal]
        fn blockiert(self: Pin<&mut Geraete>, geraet: QString, ausgeworfen: bool, nutzer: QString);

        /// Es braucht ein Passwort; `falsch`: das eingegebene passte nicht
        #[qsignal]
        fn gesperrt(self: Pin<&mut Geraete>, geraet: QString, falsch: bool);
        /// Ein iPhone oder iPad wurde abgezogen, das unter `ort` offen war
        #[qsignal]
        fn abgezogen(self: Pin<&mut Geraete>, ort: QString, name: QString);
        /// Liegt der Ordner auf einem iPhone oder iPad? Dort ändert nexplorer nichts.
        #[qinvokable]
        fn nur_lesen(self: &Geraete, ordner: &QString) -> bool;
        #[qsignal]
        fn eingehaengt(self: Pin<&mut Geraete>, geraet: QString, ort: QString);
        #[qsignal]
        fn ausgehaengt(self: Pin<&mut Geraete>, geraet: QString, ausgeworfen: bool);
        #[qsignal]
        fn fehler(self: Pin<&mut Geraete>, geraet: QString, text: QString);
    }
}

pub struct GeraeteRust {
    stand: i32,
    beschaeftigt: QString,
    geraete: Vec<Geraet>,
    beobachtet: AtomicBool,
}

impl Default for GeraeteRust {
    fn default() -> Self {
        Self { stand: 0, beschaeftigt: QString::default(), geraete: Vec::new(), beobachtet: AtomicBool::new(false) }
    }
}

/// So meldet `arbeiten`, dass ein Passwort fehlt oder nicht passt (kein Text für die Oberfläche)
const FEHLT: &str = "\u{1}fehlt";
const FALSCH: &str = "\u{1}falsch";

/// Unter dieser Adresse steht das Passwort eines Laufwerks im Schlüsselbund
fn im_bund(kennung: &str) -> String {
    format!("laufwerk:{kennung}")
}

/// Entsperrt mit dem eingegebenen Passwort, ohne eins mit dem aus dem Schlüsselbund. Passt dieses nicht mehr, fliegt es
/// hinaus, und nexplorer fragt.
fn entsperren(g: &Geraet, eingegeben: Option<(Geheim, bool)>) -> Result<Option<String>, String> {
    let ort = |o: std::path::PathBuf| Some(o.to_string_lossy().into_owned());
    let bund = im_bund(&g.kennung);
    if let Some((passwort, merken)) = eingegeben {
        return match geraete::entsperren(&g.geraet, &passwort) {
            Ok(o) => {
                if merken {
                    let name = if g.name.is_empty() { t!("Verschlüsseltes Laufwerk") } else { &g.name };
                    passwort.lesen(|p| schluessel::merken(&bund, name, p));
                }
                Ok(ort(o))
            }
            Err(Zu::Falsch) => Err(FALSCH.into()),
            Err(Zu::Fehler(f)) => Err(f),
        };
    }
    let Some(passwort) = schluessel::holen(&bund).and_then(Geheim::neu) else { return Err(FEHLT.into()) };
    match geraete::entsperren(&g.geraet, &passwort) {
        Ok(o) => Ok(ort(o)),
        Err(Zu::Falsch) => {
            schluessel::vergessen(&bund);
            Err(FEHLT.into())
        }
        Err(Zu::Fehler(f)) => Err(f),
    }
}

/// Weicht der freie Platz merklich ab (mehr als ein halbes Prozent)? Sonst lohnt kein Neuzeichnen.
fn merklich(alt: &[Geraet], neu: &[Geraet]) -> bool {
    alt.len() != neu.len()
        || alt.iter().zip(neu).any(|(a, b)| {
            a.geraet != b.geraet
                || a.eingehaengt != b.eingehaengt
                || a.name != b.name
                || a.verschlossen != b.verschlossen
                || a.fotos != b.fotos
                || a.gesamt != b.gesamt
                || a.frei.abs_diff(b.frei) * 200 > a.gesamt.max(1)
        })
}

impl qobject::Geraete {
    fn uebernehmen(mut self: Pin<&mut Self>, neu: Vec<Geraet>) {
        if !merklich(&self.geraete, &neu) {
            return;
        }
        self.as_mut().rust_mut().geraete = neu;
        let stand = self.stand + 1;
        self.set_stand(stand);
    }

    /// Beobachtet ab dem ersten Blick auf die Liste
    fn beobachten(&self) {
        if self.beobachtet.swap(true, Ordering::Relaxed) {
            return;
        }
        let faden = self.qt_thread();
        thread::spawn(move || {
            let mut abdruck = String::new();
            let mut platz_gelesen = Instant::now();
            let mut letzte: Vec<Geraet> = Vec::new();
            let mut aepfel = Vec::new();
            loop {
                let weg = crate::apfel::nachsehen();
                let jetzige = crate::apfel::angesteckt();
                if jetzige != aepfel {
                    aepfel = jetzige;
                    let melden = move |mut g: Pin<&mut qobject::Geraete>| {
                        let stand = g.stand + 1;
                        g.as_mut().set_stand(stand);
                        for (ort, name) in weg {
                            g.as_mut().abgezogen(QString::from(ort.to_string_lossy().as_ref()), QString::from(name.as_str()));
                        }
                    };
                    if faden.queue(melden).is_err() {
                        return;
                    }
                }
                let jetzt = geraete::fingerabdruck();
                let neu = if jetzt != abdruck {
                    abdruck = jetzt;
                    Some(geraete::lesen())
                } else if platz_gelesen.elapsed() > Duration::from_secs(5) && letzte.iter().any(|g| g.eingehaengt.is_some()) {
                    // Nur den Platz nachlesen, ohne lsblk
                    platz_gelesen = Instant::now();
                    let mut l = letzte.clone();
                    for g in l.iter_mut() {
                        if let Some((gesamt, frei)) = g.eingehaengt.as_deref().and_then(geraete::platz) {
                            (g.gesamt, g.frei) = (gesamt, frei);
                        }
                    }
                    Some(l)
                } else {
                    None
                };
                if let Some(neu) = neu {
                    letzte = neu.clone();
                    if faden.queue(move |g| g.uebernehmen(neu)).is_err() {
                        return;
                    }
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
    }

    pub fn liste(&self) -> QString {
        self.beobachten();
        let mut werte: Vec<_> = self
            .geraete
            .iter()
            .map(|g| {
                json!({ "geraet": g.geraet, "name": g.name, "groesse": g.groesse as f64, "dateisystem": g.dateisystem,
                        "ort": g.eingehaengt.as_ref().map(|o| o.to_string_lossy().into_owned()).unwrap_or_default(),
                        "gesamt": g.gesamt as f64, "frei": g.frei as f64, "wechselbar": g.wechselbar, "optisch": g.optisch,
                        "system": g.system, "kennung": g.kennung, "platte": g.platte, "fotos": g.fotos,
                        "verschlossen": g.verschlossen, "verschluesselt": !g.container.is_empty() })
            })
            .collect();
        for a in crate::apfel::angesteckt() {
            let schluessel = a.apfel.schluessel();
            werte.push(json!({ "geraet": schluessel, "name": a.name, "apfel": a.apfel.art, "fotos": true, "wechselbar": false,
                               "ort": a.ort.map(|o| o.to_string_lossy().into_owned()).unwrap_or_default(), "kennung": schluessel,
                               "groesse": 0, "gesamt": 0, "frei": 0, "dateisystem": "", "platte": "", "optisch": false, "system": false }));
        }
        QString::from(serde_json::Value::Array(werte).to_string().as_str())
    }

    pub fn nur_lesen(&self, ordner: &QString) -> bool {
        nex_core::apfel::geschuetzt(std::path::Path::new(&ordner.to_string()))
    }

    pub fn kann_partitionieren(&self) -> bool {
        geraete::partitionsprogramm().is_some()
    }

    pub fn partitionieren(&self, platte: &QString) -> QString {
        match geraete::partitionen_bearbeiten(&platte.to_string()) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(nex_core::dateiop::fehlertext(&e).as_str()),
        }
    }

    fn beschaeftigt_setzen(mut self: Pin<&mut Self>, geraet: &str, an: bool) {
        let mut liste: Vec<String> =
            self.beschaeftigt.to_string().split(',').filter(|s| !s.is_empty() && *s != geraet).map(String::from).collect();
        if an {
            liste.push(geraet.to_string());
        }
        self.as_mut().set_beschaeftigt(QString::from(liste.join(",").as_str()));
    }

    /// Führt `tun` im Hintergrund aus (udisks kann auf polkit warten) und liest danach gleich neu
    fn arbeiten(
        mut self: Pin<&mut Self>,
        geraet: &QString,
        tun: impl FnOnce(&str, &[Geraet]) -> Result<Option<String>, String> + Send + 'static,
        fertig: impl FnOnce(Pin<&mut Self>, String, Option<String>) + Send + 'static,
        auswerfen: bool,
    ) {
        let geraet = geraet.to_string();
        if self.beschaeftigt.to_string().split(',').any(|s| s == geraet) {
            return;
        }
        self.as_mut().beschaeftigt_setzen(&geraet, true);
        let alle = self.geraete.clone();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = tun(&geraet, &alle);
            // Belegt: gleich nachsehen, wer (noch mit der alten Liste, da steht der Ort drin)
            let nutzer = match &ergebnis {
                Err(text) if text == sprache::t(geraete::BELEGT) => Some(nutzer_json(&geraete::orte_von(&geraet, &alle))),
                _ => None,
            };
            let neu = geraete::lesen();
            let _ = faden.queue(move |mut g| {
                g.as_mut().beschaeftigt_setzen(&geraet, false);
                g.as_mut().uebernehmen(neu);
                match (ergebnis, nutzer) {
                    (Ok(ort), _) => fertig(g, geraet, ort),
                    (Err(_), Some(nutzer)) => {
                        g.blockiert(QString::from(geraet.as_str()), auswerfen, QString::from(nutzer.as_str()))
                    }
                    (Err(text), None) if text == FEHLT || text == FALSCH => {
                        g.gesperrt(QString::from(geraet.as_str()), text == FALSCH)
                    }
                    (Err(text), None) => g.fehler(QString::from(geraet.as_str()), QString::from(text.as_str())),
                }
            });
        });
    }

    pub fn einhaengen(self: Pin<&mut Self>, geraet: &QString) {
        self.arbeiten(
            geraet,
            |g, alle| match alle.iter().find(|x| x.geraet == g && x.verschlossen) {
                Some(zu) => entsperren(zu, None),
                None => geraete::einhaengen(g).map(|o| Some(o.to_string_lossy().into_owned())),
            },
            |s, g, ort| s.eingehaengt(QString::from(g.as_str()), QString::from(ort.unwrap_or_default().as_str())),
            false,
        );
    }

    pub fn entsperren(self: Pin<&mut Self>, geraet: &QString, passwort: &QString, merken: bool) {
        let passwort = Geheim::neu(passwort.to_string());
        self.arbeiten(
            geraet,
            move |g, alle| {
                let zu = alle.iter().find(|x| x.geraet == g && x.verschlossen);
                let zu = zu.ok_or(t!("Das Gerät ist nicht mehr da."))?;
                // Was als Passwort gar nicht geht, passt auch nicht
                entsperren(zu, Some((passwort.ok_or(FALSCH)?, merken)))
            },
            |s, g, ort| s.eingehaengt(QString::from(g.as_str()), QString::from(ort.unwrap_or_default().as_str())),
            false,
        );
    }

    pub fn kann_merken(&self) -> bool {
        nex_core::programme::ausfuehrbar("secret-tool")
    }

    pub fn passwort_vergessen(&self, kennung: &QString) {
        let bund = im_bund(&kennung.to_string());
        thread::spawn(move || schluessel::vergessen(&bund));
    }

    pub fn aushaengen(self: Pin<&mut Self>, geraet: &QString) {
        self.arbeiten(
            geraet,
            |g, alle| {
                let gefunden = alle.iter().find(|x| x.geraet == g).ok_or(t!("Das Gerät ist nicht mehr da."))?;
                geraete::aushaengen(gefunden).map(|_| None)
            },
            |s, g, _| s.ausgehaengt(QString::from(g.as_str()), false),
            false,
        );
    }

    pub fn programm_beenden(&self, pid: i32) -> QString {
        match nex_core::nutzer::beenden(pid.max(0) as u32) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(nex_core::dateiop::fehlertext(&e).as_str()),
        }
    }

    pub fn nutzer_von(&self, geraet: &QString) -> QString {
        QString::from(nutzer_json(&geraete::orte_von(&geraet.to_string(), &self.geraete)).as_str())
    }

    pub fn auswerfen(self: Pin<&mut Self>, geraet: &QString) {
        self.arbeiten(
            geraet,
            |g, alle| {
                let Some(gefunden) = alle.iter().find(|x| x.geraet == g) else {
                    return Err(t!("Das Gerät ist nicht mehr da.").into());
                };
                geraete::auswerfen(gefunden, alle).map(|_| None)
            },
            |s, g, _| s.ausgehaengt(QString::from(g.as_str()), true),
            true,
        );
    }
}

/// Die Programme, die unter den Orten etwas festhalten, als JSON für QML; nexplorer selbst (eine Vorschau, ein
/// laufender Auftrag) mit `selbst`, es lässt sich nicht von hier beenden
fn nutzer_json(orte: &[std::path::PathBuf]) -> String {
    let eigen = std::process::id();
    let liste: Vec<serde_json::Value> = orte
        .iter()
        .flat_map(|o| nex_core::nutzer::unter(o))
        .map(|n| {
            json!({ "pid": n.pid, "programm": n.programm, "arbeitetDort": n.arbeitet_dort, "selbst": n.pid == eigen,
                    "was": n.was.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>() })
        })
        .collect();
    serde_json::Value::Array(liste).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(frei: u64) -> Geraet {
        Geraet {
            geraet: "/dev/sda1".into(),
            name: "STICK".into(),
            groesse: 1000,
            dateisystem: "vfat".into(),
            eingehaengt: Some("/run/media/m/STICK".into()),
            gesamt: 1000,
            frei,
            wechselbar: true,
            platte: "/dev/sda".into(),
            optisch: false,
            system: false,
            kennung: "1234-ABCD".into(),
            verschlossen: false,
            container: String::new(),
            fotos: false,
        }
    }

    #[test]
    fn nur_merkliche_aenderungen() {
        assert!(!merklich(&[g(500)], &[g(503)]), "ein paar Bytes zeichnen nicht neu");
        assert!(merklich(&[g(500)], &[g(510)]));
        assert!(merklich(&[g(500)], &[]));
        let mut aus = g(500);
        aus.eingehaengt = None;
        assert!(merklich(&[g(500)], &[aus]));
    }
}
