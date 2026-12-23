//! Liest den Quelltext beider Teile und prüft die Sprachdateien dagegen: Jeder ausgezeichnete Text ist übersetzt, keine
//! Übersetzung ist übrig, Platzhalter stimmen, und kein deutscher Text steht ohne Auszeichnung da.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::{eintraege, ist_kuerzel, SPRACHEN};

#[derive(Clone, Debug, PartialEq)]
enum Stueck {
    Wort(String),
    Zeichen(char),
    Text(String),
}
use Stueck::{Text, Wort, Zeichen};

/// Der Quelltext ohne Kommentare als Wörter, Zeichen und Zeichenketten, jedes mit seiner Zeile
fn stuecke(quelle: &str, rust: bool) -> Vec<(usize, Stueck)> {
    let z: Vec<char> = quelle.chars().collect();
    let gleich = |i: usize, s: &str| s.chars().enumerate().all(|(k, c)| z.get(i + k) == Some(&c));
    let (mut aus, mut i, mut zeile) = (Vec::new(), 0, 1);
    while i < z.len() {
        let c = z[i];
        if c == '\n' {
            zeile += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if gleich(i, "//") {
            while i < z.len() && z[i] != '\n' {
                i += 1;
            }
        } else if gleich(i, "/*") {
            while i < z.len() && !gleich(i, "*/") {
                zeile += usize::from(z[i] == '\n');
                i += 1;
            }
            i += 2;
        } else if rust && c == 'r' && (gleich(i, "r\"") || gleich(i, "r#\"")) {
            let raute = gleich(i, "r#");
            let ende = if raute { "\"#" } else { "\"" };
            i += if raute { 3 } else { 2 };
            let (anfang, start) = (i, zeile);
            while i < z.len() && !gleich(i, ende) {
                zeile += usize::from(z[i] == '\n');
                i += 1;
            }
            aus.push((start, Text(z[anfang..i].iter().collect())));
            i += ende.len();
        } else if rust && c == '\'' {
            // Zeichen ('"', '\'') oder Lebensdauer ('static)
            i += if z.get(i + 1) == Some(&'\\') {
                2 + z[i + 2..].iter().skip(1).position(|c| *c == '\'').map_or(1, |p| p + 2)
            } else if z.get(i + 2) == Some(&'\'') {
                3
            } else {
                1
            };
        } else if !rust && c == '/' && !matches!(aus.last(), Some((_, Wort(w))) if w != "return")
            && !matches!(aus.last(), Some((_, Zeichen(')' | ']') | Text(_))))
        {
            // Ein Muster wie /["„“]/g; ein Bruchstrich steht hinter einem Wert
            let mut klasse = false;
            i += 1;
            while i < z.len() && z[i] != '\n' && (klasse || z[i] != '/') {
                klasse = z[i] == '[' || klasse && z[i] != ']';
                i += 1 + usize::from(z[i] == '\\');
            }
            i += 1;
        } else if c == '"' || (!rust && (c == '\'' || c == '`')) {
            let start = zeile;
            let mut s = String::new();
            i += 1;
            while i < z.len() && z[i] != c {
                if z[i] == '\\' {
                    i += 1;
                    match z.get(i) {
                        Some('n') => s.push('\n'),
                        Some('t') => s.push('\t'),
                        Some('u') => {
                            let hex: String = z[i + 1..].iter().skip_while(|c| **c == '{').take_while(|c| c.is_ascii_hexdigit()).take(6).collect();
                            let hex = if z.get(i + 1) == Some(&'{') { hex } else { hex.chars().take(4).collect() };
                            i += hex.len() + if z.get(i + 1) == Some(&'{') { 2 } else { 0 };
                            s.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        Some('\n') => {
                            zeile += 1;
                            while z.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                                i += 1;
                                zeile += usize::from(z[i] == '\n');
                            }
                        }
                        Some(c) => s.push(*c),
                        None => {}
                    }
                } else {
                    zeile += usize::from(z[i] == '\n');
                    s.push(z[i]);
                }
                i += 1;
            }
            i += 1;
            aus.push((start, Text(s)));
        } else if c.is_alphanumeric() || c == '_' {
            let anfang = i;
            while i < z.len() && (z[i].is_alphanumeric() || z[i] == '_') {
                i += 1;
            }
            aus.push((zeile, Wort(z[anfang..i].iter().collect())));
        } else {
            aus.push((zeile, Zeichen(c)));
            i += 1;
        }
    }
    aus
}

/// `"a" + "b"` ab `i` als ein Text und die Stelle dahinter
fn kette(s: &[(usize, Stueck)], mut i: usize) -> Option<(String, usize)> {
    let mut aus = String::new();
    loop {
        let Some((_, Text(t))) = s.get(i) else { return None };
        aus += t;
        i += 1;
        if !matches!((s.get(i), s.get(i + 1)), (Some((_, Zeichen('+'))), Some((_, Text(_))))) {
            return Some((aus, i));
        }
        i += 1;
    }
}

struct Fund {
    /// (Kontext, Text)
    texte: BTreeSet<(String, String)>,
    /// Zeile und Text der Zeichenketten ohne Auszeichnung
    uebrig: Vec<(usize, String)>,
}

fn durchsuchen(quelle: &str, art: &str) -> Fund {
    let s = stuecke(quelle, art == "rs");
    let mut fund = Fund { texte: BTreeSet::new(), uebrig: Vec::new() };
    let mut dazu = |k: &str, q: String| {
        if !ist_kuerzel(&q) {
            fund.texte.insert((k.to_string(), q));
        }
    };
    let zeichen = |i: usize, c: char| matches!(s.get(i), Some((_, Zeichen(d))) if *d == c);
    let mut i = 0;
    while i < s.len() {
        let wort = if let Wort(w) = &s[i].1 { w.as_str() } else { "" };
        let macro_da = zeichen(i + 1, '!') && zeichen(i + 2, '(');
        let mut weiter = None;
        match (art, wort) {
            ("qml", "qsTr") if zeichen(i + 1, '(') => {
                if let Some((q, j)) = kette(&s, i + 2) {
                    let k = if zeichen(j, ',') { kette(&s, j + 1) } else { None };
                    weiter = Some(k.as_ref().map_or(j, |k| k.1));
                    dazu(k.as_ref().map_or("", |k| &k.0), q);
                }
            }
            ("rs", "t" | "tf" | "merk") if macro_da => {
                if let Some((q, j)) = kette(&s, i + 3) {
                    dazu("", q);
                    weiter = Some(j);
                }
            }
            ("rs", "tk") if macro_da => {
                if let (Some((k, j)), Some((q, ende))) = (kette(&s, i + 3), kette(&s, i + 5)) {
                    debug_assert_eq!(j, i + 4);
                    dazu(&k, q);
                    weiter = Some(ende);
                }
            }
            ("rs", "tn") if macro_da => {
                // Vor dem Text steht die Anzahl, ein beliebiger Ausdruck
                let mut tiefe = 0;
                let mut j = i + 3;
                while j < s.len() && !(tiefe == 0 && matches!(s[j].1, Text(_))) {
                    match s[j].1 {
                        Zeichen('(' | '[' | '{') => tiefe += 1,
                        Zeichen(')' | ']' | '}') => tiefe -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                if let Some((q, j)) = kette(&s, j) {
                    dazu("", q);
                    weiter = Some(j);
                }
            }
            ("cpp", "translate") if zeichen(i + 1, '(') => {
                if let (Some(_), Some((q, j))) = (kette(&s, i + 2), kette(&s, i + 4)) {
                    dazu("", q);
                    weiter = Some(j);
                }
            }
            // Nur fürs Journal und für Fehler im Programm selbst
            ("rs", "eprintln" | "eprint" | "debug_assert" | "assert" | "panic" | "unreachable" | "expect") => {
                let mut j = i + 1 + usize::from(zeichen(i + 1, '!'));
                let mut tiefe = 0;
                while j < s.len() {
                    tiefe += i32::from(zeichen(j, '(')) - i32::from(zeichen(j, ')'));
                    if tiefe <= 0 {
                        break;
                    }
                    j += 1;
                }
                weiter = Some(j + 1);
            }
            _ => {
                if let (zeile, Text(t)) = &s[i] {
                    fund.uebrig.push((*zeile, t.clone()));
                }
            }
        }
        i = weiter.unwrap_or(i + 1);
    }
    fund
}

fn dateien() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut alle: Vec<PathBuf> = ["nex-core/src", "nexplorer/src", "nexplorer/qml", "nexplorer/cpp"]
        .iter()
        .flat_map(|o| std::fs::read_dir(crates.join(o)).unwrap().map(|e| e.unwrap().path()))
        .filter(|p| p.is_file() && matches!(art(p), "rs" | "qml" | "cpp") && name(p) != "sprache.rs")
        .collect();
    alle.sort();
    alle
}
fn art(p: &Path) -> &str {
    p.extension().and_then(|e| e.to_str()).unwrap_or("")
}
fn name(p: &Path) -> &str {
    p.file_name().and_then(|e| e.to_str()).unwrap_or("")
}
/// Ohne die Tests am Ende einer Rust-Datei
fn lesen(p: &Path) -> String {
    let mut s = std::fs::read_to_string(p).unwrap();
    if art(p) == "rs" {
        let tests = regex::Regex::new(r"\n#\[cfg\(test\)\]\n(#\[.*\]\n)*(pub\(crate\) )?mod \w+ \{").unwrap();
        s.truncate(tests.find(&s).map_or(s.len(), |m| m.start()));
    }
    s
}

fn aus_dem_quelltext() -> BTreeMap<(String, String), String> {
    let mut alle = BTreeMap::new();
    for d in dateien() {
        for t in durchsuchen(&lesen(&d), art(&d)).texte {
            alle.entry(t).or_insert_with(|| name(&d).to_string());
        }
    }
    alle
}

/// `{name}`, `{}`, `{0}`, `%1`, `%Ln` in einem Text, sortiert; `{0}` zählt wie `{}`
fn platzhalter(t: &str) -> Vec<String> {
    let muster = regex::Regex::new(r"\{\{|\}\}|\{[A-Za-z0-9_.()&*]*\}|%L?\d|%L?n").unwrap();
    let mut alle: Vec<String> = muster
        .find_iter(t)
        .map(|m| m.as_str().to_string())
        .map(|p| if p.trim_matches(['{', '}']).parse::<u8>().is_ok() { "{}".into() } else { p })
        .collect();
    alle.sort();
    alle
}

#[test]
fn jeder_text_ist_uebersetzt_und_keiner_uebrig() {
    let texte = aus_dem_quelltext();
    assert!(texte.len() > 1500, "nur {} Texte gefunden", texte.len());
    let mut fehler = Vec::new();
    for (kuerzel, _, po) in &SPRACHEN[1..] {
        let mut da = BTreeSet::new();
        for e in eintraege(po).into_iter().filter(|e| !e.quelle.is_empty()) {
            let schluessel = (e.kontext.clone(), e.quelle.clone());
            let formen: Vec<&str> = e.quelle.split('|').take(if e.texte.len() > 1 { 2 } else { 1 }).collect();
            if !texte.contains_key(&schluessel) {
                fehler.push(format!("{kuerzel}.po: „{}“ steht nicht mehr im Quelltext", e.quelle));
            }
            if e.texte.iter().any(|t| t.trim().is_empty()) || (e.quelle.contains('|') && e.texte.len() != 2) {
                fehler.push(format!("{kuerzel}.po: „{}“ ist nicht übersetzt", e.quelle));
            }
            for (deutsch, t) in formen.iter().zip(&e.texte) {
                // Die Einzahl darf die Anzahl ausschreiben („eine Datei“)
                let ohne_zahl = |t: &str| {
                    let mut p = platzhalter(t);
                    if e.texte.len() > 1 {
                        p.retain(|p| !matches!(p.as_str(), "{n}" | "%n" | "%Ln"));
                    }
                    p
                };
                if !t.is_empty() && ohne_zahl(deutsch) != ohne_zahl(t) {
                    fehler.push(format!("{kuerzel}.po: andere Platzhalter: „{deutsch}“ / „{t}“"));
                }
                if t.contains(['„', '‚']) || t.contains(" …") && !deutsch.starts_with(" …") {
                    fehler.push(format!("{kuerzel}.po: deutsche Zeichensetzung in „{t}“"));
                }
            }
            if !da.insert(schluessel) {
                fehler.push(format!("{kuerzel}.po: „{}“ steht doppelt da", e.quelle));
            }
        }
        for ((k, q), wo) in &texte {
            if !da.contains(&(k.clone(), q.clone())) {
                fehler.push(format!("{kuerzel}.po: es fehlt „{q}“ ({wo}{}{k})", if k.is_empty() { "" } else { ", Kontext " }));
            }
        }
    }
    assert!(fehler.is_empty(), "{} Lücken; werkzeuge/texte.py gleicht ab:\n{}", fehler.len(), fehler.join("\n"));
}

/// Texte mit ihrer Datei, die trotz ihres Aussehens keine Oberfläche sind: Kennungen, Gespeichertes, Namen
const KEINE_TEXTE: &str = include_str!("keine-texte.txt");

/// Sieht eine Zeichenkette nach deutschem Text aus?
fn deutsch(t: &str, art: &str) -> bool {
    let wort = |w: &str| w.chars().count() > 2 && w.chars().all(char::is_alphabetic);
    let tastenfolge = regex::Regex::new(r"^((Ctrl|Alt|Shift|Meta)\+.*|Return|Enter|Escape|Space|Delete|Backspace|Home|Up|Down|Left|Right)$").unwrap();
    let klein = regex::Regex::new(r"^[A-ZÄÖÜ][a-zäöüß]{2,}").unwrap();
    t.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü', '„', '“', '…'])
        || t.split(' ').filter(|w| wort(w.trim_matches(['.', ',', ':', '?']))).count() > 1 && !t.contains(['/', '=', '<'])
        || art == "qml" && klein.is_match(t) && !tastenfolge.is_match(t)
}

#[test]
fn kein_text_ohne_auszeichnung() {
    let bekannt: BTreeSet<&str> = KEINE_TEXTE.lines().filter(|z| !z.is_empty() && !z.starts_with('#')).collect();
    let (mut benutzt, mut fehler) = (BTreeSet::new(), Vec::new());
    for d in dateien() {
        for (zeile, t) in durchsuchen(&lesen(&d), art(&d)).uebrig {
            let t = t.replace('\n', "\\n").replace('\t', "\\t");
            if !deutsch(&t, art(&d)) || ist_kuerzel(&t) {
                continue;
            }
            let eintrag = format!("{}\t{t}", name(&d));
            match bekannt.get(eintrag.as_str()) {
                Some(b) => drop(benutzt.insert(*b)),
                None => fehler.push(format!("{eintrag}\t(Zeile {zeile})")),
            }
        }
    }
    fehler.extend(bekannt.difference(&benutzt).map(|z| format!("überflüssig in keine-texte.txt: {z}")));
    assert!(
        fehler.is_empty(),
        "{} Texte ohne qsTr()/t!(); was keine Oberfläche ist, gehört nach sprache/keine-texte.txt:\n{}",
        fehler.len(),
        fehler.join("\n")
    );
}

/// Qt kennt nur JavaScript bis etwa 2016: Diese Aufrufe fielen erst auf, wenn jemand auf den Knopf drückt
#[test]
fn qml_ruft_nur_was_qt_kennt() {
    let fremd = regex::Regex::new(
        r"\.(flat|flatMap|at|replaceAll|matchAll|findLast|findLastIndex|toSorted|toReversed)\(|Object\.(fromEntries|groupBy)|structuredClone",
    )
    .unwrap();
    let ordner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nexplorer/qml");
    let (mut dateien, mut fehler) = (0, Vec::new());
    for p in std::fs::read_dir(ordner).unwrap().map(|e| e.unwrap().path()).filter(|p| art(p) == "qml") {
        dateien += 1;
        for (nr, z) in std::fs::read_to_string(&p).unwrap().lines().enumerate().filter(|(_, z)| fremd.is_match(z)) {
            fehler.push(format!("{}:{}: {}", name(&p), nr + 1, z.trim()));
        }
    }
    assert!(dateien > 30, "nur {dateien} Dateien gefunden");
    assert!(fehler.is_empty(), "{}", fehler.join("\n"));
}

#[test]
fn der_quelltext_wird_richtig_gelesen() {
    let q = durchsuchen(
        "text: qsTr(\"Von \"\n + \"hier\") // qsTr(\"nein\")\nx: qsTr(\"Ordner\", \"mehrere\") + 'Hallo Welt' + a.replace(/[\"„/]/g, a / b) + qsTr(\"1 Tag|%Ln Tage\", \"\", f(n))",
        "qml",
    );
    let e = |k: &str, t: &str| (k.to_string(), t.to_string());
    assert_eq!(q.texte, [e("", "Von hier"), e("mehrere", "Ordner"), e("", "1 Tag|%Ln Tage")].into());
    assert_eq!(q.uebrig, [(3, "Hallo Welt".to_string())]);
    let r = durchsuchen(
        "let c = '\"'; let d: &'static str = t!(\"Eins \\\n   zwei\"); tn!(f(\"x\", 2), \"1 A|{n} A\", d); tk!(\"k\", \"Bob\"); \
         eprintln!(\"nur {} hier\", unreachable!()); let s = r#\"roh \"x\"\"#;",
        "rs",
    );
    assert_eq!(r.texte, [e("", "Eins zwei"), e("", "1 A|{n} A"), e("k", "Bob")].into());
    assert_eq!(r.uebrig, [(2, "roh \"x\"".to_string())]);
}
