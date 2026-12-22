//! Fragt für den Kern (`nex_core::archivpasswort`) nach dem Passwort eines Archivs. Wer im Hintergrund an ein Archiv geht
//! und auf eine Antwort warten kann, tut das in `fragend`; die Frage steht dann in `Archivpasswort` und erscheint über
//! dem Fenster, das sie auslöste (Archivfrage.qml). Der Kern stellt immer nur eine zur Zeit.

use std::pin::Pin;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nex_core::archivpasswort::{self, Geheim};
use nex_core::t;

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
        #[qml_singleton]
        /// Die Frage, die gerade offen ist (0: keine), und das Fenster, über dem sie erscheint
        #[qproperty(i32, frage_nummer)]
        #[qproperty(i32, frage_fenster)]
        /// Der Name des Archivs
        #[qproperty(QString, frage_name)]
        /// Das eben eingegebene Passwort war falsch
        #[qproperty(bool, frage_falsch)]
        type Archivpasswort = super::ArchivpasswortRust;
    }

    impl cxx_qt::Threading for Archivpasswort {}
    impl cxx_qt::Initialize for Archivpasswort {}

    #[auto_cxx_name]
    extern "RustQt" {
        #[qinvokable]
        fn antworten(self: &Archivpasswort, nummer: i32, passwort: &QString);
        #[qinvokable]
        fn abbrechen(self: &Archivpasswort, nummer: i32);
        /// Lässt sich das als Passwort nehmen? "" oder warum nicht
        #[qinvokable]
        fn pruefen(self: &Archivpasswort, passwort: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct ArchivpasswortRust {
    frage_nummer: i32,
    frage_fenster: i32,
    frage_name: QString,
    frage_falsch: bool,
}

struct Offen {
    nummer: i32,
    fenster: i32,
    name: String,
    falsch: bool,
    /// `Some(None)`: abgebrochen
    antwort: Option<Option<Geheim>>,
}

#[derive(Default)]
struct Zustand {
    anzeige: Option<CxxQtThread<qobject::Archivpasswort>>,
    zuletzt: i32,
    offen: Option<Offen>,
}

static ZUSTAND: (Mutex<Zustand>, Condvar) =
    (Mutex::new(Zustand { anzeige: None, zuletzt: 0, offen: None }), Condvar::new());

fn zustand() -> MutexGuard<'static, Zustand> {
    ZUSTAND.0.lock().unwrap_or_else(|e| e.into_inner())
}

fn anzeigen(z: &Zustand) {
    let Some(anzeige) = &z.anzeige else { return };
    let (nummer, fenster, name, falsch) =
        z.offen.as_ref().map_or((0, 0, String::new(), false), |o| (o.nummer, o.fenster, o.name.clone(), o.falsch));
    let _ = anzeige.queue(move |mut a| {
        // Die Nummer zuletzt: an ihr hängt das Fenster
        if nummer > 0 {
            a.as_mut().set_frage_fenster(fenster);
            a.as_mut().set_frage_name(QString::from(name.as_str()));
            a.as_mut().set_frage_falsch(falsch);
        }
        a.set_frage_nummer(nummer);
    });
}

/// Wartet gerade jemand auf ein Passwort?
pub fn fragt() -> bool {
    zustand().offen.is_some()
}

/// Führt `tun` aus; braucht ein Archiv darin ein Passwort, fragt das Fenster `fenster` (Nummer eines Ordnermodells)
/// danach. Ist `ueberholt`, verschwindet die Frage von selbst; bricht der Mensch sie ab, kommt `abgebrochen` dran.
/// Nicht im Thread der Oberfläche.
pub fn fragend<T>(
    fenster: i32,
    ueberholt: impl Fn() -> bool + 'static,
    abgebrochen: impl Fn() + 'static,
    tun: impl FnOnce() -> T,
) -> T {
    archivpasswort::fragend(
        move |f| {
            let name = f.archiv.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let antwort = warten(fenster, name, f.falsch, &|| f.abgebrochen() || ueberholt())?;
            if antwort.is_none() {
                abgebrochen();
            }
            antwort
        },
        tun,
    )
}

/// `None`: hat sich erledigt; `Some(None)`: der Mensch will nicht
fn warten(fenster: i32, name: String, falsch: bool, erledigt: &dyn Fn() -> bool) -> Option<Option<Geheim>> {
    let mut z = zustand();
    // Ohne Oberfläche antwortet niemand
    z.anzeige.as_ref()?;
    z.zuletzt += 1;
    let nummer = z.zuletzt;
    z.offen = Some(Offen { nummer, fenster, name, falsch, antwort: None });
    anzeigen(&z);
    loop {
        let antwort = z.offen.as_mut().and_then(|o| o.antwort.take());
        if antwort.is_some() || erledigt() {
            z.offen = None;
            anzeigen(&z);
            return antwort;
        }
        z = ZUSTAND.1.wait_timeout(z, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

fn beantworten(nummer: i32, antwort: Option<Geheim>) {
    if let Some(o) = zustand().offen.as_mut().filter(|o| o.nummer == nummer) {
        o.antwort = Some(antwort);
    }
    ZUSTAND.1.notify_all();
}

impl cxx_qt::Initialize for qobject::Archivpasswort {
    fn initialize(self: Pin<&mut Self>) {
        let mut z = zustand();
        z.anzeige = Some(self.qt_thread());
        anzeigen(&z);
    }
}

impl qobject::Archivpasswort {
    pub fn antworten(&self, nummer: i32, passwort: &QString) {
        // Was sich nicht übergeben lässt, sagt `pruefen` schon im Fenster
        if let Some(g) = Geheim::neu(passwort.to_string()) {
            beantworten(nummer, Some(g));
        }
    }

    pub fn abbrechen(&self, nummer: i32) {
        beantworten(nummer, None);
    }

    pub fn pruefen(&self, passwort: &QString) -> QString {
        QString::from(if passwort.is_empty() || Geheim::neu(passwort.to_string()).is_some() {
            ""
        } else {
            t!("Dieses Passwort ist zu lang oder enthält einen Zeilenumbruch.")
        })
    }
}
