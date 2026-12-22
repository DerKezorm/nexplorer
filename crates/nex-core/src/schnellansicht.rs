//! Schnellansicht (Leertaste): Was für eine Ansicht ein Eintrag bekommt und der Text dafür.
//!
//! Die Art folgt dem MIME-Typ; Unbekanntes wird angelesen und als Text gezeigt, wenn es danach aussieht. Gelesen wird
//! höchstens [`GRENZE`] Bytes, damit auch eine riesige Logdatei sofort da ist.

use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Bild,
    Pdf,
    Video,
    Ton,
    Text,
    Markdown,
    /// Text aus Word, PowerPoint, OpenDocument, epub
    Dokument,
    /// Excel, OpenDocument, CSV
    Tabelle,
    Ordner,
    /// Nur Symbol und Eckdaten
    Sonst,
}

impl Art {
    /// Für QML
    pub fn wort(self) -> &'static str {
        match self {
            Art::Bild => "bild",
            Art::Pdf => "pdf",
            Art::Video => "video",
            Art::Ton => "ton",
            Art::Text => "text",
            Art::Markdown => "markdown",
            Art::Dokument => "dokument",
            Art::Tabelle => "tabelle",
            Art::Ordner => "ordner",
            Art::Sonst => "sonst",
        }
    }
}

/// So viel Text wird höchstens gelesen
pub const GRENZE: usize = 512 * 1024;

/// Text, ohne dass der MIME-Typ mit „text/“ beginnt
const TEXTARTIG: &[&str] = &[
    "application/json",
    "application/xml",
    "application/javascript",
    "application/x-shellscript",
    "application/x-yaml",
    "application/yaml",
    "application/toml",
    "application/x-desktop",
    "application/x-subrip",
    "application/sql",
    "application/x-perl",
    "application/x-ruby",
    "application/x-php",
    "application/x-trash",
    "application/x-zerosize",
    "application/x-wine-extension-ini",
    "application/x-ipynb+json",
];

/// Die Art der Ansicht nach MIME-Typ; bei Unbekanntem entscheidet ein Blick in die Datei.
pub fn art(pfad: &Path, mime: &str, ordner: bool) -> Art {
    if ordner {
        return Art::Ordner;
    }
    match mime {
        "text/markdown" => return Art::Markdown,
        "application/pdf" => return Art::Pdf,
        m if m.starts_with("image/") => return Art::Bild,
        m if m.starts_with("video/") => return Art::Video,
        m if m.starts_with("audio/") => return Art::Ton,
        m if m.starts_with("text/") || TEXTARTIG.contains(&m) || m.ends_with("+xml") || m.ends_with("+json") => {
            return Art::Text;
        }
        "application/octet-stream" | "" => {}
        _ => return Art::Sonst,
    }
    match text_lesen(pfad) {
        Some(_) => Art::Text,
        None => Art::Sonst,
    }
}

/// Liest den Anfang als UTF-8-Text; `None`, wenn es kein Text ist (Nullbytes, ungültiges UTF-8). Das zweite Feld
/// sagt, ob abgeschnitten wurde.
pub fn text_lesen(pfad: &Path) -> Option<(String, bool)> {
    let mut puffer = Vec::with_capacity(16 * 1024);
    File::open(pfad).ok()?.take(GRENZE as u64 + 1).read_to_end(&mut puffer).ok()?;
    let abgeschnitten = puffer.len() > GRENZE;
    puffer.truncate(GRENZE);
    if puffer.contains(&0) {
        return None;
    }
    let text = match std::str::from_utf8(&puffer) {
        Ok(t) => t,
        // Am Schnitt darf ein Zeichen halb sein, sonst nirgends
        Err(e) if abgeschnitten && e.error_len().is_none() => std::str::from_utf8(&puffer[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    Some((text.to_string(), abgeschnitten))
}

/// Ab so vielen Bytes gilt eine Zeile als überlang, und so lang werden ihre Stücke
const UEBERLANG: usize = 20_000;
const STUECK: usize = 2_000;

/// Teilt überlange Zeilen (verkleinertes JavaScript, eingebettete Daten) in Stücke, wenn es welche gibt. Als eine
/// Zeile hielten sie das Textfeld sekundenlang auf. Getrennt wird möglichst an einem Leer- oder Satzzeichen.
pub fn lange_zeilen_umbrechen(text: &str) -> Option<String> {
    if !text.split('\n').any(|z| z.len() > UEBERLANG) {
        return None;
    }
    let mut aus = String::with_capacity(text.len() + text.len() / STUECK * 2);
    for (i, mut zeile) in text.split('\n').enumerate() {
        if i > 0 {
            aus.push('\n');
        }
        if zeile.len() > UEBERLANG {
            while zeile.len() > STUECK {
                let grenze = zeile.floor_char_boundary(STUECK);
                let ende = zeile[..grenze]
                    .rfind([' ', '\t', ',', ';', '{', '}', '>'])
                    .filter(|&s| s >= STUECK / 2)
                    .map_or(grenze, |s| s + 1);
                aus.push_str(&zeile[..ende]);
                aus.push('\n');
                zeile = &zeile[ende..];
            }
        }
        aus.push_str(zeile);
    }
    Some(aus)
}

/// Markdown zum Zeigen: statt der Bilder ihr Ersatztext. Fremder Text soll beim Ansehen nichts nachladen, weder aus dem
/// Netz noch von diesem Rechner; relative Bilder fände die Ansicht ohnehin nicht.
pub fn markdown_ohne_bilder(text: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;
    static MUSTER: OnceLock<[Regex; 3]> = OnceLock::new();
    let [bild, marke, rest] = MUSTER.get_or_init(|| {
        [
            // ![Text](Adresse "Titel") und ![Text][Verweis]
            Regex::new(r#"!\[([^\[\]]*)\](?:\([^()]*(?:\([^()]*\)[^()]*)*\)|\[[^\[\]]*\])"#).unwrap(),
            Regex::new(r"(?i)<(?:img|image)\b[^>]*>?").unwrap(),
            // Was jetzt noch wie der Anfang eines Bilds aussieht (![Verweis], Verschachteltes), wird ein Link
            Regex::new(r"!+\[").unwrap(),
        ]
    });
    let text = bild.replace_all(text, "$1");
    // Ein Leerzeichen, damit aus den Teilen links und rechts keine neue Marke entsteht
    let text = marke.replace_all(&text, " ");
    rest.replace_all(&text, "[").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn art_nach_mime_und_inhalt() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("x");
        fs::write(&p, "hallo\nwelt").unwrap();
        assert_eq!(art(&p, "image/jpeg", false), Art::Bild);
        assert_eq!(art(&p, "image/svg+xml", false), Art::Bild);
        assert_eq!(art(&p, "video/mp4", false), Art::Video);
        assert_eq!(art(&p, "audio/flac", false), Art::Ton);
        assert_eq!(art(&p, "application/pdf", false), Art::Pdf);
        assert_eq!(art(&p, "text/markdown", false), Art::Markdown);
        assert_eq!(art(&p, "application/json", false), Art::Text);
        assert_eq!(art(&p, "application/zip", false), Art::Sonst);
        assert_eq!(art(tmp.path(), "inode/directory", true), Art::Ordner);
        // Unbekannt: Text oder nicht entscheidet der Inhalt
        assert_eq!(art(&p, "application/octet-stream", false), Art::Text);
        fs::write(&p, [0x7f, b'E', b'L', b'F', 0, 1]).unwrap();
        assert_eq!(art(&p, "application/octet-stream", false), Art::Sonst);
    }

    #[test]
    fn markdown_verliert_nur_die_bilder() {
        let m = markdown_ohne_bilder;
        assert_eq!(m("# Titel\n\nText [Link](https://x) <b>fett</b>!\n"), "# Titel\n\nText [Link](https://x) <b>fett</b>!\n");
        assert_eq!(m("a ![Foto](http://x/a_(1).png \"T\") b"), "a Foto b");
        assert_eq!(m("[![Bau](http://x/b.svg)](https://y)"), "[Bau](https://y)");
        assert_eq!(m("![x][ref] ![ref]"), "x [ref]");
        assert_eq!(m("<p><IMG\nsrc='http://x'></p>"), "<p> </p>");
        for boese in ["!![](a)[z](http://x)", "<im<img>g src='http://x'>", "!![![a](b)](http://x)", "![a\nb](http://x)", "<img src=http://x"] {
            let aus = m(boese);
            assert!(!aus.contains("![") && !aus.to_lowercase().contains("<img"), "{boese} → {aus}");
        }
    }

    #[test]
    fn ueberlange_zeilen_in_stuecken() {
        // Übliche Texte bleiben, wie sie sind, auch mit langen Absätzen
        assert_eq!(lange_zeilen_umbrechen(&format!("kurz\n{}\n", "wort ".repeat(3000))), None);
        // Ohne Trennstelle hart, aber nie mitten in einem Zeichen („ä“ hat zwei Bytes, davor steht eins)
        let lang = format!("a{}", "ä".repeat(15_000));
        let aus = lange_zeilen_umbrechen(&format!("oben\n{lang}\nunten")).unwrap();
        assert!(aus.starts_with("oben\na") && aus.ends_with("\nunten"));
        assert!(aus.split('\n').all(|z| z.len() <= 2_000));
        assert_eq!(aus.replace('\n', ""), format!("oben{lang}unten"));
        // Sonst hinter einem Satzzeichen
        let json = "{\"name\":\"wert\"},".repeat(3000);
        let aus = lange_zeilen_umbrechen(&json).unwrap();
        assert!(aus.split('\n').all(|z| z.len() <= 2_000 && z.ends_with([',', '}', '{'])));
        assert_eq!(aus.replace('\n', ""), json);
    }

    #[test]
    fn text_bis_zur_grenze() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("lang.log");
        // „ä“ hat zwei Bytes; so liegt eins genau auf dem Schnitt
        let mut inhalt = "a".repeat(GRENZE - 1);
        inhalt.push_str("äbc");
        fs::write(&p, &inhalt).unwrap();
        let (text, abgeschnitten) = text_lesen(&p).unwrap();
        assert!(abgeschnitten);
        assert_eq!(text.len(), GRENZE - 1);
        fs::write(&p, "kurz ü").unwrap();
        assert_eq!(text_lesen(&p), Some(("kurz ü".to_string(), false)));
        fs::write(&p, [b'a', 0xff, b'b']).unwrap();
        assert_eq!(text_lesen(&p), None);
    }
}
