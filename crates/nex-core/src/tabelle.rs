//! Tabellen zum Ansehen (Schnellansicht): Excel (xlsx), OpenDocument (ods) und CSV, als Zeilen aus Text. Gelesen wird nur
//! der Anfang ([`ZEILEN`], [`SPALTEN`], [`BLAETTER`]), und nur, was schon ausgerechnet in der Datei steht: Formeln führt
//! hier nichts aus.

use std::path::Path;
use std::process::Command;

use crate::begrenzt;
use crate::inhalt::entitaeten;
use crate::{sprache, t, tf};

pub const ZEILEN: usize = 1000;
pub const SPALTEN: usize = 60;
pub const BLAETTER: usize = 12;
/// Ein Teil einer Excel- oder OpenDocument-Datei, ausgepackt
const TEIL_GRENZE: u64 = 32 * 1024 * 1024;
/// So viele Zeichen einer Zelle
const ZELLE: usize = 300;

#[derive(Debug, Default, PartialEq)]
pub struct Blatt {
    pub name: String,
    pub zeilen: Vec<Vec<String>>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Tabelle {
    pub blaetter: Vec<Blatt>,
    /// Es gibt mehr, als hier steht
    pub gekuerzt: bool,
}

impl Tabelle {
    /// Für QML: `{gekuerzt, blaetter: [{name, breiten: [Zeichen], zeilen: [[Text]]}]}`
    pub fn als_json(&self) -> String {
        let blaetter: Vec<_> = self
            .blaetter
            .iter()
            .map(|b| {
                let spalten = b.zeilen.iter().map(Vec::len).max().unwrap_or(0);
                let breiten: Vec<usize> = (0..spalten)
                    .map(|s| b.zeilen.iter().filter_map(|z| z.get(s)).map(|z| z.chars().count()).max().unwrap_or(0).clamp(3, 40))
                    .collect();
                serde_json::json!({ "name": b.name, "breiten": breiten, "zeilen": b.zeilen })
            })
            .collect();
        serde_json::json!({ "gekuerzt": self.gekuerzt, "blaetter": blaetter }).to_string()
    }
}

/// Die Tabelle einer Datei nach ihrer Endung (`klein`: der Name in Kleinbuchstaben); `None`, wenn es keine ist oder sie
/// sich nicht lesen lässt (alte `.xls`, mit Passwort)
pub fn lesen(pfad: &Path, klein: &str) -> Option<Tabelle> {
    let t = match klein.rsplit_once('.')?.1 {
        "xlsx" | "xlsm" => xlsx(&|teil| auspacken(pfad, teil))?,
        "ods" | "ots" => ods(&auspacken(pfad, "content.xml")?),
        "csv" | "tsv" => {
            let daten = begrenzt_lesen(pfad)?;
            csv(&daten.0, daten.1)?
        }
        _ => return None,
    };
    t.blaetter.iter().any(|b| !b.zeilen.is_empty()).then_some(t)
}

fn auspacken(pfad: &Path, teil: &str) -> Option<String> {
    let mut c = Command::new("bsdtar");
    c.arg("-xOf").arg(pfad).arg(teil);
    let aus = begrenzt::ausgabe(&c, 20, TEIL_GRENZE)?;
    (!aus.daten.is_empty()).then(|| String::from_utf8_lossy(&aus.daten).into_owned())
}

/// Der Anfang einer CSV-Datei; ältere aus Windows-Programmen sind Latin-1
fn begrenzt_lesen(pfad: &Path) -> Option<(String, bool)> {
    if let Some(t) = crate::schnellansicht::text_lesen(pfad) {
        return Some(t);
    }
    let daten = begrenzt::datei(pfad, crate::schnellansicht::GRENZE as u64).ok()?;
    (!daten.contains(&0)).then(|| (daten.iter().map(|b| if *b == 0x80 { '€' } else { *b as char }).collect(), false))
}

// ---- XML ----

struct Marke<'a> {
    /// ohne Namensraum
    name: &'a str,
    angaben: &'a str,
    zu: bool,
    /// `<x/>`
    leer: bool,
}

impl Marke<'_> {
    fn angabe(&self, name: &str) -> Option<String> {
        let mut rest = self.angaben;
        while let Some(i) = rest.find('=') {
            let schluessel = rest[..i].trim();
            let wert = rest[i + 1..].trim_start();
            let ende = wert.chars().next().filter(|z| matches!(z, '"' | '\''))?;
            let (wert, danach) = wert[1..].split_once(ende)?;
            if schluessel == name || schluessel.rsplit(':').next() == Some(name) {
                let mut aus = String::new();
                entitaeten(wert, &mut aus);
                return Some(aus);
            }
            rest = danach;
        }
        None
    }
}

/// Geht durch das XML: je Marke der Text davor und sie selbst. `false` hält an.
fn durchgehen<'a>(xml: &'a str, mut tun: impl FnMut(&'a str, Marke<'a>) -> bool) {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        let Some(j) = rest[i..].find('>') else { return };
        let (davor, innen) = (&rest[..i], &rest[i + 1..i + j]);
        rest = &rest[i + j + 1..];
        let zu = innen.starts_with('/');
        let leer = innen.ends_with('/');
        let innen = innen.trim_matches('/');
        let (name, angaben) = innen.split_once(char::is_whitespace).unwrap_or((innen, ""));
        if !tun(davor, Marke { name: name.rsplit(':').next().unwrap_or(name), angaben, zu, leer }) {
            return;
        }
    }
}

fn einzeilig(text: &str) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.char_indices().nth(ZELLE) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t,
    }
}

fn setzen(zeile: &mut Vec<String>, spalte: usize, wert: String) {
    if wert.is_empty() || spalte >= SPALTEN {
        return;
    }
    if zeile.len() <= spalte {
        zeile.resize(spalte + 1, String::new());
    }
    zeile[spalte] = wert;
}

// ---- Excel ----

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Format {
    datum: bool,
    zeit: bool,
    prozent: bool,
    euro: bool,
    /// Feste Nachkommastellen
    stellen: Option<usize>,
}

fn format_aus(nummer: u32, code: Option<&str>) -> Format {
    let stellen = |n| Format { stellen: Some(n), ..Default::default() };
    let Some(code) = code else {
        return match nummer {
            1 | 3 | 37 | 38 => stellen(0),
            2 | 4 | 39 | 40 => stellen(2),
            7 | 8 | 44 => Format { euro: true, ..stellen(2) },
            5 | 6 | 42 => Format { euro: true, ..stellen(0) },
            9 => Format { prozent: true, ..stellen(0) },
            10 => Format { prozent: true, ..stellen(2) },
            14..=17 => Format { datum: true, ..Default::default() },
            18..=21 | 45..=47 => Format { zeit: true, ..Default::default() },
            22 => Format { datum: true, zeit: true, ..Default::default() },
            _ => Format::default(),
        };
    };
    // Nur der erste Abschnitt (positive Zahlen), ohne Text in Anführungszeichen, [Farben] und \-Zeichen
    let (mut nackt, mut zitat, mut klammer, mut auslassen) = (String::new(), false, false, false);
    for z in code.chars() {
        match z {
            _ if auslassen => auslassen = false,
            '"' => zitat = !zitat,
            _ if zitat => {}
            '[' => klammer = true,
            ']' => klammer = false,
            _ if klammer => {}
            '\\' | '_' | '*' => auslassen = true,
            ';' => break,
            z => nackt.push(z.to_ascii_lowercase()),
        }
    }
    let euro = code.contains('€') || code.contains("EUR");
    let zahl = nackt.contains(['0', '#']);
    let nach = nackt.split_once('.').map_or(0, |(_, n)| n.chars().take_while(|c| *c == '0').count());
    Format {
        datum: !zahl && nackt.contains(['y', 'd', 'j', 't']),
        zeit: nackt.contains('h') || (!zahl && nackt.contains('s')),
        prozent: nackt.contains('%'),
        euro,
        stellen: zahl.then_some(nach),
    }
}

/// Je Zellformat (`s="3"`), wie sein Wert zu zeigen ist
fn formate(styles: &str) -> Vec<Format> {
    let mut eigene: Vec<(u32, String)> = Vec::new();
    let mut aus = Vec::new();
    let mut drin = false;
    durchgehen(styles, |_, m| {
        let nummer = |m: &Marke| m.angabe("numFmtId").and_then(|n| n.parse().ok()).unwrap_or(0);
        match m.name {
            "numFmt" => eigene.push((nummer(&m), m.angabe("formatCode").unwrap_or_default())),
            "cellXfs" => drin = !m.zu,
            "xf" if drin && !m.zu => {
                let n = nummer(&m);
                aus.push(format_aus(n, eigene.iter().find(|(e, _)| *e == n).map(|(_, c)| c.as_str())));
            }
            _ => {}
        }
        true
    });
    aus
}

/// Tag 0 ist der 30.12.1899 (so gerechnet stimmen alle Tage ab März 1900)
fn datum(tage: i64) -> String {
    // Aus Tagen seit 1970 (Howard Hinnant, civil_from_days)
    let z = tage - 25569 + 719468;
    let aera = z.div_euclid(146097);
    let t = z.rem_euclid(146097);
    let j = (t - t / 1460 + t / 36524 - t / 146096) / 365;
    let im_jahr = t - (365 * j + j / 4 - j / 100);
    let m = (5 * im_jahr + 2) / 153;
    let tag = im_jahr - (153 * m + 2) / 5 + 1;
    let monat = if m < 10 { m + 3 } else { m - 9 };
    let jahr = j + aera * 400 + i64::from(monat <= 2);
    let (tag, monat) = (format!("{tag:02}"), format!("{monat:02}"));
    tf!("{tag}.{monat}.{jahr}", tag, monat, jahr)
}

/// „-1234.5“ mit dem Komma der Sprache
fn mit_komma(text: &str) -> String {
    text.replace('.', sprache::dezimal(0.0, 1).trim_matches('0'))
}

fn zahl(roh: &str, f: Format, ab_1904: bool) -> String {
    let Ok(wert) = roh.trim().parse::<f64>() else { return roh.to_string() };
    if (f.datum || f.zeit) && (0.0..2_958_466.0).contains(&wert) {
        let sekunden = (wert * 86400.0).round() as i64;
        let (tage, rest) = (sekunden.div_euclid(86400) + if ab_1904 { 1462 } else { 0 }, sekunden.rem_euclid(86400));
        // Eine Dauer über einen Tag hinaus zählt die Stunden weiter
        let stunden = if f.datum { rest / 3600 } else { sekunden / 3600 };
        let zeit = format!("{stunden:02}:{:02}", rest / 60 % 60);
        return match (f.datum, f.zeit) {
            (true, true) => format!("{} {zeit}", datum(tage)),
            (true, false) => datum(tage),
            _ => zeit,
        };
    }
    let wert = if f.prozent { wert * 100.0 } else { wert };
    let text = match f.stellen {
        Some(n) => format!("{wert:.n$}"),
        None if wert != 0.0 && !(1e-9..1e15).contains(&wert.abs()) => return mit_komma(roh),
        // 0.30000000000000004 ist 0,3
        None => format!("{wert:.9}").trim_end_matches('0').trim_end_matches('.').to_string(),
    };
    let (minus, text) = text.strip_prefix('-').map_or(("", text.as_str()), |t| ("-", t));
    let (ganz, nach) = text.split_once('.').unwrap_or((text, ""));
    // Ohne eigenes Format keine Tausenderpunkte: Es kann eine Jahreszahl oder Kundennummer sein
    let punkte = f.stellen.is_some() && (f.euro || !nach.is_empty());
    let ganz = ganz.parse::<u64>().ok().filter(|_| punkte).map_or_else(|| ganz.to_string(), sprache::zahl);
    let nach = if nach.is_empty() { String::new() } else { mit_komma(&format!(".{nach}")) };
    format!("{minus}{ganz}{nach}{}", if f.prozent { " %" } else if f.euro { " €" } else { "" })
}

/// Alle Texte, auf die Zellen verweisen
fn texte(xml: &str) -> Vec<String> {
    let mut aus = Vec::new();
    let (mut text, mut im_text, mut laut) = (String::new(), false, false);
    durchgehen(xml, |davor, m| {
        if im_text && !laut {
            entitaeten(davor, &mut text);
        }
        match m.name {
            "t" => im_text = !m.zu && !m.leer,
            // Lautschrift über japanischen Zeichen
            "rPh" => laut = !m.zu && !m.leer,
            "si" if m.zu || m.leer => aus.push(einzeilig(&std::mem::take(&mut text))),
            _ => {}
        }
        true
    });
    aus
}

/// „BC12“ → 54
fn spalte(stelle: &str) -> Option<usize> {
    let mut n = 0usize;
    for z in stelle.bytes().take_while(u8::is_ascii_alphabetic).take(4) {
        n = n * 26 + (z.to_ascii_uppercase() - b'A' + 1) as usize;
    }
    n.checked_sub(1)
}

fn blatt(xml: &str, texte: &[String], formate: &[Format], ab_1904: bool) -> (Vec<Vec<String>>, bool) {
    let mut zeilen: Vec<Vec<String>> = Vec::new();
    let (mut zeile, mut nummer, mut stelle) = (Vec::new(), 0usize, 0usize);
    let (mut art, mut format, mut wert, mut im_wert) = (String::new(), Format::default(), String::new(), false);
    let mut gekuerzt = false;
    durchgehen(xml, |davor, m| {
        if im_wert {
            entitaeten(davor, &mut wert);
        }
        match (m.name, m.zu) {
            ("row", false) => {
                // Leere Zeilen stehen nicht in der Datei, nur ihre Nummer fehlt
                nummer = m.angabe("r").and_then(|r| r.parse::<usize>().ok()).map_or(nummer + 1, |r| r.max(nummer + 1));
                // Mehr zeigt sie nicht; eine riesige Nummer liefe sonst über
                nummer = nummer.min(ZEILEN + 1);
                stelle = 0;
                zeile = Vec::new();
            }
            ("row", true) if nummer > ZEILEN => {
                gekuerzt = true;
                return false;
            }
            ("row", true) if zeile.iter().any(|z: &String| !z.is_empty()) => {
                zeilen.resize(nummer - 1, Vec::new());
                zeilen.push(std::mem::take(&mut zeile));
            }
            ("c", false) => {
                stelle = m.angabe("r").and_then(|r| spalte(&r)).unwrap_or(stelle);
                art = m.angabe("t").unwrap_or_default();
                format = m.angabe("s").and_then(|s| formate.get(s.parse::<usize>().ok()?)).copied().unwrap_or_default();
                wert.clear();
                stelle += usize::from(m.leer);
            }
            ("v" | "t", zu) => im_wert = !zu && !m.leer,
            ("c", true) => {
                let text = match art.as_str() {
                    "s" => wert.trim().parse::<usize>().ok().and_then(|i| texte.get(i)).cloned().unwrap_or_default(),
                    "b" => if wert.trim() == "1" { t!("WAHR").into() } else { t!("FALSCH").into() },
                    "" | "n" => if wert.trim().is_empty() { String::new() } else { zahl(&wert, format, ab_1904) },
                    _ => einzeilig(&wert),
                };
                gekuerzt |= stelle >= SPALTEN && !text.is_empty();
                setzen(&mut zeile, stelle, text);
                stelle += 1;
            }
            _ => {}
        }
        true
    });
    (zeilen, gekuerzt)
}

fn xlsx(teil: &dyn Fn(&str) -> Option<String>) -> Option<Tabelle> {
    let mappe = teil("xl/workbook.xml")?;
    let (mut namen, mut ab_1904) = (Vec::new(), false);
    durchgehen(&mappe, |_, m| {
        match m.name {
            "workbookPr" => ab_1904 |= matches!(m.angabe("date1904").as_deref(), Some("1" | "true")),
            // Ausgeblendete Blätter zeigt Excel auch nicht
            "sheet" if !m.zu && m.angabe("state").is_none_or(|s| s == "visible") => {
                namen.push((m.angabe("name").unwrap_or_default(), verweis(m.angaben)));
            }
            _ => {}
        }
        true
    });
    let mut ziele: Vec<(String, String)> = Vec::new();
    durchgehen(&teil("xl/_rels/workbook.xml.rels").unwrap_or_default(), |_, m| {
        if let (Some(id), Some(ziel)) = (m.angabe("Id"), m.angabe("Target")) {
            ziele.push((id, ziel));
        }
        true
    });
    let texte = teil("xl/sharedStrings.xml").map(|t| texte(&t)).unwrap_or_default();
    let formate = teil("xl/styles.xml").map(|t| formate(&t)).unwrap_or_default();
    let mut aus = Tabelle { gekuerzt: namen.len() > BLAETTER, ..Default::default() };
    for (name, id) in namen.into_iter().take(BLAETTER) {
        let Some((_, ziel)) = ziele.iter().find(|(i, _)| *i == id) else { continue };
        let ziel = ziel.strip_prefix('/').map_or_else(|| format!("xl/{ziel}"), str::to_string);
        // Diagrammblätter und Zeichen, die für bsdtar Muster wären
        if !ziel.contains("worksheets/") || ziel.contains(['*', '?', '[', '\\']) {
            continue;
        }
        let (zeilen, gekuerzt) = blatt(&teil(&ziel).unwrap_or_default(), &texte, &formate, ab_1904);
        aus.gekuerzt |= gekuerzt;
        aus.blaetter.push(Blatt { name, zeilen });
    }
    Some(aus)
}

/// `r:id`, nicht zu verwechseln mit `sheetId`
fn verweis(angaben: &str) -> String {
    Marke { name: "", angaben, zu: false, leer: false }.angabe("id").unwrap_or_default()
}

// ---- OpenDocument ----

fn ods(xml: &str) -> Tabelle {
    let mut aus = Tabelle::default();
    let (mut zeile, mut mal, mut stelle, mut breit) = (Vec::new(), 1usize, 0usize, 1usize);
    let (mut text, mut in_zelle, mut im_absatz, mut notiz) = (String::new(), false, false, false);
    durchgehen(xml, |davor, m| {
        if in_zelle && im_absatz && !notiz {
            entitaeten(davor, &mut text);
        }
        let zahl = |name: &str| m.angabe(name).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1);
        match (m.name, m.zu) {
            ("table", false) => {
                if aus.blaetter.len() == BLAETTER {
                    aus.gekuerzt = true;
                    return false;
                }
                aus.blaetter.push(Blatt { name: m.angabe("name").unwrap_or_default(), zeilen: Vec::new() });
            }
            ("table-row", false) => {
                (zeile, stelle) = (Vec::new(), 0);
                mal = zahl("number-rows-repeated");
            }
            ("table-row", true) => {
                let Some(b) = aus.blaetter.last_mut() else { return true };
                let platz = ZEILEN - b.zeilen.len();
                aus.gekuerzt |= mal > platz && zeile.iter().any(|z: &String| !z.is_empty());
                for _ in 0..mal.min(platz) {
                    b.zeilen.push(zeile.clone());
                }
            }
            ("table-cell" | "covered-table-cell", false) => {
                breit = zahl("number-columns-repeated");
                text.clear();
                in_zelle = !m.leer;
                stelle += if m.leer { breit } else { 0 };
            }
            ("table-cell" | "covered-table-cell", true) => {
                let wert = einzeilig(&text);
                aus.gekuerzt |= !wert.is_empty() && stelle + breit > SPALTEN;
                for s in stelle..(stelle + breit).min(SPALTEN) {
                    setzen(&mut zeile, s, wert.clone());
                }
                stelle += breit;
                in_zelle = false;
            }
            ("annotation", zu) => notiz = !zu && !m.leer,
            ("p", zu) => {
                im_absatz = !zu && !m.leer;
                text.push(' ');
            }
            ("s" | "tab" | "line-break", _) => text.push(' '),
            _ => {}
        }
        true
    });
    for b in &mut aus.blaetter {
        while b.zeilen.last().is_some_and(Vec::is_empty) {
            b.zeilen.pop();
        }
    }
    aus
}

// ---- CSV ----

/// `None`, wenn es nur eine Spalte gibt: dann ist es als Text besser zu lesen
fn csv(text: &str, abgeschnitten: bool) -> Option<Tabelle> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Das Trennzeichen, das in der ersten Zeile am häufigsten steht (außerhalb von Anführungszeichen)
    let mut zitat = false;
    let kopf: String = text
        .chars()
        .take_while(|z| {
            zitat ^= *z == '"';
            zitat || *z != '\n'
        })
        .take(10_000)
        .collect();
    let ohne: String = kopf.split('"').step_by(2).collect();
    let trenner = [';', '\t', ',', '|'].into_iter().max_by_key(|t| (ohne.matches(*t).count(), *t == ';'))?;
    if !ohne.contains(trenner) {
        return None;
    }
    let mut zeilen = Vec::new();
    let (mut zeile, mut stelle, mut zelle, mut zitat, mut gekuerzt) = (Vec::new(), 0, String::new(), false, abgeschnitten);
    let mut zeichen = text.chars().peekable();
    let mut ende = |zeile: &mut Vec<String>, stelle: &mut usize, zelle: &mut String| {
        let wert = einzeilig(zelle);
        zelle.clear();
        gekuerzt |= *stelle >= SPALTEN && !wert.is_empty();
        setzen(zeile, *stelle, wert);
        *stelle += 1;
    };
    while let Some(z) = zeichen.next() {
        match z {
            '"' if zitat && zeichen.peek() == Some(&'"') => {
                zeichen.next();
                zelle.push('"');
            }
            '"' if zitat || zelle.trim().is_empty() => zitat = !zitat,
            z if z == trenner && !zitat => ende(&mut zeile, &mut stelle, &mut zelle),
            '\n' if !zitat => {
                ende(&mut zeile, &mut stelle, &mut zelle);
                zeilen.push(std::mem::take(&mut zeile));
                stelle = 0;
                if zeilen.len() == ZEILEN {
                    break;
                }
            }
            z => zelle.push(z),
        }
    }
    let mehr = zeichen.peek().is_some();
    if !zelle.is_empty() || !zeile.is_empty() {
        ende(&mut zeile, &mut stelle, &mut zelle);
        zeilen.push(zeile);
    }
    Some(Tabelle { blaetter: vec![Blatt { name: String::new(), zeilen }], gekuerzt: gekuerzt || mehr })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(t: &[&[&str]]) -> Vec<Vec<String>> {
        t.iter().map(|z| z.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn praeparierte_tabelle_und_pipe() {
        let xml = format!(r#"<row r="1"><c><v>1</v></c></row><row r="{}"/><row><c><v>3</v></c></row>"#, u64::MAX);
        let (zeilen, gekuerzt) = blatt(&xml, &[], &[], false);
        assert_eq!((zeilen.len(), gekuerzt), (1, true));
        let t = tempfile::tempdir().unwrap();
        let rohr = t.path().join("rohr.csv");
        assert!(Command::new("mkfifo").arg(&rohr).status().unwrap().success());
        let (melden, hoeren) = std::sync::mpsc::channel();
        std::thread::spawn(move || melden.send(lesen(&rohr, "rohr.csv").is_none()));
        assert_eq!(hoeren.recv_timeout(std::time::Duration::from_secs(5)), Ok(true), "hängt an der Pipe");
    }

    #[test]
    fn excel_mit_datum_betrag_und_luecken() {
        let teil = |name: &str| {
            Some(match name {
                "xl/workbook.xml" => r#"<workbook><sheets><sheet name="Kosten &amp; Mehr" sheetId="7" r:id="rId2"/>
                    <sheet name="Geheim" sheetId="8" state="hidden" r:id="rId3"/><sheet name="Leer" sheetId="9" r:id="rId3"/></sheets></workbook>"#,
                "xl/_rels/workbook.xml.rels" => r#"<Relationships><Relationship Id="rId2" Target="worksheets/sheet1.xml"/>
                    <Relationship Target="/xl/worksheets/sheet2.xml" Id="rId3"/></Relationships>"#,
                "xl/sharedStrings.xml" => r#"<sst><si><t>Posten</t></si><si><r><t>Str</t></r><r><t xml:space="preserve">om </t></r><rPh><t>x</t></rPh></si><si/></sst>"#,
                "xl/styles.xml" => r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="#,##0.00\ &quot;€&quot;"/>
                    <numFmt numFmtId="165" formatCode="[$-407]dd/\ mmmm\ yyyy;@"/></numFmts><cellStyleXfs><xf numFmtId="9"/></cellStyleXfs>
                    <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"><a/></xf><xf numFmtId="10"/><xf numFmtId="20"/></cellXfs></styleSheet>"##,
                "xl/worksheets/sheet1.xml" => r#"<worksheet><cols><col min="1"/></cols><sheetData>
                    <row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>Da</t></is></c></row>
                    <row r="3"><c r="A3" t="s"><v>1</v></c><c r="B3" s="1"><v>46378</v></c><c r="C3" s="2"><f>1+1</f><v>-1234.5</v></c>
                        <c r="D3" s="3"><v>36585</v></c><c r="E3" s="4"><v>0.075</v></c><c r="F3"><v>0.30000000000000004</v></c>
                        <c r="G3"><v>2026</v></c><c r="H3" s="5"><v>0.75</v></c><c r="I3" t="b"><v>1</v></c><c r="J3" s="2"/></row>
                    </sheetData></worksheet>"#,
                "xl/worksheets/sheet2.xml" => "<worksheet><sheetData/></worksheet>",
                _ => return None,
            }.to_string())
        };
        let t = xlsx(&teil).unwrap();
        assert!(!t.gekuerzt);
        assert_eq!(t.blaetter.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Kosten & Mehr", "Leer"]);
        assert_eq!(t.blaetter[0].zeilen, z(&[&["Posten", "", "Da"], &[],
            &["Strom", "22.12.2026", "-1.234,50 €", "29.02.2000", "7,50 %", "0,3", "2026", "18:00", "WAHR"]]));
    }

    #[test]
    fn excel_kuerzt_lange_und_breite_blaetter() {
        let zeilen: String = (1..=ZEILEN + 5).map(|i| format!("<row r=\"{i}\"><c><v>{i}</v></c></row>")).collect();
        let (b, gekuerzt) = blatt(&zeilen, &[], &[], false);
        assert!(gekuerzt && b.len() == ZEILEN && b[ZEILEN - 1] == [ZEILEN.to_string()]);
        // Eine Zeile ganz unten darf nicht Millionen leere davor anlegen
        let (b, gekuerzt) = blatt("<row r=\"1048576\"><c><v>1</v></c></row>", &[], &[], false);
        assert!(gekuerzt && b.is_empty());
        let (b, gekuerzt) = blatt("<row r=\"1\"><c r=\"XFD1\"><v>1</v></c></row>", &[], &[], false);
        assert!(gekuerzt && b.is_empty());
        assert_eq!((spalte("A1"), spalte("Z9"), spalte("AA1"), spalte("7")), (Some(0), Some(25), Some(26), None));
    }

    #[test]
    fn opendocument_mit_wiederholungen() {
        let t = ods(r#"<office:body><table:table table:name="Eins"><table:table-column/>
            <table:table-row><table:table-cell><text:p>a<text:s/>b</text:p><text:p>c</text:p><office:annotation><text:p>Notiz</text:p></office:annotation></table:table-cell>
              <table:table-cell table:number-columns-repeated="2"/><table:table-cell table:number-columns-repeated="2"><text:p>x</text:p></table:table-cell></table:table-row>
            <table:table-row table:number-rows-repeated="2"><table:table-cell><text:p>1,50 €</text:p></table:table-cell></table:table-row>
            <table:table-row table:number-rows-repeated="1048573"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>
            </table:table></office:body>"#);
        assert_eq!(t.blaetter[0].zeilen, z(&[&["a b c", "", "", "x", "x"], &["1,50 €"], &["1,50 €"]]));
        assert!(!t.gekuerzt && t.blaetter[0].name == "Eins");
    }

    #[test]
    fn csv_mit_anfuehrungszeichen() {
        let t = csv("\u{feff}Name;\"Betrag; netto\",x\r\n\"Müller \"\"M\"\"\nKG\";1,5\r\n\r\nletzte;", false).unwrap();
        assert_eq!(t.blaetter[0].zeilen, z(&[&["Name", "Betrag; netto,x"], &["Müller \"M\" KG", "1,5"], &[], &["letzte"]]));
        assert!(!t.gekuerzt);
        assert_eq!(csv("nur eine Spalte\nzwei", false), None);
        assert_eq!(csv("a,b\n1,2", true).map(|t| t.gekuerzt), Some(true));
        assert!(csv(&"a\tb\n".repeat(ZEILEN + 1), false).unwrap().gekuerzt);
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("alt.csv"), b"Gr\xf6\xdfe;5 \x80\n").unwrap();
        assert_eq!(lesen(&tmp.path().join("alt.csv"), "alt.csv").unwrap().blaetter[0].zeilen, z(&[&["Größe", "5 €"]]));
    }
}
