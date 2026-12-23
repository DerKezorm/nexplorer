//! Umbenennen in Serie wie im Finder: Text ersetzen, Text hinzufügen, ein Format mit Nummer und Datum, oder die
//! Schreibweise ändern. Erst eine Vorschau (alt → neu, mit allem, was nicht geht), dann das Umbenennen selbst in einem
//! Zug, der sich als Ganzes zurücknehmen lässt.
//!
//! Die Endung bleibt ab Werk unberührt („Bericht.pdf“: geändert wird „Bericht“); Ordner haben keine Endung. Tauschen
//! sich Namen innerhalb der Auswahl („a“ → „b“, „b“ → „a“), geht es über Zwischennamen; überschrieben wird nie.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::RegexBuilder;
use serde_json::Value;

use crate::dateiop::{self, Bericht};
use crate::fotogruppe;
use crate::{t, tf};

/// Die Platzhalter auf Englisch und wie sie sonst heißen; `{name}` und `{n}` sind in beiden Sprachen gleich
pub(crate) const ENGLISCH: [(&str, &str); 6] =
    [("date", "datum"), ("taken", "aufnahme"), ("year", "jahr"), ("month", "monat"), ("day", "tag"),
     ("folder", "ordner")];

/// Was mit jedem Namen geschieht
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Regel {
    /// `suchen` durch `durch` ersetzen, überall im Namen; wahlweise als regulärer Ausdruck (`$1` für Gruppen)
    Ersetzen { suchen: String, durch: String, gross_klein: bool, regex: bool },
    /// `text` vor oder hinter den Namen setzen
    Hinzufuegen { text: String, davor: bool },
    /// Ein neuer Name aus einem Muster: `{name}` alter Name, `{n}` laufende Nummer (ab `start`, mit mindestens
    /// `stellen` Ziffern), `{datum}` Änderungsdatum (2026-12-19), `{aufnahme}` Aufnahmedatum eines Fotos (sonst das
    /// Änderungsdatum), `{jahr}`, `{monat}`, `{tag}`, `{ordner}` Name des Ordners; auch auf Englisch ([`ENGLISCH`])
    Format { muster: String, start: u64, stellen: usize },
    Schreibweise(Schreibweise),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schreibweise {
    Klein,
    Gross,
    /// Jedes Wort mit großem Anfangsbuchstaben
    Woerter,
}

/// Eine Regel und ob die Endung mit dazugehört
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Auftrag {
    pub regel: Regel,
    pub mit_endung: bool,
}

impl Auftrag {
    /// Aus der Oberfläche: `{"art": "ersetzen"|"hinzufuegen"|"format"|"schreibweise", …, "mitEndung": bool}`
    pub fn aus_json(v: &Value) -> Result<Auftrag, String> {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let b = |k: &str| v[k].as_bool().unwrap_or(false);
        let regel = match v["art"].as_str().unwrap_or("") {
            "ersetzen" => Regel::Ersetzen { suchen: s("suchen"), durch: s("durch"), gross_klein: b("grossKlein"), regex: b("regex") },
            "hinzufuegen" => Regel::Hinzufuegen { text: s("text"), davor: b("davor") },
            "format" => Regel::Format {
                muster: s("muster"),
                start: v["start"].as_u64().unwrap_or(1),
                stellen: v["stellen"].as_u64().unwrap_or(1).clamp(1, 9) as usize,
            },
            "schreibweise" => Regel::Schreibweise(match v["wie"].as_str().unwrap_or("") {
                "gross" => Schreibweise::Gross,
                "woerter" => Schreibweise::Woerter,
                _ => Schreibweise::Klein,
            }),
            andere => return Err(tf!("Unbekannte Art „{andere}“.", andere)),
        };
        Ok(Auftrag { regel, mit_endung: b("mitEndung") })
    }
}

/// Eine Zeile der Vorschau
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zeile {
    pub pfad: PathBuf,
    pub alt: String,
    pub neu: String,
    /// Warum das nicht geht; dann wird nichts umbenannt
    pub problem: Option<String>,
}

impl Zeile {
    /// Bleibt, wie es ist
    pub fn gleich(&self) -> bool {
        self.alt == self.neu
    }
}

/// Stamm und Endung („Bericht.pdf“ → („Bericht“, „.pdf“)); „.bashrc“ ist ganz Stamm, „a.tar.gz“ hat „.tar.gz“
pub fn stamm_und_endung(name: &str, ordner: bool) -> (&str, &str) {
    if ordner {
        return (name, "");
    }
    let klein = name.to_lowercase();
    for doppelt in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if klein.ends_with(doppelt) && name.len() > doppelt.len() {
            let i = name.len() - doppelt.len();
            return (&name[..i], &name[i..]);
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// Jahr, Monat, Tag in der Ortszeit
pub(crate) fn ortsdatum(zeit: SystemTime) -> (i32, u32, u32) {
    let sekunden = match zeit.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    };
    // SAFETY: localtime_r mit gültigen Zeigern auf eigene Variablen
    let tm = unsafe {
        let t = sekunden as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32)
}

/// Aufnahmedatum aus EXIF („2024:06:01 14:03:22“), nur für Bilder
fn aufnahme(pfad: &Path) -> Option<(i32, u32, u32)> {
    let datei = fs::File::open(pfad).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut io::BufReader::new(datei)).ok()?;
    let feld = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTime, exif::In::PRIMARY))?;
    let text = feld.display_value().to_string();
    let teile: Vec<&str> = text.split(['-', ':', ' ']).collect();
    match teile.as_slice() {
        [j, m, t, ..] => Some((j.parse().ok()?, m.parse().ok()?, t.parse().ok()?)),
        _ => None,
    }
}

/// Wandelt einen Namensteil nach der Regel um; `nummer` zählt ab 0 durch die Auswahl
fn umwandeln(regel: &Regel, teil: &str, pfad: &Path, nummer: u64) -> Result<String, String> {
    Ok(match regel {
        Regel::Ersetzen { suchen, durch, gross_klein, regex } => {
            if suchen.is_empty() {
                return Ok(teil.to_string());
            }
            let muster = if *regex { suchen.clone() } else { regex::escape(suchen) };
            let re = RegexBuilder::new(&muster)
                .case_insensitive(!gross_klein)
                .build()
                .map_err(|_| t!("Der reguläre Ausdruck ist nicht gültig.").to_string())?;
            if *regex {
                // „$1_neu“ hieße für die Bibliothek: die Gruppe „1_neu“, die es nicht gibt. Gemeint ist Gruppe 1.
                let nummern = regex::Regex::new(r"\$\$|\$(\d+)").expect("festes Muster");
                let durch = nummern.replace_all(durch, |c: &regex::Captures| match c.get(1) {
                    Some(n) => format!("${{{}}}", n.as_str()),
                    None => "$$".to_string(),
                });
                re.replace_all(teil, durch.as_ref()).into_owned()
            } else {
                re.replace_all(teil, regex::NoExpand(durch)).into_owned()
            }
        }
        Regel::Hinzufuegen { text, davor } => {
            if *davor {
                format!("{text}{teil}")
            } else {
                format!("{teil}{text}")
            }
        }
        Regel::Format { muster, start, stellen } => {
            let geaendert = fs::symlink_metadata(pfad).and_then(|d| d.modified()).ok();
            let (j, m, t) = geaendert.map(ortsdatum).unwrap_or((1970, 1, 1));
            let mut deutsch = muster.clone();
            for (e, d) in ENGLISCH {
                deutsch = deutsch.replace(&format!("{{{e}}}"), &format!("{{{d}}}"));
            }
            let mut aus = deutsch.replace("{name}", teil);
            aus = aus.replace("{n}", &format!("{:0stellen$}", start + nummer, stellen = *stellen));
            aus = aus.replace("{datum}", &format!("{j:04}-{m:02}-{t:02}"));
            if aus.contains("{aufnahme}") {
                let (j, m, t) = aufnahme(pfad).unwrap_or((j, m, t));
                aus = aus.replace("{aufnahme}", &format!("{j:04}-{m:02}-{t:02}"));
            }
            aus = aus.replace("{jahr}", &format!("{j:04}")).replace("{monat}", &format!("{m:02}"));
            aus = aus.replace("{tag}", &format!("{t:02}"));
            let ordner = pfad.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
            aus.replace("{ordner}", &ordner.unwrap_or_default())
        }
        Regel::Schreibweise(Schreibweise::Klein) => teil.to_lowercase(),
        Regel::Schreibweise(Schreibweise::Gross) => teil.to_uppercase(),
        Regel::Schreibweise(Schreibweise::Woerter) => {
            let mut aus = String::with_capacity(teil.len());
            let mut anfang = true;
            for z in teil.chars() {
                if anfang && z.is_alphabetic() {
                    aus.extend(z.to_uppercase());
                } else {
                    aus.extend(z.to_lowercase());
                }
                anfang = match z {
                    // Im Wort („don’t“) beginnt danach keins, davor („’n Abend“) noch keins
                    '\'' | '’' => anfang,
                    // Zeichen, die auf dem vorigen sitzen: das „¨“ in einem „ü“ vom Mac
                    '\u{300}'..='\u{36f}' => false,
                    z => !z.is_alphanumeric(),
                };
            }
            aus
        }
    })
}

/// Setzt die Platzhalter von [`Regel::Format`] in `muster` ein; `teil` steht für `{name}`
pub fn einsetzen(muster: &str, teil: &str, pfad: &Path, nummer: u64) -> String {
    let regel = Regel::Format { muster: muster.to_string(), start: 0, stellen: 1 };
    umwandeln(&regel, teil, pfad, nummer).unwrap_or_default()
}

/// Der neue Name eines Eintrags
pub fn neuer_name(auftrag: &Auftrag, pfad: &Path, nummer: u64) -> Result<String, String> {
    let alt = pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ordner = fs::symlink_metadata(pfad).is_ok_and(|d| d.is_dir());
    if auftrag.mit_endung {
        return umwandeln(&auftrag.regel, &alt, pfad, nummer);
    }
    let (stamm, endung) = stamm_und_endung(&alt, ordner);
    Ok(format!("{}{endung}", umwandeln(&auftrag.regel, stamm, pfad, nummer)?))
}

/// Die Vorschau für `pfade` in dieser Reihenfolge (die Nummern zählen so): alt, neu und was nicht geht
pub fn vorschau(pfade: &[PathBuf], auftrag: &Auftrag) -> Vec<Zeile> {
    vorschau_gruppen(&pfade.iter().map(|p| vec![p.clone()]).collect::<Vec<_>>(), auftrag)
}

/// Neue Namen für die Dateien eines Fotos (fotogruppe.rs): Die Regel gilt dem Stamm der gezeigten Datei, alle bekommen
/// denselben neuen, die Endungen bleiben immer.
fn neue_namen(dateien: &[PathBuf], auftrag: &Auftrag, nummer: u64) -> Result<Vec<String>, String> {
    let [erste, _, ..] = dateien else {
        return dateien.iter().map(|p| neuer_name(auftrag, p, nummer).and_then(|n| dateiop::name_pruefen(&n))).collect();
    };
    let stamm = fotogruppe::stamm(dateien).unwrap_or_default().to_string_lossy().into_owned();
    let neu = dateiop::name_pruefen(&umwandeln(&auftrag.regel, &stamm, erste, nummer)?)?;
    let paare = fotogruppe::mit_stamm(dateien, neu.as_ref()).ok_or(t!("Die Dateien heißen nicht mehr gleich."))?;
    paare.iter().map(|(_, n)| dateiop::name_pruefen(&n.file_name().unwrap_or_default().to_string_lossy())).collect()
}

/// Wie [`vorschau`], mit Fotos aus mehreren Dateien: Jede Gruppe zählt als eine Nummer, und geht eine ihrer Dateien
/// nicht, geht keine.
pub fn vorschau_gruppen(gruppen: &[Vec<PathBuf>], auftrag: &Auftrag) -> Vec<Zeile> {
    let mut zeilen: Vec<Zeile> = Vec::with_capacity(gruppen.iter().map(Vec::len).sum());
    for (i, dateien) in gruppen.iter().enumerate() {
        let namen = neue_namen(dateien, auftrag, i as u64);
        for (k, pfad) in dateien.iter().enumerate() {
            let alt = pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            zeilen.push(match &namen {
                Ok(neu) => Zeile { pfad: pfad.clone(), alt, neu: neu[k].clone(), problem: None },
                Err(f) => Zeile { pfad: pfad.clone(), neu: alt.clone(), alt, problem: Some(f.clone()) },
            });
        }
    }
    // Doppelte Ziele in der Auswahl
    let mut ziele: HashMap<PathBuf, usize> = HashMap::new();
    for z in zeilen.iter().filter(|z| z.problem.is_none()) {
        *ziele.entry(z.pfad.with_file_name(&z.neu)).or_default() += 1;
    }
    for z in zeilen.iter_mut().filter(|z| z.problem.is_none() && !z.gleich()) {
        if ziele.get(&z.pfad.with_file_name(&z.neu)).copied().unwrap_or(0) > 1 {
            z.problem = Some(tf!("„{}“ entstünde mehrmals.", z.neu));
        }
    }
    // Ziele, die es schon gibt. Frei wird ein Platz nur, wenn sein Eintrag selbst umbenannt wird; kann der nicht, geht auch
    // nicht, wer darauf wartet, und so weiter die Kette entlang.
    let mut wartet_auf: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (i, z) in zeilen.iter().enumerate().filter(|(_, z)| !z.gleich()) {
        let ziel = z.pfad.with_file_name(&z.neu);
        if fs::symlink_metadata(&ziel).is_ok() && !dateiop::nur_schreibweise(&z.pfad, &ziel) {
            wartet_auf.entry(ziel).or_default().push(i);
        }
    }
    let stelle: HashMap<&Path, usize> = gruppen.iter().flatten().enumerate().map(|(i, p)| (p.as_path(), i)).collect();
    // Bei einem Foto aus mehreren Dateien gehen alle oder keine
    let mut foto: Vec<std::ops::Range<usize>> = Vec::with_capacity(zeilen.len());
    for dateien in gruppen {
        let ab = foto.len();
        foto.extend(std::iter::repeat_n(ab..ab + dateien.len(), dateien.len()));
    }
    let belegt = |i: &usize, zeilen: &mut Vec<Zeile>, offen: &mut Vec<usize>| {
        if zeilen[*i].problem.is_none() {
            zeilen[*i].problem = Some(tf!("„{}“ gibt es hier schon.", zeilen[*i].neu));
            offen.push(*i);
        }
    };
    let mut offen: Vec<usize> = (0..zeilen.len()).filter(|i| zeilen[*i].problem.is_some()).collect();
    for (ziel, wer) in &wartet_auf {
        // Dort liegt etwas, das nicht ausgewählt ist oder so bleibt, wie es heißt
        if stelle.get(ziel.as_path()).is_none_or(|i| zeilen[*i].gleich()) {
            wer.iter().for_each(|i| belegt(i, &mut zeilen, &mut offen));
        }
    }
    while let Some(i) = offen.pop() {
        for k in foto[i].clone() {
            if zeilen[k].problem.is_none() {
                zeilen[k].problem = zeilen[i].problem.clone();
                offen.push(k);
            }
        }
        for k in wartet_auf.get(&zeilen[i].pfad).into_iter().flatten() {
            belegt(k, &mut zeilen, &mut offen);
        }
    }
    zeilen
}

/// Benennt um, was die Vorschau ohne Problem ließ; `paare` sind (vorher, nachher) im selben Ordner. Bricht nichts
/// ab, wenn ein Eintrag scheitert; was klappte, steht in `quellen`/`ziele` des Berichts. Wer scheitert, behält seinen
/// alten Namen; hat den schon ein anderer bekommen, geht auch der auf seinen alten zurück.
pub fn ausfuehren(paare: &[(PathBuf, PathBuf)]) -> Bericht {
    struct Posten<'a> {
        vorher: &'a Path,
        nachher: &'a Path,
        /// Heißt vorübergehend so
        zwischen: Option<PathBuf>,
        fertig: bool,
    }
    let mut bericht = Bericht::default();
    let paare: Vec<&(PathBuf, PathBuf)> = paare.iter().filter(|(v, n)| v != n).collect();
    let quellen: HashSet<&Path> = paare.iter().map(|(v, _)| v.as_path()).collect();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Belegt ein Ziel die Quelle eines anderen Paars, erst alle auf Zwischennamen
    let ueber_zwischen = paare.iter().any(|(_, n)| quellen.contains(n.as_path()));
    let mut posten: Vec<Posten> = Vec::with_capacity(paare.len());
    for (i, (vorher, nachher)) in paare.into_iter().enumerate() {
        let zwischen = ueber_zwischen
            .then(|| vorher.with_file_name(crate::teile::versteckt(name(vorher).as_ref(), &format!(".nexplorer-{}-{i}", std::process::id()))));
        if let Some(Err(e)) = zwischen.as_ref().map(|z| dateiop::umbenennen_sicher(vorher, z)) {
            bericht.fehler.push(tf!("„{}“: {}", name(vorher), dateiop::fehlertext(&e)));
            continue;
        }
        posten.push(Posten { vorher, nachher, zwischen, fertig: false });
    }
    // Wer seinen neuen Platz schon hat
    let mut sitzt: HashMap<&Path, usize> = HashMap::new();
    for i in 0..posten.len() {
        let (vorher, nachher) = (posten[i].vorher, posten[i].nachher);
        let jetzt = posten[i].zwischen.as_deref().unwrap_or(vorher);
        let Err(e) = dateiop::umbenennen_genau(jetzt, nachher) else {
            posten[i].fertig = true;
            sitzt.insert(nachher, i);
            continue;
        };
        bericht.fehler.push(tf!("„{}“: {}", name(nachher), dateiop::fehlertext(&e)));
        // Vom Zwischennamen zurück an den alten Platz. Sitzt dort schon ein anderer, muss der auch zurück, und so weiter;
        // der letzte dieser Kette zuerst, sein alter Platz ist frei.
        let mut kette = vec![i];
        let mut platz = vorher;
        while let Some(k) = sitzt.remove(platz) {
            posten[k].fertig = false;
            platz = posten[k].vorher;
            kette.push(k);
        }
        for &k in kette.iter().rev() {
            let p = &posten[k];
            let Some(zwischen) = &p.zwischen else { continue };
            let jetzt = if k == i { zwischen.as_path() } else { p.nachher };
            if k != i {
                bericht.fehler.push(tf!("„{}“ gibt es hier schon.", name(p.nachher)));
            }
            if dateiop::umbenennen_sicher(jetzt, p.vorher).is_err() {
                bericht.fehler.push(tf!("„{}“ liegt noch als „{}“ da.", p.vorher.display(), jetzt.display()));
            }
        }
    }
    for p in posten.into_iter().filter(|p| p.fertig) {
        bericht.quellen.push(p.vorher.to_path_buf());
        bericht.ziele.push(p.nachher.to_path_buf());
        bericht.erledigt += 1;
    }
    bericht
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auftrag(v: Value) -> Auftrag {
        Auftrag::aus_json(&v).unwrap()
    }

    fn anlegen(ordner: &Path, namen: &[&str]) -> Vec<PathBuf> {
        namen
            .iter()
            .map(|n| {
                let p = ordner.join(n);
                if n.ends_with('/') {
                    fs::create_dir(&p).unwrap();
                } else {
                    fs::write(&p, n).unwrap();
                }
                PathBuf::from(p.to_string_lossy().trim_end_matches('/'))
            })
            .collect()
    }

    fn neu(z: &[Zeile]) -> Vec<&str> {
        z.iter().map(|z| z.neu.as_str()).collect()
    }

    #[test]
    fn woerter_gross_und_gruppen() {
        let woerter = Regel::Schreibweise(Schreibweise::Woerter);
        let u = |r: &Regel, t: &str| umwandeln(r, t, Path::new("/x"), 0).unwrap();
        // „für“ vom Mac: u und die Punkte getrennt
        assert_eq!(u(&woerter, "brief fu\u{308}r anna"), "Brief Fu\u{308}r Anna");
        assert_eq!(u(&woerter, "don’t DON'T stop"), "Don’t Don't Stop");
        assert_eq!(u(&woerter, "'hallo' a-b"), "'Hallo' A-B");
        let r = |durch: &str| Regel::Ersetzen { suchen: r"(\d+)".into(), durch: durch.into(), gross_klein: true, regex: true };
        assert_eq!(u(&r("$1_neu"), "IMG_12"), "IMG_12_neu");
        assert_eq!(u(&r("${1}x$$1"), "IMG_12"), "IMG_12x$1");
    }

    #[test]
    fn stamm_endung() {
        assert_eq!(stamm_und_endung("Bericht.pdf", false), ("Bericht", ".pdf"));
        assert_eq!(stamm_und_endung(".bashrc", false), (".bashrc", ""));
        assert_eq!(stamm_und_endung("a.b.c", false), ("a.b", ".c"));
        assert_eq!(stamm_und_endung("Sicherung.TAR.GZ", false), ("Sicherung", ".TAR.GZ"));
        assert_eq!(stamm_und_endung("Fotos.2024", true), ("Fotos.2024", ""));
    }

    #[test]
    fn fotos_aus_mehreren_dateien() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a.JPG", "a.CR3", "a.CR3.xmp", "b.txt", "c.jpg", "c.dng", "neu 3.dng"]);
        let gruppen = [p[..3].to_vec(), p[3..4].to_vec(), p[4..6].to_vec()];
        let format = serde_json::json!({"art": "format", "muster": "neu {n}", "start": 1});
        let z = vorschau_gruppen(&gruppen, &auftrag(format));
        assert_eq!(neu(&z), ["neu 1.JPG", "neu 1.CR3", "neu 1.CR3.xmp", "neu 2.txt", "neu 3.jpg", "neu 3.dng"]);
        // Eine Datei des dritten geht nicht: dann auch die andere nicht
        let probleme: Vec<bool> = z.iter().map(|z| z.problem.is_some()).collect();
        assert_eq!(probleme, [false, false, false, false, true, true]);
        // Die Endungen eines Fotos bleiben auch bei „mit Endung“, die der einzelnen Datei nicht
        let gross = serde_json::json!({"art": "schreibweise", "wie": "gross", "mitEndung": true});
        assert_eq!(neu(&vorschau_gruppen(&gruppen, &auftrag(gross))), ["A.JPG", "A.CR3", "A.CR3.xmp", "B.TXT", "C.jpg", "C.dng"]);
        let leer = serde_json::json!({"art": "ersetzen", "suchen": "a", "durch": ""});
        assert!(vorschau_gruppen(&gruppen, &auftrag(leer))[..3].iter().all(|z| z.problem.is_some()), "nichts vor der Endung");
    }

    #[test]
    fn ersetzen_hinzufuegen_schreibweise() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["IMG_001.JPG", "img_002.jpg", "Urlaub.img/"]);
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "img", "durch": "Foto"})));
        assert_eq!(neu(&z), ["Foto_001.JPG", "Foto_002.jpg", "Urlaub.Foto"], "ohne Groß/klein, Ordner ohne Endung");
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "img", "durch": "x", "grossKlein": true})));
        assert_eq!(neu(&z), ["IMG_001.JPG", "x_002.jpg", "Urlaub.x"]);
        // Die Endung bleibt, außer sie soll mit
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "jpg", "durch": "jpeg"})));
        assert_eq!(neu(&z), ["IMG_001.JPG", "img_002.jpg", "Urlaub.img"]);
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "jpg", "durch": "jpeg", "mitEndung": true})));
        assert_eq!(neu(&z), ["IMG_001.jpeg", "img_002.jpeg", "Urlaub.img"]);
        // Regulärer Ausdruck mit Gruppe; ohne regex ist $1 nur Text
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "ersetzen", "suchen": r"_(\d+)", "durch": "-$1", "regex": true})));
        assert_eq!(neu(&z), ["IMG-001.JPG", "img-002.jpg", "Urlaub.img"]);
        let z = vorschau(&p[..1], &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "_", "durch": "$1"})));
        assert_eq!(neu(&z), ["IMG$1001.JPG"]);
        let z = vorschau(&p[..1], &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "(", "durch": "", "regex": true})));
        assert!(z[0].problem.as_deref().unwrap().contains("regulär"));
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "hinzufuegen", "text": "2024 ", "davor": true})));
        assert_eq!(neu(&z), ["2024 IMG_001.JPG", "2024 img_002.jpg", "2024 Urlaub.img"]);
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "hinzufuegen", "text": " (alt)"})));
        assert_eq!(neu(&z), ["IMG_001 (alt).JPG", "img_002 (alt).jpg", "Urlaub.img (alt)"]);
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "schreibweise", "wie": "woerter"})));
        assert_eq!(neu(&z), ["Img_001.JPG", "Img_002.jpg", "Urlaub.Img"]);
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "schreibweise", "wie": "klein", "mitEndung": true})));
        assert_eq!(neu(&z), ["img_001.jpg", "img_002.jpg", "urlaub.img"]);
        assert!(z[1].gleich() && z[1].problem.is_none());
    }

    #[test]
    fn format_mit_nummer_und_datum() {
        let t = tempfile::tempdir().unwrap();
        let ordner = t.path().join("Rom");
        fs::create_dir(&ordner).unwrap();
        let p = anlegen(&ordner, &["b.jpg", "a.png"]);
        let zeit = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_781_000_000);
        fs::File::options().write(true).open(&p[0]).unwrap().set_modified(zeit).unwrap();
        let (j, m, d) = ortsdatum(zeit);
        let a = auftrag(serde_json::json!({"art": "format", "muster": "{ordner} {n} {name} {datum}", "start": 9, "stellen": 3}));
        let z = vorschau(&p, &a);
        assert_eq!(z[0].neu, format!("Rom 009 b {j:04}-{m:02}-{d:02}.jpg"));
        assert!(z[1].neu.starts_with("Rom 010 a "), "{}", z[1].neu);
        let e = serde_json::json!({"art": "format", "muster": "{folder} {n} {name} {date} {year}{month}{day}"});
        let auf_deutsch = serde_json::json!({"art": "format", "muster": "{ordner} {n} {name} {datum} {jahr}{monat}{tag}"});
        assert_eq!(vorschau(&p, &auftrag(e)), vorschau(&p, &auftrag(auf_deutsch)));
        // Ein Name mit einem englischen Platzhalter darin bleibt, wie er ist
        assert_eq!(einsetzen("{name}", "a {date}", &p[0], 0), "a {date}");
        // Ohne Foto fällt {aufnahme} auf das Änderungsdatum zurück
        let z = vorschau(&p[..1], &auftrag(serde_json::json!({"art": "format", "muster": "{aufnahme}"})));
        assert_eq!(z[0].neu, format!("{j:04}-{m:02}-{d:02}.jpg"));
    }

    #[test]
    fn probleme_in_der_vorschau() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a.txt", "b.txt", "c.txt"]);
        anlegen(t.path(), &["neu.txt"]);
        // Alle drei hießen gleich
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "format", "muster": "gleich"})));
        assert!(z.iter().all(|z| z.problem.as_deref() == Some("„gleich.txt“ entstünde mehrmals.")), "{z:?}");
        // Ziel gibt es schon (und es wird nicht selbst umbenannt)
        let z = vorschau(&p[..1], &auftrag(serde_json::json!({"art": "format", "muster": "neu"})));
        assert_eq!(z[0].problem.as_deref(), Some("„neu.txt“ gibt es hier schon."));
        // Aber ein Ziel, das selbst seinen Namen abgibt, ist frei
        let z = vorschau(&p[..2], &auftrag(serde_json::json!({"art": "ersetzen", "suchen": "a", "durch": "b", "mitEndung": false})));
        assert_eq!(z[0].neu, "b.txt");
        assert!(z[0].problem.is_some(), "b.txt bleibt aber, also doppelt");
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "hinzufuegen", "text": "/"})));
        assert!(z.iter().all(|z| z.problem.as_deref().unwrap().contains("Schrägstrich")));
    }

    #[test]
    fn tauschen_ueber_zwischennamen_und_zurueck() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a", "b", "c"]);
        // a → b, b → c, c → a: ein Kreis
        let paare = vec![(p[0].clone(), p[1].clone()), (p[1].clone(), p[2].clone()), (p[2].clone(), p[0].clone())];
        let b = ausfuehren(&paare);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(b.erledigt, 3);
        assert_eq!(fs::read_to_string(&p[1]).unwrap(), "a");
        assert_eq!(fs::read_to_string(&p[2]).unwrap(), "b");
        assert_eq!(fs::read_to_string(&p[0]).unwrap(), "c");
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 3, "keine Zwischennamen übrig");
        // Zurück wie Strg+Z: dieselben Paare andersherum
        let zurueck: Vec<_> = b.ziele.iter().cloned().zip(b.quellen.iter().cloned()).collect();
        assert!(ausfuehren(&zurueck).fehler.is_empty());
        for (pfad, inhalt) in p.iter().zip(["a", "b", "c"]) {
            assert_eq!(fs::read_to_string(pfad).unwrap(), inhalt);
        }
    }

    #[test]
    fn kette_auf_einen_belegten_platz() {
        let t = tempfile::tempdir().unwrap();
        let namen = ["Bild 1.jpg", "Bild 2.jpg", "Bild 3.jpg", "Bild 4.jpg"];
        let p = anlegen(t.path(), &namen);
        // Bild 4 ist nicht ausgewählt: Bild 3 kann nicht weg, also auch 2 und 1 nicht. Auch wenn die Vorschau davon nichts
        // wusste, bleibt alles, wo es war, und nichts ist versteckt.
        for ausgewaehlt in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [0, 2, 1]] {
            let paare: Vec<_> = ausgewaehlt.iter().map(|i: &usize| (p[*i].clone(), p[*i + 1].clone())).collect();
            let b = ausfuehren(&paare);
            assert_eq!((b.erledigt, b.fehler.len(), b.ziele.len()), (0, 3, 0), "{ausgewaehlt:?} {:?}", b.fehler);
            assert_eq!(fs::read_dir(t.path()).unwrap().count(), 4);
            for (pfad, inhalt) in p.iter().zip(namen) {
                assert_eq!(fs::read_to_string(pfad).unwrap(), inhalt, "{ausgewaehlt:?}");
            }
        }
        let format = serde_json::json!({"art": "format", "muster": "Bild {n}", "start": 2});
        let z = vorschau(&p[..3], &auftrag(format.clone()));
        let texte: Vec<_> = z.iter().map(|z| z.problem.clone().unwrap_or_default()).collect();
        assert_eq!(texte, [2, 3, 4].map(|n| format!("„Bild {n}.jpg“ gibt es hier schon.")));
        // Mit allen vieren ist der letzte Platz frei
        assert!(vorschau(&p, &auftrag(format)).iter().all(|z| z.problem.is_none()));
        // Reißt ein Foto aus zwei Dateien ab, dann auch, wer auf seine andere Datei wartet
        let p = anlegen(t.path(), &["f 1.jpg", "f 2.jpg", "f 2.dng", "f 3.dng"]);
        let gruppen = [p[..1].to_vec(), p[1..3].to_vec()];
        let format = serde_json::json!({"art": "format", "muster": "f {n}", "start": 2});
        assert!(vorschau_gruppen(&gruppen, &auftrag(format)).iter().all(|z| z.problem.is_some()));
    }

    #[test]
    fn kette_neben_anderen() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a", "b", "x", "belegt"]);
        // a → b, b → belegt (geht nicht), x → y geht trotzdem
        let y = t.path().join("y");
        let b = ausfuehren(&[(p[0].clone(), p[1].clone()), (p[2].clone(), y.clone()), (p[1].clone(), p[3].clone())]);
        assert_eq!((b.erledigt, &b.quellen, &b.ziele), (1, &vec![p[2].clone()], &vec![y.clone()]), "{:?}", b.fehler);
        for (pfad, inhalt) in [(&p[0], "a"), (&p[1], "b"), (&y, "x"), (&p[3], "belegt")] {
            assert_eq!(fs::read_to_string(pfad).unwrap(), inhalt);
        }
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 4);
    }

    #[test]
    fn zweiter_name_derselben_datei_ist_vergeben() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a"]);
        let b = t.path().join("b");
        fs::hard_link(&p[0], &b).unwrap();
        let z = vorschau(&p, &auftrag(serde_json::json!({"art": "format", "muster": "b"})));
        assert_eq!(z[0].problem.as_deref(), Some("„b“ gibt es hier schon."));
        let e = ausfuehren(&[(p[0].clone(), b.clone())]);
        assert_eq!((e.erledigt, e.fehler.len()), (0, 1), "{:?}", e.fehler);
        assert!(p[0].exists() && b.exists());
        // Gibt der zweite seinen Namen selbst ab, geht es
        let c = t.path().join("c");
        let e = ausfuehren(&[(p[0].clone(), b.clone()), (b.clone(), c.clone())]);
        assert_eq!((e.erledigt, e.fehler.len()), (2, 0), "{:?}", e.fehler);
        assert!(!p[0].exists() && b.exists() && c.exists());
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 2);
    }

    #[test]
    fn ueberschreibt_nie() {
        let t = tempfile::tempdir().unwrap();
        let p = anlegen(t.path(), &["a", "b", "frei"]);
        // Inzwischen belegt: a → b scheitert, frei → neu klappt, b bleibt b
        let b = ausfuehren(&[(p[0].clone(), p[1].clone()), (p[2].clone(), t.path().join("neu"))]);
        assert_eq!(b.fehler.len(), 1, "{:?}", b.fehler);
        assert_eq!(b.erledigt, 1);
        assert_eq!(fs::read_to_string(&p[0]).unwrap(), "a");
        assert_eq!(fs::read_to_string(&p[1]).unwrap(), "b");
        assert_eq!(fs::read_to_string(t.path().join("neu")).unwrap(), "frei");
    }
}
