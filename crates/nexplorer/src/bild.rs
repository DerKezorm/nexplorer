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
        fn nex_bild_bewegt(pfad: &QString) -> bool;
        include!("vorschau.h");
        fn nex_vorschau_vergessen(pfad: &QString);
        fn nex_svg_zeichnen(quelle: &QString, ziel: &QString, kante: i32) -> bool;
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

        /// Ist unter den Bildern ein bewegtes? Schreiben lässt sich nur sein erstes Bild.
        #[qinvokable]
        fn bewegtes(self: &Bildwandler, pfade: &QStringList) -> bool;

        /// Kann Qt die Datei gefahrlos selbst zeichnen (`nex_core::svg`)?
        #[qinvokable]
        fn harmlos(self: &Bildwandler, pfad: &QString) -> bool;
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

/// So startet nexplorer sich selbst, um ein SVG zu zeichnen, das vielleicht nie fertig wird: `<Schalter> Datei Ziel Kante`
const SVG_SCHALTER: &str = "--svg-zeichnen";

/// Der Prozess dazu, ohne Fenster; `None`, wenn das kein solcher Start ist
pub fn svg_prozess() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != SVG_SCHALTER {
        return None;
    }
    let mut text = || args.next().map(|a| QString::from(&*a.to_string_lossy())).unwrap_or_default();
    let (quelle, ziel, kante) = (text(), text(), text().to_string().parse().unwrap_or(0));
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::remove_var("QT_QPA_PLATFORMTHEME");
    std::env::set_var("XDG_CURRENT_DESKTOP", "");
    let _app = cxx_qt_lib::QGuiApplication::new();
    Some(if qobject::nex_svg_zeichnen(&quelle, &ziel, kante) { 0 } else { 1 })
}

/// Für `cpp/vorschau.cpp`: Ist das ein SVG, das ein eigener Prozess zeichnen soll?
///
/// # Safety
/// `pfad` ist ein mit 0 beendeter Text.
#[no_mangle]
pub unsafe extern "C" fn nex_svg_verdaechtig(pfad: *const std::ffi::c_char) -> bool {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: siehe oben
    let pfad = unsafe { std::ffi::CStr::from_ptr(pfad) };
    nex_core::svg::verdaechtig(Path::new(std::ffi::OsStr::from_bytes(pfad.to_bytes())))
}

/// Nimmt Bytes für C++ entgegen
type Nimm = unsafe extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_char, usize);

/// Wie `NexKleinbild` in cpp/system.h
#[repr(C)]
pub struct Kleinbild {
    art: std::ffi::c_int,
    ausrichtung: std::ffi::c_int,
    breite: std::ffi::c_int,
    hoehe: std::ffi::c_int,
    roh: bool,
    groesse: std::ffi::c_longlong,
    zeit: std::ffi::c_longlong,
}

/// Für `cpp/vorschau.cpp`: das kleine Bild aus einem Foto auf einem Netzlaufwerk. Kann hängen, wenn das Laufwerk hängt.
///
/// # Safety
/// `pfad` ist ein mit 0 beendeter Text, `aus` zeigt auf ein `NexKleinbild`, `nimm` verträgt `ziel`.
#[no_mangle]
pub unsafe extern "C" fn nex_kleinbild(pfad: *const std::ffi::c_char, aus: *mut Kleinbild, ziel: *mut std::ffi::c_void, nimm: Nimm) {
    use nex_core::kleinbild::{lesen, Inhalt};
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: siehe oben
    let pfad = Path::new(std::ffi::OsStr::from_bytes(unsafe { std::ffi::CStr::from_ptr(pfad) }.to_bytes()));
    let mut k = Kleinbild { art: 0, ausrichtung: 1, breite: 0, hoehe: 0, roh: false, groesse: 0, zeit: 0 };
    // Scheitert es, fehlt kio-fuse vielleicht nur das Passwort
    let holen = || lesen(pfad).or_else(|| crate::netzwerk::anmeldung_sichern(pfad).then(|| lesen(pfad)).flatten());
    if let Some(g) = nex_core::netz::stueckweise(pfad).then(holen).flatten() {
        (k.groesse, k.zeit) = (g.groesse as i64, g.zeit);
        let daten = match g.inhalt {
            Inhalt::Klein { jpeg, ausrichtung, breite, hoehe, roh } => {
                (k.art, k.ausrichtung, k.breite, k.hoehe, k.roh) = (1, ausrichtung.into(), breite as i32, hoehe as i32, roh);
                jpeg
            }
            Inhalt::Ganz(alles) => {
                k.art = 2;
                alles
            }
            Inhalt::Nichts => {
                k.art = 3;
                Vec::new()
            }
        };
        // SAFETY: siehe oben
        unsafe { nimm(ziel, daten.as_ptr().cast(), daten.len()) };
    }
    // SAFETY: siehe oben
    unsafe { aus.write(k) };
}

/// Für `cpp/vorschau.cpp`: Liegt der Pfad im Netz?
///
/// # Safety
/// `pfad` ist ein mit 0 beendeter Text.
#[no_mangle]
pub unsafe extern "C" fn nex_ist_netz(pfad: *const std::ffi::c_char) -> bool {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: siehe oben
    let pfad = unsafe { std::ffi::CStr::from_ptr(pfad) };
    nex_core::netz::ist_netz(Path::new(std::ffi::OsStr::from_bytes(pfad.to_bytes())))
}

/// Für `cpp/vorschau.cpp`: Schema, Herkunft und Pfad einer Datei unter kio-fuse, durch 0 getrennt
///
/// # Safety
/// Wie `nex_kleinbild`.
#[no_mangle]
pub unsafe extern "C" fn nex_herkunft(pfad: *const std::ffi::c_char, ziel: *mut std::ffi::c_void, nimm: Nimm) {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: siehe oben
    let pfad = Path::new(std::ffi::OsStr::from_bytes(unsafe { std::ffi::CStr::from_ptr(pfad) }.to_bytes()));
    if let Some((schema, herkunft, ort)) = nex_core::netz::herkunft(pfad) {
        let text = format!("{schema}\0{herkunft}\0{ort}");
        // SAFETY: siehe oben
        unsafe { nimm(ziel, text.as_ptr().cast(), text.len()) };
    }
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

    pub fn bewegtes(&self, pfade: &QStringList) -> bool {
        const ENDUNGEN: [&str; 7] = ["gif", "webp", "avif", "avifs", "jxl", "heics", "heifs"];
        pfade
            .iter()
            .filter(|p| Path::new(&p.to_string()).extension().is_some_and(|e| ENDUNGEN.iter().any(|x| e.eq_ignore_ascii_case(x))))
            .any(qobject::nex_bild_bewegt)
    }

    pub fn harmlos(&self, pfad: &QString) -> bool {
        let pfad = pfad.to_string();
        // Im Netz nicht nachsehen: Das hier ruft die Oberfläche, und ein hängendes Laufwerk hielte sie an
        !nex_core::netz::ist_netz(Path::new(&pfad)) && !nex_core::svg::verdaechtig(Path::new(&pfad))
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
