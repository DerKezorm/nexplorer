//! Ein Suchtext (`suche.rs`) als Regeln zum Bearbeiten und zurück, für das Fenster „Intelligenter Ordner“ und die
//! Leiste über der Liste. Eine Regel ist Merkmal, Bedingung, Wert und Einheit, alles als Text, so wie die Oberfläche
//! sie zeigt: `{m: "groesse", b: "groesser", w: "1,5", e: "MB"}` steht für `groesse:>1.5mb`. Was keine Regel ist,
//! bleibt ein Wort.

use serde_json::{json, Value};

use crate::suche::{self, Art, Kriterien};

/// Eine Regel; `t` ist ihr Wort im Suchtext
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regel {
    pub m: String,
    pub b: String,
    pub w: String,
    pub e: String,
}

/// Ein Suchtext, zerlegt
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zerlegt {
    pub woerter: Vec<String>,
    pub regeln: Vec<Regel>,
    pub orte: Vec<String>,
    pub oder: bool,
}

fn regel(m: &str, b: &str, w: impl Into<String>, e: &str) -> Regel {
    Regel { m: m.into(), b: b.into(), w: w.into(), e: e.into() }
}

/// In Anführungszeichen, wenn ein Leerzeichen oder selbst eines darin steht (dann mit `\` davor)
fn wort(schluessel: &str, wert: &str) -> String {
    if wert.chars().any(|c| c.is_whitespace() || suche::ist_zitat(c)) {
        let mut innen = String::with_capacity(wert.len() + 2);
        for c in wert.chars() {
            innen.extend(suche::ist_zitat(c).then_some('\\'));
            innen.push(c);
        }
        format!("{schluessel}\"{innen}\"")
    } else {
        format!("{schluessel}{wert}")
    }
}

/// Zahl mit Komma wie in der Oberfläche
fn zahl(z: &str) -> String {
    z.replace('.', ",")
}

fn zeitregel(m: &str, wert: &str) -> Option<Regel> {
    let (vorne, rest) = match wert.as_bytes().first() {
        Some(b'>') => (Some('>'), &wert[1..]),
        Some(b'<') => (Some('<'), &wert[1..]),
        _ => (None, wert),
    };
    if let Some((j, mo, t)) = suche::datum_von(rest) {
        let d = format!("{j:04}-{mo:02}-{t:02}");
        return match vorne {
            Some('>') => Some(regel(m, "nach", d, "")),
            Some('<') => Some(regel(m, "vor", d, "")),
            _ => None,
        };
    }
    match rest {
        "heute" | "today" => return Some(regel(m, "heute", "", "")),
        "gestern" | "yesterday" => return Some(regel(m, "gestern", "", "")),
        _ => {}
    }
    let stelle = rest.find(|c: char| !c.is_ascii_digit())?;
    let einheit = suche::zeiteinheit(&rest[stelle..])?;
    let b = if vorne == Some('>') { "aelter" } else { "letzte" };
    Some(regel(m, b, &rest[..stelle], einheit))
}

/// Zerlegt einen Suchtext. Was `suche` nicht als Regel liest, bleibt ein Wort.
pub fn zerlegen(text: &str) -> Zerlegt {
    let mut z = Zerlegt::default();
    for teil in suche::zerlegen(text) {
        if let Some(o) = teil.strip_prefix("in:").filter(|o| o.starts_with('/')) {
            z.orte.push(o.to_string());
            continue;
        }
        if suche::eine_genuegt(&teil) {
            z.oder = true;
            continue;
        }
        if let Some(s) = teil.strip_prefix("-#").filter(|s| !s.trim().is_empty()) {
            z.regeln.push(regel("schlagwort", "hatnicht", s.trim(), ""));
            continue;
        }
        if let Some(s) = teil.strip_prefix('#').filter(|s| !s.trim().is_empty()) {
            z.regeln.push(regel("schlagwort", "hat", s.trim(), ""));
            continue;
        }
        // Nur, was die Suche selbst als Regel versteht
        if !Kriterien::default().lesen(&teil) {
            z.woerter.push(teil);
            continue;
        }
        let (schluessel, roh) = teil.split_once(':').unwrap_or_default();
        let schluessel = suche::falten(schluessel);
        let wert = suche::falten(roh.trim());
        let r = match suche::merkmal(&schluessel) {
            "art" => Art::von(&wert)
                .and_then(|a| Art::ALLE.iter().find(|(x, _)| *x == a))
                .map(|(_, n)| regel("art", "ist", *n, "")),
            "geaendert" => zeitregel("geaendert", &wert),
            "erstellt" => zeitregel("erstellt", &wert),
            "geoeffnet" => zeitregel("geoeffnet", &wert),
            "endung" => {
                let liste: Vec<&str> = wert
                    .split([',', ';', ' '])
                    .map(|e| e.trim().trim_start_matches('.'))
                    .filter(|e| !e.is_empty())
                    .collect();
                Some(regel("endung", "ist", liste.join(", "), ""))
            }
            "name" => Some(regel("name", "enthaelt", roh.trim(), "")),
            "inhalt" => Some(regel("inhalt", "enthaelt", roh.trim(), "")),
            "anfang" => Some(regel("name", "beginnt", roh.trim(), "")),
            "bewertung" => {
                let mut k = Kriterien::default();
                k.lesen(&teil);
                let sterne = |h: u8| zahl(&format!("{}", h as f32 / 2.0));
                match (k.bewertung_ab, k.bewertung_bis) {
                    (Some(a), Some(b)) if a == b => Some(regel("bewertung", "genau", sterne(a), "")),
                    (Some(a), _) => Some(regel("bewertung", "ab", sterne(a), "")),
                    (_, Some(b)) => Some(regel("bewertung", "bis", sterne(b), "")),
                    _ => None,
                }
            }
            "groesse" => {
                let (b, rest) = match wert.strip_prefix('<') {
                    Some(r) => ("kleiner", r),
                    None => ("groesser", wert.strip_prefix('>').unwrap_or(&wert)),
                };
                let rest = rest.replace(',', ".");
                let stelle = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
                let einheit = match rest[stelle..].trim() {
                    "" | "b" | "byte" | "bytes" => "B",
                    "k" | "kb" | "kib" => "KB",
                    "m" | "mb" | "mib" => "MB",
                    "g" | "gb" | "gib" => "GB",
                    _ => "TB",
                };
                Some(regel("groesse", b, zahl(&rest[..stelle]), einheit))
            }
            _ => None,
        };
        match r {
            Some(r) => z.regeln.push(r),
            None => z.woerter.push(teil),
        }
    }
    z
}

/// Das Wort einer Regel im Suchtext; `None`, wenn sie (noch) unvollständig ist
pub fn wort_von(r: &Regel) -> Option<String> {
    let w = r.w.trim();
    let zeit = |m: &str| -> Option<String> {
        let z = match r.b.as_str() {
            "heute" => "heute".to_string(),
            "gestern" => "gestern".to_string(),
            "letzte" | "aelter" => {
                let n: u64 = w.parse().ok().filter(|&n| n > 0)?;
                let e = if ["h", "t", "w", "m", "j"].contains(&r.e.as_str()) { r.e.as_str() } else { "t" };
                format!("{}{n}{e}", if r.b == "aelter" { ">" } else { "" })
            }
            "nach" | "vor" => {
                let (j, mo, t) = suche::datum_von(w)?;
                format!("{}{j:04}-{mo:02}-{t:02}", if r.b == "vor" { "<" } else { ">" })
            }
            _ => return None,
        };
        Some(format!("{m}:{z}"))
    };
    match r.m.as_str() {
        "name" if !w.is_empty() => Some(wort(if r.b == "beginnt" { "anfang:" } else { "name:" }, w)),
        "inhalt" if !w.is_empty() => Some(wort("inhalt:", w)),
        "art" => Art::von(&suche::falten(w)).map(|_| format!("art:{}", suche::falten(w))),
        "endung" => {
            let liste: Vec<String> = w
                .split([',', ';', ' '])
                .map(|e| suche::falten(e.trim().trim_start_matches('.')))
                .filter(|e| !e.is_empty())
                .collect();
            (!liste.is_empty()).then(|| format!("endung:{}", liste.join(",")))
        }
        "bewertung" => {
            let s: f32 = w.replace(',', ".").parse().ok().filter(|s| (0.0..=5.0).contains(s))?;
            let s = format!("{}", (s * 2.0).round() / 2.0);
            Some(match r.b.as_str() {
                "ab" => format!("bewertung:>={s}"),
                "bis" => format!("bewertung:<={s}"),
                _ => format!("bewertung:{s}"),
            })
        }
        "groesse" => {
            let n: f64 = w.replace(',', ".").parse().ok().filter(|n: &f64| *n >= 0.0)?;
            let e = match r.e.as_str() {
                "B" => "",
                "KB" => "kb",
                "GB" => "gb",
                "TB" => "tb",
                _ => "mb",
            };
            Some(format!("groesse:{}{n}{e}", if r.b == "kleiner" { "<" } else { ">" }))
        }
        "geaendert" | "erstellt" | "geoeffnet" => zeit(&r.m),
        "schlagwort" if !w.is_empty() => Some(wort(if r.b == "hatnicht" { "-#" } else { "#" }, w)),
        _ => None,
    }
}

/// Setzt einen Suchtext zusammen: Wörter, Regeln (unvollständige fallen weg), Orte, Modus
pub fn zusammensetzen(z: &Zerlegt) -> String {
    let mut teile: Vec<String> = z.woerter.iter().filter(|w| !w.trim().is_empty()).map(|w| w.trim().to_string()).collect();
    teile.extend(z.regeln.iter().filter_map(wort_von));
    teile.extend(z.orte.iter().filter(|o| o.starts_with('/')).map(|o| wort("in:", o)));
    if z.oder && !z.regeln.is_empty() {
        teile.push("modus:oder".into());
    }
    teile.join(" ")
}

/// Der Suchtext, wie er in der Sprache der Oberfläche zu lesen ist: gespeichert ist `inhalt:Vertrag`, auf Englisch steht
/// im Titel `content:Vertrag`. Nur zum Zeigen; die Suche versteht beides.
pub fn anzeige(text: &str) -> String {
    if crate::sprache::kuerzel() == "de" {
        return text.to_string();
    }
    let mut aus = String::with_capacity(text.len());
    let (mut wort, mut zitat) = (String::new(), false);
    for c in text.chars() {
        zitat ^= c == '"' && !wort.ends_with('\\');
        if c == ' ' && !zitat {
            aus.push_str(&auf_englisch(&wort));
            aus.push(' ');
            wort.clear();
        } else {
            wort.push(c);
        }
    }
    aus + &auf_englisch(&wort)
}

fn auf_englisch(teil: &str) -> String {
    let Some((vorn, wert)) = teil.split_once(':') else { return teil.to_string() };
    if suche::eine_genuegt(teil) {
        return "mode:or".into();
    }
    let falten = suche::falten(vorn);
    let (neu, zeit) = match suche::merkmal(&falten) {
        "art" => ("type", false),
        "geaendert" => ("modified", true),
        "erstellt" => ("created", true),
        "geoeffnet" => ("opened", true),
        "endung" => ("ext", false),
        "groesse" => ("size", false),
        "bewertung" => ("rating", false),
        "inhalt" => ("content", false),
        "anfang" => ("starts", false),
        _ => return teil.to_string(),
    };
    let klein = suche::falten(wert);
    let wert = if neu == "type" {
        match klein.as_str() {
            "ordner" => "folders",
            "dateien" => "files",
            "bild" | "bilder" => "images",
            "musik" => "music",
            "dokumente" => "documents",
            "tabellen" => "spreadsheets",
            "praesentationen" => "presentations",
            "archive" => "archives",
            _ => wert,
        }
        .to_string()
    } else if zeit {
        let stelle = klein.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(klein.len());
        let einheit = match &klein[stelle..] {
            "heute" => "today",
            "gestern" => "yesterday",
            e => match suche::zeiteinheit(e) {
                Some("t") => "d",
                Some("j") => "y",
                Some(e) => e,
                None => e,
            },
        };
        format!("{}{einheit}", &klein[..stelle])
    } else {
        wert.to_string()
    };
    format!("{neu}:{wert}")
}

pub fn als_json(z: &Zerlegt) -> Value {
    json!({
        "woerter": z.woerter.join(" "),
        "orte": z.orte,
        "oder": z.oder,
        "regeln": z.regeln.iter().map(|r| json!({ "m": r.m, "b": r.b, "w": r.w, "e": r.e, "t": wort_von(r) })).collect::<Vec<_>>(),
    })
}

pub fn aus_json(v: &Value) -> Zerlegt {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    Zerlegt {
        woerter: suche::zerlegen(&s(v, "woerter")),
        regeln: v
            .get("regeln")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(|r| regel(&s(r, "m"), &s(r, "b"), s(r, "w"), &s(r, "e"))).collect())
            .unwrap_or_default(),
        orte: v
            .get("orte")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        oder: v.get("oder").and_then(Value::as_bool).unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hin_und_zurueck() {
        let text = "urlaub art:bilder endung:pdf,docx name:\"Rechnung 2026\" anfang:IMG bewertung:>=3.5 \
                    groesse:>1.5mb groesse:<10kb geaendert:7t erstellt:>1j geoeffnet:<2026-01-31 geaendert:>31.01.2026 \
                    #Arbeit -#\"Projekt A\" in:/home/x in:\"/mnt/a b\" modus:oder art:quatsch inhalt:\"Kündigung Mai\"";
        let z = zerlegen(text);
        assert_eq!(z.woerter, ["urlaub", "art:quatsch"]);
        assert_eq!(z.orte, ["/home/x", "/mnt/a b"]);
        assert!(z.oder);
        let r = |i: usize| (z.regeln[i].m.as_str(), z.regeln[i].b.as_str(), z.regeln[i].w.as_str(), z.regeln[i].e.as_str());
        assert_eq!(r(0), ("art", "ist", "bilder", ""));
        assert_eq!(r(1), ("endung", "ist", "pdf, docx", ""));
        assert_eq!(r(2), ("name", "enthaelt", "Rechnung 2026", ""));
        assert_eq!(r(3), ("name", "beginnt", "IMG", ""));
        assert_eq!(r(4), ("bewertung", "ab", "3,5", ""));
        assert_eq!(r(5), ("groesse", "groesser", "1,5", "MB"));
        assert_eq!(r(6), ("groesse", "kleiner", "10", "KB"));
        assert_eq!(r(7), ("geaendert", "letzte", "7", "t"));
        assert_eq!(r(8), ("erstellt", "aelter", "1", "j"));
        assert_eq!(r(9), ("geoeffnet", "vor", "2026-01-31", ""));
        assert_eq!(r(10), ("geaendert", "nach", "2026-01-31", ""));
        assert_eq!(r(11), ("schlagwort", "hat", "Arbeit", ""));
        assert_eq!(r(12), ("schlagwort", "hatnicht", "Projekt A", ""));
        assert_eq!(r(13), ("inhalt", "enthaelt", "Kündigung Mai", ""));
        // Zusammengesetzt liest es sich wieder genauso
        let neu = zusammensetzen(&z);
        assert_eq!(zerlegen(&neu), z, "{neu}");
        assert_eq!(zerlegen(&neu).regeln.len(), 14);
        // Und die Suche versteht dasselbe
        let a = suche::Anfrage::neu(&neu).unwrap();
        assert_eq!(a.orte.len(), 2);
        assert!(a.irgendeine && a.kriterien.bewertung_ab == Some(7) && a.kriterien.namen == ["rechnung 2026"]);
        assert_eq!(a.kriterien.inhalt, ["kündigung mai"]);
        // Über JSON (die Oberfläche) ebenso
        assert_eq!(aus_json(&als_json(&z)), z);
    }

    #[test]
    fn ordner_mit_anfuehrungszeichen_im_namen() {
        for ort in ["/k/Kunde \"Nord\"", "/k/\"x\"", "/k/„Süd“", "/k/5\" Rohr"] {
            let z = Zerlegt { orte: vec![ort.into()], woerter: vec!["a".into()], ..Default::default() };
            let text = zusammensetzen(&z);
            assert_eq!(zerlegen(&text), z, "{text}");
            assert_eq!(suche::Anfrage::neu(&text).unwrap().orte, [std::path::PathBuf::from(ort)]);
        }
    }

    #[test]
    fn der_suchtext_steht_in_der_sprache_der_oberflaeche_da() {
        let t = "Rechnung inhalt:\"Neu: art:bilder\" art:bilder geaendert:>7tage erstellt:heute groesse:>1mb modus:oder #Reise in:/home/x";
        assert_eq!(anzeige(t), t);
        crate::sprache::mit("en", || {
            let e = anzeige(t);
            assert_eq!(e, "Rechnung content:\"Neu: art:bilder\" type:images modified:>7d created:today size:>1mb mode:or #Reise in:/home/x");
            assert_eq!(zerlegen(&e), zerlegen(t));
            for (_, art) in Art::ALLE {
                let t = format!("art:{art}");
                assert_eq!(zerlegen(&anzeige(&t)), zerlegen(&t));
            }
        });
    }

    #[test]
    fn deutsch_und_englisch_sind_dasselbe() {
        for (deutsch, englisch) in [
            ("inhalt:Vertrag", "content:Vertrag"),
            ("geaendert:heute", "modified:today"),
            ("geändert:gestern", "changed:yesterday"),
            ("erstellt:>7tage", "created:>7days"),
            ("geoeffnet:1woche", "opened:1week"),
            ("geöffnet:3monate", "accessed:3months"),
            ("geaendert:12stunden", "modified:12hours"),
            ("erstellt:>1jahr", "created:>1year"),
            ("erstellt:2j", "created:2y"),
            ("geaendert:<2026-01-31", "modified:<2026-01-31"),
            ("endung:pdf,docx", "ext:pdf,docx"),
            ("endung:pdf", "extension:pdf"),
            ("groesse:>1,5mb", "size:>1.5mb"),
            ("größe:<10kb", "size:<10kb"),
            ("bewertung:>=3,5", "rating:>=3.5"),
            ("name:Rechnung", "name:Rechnung"),
            ("anfang:IMG", "starts:IMG"),
            ("beginnt:IMG", "begins:IMG"),
            ("art:ordner", "type:folder"),
            ("art:dateien", "kind:files"),
            ("art:bild", "type:photo"),
            ("art:bilder", "kind:images"),
            ("art:filme", "type:movies"),
            ("art:video", "type:video"),
            ("art:musik", "type:audio"),
            ("art:lied", "type:song"),
            ("art:dokument", "type:document"),
            ("art:pdf", "type:pdf"),
            ("art:tabelle", "type:spreadsheet"),
            ("art:präsentation", "type:presentations"),
            ("art:archiv", "type:archive"),
            ("art:code", "type:code"),
            ("wort in:/tmp modus:oder", "wort in:/tmp mode:any"),
        ] {
            let (d, e) = (zerlegen(deutsch), zerlegen(englisch));
            assert_eq!(d, e, "{deutsch} / {englisch}");
            assert!(!d.regeln.is_empty() || d.oder, "{deutsch}: keine Regel");
            let (a, b) = (suche::Anfrage::neu(deutsch).unwrap(), suche::Anfrage::neu(englisch).unwrap());
            assert_eq!(a.kriterien, b.kriterien, "{deutsch} / {englisch}");
            assert_eq!((a.irgendeine, a.orte), (b.irgendeine, b.orte), "{deutsch} / {englisch}");
            // Geschrieben wird immer dasselbe
            assert_eq!(zusammensetzen(&d), zusammensetzen(&e));
        }
        // Jede Art, die es gibt, hat auch ein englisches Wort
        let englisch =
            ["folder", "file", "image", "movie", "music", "document", "pdf", "table", "slides", "archives", "code"];
        for ((art, _), wort) in Art::ALLE.iter().zip(englisch) {
            assert_eq!(Art::von(wort), Some(*art), "{wort}");
        }
    }

    #[test]
    fn unvollstaendige_regeln_fallen_weg() {
        let z = Zerlegt {
            woerter: vec![],
            regeln: vec![
                regel("name", "enthaelt", " ", ""),
                regel("groesse", "groesser", "viel", "MB"),
                regel("geaendert", "vor", "31.02.", ""),
                regel("bewertung", "ab", "2", ""),
                regel("geaendert", "letzte", "3", "w"),
                regel("inhalt", "enthaelt", "", ""),
            ],
            orte: vec!["relativ".into()],
            oder: false,
        };
        assert_eq!(zusammensetzen(&z), "bewertung:>=2 geaendert:3w");
    }
}
