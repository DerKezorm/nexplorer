//! Bilder umwandeln (Rechtsklick › Bilder umwandeln …): die Formate und Maße für das Fenster; das Umwandeln selbst
//! läuft als Auftrag (`auftraege.rs`, `nex_core::bildwandel`), die Pixel schreibt Qt (cpp/bild.cpp). Dazu, welche Bilder
//! sich geändert haben, ohne dass man es ihrem Änderungsdatum ansieht (Drehen): Ihre Vorschau muss neu.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{LazyLock, Mutex};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::{QString, QStringList};
use nex_core::bildwandel::{self, Wunsch};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("bild.h");
        fn nex_bild_umwandeln(quelle: &QString, ziel: &QString, format: &QString, breite: i32, hoehe: i32, qualitaet: i32) -> QString;
        fn nex_bild_schreibformate() -> QStringList;
        fn nex_bild_drehen(quelle: &QString, ziel: &QString, format: &QString, viertel: i32) -> QString;
        fn nex_bild_gedreht(quelle: &QString, ziel: &QString, viertel: i32) -> bool;
        include!("vorschau.h");
        fn nex_vorschau_vergessen(pfad: &QString);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Zählt hoch, wenn Bilder gedreht wurden; Anzeigen fragen danach mit `fassung` nach ihrer Datei
        #[qproperty(i32, stand)]
        type Bildwandler = super::BildwandlerRust;
    }

    impl cxx_qt::Threading for Bildwandler {}
    impl cxx_qt::Initialize for Bildwandler {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Die Zielformate, die sich hier schreiben lassen: JSON `[{kennung, name, verlust}]`
        #[qinvokable]
        fn formate(self: &Bildwandler) -> QString;
        /// Ob Metadaten mitgehen können (exiv2)
        #[qinvokable]
        fn metadaten_gehen(self: &Bildwandler) -> bool;
        /// Die Bilder unter den Pfaden (nach der Dateiart)
        #[qinvokable]
        fn bilder_unter(self: &Bildwandler, pfade: &QStringList) -> QStringList;
        /// Für das erste Bild: „4032 × 3024 → 1600 × 1200“ und der neue Name, durch Zeilenumbruch getrennt
        #[qinvokable]
        fn vorschau(self: &Bildwandler, pfad: &QString, wunsch: &QString) -> QString;
        /// Wie oft diese Datei in dieser Sitzung gedreht wurde, für die Adresse ihres Bildes (sonst nähme Qt das alte aus
        /// seinem Speicher). `stand` ist nur dafür da, dass QML bei jeder Änderung neu fragt.
        #[qinvokable]
        fn fassung(self: &Bildwandler, pfad: &QString, stand: i32) -> i32;
    }
}

#[derive(Default)]
pub struct BildwandlerRust {
    stand: i32,
}

#[derive(Default)]
struct Fassungen {
    je_datei: HashMap<PathBuf, i32>,
    anzeige: Option<CxxQtThread<qobject::Bildwandler>>,
}

static FASSUNGEN: LazyLock<Mutex<Fassungen>> = LazyLock::new(Default::default);

fn fassungen() -> std::sync::MutexGuard<'static, Fassungen> {
    FASSUNGEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Diese Dateien zeigen etwas anderes als vorher, auch wenn ihr Änderungsdatum dasselbe ist: Vorschaubilder neu.
/// `nur_bekannte`: nur, was in dieser Sitzung schon einmal gedreht wurde (nach Rückgängig).
pub fn erneuern(pfade: &[PathBuf], nur_bekannte: bool) {
    let mut f = fassungen();
    let mut betroffen: Vec<PathBuf> = pfade.to_vec();
    // Auch unter dem Namen hinter einer Verknüpfung
    betroffen.extend(pfade.iter().filter_map(|p| p.canonicalize().ok()).filter(|p| !pfade.contains(p)));
    betroffen.retain(|p| !nur_bekannte || f.je_datei.contains_key(p));
    if betroffen.is_empty() {
        return;
    }
    for p in betroffen {
        qobject::nex_vorschau_vergessen(&QString::from(p.to_string_lossy().as_ref()));
        *f.je_datei.entry(p).or_default() += 1;
    }
    if let Some(a) = &f.anzeige {
        let _ = a.queue(|mut b| {
            let neu = b.stand + 1;
            b.as_mut().set_stand(neu);
        });
    }
}

/// Qt für `nex_core::drehen`: Pixel gedreht neu schreiben
pub fn drehen(quelle: &Path, ziel: &Path, format: &str, viertel: u8) -> Result<(), String> {
    let q = |p: &Path| QString::from(p.to_string_lossy().as_ref());
    let fehler = qobject::nex_bild_drehen(&q(quelle), &q(ziel), &QString::from(format), viertel.into());
    if fehler.is_empty() { Ok(()) } else { Err(fehler.to_string()) }
}

/// … und nachsehen, ob es stimmt
pub fn gedreht(quelle: &Path, ziel: &Path, viertel: u8) -> bool {
    let q = |p: &Path| QString::from(p.to_string_lossy().as_ref());
    qobject::nex_bild_gedreht(&q(quelle), &q(ziel), viertel.into())
}

impl cxx_qt::Initialize for qobject::Bildwandler {
    fn initialize(self: Pin<&mut Self>) {
        fassungen().anzeige = Some(self.qt_thread());
    }
}

/// Die Formate, die Qt schreiben kann, kleingeschrieben
pub fn schreibbar() -> Vec<String> {
    qobject::nex_bild_schreibformate().iter().map(|f| f.to_string()).collect()
}

/// Breite und Höhe, wie das Bild gezeigt wird
pub fn abmessen(pfad: &Path) -> Option<(u32, u32)> {
    let text = crate::ordnermodell::qobject::nex_abmessungen(&QString::from(pfad.to_string_lossy().as_ref())).to_string();
    let (b, h) = text.split_once(' ')?;
    Some((b.parse().ok()?, h.parse().ok()?))
}

/// Schreibt das Bild über Qt
pub fn wandeln(quelle: &Path, ziel: &Path, format: &str, breite: u32, hoehe: u32, qualitaet: i32) -> Result<(), String> {
    let q = |p: &Path| QString::from(p.to_string_lossy().as_ref());
    let fehler = qobject::nex_bild_umwandeln(&q(quelle), &q(ziel), &QString::from(format), breite as i32, hoehe as i32, qualitaet);
    if fehler.is_empty() { Ok(()) } else { Err(fehler.to_string()) }
}

fn wunsch(text: &QString) -> Wunsch {
    Wunsch::aus_json(&serde_json::from_str(&text.to_string()).unwrap_or_default())
}

impl qobject::Bildwandler {
    pub fn formate(&self) -> QString {
        let da = schreibbar();
        let alle = [("jpeg", "JPEG", true), ("png", "PNG", false), ("webp", "WebP", true), ("avif", "AVIF", true),
                    ("jxl", "JPEG XL", true), ("tiff", "TIFF", false)];
        let liste: Vec<_> = alle
            .iter()
            .filter(|(k, ..)| da.iter().any(|d| d == k))
            .map(|(k, n, v)| serde_json::json!({ "kennung": k, "name": n, "verlust": v }))
            .collect();
        QString::from(serde_json::Value::from(liste).to_string().as_str())
    }

    pub fn fassung(&self, pfad: &QString, _stand: i32) -> i32 {
        fassungen().je_datei.get(Path::new(&pfad.to_string())).copied().unwrap_or(0)
    }

    pub fn metadaten_gehen(&self) -> bool {
        bildwandel::exiv2_da()
    }

    pub fn bilder_unter(&self, pfade: &QStringList) -> QStringList {
        let mut bilder = QStringList::default();
        for p in pfade.iter() {
            let art = crate::ordnermodell::qobject::nex_mime(p, false).to_string();
            if art.lines().nth(3).is_some_and(|m| m.starts_with("image/") && m != "image/svg+xml") {
                bilder.append(p.clone());
            }
        }
        bilder
    }

    pub fn vorschau(&self, pfad: &QString, wunsch_text: &QString) -> QString {
        let pfad = PathBuf::from(pfad.to_string());
        let w = wunsch(wunsch_text);
        let Some((b, h)) = abmessen(&pfad) else { return QString::default() };
        let (nb, nh) = bildwandel::zielmass(b, h, w.groesse, w.vergroessern);
        let format = w.format.clone().unwrap_or_else(|| bildwandel::format_von(&pfad, &schreibbar()));
        let name = bildwandel::zielname(&pfad, &format, &w);
        let name = name.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        QString::from(format!("{b} × {h} → {nb} × {nh}\n{name}").as_str())
    }
}
