//! Der ganze Lucide-Satz (symbole/lucide.txt, erzeugt mit werkzeuge/lucide.mjs) für frei gewählte Ordnersymbole:
//! suchen, und daraus ein Ordnerbild als SVG zeichnen, das wie bei Dolphin über `.directory` am Ordner hängt.
//! Weil es ein gewöhnliches Bild ist, zeigt Dolphin denselben Ordner.

use std::path::PathBuf;
use std::sync::OnceLock;

use cxx_qt_lib::QString;
use nex_core::t;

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
        type Lucide = super::LucideRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// Symbole zu einem Suchtext (englisch oder deutsch), die besten zuerst, als JSON-Liste; leer: alle
        #[qinvokable]
        fn suchen(self: &Lucide, text: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct LucideRust;

impl qobject::Lucide {
    pub fn suchen(&self, text: &QString) -> QString {
        QString::from(serde_json::to_string(&suchen(&text.to_string())).unwrap_or_default().as_str())
    }
}

const SATZ: &str = include_str!("../symbole/lucide.txt");

struct Symbol {
    name: &'static str,
    woerter: &'static str,
    knoten: &'static str,
}

fn satz() -> &'static [Symbol] {
    static S: OnceLock<Vec<Symbol>> = OnceLock::new();
    S.get_or_init(|| {
        SATZ.lines()
            .filter_map(|z| {
                let mut t = z.splitn(3, '\t');
                Some(Symbol { name: t.next()?, woerter: t.next()?, knoten: t.next()? })
            })
            .collect()
    })
}

/// Namen, die zu `text` passen, die besten zuerst: Name beginnt damit, Name enthält es, ein Suchwort beginnt damit.
/// Mehrere Wörter müssen alle passen. Leer: alle.
pub fn suchen(text: &str) -> Vec<&'static str> {
    let woerter: Vec<String> = text.split_whitespace().map(nex_core::suche::falten).collect();
    if woerter.is_empty() {
        return satz().iter().map(|s| s.name).collect();
    }
    let mut treffer: Vec<(u8, &'static str)> = satz()
        .iter()
        .filter_map(|s| {
            let mut rang = 0;
            for w in &woerter {
                let r = if s.name.starts_with(w.as_str()) {
                    0
                } else if s.name.contains(w.as_str()) {
                    1
                } else if s.woerter.split(' ').any(|x| nex_core::suche::falten(x).starts_with(w.as_str())) {
                    2
                } else {
                    return None;
                };
                rang += r;
            }
            Some((rang, s.name))
        })
        .collect();
    treffer.sort();
    treffer.into_iter().map(|(_, n)| n).collect()
}

fn knoten(name: &str) -> Option<&'static str> {
    satz().iter().find(|s| s.name == name).map(|s| s.knoten)
}

/// Eine Farbe #rrggbb, um `anteil` (0 bis 1) dunkler
fn dunkler(farbe: &str, anteil: f32) -> String {
    let wert = |i: usize| u8::from_str_radix(farbe.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    let d = |v: u8| ((v as f32) * (1.0 - anteil)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", d(wert(1)), d(wert(3)), d(wert(5)))
}

fn gueltig(farbe: &str) -> bool {
    farbe.len() == 7 && farbe.starts_with('#') && farbe[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Ein Ordner in `farbe` mit dem Symbol `symbol` (leer: ohne) in `symbolfarbe` (leer: dunkler als der Ordner)
pub fn ordner_svg(symbol: &str, farbe: &str, symbolfarbe: &str) -> Option<String> {
    if !gueltig(farbe) || !(symbolfarbe.is_empty() || gueltig(symbolfarbe)) {
        return None;
    }
    let ruecken = dunkler(farbe, 0.3);
    let motiv = if symbol.is_empty() {
        String::new()
    } else {
        let ton = if symbolfarbe.is_empty() { dunkler(farbe, 0.45) } else { symbolfarbe.to_string() };
        // 24er-Raster von Lucide, mittig auf der Vorderseite (y 18 bis 58)
        format!(
            "<g transform=\"translate(19 25) scale(1.08)\" fill=\"none\" stroke=\"{ton}\" stroke-width=\"2\" \
             stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</g>",
            knoten(symbol)?
        )
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 64 64\">\
         <path d=\"M4 9a3 3 0 0 1 3-3h17.5a3 3 0 0 1 2.1.9L30 10h27a3 3 0 0 1 3 3v8H4z\" fill=\"{ruecken}\"/>\
         <rect x=\"3\" y=\"16\" width=\"58\" height=\"42\" rx=\"3\" fill=\"{farbe}\"/>\
         <rect x=\"3\" y=\"16\" width=\"58\" height=\"1.5\" fill=\"#ffffff\" fill-opacity=\"0.25\"/>{motiv}</svg>"
    ))
}

/// Wo die gezeichneten Ordnerbilder liegen; ein Bild je Kombination, von allen Ordnern geteilt
fn ablage() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join("nexplorer").join("ordnersymbole")
}

/// Legt das Bild ab (falls es das noch nicht gibt) und gibt seinen Pfad für `Icon=`
pub fn ablegen(symbol: &str, farbe: &str, symbolfarbe: &str) -> std::io::Result<PathBuf> {
    let svg = ordner_svg(symbol, farbe, symbolfarbe)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, t!("unbekanntes Symbol oder Farbe")))?;
    let name = format!(
        "{}_{}_{}.svg",
        if symbol.is_empty() { "-" } else { symbol },
        &farbe[1..],
        if symbolfarbe.is_empty() { "-" } else { &symbolfarbe[1..] }
    );
    let ordner = ablage();
    std::fs::create_dir_all(&ordner)?;
    let pfad = ordner.join(name);
    if std::fs::read_to_string(&pfad).ok().as_deref() != Some(svg.as_str()) {
        std::fs::write(&pfad, svg)?;
    }
    Ok(pfad)
}

/// Aus einem `Icon=`-Wert, den nexplorer gezeichnet hat: Symbol, Farbe, Symbolfarbe (leer für „ohne“ und „passend“)
pub fn erkennen(icon: &str) -> Option<(String, String, String)> {
    let pfad = std::path::Path::new(icon);
    if pfad.parent()? != ablage() {
        return None;
    }
    let stamm = pfad.file_stem()?.to_str()?;
    let mut t = stamm.rsplitn(3, '_');
    let (sf, f, s) = (t.next()?, t.next()?, t.next()?);
    let ohne = |x: &str| if x == "-" { String::new() } else { x.to_string() };
    let farbe = |x: &str| if x == "-" { String::new() } else { format!("#{x}") };
    Some((ohne(s), format!("#{f}"), farbe(sf)))
}

/// Base64 für eine data:-Adresse (Vorschau im Dialog, ohne Datei)
pub fn base64(daten: &[u8]) -> String {
    const Z: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = String::with_capacity(daten.len().div_ceil(3) * 4);
    for stueck in daten.chunks(3) {
        let b = [stueck[0], *stueck.get(1).unwrap_or(&0), *stueck.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= stueck.len() {
                aus.push(Z[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                aus.push('=');
            }
        }
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suchen_englisch_und_deutsch() {
        assert!(suchen("").len() > 1500);
        assert_eq!(suchen("music").first(), Some(&"music"));
        assert!(suchen("musik").contains(&"music"));
        assert!(suchen("katze").contains(&"cat"));
        assert!(suchen("Geld").iter().any(|n| n.contains("banknote") || n.contains("wallet")));
        assert!(suchen("gibtesnichtxyz").is_empty());
    }

    #[test]
    fn ordner_zeichnen_und_erkennen() {
        let svg = ordner_svg("music", "#27ae60", "").unwrap();
        assert!(svg.contains("#27ae60") && svg.contains("<path d=\"M9 18V5"));
        assert!(ordner_svg("gibtesnicht", "#27ae60", "").is_none());
        assert!(ordner_svg("music", "rot", "").is_none());
        assert!(ordner_svg("", "#27ae60", "").unwrap().ends_with("/></svg>"));
        let pfad = ablage().join("music_27ae60_ffffff.svg");
        assert_eq!(
            erkennen(pfad.to_str().unwrap()),
            Some(("music".into(), "#27ae60".into(), "#ffffff".into()))
        );
        let ohne = ablage().join("-_27ae60_-.svg");
        assert_eq!(erkennen(ohne.to_str().unwrap()), Some((String::new(), "#27ae60".into(), String::new())));
        assert_eq!(erkennen("/anderswo/music_27ae60_ffffff.svg"), None);
        assert_eq!(erkennen("folder-red"), None);
    }

    #[test]
    fn base64_wie_ueblich() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
