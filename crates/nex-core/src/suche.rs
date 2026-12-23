//! Sofortsuche nach Namen: ein Verzeichnis aller Namen unter einem Ordner (dem Persönlichen Ordner), im Speicher
//! gehalten und in einem Bruchteil einer Sekunde durchsucht, dazu dieselbe Suche live für Ordner außerhalb davon.
//!
//! Gesucht wird im Namen, nicht im Inhalt. Jedes Wort der Anfrage muss vorkommen, Groß- und Kleinschreibung und
//! Akzente zählen nicht, und Umlaute dürfen als ae, oe, ue getippt werden. Was Programme in Mengen ablegen und niemand
//! sucht (`node_modules`, `.git`, `.cache`, Ordner mit `CACHEDIR.TAG` wie Rusts `target`), wird nicht betreten; der
//! Ordner selbst ist auffindbar.
//!
//! Intelligente Ordner verlangen mehr als Namen: `art:bilder`, `geaendert:7t` (in den letzten sieben Tagen; `heute`,
//! `gestern`, `2w`, `3m`, `1j`; mit `>` davor: länger her; ein Datum mit `>` heißt danach, mit `<` davor:
//! `geaendert:<2026-01-31`), `erstellt:` und `geoeffnet:` ebenso, `groesse:>100mb` oder `groesse:<1kb`,
//! `endung:pdf,docx`, `bewertung:>=3` (Sterne), `name:Rechnung` (enthält), `anfang:IMG` (beginnt mit), `-#Arbeit`
//! (ohne dieses Schlagwort), `in:/ein/ordner` (mehrere erlaubt: dort statt im geöffneten Ordner suchen) und
//! `modus:oder` (eine Regel genügt statt aller; die Wörter gelten immer). Das steht wie jedes Wort im Suchtext, so
//! lassen sie sich speichern wie jede Suche. Jedes Wort davon geht auch auf Englisch (`type:images`, `modified:7d`,
//! `size:>100mb`, `mode:any`), gleich in welcher Sprache nexplorer läuft; geschrieben wird es immer auf Deutsch.
//!
//! `inhalt:Wort` (auch `inhalt:"zwei Wörter"`, alle müssen vorkommen) sucht im Text der Dateien statt im Namen; was
//! dafür gelesen wird, steht in `inhalt.rs`. Erst wenn alle anderen Regeln passen, wird eine Datei geöffnet, und auf
//! Netzlaufwerken nie.

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::schlagworte;

/// Diese Ordner werden aufgenommen, aber nicht betreten
const NICHT_BETRETEN: [&str; 7] = ["node_modules", ".git", ".hg", ".svn", ".cache", "__pycache__", ".Trash-1000"];

/// Klein geschrieben, ohne Akzente, ß als ss: so werden Namen und Anfrage verglichen
pub fn falten(text: &str) -> String {
    // Reines ASCII (die meisten Namen und Texte zum größten Teil): nur klein schreiben, Stück für Stück
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut aus = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let ascii = rest.bytes().position(|b| !b.is_ascii()).unwrap_or(rest.len());
        aus.extend(rest[..ascii].bytes().map(|b| b.to_ascii_lowercase() as char));
        rest = &rest[ascii..];
        let Some(c) = rest.chars().next() else { break };
        rest = &rest[c.len_utf8()..];
        falten_zeichen(c, &mut aus);
    }
    aus
}

fn falten_zeichen(gross: char, aus: &mut String) {
    for c in gross.to_lowercase() {
        match c {
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ą' => aus.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'ő' => aus.push('o'),
            'ü' | 'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'ű' => aus.push('u'),
            'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => aus.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' => aus.push('i'),
            'ç' | 'č' | 'ć' => aus.push('c'),
            'ñ' | 'ń' | 'ň' => aus.push('n'),
            'š' | 'ś' => aus.push('s'),
            'ž' | 'ź' | 'ż' => aus.push('z'),
            'ý' | 'ÿ' => aus.push('y'),
            'ł' => aus.push('l'),
            'ř' => aus.push('r'),
            'ť' => aus.push('t'),
            'ď' => aus.push('d'),
            'ß' => aus.push_str("ss"),
            'æ' => aus.push_str("ae"),
            'œ' => aus.push_str("oe"),
            // Akzente als eigenes Zeichen hinter dem Buchstaben: so schreiben Macs Umlaute in Dateinamen
            '\u{300}'..='\u{36f}' => {}
            _ => aus.push(c),
        }
    }
}

/// Ein gefaltetes Wort, wie es dasteht, und mit a/o/u für jedes ae/oe/ue, das ein Umlaut sein könnte: „steuererklaerung“
/// → „steuererklarung“, denn das „ue“ in „steuer“ ist keiner. Ab dem sechsten gelten alle weiteren als Umlaut.
pub(crate) fn schreibweisen(wort: &str) -> Vec<String> {
    let mut formen = vec![String::new()];
    let (mut rest, mut gefunden) = (wort, 0);
    while let Some(i) = ["ae", "oe", "ue"].iter().filter_map(|u| rest.find(u)).min() {
        gefunden += 1;
        let mit: Vec<String> = formen.iter().map(|f| format!("{f}{}", &rest[..i + 1])).collect();
        formen = if gefunden > 5 {
            mit
        } else {
            formen.iter().map(|f| format!("{f}{}", &rest[..i + 2])).chain(mit).collect()
        };
        rest = &rest[i + 2..];
    }
    formen.iter_mut().for_each(|f| f.push_str(rest));
    if gefunden > 5 {
        formen.insert(0, wort.to_string());
    }
    formen
}

/// Eine Anfrage, in Wörter zerlegt und gefaltet. `#Arbeit` verlangt ein Schlagwort, `#"Projekt A"` eines mit
/// Leerzeichen; Wörter in Anführungszeichen bleiben zusammen.
#[derive(Clone, Debug)]
pub struct Anfrage {
    /// Je Wort alle Schreibweisen, gefaltet, zuerst so, wie es dasteht ([`schreibweisen`])
    woerter: Vec<Vec<String>>,
    /// Verlangte Schlagworte, gefaltet
    pub schlagworte: Vec<String>,
    /// Schlagworte, die nicht da sein dürfen, gefaltet
    pub ohne_schlagworte: Vec<String>,
    pub kriterien: Kriterien,
    /// Wo gesucht wird (`in:`); leer: im geöffneten Ordner
    pub orte: Vec<PathBuf>,
    /// `modus:oder`: eine Regel genügt
    pub irgendeine: bool,
}

/// Was die Regeln zum Namen und zu den Schlagworten eines Eintrags sagen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vorab {
    Ja,
    Nein,
    /// Entscheiden Zeiten, Größe oder Bewertung
    Offen,
}

/// Das Merkmal einer Regel, wie es gespeichert wird, zu seinem (gefalteten) deutschen oder englischen Wort
pub(crate) fn merkmal(wort: &str) -> &str {
    match wort {
        "kind" | "type" => "art",
        "geandert" | "modified" | "changed" => "geaendert",
        "created" => "erstellt",
        "geoffnet" | "zugriff" | "opened" | "accessed" => "geoeffnet",
        "ext" | "extension" => "endung",
        "grosse" | "size" => "groesse",
        "rating" => "bewertung",
        "content" => "inhalt",
        "beginnt" | "starts" | "begins" => "anfang",
        w => w,
    }
}

/// Die Einheit einer Zeitspanne, wie sie gespeichert wird: Stunden, Tage, Wochen, Monate (30 Tage), Jahre
pub(crate) fn zeiteinheit(wort: &str) -> Option<&'static str> {
    Some(match wort {
        "h" | "std" | "stunde" | "stunden" | "hour" | "hours" => "h",
        "t" | "tag" | "tage" | "tagen" | "d" | "day" | "days" => "t",
        "w" | "wo" | "woche" | "wochen" | "week" | "weeks" => "w",
        "m" | "mon" | "monat" | "monate" | "monaten" | "month" | "months" => "m",
        "j" | "jahr" | "jahre" | "jahren" | "y" | "year" | "years" => "j",
        _ => return None,
    })
}

/// Sagt dieses Wort, dass eine Regel genügt?
pub(crate) fn eine_genuegt(teil: &str) -> bool {
    matches!(falten(teil).as_str(), "modus:oder" | "modus:any" | "mode:oder" | "mode:or" | "mode:any")
}

/// Arten für `art:`, nach der Endung (wie Finders „Art“). Mehrere `art:` heißen „eine davon“.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Ordner,
    Dateien,
    Bilder,
    Videos,
    Musik,
    Dokumente,
    Pdf,
    Tabellen,
    Praesentationen,
    Archive,
    Code,
}

const BILDER: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "jxl", "bmp", "tif", "tiff", "svg", "ico", "psd", "xcf",
    "kra", "raw", "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf",
];
const VIDEOS: &[&str] =
    &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "flv", "mpg", "mpeg", "m2ts", "mts", "3gp", "ogv", "vob"];
const MUSIK: &[&str] =
    &["mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "wav", "wma", "aif", "aiff", "ape", "mka", "mid", "midi"];
const TABELLEN: &[&str] = &["xls", "xlsx", "xlsm", "ods", "csv", "tsv", "numbers"];
const PRAESENTATIONEN: &[&str] = &["ppt", "pptx", "odp", "key"];
const TEXTE: &[&str] = &["pdf", "doc", "docx", "odt", "ott", "rtf", "txt", "md", "pages", "epub", "tex", "xps", "djvu"];
const CODE: &[&str] = &[
    "rs", "py", "js", "mjs", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cc", "java", "kt", "go", "rb", "php", "sh",
    "bash", "zsh", "fish", "qml", "html", "css", "scss", "json", "toml", "yaml", "yml", "xml", "sql", "lua", "swift", "cs",
];

impl Art {
    pub const ALLE: [(Art, &'static str); 11] = [
        (Art::Ordner, "ordner"),
        (Art::Dateien, "dateien"),
        (Art::Bilder, "bilder"),
        (Art::Videos, "videos"),
        (Art::Musik, "musik"),
        (Art::Dokumente, "dokumente"),
        (Art::Pdf, "pdf"),
        (Art::Tabellen, "tabellen"),
        (Art::Praesentationen, "praesentationen"),
        (Art::Archive, "archive"),
        (Art::Code, "code"),
    ];

    pub(crate) fn von(wort: &str) -> Option<Art> {
        // Auch Einzahl und Englisch: „bild“, „image“, „folder“
        let w = match wort {
            "bild" | "foto" | "fotos" | "image" | "images" | "photo" | "photos" | "picture" | "pictures" => "bilder",
            "video" | "film" | "filme" | "films" | "movie" | "movies" => "videos",
            "lied" | "lieder" | "ton" | "audio" | "music" | "song" | "songs" | "sound" | "sounds" => "musik",
            "dokument" | "document" | "documents" | "doc" | "docs" => "dokumente",
            "pdfs" => "pdf",
            "tabelle" | "table" | "tables" | "spreadsheet" | "spreadsheets" | "sheet" | "sheets" => "tabellen",
            "praesentation" | "prasentation" | "prasentationen" | "folie" | "folien" | "presentation" | "presentations"
            | "slide" | "slides" | "slideshow" | "slideshows" => "praesentationen",
            "archiv" | "archives" | "zip" => "archive",
            "datei" | "file" | "files" => "dateien",
            "folder" | "folders" | "directory" | "directories" => "ordner",
            w => w,
        };
        Art::ALLE.iter().find(|(_, n)| *n == w).map(|(a, _)| *a)
    }

    /// Passt ein (gefalteter) Name?
    pub fn passt(self, klein: &str, ordner: bool) -> bool {
        match self {
            Art::Ordner => return ordner,
            Art::Dateien => return !ordner,
            _ if ordner => return false,
            Art::Archive => return crate::archiv::endung_von(klein).is_some(),
            _ => {}
        }
        let Some((_, endung)) = klein.rsplit_once('.') else { return false };
        let liste: &[&[&str]] = match self {
            Art::Bilder => &[BILDER],
            Art::Videos => &[VIDEOS],
            Art::Musik => &[MUSIK],
            Art::Dokumente => &[TEXTE, TABELLEN, PRAESENTATIONEN],
            Art::Pdf => &[&["pdf"]],
            Art::Tabellen => &[TABELLEN],
            Art::Praesentationen => &[PRAESENTATIONEN],
            Art::Code => &[CODE],
            _ => &[],
        };
        liste.iter().any(|l| l.contains(&endung))
    }
}

/// Wann, für `geaendert:` und `erstellt:`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wann {
    Heute,
    Gestern,
    /// Die letzten so vielen Sekunden
    Sekunden(u64),
    /// Eine feste Grenze (Sekunden seit 1970, Ortszeit 0 Uhr des Tages): mit `aelter` davor, sonst danach
    Datum(i64),
}

/// `aelter`: länger her als `wann` (`geaendert:>1j`), sonst innerhalb davon
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zeitraum {
    pub wann: Wann,
    pub aelter: bool,
}

/// 0 Uhr Ortszeit eines Tages (Monat 1 bis 12); ein Tag zu viel rollt weiter
fn tagesbeginn(jahr: i32, monat: i32, tag: i32) -> i64 {
    // SAFETY: mktime bekommt einen gültigen Zeiger auf einen eigenen Wert
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = jahr - 1900;
        tm.tm_mon = monat - 1;
        tm.tm_mday = tag;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm) as i64
    }
}

/// „2026-01-31“ oder „31.01.2026“
pub(crate) fn datum_von(w: &str) -> Option<(i32, i32, i32)> {
    let zahlen = |t: &[&str]| -> Option<Vec<i32>> { t.iter().map(|z| z.parse().ok()).collect() };
    let (j, m, t) = if let [j, m, t] = w.split('-').collect::<Vec<_>>()[..] {
        let z = zahlen(&[j, m, t])?;
        (z[0], z[1], z[2])
    } else if let [t, m, j] = w.split('.').collect::<Vec<_>>()[..] {
        let z = zahlen(&[t, m, j])?;
        (z[2], z[1], z[0])
    } else {
        return None;
    };
    ((1900..=9999).contains(&j) && (1..=12).contains(&m) && (1..=31).contains(&t)).then_some((j, m, t))
}

/// Heute 0 Uhr Ortszeit, `tage` Tage zurück
fn mitternacht(tage: i32) -> SystemTime {
    let jetzt = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    // SAFETY: localtime_r und mktime bekommen gültige Zeiger auf eigene Werte
    let sekunden = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&jetzt, &mut tm);
        tm.tm_hour = 0;
        tm.tm_min = 0;
        tm.tm_sec = 0;
        tm.tm_mday -= tage;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm)
    };
    SystemTime::UNIX_EPOCH + Duration::from_secs(sekunden.max(0) as u64)
}

impl Zeitraum {
    fn von(wert: &str) -> Option<Zeitraum> {
        let (aelter, w) = match wert.strip_prefix('>') {
            Some(r) => (true, r),
            None => (false, wert.strip_prefix('<').unwrap_or(wert)),
        };
        // Ein Datum: `<` davor, `>` danach (nach dem Tag, also ab dem nächsten); ohne Zeichen gilt es nicht
        if let Some((j, m, t)) = datum_von(w) {
            return match wert.as_bytes().first() {
                Some(b'<') => Some(Zeitraum { wann: Wann::Datum(tagesbeginn(j, m, t)), aelter: true }),
                Some(b'>') => Some(Zeitraum { wann: Wann::Datum(tagesbeginn(j, m, t + 1)), aelter: false }),
                _ => None,
            };
        }
        let wann = match w {
            "heute" | "today" => Wann::Heute,
            "gestern" | "yesterday" => Wann::Gestern,
            _ => {
                let stelle = w.find(|c: char| !c.is_ascii_digit())?;
                let zahl: u64 = w[..stelle].parse().ok().filter(|&z| z > 0)?;
                let tag = 86_400;
                let einheit = match zeiteinheit(&w[stelle..])? {
                    "h" => 3_600,
                    "t" => tag,
                    "w" => 7 * tag,
                    "m" => 30 * tag,
                    _ => 365 * tag,
                };
                Wann::Sekunden(zahl.saturating_mul(einheit))
            }
        };
        Some(Zeitraum { wann, aelter })
    }

    /// Ab wann (oder bis wann, wenn `aelter`)
    pub fn grenze(&self) -> SystemTime {
        match self.wann {
            Wann::Heute => mitternacht(0),
            Wann::Gestern => mitternacht(1),
            Wann::Sekunden(s) => SystemTime::now().checked_sub(Duration::from_secs(s)).unwrap_or(SystemTime::UNIX_EPOCH),
            Wann::Datum(s) => SystemTime::UNIX_EPOCH + Duration::from_secs(s.max(0) as u64),
        }
    }

    fn passt(&self, zeit: Option<SystemTime>, grenze: SystemTime) -> bool {
        zeit.is_some_and(|z| if self.aelter { z < grenze } else { z >= grenze })
    }
}

/// Größe in Bytes aus „100mb“, „1,5 GB“, „500k“ (1024er-Schritte, wie die Anzeige)
fn bytes_von(wert: &str) -> Option<u64> {
    let w = wert.replace(',', ".");
    let stelle = w.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(w.len());
    let zahl: f64 = w[..stelle].parse().ok()?;
    let faktor: f64 = match w[stelle..].trim() {
        "" | "b" | "byte" | "bytes" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024f64.powi(4),
        _ => return None,
    };
    Some((zahl * faktor) as u64)
}

/// Was eine Anfrage außer Wörtern und Schlagworten verlangt
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kriterien {
    pub arten: Vec<Art>,
    pub geaendert: Option<Zeitraum>,
    pub erstellt: Option<Zeitraum>,
    /// Zuletzt geöffnet
    pub geoeffnet: Option<Zeitraum>,
    /// Mindestens so groß (nur Dateien)
    pub groesser: Option<u64>,
    /// Höchstens so groß (nur Dateien)
    pub kleiner: Option<u64>,
    /// Endungen ohne Punkt, gefaltet; eine davon
    pub endungen: Vec<String>,
    /// Bewertung in halben Sternen (0 bis 10, wie Dolphin sie speichert): mindestens, höchstens
    pub bewertung_ab: Option<u8>,
    pub bewertung_bis: Option<u8>,
    /// Der Name enthält das (gefaltet), je Eintrag eine Regel
    pub namen: Vec<String>,
    /// Der Name beginnt damit (gefaltet)
    pub anfaenge: Vec<String>,
    /// Der Inhalt enthält alle Wörter davon (klein, nicht gefaltet), je Eintrag eine Regel
    pub inhalt: Vec<String>,
}

impl Kriterien {
    pub fn leer(&self) -> bool {
        *self == Kriterien::default()
    }

    /// Versteht ein Wort wie `art:bilder`; `false`, wenn es keines ist
    pub(crate) fn lesen(&mut self, teil: &str) -> bool {
        let gefaltet = falten(teil);
        let Some((schluessel, wert)) = gefaltet.split_once(':') else { return false };
        let wert = wert.trim();
        match merkmal(schluessel) {
            "art" => match Art::von(wert) {
                Some(a) => {
                    if !self.arten.contains(&a) {
                        self.arten.push(a);
                    }
                    true
                }
                None => false,
            },
            "geaendert" => Zeitraum::von(wert).map(|z| self.geaendert = Some(z)).is_some(),
            "erstellt" => Zeitraum::von(wert).map(|z| self.erstellt = Some(z)).is_some(),
            "geoeffnet" => Zeitraum::von(wert).map(|z| self.geoeffnet = Some(z)).is_some(),
            "endung" => {
                let neu: Vec<String> = wert
                    .split([',', ';', ' '])
                    .map(|e| e.trim().trim_start_matches('.').to_string())
                    .filter(|e| !e.is_empty())
                    .collect();
                if neu.is_empty() {
                    return false;
                }
                for e in neu {
                    if !self.endungen.contains(&e) {
                        self.endungen.push(e);
                    }
                }
                true
            }
            "bewertung" => {
                let (art, zahl) = if let Some(r) = wert.strip_prefix(">=") {
                    ('>', r)
                } else if let Some(r) = wert.strip_prefix("<=") {
                    ('<', r)
                } else if let Some(r) = wert.strip_prefix('=') {
                    ('=', r)
                } else {
                    match wert.as_bytes().first() {
                        Some(b'>') => ('+', &wert[1..]),
                        Some(b'<') => ('-', &wert[1..]),
                        _ => ('=', wert),
                    }
                };
                // Sterne, auch halbe („3,5“)
                let Ok(sterne) = zahl.replace(',', ".").parse::<f32>() else { return false };
                if !(0.0..=5.0).contains(&sterne) {
                    return false;
                }
                let halbe = (sterne * 2.0).round() as u8;
                match art {
                    '>' => self.bewertung_ab = Some(halbe),
                    '+' => self.bewertung_ab = Some(halbe + 1),
                    '<' => self.bewertung_bis = Some(halbe),
                    '-' => self.bewertung_bis = Some(halbe.saturating_sub(1)),
                    _ => {
                        self.bewertung_ab = Some(halbe);
                        self.bewertung_bis = Some(halbe);
                    }
                }
                true
            }
            "name" if !wert.is_empty() => {
                self.namen.push(wert.to_string());
                true
            }
            "inhalt" if !wert.is_empty() => {
                // Ungefaltet: „Müller“ soll auch „Mueller“ finden (inhalt.rs)
                let roh = teil.split_once(':').map_or("", |(_, w)| w.trim());
                self.inhalt.push(roh.to_lowercase());
                true
            }
            "anfang" if !wert.is_empty() => {
                self.anfaenge.push(wert.to_string());
                true
            }
            "groesse" => {
                let (mehr, rest) = match wert.strip_prefix('<') {
                    Some(r) => (false, r),
                    None => (true, wert.strip_prefix('>').unwrap_or(wert)),
                };
                match bytes_von(rest) {
                    Some(b) if mehr => self.groesser = Some(b),
                    Some(b) => self.kleiner = Some(b),
                    None => return false,
                }
                true
            }
            _ => false,
        }
    }

    /// Die Regeln, die der Name allein entscheidet, je mit ihrem Ergebnis
    fn namensregeln(&self, klein: &str, ordner: bool) -> impl Iterator<Item = bool> + '_ {
        let klein = klein.to_string();
        let arten = (!self.arten.is_empty()).then(|| self.arten.iter().any(|a| a.passt(&klein, ordner)));
        let endungen = (!self.endungen.is_empty()).then(|| {
            // „tar.gz“ ist auch eine
            let hat = |e: &String| klein.strip_suffix(e.as_str()).is_some_and(|vorn| vorn.ends_with('.'));
            !ordner && self.endungen.iter().any(hat)
        });
        let namen = self.namen.iter().map({
            let klein = klein.clone();
            move |n| klein.contains(n.as_str())
        });
        let anfaenge = self.anfaenge.iter().map(move |a| klein.starts_with(a.as_str()));
        arten.into_iter().chain(endungen).chain(namen).chain(anfaenge)
    }

    /// Braucht es Zeiten, Größen oder Bewertungen aus dem Dateisystem?
    pub fn braucht_angaben(&self) -> bool {
        self.geaendert.is_some()
            || self.erstellt.is_some()
            || self.geoeffnet.is_some()
            || self.groesser.is_some()
            || self.kleiner.is_some()
            || self.bewertung_ab.is_some()
            || self.bewertung_bis.is_some()
    }

    /// Muss eine Datei geöffnet werden, um zu entscheiden?
    pub fn braucht_inhalt(&self) -> bool {
        !self.inhalt.is_empty()
    }

    /// Ist nach Name und Schlagworten noch ein Blick ins Dateisystem nötig?
    fn braucht_pruefung(&self) -> bool {
        self.braucht_angaben() || self.braucht_inhalt()
    }

    /// Die Regeln, die Angaben aus dem Dateisystem brauchen, je mit ihrem Ergebnis
    fn angabenregeln(&self, pfad: &Path, m: &std::fs::Metadata, grenzen: &Grenzen) -> Vec<bool> {
        let zeiten = [m.modified().ok(), m.created().ok(), m.accessed().ok()];
        self.angabenregeln_aus(m.is_dir(), m.len(), zeiten, grenzen, || crate::metadaten::bewertung(pfad))
    }

    /// Wie `angabenregeln`, aus Werten statt aus der Datei (Zeiten: geändert, erstellt, geöffnet)
    fn angabenregeln_aus(
        &self,
        ordner: bool,
        groesse: u64,
        [geaendert, erstellt, geoeffnet]: [Option<SystemTime>; 3],
        grenzen: &Grenzen,
        bewertung: impl FnOnce() -> u8,
    ) -> Vec<bool> {
        let mut r = Vec::new();
        if let Some((z, g)) = grenzen.geaendert {
            r.push(z.passt(geaendert, g));
        }
        if let Some((z, g)) = grenzen.erstellt {
            r.push(z.passt(erstellt, g));
        }
        if let Some((z, g)) = grenzen.geoeffnet {
            r.push(z.passt(geoeffnet, g));
        }
        if let Some(b) = self.groesser {
            r.push(!ordner && groesse >= b);
        }
        if let Some(b) = self.kleiner {
            r.push(!ordner && groesse <= b);
        }
        if self.bewertung_ab.is_some() || self.bewertung_bis.is_some() {
            let b = bewertung();
            if let Some(ab) = self.bewertung_ab {
                r.push(b >= ab);
            }
            if let Some(bis) = self.bewertung_bis {
                r.push(b <= bis);
            }
        }
        r
    }
}

/// Die Zeitgrenzen einer Suche, einmal ausgerechnet
struct Grenzen {
    geaendert: Option<(Zeitraum, SystemTime)>,
    erstellt: Option<(Zeitraum, SystemTime)>,
    geoeffnet: Option<(Zeitraum, SystemTime)>,
}

pub(crate) fn ist_zitat(c: char) -> bool {
    matches!(c, '"' | '„' | '“' | '”')
}

/// Zerlegt an Leerzeichen, außer in Anführungszeichen; die Zeichen selbst fallen weg
pub(crate) fn zerlegen(text: &str) -> Vec<String> {
    let mut teile = Vec::new();
    let mut teil = String::new();
    let mut zitat = false;
    let mut zeichen = text.chars().peekable();
    while let Some(c) = zeichen.next() {
        match c {
            // Ein Anführungszeichen, das zum Namen gehört (`suchregeln::wort` schreibt es so)
            '\\' if zeichen.peek().is_some_and(|z| ist_zitat(*z)) => teil.extend(zeichen.next()),
            '"' | '„' | '“' | '”' => zitat = !zitat,
            c if c.is_whitespace() && !zitat => {
                if !teil.is_empty() {
                    teile.push(std::mem::take(&mut teil));
                }
            }
            c => teil.push(c),
        }
    }
    if !teil.is_empty() {
        teile.push(teil);
    }
    teile
}

impl Anfrage {
    /// `None`, wenn nichts zu suchen ist
    pub fn neu(text: &str) -> Option<Anfrage> {
        let mut woerter = Vec::new();
        let mut schlagworte = Vec::new();
        let mut ohne_schlagworte = Vec::new();
        let mut orte = Vec::new();
        let mut irgendeine = false;
        let mut kriterien = Kriterien::default();
        for teil in zerlegen(text) {
            if kriterien.lesen(&teil) {
                continue;
            }
            // Pfade nicht falten
            if let Some(o) = teil.strip_prefix("in:").filter(|o| o.starts_with('/')) {
                let o = PathBuf::from(o.trim_end_matches('/'));
                let o = if o.as_os_str().is_empty() { PathBuf::from("/") } else { o };
                if !orte.contains(&o) {
                    orte.push(o);
                }
                continue;
            }
            if eine_genuegt(&teil) {
                irgendeine = true;
                continue;
            }
            if let Some(s) = teil.strip_prefix("-#") {
                let s = falten(s.trim());
                if !s.is_empty() {
                    ohne_schlagworte.push(s);
                }
                continue;
            }
            if let Some(s) = teil.strip_prefix('#') {
                let s = falten(s.trim());
                if !s.is_empty() {
                    schlagworte.push(s);
                }
                continue;
            }
            woerter.extend(falten(&teil).split_whitespace().map(schreibweisen));
        }
        (!woerter.is_empty() || !schlagworte.is_empty() || !ohne_schlagworte.is_empty() || !kriterien.leer())
            .then_some(Anfrage { woerter, schlagworte, ohne_schlagworte, kriterien, orte, irgendeine })
    }

    /// Nur Kriterien, keine Wörter: dann das Neueste zuerst, wie in Finders Intelligenten Ordnern
    pub fn neueste_zuerst(&self) -> bool {
        self.woerter.is_empty() && (!self.kriterien.leer() || !self.ohne_schlagworte.is_empty())
    }

    /// Trägt ein Eintrag alle verlangten Schlagworte?
    pub fn traegt(&self, schlagworte: &[String]) -> bool {
        self.schlagworte.iter().all(|v| schlagworte.iter().any(|s| falten(s) == *v))
    }

    /// Braucht die Suche die Schlagworte jedes Eintrags?
    pub fn braucht_schlagworte(&self) -> bool {
        !self.schlagworte.is_empty() || !self.ohne_schlagworte.is_empty()
    }

    /// Ob nur Einträge mit Schlagworten in Frage kommen
    fn nur_markierte(&self) -> bool {
        !self.schlagworte.is_empty() && !self.irgendeine
    }

    /// Was die Regeln zu Name und Schlagworten sagen (die Wörter prüft `rang`)
    pub fn vorab(&self, klein: &str, ordner: bool, schlagworte: &[String]) -> Vorab {
        let hat = |v: &String| schlagworte.iter().any(|s| falten(s) == *v);
        let regeln = self
            .kriterien
            .namensregeln(klein, ordner)
            .chain(self.schlagworte.iter().map(hat))
            .chain(self.ohne_schlagworte.iter().map(|v| !hat(v)));
        let angaben = self.kriterien.braucht_angaben();
        let inhalt = self.kriterien.braucht_inhalt();
        // Ordner und Dateien, aus denen sich kein Text lesen lässt, haben keinen Inhalt, der passen könnte
        let lesbar = inhalt && crate::inhalt::lesbar(klein, ordner);
        if self.irgendeine {
            let mut leer = true;
            for r in regeln {
                if r {
                    return Vorab::Ja;
                }
                leer = false;
            }
            if angaben || lesbar {
                Vorab::Offen
            } else if leer && !inhalt {
                Vorab::Ja
            } else {
                Vorab::Nein
            }
        } else {
            let mut regeln = regeln;
            if !regeln.all(|r| r) || inhalt && !lesbar {
                Vorab::Nein
            } else if angaben || inhalt {
                Vorab::Offen
            } else {
                Vorab::Ja
            }
        }
    }

    /// Welche dieser Dateien passen (Regeln für Ordner). Den Inhalt liest es nur, wenn `inhalt_lesen` (nicht im Netz).
    pub fn passende(&self, dateien: &[PathBuf], inhalt_lesen: bool, abbruch: &AtomicBool) -> std::collections::HashSet<PathBuf> {
        let vorab = dateien.iter().filter_map(|pfad| {
            let klein = falten(&pfad.file_name()?.to_string_lossy());
            let rang = self.rang(&klein)?;
            let marken = if self.braucht_schlagworte() { crate::schlagworte::lesen_ohne_folgen(pfad) } else { Vec::new() };
            let sicher = match self.vorab(&klein, false, &marken) {
                Vorab::Nein => return None,
                Vorab::Ja => true,
                Vorab::Offen => false,
            };
            Some((Treffer { pfad: pfad.clone(), ordner: false, rang, ausschnitt: None }, sicher))
        });
        nachpruefen(self, vorab.collect(), usize::MAX, inhalt_lesen, abbruch).into_iter().map(|t| t.pfad).collect()
    }

    fn grenzen(&self) -> Grenzen {
        let k = &self.kriterien;
        Grenzen {
            geaendert: k.geaendert.map(|z| (z, z.grenze())),
            erstellt: k.erstellt.map(|z| (z, z.grenze())),
            geoeffnet: k.geoeffnet.map(|z| (z, z.grenze())),
        }
    }

    /// Für Einträge, die es nicht als Datei gibt (in Archiven): passt der Eintrag mit diesem Namen, dieser Art, Größe
    /// und Änderungszeit? Dann wie gut (wie `rang`). Schlagworte, Bewertungen und andere Zeiten haben sie nicht.
    pub fn rang_ohne_datei(&self, name: &str, ordner: bool, groesse: u64, geaendert: Option<SystemTime>) -> Option<u32> {
        let klein = falten(name);
        let vorab = self.vorab(&klein, ordner, &[]);
        if vorab == Vorab::Nein {
            return None;
        }
        let rang = self.rang(&klein)?;
        if vorab == Vorab::Offen {
            let r = self.kriterien.angabenregeln_aus(ordner, groesse, [geaendert, None, None], &self.grenzen(), || 0);
            let passt = if self.irgendeine { r.iter().any(|r| *r) } else { r.iter().all(|r| *r) };
            if !passt {
                return None;
            }
        }
        Some(rang)
    }

    /// Wie gut ein (gefalteter) Name passt, kleiner ist besser; `None`, wenn ein Wort fehlt.
    /// 0: der ganze Name (mit oder ohne Endung). Sonst je Wort 0 am Anfang, 1 an einem Wortanfang, 3 mittendrin.
    pub fn rang(&self, klein: &str) -> Option<u32> {
        let mut summe = 0;
        for formen in &self.woerter {
            let stelle = formen.iter().find_map(|f| klein.find(f.as_str()))?;
            summe += match klein[..stelle].chars().next_back() {
                None => 0,
                Some(c) if !c.is_alphanumeric() => 1,
                Some(_) => 3,
            };
        }
        if let [formen] = self.woerter.as_slice() {
            let stamm = klein.rsplit_once('.').map(|(s, _)| s).filter(|s| !s.is_empty()).unwrap_or(klein);
            if [klein, stamm].iter().any(|n| formen.iter().any(|f| f == n)) {
                return Some(0);
            }
        }
        Some(1 + summe)
    }
}

/// Ein gefundener Eintrag
#[derive(Clone, Debug, PartialEq)]
pub struct Treffer {
    pub pfad: PathBuf,
    pub ordner: bool,
    pub rang: u32,
    /// Bei einer Suche im Inhalt: die Stelle, an der es steht
    pub ausschnitt: Option<String>,
}

/// Ein Name im Verzeichnis; der Pfad ergibt sich aus der Kette der Eltern. So liegt jeder Name nur einmal im Speicher.
struct Knoten {
    eltern: u32,
    /// Stelle und Länge des Namens in `Verzeichnis::namen`
    name: u32,
    name_len: u16,
    /// Stelle und Länge der gefalteten Form in `Verzeichnis::klein`
    klein: u32,
    klein_len: u16,
    ordner: bool,
    /// Der Eintrag oder ein Ordner darüber beginnt mit einem Punkt
    versteckt: bool,
}

/// Alle Namen unter `wurzel`, zum schnellen Durchsuchen
pub struct Verzeichnis {
    pub wurzel: PathBuf,
    pub erstellt: Instant,
    /// Knoten 0 ist die Wurzel selbst
    knoten: Vec<Knoten>,
    namen: Vec<u8>,
    klein: String,
    /// Die wenigen Einträge mit Schlagworten: Knoten → Schlagworte
    markiert: std::collections::HashMap<u32, Vec<String>>,
}

impl Verzeichnis {
    /// Liest alles unter `wurzel` ein (parallel). Ordner in `auslassen` (etwa Netzlaufwerke) werden nicht betreten.
    pub fn aufbauen(wurzel: &Path, auslassen: &[PathBuf]) -> Verzeichnis {
        let wurzel_knoten = Knoten { eltern: 0, name: 0, name_len: 0, klein: 0, klein_len: 0, ordner: true, versteckt: false };
        let mut v = Verzeichnis {
            wurzel: wurzel.to_path_buf(),
            erstellt: Instant::now(),
            knoten: vec![wurzel_knoten],
            namen: Vec::new(),
            klein: String::new(),
            markiert: Default::default(),
        };
        // Nur beim Aufbau: welcher Knoten zu welchem Ordner gehört. Ein Ordner wird immer vor seinem Inhalt gemeldet.
        let mut ordner_ids: std::collections::HashMap<PathBuf, u32> = std::collections::HashMap::new();
        ordner_ids.insert(wurzel.to_path_buf(), 0);
        durchlaufen(wurzel, auslassen, &AtomicBool::new(false), usize::MAX, true, &mut |pfad, ordner, versteckt, s| {
            let Some(&eltern) = pfad.parent().and_then(|p| ordner_ids.get(p)) else { return };
            let name = pfad.file_name().unwrap_or_default().as_bytes();
            let klein = falten(&String::from_utf8_lossy(name));
            let id = v.knoten.len() as u32;
            v.knoten.push(Knoten {
                eltern,
                name: v.namen.len() as u32,
                name_len: name.len() as u16,
                klein: v.klein.len() as u32,
                klein_len: klein.len() as u16,
                ordner,
                versteckt,
            });
            v.namen.extend_from_slice(name);
            v.klein.push_str(&klein);
            if !s.is_empty() {
                v.markiert.insert(id, s);
            }
            if ordner {
                ordner_ids.insert(pfad, id);
            }
        });
        v.knoten.shrink_to_fit();
        v.namen.shrink_to_fit();
        v.klein.shrink_to_fit();
        v
    }

    pub fn anzahl(&self) -> usize {
        self.knoten.len() - 1
    }

    /// Alle vergebenen Schlagworte mit der Zahl ihrer Einträge, nach Namen
    pub fn schlagworte(&self) -> Vec<(String, usize)> {
        let mut zahl: std::collections::BTreeMap<&str, usize> = Default::default();
        for s in self.markiert.values().flatten() {
            *zahl.entry(s).or_default() += 1;
        }
        zahl.into_iter().map(|(s, n)| (s.to_string(), n)).collect()
    }

    /// Liegt `pfad` im Verzeichnis (oder ist seine Wurzel)?
    pub fn umfasst(&self, pfad: &Path) -> bool {
        pfad.starts_with(&self.wurzel)
    }

    fn name(&self, k: &Knoten) -> &[u8] {
        &self.namen[k.name as usize..k.name as usize + k.name_len as usize]
    }

    fn klein(&self, k: &Knoten) -> &str {
        &self.klein[k.klein as usize..k.klein as usize + k.klein_len as usize]
    }

    fn tiefe(&self, mut id: u32) -> usize {
        let mut t = 0;
        while id != 0 {
            id = self.knoten[id as usize].eltern;
            t += 1;
        }
        t
    }

    fn pfad(&self, mut id: u32) -> PathBuf {
        let mut teile = Vec::new();
        while id != 0 {
            let k = &self.knoten[id as usize];
            teile.push(std::ffi::OsStr::from_bytes(self.name(k)));
            id = k.eltern;
        }
        let mut p = self.wurzel.clone();
        p.extend(teile.into_iter().rev());
        p
    }

    /// Der Knoten zu einem Ordner im Verzeichnis
    fn finden(&self, pfad: &Path) -> Option<u32> {
        let mut id = 0u32;
        for teil in pfad.strip_prefix(&self.wurzel).ok()?.components() {
            let name = teil.as_os_str().as_bytes();
            id = (1..self.knoten.len())
                .find(|&i| self.knoten[i].eltern == id && self.knoten[i].ordner && self.name(&self.knoten[i]) == name)?
                as u32;
        }
        Some(id)
    }

    fn liegt_unter(&self, mut id: u32, oben: u32) -> bool {
        if oben == 0 {
            return true;
        }
        while id != 0 {
            id = self.knoten[id as usize].eltern;
            if id == oben {
                return true;
            }
        }
        false
    }

    /// Die besten `grenze` Treffer unter `unter`; versteckte nur, wenn `versteckte`.
    pub fn suchen(&self, anfrage: &Anfrage, unter: &Path, versteckte: bool, grenze: usize) -> Vec<Treffer> {
        self.suchen_bis(anfrage, unter, versteckte, grenze, &AtomicBool::new(false))
    }

    /// Wie `suchen`, hört aber auf, sobald `abbruch` gesetzt ist (eine Suche im Inhalt kann dauern)
    pub fn suchen_bis(&self, anfrage: &Anfrage, unter: &Path, versteckte: bool, grenze: usize, abbruch: &AtomicBool) -> Vec<Treffer> {
        let Some(oben) = self.finden(unter) else { return Vec::new() };
        // Mit Schlagworten kommen nur die wenigen Einträge in Frage, die überhaupt welche tragen
        let kandidaten: Box<dyn Iterator<Item = u32>> = if anfrage.nur_markierte() {
            Box::new(self.markiert.iter().filter(|(_, s)| anfrage.traegt(s)).map(|(id, _)| *id))
        } else {
            Box::new(1..self.knoten.len() as u32)
        };
        let ohne: Vec<String> = Vec::new();
        // Rang, Tiefe, Länge, Name (zum Ordnen), Knoten, schon sicher
        type Fund<'a> = (u32, usize, usize, &'a [u8], u32, bool);
        let mut funde: Vec<Fund> = kandidaten
            .filter_map(|id| {
                let k = &self.knoten[id as usize];
                if k.versteckt && !versteckte {
                    return None;
                }
                let klein = self.klein(k);
                let vorab = anfrage.vorab(klein, k.ordner, self.markiert.get(&id).unwrap_or(&ohne));
                if vorab == Vorab::Nein {
                    return None;
                }
                let rang = anfrage.rang(klein)?;
                self.liegt_unter(id, oben)
                    .then(|| (rang, self.tiefe(id), klein.len(), self.name(k), id, vorab == Vorab::Ja))
            })
            .collect();
        funde.sort_unstable();
        // Zeiten und Größen kosten einen Blick ins Dateisystem: erst für alles, was dem Namen nach passt
        let treffer = |id: u32, rang| Treffer { pfad: self.pfad(id), ordner: self.knoten[id as usize].ordner, rang, ausschnitt: None };
        if anfrage.kriterien.braucht_pruefung() || anfrage.neueste_zuerst() {
            let liste = funde.into_iter().map(|(rang, _, _, _, id, sicher)| (treffer(id, rang), sicher)).collect();
            return nachpruefen(anfrage, liste, grenze, true, abbruch);
        }
        funde.truncate(grenze);
        funde.into_iter().map(|(rang, _, _, _, id, _)| treffer(id, rang)).collect()
    }
}

/// Das zuletzt gebaute Verzeichnis, wann es zuletzt gebraucht wurde und ob nexplorer seitdem etwas geändert hat
static GEMERKT: Mutex<Option<(Arc<Verzeichnis>, Instant, bool)>> = Mutex::new(None);

/// Das Verzeichnis für `wurzel`, neu gebaut, wenn es älter als `frisch` ist. Bauen dauert für einen Persönlichen Ordner
/// mit einer halben Million Einträgen um 0,2 s; solange wartet, wer gleichzeitig sucht. Fünf Minuten ungebraucht gibt
/// es seinen Speicher wieder frei.
pub fn verzeichnis(wurzel: &Path, frisch: Duration) -> Arc<Verzeichnis> {
    let mut g = GEMERKT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((v, benutzt, _)) =
        g.as_mut().filter(|(v, _, veraltet)| v.wurzel == wurzel && !*veraltet && v.erstellt.elapsed() < frisch)
    {
        *benutzt = Instant::now();
        return v.clone();
    }
    let erstes = g.is_none();
    let v = Arc::new(Verzeichnis::aufbauen(wurzel, &nicht_durchsuchen()));
    *g = Some((v.clone(), Instant::now(), false));
    if erstes {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(60));
            let mut g = GEMERKT.lock().unwrap_or_else(|e| e.into_inner());
            if g.as_ref().is_some_and(|(_, benutzt, _)| benutzt.elapsed() > Duration::from_secs(300)) {
                *g = None;
                return;
            }
        });
    }
    v
}

/// Das Verzeichnis gilt als veraltet (nach einem Auftrag, der Dateien oder Schlagworte geändert hat); die nächste Suche
/// baut es neu.
pub fn vergessen() {
    if let Some((_, _, veraltet)) = GEMERKT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        *veraltet = true;
    }
}

/// Einhängepunkte, die die Suche nicht betritt: Netzlaufwerke (sie könnten hängen und kosten Zeit) und was der Kern
/// selbst bereitstellt (/proc, /sys …).
pub fn nicht_durchsuchen() -> Vec<PathBuf> {
    std::fs::read_to_string("/proc/self/mounts").map(|t| einhaengungen_auslassen(&t)).unwrap_or_default()
}

fn einhaengungen_auslassen(mounts: &str) -> Vec<PathBuf> {
    const ARTEN: [&str; 22] = [
        "nfs", "nfs4", "cifs", "smb3", "smbfs", "sshfs", "davfs", "9p", "ceph", "glusterfs", "proc", "sysfs", "devtmpfs",
        "devpts", "cgroup", "cgroup2", "securityfs", "debugfs", "tracefs", "configfs", "autofs", "efivarfs",
    ];
    mounts
        .lines()
        .filter_map(|z| {
            let mut teile = z.split(' ');
            let (_, ort, art) = (teile.next()?, teile.next()?, teile.next()?);
            (ARTEN.contains(&art) || art.starts_with("fuse.") && art != "fuse.portal").then(|| PathBuf::from(oktal(ort)))
        })
        .collect()
}

/// `\040` und Verwandte aus /proc/self/mounts zurück in Zeichen
fn oktal(text: &str) -> std::ffi::OsString {
    let b = text.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            aus.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    std::ffi::OsString::from_vec(aus)
}

/// Dieselbe Suche ohne Verzeichnis, für Ordner außerhalb davon. Hört nach `hoechstens` gelesenen Einträgen auf
/// oder sobald `abbruch` gesetzt ist. Ohne `inhalt_lesen` (im Netz) passt keine Regel zum Inhalt.
pub fn live_suchen(
    unter: &Path,
    anfrage: &Anfrage,
    versteckte: bool,
    grenze: usize,
    hoechstens: usize,
    inhalt_lesen: bool,
    abbruch: &AtomicBool,
) -> Vec<Treffer> {
    let mut funde = Vec::new();
    durchlaufen(unter, &nicht_durchsuchen(), abbruch, hoechstens, anfrage.braucht_schlagworte(), &mut |pfad, ordner, versteckt, s| {
        if versteckt && !versteckte {
            return;
        }
        let klein = falten(&pfad.file_name().unwrap_or_default().to_string_lossy());
        let vorab = anfrage.vorab(&klein, ordner, &s);
        if vorab == Vorab::Nein {
            return;
        }
        if let Some(rang) = anfrage.rang(&klein) {
            funde.push((Treffer { pfad, ordner, rang, ausschnitt: None }, klein.len(), vorab == Vorab::Ja));
        }
    });
    funde.sort_by(|(a, la, _), (b, lb, _)| {
        fn schluessel(t: &Treffer, l: usize) -> (u32, usize, usize, Option<&[u8]>) {
            (t.rang, t.pfad.components().count(), l, t.pfad.file_name().map(OsStrExt::as_bytes))
        }
        schluessel(a, *la).cmp(&schluessel(b, *lb)).then_with(|| a.pfad.cmp(&b.pfad))
    });
    if anfrage.kriterien.braucht_pruefung() || anfrage.neueste_zuerst() {
        let liste = funde.into_iter().map(|(t, _, sicher)| (t, sicher)).collect();
        return nachpruefen(anfrage, liste, grenze, inhalt_lesen, abbruch);
    }
    funde.truncate(grenze);
    funde.into_iter().map(|(t, _, _)| t).collect()
}

/// Sucht an mehreren Orten (`in:`) oder in `unter`: im Verzeichnis, was unter `heim` liegt (`verzeichnis` baut es bei
/// Bedarf), anderes live. Treffer aus mehreren Orten werden zusammengelegt, doppelte (Orte ineinander) nur einmal.
pub fn ueberall_suchen(
    anfrage: &Anfrage,
    unter: &Path,
    heim: &Path,
    im_netz: impl Fn(&Path) -> bool,
    versteckte: bool,
    grenze: usize,
    abbruch: &AtomicBool,
) -> Vec<Treffer> {
    let orte: Vec<PathBuf> = if anfrage.orte.is_empty() { vec![unter.to_path_buf()] } else { anfrage.orte.clone() };
    let mut alle: Vec<Treffer> = Vec::new();
    for ort in &orte {
        if abbruch.load(Ordering::Relaxed) {
            break;
        }
        let netz = im_netz(ort);
        // Was in verlinkten und in ausgelassenen Ordnern liegt, steht nicht im Verzeichnis
        let v = (ort.starts_with(heim) && !netz && !ausgelassen(ort, heim))
            .then(|| verzeichnis(heim, Duration::from_secs(20)))
            .filter(|v| v.finden(ort).is_some());
        // Eine Verknüpfung kann auf ein Netzlaufwerk zeigen
        let netz = netz || v.is_none() && std::fs::canonicalize(ort).is_ok_and(|o| im_netz(&o));
        let funde = match v {
            Some(v) => v.suchen_bis(anfrage, ort, versteckte, grenze, abbruch),
            None => live_suchen(ort, anfrage, versteckte, grenze, 3_000_000, !netz, abbruch),
        };
        alle.extend(funde);
    }
    if orte.len() > 1 {
        let mut gesehen = std::collections::HashSet::new();
        alle.retain(|t| gesehen.insert(t.pfad.clone()));
        if anfrage.neueste_zuerst() {
            let zeit = |t: &Treffer| std::fs::symlink_metadata(&t.pfad).and_then(|m| m.modified()).ok();
            let mut mit: Vec<_> = alle.into_iter().map(|t| (zeit(&t), t)).collect();
            mit.sort_by(|(za, a), (zb, b)| zb.cmp(za).then_with(|| a.pfad.cmp(&b.pfad)));
            alle = mit.into_iter().map(|(_, t)| t).collect();
        } else {
            alle.sort_by(|a, b| a.rang.cmp(&b.rang).then_with(|| a.pfad.cmp(&b.pfad)));
        }
        alle.truncate(grenze);
    }
    alle
}

/// Prüft Zeiten, Größen und zuletzt den Inhalt (parallel, ohne Verknüpfungen zu folgen) und ordnet bei reinen
/// Kriterien das Neueste zuerst; sonst bleibt die Reihenfolge der Treffer.
/// `sicher`: die Regeln zu Name und Schlagworten genügen schon (eine Regel genügt, und eine davon passt).
/// Den Inhalt liest es nur, wenn `inhalt_lesen` (nicht im Netz), und nur so weit, bis `grenze` Treffer da sind.
fn nachpruefen(
    anfrage: &Anfrage,
    treffer: Vec<(Treffer, bool)>,
    grenze: usize,
    inhalt_lesen: bool,
    abbruch: &AtomicBool,
) -> Vec<Treffer> {
    /// Nach Zeiten und Größe: passt, passt nicht, entscheidet der Inhalt
    #[derive(Clone, Copy, PartialEq)]
    enum Stand {
        Ja,
        Inhalt,
    }
    let k = &anfrage.kriterien;
    let grenzen = anfrage.grenzen();
    let inhalt = k.braucht_inhalt();
    let pruefen = |(t, sicher): &(Treffer, bool)| -> Option<(SystemTime, Stand)> {
        let m = std::fs::symlink_metadata(&t.pfad).ok()?;
        let zeit = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if *sicher {
            return Some((zeit, Stand::Ja));
        }
        let regeln = k.angabenregeln(&t.pfad, &m, &grenzen);
        let stand = if anfrage.irgendeine {
            // Eine Regel genügt: passt eine der Angaben, braucht es den Inhalt nicht mehr
            if regeln.iter().any(|r| *r) {
                Stand::Ja
            } else if inhalt {
                Stand::Inhalt
            } else {
                return None;
            }
        } else if !regeln.iter().all(|r| *r) {
            return None;
        } else if inhalt {
            Stand::Inhalt
        } else {
            Stand::Ja
        };
        Some((zeit, stand))
    };
    let faeden = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let stueck = treffer.len().div_ceil(faeden).max(256);
    let mut geprueft: Vec<(Treffer, SystemTime, Stand)> = std::thread::scope(|s| {
        let pruefen = &pruefen;
        let teile: Vec<_> = treffer
            .chunks(stueck)
            .map(|teil| {
                s.spawn(move || teil.iter().filter_map(|t| pruefen(t).map(|(z, st)| (t.0.clone(), z, st))).collect::<Vec<_>>())
            })
            .collect();
        teile.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    if anfrage.neueste_zuerst() {
        geprueft.sort_by(|(a, za, _), (b, zb, _)| zb.cmp(za).then_with(|| a.pfad.cmp(&b.pfad)));
    }
    if !inhalt {
        geprueft.truncate(grenze);
        return geprueft.into_iter().map(|(t, _, _)| t).collect();
    }
    // Der Inhalt zuletzt und der Reihe nach, in Stücken parallel, bis genug beisammen ist
    let begriffe: Vec<crate::inhalt::Begriff> = k.inhalt.iter().map(|b| crate::inhalt::Begriff::neu(b)).collect();
    let alle = !anfrage.irgendeine;
    let lesen = |t: &Treffer| -> Option<String> {
        if !inhalt_lesen || abbruch.load(Ordering::Relaxed) {
            return None;
        }
        let m = std::fs::metadata(&t.pfad).ok()?;
        crate::inhalt::pruefen(&t.pfad, &m, &begriffe, alle)
    };
    // In Fenstern zu einigen tausend: darin nimmt sich jeder Faden die nächste Datei (ein langes PDF hält so nur einen
    // Faden auf), danach zählt, ob genug beisammen ist
    let mut aus = Vec::new();
    for fenster in geprueft.chunks(4096) {
        if aus.len() >= grenze || abbruch.load(Ordering::Relaxed) {
            break;
        }
        let naechste = AtomicUsize::new(0);
        let mut ergebnisse: Vec<(usize, Option<String>)> = std::thread::scope(|s| {
            let teile: Vec<_> = (0..faeden)
                .map(|_| {
                    s.spawn(|| {
                        let mut eigene = Vec::new();
                        loop {
                            let i = naechste.fetch_add(1, Ordering::Relaxed);
                            let Some((t, _, st)) = fenster.get(i) else { break };
                            let fund = match st {
                                Stand::Ja => Some(String::new()),
                                Stand::Inhalt => lesen(t),
                            };
                            if fund.is_some() {
                                eigene.push((i, fund));
                            }
                        }
                        eigene
                    })
                })
                .collect();
            teile.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        ergebnisse.sort_unstable_by_key(|(i, _)| *i);
        for (i, fund) in ergebnisse {
            let (t, _, st) = &fenster[i];
            let mut t = t.clone();
            if let Some(a) = fund.filter(|a| *st == Stand::Inhalt && !a.is_empty()) {
                t.ausschnitt = Some(a);
            }
            aus.push(t);
        }
    }
    aus.truncate(grenze);
    aus
}

/// Wird nicht betreten (aber selbst aufgenommen)
pub(crate) fn name_nicht_betreten(name: &[u8]) -> bool {
    NICHT_BETRETEN.iter().any(|n| n.as_bytes() == name) || name.starts_with(b".Trash-")
}

fn nicht_betreten(pfad: &Path, name: &[u8], auslassen: &[PathBuf]) -> bool {
    name_nicht_betreten(name)
        || pfad.ends_with(".local/share/Trash")
        || auslassen.iter().any(|a| a == pfad)
        || pfad.join("CACHEDIR.TAG").exists()
}

/// Liegt `ort` in einem Ordner, den das Verzeichnis für `heim` nicht betritt (oder ist er einer)?
fn ausgelassen(ort: &Path, heim: &Path) -> bool {
    ort.ancestors()
        .take_while(|o| *o != heim)
        .any(|o| nicht_betreten(o, o.file_name().unwrap_or_default().as_bytes(), &[]))
}

/// Alle Dateien unter `unter` in allen Ordnern (flache Ansicht), nicht die Ordner selbst; ausgelassen wird dasselbe wie bei
/// der Suche. Liest immer frisch. Das zweite Feld sagt, ob es mehr als `grenze` sind.
pub fn alle_dateien(unter: &Path, versteckte: bool, grenze: usize, abbruch: &AtomicBool) -> (Vec<PathBuf>, bool) {
    const EINTRAEGE: usize = 3_000_000;
    let (mut dateien, mut mehr, mut gelesen) = (Vec::new(), false, 0usize);
    durchlaufen(unter, &nicht_durchsuchen(), abbruch, EINTRAEGE, false, &mut |pfad, ordner, versteckt, _| {
        gelesen += 1;
        if ordner || (versteckt && !versteckte) {
            return;
        }
        if dateien.len() < grenze {
            dateien.push(pfad);
        } else {
            mehr = true;
        }
    });
    (dateien, mehr || gelesen >= EINTRAEGE)
}

/// Geht parallel durch alles unter `wurzel` und meldet jeden Eintrag (Pfad, Ordner?, versteckt?, Schlagworte, wenn
/// `mit_schlagworten`). Folgt keinen Verknüpfungen. Hört nach `hoechstens` Einträgen auf oder wenn `abbruch` gesetzt
/// wird.
fn durchlaufen(
    wurzel: &Path,
    auslassen: &[PathBuf],
    abbruch: &AtomicBool,
    hoechstens: usize,
    mit_schlagworten: bool,
    melden: &mut (dyn FnMut(PathBuf, bool, bool, Vec<String>) + Send),
) {
    // Ordner, die noch zu lesen sind, und wie viele gerade gelesen werden
    let schlange = Mutex::new((vec![(wurzel.to_path_buf(), false)], 0usize));
    let wecker = Condvar::new();
    let gezaehlt = AtomicUsize::new(0);
    let ausgabe = Mutex::new(melden);
    let faeden = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..faeden {
            s.spawn(|| {
                let mut gefunden: Vec<(PathBuf, bool, bool, Vec<String>)> = Vec::new();
                loop {
                    let (ordner, versteckt) = {
                        let mut q = schlange.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if let Some(o) = q.0.pop() {
                                q.1 += 1;
                                break o;
                            }
                            if q.1 == 0 {
                                wecker.notify_all();
                                return;
                            }
                            q = wecker.wait(q).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let mut unterordner = Vec::new();
                    let weiter = !abbruch.load(Ordering::Relaxed) && gezaehlt.load(Ordering::Relaxed) < hoechstens;
                    if let Some(liste) = weiter.then(|| std::fs::read_dir(&ordner).ok()).flatten() {
                        for e in liste.flatten() {
                            let name = e.file_name();
                            let pfad = e.path();
                            let ist_ordner = e.file_type().is_ok_and(|t| t.is_dir());
                            let v = versteckt || name.as_bytes().starts_with(b".");
                            if ist_ordner && !nicht_betreten(&pfad, name.as_bytes(), auslassen) {
                                unterordner.push((pfad.clone(), v));
                            }
                            let s = if mit_schlagworten { schlagworte::lesen_ohne_folgen(&pfad) } else { Vec::new() };
                            gefunden.push((pfad, ist_ordner, v, s));
                        }
                        gezaehlt.fetch_add(gefunden.len(), Ordering::Relaxed);
                        let mut aus = ausgabe.lock().unwrap_or_else(|e| e.into_inner());
                        for (p, o, v, s) in gefunden.drain(..) {
                            aus(p, o, v, s);
                        }
                    }
                    let mut q = schlange.lock().unwrap_or_else(|e| e.into_inner());
                    q.0.extend(unterordner);
                    q.1 -= 1;
                    wecker.notify_all();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn alle_dateien_ohne_ordner() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::create_dir_all(w.join("a/b")).unwrap();
        fs::create_dir_all(w.join(".geheim")).unwrap();
        fs::create_dir_all(w.join("node_modules")).unwrap();
        for d in ["1", "a/2", "a/b/3", ".geheim/4", "a/.5", "node_modules/6"] {
            fs::write(w.join(d), "").unwrap();
        }
        std::os::unix::fs::symlink(w.join("a"), w.join("verweis")).unwrap();
        let lies = |versteckte, grenze| {
            let (d, mehr) = alle_dateien(w, versteckte, grenze, &AtomicBool::new(false));
            let mut d: Vec<String> = d.iter().map(|p| p.strip_prefix(w).unwrap().display().to_string()).collect();
            d.sort();
            (d, mehr)
        };
        // Der Verweis auf einen Ordner steht als Eintrag da, wird aber nicht betreten
        assert_eq!(lies(false, 4), (["1", "a/2", "a/b/3", "verweis"].map(String::from).to_vec(), false));
        assert_eq!(lies(true, 100).0, [".geheim/4", "1", "a/.5", "a/2", "a/b/3", "verweis"]);
        let (d, mehr) = lies(false, 3);
        assert!(d.len() == 3 && mehr);
        assert!(alle_dateien(w, false, 9, &AtomicBool::new(true)).0.is_empty());
    }

    #[test]
    fn falten_und_umlaute() {
        assert_eq!(falten("Größe Café ÆON"), "grosse cafe aeon");
        // Vom Mac: der Buchstabe und seine Punkte als zwei Zeichen
        assert_eq!(falten("Gro\u{308}ße Cafe\u{301}"), "grosse cafe");
        assert!(Anfrage::neu("größe").unwrap().rang(&falten("Schriftgro\u{308}ße.txt")).is_some());
        assert!(Anfrage::neu("gro\u{308}ße").unwrap().rang(&falten("Schriftgröße.txt")).is_some());
        assert!(Anfrage::neu("\u{308}").is_none());
        let a = Anfrage::neu("groesse").unwrap();
        assert!(a.rang(&falten("Schriftgröße.txt")).is_some());
        assert!(Anfrage::neu("   ").is_none());
    }

    #[test]
    fn umlaute_ausgeschrieben() {
        for (gesucht, name) in [("steuererklaerung", "Steuererklärung 2026.pdf"), ("frauenaerzte", "Frauenärzte.txt"),
            ("baeuerin", "Bäuerin.odt"), ("mueller", "Müller.txt"), ("mueller", "Mueller.txt"), ("neue", "Neue Liste"),
            ("steuerueberpruefung", "Steuerüberprüfung")] {
            assert!(Anfrage::neu(gesucht).unwrap().rang(&falten(name)).is_some(), "{gesucht} {name}");
        }
        assert_eq!(Anfrage::neu("steuererklaerung").unwrap().rang(&falten("Steuererklärung.pdf")), Some(0), "der ganze Name");
        assert!(Anfrage::neu("steuererklaerung").unwrap().rang(&falten("Steuerbescheid")).is_none());
        assert_eq!(schreibweisen("steuer"), ["steuer", "steur"]);
        assert_eq!(schreibweisen("abc"), ["abc"]);
        let viele = schreibweisen(&"ae".repeat(40));
        assert!(viele.len() <= 33 && viele[0] == "ae".repeat(40), "bleibt überschaubar");
    }

    #[test]
    fn rang_ganzer_name_vor_anfang_vor_mitte() {
        let a = Anfrage::neu("foto").unwrap();
        let r = |n: &str| a.rang(&falten(n));
        assert_eq!(r("Foto.jpg"), Some(0));
        assert!(r("Fotoalbum") < r("Urlaub-Fotos"));
        assert!(r("Urlaub-Fotos") < r("Urlaubsfotos"));
        assert_eq!(r("Bild.jpg"), None);
        // Alle Wörter müssen vorkommen, die Reihenfolge ist egal
        let b = Anfrage::neu("2024 urlaub").unwrap();
        assert!(b.rang("urlaub 2024.pdf").is_some());
        assert!(b.rang("urlaub 2023.pdf").is_none());
    }

    fn baum() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        for d in ["Fotos/Urlaub", "projekt/node_modules/paket", "projekt/target/debug", ".config/app", "Musik"] {
            fs::create_dir_all(w.join(d)).unwrap();
        }
        for f in [
            "Fotos/Urlaub/strand.jpg",
            "Fotos/strand-2.jpg",
            "projekt/node_modules/paket/strand.js",
            "projekt/target/debug/strand",
            "projekt/target/CACHEDIR.TAG",
            ".config/app/strand.conf",
            ".strand",
            "Musik/Strandlied.mp3",
        ] {
            fs::write(w.join(f), b"x").unwrap();
        }
        t
    }

    fn namen(t: &[Treffer], wurzel: &Path) -> Vec<String> {
        t.iter().map(|t| t.pfad.strip_prefix(wurzel).unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn verzeichnis_laesst_aus_und_ordnet() {
        let t = baum();
        let w = t.path();
        let v = Verzeichnis::aufbauen(w, &[]);
        let a = Anfrage::neu("strand").unwrap();
        // Ganzer Name zuerst, flacher vor tiefer; node_modules, target und Verstecktes fehlen
        assert_eq!(
            namen(&v.suchen(&a, w, false, 100), w),
            ["Fotos/Urlaub/strand.jpg", "Fotos/strand-2.jpg", "Musik/Strandlied.mp3"]
        );
        // Die ausgelassenen Ordner selbst sind auffindbar
        assert_eq!(namen(&v.suchen(&Anfrage::neu("node_modules").unwrap(), w, false, 10), w), ["projekt/node_modules"]);
        assert_eq!(namen(&v.suchen(&Anfrage::neu("target").unwrap(), w, false, 10), w), ["projekt/target"]);
        // Versteckte nur auf Wunsch, auch in versteckten Ordnern
        let mit = namen(&v.suchen(&a, w, true, 100), w);
        assert!(mit.contains(&".strand".to_string()) && mit.contains(&".config/app/strand.conf".to_string()));
        // Nur unter einem Ordner, und „Foto“ ist nicht „Fotos2“
        assert_eq!(namen(&v.suchen(&a, &w.join("Fotos"), false, 100), w), ["Fotos/Urlaub/strand.jpg", "Fotos/strand-2.jpg"]);
        assert_eq!(v.suchen(&a, w, false, 1).len(), 1);
    }

    #[test]
    fn live_wie_verzeichnis() {
        let t = baum();
        let w = t.path();
        let a = Anfrage::neu("strand").unwrap();
        let v = Verzeichnis::aufbauen(w, &[]);
        let live = live_suchen(w, &a, false, 100, usize::MAX, true, &AtomicBool::new(false));
        assert_eq!(live, v.suchen(&a, w, false, 100));
        // Ausgelassene Netzlaufwerke werden nicht betreten
        let ohne = Verzeichnis::aufbauen(w, &[w.join("Musik")]);
        assert_eq!(namen(&ohne.suchen(&a, w, false, 100), w), ["Fotos/Urlaub/strand.jpg", "Fotos/strand-2.jpg"]);
        // Abgebrochen: nichts mehr gelesen
        assert!(live_suchen(w, &a, false, 100, usize::MAX, true, &AtomicBool::new(true)).is_empty());
    }

    #[test]
    fn verlinkte_und_ausgelassene_ordner() {
        let t = tempfile::tempdir().unwrap();
        let (heim, platte) = (t.path().join("heim"), t.path().join("platte"));
        for o in [heim.join("projekt/node_modules/paket"), heim.join("Fotos"), platte.join("Fotos")] {
            fs::create_dir_all(&o).unwrap();
            fs::write(o.join("strand.txt"), "Muscheln").unwrap();
        }
        std::os::unix::fs::symlink(&platte, heim.join("Platte")).unwrap();
        let suchen = |text: &str, ort: &Path, netz: &Path| {
            let a = Anfrage::neu(text).unwrap();
            namen(&ueberall_suchen(&a, ort, &heim, |p| p.starts_with(netz), false, 100, &AtomicBool::new(false)), &heim)
        };
        let nirgends = Path::new("/gibt/es/nicht");
        assert_eq!(suchen("strand", &heim.join("Platte"), nirgends), ["Platte/Fotos/strand.txt"]);
        assert_eq!(suchen("strand", &heim.join("Platte/Fotos"), nirgends), ["Platte/Fotos/strand.txt"]);
        assert_eq!(suchen("strand", &heim.join("projekt/node_modules"), nirgends), ["projekt/node_modules/paket/strand.txt"]);
        assert_eq!(suchen("strand", &heim.join("Fotos"), nirgends), ["Fotos/strand.txt"]);
        // Von oben gesucht, folgt sie Verknüpfungen weiter nicht
        assert_eq!(suchen("strand", &heim, nirgends), ["Fotos/strand.txt"]);
        // Zeigt die Verknüpfung ins Netz, wird dort kein Inhalt gelesen
        assert_eq!(suchen("inhalt:muscheln", &heim.join("Platte"), nirgends), ["Platte/Fotos/strand.txt"]);
        assert!(suchen("inhalt:muscheln", &heim.join("Platte"), &fs::canonicalize(&platte).unwrap()).is_empty());
    }

    #[test]
    fn schlagworte_in_der_anfrage() {
        let a = Anfrage::neu("#Arbeit rechnung #\"Projekt Ä\"").unwrap();
        assert_eq!(a.schlagworte, ["arbeit", "projekt a"]);
        assert!(a.traegt(&["Projekt Ä".into(), "ARBEIT".into(), "x".into()]));
        assert!(!a.traegt(&["Arbeit".into()]));
        assert!(a.rang("rechnung.pdf").is_some() && a.rang("brief.pdf").is_none());
        // Nur ein Schlagwort: jeder Name passt
        assert!(Anfrage::neu("#rot").unwrap().rang("egal").is_some());
        assert!(Anfrage::neu("#").is_none());
        // Wörter in Anführungszeichen bleiben zusammen
        assert!(Anfrage::neu("\"b a\"").unwrap().rang("a b").is_some());
    }

    #[test]
    fn schlagworte_im_verzeichnis_und_live() {
        let t = baum();
        let w = t.path();
        if schlagworte::setzen(&w.join("Fotos/strand-2.jpg"), &["Urlaub".into(), "Rot".into()]).is_err() {
            return;
        }
        schlagworte::setzen(&w.join("Musik"), &["Rot".into()]).unwrap();
        // In ausgelassenen Ordnern zählt nichts
        schlagworte::setzen(&w.join("projekt/node_modules/paket/strand.js"), &["Rot".into()]).unwrap();
        let v = Verzeichnis::aufbauen(w, &[]);
        assert_eq!(v.schlagworte(), [("Rot".to_string(), 2), ("Urlaub".to_string(), 1)]);
        let rot = Anfrage::neu("#rot").unwrap();
        assert_eq!(namen(&v.suchen(&rot, w, false, 10), w), ["Musik", "Fotos/strand-2.jpg"]);
        assert_eq!(namen(&v.suchen(&Anfrage::neu("#rot strand").unwrap(), w, false, 10), w), ["Fotos/strand-2.jpg"]);
        assert_eq!(namen(&v.suchen(&rot, &w.join("Fotos"), false, 10), w), ["Fotos/strand-2.jpg"]);
        let live = live_suchen(w, &rot, false, 10, usize::MAX, true, &AtomicBool::new(false));
        assert_eq!(live, v.suchen(&rot, w, false, 10));
    }

    #[test]
    fn kriterien_lesen() {
        let a = Anfrage::neu("Art:Bilder art:video geändert:7t Größe:>1,5MB rechnung erstellt:>1j").unwrap();
        assert_eq!(a.kriterien.arten, [Art::Bilder, Art::Videos]);
        assert_eq!(a.kriterien.geaendert, Some(Zeitraum { wann: Wann::Sekunden(7 * 86_400), aelter: false }));
        assert_eq!(a.kriterien.erstellt, Some(Zeitraum { wann: Wann::Sekunden(365 * 86_400), aelter: true }));
        assert_eq!(a.kriterien.groesser, Some(1_572_864));
        assert!(a.rang("rechnung.jpg").is_some() && !a.neueste_zuerst());
        // Nur Kriterien sind auch eine Anfrage; Unbekanntes bleibt ein Wort
        assert!(Anfrage::neu("art:pdf").unwrap().neueste_zuerst());
        let b = Anfrage::neu("art:quatsch").unwrap();
        assert!(b.kriterien.leer() && b.rang("art:quatsch").is_some());
        assert_eq!(Anfrage::neu("groesse:<10k").unwrap().kriterien.kleiner, Some(10_240));
        assert_eq!(Anfrage::neu("geaendert:heute").unwrap().kriterien.geaendert.unwrap().wann, Wann::Heute);
        assert!(mitternacht(0) <= SystemTime::now() && mitternacht(1) < mitternacht(0));
        // Arten nach der Endung, Ordner nur bei art:ordner, bei Größen nie
        let k = |t: &str, n: &str, o: bool| Anfrage::neu(t).unwrap().vorab(n, o, &[]);
        assert!(k("art:bilder", "urlaub.heic", false) == Vorab::Ja && k("art:bilder", "urlaub.heic", true) == Vorab::Nein);
        assert!(k("art:dokumente", "liste.ods", false) == Vorab::Ja && k("art:pdf", "liste.ods", false) == Vorab::Nein);
        assert!(k("art:archive", "a.tar.gz", false) == Vorab::Ja && k("art:ordner", "x", true) == Vorab::Ja);
        // Größe und Zeit entscheidet erst der Blick ins Dateisystem (Ordner haben dort keine Größe)
        assert!(k("groesse:>1", "x", true) == Vorab::Offen && k("geaendert:1t", "x", true) == Vorab::Offen);
    }

    #[test]
    fn intelligente_ordner_im_verzeichnis_und_live() {
        let t = baum();
        let w = t.path();
        fs::write(w.join("Fotos/gross.png"), vec![0u8; 20_000]).unwrap();
        // Alt gemacht: vor zwei Jahren geändert
        let alt = std::fs::File::options().write(true).open(w.join("Fotos/strand-2.jpg")).unwrap();
        alt.set_modified(SystemTime::now() - Duration::from_secs(2 * 365 * 86_400)).unwrap();
        let v = Verzeichnis::aufbauen(w, &[]);
        let suchen = |text: &str| {
            let a = Anfrage::neu(text).unwrap();
            let live = live_suchen(w, &a, false, 100, usize::MAX, true, &AtomicBool::new(false));
            let aus_verzeichnis = v.suchen(&a, w, false, 100);
            assert_eq!(live, aus_verzeichnis, "{text}");
            let mut n = namen(&live, w);
            n.sort();
            n
        };
        assert_eq!(suchen("art:bilder"), ["Fotos/Urlaub/strand.jpg", "Fotos/gross.png", "Fotos/strand-2.jpg"]);
        assert_eq!(suchen("art:bilder geaendert:30t"), ["Fotos/Urlaub/strand.jpg", "Fotos/gross.png"]);
        assert_eq!(suchen("art:bilder geaendert:>1j"), ["Fotos/strand-2.jpg"]);
        assert_eq!(suchen("groesse:>10kb"), ["Fotos/gross.png"]);
        assert_eq!(suchen("strand groesse:<10kb art:musik"), ["Musik/Strandlied.mp3"]);
        assert_eq!(suchen("art:ordner urlaub"), ["Fotos/Urlaub"]);
        // Reine Kriterien: das Neueste zuerst
        let a = Anfrage::neu("art:bilder").unwrap();
        assert_eq!(namen(&v.suchen(&a, w, false, 100), w).last().unwrap(), "Fotos/strand-2.jpg");
        assert_eq!(v.suchen(&a, w, false, 1).len(), 1);
    }

    #[test]
    fn regeln_der_intelligenten_ordner() {
        // Bewertungen brauchen user.-Attribute, die tmpfs erst seit Linux 6.6 kennt: im Zielordner des Baus
        let t = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let w = t.path();
        for d in ["A", "B", "C"] {
            fs::create_dir_all(w.join(d)).unwrap();
        }
        for f in ["A/Rechnung-1.pdf", "A/Brief.docx", "A/IMG_1.jpg", "B/Rechnung-2.pdf", "B/notiz.txt", "C/IMG_2.png", "C/alt.tar.gz"] {
            fs::write(w.join(f), b"x").unwrap();
        }
        crate::metadaten::bewertung_setzen(&w.join("A/Brief.docx"), 8).unwrap();
        crate::metadaten::bewertung_setzen(&w.join("B/notiz.txt"), 4).unwrap();
        schlagworte::setzen(&w.join("B/Rechnung-2.pdf"), &["Arbeit".to_string()]).unwrap();
        let alt = std::fs::File::options().write(true).open(w.join("A/Rechnung-1.pdf")).unwrap();
        alt.set_modified(SystemTime::now() - Duration::from_secs(400 * 86_400)).unwrap();
        let v = Verzeichnis::aufbauen(w, &[]);
        let suchen = |text: &str| {
            let a = Anfrage::neu(text).unwrap();
            let live = live_suchen(w, &a, false, 100, usize::MAX, true, &AtomicBool::new(false));
            let aus_verzeichnis = v.suchen(&a, w, false, 100);
            assert_eq!(namen(&live, w).len(), namen(&aus_verzeichnis, w).len(), "{text}");
            let mut n = namen(&live, w);
            n.sort();
            n
        };
        assert_eq!(suchen("endung:pdf,docx"), ["A/Brief.docx", "A/Rechnung-1.pdf", "B/Rechnung-2.pdf"]);
        assert_eq!(suchen("endung:.PDF"), ["A/Rechnung-1.pdf", "B/Rechnung-2.pdf"]);
        assert_eq!(suchen("endung:tar.gz"), ["C/alt.tar.gz"]);
        assert_eq!(suchen("endung:gz"), ["C/alt.tar.gz"]);
        assert_eq!(suchen("endung:1.pdf"), Vec::<String>::new(), "nur ab einem Punkt");
        assert_eq!(suchen("bewertung:>=2"), ["A/Brief.docx", "B/notiz.txt"]);
        assert_eq!(suchen("bewertung:>=3"), ["A/Brief.docx"]);
        assert_eq!(suchen("bewertung:<=2 endung:txt"), ["B/notiz.txt"]);
        assert_eq!(suchen("anfang:img"), ["A/IMG_1.jpg", "C/IMG_2.png"]);
        assert_eq!(suchen("name:rechnung -#arbeit"), ["A/Rechnung-1.pdf"]);
        assert_eq!(suchen("geaendert:<2020-01-01"), Vec::<String>::new());
        assert_eq!(suchen("endung:pdf geaendert:>01.01.2000"), ["A/Rechnung-1.pdf", "B/Rechnung-2.pdf"]);
        assert_eq!(suchen("endung:pdf geaendert:>1j"), ["A/Rechnung-1.pdf"]);
        // Eine Regel genügt; Wörter gelten trotzdem
        assert_eq!(suchen("modus:oder anfang:img bewertung:>=4"), ["A/Brief.docx", "A/IMG_1.jpg", "C/IMG_2.png"]);
        assert_eq!(suchen("modus:oder bewertung:>=4 geaendert:>1j"), ["A/Brief.docx", "A/Rechnung-1.pdf"]);
        assert_eq!(suchen("modus:oder #arbeit endung:txt"), ["B/Rechnung-2.pdf", "B/notiz.txt"]);
        assert_eq!(suchen("rechnung modus:oder endung:docx geaendert:>1j"), ["A/Rechnung-1.pdf"]);
        // Mehrere Orte, ineinander nur einmal, und nicht im geöffneten Ordner
        let a = Anfrage::neu(&format!("art:dateien in:{0}/A in:{0}/A/ in:{0}", w.display())).unwrap();
        assert_eq!(a.orte.len(), 2);
        let a = Anfrage::neu(&format!("art:bilder in:\"{}\" in:{}", w.join("A").display(), w.join("C").display())).unwrap();
        let heim = w.join("gibt-es-nicht");
        let n = namen(&ueberall_suchen(&a, &w.join("B"), &heim, |_| false, false, 100, &AtomicBool::new(false)), w);
        assert_eq!(n.len(), 2);
        assert!(n.contains(&"A/IMG_1.jpg".to_string()) && n.contains(&"C/IMG_2.png".to_string()));
        // Ein Datum ohne Richtung und Unsinn bleiben Wörter
        assert!(Anfrage::neu("geaendert:2026-01-01").unwrap().kriterien.leer());
        assert!(Anfrage::neu("bewertung:9").unwrap().kriterien.leer());
    }

    #[test]
    fn im_inhalt_suchen() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::create_dir_all(w.join("Briefe/Steuer")).unwrap();
        fs::write(w.join("Briefe/an-amt.txt"), "Sehr geehrte Damen und Herren,\nanbei die Steuererklärung 2025.\n").unwrap();
        fs::write(w.join("Briefe/notiz.md"), "Einkaufen: Milch, Brot").unwrap();
        fs::write(w.join("Briefe/Steuer/bescheid.txt"), "Bescheid für 2025, Steuererklaerung geprüft").unwrap();
        fs::write(w.join("Briefe/binär.txt"), b"\0\0Steuererklarung").unwrap();
        fs::write(w.join("Briefe/film.mkv"), "Steuererklarung").unwrap();
        let v = Verzeichnis::aufbauen(w, &[]);
        let suchen = |text: &str| {
            let a = Anfrage::neu(text).unwrap();
            let live = live_suchen(w, &a, false, 100, usize::MAX, true, &AtomicBool::new(false));
            let aus_verzeichnis = v.suchen(&a, w, false, 100);
            let mut l = namen(&live, w);
            let mut av = namen(&aus_verzeichnis, w);
            l.sort();
            av.sort();
            assert_eq!(l, av, "{text}");
            l
        };
        // Umlaute und ihre Umschreibung finden sich gegenseitig; der Ordner „Steuer“ ist kein Treffer
        assert_eq!(suchen("inhalt:steuererklärung"), ["Briefe/Steuer/bescheid.txt", "Briefe/an-amt.txt"]);
        assert_eq!(suchen("inhalt:\"2025 geprüft\""), ["Briefe/Steuer/bescheid.txt"]);
        // Mit Wörtern im Namen und weiteren Regeln
        assert_eq!(suchen("amt inhalt:steuererklarung"), ["Briefe/an-amt.txt"]);
        assert_eq!(suchen("inhalt:steuererklarung endung:md"), Vec::<String>::new());
        assert_eq!(suchen("inhalt:milch inhalt:brot"), ["Briefe/notiz.md"]);
        assert_eq!(suchen("inhalt:milch inhalt:wurst"), Vec::<String>::new());
        // Eine Regel genügt: Name oder Inhalt
        assert_eq!(suchen("modus:oder inhalt:milch anfang:bescheid"), ["Briefe/Steuer/bescheid.txt", "Briefe/notiz.md"]);
        // Die Fundstelle kommt mit
        let a = Anfrage::neu("inhalt:Steuererklärung").unwrap();
        let t = v.suchen(&a, &w.join("Briefe"), false, 100);
        let amt = t.iter().find(|t| t.pfad.ends_with("an-amt.txt")).unwrap();
        assert_eq!(amt.ausschnitt.as_deref(), Some("anbei die Steuererklärung 2025."));
        // Im Netz wird nichts gelesen; abgebrochen auch nicht
        assert!(live_suchen(w, &a, false, 100, usize::MAX, false, &AtomicBool::new(false)).is_empty());
        assert!(v.suchen_bis(&a, w, false, 100, &AtomicBool::new(true)).is_empty());
        let heim = w.join("gibt-es-nicht");
        assert!(ueberall_suchen(&a, w, &heim, |_| true, false, 100, &AtomicBool::new(false)).is_empty());
        assert_eq!(ueberall_suchen(&a, w, &heim, |_| false, false, 100, &AtomicBool::new(false)).len(), 2);
        // Die Grenze gilt auch hier
        assert_eq!(v.suchen(&a, w, false, 1).len(), 1);
        // Leer ist kein Inhalt
        assert!(Anfrage::neu("inhalt:").unwrap().kriterien.inhalt.is_empty());
    }

    #[test]
    fn netz_und_kern_bleiben_draussen() {
        let mounts = "/dev/nvme0n1p2 / btrfs rw 0 0\nproc /proc proc rw 0 0\n\
            //nas/Medien /mnt/Medien\\040Archiv cifs rw 0 0\nkio-fuse /run/user/1000/kio-fuse-x fuse.kio-fuse rw 0 0\n\
            portal /run/user/1000/doc fuse.portal rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n";
        let aus = einhaengungen_auslassen(mounts);
        assert_eq!(
            aus,
            [PathBuf::from("/proc"), PathBuf::from("/mnt/Medien Archiv"), PathBuf::from("/run/user/1000/kio-fuse-x")]
        );
    }
}
