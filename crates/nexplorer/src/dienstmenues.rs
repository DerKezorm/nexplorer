//! KDEs Dienstmenüs für das Rechtsklickmenü (nex-core/src/dienstmenues.rs): welche Einträge zur Auswahl passen, und
//! sie ausführen. Ausgeführt wird nur, was für genau diese Auswahl auch angeboten würde.

use std::path::PathBuf;

use cxx_qt_lib::{QString, QStringList};
use nex_core::{dienstmenues, hintergrund, t, tf};
use nex_core::programme::Umgebung;
use serde_json::json;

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
        #[qml_singleton]
        type Dienstmenues = super::DienstmenuesRust;

        /// Passende Einträge als JSON [{kennung, name, symbol, untermenue, oben}]: `arten` die MIME-Arten der
        /// Auswahl, `anzahl` wie viele Einträge
        #[qinvokable]
        fn fuer(self: &Dienstmenues, arten: &QStringList, anzahl: i32) -> QString;
        /// Führt einen Eintrag mit den Dateien aus; leer, wenn es geklappt hat, sonst der Fehler
        #[qinvokable]
        fn ausfuehren(self: &Dienstmenues, kennung: &QString, pfade: &QStringList, arten: &QStringList) -> QString;
        /// Kann ein Bild dieser Art Hintergrundbild werden (Plasma da)?
        #[qinvokable]
        fn hintergrund_moeglich(self: &Dienstmenues, art: &QString) -> bool;
        /// Setzt das Bild für „schreibtisch“, „sperrbildschirm“ oder „beides“; leer oder der Fehler
        #[qinvokable]
        fn hintergrund_setzen(self: &Dienstmenues, pfad: &QString, wo: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct DienstmenuesRust;

fn liste(l: &QStringList) -> Vec<String> {
    l.iter().map(|s| s.to_string()).filter(|s| !s.is_empty()).collect()
}

impl qobject::Dienstmenues {
    pub fn fuer(&self, arten: &QStringList, anzahl: i32) -> QString {
        let u = Umgebung::system();
        let aus: Vec<_> = dienstmenues::fuer(&liste(arten), anzahl.max(0) as usize, &u)
            .into_iter()
            .map(|a| json!({ "kennung": a.kennung, "name": a.name, "symbol": a.symbol, "untermenue": a.untermenue, "oben": a.oben }))
            .collect();
        QString::from(serde_json::Value::Array(aus).to_string().as_str())
    }

    pub fn ausfuehren(&self, kennung: &QString, pfade: &QStringList, arten: &QStringList) -> QString {
        let u = Umgebung::system();
        let pfade: Vec<PathBuf> = liste(pfade).into_iter().map(PathBuf::from).collect();
        let kennung = kennung.to_string();
        let Some(a) = dienstmenues::fuer(&liste(arten), pfade.len(), &u).into_iter().find(|a| a.kennung == kennung) else {
            return QString::from(t!("Diese Aktion gibt es für die Auswahl nicht mehr."));
        };
        match dienstmenues::ausfuehren(&a, &pfade) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(tf!("„{}“ ließ sich nicht starten: {e}", a.name, nex_core::dateiop::fehlertext(&e)).as_str()),
        }
    }

    pub fn hintergrund_moeglich(&self, art: &QString) -> bool {
        hintergrund::moeglich(&art.to_string())
    }

    pub fn hintergrund_setzen(&self, pfad: &QString, wo: &QString) -> QString {
        let Some(wo) = hintergrund::Wo::von(&wo.to_string()) else { return QString::from(t!("Unbekanntes Ziel")) };
        QString::from(hintergrund::setzen(std::path::Path::new(&pfad.to_string()), wo).err().unwrap_or_default().as_str())
    }
}
