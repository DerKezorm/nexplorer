//! Die Texte in der Sprache des Benutzers. Im Quelltext stehen sie auf Deutsch und sind zugleich der Schlüssel; jede
//! andere Sprache ist eine Datei `sprachen/<kürzel>.po` (gettext), fest im Programm. Eine neue Sprache: `en.po`
//! kopieren, die `msgstr` übersetzen und die Datei unten in [`SPRACHEN`] eintragen. `werkzeuge/texte.py` gleicht die
//! Dateien mit dem Quelltext ab, der Test in `sprache/texte.rs` findet jede Lücke.
//!
//! In Rust: `t!("Kopieren")`, `tk!("Kontext", "Ordner")` für ein Wort, das anderswo etwas anderes heißt,
//! `tf!("„{}“ gibt es nicht", name)` mit Platzhaltern und `tn!(n, "1 Datei|{n} Dateien")` für Ein- und Mehrzahl.
//! `merk!("Heute")` merkt einen Text nur vor (Konstanten); übersetzt wird er mit [`t`] dort, wo er gezeigt wird.
//! In QML: `qsTr("Kopieren")`, `qsTr("Ordner", "Kontext")`, `qsTr("%1 fehlt").arg(x)` und
//! `qsTr("1 Datei|%Ln Dateien", "", n)`; dahinter steht derselbe Bestand (`crates/nexplorer/cpp/sprache.cpp`).
//!
//! Es gilt die Sprache aus den Einstellungen, sonst die des Systems, sonst Englisch.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Kürzel, eigener Name, Datei. Deutsch steht im Quelltext und braucht keine.
const SPRACHEN: &[(&str, &str, &str)] =
    &[("de", "Deutsch", ""), ("en", "English", include_str!("../sprachen/en.po"))];
const DEUTSCH: usize = 0;
const ENGLISCH: usize = 1;

type Bestand = HashMap<String, Vec<&'static str>>;

/// Bis [`einrichten`] gilt Deutsch, die Sprache des Quelltexts (so auch in den Tests)
static JETZT: AtomicUsize = AtomicUsize::new(DEUTSCH);
/// Dezimalzeichen und Tausendertrennzeichen, wenn das System andere will als die Sprache
static ZEICHEN: OnceLock<(String, String)> = OnceLock::new();

thread_local! {
    static HIER: Cell<Option<usize>> = const { Cell::new(None) };
}

fn jetzt() -> usize {
    HIER.get().unwrap_or_else(|| JETZT.load(Ordering::Relaxed))
}

fn bestand(sprache: usize) -> &'static Bestand {
    static B: [OnceLock<Bestand>; SPRACHEN.len()] = [const { OnceLock::new() }; SPRACHEN.len()];
    B[sprache].get_or_init(|| {
        eintraege(SPRACHEN[sprache].2)
            .into_iter()
            .filter(|e| !e.quelle.is_empty() && e.texte.iter().all(|t| !t.is_empty()))
            .map(|e| {
                let texte = e.texte.iter().map(|t| &*Box::leak(t.clone().into_boxed_str())).collect();
                (schluessel(&e.kontext, &e.quelle), texte)
            })
            .collect()
    })
}

fn schluessel(kontext: &str, quelle: &str) -> String {
    if kontext.is_empty() {
        quelle.to_string()
    } else {
        format!("{kontext}\u{4}{quelle}")
    }
}

/// Ein Eintrag einer `.po`-Datei; `quelle` ist bei Ein- und Mehrzahl „Einzahl|Mehrzahl“
#[derive(Clone, Debug, Default, PartialEq)]
struct Eintrag {
    kontext: String,
    quelle: String,
    texte: Vec<String>,
}

fn eintraege(po: &str) -> Vec<Eintrag> {
    enum Feld {
        Keins,
        Kontext,
        Quelle,
        Text(usize),
    }
    // Gibt es die Einzahl schon, unterscheidet nur dieser Zusatz („Mehrzahl“, „Mehrzahl 2“) die beiden (werkzeuge/texte.py)
    let fertig = |mut e: Eintrag| {
        if e.quelle.contains('|') {
            if let Some(k) = e.kontext.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').strip_suffix("Mehrzahl") {
                e.kontext = k.trim_end().to_string();
            }
        }
        e
    };
    let mut alle = Vec::new();
    let mut e = Eintrag::default();
    let mut feld = Feld::Keins;
    for zeile in po.lines().map(str::trim) {
        if zeile.is_empty() || zeile.starts_with('#') {
            continue;
        }
        let (wort, rest) = if zeile.starts_with('"') { ("", zeile) } else { zeile.split_once(' ').unwrap_or((zeile, "")) };
        // Mit msgctxt oder msgid nach einer Übersetzung beginnt der nächste Eintrag
        if matches!(wort, "msgctxt" | "msgid") && matches!(feld, Feld::Text(_)) {
            alle.push(fertig(std::mem::take(&mut e)));
        }
        match wort {
            "" => {}
            "msgctxt" => feld = Feld::Kontext,
            "msgid" => feld = Feld::Quelle,
            "msgid_plural" => {
                e.quelle.push('|');
                feld = Feld::Quelle;
            }
            _ => {
                let n = wort.trim_start_matches("msgstr").trim_matches(['[', ']']).parse().unwrap_or(0);
                e.texte.resize(e.texte.len().max(n + 1), String::new());
                feld = Feld::Text(n);
            }
        }
        let text = ohne_zeichen(rest);
        match feld {
            Feld::Keins => {}
            Feld::Kontext => e.kontext += &text,
            Feld::Quelle => e.quelle += &text,
            Feld::Text(n) => e.texte[n] += &text,
        }
    }
    if matches!(feld, Feld::Text(_)) {
        alle.push(fertig(e));
    }
    alle
}

/// Der Inhalt zwischen Anführungszeichen, `\n`, `\"` und `\\` aufgelöst
fn ohne_zeichen(s: &str) -> String {
    let innen = s.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or("");
    let mut aus = String::with_capacity(innen.len());
    let mut z = innen.chars();
    while let Some(c) = z.next() {
        match c {
            '\\' => match z.next() {
                Some('n') => aus.push('\n'),
                Some('t') => aus.push('\t'),
                Some(c) => aus.push(c),
                None => {}
            },
            c => aus.push(c),
        }
    }
    aus
}

/// Die Stelle der Sprache in [`SPRACHEN`]: „de_AT.UTF-8“ findet „de“
fn stelle(locale: &str) -> Option<usize> {
    let kurz = locale.split(['.', '@']).next().unwrap_or("");
    let kurz = kurz.split(['_', '-']).next().unwrap_or("");
    SPRACHEN.iter().position(|s| s.0 == kurz)
}

/// Die Sprache des Systems, wie gettext sie sucht: `LANGUAGE` (setzt Plasma) vor `LC_ALL`, `LC_MESSAGES` und `LANG`
fn vom_system(umgebung: impl Fn(&str) -> Option<String>) -> usize {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| umgebung(k).filter(|v| !v.is_empty()))
        .unwrap_or_default();
    if locale.is_empty() || locale == "POSIX" || locale == "C" || locale.starts_with("C.") {
        return ENGLISCH;
    }
    let liste = umgebung("LANGUAGE").unwrap_or_default();
    let gefunden = liste.split(':').chain([locale.as_str()]).find_map(stelle);
    gefunden.unwrap_or(ENGLISCH)
}

/// Was unter Einstellungen › Sprache gewählt ist (`sprache` in `nexplorer.conf`); leer heißt wie das System
fn aus_einstellungen(conf: &str) -> &str {
    let mut drin = false;
    for zeile in conf.lines().map(str::trim) {
        if zeile.starts_with('[') {
            drin = zeile == "[Allgemein]";
        } else if let Some(wert) = zeile.strip_prefix("sprache=").filter(|_| drin) {
            return wert.trim().trim_matches('"');
        }
    }
    ""
}

/// Einmal beim Start: die Sprache aus den Einstellungen oder vom System
pub fn einrichten() {
    let conf = crate::konfigdatei::ort("nexplorer.conf").and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    let conf = String::from_utf8_lossy(&conf);
    let i = stelle(aus_einstellungen(&conf)).unwrap_or_else(|| vom_system(|k| std::env::var(k).ok()));
    JETZT.store(i, Ordering::Relaxed);
}

/// Dezimal- und Tausendertrennzeichen, wie sie auch die Oberfläche nimmt
pub fn zeichen_setzen(dezimal: String, tausend: String) {
    let _ = ZEICHEN.set((dezimal, tausend));
}

/// Kürzel der Sprache, die gilt: „de“, „en“
pub fn kuerzel() -> &'static str {
    SPRACHEN[jetzt()].0
}

/// Für Namen aus fremden Dateien (Programme, Vorlagen): die Sprache der Oberfläche, mit dem Land des Systems, wenn es
/// dieselbe spricht („de_AT“)
pub fn locale() -> String {
    locale_aus(kuerzel(), |k| std::env::var(k).ok())
}

fn locale_aus(kuerzel: &str, umgebung: impl Fn(&str) -> Option<String>) -> String {
    let system = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| umgebung(k).filter(|v| !v.is_empty()));
    system.filter(|l| l.split(['_', '.', '@']).next() == Some(kuerzel)).unwrap_or_else(|| kuerzel.to_string())
}

/// Alle Sprachen: Kürzel und eigener Name
pub fn alle() -> impl Iterator<Item = (&'static str, &'static str)> {
    SPRACHEN.iter().map(|s| (s.0, s.1))
}

/// Führt `f` in dieser Sprache aus, nur in diesem Thread (für Tests)
pub fn mit<R>(kuerzel: &str, f: impl FnOnce() -> R) -> R {
    let vorher = HIER.replace(stelle(kuerzel));
    let r = f();
    HIER.set(vorher);
    r
}

/// Die Übersetzung eines Texts, `None`, wenn der Quelltext gilt. `n` wählt aus „Einzahl|Mehrzahl“.
pub fn suchen(kontext: &str, quelle: &str, n: Option<u64>) -> Option<&'static str> {
    let texte = match jetzt() {
        DEUTSCH => None,
        s => bestand(s).get(&schluessel(kontext, quelle)),
    };
    match (texte, n) {
        (Some(t), Some(n)) if t.len() > 1 => t.get(usize::from(n != 1)).copied(),
        (Some(t), _) => t.first().copied(),
        (None, _) => None,
    }
}

/// Der Teil von „Einzahl|Mehrzahl“, der für `n` gilt
pub fn form(quelle: &str, n: u64) -> &str {
    match quelle.split_once('|') {
        Some((eins, viele)) => if n == 1 { eins } else { viele },
        None => quelle,
    }
}

/// Ein Text in der Sprache des Benutzers
pub fn t(quelle: &'static str) -> &'static str {
    tk("", quelle)
}

/// Wie [`t`], für ein Wort, das je nach Stelle anders übersetzt wird
pub fn tk(kontext: &str, quelle: &'static str) -> &'static str {
    suchen(kontext, quelle, None).unwrap_or_else(|| tasten(quelle).unwrap_or(quelle))
}

/// „Einzahl|Mehrzahl“ für `n`
pub fn tn(quelle: &'static str, n: u64) -> &'static str {
    suchen("", quelle, Some(n)).unwrap_or_else(|| form(quelle, n))
}

const TASTEN: &[(&str, &str)] = &[
    ("Strg", "Ctrl"),
    ("Umschalt", "Shift"),
    ("Entf", "Del"),
    ("Einfg", "Ins"),
    ("Pos1", "Home"),
    ("Ende", "End"),
    ("Leertaste", "Space"),
    ("Eingabe", "Enter"),
    ("Rücktaste", "Backspace"),
    ("Links", "Left"),
    ("Rechts", "Right"),
    ("Hoch", "Up"),
    ("Runter", "Down"),
    ("Bild auf", "PgUp"),
    ("Bild ab", "PgDn"),
    ("Alt", "Alt"),
    ("Esc", "Esc"),
    ("Tab", "Tab"),
    ("Meta", "Meta"),
];

/// Ist das ein Tastenkürzel („Strg+Umschalt+N“)? Dann mit englischen Tastennamen; in keiner `.po`-Datei nötig.
pub fn ist_kuerzel(s: &str) -> bool {
    let mut namen = false;
    let ok = s.split('+').filter(|w| !w.is_empty()).all(|w| {
        let bekannt = TASTEN.iter().any(|t| t.0 == w);
        namen |= bekannt;
        bekannt || w.chars().count() == 1 || w.strip_prefix('F').is_some_and(|z| z.parse::<u8>().is_ok())
    });
    // Ein einzelnes Wort wie „Links“ kann auch ein Text sein, „Entf“ und „Leertaste“ nicht
    ok && !s.is_empty() && (s.contains('+') || !namen || !matches!(s, "Links" | "Rechts" | "Hoch" | "Runter" | "Ende"))
}

/// Ein Tastenkürzel mit den Tastennamen der Sprache (alles außer Deutsch nimmt die englischen)
pub fn tasten(s: &str) -> Option<&'static str> {
    static FERTIG: OnceLock<std::sync::Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    if jetzt() == DEUTSCH || !ist_kuerzel(s) {
        return None;
    }
    let mut fertig = FERTIG.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Some(fertig.entry(s.to_string()).or_insert_with(|| {
        let teile: Vec<&str> = s.split('+').map(|w| TASTEN.iter().find(|t| t.0 == w).map_or(w, |t| t.1)).collect();
        Box::leak(teile.join("+").into_boxed_str())
    }))
}

/// Setzt Werte in einen Text ein: `{name}` den mit diesem Namen, `{0}` den an dieser Stelle, `{}` den nächsten, der
/// nicht beim Namen genannt ist. `{{` und `}}` sind Klammern.
pub fn fuellen(text: &str, werte: &[(&str, &dyn Display)]) -> String {
    let mut aus = String::with_capacity(text.len() + 16);
    let mut offen = werte.iter().filter(|(k, _)| !text.contains(&format!("{{{k}}}")));
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        aus.push_str(&rest[..i]);
        let klammer = &rest[i..i + 1];
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix(klammer) {
            aus.push_str(klammer);
            rest = r;
            continue;
        }
        let Some(j) = rest.find('}').filter(|_| klammer == "{") else {
            aus.push_str(klammer);
            continue;
        };
        let name = &rest[..j];
        let wert = match name.parse::<usize>() {
            _ if name.is_empty() => offen.next(),
            Ok(i) => werte.get(i),
            Err(_) => werte.iter().find(|(k, _)| *k == name),
        };
        debug_assert!(wert.is_some(), "kein Wert für {{{name}}} in „{text}“");
        if let Some((_, w)) = wert {
            aus.push_str(&w.to_string());
        }
        rest = &rest[j + 1..];
    }
    aus + rest
}

fn zeichen() -> (&'static str, &'static str) {
    match ZEICHEN.get() {
        Some((d, t)) if HIER.get().is_none() => (d, t),
        _ if jetzt() == DEUTSCH => (",", "."),
        _ => (".", ","),
    }
}

/// Eine ganze Zahl mit Tausendertrennzeichen: „12.345“, „12,345“
pub fn zahl(n: u64) -> String {
    let ziffern = n.to_string();
    let mut aus = String::new();
    for (i, z) in ziffern.chars().enumerate() {
        if i > 0 && (ziffern.len() - i).is_multiple_of(3) {
            aus.push_str(zeichen().1);
        }
        aus.push(z);
    }
    aus
}

/// Eine Kommazahl mit so vielen Nachkommastellen: „1,5“, „1.5“
pub fn dezimal(x: f64, stellen: usize) -> String {
    format!("{x:.stellen$}").replace('.', zeichen().0)
}

/// Ein Text in der Sprache des Benutzers (`&'static str`)
#[macro_export]
macro_rules! t {
    ($quelle:literal) => {
        $crate::sprache::t($quelle)
    };
}

/// Ein Text mit Kontext, für ein Wort, das je nach Stelle anders übersetzt wird
#[macro_export]
macro_rules! tk {
    ($kontext:literal, $quelle:literal) => {
        $crate::sprache::tk($kontext, $quelle)
    };
}

/// Ein Text mit Platzhaltern: `tf!("„{}“: {fehler}", name(p), fehler)`
#[macro_export]
macro_rules! tf {
    ($quelle:literal $(, $wert:expr)+ $(,)?) => {
        $crate::sprache::fuellen($crate::sprache::t($quelle), &[$((stringify!($wert), &$wert as &dyn std::fmt::Display)),+])
    };
}

/// Ein- oder Mehrzahl: `tn!(n, "1 Datei|{n} Dateien")`; `{n}` ist die Anzahl mit Tausendertrennzeichen
#[macro_export]
macro_rules! tn {
    ($n:expr, $quelle:literal $(, $wert:expr)* $(,)?) => {{
        let n = $n as u64;
        $crate::sprache::fuellen(
            &$crate::sprache::tn($quelle, n).replace("{n}", &$crate::sprache::zahl(n)),
            &[$((stringify!($wert), &$wert as &dyn std::fmt::Display)),*],
        )
    }};
}

/// Merkt einen Text für die Übersetzung vor, ohne ihn zu übersetzen (für Konstanten)
#[macro_export]
macro_rules! merk {
    ($quelle:literal) => {
        $quelle
    };
}

#[cfg(test)]
mod texte;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{t, tf, tk, tn};

    const PO: &str = "# Kopf\nmsgid \"\"\nmsgstr \"Language: en\\n\"\n\n#: a.rs\nmsgid \"Kopieren\"\nmsgstr \"Copy\"\n\n\
        msgctxt \"mehrere\"\nmsgid \"Ordner\"\nmsgstr \"Folders\"\n\nmsgid \"1 Datei\"\nmsgid_plural \"{n} Dateien\"\n\
        msgstr[0] \"1 file\"\nmsgstr[1] \"\"\n\"{n} \"\n\"files\"\n\nmsgid \"„a“\\n\\\"b\\\"\"\nmsgstr \"“a”\\n\\\"b\\\"\"\n";

    #[test]
    fn eine_po_datei_wird_gelesen() {
        let e = eintraege(PO);
        assert_eq!(e.len(), 5);
        assert_eq!(e[1], Eintrag { kontext: "".into(), quelle: "Kopieren".into(), texte: vec!["Copy".into()] });
        assert_eq!((e[2].kontext.as_str(), e[2].texte[0].as_str()), ("mehrere", "Folders"));
        assert_eq!(e[3].quelle, "1 Datei|{n} Dateien");
        assert_eq!(e[3].texte, ["1 file", "{n} files"]);
        assert_eq!(e[4].quelle, "„a“\n\"b\"");
    }

    #[test]
    fn die_sprache_folgt_der_wahl_dann_dem_system() {
        let system = |paare: &'static [(&str, &str)]| {
            SPRACHEN[vom_system(|k| paare.iter().find(|p| p.0 == k).map(|p| p.1.to_string()))].0
        };
        assert_eq!(system(&[("LANG", "de_AT.UTF-8")]), "de");
        assert_eq!(system(&[("LANG", "en_US.UTF-8")]), "en");
        assert_eq!(system(&[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "en_GB:de")]), "en");
        let l = |k: &str, lang: &str| locale_aus(k, |n| (n == "LANG").then(|| lang.to_string()));
        assert_eq!([l("de", "de_AT.UTF-8"), l("en", "de_DE.UTF-8"), l("de", "en_US.UTF-8"), l("en", "")], ["de_AT.UTF-8", "en", "de", "en"]);
        assert_eq!(system(&[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "fr:de")]), "de");
        assert_eq!(system(&[("LANG", "de_DE.UTF-8"), ("LC_ALL", "en_US.UTF-8")]), "en");
        assert_eq!(system(&[("LANG", "fr_FR.UTF-8")]), "en");
        assert_eq!(system(&[("LANG", "C"), ("LANGUAGE", "de")]), "en");
        assert_eq!(system(&[]), "en");
        assert_eq!(aus_einstellungen("[Dialog]\nsprache=de\n[Allgemein]\nsitzung=x\nsprache=en\n"), "en");
        assert_eq!(aus_einstellungen("[Allgemein]\nsitzung=x\n"), "");
        assert_eq!(stelle(""), None);
        assert!(alle().any(|s| s == ("en", "English")));
    }

    #[test]
    fn platzhalter_zahlen_und_tasten() {
        let fehler = "weg";
        assert_eq!(tf!("„{}“: {fehler} {{x}}", "a", fehler), "„a“: weg {x}");
        assert_eq!(fuellen("{1} vor {0}", &[("a", &1), ("b", &2)]), "2 vor 1");
        assert_eq!(fuellen("{}", &[("a", &"{}")]), "{}");
        assert_eq!(tn!(1, "1 Datei|{n} Dateien"), "1 Datei");
        assert_eq!(tn!(1, "eine in {}|{n} in {}", "x"), "eine in x");
        assert_eq!(tn!(12345usize, "1 Datei|{n} Dateien in {}", "x"), "12.345 Dateien in x");
        assert_eq!(tk!("nirgends", "Ordner"), "Ordner");
        assert_eq!(dezimal(2.5, 1), "2,5");
        mit("en", || {
            assert_eq!(zahl(1_234_567), "1,234,567");
            assert_eq!(dezimal(2.5, 1), "2.5");
            assert_eq!(t!("Strg+Umschalt+N"), "Ctrl+Shift+N");
            assert_eq!(t!("Strg++"), "Ctrl++");
            assert_eq!(t!("Alt+Links"), "Alt+Left");
            assert_eq!(t!("Leertaste"), "Space");
        });
        assert_eq!(t!("Strg+C"), "Strg+C");
        assert!(ist_kuerzel("F9") && !ist_kuerzel("Links") && !ist_kuerzel("Hallo") && !ist_kuerzel(""));
    }
}
