//! SVGs sind kleine Programme: Ein paar Zeilen können beim Zeichnen Stunden brauchen (Verweise auf Verweise, winzige
//! Striche, große Filter), und Qt lässt sich dabei nicht unterbrechen. Was so etwas enthalten könnte, zeichnet ein
//! eigener Prozess mit Zeitgrenze (`cpp/vorschau.cpp`), alles andere wie jedes Bild.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Bis hierhin wird hineingeschaut; Größeres gilt ungelesen als verdächtig
const GRENZE: usize = 512 * 1024;

/// Womit sich viel Arbeit in wenig Text packen lässt; kleingeschrieben
const AUFWENDIG: [&[u8]; 9] =
    [b"<use", b":use", b"!entity", b"filter", b"dash", b"pattern", b"marker", b"image", b"mask"];

/// Ist das (nach dem Inhalt, nicht nach dem Namen) ein SVG, das lange brauchen könnte?
pub fn verdaechtig(pfad: &Path) -> bool {
    // Eine Leitung oder ein Gerät ließe sich hier endlos lesen
    if !std::fs::metadata(pfad).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let Ok(datei) = File::open(pfad) else { return false };
    let mut datei = datei.take(GRENZE as u64 + 1);
    let mut inhalt = vec![0; 64];
    let Ok(n) = datei.read(&mut inhalt) else { return false };
    inhalt.truncate(n);
    if !koennte_svg_sein(&inhalt) {
        return false;
    }
    datei.read_to_end(&mut inhalt).is_err() || aufwendig(&inhalt)
}

/// Gepackt oder Text, der mit „<“ anfängt, auch in UTF-16
fn koennte_svg_sein(anfang: &[u8]) -> bool {
    let text = anfang.strip_prefix(b"\xef\xbb\xbf").unwrap_or(anfang);
    anfang.starts_with(b"\x1f\x8b")
        || anfang.starts_with(b"\xff\xfe")
        || anfang.starts_with(b"\xfe\xff")
        || text.iter().find(|b| !b.is_ascii_whitespace() && **b != 0) == Some(&b'<')
}

fn aufwendig(inhalt: &[u8]) -> bool {
    // Gepackt, in UTF-16 oder riesig: Ohne Mühe ist nicht zu sehen, was darin steht
    if inhalt.len() > GRENZE || inhalt.starts_with(b"\x1f\x8b") || inhalt.contains(&0) {
        return true;
    }
    let klein = inhalt.to_ascii_lowercase();
    // Eine andere Kodierung könnte die Wörter verstecken
    let kodierung = klein.windows(9).position(|w| w == b"encoding=").map(|i| &klein[i + 10..(i + 20).min(klein.len())]);
    let gewohnt = |k: &[u8]| [b"utf-8".as_slice(), b"us-ascii", b"iso-8859-1"].iter().any(|g| k.starts_with(&g[..g.len().min(9)]));
    kodierung.is_some_and(|k| !gewohnt(k)) || AUFWENDIG.iter().any(|wort| klein.windows(wort.len()).any(|w| w == *wort))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn einfache_und_verdaechtige() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("bild");
        let pruefen = |inhalt: &[u8]| {
            std::fs::write(&p, inhalt).unwrap();
            verdaechtig(&p)
        };
        let svg = |innen: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\">{innen}</svg>").into_bytes();
        assert!(!pruefen(&svg("<path d=\"M0 0h9v9z\"/>")));
        assert!(!pruefen(&[b"\xef\xbb\xbf<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".as_slice(), &svg("<g/>")].concat()));
        assert!(!pruefen(&[b"<?xml version='1.0' encoding='ISO-8859-1'?>".as_slice(), &svg("<g/>")].concat()));
        for innen in ["<use href=\"#a\"/>", "<s:use href=\"#a\"/>", "<path stroke-dasharray=\"0.0001\"/>", "<g FILTER=\"url(#a)\"/>"] {
            assert!(pruefen(&svg(innen)), "{innen}");
        }
        assert!(pruefen(b"<!DOCTYPE svg [<!ENTITY a \"x\">]><svg/>"));
        assert!(pruefen(&[b"<?xml version='1.0' encoding='UTF-7'?>".as_slice(), &svg("<g/>")].concat()));
        assert!(pruefen(b"\x1f\x8b\x08irgendwas"));
        assert!(pruefen(&[b"\xff\xfe".to_vec(), svg("").iter().flat_map(|b| [*b, 0]).collect()].concat()));
        assert!(pruefen(&svg(&" ".repeat(GRENZE))));
        // Andere Bilder, auch wenn die Wörter darin stehen
        assert!(!pruefen(b"\x89PNG\r\n\x1a\n<use filter"));
        assert!(!pruefen(b"GIF89a<use"));
        assert!(!pruefen(b""));
        assert!(!verdaechtig(t.path()));
        assert!(!verdaechtig(Path::new("/dev/zero")));
    }
}
