//! Der Filter der Filterleiste (Strg+I), wie in Dolphin: einfacher Text (steckt im Namen), Globbing (`*.pdf`,
//! `IMG_20??*`, `[ab]*`; muss auf den ganzen Namen passen) oder ein regulärer Ausdruck (wird im Namen gesucht), dazu
//! wahlweise mit Groß- und Kleinschreibung.

use regex::{Regex, RegexBuilder};

use crate::{t, tf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Art {
    #[default]
    Text,
    Globbing,
    Ausdruck,
}

impl Art {
    pub fn von(zahl: i32) -> Self {
        match zahl {
            1 => Art::Globbing,
            2 => Art::Ausdruck,
            _ => Art::Text,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Namensfilter {
    /// Leer: alles passt
    Alles,
    Text { teil: String, gross: bool },
    Muster(Regex),
}

impl Namensfilter {
    /// Ein Ausdruck, der nicht stimmt, gibt eine kurze Erklärung zurück (für den Hinweis unter dem Feld).
    pub fn neu(text: &str, art: Art, gross: bool) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Namensfilter::Alles);
        }
        let muster = match art {
            Art::Text => {
                let teil = if gross { text.to_string() } else { text.to_lowercase() };
                return Ok(Namensfilter::Text { teil, gross });
            }
            Art::Globbing => format!("^{}$", glob_als_ausdruck(text)?),
            Art::Ausdruck => text.to_string(),
        };
        RegexBuilder::new(&muster)
            .case_insensitive(!gross)
            .size_limit(1 << 20)
            .build()
            .map(Namensfilter::Muster)
            .map_err(|f| erklaeren(&f))
    }

    pub fn passt(&self, name: &str) -> bool {
        match self {
            Namensfilter::Alles => true,
            Namensfilter::Text { teil, gross: true } => name.contains(teil.as_str()),
            Namensfilter::Text { teil, gross: false } => name.to_lowercase().contains(teil.as_str()),
            Namensfilter::Muster(r) => r.is_match(name),
        }
    }

    pub fn leer(&self) -> bool {
        matches!(self, Namensfilter::Alles)
    }
}

/// Die Muster hinter „Nach Muster auswählen“: eines oder mehrere, durch Semikolon getrennt. Mit `*`, `?` oder `[…]` muss
/// ein Muster auf den ganzen Namen passen, ohne sie genügt es, wenn der Text darin vorkommt. Groß und klein ist gleich.
#[derive(Clone, Debug, Default)]
pub struct Muster(Vec<Namensfilter>);

impl Muster {
    pub fn neu(text: &str) -> Result<Self, String> {
        let teile = text.split(';').map(str::trim).filter(|t| !t.is_empty());
        teile
            .map(|t| Namensfilter::neu(t, if t.contains(['*', '?', '[']) { Art::Globbing } else { Art::Text }, false))
            .collect::<Result<_, _>>()
            .map(Muster)
    }

    /// Ohne ein einziges Muster passt nichts
    pub fn passt(&self, name: &str) -> bool {
        self.0.iter().any(|f| f.passt(name))
    }
}

/// `*` beliebig viel, `?` genau ein Zeichen, `[abc]`, `[a-z]` und `[!abc]` eine Auswahl, `\x` das Zeichen selbst.
fn glob_als_ausdruck(glob: &str) -> Result<String, String> {
    let mut aus = String::new();
    let mut zeichen = glob.chars().peekable();
    while let Some(c) = zeichen.next() {
        match c {
            '*' => aus.push_str(".*"),
            '?' => aus.push('.'),
            '\\' => match zeichen.next() {
                Some(n) => aus.push_str(&regex::escape(&n.to_string())),
                None => aus.push_str(r"\\"),
            },
            '[' => {
                let mut klasse = String::from("[");
                if matches!(zeichen.peek(), Some('!') | Some('^')) {
                    zeichen.next();
                    klasse.push('^');
                }
                let mut zu = false;
                let mut erstes = true;
                for k in zeichen.by_ref() {
                    if k == ']' && !erstes {
                        zu = true;
                        break;
                    }
                    erstes = false;
                    if matches!(k, '\\' | '[' | ']' | '^' | '&' | '~') {
                        klasse.push('\\');
                    }
                    klasse.push(k);
                }
                if !zu {
                    return Err(t!("Eine eckige Klammer „[“ ist nicht geschlossen.").into());
                }
                klasse.push(']');
                aus.push_str(&klasse);
            }
            _ => aus.push_str(&regex::escape(&c.to_string())),
        }
    }
    Ok(aus)
}

fn erklaeren(fehler: &regex::Error) -> String {
    match fehler {
        regex::Error::CompiledTooBig(_) => t!("Der Ausdruck ist zu groß.").into(),
        regex::Error::Syntax(text) => {
            let letzte = text.lines().rev().find(|z| z.starts_with("error:")).unwrap_or("");
            let grund = letzte.trim_start_matches("error:").trim();
            let deutsch = match grund {
                g if g.contains("unclosed group") => t!("Eine runde Klammer „(“ ist nicht geschlossen."),
                g if g.contains("unopened group") => t!("Zu einer „)“ fehlt die öffnende Klammer."),
                g if g.contains("unclosed character class") => t!("Eine eckige Klammer „[“ ist nicht geschlossen."),
                g if g.contains("repetition operator missing expression") => {
                    t!("Vor „*“, „+“ oder „?“ fehlt, was wiederholt werden soll.")
                }
                g if g.contains("incomplete escape") => t!("Nach „\\“ fehlt ein Zeichen."),
                g if g.contains("unrecognized escape") => t!("Diese Folge mit „\\“ gibt es nicht."),
                g if g.contains("repetition quantifier") || g.contains("decimal") => {
                    t!("Eine Anzahl in „{…}“ stimmt nicht.")
                }
                _ => "",
            };
            if deutsch.is_empty() {
                tf!("Kein gültiger Ausdruck ({grund}).", grund)
            } else {
                deutsch.into()
            }
        }
        _ => t!("Kein gültiger Ausdruck.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passt(text: &str, art: Art, gross: bool, name: &str) -> bool {
        Namensfilter::neu(text, art, gross).unwrap().passt(name)
    }

    #[test]
    fn mehrere_muster() {
        let m = |t: &str, n: &str| Muster::neu(t).unwrap().passt(n);
        assert!(m("*.jpg", "a.JPG") && !m("*.jpg", "a.jpg.txt"));
        assert!(m("*.jpg; *.png ;", "b.png") && !m("*.jpg; *.png ;", "b.gif"));
        // Ohne Platzhalter: was im Namen vorkommt
        assert!(m("urlaub", "Mein Urlaub 2026.odt") && !m("urlaub", "Url.odt"));
        assert!(m("Bericht;IMG_????.jpg", "IMG_0001.jpg") && !m("Bericht;IMG_????.jpg", "IMG_1.jpg"));
        assert!(!m("", "a") && !m(" ; ;", "a"));
        assert!(Muster::neu("*.jpg;[ab").unwrap_err().contains("eckige Klammer"));
    }

    #[test]
    fn filtert_wie_dolphin() {
        // Text: Teil des Namens, ohne Groß/Klein ab Werk
        assert!(passt("bericht", Art::Text, false, "Jahresbericht.pdf"));
        assert!(!passt("bericht", Art::Text, true, "JahresBericht.pdf"));
        assert!(passt("Bericht", Art::Text, true, "JahresBericht.pdf"));
        // Globbing: ganzer Name
        assert!(passt("*.pdf", Art::Globbing, false, "a.PDF"));
        assert!(!passt("*.pdf", Art::Globbing, true, "a.PDF"));
        assert!(!passt("*.pdf", Art::Globbing, false, "a.pdf.txt"));
        assert!(passt("IMG_20??*", Art::Globbing, false, "IMG_2026_01.jpg"));
        assert!(!passt("IMG_20??*", Art::Globbing, false, "IMG_2.jpg"));
        assert!(passt("[ab]*", Art::Globbing, false, "brief"));
        assert!(!passt("[!ab]*", Art::Globbing, false, "brief"));
        assert!(passt("a+b(1).txt", Art::Globbing, false, "a+b(1).txt"));
        // Ausdruck: im Namen gesucht
        assert!(passt(r"\d{4}", Art::Ausdruck, false, "Foto 2026.jpg"));
        assert!(!passt(r"^\d", Art::Ausdruck, false, "Foto 2026.jpg"));
        assert!(passt("", Art::Ausdruck, false, "egal"));
        // Fehler werden erklärt statt alles zu verbergen
        assert!(Namensfilter::neu("(ab", Art::Ausdruck, false).unwrap_err().contains("runde Klammer"));
        assert!(Namensfilter::neu("[ab", Art::Globbing, false).unwrap_err().contains("eckige Klammer"));
        assert!(Namensfilter::neu("*x", Art::Ausdruck, false).is_err());
    }
}
