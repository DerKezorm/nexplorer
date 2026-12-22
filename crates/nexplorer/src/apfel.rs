//! iPhone und iPad am USB-Kabel für die Oberfläche (nex-core/src/apfel.rs): was gerade angesteckt ist, für die
//! Seitenleiste (`Geraete` nimmt es in seine Liste), und das Verbinden Schritt für Schritt mit genau einem Hinweis.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::apfel::{self, Apfel, Ende, Warten, Werkzeuge};
use nex_core::dateiop::Art;
use nex_core::programme;

use crate::auftraege::Arbeit;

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
        /// Wo es gerade steht: "" (nichts zu tun), verbindet, paket, einstecken, weg, entsperren, vertrauen; zu Ende
        /// mit abgelehnt oder keinZugriff
        #[qproperty(QString, schritt)]
        /// Das Paket, das fehlt
        #[qproperty(QString, paket)]
        type Apfelzugang = super::ApfelzugangRust;
    }

    impl cxx_qt::Threading for Apfelzugang {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Verbindet mit dem Gerät (`geraet` aus der Geräteliste); auf dem Gerät kann dabei „Diesem Computer
        /// vertrauen?“ erscheinen, also nur auf einen Klick hin. Danach kommt `offen`, oder `schritt` sagt, woran es liegt.
        #[qinvokable]
        fn verbinden(self: Pin<&mut Apfelzugang>, geraet: &QString);
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Apfelzugang>);

        #[qsignal]
        fn offen(self: Pin<&mut Apfelzugang>, geraet: QString, ort: QString);
    }
}

// ---- Was angesteckt ist ----

#[derive(Clone, PartialEq)]
pub struct Angesteckt {
    pub apfel: Apfel,
    pub name: String,
    /// Der Verweis auf die Dateien, sobald es verbunden ist
    pub ort: Option<PathBuf>,
}

static ANGESTECKT: Mutex<Vec<Angesteckt>> = Mutex::new(Vec::new());

fn zustand() -> MutexGuard<'static, Vec<Angesteckt>> {
    ANGESTECKT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn angesteckt() -> Vec<Angesteckt> {
    zustand().clone()
}

/// Zum Ausprobieren ohne Gerät: ein nachgemachter Ordner statt /sys/bus/usb/devices
fn usb() -> PathBuf {
    std::env::var_os("NEXPLORER_PROBE_USB").map_or_else(|| apfel::USB.into(), PathBuf::from)
}

/// Sieht nach, was angesteckt ist; liest dafür nur ein paar kleine Dateien des Kernels. Gibt zurück, was abgezogen wurde
/// und schon verbunden war (Ort, Name).
pub fn nachsehen() -> Vec<(PathBuf, String)> {
    let da = apfel::erkennen(&usb());
    let mut z = zustand();
    let mut weg = Vec::new();
    z.retain(|a| {
        let bleibt = da.contains(&a.apfel);
        if let Some(ort) = a.ort.as_ref().filter(|_| !bleibt) {
            apfel::verweis_weg(ort);
            weg.push((ort.clone(), a.name.clone()));
        }
        bleibt
    });
    for neu in da {
        if !z.iter().any(|a| a.apfel == neu) {
            z.push(Angesteckt { name: neu.art.to_string(), apfel: neu.clone(), ort: None });
            thread::spawn(move || benennen(&neu));
        }
    }
    weg
}

/// Fragt ein frisch angestecktes Gerät nach seinem Namen (koppelt dabei nicht); ohne Antwort bleibt es beim „iPhone“
fn benennen(geraet: &Apfel) {
    // usbmuxd startet erst mit dem Einstecken
    for _ in 0..5 {
        if !programme::ausfuehrbar("ideviceinfo") {
            return;
        }
        thread::sleep(Duration::from_secs(1));
        if let Some(name) = apfel::name_erfragen(geraet, &Echt) {
            eintragen(geraet, |a| a.name = name);
            return;
        }
    }
}

fn eintragen(geraet: &Apfel, tun: impl FnOnce(&mut Angesteckt)) {
    if let Some(a) = zustand().iter_mut().find(|a| a.apfel == *geraet) {
        tun(a);
    }
}

// ---- Dort wird nur gelesen ----

/// Würde der Auftrag auf einem iPhone oder iPad etwas ändern? Verschieben von dort wird dabei zum Kopieren.
pub fn verboten(arbeit: &mut Arbeit) -> bool {
    let da = |p: &PathBuf| apfel::geschuetzt(p);
    match arbeit {
        Arbeit::Uebertragen { quellen, ziel, art } => {
            if quellen.iter().any(da) {
                *art = Art::Kopieren;
            }
            da(ziel)
        }
        Arbeit::NochEinmal { posten, art } => {
            if posten.iter().any(|p| da(&p.quelle)) {
                *art = Art::Kopieren;
            }
            posten.iter().any(|p| da(&p.ziel))
        }
        Arbeit::Fotonamen(fotos) => fotos.iter().flatten().any(|(vorher, _)| da(vorher)),
        Arbeit::Regeln { ordner, vorschlaege } => da(ordner) || vorschlaege.iter().any(|v| da(&v.ziel.clone().into())),
        Arbeit::Umbenennen { pfad, .. } => da(pfad),
        Arbeit::Bilder { quellen, .. } | Arbeit::Drehen { quellen, .. } => quellen.iter().any(da),
        Arbeit::InNeuenOrdner { quellen, ordner, .. } => da(ordner) || quellen.iter().any(da),
        Arbeit::Serie(paare) => paare.iter().any(|(vorher, _)| da(vorher)),
        Arbeit::Pdf { ziel, .. } | Arbeit::Verknuepfen { ziel, .. } | Arbeit::Importieren { ziel, .. } => da(ziel),
        Arbeit::Angleichen { nach, .. } => da(nach),
        Arbeit::NeuerOrdner { ordner, .. }
        | Arbeit::NeueDatei { ordner, .. }
        | Arbeit::AusAblage { ordner, .. }
        | Arbeit::Packen { ordner, .. }
        | Arbeit::Entpacken { ordner, .. } => da(ordner),
        Arbeit::Herausholen { ziel, .. } => ziel.as_ref().is_some_and(da),
        Arbeit::Wegwerfen(p) | Arbeit::Loeschen(p) | Arbeit::Netzkorb(p) => p.iter().any(da),
        Arbeit::Schlagwort { pfade, .. } | Arbeit::Rechte { pfade, .. } => pfade.iter().any(da),
        Arbeit::Ordnersymbol { ordner, .. } => ordner.iter().any(da),
        // Der Papierkorb liegt hier; umkehren lässt sich nur, was vorher ging
        Arbeit::Korb { .. } | Arbeit::KorbLeeren | Arbeit::Umkehren { .. } | Arbeit::SchlagwortUeberall { .. } => false,
    }
}

// ---- Die Werkzeuge ----

struct Echt;

impl Werkzeuge for Echt {
    fn fehlt(&self) -> Option<&'static str> {
        let da = |p: &str| programme::ausfuehrbar(p) || ["/usr/bin", "/usr/sbin"].iter().any(|o| Path::new(o).join(p).exists());
        if !da("usbmuxd") {
            Some("usbmuxd")
        } else if !da("idevicepair") || !da("idevice_id") {
            Some("libimobiledevice")
        } else if !crate::netzwerk::kio_vorhanden("afc") {
            Some("kio-extras")
        } else {
            (!crate::netzwerk::kio_fuse_da()).then_some("kio-fuse")
        }
    }

    fn angesteckt(&self, geraet: &Apfel) -> bool {
        // Nach dem Wiedereinstecken vielleicht an einem anderen Anschluss
        apfel::erkennen(&usb()).iter().any(|a| a.schluessel() == geraet.schluessel())
    }

    fn rufen(&self, programm: &str, args: &[&str]) -> String {
        apfel::ausgabe(programm, args)
    }

    fn einhaengen(&self, adresse: &str) -> Option<PathBuf> {
        // Was schiefging, sagt hier niemandem etwas, und die Meldung enthielte die Kennung des Geräts
        let ort = crate::netzwerk::kio_fuse(adresse, None, Duration::from_secs(20)).ok()?;
        lesbar(ort.clone()).then_some(ort)
    }
}

/// Lässt sich der Ordner lesen, und ist etwas darin? Mit Zeitgrenze: Dahinter steckt ein Gerät, das hängen kann.
fn lesbar(ort: PathBuf) -> bool {
    let (hin, her) = mpsc::channel();
    thread::spawn(move || {
        let _ = hin.send(std::fs::read_dir(ort).is_ok_and(|mut d| d.next().is_some_and(|e| e.is_ok())));
    });
    her.recv_timeout(Duration::from_secs(15)).unwrap_or(false)
}

// ---- Verbinden ----

#[derive(Default)]
pub struct ApfelzugangRust {
    schritt: QString,
    paket: QString,
    generation: u64,
    abbruch: Option<Arc<AtomicBool>>,
}

fn wort(w: Warten) -> (&'static str, &'static str) {
    match w {
        Warten::Paket(p) => ("paket", p),
        Warten::Einstecken => ("einstecken", ""),
        Warten::Weg => ("weg", ""),
        Warten::Entsperren => ("entsperren", ""),
        Warten::Vertrauen => ("vertrauen", ""),
    }
}

impl qobject::Apfelzugang {
    pub fn verbinden(mut self: Pin<&mut Self>, geraet: &QString) {
        // Nicht `abbrechen`: Das leerte `schritt`, und das Fenster ginge bei „Noch einmal“ kurz zu
        self.as_mut().anhalten();
        let schluessel = geraet.to_string();
        let Some(ziel) = angesteckt().into_iter().find(|a| a.apfel.schluessel() == schluessel) else {
            self.set_schritt(QString::default());
            return;
        };
        let generation = self.generation;
        let abbruch = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().abbruch = Some(abbruch.clone());
        self.as_mut().set_schritt(QString::from("verbindet"));
        let faden = self.qt_thread();
        thread::spawn(move || {
            let mut letzter = None;
            let melder = faden.clone();
            let ende = apfel::verbinden(&ziel.apfel, &Echt, Duration::from_secs(1), &abbruch, &mut |w| {
                if letzter.replace(w) == Some(w) {
                    return;
                }
                let (schritt, paket) = wort(w);
                let _ = melder.queue(move |mut z| {
                    if z.generation == generation {
                        z.as_mut().set_paket(QString::from(paket));
                        z.set_schritt(QString::from(schritt));
                    }
                });
            });
            let ergebnis = match ende {
                None => return,
                Some(Ende::Abgelehnt) => Err("abgelehnt"),
                Some(Ende::KeinZugriff) => Err("keinZugriff"),
                Some(Ende::Verbunden { name, ort }) => {
                    let ablage = apfel::ablage();
                    match ablage.and_then(|a| apfel::verweis(&a, &name, &ort).ok()) {
                        Some(verweis) => {
                            // Unter dem Schlüssel: Nach dem Wiedereinstecken kann der Anschluss ein anderer sein
                            if let Some(a) = zustand().iter_mut().find(|a| a.apfel.schluessel() == schluessel) {
                                a.name = name;
                                a.ort = Some(verweis.clone());
                            }
                            Ok(verweis)
                        }
                        None => Err("keinZugriff"),
                    }
                }
            };
            let _ = faden.queue(move |mut z| {
                if z.generation != generation {
                    return;
                }
                match ergebnis {
                    Ok(ort) => {
                        z.as_mut().set_schritt(QString::default());
                        z.offen(QString::from(schluessel.as_str()), QString::from(ort.to_string_lossy().as_ref()));
                    }
                    Err(warum) => z.set_schritt(QString::from(warum)),
                }
            });
        });
    }

    pub fn abbrechen(mut self: Pin<&mut Self>) {
        self.as_mut().anhalten();
        self.set_schritt(QString::default());
    }

    fn anhalten(mut self: Pin<&mut Self>) {
        let mut s = self.as_mut().rust_mut();
        s.generation += 1;
        if let Some(a) = s.abbruch.take() {
            a.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auf_dem_iphone_aendert_kein_auftrag_etwas() {
        let dort = || PathBuf::from("/run/user/1/kio-fuse-x/afc/y/DCIM/a.jpg");
        let hier = || PathBuf::from("/home/anna/a.jpg");
        for mut a in [
            Arbeit::Loeschen(vec![hier(), dort()]),
            Arbeit::Wegwerfen(vec![dort()]),
            Arbeit::Umbenennen { pfad: dort(), name: "b".into() },
            Arbeit::Serie(vec![(dort(), hier())]),
            Arbeit::Drehen { quellen: vec![dort()], viertel: 1 },
            Arbeit::NeuerOrdner { ordner: dort(), name: "b".into() },
            Arbeit::Schlagwort { pfade: vec![dort()], name: "b".into(), dazu: true },
            Arbeit::Uebertragen { quellen: vec![hier()], ziel: dort(), art: Art::Kopieren },
        ] {
            assert!(verboten(&mut a));
        }
        let mut heraus = Arbeit::Uebertragen { quellen: vec![dort()], ziel: hier(), art: Art::Verschieben };
        assert!(!verboten(&mut heraus));
        assert!(matches!(heraus, Arbeit::Uebertragen { art: Art::Kopieren, .. }), "verschoben wird von dort nie");
        let mut sonst = Arbeit::Uebertragen { quellen: vec![hier()], ziel: hier(), art: Art::Verschieben };
        assert!(!verboten(&mut sonst) && matches!(sonst, Arbeit::Uebertragen { art: Art::Verschieben, .. }));
    }
}
