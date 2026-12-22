//! Was unter „Favoriten“ in der Seitenleiste steht, wie im Finder: die Standardorte (`orte::standard`), eigene Ordner,
//! die jemand hineingezogen hat, in selbst gewählter Reihenfolge; Standardorte lassen sich ausblenden, eigene
//! entfernen. Gespeichert wird nur die Reihe der Pfade mit „an“ oder „aus“; was das System neu kennt (etwa ein später
//! eingerichteter Ordner „Musik“), kommt an seine übliche Stelle dazu.

use std::path::PathBuf;

use crate::orte::{self, Ort};

/// Ein Eintrag der gespeicherten Reihe
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gemerkt {
    pub pfad: String,
    pub an: bool,
    /// Selbst gewählter Name (sonst der des Ordners oder Standardorts)
    pub name: Option<String>,
    /// Selbst gewähltes Lucide-Symbol und seine Farbe (#rrggbb), nur für die Seitenleiste
    pub symbol: Option<String>,
    pub farbe: Option<String>,
}

impl Gemerkt {
    pub fn neu(pfad: &str, an: bool) -> Gemerkt {
        Gemerkt { pfad: pfad.to_string(), an, ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favorit {
    pub name: String,
    /// Ein Ordner oder `trash:/`
    pub pfad: String,
    /// Name im Freedesktop-Symbolthema
    pub symbol: &'static str,
    /// Selbst hinzugefügt (sonst ein Standardort)
    pub eigen: bool,
    pub an: bool,
    /// Der Name ohne eigenen (für „Zurücksetzen“)
    pub ueblicher_name: String,
    /// Selbst gewähltes Symbol und Farbe (`Gemerkt`)
    pub eigenes_symbol: Option<String>,
    pub eigene_farbe: Option<String>,
}

/// Die gespeicherte Reihe samt den Standardorten, die darin fehlen: jeder hinter dem Standardort, der ihm in der
/// üblichen Reihenfolge vorangeht (oder ganz vorn)
pub fn vervollstaendigen(gemerkt: &[Gemerkt], standard: &[Ort]) -> Vec<Gemerkt> {
    let mut reihe = gemerkt.to_vec();
    for (i, ort) in standard.iter().enumerate() {
        let pfad = ort.pfad.to_string_lossy();
        if reihe.iter().any(|g| g.pfad == pfad) {
            continue;
        }
        let davor = standard[..i]
            .iter()
            .rev()
            .find_map(|o| reihe.iter().position(|g| g.pfad == o.pfad.to_string_lossy()))
            .map_or(0, |p| p + 1);
        reihe.insert(davor, Gemerkt::neu(&pfad, true));
    }
    reihe
}

/// Alle Favoriten, auch die ausgeblendeten, mit Name und Symbol
pub fn alle(gemerkt: &[Gemerkt], standard: &[Ort]) -> Vec<Favorit> {
    vervollstaendigen(gemerkt, standard)
        .into_iter()
        .map(|g| {
            let (ueblich, symbol, eigen) = match standard.iter().find(|o| o.pfad.to_string_lossy() == g.pfad) {
                Some(o) => (o.name.clone(), o.symbol, false),
                None => {
                    let p = PathBuf::from(&g.pfad);
                    let name = p.file_name().map_or_else(|| g.pfad.clone(), |n| n.to_string_lossy().into_owned());
                    (name, orte::ordner_symbol(&p).unwrap_or("folder"), true)
                }
            };
            Favorit {
                name: g.name.clone().unwrap_or_else(|| ueblich.clone()),
                pfad: g.pfad,
                symbol,
                eigen,
                an: g.an,
                ueblicher_name: ueblich,
                eigenes_symbol: g.symbol,
                eigene_farbe: g.farbe,
            }
        })
        .collect()
}

/// Setzt `pfad` vor `vor` (ans Ende ohne `vor`) und blendet ihn ein; ist er neu, kommt er dazu
pub fn einreihen(reihe: &mut Vec<Gemerkt>, pfad: &str, vor: Option<&str>) {
    if Some(pfad) == vor {
        return;
    }
    // Beim Umsortieren bleiben eigener Name und Symbol
    let mut eintrag = reihe.iter().position(|g| g.pfad == pfad).map_or_else(|| Gemerkt::neu(pfad, true), |i| reihe.remove(i));
    eintrag.an = true;
    let stelle = vor.and_then(|v| reihe.iter().position(|g| g.pfad == v)).unwrap_or(reihe.len());
    reihe.insert(stelle, eintrag);
}

/// Eigener Name, Symbol und Farbe eines Favoriten; leer oder `None`: wieder das Übliche
pub fn gestalten(reihe: &mut [Gemerkt], pfad: &str, name: Option<&str>, symbol: Option<&str>, farbe: Option<&str>) {
    let leer_weg = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    if let Some(g) = reihe.iter_mut().find(|g| g.pfad == pfad) {
        g.name = leer_weg(name);
        g.symbol = leer_weg(symbol);
        g.farbe = leer_weg(farbe).filter(|_| g.symbol.is_some());
    }
}

/// Eigene verschwinden ganz, Standardorte werden nur ausgeblendet (sonst kämen sie beim nächsten Laden wieder)
pub fn entfernen(reihe: &mut Vec<Gemerkt>, pfad: &str, standard: &[Ort]) {
    if standard.iter().any(|o| o.pfad.to_string_lossy() == pfad) {
        zeigen(reihe, pfad, false);
    } else {
        reihe.retain(|g| g.pfad != pfad);
    }
}

pub fn zeigen(reihe: &mut [Gemerkt], pfad: &str, an: bool) {
    if let Some(g) = reihe.iter_mut().find(|g| g.pfad == pfad) {
        g.an = an;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ort(name: &str, pfad: &str) -> Ort {
        Ort { name: name.into(), pfad: pfad.into(), symbol: "folder" }
    }

    fn standard() -> Vec<Ort> {
        vec![ort("Heim", "/h"), ort("Dokumente", "/h/Dok"), ort("Musik", "/h/Musik"), ort("Papierkorb", "trash:/")]
    }

    fn pfade(r: &[Gemerkt]) -> Vec<&str> {
        r.iter().map(|g| g.pfad.as_str()).collect()
    }

    #[test]
    fn ohne_datei_die_standardorte() {
        let r = vervollstaendigen(&[], &standard());
        assert_eq!(pfade(&r), ["/h", "/h/Dok", "/h/Musik", "trash:/"]);
        assert!(r.iter().all(|g| g.an));
    }

    #[test]
    fn neue_standardorte_kommen_an_ihre_stelle() {
        // Gespeichert, bevor es „Musik“ gab, und umsortiert, mit einem eigenen Ordner
        let gemerkt = vec![
            Gemerkt::neu("/h/Dok", true),
            Gemerkt::neu("/h/Projekte", true),
            Gemerkt::neu("/h", false),
            Gemerkt::neu("trash:/", true),
        ];
        let r = vervollstaendigen(&gemerkt, &standard());
        assert_eq!(pfade(&r), ["/h/Dok", "/h/Musik", "/h/Projekte", "/h", "trash:/"]);
        let a = alle(&gemerkt, &standard());
        let projekte = a.iter().find(|f| f.pfad == "/h/Projekte").unwrap();
        assert!(projekte.eigen && projekte.an && projekte.name == "Projekte");
        assert!(!a.iter().find(|f| f.pfad == "/h").unwrap().an, "ausgeblendet bleibt ausgeblendet");
    }

    #[test]
    fn einreihen_entfernen_zeigen() {
        let s = standard();
        let mut r = vervollstaendigen(&[], &s);
        einreihen(&mut r, "/h/Projekte", Some("/h/Musik"));
        assert_eq!(pfade(&r), ["/h", "/h/Dok", "/h/Projekte", "/h/Musik", "trash:/"]);
        // Umsortieren: ans Ende und vor sich selbst ändert nichts
        einreihen(&mut r, "/h", None);
        einreihen(&mut r, "/h/Dok", Some("/h/Dok"));
        assert_eq!(pfade(&r), ["/h/Dok", "/h/Projekte", "/h/Musik", "trash:/", "/h"]);
        entfernen(&mut r, "/h/Projekte", &s);
        entfernen(&mut r, "/h/Musik", &s);
        assert_eq!(pfade(&r), ["/h/Dok", "/h/Musik", "trash:/", "/h"]);
        assert!(!r[1].an, "Standardorte werden nur ausgeblendet");
        // Wieder hineingezogen: an seiner neuen Stelle wieder an
        einreihen(&mut r, "/h/Musik", Some("/h/Dok"));
        assert_eq!(pfade(&r), ["/h/Musik", "/h/Dok", "trash:/", "/h"]);
        assert!(r[0].an);
        zeigen(&mut r, "trash:/", false);
        assert!(!r[2].an);
    }

    #[test]
    fn eigener_name_und_symbol() {
        let s = standard();
        let mut r = vervollstaendigen(&[], &s);
        gestalten(&mut r, "/h/Dok", Some(" Papiere "), Some("archive"), Some("#ff0000"));
        // Umsortieren behält es
        einreihen(&mut r, "/h/Dok", None);
        let a = alle(&r, &s);
        let dok = a.iter().find(|f| f.pfad == "/h/Dok").unwrap();
        assert_eq!((dok.name.as_str(), dok.ueblicher_name.as_str()), ("Papiere", "Dokumente"));
        assert_eq!((dok.eigenes_symbol.as_deref(), dok.eigene_farbe.as_deref()), (Some("archive"), Some("#ff0000")));
        // Leer heißt wieder üblich; eine Farbe ohne Symbol gibt es nicht
        gestalten(&mut r, "/h/Dok", Some(""), None, Some("#ff0000"));
        let a = alle(&r, &s);
        let dok = a.iter().find(|f| f.pfad == "/h/Dok").unwrap();
        assert_eq!((dok.name.as_str(), dok.eigenes_symbol.clone(), dok.eigene_farbe.clone()), ("Dokumente", None, None));
    }
}
