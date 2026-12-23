//! Die Schnellansicht eines Fensters: welche Ansicht ein Eintrag bekommt und, für Text, der Inhalt. Gelesen wird im
//! Hintergrund, damit ein hängendes Netzlaufwerk das Fenster nicht anhält; wer schnell weiterblättert, bekommt nur
//! das Ergebnis des letzten Eintrags. Ein Eintrag aus einem Archiv wird dafür erst herausgeholt.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::archivordner::{self, Zweck};
use nex_core::dateiop::Steuerung;
use nex_core::schnellansicht::{self, Art};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("farben.h");
        /// # Safety
        /// `dokument` muss leben (oder null sein); Farben kommen nur im Oberflächenthread dazu.
        unsafe fn nex_text_faerben(dokument: *mut QObject, name: &QString, mime: &QString, dunkel: bool);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// bild, pdf, video, ton, text, markdown, dokument, tabelle, ordner, sonst; leer, solange es lädt
        #[qproperty(QString, art)]
        /// Der Text (text, markdown, dokument); bei tabelle das JSON aus nex_core::tabelle
        #[qproperty(QString, inhalt)]
        #[qproperty(bool, abgeschnitten)]
        /// Überlange Zeilen sind für die Anzeige umbrochen
        #[qproperty(bool, umbrochen)]
        /// Einträge eines Ordners, -1 unbekannt
        #[qproperty(i32, anzahl)]
        /// file://-Adresse dessen, was zu zeigen ist (bei Einträgen aus Archiven die herausgeholte Datei)
        #[qproperty(QString, adresse)]
        /// Warum es nichts zu sehen gibt, wenn das einen Grund hat (Archiv mit Passwort)
        #[qproperty(QString, hinweis)]
        type Schnellinhalt = super::SchnellinhaltRust;
    }

    impl cxx_qt::Threading for Schnellinhalt {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// `fenster`: die Nummer des Ordnermodells, über dessen Fenster eine Frage nach dem Passwort erscheint
        #[qinvokable]
        fn zeigen(self: Pin<&mut Schnellinhalt>, pfad: &QString, mime: &QString, ordner: bool, fenster: i32);
        /// Liest den Text aus dem gezeigten Bild oder PDF; Antwort über text_gelesen
        #[qinvokable]
        fn text_lesen(self: Pin<&mut Schnellinhalt>, pfad: &QString);
        /// Lässt sich aus einer Datei dieses Namens Text herauslesen?
        #[qinvokable]
        fn text_moeglich(self: &Schnellinhalt, name: &QString) -> bool;
        /// `fehler`: warum es nicht ging; sonst leer
        #[qsignal]
        fn text_gelesen(self: Pin<&mut Schnellinhalt>, text: QString, fehler: QString);
        /// Die Ansicht ist zu
        #[qinvokable]
        fn beenden(self: Pin<&mut Schnellinhalt>);
        /// Färbt Quelltext in einem Textfeld (`textDocument`) im Hintergrund (cpp/farben.cpp)
        #[qinvokable]
        unsafe fn faerben(self: &Schnellinhalt, dokument: *mut QObject, name: &QString, mime: &QString, dunkel: bool);
    }
}

#[derive(Default)]
pub struct SchnellinhaltRust {
    art: QString,
    inhalt: QString,
    abgeschnitten: bool,
    umbrochen: bool,
    anzahl: i32,
    adresse: QString,
    hinweis: QString,
    generation: u64,
    /// Hält das laufende Herausholen aus einem Archiv an, sobald etwas anderes dran ist
    steuerung: Arc<Steuerung>,
    /// Zu diesem Archiv wollte jemand kein Passwort eingeben: nicht bei jeder Datei darin wieder fragen
    abgelehnt: Arc<Mutex<Option<PathBuf>>>,
}

struct Ergebnis {
    art: Art,
    inhalt: String,
    abgeschnitten: bool,
    umbrochen: bool,
    anzahl: i32,
    adresse: String,
}

impl qobject::Schnellinhalt {
    /// # Safety
    /// Siehe `nex_text_faerben`: QML reicht ein lebendes Objekt oder null herein.
    pub unsafe fn faerben(&self, dokument: *mut qobject::QObject, name: &QString, mime: &QString, dunkel: bool) {
        unsafe { qobject::nex_text_faerben(dokument, name, mime, dunkel) }
    }

    pub fn text_moeglich(&self, name: &QString) -> bool {
        nex_core::inhalt::hat_vielleicht_text(&name.to_string())
    }

    pub fn text_lesen(self: Pin<&mut Self>, pfad: &QString) {
        // Bei Einträgen aus Archiven die herausgeholte Datei
        let pfad = nex_core::adresse::aus_uri(&self.adresse.to_string())
            .unwrap_or_else(|| nex_core::eintrag::aus_kennung(&pfad.to_string()));
        let generation = self.generation;
        let faden = self.qt_thread();
        thread::spawn(move || {
            let (text, fehler) = match nex_core::inhalt::herauslesen(&pfad) {
                Ok(t) => (t, String::new()),
                Err(f) => (String::new(), f),
            };
            let _ = faden.queue(move |s: Pin<&mut qobject::Schnellinhalt>| {
                // Inzwischen weitergeblättert
                if s.generation == generation {
                    s.text_gelesen(QString::from(text.as_str()), QString::from(fehler.as_str()));
                }
            });
        });
    }

    pub fn beenden(mut self: Pin<&mut Self>) {
        self.steuerung.abbruch.store(true, Ordering::Relaxed);
        let mut r = self.as_mut().rust_mut();
        r.generation += 1;
        r.abgelehnt = Arc::default();
    }

    pub fn zeigen(mut self: Pin<&mut Self>, pfad: &QString, mime: &QString, ordner: bool, fenster: i32) {
        let generation = self.generation + 1;
        self.steuerung.abbruch.store(true, Ordering::Relaxed);
        let steuerung = Arc::new(Steuerung::default());
        self.as_mut().rust_mut().steuerung = steuerung.clone();
        let abgelehnt = self.abgelehnt.clone();
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().set_hinweis(QString::default());
        self.as_mut().set_art(QString::default());
        self.as_mut().set_inhalt(QString::default());
        self.as_mut().set_abgeschnitten(false);
        self.as_mut().set_anzahl(-1);
        self.as_mut().set_adresse(QString::default());
        let (pfad, mime) = (nex_core::eintrag::aus_kennung(&pfad.to_string()), mime.to_string());
        let faden = self.qt_thread();
        thread::spawn(move || {
            // Aus einem Archiv: ein Ordner wird aus der Liste gezählt, eine Datei erst herausgeholt
            let im_archiv = archivordner::ist_drin(&pfad);
            if im_archiv && ordner {
                let anzahl = archivordner::ordner_lesen(&pfad).map_or(-1, |l| l.len() as i32);
                let ergebnis = Ergebnis { art: Art::Ordner, inhalt: String::new(), abgeschnitten: false, umbrochen: false, anzahl, adresse: String::new() };
                let _ = faden.queue(move |s| s.uebernehmen(generation, ergebnis));
                return;
            }
            let pfad = if im_archiv {
                let archiv = archivordner::zerlegen(&pfad).map(|(a, _)| a);
                let holen = || archivordner::bereitstellen(std::slice::from_ref(&pfad), Zweck::Ansehen, &steuerung, &mut |_| {});
                let geholt = if archiv.is_some() && *abgelehnt.lock().unwrap_or_else(|e| e.into_inner()) == archiv {
                    holen()
                } else {
                    let merken = move || *abgelehnt.lock().unwrap_or_else(|e| e.into_inner()) = archiv.clone();
                    crate::archivpasswort::fragend(fenster, || false, merken, holen)
                };
                match geholt {
                    Ok(mut echt) => echt.pop().unwrap_or(pfad),
                    Err(f) => {
                        let ergebnis = Ergebnis { art: Art::Sonst, inhalt: String::new(), abgeschnitten: false, umbrochen: false, anzahl: -1, adresse: String::new() };
                        let _ = faden.queue(move |mut s| {
                            if s.generation == generation {
                                s.as_mut().set_hinweis(QString::from(f.as_str()));
                            }
                            s.uebernehmen(generation, ergebnis)
                        });
                        return;
                    }
                }
            } else {
                pfad
            };
            let klein = pfad.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            // Tabellen und Dokumente nach dem Namen; was sich nicht lesen lässt, geht den üblichen Weg
            let gelesen = if ordner {
                None
            } else if let Some(t) = nex_core::tabelle::lesen(&pfad, &klein) {
                Some((Art::Tabelle, t.als_json(), t.gekuerzt))
            } else {
                nex_core::inhalt::dokument(&pfad, &klein, schnellansicht::GRENZE).map(|(t, ab)| (Art::Dokument, t, ab))
            };
            let art = gelesen.as_ref().map_or_else(|| schnellansicht::art(&pfad, &mime, ordner), |g| g.0);
            let (inhalt, abgeschnitten) = match art {
                Art::Tabelle | Art::Dokument => gelesen.map(|(_, t, ab)| (t, ab)).unwrap_or_default(),
                Art::Text => schnellansicht::text_lesen(&pfad).unwrap_or_default(),
                Art::Markdown => schnellansicht::text_lesen(&pfad)
                    .map(|(t, ab)| (schnellansicht::markdown_ohne_bilder(&t), ab))
                    .unwrap_or_default(),
                _ => Default::default(),
            };
            let kurz = matches!(art, Art::Text | Art::Markdown).then(|| schnellansicht::lange_zeilen_umbrechen(&inhalt)).flatten();
            let umbrochen = kurz.is_some();
            let inhalt = kurz.unwrap_or(inhalt);
            let anzahl = match art {
                Art::Ordner => std::fs::read_dir(&pfad).map_or(-1, |e| e.count() as i32),
                _ => -1,
            };
            let mut adresse = nex_core::adresse::zu_uri(&pfad);
            // Was beim Zeichnen hängen könnte, zeichnet ein eigener Prozess (cpp/vorschau.cpp)
            if art == Art::Bild && nex_core::svg::verdaechtig(&pfad) {
                let zeit = std::fs::metadata(&pfad).ok().and_then(|m| m.modified().ok());
                let zeit = zeit.and_then(|z| z.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default().as_millis();
                adresse = format!("image://vorschau/svg{zeit}/{}", adresse.trim_start_matches("file://").replace('/', "%2F"));
            }
            let ergebnis = Ergebnis { art, inhalt, abgeschnitten, umbrochen, anzahl, adresse };
            let _ = faden.queue(move |s| s.uebernehmen(generation, ergebnis));
        });
    }

    fn uebernehmen(mut self: Pin<&mut Self>, generation: u64, e: Ergebnis) {
        if generation != self.generation {
            return;
        }
        self.as_mut().set_inhalt(QString::from(e.inhalt.as_str()));
        self.as_mut().set_abgeschnitten(e.abgeschnitten);
        self.as_mut().set_umbrochen(e.umbrochen);
        self.as_mut().set_anzahl(e.anzahl);
        self.as_mut().set_adresse(QString::from(e.adresse.as_str()));
        // Zuletzt: Die Oberfläche wählt danach die Ansicht
        self.as_mut().set_art(QString::from(e.art.wort()));
    }
}
