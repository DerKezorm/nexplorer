//! Listen in `~/.config/nexplorer` (Favoriten, Schlagworte, Ansichten …) lesen und schreiben. Ist eine beschädigt, sagt es
//! die Fehlerliste, und beim nächsten Schreiben bleibt sie als `….kaputt` liegen (nex-core konfigdatei.rs).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use nex_core::konfigdatei::{self, Gelesen};
use nex_core::{t, tf};
use serde_json::{Map, Value};

/// Schon gemeldet, damit wiederholtes Lesen nicht jedes Mal eine Zeile bringt
static GEMELDET: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

fn melden(datei: &Path) {
    if GEMELDET.lock().unwrap_or_else(|e| e.into_inner()).insert(datei.to_path_buf()) {
        let name = datei.file_name().unwrap_or_default().to_string_lossy();
        let ordner = datei.parent().unwrap_or(datei).display();
        crate::auftraege::fehler_melden(
            t!("Einstellungen lesen").into(),
            tf!("„{name}“ ist beschädigt und wird nicht benutzt. Bei der nächsten Änderung bleibt die Datei als „{name}.kaputt“ in „{ordner}“ liegen.", name, ordner),
        );
    }
}

/// `None`: Es gibt sie nicht, oder sie ist beschädigt
pub fn liste(datei: &Path) -> Option<Vec<Value>> {
    match konfigdatei::lesen(datei) {
        Gelesen::Da(Value::Array(l)) => Some(l),
        Gelesen::Fehlt => None,
        _ => {
            melden(datei);
            None
        }
    }
}

/// Wie [`liste`], für ein Objekt
pub fn objekt(datei: &Path) -> Option<Map<String, Value>> {
    match konfigdatei::lesen(datei) {
        Gelesen::Da(Value::Object(o)) => Some(o),
        Gelesen::Fehlt => None,
        _ => {
            melden(datei);
            None
        }
    }
}

/// Schreibt über eine Zwischendatei. Geht es nicht (Platte voll), steht noch die alte da.
pub fn sichern(datei: &Path, wert: Value) {
    if let Err(f) = konfigdatei::sichern(datei, &wert) {
        eprintln!("nexplorer: {} lässt sich nicht schreiben ({f})", datei.display());
    }
}
