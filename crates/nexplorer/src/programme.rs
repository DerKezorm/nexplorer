//! „Öffnen mit“ für QML: welche Programme die ausgewählten Dateien öffnen, starten, als Standard merken.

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
        type Programme = super::ProgrammeRust;

        /// Programme für diese Dateiarten (MIME-Namen), als JSON [{kennung, name, symbol, standard}]; das übliche
        /// zuerst. Nur, was alle Arten öffnet.
        #[qinvokable]
        fn fuer(self: &Programme, arten: &QStringList) -> QString;
        /// Alle Programme aus dem Menü des Systems, nach Namen, als JSON [{kennung, name, symbol}]
        #[qinvokable]
        fn alle(self: &Programme) -> QString;
        /// Öffnet die Dateien mit dem Programm; leer, wenn es geklappt hat, sonst der Fehler
        #[qinvokable]
        fn starten(self: &Programme, kennung: &QString, pfade: &QStringList) -> QString;
        /// Macht das Programm zum Standard für diese Arten; leer oder der Fehler
        #[qinvokable]
        fn standard_setzen(self: &Programme, kennung: &QString, arten: &QStringList) -> QString;
        /// Öffnet ein Terminal in diesem Ordner; leer oder der Fehler
        #[qinvokable]
        fn terminal(self: &Programme, ordner: &QString) -> QString;
    }
}

use std::path::PathBuf;

use cxx_qt_lib::{QString, QStringList};
use nex_core::programme::{self, Umgebung};
use nex_core::{t, tf};
use serde_json::json;

/// nexplorer selbst steht nicht unter „Öffnen mit“: dafür gibt es „Öffnen“ und „In neuem Fenster öffnen“
const SELBST: &str = "dev.nexapps.nexplorer.desktop";

#[derive(Default)]
pub struct ProgrammeRust;

fn liste(l: &QStringList) -> Vec<String> {
    l.iter().map(|s| s.to_string()).filter(|s| !s.is_empty()).collect()
}

fn programm(kennung: &str, u: &Umgebung) -> Option<programme::Programm> {
    programme::alle(u).into_iter().find(|p| p.kennung == kennung)
}

impl qobject::Programme {
    pub fn fuer(&self, arten: &QStringList) -> QString {
        let u = Umgebung::system();
        let liste: Vec<_> = programme::fuer_alle(&liste(arten), &u)
            .into_iter()
            .filter(|(p, _)| p.kennung != SELBST)
            .map(|(p, standard)| json!({ "kennung": p.kennung, "name": p.name, "symbol": p.symbol, "standard": standard }))
            .collect();
        QString::from(serde_json::Value::Array(liste).to_string().as_str())
    }

    pub fn alle(&self) -> QString {
        let u = Umgebung::system();
        let mut alle: Vec<_> = programme::alle(&u).into_iter().filter(|p| !p.versteckt && p.kennung != SELBST).collect();
        alle.sort_by_key(|p| p.name.to_lowercase());
        alle.dedup_by(|a, b| a.name == b.name && a.exec == b.exec);
        let liste: Vec<_> =
            alle.into_iter().map(|p| json!({ "kennung": p.kennung, "name": p.name, "symbol": p.symbol })).collect();
        QString::from(serde_json::Value::Array(liste).to_string().as_str())
    }

    pub fn terminal(&self, ordner: &QString) -> QString {
        match programme::terminal_oeffnen(&PathBuf::from(ordner.to_string())) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(tf!("Das Terminal ließ sich nicht öffnen: {e}", nex_core::dateiop::fehlertext(&e)).as_str()),
        }
    }

    pub fn starten(&self, kennung: &QString, pfade: &QStringList) -> QString {
        let u = Umgebung::system();
        let Some(p) = programm(&kennung.to_string(), &u) else {
            return QString::from(t!("Das Programm gibt es nicht mehr."));
        };
        let pfade: Vec<PathBuf> = liste(pfade).into_iter().map(PathBuf::from).collect();
        crate::netzwerk::anmeldung_nebenbei(&pfade);
        match programme::starten(&p, &pfade) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(tf!("„{}“ ließ sich nicht starten: {e}", p.name, nex_core::dateiop::fehlertext(&e)).as_str()),
        }
    }

    pub fn standard_setzen(&self, kennung: &QString, arten: &QStringList) -> QString {
        let u = Umgebung::system();
        let kennung = kennung.to_string();
        for art in liste(arten) {
            if let Err(e) = programme::als_standard(&art, &kennung, &u) {
                return QString::from(tf!("Nicht gespeichert: {e}", nex_core::dateiop::fehlertext(&e)).as_str());
            }
        }
        QString::default()
    }
}
