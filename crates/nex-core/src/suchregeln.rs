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

/// In Anführungszeichen, wenn ein Leerzeichen darin steht
fn wort(schluessel: &str, wert: &str) -> String {
    if wert.chars().any(char::is_whitespace) {
        format!("{schluessel}\"{wert}\"")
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
    let einheit = match &rest[stelle..] {
        "h" | "std" => "h",
        "t" | "d" | "tag" | "tage" => "t",
        "w" | "wo" | "wochen" => "w",
        "m" | "mon" | "monate" => "m",
        "j" | "y" | "jahr" | "jahre" => "j",
        _ => return None,
    };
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
        let gefaltet = suche::falten(&teil);
        if matches!(gefaltet.as_str(), "modus:oder" | "mode:any") {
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
        let r = match schluessel.as_str() {
            "art" | "kind" => Art::von(&wert)
                .and_then(|a| Art::ALLE.iter().find(|(x, _)| *x == a))
                .map(|(_, n)| regel("art", "ist", *n, "")),
            "geaendert" | "geandert" | "modified" => zeitregel("geaendert", &wert),
            "erstellt" | "created" => zeitregel("erstellt", &wert),
            "geoeffnet" | "geoffnet" | "opened" | "zugriff" => zeitregel("geoeffnet", &wert),
            "endung" | "ext" | "extension" => {
                let liste: Vec<&str> = wert
                    .split([',', ';', ' '])
                    .map(|e| e.trim().trim_start_matches('.'))
                    .filter(|e| !e.is_empty())
                    .collect();
                Some(regel("endung", "ist", liste.join(", "), ""))
            }
            "name" => Some(regel("name", "enthaelt", roh.trim(), "")),
            "inhalt" | "content" => Some(regel("inhalt", "enthaelt", roh.trim(), "")),
            "anfang" | "beginnt" | "starts" => Some(regel("name", "beginnt", roh.trim(), "")),
            "bewertung" | "rating" => {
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
            "groesse" | "grosse" | "size" => {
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
