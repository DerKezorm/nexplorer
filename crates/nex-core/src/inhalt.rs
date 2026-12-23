//! Suche im Inhalt (`inhalt:Wort` in `suche.rs`): was in einer Datei steht, so weit es sich ohne Netz lesen lässt.
//!
//! - Textdateien (nach der Endung, bis 8 MB, binäre bleiben draußen) werden bei jeder Suche gelesen.
//! - PDFs liest `pdftotext` (poppler), Office-Dateien (odt, docx, xlsx, pptx, epub …) entpackt `bsdtar`; ihr Text
//!   kommt in einen Zwischenspeicher unter `~/.cache/nexplorer/inhalt/`, je Datei nach Pfad, Größe und Änderungszeit.
//!   Ohne `pdftotext` bleiben PDFs außen vor.
//! - Bilder und gescannte PDFs ohne Textschicht liest die Texterkennung (`tesseract`), aber nur in Ordnern, die man
//!   dafür eingeschaltet hat, und nur im Hintergrund: ein Faden, eine Datei nach der anderen, mit niedrigster Priorität
//!   (`nice`, `ionice`) und einem Rechenkern. Die Suche selbst nimmt nur, was die Erkennung schon fertig hat.
//!
//! Netzlaufwerke liest nichts hier: die Suche fragt gar nicht erst (`ueberall_suchen`), und die Erkennung lässt
//! Ordner im Netz aus.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use crate::begrenzt;
use crate::suche::falten;
use crate::t;

/// Größer wird eine Textdatei nicht gelesen
const TEXT_GRENZE: u64 = 8 * 1024 * 1024;
/// PDFs und Office-Dateien bis zu dieser Größe
const DOKUMENT_GRENZE: u64 = 300 * 1024 * 1024;
/// Bilder für die Texterkennung bis zu dieser Größe
const BILD_GRENZE: u64 = 60 * 1024 * 1024;
/// So viele Seiten liest pdftotext, so viele erkennt die Texterkennung in einem Scan
const PDF_SEITEN: u32 = 500;
const SCAN_SEITEN: u32 = 40;
/// Gelesener Text wird nach so vielen Bytes abgeschnitten
const TEXT_HOECHSTENS: usize = 4 * 1024 * 1024;
/// So viel nimmt nexplorer einem Hilfsprogramm höchstens ab. Ein präpariertes docx von 6 MB packt sich sonst zu 6 GB aus.
const AUSGABE_GRENZE: u64 = 32 * 1024 * 1024;

const TEXTE: &[&str] = &[
    "txt", "text", "md", "markdown", "csv", "tsv", "log", "ini", "conf", "cfg", "tex", "bib", "rtf", "srt", "vtt", "org",
    "rst", "adoc", "asciidoc", "ics", "vcf", "eml", "htm", "xhtml", "nfo", "diff", "patch", "desktop", "env", "properties",
    "gradle", "cmake", "mk", "makefile", "dockerfile", "svg",
];
const CODE: &[&str] = &[
    "rs", "py", "js", "mjs", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cc", "java", "kt", "go", "rb", "php", "sh",
    "bash", "zsh", "fish", "qml", "html", "css", "scss", "json", "toml", "yaml", "yml", "xml", "sql", "lua", "swift", "cs",
    "pl", "r", "m", "vue", "svelte", "dart", "scala", "ex", "exs", "hs", "nix", "ps1", "bat", "vim", "el",
];
/// Bilder, die tesseract (über leptonica) lesen kann
const BILDER: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "gif", "pnm", "pbm", "pgm", "ppm", "jp2"];

/// Woher der Text einer Datei kommt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quelle {
    /// Direkt gelesen
    Text,
    Pdf,
    /// Office, epub: XML aus dem ZIP, mit diesen Mustern für bsdtar
    Office(&'static [&'static str]),
    /// Nur über die Texterkennung
    Bild,
}

/// Was eine Datei nach ihrem (gefalteten) Namen hergibt; `None`: nichts zu lesen
pub fn quelle(klein: &str) -> Option<Quelle> {
    let endung = match klein.rsplit_once('.') {
        Some((stamm, e)) if !stamm.is_empty() => e,
        _ => return matches!(klein, "makefile" | "dockerfile" | "readme" | "license" | "copying").then_some(Quelle::Text),
    };
    Some(match endung {
        "pdf" => Quelle::Pdf,
        "odt" | "ott" | "ods" | "ots" | "odp" | "otp" | "odg" => Quelle::Office(&["content.xml"]),
        "docx" | "docm" | "dotx" => Quelle::Office(&["word/document.xml"]),
        "xlsx" | "xlsm" => Quelle::Office(&["xl/sharedStrings.xml"]),
        "pptx" | "pptm" => Quelle::Office(&["ppt/slides/*.xml"]),
        "epub" => Quelle::Office(&["*.xhtml", "*.html", "*.htm"]),
        e if TEXTE.contains(&e) || CODE.contains(&e) => Quelle::Text,
        e if BILDER.contains(&e) => Quelle::Bild,
        _ => return None,
    })
}

/// Kann eine Datei dieses Namens überhaupt Text hergeben? (Für die Vorauswahl der Suche, ohne Dateisystem.)
pub fn lesbar(klein: &str, ordner: bool) -> bool {
    !ordner && quelle(klein).is_some()
}

// ---- Werkzeuge ----

/// Liegt ein Programm im PATH?
pub fn werkzeug_da(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

fn pdftotext_da() -> bool {
    static DA: OnceLock<bool> = OnceLock::new();
    *DA.get_or_init(|| werkzeug_da("pdftotext"))
}

/// Die Sprachen für tesseract (`deu+eng`, so weit installiert); `None` ohne tesseract
pub fn ocr_sprachen() -> Option<String> {
    static SPRACHEN: OnceLock<Option<String>> = OnceLock::new();
    SPRACHEN
        .get_or_init(|| {
            let aus = Command::new("tesseract").arg("--list-langs").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
            let liste = String::from_utf8_lossy(&aus.stdout).to_string();
            let da: Vec<&str> = liste.lines().map(str::trim).collect();
            let mut s: Vec<&str> = ["deu", "eng"].into_iter().filter(|l| da.contains(l)).collect();
            if s.is_empty() {
                s = da.iter().copied().filter(|l| l.len() == 3 && *l != "osd").take(1).collect();
            }
            (!s.is_empty()).then(|| s.join("+"))
        })
        .clone()
}

/// Führt einen Befehl aus und gibt seine Ausgabe, wenn er gelingt. Hängt er länger als `sekunden` oder schreibt er mehr
/// als `AUSGABE_GRENZE`, wird er beendet.
fn ausfuehren(befehl: &Command, sekunden: u32) -> Option<Vec<u8>> {
    begrenzt::ausgabe(befehl, sekunden, AUSGABE_GRENZE).filter(|a| a.gelungen).map(|a| a.daten)
}

/// Gedrosselt: niedrigste Priorität für Rechnen und Platte, ein Rechenkern
fn gedrosselt(programm: &str) -> Command {
    let mut c = Command::new("nice");
    c.args(["-n", "19"]);
    if werkzeug_da("ionice") {
        c.args(["ionice", "-c", "3"]);
    }
    c.arg(programm).env("OMP_THREAD_LIMIT", "1");
    c
}

// ---- Zwischenspeicher ----

/// Wo die gelesenen Texte liegen
pub fn speicherort() -> PathBuf {
    #[cfg(test)]
    {
        static TEST: OnceLock<tempfile::TempDir> = OnceLock::new();
        TEST.get_or_init(|| tempfile::tempdir().unwrap()).path().to_path_buf()
    }
    #[cfg(not(test))]
    {
        dirs::cache_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join("nexplorer/inhalt")
    }
}

/// Wie der Text in den Zwischenspeicher kam
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Methode {
    Pdf,
    Office,
    /// Texterkennung
    Ocr,
    /// Ein PDF ohne Textschicht, noch nicht erkannt
    OhneText,
}

impl Methode {
    fn wort(self) -> &'static str {
        match self {
            Methode::Pdf => "pdf",
            Methode::Office => "office",
            Methode::Ocr => "ocr",
            Methode::OhneText => "ohnetext",
        }
    }
    fn von(w: &str) -> Option<Methode> {
        [Methode::Pdf, Methode::Office, Methode::Ocr, Methode::OhneText].into_iter().find(|m| m.wort() == w)
    }
}

/// Größe und Änderungszeit, die den Stand einer Datei ausmachen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    pub groesse: u64,
    pub geaendert: u128,
}

impl Stand {
    pub fn von(m: &std::fs::Metadata) -> Stand {
        let geaendert = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        Stand { groesse: m.len(), geaendert }
    }
}

/// Der Dateiname im Zwischenspeicher: zwei unabhängige 64-Bit-Prüfsummen über Pfad, Größe und Zeit
fn schluessel(pfad: &Path, s: Stand) -> String {
    let mut teile = [0u64; 2];
    for (i, t) in teile.iter_mut().enumerate() {
        let mut h = DefaultHasher::new();
        h.write_u64(i as u64 * 0x9e37_79b9_7f4a_7c15);
        h.write(pfad.as_os_str().as_bytes());
        h.write_u64(s.groesse);
        h.write_u128(s.geaendert);
        *t = h.finish();
    }
    format!("{:016x}{:016x}", teile[0], teile[1])
}

/// Was der Zwischenspeicher zu einer Datei hat
pub fn gespeichert(pfad: &Path, s: Stand) -> Option<(Methode, String)> {
    let datei = speicherort().join(schluessel(pfad, s));
    let mut text = String::new();
    std::fs::File::open(datei).ok()?.read_to_string(&mut text).ok()?;
    let (kopf, rest) = text.split_once('\n')?;
    let (ort, inhalt) = rest.split_once('\n').unwrap_or((rest, ""));
    let methode = Methode::von(kopf.strip_prefix("NXI1 ")?)?;
    (ort.as_bytes() == pfad.as_os_str().as_bytes()).then(|| (methode, inhalt.to_string()))
}

pub fn speichern(pfad: &Path, s: Stand, methode: Methode, text: &str) {
    let ort = speicherort();
    if std::fs::create_dir_all(&ort).is_err() {
        return;
    }
    let ziel = ort.join(schluessel(pfad, s));
    let neu = ort.join(format!(".{}.{}", schluessel(pfad, s), std::process::id()));
    let mut inhalt = format!("NXI1 {}\n", methode.wort()).into_bytes();
    inhalt.extend_from_slice(pfad.as_os_str().as_bytes());
    inhalt.push(b'\n');
    inhalt.extend_from_slice(text.as_bytes());
    if std::fs::write(&neu, inhalt).is_ok() && std::fs::rename(&neu, &ziel).is_err() {
        let _ = std::fs::remove_file(&neu);
    }
}

/// Wirft weg, was zu keiner Datei mehr passt (gelöscht, geändert, umbenannt). Netzlaufwerke bleiben unangetastet.
/// Gibt zurück, wie viele Einträge gingen.
pub fn aufraeumen() -> usize {
    let netz = crate::suche::nicht_durchsuchen();
    let Ok(liste) = std::fs::read_dir(speicherort()) else { return 0 };
    let mut weg = 0;
    for e in liste.flatten() {
        let datei = e.path();
        let name = e.file_name();
        let mut kopf = [0u8; 4096];
        let n = std::fs::File::open(&datei).and_then(|mut f| f.read(&mut kopf)).unwrap_or(0);
        let zeilen: Vec<&[u8]> = kopf[..n].splitn(3, |b| *b == b'\n').collect();
        let Some(ort) = zeilen.get(1).map(|o| Path::new(std::ffi::OsStr::from_bytes(o))) else {
            // Halb geschrieben und liegen geblieben
            let alt = e.metadata().and_then(|m| m.modified()).is_ok_and(|z| z.elapsed().unwrap_or_default().as_secs() > 3600);
            if name.as_bytes().starts_with(b".") && alt {
                let _ = std::fs::remove_dir_all(&datei).or_else(|_| std::fs::remove_file(&datei));
            }
            continue;
        };
        if netz.iter().any(|n| ort.starts_with(n)) {
            continue;
        }
        let passt = std::fs::metadata(ort).is_ok_and(|m| schluessel(ort, Stand::von(&m)).as_bytes() == name.as_bytes());
        if !passt && std::fs::remove_file(&datei).is_ok() {
            weg += 1;
        }
    }
    weg
}

// ---- Lesen ----

/// Liest eine Textdatei; `None`, wenn sie binär aussieht
fn textdatei(pfad: &Path) -> Option<String> {
    let mut f = begrenzt::oeffnen(pfad).ok()?;
    let mut daten = Vec::new();
    f.by_ref().take(TEXT_HOECHSTENS as u64).read_to_end(&mut daten).ok()?;
    if daten[..daten.len().min(8192)].contains(&0) {
        return None;
    }
    Some(String::from_utf8(daten).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn pdf_text(pfad: &Path) -> Option<String> {
    let mut c = Command::new("pdftotext");
    c.args(["-q", "-enc", "UTF-8", "-l", &PDF_SEITEN.to_string()]).arg(pfad).arg("-");
    // Bei mehr Text zählt der Anfang
    let aus = begrenzt::ausgabe(&c, 60, AUSGABE_GRENZE).filter(|a| a.gelungen || a.daten.len() as u64 == AUSGABE_GRENZE)?;
    let mut t = String::from_utf8_lossy(&aus.daten).into_owned();
    t.truncate(t.floor_char_boundary(TEXT_HOECHSTENS));
    Some(t)
}

/// Hat ein PDF eine Textschicht? Weniger als ein paar Buchstaben je Seite zählen nicht.
fn hat_text(t: &str) -> bool {
    t.chars().filter(|c| c.is_alphanumeric()).count() >= 20
}

/// Der Text eines Office-Dokuments oder epubs für die Schnellansicht, ohne Zwischenspeicher; `None` bei anderem und wenn
/// nichts zu lesen ist. Das zweite Feld sagt, ob gekürzt wurde.
pub fn dokument(pfad: &Path, klein: &str, grenze: usize) -> Option<(String, bool)> {
    let Quelle::Office(muster) = quelle(klein)? else { return None };
    if !std::fs::metadata(pfad).is_ok_and(|m| m.is_file() && m.len() <= DOKUMENT_GRENZE) {
        return None;
    }
    let mut t = office_text(pfad, muster).filter(|t| !t.trim().is_empty())?;
    let gekuerzt = t.len() > grenze;
    t.truncate(t.floor_char_boundary(grenze));
    Some((t, gekuerzt))
}

/// Text aus den XML-Dateien in einem ZIP (Office, epub)
fn office_text(pfad: &Path, muster: &[&str]) -> Option<String> {
    // bsdtar meldet einen Fehler, wenn ein Muster nichts findet (epub ohne .htm): die Ausgabe zählt trotzdem
    let mut c = Command::new("bsdtar");
    c.arg("-xOf").arg(pfad).args(muster);
    let aus = begrenzt::ausgabe(&c, 30, AUSGABE_GRENZE)?;
    if aus.daten.is_empty() {
        return None;
    }
    let xml = String::from_utf8_lossy(&aus.daten);
    let mut t = xml_text(&xml);
    t.truncate(t.floor_char_boundary(TEXT_HOECHSTENS));
    Some(t)
}

/// Der Text aus XML: Absätze, Zellen und Zeilen werden zu Zeilenumbrüchen, Tabulatoren zu Leerzeichen, alle anderen
/// Marken fallen weg (Word teilt Wörter auf mehrere Marken auf). Was in `<style>` und `<script>` steht, zählt nicht, bei Word
/// auch keine Feldbefehle, kein gelöschter Text der Änderungsverfolgung und kein Ersatz für ältere Programme (doppelt).
pub fn xml_text(xml: &str) -> String {
    const ABSATZ: [&str; 13] = ["p", "h", "si", "table-cell", "tc", "td", "th", "tr", "li", "div", "title", "h1", "h2"];
    const LUECKE: [&str; 5] = ["tab", "br", "s", "line-break", "cr"];
    let mut aus = String::with_capacity(xml.len() / 2);
    let mut rest = xml;
    let mut stumm: Option<&str> = None;
    while let Some(i) = rest.find('<') {
        if stumm.is_none() {
            entitaeten(&rest[..i], &mut aus);
        }
        let Some(j) = rest[i..].find('>') else { break };
        let marke = &rest[i + 1..i + j];
        rest = &rest[i + j + 1..];
        let zu = marke.starts_with('/');
        let name = marke.trim_start_matches('/').split([' ', '/', '\t', '\n']).next().unwrap_or("");
        let lokal = name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase();
        if let Some(s) = stumm {
            if zu && lokal == s {
                stumm = None;
            }
            continue;
        }
        const STUMM: [&str; 5] = ["style", "script", "instrtext", "deltext", "fallback"];
        if let Some(s) = STUMM.iter().find(|s| **s == lokal).filter(|_| !zu && !marke.ends_with('/')) {
            stumm = Some(s);
        } else if zu && ABSATZ.contains(&lokal.as_str()) {
            aus.push('\n');
        } else if LUECKE.contains(&lokal.as_str()) && !zu {
            aus.push(' ');
        }
    }
    if stumm.is_none() {
        entitaeten(rest, &mut aus);
    }
    aus
}

pub(crate) fn entitaeten(text: &str, aus: &mut String) {
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        aus.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest[..rest.len().min(12)].find(';') else {
            aus.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..j];
        let zeichen = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match zeichen {
            Some(c) => {
                aus.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                aus.push('&');
                rest = &rest[1..];
            }
        }
    }
    aus.push_str(rest);
}

/// Der Text einer Datei für die Suche: direkt, aus dem Zwischenspeicher oder (PDF, Office) frisch gelesen und
/// gespeichert. Bilder und PDFs ohne Textschicht nur, wenn die Texterkennung sie schon hat. Der Pfad darf nicht im
/// Netz liegen.
pub fn text(pfad: &Path, klein: &str, m: &std::fs::Metadata) -> Option<String> {
    let quelle = quelle(klein)?;
    if !m.is_file() {
        return None;
    }
    let s = Stand::von(m);
    match quelle {
        Quelle::Text if m.len() <= TEXT_GRENZE => textdatei(pfad),
        Quelle::Text => None,
        Quelle::Bild => match gespeichert(pfad, s) {
            Some((Methode::Ocr, t)) => Some(t),
            _ => None,
        },
        Quelle::Pdf | Quelle::Office(_) if m.len() > DOKUMENT_GRENZE => None,
        Quelle::Pdf => match gespeichert(pfad, s) {
            Some((Methode::OhneText, _)) => None,
            Some((_, t)) => Some(t),
            None if pdftotext_da() => {
                let t = pdf_text(pfad)?;
                if hat_text(&t) {
                    speichern(pfad, s, Methode::Pdf, &t);
                    Some(t)
                } else {
                    speichern(pfad, s, Methode::OhneText, "");
                    None
                }
            }
            None => None,
        },
        Quelle::Office(muster) => match gespeichert(pfad, s) {
            Some((_, t)) => Some(t),
            None => {
                let t = office_text(pfad, muster).unwrap_or_default();
                speichern(pfad, s, Methode::Office, &t);
                Some(t)
            }
        },
    }
}

// ---- Finden ----

/// Ein Suchbegriff für den Inhalt: seine Wörter, je in allen Schreibweisen, gefaltet. „Müller“ findet „Mueller“ und
/// „Müller“, „Mueller“ ebenso.
#[derive(Clone, Debug, PartialEq)]
pub struct Begriff {
    woerter: Vec<Vec<String>>,
}

impl Begriff {
    /// Aus dem Wert von `inhalt:`, wie er dasteht
    pub fn neu(wert: &str) -> Begriff {
        let woerter = wert
            .split_whitespace()
            .map(|w| {
                let mut formen = crate::suche::schreibweisen(&falten(w));
                let lang: String = w
                    .chars()
                    .flat_map(char::to_lowercase)
                    .map(|c| match c {
                        'ä' => "ae".to_string(),
                        'ö' => "oe".to_string(),
                        'ü' => "ue".to_string(),
                        c => c.to_string(),
                    })
                    .collect();
                let lang = falten(&lang);
                if !formen.contains(&lang) {
                    formen.push(lang);
                }
                formen
            })
            .collect();
        Begriff { woerter }
    }

    fn stelle(&self, formen: &[String], klein: &str) -> Option<(usize, usize)> {
        formen.iter().find_map(|f| klein.find(f.as_str()).map(|i| (i, f.len())))
    }

    /// Stehen alle Wörter im (gefalteten) Text?
    pub fn passt(&self, klein: &str) -> bool {
        !self.woerter.is_empty() && self.woerter.iter().all(|w| self.stelle(w, klein).is_some())
    }

    /// Eine Zeile aus `text` mit dem ersten Wort, gekürzt um die Fundstelle herum
    pub fn ausschnitt(&self, text: &str) -> Option<String> {
        let erstes = self.woerter.first()?;
        for zeile in text.lines() {
            let klein = falten(zeile);
            let Some((i, laenge)) = self.stelle(erstes, &klein) else { continue };
            // Gefaltet und ungefaltet haben fast überall gleich viele Zeichen: die Stelle in Zeichen genügt
            let vor = klein[..i].chars().count();
            let wort = klein[i..i + laenge].chars().count();
            let zeichen: Vec<char> = zeile.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            let anfang = vor.saturating_sub(50).min(zeichen.len());
            let ende = (vor + wort + 70).min(zeichen.len());
            let mut s: String = zeichen[anfang..ende].iter().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            if anfang > 0 {
                s.insert(0, '…');
            }
            if ende < zeichen.len() {
                s.push('…');
            }
            return Some(s);
        }
        None
    }
}

/// Prüft die Inhaltsregeln an einer Datei: `alle` müssen passen oder (mit `modus:oder`) eine. Gibt bei einem Treffer
/// einen Ausschnitt mit der Fundstelle (leer, wenn sich keiner bilden lässt).
pub fn pruefen(pfad: &Path, m: &std::fs::Metadata, begriffe: &[Begriff], alle: bool) -> Option<String> {
    let klein = falten(&pfad.file_name()?.to_string_lossy());
    let text = text(pfad, &klein, m)?;
    let gefaltet = falten(&text);
    let mut erster = None;
    for b in begriffe {
        if b.passt(&gefaltet) {
            erster.get_or_insert(b);
            if !alle {
                break;
            }
        } else if alle {
            return None;
        }
    }
    let b = erster?;
    Some(b.ausschnitt(&text).unwrap_or_default())
}

// ---- Texterkennung im Hintergrund ----

/// Text eines Bildes über tesseract, gedrosselt
fn ocr_bild(pfad: &Path, sprachen: &str) -> Option<String> {
    let mut c = gedrosselt("tesseract");
    c.arg(pfad).args(["stdout", "-l", sprachen]);
    ausfuehren(&c, 600).map(|t| String::from_utf8_lossy(&t).into_owned())
}

/// Text eines gescannten PDFs: Seiten als Bilder (pdftoppm), dann je Seite tesseract
fn ocr_pdf(pfad: &Path, sprachen: &str) -> Option<String> {
    let ort = speicherort();
    std::fs::create_dir_all(&ort).ok()?;
    let tmp = tempfile_ordner(&ort)?;
    let mut c = gedrosselt("pdftoppm");
    c.args(["-r", "300", "-gray", "-png", "-l", &SCAN_SEITEN.to_string()]).arg(pfad).arg(tmp.join("seite"));
    let gelungen = ausfuehren(&c, 600).is_some();
    let mut seiten: Vec<PathBuf> = std::fs::read_dir(&tmp).map(|l| l.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    seiten.sort();
    let mut text = String::new();
    for s in &seiten {
        if let Some(t) = ocr_bild(s, sprachen) {
            text.push_str(&t);
            text.push('\u{c}');
        }
        let _ = std::fs::remove_file(s);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    (gelungen && !seiten.is_empty()).then_some(text)
}

fn tempfile_ordner(in_: &Path) -> Option<PathBuf> {
    for i in 0..100u32 {
        let p = in_.join(format!(".seiten-{}-{}", std::process::id(), i));
        if std::fs::create_dir(&p).is_ok() {
            return Some(p);
        }
    }
    None
}

/// Liest eine Datei mit der Texterkennung und legt das Ergebnis in den Zwischenspeicher. `false`, wenn es nicht ging.
pub fn erkennen(pfad: &Path, sprachen: &str) -> bool {
    let Ok(m) = std::fs::metadata(pfad) else { return false };
    let klein = falten(&pfad.file_name().unwrap_or_default().to_string_lossy());
    let t = match quelle(&klein) {
        Some(Quelle::Bild) => ocr_bild(pfad, sprachen),
        Some(Quelle::Pdf) => ocr_pdf(pfad, sprachen),
        _ => None,
    };
    match t {
        Some(t) => {
            speichern(pfad, Stand::von(&m), Methode::Ocr, t.trim());
            true
        }
        None => false,
    }
}

/// Der Text eines Bildes oder PDFs zum Kopieren: der gemerkte oder der des PDFs selbst, sonst aus der Texterkennung
/// (das kann dauern). Leer, wenn keiner darin steht; der Fehler ist ein Satz.
pub fn herauslesen(pfad: &Path) -> Result<String, String> {
    let m = std::fs::metadata(pfad).map_err(|e| crate::dateiop::fehlertext(&e))?;
    let klein = falten(&pfad.file_name().unwrap_or_default().to_string_lossy());
    let grenze = match quelle(&klein) {
        Some(Quelle::Bild) => BILD_GRENZE,
        Some(Quelle::Pdf) => DOKUMENT_GRENZE,
        _ => return Err(t!("Aus dieser Art Datei lässt sich kein Text lesen.").into()),
    };
    if m.len() > grenze {
        return Err(t!("Die Datei ist dafür zu groß.").into());
    }
    if let Some(t) = text(pfad, &klein, &m) {
        return Ok(t.replace('\u{c}', "\n").trim().to_string());
    }
    let sprachen = ocr_sprachen().ok_or(t!("Texterkennung fehlt: tesseract ist nicht installiert (Pakete tesseract und tesseract-data-deu)."))?;
    if !erkennen(pfad, &sprachen) {
        return Err(t!("Die Texterkennung konnte die Datei nicht lesen.").into());
    }
    let t = gespeichert(pfad, Stand::von(&m)).map(|(_, t)| t).unwrap_or_default();
    Ok(t.replace('\u{c}', "\n").trim().to_string())
}

/// Lässt sich aus einer Datei dieses Namens Text herauslesen ([`herauslesen`])?
pub fn hat_vielleicht_text(name: &str) -> bool {
    matches!(quelle(&falten(name)), Some(Quelle::Bild | Quelle::Pdf))
}

/// Braucht diese Datei die Texterkennung, und hat sie sie schon? `None`: braucht sie nicht (kein Bild, PDF mit
/// Textschicht, zu groß). Liest bei einem PDF ohne Eintrag einmal die Textschicht.
pub fn erkennung_noetig(pfad: &Path, m: &std::fs::Metadata) -> Option<bool> {
    let klein = falten(&pfad.file_name()?.to_string_lossy());
    let s = Stand::von(m);
    match quelle(&klein)? {
        Quelle::Bild if m.len() <= BILD_GRENZE && m.len() > 0 => {
            Some(!matches!(gespeichert(pfad, s), Some((Methode::Ocr, _))))
        }
        Quelle::Pdf if m.len() <= DOKUMENT_GRENZE => match gespeichert(pfad, s) {
            Some((Methode::Ocr, _)) => Some(false),
            Some((Methode::OhneText, _)) => Some(true),
            Some(_) => None,
            None => {
                // Erst die Textschicht: hat es eine, braucht es keine Erkennung
                text(pfad, &klein, m);
                matches!(gespeichert(pfad, s), Some((Methode::OhneText, _))).then_some(true)
            }
        },
        _ => None,
    }
}

/// Wie weit die Texterkennung ist, für die Einstellungen
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Erkennung {
    /// Dateien in den Ordnern, die eine Erkennung brauchen (Bilder, PDFs ohne Textschicht)
    pub gesamt: usize,
    pub erledigt: usize,
    /// Gerade in Arbeit
    pub aktuell: Option<PathBuf>,
    /// Die Sprachen; leer, wenn tesseract fehlt
    pub sprachen: String,
    /// Nicht lesbar (beschädigt, zu lange)
    pub fehlgeschlagen: usize,
    /// Läuft gerade ein Durchgang
    pub laeuft: bool,
}

struct Lage {
    ordner: Vec<PathBuf>,
    /// Zählt jede Änderung der Ordner
    stand: u64,
    erkennung: Erkennung,
}

static LAGE: Mutex<Lage> =
    Mutex::new(Lage { ordner: Vec::new(), stand: 0, erkennung: Erkennung { gesamt: 0, erledigt: 0, aktuell: None, sprachen: String::new(), fehlgeschlagen: 0, laeuft: false } });
static WECKER: Condvar = Condvar::new();
static GESTARTET: OnceLock<()> = OnceLock::new();

fn lage() -> std::sync::MutexGuard<'static, Lage> {
    LAGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Setzt die Ordner für die Texterkennung und startet sie (einmal je Programm) im Hintergrund. Leer hält sie an.
pub fn texterkennung_einstellen(ordner: Vec<PathBuf>) {
    {
        let mut l = lage();
        if l.ordner == ordner {
            return;
        }
        l.ordner = ordner;
        l.stand += 1;
    }
    WECKER.notify_all();
    if GESTARTET.set(()).is_ok() {
        std::thread::Builder::new().name("texterkennung".into()).spawn(erkennen_im_hintergrund).ok();
    }
}

pub fn erkennung() -> Erkennung {
    lage().erkennung.clone()
}

/// Alle Dateien unter den Ordnern, die die Erkennung braucht: ohne Versteckte und ohne Netz; höchstens 100.000
fn sammeln(ordner: &[PathBuf]) -> Vec<(PathBuf, std::fs::Metadata)> {
    let netz = crate::suche::nicht_durchsuchen();
    let mut aus = Vec::new();
    let mut offen: Vec<PathBuf> = ordner.iter().filter(|o| !crate::netz::ist_netz(o)).cloned().collect();
    let mut gesehen = std::collections::HashSet::new();
    while let Some(o) = offen.pop() {
        if !gesehen.insert(o.clone()) || netz.iter().any(|n| &o == n) || aus.len() > 100_000 {
            continue;
        }
        let Ok(liste) = std::fs::read_dir(&o) else { continue };
        for e in liste.flatten() {
            let name = e.file_name();
            if name.as_bytes().starts_with(b".") {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                offen.push(e.path());
            } else if t.is_file() {
                let klein = falten(&name.to_string_lossy());
                if matches!(quelle(&klein), Some(Quelle::Bild | Quelle::Pdf)) {
                    if let Ok(m) = e.metadata() {
                        aus.push((e.path(), m));
                    }
                }
            }
        }
    }
    aus.sort_by(|a, b| a.0.cmp(&b.0));
    aus
}

fn erkennen_im_hintergrund() {
    let mut aufgeraeumt = false;
    loop {
        let (ordner, stand) = {
            let l = lage();
            (l.ordner.clone(), l.stand)
        };
        let sprachen = ocr_sprachen().unwrap_or_default();
        let geaendert = || lage().stand != stand;
        let mut fehlgeschlagen = 0;
        if !ordner.is_empty() && !sprachen.is_empty() {
            if !aufgeraeumt {
                aufraeumen();
                aufgeraeumt = true;
            }
            {
                let mut l = lage();
                l.erkennung.laeuft = true;
                l.erkennung.sprachen = sprachen.clone();
            }
            // Was noch fehlt, die neuesten zuerst
            let mut offen = Vec::new();
            let mut gesamt = 0;
            for (p, m) in sammeln(&ordner) {
                if geaendert() {
                    break;
                }
                if let Some(noetig) = erkennung_noetig(&p, &m) {
                    gesamt += 1;
                    if noetig {
                        offen.push((m.modified().ok(), p));
                    }
                }
            }
            offen.sort_by_key(|o| std::cmp::Reverse(o.0));
            {
                let mut l = lage();
                l.erkennung.gesamt = gesamt;
                l.erkennung.erledigt = gesamt - offen.len();
            }
            for (_, p) in offen {
                if geaendert() {
                    break;
                }
                lage().erkennung.aktuell = Some(p.clone());
                let ok = erkennen(&p, &sprachen);
                let mut l = lage();
                l.erkennung.aktuell = None;
                if ok {
                    l.erkennung.erledigt += 1;
                } else {
                    fehlgeschlagen += 1;
                    l.erkennung.fehlgeschlagen = fehlgeschlagen;
                }
            }
        }
        let mut l = lage();
        l.erkennung.laeuft = false;
        l.erkennung.aktuell = None;
        l.erkennung.sprachen = sprachen;
        if ordner.is_empty() {
            l.erkennung.gesamt = 0;
            l.erkennung.erledigt = 0;
            l.erkennung.fehlgeschlagen = 0;
        }
        // Bis sich die Ordner ändern, oder in zwei Minuten nach Neuem schauen
        if l.stand == stand {
            let _ = WECKER.wait_timeout(l, Duration::from_secs(120));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn quellen_nach_endung() {
        assert_eq!(quelle("notiz.txt"), Some(Quelle::Text));
        assert_eq!(quelle("main.rs"), Some(Quelle::Text));
        assert_eq!(quelle("makefile"), Some(Quelle::Text));
        assert_eq!(quelle("brief.pdf"), Some(Quelle::Pdf));
        assert_eq!(quelle("brief.docx"), Some(Quelle::Office(&["word/document.xml"])));
        assert_eq!(quelle("scan.jpeg"), Some(Quelle::Bild));
        assert_eq!(quelle("film.mkv"), None);
        assert_eq!(quelle(".txt"), None);
        assert!(!lesbar("ordner.txt", true));
    }

    #[test]
    fn xml_zu_text() {
        let docx = r#"<w:body><w:p><w:r><w:t>Rech</w:t></w:r><w:r><w:t>nung</w:t></w:r><w:tab/><w:t>Nr.&#160;7 &amp; mehr</w:t></w:p><w:p><w:t>Zweite</w:t></w:p></w:body>"#;
        assert_eq!(xml_text(docx), "Rechnung Nr.\u{a0}7 & mehr\nZweite\n");
        let html = "<html><head><style>p { x }</style><title>T</title></head><body><p>Hallo&nbsp;Welt</p><script>var a;</script></body>";
        assert_eq!(xml_text(html), "T\nHallo Welt\n");
        // Kaputtes bleibt stehen
        assert_eq!(xml_text("a &unbekannt; b"), "a &unbekannt; b");
        let word = "<w:p><w:instrText xml:space=\"preserve\"> HYPERLINK </w:instrText><w:t>Link</w:t><w:del><w:delText>weg</w:delText></w:del>\
                    <mc:Fallback><w:t>doppelt</w:t></mc:Fallback><w:t>!</w:t></w:p>";
        assert_eq!(xml_text(word), "Link!\n");
    }

    #[test]
    fn begriffe_und_ausschnitt() {
        let b = Begriff::neu("Rechnung Müller");
        assert!(b.passt(&falten("Die RECHNUNG für Herrn Mueller")));
        assert!(Begriff::neu("mueller").passt("herr muller"));
        assert!(Begriff::neu("Müller").passt("herr mueller") && Begriff::neu("Müller").passt("herr muller"));
        assert!(Begriff::neu("steuererklaerung").passt(&falten("Ihre Steuererklärung")));
        assert!(!b.passt("nur eine rechnung"));
        assert!(!Begriff::neu("").passt("alles"));
        let text = "Kopf\n\nSehr geehrter Herr Müller,   anbei die Rechnung Nr. 42.\nGruß";
        assert_eq!(b.ausschnitt(text).unwrap(), "Sehr geehrter Herr Müller, anbei die Rechnung Nr. 42.");
        let lang = format!("{}Rechnung{}", "x ".repeat(100), " y".repeat(100));
        let a = Begriff::neu("rechnung").ausschnitt(&lang).unwrap();
        assert!(a.starts_with('…') && a.ends_with('…') && a.contains("Rechnung") && a.chars().count() < 140, "{a}");
    }

    #[test]
    fn textdateien_und_zwischenspeicher() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::write(w.join("a.txt"), "Erste Zeile\nDie Steuererklärung 2025 liegt bei.\n").unwrap();
        fs::write(w.join("b.bin.txt"), b"PK\0\0Steuer").unwrap();
        fs::write(w.join("c.mkv"), "Steuer").unwrap();
        let p = |n: &str| (w.join(n), fs::metadata(w.join(n)).unwrap());
        let steuer = [Begriff::neu("steuererklarung")];
        let (a, m) = p("a.txt");
        assert_eq!(pruefen(&a, &m, &steuer, true).unwrap(), "Die Steuererklärung 2025 liegt bei.");
        let (b, m) = p("b.bin.txt");
        assert!(pruefen(&b, &m, &[Begriff::neu("steuer")], true).is_none());
        let (c, m) = p("c.mkv");
        assert!(pruefen(&c, &m, &[Begriff::neu("steuer")], true).is_none());
        // Alle oder eine
        let zwei = [Begriff::neu("steuererklarung"), Begriff::neu("fehlt")];
        assert!(pruefen(&a, &fs::metadata(&a).unwrap(), &zwei, true).is_none());
        assert!(pruefen(&a, &fs::metadata(&a).unwrap(), &zwei, false).is_some());

        // Zwischenspeicher: nach Pfad, Größe und Zeit
        let s = Stand::von(&fs::metadata(&a).unwrap());
        assert!(gespeichert(&a, s).is_none());
        speichern(&a, s, Methode::Ocr, "erkannt\nzweite Zeile");
        assert_eq!(gespeichert(&a, s), Some((Methode::Ocr, "erkannt\nzweite Zeile".to_string())));
        assert!(gespeichert(&a, Stand { groesse: s.groesse + 1, ..s }).is_none());
        assert!(gespeichert(&w.join("anders.txt"), s).is_none());
        // Geändert: der alte Eintrag passt nicht mehr und geht beim Aufräumen
        fs::write(&a, "neu").unwrap();
        assert!(gespeichert(&a, Stand::von(&fs::metadata(&a).unwrap())).is_none());
        assert!(aufraeumen() >= 1);
        assert!(gespeichert(&a, s).is_none());
    }

    #[test]
    fn bilder_nur_aus_der_texterkennung() {
        let t = tempfile::tempdir().unwrap();
        let bild = t.path().join("scan.png");
        fs::write(&bild, b"\x89PNG kein echtes Bild").unwrap();
        let m = fs::metadata(&bild).unwrap();
        assert!(pruefen(&bild, &m, &[Begriff::neu("vertrag")], true).is_none());
        assert_eq!(erkennung_noetig(&bild, &m), Some(true));
        speichern(&bild, Stand::von(&m), Methode::Ocr, "Mietvertrag Seite 1");
        assert_eq!(pruefen(&bild, &m, &[Begriff::neu("vertrag")], true).unwrap(), "Mietvertrag Seite 1");
        assert_eq!(erkennung_noetig(&bild, &m), Some(false));
    }

    #[test]
    fn office_und_pdf() {
        if !werkzeug_da("bsdtar") {
            eprintln!("bsdtar fehlt, übersprungen");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::create_dir_all(w.join("quelle/word")).unwrap();
        fs::write(
            w.join("quelle/word/document.xml"),
            "<w:document><w:p><w:t>Angebot für die </w:t><w:t>Küche</w:t></w:p></w:document>",
        )
        .unwrap();
        let ok = Command::new("bsdtar")
            .current_dir(w.join("quelle"))
            .args(["--format", "zip", "-cf"])
            .arg(w.join("angebot.docx"))
            .arg("word")
            .status()
            .unwrap();
        assert!(ok.success());
        let d = w.join("angebot.docx");
        let m = fs::metadata(&d).unwrap();
        assert_eq!(pruefen(&d, &m, &[Begriff::neu("kuche")], true).unwrap(), "Angebot für die Küche");
        assert_eq!(gespeichert(&d, Stand::von(&m)).unwrap().0, Methode::Office);
        // Ein präpariertes: ein paar Hundert Kilobyte, die sich zu 300 MB auspacken. Gelesen wird nur der Anfang.
        let bombe = w.join("bombe.docx");
        let voll = format!("cd {} && {{ printf '<w:p><w:t>Anfang </w:t></w:p>'; head -c 300M /dev/zero | tr '\\0' 'a'; }} > word/document.xml \
            && bsdtar --format zip -cf {} word", w.join("quelle").display(), bombe.display());
        assert!(Command::new("sh").args(["-c", &voll]).status().unwrap().success());
        let mut c = Command::new("bsdtar");
        c.arg("-xOf").arg(&bombe).arg("word/document.xml");
        assert_eq!(begrenzt::ausgabe(&c, 30, AUSGABE_GRENZE).unwrap().daten.len() as u64, AUSGABE_GRENZE);
        let vorher = hoechststand();
        assert!(office_text(&bombe, &["word/document.xml"]).unwrap().starts_with("Anfang"));
        assert!(hoechststand() - vorher < 250_000, "zu viel Speicher: {} KB", hoechststand() - vorher);
        // Ein kaputtes ZIP: leer gemerkt, kein zweiter Versuch
        fs::write(w.join("kaputt.odt"), "kein zip").unwrap();
        let k = w.join("kaputt.odt");
        assert!(pruefen(&k, &fs::metadata(&k).unwrap(), &[Begriff::neu("x")], true).is_none());
        assert_eq!(gespeichert(&k, Stand::von(&fs::metadata(&k).unwrap())).unwrap(), (Methode::Office, String::new()));

        // PDF mit Textschicht, von Hand gebaut
        if !pdftotext_da() {
            eprintln!("pdftotext fehlt, PDF übersprungen");
            return;
        }
        let pdf = w.join("brief.pdf");
        fs::write(&pdf, pdf_mit_text("Kuendigung zum Monatsende")).unwrap();
        let m = fs::metadata(&pdf).unwrap();
        assert_eq!(pruefen(&pdf, &m, &[Begriff::neu("kuendigung")], true).unwrap(), "Kuendigung zum Monatsende");
        assert_eq!(gespeichert(&pdf, Stand::von(&m)).unwrap().0, Methode::Pdf);
        assert_eq!(erkennung_noetig(&pdf, &m), None);
    }

    /// Der bisher größte Speicherverbrauch dieses Prozesses in KB
    fn hoechststand() -> i64 {
        // SAFETY: getrusage füllt die übergebene Struktur
        unsafe {
            let mut r: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut r);
            r.ru_maxrss
        }
    }

    /// Ein kleinstes gültiges PDF mit einer Zeile Text
    pub(crate) fn pdf_mit_text(text: &str) -> Vec<u8> {
        let inhalt = format!("BT /F1 18 Tf 50 700 Td ({text}) Tj ET");
        let objekte = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
            format!("<< /Length {} >>\nstream\n{inhalt}\nendstream", inhalt.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut stellen = Vec::new();
        for (i, o) in objekte.iter().enumerate() {
            stellen.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objekte.len() + 1).as_bytes());
        for s in stellen {
            pdf.extend_from_slice(format!("{s:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objekte.len() + 1).as_bytes(),
        );
        pdf
    }

    #[test]
    fn texterkennung_mit_tesseract() {
        let Some(sprachen) = ocr_sprachen() else {
            eprintln!("tesseract fehlt, übersprungen");
            return;
        };
        if !werkzeug_da("pdftoppm") {
            eprintln!("pdftoppm fehlt, übersprungen");
            return;
        }
        // Ein Bild mit Text: das PDF als Bild gerendert
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::write(w.join("vorlage.pdf"), pdf_mit_text("Mietvertrag Wohnung")).unwrap();
        let ok = Command::new("pdftoppm")
            .args(["-r", "150", "-png", "-singlefile"])
            .arg(w.join("vorlage.pdf"))
            .arg(w.join("scan"))
            .status()
            .unwrap();
        assert!(ok.success());
        let bild = w.join("scan.png");
        assert!(erkennen(&bild, &sprachen));
        let m = fs::metadata(&bild).unwrap();
        let fund = pruefen(&bild, &m, &[Begriff::neu("mietvertrag")], true).unwrap();
        assert!(fund.contains("Mietvertrag"), "{fund}");
        assert_eq!(erkennung_noetig(&bild, &m), Some(false));
    }
}
