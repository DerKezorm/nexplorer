//! Sortieren wie in Dolphin: Ordner zuerst, Namen „natürlich“ (Datei 2 vor Datei 10, Groß/klein egal, Ä wie A).

use std::cmp::Ordering;

use crate::eintrag::Eintrag;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spalte {
    #[default]
    Name,
    Groesse,
    Geaendert,
    /// nach Dateiendung, innerhalb gleicher Endung nach Name
    Art,
    Erstellt,
    Zugriff,
    Rechte,
    Besitzer,
    Gruppe,
    /// Wohin eine Verknüpfung zeigt
    Ziel,
    /// Was nur die Oberfläche kennt (Schlagworte, Abmessungen); sie ordnet selbst, hier zählt nur der Name
    Weiteres,
}

impl Spalte {
    pub fn aus_zahl(n: i32) -> Spalte {
        match n {
            1 => Spalte::Groesse,
            2 => Spalte::Geaendert,
            3 => Spalte::Art,
            4 => Spalte::Erstellt,
            5 => Spalte::Zugriff,
            6 => Spalte::Rechte,
            7 => Spalte::Besitzer,
            8 => Spalte::Gruppe,
            9 => Spalte::Ziel,
            n if n >= 10 => Spalte::Weiteres,
            _ => Spalte::Name,
        }
    }

    pub fn zahl(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sortierung {
    pub spalte: Spalte,
    pub absteigend: bool,
    /// Ordner zwischen den Dateien statt oben (Einstellung)
    pub gemischt: bool,
}

/// Sortiert die Liste. Ordner stehen immer oben, auch absteigend.
pub fn sortieren(liste: &mut [Eintrag], s: Sortierung) {
    liste.sort_by(|a, b| vergleichen(a, b, s));
}

pub fn vergleichen(a: &Eintrag, b: &Eintrag, s: Sortierung) -> Ordering {
    let ordner = if s.gemischt { Ordering::Equal } else { b.ist_ordner().cmp(&a.ist_ordner()) };
    if ordner != Ordering::Equal {
        return ordner;
    }
    let haupt = match s.spalte {
        Spalte::Name => Ordering::Equal,
        Spalte::Groesse => a.groesse.cmp(&b.groesse),
        Spalte::Geaendert => a.geaendert.cmp(&b.geaendert),
        Spalte::Art => natuerlich(&a.endung(), &b.endung()),
        Spalte::Erstellt => a.erstellt.cmp(&b.erstellt),
        Spalte::Zugriff => a.zugriff.cmp(&b.zugriff),
        Spalte::Rechte => (a.modus & 0o7777).cmp(&(b.modus & 0o7777)),
        Spalte::Besitzer => natuerlich(&crate::eigenschaften::benutzer(a.uid), &crate::eigenschaften::benutzer(b.uid)),
        Spalte::Gruppe => natuerlich(&crate::eigenschaften::gruppe(a.gid), &crate::eigenschaften::gruppe(b.gid)),
        Spalte::Ziel => a.ziel.cmp(&b.ziel),
        Spalte::Weiteres => Ordering::Equal,
    };
    let gesamt = haupt.then_with(|| natuerlich(&a.name, &b.name)).then_with(|| a.name.cmp(&b.name));
    if s.absteigend {
        gesamt.reverse()
    } else {
        gesamt
    }
}

/// Natürlicher Vergleich: Ziffernfolgen als Zahl, Buchstaben ohne Groß/klein und ohne Akzente.
pub fn natuerlich(a: &str, b: &str) -> Ordering {
    let a = gefaltet(a);
    let b = gefaltet(b);
    let mut x = a.chars().peekable();
    let mut y = b.chars().peekable();
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let z1 = ziffern(&mut x);
                let z2 = ziffern(&mut y);
                let o = zahlen_vergleichen(&z1, &z2);
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                let o = c.cmp(&d);
                if o != Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

fn ziffern(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

fn zahlen_vergleichen(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Für den Vergleich: klein, Umlaute und Akzente auf den Grundbuchstaben, ß als ss.
fn gefaltet(s: &str) -> String {
    let mut aus = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ä' | 'Ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Å' => aus.push('a'),
            'ö' | 'Ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' => aus.push('o'),
            'ü' | 'Ü' | 'ù' | 'ú' | 'û' | 'Ù' | 'Ú' | 'Û' => aus.push('u'),
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => aus.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => aus.push('i'),
            'ç' | 'Ç' => aus.push('c'),
            'ñ' | 'Ñ' => aus.push('n'),
            'ß' | 'ẞ' => aus.push_str("ss"),
            c => aus.extend(c.to_lowercase()),
        }
    }
    aus
}

/// Beginnt `name` mit `text`? Für das Springen durch Tippen: Groß/klein ist egal; `genau` unterscheidet Umlaute,
/// sonst findet „a“ auch „Ärger“ und „strasse“ auch „Straße“.
pub fn beginnt_mit(name: &str, text: &str, genau: bool) -> bool {
    if genau {
        name.to_lowercase().starts_with(&text.to_lowercase())
    } else {
        gefaltet(name).starts_with(&gefaltet(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eintrag::Art;
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    fn e(name: &str, ordner: bool, groesse: u64, sek: u64) -> Eintrag {
        Eintrag {
            name: name.into(),
            pfad: PathBuf::from("/x").join(name),
            art: if ordner { Art::Ordner } else { Art::Datei },
            groesse,
            geaendert: Some(UNIX_EPOCH + Duration::from_secs(sek)),
            verknuepfung: false,
            ziel_fehlt: false,
            erstellt: None,
            zugriff: None,
            modus: 0o644,
            uid: 0,
            gid: 0,
            ziel: None,
        }
    }

    fn namen(l: &[Eintrag]) -> Vec<&str> {
        l.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn anfang_wie_getippt() {
        assert!(beginnt_mit("Ärger.txt", "är", true) && beginnt_mit("Datei 2", "datei 2", true));
        assert!(!beginnt_mit("Ärger.txt", "ar", true) && beginnt_mit("Ärger.txt", "ar", false));
        assert!(!beginnt_mit("Ast", "är", true) && !beginnt_mit("Ast", "aste", true) && !beginnt_mit("xA", "a", false));
        assert!(beginnt_mit("Straße", "strass", false));
    }

    #[test]
    fn natuerliche_reihenfolge() {
        let mut v = vec!["Datei 10", "datei 2", "Datei 1", "Ärger", "Apfel", "Zebra", "foto007", "foto7b", "foto8"];
        v.sort_by(|a, b| natuerlich(a, b));
        assert_eq!(v, ["Apfel", "Ärger", "Datei 1", "datei 2", "Datei 10", "foto007", "foto7b", "foto8", "Zebra"]);
    }

    #[test]
    fn eszett_wie_ss() {
        assert_eq!(natuerlich("Straße", "Strasse"), Ordering::Equal);
        assert_eq!(natuerlich("Straße", "Strasze"), Ordering::Less);
    }

    #[test]
    fn ordner_immer_oben() {
        let mut l = vec![e("b.txt", false, 5, 1), e("Zordner", true, 0, 1), e("a.txt", false, 9, 1), e("Aordner", true, 0, 1)];
        sortieren(&mut l, Sortierung::default());
        assert_eq!(namen(&l), ["Aordner", "Zordner", "a.txt", "b.txt"]);
        sortieren(&mut l, Sortierung { spalte: Spalte::Name, absteigend: true, ..Default::default() });
        assert_eq!(namen(&l), ["Zordner", "Aordner", "b.txt", "a.txt"]);
    }

    #[test]
    fn nach_groesse_datum_und_art() {
        let mut l = vec![e("gross.md", false, 900, 3), e("klein.txt", false, 10, 2), e("mittel.md", false, 50, 1)];
        sortieren(&mut l, Sortierung { spalte: Spalte::Groesse, absteigend: false, ..Default::default() });
        assert_eq!(namen(&l), ["klein.txt", "mittel.md", "gross.md"]);
        sortieren(&mut l, Sortierung { spalte: Spalte::Geaendert, absteigend: true, ..Default::default() });
        assert_eq!(namen(&l), ["gross.md", "klein.txt", "mittel.md"]);
        sortieren(&mut l, Sortierung { spalte: Spalte::Art, absteigend: false, ..Default::default() });
        assert_eq!(namen(&l), ["gross.md", "mittel.md", "klein.txt"]);
    }

    #[test]
    fn spalte_als_zahl() {
        for s in [Spalte::Name, Spalte::Groesse, Spalte::Geaendert, Spalte::Art] {
            assert_eq!(Spalte::aus_zahl(s.zahl()), s);
        }
    }

    #[test]
    fn ordner_gemischt_nur_auf_wunsch() {
        let mut l = vec![e("b.txt", false, 1, 0), e("a-ordner", true, 0, 0), e("c", true, 0, 0)];
        sortieren(&mut l, Sortierung::default());
        assert_eq!(namen(&l), ["a-ordner", "c", "b.txt"]);
        sortieren(&mut l, Sortierung { gemischt: true, ..Default::default() });
        assert_eq!(namen(&l), ["a-ordner", "b.txt", "c"]);
    }

}
