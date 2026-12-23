//! Bewertung (0 bis 10, halbe Sterne) und Kommentar eines Eintrags für Eigenschaften und Informationsleiste, wie
//! Dolphin sie speichert (nex-core/src/metadaten.rs). Ein Fehler kommt als Text zurück, leer heißt geklappt.

use std::path::Path;

use cxx_qt_lib::QString;
use nex_core::metadaten;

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
        type Metadaten = super::MetadatenRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qinvokable]
        fn bewertung(self: &Metadaten, pfad: &QString) -> i32;
        #[qinvokable]
        fn bewertung_setzen(self: &Metadaten, pfad: &QString, wert: i32) -> QString;
        #[qinvokable]
        fn kommentar(self: &Metadaten, pfad: &QString) -> QString;
        #[qinvokable]
        fn kommentar_setzen(self: &Metadaten, pfad: &QString, text: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct MetadatenRust;

fn fehler(r: std::io::Result<()>) -> QString {
    r.err().map_or_else(QString::default, |e| QString::from(nex_core::dateiop::fehlertext(&e).as_str()))
}

impl qobject::Metadaten {
    pub fn bewertung(&self, pfad: &QString) -> i32 {
        metadaten::bewertung(Path::new(&pfad.to_string())) as i32
    }
    pub fn bewertung_setzen(&self, pfad: &QString, wert: i32) -> QString {
        if nex_core::apfel::geschuetzt(Path::new(&pfad.to_string())) {
            return QString::from(nex_core::sprache::t(nex_core::apfel::NUR_LESEN));
        }
        let r = metadaten::bewertung_setzen(Path::new(&pfad.to_string()), wert.clamp(0, 10) as u8);
        fehler(r)
    }
    pub fn kommentar(&self, pfad: &QString) -> QString {
        QString::from(metadaten::kommentar(Path::new(&pfad.to_string())).as_str())
    }
    pub fn kommentar_setzen(&self, pfad: &QString, text: &QString) -> QString {
        if nex_core::apfel::geschuetzt(Path::new(&pfad.to_string())) {
            return QString::from(nex_core::sprache::t(nex_core::apfel::NUR_LESEN));
        }
        fehler(metadaten::kommentar_setzen(Path::new(&pfad.to_string()), &text.to_string()))
    }
}
